//! Herramientas de la familia render/material (P2 del refactor).

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use crate::server::{material_get_desde_raiz_base, material_get_nombre_base, MAX_ENTITY_NAME_CHARS};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

fn schema_glass_capture_viewport() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_material_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "nombre": { "type": "string", "description": "Nombre del material, con o sin el sufijo '.material.json' (base [A-Za-z0-9_-]+)" },
            "propiedades": { "type": "object", "description": "Objeto parcial con claves snake_case del asset" }
        },
        "required": ["nombre", "propiedades"]
    })
}

fn schema_glass_material_create() -> Value {
    json!({
        "type": "object",
        "properties": {
            "nombre": { "type": "string", "description": "Nombre del material: solo [A-Za-z0-9_-]+, sin extensión ni separadores de ruta" },
            "shader": { "type": "string", "description": r#"Shader del material: "pbr" (defecto) o "graph:<nombre>" de un grafo existente"# },
            "propiedades": { "type": "object", "description": "Parcial de MaterialData (claves snake_case del asset) fusionado sobre los valores por defecto y validado por rangos (clave desconocida o tipo incompatible se rechazan)" }
        },
        "required": ["nombre"]
    })
}

fn schema_glass_lightprobes_info() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_material_get() -> Value {
    json!({
        "type": "object",
        "properties": {
            "nombre": { "type": "string", "description": "Nombre del material, con o sin el sufijo '.material.json' (solo [A-Za-z0-9_-]+)." }
        },
        "required": ["nombre"]
    })
}

fn schema_glass_bake_lightmap() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Nombre base de los archivos (sin extensión). Por defecto 'LiveScene'."
            },
            "density": {
                "type": "number",
                "description": "Densidad de téxeles por metro (default 8)"
            }
        }
    })
}

fn schema_glass_list_materials() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_set_entity_material() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "integer", "description": "Id de la entidad" },
            "material": { "type": "string", "description": "Nombre del material" }
        },
        "required": ["entity_id", "material"]
    })
}

fn schema_glass_render_stats() -> Value {
    json!({"type": "object", "properties": {}})
}

fn schema_glass_render_lighting_debug() -> Value {
    json!({"type": "object", "properties": {}})
}

fn schema_glass_light_assignment() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": {"type": "integer", "description": "Id de la entidad a consultar (opcional)."}
        }
    })
}

fn schema_glass_material_property_set() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": {"type": "number", "description": "ID de la entidad."},
            "property": {"type": "string", "description": "Nombre de la propiedad del shader."},
            "value": {"description": "Nuevo valor de la propiedad (tipo según el esquema del grafo)."}
        }
    })
}

