use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use kira::{
    listener::ListenerHandle,
    sound::{
        static_sound::{StaticSoundData, StaticSoundHandle},
        PlaybackState,
    },
    track::{
        MainTrackBuilder, SpatialTrackBuilder, SpatialTrackHandle, TrackBuilder, TrackHandle,
    },
    effect::{
        delay::{DelayBuilder, DelayHandle},
        distortion::{DistortionBuilder, DistortionHandle},
        filter::{FilterBuilder, FilterHandle, FilterMode},
        reverb::{ReverbBuilder, ReverbHandle},
    },
    AudioManager, AudioManagerSettings, Capacities, Decibels, DefaultBackend, Mix, PlaybackRate, Tween,
};
use crate::buses::{BusId, BusMixer};
use crate::command::SoundHandle;
use crate::filtros::{cola_segundos, distortion_a_kira, echo_feedback_db, echo_mix_kira, echo_silencia, reverb_a_kira, FiltrosFuente};

/// Parameters of a 3D playback request to a backend, grouped so
/// `play_3d` does not take them loose (Clippy too_many_arguments).
#[derive(Debug, Clone, Copy)]
pub struct Play3dParams {
    pub position: [f32; 3],
    pub volume: f32,
    pub pitch: f32,
    pub looping: bool,
    pub bus: BusId,
    /// Filtros del GameObject de la fuente (mecanismo Unity .150).
    pub filtros: FiltrosFuente,
}

/// Parámetros de una reproducción 2D, agrupados como los 3D.
#[derive(Debug, Clone, Copy)]
pub struct Play2dParams {
    pub volume: f32,
    pub pitch: f32,
    pub looping: bool,
    pub bus: BusId,
    pub filtros: FiltrosFuente,
}

/// Handles vivos de la cadena de efectos de una fuente. Cada efecto
/// nace siempre en la pista de la fuente, en neutro si el filtro no
/// está en el GameObject (mix seco / cutoff abierto), para que un
/// cambio de propiedad o un `enabled` en caliente se aplique sin
/// recrear la pista.
struct CadenaEfectos {
    low_pass: FilterHandle,
    high_pass: FilterHandle,
    distortion: DistortionHandle,
    reverb: ReverbHandle,
    echo: DelayHandle,
}

impl CadenaEfectos {
    /// Aplica los filtros (ya acotados) a los handles vivos. El
    /// delay del eco es el único parámetro que kira fija al crear
    /// el efecto: cambiar `AudioEchoFilter.delay` en caliente
    /// surte efecto en la siguiente reproducción (declarado).
    fn aplicar(&mut self, f: FiltrosFuente) {
        let t = Tween::default();
        match f.low_pass {
            Some((cutoff, q)) => {
                self.low_pass.set_cutoff(f64::from(cutoff), t);
                self.low_pass.set_resonance(f64::from(q), t);
                self.low_pass.set_mix(Mix::WET, t);
            }
            None => self.low_pass.set_mix(Mix::DRY, t),
        }
        match f.high_pass {
            Some((cutoff, q)) => {
                self.high_pass.set_cutoff(f64::from(cutoff), t);
                self.high_pass.set_resonance(f64::from(q), t);
                self.high_pass.set_mix(Mix::WET, t);
            }
            None => self.high_pass.set_mix(Mix::DRY, t),
        }
        match f.distortion {
            Some(nivel) => {
                let (drive_db, mix) = distortion_a_kira(nivel);
                self.distortion.set_drive(Decibels(drive_db as f32), t);
                self.distortion.set_mix(Mix(mix), t);
            }
            None => self.distortion.set_mix(Mix::DRY, t),
        }
        match f.reverb {
            Some(r) => {
                let (feedback, damping, mix) = reverb_a_kira(r);
                self.reverb.set_feedback(feedback, t);
                self.reverb.set_damping(damping, t);
                self.reverb.set_mix(Mix(mix), t);
            }
            None => self.reverb.set_mix(Mix::DRY, t),
        }
        match f.echo {
            Some(e) => {
                self.echo.set_feedback(Decibels(echo_feedback_db(e.decay_ratio) as f32), t);
                self.echo.set_mix(Mix(echo_mix_kira(e)), t);
            }
            None => self.echo.set_mix(Mix::DRY, t),
        }
    }
}

