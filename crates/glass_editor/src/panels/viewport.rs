use egui::load::SizedTexture;
use egui::{vec2, Color32, Frame, Image, RichText, TextureId, Ui};
use glass_core::scene::RectTransformData;
use glass_core::SceneState;
use std::sync::{Arc, Mutex};

use super::canvas_ui::CanvasPanel;
use super::gizmo_3d::{self, GizmoAxis};
use super::hierarchy::{HierarchyPanel, ModoSeleccion};

/// Caché de sprites del overlay horneados con su tinte (clave = ruta +
/// tinte); `None` = el archivo no se pudo cargar.
pub type CacheSpritesOverlay =
    std::collections::HashMap<String, Option<(egui::TextureHandle, (u32, u32))>>;

/// Documentos Overlay de la ventana «Canvas» con el nombre y la
/// resolución de referencia de cada Canvas (por id de entidad).
type OverlaysCanvas = (
    Vec<glass_ui::documento::Documento>,
    std::collections::HashMap<u64, String>,
    std::collections::HashMap<u64, [f32; 2]>,
);

/// Parámetros del overlay de autorado de Canvas UI
/// (`render_in_game_canvas_ui`), agrupados en un solo contexto.
struct ContextoOverlayCanvas<'a> {
    game_rect: egui::Rect,
    entities: &'a [glass_core::scene::EntityData],
    rects: &'a std::collections::HashMap<u64, [f32; 4]>,
    playing: bool,
    seleccionada: Option<u64>,
    assets_root: &'a std::path::Path,
    sprites: &'a mut CacheSpritesOverlay,
    escala_texto: f32,
    pintar_elementos: bool,
}

// Velocidad angular de órbita y mirada en rad por punto (la de Unity).
const ROT_SPEED: f32 = 0.003;
// Pitch casi cenital. El modelo esférico (look_at con up fijo [0,1,0])
// degenera en el polo, así que no se cruza (limitación aceptada).
const PITCH_LIMIT: f32 = 1.54;

// Fondo del área del Canvas (P1-2): el marco solo (contorno gris claro
// 1.5 px) no marca el área; el relleno oscuro — el mismo del Game tab —
// la hace visible en la ventana «Canvas» y en la Escena.
//
// CALIBRACIÓN (medida en vivo 2026-12-03): el literal NO llega tal cual
// a la pantalla — el pase del editor decodifica con gamma 2.2 y vuelve
// a codificar sRGB, así que el literal (20,20,26) se veía como
// (12,12,19), casi indistinguible del fondo de la Escena (12,12,15).
// El literal (27,27,32) es el que, tras esa ida y vuelta, se ve como
// (20,20,26) en pantalla (verificado en el físico P1-2).
const FONDO_CANVAS: egui::Color32 = egui::Color32::from_rgb(27, 27, 32);

// H1 (NO APTO P1): en la vista Escena el relleno OPACO tapaba TODA la
// escena 3D (suelo, cubos y los quads World de H4). El área se distingue
// igual con el relleno TRANSLÚCIDO: mismo color, alfa 128 (~50 %) — el
// 3D se ve a través y el tinte + el marco marcan el área. La ventana
// «Canvas» sigue con el opaco (ahí no hay 3D detrás que tapar).
// (`from_rgba_unmultiplied` no es const fn: va en función, no en const.)
fn fondo_canvas_escena() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(27, 27, 32, 128)
}

// P1.6: ancho de la columna vertical de creación dentro de la ventana
// «Canvas» — botones de 36 px + respiro; el área del Canvas se toma
// tras ella.
const ANCHO_COLUMNA_CREACION: f32 = 44.0;
/// Ancho de la columna de jerarquía del Canvas activo dentro de la
/// ventana «Canvas» (punto de campo modo Canvas, 2026-12-08).
const ANCHO_JERARQUIA_CANVAS: f32 = 200.0;

// Campo 3: altura de la barra superior de la vista Escena y su fondo
// (el gris del panel_fill de la UI Unity).
const ALTURA_BARRA_ESCENA: f32 = 28.0;
const FONDO_BARRA_ESCENA: egui::Color32 = egui::Color32::from_rgb(56, 56, 56);

/// Marco de la mini ventana emergente de herramientas (Escena y Juego,
/// pulido visual 2026-12-13): fondo y borde del tema oscuro estilo
/// Unity, esquinas redondeadas y margen interior simétrico. Sin ancho
/// mínimo forzado: el panel abraza los botones, que quedan centrados
/// con el mismo aire a izquierda y derecha (antes un `set_min_width`
/// mayor que el botón dejaba hueco a la derecha y sobresalía).
fn marco_mini_ventana() -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(48, 48, 48))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(25, 25, 25)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(5))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: egui::Color32::from_black_alpha(90),
        })
}

/// Tamaño uniforme y cuadrado de cada botón de herramienta de la mini
/// ventana: todos iguales, icono centrado.
const TAM_BOTON_HERRAMIENTA: egui::Vec2 = egui::vec2(32.0, 32.0);

/// Limita la esquina superior izquierda de una mini ventana flotante
/// para que quede entera dentro de su contenedor (la vista Escena).
/// Si la ventana es mayor que el contenedor en un eje, se pega al
/// borde inicial de ese eje.
pub fn limitar_posicion(pos: egui::Pos2, tam: egui::Vec2, contenedor: egui::Rect) -> egui::Pos2 {
    let max_x = (contenedor.max.x - tam.x).max(contenedor.min.x);
    let max_y = (contenedor.max.y - tam.y).max(contenedor.min.y);
    egui::pos2(
        pos.x.clamp(contenedor.min.x, max_x),
        pos.y.clamp(contenedor.min.y, max_y),
    )
}

/// Asa de arrastre de una mini ventana flotante (los puntos de la
/// barra de herramientas de Unity): franja de `ancho`×10 con
/// Sense::drag; el llamador suma `drag_delta` a la posición guardada.
fn asa_arrastre(ui: &mut Ui, ancho: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ancho, 10.0), egui::Sense::drag());
    let color = egui::Color32::from_rgb(140, 140, 140);
    for i in 0..3 {
        for j in 0..2 {
            let centro = rect.center() + egui::vec2((i as f32 - 1.0) * 8.0, (j as f32 - 0.5) * 5.0);
            ui.painter().circle_filled(centro, 1.6, color);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text("Arrastrar para mover la ventana")
}

/// Iconos de la barra de herramientas dibujados con el painter de
/// egui (vector, sin fuente): los glifos emoji (✋ ✥ ↻…) salían como
/// cuadros vacíos en el Windows de D3m3tr10 (defecto de campo
/// 2026-12-16). Como Unity, cada herramienta tiene su dibujo: mano,
/// flechas de mover, arco de rotar, escala, rect con asas y
/// transform combinado; más rejilla, imán, centrar y mando de juego
/// para la barra de la vista Escena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconoBarra {
    Mano,
    Mover,
    Rotar,
    Escala,
    Rect,
    Transform,
    Rejilla,
    Iman,
    Centrar,
    Game,
}

/// Botón con icono dibujado (sin texto ni emoji): marco y estado
/// seleccionado del tema, dibujo encima centrado.
fn boton_icono(
    ui: &mut Ui,
    tam: egui::Vec2,
    icono: IconoBarra,
    seleccionado: bool,
    tip: &str,
) -> egui::Response {
    let resp = ui.add_sized(
        tam,
        egui::Button::new("").corner_radius(egui::CornerRadius::same(4)).selected(seleccionado),
    );
    let color = if seleccionado || resp.hovered() {
        egui::Color32::WHITE
    } else {
        egui::Color32::from_rgb(204, 204, 204)
    };
    dibujar_icono(ui.painter(), resp.rect, icono, color);
    resp.on_hover_text(tip)
}

fn dibujar_icono(painter: &egui::Painter, rect: egui::Rect, icono: IconoBarra, color: egui::Color32) {
    let c = rect.center();
    let u = rect.width().min(rect.height()) * 0.32;
    let trazo = egui::Stroke::new(1.8, color);
    let linea = |a: egui::Pos2, b: egui::Pos2| painter.line_segment([a, b], trazo);
    // Flecha desde `desde` hasta `punta` con su cabeza.
    let flecha = |desde: egui::Pos2, punta: egui::Pos2| {
        linea(desde, punta);
        let dir = (punta - desde).normalized();
        let perp = egui::vec2(-dir.y, dir.x);
        let base = punta - dir * (u * 0.42);
        linea(punta, base + perp * (u * 0.26));
        linea(punta, base - perp * (u * 0.26));
    };
    let arco = |centro: egui::Pos2, radio: f32, desde: f32, hasta: f32| {
        let pasos = 24;
        let puntos: Vec<egui::Pos2> = (0..=pasos)
            .map(|i| {
                let a = desde + (hasta - desde) * (i as f32 / pasos as f32);
                centro + egui::vec2(a.cos(), a.sin()) * radio
            })
            .collect();
        painter.add(egui::Shape::line(puntos, trazo));
    };

    match icono {
        IconoBarra::Mano => {
            // Cuatro dedos y la palma: la mano de Unity (View tool).
            for (dx, alto) in [(-0.62, 0.75), (-0.22, 1.0), (0.18, 0.92), (0.56, 0.68)] {
                let x = c.x + dx * u;
                linea(egui::pos2(x, c.y - alto * u), egui::pos2(x, c.y + 0.25 * u));
            }
            // Pulgar en diagonal y base de la palma.
            linea(
                egui::pos2(c.x - 0.62 * u, c.y + 0.25 * u),
                egui::pos2(c.x - 1.0 * u, c.y - 0.05 * u),
            );
            arco(
                egui::pos2(c.x - 0.03 * u, c.y + 0.25 * u),
                0.62 * u,
                0.0,
                std::f32::consts::PI,
            );
        }
        IconoBarra::Mover => {
            for dir in [
                egui::vec2(1.0, 0.0),
                egui::vec2(-1.0, 0.0),
                egui::vec2(0.0, 1.0),
                egui::vec2(0.0, -1.0),
            ] {
                flecha(c, c + dir * u);
            }
            painter.circle_filled(c, 1.8, color);
        }
        IconoBarra::Rotar => {
            let desde = -0.5;
            let hasta = std::f32::consts::TAU - 1.15;
            arco(c, 0.82 * u, desde, hasta);
            let punta = c + egui::vec2(hasta.cos(), hasta.sin()) * (0.82 * u);
            let tangente = egui::vec2(-hasta.sin(), hasta.cos());
            flecha(punta - tangente * (0.45 * u), punta + tangente * (0.18 * u));
        }
        IconoBarra::Escala => {
            let r = egui::Rect::from_center_size(c, egui::vec2(1.05 * u, 1.05 * u));
            painter.rect_stroke(r, 0.0, trazo, egui::StrokeKind::Middle);
            flecha(
                egui::pos2(r.max.x, r.min.y),
                egui::pos2(c.x + 1.05 * u, c.y - 1.05 * u),
            );
            painter.circle_filled(c, 1.8, color);
        }
        IconoBarra::Rect => {
            let r = egui::Rect::from_center_size(c, egui::vec2(1.8 * u, 1.35 * u));
            painter.rect_stroke(r, 0.0, trazo, egui::StrokeKind::Middle);
            for esquina in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
                painter.rect_filled(
                    egui::Rect::from_center_size(esquina, egui::vec2(4.5, 4.5)),
                    0.0,
                    color,
                );
            }
        }
        IconoBarra::Transform => {
            painter.circle_stroke(c, 0.58 * u, trazo);
            for dir in [
                egui::vec2(1.0, 0.0),
                egui::vec2(-1.0, 0.0),
                egui::vec2(0.0, 1.0),
                egui::vec2(0.0, -1.0),
            ] {
                flecha(c + dir * (0.58 * u), c + dir * (1.05 * u));
            }
        }
        IconoBarra::Rejilla => {
            let r = egui::Rect::from_center_size(c, egui::vec2(1.8 * u, 1.8 * u));
            painter.rect_stroke(r, 0.0, trazo, egui::StrokeKind::Middle);
            for t in [-0.3, 0.3] {
                linea(
                    egui::pos2(c.x + t * u * 1.5, r.min.y),
                    egui::pos2(c.x + t * u * 1.5, r.max.y),
                );
                linea(
                    egui::pos2(r.min.x, c.y + t * u * 1.5),
                    egui::pos2(r.max.x, c.y + t * u * 1.5),
                );
            }
        }
        IconoBarra::Iman => {
            // Herradura: arco superior y dos patas con su punta.
            let centro = egui::pos2(c.x, c.y - 0.1 * u);
            arco(centro, 0.62 * u, std::f32::consts::PI, std::f32::consts::TAU);
            for dx in [-0.62, 0.62] {
                let x = c.x + dx * u;
                linea(
                    egui::pos2(x, centro.y),
                    egui::pos2(x, c.y + 0.85 * u),
                );
                linea(
                    egui::pos2(x - 0.22 * u, c.y + 0.85 * u),
                    egui::pos2(x + 0.22 * u, c.y + 0.85 * u),
                );
            }
        }
        IconoBarra::Centrar => {
            painter.circle_stroke(c, 0.58 * u, trazo);
            for dir in [
                egui::vec2(1.0, 0.0),
                egui::vec2(-1.0, 0.0),
                egui::vec2(0.0, 1.0),
                egui::vec2(0.0, -1.0),
            ] {
                linea(c + dir * (0.58 * u), c + dir * (1.05 * u));
            }
            painter.circle_filled(c, 1.8, color);
        }
        IconoBarra::Game => {
            // Mando: cuerpo redondeado, cruceta y dos botones.
            let r = egui::Rect::from_center_size(c, egui::vec2(2.1 * u, 1.25 * u));
            painter.rect_stroke(r, egui::CornerRadius::same(6), trazo, egui::StrokeKind::Middle);
            let cruz = egui::pos2(c.x - 0.55 * u, c.y);
            linea(cruz - egui::vec2(0.3 * u, 0.0), cruz + egui::vec2(0.3 * u, 0.0));
            linea(cruz - egui::vec2(0.0, 0.3 * u), cruz + egui::vec2(0.0, 0.3 * u));
            painter.circle_filled(egui::pos2(c.x + 0.42 * u, c.y - 0.2 * u), 2.0, color);
            painter.circle_filled(egui::pos2(c.x + 0.72 * u, c.y + 0.14 * u), 2.0, color);
        }
    }
}

/// Pivote y distancia para encuadrar un AABB en mundo con el FOV del editor
/// (45°). El radio es la mitad de la diagonal, así cabe sea cual sea su forma.
fn frame_aabb(min: [f32; 3], max: [f32; 3]) -> ([f32; 3], f32) {
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let d = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let radius = 0.5 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let dist = (radius / 22.5_f32.to_radians().tan()).clamp(2.0, 100.0);
    (center, dist)
}

/// Formatea un conteo con puntos de miles (1.234.567), como se lee en español.
pub fn fmt_miles(n: u64) -> String {
    let digitos = n.to_string();
    let mut resultado = String::with_capacity(digitos.len() + digitos.len() / 3);
    for (indice, caracter) in digitos.chars().enumerate() {
        if indice > 0 && (digitos.len() - indice).is_multiple_of(3) {
            resultado.push('.');
        }
        resultado.push(caracter);
    }
    resultado
}

/// Contenido del desplegable «⏱ … ms ▾» de la vista de Escena (P8): los
/// tiempos del frame y la memoria que antes vivían en la pestaña
/// Frametime, más las estadísticas de render del último frame
/// recolectado, con los polígonos por vista.
fn menu_estadisticas_frame(ui: &mut Ui) {
    const MIB: f64 = 1024.0 * 1024.0;

    ui.set_min_width(240.0);

    let snap = glass_core::profiling::frame_timing_snapshot();
    let total_ms = snap.total.avg_us / 1000.0;
    let fps = if snap.total.avg_us > 0.0 {
        1_000_000.0 / snap.total.avg_us
    } else {
        0.0
    };
    ui.monospace(format!("FPS {fps:.0} · Total {total_ms:.2} ms"));

    for (nombre, avg_us) in [
        ("Update", snap.update.avg_us),
        ("Physics", snap.physics.avg_us),
        ("Render", snap.render.avg_us),
    ] {
        let avg_ms = avg_us / 1000.0;
        ui.monospace(format!("{nombre:<8} {avg_ms:6.2} ms"));
    }

    if snap.gpu_samples > 0 {
        let gpu_ms = snap.gpu_render.avg_us / 1000.0;
        let nombre = "GPU";
        ui.monospace(format!("{nombre:<8} {gpu_ms:6.2} ms"));
    } else {
        ui.monospace("GPU      sin datos");
    }

    let mem = glass_core::profiling::process_memory_snapshot();
    let mut linea = match mem.rss_bytes {
        Some(bytes) => {
            let rss_mib = bytes as f64 / MIB;
            format!("RSS {rss_mib:.1} MiB")
        }
        None => "RSS n/d".to_owned(),
    };
    if let Some(gpu) = glass_core::profiling::gpu_memory_snapshot() {
        let usado = gpu.allocated_bytes as f64 / MIB;
        let capacidad = gpu.capacity_bytes as f64 / MIB;
        linea.push_str(&format!(" · GPU {usado:.0}/{capacidad:.0} MiB"));
    }
    ui.monospace(linea);

    ui.separator();

    let stats = glass_core::render_stats::render_stats_snapshot();
    if stats.entities_considered == 0 {
        ui.monospace("Render sin datos (aún sin frames)");
        return;
    }

    ui.label(RichText::new("Render").strong());

    let dibujadas = stats
        .entities_considered
        .saturating_sub(stats.entities_culled);
    ui.monospace(format!(
        "Entidades {}/{} (descartadas {})",
        fmt_miles(u64::from(dibujadas)),
        fmt_miles(u64::from(stats.entities_considered)),
        fmt_miles(u64::from(stats.entities_culled)),
    ));

    let sombras = u64::from(stats.shadow_draw_calls) + u64::from(stats.graph_shadow_draw_calls);
    ui.monospace("Draw calls");
    ui.monospace(format!(
        "  Escena   {}",
        fmt_miles(u64::from(stats.scene_draw_calls))
    ));
    ui.monospace(format!(
        "  Juego    {}",
        fmt_miles(u64::from(stats.game_draw_calls))
    ));
    ui.monospace(format!("  Sombras  {}", fmt_miles(sombras)));
    ui.monospace(format!(
        "  Contorno {}",
        fmt_miles(u64::from(stats.outline_draw_calls))
    ));

    ui.monospace(format!(
        "Polígonos Escena {}",
        fmt_miles(stats.scene_triangles)
    ));
    ui.monospace(format!(
        "Polígonos Juego  {}",
        fmt_miles(stats.game_triangles)
    ));
    ui.monospace(format!(
        "Pipeline binds {}",
        fmt_miles(u64::from(stats.pipeline_binds))
    ));
    ui.monospace(format!(
        "Descriptor binds {}",
        fmt_miles(u64::from(stats.descriptor_binds))
    ));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    View,      // [Q] Mano (Pan / Órbita de cámara)
    Translate, // [W] Mover traslación (La cruz de Unity)
    Rotate,    // [E] Rotar (Anillos de rotación de Unity)
    Scale,     // [R] Escalar (Ejes con cubos de Unity)
    Rect,      // [T] Rect Tool
    Transform, // [Y] Universal Transform Tool
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotMode {
    Pivot,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordSpace {
    Global,
    Local,
}

/// Formatos de aspecto y resolución para la ventana de Game estilo Unity
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResolution {
    FreeAspect,
    Aspect16_9,
    Aspect16_10,
    Aspect4_3,
    Res720p,
    Res1080p,
    Res1440p,
    Res4K,
}

impl GameResolution {
    pub fn name(self) -> &'static str {
        match self {
            Self::FreeAspect => "Free Aspect (Adaptable)",
            Self::Aspect16_9 => "16:9 Aspect",
            Self::Aspect16_10 => "16:10 Aspect",
            Self::Aspect4_3 => "4:3 Aspect",
            Self::Res720p => "1280x720 (720p)",
            Self::Res1080p => "1920x1080 (1080p)",
            Self::Res1440p => "2560x1440 (2K)",
            Self::Res4K => "3840x2160 (4K)",
        }
    }

    pub fn aspect_ratio(self) -> Option<f32> {
        match self {
            Self::FreeAspect => None,
            Self::Aspect16_9 | Self::Res720p | Self::Res1080p | Self::Res1440p | Self::Res4K => Some(16.0 / 9.0),
            Self::Aspect16_10 => Some(16.0 / 10.0),
            Self::Aspect4_3 => Some(4.0 / 3.0),
        }
    }
}

/// Estado formal de ejecución del editor (Unity-style Play/Pause/Stop)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Edit,    // Modo edición (física y scripts en reposo de spawn)
    Playing, // Modo ejecución (simulación activa a 60 Hz y controles habilitados)
    Paused,  // Modo pausa (congelado en el frame actual para inspección)
}

/// Pestaña activa del viewport — desacopla la vista de edición Scene de la de gameplay Game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportTab {
    SceneView, // Vista libre de edición con gizmos
    GameView,  // Vista de juego con aspect ratio y cámara de jugador
}

/// Alambres locales precalculados de un collider de malla: el casco
/// convexo y las aristas características, con la firma de la geometría
/// de la que salieron (nº de posiciones, nº de índices).
pub struct AristasMalla {
    pub casco: Vec<[[f32; 3]; 2]>,
    pub caracteristicas: Vec<[[f32; 3]; 2]>,
    pub firma: (usize, usize),
}

/// Modo del arrastre de autorado en la GameView (V4c).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ModoArrastreUi {
    Mover,
    Esquina,
}

/// Estado de un arrastre de autorado en curso en la GameView (V4c).
#[derive(Debug, Clone)]
pub struct ArrastreUi {
    pub entidad: u64,
    pub modo: ModoArrastreUi,
    /// Punto del puntero al pulsar, en px locales a game_rect.
    pub punto_inicial: [f32; 2],
    /// RectTransform al pulsar (unidades de referencia).
    pub rt_inicial: RectTransformData,
    /// Rect completo al pulsar [x, y, w, h] en px locales a game_rect.
    pub rect_inicial: [f32; 4],
    /// Rect del padre al pulsar [x, y, w, h] en unidades de referencia.
    pub padre_ref: [f32; 4],
    /// Escala del canvas al pulsar.
    pub escala: f32,
}

pub struct ViewportPanel {
    pub width: f32, // Para compatibilidad
    pub height: f32,
    pub scene_width: f32,
    pub scene_height: f32,
    pub game_width: f32,
    pub game_height: f32,
    pub game_resolution: GameResolution,
    pub play_state: PlayState,
    /// Pedido de avance de un frame (botón Step) estando en pausa; lo
    /// consume main.rs y se limpia al usarlo.
    pub step_once_requested: bool,
    pub gizmo_mode: GizmoMode,    pub pivot_mode: PivotMode,
    /// Modo Canvas (punto de campo 2026-12-08): true cuando la ventana
    /// 🖼 Canvas es la pestaña activa de su hoja; la columna de
    /// herramientas de la vista Escena cambia entonces a las de UI.
    /// Lo fija el layout cada frame, antes de mostrar el dock.
    pub modo_canvas: bool,
    pub coord_space: CoordSpace,
    pub overlays_visibles: bool,
    pub active_tab: ViewportTab,
    // Cámara de editor
    pub editor_cam_yaw: f32,
    pub editor_cam_pitch: f32,
    pub editor_cam_dist: f32,
    pub editor_cam_center: [f32; 3],
    // Vista ortográfica de la SceneView
    pub ortho: bool,
    // Semi-altura en mundo, estilo orthographicSize de Unity
    pub ortho_size: f32,
    /// Preferencias del menú Gizmos, persistidas entre sesiones.
    pub gizmos: crate::gizmo_prefs::GizmoPrefs,
    // Cámara activa seleccionada para Game View (multi-cámara)
    pub selected_camera_id: Option<u64>,
    // Eje activo actualmente arrastrado en el Gizmo 3D
    pub active_drag_axis: GizmoAxis,
    // Eje bajo el puntero en el momento de PULSAR el botón primario: la
    // captura del arrastre se decide ahí, no cuando egui declara el inicio
    // del arrastre (con un eje muy escorzado, un primer movimiento brusco
    // saca el puntero del segmento antes de ese frame y la captura se
    // perdía en silencio).
    pub press_axis: GizmoAxis,
    // Resto sin aplicar del imán de rejilla: lo que `snap_dm` descartó en
    // el frame anterior. Se acumula entre frames de un mismo arrastre para
    // que un arrastre lento también avance (sin resto, un delta por frame
    // menor que medio paso redondeaba siempre a la misma línea y el objeto
    // se quedaba congelado). Se pone a cero al empezar y al soltar.
    pub resto_snap: [f32; 3],
    // Arrastre de autorado UI en la GameView (V4c): mover o redimensionar
    // con el asa. None cuando no hay arrastre en curso.
    pub ui_drag: Option<ArrastreUi>,
    // true cuando el último pulsado primario cayó sobre un elemento UI o su asa;
    // persiste hasta el siguiente pulsado; lo lee el picking 3D en el frame del soltado.
    pub ui_pulsado: bool,
    // Rect [x, y, ancho, alto] en puntos egui donde se pinta el juego en la
    // pestaña Game; None si aún no se ha dibujado.
    pub game_view_rect: Option<[f32; 4]>,
    // Velocidad de vuelo (u/s), independiente de la distancia al pivote,
    // como en Unity. Se ajusta con la rueda durante el vuelo.
    pub fly_speed: f32,
    // Vuelo en curso: derecho pulsado sobre el viewport y aún no soltado.
    // Sobrevive a que el cursor salga del rect.
    pub fly_active: bool,
    // El puntero está sobre la vista de escena.
    pub scene_hovered: bool,
    /// Rect de la vista de escena en el último frame (contexto de
    /// Supr por clic en el docking).
    pub rect_escena: egui::Rect,
    // Cotas locales de las mallas (clave → (min, max)) que la app
    // refresca desde el AssetCache antes de cada render: las usan el
    // picking y la caja de selección para trabajar con la geometría
    // real en vez de un cubo unidad supuesto.
    pub mesh_bounds: std::collections::HashMap<String, ([f32; 3], [f32; 3])>,
    /// Alambres locales de los Mesh Colliders (casco y aristas
    /// características por modelo), calculados por la app desde la
    /// geometría retenida; la firma evita recalcular sin cambios.
    pub mesh_wireframes: std::collections::HashMap<String, AristasMalla>,
    /// Vértices locales de las mallas de la escena (solo posiciones, por
    /// modelo), copiados por la app desde la geometría retenida: los usa el
    /// snap a vértice (U6-B). Se actualizan solo cuando cambia el número de
    /// vértices, como los alambres.
    pub mesh_geometry: std::collections::HashMap<String, Vec<[f32; 3]>>,
    /// ¿El componente de collider (o el Character Controller) de la
    /// entidad seleccionada está EXPANDIDO en el Inspector? Solo
    /// entonces se dibuja su contorno: seleccionar ya no basta
    /// (decisión del usuario, 2026-11-20). Lo copia el docking desde
    /// el Inspector antes de renderizar esta vista.
    /// Collider de la entidad seleccionada que el Inspector tiene en
    /// edición (spec de la lista, malla o personaje). Solo entonces se
    /// dibuja su contorno: seleccionar ya no basta. Lo copia el docking
    /// desde el Inspector antes de renderizar esta vista.
    pub collider_activo: Option<(u64, gizmo_3d::ColliderActivo)>,
    // Fuente .blend/.fbx soltada cuyo .glb falta o está desactualizado:
    // la app pide su conversión al vigía que corresponda y la vacía.
    pub pending_conversion: Option<std::path::PathBuf>,
    // .glb de un asset soltado que no necesita conversión (el propio
    // .glb o el gemelo ya al día de una fuente): la app lo carga en la
    // caché y la vacía. Sin esto, la entidad nacía con el cubo de
    // respaldo y nadie cargaba su modelo hasta recargar la escena.
    pub pending_carga: Option<std::path::PathBuf>,
    /// Raíz de Assets del proyecto abierto (la copia el docking desde
    /// el proyecto, como `mesh_tool.assets_root`): resuelve los sprites
    /// que el overlay de UI pinta. Por defecto "assets" (la misma raíz
    /// relativa que usa el runtime).
    pub assets_root: std::path::PathBuf,
    /// Sprites del overlay ya horneados con su tinte (clave = ruta del
    /// sprite + tinte): `None` = el archivo no se pudo cargar (no se
    /// reintenta cada frame; el Inspector ya muestra «Missing: <ruta>»).
    pub sprites_overlay: CacheSpritesOverlay,
    pub canvas_view: CanvasViewState,
    /// Posición (absoluta, en puntos egui) de la mini ventana de
    /// herramientas de la vista Escena, arrastrada por su asa como la
    /// barra de herramientas flotante de Unity. `None` = esquina
    /// superior izquierda por defecto. Persiste en sesión.
    pub pos_herramientas: Option<egui::Pos2>,
    /// Mini ventana Game flotante sobre la vista Escena (picture in
    /// picture con la textura de juego ya renderizada, sin duplicar
    /// pipeline). Se cierra con su ✕ y se reabre desde Window o el
    /// botón 🎮 de la barra de la Escena.
    pub mini_game_visible: bool,
    /// Posición de la mini ventana Game (arrastrable por su cabecera).
    pub pos_mini_game: Option<egui::Pos2>,
    /// Ancho de la mini ventana Game (alto = ancho · 9/16).
    pub ancho_mini_game: f32,
}

