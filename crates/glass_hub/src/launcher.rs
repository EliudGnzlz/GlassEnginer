use egui::{Color32, RichText, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use glass_launcher::archivos::{
    abrir_carpeta_contenedora, canon,
    default_projects_dir, eliminar_proyecto_del_disco, nombre_proyecto, renombrar_proyecto,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Launcher,
    Editor,
}

pub use glass_launcher::tipos::{ProjectTemplate, SampleScenePreset};

#[derive(Debug, Clone)]
pub enum LauncherAction {
    OpenProject(PathBuf),
    CreateProject {
        name: String,
        path: PathBuf,
        template: ProjectTemplate,
    },
    LoadSampleScene(SampleScenePreset),
    /// Abre una escena desde su archivo .scene.json (demos de archivo).
    OpenSceneFile(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherTab {
    Projects,
    Samples,
    Learn,
    Community,
    Installs,
    Plugins,
}

/// El Launcher, con el aspecto del Hub VIEJO de Unity (el de la captura de
/// 2019 que guarda el usuario): tema CLARO (fondo blanco/gris muy claro,
/// acentos azules), navegación a la izquierda (Proyectos, Ejemplos,
/// Aprender, Comunidad, Instalaciones) y contenido a la derecha.
/// Los proyectos se muestran en CUADRÍCULA de tarjetas, cada una con la
/// imagen de su escena y el nombre debajo, para ubicarlos de un vistazo:
/// si la carpeta del proyecto trae un `thumbnail.png` se usa esa imagen;
/// si no, se genera un mosaico de color con la inicial.
///
/// Crear un proyecto NO abre ninguna ventana emergente: es una vista más
/// del Launcher (plantillas a la izquierda, ajustes a la derecha, como el
/// diálogo clásico pero integrado en la página).
///
/// Regla del proyecto: el Launcher es SIEMPRE offline. Las dos únicas
/// secciones que usarán internet cuando exista el repositorio oficial son
/// Instalaciones (descargar el motor y sus actualizaciones desde
/// GitHub Releases, módulo `updates`) y Comunidad (compartir
/// creaciones, shaders, mapas y juegos; aún sin red, botón
/// deshabilitado). El resto del Launcher funciona sin conexión:
/// Instalaciones solo se conecta cuando el usuario lo pide.
/// Acción elegida en el menú contextual de una tarjeta de proyecto.
enum AccionTarjeta {
    AbrirContenedora(PathBuf),
    Renombrar(PathBuf),
    Quitar(PathBuf),
    Eliminar(PathBuf),
}

/// Valida la carpeta elegida con el selector del sistema y la registra
/// en el almacén: si contiene `project.glass` devuelve la acción de
/// apertura; si no, un mensaje de error para el usuario. NO guarda el
/// almacén en disco (lo hace el llamante tras un Ok) ni abre nada.
pub fn abrir_carpeta_proyecto(
    store: &mut glass_launcher::updates::LauncherStore,
    dir: &std::path::Path,
) -> Result<LauncherAction, String> {
    if !dir.join("project.glass").is_file() {
        return Err(format!(
            "La carpeta «{}» no contiene un proyecto de GlassEnginer (falta project.glass).",
            dir.display()
        ));
    }
    let nombre = nombre_proyecto(dir);
    store.register_project(&nombre, dir);
    Ok(LauncherAction::OpenProject(dir.to_path_buf()))
}
pub struct LauncherPanel {
    pub active_tab: LauncherTab,
    pub search_filter: String,
    /// Vista integrada de creación de proyecto (sustituye al antiguo
    /// formulario emergente dentro de la pestaña Proyectos).
    pub creating_project: bool,
    pub new_name: String,
    pub new_path: String,
    pub new_template: ProjectTemplate,
    pub status_message: Option<String>,
    /// Este Launcher corre como Hub separado (--hub): sus acciones
    /// lanzan el motor en uso como proceso (lo consume main.rs).
    pub es_hub: bool,
    /// Miniaturas ya intentadas por proyecto: `Some` si el `thumbnail.png`
    /// se cargó, `None` si no existe o no se pudo leer (no se reintenta).
    thumb_cache: HashMap<String, Option<egui::TextureHandle>>,
    /// Registro de versiones descargadas y repo de actualizaciones
    /// (módulo `updates`); se carga al abrir el Launcher.
    pub update_store: glass_launcher::updates::LauncherStore,
    /// Estado de la comprobación/descarga en curso.
    pub update_state: UpdateUiState,
    /// Canal con el hilo que comprueba o instala (uno a la vez).
    update_rx: Option<std::sync::mpsc::Receiver<UpdateMsg>>,
    /// Estado de la comprobación/descarga del propio Hub (S9).
    pub hub_update_state: UpdateUiState,
    /// Canal con el hilo que comprueba o aplica la actualización del Hub.
    hub_update_rx: Option<std::sync::mpsc::Receiver<HubUpdateMsg>>,
    /// Estado de la comprobación de .NET (pestaña Instalaciones, Bug D).
    dep_estado: Option<glass_launcher::dependencias::EstadoDotnet>,
    /// Canal con el hilo que comprueba .NET o descarga su instalador.
    dep_rx: Option<std::sync::mpsc::Receiver<DepMsg>>,
    /// Texto del trabajo de dependencias en curso («Comprobando .NET…», …).
    dep_trabajando: Option<String>,
    /// Cuándo se lanzó el instalador de .NET (para re-comprobar hasta que surta efecto).
    dep_instalador_lanzado_en: Option<std::time::Instant>,
    /// Último sondeo de .NET tras lanzar el instalador.
    dep_ultimo_sondeo: Option<std::time::Instant>,
    /// La comprobación inicial de .NET ya se lanzó (no relanzarla cada frame).
    dep_comprobacion_iniciada: bool,
    /// El aviso de dependencias del pie de ventana se cerró con la ✕
    /// en esta sesión (orden de D3m3tr10, 2026-12-03: el estado de
    /// .NET vive en una notificación abajo, no en un bloque fijo).
    dep_aviso_cerrado: bool,
    /// Acción tras actualizar el Hub; la consume main.rs al pintar el frame.
    pub accion_hub_pendiente: Option<glass_launcher::updates::AccionHub>,
    /// «Salir del Hub» pulsado en el pie de la barra lateral; lo
    /// consume main.rs al pintar el frame (cierra también los
    /// motores en curso, con su regla de guardado).
    pub solicita_salir: bool,
    /// Si está presente, sustituye a «Cargando el motor…» en la pantalla de carga.
    pub texto_carga: Option<String>,
    /// Fin del splash tras `--tras-actualizar-hub`.
    pub splash_hub_hasta: Option<std::time::Instant>,
    /// Registro de complementos instalados (módulo `plugins`).
    pub plugin_store: glass_launcher::plugins::PluginStore,
    /// Catálogo oficial descargado en esta sesión, si se ha pedido.
    pub plugin_catalog: Option<glass_launcher::plugins::PluginCatalog>,
    /// Estado de la descarga/instalación de complementos en curso.
    pub plugin_state: PluginUiState,
    /// Aviso de GPU calculado al crear el contexto Vulkan (p. ej. se
    /// usará la integrada habiendo una dedicada inutilizable); lo fija
    /// main.rs y se muestra como banda sobre el contenido del Hub.
    pub gpu_aviso: Option<String>,
    /// Claves de avisos ligeros cerrados con la ✕ en esta sesión (los
    /// de «No mostrar más» viven en `LauncherStore::avisos_ignorados`).
    avisos_cerrados: std::collections::HashSet<String>,
    /// Error del último intento de abrir un proyecto con el selector de
    /// carpetas (p. ej. la carpeta no contiene project.glass); se pinta
    /// sobre la lista de proyectos hasta el siguiente intento.
    pub error_abrir: Option<String>,
    /// Acción elegida en el menú contextual de una tarjeta, pendiente
    /// de ejecutar al terminar la cuadrícula (no se muta el almacén
    /// mientras se pintan las tarjetas).
    accion_tarjeta: Option<AccionTarjeta>,
    /// Ventana de renombrar abierta: carpeta y texto editable.
    renombrando: Option<(PathBuf, String)>,
    /// Ventana de confirmación de borrado abierta: carpeta a eliminar.
    confirmar_borrado: Option<PathBuf>,
    /// Pantalla de carga a pantalla completa (precarga diferida del motor).
    pub mostrar_carga: bool,
    /// La pantalla de carga ya se dibujó al menos un frame: main.rs solo
    /// ejecuta la precarga cuando esa imagen ya está presentada.
    pub carga_dibujada: bool,
    /// Canal con el hilo que descarga el catálogo o instala (uno a la vez).
    plugin_rx: Option<std::sync::mpsc::Receiver<PluginMsg>>,
}

/// Estado visible de las actualizaciones en la pestaña Instalaciones.
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available(glass_launcher::updates::ReleaseInfo),
    Working(String),
    Error(String),
}

/// Mensajes del hilo de red al Launcher.
/// Mensajes del hilo de actualización del propio Hub (canal propio, separado del motor).
pub enum HubUpdateMsg {
    Checked(Result<glass_launcher::updates::UpdateCheck, String>),
    Aplicada(Result<glass_launcher::updates::AccionHub, String>),
}

/// Lo fija main.rs al arrancar con `--tras-actualizar-hub`; el panel lo consume
/// en su primer frame llamando a `marcar_tras_actualizacion`.
static ARRANQUE_TRAS_ACTUALIZAR_HUB: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn anunciar_arranque_tras_actualizacion_hub() {
    ARRANQUE_TRAS_ACTUALIZAR_HUB.store(true, std::sync::atomic::Ordering::Relaxed);
}

impl LauncherPanel {
    /// Pantalla de carga breve (2 s) tras relanzar el Hub actualizado.
    pub fn marcar_tras_actualizacion(&mut self) {
        // El splash tiene su propio estado (`splash_hub_hasta`): NO
        // toca `mostrar_carga`, que es de la precarga del motor
        // (auditoría S9: un splash que expira no debe apagar una carga
        // del motor concurrente, ni al revés).
        self.texto_carga = Some(format!("Hub actualizado a la v{}", glass_launcher::updates::HUB_VERSION));
        self.splash_hub_hasta = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
    }

    /// Recoge mensajes del hilo del Hub y gestiona el splash. Devuelve cuándo repintar.
    fn tick_hub_update(&mut self) -> Option<std::time::Duration> {
        use std::sync::mpsc::TryRecvError;
        use std::time::{Duration, Instant};

        if ARRANQUE_TRAS_ACTUALIZAR_HUB.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.marcar_tras_actualizacion();
        }

        let mut repintar: Option<Duration> = None;
        let recibido = self.hub_update_rx.as_ref().map(|rx| rx.try_recv());
        match recibido {
            None => {}
            Some(Err(TryRecvError::Empty)) => repintar = Some(Duration::from_millis(100)),
            Some(Err(TryRecvError::Disconnected)) => {
                self.hub_update_rx = None;
                self.hub_update_state =
                    UpdateUiState::Error("El hilo de actualización del Hub terminó sin respuesta.".into());
            }
            Some(Ok(msg)) => {
                self.hub_update_rx = None;
                repintar = Some(Duration::ZERO);
                self.hub_update_state = match msg {
                    HubUpdateMsg::Checked(Ok(glass_launcher::updates::UpdateCheck::UpToDate)) => UpdateUiState::UpToDate,
                    HubUpdateMsg::Checked(Ok(glass_launcher::updates::UpdateCheck::Available(rel))) => UpdateUiState::Available(rel),
                    HubUpdateMsg::Aplicada(Ok(accion)) => {
                        self.accion_hub_pendiente = Some(accion);
                        UpdateUiState::Working("Actualización lista: el Hub se va a reiniciar…".into())
                    }
                    HubUpdateMsg::Checked(Err(e)) | HubUpdateMsg::Aplicada(Err(e)) => UpdateUiState::Error(e),
                };
            }
        }

        if let Some(hasta) = self.splash_hub_hasta {
            let ahora = Instant::now();
            if ahora >= hasta {
                // Solo se limpia el estado PROPIO del splash; la
                // pantalla de carga del motor (`mostrar_carga`) no se
                // toca (auditoría S9).
                self.texto_carga = None;
                self.splash_hub_hasta = None;
            } else {
                let falta = hasta - ahora;
                repintar = Some(repintar.map_or(falta, |r| r.min(falta)));
            }
        }
        repintar
    }
}

pub enum UpdateMsg {
    Checked(Result<glass_launcher::updates::UpdateCheck, String>),
    Installed(Result<glass_launcher::updates::ResumenInstalacionMotor, String>),
}

/// Un aviso ligero de la banda superior del Hub: texto corto, una
/// clave estable para recordar el descarte y, si aplica, la acción
/// que lo resuelve (instalar la versión anunciada).
#[derive(Debug, Clone)]
struct AvisoLigero {
    clave: String,
    texto: String,
    accion: Option<AccionAviso>,
}

/// La acción que resuelve un aviso de versión nueva.
#[derive(Debug, Clone)]
enum AccionAviso {
    /// Descargar e instalar la release del motor anunciada.
    InstalarMotor(glass_launcher::updates::ReleaseInfo),
    /// La release del motor ya está en disco: solo falta activarla.
    ActivarMotor(String),
    /// Descargar e instalar la release del Hub anunciada.
    InstalarHub(glass_launcher::updates::ReleaseInfo),
}

impl AccionAviso {
    fn etiqueta(&self) -> String {
        match self {
            AccionAviso::InstalarMotor(rel) => {
                format!("⬇ Descargar e instalar {}", rel.tag_name)
            }
            AccionAviso::ActivarMotor(tag) => format!("✔ Activar {tag}"),
            AccionAviso::InstalarHub(rel) => {
                format!("⬇ Descargar e instalar {}", rel.tag_name)
            }
        }
    }
}

/// ¿Se enseña un aviso? No si el usuario lo ignoró para siempre
/// (su clave está en el almacén) ni si lo cerró en esta sesión.
fn aviso_visible(
    clave: &str,
    ignorados: &[String],
    cerrados: &std::collections::HashSet<String>,
) -> bool {
    !ignorados.iter().any(|c| c == clave) && !cerrados.contains(clave)
}

/// Estado visible de la pestaña Complementos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginUiState {
    Idle,
    Checking,
    Working(String),
    Error(String),
}

