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
//!    o checkout superficial). Nunca una versión vieja fingida: una
//!    build dev sin identidad lo dice. Solo en perfil debug: una
//!    build release sin identidad no compila (abajo), así el
//!    centinela jamás llega a una release publicada ni debilita el
//!    chequeo de compatibilidad de complementos.
//!
//! Un valor inyectado inválido hace fallar la compilación: sellar una
//! versión basura en los proyectos es peor que no compilar. Inyectada
//! pero vacía también es inválida (no cae a git en silencio), y el
//! centinela `0.0.0-dev` no se acepta ni inyectado ni como tag: es
//! solo el respaldo declarado del punto 3.

use std::process::Command;

/// Respaldo declarado sin identidad. Debe coincidir con
/// `ENGINE_VERSION_DEV` en `src/updates.rs`.
const VERSION_DEV: &str = "0.0.0-dev";

/// Forma de versión exigida: componentes numéricos separados por
/// puntos (al menos `X.Y`), con sufijo opcional `-pre`/`+build` de
/// alfanuméricos, puntos y guiones. Rechaza `foo`, `---`, `..`, el
/// centinela y cualquier separador suelto.
fn validar(cruda: &str) -> Option<String> {
    let v = cruda.trim().strip_prefix('v').unwrap_or(cruda.trim());
    if v.is_empty() || v.len() > 64 || v == VERSION_DEV {
        return None;
    }
    let (numerica, sufijo) = match v.find(['-', '+']) {
        Some(i) => (&v[..i], Some(&v[i + 1..])),
        None => (v, None),
    };
    let componentes: Vec<&str> = numerica.split('.').collect();
    let numerica_valida = componentes.len() >= 2
        && componentes
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|d| d.is_ascii_digit()));
    let sufijo_valido = sufijo.is_none_or(|s| {
        !s.is_empty()
            && s.split(['.', '-'])
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()))
    });
    (numerica_valida && sufijo_valido).then(|| v.to_string())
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

/// Rutas reales del gitdir para `rerun-if-changed`: en worktrees y
/// submódulos `.git` es un archivo, así que se resuelven con
/// `git rev-parse --git-path` en vez de suponer `../../.git/...`.
/// Se vigilan HEAD, la ref que HEAD apunta (un commit en la misma
/// rama no toca HEAD ni packed-refs), packed-refs y refs/tags (un
/// tag nuevo suelto tampoco toca packed-refs).
fn vigilar_git() {
    let git_path = |ruta: &str| -> Option<String> {
        let salida = Command::new("git")
            .args(["rev-parse", "--git-path", ruta])
            .output()
            .ok()?;
        if !salida.status.success() {
            return None;
        }
        let p = String::from_utf8_lossy(&salida.stdout).trim().to_string();
        (!p.is_empty()).then_some(p)
    };
    let mut rutas: Vec<String> = ["HEAD", "packed-refs", "refs/tags"]
        .iter()
        .filter_map(|r| git_path(r))
        .collect();
    if let Some(head) = git_path("HEAD") {
        if let Ok(contenido) = std::fs::read_to_string(&head) {
            if let Some(referencia) = contenido.trim().strip_prefix("ref: ") {
                if let Some(ruta) = git_path(referencia.trim()) {
                    rutas.push(ruta);
                }
            }
        }
    }
    for ruta in rutas {
        println!("cargo:rerun-if-changed={ruta}");
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=GLASS_ENGINE_VERSION");
    // Si cambia HEAD o los tags, la versión derivada de git puede
    // cambiar sin tocar fuentes: recompilar este crate.
    vigilar_git();

    let version = match std::env::var("GLASS_ENGINE_VERSION") {
        // Inyectada: se valida siempre. Vacía, no-UTF o con forma
        // inválida (incluido el centinela) es fallo de compilación,
        // nunca caída silenciosa a git.
        Ok(inyectada) => validar(&inyectada).unwrap_or_else(|| {
            panic!(
                "GLASS_ENGINE_VERSION inválida: {inyectada:?} \
                 (se espera algo como 0.10.25.148-beta)"
            )
        }),
        Err(std::env::VarError::NotUnicode(_)) => {
            panic!("GLASS_ENGINE_VERSION no es UTF-8 válido")
        }
        Err(std::env::VarError::NotPresent) => desde_git().unwrap_or_else(|| {
            // Sin identidad: en release no se sella el centinela en
            // una build publicable; se falla diciendo cómo darla.
            if std::env::var("PROFILE").as_deref() == Ok("release") {
                panic!(
                    "build release sin versión del motor: no hay tag v* \
                     alcanzable en git. Trae los tags (git fetch --tags) \
                     o inyecta GLASS_ENGINE_VERSION=0.10.25.148-beta"
                );
            }
            VERSION_DEV.to_string()
        }),
    };

    println!("cargo:rustc-env=GLASS_ENGINE_VERSION_RESUELTA={version}");
}
