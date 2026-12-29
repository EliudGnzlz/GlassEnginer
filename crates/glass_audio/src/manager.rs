use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use crate::backend::{AudioBackend, KiraBackend, NullBackend, Play2dParams, Play3dParams};
use crate::buses::{BusId, BusMixer, BusSnapshot};
use crate::command::{AudioCommand, CommandQueue, SoundHandle};
use crate::filtros::FiltrosFuente;
use crate::procedural::{beep_440, beep_880};

/// Espejo en el hilo principal de una fuente viva: lo mantiene el
/// propio AudioSystem al encolar comandos, para consultar buses y
/// oclusión sin pasar por la cola de audio.
#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub bus: BusId,
    pub position: Option<[f32; 3]>,
    pub occluded: bool,
    /// Filtros del GameObject aplicados a la fuente (.150).
    pub filtros: FiltrosFuente,
}

/// Registro de clips de disco: nombre → (ruta, tamaño, mtime).
type ClipsDeDisco = HashMap<String, (PathBuf, u64, Option<std::time::SystemTime>)>;

pub struct AudioSystem {
    command_queue: Arc<CommandQueue>,
    next_handle: Arc<AtomicU64>,
    shutdown_flag: Arc<AtomicBool>,
    thread_handle: Option<JoinHandle<()>>,
    pub is_null_backend: bool,
    mixer: Arc<Mutex<BusMixer>>,
    sources: Arc<Mutex<HashMap<SoundHandle, SourceInfo>>>,
    clock_start: Instant,
    /// Clips registrados desde disco por nombre: (ruta, tamaño, mtime).
    /// Permite reescanear el proyecto al abrirlo y al entrar en Play
    /// sin releer ni redecodificar los que no cambiaron.
    clips_de_disco: Mutex<ClipsDeDisco>,
}

