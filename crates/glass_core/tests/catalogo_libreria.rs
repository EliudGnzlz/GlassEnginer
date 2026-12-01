//! Test permanente del catálogo de la librería de grafos (R8, §7.1).
//!
//! Recorre `assets/engine/shader_graphs/` (la librería del motor) y exige:
//! - todo `.subgraph.json` valida con `SubGraph::from_json` y aparece en el
//!   mapa de `cargar_subgrafos`;
//! - todo `.graph.json` carga, se expande con los subgrafos de la propia
//!   librería y compila (fragmento siempre; vértices si el grafo declara
//!   un nodo `VertexOutput`);
//! - el `.spv` en disco (`graph_<nombre>.frag.spv`, y `.vert.spv` cuando
//!   aplica) coincide byte a byte con el recién compilado usando
//!   `glslangValidator` (misma exigencia y misma fragilidad de versión
//!   que `golden_r0`: el byte a byte depende de glslang 15.1.0).
//! - todo grafo transparente del catálogo (salvo `espuma`, legacy
//!   anterior a R8 y a propósito) trae su sidecar
//!   `graph_<nombre>.settings.json` con la superficie, el blend, el
//!   depth_write y el render_face que le corresponden (tabla en el test):
//!   sin él, la cara trasera lava el fresnel. El conjunto de
//!   transparentes es explícito: si cambia, el test lo caza.
//!
//! Los `.spv` que falten se generan con el test ignorado
//! `generar_spv_catalogo` (`cargo test --test catalogo_libreria
//! -- --ignored generar`), nunca en silencio desde este test.

use glass_core::shader_graph::{
    cargar_subgrafos, BlendMode, DepthWrite, GraphPipelineSidecar, NodeKind, RenderFace,
    ShaderGraph, SubGraph, SurfaceMode,
};
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dir_libreria() -> PathBuf {
    repo_root().join("assets/engine/shader_graphs")
}

fn resolver_glslang_validator() -> String {
    std::env::var("GLSLANG_VALIDATOR").unwrap_or_else(|_| "glslangValidator".to_string())
}

fn compilar_a_spirv(glsl: &str, stage: &str, tmp_dir: &Path, nombre_base: &str) -> Vec<u8> {
    let bin = resolver_glslang_validator();
    let entrada = tmp_dir.join(format!("{nombre_base}.{stage}"));
    let salida = tmp_dir.join(format!("{nombre_base}.{stage}.spv"));
    std::fs::write(&entrada, glsl).expect("no se pudo escribir el GLSL temporal");
    let status = Command::new(&bin)
        .args(["-V", entrada.to_str().unwrap(), "-o", salida.to_str().unwrap()])
        .status()
        .unwrap_or_else(|e| panic!("no se pudo ejecutar {bin}: {e}"));
    assert!(
        status.success(),
        "glslangValidator falló compilando {}",
        entrada.display()
    );
    std::fs::read(&salida).expect("glslangValidator no produjo el .spv")
}

fn listar(dir: &Path, sufijo: &str) -> Vec<PathBuf> {
    let mut rutas: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", dir.display()))
        .map(|e| e.expect("entrada de directorio inválida").path())
        .filter(|p| p.to_string_lossy().ends_with(sufijo))
        .collect();
    rutas.sort();
    rutas
}

fn nombre_de(ruta: &Path, sufijo: &str) -> String {
    ruta.file_name()
        .unwrap()
        .to_string_lossy()
        .trim_end_matches(sufijo)
        .to_string()
}

/// Compila un grafo de la librería ya expandido y devuelve
/// (frag_spv, vert_spv si declara desplazamiento).
fn compilar_grafo(g: &ShaderGraph, tmp: &Path, nombre: &str) -> (Vec<u8>, Option<Vec<u8>>) {
    let frag_glsl = g
        .compile_fragment()
        .unwrap_or_else(|e| panic!("el fragmento de '{nombre}' no compila: {e}"));
    let frag_spv = compilar_a_spirv(&frag_glsl, "frag", tmp, nombre);
    let desplaza = g
        .nodes
        .iter()
        .any(|n| matches!(n.kind, NodeKind::VertexOutput));
    let vert_spv = if desplaza {
        let vert_glsl = g
            .compile_vertex()
            .unwrap_or_else(|e| panic!("el vértice de '{nombre}' no compila: {e}"))
            .unwrap_or_else(|| panic!("'{nombre}' declara VertexOutput pero no genera vértice"));
        Some(compilar_a_spirv(&vert_glsl, "vert", tmp, nombre))
    } else {
        None
    };
    (frag_spv, vert_spv)
}

