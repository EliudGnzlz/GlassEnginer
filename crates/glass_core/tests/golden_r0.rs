//! Test golden R0: la ruta legacy compila byte a byte.
//!
//! Compila los 16 `.graph.json` de `assets/shader_graphs/` y los 6 presets
//! de la librería (`assets/engine/shader_graphs/`) con el codegen actual y compara
//! el resultado con las doradas:
//! - GLSL: `crates/glass_core/tests/doradas_glsl/<nombre>.{frag,vert}.glsl`
//!   (texto exacto).
//! - SPIR-V: los `.spv` que hoy carga el motor en `assets/shaders/`
//!   (21 archivos: 16 de fragmento y 5 de vértice), compilados con
//!   `glslangValidator`. Las copias congeladas en
//!   `~/workspace/glass-engine/doradas_r0/` (R0, 2026-11-28) son byte a byte
//!   idénticas a las de `assets/shaders/`, pero el test solo lee del repo
//!   para que también corra en CI.
//!
//! Las doradas GLSL se generaron con el compilador actual (2026-11-28,
//! R1a1) y las doradas SPIR-V con `glslangValidator` 15.1.0. El SPIR-V
//! byte a byte depende de la versión de `glslangValidator`: si una
//! diferencia aparece, el mensaje de fallo incluye la versión instalada
//! para diagnosticar si es el codegen o el compilador externo. En CI lo
//! instala el workflow (`glslang-tools`).
//!
//! Requiere `glslangValidator` en el PATH (o la ruta exacta en la variable
//! `GLSLANG_VALIDATOR`), igual que `dump_graph.rs` usa hoy para regenerar
//! los `.spv`.

use std::path::{Path, PathBuf};
use std::process::Command;

use glass_core::shader_graph::ShaderGraph;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn resolver_glslang_validator() -> String {
    std::env::var("GLSLANG_VALIDATOR").unwrap_or_else(|_| "glslangValidator".to_string())
}

/// Primera línea de `glslangValidator --version` (p. ej. "Glslang Version:
/// 11:15.1.0"), para que un fallo de SPIR-V diga con qué versión se
/// compiló. Si no se puede ejecutar, "desconocida".
fn version_glslang() -> String {
    let bin = resolver_glslang_validator();
    match Command::new(&bin).arg("--version").output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("sin versión")
            .trim()
            .to_string(),
        _ => format!("desconocida ({bin} no ejecutable)"),
    }
}

fn compilar_a_spirv(glsl: &str, stage: &str, tmp_dir: &Path, nombre_base: &str) -> Vec<u8> {
    let entrada = tmp_dir.join(format!("{nombre_base}.{stage}"));
    let salida = tmp_dir.join(format!("{nombre_base}.{stage}.spv"));
    std::fs::write(&entrada, glsl).expect("no se pudo escribir el GLSL temporal");
    let bin = resolver_glslang_validator();
    let status = Command::new(&bin)
        .arg("-V")
        .arg(&entrada)
        .arg("-o")
        .arg(&salida)
        .status()
        .unwrap_or_else(|e| {
            panic!("no se pudo ejecutar '{bin}' (se esperaba en PATH o en GLSLANG_VALIDATOR): {e}")
        });
    assert!(status.success(), "glslangValidator falló compilando {}", entrada.display());
    std::fs::read(&salida).expect("no se pudo leer el .spv generado")
}

struct Caso {
    nombre: String,
    json: String,
}

fn casos_de_assets() -> Vec<Caso> {
    let dir = repo_root().join("assets/shader_graphs");
    let mut casos = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", dir.display())) {
        let entry = entry.expect("entrada de directorio inválida");
        let ruta = entry.path();
        if ruta.extension().and_then(|e| e.to_str()) == Some("json")
            && ruta.to_string_lossy().ends_with(".graph.json")
        {
            let nombre = ruta
                .file_name()
                .unwrap()
                .to_string_lossy()
                .trim_end_matches(".graph.json")
                .to_string();
            let json = std::fs::read_to_string(&ruta).expect("no se pudo leer el .graph.json");
            casos.push(Caso { nombre, json });
        }
    }
    casos.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    // Ojo: en R0 se contaron 17 por error; el archivo 17 es
    // `toon_demo.suave.preset.json`, que no es un `.graph.json`.
    // `r9test` queda fuera de la dorada: es el grafo de verificación del
    // hot reload de R9 (lo usa `MuestraR9.scene.json`), no un activo
    // heredado, y se edita durante la verificación.
    casos.retain(|c| c.nombre != "r9test");
    assert_eq!(
        casos.len(),
        16,
        "se esperaban 16 .graph.json heredados en assets/shader_graphs, se encontraron {}",
        casos.len()
    );
    casos
}

