//! Vigilante de crash fuera de proceso (lote .141).
//!
//! Unity resuelve esto con un proceso aparte (`UnityCrashHandler64.exe`
//! junto al juego): el proceso que crasheó puede tener la memoria dañada
//! y hay muertes que ningún manejador en proceso puede informar —
//! `__fastfail` (int 0x29) mata sin despachar a VEH ni al filtro UEF,
//! medido en la .140 (exit 0xC0000409, ningún informe). Adaptación
//! general, sin binario nuevo: al arrancar, el motor se relanza a sí
//! mismo como hijo vigilado y el padre solo espera. Si el hijo muere de
//! forma anormal y `glass_crash.log` no cambió durante la sesión (sin
//! informe fresco del manejador en proceso), el padre escribe la
//! cabecera con código/señal, pid y hora. No traga el crash: el padre
//! muere con el mismo código (Windows) o la misma señal (Unix).
//!
//! Lo que no garantiza, declarado: si mueren padre e hijo a la vez
//! (kill al grupo, apagón) no hay informe; el informe del vigilante es
//! cabecera sin backtrace ni minidump (el proceso ya no existe cuando
//! el padre escribe; Unity recibe el aviso con el proceso suspendido y
//! sí puede volcar). `GLASS_SIN_VIGILANTE=1` lo desactiva (depuración).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{SystemTime, UNIX_EPOCH};

/// Marca en el hijo para no relanzarse en bucle.
const ENV_HIJO: &str = "GLASS_VIGILANTE_HIJO";
/// Interruptor de desactivación explícita.
const ENV_SIN: &str = "GLASS_SIN_VIGILANTE";

/// Huella de `glass_crash.log` antes de lanzar al hijo: (bytes,
/// mtime en nanos desde epoch). `None` si no existe.
type Huella = Option<(u64, u128)>;

fn huella(ruta: &Path) -> Huella {
    let meta = std::fs::metadata(ruta).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

/// ¿La muerte fue anormal? Unix: señal distinta de las de cierre
/// pedido (SIGHUP/SIGINT/SIGTERM son el usuario o el sistema cerrando,
/// no un crash). Windows: código NTSTATUS de severidad error
/// (0xC0000000..=0xCFFFFFFF, p. ej. 0xC0000409 de `__fastfail`,
/// 0xC0000005 de ACCESS_VIOLATION); un exit normal con código, aunque
/// sea distinto de cero (argumentos inválidos), no es crash.
fn muerte_anormal(estado: &ExitStatus) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(senal) = estado.signal() {
            if senal == libc::SIGHUP || senal == libc::SIGINT || senal == libc::SIGTERM {
                return None;
            }
            return Some(format!("senal={senal}"));
        }
        None
    }
    #[cfg(windows)]
    {
        let codigo = estado.code()? as u32;
        if (0xC000_0000..=0xCFFF_FFFF).contains(&codigo) {
            return Some(format!("codigo=0x{codigo:08x}"));
        }
        None
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = estado;
        None
    }
}

/// Decisión pura del vigilante: escribe solo si la muerte fue anormal
/// y el informe en proceso no es fresco (huella sin cambio).
fn debe_escribir(anormal: bool, antes: Huella, despues: Huella) -> bool {
    anormal && antes == despues
}

fn escribir_cabecera(ruta: &Path, detalle: &str, pid_hijo: u32) {
    let hora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let linea = format!(
        "CRASH VIGILANTE: el proceso motor pid={pid_hijo} murio anormalmente ({detalle}) \
         sin informe en proceso (p. ej. __fastfail); hora_unix={hora}. \
         Sin backtrace ni minidump: el proceso ya no existia al escribir.\n\n"
    );
    if let Some(padre) = ruta.parent() {
        let _ = std::fs::create_dir_all(padre);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(ruta) {
        let _ = f.write_all(linea.as_bytes());
        let _ = f.flush();
    }
    eprint!("{linea}");
}

/// Punto de entrada del vigilante, lo primero en `main`.
///
/// Devuelve `true` si este proceso es el padre y ya esperó al hijo (el
/// llamador debe salir: el padre ya murió con el código/señal del hijo
/// dentro de esta función, así que en la práctica no vuelve). Devuelve
/// `false` si este proceso debe correr el motor: es el hijo, el
/// vigilante está desactivado, o el relanzamiento falló (se sigue en
/// proceso, declarado por stderr, nunca se bloquea el arranque).
pub fn vigilar(ruta_crash: &Path) -> bool {
    if std::env::var_os(ENV_HIJO).is_some() || std::env::var_os(ENV_SIN).is_some() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("Vigilante de crash: sin current_exe, se corre en proceso.");
        return false;
    };
    let antes = huella(ruta_crash);
    let hijo = Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(ENV_HIJO, "1")
        .spawn();
    let mut hijo = match hijo {
        Ok(h) => h,
        Err(e) => {
            eprintln!("Vigilante de crash: no se pudo relanzar ({e}), se corre en proceso.");
            return false;
        }
    };
    let pid_hijo = hijo.id();
    let estado = match hijo.wait() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("Vigilante de crash: wait fallo ({e}).");
            std::process::exit(1);
        }
    };
    let anormal = muerte_anormal(&estado);
    if debe_escribir(anormal.is_some(), antes, huella(ruta_crash)) {
        escribir_cabecera(ruta_crash, anormal.as_deref().unwrap_or("?"), pid_hijo);
    }
    // Morir como murió el hijo: mismo código, misma señal. El crash no
    // se traga ni se disfraza de exit limpio.
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(senal) = estado.signal() {
            unsafe {
                libc::signal(senal, libc::SIG_DFL);
                libc::raise(senal);
            }
            std::process::exit(128 + senal);
        }
    }
    std::process::exit(estado.code().unwrap_or(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_solo_anormal_sin_informe_fresco() {
        // __fastfail: muerte anormal, log intacto -> escribe.
        assert!(debe_escribir(true, None, None));
        assert!(debe_escribir(true, Some((10, 5)), Some((10, 5))));
        // Crash con informe en proceso (log creció) -> no duplica.
        assert!(!debe_escribir(true, None, Some((900, 9))));
        assert!(!debe_escribir(true, Some((10, 5)), Some((900, 9))));
        // Muerte limpia o exit con código -> nunca escribe.
        assert!(!debe_escribir(false, None, None));
        assert!(!debe_escribir(false, Some((10, 5)), Some((10, 5))));
    }
}