fn expandir(nombre: &str, json: &str, dir: &Path) -> ShaderGraph {
    let g = ShaderGraph::from_json(json)
        .unwrap_or_else(|e| panic!("no se pudo cargar el grafo '{nombre}': {e}"));
    g.expandir_con_libreria(&[dir])
        .unwrap_or_else(|e| panic!("no se pudo expandir el grafo '{nombre}': {e}"))
}

#[test]
fn catalogo_libreria() {
    let dir = dir_libreria();
    // Subgrafos: validan y el cargador de disco los indexa por nombre.
    let mapa = cargar_subgrafos(&[dir.as_path()])
        .unwrap_or_else(|e| panic!("cargar_subgrafos falló sobre la librería: {e}"));
    let subgrafos = listar(&dir, ".subgraph.json");
    assert!(
        !subgrafos.is_empty(),
        "la librería debería tener al menos un .subgraph.json"
    );
    for ruta in &subgrafos {
        let texto = std::fs::read_to_string(ruta).expect("no se pudo leer el .subgraph.json");
        let sg = SubGraph::from_json(&texto).unwrap_or_else(|e| {
            panic!("el subgrafo '{}' no valida: {e}", ruta.display())
        });
        assert!(
            mapa.contains_key(&sg.name),
            "el subgrafo '{}' no está en el mapa cargado",
            sg.name
        );
    }

    // Grafos: cargan, expanden, compilan y su .spv coincide.
    let tmp = std::env::temp_dir().join(format!("catalogo_libreria_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("no se pudo crear el temporal");
    let grafos = listar(&dir, ".graph.json");
    assert!(
        grafos.len() >= 16,
        "se esperaban al menos 16 .graph.json en la librería, hay {}",
        grafos.len()
    );
    let mut transparentes: Vec<String> = Vec::new();
    for ruta in &grafos {
        let nombre = nombre_de(ruta, ".graph.json");
        let json = std::fs::read_to_string(ruta).expect("no se pudo leer el .graph.json");
        let g = expandir(&nombre, &json, &dir);
        // El nombre del grafo es su contrato: el loader indexa por
        // `g.name` y el sidecar se busca por el nombre de archivo; ambos
        // tienen que coincidir, o el sidecar no protege a quien lo usa.
        assert_eq!(
            g.name, nombre,
            "el grafo de {} se llama '{}'",
            ruta.display(),
            g.name
        );
        // Regla de sidecar (R8, depuración del fresnel; revisión pez
        // 2026-12-01, H5/H6): un grafo transparente legacy se dibuja a
        // dos caras (cull NONE) y sin escritura de profundidad, así que
        // la cara trasera (fresnel ≈ 1 en todo el disco) lava el efecto
        // de la cara frontal. Todo transparente del catálogo exige su
        // sidecar con la superficie, el blend, el depth_write y el
        // render_face declarados:
        // - los 7 con fresnel (cristal, escudo, fantasma, hielo,
        //   holograma, xray, burbujas): front; los emisivos (escudo,
        //   holograma, xray) en aditivo, el resto en alfa;
        // - aurora, cascada y disolver: a dos caras (van en quads que se
        //   miran por detrás; disolver deja ver el interior por los
        //   huecos) en alfa. El recorte opaco sería lo correcto para
        //   disolver, pero el pase legacy ignora `alpha_clipping` (el
        //   descarte solo se emite en Master Stack): queda como
        //   seguimiento, no como ajuste mudo.
        // Excepción: `espuma`, anterior a R8, se mantiene legacy a
        // propósito (no mover bytes ni comportamiento de un asset viejo).
        // Los 5 campos del sidecar no tienen default de serde: un
        // sidecar `{}` o con una errata en el nombre del campo no parsea.
        if g.transparent {
            transparentes.push(nombre.clone());
            if nombre != "espuma" {
                let sidecar_ruta = dir.join(format!("graph_{nombre}.settings.json"));
                let sidecar_txt = std::fs::read_to_string(&sidecar_ruta).unwrap_or_else(|_| {
                    panic!(
                        "el grafo transparente '{nombre}' necesita su sidecar {}",
                        sidecar_ruta.display()
                    )
                });
                let sidecar: GraphPipelineSidecar = serde_json::from_str(&sidecar_txt)
                    .unwrap_or_else(|e| {
                        panic!("el sidecar de '{nombre}' no parsea: {e}")
                    });
                let (surface, blend, depth_write, render_face) = match nombre.as_str() {
                    "escudo" | "holograma" | "xray" => (
                        SurfaceMode::Transparent,
                        BlendMode::Additive,
                        DepthWrite::Auto,
                        RenderFace::Front,
                    ),
                    "cristal" | "fantasma" | "hielo" | "burbujas" => (
                        SurfaceMode::Transparent,
                        BlendMode::Alpha,
                        DepthWrite::Auto,
                        RenderFace::Front,
                    ),
                    "aurora" | "cascada" | "disolver" => (
                        SurfaceMode::Transparent,
                        BlendMode::Alpha,
                        DepthWrite::Auto,
                        RenderFace::Both,
                    ),
                    otro => panic!("el grafo transparente '{otro}' no tiene regla de sidecar en el test"),
                };
                assert_eq!(sidecar.surface, surface, "el sidecar de '{nombre}' debe declarar surface: {surface:?}");
                assert_eq!(sidecar.blend, blend, "el sidecar de '{nombre}' debe declarar blend: {blend:?}");
                assert_eq!(sidecar.depth_write, depth_write, "el sidecar de '{nombre}' debe declarar depth_write: {depth_write:?}");
                assert_eq!(sidecar.render_face, render_face, "el sidecar de '{nombre}' debe declarar render_face: {render_face:?}");
            }
        }
        let (frag_spv, vert_spv) = compilar_grafo(&g, &tmp, &nombre);
        let dorada_frag = dir.join(format!("graph_{nombre}.frag.spv"));
        assert!(
            dorada_frag.exists(),
            "falta {}: genéralo con el test ignorado generar_spv_catalogo",
            dorada_frag.display()
        );
        assert_eq!(
            std::fs::read(&dorada_frag).unwrap(),
            frag_spv,
            "el .frag.spv en disco de '{nombre}' no coincide con el recién compilado"
        );
        if let Some(vert_spv) = vert_spv {
            let dorada_vert = dir.join(format!("graph_{nombre}.vert.spv"));
            assert!(
                dorada_vert.exists(),
                "falta {}: genéralo con el test ignorado generar_spv_catalogo",
                dorada_vert.display()
            );
            assert_eq!(
                std::fs::read(&dorada_vert).unwrap(),
                vert_spv,
                "el .vert.spv en disco de '{nombre}' no coincide con el recién compilado"
            );
        }
    }
    // Recuento explícito: si alguien cambia `transparent` de un grafo,
    // o añade uno transparente sin su regla de sidecar, el test lo caza.
    transparentes.sort();
    assert_eq!(
        transparentes,
        vec![
            "aurora", "burbujas", "cascada", "cristal", "disolver", "escudo", "espuma",
            "fantasma", "hielo", "holograma", "xray",
        ],
        "el conjunto de grafos transparentes cambió: actualiza la regla de sidecar"
    );
}

/// Genera (o regenera) los `.spv` de la librería. Ignorado a propósito:
/// escribir assets es una acción de autoría, no una comprobación.
#[test]
#[ignore]
fn generar_spv_catalogo() {
    let dir = dir_libreria();
    let tmp = std::env::temp_dir().join(format!("catalogo_gen_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("no se pudo crear el temporal");
    for ruta in listar(&dir, ".graph.json") {
        let nombre = nombre_de(&ruta, ".graph.json");
        let json = std::fs::read_to_string(&ruta).expect("no se pudo leer el .graph.json");
        let g = expandir(&nombre, &json, &dir);
        let (frag_spv, vert_spv) = compilar_grafo(&g, &tmp, &nombre);
        std::fs::write(dir.join(format!("graph_{nombre}.frag.spv")), frag_spv)
            .expect("no se pudo escribir el .frag.spv");
        if let Some(vert_spv) = vert_spv {
            std::fs::write(dir.join(format!("graph_{nombre}.vert.spv")), vert_spv)
                .expect("no se pudo escribir el .vert.spv");
        }
        println!("generado graph_{nombre}");
    }
}