/// Monta la cadena en un builder de pista (sub o espacial comparten
/// `add_effect`).
macro_rules! montar_cadena {
    ($builder:expr, $filtros:expr) => {{
        let f: FiltrosFuente = $filtros;
        let low_pass = $builder.add_effect(
            FilterBuilder::new()
                .mode(FilterMode::LowPass)
                .cutoff(f64::from(f.low_pass.map(|(c, _)| c).unwrap_or(22_000.0)))
                .resonance(f64::from(f.low_pass.map(|(_, q)| q).unwrap_or(1.0)))
                .mix(if f.low_pass.is_some() { Mix::WET } else { Mix::DRY }),
        );
        let high_pass = $builder.add_effect(
            FilterBuilder::new()
                .mode(FilterMode::HighPass)
                .cutoff(f64::from(f.high_pass.map(|(c, _)| c).unwrap_or(10.0)))
                .resonance(f64::from(f.high_pass.map(|(_, q)| q).unwrap_or(1.0)))
                .mix(if f.high_pass.is_some() { Mix::WET } else { Mix::DRY }),
        );
        let (drive_db, dist_mix) = f.distortion.map(distortion_a_kira).unwrap_or((0.0, 0.0));
        let distortion = $builder.add_effect(
            DistortionBuilder::new()
                .drive(Decibels(drive_db as f32))
                .mix(Mix(dist_mix)),
        );
        let (feedback, damping, reverb_mix) =
            f.reverb.map(reverb_a_kira).unwrap_or((0.5, 0.5, 0.0));
        let reverb = $builder.add_effect(
            ReverbBuilder::new()
                .feedback(feedback)
                .damping(damping)
                .mix(Mix(reverb_mix)),
        );
        let echo = $builder.add_effect(
            DelayBuilder::new()
                .delay_time(std::time::Duration::from_millis(
                    f.echo.map(|e| e.delay_ms as u64).unwrap_or(500),
                ))
                .feedback(Decibels(
                    f.echo.map(|e| echo_feedback_db(e.decay_ratio)).unwrap_or(-60.0) as f32,
                ))
                .mix(f.echo.map(|e| Mix(echo_mix_kira(e))).unwrap_or(Mix::DRY)),
        );
        CadenaEfectos { low_pass, high_pass, distortion, reverb, echo }
    }};
}

pub trait AudioBackend: Send {
    fn load_clip(&mut self, name: &str, wav_bytes: Vec<u8>) -> bool;
    fn play_2d(&mut self, name: &str, params: Play2dParams, handle: SoundHandle) -> bool;
    fn play_3d(&mut self, name: &str, params: Play3dParams, handle: SoundHandle) -> bool;
    fn set_source_position(&mut self, handle: SoundHandle, position: [f32; 3]);
    fn set_listener_transform(&mut self, position: [f32; 3], orientation: [f32; 4]);
    fn stop(&mut self, handle: SoundHandle);
    /// Pausa la fuente sin retirarla de las fuentes activas.
    fn pause(&mut self, handle: SoundHandle);
    /// Reanuda una fuente pausada.
    fn resume(&mut self, handle: SoundHandle);
    fn stop_all(&mut self);
    fn set_bus_volume(&mut self, bus: BusId, volume: f32);
    fn duck_bus(&mut self, bus: BusId, amount: f32, duration_secs: f32, now: f64);
    fn set_source_occlusion(&mut self, handle: SoundHandle, occluded: bool);
    /// Aplica en caliente los filtros del GameObject a una fuente
    /// viva (cambio de propiedad o de `enabled` durante Play).
    fn set_source_filters(&mut self, handle: SoundHandle, filtros: FiltrosFuente);
    /// Filtros del GameObject del AudioListener: procesan todo lo
    /// que llega al oyente, como en Unity.
    fn set_listener_filters(&mut self, filtros: FiltrosFuente);
    fn tick(&mut self, now: f64);
}

/// Fuente 3D viva en el backend Kira: su pista espacial, el sonido,
/// el filtro low-pass de oclusión y los datos para reescalar su
/// volumen cuando cambia el bus.
struct SpatialSource {
    track: SpatialTrackHandle,
    sound: StaticSoundHandle,
    filter: FilterHandle,
    cadena: CadenaEfectos,
    bus: BusId,
    base_volume: f32,
    filtros: FiltrosFuente,
    parado_desde: Option<std::time::Instant>,
}

