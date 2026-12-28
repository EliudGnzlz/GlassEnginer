use egui::{Color32, Ui};
use glass_core::EntityData;
use glass_mcp::SceneState;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy)]
pub enum EntityPreset {
    Group,
    Empty,
    Cube,
    Sphere,
    Capsule,
    Cylinder,
    Plane,
    DirectionalLight,
    PointLight,
    SpotLight,
    AreaLight,
    AudioSource,
    Camera,
    Canvas,
    UIText,
    UIButton,
    UIPanel,
    UIImage,
    UIRawImage,
    UIInputField,
    UIToggle,
    UIToggleGroup,
    UISlider,
    UIScrollbar,
    UIDropdown,
    UIGroupRow,
    UIGroupColumn,
    UIGrid,
}

impl EntityPreset {
    pub fn es_ui(&self) -> bool {
        matches!(
            self,
            EntityPreset::UIText
                | EntityPreset::UIButton
                | EntityPreset::UIPanel
                | EntityPreset::UIImage
                | EntityPreset::UIRawImage
                | EntityPreset::UIInputField
                | EntityPreset::UIToggle
                | EntityPreset::UIToggleGroup
                | EntityPreset::UISlider
                | EntityPreset::UIScrollbar
                | EntityPreset::UIDropdown
                | EntityPreset::UIGroupRow
                | EntityPreset::UIGroupColumn
                | EntityPreset::UIGrid
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    Inside,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModoSeleccion {
    Single,
    Toggle,
    Range,
}

enum HierarchyAction {
    Delete(u64),
    Duplicate(u64),
    Create(EntityPreset),
    CreateChild(u64, EntityPreset),
    MoveUp(u64),
    MoveDown(u64),
    Reparent(u64, Option<u64>),
    Group(Vec<u64>),
    ReparentarSeleccion(Vec<u64>, Option<u64>),
    InsertarRelativoSeleccion(Vec<u64>, u64, bool),
    DesempaquetarPrefab(u64),
    DesempaquetarCompletoPrefab(u64),
}

impl HierarchyPanel {
    pub fn seleccion_primaria(&self) -> Option<u64> {
        self.selected_entities.last().copied()
    }

    pub fn seleccion_contiene(&self, id: u64) -> bool {
        self.selected_entities.contains(&id)
    }

    pub fn aplicar_seleccion(&mut self, id: u64, modo: ModoSeleccion) {
        match modo {
            ModoSeleccion::Single => {
                self.selected_entities.clear();
                self.selected_entities.push(id);
                self.selected_entity = Some(id);
                self.selection_anchor = Some(id);
            }
            ModoSeleccion::Toggle => {
                // Corrección Análisis (buzon b895200): el Toggle NO mueve el
                // ancla; solo Single la fija. La secuencia clic + Ctrl+clic
                // + Mayús+clic debe dar 3, con el ancla en el clic simple.
                if let Some(pos) = self.selected_entities.iter().position(|x| *x == id) {
                    self.selected_entities.remove(pos);
                    if self.selected_entities.is_empty() {
                        self.selected_entity = None;
                    } else {
                        self.selected_entity = self.selected_entities.last().copied();
                    }
                } else {
                    self.selected_entities.push(id);
                    self.selected_entity = Some(id);
                }
            }
            ModoSeleccion::Range => {
                // El rango real se calcula en el bucle de filas, donde se conoce `flat_tree`.
                // Si se invoca sin orden visible, se comporta como selección simple.
                self.selected_entities.clear();
                self.selected_entities.push(id);
                self.selected_entity = Some(id);
            }
        }
    }

        fn aplicar_rango_visible(&mut self, ids: Vec<u64>, primaria: u64) {
        // Corrección Análisis (buzon b895200): el rango con Mayús se SUMA
        // a la selección vigente en vez de sustituirla; la primaria queda
        // al final, como antes.
        for id in ids {
            if id != primaria && !self.selected_entities.contains(&id) {
                self.selected_entities.push(id);
            }
        }
        self.selected_entities.retain(|id| *id != primaria);
        self.selected_entities.push(primaria);
        self.selected_entity = Some(primaria);
        if self.selection_anchor.is_none() {
            self.selection_anchor = self.selected_entities.first().copied();
        }
    }

    /// Calcula el rango [ancla..id] usando el orden visible guardado
    /// y aplica la selección resultante. Si alguno de los extremos no
    /// aparece en el orden guardado, cae a selección simple.
    pub fn aplicar_rango_desde_ancla(&mut self, id: u64) {
        let ancla = self.selection_anchor.unwrap_or(id);
        let inicio = self.ultimo_orden_visible.iter().position(|x| *x == ancla);
        let fin = self.ultimo_orden_visible.iter().position(|x| *x == id);
        match (inicio, fin) {
            (Some(a), Some(b)) => {
                let (desde, hasta) = if a <= b { (a, b) } else { (b, a) };
                let ids: Vec<u64> = self.ultimo_orden_visible[desde..=hasta].to_vec();
                self.aplicar_rango_visible(ids, id);
            }
            _ => self.aplicar_seleccion(id, ModoSeleccion::Single),
        }
    }

    pub fn podar_seleccion(&mut self, scene: &SceneState) {
        // Mantener la invariante: `selected_entity` siempre refleja la primaria.
        if let Some(sel) = self.selected_entity {
            if self.seleccion_primaria() != Some(sel) {
                self.selected_entities.clear();
                self.selected_entities.push(sel);
            }
        } else {
            self.selected_entities.clear();
        }

        self.selected_entities
            .retain(|id| scene.entities.iter().any(|e| e.id == *id));
        self.selected_entity = self.selected_entities.last().copied();

        if self.selected_entities.is_empty() {
            self.selection_anchor = None;
        } else if self.selection_anchor.is_none()
            || self
                .selection_anchor
                .is_some_and(|id| !scene.entities.iter().any(|e| e.id == id))
        {
            self.selection_anchor = self.selected_entity;
        }
    }

    pub fn borrar_seleccion(&mut self, scene: &mut SceneState) {
        if self.selected_entities.is_empty() {
            return;
        }

        let ids = self.selected_entities.clone();
        for id in ids {
            scene.delete_entity(id);
        }

        self.podar_seleccion(scene);
        let primera = scene.entities.first().map(|e| e.id);
        self.selected_entities = primera.into_iter().collect();
        self.selected_entity = primera;
        self.selection_anchor = primera;
    }
}


pub struct HierarchyPanel {
    pub selected_entity: Option<u64>,
    pub selected_entities: Vec<u64>,
    pub selection_anchor: Option<u64>,
    pub search_filter: String,
    pub collapsed_nodes: HashSet<u64>,
    pub dragging_entity: Option<u64>,
    /// Desplazamiento puntero−esquina de la fila al empezar el
    /// arrastre: el fantasma se dibuja con ese mismo agarre
    /// para que la fila quede PEGADA a la punta del ratón.
    pub drag_grab_offset: egui::Vec2,
    /// Ancho de la fila agarrada (el fantasma lo conserva).
    pub drag_row_width: f32,
    pub hovered_drop: Option<(u64, DropPosition)>,
    /// Fuente .blend/.fbx soltada cuyo .glb falta o está desactualizado:
    /// la app pide su conversión al vigía que corresponda y la vacía.
    pub pending_conversion: Option<std::path::PathBuf>,
    /// .glb de un asset soltado que no necesita conversión (el propio
    /// .glb o el gemelo ya al día de una fuente): la app lo carga en la
    /// caché y la vacía, como en el viewport.
    pub pending_carga: Option<std::path::PathBuf>,
    /// Señal para el docking: se acaba de crear un Canvas y toca
    /// abrir la pestaña «Canvas / UI». El layout la consume y la
    /// devuelve a false.
    pub abrir_panel_canvas: bool,
    /// Rect del panel en el último frame renderizado (contexto de
    /// Supr por clic en el docking).
        pub rect_ultimo: egui::Rect,
    /// Orden visible de entidades en el último frame (para rango Shift).
    pub ultimo_orden_visible: Vec<u64>,
}

impl Default for HierarchyPanel {
    fn default() -> Self {
        Self {
            selected_entity: Some(3), // Por defecto el objeto principal
            selected_entities: vec![3],
            selection_anchor: Some(3),
            search_filter: String::new(),
            collapsed_nodes: HashSet::new(),
            dragging_entity: None,
            drag_grab_offset: egui::Vec2::ZERO,
            drag_row_width: 0.0,
            hovered_drop: None,
            pending_conversion: None,
            pending_carga: None,
            abrir_panel_canvas: false,
                        rect_ultimo: egui::Rect::NOTHING,
            ultimo_orden_visible: vec![],
        }
    }
}

impl HierarchyPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Aplana el árbol jerárquico respetando raíces, hijos y estado colapsado.
    ///
    /// Garantía con datos corruptos (ciclos o hijos duplicados, p. ej. de
    /// una escena editada a mano): cada entidad aparece EXACTAMENTE una
    /// vez y la función siempre termina. Un ciclo alcanzable desde una
    /// raíz se corta en la primera revisita (sin la guarda, la recursión
    /// era infinita y tumbaba el editor por desbordamiento de pila), y
    /// las entidades que ninguna raíz alcanza (las de un ciclo cerrado,
    /// que no son raíz porque su padre existe) se añaden al final como
    /// raíces para que nunca queden invisibles en el panel.
    fn flatten_tree(
        entities: &[EntityData],
        by_id: &HashMap<u64, &EntityData>,
        collapsed: &HashSet<u64>,
        filter: &str,
    ) -> Vec<(u64, usize, bool)> {
        let mut out = Vec::new();
        if !filter.is_empty() {
            for e in entities {
                if e.name.to_lowercase().contains(filter) {
                    out.push((e.id, 0, !e.children.is_empty()));
                }
            }
            return out;
        }

        // Obtener todas las entidades raíz (parent == None o padre no existente).
        // Contra el mapa id->entidad construido una vez por frame: la versión
        // anterior resolvía cada padre y cada nodo con un barrido lineal de la
        // lista entera, O(N^2) por frame (a 100.000 entidades, decenas de
        // segundos por frame en el editor).
        let root_ids: Vec<u64> = entities
            .iter()
            .filter(|e| e.parent.is_none_or(|pid| !by_id.contains_key(&pid)))
            .map(|e| e.id)
            .collect();

        fn recurse(
            id: u64,
            depth: usize,
            by_id: &HashMap<u64, &EntityData>,
            collapsed: &HashSet<u64>,
            visitados: &mut HashSet<u64>,
            out: &mut Vec<(u64, usize, bool)>,
        ) {
            // Guarda de ciclos y duplicados: la segunda visita a un id
            // (por un ciclo 1->2->1 o por un hijo listado dos veces) se
            // corta aquí; sin esto, un ciclo alcanzable recursaba hasta
            // desbordar la pila y tumbar el editor.
            if !visitados.insert(id) {
                return;
            }
            let ent = match by_id.get(&id) {
                Some(e) => *e,
                None => return,
            };
            let has_children = !ent.children.is_empty();
            out.push((id, depth, has_children));

            if has_children {
                if collapsed.contains(&id) {
                    // Colapsado: los descendientes no se muestran, pero
                    // se marcan como alcanzados para que la pasada de
                    // rescate no los confunda con entidades inalcanzables
                    // y los resucite como raíces.
                    for &child_id in &ent.children {
                        marcar(child_id, by_id, visitados);
                    }
                } else {
                    for &child_id in &ent.children {
                        recurse(child_id, depth + 1, by_id, collapsed, visitados, out);
                    }
                }
            }
        }

        /// Marca una subárbol entero como alcanzado sin emitir filas
        /// (descendientes de un nodo colapsado). La misma guarda de
        /// visitados corta los ciclos.
        fn marcar(id: u64, by_id: &HashMap<u64, &EntityData>, visitados: &mut HashSet<u64>) {
            if !visitados.insert(id) {
                return;
            }
            if let Some(ent) = by_id.get(&id) {
                for &child_id in &ent.children {
                    marcar(child_id, by_id, visitados);
                }
            }
        }

        let mut visitados: HashSet<u64> = HashSet::new();
        for r in root_ids {
            recurse(r, 0, by_id, collapsed, &mut visitados, &mut out);
        }
        // Las entidades que ninguna raíz alcanzó (miembros de un ciclo
        // cerrado: su padre existe, así que no son raíz, y nadie las
        // visita) se muestran como raíces al final: invisibles nunca.
        // La guarda hace que cada una salga una sola vez.
        for e in entities {
            if !visitados.contains(&e.id) {
                recurse(e.id, 0, by_id, collapsed, &mut visitados, &mut out);
            }
        }

        out
    }

    fn render_creation_menu(ui: &mut Ui, pending_action: &mut Option<HierarchyAction>) {
        if ui.button("📁 Crear Grupo Vacío (Create Group)").clicked() {
            *pending_action = Some(HierarchyAction::Create(EntityPreset::Group));
            ui.close();
        }
        if ui.button("📦 Crear Vacío (Create Empty)").clicked() {
            *pending_action = Some(HierarchyAction::Create(EntityPreset::Empty));
            ui.close();
        }
        ui.separator();
        ui.menu_button("⬡ Objeto 3D (3D Object)", |ui| {
            if ui.button("■ Cubo (Cube)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Cube));
                ui.close();
            }
            if ui.button("● Esfera (Sphere)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Sphere));
                ui.close();
            }
            if ui.button("⬯ Cápsula (Capsule)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Capsule));
                ui.close();
            }
            if ui.button("⬒ Cilindro (Cylinder)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Cylinder));
                ui.close();
            }
            if ui.button("▬ Plano / Suelo (Plane)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Plane));
                ui.close();
            }
        });
        ui.menu_button("☼ Luces (Light)", |ui| {
            if ui.button("☼ Luz Direccional (Directional Light)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::DirectionalLight));
                ui.close();
            }
            if ui.button("✦ Luz Puntual (Point Light)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::PointLight));
                ui.close();
            }
            if ui.button("⎚ Luz de Foco (Spot Light)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::SpotLight));
                ui.close();
            }
            if ui.button("▭ Luz de Área (Area Light)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::AreaLight));
                ui.close();
            }
        });
        ui.menu_button("♫ Audio", |ui| {
            if ui.button("♫ Audio Source").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::AudioSource));
                ui.close();
            }
        });
        if ui.button("🎥 Cámara (Camera)").clicked() {
            *pending_action = Some(HierarchyAction::Create(EntityPreset::Camera));
            ui.close();
        }
        ui.menu_button("🖼 UI", |ui| {
            if ui.button("🖼 Canvas").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::Canvas));
                ui.close();
            }
            if ui.button("🔤 Texto (TMP / Text)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIText));
                ui.close();
            }
            if ui.button("🔘 Botón (Button)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIButton));
                ui.close();
            }
            if ui.button("⬜ Panel").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIPanel));
                ui.close();
            }
            if ui.button("🖼 Imagen").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIImage));
                ui.close();
            }
            if ui.button("🖼 Imagen cruda (RawImage)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIRawImage));
                ui.close();
            }
            if ui.button("⌨ Campo de texto (InputField)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIInputField));
                ui.close();
            }
            if ui.button("☑ Interruptor (Toggle)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIToggle));
                ui.close();
            }
            if ui.button("☑ Grupo de interruptores (ToggleGroup)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIToggleGroup));
                ui.close();
            }
            if ui.button("▭ Deslizador (Slider)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UISlider));
                ui.close();
            }
            if ui.button("▭ Barra de desplazamiento (Scrollbar)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIScrollbar));
                ui.close();
            }
            if ui.button("▾ Desplegable (Dropdown)").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIDropdown));
                ui.close();
            }
            if ui.button("↔ Panel con fila").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIGroupRow));
                ui.close();
            }
            if ui.button("↕ Panel con columna").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIGroupColumn));
                ui.close();
            }
            if ui.button("▦ Panel con rejilla").clicked() {
                *pending_action = Some(HierarchyAction::Create(EntityPreset::UIGrid));
                ui.close();
            }
        });
    }

    pub fn render(&mut self, ui: &mut Ui, scene_state: &Arc<Mutex<SceneState>>) {
        let mut scene = match scene_state.lock() {
            Ok(s) => s,
            Err(_) => return,
        };

        let mut pending_action: Option<HierarchyAction> = None;
        let mouse_pos = ui.input(|i| i.pointer.hover_pos());
        // Rect del panel para detectar el soltado de assets del panel Proyecto.
        let panel_rect = ui.max_rect();
        self.rect_ultimo = panel_rect;
        let is_pointer_released = ui.input(|i| i.pointer.any_released());

        // La tecla Supr ya no se comprueba aquí: es un comando
        // global del marco del editor (docking), para que borre
        // la selección única sea cual sea el panel con el foco.

        // Barra superior estilo Unity
        ui.horizontal(|ui| {
            ui.heading("Hierarchy");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("+ Create ▾", |ui| {
                    Self::render_creation_menu(ui, &mut pending_action);
                });

                                if !self.selected_entities.is_empty()
                    && ui.button("📁 Group").on_hover_text("Agrupar objetos seleccionados en un nuevo padre").clicked()
                {
                    pending_action = Some(HierarchyAction::Group(self.selected_entities.clone()));
                }
            });
        });

        // Barra de búsqueda rápida
        ui.horizontal(|ui| {
            ui.label("🔍");
            ui.text_edit_singleline(&mut self.search_filter);
            if !self.search_filter.is_empty() && ui.small_button("✖").clicked() {
                self.search_filter.clear();
            }
        });

        ui.separator();

        let search_term = self.search_filter.trim().to_lowercase();
        let mut current_frame_drop: Option<(u64, DropPosition)> = None;

        // Mapa id->entidad del frame: todas las resoluciones de la
        // Jerarquía (aplanado, filas y fantasma de arrastre) van contra
        // él en vez de barrer la lista por nodo (era O(N^2) por frame).
        let by_id: HashMap<u64, &EntityData> =
            scene.entities.iter().map(|e| (e.id, e)).collect();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let flat_tree = Self::flatten_tree(&scene.entities, &by_id, &self.collapsed_nodes, &search_term);
                self.ultimo_orden_visible = flat_tree.iter().map(|(id, _, _)| *id).collect();
                self.podar_seleccion(&scene);

                for (flat_index, (entity_id, depth, has_children)) in flat_tree.iter().cloned().enumerate() {
                    let entity = match by_id.get(&entity_id) {
                        Some(e) => *e,
                        None => continue,
                    };

                    let is_selected = self.seleccion_contiene(entity.id);
                    let is_collapsed = self.collapsed_nodes.contains(&entity.id);

                    // Iconos simples y minimalistas estilo Unity
                    let icon = if !entity.children.is_empty() && entity.mesh.is_none() {
                        "📁"
                    } else if entity.components.iter().any(|c| c == "Camera") {
                        "🎥"
                    } else if entity.components.iter().any(|c| c == "Light") {
                        "☼"
                    } else if entity.components.iter().any(|c| c == "MeshRenderer") {
                        "⬡"
                    } else if entity.components.iter().any(|c| c == "AudioSource") {
                        "♫"
                    } else {
                        "▣"
                    };

                    // Fila completa interactiva con soporte para clic y arrastre (Drag & Drop)
                    let row_height = 22.0;
                    let full_width = ui.available_width();
                    let (row_rect, row_resp) = ui.allocate_exact_size(
                        egui::vec2(full_width, row_height),
                        egui::Sense::click_and_drag(),
                    );

                    // Inicio del arrastre de la fila
                    if row_resp.drag_started() {
                        if !self.seleccion_contiene(entity.id) {
                            self.aplicar_seleccion(entity.id, ModoSeleccion::Single);
                        }
                        self.dragging_entity = Some(entity.id);
                        if let Some(mp) = mouse_pos {
                            self.drag_grab_offset = mp - row_rect.min;
                        }
                        self.drag_row_width = row_rect.width();
                    }

                    // Detección de zona de soltado (Drop Target) cuando se arrastra sobre esta fila
                    if let Some(drag_id) = self.dragging_entity {
                        if drag_id != entity.id && row_resp.hovered() {
                            if let Some(mp) = mouse_pos {
                                let rel_y = (mp.y - row_rect.top()) / row_rect.height();
                                let drop_pos = if rel_y < 0.28 {
                                    DropPosition::Before
                                } else if rel_y > 0.72 {
                                    DropPosition::After
                                } else {
                                    DropPosition::Inside
                                };
                                current_frame_drop = Some((entity.id, drop_pos));
                            }
                        }
                    }

                    if ui.is_rect_visible(row_rect) {
                        let bg = if is_selected {
                            ui.visuals().selection.bg_fill
                        } else if row_resp.hovered() && self.dragging_entity.is_none() {
                            ui.visuals().widgets.hovered.bg_fill
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(row_rect, 2.0, bg);

                        // Si esta fila es el objetivo activo de Drag & Drop, renderizar feedback visual estilo Unity
                        if let Some((target_id, dpos)) = current_frame_drop {
                            if target_id == entity.id {
                                match dpos {
                                    DropPosition::Before => {
                                        let y = row_rect.top();
                                        ui.painter().line_segment(
                                            [egui::pos2(row_rect.left(), y), egui::pos2(row_rect.right(), y)],
                                            egui::Stroke::new(2.5, Color32::from_rgb(0, 160, 255)),
                                        );
                                        ui.painter().circle_filled(
                                            egui::pos2(row_rect.left() + 4.0, y),
                                            3.5,
                                            Color32::from_rgb(0, 160, 255),
                                        );
                                    }
                                    DropPosition::After => {
                                        let y = row_rect.bottom();
                                        ui.painter().line_segment(
                                            [egui::pos2(row_rect.left(), y), egui::pos2(row_rect.right(), y)],
                                            egui::Stroke::new(2.5, Color32::from_rgb(0, 160, 255)),
                                        );
                                        ui.painter().circle_filled(
                                            egui::pos2(row_rect.left() + 4.0, y),
                                            3.5,
                                            Color32::from_rgb(0, 160, 255),
                                        );
                                    }
                                    DropPosition::Inside => {
                                        ui.painter().rect(
                                            row_rect,
                                            2.0,
                                            Color32::from_rgba_unmultiplied(0, 140, 255, 35),
                                            egui::Stroke::new(1.5, Color32::from_rgb(0, 160, 255)),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                }
                            }
                        }

                        let text_color = if is_selected {
                            ui.visuals().selection.stroke.color
                        } else {
                            ui.visuals().text_color()
                        };

                        // Vínculo de prefab (Fase C): la raíz se pinta en
                        // azul vivo y los descendientes vinculados en un
                        // azul más tenue, como el cubo azul de Unity. Si
                        // la fila está seleccionada manda la selección.
                        let text_color = if is_selected {
                            text_color
                        } else if entity.prefab_source.is_some() {
                            Color32::from_rgb(110, 175, 255)
                        } else if entity.prefab_local_id.is_some() {
                            Color32::from_rgb(95, 135, 195)
                        } else {
                            text_color
                        };

                        // La fila que se está arrastrando queda
                        // atenuada en su sitio (el «original» se
                        // ve en el fantasma que sigue al ratón).
                        let text_color = if self.dragging_entity == Some(entity.id) {
                            text_color.gamma_multiply(0.4)
                        } else {
                            text_color
                        };

                        // Indentación según profundidad en la jerarquía
                        let indent_x = (depth as f32) * 16.0;

                        // Triángulo desplegar/colapsar
                        let mut content_x = row_rect.left() + 6.0 + indent_x;
                        if has_children {
                            let arrow_rect = egui::Rect::from_min_size(
                                egui::pos2(content_x, row_rect.top() + 2.0),
                                egui::vec2(14.0, 18.0),
                            );
                            let arrow_resp = ui.interact(
                                arrow_rect,
                                ui.id().with(entity.id).with("arrow"),
                                egui::Sense::click(),
                            );
                            let arrow_text = if is_collapsed { "▶" } else { "▼" };
                            ui.painter().text(
                                arrow_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                arrow_text,
                                egui::FontId::proportional(10.0),
                                if arrow_resp.hovered() { Color32::WHITE } else { Color32::GRAY },
                            );
                            if arrow_resp.clicked() {
                                if is_collapsed {
                                    self.collapsed_nodes.remove(&entity.id);
                                } else {
                                    self.collapsed_nodes.insert(entity.id);
                                }
                            }
                            content_x += 16.0;
                        } else {
                            content_x += 16.0;
                        }

                        // Etiqueta simple y limpia: icono y nombre del GameObject
                        let label_text = format!("{} {}", icon, entity.name);
                        let text_pos = egui::pos2(content_x, row_rect.center().y);
                        ui.painter().text(
                            text_pos,
                            egui::Align2::LEFT_CENTER,
                            &label_text,
                            egui::FontId::proportional(13.0),
                            text_color,
                        );
                    }

                                        // Clic en la fila: Single, Toggle con Ctrl/Cmd o Range con Shift.
                    if row_resp.clicked() {
                        let command = ui.input(|i| i.modifiers.command);
                        let shift = ui.input(|i| i.modifiers.shift);
                        if shift {
                            let ancla = self.selection_anchor.unwrap_or(entity.id);
                            let ancla_idx = flat_tree
                                .iter()
                                .position(|(id, _, _)| *id == ancla)
                                .unwrap_or(flat_index);
                            let (desde, hasta) = if ancla_idx <= flat_index {
                                (ancla_idx, flat_index)
                            } else {
                                (flat_index, ancla_idx)
                            };
                            let ids: Vec<u64> = flat_tree[desde..=hasta]
                                .iter()
                                .map(|(id, _, _)| *id)
                                .collect();
                            self.aplicar_rango_visible(ids, entity.id);
                        } else if command {
                            self.aplicar_seleccion(entity.id, ModoSeleccion::Toggle);
                        } else {
                            self.aplicar_seleccion(entity.id, ModoSeleccion::Single);
                        }
                    }

                    // Clic derecho abre el menú contextual
                    row_resp.context_menu(|ui| {
                        ui.label(egui::RichText::new(&entity.name).strong());
                        ui.separator();

                        if ui.button("▲ Mover Arriba").clicked() {
                            pending_action = Some(HierarchyAction::MoveUp(entity.id));
                            ui.close();
                        }
                        if ui.button("▼ Mover Abajo").clicked() {
                            pending_action = Some(HierarchyAction::MoveDown(entity.id));
                            ui.close();
                        }
                        ui.separator();

                                                if ui.button("📁 Agrupar Selección").clicked() {
                            let ids = if self.selected_entities.is_empty() {
                                vec![entity.id]
                            } else {
                                self.selected_entities.clone()
                            };
                            pending_action = Some(HierarchyAction::Group(ids));
                            ui.close();
                        }

                        if ui.button("➕ Crear Hijo Vacío").clicked() {
                            pending_action = Some(HierarchyAction::CreateChild(entity.id, EntityPreset::Empty));
                            ui.close();
                        }

                        if entity.parent.is_some()
                            && ui.button("⛓ Desemparentar (Mover a Raíz)").clicked() {
                                pending_action = Some(HierarchyAction::Reparent(entity.id, None));
                                ui.close();
                            }

                        // Submenú para emparentar con otro objeto
                        let candidate_parents: Vec<(u64, String)> = scene.entities
                            .iter()
                            .filter(|e| e.id != entity.id && !scene.is_descendant_of(e.id, entity.id))
                            .map(|e| (e.id, e.name.clone()))
                            .collect();

                        if !candidate_parents.is_empty() {
                            ui.menu_button("🔗 Emparentar con... ▾", |ui| {
                                for (pid, pname) in candidate_parents {
                                    if ui.button(pname.to_string()).clicked() {
                                        pending_action = Some(HierarchyAction::Reparent(entity.id, Some(pid)));
                                        ui.close();
                                    }
                                }
                            });
                        }

                        ui.separator();
                        if ui.button("📋 Duplicar").clicked() {
                            pending_action = Some(HierarchyAction::Duplicate(entity.id));
                            ui.close();
                        }
                        if entity.prefab_source.is_some() {
                            ui.separator();
                            if ui.button("📦 Desempaquetar Prefab").clicked() {
                                pending_action = Some(HierarchyAction::DesempaquetarPrefab(entity.id));
                                ui.close();
                            }
                            if ui.button("📦 Desempaquetar Completo").clicked() {
                                pending_action = Some(HierarchyAction::DesempaquetarCompletoPrefab(entity.id));
                                ui.close();
                            }
                        }
                        if ui.button("🗑 Eliminar").clicked() {
                            pending_action = Some(HierarchyAction::Delete(entity.id));
                            ui.close();
                        }
                        ui.separator();
                        ui.label("➕ Añadir:");
                        Self::render_creation_menu(ui, &mut pending_action);
                    });
                }

                // Espacio vacío restante del ScrollArea: arrastrar aquí desemparenta a la raíz.
                // El destino de soltado tiene una altura MÍNIMA (C6): cuando el árbol
                // llena el panel, `remaining.y` cae a ~9 px y el guardián `> 10.0`
                // dejaba de asignar el rectángulo, así que soltar en el fondo no
                // hacía nada aunque hubiera una franja visible (verificado en el
                // físico C6-3: dos soltados a y 536/540 sin efecto con el árbol
                // lleno, y el mismo gesto funciona con la franja amplia).
                // Asignar al menos 28 px alarga un poco el contenido desplazable;
                // la franja visible sigue siendo la zona de soltado a raíz.
                let remaining = ui.available_size();
                let alto_zona = remaining.y.max(28.0);
                {
                    let (_empty_rect, bg_resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), alto_zona),
                        egui::Sense::click_and_drag(),
                    );

                    // Si soltamos el arrastre en el fondo vacío, desemparentar el objeto a la raíz
                    if is_pointer_released && bg_resp.hovered() {
                        if let Some(drag_id) = self.dragging_entity.take() {
                            let ids = if self.seleccion_contiene(drag_id) && !self.selected_entities.is_empty() {
                                self.selected_entities.clone()
                            } else {
                                vec![drag_id]
                            };
                            pending_action = Some(HierarchyAction::ReparentarSeleccion(ids, None));
                        }
                    }

                    bg_resp.context_menu(|ui| {
                        // La primera fila es la acción (criterio Unity:
                        // «Create Empty» abre el menú contextual de la
                        // jerarquía). Antes era un `ui.label` con pinta
                        // de ítem: al clicarlo el menú se cerraba sin
                        // crear nada (defecto reportado el 2026-11-18).
                        if ui.button("➕ Crear GameObject Vacío (Create Empty)").clicked() {
                            pending_action = Some(HierarchyAction::Create(EntityPreset::Empty));
                            ui.close();
                        }
                        ui.separator();
                        Self::render_creation_menu(ui, &mut pending_action);
                    });
                }
            });

        // Si se estaba arrastrando un objeto, gestionar el cursor y soltado
        if self.dragging_entity.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);

            // Dibujar el fantasma de la fila arrastrada PEGADO al
            // punto de agarre del ratón, en la capa superior del
            // contexto: el painter de panel recortaba el fantasma
            // al salir del panel y el desplazamiento fijo lo
            // «despegaba» de la punta del cursor (queja del
            // usuario el 2026-11-06).
            if let Some(drag_id) = self.dragging_entity {
                if let Some(mp) = mouse_pos {
                    if let Some(drag_ent) = by_id.get(&drag_id) {
                        let painter = ui.ctx().layer_painter(egui::LayerId::new(
                            egui::Order::Foreground,
                            egui::Id::new("fantasma_jerarquia"),
                        ));
                        let ghost_rect = egui::Rect::from_min_size(
                            mp - self.drag_grab_offset,
                            egui::vec2(self.drag_row_width.max(80.0), 22.0),
                        );
                        let sel = ui.visuals().selection.bg_fill;
                        painter.rect_filled(
                            ghost_rect,
                            2.0,
                            Color32::from_rgba_unmultiplied(sel.r(), sel.g(), sel.b(), 225),
                        );
                        painter.rect_stroke(
                            ghost_rect,
                            2.0,
                            egui::Stroke::new(1.0, Color32::from_rgb(0, 160, 255)),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            ghost_rect.min + egui::vec2(10.0, 11.0),
                            egui::Align2::LEFT_CENTER,
                            format!("▣ {}", drag_ent.name),
                            egui::FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                    }
                }
            }

            // Al soltar el botón del ratón, aplicar la acción de Drag & Drop.
            // Si la arrastrada está en la selección, se mueve el conjunto entero;
            // el destino no puede ser una de las seleccionadas ni descendiente
            // de ninguna de ellas (si lo es, el soltado no hace nada).
            if is_pointer_released {
                if let Some(drag_id) = self.dragging_entity.take() {
                    if let Some((target_id, dpos)) = current_frame_drop {
                        let ids = if self.seleccion_contiene(drag_id) && !self.selected_entities.is_empty() {
                            self.selected_entities.clone()
                        } else {
                            vec![drag_id]
                        };
                        let destino_valido = !ids.contains(&target_id)
                            && ids.iter().all(|sel| !scene.is_descendant_of(target_id, *sel));
                        if destino_valido {
                            match dpos {
                                DropPosition::Inside => {
                                    pending_action = Some(HierarchyAction::ReparentarSeleccion(ids, Some(target_id)));
                                }
                                DropPosition::Before => {
                                    pending_action = Some(HierarchyAction::InsertarRelativoSeleccion(ids, target_id, true));
                                }
                                DropPosition::After => {
                                    pending_action = Some(HierarchyAction::InsertarRelativoSeleccion(ids, target_id, false));
                                }
                            }
                        }
                    } else if let Some(mp) = mouse_pos {
                        // Sin fila de destino: soltar dentro del panel (fuera de
                        // las filas) desemparenta a raíz. Es el respaldo de la
                        // zona vacía del ScrollArea: con el árbol lleno, esa zona
                        // queda recortada por el viewport del ScrollArea y su
                        // `hovered()` no se dispara aunque el puntero esté sobre
                        // la franja visible (C6-3). El rectángulo del panel se
                        // ensancha 10 px por abajo: su borde inferior (y≈530)
                        // coincide con el borde de la última fila, así que sin el
                        // ensanche no quedaba ni un píxel soltado (medido con
                        // [C6-DBG]); el ensanche cubre el separador del dock, no
                        // la tira de pestañas inferiores. Se excluye la
                        // cabecera/búsqueda (y <= 140) para no desemparentar al
                        // soltar sobre los controles.
                        let mut zona_raiz = self.rect_ultimo;
                        zona_raiz.max.y += 10.0;
                        if mp.y > 140.0 && zona_raiz.contains(mp) {
                            let ids = if self.seleccion_contiene(drag_id) && !self.selected_entities.is_empty() {
                                self.selected_entities.clone()
                            } else {
                                vec![drag_id]
                            };
                            pending_action = Some(HierarchyAction::ReparentarSeleccion(ids, None));
                        }
                    }
                }
            }
        }

        // Ejecución limpia de acciones sin colisiones de préstamos mutables
        if let Some(action) = pending_action {
            match action {
                HierarchyAction::MoveUp(id) => {
                    scene.move_entity_up(id);
                }
                HierarchyAction::MoveDown(id) => {
                    scene.move_entity_down(id);
                }
                HierarchyAction::Reparent(child_id, new_parent) => {
                    scene.reparent(child_id, new_parent);
                }
                HierarchyAction::ReparentarSeleccion(ids, nuevo_padre) => {
                    for id in ids {
                        scene.reparent(id, nuevo_padre);
                    }
                }
                HierarchyAction::InsertarRelativoSeleccion(ids, objetivo, antes) => {
                    for id in ids {
                        scene.insert_relative(id, objetivo, antes);
                    }
                }
                                HierarchyAction::Group(ids) => {
                    if !ids.is_empty() {
                        let gid = scene.group_entities(&ids, "GameObject Group");
                        self.selected_entities = vec![gid];
                        self.selected_entity = Some(gid);
                        self.selection_anchor = Some(gid);
                    }
                }
                HierarchyAction::CreateChild(parent_id, preset) => {
                    let new_id = Self::instantiate_preset(&mut scene, preset);
                    let padre = padre_para_crear_ui(&mut scene, &preset, Some(parent_id));
                    if let Some(p) = padre {
                        scene.reparent(new_id, Some(p));
                    } else {
                        scene.reparent(new_id, Some(parent_id));
                    }
                    self.nota_creacion(preset, new_id);
                }
                                HierarchyAction::Delete(id) => {
                    let ids = if self.selected_entities.is_empty() {
                        vec![id]
                    } else {
                        self.selected_entities.clone()
                    };
                    for borrar in ids {
                        scene.delete_entity(borrar);
                    }
                    self.podar_seleccion(&scene);
                    let primera = scene.entities.first().map(|e| e.id);
                    self.selected_entities = primera.into_iter().collect();
                    self.selected_entity = primera;
                    self.selection_anchor = primera;
                }
                                HierarchyAction::Duplicate(id) => {
                    // Duplicar como Unity (Ctrl+D): subárbol completo
                    // con todos los componentes, nombre «(1)»,
                    // hermano justo tras el original y selección en
                    // los clones. Si el objeto del menú no está en la
                    // selección, se duplica solo él; si está, toda la
                    // selección.
                    let ids = if self.selected_entities.contains(&id) {
                        self.selected_entities.clone()
                    } else {
                        vec![id]
                    };
                    let nuevas = crate::portapapeles::duplicar(&mut scene, &ids);
                    if !nuevas.is_empty() {
                        self.selected_entities = nuevas;
                        self.selected_entity = self.selected_entities.last().copied();
                        self.selection_anchor = self.selected_entity;
                    }
                }
                HierarchyAction::Create(preset) => {
                    let new_id = Self::instantiate_preset(&mut scene, preset);
                    if let Some(p) =
                        padre_para_crear_ui(&mut scene, &preset, self.selected_entity)
                    {
                        scene.reparent(new_id, Some(p));
                    }
                    self.nota_creacion(preset, new_id);
                }
                HierarchyAction::DesempaquetarPrefab(id) => {
                    if let Err(e) = scene.desempaquetar_instancia(id) {
                        log::warn!("[Prefabs] {e}");
                    }
                }
                HierarchyAction::DesempaquetarCompletoPrefab(id) => {
                    if let Err(e) = scene.desempaquetar_instancia_completa(id) {
                        log::warn!("[Prefabs] {e}");
                    }
                }
            }
        }

        // El arrastre interno de filas no lleva carga ArrastreAsset; soltar un
        // modelo/prefab sobre el panel lo instancia en el origen.
        let arrastre_asset =
            egui::DragAndDrop::payload::<super::project::ArrastreAsset>(ui.ctx());
        if let (Some(mp), Some(payload)) = (mouse_pos, arrastre_asset) {
            // Solo instanciables: un .physmat.json arrastrado va al campo
            // Material del Inspector, no a la jerarquía (E4).
            let nombre_payload = payload
                .ruta
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if panel_rect.contains(mp) && super::project::es_instanciable(nombre_payload, false) {
                ui.painter().rect_stroke(
                    panel_rect,
                    0.0,
                    egui::Stroke::new(2.0, Color32::from_rgb(80, 200, 120)),
                    egui::StrokeKind::Inside,
                );
                if is_pointer_released {
                    let ruta = payload.ruta.clone();
                    let _ = egui::DragAndDrop::take_payload::<super::project::ArrastreAsset>(
                        ui.ctx(),
                    );
                    match super::project::instanciar_asset(&mut scene, &ruta, [0.0, 0.0, 0.0]) {
                        Ok(id) => {
                            self.selected_entity = Some(id);
                            // Como en el viewport: si el .glb no está al
                            // día, se pide la conversión y el modelo real
                            // sustituye al cubo de respaldo al llegar.
                            if glass_renderer::watcher::necesita_conversion(&ruta) {
                                self.pending_conversion = Some(ruta.clone());
                            } else {
                                // Sin conversión pendiente: carga
                                // directa del .glb, como en el viewport.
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
                                "Asset '{}' instanciado como entidad {} en el origen",
                                ruta.display(),
                                id
                            );
                        }
                        Err(e) => {
                            log::warn!("No se pudo instanciar '{}': {e}", ruta.display());
                        }
                    }
                }
            }
        }
    }

    /// Tras crear una entidad desde el menú: queda seleccionada y,
    /// si es un Canvas, se señala al docking que abra su pestaña.
    fn nota_creacion(&mut self, preset: EntityPreset, new_id: u64) {
        self.selected_entity = Some(new_id);
        if matches!(preset, EntityPreset::Canvas) {
            self.abrir_panel_canvas = true;
        }
    }

    pub fn instantiate_preset(scene: &mut SceneState, preset: EntityPreset) -> u64 {
        match preset {
            EntityPreset::Group => {
                scene.create_entity("GameObject Group".into(), vec!["Transform".into()])
            }
            EntityPreset::Empty => {
                scene.create_entity("GameObject".into(), vec!["Transform".into()])
            }
            EntityPreset::Cube => {
                let id = scene.create_entity(
                    "Cube".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "Collider".into(),
                    ],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 2.0, 0.0];
                    if let Some(m) = &mut ent.mesh {
                        m.color = [0.2, 0.7, 1.0];
                    }
                }
                id
            }
            EntityPreset::Sphere => {
                let id = scene.create_entity(
                    "Sphere".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "Collider".into(),
                    ],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 2.0, 0.0];
                    if let Some(m) = &mut ent.mesh {
                        // La primitiva integrada (antes este preset
                        // dibujaba el cubo). Con el nombre puesto, la
                        // reconstrucción de física infiere Ball de la
                        // escala: collider acorde a la forma.
                        m.model = "sphere".into();
                        m.color = [0.9, 0.4, 0.2];
                    }
                }
                id
            }
            EntityPreset::Capsule => {
                let id = scene.create_entity(
                    "Capsule".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "Collider".into(),
                    ],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 2.0, 0.0];
                    ent.transform.scale = [1.0, 2.0, 1.0];
                    if let Some(m) = &mut ent.mesh {
                        // Primitiva integrada; la escala [1,2,1] de
                        // siempre sobre la malla de alto 2 la deja en
                        // 4 m y la física infiere la cápsula acorde.
                        m.model = "capsule".into();
                        m.color = [0.3, 0.8, 0.4];
                    }
                }
                id
            }
            EntityPreset::Cylinder => {
                let id = scene.create_entity(
                    "Cylinder".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "Collider".into(),
                    ],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 2.0, 0.0];
                    ent.transform.scale = [1.0, 2.0, 1.0];
                    if let Some(m) = &mut ent.mesh {
                        // Primitiva integrada; la escala [1,2,1] de
                        // siempre sobre la malla de alto 2 la deja en
                        // 4 m y la física infiere el cilindro acorde.
                        m.model = "cylinder".into();
                        m.color = [0.8, 0.8, 0.2];
                    }
                }
                id
            }
            EntityPreset::Plane => {
                let id = scene.create_entity(
                    "Plane".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "StaticCollider".into(),
                    ],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 0.0, 0.0];
                    // La malla "plane" es la primitiva integrada: rejilla
                    // 1×1 subdividida (sin grosor que escalar en Y, así
                    // que la escala Y queda en 1 y un desplazamiento de
                    // vértices futuro no se encoge). Huella de suelo
                    // 10×10 m como antes. El collider sigue a esta
                    // escala: su tamaño guardado es local y la
                    // resolución lo multiplica por la escala mundial.
                    ent.transform.scale = [10.0, 1.0, 10.0];
                    if let Some(m) = &mut ent.mesh {
                        m.model = "plane".into();
                        m.color = [0.5, 0.5, 0.5];
                    }
                    // Física: EntityData::new no crea PhysicsData sin
                    // "RigidBody" en los componentes, así que el
                    // StaticCollider del preset quedaba sin cuerpo: el
                    // suelo no colisionaba con nada. Se materializa
                    // aquí, estático. Los tamaños del collider son
                    // LOCALES (la resolución los escala por la escala
                    // mundial, semántica de Unity): para la huella
                    // 10×10 con escala [10,1,10], el tamaño local es
                    // [0,5, 0,5, 0,5]. El collider explícito va
                    // desplazado −0,5 en Y (local; la escala Y es 1)
                    // para que su cara superior quede en y = 0,
                    // la superficie visible del plano: sin el
                    // desplazamiento la caja quedaría centrada en el
                    // origen y los objetos reposarían flotando 0,5 m
                    // por encima del suelo.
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
                            ..Default::default()
                        }],
                        ..Default::default()
                    });
                }
                id
            }
            EntityPreset::DirectionalLight => {
                let id = scene.create_entity(
                    "Directional Light".into(),
                    vec!["Transform".into(), "Light".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 10.0, 0.0];
                    // Signos migrados al unificar la convención de luz/cámara
                    // con la matriz de mundo: [-45, 30] produce hoy la misma
                    // dirección de sol que [45, -30] producía antes.
                    ent.transform.set_rotation_euler([-45.0, 30.0, 0.0]);
                }
                id
            }
            EntityPreset::PointLight => {
                let id = scene.create_entity(
                    "Point Light".into(),
                    vec!["Transform".into(), "Light".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 3.0, 0.0];
                    // El tipo hay que fijarlo: la entidad nace con
                    // LightData::default(), que es Directional.
                    if let Some(l) = ent.light.as_mut() {
                        l.light_type = "Point".into();
                    }
                }
                id
            }
            EntityPreset::SpotLight => {
                let id = scene.create_entity(
                    "Spot Light".into(),
                    vec!["Transform".into(), "Light".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 3.0, 0.0];
                    // El cono apunta a su forward (−Z); inclinado 45°
                    // hacia abajo ilumina el suelo frente a él.
                    ent.transform.set_rotation_euler([-45.0, 0.0, 0.0]);
                    if let Some(l) = ent.light.as_mut() {
                        l.light_type = "Spot".into();
                    }
                }
                id
            }
            EntityPreset::AreaLight => {
                let id = scene.create_entity(
                    "Area Light".into(),
                    vec!["Transform".into(), "Light".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 3.0, 0.0];
                    // El rectángulo emite por su forward (−Z); inclinado
                    // 45° hacia abajo, como el foco.
                    ent.transform.set_rotation_euler([-45.0, 0.0, 0.0]);
                    if let Some(l) = ent.light.as_mut() {
                        l.light_type = "Area".into();
                    }
                }
                id
            }
            EntityPreset::AudioSource => {
                let id = scene.create_entity(
                    "Audio Source".into(),
                    vec!["Transform".into(), "AudioSource".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 1.0, 0.0];
                }
                id
            }
            EntityPreset::Camera => {
                let id = scene.create_entity(
                    "Camera".into(),
                    vec!["Transform".into(), "Camera".into()],
                );
                if let Some(ent) = scene.get_entity_mut(id) {
                    ent.transform.position = [0.0, 2.0, -5.0];
                }
                id
            }
            // Los presets UI viven en glass_core (create_ui_preset, M4
            // del frente MCP UI): el editor y glass_ui_create usan los
            // mismos valores. Aquí solo se delega; el reparent lo hace
            // el llamador (CreateChild / panel Canvas).
            EntityPreset::Canvas => scene.create_ui_preset(glass_core::UiPreset::Canvas, None),
            EntityPreset::UIText => scene.create_ui_preset(glass_core::UiPreset::Texto, None),
            EntityPreset::UIButton => scene.create_ui_preset(glass_core::UiPreset::Boton, None),
            EntityPreset::UIPanel => scene.create_ui_preset(glass_core::UiPreset::Panel, None),
            EntityPreset::UIGroupRow => {
                scene.create_ui_preset(glass_core::UiPreset::GrupoFila, None)
            }
            EntityPreset::UIGroupColumn => {
                scene.create_ui_preset(glass_core::UiPreset::GrupoColumna, None)
            }
            EntityPreset::UIGrid => scene.create_ui_preset(glass_core::UiPreset::Rejilla, None),
            EntityPreset::UIImage => scene.create_ui_preset(glass_core::UiPreset::Imagen, None),
            EntityPreset::UIRawImage => scene.create_ui_preset(glass_core::UiPreset::RawImage, None),
            EntityPreset::UIInputField => {
                scene.create_ui_preset(glass_core::UiPreset::InputField, None)
            }
            EntityPreset::UIToggle => {
                scene.create_ui_preset(glass_core::UiPreset::Toggle, None)
            }
            EntityPreset::UIToggleGroup => {
                scene.create_ui_preset(glass_core::UiPreset::ToggleGroup, None)
            }
            EntityPreset::UISlider => {
                scene.create_ui_preset(glass_core::UiPreset::Slider, None)
            }
            EntityPreset::UIScrollbar => {
                scene.create_ui_preset(glass_core::UiPreset::Scrollbar, None)
            }
            EntityPreset::UIDropdown => {
                scene.create_ui_preset(glass_core::UiPreset::Dropdown, None)
            }
        }
    }
}

