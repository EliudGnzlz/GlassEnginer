use std::ffi::{c_char, CStr};
use std::sync::{Arc, OnceLock, RwLock};
use crate::buses::BusId;
use crate::command::SoundHandle;
use crate::manager::AudioSystem;

static GLOBAL_AUDIO: OnceLock<RwLock<Option<Arc<AudioSystem>>>> = OnceLock::new();

fn get_audio_cell() -> &'static RwLock<Option<Arc<AudioSystem>>> {
    GLOBAL_AUDIO.get_or_init(|| RwLock::new(None))
}

pub fn register_global_audio_system(system: Arc<AudioSystem>) {
    if let Ok(mut cell) = get_audio_cell().write() {
        *cell = Some(system);
    }
}

pub fn get_global_audio_system() -> Option<Arc<AudioSystem>> {
    get_audio_cell().read().ok().and_then(|c| c.clone())
}

/// # Safety
/// `clip_utf8` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo) y legible durante la llamada; la función
/// comprueba el null y valida el UTF-8.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_play_2d(
    clip_utf8: *const c_char,
    volume: f32,
    pitch: f32,
    looping: bool,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    if let Some(sys) = get_global_audio_system() {
        sys.play_2d(clip_str, volume, pitch, looping)
    } else {
        0
    }
}

/// # Safety
/// `clip_utf8` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo) y legible durante la llamada; la función
/// comprueba el null y valida el UTF-8.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_play_3d(
    clip_utf8: *const c_char,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    volume: f32,
    pitch: f32,
    looping: bool,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    if let Some(sys) = get_global_audio_system() {
        sys.play_3d(clip_str, [pos_x, pos_y, pos_z], volume, pitch, looping)
    } else {
        0
    }
}

/// Consulta los metadatos de un clip ya cargado (fachada F2:
/// `AudioClip.length/samples/channels/frequency` en C#). Devuelve
/// `false` si el clip aún no se ha cargado o no existe; en ese caso
/// las salidas no se tocan.
///
/// # Safety
/// `clip_utf8` debe ser null o una cadena C válida; las salidas
/// deben ser null o punteros escribibles válidos durante la llamada.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_clip_info(
    clip_utf8: *const c_char,
    out_duration_secs: *mut f32,
    out_samples: *mut u64,
    out_channels: *mut u32,
    out_frequency: *mut u32,
) -> bool {
    if clip_utf8.is_null() {
        return false;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return false,
    };
    let Some(info) = crate::clip_info(clip_str) else {
        return false;
    };
    if !out_duration_secs.is_null() {
        *out_duration_secs = info.duration_secs;
    }
    if !out_samples.is_null() {
        *out_samples = info.samples;
    }
    if !out_channels.is_null() {
        *out_channels = info.channels;
    }
    if !out_frequency.is_null() {
        *out_frequency = info.sample_rate;
    }
    true
}

/// Resuelve un nombre de bus del puente C# (auditoría C6): un nombre
/// desconocido avisa y cae a Sfx (antes el bus ni siquiera cruzaba).
fn bus_desde_puente(bus_utf8: *const c_char) -> BusId {
    if bus_utf8.is_null() {
        return BusId::Sfx;
    }
    match unsafe { CStr::from_ptr(bus_utf8) }.to_str() {
        Ok(nombre) => BusId::from_name(nombre).unwrap_or_else(|| {
            // Una vez por nombre: un mixer importado sin conversor
            // (p. ej. NeoFpsAudioMixer) avisaba en cada reproducción.
            static AVISADOS: std::sync::LazyLock<
                std::sync::Mutex<std::collections::HashSet<String>>,
            > = std::sync::LazyLock::new(|| {
                std::sync::Mutex::new(std::collections::HashSet::new())
            });
            if AVISADOS
                .lock()
                .map(|mut a| a.insert(nombre.to_string()))
                .unwrap_or(true)
            {
                log::warn!("Audio: bus desconocido '{nombre}' desde C#; se usa Sfx.");
            }
            BusId::Sfx
        }),
        Err(_) => BusId::Sfx,
    }
}

