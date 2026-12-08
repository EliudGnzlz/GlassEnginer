//! Panel «Canvas / UI»: edita el Canvas activo y sus elementos de UI sin pasar por el Inspector.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use egui::{DragValue, Ui};
use glass_core::scene::{SceneState, MODO_CAMERA, MODO_OVERLAY, MODO_WORLD};

use super::hierarchy::{EntityPreset, HierarchyPanel};

/// Radio de las esquinas de los botones de creación (P1.5): 8 px sobre
/// botones de 36×36 (~22 % del lado), claramente redondeado sin parecer
/// píldora. Constante compartida por la estantería y la ventana «Canvas»
/// para que ambos sitios no puedan divergir; la skin global (2 px) no se
/// toca.
const RADIO_BOTON_CREACION: egui::CornerRadius = egui::CornerRadius::same(8);

/// Acción pedida durante el dibujo; se ejecuta después, con un lock nuevo.
enum AccionCanvas {
    Canvas,
    Texto { padre: u64 },
    Boton { padre: u64 },
    Panel { padre: u64 },
    Imagen { padre: u64 },
    InputField { padre: u64 },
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

    pub fn render(
        &mut self,
        ui: &mut Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
        canvas_sin_set: &std::collections::HashSet<u64>,
    ) {
        let mut accion: Option<AccionCanvas> = None;

        {
            let Ok(mut scene) = scene_state.lock() else {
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
                    "Esta escena no tiene ningún Canvas. Crea uno para empezar a construir la interfaz.",
                );
                if ui.button("➕ Crear Canvas").clicked() {
                    accion = Some(AccionCanvas::Canvas);
                }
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

                // Cabecera y ajustes del canvas.
                if let Some(entity) = scene.get_entity_mut(activo) {
                    let id = entity.id;
                    ui.heading(format!("🖼 {}", entity.name));
                    ui.label(format!("ID: {}", id));

                    if let Some(canvas) = entity.canvas.as_mut() {
                        ui.horizontal(|ui| {
                            ui.label("Modo de Render:");
                            egui::ComboBox::from_id_salt(format!("canvas_panel_render_mode_{}", id))
                                .selected_text(&canvas.render_mode)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut canvas.render_mode,
                                        MODO_OVERLAY.into(),
                                        "Screen Space - Overlay",
                                    );
                                    ui.selectable_value(
                                        &mut canvas.render_mode,
                                        MODO_CAMERA.into(),
                                        "Screen Space - Camera",
                                    );
                                    ui.selectable_value(
                                        &mut canvas.render_mode,
                                        MODO_WORLD.into(),
                                        "World Space",
                                    );
                                });
                        });
                        // P4 (V7): orden de dibujo entre canvases
                        // (D7): a mayor sorting_order, más encima.
                        // A igualdad de orden manda la distancia a
                        // la cámara (Camera/World); a igualdad de
                        // distancia, el
                        // orden de la jerarquía. El coplanar se rompe
                        // por orden, no por geometría.
                        ui.horizontal(|ui| {
                            ui.label("Orden:");
                            ui.add(DragValue::new(&mut canvas.sorting_order))
                                .on_hover_text("A igualdad de orden manda la distancia a la cámara (Camera/World); a igualdad de distancia, el orden de la jerarquía. El coplanar se rompe por orden, no por geometría.");
                        });
                        if canvas_sin_set.contains(&id) {
                            ui.label(
                                egui::RichText::new(
                                    "⚠ Sin set de canvas libre o RT no creada: no se pinta.",
                                )
                                .color(egui::Color32::YELLOW),
                            );
                        }
                        // P3 (V7): Q11 retiró — World ya pinta como
                        // quad en la vista de juego. Ningún modo
                        // muestra ya el aviso de «sin efecto».
                        // P3c (peces: Opus3-M1): el aviso D8 también
                        // va en este panel — sin él, un usuario con
                        // solo el panel Canvas vería los campos en
                        // gris sin explicación (antes el comentario
                        // decía «ver aviso en el Inspector»).
                        if canvas.render_mode == MODO_WORLD {
                            ui.label(
                                egui::RichText::new(
                                    "⚠ En World Space el tamaño lo fija el rect (size_delta) y la escala del Transform; la Resolución de referencia no afecta al tamaño en el mundo.",
                                )
                                .color(egui::Color32::YELLOW),
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.label("Resolución Ref:");
                            let en_world = canvas.render_mode == MODO_WORLD;
                            ui.add_enabled(
                                !en_world,
                                DragValue::new(&mut canvas.reference_resolution[0]).prefix("W: "),
                            );
                            ui.add_enabled(
                                !en_world,
                                DragValue::new(&mut canvas.reference_resolution[1]).prefix("H: "),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Match W/H:");
                            ui.add(egui::Slider::new(&mut canvas.match_width_or_height, 0.0..=1.0));
                        });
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
                    ui.label("(sin elementos: añade el primero desde la estantería 🧰 Herramientas UI)");
                } else {
                    for (id, profundidad, nombre) in &elementos {
                        let texto = format!("{}{}", "  ".repeat(*profundidad), nombre);
                        if ui.selectable_label(*seleccion == Some(*id), texto).clicked() {
                            *seleccion = Some(*id);
                        }
                    }
                }

                // Padre de los nuevos elementos: la selección si está dentro del canvas activo.

            }
        }

        // Ejecutar la acción pedida con un lock breve.
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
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
            AccionCanvas::Texto { padre } => {
                let padre = padre_para_elemento_ui(&mut scene, *seleccion, padre);
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIText);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
            AccionCanvas::Boton { padre } => {
                let padre = padre_para_elemento_ui(&mut scene, *seleccion, padre);
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIButton);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
            AccionCanvas::Panel { padre } => {
                let padre = padre_para_elemento_ui(&mut scene, *seleccion, padre);
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIPanel);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
            AccionCanvas::Imagen { padre } => {
                let padre = padre_para_elemento_ui(&mut scene, *seleccion, padre);
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIImage);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
            AccionCanvas::InputField { padre } => {
                let padre = padre_para_elemento_ui(&mut scene, *seleccion, padre);
                let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIInputField);
                let _ = scene.reparent(id, Some(padre));
                *seleccion = Some(id);
            }
        }
    }

    pub fn render_shelf(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        ui.heading("🧰 Herramientas UI");

        let (activo, nombre, seleccion_sin_canvas) = {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            let activo = canvas_activo(&scene, *seleccion, self.canvas_elegido);
            let nombre = activo
                .and_then(|id| scene.get_entity(id))
                .map(|entidad| entidad.name.clone())
                .unwrap_or_default();
            let seleccion_sin_canvas = match *seleccion {
                Some(sel)
                    if scene.get_entity(sel).is_some()
                        && scene.canvas_ancestro_de(sel).is_none() =>
                {
                    Some(sel)
                }
                _ => None,
            };
            (activo, nombre, seleccion_sin_canvas)
        };

        if activo.is_none() && seleccion_sin_canvas.is_none() {
            ui.label("Sin Canvas: crea uno para empezar.");
            let crear = ui
                .add_sized([36.0, 36.0], egui::Button::new("➕").corner_radius(RADIO_BOTON_CREACION))
                .on_hover_text("Crear Canvas: crea un Canvas nuevo para empezar la interfaz")
                .clicked();
            for boton in botones_estanteria() {
                let _ = ui
                    .add_enabled(
                        false,
                        egui::Button::new(boton.glifo)
                            .corner_radius(RADIO_BOTON_CREACION)
                            .min_size(egui::vec2(36.0, 36.0)),
                    )
                    .on_hover_text(format!(
                        "{} (crea primero un Canvas)",
                        boton.tooltip
                    ));
            }
            if crear {
                self.ejecutar_accion(AccionCanvas::Canvas, scene_state, seleccion);
            }
            return;
        }

        if activo.is_some() {
            ui.label(nombre);
        } else {
            ui.label("Sin Canvas: se creará uno World bajo la selección.");
        }

        let mut accion = None;
        {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            for boton in botones_estanteria() {
                let tooltip = match activo {
                    Some(_) => boton.tooltip.to_owned(),
                    None => format!(
                        "{} (creará un Canvas World bajo la selección)",
                        boton.tooltip
                    ),
                };
                if ui
                    .add_sized([36.0, 36.0], egui::Button::new(boton.glifo).corner_radius(RADIO_BOTON_CREACION))
                    .on_hover_text(tooltip)
                    .clicked()
                {
                    let padre = match seleccion_sin_canvas {
                        Some(sel) => sel,
                        None => match activo {
                            Some(a) => padre_para_nuevo(&scene, *seleccion, a),
                            None => continue,
                        },
                    };
                    accion = Some(match boton.preset {
                        EntityPreset::UIText => AccionCanvas::Texto { padre },
                        EntityPreset::UIButton => AccionCanvas::Boton { padre },
                        EntityPreset::UIPanel => AccionCanvas::Panel { padre },
                        EntityPreset::UIImage => AccionCanvas::Imagen { padre },
                        EntityPreset::UIInputField => AccionCanvas::InputField { padre },
                        _ => continue,
                    });
                }
            }
        }
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }

    /// Columna vertical de botones de creación para la ventana
    /// «Canvas» (P1.6): los 5 de la estantería (Texto, Botón, Panel,
    /// Imagen, InputField), como la estantería y dentro de la ventana
    /// — ya no la fila de 4 en la barra (P1-4). Misma maquinaria y
    /// mismo padre que la estantería. En la ventana el Canvas activo
    /// siempre existe (la ventana retorna antes si no hay Overlay),
    /// así que los botones van siempre habilitados. Se pinta en la
    /// `ui` que recibe, que la ventana prepara en vertical.
    /// Columna de herramientas UI para la vista Escena en modo Canvas
    /// (punto de campo 2026-12-08): los mismos 5 botones de creación
    /// de la estantería (Texto, Botón, Panel, Imagen, InputField) con
    /// la misma maquinaria y el mismo padre. Sin Canvas, el ➕ crea uno
    /// y los 5 van deshabilitados, como en la estantería.
    pub fn render_herramientas_ui_columna(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
    ) {
        let (activo, seleccion_sin_canvas) = {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            let activo = canvas_activo(&scene, *seleccion, self.canvas_elegido);
            let seleccion_sin_canvas = match *seleccion {
                Some(sel)
                    if scene.get_entity(sel).is_some()
                        && scene.canvas_ancestro_de(sel).is_none() =>
                {
                    Some(sel)
                }
                _ => None,
            };
            (activo, seleccion_sin_canvas)
        };

        if activo.is_none() {
            if ui
                .add_sized(
                    [36.0, 36.0],
                    egui::Button::new("➕").corner_radius(RADIO_BOTON_CREACION),
                )
                .on_hover_text("Crear Canvas: crea un Canvas nuevo para empezar la interfaz")
                .clicked()
            {
                self.ejecutar_accion(AccionCanvas::Canvas, scene_state, seleccion);
            }
            for boton in botones_estanteria() {
                let _ = ui
                    .add_enabled(
                        false,
                        egui::Button::new(boton.glifo)
                            .corner_radius(RADIO_BOTON_CREACION)
                            .min_size(egui::vec2(36.0, 36.0)),
                    )
                    .on_hover_text(format!(
                        "{} (crea primero un Canvas)",
                        boton.tooltip
                    ));
            }
            return;
        }

        let mut accion = None;
        {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            for boton in botones_estanteria() {
                if ui
                    .add_sized(
                        [36.0, 36.0],
                        egui::Button::new(boton.glifo)
                            .corner_radius(RADIO_BOTON_CREACION),
                    )
                    .on_hover_text(boton.tooltip)
                    .clicked()
                {
                    let padre = match seleccion_sin_canvas {
                        Some(sel) => sel,
                        None => match activo {
                            Some(a) => padre_para_nuevo(&scene, *seleccion, a),
                            None => continue,
                        },
                    };
                    accion = Some(match boton.preset {
                        EntityPreset::UIText => AccionCanvas::Texto { padre },
                        EntityPreset::UIButton => AccionCanvas::Boton { padre },
                        EntityPreset::UIPanel => AccionCanvas::Panel { padre },
                        EntityPreset::UIImage => AccionCanvas::Imagen { padre },
                        EntityPreset::UIInputField => AccionCanvas::InputField { padre },
                        _ => continue,
                    });
                }
            }
        }
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }

    pub fn render_columna_creacion(
        &mut self,
        ui: &mut egui::Ui,
        scene_state: &Arc<Mutex<SceneState>>,
        seleccion: &mut Option<u64>,
        activo: u64,
    ) {
        let mut accion = None;
        {
            let Ok(scene) = scene_state.lock() else {
                return;
            };
            for boton in botones_estanteria() {
                if ui
                    .add_sized([36.0, 36.0], egui::Button::new(boton.glifo).corner_radius(RADIO_BOTON_CREACION))
                    .on_hover_text(boton.tooltip)
                    .clicked()
                {
                    let padre = padre_para_nuevo(&scene, *seleccion, activo);
                    accion = Some(match boton.preset {
                        EntityPreset::UIText => AccionCanvas::Texto { padre },
                        EntityPreset::UIButton => AccionCanvas::Boton { padre },
                        EntityPreset::UIPanel => AccionCanvas::Panel { padre },
                        EntityPreset::UIImage => AccionCanvas::Imagen { padre },
                        EntityPreset::UIInputField => AccionCanvas::InputField { padre },
                        _ => continue,
                    });
                }
            }
        }
        if let Some(accion) = accion {
            self.ejecutar_accion(accion, scene_state, seleccion);
        }
    }
}

