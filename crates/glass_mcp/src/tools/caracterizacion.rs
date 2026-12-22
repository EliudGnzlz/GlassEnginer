//! Red de caracterización de las respuestas MCP (P0, iteración 2).
//!
//! Norma de normalización (no se normaliza nada más):
//! - En cualquier objeto JSON, los valores de las claves `id`, `entity_id`,
//!   `hash`, `timestamp`, `time_ms` y `duration_ms` se sustituyen por `<N>`
//!   (recursivo).
//! - En textos, se enmascaran rachas hexadecimales de 16+ caracteres por
//!   `<HASH>` y rutas absolutas que contengan `/home/` por `<PATH>`.
//!
//! Las herramientas de `ESTRUCTURALES` no tienen dorada: solo se exige que
//! respondan JSON-RPC válido con `result` o `error`. El resto se compara
//! contra `tests/caracterizacion_doradas.json`.
//!
//! Para regenerar doradas:
//! `GLASS_BLESS_CARACTERIZACION=1 cargo test -p glass_mcp caracterizacion`
//! El archivo de doradas debe existir para compilar (`include_str!`); si es
//! la primera vez, puede arrancar con `{}`.

use super::McpServer;
use crate::scene::SceneState;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Herramientas cuya respuesta no es determinista o depende de GPU/app.
/// No llevan dorada; solo se valida la forma JSON-RPC de la respuesta.
pub const ESTRUCTURALES: &[&str] = &[
    // Depende del registro global de entrada que otros tests pueblan en
    // paralelo: su texto cambia según el orden de ejecución.
    "glass_get_input_axes",
    "glass_input_state",
    "glass_capture_viewport",
    "glass_console_log",
    "glass_profiler_snapshot",
    "glass_frame_timing",
    "glass_memory_stats",
    "glass_render_stats",
    // Depende de si el entorno localiza la fachada C# (GLASS_FACADE_CSPROJ
    // o junto al ejecutable): en CI la encuentra y lista 272 clases; en la
    // VM no y devuelve -32004. Cazado en el CI de P4 (#1270).
    "glass_scripts_list",
];

const DORADAS_JSON: &str = include_str!("../../tests/caracterizacion_doradas.json");

fn servidor() -> McpServer {
    McpServer::new(Arc::new(Mutex::new(SceneState::new())))
}

fn herramientas_listadas(srv: &McpServer) -> Vec<String> {
    let resp = srv
        .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
        .expect("respuesta tools/list");
    let valor: Value = serde_json::from_str(&resp)
        .unwrap_or_else(|e| panic!("tools/list no devolvió JSON: {e}; respuesta={resp}"));
    let tools = valor
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("tools/list sin result.tools: {resp}"));
    tools
        .iter()
        .map(|t| {
            t.get("name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("herramienta sin name en tools/list: {t}"))
                .to_string()
        })
        .collect()
}

fn ejecutar_caso(nombre: &str) -> Value {
    // Servidor nuevo por caso: escena fresca, sin estado acumulado.
    let srv = servidor();
    let req = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{}","arguments":{{}}}}}}"#,
        nombre
    );
    let texto = srv
        .handle_json(&req)
        .unwrap_or_else(|| panic!("handle_json sin respuesta para {nombre}"));
    serde_json::from_str(&texto)
        .unwrap_or_else(|e| panic!("respuesta no JSON para {nombre}: {e}; respuesta={texto}"))
}

fn validar_json_rpc(nombre: &str, respuesta: &Value) {
    let obj = respuesta
        .as_object()
        .unwrap_or_else(|| panic!("{nombre}: la respuesta no es un objeto JSON: {respuesta}"));
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        panic!("{nombre}: respuesta sin jsonrpc=\"2.0\": {respuesta}");
    }
    if obj.get("id") != Some(&json!(1)) {
        panic!("{nombre}: id JSON-RPC distinto de 1: {respuesta}");
    }
    let tiene_result = obj.contains_key("result");
    let tiene_error = obj.contains_key("error");
    if !tiene_result && !tiene_error {
        panic!("{nombre}: JSON-RPC sin result ni error: {respuesta}");
    }
    if tiene_result && tiene_error {
        panic!("{nombre}: JSON-RPC con result y error a la vez: {respuesta}");
    }
}

fn es_campo_normalizado(clave: &str) -> bool {
    matches!(
        clave,
        "id" | "entity_id" | "hash" | "timestamp" | "time_ms" | "duration_ms"
    )
}

fn normalizar(valor: &Value) -> Value {
    match valor {
        Value::Object(mapa) => {
            let mut salida = serde_json::Map::new();
            for (clave, hijo) in mapa {
                if es_campo_normalizado(clave) {
                    salida.insert(clave.clone(), Value::String("<N>".to_string()));
                } else {
                    salida.insert(clave.clone(), normalizar(hijo));
                }
            }
            Value::Object(salida)
        }
        Value::Array(items) => Value::Array(items.iter().map(normalizar).collect()),
        Value::String(texto) => Value::String(normalizar_texto(texto)),
        _ => valor.clone(),
    }
}

fn normalizar_texto(texto: &str) -> String {
    enmascarar_hashes(&enmascarar_rutas(texto))
}

