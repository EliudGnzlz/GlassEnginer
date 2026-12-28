use serde::{Deserialize, Serialize};

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyType {
    Dynamic = 0,
    Static = 1,
    Kinematic = 2,
}

impl BodyType {
    pub fn from_i32(val: i32) -> Self {
        match val {
            0 => Self::Dynamic,
            1 => Self::Static,
            _ => Self::Kinematic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape {
    Cuboid { half_extents: [f32; 3] },
    Ball { radius: f32 },
    Capsule { half_height: f32, radius: f32 },
    /// Cilindro de Rapier (`ColliderBuilder::cylinder`): `half_height`
    /// es la mitad de la altura total, como en la cápsula.
    Cylinder { half_height: f32, radius: f32 },
}

/// Deriva el collider de una entidad a partir del nombre de su malla.
///
/// SOLO los tres nombres integrados nuevos (`"sphere"`, `"capsule"`,
/// `"cylinder"`) producen una forma no-caja, a partir de la escala
/// MUNDIAL de la entidad y de las dimensiones canónicas de
/// `glass_core::primitives` (la misma fuente que usan los generadores
/// de malla del renderer: si la malla cambia, el collider la sigue).
/// Cualquier otro nombre —`"cube"`, `"plane"`, `""` (sin modelo: el
/// render cae al cubo), nombres de .glb— devuelve la caja de
/// `box_extents` ESCALADA por la escala mundial: el tamaño guardado
/// del collider es LOCAL (semántica de Unity: el collider sigue la
/// escala del Transform) y el de mundo sale de multiplicar por la
/// escala. Con escala degenerada (algún eje en 0 o no finito) se
/// devuelve `box_extents` tal cual, como red de seguridad numérica
/// (la guarda de abajo). Hasta el 2026-12-04 la caja salía sin
/// escalar y el contenido guardaba los tamaños ya en mundo; la
/// migración de escenas de ese cambio dividió cada tamaño guardado
/// por la escala mundial de su entidad, así que el tamaño de mundo
/// de todo el contenido existente quedó idéntico.
///
/// Decisiones y límites (conscientes, revisados en diseño):
/// - La escala sale de `mat4_scale` sobre la matriz de mundo: con
///   jerarquías que combinen rotación y escala no uniforme del padre
///   la extracción es «best effort» (no hay descomposición polar).
/// - Con escala no uniforme, una esfera se aproxima por su eje MAYOR
///   y la cápsula/cilindro toman el radio del eje XZ mayor: el
///   collider puede sobresalir por el lado menor. Rapier no tiene
///   elipsoides; es la aproximación estándar.
/// - Guarda numérica: si la forma derivada no es finita o su radio
///   (o la altura del cilindro) no es > 0, se cae a la caja. La guarda
///   ataja fallos numéricos (escala 0, NaN), no formas «válidas pero
///   inadecuadas» (un elipsoide visual seguirá teniendo esfera).
///
/// DEUDA TÉCNICA DECLARADA: la forma se infiere del nombre de la
/// malla VISUAL porque es la única vía sin migrar el contenido
/// existente. Lo limpio a largo plazo es un campo de forma explícito
/// en `PhysicsData` (como Unity separa MeshFilter de Collider); esta
/// inferencia es el paso intermedio compatible, no la arquitectura
/// final.
pub fn collider_shape_for_builtin(
    model: &str,
    world_scale: [f32; 3],
    box_extents: [f32; 3],
) -> ColliderShape {
    use glass_core::primitives::{
        CAPSULE_CYLINDER_HALF_HEIGHT, CAPSULE_RADIUS, CYLINDER_HALF_HEIGHT, CYLINDER_RADIUS,
        PLANE_COLLIDER_HALF_EXTENTS, SPHERE_RADIUS,
    };
    let escala_sana = world_scale.iter().all(|s| s.is_finite() && s.abs() > 0.0);
    let fallback = if escala_sana {
        ColliderShape::Cuboid {
            half_extents: [
                box_extents[0] * world_scale[0].abs(),
                box_extents[1] * world_scale[1].abs(),
                box_extents[2] * world_scale[2].abs(),
            ],
        }
    } else {
        ColliderShape::Cuboid { half_extents: box_extents }
    };
    let sx = world_scale[0].abs();
    let sy = world_scale[1].abs();
    let sz = world_scale[2].abs();
    let radio_xz = |r_unit: f32| r_unit * sx.max(sz);
    match model {
        "plane" => ColliderShape::Cuboid {
            half_extents: [
                PLANE_COLLIDER_HALF_EXTENTS[0] * sx,
                PLANE_COLLIDER_HALF_EXTENTS[1] * sy,
                PLANE_COLLIDER_HALF_EXTENTS[2] * sz,
            ],
        },
        "sphere" => {
            let radius = SPHERE_RADIUS * sx.max(sy).max(sz);
            if radius.is_finite() && radius > 0.0 {
                ColliderShape::Ball { radius }
            } else {
                fallback
            }
        }
        "capsule" => {
            let radius = radio_xz(CAPSULE_RADIUS);
            // Altura mundial total = 2 · (tramo + radio) · |sy|; la
            // half_height de Rapier es altura/2 − radio del casquete
            // YA escalado, de ahí la resta con el radio mundial.
            let half_height =
                ((CAPSULE_CYLINDER_HALF_HEIGHT + CAPSULE_RADIUS) * sy - radius).max(0.0);
            if radius.is_finite() && radius > 0.0 && half_height.is_finite() {
                ColliderShape::Capsule { half_height, radius }
            } else {
                fallback
            }
        }
        "cylinder" => {
            let radius = radio_xz(CYLINDER_RADIUS);
            let half_height = CYLINDER_HALF_HEIGHT * sy;
            if radius.is_finite() && radius > 0.0 && half_height.is_finite() && half_height > 0.0 {
                ColliderShape::Cylinder { half_height, radius }
            } else {
                fallback
            }
        }
        _ => fallback,
    }
}

/// Forma de mundo de un collider declarado (un `ColliderSpec` de
/// glass_core, que llega descompuesto en nombre/tamaño/dirección
/// para no acoplar este crate a la escena): el tamaño guardado es
/// LOCAL y se escala por la escala mundial, como en Unity —
///
/// - Box: componente a componente.
/// - Sphere: el radio por el eje mayor.
/// - Capsule: la media altura por la escala de SU eje (el de
///   `direction`) y el radio por el mayor de los otros dos.
/// - Cylinder (eje Y): media altura por |sy|, radio por el mayor
///   de |sx|/|sz|.
///
/// Con escala degenerada (algún eje en 0 o no finito) el tamaño se
/// devuelve tal cual, como red de seguridad numérica. La física
/// (glass_app) y el dibujo del editor (glass_editor) resuelven por
/// esta misma función: lo que se dibuja es lo que colisiona.
pub fn shape_de_spec_escalada(
    shape: &str,
    size: [f32; 3],
    direction: &str,
    world_scale: [f32; 3],
) -> ColliderShape {
    let sana = world_scale.iter().all(|s| s.is_finite() && s.abs() > 0.0);
    if !sana {
        return match shape {
            "Sphere" => ColliderShape::Ball { radius: size[0].max(0.01) },
            "Capsule" => ColliderShape::Capsule {
                half_height: size[0].max(0.0),
                radius: size[1].max(0.01),
            },
            "Cylinder" => ColliderShape::Cylinder {
                half_height: size[0].max(0.0),
                radius: size[1].max(0.01),
            },
            _ => ColliderShape::Cuboid { half_extents: size },
        };
    }
    let sx = world_scale[0].abs();
    let sy = world_scale[1].abs();
    let sz = world_scale[2].abs();
    match shape {
        "Sphere" => ColliderShape::Ball { radius: size[0].max(0.01) * sx.max(sy).max(sz) },
        "Capsule" => {
            let (eje, otros) = match direction {
                "X" => (sx, sy.max(sz)),
                "Z" => (sz, sx.max(sy)),
                _ => (sy, sx.max(sz)),
            };
            ColliderShape::Capsule {
                half_height: size[0].max(0.0) * eje,
                radius: size[1].max(0.01) * otros,
            }
        }
        "Cylinder" => ColliderShape::Cylinder {
            half_height: size[0].max(0.0) * sy,
            radius: size[1].max(0.01) * sx.max(sz),
        },
        _ => ColliderShape::Cuboid {
            half_extents: [size[0] * sx, size[1] * sy, size[2] * sz],
        },
    }
}

/// El centro local de un collider, en mundo: el desplazamiento
/// guardado por la escala mundial (componente a componente). Con
/// escala degenerada se devuelve tal cual.
pub fn offset_escalado(offset: [f32; 3], world_scale: [f32; 3]) -> [f32; 3] {
    if world_scale.iter().all(|s| s.is_finite() && s.abs() > 0.0) {
        [
            offset[0] * world_scale[0].abs(),
            offset[1] * world_scale[1].abs(),
            offset[2] * world_scale[2].abs(),
        ]
    } else {
        offset
    }
}

pub type BodyHandle = u64;
pub type ColliderHandle = u64;

/// Configuración de grupos y sensor de un collider (Fase 1): capa propia
/// (0..31), máscara de capas con las que interactúa y si es trigger.
/// `include_layers`/`exclude_layers`/`layer_override_priority` son los
/// Layer Overrides de Unity por collider: capas ADICIONALES a la matriz
/// de colisión (defecto 0 = sin override, la matriz decide), excluidas
/// tras incluir, y prioridad ante decisiones en conflicto entre los dos
/// colliders del par. No son una lista blanca: `include_layers = 0`
/// no bloquea nada por sí solo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColliderConfig {
    pub layer: u8,
    pub mask: u32,
    pub is_trigger: bool,
    #[serde(default)]
    pub include_layers: u32,
    #[serde(default)]
    pub exclude_layers: u32,
    #[serde(default)]
    pub layer_override_priority: i32,
}

impl Default for ColliderConfig {
    fn default() -> Self {
        Self {
            layer: 0,
            mask: u32::MAX,
            is_trigger: false,
            include_layers: 0,
            exclude_layers: 0,
            layer_override_priority: 0,
        }
    }
}

/// Tipo de evento de contacto/intersección entre dos entidades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactKind {
    /// El par entró en contacto o intersección.
    Enter,
    /// El par dejó de estar en contacto o intersección.
    Exit,
}

/// Máximo de puntos individuales por evento de contacto (contrato
/// FFI compartido con la fachada C#).
pub const MAX_PUNTOS_CONTACTO: usize = 8;

/// Punto individual de un manifold de contacto: lo que Unity expone
/// en `Collision.contacts[]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct ContactPointInfo {
    /// Posición en mundo (sobre collider1 del par de Rapier).
    pub point: [f32; 3],
    /// Normal del manifold al que pertenece el punto, con el mismo
    /// signo que la normal agregada de `ContactInfo`.
    pub normal: [f32; 3],
    /// `dist` de Rapier: positivo si hay hueco, negativo si penetra
    /// (la misma convención que `ContactPoint.separation` de Unity).
    pub separation: f32,
    /// Impulso normal del solver en este punto. En el Enter el solver
    /// aún no lo ha escrito y puede valer 0; el impulso agregado de
    /// `ContactInfo` conserva su estimación de respaldo.
    pub impulse: f32,
}