impl Default for ViewportPanel {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 720.0,
            scene_width: 1280.0,
            scene_height: 720.0,
            game_width: 1280.0,
            game_height: 720.0,
            game_resolution: GameResolution::FreeAspect,
            play_state: PlayState::Edit,
            step_once_requested: false,
            gizmo_mode: GizmoMode::Translate,            pivot_mode: PivotMode::Pivot,
            modo_canvas: false,
            coord_space: CoordSpace::Global,
            overlays_visibles: true,
            active_tab: ViewportTab::SceneView,
            editor_cam_yaw: 0.0,
            editor_cam_pitch: 0.25,
            editor_cam_dist: 10.0,
            editor_cam_center: [3.5, 1.5, 0.0],
            ortho: false,
            ortho_size: 5.0,
            gizmos: crate::gizmo_prefs::GizmoPrefs::load(),
            selected_camera_id: None,
            active_drag_axis: GizmoAxis::None,
            press_axis: GizmoAxis::None,
            resto_snap: [0.0; 3],
            ui_drag: None,
            ui_pulsado: false,
            game_view_rect: None,
            fly_speed: 10.0,
            fly_active: false,
            scene_hovered: false,
            rect_escena: egui::Rect::NOTHING,
            mesh_bounds: std::collections::HashMap::new(),
            mesh_wireframes: std::collections::HashMap::new(),
            mesh_geometry: std::collections::HashMap::new(),
            collider_activo: None,
            pending_conversion: None,
            pending_carga: None,
            assets_root: std::path::PathBuf::from("assets"),
            sprites_overlay: std::collections::HashMap::new(),
            canvas_view: CanvasViewState::default(),
            pos_herramientas: None,
            mini_game_visible: true,
            pos_mini_game: None,
            ancho_mini_game: 320.0,
        }
    }
}

/// Estado de la ventana Canvas (H2): zoom y pan de la tercera vista.
/// `zoom: None` = ajuste a ventana; `Some(z)` = zoom manual.
#[derive(Debug, Clone, Copy)]
pub struct CanvasViewState {
    pub zoom: Option<f32>,
    pub pan: egui::Vec2,
    pub pan_activo: bool,
    pub pan_ultima: Option<egui::Pos2>,
    /// Ajuste efectivo del último frame (H3): el deslizador y la
    /// etiqueta muestran ESTE valor en modo ajuste, no el ajuste
    /// pre-barra. `None` = la ventana aún no se ha dibujado nunca.
    pub zoom_ajuste_ultimo: Option<f32>,
    /// Altura que consumió la barra el último frame (H3): con ella el
    /// área tras la barra se estima ANTES de dibujarla. 0.0 el primer
    /// frame (entonces el ajuste es el pre-barra de H2).
    pub alto_barra_ultimo: f32,
}

impl Default for CanvasViewState {
    fn default() -> Self {
        Self {
            zoom: None,
            pan: egui::Vec2::ZERO,
            pan_activo: false,
            pan_ultima: None,
            zoom_ajuste_ultimo: None,
            alto_barra_ultimo: 0.0,
        }
    }
}

/// Zoom de ajuste: el mayor zoom que cabe entero en el área disponible.
/// Si algún dato no es positivo, 1.0.
pub fn zoom_ajuste(ref_ancho: f32, ref_alto: f32, disp_ancho: f32, disp_alto: f32) -> f32 {
    if ref_ancho <= 0.0 || ref_alto <= 0.0 || disp_ancho <= 0.0 || disp_alto <= 0.0 {
        return 1.0;
    }
    (disp_ancho / ref_ancho).min(disp_alto / ref_alto).max(0.01)
}

/// Desplazamiento (relativo a `disp.min`) que centra el contenido de
/// tamaño `ref * zoom` dentro de `disp`. Puede ser negativo si el
/// contenido es mayor que el área (entonces queda centrado y recortado).
pub fn pan_centrado(ref_ancho: f32, ref_alto: f32, zoom: f32, disp: egui::Rect) -> egui::Vec2 {
    egui::vec2(
        (disp.width() - ref_ancho * zoom) / 2.0,
        (disp.height() - ref_alto * zoom) / 2.0,
    )
}

/// Nuevo pan al cambiar el zoom de `z_viejo` a `z_nuevo`, manteniendo fijo
/// el punto de contenido bajo `punto` (coordenadas RELATIVAS a `disp.min`,
/// el mismo marco que `pan`).
pub fn zoom_alrededor(punto: egui::Pos2, pan: egui::Vec2, z_viejo: f32, z_nuevo: f32) -> egui::Vec2 {
    let z_viejo = if z_viejo.abs() < 1e-6 { 1.0 } else { z_viejo };
    let factor = z_nuevo / z_viejo;
    egui::vec2(
        punto.x - (punto.x - pan.x) * factor,
        punto.y - (punto.y - pan.y) * factor,
    )
}

/// Primer documento Overlay (H4): la Escena y la GameView solo aplanan el
/// Overlay. Los documentos World y Camera los pinta el pase 3D en su sitio
/// (sus quads van en FrameDraws.scene_canvas_quads); si se aplanaran aquí,
/// la UI aparecería dos veces. Sin Overlay, None.
fn primer_documento_overlay(
    docs: Vec<glass_ui::documento::Documento>,
) -> Option<glass_ui::documento::Documento> {
    docs.into_iter().find(|doc| {
        doc.nodos
            .get(doc.canvas_raiz)
            .and_then(|nodo| nodo.canvas.as_ref())
            .map(|canvas| canvas.render_mode == glass_core::scene::MODO_OVERLAY)
            .unwrap_or(false)
    })
}

/// RectTransform de la entidad, clonado (V4c).
fn rect_transform_de(
    scene_state: &Arc<Mutex<SceneState>>,
    id: u64,
) -> Option<RectTransformData> {
    scene_state
        .lock()
        .ok()?
        .entities
        .iter()
        .find(|e| e.id == id)?
        .rect_transform
        .clone()
}

/// Rect del padre de la entidad en unidades de referencia (V4c): el span
/// de anclas se calcula contra él. Sin padre conocido, el viewport.
fn padre_ref_de(
    doc: &glass_ui::documento::Documento,
    colocado: Option<&glass_ui::api::DocumentoColocado>,
    id: u64,
    game_rect: egui::Rect,
    s: f32,
) -> [f32; 4] {
    let s = if s.abs() < 1e-6 { 1.0 } else { s };
    let viewport = [0.0, 0.0, game_rect.width() / s, game_rect.height() / s];
    let Some(colocado) = colocado else {
        return viewport;
    };
    let Some(idx) = doc.nodos.iter().position(|n| n.entidad == id) else {
        return viewport;
    };
    let Some(pidx) = doc.nodos[idx].padre else {
        return viewport;
    };
    let Some(pn) = colocado.nodos.get(pidx) else {
        return viewport;
    };
    [
        pn.rect.x / s,
        pn.rect.y / s,
        pn.rect.ancho / s,
        pn.rect.alto / s,
    ]
}

/// Convierte un delta en px de pantalla (Y hacia abajo) a unidades de
/// referencia (la Y de `anchored_position` crece hacia arriba).
pub fn delta_referencia(delta_pantalla: [f32; 2], s: f32) -> [f32; 2] {
    let s = if s.abs() < 1e-6 { 1.0 } else { s };
    [delta_pantalla[0] / s, -delta_pantalla[1] / s]
}

/// Aplica un arrastre de autorado al RectTransform sin tocar la escena
/// (V4c). `padre_ref` es el rect del padre en unidades de referencia
/// (para el span de anclas); `delta_ref` viene de `delta_referencia`.
pub fn aplicar_arrastre_ui(
    rt: &RectTransformData,
    padre_ref: [f32; 4],
    delta_ref: [f32; 2],
    modo: ModoArrastreUi,
) -> RectTransformData {
    if delta_ref[0] == 0.0 && delta_ref[1] == 0.0 {
        return rt.clone();
    }

    let mut out = rt.clone();

    let span_x = (rt.anchor_max[0] - rt.anchor_min[0]) * padre_ref[2];
    let span_y = (rt.anchor_max[1] - rt.anchor_min[1]) * padre_ref[3];

    match modo {
        ModoArrastreUi::Mover => {
            for eje in 0..2 {
                let estirado = (rt.anchor_min[eje] - rt.anchor_max[eje]).abs() > 1e-6;
                if estirado {
                    out.size_delta[eje] += delta_ref[eje];
                } else {
                    out.anchored_position[eje] += delta_ref[eje];
                }
            }
        }
        ModoArrastreUi::Esquina => {
            // Tamaño inicial en referencia (span de anclas + size_delta).
            let w_ref = span_x + rt.size_delta[0];
            let h_ref = span_y + rt.size_delta[1];

            // La esquina bajo el puntero se mueve con el delta en
            // pantalla: en X el delta de referencia es directo; en Y hay
            // que deshacer el giro de `delta_referencia` (allí la Y se
            // invierte porque `anchored_position` crece hacia arriba,
            // pero el tamaño crece hacia abajo en pantalla).
            let w_new = (w_ref + delta_ref[0]).max(10.0);
            let h_new = (h_ref - delta_ref[1]).max(10.0);

            out.size_delta = [w_new - span_x, h_new - span_y];

            // Reajustar `anchored_position` para fijar la esquina
            // superior-izquierda (en pantalla) del rect, despejando de
            // `resolve_ui_rect_in` con el nuevo tamaño:
            //   x = ax0 + span*pivot_x + apos_x - w*pivot_x (constante)
            //     => apos_x += (w_new - w_ref) * pivot_x
            //   y = ay0 + span*(1-pivot_y) - apos_y - h*(1-pivot_y)
            //     => apos_y -= (h_new - h_ref) * (1 - pivot_y)
            let dw = w_new - w_ref;
            let dh = h_new - h_ref;
            out.anchored_position[0] = rt.anchored_position[0] + dw * rt.pivot[0];
            out.anchored_position[1] =
                rt.anchored_position[1] - dh * (1.0 - rt.pivot[1]);
        }
    }

    out
}

/// Contexto de un frame de la GameView para el arrastre de autorado
/// (V4c): el documento y el colocado ya derivados, más los rects.
struct ContextoArrastreUi<'a> {
    doc: Option<&'a glass_ui::documento::Documento>,
    colocado: Option<&'a glass_ui::api::DocumentoColocado>,
    rects: &'a std::collections::HashMap<u64, [f32; 4]>,
}

