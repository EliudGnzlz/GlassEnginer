//! Herramientas de la familia escena (P1 del refactor).

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use glass_physics::BodyType;
use serde_json::{json, Value};

use crate::server::{
    MAX_BATCH_SPAWN, MAX_COMPONENTS_PER_CALL, MAX_ENTITY_NAME_CHARS, MAX_ENTITIES_PER_SCENE,
};

pub(crate) fn schema_glass_get_scene_hierarchy() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

pub(crate) fn schema_glass_create_entity() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Nombre de la nueva entidad"
            },
            "components": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Lista de componentes iniciales (e.g. ['Transform', 'MeshRenderer'])"
            }
        },
        "required": ["name"]
    })
}

pub(crate) fn schema_glass_modify_component() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": {
                "type": "integer",
                "description": "ID numérico de la entidad a modificar"
            },
            "position": {
                "type": "array",
                "items": { "type": "number" },
                "description": "[x, y, z] nueva posición en el espacio 3D"
            },
            "rotation": {
                "type": "array",
                "items": { "type": "number" },
                "description": "[x, y, z] rotación Euler en grados"
            },
            "scale": {
                "type": "array",
                "items": { "type": "number" },
                "description": "[x, y, z] factor de escala"
            },
            "color": {
                "type": "array",
                "items": { "type": "number" },
                "description": "[r, g, b] color Albedo del material (0.0 a 1.0)"
            },
            "wireframe": {
                "type": "boolean",
                "description": "Activa o desactiva el modo de renderizado alambre"
            },
            "script": {
                "type": "string",
                "description": "Nombre de clase C# para vincular componente Script"
            },
            "scripts": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Lista completa de clases C# de la entidad (multi-script, como Unity); sustituye a script"
            }
        },
        "required": ["entity_id"]
    })
}

pub(crate) fn schema_glass_setup_platformer_scene() -> Value {
    json!({
        "type": "object",
        "properties": {
            "player_initial_y": {
                "type": "number",
                "description": "Altura inicial del cubo jugador (default 1.0)"
            }
        }
    })
}

pub(crate) fn schema_glass_transform_stats() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

pub(crate) fn schema_glass_destroy_entity() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" }
        },
        "required": ["entity_id"]
    })
}

pub(crate) fn schema_glass_component_get() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
            "component": { "type": "string", "description": "Nombre del componente (p. ej. Collider, Light)" }
        },
        "required": ["entity_id", "component"]
    })
}

pub(crate) fn schema_glass_component_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
            "component": { "type": "string", "description": "Nombre del componente (p. ej. Collider, Light)" },
            "values": { "type": "object", "description": "Campos a escribir del componente" }
        },
        "required": ["entity_id", "component", "values"]
    })
}

pub(crate) fn schema_glass_scene_list() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

pub(crate) fn schema_glass_scene_save() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" }
        }
    })
}

pub(crate) fn schema_glass_scene_load() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" }
        },
        "required": ["name"]
    })
}

pub(crate) fn schema_glass_scene_new() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" }
        },
        "required": ["name"]
    })
}

pub(crate) fn schema_glass_entity_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "Id de la entidad a modificar" },
            "name": { "type": "string", "description": "Nuevo nombre (cadena no vacía)" },
            "active": { "type": "boolean", "description": "Activa o desactiva la entidad" },
            "parent_id": { "type": ["integer", "null"], "description": "Nuevo padre; null = raíz. Si se omite, no se toca el padre." }
        },
        "required": ["entity_id"]
    })
}

pub(crate) fn schema_glass_entity_duplicate() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "Id de la entidad a duplicar" }
        },
        "required": ["entity_id"]
    })
}

pub(crate) fn schema_glass_batch_spawn_entities() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entities": {
                "type": "array",
                "description": "Especificaciones a crear; no vacío y como máximo 256 elementos.",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": {
                            "type": "string",
                            "description": "Nombre de la entidad; obligatorio, no vacío y de hasta 256 caracteres."
                        },
                        "components": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Componentes iniciales; por defecto [\"Transform\"] y como máximo 64."
                        },
                        "position": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 3,
                            "maxItems": 3,
                            "description": "Posición opcional [x, y, z] con valores finitos."
                        }
                    },
                    "required": ["name"]
                }
            }
        },
        "required": ["entities"]
    })
}