/// Fuente 2D viva: su subpista (bajo el bus) con la cadena de
/// efectos del GameObject y el sonido.
struct Fuente2d {
    track: TrackHandle,
    sound: StaticSoundHandle,
    cadena: CadenaEfectos,
    filtros: FiltrosFuente,
    parado_desde: Option<std::time::Instant>,
}

pub struct KiraBackend {
    manager: AudioManager<DefaultBackend>,
    /// Cadena de filtros del AudioListener en la pista principal.
    cadena_listener: CadenaEfectos,
    listener: ListenerHandle,
    clips: HashMap<String, StaticSoundData>,
    active_2d: HashMap<SoundHandle, Fuente2d>,
    active_3d: HashMap<SoundHandle, SpatialSource>,
    music_track: kira::track::TrackHandle,
    sfx_track: kira::track::TrackHandle,
    mixer: BusMixer,
    last_effective: [f32; 3],
    /// Clips ya avisados como no encontrados (una vez por nombre).
    clips_avisados: HashSet<String>,
}

/// Amplitud lineal (0.0..=1.0) a decibelios, el mismo criterio que
/// usa el backend al configurar los sonidos.
fn amplitud_a_db(v: f32) -> Decibels {
    if v <= 0.0001 {
        Decibels::SILENCE
    } else {
        Decibels(20.0 * v.log10())
    }
}

impl KiraBackend {
    pub fn try_new() -> Result<Self, String> {
        // La pista principal nace con la cadena del AudioListener
        // en neutro (.150): todo el audio pasa por ella.
        let mut main_builder = MainTrackBuilder::new();
        let cadena_listener = montar_cadena!(main_builder, FiltrosFuente::default());
        let settings = AudioManagerSettings {
            capacities: Capacities {
                sub_track_capacity: 512,
                listener_capacity: 16,
                ..Default::default()
            },
            main_track_builder: main_builder,
            ..Default::default()
        };
        let mut manager = AudioManager::<DefaultBackend>::new(settings)
            .map_err(|e| format!("Fallo al inicializar CPAL AudioManager: {:?}", e))?;

        let listener = manager
            .add_listener([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0])
            .map_err(|e| format!("Fallo al crear ListenerHandle: {:?}", e))?;

        let music_track = manager
            .add_sub_track(TrackBuilder::new())
            .map_err(|e| format!("Fallo al crear el bus Music: {:?}", e))?;
        let sfx_track = manager
            .add_sub_track(TrackBuilder::new())
            .map_err(|e| format!("Fallo al crear el bus SFX: {:?}", e))?;

        Ok(Self {
            manager,
            cadena_listener,
            listener,
            clips: HashMap::new(),
            active_2d: HashMap::new(),
            active_3d: HashMap::new(),
            music_track,
            sfx_track,
            mixer: BusMixer::new(),
            last_effective: [1.0, 1.0, 1.0],
            clips_avisados: HashSet::new(),
        })
    }
}

impl AudioBackend for KiraBackend {
    fn load_clip(&mut self, name: &str, wav_bytes: Vec<u8>) -> bool {
        match StaticSoundData::from_cursor(Cursor::new(wav_bytes)) {
            Ok(data) => {
                log::info!("glass_audio: Clip '{}' cargado ({:.2} s)", name, data.duration().as_secs_f32());
                // Fachada F2: los metadatos quedan consultables por
                // FFI (AudioClip.length y familia en C#). Kira
                // decodifica a estéreo: 2 canales siempre.
                crate::registrar_clip_info(name, crate::ClipInfo {
                    duration_secs: data.duration().as_secs_f32(),
                    sample_rate: data.sample_rate,
                    channels: 2,
                    samples: data.frames.len() as u64,
                });
                self.clips_avisados.remove(name);
                self.clips.insert(name.to_string(), data);
                true
            }
            Err(e) => {
                log::error!("glass_audio: Error decodificando el clip '{}': {:?}", name, e);
                false
            }
        }
    }