impl ViewportPanel {
    /// Grupo izquierdo de la barra de la vista Escena (modelo Unity,
    /// captura de D3m3tr10 2026-12-13): Center/Pivot, Local/Global,
    /// rejilla e imán, todo iconos y sin duplicar con la mini ventana
    /// de herramientas. Sustituye la orden 2026-12-07 (Pivot/Global
    /// solo en la barra superior) por la de hoy: como Unity.
    fn opciones_barra_escena(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let pivot = match self.pivot_mode {
                PivotMode::Pivot => "Pivot ▾",
                PivotMode::Center => "Center ▾",
            };
            if ui.button(pivot).on_hover_text("Punto de pivote: Pivot / Center").clicked() {
                self.pivot_mode = match self.pivot_mode {
                    PivotMode::Pivot => PivotMode::Center,
                    PivotMode::Center => PivotMode::Pivot,
                };
            }
            let espacio = match self.coord_space {
                CoordSpace::Global => "Global ▾",
                CoordSpace::Local => "Local ▾",
            };
            if ui.button(espacio).on_hover_text("Espacio de coordenadas: Global / Local").clicked() {
                self.coord_space = match self.coord_space {
                    CoordSpace::Global => CoordSpace::Local,
                    CoordSpace::Local => CoordSpace::Global,
                };
            }
            ui.separator();
            let antes = self.gizmos.clone();
            if boton_icono(ui, egui::vec2(26.0, 22.0), IconoBarra::Rejilla, self.gizmos.show_grid, "Rejilla").clicked() {
                self.gizmos.show_grid = !self.gizmos.show_grid;
            }
            if boton_icono(ui, egui::vec2(26.0, 22.0), IconoBarra::Iman, self.gizmos.snap_enabled, "Imán (snap)").clicked() {
                self.gizmos.snap_enabled = !self.gizmos.snap_enabled;
            }
            ui.add(egui::DragValue::new(&mut self.gizmos.grid_size).speed(0.1).range(0.1..=10.0))
                .on_hover_text("Tamaño de rejilla");
            if self.gizmos != antes {
                let _ = self.gizmos.save();
            }
            ui.separator();
            if boton_icono(ui, egui::vec2(26.0, 22.0), IconoBarra::Centrar, false, "Centrar cámara de escena").clicked() {
                self.editor_cam_center = [3.5, 1.5, 0.0];
                self.editor_cam_dist = 10.0;
                self.editor_cam_pitch = 0.25;
                self.editor_cam_yaw = 0.0;
            }
        });
    }

    pub fn is_playing(&self) -> bool {
        self.play_state == PlayState::Playing
    }

    /// Tamaño en píxeles del icono de un componente a `dist` de la cámara
    /// del editor: base 24 px por la escala del usuario; con Iconos 3D
    /// además escala con la distancia (perspectiva, referencia 10 m).
    fn tam_icono(&self, dist: f32) -> f32 {
        let base = 24.0 * self.gizmos.icon_scale;
        if self.gizmos.icons_3d {
            (base * (10.0 / dist.max(0.1))).clamp(8.0, 96.0)
        } else {
            base
        }
    }

    /// Punto de mundo donde aterriza un asset soltado en `pos`: la
    /// superficie de la geometría bajo el cursor si la hay.
    fn punto_soltado(
        &self,
        pos: egui::Pos2,
        view_proj: &[f32; 16],
        rect: egui::Rect,
        scene_state: &Arc<Mutex<SceneState>>,
    ) -> Option<[f32; 3]> {
        let (origin, dir) = gizmo_3d::screen_ray(pos, view_proj, rect)?;
        let state = scene_state.lock().ok()?;
        let matrices = state.compute_world_matrices();
        gizmo_3d::punto_aterrizaje(&state.entities, &matrices, origin, dir, &self.mesh_bounds)
    }

    /// Renderiza la pestaña de Scene View (Edición 3D, Gizmos, PiP Preview y Picking en Edit y Play)
        #[allow(clippy::too_many_arguments)]
    pub fn render_scene_tab(
        &mut self,
        ui: &mut Ui,
        texture_id: Option<TextureId>,
        game_texture_id: Option<TextureId>,
        selected_entity_id: &mut Option<u64>,
        scene_state: &Arc<Mutex<SceneState>>,
        mut mesh: Option<(&mut super::mesh_tool::MeshToolPanel, u64)>,
        hierarchy: &mut HierarchyPanel,
        // Punto de campo modo Canvas (2026-12-08): el panel de Canvas
        // para pintar la columna de herramientas UI en la vista Escena.
        // None en la ruta de compatibilidad (sin panel disponible): la
        // columna muestra entonces las herramientas 3D de siempre.
        canvas_panel: Option<&mut super::canvas_ui::CanvasPanel>,
    ) {
        self.active_tab = ViewportTab::SceneView;

        // Atajos Q, W, E, R, T, Y habilitados en SceneView tanto en Edit como en Play.
        // Con el derecho pulsado W/E/Q son teclas de vuelo: no cambian la herramienta.
        if !ui.memory(|m| m.focused().is_some()) && !ui.input(|i| i.pointer.secondary_down()) {
            ui.input(|i| {
                if i.key_pressed(egui::Key::Q) { self.gizmo_mode = GizmoMode::View; }
                if i.key_pressed(egui::Key::W) { self.gizmo_mode = GizmoMode::Translate; }
                if i.key_pressed(egui::Key::E) { self.gizmo_mode = GizmoMode::Rotate; }
                if i.key_pressed(egui::Key::R) { self.gizmo_mode = GizmoMode::Scale; }
                if i.key_pressed(egui::Key::T) { self.gizmo_mode = GizmoMode::Rect; }
                if i.key_pressed(egui::Key::Y) { self.gizmo_mode = GizmoMode::Transform; }
                if i.key_pressed(egui::Key::Backtick) && i.modifiers.ctrl {
                    self.overlays_visibles = !self.overlays_visibles;
                }
            });
        }

        // Campo 3: barra superior propia de la vista Escena (franja con
        // fondo de panel) con el desplegable Gizmos a la derecha — en
        // Unity el menú vive ahí, no flotando sobre la vista. La vista
        // 3D ocupa el resto de la hoja. (Revierte la orden del usuario
        // de 2026-11-18 «sin barra propia», por su foto de campo
        // ordenada por Rayo en 723dc4f; «Centrar» sigue en la barra
        // principal.)
        let available = ui.available_size();
        let rect_barra = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(available.x, ALTURA_BARRA_ESCENA),
        );
        ui.painter().rect_filled(rect_barra, 0.0, FONDO_BARRA_ESCENA);
        let gizmos_antes = self.gizmos.clone();
        {
            // Grupo izquierdo estilo Unity: Center/Local + rejilla/imán.
            let mut ui_izq = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect_barra)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            self.opciones_barra_escena(&mut ui_izq);
        }
        {
            let mut ui_barra = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect_barra)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            // Corrección 2026-12-11 (modelo Unity, manual «Gizmos
            // menu»/«Game view»: el botón «Gizmos» de la barra de la
            // vista alterna la visibilidad de los gizmos y la flecha
            // junto a la palabra abre el menú por tipo). Antes solo
            // había menú, sin interruptor maestro. En right_to_left lo
            // primero que se añade queda a la derecha: la flecha.
            let respuesta_gizmos = ui_barra.button("▾");
            if ui_barra
                .add(egui::Button::new("Gizmos").selected(self.gizmos.enabled))
                .on_hover_text("Mostrar u ocultar los gizmos de la vista Escena")
                .clicked()
            {
                self.gizmos.enabled = !self.gizmos.enabled;
            }
            // El menú abre con su borde derecho alineado con el del
            // botón (BOTTOM_END): así queda dentro de la Escena. Con
            // el BOTTOM_START de menu_button, sus ~310 px desbordaban
            // ~210 px sobre el Inspector.
            egui::Popup::menu(&respuesta_gizmos)
                .align(egui::RectAlign::BOTTOM_END)
                .align_alternatives(&[])
                .show(|ui| {
                    ui.set_min_width(280.0);
                    // Campo 4: la casilla de los botones de herramientas es
                    // LA PRIMERA de la lista, como ordenó D3m3tr10.
                    ui.checkbox(
                        &mut self.gizmos.show_tool_buttons,
                        "Botones de herramientas",
                    );
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.gizmos.icons_3d, "Iconos 3D");
                        ui.add(
                            egui::Slider::new(&mut self.gizmos.icon_scale, 0.25..=3.0)
                                .text("Tamaño"),
                        );
                    });

                    ui.checkbox(
                        &mut self.gizmos.show_nameplates,
                        "Nombres de objetos",
                    );
                    ui.checkbox(
                        &mut self.gizmos.selection_outline,
                        "Contorno de selección",
                    );
                    ui.checkbox(
                        &mut self.gizmos.colliders_always,
                        "Contornos de collider siempre",
                    );
                    ui.separator();
                    ui.label(egui::RichText::new("Componentes integrados").strong());
                    egui::Grid::new("gizmos_componentes")
                        .num_columns(3)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("").small().strong());
                            ui.label(egui::RichText::new("Icono").small().strong());
                            ui.label(egui::RichText::new("Gizmo").small().strong());
                            ui.end_row();

                            ui.label("Cámara");
                            ui.checkbox(&mut self.gizmos.icon_camera, "");
                            ui.checkbox(&mut self.gizmos.gizmo_camera, "");
                            ui.end_row();

                            ui.label("Luz");
                            ui.checkbox(&mut self.gizmos.icon_light, "");
                            ui.checkbox(&mut self.gizmos.gizmo_light, "");
                            ui.end_row();

                            ui.label("Collider");
                            ui.label(egui::RichText::new("—").weak());
                            ui.checkbox(&mut self.gizmos.gizmo_collider, "");
                            ui.end_row();

                            ui.label("Character Controller");
                            ui.label(egui::RichText::new("—").weak());
                            ui.checkbox(&mut self.gizmos.gizmo_character, "");
                            ui.end_row();
                        });
                });
            // Grupo derecho estilo Unity: opciones de vista + Gizmos.
            // (Sombreado/2D/luz/audio/efectos no existen aún como
            // subsistemas: no se ponen botones muertos.)
            ui_barra.separator();
            let total_ms = glass_core::profiling::frame_timing_snapshot().total.avg_us / 1000.0;
            ui_barra.menu_button(format!("{total_ms:.2} ms ▾"), |ui| {
                menu_estadisticas_frame(ui);
            });
            let texto = if self.ortho { "Orto" } else { "Persp" };
            if ui_barra.button(texto)
                .on_hover_text("Perspectiva / ortográfica").clicked() {
                self.ortho = !self.ortho;
            }
            if boton_icono(
                &mut ui_barra,
                egui::vec2(28.0, 22.0),
                IconoBarra::Game,
                self.mini_game_visible,
                "Camera Preview: lo que ve la cámara, sobre la Escena",
            )
            .clicked()
            {
                self.mini_game_visible = !self.mini_game_visible;
            }
        }
        if self.gizmos != gizmos_antes {
            let _ = self.gizmos.save();
        }
        // La vista 3D ocupa la hoja menos la barra.
        ui.allocate_space(egui::vec2(available.x, ALTURA_BARRA_ESCENA));
        let available = ui.available_size();
        self.scene_width = available.x.max(64.0);
        self.scene_height = available.y.max(64.0);
        self.width = self.scene_width;
        self.height = self.scene_height;

        let cy = self.editor_cam_pitch.cos();
        let sy = self.editor_cam_pitch.sin();
        let cx = self.editor_cam_yaw.sin();
        let cz = self.editor_cam_yaw.cos();

        let eye = [
            self.editor_cam_center[0] + self.editor_cam_dist * cy * cx,
            self.editor_cam_center[1] + self.editor_cam_dist * sy,
            self.editor_cam_center[2] + self.editor_cam_dist * cy * cz,
        ];
        let cam_right = [cz, 0.0, -cx];
        let cam_up = [-sy * cx, cy, -sy * cz];

        let view = gizmo_3d::look_at(eye, self.editor_cam_center, [0.0, 1.0, 0.0]);
        // Far 1000: con dist hasta 200 el pivote no debe quedar recortado.
        let proj = if self.ortho { gizmo_3d::ortho_matrix(self.ortho_size, (self.scene_width / self.scene_height).max(0.1), 0.1, 1000.0) } else { gizmo_3d::perspective_matrix(45.0_f32.to_radians(), (self.scene_width / self.scene_height).max(0.1), 0.1, 1000.0) };
        let view_proj = gizmo_3d::matmul(&proj, &view);
        let malla_activa = mesh.is_some();

        Frame::canvas(ui.style()).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(self.scene_width, self.scene_height), egui::Sense::click_and_drag());
            self.rect_escena = rect;
            self.scene_hovered = response.hovered();
            let mouse_pos = ui.input(|i| i.pointer.hover_pos());

            if let Some(id) = texture_id {
                let sized_tex = SizedTexture::new(id, vec2(self.scene_width, self.scene_height));
                Image::from_texture(sized_tex).paint_at(ui, rect);
            }

            // Botón «⏱ … ms ▾» superpuesto (a la izquierda de «Gizmos»):
            // el tiempo del frame como desplegable con todas las
            // estadísticas dentro, incluidos los polígonos (P8; sustituye
            // a la antigua pestaña Frametime).
            // Gizmo de orientación de ejes (estilo Unity): esquina superior derecha, debajo de «Gizmos».
            if self.overlays_visibles {
                let (pos_tools, _, _) =
                    posiciones_overlays_scene(rect.width(), rect.height());

                // Campo 4: la columna de botones de herramientas se oculta
                // desde la primera casilla del menú Gizmos. La Rejilla es un
                // ajuste, no un botón de herramienta: queda. (Punto 2: los
                // botones Pivot/Global se eliminaron de la vista Escena.)
                if self.gizmos.show_tool_buttons {
                // Mini ventana de herramientas FLOTANTE y arrastrable
                // por su asa, como la barra de Unity (orden
                // 2026-12-16): la posición se guarda en sesión y se
                // limita a la vista Escena. Solo vive en Escena:
                // en la vista Juego no hay herramientas.
                let tam_tools = egui::vec2(52.0, 256.0);
                let pos_tools_abs = limitar_posicion(
                    self.pos_herramientas
                        .unwrap_or_else(|| rect.left_top() + egui::vec2(pos_tools[0], pos_tools[1])),
                    tam_tools,
                    rect,
                );
                let mut delta_tools = egui::Vec2::ZERO;
                egui::Area::new(egui::Id::new("tools_escena"))
                    .current_pos(pos_tools_abs)
                    .movable(false)
                    .show(ui.ctx(), |ui| {
                        marco_mini_ventana().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let asa = asa_arrastre(ui, TAM_BOTON_HERRAMIENTA.x);
                        if asa.dragged() {
                            delta_tools = asa.drag_delta();
                        }
                        let btn_size = TAM_BOTON_HERRAMIENTA;
                        // Punto de campo modo Canvas (2026-12-08): en
                        // modo Canvas la columna cambia a las herramientas
                        // de UI; fuera de él, las 6 de 3D de siempre. Sin
                        // panel de Canvas disponible (ruta de compat), la
                        // columna cae a las 3D aunque modo_canvas sea true.
                        match canvas_panel {
                            Some(panel) if self.modo_canvas => {
                                panel.render_herramientas_ui_columna(
                                    ui,
                                    scene_state,
                                    selected_entity_id,
                                );
                            }
                            _ => {
                                let mut tool_btn = |ui: &mut egui::Ui, mode: GizmoMode, icono: IconoBarra, tip: &str| {
                                    let selected = self.gizmo_mode == mode;
                                    if boton_icono(ui, btn_size, icono, selected, tip).clicked() {
                                        self.gizmo_mode = mode;
                                    }
                                };

                                tool_btn(ui, GizmoMode::View, IconoBarra::Mano, "Herramienta Mano [Q]\nNavegar y desplazar vista (Pan libre)");
                                tool_btn(ui, GizmoMode::Translate, IconoBarra::Mover, "Herramienta Mover [W]\nTrasladar objeto en ejes X, Y, Z");
                                tool_btn(ui, GizmoMode::Rotate, IconoBarra::Rotar, "Herramienta Rotar [E]\nRotar objeto con anillos orbitales");
                                tool_btn(ui, GizmoMode::Scale, IconoBarra::Escala, "Herramienta Escalar [R]\nEscalar geometría 3D");
                                tool_btn(ui, GizmoMode::Rect, IconoBarra::Rect, "Herramienta Rect [T]\nEdición rectangular 2D / UI");
                                tool_btn(ui, GizmoMode::Transform, IconoBarra::Transform, "Herramienta Transform [Y]\nMover, rotar y escalar combinado");
                            }
                        }
                        });
                    });
                if delta_tools != egui::Vec2::ZERO {
                    self.pos_herramientas = Some(limitar_posicion(
                        pos_tools_abs + delta_tools,
                        tam_tools,
                        rect,
                    ));
                } else if self.pos_herramientas.is_some() {
                    // Mantenerla dentro si la vista se encogió.
                    self.pos_herramientas = Some(pos_tools_abs);
                }
                }

            }

            egui::Area::new(egui::Id::new("gizmo_ejes_escena"))
                .fixed_pos(rect.right_top() + egui::vec2(-100.0, 44.0))
                .show(ui.ctx(), |ui| {
                    let (respuesta, pintor) = ui.allocate_painter(egui::vec2(84.0, 84.0), egui::Sense::click());
                    let centro = respuesta.rect.center();
                    let dirs = direcciones_ejes_2d(self.editor_cam_yaw, self.editor_cam_pitch);
                    let colores = [
                        egui::Color32::from_rgb(220, 60, 60),
                        egui::Color32::from_rgb(60, 200, 60),
                        egui::Color32::from_rgb(60, 120, 230),
                    ];
                    let etiquetas = ["X", "Y", "Z"];
                    for (i, dir) in dirs.iter().enumerate() {
                        let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
                        if len < 0.15 {
                            // Eje hacia el observador: círculo con su etiqueta en el centro.
                            pintor.circle_filled(centro, 6.0, colores[i]);
                            pintor.text(centro, egui::Align2::CENTER_CENTER, etiquetas[i], egui::FontId::proportional(11.0), egui::Color32::WHITE);
                        } else {
                            let punta = centro + egui::vec2(dir.0, dir.1) * 28.0;
                            pintor.line_segment([centro, punta], egui::Stroke::new(2.0, colores[i]));
                            pintor.circle_filled(punta, 5.0, colores[i]);
                            pintor.text(punta, egui::Align2::CENTER_CENTER, etiquetas[i], egui::FontId::proportional(11.0), egui::Color32::WHITE);
                        }
                    }
                    if respuesta.clicked() {
                        if let Some(pos) = respuesta.interact_pointer_pos() {
                            let rel = pos - centro;
                            if rel.length() < 10.0 {
                                // Centro: conmuta orto/persp, salvo que un eje degenerado esté en el centro.
                                let degenerado = dirs.iter().position(|d| (d.0 * d.0 + d.1 * d.1).sqrt() < 0.15);
                                if let Some(i) = degenerado {
                                    let eje = [EjeVista::X, EjeVista::Y, EjeVista::Z][i];
                                    let (yaw, pitch) = snap_eje_a_camara(eje);
                                    self.editor_cam_yaw = yaw;
                                    self.editor_cam_pitch = pitch;
                                } else {
                                    self.ortho = !self.ortho;
                                }
                            } else {
                                // Extremo más cercano (14 px de tolerancia).
                                let mut mejor = 0usize;
                                let mut mejor_dist = f32::MAX;
                                for (i, dir) in dirs.iter().enumerate() {
                                    let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
                                    if len < 0.15 {
                                        continue;
                                    }
                                    let punta = centro + egui::vec2(dir.0, dir.1) * 28.0;
                                    let d = (pos - punta).length();
                                    if d < mejor_dist {
                                        mejor_dist = d;
                                        mejor = i;
                                    }
                                }
                                if mejor_dist < 14.0 {
                                    let eje = [EjeVista::X, EjeVista::Y, EjeVista::Z][mejor];
                                    let (yaw, pitch) = snap_eje_a_camara(eje);
                                    self.editor_cam_yaw = yaw;
                                    self.editor_cam_pitch = pitch;
                                }
                            }
                            ui.ctx().request_repaint();
                        }
                    }
                });

            // Recorte al rect de la vista Escena: todos los gizmos 3D
            // (collider, cámara, luz, personaje, contorno de selección,
            // overlay de malla, gizmo de transformación) se dibujan con
            // este painter. Sin el recorte, `world_to_screen` proyecta
            // esquinas fuera del frustum fuera de `rect` y las líneas se
            // salían de la vista (el marco del collider pintaba sobre la
            // barra de pestañas y la Jerarquía). `with_clip_rect`
            // intersecta con el clip del padre: el recorte es `rect`.
            let painter_recortado = ui.painter().with_clip_rect(rect);
            let painter = &painter_recortado;

            // La rejilla ya no se pinta aquí: la dibuja el renderer en
            // el pase 3D de la escena (con profundidad), subida por la
            // app con set_editor_grid_lines.

            // Dibujar Gizmos de Cámaras y Luces de la escena (estilo Unity Scene View).
            // Las matrices de mundo se resuelven una sola vez por frame: los
            // gizmos, el picking y el bounding box deben coincidir exactamente
            // con la geometría que el renderer dibuja, incluidos los hijos.
            let gizmo_world_matrices = scene_state
                .lock()
                .map(|s| s.compute_world_matrices())
                .unwrap_or_default();

            // Mundo e inversa de la entidad cuya malla se edita. Sin alguna
            // de las dos no hay overlay ni entrada de malla en este frame.
            let mesh_world_inv = mesh.as_ref().and_then(|(_, entity_id)| {
                gizmo_world_matrices
                    .get(entity_id)
                    .copied()
                    .or_else(|| {
                        scene_state.lock().ok().and_then(|s| {
                            s.entities.iter().find(|e| e.id == *entity_id).map(|ent| {
                                glass_core::mat4_from_trs_euler(
                                    ent.transform.position,
                                    ent.transform.rotation(),
                                    ent.transform.scale,
                                )
                            })
                        })
                    })
            }).and_then(|world| {
                glass_core::mat4_inverse_affine(world).map(|inv| (world, inv))
            });

            if let Ok(state) = scene_state.lock() {
                for ent in &state.entities {
                    if !ent.active {
                        continue;
                    }
                    let is_sel = *selected_entity_id == Some(ent.id);
                    let world = gizmo_world_matrices
                        .get(&ent.id)
                        .copied()
                        .unwrap_or_else(|| {
                            glass_core::mat4_from_trs_euler(
                                ent.transform.position,
                                ent.transform.rotation(),
                                ent.transform.scale,
                            )
                        });
                    let ent_pos = glass_core::mat4_translation(world);
                    let dist = ((eye[0] - ent_pos[0]).powi(2)
                        + (eye[1] - ent_pos[1]).powi(2)
                        + (eye[2] - ent_pos[2]).powi(2))
                    .sqrt();

                    if self.gizmos.enabled
                        && ent.camera.is_some()
                        && (self.gizmos.icon_camera
                            || (is_sel && self.gizmos.gizmo_camera))
                    {
                        gizmo_3d::draw_camera_gizmo(
                            painter,
                            ent,
                            &world,
                            &view_proj,
                            rect,
                            is_sel,
                            self.tam_icono(dist),
                            self.gizmos.icon_camera,
                            self.gizmos.gizmo_camera,
                        );
                    }
                    if self.gizmos.enabled
                        && ent.light.is_some()
                        && (self.gizmos.icon_light
                            || (is_sel && self.gizmos.gizmo_light))
                    {
                        gizmo_3d::draw_light_gizmo(
                            painter,
                            ent,
                            &world,
                            &view_proj,
                            rect,
                            is_sel,
                            self.tam_icono(dist),
                            self.gizmos.icon_light,
                            self.gizmos.gizmo_light,
                        );
                    }

                    // Regla del usuario (2026-11-20): el contorno del
                    // collider NO se dibuja por estar seleccionada la
                    // entidad; solo si su collider concreto está en
                    // edición en el Inspector o si la opción global
                    // «contornos siempre» está activa.
                    if self.gizmos.enabled
                        && self.gizmos.gizmo_collider
                        && (self.gizmos.colliders_always
                            || (is_sel && self.collider_activo.is_some_and(|(id, _)| id == ent.id)))
                    {
                        // Con «contornos siempre» se dibuja todo (incluidos
                        // Malla+Formas a la vez); en edición normal, SOLO el
                        // collider activo del Inspector.
                        let dibujo = if self.gizmos.colliders_always {
                            gizmo_3d::collider_dibujo(ent, glass_core::mat4_scale(world))
                        } else {
                            match self.collider_activo {
                                Some((id, activo)) if id == ent.id => gizmo_3d::collider_dibujo_activo(
                                    ent,
                                    glass_core::mat4_scale(world),
                                    activo,
                                ),
                                _ => gizmo_3d::ColliderDibujo::Ninguno,
                            }
                        };

                        match dibujo {
                            gizmo_3d::ColliderDibujo::Formas(formas) => {
                                // Las formas ya vienen en tamaño de mundo
                                // (como las coloca la física): la pose de
                                // dibujo va SIN escala o se aplica dos veces.
                                gizmo_3d::draw_collider_gizmo(
                                    painter,
                                    &formas,
                                    &glass_core::mat4_sin_escala(world),
                                    &view_proj,
                                    rect,
                                    is_sel,
                                );
                            }
                            gizmo_3d::ColliderDibujo::Malla => {
                                let color = egui::Color32::from_rgba_unmultiplied(
                                    90,
                                    255,
                                    130,
                                    if is_sel { 255 } else { 130 },
                                );
                                let grosor = if is_sel { 1.8 } else { 1.2 };
                                let alambre = ent
                                    .mesh
                                    .as_ref()
                                    .and_then(|m| self.mesh_wireframes.get(&m.model));
                                if let Some(alambre) = alambre {
                                    let segmentos: &[[[f32; 3]; 2]] = match ent
                                        .physics
                                        .as_ref()
                                        .map(|p| p.mesh_collider)
                                    {
                                        Some(glass_core::MeshColliderMode::Convex) => {
                                            &alambre.casco
                                        }
                                        Some(glass_core::MeshColliderMode::TriMesh) => {
                                            &alambre.caracteristicas
                                        }
                                        _ => &[],
                                    };
                                    gizmo_3d::dibujar_segmentos(
                                        painter,
                                        segmentos,
                                        &world,
                                        &view_proj,
                                        rect,
                                        color,
                                        grosor,
                                    );
                                } else {
                                    // Respaldo para modelos sin geometría CPU retenida.
                                    let (lo, hi) =
                                        gizmo_3d::entity_local_bounds(ent, &self.mesh_bounds);
                                    gizmo_3d::dibujar_caja(
                                        painter,
                                        lo,
                                        hi,
                                        &world,
                                        &view_proj,
                                        rect,
                                        color,
                                        grosor,
                                    );
                                }
                            }
                            gizmo_3d::ColliderDibujo::MallaYFormas(formas) => {
                                // El alambre de la malla usa la matriz completa;
                                // las formas ya tienen tamaño de mundo y usan la
                                // pose sin escala, exactamente como la física.
                                let color = egui::Color32::from_rgba_unmultiplied(
                                    90,
                                    255,
                                    130,
                                    if is_sel { 255 } else { 130 },
                                );
                                let grosor = if is_sel { 1.8 } else { 1.2 };
                                let alambre = ent
                                    .mesh
                                    .as_ref()
                                    .and_then(|m| self.mesh_wireframes.get(&m.model));
                                if let Some(alambre) = alambre {
                                    let segmentos: &[[[f32; 3]; 2]] = match ent
                                        .physics
                                        .as_ref()
                                        .map(|p| p.mesh_collider)
                                    {
                                        Some(glass_core::MeshColliderMode::Convex) => {
                                            &alambre.casco
                                        }
                                        Some(glass_core::MeshColliderMode::TriMesh) => {
                                            &alambre.caracteristicas
                                        }
                                        _ => &[],
                                    };
                                    gizmo_3d::dibujar_segmentos(
                                        painter,
                                        segmentos,
                                        &world,
                                        &view_proj,
                                        rect,
                                        color,
                                        grosor,
                                    );
                                } else {
                                    let (lo, hi) =
                                        gizmo_3d::entity_local_bounds(ent, &self.mesh_bounds);
                                    gizmo_3d::dibujar_caja(
                                        painter,
                                        lo,
                                        hi,
                                        &world,
                                        &view_proj,
                                        rect,
                                        color,
                                        grosor,
                                    );
                                }
                                gizmo_3d::draw_collider_gizmo(
                                    painter,
                                    &formas,
                                    &glass_core::mat4_sin_escala(world),
                                    &view_proj,
                                    rect,
                                    is_sel,
                                );
                            }
                            gizmo_3d::ColliderDibujo::Ninguno => {}
                        }
                    }

                    // La cápsula sigue la misma regla que los colliders:
                    // solo con su componente expandido o con la opción
                    // global «contornos siempre».
                    if self.gizmos.enabled
                        && self.gizmos.gizmo_character
                        && (self.gizmos.colliders_always
                            || (is_sel
                                && self.collider_activo
                                    == Some((ent.id, gizmo_3d::ColliderActivo::Personaje))))
                    {
                        if let Some(ch) = &ent.character {
                            gizmo_3d::draw_character_gizmo(
                                painter,
                                ch,
                                &glass_core::mat4_sin_escala(world),
                                &view_proj,
                                rect,
                                is_sel,
                            );
                        }
                    }
                }

                // Dibujar Bounding Box 3D del objeto seleccionado (funciona tanto en Edit como en Play)
                if self.gizmos.enabled && self.gizmos.selection_outline {
                    if let Some(target_id) = *selected_entity_id {
                        if let Some(ent) = state.entities.iter().find(|e| e.id == target_id) {
                            let is_pure_cam_or_light = (ent.camera.is_some() || ent.light.is_some()) && ent.mesh.is_none();
                            if !is_pure_cam_or_light {
                                let world = gizmo_world_matrices
                                    .get(&ent.id)
                                    .copied()
                                    .unwrap_or_else(|| {
                                        glass_core::mat4_from_trs_euler(
                                            ent.transform.position,
                                            ent.transform.rotation(),
                                            ent.transform.scale,
                                        )
                                    });
                                gizmo_3d::draw_selection_outline(
                                    painter,
                                    ent,
                                    &world,
                                    &view_proj,
                                    rect,
                                    &self.mesh_bounds,
                                    self.gizmos.show_nameplates,
                                );
                            }
                        }
                    }
                }
            }

            // Overlay de la malla en edición, incluida la previsualización
            // del desplazamiento del gizmo o del agarre.
            if let (Some((panel, _)), Some((world, inv))) = (&mut mesh, mesh_world_inv) {
                if let Some(session) = panel.session.as_ref() {
                    let delta = if panel.view.gizmo_axis.is_some() {
                        panel.view.drag_delta_world
                    } else if let Some(g) = panel.view.grab.as_ref() {
                        g.delta_world
                    } else {
                        [0.0; 3]
                    };
                    let offset_local = if delta == [0.0; 3] {
                        [0.0; 3]
                    } else {
                        let origen_local = glass_core::mat4_transform_point(inv, [0.0; 3]);
                        let destino_local = glass_core::mat4_transform_point(inv, delta);
                        panel.snap_local([
                            destino_local[0] - origen_local[0],
                            destino_local[1] - origen_local[1],
                            destino_local[2] - origen_local[2],
                        ])
                    };
                    let sel_set: std::collections::HashSet<u32> =
                        panel.selection_vert_indices().into_iter().collect();
                    let project = |p_local| {
                        gizmo_3d::world_to_screen(
                            glass_core::mat4_transform_point(world, p_local),
                            &view_proj,
                            rect,
                        )
                    };
                    let depth = |p_local| {
                        let p = glass_core::mat4_transform_point(world, p_local);
                        let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
                        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
                    };
                    painter.extend(super::mesh_view::overlay_shapes(
                        &session.mesh.verts,
                        &session.mesh.faces,
                        &panel.selected_faces,
                        &sel_set,
                        offset_local,
                        panel.centroide_seleccion(),
                        super::mesh_view::gizmo_len(&session.mesh.verts),
                        panel.view.gizmo_axis,
                        &project,
                        &depth,
                    ));
                }
            }

                        // Dibujar Gizmo 3D interactivo si hay entidades seleccionadas.
            // La edición de malla suspende el gizmo de transform.
            let mut hovered_gizmo_axis = GizmoAxis::None;
            if !malla_activa && self.gizmo_mode != GizmoMode::View {
                let selected_pos = if hierarchy.selected_entities.is_empty() {
                    None
                } else {
                    // Recopilar posiciones de mundo de todas las entidades seleccionadas.
                    scene_state.lock().ok().and_then(|s| {
                        let matrices = s.compute_world_matrices();
                        let posiciones_mundo: Vec<[f32; 3]> = hierarchy
                            .selected_entities
                            .iter()
                            .filter_map(|&eid| {
                                if let Some(w) = matrices.get(&eid) {
                                    Some(glass_core::mat4_translation(*w))
                                } else {
                                    s.entities
                                        .iter()
                                        .find(|e| e.id == eid)
                                        .map(|e| e.transform.position)
                                }
                            })
                            .collect();
                        if posiciones_mundo.is_empty() {
                            None
                        } else {
                            let indice_primaria = posiciones_mundo.len() - 1;
                            Some(calcular_pivote_multi(
                                &posiciones_mundo,
                                indice_primaria,
                                self.pivot_mode,
                            ))
                        }
                    })
                };

                // NOTA: con múltiples entidades seleccionadas el gizmo se dibuja
                // en el pivote del conjunto, pero el arrastre aún mueve solo la
                // primaria. Se completará en el paquete U1-C2.
                if let Some(pos) = selected_pos {
                    hovered_gizmo_axis = gizmo_3d::render_3d_transform_gizmo(
                        painter,
                        pos,
                        &view_proj,
                        rect,
                        mouse_pos,
                        self.gizmo_mode,
                        self.active_drag_axis,
                    );
                }
            }

            // Gestión reactiva del cursor del ratón
            if response.hovered() {
                if self.gizmo_mode == GizmoMode::View {
                    ui.ctx().set_cursor_icon(if response.dragged() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    });
                } else if hovered_gizmo_axis != GizmoAxis::None || self.active_drag_axis != GizmoAxis::None {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }

            // Estado de vuelo. Se activa al PULSAR el derecho sobre el viewport.
            // drag_started no sirve porque espera el umbral de arrastre y no
            // dejaría volar sin mover el ratón. Dura hasta soltar el botón,
            // aunque el cursor salga del rect.
            let (secondary_pressed, secondary_held) = ui.input(|i| {
                (
                    i.pointer.button_pressed(egui::PointerButton::Secondary),
                    i.pointer.secondary_down(),
                )
            });
            if secondary_pressed && response.hovered() {
                self.fly_active = true;
            }
            if !secondary_held {
                self.fly_active = false;
            }

            // Rueda. Durante el vuelo ajusta su velocidad (Unity). Sin Alt
            // acerca hacia el pivote sin moverlo (Unity 3D). Con Alt acerca
            // hacia el cursor desplazando el centro por su rayo (Alt+rueda de Unity).
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 && self.fly_active {
                self.fly_speed = (self.fly_speed * (1.0 + scroll * 0.002)).clamp(0.5, 200.0);
                ui.ctx().request_repaint();
            } else if scroll.abs() > 0.0 && response.hovered() {
                if self.ortho {
                    self.ortho_size = (self.ortho_size * (1.0 - scroll * 0.001)).clamp(0.5, 100.0);
                    ui.ctx().request_repaint();
                } else {
                    let old_dist = self.editor_cam_dist;
                    let new_dist = (old_dist * (1.0 - scroll * 0.001)).clamp(0.5, 200.0);
                    let is_alt = ui.input(|i| i.modifiers.alt);
                    if let Some(mp) = mouse_pos.filter(|_| is_alt) {
                        let aspect = (self.scene_width / self.scene_height).max(0.1);
                        let tan_half = 22.5_f32.to_radians().tan();
                        let ndc_x = 2.0 * (mp.x - rect.min.x) / rect.width() - 1.0;
                        let ndc_y = 1.0 - 2.0 * (mp.y - rect.min.y) / rect.height();
                        let fwd = [-cy * cx, -sy, -cy * cz];
                        let off_x = ndc_x * tan_half * aspect;
                        let off_y = ndc_y * tan_half;
                        let mut ray = [
                            fwd[0] + cam_right[0] * off_x + cam_up[0] * off_y,
                            fwd[1] + cam_right[1] * off_x + cam_up[1] * off_y,
                            fwd[2] + cam_right[2] * off_x + cam_up[2] * off_y,
                        ];
                        let len = (ray[0] * ray[0] + ray[1] * ray[1] + ray[2] * ray[2]).sqrt().max(1e-6);
                        ray = [ray[0] / len, ray[1] / len, ray[2] / len];
                        let paso = old_dist - new_dist;
                        self.editor_cam_center[0] += ray[0] * paso;
                        self.editor_cam_center[1] += ray[1] * paso;
                        self.editor_cam_center[2] += ray[2] * paso;
                    }
                    self.editor_cam_dist = new_dist;
                    ui.ctx().request_repaint();
                }
            }

            // Atajo 5: conmuta perspectiva/ortográfica (estilo Numpad 5 de Blender).
            // Igual que F, solo con la vista de escena bajo el cursor.
            if response.hovered() && ui.input(|i| i.key_pressed(egui::Key::Num5)) {
                self.ortho = !self.ortho;
                ui.ctx().request_repaint();
            }
            // Entrada de la malla: agarre, gizmo propio y picking local.
            if let (Some((panel, _)), Some((world, inv))) = (&mut mesh, mesh_world_inv) {
                if panel.session.is_some() {
                    let (primary_pressed, primary_released, primary_down, is_alt, additive) =
                        ui.input(|i| {
                            (
                                i.pointer.button_pressed(egui::PointerButton::Primary),
                                i.pointer.button_released(egui::PointerButton::Primary),
                                i.pointer.primary_down(),
                                i.modifiers.alt,
                                i.modifiers.shift,
                            )
                        });
                    let normalizar = |v: [f32; 3]| {
                        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
                            .sqrt()
                            .max(1e-6);
                        [v[0] / len, v[1] / len, v[2] / len]
                    };
                    let a_local = |d: [f32; 3]| {
                        let cero = glass_core::mat4_transform_point(inv, [0.0; 3]);
                        let p = glass_core::mat4_transform_point(inv, d);
                        [p[0] - cero[0], p[1] - cero[1], p[2] - cero[2]]
                    };
                    let project_rel = |p_local| {
                        gizmo_3d::world_to_screen(
                            glass_core::mat4_transform_point(world, p_local),
                            &view_proj,
                            rect,
                        )
                        .map(|p| [p.x - rect.min.x, p.y - rect.min.y])
                    };

                    // Arranque del agarre sobre el plano perpendicular a la vista.
                    if panel.view.grab_requested && panel.view.grab.is_none() {
                        if let (Some(centroide_local), Some(pos)) =
                            (panel.centroide_seleccion(), mouse_pos)
                        {
                            let centroid_world =
                                glass_core::mat4_transform_point(world, centroide_local);
                            let normal = normalizar([
                                centroid_world[0] - eye[0],
                                centroid_world[1] - eye[1],
                                centroid_world[2] - eye[2],
                            ]);
                            if let Some((o_w, d_w)) =
                                gizmo_3d::screen_ray(pos, &view_proj, rect)
                            {
                                if let Some(start) = super::mesh_keymap::plane_point(
                                    o_w,
                                    d_w,
                                    centroid_world,
                                    normal,
                                ) {
                                    panel.view.grab = Some(super::mesh_view::GrabView {
                                        centroid_world,
                                        normal_world: normal,
                                        start_world: start,
                                        delta_world: [0.0; 3],
                                    });
                                    panel.view.grab_requested = false;
                                }
                            }
                        }
                    }

                    // Seguimiento del agarre sobre su plano original.
                    if let (Some(g), Some(pos)) = (panel.view.grab.as_mut(), mouse_pos) {
                        if let Some((o_w, d_w)) = gizmo_3d::screen_ray(pos, &view_proj, rect) {
                            if let Some(p) = super::mesh_keymap::plane_point(
                                o_w,
                                d_w,
                                g.centroid_world,
                                g.normal_world,
                            ) {
                                g.delta_world = [
                                    p[0] - g.start_world[0],
                                    p[1] - g.start_world[1],
                                    p[2] - g.start_world[2],
                                ];
                                ui.ctx().request_repaint();
                            }
                        }
                    }

                    // El eje del gizmo de malla se captura al pulsar.
                    if primary_pressed
                        && response.hovered()
                        && !is_alt
                        && panel.view.grab.is_none()
                    {
                        if let (Some(centroide_local), Some(pos), Some(session)) = (
                            panel.centroide_seleccion(),
                            mouse_pos,
                            panel.session.as_ref(),
                        ) {
                            if let Some(axis) = super::mesh_view::hit_gizmo_axis(
                                centroide_local,
                                super::mesh_view::gizmo_len(&session.mesh.verts),
                                [pos.x - rect.min.x, pos.y - rect.min.y],
                                &project_rel,
                            ) {
                                panel.view.gizmo_axis = Some(axis);
                                panel.view.gizmo_start = [pos.x, pos.y];
                                panel.view.drag_delta_world = [0.0; 3];
                            }
                        }
                    }

                    // Avance total sobre el eje transformado a mundo.
                    if let (Some(axis), Some(pos)) = (panel.view.gizmo_axis, mouse_pos) {
                        if primary_down {
                            if let Some(centroide_local) = panel.centroide_seleccion() {
                                let eje_local = match axis {
                                    0 => [1.0, 0.0, 0.0],
                                    1 => [0.0, 1.0, 0.0],
                                    _ => [0.0, 0.0, 1.0],
                                };
                                let origen_world =
                                    glass_core::mat4_transform_point(world, [0.0; 3]);
                                let extremo_world =
                                    glass_core::mat4_transform_point(world, eje_local);
                                let dir_world = normalizar([
                                    extremo_world[0] - origen_world[0],
                                    extremo_world[1] - origen_world[1],
                                    extremo_world[2] - origen_world[2],
                                ]);
                                let centroid_world =
                                    glass_core::mat4_transform_point(world, centroide_local);
                                let start = panel.view.gizmo_start;
                                let amount = gizmo_3d::avance_arrastre_eje(
                                    centroid_world,
                                    dir_world,
                                    &view_proj,
                                    rect,
                                    egui::vec2(pos.x - start[0], pos.y - start[1]),
                                );
                                panel.view.drag_delta_world = [
                                    dir_world[0] * amount,
                                    dir_world[1] * amount,
                                    dir_world[2] * amount,
                                ];
                                ui.ctx().request_repaint();
                            }
                        }
                    }

                    // Al soltar se consolida el arrastre en la sesión.
                    if primary_released && panel.view.gizmo_axis.is_some() {
                        panel.commit_drag_local(a_local(panel.view.drag_delta_world));
                        panel.view.gizmo_axis = None;
                        panel.view.drag_delta_world = [0.0; 3];
                        ui.ctx().request_repaint();
                    }

                    // Un clic confirma el agarre; sin agarre, selecciona malla.
                    if response.clicked() && !is_alt {
                        if let Some(g) = panel.view.grab.take() {
                            panel.commit_drag_local(a_local(g.delta_world));
                            ui.ctx().request_repaint();
                        } else if let Some(pos) = mouse_pos {
                            if let Some((o_w, d_w)) =
                                gizmo_3d::screen_ray(pos, &view_proj, rect)
                            {
                                let o_l = glass_core::mat4_transform_point(inv, o_w);
                                let fin_l = glass_core::mat4_transform_point(
                                    inv,
                                    [o_w[0] + d_w[0], o_w[1] + d_w[1], o_w[2] + d_w[2]],
                                );
                                let d_l = [
                                    fin_l[0] - o_l[0],
                                    fin_l[1] - o_l[1],
                                    fin_l[2] - o_l[2],
                                ];
                                let project_pick = |p_local| {
                                    let rel = project_rel(p_local)?;
                                    let p = glass_core::mat4_transform_point(world, p_local);
                                    let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
                                    let depth =
                                        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                                    Some((rel, depth))
                                };
                                panel.pick_viewport(
                                    o_l,
                                    d_l,
                                    [pos.x - rect.min.x, pos.y - rect.min.y],
                                    &project_pick,
                                    additive,
                                );
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                }
            }

            // Selección por Raycasting al hacer clic en Scene View (¡HABILITADO EN EDIT Y PLAY!)
                        if !malla_activa && response.clicked() && hovered_gizmo_axis == GizmoAxis::None && self.gizmo_mode != GizmoMode::View && !ui.input(|i| i.modifiers.alt) && !self.ui_pulsado {
                let command = ui.input(|i| i.modifiers.command);
                let shift = ui.input(|i| i.modifiers.shift);
                if let Some(pos) = mouse_pos {
                    if let Ok(state) = scene_state.lock() {
                        let world_matrices = state.compute_world_matrices();
                        if let Some(hit_id) = gizmo_3d::pick_entity_at_screen(pos, &state.entities, &world_matrices, &view_proj, rect, eye, &self.mesh_bounds) {
                            if shift {
                                hierarchy.aplicar_rango_desde_ancla(hit_id);
                            } else if command {
                                hierarchy.aplicar_seleccion(hit_id, ModoSeleccion::Toggle);
                            } else {
                                hierarchy.aplicar_seleccion(hit_id, ModoSeleccion::Single);
                            }
                            *selected_entity_id = hierarchy.seleccion_primaria();
                            log::info!("Objeto seleccionado en Scene View por Raycasting: #{}", hit_id);
                            ui.ctx().request_repaint();
                        } else if !command && !shift {
                            // Clic en vacío sin modificadores: deselecciona, como Unity.
                            hierarchy.selected_entities.clear();
                            hierarchy.selected_entity = None;
                            hierarchy.selection_anchor = None;
                            *selected_entity_id = None;
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }

            // Arrastre e interactividad
            // Solo el izquierdo captura el gizmo: un pan o look que empieza
            // sobre él debe navegar, no manipular el objeto.
            // El eje se decide al PULSAR: si se espera a `drag_started()`,
            // un primer movimiento brusco puede haber sacado ya el puntero
            // de un eje muy escorzado (pocos píxeles en pantalla) y la
            // captura se pierde en silencio.
            if !malla_activa
                && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary))
                && !ui.input(|i| i.modifiers.alt)
            {
                self.press_axis = hovered_gizmo_axis;
            }
            if ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                self.press_axis = GizmoAxis::None;
            }
            if !malla_activa
                && response.drag_started()
                && ui.input(|i| i.pointer.primary_down())
                && self.gizmo_mode != GizmoMode::View
                && !ui.input(|i| i.modifiers.alt)
                && !self.ui_pulsado {
                    let eje = if hovered_gizmo_axis != GizmoAxis::None {
                        hovered_gizmo_axis
                    } else {
                        self.press_axis
                    };
                    if eje != GizmoAxis::None {
                        self.active_drag_axis = eje;
                        self.resto_snap = [0.0; 3];
                    }
                }

            if response.drag_stopped() {
                self.active_drag_axis = GizmoAxis::None;
                self.press_axis = GizmoAxis::None;
                self.resto_snap = [0.0; 3];
            }

            if response.dragged() && self.ui_drag.is_none() {
                let delta = response.drag_delta();
                let is_shift = ui.input(|i| i.modifiers.shift);
                let ctrl = ui.input(|i| i.modifiers.ctrl);
                let tecla_v = ui.input(|i| i.key_down(egui::Key::V));
                let primary_down = ui.input(|i| i.pointer.primary_down());
                let secondary_down = ui.input(|i| i.pointer.secondary_down());
                let middle_down = ui.input(|i| i.pointer.middle_down());

                if self.active_drag_axis != GizmoAxis::None {
                                        let ids: Vec<u64> = if hierarchy.selected_entities.is_empty() {
                        (*selected_entity_id).into_iter().collect()
                    } else {
                        hierarchy.selected_entities.clone()
                    };
                    if !ids.is_empty() {
                        if let Ok(mut state) = scene_state.lock() {
                            // El gizmo se dibuja en el origen de MUNDO de la
                            // entidad y con los ejes de mundo: el arrastre se
                            // calcula en mundo (proyectando el delta de
                            // pantalla sobre la dirección en pantalla de cada
                            // eje, ver `gizmo_3d::avance_arrastre_eje`) y se
                            // convierte a la posición local al aplicar. El
                            // mapeo fijo anterior (X=delta.x, Y=-delta.y,
                            // Z=delta.x+delta.y) solo coincidía con la vista
                            // por defecto y al orbitar movía el objeto AL
                            // CONTRARIO de la flecha (reporte 2026-11-17).
                            let matrices_mundo = state.compute_world_matrices();
                            let datos: Vec<(u64, [f32; 3], Option<[f32; 16]>)> = ids
                                .iter()
                                .map(|&id| {
                                    let pos = matrices_mundo
                                        .get(&id)
                                        .map(|m| glass_core::mat4_translation(*m))
                                        .unwrap_or_else(|| {
                                            state
                                                .entities
                                                .iter()
                                                .find(|e| e.id == id)
                                                .map(|e| e.transform.position)
                                                .unwrap_or([0.0, 0.0, 0.0])
                                        });
                                    let inv = state
                                        .entities
                                        .iter()
                                        .find(|e| e.id == id)
                                        .and_then(|e| e.parent)
                                        .and_then(|p| matrices_mundo.get(&p))
                                        .and_then(|m| glass_core::mat4_inverse_affine(*m));
                                    (id, pos, inv)
                                })
                                .collect();
                            let posiciones_mundo: Vec<[f32; 3]> =
                                datos.iter().map(|d| d.1).collect();
                            let pivote = calcular_pivote_multi(
                                &posiciones_mundo,
                                ids.len() - 1,
                                self.pivot_mode,
                            );
                            // Snap a vértice (tecla V mantenida, modos
                            // Translate/Transform): el vértice de las
                            // entidades arrastradas más cercano al ratón
                            // salta al vértice más cercano de otra malla,
                            // dentro de UMBRAL_SNAP_VERTICE. Sin vértice
                            // en rango, None y el arrastre sigue normal.
                            let dm_vertice: Option<[f32; 3]> = if tecla_v
                                && matches!(
                                    self.gizmo_mode,
                                    GizmoMode::Translate | GizmoMode::Transform
                                ) {
                                let ids_set: std::collections::HashSet<u64> =
                                    ids.iter().copied().collect();
                                let verts_arrastre =
                                    gizmo_3d::vertices_mundo_entidades(
                                        &state.entities,
                                        &matrices_mundo,
                                        &self.mesh_geometry,
                                        &ids_set,
                                    );
                                let otros: std::collections::HashSet<u64> = state
                                    .entities
                                    .iter()
                                    .map(|e| e.id)
                                    .filter(|id| !ids_set.contains(id))
                                    .collect();
                                let verts_otros =
                                    gizmo_3d::vertices_mundo_entidades(
                                        &state.entities,
                                        &matrices_mundo,
                                        &self.mesh_geometry,
                                        &otros,
                                    );
                                mouse_pos.and_then(|raton| {
                                    let agarre =
                                        gizmo_3d::vertice_mas_cercano_pantalla(
                                            &verts_arrastre,
                                            |p| {
                                                gizmo_3d::world_to_screen(
                                                    p, &view_proj, rect,
                                                )
                                                .map(|q| [q.x, q.y])
                                            },
                                            [raton.x, raton.y],
                                        )?;
                                    let destino =
                                        gizmo_3d::vertice_mas_cercano_mundo(
                                            &verts_otros,
                                            agarre,
                                            gizmo_3d::UMBRAL_SNAP_VERTICE,
                                        )?;
                                    Some([
                                        destino[0] - agarre[0],
                                        destino[1] - agarre[1],
                                        destino[2] - agarre[2],
                                    ])
                                })
                            } else {
                                None
                            };
                            let avance = |dir: [f32; 3]| -> f32 {
                                gizmo_3d::avance_arrastre_eje(
                                    pivote,
                                    dir,
                                    &view_proj,
                                    rect,
                                    delta,
                                )
                            };
                            // Con V mantenida manda el snap a vértice: el
                            // imán de rejilla no aplica durante ese arrastre.
                            let paso_snap = if tecla_v {
                                0.0
                            } else if snap_activo(self.gizmos.snap_enabled, ctrl) {
                                self.gizmos.grid_size
                            } else {
                                0.0
                            };
                            let aplicar_multi = |ent: &mut glass_core::EntityData, dm: [f32; 3], pos: [f32; 3], inv: Option<[f32; 16]>| {
                                // Snap a vértice: si hay delta de vértice,
                                // sustituye al delta del eje (es el mismo
                                // para todas las entidades arrastradas).
                                let dm = dm_vertice.unwrap_or(dm);
                                // El imán de rejilla ya se aplicó una vez
                                // por frame en el brazo, desde el pivote
                                // (ver `snap_con_resto`).
                                let nuevo = [pos[0] + dm[0], pos[1] + dm[1], pos[2] + dm[2]];
                                ent.transform.position = match inv {
                                    Some(i) => glass_core::mat4_transform_point(i, nuevo),
                                    None => nuevo,
                                };
                            };
                            match self.gizmo_mode {
                                                                        GizmoMode::Translate => {
                                        match self.active_drag_axis {
                                            GizmoAxis::X => {
                                                let a = avance([1.0, 0.0, 0.0]);
                                                let dm = snap_con_resto(pivote, [a, 0.0, 0.0], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::Y => {
                                                let a = avance([0.0, 1.0, 0.0]);
                                                let dm = snap_con_resto(pivote, [0.0, a, 0.0], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::Z => {
                                                let a = avance([0.0, 0.0, 1.0]);
                                                let dm = snap_con_resto(pivote, [0.0, 0.0, a], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::Center => {
                                                // Libre en el plano de la vista (con
                                                // Shift, en profundidad). La distancia
                                                // se mide desde el pivote del conjunto.
                                                let d = [
                                                    pivote[0] - eye[0],
                                                    pivote[1] - eye[1],
                                                    pivote[2] - eye[2],
                                                ];
                                                let n = (d[0] * d[0]
                                                    + d[1] * d[1]
                                                    + d[2] * d[2])
                                                    .sqrt();
                                                let dist_obj =
                                                    if n > 1e-6 { n } else { self.editor_cam_dist };
                                                let wpp = 2.0
                                                    * dist_obj
                                                    * 22.5_f32.to_radians().tan()
                                                    / rect.height();
                                                let dm = if is_shift {
                                                    let mut fwd = [
                                                        self.editor_cam_center[0] - eye[0],
                                                        self.editor_cam_center[1] - eye[1],
                                                        self.editor_cam_center[2] - eye[2],
                                                    ];
                                                    let l = (fwd[0] * fwd[0]
                                                        + fwd[1] * fwd[1]
                                                        + fwd[2] * fwd[2])
                                                        .sqrt()
                                                        .max(1e-6);
                                                    fwd = [fwd[0] / l, fwd[1] / l, fwd[2] / l];
                                                    let k = -delta.y * wpp;
                                                    [fwd[0] * k, fwd[1] * k, fwd[2] * k]
                                                } else {
                                                    let kx = delta.x * wpp;
                                                    let ky = -delta.y * wpp;
                                                    [
                                                        cam_right[0] * kx + cam_up[0] * ky,
                                                        cam_right[1] * kx + cam_up[1] * ky,
                                                        cam_right[2] * kx + cam_up[2] * ky,
                                                    ]
                                                };
                                                let dm = snap_con_resto(pivote, dm, paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::None => {}
                                        }
                                    }
                                                                        GizmoMode::Rotate => {
                                        // El anillo persigue al cursor y el signo sale de la proyección
                                        // (el mapeo fijo anterior invertía el giro según el lado de la cámara; reporte 2026-11-18).
                                        let eje = match self.active_drag_axis {
                                            GizmoAxis::X => Some(0usize),
                                            GizmoAxis::Y => Some(1usize),
                                            GizmoAxis::Z => Some(2usize),
                                            _ => None,
                                        };
                                        match (eje, mouse_pos) {
                                            (Some(eje), Some(raton)) => {
                                                let grados = gizmo_3d::angulo_arrastre_anillo(
                                                    pivote,
                                                    eje,
                                                    &gizmo_3d::CamaraAnillo {
                                                        ojo: eye,
                                                        derecha: cam_right,
                                                        arriba: cam_up,
                                                        adelante: [-cy * cx, -sy, -cy * cz],
                                                        tan_mitad_fov: (22.5f32).to_radians().tan(),
                                                    },
                                                    rect,
                                                    raton,
                                                    delta,
                                                );
                                                let mut giro = [0.0f32; 3];
                                                giro[eje] = grados;
                                                for (id, pos, inv) in &datos {
                                                    let rot = glass_core::mat4_from_trs_euler(
                                                        [0.0, 0.0, 0.0],
                                                        giro,
                                                        [1.0, 1.0, 1.0],
                                                    );
                                                    let offset = [
                                                        pos[0] - pivote[0],
                                                        pos[1] - pivote[1],
                                                        pos[2] - pivote[2],
                                                    ];
                                                    let rotado = glass_core::mat4_transform_point(rot, offset);
                                                    let nuevo_mundo = [
                                                        pivote[0] + rotado[0],
                                                        pivote[1] + rotado[1],
                                                        pivote[2] + rotado[2],
                                                    ];
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                        e.transform.add_rotation_euler(giro);
                                                    }
                                                }
                                            }
                                            _ => {
                                                for (id, _, _) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        e.transform.add_rotation_euler([0.0, delta.x * 0.5, 0.0]);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                                                        GizmoMode::Scale => {
                                        match self.active_drag_axis {
                                            GizmoAxis::X => {
                                                let a = avance([1.0, 0.0, 0.0]);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let vieja = e.transform.scale[0];
                                                        let nueva = (vieja + a * 0.5).max(0.1);
                                                        e.transform.scale[0] = nueva;
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let mut nuevo_offset = offset;
                                                        nuevo_offset[0] = offset[0] * (nueva / vieja.max(1e-6));
                                                        let nuevo_mundo = [pivote[0] + nuevo_offset[0], pivote[1] + nuevo_offset[1], pivote[2] + nuevo_offset[2]];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                    }
                                                }
                                            }
                                            GizmoAxis::Y => {
                                                let a = avance([0.0, 1.0, 0.0]);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let vieja = e.transform.scale[1];
                                                        let nueva = (vieja + a * 0.5).max(0.1);
                                                        e.transform.scale[1] = nueva;
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let mut nuevo_offset = offset;
                                                        nuevo_offset[1] = offset[1] * (nueva / vieja.max(1e-6));
                                                        let nuevo_mundo = [pivote[0] + nuevo_offset[0], pivote[1] + nuevo_offset[1], pivote[2] + nuevo_offset[2]];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                    }
                                                }
                                            }
                                            GizmoAxis::Z => {
                                                let a = avance([0.0, 0.0, 1.0]);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let vieja = e.transform.scale[2];
                                                        let nueva = (vieja + a * 0.5).max(0.1);
                                                        e.transform.scale[2] = nueva;
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let mut nuevo_offset = offset;
                                                        nuevo_offset[2] = offset[2] * (nueva / vieja.max(1e-6));
                                                        let nuevo_mundo = [pivote[0] + nuevo_offset[0], pivote[1] + nuevo_offset[1], pivote[2] + nuevo_offset[2]];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                    }
                                                }
                                            }
                                            GizmoAxis::Center => {
                                                let factor = 1.0 + (delta.x - delta.y) * 0.02;
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let nuevo_mundo = [pivote[0] + offset[0] * factor, pivote[1] + offset[1] * factor, pivote[2] + offset[2] * factor];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                        e.transform.scale[0] = (e.transform.scale[0] * factor).max(0.1);
                                                        e.transform.scale[1] = (e.transform.scale[1] * factor).max(0.1);
                                                        e.transform.scale[2] = (e.transform.scale[2] * factor).max(0.1);
                                                    }
                                                }
                                            }
                                            GizmoAxis::None => {}
                                        }
                                    }
                                                                        GizmoMode::Rect => {
                                        match self.active_drag_axis {
                                            GizmoAxis::X => {
                                                let incremento = delta.x * 0.02;
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let vieja = e.transform.scale[0];
                                                        let nueva = (vieja + incremento).max(0.1);
                                                        e.transform.scale[0] = nueva;
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let mut nuevo_offset = offset;
                                                        nuevo_offset[0] = offset[0] * (nueva / vieja.max(1e-6));
                                                        let nuevo_mundo = [pivote[0] + nuevo_offset[0], pivote[1] + nuevo_offset[1], pivote[2] + nuevo_offset[2]];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                    }
                                                }
                                            }
                                            GizmoAxis::Y => {
                                                let incremento = -delta.y * 0.02;
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        let vieja = e.transform.scale[1];
                                                        let nueva = (vieja + incremento).max(0.1);
                                                        e.transform.scale[1] = nueva;
                                                        let offset = [pos[0] - pivote[0], pos[1] - pivote[1], pos[2] - pivote[2]];
                                                        let mut nuevo_offset = offset;
                                                        nuevo_offset[1] = offset[1] * (nueva / vieja.max(1e-6));
                                                        let nuevo_mundo = [pivote[0] + nuevo_offset[0], pivote[1] + nuevo_offset[1], pivote[2] + nuevo_offset[2]];
                                                        e.transform.position = match inv {
                                                            Some(i) => glass_core::mat4_transform_point(*i, nuevo_mundo),
                                                            None => nuevo_mundo,
                                                        };
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                                                        GizmoMode::Transform => {
                                        match self.active_drag_axis {
                                            GizmoAxis::X => {
                                                let a = avance([1.0, 0.0, 0.0]);
                                                let dm = snap_con_resto(pivote, [a, 0.0, 0.0], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::Y => {
                                                let a = avance([0.0, 1.0, 0.0]);
                                                let dm = snap_con_resto(pivote, [0.0, a, 0.0], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            GizmoAxis::Z => {
                                                let a = avance([0.0, 0.0, 1.0]);
                                                let dm = snap_con_resto(pivote, [0.0, 0.0, a], paso_snap, &mut self.resto_snap);
                                                for (id, pos, inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        aplicar_multi(e, dm, *pos, *inv);
                                                    }
                                                }
                                            }
                                            _ => {
                                                for (id, _pos, _inv) in &datos {
                                                    if let Some(e) = state.entities.iter_mut().find(|e| e.id == *id) {
                                                        e.transform.add_rotation_euler([0.0, delta.x * 0.5, 0.0]);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    GizmoMode::View => {}
                                }
                        }
                    }
                    ui.ctx().request_repaint();
                } else {
                    let is_alt = ui.input(|i| i.modifiers.alt);
                    if is_alt && primary_down {
                        // Alt + izquierdo: orbitar alrededor del centro. Con
                        // ∂eye/∂yaw = +right, yaw -= dx hace que el objeto siga
                        // al cursor; pitch += dy sube el ojo con el ratón abajo.
                        self.editor_cam_yaw -= delta.x * ROT_SPEED;
                        self.editor_cam_pitch = (self.editor_cam_pitch + delta.y * ROT_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                        ui.ctx().request_repaint();
                    } else if is_alt && secondary_down {
                        // Alt + derecho: dolly por el eje dominante (niceMouseDelta
                        // de Unity). Derecha o abajo acercan. Shift ×3.
                        let v = if delta.x.abs() >= delta.y.abs() { delta.x } else { delta.y };
                        let boost = if is_shift { 3.0 } else { 1.0 };
                        self.editor_cam_dist = (self.editor_cam_dist * (1.0 - v * 0.005 * boost)).clamp(0.5, 200.0);
                        ui.ctx().request_repaint();
                    } else if middle_down || (primary_down && !is_alt && self.gizmo_mode == GizmoMode::View && !malla_activa) {
                        // Central en cualquier modo, o izquierdo sin Alt con la herramienta Mano: pan.
                        // Mundo por punto = 2·d·tan(fov/2)/alto, así el plano del
                        // pivote sigue exactamente al cursor. Shift ×4.
                        let wpp = if self.ortho { 2.0 * self.ortho_size / rect.height() } else { 2.0 * self.editor_cam_dist * 22.5_f32.to_radians().tan() / rect.height() };
                        let pan = wpp * if is_shift { 4.0 } else { 1.0 };
                        self.editor_cam_center[0] += (-cam_right[0] * delta.x + cam_up[0] * delta.y) * pan;
                        self.editor_cam_center[1] += (-cam_right[1] * delta.x + cam_up[1] * delta.y) * pan;
                        self.editor_cam_center[2] += (-cam_right[2] * delta.x + cam_up[2] * delta.y) * pan;
                        ui.ctx().request_repaint();
                    } else if secondary_down && !is_alt {
                        // Derecho sin Alt: mirar desde el ojo sin moverlo (free look)
                        let old_yaw = self.editor_cam_yaw;
                        let old_pitch = self.editor_cam_pitch;
                        let dist = self.editor_cam_dist;
                        let eye = [
                            self.editor_cam_center[0] + dist * old_pitch.cos() * old_yaw.sin(),
                            self.editor_cam_center[1] + dist * old_pitch.sin(),
                            self.editor_cam_center[2] + dist * old_pitch.cos() * old_yaw.cos(),
                        ];
                        // Con fwd = −o, yaw -= dx mira a la derecha y pitch += dy mira abajo.
                        self.editor_cam_yaw -= delta.x * ROT_SPEED;
                        self.editor_cam_pitch = (self.editor_cam_pitch + delta.y * ROT_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                        let new_yaw = self.editor_cam_yaw;
                        let new_pitch = self.editor_cam_pitch;
                        self.editor_cam_center = [
                            eye[0] - dist * new_pitch.cos() * new_yaw.sin(),
                            eye[1] - dist * new_pitch.sin(),
                            eye[2] - dist * new_pitch.cos() * new_yaw.cos(),
                        ];
                        ui.ctx().request_repaint();
                    }
                }
            }

            // Vuelo estilo Unity: con el botón derecho mantenido, WASD/QE
            // mueven la cámara (Shift = rápido). Vive fuera del bloque de
            // arrastre: basta mantener el botón, sin mover el ratón.
            // Velocidad propia (fly_speed), no ligada a la distancia al pivote.
            if self.fly_active {
                let is_fast = ui.input(|i| i.modifiers.shift);
                let dt = ui.input(|i| i.stable_dt);
                let speed = self.fly_speed * if is_fast { 3.0 } else { 1.0 };
                let fwd = [-cy * cx, -sy, -cy * cz];
                let (w, s, a, d, e, q) = ui.input(|i| {
                    (
                        i.key_down(egui::Key::W) as i32 as f32,
                        i.key_down(egui::Key::S) as i32 as f32,
                        i.key_down(egui::Key::A) as i32 as f32,
                        i.key_down(egui::Key::D) as i32 as f32,
                        i.key_down(egui::Key::E) as i32 as f32,
                        i.key_down(egui::Key::Q) as i32 as f32,
                    )
                });
                let move_fwd = w - s;
                let move_right = d - a;
                let move_up = e - q;
                // fwd/right/up son ortonormales: normalizar la entrada iguala
                // la velocidad en diagonales. Q/E van por el up de la cámara.
                let len = (move_fwd * move_fwd + move_right * move_right + move_up * move_up).sqrt();
                if len > 0.0 {
                    let step = speed * dt / len;
                    self.editor_cam_center[0] += (fwd[0] * move_fwd + cam_right[0] * move_right + cam_up[0] * move_up) * step;
                    self.editor_cam_center[1] += (fwd[1] * move_fwd + cam_right[1] * move_right + cam_up[1] * move_up) * step;
                    self.editor_cam_center[2] += (fwd[2] * move_fwd + cam_right[2] * move_right + cam_up[2] * move_up) * step;
                    ui.ctx().request_repaint();
                }
            }

            // ── Menú contextual del Scene View (estilo Unity) ──────────────
            // En Unity, el clic derecho sobre la rejilla abre el menú de
            // creación y el objeto nace **bajo el cursor**, no en el origen.
            // Aquí se respeta ese comportamiento cuando el rayo corta el
            // plano Y=0; si no lo corta (cámara mirando al cielo) se cae al
            // origen para no perder la acción.
            let mut spawn_point: Option<[f32; 3]> = None;
            let mut spawn_request: Option<super::hierarchy::EntityPreset> = None;
            let mut frame_selected_request = false;
            // Tecla F: enfocar la entidad seleccionada (estilo Unity).
            if response.hovered()
                && selected_entity_id.is_some()
                && ui.input(|i| i.key_pressed(egui::Key::F))
            {
                frame_selected_request = true;
            }

            response.context_menu(|ui| {
                if let Some(pos) = mouse_pos {
                    spawn_point = gizmo_3d::screen_to_world_on_plane(pos, &view_proj, rect, 0.0);
                }
                if let Some(p) = spawn_point {
                    ui.label(
                        egui::RichText::new(format!("⌖ Crear en ({:.2}, {:.2}, {:.2})", p[0], p[1], p[2]))
                            .small()
                            .weak(),
                    );
                } else {
                    ui.label(egui::RichText::new("⌖ Crear en el origen").small().weak());
                }
                ui.separator();

                ui.menu_button("⬡ Objeto 3D", |ui| {
                    if ui.button("■ Cubo").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::Cube);
                        ui.close();
                    }
                    if ui.button("● Esfera").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::Sphere);
                        ui.close();
                    }
                    if ui.button("⬯ Cápsula").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::Capsule);
                        ui.close();
                    }
                    if ui.button("▭ Plano").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::Plane);
                        ui.close();
                    }
                });
                ui.menu_button("☼ Luz", |ui| {
                    if ui.button("☀ Direccional").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::DirectionalLight);
                        ui.close();
                    }
                    if ui.button("💡 Puntual").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::PointLight);
                        ui.close();
                    }
                });
                ui.menu_button("🖼 UI", |ui| {
                    if ui.button("▭ Canvas").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::Canvas);
                        ui.close();
                    }
                    if ui.button("🅰 Texto").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::UIText);
                        ui.close();
                    }
                    if ui.button("🔘 Botón").clicked() {
                        spawn_request = Some(super::hierarchy::EntityPreset::UIButton);
                        ui.close();
                    }
                });
                if ui.button("📦 Vacío").clicked() {
                    spawn_request = Some(super::hierarchy::EntityPreset::Empty);
                    ui.close();
                }

                ui.separator();
                if ui.button("🎯 Enfocar seleccionado [F]").clicked() {
                    frame_selected_request = true;
                    ui.close();
                }
                if ui.button("📷 Crear Main Camera").clicked() {
                    spawn_request = Some(super::hierarchy::EntityPreset::Camera);
                    ui.close();
                }
            });

            // Ejecutar la creación fuera del cierre del menú para no retener
            // el préstamo mutable de `scene_state` mientras egui dibuja.
            if let Some(preset) = spawn_request {
                if let Ok(mut state) = scene_state.lock() {
                    let new_id = super::hierarchy::HierarchyPanel::instantiate_preset(&mut state, preset);
                    if let Some(ent) = state.entities.iter_mut().find(|e| e.id == new_id) {
                        if let Some(p) = spawn_point {
                            // El plano se apoya en el suelo; el resto se eleva
                            // media unidad para no nacer enterrado.
                            let y = if matches!(preset, super::hierarchy::EntityPreset::Plane) {
                                p[1]
                            } else {
                                p[1] + 0.5
                            };
                            ent.transform.position = [p[0], y, p[2]];
                        }
                    }
                    *selected_entity_id = Some(new_id);
                    log::info!("Creado por menú contextual del Scene View: #{}", new_id);
                }
                ui.ctx().request_repaint();
            }

            // Soltado de assets desde el panel Proyecto; solo en Edit (en Play la escena es transitoria).
            if self.play_state == PlayState::Edit {
                if let Some(payload) =
                    response.dnd_hover_payload::<super::project::ArrastreAsset>()
                {
                    let nombre = payload
                        .ruta
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("asset");
                    // Solo los instanciables se sueltan en la escena; un
                    // .physmat.json arrastrado va al campo Material del
                    // Inspector y aquí no se promete instanciación (E4).
                    if !super::project::es_instanciable(nombre, false) {
                        // Sin realce ni soltada para este destino.
                    } else {
                    painter.rect_stroke(
                        rect,
                        0.0,
                        egui::Stroke::new(2.0, Color32::from_rgb(80, 200, 120)),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.min + egui::vec2(12.0, 16.0),
                        egui::Align2::LEFT_TOP,
                        format!("Soltar para instanciar: {nombre}"),
                        egui::FontId::proportional(13.0),
                        Color32::from_rgb(160, 255, 190),
                    );
                    }
                }

                if let Some(payload) =
                    response.dnd_release_payload::<super::project::ArrastreAsset>()
                {
                    let ruta = payload.ruta.clone();
                    let nombre_soltado = ruta
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    if !super::project::es_instanciable(&nombre_soltado, false) {
                        // No instanciable (p. ej. un .physmat.json para el
                        // campo Material): este destino lo ignora (E4).
                    } else {
                    let pos = ui
                        .input(|i| i.pointer.interact_pos())
                        .unwrap_or(rect.center());
                    let destino = self
                        .punto_soltado(pos, &view_proj, rect, scene_state)
                        .unwrap_or_else(|| {
                            gizmo_3d::screen_to_world_on_plane(pos, &view_proj, rect, 0.0)
                                .unwrap_or(self.editor_cam_center)
                        });
                    match scene_state.lock() {
                        Ok(mut state) => {
                            match super::project::instanciar_asset(&mut state, &ruta, destino) {
                                Ok(id) => {
                                    *selected_entity_id = Some(id);
                                    // Si el .glb de la fuente no existe o está
                                    // desactualizado, la entidad nace con el
                                    // cubo de respaldo: se pide la conversión
                                    // y al llegar el modelo real la sustituye.
                                    if glass_renderer::watcher::necesita_conversion(&ruta) {
                                        self.pending_conversion = Some(ruta.clone());
                                    } else {
                                        // Sin conversión pendiente (el
                                        // asset ES el .glb o su gemelo ya
                                        // está al día): se pide la carga
                                        // directa de ese .glb, porque la
                                        // recarga bajo demanda de la app
                                        // solo cubre modelos expulsados y
                                        // la entidad se quedaría con el
                                        // cubo de respaldo.
                                        let glb = if ruta
                                            .extension()
                                            .is_some_and(|e| e == "glb")
                                        {
                                            ruta.clone()
                                        } else {
                                            ruta.with_extension("glb")
                                        };
                                        if glb.exists() {
                                            self.pending_carga = Some(glb);
                                        }
                                    }
                                    log::info!(
                                        "Asset '{}' instanciado como entidad {} en [{:.2}, {:.2}, {:.2}]",
                                        ruta.display(),
                                        id,
                                        destino[0],
                                        destino[1],
                                        destino[2]
                                    );
                                }
                                Err(e) => {
                                    log::warn!(
                                        "No se pudo instanciar '{}': {e}",
                                        ruta.display()
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            log::warn!(
                                "No se pudo bloquear la escena para soltar '{}': {e}",
                                ruta.display()
                            );
                        }
                    }
                    ui.ctx().request_repaint();
                    }
                }
            }

            if frame_selected_request {
                if let Ok(state) = scene_state.lock() {
                    if let Some(id) = *selected_entity_id {
                        let world = state.compute_world_matrices();
                        if let Some(w) = world.get(&id) {
                            // Pivote al centro de los bounds en mundo y distancia
                            // según su tamaño. Los extents salen de la misma
                            // cuenta que draw_selection_outline: medias
                            // extensiones = |escala de mundo| · 0.5 y las 8
                            // esquinas locales transformadas por la matriz.
                            let scale = glass_core::mat4_scale(*w);
                            let hx = (scale[0].abs() * 0.5).max(0.05);
                            let hy = (scale[1].abs() * 0.5).max(0.05);
                            let hz = (scale[2].abs() * 0.5).max(0.05);
                            let mut bmin = [f32::INFINITY; 3];
                            let mut bmax = [f32::NEG_INFINITY; 3];
                            for cx in [-hx, hx] {
                                for cy in [-hy, hy] {
                                    for cz in [-hz, hz] {
                                        let pw = glass_core::mat4_transform_point(*w, [cx, cy, cz]);
                                        for i in 0..3 {
                                            bmin[i] = bmin[i].min(pw[i]);
                                            bmax[i] = bmax[i].max(pw[i]);
                                        }
                                    }
                                }
                            }
                            let (center, dist) = frame_aabb(bmin, bmax);
                            self.editor_cam_center = center;
                            self.editor_cam_dist = dist;
                            log::info!("Cámara de escena enfocada en #{}", id);
                        }
                    }
                }
                ui.ctx().request_repaint();
            }


            // Camera Preview tipo Unity (corrección 2026-12-20): ventanita
            // overlay en la vista Escena con lo que ve la cámara,
            // arrastrable por su cabecera; el contenido llena la ventanita.
            // Si la selección es una cámara, la preview la sigue (como
            // Unity al seleccionar una cámara); si no, la cámara activa.
            // Reutiliza la textura de juego que la app ya renderiza
            // cada frame desde selected_camera_id/activa: sin duplicar
            // pipeline. El panel Game aparte no sustituye a esto.
            let titulo_preview = {
                let sel_cam = (*selected_entity_id).and_then(|id| {
                    scene_state.lock().ok().and_then(|s| {
                        s.entities.iter().find(|e| e.id == id && e.camera.is_some()).map(|e| (e.id, e.name.clone()))
                    })
                });
                if let Some((id, _)) = &sel_cam {
                    self.selected_camera_id = Some(*id);
                }
                let nombre = sel_cam.map(|(_, n)| n).or_else(|| {
                    scene_state.lock().ok().and_then(|s| {
                        let id = self.selected_camera_id;
                        s.entities.iter()
                            .find(|e| Some(e.id) == id && e.camera.is_some())
                            .or_else(|| s.active_camera())
                            .map(|e| e.name.clone())
                    })
                });
                match nombre {
                    Some(n) => format!("Camera Preview: {n}"),
                    None => "Camera Preview".to_string(),
                }
            };
            if self.mini_game_visible {
                let ancho = self.ancho_mini_game.clamp(160.0, 640.0);
                // Alto según el aspecto real de la textura de cámara:
                // forzar 16:9 dejaba bandas negras dentro de la
                // ventanita cuando Game tenía otro aspecto.
                let aspecto = if self.game_width > 1.0 && self.game_height > 1.0 {
                    (self.game_height / self.game_width).clamp(0.25, 2.0)
                } else {
                    9.0 / 16.0
                };
                let alto = ancho * aspecto;
                let tam = egui::vec2(ancho + 10.0, alto + 28.0);
                let pos = limitar_posicion(
                    self.pos_mini_game.unwrap_or_else(|| {
                        rect.right_bottom() - tam - egui::vec2(14.0, 14.0)
                    }),
                    tam,
                    rect,
                );
                let mut delta = egui::Vec2::ZERO;
                let mut cerrar = false;
                egui::Area::new(egui::Id::new("mini_game"))
                    .current_pos(pos)
                    .movable(false)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        marco_mini_ventana().show(ui, |ui| {
                            // Ancho exacto de la ventanita: sin esto la
                            // fila del asa (right_to_left) expandía el
                            // marco a todo el ancho disponible y quedaba
                            // una franja vacía a la derecha de la imagen.
                            ui.set_width(ancho);
                            ui.set_height(alto + 24.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                let (hdr, hdr_resp) = ui.allocate_exact_size(
                                    egui::vec2(ancho - 30.0, 18.0),
                                    egui::Sense::drag(),
                                );
                                ui.painter().text(
                                    hdr.left_center(),
                                    egui::Align2::LEFT_CENTER,
                                    &titulo_preview,
                                    egui::FontId::proportional(12.0),
                                    egui::Color32::from_rgb(217, 217, 217),
                                );
                                if hdr_resp.dragged() {
                                    delta = hdr_resp.drag_delta();
                                }
                                let _ = hdr_resp
                                    .on_hover_cursor(egui::CursorIcon::Grab)
                                    .on_hover_text("Arrastrar para mover la ventana");
                                if ui
                                    .add_sized([22.0, 18.0], egui::Button::new("×"))
                                    .on_hover_text("Cerrar Camera Preview (se reabre desde Window o el botón de cámara de la barra)")
                                    .clicked()
                                {
                                    cerrar = true;
                                }
                            });
                            match game_texture_id {
                                Some(gid) => {
                                    let (img_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(ancho, alto),
                                        egui::Sense::hover(),
                                    );
                                    Image::from_texture(SizedTexture::new(
                                        gid,
                                        egui::vec2(ancho, alto),
                                    ))
                                    .paint_at(ui, img_rect);
                                }
                                None => {
                                    ui.allocate_exact_size(
                                        egui::vec2(ancho, alto),
                                        egui::Sense::hover(),
                                    );
                                    ui.label("(sin cámara todavía)");
                                }
                            }
                        });
                    });
                if cerrar {
                    self.mini_game_visible = false;
                }
                if delta != egui::Vec2::ZERO {
                    self.pos_mini_game = Some(limitar_posicion(pos + delta, tam, rect));
                } else if self.pos_mini_game.is_some() {
                    self.pos_mini_game = Some(pos);
                }
            }

            // C1: overlay UI del Canvas en la vista Escena.
            self.overlay_ui_escena(ui, rect, scene_state, selected_entity_id);
        });
    }

    fn overlay_ui_escena(
        &mut self,
        ui: &mut Ui,
        rect: egui::Rect,
        scene_state: &Arc<Mutex<SceneState>>,
        selected_entity_id: &mut Option<u64>,
    ) {
        // Solo en edición: en Play la UI la lleva el runtime (paridad con la GameView).
        if self.play_state != PlayState::Edit {
            return;
        }
        // Unity no aplana un Canvas Screen-Space-Overlay sobre la
        // vista Scene: el HUD vive en Game y el canvas se edita en
        // su modo/ventana. Aplanarlo aquí pintaba el HUD gigante
        // sobre la escena y derivaba+colocaba el documento entero
        // cada frame (coste medido en escenas con HUD grande).
        if !self.modo_canvas {
            return;
        }

        // Derivar + colocar con el mismo patrón que render_game_tab: solo el primer documento Overlay (H4: los World y Camera los pinta el pase 3D en su sitio, no se aplanan). Si no hay Canvas, rects queda vacío.
        let (doc_opt, colocado_opt, rects) = match scene_state.lock() {
            Ok(scene) => {
                let docs = glass_ui::derivacion::derivar_documentos(&scene);
                match primer_documento_overlay(docs) {
                    Some(doc) => {
                        let colocado = glass_ui::api::colocar_documento(
                            &doc,
                            glass_ui::api::Viewport {
                                ancho: rect.width(),
                                alto: rect.height(),
                            },
                        );
                        let rects = glass_ui::api::rects_colocados(&doc, &colocado);
                        (Some(doc), Some(colocado), rects)
                    }
                    None => (None, None, std::collections::HashMap::new()),
                }
            }
            Err(_) => (None, None, std::collections::HashMap::new()),
        };

        // Pintar el overlay (elementos + marco de selección + asa) y el marco del Canvas raíz (contorno gris claro 1.5 px, estilo Unity) sobre la textura 3D. El marco usa el rect colocado del nodo raíz: `doc.nodos.get(doc.canvas_raiz)` -> `rects.get(&nodo.entidad)` -> Rect desde (rect.min.x + r[0], rect.min.y + r[1]) con tamaño (r[2], r[3]).
        if let Ok(scene) = scene_state.lock() {
            if let Some(doc) = doc_opt.as_ref() {
                if let Some(nodo_raiz) = doc.nodos.get(doc.canvas_raiz) {
                    if let Some(r) = rects.get(&nodo_raiz.entidad) {
                        let marco = egui::Rect::from_min_size(
                            egui::pos2(rect.min.x + r[0], rect.min.y + r[1]),
                            egui::vec2(r[2], r[3]),
                        );
                        ui.painter().rect_filled(marco, 0.0, fondo_canvas_escena());
                        ui.painter().rect_stroke(
                            marco,
                            0.0,
                            egui::Stroke::new(1.5, egui::Color32::from_rgb(200, 200, 200)),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
            Self::render_in_game_canvas_ui(
                ui,
                ContextoOverlayCanvas {
                    game_rect: rect,
                    entities: &scene.entities,
                    rects: &rects,
                    playing: false,
                    seleccionada: *selected_entity_id,
                    assets_root: &self.assets_root,
                    sprites: &mut self.sprites_overlay,
                    escala_texto: 1.0,
                    // Escena: el overlay es el único pintor de la UI
                    // (la textura de Escena no lleva el lote UI).
                    pintar_elementos: true,
                },
            );
        }

        // Arrastre de autorado en la Escena, sin deseleccionar al fallar (el picking 3D decide).
        self.manejar_arrastre_ui(
            ui,
            rect,
            scene_state,
            selected_entity_id,
            ContextoArrastreUi {
                doc: doc_opt.as_ref(),
                colocado: colocado_opt.as_ref(),
                rects: &rects,
            },
            false,
        );
    }

    pub fn render_canvas_view_tab(
        &mut self,
        ui: &mut Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        selected_entity_id: &mut Option<u64>,
        canvas_panel: &mut CanvasPanel,
    ) {
        if self.play_state != PlayState::Edit {
            ui.label("La ventana Canvas solo edita en modo Edición; detén el Play para usarla.");
            return;
        }

        let (overlays, nombres, refs): OverlaysCanvas = match scene_state.lock() {
            Ok(scene) => {
                let docs = glass_ui::derivacion::derivar_documentos(&scene);
                let mut overlays = Vec::new();
                let mut nombres = std::collections::HashMap::new();
                let mut refs = std::collections::HashMap::new();
                for doc in docs {
                    let Some(nodo_raiz) = doc.nodos.get(doc.canvas_raiz) else {
                        continue;
                    };
                    let Some(canvas) = nodo_raiz.canvas.as_ref() else {
                        continue;
                    };
                    if canvas.render_mode != glass_core::scene::MODO_OVERLAY {
                        continue;
                    }
                    let id = nodo_raiz.entidad;
                    let nombre = scene
                        .entities
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.name.clone())
                        .unwrap_or_else(|| format!("Canvas {}", id));
                    nombres.insert(id, nombre);
                    refs.insert(id, canvas.reference_resolution);
                    overlays.push(doc);
                }
                (overlays, nombres, refs)
            }
            Err(_) => (
                Vec::new(),
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            ),
        };

        if overlays.is_empty() {
            ui.label("Esta escena no tiene ningún Canvas Overlay.");
            if ui.button("➕ Crear Canvas").clicked() {
                if let Ok(mut scene) = scene_state.lock() {
                    let id = scene.create_ui_preset(glass_core::scene::UiPreset::Canvas, None);
                    *selected_entity_id = Some(id);
                    canvas_panel.canvas_elegido = Some(id);
                }
            }
            return;
        }

        let activo = match canvas_panel.canvas_elegido {
            Some(id)
                if overlays
                    .iter()
                    .any(|doc| doc.nodos.get(doc.canvas_raiz).map(|n| n.entidad) == Some(id)) =>
            {
                id
            }
            _ => overlays
                .iter()
                .find_map(|doc| doc.nodos.get(doc.canvas_raiz).map(|n| n.entidad))
                .unwrap_or(0),
        };
        canvas_panel.canvas_elegido = Some(activo);

        let activo_idx = overlays
            .iter()
            .position(|doc| doc.nodos.get(doc.canvas_raiz).map(|n| n.entidad) == Some(activo))
            .unwrap_or(0);
        let Some(doc) = overlays.get(activo_idx) else {
            return;
        };

        let [ref_w, ref_h] = refs.get(&activo).copied().unwrap_or([1920.0, 1080.0]);

        if overlays.len() > 1 {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("canvas_view_selector")
                    .selected_text(
                        nombres
                            .get(&activo)
                            .map(|n| format!("{} (ID: {})", n, activo))
                            .unwrap_or_else(|| format!("Canvas (ID: {})", activo)),
                    )
                    .show_ui(ui, |ui| {
                        for doc in &overlays {
                            if let Some(nodo) = doc.nodos.get(doc.canvas_raiz) {
                                let id = nodo.entidad;
                                let nombre = nombres
                                    .get(&id)
                                    .map(|n| format!("{} (ID: {})", n, id))
                                    .unwrap_or_else(|| format!("Canvas (ID: {})", id));
                                if ui
                                    .selectable_label(canvas_panel.canvas_elegido == Some(id), nombre)
                                    .clicked()
                                {
                                    canvas_panel.canvas_elegido = Some(id);
                                }
                            }
                        }
                    });
            });
        }

        // H3: el área tras la barra se estima ANTES de dibujarla
        // restando la altura que la barra consumió el frame anterior
        // (0.0 el primero: entonces el ajuste es el pre-barra de H2).
        // Con ella, el deslizador, la etiqueta y el pan del zoom por
        // deslizador trabajan en el marco post-barra, que es el real.
        let total = ui.available_rect_before_wrap();
        let area_estimada = egui::Rect::from_min_max(
            egui::pos2(
                total.min.x + ANCHO_COLUMNA_CREACION,
                total.min.y + self.canvas_view.alto_barra_ultimo,
            ),
            egui::pos2(
                total.max.x - ANCHO_JERARQUIA_CANVAS,
                total.max.y,
            ),
        );
        let z_fit_para_zoom =
            zoom_ajuste(ref_w, ref_h, area_estimada.width(), area_estimada.height());
        // En modo ajuste, lo que se muestra es el ajuste efectivo del
        // último frame (post-barra); el pre-barra solo es el valor del
        // primer frame, cuando aún no hay medida.
        let z_para_zoom = self
            .canvas_view
            .zoom
            .unwrap_or(self.canvas_view.zoom_ajuste_ultimo.unwrap_or(z_fit_para_zoom));
        let pan_para_zoom = if self.canvas_view.zoom.is_none() {
            pan_centrado(ref_w, ref_h, z_para_zoom, area_estimada)
        } else {
            self.canvas_view.pan
        };

        ui.horizontal(|ui| {
            let mut z_efectivo = z_para_zoom;
            let respuesta = ui.add(
                // Campo scroll: el mínimo era 0.25 y egui fija ahí el
                // valor mostrado; con un ajuste real menor (hoja
                // estrecha, ~14 %) la etiqueta mentía «25 %».
                egui::Slider::new(&mut z_efectivo, 0.05..=4.0)
                    .logarithmic(true)
                    .text("Zoom"),
            );
            if respuesta.changed() {
                let centro_relativo = egui::pos2(
                    area_estimada.center().x - area_estimada.min.x,
                    area_estimada.center().y - area_estimada.min.y,
                );
                self.canvas_view.pan =
                    zoom_alrededor(centro_relativo, pan_para_zoom, z_para_zoom, z_efectivo);
                self.canvas_view.zoom = Some(z_efectivo.clamp(0.1, 8.0));
            }
            if ui.button("Ajustar").clicked() {
                self.canvas_view.zoom = None;
            }
            ui.label(format!("{:.0} %", z_efectivo * 100.0));
        });

        // P1.6: columna vertical de creación dentro de la ventana, a
        // la izquierda del área del Canvas (ya no en la barra). La
        // columna ocupa su ancho en el flujo y el área del Canvas se
        // toma tras ella; alto_barra_ultimo sigue midiendo solo la
        // barra de vista (selector + zoom), porque la columna es
        // vertical y no consume altura de barra.
        let total_restante = ui.available_rect_before_wrap();
        let rect_columna = egui::Rect::from_min_size(
            total_restante.min,
            egui::vec2(ANCHO_COLUMNA_CREACION, total_restante.height()),
        );
        // `new_child` no mueve el cursor del padre: el área del Canvas
        // se toma a mano tras la columna (mismo patrón que docking.rs).
        let mut ui_columna = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect_columna)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        canvas_panel.render_columna_creacion(
            &mut ui_columna,
            scene_state,
            selected_entity_id,
            activo,
        );
        // Punto de campo modo Canvas (2026-12-08): la ventana muestra
        // SOLO la jerarquía del Canvas activo (los elementos UI), no la
        // jerarquía entera de la escena. Misma fuente y misma fila que
        // la sección «Elementos de la UI» del panel Canvas/UI; el clic
        // selecciona. La columna ocupa su ancho a la derecha y el área
        // 2D se estrecha en ese ancho (también en area_estimada).
        let rect_jerarquia = egui::Rect::from_min_max(
            egui::pos2(
                total_restante.max.x - ANCHO_JERARQUIA_CANVAS,
                total_restante.min.y,
            ),
            total_restante.max,
        );
        let mut ui_jerarquia = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect_jerarquia)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        ui_jerarquia.label(egui::RichText::new("Jerarquía del Canvas").strong());
        let elementos: Vec<(u64, usize, String)> = match scene_state.lock() {
            Ok(scene) => super::canvas_ui::elementos_ui(&scene, activo)
                .into_iter()
                .map(|(id, profundidad)| {
                    let nombre = scene
                        .get_entity(id)
                        .map(|e| e.name.clone())
                        .unwrap_or_default();
                    (id, profundidad, nombre)
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        if elementos.is_empty() {
            ui_jerarquia.label("(sin elementos: añade el primero desde la columna 🧰)");
        } else {
            egui::ScrollArea::vertical().show(&mut ui_jerarquia, |ui| {
                for (id, profundidad, nombre) in &elementos {
                    let texto = format!("{}{}", "  ".repeat(*profundidad), nombre);
                    if ui
                        .selectable_label(*selected_entity_id == Some(*id), texto)
                        .clicked()
                    {
                        *selected_entity_id = Some(*id);
                    }
                }
            });
        }
        let area = egui::Rect::from_min_max(
            egui::pos2(
                total_restante.min.x + ANCHO_COLUMNA_CREACION,
                total_restante.min.y,
            ),
            egui::pos2(
                total_restante.max.x - ANCHO_JERARQUIA_CANVAS,
                total_restante.max.y,
            ),
        );
        // Campo scroll: el área entera lleva el fondo del canvas, no
        // solo el marco ajustado: en una hoja estrecha el marco queda
        // pequeño y centrado y el resto de la hoja era un hueco muerto
        // con el fill del panel (la vista Escena llena su rect igual).
        ui.painter().rect_filled(area, 0.0, FONDO_CANVAS);
        // H3: medir lo que la barra consumió de verdad este frame y el
        // ajuste efectivo, para que el frame siguiente los muestre exactos.
        self.canvas_view.alto_barra_ultimo = total.height() - area.height();
        let z_fit = zoom_ajuste(ref_w, ref_h, area.width(), area.height());
        let mut z = self.canvas_view.zoom.unwrap_or(z_fit);
        if self.canvas_view.zoom.is_none() {
            self.canvas_view.zoom_ajuste_ultimo = Some(z);
        }
        let mut pan = if self.canvas_view.zoom.is_none() {
            pan_centrado(ref_w, ref_h, z, area)
        } else {
            self.canvas_view.pan
        };
        if self.canvas_view.zoom.is_none() {
            self.canvas_view.pan = pan;
        }

        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            if let Some(puntero) = ui.input(|i| i.pointer.hover_pos()) {
                if area.contains(puntero) {
                    let z_nuevo = (z * (delta * 0.002).exp()).clamp(0.1, 8.0);
                    let punto_relativo =
                        egui::pos2(puntero.x - area.min.x, puntero.y - area.min.y);
                    self.canvas_view.pan = zoom_alrededor(punto_relativo, pan, z, z_nuevo);
                    self.canvas_view.zoom = Some(z_nuevo);
                    z = z_nuevo;
                    pan = self.canvas_view.pan;
                }
            }
        }

        let contenido = egui::Rect::from_min_size(
            area.min + pan,
            egui::vec2(ref_w * z, ref_h * z),
        );

        let colocado = glass_ui::api::colocar_documento(
            doc,
            glass_ui::api::Viewport {
                ancho: ref_w * z,
                alto: ref_h * z,
            },
        );
        let rects = glass_ui::api::rects_colocados(doc, &colocado);

        if let Some(nodo_raiz) = doc.nodos.get(doc.canvas_raiz) {
            if let Some(r) = rects.get(&nodo_raiz.entidad) {
                let marco = egui::Rect::from_min_size(
                    egui::pos2(contenido.min.x + r[0], contenido.min.y + r[1]),
                    egui::vec2(r[2], r[3]),
                );
                ui.painter().rect_filled(marco, 0.0, FONDO_CANVAS);
                ui.painter().rect_stroke(
                    marco,
                    0.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(200, 200, 200)),
                    egui::StrokeKind::Outside,
                );
            }
        }

        if let Ok(scene) = scene_state.lock() {
            Self::render_in_game_canvas_ui(
                ui,
                ContextoOverlayCanvas {
                    game_rect: contenido,
                    entities: &scene.entities,
                    rects: &rects,
                    playing: false,
                    seleccionada: *selected_entity_id,
                    assets_root: &self.assets_root,
                    sprites: &mut self.sprites_overlay,
                    escala_texto: z,
                    // Ventana «Canvas»: el overlay es el único pintor
                    // (no hay pase UI runtime sobre esta ventana).
                    pintar_elementos: true,
                },
            );
        }

        self.manejar_arrastre_ui(
            ui,
            contenido,
            scene_state,
            selected_entity_id,
            ContextoArrastreUi {
                doc: Some(doc),
                colocado: Some(&colocado),
                rects: &rects,
            },
            true,
        );

        if ui.input(|i| i.pointer.primary_pressed())
            && self.ui_drag.is_none()
            && !self.ui_pulsado
        {
            if let Some(ahora) = ui.input(|i| i.pointer.interact_pos()) {
                if contenido.contains(ahora) {
                    self.canvas_view.pan_activo = true;
                    self.canvas_view.pan_ultima = Some(ahora);
                }
            }
        }

        if self.canvas_view.pan_activo {
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some(ahora) = ui.input(|i| i.pointer.interact_pos()) {
                    if let Some(ultima) = self.canvas_view.pan_ultima {
                        self.canvas_view.pan += ahora - ultima;
                    }
                    self.canvas_view.pan_ultima = Some(ahora);
                }
            } else {
                self.canvas_view.pan_activo = false;
                self.canvas_view.pan_ultima = None;
            }
        }
    }

    /// Renderiza la pestaña de Game View (Aspect Ratios de Unity, Letterboxing/Pillarboxing centrado)
    pub fn render_game_tab(
        &mut self,
        ui: &mut Ui,
        texture_id: Option<TextureId>,
        selected_entity_id: &mut Option<u64>,
        scene_state: &Arc<Mutex<SceneState>>,
    ) {
        self.active_tab = ViewportTab::GameView;

        ui.horizontal(|ui| {
            ui.label("Aspect:");
            ui.menu_button(self.game_resolution.name(), |ui| {
                let presets = [
                    GameResolution::FreeAspect,
                    GameResolution::Aspect16_9,
                    GameResolution::Aspect16_10,
                    GameResolution::Aspect4_3,
                    GameResolution::Res720p,
                    GameResolution::Res1080p,
                    GameResolution::Res1440p,
                    GameResolution::Res4K,
                ];
                for p in presets {
                    if ui.selectable_label(self.game_resolution == p, p.name()).clicked() {
                        self.game_resolution = p;
                        ui.close();
                    }
                }
            });

            // Selector de Cámara Activa en Game View (soporte de múltiples cámaras)
            if let Ok(state) = scene_state.lock() {
                let cameras: Vec<(u64, String)> = state.entities.iter()
                    .filter(|e| e.active && e.camera.is_some())
                    .map(|e| (e.id, e.name.clone()))
                    .collect();
                if cameras.len() > 1 {
                    ui.separator();
                    let current_label = self.selected_camera_id
                        .and_then(|id| cameras.iter().find(|(cid, _)| *cid == id).map(|(_, n)| format!("🎥 {}", n)))
                        .unwrap_or_else(|| "🎥 (Principal)".into());
                    ui.menu_button(current_label, |ui| {
                        for (cid, cname) in &cameras {
                            if ui.selectable_label(self.selected_camera_id == Some(*cid), format!("🎥 {}", cname)).clicked() {
                                self.selected_camera_id = Some(*cid);
                                ui.close();
                            }
                        }
                    });
                }
            }


            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("▶ {:.0}x{:.0}", self.game_width, self.game_height));
            });
        });

        ui.separator();

        // Tamaño real de la hoja (acoplada o flotante) en ESTE frame:
        // available_rect_before_wrap, no available_size (que en una
        // ventana flotante redimensionada devolvía el tamaño viejo y
        // el contenido quedaba pequeño arriba-izquierda con negro).
        let container_size = ui.available_rect_before_wrap().size();
        self.game_width = container_size.x.max(64.0);
        self.game_height = container_size.y.max(64.0);

        // Cálculo de letterbox / pillarbox centrado
        let (draw_size, offset) = if let Some(target_ratio) = self.game_resolution.aspect_ratio() {
            let draw_w = (container_size.y * target_ratio).min(container_size.x);
            let draw_h = draw_w / target_ratio;
            let offset_x = (container_size.x - draw_w) * 0.5;
            let offset_y = (container_size.y - draw_h) * 0.5;
            (vec2(draw_w, draw_h), vec2(offset_x, offset_y))
        } else {
            (container_size, vec2(0.0, 0.0))
        };

        let has_camera = scene_state
            .lock()
            .ok()
            .and_then(|s| s.active_camera().cloned())
            .is_some();

        // Sin Frame con márgenes: allocate_exact_size(container) dentro
        // de un Frame desborda la hoja y la ventana flotante deja de
        // seguir el resize. El rect asignado ES el contenedor.
        Frame::NONE.show(ui, |ui| {
            let (rect, _response) = ui.allocate_exact_size(container_size, egui::Sense::hover());

            // Fondo para las barras negras de letterbox
            ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(12, 12, 15));

            // Rectángulo centrado para el juego
            let game_rect = egui::Rect::from_min_size(rect.min + offset, draw_size);
            self.game_view_rect = Some([
                game_rect.min.x,
                game_rect.min.y,
                game_rect.width(),
                game_rect.height(),
            ]);

            if has_camera {
                if let Some(id) = texture_id {
                    let sized_tex = SizedTexture::new(id, draw_size);
                    Image::from_texture(sized_tex).paint_at(ui, game_rect);
                }

                // Campo 1: los rects colocados del primer Overlay, para
                // el marco de selección que pinta el overlay (ver
                // render_in_game_canvas_ui). En Play no se deriva nada:
                // el overlay no dibuja. La vista Juego es solo de
                // visualización: no hay arrastre de autorado aquí — eso
                // vive en la vista Escena y en la ventana «Canvas».
                let rects = if self.play_state == PlayState::Edit {
                    match scene_state.lock() {
                        Ok(scene) => {
                            let docs = glass_ui::derivacion::derivar_documentos(&scene);
                            match primer_documento_overlay(docs) {
                                Some(doc) => {
                                    let colocado = glass_ui::api::colocar_documento(
                                        &doc,
                                        glass_ui::api::Viewport {
                                            ancho: game_rect.width(),
                                            alto: game_rect.height(),
                                        },
                                    );
                                    glass_ui::api::rects_colocados(&doc, &colocado)
                                }
                                None => std::collections::HashMap::new(),
                            }
                        }
                        Err(_) => std::collections::HashMap::new(),
                    }
                } else {
                    std::collections::HashMap::new()
                };

                // Contenido UI + marco de selección + asa (V4c1): en Edit
                // el overlay pinta SOLO el marco de selección (ver
                // render_in_game_canvas_ui): los elementos los pinta el
                // pase UI runtime en la textura de la GameView
                // (render_ui_pase en render_frame, D-V4-4), y pintarlos
                // también aquí duplicaba cada texto (Campo «Texto UI
                // doble»: copia grande del overlay + copia pequeña del
                // runtime, con desplazamiento). En Play no se deriva
                // nada: el overlay no dibuja y la UI la lleva el runtime.
                if let Ok(scene) = scene_state.lock() {
                    Self::render_in_game_canvas_ui(
                        ui,
                        ContextoOverlayCanvas {
                            game_rect,
                            entities: &scene.entities,
                            rects: &rects,
                            playing: self.play_state == PlayState::Playing,
                            seleccionada: *selected_entity_id,
                            assets_root: &self.assets_root,
                            sprites: &mut self.sprites_overlay,
                            escala_texto: 1.0,
                            // Juego: los elementos los pinta el runtime;
                            // el overlay solo deja el marco de selección.
                            pintar_elementos: false,
                        },
                    );
                }

            } else {
                // Fondo oscuro cuando no hay cámara activa (Estilo Unity)
                ui.painter().rect_filled(game_rect, 0.0, Color32::from_rgb(20, 20, 26));

                // Cartel de advertencia centrado estilo Unity: "No cameras rendering"
                ui.painter().text(
                    game_rect.center() - vec2(0.0, 40.0),
                    egui::Align2::CENTER_CENTER,
                    "⚠️",
                    egui::FontId::proportional(34.0),
                    Color32::from_rgb(255, 195, 40),
                );
                ui.painter().text(
                    game_rect.center() - vec2(0.0, 8.0),
                    egui::Align2::CENTER_CENTER,
                    "No cameras rendering",
                    egui::FontId::proportional(18.0),
                    Color32::WHITE,
                );
                ui.painter().text(
                    game_rect.center() + vec2(0.0, 16.0),
                    egui::Align2::CENTER_CENTER,
                    "There are no cameras rendering to this display",
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(160, 160, 175),
                );

                // Campo 1: la vista Juego es solo de visualización — sin
                // botón de creación aquí (en Unity tampoco lo hay: solo
                // el aviso). Crear una cámara se hace desde Jerarquía
                // (+ Create) o el menú GameObject.
            }

            // Sin herramientas en la vista Juego (orden 2026-12-16,
            // foto de D3m3tr10): la mini ventana de herramientas y la
            // columna UI viven solo en la vista Escena/editor, como
            // en Unity la Game view va limpia.

            // Borde fino del viewport del juego
            ui.painter().rect_stroke(game_rect, 0.0, egui::Stroke::new(1.0, Color32::from_rgb(45, 45, 55)), egui::StrokeKind::Outside);
        });
    }

    /// Render unificado para compatibilidad
    pub fn render(
        &mut self,
        ui: &mut Ui,
        texture_id: Option<TextureId>,
        selected_entity_id: &mut Option<u64>,
        scene_state: &Arc<Mutex<SceneState>>,
        hierarchy: &mut HierarchyPanel,
    ) {
        match self.active_tab {
            ViewportTab::SceneView => self.render_scene_tab(ui, texture_id, None, selected_entity_id, scene_state, None, hierarchy, None),
            ViewportTab::GameView => self.render_game_tab(ui, texture_id, selected_entity_id, scene_state),
        }
    }

    /// Arrastre de autorado UI en las superficies de autorado (vista
    /// Escena y ventana «Canvas»; la vista Juego es solo de
    /// visualización desde el campo 1 y no lo llama): mover con el cuerpo
    /// o redimensionar con el asa de la seleccionada. Escribe el
    /// RectTransform en vivo; el vigía de undo consolida un solo paso al
    /// soltar. Esc cancela y restaura el valor inicial.
    fn manejar_arrastre_ui(
        &mut self,
        ui: &mut Ui,
        game_rect: egui::Rect,
        scene_state: &Arc<Mutex<SceneState>>,
        selected_entity_id: &mut Option<u64>,
        ctx: ContextoArrastreUi<'_>,
        deseleccionar_al_fallar: bool,
    ) {
        let pos_local = ui
            .input(|i| i.pointer.hover_pos())
            .map(|p| [p.x - game_rect.min.x, p.y - game_rect.min.y]);

        // Esc cancela un arrastre en curso: restaura el RectTransform
        // inicial y no deja rastro (el hash vuelve al de antes del
        // arrastre, así el vigía de undo no consolida ningún paso). Se
        // comprueba siempre que haya arrastre, no solo al moverse.
        if self.ui_drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if let Some(arr) = self.ui_drag.take() {
                if let Ok(mut scene) = scene_state.lock() {
                    if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == arr.entidad) {
                        ent.rect_transform = Some(arr.rt_inicial);
                    }
                }
            }
            return;
        }

        // Pulsar: la decisión de captura se toma en el momento de pulsar
        // (como el gizmo 3D), no cuando egui declara el arrastre. La pulsación
        // se lee del estado global del puntero: este manejador NO crea un
        // `ui.interact` propio, porque egui concede el clic/arrastre al
        // widget registrado más arriba y ese interact robaría la pulsación a
        // la respuesta del viewport 3D (el picking por raycasting moriría en
        // escenas sin Canvas: C1-6).
        let dentro = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| game_rect.contains(p));
        if dentro && ui.input(|i| i.pointer.primary_pressed()) {
            self.ui_pulsado = false;
            if let (Some([px, py]), Some(doc)) = (pos_local, ctx.doc) {
                let s = doc
                    .nodos
                    .get(doc.canvas_raiz)
                    .and_then(|n| n.canvas.as_ref())
                    .map(|c| {
                        glass_core::scene::canvas_scale_factor(
                            c,
                            game_rect.width(),
                            game_rect.height(),
                        )
                    })
                    .unwrap_or(1.0);
                let mut iniciado = false;
                // ¿Pulsa en el asa de la seleccionada?
                if let Some(sel) = *selected_entity_id {
                    if let Some(r) = ctx.rects.get(&sel) {
                        let elem = egui::Rect::from_min_size(
                            egui::pos2(game_rect.min.x + r[0], game_rect.min.y + r[1]),
                            egui::vec2(r[2], r[3]),
                        );
                        let (_, asa) = Self::marco_seleccion_ui(elem);
                        if asa.contains(egui::pos2(game_rect.min.x + px, game_rect.min.y + py))
                        {
                            if let Some(rt) = rect_transform_de(scene_state, sel) {
                                let padre_ref =
                                    padre_ref_de(doc, ctx.colocado, sel, game_rect, s);
                                self.ui_drag = Some(ArrastreUi {
                                    entidad: sel,
                                    modo: ModoArrastreUi::Esquina,
                                    punto_inicial: [px, py],
                                    rt_inicial: rt,
                                    rect_inicial: *r,
                                    padre_ref,
                                    escala: s,
                                });
                                iniciado = true;
                                self.ui_pulsado = true;
                            }
                        }
                    }
                }
                // Si no, hit-test sobre lo colocado: asciende al control
                // (V4c adenda: el cuerpo arrastra el botón/panel/imagen,
                // no el hijo de texto) y selecciona y arrastra ese.
                if !iniciado {
                    if let Some(colocado) = ctx.colocado {
                        match glass_ui::api::hit_test(doc, colocado, px, py) {
                            Some(id) => {
                                let id = glass_ui::api::ascender_a_control(doc, id);
                                *selected_entity_id = Some(id);
                                if let (Some(rc), Some(rt)) =
                                    (ctx.rects.get(&id), rect_transform_de(scene_state, id))
                                {
                                    let padre_ref =
                                        padre_ref_de(doc, Some(colocado), id, game_rect, s);
                                    self.ui_drag = Some(ArrastreUi {
                                        entidad: id,
                                        modo: ModoArrastreUi::Mover,
                                        punto_inicial: [px, py],
                                        rt_inicial: rt,
                                        rect_inicial: *rc,
                                        padre_ref,
                                        escala: s,
                                    });
                                    self.ui_pulsado = true;
                                }
                            }
                            None => {
                                if deseleccionar_al_fallar {
                                    *selected_entity_id = None;
                                }
                                self.ui_drag = None;
                                self.ui_pulsado = false;
                            }
                        }
                    }
                }
            }
            return;
        }

        // Arrastrar: escribir el RectTransform en vivo, solo si cambia.
        // El arrastre se gobierna por el estado capturado al pulsar + el
        // botón primario sostenido: este manejador no crea un `ui.interact`
        // (ver la nota de arriba), así que no existe una `response` de la
        // que leer `dragged()`.
        if self.ui_drag.is_some() && ui.input(|i| i.pointer.primary_down()) {
            if let Some(arr) = self.ui_drag.clone() {
                if let Some([px, py]) = pos_local {
                    let delta_pantalla =
                        [px - arr.punto_inicial[0], py - arr.punto_inicial[1]];
                    let delta_ref = delta_referencia(delta_pantalla, arr.escala);
                    let nuevo =
                        aplicar_arrastre_ui(&arr.rt_inicial, arr.padre_ref, delta_ref, arr.modo);
                    if let Ok(mut scene) = scene_state.lock() {
                        if let Some(ent) =
                            scene.entities.iter_mut().find(|e| e.id == arr.entidad)
                        {
                            let difiere = match &ent.rect_transform {
                                Some(a) => {
                                    a.anchored_position != nuevo.anchored_position
                                        || a.size_delta != nuevo.size_delta
                                        || a.anchor_min != nuevo.anchor_min
                                        || a.anchor_max != nuevo.anchor_max
                                        || a.pivot != nuevo.pivot
                                }
                                None => true,
                            };
                            if difiere {
                                ent.rect_transform = Some(nuevo);
                            }
                        }
                    }
                }
            }
        }

        // Soltar: el vigía de undo consolida el paso; aquí solo se vacía.
        // (egui no expone drag_released en esta versión: el puntero
        // soltado es la señal.)
        if self.ui_drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
            self.ui_drag = None;
        }
    }

    /// Marco de selección puro: devuelve (marco, asa).
    /// El marco es el propio rect; el asa es un cuadrado de 8x8 px centrado
    /// en la esquina inferior derecha del rect (mitad dentro, mitad fuera).
    fn marco_seleccion_ui(rect: egui::Rect) -> (egui::Rect, egui::Rect) {
        const LADO_ASA: f32 = 8.0;
        let centro = rect.right_bottom();
        let asa = egui::Rect::from_center_size(centro, egui::vec2(LADO_ASA, LADO_ASA));
        (rect, asa)
    }

    /// Renderiza elementos de Canvas UI superpuestos en la vista de juego (Screen Space Overlay)
    ///
    /// D1 (arreglo de raíz): la textura de juego del editor NO lleva el
    /// lote UI (en `main.rs` el lote solo se construye con
    /// `render_standalone`, falso en el binario con editor), así que el
    /// overlay es lo único que pinta la UI en la GameView. El doble
    /// dibujo venía de la etiqueta de reserva: un botón sin `ui_text`
    /// propio (tras la migración su texto vive en un hijo) dibujaba
    /// «Button», y el hijo dibujaba «JUGAR». Ahora la etiqueta del botón
    /// sale SOLO de su propio `ui_text`; sin él, el botón se dibuja sin
    /// texto y el hijo dibuja el suyo una sola vez. Además, en edición,
    /// se dibuja el marco de selección + asa de la seleccionada.
    /// Overlay de autorado (Escena, Juego, ventana «Canvas»): pinta los
    /// elementos UI del primer documento Overlay como widgets egui sobre
    /// la textura 3D, más el marco de selección. Campo «Texto UI doble»:
    /// en la vista Juego los elementos NO se pintan aquí (`pintar_elementos
    /// = false`) porque el pase UI runtime ya los pinta en la textura de
    /// la GameView (render_ui_pase en render_frame); pintarlos dos veces
    /// duplicaba cada texto (copia grande del overlay + copia pequeña del
    /// runtime, con desplazamiento). En Escena y en la ventana «Canvas»
    /// el overlay es el único pintor (`pintar_elementos = true`): la
    /// textura de Escena no lleva el lote UI y la ventana no tiene pase
    /// runtime. El marco de selección se pinta siempre (salvo en Play,
    /// donde `rects` viene vacío y el overlay no dibuja nada).
    fn render_in_game_canvas_ui(ui: &mut Ui, contexto: ContextoOverlayCanvas<'_>) {
        let ContextoOverlayCanvas {
            game_rect,
            entities,
            rects,
            playing,
            seleccionada,
            assets_root,
            sprites,
            escala_texto,
            pintar_elementos,
        } = contexto;
        // Sin elementos (vista Juego en Edit) el bucle no corre, pero el
        // marco de selección de abajo sí (usa los mismos `rects`).
        let entidades: &[glass_core::scene::EntityData] =
            if pintar_elementos { entities } else { &[] };
        for ent in entidades {
            if !ent.active {
                continue;
            }
            if ent.rect_transform.is_some() {
                let Some(r) = rects.get(&ent.id) else { continue };
                let elem_rect = egui::Rect::from_min_size(
                    egui::pos2(game_rect.left() + r[0], game_rect.top() + r[1]),
                    egui::vec2(r[2], r[3]),
                );

                // Malla UI personalizada (Graphic.OnPopulateMesh):
                // se pinta en su posición de jerarquía, con color
                // por vértice, recortada al rect del juego.
                if let Some(malla) = glass_core::ui_mesh::custom_mesh(ent.id) {
                    let mut mesh = egui::Mesh::default();
                    for v in &malla.vertices {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: egui::pos2(elem_rect.left() + v.x, elem_rect.top() + v.y),
                            uv: egui::pos2(v.u, v.v),
                            color: egui::Color32::from_rgba_unmultiplied(
                                (v.r.clamp(0.0, 1.0) * 255.0) as u8,
                                (v.g.clamp(0.0, 1.0) * 255.0) as u8,
                                (v.b.clamp(0.0, 1.0) * 255.0) as u8,
                                (v.a.clamp(0.0, 1.0) * 255.0) as u8,
                            ),
                        });
                    }
                    mesh.indices = malla.indices.clone();
                    ui.painter()
                        .with_clip_rect(game_rect)
                        .add(egui::Shape::mesh(mesh));
                }

                if ent.ui_button.is_some() {
                    // U9-P1: el fondo efectivo respeta el style_extra
                    // (background-color manda sobre el tinte).
                    let col_relleno = fondo_efectivo_overlay(ent);
                    let col = color32_lineal(col_relleno);
                    // D1: sin `ui_text` propio no hay etiqueta (la lleva
                    // el hijo); nunca se inventa «Button».
                    let label = ent.ui_text.as_ref().map(|t| t.text.as_str()).unwrap_or("");
                    let color_texto = color_texto_sobre(col_relleno);
                    if playing {
                        // En Play el clic lo despacha la ruta runtime del Canvas;
                        // aquí solo se pinta para no consumir el evento en egui.
                        let painter = ui.painter();
                        painter.rect_filled(elem_rect, 0.0, col);
                        if !label.is_empty() {
                            painter.text(
                                elem_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(16.0 * escala_texto),
                                color_texto,
                            );
                        }
                    } else {
                        let b = egui::Button::new(
                            RichText::new(label)
                                .color(color_texto)
                                .size(16.0 * escala_texto),
                        )
                        .fill(col);
                        if ui.put(elem_rect, b).clicked() {
                            log::info!("[Canvas UI] Botón '{}' clickeado en GameView!", ent.name);
                        }
                    }                } else if let Some(img) = &ent.ui_image {
                    // U9-P1: el fondo efectivo respeta el style_extra
                    // (antes se pintaba img.color directo).
                    let col_img = color32_lineal(fondo_efectivo_overlay(ent));
                    ui.painter().rect_filled(elem_rect, 0.0, col_img);
                    // MAGENTA: el sprite horneado con su tinte, sobre el
                    // fondo (en Play el runtime lo pinta; el overlay solo
                    // pintaba el tinte y la imagen se veía blanca en
                    // Edit). Sin sprite o sin archivo, queda el fondo.
                    if let Some((tex, tamano)) = textura_sprite_overlay(
                        ui,
                        assets_root,
                        &img.sprite,
                        img.color,
                        sprites,
                    ) {
                        let rect_sprite = rect_imagen_overlay(
                            elem_rect,
                            img.preserve_aspect,
                            (tamano.0 as f32, tamano.1 as f32),
                        );
                        ui.painter().image(
                            tex.id(),
                            rect_sprite,
                            egui::Rect::from_min_max(
                                egui::pos2(0.0, 0.0),
                                egui::pos2(1.0, 1.0),
                            ),
                            egui::Color32::WHITE,
                        );
                    }
                } else if let Some(txt) = &ent.ui_text {
                    // E2: si este texto es la etiqueta de un botón (su
                    // padre lleva ui_button), contrasta con el relleno
                    // del botón; si no, respeta su color propio.
                    // U9-P1: el relleno del padre es el fondo efectivo
                    // (respeta su style_extra, como el pintor en Play).
                    let relleno_padre_boton = ent.parent.and_then(|id_padre| {
                        entities.iter().find(|e| e.id == id_padre).and_then(|padre| {
                            if padre.ui_button.is_some() {
                                Some(fondo_efectivo_overlay(padre))
                            } else {
                                None
                            }
                        })
                    });
                    let col = color_texto_etiqueta_hijo(txt.color, relleno_padre_boton);
                    ui.painter().text(
                        elem_rect.min,
                        egui::Align2::LEFT_TOP,
                        &txt.text,
                        egui::FontId::proportional(txt.font_size.max(10.0) * escala_texto),
                        col,
                    );
                }
            }
        }

        // Marco de selección + asa (V4c1), solo en edición.
        if playing {
            return;
        }
        let Some(id_sel) = seleccionada else { return };
        let Some(r) = rects.get(&id_sel) else { return };
        let elem_rect = egui::Rect::from_min_size(
            egui::pos2(game_rect.left() + r[0], game_rect.top() + r[1]),
            egui::vec2(r[2], r[3]),
        );
        let (marco, asa) = Self::marco_seleccion_ui(elem_rect);
        let painter = ui.painter();
        painter.rect_stroke(
            marco,
            0.0,
            egui::Stroke::new(1.5, Color32::from_rgb(80, 160, 255)),
            egui::StrokeKind::Outside,
        );
        painter.rect_filled(asa, 0.0, Color32::WHITE);
        painter.rect_stroke(
            asa,
            0.0,
            egui::Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Outside,
        );
    }
}

