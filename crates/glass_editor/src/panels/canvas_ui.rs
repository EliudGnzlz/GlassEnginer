//! Panel «Canvas / UI»: herramientas de creación y elementos del Canvas activo. Las propiedades viven solo en el Inspector, como en Unity.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use egui::Ui;
use glass_core::scene::SceneState;

use super::hierarchy::{EntityPreset, HierarchyPanel};

/// Radio de las esquinas de los botones de creación (P1.5): 8 px sobre
/// botones de 36×36 (~22 % del lado), claramente redondeado sin parecer
/// píldora. Constante compartida por la estantería y la ventana «Canvas»
/// para que ambos sitios no puedan divergir; la skin global (2 px) no se
/// toca.
const RADIO_BOTON_CREACION: egui::CornerRadius = egui::CornerRadius::same(8);

/// Acción pedida durante el dibujo; se ejecuta después, con un lock nuevo.
/// El padre del elemento NO lo decide el botón: lo resuelve
/// `resolver_padre_ui` al ejecutar (Canvas activo siempre; solo sin
/// ningún Canvas se crea uno). `canvas_forzado` es el Canvas que la
/// superficie que pide la acción está mostrando (ventana «Canvas»),
/// si lo hay.
enum AccionCanvas {
    Canvas,
    Elemento {
        preset: EntityPreset,
        canvas_forzado: Option<u64>,
    },
}

#[derive(Default)]
pub struct CanvasPanel {
    /// Canvas elegido explícitamente en el ComboBox (si sigue siendo válido, tiene prioridad).
    pub canvas_elegido: Option<u64>,
}

