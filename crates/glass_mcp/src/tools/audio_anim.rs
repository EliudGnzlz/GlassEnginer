//! Tools de audio y animación (P5 del refactor MCP).
//!
//! Movidas desde el match legacy de `server.rs` sin cambiar su
//! comportamiento observable. Los handlers usan `ToolCtx` y las
//! definiciones viven en `DEFS_AUDIO_ANIM`.

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use serde_json::{json, Value};

fn schema_glass_play_audio() -> Value {
    json!({
        "type": "object",
        "properties": {
            "clip": {
                "type": "string",
                "description": "Nombre del clip de audio ('beep_440', 'beep_880')"
            },
            "position": {
                "type": "array",
                "items": { "type": "number" },
                "description": "[x, y, z] posición 3D opcional para audio espacial"
            },
            "volume": {
                "type": "number",
                "description": "Volumen de reproducción (0.0 a 1.0)"
            },
            "pitch": {
                "type": "number",
                "description": "Factor de tono/frecuencia (default 1.0)"
            },
            "bus": {
                "type": "string",
                "enum": ["master", "music", "sfx"],
                "description": "Bus de destino (Fase 3, default sfx)"
            },
            "looping": {
                "type": "boolean",
                "description": "Reproducir en bucle (default false)"
            }
        },
        "required": ["clip"]
    })
}

fn schema_glass_audio_buses() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": { "type": "string", "enum": ["set_volume", "duck"] },
            "bus": { "type": "string", "enum": ["master", "music", "sfx"] },
            "volume": { "type": "number" },
            "amount": { "type": "number" },
            "duration_secs": { "type": "number" }
        }
    })
}

fn schema_glass_animator_state() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_animator_set_param() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" },
            "param": { "type": "string" },
            "value": { "type": "number" }
        },
        "required": ["entity_id", "param", "value"]
    })
}

fn schema_glass_animator_play() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" },
            "action": { "type": "string", "enum": ["play", "crossfade", "stop"] },
            "state": { "type": "string", "description": "Nombre del clip o estado (requerido para play/crossfade)" },
            "fade": { "type": "number", "description": "Duración del fundido en crossfade (por defecto 0.25)" }
        },
        "required": ["entity_id", "action"]
    })
}

fn schema_glass_animator_info() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_audio_source_control() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer" },
            "action": { "type": "string", "enum": ["play", "stop", "set"] },
            "clip": { "type": "string", "description": "Nombre del clip (p. ej. beep_440)" },
            "volume": { "type": "number", "description": "Volumen >= 0" },
            "pitch": { "type": "number", "description": "Pitch > 0" },
            "bus": { "type": "string", "enum": ["master", "music", "sfx"] }
        },
        "required": ["entity_id", "action"]
    })
}

fn schema_glass_get_audio_status() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_character_state() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": {"type": "integer", "description": "Id de la entidad con CharacterController."}
        },
        "required": ["entity_id"]
    })
}

fn handler_glass_play_audio(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let clip = match ctx.args.get("clip").and_then(|c| c.as_str()) {
        Some(c) => c,
        None => return McpResponse::invalid_params(None, "Field 'clip' is required ('beep_440', 'beep_880')"),
    };

    let volume = ctx.args.get("volume").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    let pitch = ctx.args.get("pitch").and_then(|p| p.as_f64()).unwrap_or(1.0) as f32;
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

    let looping = ctx.args.get("looping").and_then(|l| l.as_bool()).unwrap_or(false);
    let bus = ctx.args
        .get("bus")
        .and_then(|b| b.as_str())
        .and_then(glass_audio::BusId::from_name)
        .unwrap_or(glass_audio::BusId::Sfx);

    let audio_sys = ctx.server.get_audio();
    let handle = if let Some(p) = pos {
        audio_sys.play_3d_on_bus(clip, p, volume, pitch, looping, bus)
    } else {
        audio_sys.play_2d_on_bus(clip, volume, pitch, looping, bus)
    };

    log::info!("MCP glass_play_audio: Reproduciendo clip '{}' (handle={}, 3D={:?}, vol={}, pitch={})", clip, handle, pos, volume, pitch);

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": format!("Clip de audio '{}' reproducido con éxito. Handle={}", clip, handle)
                }
            ],
            "handle": handle
        }),
    )
}

