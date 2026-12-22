//! Migración del formato de UI anterior a la fase (versión 0) al
//! actual (versión 2), en memoria, idempotente. La conversión corre
//! en el cargador (editor y runtime); la copia de seguridad en disco
//! solo la escribe el editor, una sola vez, con
//! `escribir_copia_pre_ui`.
//!
//! Versión 2 = SIGNO X (.84): la X guardada sigue la convención de
//! Unity (positiva apunta abajo). Al cargar una escena con versión < 2
//! se niega la X de cada entidad; con la fórmula nueva, el cuaternión
//! resultante es idéntico al viejo, así que nada cambia de aspecto.

use std::path::{Path, PathBuf};

use glass_core::scene::{EntityData, MODO_CAMERA, MODO_OVERLAY, MODO_WORLD};

#[derive(Debug, Clone, Default)]
pub struct InformeMigracion {
    pub aplicada: bool,
    pub avisos: Vec<String>,
    pub entidades_creadas: usize,
}

pub fn necesita_migracion(version: u32) -> bool {
    version < glass_core::scene::UI_SCHEMA_VERSION_ACTUAL
}

fn es_modo_render_valido(modo: &str) -> bool {
    matches!(modo, MODO_OVERLAY | MODO_CAMERA | MODO_WORLD)
}

pub fn migrar_entidades(
    entities: &mut Vec<EntityData>,
    siguiente_id: &mut u64,
) -> InformeMigracion {
    let mut informe = InformeMigracion::default();

    // 1. Corregir modos de render inválidos.
    for entidad in entities.iter_mut() {
        let nombre = entidad.name.clone();

        if let Some(canvas) = entidad.canvas.as_mut() {
            if !es_modo_render_valido(canvas.render_mode.as_str()) {
                let anterior = canvas.render_mode.clone();
                canvas.render_mode = MODO_OVERLAY.to_string();
                informe.aplicada = true;
                informe.avisos.push(format!(
                    "Entidad '{nombre}': modo de render '{anterior}' no válido; se corrige a ScreenSpaceOverlay"
                ));
            }
        }
    }

    // 1b. Validar los campos nuevos de Canvas (P2): la cámara debe
    // existir y tener componente cámara; la distancia debe ser finita
    // y positiva. Lo inválido vuelve a su default (None) con aviso.
    // La lista de cámaras se toma antes del bucle: la migración no
    // crea ni borra cámaras, así que no cambia durante la pasada.
    let ids_con_camara: std::collections::HashSet<u64> = entities
        .iter()
        .filter(|e| e.camera.is_some())
        .map(|e| e.id)
        .collect();
    for entidad in entities.iter_mut() {
        let nombre = entidad.name.clone();
        if let Some(canvas) = entidad.canvas.as_mut() {
            if let Some(id_camara) = canvas.camera {
                if !ids_con_camara.contains(&id_camara) {
                    canvas.camera = None;
                    informe.aplicada = true;
                    informe.avisos.push(format!(
                        "Entidad '{nombre}': cámara {id_camara} no existe o no tiene componente cámara; se usa la cámara de la vista"
                    ));
                }
            }
            if let Some(d) = canvas.plane_distance {
                if !d.is_finite() || d <= 0.0 {
                    canvas.plane_distance = None;
                    informe.aplicada = true;
                    informe.avisos.push(format!(
                        "Entidad '{nombre}': plane_distance {d} no válido; se usa la distancia derivada"
                    ));
                }
            }
        }
    }

    // 2. Separar imagen y texto que conviven en una misma entidad.
    // Primero recogemos los índices para no modificar el Vec mientras lo iteramos.
    // Toggle (Controles UI 7): su pintor maneja Imagen+Texto en un solo
    // nodo (caja + marca + etiqueta); separarlos dejaría al padre sin
    // etiqueta y crearía un Toggle fantasma hijo (con el mismo grupo)
    // que participa en la exclusividad y pinta su propia caja en otra
    // posición (su rect clonado se interpreta relativo al padre).
    // Dropdown (Controles UI 10): lo mismo (fondo + caption + flecha
    // en un solo nodo); separarlo dejaría al padre sin caption y al
    // hijo «(Texto)» sin Dropdown.
    let mut indices_a_separar = Vec::new();
    for (indice, entidad) in entities.iter().enumerate() {
        if entidad.ui_image.is_some()
            && entidad.ui_text.is_some()
            && entidad.ui_toggle.is_none()
            && entidad.ui_dropdown.is_none()
        {
            indices_a_separar.push(indice);
        }
    }

    let mut nuevas_entidades = Vec::with_capacity(indices_a_separar.len());

    for indice in indices_a_separar {
        let id_nuevo = *siguiente_id;
        *siguiente_id += 1;

        let padre_id = entities[indice].id;
        let padre_nombre = entities[indice].name.clone();

        let mut hija = entities[indice].clone();
        hija.id = id_nuevo;
        hija.name = format!("{padre_nombre} (Texto)");
        hija.parent = Some(padre_id);
        hija.children.clear();
        hija.ui_image = None;
        hija.ui_button = None;
        hija.ui_drag = None;
        hija.canvas = None;
        hija.layout_group = None;
        // Shadow/Outline (Controles UI 11): el efecto es del padre
        // (sobre su imagen); si el hijo lo heredara, el texto
        // llevaría la misma sombra duplicada. El padre lo conserva.
        hija.ui_shadow = None;
        hija.ui_outline = None;
        // Mask (Controles UI 12): la máscara es del padre (recorta a
        // sus descendientes, incluido el hijo); si el hijo la heredara,
        // el texto se recortaría a su propio rect además del de la
        // máscara. El padre la conserva.
        hija.ui_mask = None;
        hija.ui_scroll_rect = None;

        {
            let padre = &mut entities[indice];
            padre.ui_text = None;
            if !padre.children.contains(&id_nuevo) {
                padre.children.push(id_nuevo);
            }
        }

        nuevas_entidades.push(hija);
        informe.entidades_creadas += 1;
        informe.aplicada = true;
        informe
            .avisos
            .push(format!("Entidad '{padre_nombre}': se separa el texto en una entidad hija"));
    }

    entities.extend(nuevas_entidades);

    informe
}