/// Mensajes del hilo de red de complementos.
#[derive(Debug)]
pub enum PluginMsg {
    Catalog(Result<glass_launcher::plugins::PluginCatalog, String>),
    Installed(Result<glass_launcher::plugins::PluginInstall, String>),
}

/// Mensajes de los hilos de dependencias .NET (Bug D).
#[derive(Debug)]
pub enum DepMsg {
    Comprobado(glass_launcher::dependencias::EstadoDotnet),
    Instalador(Result<std::path::PathBuf, String>),
}

fn descubrir_proyectos(
    registrados: &[glass_launcher::updates::ProjectEntry],
    ocultos: &[String],
    dir_base: &std::path::Path,
    cwd: &std::path::Path,
) -> Vec<(String, String, PathBuf)> {
    let mut vistos: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    vistos.insert(canon(cwd));
    let ocultos_set: std::collections::HashSet<PathBuf> = ocultos
        .iter()
        .map(|o| canon(std::path::Path::new(o)))
        .collect();
    let mut salida: Vec<(String, String, PathBuf)> = Vec::new();
    if cwd.join("project.glass").is_file() && !ocultos_set.contains(&canon(cwd)) {
        salida.push((
            nombre_proyecto(cwd),
            "Proyecto • En este equipo".to_string(),
            cwd.to_path_buf(),
        ));
    }

    // Registro persistente, más recientes primero.
    let mut ordenados: Vec<&glass_launcher::updates::ProjectEntry> = registrados.iter().collect();
    ordenados.sort_by_key(|e| std::cmp::Reverse(e.last_opened_unix));
    for entry in ordenados {
        let dir = PathBuf::from(&entry.path);
        if !dir.join("project.glass").is_file() {
            continue;
        }
        let c = canon(&dir);
        if !ocultos_set.contains(&c) && vistos.insert(c) {
            salida.push((entry.name.clone(), "Proyecto • En este equipo".to_string(), dir));
        }
    }

    // Escaneo de la carpeta base: subcarpetas con project.glass y, si no lo
    // tienen, un nivel más adentro (doble carpeta de builds viejas).
    let mut candidatas: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir_base) {
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            if dir.join("project.glass").is_file() {
                let nombre = entry.file_name().to_string_lossy().into_owned();
                candidatas.push((nombre, dir));
            } else if let Ok(internas) = std::fs::read_dir(&dir) {
                for interna in internas.flatten() {
                    let dir_interna = interna.path();
                    if dir_interna.is_dir() && dir_interna.join("project.glass").is_file() {
                        let nombre = interna.file_name().to_string_lossy().into_owned();
                        candidatas.push((nombre, dir_interna));
                    }
                }
            }
        }
    }
    candidatas.sort_by(|a, b| a.0.cmp(&b.0));
    for (nombre, dir) in candidatas {
        let c = canon(&dir);
        if !ocultos_set.contains(&c) && vistos.insert(c) {
            salida.push((nombre, "Proyecto • En este equipo".to_string(), dir));
        }
    }

    salida
}

impl Default for LauncherPanel {
    fn default() -> Self {
        let name = "MyGlassGame".to_string();
        let path = default_projects_dir().join(&name);
        let update_store = glass_launcher::updates::LauncherStore::load();
        Self {
            // Como el Hub viejo: se abre en la lista de proyectos.
            active_tab: LauncherTab::Projects,
            search_filter: String::new(),
            creating_project: false,
            new_name: name,
            new_path: path.to_string_lossy().into_owned(),
            new_template: ProjectTemplate::Platformer3D,
            status_message: None,
            es_hub: false,
            thumb_cache: HashMap::new(),
            update_store,
            update_state: UpdateUiState::Idle,
            hub_update_state: UpdateUiState::Idle,
            hub_update_rx: None,
            accion_hub_pendiente: None,
            solicita_salir: false,
            texto_carga: None,
            splash_hub_hasta: None,
            update_rx: None,
            dep_estado: None,
            dep_rx: None,
            dep_trabajando: None,
            dep_instalador_lanzado_en: None,
            dep_ultimo_sondeo: None,
            dep_comprobacion_iniciada: false,
            dep_aviso_cerrado: false,
            plugin_store: glass_launcher::plugins::PluginStore::load(),
            plugin_catalog: None,
            plugin_state: PluginUiState::Idle,
            plugin_rx: None,
            gpu_aviso: None,
            avisos_cerrados: std::collections::HashSet::new(),
            error_abrir: None,
            accion_tarjeta: None,
            renombrando: None,
            confirmar_borrado: None,
            mostrar_carga: false,
            carga_dibujada: false,
        }
    }
}

// Paleta clara del Hub viejo: blancos y grises muy claros, texto oscuro y
// el azul de Unity para selección y botones principales.
const ACCENT: Color32 = Color32::from_rgb(33, 150, 243);
const ACCENT_DARK: Color32 = Color32::from_rgb(21, 101, 192);
const SIDEBAR_BG: Color32 = Color32::from_rgb(250, 250, 251);
const CONTENT_BG: Color32 = Color32::from_rgb(242, 243, 245);
const CARD_BG: Color32 = Color32::WHITE;
const CARD_STROKE: Color32 = Color32::from_rgb(211, 213, 217);
const SELECTED_BG: Color32 = Color32::from_rgb(224, 240, 254);
const TEXT_MAIN: Color32 = Color32::from_rgb(33, 36, 41);
const TEXT_DIM: Color32 = Color32::from_rgb(106, 111, 121);
const OK_GREEN: Color32 = Color32::from_rgb(43, 140, 62);

/// Visuales claros que el Launcher impone mientras está en pantalla (el
/// editor fija los oscuros por su cuenta al dibujarse).
fn launcher_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    v.panel_fill = CONTENT_BG;
    v.window_fill = CARD_BG;
    v.extreme_bg_color = CARD_BG;
    v.faint_bg_color = Color32::from_rgb(243, 244, 246);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = ACCENT_DARK;
    v
}

/// Paleta de mosaicos generados para proyectos sin `thumbnail.png`: el
/// color sale del nombre, así cada proyecto mantiene siempre el suyo.
const TILE_PALETTE: [Color32; 8] = [
    Color32::from_rgb(33, 150, 243),
    Color32::from_rgb(0, 172, 160),
    Color32::from_rgb(255, 140, 0),
    Color32::from_rgb(140, 100, 220),
    Color32::from_rgb(230, 80, 120),
    Color32::from_rgb(90, 180, 90),
    Color32::from_rgb(0, 150, 200),
    Color32::from_rgb(255, 110, 90),
];

fn tile_color_for(name: &str) -> Color32 {
    let mut h: u32 = 0;
    for b in name.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u32);
    }
    TILE_PALETTE[(h as usize) % TILE_PALETTE.len()]
}

/// Parte un texto en dos líneas de como mucho `max_chars` caracteres la
/// primera; el resto va a la segunda (para las tarjetas de plantilla).
fn wrap_two_lines(text: &str, max_chars: usize) -> (String, String) {
    let mut line1 = String::new();
    let mut line2 = String::new();
    for word in text.split_whitespace() {
        let fits_first = line2.is_empty()
            && (line1.is_empty()
                || line1.chars().count() + 1 + word.chars().count() <= max_chars);
        let target = if fits_first { &mut line1 } else { &mut line2 };
        if !target.is_empty() {
            target.push(' ');
        }
        target.push_str(word);
    }
    (line1, line2)
}

/// Recorta un texto a `max` caracteres con puntos suspensivos (para que
/// los nombres largos no se salgan de su tarjeta).
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn initial_of(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

/// Dibuja el mosaico generado de un proyecto: fondo de su color, una franja
/// inferior algo más oscura y la inicial en blanco. Es la miniatura de
/// reserva cuando el proyecto no trae imagen propia.
fn paint_generated_tile(painter: &egui::Painter, rect: egui::Rect, name: &str) {
    let base = tile_color_for(name);
    painter.rect_filled(rect, 4.0, base);
    let band = egui::Rect::from_min_max(
        egui::pos2(rect.min.x, rect.max.y - rect.height() * 0.30),
        rect.max,
    );
    painter.rect_filled(
        band,
        4.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 36),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial_of(name),
        egui::FontId::proportional(30.0),
        Color32::WHITE,
    );
}

impl LauncherPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn render(&mut self, ui: &mut Ui) -> Option<LauncherAction> {
        // El Launcher es claro como el Hub viejo; el editor, oscuro.
        ui.ctx().set_visuals(launcher_visuals());
        let mut action: Option<LauncherAction> = None;