pub(crate) fn handler_glass_get_scene_hierarchy(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let json_data = serde_json::to_string_pretty(&ctx.scene.entities).unwrap_or_default();
    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": format!("Jerarquía de Escena GlassEngine ({} entidades):\n{}", ctx.scene.entities.len(), json_data)
                }
            ]
        }),
    )
}

pub(crate) fn handler_glass_create_entity(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_name = match ctx.args.get("name").and_then(|n| n.as_str()) {
        Some(n) => n.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'name' is required"),
    };

    let components = ctx.args
        .get("components")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_else(|| vec!["Transform".into()]);

    if entity_name.chars().count() > MAX_ENTITY_NAME_CHARS {
        return McpResponse::invalid_params(None, "Field 'name' exceeds 256 characters");
    }
    if components.len() > MAX_COMPONENTS_PER_CALL {
        return McpResponse::invalid_params(None, "Too many components in one call (max 64)");
    }
    if ctx.scene.entities.len() >= MAX_ENTITIES_PER_SCENE {
        return McpResponse::error(None, -32003, "Scene capacity reached (10000 entities)");
    }

    let new_id = ctx.scene.create_entity(entity_name.clone(), components.clone());
    log::info!("MCP glass_create_entity: Creada entidad #{} '{}'", new_id, entity_name);

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": format!("Entidad creada exitosamente: id={}, name='{}', components={:?}", new_id, entity_name, components)
                }
            ]
        }),
    )
}

pub(crate) fn handler_glass_modify_component(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(i) => i,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };

    let pos = ctx.args.get("position").and_then(|p| p.as_array()).and_then(|arr| {
        if arr.len() == 3 {
            Some([
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
            ])
        } else {
            None
        }
    });

    let rot = ctx.args.get("rotation").and_then(|r| r.as_array()).and_then(|arr| {
        if arr.len() == 3 {
            Some([
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
            ])
        } else {
            None
        }
    });

    let scale = ctx.args.get("scale").and_then(|s| s.as_array()).and_then(|arr| {
        if arr.len() == 3 {
            Some([
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
            ])
        } else {
            None
        }
    });

    let color = ctx.args.get("color").and_then(|c| c.as_array()).and_then(|arr| {
        if arr.len() == 3 {
            Some([
                arr[0].as_f64()? as f32,
                arr[1].as_f64()? as f32,
                arr[2].as_f64()? as f32,
            ])
        } else {
            None
        }
    });

    let wireframe = ctx.args.get("wireframe").and_then(|w| w.as_bool());
    let script_opt = ctx.args.get("script").and_then(|s| s.as_str()).map(|s| s.to_string());

    // Ningún valor no finito llega al transform ni al material:
    // un f64 gigante se convierte en `inf` en el cast a f32, y
    // NaN/inf acabarían en la escena y en Rapier.
    for (field, vals) in [
        ("position", pos),
        ("rotation", rot),
        ("scale", scale),
        ("color", color),
    ] {
        if let Some(v) = vals {
            if !v.iter().all(|c| c.is_finite()) {
                return McpResponse::invalid_params(
                    None,
                    &format!("Field '{}' must contain only finite numbers", field),
                );
            }
        }
    }

    let mut modified = false;
    if pos.is_some() || rot.is_some() || scale.is_some() {
        modified |= ctx.scene.modify_transform(entity_id, pos, rot, scale);
    }
    if let Some(col) = color {
        modified |= ctx.scene.modify_material(entity_id, col, wireframe);
    }
    if let Some(clases) = ctx.args.get("scripts").and_then(|v| v.as_array()) {
        let clases: Vec<String> = clases
            .iter()
            .filter_map(|c| c.as_str().map(|s| s.to_string()))
            .collect();
        modified |= ctx.scene.set_entity_scripts(entity_id, clases);
    } else if let Some(script_name) = script_opt {
        modified |= ctx.scene.modify_script(entity_id, Some(script_name));
    }

    if modified {
        log::info!("MCP glass_modify_component: Entidad #{} modificada con éxito.", entity_id);
        McpResponse::success(
            None,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": format!("Entidad #{} modificada con éxito.", entity_id)
                    }
                ]
            }),
        )
    } else {
        McpResponse::error(None, -32001, format!("Entity #{} not found or no changes applied", entity_id))
    }
}