pub fn ruta_copia_pre_ui(ruta_escena: &Path) -> PathBuf {
    let mut s = ruta_escena.as_os_str().to_owned();
    s.push(".pre-ui.bak");
    PathBuf::from(s)
}

pub fn escribir_copia_pre_ui(ruta_escena: &Path) -> std::io::Result<bool> {
    let ruta_copia = ruta_copia_pre_ui(ruta_escena);

    if ruta_copia.exists() {
        return Ok(false);
    }

    std::fs::copy(ruta_escena, &ruta_copia)?;
    Ok(true)
}

/// Migra en memoria las entidades de un prefab (raíz +
/// descendientes) con las mismas reglas que una escena. El archivo
/// del prefab no se toca ni lleva versión de UI: la pasada es
/// idempotente, así que un prefab ya limpio sale intacto. Los ids
/// nuevos salen por encima del mayor id del prefab, y las entidades
/// creadas quedan como descendientes.
pub fn migrar_prefab(prefab: &mut glass_core::Prefab) -> InformeMigracion {
    let mut entidades: Vec<EntityData> =
        Vec::with_capacity(1 + prefab.descendant_entities.len());
    entidades.push(prefab.root_entity.clone());
    entidades.extend(prefab.descendant_entities.iter().cloned());
    let mut siguiente_id = entidades.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    let informe = migrar_entidades(&mut entidades, &mut siguiente_id);
    let mut iter = entidades.into_iter();
    if let Some(raiz) = iter.next() {
        prefab.root_entity = raiz;
    }
    prefab.descendant_entities = iter.collect();
    informe
}