/// Pivote del gizmo para la selección: en modo Pivot, la posición de
/// mundo de la primaria; en modo Center, el centroide de todas.
fn posiciones_overlays_scene(ancho: f32, alto: f32) -> ([f32; 2], [f32; 2], [f32; 2]) {
    let y_ajustes = 184.0_f32.min(alto - 60.0);
    ([6.0, 6.0], [6.0, y_ajustes], [ancho - 166.0, 132.0])
}

fn color_relleno_overlay(imagen: Option<[f32; 4]>, boton: [f32; 4]) -> [f32; 4] {
    imagen.unwrap_or(boton)
}

/// Fondo efectivo de una entidad UI para el overlay de edición (U9-P1):
/// la cascada de glass_ui fusiona el `style_extra` DESPUÉS de la capa de
/// componente, así que un `background-color` en el estilo manda sobre el
/// tinte (`img.color`) y sobre el color del botón. El overlay pintaba el
/// tinte directo y mentía cuando había estilo (C7-5: con Fondo rojo el
/// Panel seguía verde pálido en Escena mientras Play pintaba rojo). La
/// fuente del estilo sigue la misma precedencia que el Inspector
/// (`estilos_efectivos`: Imagen > Texto > Botón). Solo la capa base: el
/// overlay no resuelve pseudo-estados.
fn fondo_efectivo_overlay(ent: &glass_core::scene::EntityData) -> [f32; 4] {
    let estilo = ent
        .ui_image
        .as_ref()
        .map(|i| i.style_extra.as_str())
        .or_else(|| ent.ui_text.as_ref().map(|t| t.style_extra.as_str()))
        .or_else(|| ent.ui_button.as_ref().map(|b| b.style_extra.as_str()))
        .unwrap_or("");
    if let Some(fondo) =
        glass_ui::parser::parsear_estilo_extra(estilo).base.background_color
    {
        return fondo;
    }
    color_relleno_overlay(
        ent.ui_image.as_ref().map(|i| i.color),
        ent.ui_button
            .as_ref()
            .map(|b| b.target_graphic_color)
            .unwrap_or([1.0, 1.0, 1.0, 1.0]),
    )
}