impl CanvasPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Panel Canvas/UI: herramientas de creación + elementos del
    /// Canvas activo, nada más. Las propiedades del Canvas (modo de
    /// render, orden, resolución de referencia, match) viven solo en
    /// el Inspector, como en Unity (orden 2026-12-16: este panel no
    /// duplica el Inspector).
    pub fn render(
        &mut self,
        ui: &mut Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        // UNA sola ventana Canvas/UI (orden 2026-12-16): la estantería
        // de herramientas UI vive dentro de este panel, arriba; ya no
        // hay pestaña «Herramientas UI» separada.
        self.render_shelf(ui, scene_state, seleccion);
        ui.separator();

        {
            let Ok(scene) = scene_state.lock() else {
                return;
            };

            let canvases: Vec<(u64, String)> = scene
                .entities
                .iter()
                .filter(|e| e.canvas.is_some())
                .map(|e| (e.id, e.name.clone()))
                .collect();

            if canvases.is_empty() {
                ui.label(
                    "Esta escena no tiene ningún Canvas. Crea uno con el + de arriba o añade un elemento y se crea solo.",
                );
            } else {
                // Descartar una elección que ya no es un canvas.
                if let Some(elegido) = self.canvas_elegido {
                    if !es_canvas(&scene, elegido) {
                        self.canvas_elegido = None;
                    }
                }

                let Some(activo) = canvas_activo(&scene, *seleccion, self.canvas_elegido) else {
                    return;
                };

                // Selector de canvas (solo si hay varios).
                if canvases.len() > 1 {
                    let nombre_activo = canvases
                        .iter()
                        .find(|(id, _)| *id == activo)
                        .map(|(_, n)| n.clone())
                        .unwrap_or_default();
                    let mut eleccion = activo;
                    ui.horizontal(|ui| {
                        ui.label("Canvas:");
                        egui::ComboBox::from_id_salt("canvas_panel_selector")
                            .selected_text(nombre_activo)
                            .show_ui(ui, |ui| {
                                for (id, nombre) in &canvases {
                                    ui.selectable_value(
                                        &mut eleccion,
                                        *id,
                                        format!("{} (ID: {})", nombre, id),
                                    );
                                }
                            });
                    });
                    if eleccion != activo {
                        self.canvas_elegido = Some(eleccion);
                    }
                }

                // Cabecera: qué Canvas está activo (clic = seleccionarlo
                // para ver sus propiedades en el Inspector).
                if let Some(entity) = scene.get_entity(activo) {
                    let nombre = entity.name.clone();
                    if ui
                        .selectable_label(*seleccion == Some(activo), format!("Canvas: {nombre}"))
                        .on_hover_text("Canvas activo: clic para seleccionarlo y ver sus propiedades en el Inspector")
                        .clicked()
                    {
                        *seleccion = Some(activo);
                    }
                }

                ui.separator();
                ui.heading("Elementos de la UI");

                // Árbol de descendientes con RectTransform o Canvas.
                let elementos: Vec<(u64, usize, String)> = elementos_ui(&scene, activo)
                    .into_iter()
                    .map(|(id, prof)| {
                        let nombre = scene
                            .get_entity(id)
                            .map(|e| e.name.clone())
                            .unwrap_or_default();
                        (id, prof, nombre)
                    })
                    .collect();

                if elementos.is_empty() {
                    ui.label("(sin elementos: añade el primero con las herramientas de arriba)");
                } else {
                    for (id, profundidad, nombre) in &elementos {
                        let texto = format!("{}{}", "  ".repeat(*profundidad), nombre);
                        if ui.selectable_label(*seleccion == Some(*id), texto).clicked() {
                            *seleccion = Some(*id);
                        }
                    }
                }

            }
        }

    }

    fn ejecutar_accion(
        &mut self,
        accion: AccionCanvas,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        let Ok(mut scene) = scene_state.lock() else {
            return;
        };
        match accion {
            AccionCanvas::Canvas => {
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::Canvas);
                *seleccion = Some(id);
                self.canvas_elegido = Some(id);
            }
            AccionCanvas::Elemento {
                preset,
                canvas_forzado,
            } => {
                let elegido = canvas_forzado.or(self.canvas_elegido);
                let padre = resolver_padre_ui(&mut scene, *seleccion, elegido);
                let id = HierarchyPanel::instantiate_preset(&mut scene, preset);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
        }
    }

    /// Estantería de herramientas UI: vive DENTRO del panel Canvas/UI
    /// (una sola ventana, orden 2026-12-16). Los botones siempre están
    /// habilitados: si hay un Canvas activo el elemento va a ese
    /// Canvas; solo sin ningún Canvas se crea uno al crear el elemento
    /// (o con el + explícito).
    pub fn render_shelf(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        ui.heading("Herramientas UI");

        let hay_canvas = {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            canvas_activo(&scene, *seleccion, self.canvas_elegido).is_some()
        };

        if !hay_canvas {
            ui.label("Sin Canvas: se creará uno al añadir el primer elemento.");
        }

        let mut accion = None;
        ui.horizontal_wrapped(|ui| {
            if !hay_canvas
                && ui
                    .add_sized([36.0, 36.0], egui::Button::new(egui::RichText::new("+").size(18.0).strong()).corner_radius(RADIO_BOTON_CREACION))
                    .on_hover_text("Crear Canvas: crea un Canvas nuevo para empezar la interfaz")
                    .clicked()
            {
                accion = Some(AccionCanvas::Canvas);
            }
            for boton in botones_estanteria() {
                if boton_creacion_ui(ui, &boton).clicked() {
                    accion = Some(AccionCanvas::Elemento {
                        preset: boton.preset,
                        canvas_forzado: None,
                    });
                }
            }
        });
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }

    /// Columna de herramientas UI para la vista Escena en modo Canvas
    /// (punto de campo 2026-12-08): los mismos 5 botones de creación
    /// de la estantería con la misma maquinaria y el mismo padre
    /// (`resolver_padre_ui`: Canvas activo siempre; solo sin ningún
    /// Canvas se crea uno, con el + o al crear el elemento).
    pub fn render_herramientas_ui_columna(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        let hay_canvas = {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            canvas_activo(&scene, *seleccion, self.canvas_elegido).is_some()
        };

        let mut accion = None;
        if !hay_canvas
            && ui
                .add_sized(
                    [36.0, 36.0],
                    egui::Button::new(egui::RichText::new("+").size(18.0).strong()).corner_radius(RADIO_BOTON_CREACION),
                )
                .on_hover_text("Crear Canvas: crea un Canvas nuevo para empezar la interfaz")
                .clicked()
        {
            accion = Some(AccionCanvas::Canvas);
        }
        for boton in botones_estanteria() {
            if boton_creacion_ui(ui, &boton).clicked() {
                accion = Some(AccionCanvas::Elemento {
                    preset: boton.preset,
                    canvas_forzado: None,
                });
            }
        }
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }

    /// Columna de creación de la ventana «Canvas»: el elemento va al
    /// Canvas que esa ventana muestra (`activo`), anidado bajo la
    /// selección si la selección está dentro de él.
    pub fn render_columna_creacion(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
        activo: u64,
    ) {
        let mut accion = None;
        for boton in botones_estanteria() {
            if boton_creacion_ui(ui, &boton).clicked() {
                accion = Some(AccionCanvas::Elemento {
                    preset: boton.preset,
                    canvas_forzado: Some(activo),
                });
            }
        }
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }
}