    fn play_2d(&mut self, name: &str, params: Play2dParams, handle: SoundHandle) -> bool {
        let Play2dParams { volume, pitch, looping, bus, filtros } = params;
        let filtros = filtros.acotados();
        let sound_data = match self.clips.get(name) {
            Some(d) => d.clone(),
            None => {
                if self.clips_avisados.insert(name.to_string()) {
                    log::warn!("glass_audio: Clip '{}' no encontrado para reproducir en 2D", name);
                }
                return false;
            }
        };
        let db = amplitud_a_db(volume);
        let mut configured = sound_data
            .volume(db)
            .playback_rate(PlaybackRate(pitch.max(0.05) as f64));
        if looping {
            configured = configured.loop_region(..);
        }
        // Cada fuente 2D nace en su subpista bajo el bus, con la
        // cadena de filtros de su GameObject (.150); el volumen del
        // bus sigue aplicando por encima, como antes.
        let mut builder = TrackBuilder::new();
        let cadena = montar_cadena!(builder, filtros);
        let pista = match bus {
            BusId::Music => self.music_track.add_sub_track(builder),
            BusId::Sfx => self.sfx_track.add_sub_track(builder),
            BusId::Master => self.manager.add_sub_track(builder),
        };
        match pista {
            Ok(mut track) => match track.play(configured) {
                Ok(sound_handle) => {
                    self.active_2d.insert(
                        handle,
                        Fuente2d { track, sound: sound_handle, cadena, filtros, parado_desde: None },
                    );
                    if echo_silencia(filtros) {
                        if let Some(f) = self.active_2d.get_mut(&handle) {
                            f.track.set_volume(Decibels::SILENCE, Tween::default());
                        }
                    }
                    true
                }
                Err(e) => {
                    log::error!("glass_audio: Error al reproducir sonido 2D '{}': {:?}", name, e);
                    false
                }
            },
            Err(e) => {
                log::error!("glass_audio: Error creando subpista 2D '{}': {:?}", name, e);
                false
            }
        }
    }

    fn play_3d(&mut self, name: &str, params: Play3dParams, handle: SoundHandle) -> bool {
        let Play3dParams { position, volume, pitch, looping, bus, filtros } = params;
        let filtros = filtros.acotados();
        let sound_data = match self.clips.get(name) {
            Some(d) => d.clone(),
            None => {
                if self.clips_avisados.insert(name.to_string()) {
                    log::warn!("glass_audio: Clip '{}' no encontrado para reproducir en 3D", name);
                }
                return false;
            }
        };

        // El bus no es una pista para las fuentes 3D: su volumen
        // efectivo escala el del sonido al nacer (el tick lo mantiene).
        let volumen_efectivo = volume * self.last_effective[bus.index()];
        let db = amplitud_a_db(volumen_efectivo);

        let mut configured = sound_data
            .volume(db)
            .playback_rate(PlaybackRate(pitch.max(0.05) as f64));

        if looping {
            configured = configured.loop_region(..);
        }

        // Create spatial sub-track linked to listener, con un low-pass
        // por fuente para la oclusión (Fase 3): nace abierto a 18 kHz.
        let mut track_builder = SpatialTrackBuilder::new();
        let cadena = montar_cadena!(track_builder, filtros);
        let filter = track_builder.add_effect(
            FilterBuilder::new()
                .mode(FilterMode::LowPass)
                .cutoff(18_000.0),
        );
        match self.manager.add_spatial_sub_track(&self.listener, position, track_builder) {
            Ok(mut spatial_track) => {
                match spatial_track.play(configured) {
                    Ok(sound_handle) => {
                        self.active_3d.insert(handle, SpatialSource {
                            track: spatial_track,
                            sound: sound_handle,
                            filter,
                            cadena,
                            bus,
                            base_volume: volume,
                            filtros,
                            parado_desde: None,
                        });
                        if echo_silencia(filtros) {
                            if let Some(s) = self.active_3d.get_mut(&handle) {
                                s.track.set_volume(Decibels::SILENCE, Tween::default());
                            }
                        }
                        true
                    }
                    Err(e) => {
                        log::error!("glass_audio: Error al reproducir en pista espacial: {:?}", e);
                        false
                    }
                }
            }
            Err(e) => {
                log::error!("glass_audio: Error creando pista espacial para sonido 3D: {:?}", e);
                false
            }
        }
    }

    fn set_source_position(&mut self, handle: SoundHandle, position: [f32; 3]) {
        if let Some(src) = self.active_3d.get_mut(&handle) {
            src.track.set_position(position, Tween::default());
        }
    }

    fn set_listener_transform(&mut self, position: [f32; 3], orientation: [f32; 4]) {
        self.listener.set_position(position, Tween::default());
        self.listener.set_orientation(orientation, Tween::default());
    }

    fn stop(&mut self, handle: SoundHandle) {
        if let Some(mut fuente) = self.active_2d.remove(&handle) {
            fuente.sound.stop(Tween::default());
        }
        if let Some(mut src) = self.active_3d.remove(&handle) {
            src.sound.stop(Tween::default());
        }
    }