fn schema_glass_render_pass_stats() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_render_draw_stats() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn handler_glass_capture_viewport(ctx: &mut ToolCtx<'_>) -> McpResponse {
    // `is_real` distingue una captura publicada por el motor de un
    // relleno generado aquí. La respuesta lo declara explícitamente
    // para que un cliente MCP no confunda un degradado con el frame.
    // PS-6: el frame real de juego publicado por el motor
    // (readback del offscreen final, fila 0 abajo) tiene
    // prioridad; el snapshot heredado de la escena es el
    // segundo respaldo y el degradado sintético el último,
    // siempre declarado con synthetic=true.
    let frame_real = glass_scripting::captura::frame_actual();
    let (png_bytes, is_real) = match frame_real.as_ref() {
        Some(f) if f.width > 0 && f.height > 0 => {
            let fila = (f.width * 4) as usize;
            let mut rgba = Vec::with_capacity(f.rgba.len());
            for y in (0..f.height as usize).rev() {
                rgba.extend_from_slice(&f.rgba[y * fila..(y + 1) * fila]);
            }
            let img = image::RgbaImage::from_raw(f.width, f.height, rgba)
                .unwrap_or_else(|| image::RgbaImage::new(1, 1));
            let mut bytes = Vec::new();
            let mut cursor = std::io::Cursor::new(&mut bytes);
            let _ = img.write_to(&mut cursor, image::ImageFormat::Png);
            (bytes, true)
        }
        _ => match &ctx.scene.viewport_snapshot_png {
            Some(bytes) => (bytes.clone(), true),
            None => {
                let mut img = image::RgbaImage::new(1280, 720);
                for (x, y, pixel) in img.enumerate_pixels_mut() {
                    let r = ((x as f32 / 1280.0) * 15.0) as u8;
                    let g = 20 + ((y as f32 / 720.0) * 15.0) as u8;
                    let b = 45;
                    *pixel = image::Rgba([r, g, b, 255]);
                }
                let mut bytes = Vec::new();
                let mut cursor = std::io::Cursor::new(&mut bytes);
                let _ = img.write_to(&mut cursor, image::ImageFormat::Png);
                (bytes, false)
            }
        },
    };

    let base64_data = STANDARD.encode(&png_bytes);
    log::info!("MCP glass_capture_viewport: Snapshot codificado ({} bytes PNG, {} caracteres base64).", png_bytes.len(), base64_data.len());

    let note = if is_real {
        format!(
            "Viewport 3D capturado: 1280x720 (PNG {} bytes). Snapshot real publicado por el motor.",
            png_bytes.len()
        )
    } else {
        format!(
            "ADVERTENCIA - imagen sintética: no había snapshot en scene.viewport_snapshot_png, \
             así que se generó un degradado de 1280x720 (PNG {} bytes). No representa lo que \
             renderiza el motor; sólo sirve para validar el canal de transporte MCP.",
            png_bytes.len()
        )
    };

    McpResponse::success(
        None,
        json!({
            "synthetic": !is_real,
            "content": [
                {
                    "type": "image",
                    "data": base64_data,
                    "mimeType": "image/png"
                },
                {
                    "type": "text",
                    "text": note
                }
            ]
        }),
    )
}

fn handler_glass_material_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    // M7 (frente MCP Materiales, P3): escritura de un asset
    // .material.json existente. APP_EXEC: el trabajo real
    // (lectura, fusión en dos pasos, validación, escritura
    // atómica y refresco de caché) lo hace el ejecutor de la
    // app; aquí solo se valida lo que no necesita estado de la
    // app. Sin bucle vivo, -32008 (patrón glass_play_control /
    // glass_scene_save / glass_scene_new).
    let nombre_raw = match ctx.args.get("nombre").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => {
            return McpResponse::invalid_params(None, "Field 'nombre' is required")
        }
    };
    let nombre_base = nombre_raw
        .strip_suffix(".material.json")
        .unwrap_or(nombre_raw.as_str());
    let nombre_ok = !nombre_base.is_empty()
        && nombre_base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !nombre_ok {
        return McpResponse::invalid_params(
            None,
            &format!(
                "Invalid nombre: '{nombre_raw}' (base [A-Za-z0-9_-]+, con o sin sufijo '.material.json')"
            ),
        );
    }
    match ctx.args.get("propiedades") {
        Some(serde_json::Value::Object(_)) => {}
        _ => {
            return McpResponse::invalid_params(
                None,
                "Field 'propiedades' must be an object",
            )
        }
    }
    McpResponse::error(
        None,
        -32008,
        "glass_material_set requiere el editor en marcha (modo --mcp-live)",
    )
}

