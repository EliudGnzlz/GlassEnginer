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
//!
//! Contexto en el informe (lote .143): UnityCrashHandler no deja
//! solo la cabecera, recoge también el log del proceso que murió.
//! Adaptación: el hijo deja un latido en un archivo de sesión
//! (escena, Play sí/no, frames, hora, una vez por segundo) y el
//! padre captura stdout/stderr del hijo por tuberías reenviando
//! cada trozo tal cual a su propio stdout/stderr (el canal MCP
//! stdio y la consola no cambian de contenido), guardando solo la
//! cola acotada de cada flujo. Si el hijo muere anormal sin
//! informe fresco, la cabecera del padre lleva ese último estado
//! conocido y esas colas. Sigue sin backtrace ni minidump: al
//! escribir el padre, el hijo ya no existe y no hay proceso
//! suspendido que volcar como hace Unity; fingirlo sería mentir.

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Marca en el hijo para no relanzarse en bucle.
const ENV_HIJO: &str = "GLASS_VIGILANTE_HIJO";
/// Interruptor de desactivación explícita.
const ENV_SIN: &str = "GLASS_SIN_VIGILANTE";
/// Nombre único del job Windows de esta sesión, para que la sonda
/// `job-suspendido` compruebe pertenencia a ESTE job y no a uno
/// heredado del lanzador (peces .142).
#[cfg(windows)]
const ENV_JOB: &str = "GLASS_VIGILANTE_JOB";
/// Ruta del archivo de latido de esta sesión (padre -> hijo).
const ENV_ESTADO: &str = "GLASS_VIGILANTE_ESTADO";
/// Cola capturada por flujo (stdout y stderr por separado).
const COLA_MAX: usize = 8192;
/// Bytes de cada cola que entran en el informe: acotado de verdad,
/// un hijo que escupe megabytes no convierte glass_crash.log en
/// otro log entero.
const COLA_INFORME: usize = 4096;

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

/// Cola acotada de un flujo del hijo: guarda los últimos
/// `COLA_MAX` bytes y cuenta el total que pasó, para que el
/// informe diga cuánto se recortó.
#[derive(Default)]
struct Cola {
    bytes: VecDeque<u8>,
    total: u64,
}

impl Cola {
    fn empujar(&mut self, trozo: &[u8]) {
        self.total += trozo.len() as u64;
        self.bytes.extend(trozo.iter().copied());
        while self.bytes.len() > COLA_MAX {
            self.bytes.pop_front();
        }
    }

    /// Últimos `COLA_INFORME` bytes crudos como texto, acotado
    /// también tras la conversión: `from_utf8_lossy` expande cada
    /// byte inválido a 3 bytes, así que sin recortar después un
    /// flujo binario triplicaría el informe (peces .143). Devuelve
    /// (texto, bytes crudos que representa).
    fn texto_informe(&self) -> (String, usize) {
        let inicio = self.bytes.len().saturating_sub(COLA_INFORME);
        let cola: Vec<u8> = self.bytes.iter().skip(inicio).copied().collect();
        let crudos = cola.len();
        let mut texto = String::from_utf8_lossy(&cola).into_owned();
        if texto.len() > COLA_INFORME {
            let mut corte = COLA_INFORME;
            while !texto.is_char_boundary(corte) {
                corte -= 1;
            }
            texto.truncate(corte);
        }
        (texto, crudos)
    }
}