/// Padre para crear un elemento UI desde el menú de la jerarquía.
/// Regla única (`canvas_ui::resolver_padre_ui`, orden 2026-12-16):
/// con un Canvas activo el elemento va a ese Canvas siempre (anidado
/// bajo el contexto solo si el contexto está dentro de él); solo sin
/// ningún Canvas se crea uno (World bajo el contexto 3D, u overlay
/// en la raíz sin contexto). Preset no UI: None (raíz o contexto, como
/// decida el llamador).
fn padre_para_crear_ui(
    scene: &mut SceneState,
    preset: &EntityPreset,
    contexto: Option<u64>,
) -> Option<u64> {
    if !preset.es_ui() {
        return None;
    }
    Some(super::canvas_ui::resolver_padre_ui(scene, contexto, None))
}

#[cfg(test)]
mod preset_physics_tests {
    #[test]
    fn padre_para_crear_ui_crea_world_bajo_cubo() {
        let mut scene = glass_core::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let canvas =
            super::padre_para_crear_ui(&mut scene, &super::EntityPreset::UIText, Some(cubo))
                .expect("canvas world");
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
    fn padre_para_crear_ui_respeta_canvas_existente() {
        let mut scene = glass_core::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let texto = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::UIText,
        );
        assert!(scene.reparent(texto, Some(canvas)));

        let padre = super::padre_para_crear_ui(
            &mut scene,
            &super::EntityPreset::UIText,
            Some(texto),
        );
        assert_eq!(padre, Some(texto));
        let canvases = scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count();
        assert_eq!(canvases, 1);
    }