/// Lineal [f32;4] → `Color32` sRGB: los colores guardados de la UI son
/// lineales (el popup del Inspector los muestra en sRGB y el runtime los
/// convierte al pintar); el overlay los volcaba con `* 255` sin convertir
/// y se veían más oscuros que en Play (C3: morado (128,0,255) → (52,0,255)
/// en Escena y en la pestaña Juego, mientras Play pintaba (128,0,255)).
/// El alfa no lleva corrección gamma: pasa tal cual.
fn color32_lineal(c: [f32; 4]) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        (glass_ui::parser::lineal_a_srgb(c[0].clamp(0.0, 1.0)) * 255.0).round() as u8,
        (glass_ui::parser::lineal_a_srgb(c[1].clamp(0.0, 1.0)) * 255.0).round() as u8,
        (glass_ui::parser::lineal_a_srgb(c[2].clamp(0.0, 1.0)) * 255.0).round() as u8,
        (c[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Clave de caché de un sprite horneado: la ruta más el tinte lineal
/// (el horneado depende de ambos; un cambio de tinte re-hornea).
fn clave_sprite_overlay(sprite: &str, tinte: [f32; 4]) -> String {
    format!(
        "{}|{:.4},{:.4},{:.4},{:.4}",
        sprite, tinte[0], tinte[1], tinte[2], tinte[3]
    )
}

/// Hornea un sprite RGBA (bytes sRGB, como los decodifica `image`) con
/// su tinte lineal al espacio que pinta Play (MAGENTA): el runtime
/// muestrea el texel como UNORM, lo multiplica por el tinte lineal y el
/// framebuffer sRGB lo codifica al escribir. El overlay pinta bytes tal
/// cual (C3), así que el horneado aplica esa misma cuenta por texel:
/// RGB = sRGB_encode(texel × tinte), alfa = texel × tinte sin
/// codificar. Con tinte blanco, un texel (254,0,253) sale (255,0,254),
/// exactamente lo medido en Play en MG1. Los canales se limitan a
/// [0,1] antes de codificar.
fn hornear_sprite_overlay(rgba: &[u8], tinte: [f32; 4]) -> Vec<u8> {
    let tinte = [
        tinte[0].clamp(0.0, 1.0),
        tinte[1].clamp(0.0, 1.0),
        tinte[2].clamp(0.0, 1.0),
        tinte[3].clamp(0.0, 1.0),
    ];
    let n = rgba.len() / 4;
    let mut horneado = Vec::with_capacity(n * 4);
    for i in 0..n {
        let base = i * 4;
        for c in 0..3 {
            let lineal = (rgba[base + c] as f32 / 255.0) * tinte[c];
            horneado.push(
                (glass_ui::parser::lineal_a_srgb(lineal.clamp(0.0, 1.0)) * 255.0).round()
                    as u8,
            );
        }
        horneado.push(((rgba[base + 3] as f32) * tinte[3]).round() as u8);
    }
    horneado
}

/// Rect donde se pinta un sprite dentro del rect de su elemento
/// (MAGENTA): la misma fórmula de `preserve_aspect` del pintor
/// (`pintor.rs`): sin él, todo el rect; con él, el rect inscrito
/// centrado a la escala que cabe (la menor de ancho/alto).
fn rect_imagen_overlay(
    rect: egui::Rect,
    preserve_aspect: bool,
    tamano: (f32, f32),
) -> egui::Rect {
    if !preserve_aspect || tamano.0 <= 0.0 || tamano.1 <= 0.0 {
        return rect;
    }
    let escala = (rect.width() / tamano.0).min(rect.height() / tamano.1);
    let nw = tamano.0 * escala;
    let nh = tamano.1 * escala;
    egui::Rect::from_min_size(
        egui::pos2(
            rect.min.x + (rect.width() - nw) / 2.0,
            rect.min.y + (rect.height() - nh) / 2.0,
        ),
        egui::vec2(nw, nh),
    )
}

/// Textura egui de un sprite para el overlay (MAGENTA), con caché por
/// (sprite, tinte). Carga a resolución completa (sin miniatura: el
/// overlay pinta el sprite tal cual, como Play) y lo hornea con su
/// tinte; `None` si el sprite está vacío o el archivo no se puede leer
/// o decodificar (el fondo ya pintado queda como fallback y el
/// Inspector muestra «Missing: <ruta>», C2). Devuelve también el
/// tamaño en px, que necesita `preserve_aspect`.
fn textura_sprite_overlay(
    ui: &mut egui::Ui,
    assets_root: &std::path::Path,
    sprite: &str,
    tinte: [f32; 4],
    cache: &mut CacheSpritesOverlay,
) -> Option<(egui::TextureHandle, (u32, u32))> {
    if sprite.is_empty() {
        return None;
    }
    let clave = clave_sprite_overlay(sprite, tinte);
    if let Some(cached) = cache.get(&clave) {
        return cached.clone();
    }
    let textura = std::fs::read(assets_root.join(sprite))
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|img| {
            // egui panica si un lado supera su maximo (2048): un
            // sprite de fondo 5040x2160 (Military HUD) tumbaba el
            // editor al abrir la escena. Se reduce solo la textura
            // del overlay; el tamano devuelto sigue siendo el real
            // para preserve_aspect.
            let (w0, h0) = (img.width(), img.height());
            let img = if w0.max(h0) > 2048 {
                img.thumbnail(2048, 2048)
            } else {
                img
            };
            let rgba = img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let horneado = hornear_sprite_overlay(rgba.as_raw(), tinte);
            let color =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &horneado);
            let tex = ui.ctx().load_texture(
                format!("sprite_overlay_{}", clave),
                color,
                egui::TextureOptions::LINEAR,
            );
            (tex, (w0, h0))
        });
    cache.insert(clave, textura.clone());
    textura
}

