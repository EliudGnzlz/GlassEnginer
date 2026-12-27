//! Tools MCP de la familia UI (P4 del refactor).
//!
//! Mueve al registro estático las tools de UI que vivían en el match
//! transitorio de `server.rs`. Los cuerpos son los mismos, solo cambia
//! el receptor (`ctx.scene`, `ctx.args`) y el id se reinyecta después.

use crate::protocol::McpResponse;
use serde_json::{json, Value};

use super::{ToolCtx, ToolDef};

fn schema_glass_ui_tree() -> Value {
    json!({
        "type": "object",
        "properties": {
            "width": { "type": "number" },
            "height": { "type": "number" }
        }
    })
}

fn schema_glass_ui_stats() -> Value {
    json!({
        "type": "object",
        "properties": {
            "width": { "type": "number" },
            "height": { "type": "number" }
        }
    })
}

fn schema_glass_ui_style_get() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
            "state": { "type": "string", "description": "Pseudo-estado: base, hover, active, disabled, focus o selected (defecto base)" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_ui_style_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
            "styles": { "type": "object", "description": "Declaraciones CSS para el bloque base (p. ej. { \"background-color\": \"#ff0000\" })", "additionalProperties": { "type": ["string", "number", "boolean"] } },
            "style_extra": { "type": "string", "description": "Texto CSS completo (base y bloques de pseudo-estado); cadena vacía borra el estilo" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_ui_create() -> Value {
    json!({
        "type": "object",
        "properties": {
            "preset": { "type": "string", "description": "Panel, Imagen, Texto, Boton, InputField o Canvas" },
            "canvas_id": { "type": "integer", "description": "ID del Canvas bajo el que nace (obligatorio salvo preset Canvas)" },
            "parent_id": { "type": "integer", "description": "ID del control padre (debe tener RectTransform y descender de un Canvas)" },
            "name": { "type": "string", "description": "Nombre de la entidad (defecto: el del preset)" },
            "rect": { "type": "object", "description": "Parcial de RectTransform (anchored_position, size_delta, anchor_min, anchor_max, pivot)" },
            "style": { "type": "object", "description": "Declaraciones CSS que se fusionan sobre el estilo del preset (prohibido con Canvas). El dueño es Image > Text > Button, como en glass_ui_style_set (en un Boton el estilo va al texto).", "additionalProperties": { "type": ["string", "number", "boolean"] } }
        },
        "required": ["preset"]
    })
}

fn schema_glass_eventsystem_info() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_pointer_event() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad objetivo" },
            "kind": { "type": "string", "enum": ["enter", "exit", "down", "up", "click", "begin_drag", "drag", "end_drag", "drop"] },
            "x": { "type": "number", "description": "Posición X del puntero en píxeles del Canvas" },
            "y": { "type": "number", "description": "Posición Y del puntero en píxeles del Canvas" }
        },
        "required": ["entity_id", "kind"]
    })
}

fn handler_glass_ui_tree(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let scene = &mut *ctx.scene;
    let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(1280.0) as f32;
    let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(720.0) as f32;
    // V2: los rects se leen del documento colocado, no del
    // viejo resolutor de glass_core.
    let rects = {
        let docs = glass_ui::derivacion::derivar_documentos(scene);
        match docs.into_iter().next() {
            Some(doc) => {
                let colocado = glass_ui::api::colocar_documento(
                    &doc,
                    glass_ui::api::Viewport { ancho: width, alto: height },
                );
                glass_ui::api::rects_colocados(&doc, &colocado)
            }
            None => std::collections::HashMap::new(),
        }
    };
    let scale = scene
        .entities
        .iter()
        .find_map(|e| e.canvas.as_ref())
        .map(|c| glass_core::canvas_scale_factor(c, width, height))
        .unwrap_or(1.0);
    let redondea = |r: [f32; 4]| -> [f32; 4] {
        [
            (r[0] * 10.0).round() / 10.0,
            (r[1] * 10.0).round() / 10.0,
            (r[2] * 10.0).round() / 10.0,
            (r[3] * 10.0).round() / 10.0,
        ]
    };
    let elementos: Vec<serde_json::Value> = scene
        .entities
        .iter()
        .filter(|e| e.rect_transform.is_some() || e.canvas.is_some())
        .map(|e| {
            let mut kinds: Vec<&str> = Vec::new();
            if e.canvas.is_some() {
                kinds.push("Canvas");
            }
            if e.ui_text.is_some() {
                kinds.push("Text");
            }
            if e.ui_button.is_some() {
                kinds.push("Button");
            }
            if e.ui_image.is_some() {
                kinds.push("Image");
            }
            if e.ui_raw_image.is_some() {
                kinds.push("RawImage");
            }
            if e.layout_group.is_some() {
                kinds.push("LayoutGroup");
            }
            let rect = rects
                .get(&e.id)
                .map(|r| json!(redondea(*r)))
                .unwrap_or_else(|| json!([0.0, 0.0, width, height]));
            json!({
                "entity_id": e.id,
                "name": e.name,
                "parent": e.parent,
                "active": e.active,
                "rect": rect,
                "kinds": kinds,
            })
        })
        .collect();
    let datos = json!({
        "width": width,
        "height": height,
        "scale_factor": scale,
        "elements": elementos,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&datos).unwrap()
            }]
        }),
    )
}