fn handler_glass_material_create(ctx: &mut ToolCtx<'_>) -> McpResponse {
    // M7 (frente MCP Materiales): crea un asset .material.json.

    // APP_EXEC: el trabajo real (disco + refresco de caché) lo
    // hace el ejecutor de la app; aquí solo se valida lo que no
    // necesita estado de la app. Sin bucle vivo, -32008 (patrón
    // glass_play_control / glass_scene_save / glass_scene_new).
    let nombre = match ctx.args.get("nombre").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => {
            return McpResponse::invalid_params(None, "Field 'nombre' is required")
        }
    };
    let nombre_ok = !nombre.is_empty()
        && nombre
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !nombre_ok {
        return McpResponse::invalid_params(
            None,
            &format!("Invalid nombre: '{nombre}' (solo [A-Za-z0-9_-]+, sin extensión)"),
        );
    }
    let shader = match ctx.args.get("shader") {
        None => "pbr".to_string(),
        Some(v) if v.is_null() => "pbr".to_string(),
        Some(v) => match v.as_str() {
            Some(s) => s.to_string(),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'shader' must be a string",
                )
            }
        },
    };
    if shader != "pbr" {
        let grafo = match shader.strip_prefix("graph:") {
            Some(g) if !g.is_empty() => g,
            Some(_) => {
                return McpResponse::invalid_params(
                    None,
                    "Invalid shader: 'graph:' (falta el nombre del grafo)",
                )
            }
            None => {
                return McpResponse::invalid_params(
                    None,
                    &format!("Invalid shader: '{shader}' (pbr o graph:<nombre>)"),
                )
            }
        };
        let existe = glass_core::shader_graph::graph_schema(grafo).is_some()
            || std::path::Path::new(&format!(
                "assets/shader_graphs/{grafo}.graph.json"
            ))
            .exists();
        if !existe {
            return McpResponse::invalid_params(
                None,
                &format!("Graph not found: '{grafo}'"),
            );
        }
    }
    match ctx.args.get("propiedades") {
        None | Some(serde_json::Value::Null) => {}
        Some(v) if v.is_object() => {}
        Some(_) => {
            return McpResponse::invalid_params(
                None,
                "Field 'propiedades' must be an object",
            )
        }
    }
    McpResponse::error(
        None,
        -32008,
        "glass_material_create requiere el editor en marcha (modo --mcp-live)",
    )
}

fn handler_glass_lightprobes_info(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    // LightProbes corre en el host de scripts de la app:
    // esta tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
    // Sin app no hay host.
    McpResponse::error(
        None,
        -32008,
        "glass_lightprobes_info necesita el editor en vivo (LightProbes corre en el host de scripts de la app)",
    )
}

fn handler_glass_material_get(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(nombre) = ctx.args.get("nombre").and_then(|v| v.as_str()) else {
        return McpResponse::error(
            None,
            -32602,
            "Falta el parámetro 'nombre' (string obligatorio)",
        );
    };
    let nombre_base = match material_get_nombre_base(nombre) {
        Ok(nombre_base) => nombre_base,
        Err((code, message)) => return McpResponse::error(None, code.into(), message),
    };
    let Some(lib_arc) = ctx.server.physmat_library() else {
        return McpResponse::error(
            None,
            -32008,
            "glass_material_get requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
        );
    };
    let assets_root = {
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
        lib.assets_root().to_path_buf()
    };
    match material_get_desde_raiz_base(&assets_root, &nombre_base) {
        Ok(value) => {
            let texto = serde_json::to_string_pretty(&value).unwrap_or_default();
            McpResponse::success(
                None,
                json!({
                    "content": [{ "type": "text", "text": texto }]
                }),
            )
        }
        Err((code, message)) => McpResponse::error(None, code.into(), message),
    }
}

fn handler_glass_bake_lightmap(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let nombre = ctx.args
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("LiveScene")
        .to_string();
    if nombre.is_empty()
        || nombre.chars().any(|c| c == '/' || c == '\\' || c == '.')
    {
        return McpResponse::invalid_params(
            None,
            "Field 'name' must be a plain file stem",
        );
    }
    let densidad = ctx.args
        .get("density")
        .and_then(|d| d.as_f64())
        .unwrap_or(8.0) as f32;
    if !matches!(densidad.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater))
        || densidad > 256.0
    {
        return McpResponse::invalid_params(
            None,
            "Field 'density' must be in (0, 256]",
        );
    }
    let physics = ctx.server.get_physics();
    match crate::bake::bake_scene_lightmap(&ctx.scene, &physics, densidad) {
        Ok(out) => {
            match crate::bake::write_lightmap_files(
                "assets/lightmaps",
                &nombre,
                &out,
            ) {
                Ok((png, json_path)) => McpResponse::success(
                    None,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Lightmap horneado: {} entidades en {} (atlas {} px); saltados: {:?}. Metadatos: {}",
                                out.baked_entities.len(),
                                png,
                                out.size,
                                out.skipped_models,
                                json_path
                            )
                        }]
                    }),
                ),
                Err(e) => McpResponse::error(
                    None,
                    -32000,
                    format!("No se pudo escribir el lightmap: {e}"),
                ),
            }
        }
        Err(e) => McpResponse::error(
            None,
            -32000,
            format!("El horneado falló: {e}"),
        ),
    }
}