/// Color de la etiqueta sobre un fondo: texto oscuro sobre fondos claros,
/// blanco sobre fondos oscuros (luminancia rec. 601, umbral 0.6).
fn color_texto_sobre(fondo: [f32; 4]) -> egui::Color32 {
    let lum = 0.299 * fondo[0] + 0.587 * fondo[1] + 0.114 * fondo[2];
    if lum > 0.6 {
        egui::Color32::from_rgb(20, 20, 20)
    } else {
        egui::Color32::WHITE
    }
}

/// Color de la etiqueta cuando el texto de un botón vive en un hijo
/// (migración D1: el botón ya no lleva `ui_text` propio). Si el texto
/// tiene padre botón, el color contrasta con el relleno del botón;
/// en cualquier otro caso se respeta el color propio del texto.
fn color_texto_etiqueta_hijo(
    color_propio: [f32; 4],
    relleno_padre_boton: Option<[f32; 4]>,
) -> egui::Color32 {
    match relleno_padre_boton {
        Some(fondo) => color_texto_sobre(fondo),
        None => color32_lineal(color_propio),
    }
}
/// Redondea un valor a múltiplos de `paso`. Con paso no positivo devuelve el
/// valor tal cual.
fn snap_valor(v: f32, paso: f32) -> f32 {
    if paso <= 0.0 {
        v
    } else {
        (v / paso).round() * paso
    }
}

