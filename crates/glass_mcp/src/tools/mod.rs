//! Registro estático de tools MCP (P0 del refactor).
//!
//! En este primer paquete solo vive la herramienta canario
//! `glass_memory_stats`; el resto sigue en el match transitorio
//! `execute_tool_legacy` de `server.rs`.

use crate::protocol::McpResponse;
use crate::scene::SceneState;
use serde_json::Value;

use super::McpServer;

/// Contexto de ejecución de una tool del registro.
pub struct ToolCtx<'a> {
    pub scene: &'a mut SceneState,
    pub server: &'a McpServer,
    pub args: &'a Value,
}

/// Definición de una tool del registro estático.
pub struct ToolDef {
    pub nombre: &'static str,
    pub descripcion: &'static str,
    pub input_schema: fn() -> Value,
    pub handler: fn(&mut ToolCtx) -> McpResponse,
    pub mutante: bool,
    pub orden: usize,
}

/// Esquema vacío de la canario.
fn schema_glass_memory_stats() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {}
    })
}

/// Handler de la canario. El `id` JSON-RPC lo reinyecta el despachador
/// (`execute_tool`) después de llamar al handler: el diseño de `ToolCtx`
/// no incluye el id de la petición.
fn handler_glass_memory_stats(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let pm = glass_core::profiling::process_memory_snapshot();
    let gpu = glass_core::profiling::gpu_memory_snapshot();
    let datos = serde_json::json!({
        "process": serde_json::to_value(pm).unwrap_or(serde_json::json!({})),
        "gpu": serde_json::to_value(gpu).unwrap_or(serde_json::Value::Null)
    });
    let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
    McpResponse::success(
        None,
        serde_json::json!({"content": [{"type": "text", "text": texto}]}),
    )
}

/// Registro estático de tools ya movidas. El orden `82` es la posición
/// actual de `glass_memory_stats` en `tools/list` (0-based sobre 106).
pub static REGISTRO: &[ToolDef] = &[ToolDef {
    nombre: "glass_memory_stats",
    descripcion: "Devuelve la memoria del proceso (RSS actual y pico; en Linux, de /proc/self/status) y la memoria GPU del allocator de Vulkan (asignada y capacidad) si el motor la registró en este proceso. Lo no disponible va como null, nunca inventado.",
    input_schema: schema_glass_memory_stats,
    handler: handler_glass_memory_stats,
    mutante: false,
    orden: 83,
}];

/// Nombres que siguen en el match transitorio `execute_tool_legacy`
/// (96 brazos; lista generada por el inventario de P0, encoge en cada
/// paquete de familia y se borra en P9).
pub const LEGACY_TOOLS: &[&str] = &[
    "glass_get_scene_hierarchy",
    "glass_create_entity",
    "glass_batch_spawn_entities",
    "glass_inspect_spatial",
    "glass_list_portals",
    "glass_frame_timing",
    "glass_application_info",
    "glass_destroy_immediate_probe",
    "glass_render_stats",
    "glass_render_lighting_debug",
    "glass_light_assignment",
    "glass_texture_info",
    "glass_shader_schema_get",
    "glass_material_property_set",
    "glass_shader_graph_validate",
    "glass_shader_node_add",
    "glass_shader_compile_check",
    "glass_shader_pass_configure",
    "glass_render_pass_stats",
    "glass_shader_preset_apply",
    "glass_render_draw_stats",
    "glass_character_state",
    "glass_physics_cast",
    "glass_list_contact_events",
    "glass_modify_component",
    "glass_capture_viewport",
    "glass_reload_shaders",
    "glass_setup_platformer_scene",
    "glass_play_audio",
    "glass_audio_buses",
    "glass_animator_state",
    "glass_animator_set_param",
    "glass_ui_tree",
    "glass_ui_stats",
    "glass_ui_style_get",
    "glass_ui_style_set",
    "glass_material_set",
    "glass_material_create",
    "glass_ui_create",
    "glass_transform_stats",
    "glass_asset_validate",
    "glass_asset_reload",
    "glass_import_unitypackage",
    "glass_import_inspect",
    "glass_import_model",
    "glass_destroy_entity",
    "glass_prefab_list",
    "glass_prefab_create",
    "glass_component_get",
    "glass_component_set",
    "glass_prefab_create_variant",
    "glass_prefab_instantiate",
    "glass_prefab_revert",
    "glass_prefab_overrides",
    "glass_queue_submit",
    "glass_queue_status",
    "glass_particle_emitter",
    "glass_particle_emit",
    "glass_particle_stats",
    "glass_get_audio_status",
    "glass_simulate_player",
    "glass_bake_lightmap",
    "glass_get_input_axes",
    "glass_list_materials",
    "glass_set_entity_material",
    "glass_set_ui_text",
    "glass_scene_list",
    "glass_scene_load",
    "glass_physmat_list",
    "glass_physmat_get",
    "glass_material_get",
    "glass_physmat_set",
    "glass_entity_set",
    "glass_entity_duplicate",
    "glass_find_entities",
    "glass_animator_play",
    "glass_animator_info",
    "glass_audio_source_control",
    "glass_console_log",
    "glass_resources_load",
    "glass_instance_id",
    "glass_instantiate",
    "glass_texture2d_probe",
    "glass_lightprobes_info",
    "glass_scripts_list",
    "glass_scripts_compile",
    "glass_list_assets",
    "glass_physics_apply",
    "glass_physics_settings",
    "glass_mesh_enter_edit",
    "glass_mesh_apply_op",
    "glass_mesh_undo",
    "glass_mesh_redo",
    "glass_mesh_set_dimension",
    "glass_mesh_get_stats",
    "glass_mesh_bake",
];