fn handler_glass_ui_stats(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let scene = &mut *ctx.scene;
    let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(1280.0) as f32;
    let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(720.0) as f32;
    let scale = scene
        .entities
        .iter()
        .find_map(|e| e.canvas.as_ref())
        .map(|c| glass_core::canvas_scale_factor(c, width, height))
        .unwrap_or(1.0);
    let cuenta = |f: &dyn Fn(&glass_core::EntityData) -> bool| {
        scene.entities.iter().filter(|e| f(e)).count()
    };
    let by_id: std::collections::HashMap<u64, &glass_core::EntityData> =
        scene.entities.iter().map(|e| (e.id, e)).collect();
    let mut max_depth = 0u32;
    for e in scene
        .entities
        .iter()
        .filter(|e| e.rect_transform.is_some() || e.canvas.is_some())
    {
        let mut d = 0u32;
        let mut cur = e.parent;
        while let Some(pid) = cur {
            d += 1;
            match by_id.get(&pid) {
                Some(p) => cur = p.parent,
                None => break,
            }
            if d > 64 {
                break;
            }
        }
        max_depth = max_depth.max(d);
    }
    let datos = json!({
        "canvases": cuenta(&|e: &glass_core::EntityData| e.canvas.is_some()),
        "elements": cuenta(&|e: &glass_core::EntityData| {
            e.rect_transform.is_some() || e.canvas.is_some()
        }),
        "texts": cuenta(&|e: &glass_core::EntityData| e.ui_text.is_some()),
        "buttons": cuenta(&|e: &glass_core::EntityData| e.ui_button.is_some()),
        "images": cuenta(&|e: &glass_core::EntityData| e.ui_image.is_some()),
        "layout_groups": cuenta(&|e: &glass_core::EntityData| {
            e.layout_group.is_some()
        }),
        "max_depth": max_depth,
        "scale_factor": scale,
        "width": width,
        "height": height,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&datos).unwrap()
            }]
        }),
    )
}