fn handler_glass_audio_buses(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let audio_sys = ctx.server.get_audio();
    if let Some(action) = ctx.args.get("action").and_then(|a| a.as_str()) {
        let bus_nombre = ctx.args.get("bus").and_then(|b| b.as_str()).unwrap_or("");
        let bus = match glass_audio::BusId::from_name(bus_nombre) {
            Some(b) => b,
            None => return McpResponse::invalid_params(None, "Field 'bus' must be 'master', 'music' or 'sfx'"),
        };
        match action {
            "set_volume" => {
                let volume = match ctx.args.get("volume").and_then(|v| v.as_f64()) {
                    Some(v) => v as f32,
                    None => return McpResponse::invalid_params(None, "Field 'volume' is required for set_volume"),
                };
                audio_sys.set_bus_volume(bus, volume);
            }
            "duck" => {
                let amount = ctx.args.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.2) as f32;
                let duration = ctx.args.get("duration_secs").and_then(|v| v.as_f64()).unwrap_or(3.0) as f32;
                audio_sys.duck_bus(bus, amount, duration);
            }
            _otro => return McpResponse::invalid_params(None, "Unknown action"),
        }
    }
    let buses: Vec<_> = audio_sys
        .bus_snapshot()
        .iter()
        .map(|b| {
            json!({
                "name": b.name,
                "volume": b.volume,
                "effective_volume": b.effective_volume,
                "ducking": b.ducking,
                "duck_factor": b.duck_factor
            })
        })
        .collect();
    let sources: Vec<_> = audio_sys
        .sources_snapshot()
        .iter()
        .map(|(h, info)| {
            json!({
                "handle": h,
                "bus": info.bus.name(),
                "position": info.position,
                "occluded": info.occluded
            })
        })
        .collect();
    let datos = json!({
        "backend": if audio_sys.is_null_backend { "null" } else { "kira" },
        "buses": buses,
        "sources": sources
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

fn cargar_controlador_animator(
    name: &str,
) -> Result<glass_core::animator::AnimatorController, String> {
    let ruta_clasica = format!("assets/animators/{name}.animator.json");
    match glass_core::animator::AnimatorController::load_from_file(&ruta_clasica) {
        Ok(ctrl) => return Ok(ctrl),
        Err(err) => {
            let error_clasico = err.to_string();
            let alternativas = [
                format!("Assets/animators/{name}.animator.json"),
                format!("assets/Assets/animators/{name}.animator.json"),
            ];
            for path in &alternativas {
                if let Ok(ctrl) =
                    glass_core::animator::AnimatorController::load_from_file(path)
                {
                    return Ok(ctrl);
                }
            }
            return Err(error_clasico);
        }
    }
}

fn handler_glass_animator_state(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let ent = match ctx.scene.entities.iter().find(|e| e.id == entity_id) {
        Some(e) => e,
        None => return McpResponse::error(None, -32004, "Entity not found"),
    };
    let anim = match &ent.animator {
        Some(a) => a,
        None => {
            return McpResponse::error(None, -32004, "La entidad no tiene Animator")
        }
    };
    let mut blend_json = serde_json::Value::Null;
    let mut root_motion = false;
    if !anim.controller.is_empty() {
        if let Ok(ctrl) = cargar_controlador_animator(&anim.controller) {
            if let Some(st) = ctrl.state(&anim.current_state) {
                root_motion = st.root_motion;
                if let Some(tree) = &st.blend {
                    let v = anim.params.get(&tree.param).copied().unwrap_or(0.0);
                    let hijos: Vec<serde_json::Value> =
                        glass_core::animator::blend_weights(tree, v)
                            .into_iter()
                            .map(|(c, w)| {
                                json!({
                                    "clip": c.clip,
                                    "threshold": c.threshold,
                                    "weight": w,
                                    "time": anim
                                        .blend_times
                                        .get(&c.clip)
                                        .copied()
                                        .unwrap_or(0.0),
                                })
                            })
                            .collect();
                    blend_json = json!({
                        "param": tree.param,
                        "value": v,
                        "children": hijos,
                    });
                } else if let Some(tree) = &st.blend2d {
                    let x = anim.params.get(&tree.param_x).copied().unwrap_or(0.0);
                    let y = anim.params.get(&tree.param_y).copied().unwrap_or(0.0);
                    let hijos: Vec<serde_json::Value> =
                        glass_core::animator::blend_weights_2d(tree, x, y)
                            .into_iter()
                            .map(|(c, w)| {
                                json!({
                                    "clip": c.clip,
                                    "position": c.position,
                                    "weight": w,
                                    "time": anim
                                        .blend_times
                                        .get(&c.clip)
                                        .copied()
                                        .unwrap_or(0.0),
                                })
                            })
                            .collect();
                    blend_json = json!({
                        "param_x": tree.param_x,
                        "param_y": tree.param_y,
                        "value_x": x,
                        "value_y": y,
                        "children": hijos,
                    });
                }
            }
        }
    }
    let fade_weight = if anim.fade_from_state.is_some() && anim.fade_duration > 0.0 {
        json!((anim.fade_elapsed / anim.fade_duration).clamp(0.0, 1.0))
    } else {
        serde_json::Value::Null
    };
    let datos = json!({
        "entity_id": entity_id,
        "controller": anim.controller,
        "state": anim.current_state,
        "state_time": anim.state_time,
        "position": ent.transform.position,
        "root_motion": root_motion,
        "fading_from": anim.fade_from_state,
        "fade_weight": fade_weight,
        "params": anim.params,
        "blend": blend_json,
        "recent_events": glass_core::animator_stats::recent_anim_events(entity_id, 10),
        "recent_state_events": glass_core::animator_stats::recent_state_events(entity_id, 10),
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

fn handler_glass_animator_set_param(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let param = match ctx.args.get("param").and_then(|p| p.as_str()) {
        Some(s) => s.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'param' is required"),
    };
    let value = match ctx.args.get("value").and_then(|v| v.as_f64()) {
        Some(n) => n as f32,
        None => return McpResponse::invalid_params(None, "Field 'value' is required"),
    };
    let ent = match ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) {
        Some(e) => e,
        None => return McpResponse::error(None, -32004, "Entity not found"),
    };
    let anim = match &mut ent.animator {
        Some(a) => a,
        None => {
            return McpResponse::error(None, -32004, "La entidad no tiene Animator")
        }
    };
    anim.params.insert(param.clone(), value);
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Parámetro '{}' del Animator de la entidad {} fijado a {}.",
                    param, entity_id, value
                )
            }]
        }),
    )
}

