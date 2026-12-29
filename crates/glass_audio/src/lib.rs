//! glass_audio: Decoupled 2D/3D Audio Subsystem for GlassEngine.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

pub mod backend;
pub mod buses;
pub mod command;
pub mod ffi;
pub mod filtros;
pub mod manager;
pub mod procedural;

/// Metadatos de un clip ya cargado por el backend (fachada F2: es lo
/// que `AudioClip.length/samples/channels/frequency` de C# leen).
/// Los rellena el backend al decodificar cada clip; el registro es
/// global y legible desde cualquier hilo porque el backend de audio
/// vive en su propio hilo desacoplado y las consultas llegan por FFI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipInfo {
    /// Duración en segundos.
    pub duration_secs: f32,
    /// Frecuencia de muestreo en Hz.
    pub sample_rate: u32,
    /// Número de canales (Kira decodifica a estéreo: 2).
    pub channels: u32,
    /// Muestras por canal (frames).
    pub samples: u64,
}

static REGISTRO_CLIPS: OnceLock<RwLock<HashMap<String, ClipInfo>>> = OnceLock::new();

fn registro_clips() -> &'static RwLock<HashMap<String, ClipInfo>> {
    REGISTRO_CLIPS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Anota los metadatos de un clip recién decodificado. Lo llama el
/// backend en su `load_clip`; una recarga del mismo nombre sobrescribe.
pub fn registrar_clip_info(nombre: &str, info: ClipInfo) {
    if let Ok(mut reg) = registro_clips().write() {
        reg.insert(nombre.to_string(), info);
    }
}

/// Metadatos de un clip ya cargado; `None` si el backend aún no lo
/// ha decodificado (o si el nombre no existe).
pub fn clip_info(nombre: &str) -> Option<ClipInfo> {
    registro_clips().read().ok()?.get(nombre).copied()
}

pub use buses::{BusId, BusMixer, BusSnapshot};
pub use command::SoundHandle;
pub use ffi::{
    get_global_audio_system, glass_audio_clip_info, glass_audio_play_2d, glass_audio_play_2d_on_bus,
    glass_audio_play_2d_on_bus_filtros, glass_audio_play_3d, glass_audio_play_3d_on_bus,
    glass_audio_play_3d_on_bus_filtros, glass_audio_pause, glass_audio_resume,
    glass_audio_set_listener_filters, glass_audio_set_listener_transform,
    glass_audio_set_source_filters,
    glass_audio_set_source_position, glass_audio_stop, register_global_audio_system,
};
pub use filtros::{EchoParams, FiltrosFuente, ReverbParams};
pub use manager::AudioSystem;
pub use procedural::{beep_440, beep_880, generate_tone};