/// Padre efectivo de un elemento UI nuevo (orden 2026-12-16, foto de
/// D3m3tr10: con un Canvas overlay activo, el Text nacía fuera, bajo
/// un Canvas World creado bajo la selección 3D).
///
/// Regla única para toda superficie que crea UI (panel Canvas,
/// estantería, columna de la Escena, ventana «Canvas», jerarquía y
/// menú GameObject > UI):
/// - Si hay un Canvas activo (elegido válido > ancestro de la
///   selección > primer Canvas de la escena), el elemento va a ese
///   Canvas SIEMPRE: anidado bajo la selección solo si la selección
///   está dentro de ese Canvas; si la selección es un objeto 3D o no
///   hay selección, hijo directo del Canvas activo. Nunca se crea
///   otro Canvas habiendo uno.
/// - Solo sin ningún Canvas en la escena se crea uno: con selección
///   3D, el Canvas World hijo de la selección (automatismo H5 de
///   `canvas_para_elemento_ui`); sin selección, un Canvas overlay en
///   la raíz, como Unity al crear el primer elemento UI.
pub fn resolver_padre_ui(
    scene: &mut SceneState,
    seleccion: Option<u64>,
    elegido: Option<u64>,
) -> u64 {
    if let Some(activo) = canvas_activo(scene, seleccion, elegido) {
        return match seleccion {
            Some(sel) if es_igual_o_descendiente(scene, sel, activo) => sel,
            _ => activo,
        };
    }
    match seleccion.filter(|sel| scene.get_entity(*sel).is_some()) {
        Some(sel) => scene.canvas_para_elemento_ui(sel).unwrap_or(sel),
        None => HierarchyPanel::instantiate_preset(scene, EntityPreset::Canvas),
    }
}

/// Icono dibujado de cada botón de creación UI (vector con el
/// painter, sin emoji: los glifos salían como cuadros vacíos en el
/// Windows de D3m3tr10, defecto de campo 2026-12-16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconoUi {
    Texto,
    Boton,
    Panel,
    Imagen,
    InputField,
}

pub struct BotonEstanteria {
    pub icono: IconoUi,
    pub tooltip: &'static str,
    pub preset: EntityPreset,
}

fn botones_estanteria() -> [BotonEstanteria; 5] {
    [
        BotonEstanteria {
            icono: IconoUi::Texto,
            tooltip: "Texto (TMP): añade un texto al Canvas activo",
            preset: EntityPreset::UIText,
        },
        BotonEstanteria {
            icono: IconoUi::Boton,
            tooltip: "Botón: añade un botón interactivo al Canvas activo",
            preset: EntityPreset::UIButton,
        },
        BotonEstanteria {
            icono: IconoUi::Panel,
            tooltip: "Panel: añade un panel contenedor al Canvas activo",
            preset: EntityPreset::UIPanel,
        },
        BotonEstanteria {
            icono: IconoUi::Imagen,
            tooltip: "Imagen: añade una imagen (Sprite) al Canvas activo",
            preset: EntityPreset::UIImage,
        },
        BotonEstanteria {
            icono: IconoUi::InputField,
            tooltip: "InputField: añade un campo de entrada de texto al Canvas activo",
            preset: EntityPreset::UIInputField,
        },
    ]
}