fn handler_glass_animator_play(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "entity_id requerido"),
    };

    let action = match ctx.args.get("action").and_then(|v| v.as_str()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "action requerido"),
    };

    if !matches!(action, "play" | "crossfade" | "stop") {
        return McpResponse::invalid_params(None, "action inválida");
    }

    let ent = match ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) {
        Some(e) => e,
        None => {
            return McpResponse::error(
                None,
                -32001,
                format!("Entity #{entity_id} not found"),
            )
        }
    };

    match action {
        "stop" => {
            let animator = match ent.animator.as_mut() {
                Some(a) => a,
                None => {
                    return McpResponse::error(
                        None,
                        -32004,
                        "La entidad no tiene Animator",
                    )
                }
            };

            animator.playing = false;
            animator.pending_play = None;
            animator.pending_free_crossfade = None;

            let payload = json!({
                "entity_id": entity_id,
                "action": action,
                "playing": animator.playing,
                "clip": animator.clip.clone(),
                "controller": animator.controller.clone(),
                "current_state": animator.current_state.clone(),
                "pending": serde_json::Value::Null,
            });

            McpResponse::success(None, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }] }))
        }
        "play" | "crossfade" => {
            let state = match ctx.args.get("state").and_then(|v| v.as_str()) {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => return McpResponse::invalid_params(None, "state requerido"),
            };

            let fade = match ctx.args.get("fade") {
                Some(v) => match v.as_f64() {
                    Some(f) => f as f32,
                    None => {
                        return McpResponse::invalid_params(
                            None,
                            "fade debe ser un número",
                        )
                    }
                },
                None => 0.25,
            };

            let animator = ent.animator.get_or_insert_with(Default::default);
            if !ent.components.iter().any(|c| c == "Animator") {
                ent.components.push("Animator".to_string());
            }

            if animator.controller.is_empty() {
                if action == "play" {
                    animator.clip = state;
                    animator.playing = true;
                } else {
                    animator.pending_free_crossfade =
                        Some((state, fade.max(0.0)));
                    animator.playing = true;
                }
            } else {
                let fade = if action == "play" {
                    0.1
                } else {
                    fade.max(0.0)
                };
                animator.pending_play = Some((state, fade));
                animator.playing = true;
            }

            let pending = animator
                .pending_play
                .as_ref()
                .map(|(name, _)| name.clone())
                .or_else(|| {
                    animator
                        .pending_free_crossfade
                        .as_ref()
                        .map(|(name, _)| name.clone())
                });

            let payload = json!({
                "entity_id": entity_id,
                "action": action,
                "playing": animator.playing,
                "clip": animator.clip.clone(),
                "controller": animator.controller.clone(),
                "current_state": animator.current_state.clone(),
                "pending": pending,
            });

            McpResponse::success(None, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }] }))
        }
        _ => unreachable!(),
    }
}