    #[test]
    fn padre_para_crear_ui_sin_contexto_crea_overlay_y_no_ui_es_none() {
        let mut scene = glass_core::SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        // Preset no UI: sin padre UI.
        assert_eq!(
            super::padre_para_crear_ui(&mut scene, &super::EntityPreset::Cube, Some(cubo)),
            None
        );
        // UI sin contexto y sin ningún Canvas: se crea el overlay.
        let padre =
            super::padre_para_crear_ui(&mut scene, &super::EntityPreset::UIText, None)
                .expect("canvas overlay creado");
        let ent = scene.get_entity(padre).unwrap();
        assert!(ent.canvas.is_some());
        assert_eq!(ent.parent, None);
    }

    #[test]
    fn padre_para_crear_ui_con_overlay_y_contexto_3d_va_al_overlay() {
        // Foto 2026-12-16: con Canvas overlay activo, crear UI con un
        // objeto 3D de contexto no crea un World bajo el objeto.
        let mut scene = glass_core::SceneState::default();
        let canvas = super::HierarchyPanel::instantiate_preset(
            &mut scene,
            super::EntityPreset::Canvas,
        );
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let padre = super::padre_para_crear_ui(
            &mut scene,
            &super::EntityPreset::UIText,
            Some(cubo),
        );
        assert_eq!(padre, Some(canvas));
        let canvases = scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count();
        assert_eq!(canvases, 1);
    }
    use super::*;