        // Pantalla de carga: capa Foreground opaca sobre todo el Hub. Se
        // pinta con un painter de capa (visible desde el primer frame) y el
        // orden de capa la deja encima aunque se dibuje antes que los paneles.
        if let Some(d) = self.tick_hub_update() {
            ui.ctx().request_repaint_after(d);
        }
        // El resultado de la actualización del motor se recoge aquí, en
        // el render general (como el del Hub), para que el aviso de
        // «versión nueva» salga en la banda de avisos estés en la
        // pestaña que estés, no solo en Instalaciones.
        self.recoger_actualizacion_motor(ui);
        // La pantalla se pinta con la carga del motor o con el splash
        // del Hub recién actualizado (estados separados, auditoría S9).
        if self.mostrar_carga || self.splash_hub_hasta.is_some() {
            let rect = ui.ctx().content_rect();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("pantalla_carga"),
            ));
            painter.rect_filled(rect, 0.0, SIDEBAR_BG);
            let centro = rect.center();
            painter.text(
                centro - egui::vec2(0.0, 40.0),
                egui::Align2::CENTER_CENTER,
                "GlassEnginer",
                egui::FontId::proportional(42.0),
                TEXT_MAIN,
            );
            painter.text(
                centro + egui::vec2(0.0, 20.0),
                egui::Align2::CENTER_CENTER,
                self.texto_carga.as_deref().unwrap_or("Cargando el motor…"),
                egui::FontId::proportional(18.0),
                ACCENT,
            );
            painter.text(
                centro + egui::vec2(0.0, 50.0),
                egui::Align2::CENTER_CENTER,
                if self.texto_carga.is_some() { "" } else { "Preparando modelos y materiales" },
                egui::FontId::proportional(13.0),
                TEXT_MAIN,
            );
            self.carga_dibujada = true;
        }

        // Paneles reales a pantalla completa: la barra lateral y el
        // contenido ocupan toda la ventana, sin zonas sin pintar.
        egui::Panel::left("glass_launcher_sidebar")
            .resizable(false)
            .exact_size(204.0)
            .frame(egui::Frame::new().fill(SIDEBAR_BG))
            .show(ui, |ui| {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new("🧊 GlassEnginer").size(19.0).strong().color(TEXT_MAIN));
                });
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new("HUB").size(11.0).strong().color(ACCENT));
                });
                ui.add_space(20.0);

                self.menu_item(ui, LauncherTab::Projects, "📁", "Proyectos");
                self.menu_item(ui, LauncherTab::Samples, "✨", "Ejemplos");
                self.menu_item(ui, LauncherTab::Learn, "📚", "Aprender");
                ui.add_space(10.0);
                self.menu_item(ui, LauncherTab::Community, "🌐", "Comunidad");
                self.menu_item(ui, LauncherTab::Installs, "⬇", "Instalaciones");
                self.menu_item(ui, LauncherTab::Plugins, "🧩", "Complementos");

                // Pie anclado al fondo de la ventana.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        // El Hub trabaja en local: sin cuentas ni nube.
                        ui.label(RichText::new("● Modo local (sin conexión)").size(11.0).color(OK_GREEN));
                    });
                    if self.es_hub {
                        // Dos lineas: la barra lateral es estrecha y
                        // «Hub vX · Motor vY» en una sola se cortaba.
                        // (bottom_up: lo añadido despues queda encima.)
                        let texto_motor = match glass_launcher::updates::EngineStore::load().en_uso {
                            Some(v) => format!("Motor v{v}"),
                            None => "Sin motor instalado".to_string(),
                        };
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(RichText::new(texto_motor).size(11.0).color(TEXT_DIM));
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(RichText::new(format!("Hub v{}", glass_launcher::updates::HUB_VERSION)).size(11.0).color(TEXT_DIM));
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(RichText::new(format!("v{} • Vulkan 1.3", glass_launcher::updates::ENGINE_VERSION)).size(11.0).color(TEXT_DIM));
                        });
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    if self.es_hub {
                        // Salida real del Hub (cerrar la ventana solo
                        // lo oculta): queda encima del grupo del pie
                        // porque el layout es bottom_up.
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            if ui
                                .button(RichText::new("Salir del Hub").size(12.0).color(TEXT_DIM))
                                .on_hover_text("Cierra el Hub y los motores abiertos (con su aviso de guardado)")
                                .clicked()
                            {
                                self.solicita_salir = true;
                            }
                        });
                        ui.add_space(2.0);
                    }
                });
            });

        // Dependencias (.NET): la comprobación corre siempre, no solo
        // con la pestaña Instalaciones abierta, y su estado se cuenta
        // en una notificación anclada al pie de la ventana, con su
        // acción si falta y una ✕ para cerrarla (orden de D3m3tr10,
        // 2026-12-03: nada de bloque fijo encima de la lista).
        let dir_motor_dep = glass_launcher::updates::EngineStore::load()
            .en_uso
            .map(|v| {
                glass_launcher::updates::engines_dir_in(
                    &glass_launcher::updates::data_root(),
                )
                .join(v)
            });
        let req_dotnet = dir_motor_dep
            .as_deref()
            .map(glass_launcher::dependencias::requisito_desde_runtimeconfig)
            .unwrap_or(glass_launcher::dependencias::RequisitoDotnet {
                framework: "Microsoft.NETCore.App".into(),
                mayor: 8,
            });
        self.recoger_dependencias(ui, &req_dotnet);
        if self.dep_estado.is_none()
            && self.dep_trabajando.is_none()
            && !self.dep_comprobacion_iniciada
        {
            self.lanzar_comprobacion_dotnet(&req_dotnet);
        }
        // La barra SOLO aparece con un problema (refinamiento del
        // principal, 2026-12-03): si .NET está instalado y verificado,
        // la comprobación es silenciosa y no se muestra nada, ni la
        // línea verde de «todo bien». Durante una recomprobación el
        // estado-problema anterior se mantiene, así que la barra no
        // parpadea: sigue visible con su spinner hasta el resultado.
        let dep_problema = matches!(
            self.dep_estado,
            Some(
                glass_launcher::dependencias::EstadoDotnet::SinDotnet
                    | glass_launcher::dependencias::EstadoDotnet::SinNet8 { .. }
                    | glass_launcher::dependencias::EstadoDotnet::ConflictoDotnetRoot { .. }
                    | glass_launcher::dependencias::EstadoDotnet::Error(_)
            )
        );
        if !self.dep_aviso_cerrado && dep_problema {
            egui::Panel::bottom("aviso_dependencias")
                .frame(
                    egui::Frame::new()
                        .fill(SIDEBAR_BG)
                        .inner_margin(egui::Margin::symmetric(16, 8)),
                )
                .show(ui, |ui| {
                    self.dibujar_aviso_dependencias(ui, &req_dotnet);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CONTENT_BG))
            .show(ui, |ui| {
                ui.add_space(16.0);
                // Banda de avisos ligeros (GPU/driver, versión nueva del
                // motor o del Hub): una línea por aviso, con su acción si
                // la tiene, «No mostrar más» y ✕. Sustituye a la antigua
                // banda de GPU, que no se podía descartar.
                self.dibujar_avisos(ui);
                if let Some(msg) = &self.status_message {
                    // Banda de estado: `status_message` se asigna desde
                    // las acciones (errores de lanzamiento, descargas,
                    // complementos...) y hasta ahora ningún código lo
                    // pintaba: el fallo quedaba invisible para el
                    // usuario. Se muestra sobre el contenido, en verde
                    // si es un éxito (✅) y en ámbar si es un aviso, con
                    // una ✕ para descartarlo.
                    let msg = msg.clone();
                    let mut descartar = false;
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(24, 0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let color = if msg.starts_with('✅') {
                                    OK_GREEN
                                } else {
                                    Color32::from_rgb(176, 124, 0)
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&msg).size(12.5).color(color),
                                    )
                                    .wrap(),
                                );
                                if ui
                                    .small_button("✕")
                                    .on_hover_text("Descartar el aviso")
                                    .clicked()
                                {
                                    descartar = true;
                                }
                            });
                        });
                    if descartar {
                        self.status_message = None;
                    }
                    ui.add_space(10.0);
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.vertical(|ui| {
                            if self.creating_project {
                                self.render_create_view(ui, &mut action);
                            } else {
                                match self.active_tab {
                                    LauncherTab::Projects => self.render_projects_tab(ui, &mut action),
                                    LauncherTab::Samples => self.render_samples_tab(ui, &mut action),
                                    LauncherTab::Learn => self.render_learn_tab(ui),
                                    LauncherTab::Community => self.render_community_tab(ui),
                                    LauncherTab::Installs => self.render_installs_tab(ui),
                                    LauncherTab::Plugins => self.render_plugins_tab(ui),
                                }
                            }
                        });
                        ui.add_space(24.0);
                    });
                });
                ui.add_space(16.0);
            });

        action
    }

    fn menu_item(&mut self, ui: &mut Ui, tab: LauncherTab, icon: &str, label: &str) {
        let selected = self.active_tab == tab && !self.creating_project;
        let text = RichText::new(format!("{icon}  {label}"))
            .size(14.0)
            .color(if selected { ACCENT_DARK } else { TEXT_MAIN });
        let text = if selected { text.strong() } else { text };
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            let fill = if selected { SELECTED_BG } else { Color32::TRANSPARENT };
            let mut clicked = false;
            egui::Frame::new().fill(fill).corner_radius(4.0).show(ui, |ui| {
                ui.set_min_width(176.0);
                if ui.selectable_label(selected, text).clicked() {
                    clicked = true;
                }
            });
            if clicked {
                // Navegar por la barra lateral abandona la vista de creación.
                self.creating_project = false;
                self.active_tab = tab;
            }
        });
        ui.add_space(2.0);
    }

    fn tab_title(ui: &mut Ui, title: &str, subtitle: &str) {
        ui.label(RichText::new(title).size(20.0).strong().color(TEXT_MAIN));
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).size(12.0).color(TEXT_DIM));
        }
        ui.add_space(14.0);
    }

    /// Botón principal azul, como el NEW/CREATE del Hub viejo.
    fn primary_button(ui: &mut Ui, label: &str, size: Vec2) -> egui::Response {
        ui.add_sized(
            size,
            egui::Button::new(RichText::new(label).size(13.0).strong().color(Color32::WHITE)).fill(ACCENT),
        )
    }

    /// Pinta la miniatura de un proyecto en `rect`: su `thumbnail.png` si
    /// la carpeta lo trae; si no, el mosaico generado con su inicial.
    fn paint_thumbnail(&mut self, ui: &Ui, rect: egui::Rect, name: &str, dir: &Path) {
        let key = dir.to_string_lossy().into_owned();
        if !self.thumb_cache.contains_key(&key) {
            let tex = std::fs::read(dir.join("thumbnail.png"))
                .ok()
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .map(|img| {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        &rgba,
                    );
                    ui.ctx().load_texture(
                        format!("project_thumb_{key}"),
                        color,
                        egui::TextureOptions::LINEAR,
                    )
                });
            self.thumb_cache.insert(key.clone(), tex);
        }
        match self.thumb_cache.get(&key).and_then(|t| t.as_ref()) {
            Some(tex) => {
                ui.painter().image(
                    tex.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => paint_generated_tile(ui.painter(), rect, name),
        }
        // Borde del mosaico, para que la miniatura se lea como tarjeta.
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0, CARD_STROKE),
            egui::StrokeKind::Inside,
        );
    }

    /// Tarjeta de proyecto para la cuadrícula: imagen de la escena arriba
    /// y el nombre debajo, para ubicar cada proyecto de un vistazo. Un clic
    /// en la tarjeta lo abre en el editor.
    fn project_card(
        &mut self,
        ui: &mut Ui,
        name: &str,
        desc: &str,
        dir: &Path,
        action: &mut Option<LauncherAction>,
    ) {
        let size = Vec2::new(232.0, 178.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, CARD_BG);
        let stroke = if response.hovered() {
            Stroke::new(1.5, ACCENT)
        } else {
            Stroke::new(1.0, CARD_STROKE)
        };
        painter.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);

        // Imagen de la escena, ocupando la parte alta de la tarjeta.
        let img_rect = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + 8.0, rect.min.y + 8.0),
            egui::pos2(rect.max.x - 8.0, rect.min.y + 124.0),
        );
        self.paint_thumbnail(ui, img_rect, name, dir);

        // Nombre y detalle bajo la imagen.
        painter.text(
            egui::pos2(rect.min.x + 10.0, rect.min.y + 141.0),
            egui::Align2::LEFT_CENTER,
            truncate_chars(name, 30),
            egui::FontId::proportional(14.0),
            TEXT_MAIN,
        );
        painter.text(
            egui::pos2(rect.min.x + 10.0, rect.min.y + 160.0),
            egui::Align2::LEFT_CENTER,
            truncate_chars(desc, 38),
            egui::FontId::proportional(10.5),
            TEXT_DIM,
        );

        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            self.avisar_dotnet_antes_de_abrir();
            *action = Some(LauncherAction::OpenProject(dir.to_path_buf()));
        }
        response.context_menu(|ui| {
            if ui.button("Abrir").clicked() {
                self.avisar_dotnet_antes_de_abrir();
                *action = Some(LauncherAction::OpenProject(dir.to_path_buf()));
                ui.close();
            }
            if ui.button("Abrir carpeta contenedora").clicked() {
                self.accion_tarjeta = Some(AccionTarjeta::AbrirContenedora(dir.to_path_buf()));
                ui.close();
            }
            if ui.button("Renombrar…").clicked() {
                self.accion_tarjeta = Some(AccionTarjeta::Renombrar(dir.to_path_buf()));
                ui.close();
            }
            ui.separator();
            if ui.button("Quitar de la lista").clicked() {
                self.accion_tarjeta = Some(AccionTarjeta::Quitar(dir.to_path_buf()));
                ui.close();
            }
            if ui.button("Eliminar del disco…").clicked() {
                self.accion_tarjeta = Some(AccionTarjeta::Eliminar(dir.to_path_buf()));
                ui.close();
            }
        });
    }

    /// Fila de lista estilo Hub viejo: nombre, descripción/ruta y un botón.
    fn render_row<F: FnOnce()>(ui: &mut Ui, title: &str, desc: &str, btn_label: &str, accent: Color32, on_click: F) {
        egui::Frame::new()
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_STROKE))
            .corner_radius(4.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(4.0, 40.0), egui::Sense::hover());
                    ui.painter().rect_filled(bar_rect, 2.0, accent);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(14.0).strong().color(TEXT_MAIN));
                        ui.label(RichText::new(desc).size(11.5).color(TEXT_DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        if ui.add_sized(Vec2::new(130.0, 28.0), egui::Button::new(RichText::new(btn_label).size(12.5).strong())).clicked() {
                            on_click();
                        }
                    });
                });
                ui.add_space(8.0);
            });
    }

    fn render_samples_tab(&mut self, ui: &mut Ui, action: &mut Option<LauncherAction>) {
        Self::tab_title(ui, "Ejemplos", "Escenas de ejemplo incluidas con el motor. Se abren al momento en el editor, sin descargar nada.");
        if self.sin_motor_hub() {
            ui.add_space(8.0);
            ui.label(RichText::new("⚠ Sin motor instalado: ve a Instalaciones y descarga el motor para poder abrir los ejemplos.").size(12.5).color(Color32::from_rgb(176, 42, 42)));
            return;
        }
        Self::render_row(ui, "★ 3D Platformer & Physics Demo (Escena de Prueba)",
            "Plataformas 3D, cuerpo rígido Rapier3D, script C# PlayerController (CoreCLR), audio Kira y shader PBR con luz solar.",
            "▶ Abrir", ACCENT,
            || *action = Some(LauncherAction::LoadSampleScene(SampleScenePreset::PlatformerDemo)));
        ui.add_space(8.0);
        Self::render_row(ui, "🎲 Physics Playground (Rapier3D)",
            "Cubos rígidos apilados, colisiones Cuboid, fricción y restitución (rebote) ajustables.",
            "▶ Abrir", Color32::from_rgb(255, 140, 0),
            || *action = Some(LauncherAction::LoadSampleScene(SampleScenePreset::PhysicsPlayground)));
        ui.add_space(8.0);
        Self::render_row(ui, "💡 Audio & Dynamic Lighting Showcase",
            "Luz direccional y puntual con gizmos de alcance y orientación, clips de audio y transformadas espaciales.",
            "▶ Abrir", Color32::from_rgb(220, 180, 30),
            || *action = Some(LauncherAction::LoadSampleScene(SampleScenePreset::AudioLightingShowcase)));
        ui.add_space(8.0);
        Self::render_row(ui, "🏆 Complete 3D Game Showcase (Juego Completo)",
            "Juego completo: jugador físico, cámara orbital, plataformas, gemas recolectables con audio 3D, HUD Canvas (Score & Timer) y meta.",
            "▶ Abrir", Color32::from_rgb(90, 180, 60),
            || *action = Some(LauncherAction::LoadSampleScene(SampleScenePreset::FullSampleGame)));
        // Demos de archivo: vienen en el paquete publicado como .scene.json.
        ui.add_space(8.0);
        Self::render_row(ui, "🎯 Demo FPS — POLYGON",
            "La demo final: escenario POLYGON de Synty, jugador con armas por datos y enemigo con barra de vida. Se carga desde su archivo de escena.",
            "▶ Abrir", Color32::from_rgb(200, 60, 60),
            || *action = Some(LauncherAction::OpenSceneFile(PathBuf::from("assets/scenes/DemoFpsPolygon.scene.json"))));
        ui.add_space(8.0);
        Self::render_row(ui, "🌆 Escaparate — Shaders y clima",
            "Escena escaparate: shaders, materiales, lluvia, tormenta de arena y portal. Se carga desde su archivo de escena.",
            "▶ Abrir", Color32::from_rgb(60, 120, 200),
            || *action = Some(LauncherAction::OpenSceneFile(PathBuf::from("assets/scenes/Fase9Escaparate.scene.json"))));
    }

    fn render_projects_tab(&mut self, ui: &mut Ui, action: &mut Option<LauncherAction>) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Proyectos").size(20.0).strong().color(TEXT_MAIN));
                ui.label(RichText::new("Tus proyectos de GlassEnginer en este equipo.").size(12.0).color(TEXT_DIM));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Como en el Hub viejo: NEW en azul, ADD/Abrir en claro.
                // Sin motor en modo Hub, Nuevo y Abrir se pintan deshabilitados.
                let sin_motor_botones = self.sin_motor_hub();
                if ui.add_enabled_ui(!sin_motor_botones, |ui| Self::primary_button(ui, "➕ Nuevo", Vec2::new(110.0, 30.0)).clicked()).inner {
                    self.creating_project = true;
                }
                if ui.add_enabled_ui(!sin_motor_botones, |ui| ui.add_sized(Vec2::new(110.0, 30.0), egui::Button::new(RichText::new("📂 Abrir").size(13.0))).clicked()).inner {
                    // Selector de carpetas del sistema (como el «Open» del
                    // Hub de Unity): validar, registrar y abrir.
                    self.error_abrir = None;
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Abrir proyecto de GlassEnginer")
                        .pick_folder()
                    {
                        match abrir_carpeta_proyecto(&mut self.update_store, &dir) {
                            Ok(apertura) => {
                                if let Err(e) = self.update_store.save() {
                                    log::warn!("No se pudo guardar el registro de proyectos: {e}");
                                }
                                *action = Some(apertura);
                            }
                            Err(mensaje) => self.error_abrir = Some(mensaje),
                        }
                    }
                }
            });
        });
        ui.add_space(10.0);
        let sin_motor = self.sin_motor_hub();
        if sin_motor {
            ui.label(RichText::new("⚠ Sin motor instalado: ve a Instalaciones y descarga el motor para poder crear y abrir proyectos.").size(12.5).color(egui::Color32::from_rgb(235, 180, 70)));
            ui.add_space(8.0);
        }

        if let Some(error) = &self.error_abrir {
            ui.label(
                RichText::new(format!("⚠ {error}"))
                    .size(12.5)
                    .color(Color32::from_rgb(176, 60, 40)),
            );
            ui.add_space(6.0);
        }

        // Buscador (como en el Hub viejo: filtra la lista al escribir).
        ui.horizontal(|ui| {
            ui.label(RichText::new("🔎").size(13.0).color(TEXT_DIM));
            ui.add_sized(Vec2::new(280.0, 24.0), egui::TextEdit::singleline(&mut self.search_filter).hint_text("Buscar proyectos…"));
        });
        ui.add_space(12.0);

        // Cuadrícula de proyectos: cada uno en su cuadro, con la imagen de
        // su escena y el nombre debajo. La lista une el proyecto del
        // directorio de trabajo, el registro persistente del Launcher
        // (proyectos creados o abiertos, vivan donde vivan) y el escaneo
        // de la carpeta de proyectos por defecto, incluido el heredado de
        // doble carpeta de builds viejas. Sin duplicados.
        let filter = self.search_filter.to_lowercase();
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let projects = descubrir_proyectos(&self.update_store.projects, &self.update_store.ocultos, &default_projects_dir(), &cwd);
        let mut shown = 0;
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);
        ui.horizontal_wrapped(|ui| {
            for (name, desc, dir) in &projects {
                if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                    continue;
                }
                shown += 1;
                // Todas las tarjetas, incluida la del directorio de trabajo
                // si tiene project.glass, abren SU proyecto.
                ui.add_enabled_ui(!sin_motor, |ui| self.project_card(ui, name, desc, dir, action));
            }
        });
        // Acción del menú contextual elegida en alguna tarjeta.
        if let Some(accion) = self.accion_tarjeta.take() {
            match accion {
                AccionTarjeta::AbrirContenedora(dir) => abrir_carpeta_contenedora(&dir),
                AccionTarjeta::Renombrar(dir) => {
                    let nombre = nombre_proyecto(&dir);
                    self.renombrando = Some((dir, nombre));
                }
                AccionTarjeta::Quitar(dir) => {
                    self.update_store.quitar_de_la_lista(&dir);
                    let _ = self.update_store.save();
                }
                AccionTarjeta::Eliminar(dir) => {
                    self.confirmar_borrado = Some(dir);
                }
            }
        }

        // Ventana de renombrar.
        if let Some((dir, mut texto)) = self.renombrando.take() {
            let mut abierta = true;
            let mut confirmar = false;
            let mut cancelar = false;
            egui::Window::new("Renombrar proyecto")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .open(&mut abierta)
                .show(ui.ctx(), |ui| {
                    ui.label("Nuevo nombre (también se renombra la carpeta en el disco):");
                    ui.text_edit_singleline(&mut texto);
                    ui.horizontal(|ui| {
                        if ui.button("Renombrar").clicked() {
                            confirmar = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            cancelar = true;
                        }
                    });
                });
            if confirmar {
                match renombrar_proyecto(&mut self.update_store, &dir, &texto) {
                    Ok(_) => {
                        let _ = self.update_store.save();
                        self.error_abrir = None;
                    }
                    Err(e) => self.error_abrir = Some(e),
                }
            } else if !cancelar && abierta {
                self.renombrando = Some((dir, texto));
            }
        }

        // Ventana de confirmación de borrado.
        if let Some(dir) = self.confirmar_borrado.take() {
            let mut abierta = true;
            let mut confirmar = false;
            let mut cancelar = false;
            egui::Window::new("Eliminar proyecto del disco")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .open(&mut abierta)
                .show(ui.ctx(), |ui| {
                    ui.label(format!(
                        "Se eliminará la carpeta entera del proyecto:\n{}\n\nEsta acción no se puede deshacer.",
                        dir.display()
                    ));
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Eliminar del disco").color(egui::Color32::from_rgb(220, 70, 50)),
                            ))
                            .clicked()
                        {
                            confirmar = true;
                        }
                        if ui.button("Cancelar").clicked() {
                            cancelar = true;
                        }
                    });
                });
            if confirmar {
                match eliminar_proyecto_del_disco(&mut self.update_store, &dir) {
                    Ok(()) => {
                        let _ = self.update_store.save();
                        self.error_abrir = None;
                    }
                    Err(e) => self.error_abrir = Some(e),
                }
            } else if !cancelar && abierta {
                self.confirmar_borrado = Some(dir);
            }
        }

        if projects.is_empty() {
            ui.label(
                RichText::new(
                    "Todavía no hay proyectos en este equipo. Crea uno con «➕ Nuevo» o abre uno existente con «📂 Abrir».",
                )
                .size(12.0)
                .color(TEXT_DIM),
            );
        } else if shown == 0 {
            ui.label(RichText::new("Ningún proyecto coincide con la búsqueda.").size(12.0).color(TEXT_DIM));
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Consejo: deja un archivo thumbnail.png en la carpeta de un proyecto y el Hub lo usará como miniatura.")
                .size(11.5)
                .color(TEXT_DIM),
        );
    }

    /// Vista integrada de creación: el diálogo clásico del Hub viejo
    /// (plantillas a la izquierda, ajustes a la derecha) convertido en una
    /// página del Launcher, SIN ventana emergente.
    fn render_create_view(&mut self, ui: &mut Ui, action: &mut Option<LauncherAction>) {
        // Validación en vivo del formulario (la misma que aplica la
        // creación en disco): si la carpeta destino ya tiene un proyecto
        // o contenido, el botón se apaga y el motivo se ve bajo la
        // ubicación, como en el Unity Hub.
        let validacion_creacion = glass_launcher::archivos::validar_creacion_proyecto(
            &self.new_name,
            std::path::Path::new(&self.new_path),
        );
        ui.label(RichText::new("Crear un proyecto nuevo").size(20.0).strong().color(TEXT_MAIN));
        let texto_cabecera = if self.es_hub {
            format!("GlassEnginer Hub v{} • Todo se crea en tu equipo, sin conexión.", glass_launcher::updates::HUB_VERSION)
        } else {
            format!("GlassEnginer v{} • Todo se crea en tu equipo, sin conexión.", glass_launcher::updates::ENGINE_VERSION)
        };
        ui.label(
            RichText::new(texto_cabecera)
                .size(12.0)
                .color(TEXT_DIM),
        );
        ui.add_space(16.0);

        ui.horizontal_top(|ui| {
            // ----- Plantillas (izquierda) -----
            ui.vertical(|ui| {
                ui.label(RichText::new("Plantillas").size(14.0).strong().color(TEXT_MAIN));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for template in [
                        ProjectTemplate::Platformer3D,
                        ProjectTemplate::PhysicsSandbox,
                        ProjectTemplate::EmptyScene,
                    ] {
                        self.template_card(ui, template);
                        ui.add_space(10.0);
                    }
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(self.new_template.display_name()).size(12.0).color(TEXT_DIM),
                );
            });

            ui.add_space(28.0);

            // ----- Ajustes (derecha) -----
            ui.vertical(|ui| {
                ui.label(RichText::new("Ajustes").size(14.0).strong().color(TEXT_MAIN));
                ui.add_space(8.0);
                ui.label(RichText::new("Nombre del proyecto *").size(12.0).color(ACCENT_DARK));
                ui.add_sized(Vec2::new(300.0, 26.0), egui::TextEdit::singleline(&mut self.new_name));
                ui.add_space(10.0);
                ui.label(RichText::new("Ubicación *").size(12.0).color(ACCENT_DARK));
                ui.add_sized(Vec2::new(300.0, 26.0), egui::TextEdit::singleline(&mut self.new_path));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("La carpeta del proyecto se crea en esa ubicación.")
                        .size(11.5)
                        .color(TEXT_DIM),
                );
                if let Err(motivo) = &validacion_creacion {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("⚠ {motivo}"))
                            .size(11.5)
                            .color(egui::Color32::from_rgb(200, 60, 50)),
                    );
                }
                ui.add_space(16.0);
                ui.label(RichText::new("Así se verá en tu lista de proyectos:").size(12.0).color(TEXT_DIM));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(104.0, 66.0), egui::Sense::hover());
                    let preview_name = if self.new_name.trim().is_empty() {
                        "Sin nombre"
                    } else {
                        self.new_name.trim()
                    };
                    paint_generated_tile(ui.painter(), rect, preview_name);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(preview_name).size(14.0).strong().color(TEXT_MAIN));
                        ui.label(RichText::new(self.new_template.short_name()).size(11.5).color(TEXT_DIM));
                    });
                });
            });
        });

        ui.add_space(22.0);
        ui.separator();
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let name_ok = validacion_creacion.is_ok();
            let create = ui.add_enabled_ui(name_ok, |ui| {
                Self::primary_button(ui, "Crear proyecto", Vec2::new(150.0, 32.0))
            });
            if create.inner.clicked() {
                *action = Some(LauncherAction::CreateProject {
                    name: self.new_name.clone(),
                    path: PathBuf::from(&self.new_path),
                    template: self.new_template,
                });
                self.creating_project = false;
            }
            if ui.add_sized(Vec2::new(110.0, 32.0), egui::Button::new(RichText::new("Cancelar").size(13.0))).clicked() {
                self.creating_project = false;
            }
        });
    }

    /// Tarjeta de plantilla seleccionable: mosaico con su glifo, nombre y
    /// una línea de descripción, como las del Hub viejo.
    fn template_card(&mut self, ui: &mut Ui, template: ProjectTemplate) {
        let size = Vec2::new(168.0, 138.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let selected = self.new_template == template;
        let painter = ui.painter();
        let fill = if selected { SELECTED_BG } else { CARD_BG };
        painter.rect_filled(rect, 6.0, fill);
        let stroke = if selected {
            Stroke::new(2.0, ACCENT)
        } else if response.hovered() {
            Stroke::new(1.0, ACCENT_DARK)
        } else {
            Stroke::new(1.0, CARD_STROKE)
        };
        painter.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);

        // Mosaico superior con el glifo de la plantilla.
        let tile = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + 10.0, rect.min.y + 10.0),
            egui::pos2(rect.max.x - 10.0, rect.min.y + 74.0),
        );
        painter.rect_filled(tile, 4.0, template.tile_color());
        painter.text(
            tile.center(),
            egui::Align2::CENTER_CENTER,
            template.glyph(),
            egui::FontId::proportional(30.0),
            Color32::WHITE,
        );
        painter.text(
            egui::pos2(rect.center().x, rect.min.y + 92.0),
            egui::Align2::CENTER_CENTER,
            template.short_name(),
            egui::FontId::proportional(13.5),
            TEXT_MAIN,
        );
        // Descripción corta en dos líneas como máximo, centrada.
        let (line1, line2) = wrap_two_lines(template.short_desc(), 25);
        painter.text(
            egui::pos2(rect.center().x, rect.min.y + 110.0),
            egui::Align2::CENTER_CENTER,
            line1,
            egui::FontId::proportional(10.0),
            TEXT_DIM,
        );
        if !line2.is_empty() {
            painter.text(
                egui::pos2(rect.center().x, rect.min.y + 123.0),
                egui::Align2::CENTER_CENTER,
                line2,
                egui::FontId::proportional(10.0),
                TEXT_DIM,
            );
        }

        if response.clicked() {
            self.new_template = template;
        }
    }

    fn render_learn_tab(&mut self, ui: &mut Ui) {
        Self::tab_title(ui, "Aprender", "Guía de inicio rápido y atajos del editor. Todo este contenido viene con el motor: no hace falta conexión.");
        egui::Frame::new()
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_STROKE))
            .corner_radius(6.0)
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("🎮 Atajos en la vista de escena").size(15.0).strong().color(ACCENT_DARK));
                        ui.label("• [ Q ] Herramienta Mano: desplazamiento libre (Pan) con clic y arrastre.");
                        ui.label("• [ W ] Herramienta Mover: gizmo 3D de traslación en ejes X, Y, Z.");
                        ui.label("• [ E ] Herramienta Rotar: anillos orbitales para orientar el objeto.");
                        ui.label("• [ R ] Herramienta Escalar: anclas en los extremos para redimensionar.");
                        ui.label("• [ Clic izquierdo ]: selección de objetos, cámaras y luces por raycasting.");
                        ui.label("• [ Clic derecho ]: órbita 3D de la cámara de edición.");
                        ui.label("• [ Rueda del ratón ]: zoom hacia el punto de enfoque.");
                        ui.label("• [ Delete ]: eliminar el objeto seleccionado.");
                        ui.add_space(10.0);
                        ui.label(RichText::new("🌿 Jerarquía estilo Unity").size(15.0).strong().color(ACCENT_DARK));
                        ui.label("• Arrastrar al centro de un objeto: anidarlo dentro de ese padre.");
                        ui.label("• Arrastrar al borde superior/inferior: reordenar con línea de inserción.");
                        ui.label("• Arrastrar al fondo vacío: desemparentar a la raíz.");
                        ui.label("• Clic derecho en una fila: menú contextual de creación y duplicado.");
                        ui.add_space(10.0);
                        ui.label(RichText::new("📜 Scripting C# (.NET CoreCLR)").size(15.0).strong().color(ACCENT_DARK));
                        ui.label("• Clases derivadas de GlassBehaviour con Awake(), Update(), OnCollisionEnter().");
                        ui.label("• Variables públicas editables en vivo desde el Inspector.");
                        ui.label("• Y con el MCP nativo, una IA puede trabajar el proyecto directamente.");
                    });
                    ui.add_space(16.0);
                });
                ui.add_space(12.0);
            });
    }

    fn render_community_tab(&mut self, ui: &mut Ui) {
        Self::tab_title(ui, "Comunidad", "El rincón para compartir lo que la gente crea con GlassEnginer.");
        egui::Frame::new()
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0, CARD_STROKE))
            .corner_radius(6.0)
            .show(ui, |ui| {
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("🌐 Todavía no hay comunidad en línea").size(15.0).strong().color(TEXT_MAIN));
                        ui.add_space(6.0);
                        ui.label(RichText::new("Aquí podrás subir y descargar creaciones de otros usuarios: juegos, mapas, shaders del grafo (como los prefabricados de agua o láser) y proyectos de ejemplo.").size(12.5).color(TEXT_DIM));
                        ui.add_space(6.0);
                        ui.label(RichText::new("El Launcher trabaja sin conexión; la única parte que usa internet es Instalaciones, y solo cuando tú pides buscar actualizaciones.").size(12.5).color(TEXT_DIM));
                        ui.add_space(12.0);
                        // Sin repositorio en línea, el botón queda deshabilitado:
                        // nada de prometer una red que aún no existe.
                        ui.add_enabled(false, egui::Button::new(RichText::new("Explorar la comunidad (próximamente)").size(13.0)));
                    });
                    ui.add_space(16.0);
                });
                ui.add_space(16.0);
            });
    }

    /// Hay motor gestionado listo para lanzar (solo importa en
    /// modo Hub).
    fn motor_lanzable() -> Option<(std::path::PathBuf, String)> {
        glass_launcher::updates::objetivo_sonda()
    }

    fn sin_motor_hub(&self) -> bool {
        self.es_hub && Self::motor_lanzable().is_none()
    }

    fn lanzar_comprobacion_dotnet(
        &mut self,
        req: &glass_launcher::dependencias::RequisitoDotnet,
    ) {
        let req = glass_launcher::dependencias::RequisitoDotnet {
            framework: req.framework.clone(),
            mayor: req.mayor,
        };
        let (tx, rx) = std::sync::mpsc::channel();

        self.dep_rx = Some(rx);
        self.dep_comprobacion_iniciada = true;
        self.dep_trabajando = Some("Comprobando .NET…".into());

        std::thread::spawn(move || {
            let estado = glass_launcher::dependencias::comprobar_dotnet(&req);
            let _ = tx.send(DepMsg::Comprobado(estado));
        });
    }

    #[cfg(target_os = "windows")]
    fn lanzar_descarga_dotnet(
        &mut self,
        req: &glass_launcher::dependencias::RequisitoDotnet,
    ) {
        let req = glass_launcher::dependencias::RequisitoDotnet {
            framework: req.framework.clone(),
            mayor: req.mayor,
        };
        let (tx, rx) = std::sync::mpsc::channel();

        self.dep_rx = Some(rx);
        self.dep_trabajando =
            Some(format!("Descargando .NET {} Runtime…", req.mayor));

        std::thread::spawn(move || {
            let resultado = (|| -> Result<std::path::PathBuf, String> {
                let inst =
                    glass_launcher::dependencias::instalador_dotnet_windows(&req)?;
                let cache = glass_launcher::updates::data_root().join("cache");
                std::fs::create_dir_all(&cache).map_err(|e| {
                    format!("No se pudo crear la carpeta de caché: {e}")
                })?;

                let ruta = cache.join(format!(
                    "dotnet-runtime-{}.exe",
                    inst.version
                ));
                glass_launcher::dependencias::descargar_instalador_dotnet(
                    &inst, &ruta,
                )?;
                Ok(ruta)
            })();

            let _ = tx.send(DepMsg::Instalador(resultado));
        });
    }

    fn recoger_dependencias(
        &mut self,
        ui: &mut egui::Ui,
        req: &glass_launcher::dependencias::RequisitoDotnet,
    ) {
        const ESPERA_INSTALACION: &str =
            "Esperando a que termine la instalación…";

        let mensaje = self
            .dep_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());

        if let Some(mensaje) = mensaje {
            self.dep_rx = None;

            match mensaje {
                DepMsg::Comprobado(estado) => {
                    let es_ok = matches!(
                        &estado,
                        glass_launcher::dependencias::EstadoDotnet::Ok { .. }
                    );
                    let venia_del_instalador =
                        self.dep_instalador_lanzado_en.is_some();

                    self.dep_estado = Some(estado);
                    self.dep_trabajando = None;

                    if venia_del_instalador {
                        if es_ok {
                            self.dep_instalador_lanzado_en = None;
                            self.dep_ultimo_sondeo = None;
                            self.status_message = Some(
                                "✔ .NET 8 instalado. Si el editor ya estaba abierto, ciérralo y vuelve a abrirlo para activar los scripts C#."
                                    .into(),
                            );
                        } else {
                            self.dep_trabajando =
                                Some(ESPERA_INSTALACION.into());
                        }
                    }
                }
                DepMsg::Instalador(Ok(ruta)) => {
                    #[cfg(target_os = "windows")]
                    {
                        match std::process::Command::new(&ruta).spawn() {
                            Ok(_) => {
                                self.dep_instalador_lanzado_en =
                                    Some(std::time::Instant::now());
                                self.dep_ultimo_sondeo =
                                    Some(std::time::Instant::now());
                                self.dep_trabajando =
                                    Some(ESPERA_INSTALACION.into());
                            }
                            Err(e) => {
                                self.dep_trabajando = None;
                                self.status_message = Some(format!(
                                    "✖ No se pudo abrir el instalador de .NET: {e}"
                                ));
                            }
                        }
                    }

                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = ruta;
                        self.dep_trabajando = None;
                    }
                }
                DepMsg::Instalador(Err(e)) => {
                    self.dep_trabajando = None;
                    self.status_message =
                        Some(format!("✖ No se pudo descargar .NET: {e}"));
                }
            }
        }

        if let Some(lanzado_en) = self.dep_instalador_lanzado_en {
            if lanzado_en.elapsed() >= std::time::Duration::from_secs(10 * 60) {
                self.dep_instalador_lanzado_en = None;
                self.dep_ultimo_sondeo = None;
                self.dep_trabajando = None;
                self.dep_rx = None;
            } else {
                ui.ctx().request_repaint_after(
                    std::time::Duration::from_secs(3),
                );

                let toca_sondear = self
                    .dep_ultimo_sondeo
                    .map(|ultimo| {
                        ultimo.elapsed()
                            >= std::time::Duration::from_secs(3)
                    })
                    .unwrap_or(true);

                if toca_sondear && self.dep_rx.is_none() {
                    self.dep_ultimo_sondeo =
                        Some(std::time::Instant::now());
                    self.lanzar_comprobacion_dotnet(req);
                    self.dep_trabajando = Some(ESPERA_INSTALACION.into());
                }
            }
        }
    }

    /// El aviso de dependencias (.NET) como notificación del pie de
    /// ventana (orden de D3m3tr10, 2026-12-03): una línea con el
    /// estado, su acción si falta .NET y una ✕ para cerrarla en esta
    /// sesión. Sustituye al bloque «Dependencias» que ocupaba el
    /// alto de la pestaña Instalaciones.
    fn dibujar_aviso_dependencias(
        &mut self,
        ui: &mut egui::Ui,
        req: &glass_launcher::dependencias::RequisitoDotnet,
    ) {
        use glass_launcher::dependencias::EstadoDotnet;

        let mut recomprobar = false;
        #[cfg(target_os = "windows")]
        let mut descargar = false;
        let mut cerrar = false;

        // Con ajuste de línea: en Linux el estado de problema trae el
        // comando de instalación y la fila entera no cabe a 1280 px;
        // sin wrap la ✕ quedaba fuera de la ventana.
        ui.horizontal_wrapped(|ui| {
            if let Some(texto) = self.dep_trabajando.clone() {
                ui.spinner();
                ui.label(RichText::new(texto).size(12.5).color(TEXT_DIM));
            }

            match self.dep_estado.as_ref() {
                Some(EstadoDotnet::Ok { version, raiz }) => {
                    ui.label(
                        RichText::new(format!(
                            "✔ .NET {version} instalado en {} — los scripts C# se ejecutan.",
                            raiz.display()
                        ))
                        .size(12.5)
                        .color(OK_GREEN),
                    );
                    if ui.button("Comprobar de nuevo").clicked() {
                        recomprobar = true;
                    }
                }
                Some(EstadoDotnet::SinDotnet) => {
                    ui.label(
                        RichText::new(
                            "✖ Falta .NET 8: sin él, el motor funciona, pero los scripts C# de tus escenas no se ejecutan.",
                        )
                        .size(12.5),
                    );
                }
                Some(EstadoDotnet::SinNet8 { encontradas, .. }) => {
                    let texto = if encontradas.is_empty() {
                        "✖ Hay .NET instalado, pero no .NET 8: sin él, los scripts C# no se ejecutan."
                            .to_owned()
                    } else {
                        format!(
                            "✖ Hay .NET instalado ({}), pero no .NET 8: sin él, los scripts C# no se ejecutan.",
                            encontradas.join(", ")
                        )
                    };
                    ui.label(RichText::new(texto).size(12.5));
                }
                Some(EstadoDotnet::ConflictoDotnetRoot {
                    raiz_env,
                    raiz_buena,
                    version,
                }) => {
                    ui.label(
                        RichText::new(format!(
                            "⚠ DOTNET_ROOT apunta a {}, donde no está .NET 8. Sí hay .NET 8 ({version}) en {}. Corrige o elimina DOTNET_ROOT para que el motor lo use.",
                            raiz_env.display(),
                            raiz_buena.display()
                        ))
                        .size(12.5),
                    );
                    if ui.button("Comprobar de nuevo").clicked() {
                        recomprobar = true;
                    }
                }
                Some(EstadoDotnet::Error(e)) => {
                    ui.label(
                        RichText::new(format!("⚠ No se pudo comprobar .NET: {e}"))
                            .size(12.5),
                    );
                    if ui.button("Comprobar de nuevo").clicked() {
                        recomprobar = true;
                    }
                }
                None => {}
            }

            let mostrar_acciones = matches!(
                self.dep_estado.as_ref(),
                Some(EstadoDotnet::SinDotnet) | Some(EstadoDotnet::SinNet8 { .. })
            );
            if mostrar_acciones {
                #[cfg(target_os = "windows")]
                {
                    if ui.button("Descargar e instalar .NET 8").clicked() {
                        descargar = true;
                    }
                }
                #[cfg(target_os = "linux")]
                {
                    if let Some((distro, comando)) =
                        glass_launcher::dependencias::comando_instalacion_linux()
                    {
                        ui.label(
                            RichText::new(format!("En {distro}:"))
                                .size(12.5)
                                .color(TEXT_DIM),
                        );
                        ui.label(RichText::new(&comando).monospace().size(12.5));
                        if ui.button("Copiar comando").clicked() {
                            ui.ctx().copy_text(comando.clone());
                        }
                    } else {
                        ui.hyperlink_to(
                            glass_launcher::dependencias::URL_DESCARGA_MANUAL,
                            glass_launcher::dependencias::URL_DESCARGA_MANUAL,
                        );
                    }
                }
                #[cfg(not(any(target_os = "windows", target_os = "linux")))]
                {
                    ui.hyperlink_to(
                        glass_launcher::dependencias::URL_DESCARGA_MANUAL,
                        glass_launcher::dependencias::URL_DESCARGA_MANUAL,
                    );
                }
                if ui.button("Comprobar de nuevo").clicked() {
                    recomprobar = true;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("✕")
                    .on_hover_text("Cerrar el aviso (vuelve al abrir el Hub)")
                    .clicked()
                {
                    cerrar = true;
                }
            });
        });

        if recomprobar {
            self.lanzar_comprobacion_dotnet(req);
        }

        #[cfg(target_os = "windows")]
        if descargar {
            self.lanzar_descarga_dotnet(req);
        }

        if cerrar {
            self.dep_aviso_cerrado = true;
        }
    }

    /// Aviso no bloqueante antes de abrir un proyecto: comprueba .NET contra
    /// el motor en uso y, si falta, deja el aviso en la barra de estado y el
    /// estado guardado para Instalaciones. El editor se abre igual.
    fn avisar_dotnet_antes_de_abrir(&mut self) {
        let Some(dir_motor) = glass_launcher::updates::EngineStore::load()
            .en_uso
            .map(|v| {
                glass_launcher::updates::engines_dir_in(
                    &glass_launcher::updates::data_root(),
                )
                .join(v)
            })
        else {
            return;
        };
        let req_dotnet =
            glass_launcher::dependencias::requisito_desde_runtimeconfig(&dir_motor);
        let estado_dotnet = glass_launcher::dependencias::comprobar_dotnet(&req_dotnet);
        if !matches!(
            &estado_dotnet,
            glass_launcher::dependencias::EstadoDotnet::Ok { .. }
        ) {
            self.status_message = Some(
                "Este motor necesita .NET 8 para los scripts C#. El motor abrirá igual; tienes el detalle en el aviso de abajo."
                    .into(),
            );
            // Si el aviso del pie estaba cerrado, un problema real lo
            // vuelve a mostrar.
            self.dep_aviso_cerrado = false;
        }
        self.dep_estado = Some(estado_dotnet);
    }

    /// Recoge el resultado del hilo de actualización del motor
    /// (comprobación o instalación), si ya llegó. Vive en el render
    /// general: antes estaba dentro de Instalaciones y el aviso de
    /// versión nueva solo salía en esa pestaña.
    fn recoger_actualizacion_motor(&mut self, ui: &mut Ui) {
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(UpdateMsg::Checked(Ok(glass_launcher::updates::UpdateCheck::UpToDate))) => {
                    self.update_state = UpdateUiState::UpToDate;
                    self.update_rx = None;
                }
                Ok(UpdateMsg::Checked(Ok(glass_launcher::updates::UpdateCheck::Available(rel)))) => {
                    self.update_state = UpdateUiState::Available(rel);
                    self.update_rx = None;
                }
                Ok(UpdateMsg::Checked(Err(e))) => {
                    self.update_state = UpdateUiState::Error(e);
                    self.update_rx = None;
                }
                Ok(UpdateMsg::Installed(Ok(res))) => {
                    self.update_store = glass_launcher::updates::LauncherStore::load();
                    self.update_state = UpdateUiState::Idle;
                    self.update_rx = None;
                    let mut msg = format!(
                        "✅ Motor v{} instalado y en uso.",
                        res.version
                    );
                    if res.proyectos_migrados > 0 {
                        msg += &format!(" {} proyectos sellados con la version nueva.", res.proyectos_migrados);
                    }
                    if !res.retiradas.is_empty() {
                        msg += &format!(" Versiones retiradas: {}.", res.retiradas.join(", "));
                    }
                    if let Some(c) = &res.conservada {
                        msg += &format!(" La anterior (v{}) se conserva por ser un cambio pesado.", c);
                    }
                    if !res.diferidas.is_empty() {
                        msg += &format!(" Pendientes de borrar (ciérralas si están abiertas): {}.", res.diferidas.join(", "));
                    }
                    self.status_message = Some(msg);
                }
                Ok(UpdateMsg::Installed(Err(e))) => {
                    self.update_state = UpdateUiState::Error(e);
                    self.update_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.update_rx = None;
                    if matches!(self.update_state, UpdateUiState::Checking | UpdateUiState::Working(_)) {
                        self.update_state = UpdateUiState::Error("El hilo de red terminó sin responder.".to_string());
                    }
                }
            }
        }
    }

    /// Avisos ligeros vigentes: el de GPU/driver (lo fija main.rs al
    /// crear el contexto) y los de versión nueva del motor y del Hub
    /// cuando una comprobación los encuentra. Nada de esto descarga
    /// solo: la acción del aviso es un clic, como manda la ley del Hub.
    fn avisos_vigentes(&self) -> Vec<AvisoLigero> {
        let mut avisos = Vec::new();
        if let Some(texto) = &self.gpu_aviso {
            avisos.push(AvisoLigero {
                clave: format!("gpu:{texto}"),
                texto: format!("⚠ {texto}"),
                accion: None,
            });
        }
        if let UpdateUiState::Available(rel) = &self.update_state {
            let tag = rel.tag_name.clone();
            let store_motor = glass_launcher::updates::EngineStore::load();
            let ya_en_uso = self.es_hub
                && store_motor.en_uso.as_deref() == Some(tag.strip_prefix('v').unwrap_or(&tag));
            if !ya_en_uso {
                let accion = if glass_launcher::updates::motor_en_disco(&tag) {
                    AccionAviso::ActivarMotor(tag.clone())
                } else {
                    AccionAviso::InstalarMotor(rel.clone())
                };
                let detalle = if self.es_hub && store_motor.en_uso.is_none() {
                    "aún no hay motor instalado".to_string()
                } else if self.es_hub {
                    format!(
                        "esta copia es v{}",
                        store_motor.en_uso.as_deref().unwrap_or("?")
                    )
                } else {
                    format!("esta copia es v{}", glass_launcher::updates::ENGINE_VERSION)
                };
                avisos.push(AvisoLigero {
                    clave: format!("motor:{tag}"),
                    texto: format!("⬆ Hay una versión nueva del motor: {tag} ({detalle})."),
                    accion: Some(accion),
                });
            }
        }
        if self.es_hub {
            if let UpdateUiState::Available(rel) = &self.hub_update_state {
                avisos.push(AvisoLigero {
                    clave: format!("hub:{}", rel.tag_name),
                    texto: format!("⬆ Hay una versión nueva del Hub: {}.", rel.tag_name),
                    accion: Some(AccionAviso::InstalarHub(rel.clone())),
                });
            }
        }
        avisos
    }

    /// Pinta la banda de avisos sobre el contenido: por aviso, el
    /// texto (con salto al ancho disponible), el botón de su acción
    /// si la tiene, «No mostrar más» (persistente, por clave) y ✕
    /// (solo esta sesión). Sin avisos visibles no pinta nada.
    fn dibujar_avisos(&mut self, ui: &mut Ui) {
        let avisos: Vec<AvisoLigero> = self
            .avisos_vigentes()
            .into_iter()
            .filter(|a| {
                aviso_visible(
                    &a.clave,
                    &self.update_store.avisos_ignorados,
                    &self.avisos_cerrados,
                )
            })
            .collect();
        if avisos.is_empty() {
            return;
        }
        let ocupado = self.update_rx.is_some() || self.hub_update_rx.is_some();
        let mut cerrar: Option<String> = None;
        let mut no_mostrar: Option<String> = None;
        let mut ejecutar: Option<AccionAviso> = None;
        for aviso in &avisos {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(24, 0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&aviso.texto)
                                    .size(12.5)
                                    .color(Color32::from_rgb(176, 124, 0)),
                            )
                            .wrap(),
                        );
                        if let Some(accion) = &aviso.accion {
                            if ui
                                .add_enabled(
                                    !ocupado,
                                    egui::Button::new(RichText::new(accion.etiqueta()).size(12.5)),
                                )
                                .clicked()
                            {
                                ejecutar = Some(accion.clone());
                            }
                        }
                        if ui
                            .small_button("No mostrar más")
                            .on_hover_text("No volver a enseñar este aviso")
                            .clicked()
                        {
                            no_mostrar = Some(aviso.clave.clone());
                        }
                        if ui
                            .small_button("✕")
                            .on_hover_text("Descartar por esta sesión")
                            .clicked()
                        {
                            cerrar = Some(aviso.clave.clone());
                        }
                    });
                });
            ui.add_space(10.0);
        }
        if let Some(clave) = cerrar {
            self.avisos_cerrados.insert(clave);
        }
        if let Some(clave) = no_mostrar {
            self.update_store.ignorar_aviso(&clave);
            if let Err(e) = self.update_store.save() {
                self.status_message = Some(format!("⚠ No se pudo guardar el descarte: {e}"));
            }
        }
        if let Some(accion) = ejecutar {
            self.ejecutar_accion_aviso(accion);
        }
    }

    /// Lanza la acción de un aviso de versión nueva con los mismos
    /// hilos que usaban los botones que había en Instalaciones.
    fn ejecutar_accion_aviso(&mut self, accion: AccionAviso) {
        match accion {
            AccionAviso::InstalarMotor(rel) => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.update_rx = Some(rx);
                self.update_state = UpdateUiState::Working(format!(
                    "Descargando {}, verificando su SHA-256 e instalando…",
                    rel.tag_name
                ));
                std::thread::spawn(move || {
                    let mut store = glass_launcher::updates::LauncherStore::load();
                    let r = glass_launcher::updates::install_release(&rel, &mut store);
                    let _ = tx.send(UpdateMsg::Installed(r));
                });
            }
            AccionAviso::ActivarMotor(tag) => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.update_rx = Some(rx);
                self.update_state = UpdateUiState::Working(format!("Activando {tag}…"));
                std::thread::spawn(move || {
                    let store = glass_launcher::updates::LauncherStore::load();
                    let proyectos: Vec<std::path::PathBuf> = store
                        .projects
                        .iter()
                        .map(|p| std::path::PathBuf::from(&p.path))
                        .collect();
                    let version = tag.strip_prefix('v').unwrap_or(&tag).to_string();
                    let r = glass_launcher::updates::completar_instalacion_en_disco(
                        &glass_launcher::updates::data_root(),
                        &version,
                        &proyectos,
                    );
                    let _ = tx.send(UpdateMsg::Installed(r));
                });
            }
            AccionAviso::InstalarHub(rel) => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.hub_update_rx = Some(rx);
                self.hub_update_state = UpdateUiState::Working(format!(
                    "Descargando el Hub {}, verificando su SHA-256…",
                    rel.tag_name
                ));
                std::thread::spawn(move || {
                    let r = glass_launcher::updates::descargar_actualizacion_hub(&rel)
                        .and_then(|ruta| glass_launcher::updates::aplicar_actualizacion_hub(&ruta));
                    let _ = tx.send(HubUpdateMsg::Aplicada(r));
                });
            }
        }
    }

    fn render_installs_tab(&mut self, ui: &mut Ui) {
        // Instalaciones ligera (orden de D3m3tr10): sin el párrafo de
        // descripción ni el bloque «Dependencias» encima de la lista;
        // el estado de .NET vive en la notificación del pie.
        Self::tab_title(ui, "Instalaciones", "");

        let store_motor = glass_launcher::updates::EngineStore::load();
        let texto_actual: String = if self.es_hub {
            store_motor.en_uso.as_ref().map(|v| format!("v{v}")).unwrap_or_else(|| "sin motor".into())
        } else {
            format!("v{}", glass_launcher::updates::ENGINE_VERSION)
        };
        if self.es_hub {
            ui.label(RichText::new("Motor").size(15.0).strong().color(TEXT_MAIN));
            ui.add_space(4.0);
            match &store_motor.en_uso {
                Some(v) => {
                    Self::render_row(ui, &format!("🧊 GlassEnginer v{v}"),
                        &format!("Motor gestionado en uso (engines/{v})"),
                        "✓ En uso", OK_GREEN,
                        || {});
                }
                None => {
                    ui.label(RichText::new("⚠ Sin motor instalado todavía: busca actualizaciones y descarga el primero para poder abrir proyectos.").size(12.5).color(egui::Color32::from_rgb(235, 180, 70)));
                }
            }
            if let Some(c) = &store_motor.conservada {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("🧊 GlassEnginer v{c}")).size(14.0).strong().color(TEXT_MAIN));
                        ui.label(RichText::new("Conservada por cambio pesado: no se lanza; solo se conserva o se borra.").size(12.0).color(TEXT_DIM));
                    });
                    if ui.button(RichText::new("🗑 Borrar").size(13.0)).clicked() {
                        self.status_message = Some(match glass_launcher::updates::borrar_conservada_en(&glass_launcher::updates::data_root()) {
                            Ok(_) => format!("Versión conservada v{c} borrada."),
                            Err(e) => format!("⚠ {e}"),
                        });
                    }
                });
            }
            let restos = glass_launcher::updates::restos_versions_en(&glass_launcher::updates::data_root());
            if !restos.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Restos del mecanismo viejo en versions/: {}", restos.join(", "))).size(12.5).color(TEXT_DIM));
                    if ui.button(RichText::new("🗑 Borrar restos").size(13.0)).clicked() {
                        self.status_message = Some(match glass_launcher::updates::borrar_versions_en(&glass_launcher::updates::data_root()) {
                            Ok(_) => "Restos de versions/ borrados.".to_string(),
                            Err(e) => format!("⚠ {e}"),
                        });
                    }
                });
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Hub").size(15.0).strong().color(TEXT_MAIN));
            ui.add_space(4.0);
            Self::render_row(ui, &format!("🧊 GlassEnginer Hub v{}", glass_launcher::updates::HUB_VERSION),
                "El propio Hub, en este equipo",
                "✓ En uso", OK_GREEN,
                || {});
            ui.add_space(8.0);
        } else {
            Self::render_row(ui, &format!("🧊 GlassEnginer v{}", glass_launcher::updates::ENGINE_VERSION),
                "Instalada • Esta copia del motor (Vulkan 1.3, Rapier3D, Kira, CoreCLR 8)",
                "✓ En uso", OK_GREEN,
                || {});
        }
        let instalaciones = self.update_store.installations.clone();
        for inst in &instalaciones {
            Self::render_row(ui, &format!("🧊 GlassEnginer v{}", inst.version),
                &format!("Descargada • {}", inst.path),
                "✓ Instalada", OK_GREEN,
                || {});
        }
        ui.add_space(12.0);
        let pendientes = glass_launcher::updates::EngineStore::load().pendientes_borrar;
        if !pendientes.is_empty() {
            ui.label(RichText::new(format!("⏳ Pendientes de borrar: {}. Se retirarán cuando cierres el motor que las está usando.", pendientes.join(", "))).size(12.5).color(TEXT_DIM));
            ui.add_space(12.0);
        }

        // Actualizaciones al mínimo (orden de D3m3tr10): un solo botón
        // busca las del motor y las del Hub a la vez. Si hay versión
        // nueva, el aviso sale en la banda superior con su botón de
        // instalar; aquí solo queda el estado breve. Nada se descarga
        // ni se instala sin un clic.
        let ocupado = self.update_rx.is_some() || self.hub_update_rx.is_some();
        let comprobando = matches!(self.update_state, UpdateUiState::Checking)
            || (self.es_hub && matches!(self.hub_update_state, UpdateUiState::Checking));
        if comprobando {
            ui.add_enabled(false, egui::Button::new(RichText::new("⏳ Comprobando…").size(13.0)));
        } else if ui.add_enabled(!ocupado, egui::Button::new(RichText::new("⬇ Buscar actualizaciones").size(13.0))).clicked() {
            let repo = self.update_store.repo.clone();
            let es_hub = self.es_hub;
            let base = store_motor.en_uso.clone().unwrap_or_else(|| "0.0.0".to_string());
            let (tx, rx) = std::sync::mpsc::channel();
            self.update_rx = Some(rx);
            self.update_state = UpdateUiState::Checking;
            std::thread::spawn(move || {
                let r = if es_hub {
                    glass_launcher::updates::check_update_against(&glass_launcher::updates::api_base(), &repo, &base)
                } else {
                    glass_launcher::updates::check_update(&glass_launcher::updates::api_base(), &repo)
                };
                let _ = tx.send(UpdateMsg::Checked(r));
            });
            if self.es_hub {
                let api = glass_launcher::updates::api_base();
                let repo = self.update_store.repo.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                self.hub_update_rx = Some(rx);
                self.hub_update_state = UpdateUiState::Checking;
                std::thread::spawn(move || {
                    let r = glass_launcher::updates::check_hub_update(&api, &repo);
                    let _ = tx.send(HubUpdateMsg::Checked(r));
                });
            }
        }
        // Estado breve bajo el botón: trabajo en curso, error o «al día»
        // (motor y, en el Hub, también el Hub). El caso «hay versión
        // nueva» no se pinta aquí: es el aviso de la banda superior.
        if let UpdateUiState::Working(f) = &self.update_state {
            let f = f.clone();
            ui.add_space(6.0);
            ui.label(RichText::new(format!("⏳ {f}")).size(12.5).color(TEXT_MAIN));
        }
        if let UpdateUiState::Error(e) = &self.update_state {
            let e = e.clone();
            ui.add_space(6.0);
            ui.label(RichText::new(format!("⚠ {e}")).size(12.5).color(Color32::from_rgb(176, 42, 42)));
        }
        if matches!(self.update_state, UpdateUiState::UpToDate) {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("✓ Estás en la última versión publicada ({texto_actual}).")).size(12.5).color(OK_GREEN));
        }
        if self.es_hub {
            if let UpdateUiState::Working(f) = &self.hub_update_state {
                let f = f.clone();
                ui.add_space(6.0);
                ui.label(RichText::new(format!("⏳ {f}")).size(12.5).color(TEXT_MAIN));
            }
            if let UpdateUiState::Error(e) = &self.hub_update_state {
                let e = e.clone();
                ui.add_space(6.0);
                ui.label(RichText::new(format!("⚠ {e}")).size(12.5).color(Color32::from_rgb(176, 42, 42)));
            }
            if matches!(self.hub_update_state, UpdateUiState::UpToDate) {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("✓ Estás en la última versión del Hub (v{}).", glass_launcher::updates::HUB_VERSION)).size(12.5).color(OK_GREEN));
            }
        }
    }


    fn render_plugins_tab(&mut self, ui: &mut egui::Ui) {
        use glass_launcher::plugins::{self, PluginManifest, PluginStore};
        use std::sync::mpsc::{self, TryRecvError};

        // Respuestas del hilo de red.
        let recibido = self.plugin_rx.as_ref().map(|rx| rx.try_recv());
        match recibido {
            Some(Ok(msg)) => {
                self.plugin_rx = None;
                match msg {
                    PluginMsg::Catalog(Ok(catalogo)) => {
                        self.plugin_catalog = Some(catalogo);
                        self.plugin_state = PluginUiState::Idle;
                    }
                    PluginMsg::Catalog(Err(e)) => self.plugin_state = PluginUiState::Error(e),
                    PluginMsg::Installed(Ok(inst)) => {
                        self.plugin_store = PluginStore::load();
                        self.plugin_state = PluginUiState::Idle;
                        self.status_message =
                            format!("✅ Complemento {} v{} instalado.", inst.id, inst.version).into();
                    }
                    PluginMsg::Installed(Err(e)) => self.plugin_state = PluginUiState::Error(e),
                }
            }
            Some(Err(TryRecvError::Empty)) => ui.ctx().request_repaint(),
            Some(Err(TryRecvError::Disconnected)) => {
                self.plugin_rx = None;
                if matches!(self.plugin_state, PluginUiState::Checking | PluginUiState::Working(_)) {
                    self.plugin_state =
                        PluginUiState::Error("El hilo de red terminó sin responder.".to_owned());
                }
            }
            None => {}
        }

        // Instantáneas para dibujar sin pelear con el préstamo de self.
        let ocupado = self.plugin_rx.is_some();
        let estado = self.plugin_state.clone();
        let catalogo = self.plugin_catalog.clone();
        let store = self.plugin_store.clone();
        let color_error = ui.visuals().error_fg_color;
        let color_aviso = ui.visuals().warn_fg_color;
        // Version contra la que se juzga la compatibilidad (S7): en el
        // Hub, la del motor gestionado en uso; en combinado, la propia.
        let version_motor: Option<String> = if self.es_hub {
            glass_launcher::updates::EngineStore::load().en_uso
        } else {
            Some(glass_launcher::updates::ENGINE_VERSION.to_string())
        };

        ui.label(egui::RichText::new("Complementos").size(22.0).strong().color(TEXT_MAIN));
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Amplía el editor con módulos oficiales. Se activan y desactivan sin reinstalar.")
                .size(13.0)
                .color(TEXT_DIM),
        );
        ui.add_space(8.0);

        if ui
            .add_enabled(!ocupado, egui::Button::new("🔄 Buscar complementos"))
            .clicked()
        {
            let repo = self.update_store.repo.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(PluginMsg::Catalog(plugins::fetch_catalog(&repo)));
            });
            self.plugin_rx = Some(rx);
            self.plugin_state = PluginUiState::Checking;
        }
        ui.add_space(6.0);

        match &estado {
            PluginUiState::Idle => {}
            PluginUiState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new("Consultando el catálogo…").size(13.0).color(TEXT_DIM));
                });
            }
            PluginUiState::Working(texto) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new(texto).size(13.0).color(TEXT_DIM));
                });
            }
            PluginUiState::Error(e) => {
                ui.label(egui::RichText::new(format!("❌ {e}")).size(13.0).color(color_error));
            }
        }
        ui.add_space(6.0);

        // Acciones recogidas durante el dibujado; se aplican al final.
        let mut instalar: Option<PluginManifest> = None;
        let mut alternar: Option<(String, bool)> = None;

        match &catalogo {
            None => {
                ui.label(
                    egui::RichText::new(
                        "Pulsa «Buscar complementos» para ver el catálogo oficial. Los complementos se descargan de GitHub Releases y solo se instalan si su SHA-256 coincide con el del catálogo.",
                    )
                    .size(13.0)
                    .color(TEXT_DIM),
                );
            }
            Some(cat) if cat.plugins.is_empty() => {
                ui.label(
                    egui::RichText::new("El catálogo oficial no contiene complementos todavía.")
                        .size(13.0)
                        .color(TEXT_DIM),
                );
            }
            Some(cat) => {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height((ui.available_height() - 40.0).max(80.0))
                    .show(ui, |ui| {
                        for m in &cat.plugins {
                            let instalado = store.find(&m.id);
                            let requisito = match &version_motor {
                                Some(v) => plugins::engine_incompatibility(m, v),
                                None => Some("sin motor instalado".to_string()),
                            };
                            let compatible = requisito.is_none();

                            ui.group(|ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&m.name).size(15.0).strong().color(TEXT_MAIN));
                                    ui.label(egui::RichText::new(format!("v{}", m.version)).size(13.0).color(TEXT_DIM));
                                });
                                if !m.description.is_empty() {
                                    ui.label(egui::RichText::new(&m.description).size(13.0).color(TEXT_DIM));
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    match instalado {
                                        None => {
                                            if ui
                                                .add_enabled(!ocupado && compatible, egui::Button::new("⬇ Instalar"))
                                                .clicked()
                                            {
                                                instalar = Some(m.clone());
                                            }
                                        }
                                        Some(inst) => {
                                            if plugins::update_available(m, &store) {
                                                ui.label(
                                                    egui::RichText::new(format!("Instalado: v{}", inst.version))
                                                        .size(13.0)
                                                        .color(TEXT_MAIN),
                                                );
                                                if ui
                                                    .add_enabled(
                                                        !ocupado && compatible,
                                                        egui::Button::new(format!("⬆ Actualizar a v{}", m.version)),
                                                    )
                                                    .clicked()
                                                {
                                                    instalar = Some(m.clone());
                                                }
                                            } else {
                                                ui.label(
                                                    egui::RichText::new(format!("Instalado: v{} ✓", inst.version))
                                                        .size(13.0)
                                                        .color(OK_GREEN),
                                                );
                                            }
                                            let texto = if inst.enabled { "Desactivar" } else { "Activar" };
                                            if ui
                                                .add_enabled(
                                                    !ocupado && (inst.enabled || compatible),
                                                    egui::Button::new(texto),
                                                )
                                                .clicked()
                                            {
                                                alternar = Some((m.id.clone(), !inst.enabled));
                                            }
                                        }
                                    }
                                    if let Some(req) = &requisito {
                                        ui.label(
                                            egui::RichText::new(if version_motor.is_none() {
                                                "⚠ Sin motor instalado: instala el motor para usar complementos."
                                                    .to_owned()
                                            } else {
                                                format!("⚠ Requiere motor {req}")
                                            })
                                                .size(13.0)
                                                .color(color_aviso),
                                        );
                                    }
                                });
                            });
                            ui.add_space(6.0);
                        }
                    });
            }
        }

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(
                "Activar o desactivar un complemento no lo desinstala: surte efecto la próxima vez que se abre el editor.",
            )
            .size(12.0)
            .color(TEXT_DIM),
        );

        // Activar/desactivar: inmediato, sin hilo.
        if let Some((id, enabled)) = alternar {
            if self.plugin_store.set_enabled(&id, enabled) {
                let msg = match self.plugin_store.save() {
                    Ok(()) if enabled => format!("✅ Complemento {id} activado."),
                    Ok(()) => format!("Complemento {id} desactivado."),
                    Err(e) => format!("❌ No se pudo guardar el estado de {id}: {e}"),
                };
                self.status_message = msg.into();
            }
        }

        // Instalar/actualizar: descarga y verificación en un hilo.
        if let Some(m) = instalar {
            self.plugin_state = PluginUiState::Working(format!(
                "Descargando {}, verificando su SHA-256 e instalando…",
                m.name
            ));
            let (tx, rx) = mpsc::channel();
            let version = version_motor
                .unwrap_or_else(|| glass_launcher::updates::ENGINE_VERSION.to_string());
            std::thread::spawn(move || {
                let _ = tx.send(PluginMsg::Installed(plugins::install_plugin(&m, &version)));
            });
            self.plugin_rx = Some(rx);
        }
    }
}

