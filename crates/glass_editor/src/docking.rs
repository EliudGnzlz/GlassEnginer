use crate::panels::{
    ConsolePanel, HierarchyPanel, InspectorPanel, MeshToolPanel,
    PlayState, ProjectPanel, ShaderGraphEditorPanel, ViewportPanel,
    CanvasPanel,};
use egui_dock::{DockArea, DockState, NodeIndex, NodePath, TabIndex, TabPath, TabViewer};
use glass_core::SceneManager;
use glass_mcp::SceneState;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EditorTab {
    Hierarchy,
    SceneView,
    GameView,
    Inspector,
    Console,
    Project,
    ShaderGraph,
    MeshForge,
    CanvasUi,
    CanvasView,
}

/// Barras de desplazamiento del cuerpo de cada pestaña (egui_dock envuelve
/// el cuerpo en un `ScrollArea` con ambas barras por defecto). Las vistas
/// de viewport (Escena, Juego y Canvas) no se desplazan con barras, como
/// en Unity: sin barras nunca (orden 2026-12-13). El resto conserva las
/// suyas; sus paneles ya gestionan su propio desplazamiento interno.
fn scroll_bars_pestana(tab: EditorTab) -> [bool; 2] {
    match tab {
        EditorTab::SceneView | EditorTab::GameView | EditorTab::CanvasView => [false, false],
        _ => [true, true],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    Default,
    TwoByThree,
    FourSplit,
    Wide,
}

/// Espacio de trabajo del editor: el de siempre («Editor», con su dock)
/// o el de las herramientas («Herramientas»), donde la herramienta activa
/// manda a cuerpo completo en vez de vivir en una pestaña del dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EspacioTrabajo {
    Editor,
    Herramientas,
}

/// Qué selección se tocó por última vez (incluye la deselección):
/// es el «foco» que enruta la tecla Supr, como la ventana activa
/// de Unity decide si Supr borra un asset o un objeto.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToqueSupr {
    Ninguno,
    Entidad,
    Asset,
}

/// Destino de la tecla Supr según el último toque y qué selecciones
/// siguen vivas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SuprDestino {
    Nada,
    Asset,
    Entidad,
}

/// Regla de enrutado de Supr: actúa sobre la selección tocada más
/// recientemente, y solo si esa selección sigue viva. Si lo último
/// tocado fue una deselección (clic en vacío), Supr no hace nada,
/// igual que en Unity no actúa sobre una ventana sin selección.
pub fn destino_supr(toque: ToqueSupr, hay_asset: bool, hay_entidad: bool) -> SuprDestino {
    match toque {
        ToqueSupr::Asset if hay_asset => SuprDestino::Asset,
        ToqueSupr::Entidad if hay_entidad => SuprDestino::Entidad,
        _ => SuprDestino::Nada,
    }
}

// La zona de agarre del divisor pasa de 3 px a 13 px (1.0 de línea + 12.0 de agarre);
// el ancho visible sigue en 1.0.
pub const ANCHO_AGARRE_DIVISOR: f32 = 12.0;

// Deriva del tema egui activo (como hacía `show_inside` por defecto) y solo ensancha
// el agarre del divisor.
pub fn estilo_dock(estilo_egui: &egui::Style) -> egui_dock::Style {
    let mut estilo = egui_dock::Style::from_egui(estilo_egui);
    estilo.separator.extra_interact_width = ANCHO_AGARRE_DIVISOR;
    estilo
}

pub fn hoja_bajo_cursor(
    estado: &DockState<EditorTab>,
    pos: egui::Pos2,
) -> Option<(NodePath, Vec<EditorTab>, TabIndex)> {
    estado
        .iter_leaves()
        .find(|(_, hoja)| hoja.rect().contains(pos))
        .map(|(path, hoja)| (path, hoja.tabs.clone(), hoja.active))
}

pub fn estado_maximizado(pestanas: Vec<EditorTab>, activa: TabIndex) -> DockState<EditorTab> {
    let mut estado = DockState::new(pestanas);
    let _ = estado.set_active_tab(TabPath::from((NodePath::MAIN_ROOT, activa)));
    estado
}

/// Aviso persistente que se pinta como banda horizontal en la parte superior del editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvisoBanner {
    pub titulo: String,
    pub cuerpo: String,
}

/// Datos para guardar una VARIANTE en edición (Fase E): al guardar, el
/// asset se escribe como `variant_of` + diff contra la base resuelta,
/// no como prefab plano.
#[derive(Debug, Clone)]
pub struct VarianteEnEdicion {
    /// Raíz del proyecto (para resolver la base y su cadena).
    pub raiz_proyecto: std::path::PathBuf,
    /// Fuente de la base, relativa al proyecto.
    pub fuente_base: String,
}

/// Game solo acoplado (orden D3m3tr10 2026-12-20): si la pestaña
/// Game vive en una superficie flotante (layout guardado de antes),
/// se devuelve a la superficie principal. Devuelve si reacopló.
/// Camera Preview es otra cosa: ventanita overlay sobre Escena.
fn reacoplar_game_si_flotante(dock_state: &mut DockState<EditorTab>) -> bool {
    let Some(path) = dock_state.find_tab(&EditorTab::GameView) else {
        return false;
    };
    if path.surface.is_main() {
        return false;
    }
    let _ = dock_state.remove_tab(path);
    dock_state.push_to_first_leaf(EditorTab::GameView);
    if let Some(nueva) = dock_state.find_tab(&EditorTab::GameView) {
        let _ = dock_state.set_active_tab(nueva);
    }
    true
}

pub struct EditorDockingLayout {
    pub hierarchy: HierarchyPanel,
    pub viewport: ViewportPanel,
    pub inspector: InspectorPanel,
    pub console: ConsolePanel,
    /// Panel «Proyecto» con organización de assets estilo Unity
    /// (crear, renombrar, mover y mandar a papelera). Sustituye al
    /// navegador plano y de sólo lectura que vivía en ConsolePanel.
    pub project: ProjectPanel,
    /// Archivos soltados desde el SO mientras la app mostraba la
    /// pantalla de carga (el layout no se renderizaba y el drop se
    /// habría perdido con el frame): la app los encola aquí y
    /// `render` los importa en cuanto el editor está visible.
    soltados_encolados: Vec<std::path::PathBuf>,
    /// Foto por frame de las fuentes en conversión (la escribe main.rs
    /// antes del render; el render se la pasa al panel Proyecto).
    pub conversiones_en_curso: Vec<std::path::PathBuf>,
    /// Foto por frame de los canvas sin set de canvas libre (pool
    /// lleno): la escribe main.rs antes del render (P4); la leen el
    /// Inspector y el panel Canvas para avisar que no se pintan.
    pub canvas_sin_set: std::collections::HashSet<u64>,
    /// Canal de vuelta del panel hacia main.rs: instante en que una
    /// importación terminó. Se copia desde
    /// `project.importacion_completada_en` en el render y main.rs lo
    /// consume tras el render.
    pub importacion_completada_en: Option<std::time::Instant>,
    /// Aviso vigente sobre dependencias .NET (banda superior). `None` = no hay aviso.
    pub aviso_dotnet: Option<AvisoBanner>,
    /// El usuario cerró la banda con «✕» para el aviso vigente.
    aviso_dotnet_oculto: bool,
    /// Aviso vigente de escena pedida que no cargó (banda superior,
    /// bajo la de .NET). `None` = no hay aviso. A diferencia del de
    /// .NET, cerrarlo no se persiste: si otra escena vuelve a fallar,
    /// el aviso reaparece.
    pub aviso_escena: Option<AvisoBanner>,
    /// El usuario cerró la banda con «✕» para el aviso de escena vigente.
    aviso_escena_oculto: bool,
    /// El usuario suprimió el aviso de .NET para siempre (✕ de la banda); se
    /// carga del almacén del Launcher y se persiste al cambiarlo.
    pub aviso_dotnet_suprimido: bool,
    pub shader_graph: ShaderGraphEditorPanel,
    pub mesh_tool: MeshToolPanel,
    /// Panel de edición de Canvas y UI.
    pub canvas_ui: CanvasPanel,
    pub dock_state: DockState<EditorTab>,
    pub maximizado_guardado: Option<DockState<EditorTab>>,
    pub current_preset: LayoutPreset,
    /// Espacio de trabajo activo: el editor de siempre o el de herramientas.
    pub espacio: EspacioTrabajo,
    /// Id (del registro `herramientas`) de la herramienta activa en el
    /// espacio «Herramientas». Si deja de estar disponible, render() la
    /// resuelve a la primera disponible.
    pub herramienta_activa: String,
    pub request_launcher: bool,
    /// Lo fija la app: hay un Hub localizable en este equipo (V3). Sin Hub, el botón de volver se oculta en vez de fallar.
    pub hub_disponible: bool,
    /// Última entidad seleccionada vista por el Inspector (E2).
    pub inspector_prev_entidad: Option<u64>,
    /// Última selección del panel Proyecto vista por el Inspector (E2).
    pub inspector_prev_asset: Option<std::path::PathBuf>,
    /// true si la última selección que cambió fue un .physmat.json:
    /// el Inspector muestra el editor del asset en vez del de la entidad.
    pub inspector_muestra_asset: bool,
    pub request_build_and_run: bool,
    pub request_build_settings: bool,
    /// File → «Abrir carpeta contenedora de la escena»: lo resuelve la app,
    /// que es quien conoce la ruta de la escena abierta.
    pub request_abrir_contenedora_escena: bool,
    /// File → «Copiar ruta de la escena»: lo resuelve la app (misma razón).
    pub request_copiar_ruta_escena: bool,
    pub show_project_settings_dialog: bool,
/// Copia editable de los ejes del Input Manager; None = aún no cargada en este diálogo.
pub input_axes_edit: Option<Vec<glass_scripting::input_axes::InputAxisDef>>,
    pub project_settings: glass_core::ProjectSettings,
    pub status_message: Option<(String, std::time::Instant)>,
    /// Último mensaje de estado para la banda transitoria inferior
    /// (como la barra de estado de Unity): las acciones normales del
    /// editor se anuncian aquí unos segundos, NO en la consola.
    pub status_visible: Option<(String, std::time::Instant)>,
    /// Portapapeles interno de entidades (Ctrl+C/Ctrl+V): subárboles
    /// serializados, como el copiar/pegar de GameObjects de Unity.
    pub portapapeles: Option<crate::portapapeles::PortapapelesEntidades>,
    /// Prefab que el Inspector pidió abrir (fuente relativa al proyecto); lo consume la app.
    pub pending_abrir_prefab: Option<String>,
    /// Prefab en edición: (ruta absoluta del asset, id de su raíz en la escena, datos de variante si el asset es una variante). Única copia; la fija la app.
    pub prefab_en_edicion: Option<(std::path::PathBuf, u64, Option<VarianteEnEdicion>)>,
    /// Enrutado de Supr: valor anterior de cada selección y cuál se
    /// tocó por última vez (ver `destino_supr`).
    pub supr_sel_entidad_prev: Option<u64>,
    pub supr_sel_asset_prev: Option<std::path::PathBuf>,
    pub supr_ultimo_toque: ToqueSupr,
    /// Diálogo "Save Scene As" (equivalente al de Unity).
    pub show_save_as_dialog: bool,
    pub save_as_name: String,
    /// Hash (undo::scene_hash) de la escena en el último guardado o carga:
    /// si el hash actual difiere, la escena tiene cambios sin guardar.
    hash_guardado: u64,
    /// Último momento en que la escena quedó igual que en disco
    /// (guardado con éxito o carga): lo fija `marcar_guardada`, que
    /// es el paso común de todo guardado (manual, Save As, diálogo
    /// de cierre, autoguardado y la carga, que nace limpia).
    pub ultimo_guardado: Option<std::time::Instant>,
    /// Intervalo de autoguardado en minutos (0 = desactivado). Se carga
    /// del almacén del Launcher y se persiste al cambiarlo.
    pub autosave_minutos: u32,
    /// Ventana «Preferencias del editor».
    pub show_preferences_dialog: bool,
    /// Diálogo «cambios sin guardar» abierto (lo pide la app al cerrar).
    pub dialogo_guardar_cierre: bool,
    /// Decisión del usuario en ese diálogo; la consume la app.
    pub decision_cierre: Option<DecisionCierre>,
    /// Diálogo «cambios sin guardar» abierto ante una apertura de
    /// escena (abrir otra escena no pierde la actual en silencio).
    pub dialogo_guardar_apertura: bool,
    /// Decisión del usuario en ese diálogo; la consume la app.
    pub decision_apertura: Option<DecisionCierre>,
    /// Apertura de escena retenida por la guarda, a la espera de la
    /// decisión; la consume la app al resolver el diálogo.
    pub apertura_pendiente: Option<AperturaPendiente>,
    /// La próxima apertura retenida no vuelve a pasar por la guarda
    /// (tras un «No guardar»: el usuario ya descartó los cambios).
    pub apertura_sin_guarda: bool,
    /// Historial de deshacer/rehacer por instantáneas (módulo `undo`).
    pub undo_history: crate::undo::UndoHistory,
    /// Nombre de la escena activa visto en el último frame: si
    /// cambia, la app aplicó una carga y el historial se reinicia.
    undo_escena: String,
    /// True mientras Play/Pause está activo (historial en pausa).
    undo_suspendido: bool,
}

impl Default for EditorDockingLayout {
    fn default() -> Self {
        Self::new()
    }

}

impl EditorDockingLayout {
    /// El espacio que manda de verdad: «Herramientas» solo existe con al
    /// menos una herramienta disponible en el registro; sin ninguna, el
    /// espacio efectivo es siempre «Editor» (las herramientas viven en su
    /// espacio propio, ya no son pestañas del dock).
    pub fn espacio_efectivo(&self, porton_activo: bool) -> EspacioTrabajo {
        match self.espacio {
            EspacioTrabajo::Herramientas if !porton_activo => EspacioTrabajo::Editor,
            e => e,
        }
    }

    /// ¿Está esta pestaña presente en el dock ahora mismo?
    pub fn tab_visible(&self, tab: &EditorTab) -> bool {
        self.dock_state.find_tab(tab).is_some()
    }

    /// ¿Es esta pestaña la ACTIVA de su hoja (la que se pinta)? Una
    /// pestaña presente pero detrás de otra en la misma hoja no se
    /// dibuja en pantalla: renderizar su vista 3D es trabajo tirado
    /// (en Play, Escena queda detrás de Juego y costaba media escena
    /// más su CSM por frame). Con el dock partido y ambas activas en
    /// hojas distintas, las dos devuelven true, como en Unity.
    pub fn tab_activa(&self, tab: &EditorTab) -> bool {
        let Some(ruta) = self.dock_state.find_tab(tab) else { return false };
        let ruta_nodo = NodePath { surface: ruta.surface, node: ruta.node };
        match &self.dock_state[ruta_nodo] {
            egui_dock::Node::Leaf(hoja) => hoja.tabs.get(hoja.active.0).is_some_and(|t| t == tab),
            _ => false,
        }
    }

    /// Muestra u oculta cualquier pestaña del dock. Idempotente.
    pub fn set_tab_visible(&mut self, tab: EditorTab, on: bool) {
        let actual = self.dock_state.find_tab(&tab);
        match (on, actual) {
            (true, None) => self.dock_state.push_to_focused_leaf(tab),
            (false, Some(path)) => {
                let _ = self.dock_state.remove_tab(path);
            }
            _ => {}
        }
    }

    /// ¿Está la ventana 🖼 Canvas como pestaña activa de su hoja?
    /// (Punto de campo modo Canvas, 2026-12-08.) No la hoja con foco:
    /// clicar la vista Escena para usar una herramienta no debe sacar
    /// del modo Canvas.
    fn canvas_activo_en_dock(&self) -> bool {
        self.tab_activa(&EditorTab::CanvasView)
    }