    fn pause(&mut self, handle: SoundHandle) {
        // No se retira de los mapas: la fuente sigue activa.
        if let Some(fuente) = self.active_2d.get_mut(&handle) {
            fuente.sound.pause(Tween::default());
        }
        if let Some(src) = self.active_3d.get_mut(&handle) {
            src.sound.pause(Tween::default());
        }
    }

    fn resume(&mut self, handle: SoundHandle) {
        if let Some(fuente) = self.active_2d.get_mut(&handle) {
            fuente.sound.resume(Tween::default());
        }
        if let Some(src) = self.active_3d.get_mut(&handle) {
            src.sound.resume(Tween::default());
        }
    }

    fn stop_all(&mut self) {
        for (_, mut fuente) in self.active_2d.drain() {
            fuente.sound.stop(Tween::default());
        }
        for (_, mut src) in self.active_3d.drain() {
            src.sound.stop(Tween::default());
        }
    }

    fn set_bus_volume(&mut self, bus: BusId, volume: f32) {
        self.mixer.set_volume(bus, volume);
    }

    fn duck_bus(&mut self, bus: BusId, amount: f32, duration_secs: f32, now: f64) {
        self.mixer.duck(bus, amount, duration_secs, now);
    }

    fn set_source_occlusion(&mut self, handle: SoundHandle, occluded: bool) {
        if let Some(src) = self.active_3d.get_mut(&handle) {
            let cutoff = if occluded { 700.0 } else { 18_000.0 };
            src.filter.set_cutoff(cutoff, Tween {
                duration: std::time::Duration::from_millis(150),
                ..Default::default()
            });
        }
    }

    fn set_source_filters(&mut self, handle: SoundHandle, filtros: FiltrosFuente) {
        let filtros = filtros.acotados();
        let volumen = if echo_silencia(filtros) { Decibels::SILENCE } else { Decibels(0.0) };
        if let Some(fuente) = self.active_2d.get_mut(&handle) {
            fuente.filtros = filtros;
            fuente.cadena.aplicar(filtros);
            fuente.track.set_volume(volumen, Tween::default());
        }
        if let Some(src) = self.active_3d.get_mut(&handle) {
            src.filtros = filtros;
            src.cadena.aplicar(filtros);
            src.track.set_volume(volumen, Tween::default());
        }
    }

    fn set_listener_filters(&mut self, filtros: FiltrosFuente) {
        self.cadena_listener.aplicar(filtros.acotados());
    }

    fn tick(&mut self, now: f64) {
        // Reciclaje sin cortar colas (peces .150): una fuente
        // parada con eco/reverb sigue viva su cola; sin ellos se
        // retira en el acto. Antes el retain al reproducir dropeaba
        // la pista y la cola moría con el clip seco.
        let ahora = std::time::Instant::now();
        self.active_2d.retain(|_, f| {
            if f.sound.state() != PlaybackState::Stopped { return true; }
            let cola = cola_segundos(f.filtros);
            if cola <= 0.0 { return false; }
            let desde = *f.parado_desde.get_or_insert(ahora);
            ahora.duration_since(desde).as_secs_f32() < cola
        });
        self.active_3d.retain(|_, s| {
            if s.sound.state() != PlaybackState::Stopped { return true; }
            let cola = cola_segundos(s.filtros);
            if cola <= 0.0 { return false; }
            let desde = *s.parado_desde.get_or_insert(ahora);
            ahora.duration_since(desde).as_secs_f32() < cola
        });
        let efectivos = [
            self.mixer.effective(BusId::Master, now),
            self.mixer.effective(BusId::Music, now),
            self.mixer.effective(BusId::Sfx, now),
        ];
        for (i, bus) in [BusId::Master, BusId::Music, BusId::Sfx].into_iter().enumerate() {
            if (efectivos[i] - self.last_effective[i]).abs() <= 0.001 {
                continue;
            }
            self.last_effective[i] = efectivos[i];
            let db = amplitud_a_db(efectivos[i]);
            let tween = Tween {
                duration: std::time::Duration::from_millis(50),
                ..Default::default()
            };
            match bus {
                BusId::Master => self.manager.main_track().set_volume(db, tween),
                BusId::Music => self.music_track.set_volume(db, tween),
                BusId::Sfx => self.sfx_track.set_volume(db, tween),
            }
        }
        for src in self.active_3d.values_mut() {
            let objetivo = src.base_volume * efectivos[src.bus.index()];
            src.sound.set_volume(amplitud_a_db(objetivo), Tween::default());
        }
    }
}

