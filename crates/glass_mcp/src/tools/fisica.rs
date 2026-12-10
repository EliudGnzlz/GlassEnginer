//! Familia física del refactor MCP (P6): materiales físicos (.physmat)
//! y consultas al mundo físico vivo. Handlers movidos desde el match
//! transitorio de `server.rs` sin cambiar el comportamiento observable.

use serde_json::{json, Value};

use crate::protocol::McpResponse;
use super::{ToolCtx, ToolDef};

/// Esquema de `glass_physmat_list`.
fn schema_glass_physmat_list() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

/// Handler de `glass_physmat_list`.
fn handler_glass_physmat_list(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(lib_arc) = ctx.server.physmat_library() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_physmat_list requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
        );
    };
    let lib = match lib_arc.lock() {
        Ok(guard) => guard,
        Err(_) => {
            return McpResponse::error(
                None,
                -32000,
                "La librería de materiales está bloqueada (mutex envenenado)",
            )
        }
    };

    let materials = lib.list();
    let texto = serde_json::to_string_pretty(&json!({ "materials": materials }))
        .unwrap_or_default();

    McpResponse::success(
        None,
        json!({
            "content": [
                { "type": "text", "text": texto }
            ]
        }),
    )
}

/// Esquema de `glass_physmat_get`.
fn schema_glass_physmat_get() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Referencia del material físico relativa a la raíz de Assets." }
        },
        "required": ["name"]
    })
}

/// Handler de `glass_physmat_get`.
fn handler_glass_physmat_get(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Falta el parámetro 'name' (string)");
    };
    let reference = match crate::server::referencia_physmat(name) {
        Ok(reference) => reference,
        Err(e) => return McpResponse::invalid_params(None, &e),
    };
    let Some(lib_arc) = ctx.server.physmat_library() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_physmat_get requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
        );
    };
    let mut lib = match lib_arc.lock() {
        Ok(guard) => guard,
        Err(_) => {
            return McpResponse::error(
                None,
                -32000,
                "La librería de materiales está bloqueada (mutex envenenado)",
            )
        }
    };

    let Some(material) = lib.get(&reference) else {
        return McpResponse::error(
            None,
            -32004,
            format!("No existe el material físico '{reference}'"),
        );
    };

    let texto = serde_json::to_string_pretty(&json!({
        "name": reference,
        "values": material,
    }))
    .unwrap_or_default();

    McpResponse::success(
        None,
        json!({
            "content": [
                { "type": "text", "text": texto }
            ]
        }),
    )
}

/// Esquema de `glass_physmat_set`.
fn schema_glass_physmat_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Referencia del material físico relativa a la raíz de Assets." },
            "values": { "type": "object", "description": "Campos del material a escribir (solo primer nivel)." }
        },
        "required": ["name", "values"]
    })
}

/// Handler de `glass_physmat_set`.
fn handler_glass_physmat_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;

    let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Falta el parámetro 'name' (string)");
    };
    let Some(values) = args.get("values") else {
        return McpResponse::invalid_params(None, "Falta el parámetro 'values' (object)");
    };
    if !values.is_object() {
        return McpResponse::invalid_params(None, "El parámetro 'values' debe ser un objeto");
    }
    let reference = match crate::server::referencia_physmat(name) {
        Ok(reference) => reference,
        Err(e) => return McpResponse::invalid_params(None, &e),
    };
    let Some(lib_arc) = ctx.server.physmat_library() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_physmat_set requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
        );
    };
    let mut lib = match lib_arc.lock() {
        Ok(guard) => guard,
        Err(_) => {
            return McpResponse::error(
                None,
                -32000,
                "La librería de materiales está bloqueada (mutex envenenado)",
            )
        }
    };

    // 1) Base: asset existente o valores por defecto de uno nuevo.
    let base = lib
        .get(&reference)
        .unwrap_or(glass_core::physics_material::PhysicsMaterial::NEW_ASSET);

    // 2) Fusión superficial (solo primer nivel) + deserialización + saneado.
    let mut base_value = match serde_json::to_value(base) {
        Ok(value) => value,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("No se pudo serializar el material físico base: {e}"),
            )
        }
    };
    if let (Some(base_obj), Some(patch_obj)) =
        (base_value.as_object_mut(), values.as_object())
    {
        for (key, value) in patch_obj {
            base_obj.insert(key.clone(), value.clone());
        }
    }
    let merged: glass_core::physics_material::PhysicsMaterial =
        match serde_json::from_value(base_value) {
            Ok(material) => material,
            Err(e) => {
                return McpResponse::invalid_params(
                    None,
                    &format!("Valores de material físico inválidos: {e}"),
                )
            }
        };
    let material = merged.sanitized();

    // 3) Escribir el asset en disco.
    let path = lib.assets_root().join(&reference);
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return McpResponse::error(
                None,
                -32000,
                format!(
                    "No se pudo crear el directorio '{}': {e}",
                    parent.display()
                ),
            );
        }
    }
    if let Err(e) = std::fs::write(&path, material.to_json()) {
        return McpResponse::error(
            None,
            -32000,
            format!("No se pudo escribir '{}': {e}", path.display()),
        );
    }

    // 4) Invalidar la caché para recarga en caliente.
    lib.invalidate(&reference);

    // 5) Respuesta con dos elementos de content (como otras escrituras).
    let texto = serde_json::to_string_pretty(&json!({
        "name": reference,
        "values": material,
    }))
    .unwrap_or_default();

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": format!("Material físico '{reference}' guardado.")
                },
                { "type": "text", "text": texto }
            ]
        }),
    )
}