    pub fn new() -> Self {
        // El preset guardado se lee UNA vez y se usa tanto en el literal
        // como en apply_preset: así el arranque no reescribe el archivo
        // (apply_preset solo guarda si el preset cambia).
        let preset_guardado = crate::layout_prefs::cargar_preset();
        let mut slf = Self {
            hierarchy: HierarchyPanel::new(),
            viewport: ViewportPanel::default(),
            inspector: InspectorPanel::new(),
            console: ConsolePanel::default(),
            project: ProjectPanel::new(),
            soltados_encolados: Vec::new(),
            conversiones_en_curso: Vec::new(),
            canvas_sin_set: std::collections::HashSet::new(),
            importacion_completada_en: None,
            aviso_dotnet: None,
            aviso_dotnet_oculto: false,
            aviso_escena: None,
            aviso_escena_oculto: false,
            shader_graph: ShaderGraphEditorPanel::new(),
            mesh_tool: MeshToolPanel::new(),
            canvas_ui: CanvasPanel::new(),
            dock_state: DockState::new(vec![EditorTab::SceneView, EditorTab::GameView]),
            maximizado_guardado: None,
            current_preset: preset_guardado,
            espacio: EspacioTrabajo::Editor,
            herramienta_activa: "meshforge".to_string(),
            request_launcher: false,
            hub_disponible: false,
            inspector_prev_entidad: None,
            inspector_prev_asset: None,
            inspector_muestra_asset: false,
            request_abrir_contenedora_escena: false,
            request_copiar_ruta_escena: false,
            request_build_and_run: false,
            request_build_settings: false,
            show_project_settings_dialog: false,
            input_axes_edit: None,
            show_save_as_dialog: false,
            save_as_name: String::new(),
            hash_guardado: 0,
            ultimo_guardado: None,
            autosave_minutos: crate::updates::LauncherStore::load().autosave_minutes,
            aviso_dotnet_suprimido: crate::updates::LauncherStore::load().ocultar_aviso_dotnet,
            show_preferences_dialog: false,
            dialogo_guardar_cierre: false,
            decision_cierre: None,
            dialogo_guardar_apertura: false,
            decision_apertura: None,
            apertura_pendiente: None,
            apertura_sin_guarda: false,
            undo_history: crate::undo::UndoHistory::new(),
            undo_escena: String::new(),
            undo_suspendido: false,
            project_settings: glass_core::ProjectSettings::load_or_default("project.json"),
            status_message: None,
            status_visible: None,
            portapapeles: None,
            pending_abrir_prefab: None,
            prefab_en_edicion: None,
            supr_sel_entidad_prev: None,
            supr_sel_asset_prev: None,
            supr_ultimo_toque: ToqueSupr::Ninguno,
        };
        slf.apply_preset(preset_guardado);
        slf
    }

    /// Trae la pestaña de Juego al frente (al entrar en Play, como en
    /// Unity: dar a Play lleva a la pantalla de juego). Si el layout
    /// actual no tiene pestaña de Juego, no hace nada.
    pub fn focus_game_tab(&mut self) {
        // Orden D3m3tr10 2026-12-20: Game solo acoplado, sin ventana
        // flotante. La ventanita que se queda es Camera Preview
        // sobre Escena. Si un layout guardado trae Game flotante, se
        // reacopla antes de traerlo al frente.
        reacoplar_game_si_flotante(&mut self.dock_state);
        if let Some(path) = self.dock_state.find_tab(&EditorTab::GameView) {
            let _ = self.dock_state.set_active_tab(path);
        }
    }

    pub fn apply_preset(&mut self, preset: LayoutPreset) {
        // El preset reconstruye el layout; el estado maximizado guardado queda obsoleto.
        self.maximizado_guardado = None;
        // Guardar solo si el preset CAMBIA: sin el guarda, cada construcción
        // (incluidos los tests) reescribía el archivo aunque el valor fuera
        // el mismo que ya estaba guardado. El match siempre se ejecuta (un
        // «Restablecer» debe reconstruir el layout aunque el preset no cambie).
        if preset != self.current_preset {
            self.current_preset = preset;
            let _ = crate::layout_prefs::guardar_preset(preset);
        }
        match preset {
            LayoutPreset::Default => {
                let mut state = DockState::new(vec![EditorTab::SceneView, EditorTab::GameView]);
                let surface = state.main_surface_mut();

                surface.split_left(
                    NodeIndex::root(),
                    0.20,
                    vec![EditorTab::Hierarchy],
                );
                // La Herramienta 3D ya no es una pestaña: vive en el
                // espacio de trabajo «Herramientas».
                let pestanas_abajo: Vec<EditorTab> = vec![
                    EditorTab::Console,
                    EditorTab::Project,
                    EditorTab::ShaderGraph,
                ];
                surface.split_below(NodeIndex::root(), 0.72, pestanas_abajo);
                surface.split_right(
                    NodeIndex::root(),
                    0.74,
                    vec![EditorTab::Inspector],
                );
                self.dock_state = state;
            }
            LayoutPreset::TwoByThree => {
                let mut state = DockState::new(vec![EditorTab::SceneView]);
                let surface = state.main_surface_mut();
                surface.split_right(
                    NodeIndex::root(),
                    0.50,
                    vec![EditorTab::GameView],
                );
                surface.split_left(
                    NodeIndex::root(),
                    0.22,
                    vec![EditorTab::Hierarchy, EditorTab::Project],
                );
                surface.split_right(
                    NodeIndex::root(),
                    0.74,
                    vec![EditorTab::Inspector, EditorTab::Console],
                );
                self.dock_state = state;
            }
            LayoutPreset::FourSplit => {
                let mut state = DockState::new(vec![EditorTab::SceneView]);
                let surface = state.main_surface_mut();
                surface.split_right(NodeIndex::root(), 0.5, vec![EditorTab::GameView]);
                surface.split_below(NodeIndex::root(), 0.5, vec![EditorTab::Hierarchy, EditorTab::Inspector]);
                self.dock_state = state;
            }
            LayoutPreset::Wide => {
                let mut state = DockState::new(vec![EditorTab::SceneView, EditorTab::GameView]);
                let surface = state.main_surface_mut();
                surface.split_below(
                    NodeIndex::root(),
                    0.65,
                    vec![EditorTab::Hierarchy, EditorTab::Inspector, EditorTab::Console, EditorTab::Project],
                );
                self.dock_state = state;
            }
        }
    }

    /// Aplica un paso de deshacer (`redo = false`) o rehacer
    /// sobre la escena compartida y ajusta la selección única:
    /// se conserva si la entidad sigue existiendo tras el paso.
    /// Devuelve si se aplicó algún paso.
    pub fn apply_history(&mut self, scene_state: &Arc<Mutex<SceneState>>, redo: bool) -> bool {
        let Ok(mut sc) = scene_state.lock() else {
            return false;
        };
        let snap = if redo {
            self.undo_history.redo(&sc.entities, sc.next_entity_id)
        } else {
            self.undo_history.undo(&sc.entities, sc.next_entity_id)
        };
        let Some(snap) = snap else {
            return false;
        };
        sc.entities = snap.entities;
        sc.next_entity_id = snap.next_entity_id;
                self.hierarchy.podar_seleccion(&sc);
        self.status_message = Some((
            if redo { "↪ Rehecho".into() } else { "↩ Deshecho".into() },
            std::time::Instant::now(),
        ));
        true
    }

    /// ¿La escena difiere del último guardado/carga? (Comparación por
    /// hash de contenido: deshacer hasta el estado guardado la limpia.)
    pub fn escena_sucia(&self, scene: &SceneState) -> bool {
        crate::undo::scene_hash(&scene.entities, scene.next_entity_id) != self.hash_guardado
    }

    /// Marca la escena como guardada con su contenido actual.
    pub fn marcar_guardada(&mut self, scene: &SceneState) {
        self.hash_guardado = crate::undo::scene_hash(&scene.entities, scene.next_entity_id);
        self.ultimo_guardado = Some(std::time::Instant::now());
    }
}

/// Decisión del usuario ante el diálogo de cambios sin guardar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionCierre {
    Guardar,
    NoGuardar,
    Cancelar,
}

/// Apertura de escena retenida por la guarda de cambios sin guardar,
/// con la vía de aplicación al resolver: `Directa` se abre con
/// `open_scene_file` (diálogo de archivos) y `Cola` se repone como
/// petición en la cola del `SceneManager` (panel Proyecto, menú
/// «Open Scene» y cualquier otra vía que encole una carga).
#[derive(Debug, Clone)]
pub enum AperturaPendiente {
    Directa(std::path::PathBuf),
    Cola(String),
}

impl EditorDockingLayout {
    /// Guarda la escena activa en el archivo que dicta el `SceneManager`.
    ///
    /// Antes había tres copias del literal `"assets/scenes/SampleScene.scene.json"`,
    /// así que guardar cualquier otra escena pisaba siempre la primera y lo que
    /// se escribía en disco no coincidía con el nombre que reportaba el puente.
    /// Después la ruta vivió en espejos de la app y de este layout que algunas
    /// vías de carga no actualizaban, y guardar acababa escribiendo por la
    /// clave sobre el archivo de otra escena (defecto S1). Ahora el gestor es
    /// el único dueño de la identidad de la escena activa (nombre, clave y
    /// archivo: `SceneManager::active_file`); sin archivo asociado, guardar
    /// abre «Save Scene As» en vez de inventarse un destino.
    /// Si hay un prefab en edición, lo reconstruye desde la escena y
    /// escribe su `.prefab.json`. `None` si no hay prefab en edición. El
    /// desenlace queda en `status_message`.
    pub fn guardar_prefab_en_edicion(
        &mut self,
        scene_state: &Arc<Mutex<SceneState>>,
    ) -> Option<Result<(), String>> {
        let (ruta, raiz_id, variante) = self.prefab_en_edicion.clone()?;
        // La raíz se borró en la vista de edición: el modo ya no tiene
        // asset que escribir. Se sale de él (el siguiente Guardar tratará
        // la escena como escena) en vez de fallar en silencio para siempre.
        if let Ok(scene) = scene_state.lock() {
            if scene.get_entity(raiz_id).is_none() {
                self.prefab_en_edicion = None;
                let mensaje = "La raíz del prefab ya no existe: se salió del modo de edición de prefab sin guardar".to_string();
                self.status_message = Some((mensaje.clone(), std::time::Instant::now()));
                return Some(Err(mensaje));
            }
        }
        let (mensaje, exito) = match scene_state.lock() {
            Ok(scene) => match glass_core::Prefab::from_entity(&scene, raiz_id) {
                Ok(editado) => {
                    // Qué se escribe: el prefab plano de siempre, o — si el
                    // asset en edición es una variante — su forma de
                    // variante: snapshot materializado + variant_of + el
                    // diff contra la base resuelta (Fase E).
                    let a_escribir: Result<(glass_core::Prefab, String), String> = match &variante {
                        None => {
                            let k = 1 + editado.descendant_entities.len();
                            Ok((editado, format!("Prefab guardado en {} ({k} entidades)", ruta.display())))
                        }
                        Some(v) => {
                            match glass_core::Prefab::cargar_desde_proyecto(&v.raiz_proyecto, &v.fuente_base) {
                                Some(base) => match glass_core::Prefab::calcular_diff_entre(&base, &editado) {
                                    Some(diff) => {
                                        let resumen = format!(
                                            "{} propiedades, {} añadidas, {} quitadas",
                                            diff.propiedades.len(),
                                            diff.anadidas.len(),
                                            diff.quitadas.len()
                                        );
                                        let variante = glass_core::Prefab {
                                            format_version: 1,
                                            name: editado.name.clone(),
                                            root_entity: editado.root_entity.clone(),
                                            descendant_entities: editado.descendant_entities.clone(),
                                            variant_of: Some(v.fuente_base.clone()),
                                            variant_overrides: Some(diff),
                                        };
                                        Ok((variante, format!(
                                            "Variante guardada en {} (diff contra {}: {resumen})",
                                            ruta.display(),
                                            v.fuente_base
                                        )))
                                    }
                                    None => Err(
                                        "La raíz cambió en la edición: no se puede calcular el diff de la variante"
                                            .to_string(),
                                    ),
                                },
                                None => Err(format!(
                                    "No se encontró la base de la variante: {}",
                                    v.fuente_base
                                )),
                            }
                        }
                    };
                    match a_escribir {
                        Ok((prefab, mensaje_ok)) => match prefab.save_to_file(&ruta) {
                            Ok(()) => {
                                self.marcar_guardada(&scene);
                                (mensaje_ok, true)
                            }
                            Err(e) => (
                                format!("No se pudo guardar el prefab {}: {e}", ruta.display()),
                                false,
                            ),
                        },
                        Err(e) => (e, false),
                    }
                }
                Err(e) => (format!("No se pudo reconstruir el prefab: {e}"), false),
            },
            Err(_) => ("SceneState bloqueado; no se guardó nada".to_string(), false),
        };
        self.status_message = Some((mensaje.clone(), std::time::Instant::now()));
        Some(if exito { Ok(()) } else { Err(mensaje) })
    }

    fn save_scene_to(
        &mut self,
        scene_state: &Arc<Mutex<SceneState>>,
        scene_manager: &Arc<Mutex<SceneManager>>,
        save_as: Option<&str>,
    ) {
        // Fase C: con un prefab en edición, Guardar escribe el
        // `.prefab.json` (también «Save Scene As»: v1, el nombre elegido
        // se ignora mientras se edita un prefab).
        if self.guardar_prefab_en_edicion(scene_state).is_some() {
            return;
        }

        let ahora = || std::time::Instant::now();

        // Se bloquea primero el gestor y después la escena: es el mismo orden
        // que usa `apply_pending_scene_load` en el bucle principal, así que no
        // puede formarse un abrazo mortal entre ambos candados.
        let Ok(mut manager) = scene_manager.lock() else {
            self.status_message = Some(("SceneManager bloqueado por un hilo en pánico".into(), ahora()));
            return;
        };

        // Guardado simple de una escena cargada desde archivo: se escribe
        // en su ruta absoluta, igual que el autoguardado de la app. El
        // archivo lo dicta el gestor, único dueño de la identidad de la
        // escena activa (defecto S1).
        let ruta_directa = match save_as {
            None => manager.active_file().map(|p| p.to_path_buf()),
            Some(_) => None,
        };
        if save_as.is_none() && ruta_directa.is_none() && manager.active_scene_key().is_empty() {
            // Escena sin archivo (nueva o armada en código): guardar abre
            // «Save Scene As», como en Unity; nunca se inventa un destino
            // (antes caía a la clave derivada del nombre y pisaba
            // SampleScene.scene.json en silencio).
            self.save_as_name = manager.active_scene_name().to_string();
            self.show_save_as_dialog = true;
            drop(manager);
            self.status_message = Some((
                "La escena no tiene archivo: elige nombre en «Save Scene As»".into(),
                ahora(),
            ));
            return;
        }
        if let Some(ruta) = ruta_directa {
            let Ok(mut scene) = scene_state.lock() else {
                self.status_message = Some(("SceneState bloqueado; no se guardó nada".into(), ahora()));
                return;
            };
            // Fase D: el diff de overrides se recalcula contra el asset
            // actual antes de escribir, para que la escena guardada lo
            // lleve y el refresco de la próxima carga lo reaplique.
            let raiz_proyecto = self
                .project
                .assets_root
                .parent()
                .unwrap_or(&self.project.assets_root)
                .to_path_buf();
            scene.recalcular_overrides_prefab(&|fuente| {
                glass_core::Prefab::cargar_desde_proyecto(&raiz_proyecto, fuente)
            });
            let mensaje = match scene.save_to_json(&ruta.to_string_lossy()) {
                Ok(()) => {
                    self.marcar_guardada(&scene);
                    format!("Escena guardada en {}", ruta.display())
                }
                Err(e) => format!("No se pudo guardar {}: {e}", ruta.display()),
            };
            drop(scene);
            drop(manager);
            self.status_message = Some((mensaje, ahora()));
            return;
        }

        let key = match save_as {
            Some(name) => glass_core::scenes::scene_key_for_name(name),
            None => manager.save_key(),
        };
        let path = match manager.vfs().resolve(&key) {
            Ok(path) => path,
            Err(e) => {
                self.status_message = Some((format!("Ruta de escena inválida: {e}"), ahora()));
                return;
            }
        };
        let Ok(mut scene) = scene_state.lock() else {
            self.status_message = Some(("SceneState bloqueado; no se guardó nada".into(), ahora()));
            return;
        };

            // Fase D: el diff de overrides se recalcula contra el asset
            // actual antes de escribir, para que la escena guardada lo
            // lleve y el refresco de la próxima carga lo reaplique.
            let raiz_proyecto = self
                .project
                .assets_root
                .parent()
                .unwrap_or(&self.project.assets_root)
                .to_path_buf();
            scene.recalcular_overrides_prefab(&|fuente| {
                glass_core::Prefab::cargar_desde_proyecto(&raiz_proyecto, fuente)
            });
        let mensaje = match scene.save_to_json(&path.to_string_lossy()) {
            Ok(()) => {
                self.marcar_guardada(&scene);
                if save_as.is_some() {
                    // La escena pasa a "ser" ese archivo: el siguiente Ctrl+S
                    // lo reescribe en lugar de volver a preguntar.
                    let nombre = glass_core::scenes::short_scene_name(&key);
                    manager.set_active_file(&nombre, &key, path.clone());
                }
                format!("Escena guardada en {key}")
            }
            Err(e) => format!("No se pudo guardar {key}: {e}"),
        };
        drop(scene);
        drop(manager);
        self.status_message = Some((mensaje, ahora()));
    }

