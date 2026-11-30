//! Valores globales con nombre de los grafos de shader (R6-A).
//!
//! Layout std140 del UBO `GraphGlobals` (set 1, binding 0), 67 vec4 = 1072 bytes:
//!   vec4 0      interaction_point   (motor; reservado "InteractionPoint")
//!   vec4 1      interaction_shape   (motor; reservado "InteractionShape")
//!   vec4 2      engine_time         (motor; reservado "Time", segundos en .x)
//!   vec4 3..66  user_globals[64]    (usuario; ranura = FNV-1a(nombre) % 64)
//! Un global de usuario sin publicar lee CERO. float→.x, vec3→.xyz (w=0),
//! vec4/color→vec4 completo (RGBA crudo). Las texturas aún no tienen amarre
//! (R6-A2): publicarlas devuelve `GlobalError::TextureNotBound`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::shader_graph::INTERACTION_GLOBALS_INACTIVE;

/// Ranuras vec4 de usuario.
pub const USER_GLOBAL_SLOTS: usize = 64;
/// vec4 del motor antes de las ranuras de usuario.
pub const ENGINE_GLOBAL_VEC4S: usize = 3;
/// Floats totales del bloque.
pub const GRAPH_GLOBALS_FLOATS: usize = (ENGINE_GLOBAL_VEC4S + USER_GLOBAL_SLOTS) * 4;
/// Tamaño en bytes del UBO (crear el buffer y el rango del descriptor con esto).
pub const GRAPH_GLOBALS_UBO_SIZE: usize = GRAPH_GLOBALS_FLOATS * std::mem::size_of::<f32>();
/// Índice float de `engine_time.x`.
pub const ENGINE_TIME_FLOAT_INDEX: usize = 8;
/// Longitud máxima de un nombre de global.
pub const MAX_GLOBAL_NAME_LEN: usize = 64;

/// Espejo CPU del UBO completo.
pub type GraphGlobalsBlock = [f32; GRAPH_GLOBALS_FLOATS];

/// Nombres reservados por el motor. ÚNICA lista en todo el código (C# no la duplica).
pub const RESERVED_GLOBAL_NAMES: [&str; 3] = ["Time", "InteractionPoint", "InteractionShape"];

/// Códigos de estado devueltos por la FFI (C# los traduce a mensajes).
pub const GLOBAL_STATUS_OK: i32 = 0;
pub const GLOBAL_STATUS_RESERVED: i32 = 1;
pub const GLOBAL_STATUS_INVALID_NAME: i32 = 2;
pub const GLOBAL_STATUS_NON_FINITE: i32 = 3;
pub const GLOBAL_STATUS_SLOT_COLLISION: i32 = 4;
pub const GLOBAL_STATUS_TEXTURE_NOT_BOUND: i32 = 5;

/// Tipo declarado de un global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlobalType {
    Float,
    Vec3,
    Vec4,
    Color,
    Texture,
}

/// Declaración de un global en un grafo (blackboard de globales, R6-B).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalDecl {
    pub name: String,
    pub ty: GlobalType,
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum GlobalError {
    #[error("'{0}' es un global reservado del motor y no se puede escribir desde scripts")]
    Reserved(String),
    #[error("nombre de global inválido: '{0}' (1..=64 caracteres ASCII, letra o '_' y luego letras, dígitos o '_')")]
    InvalidName(String),
    #[error("el global '{0}' recibió un valor no finito; escritura descartada")]
    NonFinite(String),
    #[error("el global '{name}' colisiona en la ranura {slot} con '{owner}'; renombra uno de los dos")]
    SlotCollision { name: String, owner: String, slot: usize },
    #[error("el global de textura '{0}' no tiene amarre en esta versión (R6-A2)")]
    TextureNotBound(String),
}

impl GlobalError {
    pub fn status_code(&self) -> i32 {
        match self {
            GlobalError::Reserved(_) => GLOBAL_STATUS_RESERVED,
            GlobalError::InvalidName(_) => GLOBAL_STATUS_INVALID_NAME,
            GlobalError::NonFinite(_) => GLOBAL_STATUS_NON_FINITE,
            GlobalError::SlotCollision { .. } => GLOBAL_STATUS_SLOT_COLLISION,
            GlobalError::TextureNotBound(_) => GLOBAL_STATUS_TEXTURE_NOT_BOUND,
        }
    }
}

/// ¿Es un nombre reservado del motor? (comparación exacta).
pub fn is_reserved_global(name: &str) -> bool {
    RESERVED_GLOBAL_NAMES.contains(&name)
}

/// ¿Es sintácticamente válido como nombre de global?
pub fn is_valid_global_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_GLOBAL_NAME_LEN {
        return false;
    }
    let first_ok = bytes[0].is_ascii_alphabetic() || bytes[0] == b'_';
    first_ok && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// Valida un nombre de global de USUARIO (válido y no reservado).
pub fn validate_user_global_name(name: &str) -> Result<(), GlobalError> {
    if !is_valid_global_name(name) {
        return Err(GlobalError::InvalidName(name.to_string()));
    }
    if is_reserved_global(name) {
        return Err(GlobalError::Reserved(name.to_string()));
    }
    Ok(())
}

/// Ranura estable de un global de usuario: FNV-1a 32 bits módulo 64.
pub fn global_slot(name: &str) -> usize {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    (h as usize) % USER_GLOBAL_SLOTS
}