pub struct NullBackend {
    clips: HashMap<String, usize>,
    active_sources: HashMap<SoundHandle, [f32; 3]>,
    listener_pos: [f32; 3],
    listener_rot: [f32; 4],
    mixer: BusMixer,
    occluded: HashMap<SoundHandle, bool>,
    paused: std::collections::HashSet<SoundHandle>,
    /// Espejo de los filtros aplicados por fuente (sin hardware el
    /// DSP no suena, pero el estado aplicado es medible en sondas).
    filtros: HashMap<SoundHandle, FiltrosFuente>,
    filtros_listener: FiltrosFuente,
}

impl Default for NullBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl NullBackend {
    pub fn new() -> Self {
        Self {
            clips: HashMap::new(),
            active_sources: HashMap::new(),
            listener_pos: [0.0; 3],
            listener_rot: [0.0, 0.0, 0.0, 1.0],
            mixer: BusMixer::new(),
            occluded: HashMap::new(),
            paused: std::collections::HashSet::new(),
            filtros: HashMap::new(),
            filtros_listener: FiltrosFuente::default(),
        }
    }

    /// Filtros del listener aplicados (espejo medible).
    pub fn filtros_listener(&self) -> FiltrosFuente {
        self.filtros_listener
    }

    /// Filtros aplicados a una fuente viva, si la hay.
    pub fn filtros_de(&self, handle: SoundHandle) -> Option<FiltrosFuente> {
        self.filtros.get(&handle).copied()
    }

    pub fn is_paused(&self, handle: SoundHandle) -> bool {
        self.paused.contains(&handle)
    }
}

/// Metadatos de un WAV RIFF leídos de su cabecera, sin decodificar:
/// es lo que el backend nulo (sin hardware) puede registrar para que
/// `AudioClip.length` y familia también respondan en headless
/// (fachada F2). `None` si los bytes no son un WAV con fmt/data.
fn info_de_wav(bytes: &[u8]) -> Option<crate::ClipInfo> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut fmt: Option<(u32, u32, u32)> = None; // (canales, sample_rate, block_align)
    let mut data_len: Option<u64> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let cuerpo = pos + 8;
        if id == b"fmt " && cuerpo + 16 <= bytes.len() {
            let canales = u16::from_le_bytes(bytes[cuerpo + 2..cuerpo + 4].try_into().ok()?) as u32;
            let rate = u32::from_le_bytes(bytes[cuerpo + 4..cuerpo + 8].try_into().ok()?);
            let align = u16::from_le_bytes(bytes[cuerpo + 12..cuerpo + 14].try_into().ok()?) as u32;
            fmt = Some((canales, rate, align));
        } else if id == b"data" {
            data_len = Some(size as u64);
        }
        // Los chunks RIFF se alinean a palabra (tamaño par).
        pos = cuerpo + size + (size & 1);
    }
    let (canales, rate, align) = fmt?;
    let datos = data_len?;
    if rate == 0 || align == 0 {
        return None;
    }
    let samples = datos / align as u64;
    Some(crate::ClipInfo {
        duration_secs: samples as f32 / rate as f32,
        sample_rate: rate,
        channels: canales,
        samples,
    })
}

impl AudioBackend for NullBackend {
    fn load_clip(&mut self, name: &str, wav_bytes: Vec<u8>) -> bool {
        // Sin decodificador, los metadatos salen de la cabecera WAV.
        if let Some(info) = info_de_wav(&wav_bytes) {
            crate::registrar_clip_info(name, info);
        }
        self.clips.insert(name.to_string(), wav_bytes.len());
        true
    }

    fn play_2d(&mut self, _name: &str, params: Play2dParams, handle: SoundHandle) -> bool {
        self.active_sources.insert(handle, [0.0, 0.0, 0.0]);
        self.filtros.insert(handle, params.filtros.acotados());
        true
    }

    fn play_3d(&mut self, _name: &str, params: Play3dParams, handle: SoundHandle) -> bool {
        let Play3dParams { position, filtros, .. } = params;
        self.active_sources.insert(handle, position);
        self.occluded.insert(handle, false);
        self.filtros.insert(handle, filtros.acotados());
        true
    }