    /// Menú de escenas del proyecto, con la activa marcada.
    ///
    /// Sólo **encola** la carga: el motor la aplica al final del frame en
    /// `GlassEngineApp::apply_pending_scene_load`, igual que un
    /// `UnityEngine.SceneManagement.SceneManager.LoadScene` desde C#.
    fn scene_switcher_menu(
        &mut self,
        ui: &mut egui::Ui,
        scene_manager: &Arc<Mutex<SceneManager>>,
    ) {
        let (disponibles, activa) = match scene_manager.lock() {
            Ok(m) => (m.available_scenes(), m.active_scene_name().to_string()),
            Err(_) => (Vec::new(), "?".to_string()),
        };

        if disponibles.is_empty() {
            ui.label("No hay escenas en assets/scenes/");
            return;
        }

        for nombre in disponibles {
            let etiqueta = if nombre == activa {
                format!("✔ {nombre}")
            } else {
                nombre.clone()
            };
            if ui.button(etiqueta).clicked() {
                let mensaje = match scene_manager.lock() {
                    Ok(mut m) => match m.request_load(&nombre) {
                        Ok(key) => format!("Carga encolada: {key} (se aplica al final del frame)"),
                        Err(e) => format!("No se pudo cargar '{nombre}': {e}"),
                    },
                    Err(_) => "SceneManager bloqueado por un hilo en pánico".to_string(),
                };
                self.status_message = Some((mensaje, std::time::Instant::now()));
                ui.close();
            }
        }
    }

    /// Encola archivos soltados desde el SO en un frame en el que el
    /// layout no se renderizó (pantalla de carga): se importarán al
    /// directorio visible del panel Proyecto en el próximo `render`.
    pub fn encolar_soltados(&mut self, rutas: &[std::path::PathBuf]) {
        // Durante la pantalla de carga `current_dir` puede no ser aún el
        // definitivo, así que aquí solo se registra el conteo; el destino
        // se registra en el consumo (render).
        log::info!(
            "Arrastre del SO: encolados {} archivo(s) durante la carga",
            rutas.len()
        );
        self.soltados_encolados.extend_from_slice(rutas);
    }

    /// Muestra (o reemplaza) el aviso de .NET. Sólo se resetea el estado «oculto» si
    /// cambia el título: así, tras cerrarlo, no reaparece mientras el estado no cambie.
    /// Si el usuario lo suprimió para siempre (✕ con persistencia), no se muestra nunca
    /// más, sin importar el título, hasta que se reactive desde Preferencias.
    pub fn mostrar_aviso_dotnet(&mut self, aviso: AvisoBanner) {
        if self.aviso_dotnet_suprimido {
            return;
        }
        let mismo_titulo = self
            .aviso_dotnet
            .as_ref()
            .map(|a| a.titulo == aviso.titulo)
            .unwrap_or(false);
        if !mismo_titulo {
            self.aviso_dotnet_oculto = false;
        }
        self.aviso_dotnet = Some(aviso);
    }

    /// Muestra (o reemplaza) el aviso de escena pedida que no cargó.
    /// Sólo se resetea el estado «oculto» si cambia el aviso (título o
    /// cuerpo: el cuerpo lleva la ruta, así que otra escena que falle
    /// vuelve a mostrar la banda aunque el usuario cerrara la anterior).
    pub fn mostrar_aviso_escena(&mut self, aviso: AvisoBanner) {
        let mismo_aviso = self
            .aviso_escena
            .as_ref()
            .map(|a| a.titulo == aviso.titulo && a.cuerpo == aviso.cuerpo)
            .unwrap_or(false);
        if !mismo_aviso {
            self.aviso_escena_oculto = false;
        }
        self.aviso_escena = Some(aviso);
    }

    /// Añade una línea al panel de consola del editor con tope de 300 entradas.
    /// `es_error_de_script` marca el origen Debug.LogError/excepción de
    /// script, el único que pausa con Error Pause (como Unity).
    pub fn empujar_consola(
        &mut self,
        texto: String,
        nivel: &'static str,
        es_error_de_script: bool,
    ) {
        const TOPE: usize = 300;
        let logs = &mut self.console.logs;
        logs.push((texto, nivel));
        if logs.len() > TOPE {
            let sobra = logs.len() - TOPE;
            logs.drain(0..sobra);
        }
        // Error Pause (U7-B): solo un ERROR de script mientras se
        // juega pausa la simulación, como en Unity. Los ERROR del
        // motor/renderer que trae la consola honesta no pausan.
        if crate::panels::console::debe_pausar_por_error(
            nivel,
            self.console.error_pause,
            self.viewport.play_state == PlayState::Playing,
            es_error_de_script,
        ) {
            self.viewport.play_state = PlayState::Paused;
        }
    }
    /// Ids de la selección actual (multilista o primaria).
    fn ids_seleccion(&self) -> Vec<u64> {
        if self.hierarchy.selected_entities.is_empty() {
            self.hierarchy.selected_entity.into_iter().collect()
        } else {
            self.hierarchy.selected_entities.clone()
        }
    }

    /// La selección pasa a ser los clones recién creados (como Unity
    /// tras duplicar/pegar). Devuelve la primaria nueva.
    fn aplicar_seleccion_clones(&mut self, nuevas: Vec<u64>) -> Option<u64> {
        if nuevas.is_empty() {
            return self.hierarchy.selected_entity;
        }
        self.hierarchy.selected_entities = nuevas;
        self.hierarchy.selected_entity = self.hierarchy.selected_entities.last().copied();
        self.hierarchy.selection_anchor = self.hierarchy.selected_entity;
        self.hierarchy.selected_entity
    }

    /// Ctrl+D / Edit > Duplicate: duplica la selección con subárbol
    /// completo (módulo `portapapeles`). El undo por instantáneas
    /// recoge el cambio como un paso.
    pub fn duplicar_seleccion(
        &mut self,
        scene_state: &Arc<Mutex<SceneState>>,
    ) -> Option<u64> {
        let ids = self.ids_seleccion();
        let nuevas = scene_state
            .lock()
            .map(|mut sc| crate::portapapeles::duplicar(&mut sc, &ids))
            .unwrap_or_default();
        self.aplicar_seleccion_clones(nuevas)
    }

    /// Ctrl+C / Edit > Copy: copia la selección al portapapeles
    /// interno de entidades serializadas. No toca la escena.
    pub fn copiar_seleccion(&mut self, scene_state: &Arc<Mutex<SceneState>>) {
        let ids = self.ids_seleccion();
        if let Ok(sc) = scene_state.lock() {
            if let Some(copia) = crate::portapapeles::copiar(&sc, &ids) {
                self.portapapeles = Some(copia);
            }
        }
    }

    /// Ctrl+V / Edit > Paste: pega como hermano del original, en el
    /// mismo sitio (sin offset), y selecciona los clones.
    pub fn pegar_portapapeles(
        &mut self,
        scene_state: &Arc<Mutex<SceneState>>,
    ) -> Option<u64> {
        let portapapeles = self.portapapeles.as_ref()?;
        let nuevas = scene_state
            .lock()
            .map(|mut sc| crate::portapapeles::pegar(&mut sc, portapapeles))
            .unwrap_or_default();
        self.aplicar_seleccion_clones(nuevas)
    }

    /// Pinta una banda de aviso (fondo rojo, título y cuerpo, «✕» a
    /// la derecha) sobre una franja de altura exacta reservada con
    /// `allocate_exact_size`: un `Frame::show` a este nivel se
    /// expandía a todo el alto disponible y tapaba el editor entero
    /// (cazado en el test físico del Bug D). Devuelve `true` si el
    /// usuario pulsó «✕».
    fn pintar_banda_aviso(ui: &mut egui::Ui, aviso: &AvisoBanner, hover_cerrar: &str) -> bool {
        let ancho = ui.available_width();
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ancho, 38.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(120, 40, 36));

