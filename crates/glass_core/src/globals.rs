//! Valores globales con nombre de los grafos de shader (R6-A, texturas R6-A2).
//!
//! Layout std140 del UBO `GraphGlobals` (set 1, binding 0), 67 vec4 = 1072 bytes:
//!   vec4 0      interaction_point   (motor; reservado "InteractionPoint")
//!   vec4 1      interaction_shape   (motor; reservado "InteractionShape")
//!   vec4 2      engine_time         (motor; reservado "Time", segundos en .x)
//!   vec4 3..66  user_globals[64]    (usuario; ranura = FNV-1a(nombre) % 64)
//! Un global de usuario sin publicar lee CERO. float→.x, vec3→.xyz (w=0),
//! vec4/color→vec4 completo (RGBA crudo).
//!
//! Texturas (R6-A2): set 1, binding 2, `sampler2D u_global_textures[16]`.
//! Ranura de textura = FNV-1a(nombre) % 16 (= `global_slot % 16`, 64 es
//! múltiplo de 16). Un global de textura ocupa ADEMÁS su ranura de valor
//! (escrita a cero), así la colisión FNV-64 del validador sigue valiendo.
//! La textura se identifica por (modelo GLB, índice de imagen), igual que
//! las texturas de propiedad; sin publicar se lee la textura por defecto (blanca).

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
/// Ranuras de textura global (set 1, binding 2). 16 + las 4 del set de
/// material quedan holgadas bajo `maxPerStageDescriptorSamplers` de
/// escritorio (Intel reporta 64; 64 ranuras no cabrían).
pub const GLOBAL_TEXTURE_SLOTS: usize = 16;
/// Longitud máxima del nombre de modelo de una textura global.
pub const MAX_GLOBAL_TEXTURE_MODEL_LEN: usize = 256;

/// Espejo CPU del UBO completo.
pub type GraphGlobalsBlock = [f32; GRAPH_GLOBALS_FLOATS];

/// Referencia a una textura cargada: mismo par que `AssetCache::view_for_image`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalTextureRef {
    pub model: String,
    pub image: usize,
}

/// Estado por ranura de textura que la app entrega al renderer cada frame.
pub type GlobalTexturesSnapshot = [Option<GlobalTextureRef>; GLOBAL_TEXTURE_SLOTS];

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
    #[error("el global de textura '{0}' no referencia ninguna textura (modelo nulo, vacío o de más de 256 bytes, o índice de imagen negativo)")]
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