pub(crate) fn handler_glass_setup_platformer_scene(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let initial_y = ctx.args.get("player_initial_y").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    if !initial_y.is_finite() {
        return McpResponse::invalid_params(None, "Field 'player_initial_y' must be a finite number");
    }

    // 1. Limpiar o añadir entidades de la escena básica en SceneState
    let floor_id = ctx.scene.create_entity(
        "Static Floor".into(),
        vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
    );
    ctx.scene.modify_transform(floor_id, Some([0.0, -0.5, 0.0]), None, Some([30.0, 1.0, 30.0]));
    ctx.scene.modify_material(floor_id, [0.2, 0.6, 0.2], Some(false));

    let step1_id = ctx.scene.create_entity(
        "Low Platform Step 1".into(),
        vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
    );
    ctx.scene.modify_transform(step1_id, Some([3.0, 0.5, 0.0]), None, Some([2.0, 1.0, 2.0]));
    ctx.scene.modify_material(step1_id, [0.8, 0.6, 0.2], Some(false));

    let step2_id = ctx.scene.create_entity(
        "High Platform Step 2".into(),
        vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
    );
    ctx.scene.modify_transform(step2_id, Some([6.0, 1.5, 0.0]), None, Some([2.0, 1.0, 2.0]));
    ctx.scene.modify_material(step2_id, [0.9, 0.3, 0.2], Some(false));

    let player_id = ctx.scene.create_entity(
        "Player 3D Cube".into(),
        vec![
            "Transform".into(),
            "MeshRenderer".into(),
            "RigidBody".into(),
            "Collider".into(),
            "Script".into(),
            "AudioSource".into(),
        ],
    );
    ctx.scene.modify_transform(player_id, Some([0.0, initial_y, 0.0]), None, Some([1.0, 1.0, 1.0]));
    ctx.scene.modify_material(player_id, [0.1, 0.8, 1.0], Some(false));
    ctx.scene.modify_script(player_id, Some("GlassEngine.Core.Scripts.PlayerController".into()));

    if let Some(p) = ctx.scene.entities.iter_mut().find(|e| e.id == player_id) {
        p.script_data = Some(glass_core::ScriptComponentData {
            class_name: "GlassEngine.Core.Scripts.PlayerController".into(),
            move_speed: 3.8,
            jump_velocity: 7.2,
            auto_demo: false,
            campos: Default::default(),
        });
        p.audio = Some(glass_core::AudioSourceData {
            clip_name: "beep_880".into(),
            volume: 1.0,
            pitch: 1.0,
            is_playing: false,
            bus: "sfx".to_string(),
        });
    }

    // 2. Configurar simulación física en Rapier3D
    let phys_arc = ctx.server.get_physics();
    let player_handle;
    {
        let mut phys = phys_arc.lock().unwrap();
        // Suelo estático
        let fb = phys.create_rigid_body(floor_id, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
        phys.attach_box_collider(fb, [15.0, 0.5, 15.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

        // Escalón 1 (Low platform: y_surface = 1.0)
        let s1b = phys.create_rigid_body(step1_id, BodyType::Static, [3.0, 0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
        phys.attach_box_collider(s1b, [1.0, 0.5, 1.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

        // Escalón 2 (High platform: y_surface = 2.0)
        let s2b = phys.create_rigid_body(step2_id, BodyType::Static, [6.0, 1.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
        phys.attach_box_collider(s2b, [1.0, 0.5, 1.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

        // Cubo jugador dinámico
        let pb = phys.create_rigid_body(player_id, BodyType::Dynamic, [0.0, initial_y, 0.0], [0.0, 0.0, 0.0, 1.0]);
        phys.attach_box_collider(pb, [0.5, 0.5, 0.5], &glass_core::PhysicsMaterial { dynamic_friction: 0.6, bounciness: 0.02, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");
        player_handle = pb;
    }

    if let Ok(mut pb_lock) = ctx.server.player_body.lock() {
        *pb_lock = Some(player_handle);
    }

    // 3. Audio feedback de spawn
    let audio_sys = ctx.server.get_audio();
    audio_sys.play_3d("beep_440", [0.0, initial_y, 0.0], 0.6, 1.0, false);

    let report = format!(
        "Escena de Plataformas 3D aprovisionada exitosamente via MCP:\n\
        - [ID #{}] Suelo Estático: pos=[0, -0.5, 0], bounds=[30x1x30], collider=Cuboid\n\
        - [ID #{}] Escalón 1 (Low Platform): pos=[3, 0.5, 0], bounds=[2x1x2], superficie Y=1.0m\n\
        - [ID #{}] Escalón 2 (High Platform): pos=[6, 1.5, 0], bounds=[2x1x2], superficie Y=2.0m\n\
        - [ID #{}] Cubo Jugador 3D: pos=[0, {:.2}, 0], RigidBody=Dynamic, Script='PlayerController', AudioSource='beep_440/880'\n\
        - Subsistemas Activos: Rapier3D (Gravedad -9.81m/s2), Audio Kira (ALSA/CPAL), C# ScriptHost.",
        floor_id, step1_id, step2_id, player_id, initial_y
    );

    log::info!("MCP glass_setup_platformer_scene: {}", report);

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": report
                }
            ],
            "entities": {
                "floor_id": floor_id,
                "step1_id": step1_id,
                "step2_id": step2_id,
                "player_id": player_id,
                "player_body_handle": player_handle
            }
        }),
    )
}

pub(crate) fn handler_glass_transform_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let s = glass_core::transform_stats::snapshot();
    let datos = json!({
        "entities": s.entities,
        "recomputed": s.recomputed,
        "max_depth": s.max_depth,
        "last_micros": s.last_micros,
        "total_passes": s.total_passes,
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

pub(crate) fn handler_glass_destroy_entity(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(entity_id) = ctx.args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };
    if ctx.scene.delete_entity(entity_id) {
        McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": format!("Entidad {entity_id} destruida")
                }]
            }),
        )
    } else {
        McpResponse::error(None, -32004, "Entity not found")
    }
}

pub(crate) fn handler_glass_component_get(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(i) => i,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let nombre = match ctx.args.get("component").and_then(|c| c.as_str()) {
        Some(c) => c,
        None => return McpResponse::invalid_params(None, "Field 'component' is required"),
    };
    let ent = match ctx.scene.entities.iter().find(|e| e.id == entity_id) {
        Some(e) => e,
        None => {
            return McpResponse::error(
                None,
                -32001,
                format!("Entity #{} not found", entity_id),
            )
        }
    };
    match glass_core::componentes::componente_json(ent, nombre) {
        Err(msg) => McpResponse::invalid_params(None, &msg),
        Ok(None) => McpResponse::error(
            None,
            -32004,
            format!(
                "La entidad #{} no tiene el componente {}",
                entity_id, nombre
            ),
        ),
        Ok(Some(v)) => McpResponse::success(
            None,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": serde_json::to_string_pretty(&json!({
                            "entity_id": entity_id,
                            "component": nombre,
                            "values": v
                        })).unwrap_or_default()
                    }
                ]
            }),
        ),
    }
}