    fn set_source_position(&mut self, handle: SoundHandle, position: [f32; 3]) {
        if let Some(pos) = self.active_sources.get_mut(&handle) {
            *pos = position;
        }
    }

    fn set_listener_transform(&mut self, position: [f32; 3], orientation: [f32; 4]) {
        self.listener_pos = position;
        self.listener_rot = orientation;
    }

    fn stop(&mut self, handle: SoundHandle) {
        self.active_sources.remove(&handle);
        self.occluded.remove(&handle);
        self.paused.remove(&handle);
        self.filtros.remove(&handle);
    }

    fn stop_all(&mut self) {
        self.active_sources.clear();
        self.occluded.clear();
        self.paused.clear();
        self.filtros.clear();
    }

    fn pause(&mut self, handle: SoundHandle) {
        if self.active_sources.contains_key(&handle) {
            self.paused.insert(handle);
        }
    }

    fn resume(&mut self, handle: SoundHandle) {
        self.paused.remove(&handle);
    }

    fn set_bus_volume(&mut self, bus: BusId, volume: f32) {
        self.mixer.set_volume(bus, volume);
    }

    fn duck_bus(&mut self, bus: BusId, amount: f32, duration_secs: f32, now: f64) {
        self.mixer.duck(bus, amount, duration_secs, now);
    }

    fn set_source_occlusion(&mut self, handle: SoundHandle, occluded: bool) {
        self.occluded.insert(handle, occluded);
    }

    fn set_source_filters(&mut self, handle: SoundHandle, filtros: FiltrosFuente) {
        if self.active_sources.contains_key(&handle) {
            self.filtros.insert(handle, filtros.acotados());
        }
    }

    fn set_listener_filters(&mut self, filtros: FiltrosFuente) {
        self.filtros_listener = filtros.acotados();
    }

    fn tick(&mut self, _now: f64) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pausa_marca_sin_retirar() {
        let mut backend = NullBackend::new();
        assert!(backend.play_2d("x", Play2dParams { volume: 1.0, pitch: 1.0, looping: false, bus: BusId::Master, filtros: FiltrosFuente::default() }, 7));
        backend.pause(7);
        assert!(backend.is_paused(7));
        assert!(backend.active_sources.contains_key(&7));
    }

    #[test]
    fn reanudar_desmarca() {
        let mut backend = NullBackend::new();
        assert!(backend.play_2d("x", Play2dParams { volume: 1.0, pitch: 1.0, looping: false, bus: BusId::Master, filtros: FiltrosFuente::default() }, 7));
        backend.pause(7);
        assert!(backend.is_paused(7));
        backend.resume(7);
        assert!(!backend.is_paused(7));
    }

    #[test]
    fn pausa_de_inexistente_no_marca() {
        let mut backend = NullBackend::new();
        backend.pause(99);
        assert!(!backend.is_paused(99));
    }

    #[test]
    fn filtros_nacen_con_la_fuente_y_se_ajustan_en_caliente() {
        let mut backend = NullBackend::new();
        let filtros = FiltrosFuente {
            low_pass: Some((800.0, 2.0)),
            echo: Some(crate::filtros::EchoParams { delay_ms: 250.0, decay_ratio: 0.5, dry_mix: 1.0, wet_mix: 0.25 }),
            ..Default::default()
        };
        assert!(backend.play_2d(
            "x",
            Play2dParams {
                volume: 1.0,
                pitch: 1.0,
                looping: false,
                bus: BusId::Master,
                filtros,
            },
            7
        ));
        assert_eq!(backend.filtros_de(7), Some(filtros));
        let nuevos = FiltrosFuente { distortion: Some(0.75), ..Default::default() };
        backend.set_source_filters(7, nuevos);
        assert_eq!(backend.filtros_de(7), Some(nuevos));
        backend.set_source_filters(99, nuevos);
        assert_eq!(backend.filtros_de(99), None);
        backend.stop(7);
        assert_eq!(backend.filtros_de(7), None);
    }

    #[test]
    fn stop_retira_la_pausa() {
        let mut backend = NullBackend::new();
        assert!(backend.play_2d("x", Play2dParams { volume: 1.0, pitch: 1.0, looping: false, bus: BusId::Master, filtros: FiltrosFuente::default() }, 7));
        backend.pause(7);
        assert!(backend.is_paused(7));
        backend.stop(7);
        assert!(!backend.is_paused(7));
        assert!(!backend.active_sources.contains_key(&7));
    }
}