/// Informe completo del vigilante: cabecera, último estado
/// conocido del hijo y colas acotadas de su stdout/stderr.
/// Composición pura, probada en test sin procesos.
fn componer_informe(
    detalle: &str,
    pid_hijo: u32,
    hora: u64,
    estado: Option<&str>,
    stdout: &Cola,
    stderr: &Cola,
) -> String {
    let mut texto = format!(
        "CRASH VIGILANTE: el proceso motor pid={pid_hijo} murio anormalmente ({detalle}) \
         sin informe en proceso (p. ej. __fastfail); hora_unix={hora}. \
         Sin backtrace ni minidump: el proceso ya no existia al escribir.\n"
    );
    match estado {
        Some(linea) => texto.push_str(&format!(
            "Ultimo estado conocido del hijo (latido): {linea}\n"
        )),
        None => texto.push_str("Ultimo estado conocido del hijo (latido): sin latido registrado\n"),
    }
    for (nombre, cola) in [("stdout", stdout), ("stderr", stderr)] {
        let (cuerpo, crudos) = cola.texto_informe();
        texto.push_str(&format!(
            "Cola de {nombre} del hijo (ultimos {} de {} bytes):\n",
            crudos, cola.total
        ));
        texto.push_str(&cuerpo);
        if !cuerpo.ends_with('\n') {
            texto.push('\n');
        }
        texto.push_str(&format!("[fin cola {nombre}]\n"));
    }
    texto.push('\n');
    texto
}