pub(crate) fn handler_glass_component_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(i) => i,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let nombre = match ctx.args.get("component").and_then(|c| c.as_str()) {
        Some(c) => c.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'component' is required"),
    };
    let values = match ctx.args.get("values").filter(|v| v.is_object()) {
        Some(v) => v.clone(),
        None => {
            return McpResponse::invalid_params(
                None,
                "Field 'values' is required and must be an object",
            )
        }
    };
    // El préstamo mutable de la entidad termina aquí: la
    // exclusividad del Toggle necesita recorrer la escena.
    let resultado_aplicar = {
        let ent = match ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) {
            Some(e) => e,
            None => {
                return McpResponse::error(
                    None,
                    -32001,
                    format!("Entity #{} not found", entity_id),
                )
            }
        };
        glass_core::componentes::aplicar_componente(ent, &nombre, &values)
    };
    match resultado_aplicar {
        Err(msg) => McpResponse::invalid_params(None, &msg),
        Ok(()) => {
            // Toggle (paquete 7): al encender por MCP se
            // aplica la exclusividad del grupo sobre toda la
            // escena (el helper es puro).
            if nombre == "Toggle" {
                let encendido = ctx.scene
                    .entities
                    .iter()
                    .find(|e| e.id == entity_id)
                    .and_then(|e| e.ui_toggle.as_ref())
                    .is_some_and(|t| t.is_on);
                if encendido {
                    let escrituras =
                        glass_core::scene::escrituras_al_encender_toggle(
                            &ctx.scene.entities,
                            entity_id,
                        );
                    for (eid, valor) in escrituras {
                        if eid == entity_id {
                            continue;
                        }
                        if let Some(e) =
                            ctx.scene.entities.iter_mut().find(|e| e.id == eid)
                        {
                            if let Some(t) = e.ui_toggle.as_mut() {
                                t.is_on = valor;
                            }
                        }
                    }
                }
            }
            let ent = ctx.scene
                .entities
                .iter()
                .find(|e| e.id == entity_id)
                .expect("la entidad existe: acabo de escribirla");
            let actual = glass_core::componentes::componente_json(ent, &nombre)
                .ok()
                .flatten()
                .unwrap_or(serde_json::Value::Null);
            McpResponse::success(
                None,
                json!({
                    "content": [
                        {
                            "type": "text",
                            "text": format!("Componente {} de la entidad #{} actualizado.", nombre, entity_id)
                        },
                        {
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "entity_id": entity_id,
                                "component": nombre,
                                "values": actual
                            })).unwrap_or_default()
                        }
                    ]
                }),
            )
        }
    }
}