fn padre_para_nuevo(scene: &SceneState, seleccion: Option<u64>, activo: u64) -> u64 {
    match seleccion {
        Some(sel) if es_igual_o_descendiente(scene, sel, activo) => sel,
        _ => activo,
    }
}

/// Padre efectivo de un elemento UI nuevo (H5): si la selección no está
/// dentro de ningún Canvas, el elemento nace bajo un Canvas World hijo de
/// la selección (automatismo, creado por `canvas_para_elemento_ui`); si lo
/// está, o no hay selección, vale el padre sugerido por el llamador.
fn padre_para_elemento_ui(
    scene: &mut SceneState,
    seleccion: Option<u64>,
    padre_sugerido: u64,
) -> u64 {
    match seleccion {
        Some(sel) if scene.canvas_ancestro_de(sel).is_none() => {
            scene.canvas_para_elemento_ui(sel).unwrap_or(padre_sugerido)
        }
        _ => padre_sugerido,
    }
}

/// La estantería puede crear elementos si hay un Canvas activo o si la
/// selección es una entidad existente sin ancestro Canvas (el automatismo
/// H5 crea el World bajo ella). Sin canvas y sin selección 3D, no.
pub fn puede_crear_elemento_ui(
    scene: &SceneState,
    seleccion: Option<u64>,
    canvas_activo: Option<u64>,
) -> bool {
    if canvas_activo.is_some() {
        return true;
    }
    match seleccion {
        Some(sel) => {
            scene.get_entity(sel).is_some() && scene.canvas_ancestro_de(sel).is_none()
        }
        None => false,
    }
}

