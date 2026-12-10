//! Familia shader del registro estático de tools MCP (P3 del refactor).
//!
//! Estas nueve herramientas vivían en el match transitorio
//! `execute_tool_legacy`; aquí se registran de forma estática conservando
//! el cuerpo y el comportamiento observables. El receptor se reescribe de
//! `scene`/`self`/`args` a `ctx.scene`/`ctx.server`/`ctx.args` y el `id`
//! JSON-RPC pasa a `None` (lo reinyecta el despachador).

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use serde_json::{json, Value};

// --- glass_reload_shaders (orden 4, mutante) ---

fn schema_glass_reload_shaders() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn handler_glass_reload_shaders(ctx: &mut ToolCtx<'_>) -> McpResponse {
    ctx.scene.shaders_reloaded_flag = true;
    log::warn!(
        "MCP glass_reload_shaders: flag activado, pero los shaders están embebidos \
         con include_bytes! y el pipeline no se reconstruye en caliente."
    );
    McpResponse::success(
        None,
        json!({
            "applied": false,
            "flag_set": true,
            "content": [
                {
                    "type": "text",
                    "text": "Flag shaders_reloaded_flag activado (flag_set: true, applied: false). \
                             Los shaders SPIR-V NO quedan recargados exitosamente con esta \
                             llamada: los binarios .spv se incorporan al ejecutable con \
                             include_bytes! en tiempo de compilación, y todavía no existe \
                             una ruta que reconstruya el pipeline en caliente. Para aplicar \
                             recompilar glass_renderer y reiniciar el motor."
                }
            ]
        }),
    )
}

// --- glass_texture2d_probe (orden 20, mutante) ---

fn schema_glass_texture2d_probe() -> Value {
    json!({
        "type": "object",
        "properties": {
            "width": { "type": "integer", "description": "Ancho en píxeles (1..64), defecto 4" },
            "height": { "type": "integer", "description": "Alto en píxeles (1..64), defecto 4" },
            "format": { "type": "string", "description": "Nombre del TextureFormat de Unity, defecto RGBA32" },
            "mip_chain": { "type": "boolean", "description": "Generar la cadena de mipmaps, defecto true" }
        }
    })
}

fn handler_glass_texture2d_probe(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    // Texture2D corre en el host de scripts de la app: esta
    // tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
    // Sin app no hay host.
    McpResponse::error(
        None,
        -32008,
        "glass_texture2d_probe necesita el editor en vivo (Texture2D corre en el host de scripts de la app)",
    )
}

// --- glass_texture_info (orden 97, no mutante) ---

fn schema_glass_texture_info() -> Value {
    json!({
        "type": "object",
        "properties": {
            "model": {"type": "string", "description": "Clave de modelo a filtrar (opcional)."}
        }
    })
}

fn handler_glass_texture_info(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let filtro = ctx.args.get("model").and_then(|m| m.as_str()).map(|s| s.to_string());
    let datos = match glass_renderer::global_asset_cache() {
        Some(cache) => match cache.read() {
            Ok(cache) => {
                let mut lista: Vec<serde_json::Value> = cache
                    .textures
                    .iter()
                    .filter(|((modelo, _), _)| {
                        filtro.as_ref().map(|f| f == modelo).unwrap_or(true)
                    })
                    .map(|((modelo, indice), tex)| {
                        json!({
                            "model": modelo,
                            "image_index": indice,
                            "format": format!("{:?}", tex.format),
                            "width": tex.width,
                            "height": tex.height,
                            "mip_levels": tex.mip_levels,
                            "vram_bytes": tex.vram_bytes
                        })
                    })
                    .collect();
                lista.sort_by(|a, b| {
                    let ma = a["model"].as_str().unwrap_or("");
                    let mb = b["model"].as_str().unwrap_or("");
                    ma.cmp(mb).then(
                        a["image_index"].as_u64().unwrap_or(0)
                            .cmp(&b["image_index"].as_u64().unwrap_or(0)),
                    )
                });
                let total: u64 = lista
                    .iter()
                    .map(|t| t["vram_bytes"].as_u64().unwrap_or(0))
                    .sum();
                json!({
                    "textures": lista,
                    "count": lista.len(),
                    "total_vram_bytes": total
                })
            }
            Err(_) => json!({"note": "la caché de assets está bloqueada (lock envenenado)"}),
        },
        None => json!({"note": "la caché de assets no está registrada: esta tool requiere el motor en marcha (modo --mcp-live)"}),
    };
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(None, json!({"content": [{"type": "text", "text": texto}]}))
}