fn handler_glass_ui_style_get(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let scene = &mut *ctx.scene;
    // M2 (frente MCP UI): estilo efectivo de un control, con
    // sus capas y qué campos de componente pisa. Consulta:
    // no es mutante y no pasa por la Command Queue.
    let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => {
            return McpResponse::invalid_params(None, "Field 'entity_id' is required")
        }
    };
    let estado_nombre = args.get("state").and_then(|v| v.as_str()).unwrap_or("base");
    let estado = match estado_nombre {
        "base" => glass_ui::api::EstadoPseudo::default(),
        "hover" => glass_ui::api::EstadoPseudo {
            hover: true,
            ..Default::default()
        },
        "active" => glass_ui::api::EstadoPseudo {
            active: true,
            ..Default::default()
        },
        "disabled" => glass_ui::api::EstadoPseudo {
            disabled: true,
            ..Default::default()
        },
        "focus" => glass_ui::api::EstadoPseudo {
            focus: true,
            ..Default::default()
        },
        "selected" => glass_ui::api::EstadoPseudo {
            selected: true,
            ..Default::default()
        },
        otro => {
            return McpResponse::invalid_params(
                None,
                &format!(
                    "Field 'state' inválido: '{otro}' (base, hover, active, disabled, focus, selected)"
                ),
            )
        }
    };
    let Some(ent) = scene.entities.iter().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    let (dueno, style_extra): (Option<&str>, String) =
        if let Some(img) = &ent.ui_image {
            (Some("Image"), img.style_extra.clone())
        } else if let Some(raw) = &ent.ui_raw_image {
            (Some("RawImage"), raw.style_extra.clone())
        } else if let Some(txt) = &ent.ui_text {
            (Some("Text"), txt.style_extra.clone())
        } else if let Some(btn) = &ent.ui_button {
            (Some("Button"), btn.style_extra.clone())
        } else {
            (None, String::new())
        };
    // Nodo del documento (o suelto si la entidad no cuelga de
    // ningún Canvas): la cascada no usa padre ni hijos.
    let nodo = glass_ui::derivacion::derivar_documentos(scene)
        .into_iter()
        .flat_map(|d| d.nodos)
        .find(|n| n.entidad == entity_id)
        .unwrap_or_else(|| glass_ui::derivacion::nodo_suelto(ent));
    let efectivo = glass_ui::parser::resolver_estilos(&nodo, &estado);
    let (defecto, componente, base, pseudo) =
        glass_ui::parser::capas_estilos(&nodo, &estado);
    let pisados = glass_ui::parser::campos_pisados(&base, &nodo);
    let avisos = glass_ui::parser::parsear_estilo_extra(&style_extra).avisos;
    let a_mapa = |props: &glass_ui::estilos::StyleProps| {
        let mut mapa = serde_json::Map::new();
        for (prop, valor) in glass_ui::parser::estilos_a_css(props) {
            mapa.insert(prop, serde_json::Value::String(valor));
        }
        serde_json::Value::Object(mapa)
    };
    let datos = json!({
        "entity_id": entity_id,
        "owner": dueno,
        "style_extra": style_extra,
        "effective": a_mapa(&efectivo),
        "layers": {
            "default": a_mapa(&defecto),
            "component": a_mapa(&componente),
            "style_base": a_mapa(&base),
            "pseudo": a_mapa(&pseudo),
        },
        "overridden": pisados,
        "warnings": avisos,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&datos).unwrap()
            }]
        }),
    )
}

