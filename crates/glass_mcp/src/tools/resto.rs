//! Tools de la familia resto del refactor MCP (P8).

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use serde_json::{json, Value};

fn schema_glass_inspect_spatial() -> Value {
    json!({
        "type": "object",
        "properties": {
            "center": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Centro de la consulta [x, y, z] con valores finitos."
            },
            "radius": {
                "type": "number",
                "description": "Radio de búsqueda; finito y mayor que cero."
            },
            "limit": {
                "type": "integer",
                "description": "Número máximo de resultados; por defecto 50 y tope 500.",
                "minimum": 1
            }
        },
        "required": ["center", "radius"]
    })
}

fn schema_glass_list_portals() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_frame_timing() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_application_info() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target_frame_rate": {"type": "integer"}
        }
    })
}

fn schema_glass_destroy_immediate_probe() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_lifecycle_probe() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_nucleo_probe() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_screenshot_probe() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_queue_submit() -> Value {
    json!({
        "type": "object",
        "properties": {
            "commands": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "tool": { "type": "string" },
                        "args": { "type": "object" }
                    },
                    "required": ["tool"]
                }
            }
        },
        "required": ["commands"]
    })
}

fn schema_glass_queue_status() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command_id": { "type": "number" }
        }
    })
}

fn schema_glass_particle_emitter() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" },
            "rate": { "type": "number" },
            "max_particles": { "type": "number" },
            "shape": { "type": "string" },
            "playing": { "type": "boolean" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_particle_emit() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" },
            "action": { "type": "string" },
            "count": { "type": "number" }
        },
        "required": ["entity_id", "action"]
    })
}

fn schema_glass_particle_stats() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_simulate_player() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["move_forward", "jump", "step_climb", "query"],
                "description": "Acción física a ordenar al jugador"
            },
            "steps": {
                "type": "integer",
                "description": "Número de pasos de simulación física a 60Hz a ejecutar (default 30)"
            }
        },
        "required": ["action"]
    })
}

fn schema_glass_get_input_axes() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_input_state() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_set_ui_text() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "Id de la entidad" },
            "text": { "type": "string", "description": "Texto a mostrar" }
        },
        "required": ["entity_id", "text"]
    })
}

fn schema_glass_find_entities() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Subcadena del nombre" },
            "component": { "type": "string", "description": "Nombre canónico de componente (p. ej. Transform)" }
        }
    })
}

fn schema_glass_console_log() -> Value {
    json!({
        "type": "object",
        "properties": {
            "limit": { "type": "integer", "description": "Máximo de entradas (por defecto 50, tope 300)" },
            "level": { "type": "string", "description": "Nivel exacto: INFO, WARN o ERROR" },
            "contains": { "type": "string", "description": "Subcadena a buscar en el texto (insensible a mayúsculas)" }
        },
        "required": []
    })
}

fn schema_glass_resources_load() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Ruta del recurso relativa a una carpeta Resources, sin extensión (p. ej. \"FpsSettings_Audio\" o \"Ajustes/Audio\")" }
        },
        "required": ["path"]
    })
}