#[cfg(test)]
mod tests_descubrimiento {
    use super::{
        abrir_carpeta_proyecto, aviso_visible, canon, descubrir_proyectos,
        eliminar_proyecto_del_disco, renombrar_proyecto, LauncherAction,
    };
    use glass_launcher::updates::ProjectEntry;
    use std::path::PathBuf;

    #[test]
    fn descubre_registro_escaneo_y_legado_sin_duplicados() {
        let raiz = std::env::temp_dir().join(format!(
            "descubre_registro_escaneo_y_legado_sin_duplicados_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&raiz);
        let base = raiz.join("base");
        let proyecto_a = base.join("ProyectoA");
        let legado = base.join("Legado").join("Legado");
        let externo = raiz.join("externo").join("ProyectoExt");
        let inexistente = raiz.join("NoExiste");
        for d in [&proyecto_a, &legado, &externo] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("project.glass"), "{}").unwrap();
        }

        let registrados = [
            ProjectEntry {
                name: "ProyectoExt".to_string(),
                path: externo.to_string_lossy().into_owned(),
                last_opened_unix: 2,
            },
            ProjectEntry {
                name: "Fantasma".to_string(),
                path: inexistente.to_string_lossy().into_owned(),
                last_opened_unix: 1,
            },
        ];

        let salida = descubrir_proyectos(&registrados, &[], &base, &proyecto_a);
        let rutas: Vec<PathBuf> = salida.iter().map(|(_, _, p)| canon(p)).collect();

        assert_eq!(salida.len(), 3);
        assert_eq!(salida[0].0, "ProyectoA");
        assert_eq!(rutas[0], canon(&proyecto_a));
        assert_eq!(rutas[1], canon(&externo));
        assert_eq!(rutas[2], canon(&legado));
        assert!(!rutas.contains(&canon(&inexistente)));

        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn cwd_sin_proyecto_no_aparece() {
        let raiz = std::env::temp_dir().join(format!(
            "cwd_sin_proyecto_no_aparece_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&raiz);
        let base = raiz.join("base");
        let cwd = raiz.join("Instalacion");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();

        let salida = descubrir_proyectos(&[], &[], &base, &cwd);

        assert!(salida.is_empty());

        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn cwd_con_nombre_en_el_meta_lo_usa() {
        let raiz = std::env::temp_dir().join(format!(
            "cwd_con_nombre_en_el_meta_lo_usa_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&raiz);
        let base = raiz.join("base");
        // El cwd cuelga de la base para que el escaneo también lo encuentre.
        let cwd = base.join("MiCarpeta");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("project.glass"), r#"{"name": "MiMotor"}"#).unwrap();

        let salida = descubrir_proyectos(&[], &[], &base, &cwd);
        assert_eq!(salida.len(), 1);
        assert_eq!(salida[0].0, "MiMotor");
        assert_eq!(canon(&salida[0].2), canon(&cwd));

        let registrados = [ProjectEntry {
            name: "MiCarpeta".to_string(),
            path: cwd.to_string_lossy().into_owned(),
            last_opened_unix: 1,
        }];
        let salida = descubrir_proyectos(&registrados, &[], &base, &cwd);
        let rutas: Vec<PathBuf> = salida.iter().map(|(_, _, p)| canon(p)).collect();
        assert_eq!(salida.len(), 1);
        assert_eq!(salida[0].0, "MiMotor");
        assert_eq!(rutas[0], canon(&cwd));

        let _ = std::fs::remove_dir_all(&raiz);
    }
    #[test]
    fn abrir_carpeta_sin_project_glass_da_error_y_no_registra() {
        let dir = std::env::temp_dir().join("glass_p6_sin_proyecto");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = glass_launcher::updates::LauncherStore::default();
        let resultado = abrir_carpeta_proyecto(&mut store, &dir);
        assert!(resultado.is_err());
        assert!(store.projects.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn abrir_carpeta_con_project_glass_registra_y_abre() {
        let dir = std::env::temp_dir().join("glass_p6_con_proyecto");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.glass"), r#"{"name": "ProyectoSeis"}"#).unwrap();
        let mut store = glass_launcher::updates::LauncherStore::default();
        let resultado = abrir_carpeta_proyecto(&mut store, &dir);
        assert!(matches!(resultado, Ok(LauncherAction::OpenProject(_))));
        assert_eq!(store.projects.len(), 1);
        assert_eq!(store.projects[0].name, "ProyectoSeis");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn descubrir_filtra_los_ocultos_en_las_tres_fuentes() {
        let raiz = std::env::temp_dir().join(format!("glass_hub_ocultos_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let base = raiz.join("base");
        let escaneado = base.join("Escaneado");
        let registrado = raiz.join("Registrado");
        let cwd = raiz.join("DelCwd");
        for d in [&escaneado, &registrado, &cwd] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("project.glass"), "{}").unwrap();
        }
        let registrados = vec![glass_launcher::updates::ProjectEntry {
            name: "Registrado".to_string(),
            path: registrado.to_string_lossy().into_owned(),
            last_opened_unix: 1,
        }];
        let ocultos = vec![
            canon(&escaneado).to_string_lossy().into_owned(),
            canon(&registrado).to_string_lossy().into_owned(),
            canon(&cwd).to_string_lossy().into_owned(),
        ];
        let salida = descubrir_proyectos(&registrados, &ocultos, &base, &cwd);
        assert!(salida.is_empty(), "ningún oculto debe listarse: {salida:?}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn quitar_de_la_lista_desregistra_y_oculta() {
        let raiz = std::env::temp_dir().join(format!("glass_hub_quitar_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let dir = raiz.join("Proyecto");
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = glass_launcher::updates::LauncherStore::default();
        store.register_project("Proyecto", &dir);
        assert_eq!(store.projects.len(), 1);
        store.quitar_de_la_lista(&dir);
        assert!(store.projects.is_empty());
        assert!(store.esta_oculto(&dir));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn renombrar_mueve_la_carpeta_y_actualiza_meta_y_registro() {
        let raiz = std::env::temp_dir().join(format!("glass_hub_renombrar_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let dir = raiz.join("Viejo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.glass"), "{\"name\": \"Viejo\"}").unwrap();
        let mut store = glass_launcher::updates::LauncherStore::default();
        store.register_project("Viejo", &dir);
        let nueva = renombrar_proyecto(&mut store, &dir, "Nuevo").unwrap();
        assert!(!dir.exists() && nueva.join("project.glass").is_file());
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(nueva.join("project.glass")).unwrap()).unwrap();
        assert_eq!(meta["name"], "Nuevo");
        assert_eq!(store.projects.len(), 1);
        assert_eq!(store.projects[0].name, "Nuevo");
        assert!(renombrar_proyecto(&mut store, &nueva, "con/barra").is_err());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn eliminar_borra_la_carpeta_y_desregistra() {
        let raiz = std::env::temp_dir().join(format!("glass_hub_eliminar_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let dir = raiz.join("Borrable");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.glass"), "{}").unwrap();
        let mut store = glass_launcher::updates::LauncherStore::default();
        store.register_project("Borrable", &dir);
        eliminar_proyecto_del_disco(&mut store, &dir).unwrap();
        assert!(!dir.exists());
        assert!(store.projects.is_empty());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn aviso_visible_respeta_ignorados_y_cerrados_de_sesion() {
        let ignorados = vec!["motor:v0.10.25.54".to_string()];
        let mut cerrados = std::collections::HashSet::new();
        cerrados.insert("hub:v1.2.0".to_string());

        assert!(aviso_visible("motor:v0.10.25.55", &ignorados, &cerrados));
        assert!(!aviso_visible("motor:v0.10.25.54", &ignorados, &cerrados));
        assert!(!aviso_visible("hub:v1.2.0", &ignorados, &cerrados));
        // Una versión nueva trae otra clave: el aviso vuelve a salir.
        assert!(aviso_visible("hub:v1.3.0", &ignorados, &cerrados));
    }

}