        // Botón «✕» a la derecha, centrado en la franja.
        let rect_boton = egui::Rect::from_min_size(
            egui::pos2(rect.max.x - 30.0, rect.min.y + 7.0),
            egui::vec2(24.0, 24.0),
        );
        let mut ui_boton = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect_boton)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        let cerrada = ui_boton
            .button("✕")
            .on_hover_text(hover_cerrar)
            .clicked();

        // Título y cuerpo a la izquierda del botón.
        let rect_texto = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + 10.0, rect.min.y + 5.0),
            egui::pos2(rect.max.x - 36.0, rect.max.y - 3.0),
        );
        let mut ui_texto = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect_texto)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        ui_texto.label(egui::RichText::new(&aviso.titulo).strong());
        ui_texto.label(egui::RichText::new(&aviso.cuerpo).small());
        cerrada
    }

    /// Pinta la banda roja con el aviso de .NET si hay uno y no está oculto.
    fn pintar_aviso_dotnet(&mut self, ui: &mut egui::Ui) {
        let Some(aviso) = self.aviso_dotnet.clone() else { return };
        if self.aviso_dotnet_oculto {
            return;
        }
        if Self::pintar_banda_aviso(ui, &aviso, "No volver a mostrar") {
            self.aviso_dotnet_oculto = true;
            self.aviso_dotnet_suprimido = true;
            // Cargar-modificar-guardar FRESCO: el almacén también guarda
            // proyectos e instalaciones.
            let mut store = crate::updates::LauncherStore::load();
            store.ocultar_aviso_dotnet = true;
            if let Err(e) = store.save() {
                self.status_message = Some((
                    format!("No se pudieron guardar las preferencias: {e:?}"),
                    std::time::Instant::now(),
                ));
            }
        }
    }

    /// Pinta la banda con el aviso de escena no cargada si hay uno y
    /// no está oculto. Su «✕» solo oculta el aviso vigente: no hay
    /// supresión persistida, porque otro fallo de carga debe verse.
    fn pintar_aviso_escena(&mut self, ui: &mut egui::Ui) {
        let Some(aviso) = self.aviso_escena.clone() else { return };
        if self.aviso_escena_oculto {
            return;
        }
        if Self::pintar_banda_aviso(ui, &aviso, "Cerrar") {
            self.aviso_escena_oculto = true;
        }
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        scene_texture_id: Option<egui::TextureId>,
        game_texture_id: Option<egui::TextureId>,
        graph_preview_texture_id: Option<egui::TextureId>,
        scene_state: &Arc<Mutex<SceneState>>,
        scene_manager: &Arc<Mutex<SceneManager>>,
    ) {
        // Consola solo con lo importante, como Unity (orden
        // 2026-12-16): errores y advertencias van a la Consola; las
        // acciones normales del editor (guardar, instanciar,
        // deshacer…) se anuncian en la banda de estado transitoria
        // inferior y NO ensucian la consola. Los mensajes reales de
        // scripts/Debug.Log entran por `empujar_consola` desde la app.
        if let Some((msg, instante)) = self.status_message.take() {
            let nivel = clasificar_status(&msg);
            if nivel != "INFO" {
                self.empujar_consola(msg.clone(), nivel, false);
            }
            self.status_visible = Some((msg, instante));
        }
        // El editor trabaja en tema oscuro (el Launcher, en claro): cada
        // modo fija sus visuales al empezar a dibujarse.
        ui.ctx().set_visuals(crate::unity_visuals());
        // Espaciado compacto estilo Unity (la Style se hereda de
        // los Visuals; solo se toca el espaciado entre widgets).
        {
            let s = ui.style_mut();
            s.spacing.item_spacing = egui::vec2(6.0, 3.0);
            s.spacing.button_padding = egui::vec2(8.0, 3.0);
            s.spacing.indent = 14.0;
            // Corrección 2026-12-11: fuera la barra blanca gruesa junto
            // al Inspector. Era el scrollbar flotante por defecto de
            // egui (foreground_color: mango claro de 10 px al pasar el
            // ratón). Queda el fino del tema: 6 px reservados, colores
            // del tema oscuro, sin mango blanco.
            s.spacing.scroll = egui::style::ScrollStyle::thin();
        }

        // Bug D: banda de aviso de dependencias .NET (sólo ocupa su altura).
        self.pintar_aviso_dotnet(ui);
        // Banda de aviso de escena pedida que no cargó (bajo la de .NET).
        self.pintar_aviso_escena(ui);

        // Paso de las conversiones al panel Proyecto: main.rs rellena
        // `conversiones_en_curso` cada frame. Con `take`, si un frame no
        // hay foto, el panel recibe vacío en vez de una foto rancia.
        self.project.conversiones_en_curso =
            std::mem::take(&mut self.conversiones_en_curso);

        // Canal de vuelta: si el panel marcó una importación completada y
        // el layout aún no la ha recogido, se copia al layout y se limpia
        // el panel (main.rs la consume tras el render).
        if self.importacion_completada_en.is_none()
            && self.project.importacion_completada_en.is_some()
        {
            self.importacion_completada_en = self.project.importacion_completada_en.take();
        }

        // Drops encolados durante la pantalla de carga: se importan
        // ahora que el editor está visible (Bug F).
        if !self.soltados_encolados.is_empty() {
            let encolados = std::mem::take(&mut self.soltados_encolados);
            // Sonda de campo: el destino que vale es el `current_dir` en
            // el momento del consumo (es cuando la importación captura su
            // destino), no el que hubiera durante la pantalla de carga.
            log::info!(
                "Arrastre del SO: soltados {} archivo(s) con destino {}",
                encolados.len(),
                crate::panels::project::ruta_legible(
                    &self.project.assets_root,
                    &self.project.current_dir
                )
            );
            self.project.importar_soltados(&encolados);
        }

        // --- Importación por arrastre desde el SO ---
        // Al soltar archivos sobre la ventana del editor se copian
        // a la carpeta visible del panel Project (con nombre libre
        // si colisionan); el panel refresca y lo anota en su estado.
        let soltados: Vec<std::path::PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !soltados.is_empty() {
            // Sonda de campo (Bug F): destino capturado por la importación.
            log::info!(
                "Arrastre del SO: soltados {} archivo(s) con destino {}",
                soltados.len(),
                crate::panels::project::ruta_legible(
                    &self.project.assets_root,
                    &self.project.current_dir
                )
            );
            self.project.importar_soltados(&soltados);
        }
        // Aviso mientras se sobrevuela arrastrando archivos.
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ui.ctx().content_rect();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("aviso_soltar_importar"),
            ));
            painter.rect_filled(
                rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(10, 60, 110, 90),
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!(
                    "Suelta para importar en {}",
                    crate::panels::project::ruta_legible(
                        &self.project.assets_root,
                        &self.project.current_dir
                    )
                ),
                egui::FontId::proportional(22.0),
                egui::Color32::WHITE,
            );
        }

        let mut selected_id = self.hierarchy.selected_entity;
        let seleccion_inicial = selected_id;

        // --- 0. ATAJOS DE TECLADO GLOBALES ESTILO UNITY ---
        // Con la Herramienta 3D abierta, un esquema de malla elegido y el
        // ratón encima del panel, mandan los atajos de ese esquema (los lee
        // el propio panel); en el resto del editor, los de Unity.
        // El panel lee el hover del viewport del frame anterior (mismo
        // patrón que su propio panel_hovered): con sesión activa, los
        // atajos de malla también mandan sobre la vista de escena (R2).
        self.mesh_tool.viewport_hovered = self.viewport.scene_hovered;
        let malla_manda = self.mesh_tool.session.is_some()
            && self.mesh_tool.prefs.scheme.is_some()
            && (self.mesh_tool.panel_hovered || self.viewport.scene_hovered);
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
            self.request_build_and_run = true;
        }
        if ui.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::B)) {
            self.request_build_settings = true;
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::P)) {
            self.viewport.play_state = match self.viewport.play_state {
                PlayState::Edit | PlayState::Paused => PlayState::Playing,
                PlayState::Playing => {
                    PlayState::Edit
                }
            };
        }
        if !malla_manda && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            self.save_scene_to(scene_state, scene_manager, None);
        }
        // Deshacer / rehacer de la escena. Con un campo de texto
        // editando (TextEdit o DragValue en modo texto, que usan
        // TextEditState internamente), las teclas son del campo (que tiene
        // su propio deshacer); con cualquier otro widget enfocado
        // (checkbox, botón, slider), mandan los atajos de la escena.
        let texto_editando = ui.ctx().text_edit_focused();
        // R5-D2: el grafo se queda Ctrl+Z/Y solo cuando su pestaña es la
        // activa de la hoja con foco. Se lee del estado del dock
        // (`find_active_focused`), nunca del render del panel: el panel
        // no se dibuja cuando su pestaña está oculta. Si la malla manda
        // o hay texto editando, el atajo no es de nadie aquí.
        let grafo_manda = !texto_editando
            && !malla_manda
            && matches!(
                self.dock_state.find_active_focused(),
                Some((_, EditorTab::ShaderGraph))
            );
        if grafo_manda {
            self.shader_graph.atajo_deshacer_rehacer(ui.ctx());
        }
        if atajos_escena_activos(texto_editando, malla_manda) && !grafo_manda {
            let (deshacer, rehacer) = ui.input(|i| {
                (
                    i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                    i.modifiers.command
                        && (i.key_pressed(egui::Key::Y)
                            || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                )
            });
            if deshacer && self.apply_history(scene_state, false) {
                selected_id = self.hierarchy.selected_entity;
            }
            if rehacer && self.apply_history(scene_state, true) {
                selected_id = self.hierarchy.selected_entity;
            }
            let maximizar = ui.input(|i| {
                i.modifiers.shift
                    && !i.modifiers.command
                    && !i.modifiers.alt
                    && i.key_pressed(egui::Key::Space)
            });
            if maximizar {
                // Shift+Espacio maximiza el panel bajo el cursor (estilo Unity); repetirlo
                // restaura el layout guardado. Sin panel bajo el cursor no hace nada.
                if let Some(guardado) = self.maximizado_guardado.take() {
                    self.dock_state = guardado;
                } else if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                    if let Some((_, pestanas, activa)) = hoja_bajo_cursor(&self.dock_state, pos) {
                        let nuevo = estado_maximizado(pestanas, activa);
                        self.maximizado_guardado =
                            Some(std::mem::replace(&mut self.dock_state, nuevo));
                    }
                }
            }
            // Enrutado de Supr entre las dos selecciones (entidad y
            // asset): los toques se detectan por cambio de valor,
            // aquí, tras deshacer/rehacer (que pueden reasignar
            // `selected_id`). Dentro de este portón, un cambio hecho
            // con texto enfocado o con la malla al mando se detecta
            // al reabrirse el portón, no al ocurrir.
            if selected_id != self.supr_sel_entidad_prev {
                self.supr_sel_entidad_prev = selected_id;
                self.supr_ultimo_toque = ToqueSupr::Entidad;
            }
            if self.project.seleccion != self.supr_sel_asset_prev {
                self.supr_sel_asset_prev = self.project.seleccion.clone();
                self.supr_ultimo_toque = ToqueSupr::Asset;
            }
            // Toque por clic: un clic primario dentro de un panel lo
            // convierte en el contexto de Supr AUNQUE la selección no
            // cambie de valor (reclicar lo ya seleccionado tras haber
            // tocado el otro panel). Los rects son los del frame
            // anterior, como el resto de lecturas de hover del marco.
            // Se aplica tras los cambios de valor para que el gesto
            // físico mande en el mismo frame.
            if ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary)) {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    if self.project.rect_ultimo.contains(pos) {
                        self.supr_ultimo_toque = ToqueSupr::Asset;
                    } else if self.hierarchy.rect_ultimo.contains(pos)
                        || self.viewport.rect_escena.contains(pos)
                    {
                        self.supr_ultimo_toque = ToqueSupr::Entidad;
                    }
                }
            }
            // Supr: en Unity actúa sobre la ventana con foco
            // (Proyecto → el asset; Jerarquía/Escena → el objeto).
            // Aquí manda la selección tocada más recientemente.
            if self.viewport.play_state == PlayState::Edit
                && ui.input(|i| i.key_pressed(egui::Key::Delete))
            {
                match destino_supr(
                    self.supr_ultimo_toque,
                    self.project.seleccion.is_some(),
                    selected_id.is_some(),
                ) {
                    SuprDestino::Asset => {
                        // El asset va a la papelera; la entidad queda intacta.
                        self.project.eliminar_seleccion();
                    }
                    SuprDestino::Entidad => {
                        if selected_id.is_some() {
                            let ids = if self.hierarchy.selected_entities.is_empty() {
                                vec![selected_id.unwrap()]
                            } else {
                                self.hierarchy.selected_entities.clone()
                            };
                            let (borrado, primera) = scene_state
                                .lock()
                                .map(|mut sc| {
                                    let mut alguno = false;
                                    for borrar in &ids {
                                        if sc.delete_entity(*borrar) {
                                            alguno = true;
                                        }
                                    }
                                    (alguno, sc.entities.first().map(|e| e.id))
                                })
                                .unwrap_or((false, None));
                            if borrado {
                                // La primaria pasa a ser la primera entidad restante.
                                self.hierarchy.selected_entities = primera.into_iter().collect();
                                self.hierarchy.selected_entity = primera;
                                self.hierarchy.selection_anchor = primera;
                                selected_id = primera;
                                self.status_message = Some((
                                    "🗑 Objetos eliminados".into(),
                                    std::time::Instant::now(),
                                ));
                            }
                        }
                    }
                    SuprDestino::Nada => {}
                }
            }
            // Duplicar / copiar / pegar GameObjects como Unity
            // (Ctrl+D, Ctrl+C, Ctrl+V): subárbol completo, selección
            // en los clones, undo por instantáneas. No actúan con
            // texto editando (este bloque ya lo exige), ni en Play,
            // ni cuando el contexto es el panel Proyecto (ahí Ctrl+C
            // es del asset, como el enrutado de Supr).
            if self.viewport.play_state == PlayState::Edit
                && self.supr_ultimo_toque != ToqueSupr::Asset
            {
                let (duplicar, copiar, pegar) = ui.input(|i| {
                    let cmd = i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt;
                    (
                        cmd && i.key_pressed(egui::Key::D),
                        cmd && i.key_pressed(egui::Key::C),
                        cmd && i.key_pressed(egui::Key::V),
                    )
                });
                if duplicar {
                    selected_id = self.duplicar_seleccion(scene_state);
                }
                if copiar {
                    self.copiar_seleccion(scene_state);
                }
                if pegar {
                    selected_id = self.pegar_portapapeles(scene_state);
                }
            }
        }

        // --- ESPACIO DE TRABAJO ---
        // El portón del espacio es «hay alguna herramienta disponible
        // según el registro». Los portones de cada herramienta se leen en
        // vivo (de disco, como hace el menú Window): si se apagan todas
        // estando en «Herramientas», se vuelve solo al «Editor» en este
        // mismo frame.
        let disponibles = crate::herramientas::herramientas_disponibles();
        let porton_herramientas = !disponibles.is_empty();
        let espacio = self.espacio_efectivo(porton_herramientas);
        if espacio != self.espacio {
            self.espacio = espacio;
        }
        // Si la herramienta activa dejó de estar disponible, pasa a la
        // primera disponible.
        if let Some(h) = crate::herramientas::resolver_activa(&disponibles, &self.herramienta_activa) {
            if h.id != self.herramienta_activa {
                self.herramienta_activa = h.id.to_string();
            }
        }

        // El panel de MeshForge resuelve los modelos y hornea contra los
        // Assets del proyecto abierto: los mismos que muestra el panel
        // Proyecto.
        self.mesh_tool.assets_root = self.project.assets_root.clone();
        // El viewport resuelve los sprites del overlay de UI contra la
        // misma raíz (MAGENTA: sin ella el sprite no se pinta en Edit).
        self.viewport.assets_root = self.project.assets_root.clone();

        // --- 1. BARRA DE MENÚS PRINCIPAL ESTILO UNITY / UNREAL ---
        // Fondo de la parte de arriba (pulido visual 2026-12-13): la
        // franja de menús + barra de Play se pinta con el gris neutro
        // del tema oscuro (panel_fill), armonizada con el resto de
        // paneles. Antes quedaba el color de fondo azulado de la
        // ventana, que desentonaba con el editor.
        {
            let rect_disp = ui.available_rect_before_wrap();
            let alto = if espacio == EspacioTrabajo::Editor { 64.0 } else { 30.0 };
            let rect_fondo = egui::Rect::from_min_size(
                rect_disp.min,
                egui::vec2(rect_disp.width(), alto),
            );
            ui.painter().rect_filled(
                rect_fondo,
                0.0,
                egui::Color32::from_rgb(56, 56, 56),
            );
            ui.painter().line_segment(
                [rect_fondo.left_bottom(), rect_fondo.right_bottom()],
                egui::Stroke::new(1.0, egui::Color32::from_rgb(31, 31, 31)),
            );
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.menu_button("File", |ui| {
                if ui.button("📁 New Scene\tCtrl+N").clicked() {
                    if let Ok(mut m) = scene_manager.lock() {
                        m.set_active_name("Untitled");
                    }
                    if let Ok(mut sc) = scene_state.lock() {
                        sc.entities.clear();
                        sc.next_entity_id = 1;
                        sc.create_entity("Main Camera".into(), vec!["Transform".into(), "Camera".into()]);
                        sc.create_entity("Directional Light".into(), vec!["Transform".into(), "Light".into()]);
                        let amb_id = sc.create_entity("Ambiente".into(), vec!["Transform".into(), "Ambiente".into()]);
                        if let Some(e) = sc.entities.iter_mut().find(|e| e.id == amb_id) {
                            e.ambient = Some(glass_core::scene::AmbientComponent::default());
                        }
                        let post_id = sc.create_entity("Post".into(), vec!["Transform".into(), "Post".into()]);
                        if let Some(e) = sc.entities.iter_mut().find(|e| e.id == post_id) {
                            e.post = Some(glass_core::scene::PostComponent::default());
                        }
                        self.undo_history.reset(&sc.entities, sc.next_entity_id);
                    }
                    self.status_message = Some(("Nueva escena inicializada".into(), std::time::Instant::now()));
                    ui.close();
                }
                if ui.button("💾 Save Scene\tCtrl+S").clicked() {
                    self.save_scene_to(scene_state, scene_manager, None);
                    ui.close();
                }
                if ui.button("💾 Save Scene As...").clicked() {
                    self.save_as_name = match scene_manager.lock() {
                        Ok(m) => m.active_scene_name().to_string(),
                        Err(_) => "SampleScene".to_string(),
                    };
                    self.show_save_as_dialog = true;
                    ui.close();
                }
                ui.menu_button("📂 Open Scene", |ui| {
                    self.scene_switcher_menu(ui, scene_manager);
                });
                ui.separator();
                if ui.button("📂 Abrir carpeta contenedora de la escena").clicked() {
                    self.request_abrir_contenedora_escena = true;
                    ui.close();
                }
                if ui.button("📋 Copiar ruta de la escena").clicked() {
                    self.request_copiar_ruta_escena = true;
                    ui.close();
                }
                if ui.button("⚙ Build Settings...\tCtrl+Shift+B").clicked() {
                    self.request_build_settings = true;
                    ui.close();
                }
                if ui.button("🚀 Build And Run\tCtrl+B").clicked() {
                    self.request_build_and_run = true;
                    ui.close();
                }
                if ui.button("💾 Save Project").clicked() {
                    let _ = self.project_settings.save_to_file("project.json");
                    self.status_message = Some(("Configuración del proyecto guardada en project.json".into(), std::time::Instant::now()));
                    ui.close();
                }
                ui.separator();
                if self.hub_disponible && ui.button("🏠 Project Hub / Launcher").clicked() {
                    self.request_launcher = true;
                    ui.close();
                }
            });

            ui.menu_button("Edit", |ui| {
                if ui.button("⚙ Preferencias...").clicked() {
                    self.show_preferences_dialog = true;
                    ui.close();
                }
                ui.separator();
                if ui.add_enabled(self.undo_history.can_undo(), egui::Button::new("↩ Undo\tCtrl+Z")).clicked() {
                    if self.apply_history(scene_state, false) {
                        selected_id = self.hierarchy.selected_entity;
                    }
                    ui.close();
                }
                if ui.add_enabled(self.undo_history.can_redo(), egui::Button::new("↪ Redo\tCtrl+Y")).clicked() {
                    if self.apply_history(scene_state, true) {
                        selected_id = self.hierarchy.selected_entity;
                    }
                    ui.close();
                }
                ui.separator();
                let play_label = if self.viewport.play_state == PlayState::Playing { "⏹ Stop\tCtrl+P" } else { "▶ Play\tCtrl+P" };
                if ui.button(play_label).clicked() {
                    self.viewport.play_state = match self.viewport.play_state {
                        PlayState::Edit | PlayState::Paused => PlayState::Playing,
                        PlayState::Playing => {
                            PlayState::Edit
                        }
                    };
                    ui.close();
                }
                ui.separator();
                let en_edicion = self.viewport.play_state == PlayState::Edit;
                let hay_seleccion = self.hierarchy.selected_entity.is_some();
                if ui
                    .add_enabled(en_edicion && hay_seleccion, egui::Button::new("📋 Copy\tCtrl+C"))
                    .clicked()
                {
                    self.copiar_seleccion(scene_state);
                    ui.close();
                }
                if ui
                    .add_enabled(
                        en_edicion && self.portapapeles.is_some(),
                        egui::Button::new("📋 Paste\tCtrl+V"),
                    )
                    .clicked()
                {
                    selected_id = self.pegar_portapapeles(scene_state);
                    ui.close();
                }
                if ui
                    .add_enabled(en_edicion && hay_seleccion, egui::Button::new("📋 Duplicate\tCtrl+D"))
                    .clicked()
                {
                    selected_id = self.duplicar_seleccion(scene_state);
                    ui.close();
                }
                if ui.button("🗑 Delete\tDel").clicked() {
                    let ids = if self.hierarchy.selected_entities.is_empty() {
                        self.hierarchy.selected_entity.into_iter().collect()
                    } else {
                        self.hierarchy.selected_entities.clone()
                    };
                    if let Ok(mut sc) = scene_state.lock() {
                        for borrar in ids {
                            sc.delete_entity(borrar);
                        }
                        let primera = sc.entities.first().map(|e| e.id);
                        self.hierarchy.selected_entities = primera.into_iter().collect();
                        self.hierarchy.selected_entity = primera;
                        self.hierarchy.selection_anchor = primera;
                    }
                    ui.close();
                }
                ui.separator();
                if ui.button("⚙ Project Settings...").clicked() {
                    self.show_project_settings_dialog = true;
                    ui.close();
                }
            });

            ui.menu_button("Assets", |ui| {
                if let Some(id) = self.hierarchy.selected_entity {
                    if ui.button("📦 Save Selection as Prefab").clicked() {
                        if let Ok(sc) = scene_state.lock() {
                            if let Ok(prefab) = glass_core::Prefab::from_entity(&sc, id) {
                                let clean_name = prefab.name.replace(" ", "_");
                                let path = format!("assets/prefabs/{}.prefab.json", clean_name);
                                let _ = prefab.save_to_file(&path);
                                self.status_message = Some((format!("Prefab guardado exitosamente en {}", path), std::time::Instant::now()));
                            }
                        }
                        ui.close();
                    }
                } else {
                    ui.label("📦 Save as Prefab (Seleccione objeto)");
                }
                ui.menu_button("🧩 Instantiate Prefab", |ui| {
                    let mut found_prefabs = Vec::new();
                    if let Ok(entries) = std::fs::read_dir("assets/prefabs") {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                                found_prefabs.push(path);
                            }
                        }
                    }
                    if found_prefabs.is_empty() {
                        ui.label("No hay prefabs en assets/prefabs/");
                    } else {
                        for p in found_prefabs {
                            let file_name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Prefab");
                            if ui.button(format!("🧩 {}", file_name)).clicked() {
                                if let Ok(mut prefab) = glass_core::Prefab::load_from_file(&p) {
                                    // Fase UI/Canvas (V1): migración en memoria del prefab.
                                    glass_ui::migracion::migrar_prefab(&mut prefab);
                                    if let Ok(mut sc) = scene_state.lock() {
                                        let new_id = sc.instantiate_prefab(&prefab, None, Some([0.0, 1.0, 0.0]), None);
                                        self.hierarchy.selected_entity = Some(new_id);
                                    }
                                    self.status_message = Some((format!("Prefab {} instanciado", file_name), std::time::Instant::now()));
                                }
                                ui.close();
                            }
                        }
                    }
                });
                ui.separator();
                if ui.button("🔄 Recompile C# Scripts").clicked() {
                    let mut comando = std::process::Command::new("dotnet");
                    comando.args(["build", "managed/GlassEngine.Core/GlassEngine.Core.csproj"]);
                    glass_core::proceso::sin_consola(&mut comando);
                    let res = comando.status();
                    if let Ok(status) = res {
                        if status.success() {
                            self.status_message = Some(("✅ C# Scripts recompilados exitosamente (0 errores)".into(), std::time::Instant::now()));
                        } else {
                            self.status_message = Some(("❌ Fallo en compilación C#".into(), std::time::Instant::now()));
                        }
                    }
                    ui.close();
                }
                if ui.button("🔄 Refresh Assets").clicked() {
                    self.status_message = Some(("Assets actualizados".into(), std::time::Instant::now()));
                    ui.close();
                }
            });

            ui.menu_button("GameObject", |ui| {
                if ui.button("📦 Create Empty").clicked() {
                    if let Ok(mut sc) = scene_state.lock() {
                        let id = sc.create_entity("GameObject".into(), vec!["Transform".into()]);
                        self.hierarchy.selected_entity = Some(id);
                    }
                    ui.close();
                }
                ui.menu_button("⬡ 3D Object", |ui| {
                    if ui.button("■ Cube").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Cube".into(), vec!["Transform".into(), "MeshRenderer".into()]);
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("● Sphere").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Sphere".into(), vec!["Transform".into(), "MeshRenderer".into()]);
                            // La primitiva integrada, como en el preset
                            // de la jerarquía (antes dibujaba el cubo).
                            if let Some(ent) = sc.get_entity_mut(id) {
                                if let Some(m) = &mut ent.mesh {
                                    m.model = "sphere".into();
                                }
                            }
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("▬ Plane").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Plane".into(), vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()]);
                            // La primitiva integrada, como en el preset de
                            // la jerarquía (antes esto dibujaba el cubo).
                            if let Some(ent) = sc.get_entity_mut(id) {
                                ent.transform.scale = [10.0, 1.0, 10.0];
                                if let Some(m) = &mut ent.mesh {
                                    m.model = "plane".into();
                                    m.color = [0.5, 0.5, 0.5];
                                }
                                ent.physics = Some(glass_core::PhysicsData {
                                    body_type: "Static".into(),
                                    has_rigidbody: false,
                                    has_collider: true,
                                    box_extents: glass_core::primitives::PLANE_COLLIDER_HALF_EXTENTS,
                                    colliders: vec![glass_core::ColliderSpec {
                                        shape: "Box".into(),
                                        size: glass_core::primitives::PLANE_COLLIDER_HALF_EXTENTS,
                                        offset: [0.0, -glass_core::primitives::PLANE_COLLIDER_HALF_EXTENTS[1], 0.0],
                                        is_trigger: false,
                                        material: String::new(),
                                        direction: "Y".to_string(),
                                    }],
                                    ..Default::default()
                                });
                            }
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("▮ Cylinder").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Cylinder".into(), vec!["Transform".into(), "MeshRenderer".into()]);
                            // La primitiva integrada, como en el preset
                            // de la jerarquía (antes dibujaba el cubo).
                            if let Some(ent) = sc.get_entity_mut(id) {
                                if let Some(m) = &mut ent.mesh {
                                    m.model = "cylinder".into();
                                }
                            }
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                });
                ui.menu_button("☼ Light", |ui| {
                    if ui.button("☼ Directional Light").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Directional Light".into(), vec!["Transform".into(), "Light".into()]);
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("✦ Point Light").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Point Light".into(), vec!["Transform".into(), "Light".into()]);
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("▼ Spot Light").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Spot Light".into(), vec!["Transform".into(), "Light".into()]);
                            if let Some(ent) = sc.get_entity_mut(id) {
                                if let Some(ref mut l) = ent.light {
                                    l.light_type = "Spot".into();
                                }
                            }
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                });
                if ui.button("🎥 Camera").clicked() {
                    if let Ok(mut sc) = scene_state.lock() {
                        let id = sc.create_entity("Camera".into(), vec!["Transform".into(), "Camera".into()]);
                        self.hierarchy.selected_entity = Some(id);
                    }
                    ui.close();
                }
                ui.menu_button("🖼 UI", |ui| {
                    if ui.button("🖼 Canvas").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Canvas".into(), vec!["Transform".into(), "RectTransform".into(), "Canvas".into()]);
                            self.hierarchy.selected_entity = Some(id);
                        }
                        // U9-P2: como el camino de la jerarquía
                        // (`nota_creacion`), crear el Canvas auto-abre
                        // la ventana Canvas / UI (herramientas dentro).
                        self.hierarchy.abrir_panel_canvas = true;
                        ui.close();
                    }
                    if ui.button("🔤 Text (TMP)").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Text (TMP)".into(), vec!["Transform".into(), "RectTransform".into(), "Text".into()]);
                            // Regla única: Canvas activo siempre;
                            // solo sin ningún Canvas se crea uno.
                            let padre = crate::panels::canvas_ui::resolver_padre_ui(
                                &mut sc,
                                self.hierarchy.selected_entity,
                                None,
                            );
                            let _ = sc.reparent(id, Some(padre));
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                    if ui.button("🔘 Button").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Button".into(), vec!["Transform".into(), "RectTransform".into(), "Button".into(), "Text".into()]);
                            if let Some(ent) = sc.get_entity_mut(id) {
                                if let Some(txt) = &mut ent.ui_text {
                                    txt.text = "Button".into();
                                }
                            }
                            // Regla única: Canvas activo siempre;
                            // solo sin ningún Canvas se crea uno.
                            let padre = crate::panels::canvas_ui::resolver_padre_ui(
                                &mut sc,
                                self.hierarchy.selected_entity,
                                None,
                            );
                            let _ = sc.reparent(id, Some(padre));
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                });
                ui.menu_button("🔊 Audio", |ui| {
                    if ui.button("🔊 Audio Source").clicked() {
                        if let Ok(mut sc) = scene_state.lock() {
                            let id = sc.create_entity("Audio Source".into(), vec!["Transform".into(), "AudioSource".into()]);
                            self.hierarchy.selected_entity = Some(id);
                        }
                        ui.close();
                    }
                });
            });

            ui.menu_button("Component", |ui| {
                if let Some(id) = self.hierarchy.selected_entity {
                    ui.menu_button("Physics", |ui| {
                        if ui.button("Rigidbody").clicked() {
                            if let Ok(mut sc) = scene_state.lock() {
                                if let Some(ent) = sc.get_entity_mut(id) {
                                    if !ent.components.iter().any(|c| c == "RigidBody") {
                                        ent.components.push("RigidBody".into());
                                        ent.physics = Some(glass_core::PhysicsData { has_rigidbody: true, ..glass_core::PhysicsData::default() });
                                    }
                                }
                            }
                            ui.close();
                        }
                    });
                    ui.menu_button("Audio", |ui| {
                        if ui.button("Audio Source").clicked() {
                            if let Ok(mut sc) = scene_state.lock() {
                                if let Some(ent) = sc.get_entity_mut(id) {
                                    if !ent.components.iter().any(|c| c == "AudioSource") {
                                        ent.components.push("AudioSource".into());
                                        ent.audio = Some(glass_core::AudioSourceData::default());
                                    }
                                }
                            }
                            ui.close();
                        }
                    });
                } else {
                    ui.label("Seleccione un GameObject primero");
                }
            });

            ui.menu_button("Window", |ui| {
                ui.menu_button("Layouts", |ui| {
                    if ui.button("Default").clicked() { self.apply_preset(LayoutPreset::Default); ui.close(); }
                    if ui.button("2 by 3").clicked() { self.apply_preset(LayoutPreset::TwoByThree); ui.close(); }
                    if ui.button("4 Split").clicked() { self.apply_preset(LayoutPreset::FourSplit); ui.close(); }
                    if ui.button("Wide").clicked() { self.apply_preset(LayoutPreset::Wide); ui.close(); }
                });
                ui.separator();
                for (tab, etiqueta) in [
                    (EditorTab::Hierarchy, "🌿 Jerarquía"),
                    (EditorTab::SceneView, "🎬 Escena (Scene)"),
                    (EditorTab::GameView, "🎮 Juego (Game)"),
                    (EditorTab::Inspector, "🔍 Inspector"),
                    (EditorTab::Console, "📟 Consola"),
                    (EditorTab::Project, "📁 Proyecto / Assets"),
                    (EditorTab::ShaderGraph, "🎨 Grafo de Shaders"),
                    (EditorTab::CanvasUi, "🖼 Canvas / UI"),
                    (EditorTab::CanvasView, "🖼 Canvas"),
                ] {
                    let mut ver = self.tab_visible(&tab);
                    if ui.checkbox(&mut ver, etiqueta).changed() {
                        self.set_tab_visible(tab, ver);
                        ui.close();
                    }
                }
                ui.separator();
                ui.checkbox(
                    &mut self.viewport.mini_game_visible,
                    "🎥 Camera Preview (sobre la Escena)",
                );
                // MeshForge es un panel del Editor (lateral, sobre la
                // escena), pero solo existe si su complemento está activo:
                // la misma puerta del registro que abre el espacio
                // Herramientas. Sin herramienta disponible, ni menú.
                if disponibles.iter().any(|h| h.id == "meshforge") {
                    let mut ver_meshforge = self.tab_visible(&EditorTab::MeshForge);
                    if ui.checkbox(&mut ver_meshforge, "🧊 MeshForge").changed() {
                        self.set_tab_visible(EditorTab::MeshForge, ver_meshforge);
                        ui.close();
                    }
                }
            });

            ui.menu_button("Help", |ui| {
                if ui.button("📖 GlassEngine Documentation").clicked() { ui.close(); }
                if ui.button("ℹ About GlassEngine Beta").clicked() { ui.close(); }
            });

            // --- CONMUTADOR DE ESPACIO DE TRABAJO ---
            ui.separator();
            ui.label("Espacio:");
            if ui
                .selectable_label(espacio == EspacioTrabajo::Editor, "🛠 Editor")
                .on_hover_text("El editor de escenas de siempre")
                .clicked()
            {
                self.espacio = EspacioTrabajo::Editor;
            }
            if porton_herramientas
                && ui
                    .selectable_label(espacio == EspacioTrabajo::Herramientas, "🧊 Herramientas")
                    .on_hover_text("El espacio propio de las herramientas")
                    .clicked()
            {
                self.espacio = EspacioTrabajo::Herramientas;
            }

            // Notificaciones: a la Consola, nunca a la barra (orden 2026-12-13).
        });

        ui.separator();

        // --- BARRA SUPERIOR DE HERRAMIENTAS PRINCIPALES ESTILO UNITY ---
        // Solo en el espacio Editor: en «Herramientas» esos controles
        // (gizmo, pivote, reproducción) no tienen vista sobre la que actuar.
        if espacio == EspacioTrabajo::Editor {
        // Sin franja teñida a todo ancho (campo 2026-12-06, modelo Unity)
        // ni píldora con tinte (corrección de campo 2026-12-08): la fila
        // no lleva Frame con el tinte de playmode; el grupo de Play son
        // cuatro botones con icono y etiqueta corta (ver abajo).
        let centro_barra = ui.max_rect().center().x;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // 0. Botón de acceso al Hub / Lanzador de Proyectos
            if self.hub_disponible
                && ui
                    .button(egui::RichText::new("🏠 Hub").strong().color(egui::Color32::from_rgb(217, 217, 217)))
                    .on_hover_text("Regresar al Lanzador de Proyectos y Escenas de Ejemplo (Hub)")
                    .clicked()
            {
                self.request_launcher = true;
            }

            ui.separator();

            // Herramientas SIN duplicar (orden 2026-12-13, modelo Unity):
            // viven solo en la mini ventana emergente flotante de cada
            // vista (Escena y Juego); fuera la copia de esta barra.

            ui.separator();

            // Pivot/Global/Centrar viven en la mini ventana emergente
            // de cada vista, a un lado de las herramientas (orden
            // 2026-12-13, modelo Unity; sustituye la de 2026-12-07).

            ui.separator();

            // 3. Controles de Play: grupo compacto CENTRADO en la barra
            // (modelo: la foto de la .88 del principal — corrección de
            // campo 2026-12-08, líneas 15:07/15:13; manda la 15:13).
            // Icono + etiqueta corta y FIJA (Jugar / Pausar / Detenido /
            // Paso) en los cuatro estados: sin píldora teñida, sin tinte
            // de playmode y sin texto dinámico de color (JUGANDO verde,
            // PAUSADO amarillo, Detener rojo). El estado activo se marca
            // con el seleccionado propio del botón, como en la .88.
            let is_playing = self.viewport.play_state == PlayState::Playing;
            let is_paused = self.viewport.play_state == PlayState::Paused;

            // Ancho del grupo medido con la fuente real de los botones:
            // cada botón = texto + 2*button_padding.x; 3 huecos entre los
            // 4 botones. Las etiquetas son fijas, así que el ancho no
            // depende del estado.
            let ancho_boton = |ui: &egui::Ui, texto: &str| -> f32 {
                let fuente = egui::TextStyle::Button.resolve(ui.style());
                ui.painter()
                    .layout_no_wrap(texto.to_string(), fuente, egui::Color32::WHITE)
                    .size()
                    .x
                    + 2.0 * ui.spacing().button_padding.x
            };
            let separacion = ui.spacing().item_spacing.x;
            let ancho_grupo = ancho_boton(ui, "▶")
                + ancho_boton(ui, "❚❚")
                + ancho_boton(ui, "⏹")
                + ancho_boton(ui, "⏭")
                + 3.0 * separacion;
            // El cursor ya apunta `item_spacing` más allá del último hijo;
            // `add_space` avanza solo el hueco, sin añadir otro
            // `item_spacing` (egui: «won't be added _again_ by add_space»).
            let espacio = (centro_barra - ancho_grupo / 2.0
                - ui.next_widget_position().x)
                .max(0.0);
            ui.add_space(espacio);

            if ui
                .add(egui::Button::new("▶").selected(is_playing))
                .on_hover_text("Jugar: iniciar simulación del juego")
                .clicked()
            {
                self.viewport.play_state = PlayState::Playing;
            }

            if ui
                .add(egui::Button::new("❚❚").selected(is_paused))
                .on_hover_text("Pausar / Reanudar la simulación")
                .clicked()
            {
                if is_playing {
                    self.viewport.play_state = PlayState::Paused;
                } else if is_paused {
                    self.viewport.play_state = PlayState::Playing;
                }
            }

            if ui
                .button("⏹")
                .on_hover_text("Detenido: detener simulación y reiniciar jugador")
                .clicked()
            {
                self.viewport.play_state = PlayState::Edit;
            }

            // Paso único: avanza un frame de simulación estando en pausa.
            if ui
                .add_enabled(is_paused, egui::Button::new("⏭"))
                .on_hover_text("Paso: avanzar un frame de simulación")
                .clicked()
            {
                self.viewport.step_once_requested = true;
            }

            // 4. Selector de Diseños (Layouts) y Resolución a la derecha
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(format!("📐 {} ▾", crate::layout_prefs::nombre_preset(self.current_preset)), |ui| {
                    if ui.button("Default (Estándar Unity)").clicked() {
                        self.apply_preset(LayoutPreset::Default);
                        ui.close();
                    }
                    if ui.button("2 by 3 (Dos Columnas)").clicked() {
                        self.apply_preset(LayoutPreset::TwoByThree);
                        ui.close();
                    }
                    if ui.button("4 Split (Cuatro Cuadrantes)").clicked() {
                        self.apply_preset(LayoutPreset::FourSplit);
                        ui.close();
                    }
                    if ui.button("Wide (Panorámico)").clicked() {
                        self.apply_preset(LayoutPreset::Wide);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("🔄 Restablecer Diseño").clicked() {
                        self.apply_preset(LayoutPreset::Default);
                        ui.close();
                    }
                });

                ui.separator();
                ui.label(format!("📐 {:.0}x{:.0}", self.viewport.width, self.viewport.height));
            });
        });
        }
        ui.separator();

        // --- ÁREA CENTRAL DE DOCKING DINÁMICO ---
        // Abre Canvas / UI al crear un Canvas desde la jerarquía.
        if self.hierarchy.abrir_panel_canvas {
            self.hierarchy.abrir_panel_canvas = false;
            self.set_tab_visible(EditorTab::CanvasUi, true);
        }

        // Punto de campo modo Canvas (2026-12-08): la pestaña 🖼 Canvas
        // activa en su hoja pone al editor en modo Canvas; la columna de
        // herramientas de la vista Escena cambia a las de UI. Se fija
        // antes del dock (el visor toma prestado el viewport).
        self.viewport.modo_canvas = self.canvas_activo_en_dock();

        let mut tab_viewer = EditorTabViewer {
            hierarchy: &mut self.hierarchy,
            viewport: &mut self.viewport,
            inspector: &mut self.inspector,
            console: &mut self.console,
            project: &mut self.project,
            shader_graph: &mut self.shader_graph,
            mesh_tool: &mut self.mesh_tool,
            canvas_ui: &mut self.canvas_ui,
            canvas_sin_set: &self.canvas_sin_set,

            scene_texture_id,
            game_texture_id,
            graph_preview_texture_id,
            selected_entity_id: &mut selected_id,
            scene_state,
            inspector_prev_entidad: &mut self.inspector_prev_entidad,
            inspector_prev_asset: &mut self.inspector_prev_asset,
            inspector_muestra_asset: &mut self.inspector_muestra_asset,
        };

        if espacio == EspacioTrabajo::Herramientas {
            // Espacio de herramientas: docking es el anfitrión (lista del
            // registro a la izquierda, página de la activa a la derecha) y
            // el dock del editor ni se dibuja (su estado queda intacto
            // para la vuelta). Las páginas ya no son cuerpos de trabajo:
            // MeshForge trabaja sobre la escena y su página es una tarjeta
            // de estado con el salto a su panel. Todo lo demás de este
            // render (atajos, pendientes, diálogos) corre igual en los
            // dos espacios.
            let resto = ui.available_rect_before_wrap();
            let ancho_lista = 208.0_f32.min(resto.width() * 0.30);
            let gap = 6.0_f32;
            let rect_lista =
                egui::Rect::from_min_size(resto.min, egui::vec2(ancho_lista, resto.height()));
            let rect_pagina = egui::Rect::from_min_max(
                egui::pos2(rect_lista.max.x + gap, resto.min.y),
                resto.max,
            );
            let separador = ui.visuals().widgets.noninteractive.bg_stroke;
            ui.painter().vline(
                rect_lista.max.x + gap * 0.5,
                resto.min.y..=resto.max.y,
                separador,
            );
            let layout_col = egui::Layout::top_down(egui::Align::Min);
            let mut ui_lista =
                ui.new_child(egui::UiBuilder::new().max_rect(rect_lista).layout(layout_col));
            ui_lista.weak("Herramientas");
            for herramienta in &disponibles {
                if ui_lista
                    .selectable_label(
                        herramienta.id == self.herramienta_activa.as_str(),
                        format!("{} {}", herramienta.icono, herramienta.nombre),
                    )
                    .clicked()
                {
                    self.herramienta_activa = herramienta.id.to_string();
                }
            }
            if disponibles.len() < 2 {
                ui_lista.weak("Más herramientas en camino");
            }
            let mut ui_pagina =
                ui.new_child(egui::UiBuilder::new().max_rect(rect_pagina).layout(layout_col));
            match self.herramienta_activa.as_str() {
                "meshforge" => self.mesh_tool.render_espacio(&mut ui_pagina, scene_state),
                _ => {
                    ui_pagina.weak("Esta herramienta aún no tiene página.");
                }
            }
            // «Trabajar en la escena» de la tarjeta: salta al Editor y
            // muestra el panel de MeshForge.
            if self.mesh_tool.peticion_trabajar_escena {
                self.mesh_tool.peticion_trabajar_escena = false;
                self.espacio = EspacioTrabajo::Editor;
                self.set_tab_visible(EditorTab::MeshForge, true);
            }
        } else {
            // Game solo acoplado: ningún frame lo dibuja flotante,
            // ni con un layout guardado anterior a la orden.
            reacoplar_game_si_flotante(&mut self.dock_state);
            let estilo = estilo_dock(ui.style().as_ref());
            DockArea::new(&mut self.dock_state)
                .style(estilo)
                .show_inside(ui, &mut tab_viewer);
        }

        // --- PENDIENTES DEL PANEL «PROYECTO» ---
        // El ProjectPanel no carga escenas ni instancia prefabs por su
        // cuenta: deja la ruta en un campo público y aquí se aplica, con
        // la misma vía que usan el menú de escenas y el menú
        // Assets → Instantiate Prefab.
        if let Some(ruta) = self.project.pending_scene_load.take() {
            // La guarda de cambios sin guardar vive en la app, al
            // aplicar la carga encolada (`apply_pending_scene_load`):
            // así cubre también el menú «Open Scene» y cualquier otra
            // vía que encole, no solo este panel.
            let archivo = ruta
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let nombre = archivo
                .strip_suffix(".scene.json")
                .unwrap_or(archivo.as_str())
                .to_string();
            let mensaje = match scene_manager.lock() {
                Ok(mut m) => {
                    // La clave de asset (ruta relativa a la raíz) resuelve
                    // sin ambigüedad las escenas en subcarpetas profundas
                    // (proyectos importados); el nombre corto es el respaldo.
                    let clave = glass_core::vfs::to_asset_key(m.vfs().root(), &ruta);
                    match m.request_load(clave.as_deref().unwrap_or(&nombre)) {
                        Ok(key) => format!("Carga encolada: {key} (se aplica al final del frame)"),
                        Err(e) => format!("No se pudo cargar '{}': {e}", ruta.display()),
                    }
                }
                Err(_) => "SceneManager bloqueado por un hilo en pánico".to_string(),
            };
            self.status_message = Some((mensaje, std::time::Instant::now()));
        }

        if let Some(ruta) = self.project.pending_prefab_instantiate.take() {
            let mensaje = match glass_core::Prefab::load_from_file(&ruta) {
                Ok(mut prefab) => match scene_state.lock() {
                    Ok(mut state) => {
                        // Fase UI/Canvas (V1): migración en memoria del prefab.
                        glass_ui::migracion::migrar_prefab(&mut prefab);
                        let id = state.instantiate_prefab(&prefab, None, Some([0.0, 1.0, 0.0]), None);
                        self.hierarchy.selected_entity = Some(id);
                        format!("Prefab instanciado: {} (entidad {id})", ruta.display())
                    }
                    Err(_) => "SceneState bloqueado; no se instanció nada".to_string(),
                },
                Err(e) => format!("No se pudo cargar el prefab '{}': {e}", ruta.display()),
            };
            self.status_message = Some((mensaje, std::time::Instant::now()));
        }

        // --- PENDIENTE DEL INSPECTOR: ABRIR UN PREFAB ---
        // El Inspector deja la ruta pedida con «📂 Abrir»; aquí solo se
        // reenvía a la app, que es quien sustituye la escena en edición.
        // Si ya hay uno pendiente, el nuevo espera al siguiente frame.
        if self.pending_abrir_prefab.is_none() {
            self.pending_abrir_prefab = self.inspector.pending_abrir_prefab.take();
        } else {
            self.inspector.pending_abrir_prefab.take();
        }

        // --- PENDIENTE DE MeshForge: ASIGNAR EL MODELO HORNEADO ---
        // Al «Hornear y salir», el panel deja la entidad editada y el
        // modelo horneado; aquí se aplica sobre la escena. Si la
        // asignación adapta el collider, el mesh collider se reconstruye
        // desde la nueva geometría por la vía que el motor ya usa al
        // cargar el modelo de la entidad.
        if let Some(asignacion) = self.mesh_tool.pending_model_assign.take() {
            let mensaje = match scene_state.lock() {
                Ok(mut sc) => {
                    let mut tocadas = 0usize;
                    for e in sc.entities.iter_mut() {
                        if e.id == asignacion.entity_id {
                            if let Some(m) = e.mesh.as_mut() {
                                m.model = asignacion.new_model.clone();
                                tocadas += 1;
                            }
                        }
                    }
                    if asignacion.adapta_collider {
                        format!(
                            "Mesh collider adaptado al nuevo modelo en {tocadas} entidad(es)"
                        )
                    } else {
                        format!(
                            "Modelo actualizado a {} en {tocadas} entidad(es)",
                            asignacion.new_model
                        )
                    }
                }
                Err(_) => "SceneState bloqueado; no se asignó el modelo horneado".to_string(),
            };
            self.status_message = Some((mensaje, std::time::Instant::now()));
        }

        // Sincronizar la selección ÚNICA del editor: vale el
        // cambio hecho este frame, venga del panel Hierarchy
        // (que escribe en su propio campo) o de la vista 3D /
        // el Inspector (que escriben en `selected_id`). Antes
        // esto sobrescribía siempre con `selected_id` y la
        // selección hecha clicando en el Hierarchy no persistía.
        if self.hierarchy.selected_entity != selected_id {
            if self.hierarchy.selected_entity == seleccion_inicial {
                // La vista 3D / el Inspector cambiaron la
                // selección: el panel adopta el valor compartido.
                // (Si la cambió el panel, su campo ya vale lo
                // correcto y `selected_id` se reinicializa de él
                // al empezar el siguiente frame.)
                self.hierarchy.selected_entity = selected_id;
                // H2 (NO APTO P1): la creación (estantería, ventana
                // «Canvas», menú GameObject, menú contextual 3D) fija
                // solo la primaria; la multilista quedaba con los ids
                // viejos y el Inspector multi asumía que la primaria
                // estaba en ella. Si la primaria nueva no está en la
                // lista, la lista pasa a ser solo ella — es la
                // invariante (la primaria es el último de la lista;
                // lo mismo que hace `podar_seleccion`).
                if let Some(id) = selected_id {
                    if !self.hierarchy.selected_entities.contains(&id) {
                        self.hierarchy.selected_entities = vec![id];
                    }
                }
            }
            ui.ctx().request_repaint();
        }

        // --- VIGÍA DE DESHACER (módulo `undo`) ---
        // Si cambió el nombre de la escena activa, la app aplicó
        // una carga (menús o panel Project): historial nuevo con
        // la escena cargada como base.
        let nombre_escena = scene_manager
            .lock()
            .map(|m| m.active_scene_name().to_string())
            .unwrap_or_default();
        if nombre_escena != self.undo_escena {
            self.undo_escena = nombre_escena.clone();
            if let Ok(sc) = scene_state.lock() {
                self.undo_history.reset(&sc.entities, sc.next_entity_id);
                self.marcar_guardada(&sc);
            }
        }
        if self.viewport.play_state != PlayState::Edit {
            // En Play el runtime muta la escena: el historial se
            // limpia al entrar y queda en pausa hasta volver.
            if !self.undo_suspendido {
                self.undo_history = crate::undo::UndoHistory::new();
                self.undo_suspendido = true;
            }
        } else {
            self.undo_suspendido = false;
            let editando = ui.ctx().memory(|m| m.focused().is_some())
                || ui.input(|i| i.pointer.any_down());
            if let Ok(sc) = scene_state.lock() {
                self.undo_history
                    .observe(&sc.entities, sc.next_entity_id, editando);
            }
        }

        // --- DIÁLOGOS MODALES ESTILO UNITY (Project Settings y Build Settings) ---
        if self.show_project_settings_dialog {
            let mut open = true;
            egui::Window::new("⚙ Project Settings")
                .open(&mut open)
                .resizable(false)
                .default_width(360.0)
                .show(ui.ctx(), |ui| {
                    ui.heading("Configuración del Proyecto");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Product Name:  ");
                        ui.text_edit_singleline(&mut self.project_settings.name);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Company Name:  ");
                        ui.text_edit_singleline(&mut self.project_settings.company_name);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Version:       ");
                        ui.text_edit_singleline(&mut self.project_settings.version);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Default Scene: ");
                        ui.text_edit_singleline(&mut self.project_settings.default_scene);
                    });
                    self.input_manager_section(ui);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("💾 Guardar").clicked() {
                            let _ = self.project_settings.save_to_file("project.json");
                            self.status_message = Some(("project.json actualizado".into(), std::time::Instant::now()));
                            self.show_project_settings_dialog = false;
                        }
                        if ui.button("Cerrar").clicked() {
                            self.show_project_settings_dialog = false;
                        }
                    });
                });
            if !open {
                self.show_project_settings_dialog = false;
            }
        }

        if self.show_save_as_dialog {
            let mut open = true;
            egui::Window::new("💾 Save Scene As")
                .open(&mut open)
                .resizable(false)
                .default_width(380.0)
                .show(ui.ctx(), |ui| {
                    ui.heading("Guardar escena como");
                    ui.add_space(6.0);
                    ui.label("Se escribe en assets/scenes/<nombre>.scene.json");
                    ui.horizontal(|ui| {
                        ui.label("Nombre:  ");
                        ui.text_edit_singleline(&mut self.save_as_name);
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("💾 Guardar").clicked() {
                            let nombre = self.save_as_name.clone();
                            self.save_scene_to(scene_state, scene_manager, Some(&nombre));
                            self.show_save_as_dialog = false;
                        }
                        if ui.button("Cancelar").clicked() {
                            self.show_save_as_dialog = false;
                        }
                    });
                });
            if !open {
                self.show_save_as_dialog = false;
            }
        }

        if self.show_preferences_dialog {
            let mut open = true;
            let mut cerrar = false;
            egui::Window::new("⚙ Preferencias del editor")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    let cambiado = ui
                        .horizontal(|ui| {
                            ui.label("Autoguardado cada");
                            ui.add(
                                egui::DragValue::new(&mut self.autosave_minutos)
                                    .range(0..=120)
                                    .speed(1.0)
                                    .suffix(" min"),
                            )
                            .changed()
                        })
                        .inner;
                    ui.label("0 = desactivado. Por defecto, 5. Guarda la escena abierta cuando tiene cambios.");
                    if cambiado {
                        // Cargar-modificar-guardar FRESCO: el almacén también
                        // guarda proyectos e instalaciones.
                        let mut store = crate::updates::LauncherStore::load();
                        store.autosave_minutes = self.autosave_minutos;
                        if let Err(e) = store.save() {
                            self.status_message = Some((
                                format!("No se pudieron guardar las preferencias: {e:?}"),
                                std::time::Instant::now(),
                            ));
                        }
                    }
                    let mut mostrar = !self.aviso_dotnet_suprimido;
                    if ui
                        .checkbox(&mut mostrar, "Mostrar el aviso de .NET cuando falte")
                        .on_hover_text(
                            "Reactiva la banda de aviso si se cerró con «no volver a mostrar»",
                        )
                        .changed()
                    {
                        self.aviso_dotnet_suprimido = !mostrar;
                        // Cargar-modificar-guardar FRESCO: el almacén también
                        // guarda proyectos e instalaciones.
                        let mut store = crate::updates::LauncherStore::load();
                        store.ocultar_aviso_dotnet = self.aviso_dotnet_suprimido;
                        if let Err(e) = store.save() {
                            self.status_message = Some((
                                format!("No se pudieron guardar las preferencias: {e:?}"),
                                std::time::Instant::now(),
                            ));
                        }
                    }
                    ui.separator();
                    if ui.button("Cerrar").clicked() {
                        cerrar = true;
                    }
                });
            if !open || cerrar {
                self.show_preferences_dialog = false;
            }
        }

        if self.dialogo_guardar_cierre {
            egui::Window::new("⚠ Cambios sin guardar")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.label("La escena tiene cambios sin guardar. ¿Quieres guardarlos antes de salir del editor?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("💾 Guardar").clicked() {
                            self.decision_cierre = Some(DecisionCierre::Guardar);
                            self.dialogo_guardar_cierre = false;
                        }
                        if ui.button("No guardar").clicked() {
                            self.decision_cierre = Some(DecisionCierre::NoGuardar);
                            self.dialogo_guardar_cierre = false;
                        }
                        if ui.button("Cancelar").clicked() {
                            self.decision_cierre = Some(DecisionCierre::Cancelar);
                            self.dialogo_guardar_cierre = false;
                        }
                    });
                });
        }

        if self.dialogo_guardar_apertura {
            egui::Window::new("⚠ Cambios sin guardar")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.label("La escena tiene cambios sin guardar. ¿Quieres guardarlos antes de abrir la otra escena?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("💾 Guardar").clicked() {
                            self.decision_apertura = Some(DecisionCierre::Guardar);
                            self.dialogo_guardar_apertura = false;
                        }
                        if ui.button("No guardar").clicked() {
                            self.decision_apertura = Some(DecisionCierre::NoGuardar);
                            self.dialogo_guardar_apertura = false;
                        }
                        if ui.button("Cancelar").clicked() {
                            self.decision_apertura = Some(DecisionCierre::Cancelar);
                            self.dialogo_guardar_apertura = false;
                        }
                    });
                });
        }

        if self.request_build_settings {
            let mut open = true;
            egui::Window::new("🚀 Build Settings")
                .open(&mut open)
                .resizable(false)
                .default_width(400.0)
                .show(ui.ctx(), |ui| {
                    ui.heading("Ajustes de Compilación Standalone");
                    ui.add_space(4.0);
                    ui.label("Plataforma Destino: Linux x86_64 (Vulkan Nativo)");
                    ui.label("Arquitectura:       64-bit Clr .NET 8");
                    ui.separator();
                    ui.label(egui::RichText::new("Escenas en el Build:").strong());
                    for sc_path in &self.project_settings.scenes_in_build {
                        ui.label(format!("  ☑ {}", sc_path));
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new("🚀 Build & Run").strong().color(egui::Color32::from_rgb(80, 220, 120))).clicked() {
                            self.request_build_and_run = true;
                            self.request_build_settings = false;
                        }
                        if ui.button("Cerrar").clicked() {
                            self.request_build_settings = false;
                        }
                    });
                });
            if !open {
                self.request_build_settings = false;
            }
        }

        // Banda de estado transitoria inferior (barra de estado tipo
        // Unity): anuncia la última acción unos segundos sin ocupar
        // layout ni ensuciar la consola.
        if let Some((msg, instante)) = &self.status_visible {
            if instante.elapsed() < std::time::Duration::from_secs(6) {
                let rect = ui.ctx().content_rect();
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("banda_estado_editor"),
                ));
                let fuente = egui::FontId::proportional(12.0);
                let ancho_texto = painter
                    .layout_no_wrap(msg.clone(), fuente.clone(), egui::Color32::WHITE)
                    .size()
                    .x;
                let banda = egui::Rect::from_min_size(
                    egui::pos2(rect.min.x + 8.0, rect.max.y - 30.0),
                    egui::vec2((ancho_texto + 20.0).min(rect.width() - 16.0), 22.0),
                );
                painter.rect_filled(
                    banda,
                    egui::CornerRadius::same(4),
                    egui::Color32::from_rgba_unmultiplied(35, 35, 35, 225),
                );
                painter.text(
                    banda.left_center() + egui::vec2(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    msg,
                    fuente,
                    egui::Color32::from_rgb(217, 217, 217),
                );
            }
        }
    }

    /// Dibuja la sección del Input Manager dentro del diálogo de Project Settings.
        pub fn input_manager_section(&mut self, ui: &mut egui::Ui) {
            ui.separator();
            ui.heading("🎮 Input Manager");
            ui.label(
                egui::RichText::new(
                    "Ejes y botones de assets/input_axes.json. Guardar aplica los cambios al momento, también en Play.",
                )
                .small(),
            );

            // Carga perezosa de la copia editable desde disco (o valores por defecto)
            if self.input_axes_edit.is_none() {
                #[derive(serde::Deserialize)]
                struct InputAxesFile {
                    axes: Vec<glass_scripting::input_axes::InputAxisDef>,
                }
                let cargados = std::fs::read_to_string("assets/input_axes.json")
                    .ok()
                    .and_then(|txt| serde_json::from_str::<InputAxesFile>(&txt).ok())
                    .map(|f| f.axes)
                    .filter(|ejes| !ejes.is_empty());
                self.input_axes_edit =
                    Some(cargados.unwrap_or_else(glass_scripting::input_axes::default_input_axes));
            }

            // Índice a borrar tras dibujar la lista (evita préstamos dobles)
            let mut borrar: Option<usize> = None;

            {
                let ejes = self.input_axes_edit.as_mut().unwrap();
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for (i, eje) in ejes.iter_mut().enumerate() {
                            egui::CollapsingHeader::new(format!("{} · {}", i, eje.name))
                                .id_salt(format!("eje_{i}"))
                                .show(ui, |ui| {
                                    // Nombre + borrar
                                    ui.horizontal(|ui| {
                                        ui.label("Name:");
                                        ui.text_edit_singleline(&mut eje.name);
                                        if ui.button("🗑").clicked() {
                                            borrar = Some(i);
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Positive:");
                                        ui.text_edit_singleline(&mut eje.positive);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Negative:");
                                        ui.text_edit_singleline(&mut eje.negative);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Alt Positive:");
                                        ui.text_edit_singleline(&mut eje.alt_positive);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Alt Negative:");
                                        ui.text_edit_singleline(&mut eje.alt_negative);
                                    });
                                    // Valores numéricos
                                    ui.horizontal(|ui| {
                                        ui.label("Gravity:");
                                        ui.add(
                                            egui::DragValue::new(&mut eje.gravity)
                                                .speed(0.05)
                                                .range(0.0..=10000.0),
                                        );
                                        ui.label("Sensitivity:");
                                        ui.add(
                                            egui::DragValue::new(&mut eje.sensitivity)
                                                .speed(0.05)
                                                .range(0.0..=10000.0),
                                        );
                                        ui.label("Dead:");
                                        ui.add(
                                            egui::DragValue::new(&mut eje.dead)
                                                .speed(0.001)
                                                .range(0.0..=1.0),
                                        );
                                    });
                                    // Flags
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut eje.snap, "Snap");
                                        ui.checkbox(&mut eje.invert, "Invert");
                                    });
                                });
                        }
                    });
            }

            // Aplicar borrado pendiente tras el bucle
            if let Some(i) = borrar {
                if let Some(ejes) = self.input_axes_edit.as_mut() {
                    if i < ejes.len() {
                        ejes.remove(i);
                    }
                }
            }

            // Botonera inferior: añadir / guardar
            ui.horizontal(|ui| {
                if ui.button("➕ Añadir eje").clicked() {
                    if let Some(ejes) = self.input_axes_edit.as_mut() {
                        ejes.push(glass_scripting::input_axes::InputAxisDef::button(
                            "NuevoEje",
                            "space",
                            "",
                        ));
                    }
                }
                if ui.button("💾 Guardar ejes").clicked() {
                    #[derive(serde::Serialize)]
                    struct InputAxesOut<'a> {
                        axes: &'a [glass_scripting::input_axes::InputAxisDef],
                    }
                    let resultado: Result<(), String> = (|| {
                        let ejes = self.input_axes_edit.as_ref().ok_or("sin ejes")?;
                        std::fs::create_dir_all("assets").map_err(|e| e.to_string())?;
                        let out = InputAxesOut { axes: ejes.as_slice() };
                        let txt =
                            serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
                        std::fs::write("assets/input_axes.json", txt).map_err(|e| e.to_string())?;
                        Ok(())
                    })();
                    self.status_message = Some((
                        match resultado {
                            Ok(_) => "Input Manager: ejes guardados".to_string(),
                            Err(_) => "Input Manager: ERROR guardando ejes".to_string(),
                        },
                        std::time::Instant::now(),
                    ));
                }
            });
        }
}