/// Botón de creación UI de 36×36 con su icono dibujado encima.
fn boton_creacion_ui(ui: &mut egui::Ui, boton: &BotonEstanteria) -> egui::Response {
    let resp = ui.add_sized(
        [36.0, 36.0],
        egui::Button::new("").corner_radius(RADIO_BOTON_CREACION),
    );
    let color = if resp.hovered() {
        egui::Color32::WHITE
    } else {
        egui::Color32::from_rgb(204, 204, 204)
    };
    dibujar_icono_ui(ui.painter(), resp.rect, boton.icono, color);
    resp.on_hover_text(boton.tooltip)
}

fn dibujar_icono_ui(
    painter: &egui::Painter,
    rect: egui::Rect,
    icono: IconoUi,
    color: egui::Color32,
) {
    let c = rect.center();
    let u = rect.width().min(rect.height()) * 0.30;
    let trazo = egui::Stroke::new(1.8, color);
    match icono {
        IconoUi::Texto => {
            // Una T mayúscula dibujada.
            painter.line_segment(
                [egui::pos2(c.x - 0.8 * u, c.y - 0.85 * u), egui::pos2(c.x + 0.8 * u, c.y - 0.85 * u)],
                trazo,
            );
            painter.line_segment(
                [egui::pos2(c.x, c.y - 0.85 * u), egui::pos2(c.x, c.y + 0.9 * u)],
                trazo,
            );
        }
        IconoUi::Boton => {
            let r = egui::Rect::from_center_size(c, egui::vec2(2.0 * u, 1.15 * u));
            painter.rect_stroke(r, egui::CornerRadius::same(5), trazo, egui::StrokeKind::Middle);
            painter.circle_filled(c, 2.4, color);
        }
        IconoUi::Panel => {
            let r = egui::Rect::from_center_size(c, egui::vec2(1.9 * u, 1.45 * u));
            painter.rect_stroke(r, 0.0, trazo, egui::StrokeKind::Middle);
            painter.line_segment(
                [egui::pos2(r.min.x, r.min.y + 0.42 * u), egui::pos2(r.max.x, r.min.y + 0.42 * u)],
                trazo,
            );
        }
        IconoUi::Imagen => {
            let r = egui::Rect::from_center_size(c, egui::vec2(1.9 * u, 1.5 * u));
            painter.rect_stroke(r, 0.0, trazo, egui::StrokeKind::Middle);
            painter.circle_stroke(
                egui::pos2(c.x - 0.45 * u, c.y - 0.32 * u),
                0.26 * u,
                trazo,
            );
            // Montañas.
            let picos = vec![
                egui::pos2(r.min.x + 2.0, r.max.y - 2.0),
                egui::pos2(c.x - 0.25 * u, c.y + 0.05 * u),
                egui::pos2(c.x + 0.3 * u, c.y + 0.5 * u),
                egui::pos2(c.x + 0.62 * u, c.y + 0.12 * u),
                egui::pos2(r.max.x - 2.0, r.max.y - 2.0),
            ];
            painter.add(egui::Shape::line(picos, trazo));
        }
        IconoUi::InputField => {
            let r = egui::Rect::from_center_size(c, egui::vec2(2.0 * u, 1.0 * u));
            painter.rect_stroke(r, egui::CornerRadius::same(3), trazo, egui::StrokeKind::Middle);
            // Cursor de texto parpadeante (fijo) a la izquierda.
            painter.line_segment(
                [
                    egui::pos2(r.min.x + 0.45 * u, c.y - 0.28 * u),
                    egui::pos2(r.min.x + 0.45 * u, c.y + 0.28 * u),
                ],
                trazo,
            );
        }
    }
}

fn es_canvas(scene: &SceneState, id: u64) -> bool {
    scene
        .get_entity(id)
        .is_some_and(|e| e.canvas.is_some())
}

/// `true` si `id` es `ancestro` o desciende de él (subiendo por `parent`).
fn es_igual_o_descendiente(scene: &SceneState, id: u64, ancestro: u64) -> bool {
    let mut actual = Some(id);
    // Límite de pasos para no colgarse ante un ciclo en los datos.
    let mut pasos = scene.entities.len() + 1;
    while let Some(cur) = actual {
        if cur == ancestro {
            return true;
        }
        if pasos == 0 {
            return false;
        }
        pasos -= 1;
        actual = scene.get_entity(cur).and_then(|e| e.parent);
    }
    false
}