/// Esquema de `glass_physics_apply`.
fn schema_glass_physics_apply() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" },
            "force": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "impulse": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "velocity": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
        },
        "required": ["entity_id"]
    })
}

/// Handler de `glass_physics_apply`.
fn handler_glass_physics_apply(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let entity_id = match args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Falta 'entity_id' (integer)"),
    };
    let vec3 = |k: &str| -> Result<Option<[f32; 3]>, String> {
        match args.get(k) {
            None => Ok(None),
            Some(v) => {
                let a = v.as_array().filter(|a| a.len() == 3).and_then(|a| {
                    Some([
                        a[0].as_f64()? as f32,
                        a[1].as_f64()? as f32,
                        a[2].as_f64()? as f32,
                    ])
                });
                match a {
                    Some(x) if x.iter().all(|n| n.is_finite()) => Ok(Some(x)),
                    _ => Err(format!("'{k}' debe ser [x, y, z] finito")),
                }
            }
        }
    };
    let force = match vec3("force") {
        Ok(v) => v,
        Err(m) => return McpResponse::invalid_params(None, &m),
    };
    let impulse = match vec3("impulse") {
        Ok(v) => v,
        Err(m) => return McpResponse::invalid_params(None, &m),
    };
    let velocity = match vec3("velocity") {
        Ok(v) => v,
        Err(m) => return McpResponse::invalid_params(None, &m),
    };
    if force.is_none() && impulse.is_none() && velocity.is_none() {
        return McpResponse::invalid_params(
            None,
            "Nada que aplicar: pasa force, impulse o velocity",
        );
    }
    if !ctx.scene.entities.iter().any(|e| e.id == entity_id) {
        return McpResponse::error(
            None,
            -32001,
            format!("Entity #{entity_id} not found"),
        );
    }
    let physics = ctx.server.get_physics();
    let mut physics = match physics.lock() {
        Ok(g) => g,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("Mutex poison error: {e}"),
            )
        }
    };
    let Some(handle) = physics.get_body_by_entity(entity_id) else {
        return McpResponse::error(
            None,
            -32004,
            "La entidad no tiene cuerpo físico activo (hace falta Rigidbody y el mundo en marcha, p. ej. en Play)",
        );
    };
    let mut aplicadas: Vec<&str> = Vec::new();
    if let Some(i) = impulse {
        if !physics.apply_impulse(handle, i) {
            return McpResponse::error(None, -32000, "apply_impulse falló");
        }
        aplicadas.push("impulse");
    }
    if let Some(f) = force {
        if !physics.apply_force(handle, f) {
            return McpResponse::error(None, -32000, "apply_force falló");
        }
        aplicadas.push("force");
    }
    if let Some(v) = velocity {
        if !physics.set_linear_velocity(handle, v) {
            return McpResponse::error(None, -32000, "set_linear_velocity falló");
        }
        aplicadas.push("velocity");
    }
    let payload = json!({
        "entity_id": entity_id,
        "applied": aplicadas,
        "velocity": physics.get_linear_velocity(handle),
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
            }]
        }),
    )
}

/// Esquema de `glass_physics_settings`.
fn schema_glass_physics_settings() -> Value {
    json!({
        "type": "object",
        "properties": {
            "gravity": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
        },
        "required": []
    })
}