fn schema_glass_instance_id() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad en la escena viva" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_instantiate() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad a clonar" },
            "parent_id": { "type": "integer", "description": "Entidad padre de la copia; sin él, la copia nace como hermana del original" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_script_inspect() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "ID numérico de la entidad en la escena viva" },
            "script": { "type": "string", "description": "Nombre simple o completo del script a inspeccionar (sin él, todos los de la entidad)" },
            "path": { "type": "string", "description": "Ruta de campos/propiedades con puntos desde el script (p. ej. \"ammo.currentAmmo\"); sin ella devuelve campos, propiedades y eventos" },
            "event": { "type": "string", "description": "Evento C# a vigilar (con action watch/count/clear), sobre el script o sobre el objeto de path" },
            "action": { "type": "string", "enum": ["inspect", "watch", "count", "clear"], "description": "inspect (defecto) lee estado; watch suscribe un contador al evento; count lo lee; clear lo retira y devuelve el total" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_scripts_list() -> Value {
    json!({ "type": "object", "properties": {}, "required": [] })
}

fn schema_glass_scripts_compile() -> Value {
    json!({ "type": "object", "properties": {}, "required": [] })
}

fn handler_glass_inspect_spatial(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let center = match args.get("center").and_then(|v| v.as_array()) {
        Some(a) if a.len() == 3 => {
            let mut c = [0.0f64; 3];
            for (k, comp) in a.iter().enumerate() {
                match comp.as_f64() {
                    Some(x) if x.is_finite() => c[k] = x,
                    _ => {
                        return McpResponse::invalid_params(
                            None,
                            &format!("center[{}] debe ser un número finito", k),
                        )
                    }
                }
            }
            c
        }
        _ => {
            return McpResponse::invalid_params(
                None,
                "glass_inspect_spatial requiere 'center' como [x, y, z] finito",
            )
        }
    };

    let radius = match args.get("radius").and_then(|v| v.as_f64()) {
        Some(r) if r.is_finite() && r > 0.0 => r,
        _ => {
            return McpResponse::invalid_params(
                None,
                "'radius' debe ser un número finito mayor que cero",
            )
        }
    };

    let limit = match args.get("limit") {
        None => 50usize,
        Some(v) => {
            let n = match v.as_i64() {
                Some(n) => n,
                None => {
                    return McpResponse::invalid_params(
                        None,
                        "'limit' debe ser un entero",
                    )
                }
            };
            if n <= 0 {
                return McpResponse::invalid_params(
                    None,
                    "'limit' debe ser un entero positivo",
                );
            }
            (n as usize).min(500)
        }
    };

    let radio2 = radius * radius;
    let mut halladas: Vec<(f64, u64, String, [f32; 3])> = Vec::new();
    for e in &ctx.scene.entities {
        let p = e.transform.position;
        let dx = p[0] as f64 - center[0];
        let dy = p[1] as f64 - center[1];
        let dz = p[2] as f64 - center[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 <= radio2 {
            halladas.push((d2.sqrt(), e.id, e.name.clone(), p));
        }
    }
    let total = halladas.len();
    halladas.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    halladas.truncate(limit);

    let items: Vec<serde_json::Value> = halladas
        .iter()
        .map(|(d, eid, nombre, p)| {
            json!({
                "id": eid,
                "name": nombre,
                "position": [p[0], p[1], p[2]],
                "distance": (d * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    let pretty = serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string());
    let texto = format!(
        "Centro: [{}, {}, {}] | Radio: {} | Encontradas: {}\n{}",
        center[0], center[1], center[2], radius, total, pretty
    );
    McpResponse::success(None, json!({"content":[{"type":"text","text": texto}]}))
}

fn handler_glass_list_portals(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let mut portals = Vec::new();
    for entity in ctx.scene.entities.iter() {
        if let Some(portal) = &entity.portal {
            let partner_id = ctx
                .scene
                .entities
                .iter()
                .find(|other| {
                    other.id != entity.id
                        && other
                            .portal
                            .as_ref()
                            .map(|p| p.pair == portal.pair)
                            .unwrap_or(false)
                })
                .map(|other| other.id);
            let position = entity.transform.position;
            portals.push(json!({
                "entity_id": entity.id,
                "name": entity.name,
                "pair": portal.pair,
                "width": portal.width,
                "height": portal.height,
                "position": [position[0], position[1], position[2]],
                "partner_id": partner_id
            }));
        }
    }
    let count = portals.len();
    let payload = json!({"portals": portals, "count": count});
    let pretty = serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|_| payload.to_string());
    McpResponse::success(None, json!({"content":[{"type":"text","text": pretty}]}))
}

fn handler_glass_frame_timing(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let snap = glass_core::profiling::frame_timing_snapshot();
    let mut datos = serde_json::to_value(snap).unwrap_or(json!({}));
    if snap.samples == 0 {
        if let serde_json::Value::Object(ref mut mapa) = datos {
            mapa.insert(
                "note".to_string(),
                json!("sin muestras: ningún frame registrado en este proceso (modo MCP headless o motor aún sin frames)"),
            );
        }
    }
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

fn handler_glass_application_info(ctx: &mut ToolCtx<'_>) -> McpResponse {
    if let Some(valor_bruto) = ctx.args.get("target_frame_rate") {
        match valor_bruto.as_i64() {
            Some(valor) => {
                glass_scripting::app_info::set_target_frame_rate(valor as i32);
            }
            None => {
                return McpResponse::error(
                    None,
                    -32602,
                    "target_frame_rate debe ser un entero".to_string(),
                );
            }
        }
    }

    let info = glass_scripting::app_info::application_info();

    let os = std::env::consts::OS;
    let base_plataforma = match os {
        "macos" => "OSX",
        "windows" => "Windows",
        _ => "Linux",
    };
    let es_editor = glass_scripting::app_info::is_editor_host();
    let plataforma = format!(
        "{}{}",
        base_plataforma,
        if es_editor { "Editor" } else { "Player" }
    );

    let (product_name, company_name, version, data_path, project_root, scenes_in_build, project_target_fps) =
        match &info {
            Some(i) => (
                json!(i.product_name),
                json!(i.company_name),
                json!(i.version),
                json!(i.data_path),
                json!(i.project_root),
                json!(i.scenes_in_build),
                json!(i.target_fps),
            ),
            None => (
                serde_json::Value::Null,
                serde_json::Value::Null,
                serde_json::Value::Null,
                serde_json::Value::Null,
                serde_json::Value::Null,
                serde_json::Value::Null,
                serde_json::Value::Null,
            ),
        };

    let datos = json!({
        "proyecto": info.is_some(),
        "product_name": product_name,
        "company_name": company_name,
        "version": version,
        "data_path": data_path,
        "project_root": project_root,
        "scenes_in_build": scenes_in_build,
        "project_target_fps": project_target_fps,
        "is_playing": glass_scripting::app_info::is_playing(),
        "is_editor": es_editor,
        "platform": plataforma,
        "target_frame_rate": glass_scripting::app_info::target_frame_rate(),
        "effective_target_fps": glass_scripting::app_info::effective_target_fps(),
    });

    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

fn handler_glass_destroy_immediate_probe(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_destroy_immediate_probe necesita el editor en vivo (Object.DestroyImmediate corre en el host de scripts de la app)",
    )
}

fn handler_glass_lifecycle_probe(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_lifecycle_probe necesita el editor en vivo (el ciclo de vida corre en el host de scripts de la app)",
    )
}

fn handler_glass_nucleo_probe(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_nucleo_probe necesita el editor en vivo (el núcleo de fachada corre en el host de scripts de la app)",
    )
}

fn handler_glass_screenshot_probe(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_screenshot_probe necesita el editor en vivo (ScreenCapture corre en el host de scripts de la app)",
    )
}

fn handler_glass_queue_submit(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let Some(lista) = args.get("commands").and_then(|v| v.as_array()) else {
        return McpResponse::invalid_params(None, "Field 'commands' is required");
    };
    if lista.is_empty() {
        return McpResponse::invalid_params(None, "Field 'commands' must not be empty");
    }
    let mut preparados: Vec<(String, serde_json::Value)> = Vec::new();
    for c in lista {
        let Some(tool) = c.get("tool").and_then(|v| v.as_str()) else {
            return McpResponse::invalid_params(
                None,
                "Cada comando necesita su 'tool'",
            );
        };
        if !crate::server::is_mutating_tool(tool) {
            return McpResponse::error(
                None,
                -32008,
                format!("'{tool}' no es una tool mutante encolable"),
            );
        }
        preparados.push((
            tool.to_string(),
            c.get("args").cloned().unwrap_or(json!({})),
        ));
    }
    let ids: Vec<u64> = preparados
        .iter()
        .map(|(tool, a)| ctx.server.queue.submit(tool, a.clone()))
        .collect();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "command_ids": ids,
                    "note": "Encolados en orden; el bucle los ejecuta en la siguiente pasada. Estado con glass_queue_status."
                }))
                .unwrap()
            }]
        }),
    )
}