// --- glass_shader_schema_get (orden 98, no mutante) ---

fn schema_glass_shader_schema_get() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": {"type": "string", "description": "Nombre del grafo de shaders."}
        }
    })
}

fn handler_glass_shader_schema_get(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) => g,
        None => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    match glass_core::shader_graph::graph_schema(graph) {
        None => McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&json!({
                        "graph": graph,
                        "note": "sin esquema registrado con ese nombre (los esquemas se registran al arrancar desde assets/shader_graphs)"
                    })).unwrap()
                }]
            }),
        ),
        Some(props) => {
            let properties: Vec<serde_json::Value> = props
                .iter()
                .map(|p| {
                    json!({
                        "name": p.name,
                        "kind": serde_json::to_value(p.kind).unwrap(),
                        "default": serde_json::to_value(&p.default).unwrap()
                    })
                })
                .collect();
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&json!({
                            "graph": graph,
                            "properties": properties
                        })).unwrap()
                    }]
                }),
            )
        }
    }
}

// --- glass_shader_graph_validate (orden 100, no mutante) ---

fn schema_glass_shader_graph_validate() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": {"type": "string", "description": "Nombre del grafo (sin extensión); se resuelve como assets/shader_graphs/<graph>.graph.json."}
        },
        "required": ["graph"]
    })
}

fn handler_glass_shader_graph_validate(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) => g,
        None => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
        return McpResponse::invalid_params(None, "Field 'graph' contains invalid characters");
    }
    let path = format!("assets/shader_graphs/{}.graph.json", graph);
    let outcome = match std::fs::read_to_string(&path) {
        Err(e) => json!({
            "graph": graph,
            "valid": false,
            "error": format!("no se pudo leer el archivo: {}", e)
        }),
        Ok(text) => match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&text) {
            Err(e) => json!({
                "graph": graph,
                "valid": false,
                "error": format!("JSON inválido: {}", e)
            }),
            Ok(shader_graph) => {
                // R8: expandir los subgrafos contra la librería
                // (proyecto y motor) antes de compilar.
                let shader_graph = match shader_graph.expandir_con_libreria(&[
                    std::path::Path::new("assets/shader_graphs"),
                    std::path::Path::new("assets/engine/shader_graphs"),
                ]) {
                    Ok(g) => g,
                    Err(e) => {
                        return McpResponse::success(
                            None,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&json!({
                                        "graph": graph,
                                        "valid": false,
                                        "error": format!("{}", e)
                                    })).unwrap()
                                }]
                            }),
                        );
                    }
                };
                let fragment = shader_graph.compile_fragment();
                let vertex = shader_graph.compile_vertex();
                let compile_error = match (&fragment, &vertex) {
                    (Err(e), _) => Some(format!("{}", e)),
                    (_, Err(e)) => Some(format!("{}", e)),
                    (Ok(_), Ok(_)) => None,
                };
                match compile_error {
                    Some(e) => json!({
                        "graph": graph,
                        "valid": false,
                        "error": e
                    }),
                    None => json!({
                        "graph": graph,
                        "valid": true,
                        "nodes": shader_graph.nodes.len(),
                        "properties": shader_graph.properties.len()
                    }),
                }
            }
        },
    };
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&outcome).unwrap()
            }]
        }),
    )
}

// --- glass_shader_node_add (orden 101, mutante) ---

fn schema_glass_shader_node_add() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": {"type": "string", "description": "Nombre del grafo (sin extensión); se resuelve como assets/shader_graphs/<graph>.graph.json."},
            "kind": {"type": "object", "description": "NodeKind en su forma serde, p. ej. {\"kind\": \"Float\", \"value\": 0.5} o {\"kind\": \"Output\"}."},
            "position": {
                "type": "array",
                "items": {"type": "number"},
                "description": "Posición [x, y] del nodo en el editor (por defecto [0.0, 0.0])."
            }
        },
        "required": ["graph", "kind"]
    })
}

