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
//! sí puede volcar). En Windows el job se asigna tras el spawn: si
//! matan al padre en esa ventana mínima o la asignación falla
//! (declarado por stderr), el hijo puede quedar huérfano; cerrarlo
//! pide crear el proceso suspendido. `GLASS_SIN_VIGILANTE=1` lo
//! desactiva (depuración).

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
/// no un crash). Windows: NTSTATUS de severidad error (bits altos 11:
/// 0xC0000409 de `__fastfail`, 0xC0000005 ACCESS_VIOLATION, 0xE0434352
/// excepción CLR no controlada), salvo STATUS_CONTROL_C_EXIT
/// (0xC000013A), que es cierre pedido. Un exit normal con código,
/// aunque sea distinto de cero (argumentos inválidos), no es crash.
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
        if codigo & 0xC000_0000 == 0xC000_0000 && codigo != 0xC000_013A {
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

/// ¿El informe fresco es de ESTE hijo? La huella global no basta
/// (peces .141): otra instancia concurrente puede escribir en el
/// mismo log y suprimir nuestra cabecera. Las cabeceras en proceso
/// llevan `pid=<hijo>`; fresco solo si la cola añadida durante la
/// sesión contiene ese pid.
fn informe_fresco(ruta: &Path, antes: Huella, pid_hijo: u32) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let offset = antes.map(|(len, _)| len).unwrap_or(0);
    let Ok(mut f) = std::fs::File::open(ruta) else {
        return false;
    };
    if f.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    let mut cola = String::new();
    if f.read_to_string(&mut cola).is_err() {
        return false;
    }
    contiene_pid_exacto(&cola, pid_hijo)
}

/// Campo `pid=<n>` exacto y delimitado: `pid=123` no debe casar con
/// `pid=1234` ni con `ppid=123` de otra instancia (reauditoría .141).
fn contiene_pid_exacto(texto: &str, pid: u32) -> bool {
    let aguja = format!("pid={pid}");
    texto.match_indices(&aguja).any(|(i, _)| {
        let antes_ok = i == 0 || !texto.as_bytes()[i - 1].is_ascii_alphanumeric();
        let fin = i + aguja.len();
        let despues_ok = fin == texto.len() || !texto.as_bytes()[fin].is_ascii_digit();
        antes_ok && despues_ok
    })
}

/// Decisión pura del vigilante: escribe solo si la muerte fue anormal
/// y no hay informe fresco de este hijo.
fn debe_escribir(anormal: bool, fresco: bool) -> bool {
    anormal && !fresco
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
    // Sin eprint!: si stderr está cerrado/roto, la macro entra en
    // pánico y el padre moriría con 101 en vez de propagar el crash
    // del hijo (peces .141). Fallo de stderr se ignora.
    let _ = std::io::stderr().write_all(linea.as_bytes());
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
        let _ = writeln!(std::io::stderr(), "Vigilante de crash: sin current_exe, se corre en proceso.");
        return false;
    };
    let antes = huella(ruta_crash);
    let mut comando = Command::new(exe);
    comando.args(std::env::args_os().skip(1)).env(ENV_HIJO, "1");
    // Sin huérfanos (peces .141): si matan solo al padre (host MCP
    // que termina el PID que lanzó), el hijo no debe seguir vivo sin
    // vigilante ni reteniendo los stdio del host. Unix: el hijo pide
    // SIGKILL cuando muera su padre (PR_SET_PDEATHSIG, con guarda de
    // carrera por ppid). Windows: job object kill-on-close abajo.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let pid_padre = std::process::id() as libc::pid_t;
        unsafe {
            comando.pre_exec(move || {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                if libc::getppid() != pid_padre {
                    libc::raise(libc::SIGKILL);
                }
                Ok(())
            });
        }
    }
    let hijo = comando.spawn();
    let mut hijo = match hijo {
        Ok(h) => h,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "Vigilante de crash: no se pudo relanzar ({e}), se corre en proceso.");
            return false;
        }
    };
    let pid_hijo = hijo.id();
    #[cfg(windows)]
    let _job = asignar_job_kill_on_close(&hijo);
    let estado = match hijo.wait() {
        Ok(e) => e,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "Vigilante de crash: wait fallo ({e}).");
            std::process::exit(1);
        }
    };
    let anormal = muerte_anormal(&estado);
    if debe_escribir(anormal.is_some(), informe_fresco(ruta_crash, antes, pid_hijo)) {
        escribir_cabecera(ruta_crash, anormal.as_deref().unwrap_or("?"), pid_hijo);
    }
    // Morir como murió el hijo: mismo código, misma señal. El crash no
    // se traga ni se disfraza de exit limpio.
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(senal) = estado.signal() {
            unsafe {
                // Desbloquear primero: con la señal enmascarada heredada,
                // raise() no mataría y el fallback exit(128+n) no es
                // morir por la señal para waitpid (peces .141).
                let mut mascara: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut mascara);
                libc::sigaddset(&mut mascara, senal);
                libc::pthread_sigmask(libc::SIG_UNBLOCK, &mascara, std::ptr::null_mut());
                libc::signal(senal, libc::SIG_DFL);
                libc::raise(senal);
            }
            std::process::exit(128 + senal);
        }
    }
    std::process::exit(estado.code().unwrap_or(1));
}

/// Job object con kill-on-close: si el padre muere (TerminateProcess
/// incluido), el handle del job se cierra y Windows mata al hijo.
/// Devuelve el handle para mantenerlo vivo mientras espera; `None`
/// si algo falla (se sigue vigilando, declarado por stderr).
#[cfg(windows)]
fn asignar_job_kill_on_close(hijo: &std::process::Child) -> Option<isize> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 || AssignProcessToJobObject(job, hijo.as_raw_handle() as _) == 0 {
            let _ = writeln!(
                std::io::stderr(),
                "Vigilante de crash: job kill-on-close no asignado; si matan al padre el hijo puede quedar huerfano."
            );
            return None;
        }
        Some(job as isize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_solo_anormal_sin_informe_fresco() {
        // __fastfail: muerte anormal sin informe de este hijo.
        assert!(debe_escribir(true, false));
        // Crash con informe fresco en proceso -> no duplica.
        assert!(!debe_escribir(true, true));
        // Muerte limpia o exit con código -> nunca escribe.
        assert!(!debe_escribir(false, false));
        assert!(!debe_escribir(false, true));
    }

    #[test]
    fn pid_exacto_no_casa_prefijos_ni_ppid() {
        assert!(contiene_pid_exacto("CRASH pid=123 tid=9", 123));
        assert!(contiene_pid_exacto("motor pid=123 murio", 123));
        assert!(!contiene_pid_exacto("CRASH pid=1234 tid=9", 123));
        assert!(!contiene_pid_exacto("CRASH ppid=123 tid=9", 123));
        assert!(!contiene_pid_exacto("sin pid aqui", 123));
    }
}