    #[test]
    fn primitiva_nueva_nace_solo_con_collider() {
        // Corrección de D3m3tr10 (2026-11-19): como en Unity, la
        // primitiva nace con Collider y SIN Rigidbody (estática); el
        // Rigidbody se añade a mano.
        let mut scene = glass_core::SceneState::default();
        let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::Cube);
        let ent = scene.get_entity(id).expect("la primitiva existe");
        assert!(!ent.components.iter().any(|c| c == "RigidBody"));
        assert!(ent.components.iter().any(|c| c == "Collider"));
        let phys = ent.physics.as_ref().expect("la primitiva trae física (collider)");
        assert!(!phys.has_rigidbody);
        assert!(phys.has_collider);
        assert_eq!(phys.body_type, "Static");
    }

    #[test]
    fn crear_canvas_levanta_la_senal_del_panel() {
        let mut panel = HierarchyPanel::default();
        panel.nota_creacion(EntityPreset::Canvas, 42);
        assert_eq!(panel.selected_entity, Some(42));
        assert!(panel.abrir_panel_canvas);
    }

    #[test]
    fn preset_panel_nace_visible_y_centrado() {
        let mut scene = glass_core::SceneState::default();
        let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIPanel);
        let ent = scene.get_entity(id).expect("la entidad existe");
        let img = ent.ui_image.as_ref().expect("trae Image");
        // C7 (defecto 5): visible por el tinte blanco, no por un
        // background-color en el style_extra (que pisaba el Tinte).
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);
        let rt = ent.rect_transform.as_ref().expect("trae RectTransform");
        assert_eq!(rt.size_delta, [200.0, 200.0]);
        assert_eq!(rt.anchor_min, [0.5, 0.5]);
        assert_eq!(rt.anchor_max, [0.5, 0.5]);
        assert_eq!(rt.pivot, [0.5, 0.5]);
    }

    #[test]
    fn preset_imagen_nace_con_sprite_vacio() {
        let mut scene = glass_core::SceneState::default();
        let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIImage);
        let ent = scene.get_entity(id).expect("la entidad existe");
        let img = ent.ui_image.as_ref().expect("trae Image");
        assert!(img.sprite.is_empty());
        assert_eq!(
            ent.rect_transform.as_ref().unwrap().size_delta,
            [200.0, 200.0]
        );
    }

    #[test]
    fn preset_input_field_nace_con_texto_oscuro() {
        let mut scene = glass_core::SceneState::default();
        let id = HierarchyPanel::instantiate_preset(&mut scene, EntityPreset::UIInputField);
        let ent = scene.get_entity(id).expect("la entidad existe");
        let campo = ent.ui_input_field.as_ref().expect("trae InputField");
        assert_eq!(campo.placeholder, "Escribe aquí...");
        assert_eq!(campo.color, [0.1, 0.1, 0.1, 1.0]);
        assert!(ent.ui_image.is_some());
        assert_eq!(
            ent.rect_transform.as_ref().unwrap().size_delta,
            [200.0, 40.0]
        );
    }

    #[test]
    fn crear_otra_cosa_no_levanta_la_senal() {
        let mut panel = HierarchyPanel::default();
        panel.nota_creacion(EntityPreset::Cube, 7);
        assert_eq!(panel.selected_entity, Some(7));
        assert!(!panel.abrir_panel_canvas);
    }


    #[test]
    fn single_deja_seleccion_unica() {
        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(7, ModoSeleccion::Single);
        assert_eq!(panel.selected_entities, vec![7]);
        assert_eq!(panel.selected_entity, Some(7));
        assert_eq!(panel.seleccion_primaria(), Some(7));
        assert_eq!(panel.selection_anchor, Some(7));
    }

    #[test]
    fn toggle_agrega_y_quita() {
        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(1, ModoSeleccion::Single);
        panel.aplicar_seleccion(2, ModoSeleccion::Toggle);
        assert_eq!(panel.selected_entities, vec![1, 2]);
        assert_eq!(panel.selected_entity, Some(2));

        panel.aplicar_seleccion(1, ModoSeleccion::Toggle);
        assert_eq!(panel.selected_entities, vec![2]);
        assert_eq!(panel.selected_entity, Some(2));

        panel.aplicar_seleccion(2, ModoSeleccion::Toggle);
        assert!(panel.selected_entities.is_empty());
        assert_eq!(panel.selected_entity, None);
        // El ancla NO se mueve con el Toggle: queda en el clic simple (1).
        assert_eq!(panel.selection_anchor, Some(1));
    }

    #[test]
    fn toggle_no_mueve_el_ancla() {
        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(1, ModoSeleccion::Single);
        panel.aplicar_seleccion(2, ModoSeleccion::Toggle);
        assert_eq!(panel.selection_anchor, Some(1));
        panel.aplicar_seleccion(1, ModoSeleccion::Toggle);
        assert_eq!(panel.selection_anchor, Some(1));
    }

    #[test]
    fn secuencia_d6_clic_ctrl_mayus_da_tres() {
        // D6 (corrección Análisis, buzon b895200): clic + Ctrl+clic +
        // Mayús+clic selecciona 3, con el ancla en el clic simple.
        let mut panel = HierarchyPanel {
            ultimo_orden_visible: vec![1, 2, 3],
            ..Default::default()
        };
        panel.aplicar_seleccion(1, ModoSeleccion::Single);
        panel.aplicar_seleccion(2, ModoSeleccion::Toggle);
        panel.aplicar_rango_desde_ancla(3);
        assert_eq!(panel.selected_entities, vec![1, 2, 3]);
        assert_eq!(panel.selected_entity, Some(3));
        assert_eq!(panel.selection_anchor, Some(1));
    }

    #[test]
    fn rango_visible_se_suma_sin_duplicar() {
        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(10, ModoSeleccion::Single);
        panel.aplicar_seleccion(20, ModoSeleccion::Toggle);
        panel.aplicar_rango_visible(vec![20, 30, 40], 40);
        assert_eq!(panel.selected_entities, vec![10, 20, 30, 40]);
        assert_eq!(panel.selected_entity, Some(40));
        assert_eq!(panel.selection_anchor, Some(10));
    }

    #[test]
    fn range_cubre_intervalo_en_orden_visible() {
        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(10, ModoSeleccion::Single);
        panel.aplicar_rango_visible(vec![10, 20, 30], 30);
        assert_eq!(panel.selected_entities, vec![10, 20, 30]);
        assert_eq!(panel.selected_entity, Some(30));
        assert_eq!(panel.selection_anchor, Some(10));
    }

    #[test]
    fn borrar_poda_la_seleccion() {
        let mut scene = glass_core::SceneState::default();
        let a = scene.create_entity("A".to_string(), Vec::new());
        let b = scene.create_entity("B".to_string(), Vec::new());

        let mut panel = HierarchyPanel::default();
        panel.aplicar_seleccion(a, ModoSeleccion::Single);
        panel.aplicar_seleccion(b, ModoSeleccion::Toggle);

        scene.delete_entity(a);
        panel.podar_seleccion(&scene);

        assert_eq!(panel.selected_entities, vec![b]);
        assert_eq!(panel.selected_entity, Some(b));
    }

    #[test]
    fn rango_desde_ancla_normal() {
        let mut panel = HierarchyPanel {
            ultimo_orden_visible: vec![10, 11, 12, 13],
            selection_anchor: Some(11),
            // Sin selección previa: el Default trae [3] y el rango se suma.
            selected_entities: vec![],
            selected_entity: None,
            ..Default::default()
        };
        panel.aplicar_rango_desde_ancla(13);
        // Primaria 13 al final, rango completo [11, 12, 13]
        assert_eq!(panel.selected_entities, vec![11, 12, 13]);
        assert_eq!(panel.selected_entity, Some(13));
    }

    #[test]
    fn rango_desde_ancla_ausente() {
        let mut panel = HierarchyPanel {
            ultimo_orden_visible: vec![10, 11, 12, 13],
            selection_anchor: Some(99), // no existe en el orden
            ..Default::default()
        };
        panel.aplicar_rango_desde_ancla(12);
        // Cae a selección simple
        assert_eq!(panel.selected_entities, vec![12]);
        assert_eq!(panel.selected_entity, Some(12));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entidad(id: u64, nombre: &str, parent: Option<u64>, children: Vec<u64>) -> EntityData {
        let mut e = EntityData::new(id, nombre.to_string(), vec!["Transform".to_string()]);
        e.parent = parent;
        e.children = children;
        e
    }

    fn mapa(entities: &[EntityData]) -> HashMap<u64, &EntityData> {
        entities.iter().map(|e| (e.id, e)).collect()
    }

    #[test]
    fn flatten_respeta_orden_profundidad_y_colapsados() {
        // Bosque: 1 -> [2, 3], 2 -> [4]; 5 con padre inexistente (raíz
    // huérfana); 6 raíz simple.
        let entities = vec![
            entidad(1, "A", None, vec![2, 3]),
            entidad(2, "B", Some(1), vec![4]),
            entidad(3, "C", Some(1), vec![]),
            entidad(4, "D", Some(2), vec![]),
            entidad(5, "E", Some(999), vec![]),
            entidad(6, "F", None, vec![]),
        ];
        let by_id = mapa(&entities);
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "");
        assert_eq!(
            flat,
            vec![
                (1, 0, true),
                (2, 1, true),
                (4, 2, false),
                (3, 1, false),
                (5, 0, false),
                (6, 0, false),
            ]
        );

        let mut collapsed = HashSet::new();
        collapsed.insert(1);
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &collapsed, "");
        assert_eq!(flat, vec![(1, 0, true), (5, 0, false), (6, 0, false)]);

        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "d");
        assert_eq!(flat, vec![(4, 0, false)]);
    }

    #[test]
    fn flatten_con_ciclo_alcanzable_termina_y_no_duplica() {
        // Datos corruptos: 1 -> [2], 2 -> [1, 3]. Sin la guarda de
        // visitados esto era recursión infinita (pila desbordada y
        // editor caído); ahora el ciclo se corta en la revisita y cada
        // entidad sale exactamente una vez.
        let entities = vec![
            entidad(1, "A", None, vec![2]),
            entidad(2, "B", Some(1), vec![1, 3]),
            entidad(3, "C", Some(2), vec![]),
        ];
        let by_id = mapa(&entities);
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "");
        assert_eq!(flat, vec![(1, 0, true), (2, 1, true), (3, 2, false)]);
    }

    #[test]
    fn flatten_con_ciclo_cerrado_muestra_sus_miembros() {
        // 7 <-> 8: el padre de cada uno existe, así que ninguno es raíz
        // y ninguna raíz los alcanza; sin la pasada final quedaban
        // invisibles en el panel para siempre.
        let entities = vec![
            entidad(1, "A", None, vec![]),
            entidad(7, "G", Some(8), vec![8]),
            entidad(8, "H", Some(7), vec![7]),
        ];
        let by_id = mapa(&entities);
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "");
        assert_eq!(flat, vec![(1, 0, false), (7, 0, true), (8, 1, true)]);
    }

    #[test]
    fn flatten_con_hijo_duplicado_lo_muestra_una_vez() {
        let entities = vec![
            entidad(1, "A", None, vec![2, 2]),
            entidad(2, "B", Some(1), vec![]),
        ];
        let by_id = mapa(&entities);
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "");
        assert_eq!(flat, vec![(1, 0, true), (2, 1, false)]);
    }

    #[test]
    fn flatten_de_50k_entidades_no_es_cuadratico() {
        // Regresión del defecto de la escalera de esferas: con el barrido
        // lineal por nodo esto tardaba decenas de segundos; contra el
        // mapa debe ser inmediato incluso en debug.
        let mut entities = Vec::new();
        for r in 0..10_000u64 {
            let base = r * 5 + 1;
            let hijos: Vec<u64> = (1..=4).map(|i| base + i).collect();
            entities.push(entidad(base, "raiz", None, hijos.clone()));
            for h in hijos {
                entities.push(entidad(h, "hijo", Some(base), vec![]));
            }
        }
        assert_eq!(entities.len(), 50_000);
        let by_id = mapa(&entities);
        let t = std::time::Instant::now();
        let flat = HierarchyPanel::flatten_tree(&entities, &by_id, &HashSet::new(), "");
        assert_eq!(flat.len(), 50_000);
        assert!(
            t.elapsed() < std::time::Duration::from_secs(10),
            "flatten_tree tardó {:?} con 50.000 entidades",
            t.elapsed()
        );
    }
}