fn handler_glass_shader_node_add(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) => g,
        None => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
        return McpResponse::invalid_params(None, "Field 'graph' contains invalid characters");
    }
    let kind_value = match ctx.args.get("kind") {
        Some(v) => v.clone(),
        None => return McpResponse::invalid_params(None, "Field 'kind' is required"),
    };
    let position = match ctx.args.get("position").and_then(|v| v.as_array()) {
        Some(a) if a.len() == 2 => match (a[0].as_f64(), a[1].as_f64()) {
            (Some(x), Some(y)) => [x as f32, y as f32],
            _ => [0.0, 0.0],
        },
        _ => [0.0, 0.0],
    };
    let kind = match serde_json::from_value::<glass_core::shader_graph::NodeKind>(kind_value) {
        Ok(k) => k,
        Err(e) => return McpResponse::invalid_params(None, &format!("Invalid 'kind': {}", e)),
    };
    let path = format!("assets/shader_graphs/{}.graph.json", graph);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("no se pudo leer el archivo {}: {}", path, e),
            )
        }
    };
    let mut shader_graph = match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&text) {
        Ok(g) => g,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("JSON inválido en {}: {}", path, e),
            )
        }
    };
    let new_id = shader_graph.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    shader_graph.nodes.push(glass_core::shader_graph::GraphNode {
        id: new_id,
        kind,
        position,
    });
    let serialized = match serde_json::to_string_pretty(&shader_graph) {
        Ok(s) => s,
        Err(e) => {
            return McpResponse::error(
                None,
                -32000,
                format!("no se pudo serializar el grafo: {}", e),
            )
        }
    };
    if let Err(e) = std::fs::write(&path, serialized) {
        return McpResponse::error(
            None,
            -32000,
            format!("no se pudo escribir el archivo {}: {}", path, e),
        );
    }
    let total = shader_graph.nodes.len();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "graph": graph,
                    "node_id": new_id,
                    "nodes": total
                })).unwrap()
            }]
        }),
    )
}

// --- glass_shader_compile_check (orden 102, no mutante) ---

fn schema_glass_shader_compile_check() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": {
                "type": "string",
                "description": "Nombre del grafo (sin ruta ni extensión)."
            }
        },
        "required": ["graph"]
    })
}

fn handler_glass_shader_compile_check(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) if !g.is_empty() => g.to_string(),
        _ => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
        return McpResponse::invalid_params(None, "Field 'graph' contains invalid characters");
    }
    let path = format!("assets/shader_graphs/{}.graph.json", graph);
    let mut compiles = false;
    let mut error: Option<String> = None;
    match std::fs::read_to_string(&path) {
        Ok(src) => match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&src) {
            Ok(sg) => match sg.expandir_con_libreria(&[
                std::path::Path::new("assets/shader_graphs"),
                std::path::Path::new("assets/engine/shader_graphs"),
            ]) {
                Ok(sg) => {
                    if let Err(e) = sg.compile_fragment() {
                        error = Some(format!("{}", e));
                    } else if let Err(e) = sg.compile_vertex() {
                        error = Some(format!("{}", e));
                    } else {
                        compiles = true;
                    }
                }
                Err(e) => error = Some(format!("{}", e)),
            },
            Err(e) => error = Some(format!("no se pudo parsear el archivo: {}", e)),
        },
        Err(e) => error = Some(format!("no se pudo leer el archivo: {}", e)),
    }
    let spv_present = std::path::Path::new(&format!("assets/shaders/graph_{}.frag.spv", graph)).exists();
    let ready = compiles && spv_present;
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "graph": graph,
                    "compiles": compiles,
                    "error": error,
                    "spv_present": spv_present,
                    "ready": ready
                })).unwrap()
            }]
        }),
    )
}

// --- glass_shader_pass_configure (orden 103, mutante) ---

fn schema_glass_shader_pass_configure() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": {"type": "string", "description": "Nombre del grafo (sin extensión ni ruta)."},
            "passes": {"type": "array", "items": {"type": "string"}, "description": "Lista de pases: subconjunto de [\"Forward\", \"Shadow\", \"Outline\"]."}
        },
        "required": ["graph", "passes"]
    })
}