/// Evento de contacto entre dos entidades, generado por el mundo físico
/// desde los CollisionEvent de Rapier. El par va ordenado (a < b); Stay no
/// es un evento: se deriva comparando `contact_pairs()` entre frames.
/// Datos del impacto (solo en Started no-trigger).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct ContactInfo {
    /// Punto de contacto medio, en coordenadas de mundo.
    pub point: [f32; 3],
    /// Normal del manifold, en coordenadas de mundo.
    pub normal: [f32; 3],
    /// Máximo impulso normal entre los puntos del manifold.
    pub impulse: f32,
    /// Velocidad lineal de `a` menos la de `b`.
    pub relative_velocity: [f32; 3],
    /// Puntos individuales de todos los manifolds del par; solo son
    /// válidos los `point_count` primeros.
    pub points: [ContactPointInfo; MAX_PUNTOS_CONTACTO],
    /// Cuántos puntos de `points` son válidos (0..=MAX_PUNTOS_CONTACTO).
    pub point_count: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ContactEvent {
    /// Entidad menor del par.
    pub a: u64,
    /// Entidad mayor del par.
    pub b: u64,
    pub kind: ContactKind,
    /// true si alguno de los colliders del par es sensor (trigger).
    pub is_trigger: bool,
    /// Substep del mundo en el que ocurrió.
    pub step: u64,
    /// Datos del impacto; None en Stopped, triggers o sin manifold con puntos.
    pub contact: Option<ContactInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXT: [f32; 3] = [0.5, 0.5, 0.5];

    #[test]
    fn inferencia_esfera_escala_unitaria_y_escalada() {
        assert_eq!(
            collider_shape_for_builtin("sphere", [1.0, 1.0, 1.0], EXT),
            ColliderShape::Ball { radius: 0.5 }
        );
        // Escala uniforme 2 → radio 1 (la malla mide 1 de diámetro).
        assert_eq!(
            collider_shape_for_builtin("sphere", [2.0, 2.0, 2.0], EXT),
            ColliderShape::Ball { radius: 1.0 }
        );
        // No uniforme: manda el eje mayor (aproximación documentada).
        assert_eq!(
            collider_shape_for_builtin("sphere", [1.0, 3.0, 1.0], EXT),
            ColliderShape::Ball { radius: 1.5 }
        );
    }

    #[test]
    fn inferencia_capsula_formula_contra_la_malla() {
        // Preset del editor: escala [1,2,1] sobre malla de alto 2 y
        // radio 0,5 → altura mundial 4, radio 0,5, half_height 1,5.
        assert_eq!(
            collider_shape_for_builtin("capsule", [1.0, 2.0, 1.0], EXT),
            ColliderShape::Capsule { half_height: 1.5, radius: 0.5 }
        );
        // Escala 1: la cápsula canónica (tramo 0,5 + radio 0,5).
        assert_eq!(
            collider_shape_for_builtin("capsule", [1.0, 1.0, 1.0], EXT),
            ColliderShape::Capsule { half_height: 0.5, radius: 0.5 }
        );
        // Muy ancha para su alto: half_height se satura a 0 (cápsula =
        // esfera de Rapier), nunca negativa.
        match collider_shape_for_builtin("capsule", [4.0, 0.5, 4.0], EXT) {
            ColliderShape::Capsule { half_height, radius } => {
                assert_eq!(half_height, 0.0);
                assert_eq!(radius, 2.0);
            }
            otro => panic!("se esperaba Capsule, llegó {:?}", otro),
        }
    }

    #[test]
    fn inferencia_cilindro_formula_contra_la_malla() {
        assert_eq!(
            collider_shape_for_builtin("cylinder", [1.0, 1.0, 1.0], EXT),
            ColliderShape::Cylinder { half_height: 1.0, radius: 0.5 }
        );
        // Preset del editor: escala [1,2,1] → cilindro de 4 de alto.
        assert_eq!(
            collider_shape_for_builtin("cylinder", [1.0, 2.0, 1.0], EXT),
            ColliderShape::Cylinder { half_height: 2.0, radius: 0.5 }
        );
    }

    #[test]
    fn inferencia_todo_lo_demas_es_la_caja_escalada() {
        // La caja: el tamaño guardado es local y sale escalado por
        // la escala mundial (semántica de Unity, 2026-12-04). A
        // escala 1 queda idéntica a la de siempre.
        for nombre in ["", "cube", "serpiente", "mi_modelo", "Sphere"] {
            match collider_shape_for_builtin(nombre, [3.0, 2.0, 1.0], [1.3, 0.25, 1.5]) {
                ColliderShape::Cuboid { half_extents } => assert!(
                    (half_extents[0] - 3.9).abs() < 1e-5
                        && (half_extents[1] - 0.5).abs() < 1e-5
                        && (half_extents[2] - 1.5).abs() < 1e-5,
                    "el nombre {:?} no debía inferir forma",
                    nombre
                ),
                otra => panic!("{nombre}: {otra:?}"),
            }
            assert_eq!(
                collider_shape_for_builtin(nombre, [1.0, 1.0, 1.0], [1.3, 0.25, 1.5]),
                ColliderShape::Cuboid { half_extents: [1.3, 0.25, 1.5] },
                "a escala 1 la caja no cambia"
            );
        }
    }

    #[test]
    fn inferencia_plano_huella_real_no_caja_legada() {
        // Malla local 1x1: a escala 1, semiejes 0,5/0,01/0,5 aunque
        // box_extents legado sea la caja grande de antes.
        assert_eq!(
            collider_shape_for_builtin("plane", [1.0, 1.0, 1.0], [5.0, 0.5, 5.0]),
            ColliderShape::Cuboid { half_extents: [0.5, 0.01, 0.5] }
        );
        // Preset tipo Unity: escala 10,1,10 → huella mundial 10x10.
        assert_eq!(
            collider_shape_for_builtin("plane", [10.0, 1.0, 10.0], [5.0, 0.5, 5.0]),
            ColliderShape::Cuboid { half_extents: [5.0, 0.01, 5.0] }
        );
    }

    #[test]
    fn spec_escalada_sigue_la_escala() {
        // Caja: componente a componente.
        assert_eq!(
            shape_de_spec_escalada("Box", [0.5, 0.5, 0.5], "Y", [4.0, 1.0, 2.0]),
            ColliderShape::Cuboid { half_extents: [2.0, 0.5, 1.0] }
        );
        // Esfera: el radio por el eje mayor.
        assert_eq!(
            shape_de_spec_escalada("Sphere", [0.5, 0.0, 0.0], "Y", [1.0, 3.0, 2.0]),
            ColliderShape::Ball { radius: 1.5 }
        );
        // Cápsula en Y: altura por sy, radio por el mayor de XZ.
        assert_eq!(
            shape_de_spec_escalada("Capsule", [1.0, 0.5, 0.0], "Y", [2.0, 3.0, 1.0]),
            ColliderShape::Capsule { half_height: 3.0, radius: 1.0 }
        );
        // Cápsula en X: altura por sx, radio por el mayor de YZ.
        assert_eq!(
            shape_de_spec_escalada("Capsule", [1.0, 0.5, 0.0], "X", [2.0, 3.0, 1.0]),
            ColliderShape::Capsule { half_height: 2.0, radius: 1.5 }
        );
        // Escala degenerada: el tamaño sale tal cual.
        assert_eq!(
            shape_de_spec_escalada("Box", [0.5, 0.5, 0.5], "Y", [0.0, 1.0, 1.0]),
            ColliderShape::Cuboid { half_extents: [0.5, 0.5, 0.5] }
        );
        // El centro también escala.
        assert_eq!(offset_escalado([0.0, -0.5, 2.0], [10.0, 1.0, 10.0]), [0.0, -0.5, 20.0]);
    }

    #[test]
    fn inferencia_guarda_numerica_cae_a_caja() {
        // Escala cero: sin radio no hay forma; caja (comportamiento
        // degenerado anterior, no un pánico de Rapier).
        assert_eq!(
            collider_shape_for_builtin("sphere", [0.0, 0.0, 0.0], EXT),
            ColliderShape::Cuboid { half_extents: EXT }
        );
        assert_eq!(
            collider_shape_for_builtin("cylinder", [1.0, 0.0, 1.0], EXT),
            ColliderShape::Cuboid { half_extents: EXT }
        );
        // NaN en toda la escala (matriz degenerada): la guarda lo
        // ataja. (Un solo eje NaN con los demás válidos produce una
        // forma finita por el `max` de Rust, que trata NaN como
        // ausente: el collider resultante es finito y no envenena
        // Rapier, que es lo que la guarda garantiza.)
        assert_eq!(
            collider_shape_for_builtin("capsule", [f32::NAN, f32::NAN, f32::NAN], EXT),
            ColliderShape::Cuboid { half_extents: EXT }
        );
        assert_eq!(
            collider_shape_for_builtin("sphere", [f32::INFINITY, 1.0, 1.0], EXT),
            ColliderShape::Cuboid { half_extents: EXT }
        );
        // Escala espejo (negativa): el valor absoluto la neutraliza.
        assert_eq!(
            collider_shape_for_builtin("sphere", [-2.0, 2.0, 2.0], EXT),
            ColliderShape::Ball { radius: 1.0 }
        );
    }
}
