//! Editor visual del grafo de shaders (primera versión).
//!
//! Lienzo con los nodos del grafo como cajas que se arrastran, las aristas
//! como líneas, y un inspector lateral para editar las propiedades del nodo
//! seleccionado y cablear sus entradas con desplegables o arrastrando
//! desde un puerto de salida a uno de entrada (o al vacío, que abre un
//! menú de creación filtrado por tipo). Guardar escribe
//! el JSON del grafo en `assets/shader_graphs/` y Compilar valida el grafo
//! con el compilador de `glass_core::shader_graph` y muestra el GLSL.
//!
//! Para usar un grafo como material: generar su `.spv` con la herramienta
//! del proyecto (`graph_<nombre>.frag.spv` en `assets/shaders/`) y poner
//! `shader = "graph:<nombre>"` en el MeshData de la entidad.

use egui::{Color32, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use glass_core::shader_graph::{
    ArtisticBlendMode, ComparisonOp, GlslType, GraphEdge, GraphGroup, GraphKeyword, GraphNode,
    GraphNote, GraphWarning, InteractionComponent, KeywordKind, NodeKind, PositionAxis,
    PositionSpace, PropertyDef, PropertyKind, PropertyValue, ShaderGraph,
};
use glass_core::globals::{validate_user_global_name, GlobalDecl, GlobalType};

const NODE_W: f32 = 150.0;
const CANVAS_W: f32 = 1500.0;
const CANVAS_H: f32 = 950.0;
/// Tamaño fijo de una nota en el lienzo (R5-D3).
const NOTE_W: f32 = 200.0;
const NOTE_H: f32 = 80.0;
/// Ancho mínimo de un grupo al redimensionarlo (R5-D3).
const GROUP_MIN_W: f32 = 80.0;
/// Alto mínimo de un grupo al redimensionarlo (R5-D3).
const GROUP_MIN_H: f32 = 60.0;

/// Menú abierto al soltar un cable sobre el lienzo vacío: crear un nodo
/// compatible con el tipo arrastrado y conectarlo.
struct WireMenu {
    graph: usize,
    from_node: u32,
    tipo: GlslType,
    screen_pos: Pos2,
    spawn: [f32; 2],
}

/// Estado de la vista previa 3D del grafo actual (R5-C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewStatus {
    SinGrafo,
    SinSpv,
    Desactualizado,
    Listo,
    SinCompilador,
}

/// Tope de pasos del historial del grafo. Mismo valor que
/// `undo::MAX_PASOS` (64), declarado aparte a propósito: el historial de
/// escenas no se importa ni se acopla.
const MAX_PASOS_GRAFO: usize = 64;

/// Historial de deshacer/rehacer del editor de grafos por instantáneas
/// del JSON del grafo (`to_json` / `from_json`). El mecanismo es genérico
/// (empuja y restaura un `String` opaco), así que D3 (grupos/notas) lo
/// reutiliza tal cual, y se prueba sin egui y sin construir el panel.
#[derive(Default)]
struct GraphUndoHistory {
    deshacer: Vec<String>,
    rehacer: Vec<String>,
}

impl GraphUndoHistory {
    /// Guarda el JSON del grafo ACTUAL. Se llama ANTES de cada mutación
    /// discreta. Limpia la pila de rehacer: mutar invalida el futuro.
    fn push(&mut self, json_actual: String) {
        self.deshacer.push(json_actual);
        if self.deshacer.len() > MAX_PASOS_GRAFO {
            self.deshacer.remove(0); // descarta el paso más antiguo
        }
        self.rehacer.clear();
    }

    /// Deshace: devuelve el grafo anterior y guarda `json_actual` en rehacer.
    /// Si la pila está vacía o el JSON guardado no decodifica, no cambia nada
    /// y devuelve `None` (el paso vuelve a su sitio).
    fn undo(&mut self, json_actual: String) -> Option<ShaderGraph> {
        let json_previo = self.deshacer.pop()?;
        match ShaderGraph::from_json(&json_previo) {
            Ok(g) => {
                self.rehacer.push(json_actual);
                Some(g)
            }
            Err(_) => {
                self.deshacer.push(json_previo);
                None
            }
        }
    }

    /// Rehace: simétrico a `undo`.
    fn redo(&mut self, json_actual: String) -> Option<ShaderGraph> {
        let json_siguiente = self.rehacer.pop()?;
        match ShaderGraph::from_json(&json_siguiente) {
            Ok(g) => {
                self.deshacer.push(json_actual);
                Some(g)
            }
            Err(_) => {
                self.rehacer.push(json_siguiente);
                None
            }
        }
    }

    /// Vacía ambas pilas. El grafo actual queda como base limpia.
    fn reset(&mut self) {
        self.deshacer.clear();
        self.rehacer.clear();
    }

    fn can_undo(&self) -> bool {
        !self.deshacer.is_empty()
    }

    fn can_redo(&self) -> bool {
        !self.rehacer.is_empty()
    }

    #[cfg(test)]
    fn pasos(&self) -> usize {
        self.deshacer.len()
    }
}

/// Si el nodo seleccionado ya no existe tras un paso, la selección queda
/// en `None`. `selected` guarda el ID del nodo (no su índice).
fn validar_seleccion(seleccion: &mut Option<u32>, g: &ShaderGraph) {
    if let Some(id) = *seleccion {
        if !g.nodes.iter().any(|n| n.id == id) {
            *seleccion = None;
        }
    }
}

/// Valida la selección de grupo/nota tras un undo/redo (R5-D3): limpia
/// los índices que ya no existen en el grafo restaurado.
fn validar_seleccion_presentacion(
    grupo: &mut Option<usize>,
    nota: &mut Option<usize>,
    g: &ShaderGraph,
) {
    if let Some(i) = *grupo {
        if i >= g.groups.len() {
            *grupo = None;
        }
    }
    if let Some(i) = *nota {
        if i >= g.notes.len() {
            *nota = None;
        }
    }
}

pub struct ShaderGraphEditorPanel {
    graphs: Vec<ShaderGraph>,
    current: usize,
    selected: Option<u32>,
    status: Option<String>,
    glsl_preview: String,
    loaded: bool,
    /// Cable en curso: (nodo origen, tipo de su salida).
    wire_drag: Option<(u32, GlslType)>,
    /// Texto del buscador del menú de creación.
    node_search: String,
    wire_menu: Option<WireMenu>,
    /// Blackboard (R5-B): índice de la propiedad seleccionada en
    /// `graph.properties`, o `None` si no hay selección.
    bb_sel_prop: Option<usize>,
    /// Blackboard (R5-B): índice de la keyword seleccionada en
    /// `graph.keywords`.
    bb_sel_kw: Option<usize>,
    /// Blackboard (R5-B): nombre tecleado para la propiedad nueva.
    bb_new_prop_name: String,
    /// Blackboard (R5-B): índice del tipo de la propiedad nueva en
    /// `BB_PROP_KINDS` (Float, Color, Vec2, Vec3, Vec4, Texture2D).
    bb_new_prop_kind: usize,
    /// Blackboard (R6-B): índice del global seleccionado en
    /// `graph.globals`, o `None` si no hay selección.
    bb_sel_global: Option<usize>,
    /// Blackboard (R6-B): nombre tecleado para el global nuevo.
    bb_new_global_name: String,
    /// Blackboard (R6-B): índice del tipo del global nuevo en
    /// `BB_GLOBAL_KINDS` (Float, Vec3, Vec4, Color).
    bb_new_global_kind: usize,
    /// Blackboard (R5-B): referencia tecleada para la keyword nueva.
    bb_new_kw_ref: String,
    /// Blackboard (R5-B): `true` = keyword booleana; `false` = enum.
    bb_new_kw_bool: bool,
    /// Blackboard (R5-B): valores de la keyword enum nueva, separados
    /// por comas.
    bb_new_kw_values: String,
    /// Vista previa (R5-C): hay que re-renderizar la textura.
    preview_dirty: bool,
    /// Vista previa (R5-C): C2 debe regenerar el `.spv`.
    preview_regen_requested: bool,
    /// Vista previa (R5-C): última edición, para el debounce.
    preview_last_edit: Option<std::time::Instant>,
    /// Vista previa (R5-C): hash la última vez que se pidió regenerar.
    preview_last_hash: u64,
    /// Vista previa (R5-C): estado mostrado bajo la imagen.
    preview_status: PreviewStatus,
    /// Vista previa (R9, G4): último error de compilación del debounce,
    /// para mostrarlo bajo el estado en vez de descartarlo.
    preview_last_error: Option<String>,
    /// Vista previa (R9, G4): guarda contra recompilar en bucle un grafo
    /// que ya falló (solo se reintenta si cambia su huella).
    regen_gate: RegenGate,
    /// Historial propio del grafo (R5-D2). No depende de ningún campo del modelo.
    historial: GraphUndoHistory,
    /// `true` mientras hay un arrastre de nodo en curso con su paso ya
    /// empujado. Evita un `push()` por frame (el arrastre muta `position` cada frame).
    arrastre_con_historial: bool,
    /// Sesión de edición continua en el editor de propiedades (un
    /// DragValue o el selector de color emiten `changed()` cada frame
    /// mientras se arrastra): un solo paso por sesión, no uno por frame.
    edicion_valor_prop_activa: bool,
    /// Igual que el anterior, para la edición de parámetros del Inspector.
    edicion_inspector_activa: bool,
    /// Índice en `graph.groups` del grupo seleccionado (R5-D3).
    selected_group: Option<usize>,
    /// Índice en `graph.notes` de la nota seleccionada (R5-D3).
    selected_note: Option<usize>,
    /// Sesión de arrastre de grupo/nota/asa: un solo `hist_push()` por
    /// sesión (R5-D3), mismo patrón que `arrastre_con_historial`.
    arrastre_presentacion_con_historial: bool,
    /// Sesión de edición de título/texto de grupo o nota: un solo
    /// `hist_push()` por sesión (R5-D3).
    edicion_presentacion_activa: bool,
}

impl Default for ShaderGraphEditorPanel {
    fn default() -> Self {
        Self::new()
    }
}

fn kind_label(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Color { .. } => "🎨 Color",
        NodeKind::Property { .. } => "🎛 Propiedad",
        NodeKind::TextureSample { .. } => "🖼 Textura",
        NodeKind::MainLightDirection => "☀ Dirección luz",
        NodeKind::MainLightColor => "☀ Color luz",
        NodeKind::PointLightPosition { .. } => "💡 Posición puntual",
        NodeKind::PointLightColor { .. } => "💡 Color puntual",
        NodeKind::Float { .. } => "🔢 Float",
        NodeKind::Time => "⏱ Tiempo",
        NodeKind::Global { .. } => "🌐 Global",
        NodeKind::Uv => "🌐 UV",
        NodeKind::Normal => "📐 Normal",
        NodeKind::Add => "➕ Sumar",
        NodeKind::Multiply => "✖ Multiplicar",
        NodeKind::Mix => "🎚 Mezclar",
        NodeKind::Sine => "〰 Seno",
        NodeKind::Abs => "Abs",
        NodeKind::OneMinus => "1 − x",
        NodeKind::Smoothstep { .. } => "Smoothstep",
        NodeKind::RadialUv { .. } => "⭕ Radial UV",
        NodeKind::Fresnel { .. } => "✨ Fresnel",
        NodeKind::Output => "🖥 Salida",
        NodeKind::Position { .. } => "📍 Posición (vértices)",
        NodeKind::VertexOutput => "🚀 Salida de vértices",
        NodeKind::MasterVertex { .. } => "🧱 Vértices (Master)",
        NodeKind::MasterFragment { .. } => "🧱 Fragmentos (Master)",
        NodeKind::InteractionPoint { .. } => "🎯 Punto de interacción",
        NodeKind::ValueNoise { .. } => "🔊 Ruido de valor",
        NodeKind::GradientNoise { .. } => "🌊 Ruido gradiente",
        NodeKind::FbmNoise { .. } => "☁ Ruido FBM",
        NodeKind::Subtract => "➖ Restar",
        NodeKind::Divide => "➗ Dividir",
        NodeKind::ChannelR => "🔴 Canal R",
        NodeKind::ChannelG => "🟢 Canal G",
        NodeKind::ChannelB => "🔵 Canal B",
        NodeKind::ChannelA => "⚪ Canal A",
        NodeKind::Combine => "🧩 Combinar RGBA",
        NodeKind::Dot => "· Producto escalar",
        NodeKind::Length => "📏 Longitud",
        NodeKind::Distance => "↔ Distancia",
        NodeKind::Normalize => "🧭 Normalizar",
        NodeKind::Clamp { .. } => "✂ Limitar (Clamp)",
        NodeKind::Power { .. } => "⬆ Potencia",
        NodeKind::ToonBands { .. } => "🔲 Bandas toon",
        NodeKind::Step { .. } => "🪜 Escalón (Step)",
        NodeKind::Modulo => "% Módulo",
        NodeKind::KeywordSwitch { .. } => "🔀 Interruptor (keyword)",
        NodeKind::SubGraph { .. } => "📦 Subgrafo",
        NodeKind::SubGraphInput { .. } => "📥 Entrada de subgrafo",
        NodeKind::SubGraphOutput => "📤 Salida de subgrafo",
        NodeKind::TilingAndOffset { .. } => "🔲 Tiling y offset",
        NodeKind::Rotate { .. } => "🔄 Rotar UV",
        NodeKind::Polar { .. } => "🎯 Coordenadas polares",
        NodeKind::Flipbook { .. } => "🎞 Flipbook",
        NodeKind::Triplanar { .. } => "🧊 Triplanar",
        NodeKind::Parallax { .. } => "🏔 Parallax",
        NodeKind::Swizzle { .. } => "🔀 Swizzle",
        NodeKind::Append => "➕ Añadir canales",
        NodeKind::Remap { .. } => "📐 Remap",
        NodeKind::Min => "⬇ Mínimo",
        NodeKind::Max => "⬆ Máximo",
        NodeKind::Cross => "✖ Producto vectorial",
        NodeKind::Reflect => "🪞 Reflejar",
        NodeKind::Branch => "🔀 Rama (Branch)",
        NodeKind::Comparison { .. } => "⚖ Comparar",
        NodeKind::Blend { .. } => "🎭 Mezclar (Blend)",
        NodeKind::HueSaturationContrast { .. } => "🌈 Matiz/Saturación/Contraste",
        NodeKind::Invert => "🔁 Invertir",
        NodeKind::ColorMask { .. } => "🎚 Máscara de canales",
        NodeKind::Dither { .. } => "🔳 Dither",
        NodeKind::NormalStrength { .. } => "💪 Fuerza de normal",
        NodeKind::NormalBlend => "🧭 Mezclar normales",
        NodeKind::NormalFromHeight { .. } => "⛰ Normal desde altura",
        NodeKind::ViewDirection => "👁 Dirección de vista",
        NodeKind::ScreenPosition => "🖥 Posición de pantalla",
        NodeKind::VertexColor => "🎨 Color de vértice",
        NodeKind::Camera => "📷 Cámara",
        NodeKind::Object => "📦 Objeto",
        NodeKind::SceneColor => "🌅 Color de escena",
        NodeKind::SceneDepth => "🌑 Profundidad de escena",
        NodeKind::SampleGradient { .. } => "🌈 Muestrear gradiente",
        NodeKind::IsFrontFace => "🔺 Es cara frontal",
        NodeKind::CustomFunction { .. } => "🧩 Función personalizada",
    }
}

/// Entradas cableables de cada nodo (espejo del compilador de glass_core).
fn kind_inputs(kind: &NodeKind) -> &'static [&'static str] {
    match kind {
        NodeKind::Add | NodeKind::Multiply => &["a", "b"],
        NodeKind::Mix => &["a", "b", "t"],
        NodeKind::Sine | NodeKind::Abs | NodeKind::OneMinus | NodeKind::Smoothstep { .. } => &["x"],
        NodeKind::Output => &["color"],
        NodeKind::ValueNoise { .. } | NodeKind::GradientNoise { .. } | NodeKind::FbmNoise { .. } => &["uv"],
        NodeKind::Subtract | NodeKind::Divide | NodeKind::Dot | NodeKind::Distance => &["a", "b"],
        NodeKind::ChannelR | NodeKind::ChannelG | NodeKind::ChannelB | NodeKind::ChannelA => &["x"],
        NodeKind::Combine => &["r", "g", "b", "a"],
        NodeKind::Length | NodeKind::Normalize | NodeKind::Clamp { .. } | NodeKind::Power { .. } | NodeKind::Step { .. } | NodeKind::ToonBands { .. } => &["x"],
        NodeKind::Modulo => &["x", "y"],
        NodeKind::VertexOutput => &["offset"],
        NodeKind::TilingAndOffset { .. } => &["uv"],
        NodeKind::Rotate { .. } => &["uv", "angle"],
        NodeKind::Polar { .. } => &["uv"],
        NodeKind::Flipbook { .. } => &["uv", "frame"],
        NodeKind::Triplanar { .. } => &["position", "normal"],
        NodeKind::Parallax { .. } => &["uv", "height", "view_dir"],
        NodeKind::Swizzle { .. } => &["x"],
        NodeKind::Append => &["a", "b"],
        NodeKind::Remap { .. } => &["x"],
        NodeKind::Min | NodeKind::Max | NodeKind::Cross => &["a", "b"],
        NodeKind::Reflect => &["incident", "normal"],
        NodeKind::Branch => &["predicate", "on_true", "on_false"],
        NodeKind::Comparison { .. } => &["a", "b"],
        NodeKind::Blend { .. } => &["a", "b"],
        NodeKind::HueSaturationContrast { .. }
        | NodeKind::Invert
        | NodeKind::ColorMask { .. }
        | NodeKind::Dither { .. } => &["x"],
        NodeKind::NormalStrength { .. } => &["normal"],
        NodeKind::NormalBlend => &["a", "b"],
        NodeKind::NormalFromHeight { .. } => &["height"],
        NodeKind::SampleGradient { .. } => &["t"],
        // CustomFunction: sus puertos los declara el autor en el propio nodo
        // (dependen del documento del grafo), así que no se pueden listar de
        // forma estática; el panel los edita a partir del campo `inputs`.
        NodeKind::CustomFunction { .. } => &[],
        _ => &[],
    }
}

// ─── Puertos por tipo de nodo ───────────────────────────────────────────────

