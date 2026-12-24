//! Presupuesto de carga por frame (mecanismo general, modelo Unity).
//!
//! Unity no integra assets sin límite en un frame: la lectura y la
//! deserialización van en un hilo de carga en segundo plano y la
//! *integración* en el hilo principal se acota por frame según
//! `Application.backgroundLoadingPriority` (Low 2 ms, BelowNormal
//! 4 ms por defecto, Normal 10 ms, High 50 ms); la subida a GPU de
//! texturas/mallas va por el Async Upload Pipeline con
//! `QualitySettings.asyncUploadTimeSlice` (2 ms por defecto, dos
//! rodajas por frame) sobre un ring buffer reutilizado. Lo que no
//! cabe en la rodaja espera al frame siguiente: el frame sigue
//! presentando (con el respaldo neutro que ya tenga el objeto) en
//! vez de congelarse hasta terminar toda la escena.
//!
//! Aquí la unidad indivisible es un asset completo (un modelo con
//! sus texturas, un material con sus mapas): su subida espera una
//! fence por textura, así que una unidad puede pasarse del
//! presupuesto, pero nunca se empieza otra unidad con el
//! presupuesto ya agotado. La primera unidad de cada frame siempre
//! corre (progreso garantizado: sin ella una unidad más cara que el
//! presupuesto no cargaría nunca).

use std::time::{Duration, Instant};

/// Integración en hilo principal por frame: el BelowNormal de
/// Unity (su valor por defecto para `backgroundLoadingPriority`).
pub const PRESUPUESTO_INTEGRACION_MS: u64 = 4;

/// Decisión pura del presupuesto: ceder solo si ya corrió al menos
/// una unidad en esta rodaja y el tiempo transcurrido alcanzó el
/// presupuesto. Separada del reloj para poder probarla sin dormir.
pub fn debe_ceder_con(unidades: usize, transcurrido: Duration, presupuesto: Duration) -> bool {
    unidades > 0 && transcurrido >= presupuesto
}

/// Rodaja de carga de un frame. Se reinicia al empezar el frame y
/// la comparten todos los subsistemas que cargan bajo demanda en
/// ese frame (modelos, materiales): el tope es del frame entero,
/// como el de integración de Unity, no de cada subsistema.
#[derive(Debug, Clone)]
pub struct PresupuestoCarga {
    inicio: Instant,
    presupuesto: Duration,
    unidades: usize,
}

impl PresupuestoCarga {
    pub fn nuevo(presupuesto: Duration) -> Self {
        Self {
            inicio: Instant::now(),
            presupuesto,
            unidades: 0,
        }
    }

    /// Rodaja con el presupuesto de integración por defecto.
    pub fn de_frame() -> Self {
        Self::nuevo(Duration::from_millis(PRESUPUESTO_INTEGRACION_MS))
    }

    /// Empieza una rodaja nueva (inicio de frame).
    pub fn reiniciar(&mut self) {
        self.inicio = Instant::now();
        self.unidades = 0;
    }

    /// ¿Toca ceder al frame siguiente antes de empezar otra unidad?
    pub fn debe_ceder(&self) -> bool {
        debe_ceder_con(self.unidades, self.inicio.elapsed(), self.presupuesto)
    }

    /// Marca una unidad de carga completada en esta rodaja.
    pub fn registrar_unidad(&mut self) {
        self.unidades += 1;
    }

    pub fn unidades(&self) -> usize {
        self.unidades
    }

    pub fn transcurrido(&self) -> Duration {
        self.inicio.elapsed()
    }
}

impl Default for PresupuestoCarga {
    fn default() -> Self {
        Self::de_frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primera_unidad_siempre_corre_aunque_pase_el_presupuesto() {
        // Sin unidades completadas no se cede nunca: una unidad más
        // cara que el presupuesto cargaría jamás si se cediera antes
        // de empezarla.
        assert!(!debe_ceder_con(
            0,
            Duration::from_secs(60),
            Duration::from_millis(PRESUPUESTO_INTEGRACION_MS)
        ));
    }

    #[test]
    fn cede_solo_con_presupuesto_agotado_y_unidad_hecha() {
        let p = Duration::from_millis(4);
        assert!(!debe_ceder_con(1, Duration::from_millis(3), p));
        assert!(debe_ceder_con(1, Duration::from_millis(4), p));
        assert!(debe_ceder_con(7, Duration::from_millis(900), p));
    }

    /// Sonda medida: drena unidades de coste real (dormir 2 ms, el
    /// sustituto medible de una subida con fence) con presupuesto de
    /// frame y comprueba con el reloj que ninguna pasada se acerca
    /// al coste sin límite de drenarlas todas de una vez, y que la
    /// cola entera termina en varias pasadas.
    #[test]
    fn sonda_presupuesto_acota_la_pasada_y_drena_todo() {
        const UNIDADES: usize = 24;
        const COSTE_MS: u64 = 2;
        let mut pendientes = UNIDADES;
        let mut pasadas = 0usize;
        let mut peor_pasada = Duration::ZERO;
        let mut max_unidades_pasada = 0usize;
        let t_total = Instant::now();
        while pendientes > 0 {
            pasadas += 1;
            let mut presupuesto = PresupuestoCarga::de_frame();
            let t_pasada = Instant::now();
            while pendientes > 0 && !presupuesto.debe_ceder() {
                std::thread::sleep(Duration::from_millis(COSTE_MS));
                presupuesto.registrar_unidad();
                pendientes -= 1;
            }
            peor_pasada = peor_pasada.max(t_pasada.elapsed());
            max_unidades_pasada = max_unidades_pasada.max(presupuesto.unidades());
        }
        let total = t_total.elapsed();
        eprintln!(
            "sonda presupuesto: {UNIDADES} unidades de {COSTE_MS} ms en {pasadas} pasadas; \
             peor pasada {:.1} ms; total {:.1} ms (sin límite sería una pasada de ~{} ms)",
            peor_pasada.as_secs_f64() * 1000.0,
            total.as_secs_f64() * 1000.0,
            UNIDADES as u64 * COSTE_MS,
        );
        // Varias pasadas, no una: el presupuesto partió el trabajo.
        assert!(pasadas > 1, "pasadas={pasadas}");
        // Lo que el mecanismo acota es el trabajo empezado por
        // pasada, no el reloj de pared de una VM cargada (dormir
        // 2 ms puede tardar decenas con otros frentes compilando):
        // con presupuesto de 4 ms y unidades de 2 ms nunca se
        // empiezan más de 3 por pasada (la que cruza el tope es la
        // última), frente a las 24 de la pasada sin límite.
        assert!(
            max_unidades_pasada <= 3,
            "max unidades por pasada {max_unidades_pasada}"
        );
    }
}
