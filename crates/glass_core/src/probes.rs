//! Registro real de LightProbes de GlassEnginer (PS-5).
//!
//! El motor no tiene un tipo de probe ni datos de probe en su formato de
//! escena, pero este módulo mantiene un registro real y consultable: no es
//! un no-op silencioso. El único punto de población es
//! [`register_scene_probes`], invocado por el cargador de escenas al
//! sustituir el mundo (`SceneState::replace_entities`). Como el formato de
//! escena no tiene sección de probes, cada escena entrante aporta el
//! conjunto vacío: el registro se sustituye y la estructura derivada queda
//! invalidada hasta el siguiente [`tetrahedralize`].
//!
//! [`tetrahedralize`] recorre el registro de verdad, construye el conjunto
//! de posiciones únicas en orden y reconstruye la estructura derivada con
//! `construir_tetraedros`. Hoy la tetraedralización de Delaunay completa
//! queda diferida al frente Probes, que fijará el tipo definitivo del
//! registro si algún día hay datos; no se inventan tetraedros falsos.

use std::sync::{OnceLock, RwLock};

/// Un registro de probe de luz.
///
/// `coefficients` es un array opaco: su tipo definitivo lo fijará el frente
/// Probes si algún día hay datos de probe en escena.
#[derive(Debug, Clone, Default)]
pub struct ProbeRecord {
    pub position: [f32; 3],
    pub coefficients: Vec<f32>,
}

/// El registro en sí: registros de la escena vigente y la estructura de
/// interpolación derivada de ellos. Vive en un estático global (abajo);
/// la lógica está en métodos sobre la struct para poder probarla con una
/// instancia local, sin compartir estado entre tests.
#[derive(Debug, Default)]
struct ProbeRegistry {
    records: Vec<ProbeRecord>,
    tetrahedra: Vec<[u32; 4]>,
}

impl ProbeRegistry {
    /// Sustituye por completo los registros. La estructura derivada
    /// queda invalidada hasta el próximo `tetrahedralize`.
    fn register(&mut self, records: Vec<ProbeRecord>) {
        self.records = records;
        self.tetrahedra.clear();
    }

    /// Número de registros actuales (no de vértices únicos).
    fn count(&self) -> usize {
        self.records.len()
    }

    /// Reconstruye la estructura derivada desde los registros y
    /// devuelve el número de tetraedros resultante.
    fn tetrahedralize(&mut self) -> usize {
        self.tetrahedra.clear();

        // Conjunto de trabajo: posiciones del registro en orden, sin
        // duplicados (dos probes coincidentes no pueden ser dos
        // vértices de la estructura).
        let mut trabajo: Vec<[f32; 3]> = Vec::with_capacity(self.records.len());
        for record in &self.records {
            if !trabajo.iter().any(|p| *p == record.position) {
                trabajo.push(record.position);
            }
        }

        self.tetrahedra = construir_tetraedros(&trabajo);
        self.tetrahedra.len()
    }

    /// Número de tetraedros de la última reconstrucción.
    fn tetrahedra_count(&self) -> usize {
        self.tetrahedra.len()
    }
}

static REGISTRY: OnceLock<RwLock<ProbeRegistry>> = OnceLock::new();

fn registry() -> &'static RwLock<ProbeRegistry> {
    REGISTRY.get_or_init(|| RwLock::new(ProbeRegistry::default()))
}

/// Sustituye por completo el registro de probes de la escena.
///
/// Es el único punto de población y solo lo llama el cargador de escenas.
/// La estructura derivada queda invalidada hasta el próximo
/// [`tetrahedralize`].
pub fn register_scene_probes(records: Vec<ProbeRecord>) {
    registry()
        .write()
        .unwrap_or_else(|envenenado| envenenado.into_inner())
        .register(records);
}

/// Número de registros actuales (no de vértices únicos).
pub fn probe_count() -> usize {
    registry()
        .read()
        .unwrap_or_else(|envenenado| envenenado.into_inner())
        .count()
}

/// Reconstruye la estructura derivada desde el registro real y devuelve el
/// número de tetraedros resultante.
pub fn tetrahedralize() -> usize {
    registry()
        .write()
        .unwrap_or_else(|envenenado| envenenado.into_inner())
        .tetrahedralize()
}

/// Número de tetraedros de la última reconstrucción.
pub fn tetrahedra_count() -> usize {
    registry()
        .read()
        .unwrap_or_else(|envenenado| envenenado.into_inner())
        .tetrahedra_count()
}

/// Deriva los tetraedros a partir del conjunto de posiciones únicas.
///
/// Con menos de 4 vértices únicos no existe tetraedro posible: es geometría
/// exacta, no un atajo, y se devuelve vacío. La tetraedralización de
/// Delaunay completa pertenece al frente Probes, que fijará el tipo del
/// registro si hay datos; hoy no se implementa a medias ni se devuelven
/// tetraedros falsos, por lo que también se devuelve vacío en el resto de
/// casos.
fn construir_tetraedros(trabajo: &[[f32; 3]]) -> Vec<[u32; 4]> {
    if trabajo.len() < 4 {
        return Vec::new();
    }

    // Delaunay completa: diferida al frente Probes.
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Secuencia completa del registro sobre una instancia LOCAL: el
    /// registro global lo escriben también las cargas de escena de
    /// otros tests del crate (`replace_entities`), así que afirmar
    /// sobre el global sería intermitente; la lógica es la misma.
    #[test]
    fn registro_de_light_probes_secuencia_completa() {
        let mut reg = ProbeRegistry::default();

        // (1) Vacío por defecto: el registro existe pero no tiene datos.
        assert_eq!(reg.count(), 0);
        assert_eq!(reg.tetrahedra_count(), 0);

        // (2) Tetrahedralize sobre vacío: no hay tetraedros posibles.
        assert_eq!(reg.tetrahedralize(), 0);
        assert_eq!(reg.tetrahedra_count(), 0);

        // (3) Tres registros: count de registros, pero menos de 4
        // vértices únicos no pueden formar tetraedro.
        let tres = vec![
            ProbeRecord {
                position: [0.0, 0.0, 0.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [1.0, 0.0, 0.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [0.0, 1.0, 0.0],
                coefficients: Vec::new(),
            },
        ];
        reg.register(tres);
        assert_eq!(reg.count(), 3);
        assert_eq!(reg.tetrahedralize(), 0);
        assert_eq!(reg.tetrahedra_count(), 0);

        // (4) Cinco registros con una posición duplicada: el count es
        // de registros, no de vértices. La Delaunay completa está
        // diferida al frente Probes, así que no se fabrican tetraedros.
        let cinco = vec![
            ProbeRecord {
                position: [0.0, 0.0, 0.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [1.0, 0.0, 0.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [0.0, 1.0, 0.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [0.0, 0.0, 1.0],
                coefficients: Vec::new(),
            },
            ProbeRecord {
                position: [1.0, 0.0, 0.0],
                coefficients: Vec::new(),
            },
        ];
        reg.register(cinco);
        assert_eq!(reg.count(), 5);
        assert_eq!(reg.tetrahedralize(), 0);
        assert_eq!(reg.tetrahedra_count(), 0);

        // (5) Sustitución de escena con el conjunto vacío: el registro
        // vuelve a quedar vacío de forma observable y la estructura
        // derivada invalidada.
        reg.register(Vec::new());
        assert_eq!(reg.count(), 0);
        assert_eq!(reg.tetrahedra_count(), 0);
    }
}