fn handler_glass_animator_info(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "entity_id requerido"),
    };

    let ent = match ctx.scene.entities.iter().find(|e| e.id == entity_id) {
        Some(e) => e,
        None => {
            return McpResponse::error(
                None,
                -32001,
                format!("Entity #{entity_id} not found"),
            )
        }
    };

    let animator = match ent.animator.as_ref() {
        Some(a) => a,
        None => {
            return McpResponse::error(
                None,
                -32004,
                "La entidad no tiene Animator",
            )
        }
    };

    let mut out = json!({
        "entity_id": entity_id,
        "clip": animator.clip.clone(),
        "playing": animator.playing,
        "speed": animator.speed,
        "controller": animator.controller.clone(),
        "current_state": animator.current_state.clone(),
        "state_time": animator.state_time,
        "params": animator.params.clone(),
        "states": serde_json::Value::Null,
        "default_state": serde_json::Value::Null,
        "parameters": serde_json::Value::Null,
    });

    if !animator.controller.is_empty() {
        match crate::server::cargar_controlador_animator(&animator.controller) {
            Ok(ctrl) => {
                out["states"] = json!(ctrl
                    .states
                    .iter()
                    .map(|s| json!({
                        "name": s.name.clone(),
                        "clip": s.clip.clone(),
                        "speed": s.speed,
                        "loop": s.r#loop,
                    }))
                    .collect::<Vec<_>>());

                out["default_state"] = json!(ctrl.default_state);

                out["parameters"] = json!(ctrl
                    .parameters
                    .iter()
                    .map(|p| json!({
                        "name": p.name.clone(),
                        "kind": serde_json::to_value(p.kind)
                            .unwrap_or(serde_json::Value::Null),
                        "default": p.default,
                    }))
                    .collect::<Vec<_>>());
            }
            Err(e) => {
                out["controller_error"] = json!(e);
            }
        }
    }

    McpResponse::success(None, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&out).unwrap_or_default() }] }))
}