/// Entradas (nombre, tipo) y tipo de salida (`None` = sumidero) de cada nodo.
pub(crate) fn kind_ports(kind: &NodeKind) -> (Vec<(&'static str, GlslType)>, Option<GlslType>) {
    use GlslType::{Float, Vec2, Vec3, Vec4};

    match kind {
        // ── Aritmética vectorial ────────────────────────────────────────────
        NodeKind::Add
        | NodeKind::Subtract
        | NodeKind::Multiply
        | NodeKind::Divide
        | NodeKind::Min
        | NodeKind::Max
        | NodeKind::Blend { .. }
        | NodeKind::Append => (vec![("a", Vec4), ("b", Vec4)], Some(Vec4)),
        NodeKind::Mix => (
            vec![("a", Vec4), ("b", Vec4), ("t", Float)],
            Some(Vec4),
        ),

        // ── Escalares ───────────────────────────────────────────────────────
        NodeKind::Sine
        | NodeKind::Abs
        | NodeKind::OneMinus
        | NodeKind::Smoothstep { .. }
        | NodeKind::Clamp { .. }
        | NodeKind::Power { .. }
        | NodeKind::Step { .. }
        | NodeKind::Remap { .. }
        | NodeKind::ToonBands { .. } => (vec![("x", Float)], Some(Float)),
        NodeKind::Modulo => (vec![("x", Float), ("y", Float)], Some(Float)),
        NodeKind::Comparison { .. } => (vec![("a", Float), ("b", Float)], Some(Float)),
        NodeKind::SampleGradient { .. } => (vec![("t", Float)], Some(Vec4)),
        NodeKind::NormalFromHeight { .. } => (vec![("height", Float)], Some(Vec3)),

        // ── Canales / color ─────────────────────────────────────────────────
        NodeKind::ChannelR
        | NodeKind::ChannelG
        | NodeKind::ChannelB
        | NodeKind::ChannelA => (vec![("x", Vec4)], Some(Float)),
        NodeKind::Combine => (
            vec![("r", Float), ("g", Float), ("b", Float), ("a", Float)],
            Some(Vec4),
        ),
        NodeKind::Swizzle { .. }
        | NodeKind::ColorMask { .. }
        | NodeKind::Dither { .. }
        | NodeKind::Invert
        | NodeKind::HueSaturationContrast { .. } => (vec![("x", Vec4)], Some(Vec4)),

        // ── Vectores 3D ─────────────────────────────────────────────────────
        NodeKind::Dot => (vec![("a", Vec3), ("b", Vec3)], Some(Float)),
        NodeKind::Length => (vec![("x", Vec3)], Some(Float)),
        NodeKind::Distance => (vec![("a", Vec3), ("b", Vec3)], Some(Float)),
        NodeKind::Normalize => (vec![("x", Vec3)], Some(Vec3)),
        NodeKind::Cross => (vec![("a", Vec3), ("b", Vec3)], Some(Vec3)),
        NodeKind::Reflect => (vec![("incident", Vec3), ("normal", Vec3)], Some(Vec3)),
        NodeKind::NormalStrength { .. } => (vec![("normal", Vec3)], Some(Vec3)),
        NodeKind::NormalBlend => (vec![("a", Vec3), ("b", Vec3)], Some(Vec3)),

        // ── UV / ruido ──────────────────────────────────────────────────────
        NodeKind::Uv => (vec![], Some(Vec2)),
        NodeKind::TilingAndOffset { .. } => (vec![("uv", Vec2)], Some(Vec2)),
        NodeKind::Rotate { .. } => (vec![("uv", Vec2), ("angle", Float)], Some(Vec2)),
        NodeKind::Polar { .. } => (vec![("uv", Vec2)], Some(Vec2)),
        NodeKind::Flipbook { .. } => (vec![("uv", Vec2), ("frame", Float)], Some(Vec2)),
        NodeKind::Triplanar { .. } => (
            vec![("position", Vec3), ("normal", Vec3)],
            Some(Vec4),
        ),
        NodeKind::Parallax { .. } => (
            vec![("uv", Vec2), ("height", Float), ("view_dir", Vec3)],
            Some(Vec2),
        ),
        NodeKind::ValueNoise { .. }
        | NodeKind::GradientNoise { .. }
        | NodeKind::FbmNoise { .. } => (vec![("uv", Vec2)], Some(Float)),
        NodeKind::RadialUv { .. } => (vec![], Some(Float)),
        NodeKind::Fresnel { .. } => (vec![], Some(Float)),

        // ── Constantes / fuentes sin entradas ───────────────────────────────
        NodeKind::Color { .. } => (vec![], Some(Vec4)),
        NodeKind::Float { value: 1.0 } => (vec![], Some(Float)),
        NodeKind::Time => (vec![], Some(Float)),
        NodeKind::Normal => (vec![], Some(Vec3)),
        NodeKind::VertexColor => (vec![], Some(Vec4)),
        NodeKind::TextureSample { .. } => (vec![], Some(Vec4)),
        NodeKind::SceneColor => (vec![], Some(Vec4)),
        NodeKind::SceneDepth => (vec![], Some(Float)),
        NodeKind::ViewDirection => (vec![], Some(Vec3)),
        NodeKind::ScreenPosition => (vec![], Some(Vec4)),
        NodeKind::Camera => (vec![], Some(Vec4)),
        NodeKind::Object => (vec![], Some(Vec4)),
        NodeKind::IsFrontFace => (vec![], Some(Float)),
        NodeKind::MainLightDirection => (vec![], Some(Vec3)),
        NodeKind::MainLightColor => (vec![], Some(Vec4)),
        NodeKind::PointLightPosition { .. } => (vec![], Some(Vec3)),
        NodeKind::PointLightColor { .. } => (vec![], Some(Vec4)),

        // ── Control de flujo ────────────────────────────────────────────────
        NodeKind::Branch => (
            vec![("predicate", Float), ("on_true", Vec4), ("on_false", Vec4)],
            Some(Vec4),
        ),
        NodeKind::KeywordSwitch { .. } => {
            (vec![("on_true", Vec4), ("on_false", Vec4)], Some(Vec4))
        }

        // ── Nodos con salida dinámica ───────────────────────────────────────
        NodeKind::Position { axis, .. } => {
            let out = match axis {
                PositionAxis::All => Vec3,
                _ => Float,
            };
            (vec![], Some(out))
        }
        NodeKind::InteractionPoint { component, .. } => {
            let out = match component {
                InteractionComponent::All => Vec4,
                _ => Float,
            };
            (vec![], Some(out))
        }
        NodeKind::Property { .. } => (vec![], Some(Vec4)),
        NodeKind::CustomFunction { .. } => (vec![], Some(Float)),

        // ── Subgrafos ───────────────────────────────────────────────────────
        NodeKind::SubGraph { .. }
        | NodeKind::SubGraphInput { .. }
        | NodeKind::SubGraphOutput => (vec![], None),

        // ── Sumideros ───────────────────────────────────────────────────────
        NodeKind::Output => (vec![("color", Vec4)], None),
        NodeKind::VertexOutput => (vec![("offset", Vec3)], None),
        NodeKind::MasterVertex { .. } => (
            vec![("position", Vec3), ("normal", Vec3), ("tangent", Vec3)],
            None,
        ),
        NodeKind::MasterFragment { .. } => (
            vec![
                ("base_color", Vec3),
                ("normal", Vec3),
                ("metallic", Float),
                ("smoothness", Float),
                ("emission", Vec3),
                ("ambient_occlusion", Float),
                ("alpha", Float),
                ("alpha_clip_threshold", Float),
            ],
            None,
        ),

        // ── Red de seguridad ────────────────────────────────────────────────
        _ => (vec![], Some(Float)),
    }
}

/// Altura en píxeles de la caja de un nodo, según su número de entradas.
pub(crate) fn node_height(kind: &NodeKind) -> f32 {
    46.0_f32.max(30.0 + 16.0 * kind_ports(kind).0.len() as f32)
}

/// Color RGBA 0..1 del modelo -> Color32 con el alfa escalado por `alfa` (R5-D3).
fn color_con_alfa(c: [f32; 4], alfa: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[3].clamp(0.0, 1.0) * alfa.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Rect del grupo en coords de lienzo, o `None` si el índice no existe (R5-D3).
fn grupo_rect(g: &ShaderGraph, grupo: usize) -> Option<[f32; 4]> {
    g.groups.get(grupo).map(|gr| gr.rect)
}

/// Mueve el rect del grupo y las `position` de sus miembros (clamp >= 0).
/// El rect se mueve aunque el grupo no tenga miembros (R5-D3).
fn mover_grupo_con_miembros(g: &mut ShaderGraph, grupo: usize, delta: [f32; 2]) {
    let Some(gr) = g.groups.get(grupo) else {
        return;
    };
    let rect = gr.rect;
    let miembros: Vec<u32> = gr.nodes.clone();

    let gr = &mut g.groups[grupo];
    gr.rect[0] = (rect[0] + delta[0]).max(0.0);
    gr.rect[1] = (rect[1] + delta[1]).max(0.0);

    for id in miembros {
        if let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) {
            n.position[0] = (n.position[0] + delta[0]).max(0.0);
            n.position[1] = (n.position[1] + delta[1]).max(0.0);
        }
    }
}

/// Redimensiona el grupo con mínimo 80x60. Sin efecto si el índice no existe (R5-D3).
fn redimensionar_grupo(g: &mut ShaderGraph, grupo: usize, delta: [f32; 2]) {
    let Some(gr) = g.groups.get_mut(grupo) else {
        return;
    };
    gr.rect[2] = (gr.rect[2] + delta[0]).max(GROUP_MIN_W);
    gr.rect[3] = (gr.rect[3] + delta[1]).max(GROUP_MIN_H);
}

/// Acciones recogidas en el canvas durante un frame (se aplican tras
/// soltar el préstamo de `self.graphs`) (R5-D3).
#[derive(Default)]
struct AccionesPresentacion {
    seleccion_grupo: Option<usize>,
    seleccion_nota: Option<usize>,
    mover_grupo: Option<(usize, Vec2)>,
    redimensionar_grupo: Option<(usize, Vec2)>,
    mover_nota: Option<(usize, Vec2)>,
    /// Hay un arrastre de presentación ACTIVO (barra, asa o nota), aunque
    /// este frame no haya delta (el puntero se detuvo a mitad del arrastre).
    /// El historial se consolida por sesión de arrastre, no por delta: si
    /// se calculara con los deltas, un arrastre con pausas se partiría en
    /// varios pasos y un solo Deshacer no lo desharía entero (R5-D3).
    arrastrando: bool,
}

/// Nombre válido de propiedad de grafo: identificador Rust/GLSL
/// (`[A-Za-z_][A-Za-z0-9_]*`, no vacío). Lo usa el blackboard (R5-B).
pub(crate) fn valid_property_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Valor por defecto canónico de una propiedad según su tipo (R5-B).
pub(crate) fn default_value_for(kind: PropertyKind) -> PropertyValue {
    match kind {
        PropertyKind::Float => PropertyValue::Float(0.0),
        PropertyKind::Color => PropertyValue::Color([0.0, 0.0, 0.0, 1.0]),
        PropertyKind::Vec2 => PropertyValue::Vec2([0.0, 0.0]),
        PropertyKind::Vec3 => PropertyValue::Vec3([0.0, 0.0, 0.0]),
        PropertyKind::Vec4 => PropertyValue::Vec4([0.0, 0.0, 0.0, 0.0]),
        PropertyKind::Texture2D => PropertyValue::Texture(String::new()),
        PropertyKind::Bool => PropertyValue::Bool(false),
    }
}

/// Renombra una propiedad y todos los nodos `NodeKind::Property` que la referenciaban.
fn rename_property(graph: &mut ShaderGraph, old: &str, new: &str) {
    if old == new {
        return;
    }
    for prop in graph.properties.iter_mut() {
        if prop.name == old {
            prop.name = new.to_string();
        }
    }
    for node in graph.nodes.iter_mut() {
        if let NodeKind::Property { name } = &mut node.kind {
            if name.as_str() == old {
                *name = new.to_string();
            }
        }
    }
}

/// Renombra un global y todos los nodos `NodeKind::Global` que lo
/// referenciaban (espejo de `rename_property`).
fn rename_global(graph: &mut ShaderGraph, old: &str, new: &str) {
    if old == new {
        return;
    }
    for decl in graph.globals.iter_mut() {
        if decl.name == old {
            decl.name = new.to_string();
        }
    }
    for node in graph.nodes.iter_mut() {
        if let NodeKind::Global { name } = &mut node.kind {
            if name.as_str() == old {
                *name = new.to_string();
            }
        }
    }
}

const BB_PROP_KINDS: [PropertyKind; 6] = [
    PropertyKind::Float,
    PropertyKind::Color,
    PropertyKind::Vec2,
    PropertyKind::Vec3,
    PropertyKind::Vec4,
    PropertyKind::Texture2D,
];

/// Tipos ofrecidos al declarar un global nuevo en el blackboard (R6-B):
/// solo los legibles como valor; `Texture` queda fuera hasta R6-A2.
const BB_GLOBAL_KINDS: [GlobalType; 4] = [
    GlobalType::Float,
    GlobalType::Vec3,
    GlobalType::Vec4,
    GlobalType::Color,
];

fn bb_kind_label(k: PropertyKind) -> &'static str {
    match k {
        PropertyKind::Float => "float",
        PropertyKind::Color => "color",
        PropertyKind::Vec2 => "vec2",
        PropertyKind::Vec3 => "vec3",
        PropertyKind::Vec4 => "vec4",
        PropertyKind::Texture2D => "textura",
        PropertyKind::Bool => "bool",
    }
}

/// Tipo GLSL que emite un nodo `Property` con ese nombre, resuelto contra
/// las propiedades declaradas del grafo (mismo mapa que el codegen del
/// core: Float→Float, Vec2→Vec2, Vec3→Vec3, Color/Vec4→Vec4). `None` si la
/// propiedad no existe o es `Texture2D` (no se lee como valor).
pub(crate) fn property_output_type(graph: &ShaderGraph, name: &str) -> Option<GlslType> {
    let def = graph.properties.iter().find(|p| p.name == name)?;
    match def.kind {
        PropertyKind::Float => Some(GlslType::Float),
        PropertyKind::Vec2 => Some(GlslType::Vec2),
        PropertyKind::Vec3 => Some(GlslType::Vec3),
        PropertyKind::Color | PropertyKind::Vec4 => Some(GlslType::Vec4),
        PropertyKind::Texture2D => None,
        PropertyKind::Bool => Some(GlslType::Float),
    }
}

/// Tipo GLSL que emite un nodo `Global` con ese nombre, resuelto contra
/// los globales declarados del grafo (mismo mapa que el codegen del
/// core: Float→Float, Vec3→Vec3, Color/Vec4→Vec4). `None` si el global
/// no existe o es `Texture` (no se lee como valor; su amarre llega en R6-A2).
pub(crate) fn global_output_type(graph: &ShaderGraph, name: &str) -> Option<GlslType> {
    let def = graph.globals.iter().find(|d| d.name == name)?;
    match def.ty {
        GlobalType::Float => Some(GlslType::Float),
        GlobalType::Vec3 => Some(GlslType::Vec3),
        GlobalType::Color | GlobalType::Vec4 => Some(GlslType::Vec4),
        GlobalType::Texture => None,
    }
}

fn global_type_label(t: GlobalType) -> &'static str {
    match t {
        GlobalType::Float => "float",
        GlobalType::Vec3 => "vec3",
        GlobalType::Vec4 => "vec4",
        GlobalType::Color => "color",
        GlobalType::Texture => "textura",
    }
}

/// Puertos de un nodo resueltos contra un grafo: igual que `kind_ports`,
/// pero un nodo `Property` emite el tipo de su propiedad declarada (o
/// ningún puerto si no existe o es textura). Un `Global` de textura (R6-A2)
/// tiene entrada "uv" y emite el vec4 muestreado. Los demás nodos delegan.
pub(crate) fn kind_ports_for(
    graph: &ShaderGraph,
    kind: &NodeKind,
) -> (Vec<(&'static str, GlslType)>, Option<GlslType>) {
    if let NodeKind::Property { name } = kind {
        return (vec![], property_output_type(graph, name));
    }
    if let NodeKind::Global { name } = kind {
        if graph.globals.iter().any(|d| d.name == *name && d.ty == GlobalType::Texture) {
            return (vec![("uv", GlslType::Vec2)], Some(GlslType::Vec4));
        }
        return (vec![], global_output_type(graph, name));
    }
    kind_ports(kind)
}

fn tipo_color(t: GlslType) -> Color32 {
    match t {
        GlslType::Float => Color32::from_rgb(240, 200, 80),
        GlslType::Vec2 => Color32::from_rgb(120, 210, 120),
        GlslType::Vec3 => Color32::from_rgb(90, 160, 255),
        GlslType::Vec4 => Color32::from_rgb(190, 130, 255),
    }
}

fn tipo_nombre(t: GlslType) -> &'static str {
    match t {
        GlslType::Float => "float",
        GlslType::Vec2 => "vec2",
        GlslType::Vec3 => "vec3",
        GlslType::Vec4 => "vec4",
    }
}

