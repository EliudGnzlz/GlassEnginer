//! Registro de la sesión a archivo y hook de pánico.
//!
//! En Windows el binario es GUI-subsystem: stderr no va a ninguna parte, así
//! que sin este módulo cualquier cierre es mudo. Todo lo que pasa por `log`
//! se escribe en `glass.log` (además de stderr), y los pánicos se anotan
//! en el mismo archivo antes de delegar en el hook anterior.
//!
//! Refuerzo del Bug I (2026-11-22): el informe del pánico incluye ahora el
//! backtrace capturado y se escribe TAMBIÉN en `glass_crash.log`, junto al
//! registro de la sesión, para que una caída de campo deje archivo, línea
//! y rastro completos en un archivo dedicado fácil de pedir al usuario.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Tamaño a partir del cual el registro se rota a `glass.log.old`.
const TAMANO_MAX_LOG: u64 = 5 * 1024 * 1024;

/// Carpeta de datos del motor.
///
/// Duplica a propósito la regla de `updates::data_root`: glass_editor es
/// opcional en glass_app (feature `editor`) y este módulo no puede usarlo.
/// Si la regla cambia allí, hay que cambiarla aquí también.
/// 1. `GLASS_LAUNCHER_HOME` si está definida y no vacía.
/// 2. `HOME` o `USERPROFILE` + `GlassEnginer`.
/// 3. `.` si no hay nada de lo anterior.
fn data_root() -> PathBuf {
    if let Some(raiz) = std::env::var_os("GLASS_LAUNCHER_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(raiz);
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join("GlassEnginer"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Ruta del archivo de registro de la sesión.
pub fn ruta_log() -> PathBuf {
    data_root().join("glass.log")
}

/// Ruta del archivo dedicado a informes de pánico, junto al registro.
pub fn ruta_crash() -> PathBuf {
    data_root().join("glass_crash.log")
}

/// Si el registro supera `TAMANO_MAX_LOG`, lo renombra a `glass.log.old`
/// (sustituyendo el anterior). Nunca falla ni entra en pánico.
fn rotar_si_hace_falta(ruta: &Path) {
    let Ok(meta) = fs::metadata(ruta) else {
        return;
    };
    if meta.len() <= TAMANO_MAX_LOG {
        return;
    }
    let antiguo = ruta.with_file_name("glass.log.old");
    let _ = fs::remove_file(&antiguo);
    let _ = fs::rename(ruta, &antiguo);
}

/// Destino del logger: escribe en el archivo y en stderr.
///
/// Vacía el archivo en cada escritura: si el proceso muere dentro del
/// driver, lo último registrado tiene que estar ya en disco. Los errores se
/// ignoran; el logger nunca debe propagar fallos.
struct EscritorRegistro {
    archivo: Arc<Mutex<File>>,
}

impl EscritorRegistro {
    /// Ejecuta `f` con el archivo bloqueado, aunque el Mutex esté envenenado.
    fn con_archivo(&self, f: impl FnOnce(&mut File)) {
        let mut archivo = match self.archivo.lock() {
            Ok(guarda) => guarda,
            Err(envenenado) => envenenado.into_inner(),
        };
        f(&mut archivo);
    }
}

impl Write for EscritorRegistro {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.con_archivo(|archivo| {
            let _ = archivo.write_all(buf);
            let _ = archivo.flush();
        });
        let _ = io::stderr().write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.con_archivo(|archivo| {
            let _ = archivo.flush();
        });
        let _ = io::stderr().flush();
        Ok(())
    }
}

/// Compone la línea de registro de un pánico.
pub fn formatear_panico(mensaje: &str, ubicacion: Option<(String, u32)>) -> String {
    match ubicacion {
        Some((archivo, linea)) => format!("PANIC: {mensaje} (en {archivo}:{linea})"),
        None => format!("PANIC: {mensaje}"),
    }
}

/// Compone el informe completo de un pánico: la línea `PANIC:`, el hilo
/// que lo sufrió y el backtrace capturado en el momento del pánico.
pub fn componer_informe(
    mensaje: &str,
    ubicacion: Option<(String, u32)>,
    hilo: &str,
    backtrace: &str,
) -> String {
    let linea = formatear_panico(mensaje, ubicacion);
    format!("{linea}\nHilo: {hilo}\nBacktrace:\n{backtrace}")
}

/// Escribe el informe de un pánico en el registro de la sesión y en el
/// archivo dedicado `glass_crash.log` (con una línea en blanco tras cada
/// informe en este último). Nunca falla ni entra en pánico: cualquier
/// error de E/S se ignora, porque esto corre dentro del hook de pánico.
pub fn escribir_informe(ruta_log: &Path, ruta_crash: &Path, informe: &str) {
    // Se reabren los archivos en vez de usar el Mutex del logger: el
    // pánico pudo producirse con ese Mutex tomado.
    if let Ok(mut archivo) = abrir_append(ruta_log) {
        let _ = writeln!(archivo, "{informe}");
        let _ = archivo.flush();
    }
    if let Ok(mut archivo) = abrir_append(ruta_crash) {
        let _ = writeln!(archivo, "{informe}\n");
        let _ = archivo.flush();
    }
}

/// Abre el registro en modo append, creándolo si no existe.
fn abrir_append(ruta: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(ruta)
}

/// Cola de líneas (texto, nivel, puede pausar) para la Consola.
type ColaConsola = Mutex<VecDeque<(String, &'static str, bool)>>;

/// Cola de líneas WARN/ERROR del logger para la Consola del editor.
/// Unity muestra en su Console los errores y advertencias reales del
/// motor y de los scripts; aquí el logger (glass.log) y el panel eran
/// sistemas desconectados y la Consola marcaba 0 errores con decenas
/// de ERROR en el log. El formato del logger empuja aquí cada
/// WARN/ERROR y la app lo drena al panel cada frame.
static COLA_CONSOLA: OnceLock<ColaConsola> = OnceLock::new();

fn cola_consola() -> &'static ColaConsola {
    COLA_CONSOLA.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Drena las líneas WARN/ERROR acumuladas para la Consola del editor.
/// El tercer valor dice si la línea puede pausar con Error Pause:
/// solo los errores de script (target `glass_scripting::script`,
/// Debug.LogError/excepciones), como en Unity. Los ERROR del motor
/// (renderer/Vulkan, carga, FFI) se muestran pero no pausan: con la
/// consola honesta, el primer VUID pausaba Play tras el primer frame
/// y el personaje nunca recibía Start (NeoFPS sin arma ni contador).
#[cfg(feature = "editor")]
pub fn drenar_consola() -> Vec<(String, &'static str, bool)> {
    let mut cola = match cola_consola().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    cola.drain(..).collect()
}

fn empujar_consola(nivel: &'static str, texto: String, puede_pausar: bool) {
    const TOPE: usize = 600;
    let mut cola = match cola_consola().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    cola.push_back((texto, nivel, puede_pausar));
    while cola.len() > TOPE {
        cola.pop_front();
    }
}

/// Formato de línea del logger: el mismo de env_logger por defecto
/// (`[timestamp NIVEL target] mensaje`) y, de paso, cada WARN/ERROR
/// entra en la cola de la Consola del editor.
fn formato_con_consola(
    buf: &mut env_logger::fmt::Formatter,
    record: &log::Record,
) -> io::Result<()> {
    use std::io::Write as _;
    let nivel = match record.level() {
        log::Level::Error => Some("ERROR"),
        log::Level::Warn => Some("WARN"),
        _ => None,
    };
    if let Some(nivel) = nivel {
        let puede_pausar = record.target() == "glass_scripting::script";
        empujar_consola(
            nivel,
            format!("{}: {}", record.target(), record.args()),
            puede_pausar,
        );
    }
    writeln!(
        buf,
        "[{} {} {}] {}",
        buf.timestamp_millis(),
        record.level(),
        record.target(),
        record.args()
    )
}

/// Instala el logger a archivo y el hook de pánico. Devuelve la ruta del log.
///
/// Nunca entra en pánico: si el archivo no se puede abrir, el logger queda
/// como antes (solo stderr); si ya hay un logger instalado, no lo toca.
pub fn iniciar() -> PathBuf {
    let ruta = ruta_log();
    if let Some(carpeta) = ruta.parent() {
        let _ = fs::create_dir_all(carpeta);
    }
    rotar_si_hace_falta(&ruta);

    let entorno = env_logger::Env::default().default_filter_or("info");
    match abrir_append(&ruta) {
        Ok(archivo) => {
            let escritor = EscritorRegistro {
                archivo: Arc::new(Mutex::new(archivo)),
            };
            let _ = env_logger::Builder::from_env(entorno)
                .target(env_logger::Target::Pipe(Box::new(escritor)))
                .format(formato_con_consola)
                .try_init();
        }
        Err(e) => {
            let _ = env_logger::Builder::from_env(entorno)
                .format(formato_con_consola)
                .try_init();
            log::warn!("No se pudo abrir el registro {}: {e}", ruta.display());
        }
    }

    instalar_hook_panico(ruta.clone(), ruta_crash());
    instalar_manejador_crash(&ruta_crash());
    // Pool global de rayon con garantía de pila por hilo: tiene que
    // construirse aquí, antes de cualquier par_iter, o rayon crea
    // el pool perezoso sin start_handler y sus hilos quedan con la
    // altstack pequeña de std.
    glass_core::preparar_pool_global_rayon();
    ruta
}

/// Nombre corto de una señal fatal, para el informe de crash.
/// Solo Unix/test: en Windows era dead_code con -D warnings (el
/// job Windows de CI lo cazó; antes no había build Windows en CI).
#[cfg(any(unix, test))]
pub fn nombre_senal(senal: i32) -> &'static str {
    match senal {
        4 => "SIGILL",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        11 => "SIGSEGV",
        _ => "SIG?",
    }
}

/// Cabecera del informe de crash nativo: señal, código, dirección del
/// fallo, proceso e hilo. El manejador la escribe por piezas sin
/// asignar; esta composición pura es la referencia probada en test.
#[cfg(test)]
pub fn cabecera_crash(senal: i32, codigo: i32, direccion: usize, pid: i32, tid: i32) -> String {
    format!(
        "CRASH NATIVO: {} ({}) si_code={} si_addr=0x{:x} pid={} tid={}\nBacktrace nativo:\n",
        nombre_senal(senal),
        senal,
        codigo,
        direccion,
        pid,
        tid
    )
}

/// Ruta de `glass_crash.log` para el manejador de señales, guardada
/// como C string al instalar: dentro del manejador solo caben
/// llamadas async-signal-safe, nada de asignar ni bloquear.
#[cfg(unix)]
static RUTA_CRASH_C: OnceLock<std::ffi::CString> = OnceLock::new();

/// Guarda de reentrada del manejador: un segundo fallo dentro del
/// propio informe sale de inmediato en vez de recursar.
#[cfg(any(unix, windows))]
static EN_CRASH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Primera señal fatal que entró al manejador (Unix). Si el propio
/// informe faulta después (el unwinder de `backtrace` no es
/// async-signal-safe y puede segfaultear atravesando marcos de
/// CoreCLR con la pila agotada: medido en CI de la .140, cabecera
/// SIGABRT escrita y muerte 139 en vez de 134), la salida de
/// emergencia usa ESTA señal: el código de muerte sigue siendo el
/// del crash original, no el del fallo del informe.
#[cfg(unix)]
static SENAL_ORIGINAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Salida de emergencia del manejador: `_exit(128 + señal
/// original)`. La usan la guarda de reentrada y la alarma
/// anti-deadlock del unwinder.
#[cfg(unix)]
extern "C" fn salir_con_senal_original(_senal: libc::c_int) {
    let original = SENAL_ORIGINAL.load(std::sync::atomic::Ordering::SeqCst);
    unsafe { libc::_exit(128 + if original != 0 { original } else { _senal }) }
}

/// Manejador de señales fatales (SIGSEGV/SIGABRT/SIGBUS/SIGFPE/
/// SIGILL). El hook de pánico no ve un segfault nativo: sin esto, la
/// caída intermitente al entrar en Play (medida en la .112, sin
/// frecuencia ni backtrace cazados) no dejaba ningún rastro.
///
/// Se instala al arrancar, ANTES de inicializar CoreCLR: el runtime
/// instala después su propio handler SIGSEGV para los null-checks
/// del JIT y encadena a este los fallos que no son suyos, así que
/// una NullReferenceException C# sigue capturable como en Unity y
/// solo el fallo nativo real llega aquí. Escribe señal, si_addr y
/// backtrace nativo en `glass_crash.log` y stderr, restaura el
/// handler por defecto y relanza la señal (SA_NODEFER): muerte por
/// señal y core como sin manejador. La cabecera se escribe con
/// llamadas async-signal-safe; `backtrace`/`backtrace_symbols_fd`
/// NO lo son (pueden tomar locks de malloc/dl), así que van después
/// de la cabecera ya en disco y con un `alarm` de guarda: si el
/// unwinder deadlockea o faulta, la salida conserva el código de
/// la señal original en vez de colgar o morir por otra señal.
/// Paseo de la cadena de frame pointers (rbp) del contexto de la
/// señal, escribiendo cada dirección de retorno en cuanto se lee.
/// Validación mínima antes de cada salto: alineado, estrictamente
/// creciente (la pila crece hacia abajo) y salto acotado; aun así
/// un rbp corrupto puede faultar al leerlo, y por eso cada marco
/// se escribe antes de leer el siguiente y la guarda de reentrada
/// conserva el código de muerte. En release sin frame pointers la
/// cadena puede cortarse pronto: es evidencia parcial declarada,
/// el backtrace con símbolos de glibc va después igualmente.
#[cfg(all(unix, target_arch = "x86_64"))]
unsafe fn escribir_marcos_direcciones(fd_crash: i32, contexto: *mut libc::c_void) {
    unsafe {
        if contexto.is_null() {
            return;
        }
        let uc = &*(contexto as *const libc::ucontext_t);
        let rip = uc.uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
        let mut rbp = uc.uc_mcontext.gregs[libc::REG_RBP as usize] as usize;
        let escribir = |direccion: usize| {
            let mut linea = [0u8; 32];
            linea[0] = b'0';
            linea[1] = b'x';
            let hex = hexadecimal(direccion);
            let digitos = hex.as_bytes();
            linea[2..2 + digitos.len()].copy_from_slice(digitos);
            linea[2 + digitos.len()] = b'\n';
            let total = 3 + digitos.len();
            if fd_crash >= 0 {
                libc::write(fd_crash, linea.as_ptr() as *const libc::c_void, total);
            }
            libc::write(2, linea.as_ptr() as *const libc::c_void, total);
        };
        if rip != 0 {
            escribir(rip);
        }
        for _ in 0..32 {
            if rbp == 0 || !rbp.is_multiple_of(8) {
                break;
            }
            let siguiente = *(rbp as *const usize);
            let retorno = *((rbp + 8) as *const usize);
            if retorno == 0 {
                break;
            }
            escribir(retorno);
            if siguiente <= rbp || siguiente - rbp > 16 * 1024 * 1024 {
                break;
            }
            rbp = siguiente;
        }
    }
}

#[cfg(all(unix, not(target_arch = "x86_64")))]
unsafe fn escribir_marcos_direcciones(_fd_crash: i32, _contexto: *mut libc::c_void) {}

#[cfg(unix)]
extern "C" fn manejador_crash(
    senal: libc::c_int,
    info: *mut libc::siginfo_t,
    contexto: *mut libc::c_void,
) {
    use std::sync::atomic::Ordering;
    unsafe {
        // La primera señal que llega gana, antes de la guarda: dos
        // hilos que crasheen a la vez no pueden pisarse el código
        // de muerte (peces .140).
        let _ = SENAL_ORIGINAL.compare_exchange(0, senal, Ordering::SeqCst, Ordering::SeqCst);
        if EN_CRASH.swap(true, Ordering::SeqCst) {
            salir_con_senal_original(senal);
        }
        let (codigo, direccion) = if info.is_null() {
            (0, 0usize)
        } else {
            ((*info).si_code, (*info).si_addr() as usize)
        };
        let tid = libc::syscall(libc::SYS_gettid) as i32;
        // Formato manual en buffer fijo: format! asigna y no es
        // async-signal-safe. La cabecera pura de arriba es la misma
        // composición para el test; aquí se escribe por piezas.
        let mut buf = [0u8; 256];
        let mut n = 0usize;
        let mut empujar = |texto: &[u8]| {
            let cabe = texto.len().min(buf.len() - n);
            buf[n..n + cabe].copy_from_slice(&texto[..cabe]);
            n += cabe;
        };
        empujar(b"CRASH NATIVO: ");
        empujar(nombre_senal(senal).as_bytes());
        empujar(b" si_code=");
        empujar(entero_decimal(codigo as i64).as_bytes());
        empujar(b" si_addr=0x");
        empujar(hexadecimal(direccion).as_bytes());
        empujar(b" pid=");
        empujar(entero_decimal(libc::getpid() as i64).as_bytes());
        empujar(b" tid=");
        empujar(entero_decimal(tid as i64).as_bytes());
        empujar(b"\nBacktrace nativo:\n");

        // Cabecera primero, ya en disco, antes del unwinder.
        let mut fd_crash = -1;
        if let Some(ruta) = RUTA_CRASH_C.get() {
            fd_crash = libc::open(
                ruta.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND,
                0o644,
            );
            if fd_crash >= 0 {
                libc::write(fd_crash, buf.as_ptr() as *const libc::c_void, n);
            }
        }
        libc::write(2, buf.as_ptr() as *const libc::c_void, n);

        // Guarda anti-deadlock del unwinder (no async-signal-safe):
        // si salta, la salida conserva el código de la señal
        // original en vez de morir por SIGALRM (142).
        let mut accion_alarma: libc::sigaction = std::mem::zeroed();
        accion_alarma.sa_sigaction = salir_con_senal_original as *const () as usize;
        accion_alarma.sa_flags = libc::SA_ONSTACK;
        libc::sigemptyset(&mut accion_alarma.sa_mask);
        libc::sigaction(libc::SIGALRM, &accion_alarma, std::ptr::null_mut());
        libc::alarm(5);
        // Marcos por cadena rbp, escritos uno a uno ANTES del
        // unwinder de glibc: si este faulta atravesando marcos de
        // CoreCLR (medido en CI .140), las direcciones ya están en
        // disco y la guarda de reentrada conserva el código de
        // muerte original. Sin símbolos: se resuelven contra el
        // binario con addr2line si hace falta.
        escribir_marcos_direcciones(fd_crash, contexto);
        // 32 marcos: en un hilo ajeno sin preparar la altstack
        // puede ser la pequeña de std (8192 bytes medidos) y el
        // frame del manejador debe caber; la cabecera ya está en
        // disco antes de esto.
        let mut marcos: [*mut libc::c_void; 32] = [std::ptr::null_mut(); 32];
        let total = libc::backtrace(marcos.as_mut_ptr(), marcos.len() as i32);
        if total > 0 {
            if fd_crash >= 0 {
                libc::backtrace_symbols_fd(marcos.as_ptr(), total, fd_crash);
            }
            libc::backtrace_symbols_fd(marcos.as_ptr(), total, 2);
        }
        libc::alarm(0);
        if fd_crash >= 0 {
            libc::write(fd_crash, b"\n".as_ptr() as *const libc::c_void, 1);
            libc::close(fd_crash);
        }

        libc::signal(senal, libc::SIG_DFL);
        libc::raise(senal);
        libc::_exit(128 + senal);
    }
}

/// Decimal sin asignar: devuelve los dígitos en un buffer del stack
/// envuelto en un array con su longitud útil al principio. Solo para
/// el manejador de señales; el resto usa `cabecera_crash`.
#[cfg(any(unix, windows))]
fn entero_decimal(mut valor: i64) -> EnteroTexto {
    let mut digitos = [b'0'; 24];
    let negativo = valor < 0;
    if negativo {
        valor = -valor;
    }
    let mut i = digitos.len();
    loop {
        i -= 1;
        digitos[i] = b'0' + (valor % 10) as u8;
        valor /= 10;
        if valor == 0 {
            break;
        }
    }
    if negativo {
        i -= 1;
        digitos[i] = b'-';
    }
    EnteroTexto { digitos, inicio: i }
}

#[cfg(any(unix, windows))]
fn hexadecimal(mut valor: usize) -> EnteroTexto {
    let mut digitos = [b'0'; 24];
    let mut i = digitos.len();
    loop {
        i -= 1;
        let resto = (valor & 0xf) as u8;
        digitos[i] = if resto < 10 {
            b'0' + resto
        } else {
            b'a' + resto - 10
        };
        valor >>= 4;
        if valor == 0 {
            break;
        }
    }
    EnteroTexto { digitos, inicio: i }
}

#[cfg(any(unix, windows))]
struct EnteroTexto {
    digitos: [u8; 24],
    inicio: usize,
}

#[cfg(any(unix, windows))]
impl EnteroTexto {
    fn as_bytes(&self) -> &[u8] {
        &self.digitos[self.inicio..]
    }
}

/// Tamaño de la pila alternativa del manejador de crash. 1 MiB,
/// el mismo que ScriptHost exige para el handler SIGSEGV de
/// CoreCLR (`instalar_altstack_amplia`): al verla ya instalada con
/// este tamaño, el host la conserva y ambos manejadores comparten
/// pila alternativa amplia.
#[cfg(any(unix, test))]
const TAM_ALTSTACK_CRASH: usize = 1024 * 1024;

/// Instala una altstack amplia en el hilo principal para que el
/// manejador de crash pueda escribir `glass_crash.log` aunque la
/// pila normal esté agotada (stack overflow genuino: sin altstack
/// el manejador faulta al entrar y no queda informe). La altstack
/// heredada del guard de Rust es pequeña (~SIGSTKSZ) y el
/// manejador faultaba al entrar en ella (SEGV_ACCERR medido con
/// strace en la .135), así que se sustituye por una propia de
/// 1 MiB con fuga deliberada: debe vivir todo el proceso. Si ya
/// hay una altstack de ese tamaño o mayor, se conserva. Es por
/// hilo: esta es la del principal (donde corre Play); los hilos
/// propios del motor preparan la suya de 256 KiB al nacer
/// (`glass_hilo_crash::preparar_hilo_actual`). En hilos ajenos
/// (CoreCLR, driver, cpal) la altstack es la de su runtime y la
/// cabecera, escrita antes del backtrace, es lo garantizado.
#[cfg(unix)]
fn instalar_altstack_crash() {
    unsafe {
        let mut actual: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut actual) == 0
            && actual.ss_flags & libc::SS_DISABLE == 0
            && actual.ss_size >= TAM_ALTSTACK_CRASH
        {
            return;
        }
        let layout = std::alloc::Layout::from_size_align(TAM_ALTSTACK_CRASH, 16)
            .expect("layout de altstack válido");
        let mem = std::alloc::alloc(layout);
        if mem.is_null() {
            log::warn!(
                "Sin memoria para la altstack de crash; un stack overflow puede no dejar informe"
            );
            return;
        }
        let ss = libc::stack_t {
            ss_sp: mem as *mut libc::c_void,
            ss_flags: 0,
            ss_size: TAM_ALTSTACK_CRASH,
        };
        if libc::sigaltstack(&ss, std::ptr::null_mut()) != 0 {
            log::warn!("sigaltstack de crash falló; un stack overflow puede no dejar informe");
        }
    }
}

/// Instala el manejador de crash nativo. Idempotente en la práctica:
/// `iniciar` corre una vez por proceso.
#[cfg(unix)]
fn instalar_manejador_crash(ruta_crash: &Path) {
    if let Ok(c) = std::ffi::CString::new(ruta_crash.as_os_str().as_encoded_bytes()) {
        let _ = RUTA_CRASH_C.set(c);
    }
    instalar_altstack_crash();
    unsafe {
        for senal in [
            libc::SIGSEGV,
            libc::SIGABRT,
            libc::SIGBUS,
            libc::SIGFPE,
            libc::SIGILL,
        ] {
            let mut accion: libc::sigaction = std::mem::zeroed();
            accion.sa_sigaction = manejador_crash as *const () as usize;
            // SA_ONSTACK sobre la altstack propia de 1 MiB (ver
            // instalar_altstack_crash): sin ella un stack overflow
            // genuino no dejaba informe porque el manejador no
            // tenía pila donde correr.
            // SA_NODEFER: sin él la señal queda bloqueada dentro del
            // manejador, el raise tras SIG_DFL no entrega y el
            // proceso sale con _exit(128+N) sin core ni WIFSIGNALED
            // (medido: returncode 139, no -11).
            accion.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER | libc::SA_ONSTACK;
            libc::sigemptyset(&mut accion.sa_mask);
            if libc::sigaction(senal, &accion, std::ptr::null_mut()) != 0 {
                log::warn!("sigaction({}) de crash falló", nombre_senal(senal));
            }
        }
    }
    log::info!("Manejador de crash nativo instalado (SIGSEGV/SIGABRT/SIGBUS/SIGFPE/SIGILL)");
}

/// Nombre corto de un código de excepción Windows, para el informe.
/// Pura; en Linux solo la ejerce el test (sin esto, dead_code con
/// -D warnings en el build del binario).
#[cfg(any(windows, test))]
pub fn nombre_excepcion_windows(codigo: u32) -> &'static str {
    match codigo {
        0xC000_0005 => "ACCESS_VIOLATION",
        0xC000_001D => "ILLEGAL_INSTRUCTION",
        0xC000_0094 => "INT_DIVIDE_BY_ZERO",
        0xC000_0096 => "PRIV_INSTRUCTION",
        0xC000_00FD => "STACK_OVERFLOW",
        0xC000_0374 => "HEAP_CORRUPTION",
        0xC000_0409 => "STACK_BUFFER_OVERRUN",
        0x8000_0003 => "BREAKPOINT",
        0xE043_4352 => "EXCEPCION_CLR",
        _ => "EXCEPCION_?",
    }
}