fn handler_glass_audio_source_control(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Falta 'entity_id' (integer)"),
    };
    let action = match ctx.args.get("action").and_then(|v| v.as_str()) {
        Some(a) if ["play", "stop", "set"].contains(&a) => a.to_string(),
        _ => {
            return McpResponse::invalid_params(
                None,
                "Falta 'action' o no es válida (play|stop|set)",
            )
        }
    };
    // Campos opcionales validados antes de tocar la escena.
    let mut clip: Option<String> = None;
    if let Some(v) = ctx.args.get("clip") {
        match v.as_str() {
            Some(c) if !c.is_empty() => clip = Some(c.to_string()),
            _ => return McpResponse::invalid_params(None, "'clip' debe ser un string no vacío"),
        }
    }
    let mut volume: Option<f32> = None;
    if let Some(v) = ctx.args.get("volume") {
        match v.as_f64() {
            Some(n) if n.is_finite() && n >= 0.0 => volume = Some(n as f32),
            _ => return McpResponse::invalid_params(None, "'volume' debe ser un número >= 0"),
        }
    }
    let mut pitch: Option<f32> = None;
    if let Some(v) = ctx.args.get("pitch") {
        match v.as_f64() {
            Some(n) if n.is_finite() && n > 0.0 => pitch = Some(n as f32),
            _ => return McpResponse::invalid_params(None, "'pitch' debe ser un número > 0"),
        }
    }
    let mut bus: Option<String> = None;
    if let Some(v) = ctx.args.get("bus") {
        match v.as_str() {
            Some(b) if glass_audio::BusId::from_name(b).is_some() => {
                bus = Some(b.to_string())
            }
            _ => {
                return McpResponse::invalid_params(
                    None,
                    "'bus' debe ser master, music o sfx",
                )
            }
        }
    }

    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32001, format!("Entity #{entity_id} not found"));
    };
    if ent.audio.is_none() {
        if action == "play" {
            ent.audio = Some(glass_core::scene::AudioSourceData::default());
            if !ent.components.iter().any(|c| c == "AudioSource") {
                ent.components.push("AudioSource".to_string());
            }
        } else {
            return McpResponse::error(None, -32004, "La entidad no tiene AudioSource");
        }
    }
    let posicion = ent.transform.position;
    let fuente = ent.audio.as_mut().expect("audio presente tras la guarda");
    if let Some(c) = clip {
        fuente.clip_name = c;
    }
    if let Some(v) = volume {
        fuente.volume = v;
    }
    if let Some(p2) = pitch {
        fuente.pitch = p2;
    }
    if let Some(b) = bus {
        fuente.bus = b;
    }

    let mut handle: Option<u64> = None;
    match action.as_str() {
        "play" => {
            fuente.is_playing = true;
            let bus_id = glass_audio::BusId::from_name(&fuente.bus)
                .unwrap_or(glass_audio::BusId::Sfx);
            let h = ctx.server.get_audio().play_3d_on_bus(
                fuente.clip_name.clone(),
                posicion,
                fuente.volume,
                fuente.pitch,
                false,
                bus_id,
            );
            handle = Some(h);
        }
        "stop" => {
            fuente.is_playing = false;
        }
        _ => {}
    }

    let payload = json!({
        "entity_id": entity_id,
        "action": action,
        "clip_name": fuente.clip_name.clone(),
        "volume": fuente.volume,
        "pitch": fuente.pitch,
        "is_playing": fuente.is_playing,
        "bus": fuente.bus.clone(),
        "handle": handle,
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

fn handler_glass_get_audio_status(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let audio_sys = ctx.server.get_audio();
    let backend_type = if audio_sys.is_null_backend {
        "NullBackend (Headless / Sin dispositivo hardware)"
    } else {
        "Kira Engine (ALSA / CPAL Audio Backend Hardware Activo)"
    };

    let status_text = format!(
        "Subsistema de Audio GlassEngine:\n\
        - Backend: {}\n\
        - Frecuencia de Muestreo: 44.1 kHz Estéreo (PCM16)\n\
        - Tonalidades Procedurales Precargadas: ['beep_440' (A4 440Hz), 'beep_880' (A5 880Hz)]\n\
        - Espacialización 3D: Panning y atenuación por distancia activos\n\
        - Arquitectura: Cola SPSC lock-free y subproceso desacoplado de baja latencia.",
        backend_type
    );

    McpResponse::success(
        None,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": status_text
                }
            ],
            "backend": backend_type,
            "clips": ["beep_440", "beep_880"],
            "operational": true
        }),
    )
}