fn handler_glass_ui_style_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let scene = &mut *ctx.scene;
    // M3 (frente MCP UI): escribe estilo CSS en un control.
    // Mutante: pasa por la Command Queue como las demás
    // escrituras. Orden en la llamada: primero se fusiona
    // `style_extra` (por bloques) y después `styles` en la
    // base (los `styles` ganan en conflicto). Validación
    // tolerante como el editor: lo válido se aplica y lo
    // inválido se devuelve en `warnings` sin aplicarse.
    let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => {
            return McpResponse::invalid_params(None, "Field 'entity_id' is required")
        }
    };
    let styles_obj = args.get("styles");
    let style_extra_texto: Option<String> = match args.get("style_extra") {
        None => None,
        Some(v) => match v.as_str() {
            Some(s) => Some(s.to_string()),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'style_extra' must be a string",
                )
            }
        },
    };
    // Validación de tipos ANTES de tocar la escena: un
    // `styles` mal formado es error duro de la petición (no
    // una declaración CSS inválida, que sería tolerante) y
    // falla antes de mutar nada, sin descartar a medias un
    // `style_extra` válido de la misma llamada.
    let fragmento_styles = match crate::server::validar_styles_fragmento(styles_obj, "styles") {
        Ok(f) => f,
        Err(msg) => return McpResponse::invalid_params(None, &msg),
    };
    // Mutación en un bloque propio: el préstamo de la entidad
    // termina antes de derivar el nodo para el efectivo.
    let (dueno, texto, mut warnings) = {
        let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
            return McpResponse::error(None, -32004, "Entity not found");
        };
        let dueno: &'static str = if ent.ui_image.is_some() {
            "Image"
        } else if ent.ui_raw_image.is_some() {
            "RawImage"
        } else if ent.ui_text.is_some() {
            "Text"
        } else if ent.ui_button.is_some() {
            "Button"
        } else {
            return McpResponse::invalid_params(
                None,
                &format!(
                    "Entity #{entity_id} has no style owner (no Image, RawImage, Text or Button component)"
                ),
            );
        };
        let Some(estilo) = ent.style_extra_mut() else {
            return McpResponse::invalid_params(
                None,
                &format!("Entity #{entity_id} has no style owner"),
            );
        };
        let mut warnings: Vec<String> = Vec::new();
        let mut texto = estilo.clone();
        if let Some(se) = &style_extra_texto {
            if se.is_empty() {
                texto = String::new();
            } else {
                let (nuevo_texto, avisos_nuevo) =
                    glass_ui::parser::fusionar_estilo_extra(&texto, se);
                warnings.extend(avisos_nuevo);
                texto = nuevo_texto;
            }
        }
        if let Some(fragmento) = &fragmento_styles {
            if !fragmento.is_empty() {
                let (nuevo_texto, avisos_nuevo) =
                    glass_ui::parser::fusionar_estilo_extra(&texto, fragmento);
                warnings.extend(avisos_nuevo);
                texto = nuevo_texto;
            }
        }
        *estilo = texto.clone();
        (dueno, texto, warnings)
    };
    // Avisos del texto resultante (p. ej. preexistentes) que
    // no estén ya en los de la entrada.
    for a in glass_ui::parser::parsear_estilo_extra(&texto).avisos {
        if !warnings.contains(&a) {
            warnings.push(a);
        }
    }
    let ent = scene.entities.iter().find(|e| e.id == entity_id).unwrap();
    let nodo = glass_ui::derivacion::derivar_documentos(scene)
        .into_iter()
        .flat_map(|d| d.nodos)
        .find(|n| n.entidad == entity_id)
        .unwrap_or_else(|| glass_ui::derivacion::nodo_suelto(ent));
    let efectivo = glass_ui::parser::resolver_estilos(
        &nodo,
        &glass_ui::api::EstadoPseudo::default(),
    );
    let mut mapa = serde_json::Map::new();
    for (prop, valor) in glass_ui::parser::estilos_a_css(&efectivo) {
        mapa.insert(prop, serde_json::Value::String(valor));
    }
    let datos = json!({
        "entity_id": entity_id,
        "owner": dueno,
        "style_extra": texto,
        "effective": serde_json::Value::Object(mapa),
        "warnings": warnings,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&datos).unwrap()
            }]
        }),
    )
}