/// Canvas activo: elegido válido > seleccionada si es canvas > ancestro canvas > primer canvas.
pub fn canvas_activo(
    scene: &SceneState,
    seleccion: Option<u64>,
    elegido: Option<u64>,
) -> Option<u64> {
    if let Some(e) = elegido {
        if es_canvas(scene, e) {
            return Some(e);
        }
    }

    if let Some(sel) = seleccion {
        let mut actual = scene.get_entity(sel);
        let mut pasos = scene.entities.len() + 1;
        while let Some(ent) = actual {
            if ent.canvas.is_some() {
                return Some(ent.id);
            }
            if pasos == 0 {
                break;
            }
            pasos -= 1;
            actual = ent.parent.and_then(|p| scene.get_entity(p));
        }
    }

    scene
        .entities
        .iter()
        .find(|e| e.canvas.is_some())
        .map(|e| e.id)
}

/// Descendientes de `canvas_id` (id, profundidad desde 1) con RectTransform o Canvas,
/// en orden de recorrido en profundidad por `children`.
pub fn elementos_ui(scene: &SceneState, canvas_id: u64) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    let mut visitados = HashSet::new();
    visitados.insert(canvas_id);
    recorrer(scene, canvas_id, 1, &mut visitados, &mut out);
    out
}

fn recorrer(
    scene: &SceneState,
    id: u64,
    profundidad: usize,
    visitados: &mut HashSet<u64>,
    out: &mut Vec<(u64, usize)>,
) {
    let Some(ent) = scene.get_entity(id) else {
        return;
    };
    for &hijo in &ent.children {
        if !visitados.insert(hijo) {
            continue;
        }
        if let Some(h) = scene.get_entity(hijo) {
            if h.rect_transform.is_some() || h.canvas.is_some() {
                out.push((hijo, profundidad));
            }
            recorrer(scene, hijo, profundidad + 1, visitados, out);
        }
    }
}

#[cfg(test)]
mod tests {
    fn contar_canvases(scene: &super::SceneState) -> usize {
        scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count()
    }

    #[test]
    fn resolver_sin_ningun_canvas_crea_world_bajo_seleccion_3d() {
        let mut scene = super::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let canvas = super::resolver_padre_ui(&mut scene, Some(cubo), None);
        let ent = scene.get_entity(canvas).unwrap();
        assert_eq!(ent.parent, Some(cubo));
        assert_eq!(ent.canvas.as_ref().unwrap().render_mode, "WorldSpace");
        assert_eq!(ent.transform.position, [0.0, 0.0, 1.05]);
        assert_eq!(ent.transform.scale, [0.00625, 0.00625, 0.00625]);
        assert_eq!(
            ent.rect_transform.as_ref().unwrap().size_delta,
            [200.0, 100.0]
        );
    }

    #[test]
    fn resolver_con_canvas_overlay_y_seleccion_3d_va_al_overlay() {
        // Caso de la foto (2026-12-16): Canvas overlay activo y un
        // objeto 3D seleccionado; el elemento va al overlay y NO se
        // crea un Canvas World bajo el objeto.
        let mut scene = super::SceneState::default();
        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let padre = super::resolver_padre_ui(&mut scene, Some(cubo), None);
        assert_eq!(padre, canvas);
        assert_eq!(contar_canvases(&scene), 1);
        assert!(scene.get_entity(cubo).unwrap().children.is_empty());
    }

    #[test]
    fn resolver_seleccion_dentro_del_canvas_anida_bajo_ella() {
        let mut scene = super::SceneState::default();
        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        let texto =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::UIText);
        assert!(scene.reparent(texto, Some(canvas)));