pub(crate) fn handler_glass_scene_list(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(manager) = ctx.server.scene_manager() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_scene_list requiere el motor en marcha (modo --mcp-live): el SceneManager se registra al arrancar el editor",
        );
    };
    let manager = match manager.lock() {
        Ok(m) => m,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("SceneManager envenenado: {e}"),
            )
        }
    };
    let payload = json!({
        "active": manager.active_scene_name(),
        "active_key": manager.active_scene_key(),
        "scenes": manager.available_scenes(),
    });
    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                }
            ]
        }),
    )
}

pub(crate) fn handler_glass_scene_save(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_scene_save requiere el editor en marcha (modo --mcp-live)".to_string(),
    )
}

pub(crate) fn handler_glass_scene_load(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(scene_name) = ctx.args.get("name").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'name' is required");
    };
    let Some(manager) = ctx.server.scene_manager() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_scene_load requiere el motor en marcha (modo --mcp-live): el SceneManager se registra al arrancar el editor",
        );
    };
    let mut manager = match manager.lock() {
        Ok(m) => m,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("SceneManager envenenado: {e}"),
            )
        }
    };
    match manager.request_load(scene_name) {
        Ok(clave) => McpResponse::success(
            None,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": format!("Carga de la escena '{scene_name}' solicitada (clave {clave}); se aplica al final del frame.")
                    }
                ]
            }),
        ),
        Err(e) => McpResponse::error(
            None,
            -32004,
            format!("No se pudo solicitar la escena '{scene_name}': {e}"),
        ),
    }
}

pub(crate) fn handler_glass_scene_new(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_scene_new requiere el editor en marcha (modo --mcp-live)".to_string(),
    )
}

