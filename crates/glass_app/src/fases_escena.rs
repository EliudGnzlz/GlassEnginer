//! Log y watchdog por fase de descarga/carga de escena.
//!
//! Frente .142: el cambio de escena se congelaba 90-152 s con
//! silencio total de log y había que matar el proceso sin saber en
//! qué fase estaba (descarga de scripts, compilación, física,
//! modelos, lightmaps…). Unity nombra sus fases de carga
//! (UnloadScene, LoadScene, Awake…) en el profiler; aquí cada fase
//! de la transición se anuncia al entrar, se cronometra al salir
//! (`[Escena] fase 'x': N ms`) y un hilo vigilante nombra la fase
//! que lleva demasiado tiempo abierta, repitiendo el aviso mientras
//! siga colgada. Así un cuelgue deja de ser silencio: el último
//! aviso dice exactamente dónde está parado el hilo principal.
//!
//! Uso: `let _fase = fases_escena::fase("descarga:destroy-scripts");`
//! La guardia restaura la fase anterior al salir (pila), así que las
//! subfases anidadas se nombran solas sin pasar contexto por firmas.
//! El umbral del aviso es `GLASS_ESCENA_FASE_TIMEOUT_MS` (defecto
//! 10 s: por encima de cualquier fase sana en corpus grande y muy
//! por debajo de los 90 s del informe).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Fase abierta en el hilo principal (la más interna de la pila).
struct FaseAbierta {
    nombre: String,
    desde: Instant,
    /// Último aviso del vigilante para ESTA apertura (no repetir
    /// cada sondeo: un aviso por umbral cumplido).
    ultimo_aviso: Option<Instant>,
}

fn estado() -> &'static Mutex<Vec<FaseAbierta>> {
    static ESTADO: OnceLock<Mutex<Vec<FaseAbierta>>> = OnceLock::new();
    ESTADO.get_or_init(|| Mutex::new(Vec::new()))
}

fn umbral() -> Duration {
    static UMBRAL: OnceLock<Duration> = OnceLock::new();
    *UMBRAL.get_or_init(|| {
        std::env::var("GLASS_ESCENA_FASE_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|ms| *ms >= 100)
            .map(Duration::from_millis)
            .unwrap_or(Duration::from_secs(10))
    })
}

/// Arranca el hilo vigilante una sola vez por proceso. Sondea la
/// pila cada 250 ms; si la fase interna lleva más del umbral, la
/// nombra con su tiempo y repite cada umbral mientras siga abierta.
/// Sin fases abiertas no loguea nada.
fn asegurar_vigilante() {
    static ARRANCADO: AtomicBool = AtomicBool::new(false);
    if ARRANCADO.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("vigilante-fases-escena".into())
        .spawn(|| {
            glass_core::hilo_crash::preparar_hilo_actual();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let aviso = {
                    let Ok(mut pila) = estado().lock() else {
                        continue;
                    };
                    aviso_si_colgada(&mut pila, Instant::now(), umbral())
                };
                if let Some((nombre, ms)) = aviso {
                    log::error!(
                        "[Escena] fase '{nombre}' sigue abierta tras {ms:.0} ms (timeout de fase {} ms): el cambio de escena está parado AHÍ, no en otra fase.",
                        umbral().as_millis()
                    );
                }
            }
        });
}

/// Decisión pura del vigilante: si la fase interna supera el umbral
/// y no se avisó dentro del último umbral, devuelve (nombre, ms) y
/// marca el aviso. Separada del hilo para poder probarla.
fn aviso_si_colgada(
    pila: &mut [FaseAbierta],
    ahora: Instant,
    umbral: Duration,
) -> Option<(String, f64)> {
    let interna = pila.last_mut()?;
    let abierta = ahora.duration_since(interna.desde);
    if abierta < umbral {
        return None;
    }
    if let Some(ultimo) = interna.ultimo_aviso {
        if ahora.duration_since(ultimo) < umbral {
            return None;
        }
    }
    interna.ultimo_aviso = Some(ahora);
    Some((interna.nombre.clone(), abierta.as_secs_f64() * 1000.0))
}

/// Guardia de fase: al crearla anuncia la fase y la apila; al
/// soltarla loguea su duración en ms y desapila. Si las guardias se
/// sueltan fuera de orden (no debería: son locales), se retira la
/// entrada con ese nombre más reciente en vez de corromper la pila.
pub struct GuardiaFase {
    nombre: String,
    desde: Instant,
}

pub fn fase(nombre: impl Into<String>) -> GuardiaFase {
    asegurar_vigilante();
    let nombre = nombre.into();
    log::info!("[Escena] fase '{nombre}'…");
    if let Ok(mut pila) = estado().lock() {
        pila.push(FaseAbierta {
            nombre: nombre.clone(),
            desde: Instant::now(),
            ultimo_aviso: None,
        });
    }
    GuardiaFase {
        nombre,
        desde: Instant::now(),
    }
}

/// Nombre de la fase interna abierta, si hay alguna (para informes
/// de crash/estado y tests).
#[allow(dead_code)]
pub fn fase_actual() -> Option<String> {
    estado()
        .lock()
        .ok()
        .and_then(|pila| pila.last().map(|f| f.nombre.clone()))
}

impl Drop for GuardiaFase {
    fn drop(&mut self) {
        let ms = self.desde.elapsed().as_secs_f64() * 1000.0;
        if let Ok(mut pila) = estado().lock() {
            if let Some(pos) = pila.iter().rposition(|f| f.nombre == self.nombre) {
                pila.remove(pos);
            }
        }
        log::info!("[Escena] fase '{}': {ms:.1} ms", self.nombre);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pila_anidada_nombra_la_interna_y_restaura() {
        // La pila es global al proceso: este test puede correr en
        // paralelo con otros que abran fases; se comprueba sobre
        // nombres únicos y se limpia al salir.
        let externa = fase("test-externa-escena");
        assert_eq!(fase_actual().as_deref(), Some("test-externa-escena"));
        {
            let _interna = fase("test-interna-escena");
            assert_eq!(fase_actual().as_deref(), Some("test-interna-escena"));
        }
        assert_eq!(fase_actual().as_deref(), Some("test-externa-escena"));
        drop(externa);
        assert_ne!(fase_actual().as_deref(), Some("test-externa-escena"));
    }

    #[test]
    fn vigilante_nombra_la_fase_colgada_una_vez_por_umbral() {
        let umbral = Duration::from_millis(100);
        let t0 = Instant::now();
        let mut pila = vec![FaseAbierta {
            nombre: "carga:modelos".into(),
            desde: t0,
            ultimo_aviso: None,
        }];
        // Antes del umbral: silencio.
        assert!(aviso_si_colgada(&mut pila, t0 + Duration::from_millis(50), umbral).is_none());
        // Pasado el umbral: nombra la fase con su tiempo.
        let (nombre, ms) =
            aviso_si_colgada(&mut pila, t0 + Duration::from_millis(150), umbral).unwrap();
        assert_eq!(nombre, "carga:modelos");
        assert!(ms >= 150.0);
        // Sin repetir dentro del mismo umbral…
        assert!(aviso_si_colgada(&mut pila, t0 + Duration::from_millis(200), umbral).is_none());
        // …y repite si sigue colgada otro umbral más.
        assert!(aviso_si_colgada(&mut pila, t0 + Duration::from_millis(260), umbral).is_some());
        // Sin fases abiertas no hay aviso.
        assert!(aviso_si_colgada(&mut [], t0, umbral).is_none());
    }
}