struct EditorTabViewer<'a> {
    hierarchy: &'a mut HierarchyPanel,
    viewport: &'a mut ViewportPanel,
    inspector: &'a mut InspectorPanel,
    console: &'a mut ConsolePanel,
    project: &'a mut ProjectPanel,
    shader_graph: &'a mut ShaderGraphEditorPanel,
    mesh_tool: &'a mut MeshToolPanel,
    canvas_ui: &'a mut CanvasPanel,
    canvas_sin_set: &'a std::collections::HashSet<u64>,

    scene_texture_id: Option<egui::TextureId>,
    game_texture_id: Option<egui::TextureId>,
    /// Textura del preview del shader graph (None si no hay descriptor set).
    graph_preview_texture_id: Option<egui::TextureId>,
    selected_entity_id: &'a mut Option<u64>,
    scene_state: &'a Arc<Mutex<SceneState>>,
    inspector_prev_entidad: &'a mut Option<u64>,
    inspector_prev_asset: &'a mut Option<std::path::PathBuf>,
    inspector_muestra_asset: &'a mut bool,
}

impl<'a> TabViewer for EditorTabViewer<'a> {
    type Tab = EditorTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::new(*tab)
    }

    fn allowed_in_windows(&self, tab: &mut Self::Tab) -> bool {
        // Game solo acoplado (orden D3m3tr10 2026-12-20): arrastrar
        // su pestaña no crea ventana flotante. Camera Preview es la
        // ventanita overlay sobre Escena, no este panel.
        !matches!(tab, EditorTab::GameView)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            EditorTab::Hierarchy => "🌿 Jerarquía".into(),
            EditorTab::SceneView => "🎬 Escena (Scene)".into(),
            EditorTab::GameView => "🎮 Juego (Game)".into(),
            EditorTab::Inspector => "🔍 Inspector".into(),
            EditorTab::Console => "📟 Consola".into(),
            EditorTab::Project => "📁 Proyecto / Assets".into(),
            EditorTab::ShaderGraph => "🎨 Grafo de Shaders".into(),
            EditorTab::MeshForge => "🧊 MeshForge".into(),
            EditorTab::CanvasUi => "🖼 Canvas / UI".into(),
            EditorTab::CanvasView => "🖼 Canvas".into(),

        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            EditorTab::Hierarchy => {
                self.hierarchy.render(ui, self.scene_state);
            }
            EditorTab::SceneView => {
                // El viewport dibuja el contorno del collider solo si su
                // componente está expandido en el Inspector (regla del
                // usuario, 2026-11-20): se copia el estado del frame.
                self.viewport.collider_activo = self.inspector.collider_activo;
                // Con sesión de malla activa, el viewport recibe el panel
                // y la entidad en edición: dibuja el overlay y enruta la
                // entrada a la malla (R2). Sin sesión, None (flujo normal).
                let objetivo = self.mesh_tool.target_entity;
                let mesh = match (self.mesh_tool.session.is_some(), objetivo) {
                    (true, Some(id)) => Some((&mut *self.mesh_tool, id)),
                    _ => None,
                };
                self.viewport.render_scene_tab(ui, self.scene_texture_id, self.game_texture_id, self.selected_entity_id, self.scene_state, mesh, self.hierarchy, Some(self.canvas_ui));
            }
            EditorTab::GameView => {
                self.viewport.render_game_tab(ui, self.game_texture_id, self.selected_entity_id, self.scene_state);
            }
            EditorTab::Inspector => {
                // Modo del Inspector (E2): manda la última selección que
                // cambió — si fue un .physmat.json o un .material.json en el
                // panel Proyecto, se edita el asset; si fue una entidad, su
                // Inspector.
                let entidad_actual = *self.selected_entity_id;
                if entidad_actual != *self.inspector_prev_entidad {
                    *self.inspector_prev_entidad = entidad_actual;
                    *self.inspector_muestra_asset = false;
                }
                if self.project.seleccion != *self.inspector_prev_asset {
                    let seleccion = self.project.seleccion.clone();
                    *self.inspector_muestra_asset = seleccion.as_deref().is_some_and(|p| {
                        p.is_file()
                            && (es_ruta_physmat(p) || es_ruta_material(p))
                    });
                    *self.inspector_prev_asset = seleccion;
                }

                let ruta_asset = if *self.inspector_muestra_asset {
                    self.project
                        .seleccion
                        .clone()
                        .filter(|p| es_ruta_physmat(p) || es_ruta_material(p))
                } else {
                    None
                };

                if let Some(ruta) = ruta_asset {
                    let assets_root = self.project.assets_root.clone();
                    if es_ruta_physmat(&ruta) {
                        self.inspector.render_physmat(
                            ui,
                            &ruta,
                            &assets_root,
                            self.scene_state,
                        );
                    } else {
                        self.inspector.render_material(
                            ui,
                            &ruta,
                            &assets_root,
                            self.scene_state,
                        );
                    }
                } else {
                    let mesh_bounds = &self.viewport.mesh_bounds;
                    let assets_root = self.project.assets_root.clone();
                                        self.inspector.render(
                        ui,
                        *self.selected_entity_id,
                        &self.hierarchy.selected_entities,
                        self.scene_state,
                        mesh_bounds,
                        &assets_root,
                        self.viewport.selected_camera_id,
                        self.canvas_sin_set,
                    );
                }
            }
            EditorTab::Console => {
                self.console.render_console_only(ui);
            }
            EditorTab::Project => {
                // El panel gestiona su propio estado de navegación; sólo deja
                // en `pending_*` lo que el editor debe aplicar fuera de él.
                self.project.render(ui);
            }
            EditorTab::ShaderGraph => {
                self.shader_graph.render(ui, self.graph_preview_texture_id);
            }
            EditorTab::MeshForge => {
                // El panel edita la malla de la entidad seleccionada: se
                // le pasa su foto (nombre, modelo, mesh collider) leída
                // de la escena con un bloqueo mínimo.
                let seleccion = (*self.selected_entity_id).and_then(|id| {
                    self.scene_state.lock().ok().and_then(|sc| {
                        sc.entities.iter().find(|e| e.id == id).map(|e| {
                            crate::panels::mesh_tool::EntidadSeleccionada {
                                id: e.id,
                                nombre: e.name.clone(),
                                modelo: e.mesh.as_ref().map(|m| m.model.clone()),
                                tiene_mesh_collider: e.physics.as_ref().is_some_and(|p| {
                                    p.mesh_collider
                                        != glass_core::scene::MeshColliderMode::None
                                }),
                            }
                        })
                    })
                });
                self.mesh_tool
                    .render_panel(ui, self.scene_state, seleccion.as_ref());
            }
            EditorTab::CanvasUi => {
                // Una sola ventana Canvas/UI: herramientas +
                // elementos dentro; propiedades solo en Inspector.
                self.canvas_ui.render(
                    ui,
                    self.scene_state,
                    self.selected_entity_id,
                );
            }
            EditorTab::CanvasView => {
                self.viewport.render_canvas_view_tab(
                    ui,
                    self.scene_state,
                    self.selected_entity_id,
                    &mut self.canvas_ui,
                );
            }
        }
    }

    fn is_closeable(&self, _tab: &Self::Tab) -> bool {
        // Todos los paneles se cierran por su X (estilo Unity); el
        // menú Window es el camino de vuelta (set_tab_visible).
        true
    }

    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        // Sin esto egui_dock envuelve Escena/Juego en un ScrollArea con
        // ambas barras y el viewport las muestra al sobresalir un píxel.
        scroll_bars_pestana(*tab)
    }

}

