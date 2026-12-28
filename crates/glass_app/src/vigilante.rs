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
//! sí puede volcar). En Windows (lote .142) la ventana spawn→job de
//! la .141 se cierra de raíz: el job kill-on-close tiene nombre
//! único, el PADRE se asigna a él antes del spawn y el hijo hereda
//! la pertenencia al nacer — no existe instante en que el hijo
//! exista fuera del job —; además nace suspendido
//! (`CREATE_SUSPENDED`), el padre verifica su pertenencia al job
//! nombrado con el hijo aún sin ejecutar una instrucción y solo
//! entonces lo reanuda. Matar al padre en cualquier punto cierra
//! el handle del job y Windows mata al hijo, corra o siga
//! suspendido. Solo si asignar al padre falla se cae a asignar al
//! hijo suspendido, con la ventana mínima declarada por stderr.
//! `GLASS_SIN_VIGILANTE=1` lo desactiva (depuración).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{SystemTime, UNIX_EPOCH};

/// Marca en el hijo para no relanzarse en bucle.
const ENV_HIJO: &str = "GLASS_VIGILANTE_HIJO";
/// Interruptor de desactivación explícita.
const ENV_SIN: &str = "GLASS_SIN_VIGILANTE";
/// Nombre único del job Windows de esta sesión, para que la sonda
/// `job-suspendido` compruebe pertenencia a ESTE job y no a uno
/// heredado del lanzador (peces .142).
#[cfg(windows)]
const ENV_JOB: &str = "GLASS_VIGILANTE_JOB";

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
    // carrera por ppid). Windows (.142, peces): asignar el job al
    // hijo tras el spawn dejaba una ventana — aunque naciera
    // suspendido, matar al padre antes de asignar dejaba un
    // huérfano suspendido reteniendo los stdio. Cierre de raíz: el
    // PADRE se asigna al job nombrado antes del spawn y el hijo
    // hereda la pertenencia al nacer; nunca existe fuera del job.
    // El hijo además nace suspendido y solo se reanuda tras
    // verificar su pertenencia, así ningún código suyo corre antes
    // de estar en el job.
    #[cfg(windows)]
    let (job, padre_en_job) = preparar_job(&mut comando);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_SUSPENDED: el hilo principal nace suspendido y no
        // ejecuta nada hasta ResumeThread, tras verificar el job.
        comando.creation_flags(0x0000_0004);
    }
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
    {
        // El hijo sigue suspendido y ya nació dentro del job (lo
        // heredó del padre). Se verifica esa pertenencia sobre el
        // job nombrado antes de reanudar; si el padre no pudo
        // asignarse a sí mismo, se asigna al hijo ahora, con la
        // ventana mínima que eso deja declarada por stderr.
        if let Some(job) = job {
            if padre_en_job {
                if !proceso_en_job(&hijo, job) {
                    let _ = writeln!(
                        std::io::stderr(),
                        "Vigilante de crash: el hijo no heredo el job del padre; se asigna suspendido."
                    );
                    if !asignar_job(job, &hijo) {
                        let _ = writeln!(
                            std::io::stderr(),
                            "Vigilante de crash: job kill-on-close no asignado; el hijo correra sin job y puede quedar huerfano."
                        );
                    }
                }
            } else if !asignar_job(job, &hijo) {
                let _ = writeln!(
                    std::io::stderr(),
                    "Vigilante de crash: job kill-on-close no asignado; el hijo correra sin job y puede quedar huerfano."
                );
            }
        }
        // Retardo solo de sonda CI (debug): duerme con el hijo
        // suspendido para que CI mate al padre en ese punto exacto
        // y exija que el hijo muera con él, sin huérfano suspendido.
        #[cfg(debug_assertions)]
        if let Ok(ms) = std::env::var("GLASS_VIGILANTE_RETARDO_MS") {
            if let Ok(ms) = ms.parse::<u64>() {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
        }
        if !reanudar_hijo(&hijo) {
            // Sin reanudar, el hijo quedaría suspendido para siempre y
            // el wait colgaría el arranque: se mata el hijo y se
            // corre en proceso, declarado. El handle del job NO se
            // cierra aquí: si el padre está en el job, cerrarlo lo
            // mataría a él mismo por el kill-on-close (peces .142).
            let _ = writeln!(
                std::io::stderr(),
                "Vigilante de crash: no se pudo reanudar el hijo suspendido; se corre en proceso."
            );
            let _ = hijo.kill();
            let _ = hijo.wait();
            return false;
        }
    }
    let estado = match hijo.wait() {
        Ok(e) => e,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "Vigilante de crash: wait fallo ({e}).");
            std::process::exit(1);
        }
    };
    #[cfg(windows)]
    if let Some(job) = job {
        // Con el hijo ya muerto: si el padre no está en el job, el
        // handle se cierra limpio. Si está, cerrarlo dispararía el
        // kill-on-close sobre el propio padre antes de propagar el
        // código del hijo; lo cierra el sistema al morir el padre.
        if !padre_en_job {
            cerrar_handle(job);
        }
    }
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