/// Presets que coinciden con su `.graph.json` (se comparan contra sus
/// doradas como los archivos) y presets que derivaron de su archivo (solo
/// se comprueba que compilan y son deterministas; la deriva es un dato de
/// contenido, no un fallo del codegen).
///
/// La comparación es del grafo entero (nombre, nodos, aristas, propiedades
/// y pases): si la función del preset y el archivo guardan el mismo grafo,
/// no hay deriva. Un v2 sin novedades es semánticamente un v1, así que los
/// campos v2 con valores por defecto no cuentan como diferencia.
///
/// Deriva conocida a 2026-11-28 (R1a1): `agua` y `laser` — sus funciones en
/// `presets` usan nodos `Property` (versión post-2S) mientras sus
/// `.graph.json` guardan colores fijos (versión pre-2S). Si esta lista
/// cambia, el test falla a propósito: o alguien resincronizó un preset con
/// su archivo (bien: actualizar la lista) o apareció una deriva nueva
/// (revisar antes de aceptar).
fn casos_de_presets() -> (Vec<Caso>, Vec<String>) {
    let nombres = ["agua", "espuma", "fragmentos", "laser", "brisa", "tormenta_arena"];
    let lib_dir = repo_root().join("assets/engine/shader_graphs");
    let mut todos = Vec::new();
    for nombre in nombres {
        let ruta_lib = lib_dir.join(format!("{nombre}.graph.json"));
        let texto = std::fs::read_to_string(&ruta_lib)
            .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", ruta_lib.display()));
        let g = ShaderGraph::from_json(&texto)
            .unwrap_or_else(|e| panic!("no se pudo cargar el preset '{nombre}': {e}"));
        todos.push(g);
    }
    assert_eq!(todos.len(), 6, "se esperaban 6 presets, se encontraron {}", todos.len());
    let mut casos = Vec::new();
    let mut deriva = Vec::new();
    for g in todos {
        let ruta = repo_root().join("assets/shader_graphs").join(format!("{}.graph.json", g.name));
        let archivo = std::fs::read_to_string(&ruta)
            .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", ruta.display()));
        let guardado =
            ShaderGraph::from_json(&archivo).expect("el .graph.json debe cargar");
        if guardado == g {
            casos.push(Caso { nombre: g.name.clone(), json: g.to_json() });
        } else {
            deriva.push(g.name.clone());
        }
    }
    deriva.sort();
    (casos, deriva)
}

fn comparar_con_dorada(nombre: &str, etapa: &str, generado: &[u8], ruta_dorada: &Path) {
    let esperado = std::fs::read(ruta_dorada)
        .unwrap_or_else(|e| panic!("no se pudo leer la dorada {}: {e}", ruta_dorada.display()));
    assert_eq!(
        generado,
        &esperado[..],
        "el {etapa} de '{nombre}' difiere byte a byte de su dorada {ruta_dorada:?} (glslang: {})",
        version_glslang()
    );
}