pub(crate) fn handler_glass_entity_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let eid = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Falta 'entity_id' (integer)"),
    };
    if ctx.scene.get_entity(eid).is_none() {
        return McpResponse::error(None, -32001, format!("Entity #{eid} not found"));
    }

    if let Some(valor) = ctx.args.get("name") {
        match valor.as_str() {
            Some(s) if !s.trim().is_empty() => {
                if let Some(ent) = ctx.scene.get_entity_mut(eid) {
                    ent.name = s.to_string();
                }
            }
            _ => {
                return McpResponse::invalid_params(
                    None,
                    "El campo 'name' debe ser una cadena no vacía",
                )
            }
        }
    }

    if let Some(valor) = ctx.args.get("active") {
        match valor.as_bool() {
            Some(b) => {
                if let Some(ent) = ctx.scene.get_entity_mut(eid) {
                    ent.active = b;
                }
            }
            None => {
                return McpResponse::invalid_params(None, "El campo 'active' debe ser booleano")
            }
        }
    }

    // El padre SOLO se toca si la clave existe en args.
    if let Some(valor) = ctx.args.get("parent_id") {
        let nuevo_padre: Option<u64> = if valor.is_null() {
            None
        } else if let Some(pid) = valor.as_u64() {
            if ctx.scene.get_entity(pid).is_none() {
                return McpResponse::error(None, -32001, format!("Entity #{pid} not found"));
            }
            Some(pid)
        } else {
            return McpResponse::invalid_params(
                None,
                "El campo 'parent_id' debe ser integer o null",
            );
        };
        if !ctx.scene.reparent(eid, nuevo_padre) {
            return McpResponse::error(
                None,
                -32602,
                "Reparentado inválido (ciclo o la propia entidad)",
            );
        }
    }

    let ent = match ctx.scene.get_entity(eid) {
        Some(e) => e,
        None => return McpResponse::error(None, -32001, format!("Entity #{eid} not found")),
    };
    let payload = json!({
        "id": ent.id,
        "name": ent.name,
        "active": ent.active,
        "parent": ent.parent,
        "children": ent.children,
        "components": ent.components,
    });
    let texto = serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|_| payload.to_string());
    McpResponse::success(None, json!({
        "content": [{ "type": "text", "text": texto }]
    }))
}

pub(crate) fn handler_glass_entity_duplicate(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let eid = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Falta 'entity_id' (integer)"),
    };
    match ctx.scene.duplicate_entity(eid) {
        Some(nuevo) => {
            let nombre = ctx.scene
                .get_entity(nuevo)
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let payload = json!({
                "entity_id": eid,
                "new_entity_id": nuevo,
                "name": nombre,
            });
            let texto = serde_json::to_string_pretty(&payload)
                .unwrap_or_else(|_| payload.to_string());
            McpResponse::success(None, json!({
                "content": [{ "type": "text", "text": texto }]
            }))
        }
        None => McpResponse::error(None, -32001, format!("Entity #{eid} not found")),
    }
}