/// # Safety
/// `clip_utf8` y `bus_utf8` deben ser null o apuntar a cadenas C
/// válidas (terminadas en nulo) y legibles durante la llamada; la
/// función comprueba los null y valida el UTF-8.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_play_2d_on_bus(
    clip_utf8: *const c_char,
    bus_utf8: *const c_char,
    volume: f32,
    pitch: f32,
    looping: bool,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let bus = bus_desde_puente(bus_utf8);
    if let Some(sys) = get_global_audio_system() {
        sys.play_2d_on_bus(clip_str, volume, pitch, looping, bus)
    } else {
        0
    }
}

/// # Safety
/// `clip_utf8` y `bus_utf8` deben ser null o apuntar a cadenas C
/// válidas (terminadas en nulo) y legibles durante la llamada; la
/// función comprueba los null y valida el UTF-8.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_play_3d_on_bus(
    clip_utf8: *const c_char,
    bus_utf8: *const c_char,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    volume: f32,
    pitch: f32,
    looping: bool,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let bus = bus_desde_puente(bus_utf8);
    if let Some(sys) = get_global_audio_system() {
        sys.play_3d_on_bus(clip_str, [pos_x, pos_y, pos_z], volume, pitch, looping, bus)
    } else {
        0
    }
}

/// # Safety
/// No dereferencia punteros: forma parte de la superficie FFI
/// (por eso es `unsafe extern`) y admite cualquier `handle`.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_set_source_position(
    handle: SoundHandle,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
) {
    if let Some(sys) = get_global_audio_system() {
        sys.set_source_position(handle, [pos_x, pos_y, pos_z]);
    }
}

/// # Safety
/// No dereferencia punteros: forma parte de la superficie FFI
/// (por eso es `unsafe extern`) y admite cualquier valor.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_set_listener_transform(
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    rot_x: f32,
    rot_y: f32,
    rot_z: f32,
    rot_w: f32,
) {
    if let Some(sys) = get_global_audio_system() {
        sys.set_listener_transform([pos_x, pos_y, pos_z], [rot_x, rot_y, rot_z, rot_w]);
    }
}

/// # Safety
/// No dereferencia punteros: forma parte de la superficie FFI
/// (por eso es `unsafe extern`) y admite cualquier `handle`.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_stop(handle: SoundHandle) {
    if let Some(sys) = get_global_audio_system() {
        sys.stop(handle);
    }
}


/// # Safety
/// No dereferencia punteros: forma parte de la superficie FFI
/// (por eso es `unsafe extern`) y admite cualquier `handle`.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_pause(handle: SoundHandle) {
    if let Some(sys) = get_global_audio_system() {
        sys.pause(handle);
    }
}

/// # Safety
/// No dereferencia punteros: forma parte de la superficie FFI
/// (por eso es `unsafe extern`) y admite cualquier `handle`.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_resume(handle: SoundHandle) {
    if let Some(sys) = get_global_audio_system() {
        sys.resume(handle);
    }
}

/// Filtros de una fuente tal como cruzan el puente C# (.150).
/// `flags`: 1 low-pass, 2 high-pass, 4 distorsión, 8 reverb,
/// 16 eco. Solo se leen los campos del filtro marcado; el resto
/// puede venir a cero. Espejo exacto de `FiltrosFuenteFfi` en C#.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FiltrosFuenteFfi {
    pub flags: u32,
    pub low_cutoff: f32,
    pub low_q: f32,
    pub high_cutoff: f32,
    pub high_q: f32,
    pub distortion_level: f32,
    pub reverb_decay_time: f32,
    pub reverb_room: f32,
    pub reverb_level: f32,
    pub reverb_decay_hf_ratio: f32,
    pub echo_delay_ms: f32,
    pub echo_decay_ratio: f32,
    pub echo_dry_mix: f32,
    pub echo_wet_mix: f32,
}