fn handler_glass_queue_status(ctx: &mut ToolCtx<'_>) -> McpResponse {
    if let Some(cid) = ctx.args.get("command_id").and_then(|v| v.as_u64()) {
        match ctx.server.queue.status(cid) {
            Some(c) => {
                let datos = crate::queue::command_json(&c);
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
            None => McpResponse::error(None, -32004, "Command not found"),
        }
    } else {
        let (pendientes, hechos, errores, total, pasada) = ctx.server.queue.summary();
        let recientes: Vec<serde_json::Value> = ctx
            .server
            .queue
            .recent(10)
            .iter()
            .map(crate::queue::command_json)
            .collect();
        let datos = json!({
            "pending": pendientes,
            "done": hechos,
            "errors": errores,
            "total": total,
            "current_pass": pasada,
            "pump_alive": ctx.server.queue.pump_alive(),
            "recent": recientes,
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
}

fn handler_glass_particle_emitter(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };
    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    if ent.particles.is_none() {
        ent.particles = Some(crate::scene::ParticleEmitterData::default());
        if !ent.components.iter().any(|c| c == "ParticleEmitter") {
            ent.components.push("ParticleEmitter".to_string());
        }
    }
    let d = ent.particles.as_mut().unwrap();
    let num = |args: &serde_json::Value, k: &str| args.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let arr3 = |args: &serde_json::Value, k: &str| -> Option<[f32; 3]> {
        args.get(k).and_then(|v| v.as_array()).and_then(|a| {
            if a.len() == 3 {
                Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32])
            } else { None }
        })
    };
    let arr2 = |args: &serde_json::Value, k: &str| -> Option<[f32; 2]> {
        args.get(k).and_then(|v| v.as_array()).and_then(|a| {
            if a.len() == 2 {
                Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
            } else { None }
        })
    };
    let arr4 = |args: &serde_json::Value, k: &str| -> Option<[f32; 4]> {
        args.get(k).and_then(|v| v.as_array()).and_then(|a| {
            if a.len() == 4 {
                Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32])
            } else { None }
        })
    };
    if let Some(v) = num(&args, "rate") { d.rate = v.max(0.0); }
    if let Some(v) = args.get("max_particles").and_then(|v| v.as_u64()) { d.max_particles = (v as usize).max(1); }
    if let Some(v) = arr2(&args, "lifetime") { d.lifetime = v; }
    if let Some(v) = arr2(&args, "start_speed") { d.start_speed = v; }
    if let Some(v) = arr2(&args, "start_size") { d.start_size = v; }
    if let Some(v) = arr3(&args, "gravity") { d.gravity = v; }
    if let Some(v) = num(&args, "drag") { d.drag = v.max(0.0); }
    if let Some(v) = args.get("shape").and_then(|v| v.as_str()) { d.shape = v.to_string(); }
    if let Some(v) = num(&args, "shape_radius") { d.shape_radius = v.max(0.0); }
    if let Some(v) = arr3(&args, "shape_extents") { d.shape_extents = v; }
    if let Some(v) = num(&args, "cone_angle") { d.cone_angle = v.clamp(0.0, 180.0); }
    if let Some(v) = args.get("local_space").and_then(|v| v.as_bool()) { d.local_space = v; }
    if let Some(v) = arr4(&args, "color_start") { d.color_start = v; }
    if let Some(v) = arr4(&args, "color_end") { d.color_end = v; }
    if let Some(v) = num(&args, "size_end_factor") { d.size_end_factor = v.max(0.0); }
    if let Some(v) = arr2(&args, "rotation_speed") { d.rotation_speed = v; }
    if let Some(v) = args.get("stretched").and_then(|v| v.as_bool()) { d.stretched = v; }
    if let Some(v) = num(&args, "stretch_factor") { d.stretch_factor = v.max(0.0); }
    if let Some(v) = args.get("seed").and_then(|v| v.as_u64()) { d.seed = v as u32; }
    if let Some(v) = args.get("playing").and_then(|v| v.as_bool()) { d.playing = v; }
    let datos = serde_json::to_value(&*d).unwrap_or(json!({}));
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

fn handler_glass_particle_emit(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };
    if !ctx.scene.entities.iter().any(|e| e.id == entity_id && e.particles.is_some()) {
        return McpResponse::error(None, -32004, "Entity not found or has no particle emitter");
    }
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let cmd = match action {
        "play" => glass_particles::ParticleCommand::Play(entity_id),
        "stop" => glass_particles::ParticleCommand::Stop(entity_id),
        "burst" => {
            let n = args.get("count").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
            glass_particles::ParticleCommand::Burst(entity_id, n)
        }
        _ => return McpResponse::invalid_params(None, "Field 'action' must be play|stop|burst"),
    };
    glass_particles::push_command(cmd);
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!("Comando {action} encolado para la entidad {entity_id}; se aplica en el siguiente frame")
            }]
        }),
    )
}