pub(crate) fn handler_glass_batch_spawn_entities(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let specs = match ctx.args.get("entities").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => {
            return McpResponse::invalid_params(
                None,
                "glass_batch_spawn_entities requiere 'entities' como array",
            )
        }
    };
    if specs.is_empty() {
        return McpResponse::invalid_params(None, "'entities' no puede estar vacío");
    }
    if specs.len() > MAX_BATCH_SPAWN {
        return McpResponse::invalid_params(
            None,
            &format!("'entities' supera el máximo de {} elementos", MAX_BATCH_SPAWN),
        );
    }

    // Fase 1: validar todas las especificaciones sin tocar la escena.
    let mut plan: Vec<(String, Vec<String>, Option<[f32; 3]>)> =
        Vec::with_capacity(specs.len());
    for (i, spec) in specs.iter().enumerate() {
        let obj = match spec.as_object() {
            Some(o) => o,
            None => {
                return McpResponse::invalid_params(
                    None,
                    &format!("entities[{}] debe ser un objeto", i),
                )
            }
        };

        let name = match obj.get("name").and_then(|v| v.as_str()) {
            Some(n) if !n.trim().is_empty() => n.to_string(),
            _ => {
                return McpResponse::invalid_params(
                    None,
                    &format!(
                        "entities[{}].name es obligatorio y no puede estar vacío",
                        i
                    ),
                )
            }
        };
        if name.chars().count() > MAX_ENTITY_NAME_CHARS {
            return McpResponse::invalid_params(
                None,
                &format!(
                    "entities[{}].name supera {} caracteres",
                    i, MAX_ENTITY_NAME_CHARS
                ),
            );
        }

        let components = match obj.get("components") {
            None => vec!["Transform".to_string()],
            Some(v) => {
                let arr = match v.as_array() {
                    Some(a) => a,
                    None => {
                        return McpResponse::invalid_params(
                            None,
                            &format!(
                                "entities[{}].components debe ser un array de strings",
                                i
                            ),
                        )
                    }
                };
                let mut out = Vec::with_capacity(arr.len());
                for c in arr {
                    match c.as_str() {
                        Some(s) => out.push(s.to_string()),
                        None => {
                            return McpResponse::invalid_params(
                                None,
                                &format!(
                                    "entities[{}].components solo admite strings",
                                    i
                                ),
                            )
                        }
                    }
                }
                out
            }
        };
        if components.len() > MAX_COMPONENTS_PER_CALL {
            return McpResponse::invalid_params(
                None,
                &format!(
                    "entities[{}].components supera {} elementos",
                    i, MAX_COMPONENTS_PER_CALL
                ),
            );
        }

        let position = match obj.get("position") {
            None => None,
            Some(v) => {
                let arr = match v.as_array() {
                    Some(a) if a.len() == 3 => a,
                    _ => {
                        return McpResponse::invalid_params(
                            None,
                            &format!("entities[{}].position debe ser [x, y, z]", i),
                        )
                    }
                };
                let mut p = [0.0f64; 3];
                for (k, comp) in arr.iter().enumerate() {
                    match comp.as_f64() {
                        Some(x) if x.is_finite() => p[k] = x,
                        _ => {
                            return McpResponse::invalid_params(
                                None,
                                &format!(
                                    "entities[{}].position[{}] debe ser un número finito",
                                    i, k
                                ),
                            )
                        }
                    }
                }
                Some([p[0] as f32, p[1] as f32, p[2] as f32])
            }
        };

        plan.push((name, components, position));
    }

    // Capacidad de la escena: si no cabe el lote completo, no se crea nada.
    if ctx.scene.entities.len() + plan.len() > MAX_ENTITIES_PER_SCENE {
        return McpResponse::error(
            None,
            -32003,
            format!(
                "capacidad de escena excedida: {} + {} > {}",
                ctx.scene.entities.len(),
                plan.len(),
                MAX_ENTITIES_PER_SCENE
            ),
        );
    }

    // Fase 2: crear y aplicar posición.
    let mut ids: Vec<u64> = Vec::with_capacity(plan.len());
    for (name, components, position) in plan {
        let nuevo_id = ctx.scene.create_entity(name, components);
        if let Some(p) = position {
            ctx.scene.modify_transform(nuevo_id, Some(p), None, None);
        }
        ids.push(nuevo_id);
    }
    let ids_txt = ids
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<String>>()
        .join(", ");
    McpResponse::success(
        None,
        json!({"content":[{"type":"text","text": format!(
            "Creadas {} entidades. ids asignados: [{}]",
            ids.len(),
            ids_txt
        )}]}),
    )
}