impl Default for AudioSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioSystem {
    pub fn new() -> Self {
        let command_queue = Arc::new(CommandQueue::new(512));
        let next_handle = Arc::new(AtomicU64::new(1));
        let shutdown_flag = Arc::new(AtomicBool::new(false));

        let queue_clone = command_queue.clone();
        let shutdown_clone = shutdown_flag.clone();

        // Attempt to initialize Kira backend with CPAL
        let (mut backend, is_null): (Box<dyn AudioBackend>, bool) = match KiraBackend::try_new() {
            Ok(kira) => {
                log::info!("glass_audio: Backend Kira (CPAL) inicializado exitosamente.");
                (Box::new(kira), false)
            }
            Err(e) => {
                log::warn!("glass_audio: Dispositivo de audio hardware no disponible ({}). Usando NullBackend headless.", e);
                (Box::new(NullBackend::new()), true)
            }
        };

        // Preload standard procedural tones
        backend.load_clip("beep_440", beep_440());
        backend.load_clip("beep_880", beep_880());

        // Spawn high-priority decoupled audio thread
        let mixer = Arc::new(Mutex::new(BusMixer::new()));
        let sources: Arc<Mutex<HashMap<SoundHandle, SourceInfo>>> = Arc::new(Mutex::new(HashMap::new()));
        let clock_start = Instant::now();
        let backend_clock = Instant::now();
        let thread_handle = thread::Builder::new()
            .name("glass_audio_thread".to_string())
            .spawn(move || {
                glass_hilo_crash::preparar_hilo_actual();
                log::info!("glass_audio: Hilo de audio desacoplado iniciado.");
                while !shutdown_clone.load(Ordering::Relaxed) {
                    let mut processed = 0;
                    while let Some(cmd) = queue_clone.pop() {
                        processed += 1;
                        match cmd {
                            AudioCommand::LoadClip { name, wav_bytes } => {
                                backend.load_clip(&name, wav_bytes);
                            }
                            AudioCommand::Play2D { name, volume, pitch, looping, bus, filtros, handle } => {
                                backend.play_2d(&name, crate::backend::Play2dParams { volume, pitch, looping, bus, filtros }, handle);
                            }
                            AudioCommand::Play3D { name, position, volume, pitch, looping, bus, filtros, handle } => {
                                backend.play_3d(&name, crate::backend::Play3dParams { position, volume, pitch, looping, bus, filtros }, handle);
                            }
                            AudioCommand::SetSourceFilters { handle, filtros } => {
                                backend.set_source_filters(handle, filtros);
                            }
                            AudioCommand::SetListenerFilters { filtros } => {
                                backend.set_listener_filters(filtros);
                            }
                            AudioCommand::SetSourcePosition { handle, position } => {
                                backend.set_source_position(handle, position);
                            }
                            AudioCommand::SetListenerTransform { position, orientation } => {
                                backend.set_listener_transform(position, orientation);
                            }
                            AudioCommand::Pause { handle } => {
                                backend.pause(handle);
                            }
                            AudioCommand::Resume { handle } => {
                                backend.resume(handle);
                            }
                            AudioCommand::Stop { handle } => {
                                backend.stop(handle);
                            }
                            AudioCommand::StopAll => {
                                backend.stop_all();
                            }
                            AudioCommand::SetBusVolume { bus, volume } => {
                                backend.set_bus_volume(bus, volume);
                            }
                            AudioCommand::DuckBus { bus, amount, duration_secs } => {
                                backend.duck_bus(bus, amount, duration_secs, backend_clock.elapsed().as_secs_f64());
                            }
                            AudioCommand::SetSourceOcclusion { handle, occluded } => {
                                backend.set_source_occlusion(handle, occluded);
                            }
                        }
                    }

                    backend.tick(backend_clock.elapsed().as_secs_f64());
                    if processed == 0 {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
                backend.stop_all();
                log::info!("glass_audio: Hilo de audio desacoplado finalizado.");
            })
            .expect("Fallo al crear hilo de audio");

        Self {
            command_queue,
            next_handle,
            shutdown_flag,
            thread_handle: Some(thread_handle),
            is_null_backend: is_null,
            mixer,
            sources,
            clock_start,
            clips_de_disco: Mutex::new(HashMap::new()),
        }
    }

    fn generate_handle(&self) -> SoundHandle {
        self.next_handle.fetch_add(1, Ordering::Relaxed)
    }

    pub fn load_clip(&self, name: impl Into<String>, wav_bytes: Vec<u8>) {
        self.command_queue.push(AudioCommand::LoadClip {
            name: name.into(),
            wav_bytes,
        });
    }

    /// Registra en el sistema todos los clips de audio que haya bajo
    /// `raiz` (recursivo), con el nombre del fichero sin extensión —
    /// la identidad por la que C# los reproduce (`AudioClip.name`).
    ///
    /// Antes la app solo escaneaba `assets/audio/` al arrancar: un
    /// paquete importado deja sus clips en la ruta espejo del paquete
    /// (p. ej. `Assets/NeoFPS/.../Sounds/draw.wav`) y nunca se
    /// registraban, así que reproducirlos daba «clip no encontrado».
    /// El mecanismo general es registrar los clips DEL PROYECTO al
    /// abrirlo y al entrar en Play, estén donde estén bajo sus assets.
    ///
    /// Devuelve cuántos clips se cargaron o recargaron en esta pasada;
    /// los que no cambiaron desde el último escaneo (misma ruta,
    /// tamaño y mtime) no se releen.
    pub fn registrar_clips_de(&self, raiz: &Path) -> usize {
        let mut cargados = 0_usize;
        for (nombre, ruta) in buscar_clips_en(raiz) {
            let huella = std::fs::metadata(&ruta)
                .map(|m| (ruta.clone(), m.len(), m.modified().ok()))
                .unwrap_or_else(|_| (ruta.clone(), 0, None));
            {
                let Ok(registro) = self.clips_de_disco.lock() else {
                    continue;
                };
                if registro.get(&nombre) == Some(&huella) {
                    continue;
                }
            }
            match std::fs::read(&ruta) {
                Ok(bytes) => {
                    self.load_clip(nombre.clone(), bytes);
                    if let Ok(mut registro) = self.clips_de_disco.lock() {
                        registro.insert(nombre, huella);
                    }
                    cargados += 1;
                }
                Err(e) => {
                    log::warn!("Audio: no se pudo leer el clip {}: {e}", ruta.display());
                }
            }
        }
        if cargados > 0 {
            log::info!(
                "Audio: {cargados} clip(s) registrados desde {}",
                raiz.display()
            );
        }
        cargados
    }

    pub fn play_2d(&self, name: impl Into<String>, volume: f32, pitch: f32, looping: bool) -> SoundHandle {
        self.play_2d_on_bus(name, volume, pitch, looping, BusId::Sfx)
    }

    pub fn play_2d_on_bus(&self, name: impl Into<String>, volume: f32, pitch: f32, looping: bool, bus: BusId) -> SoundHandle {
        self.play_2d_con_filtros(name, Play2dParams { volume, pitch, looping, bus, filtros: FiltrosFuente::default() })
    }

    /// Como `play_2d_on_bus` pero la fuente nace con la cadena de
    /// filtros de su GameObject ya montada (.150).
    pub fn play_2d_con_filtros(&self, name: impl Into<String>, params: Play2dParams) -> SoundHandle {
        let Play2dParams { volume, pitch, looping, bus, filtros } = params;
        let filtros = filtros.acotados();
        let handle = self.generate_handle();
        self.command_queue.push(AudioCommand::Play2D {
            name: name.into(),
            volume,
            pitch,
            looping,
            bus,
            filtros,
            handle,
        });
        if let Ok(mut sources) = self.sources.lock() {
            sources.insert(handle, SourceInfo { bus, position: None, occluded: false, filtros });
        }
        handle
    }

    pub fn play_3d(&self, name: impl Into<String>, position: [f32; 3], volume: f32, pitch: f32, looping: bool) -> SoundHandle {
        self.play_3d_on_bus(name, position, volume, pitch, looping, BusId::Sfx)
    }

    pub fn play_3d_on_bus(&self, name: impl Into<String>, position: [f32; 3], volume: f32, pitch: f32, looping: bool, bus: BusId) -> SoundHandle {
        self.play_3d_con_filtros(name, Play3dParams { position, volume, pitch, looping, bus, filtros: FiltrosFuente::default() })
    }

    /// Como `play_3d_on_bus` pero la fuente nace con la cadena de
    /// filtros de su GameObject ya montada (.150).
    pub fn play_3d_con_filtros(&self, name: impl Into<String>, params: Play3dParams) -> SoundHandle {
        let Play3dParams { position, volume, pitch, looping, bus, filtros } = params;
        let filtros = filtros.acotados();
        let handle = self.generate_handle();
        self.command_queue.push(AudioCommand::Play3D {
            name: name.into(),
            position,
            volume,
            pitch,
            looping,
            bus,
            filtros,
            handle,
        });
        if let Ok(mut sources) = self.sources.lock() {
            sources.insert(handle, SourceInfo { bus, position: Some(position), occluded: false, filtros });
        }
        handle
    }

    /// Aplica en caliente los filtros del GameObject a una fuente
    /// viva (propiedad o `enabled` cambiados durante Play).
    pub fn set_source_filters(&self, handle: SoundHandle, filtros: FiltrosFuente) {
        let filtros = filtros.acotados();
        if let Ok(mut sources) = self.sources.lock() {
            if let Some(info) = sources.get_mut(&handle) {
                info.filtros = filtros;
            }
        }
        self.command_queue.push(AudioCommand::SetSourceFilters { handle, filtros });
    }

    /// Filtros del GameObject del AudioListener (procesan todo).
    pub fn set_listener_filters(&self, filtros: FiltrosFuente) {
        self.command_queue.push(AudioCommand::SetListenerFilters {
            filtros: filtros.acotados(),
        });
    }

    pub fn set_source_position(&self, handle: SoundHandle, position: [f32; 3]) {
        self.command_queue.push(AudioCommand::SetSourcePosition { handle, position });
        if let Ok(mut sources) = self.sources.lock() {
            if let Some(info) = sources.get_mut(&handle) {
                if info.position.is_some() {
                    info.position = Some(position);
                }
            }
        }
    }

    pub fn set_listener_transform(&self, position: [f32; 3], orientation: [f32; 4]) {
        self.command_queue.push(AudioCommand::SetListenerTransform { position, orientation });
    }

    pub fn stop(&self, handle: SoundHandle) {
        self.command_queue.push(AudioCommand::Stop { handle });
        if let Ok(mut sources) = self.sources.lock() {
            sources.remove(&handle);
        }
    }

    /// Pausa la fuente. Sigue registrada en `sources`: pausar no la retira.
    pub fn pause(&self, handle: SoundHandle) {
        self.command_queue.push(AudioCommand::Pause { handle });
    }

    /// Reanuda una fuente pausada.
    pub fn resume(&self, handle: SoundHandle) {
        self.command_queue.push(AudioCommand::Resume { handle });
    }

    pub fn stop_all(&self) {
        self.command_queue.push(AudioCommand::StopAll);
        if let Ok(mut sources) = self.sources.lock() {
            sources.clear();
        }
    }

    /// Fija el volumen base de un bus (0.0..=1.0) y lo refleja en el espejo.
    pub fn set_bus_volume(&self, bus: BusId, volume: f32) {
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.set_volume(bus, volume);
        }
        self.command_queue.push(AudioCommand::SetBusVolume { bus, volume });
    }

    /// Dispara el ducking de un bus: baja su volumen efectivo al factor
    /// `amount` durante `duration_secs` segundos.
    pub fn duck_bus(&self, bus: BusId, amount: f32, duration_secs: f32) {
        let now = self.clock_start.elapsed().as_secs_f64();
        if let Ok(mut mixer) = self.mixer.lock() {
            mixer.duck(bus, amount, duration_secs, now);
        }
        self.command_queue.push(AudioCommand::DuckBus { bus, amount, duration_secs });
    }

    /// Marca la oclusión de una fuente 3D (low-pass en el backend).
    pub fn set_source_occlusion(&self, handle: SoundHandle, occluded: bool) {
        if let Ok(mut sources) = self.sources.lock() {
            if let Some(info) = sources.get_mut(&handle) {
                info.occluded = occluded;
            }
        }
        self.command_queue.push(AudioCommand::SetSourceOcclusion { handle, occluded });
    }

    /// Foto de los tres buses según el espejo del manager.
    pub fn bus_snapshot(&self) -> [BusSnapshot; 3] {
        let now = self.clock_start.elapsed().as_secs_f64();
        match self.mixer.lock() {
            Ok(mixer) => mixer.snapshot(now),
            Err(_) => BusMixer::new().snapshot(now),
        }
    }

    /// Fuentes 3D vivas según el espejo: (handle, posición).
    pub fn live_3d_sources(&self) -> Vec<(SoundHandle, [f32; 3])> {
        match self.sources.lock() {
            Ok(sources) => sources
                .iter()
                .filter_map(|(h, info)| info.position.map(|p| (*h, p)))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Copia del espejo de fuentes vivas para inspección (MCP).
    pub fn sources_snapshot(&self) -> Vec<(SoundHandle, SourceInfo)> {
        match self.sources.lock() {
            Ok(sources) => sources.iter().map(|(h, info)| (*h, info.clone())).collect(),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for AudioSystem {
    fn drop(&mut self) {
        self.shutdown_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Extensiones de clip que el backend sabe decodificar (kira/symphonia).
/// AIFF no está: kira 0.10 no trae códec AIFF; el importador lo sigue
/// declarando NoConvertido en vez de copiarlo a un silencio.
pub const EXTENSIONES_CLIP: [&str; 4] = ["wav", "mp3", "ogg", "flac"];

/// Busca clips de audio bajo `raiz` (recursivo, sin seguir enlaces a
/// carpetas ni entrar en carpetas ocultas) y devuelve pares
/// (nombre sin extensión, ruta) ordenados por ruta. Si dos clips de
/// carpetas distintas comparten nombre, gana el primero en orden de
/// ruta y se avisa: la identidad del clip en C# es su nombre, así que
/// no pueden coexistir dos con el mismo.
pub fn buscar_clips_en(raiz: &Path) -> Vec<(String, PathBuf)> {
    let mut encontrados: Vec<PathBuf> = Vec::new();
    let mut pendientes = vec![raiz.to_path_buf()];
    while let Some(dir) = pendientes.pop() {
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            let es_dir = entrada
                .file_type()
                .map(|t| t.is_dir())
                .unwrap_or(false);
            if es_dir {
                let oculta = entrada
                    .file_name()
                    .to_str()
                    .map(|n| n.starts_with('.'))
                    .unwrap_or(false);
                if !oculta {
                    pendientes.push(ruta);
                }
            } else if ruta
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| {
                    EXTENSIONES_CLIP
                        .iter()
                        .any(|ext| e.eq_ignore_ascii_case(ext))
                })
                .unwrap_or(false)
            {
                encontrados.push(ruta);
            }
        }
    }
    encontrados.sort();

    let mut clips: Vec<(String, PathBuf)> = Vec::new();
    for ruta in encontrados {
        let Some(nombre) = ruta.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some((_, previa)) = clips.iter().find(|(n, _)| n == nombre) {
            log::warn!(
                "Audio: dos clips se llaman '{nombre}' ({} y {}); se registra el primero.",
                previa.display(),
                ruta.display()
            );
            continue;
        }
        clips.push((nombre.to_string(), ruta));
    }
    clips
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glass_audio_{nombre}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Sonda del defecto: un clip importado vive en la ruta espejo del
    /// paquete, FUERA de `assets/audio/`, y debe registrarse igual.
    /// También entran mp3/ogg/flac y no entran otros ficheros.
    #[test]
    fn registra_clips_fuera_de_assets_audio() {
        let raiz = dir_temporal("fuera_de_audio");
        let sonidos = raiz.join("NeoFPS").join("Sounds");
        let musica = raiz.join("Musica");
        std::fs::create_dir_all(&sonidos).unwrap();
        std::fs::create_dir_all(&musica).unwrap();
        // WAV real (el beep procedural) en ruta espejo de paquete.
        std::fs::write(
            sonidos.join("sonda_draw.wav"),
            crate::procedural::beep_440(),
        )
        .unwrap();
        std::fs::write(musica.join("sonda_tema.ogg"), b"OggS").unwrap();
        std::fs::write(musica.join("sonda_voz.mp3"), b"ID3").unwrap();
        std::fs::write(musica.join("sonda_ambiente.flac"), b"fLaC").unwrap();
        std::fs::write(sonidos.join("notas.txt"), b"no es audio").unwrap();

        let encontrados = buscar_clips_en(&raiz);
        let nombres: Vec<&str> = encontrados.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            nombres,
            vec![
                "sonda_ambiente",
                "sonda_tema",
                "sonda_voz",
                "sonda_draw"
            ],
            "clips hallados bajo la raíz del proyecto: {encontrados:?}"
        );

        let sistema = AudioSystem::new();
        assert_eq!(sistema.registrar_clips_de(&raiz), 4);
        // El backend decodifica en su hilo: el clip WAV de la ruta
        // espejo debe quedar consultable por nombre (condición real,
        // no un true escrito).
        let limite = Instant::now() + Duration::from_secs(5);
        let mut info = None;
        while Instant::now() < limite {
            info = crate::clip_info("sonda_draw");
            if info.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let info = info.expect("sonda_draw no quedó registrado por nombre");
        assert!(info.duration_secs > 0.0, "duración medida: {info:?}");
        assert!(info.sample_rate > 0, "sample rate medido: {info:?}");

        // Reescanear sin cambios no recarga nada (entrar en Play).
        assert_eq!(sistema.registrar_clips_de(&raiz), 0);
        // Un clip que cambia en disco sí se recarga.
        let mut bytes = crate::procedural::beep_440();
        bytes.push(0);
        std::fs::write(sonidos.join("sonda_draw.wav"), bytes).unwrap();
        assert_eq!(sistema.registrar_clips_de(&raiz), 1);

        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn nombre_duplicado_gana_el_primero_por_ruta() {
        let raiz = dir_temporal("duplicado");
        for sub in ["a", "b"] {
            let dir = raiz.join(sub);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("sonda_dup.wav"), crate::procedural::beep_440()).unwrap();
        }
        let encontrados = buscar_clips_en(&raiz);
        assert_eq!(encontrados.len(), 1);
        assert!(encontrados[0].1.ends_with("a/sonda_dup.wav"));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
