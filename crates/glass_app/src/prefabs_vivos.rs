//! Prefabs vivos (Fase A): tras cargar una escena, las instancias
//! vinculadas a un `.prefab.json` se sincronizan con su asset — la
//! intacta se re-expande si el asset cambió; la modificada y la de
//! vínculo roto se dejan como están, con aviso en el log/Consola.

use std::path::{Path, PathBuf};

use glass_core::prefab::Prefab;
use glass_core::SceneState;

/// Resuelve la ruta de un `prefab_source` contra la raíz del proyecto
/// (la lógica vive en `glass_core::prefab::Prefab::cargar_desde_proyecto`,
/// compartida con el editor y el MCP).
fn resolver_prefab(raiz: &Path, fuente: &str) -> Option<Prefab> {
    Prefab::cargar_desde_proyecto(raiz, fuente)
}

/// Raíz del proyecto de una escena: el ancestro más cercano con
/// marcador de proyecto (`project.glass` o `project.json`), canonizado.
/// Una carpeta `Assets` NO basta: con Assets anidados (kits dentro de
/// Assets) la heurística elegía el kit, y una escena suelta bajo un
/// ancestro con `assets` convertía ese ancestro en proyecto. Sin
/// marcador no hay proyecto: `None`, nunca `/` ni la raíz anterior.
pub fn raiz_desde_ruta_escena(ruta_escena: &str) -> Option<PathBuf> {
    let ruta = Path::new(ruta_escena);
    // Ruta relativa sin directorio: parent() es "" y buscaría el
    // marcador en el CWD, que no es el proyecto de la escena.
    let mut actual = ruta.parent().filter(|d| !d.as_os_str().is_empty());
    while let Some(dir) = actual {
        if dir.join("project.glass").is_file() || dir.join("project.json").is_file() {
            return Some(
                std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()),
            );
        }
        actual = dir.parent();
    }
    None
}

#[cfg(test)]
mod tests_raiz_escena {
    use super::raiz_desde_ruta_escena;

    fn fixture(nombre: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!(
            "glass_raiz_{}_{}",
            nombre,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn proyecto_normal_y_assets_anidado_dan_la_raiz_real() {
        let base = fixture("anidado");
        let escena = base.join("Assets/Kit/assets/Scenes/x.scene.json");
        std::fs::create_dir_all(escena.parent().unwrap()).unwrap();
        std::fs::write(base.join("project.glass"), "{}").unwrap();
        let raiz = raiz_desde_ruta_escena(escena.to_str().unwrap()).unwrap();
        assert_eq!(raiz, std::fs::canonicalize(&base).unwrap());
    }

    #[test]
    fn escena_suelta_sin_marcador_es_none_aunque_haya_assets() {
        let base = fixture("suelta");
        std::fs::create_dir_all(base.join("assets")).unwrap();
        let escena = base.join("sub/x.scene.json");
        std::fs::create_dir_all(escena.parent().unwrap()).unwrap();
        assert_eq!(raiz_desde_ruta_escena(escena.to_str().unwrap()), None);
        assert_eq!(raiz_desde_ruta_escena("x.scene.json"), None);
    }

    #[test]
    fn cambio_de_proyecto_a_b_resuelve_cada_raiz() {
        let a = fixture("proy_a");
        let b = fixture("proy_b");
        for base in [&a, &b] {
            std::fs::create_dir_all(base.join("assets")).unwrap();
            std::fs::write(base.join("project.json"), "{}").unwrap();
        }
        let ea = a.join("assets/a.scene.json");
        let eb = b.join("assets/b.scene.json");
        assert_eq!(
            raiz_desde_ruta_escena(ea.to_str().unwrap()).unwrap(),
            std::fs::canonicalize(&a).unwrap()
        );
        assert_eq!(
            raiz_desde_ruta_escena(eb.to_str().unwrap()).unwrap(),
            std::fs::canonicalize(&b).unwrap()
        );
    }
}

/// Sincroniza las instancias vinculadas de la escena recién cargada.
/// Sin raíz de proyecto no se puede resolver ningún asset: no se toca
/// nada (las instancias quedan como entidades normales).
pub fn refrescar_prefabs_escena_cargada(scene: &mut SceneState, raiz: Option<&Path>) {
    let Some(raiz) = raiz else {
        return;
    };
    if !scene.entities.iter().any(|e| e.prefab_source.is_some()) {
        return;
    }
    let avisos = scene.refrescar_instancias_prefab(&|fuente: &str| resolver_prefab(raiz, fuente));
    for aviso in &avisos {
        log::warn!("[Prefabs] {aviso}");
    }
}