#[cfg(test)]
mod tests_puerta_herramienta_3d {
    #[test]
    fn vistas_viewport_sin_scroll_bars() {
        // Escena, Juego y Canvas: ninguna barra, nunca (orden 2026-12-13).
        for tab in [
            super::EditorTab::SceneView,
            super::EditorTab::GameView,
            super::EditorTab::CanvasView,
        ] {
            assert_eq!(super::scroll_bars_pestana(tab), [false, false], "{tab:?}");
        }
        // El resto de paneles conserva las suyas.
        for tab in [
            super::EditorTab::Hierarchy,
            super::EditorTab::Inspector,
            super::EditorTab::Console,
            super::EditorTab::Project,
        ] {
            assert_eq!(super::scroll_bars_pestana(tab), [true, true], "{tab:?}");
        }
    }

    #[test]
    fn paneles_se_muestran_y_se_ocultan_desde_window() {
        let mut layout = super::EditorDockingLayout::new();
        // La jerarquía nace en el dock; se oculta y se vuelve a mostrar.
        assert!(layout.tab_visible(&super::EditorTab::Hierarchy));
        layout.set_tab_visible(super::EditorTab::Hierarchy, false);
        assert!(!layout.tab_visible(&super::EditorTab::Hierarchy));
        layout.set_tab_visible(super::EditorTab::Hierarchy, true);
        assert!(layout.tab_visible(&super::EditorTab::Hierarchy));
        // Idempotente: mostrar dos veces no duplica la pestaña.
        layout.set_tab_visible(super::EditorTab::Hierarchy, true);
        layout.set_tab_visible(super::EditorTab::Hierarchy, false);
        assert!(!layout.tab_visible(&super::EditorTab::Hierarchy));
    }

