//! Garantía de pila para el manejador de crash en hilos que no son
//! el principal.
//!
//! El manejador de crash nativo (glass_app `logfile`) corre con
//! `SA_ONSTACK` en Unix y con la reserva de pila del hilo en
//! Windows. Ambas cosas son POR HILO: hasta la .139 solo el hilo
//! principal tenía altstack propia de 1 MiB / garantía de 64 KiB, y
//! en cualquier otro hilo la altstack era la pequeña que instala
//! std (medido: 8192 bytes), donde la cabecera del informe cabe
//! pero el backtrace de 32 marcos puede faultar al entrar y perder
//! el informe entero. En Windows un hilo ajeno no tenía reserva
//! ninguna y ni la cabecera estaba garantizada en stack overflow.
//!
//! [`preparar_hilo_actual`] se llama al nacer cada hilo propio del
//! motor (audio, MCP, watcher, importación, pools de rayon, hilos
//! scoped de parseo/bake) y deja la garantía puesta para toda la
//! vida del hilo. Los hilos ajenos que el motor no crea (CoreCLR,
//! driver Vulkan, callback de audio de cpal, notify) no se pueden
//! preparar desde aquí: en ellos lo garantizado sigue siendo solo
//! lo que su runtime deje, y así se declara en el informe de la
//! .140. `__fastfail` tampoco pasa por ningún manejador en
//! proceso (el kernel mata sin despachar a VEH/UEF): medido con la
//! sonda `GLASS_CRASH_TEST=fastfail` en CI, declarado, no tapado.

/// Tamaño de la altstack de un hilo secundario del motor. 256 KiB:
/// sobra para cabecera + backtrace de 32 marcos con símbolos (el
/// hilo principal usa 1 MiB porque esa altstack la comparte el
/// handler SIGSEGV de CoreCLR, que exige ese tamaño; un hilo
/// secundario no carga CoreCLR).
#[cfg(any(unix, test))]
pub const TAM_ALTSTACK_HILO: usize = 256 * 1024;

/// Reserva de pila Windows para el manejador de excepciones de un
/// hilo secundario, la misma que el hilo principal (cabecera +
/// WriteFile; el minidump se omite en overflow).
#[cfg(any(windows, test))]
pub const GARANTIA_PILA_HILO: u32 = 64 * 1024;

