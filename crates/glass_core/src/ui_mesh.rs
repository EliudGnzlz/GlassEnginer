//! Mallas UI personalizadas subidas desde C# (Graphic.OnPopulateMesh).
//!
//! Almacén global por entidad: el puente de scripting escribe y
//! el pase UI del editor/juego lee para pintar. Capacidad general
//! del motor: cualquier Graphic personalizado pinta de verdad.

use std::collections::HashMap;
use std::sync::Mutex;

/// Vértice de malla UI: posición en píxeles locales del
/// RectTransform, color por vértice y UV.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiMeshVertex {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub u: f32,
    pub v: f32,
}

/// Malla UI personalizada de una entidad.
#[derive(Debug, Clone, PartialEq)]
pub struct UiCustomMesh {
    pub vertices: Vec<UiMeshVertex>,
    pub indices: Vec<u32>,
    pub texture_name: String,
}

/// Límites declarados por entidad.
pub const MAX_UI_MESH_VERTICES: usize = 65_536;
pub const MAX_UI_MESH_INDICES: usize = 196_608;

static MALLAS: Mutex<Option<HashMap<u64, UiCustomMesh>>> = Mutex::new(None);

fn con_mallas<R>(f: impl FnOnce(&mut HashMap<u64, UiCustomMesh>) -> R) -> R {
    let mut guard = MALLAS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

/// Sube (o sustituye) la malla UI de una entidad. Rechaza entera
/// la subida si supera los límites o un índice sale de rango:
/// nunca trunca en silencio.
pub fn set_custom_mesh(entity_id: u64, mesh: UiCustomMesh) -> bool {
    if mesh.vertices.len() > MAX_UI_MESH_VERTICES
        || mesh.indices.len() > MAX_UI_MESH_INDICES
        || mesh
            .indices
            .iter()
            .any(|&i| (i as usize) >= mesh.vertices.len())
    {
        return false;
    }
    con_mallas(|m| {
        m.insert(entity_id, mesh);
    });
    true
}

/// Libera la malla UI de una entidad.
pub fn clear_custom_mesh(entity_id: u64) -> bool {
    con_mallas(|m| m.remove(&entity_id).is_some())
}

/// Lee la malla UI de una entidad, si hay.
pub fn custom_mesh(entity_id: u64) -> Option<UiCustomMesh> {
    con_mallas(|m| m.get(&entity_id).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertice() -> UiMeshVertex {
        UiMeshVertex {
            x: 0.0,
            y: 0.0,
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
            u: 0.0,
            v: 0.0,
        }
    }

    #[test]
    fn subir_leer_y_limpiar() {
        let mesh = UiCustomMesh {
            vertices: vec![vertice(), vertice(), vertice()],
            indices: vec![0, 1, 2],
            texture_name: String::new(),
        };
        assert!(set_custom_mesh(9_001, mesh));
        assert_eq!(custom_mesh(9_001).map(|m| m.indices.len()), Some(3));
        assert!(clear_custom_mesh(9_001));
        assert!(custom_mesh(9_001).is_none());
    }

    #[test]
    fn indice_fuera_de_rango_rechaza_entera() {
        let mesh = UiCustomMesh {
            vertices: vec![vertice()],
            indices: vec![0, 1, 5],
            texture_name: String::new(),
        };
        assert!(!set_custom_mesh(9_002, mesh));
        assert!(custom_mesh(9_002).is_none());
    }
}