/// Delta con snap por posición: redondea la posición resultante
/// (`pos + dm`) a múltiplos de `paso`, solo en las componentes que el delta
/// mueve (las de `dm == 0.0` se quedan a cero). Con paso no positivo
/// devuelve `dm` tal cual.
fn snap_dm(pos: [f32; 3], dm: [f32; 3], paso: f32) -> [f32; 3] {
    if paso <= 0.0 {
        return dm;
    }
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        out[i] = if dm[i] == 0.0 {
            0.0
        } else {
            snap_valor(pos[i] + dm[i], paso) - pos[i]
        };
    }
    out
}

/// El imán está activo cuando su interruptor está encendido, salvo que Ctrl
/// se mantenga durante el arrastre, que lo invierte (como Unity).
fn snap_activo(encendido: bool, ctrl: bool) -> bool {
    encendido ^ ctrl
}
/// Snap con resto acumulado: suma al delta de este frame lo que el imán
/// descartó en los anteriores, aplica `snap_dm` al total y guarda en
/// `resto` lo que sobra para el próximo frame. Así un arrastre lento
/// avanza línea a línea en vez de congelarse (el defecto era aplicar el
/// snap al delta por frame: desde la rejilla, un delta menor que medio
/// paso redondeaba siempre a la misma línea).
fn snap_con_resto(
    pos: [f32; 3],
    dm: [f32; 3],
    paso: f32,
    resto: &mut [f32; 3],
) -> [f32; 3] {
    let total = [dm[0] + resto[0], dm[1] + resto[1], dm[2] + resto[2]];
    let aplicado = snap_dm(pos, total, paso);
    *resto = [
        total[0] - aplicado[0],
        total[1] - aplicado[1],
        total[2] - aplicado[2],
    ];
    aplicado
}

/// El botón Step solo avanza un frame estando en pausa.
pub fn paso_habilitado(estado: PlayState) -> bool {
    estado == PlayState::Paused
}

/// Tinte de la barra superior según el modo de ejecución: ámbar rojizo
/// oscuro en Play, ámbar apagado en Pausa, sin tinte en Edición.
pub fn color_tinte_playmode(estado: PlayState) -> Option<egui::Color32> {
    match estado {
        PlayState::Playing => Some(egui::Color32::from_rgb(94, 38, 20)),
        PlayState::Paused => Some(egui::Color32::from_rgb(74, 58, 20)),
        PlayState::Edit => None,
    }
}

fn calcular_pivote_multi(posiciones: &[[f32; 3]], indice_primaria: usize, modo: PivotMode) -> [f32; 3] {    if posiciones.is_empty() {
        return [0.0, 0.0, 0.0];
    }
    match modo {
        PivotMode::Pivot => posiciones[indice_primaria.min(posiciones.len() - 1)],
        PivotMode::Center => {
            let n = posiciones.len() as f32;
            let mut suma = [0.0f32; 3];
            for p in posiciones {
                suma[0] += p[0];
                suma[1] += p[1];
                suma[2] += p[2];
            }
            [suma[0] / n, suma[1] / n, suma[2] / n]
        }
    }
}

/// Eje del mundo para el gizmo de orientación (solo la dirección positiva).
#[derive(Clone, Copy)]
pub enum EjeVista { X, Y, Z }

/// Yaw/pitch (radianes) que ponen la cámara mirando por el eje dado, sin mover el centro.
pub fn snap_eje_a_camara(eje: EjeVista) -> (f32, f32) {
    match eje {
        EjeVista::X => (std::f32::consts::FRAC_PI_2, 0.0),
        EjeVista::Y => (0.0, std::f32::consts::FRAC_PI_2),
        EjeVista::Z => (0.0, 0.0),
    }
}

/// Direcciones 2D en pantalla de los ejes X, Y, Z (en ese orden), normalizadas.
/// x_pantalla = eje·right; y_pantalla = -(eje·up) (en egui la y crece hacia abajo).
/// `right = [cos(yaw), 0, -sin(yaw)]`, `up = [-sin(pitch)·sin(yaw), cos(pitch), -sin(pitch)·cos(yaw)]`.
pub fn direcciones_ejes_2d(yaw: f32, pitch: f32) -> [(f32, f32); 3] {
    let cy = pitch.cos();
    let sy = pitch.sin();
    let cx = yaw.sin();
    let cz = yaw.cos();
    let right = [cz, 0.0, -cx];
    let up = [-sy * cx, cy, -sy * cz];
    let ejes: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut salida = [(0.0, 0.0); 3];
    for (i, eje) in ejes.iter().enumerate() {
        let x = eje[0] * right[0] + eje[1] * right[1] + eje[2] * right[2];
        let y = -(eje[0] * up[0] + eje[1] * up[1] + eje[2] * up[2]);
        let len = (x * x + y * y).sqrt();
        salida[i] = if len > 1e-6 { (x / len, y / len) } else { (0.0, 0.0) };
    }
    salida
}

#[cfg(test)]
mod tests {
    #[test]
    fn limitar_posicion_dentro_no_toca() {
        let cont = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        let pos = super::limitar_posicion(egui::pos2(200.0, 150.0), egui::vec2(52.0, 256.0), cont);
        assert_eq!(pos, egui::pos2(200.0, 150.0));
    }

    #[test]
    fn limitar_posicion_recorta_a_los_bordes() {
        let cont = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        // Fuera por arriba/izquierda: al borde inicial.
        assert_eq!(
            super::limitar_posicion(egui::pos2(-500.0, -500.0), egui::vec2(52.0, 256.0), cont),
            egui::pos2(100.0, 50.0)
        );
        // Fuera por abajo/derecha: la ventana queda entera dentro.
        assert_eq!(
            super::limitar_posicion(egui::pos2(5000.0, 5000.0), egui::vec2(52.0, 256.0), cont),
            egui::pos2(900.0 - 52.0, 650.0 - 256.0)
        );
    }