        let padre = super::resolver_padre_ui(&mut scene, Some(texto), None);
        assert_eq!(padre, texto);
        assert_eq!(contar_canvases(&scene), 1);
    }

    #[test]
    fn resolver_sin_seleccion_con_canvas_va_al_canvas() {
        let mut scene = super::SceneState::default();
        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        assert_eq!(super::resolver_padre_ui(&mut scene, None, None), canvas);
        assert_eq!(contar_canvases(&scene), 1);
    }

    #[test]
    fn resolver_sin_canvas_ni_seleccion_crea_overlay_en_raiz() {
        let mut scene = super::SceneState::default();
        let padre = super::resolver_padre_ui(&mut scene, None, None);
        let ent = scene.get_entity(padre).unwrap();
        assert!(ent.canvas.is_some());
        assert_eq!(ent.parent, None);
        assert_eq!(contar_canvases(&scene), 1);
    }

    #[test]
    fn ejecutar_texto_con_overlay_y_seleccion_3d_nace_en_el_overlay() {
        // La foto: Text creado fuera del Canvas overlay activo.
        let mut scene = super::SceneState::default();
        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = Some(cubo);

        panel.ejecutar_accion(
            super::AccionCanvas::Elemento {
                preset: super::EntityPreset::UIText,
                canvas_forzado: None,
            },
            &scene_state,
            &mut seleccion,
        );

        let texto = seleccion.expect("texto seleccionado");
        let scene = scene_state.lock().unwrap();
        assert_eq!(scene.get_entity(texto).unwrap().parent, Some(canvas));
        assert_eq!(contar_canvases(&scene), 1);
    }

    #[test]
    fn ejecutar_accion_texto_sin_canvas_con_seleccion_3d_crea_world() {
        let mut scene = super::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = Some(cubo);

        panel.ejecutar_accion(
            super::AccionCanvas::Elemento {
                preset: super::EntityPreset::UIText,
                canvas_forzado: None,
            },
            &scene_state,
            &mut seleccion,
        );

        let texto = seleccion.expect("texto seleccionado");
        let scene = scene_state.lock().unwrap();
        let ent_texto = scene.get_entity(texto).unwrap();
        let canvas = ent_texto.parent.expect("canvas padre");
        let ent_canvas = scene.get_entity(canvas).unwrap();
        assert_eq!(ent_canvas.parent, Some(cubo));
        assert_eq!(ent_canvas.canvas.as_ref().unwrap().render_mode, "WorldSpace");
    }
    use super::*;
    use glass_core::scene::{CanvasData, RectTransformData};

    fn datos_canvas() -> CanvasData {
        CanvasData {
            render_mode: "ScreenSpaceOverlay".into(),
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
            ..Default::default()
        }
    }

    fn enlazar(scene: &mut SceneState, padre: u64, hijo: u64) {
        scene.get_entity_mut(hijo).unwrap().parent = Some(padre);
        scene.get_entity_mut(padre).unwrap().children.push(hijo);
    }

    /// Canvas -> Texto -> Botón, más una entidad suelta.
    fn escena_de_prueba() -> (SceneState, u64, u64, u64, u64) {
        let mut scene = SceneState::default();
        let canvas = scene.create_entity("Canvas".into(), Vec::new());
        let texto = scene.create_entity("Texto".into(), Vec::new());
        let boton = scene.create_entity("Botón".into(), Vec::new());
        let suelta = scene.create_entity("Suelta".into(), Vec::new());

        scene.get_entity_mut(canvas).unwrap().canvas = Some(datos_canvas());
        scene.get_entity_mut(texto).unwrap().rect_transform = Some(RectTransformData::default());
        scene.get_entity_mut(boton).unwrap().rect_transform = Some(RectTransformData::default());

        enlazar(&mut scene, canvas, texto);
        enlazar(&mut scene, texto, boton);

        (scene, canvas, texto, boton, suelta)
    }

    #[test]
    fn canvas_activo_desde_nieto() {
        let (scene, canvas, _, boton, _) = escena_de_prueba();
        assert_eq!(canvas_activo(&scene, Some(boton), None), Some(canvas));
    }

    #[test]
    fn canvas_activo_seleccion_es_canvas() {
        let (scene, canvas, _, _, _) = escena_de_prueba();
        assert_eq!(canvas_activo(&scene, Some(canvas), None), Some(canvas));
    }

    #[test]
    fn canvas_activo_cae_al_primero() {
        let (scene, canvas, _, _, suelta) = escena_de_prueba();
        assert_eq!(canvas_activo(&scene, Some(suelta), None), Some(canvas));
        assert_eq!(canvas_activo(&scene, None, None), Some(canvas));
    }

    #[test]
    fn canvas_activo_ignora_elegido_invalido() {
        let (scene, canvas, texto, _, _) = escena_de_prueba();
        assert_eq!(canvas_activo(&scene, None, Some(texto)), Some(canvas));
    }

    #[test]
    fn elementos_ui_con_profundidades() {
        let (scene, canvas, texto, boton, _) = escena_de_prueba();
        assert_eq!(elementos_ui(&scene, canvas), vec![(texto, 1), (boton, 2)]);
    }

    #[test]
    fn sin_canvas() {
        let mut scene = SceneState::default();
        let suelta = scene.create_entity("Suelta".into(), Vec::new());
        assert_eq!(canvas_activo(&scene, Some(suelta), None), None);
        assert!(elementos_ui(&scene, suelta).is_empty());
    }

    #[test]
    fn resolver_con_elegido_seleccion_dentro_anida() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let texto = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::UIText,
        );
        let _ = scene.reparent(texto, Some(canvas));
        assert_eq!(
            super::resolver_padre_ui(&mut scene, Some(texto), Some(canvas)),
            texto
        );
    }

    #[test]
    fn resolver_con_elegido_seleccion_fuera_cae_al_canvas() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let suelta = scene.create_entity("Suelta".into(), Vec::new());
        assert_eq!(
            super::resolver_padre_ui(&mut scene, Some(suelta), Some(canvas)),
            canvas
        );
    }

    #[test]
    fn botones_estanteria_cinco_con_iconos_y_tooltips() {
        let botones = super::botones_estanteria();
        assert_eq!(botones.len(), 5);

        let mut iconos = std::collections::HashSet::new();
        let mut tooltips = std::collections::HashSet::new();
        for boton in &botones {
            assert!(!boton.tooltip.is_empty());
            assert!(iconos.insert(boton.icono));
            assert!(tooltips.insert(boton.tooltip));
        }

        assert!(matches!(&botones[0].preset, super::EntityPreset::UIText));
        assert!(matches!(&botones[1].preset, super::EntityPreset::UIButton));
        assert!(matches!(&botones[2].preset, super::EntityPreset::UIPanel));
        assert!(matches!(&botones[3].preset, super::EntityPreset::UIImage));
        assert!(matches!(&botones[4].preset, super::EntityPreset::UIInputField));
    }

    #[test]
    fn ejecutar_accion_texto_crea_hijo_del_canvas_y_selecciona() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = None;

        panel.ejecutar_accion(
            super::AccionCanvas::Elemento {
                preset: super::EntityPreset::UIText,
                canvas_forzado: Some(canvas),
            },
            &scene_state,
            &mut seleccion,
        );

        let id = seleccion.expect("debe seleccionar el texto creado");
        let scene = scene_state.lock().unwrap();
        let entidad = scene.get_entity(id).expect("el texto debe existir");
        assert_eq!(entidad.parent, Some(canvas));
        assert!(entidad.rect_transform.is_some());
    }

    #[test]
    fn ejecutar_accion_boton_crea_hijo_del_canvas_y_selecciona() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = None;

        panel.ejecutar_accion(
            super::AccionCanvas::Elemento {
                preset: super::EntityPreset::UIButton,
                canvas_forzado: Some(canvas),
            },
            &scene_state,
            &mut seleccion,
        );

        let id = seleccion.expect("debe seleccionar el botón creado");
        let scene = scene_state.lock().unwrap();
        let entidad = scene.get_entity(id).expect("el botón debe existir");
        assert_eq!(entidad.parent, Some(canvas));
        assert!(entidad.rect_transform.is_some());
        assert!(entidad.ui_button.is_some());
    }

    #[test]
    fn ejecutar_accion_canvas_crea_canvas_y_lo_elige() {
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(
            super::SceneState::default(),
        ));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = None;

        panel.ejecutar_accion(super::AccionCanvas::Canvas, &scene_state, &mut seleccion);

        let id = seleccion.expect("debe seleccionar el canvas creado");
        let scene = scene_state.lock().unwrap();
        let entidad = scene.get_entity(id).expect("el canvas debe existir");
        assert!(entidad.canvas.is_some());
        assert_eq!(panel.canvas_elegido, Some(id));
    }
}
