//! Versión real del motor, resuelta en tiempo de compilación (.148).
//!
//! Orden de resolución, sin subir nada a mano:
//! 1. `GLASS_ENGINE_VERSION` del entorno: el workflow de Release la
//!    inyecta desde el tag (`v0.10.25.148-beta` -> `0.10.25.148-beta`)
//!    solo en la familia engine. Es la fuente exacta de la build
//!    publicada: lo que sella `project.glass` y lo que reporta el Hub
//!    coincide con el tag de esa release.
//! 2. Último tag `v*` alcanzable en git (`git describe`): builds
//!    locales y releases del Hub (que no llevan versión de motor
//!    propia) reportan la versión del código que contienen.
//! 3. Respaldo declarado `0.0.0-dev`: sin tag ni git (p. ej. tarball
//!    o checkout superficial de CI). Nunca una versión vieja fingida:
//!    una build sin identidad lo dice.
//!
//! Un valor inyectado inválido hace fallar la compilación: sellar una
//! versión basura en los proyectos es peor que no compilar.

use std::process::Command;

fn validar(cruda: &str) -> Option<String> {
    let v = cruda.trim().strip_prefix('v').unwrap_or(cruda.trim());
    let valida = !v.is_empty()
        && v.len() <= 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    valida.then(|| v.to_string())
}

fn desde_git() -> Option<String> {
    let salida = Command::new("git")
        .args(["describe", "--tags", "--abbrev=0", "--match", "v*"])
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    validar(&String::from_utf8_lossy(&salida.stdout))
}

fn main() {
    println!("cargo:rerun-if-env-changed=GLASS_ENGINE_VERSION");
    // Si cambia HEAD o los tags, la versión derivada de git puede
    // cambiar sin tocar fuentes: recompilar este crate.
    for ruta in ["../../.git/HEAD", "../../.git/packed-refs"] {
        if std::path::Path::new(ruta).exists() {
            println!("cargo:rerun-if-changed={ruta}");
        }
    }

    let version = match std::env::var("GLASS_ENGINE_VERSION") {
        Ok(inyectada) if !inyectada.trim().is_empty() => validar(&inyectada).unwrap_or_else(|| {
            panic!(
                "GLASS_ENGINE_VERSION inválida: {inyectada:?} \
                 (se espera algo como 0.10.25.148-beta)"
            )
        }),
        _ => desde_git().unwrap_or_else(|| "0.0.0-dev".to_string()),
    };

    println!("cargo:rustc-env=GLASS_ENGINE_VERSION_RESUELTA={version}");
}