fn schema_glass_lightmap_info() -> Value {
    json!({ "type": "object", "properties": {} })
}

/// Estado de lightmaps importados de la escena actual: entidades con
/// mesh.lightmap (LightingData de Unity aplicado en importación),
/// atlas distintos y rango de índices. Solo lectura.
fn handler_glass_lightmap_info(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let mut entidades = 0usize;
    let mut atlas: Vec<(i32, String)> = Vec::new();
    for e in &ctx.scene.entities {
        if let Some(lm) = e.mesh.as_ref().and_then(|m| m.lightmap.as_ref()) {
            entidades += 1;
            let clave = (lm.index, lm.atlas.clone());
            if !atlas.contains(&clave) {
                atlas.push(clave);
            }
        }
    }
    atlas.sort();
    let lista: Vec<Value> = atlas
        .iter()
        .map(|(i, a)| json!({ "index": i, "atlas": a }))
        .collect();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Lightmaps importados: {} entidades, {} atlas: {}",
                    entidades,
                    lista.len(),
                    serde_json::to_string(&lista).unwrap_or_default()
                )
            }]
        }),
    )
}

fn handler_glass_list_materials(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let mut lista: Vec<serde_json::Value> = Vec::new();
    if let Ok(rd) = std::fs::read_dir("assets/materials") {
        for ent in rd.flatten() {
            let path = ent.path();
            let nombre = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !nombre.ends_with(".material.json") {
                continue;
            }
            if let Ok(texto) = std::fs::read_to_string(&path) {
                if let Ok(mat) =
                    serde_json::from_str::<glass_core::MaterialData>(&texto)
                {
                    lista.push(json!({
                        "name": nombre.replace(".material.json", ""),
                        "material": mat,
                    }));
                }
            }
        }
    }
    lista.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Materiales en assets/materials/ ({}):\n{}",
                    lista.len(),
                    serde_json::to_string_pretty(&lista).unwrap_or_default()
                )
            }]
        }),
    )
}

fn handler_glass_set_entity_material(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => {
            return McpResponse::invalid_params(None, "Field 'entity_id' is required")
        }
    };
    let material = match ctx.args.get("material").and_then(|n| n.as_str()) {
        Some(v) => v.to_string(),
        None => {
            return McpResponse::invalid_params(None, "Field 'material' is required")
        }
    };
    if material.chars().count() > MAX_ENTITY_NAME_CHARS {
        return McpResponse::invalid_params(None, "Field 'material' is too long");
    }
    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    let Some(mesh) = ent.mesh.as_mut() else {
        return McpResponse::error(
            None,
            -32005,
            "La entidad no tiene componente Mesh",
        );
    };
    mesh.material = material.clone();
    log::info!(
        "MCP glass_set_entity_material: entidad #{} material='{}'",
        entity_id,
        material
    );
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Material de la entidad #{} ahora es '{}'",
                    entity_id, material
                )
            }]
        }),
    )
}