    #[test]
    fn panel_meshforge_se_muestra_y_se_oculta_desde_window() {
        let mut layout = super::EditorDockingLayout::new();

        // Nace oculto: solo entra en el dock cuando Window lo pide.
        assert!(layout.dock_state.find_tab(&super::EditorTab::MeshForge).is_none());

        layout.set_tab_visible(super::EditorTab::MeshForge, true);
        assert!(layout.dock_state.find_tab(&super::EditorTab::MeshForge).is_some());

        // Mostrarlo otra vez no añade una segunda pestaña.
        layout.set_tab_visible(super::EditorTab::MeshForge, true);
        let apariciones = layout
            .dock_state
            .iter_all_tabs()
            .filter(|(_, tab)| **tab == super::EditorTab::MeshForge)
            .count();
        assert_eq!(apariciones, 1);

        layout.set_tab_visible(super::EditorTab::MeshForge, false);
        assert!(layout.dock_state.find_tab(&super::EditorTab::MeshForge).is_none());
    }

    #[test]
    fn canvas_ui_se_muestra_y_se_oculta_desde_window() {
        let mut layout = super::EditorDockingLayout::new();
        let tab = super::EditorTab::CanvasUi;

        assert!(!layout.tab_visible(&tab));

        layout.set_tab_visible(tab, true);
        assert!(layout.tab_visible(&super::EditorTab::CanvasUi));

        layout.set_tab_visible(super::EditorTab::CanvasUi, false);
        assert!(!layout.tab_visible(&super::EditorTab::CanvasUi));
    }

