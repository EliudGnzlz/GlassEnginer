use std::sync::Arc;
use std::thread;
use std::time::Duration;
use glass_audio::{
    generate_tone, glass_audio_play_2d, glass_audio_play_3d,
    glass_audio_set_listener_transform, glass_audio_set_source_position, glass_audio_stop,
    register_global_audio_system, AudioSystem,
};

#[test]
fn test_procedural_wav_generation() {
    let tone = generate_tone(440.0, 0.1, 0.5);
    assert!(tone.len() > 44);
    assert_eq!(&tone[0..4], b"RIFF");
    assert_eq!(&tone[8..12], b"WAVE");
}

/// El sistema global es único: los tests que lo registran se
/// serializan o se pisan el registro entre sí (carrera medida en
/// CI .150: el ajuste en caliente caía en el sistema del otro).
static GLOBAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn test_audio_system_lifecycle_and_playback() {
    let _guardia = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    let _ = env_logger::builder().is_test(true).try_init();

    let audio = Arc::new(AudioSystem::new());
    register_global_audio_system(audio.clone());

    // 1. Play 2D audio
    let h2d = audio.play_2d("beep_440", 0.5, 1.0, false);
    assert!(h2d > 0);

    // 2. Play 3D spatial audio
    let h3d = audio.play_3d("beep_880", [2.0, 0.0, 1.0], 0.8, 1.0, true);
    assert!(h3d > 0);

    // 3. Move listener and source
    audio.set_listener_transform([0.0, 1.5, -3.0], [0.0, 0.0, 0.0, 1.0]);
    audio.set_source_position(h3d, [3.0, 0.0, 2.0]);

    // Give decoupled audio thread time to process command queue
    thread::sleep(Duration::from_millis(50));

    // 4. Test C-ABI FFI functions
    unsafe {
        let c_clip = std::ffi::CString::new("beep_440").unwrap();
        let ffi_handle = glass_audio_play_2d(c_clip.as_ptr(), 0.6, 1.0, false);
        assert!(ffi_handle > 0);

        let ffi_3d = glass_audio_play_3d(c_clip.as_ptr(), 1.0, 0.0, 0.0, 0.7, 1.0, false);
        assert!(ffi_3d > 0);

        glass_audio_set_source_position(ffi_3d, 1.5, 0.0, 0.5);
        glass_audio_set_listener_transform(0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0);

        glass_audio_stop(ffi_handle);
        glass_audio_stop(ffi_3d);
    }

    // 5. Stop audio sources
    audio.stop(h2d);
    audio.stop(h3d);
    audio.stop_all();

    thread::sleep(Duration::from_millis(30));
}

/// Sonda .150 por la ruta real (FFI -> manager -> cola -> backend):
/// una fuente nace con los filtros de su GameObject, el ajuste en
/// caliente los cambia y el espejo del manager lo mide.
#[test]
fn filtros_por_ffi_nacen_y_se_ajustan_en_caliente() {
    let _guardia = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    use glass_audio::ffi::FiltrosFuenteFfi;
    use glass_audio::{
        glass_audio_play_3d_on_bus_filtros, glass_audio_set_source_filters, BusId,
    };
    let audio = Arc::new(AudioSystem::new());
    register_global_audio_system(audio.clone());
    let filtros = FiltrosFuenteFfi {
        flags: 1 | 16,
        low_cutoff: 800.0,
        low_q: 2.0,
        echo_delay_ms: 250.0,
        echo_decay_ratio: 0.5,
        echo_dry_mix: 1.0,
        echo_wet_mix: 0.25,
        ..Default::default()
    };
    let handle = unsafe {
        let clip = std::ffi::CString::new("beep_440").unwrap();
        let bus = std::ffi::CString::new("Sfx").unwrap();
        glass_audio_play_3d_on_bus_filtros(
            clip.as_ptr(),
            bus.as_ptr(),
            0.0,
            0.0,
            0.0,
            0.5,
            1.0,
            true,
            &filtros,
        )
    };
    assert!(handle > 0);
    let info = audio
        .sources_snapshot()
        .into_iter()
        .find(|(h, _)| *h == handle)
        .map(|(_, i)| i)
        .expect("fuente registrada en el espejo");
    assert_eq!(info.bus, BusId::Sfx);
    assert_eq!(info.filtros.low_pass, Some((800.0, 2.0)));
    assert_eq!(info.filtros.echo.map(|e| (e.delay_ms, e.decay_ratio, e.dry_mix, e.wet_mix)), Some((250.0, 0.5, 1.0, 0.25)));
    assert_eq!(info.filtros.distortion, None);

    // En caliente: fuera low-pass/eco, entra distorsión acotada.
    let nuevos = FiltrosFuenteFfi {
        flags: 4,
        distortion_level: 2.0,
        ..Default::default()
    };
    unsafe { glass_audio_set_source_filters(handle, &nuevos) };
    thread::sleep(Duration::from_millis(50));
    let info = audio
        .sources_snapshot()
        .into_iter()
        .find(|(h, _)| *h == handle)
        .map(|(_, i)| i)
        .expect("fuente sigue viva tras el ajuste");
    assert_eq!(info.filtros.low_pass, None);
    assert_eq!(info.filtros.echo, None);
    assert_eq!(info.filtros.distortion, Some(1.0), "acotado a rango Unity");
    audio.stop(handle);
}