/// Serializa una definición con el MISMO orden de campos que el JSON en
/// línea histórico: `name`, `description`, `inputSchema`.
pub fn definicion_json(def: &ToolDef) -> Value {
    serde_json::json!({
        "name": def.nombre,
        "description": def.descripcion,
        "inputSchema": (def.input_schema)()
    })
}

/// Definición por índice de orden de `tools/list` (0-based).
pub fn definicion_por_orden(orden: usize) -> Value {
    let def = REGISTRO
        .iter()
        .find(|d| d.orden == orden)
        .unwrap_or_else(|| panic!("No hay tool de registro en el orden {orden}"));
    definicion_json(def)
}

#[cfg(test)]
mod caracterizacion;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;
    use std::time::Duration;

    fn servidor() -> McpServer {
        McpServer::new(std::sync::Arc::new(std::sync::Mutex::new(
            crate::scene::SceneState::new(),
        )))
    }

    fn llamar(srv: &McpServer, tool: &str, args: Value) -> String {
        let req = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{}","arguments":{}}}}}"#,
            tool, args
        );
        srv.handle_json(&req).unwrap_or_default()
    }

    #[test]
    fn registro_sin_duplicados() {
        let mut vistos = HashSet::new();
        for def in REGISTRO {
            assert!(vistos.insert(def.nombre), "tool duplicada: {}", def.nombre);
        }
    }

    #[test]
    fn registro_sin_solape_con_legacy() {
        for def in REGISTRO {
            assert!(
                !LEGACY_TOOLS.contains(&def.nombre),
                "{} está en REGISTRO y en LEGACY_TOOLS",
                def.nombre
            );
        }
    }

    #[test]
    fn union_registro_legacy_especiales_da_107() {
        const ESPECIALES: &[&str] = &[
            "glass_profiler_snapshot",
            "glass_editor_camera",
            "glass_editor_selection",
            "glass_eventsystem_info",
            "glass_play_control",
            "glass_pointer_event",
            "glass_redo",
            "glass_scene_new",
            "glass_scene_save",
            "glass_undo",
        ];
        let mut nombres = HashSet::new();
        for def in REGISTRO {
            nombres.insert(def.nombre);
        }
        for nombre in LEGACY_TOOLS {
            nombres.insert(*nombre);
        }
        for nombre in ESPECIALES {
            nombres.insert(*nombre);
        }
        assert_eq!(nombres.len(), 107);
    }

    #[test]
    fn canario_no_es_mutante() {
        let def = REGISTRO
            .iter()
            .find(|d| d.nombre == "glass_memory_stats")
            .expect("canario presente");
        assert!(!def.mutante);
        assert!(!crate::server::is_mutating_tool(def.nombre));
    }

    #[test]
    fn profiler_responde_sin_tomar_el_candado_de_escena() {
        let srv = std::sync::Arc::new(servidor());
        let guard = srv.scene.lock().unwrap();
        let srv_hilo = std::sync::Arc::clone(&srv);
        let (tx, rx) = std::sync::mpsc::channel();
        let hilo = std::thread::spawn(move || {
            let resp = llamar(&srv_hilo, "glass_profiler_snapshot", json!({}));
            let _ = tx.send(resp);
        });
        let resp = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("glass_profiler_snapshot no debe bloquearse con la escena ocupada");
        drop(guard);
        hilo.join().unwrap();
        // Con la escena ocupada responde al instante «ocupado» (-32003):
        // lo que se exige es que no se bloquee esperando el candado.
        assert!(
            resp.contains("\"result\"") || resp.contains("-32003"),
            "respuesta inesperada: {resp}"
        );
    }

    #[test]
    fn tools_list_coloca_la_canario_desde_el_registro() {
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
            .expect("respuesta tools/list");
        let v: Value = serde_json::from_str(&resp).unwrap();
        let tools = v["result"]["tools"].as_array().expect("array tools");
        let idx = tools
            .iter()
            .position(|t| t["name"] == "glass_memory_stats")
            .expect("canario listada");
        assert_eq!(idx, 83);
        assert_eq!(tools[idx], definicion_por_orden(83));
    }

    // Dorada generada desde main a10475d (antes del refactor): hash FNV-1a
    // de la secuencia nombre+descripción de tools/list, en orden.
    const TOOLS_LIST_GOLDEN_HASH: u64 = 5245935908362064450;

    #[test]
    fn snapshot_tools_list_contra_dorada() {
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
            .expect("respuesta tools/list");
        let v: Value = serde_json::from_str(&resp).unwrap();
        let tools = v["result"]["tools"].as_array().expect("array tools");
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for t in tools {
            for s in [
                t["name"].as_str().unwrap_or(""),
                t["description"].as_str().unwrap_or(""),
            ] {
                for b in s.as_bytes() {
                    hash ^= *b as u64;
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        assert_eq!(hash, TOOLS_LIST_GOLDEN_HASH);
    }
}