/// Cabecera del informe de crash Windows: código, dirección de la
/// instrucción, dirección del acceso fallido (si la excepción la
/// trae), proceso e hilo. El filtro la escribe por piezas sin
/// asignar; esta composición pura es la referencia probada en test.
#[cfg(test)]
pub fn cabecera_crash_windows(
    codigo: u32,
    direccion: usize,
    acceso: usize,
    pid: u32,
    tid: u32,
) -> String {
    format!(
        "CRASH NATIVO: {} (0x{:08x}) direccion=0x{:x} acceso=0x{:x} pid={} tid={}\nMinidump: glass_crash.dmp\n",
        nombre_excepcion_windows(codigo),
        codigo,
        direccion,
        acceso,
        pid,
        tid
    )
}

/// Rutas anchas (UTF-16 con NUL) de `glass_crash.log` y
/// `glass_crash.dmp`, guardadas al instalar: dentro del filtro no
/// se asigna ni se toca el logger.
#[cfg(windows)]
static RUTA_CRASH_W: OnceLock<Vec<u16>> = OnceLock::new();
#[cfg(windows)]
static RUTA_DMP_W: OnceLock<Vec<u16>> = OnceLock::new();

/// Filtro anterior devuelto por `SetUnhandledExceptionFilter`, como
/// entero (0 = ninguno). Se encadena tras escribir el informe.
#[cfg(windows)]
static FILTRO_ANTERIOR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Anexa bytes a `glass_crash.log` con Win32 directo, sin asignar.
/// La usan el filtro UEF y el VEH de stack overflow.
#[cfg(windows)]
unsafe fn anexar_crash_windows(bytes: &[u8]) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, WriteFile, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_ALWAYS,
    };
    unsafe {
        if let Some(ruta) = RUTA_CRASH_W.get() {
            let archivo = CreateFileW(
                ruta.as_ptr(),
                FILE_APPEND_DATA,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if archivo != INVALID_HANDLE_VALUE {
                let mut escritos = 0u32;
                WriteFile(
                    archivo,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut escritos,
                    std::ptr::null_mut(),
                );
                CloseHandle(archivo);
            }
        }
    }
}