/// Ranura de textura estable: FNV-1a 32 bits módulo 16 (determinista en compilación).
pub fn global_texture_slot(name: &str) -> usize {
    global_slot(name) % GLOBAL_TEXTURE_SLOTS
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

#[derive(Debug, Clone)]
struct TextureOwner {
    slot: usize,
    name: String,
    texture: GlobalTextureRef,
}

/// Registro de globales: estado CPU del UBO + dueño de cada ranura de usuario.
#[derive(Debug, Clone)]
pub struct GlobalRegistry {
    block: GraphGlobalsBlock,
    owners: Vec<SlotOwner>,
    // Vec (no array) para que `new` siga siendo `const` (static Mutex en bindings.rs).
    textures: Vec<TextureOwner>,
}

impl Default for GlobalRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalRegistry {
    pub const fn new() -> Self {
        Self { block: initial_graph_globals_block(), owners: Vec::new(), textures: Vec::new() }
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
        // Republicar como valor un nombre que era textura suelta su amarre.
        self.textures.retain(|t| t.name != name);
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

    /// Publica una textura global: `model` + `image` como las texturas de
    /// propiedad. Ocupa su ranura de valor (a cero) y su ranura de textura;
    /// otra textura con distinto nombre en la misma ranura de textura → SlotCollision.
    pub fn set_texture(&mut self, name: &str, model: &str, image: usize) -> Result<(), GlobalError> {
        validate_user_global_name(name)?;
        if model.is_empty() || model.len() > MAX_GLOBAL_TEXTURE_MODEL_LEN {
            return Err(GlobalError::TextureNotBound(name.to_string()));
        }
        let tslot = global_texture_slot(name);
        // Antes de `claim`: un fallo no debe dejar la ranura de valor reclamada.
        if let Some(t) = self.textures.iter().find(|t| t.slot == tslot && t.name != name) {
            return Err(GlobalError::SlotCollision {
                name: name.to_string(),
                owner: t.name.clone(),
                slot: tslot,
            });
        }
        let slot = self.claim(name, GlobalType::Texture)?;
        self.write_slot(slot, [0.0; 4]);
        let texture = GlobalTextureRef { model: model.to_string(), image };
        match self.textures.iter_mut().find(|t| t.name == name) {
            Some(t) => t.texture = texture,
            None => self.textures.push(TextureOwner { slot: tslot, name: name.to_string(), texture }),
        }
        Ok(())
    }

    /// Vuelve el global a cero, libera su ranura y, si era textura, su amarre
    /// (la GPU vuelve a leer la textura por defecto). Limpiar uno no publicado es un no-op.
    pub fn clear(&mut self, name: &str) -> Result<(), GlobalError> {
        validate_user_global_name(name)?;
        self.textures.retain(|t| t.name != name);
        let slot = global_slot(name);
        if let Some(pos) = self.owners.iter().position(|o| o.slot == slot && o.name == name) {
            self.owners.remove(pos);
            self.write_slot(slot, [0.0; 4]);
        }
        Ok(())
    }

    /// Textura publicada de un global (None si no hay amarre).
    pub fn texture(&self, name: &str) -> Option<&GlobalTextureRef> {
        self.textures.iter().find(|t| t.name == name).map(|t| &t.texture)
    }

    /// Copia por frame de las ranuras de textura (lo que resuelve el renderer).
    pub fn texture_snapshot(&self) -> GlobalTexturesSnapshot {
        std::array::from_fn(|i| {
            self.textures.iter().find(|t| t.slot == i).map(|t| t.texture.clone())
        })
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

#[cfg(test)]
mod r6a2_texture_tests {
    use super::*;

    // Busca nombres de forma determinista en vez de fijar hashes a mano.
    fn pick(pred: impl Fn(&str) -> bool) -> String {
        (0..100_000)
            .map(|i| format!("tex_{i}"))
            .find(|n| pred(n))
            .expect("no hay nombre que cumpla el predicado")
    }

    #[test]
    fn publica_dos_texturas_y_limpia_una() {
        let a = "tex_0".to_string();
        let b = pick(|n| {
            global_texture_slot(n) != global_texture_slot(&a) && global_slot(n) != global_slot(&a)
        });
        let mut g = GlobalRegistry::new();
        g.set_texture(&a, "rocas.glb", 0).unwrap();
        g.set_texture(&b, "viento.glb", 2).unwrap();
        let snap = g.texture_snapshot();
        assert_eq!(snap[global_texture_slot(&a)], Some(GlobalTextureRef { model: "rocas.glb".into(), image: 0 }));
        assert_eq!(snap[global_texture_slot(&b)], Some(GlobalTextureRef { model: "viento.glb".into(), image: 2 }));
        assert_eq!(snap.iter().filter(|s| s.is_some()).count(), 2);
        assert_eq!(g.value(&a), Some((GlobalType::Texture, [0.0; 4])));

        g.clear(&a).unwrap();
        let snap = g.texture_snapshot();
        assert_eq!(snap[global_texture_slot(&a)], None);
        assert!(snap[global_texture_slot(&b)].is_some());
        assert_eq!(g.value(&a), None);
        assert!(g.texture(&a).is_none());
    }

    #[test]
    fn republicar_misma_textura_sustituye_la_referencia() {
        let mut g = GlobalRegistry::new();
        g.set_texture("mapa", "a.glb", 0).unwrap();
        g.set_texture("mapa", "b.glb", 1).unwrap();
        assert_eq!(g.texture("mapa"), Some(&GlobalTextureRef { model: "b.glb".into(), image: 1 }));
        assert_eq!(g.texture_snapshot().iter().filter(|s| s.is_some()).count(), 1);
    }

    #[test]
    fn nombre_reservado_invalido_o_modelo_vacio() {
        let mut g = GlobalRegistry::new();
        assert!(matches!(g.set_texture("Time", "a.glb", 0), Err(GlobalError::Reserved(_))));
        assert!(matches!(g.set_texture("1mapa", "a.glb", 0), Err(GlobalError::InvalidName(_))));
        assert!(matches!(g.set_texture("", "a.glb", 0), Err(GlobalError::InvalidName(_))));
        let err = g.set_texture("mapa", "", 0).unwrap_err();
        assert_eq!(err.status_code(), GLOBAL_STATUS_TEXTURE_NOT_BOUND);
        let largo = "m".repeat(MAX_GLOBAL_TEXTURE_MODEL_LEN + 1);
        assert!(matches!(g.set_texture("mapa", &largo, 0), Err(GlobalError::TextureNotBound(_))));
        assert!(g.texture_snapshot().iter().all(|s| s.is_none()));
        assert_eq!(g.value("mapa"), None);
    }

    #[test]
    fn colision_de_ranura_de_textura() {
        let a = "tex_0".to_string();
        let b = pick(|n| {
            n != a && global_texture_slot(n) == global_texture_slot(&a) && global_slot(n) != global_slot(&a)
        });
        let mut g = GlobalRegistry::new();
        g.set_texture(&a, "a.glb", 0).unwrap();
        let err = g.set_texture(&b, "b.glb", 0).unwrap_err();
        assert_eq!(err.status_code(), GLOBAL_STATUS_SLOT_COLLISION);
        assert!(matches!(err, GlobalError::SlotCollision { slot, .. } if slot == global_texture_slot(&a)));
        // El fallo no reclamó la ranura de valor de `b`.
        assert_eq!(g.value(&b), None);
        // Un float sí puede compartir ranura de textura (solo compiten texturas).
        g.set_float(&b, 1.0).unwrap();
    }

    #[test]
    fn publicar_valor_sobre_textura_suelta_el_amarre() {
        let mut g = GlobalRegistry::new();
        g.set_texture("mapa", "a.glb", 0).unwrap();
        g.set_float("mapa", 2.0).unwrap();
        assert!(g.texture("mapa").is_none());
        assert_eq!(g.value("mapa"), Some((GlobalType::Float, [2.0, 0.0, 0.0, 0.0])));
    }
}