pub static DEFS_ESCENA: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_get_scene_hierarchy",
        descripcion: "Devuelve la jerarquía completa de la escena 3D, incluyendo entidades, componentes, posiciones y rotaciones.",
        input_schema: schema_glass_get_scene_hierarchy,
        handler: handler_glass_get_scene_hierarchy,
        mutante: false,
        orden: 0,
    },
    ToolDef {
        nombre: "glass_create_entity",
        descripcion: "Crea una nueva entidad en la escena 3D de GlassEngine.",
        input_schema: schema_glass_create_entity,
        handler: handler_glass_create_entity,
        mutante: true,
        orden: 1,
    },
    ToolDef {
        nombre: "glass_modify_component",
        descripcion: "Modifica componentes de una entidad (Transform: posición, rotación, escala; Material: color RGB, wireframe; Script: nombre de clase C#).",
        input_schema: schema_glass_modify_component,
        handler: handler_glass_modify_component,
        mutante: true,
        orden: 2,
    },
    ToolDef {
        nombre: "glass_setup_platformer_scene",
        descripcion: "Crea y aprovisiona una escena 3D completa de plataformas interactivas con Suelo Estático, Obstáculos/Escalones a diferentes alturas y un Cubo Jugador con cuerpo físico Dynamic, colisiones 3D, script PlayerController y audio espacial.",
        input_schema: schema_glass_setup_platformer_scene,
        handler: handler_glass_setup_platformer_scene,
        mutante: true,
        orden: 5,
    },
    ToolDef {
        nombre: "glass_transform_stats",
        descripcion: "Estadísticas de la resolución de transforms SoA (Fase 7): entidades y recomputadas de la última pasada, profundidad máxima de la jerarquía, microsegundos de la pasada y total de pasadas desde el arranque.",
        input_schema: schema_glass_transform_stats,
        handler: handler_glass_transform_stats,
        mutante: false,
        orden: 22,
    },
    ToolDef {
        nombre: "glass_destroy_entity",
        descripcion: "Destruye una entidad de la escena por su id (Fase 8). Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_destroy_entity,
        handler: handler_glass_destroy_entity,
        mutante: true,
        orden: 26,
    },
    ToolDef {
        nombre: "glass_component_get",
        descripcion: "Devuelve el JSON completo de un componente de una entidad (Transform, MeshRenderer, Rigidbody, Collider, CharacterController, Camera, Light, Script, AudioSource, Canvas, RectTransform, Text, Button, Image, RawImage, InputField, DragDrop, Animator, Fog, ParticleEmitter, Portal, LayoutGroup, LayoutElement, ContentSizeFitter, AspectRatioFitter, GridLayoutGroup, RectMask2D).",
        input_schema: schema_glass_component_get,
        handler: handler_glass_component_get,
        mutante: false,
        orden: 30,
    },
    ToolDef {
        nombre: "glass_component_set",
        descripcion: "Escribe campos de un componente de una entidad desde un JSON parcial: solo cambian los campos dados. Si la entidad no tiene el componente, lo crea con sus valores por defecto más los dados. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_component_set,
        handler: handler_glass_component_set,
        mutante: true,
        orden: 31,
    },
    ToolDef {
        nombre: "glass_scene_list",
        descripcion: "Lista las escenas del proyecto y marca la activa.",
        input_schema: schema_glass_scene_list,
        handler: handler_glass_scene_list,
        mutante: false,
        orden: 35,
    },
    ToolDef {
        nombre: "glass_scene_save",
        descripcion: "Guarda la escena activa en su archivo (o con el nombre dado, como Guardar como). La ejecuta la app; requiere el editor en marcha.",
        input_schema: schema_glass_scene_save,
        handler: handler_glass_scene_save,
        mutante: true,
        orden: 36,
    },
    ToolDef {
        nombre: "glass_scene_load",
        descripcion: "Pide cargar una escena del proyecto por nombre; la carga se aplica al final del frame, como desde el menú de escenas.",
        input_schema: schema_glass_scene_load,
        handler: handler_glass_scene_load,
        mutante: true,
        orden: 37,
    },
    ToolDef {
        nombre: "glass_scene_new",
        descripcion: "Crea una escena nueva y vacía con el nombre dado y la deja cargada. La ejecuta la app; requiere el editor en marcha.",
        input_schema: schema_glass_scene_new,
        handler: handler_glass_scene_new,
        mutante: true,
        orden: 38,
    },
    ToolDef {
        nombre: "glass_entity_set",
        descripcion: "Renombra una entidad, la activa/desactiva o la reparenta.",
        input_schema: schema_glass_entity_set,
        handler: handler_glass_entity_set,
        mutante: true,
        orden: 47,
    },
    ToolDef {
        nombre: "glass_entity_duplicate",
        descripcion: "Duplica una entidad con todo su subárbol (ids nuevos).",
        input_schema: schema_glass_entity_duplicate,
        handler: handler_glass_entity_duplicate,
        mutante: true,
        orden: 48,
    },
    ToolDef {
        nombre: "glass_batch_spawn_entities",
        descripcion: "Crea varias entidades en una sola llamada bajo el mismo candado de escena. Valida todas las especificaciones antes de crear: si alguna es inválida o no cabe en la escena, no se crea ninguna.",
        input_schema: schema_glass_batch_spawn_entities,
        handler: handler_glass_batch_spawn_entities,
        mutante: true,
        orden: 76,
    },
];