/// Handler de `glass_physics_settings`.
fn handler_glass_physics_settings(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let physics = ctx.server.get_physics();
    let mut physics = match physics.lock() {
        Ok(g) => g,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("Mutex poison error: {e}"),
            )
        }
    };
    if let Some(g) = args.get("gravity") {
        let a = g.as_array().filter(|a| a.len() == 3).and_then(|a| {
            Some([
                a[0].as_f64()? as f32,
                a[1].as_f64()? as f32,
                a[2].as_f64()? as f32,
            ])
        });
        match a {
            Some(x) if x.iter().all(|n| n.is_finite()) => {
                physics.gravity[0] = x[0];
                physics.gravity[1] = x[1];
                physics.gravity[2] = x[2];
            }
            _ => {
                return McpResponse::invalid_params(
                    None,
                    "'gravity' debe ser [x, y, z] finito",
                )
            }
        }
    }
    let payload = json!({
        "gravity": [
            physics.gravity[0],
            physics.gravity[1],
            physics.gravity[2]
        ],
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
            }]
        }),
    )
}

/// Esquema de `glass_physics_cast`.
fn schema_glass_physics_cast() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {"type": "string", "enum": ["ray", "sphere", "capsule", "overlap_sphere", "overlap_box"]},
            "origin": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Origen del barrido o centro del overlap [x, y, z]."},
            "direction": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Dirección del barrido (ray/sphere/capsule)."},
            "radius": {"type": "number", "description": "Radio (sphere/capsule/overlap_sphere)."},
            "half_height": {"type": "number", "description": "Mitad del tramo recto (capsule)."},
            "half_extents": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Semiejes de la caja (overlap_box)."},
            "max_dist": {"type": "number", "default": 100.0},
            "mask": {"type": "integer", "default": u32::MAX, "description": "Máscara de capas visibles para la consulta."},
            "exclude_entity": {"type": "integer", "default": 0}
        },
        "required": ["kind", "origin"]
    })
}