/// Compone y escribe la cabecera del informe Windows en
/// `glass_crash.log`, sin asignar (buffer fijo).
#[cfg(windows)]
unsafe fn escribir_cabecera_windows(codigo: u32, direccion: usize, acceso: usize) {
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let mut buf = [0u8; 320];
    let mut n = 0usize;
    let mut empujar = |texto: &[u8]| {
        let cabe = texto.len().min(buf.len() - n);
        buf[n..n + cabe].copy_from_slice(&texto[..cabe]);
        n += cabe;
    };
    empujar(b"CRASH NATIVO: ");
    empujar(nombre_excepcion_windows(codigo).as_bytes());
    empujar(b" (0x");
    empujar(hexadecimal(codigo as usize).as_bytes());
    empujar(b") direccion=0x");
    empujar(hexadecimal(direccion).as_bytes());
    empujar(b" acceso=0x");
    empujar(hexadecimal(acceso).as_bytes());
    empujar(b" pid=");
    empujar(entero_decimal(pid as i64).as_bytes());
    empujar(b" tid=");
    empujar(entero_decimal(tid as i64).as_bytes());
    empujar(b"\nMinidump: glass_crash.dmp\n");
    unsafe { anexar_crash_windows(&buf[..n]) };
}

/// VEH (vectored exception handler) solo para STACK_OVERFLOW.
///
/// Medido en CI (.139): el runtime de Rust instala su propio VEH
/// que detecta el overflow, imprime «has overflowed its stack» y
/// termina el proceso con 0xC00000FD antes de que el filtro UEF
/// corra: sin este VEH no quedaba glass_crash.log. Registrado el
/// primero, escribe la cabecera (con la reserva de pila del hilo
/// principal) y devuelve CONTINUE_SEARCH: no traga ni altera la
/// muerte, el resto de la cadena hace lo suyo. Solo actúa en
/// 0xC00000FD, irrecuperable en proceso; las excepciones CLR y
/// los ACCESS_VIOLATION de null-check de CoreCLR pasan de largo
/// sin tocar nada, como debe ser.
#[cfg(windows)]
unsafe extern "system" fn veh_stack_overflow(
    info: *mut windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
    unsafe {
        if !info.is_null() && !(*info).ExceptionRecord.is_null() {
            let registro = &*(*info).ExceptionRecord;
            if registro.ExceptionCode as u32 == 0xC000_00FD
                && !EN_CRASH.swap(true, Ordering::SeqCst)
            {
                escribir_cabecera_windows(0xC000_00FD, registro.ExceptionAddress as usize, 0);
                anexar_crash_windows(b"Minidump omitido: STACK_OVERFLOW, pila agotada.\n\n");
            }
        }
        EXCEPTION_CONTINUE_SEARCH
    }
}

