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
    ArtisticBlendMode, ComparisonOp, GlslType, GraphEdge, GraphNode, GraphWarning,
    InteractionComponent, NodeKind, PositionAxis, PositionSpace, ShaderGraph,
};

const NODE_W: f32 = 150.0;
const CANVAS_W: f32 = 1500.0;
const CANVAS_H: f32 = 950.0;

/// Menú abierto al soltar un cable sobre el lienzo vacío: crear un nodo
/// compatible con el tipo arrastrado y conectarlo.
struct WireMenu {
    graph: usize,
    from_node: u32,
    tipo: GlslType,
    screen_pos: Pos2,
    spawn: [f32; 2],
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
                ("Textura", NodeKind::TextureSample { slot: 0 }),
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
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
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
                    if path.extension().and_then(|e| e.to_str()) == Some("json") {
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

    pub fn render(&mut self, ui: &mut Ui) {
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
                            self.glsl_preview.clear();
                        }
                    }
                });
            if ui.button("↻ Recargar").clicked() {
                self.loaded = false;
                self.selected = None;
                self.ensure_loaded();
            }
            if ui.button("💾 Guardar").clicked() {
                self.save_current();
            }
            if ui.button("▶ Compilar").clicked() {
                self.compile_current();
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
        });
        if let Some(status) = &self.status {
            ui.label(RichText::new(status.clone()).size(12.0).color(Color32::from_rgb(140, 220, 160)));
        }
        ui.separator();

        // ---------- Lienzo + inspector ----------
        ui.horizontal_top(|ui| {
            self.render_canvas(ui);
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(250.0);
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

    fn render_canvas(&mut self, ui: &mut Ui) {
        egui::ScrollArea::both().max_width(ui.available_width() - 270.0).show(ui, |ui| {
            let (_canvas_id, rect) = ui.allocate_space(Vec2::new(CANVAS_W, CANVAS_H));
            let origin = rect.min;
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, Color32::from_rgb(24, 25, 30));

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

                let start = if kind_ports(&src.kind).1.is_some() {
                    Pos2::new(a.x + NODE_W, a.y + 30.0)
                } else {
                    Pos2::new(a.x + NODE_W, a.y + node_height(&src.kind) * 0.5)
                };

                let (dst_inputs, _) = kind_ports(&dst.kind);
                let end = match dst_inputs.iter().position(|(n, _)| n.to_string() == e.to_input.to_string()) {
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
                let (inputs, output) = kind_ports(&node.kind);
                for (i, (name, tipo)) in inputs.iter().enumerate() {
                    let port = Pos2::new(node_pos.x, node_pos.y + 30.0 + 16.0 * i as f32);
                    let connected = graph
                        .edges
                        .iter()
                        .any(|e| e.to_node == node.id && e.to_input.to_string() == name.to_string());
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
                    let (inputs, _) = kind_ports(&n.kind);
                    for (i2, (name, _)) in inputs.iter().enumerate() {
                        let port = origin + Vec2::new(n.position[0], n.position[1] + 30.0 + 16.0 * i2 as f32);
                        if port.distance(p) <= 12.0 {
                            destino = Some((n.id, name.to_string()));
                        }
                    }
                }
                if let Some((to_id, to_input)) = destino {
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

    fn render_inspector(&mut self, ui: &mut Ui) {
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
                let mut c = Color32::from_rgba_unmultiplied(
                    (rgba[0] * 255.0) as u8,
                    (rgba[1] * 255.0) as u8,
                    (rgba[2] * 255.0) as u8,
                    (rgba[3] * 255.0) as u8,
                );
                if ui.color_edit_button_srgba(&mut c).changed() {
                    let f = c.to_normalized_gamma_f32();
                    prop_edit = Some(NodeKind::Color { rgba: f });
                }
            }
            NodeKind::Float { value } => {
                let mut v = *value;
                if ui.add(egui::DragValue::new(&mut v).speed(0.01).prefix("valor: ")).changed() {
                    prop_edit = Some(NodeKind::Float { value: v });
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
        if let Some(kind) = prop_edit {
            if let Some(g) = self.graph_mut() {
                if let Some(n) = g.nodes.iter_mut().find(|n| n.id == sel_id) {
                    n.kind = kind;
                }
            }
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

    /// Crea un nodo en una posición del lienzo y lo selecciona.
    fn add_node_at(&mut self, kind: NodeKind, position: [f32; 2]) -> Option<u32> {
        let g = self.graph_mut()?;
        let next_id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        g.nodes.push(GraphNode { id: next_id, kind, position });
        self.selected = Some(next_id);
        Some(next_id)
    }

    fn save_current(&mut self) {
        let Some(g) = self.graphs.get(self.current) else { return };
        let dir = std::path::Path::new("assets/shader_graphs");
        let path = dir.join(format!("{}.graph.json", g.name));
        let result = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, g.to_json()));
        self.status = Some(match result {
            Ok(_) => format!("💾 Grafo guardado en {}", path.display()),
            Err(e) => format!("❌ No se pudo guardar: {e}"),
        });
    }

    fn compile_current(&mut self) {
        let Some(g) = self.graphs.get(self.current) else { return };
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
}