fn escribir_informe(ruta: &Path, informe: &str) {
    if let Some(padre) = ruta.parent() {
        let _ = std::fs::create_dir_all(padre);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(ruta) {
        let _ = f.write_all(informe.as_bytes());
        let _ = f.flush();
    }
    // Sin eprint!: si stderr está cerrado/roto, la macro entra en
    // pánico y el padre moriría con 101 en vez de propagar el crash
    // del hijo (peces .141). Fallo de stderr se ignora.
    let _ = std::io::stderr().write_all(informe.as_bytes());
}

/// Lee el latido del hijo y lo valida entero: línea completa con
/// salto final y exactamente los cinco campos en orden, pid exacto
/// de ESTE hijo, play si/no y números. Una línea truncada, de otra
/// sesión o con campos inyectados por el nombre de escena no vale
/// (peces .143).
fn leer_estado(ruta: &Path, pid_hijo: u32) -> Option<String> {
    let mut f = std::fs::File::open(ruta).ok()?;
    let mut buf = [0u8; 1024];
    let n = f.read(&mut buf).ok()?;
    let texto = String::from_utf8_lossy(&buf[..n]).into_owned();
    let (linea, resto) = texto.split_once('\n')?;
    if !resto.is_empty() || linea.len() > 512 {
        return None;
    }
    let campos: Vec<&str> = linea.split(' ').collect();
    if campos.len() != 5 {
        return None;
    }
    let numero = |campo: &str, clave: &str| -> Option<u64> {
        campo.strip_prefix(clave)?.parse().ok()
    };
    if numero(campos[0], "pid=")? != pid_hijo as u64
        || !campos[1].starts_with("escena=")
        || campos[1].len() <= "escena=".len()
        || !matches!(campos[2], "play=si" | "play=no")
        || numero(campos[3], "frames=")?.to_string() != campos[3]["frames=".len()..]
        || numero(campos[4], "hora_unix=")?.to_string() != campos[4]["hora_unix=".len()..]
    {
        return None;
    }
    Some(linea.to_string())
}

// --- Latido del hijo (lo escribe el motor, lo lee el padre) ---

static INICIO: OnceLock<Instant> = OnceLock::new();
static FRAMES: AtomicU64 = AtomicU64::new(0);
static ULTIMO_LATIDO_MS: AtomicU64 = AtomicU64::new(u64::MAX);

fn inicio() -> Instant {
    *INICIO.get_or_init(Instant::now)
}

/// Cuenta un frame y dice si toca escribir latido (1 por segundo;
/// el primer frame siempre). El llamador solo calcula escena/Play
/// cuando devuelve `true`, así el coste por frame es dos atómicos.
/// ¿Toca latido? El primero siempre; después, 1 por segundo.
fn toca_latido(ultimo_ms: u64, ahora_ms: u64) -> bool {
    ultimo_ms == u64::MAX || ahora_ms.saturating_sub(ultimo_ms) >= 1000
}

pub fn latido_frame() -> bool {
    FRAMES.fetch_add(1, Ordering::Relaxed);
    let ahora_ms = inicio().elapsed().as_millis() as u64;
    let ultimo = ULTIMO_LATIDO_MS.load(Ordering::Relaxed);
    if !toca_latido(ultimo, ahora_ms) {
        return false;
    }
    ULTIMO_LATIDO_MS
        .compare_exchange(ultimo, ahora_ms, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

/// Escribe el latido con el contador de frames real.
pub fn registrar_estado(escena: &str, play: bool) {
    escribir_latido(escena, play, FRAMES.load(Ordering::Relaxed));
}

/// Línea de latido pura: una sola línea acotada y la escena sin
/// espacios, `=` ni controles, para que un nombre de escena no
/// pueda inyectar campos falsos en el formato clave=valor
/// (peces .143).
fn linea_latido(pid: u32, escena: &str, play: bool, frames: u64, hora: u64) -> String {
    let escena_limpia: String = escena
        .chars()
        .map(|c| {
            if c.is_control() || c.is_whitespace() || c == '=' {
                '_'
            } else {
                c
            }
        })
        .take(96)
        .collect();
    format!(
        "pid={} escena={} play={} frames={} hora_unix={}\n",
        pid,
        if escena_limpia.is_empty() {
            "sin-escena"
        } else {
            &escena_limpia
        },
        if play { "si" } else { "no" },
        frames,
        hora
    )
}

fn escribir_latido(escena: &str, play: bool, frames: u64) {
    let Some(ruta) = std::env::var_os(ENV_ESTADO).map(PathBuf::from) else {
        return;
    };
    let hora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let linea = linea_latido(std::process::id(), escena, play, frames, hora);
    // Temporal + rename: el padre nunca lee un latido a medias si
    // el hijo muere justo escribiendo.
    let temporal = PathBuf::from(format!("{}.tmp{}", ruta.display(), std::process::id()));
    if std::fs::write(&temporal, linea).is_ok() && std::fs::rename(&temporal, &ruta).is_err() {
        let _ = std::fs::remove_file(&temporal);
    }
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
    // Archivo de latido único de esta sesión en el temporal del
    // sistema: el hijo lo actualiza 1 vez por segundo y el padre
    // lo lee solo si el hijo muere anormal sin informe fresco.
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let ruta_estado = std::env::temp_dir().join(format!(
        "glass_vigilante_estado_{}_{nonce}.txt",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&ruta_estado);
    let mut comando = Command::new(exe);
    comando
        .args(std::env::args_os().skip(1))
        .env(ENV_HIJO, "1")
        .env(ENV_ESTADO, &ruta_estado)
        // stdout/stderr por tubería para capturar la cola (.143);
        // cada trozo se reenvía tal cual al stdout/stderr del padre
        // en el bucle de espera, así el canal MCP stdio y la
        // consola reciben los mismos bytes. stdin queda heredado:
        // la decisión MCP por is_terminal no cambia.
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
            let _ = std::fs::remove_file(&ruta_estado);
            return false;
        }
    };
    let pid_hijo = hijo.id();
    // Hilos lectores de las tuberías: solo leen y mandan trozos al
    // hilo principal, que reenvía y guarda la cola. Si un nieto
    // hereda la tubería y la retiene tras morir el hijo, estos
    // hilos quedan esperando pero el padre no: sale por
    // process::exit sin unirlos (un join colgaría la propagación
    // del crash, peces de diseño .143).
    // Canal acotado (peces .143): si el consumidor del padre se
    // frena, la contrapresión llega por la tubería al hijo como
    // sin vigilante, en vez de acumular Vec sin límite en memoria.
    // 64 trozos de 8 KiB = 512 KiB máximo en tránsito.
    let (tx, rx) = mpsc::sync_channel::<(bool, Vec<u8>)>(64);
    for (es_stdout, tuberia) in [
        (true, hijo.stdout.take().map(|t| Box::new(t) as Box<dyn Read + Send>)),
        (false, hijo.stderr.take().map(|t| Box::new(t) as Box<dyn Read + Send>)),
    ] {
        if let Some(mut tuberia) = tuberia {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match tuberia.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.send((es_stdout, buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                    }
                }
                // Fin de tubería de este flujo: trozo vacío como
                // marcador, para que el drenaje final distinga
                // «ya no viene más» de «aún no llegó» (peces .143).
                let _ = tx.send((es_stdout, Vec::new()));
            });
        }
    }
    drop(tx);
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
            let _ = std::fs::remove_file(&ruta_estado);
            return false;
        }
    }
    // Espera reenviando: cada trozo del hijo sale tal cual por el
    // stdout/stderr del padre (flush por trozo: el MCP stdio no
    // puede esperar a un buffer) y entra en su cola acotada.
    let mut cola_stdout = Cola::default();
    let mut cola_stderr = Cola::default();
    let reenviar = |es_stdout: bool, trozo: &[u8],
                        cola_stdout: &mut Cola, cola_stderr: &mut Cola| {
        if es_stdout {
            cola_stdout.empujar(trozo);
            let _ = std::io::stdout().write_all(trozo);
            let _ = std::io::stdout().flush();
        } else {
            cola_stderr.empujar(trozo);
            let _ = std::io::stderr().write_all(trozo);
            let _ = std::io::stderr().flush();
        }
    };
    let estado = loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok((es_stdout, trozo)) => {
                if !trozo.is_empty() {
                    reenviar(es_stdout, &trozo, &mut cola_stdout, &mut cola_stderr);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // Tuberías cerradas con el hijo aún vivo (cerró sus
                // stdio): se espera sin quemar CPU.
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        match hijo.try_wait() {
            Ok(Some(e)) => break e,
            Ok(None) => {}
            Err(e) => {
                let _ = writeln!(std::io::stderr(), "Vigilante de crash: wait fallo ({e}).");
                std::process::exit(1);
            }
        }
    };
    // Drenaje final hasta el fin de tubería de AMBOS flujos: los
    // últimos bytes (una respuesta MCP, los marcadores de sonda)
    // pueden seguir en tránsito al morir el hijo y un timeout
    // corto los perdería (peces .143). Solo se corta si un nieto
    // retiene la tubería: 500 ms sin ningún trozo o 5 s absolutos.
    // El backlog está acotado por el canal sync, así que drenar
    // entero no puede tardar sin límite por volumen ya generado.
    let limite = Instant::now() + Duration::from_secs(5);
    let mut ultimo_trozo = Instant::now();
    let (mut eof_stdout, mut eof_stderr) = (false, false);
    while !(eof_stdout && eof_stderr) && Instant::now() < limite {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok((es_stdout, trozo)) => {
                ultimo_trozo = Instant::now();
                if trozo.is_empty() {
                    if es_stdout {
                        eof_stdout = true;
                    } else {
                        eof_stderr = true;
                    }
                } else {
                    reenviar(es_stdout, &trozo, &mut cola_stdout, &mut cola_stderr);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if ultimo_trozo.elapsed() > Duration::from_millis(500) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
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
        let hora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let informe = componer_informe(
            anormal.as_deref().unwrap_or("?"),
            pid_hijo,
            hora,
            leer_estado(&ruta_estado, pid_hijo).as_deref(),
            &cola_stdout,
            &cola_stderr,
        );
        escribir_informe(ruta_crash, &informe);
    }
    let _ = std::fs::remove_file(&ruta_estado);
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
    fn cola_acotada_guarda_la_cola_y_cuenta_el_total() {
        let mut cola = Cola::default();
        cola.empujar(&vec![b'a'; COLA_MAX]);
        cola.empujar(b"FINAL");
        assert_eq!(cola.total, (COLA_MAX + 5) as u64);
        assert_eq!(cola.bytes.len(), COLA_MAX);
        assert!(cola.texto_informe().0.ends_with("FINAL"));
        assert_eq!(cola.texto_informe().0.len(), COLA_INFORME);
        assert_eq!(cola.texto_informe().1, COLA_INFORME);
        // Binario inválido: lossy expandiría x3 sin el recorte
        // posterior; el texto sigue acotado a COLA_INFORME bytes.
        let mut binaria = Cola::default();
        binaria.empujar(&vec![0xff; 100_000]);
        assert!(binaria.texto_informe().0.len() <= COLA_INFORME);
        let informe = componer_informe("senal=9", 1, 1, None, &binaria, &binaria);
        assert!(informe.len() < 9000, "informe binario de {} bytes", informe.len());
    }

    #[test]
    fn informe_lleva_estado_y_colas_acotadas() {
        let mut stdout = Cola::default();
        stdout.empujar(b"salida exacta\n");
        let mut stderr = Cola::default();
        stderr.empujar(&vec![b'x'; 100_000]);
        let informe = componer_informe(
            "senal=9",
            4242,
            123,
            Some("pid=4242 escena=Sonda play=si frames=143 hora_unix=1"),
            &stdout,
            &stderr,
        );
        assert!(informe.contains("CRASH VIGILANTE: el proceso motor pid=4242"));
        assert!(informe.contains(
            "Ultimo estado conocido del hijo (latido): pid=4242 escena=Sonda play=si frames=143"
        ));
        assert!(informe.contains("Cola de stdout del hijo (ultimos 14 de 14 bytes):\nsalida exacta\n[fin cola stdout]"));
        assert!(informe.contains("Cola de stderr del hijo (ultimos 4096 de 100000 bytes):"));
        // Acotado de verdad: ni con 100 KB de stderr pasa de ~9 KB.
        assert!(informe.len() < 9000, "informe de {} bytes", informe.len());
        let sin_estado = componer_informe("senal=9", 1, 1, None, &Cola::default(), &Cola::default());
        assert!(sin_estado.contains("sin latido registrado"));
    }

    #[test]
    fn estado_valida_pid_exacto_al_inicio() {
        let ruta = std::env::temp_dir().join(format!(
            "glass_estado_test_{}.txt",
            std::process::id()
        ));
        std::fs::write(&ruta, "pid=777 escena=X play=no frames=1 hora_unix=1\n").unwrap();
        assert!(leer_estado(&ruta, 777).is_some());
        assert!(leer_estado(&ruta, 77).is_none());
        assert!(leer_estado(&ruta, 7777).is_none());
        std::fs::write(&ruta, "escena=pid=777 play=si\n").unwrap();
        assert!(leer_estado(&ruta, 777).is_none());
        // Truncada sin salto final, campos inyectados o de más: no.
        std::fs::write(&ruta, "pid=777 escena=X play=no frames=1").unwrap();
        assert!(leer_estado(&ruta, 777).is_none());
        std::fs::write(
            &ruta,
            "pid=777 escena=X play=si frames=143 hora_unix=1 play=no frames=2 hora_unix=3\n",
        )
        .unwrap();
        assert!(leer_estado(&ruta, 777).is_none());
        std::fs::write(&ruta, "pid=777 escena=X play=quizas frames=1 hora_unix=1\n").unwrap();
        assert!(leer_estado(&ruta, 777).is_none());
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn latido_sanea_escena_y_cadencia_uno_por_segundo() {
        let linea = linea_latido(9, "Mi Escena play=si frames=999", true, 3, 7);
        assert_eq!(
            linea,
            "pid=9 escena=Mi_Escena_play_si_frames_999 play=si frames=3 hora_unix=7\n"
        );
        assert!(toca_latido(u64::MAX, 0));
        assert!(!toca_latido(1000, 1500));
        assert!(toca_latido(1000, 2000));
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