/// Deja puesta en el hilo actual la garantía de pila del manejador
/// de crash. Idempotente: si el hilo ya tiene una altstack de ese
/// tamaño o mayor (p. ej. el principal con su 1 MiB) no toca nada.
/// Devuelve `true` si la garantía quedó puesta o ya estaba.
///
/// Unix: altstack propia con `mmap` y página de guarda `PROT_NONE`
/// en la base (si el manejador desborda su altstack, faulta limpio
/// en la guarda en vez de corromper el heap, que es lo que pasaría
/// con un buffer de `alloc`). La memoria se libera al morir el
/// hilo vía destructor TLS: un hilo scoped repetido (parseo de
/// modelos, bake) no fuga 256 KiB por pasada.
///
/// Windows: `SetThreadStackGuarantee` de 64 KiB. Solo puede crecer;
/// si el hilo ya tenía una garantía mayor la llamada falla y eso
/// también es garantía cumplida, así que se comprueba la vigente
/// antes de avisar.
pub fn preparar_hilo_actual() -> bool {
    #[cfg(unix)]
    {
        preparar_unix()
    }
    #[cfg(windows)]
    {
        preparar_windows()
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Tamaño de la altstack vigente del hilo actual (Unix), o `None`
/// si no hay o la consulta falla. Para la sonda de CI y los tests:
/// discrimina la altstack propia (256 KiB) de la de std (8192).
#[cfg(unix)]
pub fn tamano_altstack_actual() -> Option<usize> {
    unsafe {
        let mut actual: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut actual) != 0
            || actual.ss_flags & libc::SS_DISABLE != 0
        {
            return None;
        }
        Some(actual.ss_size)
    }
}

#[cfg(unix)]
struct AltstackPropia {
    base: *mut libc::c_void,
    tamano_total: usize,
}

#[cfg(unix)]
impl Drop for AltstackPropia {
    fn drop(&mut self) {
        unsafe {
            // Desactivar antes de liberar: si una señal fatal llega
            // entre el munmap y la muerte del hilo, el kernel no
            // debe despachar el manejador sobre memoria liberada.
            // Solo se desactiva si la vigente sigue siendo la
            // nuestra; si otro runtime la sustituyó, es suya.
            let mut actual: libc::stack_t = std::mem::zeroed();
            if libc::sigaltstack(std::ptr::null(), &mut actual) == 0
                && std::ptr::eq(actual.ss_sp, self.base.add(pagina()))
            {
                let desactivar = libc::stack_t {
                    ss_sp: std::ptr::null_mut(),
                    ss_flags: libc::SS_DISABLE,
                    ss_size: 0,
                };
                libc::sigaltstack(&desactivar, std::ptr::null_mut());
            }
            libc::munmap(self.base, self.tamano_total);
        }
    }
}

#[cfg(unix)]
fn pagina() -> usize {
    unsafe { libc::sysconf(libc::_SC_PAGESIZE).max(4096) as usize }
}

#[cfg(unix)]
thread_local! {
    static ALTSTACK_PROPIA: std::cell::RefCell<Option<AltstackPropia>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(unix)]
fn preparar_unix() -> bool {
    if let Some(tamano) = tamano_altstack_actual() {
        if tamano >= TAM_ALTSTACK_HILO {
            return true;
        }
    }
    let guarda = pagina();
    let total = TAM_ALTSTACK_HILO + guarda;
    unsafe {
        let base = libc::mmap(
            std::ptr::null_mut(),
            total,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if base == libc::MAP_FAILED {
            log::warn!(
                "Sin memoria para la altstack de crash del hilo; un stack overflow en él puede no dejar informe"
            );
            return false;
        }
        // Página de guarda en la base: la pila crece hacia abajo,
        // desbordar la altstack toca la guarda y faulta limpio.
        if libc::mprotect(base, guarda, libc::PROT_NONE) != 0 {
            log::warn!("mprotect de la guarda de altstack falló; se sigue sin guarda");
        }
        let ss = libc::stack_t {
            ss_sp: base.add(guarda),
            ss_flags: 0,
            ss_size: TAM_ALTSTACK_HILO,
        };
        if libc::sigaltstack(&ss, std::ptr::null_mut()) != 0 {
            log::warn!(
                "sigaltstack de crash del hilo falló; un stack overflow en él puede no dejar informe"
            );
            libc::munmap(base, total);
            return false;
        }
        // El destructor TLS libera al morir el hilo. Si el TLS ya
        // está en destrucción (llamada tardía), try_with falla y la
        // altstack queda fugada a propósito: mejor fuga que liberar
        // la pila donde correría el manejador.
        let _ = ALTSTACK_PROPIA.try_with(|celda| {
            *celda.borrow_mut() = Some(AltstackPropia {
                base,
                tamano_total: total,
            });
        });
        true
    }
}

#[cfg(windows)]
fn preparar_windows() -> bool {
    use windows_sys::Win32::System::Threading::SetThreadStackGuarantee;
    unsafe {
        let mut garantia: u32 = GARANTIA_PILA_HILO;
        if SetThreadStackGuarantee(&mut garantia) != 0 {
            return true;
        }
        // La garantía solo puede crecer: si ya había una mayor, la
        // llamada falla pero la garantía está cumplida. Consultar
        // la vigente pasando 0 (devuelve la actual en la variable
        // aunque la llamada «falle») antes de darlo por perdido.
        let mut vigente: u32 = 0;
        SetThreadStackGuarantee(&mut vigente);
        if vigente >= GARANTIA_PILA_HILO {
            return true;
        }
        log::warn!(
            "SetThreadStackGuarantee del hilo falló; un stack overflow en él puede no dejar informe"
        );
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constantes_de_garantia() {
        // 256 KiB de altstack secundaria y 64 KiB de garantía
        // Windows: si bajan, el backtrace/cabecera dejan de caber
        // con la pila normal agotada.
        assert_eq!(TAM_ALTSTACK_HILO, 256 * 1024);
        assert_eq!(GARANTIA_PILA_HILO, 64 * 1024);
    }

    #[cfg(unix)]
    #[test]
    fn hilo_secundario_queda_con_altstack_amplia() {
        // La de std mide 8192: preparar debe dejar >= 256 KiB, y
        // repetir la llamada no debe sustituirla ni fallar.
        let tamano = std::thread::spawn(|| {
            assert!(preparar_hilo_actual());
            let primero = tamano_altstack_actual().expect("altstack tras preparar");
            assert!(preparar_hilo_actual());
            let segundo = tamano_altstack_actual().expect("altstack tras repetir");
            assert_eq!(primero, segundo);
            primero
        })
        .join()
        .unwrap();
        assert!(tamano >= TAM_ALTSTACK_HILO, "altstack de {tamano} bytes");
    }

    #[cfg(unix)]
    #[test]
    fn hilos_scoped_repetidos_no_fugan_ni_faultan() {
        // El destructor TLS libera la altstack al morir cada hilo:
        // 64 hilos seguidos preparando y muriendo sin crash ni
        // acumulación visible (si el Drop liberara mal, munmap de
        // memoria ajena o doble liberación tumbarían el proceso).
        for _ in 0..64 {
            std::thread::spawn(|| {
                assert!(preparar_hilo_actual());
            })
            .join()
            .unwrap();
        }
    }
}