    #[test]
    fn limitar_posicion_ventana_mayor_que_contenedor() {
        let cont = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 80.0));
        assert_eq!(
            super::limitar_posicion(egui::pos2(500.0, 500.0), egui::vec2(330.0, 214.0), cont),
            egui::pos2(10.0, 20.0)
        );
    }

    use super::fmt_miles;

    #[test]
    fn color_relleno_overlay_prefiere_imagen_blanca_sobre_boton_azul() {
        let imagen = [1.0, 1.0, 1.0, 1.0];
        let boton = [61.0 / 255.0, 141.0 / 255.0, 217.0 / 255.0, 1.0];
        let resultado = super::color_relleno_overlay(Some(imagen), boton);

        assert_eq!(
            resultado.map(f32::to_bits),
            imagen.map(f32::to_bits)
        );
    }

    #[test]
    fn color_relleno_overlay_sin_imagen_usa_boton() {
        let boton = [61.0 / 255.0, 141.0 / 255.0, 217.0 / 255.0, 1.0];
        let resultado = super::color_relleno_overlay(None, boton);

        assert_eq!(
            resultado.map(f32::to_bits),
            boton.map(f32::to_bits)
        );
    }

    #[test]
    fn color32_lineal_morado_c3_igual_que_en_play() {
        // Físico C3: sRGB (128,0,255) guardado como lineal 0.2158605
        // debe volver a (128,0,255) en el overlay, como pinta Play.
        let col = super::color32_lineal([0.2158605, 0.0, 1.0, 1.0]);
        assert_eq!((col.r(), col.g(), col.b(), col.a()), (128, 0, 255, 255));
    }

    #[test]
    fn color32_lineal_boton_por_defecto_igual_que_el_popup() {
        // El popup del Inspector muestra R111 G118 B129 para el color
        // por defecto [0.16, 0.18, 0.22]; el overlay debe pintar eso.
        let col = super::color32_lineal([0.16, 0.18, 0.22, 1.0]);
        assert_eq!((col.r(), col.g(), col.b(), col.a()), (111, 118, 129, 255));
    }

    #[test]
    fn hornear_sprite_overlay_tinte_blanco_reproduce_play() {
        // MG1: test_icon.png (254,0,253,255) con tinte blanco en Play
        // mide (255,0,254): el horneado aplica la misma cuenta.
        let rgba = [254u8, 0, 253, 255];
        let horneado = super::hornear_sprite_overlay(&rgba, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(horneado, vec![255u8, 0, 254, 255]);
    }

    #[test]
    fn hornear_sprite_overlay_tinte_medio() {
        // Texel gris medio (128) con tinte 0.5 lineal:
        // sRGB_encode(128/255 × 0.5) × 255 ≈ 137 (calculado a mano).
        let rgba = [128u8, 128, 128, 255];
        let horneado = super::hornear_sprite_overlay(&rgba, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(horneado, vec![137u8, 137, 137, 255]);
    }

    #[test]
    fn hornear_sprite_overlay_alfa_sin_codificar() {
        // El alfa se multiplica en lineal, sin corrección gamma:
        // 200 × 0.5 = 100.
        let rgba = [10u8, 20, 30, 200];
        let horneado = super::hornear_sprite_overlay(&rgba, [1.0, 1.0, 1.0, 0.5]);
        assert_eq!(horneado[3], 100u8);
    }

    #[test]
    fn rect_imagen_overlay_preserve_aspect_centra() {
        // Misma fórmula que el pintor: rect 100×100, imagen 200×100
        // → escala 0.5, inscrita 100×50 centrada (y = 25).
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let r = super::rect_imagen_overlay(rect, true, (200.0, 100.0));
        assert_eq!(r.min, egui::pos2(0.0, 25.0));
        assert_eq!(r.max, egui::pos2(100.0, 75.0));
    }

    #[test]
    fn rect_imagen_overlay_sin_preserve_aspect_devuelve_rect() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 100.0));
        assert_eq!(
            super::rect_imagen_overlay(rect, false, (200.0, 100.0)),
            rect
        );
    }

    #[test]
    fn clave_sprite_overlay_cambia_con_el_tinte() {
        let a = super::clave_sprite_overlay("textures/test_icon.png", [1.0, 1.0, 1.0, 1.0]);
        let b = super::clave_sprite_overlay("textures/test_icon.png", [1.0, 0.5, 1.0, 1.0]);
        let c = super::clave_sprite_overlay("textures/test_icon.png", [1.0, 1.0, 1.0, 1.0]);
        assert_ne!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn color32_lineal_extremos_y_alfa() {
        let blanco = super::color32_lineal([1.0, 1.0, 1.0, 1.0]);
        assert_eq!(
            (blanco.r(), blanco.g(), blanco.b(), blanco.a()),
            (255, 255, 255, 255)
        );
        let negro = super::color32_lineal([0.0, 0.0, 0.0, 0.0]);
        assert_eq!((negro.r(), negro.g(), negro.b(), negro.a()), (0, 0, 0, 0));
        // El alfa no lleva corrección gamma: 0.5 → 128.
        let medio = super::color32_lineal([1.0, 1.0, 1.0, 0.5]);
        assert_eq!(medio.a(), 128);
    }

    #[test]
    fn color_relleno_overlay_imagen_arbitraria_manda_sobre_boton() {
        let imagen = [0.2, 0.4, 0.6, 0.8];
        let boton = [0.9, 0.1, 0.3, 1.0];
        let resultado = super::color_relleno_overlay(Some(imagen), boton);

        assert_eq!(
            resultado.map(f32::to_bits),
            imagen.map(f32::to_bits)
        );
    }

    #[test]
    fn color_relleno_overlay_imagen_alfa_cero_sigue_mandando() {
        let imagen = [0.2, 0.4, 0.6, 0.0];
        let boton = [1.0, 0.0, 0.0, 1.0];
        let resultado = super::color_relleno_overlay(Some(imagen), boton);

        assert_eq!(
            resultado.map(f32::to_bits),
            imagen.map(f32::to_bits)
        );
    }

    #[test]
    fn fondo_efectivo_overlay_estilo_manda_sobre_tinte() {
        // U9-P1 (C7-5): con background-color en el style_extra, el
        // overlay pinta el estilo, no el tinte.
        let mut ent = glass_core::scene::EntityData::new(1, "Panel".into(), vec![]);
        ent.ui_image = Some(glass_core::scene::UIImageData {
            color: [0.0, 1.0, 0.0, 1.0],
            style_extra: "background-color: #ff0000;".into(),
            ..Default::default()
        });
        let resultado = super::fondo_efectivo_overlay(&ent);
        // #ff0000 en lineal es [1,0,0,1].
        assert_eq!(
            resultado.map(f32::to_bits),
            [1.0, 0.0, 0.0, 1.0].map(f32::to_bits)
        );
    }

    #[test]
    fn fondo_efectivo_overlay_sin_estilo_usa_tinte() {
        // U9-P1: sin style_extra, el comportamiento no cambia.
        let mut ent = glass_core::scene::EntityData::new(1, "Panel".into(), vec![]);
        ent.ui_image = Some(glass_core::scene::UIImageData {
            color: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        });
        let resultado = super::fondo_efectivo_overlay(&ent);
        assert_eq!(
            resultado.map(f32::to_bits),
            [0.0, 1.0, 0.0, 1.0].map(f32::to_bits)
        );
    }

    #[test]
    fn fondo_efectivo_overlay_sin_imagen_usa_boton() {
        // U9-P1: sin imagen ni estilo, cae al color del botón.
        let mut ent = glass_core::scene::EntityData::new(1, "Button".into(), vec![]);
        ent.ui_button = Some(glass_core::scene::UIButtonData {
            target_graphic_color: [0.25, 0.55, 0.85, 1.0],
            ..Default::default()
        });
        let resultado = super::fondo_efectivo_overlay(&ent);
        assert_eq!(
            resultado.map(f32::to_bits),
            [0.25, 0.55, 0.85, 1.0].map(f32::to_bits)
        );
    }

    #[test]
    fn fondo_efectivo_overlay_fuente_estilo_imagen_antes_que_texto() {
        // U9-P1: la fuente del estilo es el primer componente
        // presente (Imagen > Texto > Botón), igual que el Inspector:
        // si la Imagen trae style_extra vacío, el estilo del Texto
        // NO se consulta.
        let mut ent = glass_core::scene::EntityData::new(1, "Button".into(), vec![]);
        ent.ui_image = Some(glass_core::scene::UIImageData {
            color: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        });
        ent.ui_text = Some(glass_core::scene::UITextData {
            style_extra: "background-color: #ff0000;".into(),
            ..Default::default()
        });
        let resultado = super::fondo_efectivo_overlay(&ent);
        assert_eq!(
            resultado.map(f32::to_bits),
            [0.0, 1.0, 0.0, 1.0].map(f32::to_bits)
        );
    }

    #[test]
    fn color_texto_sobre_fondo_blanco_oscuro() {
        assert_eq!(
            super::color_texto_sobre([1.0, 1.0, 1.0, 1.0]),
            egui::Color32::from_rgb(20, 20, 20)
        );
    }

    #[test]
    fn color_texto_sobre_fondo_negro_blanco() {
        assert_eq!(
            super::color_texto_sobre([0.0, 0.0, 0.0, 1.0]),
            egui::Color32::WHITE
        );
    }

    #[test]
    fn color_texto_sobre_boton_azul_blanco() {
        assert_eq!(
            super::color_texto_sobre([61.0 / 255.0, 141.0 / 255.0, 217.0 / 255.0, 1.0]),
            egui::Color32::WHITE
        );
    }

    #[test]
    fn color_texto_sobre_gris_claro_oscuro() {
        assert_eq!(
            super::color_texto_sobre([0.8, 0.8, 0.8, 1.0]),
            egui::Color32::from_rgb(20, 20, 20)
        );
    }

    #[test]
    fn color_texto_etiqueta_hijo_boton_blanco_oscuro() {
        assert_eq!(
            super::color_texto_etiqueta_hijo([1.0, 1.0, 1.0, 1.0], Some([1.0, 1.0, 1.0, 1.0])),
            egui::Color32::from_rgb(20, 20, 20)
        );
    }

    #[test]
    fn color_texto_etiqueta_hijo_boton_azul_blanco() {
        assert_eq!(
            super::color_texto_etiqueta_hijo(
                [1.0, 1.0, 1.0, 1.0],
                Some([61.0 / 255.0, 141.0 / 255.0, 217.0 / 255.0, 1.0])
            ),
            egui::Color32::WHITE
        );
    }

    #[test]
    fn color_texto_etiqueta_hijo_sin_padre_respeta_color_propio() {
        // C3: el color propio lineal se convierte a sRGB como en Play
        // (antes se volcaba con `* 255` y se veía más oscuro).
        assert_eq!(
            super::color_texto_etiqueta_hijo([0.7, 0.75, 0.85, 1.0], None),
            egui::Color32::from_rgba_unmultiplied(218, 225, 237, 255)
        );
    }

    #[test]    fn posiciones_overlays_scene_dentro_rect_normal() {
        let (herramientas, ajustes, rejilla) = super::posiciones_overlays_scene(745.0, 432.0);

        assert!(herramientas[0] >= 0.0);
        assert!(herramientas[1] >= 0.0);
        assert!(herramientas[0] + 36.0 <= 745.0);
        assert!(herramientas[1] + 172.0 <= 432.0);

        assert!(ajustes[0] >= 0.0);
        assert!(ajustes[1] >= 0.0);
        assert!(ajustes[0] + 36.0 <= 745.0);
        assert!(ajustes[1] + 60.0 <= 432.0);

        assert!(rejilla[0] >= 0.0);
        assert!(rejilla[1] >= 0.0);
        assert!(rejilla[0] + 84.0 <= 745.0);
        assert!(rejilla[1] + 30.0 <= 432.0);
    }

    #[test]
    fn posiciones_overlays_scene_herramientas_esquina() {
        let (herramientas, _, _) = super::posiciones_overlays_scene(745.0, 432.0);
        assert_eq!(herramientas, [6.0, 6.0]);
    }

    #[test]
    fn posiciones_overlays_scene_ajustes_debajo_herramientas() {
        let (herramientas, ajustes, _) = super::posiciones_overlays_scene(745.0, 432.0);
        assert_eq!(ajustes, [6.0, 184.0]);
        assert!(ajustes[1] >= herramientas[1] + 172.0);
    }

    #[test]
    fn posiciones_overlays_scene_rejilla_esquina_derecha() {
        let (_, _, rejilla) = super::posiciones_overlays_scene(745.0, 432.0);
        assert_eq!(rejilla[0], 745.0 - 166.0);
        assert_eq!(rejilla[1], 132.0);
    }

    #[test]
    fn snap_valor_redondea_a_multiplos() {
        assert_eq!(super::snap_valor(2.3, 1.0), 2.0);
        assert_eq!(super::snap_valor(2.7, 1.0), 3.0);
        assert_eq!(super::snap_valor(1.2, 0.5), 1.0);
        assert_eq!(super::snap_valor(1.3, 0.5), 1.5);
        assert_eq!(super::snap_valor(2.3, 0.0), 2.3);
    }

    #[test]
    fn snap_dm_solo_mueve_las_componentes_del_delta() {
        // Eje X: solo X se redondea; Y y Z se quedan a cero.
        assert_eq!(super::snap_dm([0.3, 1.2, -0.4], [0.5, 0.0, 0.0], 1.0), [0.7, 0.0, 0.0]);
        // Centro: las tres se redondean (comparación con tolerancia: f32).
        let centro = super::snap_dm([0.3, 1.2, -0.4], [0.5, 0.4, 0.6], 1.0);
        for i in 0..3 {
            assert!((centro[i] - [0.7, 0.8, 0.4][i]).abs() < 1e-6);
        }
        // Paso apagado: el delta pasa tal cual.
        assert_eq!(super::snap_dm([0.3, 1.2, -0.4], [0.5, 0.4, 0.6], 0.0), [0.5, 0.4, 0.6]);
        // Ya sobre la rejilla y delta pequeño: no se mueve.
        assert_eq!(super::snap_dm([2.0, 1.0, 0.0], [0.2, 0.0, 0.0], 1.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn snap_activo_ctrl_invierte_el_iman() {
        assert!(super::snap_activo(true, false));
        assert!(!super::snap_activo(true, true));
        assert!(!super::snap_activo(false, false));
        assert!(super::snap_activo(false, true));
    }

    #[test]
    fn snap_con_resto_acumula_hasta_cruzar_la_linea() {
        // Tres deltas de 0.2 con paso 1.0 desde X=2.0: los dos primeros no
        // cruzan la línea (el resto crece), el tercero salta a 3.0.
        let mut resto = [0.0f32; 3];
        assert_eq!(
            super::snap_con_resto([2.0, 1.0, 0.0], [0.2, 0.0, 0.0], 1.0, &mut resto),
            [0.0, 0.0, 0.0]
        );
        assert!((resto[0] - 0.2).abs() < 1e-6);
        assert_eq!(
            super::snap_con_resto([2.0, 1.0, 0.0], [0.2, 0.0, 0.0], 1.0, &mut resto),
            [0.0, 0.0, 0.0]
        );
        assert!((resto[0] - 0.4).abs() < 1e-6);
        assert_eq!(
            super::snap_con_resto([2.0, 1.0, 0.0], [0.2, 0.0, 0.0], 1.0, &mut resto),
            [1.0, 0.0, 0.0]
        );
        assert!((resto[0] - -0.4).abs() < 1e-6);
    }

    #[test]
    fn snap_con_resto_paso_cero_no_acumula() {
        let mut resto = [0.0f32; 3];
        assert_eq!(
            super::snap_con_resto([2.0, 1.0, 0.0], [0.2, 0.0, 0.0], 0.0, &mut resto),
            [0.2, 0.0, 0.0]
        );
        assert_eq!(resto, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn paso_habilitado_solo_en_pausa() {
        assert!(super::paso_habilitado(super::PlayState::Paused));
        assert!(!super::paso_habilitado(super::PlayState::Edit));
        assert!(!super::paso_habilitado(super::PlayState::Playing));
    }

    #[test]
    fn color_tinte_playmode_por_estado() {
        assert_eq!(super::color_tinte_playmode(super::PlayState::Edit), None);
        assert_eq!(
            super::color_tinte_playmode(super::PlayState::Playing),
            Some(egui::Color32::from_rgb(94, 38, 20))
        );
        assert_eq!(
            super::color_tinte_playmode(super::PlayState::Paused),
            Some(egui::Color32::from_rgb(74, 58, 20))
        );
        assert_ne!(
            super::color_tinte_playmode(super::PlayState::Playing),
            super::color_tinte_playmode(super::PlayState::Paused)
        );
    }

    #[test]    fn posiciones_overlays_scene_dentro_rect_pequeno() {
        let (herramientas, ajustes, rejilla) = super::posiciones_overlays_scene(300.0, 200.0);

        assert!(herramientas[0] >= 0.0);
        assert!(herramientas[1] >= 0.0);
        assert!(herramientas[0] + 36.0 <= 300.0);
        assert!(herramientas[1] + 172.0 <= 200.0);

        assert!(ajustes[0] >= 0.0);
        assert!(ajustes[1] >= 0.0);
        assert!(ajustes[0] + 36.0 <= 300.0);
        assert!(ajustes[1] + 60.0 <= 200.0);

        assert!(rejilla[0] >= 0.0);
        assert!(rejilla[1] >= 0.0);
        assert!(rejilla[0] + 84.0 <= 300.0);
        assert!(rejilla[1] + 30.0 <= 200.0);
    }

    #[test]
    fn snap_eje_x() {
        let (yaw, pitch) = super::snap_eje_a_camara(super::EjeVista::X);
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(pitch.abs() < 1e-5);
    }

    #[test]
    fn snap_eje_y() {
        let (yaw, pitch) = super::snap_eje_a_camara(super::EjeVista::Y);
        assert!(yaw.abs() < 1e-5);
        assert!((pitch - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn snap_eje_z() {
        let (yaw, pitch) = super::snap_eje_a_camara(super::EjeVista::Z);
        assert!(yaw.abs() < 1e-5);
        assert!(pitch.abs() < 1e-5);
    }

    #[test]
    fn direcciones_vista_frontal() {
        let dirs = super::direcciones_ejes_2d(0.0, 0.0);
        assert!((dirs[0].0 - 1.0).abs() < 1e-5);
        assert!(dirs[0].1.abs() < 1e-5);
        assert!(dirs[1].0.abs() < 1e-5);
        assert!((dirs[1].1 + 1.0).abs() < 1e-5);
    }

    #[test]
    fn direcciones_vista_lateral_x() {
        let dirs = super::direcciones_ejes_2d(std::f32::consts::FRAC_PI_2, 0.0);
        assert!(dirs[0].0.abs() < 1e-5);
        assert!(dirs[0].1.abs() < 1e-5);
        assert!((dirs[2].0 + 1.0).abs() < 1e-5);
        assert!(dirs[2].1.abs() < 1e-5);
    }

    #[test]
    fn fmt_miles_cero() {
        assert_eq!(fmt_miles(0), "0");
    }

    #[test]
    fn fmt_miles_sin_separador() {
        assert_eq!(fmt_miles(999), "999");
    }

    #[test]
    fn fmt_miles_con_separadores() {
        assert_eq!(fmt_miles(1_234_567), "1.234.567");
    }

    #[test]
    fn fmt_miles_mil() {
        assert_eq!(fmt_miles(1000), "1.000");
    }

    #[test]
    fn asa_mide_8x8() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 40.0));
        let (_, asa) = super::ViewportPanel::marco_seleccion_ui(rect);
        assert!((asa.width() - 8.0).abs() < 1e-4, "ancho asa = {}", asa.width());
        assert!((asa.height() - 8.0).abs() < 1e-4, "alto asa = {}", asa.height());
    }

    #[test]
    fn asa_centrada_en_esquina_inferior_derecha() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 40.0));
        let (_, asa) = super::ViewportPanel::marco_seleccion_ui(rect);
        let centro = asa.center();
        let esquina = rect.right_bottom();
        assert!((centro.x - esquina.x).abs() < 1e-4, "centro.x = {}", centro.x);
        assert!((centro.y - esquina.y).abs() < 1e-4, "centro.y = {}", centro.y);
    }

    #[test]
    fn marco_es_el_rect_dado() {
        let rect = egui::Rect::from_min_size(egui::pos2(3.0, 7.0), egui::vec2(64.0, 32.0));
        let (marco, _) = super::ViewportPanel::marco_seleccion_ui(rect);
        assert_eq!(marco, rect);
    }

    fn rt_base_arrastre() -> glass_core::scene::RectTransformData {
        glass_core::scene::RectTransformData {
            anchored_position: [10.0, -20.0],
            size_delta: [100.0, 50.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        }
    }

    #[test]
    fn delta_referencia_invierte_y_divide() {
        let d = super::delta_referencia([40.0, -20.0], 2.0);
        assert!((d[0] - 20.0).abs() < 1e-4);
        assert!((d[1] - 10.0).abs() < 1e-4);
    }

    #[test]
    fn mover_no_estirado() {
        let s = 2.0f32 / 3.0;
        let rt = rt_base_arrastre();
        let padre = [0.0, 0.0, 1000.0, 1000.0];
        let r0 = glass_core::scene::resolve_ui_rect_in(&rt, padre);
        let d_ref = super::delta_referencia([40.0, -20.0], s);
        let nuevo = super::aplicar_arrastre_ui(&rt, padre, d_ref, super::ModoArrastreUi::Mover);
        let r1 = glass_core::scene::resolve_ui_rect_in(&nuevo, padre);
        assert!((r1[0] - r0[0] - 60.0).abs() < 0.01, "dx={}", r1[0] - r0[0]);
        // La Y de pantalla crece hacia abajo: arrastrar hacia arriba
        // (-20) sube el rect 30 en referencia, o sea -30 en coords Y-abajo.
        assert!((r1[1] - r0[1] + 30.0).abs() < 0.01, "dy={}", r1[1] - r0[1]);
    }

    #[test]
    fn mover_estirado_x() {
        let mut rt = rt_base_arrastre();
        rt.anchor_min = [0.0, 0.5];
        rt.anchor_max = [1.0, 0.5];
        let padre = [0.0, 0.0, 1000.0, 1000.0];
        let d_ref = super::delta_referencia([30.0, 0.0], 1.0);
        let nuevo = super::aplicar_arrastre_ui(&rt, padre, d_ref, super::ModoArrastreUi::Mover);
        assert!((nuevo.size_delta[0] - (rt.size_delta[0] + 30.0)).abs() < 1e-4);
        assert!((nuevo.anchored_position[0] - rt.anchored_position[0]).abs() < 1e-4);
    }

    #[test]
    fn esquina_pivote_centro() {
        let rt = rt_base_arrastre();
        let padre = [0.0, 0.0, 1000.0, 1000.0];
        let r0 = glass_core::scene::resolve_ui_rect_in(&rt, padre);
        let d_ref = super::delta_referencia([60.0, 40.0], 1.0);
        let nuevo = super::aplicar_arrastre_ui(&rt, padre, d_ref, super::ModoArrastreUi::Esquina);
        let r1 = glass_core::scene::resolve_ui_rect_in(&nuevo, padre);
        assert!((r1[0] - r0[0]).abs() < 0.01);
        assert!((r1[1] - r0[1]).abs() < 0.01);
        assert!((r1[0] + r1[2] - (r0[0] + r0[2] + 60.0)).abs() < 0.01);
        assert!((r1[1] + r1[3] - (r0[1] + r0[3] + 40.0)).abs() < 0.01);
    }

    #[test]
    fn esquina_pivote_cero_ancla_izq_inf() {
        let mut rt = rt_base_arrastre();
        rt.anchor_min = [0.0, 0.0];
        rt.anchor_max = [0.0, 0.0];
        rt.pivot = [0.0, 0.0];
        let padre = [0.0, 0.0, 1000.0, 1000.0];
        let r0 = glass_core::scene::resolve_ui_rect_in(&rt, padre);
        let d_ref = super::delta_referencia([25.0, 15.0], 1.0);
        let nuevo = super::aplicar_arrastre_ui(&rt, padre, d_ref, super::ModoArrastreUi::Esquina);
        let r1 = glass_core::scene::resolve_ui_rect_in(&nuevo, padre);
        assert!((r1[0] - r0[0]).abs() < 0.01);
        assert!((r1[1] - r0[1]).abs() < 0.01);
        assert!((r1[0] + r1[2] - (r0[0] + r0[2] + 25.0)).abs() < 0.01);
        assert!((r1[1] + r1[3] - (r0[1] + r0[3] + 15.0)).abs() < 0.01);
    }

        #[test]
    fn delta_cero_identico() {
        let rt = rt_base_arrastre();
        let padre = [0.0, 0.0, 1000.0, 1000.0];
        let nuevo = super::aplicar_arrastre_ui(&rt, padre, [0.0, 0.0], super::ModoArrastreUi::Mover);
        assert_eq!(rt.anchored_position, nuevo.anchored_position);
        assert_eq!(rt.size_delta, nuevo.size_delta);
        assert_eq!(rt.anchor_min, nuevo.anchor_min);
        assert_eq!(rt.anchor_max, nuevo.anchor_max);
        assert_eq!(rt.pivot, nuevo.pivot);
    }

    #[test]
    fn pivote_modo_pivot_devuelve_primaria() {
        let posiciones = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [5.0, 2.0, 0.0]];
        let resultado = super::calcular_pivote_multi(&posiciones, 2, super::PivotMode::Pivot);
        assert_eq!(resultado, [5.0, 2.0, 0.0]);
    }

    #[test]
    fn pivote_modo_center_devuelve_centroide() {
        let posiciones = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [5.0, 2.0, 0.0]];
        let resultado = super::calcular_pivote_multi(&posiciones, 2, super::PivotMode::Center);
        assert!((resultado[0] - 3.0).abs() < 1e-6);
        assert!((resultado[1] - 0.6666667).abs() < 1e-6);
        assert!((resultado[2] - 0.0).abs() < 1e-6);
    }

    #[test]
    fn pivote_una_sola_posicion_ambos_modos() {
        let posiciones = [[7.0, 3.0, -1.0]];
        let pivot = super::calcular_pivote_multi(&posiciones, 0, super::PivotMode::Pivot);
        let center = super::calcular_pivote_multi(&posiciones, 0, super::PivotMode::Center);
        assert_eq!(pivot, [7.0, 3.0, -1.0]);
        assert_eq!(center, [7.0, 3.0, -1.0]);
    }

    #[test]
    fn ui_pulsado_por_defecto_es_falso() {
        let panel = super::ViewportPanel::default();
        assert!(!panel.ui_pulsado);
        assert!(panel.ui_drag.is_none());
    }

    #[test]
    fn zoom_ajuste_cabe_entero() {
        assert!((super::zoom_ajuste(1920.0, 1080.0, 960.0, 540.0) - 0.5).abs() < 1e-6);
        assert!((super::zoom_ajuste(1920.0, 1080.0, 1920.0, 1080.0) - 1.0).abs() < 1e-6);
        assert!((super::zoom_ajuste(1920.0, 1080.0, 0.0, 540.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn pan_centrado_centra() {
        let pan = super::pan_centrado(
            1920.0,
            1080.0,
            0.5,
            egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            ),
        );
        assert!((pan.x - 160.0).abs() < 1e-4);
        assert!((pan.y - 90.0).abs() < 1e-4);
    }

    #[test]
    fn zoom_alrededor_mantiene_el_punto() {
        let punto = egui::pos2(400.0, 300.0);
        let pan = egui::vec2(160.0, 90.0);
        let pan_nuevo = super::zoom_alrededor(punto, pan, 0.5, 1.0);
        let a_x = (punto.x - pan_nuevo.x) / 1.0;
        let a_y = (punto.y - pan_nuevo.y) / 1.0;
        let b_x = (punto.x - pan.x) / 0.5;
        let b_y = (punto.y - pan.y) / 0.5;
        assert!((a_x - b_x).abs() < 1e-4);
        assert!((a_y - b_y).abs() < 1e-4);
    }

    #[test]
    fn canvas_view_state_por_defecto() {
        let estado = super::CanvasViewState::default();
        assert!(estado.zoom.is_none());
        assert_eq!(estado.pan, egui::Vec2::ZERO);
        assert!(!estado.pan_activo);
        assert!(estado.pan_ultima.is_none());
        // H3: sin medida previa, el ajuste mostrado es «ninguno» y la
        // altura de barra es 0 (el primer frame usa el pre-barra).
        assert!(estado.zoom_ajuste_ultimo.is_none());
        assert!((estado.alto_barra_ultimo - 0.0).abs() < 1e-6);
    }

    // H4: la Escena y la GameView solo aplanan el Overlay.
    fn nodo_doc(entidad: u64, modo: &str) -> glass_ui::documento::NodoDocumento {
        let canvas = glass_core::scene::CanvasData {
            render_mode: modo.into(),
            ..Default::default()
        };
        glass_ui::documento::NodoDocumento {
            entidad,
            nombre: format!("Canvas {}", entidad),
            padre: None,
            hijos: Vec::new(),
            graphic: glass_ui::documento::TipoGraphic::Ninguno,
            es_canvas: true,
            es_canvas_raiz: true,
            activo: true,
            rect_transform: glass_core::scene::RectTransformData::default(),
            canvas: Some(canvas),
            canvas_group: None,
            imagen: None,
            texto: None,
            boton: None,
            toggle: None,
            slider: None,
            scrollbar: None,
            dropdown: None,
            shadow: None,
            outline: None, mask: None, scroll_rect: None,
            drag: None,
            layout_group: None,
            layout_element: None,
            content_size_fitter: None,
            aspect_ratio_fitter: None,
            grid_layout_group: None,
            rect_mask2d: None,
            style_extra: String::new(),
            raycast_target: true,
        }
    }

    fn doc_con_raiz(entidad: u64, modo: &str) -> glass_ui::documento::Documento {
        glass_ui::documento::Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_doc(entidad, modo)],
            avisos: Vec::new(),
        }
    }

    #[test]
    fn primer_documento_overlay_salta_world_y_camera() {
        let docs = vec![
            doc_con_raiz(10, glass_core::scene::MODO_WORLD),
            doc_con_raiz(11, glass_core::scene::MODO_CAMERA),
            doc_con_raiz(12, glass_core::scene::MODO_OVERLAY),
        ];
        let primero = super::primer_documento_overlay(docs).expect("debe haber Overlay");
        assert_eq!(primero.nodos[primero.canvas_raiz].entidad, 12);
    }

    #[test]
    fn primer_documento_overlay_sin_overlay_es_none() {
        let docs = vec![
            doc_con_raiz(10, glass_core::scene::MODO_WORLD),
            doc_con_raiz(11, glass_core::scene::MODO_CAMERA),
        ];
        assert!(super::primer_documento_overlay(docs).is_none());
        assert!(super::primer_documento_overlay(Vec::new()).is_none());
    }
}