/// Handler de `glass_physics_cast`.
fn handler_glass_physics_cast(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let v3 = |v: &serde_json::Value| -> Option<[f32; 3]> {
        let a = v.as_array()?;
        if a.len() != 3 {
            return None;
        }
        Some([
            a[0].as_f64()? as f32,
            a[1].as_f64()? as f32,
            a[2].as_f64()? as f32,
        ])
    };
    let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let Some(origin) = v3(&args["origin"]) else {
        return McpResponse::error(None, -32602, "glass_physics_cast: 'origin' debe ser [x, y, z]".to_string());
    };
    let max_dist = args.get("max_dist").and_then(|v| v.as_f64()).unwrap_or(100.0) as f32;
    let mask = args.get("mask").and_then(|v| v.as_u64()).unwrap_or(u32::MAX as u64) as u32;
    let exclude = args.get("exclude_entity").and_then(|v| v.as_u64()).unwrap_or(0);
    let physics = ctx.server.get_physics();
    let mut physics = match physics.lock() {
        Ok(g) => g,
        Err(e) => return McpResponse::error(None, -32000, format!("Mutex poison error: {}", e)),
    };
    let hit_json = |entity_id: u64, point: [f32; 3], normal: [f32; 3], distance: f32| {
        json!({"entity_id": entity_id, "point": point, "normal": normal, "distance": distance})
    };
    let payload = match kind {
        "ray" => {
            let Some(dir) = v3(&args["direction"]) else {
                return McpResponse::error(None, -32602, "glass_physics_cast: 'direction' requerida para kind=ray".to_string());
            };
            let hit = physics.cast_ray_masked(origin, dir, max_dist, mask, exclude);
            json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
        }
        "sphere" => {
            let Some(dir) = v3(&args["direction"]) else {
                return McpResponse::error(None, -32602, "glass_physics_cast: 'direction' requerida para kind=sphere".to_string());
            };
            let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let hit = physics.cast_sphere(origin, radius, dir, max_dist, mask, exclude);
            json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
        }
        "capsule" => {
            let Some(dir) = v3(&args["direction"]) else {
                return McpResponse::error(None, -32602, "glass_physics_cast: 'direction' requerida para kind=capsule".to_string());
            };
            let half_height = args.get("half_height").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let hit = physics.cast_capsule(
                glass_physics::BarridoCapsula { origin, half_height, radius, dir, max_dist },
                mask,
                exclude,
            );
            json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
        }
        "overlap_sphere" => {
            let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let entities = physics.overlap_sphere(origin, radius, mask, exclude);
            json!({"entities": entities, "count": entities.len()})
        }
        "overlap_box" => {
            let Some(half) = v3(&args["half_extents"]) else {
                return McpResponse::error(None, -32602, "glass_physics_cast: 'half_extents' requerido para kind=overlap_box".to_string());
            };
            let entities = physics.overlap_box(origin, half, mask, exclude);
            json!({"entities": entities, "count": entities.len()})
        }
        other => {
            return McpResponse::error(None, -32602, format!("glass_physics_cast: kind no válido: {other}"));
        }
    };
    let texto = serde_json::to_string_pretty(&payload).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

/// Esquema de `glass_list_contact_events`.
fn schema_glass_list_contact_events() -> Value {
    json!({
        "type": "object",
        "properties": {
            "limit": {"type": "integer", "default": 32, "description": "Máximo de eventos recientes a devolver."}
        }
    })
}

/// Handler de `glass_list_contact_events`.
fn handler_glass_list_contact_events(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(32) as usize;
    let physics = ctx.server.get_physics();
    let physics = match physics.lock() {
        Ok(g) => g,
        Err(e) => return McpResponse::error(None, -32000, format!("Mutex poison error: {}", e)),
    };
    let active_pairs: Vec<_> = physics
        .contact_pairs()
        .into_iter()
        .map(|(a, b, is_trigger)| json!({"a": a, "b": b, "is_trigger": is_trigger}))
        .collect();
    let payload = json!({
        "active_pairs": active_pairs,
        "recent_events": physics.recent_contact_events(limit),
        "step_count": physics.step_count(),
    });
    let texto = serde_json::to_string_pretty(&payload).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

/// Definiciones de la familia física, en orden de `tools/list`.
pub static DEFS_FISICA: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_physmat_list",
        descripcion: "Lista los materiales físicos (.physmat.json) del proyecto.",
        input_schema: schema_glass_physmat_list,
        handler: handler_glass_physmat_list,
        mutante: false,
        orden: 41,
    },
    ToolDef {
        nombre: "glass_physmat_get",
        descripcion: "Devuelve los valores de un material físico por su referencia (ruta relativa a Assets, p. ej. 'Hielo.physmat.json').",
        input_schema: schema_glass_physmat_get,
        handler: handler_glass_physmat_get,
        mutante: false,
        orden: 42,
    },
    ToolDef {
        nombre: "glass_physmat_set",
        descripcion: "Crea o edita un material físico: escribe solo los campos dados sobre el asset actual (o sobre los valores de un asset nuevo). Campos: dynamic_friction, static_friction, bounciness, friction_combine, bounce_combine (Average|Minimum|Multiply|Maximum).",
        input_schema: schema_glass_physmat_set,
        handler: handler_glass_physmat_set,
        mutante: true,
        orden: 44,
    },
    ToolDef {
        nombre: "glass_physics_apply",
        descripcion: "Actúa sobre el cuerpo físico de una entidad (en Play): aplica un impulso y/o una fuerza, o fija su velocidad lineal. Al menos uno de los tres.",
        input_schema: schema_glass_physics_apply,
        handler: handler_glass_physics_apply,
        mutante: true,
        orden: 59,
    },
    ToolDef {
        nombre: "glass_physics_settings",
        descripcion: "Lee la gravedad del mundo físico; con 'gravity' [x, y, z] la cambia en el acto.",
        input_schema: schema_glass_physics_settings,
        handler: handler_glass_physics_settings,
        mutante: true,
        orden: 60,
    },
    ToolDef {
        nombre: "glass_physics_cast",
        descripcion: "Lanza una consulta física contra el mundo vivo (Fase 1): rayo, barrido de esfera o de cápsula con máscara de capas, u overlap de esfera/caja. Devuelve el primer impacto o las entidades solapadas.",
        input_schema: schema_glass_physics_cast,
        handler: handler_glass_physics_cast,
        mutante: false,
        orden: 84,
    },
    ToolDef {
        nombre: "glass_list_contact_events",
        descripcion: "Pares de contacto activos y últimos eventos Enter/Exit del mundo físico vivo (Fase 1), con el contador de substeps.",
        input_schema: schema_glass_list_contact_events,
        handler: handler_glass_list_contact_events,
        mutante: false,
        orden: 93,
    },
];
