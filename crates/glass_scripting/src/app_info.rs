//! Estado de la aplicación que la fachada `UnityEngine.Application`
//! (PS-1) consulta a través del puente: información del proyecto
//! abierto, estado Play en vivo, anfitrión editor/jugador, tope de
//! fotogramas pedido por los scripts y petición de salida.
//!
//! El anfitrión (glass_app) es quien abre el proyecto y quien corre
//! el bucle principal, así que es quien ESCRIBE aquí; la fachada solo
//! lee (y escribe `target_frame_rate` / la petición de salida, que el
//! bucle honra). Sin proyecto abierto, `application_info()` devuelve
//! `None` y la fachada cae a sus respaldos declarados.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{OnceLock, RwLock};

/// Información del proyecto que el anfitrión pasa a la fachada en la
/// inicialización (y al cambiar de proyecto): la fachada la cachea y
/// no inventa rutas ni nombres.
#[derive(Debug, Clone, Default)]
pub struct ApplicationInfo {
    /// `name` del `project.json` (`Application.productName`).
    pub product_name: String,
    /// `company_name` del `project.json` (`Application.companyName`).
    pub company_name: String,
    /// `version` del `project.json` (`Application.version`).
    pub version: String,
    /// Carpeta `Assets` del proyecto abierto (`Application.dataPath`).
    pub data_path: String,
    /// Raíz del proyecto abierto.
    pub project_root: String,
    /// `scenes_in_build` del `project.json`, en orden de build: el
    /// índice de `CanStreamedLevelBeLoaded(int)` es la posición en
    /// esta lista y el nombre sale del archivo sin extensión.
    pub scenes_in_build: Vec<String>,
    /// `target_fps` del `project.json`: el ritmo por defecto de la
    /// plataforma en este motor, que el bucle honra cuando el script
    /// no ha fijado `targetFrameRate` (o lo deja en −1).
    pub target_fps: u32,
}

static INFO: OnceLock<RwLock<Option<ApplicationInfo>>> = OnceLock::new();

fn info_cell() -> &'static RwLock<Option<ApplicationInfo>> {
    INFO.get_or_init(|| RwLock::new(None))
}

/// Registra (o sustituye, al cambiar de proyecto) la información que
/// la fachada `Application` va a cachear. Al cambiar de proyecto, el
/// tope de fotogramas vuelve al defecto de la plataforma (−1) y se
/// descarta cualquier petición de salida aún no consumida: ambos
/// pertenecían al proyecto anterior.
pub fn set_application_info(info: ApplicationInfo) {
    let mut cell = info_cell()
        .write()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    *cell = Some(info);
    drop(cell);
    TARGET_FRAME_RATE.store(-1, Ordering::SeqCst);
    QUIT_REQUESTED.store(false, Ordering::SeqCst);
}

/// Copia de la información registrada, si el anfitrión ya abrió un
/// proyecto.
pub fn application_info() -> Option<ApplicationInfo> {
    let cell = info_cell()
        .read()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    cell.clone()
}

/// Tope de fotogramas pedido por los scripts
/// (`Application.targetFrameRate`): −1 = el valor por defecto de la
/// plataforma (el `target_fps`/`vsync` del proyecto). Lo escribe la
/// fachada por el puente y lo lee el bucle principal de glass_app,
/// que es quien duerme el resto del fotograma; nunca duerme C#.
pub static TARGET_FRAME_RATE: AtomicI32 = AtomicI32::new(-1);

/// Estado Play en vivo (`Application.isPlaying`): lo actualiza el
/// anfitrión cada fotograma desde su estado real de Play.
pub static IS_PLAYING: AtomicBool = AtomicBool::new(false);

/// Si el anfitrión es el editor (`Application.isEditor` y la mitad
/// «Editor» de `Application.platform`): lo fija el anfitrión al
/// arrancar según la build (feature `editor`) y el modo (standalone
/// cuenta como jugador).
pub static IS_EDITOR_HOST: AtomicBool = AtomicBool::new(false);

/// Foco del jugador (`Application.isFocused`): en el editor Unity
/// corresponde a que la Game View tenga foco; aquí el anfitrión lo
/// escribe cada fotograma (ventana OS enfocada y vista de juego al
/// frente en Play). Nace en false: sin ventana enfocada no se
/// afirma foco que nadie concedió.
pub static IS_FOCUSED: AtomicBool = AtomicBool::new(false);

/// Petición de salida (`Application.Quit`): la levanta la fachada y
/// la consume el bucle del anfitrión — en el jugador cierra la
/// aplicación; en el editor detiene Play.
pub static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn target_frame_rate() -> i32 {
    TARGET_FRAME_RATE.load(Ordering::SeqCst)
}

pub fn set_target_frame_rate(value: i32) {
    TARGET_FRAME_RATE.store(value, Ordering::SeqCst);
}

pub fn is_playing() -> bool {
    IS_PLAYING.load(Ordering::SeqCst)
}

pub fn set_playing(value: bool) {
    IS_PLAYING.store(value, Ordering::SeqCst);
}

pub fn is_editor_host() -> bool {
    IS_EDITOR_HOST.load(Ordering::SeqCst)
}

pub fn set_editor_host(value: bool) {
    IS_EDITOR_HOST.store(value, Ordering::SeqCst);
}

pub fn is_focused() -> bool {
    IS_FOCUSED.load(Ordering::SeqCst)
}

pub fn set_focused(value: bool) {
    IS_FOCUSED.store(value, Ordering::SeqCst);
}

pub fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::SeqCst);
}

/// Lee y limpia la petición de salida: el bucle la consume una vez.
pub fn take_quit_request() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::SeqCst)
}

/// Ritmo efectivo que el bucle debe honrar este fotograma: el tope
/// del script si es positivo; si no (−1 o cualquier no positivo), el
/// `target_fps` del proyecto; 0 si no hay proyecto ni tope (sin
/// límite declarado).
pub fn effective_target_fps() -> u32 {
    let script = target_frame_rate();
    if script > 0 {
        return script as u32;
    }
    application_info().map(|i| i.target_fps).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_request_se_consume_una_vez() {
        let _ = take_quit_request();
        assert!(!take_quit_request());
        request_quit();
        assert!(take_quit_request());
        assert!(!take_quit_request());
    }

    #[test]
    fn is_focused_lo_escribe_el_anfitrion() {
        let previo = is_focused();
        set_focused(true);
        assert!(is_focused());
        set_focused(false);
        assert!(!is_focused());
        set_focused(previo);
    }

    #[test]
    fn target_frame_rate_por_defecto_es_menos_uno_y_manda_el_script() {
        // El atómico es global del proceso: el test fija y restituye.
        let previo = target_frame_rate();
        set_target_frame_rate(-1);
        assert_eq!(target_frame_rate(), -1);
        set_target_frame_rate(30);
        assert_eq!(target_frame_rate(), 30);
        assert_eq!(effective_target_fps(), 30);
        set_target_frame_rate(previo);
    }
}