/// Catálogo de nodos creables desde los menús (barra de herramientas y
/// menú al soltar un cable).
fn node_catalog_categories() -> Vec<(&'static str, Vec<(&'static str, NodeKind)>)> {
    vec![
        (
            "Constantes",
            vec![
                ("Color", NodeKind::Color { rgba: [1.0, 1.0, 1.0, 1.0] }),
                ("Float", NodeKind::Float { value: 1.0 }),
            ],
        ),
        (
            "Entradas",
            vec![
                ("Tiempo", NodeKind::Time),
                ("Global", NodeKind::Global { name: String::new() }),
                ("UV", NodeKind::Uv),
                ("Normal", NodeKind::Normal),
                (
                    "Posición",
                    NodeKind::Position {
                        axis: PositionAxis::All,
                        space: PositionSpace::Object,
                    },
                ),
                ("Color de vértice", NodeKind::VertexColor),
                (
                    "Punto de interacción",
                    NodeKind::InteractionPoint {
                        component: InteractionComponent::All,
                    },
                ),
                ("Color de escena", NodeKind::SceneColor),
                ("Profundidad de escena", NodeKind::SceneDepth),
                ("Dirección de vista", NodeKind::ViewDirection),
                ("Posición de pantalla", NodeKind::ScreenPosition),
                ("Cámara", NodeKind::Camera),
                ("Objeto", NodeKind::Object),
                ("Cara frontal", NodeKind::IsFrontFace),
            ],
        ),
        (
            "Matemáticas",
            vec![
                ("Suma", NodeKind::Add),
                ("Resta", NodeKind::Subtract),
                ("Multiplicar", NodeKind::Multiply),
                ("Dividir", NodeKind::Divide),
                ("Mínimo", NodeKind::Min),
                ("Máximo", NodeKind::Max),
                ("Mezclar", NodeKind::Mix),
                (
                    "Mezcla artística",
                    NodeKind::Blend {
                        mode: ArtisticBlendMode::default(),
                    },
                ),
                ("Concatenar", NodeKind::Append),
                ("Seno", NodeKind::Sine),
                ("Valor absoluto", NodeKind::Abs),
                ("Uno menos", NodeKind::OneMinus),
                (
                    "Suavizado",
                    NodeKind::Smoothstep {
                        edge0: 0.0,
                        edge1: 1.0,
                    },
                ),
                ("Limitar", NodeKind::Clamp { min: 0.0, max: 1.0 }),
                ("Potencia", NodeKind::Power { exponent: 2.0 }),
                ("Escalón", NodeKind::Step { edge: 0.5 }),
                ("Módulo", NodeKind::Modulo),
                (
                    "Remapear",
                    NodeKind::Remap {
                        in_min: 0.0,
                        in_max: 1.0,
                        out_min: 0.0,
                        out_max: 1.0,
                    },
                ),
                (
                    "Comparación",
                    NodeKind::Comparison {
                        op: ComparisonOp::default(),
                    },
                ),
                ("Bandas toon", NodeKind::ToonBands { bands: 4 }),
            ],
        ),
        (
            "Color y canales",
            vec![
                ("Canal R", NodeKind::ChannelR),
                ("Canal G", NodeKind::ChannelG),
                ("Canal B", NodeKind::ChannelB),
                ("Canal A", NodeKind::ChannelA),
                ("Combinar", NodeKind::Combine),
                (
                    "Reordenar",
                    NodeKind::Swizzle {
                        mask: "rgba".to_string(),
                    },
                ),
                (
                    "Máscara de color",
                    NodeKind::ColorMask {
                        r: true,
                        g: true,
                        b: true,
                        a: true,
                    },
                ),
                ("Dithering", NodeKind::Dither { scale: 1.0 }),
                ("Invertir", NodeKind::Invert),
                (
                    "Matiz, saturación y contraste",
                    NodeKind::HueSaturationContrast {
                        hue: 0.0,
                        saturation: 1.0,
                        contrast: 1.0,
                    },
                ),
                (
                    "Muestrear gradiente",
                    NodeKind::SampleGradient { stops: Vec::new() },
                ),
            ],
        ),
        (
            "Vectores",
            vec![
                ("Producto punto", NodeKind::Dot),
                ("Longitud", NodeKind::Length),
                ("Distancia", NodeKind::Distance),
                ("Normalizar", NodeKind::Normalize),
                ("Producto cruz", NodeKind::Cross),
                ("Reflejar", NodeKind::Reflect),
                (
                    "Normal desde altura",
                    NodeKind::NormalFromHeight { strength: 1.0 },
                ),
                ("Fuerza de normal", NodeKind::NormalStrength { strength: 1.0 }),
                ("Mezcla de normales", NodeKind::NormalBlend),
                ("Fresnel", NodeKind::Fresnel { power: 2.0 }),
            ],
        ),
        (
            "UV y ruido",
            vec![
                (
                    "Repetición y desplazamiento",
                    NodeKind::TilingAndOffset {
                        tiling: [1.0, 1.0],
                        offset: [0.0, 0.0],
                    },
                ),
                (
                    "Rotar",
                    NodeKind::Rotate {
                        center: [0.5, 0.5],
                    },
                ),
                (
                    "Polares",
                    NodeKind::Polar {
                        center: [0.5, 0.5],
                        radial_scale: 1.0,
                        length_scale: 1.0,
                    },
                ),
                (
                    "Flipbook",
                    NodeKind::Flipbook {
                        columns: 1,
                        rows: 1,
                    },
                ),
                (
                    "Triplanar",
                    NodeKind::Triplanar {
                        slot: 0,
                        scale: 1.0,
                    },
                ),
                ("Parallax", NodeKind::Parallax { scale: 0.1 }),
                ("Ruido de valor", NodeKind::ValueNoise { scale: 8.0 }),
                ("Ruido de gradiente", NodeKind::GradientNoise { scale: 5.0 }),
                (
                    "Ruido FBM",
                    NodeKind::FbmNoise {
                        scale: 4.0,
                        octaves: 4,
                        lacunarity: 2.0,
                        gain: 0.5,
                    },
                ),
                (
                    "UV radial",
                    NodeKind::RadialUv {
                        edge0: 0.0,
                        edge1: 1.0,
                    },
                ),
                ("Textura", NodeKind::TextureSample { slot: 0, hex_tiling: false }),
            ],
        ),
        (
            "Iluminación",
            vec![
                ("Luz principal (dirección)", NodeKind::MainLightDirection),
                ("Luz principal (color)", NodeKind::MainLightColor),
                (
                    "Luz puntual (posición)",
                    NodeKind::PointLightPosition { index: 0 },
                ),
                ("Luz puntual (color)", NodeKind::PointLightColor { index: 0 }),
            ],
        ),
        (
            "Control",
            vec![
                ("Rama", NodeKind::Branch),
                (
                    "Selector de keyword",
                    NodeKind::KeywordSwitch {
                        reference: String::new(),
                    },
                ),
            ],
        ),
        (
            "Salidas",
            vec![
                ("Salida", NodeKind::Output),
                ("Salida de vértices", NodeKind::VertexOutput),
            ],
        ),
    ]
}

/// Catálogo plano (todas las categorías seguidas), para el menú al
/// soltar un cable.
fn node_catalog() -> Vec<(&'static str, NodeKind)> {
    node_catalog_categories().into_iter().flat_map(|(_, items)| items).collect()
}

/// R9 (G4): evita recompilar en bucle un grafo que ya falló. Se reintenta
/// solo cuando cambia la huella del grafo. «Compilar» manual debe ignorar
/// esta guarda.
#[derive(Default)]
pub(crate) struct RegenGate {
    last_failed: Option<u64>,
}

impl RegenGate {
    pub(crate) fn should_try(&self, fingerprint: u64) -> bool {
        self.last_failed != Some(fingerprint)
    }
    pub(crate) fn record(&mut self, fingerprint: u64, compiled: bool) {
        self.last_failed = if compiled { None } else { Some(fingerprint) };
    }
}

/// R9 (G6): convierte un default Color [f32; 4] en bytes sRGBA.
fn color_gamma_f32_to_srgba_u8(c: [f32; 4]) -> [u8; 4] {
    fn q(v: f32, fallback: u8) -> u8 {
        if v.is_finite() {
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            fallback
        }
    }
    [q(c[0], 0), q(c[1], 0), q(c[2], 0), q(c[3], 255)]
}

fn color_srgba_u8_to_gamma_f32(c: [u8; 4]) -> [f32; 4] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    ]
}

/// R9 (G6): editor del default Color. Usa el picker sRGBA con
/// `Alpha::OnlyBlend` (sin modo «Additive»: en egui 0.36 el modo aditivo se
/// guarda como alfa negativa y al convertir a `Color32` da alfa = 0 con RGB
/// intacto; el brazo reconstruía el `Color32` con
/// `from_rgba_unmultiplied` cada frame y premultiplicaba el RGB por ese
/// alfa 0, dejando el valor en `[0,0,0,0]`). Trabaja con bytes sRGBA sin
/// premultiplicar y devuelve true solo si el usuario cambió el color, así
/// que un valor sin tocar no se reescribe.
fn edit_color_default(ui: &mut egui::Ui, value: &mut [f32; 4]) -> bool {
    let before = color_gamma_f32_to_srgba_u8(*value);
    let mut col =
        egui::Color32::from_rgba_unmultiplied(before[0], before[1], before[2], before[3]);
    egui::widgets::color_picker::color_edit_button_srgba(
        ui,
        &mut col,
        egui::widgets::color_picker::Alpha::OnlyBlend,
    );
    let after = col.to_srgba_unmultiplied();
    if after != before {
        *value = color_srgba_u8_to_gamma_f32(after);
        true
    } else {
        false
    }
}

impl ShaderGraphEditorPanel {
    pub fn new() -> Self {
        Self {
            graphs: Vec::new(),
            current: 0,
            selected: None,
            status: None,
            glsl_preview: String::new(),
            loaded: false,
            wire_drag: None,
            wire_menu: None,
            node_search: String::new(),
            bb_sel_prop: None,
            bb_sel_kw: None,
            bb_new_prop_name: String::new(),
            bb_new_prop_kind: 0,
            bb_sel_global: None,
            bb_new_global_name: String::new(),
            bb_new_global_kind: 0,
            bb_new_kw_ref: String::new(),
            bb_new_kw_bool: true,
            bb_new_kw_values: String::new(),
            preview_dirty: true,
            preview_regen_requested: false,
            preview_last_edit: None,
            preview_last_hash: 0,
            preview_status: PreviewStatus::SinGrafo,
            preview_last_error: None,
            regen_gate: RegenGate::default(),
            historial: GraphUndoHistory::default(),
            arrastre_con_historial: false,
            edicion_valor_prop_activa: false,
            edicion_inspector_activa: false,
            selected_group: None,
            selected_note: None,
            arrastre_presentacion_con_historial: false,
            edicion_presentacion_activa: false,
        }
    }