/// Filtro de excepciones no capturadas (paridad Windows del
/// manejador de señales Unix). Se instala al arrancar, ANTES de
/// CoreCLR: el runtime instala después su propio filtro y encadena
/// aquí lo que no es suyo, así que una NullReferenceException C#
/// capturable nunca llega (solo llegan las no capturadas, como en
/// Unity, que también deja minidump). Escribe la cabecera en
/// `glass_crash.log` y un minidump `glass_crash.dmp` vía
/// `MiniDumpWriteDump` (dbghelp), encadena el filtro anterior si lo
/// había y, si no, devuelve `EXCEPTION_EXECUTE_HANDLER`: el proceso
/// muere con su código de excepción, el crash no se traga. Sin
/// asignar memoria ni bloquear: buffer fijo y Win32 directo, porque
/// el heap puede ser justo lo que está corrupto.
#[cfg(windows)]
unsafe extern "system" fn filtro_crash_windows(
    info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{
        MiniDumpWithDataSegs, MiniDumpWithHandleData, MiniDumpWithThreadInfo, MiniDumpWriteDump,
        EXCEPTION_EXECUTE_HANDLER, MINIDUMP_EXCEPTION_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
    };

    unsafe {
        if EN_CRASH.swap(true, Ordering::SeqCst) {
            return EXCEPTION_EXECUTE_HANDLER;
        }
        let (codigo, direccion, acceso) = if info.is_null() || (*info).ExceptionRecord.is_null() {
            (0u32, 0usize, 0usize)
        } else {
            let registro = &*(*info).ExceptionRecord;
            // ExceptionInformation[1] es la dirección del acceso en
            // un ACCESS_VIOLATION (0=lectura, 1=escritura, 8=DEP en
            // [0]); en el resto de excepciones puede no significar
            // nada y queda como dato crudo del informe.
            let acceso = if registro.NumberParameters >= 2 {
                registro.ExceptionInformation[1]
            } else {
                0
            };
            (
                registro.ExceptionCode as u32,
                registro.ExceptionAddress as usize,
                acceso,
            )
        };
        let pid = GetCurrentProcessId();
        let tid = GetCurrentThreadId();

        // Cabecera primero, ya en disco, antes del volcado.
        escribir_cabecera_windows(codigo, direccion, acceso);

        // Minidump junto al log: datos, handles e hilos, sin memoria
        // completa (el volcado entero puede pesar GB y tardar).
        // En STACK_OVERFLOW se omite a propósito: dbghelp necesita
        // pila y la del hilo está agotada; intentarlo puede tumbar
        // el propio filtro antes de cerrar el informe. Lo
        // garantizado en overflow es la cabecera ya escrita y la
        // muerte con 0xC00000FD; el log lo declara.
        let es_overflow = codigo == 0xC000_00FD;
        let mut volcado_ok = false;
        if !es_overflow {
            if let Some(ruta) = RUTA_DMP_W.get() {
                let archivo = CreateFileW(
                    ruta.as_ptr(),
                    GENERIC_WRITE,
                    FILE_SHARE_READ,
                    std::ptr::null(),
                    CREATE_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                );
                if archivo != INVALID_HANDLE_VALUE {
                    let excepcion = MINIDUMP_EXCEPTION_INFORMATION {
                        ThreadId: tid,
                        ExceptionPointers: info as *mut _,
                        ClientPointers: 0,
                    };
                    volcado_ok = MiniDumpWriteDump(
                        GetCurrentProcess(),
                        pid,
                        archivo,
                        MiniDumpWithDataSegs | MiniDumpWithHandleData | MiniDumpWithThreadInfo,
                        if info.is_null() {
                            std::ptr::null()
                        } else {
                            &excepcion
                        },
                        std::ptr::null(),
                        std::ptr::null(),
                    ) != 0;
                    CloseHandle(archivo);
                }
            }
        }
        // Resultado del volcado, también en el log: si dbghelp falló,
        // el informe lo dice en vez de prometer un .dmp que no está.
        let linea: &[u8] = if es_overflow {
            b"Minidump omitido: STACK_OVERFLOW, pila agotada.\n\n"
        } else if volcado_ok {
            b"Minidump escrito.\n\n"
        } else {
            b"Minidump FALLO al escribirse.\n\n"
        };
        anexar_crash_windows(linea);

        // Encadenar el filtro anterior: si devuelve CONTINUE_SEARCH
        // o EXECUTE_HANDLER se propaga tal cual (muerte por defecto
        // o la suya). Si devolviera CONTINUE_EXECUTION y la
        // instrucción vuelve a fallar, la guarda de reentrada corta
        // en la segunda pasada con EXECUTE_HANDLER.
        let anterior = FILTRO_ANTERIOR.load(Ordering::SeqCst);
        if anterior != 0 {
            let filtro: unsafe extern "system" fn(
                *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
            ) -> i32 = std::mem::transmute(anterior);
            return filtro(info);
        }
        EXCEPTION_EXECUTE_HANDLER
    }
}