fn handler_glass_render_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let stats = glass_core::render_stats::render_stats_snapshot();
    let drawn = stats.entities_considered.saturating_sub(stats.entities_culled);
    let pct = if stats.entities_considered > 0 {
        (stats.entities_culled as f64 * 1000.0 / stats.entities_considered as f64).round() / 10.0
    } else {
        0.0
    };
    let mut datos = json!({
        "entities_considered": stats.entities_considered,
        "entities_culled": stats.entities_culled,
        "entities_drawn": drawn,
        "culling_pct": pct,
        "game_draw_calls": stats.game_draw_calls,
        "scene_draw_calls": stats.scene_draw_calls,
        "shadow_draw_calls": stats.shadow_draw_calls,
        "scene_triangles": stats.scene_triangles,
        "game_triangles": stats.game_triangles,
        "game_camera_id": stats.game_camera_id,
        "game_eye": stats.game_eye,
        "game_forward": stats.game_forward,
        "game_fov_deg": stats.game_fov_deg,
        "game_near": stats.game_near,
        "game_far": stats.game_far,
        "game_clear": stats.game_clear,
        "game_clear_flags": stats.game_clear_flags,
        "skybox_active": stats.skybox_active,
        "skybox_material": stats.skybox_material
    });
    if stats.entities_considered == 0 {
        datos.as_object_mut().unwrap().insert(
            "note".to_string(),
            json!("sin datos: ningún frame recolectado en este proceso (modo MCP headless o motor aún sin frames)"),
        );
    }
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

fn handler_glass_render_lighting_debug(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let snap = glass_core::lighting_stats::lighting_stats_snapshot();
    let puntos: Vec<_> = (0..(snap.point_count as usize).min(8))
        .map(|i| {
            let p = snap.points[i];
            json!({
                "position": p.position,
                "range": p.range,
                "color": p.color,
                "intensity": p.intensity,
                "shadow_cube": p.shadow_cube,
            })
        })
        .collect();
    let mut datos = json!({
        "directional": {
            "present": snap.has_directional,
            "direction": snap.directional_dir,
            "color": snap.directional_color,
        },
        "point_lights": puntos,
        "point_count": snap.point_count,
        "fog": {
            "enabled": snap.fog_enabled,
            "color": snap.fog_color,
            "near": snap.fog_near,
            "far": snap.fog_far,
        },
    });
    if !snap.has_directional && snap.point_count == 0 {
        datos.as_object_mut().unwrap().insert(
            "note".to_string(),
            json!("sin datos: ningún frame con iluminación recolectado en este proceso"),
        );
    }
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

fn handler_glass_light_assignment(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let snap = glass_core::lighting_stats::light_assignments_snapshot();
    let datos = match ctx.args.get("entity_id").and_then(|v| v.as_u64()) {
        Some(entidad) => match snap.objects.get(&entidad) {
            Some(a) => json!({
                "entity_id": entidad,
                "slot": a.slot,
                "lights": a.lights,
                "light_count": a.lights.len(),
                "global_mode": snap.global_mode,
            }),
            None => json!({
                "entity_id": entidad,
                "slot": 0,
                "lights": [],
                "light_count": 0,
                "global_mode": snap.global_mode,
                "note": "sin asignación propia: usa el UBO global (ranura 0)",
            }),
        },
        None => json!({
            "global_mode": snap.global_mode,
            "assigned_objects": snap.objects.len(),
        }),
    };
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

fn handler_glass_material_property_set(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let property = match ctx.args.get("property").and_then(|v| v.as_str()) {
        Some(p) => p.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'property' is required"),
    };
    let value = match ctx.args.get("value").cloned() {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'value' is required"),
    };
    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    if ent.mesh.is_none() {
        return McpResponse::invalid_params(None, "La entidad no tiene MeshData");
    }
    ent.mesh
        .as_mut()
        .unwrap()
        .shader_properties
        .insert(property.clone(), value.clone());
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "entity_id": entity_id,
                    "property": property,
                    "value": value
                })).unwrap()
            }]
        }),
    )
}

fn handler_glass_render_pass_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let stats = glass_core::render_stats::render_stats_snapshot();
    let mut datos = json!({
        "forward_draw_calls": stats.game_draw_calls + stats.scene_draw_calls,
        "game_draw_calls": stats.game_draw_calls,
        "scene_draw_calls": stats.scene_draw_calls,
        "shadow_draw_calls": stats.shadow_draw_calls,
        "graph_shadow_draw_calls": stats.graph_shadow_draw_calls,
        "outline_draw_calls": stats.outline_draw_calls
    });
    if stats.game_draw_calls == 0
        && stats.scene_draw_calls == 0
        && stats.shadow_draw_calls == 0
        && stats.graph_shadow_draw_calls == 0
        && stats.outline_draw_calls == 0
    {
        datos["note"] =
            json!("sin datos: ningún frame recolectado en este proceso");
    }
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