/// Crea el job kill-on-close con nombre único de sesión, asigna al
/// PADRE a él antes del spawn (el hijo hereda la pertenencia al
/// nacer: nunca existe fuera del job, peces .142) y pasa el nombre
/// al hijo por entorno para la sonda. Devuelve (handle, padre_en_job).
/// Todo fallo se declara por stderr: degradar en silencio la
/// protección anti-huérfanos no vale.
#[cfg(windows)]
fn preparar_job(comando: &mut Command) -> (Option<isize>, bool) {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let nombre = format!("Local\\GlassVigilante-{}-{nonce}", std::process::id());
    let nombre_w: Vec<u16> = nombre.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), nombre_w.as_ptr());
        if job.is_null() {
            let _ = writeln!(
                std::io::stderr(),
                "Vigilante de crash: no se pudo crear el job; el hijo correra sin job y puede quedar huerfano."
            );
            return (None, false);
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            let _ = writeln!(
                std::io::stderr(),
                "Vigilante de crash: job sin kill-on-close; el hijo correra sin esa proteccion."
            );
            cerrar_handle(job as isize);
            return (None, false);
        }
        comando.env(ENV_JOB, &nombre);
        let padre_en_job = AssignProcessToJobObject(job, GetCurrentProcess()) != 0;
        if !padre_en_job {
            let _ = writeln!(
                std::io::stderr(),
                "Vigilante de crash: el padre no pudo asignarse al job; se asignara el hijo suspendido, con ventana minima."
            );
        }
        (Some(job as isize), padre_en_job)
    }
}

/// ¿Este proceso hijo pertenece a ESTE job? (verificación con el
/// hijo aún suspendido, antes de reanudarlo).
#[cfg(windows)]
fn proceso_en_job(hijo: &std::process::Child, job: isize) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    unsafe {
        let mut en_job: i32 = 0;
        IsProcessInJob(hijo.as_raw_handle() as _, job as _, &mut en_job) != 0 && en_job != 0
    }
}

/// Asigna el hijo (aún suspendido, sin ejecutar código) al job.
#[cfg(windows)]
fn asignar_job(job: isize, hijo: &std::process::Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
    unsafe { AssignProcessToJobObject(job as _, hijo.as_raw_handle() as _) != 0 }
}

#[cfg(windows)]
fn cerrar_handle(handle: isize) {
    use windows_sys::Win32::Foundation::CloseHandle;
    unsafe {
        let _ = CloseHandle(handle as _);
    }
}

/// Reanuda el hijo creado con `CREATE_SUSPENDED`. `std::process`
/// no expone el handle del hilo principal, así que se localiza por
/// Toolhelp: el hijo suspendido tiene exactamente ese hilo (ningún
/// código suyo ha corrido para crear otros). Se reanudan todos los
/// hilos del hijo que aparezcan; `false` si no se reanudó ninguno o
/// alguna reanudación falló, para no dejarlo suspendido colgando
/// el wait del padre.
#[cfg(windows)]
fn reanudar_hijo(hijo: &std::process::Child) -> bool {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
    let pid = hijo.id();
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if foto == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entrada: THREADENTRY32 = std::mem::zeroed();
        entrada.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut reanudados = 0u32;
        let mut ok = true;
        let mut hay = Thread32First(foto, &mut entrada) != 0;
        while hay {
            if entrada.th32OwnerProcessID == pid {
                let hilo = OpenThread(THREAD_SUSPEND_RESUME, 0, entrada.th32ThreadID);
                if hilo.is_null() {
                    ok = false;
                } else {
                    // ResumeThread devuelve el conteo de suspensión
                    // anterior o u32::MAX si falla. Se repite hasta
                    // dejarlo a 0: con conteo >1 una sola llamada
                    // dejaría el hilo suspendido y el wait colgaría
                    // (peces .142).
                    let mut cuenta = ResumeThread(hilo);
                    if cuenta == u32::MAX {
                        ok = false;
                    } else {
                        while cuenta > 1 {
                            cuenta = ResumeThread(hilo);
                            if cuenta == u32::MAX {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            reanudados += 1;
                        }
                    }
                    cerrar_handle(hilo as isize);
                }
            }
            entrada.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            hay = Thread32Next(foto, &mut entrada) != 0;
        }
        cerrar_handle(foto as isize);
        ok && reanudados > 0
    }
}

/// Estado del job NOMBRADO de esta sesión para la sonda CI
/// `job-suspendido`: (pertenece a ese job, ese job es
/// kill-on-close). Consultar "algún job" (handle nulo) no
/// discrimina: el lanzador puede ya meter al proceso en un job
/// ajeno y la sonda pasaría sin nuestro job (peces .142).
#[cfg(windows)]
pub fn estado_job_actual() -> (bool, bool) {
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JobObjectExtendedLimitInformation, OpenJobObjectW,
        QueryInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // JOB_OBJECT_QUERY: windows-sys 0.61 no expone la constante.
    const JOB_OBJECT_QUERY: u32 = 0x0004;
    let Ok(nombre) = std::env::var(ENV_JOB) else {
        return (false, false);
    };
    let nombre_w: Vec<u16> = nombre.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let job = OpenJobObjectW(JOB_OBJECT_QUERY, 0, nombre_w.as_ptr());
        if job.is_null() {
            return (false, false);
        }
        let mut en_job: i32 = 0;
        let pertenece =
            IsProcessInJob(GetCurrentProcess(), job, &mut en_job) != 0 && en_job != 0;
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        let ok = QueryInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &mut info as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            std::ptr::null_mut(),
        );
        let kill = ok != 0
            && info.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0;
        cerrar_handle(job as isize);
        (pertenece, kill)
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