    /// Carga los grafos de `assets/shader_graphs/` (o los prefabricados si
    /// aún no hay ninguno guardado) y les da una posición inicial en rejilla
    /// a los que vengan sin colocar.
    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let dir = std::path::Path::new("assets/shader_graphs");
        let mut loaded: Vec<ShaderGraph> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                // R8: los documentos `.subgraph.json` no son grafos: no
                // deben entrar en la lista (se cargan con cargar_subgrafos).
                if path.extension().and_then(|e| e.to_str()) == Some("json")
                    && !path.to_string_lossy().ends_with(".subgraph.json")
                {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        if let Ok(g) = ShaderGraph::from_json(&text) {
                            // R4-B: un vínculo se edita resuelto; el
                            // archivo en disco conserva el vínculo.
                            let g = match g.link.is_some() {
                                true => g.resolve_link().map(|(r, _)| r).unwrap_or(g),
                                false => g,
                            };
                            loaded.push(g);
                        }
                    }
                }
            }
        }
        if loaded.is_empty() {
            // R4-A: sin grafos de proyecto, la librería del motor.
            let lib_dir = std::path::Path::new("assets/engine/shader_graphs");
            if let Ok(entries) = std::fs::read_dir(lib_dir) {
                let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                paths.sort();
                for path in paths {
                    // R8: igual que en el bucle de proyecto, los
                    // `.subgraph.json` no son grafos.
                    if path.extension().and_then(|e| e.to_str()) == Some("json")
                        && !path.to_string_lossy().ends_with(".subgraph.json")
                    {
                        if let Ok(text) = std::fs::read_to_string(&path) {
                            if let Ok(g) = ShaderGraph::from_json(&text) {
                                loaded.push(g);
                            }
                        }
                    }
                }
            }
        }
        // R4-A: un grafo de proyecto que tapa a uno de librería se avisa
        // en el estado del panel (el de proyecto gana, §7.4).
        let avisos: Vec<String> = loaded
            .iter()
            .filter(|g| {
                std::path::Path::new("assets/engine/shader_graphs")
                    .join(format!("{}.graph.json", g.name))
                    .is_file()
            })
            .map(|g| {
                GraphWarning::ShadowsLibrary { name: g.name.clone() }.to_string()
            })
            .collect();
        if !avisos.is_empty() {
            self.status = Some(format!("⚠ {}", avisos.join(" | ")));
        }
        for g in &mut loaded {
            if g.nodes.iter().all(|n| n.position == [0.0, 0.0]) {
                for (i, n) in g.nodes.iter_mut().enumerate() {
                    n.position = [24.0 + (i % 4) as f32 * 196.0, 24.0 + (i / 4) as f32 * 104.0];
                }
            }
        }
        self.graphs = loaded;
    }

    fn graph_mut(&mut self) -> Option<&mut ShaderGraph> {
        self.graphs.get_mut(self.current)
    }

    /// Única vía de entrada al historial para cualquier mutación (R5-D2 y
    /// R5-D3). Guarda el JSON del grafo actual ANTES de mutar.
    fn hist_push(&mut self) {
        if self.current >= self.graphs.len() {
            return;
        }
        let json = self.graphs[self.current].to_json();
        self.historial.push(json);
    }

    /// Deshace un paso del historial del grafo. Devuelve `true` si cambió algo.
    fn undo_grafo(&mut self) -> bool {
        if self.current >= self.graphs.len() {
            return false;
        }
        let actual = self.graphs[self.current].to_json();
        let Some(g) = self.historial.undo(actual) else {
            return false;
        };
        self.graphs[self.current] = g;
        validar_seleccion(&mut self.selected, &self.graphs[self.current]);
        validar_seleccion_presentacion(
            &mut self.selected_group,
            &mut self.selected_note,
            &self.graphs[self.current],
        );
        self.arrastre_con_historial = false;
        true
    }

    /// Rehace un paso del historial del grafo. Devuelve `true` si cambió algo.
    fn redo_grafo(&mut self) -> bool {
        if self.current >= self.graphs.len() {
            return false;
        }
        let actual = self.graphs[self.current].to_json();
        let Some(g) = self.historial.redo(actual) else {
            return false;
        };
        self.graphs[self.current] = g;
        validar_seleccion(&mut self.selected, &self.graphs[self.current]);
        validar_seleccion_presentacion(
            &mut self.selected_group,
            &mut self.selected_note,
            &self.graphs[self.current],
        );
        self.arrastre_con_historial = false;
        true
    }

    /// Vacía el historial: el grafo actual queda como base limpia.
    fn reset_hist(&mut self) {
        self.historial.reset();
        self.arrastre_con_historial = false;
        self.arrastre_presentacion_con_historial = false;
        self.edicion_presentacion_activa = false;
    }

    fn can_undo(&self) -> bool {
        self.historial.can_undo()
    }

    fn can_redo(&self) -> bool {
        self.historial.can_redo()
    }

    /// Consume Ctrl+Z / Ctrl+Y / Ctrl+Mayús+Z para el grafo. Devuelve
    /// `true` si gastó alguno. El filtro de «campo de texto enfocado» NO
    /// está aquí: lo aplica `docking.rs` con la misma comprobación que ya
    /// usa para la escena. Se usa `command` (Ctrl en Linux) como el resto
    /// de atajos del editor.
    pub fn atajo_deshacer_rehacer(&mut self, ctx: &egui::Context) -> bool {
        let (deshacer, rehacer) = ctx.input(|i| {
            let deshacer =
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z);
            let rehacer = i.modifiers.command
                && (i.key_pressed(egui::Key::Y)
                    || (i.modifiers.shift && i.key_pressed(egui::Key::Z)));
            (deshacer, rehacer)
        });
        if deshacer {
            self.undo_grafo();
        }
        if rehacer {
            self.redo_grafo();
        }
        deshacer || rehacer
    }

    pub fn render(&mut self, ui: &mut Ui, preview_texture_id: Option<egui::TextureId>) {
        self.ensure_loaded();
        if self.graphs.is_empty() {
            ui.label("No hay grafos de shaders disponibles.");
            return;
        }

        // ---------- Barra de herramientas ----------
        ui.horizontal(|ui| {
            let names: Vec<String> = self.graphs.iter().map(|g| g.name.clone()).collect();
            egui::ComboBox::from_id_salt("sg_graph_combo")
                .selected_text(&names[self.current])
                .show_ui(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        if ui.selectable_value(&mut self.current, i, name).clicked() {
                            self.selected = None;
                            self.selected_group = None;
                            self.selected_note = None;
                            self.glsl_preview.clear();
                            self.reset_hist();
                            // R9 (pez): el error de compilación y la guarda
                            // son del grafo anterior; no deben seguir al nuevo.
                            self.preview_last_error = None;
                            self.regen_gate = RegenGate::default();
                        }
                    }
                });
            if ui.button("↻ Recargar").clicked() {
                self.loaded = false;
                self.selected = None;
                self.selected_group = None;
                self.selected_note = None;
                self.ensure_loaded();
                self.reset_hist();
            }
            if ui.button("💾 Guardar").clicked() {
                self.save_current();
            }
            if ui.button("▶ Compilar").clicked() {
                self.compile_current();
            }
            // R5-D2: deshacer/rehacer del grafo (el atajo Ctrl+Z/Y lo
            // enruta docking.rs cuando esta pestaña es la activa).
            let puede_deshacer = self.can_undo();
            let puede_rehacer = self.can_redo();
            if ui
                .add_enabled(puede_deshacer, egui::Button::new("↶ Deshacer"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                self.undo_grafo();
            }
            if ui
                .add_enabled(puede_rehacer, egui::Button::new("↷ Rehacer"))
                .on_hover_text("Ctrl+Y / Ctrl+Mayús+Z")
                .clicked()
            {
                self.redo_grafo();
            }
            ui.menu_button("＋ Añadir nodo", |ui| {
                let has_output = self
                    .graphs
                    .get(self.current)
                    .map(|g| g.nodes.iter().any(|n| matches!(n.kind, NodeKind::Output)))
                    .unwrap_or(false);
                let has_vertex_output = self
                    .graphs
                    .get(self.current)
                    .map(|g| g.nodes.iter().any(|n| matches!(n.kind, NodeKind::VertexOutput)))
                    .unwrap_or(false);
                let edit = egui::TextEdit::singleline(&mut self.node_search).hint_text("Buscar nodo…").desired_width(190.0);
                let resp = ui.add(edit);
                resp.request_focus();
                let query = self.node_search.trim().to_lowercase();
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for (categoria, items) in node_catalog_categories() {
                        let visibles: Vec<(&str, NodeKind)> = items
                            .into_iter()
                            .filter(|(label, kind)| {
                                if matches!(kind, NodeKind::Output) && has_output {
                                    return false;
                                }
                                if matches!(kind, NodeKind::VertexOutput) && has_vertex_output {
                                    return false;
                                }
                                query.is_empty() || label.to_lowercase().contains(&query)
                            })
                            .collect();
                        if visibles.is_empty() {
                            continue;
                        }
                        ui.label(RichText::new(categoria).size(11.0).strong().color(Color32::from_rgb(150, 155, 165)));
                        for (label, kind) in visibles {
                            if ui.button(label).clicked() {
                                self.add_node(kind);
                                self.node_search.clear();
                                ui.close();
                            }
                        }
                    }
                });
            });
            // R5-D3: crear grupo (con el nodo seleccionado como miembro, si
            // lo hay) y nota en el lienzo.
            if ui.button("＋ Grupo").clicked() {
                self.hist_push();
                let cur = self.current;
                let i = self.graphs[cur].groups.len();
                let miembros: Vec<u32> = self.selected.into_iter().collect();
                self.graphs[cur].groups.push(GraphGroup {
                    title: format!("Grupo {}", i + 1),
                    rect: [60.0, 60.0, 320.0, 220.0],
                    color: [0.2, 0.45, 0.9, 1.0],
                    nodes: miembros,
                });
                self.selected_group = Some(i);
                self.selected = None;
                self.selected_note = None;
            }
            if ui.button("＋ Nota").clicked() {
                self.hist_push();
                let cur = self.current;
                let i = self.graphs[cur].notes.len();
                self.graphs[cur].notes.push(GraphNote {
                    text: "Nota".into(),
                    position: [60.0, 60.0],
                    color: [0.95, 0.85, 0.3, 1.0],
                });
                self.selected_note = Some(i);
                self.selected = None;
                self.selected_group = None;
            }
        });
        if let Some(status) = &self.status {
            ui.label(RichText::new(status.clone()).size(12.0).color(Color32::from_rgb(140, 220, 160)));
        }
        ui.separator();

        // ---------- Lienzo + inspector ----------
        self.actualizar_estado_preview();
        self.maybe_request_preview_regen();
        ui.horizontal_top(|ui| {
            self.render_canvas(ui);
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(250.0);
                self.render_blackboard(ui);
                ui.separator();
                self.render_preview(ui, preview_texture_id);
                ui.separator();
                self.render_inspector(ui);
            });
        });

        self.render_wire_menu(ui);

        // ---------- GLSL generado ----------
        if !self.glsl_preview.is_empty() {
            ui.separator();
            ui.label(RichText::new("GLSL generado").strong());
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.glsl_preview.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        }
    }

    /// Pinta grupos y notas (por debajo de aristas y nodos) y registra sus
    /// `interact` ANTES que los de los nodos, para que un nodo solapado se
    /// quede el clic (R5-D3).
    fn presentacion_canvas(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        origin: Pos2,
    ) -> AccionesPresentacion {
        let mut acc = AccionesPresentacion::default();
        let current = self.current;
        let Some(g) = self.graphs.get(current) else {
            return acc;
        };

        // ----- Grupos -----
        for (i, grupo) in g.groups.iter().enumerate() {
            let p = origin + Vec2::new(grupo.rect[0], grupo.rect[1]);
            let w = grupo.rect[2].max(1.0);
            let h = grupo.rect[3].max(1.0);
            let rect_g = egui::Rect::from_min_size(p, Vec2::new(w, h));

            painter.rect_filled(rect_g, 6.0, color_con_alfa(grupo.color, 0.15));
            painter.rect_stroke(
                rect_g,
                6.0,
                Stroke::new(1.5, color_con_alfa(grupo.color, 1.0)),
                egui::StrokeKind::Inside,
            );

            let barra = egui::Rect::from_min_size(p, Vec2::new(w, 22.0_f32.min(h)));
            painter.rect_filled(barra, 6.0, color_con_alfa(grupo.color, 0.35));
            painter.text(
                barra.min + Vec2::new(8.0, barra.height() * 0.5),
                egui::Align2::LEFT_CENTER,
                &grupo.title,
                egui::FontId::proportional(12.5),
                Color32::WHITE,
            );

            let asa = egui::Rect::from_min_size(rect_g.max - Vec2::splat(16.0), Vec2::splat(16.0));
            painter.rect_filled(asa, 2.0, color_con_alfa(grupo.color, 0.55));

            let resp_barra = ui.interact(
                barra,
                egui::Id::new(("sg_group", current, i)),
                Sense::click_and_drag(),
            );
            let resp_asa = ui.interact(
                asa,
                egui::Id::new(("sg_group_asa", current, i)),
                Sense::drag(),
            );

            if resp_barra.clicked() {
                acc.seleccion_grupo = Some(i);
            }
            let d_barra = resp_barra.drag_delta();
            if d_barra != Vec2::ZERO {
                acc.mover_grupo = Some((i, d_barra));
            }
            let d_asa = resp_asa.drag_delta();
            if d_asa != Vec2::ZERO {
                acc.redimensionar_grupo = Some((i, d_asa));
            }
            // Estado de arrastre (no delta): con pausas a mitad del
            // arrastre el delta es cero pero el arrastre sigue activo.
            if resp_barra.dragged() || resp_asa.dragged() {
                acc.arrastrando = true;
            }
        }

        // ----- Notas -----
        for (i, nota) in g.notes.iter().enumerate() {
            let p = origin + Vec2::new(nota.position[0], nota.position[1]);
            let rect_n = egui::Rect::from_min_size(p, Vec2::new(NOTE_W, NOTE_H));

            painter.rect_filled(rect_n, 6.0, color_con_alfa(nota.color, 0.18));
            painter.rect_stroke(
                rect_n,
                6.0,
                Stroke::new(1.0, color_con_alfa(nota.color, 0.6)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect_n.shrink(8.0).min,
                egui::Align2::LEFT_TOP,
                &nota.text,
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );

            let resp = ui.interact(
                rect_n,
                egui::Id::new(("sg_note", current, i)),
                Sense::click_and_drag(),
            );
            if resp.clicked() {
                acc.seleccion_nota = Some(i);
            }
            let d = resp.drag_delta();
            if d != Vec2::ZERO {
                acc.mover_nota = Some((i, d));
            }
            // Igual que la barra: el arrastre sigue activo con delta cero.
            if resp.dragged() {
                acc.arrastrando = true;
            }
        }

        acc
    }

    fn render_canvas(&mut self, ui: &mut Ui) {
        egui::ScrollArea::both().max_width(ui.available_width() - 270.0).show(ui, |ui| {
            let (_canvas_id, rect) = ui.allocate_space(Vec2::new(CANVAS_W, CANVAS_H));
            let origin = rect.min;
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, Color32::from_rgb(24, 25, 30));

            // Clic en el lienzo vacío: deselecciona nodo, grupo y nota.
            // Se registra ANTES que los interact de grupos/notas/nodos para
            // que estos se queden el clic donde se solapan (en egui el
            // último creado manda): sin esto, con un grupo o una nota
            // seleccionado el inspector del nodo quedaba inalcanzable al
            // clicar un nodo (el inspector seguía mostrando el grupo/nota).
            // El clic en un nodo NO limpia la selección de presentación:
            // el flujo de pertenencia necesita el inspector del grupo
            // abierto mientras se clican nodos (R5-D3).
            let resp_fondo = ui.interact(
                rect,
                egui::Id::new(("sg_fondo", self.current)),
                Sense::click(),
            );
            if resp_fondo.clicked() {
                self.selected = None;
                self.selected_group = None;
                self.selected_note = None;
            }

            // ----- R5-D3: grupos y notas (por debajo de aristas y nodos) -----
            let acc = self.presentacion_canvas(ui, &painter, origin);

            // Selección: la nota se aplica después para que gane si está sobre un grupo.
            if let Some(i) = acc.seleccion_grupo {
                self.selected_group = Some(i);
                self.selected = None;
                self.selected_note = None;
            }
            if let Some(i) = acc.seleccion_nota {
                self.selected_note = Some(i);
                self.selected = None;
                self.selected_group = None;
            }

            // Un solo paso de historial por sesión de arrastre de presentación.
            // Se usa el estado de arrastre (acc.arrastrando), no la presencia
            // de delta: con pausas el delta es cero pero la sesión sigue.
            let arrastrando = acc.arrastrando;
            if arrastrando {
                if !self.arrastre_presentacion_con_historial {
                    self.hist_push();
                    self.arrastre_presentacion_con_historial = true;
                }
            } else {
                self.arrastre_presentacion_con_historial = false;
            }

            let cur = self.current;
            if let Some((i, d)) = acc.mover_grupo {
                mover_grupo_con_miembros(&mut self.graphs[cur], i, [d.x, d.y]);
            }
            if let Some((i, d)) = acc.redimensionar_grupo {
                redimensionar_grupo(&mut self.graphs[cur], i, [d.x, d.y]);
            }
            if let Some((i, d)) = acc.mover_nota {
                if let Some(n) = self.graphs[cur].notes.get_mut(i) {
                    n.position[0] = (n.position[0] + d.x).max(0.0);
                    n.position[1] = (n.position[1] + d.y).max(0.0);
                }
            }

            let graph = match self.graphs.get(self.current) {
                Some(g) => g.clone(),
                None => return,
            };
            let mut wire_start: Option<(u32, GlslType)> = None;
            let mut wire_drop: Option<(u32, GlslType, Pos2)> = None;
            // Aristas: del puerto de salida del origen al puerto de entrada del destino.
            for e in &graph.edges {
                let (Some(src), Some(dst)) = (
                    graph.nodes.iter().find(|n| n.id == e.from_node),
                    graph.nodes.iter().find(|n| n.id == e.to_node),
                ) else {
                    continue;
                };
                let a = origin + Vec2::new(src.position[0], src.position[1]);
                let b = origin + Vec2::new(dst.position[0], dst.position[1]);

                let start = if kind_ports_for(&graph, &src.kind).1.is_some() {
                    Pos2::new(a.x + NODE_W, a.y + 30.0)
                } else {
                    Pos2::new(a.x + NODE_W, a.y + node_height(&src.kind) * 0.5)
                };

                let (dst_inputs, _) = kind_ports_for(&graph, &dst.kind);
                let end = match dst_inputs.iter().position(|(n, _)| *n == e.to_input) {
                    Some(i) => Pos2::new(b.x, b.y + 30.0 + 16.0 * i as f32),
                    None => Pos2::new(b.x, b.y + node_height(&dst.kind) * 0.5),
                };

                painter.line_segment([start, end], Stroke::new(2.0, Color32::from_rgb(0, 160, 255)));
            }

            // Nodos: cajas arrastrables con puertos.
            let mut clicked: Option<u32> = None;
            let mut drags: Vec<(u32, Vec2)> = Vec::new();
            for node in &graph.nodes {
                let node_pos = origin + Vec2::new(node.position[0], node.position[1]);
                let height = node_height(&node.kind);
                let node_rect = egui::Rect::from_min_size(node_pos, Vec2::new(NODE_W, height));
                let resp = ui.interact(node_rect, egui::Id::new(("sg_node", self.current, node.id)), Sense::click_and_drag());
                if resp.clicked() {
                    clicked = Some(node.id);
                }
                if resp.dragged() {
                    drags.push((node.id, resp.drag_delta()));
                }
                let selected = self.selected == Some(node.id);
                let is_output = matches!(node.kind, NodeKind::Output);
                let fill = if selected {
                    Color32::from_rgb(52, 58, 72)
                } else if is_output {
                    Color32::from_rgb(46, 40, 30)
                } else {
                    Color32::from_rgb(36, 39, 47)
                };
                painter.rect_filled(node_rect, 5.0, fill);
                painter.rect_stroke(node_rect, 5.0, Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { Color32::from_rgb(0, 160, 255) } else { Color32::from_rgb(70, 75, 88) }), egui::StrokeKind::Inside);
                painter.text(node_pos + Vec2::new(8.0, 4.0), egui::Align2::LEFT_TOP, kind_label(&node.kind), egui::FontId::proportional(12.5), Color32::WHITE);
                painter.text(node_pos + Vec2::new(8.0, 17.0), egui::Align2::LEFT_TOP, format!("#{}", node.id), egui::FontId::proportional(9.0), Color32::from_rgb(150, 155, 165));

                // Puertos de entrada.
                let (inputs, output) = kind_ports_for(&graph, &node.kind);
                for (i, (name, tipo)) in inputs.iter().enumerate() {
                    let port = Pos2::new(node_pos.x, node_pos.y + 30.0 + 16.0 * i as f32);
                    let connected = graph
                        .edges
                        .iter()
                        .any(|e| e.to_node == node.id && e.to_input == *name);
                    let color = tipo_color(*tipo);
                    painter.circle(port, 5.0, if connected { color } else { fill }, Stroke::new(1.5, color));
                    painter.text(
                        Pos2::new(node_pos.x + 10.0, port.y - 6.0),
                        egui::Align2::LEFT_TOP,
                        *name,
                        egui::FontId::proportional(10.0),
                        Color32::from_rgb(190, 195, 205),
                    );
                }

                // Puerto de salida.
                if let Some(tipo) = output {
                    let port = Pos2::new(node_pos.x + NODE_W, node_pos.y + 30.0);
                    let color = tipo_color(tipo);
                    painter.circle(port, 5.0, color, Stroke::new(1.5, color));
                    painter.text(
                        Pos2::new(node_pos.x + NODE_W - 10.0, port.y - 6.0),
                        egui::Align2::RIGHT_TOP,
                        tipo_nombre(tipo),
                        egui::FontId::proportional(10.0),
                        color,
                    );
                    let port_rect = egui::Rect::from_center_size(port, Vec2::splat(18.0));
                    let presp = ui.interact(port_rect, egui::Id::new(("sg_out", self.current, node.id)), Sense::click_and_drag());
                    if presp.drag_started() {
                        wire_start = Some((node.id, tipo));
                    }
                    if presp.drag_stopped() {
                        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                            wire_drop = Some((node.id, tipo, p));
                        }
                    }
                }
            }

            // Cable temporal mientras se arrastra desde un puerto de salida.
            if let Some((src_id, tipo)) = wire_start.or(self.wire_drag) {
                if let Some(sn) = graph.nodes.iter().find(|n| n.id == src_id) {
                    let from = origin + Vec2::new(sn.position[0] + NODE_W, sn.position[1] + 30.0);
                    if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                        painter.line_segment([from, p], Stroke::new(2.0, tipo_color(tipo)));
                    }
                }
            }

            // Al soltar el cable: sobre un puerto de entrada conecta; sobre
            // el lienzo vacío abre el menú de creación filtrado por tipo.
            if let Some((from_id, tipo, p)) = wire_drop {
                let mut destino: Option<(u32, String)> = None;
                for n in &graph.nodes {
                    if n.id == from_id {
                        continue;
                    }
                    let (inputs, _) = kind_ports_for(&graph, &n.kind);
                    for (i2, (name, _)) in inputs.iter().enumerate() {
                        let port = origin + Vec2::new(n.position[0], n.position[1] + 30.0 + 16.0 * i2 as f32);
                        if port.distance(p) <= 12.0 {
                            destino = Some((n.id, name.to_string()));
                        }
                    }
                }
                if let Some((to_id, to_input)) = destino {
                    self.hist_push();
                    if let Some(g) = self.graph_mut() {
                        g.edges.retain(|e| !(e.to_node == to_id && e.to_input == to_input));
                        g.edges.push(GraphEdge { from_node: from_id, from_output: String::new(), to_node: to_id, to_input });
                    }
                } else if rect.contains(p) {
                    self.wire_menu = Some(WireMenu {
                        graph: self.current,
                        from_node: from_id,
                        tipo,
                        screen_pos: p,
                        spawn: [p.x - origin.x, p.y - origin.y],
                    });
                }
                self.wire_drag = None;
            }
            if let Some(w) = wire_start {
                self.wire_drag = Some(w);
            }

            if let Some(id) = clicked {
                self.selected = Some(id);
            }
            // R5-D2: un solo paso por arrastre (no uno por frame): se
            // empuja al empezar el arrastre y se consolida al soltar.
            if !drags.is_empty() && !self.arrastre_con_historial {
                self.hist_push();
                self.arrastre_con_historial = true;
            }
            if drags.is_empty() {
                self.arrastre_con_historial = false;
            }
            if !drags.is_empty() {
                let wire_src = self.wire_drag.map(|(id, _)| id).or(wire_start.map(|(id, _)| id));
                if let Some(g) = self.graph_mut() {
                    for (id, delta) in drags {
                        if Some(id) == wire_src {
                            continue;
                        }
                        if let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) {
                            n.position[0] = (n.position[0] + delta.x).max(0.0);
                            n.position[1] = (n.position[1] + delta.y).max(0.0);
                        }
                    }
                }
            }
        });
    }


    /// Menú flotante al soltar un cable en el vacío: nodos del catálogo con
    /// una entrada del tipo arrastrado primero (grupo exacto) y el resto de
    /// nodos con entradas después (el compilador convierte el tipo).
    fn render_wire_menu(&mut self, ui: &mut Ui) {
        let Some(menu) = self.wire_menu.take() else { return };
        let mut open = true;
        let mut chosen: Option<(NodeKind, String)> = None;
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        egui::Area::new(egui::Id::new("sg_wire_menu"))
            .fixed_pos(menu.screen_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_height(320.0);
                    ui.label(RichText::new(format!("Conectar {} a…", tipo_nombre(menu.tipo))).strong());
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for exacto in [true, false] {
                            let mut header = false;
                            for (label, kind) in node_catalog() {
                                let (inputs, _) = kind_ports(&kind);
                                if inputs.is_empty() {
                                    continue;
                                }
                                let matched = inputs.iter().find(|(_, t)| *t == menu.tipo);
                                if matched.is_some() != exacto {
                                    continue;
                                }
                                if !header {
                                    ui.label(RichText::new(if exacto { "Tipo exacto" } else { "Se convierte" }).size(11.0).color(Color32::from_rgb(150, 155, 165)));
                                    header = true;
                                }
                                if ui.button(label).clicked() {
                                    let input = if exacto {
                                        matched.map(|(n, _)| n.to_string())
                                    } else {
                                        inputs.first().map(|(n, _)| n.to_string())
                                    };
                                    if let Some(inp) = input {
                                        chosen = Some((kind, inp));
                                    }
                                }
                            }
                        }
                    });
                    if ui.button("✕ Cancelar").clicked() {
                        open = false;
                    }
                });
            });
        if let Some((kind, input)) = chosen {
            if menu.graph == self.current {
                if let Some(new_id) = self.add_node_at(kind, menu.spawn) {
                    if let Some(g) = self.graph_mut() {
                        g.edges.retain(|e| !(e.to_node == new_id && e.to_input == input));
                        g.edges.push(GraphEdge { from_node: menu.from_node, from_output: String::new(), to_node: new_id, to_input: input });
                    }
                }
            }
            open = false;
        }
        if open {
            self.wire_menu = Some(menu);
        }
    }

    fn render_blackboard(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new("Blackboard")
                .size(15.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(6.0);

        if self.graphs.get(self.current).is_none() {
            return;
        }

        // ---------- Propiedades ----------
        ui.label(
            RichText::new("Propiedades")
                .size(11.0)
                .strong()
                .color(Color32::from_rgb(150, 155, 165)),
        );
        ui.add_space(2.0);

        // Snapshot para no arrastrar el préstamo del grafo durante la UI.
        let props: Vec<(String, PropertyKind)> = self.graphs[self.current]
            .properties
            .iter()
            .map(|p| (p.name.clone(), p.kind))
            .collect();

        let mut prop_delete: Option<usize> = None;
        let mut prop_to_node: Option<String> = None;

        for (i, (name, kind)) in props.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        self.bb_sel_prop == Some(i),
                        format!("{} ({})", name, bb_kind_label(*kind)),
                    )
                    .clicked()
                {
                    self.bb_sel_prop = Some(i);
                    self.bb_sel_kw = None;
                    self.bb_sel_global = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑").clicked() {
                        prop_delete = Some(i);
                    }
                    let can_node = *kind != PropertyKind::Texture2D;
                    if ui
                        .add_enabled(can_node, egui::Button::new("＋ Nodo"))
                        .clicked()
                    {
                        prop_to_node = Some(name.clone());
                    }
                });
            });
        }

        let mut prop_add = false;
        let kind_idx = self.bb_new_prop_kind.min(BB_PROP_KINDS.len() - 1);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.bb_new_prop_name)
                    .hint_text("Nombre…")
                    .desired_width(90.0),
            );
            egui::ComboBox::from_id_salt("bb_prop_kind")
                .selected_text(bb_kind_label(BB_PROP_KINDS[kind_idx]))
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (i, k) in BB_PROP_KINDS.iter().enumerate() {
                        ui.selectable_value(&mut self.bb_new_prop_kind, i, bb_kind_label(*k));
                    }
                });
            if ui.button("＋").clicked() {
                prop_add = true;
            }
        });

        // Borrado primero: así el índice de la propiedad nueva no queda desfasado.
        if let Some(i) = prop_delete {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                if i < g.properties.len() {
                    g.properties.remove(i);
                }
            }
            // Sin esto, una propiedad nueva en el mismo índice heredaría
            // el nombre tecleado de la borrada.
            ui.ctx().data_mut(|d| {
                let _ = d.remove_temp::<String>(egui::Id::new(("bb_prop_name", i)));
            });
            self.bb_sel_prop = match self.bb_sel_prop {
                Some(s) if s == i => None,
                Some(s) if s > i => Some(s - 1),
                other => other,
            };
        }

        if prop_add {
            let name = self.bb_new_prop_name.trim().to_string();
            let kind = BB_PROP_KINDS[self.bb_new_prop_kind.min(BB_PROP_KINDS.len() - 1)];
            let dup = self.graphs[self.current]
                .properties
                .iter()
                .any(|p| p.name == name);

            if valid_property_name(&name) && !dup {
                self.hist_push();
                let mut new_index = None;
                if let Some(g) = self.graph_mut() {
                    g.properties.push(PropertyDef {
                        name: name.clone(),
                        kind,
                        default: default_value_for(kind),
                        label: None,
                        min: None,
                        max: None,
                        hdr: false,
                        tooltip: None,
                    });
                    new_index = Some(g.properties.len() - 1);
                }
                self.bb_new_prop_name.clear();
                self.bb_sel_prop = new_index;
                self.bb_sel_kw = None;
            } else {
                self.status = Some("❌ Nombre de propiedad no válido o duplicado".to_string());
            }
        }

        if let Some(name) = prop_to_node.take() {
            self.add_property_node(&name);
        }

        // ---------- Globales (R6-B) ----------
        ui.add_space(8.0);
        ui.label(
            RichText::new("Globales")
                .size(11.0)
                .strong()
                .color(Color32::from_rgb(150, 155, 165)),
        );
        ui.add_space(2.0);

        // Snapshot para no arrastrar el préstamo del grafo durante la UI.
        let globals: Vec<(String, GlobalType)> = self.graphs[self.current]
            .globals
            .iter()
            .map(|d| (d.name.clone(), d.ty))
            .collect();

        let mut global_delete: Option<usize> = None;
        let mut global_to_node: Option<String> = None;

        for (i, (name, ty)) in globals.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        self.bb_sel_global == Some(i),
                        format!("{} ({})", name, global_type_label(*ty)),
                    )
                    .clicked()
                {
                    self.bb_sel_global = Some(i);
                    self.bb_sel_prop = None;
                    self.bb_sel_kw = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑").clicked() {
                        global_delete = Some(i);
                    }
                    if ui.button("＋ Nodo").clicked() {
                        global_to_node = Some(name.clone());
                    }
                });
            });
        }

        let mut global_add = false;
        let kind_idx = self.bb_new_global_kind.min(BB_GLOBAL_KINDS.len() - 1);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.bb_new_global_name)
                    .hint_text("Nombre…")
                    .desired_width(90.0),
            );
            egui::ComboBox::from_id_salt("bb_global_kind")
                .selected_text(global_type_label(BB_GLOBAL_KINDS[kind_idx]))
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (i, k) in BB_GLOBAL_KINDS.iter().enumerate() {
                        ui.selectable_value(&mut self.bb_new_global_kind, i, global_type_label(*k));
                    }
                });
            if ui.button("＋").clicked() {
                global_add = true;
            }
        });

        // Borrado primero: así el índice del global nuevo no queda desfasado.
        if let Some(i) = global_delete {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                if i < g.globals.len() {
                    g.globals.remove(i);
                }
            }
            // Sin esto, un global nuevo en el mismo índice heredaría
            // el nombre tecleado del borrado.
            ui.ctx().data_mut(|d| {
                let _ = d.remove_temp::<String>(egui::Id::new(("bb_global_name", i)));
            });
            self.bb_sel_global = match self.bb_sel_global {
                Some(s) if s == i => None,
                Some(s) if s > i => Some(s - 1),
                other => other,
            };
        }

        if global_add {
            let name = self.bb_new_global_name.trim().to_string();
            let dup = self.graphs[self.current]
                .globals
                .iter()
                .any(|d| d.name == name);
            if validate_user_global_name(&name).is_ok() && !dup {
                self.hist_push();
                let mut new_index = None;
                if let Some(g) = self.graph_mut() {
                    g.globals.push(GlobalDecl {
                        name: name.clone(),
                        ty: BB_GLOBAL_KINDS[kind_idx],
                    });
                    new_index = Some(g.globals.len() - 1);
                }
                self.bb_new_global_name.clear();
                self.bb_sel_global = new_index;
                self.bb_sel_prop = None;
                self.bb_sel_kw = None;
            } else {
                self.status = Some("❌ Nombre de global no válido, reservado o duplicado".to_string());
            }
        }

        if let Some(name) = global_to_node.take() {
            self.add_global_node(&name);
        }

        // ---------- Keywords ----------
        ui.add_space(8.0);
        ui.label(
            RichText::new("Keywords")
                .size(11.0)
                .strong()
                .color(Color32::from_rgb(150, 155, 165)),
        );
        ui.add_space(2.0);

        let kws: Vec<(String, bool)> = self.graphs[self.current]
            .keywords
            .iter()
            .map(|k| {
                (
                    k.reference.clone(),
                    matches!(k.kind, KeywordKind::Boolean { .. }),
                )
            })
            .collect();

        let mut kw_delete: Option<usize> = None;
        for (i, (reference, is_bool)) in kws.iter().enumerate() {
            ui.horizontal(|ui| {
                let suffix = if *is_bool { "booleana" } else { "enum" };
                if ui
                    .selectable_label(
                        self.bb_sel_kw == Some(i),
                        format!("{} ({})", reference, suffix),
                    )
                    .clicked()
                {
                    self.bb_sel_kw = Some(i);
                    self.bb_sel_prop = None;
                    self.bb_sel_global = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑").clicked() {
                        kw_delete = Some(i);
                    }
                });
            });
        }

        let mut kw_add = false;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.bb_new_kw_ref)
                    .hint_text("NOMBRE…")
                    .desired_width(90.0),
            );
            if ui
                .selectable_label(self.bb_new_kw_bool, "Booleana")
                .clicked()
            {
                self.bb_new_kw_bool = true;
            }
            if ui.selectable_label(!self.bb_new_kw_bool, "Enum").clicked() {
                self.bb_new_kw_bool = false;
            }
            if ui.button("＋").clicked() {
                kw_add = true;
            }
        });
        if !self.bb_new_kw_bool {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.bb_new_kw_values)
                        .hint_text("valores, separados por comas")
                        .desired_width(160.0),
                );
            });
        }

        if let Some(i) = kw_delete {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                if i < g.keywords.len() {
                    g.keywords.remove(i);
                }
            }
            ui.ctx().data_mut(|d| {
                let _ = d.remove_temp::<String>(egui::Id::new(("bb_kw_ref", i)));
                let _ = d.remove_temp::<String>(egui::Id::new(("bb_kw_values", i)));
            });
            self.bb_sel_kw = match self.bb_sel_kw {
                Some(s) if s == i => None,
                Some(s) if s > i => Some(s - 1),
                other => other,
            };
        }

        if kw_add {
            let reference = self.bb_new_kw_ref.trim().to_string();
            let chars: Vec<char> = reference.chars().collect();
            let ref_ok = !chars.is_empty()
                && (chars[0].is_ascii_uppercase() || chars[0] == '_')
                && chars
                    .iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_');
            let dup = self.graphs[self.current]
                .keywords
                .iter()
                .any(|k| k.reference == reference);
            let values: Vec<String> = self
                .bb_new_kw_values
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let values_ok = self.bb_new_kw_bool || values.len() >= 2;

            if ref_ok && !dup && values_ok {
                self.hist_push();
                let kind = if self.bb_new_kw_bool {
                    KeywordKind::Boolean { default: false }
                } else {
                    let first = values.first().cloned().unwrap_or_default();
                    KeywordKind::Enum {
                        default: first,
                        values,
                    }
                };
                let mut new_index = None;
                if let Some(g) = self.graph_mut() {
                    g.keywords.push(GraphKeyword { reference, kind });
                    new_index = Some(g.keywords.len() - 1);
                }
                self.bb_new_kw_ref.clear();
                self.bb_new_kw_values.clear();
                self.bb_sel_kw = new_index;
                self.bb_sel_prop = None;
            } else {
                self.status = Some("❌ Keyword no válida o duplicada".to_string());
            }
        }

        if self.bb_sel_prop.is_some() {
            self.render_property_editor(ui);
        }
        if self.bb_sel_kw.is_some() {
            self.render_keyword_editor(ui);
        }
        if self.bb_sel_global.is_some() {
            self.render_global_editor(ui);
        }
    }

    /// Editor de la propiedad seleccionada en el blackboard.
    fn render_property_editor(&mut self, ui: &mut Ui) {
        let Some(idx) = self.bb_sel_prop else { return };
        let Some(prop) = self
            .graphs
            .get(self.current)
            .and_then(|g| g.properties.get(idx).cloned())
        else {
            self.bb_sel_prop = None;
            return;
        };

        ui.label(egui::RichText::new("Propiedad").size(12.0).strong());

        // ---- nombre ----
        let buf_id = egui::Id::new(("bb_prop_name", idx));
        let mut name_buf: String = ui.ctx().data(|d| d.get_temp(buf_id))
            .unwrap_or_else(|| prop.name.clone());
        let mut commit = false;
        ui.horizontal(|ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut name_buf).desired_width(150.0));
            // El búfer vive en el temp de egui y se recrea en cada frame:
            // sin guardarlo en cada cambio, lo tecleado se pierde en el
            // frame siguiente (defecto cazado por el test físico de R5-B).
            if resp.changed() {
                let stash = name_buf.clone();
                ui.ctx().data_mut(|d| d.insert_temp(buf_id, stash));
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            commit = ui.button("Renombrar").clicked() || enter;
        });
        if commit {
            let new_name = name_buf.trim().to_string();
            let old_name = prop.name.clone();
            let duplicated = self.graphs.get(self.current).is_some_and(|g| {
                g.properties
                    .iter()
                    .enumerate()
                    .any(|(j, p)| j != idx && p.name == new_name)
            });
            if new_name == old_name || (valid_property_name(&new_name) && !duplicated) {
                if new_name != old_name {
                    self.hist_push();
                    if let Some(g) = self.graph_mut() {
                        rename_property(g, &old_name, &new_name);
                    }
                }
                name_buf = new_name;
            } else {
                self.status = Some("❌ Nombre no válido o duplicado".into());
                name_buf = old_name;
            }
            let stash = name_buf.clone();
            ui.ctx().data_mut(|d| d.insert_temp(buf_id, stash));
        }

        // ---- tipo ----
        let mut kind = prop.kind;
        egui::ComboBox::from_id_salt(("bb_prop_kind", idx))
            .selected_text(bb_kind_label(kind))
            .show_ui(ui, |ui| {
                for k in BB_PROP_KINDS {
                    ui.selectable_value(&mut kind, k, bb_kind_label(k));
                }
            });
        if kind != prop.kind {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                if let Some(p) = g.properties.get_mut(idx) {
                    p.kind = kind;
                    p.default = default_value_for(kind);
                }
            }
            return; // el valor por defecto ya se reinició; el editor se redibuja el próximo frame
        }

        // ---- valor por defecto ----
        let mut new_default: Option<PropertyValue> = None;
        match prop.kind {
            PropertyKind::Float => {
                let mut v = match prop.default {
                    PropertyValue::Float(v) => v,
                    _ => 0.0,
                };
                if ui.add(egui::DragValue::new(&mut v).speed(0.01)).changed() {
                    new_default = Some(PropertyValue::Float(v));
                }
            }
            PropertyKind::Color => {
                let c = match prop.default {
                    PropertyValue::Color(c) => c,
                    _ => [0.0, 0.0, 0.0, 1.0],
                };
                let mut v = c;
                if edit_color_default(ui, &mut v) {
                    new_default = Some(PropertyValue::Color(v));
                }
            }
            PropertyKind::Vec2 => {
                let mut v = match prop.default {
                    PropertyValue::Vec2(v) => v,
                    _ => [0.0; 2],
                };
                let mut changed = false;
                ui.horizontal(|ui| {
                    for c in v.iter_mut() {
                        changed |= ui.add(egui::DragValue::new(c).speed(0.01)).changed();
                    }
                });
                if changed {
                    new_default = Some(PropertyValue::Vec2(v));
                }
            }
            PropertyKind::Vec3 => {
                let mut v = match prop.default {
                    PropertyValue::Vec3(v) => v,
                    _ => [0.0; 3],
                };
                let mut changed = false;
                ui.horizontal(|ui| {
                    for c in v.iter_mut() {
                        changed |= ui.add(egui::DragValue::new(c).speed(0.01)).changed();
                    }
                });
                if changed {
                    new_default = Some(PropertyValue::Vec3(v));
                }
            }
            PropertyKind::Vec4 => {
                let mut v = match prop.default {
                    PropertyValue::Vec4(v) => v,
                    _ => [0.0; 4],
                };
                let mut changed = false;
                ui.horizontal(|ui| {
                    for c in v.iter_mut() {
                        changed |= ui.add(egui::DragValue::new(c).speed(0.01)).changed();
                    }
                });
                if changed {
                    new_default = Some(PropertyValue::Vec4(v));
                }
            }
            PropertyKind::Texture2D => {
                let mut path = match &prop.default {
                    PropertyValue::Texture(s) => s.clone(),
                    _ => String::new(),
                };
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut path)
                        .hint_text("ruta de textura…")
                        .desired_width(f32::INFINITY),
                );
                if resp.changed() {
                    new_default = Some(PropertyValue::Texture(path));
                }
            }
            PropertyKind::Bool => {
                let mut v = match prop.default {
                    PropertyValue::Bool(b) => b,
                    _ => false,
                };
                if ui.checkbox(&mut v, "").changed() {
                    new_default = Some(PropertyValue::Bool(v));
                }
            }
        }

        // R5-D2: el valor por defecto cambia cada frame mientras se
        // arrastra un DragValue o el selector de color: un solo paso por
        // sesión de edición, no uno por frame.
        if let Some(d) = new_default {
            if !self.edicion_valor_prop_activa {
                self.hist_push();
                self.edicion_valor_prop_activa = true;
            }
            if let Some(g) = self.graph_mut() {
                if let Some(p) = g.properties.get_mut(idx) {
                    p.default = d;
                }
            }
        } else {
            self.edicion_valor_prop_activa = false;
        }
    }

    /// Editor del global seleccionado en el blackboard.
    fn render_global_editor(&mut self, ui: &mut Ui) {
        let Some(idx) = self.bb_sel_global else { return };
        let Some(decl) = self
            .graphs
            .get(self.current)
            .and_then(|g| g.globals.get(idx).cloned())
        else {
            self.bb_sel_global = None;
            return;
        };

        ui.label(egui::RichText::new("Global").size(12.0).strong());

        // ---- nombre ----
        let buf_id = egui::Id::new(("bb_global_name", idx));
        let mut name_buf: String = ui.ctx().data(|d| d.get_temp(buf_id))
            .unwrap_or_else(|| decl.name.clone());
        let mut commit = false;
        ui.horizontal(|ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut name_buf).desired_width(150.0));
            // El búfer vive en el temp de egui y se recrea en cada frame:
            // sin guardarlo en cada cambio, lo tecleado se pierde en el
            // frame siguiente (defecto cazado por el test físico de R5-B).
            if resp.changed() {
                let stash = name_buf.clone();
                ui.ctx().data_mut(|d| d.insert_temp(buf_id, stash));
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            commit = ui.button("Renombrar").clicked() || enter;
        });
        if commit {
            let new_name = name_buf.trim().to_string();
            let old_name = decl.name.clone();
            let duplicated = self.graphs.get(self.current).is_some_and(|g| {
                g.globals
                    .iter()
                    .enumerate()
                    .any(|(j, d)| j != idx && d.name == new_name)
            });
            if validate_user_global_name(&new_name).is_ok() && !duplicated {
                if new_name != old_name {
                    self.hist_push();
                    if let Some(g) = self.graph_mut() {
                        rename_global(g, &old_name, &new_name);
                    }
                }
                name_buf = new_name;
            } else {
                self.status = Some("❌ Nombre de global no válido, reservado o duplicado".into());
                name_buf = old_name;
            }
            let stash = name_buf.clone();
            ui.ctx().data_mut(|d| d.insert_temp(buf_id, stash));
        }

        // ---- tipo ----
        let mut ty = decl.ty;
        egui::ComboBox::from_id_salt(("bb_global_kind", idx))
            .selected_text(global_type_label(ty))
            .show_ui(ui, |ui| {
                for k in BB_GLOBAL_KINDS {
                    ui.selectable_value(&mut ty, k, global_type_label(k));
                }
            });
        if ty != decl.ty {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                if let Some(d) = g.globals.get_mut(idx) {
                    d.ty = ty;
                }
            }
        }
    }

    /// Editor de la keyword seleccionada en el blackboard.
    fn render_keyword_editor(&mut self, ui: &mut Ui) {
        let Some(idx) = self.bb_sel_kw else { return };
        let Some(kw) = self
            .graphs
            .get(self.current)
            .and_then(|g| g.keywords.get(idx).cloned())
        else {
            self.bb_sel_kw = None;
            return;
        };

        ui.label(RichText::new("Keyword").size(12.0).strong());

        // ---- referencia ----
        let ref_id = egui::Id::new(("bb_kw_ref", idx));
        let mut ref_buf: String = ui
            .ctx()
            .data(|d| d.get_temp(ref_id))
            .unwrap_or_else(|| kw.reference.clone());
        let mut commit = false;
        ui.horizontal(|ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut ref_buf).desired_width(150.0));
            // Como en el editor de propiedades: persistir en cada cambio,
            // si no lo tecleado se borra en el frame siguiente.
            if resp.changed() {
                let stash = ref_buf.clone();
                ui.ctx().data_mut(|d| d.insert_temp(ref_id, stash));
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            commit = ui.button("Renombrar").clicked() || enter;
        });
        if commit {
            let new_ref = ref_buf.trim().to_string();
            let valid_ref = !new_ref.is_empty()
                && new_ref
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
                && new_ref
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            let duplicated = self.graphs.get(self.current).is_some_and(|g| {
                g.keywords
                    .iter()
                    .enumerate()
                    .any(|(j, k)| j != idx && k.reference == new_ref)
            });
            if new_ref == kw.reference || (valid_ref && !duplicated) {
                if new_ref != kw.reference {
                    self.hist_push();
                    if let Some(g) = self.graph_mut() {
                        if let Some(k) = g.keywords.get_mut(idx) {
                            k.reference = new_ref.clone();
                        }
                    }
                }
                ref_buf = new_ref;
            } else {
                self.status = Some("❌ Referencia no válida o duplicada".into());
                ref_buf = kw.reference.clone();
            }
            let stash = ref_buf.clone();
            ui.ctx().data_mut(|d| d.insert_temp(ref_id, stash));
        }

        match &kw.kind {
            KeywordKind::Boolean { default } => {
                let mut active = *default;
                if ui.checkbox(&mut active, "Activa por defecto").changed() {
                    self.hist_push();
                    if let Some(g) = self.graph_mut() {
                        if let Some(k) = g.keywords.get_mut(idx) {
                            k.kind = KeywordKind::Boolean { default: active };
                        }
                    }
                }
            }
            KeywordKind::Enum { values, default } => {
                // Valores separados por comas; «Aplicar» valida y repara el default.
                // El búfer vive en el temp de egui (si no, lo tecleado se
                // borra en el frame siguiente, como el nombre).
                let values_id = egui::Id::new(("bb_kw_values", idx));
                let mut values_buf: String = ui
                    .ctx()
                    .data(|d| d.get_temp(values_id))
                    .unwrap_or_else(|| values.join(", "));
                let mut apply = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut values_buf)
                            .hint_text("valores, separados por comas")
                            .desired_width(160.0),
                    );
                    if resp.changed() {
                        let stash = values_buf.clone();
                        ui.ctx().data_mut(|d| d.insert_temp(values_id, stash));
                    }
                    apply = ui.button("Aplicar valores").clicked();
                });
                if apply {
                    let mut cleaned: Vec<String> = values_buf
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    // Sin duplicados, conservando el orden.
                    let mut seen = std::collections::HashSet::new();
                    cleaned.retain(|v| seen.insert(v.clone()));
                    if cleaned.len() >= 2 {
                        let new_default = if cleaned.contains(default) {
                            default.clone()
                        } else {
                            cleaned[0].clone()
                        };
                        self.hist_push();
                        if let Some(g) = self.graph_mut() {
                            if let Some(k) = g.keywords.get_mut(idx) {
                                k.kind = KeywordKind::Enum { values: cleaned, default: new_default };
                            }
                        }
                        // Los valores ya están en el grafo: el búfer queda obsoleto.
                        ui.ctx().data_mut(|d| {
                            let _ = d.remove_temp::<String>(values_id);
                        });
                    } else {
                        self.status = Some("❌ Una keyword enum necesita al menos 2 valores".into());
                    }
                }
                // Valor por defecto (se lee de nuevo tras un posible «Aplicar»).
                if let Some(KeywordKind::Enum { values, default }) = self
                    .graphs
                    .get(self.current)
                    .and_then(|g| g.keywords.get(idx))
                    .map(|k| &k.kind)
                {
                    let mut def = default.clone();
                    egui::ComboBox::from_id_salt(("bb_kw_default", idx))
                        .selected_text(def.clone())
                        .show_ui(ui, |ui| {
                            for v in values {
                                ui.selectable_value(&mut def, v.clone(), v);
                            }
                        });
                    if def != *default {
                        self.hist_push();
                        if let Some(g) = self.graph_mut() {
                            if let Some(k) = g.keywords.get_mut(idx) {
                                if let KeywordKind::Enum { default: d, .. } = &mut k.kind {
                                    *d = def;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Inspector del grupo seleccionado (R5-D3): título, pertenencia y borrado.
    fn render_inspector_grupo(&mut self, ui: &mut Ui) {
        let Some(gi) = self.selected_group else {
            return;
        };
        let cur = self.current;
        if self.graphs.get(cur).is_none_or(|g| gi >= g.groups.len()) {
            self.selected_group = None;
            ui.label("El grupo seleccionado ya no existe.");
            return;
        }
        ui.label(
            RichText::new("Grupo")
                .size(15.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(6.0);

        let mut titulo = self.graphs[cur].groups[gi].title.clone();
        let resp = ui.add(egui::TextEdit::singleline(&mut titulo));
        if resp.changed() {
            if !self.edicion_presentacion_activa {
                self.hist_push();
                self.edicion_presentacion_activa = true;
            }
            self.graphs[cur].groups[gi].title = titulo;
        } else if self.edicion_presentacion_activa {
            self.edicion_presentacion_activa = false;
        }

        // Geometría del grupo (solo lectura; el tamaño se cambia con el asa
        // del lienzo y la posición arrastrando la barra de título).
        if let Some(rect) = grupo_rect(&self.graphs[cur], gi) {
            ui.label(
                RichText::new(format!(
                    "Posición {:.0}, {:.0} — tamaño {:.0} × {:.0}",
                    rect[0], rect[1], rect[2], rect[3]
                ))
                .size(12.0)
                .color(Color32::from_rgb(170, 175, 185)),
            );
        }

        let sel = self.selected;
        let pertenece = sel
            .map(|id| self.graphs[cur].groups[gi].nodes.contains(&id))
            .unwrap_or(false);

        if ui
            .add_enabled(
                sel.is_some() && !pertenece,
                egui::Button::new("＋ nodo seleccionado al grupo"),
            )
            .clicked()
        {
            if let Some(id) = sel {
                self.hist_push();
                self.graphs[cur].groups[gi].nodes.push(id);
            }
        }
        if ui
            .add_enabled(
                sel.is_some() && pertenece,
                egui::Button::new("－ quitar nodo seleccionado"),
            )
            .clicked()
        {
            if let Some(id) = sel {
                self.hist_push();
                self.graphs[cur].groups[gi].nodes.retain(|n| *n != id);
            }
        }

        ui.add_space(12.0);
        if ui.button("🗑 Eliminar grupo").clicked() {
            self.hist_push();
            self.graphs[cur].groups.remove(gi);
            self.selected_group = None;
        }
    }

    /// Inspector de la nota seleccionada (R5-D3): texto y borrado.
    fn render_inspector_nota(&mut self, ui: &mut Ui) {
        let Some(ni) = self.selected_note else {
            return;
        };
        let cur = self.current;
        if self.graphs.get(cur).is_none_or(|g| ni >= g.notes.len()) {
            self.selected_note = None;
            ui.label("La nota seleccionada ya no existe.");
            return;
        }
        ui.label(
            RichText::new("Nota")
                .size(15.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(6.0);

        let mut texto = self.graphs[cur].notes[ni].text.clone();
        let resp = ui.add(egui::TextEdit::multiline(&mut texto).desired_rows(3));
        if resp.changed() {
            if !self.edicion_presentacion_activa {
                self.hist_push();
                self.edicion_presentacion_activa = true;
            }
            self.graphs[cur].notes[ni].text = texto;
        } else if self.edicion_presentacion_activa {
            self.edicion_presentacion_activa = false;
        }

        ui.add_space(12.0);
        if ui.button("🗑 Eliminar nota").clicked() {
            self.hist_push();
            self.graphs[cur].notes.remove(ni);
            self.selected_note = None;
        }
    }

    fn render_inspector(&mut self, ui: &mut Ui) {
        // R5-D3: grupo/nota seleccionados tienen su propia sección; el
        // inspector de nodo solo corre cuando hay un nodo seleccionado
        // (seleccionar un grupo o una nota limpia `selected`, así que sin
        // este desvío sus secciones nunca se verían).
        if self.selected_group.is_some() {
            self.render_inspector_grupo(ui);
            return;
        }
        if self.selected_note.is_some() {
            self.render_inspector_nota(ui);
            return;
        }
        ui.label(RichText::new("Nodo").size(15.0).strong().color(Color32::WHITE));
        ui.add_space(6.0);
        let Some(sel_id) = self.selected else {
            ui.label(RichText::new("Haz clic en un nodo del lienzo para editarlo. Arrástralo para moverlo.").size(12.0).color(Color32::from_rgb(170, 175, 185)));
            return;
        };
        let graph = match self.graphs.get(self.current) {
            Some(g) => g.clone(),
            None => return,
        };
        let Some(node_snapshot) = graph.nodes.iter().find(|n| n.id == sel_id).cloned() else {
            ui.label("El nodo seleccionado ya no existe.");
            return;
        };

        ui.label(RichText::new(format!("{}  #{}", kind_label(&node_snapshot.kind), sel_id)).strong());
        ui.add_space(6.0);

        // ----- Propiedades del nodo -----
        let mut prop_edit: Option<NodeKind> = None;
        match &node_snapshot.kind {
            NodeKind::Color { rgba } => {
                // R9 (G6): mismo picker sin premultiplicar que el default
                // de propiedad (el modo «Additive» ponía el alfa a 0 y el
                // RGB se perdía al reconstruir el Color32 cada frame).
                let mut v = *rgba;
                if edit_color_default(ui, &mut v) {
                    prop_edit = Some(NodeKind::Color { rgba: v });
                }
            }
            NodeKind::Float { value } => {
                let mut v = *value;
                if ui.add(egui::DragValue::new(&mut v).speed(0.01).prefix("valor: ")).changed() {
                    prop_edit = Some(NodeKind::Float { value: v });
                }
            }
            NodeKind::TextureSample { slot, hex_tiling } => {
                // Selector de slot + hex-tiling (R6-C). La validación del
                // slot (propiedad Texture2D existente) la hace el core al
                // compilar; aquí solo se elige.
                let mut nuevo_slot = *slot;
                let mut nuevo_hex = *hex_tiling;
                let etiqueta_slot = |s: u32| -> String {
                    if s == 0 {
                        "0 = base".to_string()
                    } else {
                        format!("{s} = prop. Texture2D nº {}", s - 1)
                    }
                };
                egui::ComboBox::from_id_salt(("texture_sample_slot", sel_id))
                    .selected_text(etiqueta_slot(nuevo_slot))
                    .show_ui(ui, |ui| {
                        for s in 0..=3u32 {
                            ui.selectable_value(&mut nuevo_slot, s, etiqueta_slot(s));
                        }
                    });
                ui.checkbox(&mut nuevo_hex, "Hex-tiling (muestreo estocástico)");
                ui.small("Rompe la repetición al tilear; 3 muestras por píxel.");
                if nuevo_slot != *slot || nuevo_hex != *hex_tiling {
                    prop_edit = Some(NodeKind::TextureSample {
                        slot: nuevo_slot,
                        hex_tiling: nuevo_hex,
                    });
                }
            }
            NodeKind::Global { name } => {
                // Selector con los globales declarados (R6-B): la
                // declaración se crea en el blackboard; aquí solo se elige.
                let declared: Vec<String> = graph
                    .globals
                    .iter()
                    .map(|d| d.name.clone())
                    .collect();
                let mut current = name.clone();
                egui::ComboBox::from_id_salt("inspector_global_name")
                    .selected_text(if current.is_empty() { "Elige un global…" } else { current.as_str() })
                    .show_ui(ui, |ui| {
                        for d in &declared {
                            ui.selectable_value(&mut current, d.clone(), d.as_str());
                        }
                    });
                if current != *name {
                    prop_edit = Some(NodeKind::Global { name: current });
                }
                // Aviso en línea (el error de compilación ya lo muestra
                // `compile_current` en el estado; aquí solo se anticipa).
                let decl = graph.globals.iter().find(|d| d.name == *name);
                match decl {
                    None if !name.is_empty() => {
                        ui.label(RichText::new(format!("⚠ '{name}' no está declarado en Globales: el grafo no compilará.")).color(Color32::from_rgb(255, 180, 80)));
                    }
                    Some(d) if d.ty == GlobalType::Texture => {
                        ui.label(format!("Tipo: {} (entrada UV → vec4; sin publicar se lee blanca)", global_type_label(d.ty)));
                    }
                    Some(d) => {
                        ui.label(format!("Tipo: {}", global_type_label(d.ty)));
                    }
                    None => {
                        ui.label("Elige el global que leerá este nodo (se declara en Globales).");
                    }
                }
            }
            NodeKind::Smoothstep { edge0, edge1 } => {
                let (mut e0, mut e1) = (*edge0, *edge1);
                let mut changed = false;
                changed |= ui.add(egui::DragValue::new(&mut e0).speed(0.01).prefix("borde 0: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut e1).speed(0.01).prefix("borde 1: ")).changed();
                if changed {
                    prop_edit = Some(NodeKind::Smoothstep { edge0: e0, edge1: e1 });
                }
            }
            NodeKind::RadialUv { edge0, edge1 } => {
                // Los bordes de la caída radial del alfa: distancia a
                // la UV centrada (0 = centro, 1 = círculo inscrito).
                let (mut e0, mut e1) = (*edge0, *edge1);
                let mut changed = false;
                changed |= ui.add(egui::DragValue::new(&mut e0).speed(0.01).prefix("borde 0: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut e1).speed(0.01).prefix("borde 1: ")).changed();
                if changed {
                    prop_edit = Some(NodeKind::RadialUv { edge0: e0, edge1: e1 });
                }
            }
            NodeKind::Fresnel { power } => {
                let mut p = *power;
                if ui.add(egui::DragValue::new(&mut p).speed(0.1).range(0.0..=8.0).prefix("potencia: ")).changed() {
                    prop_edit = Some(NodeKind::Fresnel { power: p });
                }
            }
            NodeKind::ValueNoise { scale } => {
                let mut s = *scale;
                if ui.add(egui::DragValue::new(&mut s).speed(0.1).range(0.1..=64.0).prefix("escala: ")).changed() {
                    prop_edit = Some(NodeKind::ValueNoise { scale: s });
                }
            }
            NodeKind::GradientNoise { scale } => {
                let mut s = *scale;
                if ui.add(egui::DragValue::new(&mut s).speed(0.1).range(0.1..=64.0).prefix("escala: ")).changed() {
                    prop_edit = Some(NodeKind::GradientNoise { scale: s });
                }
            }
            NodeKind::FbmNoise { scale, octaves, lacunarity, gain } => {
                let (mut s, mut o, mut l, mut g) = (*scale, *octaves, *lacunarity, *gain);
                let mut changed = false;
                changed |= ui.add(egui::DragValue::new(&mut s).speed(0.1).range(0.1..=64.0).prefix("escala: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut o).speed(0.1).range(1..=6).prefix("octavas: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut l).speed(0.01).range(1.0..=4.0).prefix("lagunaridad: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut g).speed(0.01).range(0.0..=1.0).prefix("ganancia: ")).changed();
                if changed {
                    prop_edit = Some(NodeKind::FbmNoise { scale: s, octaves: o, lacunarity: l, gain: g });
                }
            }
            NodeKind::Clamp { min, max } => {
                let (mut lo, mut hi) = (*min, *max);
                let mut changed = false;
                changed |= ui.add(egui::DragValue::new(&mut lo).speed(0.01).prefix("mín: ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut hi).speed(0.01).prefix("máx: ")).changed();
                if changed {
                    prop_edit = Some(NodeKind::Clamp { min: lo, max: hi });
                }
            }
            NodeKind::Power { exponent } => {
                let mut e = *exponent;
                if ui.add(egui::DragValue::new(&mut e).speed(0.05).prefix("exponente: ")).changed() {
                    prop_edit = Some(NodeKind::Power { exponent: e });
                }
            }
            NodeKind::Step { edge } => {
                let mut e = *edge;
                if ui.add(egui::DragValue::new(&mut e).speed(0.01).prefix("borde: ")).changed() {
                    prop_edit = Some(NodeKind::Step { edge: e });
                }
            }
            NodeKind::Position { axis, space } => {
                // El eje que expone el nodo: un componente (float) o la
                // posición completa (vec3). Solo etapa de vértices.
                let mut a = *axis;
                egui::ComboBox::from_id_salt(("sg_axis", sel_id))
                    .selected_text(match a {
                        PositionAxis::X => "eje X (float)",
                        PositionAxis::Y => "eje Y (float)",
                        PositionAxis::Z => "eje Z (float)",
                        PositionAxis::All => "XYZ (vec3)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut a, PositionAxis::X, "eje X (float)");
                        ui.selectable_value(&mut a, PositionAxis::Y, "eje Y (float)");
                        ui.selectable_value(&mut a, PositionAxis::Z, "eje Z (float)");
                        ui.selectable_value(&mut a, PositionAxis::All, "XYZ (vec3)");
                    });
                if a != *axis {
                    prop_edit = Some(NodeKind::Position { axis: a, space: *space });
                }
            }
            NodeKind::InteractionPoint { component } => {
                // Qué entrega el nodo: el vec4 crudo, un componente o las
                // distancias con signo al punto (menos el radio). Vale en
                // vértices y en fragmento.
                let mut c = *component;
                egui::ComboBox::from_id_salt(("sg_inter", sel_id))
                    .selected_text(match c {
                        InteractionComponent::All => "XYZR (vec4)",
                        InteractionComponent::X => "X (float)",
                        InteractionComponent::Y => "Y (float)",
                        InteractionComponent::Z => "Z (float)",
                        InteractionComponent::Radius => "radio (float)",
                        InteractionComponent::Distance => "distancia 3D − radio",
                        InteractionComponent::DistanceXZ => "distancia XZ − radio",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c, InteractionComponent::All, "XYZR (vec4)");
                        ui.selectable_value(&mut c, InteractionComponent::X, "X (float)");
                        ui.selectable_value(&mut c, InteractionComponent::Y, "Y (float)");
                        ui.selectable_value(&mut c, InteractionComponent::Z, "Z (float)");
                        ui.selectable_value(&mut c, InteractionComponent::Radius, "radio (float)");
                        ui.selectable_value(&mut c, InteractionComponent::Distance, "distancia 3D − radio");
                        ui.selectable_value(&mut c, InteractionComponent::DistanceXZ, "distancia XZ − radio");
                    });
                if c != *component {
                    prop_edit = Some(NodeKind::InteractionPoint { component: c });
                }
            }
            _ => {
                ui.label(RichText::new("Sin propiedades editables.").size(12.0).color(Color32::from_rgb(170, 175, 185)));
            }
        }
        // R5-D2: como el valor por defecto de propiedades, los parámetros
        // con DragValue cambian cada frame mientras se arrastran: un solo
        // paso por sesión de edición.
        if let Some(kind) = prop_edit {
            if !self.edicion_inspector_activa {
                self.hist_push();
                self.edicion_inspector_activa = true;
            }
            if let Some(g) = self.graph_mut() {
                if let Some(n) = g.nodes.iter_mut().find(|n| n.id == sel_id) {
                    n.kind = kind;
                }
            }
        } else {
            self.edicion_inspector_activa = false;
        }

        // ----- Cableado de entradas -----
        let inputs = kind_inputs(&node_snapshot.kind);
        if !inputs.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new("Entradas").strong());
            // (entrada, nuevo origen o None para desconectar)
            let mut rewires: Vec<(String, Option<u32>)> = Vec::new();
            for input in inputs {
                let current_src = graph
                    .edges
                    .iter()
                    .find(|e| e.to_node == sel_id && e.to_input == *input)
                    .map(|e| e.from_node);
                let src_label = |id: Option<u32>| -> String {
                    match id {
                        Some(src) => graph
                            .nodes
                            .iter()
                            .find(|n| n.id == src)
                            .map(|n| format!("{} #{}", kind_label(&n.kind), src))
                            .unwrap_or_else(|| format!("#{src}")),
                        None => "— sin conectar —".to_string(),
                    }
                };
                ui.horizontal(|ui| {
                    ui.label(format!("{input}:"));
                    egui::ComboBox::from_id_salt(("sg_wire", sel_id, *input))
                        .selected_text(src_label(current_src))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(current_src.is_none(), "— sin conectar —").clicked() {
                                rewires.push((input.to_string(), None));
                            }
                            for other in &graph.nodes {
                                if other.id == sel_id {
                                    continue;
                                }
                                let label = format!("{} #{}", kind_label(&other.kind), other.id);
                                if ui.selectable_label(current_src == Some(other.id), label).clicked() {
                                    rewires.push((input.to_string(), Some(other.id)));
                                }
                            }
                        });
                });
            }
            if !rewires.is_empty() {
                self.hist_push();
                if let Some(g) = self.graph_mut() {
                    for (input, src) in rewires {
                        g.edges.retain(|e| !(e.to_node == sel_id && e.to_input == input));
                        if let Some(from_node) = src {
                            g.edges.push(GraphEdge { from_node, to_node: sel_id, to_input: input, from_output: String::new() });
                        }
                    }
                }
            }
        }

        // ----- Eliminar -----
        ui.add_space(12.0);
        if !matches!(node_snapshot.kind, NodeKind::Output) && ui.button("🗑 Eliminar nodo").clicked() {
            self.hist_push();
            if let Some(g) = self.graph_mut() {
                g.nodes.retain(|n| n.id != sel_id);
                g.edges.retain(|e| e.from_node != sel_id && e.to_node != sel_id);
            }
            self.selected = None;
        }
    }

    fn add_node(&mut self, kind: NodeKind) {
        if let Some(g) = self.graphs.get(self.current) {
            let offset = (g.nodes.len() % 6) as f32 * 26.0;
            self.add_node_at(kind, [60.0 + offset, 60.0 + offset]);
        }
    }

    /// Crea un nodo `Property` que lee la propiedad declarada `name`, en
    /// el centro del lienzo, y lo selecciona (R5-B, desde el blackboard).
    fn add_property_node(&mut self, name: &str) {
        self.add_node_at(
            NodeKind::Property { name: name.to_string() },
            [CANVAS_W / 2.0, CANVAS_H / 2.0],
        );
    }

    /// Crea un nodo `Global` que lee el global declarado `name`, en
    /// el centro del lienzo, y lo selecciona (R6-B, desde el blackboard).
    fn add_global_node(&mut self, name: &str) {
        self.add_node_at(
            NodeKind::Global { name: name.to_string() },
            [CANVAS_W / 2.0, CANVAS_H / 2.0],
        );
    }

    /// Crea un nodo en una posición del lienzo y lo selecciona.
    /// R5-D2: el `push()` vive aquí (única vía de creación de nodos), así
    /// todos los llamadores (menú de cable, «＋ Añadir nodo», blackboard)
    /// quedan cubiertos con exactamente un paso por nodo creado.
    fn add_node_at(&mut self, kind: NodeKind, position: [f32; 2]) -> Option<u32> {
        self.hist_push();
        let g = self.graph_mut()?;
        let next_id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        g.nodes.push(GraphNode { id: next_id, kind, position });
        self.selected = Some(next_id);
        Some(next_id)
    }

    /// Sección «Vista previa» de la columna derecha (R5-C): la textura que
    /// dibuja C2, su estado y el botón de regeneración manual.
    fn render_preview(&mut self, ui: &mut Ui, preview_texture_id: Option<egui::TextureId>) {
        ui.heading("Vista previa");
        let ancho = ui.available_width().clamp(1.0, 250.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ancho, 190.0), egui::Sense::hover());
        if let Some(id) = preview_texture_id {
            let textura = egui::load::SizedTexture::new(id, rect.size());
            egui::Image::from_texture(textura).paint_at(ui, rect);
        } else {
            ui.painter()
                .rect_filled(rect, 4.0, egui::Color32::from_gray(24));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Vista previa no disponible",
                egui::FontId::proportional(12.0),
                egui::Color32::GRAY,
            );
        }
        ui.separator();
        let estado = match self.preview_status {
            PreviewStatus::SinGrafo => "sin grafo".to_owned(),
            PreviewStatus::SinSpv => "sin .spv — pulsa Regenerar".to_owned(),
            PreviewStatus::Desactualizado => "desactualizado".to_owned(),
            PreviewStatus::Listo => self
                .current_graph_name()
                .unwrap_or_else(|| "listo".to_owned()),
            PreviewStatus::SinCompilador => "sin compilador SPIR-V".to_owned(),
        };
        ui.label(estado);
        // R9 (G4): el error del debounce, si lo hay, se muestra para que
        // el usuario sepa por qué no recompila.
        if let Some(err) = &self.preview_last_error {
            ui.label(
                RichText::new(err)
                    .color(Color32::from_rgb(255, 120, 120))
                    .small(),
            );
        }
        if ui.button("Regenerar .spv").clicked() {
            self.preview_regen_requested = true;
            self.preview_status = PreviewStatus::Desactualizado;
        }
    }

    fn actualizar_estado_preview(&mut self) {
        let Some(graph) = self.graphs.get(self.current) else {
            self.preview_status = PreviewStatus::SinGrafo;
            self.preview_last_edit = None;
            return;
        };
        let hash = Self::preview_graph_hash(graph);
        // Solo marcamos una edición nueva si no hay un debounce en curso.
        if hash != self.preview_last_hash && self.preview_last_edit.is_none() {
            self.preview_dirty = true;
            self.preview_last_edit = Some(std::time::Instant::now());
            self.preview_status = PreviewStatus::Desactualizado;
        }
    }

    fn maybe_request_preview_regen(&mut self) {
        // El debounce se completa por su propio temporizador, NO por el
        // flag sucio: el enganche dibuja y marca limpio en cuanto ve
        // `preview_dirty`, antes de que pasen los 500 ms. Con el retorno
        // temprano por `!preview_dirty` el debounce quedaba atascado para
        // siempre (last_edit en Some, last_hash sin actualizar): jamás se
        // regeneraba el .spv y al cambiar de grafo no se redibujaba. El
        // físico de R5-C lo cazó: esfera azul de 'agua' con tinte_demo
        // seleccionado y ni una línea R5-C en el log.
        let Some(last_edit) = self.preview_last_edit else {
            return;
        };
        if last_edit.elapsed() < std::time::Duration::from_millis(500) {
            return;
        }
        let Some(graph) = self.resolved_current_graph() else {
            self.preview_status = PreviewStatus::SinGrafo;
            return;
        };
        // R9 (G4): si este grafo ya falló, no recompilar en bucle: solo se
        // reintenta cuando cambia su huella (la próxima edición rearma el
        // debounce desde `actualizar_estado_preview`).
        let fp = Self::preview_graph_hash(self.graphs.get(self.current).unwrap_or(&graph));
        if !self.regen_gate.should_try(fp) {
            self.preview_last_hash = fp;
            self.preview_last_edit = None;
            return;
        }
        // R8: si el grafo usa subgrafos, el que se compila es el expandido.
        let compilable = Self::expandir_para_compilar(&graph)
            .and_then(|g| g.compile_fragment().map(|_| ()).map_err(|e| e.to_string()));
        if let Err(e) = compilable {
            self.preview_status = PreviewStatus::Desactualizado;
            self.preview_last_error = Some(e);
            self.regen_gate.record(fp, false);
            // Sin rearmar: la próxima edición rearma el debounce y la
            // guarda deja pasar el reintento porque la huella cambió.
            self.preview_last_hash = fp;
            self.preview_last_edit = None;
            return;
        }
        self.preview_last_error = None;
        self.regen_gate.record(fp, true);
        self.reregister_current_schema();
        self.preview_regen_requested = true;
        self.preview_last_hash = self
            .graphs
            .get(self.current)
            .map(Self::preview_graph_hash)
            .unwrap_or(self.preview_last_hash);
        self.preview_last_edit = None;
    }

    /// El grafo actual con su vínculo resuelto, como lo edita el panel
    /// (R4-B: un vínculo se edita resuelto; el archivo en disco conserva
    /// el vínculo HASTA que se guarda: `resolve_link` deja `link = None`
    /// y `save_current` escribe el resuelto, así que guardar un grafo
    /// vinculado lo aplana a copia v2 — comportamiento preexistente, no
    /// de este paquete. R5-D1: `groups`/`notes` viven en el resuelto y
    /// persisten con `save_current` como cualquier otro campo.)
    fn resolved_current_graph(&self) -> Option<ShaderGraph> {
        let graph = self.graphs.get(self.current)?.clone();
        if graph.link.is_some() {
            Some(graph.resolve_link().map(|(r, _)| r).unwrap_or(graph))
        } else {
            Some(graph)
        }
    }

    /// R5-D1 — copia del grafo sin los campos que no afectan al shader.
    /// Se vacían con `clear()` en vez de reconstruir: se conserva todo lo
    /// demás tal cual (orden de nodos/vínculos incluido), así el hash solo
    /// cambia si cambia algo compilable.
    fn grafo_sin_presentacion(graph: &ShaderGraph) -> ShaderGraph {
        let mut proyeccion = graph.clone();
        proyeccion.groups.clear();
        proyeccion.notes.clear();
        proyeccion
    }

    // Hash barato sobre el JSON serializado del grafo: detecta cambios en
    // nodos, cables, propiedades y keywords sin marcar cada mutación a mano.
    // R5-D1: se hashea una PROYECCIÓN sin `groups`/`notes` (metadatos de
    // presentación que no afectan al shader): si no, arrastrar un grupo o
    // teclear una nota dispararía el debounce y regeneraría el `.spv`.
    fn preview_graph_hash(graph: &ShaderGraph) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let proyeccion = Self::grafo_sin_presentacion(graph);
        match serde_json::to_string(&proyeccion) {
            Ok(json) => json.hash(&mut hasher),
            Err(_) => {
                graph.name.hash(&mut hasher);
                graph.nodes.len().hash(&mut hasher);
                graph.edges.len().hash(&mut hasher);
                graph.properties.len().hash(&mut hasher);
                graph.keywords.len().hash(&mut hasher);
                graph.groups.len().hash(&mut hasher);
                graph.notes.len().hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Re-registra esquema y pases del grafo actual en memoria (R5-C).
    /// OBLIGATORIO tras editar: si se añade una propiedad y no se
    /// re-registra el esquema, el preview no dibuja nada (lección R4-B).
    /// Mismo patrón que `preparar_assets`: nombre + propiedades, y pases
    /// efectivos del grafo.
    fn reregister_current_schema(&self) {
        let Some(graph) = self.resolved_current_graph() else {
            return;
        };
        glass_core::shader_graph::register_graph_schema(
            graph.name.clone(),
            graph.properties.clone(),
        );
        glass_core::shader_graph::register_graph_passes(
            graph.name.clone(),
            graph.effective_passes(),
        );
    }

    pub fn current_graph_name(&self) -> Option<String> {
        self.graphs.get(self.current).map(|graph| graph.name.clone())
    }

    /// El grafo actual en memoria, con su vínculo resuelto (R5-C): lo usa
    /// C2 para regenerar el `.spv` sin reconstruirlo desde el registro.
    pub fn current_graph(&self) -> Option<ShaderGraph> {
        self.resolved_current_graph()
    }

    pub fn preview_dirty(&self) -> bool {
        self.preview_dirty
    }

    pub fn mark_preview_clean(&mut self) {
        self.preview_dirty = false;
        self.preview_status = PreviewStatus::Listo;
    }

    pub fn regen_requested(&self) -> bool {
        self.preview_regen_requested
    }

    pub fn take_regen_request(&mut self) -> bool {
        let requested = self.preview_regen_requested;
        self.preview_regen_requested = false;
        requested
    }

    pub fn set_preview_no_compiler(&mut self) {
        self.preview_status = PreviewStatus::SinCompilador;
    }

    pub fn set_preview_no_spv(&mut self) {
        self.preview_status = PreviewStatus::SinSpv;
    }

    fn save_current(&mut self) {
        let Some(g) = self.graphs.get(self.current) else { return };
        let dir = std::path::Path::new("assets/shader_graphs");
        let path = dir.join(format!("{}.graph.json", g.name));
        let result = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, g.to_json()));
        if result.is_ok() {
            self.reregister_current_schema();
        }
        self.status = Some(match result {
            Ok(_) => format!("💾 Grafo guardado en {}", path.display()),
            Err(e) => format!("❌ No se pudo guardar: {e}"),
        });
    }

    /// R8: expande los nodos `SubGraph` de `g` contra la librería en disco
    /// (proyecto y motor, las rutas que ya usa este panel) para compilarlo;
    /// el grafo guardado conserva sus nodos `SubGraph`.
    fn expandir_para_compilar(g: &ShaderGraph) -> Result<ShaderGraph, String> {
        let proyecto = std::path::Path::new("assets/shader_graphs");
        let libreria = std::path::Path::new("assets/engine/shader_graphs");
        g.expandir_con_libreria(&[proyecto, libreria])
            .map_err(|e| e.to_string())
    }

    fn compile_current(&mut self) {
        let Some(g) = self.graphs.get(self.current) else { return };
        // R8: si el grafo usa subgrafos, se compila el expandido.
        let expandido = match Self::expandir_para_compilar(g) {
            Ok(x) => x,
            Err(e) => {
                self.status = Some(format!("❌ Error de compilación: {e}"));
                self.glsl_preview.clear();
                return;
            }
        };
        let g = &expandido;
        // Se validan las dos etapas: un error en la sub-red de vértices
        // (p. ej. un Fresnel, no soportado ahí en v1) debe verse aquí y
        // no al generar el .spv.
        let resultado = g.compile_fragment().and_then(|frag| {
            g.compile_vertex().map(|vert| (frag, vert))
        });
        let (glsl, vert) = match resultado {
            Ok(par) => par,
            Err(e) => {
                self.status = Some(format!("❌ Error de compilación: {e}"));
                self.glsl_preview.clear();
                return;
            }
        };
        // Pases derivados del Master Stack (R2): fragmento de sombra y
        // vértice de contorno. Un fallo aquí es un fallo del grafo, no
        // algo que deba aparecer al buscar el .spv.
        let sombra = match g.compile_fragment_shadow() {
            Ok(s) => s,
            Err(e) => {
                self.status = Some(format!(
                    "❌ Error de compilación en el fragmento de sombra: {e}"
                ));
                self.glsl_preview.clear();
                return;
            }
        };
        let contorno = match g.compile_vertex_outline() {
            Ok(c) => c,
            Err(e) => {
                self.status = Some(format!(
                    "❌ Error de compilación en el vértice de contorno: {e}"
                ));
                self.glsl_preview.clear();
                return;
            }
        };
        let nota_vert = if vert.is_some() {
            " Incluye etapa de vértices (desplazamiento): su graph_<nombre>.vert.spv debe existir junto al .frag.spv."
        } else {
            ""
        };
        let nota_sombra = if sombra.is_some() {
            " Incluye fragmento de sombra (recorte alfa): su graph_<nombre>.shadow.spv debe existir junto al .frag.spv."
        } else {
            ""
        };
        let nota_contorno = if contorno.is_some() {
            " Incluye vértice de contorno: su graph_<nombre>.outline.vert.spv debe existir junto al .frag.spv."
        } else {
            ""
        };
        self.status = Some(format!("✓ El grafo compila. Para usarlo como material, su .spv debe existir en assets/shaders/ y la entidad debe llevar shader = \"graph:<nombre>\".{nota_vert}{nota_sombra}{nota_contorno}"));
        self.glsl_preview = glsl;
        self.reregister_current_schema();
        // R9 (G4): la compilación manual ignora la guarda y, si tiene
        // éxito, la despeja para el camino automático.
        if let Some(g) = self.graphs.get(self.current) {
            self.regen_gate.record(Self::preview_graph_hash(g), true);
        }
        self.preview_last_error = None;
    }}

#[cfg(test)]
mod tests_r5a1 {
    use super::*;

    #[test]
    fn output_es_sumidero_con_una_entrada_de_color() {
        let (inputs, out) = kind_ports(&NodeKind::Output);
        assert_eq!(out, None);
        assert_eq!(inputs, vec![("color", GlslType::Vec4)]);
    }

    #[test]
    fn add_tiene_dos_entradas_vec4_y_salida_vec4() {
        let (inputs, out) = kind_ports(&NodeKind::Add);
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs, vec![("a", GlslType::Vec4), ("b", GlslType::Vec4)]);
        assert_eq!(out, Some(GlslType::Vec4));
    }

    #[test]
    fn position_depende_del_eje() {
        let all = NodeKind::Position {
            axis: PositionAxis::All,
            space: PositionSpace::Object,
        };
        assert_eq!(kind_ports(&all).1, Some(GlslType::Vec3));
        assert!(kind_ports(&all).0.is_empty());

        let x = NodeKind::Position {
            axis: PositionAxis::X,
            space: PositionSpace::Object,
        };
        assert_eq!(kind_ports(&x).1, Some(GlslType::Float));
        assert!(kind_ports(&x).0.is_empty());
    }

    #[test]
    fn interaction_point_depende_de_la_componente() {
        let all = NodeKind::InteractionPoint {
            component: InteractionComponent::All,
        };
        assert_eq!(kind_ports(&all).1, Some(GlslType::Vec4));

        let dist = NodeKind::InteractionPoint {
            component: InteractionComponent::Distance,
        };
        assert_eq!(kind_ports(&dist).1, Some(GlslType::Float));
        assert!(kind_ports(&dist).0.is_empty());
    }

    #[test]
    fn altura_base_para_nodos_sin_puertos_o_con_pocos() {
        assert_eq!(node_height(&NodeKind::Float { value: 1.0 }), 46.0);
        assert_eq!(node_height(&NodeKind::Output), 46.0);
    }

    #[test]
    fn altura_crece_con_las_entradas() {
        // Combine: 4 entradas → 30 + 16 * 4 = 94
        assert_eq!(node_height(&NodeKind::Combine), 94.0);
        assert!(node_height(&NodeKind::Combine) > node_height(&NodeKind::Float { value: 1.0 }));
    }

    fn grafo_vacio() -> ShaderGraph {
        ShaderGraph::from_json(r#"{"name":"vacio","nodes":[],"edges":[]}"#)
            .expect("grafo vacío válido")
    }

    #[test]
    fn preview_empieza_sucio_y_se_limpia() {
        let mut panel = ShaderGraphEditorPanel::new();
        assert!(panel.preview_dirty());
        panel.mark_preview_clean();
        assert!(!panel.preview_dirty());
        assert_eq!(panel.preview_status, PreviewStatus::Listo);
    }

    #[test]
    fn take_regen_request_solo_una_vez() {
        let mut panel = ShaderGraphEditorPanel::new();
        panel.preview_regen_requested = true;
        assert!(panel.take_regen_request());
        assert!(!panel.take_regen_request());
    }

    #[test]
    fn hash_cambia_al_anadir_una_propiedad() {
        let vacio = grafo_vacio();
        let mut con_propiedad = grafo_vacio();
        con_propiedad.properties.push(PropertyDef {
            name: "tinte".to_string(),
            kind: PropertyKind::Color,
            default: PropertyValue::Color([1.0, 0.0, 0.0, 1.0]),
        label: None, min: None, max: None, hdr: false, tooltip: None,
        });

        assert_ne!(
            ShaderGraphEditorPanel::preview_graph_hash(&vacio),
            ShaderGraphEditorPanel::preview_graph_hash(&con_propiedad)
        );
    }

    #[test]
    fn estados_de_preview_sin_compilador_y_sin_spv() {
        let mut panel = ShaderGraphEditorPanel::new();
        panel.set_preview_no_compiler();
        assert_eq!(panel.preview_status, PreviewStatus::SinCompilador);
        panel.set_preview_no_spv();
        assert_eq!(panel.preview_status, PreviewStatus::SinSpv);
    }

    fn grafo_con_propiedades() -> ShaderGraph {
        let mut g = grafo_vacio();
        g.properties = vec![
            PropertyDef { name: "brillo".into(), kind: PropertyKind::Float, default: PropertyValue::Float(0.5), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "tinte".into(), kind: PropertyKind::Color, default: PropertyValue::Color([1.0, 0.0, 0.0, 1.0]), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "desplazamiento".into(), kind: PropertyKind::Vec3, default: PropertyValue::Vec3([0.0, 0.0, 0.0]), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "mapa".into(), kind: PropertyKind::Texture2D, default: PropertyValue::Texture(String::new()), label: None, min: None, max: None, hdr: false, tooltip: None },
        ];
        g
    }

    #[test]
    fn valid_property_name_acepta_identificadores() {
        assert!(valid_property_name("brillo"));
        assert!(valid_property_name("_privado"));
        assert!(valid_property_name("color2"));
        assert!(!valid_property_name(""));
        assert!(!valid_property_name("2color"));
        assert!(!valid_property_name("mi color"));
        assert!(!valid_property_name("con-guion"));
    }

    #[test]
    fn default_value_for_por_tipo() {
        assert_eq!(default_value_for(PropertyKind::Float), PropertyValue::Float(0.0));
        assert_eq!(default_value_for(PropertyKind::Color), PropertyValue::Color([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(default_value_for(PropertyKind::Vec2), PropertyValue::Vec2([0.0, 0.0]));
        assert_eq!(default_value_for(PropertyKind::Vec4), PropertyValue::Vec4([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(default_value_for(PropertyKind::Texture2D), PropertyValue::Texture(String::new()));
    }

    #[test]
    fn property_output_type_resuelve_por_tipo() {
        let g = grafo_con_propiedades();
        assert_eq!(property_output_type(&g, "brillo"), Some(GlslType::Float));
        assert_eq!(property_output_type(&g, "tinte"), Some(GlslType::Vec4));
        assert_eq!(property_output_type(&g, "desplazamiento"), Some(GlslType::Vec3));
        assert_eq!(property_output_type(&g, "mapa"), None);
        assert_eq!(property_output_type(&g, "no_existe"), None);
    }

    #[test]
    fn kind_ports_for_resuelve_property_y_delega_lo_demas() {
        let g = grafo_con_propiedades();
        let (inputs, out) = kind_ports_for(&g, &NodeKind::Property { name: "brillo".into() });
        assert!(inputs.is_empty());
        assert_eq!(out, Some(GlslType::Float));
        let (_, out_tex) = kind_ports_for(&g, &NodeKind::Property { name: "mapa".into() });
        assert_eq!(out_tex, None);
        let (_, out_float) = kind_ports_for(&g, &NodeKind::Float { value: 1.0 });
        assert_eq!(out_float, Some(GlslType::Float));
    }

#[test]
fn bb_kind_label_cubre_los_seis_tipos() {
    let labels: Vec<&'static str> = BB_PROP_KINDS.iter().map(|k| bb_kind_label(*k)).collect();
    assert_eq!(labels.len(), 6);
    for (i, l) in labels.iter().enumerate() {
        assert!(!l.is_empty(), "etiqueta vacía en índice {}", i);
    }
    for i in 0..labels.len() {
        for j in (i + 1)..labels.len() {
            assert_ne!(labels[i], labels[j], "etiquetas repetidas: {} y {}", labels[i], labels[j]);
        }
    }
}

#[test]
fn bb_prop_kinds_son_seis_y_en_orden() {
    assert_eq!(BB_PROP_KINDS.len(), 6);
    assert!(matches!(BB_PROP_KINDS[0], PropertyKind::Float));
    assert!(matches!(BB_PROP_KINDS[5], PropertyKind::Texture2D));
}


    #[test]
    fn renombrar_propiedad_actualiza_nodos_property() {
        let mut g = grafo_vacio();
        g.properties.push(PropertyDef {
            name: "tinte".into(),
            kind: PropertyKind::Color,
            default: PropertyValue::Color([1.0, 0.0, 0.0, 1.0]),
        label: None, min: None, max: None, hdr: false, tooltip: None,
        });
        g.nodes.push(GraphNode {
            id: 1,
            kind: NodeKind::Property { name: "tinte".into() },
            position: [0.0, 0.0],
        });
        rename_property(&mut g, "tinte", "tinte2");
        assert_eq!(g.properties[0].name, "tinte2");
        assert!(matches!(&g.nodes[0].kind, NodeKind::Property { name } if name == "tinte2"));
        // Renombrar un nombre inexistente no cambia nada.
        rename_property(&mut g, "no_existe", "otro");
        assert_eq!(g.properties[0].name, "tinte2");
        assert_eq!(g.properties.len(), 1);
    }

    #[test]
    fn rename_property_no_toca_otras_propiedades() {
        let mut g = grafo_vacio();
        g.properties.push(PropertyDef {
            name: "a".into(),
            kind: PropertyKind::Float,
            default: PropertyValue::Float(0.0),
        label: None, min: None, max: None, hdr: false, tooltip: None,
        });
        g.properties.push(PropertyDef {
            name: "b".into(),
            kind: PropertyKind::Float,
            default: PropertyValue::Float(1.0),
        label: None, min: None, max: None, hdr: false, tooltip: None,
        });
        rename_property(&mut g, "a", "a2");
        assert_eq!(g.properties[0].name, "a2");
        assert_eq!(g.properties[1].name, "b");
        assert_eq!(g.properties[1].default, PropertyValue::Float(1.0));
    }

    #[test]
    fn kind_ports_for_resuelve_el_tipo_del_global_declarado() {
        let mut g = grafo_vacio();
        g.globals = vec![
            GlobalDecl { name: "velocidad".into(), ty: GlobalType::Float },
            GlobalDecl { name: "viento".into(), ty: GlobalType::Vec3 },
            GlobalDecl { name: "tinte".into(), ty: GlobalType::Color },
            GlobalDecl { name: "mapa".into(), ty: GlobalType::Texture },
        ];
        let (_, t) = kind_ports_for(&g, &NodeKind::Global { name: "velocidad".into() });
        assert_eq!(t, Some(GlslType::Float));
        let (_, t) = kind_ports_for(&g, &NodeKind::Global { name: "viento".into() });
        assert_eq!(t, Some(GlslType::Vec3));
        let (_, t) = kind_ports_for(&g, &NodeKind::Global { name: "tinte".into() });
        assert_eq!(t, Some(GlslType::Vec4));
        let (_, t) = kind_ports_for(&g, &NodeKind::Global { name: "mapa".into() });
        assert_eq!(t, Some(GlslType::Vec4));
        let (inputs, _) = kind_ports_for(&g, &NodeKind::Global { name: "mapa".into() });
        assert_eq!(inputs, vec![("uv", GlslType::Vec2)]);
        let (_, t) = kind_ports_for(&g, &NodeKind::Global { name: "no_existe".into() });
        assert_eq!(t, None);
    }

    #[test]
    fn rename_global_renombra_decl_y_nodos() {
        let mut g = grafo_vacio();
        g.globals.push(GlobalDecl { name: "a".into(), ty: GlobalType::Float });
        g.nodes.push(GraphNode {
            id: 1,
            kind: NodeKind::Global { name: "a".into() },
            position: [0.0, 0.0],
        });
        g.nodes.push(GraphNode {
            id: 2,
            kind: NodeKind::Global { name: "b".into() },
            position: [0.0, 0.0],
        });
        rename_global(&mut g, "a", "a2");
        assert_eq!(g.globals[0].name, "a2");
        assert!(matches!(&g.nodes[0].kind, NodeKind::Global { name } if name == "a2"));
        assert!(matches!(&g.nodes[1].kind, NodeKind::Global { name } if name == "b"));
        // Renombrar un nombre inexistente no cambia nada.
        rename_global(&mut g, "no_existe", "otro");
        assert_eq!(g.globals[0].name, "a2");
        assert_eq!(g.globals.len(), 1);
    }

    #[test]
    fn el_catalogo_incluye_el_nodo_global() {
        let found = node_catalog_categories()
            .iter()
            .flat_map(|(_, entries)| entries.iter())
            .any(|(label, kind)| {
                *label == "Global" && matches!(kind, NodeKind::Global { .. })
            });
        assert!(found);
    }

    // ── R5-D2: historial de deshacer/rehacer del grafo ──────────────────

    const JSON_MIN: &str = r#"{"name":"vacio","nodes":[],"edges":[]}"#;

    fn grafo_min() -> ShaderGraph {
        ShaderGraph::from_json(JSON_MIN).expect("JSON mínimo válido")
    }

    #[test]
    fn d2_push_y_undo_restaura_el_json_anterior() {
        let json_previo = grafo_min().to_json();
        let json_actual = grafo_min().to_json();

        let mut h = GraphUndoHistory::default();
        h.push(json_previo.clone()); // se empuja ANTES de mutar

        let restaurado = h.undo(json_actual).expect("hay paso que deshacer");
        assert_eq!(restaurado.to_json(), json_previo);
        assert!(!h.can_undo());
        assert!(h.can_redo());
    }

    #[test]
    fn d2_undo_y_redo_restaura_el_posterior() {
        let json_previo = grafo_min().to_json();
        let json_posterior = grafo_min().to_json();

        let mut h = GraphUndoHistory::default();
        h.push(json_previo.clone());

        let tras_undo = h.undo(json_posterior.clone()).expect("undo disponible");
        let json_tras_undo = tras_undo.to_json();
        assert_eq!(json_tras_undo, json_previo);

        let tras_redo = h.redo(json_tras_undo).expect("redo disponible");
        assert_eq!(tras_redo.to_json(), json_posterior);
        assert!(h.can_undo());
        assert!(!h.can_redo());
    }

    #[test]
    fn d2_el_tope_es_de_64_pasos() {
        let mut h = GraphUndoHistory::default();
        for i in 0..70 {
            // JSON distinto por paso (solo importa la longitud de la pila).
            h.push(format!("{}{}", JSON_MIN, " ".repeat(i)));
        }
        assert_eq!(h.pasos(), MAX_PASOS_GRAFO);
        assert_eq!(h.pasos(), 64);
    }

    #[test]
    fn d2_reset_vacia_ambas_pilas() {
        let mut h = GraphUndoHistory::default();
        h.push(grafo_min().to_json());
        h.push(grafo_min().to_json());
        let _ = h.undo(grafo_min().to_json());

        h.reset();
        assert!(!h.can_undo());
        assert!(!h.can_redo());
        assert_eq!(h.pasos(), 0);
    }

    #[test]
    fn d2_undo_con_pila_vacia_no_hace_nada() {
        let mut h = GraphUndoHistory::default();
        assert!(h.undo(grafo_min().to_json()).is_none());
        assert!(h.redo(grafo_min().to_json()).is_none());
        assert!(!h.can_undo());
        assert!(!h.can_redo());
    }

    #[test]
    fn d2_tras_undo_la_seleccion_de_un_nodo_borrado_queda_en_none() {
        // Grafo sin nodos: cualquier id seleccionado es ya inválido.
        let vacio = grafo_min();
        let mut seleccion = Some(3u32);
        validar_seleccion(&mut seleccion, &vacio);
        assert_eq!(seleccion, None);

        // Y no toca una selección inexistente.
        let mut sin_seleccion: Option<u32> = None;
        validar_seleccion(&mut sin_seleccion, &vacio);
        assert_eq!(sin_seleccion, None);
    }

    #[test]
    fn d2_validar_seleccion_conserva_un_id_existente() {
        let mut g = grafo_min();
        g.nodes.push(GraphNode {
            id: 7,
            kind: NodeKind::Float { value: 1.0 },
            position: [0.0, 0.0],
        });
        let mut seleccion = Some(7u32);
        validar_seleccion(&mut seleccion, &g);
        assert_eq!(seleccion, Some(7u32));
    }

    fn d3_nodo(id: u32, x: f32, y: f32) -> GraphNode {
        GraphNode {
            id,
            kind: NodeKind::Float { value: 1.0 },
            position: [x, y],
        }
    }

    fn d3_grupo() -> GraphGroup {
        GraphGroup {
            title: "Grupo 1".into(),
            rect: [60.0, 60.0, 320.0, 220.0],
            color: [0.2, 0.45, 0.9, 1.0],
            nodes: vec![],
        }
    }

    fn d3_nota() -> GraphNote {
        GraphNote {
            text: "Nota".into(),
            position: [60.0, 60.0],
            color: [0.95, 0.85, 0.3, 1.0],
        }
    }

    #[test]
    fn d3_mover_grupo_mueve_miembros_y_rect() {
        let mut g = grafo_min();
        g.nodes.push(d3_nodo(1, 100.0, 100.0));
        g.nodes.push(d3_nodo(2, 200.0, 150.0));
        g.nodes.push(d3_nodo(3, 900.0, 800.0));
        let mut grupo = d3_grupo();
        grupo.nodes = vec![1, 2];
        g.groups.push(grupo);

        mover_grupo_con_miembros(&mut g, 0, [40.0, -20.0]);

        assert_eq!([g.groups[0].rect[0], g.groups[0].rect[1]], [100.0, 40.0]);
        assert_eq!(
            g.nodes.iter().find(|n| n.id == 1).unwrap().position,
            [140.0, 80.0]
        );
        assert_eq!(
            g.nodes.iter().find(|n| n.id == 2).unwrap().position,
            [240.0, 130.0]
        );
        assert_eq!(
            g.nodes.iter().find(|n| n.id == 3).unwrap().position,
            [900.0, 800.0]
        );
    }

    #[test]
    fn d3_redimensionar_grupo_respeta_minimo() {
        let mut g = grafo_min();
        g.groups.push(d3_grupo());

        redimensionar_grupo(&mut g, 0, [-1000.0, -1000.0]);

        assert_eq!([g.groups[0].rect[2], g.groups[0].rect[3]], [80.0, 60.0]);
        assert_eq!([g.groups[0].rect[0], g.groups[0].rect[1]], [60.0, 60.0]);
    }

    #[test]
    fn d3_grupo_rect_none_con_indice_invalido() {
        let g = grafo_min();
        assert!(grupo_rect(&g, 0).is_none());

        let mut g = grafo_min();
        g.groups.push(d3_grupo());

        assert_eq!(grupo_rect(&g, 0), Some([60.0, 60.0, 320.0, 220.0]));
        assert!(grupo_rect(&g, 7).is_none());
    }

    #[test]
    fn d3_undo_restaura_grupos_y_notas() {
        let mut g = grafo_min();
        g.groups.push(d3_grupo());
        g.notes.push(d3_nota());

        let mut h = GraphUndoHistory::default();
        let json_previo = g.to_json();
        h.push(json_previo.clone());

        g.groups.clear();
        g.notes[0].text = "cambiada".into();

        let restaurado = h.undo(g.to_json()).expect("undo disponible");
        assert_eq!(restaurado.to_json(), json_previo);
        assert_eq!(restaurado.groups.len(), 1);
        assert_eq!(restaurado.groups[0].title, "Grupo 1");
        assert_eq!(restaurado.groups[0].rect, [60.0, 60.0, 320.0, 220.0]);
        assert_eq!(restaurado.notes.len(), 1);
        assert_eq!(restaurado.notes[0].text, "Nota");
    }

    #[test]
    fn d3_pertenencia_es_explicita() {
        let mut g = grafo_min();
        // Nodo dentro del rect por coordenadas pero sin pertenencia.
        g.nodes.push(d3_nodo(7, 80.0, 80.0));
        g.groups.push(d3_grupo());

        assert!(g.groups[0].nodes.is_empty());

        let rect_antes = g.groups[0].rect;
        mover_grupo_con_miembros(&mut g, 0, [10.0, 10.0]);
        assert_eq!(g.groups[0].rect[0], rect_antes[0] + 10.0);
        assert_eq!(g.nodes[0].position, [80.0, 80.0]);

        g.groups[0].nodes.push(7);
        mover_grupo_con_miembros(&mut g, 0, [10.0, 10.0]);
        assert_eq!(g.nodes[0].position, [90.0, 90.0]);
    }

    #[test]
    fn d3_validar_seleccion_presentacion_limpia_indices_invalidos() {
        let mut g = grafo_min();
        g.groups.push(d3_grupo());
        g.notes.push(d3_nota());

        let mut grupo = Some(0usize);
        let mut nota = Some(0usize);
        validar_seleccion_presentacion(&mut grupo, &mut nota, &g);
        assert_eq!(grupo, Some(0usize));
        assert_eq!(nota, Some(0usize));

        let mut grupo_malo = Some(3usize);
        let mut nota_mala = Some(2usize);
        validar_seleccion_presentacion(&mut grupo_malo, &mut nota_mala, &g);
        assert_eq!(grupo_malo, None);
        assert_eq!(nota_mala, None);
    }
}

#[cfg(test)]
mod r9_color_default_tests {
    use super::{color_gamma_f32_to_srgba_u8, color_srgba_u8_to_gamma_f32};

    #[test]
    fn u8_ida_y_vuelta_exacta_incluido_alfa() {
        for k in 0..=255u8 {
            let c = [k, 255 - k, k, k];
            assert_eq!(color_gamma_f32_to_srgba_u8(color_srgba_u8_to_gamma_f32(c)), c);
        }
    }

    #[test]
    fn valor_guardado_sin_tocar_no_cambia() {
        // Un default ya cuantizado vuelve idéntico, así que el editor no lo reescribe.
        let v = color_srgba_u8_to_gamma_f32([0, 128, 0, 255]);
        assert_eq!(color_srgba_u8_to_gamma_f32(color_gamma_f32_to_srgba_u8(v)), v);
    }

    #[test]
    fn secuencia_del_fisico_conserva_alfa() {
        // R 255→0, un 255 cae en B, luego B=0. El alfa nunca se toca.
        let mut u = color_gamma_f32_to_srgba_u8([1.0, 0.0, 0.0, 1.0]);
        u[0] = 0;
        u[2] = 255;
        u[2] = 0;
        assert_eq!(color_srgba_u8_to_gamma_f32(u), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn no_finitos_saneados() {
        assert_eq!(color_gamma_f32_to_srgba_u8([f32::NAN, 0.0, 0.0, f32::NAN]), [0, 0, 0, 255]);
    }
}