/// Instala el filtro de crash de Windows. `iniciar` corre antes de
/// CoreCLR, igual que en Unix. `SEM_NOGPFAULTERRORBOX` evita el
/// diálogo de error de Windows tapando el cierre (Unity hace lo
/// mismo): el informe queda en disco y el proceso muere.
#[cfg(windows)]
fn instalar_manejador_crash(ruta_crash: &Path) {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SetErrorMode, SetUnhandledExceptionFilter, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
    };
    let ancha = |ruta: &Path| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        ruta.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let _ = RUTA_CRASH_W.set(ancha(ruta_crash));
    let _ = RUTA_DMP_W.set(ancha(&ruta_crash.with_file_name("glass_crash.dmp")));
    unsafe {
        // Reserva de pila para el manejador de excepciones del hilo
        // principal: sin ella, un STACK_OVERFLOW puede no dejar ni
        // la cabecera porque el filtro corre sobre la pila agotada.
        // 64 KiB sobran para cabecera + WriteFile (el minidump se
        // omite en overflow, ver filtro). Por hilo, como la
        // altstack Unix: esta es la del principal; los hilos
        // propios del motor ponen la suya al nacer
        // (`glass_hilo_crash::preparar_hilo_actual`).
        let mut garantia: u32 = 64 * 1024;
        if windows_sys::Win32::System::Threading::SetThreadStackGuarantee(&mut garantia) == 0 {
            log::warn!("SetThreadStackGuarantee falló; un stack overflow puede no dejar informe");
        }
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        // VEH de stack overflow el primero de la cadena (ver
        // veh_stack_overflow): el de std termina el proceso antes
        // de que el filtro UEF pueda escribir el informe.
        if windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler(
            1,
            Some(veh_stack_overflow),
        )
        .is_null()
        {
            log::warn!(
                "AddVectoredExceptionHandler falló; un stack overflow puede no dejar informe"
            );
        }
        let anterior = SetUnhandledExceptionFilter(Some(filtro_crash_windows));
        if let Some(filtro) = anterior {
            FILTRO_ANTERIOR.store(filtro as usize, std::sync::atomic::Ordering::SeqCst);
        }
    }
    log::info!("Manejador de crash nativo instalado (SetUnhandledExceptionFilter + minidump)");
}