impl From<FiltrosFuenteFfi> for crate::filtros::FiltrosFuente {
    fn from(f: FiltrosFuenteFfi) -> Self {
        crate::filtros::FiltrosFuente {
            low_pass: (f.flags & 1 != 0).then_some((f.low_cutoff, f.low_q)),
            high_pass: (f.flags & 2 != 0).then_some((f.high_cutoff, f.high_q)),
            distortion: (f.flags & 4 != 0).then_some(f.distortion_level),
            reverb: (f.flags & 8 != 0).then_some(crate::filtros::ReverbParams {
                decay_time: f.reverb_decay_time,
                room: f.reverb_room,
                reverb_level: f.reverb_level,
                decay_hf_ratio: f.reverb_decay_hf_ratio,
            }),
            echo: (f.flags & 16 != 0).then_some(crate::filtros::EchoParams {
                delay_ms: f.echo_delay_ms,
                decay_ratio: f.echo_decay_ratio,
                dry_mix: f.echo_dry_mix,
                wet_mix: f.echo_wet_mix,
            }),
        }
        .acotados()
    }
}

fn filtros_desde_puente(filtros: *const FiltrosFuenteFfi) -> crate::filtros::FiltrosFuente {
    if filtros.is_null() {
        return crate::filtros::FiltrosFuente::default();
    }
    // SAFETY: el contrato del puente exige un puntero legible a la
    // struct durante la llamada (o null, ya comprobado).
    crate::filtros::FiltrosFuente::from(unsafe { *filtros })
}

/// Reproduce en 2D con la cadena de filtros del GameObject ya
/// montada (.150). Como `glass_audio_play_2d_on_bus` + filtros.
///
/// # Safety
/// `clip_utf8`/`bus_utf8` null o cadenas C válidas; `filtros` null
/// o puntero legible a `FiltrosFuenteFfi` durante la llamada.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_play_2d_on_bus_filtros(
    clip_utf8: *const c_char,
    bus_utf8: *const c_char,
    volume: f32,
    pitch: f32,
    looping: bool,
    filtros: *const FiltrosFuenteFfi,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let bus = bus_desde_puente(bus_utf8);
    if let Some(sys) = get_global_audio_system() {
        sys.play_2d_con_filtros(
            clip_str,
            crate::backend::Play2dParams {
                volume,
                pitch,
                looping,
                bus,
                filtros: filtros_desde_puente(filtros),
            },
        )
    } else {
        0
    }
}

/// Reproduce en 3D con la cadena de filtros del GameObject ya
/// montada (.150). Como `glass_audio_play_3d_on_bus` + filtros.
///
/// # Safety
/// `clip_utf8`/`bus_utf8` null o cadenas C válidas; `filtros` null
/// o puntero legible a `FiltrosFuenteFfi` durante la llamada.
#[no_mangle]
#[allow(clippy::too_many_arguments)] // espejo FFI del puente C#: los argumentos son el contrato
pub unsafe extern "C" fn glass_audio_play_3d_on_bus_filtros(
    clip_utf8: *const c_char,
    bus_utf8: *const c_char,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    volume: f32,
    pitch: f32,
    looping: bool,
    filtros: *const FiltrosFuenteFfi,
) -> SoundHandle {
    if clip_utf8.is_null() {
        return 0;
    }
    let clip_str = match CStr::from_ptr(clip_utf8).to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let bus = bus_desde_puente(bus_utf8);
    if let Some(sys) = get_global_audio_system() {
        sys.play_3d_con_filtros(
            clip_str,
            crate::backend::Play3dParams {
                position: [pos_x, pos_y, pos_z],
                volume,
                pitch,
                looping,
                bus,
                filtros: filtros_desde_puente(filtros),
            },
        )
    } else {
        0
    }
}

/// Aplica en caliente los filtros del GameObject a una fuente viva.
///
/// # Safety
/// `filtros` null o puntero legible a `FiltrosFuenteFfi` durante
/// la llamada; admite cualquier `handle`.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_set_source_filters(
    handle: SoundHandle,
    filtros: *const FiltrosFuenteFfi,
) {
    if let Some(sys) = get_global_audio_system() {
        sys.set_source_filters(handle, filtros_desde_puente(filtros));
    }
}

/// Aplica los filtros del GameObject del AudioListener: procesan
/// todo lo que llega al oyente, como en Unity.
///
/// # Safety
/// `filtros` null o puntero legible a `FiltrosFuenteFfi` durante
/// la llamada.
#[no_mangle]
pub unsafe extern "C" fn glass_audio_set_listener_filters(filtros: *const FiltrosFuenteFfi) {
    if let Some(sys) = get_global_audio_system() {
        sys.set_listener_filters(filtros_desde_puente(filtros));
    }
}