fn handler_glass_character_state(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let info = glass_physics::get_global_physics_world().and_then(|sys| {
        sys.lock().ok().and_then(|w| w.character_info(entity_id))
    });
    let datos = match info {
        Some((pos, grounded, sliding)) => json!({
            "entity_id": entity_id, "exists": true,
            "position": [pos[0], pos[1], pos[2]],
            "grounded": grounded, "sliding": sliding
        }),
        None => json!({"entity_id": entity_id, "exists": false}),
    };
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

pub static DEFS_AUDIO_ANIM: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_play_audio",
        descripcion: "Reproduce un sonido o clip de audio espacializado 3D o estéreo 2D en GlassEngine ('beep_440', 'beep_880').",
        input_schema: schema_glass_play_audio,
        handler: handler_glass_play_audio,
        mutante: true,
        orden: 6,
    },
    ToolDef {
        nombre: "glass_audio_buses",
        descripcion: "Jerarquía de buses de audio (Fase 3): Master, Music y SFX con volumen base, volumen efectivo y estado de ducking, más las fuentes vivas con su bus y su oclusión. Sin 'action' solo consulta. Con action=set_volume fija el volumen base de un bus; con action=duck dispara el ducking de un bus (factor amount durante duration_secs).",
        input_schema: schema_glass_audio_buses,
        handler: handler_glass_audio_buses,
        mutante: true,
        orden: 7,
    },
    ToolDef {
        nombre: "glass_animator_state",
        descripcion: "Estado del Animator de una entidad (Fase 4): controlador, estado actual, tiempo en el estado, fundido en curso con su origen y peso, parámetros y, si el estado es un blend tree 1D, los hijos con sus pesos y relojes según el parámetro.",
        input_schema: schema_glass_animator_state,
        handler: handler_glass_animator_state,
        mutante: false,
        orden: 8,
    },
    ToolDef {
        nombre: "glass_animator_set_param",
        descripcion: "Fija un parámetro (float/bool/trigger como número) del Animator de una entidad viva (Fase 4). Las transiciones y los blend trees reaccionan en el siguiente frame.",
        input_schema: schema_glass_animator_set_param,
        handler: handler_glass_animator_set_param,
        mutante: true,
        orden: 9,
    },
    ToolDef {
        nombre: "glass_animator_play",
        descripcion: "Controla la reproducción del Animator de una entidad: play (clip o estado), crossfade (con fundido) o stop. Sin controlador, play fija el clip; con controlador, salta al estado.",
        input_schema: schema_glass_animator_play,
        handler: handler_glass_animator_play,
        mutante: true,
        orden: 50,
    },
    ToolDef {
        nombre: "glass_animator_info",
        descripcion: "Clips, estados y parámetros del Animator de una entidad: el componente, su controlador (si lo hay) y el estado de runtime.",
        input_schema: schema_glass_animator_info,
        handler: handler_glass_animator_info,
        mutante: false,
        orden: 51,
    },
    ToolDef {
        nombre: "glass_audio_source_control",
        descripcion: "Controla la fuente de audio de una entidad: play dispara su clip en 3D por su bus (y crea el componente si falta), stop la marca parada y set ajusta clip/volumen/pitch/bus sin reproducir. El motor no tiene pausa por fuente: sus sonidos son de un disparo.",
        input_schema: schema_glass_audio_source_control,
        handler: handler_glass_audio_source_control,
        mutante: true,
        orden: 52,
    },
    ToolDef {
        nombre: "glass_get_audio_status",
        descripcion: "Consulta el estado del subsistema de audio de GlassEngine (backend Kira, dispositivo CPAL/ALSA y clips en memoria).",
        input_schema: schema_glass_get_audio_status,
        handler: handler_glass_get_audio_status,
        mutante: false,
        orden: 69,
    },
    ToolDef {
        nombre: "glass_character_state",
        descripcion: "Estado del CharacterController (bloque CC) de una entidad: si existe, la posición del centro de su cápsula y si está apoyado (grounded) o deslizándose por una pendiente (sliding), del mundo físico vivo.",
        input_schema: schema_glass_character_state,
        handler: handler_glass_character_state,
        mutante: false,
        orden: 85,
    },
];