fn handler_glass_ui_create(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let scene = &mut *ctx.scene;
    // M4 (frente MCP UI): crea un control de un preset.
    // Mutante: pasa por la Command Queue. ATÓMICO: se valida
    // TODO (preset, canvas/padre, rect, style) ANTES de
    // crear; si algo falla no se crea nada.
    let preset_nombre = match args.get("preset").and_then(|v| v.as_str()) {
        Some(p) => p,
        None => {
            return McpResponse::invalid_params(None, "Field 'preset' is required")
        }
    };
    let preset = match preset_nombre {
        "Panel" => glass_core::UiPreset::Panel,
        "Imagen" => glass_core::UiPreset::Imagen,
        "RawImage" => glass_core::UiPreset::RawImage,
        "Texto" => glass_core::UiPreset::Texto,
        "Boton" => glass_core::UiPreset::Boton,
        "InputField" => glass_core::UiPreset::InputField,
        "Toggle" => glass_core::UiPreset::Toggle,
        "ToggleGroup" => glass_core::UiPreset::ToggleGroup,
        "Slider" => glass_core::UiPreset::Slider,
        "Scrollbar" => glass_core::UiPreset::Scrollbar,
        "Dropdown" => glass_core::UiPreset::Dropdown,
        "Canvas" => glass_core::UiPreset::Canvas,
        otro => {
            return McpResponse::invalid_params(
                None,
                &format!(
                    "Invalid preset: '{otro}' (Panel, Imagen, RawImage, Texto, Boton, InputField, Canvas)"
                ),
            )
        }
    };
    let es_canvas = matches!(preset, glass_core::UiPreset::Canvas);
    let canvas_id = match args.get("canvas_id") {
        None => None,
        Some(v) => match v.as_u64() {
            Some(n) => Some(n),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'canvas_id' must be an integer",
                )
            }
        },
    };
    let parent_id = match args.get("parent_id") {
        None => None,
        Some(v) => match v.as_u64() {
            Some(n) => Some(n),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'parent_id' must be an integer",
                )
            }
        },
    };
    let nombre = match args.get("name") {
        None => None,
        Some(v) => match v.as_str() {
            Some(s) => Some(s.to_string()),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'name' must be a string",
                )
            }
        },
    };
    let rect_val = match args.get("rect") {
        None => None,
        Some(v) => {
            if !v.is_object() {
                return McpResponse::invalid_params(
                    None,
                    "Field 'rect' must be an object",
                );
            }
            Some(v.clone())
        }
    };
    let fragmento_style = match crate::server::validar_styles_fragmento(args.get("style"), "style") {
        Ok(f) => f,
        Err(msg) => return McpResponse::invalid_params(None, &msg),
    };
    // El preset Canvas es raíz: no admite canvas_id, padre
    // ni style (no tiene dueño de estilo).
    if es_canvas {
        if canvas_id.is_some() {
            return McpResponse::invalid_params(
                None,
                "A Canvas preset takes no canvas_id",
            );
        }
        if parent_id.is_some() {
            return McpResponse::invalid_params(
                None,
                "A Canvas preset takes no parent_id",
            );
        }
        if fragmento_style.is_some() {
            return McpResponse::invalid_params(
                None,
                "A Canvas preset takes no style",
            );
        }
    }
    // El rect se valida ANTES de crear, aplicándolo a una
    // entidad de prueba (mismo camino que component_set:
    // objeto, finitud, claves y deserialización).
    if let Some(rect) = &rect_val {
        let mut prueba =
            glass_core::EntityData::new(0, "scratch".into(), vec!["RectTransform".into()]);
        if let Err(msg) = glass_core::componentes::aplicar_componente(
            &mut prueba,
            "RectTransform",
            rect,
        ) {
            return McpResponse::invalid_params(None, &msg);
        }
    }
    // Resolver el padre y el Canvas efectivo. El padre debe
    // tener RectTransform y su cadena de ancestros contener
    // un Canvas (ese Canvas si se dio canvas_id).
    let (padre_final, canvas_efectivo): (Option<u64>, Option<u64>) = if es_canvas {
        (None, None)
    } else if let Some(pid) = parent_id {
        let Some(padre) = scene.entities.iter().find(|e| e.id == pid) else {
            return McpResponse::error(None, -32004, "Parent entity not found");
        };
        if padre.rect_transform.is_none() {
            return McpResponse::invalid_params(
                None,
                &format!("Parent entity #{pid} has no RectTransform"),
            );
        }
        // Si también se dio canvas_id, debe ser un Canvas
        // real (si no, el error de la cadena sería confuso).
        if let Some(pedido) = canvas_id {
            let Some(c) = scene.entities.iter().find(|e| e.id == pedido) else {
                return McpResponse::error(None, -32004, "Canvas not found");
            };
            if c.canvas.is_none() {
                return McpResponse::invalid_params(
                    None,
                    &format!("Entity #{pedido} is not a Canvas"),
                );
            }
        }
        let mut canvas_en_cadena: Vec<u64> = Vec::new();
        let mut actual = Some(pid);
        // Visitados, no tope fijo: la cadena no puede tener
        // ciclos (reparent es seguro ante ciclos), pero un
        // fichero de escena editado a mano sí podría traer
        // uno; el corte es por ciclo, no por profundidad.
        let mut visitados = std::collections::HashSet::new();
        while let Some(cur) = actual {
            if !visitados.insert(cur) {
                break;
            }
            if let Some(e) = scene.entities.iter().find(|e| e.id == cur) {
                if e.canvas.is_some() {
                    canvas_en_cadena.push(cur);
                }
                actual = e.parent;
            } else {
                break;
            }
        }
        match canvas_en_cadena.first() {
            None => {
                return McpResponse::invalid_params(
                    None,
                    &format!("Parent entity #{pid} is not under any Canvas"),
                )
            }
            Some(cid) => {
                if let Some(pedido) = canvas_id {
                    if !canvas_en_cadena.contains(&pedido) {
                        return McpResponse::invalid_params(
                            None,
                            &format!(
                                "Parent entity #{pid} is not under canvas #{pedido}"
                            ),
                        );
                    }
                }
                (Some(pid), Some(*cid))
            }
        }
    } else if let Some(cid) = canvas_id {
        let Some(canvas) = scene.entities.iter().find(|e| e.id == cid) else {
            return McpResponse::error(None, -32004, "Canvas not found");
        };
        if canvas.canvas.is_none() {
            return McpResponse::invalid_params(
                None,
                &format!("Entity #{cid} is not a Canvas"),
            );
        }
        (Some(cid), Some(cid))
    } else {
        return McpResponse::invalid_params(
            None,
            "Field 'canvas_id' is required (or 'parent_id' under a Canvas)",
        );
    };
    // Crear (sin emparentar: create_ui_preset no emparenta).
    let new_id = scene.create_ui_preset(preset, nombre);
    // El rect ya está validado: la aplicación no puede fallar
    // (misma base RectTransformData que la entidad de prueba);
    // si fallara, se borra la entidad creada (rollback).
    if let Some(rect) = &rect_val {
        if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == new_id) {
            if let Err(msg) = glass_core::componentes::aplicar_componente(
                ent,
                "RectTransform",
                rect,
            ) {
                scene.delete_entity(new_id);
                return McpResponse::invalid_params(None, &msg);
            }
        }
    }
    // El style se fusiona sobre el style_extra del preset
    // (vacío desde C7: el blanco del Panel va en el tinte).
    let mut warnings: Vec<String> = Vec::new();
    if let Some(fragmento) = &fragmento_style {
        if !fragmento.is_empty() {
            if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == new_id) {
                if let Some(estilo) = ent.style_extra_mut() {
                    let (nuevo, avisos) =
                        glass_ui::parser::fusionar_estilo_extra(estilo, fragmento);
                    warnings.extend(avisos);
                    *estilo = nuevo;
                }
            }
        }
    }
    if let Some(pid) = padre_final {
        if !scene.reparent(new_id, Some(pid)) {
            scene.delete_entity(new_id);
            return McpResponse::invalid_params(
                None,
                &format!("Could not parent entity #{new_id} under #{pid}"),
            );
        }
    }
    let ent = scene.entities.iter().find(|e| e.id == new_id).unwrap();
    let style_extra = if let Some(img) = &ent.ui_image {
        img.style_extra.clone()
    } else if let Some(txt) = &ent.ui_text {
        txt.style_extra.clone()
    } else if let Some(btn) = &ent.ui_button {
        btn.style_extra.clone()
    } else {
        String::new()
    };
    let ref_res = if es_canvas {
        ent.canvas
            .as_ref()
            .map(|c| c.reference_resolution)
    } else {
        canvas_efectivo
            .and_then(|cid| scene.entities.iter().find(|e| e.id == cid))
            .and_then(|c| c.canvas.as_ref())
            .map(|c| c.reference_resolution)
    };
    let datos = json!({
        "entity_id": new_id,
        "preset": preset_nombre,
        "parent": padre_final,
        "name": ent.name,
        "rect_transform": serde_json::to_value(&ent.rect_transform).unwrap_or(serde_json::Value::Null),
        "reference_resolution": ref_res,
        "style_extra": style_extra,
        "warnings": warnings,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&datos).unwrap()
            }]
        }),
    )
}