fn es_inicio_home(chars: &[char], i: usize) -> bool {
    i + 6 <= chars.len()
        && chars[i] == '/'
        && chars[i + 1] == 'h'
        && chars[i + 2] == 'o'
        && chars[i + 3] == 'm'
        && chars[i + 4] == 'e'
        && chars[i + 5] == '/'
}

fn es_delimitador_ruta(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '`' | ',' | ';' | ':' | '(' | ')' | '[' | ']' | '{' | '}' | '<'
                | '>' | '='
        )
}

fn enmascarar_rutas(texto: &str) -> String {
    let chars: Vec<char> = texto.chars().collect();
    let mut salida = String::new();
    let mut i = 0;
    while i < chars.len() {
        if es_inicio_home(&chars, i) {
            let mut inicio = i;
            while inicio > 0 && !es_delimitador_ruta(chars[inicio - 1]) {
                inicio -= 1;
            }
            if chars[inicio] == '/' {
                let mut fin = i + 6;
                while fin < chars.len() && !es_delimitador_ruta(chars[fin]) {
                    fin += 1;
                }
                salida.push_str("<PATH>");
                i = fin;
                continue;
            }
        }
        salida.push(chars[i]);
        i += 1;
    }
    salida
}

fn enmascarar_hashes(texto: &str) -> String {
    let chars: Vec<char> = texto.chars().collect();
    let mut salida = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_hexdigit() {
            let inicio = i;
            while i < chars.len() && chars[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i - inicio >= 16 {
                salida.push_str("<HASH>");
            } else {
                for c in &chars[inicio..i] {
                    salida.push(*c);
                }
            }
        } else {
            salida.push(chars[i]);
            i += 1;
        }
    }
    salida
}

fn leer_doradas() -> BTreeMap<String, Value> {
    let valor: Value = serde_json::from_str(DORADAS_JSON)
        .unwrap_or_else(|e| panic!("caracterizacion_doradas.json inválido: {e}"));
    let obj = valor
        .as_object()
        .unwrap_or_else(|| panic!("caracterizacion_doradas.json debe ser un objeto JSON"));
    obj.iter()
        .map(|(nombre, respuesta)| (nombre.clone(), respuesta.clone()))
        .collect()
}

fn escribir_doradas(doradas: &BTreeMap<String, Value>) {
    let mut ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    ruta.push("tests");
    ruta.push("caracterizacion_doradas.json");
    let texto = serde_json::to_string_pretty(doradas)
        .unwrap_or_else(|e| panic!("no se pudieron serializar las doradas: {e}"));
    fs::write(&ruta, format!("{texto}\n"))
        .unwrap_or_else(|e| panic!("no se pudo escribir {}: {e}", ruta.display()));
}

fn modo_bendecir() -> bool {
    env::var("GLASS_BLESS_CARACTERIZACION").ok().as_deref() == Some("1")
}

#[test]
fn caracterizacion_contra_doradas() {
    let listado = servidor();
    let herramientas = herramientas_listadas(&listado);
    assert_eq!(
        herramientas.len(),
        114,
        "tools/list debe enumerar 114 herramientas; enumeró {}",
        herramientas.len()
    );
    let unicas: BTreeSet<&str> = herramientas.iter().map(String::as_str).collect();
    assert_eq!(
        unicas.len(),
        herramientas.len(),
        "tools/list contiene nombres de herramienta duplicados"
    );

    let mut casos = BTreeMap::new();
    for nombre in &herramientas {
        // `ejecutar_caso` crea un servidor nuevo: una escena fresca por caso.
        let respuesta = ejecutar_caso(nombre);
        if ESTRUCTURALES.contains(&nombre.as_str()) {
            validar_json_rpc(nombre, &respuesta);
        }
        casos.insert(nombre.clone(), normalizar(&respuesta));
    }

    // Red de seguridad: todo lo listado tiene caso y no hay casos huérfanos.
    for nombre in &herramientas {
        if !casos.contains_key(nombre) {
            panic!("falta caso para herramienta listada: {nombre}");
        }
    }
    for nombre in casos.keys() {
        if !herramientas.contains(nombre) {
            panic!("caso sin herramienta listada: {nombre}");
        }
    }

    if modo_bendecir() {
        let mut doradas = BTreeMap::new();
        for (nombre, respuesta) in &casos {
            if !ESTRUCTURALES.contains(&nombre.as_str()) {
                doradas.insert(nombre.clone(), respuesta.clone());
            }
        }
        escribir_doradas(&doradas);
        return;
    }

    let doradas = leer_doradas();

    // Una dorada solo es válida si corresponde a una herramienta listada.
    for nombre in doradas.keys() {
        if !herramientas.contains(nombre) {
            panic!("dorada sin herramienta listada en tools/list: {nombre}");
        }
    }

    for nombre in &herramientas {
        if ESTRUCTURALES.contains(&nombre.as_str()) {
            continue;
        }
        let esperado = doradas
            .get(nombre)
            .unwrap_or_else(|| panic!("falta dorada/caso para herramienta listada: {nombre}"));
        let obtenido = casos
            .get(nombre)
            .unwrap_or_else(|| panic!("falta caso para herramienta listada: {nombre}"));
        if obtenido != esperado {
            panic!(
                "caracterización distinta para {nombre}:\nesperado: {}\nobtenido: {}",
                serde_json::to_string_pretty(esperado).unwrap_or_default(),
                serde_json::to_string_pretty(obtenido).unwrap_or_default()
            );
        }
    }
}