fn handler_glass_particle_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let s = glass_core::particle_stats::snapshot();
    let datos = json!({
        "alive": s.alive,
        "emitters": s.emitters,
        "draws": s.draws,
        "sim_micros": s.sim_micros,
        "overdraw": s.overdraw,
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

fn handler_glass_simulate_player(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let action = match ctx.args.get("action").and_then(|a| a.as_str()) {
        Some(a) => a,
        None => return McpResponse::invalid_params(None, "Field 'action' is required ('move_forward', 'jump', 'step_climb', 'query')"),
    };

    let steps = ctx.args.get("steps").and_then(|s| s.as_u64()).unwrap_or(30);
    if steps > crate::server::MAX_SIMULATION_STEPS {
        return McpResponse::invalid_params(None, "Field 'steps' exceeds the maximum of 3600 (60 s at 60 Hz)");
    }
    let steps = steps as usize;

    let player_body_opt = *ctx.server.player_body.lock().unwrap();
    let phys_arc = ctx.server.get_physics();
    let audio_sys = ctx.server.get_audio();

    let mut triggered_sounds = Vec::new();

    let (initial_pos, final_pos, climbed_step1, climbed_step2) = {
        let mut phys = phys_arc.lock().unwrap();

        let body = match player_body_opt {
            Some(b) => b,
            None => {
                return McpResponse::error(None, -32002, "No hay ningún cuerpo de jugador activo en la física. Ejecute 'glass_setup_platformer_scene' primero.");
            }
        };

        let start_tf = phys.get_transform(body).unwrap_or_default();

        match action {
            "jump" => {
                phys.apply_impulse(body, [0.0, 7.2, 0.0]);
                audio_sys.play_3d("beep_880", start_tf.position, 1.0, 1.2, false);
                triggered_sounds.push("beep_880 (Salto)");
            }
            "move_forward" => {
                phys.apply_force(body, [45.0, 0.0, 0.0]);
            }
            "step_climb" => {
                phys.apply_impulse(body, [3.2, 7.5, 0.0]);
                audio_sys.play_3d("beep_880", start_tf.position, 1.0, 1.3, false);
                triggered_sounds.push("beep_880 (Salto de escalada)");
            }
            "query" => {}
            _ => {
                return McpResponse::invalid_params(None, &format!("Acción desconocida '{}'", action));
            }
        }

        for _ in 0..steps {
            phys.step(0.016667);
        }

        let end_tf = phys.get_transform(body).unwrap_or_default();

        let climbed1 = end_tf.position[0] >= 2.0 && end_tf.position[0] <= 4.0 && end_tf.position[1] >= 1.4;
        let climbed2 = end_tf.position[0] >= 5.0 && end_tf.position[0] <= 7.0 && end_tf.position[1] >= 2.4;

        if (climbed1 || climbed2) && action != "query" {
            audio_sys.play_3d("beep_440", end_tf.position, 1.0, 1.0, false);
            triggered_sounds.push("beep_440 (Aterrizaje en plataforma)");
        }

        (start_tf.position, end_tf.position, climbed1, climbed2)
    };

    for ent in &mut ctx.scene.entities {
        if ent.name.contains("Player") {
            ent.transform.position = final_pos;
        }
    }

    let mut obstacle_status = "En el suelo plano (Y ~ 0.5 - 1.0m)";
    if climbed_step2 {
        obstacle_status = "¡SUBIDO A LA PLATAFORMA ELEVADA STEP 2! (Y >= 2.4m, Escalada Completa)";
    } else if climbed_step1 {
        obstacle_status = "¡SUBIDO A LA PLATAFORMA STEP 1! (Y >= 1.4m, Escalón 1 Superado)";
    }

    let result_text = format!(
        "Simulación de Acción MCP '{}' ({} pasos físicos):\n\
        - Posición Inicial: [X:{:.2}, Y:{:.2}, Z:{:.2}]\n\
        - Posición Final:   [X:{:.2}, Y:{:.2}, Z:{:.2}]\n\
        - Estado de Escalada / Obstáculos: {}\n\
        - Sonidos Disparados: {:?}",
        action, steps,
        initial_pos[0], initial_pos[1], initial_pos[2],
        final_pos[0], final_pos[1], final_pos[2],
        obstacle_status, triggered_sounds
    );

    log::info!("MCP glass_simulate_player: {}", result_text);

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": result_text
                }
            ],
            "position": final_pos,
            "climbed_step1": climbed_step1,
            "climbed_step2": climbed_step2,
            "audio_triggered": triggered_sounds
        }),
    )
}

fn handler_glass_get_input_axes(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let mut defs = glass_scripting::input_axes::axis_defs();
    let mut fuente = "registro del motor en vivo";
    if defs.is_empty() {
        if let Ok(texto) = std::fs::read_to_string("assets/input_axes.json") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&texto) {
                if let Some(arr) = v.get("axes") {
                    if let Ok(d) = serde_json::from_value::<
                        Vec<glass_scripting::input_axes::InputAxisDef>,
                    >(arr.clone())
                    {
                        defs = d;
                        fuente = "assets/input_axes.json";
                    }
                }
            }
        }
    }
    if defs.is_empty() {
        defs = glass_scripting::input_axes::default_input_axes();
        fuente = "valores por defecto (sin archivo ni registro)";
    }
    let texto = serde_json::to_string_pretty(&defs).unwrap_or_default();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Ejes de entrada configurados ({}; fuente: {}):\n{}",
                    defs.len(),
                    fuente,
                    texto
                )
            }]
        }),
    )
}