fn handler_glass_eventsystem_info(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_eventsystem_info requiere el editor en marcha (modo --mcp-live)".to_string(),
    )
}

fn handler_glass_pointer_event(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_pointer_event requiere el editor en marcha (modo --mcp-live)".to_string(),
    )
}

/// Definiciones de la familia UI en el registro estático.
pub static DEFS_UI: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_ui_tree",
        descripcion: "Árbol de UI de la escena viva (Fase 5): factor de escala del Canvas Scaler y, por cada entidad UI, su rectángulo resuelto en píxeles (jerarquía, anclas completas y layout groups aplicados) para la resolución dada (defecto 1280x720).",
        input_schema: schema_glass_ui_tree,
        handler: handler_glass_ui_tree,
        mutante: false,
        orden: 10,
    },
    ToolDef {
        nombre: "glass_ui_stats",
        descripcion: "Conteos de la UI de la escena viva (Fase 5): canvas, elementos, textos, botones, imágenes, layout groups, profundidad máxima de la jerarquía y factor de escala para la resolución dada (defecto 1280x720).",
        input_schema: schema_glass_ui_stats,
        handler: handler_glass_ui_stats,
        mutante: false,
        orden: 11,
    },
    ToolDef {
        nombre: "glass_ui_style_get",
        descripcion: "Estilo efectivo de un control UI (frente MCP UI): el style_extra, el estilo resuelto por la cascada para el estado dado (base, hover, active, disabled, focus, selected) y sus capas por separado (defecto del tipo, componente, base del style_extra, pseudo-estado), todo como mapas CSS (propiedad → valor en texto), más los campos de componente que el estilo pisa y los avisos de parseo del style_extra actual. Consulta: no es mutante.",
        input_schema: schema_glass_ui_style_get,
        handler: handler_glass_ui_style_get,
        mutante: false,
        orden: 12,
    },
    ToolDef {
        nombre: "glass_ui_style_set",
        descripcion: "Escribe estilo CSS en un control UI (frente MCP UI): un objeto 'styles' (propiedad CSS → valor en texto) que se fusiona en el bloque base, y/o 'style_extra' (texto CSS completo, incluidos bloques :hover/:active/...), que se fusiona bloque a bloque sin perder la base; 'style_extra: \"\"' borra el estilo. La validación es tolerante como el editor: se aplica lo válido y lo inválido se devuelve en 'warnings' sin aplicarse. Devuelve el style_extra resultante y el estilo efectivo base. Mutante: pasa por la Command Queue.",
        input_schema: schema_glass_ui_style_set,
        handler: handler_glass_ui_style_set,
        mutante: true,
        orden: 13,
    },
    ToolDef {
        nombre: "glass_ui_create",
        descripcion: "Crea un control UI de un preset (frente MCP UI): Panel, Imagen, Texto, Boton, InputField o Canvas, con los mismos valores que el editor. La creación es atómica: si algún parámetro es inválido no se crea nada. 'canvas_id' es obligatorio salvo para Canvas, o bien 'parent_id' bajo un Canvas (la entidad nace bajo ese Canvas); 'parent_id' opcional cuelga la entidad bajo otro control (debe tener RectTransform y descender de un Canvas; si también se da canvas_id, el padre debe descender de ese Canvas). Un Canvas es siempre raíz: no admite canvas_id, parent_id ni style. 'rect' es un parcial de RectTransform y 'style' un objeto CSS como el de glass_ui_style_set (se fusiona sobre el estilo del preset). Mutante: pasa por la Command Queue.",
        input_schema: schema_glass_ui_create,
        handler: handler_glass_ui_create,
        mutante: true,
        orden: 14,
    },
    ToolDef {
        nombre: "glass_eventsystem_info",
        descripcion: "Estado del despachador de eventos de puntero de EventSystems (F10): entidad bajo el puntero, entidad pulsada, si hay arrastre y los últimos eventos despachados a C#. La ejecuta la app; requiere el editor en marcha.",
        input_schema: schema_glass_eventsystem_info,
        handler: handler_glass_eventsystem_info,
        mutante: true,
        orden: 33,
    },
    ToolDef {
        nombre: "glass_pointer_event",
        descripcion: "Simula un evento de puntero de EventSystems sobre una entidad: lo entrega al despachador de C# (ExecuteEvents), así que un click sobre un botón dispara su onClick y los handlers IPointer* de sus scripts. La ejecuta la app; requiere el editor en marcha y el host de scripts inicializado.",
        input_schema: schema_glass_pointer_event,
        handler: handler_glass_pointer_event,
        mutante: true,
        orden: 34,
    },
];