fn handler_glass_shader_pass_configure(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) => g.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
        return McpResponse::invalid_params(None, "El nombre del grafo no puede contener '/', '\\' ni '..'");
    }
    let nombres = match ctx.args.get("passes").and_then(|v| v.as_array()) {
        Some(a) if !a.is_empty() => a.clone(),
        _ => return McpResponse::invalid_params(None, "Field 'passes' is required (array no vacío)"),
    };
    let mut pases = Vec::new();
    for n in &nombres {
        let Some(txt) = n.as_str() else {
            return McpResponse::invalid_params(None, "Cada pase debe ser un string");
        };
        match serde_json::from_value::<glass_core::shader_graph::PassKind>(json!(txt)) {
            Ok(p) => pases.push(p),
            Err(_) => {
                return McpResponse::invalid_params(
                    None,
                    "Pase no válido: usa Forward, Shadow u Outline",
                )
            }
        }
    }
    let ruta = format!("assets/shader_graphs/{}.graph.json", graph);
    let mut grafo: glass_core::shader_graph::ShaderGraph =
        match std::fs::read_to_string(&ruta)
            .ok()
            .and_then(|t| glass_core::shader_graph::ShaderGraph::from_json(&t).ok())
        {
            Some(g) => g,
            None => {
                return McpResponse::error(
                    None,
                    -32000,
                    format!("No se pudo leer o parsear {}", ruta),
                )
            }
        };
    grafo.passes = pases.clone();
    match serde_json::to_string_pretty(&grafo)
        .ok()
        .and_then(|t| std::fs::write(&ruta, t).ok())
    {
        Some(()) => McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "graph": graph,
                        "passes": pases.iter().map(|p| format!("{:?}", p)).collect::<Vec<_>>()
                    })).unwrap()
                }]
            }),
        ),
        None => McpResponse::error(None, -32000, format!("No se pudo escribir {}", ruta)),
    }
}

// --- glass_shader_preset_apply (orden 104, mutante) ---

fn schema_glass_shader_preset_apply() -> Value {
    json!({
        "type": "object",
        "properties": {
            "graph": { "type": "string" },
            "preset": { "type": "string" },
            "entity_id": { "type": "number" }
        },
        "required": ["graph", "preset", "entity_id"]
    })
}

fn handler_glass_shader_preset_apply(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let graph = match ctx.args.get("graph").and_then(|v| v.as_str()) {
        Some(g) => g.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'graph' is required"),
    };
    let preset = match ctx.args.get("preset").and_then(|v| v.as_str()) {
        Some(p) => p.to_string(),
        None => return McpResponse::invalid_params(None, "Field 'preset' is required"),
    };
    if graph.contains('/') || graph.contains('\\') || graph.contains("..")
        || preset.contains('/') || preset.contains('\\') || preset.contains("..")
    {
        return McpResponse::invalid_params(None, "graph/preset no pueden contener '/', '\\' ni '..'");
    }
    let entity_id = match ctx.args.get("entity_id").and_then(|n| n.as_u64()) {
        Some(v) => v,
        None => return McpResponse::invalid_params(None, "Field 'entity_id' is required"),
    };
    let ruta = format!("assets/shader_graphs/{}.{}.preset.json", graph, preset);
    let doc: serde_json::Value = match std::fs::read_to_string(&ruta)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(d) => d,
        None => {
            return McpResponse::error(
                None,
                -32000,
                format!("No se pudo leer o parsear {}", ruta),
            )
        }
    };
    let Some(props) = doc.get("properties").and_then(|p| p.as_object()) else {
        return McpResponse::invalid_params(None, "El preset no trae un objeto 'properties'");
    };
    let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == entity_id) else {
        return McpResponse::error(None, -32004, "Entity not found");
    };
    let Some(mesh) = ent.mesh.as_mut() else {
        return McpResponse::invalid_params(None, "La entidad no tiene MeshData");
    };
    if mesh.shader != format!("graph:{}", graph) {
        return McpResponse::error(
            None,
            -32004,
            format!("La entidad no usa el grafo '{}' (usa '{}')", graph, mesh.shader),
        );
    }
    let mut aplicadas: Vec<String> = Vec::new();
    for (k, v) in props {
        mesh.shader_properties.insert(k.clone(), v.clone());
        aplicadas.push(k.clone());
    }
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "graph": graph,
                    "preset": preset,
                    "entity_id": entity_id,
                    "applied": aplicadas
                })).unwrap()
            }]
        }),
    )
}