/// Bloque inicial: interacción inactiva, tiempo 0, ranuras de usuario a cero.
pub const fn initial_graph_globals_block() -> GraphGlobalsBlock {
    let mut block = [0.0f32; GRAPH_GLOBALS_FLOATS];
    let mut i = 0;
    while i < 8 {
        block[i] = INTERACTION_GLOBALS_INACTIVE[i];
        i += 1;
    }
    block
}

#[derive(Debug, Clone)]
struct SlotOwner {
    slot: usize,
    name: String,
    ty: GlobalType,
}

/// Registro de globales: estado CPU del UBO + dueño de cada ranura de usuario.
#[derive(Debug, Clone)]
pub struct GlobalRegistry {
    block: GraphGlobalsBlock,
    owners: Vec<SlotOwner>,
}

impl Default for GlobalRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalRegistry {
    pub const fn new() -> Self {
        Self { block: initial_graph_globals_block(), owners: Vec::new() }
    }

    fn claim(&mut self, name: &str, ty: GlobalType) -> Result<usize, GlobalError> {
        validate_user_global_name(name)?;
        let slot = global_slot(name);
        if let Some(owner) = self.owners.iter_mut().find(|o| o.slot == slot) {
            if owner.name != name {
                return Err(GlobalError::SlotCollision {
                    name: name.to_string(),
                    owner: owner.name.clone(),
                    slot,
                });
            }
            owner.ty = ty;
        } else {
            self.owners.push(SlotOwner { slot, name: name.to_string(), ty });
        }
        Ok(slot)
    }

    fn write_slot(&mut self, slot: usize, v: [f32; 4]) {
        let base = (ENGINE_GLOBAL_VEC4S + slot) * 4;
        self.block[base..base + 4].copy_from_slice(&v);
    }

    fn set_value(&mut self, name: &str, ty: GlobalType, v: [f32; 4]) -> Result<(), GlobalError> {
        validate_user_global_name(name)?;
        if !v.iter().all(|c| c.is_finite()) {
            return Err(GlobalError::NonFinite(name.to_string()));
        }
        let slot = self.claim(name, ty)?;
        self.write_slot(slot, v);
        Ok(())
    }

    pub fn set_float(&mut self, name: &str, value: f32) -> Result<(), GlobalError> {
        self.set_value(name, GlobalType::Float, [value, 0.0, 0.0, 0.0])
    }

    pub fn set_vec3(&mut self, name: &str, v: [f32; 3]) -> Result<(), GlobalError> {
        self.set_value(name, GlobalType::Vec3, [v[0], v[1], v[2], 0.0])
    }

    pub fn set_vec4(&mut self, name: &str, v: [f32; 4]) -> Result<(), GlobalError> {
        self.set_value(name, GlobalType::Vec4, v)
    }

    pub fn set_color(&mut self, name: &str, rgba: [f32; 4]) -> Result<(), GlobalError> {
        self.set_value(name, GlobalType::Color, rgba)
    }

    /// Texturas globales: sin amarre hasta R6-A2.
    pub fn set_texture(&mut self, name: &str) -> Result<(), GlobalError> {
        validate_user_global_name(name)?;
        Err(GlobalError::TextureNotBound(name.to_string()))
    }

    /// Vuelve el global a cero y libera su ranura. Limpiar uno no publicado es un no-op.
    pub fn clear(&mut self, name: &str) -> Result<(), GlobalError> {
        validate_user_global_name(name)?;
        let slot = global_slot(name);
        if let Some(pos) = self.owners.iter().position(|o| o.slot == slot && o.name == name) {
            self.owners.remove(pos);
            self.write_slot(slot, [0.0; 4]);
        }
        Ok(())
    }

    /// Valor publicado de un global de usuario (None si nadie lo publicó).
    pub fn value(&self, name: &str) -> Option<(GlobalType, [f32; 4])> {
        let slot = global_slot(name);
        let owner = self.owners.iter().find(|o| o.slot == slot && o.name == name)?;
        Some((owner.ty, self.slot_value(slot)))
    }

    /// Lo que lee la GPU en la ranura del nombre (cero si nadie la publicó).
    pub fn gpu_value(&self, name: &str) -> [f32; 4] {
        self.slot_value(global_slot(name))
    }

    fn slot_value(&self, slot: usize) -> [f32; 4] {
        let base = (ENGINE_GLOBAL_VEC4S + slot) * 4;
        [self.block[base], self.block[base + 1], self.block[base + 2], self.block[base + 3]]
    }

    /// Canal reservado del motor: punto de interacción (dos vec4).
    pub fn set_interaction(&mut self, v: [f32; 8]) {
        self.block[0..8].copy_from_slice(&v);
    }

    pub fn interaction(&self) -> [f32; 8] {
        let mut out = [0.0; 8];
        out.copy_from_slice(&self.block[0..8]);
        out
    }

    /// Canal reservado del motor: segundos desde el arranque. No finito → se ignora.
    pub fn set_time(&mut self, seconds: f32) {
        if seconds.is_finite() {
            self.block[ENGINE_TIME_FLOAT_INDEX] = seconds;
        }
    }

    pub fn time(&self) -> f32 {
        self.block[ENGINE_TIME_FLOAT_INDEX]
    }

    /// Copia por frame del bloque entero (lo que se vuelca al UBO).
    pub fn snapshot(&self) -> GraphGlobalsBlock {
        self.block
    }
}
