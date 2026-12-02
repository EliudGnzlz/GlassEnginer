//! Regresión del defecto FP_Arms (2026-12-02): la malla con piel no se
//! dibujaba porque las IBM que escribía el lector eran `geometry_to_bone`
//! de ufbx, que llevan dentro la global del nodo-malla. En reposo la
//! matriz de piel salía la global del nodo-malla en vez de identidad
//! (en FP_Arms ×100, malla de ~150 m con la cámara dentro).
//!
//! El contrato que se verifica aquí es el que documenta `skin.rs`: la
//! IBM de cada articulación es la inversa de su global en reposo, sin la
//! global del nodo-malla. En reposo, `global(articulación) * IBM` debe
//! ser identidad para todas las articulaciones del modelo.

use std::path::PathBuf;

use glass_core::math::{mat4_from_trs_quat, mat4_mul};

/// Globales de nodo en reposo, con la misma composición que el motor
/// (`skin.rs::compute_globals`): local = T·R·S, global = padre · local.
fn globales_en_reposo(nodos: &[glass_fbx::modelo::NodoIr]) -> Vec<[f32; 16]> {
    let mut memo: Vec<Option<[f32; 16]>> = vec![None; nodos.len()];
    fn global_de(
        indice: usize,
        nodos: &[glass_fbx::modelo::NodoIr],
        memo: &mut [Option<[f32; 16]>],
    ) -> [f32; 16] {
        if let Some(g) = memo[indice] {
            return g;
        }
        let nodo = &nodos[indice];
        let local = mat4_from_trs_quat(nodo.traslacion, nodo.rotacion, nodo.escala);
        let global = match nodo.padre {
            Some(padre) if padre < nodos.len() => {
                mat4_mul(global_de(padre, nodos, memo), local)
            }
            _ => local,
        };
        memo[indice] = Some(global);
        global
    }
    (0..nodos.len())
        .map(|i| global_de(i, nodos, &mut memo))
        .collect()
}

fn es_identidad(m: [f32; 16], tolerancia: f32) -> bool {
    let identidad: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    m.iter()
        .zip(identidad.iter())
        .all(|(a, b)| (a - b).abs() <= tolerancia)
}

#[test]
fn ibm_en_reposo_da_identidad_xbot() {
    let ruta: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/xbot_walking.fbx");
    let escena = glass_fbx::lector::leer_escena(&ruta)
        .unwrap_or_else(|e| panic!("el fixture con piel debe leerse: {e}"));
    let piel = escena
        .piel
        .as_ref()
        .expect("xbot_walking.fbx trae piel");
    assert!(
        !piel.articulaciones.is_empty(),
        "el modelo trae articulaciones"
    );
    assert_eq!(
        piel.articulaciones.len(),
        piel.inversas.len(),
        "una IBM por articulación"
    );
    let globales = globales_en_reposo(&escena.nodos);
    let mut peor = 0.0f32;
    let mut peor_articulacion = String::new();
    for (i, &nodo) in piel.articulaciones.iter().enumerate() {
        let matriz_piel = mat4_mul(globales[nodo], piel.inversas[i]);
        let desviacion = matriz_piel
            .iter()
            .zip([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        if desviacion > peor {
            peor = desviacion;
            peor_articulacion = escena.nodos[nodo].nombre.clone();
        }
        assert!(
            es_identidad(matriz_piel, 1.0e-4),
            "la matriz de piel en reposo de «{}» debe ser identidad (desviación {desviacion})",
            escena.nodos[nodo].nombre
        );
    }
    eprintln!(
        "IBM en reposo: {} articulaciones, peor desviación de identidad {peor} («{peor_articulacion}»)",
        piel.articulaciones.len()
    );
}