/// Definiciones verbatim de la familia shader, en orden de `tools/list`.
pub static DEFS_SHADER: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_reload_shaders",
        descripcion: "Activa el flag shaders_reloaded_flag de la escena. ATENCIÓN: los shaders SPIR-V están embebidos en el binario con include_bytes!, por lo que esta llamada NO reconstruye el pipeline en caliente; exige recompilar glass_renderer y reiniciar el motor.",
        input_schema: schema_glass_reload_shaders,
        handler: handler_glass_reload_shaders,
        mutante: true,
        orden: 4,
    },
    ToolDef {
        nombre: "glass_texture2d_probe",
        descripcion: "Crea una Texture2D por la fachada real en el editor en vivo con un patrón determinista y devuelve formato, mipmap_count, tamaño y hash de los datos crudos y si el round-trip LoadRaw/GetRaw cierra. Un formato sin diseño devuelve ok=false con el error declarado. Mutante: pasa por la cola de la app (APP_EXEC).",
        input_schema: schema_glass_texture2d_probe,
        handler: handler_glass_texture2d_probe,
        mutante: true,
        orden: 20,
    },
    ToolDef {
        nombre: "glass_texture_info",
        descripcion: "Texturas cargadas en VRAM (Fase 2): formato Vulkan (RGBA8 o BC), dimensiones, niveles de mip y bytes por textura, con el total. Parámetro opcional model para filtrar por clave de modelo.",
        input_schema: schema_glass_texture_info,
        handler: handler_glass_texture_info,
        mutante: false,
        orden: 97,
    },
    ToolDef {
        nombre: "glass_shader_schema_get",
        descripcion: "Esquema de propiedades declaradas por un grafo de shaders (Fase 2S): nombre, tipo y valor por defecto de cada propiedad editable desde el material. Parámetro graph requerido.",
        input_schema: schema_glass_shader_schema_get,
        handler: handler_glass_shader_schema_get,
        mutante: false,
        orden: 98,
    },
    ToolDef {
        nombre: "glass_shader_graph_validate",
        descripcion: "Valida un grafo de shader en disco (Fase 2S): lee assets/shader_graphs/<graph>.graph.json, comprueba que el JSON deserializa como ShaderGraph y que compila el fragment y el vertex shader. Devuelve valid=false con el error concreto si algo falla.",
        input_schema: schema_glass_shader_graph_validate,
        handler: handler_glass_shader_graph_validate,
        mutante: false,
        orden: 100,
    },
    ToolDef {
        nombre: "glass_shader_node_add",
        descripcion: "Añade un nodo a un grafo de shader editando el .graph.json en disco (Fase 2S): carga assets/shader_graphs/<graph>.graph.json, inserta el nodo con un id nuevo (máximo + 1) y reescribe el archivo. El cambio requiere recompilar el .spv para verse en el motor.",
        input_schema: schema_glass_shader_node_add,
        handler: handler_glass_shader_node_add,
        mutante: true,
        orden: 101,
    },
    ToolDef {
        nombre: "glass_shader_compile_check",
        descripcion: "Comprobación completa de un grafo (Fase 2S): parsea y compila el .graph.json a GLSL y verifica que su .spv exista en assets/shaders. ready=true solo si compila y el .spv está presente; si no, el motor dibuja esas entidades con el material de error magenta.",
        input_schema: schema_glass_shader_compile_check,
        handler: handler_glass_shader_compile_check,
        mutante: false,
        orden: 102,
    },
    ToolDef {
        nombre: "glass_shader_pass_configure",
        descripcion: "Fija los pases de render de un grafo en su .graph.json en disco (Fase 2S): Forward (dibujo normal), Shadow (su etapa de vértices proyecta la sombra del sol, con recorte si declara la propiedad alpha_clip) y Outline (contorno toon, S5). El cambio se aplica al reiniciar el motor, que es cuando se registran los pipelines.",
        input_schema: schema_glass_shader_pass_configure,
        handler: handler_glass_shader_pass_configure,
        mutante: true,
        orden: 103,
    },
    ToolDef {
        nombre: "glass_shader_preset_apply",
        descripcion: "Aplica un preset de propiedades a una entidad viva (Fase 2S): lee assets/shader_graphs/<graph>.<preset>.preset.json (un objeto con 'properties') y escribe cada propiedad en los shader_properties de la entidad, que debe usar ese grafo. El efecto es inmediato en el siguiente frame.",
        input_schema: schema_glass_shader_preset_apply,
        handler: handler_glass_shader_preset_apply,
        mutante: true,
        orden: 104,
    },
];