fn verificar_caso(caso: &Caso, shaders_dir: &Path, glsl_dir: &Path, tmp_dir: &Path) {
    let graph = ShaderGraph::from_json(&caso.json)
        .unwrap_or_else(|e| panic!("no se pudo cargar el grafo '{}': {e}", caso.nombre));

    // Fragmento: GLSL byte a byte con su dorada + SPIR-V byte a byte con su dorada.
    let frag_glsl = graph
        .compile_fragment()
        .unwrap_or_else(|e| panic!("fallo compilando fragmento de '{}': {e}", caso.nombre));
    let frag_glsl_2 = graph.compile_fragment().expect("el fragmento debe compilar dos veces");
    assert_eq!(frag_glsl, frag_glsl_2, "GLSL de fragmento no determinista para '{}'", caso.nombre);
    comparar_con_dorada(
        &caso.nombre,
        "GLSL de fragmento",
        frag_glsl.as_bytes(),
        &glsl_dir.join(format!("{}.frag.glsl", caso.nombre)),
    );
    let frag_spv_1 = compilar_a_spirv(&frag_glsl, "frag", tmp_dir, &caso.nombre);
    let frag_spv_2 = compilar_a_spirv(&frag_glsl, "frag", tmp_dir, &caso.nombre);
    assert_eq!(frag_spv_1, frag_spv_2, "SPIR-V de fragmento no determinista para '{}'", caso.nombre);
    comparar_con_dorada(
        &caso.nombre,
        "SPIR-V de fragmento",
        &frag_spv_1,
        &shaders_dir.join(format!("graph_{}.frag.spv", caso.nombre)),
    );

    // Vértice: si el grafo declara VertexOutput, deben existir sus doradas
    // (.vert.glsl y .vert.spv) y coincidir; si no, no debe existir ninguna.
    let vert_glsl_dorada = glsl_dir.join(format!("{}.vert.glsl", caso.nombre));
    let vert_spv_dorada = shaders_dir.join(format!("graph_{}.vert.spv", caso.nombre));
    match graph.compile_vertex().expect("la etapa de vértices debe compilar") {
        Some(vert_glsl) => {
            assert!(
                vert_glsl_dorada.is_file(),
                "el grafo '{}' compila vértices pero no existe su dorada GLSL {vert_glsl_dorada:?}",
                caso.nombre
            );
            assert!(
                vert_spv_dorada.is_file(),
                "el grafo '{}' compila vértices pero no existe su dorada SPIR-V {vert_spv_dorada:?}",
                caso.nombre
            );
            let vert_glsl_2 = graph
                .compile_vertex()
                .expect("la etapa de vértices debe compilar dos veces")
                .expect("la segunda compilación de vértices también debe dar Some");
            assert_eq!(vert_glsl, vert_glsl_2, "GLSL de vértice no determinista para '{}'", caso.nombre);
            comparar_con_dorada(&caso.nombre, "GLSL de vértice", vert_glsl.as_bytes(), &vert_glsl_dorada);
            let vert_spv_1 = compilar_a_spirv(&vert_glsl, "vert", tmp_dir, &caso.nombre);
            let vert_spv_2 = compilar_a_spirv(&vert_glsl, "vert", tmp_dir, &caso.nombre);
            assert_eq!(vert_spv_1, vert_spv_2, "SPIR-V de vértice no determinista para '{}'", caso.nombre);
            comparar_con_dorada(&caso.nombre, "SPIR-V de vértice", &vert_spv_1, &vert_spv_dorada);
        }
        None => {
            assert!(
                !vert_glsl_dorada.exists(),
                "el grafo '{}' no compila vértices pero existe una dorada GLSL huérfana {vert_glsl_dorada:?}",
                caso.nombre
            );
            assert!(
                !vert_spv_dorada.exists(),
                "el grafo '{}' no compila vértices pero existe una dorada SPIR-V huérfana {vert_spv_dorada:?}",
                caso.nombre
            );
        }
    }
}

#[test]
fn golden_r0_legacy_assets_y_presets() {
    let shaders_dir = repo_root().join("assets/shaders");
    assert!(shaders_dir.is_dir(), "no existe assets/shaders en el repo");
    let glsl_dir = repo_root().join("crates/glass_core/tests/doradas_glsl");
    assert!(glsl_dir.is_dir(), "no existe crates/glass_core/tests/doradas_glsl en el repo");

    let tmp_dir = std::env::temp_dir().join(format!("glass_golden_r0_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).expect("no se pudo crear el directorio temporal");

    let casos = casos_de_assets();
    let (casos_preset, deriva) = casos_de_presets();
    // Deriva conocida (ver `casos_de_presets`): si cambia, revisar antes de tocar la lista.
    assert_eq!(
        deriva,
        vec!["agua".to_string(), "laser".to_string()],
        "la deriva preset/archivo cambió: revisar qué preset se resincronizó o derivó"
    );
    // Los presets con deriva también se verifican, pero solo compilación y
    // determinismo (sin dorada: sus `.spv`/`.glsl` corresponden al archivo,
    // no a la función).
    for nombre in &deriva {
        let ruta_lib = repo_root()
            .join("assets/engine/shader_graphs")
            .join(format!("{nombre}.graph.json"));
        let texto = std::fs::read_to_string(&ruta_lib)
            .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", ruta_lib.display()));
        let g = ShaderGraph::from_json(&texto)
            .unwrap_or_else(|e| panic!("no se pudo cargar el preset con deriva '{nombre}': {e}"));
        let frag = g.compile_fragment().expect("el preset con deriva debe compilar");
        assert_eq!(frag, g.compile_fragment().expect("segunda compilación del preset"));
        if let Some(vert) = g.compile_vertex().expect("la etapa de vértices del preset debe compilar") {
            assert_eq!(
                vert,
                g.compile_vertex().expect("segunda compilación de vértices del preset").expect("Some")
            );
        }
    }
    // R4-A: los .spv de los presets ya no están en assets/shaders/ sino
    // en la librería; cada grupo se verifica contra su propio directorio.
    let lib_dir = repo_root().join("assets/engine/shader_graphs");
    for caso in &casos {
        verificar_caso(caso, &shaders_dir, &glsl_dir, &tmp_dir);
    }
    for caso in &casos_preset {
        verificar_caso(caso, &lib_dir, &glsl_dir, &tmp_dir);
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