pub struct BotonEstanteria {
    pub glifo: &'static str,
    pub tooltip: &'static str,
    pub preset: EntityPreset,
}

fn botones_estanteria() -> [BotonEstanteria; 5] {
    [
        BotonEstanteria {
            glifo: "T",
            tooltip: "Texto (TMP): añade un texto al Canvas activo",
            preset: EntityPreset::UIText,
        },
        BotonEstanteria {
            glifo: "🔘",
            tooltip: "Botón: añade un botón interactivo al Canvas activo",
            preset: EntityPreset::UIButton,
        },
        BotonEstanteria {
            glifo: "▭",
            tooltip: "Panel: añade un panel contenedor al Canvas activo",
            preset: EntityPreset::UIPanel,
        },
        BotonEstanteria {
            glifo: "🖼",
            tooltip: "Imagen: añade una imagen (Sprite) al Canvas activo",
            preset: EntityPreset::UIImage,
        },
        BotonEstanteria {
            glifo: "⌨",
            tooltip: "InputField: añade un campo de entrada de texto al Canvas activo",
            preset: EntityPreset::UIInputField,
        },
    ]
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
    #[test]
    fn padre_para_elemento_ui_crea_world_bajo_seleccion_3d() {
        let mut scene = super::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let canvas = super::padre_para_elemento_ui(&mut scene, Some(cubo), 9999);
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
    fn padre_para_elemento_ui_respeta_canvas_activo() {
        let mut scene = super::SceneState::default();
        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        let texto =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::UIText);
        assert!(scene.reparent(texto, Some(canvas)));

        let padre = super::padre_para_elemento_ui(&mut scene, Some(texto), texto);
        assert_eq!(padre, texto);
        assert_eq!(scene.canvas_ancestro_de(texto), Some(canvas));

        let canvases = scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count();
        assert_eq!(canvases, 1);
    }

    #[test]
    fn puede_crear_elemento_ui_casos() {
        let mut scene = super::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        assert!(super::puede_crear_elemento_ui(&scene, Some(cubo), None));
        assert!(!super::puede_crear_elemento_ui(&scene, None, None));
        assert!(!super::puede_crear_elemento_ui(
            &scene,
            Some(9999),
            None
        ));

        let canvas =
            super::HierarchyPanel::instantiate_preset(&mut scene, super::EntityPreset::Canvas);
        assert!(super::puede_crear_elemento_ui(
            &scene,
            None,
            Some(canvas)
        ));
    }

    #[test]
    fn ejecutar_accion_texto_con_seleccion_3d_crea_canvas_world() {
        let mut scene = super::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let mut panel = super::CanvasPanel::new();
        let mut seleccion = Some(cubo);

        panel.ejecutar_accion(
            super::AccionCanvas::Texto { padre: cubo },
            &scene_state,
            &mut seleccion,
        );

        let texto = seleccion.expect("texto seleccionado");
        let scene = scene_state.lock().unwrap();
        let ent_texto = scene.get_entity(texto).unwrap();
        let canvas = ent_texto.parent.expect("canvas padre");
        let ent_canvas = scene.get_entity(canvas).unwrap();
        assert_eq!(ent_texto.parent, Some(canvas));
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
    fn padre_para_nuevo_seleccion_dentro_del_canvas() {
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
            super::padre_para_nuevo(&scene, Some(texto), canvas),
            texto
        );
    }

    #[test]
    fn padre_para_nuevo_seleccion_fuera_cae_al_canvas() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let suelta = scene.create_entity("Suelta".into(), Vec::new());
        assert_eq!(
            super::padre_para_nuevo(&scene, Some(suelta), canvas),
            canvas
        );
    }

    #[test]
    fn padre_para_nuevo_sin_seleccion_es_el_canvas() {
        let mut scene = super::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        assert_eq!(super::padre_para_nuevo(&scene, None, canvas), canvas);
    }

    #[test]
    fn botones_estanteria_cinco_con_glifos_y_tooltips() {
        let botones = super::botones_estanteria();
        assert_eq!(botones.len(), 5);

        let mut glifos = std::collections::HashSet::new();
        let mut tooltips = std::collections::HashSet::new();
        for boton in &botones {
            assert!(!boton.glifo.is_empty());
            assert!(!boton.tooltip.is_empty());
            assert!(glifos.insert(boton.glifo));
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
            super::AccionCanvas::Texto { padre: canvas },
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
            super::AccionCanvas::Boton { padre: canvas },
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