/// Fase UI/Canvas (V1, entrada de la app): tras cargar una escena cuyo
/// esquema de UI es anterior al actual, la migra EN MEMORIA y sube su
/// versión. Solo el editor escribe además la copia de seguridad
/// `<escena>.pre-ui.bak` (una sola vez, antes de tocar nada, y solo si
/// se conoce la ruta): el runtime migra sin escribir en disco y el
/// archivo original solo cambia cuando el usuario guarda la escena.
/// Sin migración pendiente, no hace nada. `escribir_copia` la decide
/// quien llama (la app pasa `cfg!(feature = "editor")`): este crate
/// no tiene feature de editor y no puede decidirlo solo.
pub fn migrar_escena_cargada(
    scene: &mut glass_core::scene::SceneState,
    ruta: Option<&str>,
    escribir_copia: bool,
) {
    if !necesita_migracion(scene.ui_schema_version) {
        return;
    }
    let version_cargada = scene.ui_schema_version;
    if escribir_copia {
        if let Some(ruta) = ruta {
            match escribir_copia_pre_ui(Path::new(ruta)) {
                Ok(true) => {
                    log::info!("Migración UI: copia previa de '{ruta}' guardada (.pre-ui.bak)")
                }
                Ok(false) => {}
                Err(e) => {
                    log::warn!("Migración UI: sin copia previa de '{ruta}': {e}")
                }
            }
        }
    }
    let mut siguiente_id = scene.next_entity_id;
    // SIGNO X (.84): escenas con versión < 2 guardan la X con la
    // convención vieja (-55° apuntaba abajo). Negar la X de cada
    // entidad: con la fórmula nueva, el cuaternión resultante es
    // idéntico al viejo, así que la escena se ve igual. Solo se hace
    // una vez (la versión sube a 2 al final de esta función).
    // Excepción: las escenas importadas de Unity se escribían como
    // array desnudo (versión 0) pero con la X ya en convención Unity
    // y cuaternión autoritativo guardado; negarlas invertía el sol
    // (X +75° pasaba a -75° y el skybox quedaba de noche). Con
    // cuaternión guardado la orientación ya es la verdad: no tocar.
    if version_cargada < 2 {
        let mut cambiadas = 0usize;
        for entidad in scene.entities.iter_mut() {
            if entidad.transform.tiene_quat_guardado() {
                continue;
            }
            let rot = entidad.transform.rotation();
            if rot[0] != 0.0 {
                entidad
                    .transform
                    .set_rotation_euler([-rot[0], rot[1], rot[2]]);
                cambiadas += 1;
            }
        }
        if cambiadas > 0 {
            log::info!(
                "Migración SIGNO X: X negada en {cambiadas} entidades (la orientación queda idéntica)"
            );
        }
    }
    let informe = migrar_entidades(&mut scene.entities, &mut siguiente_id);
    if siguiente_id > scene.next_entity_id {
        scene.next_entity_id = siguiente_id;
    }
    scene.ui_schema_version = glass_core::scene::UI_SCHEMA_VERSION_ACTUAL;
    log::info!(
        "Migración UI aplicada ({} entidades creadas, {} avisos)",
        informe.entidades_creadas,
        informe.avisos.len()
    );
    for aviso in &informe.avisos {
        log::warn!("Migración UI: {aviso}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use glass_core::scene::CanvasData;
    use std::fs;

    fn entidad_con_canvas(id: u64, nombre: &str, modo: &str) -> EntityData {
        let mut entidad = EntityData::new(id, nombre.to_string(), Vec::new());
        entidad.canvas = Some(CanvasData {
            render_mode: modo.to_string(),
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
            camera: None,
            plane_distance: None,
            sorting_order: 0,
        });
        entidad
    }

    fn entidad_con_camara(id: u64, nombre: &str) -> EntityData {
        let mut entidad = EntityData::new(id, nombre.to_string(), Vec::new());
        entidad.camera = Some(Default::default());
        entidad
    }

    fn panel_con_imagen_y_texto() -> EntityData {
        let mut panel = EntityData::new(7, "Panel".to_string(), Vec::new());

        panel.rect_transform = Some(Default::default());
        if let Some(rect) = panel.rect_transform.as_mut() {
            rect.anchored_position = [12.0, -8.0];
            rect.size_delta = [320.0, 180.0];
        }

        panel.ui_image = Some(Default::default());
        panel.ui_text = Some(Default::default());
        panel
    }

    #[test]
    fn render_mode_invalido_se_corrige() {
        let mut entities = vec![entidad_con_canvas(1, "HUD", "Inventado")];
        let mut siguiente_id = 2;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(
            entities[0].canvas.as_ref().unwrap().render_mode,
            "ScreenSpaceOverlay"
        );
        assert!(informe.avisos.iter().any(|aviso| aviso.contains("Inventado")));
    }

    #[test]
    fn render_mode_valido_intacto() {
        let modos = ["ScreenSpaceOverlay", "ScreenSpaceCamera", "WorldSpace"];
        let mut entities: Vec<_> = modos
            .iter()
            .enumerate()
            .map(|(indice, modo)| entidad_con_canvas(indice as u64 + 1, "Canvas", modo))
            .collect();
        let mut siguiente_id = 10;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(!informe.aplicada);
        assert!(informe.avisos.is_empty());

        for (indice, modo) in modos.iter().enumerate() {
            assert_eq!(
                entities[indice].canvas.as_ref().unwrap().render_mode,
                *modo
            );
        }
    }

    #[test]
    fn camara_canvas_valida_intacta() {
        let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
        canvas.canvas.as_mut().unwrap().camera = Some(2);
        let mut entities = vec![canvas, entidad_con_camara(2, "Cam")];
        let mut siguiente_id = 3;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(!informe.aplicada);
        assert_eq!(entities[0].canvas.as_ref().unwrap().camera, Some(2));
    }

    #[test]
    fn camara_canvas_desconocida_a_none() {
        let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
        canvas.canvas.as_mut().unwrap().camera = Some(99);
        let mut entities = vec![canvas, entidad_con_camara(2, "Cam")];
        let mut siguiente_id = 3;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(entities[0].canvas.as_ref().unwrap().camera, None);
        assert!(informe.avisos.iter().any(|a| a.contains("99")));
    }

    #[test]
    fn camara_canvas_sin_componente_a_none() {
        let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
        canvas.canvas.as_mut().unwrap().camera = Some(2);
        let mut entities = vec![canvas, EntityData::new(2, "Luz".into(), Vec::new())];
        let mut siguiente_id = 3;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(entities[0].canvas.as_ref().unwrap().camera, None);
    }

    #[test]
    fn plane_distance_invalida_a_none() {
        for distancia in [0.0, -3.0, f32::NAN, f32::INFINITY] {
            let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
            canvas.canvas.as_mut().unwrap().plane_distance = Some(distancia);
            let mut entities = vec![canvas];
            let mut siguiente_id = 2;

            let informe = migrar_entidades(&mut entities, &mut siguiente_id);

            assert!(informe.aplicada, "distancia {distancia} debe corregirse");
            assert_eq!(
                entities[0].canvas.as_ref().unwrap().plane_distance,
                None
            );
        }
    }

    #[test]
    fn plane_distance_valida_intacta() {
        let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
        canvas.canvas.as_mut().unwrap().plane_distance = Some(2.5);
        let mut entities = vec![canvas];
        let mut siguiente_id = 2;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(!informe.aplicada);
        assert_eq!(
            entities[0].canvas.as_ref().unwrap().plane_distance,
            Some(2.5)
        );
    }

    #[test]
    fn imagen_y_texto_se_separan() {
        let mut entities = vec![panel_con_imagen_y_texto()];
        let mut siguiente_id = 100;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(informe.entidades_creadas, 1);
        assert_eq!(siguiente_id, 101);
        assert_eq!(entities.len(), 2);

        let padre = &entities[0];
        assert!(padre.ui_text.is_none());
        assert!(padre.ui_image.is_some());
        assert_eq!(padre.children, vec![100]);

        let hija = &entities[1];
        assert_eq!(hija.id, 100);
        assert_eq!(hija.name, "Panel (Texto)");
        assert_eq!(hija.parent, Some(7));
        assert!(hija.ui_text.is_some());
        assert!(hija.ui_image.is_none());
        assert!(hija.ui_button.is_none());
        assert!(hija.canvas.is_none());

        let rect_padre = padre.rect_transform.as_ref().unwrap();
        let rect_hija = hija.rect_transform.as_ref().unwrap();
        assert_eq!(rect_hija.anchored_position, rect_padre.anchored_position);
        assert_eq!(rect_hija.size_delta, rect_padre.size_delta);
        assert_eq!(rect_hija.anchored_position, [12.0, -8.0]);
        assert_eq!(rect_hija.size_delta, [320.0, 180.0]);
    }

    #[test]
    fn toggle_con_imagen_y_texto_no_se_separa() {
        // Paquete 7: el Toggle pinta caja + marca + etiqueta desde un
        // solo nodo; separarlo dejaría al padre sin etiqueta y crearía
        // un Toggle fantasma hijo en el mismo grupo.
        let mut toggle = panel_con_imagen_y_texto();
        toggle.name = "Toggle".to_string();
        toggle.ui_toggle = Some(Default::default());
        let mut entities = vec![toggle];
        let mut siguiente_id = 100;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(!informe.aplicada);
        assert_eq!(informe.entidades_creadas, 0);
        assert_eq!(entities.len(), 1);
        assert_eq!(siguiente_id, 100);
        assert!(entities[0].ui_text.is_some());
        assert!(entities[0].ui_image.is_some());
        assert!(entities[0].ui_toggle.is_some());
        assert!(entities[0].children.is_empty());
    }

    #[test]
    fn shadow_no_se_duplica_en_el_hijo_separado() {
        // Paquete 11: una entidad Imagen+Texto con Shadow se separa
        // (el padre conserva el efecto sobre su imagen); el hijo
        // «(Texto)» NO hereda el Shadow ni el Outline, o el texto
        // llevaría la misma sombra duplicada.
        let mut panel = panel_con_imagen_y_texto();
        panel.ui_shadow = Some(Default::default());
        panel.ui_outline = Some(Default::default());
        let mut entities = vec![panel];
        let mut siguiente_id = 100;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(informe.entidades_creadas, 1);
        assert_eq!(entities.len(), 2);
        assert!(entities[0].ui_shadow.is_some());
        assert!(entities[0].ui_outline.is_some());
        assert!(entities[0].ui_text.is_none());
        let hija = &entities[1];
        assert!(hija.ui_text.is_some());
        assert!(hija.ui_shadow.is_none());
        assert!(hija.ui_outline.is_none());
    }

    #[test]
    fn mask_no_se_duplica_en_el_hijo_separado() {
        // Paquete 12: una entidad Imagen+Texto con Mask se separa (el
        // padre conserva la máscara, que recorta también al hijo); el
        // hijo «(Texto)» NO la hereda.
        let mut panel = panel_con_imagen_y_texto();
        panel.ui_mask = Some(Default::default());
        let mut entities = vec![panel];
        let mut siguiente_id = 100;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(entities.len(), 2);
        assert!(entities[0].ui_mask.is_some());
        assert!(entities[1].ui_text.is_some());
        assert!(entities[1].ui_mask.is_none());
    }

    #[test]
    fn scroll_rect_no_se_duplica_en_el_hijo_separado() {
        // Paquete 13: igual que la Mask, el ScrollRect no viaja al
        // hijo «(Texto)» separado (el viewport lo conserva).
        let mut panel = panel_con_imagen_y_texto();
        panel.ui_scroll_rect = Some(Default::default());
        let mut entities = vec![panel];
        let mut siguiente_id = 100;

        let informe = migrar_entidades(&mut entities, &mut siguiente_id);

        assert!(informe.aplicada);
        assert_eq!(entities.len(), 2);
        assert!(entities[0].ui_scroll_rect.is_some());
        assert!(entities[1].ui_text.is_some());
        assert!(entities[1].ui_scroll_rect.is_none());
    }

    #[test]
    fn migracion_idempotente() {
        let mut entities = vec![panel_con_imagen_y_texto()];
        let mut siguiente_id = 100;

        let primera = migrar_entidades(&mut entities, &mut siguiente_id);
        assert!(primera.aplicada);

        let total_entidades = entities.len();

        let segunda = migrar_entidades(&mut entities, &mut siguiente_id);
        assert!(!segunda.aplicada);
        assert_eq!(segunda.entidades_creadas, 0);
        assert!(segunda.avisos.is_empty());
        assert_eq!(entities.len(), total_entidades);
        assert_eq!(siguiente_id, 101);
    }

    #[test]
    fn puerta_version_v0_corrige_v2_no_toca() {
        // P6 (A1, DS-4): el gate de versión. Una escena v0 con
        // cámara inexistente y distancia negativa se corrige y sube
        // a v2; la misma escena en v2 NO se toca (los campos
        // inválidos se conservan en disco y los protege el runtime).
        // SIGNO X (.84): una escena v1 también migra (sube a v2 y se
        // le niega la X); la v2 es la que ya está al día.
        use glass_core::scene::SceneState;
        let mut scene = SceneState::new();
        let cam_id = scene.create_entity(
            "Cam".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        let canvas_id = scene.create_entity(
            "Canvas".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        {
            let c = scene
                .get_entity_mut(canvas_id)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.render_mode = "ScreenSpaceCamera".into();
            c.camera = Some(9999);
            c.plane_distance = Some(-100.0);
        }
        scene.ui_schema_version = 0;
        migrar_escena_cargada(&mut scene, None, false);
        assert_eq!(scene.ui_schema_version, 2);
        let c = scene.get_entity(canvas_id).unwrap().canvas.as_ref().unwrap();
        assert_eq!(c.camera, None);
        assert_eq!(c.plane_distance, None);

        // Misma escena, ya en v2: no se toca.
        let mut scene_v2 = SceneState::new();
        let _ = scene_v2.create_entity(
            "Cam".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        let canvas_v2 = scene_v2.create_entity(
            "Canvas".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        {
            let c = scene_v2
                .get_entity_mut(canvas_v2)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.render_mode = "ScreenSpaceCamera".into();
            c.camera = Some(9999);
            c.plane_distance = Some(-100.0);
        }
        scene_v2.ui_schema_version = 2;
        migrar_escena_cargada(&mut scene_v2, None, false);
        assert_eq!(scene_v2.ui_schema_version, 2);
        let c = scene_v2
            .get_entity(canvas_v2)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(c.camera, Some(9999));
        assert_eq!(c.plane_distance, Some(-100.0));
        let _ = cam_id;
    }

    #[test]
    fn signo_x_migra_x_y_conserva_orientacion() {
        // SIGNO X (.84): una escena v1 con un sol en X = -55° (que
        // apuntaba abajo con la convención vieja) migra a X = +55° y
        // su cuaternión queda IDÉNTICO al viejo (la orientación no
        // cambia). La escena se construye parseando el JSON, como la
        // cargaría el editor: sin rotation_quat guardado.
        use glass_core::scene::{parsear_escena, SceneState};
        let json = r#"{
            "ui_schema_version": 1,
            "entities": [{
                "id": 1, "active": true, "name": "Sol", "tag": "Untagged",
                "layer": "Default", "is_static": false,
                "components": ["Transform", "Light"],
                "transform": {
                    "position": [0.0, 5.0, 2.0],
                    "rotation": [-55.0, 0.0, 0.0],
                    "scale": [1.0, 1.0, 1.0]
                },
                "mesh": null, "script": null, "script_data": null,
                "physics": null, "audio": null, "camera": null,
                "light": {"light_type": "Directional", "color": [1.0, 1.0, 1.0],
                          "intensity": 1.5, "range": 0.0, "cast_shadow": true,
                          "spot_outer_deg": 45, "spot_inner_deg": 30,
                          "area_width": 1.0, "area_height": 1.0},
                "canvas": null, "rect_transform": null, "ui_text": null,
                "ui_button": null, "ui_image": null, "ui_input_field": null,
                "parent": null, "children": []
            }]
        }"#;
        let (version, entities) = parsear_escena(json).expect("parsear la escena v1");
        assert_eq!(version, 1);
        let mut scene = SceneState::new();
        scene.replace_entities(entities);
        scene.ui_schema_version = version;
        // El cuaternión viejo (fórmula anterior) para X = -55°: Qx(-55°).
        let mitad = (-55.0_f32).to_radians() * 0.5;
        let q_viejo = [mitad.sin(), 0.0, 0.0, mitad.cos()];

        migrar_escena_cargada(&mut scene, None, false);
        assert_eq!(scene.ui_schema_version, 2);
        let t = &scene.get_entity(1).unwrap().transform;
        assert!(
            (t.rotation()[0] - 55.0).abs() < 1.0e-4,
            "la X migrada debe ser +55, es {}",
            t.rotation()[0]
        );
        let q_despues = t.rotation_quat();
        let dot = q_viejo[0] * q_despues[0]
            + q_viejo[1] * q_despues[1]
            + q_viejo[2] * q_despues[2]
            + q_viejo[3] * q_despues[3];
        assert!(
            (dot.abs() - 1.0).abs() < 1.0e-5,
            "el cuaternión debe quedar idéntico al viejo: dot = {dot}"
        );
        // Y una segunda pasada no vuelve a negar (idempotente por versión).
        migrar_escena_cargada(&mut scene, None, false);
        let t2 = &scene.get_entity(1).unwrap().transform;
        assert!((t2.rotation()[0] - 55.0).abs() < 1.0e-4, "segunda pasada no debe tocar");
    }

    #[test]
    fn signo_x_no_toca_escena_importada_con_quat() {
        // Escena importada de Unity: array desnudo (v0) pero X ya en
        // convención Unity (+75° el sol) y cuaternión guardado. La
        // migración no debe negarla: hacerlo ponía el sol bajo el
        // horizonte y el skybox procedural quedaba de noche.
        use glass_core::scene::{parsear_escena, SceneState};
        let json = r#"[{
            "id": 1, "active": true, "name": "Sol", "tag": "Untagged",
            "layer": "Default", "is_static": false,
            "components": ["Transform", "Light"],
            "transform": {
                "position": [0.0, 7.0, 9.0],
                "rotation": [75.0, 11.0, -29.5],
                "rotation_quat": [-0.5675, 0.2278, -0.1448, 0.7778],
                "scale": [1.0, 1.0, 1.0]
            },
            "mesh": null, "script": null, "script_data": null,
            "physics": null, "audio": null, "camera": null,
            "light": {"light_type": "Directional", "color": [1.0, 1.0, 1.0],
                      "intensity": 0.75, "range": 0.0, "cast_shadow": true,
                      "spot_outer_deg": 45, "spot_inner_deg": 30,
                      "area_width": 1.0, "area_height": 1.0},
            "canvas": null, "rect_transform": null, "ui_text": null,
            "ui_button": null, "ui_image": null, "ui_input_field": null,
            "parent": null, "children": []
        }]"#;
        let (version, entities) = parsear_escena(json).expect("parsear la escena importada");
        assert_eq!(version, 0);
        let mut scene = SceneState::new();
        scene.replace_entities(entities);
        scene.ui_schema_version = version;
        migrar_escena_cargada(&mut scene, None, false);
        let t = &scene.get_entity(1).unwrap().transform;
        assert!(
            (t.rotation()[0] - 75.0).abs() < 1.0e-4,
            "la X importada no se niega: es {}",
            t.rotation()[0]
        );
        assert_eq!(t.rotation_quat(), [-0.5675, 0.2278, -0.1448, 0.7778]);
    }

    #[test]
    fn prefab_con_canvas_invalido_se_corrige() {
        // P6 (A7): migrar_prefab no tiene gate de versión — un prefab
        // con canvas Camera inválido se corrige siempre al instanciar.
        let mut canvas = entidad_con_canvas(1, "HUD", "ScreenSpaceCamera");
        canvas.canvas.as_mut().unwrap().camera = Some(99);
        canvas.canvas.as_mut().unwrap().plane_distance = Some(-5.0);
        let mut prefab = glass_core::Prefab {
            format_version: 1,
            name: "Hud".to_string(),
            root_entity: canvas,
            descendant_entities: vec![entidad_con_camara(2, "Cam")],
            variant_of: None,
            variant_overrides: None,
        };
        let informe = migrar_prefab(&mut prefab);
        assert!(informe.aplicada);
        let c = prefab.root_entity.canvas.as_ref().unwrap();
        assert_eq!(c.camera, None);
        assert_eq!(c.plane_distance, None);
    }

    #[test]
    fn copia_pre_ui_una_sola_vez() {
        let dir = std::env::temp_dir().join(format!(
            "glass_ui_migracion_copia_pre_ui_{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();

        let ruta = dir.join("X.scene.json");
        let contenido = r#"{"escena":"falsa","capas":[],"nota":"prueba"}"#;
        fs::write(&ruta, contenido).unwrap();

        let primera = escribir_copia_pre_ui(&ruta).unwrap();
        assert!(primera, "la primera copia pre-UI debe crearse");

        let ruta_copia = ruta_copia_pre_ui(&ruta);
        assert!(ruta_copia.exists(), "la copia pre-UI debe existir");
        let contenido_copia = fs::read_to_string(&ruta_copia).unwrap();
        assert_eq!(contenido_copia, contenido, "la copia debe ser idéntica al original");

        let segunda = escribir_copia_pre_ui(&ruta).unwrap();
        assert!(!segunda, "la segunda llamada no debe reescribir la copia pre-UI");

        let _ = fs::remove_file(&ruta_copia);
        let _ = fs::remove_file(&ruta);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn ruta_copia_no_es_escena() {
        let ruta = std::path::Path::new("assets/scenes/X.scene.json");
        let copia = ruta_copia_pre_ui(ruta);
        let nombre = copia.file_name().unwrap().to_string_lossy().into_owned();

        assert!(
            nombre.ends_with("X.scene.json.pre-ui.bak"),
            "la copia debe terminar en X.scene.json.pre-ui.bak, obtenido: {nombre}"
        );
        assert!(
            !nombre.ends_with(".scene.json"),
            "la copia no debe terminar en .scene.json, obtenido: {nombre}"
        );
    }
}