/// Bloque cursor de `glass_input_state`: campos exactos que la
/// pasada limpia transcribe (pedido vs efectivo vs grab real,
/// visible comandada, foco y contadores winit).
fn cursor_json(cur: &glass_scripting::bridge::CursorObservabilidad) -> Value {
    let nombre_modo = |m: i32| match m {
        1 => "locked",
        2 => "confined",
        _ => "none",
    };
    json!({
        "requested_mode": nombre_modo(cur.solicitado_modo),
        "requested_visible": cur.solicitado_visible,
        "effective_mode": nombre_modo(cur.efectivo_modo),
        "commanded_visible": cur.visible_comandado,
        "grab_actual": cur.grab_actual.map(nombre_modo),
        "grab_error": cur.grab_error,
        "mismatch": cur.mismatch(),
        "released_by_escape": cur.liberado_escape,
        "window_focused": cur.ventana_enfocada,
        "focus_changes": cur.cambios_foco,
        "winit_keyboard_events": cur.eventos_teclado,
        "winit_mouse_button_events": cur.eventos_raton,
        "winit_mouse_motion_events": cur.eventos_movimiento,
        "grab_changes": cur.cambios_grab,
        "last_reason": cur.ultimo_motivo,
    })
}

fn handler_glass_input_state(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let st = glass_scripting::get_input_state();
    let nombres = |mask: [u64; 2]| -> Vec<&'static str> {
        (0..glass_scripting::input_axes::KEY_COUNT)
            .filter(|i| mask[i / 64] & (1u64 << (i % 64)) != 0)
            .filter_map(glass_scripting::input_axes::key_name_for_index)
            .collect()
    };
    let defs = glass_scripting::input_axes::axis_defs();
    let ejes: Vec<Value> = defs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            json!({
                "name": d.name,
                "value": st.axes.get(i).copied().unwrap_or(0.0),
                "raw": st.axes_raw.get(i).copied().unwrap_or(0.0),
                "button": st.buttons & (1u32 << i.min(31)) != 0,
            })
        })
        .collect();
    let cur = glass_scripting::bridge::cursor_observabilidad();
    let texto = serde_json::to_string_pretty(&json!({
        "cursor": cursor_json(&cur),
        "move_x": st.move_x,
        "move_z": st.move_z,
        "jump": st.jump,
        "run": st.run,
        "camera": st.camera,
        "keys_held": nombres(st.keys_held),
        "keys_down": nombres(st.keys_down),
        "keys_up": nombres(st.keys_up),
        "mouse_buttons": st.mouse_buttons,
        "mouse_buttons_down": st.mouse_buttons_down,
        "mouse_buttons_up": st.mouse_buttons_up,
        "mouse_x": st.mouse_x,
        "mouse_y": st.mouse_y,
        "mouse_delta_x": st.mouse_delta_x,
        "mouse_delta_y": st.mouse_delta_y,
        "axes": ejes,
    }))
    .unwrap_or_default();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!("Estado de entrada en vivo (último frame publicado):\n{texto}")
            }]
        }),
    )
}

fn handler_glass_set_ui_text(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => {
            return McpResponse::invalid_params(None, "Field 'entity_id' is required")
        }
    };
    let texto = match args.get("text").and_then(|n| n.as_str()) {
        Some(v) => v.to_string(),
        None => {
            return McpResponse::invalid_params(None, "Field 'text' is required")
        }
    };
    if texto.chars().count() > 4096 {
        return McpResponse::invalid_params(None, "Field 'text' is too long");
    }
    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    match ent.ui_text.as_mut() {
        Some(t) => {
            t.text = texto.clone();
        }
        None => {
            let t = glass_core::UITextData {
                text: texto.clone(),
                ..Default::default()
            };
            ent.ui_text = Some(t);
            if !ent.components.iter().any(|c| c == "Text") {
                ent.components.push("Text".to_string());
            }
        }
    }
    log::info!(
        "MCP glass_set_ui_text: entidad #{} texto actualizado",
        entity_id
    );
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!("Texto UI de la entidad #{}: '{}'", entity_id, texto)
            }]
        }),
    )
}

fn handler_glass_find_entities(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let args = ctx.args;
    let filtro_nombre: Option<String> = match args.get("name") {
        Some(v) => match v.as_str() {
            Some(s) => Some(s.to_lowercase()),
            None => {
                return McpResponse::invalid_params(None, "El campo 'name' debe ser string")
            }
        },
        None => None,
    };
    let filtro_componente: Option<String> = match args.get("component") {
        Some(v) => match v.as_str() {
            Some(s) => Some(s.to_string()),
            None => {
                return McpResponse::invalid_params(None, "El campo 'component' debe ser string")
            }
        },
        None => None,
    };

    let mut coincidencias: Vec<_> = ctx
        .scene
        .entities
        .iter()
        .filter(|e| {
            let ok_nombre = match &filtro_nombre {
                Some(f) => e.name.to_lowercase().contains(f.as_str()),
                None => true,
            };
            let ok_componente = match &filtro_componente {
                Some(f) => e.components.iter().any(|c| c == f),
                None => true,
            };
            ok_nombre && ok_componente
        })
        .collect();
    coincidencias.sort_by_key(|e| e.id);

    let entidades: Vec<_> = coincidencias
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "name": e.name.clone(),
                "active": e.active,
                "parent": e.parent,
                "components": e.components.clone(),
            })
        })
        .collect();
    let payload = json!({
        "count": entidades.len(),
        "entities": entidades,
    });
    let texto = serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|_| payload.to_string());
    McpResponse::success(None, json!({
        "content": [{ "type": "text", "text": texto }]
    }))
}

fn handler_glass_console_log(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_console_log necesita el editor en vivo (la consola es del layout de la app)",
    )
}

fn handler_glass_resources_load(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_resources_load necesita el editor en vivo (Resources.Load corre en el host de scripts de la app)",
    )
}

fn handler_glass_instance_id(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_instance_id necesita el editor en vivo (GetInstanceID corre en el host de scripts de la app)",
    )
}

fn handler_glass_instantiate(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_instantiate necesita el editor en vivo (Object.Instantiate corre en el host de scripts de la app)",
    )
}

