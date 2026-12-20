//! Regresión del defecto FP_Arms (2026-12-02) y su corrección raíz
//! (2026-12-19, viewmodel NeoFPS): la IBM es `geometry_to_bone` del
//! cluster FBX (bind pose real, semántica `Mesh.bindposes` de Unity)
//! conjugada por la escala de unidades. El ×100 de FP_Arms era la
//! traslación en cm sin escalar; sustituirla por la inversa de la
//! global en reposo solo cuadra si reposo == bind pose, y en los
//! viewmodels el árbol viene en pose de agarre con la malla en
//! T-pose: piel identidad y brazos en T tapando la cámara.
//!
//! En xbot el reposo sí es la bind pose, así que aquí
//! `global(articulación) * IBM` debe ser exactamente la conversión
//! de ejes a espacio del motor (Ry180: derecha +X, frente -Z) para
//! todas las articulaciones: caza tanto el ×100 como una IBM
//! corrupta, sin imponer identidad donde no toca.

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

#[test]
fn ibm_en_reposo_da_conversion_ejes_xbot() {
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
            .zip([-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        if desviacion > peor {
            peor = desviacion;
            peor_articulacion = escena.nodos[nodo].nombre.clone();
        }
        assert!(
            desviacion <= 1.0e-4,
            "la matriz de piel en reposo de «{}» debe ser Ry180 (desviación {desviacion})",
            escena.nodos[nodo].nombre
        );
    }
    eprintln!(
        "IBM en reposo: {} articulaciones, peor desviación de Ry180 {peor} («{peor_articulacion}»)",
        piel.articulaciones.len()
    );
}

/// Ejes del GLB = espacio del motor (derecha +X, frente -Z): la
/// pierna derecha de xbot queda a +X y la izquierda a -X. Con los
/// ejes viejos (right +X / front +Z en ufbx) salían espejadas y la
/// piel posada de un viewmodel Unity quedaba a la izquierda y
/// detrás de la cámara.
#[test]
fn ejes_glb_derecha_mas_x_xbot() {
    let ruta: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/xbot_walking.fbx");
    let escena = glass_fbx::lector::leer_escena(&ruta)
        .unwrap_or_else(|e| panic!("el fixture con piel debe leerse: {e}"));
    let globales = globales_en_reposo(&escena.nodos);
    let x_de = |nombre: &str| {
        let i = escena
            .nodos
            .iter()
            .position(|n| n.nombre == nombre)
            .unwrap_or_else(|| panic!("falta el nodo {nombre}"));
        globales[i][12]
    };
    assert!(x_de("mixamorig:RightUpLeg") > 0.05, "derecha a +X");
    assert!(x_de("mixamorig:LeftUpLeg") < -0.05, "izquierda a -X");
}
