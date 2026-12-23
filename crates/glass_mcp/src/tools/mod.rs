//! Registro estático único de tools MCP (refactor P0–P9).
//!
//! Cada familia vive en su módulo y aporta su `DEFS_*`; `REGISTRO`
//! las concatena y es la única fuente de despacho y de `tools/list`.

pub mod escena;
pub mod render;
pub mod shader;
pub mod ui;
pub mod audio_anim;
pub mod fisica;
pub mod import_prefab;
pub mod resto;
pub mod cierre;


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
#[derive(Clone, Copy)]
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

/// Registro estático de tools ya movidas. El orden `83` es la posición
/// actual de `glass_memory_stats` en `tools/list` (0-based sobre 106).
const REGISTRO_ARR: [ToolDef; 114] = {
    let canario = ToolDef {
        nombre: "glass_memory_stats",
        descripcion: "Devuelve la memoria del proceso (RSS actual y pico; en Linux, de /proc/self/status) y la memoria GPU del allocator de Vulkan (asignada y capacidad) si el motor la registró en este proceso. Lo no disponible va como null, nunca inventado.",
        input_schema: schema_glass_memory_stats,
        handler: handler_glass_memory_stats,
        mutante: false,
        orden: 83,
    };
    let mut arr = [canario; 114];
    let mut i = 0;
    while i < escena::DEFS_ESCENA.len() {
        arr[i + 1] = escena::DEFS_ESCENA[i];
        i += 1;
    }
    let mut j = 0;
    while j < render::DEFS_RENDER.len() {
        arr[i + 1 + j] = render::DEFS_RENDER[j];
        j += 1;
    }
    let mut k = 0;
    while k < shader::DEFS_SHADER.len() {
        arr[i + 1 + j + k] = shader::DEFS_SHADER[k];
        k += 1;
    }
    let mut l = 0;
    while l < ui::DEFS_UI.len() {
        arr[i + 1 + j + k + l] = ui::DEFS_UI[l];
        l += 1;
    }
    let mut m = 0;
    while m < audio_anim::DEFS_AUDIO_ANIM.len() {
        arr[i + 1 + j + k + l + m] = audio_anim::DEFS_AUDIO_ANIM[m];
        m += 1;
    }
    let mut n = 0;
    while n < fisica::DEFS_FISICA.len() {
        arr[i + 1 + j + k + l + m + n] = fisica::DEFS_FISICA[n];
        n += 1;
    }
    let mut p = 0;
    while p < import_prefab::DEFS_IMPORT_PREFAB.len() {
        arr[i + 1 + j + k + l + m + n + p] = import_prefab::DEFS_IMPORT_PREFAB[p];
        p += 1;
    }
    let mut q = 0;
    while q < resto::DEFS_RESTO.len() {
        arr[i + 1 + j + k + l + m + n + p + q] = resto::DEFS_RESTO[q];
        q += 1;
    }
    let mut r = 0;
    while r < cierre::DEFS_CIERRE.len() {
        arr[i + 1 + j + k + l + m + n + p + q + r] = cierre::DEFS_CIERRE[r];
        r += 1;
    }
    arr
};

pub static REGISTRO: &[ToolDef] = &REGISTRO_ARR;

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
    fn registro_cubre_las_114_tools() {
        // P9: sin legacy ni especiales, el registro es todo el MCP.
        // PS-7 añade glass_lifecycle_probe al final (108 -> 109).
        // Frente núcleo añade glass_nucleo_probe al final (109 -> 110).
        // Medición NeoFPS añade glass_script_inspect al final (110 -> 111).
        // Conversor Input System añade glass_replace_script_class (111 -> 112).
        // Diagnóstico de entrada en vivo añade glass_input_state (112 -> 113).
        // Lightmaps multi-atlas añade glass_lightmap_info (113 -> 114).
        assert_eq!(REGISTRO.len(), 114);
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
    // Regenerada al integrar PS-6: el único cambio es la herramienta
    // nueva `glass_screenshot_probe` añadida al final de la lista
    // (107 -> 108), sin mover ninguna posición existente.
    // Regenerada en PS-7: `glass_lifecycle_probe` al final (108 -> 109).
    // Regenerada en el frente núcleo: `glass_nucleo_probe` al final
    // (109 -> 110), sin mover ninguna posición existente.
    // Regenerada al añadir `glass_script_inspect` al final (110 -> 111).
    // Regenerada al añadir `glass_replace_script_class` (111 -> 112).
    // Regenerada al ampliar `glass_editor_selection` con
    // set_collider_edit (misma tool, descripción nueva).
    // Regenerada al añadir `glass_lightmap_info` (113 -> 114).
    // Regenerada al ampliar `glass_input_state` con el bloque
    // cursor foco/grab (misma tool, descripción nueva).
    const TOOLS_LIST_GOLDEN_HASH: u64 = 9871051035226288444;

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