fn handler_glass_render_draw_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let stats = glass_core::render_stats::render_stats_snapshot();
    let mut datos = json!({
        "pipeline_binds": stats.pipeline_binds,
        "descriptor_binds": stats.descriptor_binds,
        "forward_draw_calls": stats.game_draw_calls + stats.scene_draw_calls,
        "gpu_draw_calls": stats.gpu_draw_calls
    });
    if stats.pipeline_binds == 0 && stats.descriptor_binds == 0 {
        datos["note"] = json!("sin datos: ningún frame renderizado en este proceso");
    }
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

pub static DEFS_RENDER: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_capture_viewport",
        descripcion: r#"Devuelve el último snapshot del Viewport 3D offscreen si el motor lo publicó en la escena. Si no existe (motor no ejecutándose con editor, o sin frame capturado), devuelve una imagen degradada sintética marcada con "synthetic": true, nunca una captura real disfrazada."#,
        input_schema: schema_glass_capture_viewport,
        handler: handler_glass_capture_viewport,
        mutante: false,
        orden: 3,
    },
    ToolDef {
        nombre: "glass_material_set",
        descripcion: "Escribe propiedades de un asset .material.json existente (frente MCP Materiales). Escritura atómica con validación en dos pasos antes de tocar disco ni caché: 'propiedades' es un objeto parcial por campo (claves snake_case del asset); variant_of y variant_overrides pueden escribirse como campos de nivel superior. Si el material no existe no se crea nada. Mutante: pasa por la Command Queue.",
        input_schema: schema_glass_material_set,
        handler: handler_glass_material_set,
        mutante: true,
        orden: 15,
    },
    ToolDef {
        nombre: "glass_material_create",
        descripcion: r#"Creación atómica de un asset .material.json desde MCP (frente MCP Materiales). El nombre debe ser [A-Za-z0-9_-]+ sin extensión ni separadores de ruta (si trae '.material.json' se rechaza). 'shader' es "pbr" (defecto) o "graph:<nombre>" apuntando a un grafo registrado o presente en assets/shader_graphs/. 'propiedades' es un parcial de MaterialData (claves snake_case del asset) que se fusiona sobre MaterialData::default() con aplicar_overrides_material y se valida con los rangos de las defs PBR; clave desconocida, variant_of/variant_overrides dentro del parcial o tipo incompatible se rechazan antes de escribir. Si el archivo ya existe no se sobrescribe. Devuelve el asset serializado que quedó en assets/materials/<nombre>.material.json y refresca la caché del editor. Si algo falla no se escribe nada en disco ni se toca la caché. Mutante: pasa por la Command Queue."#,
        input_schema: schema_glass_material_create,
        handler: handler_glass_material_create,
        mutante: true,
        orden: 16,
    },
    ToolDef {
        nombre: "glass_lightprobes_info",
        descripcion: "Consulta el registro real de LightProbes del motor a través de la fachada en vivo: llama a LightProbes.Tetrahedralize() y devuelve count de registros y tetraedros de la estructura reconstruida. El registro está vacío por construcción (el formato de escena no tiene probes), así que el resultado honesto es count=0, tetrahedra=0 medidos, no un error. Mutante: pasa por la cola de la app (APP_EXEC).",
        input_schema: schema_glass_lightprobes_info,
        handler: handler_glass_lightprobes_info,
        mutante: true,
        orden: 21,
    },
    ToolDef {
        nombre: "glass_material_get",
        descripcion: "Solo lectura: devuelve el JSON crudo del asset de material tal cual está en disco (variant_of y variant_overrides visibles, sin resolver). Acepta el nombre con o sin el sufijo '.material.json'.",
        input_schema: schema_glass_material_get,
        handler: handler_glass_material_get,
        mutante: false,
        orden: 43,
    },
    ToolDef {
        nombre: "glass_bake_lightmap",
        descripcion: "Hornea el lightmap de la escena actual (sol + luces puntuales, con oclusión por raycasts) y lo escribe en assets/lightmaps/<nombre>.lm.png/.json, listo para que el runtime lo cargue.",
        input_schema: schema_glass_bake_lightmap,
        handler: handler_glass_bake_lightmap,
        mutante: true,
        orden: 71,
    },
    ToolDef {
        nombre: "glass_lightmap_info",
        descripcion: "Solo lectura: estado de lightmaps importados de la escena actual (entidades con mesh.lightmap del LightingData de Unity, atlas distintos e índices).",
        input_schema: schema_glass_lightmap_info,
        handler: handler_glass_lightmap_info,
        mutante: false,
        orden: 295,
    },
    ToolDef {
        nombre: "glass_list_materials",
        descripcion: "Lista los materiales disponibles en assets/materials/ con sus parámetros (albedo, textura, metallic, roughness, emisivo, tiling, transparente).",
        input_schema: schema_glass_list_materials,
        handler: handler_glass_list_materials,
        mutante: false,
        orden: 73,
    },
    ToolDef {
        nombre: "glass_set_entity_material",
        descripcion: "Asigna un material de assets/materials/ a la malla de una entidad (nombre sin extensión .material.json; cadena vacía para quitarlo).",
        input_schema: schema_glass_set_entity_material,
        handler: handler_glass_set_entity_material,
        mutante: true,
        orden: 74,
    },
    ToolDef {
        nombre: "glass_render_stats",
        descripcion: "Estadísticas de render del último frame recolectado (Fase 2): entidades consideradas y descartadas por frustum culling en la vista de juego, y draw calls por vista y del pase de sombras.",
        input_schema: schema_glass_render_stats,
        handler: handler_glass_render_stats,
        mutante: false,
        orden: 94,
    },
    ToolDef {
        nombre: "glass_render_lighting_debug",
        descripcion: "Iluminación del último frame (Fase 2S): luz direccional principal, luces puntuales publicadas en el UBO (posición, color, intensidad, rango y cubo de sombra) y niebla de la escena. Es la misma foto que consumen los nodos de luz de los grafos.",
        input_schema: schema_glass_render_lighting_debug,
        handler: handler_glass_render_lighting_debug,
        mutante: false,
        orden: 95,
    },
    ToolDef {
        nombre: "glass_light_assignment",
        descripcion: "Asignación de luces POR OBJETO del último frame (integración de iluminación): dada una entidad con malla (entity_id), devuelve su ranura en el buffer dinámico de luces y los ids de las luces que la alumbran según la asignación con histéresis. Sin entity_id devuelve el modo (global/por objeto) y cuántos objetos tienen asignación.",
        input_schema: schema_glass_light_assignment,
        handler: handler_glass_light_assignment,
        mutante: false,
        orden: 96,
    },
    ToolDef {
        nombre: "glass_material_property_set",
        descripcion: "Fija el valor de una propiedad del shader de grafo de una entidad viva (Fase 2S): se escribe en MeshData.shader_properties y el motor lo sube a su UBO de propiedades en el siguiente frame.",
        input_schema: schema_glass_material_property_set,
        handler: handler_glass_material_property_set,
        mutante: true,
        orden: 99,
    },
    ToolDef {
        nombre: "glass_render_pass_stats",
        descripcion: "Draw calls por pase del último frame (Fase 2S): forward (vistas de juego y escena), sombras del sol, sombras con vértices de grafo y contornos.",
        input_schema: schema_glass_render_pass_stats,
        handler: handler_glass_render_pass_stats,
        mutante: false,
        orden: 105,
    },
    ToolDef {
        nombre: "glass_render_draw_stats",
        descripcion: "Enlaces del último frame renderizado (Fase 2S, S6): cuántos pipelines y descriptor sets se enlazaron en los pases de vista, con los draw calls forward de referencia. Tras la ordenación de draws, los enlaces de pipeline se acercan al número de shaders distintos.",
        input_schema: schema_glass_render_draw_stats,
        handler: handler_glass_render_draw_stats,
        mutante: false,
        orden: 106,
    },
];