fn handler_glass_script_inspect(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        "glass_script_inspect necesita el editor en vivo (la inspección corre en el host de scripts de la app)",
    )
}

fn handler_glass_scripts_list(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(csproj) = crate::server::fachada_csproj() else {
        return McpResponse::error(
            None,
            -32004,
            "No se encontró la fachada GlassEngine.Core.csproj (GLASS_FACADE_CSPROJ o junto al ejecutable)",
        );
    };
    let dir = csproj.parent().unwrap_or(std::path::Path::new("."));
    let archivos = crate::server::listar_clases_cs(dir);
    let total_clases: usize =
        archivos.iter().map(|(_, c)| c.len()).sum();
    let total_scripts: usize = archivos
        .iter()
        .flat_map(|(_, c)| c.iter())
        .filter(|(_, es)| *es)
        .count();
    let payload = json!({
        "project": csproj.to_string_lossy(),
        "files": archivos
            .iter()
            .map(|(rel, clases)| {
                json!({
                    "file": rel,
                    "classes": clases
                        .iter()
                        .map(|(n, es)| json!({ "name": n, "is_script": es }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
        "total_classes": total_clases,
        "total_scripts": total_scripts,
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

fn handler_glass_scripts_compile(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(csproj) = crate::server::fachada_csproj() else {
        return McpResponse::error(
            None,
            -32004,
            "No se encontró la fachada GlassEngine.Core.csproj (GLASS_FACADE_CSPROJ o junto al ejecutable)",
        );
    };
    let dotnet = std::env::var("GLASS_DOTNET")
        .unwrap_or_else(|_| "dotnet".to_string());
    let t0 = std::time::Instant::now();
    let salida = std::process::Command::new(&dotnet)
        .args(["build", "--nologo", "-v", "q"])
        .arg(&csproj)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .output();
    match salida {
        Ok(out) => {
            let texto = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let mut errores: Vec<String> = texto
                .lines()
                .filter(|l| l.contains("error CS"))
                .map(|l| l.trim().to_string())
                .collect();
            errores.dedup();
            errores.truncate(50);
            let payload = json!({
                "success": out.status.success(),
                "duration_ms": t0.elapsed().as_millis(),
                "errors": errores,
            });
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&payload)
                            .unwrap_or_default()
                    }]
                }),
            )
        }
        Err(e) => McpResponse::error(
            None,
            -32004,
            format!("No se pudo ejecutar dotnet ({dotnet}): {e}"),
        ),
    }
}

/// Definiciones de las tools de la familia resto (P8).
pub static DEFS_RESTO: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_inspect_spatial",
        descripcion: r#"Lista las entidades cuyo transform está dentro de un radio alrededor de un punto, ordenadas por distancia ascendente y truncadas al límite indicado."#,
        input_schema: schema_glass_inspect_spatial,
        handler: handler_glass_inspect_spatial,
        mutante: false,
        orden: 77,
    },
    ToolDef {
        nombre: "glass_list_portals",
        descripcion: r#"Lista las entidades con componente Portal de la escena: su id, nombre, pareja (pair), tamaño y posición, y el id de la entidad pareja con el mismo pair (o null si no tiene pareja en la escena)."#,
        input_schema: schema_glass_list_portals,
        handler: handler_glass_list_portals,
        mutante: false,
        orden: 79,
    },
    ToolDef {
        nombre: "glass_frame_timing",
        descripcion: r#"Devuelve las estadísticas de tiempo por fase de frame (update, física, render, present y GPU del pase principal) sobre las últimas 240 muestras registradas por el motor en este proceso: media, p95 y máximo por fase. En modo MCP headless, sin motor gráfico en el proceso, no hay muestras y la respuesta lo declara."#,
        input_schema: schema_glass_frame_timing,
        handler: handler_glass_frame_timing,
        mutante: false,
        orden: 80,
    },
    ToolDef {
        nombre: "glass_application_info",
        descripcion: r#"Devuelve la información del proyecto abierto (nombre, compañía, versión, rutas dataPath y raíz, escenas del build), el estado Play en vivo, si el anfitrión es el editor, la plataforma derivada (Windows/Linux/OSX × Editor/Player según SO del proceso y anfitrión), el targetFrameRate vigente y el ritmo efectivo que honra el bucle. Acepta el argumento opcional target_frame_rate (entero) para fijar el tope de fotogramas de los scripts (−1 = defecto del proyecto)."#,
        input_schema: schema_glass_application_info,
        handler: handler_glass_application_info,
        mutante: false,
        orden: 81,
    },
    ToolDef {
        nombre: "glass_destroy_immediate_probe",
        descripcion: r#"Ejercita Object.DestroyImmediate real a través de la fachada en vivo: destruye en el acto un GameObject, un Component y un ScriptableObject, comprueba que GameObject.Find y GetComponent ya no los encuentran, que la conversión a bool da false (fake-null), que una segunda destrucción es no-op, y que destruir el Transform de un GameObject se rechaza con log de error sin afectar al resto del objeto. Devuelve los hechos medidos en JSON. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_destroy_immediate_probe,
        handler: handler_glass_destroy_immediate_probe,
        mutante: false,
        orden: 82,
    },
    ToolDef {
        nombre: "glass_screenshot_probe",
        descripcion: r#"Ejercita la captura de pantalla real a través de la fachada en vivo (PS-6): ScreenCapture.CaptureScreenshotAsTexture sobre el último frame de juego publicado por el motor, escalado a miniatura 256x256 con RenderTexture + Graphics.SetRenderTarget + GL.LoadPixelMatrix/Clear + Graphics.DrawTexture + ReadPixels + Compress (la receta de guardado de NeoFPS), y devuelve dimensiones, secuencia del frame, muestras de color y hash de la miniatura en JSON. Sin frame publicado (editor sin Play) devuelve ok=false con el motivo, nunca una imagen sintética. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_screenshot_probe,
        handler: handler_glass_screenshot_probe,
        mutante: false,
        orden: 108,
    },
    ToolDef {
        nombre: "glass_lifecycle_probe",
        descripcion: r#"Ejercita el ciclo de vida de MonoBehaviour añadidos por código y el clonado de Instantiate a través de la fachada en vivo (PS-7): AddComponent en objeto activo (Awake/OnEnable síncronos, métodos mágicos privados), alternancia enabled/SetActive (OnDisable/OnEnable), Awake diferido en objeto inactivo hasta activarlo, clon con Instantiate (componentes de código clonados, campos copiados, referencia interna remapeada al clon y externa compartida, Awake del clon antes de devolver) y OnDestroy del subárbol al destruir. Devuelve los hechos medidos en JSON, incluido is_playing: fuera de Play los contadores quedan a cero, como en Unity. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_lifecycle_probe,
        handler: handler_glass_lifecycle_probe,
        mutante: false,
        orden: 109,
    },
    ToolDef {
        nombre: "glass_nucleo_probe",
        descripcion: r#"Ejercita los huecos de fachada núcleo a través de la fachada en vivo (frente núcleo): GameObject.layer por el puente nativo (escritura, lectura y acotado 0-31), orden entre hermanos (SetAsFirst/LastSibling y GetSiblingIndex), root/IsChildOf, Plane (distancia, punto cercano y Raycast), Mathf.SmoothDamp, Quaternion.Euler(Vector3), proyecciones de Camera con round-trip WorldToViewport/ViewportToWorld y rayo central, RectTransform.rect/GetLocalCorners, TryGetComponent/CompareTag, TextAsset, flanco consistente de Input.GetKeyDown, valores por defecto de AudioSource y registro/cancelación de Invoke. Devuelve los hechos medidos en JSON. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_nucleo_probe,
        handler: handler_glass_nucleo_probe,
        mutante: false,
        orden: 110,
    },
    ToolDef {
        nombre: "glass_queue_submit",
        descripcion: r#"Encola un lote de comandos MUTANTES para que el bucle del motor los ejecute en orden (Fase 8), sin esperar: devuelve los command_ids asignados. Las tools de consulta, las de la propia cola y las desconocidas se rechazan sin encolar nada."#,
        input_schema: schema_glass_queue_submit,
        handler: handler_glass_queue_submit,
        mutante: false,
        orden: 64,
    },
    ToolDef {
        nombre: "glass_queue_status",
        descripcion: r#"Estado de la Command Queue (Fase 8): con command_id, el registro completo de ese comando (estado, pasada de ejecución, resultado o error); sin él, el resumen y los últimos 10 comandos."#,
        input_schema: schema_glass_queue_status,
        handler: handler_glass_queue_status,
        mutante: false,
        orden: 65,
    },
    ToolDef {
        nombre: "glass_particle_emitter",
        descripcion: r#"Crea o configura el emisor de partículas de una entidad (Fase 8P): sin campos de configuración devuelve el actual; con ellos, los aplica sobre el dato de escena (la app reinicia el pool con la configuración nueva). Campos: rate, max_particles, lifetime [min,max], start_speed, start_size, gravity [x,y,z], drag, shape (point|sphere|box|cone), shape_radius, shape_extents, cone_angle, local_space, color_start, color_end, size_end_factor, rotation_speed, stretched, stretch_factor, seed, playing."#,
        input_schema: schema_glass_particle_emitter,
        handler: handler_glass_particle_emitter,
        mutante: true,
        orden: 66,
    },
    ToolDef {
        nombre: "glass_particle_emit",
        descripcion: r#"Control de un emisor de partículas en runtime (Fase 8P): action play|stop|burst (burst emite 'count' partículas al momento). El comando viaja a la app por la cola de comandos del sistema y se aplica en el siguiente frame."#,
        input_schema: schema_glass_particle_emit,
        handler: handler_glass_particle_emit,
        mutante: true,
        orden: 67,
    },
    ToolDef {
        nombre: "glass_particle_stats",
        descripcion: r#"Presupuestos del sistema de partículas (Fase 8P): partículas vivas, emisores activos, draws del último frame, coste de simulación en microsegundos y overdraw estimado."#,
        input_schema: schema_glass_particle_stats,
        handler: handler_glass_particle_stats,
        mutante: false,
        orden: 68,
    },
    ToolDef {
        nombre: "glass_simulate_player",
        descripcion: r#"Simula acciones físicas del cubo jugador 3D: desplazarse ('move_forward'), saltar ('jump'), escalar obstáculos ('step_climb') o consultar estado ('query')."#,
        input_schema: schema_glass_simulate_player,
        handler: handler_glass_simulate_player,
        mutante: false,
        orden: 70,
    },
    ToolDef {
        nombre: "glass_get_input_axes",
        descripcion: r#"Devuelve los ejes de entrada configurados (Input Manager): nombre, teclas, gravity, dead, sensitivity, snap e invert."#,
        input_schema: schema_glass_get_input_axes,
        handler: handler_glass_get_input_axes,
        mutante: false,
        orden: 72,
    },
    ToolDef {
        nombre: "glass_input_state",
        descripcion: r#"Devuelve el estado de entrada en vivo del último frame publicado por la app: teclas mantenidas/pulsadas/soltadas por nombre canónico, botones y posición/delta del ratón, ejes configurables con valor y botón, move_x/move_z/jump/run/camera y bloque cursor (modo solicitado/efectivo, grab realmente conseguido con mismatch si Locked cayó a Confined o es desconocido, liberado por Escape, foco de ventana y contadores). Para diagnosticar si una tecla o clic llega al motor durante Play y si el cursor está capturado de verdad."#,
        input_schema: schema_glass_input_state,
        handler: handler_glass_input_state,
        mutante: false,
        orden: 294,
    },
    ToolDef {
        nombre: "glass_set_ui_text",
        descripcion: r#"Pone el texto del componente UIText de una entidad del Canvas (lo crea con valores por defecto si la entidad no lo tiene)."#,
        input_schema: schema_glass_set_ui_text,
        handler: handler_glass_set_ui_text,
        mutante: true,
        orden: 75,
    },
    ToolDef {
        nombre: "glass_find_entities",
        descripcion: r#"Busca entidades por nombre (subcadena, insensible a mayúsculas) o por componente."#,
        input_schema: schema_glass_find_entities,
        handler: handler_glass_find_entities,
        mutante: false,
        orden: 49,
    },
    ToolDef {
        nombre: "glass_console_log",
        descripcion: r#"Lee las últimas entradas de la consola del editor (la del panel inferior), con filtros opcionales por nivel y por texto. La sirve la app en vivo."#,
        input_schema: schema_glass_console_log,
        handler: handler_glass_console_log,
        mutante: true,
        orden: 53,
    },
    ToolDef {
        nombre: "glass_resources_load",
        descripcion: r#"Carga un activo de datos (ScriptableObject) por Resources.Load con la ruta de Resources (sin extensión, p. ej. "Ajustes/Audio") contra el proyecto abierto en el editor en vivo y devuelve un snapshot JSON de la instancia compartida: tipo, nombre y campos serializados ya poblados desde el asset (las referencias a otros activos salen como {"$scriptable": "<Tipo>"}). Si la ruta no existe o el activo no es cargable devuelve error. La carga usa la misma caché que el juego: lo cargado aquí es la misma instancia que verán los scripts. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_resources_load,
        handler: handler_glass_resources_load,
        mutante: true,
        orden: 17,
    },
    ToolDef {
        nombre: "glass_instance_id",
        descripcion: r#"Devuelve el GetInstanceID() real de UnityEngine.Object para la entidad dada (el ID entero único y estable de la sesión; la primera consulta lo asigna). Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_instance_id,
        handler: handler_glass_instance_id,
        mutante: true,
        orden: 18,
    },
    ToolDef {
        nombre: "glass_instantiate",
        descripcion: r#"Clona una entidad viva con todo su subárbol por el Object.Instantiate real de la fachada (la copia nace como hermana o bajo parent_id conservando el transform local del original respecto al padre) y devuelve la entidad copia y su instance ID. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_instantiate,
        handler: handler_glass_instantiate,
        mutante: true,
        orden: 19,
    },
    ToolDef {
        nombre: "glass_script_inspect",
        descripcion: r#"Inspecciona los scripts C# vivos de una entidad por reflexión en el host de scripts, como mirar el Inspector en Play: sin path devuelve campos, propiedades y eventos de cada script (o solo el nombrado en script); con path (p. ej. "ammo.currentAmmo") devuelve ese valor. Con action watch/count/clear y event vigila un evento C# real del script (o del objeto de path) contando invocaciones y guardando los últimos argumentos, sin tocar el código del juego. Mutante: pasa por la cola de la app (APP_EXEC)."#,
        input_schema: schema_glass_script_inspect,
        handler: handler_glass_script_inspect,
        mutante: true,
        orden: 293,
    },
    ToolDef {
        nombre: "glass_scripts_list",
        descripcion: r#"Lista las clases C# de la fachada (managed/GlassEngine.Core) con su archivo, marcando cuáles son scripts (derivan de GlassBehaviour/MonoBehaviour) asignables al componente Script."#,
        input_schema: schema_glass_scripts_list,
        handler: handler_glass_scripts_list,
        mutante: false,
        orden: 56,
    },
    ToolDef {
        nombre: "glass_scripts_compile",
        descripcion: r#"Compila de verdad la fachada y sus scripts con dotnet build y devuelve success y los errores CS extraídos. Es la compilación que luego carga el motor."#,
        input_schema: schema_glass_scripts_compile,
        handler: handler_glass_scripts_compile,
        mutante: true,
        orden: 57,
    },
];


#[cfg(test)]
mod cursor_json_tests {
    use super::cursor_json;
    use glass_scripting::bridge::CursorObservabilidad;
    use serde_json::json;

    #[test]
    fn cursor_json_campos_exactos() {
        let obs = CursorObservabilidad {
            solicitado_modo: 1,
            solicitado_visible: false,
            efectivo_modo: 1,
            visible_comandado: false,
            grab_actual: Some(2),
            grab_error: Some("Locked no disponible; Confined".to_string()),
            liberado_escape: false,
            ventana_enfocada: Some(true),
            cambios_foco: 3,
            cambios_grab: 2,
            ultimo_motivo: "aplicado".to_string(),
            eventos_teclado: 10,
            eventos_raton: 4,
            eventos_movimiento: 99,
        };
        assert_eq!(
            cursor_json(&obs),
            json!({
                "requested_mode": "locked",
                "requested_visible": false,
                "effective_mode": "locked",
                "commanded_visible": false,
                "grab_actual": "confined",
                "grab_error": "Locked no disponible; Confined",
                "mismatch": true,
                "released_by_escape": false,
                "window_focused": true,
                "focus_changes": 3,
                "winit_keyboard_events": 10,
                "winit_mouse_button_events": 4,
                "winit_mouse_motion_events": 99,
                "grab_changes": 2,
                "last_reason": "aplicado",
            })
        );
        // Sin aplicar: grab/foco desconocidos son null, no "none".
        let v = cursor_json(&CursorObservabilidad::default());
        assert_eq!(v["grab_actual"], json!(null));
        assert_eq!(v["window_focused"], json!(null));
        assert_eq!(v["requested_mode"], json!("none"));
    }
}