#[cfg(not(any(unix, windows)))]
fn instalar_manejador_crash(_ruta_crash: &Path) {}

/// Añade al hook de pánico existente la escritura del informe completo
/// (línea, hilo y backtrace) en el registro y en `glass_crash.log`.
fn instalar_hook_panico(ruta: PathBuf, ruta_crash: PathBuf) {
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let mensaje = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "pánico sin mensaje".to_owned());
        let ubicacion = info.location().map(|l| (l.file().to_owned(), l.line()));
        let linea = formatear_panico(&mensaje, ubicacion.clone());
        let hilo = std::thread::current()
            .name()
            .unwrap_or("<sin nombre>")
            .to_owned();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let informe = componer_informe(&mensaje, ubicacion, &hilo, &backtrace);

        escribir_informe(&ruta, &ruta_crash, &informe);
        eprintln!("{linea}");

        anterior(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatear_panico_con_y_sin_ubicacion() {
        assert_eq!(formatear_panico("boom", None), "PANIC: boom");
        assert_eq!(
            formatear_panico("boom", Some(("src/main.rs".to_owned(), 42))),
            "PANIC: boom (en src/main.rs:42)"
        );
    }

    #[test]
    fn componer_informe_lleva_linea_hilo_y_backtrace() {
        let informe = componer_informe(
            "boom",
            Some(("src/main.rs".to_owned(), 42)),
            "main",
            "  0: frame_uno\n  1: frame_dos",
        );
        assert!(informe.starts_with("PANIC: boom (en src/main.rs:42)\n"));
        assert!(informe.contains("Hilo: main\n"));
        assert!(informe.contains("Backtrace:\n  0: frame_uno\n  1: frame_dos"));
    }

    #[test]
    fn cabecera_crash_lleva_senal_direccion_y_hilo() {
        let cabecera = cabecera_crash(11, 1, 0xdead, 42, 43);
        assert!(cabecera
            .starts_with("CRASH NATIVO: SIGSEGV (11) si_code=1 si_addr=0xdead pid=42 tid=43\n"));
        assert!(cabecera.contains("Backtrace nativo:\n"));
        assert_eq!(nombre_senal(6), "SIGABRT");
        assert_eq!(nombre_senal(99), "SIG?");
    }

    #[test]
    fn cabecera_crash_windows_lleva_codigo_direcciones_e_hilo() {
        let cabecera = cabecera_crash_windows(0xC000_0005, 0x7ff6_1234, 0, 42, 43);
        assert!(cabecera.starts_with(
            "CRASH NATIVO: ACCESS_VIOLATION (0xc0000005) direccion=0x7ff61234 acceso=0x0 pid=42 tid=43\n"
        ));
        assert!(cabecera.contains("Minidump: glass_crash.dmp\n"));
        assert_eq!(nombre_excepcion_windows(0xC000_00FD), "STACK_OVERFLOW");
        assert_eq!(nombre_excepcion_windows(0x1234), "EXCEPCION_?");
    }

    #[test]
    fn altstack_crash_amplia_como_la_de_coreclr() {
        // 1 MiB: el tamaño que ScriptHost exige para CoreCLR; si
        // baja, el host la sustituiría y el manejador de crash
        // perdería la pila donde escribir en stack overflow.
        assert_eq!(TAM_ALTSTACK_CRASH, 1024 * 1024);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn entero_y_hexadecimal_sin_asignar() {
        assert_eq!(entero_decimal(0).as_bytes(), b"0");
        assert_eq!(entero_decimal(-12345).as_bytes(), b"-12345");
        assert_eq!(hexadecimal(0).as_bytes(), b"0");
        assert_eq!(hexadecimal(0xdead_beef).as_bytes(), b"deadbeef");
    }

    #[test]
    fn escribir_informe_deja_el_informe_en_ambos_archivos() {
        let carpeta =
            std::env::temp_dir().join(format!("glass_logfile_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&carpeta);
        let ruta_log = carpeta.join("glass.log");
        let ruta_crash = carpeta.join("glass_crash.log");
        let _ = fs::remove_file(&ruta_log);
        let _ = fs::remove_file(&ruta_crash);

        escribir_informe(
            &ruta_log,
            &ruta_crash,
            "PANIC: boom\nHilo: main\nBacktrace:\n  0: x",
        );
        escribir_informe(&ruta_log, &ruta_crash, "PANIC: otro");

        let log = fs::read_to_string(&ruta_log).unwrap();
        assert!(log.contains("PANIC: boom"));
        assert!(log.contains("PANIC: otro"));
        let crash = fs::read_to_string(&ruta_crash).unwrap();
        assert!(crash.contains("PANIC: boom\nHilo: main\nBacktrace:\n  0: x"));
        assert!(crash.contains("PANIC: otro"));
        let _ = fs::remove_dir_all(&carpeta);
    }
}