    #[test]
    fn canvas_view_se_muestra_y_se_oculta_desde_window() {
        let mut layout = super::EditorDockingLayout::new();
        let tab = super::EditorTab::CanvasView;

        assert!(!layout.tab_visible(&tab));

        layout.set_tab_visible(tab, true);
        assert!(layout.tab_visible(&super::EditorTab::CanvasView));

        layout.set_tab_visible(super::EditorTab::CanvasView, false);
        assert!(!layout.tab_visible(&super::EditorTab::CanvasView));
    }

    #[test]
    fn espacio_herramientas_exige_porton() {
        let mut layout = super::EditorDockingLayout::new();
        assert_eq!(layout.espacio, super::EspacioTrabajo::Editor);
        layout.espacio = super::EspacioTrabajo::Herramientas;
        // Sin portón, el espacio efectivo cae al Editor; con portón, manda.
        assert_eq!(layout.espacio_efectivo(false), super::EspacioTrabajo::Editor);
        assert_eq!(layout.espacio_efectivo(true), super::EspacioTrabajo::Herramientas);
    }

    #[test]
    fn cambiar_de_espacio_conserva_el_dock_del_editor() {
        let mut layout = super::EditorDockingLayout::new();
        assert!(layout.dock_state.find_tab(&super::EditorTab::Hierarchy).is_some());
        layout.espacio = super::EspacioTrabajo::Herramientas;
        layout.espacio = super::EspacioTrabajo::Editor;
        // El dock del editor queda como estaba: ni se reaplicó el preset
        // ni se perdió ninguna pestaña por el camino.
        assert!(layout.dock_state.find_tab(&super::EditorTab::Hierarchy).is_some());
        assert!(layout.dock_state.find_tab(&super::EditorTab::Project).is_some());
    }
}

#[cfg(test)]
mod tests_guardado {
    use super::*;

    #[test]
    fn suciedad_por_contenido() {
        let mut layout = EditorDockingLayout::new();
        let mut escena = SceneState::new();

        layout.marcar_guardada(&escena);
        assert!(!layout.escena_sucia(&escena));

        escena.next_entity_id += 1;
        assert!(layout.escena_sucia(&escena));

        // Volver al contenido guardado la limpia sola.
        escena.next_entity_id -= 1;
        assert!(!layout.escena_sucia(&escena));

        escena.next_entity_id += 1;
        layout.marcar_guardada(&escena);
        assert!(!layout.escena_sucia(&escena));
    }
}

#[cfg(test)]
mod tests_supr {
    use super::{destino_supr, SuprDestino, ToqueSupr};

    #[test]
    fn asset_tocado_y_vivo_va_al_asset() {
        assert_eq!(destino_supr(ToqueSupr::Asset, true, false), SuprDestino::Asset);
        // Aunque también haya entidad: manda lo último tocado.
        assert_eq!(destino_supr(ToqueSupr::Asset, true, true), SuprDestino::Asset);
    }

    #[test]
    fn entidad_tocada_y_viva_va_a_la_entidad() {
        assert_eq!(destino_supr(ToqueSupr::Entidad, false, true), SuprDestino::Entidad);
        assert_eq!(destino_supr(ToqueSupr::Entidad, true, true), SuprDestino::Entidad);
    }

    #[test]
    fn deseleccion_es_lo_ultimo_tocado_y_no_hay_nada() {
        // Clic en vacío del viewport tras tocar el asset: la entidad
        // quedó deseleccionada y Supr no cae sobre el asset.
        assert_eq!(destino_supr(ToqueSupr::Entidad, true, false), SuprDestino::Nada);
        // Clic en vacío del Proyecto tras tocar la entidad.
        assert_eq!(destino_supr(ToqueSupr::Asset, false, true), SuprDestino::Nada);
    }

    #[test]
    fn sin_toque_previo_no_hay_destino() {
        assert_eq!(destino_supr(ToqueSupr::Ninguno, true, true), SuprDestino::Nada);
        assert_eq!(destino_supr(ToqueSupr::Ninguno, false, false), SuprDestino::Nada);
    }
}

/// true si la ruta es un archivo `.physmat.json` (sin distinguir
/// mayúsculas en el sufijo).
fn es_ruta_physmat(ruta: &std::path::Path) -> bool {
    ruta.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(glass_core::physics_material::es_physmat)
}

#[cfg(test)]
mod tests_aviso_dotnet {
    use super::*;

    #[test]
    fn aviso_suprimido_no_se_muestra() {
        let mut layout = EditorDockingLayout::new();
        layout.aviso_dotnet_suprimido = true;
        layout.mostrar_aviso_dotnet(AvisoBanner {
            titulo: "Prueba".to_string(),
            cuerpo: "Cuerpo de prueba".to_string(),
        });
        assert!(layout.aviso_dotnet.is_none());
    }

    #[test]
    fn aviso_sin_supresion_se_muestra() {
        let mut layout = EditorDockingLayout::new();
        layout.aviso_dotnet_suprimido = false;
        layout.mostrar_aviso_dotnet(AvisoBanner {
            titulo: "Prueba".to_string(),
            cuerpo: "Cuerpo de prueba".to_string(),
        });
        assert!(layout.aviso_dotnet.is_some());
    }
}

fn es_ruta_material(ruta: &std::path::Path) -> bool {
    ruta.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".material.json"))
}

/// Los atajos de escena (deshacer/rehacer) mandan salvo que un campo de
/// texto esté editando o la herramienta de malla tenga el control.
pub fn atajos_escena_activos(texto_editando: bool, malla_manda: bool) -> bool {
    !texto_editando && !malla_manda
}

/// Nivel de un mensaje de estado del editor para la consola: solo
/// ERROR y WARN llegan a la Consola (como Unity); el INFO de las
/// acciones normales se queda en la banda de estado transitoria.
pub fn clasificar_status(msg: &str) -> &'static str {
    const ERRORES: [&str; 8] = [
        "❌",
        "No se pudo",
        "No se pudieron",
        "bloqueado",
        "ERROR",
        "inválida",
        "No se encontró",
        "Fallo en",
    ];
    if ERRORES.iter().any(|m| {
        if *m == "bloqueado" {
            msg.starts_with(m) || msg.contains(" bloqueado")
        } else {
            msg.contains(m)
        }
    }) {
        return "ERROR";
    }
    const AVISOS: [&str; 5] = [
        "⚠",
        "no tiene archivo",
        "ya no existe",
        "No hay proyecto",
        "sin guardar",
    ];
    if AVISOS.iter().any(|m| msg.contains(m)) {
        return "WARN";
    }
    "INFO"
}

#[cfg(test)]
mod tests_status {
    use super::clasificar_status;

    #[test]
    fn acciones_normales_son_info_y_no_van_a_consola() {
        for msg in [
            "Escena guardada en assets/scenes/Nivel.scene.json",
            "Prefab instanciado: Enemigo (entidad 7)",
            "↩ Deshecho",
            "Nueva escena inicializada",
            "✅ C# Scripts recompilados exitosamente (0 errores)",
            "Assets actualizados",
            "Ruta de la escena copiada al portapapeles",
            "Objeto desbloqueado",
        ] {
            assert_eq!(clasificar_status(msg), "INFO", "{msg}");
        }
    }

    #[test]
    fn errores_van_a_consola() {
        for msg in [
            "No se pudo guardar la escena: permiso denegado",
            "❌ Fallo en compilación C#",
            "SceneState bloqueado; no se guardó nada",
            "Ruta de escena inválida: ../fuera",
            "No se encontró el asset del prefab: Enemigo",
            "Input Manager: ERROR guardando ejes",
        ] {
            assert_eq!(clasificar_status(msg), "ERROR", "{msg}");
        }
    }

    #[test]
    fn avisos_van_a_consola_como_warn() {
        assert_eq!(
            clasificar_status("La escena aún no tiene archivo (guárdala primero)"),
            "WARN"
        );
        assert_eq!(
            clasificar_status("La raíz del prefab ya no existe: se salió del modo de edición"),
            "WARN"
        );
    }
}

#[cfg(test)]
mod tests_atajos {
    use super::*;

    #[test]
    fn atajos_activos_sin_texto_ni_malla() {
        assert!(atajos_escena_activos(false, false));
    }

    #[test]
    fn atajos_bloqueados_con_texto_editando() {
        assert!(!atajos_escena_activos(true, false));
    }

    #[test]
    fn atajos_bloqueados_con_malla_al_mando() {
        assert!(!atajos_escena_activos(false, true));
    }

    #[test]
    fn atajos_bloqueados_con_ambos() {
        assert!(!atajos_escena_activos(true, true));
    }
}

#[cfg(test)]
mod tests_maximizar {
    use super::*;

    #[test]
    fn hoja_bajo_cursor_encuentra_la_hoja() {
        let mut estado = DockState::new(vec![EditorTab::SceneView, EditorTab::GameView]);
        estado.main_surface_mut().split_right(
            NodeIndex::root(),
            0.5,
            vec![EditorTab::Hierarchy],
        );
        estado[NodePath::MAIN_ROOT.left_node()].set_rect(egui::Rect::from_min_size(
            egui::Pos2::new(0.0, 0.0),
            egui::Vec2::new(640.0, 720.0),
        ));
        estado[NodePath::MAIN_ROOT.right_node()].set_rect(egui::Rect::from_min_size(
            egui::Pos2::new(640.0, 0.0),
            egui::Vec2::new(640.0, 720.0),
        ));

        let (_, pestanas, activa) = hoja_bajo_cursor(&estado, egui::Pos2::new(700.0, 100.0))
            .expect("debe encontrar la hoja derecha");
        assert_eq!(pestanas, vec![EditorTab::Hierarchy]);
        assert_eq!(activa, TabIndex(0));
        assert!(hoja_bajo_cursor(&estado, egui::Pos2::new(2000.0, 2000.0)).is_none());
    }

    #[test]
    fn estado_maximizado_respeta_la_activa() {
        let estado = estado_maximizado(
            vec![
                EditorTab::SceneView,
                EditorTab::GameView,
                EditorTab::Console,
            ],
            TabIndex(2),
        );
        let mut hojas = estado.iter_leaves();
        let (_, hoja) = hojas.next().expect("debe haber una hoja");
        assert!(hojas.next().is_none());
        assert_eq!(
            hoja.tabs,
            vec![
                EditorTab::SceneView,
                EditorTab::GameView,
                EditorTab::Console
            ]
        );
        assert_eq!(hoja.active, TabIndex(2));
    }

    #[test]
    fn game_flotante_se_reacopla_y_acoplado_no_se_toca() {
        let mut estado = DockState::new(vec![EditorTab::SceneView, EditorTab::GameView]);
        assert!(!reacoplar_game_si_flotante(&mut estado));
        let path = estado.find_tab(&EditorTab::GameView).unwrap();
        estado.detach_tab(
            path,
            egui::Rect::from_min_size(egui::Pos2::new(10.0, 10.0), egui::Vec2::new(320.0, 240.0)),
        );
        assert!(!estado.find_tab(&EditorTab::GameView).unwrap().surface.is_main());
        assert!(reacoplar_game_si_flotante(&mut estado));
        assert!(estado.find_tab(&EditorTab::GameView).unwrap().surface.is_main());
    }

    #[test]
    fn estado_maximizado_una_sola_pestaña() {
        let estado = estado_maximizado(vec![EditorTab::Inspector], TabIndex(0));
        let mut hojas = estado.iter_leaves();
        let (_, hoja) = hojas.next().expect("debe haber una hoja");
        assert!(hojas.next().is_none());
        assert_eq!(hoja.tabs, vec![EditorTab::Inspector]);
        assert_eq!(hoja.active, TabIndex(0));
    }

#[cfg(test)]
mod tests_divisores {
    use super::*;

    #[test]
    fn estilo_dock_agarrador_ancho() {
        let estilo = estilo_dock(&egui::Style::default());
        assert_eq!(estilo.separator.extra_interact_width, ANCHO_AGARRE_DIVISOR);
        assert_eq!(estilo.separator.width, 1.0);
    }

    #[test]
    fn estilo_dock_mas_ancho_que_el_defecto() {
        assert!(
            ANCHO_AGARRE_DIVISOR
                > egui_dock::Style::default()
                    .separator
                    .extra_interact_width
        );
    }
}
}