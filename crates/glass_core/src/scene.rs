use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Contador de generación de escena DEL PROCESO, fuera de cualquier
/// `SceneState`: la generación nunca retrocede en el proceso. Antes
/// vivía solo en la escena y restaurar la foto de Play (clonada con
/// la generación de entonces) la hacía retroceder tras dos o más
/// `LoadScene` en Play: la foto restaurada estrenaba una generación
/// menor que la vigente en C#, y `GetComponent` materializaba una
/// segunda instancia de la misma clase/entidad bajo la generación
/// mayor. Toda sustitución reserva aquí su generación; una reserva
/// quemada (carga preparada y no confirmada) solo deja un hueco.
static GENERACION_PROCESO: AtomicU64 = AtomicU64::new(0);

/// Reserva la siguiente generación del proceso (monótona, única).
pub fn reservar_generacion_proceso() -> u64 {
    GENERACION_PROCESO.fetch_add(1, Ordering::SeqCst) + 1
}

/// Generación más alta reservada hasta ahora en el proceso.
pub fn generacion_proceso_vigente() -> u64 {
    GENERACION_PROCESO.load(Ordering::SeqCst)
}

/// Profundidad máxima de jerarquía que el motor recorre al componer matrices de
/// mundo. `reparent` ya rechaza ciclos, así que este tope es una red de
/// seguridad contra escenas manipuladas a mano o corrompidas: sin él, una
/// cadena cíclica colgaría el hilo de renderizado.
pub const MAX_HIERARCHY_DEPTH: usize = 256;


/// Transform de una entidad, con la orientación almacenada de forma
/// redundante: un cuaternión autoritativo y una vista Euler en grados.
///
/// Ambas representaciones son **privadas** a propósito. Si fueran campos
/// públicos, cualquiera podría escribir el Euler y dejar el cuaternión
/// desactualizado (o al revés), y el motor tendría dos verdades contradictorias
/// sobre la orientación. Todo acceso pasa por los métodos, que mantienen la
/// invariante: al tocar una representación se recalcula la otra.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformData {
    pub position: [f32; 3],
    pub scale: [f32; 3],

    /// Vista Euler en grados. Derivada; se refresca en cada escritura.
    rotation: [f32; 3],

    /// Cuaternión `[i, j, k, w]` autoritativo de la orientación.
    ///
    /// Es la fuente de verdad porque la física (Rapier3D) y los scripts C#
    /// trabajan en cuaterniones: convertir a Euler en cada ida y vuelta perdía
    /// precisión y saltaba de rama en gimbal lock. `#[serde(default)]` mantiene
    /// compatibilidad con las escenas `.scene.json` escritas antes de este campo.
    #[serde(default)]
    rotation_quat: [f32; 4],
}

impl Default for TransformData {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation: [0.0, 0.0, 0.0],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl TransformData {
    /// Vista Euler en grados, para el Inspector y los gizmos.
    pub fn rotation(&self) -> [f32; 3] {
        self.rotation
    }

    /// Cuaternión autoritativo `[i, j, k, w]`.
    ///
    /// Si la escena vino de disco sin el campo (versión anterior), se deriva del
    /// Euler en lugar de devolver el cuaternión cero, que no es una rotación.
    pub fn rotation_quat(&self) -> [f32; 4] {
        if self.rotation_quat == [0.0, 0.0, 0.0, 0.0] {
            crate::math::euler_deg_to_quat(self.rotation)
        } else {
            self.rotation_quat
        }
    }

    /// ¿El archivo traía cuaternión guardado? Las escenas importadas
    /// de Unity lo traen (es la orientación autoritativa, ya en la
    /// convención vigente); las escenas viejas del motor anteriores
    /// al campo no. La migración SIGNO X lo usa para no negar la X
    /// de una orientación importada que ya está bien.
    pub fn tiene_quat_guardado(&self) -> bool {
        self.rotation_quat != [0.0, 0.0, 0.0, 0.0]
    }

    /// Fija la orientación desde un cuaternión y refresca la vista Euler.
    pub fn set_rotation_quat(&mut self, quat: [f32; 4]) {
        let q = crate::math::quat_normalize(quat);
        self.rotation_quat = q;
        self.rotation = crate::math::quat_to_euler_deg(q);
    }

    /// Fija la orientación desde la vista Euler y refresca el cuaternión.
    ///
    /// Es la ruta del Inspector y de los gizmos: el usuario razona en grados.
    pub fn set_rotation_euler(&mut self, euler_deg: [f32; 3]) {
        self.rotation = euler_deg;
        self.rotation_quat = crate::math::euler_deg_to_quat(euler_deg);
    }

    /// Escribe una sola componente de la rotación Euler, recalculando el
    /// cuaternión. Evita que un `rotation[1] += delta` deje el cuaternión viejo.
    pub fn add_rotation_euler(&mut self, delta: [f32; 3]) {
        self.set_rotation_euler([
            self.rotation[0] + delta[0],
            self.rotation[1] + delta[1],
            self.rotation[2] + delta[2],
        ]);
    }
}

/// Lightmap horneado importado (Unity Renderer.lightmapIndex +
/// lightmapScaleOffset): atlas en el proyecto, índice de atlas y
/// ST sobre la UV2 (uv_atlas = uv2*xy + zw).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LightmapData {
    pub atlas: String,
    pub index: i32,
    pub st: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshData {
    pub color: [f32; 3],
    pub wireframe: bool,
    pub shader: String,
    /// Nombre del modelo en el AssetCache (la clave es el nombre del .glb
    /// sin extensión, p. ej. "cube"). Vacío = la malla por defecto ("cube").
    /// Antes este campo no existía: el bucle de render dibujaba el cubo para
    /// TODAS las entidades y los modelos importados nunca llegaban a pantalla.
    #[serde(default)]
    pub model: String,
    /// Objeto (nodo) del modelo al que se enlaza la entidad cuando el
    /// archivo trae varios: la entidad dibuja solo los rangos de ese
    /// objeto. Vacío = el modelo entero. Lo rellena el importador de
    /// Unity desde la tabla de sub-objetos del `.meta` (el nombre de
    /// entidad de Unity no siempre coincide con el nodo del FBX).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub object: String,
/// Nombre del activo de material en `assets/materials/`
    /// (sin extensión; "" = sin material asignado: mandan el
    /// color de la entidad y los valores históricos).
    #[serde(default)]
    pub material: String,
    /// Multimaterial por primitiva (Materiales v2): nombres de activos
    /// en el orden de las primitivas del modelo; None = manda el
    /// `material` único de siempre. Lo consume otro paquete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materials: Option<Vec<String>>,
    /// Valores de las propiedades del shader de grafo de esta entidad
    /// (solo tienen efecto si `shader` es "graph:<nombre>" y el grafo
    /// declara esas propiedades; ver glass_core::shader_graph).
    #[serde(default)]
    pub shader_properties: std::collections::HashMap<String, serde_json::Value>,
    /// Lightmap importado de esta entidad; None = sin hornear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightmap: Option<LightmapData>,
}

impl Default for MeshData {
    fn default() -> Self {
        Self {
            color: [0.0, 0.8, 0.9],
            wireframe: false,
            model: String::new(),
            object: String::new(),
            shader: "triangle.vert.spv".into(),
            material: String::new(),
            materials: None,
            shader_properties: Default::default(),
            lightmap: None,
        }
    }
}

/// Default de `PhysicsData::collision_mask`: todas las capas.
fn default_collision_mask() -> u32 {
    u32::MAX
}

/// Un collider primitivo compuesto de la caja de herramientas (Fase 1.5):
/// una entidad puede llevar varios, cada uno con su desplazamiento local
/// respecto al cuerpo. La capa y la máscara salen del PhysicsData de la
/// entidad; el trigger es por collider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColliderSpec {
    /// "Box" | "Sphere" | "Capsule" | "Cylinder" (otro valor = Box).
    pub shape: String,
    /// Box: half_extents · Sphere: [radio, 0, 0] ·
    /// Capsule/Cylinder: [half_height, radio, 0].
    pub size: [f32; 3],
    /// Desplazamiento local del collider respecto al origen del cuerpo.
    #[serde(default)]
    pub offset: [f32; 3],
    /// true = este collider es sensor (los demás pueden ser sólidos).
    #[serde(default)]
    pub is_trigger: bool,
    /// Ruta del `.physmat.json` relativa a Assets; "" = sin material (el
    /// collider usa `PhysicsData::body_fallback_material`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// "X" | "Y" | "Z": eje de la cápsula. Solo aplica a Capsule; "Y" es el
    /// valor histórico y no se serializa.
    #[serde(default = "default_direction_y", skip_serializing_if = "es_y")]
    pub direction: String,
    /// `Collider.includeLayers` de Unity: capas ADICIONALES a la
    /// matriz que este collider puede contactar. 0 = sin override
    /// (defecto Unity; no bloquea nada por sí solo).
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub include_layers: u32,
    /// `Collider.excludeLayers`: capas que este collider no contacta
    /// aunque la matriz o el include las permitan. Defecto 0.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub exclude_layers: u32,
    /// `Collider.layerOverridePriority`: prioridad ante decisiones
    /// de capas en conflicto entre los dos colliders. Defecto 0.
    #[serde(default, skip_serializing_if = "es_cero_i32")]
    pub layer_override_priority: i32,
}

impl Default for ColliderSpec {
    fn default() -> Self {
        spec_por_defecto("Box")
    }
}

fn es_cero_u32(v: &u32) -> bool {
    *v == 0
}

fn es_cero_i32(v: &i32) -> bool {
    *v == 0
}

/// Spec de collider con los valores por defecto de su forma, como el que
/// crea Unity al añadir el componente: medio metro en todo. Las formas
/// desconocidas se normalizan a `Box`.
pub fn spec_por_defecto(shape: &str) -> ColliderSpec {
    let (shape, size) = match shape {
        "Sphere" => ("Sphere", [0.5, 0.0, 0.0]),
        "Capsule" => ("Capsule", [0.5, 0.5, 0.0]),
        "Cylinder" => ("Cylinder", [0.5, 0.5, 0.0]),
        _ => ("Box", [0.5, 0.5, 0.5]),
    };
    ColliderSpec {
        shape: shape.to_string(),
        size,
        offset: [0.0, 0.0, 0.0],
        is_trigger: false,
        material: String::new(),
        direction: default_direction_y(),
        include_layers: 0,
        exclude_layers: 0,
        layer_override_priority: 0,
    }
}

/// Modo de collider de malla (Fase 1.5): None = camino histórico (primitiva
/// inferida o lista `colliders`); Convex = casco convexo de la geometría
/// del modelo; TriMesh = malla triangular exacta (SOLO estáticos: en un
/// cuerpo no estático la app lo degrada a Convex, como en Unity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MeshColliderMode {
    #[default]
    None,
    Convex,
    TriMesh,
}

// Dentro de PhysicsData, tras is_trigger:

#[derive(Debug, Clone, Serialize, Deserialize)]
// Derive heredado de la línea de atributos anterior: #[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterData {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_cc_radius")]
    pub radius: f32,
    #[serde(default = "default_cc_height")]
    pub height: f32,
    #[serde(default = "default_cc_slope")]
    pub slope_limit_deg: f32,
    #[serde(default = "default_cc_step")]
    pub step_offset: f32,
    #[serde(default = "default_cc_skin")]
    pub skin_width: f32,
    #[serde(default = "default_cc_min_move")]
    pub min_move_distance: f32,
    #[serde(default)]
    pub center: [f32; 3],
    #[serde(default = "default_true")]
    pub detect_collisions: bool,
    #[serde(default = "default_cc_snap")]
    pub snap: f32,
}

fn default_cc_radius() -> f32 {
    0.5
}
fn default_cc_height() -> f32 {
    2.0
}
fn default_cc_slope() -> f32 {
    45.0
}
fn default_cc_step() -> f32 {
    0.3
}
fn default_cc_skin() -> f32 {
    0.08
}
fn default_cc_min_move() -> f32 {
    0.001
}
fn default_cc_snap() -> f32 {
    0.3
}

impl Default for CharacterData {
    fn default() -> Self {
        Self {
            enabled: default_true(),
            radius: default_cc_radius(),
            height: default_cc_height(),
            slope_limit_deg: default_cc_slope(),
            step_offset: default_cc_step(),
            skin_width: default_cc_skin(),
            min_move_distance: default_cc_min_move(),
            center: [0.0; 3],
            detect_collisions: default_true(),
            snap: default_cc_snap(),
        }
    }
}

impl CharacterData {
    /// (radius, height, skin_width, step_offset, slope_limit_deg, snap) para construir el
    /// CharacterConfig de glass_physics en el llamador (glass_core no depende de glass_physics).
    pub fn config(&self) -> (f32, f32, f32, f32, f32, f32) {
        (
            self.radius,
            self.height,
            self.skin_width,
            self.step_offset,
            self.slope_limit_deg,
            self.snap,
        )
    }
}

/// Rueda de vehículo estilo Unity `WheelCollider`: suspensión por
/// raycast sobre el cuerpo rígido de la entidad (o su ancestro con
/// Rigidbody, como en Unity). Valores por defecto de Unity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WheelData {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub center: [f32; 3],
    #[serde(default = "default_wheel_radius")]
    pub radius: f32,
    #[serde(default = "default_wheel_suspension_distance")]
    pub suspension_distance: f32,
    /// Muelle de suspensión (spring, damper, targetPosition de Unity).
    #[serde(default = "default_wheel_spring")]
    pub suspension_spring: f32,
    #[serde(default = "default_wheel_damper")]
    pub suspension_damper: f32,
    #[serde(default = "default_wheel_target_position")]
    pub suspension_target_position: f32,
    #[serde(default = "default_wheel_mass")]
    pub mass: f32,
    #[serde(default)]
    pub motor_torque: f32,
    #[serde(default)]
    pub brake_torque: f32,
    #[serde(default)]
    pub steer_angle: f32,
    /// Curva de fricción longitudinal/sideways de Unity resumida:
    /// (extremum_slip, extremum_value, asymptote_slip, asymptote_value, stiffness).
    #[serde(default = "default_wheel_friction_forward")]
    pub forward_friction: [f32; 5],
    #[serde(default = "default_wheel_friction_sideways")]
    pub sideways_friction: [f32; 5],
    #[serde(default = "default_wheel_force_app_point_distance")]
    pub force_app_point_distance: f32,
}
fn default_wheel_radius() -> f32 { 0.5 }
fn default_wheel_suspension_distance() -> f32 { 0.3 }
fn default_wheel_spring() -> f32 { 35000.0 }
fn default_wheel_damper() -> f32 { 4500.0 }
fn default_wheel_target_position() -> f32 { 0.5 }
fn default_wheel_mass() -> f32 { 20.0 }
fn default_wheel_friction_forward() -> [f32; 5] { [0.4, 1.0, 0.8, 0.5, 1.0] }
fn default_wheel_friction_sideways() -> [f32; 5] { [0.2, 1.0, 0.5, 0.75, 1.0] }
fn default_wheel_force_app_point_distance() -> f32 { 0.0 }
impl Default for WheelData {
    fn default() -> Self {
        Self {
            enabled: true,
            center: [0.0; 3],
            radius: default_wheel_radius(),
            suspension_distance: default_wheel_suspension_distance(),
            suspension_spring: default_wheel_spring(),
            suspension_damper: default_wheel_damper(),
            suspension_target_position: default_wheel_target_position(),
            mass: default_wheel_mass(),
            motor_torque: 0.0,
            brake_torque: 0.0,
            steer_angle: 0.0,
            forward_friction: default_wheel_friction_forward(),
            sideways_friction: default_wheel_friction_sideways(),
            force_app_point_distance: 0.0,
        }
    }
}

/// Articulación física estilo Unity (ConfigurableJoint y familia):
/// une el cuerpo de esta entidad con `connected_entity` (None =
/// mundo). Movimientos por eje: 0 Locked, 1 Limited, 2 Free
/// (valores de Unity). Drives: (position_spring, position_damper,
/// maximum_force) por eje lineal/angular.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JointData {
    /// "Configurable", "Fixed", "Hinge", "Spring" o "Character".
    #[serde(default = "default_joint_kind")]
    pub kind: String,
    #[serde(default)]
    pub connected_entity: Option<u64>,
    #[serde(default)]
    pub anchor: [f32; 3],
    #[serde(default)]
    pub connected_anchor: [f32; 3],
    /// Unity Joint.autoConfigureConnectedAnchor (defecto true): el
    /// connectedAnchor serializado se IGNORA y se recalcula al
    /// arrancar para coincidir con el anchor en mundo. Sin esto, un
    /// SpringJoint importado nacía estirado metros (el serializado
    /// era de la pose del prefab) y lanzaba el cuerpo a >1000 m/s.
    #[serde(default = "default_true")]
    pub auto_configure_connected_anchor: bool,
    #[serde(default = "default_joint_axis")]
    pub axis: [f32; 3],
    #[serde(default = "default_joint_secondary_axis")]
    pub secondary_axis: [f32; 3],
    #[serde(default)]
    pub x_motion: u8,
    #[serde(default)]
    pub y_motion: u8,
    #[serde(default)]
    pub z_motion: u8,
    #[serde(default)]
    pub angular_x_motion: u8,
    #[serde(default)]
    pub angular_y_motion: u8,
    #[serde(default)]
    pub angular_z_motion: u8,
    /// Límite lineal (limit, bounciness, contactDistance) de Unity.
    #[serde(default)]
    pub linear_limit: [f32; 3],
    #[serde(default)]
    pub angular_x_limit: [f32; 3],
    #[serde(default)]
    pub angular_y_limit: [f32; 3],
    #[serde(default)]
    pub angular_z_limit: [f32; 3],
    #[serde(default)]
    pub x_drive: [f32; 3],
    #[serde(default)]
    pub y_drive: [f32; 3],
    #[serde(default)]
    pub z_drive: [f32; 3],
    #[serde(default)]
    pub angular_x_drive: [f32; 3],
    #[serde(default)]
    pub angular_yz_drive: [f32; 3],
    #[serde(default)]
    pub target_position: [f32; 3],
    #[serde(default = "default_joint_target_rotation")]
    pub target_rotation: [f32; 4],
    #[serde(
        default = "default_joint_break",
        serialize_with = "serializar_f32_infinito",
        deserialize_with = "deserializar_f32_infinito"
    )]
    pub break_force: f32,
    #[serde(
        default = "default_joint_break",
        serialize_with = "serializar_f32_infinito",
        deserialize_with = "deserializar_f32_infinito"
    )]
    pub break_torque: f32,
    #[serde(default = "default_true")]
    pub enable_collision: bool,
    /// Hinge/Spring: motor y límites.
    #[serde(default)]
    pub use_motor: bool,
    #[serde(default)]
    pub motor_target_velocity: f32,
    #[serde(default)]
    pub motor_force: f32,
    #[serde(default)]
    pub use_limits: bool,
    #[serde(default)]
    pub limits: [f32; 2],
    #[serde(default)]
    pub spring: f32,
    #[serde(default)]
    pub damper: f32,
    #[serde(default)]
    pub min_distance: f32,
    #[serde(default)]
    pub max_distance: f32,
}
fn default_joint_kind() -> String { "Configurable".to_string() }
fn default_joint_axis() -> [f32; 3] { [1.0, 0.0, 0.0] }
fn default_joint_secondary_axis() -> [f32; 3] { [0.0, 1.0, 0.0] }
fn default_joint_target_rotation() -> [f32; 4] { [0.0, 0.0, 0.0, 1.0] }
fn default_joint_break() -> f32 { f32::INFINITY }

/// JSON no tiene infinito: serde lo escribe como `null`, y sin este
/// par la escena importada con un joint irrompible (breakForce =
/// Infinity en Unity) no volvía a cargar. No finito ⇄ null.
fn serializar_f32_infinito<S>(valor: &f32, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    if valor.is_finite() {
        serializer.serialize_some(valor)
    } else {
        serializer.serialize_none()
    }
}

fn deserializar_f32_infinito<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<f32>::deserialize(deserializer)?.unwrap_or(f32::INFINITY))
}
impl Default for JointData {
    fn default() -> Self {
        Self {
            kind: default_joint_kind(),
            connected_entity: None,
            anchor: [0.0; 3],
            connected_anchor: [0.0; 3],
            auto_configure_connected_anchor: true,
            axis: default_joint_axis(),
            secondary_axis: default_joint_secondary_axis(),
            x_motion: 0, y_motion: 0, z_motion: 0,
            angular_x_motion: 0, angular_y_motion: 0, angular_z_motion: 0,
            linear_limit: [0.0; 3],
            angular_x_limit: [0.0; 3],
            angular_y_limit: [0.0; 3],
            angular_z_limit: [0.0; 3],
            x_drive: [0.0; 3], y_drive: [0.0; 3], z_drive: [0.0; 3],
            angular_x_drive: [0.0; 3], angular_yz_drive: [0.0; 3],
            target_position: [0.0; 3],
            target_rotation: default_joint_target_rotation(),
            break_force: f32::INFINITY,
            break_torque: f32::INFINITY,
            enable_collision: true,
            use_motor: false,
            motor_target_velocity: 0.0,
            motor_force: 0.0,
            use_limits: false,
            limits: [0.0; 2],
            spring: 0.0, damper: 0.0, min_distance: 0.0, max_distance: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsData {
    pub body_type: String, // "Dynamic", "Static", "Kinematic"
    /// Presencia del componente Rigidbody (separación RB/Collider
    /// estilo Unity, 2026-11-18). Sin Rigidbody, el Collider solo es
    /// estático: la construcción de física fuerza cuerpo fijo.
    #[serde(default = "default_true")]
    pub has_rigidbody: bool,
    /// Presencia del componente Collider. Sin Collider, el Rigidbody
    /// es un cuerpo sin forma: cae y no colisiona con nada.
    #[serde(default = "default_true")]
    pub has_collider: bool,
    pub mass: f32,
    /// Fricción heredada de escenas anteriores al Physics Material. La
    /// clave JSON sigue siendo "friction": la escena vieja carga `Some(..)`
    /// y la reescribe igual al guardar. `None` = sin legado (objeto nuevo).
    #[serde(rename = "friction", default, skip_serializing_if = "Option::is_none")]
    pub legacy_friction: Option<f32>,
    /// Restitución heredada; clave JSON "restitution". Ver `legacy_friction`.
    #[serde(rename = "restitution", default, skip_serializing_if = "Option::is_none")]
    pub legacy_restitution: Option<f32>,
    pub box_extents: [f32; 3],
    /// Centro (local) del collider en el camino histórico de lista vacía
    /// (`colliders` sin specs). Espejo de `ColliderSpec::offset`.
    #[serde(default)]
    pub box_offset: [f32; 3],
    pub linear_velocity: [f32; 3],
    /// Capa de colisión (0..31): el collider pertenece a esta capa y
    /// colisiona según su máscara. Fase 1.
    #[serde(default)]
    pub layer: u8,
    /// Máscara de colisión: capas contra las que colisiona (bit a bit).
    /// Default u32::MAX (todas) vía función porque el default del tipo es 0.
    #[serde(default = "default_collision_mask")]
    pub collision_mask: u32,
    /// Si es true, el collider es sensor (trigger): detecta sin bloquear.
    #[serde(default)]
    pub is_trigger: bool,
    /// Restricciones por ejes estilo Unity (bits de RigidBodyConstraints:
    /// 1/2/4 posición XYZ, 8/16/32 rotación XYZ). 0 = libre (defecto).
    #[serde(default)]
    pub constraints: u8,
    /// Colliders primitivos compuestos (Fase 1.5). Vacío = camino
    /// histórico de un solo collider inferido de la malla.
    #[serde(default)]
    pub colliders: Vec<ColliderSpec>,
    /// Collider de malla sobre la geometría del modelo (Fase 1.5).
    #[serde(default)]
    pub mesh_collider: MeshColliderMode,
    /// Ruta del `.physmat.json` del Mesh Collider, relativa a Assets;
    /// "" = sin material (usa `body_fallback_material`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mesh_collider_material: String,
    /// Modelo de la malla del MeshCollider (`m_Mesh` de Unity), que puede
    /// diferir de la malla renderizada o existir sin MeshRenderer
    /// (p. ej. PhysicsRough/PhysicsDetail de NeoFPS). "" = usar la
    /// malla de la entidad, como hasta ahora.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mesh_collider_model: String,
    /// Sub-objeto del modelo anterior. "" = enlace por nombre.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mesh_collider_object: String,
    /// true = el Mesh Collider es sensor.
    #[serde(default)]
    pub mesh_collider_is_trigger: bool,
    /// `Collider.includeLayers` del Mesh Collider. Defecto 0.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub mesh_collider_include_layers: u32,
    /// `Collider.excludeLayers` del Mesh Collider. Defecto 0.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub mesh_collider_exclude_layers: u32,
    /// `Collider.layerOverridePriority` del Mesh Collider. Defecto 0.
    #[serde(default, skip_serializing_if = "es_cero_i32")]
    pub mesh_collider_layer_override_priority: i32,
    /// Amortiguación lineal (freno de velocidad). Defecto histórico 1.5.
    #[serde(default = "default_linear_damping")]
    pub linear_damping: f32,
    /// Amortiguación angular (freno de rotación). Defecto 0.0, el de Rapier.
    #[serde(default = "default_angular_damping")]
    pub angular_damping: f32,
    /// Iteraciones TOTALES del solver para el cuerpo. Defecto 4, la base de Rapier.
    #[serde(default = "default_solver_iterations")]
    pub solver_iterations: u32,
    /// Velocidad máxima de despenetración (m/s). 0.0 = sin límite.
    #[serde(default = "default_max_depenetration_velocity")]
    pub max_depenetration_velocity: f32,
    /// solverVelocityIterations del cuerpo. Comparte contador con solver_iterations
    /// en Rapier: manda el máximo. Defecto 4.
    #[serde(default = "default_solver_velocity_iterations")]
    pub solver_velocity_iterations: u32,
    /// `Rigidbody.includeLayers` (Unity): capas ADICIONALES a la
    /// matriz que los colliders del cuerpo pueden contactar.
    /// Defecto 0 = sin override. (Antes era u32::MAX con semántica
    /// de lista blanca; la app migra ese valor autorado a 0.)
    #[serde(default)]
    pub include_layers: u32,
    /// excludeLayers por cuerpo (Unity): capas con las que NO colisiona. Defecto 0.
    #[serde(default)]
    pub exclude_layers: u32,
    /// automaticCenterOfMass (Unity): COM desde los colliders. Defecto true.
    #[serde(default = "default_true")]
    pub automatic_center_of_mass: bool,
    /// automaticInertiaTensor (Unity): inercia desde los colliders. Defecto true.
    #[serde(default = "default_true")]
    pub automatic_inertia_tensor: bool,
    /// Si el cuerpo responde a la gravedad del mundo.
    #[serde(default = "default_true")]
    pub use_gravity: bool,
    /// Detección continua de colisiones (CCD).
    #[serde(default)]
    pub ccd: bool,
    /// Interpolación de render entre pasos fijos (estilo Unity).
    #[serde(default)]
    pub interpolate: bool,
}

fn default_linear_damping() -> f32 {
    1.5
}

fn default_angular_damping() -> f32 {
    0.0
}

fn default_max_depenetration_velocity() -> f32 {
    0.0
}

fn default_solver_iterations() -> u32 {
    4
}

fn default_solver_velocity_iterations() -> u32 {
    4
}

fn default_true() -> bool {
    true
}

/// Eje histórico de las cápsulas: Y.
fn default_direction_y() -> String {
    "Y".to_string()
}

/// `skip_serializing_if` de `ColliderSpec::direction`: no se escribe el eje
/// histórico, así las escenas existentes no cambian al guardarse.
#[allow(clippy::ptr_arg)]
fn es_y(s: &String) -> bool {
    s == "Y"
}

impl Default for PhysicsData {
    fn default() -> Self {
        Self {
            body_type: "Dynamic".into(),
            // Corrección de D3m3tr10 (2026-11-19): un objeto nuevo nace
            // SOLO con Collider, como en Unity; el Rigidbody se añade a
            // mano. El Default de creación no trae Rigidbody (el default
            // de CARGA serde es otro: los .json viejos sin el campo
            // siguen cargando con RB, como fueron creados).
            has_rigidbody: false,
            has_collider: true,
            interpolate: false,
            mass: 1.0,
            // La creación no lleva legado: fricción 0.7 y rebote 0.05 salen
            // de PhysicsMaterial::PROJECT_DEFAULT vía body_fallback_material.
            legacy_friction: None,
            legacy_restitution: None,
            box_extents: [0.5, 0.5, 0.5],
            box_offset: [0.0, 0.0, 0.0],
            linear_velocity: [0.0, 0.0, 0.0],
            layer: 0,
            collision_mask: u32::MAX,
            is_trigger: false,
            constraints: 0,
            colliders: Vec::new(),
            solver_velocity_iterations: 4,
            include_layers: 0,
            exclude_layers: 0,
            automatic_center_of_mass: true,
            automatic_inertia_tensor: true,
            mesh_collider: MeshColliderMode::None,
            mesh_collider_material: String::new(),
            mesh_collider_model: String::new(),
            mesh_collider_object: String::new(),
            mesh_collider_is_trigger: false,
            mesh_collider_include_layers: 0,
            mesh_collider_exclude_layers: 0,
            mesh_collider_layer_override_priority: 0,
            linear_damping: 1.5,
            angular_damping: 0.0,
            solver_iterations: 4,
            max_depenetration_velocity: 0.0,
            use_gravity: true,
            ccd: false,
        }
    }
}

impl PhysicsData {
    /// Material que se aplica a un collider de este cuerpo sin `.physmat.json`
    /// asignado. Compone el legado sobre PROJECT_DEFAULT:
    /// - dynamic_friction = legacy_friction o el del proyecto;
    /// - static_friction = siempre el del proyecto (el legado no la guarda);
    /// - bounciness = legacy_restitution o el del proyecto;
    /// - combines = los del proyecto (Average).
    pub fn body_fallback_material(&self) -> crate::physics_material::PhysicsMaterial {
        use crate::physics_material::PhysicsMaterial;
        let base = PhysicsMaterial::PROJECT_DEFAULT;
        PhysicsMaterial {
            dynamic_friction: self.legacy_friction.unwrap_or(base.dynamic_friction),
            static_friction: base.static_friction,
            bounciness: self.legacy_restitution.unwrap_or(base.bounciness),
            friction_combine: base.friction_combine,
            bounce_combine: base.bounce_combine,
        }
    }

    /// Añade un collider primitivo a la lista y marca el componente
    /// Collider como presente (P3: cada spec es un componente).
    pub fn anadir_collider(&mut self, spec: ColliderSpec) {
        self.colliders.push(spec);
        self.has_collider = true;
    }

    /// Duplica el collider `idx` justo después del original. `false` si
    /// `idx` está fuera de rango (no toca nada).
    pub fn duplicar_collider(&mut self, idx: usize) -> bool {
        if idx >= self.colliders.len() {
            return false;
        }
        let copia = self.colliders[idx].clone();
        self.colliders.insert(idx + 1, copia);
        self.has_collider = true;
        true
    }

    /// Extrae el collider `idx`. Si la lista queda vacía y no hay Mesh
    /// Collider, apaga `has_collider`: la lista vacía sin mesh es el
    /// estado «inferido legacy» y resucitaría un collider que el usuario
    /// acaba de quitar.
    pub fn quitar_collider(&mut self, idx: usize) -> Option<ColliderSpec> {
        if idx >= self.colliders.len() {
            return None;
        }
        let quitado = self.colliders.remove(idx);
        if self.colliders.is_empty()
            && matches!(self.mesh_collider, MeshColliderMode::None)
        {
            self.has_collider = false;
        }
        Some(quitado)
    }

    /// Quita el Mesh Collider (modo a `None`). Si no quedan specs, apaga
    /// `has_collider` por la misma regla que `quitar_collider`.
    pub fn quitar_mesh_collider(&mut self) {
        self.mesh_collider = MeshColliderMode::None;
        if self.colliders.is_empty() {
            self.has_collider = false;
        }
    }

    /// Número de colliders efectivos de la entidad: los specs, más el de
    /// malla si lo hay, más el inferido legacy si la lista está vacía sin
    /// mesh. 0 si el componente Collider no está presente.
    pub fn total_colliders(&self) -> usize {
        if !self.has_collider {
            return 0;
        }
        let mut total = self.colliders.len();
        if !matches!(self.mesh_collider, MeshColliderMode::None) {
            total += 1;
        }
        if self.colliders.is_empty()
            && matches!(self.mesh_collider, MeshColliderMode::None)
        {
            total += 1;
        }
        total
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptComponentData {
    pub class_name: String,
    /// Con `#[serde(default)]`: una escena cuyo script_data solo trae
    /// class_name debe cargar igual (antes tumbaba la escena entera).
    #[serde(default = "default_move_speed")]
    pub move_speed: f32,
    #[serde(default = "default_jump_velocity")]
    pub jump_velocity: f32,
    #[serde(default)]
    pub auto_demo: bool,
    /// Campos serializados del script (C0b): nombre → valor JSON tal como
    /// venía en la escena de Unity (escalares, vectores como objetos
    /// `{x, y, z}`, listas anidadas). Las referencias a objetos de Unity
    /// no se transportan en v1. Vacío en escenas anteriores a C0b o sin
    /// campos; con `skip_serializing_if` las escenas viejas no cambian.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub campos: std::collections::BTreeMap<String, serde_json::Value>,
}

fn default_move_speed() -> f32 {
    3.8
}

fn default_jump_velocity() -> f32 {
    7.2
}

impl Default for ScriptComponentData {
    fn default() -> Self {
        Self {
            class_name: "GlassEngine.Core.Scripts.PlayerController".into(),
            move_speed: 3.8,
            jump_velocity: 7.2,
            auto_demo: false,
            campos: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSourceData {
    pub clip_name: String,
    pub volume: f32,
    pub pitch: f32,
    pub is_playing: bool,
    /// Bus de audio de la fuente (Fase 3): "master" | "music" | "sfx".
    #[serde(default = "default_audio_bus")]
    pub bus: String,
}

fn default_audio_bus() -> String {
    "sfx".to_string()
}

/// Datos de un emisor de partículas (Fase 8P): espejo serializado
/// de `glass_particles::EmitterConfig` más el `playing` autorado.
/// La app lo convierte en el emisor de runtime; si el dato cambia
/// en vivo (MCP), el pool se reinicia con la configuración nueva.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleEmitterData {
    #[serde(default = "default_particle_max")]
    pub max_particles: usize,
    #[serde(default = "default_particle_rate")]
    pub rate: f32,
    #[serde(default = "default_particle_lifetime")]
    pub lifetime: [f32; 2],
    #[serde(default = "default_particle_speed")]
    pub start_speed: [f32; 2],
    #[serde(default = "default_particle_size")]
    pub start_size: [f32; 2],
    #[serde(default = "default_particle_gravity")]
    pub gravity: [f32; 3],
    #[serde(default = "default_particle_drag")]
    pub drag: f32,
    /// "point" | "sphere" | "box" | "cone".
    #[serde(default = "default_particle_shape")]
    pub shape: String,
    /// Radio de la esfera o del disco del cono.
    #[serde(default = "default_particle_radius")]
    pub shape_radius: f32,
    /// Semiejes de la caja.
    #[serde(default = "default_particle_extents")]
    pub shape_extents: [f32; 3],
    /// Apertura del cono, en grados.
    #[serde(default = "default_particle_angle")]
    pub cone_angle: f32,
    #[serde(default)]
    pub local_space: bool,
    #[serde(default = "default_particle_color_start")]
    pub color_start: [f32; 4],
    #[serde(default = "default_particle_color_end")]
    pub color_end: [f32; 4],
    #[serde(default = "default_particle_size_end")]
    pub size_end_factor: f32,
    #[serde(default = "default_particle_rotation_speed")]
    pub rotation_speed: [f32; 2],
    #[serde(default)]
    pub stretched: bool,
    #[serde(default = "default_particle_stretch")]
    pub stretch_factor: f32,
    #[serde(default = "default_particle_seed")]
    pub seed: u32,
    #[serde(default = "default_particle_playing")]
    pub playing: bool,
}

fn default_particle_max() -> usize { 2000 }
fn default_particle_rate() -> f32 { 700.0 }
fn default_particle_lifetime() -> [f32; 2] { [1.6, 2.8] }
fn default_particle_speed() -> [f32; 2] { [1.2, 2.4] }
fn default_particle_size() -> [f32; 2] { [0.35, 0.6] }
fn default_particle_gravity() -> [f32; 3] { [0.0, 1.2, 0.0] }
fn default_particle_drag() -> f32 { 0.6 }
fn default_particle_shape() -> String { "cone".to_string() }
fn default_particle_radius() -> f32 { 0.45 }
fn default_particle_extents() -> [f32; 3] { [0.5, 0.5, 0.5] }
fn default_particle_angle() -> f32 { 18.0 }
fn default_particle_color_start() -> [f32; 4] { [1.0, 0.55, 0.12, 0.85] }
fn default_particle_color_end() -> [f32; 4] { [0.75, 0.08, 0.02, 0.0] }
fn default_particle_size_end() -> f32 { 0.25 }
fn default_particle_rotation_speed() -> [f32; 2] { [-1.2, 1.2] }
fn default_particle_stretch() -> f32 { 0.08 }
fn default_particle_seed() -> u32 { 1 }
fn default_particle_playing() -> bool { true }

impl Default for ParticleEmitterData {
    fn default() -> Self {
        Self {
            max_particles: default_particle_max(),
            rate: default_particle_rate(),
            lifetime: default_particle_lifetime(),
            start_speed: default_particle_speed(),
            start_size: default_particle_size(),
            gravity: default_particle_gravity(),
            drag: default_particle_drag(),
            shape: default_particle_shape(),
            shape_radius: default_particle_radius(),
            shape_extents: default_particle_extents(),
            cone_angle: default_particle_angle(),
            local_space: false,
            color_start: default_particle_color_start(),
            color_end: default_particle_color_end(),
            size_end_factor: default_particle_size_end(),
            rotation_speed: default_particle_rotation_speed(),
            stretched: false,
            stretch_factor: default_particle_stretch(),
            seed: default_particle_seed(),
            playing: default_particle_playing(),
        }
    }
}

impl Default for AudioSourceData {
    fn default() -> Self {
        Self {
            clip_name: "beep_440".into(),
            volume: 1.0,
            pitch: 1.0,
            is_playing: false,
            bus: "sfx".to_string(),
        }
    }
}

/// Filtro paso-bajo/paso-alto serializado de Unity (clases 169/165):
/// cutoff 10..22000 Hz y Q 1..10, defectos de Unity 5000/1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioPassFilterData {
    #[serde(default = "verdadero_audio")]
    pub enabled: bool,
    #[serde(default = "cutoff_defecto")]
    pub cutoff_frequency: f32,
    #[serde(default = "uno_audio")]
    pub resonance_q: f32,
}

fn verdadero_audio() -> bool { true }
fn uno_audio() -> f32 { 1.0 }
fn cutoff_defecto() -> f32 { 5000.0 }

impl Default for AudioPassFilterData {
    fn default() -> Self {
        Self { enabled: true, cutoff_frequency: 5000.0, resonance_q: 1.0 }
    }
}

/// Filtro de distorsión serializado de Unity (clase 170): nivel
/// 0..1, defecto 0.5.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioDistortionFilterData {
    #[serde(default = "verdadero_audio")]
    pub enabled: bool,
    #[serde(default = "mitad_audio")]
    pub distortion_level: f32,
}

fn mitad_audio() -> f32 { 0.5 }

impl Default for AudioDistortionFilterData {
    fn default() -> Self {
        Self { enabled: true, distortion_level: 0.5 }
    }
}

/// Filtro de eco serializado de Unity (clase 168): delay 10..5000
/// ms (defecto 500), decayRatio 0..1 (0.5), dry/wet 0..1 (1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioEchoFilterData {
    #[serde(default = "verdadero_audio")]
    pub enabled: bool,
    #[serde(default = "delay_defecto")]
    pub delay: f32,
    #[serde(default = "mitad_audio")]
    pub decay_ratio: f32,
    #[serde(default = "uno_audio")]
    pub dry_mix: f32,
    #[serde(default = "uno_audio")]
    pub wet_mix: f32,
}

fn delay_defecto() -> f32 { 500.0 }

impl Default for AudioEchoFilterData {
    fn default() -> Self {
        Self { enabled: true, delay: 500.0, decay_ratio: 0.5, dry_mix: 1.0, wet_mix: 1.0 }
    }
}

/// Filtro de reverberación serializado de Unity (clase 164), con
/// todos los mandos de la API y los defectos que la fachada C# ya
/// usa (.150). `reverb_preset` es el entero de AudioReverbPreset
/// (0 Off .. 27 User).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioReverbFilterData {
    #[serde(default = "verdadero_audio")]
    pub enabled: bool,
    #[serde(default = "preset_defecto")]
    pub reverb_preset: i32,
    #[serde(default)]
    pub dry_level: f32,
    #[serde(default = "room_defecto")]
    pub room: f32,
    #[serde(default = "room_hf_defecto")]
    pub room_hf: f32,
    #[serde(default)]
    pub room_lf: f32,
    #[serde(default = "decay_time_defecto")]
    pub decay_time: f32,
    #[serde(default = "decay_hf_defecto")]
    pub decay_hf_ratio: f32,
    #[serde(default = "reflections_level_defecto")]
    pub reflections_level: f32,
    #[serde(default = "reflections_delay_defecto")]
    pub reflections_delay: f32,
    #[serde(default = "reverb_level_defecto")]
    pub reverb_level: f32,
    #[serde(default = "reverb_delay_defecto")]
    pub reverb_delay: f32,
    #[serde(default = "cutoff_defecto")]
    pub hf_reference: f32,
    #[serde(default = "lf_reference_defecto")]
    pub lf_reference: f32,
    #[serde(default = "cien_audio")]
    pub density: f32,
    #[serde(default = "cien_audio")]
    pub diffusion: f32,
}

fn preset_defecto() -> i32 { 1 }
fn room_defecto() -> f32 { -1000.0 }
fn room_hf_defecto() -> f32 { -100.0 }
fn decay_time_defecto() -> f32 { 1.49 }
fn decay_hf_defecto() -> f32 { 0.83 }
fn reflections_level_defecto() -> f32 { -2602.0 }
fn reflections_delay_defecto() -> f32 { 0.007 }
fn reverb_level_defecto() -> f32 { 200.0 }
fn reverb_delay_defecto() -> f32 { 0.011 }
fn lf_reference_defecto() -> f32 { 250.0 }
fn cien_audio() -> f32 { 100.0 }

impl Default for AudioReverbFilterData {
    fn default() -> Self {
        Self {
            enabled: true,
            reverb_preset: 1,
            dry_level: 0.0,
            room: -1000.0,
            room_hf: -100.0,
            room_lf: 0.0,
            decay_time: 1.49,
            decay_hf_ratio: 0.83,
            reflections_level: -2602.0,
            reflections_delay: 0.007,
            reverb_level: 200.0,
            reverb_delay: 0.011,
            hf_reference: 5000.0,
            lf_reference: 250.0,
            density: 100.0,
            diffusion: 100.0,
        }
    }
}

/// Filtros de audio serializados de la entidad (.151): los valores
/// importados de Unity (clases 164/165/168/169/170) que la fachada
/// C# aplica al materializar cada filtro, como Unity entrega el
/// componente ya con sus valores. Sin filtros, el campo no se
/// escribe y las escenas viejas no cambian.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioFiltersData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_pass: Option<AudioPassFilterData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_pass: Option<AudioPassFilterData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distortion: Option<AudioDistortionFilterData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<AudioEchoFilterData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<AudioReverbFilterData>,
}

/// Tag de Unity que identifica la cámara principal (`Camera.main`):
/// «The first enabled Camera component that is tagged MainCamera»
/// (docs oficiales de Unity). El motor mantiene además `is_main`
/// como marca propia del editor; este tag es la autoridad al
/// importar y manda en la selección de la cámara de la vista.
pub const TAG_CAMARA_PRINCIPAL: &str = "MainCamera";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraData {
    pub fov: f32,
    pub near_clip: f32,
    pub far_clip: f32,
    pub is_main: bool,
    /// CameraClearFlags de Unity: 1 Skybox, 2 Color, 3 Depth, 4 Nothing.
    #[serde(default = "default_clear_flags")]
    pub clear_flags: i32,
    /// Color de fondo (SolidColor / fallback sin skybox), RGBA lineal.
    #[serde(default = "default_background")]
    pub background: [f32; 4],
    /// CullingMask de Unity por capas (bit n = capa n; -1 = todo).
    #[serde(default = "default_culling_mask")]
    pub culling_mask: i32,
    /// Depth de Unity: orden entre cámaras (mayor dibuja después).
    #[serde(default)]
    pub depth: f32,
}
fn default_clear_flags() -> i32 { 1 }
fn default_background() -> [f32; 4] { [0.19215687, 0.3019608, 0.4745098, 0.0] }
fn default_culling_mask() -> i32 { -1 }

impl Default for CameraData {
    fn default() -> Self {
        Self {
            fov: 60.0,
            near_clip: 0.1,
            far_clip: 1000.0,
            // Una cámara nueva no nace principal: crear una cámara
            // en el editor/MCP no debe competir con la MainCamera
            // de la escena (antes toda cámara nacía is_main=true).
            is_main: false,
            clear_flags: default_clear_flags(),
            background: default_background(),
            culling_mask: default_culling_mask(),
            depth: 0.0,
        }
    }
}

/// Niebla analítica lineal de la escena (Fase 2): vive en una entidad
/// (normalmente la cámara o una entidad «Environment»); la primera
/// entidad con este bloque manda. Presencia = niebla activa.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FogData {
    /// Color de la niebla en RGB lineal.
    pub color: [f32; 3],
    /// Distancia (m) a la que empieza la niebla.
    pub near: f32,
    /// Distancia (m) a la que la niebla es total.
    pub far: f32,
}

fn default_spot_outer_deg() -> f32 { 45.0 }
fn default_spot_inner_deg() -> f32 { 35.0 }
fn default_area_width() -> f32 { 5.0 }
fn default_area_height() -> f32 { 3.0 }
/// Al nacer, una luz proyecta sombra (como en Unity y como fija
/// `LightData::default`): una escena guardada antes de que el campo
/// existiera lo carga encendido, no apagado.
fn default_cast_shadow() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightData {
    pub light_type: String, // "Directional", "Point", "Spot", "Area"
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    /// Si esta luz proyecta sombra: en las puntuales, el motor le
    /// asigna uno de los 4 cubos del atlas compartido por orden de
    /// cercanía; en la direccional, el flag manda sobre el pase de
    /// sombras del sol (cascadas), como en Unity.
    #[serde(default = "default_cast_shadow")]
    pub cast_shadow: bool,
    #[serde(default = "default_spot_outer_deg")]
    pub spot_outer_deg: f32,
    #[serde(default = "default_spot_inner_deg")]
    pub spot_inner_deg: f32,
    /// Ancho del rectángulo emisor de una luz Area, en metros.
    #[serde(default = "default_area_width")]
    pub area_width: f32,
    /// Alto del rectángulo emisor de una luz Area, en metros.
    #[serde(default = "default_area_height")]
    pub area_height: f32,
    /// Luz horneada (Unity LightmapBakeType.Baked con contribución
    /// ya en lightmaps/probes): Unity no la evalúa en runtime; su
    /// luz vive en el lightmap. Evaluarla además como realtime
    /// lava la escena a blanco (DemoFacility: 262 luces).
    #[serde(default)]
    pub baked: bool,
}

impl Default for LightData {
    fn default() -> Self {
        Self {
            light_type: "Directional".into(),
            color: [1.0, 0.98, 0.92],
            intensity: 1.0,
            range: 10.0,
            cast_shadow: true,
            spot_outer_deg: 45.0,
            spot_inner_deg: 35.0,
            area_width: 5.0,
            area_height: 3.0,
            baked: false,
        }
    }
}

impl LightData {
    /// (cos_outer, cos_inner) del cono Spot con los ángulos saneados:
    /// outer se acota a [1°, 179°] e inner nunca supera a outer.
    /// Los grados guardados son el ángulo COMPLETO del cono (como en
    /// Unity y como lo dibuja el gizmo del editor); el shader compara
    /// contra el coseno del SEMIángulo, así que aquí se divide entre
    /// 2 — antes se pasaba el ángulo entero y un foco de 45° en el
    /// Inspector alumbraba 90° (defecto de campo del 2026-12-08,
    /// verificado por Análisis).
    pub fn spot_cone_cos(&self) -> (f32, f32) {
        let outer = self.spot_outer_deg.clamp(1.0, 179.0);
        let inner = self.spot_inner_deg.min(outer).max(0.0);
        (
            (outer * 0.5).to_radians().cos(),
            (inner * 0.5).to_radians().cos(),
        )
    }
}


// === G1: Ambiente de escena ===

/// Valores URP (Universal Render Pipeline) de referencia para el gradient
/// ambiente de 3 paradas (cielo / ecuador / suelo), en espacio lineal.
pub const URP_AMBIENT_SKY: [f32; 3] = [0.03697, 0.04215, 0.05455];
pub const URP_AMBIENT_EQUATOR: [f32; 3] = [0.01233, 0.01435, 0.01593];
pub const URP_AMBIENT_GROUND: [f32; 3] = [0.003671, 0.003335, 0.002709];
pub const URP_AMBIENT_INTENSITY: f32 = 1.0;

/// Valores que reproducen EXACTAMENTE la fórmula ambiente heredada
/// (hemisférica de dos paradas con factor 0,45–1,0) en las paradas
/// N.y ∈ {-1, 0, +1}; entre paradas el error es ≤ ~4 % del término
/// ambiente (dictamen G0/G1).
pub const LEGACY_AMBIENT_SKY: [f32; 3] = [0.82, 0.88, 1.0];
pub const LEGACY_AMBIENT_EQUATOR: [f32; 3] = [0.522, 0.52925, 0.561875];
pub const LEGACY_AMBIENT_GROUND: [f32; 3] = [0.279, 0.261, 0.2475];
pub const LEGACY_AMBIENT_INTENSITY_LIT: f32 = 0.25;
pub const LEGACY_AMBIENT_INTENSITY_UNLIT: f32 = 0.06;

/// Post de escena (G2, extendido a PPSv2/BIRP): exposición previa al
/// tonemapper, bloom (intensidad y umbral), viñeta (intensidad y
/// color) y color grading básico (saturación/contraste, -100..=100
/// como Unity). `tonemapper`: 0 None, 1 Neutral, 2 ACES (los valores
/// de `Tonemapper` de PPSv2). Los campos nuevos llevan el defecto
/// heredado del motor (ACES, umbral 1, viñeta negra, grading neutro)
/// para que una escena guardada antes de existir sigan viéndose
/// igual: `#[serde(default)]` los rellena desde `Default`.
/// La rodilla del bloom sigue siendo constante del motor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostComponent {
    pub exposure: f32,
    pub intensity: f32,
    pub vignette: f32,
    pub tonemapper: i32,
    pub bloom_threshold: f32,
    pub vignette_color: [f32; 3],
    pub saturation: f32,
    pub contrast: f32,
}

impl Default for PostComponent {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            intensity: 0.3,
            vignette: 0.22,
            tonemapper: LEGACY_POST_TONEMAPPER,
            bloom_threshold: LEGACY_POST_BLOOM_THRESHOLD,
            vignette_color: LEGACY_POST_VIGNETTE_COLOR,
            saturation: 0.0,
            contrast: 0.0,
        }
    }
}

/// Valores heredados del motor (lo que hoy es constante/entorno):
/// la exposición 1,5 que vivía en el post; bloom y viñeta iguales
/// a los defectos actuales; tonemapper ACES (el único que había),
/// umbral de bloom 1 y viñeta hacia negro.
pub const LEGACY_POST_EXPOSURE: f32 = 1.5;
pub const LEGACY_POST_INTENSITY: f32 = 0.3;
pub const LEGACY_POST_VIGNETTE: f32 = 0.22;
pub const LEGACY_POST_TONEMAPPER: i32 = 2;
pub const LEGACY_POST_BLOOM_THRESHOLD: f32 = 1.0;
pub const LEGACY_POST_VIGNETTE_COLOR: [f32; 3] = [0.0, 0.0, 0.0];

/// Origen de los valores de post resueltos para una escena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostSource {
    /// Hay al menos una entidad activa con `PostComponent` explícito.
    Explicit,
    /// Ninguna entidad lo declara: valores heredados, look de siempre.
    Legacy,
}

/// Resultado de resolver el post efectivo de una escena.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedPost {
    pub exposure: f32,
    pub intensity: f32,
    pub vignette: f32,
    pub tonemapper: i32,
    pub bloom_threshold: f32,
    pub vignette_color: [f32; 3],
    pub saturation: f32,
    pub contrast: f32,
    pub source: PostSource,
    /// Portadores activos adicionales ignorados (gana el primero).
    pub extra_carriers: usize,
}

impl ResolvedPost {
    /// El post heredado (sin portador): LEGACY_POST_*.
    pub fn legacy() -> Self {
        Self {
            exposure: LEGACY_POST_EXPOSURE,
            intensity: LEGACY_POST_INTENSITY,
            vignette: LEGACY_POST_VIGNETTE,
            tonemapper: LEGACY_POST_TONEMAPPER,
            bloom_threshold: LEGACY_POST_BLOOM_THRESHOLD,
            vignette_color: LEGACY_POST_VIGNETTE_COLOR,
            saturation: 0.0,
            contrast: 0.0,
            source: PostSource::Legacy,
            extra_carriers: 0,
        }
    }
}

/// Resuelve el post efectivo de la escena: la primera entidad ACTIVA
/// con `post` gana; sus canales se sanean (no finito o negativo →
/// defecto del componente) y se acotan: exposición 0..=8, intensidad
/// 0..=4, viñeta 0..=1, tonemapper 0..=2, umbral de bloom 0..=16,
/// color de viñeta 0..=4 por canal y saturación/contraste
/// -100..=100 (no finito → 0). Sin portador, modo Legacy.
pub fn resolve_post(entities: &[EntityData]) -> ResolvedPost {
    let carriers: Vec<&PostComponent> = entities
        .iter()
        .filter(|e| e.active)
        .filter_map(|e| e.post.as_ref())
        .collect();

    let Some(first) = carriers.first().copied() else {
        return ResolvedPost::legacy();
    };

    let default = PostComponent::default();
    let sanitize = |v: f32, fallback: f32, lo: f32, hi: f32| -> f32 {
        if !v.is_finite() || v < 0.0 {
            fallback
        } else {
            v.clamp(lo, hi)
        }
    };

    let sanitize_signed = |v: f32| -> f32 {
        if v.is_finite() { v.clamp(-100.0, 100.0) } else { 0.0 }
    };
    let sanitize_color = |c: [f32; 3]| -> [f32; 3] {
        c.map(|v| if v.is_finite() && v >= 0.0 { v.min(4.0) } else { 0.0 })
    };

    ResolvedPost {
        exposure: sanitize(first.exposure, default.exposure, 0.0, 8.0),
        intensity: sanitize(first.intensity, default.intensity, 0.0, 4.0),
        vignette: sanitize(first.vignette, default.vignette, 0.0, 1.0),
        tonemapper: first.tonemapper.clamp(0, 2),
        bloom_threshold: sanitize(
            first.bloom_threshold,
            default.bloom_threshold,
            0.0,
            16.0,
        ),
        vignette_color: sanitize_color(first.vignette_color),
        saturation: sanitize_signed(first.saturation),
        contrast: sanitize_signed(first.contrast),
        source: PostSource::Explicit,
        extra_carriers: carriers.len() - 1,
    }
}


/// Componente de ambiente de escena (G1): gradient de 3 paradas en
/// espacio lineal — `sky` hacia arriba, `equator` en horizontal y
/// `ground` hacia abajo — modulado por `intensity` (0..=8, tipo URP).
/// Lo porta cualquier entidad; la resolución usa la primera activa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmbientComponent {
    pub sky: [f32; 3],
    pub equator: [f32; 3],
    pub ground: [f32; 3],
    pub intensity: f32,
    /// Material de skybox de la escena (Unity
    /// `RenderSettings.m_SkyboxMaterial`): nombre del activo
    /// `assets/materials/<nombre>.material.json`. Solo se dibuja si
    /// su `skybox_kind` es "procedural" y la cámara de juego limpia
    /// con ClearFlags Skybox (1), como en Unity. None = sin skybox
    /// (el clear cae al background, comportamiento anterior).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skybox_material: Option<String>,
}

impl Default for AmbientComponent {
    fn default() -> Self {
        Self {
            sky: URP_AMBIENT_SKY,
            equator: URP_AMBIENT_EQUATOR,
            ground: URP_AMBIENT_GROUND,
            intensity: URP_AMBIENT_INTENSITY,
            skybox_material: None,
        }
    }
}

// ── Sombras · caja de sombra como dato de escena ─────────────────────

/// Caja de sombra del sol como dato de escena (Sombras): semiextensión de la
/// proyección ortográfica en metros de mundo y lado del mapa en téxeles.
/// La porta cualquier entidad (la de ajustes, p. ej. «Ambiente»); gana la
/// primera activa. Sin portador, la escena se comporta EXACTAMENTE como
/// antes de existir este componente (25 m / 2048).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShadowComponent {
    pub half_extent: f32,
    pub map_size: u32,
}

impl Default for ShadowComponent {
    fn default() -> Self {
        Self { half_extent: SHADOW_DEFAULT_HALF_EXTENT, map_size: SHADOW_DEFAULT_MAP_SIZE }
    }
}

/// Semiextensión histórica de la caja de sombra del sol (metros de mundo).
pub const SHADOW_DEFAULT_HALF_EXTENT: f32 = 25.0;
/// Lado histórico del mapa de sombras del sol (téxeles).
pub const SHADOW_DEFAULT_MAP_SIZE: u32 = 2048;
/// Lados de mapa que el renderer sabe recrear; `map_size` se ajusta al más
/// cercano de esta lista.
pub const SHADOW_MAP_SIZES: [u32; 3] = [1024, 2048, 4096];

/// Origen de los ajustes de sombra resueltos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowSource {
    /// Ninguna entidad activa declara `ShadowComponent`: defaults históricos.
    Legacy,
    /// La primera entidad activa con `ShadowComponent` aporta los ajustes.
    Explicit,
}

/// Caja de sombra efectiva de la escena (Sombras).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedShadow {
    pub half_extent: f32,
    pub map_size: u32,
    pub source: ShadowSource,
    /// Portadores activos con componente que NO ganaron (diagnóstico).
    pub extra_carriers: usize,
}

impl ResolvedShadow {
    /// Comportamiento previo al componente: 25 m / 2048.
    pub fn legacy() -> Self {
        Self {
            half_extent: SHADOW_DEFAULT_HALF_EXTENT,
            map_size: SHADOW_DEFAULT_MAP_SIZE,
            source: ShadowSource::Legacy,
            extra_carriers: 0,
        }
    }
}

/// Sanea la semiextensión: no finita o ≤ 0 → default histórico; el resto,
/// recortado al rango que el renderer admite ([5, 120] m).
fn sanitize_half_extent(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        SHADOW_DEFAULT_HALF_EXTENT
    } else {
        v.clamp(5.0, 120.0)
    }
}

/// Sanea el lado del mapa: 0 (o cualquier basura) → default histórico; el
/// resto, al valor admitido más cercano (empates → el mayor).
fn sanitize_map_size(v: u32) -> u32 {
    if v == 0 {
        return SHADOW_DEFAULT_MAP_SIZE;
    }
    let mut best = SHADOW_MAP_SIZES[0];
    for &cand in &SHADOW_MAP_SIZES[1..] {
        let d = cand.abs_diff(v);
        let d_best = best.abs_diff(v);
        if d < d_best || (d == d_best && cand > best) {
            best = cand;
        }
    }
    best
}

/// Resuelve la caja de sombra efectiva (Sombras): gana la primera entidad activa
/// con `ShadowComponent`; sin portador, `legacy()`. Aplica el mismo saneo que
/// el resto de datos de escena para que una escena mal escrita no rompa el
/// render.
pub fn resolve_shadow(entities: &[EntityData]) -> ResolvedShadow {
    let carriers: Vec<&ShadowComponent> = entities.iter().filter(|e| e.active).filter_map(|e| e.shadow.as_ref()).collect();
    let Some(first) = carriers.first().copied() else { return ResolvedShadow::legacy(); };
    ResolvedShadow {
        half_extent: sanitize_half_extent(first.half_extent),
        map_size: sanitize_map_size(first.map_size),
        source: ShadowSource::Explicit,
        extra_carriers: carriers.len() - 1,
    }
}

/// Origen de los valores de ambiente resueltos para una escena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientSource {
    /// Hay al menos una entidad activa con `AmbientComponent` explícito.
    Explicit,
    /// Ninguna entidad lo declara: valores heredados, look de siempre.
    Legacy,
}

/// Resultado de resolver el ambiente efectivo de una escena.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedAmbient {
    pub sky: [f32; 3],
    pub equator: [f32; 3],
    pub ground: [f32; 3],
    /// `None` en modo Legacy: la rama consumidora conserva su literal
    /// de intensidad actual (0,25 con sol / 0,06 sin sol).
    pub intensity: Option<f32>,
    pub source: AmbientSource,
    /// Portadores activos adicionales ignorados (gana el primero).
    pub extra_carriers: usize,
    /// Skybox declarado por el portador ganador
    /// (`AmbientComponent.skybox_material`); None en Legacy o si el
    /// portador no declara skybox. Nombre vacío se sanea a None.
    pub skybox_material: Option<String>,
}

impl ResolvedAmbient {
    /// El ambiente heredado (sin portador): colores LEGACY_* e
    /// intensidad None.
    pub fn legacy() -> Self {
        Self {
            sky: LEGACY_AMBIENT_SKY,
            equator: LEGACY_AMBIENT_EQUATOR,
            ground: LEGACY_AMBIENT_GROUND,
            intensity: None,
            source: AmbientSource::Legacy,
            extra_carriers: 0,
            skybox_material: None,
        }
    }
}

/// Resuelve el ambiente efectivo de la escena: la primera entidad
/// ACTIVA con `ambient` gana; sus canales se sanean (no finitos o
/// negativos → 0, sin tope superior) y la intensidad se acota a 0..=8
/// (no finita → 1,0). Sin portador, modo Legacy.
pub fn resolve_ambient(entities: &[EntityData]) -> ResolvedAmbient {
    let carriers: Vec<&AmbientComponent> = entities
        .iter()
        .filter(|e| e.active)
        .filter_map(|e| e.ambient.as_ref())
        .collect();

    let Some(first) = carriers.first().copied() else {
        return ResolvedAmbient::legacy();
    };

    let sanitize_channel = |v: f32| -> f32 {
        if !v.is_finite() || v < 0.0 { 0.0 } else { v }
    };
    let sanitize_rgb = |c: [f32; 3]| -> [f32; 3] {
        [sanitize_channel(c[0]), sanitize_channel(c[1]), sanitize_channel(c[2])]
    };
    let intensity = if !first.intensity.is_finite() {
        1.0
    } else {
        first.intensity.clamp(0.0, 8.0)
    };

    ResolvedAmbient {
        sky: sanitize_rgb(first.sky),
        equator: sanitize_rgb(first.equator),
        ground: sanitize_rgb(first.ground),
        intensity: Some(intensity),
        source: AmbientSource::Explicit,
        extra_carriers: carriers.len() - 1,
        skybox_material: first
            .skybox_material
            .as_ref()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty()),
    }
}

/// Migración G1 de una escena: si ninguna entidad activa porta
/// ambiente, añade AL FINAL una entidad "Ambiente" con los valores
/// heredados equivalentes. La intensidad es 0,25 si la escena tiene
/// alguna luz activa, de cualquier tipo (una escena alumbrada solo
/// por un Spot no es «sin luz» a efectos del ambiente; este
/// predicado es deliberadamente más amplio que
/// `SceneState::main_light`, que desde el arreglo del 2026-12-08
/// solo admite la direccional porque alimenta el término de sol)
/// — y 0,06 si no.
/// Devuelve la intensidad escrita, o None si ya había portador
/// (idempotente). `new_id` es el id para la entidad nueva.
pub fn migrate_scene_ambient(entities: &mut Vec<EntityData>, new_id: u64) -> Option<f32> {
    if resolve_ambient(entities).source == AmbientSource::Explicit {
        return None;
    }
    let has_main_light = entities.iter().any(|e| e.active && e.light.is_some());
    let intensity = if has_main_light {
        LEGACY_AMBIENT_INTENSITY_LIT
    } else {
        LEGACY_AMBIENT_INTENSITY_UNLIT
    };
    let mut carrier = EntityData::new(
        new_id,
        "Ambiente".into(),
        vec!["Transform".into(), "Ambiente".into()],
    );
    carrier.ambient = Some(AmbientComponent {
        sky: LEGACY_AMBIENT_SKY,
        equator: LEGACY_AMBIENT_EQUATOR,
        ground: LEGACY_AMBIENT_GROUND,
        intensity,
        skybox_material: None,
    });
    entities.push(carrier);
    Some(intensity)
}

/// Migración G2 de una escena: si ninguna entidad activa porta post,
/// añade AL FINAL una entidad "Post" con los valores heredados
/// equivalentes (exposición 1,5, bloom 0,3, viñeta 0,22). Devuelve
/// la exposición escrita, o None si ya había portador (idempotente).
/// `new_id` es el id para la entidad nueva.
pub fn migrate_scene_post(entities: &mut Vec<EntityData>, new_id: u64) -> Option<f32> {
    if resolve_post(entities).source == PostSource::Explicit {
        return None;
    }

    let mut nueva = EntityData::new(
        new_id,
        "Post".to_string(),
        vec!["Transform".to_string(), "Post".to_string()],
    );
    nueva.post = Some(PostComponent {
        exposure: LEGACY_POST_EXPOSURE,
        intensity: LEGACY_POST_INTENSITY,
        vignette: LEGACY_POST_VIGNETTE,
        ..PostComponent::default()
    });

    entities.push(nueva);
    Some(LEGACY_POST_EXPOSURE)
}

#[cfg(test)]
mod migrate_post_tests {
    use super::*;

    fn entidad_base(id: u64, nombre: &str) -> EntityData {
        EntityData::new(id, nombre.to_string(), vec!["Transform".to_string()])
    }


    #[test]
    fn multi_script_entidad_lleva_n_scripts() {
        let mut e = EntityData::new(1, "Personaje".into(), vec!["Transform".into()]);
        for clase in ["MouseAndGamepadAimController", "MotionController", "NeoCharacterController"] {
            e.add_script(ScriptComponentData {
                class_name: clase.into(),
                ..ScriptComponentData::default()
            });
        }
        assert_eq!(e.script_classes().len(), 3);
        assert_eq!(e.script.as_deref(), Some("MouseAndGamepadAimController"));
        // Ida y vuelta JSON: la lista viaja entera.
        let json = serde_json::to_string(&e).unwrap();
        let mut vuelta: EntityData = serde_json::from_str(&json).unwrap();
        vuelta.normalize_scripts();
        assert_eq!(vuelta.script_classes(), e.script_classes());
        // Escena vieja sin `scripts`: el singular sigue valiendo.
        let mut vieja = e.clone();
        vieja.scripts.clear();
        assert_eq!(vieja.script_classes(), vec!["MouseAndGamepadAimController"]);
    }

    #[test]
    fn migrate_adds_carrier() {
        let mut entidades = vec![entidad_base(1, "Main Camera"), entidad_base(2, "Directional Light")];
        let resultado = migrate_scene_post(&mut entidades, 3);

        assert_eq!(resultado, Some(LEGACY_POST_EXPOSURE));
        assert_eq!(entidades.len(), 3);

        let ultima = entidades.last().unwrap();
        assert_eq!(ultima.name, "Post");
        let post = ultima.post.as_ref().expect("la nueva entidad debe portar post");
        assert_eq!(post.exposure, LEGACY_POST_EXPOSURE);
        assert_eq!(post.intensity, LEGACY_POST_INTENSITY);
        assert_eq!(post.vignette, LEGACY_POST_VIGNETTE);
    }

    #[test]
    fn migrate_is_idempotent() {
        let mut entidades = vec![entidad_base(1, "Main Camera")];
        migrate_scene_post(&mut entidades, 2);
        let len_tras_primera = entidades.len();

        let resultado = migrate_scene_post(&mut entidades, 3);

        assert_eq!(resultado, None);
        assert_eq!(entidades.len(), len_tras_primera);
    }

    #[test]
    fn migrate_preserves_other_entities() {
        let mut entidades = vec![entidad_base(1, "Main Camera"), entidad_base(2, "Directional Light")];
        migrate_scene_post(&mut entidades, 3);

        assert_eq!(entidades[0].id, 1);
        assert_eq!(entidades[0].name, "Main Camera");
        assert_eq!(entidades[1].id, 2);
        assert_eq!(entidades[1].name, "Directional Light");
    }

    #[test]
    fn migrate_skips_when_carrier_exists() {
        let mut portador = entidad_base(1, "Post");
        portador.post = Some(PostComponent::default());
        let mut entidades = vec![portador];

        let resultado = migrate_scene_post(&mut entidades, 2);

        assert_eq!(resultado, None);
        assert_eq!(entidades.len(), 1);
    }
}
    /// Verificador G2: cada `*.scene.json` del directorio de migración
    /// carga con el cargador del motor y resuelve su post como Explicit
    /// con exactamente un portador y los valores heredados.
    /// `cargo test -p glass_core -- --ignored verify_scene_files_post`
    #[test]
    #[ignore]
    fn verify_scene_files_post() {
        let dir = std::env::var("GLASS_MIGRATE_DIR")
            .unwrap_or_else(|_| "../../assets/scenes".to_string());
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("no se pudo leer {dir}: {e}"))
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().ends_with(".scene.json"))
                    .unwrap_or(false)
            })
            .collect();
        paths.sort();
        assert!(!paths.is_empty(), "sin escenas en {dir}");
        for path in &paths {
            let mut state = SceneState::new();
            state
                .load_from_json(path.to_str().unwrap())
                .unwrap_or_else(|e| panic!("carga {}: {e}", path.display()));
            let post = state.post_settings();
            assert_eq!(
                post.source,
                PostSource::Explicit,
                "{} sin portador explícito",
                path.display()
            );
            assert_eq!(post.extra_carriers, 0, "{} con portadores extra", path.display());
            assert_eq!(post.exposure, LEGACY_POST_EXPOSURE);
            assert_eq!(post.intensity, LEGACY_POST_INTENSITY);
            assert_eq!(post.vignette, LEGACY_POST_VIGNETTE);
        }
        println!("verificadas {} escenas", paths.len());
    }


fn default_tope_perfil() -> u8 { 4 }
fn default_prioridad_perfil() -> f32 { 1.0 }

/// Perfil de iluminación de una luz (integración de iluminación):
/// política que la asignación de luces por objeto usa para puntuar,
/// agrupar y limitar cuántas luces de este perfil alumbran a un
/// mismo objeto, y si la luz proyecta sombra según su prioridad.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LightProfileData {
    /// Nombre del preset aplicado ("Vela", "Antorcha", "LinternaArma",
    /// "Panteon" o "Custom" si los valores se editaron a mano).
    pub preset: String,
    /// Máximo de luces de ESTE grupo que alumbran a un mismo objeto.
    #[serde(default = "default_tope_perfil")]
    pub tope_por_objeto: u8,
    /// Grupo de asignación: los topes se aplican por grupo.
    #[serde(default)]
    pub grupo: u8,
    /// Peso en el score de asignación (más = se asigna antes).
    #[serde(default = "default_prioridad_perfil")]
    pub prioridad: f32,
    /// Si es true, la luz solo proyecta sombra cuando su score medio
    /// supera `umbral_sombra` (con 4 cubos globales no caben todas).
    #[serde(default)]
    pub sombra_por_prioridad: bool,
    #[serde(default)]
    pub umbral_sombra: f32,
}

impl Default for LightProfileData {
    fn default() -> Self {
        Self {
            preset: "Custom".into(),
            tope_por_objeto: 4,
            grupo: 0,
            prioridad: 1.0,
            sombra_por_prioridad: false,
            umbral_sombra: 0.0,
        }
    }
}

impl LightProfileData {
    /// Perfil de un preset conocido; `None` si el nombre no existe.
    pub fn preset(nombre: &str) -> Option<Self> {
        match nombre {
            "Vela" => Some(Self {
                preset: "Vela".into(),
                tope_por_objeto: 4,
                grupo: 0,
                prioridad: 0.3,
                sombra_por_prioridad: false,
                umbral_sombra: 0.0,
            }),
            "Antorcha" => Some(Self {
                preset: "Antorcha".into(),
                tope_por_objeto: 4,
                grupo: 0,
                prioridad: 0.6,
                sombra_por_prioridad: false,
                umbral_sombra: 0.0,
            }),
            "LinternaArma" => Some(Self {
                preset: "LinternaArma".into(),
                tope_por_objeto: 2,
                grupo: 1,
                prioridad: 1.5,
                sombra_por_prioridad: false,
                umbral_sombra: 0.0,
            }),
            "Panteon" => Some(Self {
                preset: "Panteon".into(),
                tope_por_objeto: 4,
                grupo: 0,
                prioridad: 1.0,
                sombra_por_prioridad: true,
                umbral_sombra: 1.0,
            }),
            _ => None,
        }
    }

    /// Perfil implícito de una luz sin componente de perfil.
    pub fn implicito() -> Self {
        Self {
            preset: "Custom".into(),
            tope_por_objeto: 8,
            grupo: 0,
            prioridad: 1.0,
            sombra_por_prioridad: false,
            umbral_sombra: 0.0,
        }
    }
}

/// Modos de render del Canvas (V7): el canon. El campo sigue siendo
/// String en el JSON (compatibilidad con escenas guardadas); estos
/// consts son la única fuente de los literales.
pub const MODO_OVERLAY: &str = "ScreenSpaceOverlay";
pub const MODO_CAMERA: &str = "ScreenSpaceCamera";
pub const MODO_WORLD: &str = "WorldSpace";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasData {
    pub render_mode: String, // "ScreenSpaceOverlay", "ScreenSpaceCamera", "WorldSpace"
    pub reference_resolution: [f32; 2],
    pub match_width_or_height: f32,
    /// Cámara que fija el plano en modo Camera (id de entidad, patrón
    /// `parent`/`children`). None = la cámara de la vista (P2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<u64>,
    /// Distancia del plano a la cámara en modo Camera (mundo). None =
    /// derivada d = (h/2)/tan(fov/2) (P2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane_distance: Option<f32>,
    /// Orden entre canvas del mismo modo (P4). Default 0.
    #[serde(default)]
    pub sorting_order: i32,
}

impl Default for CanvasData {
    fn default() -> Self {
        Self {
            render_mode: MODO_OVERLAY.into(),
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
            camera: None,
            plane_distance: None,
            sorting_order: 0,
        }
    }
}

/// CanvasGroup de Unity (clase 225): controla un subárbol UI entero.
/// El alfa efectivo de un elemento es su alfa propio multiplicado por
/// el producto de los alfas de los grupos desde él hasta la raíz,
/// parando en un grupo con `ignore_parent_groups` (manual Unity
/// class-CanvasGroup). `interactable=false` deshabilita la entrada
/// del grupo y `blocks_raycasts=false` lo excluye del raycast gráfico.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CanvasGroupData {
    #[serde(default = "uno_f32")]
    pub alpha: f32,
    #[serde(default = "verdadero")]
    pub interactable: bool,
    #[serde(default = "verdadero")]
    pub blocks_raycasts: bool,
    #[serde(default)]
    pub ignore_parent_groups: bool,
}

fn uno_f32() -> f32 {
    1.0
}

fn verdadero() -> bool {
    true
}

impl Default for CanvasGroupData {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            interactable: true,
            blocks_raycasts: true,
            ignore_parent_groups: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RectTransformData {
    pub anchored_position: [f32; 2],
    pub size_delta: [f32; 2],
    pub anchor_min: [f32; 2],
    pub anchor_max: [f32; 2],
    pub pivot: [f32; 2],
}

/// Grupo de layout (Fase 5): recoloca a los hijos UI directos de la
/// entidad en fila o columna dentro de su rect, estilo Unity
/// (Horizontal/VerticalLayoutGroup reducido: padding y alineación del
/// bloque; V5b-1 añade Control Size — `child_control_*` toma el tamaño
/// preferido del hijo — y Force Expand — `child_force_expand_*`
/// reparte el sobrante a partes iguales entre los hijos que lo piden;
/// con los cuatro en `false` cada hijo conserva su tamaño, como antes).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutGroupData {
    /// "horizontal" o "vertical".
    #[serde(default = "default_layout_direction")]
    pub direction: String,
    /// Separación entre hijos (px de referencia).
    #[serde(default)]
    pub spacing: f32,
    /// Márgenes interiores [izquierda, arriba, derecha, abajo].
    #[serde(default)]
    pub padding: [f32; 4],
    /// Alineación del bloque en el interior del grupo. Acepta las 9
    /// posiciones de cuadrícula (`upper_left`, `upper_center`, `upper_right`,
    /// `middle_left`, `center`, `middle_right`, `lower_left`, `lower_center`,
    /// `lower_right`) o los alias heredados `start`, `center`, `end`.
    /// Para un grupo horizontal el eje principal toma la parte horizontal
    /// (left/center/right) y el eje cruzado la parte vertical
    /// (upper/middle/lower); en vertical se intercambian. Los alias
    /// equivalen a (start,start) / (center,center) / (end,end) y los valores
    /// desconocidos se comportan como `start`.
    #[serde(default = "default_layout_alignment")]
    pub alignment: String,
    /// Control Size (V5b-1): el grupo toma el tamaño preferido del hijo
    /// en ese eje (limitado por su mínimo). Sin control, el hijo conserva
    /// su tamaño de rect.
    #[serde(default)]
    pub child_control_width: bool,
    #[serde(default)]
    pub child_control_height: bool,
    /// Force Expand (V5b-1): con Control Size en ese eje, el sobrante se
    /// reparte entre los participantes. V5b-2: en proporción a los pesos
    /// `flexible_*` de cada hijo cuando hay alguno > 0; si no hay pesos,
    /// a partes iguales. Sin control en el eje, no tiene efecto.
    #[serde(default)]
    pub child_force_expand_width: bool,
    #[serde(default)]
    pub child_force_expand_height: bool,
}

fn default_layout_direction() -> String {
    "horizontal".into()
}

fn default_layout_alignment() -> String {
    "start".into()
}

impl Default for LayoutGroupData {
    fn default() -> Self {
        Self {
            direction: "horizontal".into(),
            spacing: 8.0,
            padding: [0.0, 0.0, 0.0, 0.0],
            alignment: "start".into(),
            child_control_width: false,
            child_control_height: false,
            child_force_expand_width: false,
            child_force_expand_height: false,
        }
    }
}

fn default_grid_cell_size() -> [f32; 2] {
    [100.0, 100.0]
}

fn default_grid_start_corner() -> String {
    "upper_left".into()
}

fn default_grid_start_axis() -> String {
    "horizontal".into()
}

fn default_grid_constraint() -> String {
    "flexible".into()
}

/// Componente Unity `GridLayoutGroup` (V5b-3, G5): rejilla de celdas
/// de tamaño fijo. La rejilla ignora los preferred/min/flexible de los
/// hijos (el tamaño de celda manda); solo respeta `ignore_layout`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridLayoutGroupData {
    /// Tamaño de cada celda [ancho, alto] (px de referencia).
    #[serde(default = "default_grid_cell_size")]
    pub cell_size: [f32; 2],
    /// Separación entre celdas [horizontal, vertical].
    #[serde(default)]
    pub spacing: [f32; 2],
    /// Márgenes interiores [izquierda, arriba, derecha, abajo].
    #[serde(default)]
    pub padding: [f32; 4],
    /// Esquina de inicio: "upper_left" | "upper_right" | "lower_left" | "lower_right".
    #[serde(default = "default_grid_start_corner")]
    pub start_corner: String,
    /// Eje de llenado: "horizontal" (fila a fila) | "vertical" (columna a columna).
    #[serde(default = "default_grid_start_axis")]
    pub start_axis: String,
    /// Alineación del BLOQUE de la rejilla dentro del interior del grupo.
    /// Mismo vocabulario que LayoutGroup: 9 posiciones + alias
    /// "start"/"center"/"end" (se resuelve con `resolver_alineacion`).
    #[serde(default = "default_layout_alignment")]
    pub alignment: String,
    /// "flexible" | "fixed_column_count" | "fixed_row_count".
    #[serde(default = "default_grid_constraint")]
    pub constraint: String,
    /// Número de columnas (fixed_column_count) o de filas (fixed_row_count). 0 = ignorado.
    #[serde(default)]
    pub constraint_count: u32,
}

impl Default for GridLayoutGroupData {
    fn default() -> Self {
        Self {
            cell_size: [100.0, 100.0],
            spacing: [0.0, 0.0],
            padding: [0.0; 4],
            start_corner: "upper_left".into(),
            start_axis: "horizontal".into(),
            alignment: "start".into(),
            constraint: "flexible".into(),
            constraint_count: 0,
        }
    }
}

/// Máscara rectangular (V5c, M1): recorta SOLO a sus descendientes; su
/// propio Graphic pinta entero. El padding encoge el rect de la máscara
/// por lado (px de canvas, escalados por el factor del canvas al
/// pintar). `softness` (M5) es el ancho del borde suave del clip en px
/// de pantalla: 1.0 = el mismo que el clip CSS; 0 = borde duro.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RectMask2DData {
    /// Márgenes interiores [izquierda, arriba, derecha, abajo].
    pub padding: [f32; 4],
    /// Ancho del borde suave del clip en px de pantalla.
    pub softness: f32,
}

impl Default for RectMask2DData {
    fn default() -> Self {
        Self {
            padding: [0.0; 4],
            softness: 1.0,
        }
    }
}

/// Tamaños de layout de un hijo (V5b-1, G7-mínimo): el grupo los lee
/// para decidir el tamaño del hijo cuando controla ese eje. `None` en
/// `min_*` = 0; `None` en `preferred_*` = medido (texto con el medidor
/// SDF, imagen y resto con su rect actual). `preferred_*` explícito
/// manda sobre lo medido. `ignore_layout` excluye al hijo del reparto:
/// conserva su rect y no consume espacio ni spacing. V5b-2 añade los
/// pesos `flexible_*` para el reparto del sobrante con Force Expand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LayoutElementData {
    #[serde(default)]
    pub min_width: Option<f32>,
    #[serde(default)]
    pub min_height: Option<f32>,
    #[serde(default)]
    pub preferred_width: Option<f32>,
    #[serde(default)]
    pub preferred_height: Option<f32>,
    /// Peso flexible en el eje horizontal (V5b-2): con Force Expand en
    /// el grupo, el sobrante se reparte en proporción a este peso.
    /// 0 = sin peso (reparto a partes iguales con los demás sin peso).
    #[serde(default)]
    pub flexible_width: f32,
    /// Peso flexible en el eje vertical (V5b-2). Igual que el horizontal.
    #[serde(default)]
    pub flexible_height: f32,
    #[serde(default)]
    pub ignore_layout: bool,
}

/// Ajuste de tamaño al contenido (V5b-2, G6): el RectTransform del
/// grupo se redimensiona a su contenido por eje, estilo Unity
/// (ContentSizeFitter: Unconstrained / MinSize / PreferredSize).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentSizeFitterData {
    /// "none" | "min" | "preferred" para el ancho.
    #[serde(default = "default_fit_none")]
    pub horizontal_fit: String,
    /// "none" | "min" | "preferred" para el alto.
    #[serde(default = "default_fit_none")]
    pub vertical_fit: String,
}

fn default_fit_none() -> String {
    "none".into()
}

impl Default for ContentSizeFitterData {
    fn default() -> Self {
        Self {
            horizontal_fit: "none".into(),
            vertical_fit: "none".into(),
        }
    }
}

/// Modo de ajuste de un eje del ContentSizeFitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoAjuste {
    Ninguno,
    Minimo,
    Preferido,
}

/// Resuelve un modo de ajuste ("none"/"min"/"preferred"). Valores
/// desconocidos caen a Ninguno.
pub fn resolver_ajuste(fit: &str) -> ModoAjuste {
    match fit {
        "min" => ModoAjuste::Minimo,
        "preferred" => ModoAjuste::Preferido,
        _ => ModoAjuste::Ninguno,
    }
}

/// Ajuste de proporción del propio RectTransform (Controles UI 2,
/// AspectRatioFitter, estilo Unity): el tamaño se adapta para que
/// ancho/alto sea `aspect_ratio`, sin tocar la posición.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIAspectRatioFitterData {
    /// "none" | "width_controls_height" | "height_controls_width" |
    /// "fit_in_parent" | "envelope_parent".
    #[serde(default = "default_aspect_none")]
    pub aspect_mode: String,
    /// Proporción ancho/alto (1.0 = cuadrado). <= 0 se trata como 1.0.
    #[serde(default = "default_aspect_ratio")]
    pub aspect_ratio: f32,
}

fn default_aspect_none() -> String {
    "none".into()
}

fn default_aspect_ratio() -> f32 {
    1.0
}

impl Default for UIAspectRatioFitterData {
    fn default() -> Self {
        Self {
            aspect_mode: "none".into(),
            aspect_ratio: 1.0,
        }
    }
}

/// Modo de ajuste de proporción de un AspectRatioFitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoAspecto {
    Ninguno,
    AnchoMandaAlto,
    AltoMandaAncho,
    AjustarAlPadre,
    EnvolverAlPadre,
}

/// Resuelve un modo de aspecto. Valores desconocidos caen a Ninguno.
pub fn resolver_modo_aspecto(mode: &str) -> ModoAspecto {
    match mode {
        "width_controls_height" => ModoAspecto::AnchoMandaAlto,
        "height_controls_width" => ModoAspecto::AltoMandaAncho,
        "fit_in_parent" => ModoAspecto::AjustarAlPadre,
        "envelope_parent" => ModoAspecto::EnvolverAlPadre,
        _ => ModoAspecto::Ninguno,
    }
}

/// Resuelve `alignment` en la pareja (eje principal, eje cruzado) del
/// grupo, cada componente en {"start", "center", "end"}. Acepta las 9
/// posiciones (upper/middle/lower × left/center/right) y los alias
/// legados "start"/"center"/"end" (mismo valor en ambos ejes). Cualquier
/// valor desconocido cae a ("start", "start").
pub fn resolver_alineacion(alignment: &str, horizontal: bool) -> (&'static str, &'static str) {
    // Alias legados: mismo valor en ambos ejes. "center" de las 9 posiciones
    // resuelve a ("center", "center") por este mismo camino, así que no
    // necesita brazo adicional abajo.
    match alignment {
        "start" => return ("start", "start"),
        "center" => return ("center", "center"),
        "end" => return ("end", "end"),
        _ => {}
    }

    // Descomponer las 9 posiciones en (parte vertical, parte horizontal).
    let (vert, horiz) = match alignment {
        "upper_left" => ("upper", "left"),
        "upper_center" => ("upper", "center"),
        "upper_right" => ("upper", "right"),
        "middle_left" => ("middle", "left"),
        "middle_right" => ("middle", "right"),
        "lower_left" => ("lower", "left"),
        "lower_center" => ("lower", "center"),
        "lower_right" => ("lower", "right"),
        // Desconocido → start en ambos ejes.
        _ => ("upper", "left"),
    };

    // Mapear cada parte al eje correspondiente.
    let eje = |parte: &str| -> &'static str {
        match parte {
            "left" | "upper" => "start",
            "center" | "middle" => "center",
            "right" | "lower" => "end",
            _ => "start",
        }
    };

    if horizontal {
        // Principal = horizontal (left/center/right); cruzado = vertical (upper/middle/lower).
        (eje(horiz), eje(vert))
    } else {
        // Principal = vertical (upper/middle/lower); cruzado = horizontal (left/center/right).
        (eje(vert), eje(horiz))
    }
}

/// Recoloca los rects de los hijos dentro del rect del grupo
/// (Fase 5): eje principal en orden, con el espaciado y el bloque
/// alineado; eje cruzado alineado por hijo. Los tamaños no cambian.
/// Función pura.
pub fn layout_group_rects(
    group_rect: [f32; 4],
    group: &LayoutGroupData,
    children: &[[f32; 4]],
) -> Vec<[f32; 4]> {
    if children.is_empty() {
        return Vec::new();
    }
    let inner = [
        group_rect[0] + group.padding[0],
        group_rect[1] + group.padding[1],
        (group_rect[2] - group.padding[0] - group.padding[2]).max(0.0),
        (group_rect[3] - group.padding[1] - group.padding[3]).max(0.0),
    ];
    let horizontal = group.direction != "vertical";
    let (main_align, cross_align) = resolver_alineacion(&group.alignment, horizontal);
    let main = |r: &[f32; 4]| if horizontal { r[2] } else { r[3] };
    let total: f32 = children.iter().map(main).sum::<f32>()
        + group.spacing * (children.len() as f32 - 1.0);
    let inner_main = if horizontal { inner[2] } else { inner[3] };
    let bloque = match main_align {
        "center" => (inner_main - total) * 0.5,
        "end" => inner_main - total,
        _ => 0.0,
    };
    let mut cursor = (if horizontal { inner[0] } else { inner[1] }) + bloque;
    let mut out = Vec::with_capacity(children.len());
    for r in children {
        let cross_size = if horizontal { r[3] } else { r[2] };
        let inner_cross = if horizontal { inner[3] } else { inner[2] };
        let off_cross = match cross_align {
            "center" => (inner_cross - cross_size) * 0.5,
            "end" => inner_cross - cross_size,
            _ => 0.0,
        };
        let mut nr = *r;
        if horizontal {
            nr[0] = cursor;
            nr[1] = inner[1] + off_cross;
            cursor += r[2] + group.spacing;
        } else {
            nr[1] = cursor;
            nr[0] = inner[0] + off_cross;
            cursor += r[3] + group.spacing;
        }
        out.push(nr);
    }
    out
}

/// Calcula el número de columnas de la rejilla según `constraint`
/// (V5b-3, G5). fixed_column_count -> max(count, 1); fixed_row_count
/// -> ceil(n / max(count, 1)); flexible -> floor((inner_w + spacing_x)
/// / (cell_w + spacing_x)), mínimo 1; si cell_w + spacing_x <= 0 -> 1.
/// Un `constraint` desconocido se comporta como flexible.
pub fn calcular_columnas_grid(grid: &GridLayoutGroupData, n: usize, inner_w: f32) -> usize {
    match grid.constraint.as_str() {
        "fixed_column_count" => grid.constraint_count.max(1) as usize,
        "fixed_row_count" => {
            let filas = grid.constraint_count.max(1) as usize;
            n.div_ceil(filas)
        }
        _ => {
            let cw = grid.cell_size[0];
            let sp = grid.spacing[0];
            if cw + sp <= 0.0 {
                1
            } else {
                (((inner_w + sp) / (cw + sp)).floor() as usize).max(1)
            }
        }
    }
}

/// Coloca los rects de los hijos en una rejilla de celdas de tamaño
/// fijo (V5b-3, G5), estilo Unity GridLayoutGroup. `children` ya viene
/// filtrado por el llamador (solo participantes). El tamaño de celda
/// manda: no respeta min/preferred/flexible de los hijos. El bloque
/// completo se alinea dentro del interior del grupo. Función pura.
pub fn layout_grid_rects(
    group_rect: [f32; 4],
    grid: &GridLayoutGroupData,
    children: &[[f32; 4]],
) -> Vec<[f32; 4]> {
    if children.is_empty() {
        return Vec::new();
    }
    let n = children.len();
    let inner = [
        group_rect[0] + grid.padding[0],
        group_rect[1] + grid.padding[1],
        (group_rect[2] - grid.padding[0] - grid.padding[2]).max(0.0),
        (group_rect[3] - grid.padding[1] - grid.padding[3]).max(0.0),
    ];
    let cell_w = grid.cell_size[0];
    let cell_h = grid.cell_size[1];
    let sp_x = grid.spacing[0];
    let sp_y = grid.spacing[1];
    let cols = calcular_columnas_grid(grid, n, inner[2]);
    let filas = n.div_ceil(cols);
    let block_w = cols as f32 * cell_w + sp_x * (cols as f32 - 1.0);
    let block_h = filas as f32 * cell_h + sp_y * (filas as f32 - 1.0);
    // horizontal=true siempre: la pareja se lee como (horizontal, vertical).
    let (h_align, v_align) = resolver_alineacion(&grid.alignment, true);
    let x0 = inner[0]
        + match h_align {
            "center" => (inner[2] - block_w) * 0.5,
            "end" => inner[2] - block_w,
            _ => 0.0,
        };
    let y0 = inner[1]
        + match v_align {
            "center" => (inner[3] - block_h) * 0.5,
            "end" => inner[3] - block_h,
            _ => 0.0,
        };
    let vertical = grid.start_axis == "vertical";
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let (mut fila, mut col) = if vertical {
            (k % filas, k / filas)
        } else {
            (k / cols, k % cols)
        };
        match grid.start_corner.as_str() {
            "upper_right" => col = cols - 1 - col,
            "lower_left" => fila = filas - 1 - fila,
            "lower_right" => {
                col = cols - 1 - col;
                fila = filas - 1 - fila;
            }
            _ => {}
        }
        out.push([
            x0 + col as f32 * (cell_w + sp_x),
            y0 + fila as f32 * (cell_h + sp_y),
            cell_w.max(10.0),
            cell_h.max(10.0),
        ]);
    }
    out
}

/// Entrada por nodo que necesita la pasada bottom-up de preferidos
/// (V5b-1). Se construye en glass_ui porque los datos de texto/imagen
/// viven en NodoDocumento.
pub struct EntradaPreferido<'a> {
    pub padre: Option<usize>,
    pub hijos: &'a [usize],
    pub activo: bool,
    pub rect_actual: [f32; 4],
    pub layout_group: Option<&'a LayoutGroupData>,
    pub layout_element: Option<&'a LayoutElementData>,
    /// (contenido, font_size resuelto, letter_spacing resuelto).
    pub texto: Option<(&'a str, f32, f32)>,
    /// Rejilla (V5b-3, G5). Gana a `layout_group` si ambos coexisten.
    pub grid_layout: Option<&'a GridLayoutGroupData>,
}

/// Medidor de texto para la pasada bottom-up: (contenido, font_size,
/// ancho_max, letter_spacing) -> (ancho, alto) preferidos.
pub type MedirTextoFn<'a> = dyn Fn(&str, f32, f32, f32) -> (f32, f32) + 'a;

/// Post-orden: hijos antes que el padre. Devuelve [ancho, alto]
/// preferido por nodo, en unidades de referencia. Nodo inactivo =>
/// (0,0). Función pura (el medidor entra como clausura para no acoplar
/// glass_core a ab_glyph).
pub fn calcular_preferidos_bottom_up(
    nodos: &[EntradaPreferido<'_>],
    medir: &MedirTextoFn<'_>,
) -> Vec<[f32; 2]> {
    calcular_tamanos_bottom_up(nodos, medir, false)
}

/// Post-orden de tamaños MÍNIMOS (V5b-2, G6): misma pasada que los
/// preferidos, agregando mínimos. Nodo inactivo => (0,0). Un mínimo
/// explícito por eje manda; un grupo sin mínimo explícito agrega los
/// mínimos de sus participantes (+ spacing + padding); grupo vacío =
/// solo padding; Texto/Imagen sin mínimo explícito = (0,0) (pueden
/// encoger a cero). Sin clamp final: el mínimo ES el suelo.
pub fn calcular_minimos_bottom_up(
    nodos: &[EntradaPreferido<'_>],
    medir: &MedirTextoFn<'_>,
) -> Vec<[f32; 2]> {
    calcular_tamanos_bottom_up(nodos, medir, true)
}

fn calcular_tamanos_bottom_up(
    nodos: &[EntradaPreferido<'_>],
    medir: &MedirTextoFn<'_>,
    minimo: bool,
) -> Vec<[f32; 2]> {
    let mut tam = vec![[0.0f32; 2]; nodos.len()];

    // Orden post-orden explícito por pila (sin recursión).
    fn post_orden(nodos: &[EntradaPreferido<'_>]) -> Vec<usize> {
        let mut out = Vec::with_capacity(nodos.len());
        let mut pila: Vec<(usize, bool)> = Vec::new();
        for raiz in 0..nodos.len() {
            if nodos[raiz].padre.is_some() {
                continue;
            }
            pila.push((raiz, false));
            while let Some((i, expandido)) = pila.pop() {
                if expandido {
                    out.push(i);
                } else {
                    pila.push((i, true));
                    for &h in nodos[i].hijos.iter().rev() {
                        if h < nodos.len() {
                            pila.push((h, false));
                        }
                    }
                }
            }
        }
        out
    }

    for i in post_orden(nodos) {
        let n = &nodos[i];
        if !n.activo {
            tam[i] = [0.0, 0.0];
            continue;
        }
        // Explícito por eje manda siempre (preferred_* o min_* según modo).
        let exp_a = n.layout_element.and_then(|e| {
            if minimo {
                e.min_width
            } else {
                e.preferred_width
            }
        });
        let exp_b = n.layout_element.and_then(|e| {
            if minimo {
                e.min_height
            } else {
                e.preferred_height
            }
        });

        let (mut tw, mut th) = match (exp_a, exp_b) {
            (Some(w), Some(h)) => (w, h),
            _ => {
                if let Some(grid) = n.grid_layout {
                    // Rejilla (V5b-3, G5): la extensión es cols*celda +
                    // spacing + padding; el mínimo es el mismo (celdas
                    // fijas). Gana a layout_group si ambos coexisten.
                    let pad_x = grid.padding[0] + grid.padding[2];
                    let pad_y = grid.padding[1] + grid.padding[3];
                    let mut n_part = 0usize;
                    for &h in n.hijos {
                        if h >= nodos.len() {
                            continue;
                        }
                        let hijo = &nodos[h];
                        if !hijo.activo {
                            continue;
                        }
                        if hijo
                            .layout_element
                            .map(|e| e.ignore_layout)
                            .unwrap_or(false)
                        {
                            continue;
                        }
                        n_part += 1;
                    }
                    if n_part == 0 {
                        if minimo {
                            (pad_x, pad_y)
                        } else {
                            (n.rect_actual[2], n.rect_actual[3])
                        }
                    } else {
                        let inner_w = (n.rect_actual[2] - pad_x).max(0.0);
                        let cols = calcular_columnas_grid(grid, n_part, inner_w);
                        let filas = n_part.div_ceil(cols);
                        let pw = cols as f32 * grid.cell_size[0]
                            + grid.spacing[0] * (cols as f32 - 1.0)
                            + pad_x;
                        let ph = filas as f32 * grid.cell_size[1]
                            + grid.spacing[1] * (filas as f32 - 1.0)
                            + pad_y;
                        (pw, ph)
                    }
                } else if let Some(g) = n.layout_group {
                    let horizontal = g.direction != "vertical";
                    let mut suma = 0.0f32;
                    let mut n_part = 0.0f32;
                    let mut max_cruz = 0.0f32;
                    for &h in n.hijos {
                        if h >= nodos.len() {
                            continue;
                        }
                        let hijo = &nodos[h];
                        if !hijo.activo {
                            continue;
                        }
                        if hijo
                            .layout_element
                            .map(|e| e.ignore_layout)
                            .unwrap_or(false)
                        {
                            continue;
                        }
                        let p = tam[h];
                        let principal = if horizontal { p[0] } else { p[1] };
                        let cruzado = if horizontal { p[1] } else { p[0] };
                        suma += principal;
                        n_part += 1.0;
                        if cruzado > max_cruz {
                            max_cruz = cruzado;
                        }
                    }
                    if n_part == 0.0 {
                        if minimo {
                            // Sin hijos no hay contenido: solo padding.
                            (g.padding[0] + g.padding[2], g.padding[1] + g.padding[3])
                        } else {
                            (n.rect_actual[2], n.rect_actual[3])
                        }
                    } else {
                        let interior_principal = suma + g.spacing * (n_part - 1.0);
                        let pad_principal = if horizontal {
                            g.padding[0] + g.padding[2]
                        } else {
                            g.padding[1] + g.padding[3]
                        };
                        let pad_cruzado = if horizontal {
                            g.padding[1] + g.padding[3]
                        } else {
                            g.padding[0] + g.padding[2]
                        };
                        let p_pr = interior_principal + pad_principal;
                        let p_cr = max_cruz + pad_cruzado;
                        if horizontal { (p_pr, p_cr) } else { (p_cr, p_pr) }
                    }
                } else if let Some((txt, tam_f, ls)) = n.texto {
                    if minimo {
                        // Un texto puede encoger a cero; su mínimo es 0.
                        (0.0, 0.0)
                    } else {
                        let w = medir(txt, tam_f, f32::INFINITY, ls).0;
                        let h = medir(txt, tam_f, w, ls).1;
                        (w, h)
                    }
                } else {
                    // Imagen y cualquier otra hoja: rect actual (preferido)
                    // o cero (mínimo: puede encoger a nada).
                    if minimo {
                        (0.0, 0.0)
                    } else {
                        (n.rect_actual[2], n.rect_actual[3])
                    }
                }
            }
        };

        if let Some(w) = exp_a {
            tw = w;
        }
        if let Some(h) = exp_b {
            th = h;
        }
        if minimo {
            tam[i] = [tw, th];
        } else {
            let minw = n.layout_element.and_then(|e| e.min_width).unwrap_or(0.0);
            let minh = n.layout_element.and_then(|e| e.min_height).unwrap_or(0.0);
            tam[i] = [tw.max(minw), th.max(minh)];
        }
    }
    tam
}

/// Desplazamiento horizontal de la negrita sintética (Text finos):
/// la segunda pasada del glifo se pinta a este desplazamiento, y el
/// avance de cada glifo crece en lo mismo — UNA sola definición para
/// que mapa, medida y pintor coincidan. Función pura.
pub fn desplazamiento_negrita(tamano: f32) -> f32 {
    (tamano * 0.05).max(0.5)
}

/// Tipo de imagen (Image finos, paquete 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoImagen {
    Simple,
    Sliced,
    Tiled,
    Filled,
}

/// Resuelve un tipo de imagen. Valores desconocidos caen a Simple.
pub fn resolver_tipo_imagen(tipo: &str) -> TipoImagen {
    match tipo {
        "Sliced" => TipoImagen::Sliced,
        "Tiled" => TipoImagen::Tiled,
        "Filled" => TipoImagen::Filled,
        _ => TipoImagen::Simple,
    }
}

/// Método de relleno (Image finos, paquete 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetodoRelleno {
    Horizontal,
    Vertical,
}

/// Resuelve un método de relleno. Los radiales (Radial90/180/360) no se
/// pintan en este paquete y cualquier valor desconocido cae a Horizontal.
pub fn resolver_metodo_relleno(metodo: &str) -> MetodoRelleno {
    match metodo {
        "Vertical" => MetodoRelleno::Vertical,
        _ => MetodoRelleno::Horizontal,
    }
}

/// Transición de un Button entre estados (Controles UI 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransicionBoton {
    Ninguna,
    TinteColor,
    CambioSprite,
    Animacion,
}

/// Resuelve una transición de botón. Valores desconocidos caen a None
/// (comportamiento legado: el color es target_graphic_color / el tinte).
pub fn resolver_transicion_boton(transicion: &str) -> TransicionBoton {
    match transicion {
        "ColorTint" => TransicionBoton::TinteColor,
        "SpriteSwap" => TransicionBoton::CambioSprite,
        "Animation" => TransicionBoton::Animacion,
        _ => TransicionBoton::Ninguna,
    }
}

/// Aplica el ContentSizeFitter a un rect de grupo (V5b-2): devuelve el
/// rect con el tamaño ajustado por eje según el modo (none = intacto,
/// min = contenido mínimo, preferred = contenido preferido). La posición
/// no cambia. Función pura.
pub fn ajustar_fitter(
    rect_grupo: [f32; 4],
    fitter: &ContentSizeFitterData,
    min_contenido: [f32; 2],
    pref_contenido: [f32; 2],
) -> [f32; 4] {
    let mut r = rect_grupo;
    match resolver_ajuste(&fitter.horizontal_fit) {
        ModoAjuste::Minimo => r[2] = min_contenido[0],
        ModoAjuste::Preferido => r[2] = pref_contenido[0],
        ModoAjuste::Ninguno => {}
    }
    match resolver_ajuste(&fitter.vertical_fit) {
        ModoAjuste::Minimo => r[3] = min_contenido[1],
        ModoAjuste::Preferido => r[3] = pref_contenido[1],
        ModoAjuste::Ninguno => {}
    }
    r
}

/// Aplica el AspectRatioFitter a un rect (Controles UI 2): devuelve el
/// rect con el tamaño ajustado a `aspect_ratio` según el modo. La
/// posición no cambia. `rect_padre` solo se usa en fit_in_parent /
/// envelope_parent; sin padre (o padre de tamaño 0) esos modos no
/// cambian nada. Función pura.
pub fn ajustar_aspecto(
    rect: [f32; 4],
    fitter: &UIAspectRatioFitterData,
    rect_padre: Option<[f32; 4]>,
) -> [f32; 4] {
    let ratio = if fitter.aspect_ratio > 0.0 {
        fitter.aspect_ratio
    } else {
        1.0
    };
    let mut r = rect;
    match resolver_modo_aspecto(&fitter.aspect_mode) {
        ModoAspecto::Ninguno => {}
        ModoAspecto::AnchoMandaAlto => {
            r[3] = r[2] / ratio;
        }
        ModoAspecto::AltoMandaAncho => {
            r[2] = r[3] * ratio;
        }
        ModoAspecto::AjustarAlPadre | ModoAspecto::EnvolverAlPadre => {
            let Some(padre) = rect_padre else {
                return r;
            };
            if padre[2] <= 0.0 || padre[3] <= 0.0 {
                return r;
            }
            let aspecto_padre = padre[2] / padre[3];
            let manda_alto = match resolver_modo_aspecto(&fitter.aspect_mode) {
                ModoAspecto::AjustarAlPadre => aspecto_padre > ratio,
                ModoAspecto::EnvolverAlPadre => aspecto_padre <= ratio,
                _ => false,
            };
            if manda_alto {
                r[3] = padre[3];
                r[2] = r[3] * ratio;
            } else {
                r[2] = padre[2];
                r[3] = r[2] / ratio;
            }
        }
    }
    r
}

/// Reparto top-down con Control Size (V5b-1). `preferidos` y
/// `elementos` van alineados con `children`. `elementos[i]` =
/// LayoutElement del hijo i (si lo tiene). Con los cuatro flags en
/// `false` y sin `ignore_layout`, delega en `layout_group_rects`
/// (camino V5a intacto). Función pura.
pub fn layout_group_rects_control(
    group_rect: [f32; 4],
    group: &LayoutGroupData,
    children: &[[f32; 4]],
    preferidos: &[[f32; 2]],
    elementos: &[Option<&LayoutElementData>],
) -> Vec<[f32; 4]> {
    // Sin ningún control ni layouts activos: camino V5a intacto, byte a byte.
    let sin_control = !group.child_control_width
        && !group.child_control_height
        && !group.child_force_expand_width
        && !group.child_force_expand_height
        && elementos
            .iter()
            .all(|e| e.map(|x| !x.ignore_layout).unwrap_or(true));
    if sin_control {
        return layout_group_rects(group_rect, group, children);
    }

    if children.is_empty() {
        return Vec::new();
    }
    let inner = [
        group_rect[0] + group.padding[0],
        group_rect[1] + group.padding[1],
        (group_rect[2] - group.padding[0] - group.padding[2]).max(0.0),
        (group_rect[3] - group.padding[1] - group.padding[3]).max(0.0),
    ];
    let horizontal = group.direction != "vertical";
    let (main_align, cross_align) = resolver_alineacion(&group.alignment, horizontal);
    let inner_main = if horizontal { inner[2] } else { inner[3] };
    let inner_cross = if horizontal { inner[3] } else { inner[2] };
    let control_main = if horizontal {
        group.child_control_width
    } else {
        group.child_control_height
    };
    let control_cross = if horizontal {
        group.child_control_height
    } else {
        group.child_control_width
    };
    let expand_main = if horizontal {
        group.child_force_expand_width
    } else {
        group.child_force_expand_height
    };

    // 1) Participantes: todo hijo salvo `ignore_layout`.
    let ignorado = |i: usize| {
        elementos
            .get(i)
            .and_then(|e| *e)
            .map(|e| e.ignore_layout)
            .unwrap_or(false)
    };
    let participantes: Vec<usize> =
        (0..children.len()).filter(|&i| !ignorado(i)).collect();
    let n_part = participantes.len() as f32;

    // 2) Tamaño objetivo por eje para cada participante.
    let min_de = |i: usize, horizontal_eje: bool| {
        elementos
            .get(i)
            .and_then(|x| *x)
            .and_then(|e| {
                if horizontal_eje {
                    e.min_width
                } else {
                    e.min_height
                }
            })
            .unwrap_or(0.0)
    };
    let mut tam_main = vec![0.0f32; children.len()];
    let mut tam_cross = vec![0.0f32; children.len()];
    for &i in &participantes {
        let r = children[i];
        let p = preferidos.get(i).copied().unwrap_or([r[2], r[3]]);
        let p_main = if horizontal { p[0] } else { p[1] };
        let min_main = min_de(i, horizontal);
        let min_cross = min_de(i, !horizontal);
        // Principal: con control, preferido limitado por el mínimo; sin
        // control, el tamaño de rect.
        tam_main[i] = if control_main {
            p_main.max(min_main)
        } else if horizontal {
            r[2]
        } else {
            r[3]
        };
        // Cruzado: con control, todo el interior limitado por el mínimo;
        // sin control, el tamaño de rect.
        tam_cross[i] = if control_cross {
            inner_cross.max(min_cross)
        } else if horizontal {
            r[3]
        } else {
            r[2]
        };
    }

    // 3) Encogido / reparto del sobrante en el eje principal. Solo con
    // control en ese eje; force-expand solo reparte entre los hijos que
    // lo piden (sin control en el eje, no tiene efecto).
    if control_main && !participantes.is_empty() {
        let spacing_total = group.spacing * (n_part - 1.0).max(0.0);
        let suma: f32 = participantes.iter().map(|&i| tam_main[i]).sum();
        let disponible = (inner_main - spacing_total).max(0.0);
        if suma > disponible && suma > 0.0 {
            // Encoger proporcionalmente hacia min.
            let min_sum: f32 = participantes
                .iter()
                .map(|&i| min_de(i, horizontal))
                .sum();
            if min_sum >= disponible {
                // Se toca min; si aún desborda, desborda (documentado).
                for &i in &participantes {
                    tam_main[i] = min_de(i, horizontal);
                }
            } else {
                let margen = suma - min_sum;
                let exceso = suma - disponible;
                let factor = if margen > 0.0 {
                    (margen - exceso) / margen
                } else {
                    0.0
                };
                for &i in &participantes {
                    let m = min_de(i, horizontal);
                    tam_main[i] = m + (tam_main[i] - m) * factor;
                }
            }
        } else if expand_main && disponible > suma {
            // Sobrante con Force Expand (V5b-2): con pesos flexibles en el
            // eje principal se reparte en proporción a los pesos (solo los
            // hijos con peso > 0 reciben extra); sin pesos, a partes
            // iguales entre los participantes (V5b-1).
            let peso = |i: usize| {
                let f = elementos
                    .get(i)
                    .and_then(|e| *e)
                    .map(|e| {
                        if horizontal {
                            e.flexible_width
                        } else {
                            e.flexible_height
                        }
                    })
                    .unwrap_or(0.0);
                f.max(0.0)
            };
            let peso_total: f32 = participantes.iter().map(|&i| peso(i)).sum();
            let sobrante = disponible - suma;
            if peso_total > 0.0 {
                for &i in &participantes {
                    tam_main[i] += sobrante * peso(i) / peso_total;
                }
            } else {
                let cuota = sobrante / n_part.max(1.0);
                for &i in &participantes {
                    tam_main[i] += cuota;
                }
            }
        }
    }

    // 4) Posicionar.
    let total: f32 = if control_main {
        participantes.iter().map(|&i| tam_main[i]).sum::<f32>()
            + group.spacing * (n_part - 1.0).max(0.0)
    } else {
        participantes
            .iter()
            .map(|&i| if horizontal { children[i][2] } else { children[i][3] })
            .sum::<f32>()
            + group.spacing * (n_part - 1.0).max(0.0)
    };

    let bloque = match main_align {
        "center" => (inner_main - total) * 0.5,
        "end" => inner_main - total,
        _ => 0.0,
    };
    let mut cursor = (if horizontal { inner[0] } else { inner[1] }) + bloque;
    let mut out = children.to_vec();

    for (i, child) in children.iter().enumerate() {
        if !participantes.contains(&i) {
            // ignore_layout: conserva rect completo, no consume cursor ni spacing.
            continue;
        }
        let mut nr = *child;
        let off_cross = match cross_align {
            "center" => (inner_cross - tam_cross[i]) * 0.5,
            "end" => inner_cross - tam_cross[i],
            _ => 0.0,
        };

        if horizontal {
            nr[0] = cursor;
            nr[1] = inner[1] + if control_cross { 0.0 } else { off_cross };
            nr[2] = if control_main { tam_main[i] } else { child[2] };
            nr[3] = if control_cross { tam_cross[i] } else { child[3] };
            cursor += nr[2] + group.spacing;
        } else {
            nr[1] = cursor;
            nr[0] = inner[0] + if control_cross { 0.0 } else { off_cross };
            nr[2] = if control_cross { tam_cross[i] } else { child[2] };
            nr[3] = if control_main { tam_main[i] } else { child[3] };
            cursor += nr[3] + group.spacing;
        }
        // Mínimo absoluto 10.0 (coherente con resolve_ui_rect_in).
        nr[2] = nr[2].max(10.0);
        nr[3] = nr[3].max(10.0);
        out[i] = nr;
    }
    out
}

impl Default for RectTransformData {
    fn default() -> Self {
        Self {
            anchored_position: [0.0, 0.0],
            size_delta: [160.0, 40.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        }
    }
}

/// Fuente por defecto de un texto de UI (el DejaVu incrustado).
fn default_ui_font() -> String {
    "default".into()
}

/// `raycast_target` por defecto de un Graphic (fase UI/Canvas): los
/// elementos dibujables reciben puntero salvo que se desactive.
fn default_raycast_target() -> bool {
    true
}

/// Alineación por defecto de un texto de UI.
fn default_ui_align() -> String {
    "Left".into()
}

/// Tamaño mínimo por defecto del auto-size de texto (Text finos).
fn default_text_min_size() -> f32 {
    10.0
}

/// Tamaño máximo por defecto del auto-size: 0.0 = sin tope (manda font_size).
fn default_text_max_size() -> f32 {
    0.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UITextData {
    pub text: String,
    pub font_size: f32,
    pub color: [f32; 4],
    /// Nombre de la fuente: un .ttf de assets/fonts/ sin extensión,
    /// o "default" (el DejaVu incrustado). Las escenas antiguas no
    /// traen el campo: el default serde lo rellena.
    #[serde(default = "default_ui_font")]
    pub font: String,
    /// "Left" | "Center" | "Right".
    #[serde(default = "default_ui_align")]
    pub align: String,
    /// Estilo CSS extra del elemento (fase UI/Canvas): declaraciones y
    /// bloques de pseudo-clase que la cascada aplica sobre los campos
    /// del componente. Vacío = sin extra. Aditivo: las escenas antiguas
    /// no lo traen.
    #[serde(default)]
    pub style_extra: String,
    /// Si el elemento participa en el hit-test de puntero.
    #[serde(default = "default_raycast_target")]
    pub raycast_target: bool,
    /// Negrita sintética (Text finos): doble pasada con desplazamiento.
    #[serde(default)]
    pub bold: bool,
    /// Cursiva sintética (Text finos): cizalla de ~12° en el pintor.
    #[serde(default)]
    pub italic: bool,
    /// Auto-size (Text finos): encoge la fuente hasta que el texto cabe.
    #[serde(default)]
    pub auto_size: bool,
    /// Tamaño mínimo del auto-size (unidades de referencia).
    #[serde(default = "default_text_min_size")]
    pub min_size: f32,
    /// Tamaño máximo del auto-size; 0.0 = sin tope (manda font_size).
    #[serde(default = "default_text_max_size")]
    pub max_size: f32,
}

impl Default for UITextData {
    fn default() -> Self {
        Self {
            text: "Texto UI".into(),
            font_size: 18.0,
            color: [1.0, 1.0, 1.0, 1.0],
            font: "default".into(),
            align: "Left".into(),
            style_extra: String::new(),
            raycast_target: true,
            bold: false,
            italic: false,
            auto_size: false,
            min_size: 10.0,
            max_size: 0.0,
        }
    }
}

/// Colores por estado de un Button (Controles UI 5, ColorBlock de Unity):
/// normal, destacado (hover), pulsado, seleccionado y deshabilitado, más
/// el multiplicador global y la duración del fundido entre estados.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UIColorBlockData {
    pub normal: [f32; 4],
    pub highlighted: [f32; 4],
    pub pressed: [f32; 4],
    pub selected: [f32; 4],
    pub disabled: [f32; 4],
    pub color_multiplier: f32,
    pub fade_duration: f32,
}

impl Default for UIColorBlockData {
    fn default() -> Self {
        Self {
            // El normal es el azul legado de target_graphic_color: al
            // cambiar a ColorTint el aspecto en reposo no cambia.
            normal: [0.25, 0.55, 0.85, 1.0],
            highlighted: [0.35, 0.65, 0.95, 1.0],
            pressed: [0.15, 0.45, 0.75, 1.0],
            selected: [0.35, 0.65, 0.95, 1.0],
            disabled: [0.5, 0.5, 0.5, 0.5],
            color_multiplier: 1.0,
            fade_duration: 0.1,
        }
    }
}

fn default_button_transition() -> String {
    "None".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIButtonData {
    pub interactable: bool,
    pub target_graphic_color: [f32; 4],
    pub on_click_action: String,
    /// Colores por estado (solo se usan con transición ColorTint).
    #[serde(default)]
    pub colors: UIColorBlockData,
    /// Transición entre estados: "None" (legado), "ColorTint",
    /// "SpriteSwap" o "Animation". Solo ColorTint se aplica en este
    /// paquete; las otras dos se parsean pero no se pintan (ANOTADO).
    #[serde(default = "default_button_transition")]
    pub transition: String,
    /// Estilo CSS extra del elemento (fase UI/Canvas), como en
    /// `UITextData::style_extra`.
    #[serde(default)]
    pub style_extra: String,
}

impl Default for UIButtonData {
    fn default() -> Self {
        Self {
            interactable: true,
            target_graphic_color: [0.25, 0.55, 0.85, 1.0],
            on_click_action: "".into(),
            colors: UIColorBlockData::default(),
            transition: "None".into(),
            style_extra: String::new(),
        }
    }
}

fn default_input_font_size() -> f32 {
    18.0
}

fn default_input_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_input_content_type() -> String {
    "Standard".into()
}

/// Campo de entrada de texto del Canvas (V4, Q1): componente REAL, nada
/// de cáscara. La presentación (fondo + texto, con placeholder cuando el
/// valor está vacío) la deriva glass_ui; la conducta interactiva (teclear,
/// caret, selección) la completa V6.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIInputFieldData {
    /// Valor actual del campo. Vacío = se muestra el placeholder.
    #[serde(default)]
    pub text: String,
    /// Texto que se muestra cuando `text` está vacío.
    #[serde(default)]
    pub placeholder: String,
    #[serde(default = "default_input_font_size")]
    pub font_size: f32,
    #[serde(default = "default_input_color")]
    pub color: [f32; 4],
    /// Tipo de contenido (Unity): qué caracteres acepta el valor.
    /// Sin V6 el filtro se aplica al fijar el valor y al pintar.
    #[serde(default = "default_input_content_type")]
    pub content_type: String,
    /// Límite de caracteres del valor; 0 = sin límite.
    #[serde(default)]
    pub character_limit: i32,
}

impl Default for UIInputFieldData {
    fn default() -> Self {
        Self {
            text: String::new(),
            placeholder: "Escribe aquí...".into(),
            font_size: 18.0,
            color: [1.0, 1.0, 1.0, 1.0],
            content_type: "Standard".into(),
            character_limit: 0,
        }
    }
}

/// Interruptor del Canvas (Controles UI 7, Toggle+ToggleGroup):
/// casilla con marca + etiqueta. Como en Unity, la marca (`graphic`)
/// es el sprite que se muestra cuando está encendido; vacío = marca
/// por defecto (glifo «✓»). El fondo lo pone la Image de la entidad
/// (o una caja gris por defecto); la etiqueta es el Text de la entidad.
/// `group` es el id de la entidad con el ToggleGroup (None = sin
/// grupo); el grupo lo referencia como `CanvasData.camera`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UIToggleData {
    /// Estado actual: encendido o apagado. Persistente en la escena.
    #[serde(default)]
    pub is_on: bool,
    /// Sprite de la marca (ruta relativa a assets/); vacío = «✓».
    #[serde(default)]
    pub graphic: String,
    /// Grupo de exclusividad (id de entidad con ToggleGroup).
    #[serde(default)]
    pub group: Option<u64>,
}

/// Grupo de exclusividad de Toggles (Controles UI 7): solo un Toggle
/// del grupo puede estar encendido a la vez (como en Unity).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UIToggleGroupData {
    /// Si es false (defecto Unity), el último Toggle encendido del
    /// grupo NO se puede apagar con un clic.
    #[serde(default)]
    pub allow_switch_off: bool,
}

/// Deslizador del Canvas (Controles UI 8, Slider): pista + relleno +
/// asa. Como en Unity, el valor vive en [min_value, max_value];
/// `whole_numbers` lo redondea al entero; la dirección dice por qué
/// borde entra el relleno. La pista la pone la Image de la entidad
/// (su color); el relleno y el asa son colores propios del dato.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UISliderData {
    /// Valor mínimo (defecto Unity: 0).
    #[serde(default)]
    pub min_value: f32,
    /// Valor máximo (defecto Unity: 1).
    #[serde(default = "max_value_por_defecto")]
    pub max_value: f32,
    /// Valor actual, siempre en [min_value, max_value].
    #[serde(default)]
    pub value: f32,
    /// Si es true, el valor se redondea al entero más cercano.
    #[serde(default)]
    pub whole_numbers: bool,
    /// Dirección del relleno (literal Unity): "LeftToRight",
    /// "RightToLeft", "BottomToTop" o "TopToBottom".
    #[serde(default = "direccion_slider_por_defecto")]
    pub direction: String,
    /// Color del relleno (de la pista al centro del asa).
    #[serde(default = "color_relleno_slider_por_defecto")]
    pub fill_color: [f32; 4],
    /// Color del asa (cuadrado de lado = eje menor del rect).
    #[serde(default = "color_asa_slider_por_defecto")]
    pub handle_color: [f32; 4],
}

fn max_value_por_defecto() -> f32 {
    1.0
}

fn direccion_slider_por_defecto() -> String {
    "LeftToRight".to_string()
}

fn color_relleno_slider_por_defecto() -> [f32; 4] {
    [0.2, 0.7, 0.3, 1.0]
}

fn color_asa_slider_por_defecto() -> [f32; 4] {
    [0.95, 0.95, 0.95, 1.0]
}

impl Default for UISliderData {
    fn default() -> Self {
        Self {
            min_value: 0.0,
            max_value: 1.0,
            value: 0.0,
            whole_numbers: false,
            direction: "LeftToRight".to_string(),
            fill_color: color_relleno_slider_por_defecto(),
            handle_color: color_asa_slider_por_defecto(),
        }
    }
}

/// Dirección del relleno de un Slider (literales Unity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DireccionSlider {
    IzquierdaDerecha,
    DerechaIzquierda,
    AbajoArriba,
    ArribaAbajo,
}

/// Resuelve la dirección de un Slider desde su literal; cualquier
/// literal desconocido cae a IzquierdaDerecha (defecto Unity).
/// Función pura.
pub fn resolver_direccion_slider(direccion: &str) -> DireccionSlider {
    match direccion {
        "RightToLeft" => DireccionSlider::DerechaIzquierda,
        "BottomToTop" => DireccionSlider::AbajoArriba,
        "TopToBottom" => DireccionSlider::ArribaAbajo,
        _ => DireccionSlider::IzquierdaDerecha,
    }
}

/// Si la dirección es horizontal (el valor avanza en X).
/// Función pura.
pub fn direccion_slider_es_horizontal(direccion: DireccionSlider) -> bool {
    matches!(
        direccion,
        DireccionSlider::IzquierdaDerecha | DireccionSlider::DerechaIzquierda
    )
}

/// Valor normalizado de un Slider en 0..=1. Si max<=min devuelve 0.0
/// (rango degenerado: el asa queda en el borde inicial).
/// Función pura.
pub fn normalizar_slider(slider: &UISliderData) -> f32 {
    if slider.max_value <= slider.min_value {
        return 0.0;
    }
    ((slider.value - slider.min_value) / (slider.max_value - slider.min_value)).clamp(0.0, 1.0)
}

/// Valor de un Slider desde una fracción 0..=1 del recorrido.
/// Aplica el redondeo a entero si whole_numbers. Rango degenerado
/// (max<=min): devuelve min_value. Función pura.
pub fn valor_slider_desde_fraccion(slider: &UISliderData, frac: f32) -> f32 {
    if slider.max_value <= slider.min_value {
        return slider.min_value;
    }
    let frac = frac.clamp(0.0, 1.0);
    let mut valor = slider.min_value + frac * (slider.max_value - slider.min_value);
    if slider.whole_numbers {
        valor = valor.round();
    }
    valor.clamp(slider.min_value, slider.max_value)
}

/// Valor de un Slider desde la posición del puntero sobre su rect
/// [x, y, ancho, alto] (unidades del canvas). Fuera del rect, la
/// fracción se clampa: arrastrar más allá del borde fija el valor en
/// el extremo. Ojo: el eje Y del canvas crece hacia abajo, así que
/// BottomToTop sube el valor al subir el puntero. Función pura.
pub fn valor_slider_desde_puntero(
    slider: &UISliderData,
    rect: [f32; 4],
    px: f32,
    py: f32,
) -> f32 {
    let direccion = resolver_direccion_slider(&slider.direction);
    let frac = match direccion {
        DireccionSlider::IzquierdaDerecha => {
            if rect[2] <= 0.0 {
                0.0
            } else {
                (px - rect[0]) / rect[2]
            }
        }
        DireccionSlider::DerechaIzquierda => {
            if rect[2] <= 0.0 {
                0.0
            } else {
                1.0 - (px - rect[0]) / rect[2]
            }
        }
        DireccionSlider::AbajoArriba => {
            if rect[3] <= 0.0 {
                0.0
            } else {
                1.0 - (py - rect[1]) / rect[3]
            }
        }
        DireccionSlider::ArribaAbajo => {
            if rect[3] <= 0.0 {
                0.0
            } else {
                (py - rect[1]) / rect[3]
            }
        }
    };
    valor_slider_desde_fraccion(slider, frac)
}

/// Fija el valor de un Slider con su contrato: clamp a [min,max] +
/// redondeo si whole_numbers. Rango degenerado (max<=min): el valor
/// queda en min_value. La usan el post-hook de componentes, los
/// setters C# y la tarjeta del Inspector.
pub fn fijar_valor_slider(slider: &mut UISliderData, valor: f32) {
    if slider.max_value <= slider.min_value {
        slider.value = slider.min_value;
        return;
    }
    let mut v = valor.clamp(slider.min_value, slider.max_value);
    if slider.whole_numbers {
        v = v.round().clamp(slider.min_value, slider.max_value);
    }
    slider.value = v;
}

/// Barra de desplazamiento del Canvas (Controles UI 9, Scrollbar):
/// posición 0..=1 del asa sobre la pista, tamaño del asa como
/// fracción del contenido visible y pasos discretos opcionales. Sin
/// cableado con contenido (llega con el ScrollRect, paquete 13): el
/// valor es solo una posición que un script puede leer. La pista la
/// pone la Image de la entidad (su color); el asa es un color propio
/// del dato.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIScrollbarData {
    /// Posición del asa: 0 = inicio de la dirección, 1 = final.
    #[serde(default)]
    pub value: f32,
    /// Fracción de la pista que ocupa el asa (contenido visible).
    #[serde(default = "tamano_asa_scrollbar_por_defecto")]
    pub size: f32,
    /// Pasos discretos: 0 = continuo; >= 2 redondea a k/(pasos−1).
    #[serde(default)]
    pub number_of_steps: i32,
    /// Dirección del recorrido (literal Unity): "LeftToRight",
    /// "RightToLeft", "BottomToTop" o "TopToBottom".
    #[serde(default = "direccion_scrollbar_por_defecto")]
    pub direction: String,
    /// Color del asa.
    #[serde(default = "color_asa_scrollbar_por_defecto")]
    pub handle_color: [f32; 4],
}

fn tamano_asa_scrollbar_por_defecto() -> f32 {
    0.1
}

fn direccion_scrollbar_por_defecto() -> String {
    "BottomToTop".to_string()
}

fn color_asa_scrollbar_por_defecto() -> [f32; 4] {
    [0.9, 0.9, 0.9, 1.0]
}

impl Default for UIScrollbarData {
    fn default() -> Self {
        Self {
            value: 0.0,
            size: tamano_asa_scrollbar_por_defecto(),
            number_of_steps: 0,
            direction: "BottomToTop".to_string(),
            handle_color: color_asa_scrollbar_por_defecto(),
        }
    }
}

/// Dirección del recorrido de un Scrollbar (literales Unity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DireccionScrollbar {
    IzquierdaDerecha,
    DerechaIzquierda,
    AbajoArriba,
    ArribaAbajo,
}

/// Resuelve la dirección de un Scrollbar desde su literal; cualquier
/// literal desconocido cae a AbajoArriba (defecto Unity para la barra
/// vertical). Función pura.
pub fn resolver_direccion_scrollbar(direccion: &str) -> DireccionScrollbar {
    match direccion {
        "LeftToRight" => DireccionScrollbar::IzquierdaDerecha,
        "RightToLeft" => DireccionScrollbar::DerechaIzquierda,
        "TopToBottom" => DireccionScrollbar::ArribaAbajo,
        _ => DireccionScrollbar::AbajoArriba,
    }
}

/// Si la dirección es horizontal (el valor avanza en X).
/// Función pura.
pub fn direccion_scrollbar_es_horizontal(direccion: DireccionScrollbar) -> bool {
    matches!(
        direccion,
        DireccionScrollbar::IzquierdaDerecha | DireccionScrollbar::DerechaIzquierda
    )
}

/// Rect del asa de un Scrollbar sobre su rect [x, y, ancho, alto]
/// (unidades del canvas). El asa empieza en `value*(1−size)` medido
/// en el sentido de la dirección y mide `size` del eje. Un size<=0
/// da un asa de largo 0; size>=1 cubre toda la pista. Función pura.
pub fn rect_asa_scrollbar(scrollbar: &UIScrollbarData, rect: [f32; 4]) -> [f32; 4] {
    let direccion = resolver_direccion_scrollbar(&scrollbar.direction);
    let size = scrollbar.size.clamp(0.0, 1.0);
    let recorrido = 1.0 - size;
    let valor = scrollbar.value.clamp(0.0, 1.0);
    match direccion {
        DireccionScrollbar::IzquierdaDerecha => {
            let largo = size * rect[2];
            [rect[0] + valor * recorrido * rect[2], rect[1], largo, rect[3]]
        }
        DireccionScrollbar::DerechaIzquierda => {
            let largo = size * rect[2];
            [
                rect[0] + (1.0 - valor) * recorrido * rect[2],
                rect[1],
                largo,
                rect[3],
            ]
        }
        DireccionScrollbar::AbajoArriba => {
            let largo = size * rect[3];
            [
                rect[0],
                rect[1] + (1.0 - valor) * recorrido * rect[3],
                rect[2],
                largo,
            ]
        }
        DireccionScrollbar::ArribaAbajo => {
            let largo = size * rect[3];
            [rect[0], rect[1] + valor * recorrido * rect[3], rect[2], largo]
        }
    }
}

/// Redondea un valor 0..=1 a los pasos discretos de un Scrollbar:
/// number_of_steps < 2 lo deja continuo. Función pura.
pub fn redondear_pasos_scrollbar(scrollbar: &UIScrollbarData, valor: f32) -> f32 {
    if scrollbar.number_of_steps < 2 {
        return valor.clamp(0.0, 1.0);
    }
    let pasos = (scrollbar.number_of_steps - 1) as f32;
    ((valor * pasos).round() / pasos).clamp(0.0, 1.0)
}

/// Fracción 0..=1 del puntero sobre el rect de un Scrollbar, medida
/// en el sentido de su dirección. Ojo: el eje Y del canvas crece
/// hacia abajo, así que BottomToTop sube la fracción al subir el
/// puntero. Función pura.
fn frac_puntero_scrollbar(scrollbar: &UIScrollbarData, rect: [f32; 4], px: f32, py: f32) -> f32 {
    let direccion = resolver_direccion_scrollbar(&scrollbar.direction);
    match direccion {
        DireccionScrollbar::IzquierdaDerecha => {
            if rect[2] <= 0.0 {
                0.0
            } else {
                (px - rect[0]) / rect[2]
            }
        }
        DireccionScrollbar::DerechaIzquierda => {
            if rect[2] <= 0.0 {
                0.0
            } else {
                1.0 - (px - rect[0]) / rect[2]
            }
        }
        DireccionScrollbar::AbajoArriba => {
            if rect[3] <= 0.0 {
                0.0
            } else {
                1.0 - (py - rect[1]) / rect[3]
            }
        }
        DireccionScrollbar::ArribaAbajo => {
            if rect[3] <= 0.0 {
                0.0
            } else {
                (py - rect[1]) / rect[3]
            }
        }
    }
}

/// Valor de un Scrollbar desde la posición del puntero sobre su rect
/// [x, y, ancho, alto] (unidades del canvas): el CENTRO del asa sigue
/// al puntero. Fuera del rect, la fracción se clampa: arrastrar más
/// allá del borde fija el valor en el extremo. Función pura.
pub fn valor_scrollbar_desde_puntero(
    scrollbar: &UIScrollbarData,
    rect: [f32; 4],
    px: f32,
    py: f32,
) -> f32 {
    let frac = frac_puntero_scrollbar(scrollbar, rect, px, py);
    let size = scrollbar.size.clamp(0.0, 1.0);
    let recorrido = 1.0 - size;
    if recorrido <= 0.0 {
        return 0.0;
    }
    redondear_pasos_scrollbar(scrollbar, ((frac - size / 2.0) / recorrido).clamp(0.0, 1.0))
}

/// UN salto de página de un Scrollbar desde un clic en la pista:
/// si el puntero está sobre el asa devuelve el valor actual sin
/// cambio; si está más allá del final del asa (en el sentido de la
/// dirección) suma `size`; si está antes del inicio resta `size`.
/// Luego redondea a pasos. Función pura.
pub fn salto_pagina_scrollbar(
    scrollbar: &UIScrollbarData,
    rect: [f32; 4],
    px: f32,
    py: f32,
) -> f32 {
    let frac = frac_puntero_scrollbar(scrollbar, rect, px, py);
    let size = scrollbar.size.clamp(0.0, 1.0);
    let inicio = scrollbar.value.clamp(0.0, 1.0) * (1.0 - size);
    let fin = inicio + size;
    if frac < inicio {
        redondear_pasos_scrollbar(scrollbar, scrollbar.value - size)
    } else if frac > fin {
        redondear_pasos_scrollbar(scrollbar, scrollbar.value + size)
    } else {
        scrollbar.value.clamp(0.0, 1.0)
    }
}

/// Fija el valor de un Scrollbar con su contrato: clamp 0..=1 +
/// redondeo a pasos. La usan el post-hook de componentes, los
/// setters C# y la tarjeta del Inspector.
pub fn fijar_valor_scrollbar(scrollbar: &mut UIScrollbarData, valor: f32) {
    scrollbar.value = redondear_pasos_scrollbar(scrollbar, valor);
}

/// Vista con desplazamiento del Canvas (Controles UI 13, deuda M6):
/// un viewport que muestra una ventana de un contenido mayor y lo
/// desplaza (rueda, arrastre o Scrollbars enlazadas). El recorte lo
/// pone RectMask2D en el viewport (el ScrollRect NO recorta por sí
/// mismo, paridad Unity). La posición normalizada vive en el dato;
/// la velocidad de la inercia vive en el runtime (App), no aquí.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UIScrollRectData {
    /// Desplazamiento horizontal permitido.
    #[serde(default = "scroll_rect_horizontal_por_defecto")]
    pub horizontal: bool,
    /// Desplazamiento vertical permitido.
    #[serde(default = "scroll_rect_vertical_por_defecto")]
    pub vertical: bool,
    /// Tipo de movimiento: "Elastic" (muelle al soltar fuera de
    /// rango) o "Clamped" (la posición se fija al rango [0,1]).
    #[serde(default = "scroll_rect_tipo_movimiento_por_defecto")]
    pub movement_type: String,
    /// Fuerza del muelle elástico al volver al rango (0..=1).
    #[serde(default = "scroll_rect_elasticidad_por_defecto")]
    pub elasticity: f32,
    /// La velocidad del arrastre continúa al soltar (inercia).
    #[serde(default = "scroll_rect_inercia_por_defecto")]
    pub inertia: bool,
    /// Ritmo de frenado de la inercia por frame (0..=1, Unity 0.135).
    #[serde(default = "scroll_rect_deceleracion_por_defecto")]
    pub deceleration_rate: f32,
    /// Cuánto mueve la rueda por muesca, en fracciones de viewport.
    #[serde(default = "scroll_rect_sensibilidad_por_defecto")]
    pub scroll_sensitivity: f32,
    /// Contenido que se desplaza (hijo del viewport).
    #[serde(default)]
    pub content: Option<u64>,
    /// Scrollbar horizontal enlazada (su valor sigue a la posición).
    #[serde(default)]
    pub horizontal_scrollbar: Option<u64>,
    /// Scrollbar vertical enlazada (su valor sigue a la posición).
    #[serde(default)]
    pub vertical_scrollbar: Option<u64>,
    /// Posición normalizada [x, y]: x=0 izquierda, x=1 derecha;
    /// y=1 arriba, y=0 abajo (convención Unity).
    #[serde(default = "scroll_rect_posicion_por_defecto")]
    pub normalized_position: [f32; 2],
}

fn scroll_rect_horizontal_por_defecto() -> bool {
    true
}

fn scroll_rect_vertical_por_defecto() -> bool {
    true
}

fn scroll_rect_tipo_movimiento_por_defecto() -> String {
    "Elastic".to_string()
}

fn scroll_rect_elasticidad_por_defecto() -> f32 {
    0.1
}

fn scroll_rect_inercia_por_defecto() -> bool {
    true
}

fn scroll_rect_deceleracion_por_defecto() -> f32 {
    0.135
}

fn scroll_rect_sensibilidad_por_defecto() -> f32 {
    1.0
}

fn scroll_rect_posicion_por_defecto() -> [f32; 2] {
    [0.0, 1.0]
}

impl Default for UIScrollRectData {
    fn default() -> Self {
        Self {
            horizontal: true,
            vertical: true,
            movement_type: "Elastic".to_string(),
            elasticity: 0.1,
            inertia: true,
            deceleration_rate: 0.135,
            scroll_sensitivity: 1.0,
            content: None,
            horizontal_scrollbar: None,
            vertical_scrollbar: None,
            normalized_position: [0.0, 1.0],
        }
    }
}

/// Resuelve el tipo de movimiento a su literal canónico: "Elastic"
/// o "Clamped"; cualquier otro valor cae a "Elastic" (el de Unity).
/// Función pura.
pub fn resolver_tipo_movimiento_scrollrect(tipo: &str) -> &'static str {
    match tipo {
        "Clamped" => "Clamped",
        _ => "Elastic",
    }
}

/// Desplazamiento del contenido en px colocados (ya escalados) a
/// partir de la posición normalizada: x=0 izquierda (offset 0),
/// x=1 derecha (offset −overflow); y=1 arriba (offset 0), y=0
/// abajo (offset −overflow). Si el contenido cabe en el viewport
/// en un eje, ese eje no se desplaza. Función pura.
pub fn desplazamiento_scrollrect(
    viewport: [f32; 2],
    contenido: [f32; 2],
    normalizada: [f32; 2],
) -> [f32; 2] {
    let ox = (contenido[0] - viewport[0]).max(0.0);
    let oy = (contenido[1] - viewport[1]).max(0.0);
    [-normalizada[0] * ox, -(1.0 - normalizada[1]) * oy]
}

/// Posición normalizada que corresponde a un desplazamiento dado
/// (inversa de `desplazamiento_scrollrect`, con clamp a [0,1]).
/// Sin overflow en un eje, ese eje queda en su defecto (x=0, y=1).
/// Función pura.
pub fn normalizada_desde_desplazamiento(
    viewport: [f32; 2],
    contenido: [f32; 2],
    offset: [f32; 2],
) -> [f32; 2] {
    let ox = (contenido[0] - viewport[0]).max(0.0);
    let oy = (contenido[1] - viewport[1]).max(0.0);
    let nx = if ox > 0.0 {
        (-offset[0] / ox).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ny = if oy > 0.0 {
        (1.0 + offset[1] / oy).clamp(0.0, 1.0)
    } else {
        1.0
    };
    [nx, ny]
}

/// Fracción visible por eje (viewport / contenido, clamp 0..=1):
/// es el tamaño que el ScrollRect escribe en el asa de sus
/// Scrollbars enlazadas. Sin contenido, 1.0. Función pura.
pub fn fraccion_visible_scrollrect(viewport: [f32; 2], contenido: [f32; 2]) -> [f32; 2] {
    [
        if contenido[0] > 0.0 {
            (viewport[0] / contenido[0]).clamp(0.0, 1.0)
        } else {
            1.0
        },
        if contenido[1] > 0.0 {
            (viewport[1] / contenido[1]).clamp(0.0, 1.0)
        } else {
            1.0
        },
    ]
}

/// Valor de un Scrollbar (0..=1) que corresponde a una componente
/// de la posición normalizada, según la dirección del Scrollbar:
/// BottomToTop y LeftToRight van directos; TopToBottom y
/// RightToLeft se invierten. Función pura.
pub fn valor_scrollbar_desde_normalizada(normalizada: f32, direccion: &str) -> f32 {
    match direccion {
        "TopToBottom" | "RightToLeft" => 1.0 - normalizada,
        _ => normalizada,
    }
}

/// Posición normalizada que corresponde al valor de un Scrollbar
/// (inversa de `valor_scrollbar_desde_normalizada`; la función es
/// su propia inversa). Función pura.
pub fn normalizada_desde_valor_scrollbar(valor: f32, direccion: &str) -> f32 {
    valor_scrollbar_desde_normalizada(valor, direccion)
}

/// Fija la posición normalizada con su contrato: con movement_type
/// "Clamped" se fija a [0,1] en ambos ejes; con "Elastic" se
/// admite el sobrepaso transitorio (el muelle lo devuelve). La
/// usan el post-hook de componentes, los setters C# y la tarjeta
/// del Inspector. Función pura.
pub fn fijar_posicion_normalizada_scrollrect(scroll: &mut UIScrollRectData, pos: [f32; 2]) {
    if resolver_tipo_movimiento_scrollrect(&scroll.movement_type) == "Clamped" {
        scroll.normalized_position = [pos[0].clamp(0.0, 1.0), pos[1].clamp(0.0, 1.0)];
    } else {
        scroll.normalized_position = pos;
    }
}

/// Datos de un Dropdown (Controles UI 10): lista de opciones y el
/// índice seleccionado. El caption que se pinta es `options[value]`;
/// sin opciones (o índice fuera de rango) cae al texto de ui_text.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UIDropdownData {
    /// Textos de las opciones, en orden.
    #[serde(default)]
    pub options: Vec<String>,
    /// Índice seleccionado (0..=len−1); fuera de rango = sin selección.
    #[serde(default)]
    pub value: i32,
}

/// Fija el índice seleccionado de un Dropdown con su contrato:
/// clamp a 0..=len−1; sin opciones el valor queda en 0 (sin
/// selección). La usan el post-hook de componentes, los setters C#
/// y la tarjeta del Inspector. Función pura.
pub fn fijar_valor_dropdown(dropdown: &mut UIDropdownData, valor: i32) {
    let max = dropdown.options.len() as i32 - 1;
    dropdown.value = if max < 0 { 0 } else { valor.clamp(0, max) };
}

/// Texto del caption de un Dropdown: `options[value]` si el índice
/// es válido; si no, el texto de respaldo (el de ui_text).
/// Función pura.
pub fn texto_caption_dropdown(dropdown: &UIDropdownData, texto_respaldo: &str) -> String {
    if dropdown.value >= 0 && (dropdown.value as usize) < dropdown.options.len() {
        dropdown.options[dropdown.value as usize].clone()
    } else {
        texto_respaldo.to_string()
    }
}

/// Altura de una fila del popup de un Dropdown, en px de canvas:
/// la fuente del caption + 8 px de respiro (mínimo 20 px).
/// Función pura.
pub fn altura_fila_dropdown(tamano_fuente: f32) -> f32 {
    (tamano_fuente + 8.0).max(20.0)
}

/// Rect del popup de un Dropdown sobre su rect [x, y, ancho, alto]
/// (unidades del canvas): debajo del control si cabe en el canvas;
/// si no, encima; si no cabe en ningún lado, recortado al canvas.
/// El ancho del popup es el del control. Función pura.
pub fn rect_popup_dropdown(
    rect: [f32; 4],
    n_opciones: usize,
    altura_fila: f32,
    alto_canvas: f32,
) -> [f32; 4] {
    rect_popup_dropdown_entre(rect, n_opciones, altura_fila, 0.0, alto_canvas)
}

/// Variante con los límites verticales explícitos (para el pintado:
/// el rect y las filas ya vienen en px de pantalla y el canvas ocupa
/// [y_min, y_max] en ese mismo espacio). Función pura.
pub fn rect_popup_dropdown_entre(
    rect: [f32; 4],
    n_opciones: usize,
    altura_fila: f32,
    y_min: f32,
    y_max: f32,
) -> [f32; 4] {
    let alto = n_opciones as f32 * altura_fila;
    let debajo_y = rect[1] + rect[3];
    if debajo_y + alto <= y_max {
        [rect[0], debajo_y, rect[2], alto]
    } else if rect[1] - alto >= y_min {
        [rect[0], rect[1] - alto, rect[2], alto]
    } else {
        // No cabe entero en ningún lado: se recorta al canvas.
        let y = debajo_y.max(y_min);
        [rect[0], y, rect[2], (y_max - y).max(0.0)]
    }
}

/// Fila del popup de un Dropdown bajo el puntero (py en px de
/// canvas): None fuera del popup. Función pura.
pub fn fila_dropdown_en_punto(
    rect_popup: [f32; 4],
    altura_fila: f32,
    px: f32,
    py: f32,
) -> Option<usize> {
    if altura_fila <= 0.0
        || px < rect_popup[0]
        || px >= rect_popup[0] + rect_popup[2]
        || py < rect_popup[1]
        || py >= rect_popup[1] + rect_popup[3]
    {
        return None;
    }
    Some(((py - rect_popup[1]) / altura_fila) as usize)
}

/// Datos de un Shadow (Controles UI 11): copia desplazada del gráfico
/// detrás de él (modelo Unity). El color del efecto se pinta tal cual;
/// la distancia se guarda en convención Unity (Y hacia arriba: (1,−1)
/// = derecha 1, abajo 1) y el pintor niega la Y al pasar a pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UIShadowData {
    /// Color de la copia (defecto Unity: negro con alfa 0.5).
    #[serde(default = "color_efecto_por_defecto")]
    pub effect_color: [f32; 4],
    /// Desplazamiento en px de canvas, convención Unity (Y arriba).
    #[serde(default = "distancia_efecto_por_defecto")]
    pub effect_distance: [f32; 2],
}

fn color_efecto_por_defecto() -> [f32; 4] {
    [0.0, 0.0, 0.0, 0.5]
}

fn distancia_efecto_por_defecto() -> [f32; 2] {
    [1.0, -1.0]
}

impl Default for UIShadowData {
    fn default() -> Self {
        Self {
            effect_color: color_efecto_por_defecto(),
            effect_distance: distancia_efecto_por_defecto(),
        }
    }
}

/// Datos de un Outline (Controles UI 11): como el Shadow, pero con
/// CUATRO copias en las diagonales (±dx, ±dy) en vez de una (modelo
/// Unity: `Outline : Shadow`). El Outline SDF de verdad (contorno suave
/// por glifo) necesita el SDF de texto (deudas D-V3) y queda fuera de
/// este paquete; lo que se entrega es el Outline de Unity (4 copias).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UIOutlineData {
    /// Color de las copias (defecto Unity: negro con alfa 0.5, como el
    /// Shadow del que hereda).
    #[serde(default = "color_efecto_por_defecto")]
    pub effect_color: [f32; 4],
    /// Desplazamiento en px de canvas, convención Unity (Y arriba).
    #[serde(default = "distancia_efecto_por_defecto")]
    pub effect_distance: [f32; 2],
    /// Si es true, el alfa de cada copia se multiplica por el alfa del
    /// gráfico original (defecto Unity: true).
    #[serde(default = "usar_alfa_grafico_por_defecto")]
    pub use_graphic_alpha: bool,
}

fn usar_alfa_grafico_por_defecto() -> bool {
    true
}

impl Default for UIOutlineData {
    fn default() -> Self {
        Self {
            effect_color: color_efecto_por_defecto(),
            effect_distance: distancia_efecto_por_defecto(),
            use_graphic_alpha: usar_alfa_grafico_por_defecto(),
        }
    }
}

/// Desplazamiento en px de pantalla de la copia de un Shadow: la
/// distancia vive en convención Unity (Y arriba); en pantalla (Y
/// abajo) la Y se niega. Función pura.
pub fn desplazamiento_sombra(distancia: [f32; 2]) -> [f32; 2] {
    [distancia[0], -distancia[1]]
}

/// Desplazamientos en px de pantalla de las 4 copias de un Outline:
/// las diagonales (±dx, ±dy) ya en espacio de pantalla. Función pura.
pub fn desplazamientos_contorno(distancia: [f32; 2]) -> [[f32; 2]; 4] {
    let (dx, dy) = (distancia[0], -distancia[1]);
    [[dx, dy], [-dx, dy], [dx, -dy], [-dx, -dy]]
}

/// Datos de una Mask (Controles UI 12, deuda M4): recorta a sus
/// descendientes a la forma del gráfico de la máscara (su alfa). El
/// stencil de Unity no existe en el pase UI de este motor (D32 sin
/// stencil); el recorte se hace muestreando el alfa del sprite en el
/// fragment shader, con el mismo resultado visible. Sin sprite, la
/// Mask recorta por rect (como RectMask2D sin padding).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UIMaskData {
    /// Si es true, el gráfico de la máscara también se pinta (defecto
    /// Unity: true). En false solo recorta, no se ve.
    #[serde(default = "mostrar_grafico_mascara_por_defecto")]
    pub show_mask_graphic: bool,
}

fn mostrar_grafico_mascara_por_defecto() -> bool {
    true
}

impl Default for UIMaskData {
    fn default() -> Self {
        Self {
            show_mask_graphic: mostrar_grafico_mascara_por_defecto(),
        }
    }
}

/// Tipo de contenido de un InputField (literales Unity): qué caracteres
/// acepta el valor. Sin V6 (tecleo interactivo) el filtro se aplica al
/// fijar el valor (Inspector, C#, MCP) y al pintar (derivación).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoContenido {
    Estandar,
    Autocorreccion,
    Entero,
    Decimal,
    Alfanumerico,
    Nombre,
    Email,
    Contrasena,
    Pin,
    Personalizado,
}

pub fn resolver_tipo_contenido(s: &str) -> TipoContenido {
    match s {
        "Standard" => TipoContenido::Estandar,
        "Autocorrected" => TipoContenido::Autocorreccion,
        "IntegerNumber" => TipoContenido::Entero,
        "DecimalNumber" => TipoContenido::Decimal,
        "Alphanumeric" => TipoContenido::Alfanumerico,
        "Name" => TipoContenido::Nombre,
        "EmailAddress" => TipoContenido::Email,
        "Password" => TipoContenido::Contrasena,
        "Pin" => TipoContenido::Pin,
        "Custom" => TipoContenido::Personalizado,
        _ => TipoContenido::Estandar,
    }
}

/// Valida el valor de un InputField según su tipo y su límite: filtra
/// los caracteres no aceptados y trunca a `character_limit` caracteres
/// Unicode (limite <= 0 = sin límite). El filtrado va ANTES del truncado.
pub fn validar_texto_input(texto: &str, content_type: &str, character_limit: i32) -> String {
    let filtrado: String = match resolver_tipo_contenido(content_type) {
        TipoContenido::Estandar
        | TipoContenido::Autocorreccion
        | TipoContenido::Contrasena
        | TipoContenido::Personalizado => texto.to_string(),
        TipoContenido::Entero => filtrar_numero(texto, false),
        TipoContenido::Decimal => filtrar_numero(texto, true),
        TipoContenido::Pin => texto.chars().filter(|c| c.is_ascii_digit()).collect(),
        TipoContenido::Alfanumerico => {
            texto.chars().filter(|c| c.is_alphanumeric()).collect()
        }
        TipoContenido::Nombre => texto
            .chars()
            .filter(|c| c.is_alphabetic() || *c == ' ' || *c == '\'' || *c == '-')
            .collect(),
        TipoContenido::Email => texto
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '@' | '.' | '_' | '-' | '+'))
            .collect(),
    };
    if character_limit > 0 {
        filtrado.chars().take(character_limit as usize).collect()
    } else {
        filtrado
    }
}

/// Dígitos con `-` inicial opcional; con decimales, un solo `.`.
fn filtrar_numero(texto: &str, con_decimal: bool) -> String {
    let mut out = String::new();
    let mut punto = false;
    for (i, c) in texto.chars().enumerate() {
        if (c == '-' && i == 0) || c.is_ascii_digit() {
            out.push(c);
        } else if con_decimal && c == '.' && !punto {
            punto = true;
            out.push(c);
        }
    }
    out
}

/// Escrituras de `is_on` al ENCENDER el Toggle `id` (clic, setter,
/// MCP, Inspector): el propio Toggle a true y sus hermanos encendidos
/// del mismo grupo a false. Sin grupo (None) o con grupo huérfano (el
/// id no apunta a una entidad con ToggleGroup), solo el propio.
/// Función pura: no toca la escena.
pub fn escrituras_al_encender_toggle(entidades: &[EntityData], id: u64) -> Vec<(u64, bool)> {
    let Some(t) = entidades
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.ui_toggle.as_ref())
    else {
        return Vec::new();
    };
    let mut out = vec![(id, true)];
    if let Some(g) = t.group {
        if entidades
            .iter()
            .any(|e| e.id == g && e.ui_toggle_group.is_some())
        {
            for e in entidades {
                if e.id != id
                    && e.ui_toggle
                        .as_ref()
                        .is_some_and(|ot| ot.is_on && ot.group == Some(g))
                {
                    out.push((e.id, false));
                }
            }
        }
    }
    out
}

/// ¿Puede APAGARSE con un clic el Toggle `id`? No, si está encendido,
/// tiene grupo válido con `allow_switch_off == false` y es el ÚNICO
/// encendido del grupo. Apagar por setter/MCP/Inspector es escritura
/// directa y no pasa por aquí. Función pura.
pub fn puede_apagar_toggle(entidades: &[EntityData], id: u64) -> bool {
    let Some(t) = entidades
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.ui_toggle.as_ref())
    else {
        return true;
    };
    if !t.is_on {
        return true;
    }
    let Some(g) = t.group else {
        return true;
    };
    let Some(grupo) = entidades
        .iter()
        .find(|e| e.id == g)
        .and_then(|e| e.ui_toggle_group.as_ref())
    else {
        return true;
    };
    if grupo.allow_switch_off {
        return true;
    }
    entidades.iter().any(|e| {
        e.id != id
            && e.ui_toggle
                .as_ref()
                .is_some_and(|ot| ot.is_on && ot.group == Some(g))
    })
}

/// Elemento Imagen del Canvas (v2): muestra un asset de imagen
/// dentro de su RectTransform, con tinte multiplicativo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIImageData {
    /// Ruta del asset relativa a assets/, p. ej.
    /// "textures/icono.png"; vacío = sin imagen (no se dibuja).
    pub sprite: String,
    pub color: [f32; 4],
    /// Rect UV normalizado [x, y, w, h] dentro de la textura (RawImage):
    /// [0,0,1,1] = textura entera. Image lo deja siempre en el defecto.
    #[serde(default = "default_uv_rect")]
    pub uv_rect: [f32; 4],
    /// true = encajar la imagen conservando su proporción dentro
    /// del rect (letterbox); false = estirar al rect completo.
    pub preserve_aspect: bool,
    /// Tipo de imagen (Image finos, paquete 4): "Simple" | "Sliced" |
    /// "Tiled" | "Filled". Desconocido o vacío = Simple.
    #[serde(default = "default_image_type")]
    pub image_type: String,
    /// Borde del 9-slice en píxeles de la textura, orden Unity
    /// (izq, inf, der, sup). Solo se usa con Sliced.
    #[serde(default)]
    pub border: [f32; 4],
    /// Cantidad de relleno 0..=1 (Filled). 1.0 = imagen entera.
    #[serde(default = "default_fill_amount")]
    pub fill_amount: f32,
    /// Método de relleno (Filled): "Horizontal" | "Vertical".
    /// "Radial90/180/360" NO se pinta (sin abanico en el pipeline) y el
    /// resolver cae a Horizontal.
    #[serde(default = "default_fill_method")]
    pub fill_method: String,
    /// Origen del relleno (Filled): 0/1. Horizontal: 0 Izquierda,
    /// 1 Derecha. Vertical: 0 Abajo, 1 Arriba.
    #[serde(default)]
    pub fill_origin: i32,
    /// Estilo CSS extra del elemento (fase UI/Canvas), como en
    /// `UITextData::style_extra`.
    #[serde(default)]
    pub style_extra: String,
    /// Si el elemento participa en el hit-test de puntero.
    #[serde(default = "default_raycast_target")]
    pub raycast_target: bool,
}

fn default_uv_rect() -> [f32; 4] {
    [0.0, 0.0, 1.0, 1.0]
}

fn default_image_type() -> String {
    "Simple".to_string()
}

fn default_fill_amount() -> f32 {
    1.0
}

fn default_fill_method() -> String {
    "Horizontal".to_string()
}

impl Default for UIImageData {
    fn default() -> Self {
        Self {
            sprite: String::new(),
            color: [1.0, 1.0, 1.0, 1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            preserve_aspect: false,
            image_type: "Simple".to_string(),
            border: [0.0, 0.0, 0.0, 0.0],
            fill_amount: 1.0,
            fill_method: "Horizontal".to_string(),
            fill_origin: 0,
            style_extra: String::new(),
            raycast_target: true,
        }
    }
}

/// Imagen cruda del Canvas (RawImage, paquete 1 de controles): muestra
/// una textura de `assets/` con tinte multiplicativo y un rect UV
/// normalizado [x, y, w, h] dentro de ella. Sin preserve_aspect (Unity no
/// lo tiene en RawImage): la textura se estira al rect, recortada por el
/// uvRect. Reutiliza el segmento Imagen entero (mismo atlas).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIRawImageData {
    /// Ruta de la textura relativa a assets/, p. ej.
    /// "textures/icono.png"; vacío = sin imagen (no se dibuja).
    pub texture: String,
    /// Rect UV normalizado [x, y, w, h] dentro de la textura.
    /// [0,0,1,1] = textura entera.
    #[serde(default = "default_uv_rect")]
    pub uv_rect: [f32; 4],
    pub color: [f32; 4],
    /// Estilo CSS extra del elemento, como en `UIImageData::style_extra`.
    #[serde(default)]
    pub style_extra: String,
    /// Si el elemento participa en el hit-test de puntero.
    #[serde(default = "default_raycast_target")]
    pub raycast_target: bool,
}

impl Default for UIRawImageData {
    fn default() -> Self {
        Self {
            texture: String::new(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
            style_extra: String::new(),
            raycast_target: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UIDragData {
    /// true = el elemento se puede arrastrar con el ratón.
    pub draggable: bool,
    /// true = el elemento recibe sueltas (casillas de inventario).
    pub accepts_drop: bool,
    /// Método del script de ESTA entidad al empezar el arrastre.
    pub on_begin_drag: String,
    /// Método del script de ESTA entidad al terminar SU arrastre
    /// (se haya soltado sobre un destino o no).
    pub on_drag_end: String,
    /// Método del script de ESTA entidad cuando algo se suelta
    /// sobre ella (solo si accepts_drop).
    pub on_drop: String,
}

/// Activo de material estilo Unity: el formato vive en
/// `crate::material` (Materiales v2); se re-exporta aquí por
/// compatibilidad con los caminos existentes.
pub use crate::material::{MaterialData, SurfaceState};

/// Componente de animación de una entidad con modelo con piel (skinning).
/// Es deliberadamente mínimo: qué clip suena, a qué velocidad y si está
/// sonando. El modelo sale de `MeshData.model` y los clips, del .glb
/// importado; el tiempo del clip único NO vive aquí (es estado de runtime
/// de la app), pero la máquina de estados sí guarda el suyo en campos
/// `#[serde(skip)]` (nunca se serializan). Un `clip` vacío significa
/// «el primer clip del modelo». Los scripts lo controlan con
/// `Animator.Play("nombre")` (puente `animator_play`), como en Unity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorData {
    pub clip: String,
    pub speed: f32,
    pub playing: bool,

    /// Nombre del controlador en `assets/animators/`. Vacío = sin controlador
    /// (comportamiento clásico de un único clip; camino intacto).
    #[serde(default)]
    pub controller: String,

    // --- Estado de runtime de la máquina (NO se serializa) ---
    /// Estado actual del controlador.
    #[serde(skip)]
    pub current_state: String,
    /// Tiempo acumulado (s) dentro del estado actual.
    #[serde(skip)]
    pub state_time: f32,
    /// Estado origen de un fundido en curso, si lo hay.
    #[serde(skip)]
    pub fade_from_state: Option<String>,
    /// Tiempo del estado origen durante el fundido.
    #[serde(skip)]
    pub fade_from_time: f32,
    /// Duración total del fundido (s).
    #[serde(skip)]
    pub fade_duration: f32,
    /// Tiempo transcurrido del fundido (s).
    #[serde(skip)]
    pub fade_elapsed: f32,
    /// Valores de los parámetros (bool/trigger como 0..1).
    #[serde(skip)]
    pub params: std::collections::HashMap<String, f32>,
    /// Parámetros vector (`Animator.SetVector/GetVector` de Unity,
    /// obsoletos pero vivos en paquetes importados): el controlador
    /// no los declara (el enum de tipos no tiene vector), así que
    /// viven en su propio almacén por entidad, como los escalares.
    #[serde(skip)]
    pub params_vector: std::collections::HashMap<String, [f32; 3]>,
    /// Petición pendiente de salto de estado (Play/CrossFade con controlador):
    /// (nombre_estado, duración_fundido). La consume `advance`.
    #[serde(skip)]
    pub pending_play: Option<(String, f32)>,
    /// Petición pendiente de CrossFade libre sin controlador:
    /// (clip_destino, duración). La consume el bucle de dibujo.
    #[serde(skip)]
    pub pending_free_crossfade: Option<(String, f32)>,
    /// Relojes por clip de los hijos del blend tree del estado actual
    /// (Fase 4): clave = nombre de clip.
    #[serde(skip)]
    pub blend_times: std::collections::HashMap<String, f32>,
    /// Relojes de los hijos del blend tree del estado origen durante
    /// un fundido (Fase 4).
    #[serde(skip)]
    pub fade_blend_times: std::collections::HashMap<String, f32>,
    /// StateMachineBehaviours: estado que recibió OnStateEnter y aún
    /// no OnStateExit (el actual). Lo mantiene `advance`.
    #[serde(skip)]
    pub smb_entered: Option<String>,
    /// StateMachineBehaviours: estado saliente en fundido que aún no
    /// recibió OnStateExit. Lo mantiene `advance`.
    #[serde(skip)]
    pub smb_exiting: Option<String>,
    /// StateMachineBehaviours: paths de las máquinas que contienen
    /// a algún estado activo (contención, se haya anunciado o no).
    #[serde(skip)]
    pub smb_machines: Vec<String>,
    /// StateMachineBehaviours: máquinas con OnStateMachineEnter
    /// emitido y sin OnStateMachineExit (solo se anuncia al cruzar
    /// el Entry, como en Unity).
    #[serde(skip)]
    pub smb_machines_announced: Vec<String>,
    /// StateMachineBehaviours: máquina cuyo Exit cruza la transición
    /// que dejó saliente a `smb_exiting` en un fundido; `None` si la
    /// salida es directa (sin OnStateMachineExit).
    #[serde(skip)]
    pub smb_exit_machine: Option<String>,
}

impl Default for AnimatorData {
    fn default() -> Self {
        Self {
            clip: String::new(),
            speed: 1.0,
            playing: true,
            controller: String::new(),
            current_state: String::new(),
            state_time: 0.0,
            fade_from_state: None,
            fade_from_time: 0.0,
            fade_duration: 0.0,
            fade_elapsed: 0.0,
            params: std::collections::HashMap::new(),
            params_vector: std::collections::HashMap::new(),
            pending_play: None,
            pending_free_crossfade: None,
            blend_times: std::collections::HashMap::new(),
            fade_blend_times: std::collections::HashMap::new(),
            smb_entered: None,
            smb_exiting: None,
            smb_machines: Vec::new(),
            smb_machines_announced: Vec::new(),
            smb_exit_machine: None,
        }
    }
}

/// Resuelve un `RectTransformData` a píxeles de pantalla: devuelve
/// `[x, y, ancho, alto]` con el origen arriba a la izquierda e Y hacia
/// abajo, para una pantalla de `screen_w` × `screen_h` píxeles.
///
/// Es LA MISMA fórmula que usa la vista de juego del editor (egui) en
/// `render_in_game_canvas_ui`, para que el Canvas se vea idéntico dentro
/// del editor y en el juego standalone: el ancla se interpreta en
/// convención Unity (Y hacia arriba, de ahí el `1.0 - anchor_min[1]`),
/// la posición usa el `size_delta` sin clamar y el tamaño dibujado se
/// clampa a un mínimo de 10 px por eje, igual que allí.
///
/// No compone jerarquías: cada entidad se resuelve contra la pantalla
/// completa, que es también lo que hace hoy el editor.
/// Resuelve el rectángulo de un RectTransform dentro de un rect
/// PADRE (en píxeles, origen arriba-izquierda, Y hacia abajo), con
/// anclas completas (Fase 5): el span entre anchor_min y anchor_max
/// se estira con el padre y `size_delta` se suma al span. La
/// posición se calcula con el tamaño sin clamar y el tamaño de
/// salida se clampa a ≥10 px, como en la fórmula histórica.
pub fn resolve_ui_rect_in(rt: &RectTransformData, parent: [f32; 4]) -> [f32; 4] {
    let ax0 = parent[0] + parent[2] * rt.anchor_min[0];
    let ax1 = parent[0] + parent[2] * rt.anchor_max[0];
    let ay0 = parent[1] + parent[3] * (1.0 - rt.anchor_max[1]);
    let ay1 = parent[1] + parent[3] * (1.0 - rt.anchor_min[1]);
    let w = (ax1 - ax0) + rt.size_delta[0];
    let h = (ay1 - ay0) + rt.size_delta[1];
    let px = ax0 + (ax1 - ax0) * rt.pivot[0] + rt.anchored_position[0];
    // Punto de referencia de anclas Unity: Lerp(anchor_min, anchor_max,
    // pivot) con pivot.y desde ABAJO (0 = borde inferior). En pantalla
    // (Y hacia abajo) ay0 es el borde superior del span y ay1 el
    // inferior, así que el pivot se mide desde ay1: con la fórmula
    // anterior (desde ay0) todo contenedor estirado en Y con pivot.y
    // != 0.5 (p. ej. BottomRight pivot 0) caía fuera de pantalla por
    // arriba y su hijo contador con él. Ancla puntual y pivot 0.5 no
    // cambian.
    let py = ay1 - (ay1 - ay0) * rt.pivot[1] - rt.anchored_position[1];
    let x = px - w * rt.pivot[0];
    let y = py - h * (1.0 - rt.pivot[1]);
    [x, y, w.max(10.0), h.max(10.0)]
}

/// Resuelve contra la pantalla completa (la fórmula histórica: un
/// envoltorio de `resolve_ui_rect_in` con el padre = pantalla; con
/// anclas puntuales da exactamente lo mismo que siempre).
pub fn resolve_ui_rect(rt: &RectTransformData, screen_w: f32, screen_h: f32) -> [f32; 4] {
    resolve_ui_rect_in(rt, [0.0, 0.0, screen_w, screen_h])
}

/// Factor de escala del Canvas Scaler (Fase 5, modo «Scale With
/// Screen Size» de Unity): interpola logarítmicamente entre el
/// factor por ancho y el factor por alto según
/// `match_width_or_height` (0 = manda el ancho, 1 = manda el alto).
/// Referencia o pantalla inválidas → 1.
pub fn canvas_scale_factor(canvas: &CanvasData, screen_w: f32, screen_h: f32) -> f32 {
    let ref_w = canvas.reference_resolution[0];
    let ref_h = canvas.reference_resolution[1];
    if ref_w <= 0.0 || ref_h <= 0.0 || screen_w <= 0.0 || screen_h <= 0.0 {
        return 1.0;
    }
    let m = canvas.match_width_or_height.clamp(0.0, 1.0);
    let lw = (screen_w / ref_w).ln();
    let lh = (screen_h / ref_h).ln();
    (lw + (lh - lw) * m).exp()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityData {
    pub id: u64,
    pub active: bool,
    pub name: String,
    pub tag: String,
    pub layer: String,
    pub is_static: bool,
    /// DontDestroyOnLoad de Unity: marcada en runtime por
    /// `Object.DontDestroyOnLoad`; el cambio de escena (`SceneManager`)
    /// no la destruye a ella ni a sus descendientes. `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub dont_destroy_on_load: bool,
    pub components: Vec<String>,
    pub transform: TransformData,
    pub mesh: Option<MeshData>,
    pub script: Option<String>,
    pub script_data: Option<ScriptComponentData>,
    /// Todos los scripts de la entidad, como Unity (multi-script):
    /// una entidad lleva N MonoBehaviour. Aditivo: las escenas viejas
    /// no traen el campo y el singular (`script`/`script_data`, que
    /// espeja el primero) sigue cargando. Con skip si vacío, las
    /// escenas de un solo script no cambian de forma.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<ScriptComponentData>,
    pub physics: Option<PhysicsData>,
    /// Character Controller autorado en el editor (se crea en la física al entrar en Play).
    #[serde(default)]
    pub character: Option<CharacterData>,
    /// WheelCollider autorado/importado. `#[serde(default)]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel: Option<WheelData>,
    /// Joint (Configurable/Fixed/Hinge/Spring/Character) autorado/importado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<JointData>,
    pub audio: Option<AudioSourceData>,
    /// Emisor de partículas (Fase 8P).
    #[serde(default)]
    pub particles: Option<ParticleEmitterData>,
    pub camera: Option<CameraData>,
    pub light: Option<LightData>,
    /// Perfil de iluminación (integración de iluminación).
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub light_profile: Option<LightProfileData>,
    /// Bloque de niebla de escena (Fase 2). `#[serde(default)]`: las
    /// escenas anteriores no traen el campo.
    #[serde(default)]
    pub fog: Option<FogData>,
    /// Ambiente de escena (G1). `#[serde(default)]`: las escenas
    /// anteriores no traen el campo.
    #[serde(default)]
    pub ambient: Option<AmbientComponent>,
    /// Post de escena (G2). `#[serde(default)]`: las escenas
    /// anteriores no traen el campo.
    #[serde(default)]
    pub post: Option<PostComponent>,
    /// Caja de sombra del sol (Sombras). `#[serde(default)]`: las escenas
    /// anteriores no traen el campo y resuelven a 25 m / 2048.
    #[serde(default)]
    pub shadow: Option<ShadowComponent>,
    pub canvas: Option<CanvasData>,
    /// CanvasGroup serializado (clase 225). `#[serde(default)]`: las
    /// escenas anteriores no traen el campo y el grupo vale por
    /// defecto (alfa 1) si solo está el marcador en `components`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_group: Option<CanvasGroupData>,
    /// Filtros de audio serializados importados (.151).
    /// `#[serde(default)]`: las escenas anteriores no traen el
    /// campo y los filtros nacen con los defectos de Unity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_filters: Option<AudioFiltersData>,
    pub rect_transform: Option<RectTransformData>,
    pub ui_text: Option<UITextData>,
    pub ui_button: Option<UIButtonData>,
    /// Campo de entrada de texto del Canvas (V4). `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_input_field: Option<UIInputFieldData>,
    /// Interruptor del Canvas (Controles UI 7). `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_toggle: Option<UIToggleData>,
    /// Grupo de exclusividad de Toggles (Controles UI 7).
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_toggle_group: Option<UIToggleGroupData>,
    /// Deslizador del Canvas (Controles UI 8). `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_slider: Option<UISliderData>,
    /// Barra de desplazamiento del Canvas (Controles UI 9).
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_scrollbar: Option<UIScrollbarData>,
    /// Lista desplegable del Canvas (Controles UI 10).
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_dropdown: Option<UIDropdownData>,
    /// Sombra del gráfico (Controles UI 11): copia desplazada detrás.
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_shadow: Option<UIShadowData>,
    /// Contorno del gráfico (Controles UI 11): 4 copias en las
    /// diagonales. `#[serde(default)]`: las escenas anteriores no
    /// traen el campo.
    #[serde(default)]
    pub ui_outline: Option<UIOutlineData>,
    /// Máscara de formas (Controles UI 12, deuda M4): recorta a sus
    /// descendientes a la forma de su gráfico. `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_mask: Option<UIMaskData>,
    /// Vista con desplazamiento (Controles UI 13, deuda M6): muestra
    /// una ventana de un contenido mayor. `#[serde(default)]`: las
    /// escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_scroll_rect: Option<UIScrollRectData>,
    /// Elemento Imagen del Canvas (v2). `#[serde(default)]`: las
    /// escenas anteriores a la UI v2 no traen el campo.
    #[serde(default)]
    pub ui_image: Option<UIImageData>,
    /// Imagen cruda del Canvas (RawImage, paquete 1 de controles).
    /// `#[serde(default)]`: las escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_raw_image: Option<UIRawImageData>,

    /// Grupo de layout del Canvas (Fase 5). `#[serde(default)]`: las
    /// escenas anteriores no traen el campo.
    #[serde(default)]
    pub layout_group: Option<LayoutGroupData>,
    /// Tamaños de layout del hijo (V5b-1, G7-mínimo). `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub layout_element: Option<LayoutElementData>,
    /// Ajuste del grupo a su contenido (V5b-2, G6). `#[serde(default)]`:
    /// las escenas anteriores no traen el campo.
    #[serde(default)]
    pub content_size_fitter: Option<ContentSizeFitterData>,
    /// Ajuste de proporción del propio RectTransform (Controles UI 2,
    /// AspectRatioFitter). `#[serde(default)]`: las escenas anteriores
    /// no traen el campo.
    #[serde(default)]
    pub aspect_ratio_fitter: Option<UIAspectRatioFitterData>,
    pub grid_layout_group: Option<GridLayoutGroupData>,
    /// Máscara rectangular (V5c, M1). `#[serde(default)]`: las escenas
    /// anteriores no traen el campo.
    #[serde(default)]
    pub rect_mask2d: Option<RectMask2DData>,
/// Drag & drop de UI (Canvas v2). `#[serde(default)]`: las
    /// escenas anteriores no traen el campo.
    #[serde(default)]
    pub ui_drag: Option<UIDragData>,
    /// Animación de la entidad (skinning). `#[serde(default)]` mantiene
    /// cargables las escenas escritas antes de este campo: sin él, deserializar
    /// un .scene.json antiguo fallaría por campo ausente.
    #[serde(default)]
    pub animator: Option<AnimatorData>,
    /// Portal (bloque Portales): la entidad es la boca de un
    /// portal enlazado con la otra del mismo `pair`.
    /// `#[serde(default)]`: las escenas anteriores no lo traen.
    #[serde(default)]
    pub portal: Option<crate::portal::PortalData>,
    pub parent: Option<u64>,
    pub children: Vec<u64>,
    /// Prefab vivo (Fase A): ruta del `.prefab.json`, relativa al proyecto.
    /// Solo en la raíz de una instancia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab_source: Option<String>,
    /// Prefab vivo: huella de la instancia al instanciar/actualizar. Solo en la raíz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab_hash: Option<String>,
    /// Prefab vivo: id de esta entidad dentro del prefab. En todo el subárbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab_local_id: Option<u64>,
    /// Prefab vivo (Fase D): overrides de esta instancia frente a su asset.
    /// Solo en la raíz de la instancia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab_overrides: Option<crate::prefab::PrefabOverrides>,
}

impl EntityData {

    /// Todos los scripts de la entidad en orden: la lista
    /// multi-script si existe; si no, el singular heredado
    /// (`script_data`, o `script` a secas como clase sin datos).
    pub fn all_scripts(&self) -> Vec<ScriptComponentData> {
        if !self.scripts.is_empty() {
            return self.scripts.clone();
        }
        if let Some(d) = &self.script_data {
            return vec![d.clone()];
        }
        match &self.script {
            Some(c) if !c.is_empty() => vec![ScriptComponentData {
                class_name: c.clone(),
                ..ScriptComponentData::default()
            }],
            _ => Vec::new(),
        }
    }

    /// Clases de todos los scripts, en orden (spawn por entidad+clase).
    pub fn script_classes(&self) -> Vec<String> {
        self.all_scripts()
            .into_iter()
            .map(|d| d.class_name)
            .filter(|c| !c.is_empty())
            .collect()
    }

    /// Referencias de script en orden: (clase, ocurrencia), donde la
    /// ocurrencia cuenta POR CLASE desde 0. Una entidad puede llevar
    /// dos veces la misma clase (como Unity permite dos componentes
    /// iguales); entidad+clase no basta para distinguir sus
    /// instancias, entidad+clase+ocurrencia sí. La ocurrencia es
    /// estable mientras no cambie el orden de `scripts`.
    pub fn script_refs(&self) -> Vec<(String, u32)> {
        let mut conteo: HashMap<String, u32> = HashMap::new();
        self.script_classes()
            .into_iter()
            .map(|clase| {
                let ocurrencia = conteo.entry(clase.clone()).or_insert(0);
                let actual = *ocurrencia;
                *ocurrencia += 1;
                (clase, actual)
            })
            .collect()
    }

    pub fn has_scripts(&self) -> bool {
        !self.scripts.is_empty() || self.script_data.is_some() || self.script.is_some()
    }

    /// Fija la lista completa y espeja el primero en el singular
    /// heredado, para que el resto del motor y las escenas viejas
    /// sigan viendo un script válido.
    pub fn set_scripts(&mut self, scripts: Vec<ScriptComponentData>) {
        self.script_data = scripts.first().cloned();
        self.script = scripts
            .first()
            .map(|d| d.class_name.rsplit('.').next().unwrap_or(&d.class_name).to_string());
        self.scripts = scripts;
        if self.has_scripts() && !self.components.iter().any(|c| c == "Script") {
            self.components.push("Script".to_string());
        }
    }

    /// Añade un script sin tirar los que ya había (como AddComponent).
    pub fn add_script(&mut self, data: ScriptComponentData) {
        let mut todos = self.all_scripts();
        todos.push(data);
        self.set_scripts(todos);
    }

    /// Normaliza tras deserializar: lista desde el singular si falta,
    /// espejo singular desde la lista si sobra.
    pub fn normalize_scripts(&mut self) {
        let todos = self.all_scripts();
        if !todos.is_empty() {
            self.set_scripts(todos);
        }
    }

    /// `style_extra` de la componente que posee el estilo efectivo
    /// (prioridad: imagen > texto > botón). Devuelve `None` si la
    /// entidad no tiene ninguna componente de UI.
    pub fn style_extra_mut(&mut self) -> Option<&mut String> {
        if let Some(ref mut img) = self.ui_image {
            Some(&mut img.style_extra)
        } else if let Some(ref mut raw) = self.ui_raw_image {
            Some(&mut raw.style_extra)
        } else if let Some(ref mut txt) = self.ui_text {
            Some(&mut txt.style_extra)
        } else if let Some(ref mut btn) = self.ui_button {
            Some(&mut btn.style_extra)
        } else {
            None
        }
    }

    pub fn new(id: u64, name: String, components: Vec<String>) -> Self {
        let is_static = components.iter().any(|c| c == "StaticCollider");
        let mesh = if components.iter().any(|c| c == "MeshRenderer") {
            Some(MeshData::default())
        } else {
            None
        };
        let script = if components.iter().any(|c| c == "Script") {
            Some("GlassEngine.Core.Scripts.PlayerController".into())
        } else {
            None
        };
        let script_data = if script.is_some() {
            Some(ScriptComponentData::default())
        } else {
            None
        };
        let tiene_rigidbody = components.iter().any(|c| c == "RigidBody");
        let tiene_collider = components.iter().any(|c| c == "Collider");
        let physics = if !tiene_rigidbody && tiene_collider {
            // Regla refinada de D3m3tr10 (2026-11-18): sin RigidBody ni
            // CharacterController no hay física DINÁMICA. Un Collider solo
            // es geometría estática, como en Unity. "StaticCollider" a secas
            // sigue sin crear física aquí (el spawn la materializa).
            Some(PhysicsData {
                body_type: "Static".into(),
                has_rigidbody: false,
                has_collider: true,
                ..PhysicsData::default()
            })
        } else if tiene_rigidbody {
            // Con RigidBody: cuerpo según is_static y collider inferido
            // incluido (el spawn por código depende de este contrato).
            let body_type = if is_static { "Static".into() } else { "Dynamic".into() };
            Some(PhysicsData {
                body_type,
                has_rigidbody: true,
                has_collider: true,
                mass: 1.0,
                // Sin legado: el comportamiento (0.7 / 0.05) sale de
                // PROJECT_DEFAULT vía body_fallback_material.
                legacy_friction: None,
                legacy_restitution: None,
                box_extents: [0.5, 0.5, 0.5],
                box_offset: [0.0, 0.0, 0.0],
                linear_velocity: [0.0, 0.0, 0.0],
                layer: 0,
                collision_mask: u32::MAX,
                is_trigger: false,
                constraints: 0,
                linear_damping: 1.5,
                solver_velocity_iterations: 4,
                include_layers: 0,
                exclude_layers: 0,
                automatic_center_of_mass: true,
                automatic_inertia_tensor: true,
                angular_damping: 0.0,
                solver_iterations: 4,
                max_depenetration_velocity: 0.0,
                use_gravity: true,
                ccd: false,
                interpolate: false,
                colliders: Vec::new(),
                mesh_collider: MeshColliderMode::None,
                mesh_collider_material: String::new(),
                mesh_collider_model: String::new(),
                mesh_collider_object: String::new(),
                mesh_collider_is_trigger: false,
                mesh_collider_include_layers: 0,
                mesh_collider_exclude_layers: 0,
                mesh_collider_layer_override_priority: 0,
            })
        } else {
            None
        };
        let audio = if components.iter().any(|c| c == "AudioSource") {
            Some(AudioSourceData::default())
        } else {
            None
        };
        let particles = if components.iter().any(|c| c == "ParticleEmitter") {
            Some(ParticleEmitterData::default())
        } else {
            None
        };
        let mut camera = if components.iter().any(|c| c == "Camera") {
            Some(CameraData::default())
        } else {
            None
        };
        let light = if components.iter().any(|c| c == "Light") {
            Some(LightData::default())
        } else {
            None
        };
        let light_profile = if components.iter().any(|c| c == "LightProfile") {
            Some(LightProfileData::default())
        } else {
            None
        };
        let canvas = if components.iter().any(|c| c == "Canvas") {
            Some(CanvasData::default())
        } else {
            None
        };
        let rect_transform = if components.iter().any(|c| c == "RectTransform" || c == "Canvas" || c == "Text" || c == "Button" || c == "Image" || c == "InputField" || c == "RawImage") {
            Some(RectTransformData::default())
        } else {
            None
        };
        let ui_text = if components.iter().any(|c| c == "Text") {
            Some(UITextData::default())
        } else {
            None
        };
        let ui_button = if components.iter().any(|c| c == "Button") {
            Some(UIButtonData::default())
        } else {
            None
        };
        let ui_image = if components.iter().any(|c| c == "Image") {
            Some(UIImageData::default())
        } else {
            None
        };
        let ui_raw_image = if components.iter().any(|c| c == "RawImage") {
            Some(UIRawImageData::default())
        } else {
            None
        };
        let ui_input_field = if components.iter().any(|c| c == "InputField") {
            Some(UIInputFieldData::default())
        } else {
            None
        };
        let ui_toggle = if components.iter().any(|c| c == "Toggle") {
            Some(UIToggleData::default())
        } else {
            None
        };
        let ui_toggle_group = if components.iter().any(|c| c == "ToggleGroup") {
            Some(UIToggleGroupData::default())
        } else {
            None
        };
        let ui_slider = if components.iter().any(|c| c == "Slider") {
            Some(UISliderData::default())
        } else {
            None
        };
        let ui_scrollbar = if components.iter().any(|c| c == "Scrollbar") {
            Some(UIScrollbarData::default())
        } else {
            None
        };
        let ui_dropdown = if components.iter().any(|c| c == "Dropdown") {
            Some(UIDropdownData::default())
        } else {
            None
        };
        let ui_shadow = if components.iter().any(|c| c == "Shadow") {
            Some(UIShadowData::default())
        } else {
            None
        };
        let ui_outline = if components.iter().any(|c| c == "Outline") {
            Some(UIOutlineData::default())
        } else {
            None
        };
        let ui_mask = if components.iter().any(|c| c == "Mask") {
            Some(UIMaskData::default())
        } else {
            None
        };
        let ui_scroll_rect = if components.iter().any(|c| c == "ScrollRect") {
            Some(UIScrollRectData::default())
        } else {
            None
        };
        let animator = if components.iter().any(|c| c == "Animator") {
            Some(AnimatorData::default())
        } else {
            None
        };
        let layout_group = if components.iter().any(|c| c == "LayoutGroup") {
            Some(LayoutGroupData::default())
        } else {
            None
        };
        let layout_element = if components.iter().any(|c| c == "LayoutElement") {
            Some(LayoutElementData::default())
        } else {
            None
        };
        let content_size_fitter = if components.iter().any(|c| c == "ContentSizeFitter") {
            Some(ContentSizeFitterData::default())
        } else {
            None
        };
        let aspect_ratio_fitter = if components.iter().any(|c| c == "AspectRatioFitter") {
            Some(UIAspectRatioFitterData::default())
        } else {
            None
        };
        let grid_layout_group = if components.iter().any(|c| c == "GridLayoutGroup") {
            Some(GridLayoutGroupData::default())
        } else {
            None
        };
        let rect_mask2d = if components.iter().any(|c| c == "RectMask2D") {
            Some(RectMask2DData::default())
        } else {
            None
        };

        // Solo la «Main Camera» de la escena por defecto nace con el
        // tag de Unity: cualquier otro nombre con «Camera» (p. ej.
        // «Weapon Camera») es una cámara más, sin marca principal.
        let tag = if name.contains("Player") {
            "Player".into()
        } else if name == "Main Camera" && camera.is_some() {
            TAG_CAMARA_PRINCIPAL.into()
        } else {
            "Untagged".into()
        };
        if tag == TAG_CAMARA_PRINCIPAL {
            if let Some(cam) = camera.as_mut() {
                cam.is_main = true;
            }
        }

        Self {
            id,
            active: true,
            name,
            tag,
            layer: "Default".into(),
            is_static,
            dont_destroy_on_load: false,
            components,
            transform: TransformData::default(),
            mesh,
            script,
            script_data: script_data.clone(),
            scripts: script_data.into_iter().collect(),
            physics,
            character: None,
            wheel: None,
            joint: None,
            audio,
            particles,
            camera,
            light,
            light_profile,
            fog: None,
            ambient: None,
            post: None,
            shadow: None,
            canvas,
            canvas_group: None,
            audio_filters: None,
            rect_transform,
            ui_text,
            ui_button,
            ui_input_field,
            ui_toggle,
            ui_toggle_group,
            ui_slider,
            ui_scrollbar,
            ui_dropdown,
            ui_shadow,
            ui_outline,
            ui_mask,
            ui_scroll_rect,
            ui_image,
            ui_raw_image,
            ui_drag: None,
            layout_group,
            layout_element,
            content_size_fitter,
            aspect_ratio_fitter,
            grid_layout_group,
            rect_mask2d,
            portal: None,
            animator,
            parent: None,
            children: Vec::new(),
            prefab_source: None,
            prefab_hash: None,
            prefab_local_id: None,
            prefab_overrides: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SceneState {
    pub entities: Vec<EntityData>,
    pub next_entity_id: u64,
    /// Generación del mundo: sale del contador monótono del proceso
    /// (`reservar_generacion_proceso`) en cada sustitución completa
    /// de entidades (`replace_entities`, el punto único) y con
    /// `bump_generation` en las vías que sustituyen sin pasar por él.
    /// Nunca retrocede aunque se restaure una foto clonada con una
    /// generación vieja: el bump reserva sobre el contador del
    /// proceso, no sobre el valor de la foto. Distingue instancias
    /// de script de escenas distintas aunque reutilicen
    /// entity_id+clase+ocurrencia (A→B→A): una instancia sellada con
    /// una generación vieja es obsoleta salvo que su entidad
    /// sobreviva (DontDestroyOnLoad), caso en el que se re-sella. No
    /// viaja en el JSON de escena (la escena guardada no tiene
    /// generación: nace en 0, el `#[serde(default)]` equivalente para
    /// un campo que `SceneState` no serializa).
    pub generation: u64,
    /// Versión del esquema de UI de la escena (fase UI/Canvas):
    /// 0 = formato anterior a la fase (raíz JSON = array de entidades);
    /// 1 = raíz objeto con `ui_schema_version`. La migración vive en
    /// el crate `glass_ui`; aquí solo se conserva el número al
    /// cargar/guardar.
    /// 2 = SIGNO X (.84): la X guardada sigue la convención de Unity
    /// (positiva apunta abajo). Al cargar una escena con versión < 2 se
    /// niega la X de cada entidad y su cuaternión queda idéntico.
    pub ui_schema_version: u32,
    pub viewport_snapshot_png: Option<Vec<u8>>,
    pub shaders_reloaded_flag: bool,
    /// Caché SoA de transforms (Fase 7): la resolución de mundos
    /// trabaja sobre arrays contiguos; la fuente autoral sigue
    /// siendo `EntityData.transform`.
    pub transform_store: std::cell::RefCell<crate::transforms::TransformStore>,
    /// Índice id -> posición en `entities`. No asumir que está
    /// siempre sincronizado: código externo puede mutar `entities`
    /// directamente (push/retain en tests de canvas_ui.rs). Usar
    /// siempre `ensure_index`/`index_lookup` antes de leerlo.
    id_index: std::cell::RefCell<HashMap<u64, usize>>,
    /// Índice padre -> hijos por puntero `parent` (la autoridad
    /// para huérfanos no listados en `children`), con la longitud
    /// de `entities` al construirlo. Perezoso: se construye en el
    /// primer `delete_subtree` y se reutiliza mientras la longitud
    /// coincida; `get_entity_mut` lo invalida (cualquier mutación
    /// por la API puede tocar `parent`), igual que la sustitución
    /// completa y la reexpansión de prefab. Sin él, cada
    /// `delete_subtree` barría `entities` entero buscando
    /// huérfanos y un teardown objeto a objeto quedaba O(n²).
    /// Residuo declarado, como en `id_index`: mutar
    /// `entities[i].parent` directamente sin cambiar la longitud
    /// no se detecta; la vía API (`get_entity_mut`) sí invalida.
    hijos_por_padre: std::cell::RefCell<Option<IndiceHijos>>,
}

/// Índice de jerarquía para bajas acotadas (ver
/// `SceneState::hijos_por_padre`): hijos por puntero `parent`,
/// posición de cada hijo en la lista `children` de su padre
/// (desvincular un hermano entre miles era `retain` O(hermanos)
/// por baja, el otro término cuadrático del teardown medido) y
/// los ids listados más de una vez, que caen al `retain` clásico
/// para conservar la semántica exacta con listas inconsistentes.
#[derive(Debug, Clone)]
struct IndiceHijos {
    len: usize,
    por_padre: HashMap<u64, Vec<u64>>,
    posicion: HashMap<u64, (u64, usize)>,
    duplicados: std::collections::HashSet<u64>,
}

impl Default for SceneState {
    fn default() -> Self {
        Self {
            entities: vec![
                EntityData::new(1, "Main Camera".into(), vec!["Transform".into(), "Camera".into()]),
                EntityData::new(2, "Directional Light".into(), vec!["Transform".into(), "Light".into()]),
                EntityData::new(3, "Vulkan Viewport Triangle".into(), vec!["Transform".into(), "MeshRenderer".into(), "Material".into()]),
                EntityData::new(4, "Player Entity".into(), vec!["Transform".into(), "Script".into()]),
            ],
            next_entity_id: 5,
            generation: 0,
            ui_schema_version: UI_SCHEMA_VERSION_ACTUAL,
            viewport_snapshot_png: None,
            shaders_reloaded_flag: false,
            transform_store: std::cell::RefCell::new(crate::transforms::TransformStore::new()),
            id_index: std::cell::RefCell::new(HashMap::new()),
            hijos_por_padre: std::cell::RefCell::new(None),
        }
    }
}

/// Copia de seguridad de la versión anterior de una escena al
/// guardar (auditoría C9): `<ruta>.snapshots/<nombre>-<millis>.json`,
/// con poda a las 10 más recientes. Sin archivo previo, no hace
/// nada; cualquier fallo se ignora (guardar nunca debe fallar por
/// culpa de la copia).
fn snapshot_previous_version(path: &str) {
    let p = std::path::Path::new(path);
    if !p.exists() {
        return;
    }
    let Some(stem) = p.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let dir = p.with_extension("snapshots");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let destino = dir.join(format!("{stem}-{millis}.json"));
    if std::fs::copy(p, &destino).is_err() {
        return;
    }
    // Poda: solo las 10 instantáneas más recientes de ESTA escena.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut propias: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|q| {
                q.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with(stem))
                    .unwrap_or(false)
            })
            .collect();
        propias.sort();
        while propias.len() > 10 {
            let vieja = propias.remove(0);
            let _ = std::fs::remove_file(vieja);
        }
    }
}

/// Versión actual del esquema de UI al guardar una escena nueva
/// (fase UI/Canvas). La versión 0 es el formato anterior a la fase:
/// la raíz del JSON es directamente el array de entidades.
pub const UI_SCHEMA_VERSION_ACTUAL: u32 = 2;

/// Parsea el JSON de una escena aceptando las dos formas de raíz:
/// el array desnudo de entidades (versión 0) y el objeto
/// `{"ui_schema_version": N, "entities": [...]}` (versión N).
/// Devuelve la versión declarada y las entidades. Es el único punto
/// de parseo de escenas: lo usan `SceneState::load_from_json` y el
/// `SceneManager`.
pub fn parsear_escena(json: &str) -> Result<(u32, Vec<EntityData>), String> {
    // Parseo directo a las entidades, sin árbol `Value` intermedio
    // ni clon del subárbol `entities`: con corpus de miles de
    // entidades ese doble parseo era el término dominante medido
    // de la fase de carga (sonda A→B→A .142: segundos en debug).
    // Tolerancia histórica de la versión: cualquier valor que no
    // sea un entero u32 válido (null, string, float, negativo,
    // >u32, objeto…) se lee como 0 —formato anterior a la fase—,
    // como hacía el parseo por `Value` con `as_u64` antes del
    // parseo directo. Solo este campo se materializa como `Value`;
    // `entities` sigue parseando directo sin árbol intermedio.
    fn version_tolerante<'de, D>(deserializer: D) -> Result<u32, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let valor = serde_json::Value::deserialize(deserializer)?;
        Ok(valor
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0))
    }
    #[derive(Deserialize)]
    struct EscenaArchivo {
        #[serde(default, deserialize_with = "version_tolerante")]
        ui_schema_version: u32,
        entities: Option<Vec<EntityData>>,
    }
    let recortado = json.trim_start();
    if recortado.starts_with('[') {
        let mut entities: Vec<EntityData> =
            serde_json::from_str(json).map_err(|e| e.to_string())?;
        sincronizar_marca_camara_principal(&mut entities);
        return Ok((0, entities));
    }
    let archivo: EscenaArchivo = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut entities = archivo
        .entities
        .ok_or_else(|| "escena sin campo 'entities'".to_string())?;
    sincronizar_marca_camara_principal(&mut entities);
    Ok((archivo.ui_schema_version, entities))
}

/// Sincroniza la marca propia `is_main` con el tag de Unity
/// `MainCamera`: al importar/cargar, el tag es la autoridad, así que
/// toda cámara etiquetada como principal queda marcada también en
/// `is_main` (repara escenas guardadas o importadas donde las dos
/// marcas se contradecían). No limpia `is_main` de tags distintos:
/// es la marca del checkbox del editor (p. ej. una cámara con tag
/// Player puede ser principal por decisión explícita) y no se
/// reescriben tags.
pub fn sincronizar_marca_camara_principal(entities: &mut [EntityData]) {
    for entidad in entities {
        if entidad.tag == TAG_CAMARA_PRINCIPAL {
            if let Some(cam) = entidad.camera.as_mut() {
                cam.is_main = true;
            }
        }
    }
}

/// Serializa una escena en la forma objeto actual (con versión).
pub fn serializar_escena(version: u32, entities: &[EntityData]) -> Result<String, String> {
    let valor = serde_json::json!({
        "ui_schema_version": version,
        "entities": entities,
    });
    serde_json::to_string_pretty(&valor).map_err(|e| e.to_string())
}

/// Preset de entidad UI (frente MCP UI, M4): los mismos valores que el
/// editor crea desde su menú (`HierarchyPanel::instantiate_preset`), para
/// que el editor y `glass_ui_create` usen UNA sola definición. Los de
/// grupo/rejilla existen para el editor; la tool MCP solo expone los 6
/// presets cerrados (Panel, Imagen, Texto, Boton, InputField, Canvas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPreset {
    Canvas,
    Texto,
    Boton,
    Panel,
    Imagen,
    RawImage,
    InputField,
    Toggle,
    ToggleGroup,
    Slider,
    Scrollbar,
    Dropdown,
    GrupoFila,
    GrupoColumna,
    Rejilla,
}

/// Deriva los datos UI nativos (Image/Text/Button/RawImage) desde los
/// campos serializados de los componentes uGUI importados como script
/// (`UnityEngine.UI.*`): el convertidor los transporta como
/// MonoBehaviour con sus campos, pero el pintor y el hit-test del
/// Canvas leen `ui_image`/`ui_text`/`ui_button`, así que sin esta
/// derivación toda la UI importada de Unity era invisible y no
/// recibía clics. Idempotente: no pisa datos nativos ya presentes
/// (autorados en el editor); solo rellena el sprite si estaba vacío
/// y el resolutor conoce su guid.
pub fn derivar_ui_desde_scripts(
    e: &mut EntityData,
    resolver_sprite: &dyn Fn(&str) -> Option<String>,
) {
    fn num(v: Option<&serde_json::Value>) -> Option<f32> {
        v.and_then(|x| x.as_f64()).map(|x| x as f32)
    }
    fn bandera(v: Option<&serde_json::Value>, defecto: bool) -> bool {
        match v {
            Some(serde_json::Value::Bool(b)) => *b,
            Some(x) => x.as_f64().map_or(defecto, |n| n != 0.0),
            None => defecto,
        }
    }
    fn color(v: Option<&serde_json::Value>) -> Option<[f32; 4]> {
        let o = v?;
        Some([
            num(o.get("r"))?,
            num(o.get("g"))?,
            num(o.get("b"))?,
            num(o.get("a")).unwrap_or(1.0),
        ])
    }
    /// Texto serializado Unity: cadena, o numero YAML sin comillas
    /// (m_Text: 30 se parsea int/float, no string). Sin esto el
    /// contador caia al texto por defecto de UITextData.
    fn texto_escalar(v: Option<&serde_json::Value>) -> Option<String> {
        match v? {
            serde_json::Value::String(t) => Some(t.clone()),
            serde_json::Value::Number(n) => Some(
                n.as_i64()
                    .map(|i| i.to_string())
                    .or_else(|| n.as_u64().map(|u| u.to_string()))
                    .unwrap_or_else(|| {
                        let f = n.as_f64().unwrap_or(0.0);
                        if f.fract() == 0.0 && f.abs() < 1e15 {
                            format!("{}", f as i64)
                        } else {
                            // Display de f64 ya recorta ceros finales.
                            format!("{f}")
                        }
                    }),
            ),
            _ => None,
        }
    }
    fn guid_ref(v: Option<&serde_json::Value>) -> Option<String> {
        v?.get("$ref")?.get("guid")?.as_str().map(str::to_string)
    }
    fn anadir(e: &mut EntityData, nombre: &str) {
        if !e.components.iter().any(|c| c == nombre) {
            e.components.push(nombre.to_string());
        }
    }
    for script in e.all_scripts() {
        let campos = &script.campos;
        // Botón personalizado: un script de proyecto que hereda de
        // Selectable (firma serializada m_Interactable/m_Transition/
        // m_Colors/m_TargetGraphic) y expone m_OnClick es, para el
        // hit-test y el control, un Button aunque su clase no sea
        // UnityEngine.UI.Button (p. ej. widgets MultiInput de un
        // paquete). Sin esto su Image se come el clic y el control
        // no se reconoce. Toggle/Slider usan m_OnValueChanged, no
        // m_OnClick, así que no se pisan.
        let es_boton_personalizado = campos.contains_key("m_OnClick")
            && campos.contains_key("m_Interactable")
            && campos.contains_key("m_Transition")
            && campos.contains_key("m_Colors")
            && campos.contains_key("m_TargetGraphic");
        let clase = if es_boton_personalizado {
            "UnityEngine.UI.Button"
        } else {
            script.class_name.as_str()
        };
        match clase {
            "UnityEngine.UI.Image" => {
                let sprite = guid_ref(campos.get("m_Sprite"))
                    .and_then(|g| resolver_sprite(&g))
                    .map(|r| {
                        r.strip_prefix("Assets/")
                            .or_else(|| r.strip_prefix("assets/"))
                            .unwrap_or(&r)
                            .to_string()
                    })
                    .unwrap_or_default();
                match &mut e.ui_image {
                    Some(img) => {
                        if img.sprite.is_empty() && !sprite.is_empty() {
                            img.sprite = sprite;
                        }
                    }
                    None => {
                        let mut img = UIImageData {
                            sprite,
                            ..UIImageData::default()
                        };
                        if let Some(c) = color(campos.get("m_Color")) {
                            img.color = c;
                        }
                        img.preserve_aspect =
                            bandera(campos.get("m_PreserveAspect"), false);
                        img.raycast_target =
                            bandera(campos.get("m_RaycastTarget"), true);
                        img.image_type = match num(campos.get("m_Type"))
                            .map(|n| n as i32)
                        {
                            Some(1) => "Sliced".into(),
                            Some(2) => "Tiled".into(),
                            Some(3) => "Filled".into(),
                            _ => "Simple".into(),
                        };
                        if let Some(f) = num(campos.get("m_FillAmount")) {
                            img.fill_amount = f.clamp(0.0, 1.0);
                        }
                        img.fill_method = match num(campos.get("m_FillMethod"))
                            .map(|n| n as i32)
                        {
                            Some(1) => "Vertical".into(),
                            _ => "Horizontal".into(),
                        };
                        img.fill_origin =
                            num(campos.get("m_FillOrigin")).unwrap_or(0.0) as i32;
                        e.ui_image = Some(img);
                    }
                }
                anadir(e, "Image");
            }
            "UnityEngine.UI.RawImage" => {
                if e.ui_raw_image.is_none() {
                    let mut img = UIRawImageData::default();
                    if let Some(g) = guid_ref(campos.get("m_Texture")) {
                        if let Some(ruta) = resolver_sprite(&g) {
                            img.texture = ruta;
                        }
                    }
                    if let Some(c) = color(campos.get("m_Color")) {
                        img.color = c;
                    }
                    img.raycast_target =
                        bandera(campos.get("m_RaycastTarget"), true);
                    if let Some(uv) = campos.get("m_UVRect") {
                        img.uv_rect = [
                            num(uv.get("x")).unwrap_or(0.0),
                            num(uv.get("y")).unwrap_or(0.0),
                            num(uv.get("width")).unwrap_or(1.0),
                            num(uv.get("height")).unwrap_or(1.0),
                        ];
                    }
                    e.ui_raw_image = Some(img);
                }
                anadir(e, "RawImage");
            }
            // TMP (TextMeshProUGUI/TextMeshPro) es un Text de UI en
            // Unity: sin derivarlo, todo el HUD TMP importado era
            // invisible (326 entidades en NeoFPS). Llega con campos
            // uGUI (m_Text/m_FontData) o nativos TMP (m_text/
            // m_fontSize/m_fontColor) segun el paquete.
            "UnityEngine.UI.Text" | "TMPro.TextMeshProUGUI" | "TMPro.TextMeshPro" => {
                if e.ui_text.is_none() {
                    let mut txt = UITextData::default();
                    if let Some(t) = texto_escalar(
                        campos.get("m_Text").or_else(|| campos.get("m_text")),
                    ) {
                        txt.text = t;
                    }
                    if let Some(c) = color(
                        campos.get("m_Color").or_else(|| campos.get("m_fontColor")),
                    ) {
                        txt.color = c;
                    }
                    if let Some(fs) = num(campos.get("m_fontSize")) {
                        if fs > 0.0 {
                            txt.font_size = fs;
                        }
                    }
                    txt.auto_size =
                        bandera(campos.get("m_enableAutoSizing"), txt.auto_size);
                    if let Some(mn) = num(campos.get("m_fontSizeMin")) {
                        txt.min_size = mn;
                    }
                    if let Some(mx) = num(campos.get("m_fontSizeMax")) {
                        txt.max_size = mx;
                    }
                    txt.raycast_target =
                        bandera(campos.get("m_RaycastTarget"), true);
                    if let Some(fd) = campos.get("m_FontData") {
                        if let Some(fs) = num(fd.get("m_FontSize")) {
                            if fs > 0.0 {
                                txt.font_size = fs;
                            }
                        }
                        // TextAnchor de Unity: 0..8 en rejilla 3x3
                        // (Upper/Middle/Lower x Left/Center/Right).
                        txt.align = match num(fd.get("m_Alignment"))
                            .map(|n| n as i32)
                        {
                            Some(1) | Some(4) | Some(7) => "Center".into(),
                            Some(2) | Some(5) | Some(8) => "Right".into(),
                            _ => "Left".into(),
                        };
                        let estilo = num(fd.get("m_FontStyle"))
                            .map(|n| n as i32)
                            .unwrap_or(0);
                        txt.bold = estilo == 1 || estilo == 3;
                        txt.italic = estilo == 2 || estilo == 3;
                        txt.auto_size = bandera(fd.get("m_BestFit"), false);
                        if let Some(mn) = num(fd.get("m_MinSize")) {
                            txt.min_size = mn;
                        }
                        if let Some(mx) = num(fd.get("m_MaxSize")) {
                            txt.max_size = mx;
                        }
                    }
                    e.ui_text = Some(txt);
                }
                anadir(e, "Text");
            }
            "UnityEngine.UI.Button" => {
                if e.ui_button.is_none() {
                    let mut btn = UIButtonData {
                        interactable: bandera(campos.get("m_Interactable"), true),
                        transition: match num(campos.get("m_Transition"))
                            .map(|n| n as i32)
                        {
                            Some(0) => "None".into(),
                            Some(2) => "SpriteSwap".into(),
                            Some(3) => "Animation".into(),
                            _ => "ColorTint".into(),
                        },
                        ..Default::default()
                    };
                    if let Some(cols) = campos.get("m_Colors") {
                        let mut bloque = UIColorBlockData::default();
                        if let Some(c) = color(cols.get("m_NormalColor")) {
                            bloque.normal = c;
                        }
                        if let Some(c) = color(cols.get("m_HighlightedColor")) {
                            bloque.highlighted = c;
                        }
                        if let Some(c) = color(cols.get("m_PressedColor")) {
                            bloque.pressed = c;
                        }
                        if let Some(c) = color(cols.get("m_SelectedColor")) {
                            bloque.selected = c;
                        }
                        if let Some(c) = color(cols.get("m_DisabledColor")) {
                            bloque.disabled = c;
                        }
                        if let Some(m) = num(cols.get("m_ColorMultiplier")) {
                            bloque.color_multiplier = m;
                        }
                        if let Some(f) = num(cols.get("m_FadeDuration")) {
                            bloque.fade_duration = f;
                        }
                        btn.target_graphic_color = bloque.normal;
                        btn.colors = bloque;
                    }
                    e.ui_button = Some(btn);
                }
                anadir(e, "Button");
            }
            _ => {}
        }
    }
}

impl SceneState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconstruye el índice completo id->posición. O(N).
    fn rebuild_index(&self) {
        let mut idx = self.id_index.borrow_mut();
        idx.clear();
        idx.reserve(self.entities.len());
        for (pos, e) in self.entities.iter().enumerate() {
            idx.insert(e.id, pos);
        }
    }

    /// Verificación barata + reparación puntual antes de cada lookup.
    /// - Longitud distinta (push/retain externo, carga de escena):
    ///   reconstrucción completa.
    /// - Longitud igual pero entrada de `id` desalineada: búsqueda
    ///   lineal puntual y reparación solo de esa entrada.
    fn ensure_index(&self, id: u64) {
        let needs_full_rebuild = {
            let idx = self.id_index.borrow();
            idx.len() != self.entities.len()
        };
        if needs_full_rebuild {
            self.rebuild_index();
            return;
        }
        let stale = {
            let idx = self.id_index.borrow();
            match idx.get(&id) {
                Some(&pos) => self.entities.get(pos).map(|e| e.id != id).unwrap_or(true),
                None => false,
            }
        };
        if stale {
            if let Some(pos) = self.entities.iter().position(|e| e.id == id) {
                self.id_index.borrow_mut().insert(id, pos);
            } else {
                self.id_index.borrow_mut().remove(&id);
            }
        }
    }

    /// Resuelve la posición de `id` en `entities`, O(1) amortizado.
    fn index_lookup(&self, id: u64) -> Option<usize> {
        self.ensure_index(id);
        {
            let idx = self.id_index.borrow();
            if let Some(&pos) = idx.get(&id) {
                if self.entities.get(pos).map(|e| e.id == id).unwrap_or(false) {
                    return Some(pos);
                }
            }
        }
        // Fallback defensivo: búsqueda lineal + reparación.
        if let Some(pos) = self.entities.iter().position(|e| e.id == id) {
            self.id_index.borrow_mut().insert(id, pos);
            return Some(pos);
        }
        None
    }

    /// Invalida el índice padre->hijos: la próxima baja lo
    /// reconstruye una vez O(n) y las siguientes vuelven a ser
    /// acotadas al subárbol.
    fn invalidar_indice_hijos(&self) {
        *self.hijos_por_padre.borrow_mut() = None;
    }

    /// Construye el índice padre->hijos si falta o si la longitud
    /// de `entities` cambió desde que se construyó (push/retain
    /// externos o internos sin invalidación explícita).
    fn ensure_indice_hijos(&self) {
        let vigente = matches!(
            &*self.hijos_por_padre.borrow(),
            Some(indice) if indice.len == self.entities.len()
        );
        if vigente {
            return;
        }
        let mut indice = IndiceHijos {
            len: self.entities.len(),
            por_padre: HashMap::new(),
            posicion: HashMap::new(),
            duplicados: std::collections::HashSet::new(),
        };
        for e in &self.entities {
            if let Some(pid) = e.parent {
                indice.por_padre.entry(pid).or_default().push(e.id);
            }
            for (pos, hijo) in e.children.iter().enumerate() {
                if indice.posicion.insert(*hijo, (e.id, pos)).is_some() {
                    indice.duplicados.insert(*hijo);
                }
            }
        }
        *self.hijos_por_padre.borrow_mut() = Some(indice);
    }

    pub fn create_entity(&mut self, name: String, components: Vec<String>) -> u64 {
        let id = self.next_entity_id;
        self.next_entity_id += 1;
        // Mantener el índice sincronizado incrementalmente: O(1).
        // Si estaba desincronizado (mutación externa previa), el
        // próximo lookup lo reconstruirá por diferencia de longitud.
        let pos = self.entities.len();
        self.entities.push(EntityData::new(id, name, components));
        self.id_index.borrow_mut().insert(id, pos);
        // La entidad nueva nace sin padre: el índice de hijos sigue
        // válido, solo cambia la longitud registrada.
        if let Some(indice) = &mut *self.hijos_por_padre.borrow_mut() {
            indice.len = self.entities.len();
        }
        id
    }

    /// Crea una entidad de un preset UI SIN emparentar (como el editor:
    /// el llamador hace el reparent si hace falta). `nombre` sustituye
    /// al nombre del preset cuando se da (y no está vacío).
    pub fn create_ui_preset(&mut self, preset: UiPreset, nombre: Option<String>) -> u64 {
        let (defecto, componentes): (&str, Vec<String>) = match preset {
            UiPreset::Canvas => (
                "Canvas",
                vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
            ),
            UiPreset::Texto => (
                "Text (TMP)",
                vec!["Transform".into(), "RectTransform".into(), "Text".into()],
            ),
            UiPreset::Boton => (
                "Button",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Button".into(),
                    "Text".into(),
                ],
            ),
            UiPreset::Panel => (
                "Panel",
                vec!["Transform".into(), "RectTransform".into(), "Image".into()],
            ),
            UiPreset::Imagen => (
                "Imagen",
                vec!["Transform".into(), "RectTransform".into(), "Image".into()],
            ),
            UiPreset::RawImage => (
                "RawImage",
                vec!["Transform".into(), "RectTransform".into(), "RawImage".into()],
            ),
            UiPreset::InputField => (
                "InputField",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "InputField".into(),
                    "Image".into(),
                ],
            ),
            UiPreset::Toggle => (
                "Toggle",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Toggle".into(),
                    "Image".into(),
                    "Text".into(),
                ],
            ),
            UiPreset::ToggleGroup => (
                "ToggleGroup",
                vec!["Transform".into(), "ToggleGroup".into()],
            ),
            UiPreset::Slider => (
                "Slider",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Slider".into(),
                    "Image".into(),
                ],
            ),
            UiPreset::Scrollbar => (
                "Scrollbar",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Scrollbar".into(),
                    "Image".into(),
                ],
            ),
            UiPreset::Dropdown => (
                "Dropdown",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Dropdown".into(),
                    "Image".into(),
                    "Text".into(),
                ],
            ),
            UiPreset::GrupoFila => (
                "Grupo Fila",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Image".into(),
                    "LayoutGroup".into(),
                ],
            ),
            UiPreset::GrupoColumna => (
                "Grupo Columna",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Image".into(),
                    "LayoutGroup".into(),
                ],
            ),
            UiPreset::Rejilla => (
                "Panel con rejilla",
                vec![
                    "Transform".into(),
                    "RectTransform".into(),
                    "Image".into(),
                    "GridLayoutGroup".into(),
                ],
            ),
        };
        let nombre_final = nombre
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| defecto.to_string());
        let id = self.create_entity(nombre_final, componentes);
        let Some(ent) = self.get_entity_mut(id) else {
            return id;
        };
        match preset {
            UiPreset::Canvas | UiPreset::Texto => {}
            UiPreset::Boton => {
                if let Some(txt) = &mut ent.ui_text {
                    txt.text = "Button".into();
                }
            }
            // C7 (defecto 5): el fondo blanco por defecto NO va en el
            // style_extra. El blanco ya llega por `img.color`
            // ([1,1,1,1] por defecto) a través de `capa_componente`
            // (glass_ui/parser.rs), que lo mete como `background-color`
            // resuelto, y el pintor lo pinta sin necesitar sprite
            // (pintor.rs: fondo desde el estilo resuelto; el sprite es
            // un segmento aparte). Ponerlo en el style_extra lo
            // convertía en una anulación que pisaba cualquier «Tinte»
            // que el usuario eligiera en el Inspector, en silencio.
            UiPreset::Panel | UiPreset::Imagen | UiPreset::RawImage => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [200.0, 200.0];
                }
            }
            UiPreset::GrupoFila => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [400.0, 100.0];
                }
                if let Some(lg) = &mut ent.layout_group {
                    lg.direction = "horizontal".into();
                    lg.spacing = 8.0;
                    lg.padding = [0.0; 4];
                    lg.alignment = "start".into();
                }
            }
            UiPreset::GrupoColumna => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [200.0, 300.0];
                }
                if let Some(lg) = &mut ent.layout_group {
                    lg.direction = "vertical".into();
                    lg.spacing = 8.0;
                    lg.padding = [0.0; 4];
                    lg.alignment = "start".into();
                }
            }
            UiPreset::Rejilla => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [400.0, 300.0];
                }
            }
            UiPreset::InputField => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [200.0, 40.0];
                }
                // Texto oscuro sobre fondo blanco, como Unity: el
                // default del componente es blanco y sobre blanco no
                // se vería.
                if let Some(campo) = &mut ent.ui_input_field {
                    campo.color = [0.1, 0.1, 0.1, 1.0];
                }
            }
            UiPreset::Toggle => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [160.0, 20.0];
                }
                if let Some(txt) = &mut ent.ui_text {
                    txt.text = "Toggle".into();
                }
            }
            UiPreset::ToggleGroup => {}
            UiPreset::Slider => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [160.0, 20.0];
                }
                // Pista gris oscuro sobre la que el relleno verde y el
                // asa casi blanca se distinguen (con la pista blanca del
                // defecto no se vería el relleno).
                if let Some(img) = &mut ent.ui_image {
                    img.color = [0.35, 0.35, 0.35, 1.0];
                }
            }
            UiPreset::Scrollbar => {
                if let Some(rt) = &mut ent.rect_transform {
                    // Vertical por defecto, como en Unity (20×160).
                    rt.size_delta = [20.0, 160.0];
                }
                // Pista gris oscuro sobre la que el asa casi blanca se
                // distingue (con la pista blanca del defecto no se
                // vería el asa).
                if let Some(img) = &mut ent.ui_image {
                    img.color = [0.35, 0.35, 0.35, 1.0];
                }
            }
            UiPreset::Dropdown => {
                if let Some(rt) = &mut ent.rect_transform {
                    rt.size_delta = [160.0, 30.0];
                }
                // Fondo gris oscuro; el caption (blanco) y la flecha se
                // distinguen sobre él. El caption sale de options.
                if let Some(img) = &mut ent.ui_image {
                    img.color = [0.35, 0.35, 0.35, 1.0];
                }
                if let Some(dd) = &mut ent.ui_dropdown {
                    dd.options = vec![
                        "Opción A".into(),
                        "Opción B".into(),
                        "Opción C".into(),
                    ];
                    dd.value = 0;
                }
                if let Some(txt) = &mut ent.ui_text {
                    txt.text = String::new();
                }
            }
        }
        id
    }

    /// Canvas ancestro de la entidad (ella misma o el ancestro más cercano
    /// con `canvas`), si lo hay. Sube por `parent` con límite de pasos.
    pub fn canvas_ancestro_de(&self, mut id: u64) -> Option<u64> {
        let mut pasos = self.entities.len() + 1;
        while pasos > 0 {
            pasos -= 1;
            let ent = self.get_entity(id)?;
            if ent.canvas.is_some() {
                return Some(id);
            }
            id = ent.parent?;
        }
        None
    }

    /// Canvas bajo el que debe nacer un elemento UI para `entidad` (H5):
    /// el ancestro Canvas si lo hay; si no, CREA un Canvas World hijo de
    /// la entidad y devuelve su id. Llamarlo dos veces devuelve el mismo
    /// canvas (la segunda vez lo encuentra como hijo directo de la
    /// entidad, o como ancestro si se llamó sobre un descendiente).
    /// None si la entidad no existe o el reparent falla.
    /// Defaults del Canvas World nacido (decisión H5; el preset Canvas es
    /// Overlay con escala 1 y rect 160x40, que en World serían 160x40 m):
    /// render_mode World, posición local [0.0, 0.0, 1.05], escala local
    /// [0.00625, 0.00625, 0.00625], rect size_delta [200.0, 100.0] (el
    /// resto del RectTransform queda como lo deja el preset).
    pub fn canvas_para_elemento_ui(&mut self, entidad: u64) -> Option<u64> {
        if let Some(canvas) = self.canvas_ancestro_de(entidad) {
            return Some(canvas);
        }
        self.get_entity(entidad)?;
        // Si la entidad ya tiene un Canvas hijo (p. ej. un World creado
        // por una llamada anterior), se reutiliza: no se duplica.
        let hijos = self
            .get_entity(entidad)
            .map(|e| e.children.clone())
            .unwrap_or_default();
        for hijo in hijos {
            if self.get_entity(hijo).is_some_and(|e| e.canvas.is_some()) {
                return Some(hijo);
            }
        }
        let id = self.create_ui_preset(UiPreset::Canvas, None);
        if let Some(ent) = self.get_entity_mut(id) {
            if let Some(canvas) = ent.canvas.as_mut() {
                canvas.render_mode = MODO_WORLD.into();
            }
            ent.transform.position = [0.0, 0.0, 1.05];
            ent.transform.scale = [0.00625, 0.00625, 0.00625];
            if let Some(rt) = ent.rect_transform.as_mut() {
                rt.size_delta = [200.0, 100.0];
            }
        }
        if self.reparent(id, Some(entidad)) {
            Some(id)
        } else {
            None
        }
    }

    pub fn delete_entity(&mut self, id: u64) -> bool {
        // Quitar de los hijos del padre si tenía
        let parent = self.get_entity(id).and_then(|e| e.parent);
        if let Some(pid) = parent {
            if let Some(p) = self.get_entity_mut(pid) {
                p.children.retain(|&c| c != id);
            }
        }
        // Desemparentar a sus hijos (moverlos al abuelo o raíz)
        let children = self.get_entity(id).map(|e| e.children.clone()).unwrap_or_default();
        for cid in children {
            if let Some(c) = self.get_entity_mut(cid) {
                c.parent = parent;
            }
            if let Some(pid) = parent {
                if let Some(p) = self.get_entity_mut(pid) {
                    p.children.push(cid);
                }
            }
        }

        self.remove_at_index(id)
    }

    /// Extrae una entidad del Vec manteniendo el índice id->posición.
    /// No toca vínculos de jerarquía: eso es cosa del llamador.
    fn remove_at_index(&mut self, id: u64) -> bool {
        // NOTA de orden: swap_remove reemplaza al borrado por el
        // último elemento del Vec. Único efecto observable: el orden
        // relativo de las entidades restantes en `entities` ya no se
        // preserva tras un borrado (antes sí, con Vec::remove). La
        // jerarquía (parent/children) no vive en el orden del Vec.
        if let Some(pos) = self.index_lookup(id) {
            self.entities.swap_remove(pos);
            let mut idx = self.id_index.borrow_mut();
            idx.remove(&id);
            // La entidad que estaba al final ahora ocupa `pos`
            // (salvo que `pos` fuera ya la última posición).
            if let Some(moved) = self.entities.get(pos) {
                let moved_id = moved.id;
                idx.insert(moved_id, pos);
            }
            true
        } else {
            false
        }
    }

    /// Borra una entidad y TODO su subárbol (hijos y descendientes),
    /// devolviendo los ids eliminados. Es la semántica de destrucción
    /// en tiempo de juego (como el Destroy de Unity sobre un
    /// GameObject): lo que cuelga de la entidad desaparece con ella,
    /// sin huérfanos. Difiere de [`delete_entity`], el borrado del
    /// editor, que reemparenta a los hijos al abuelo. La raíz se
    /// desvincula de la lista de hijos de su padre; los vínculos
    /// internos del subárbol mueren con sus entidades.
    pub fn delete_subtree(&mut self, id: u64) -> Vec<u64> {
        self.ensure_indice_hijos();
        // Desvincular de la lista del padre sin pasar por
        // `get_entity_mut`, que invalidaría el índice en cada baja
        // y devolvería el teardown a O(n²). Con la posición
        // indexada es `swap_remove` O(1) validado contra la lista
        // real; sin entrada para ese padre, el índice prueba que
        // no está listado (huérfano por puntero) y no se barre la
        // lista de hermanos. Listados duplicados o posición que
        // no valida: `retain` clásico, semántica exacta.
        if let Some(pid) = self.get_entity(id).and_then(|e| e.parent) {
            let mut desvinculado = false;
            let mut barrer = false;
            {
                let mut indice_ref = self.hijos_por_padre.borrow_mut();
                if let Some(indice) = &mut *indice_ref {
                    if indice.duplicados.contains(&id) {
                        barrer = true;
                    } else if let Some(&(padre_indexado, pos)) = indice.posicion.get(&id) {
                        if padre_indexado == pid {
                            if let Some(ppos) = self.index_lookup(pid) {
                                if let Some(p) = self.entities.get_mut(ppos) {
                                    if p.children.get(pos) == Some(&id) {
                                        p.children.swap_remove(pos);
                                        if let Some(&movido) = p.children.get(pos) {
                                            indice.posicion.insert(movido, (pid, pos));
                                        }
                                        desvinculado = true;
                                    } else {
                                        barrer = true;
                                    }
                                }
                            }
                        }
                        // Listado bajo otro padre: en este no está.
                    }
                    // Sin entrada: no listado en ningún padre.
                }
            }
            if barrer && !desvinculado {
                if let Some(ppos) = self.index_lookup(pid) {
                    if let Some(p) = self.entities.get_mut(ppos) {
                        p.children.retain(|&c| c != id);
                    }
                }
                // La posición indexada ya no describe las listas:
                // reconstruir en la próxima baja.
                self.invalidar_indice_hijos();
                self.ensure_indice_hijos();
            }
        }
        // Descendientes por `children` Y por puntero `parent`: si
        // ambas listas discrepan (escena importada/editada a mano),
        // seguir solo `children` dejaba hijos vivos con el padre
        // borrado. Los huérfanos salen del índice padre->hijos
        // (construido una vez, reutilizado entre bajas), no de un
        // barrido de `entities` por llamada: la baja queda acotada
        // al subárbol. También con id inexistente: los huérfanos
        // que apuntan a él se borran, como con el barrido anterior.
        let mut removed = Vec::new();
        let mut vistos: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut stack = vec![id];
        while let Some(curr) = stack.pop() {
            if !vistos.insert(curr) {
                continue;
            }
            {
                let indice = self.hijos_por_padre.borrow();
                if let Some(indice) = &*indice {
                    if let Some(hijos) = indice.por_padre.get(&curr) {
                        stack.extend(hijos.iter().copied());
                    }
                }
            }
            let Some(e) = self.get_entity(curr) else {
                continue;
            };
            stack.extend(e.children.iter().copied());
            if self.remove_at_index(curr) {
                removed.push(curr);
            }
        }
        // El índice queda como superconjunto válido: las entradas
        // de lo borrado apuntan a ids que ya no existen y el
        // recorrido los salta (`get_entity` None); solo se
        // actualiza la longitud registrada. Reutilizar un id
        // borrado exige sustitución completa o mutación por la API,
        // y ambas invalidan el índice.
        if let Some(indice) = &mut *self.hijos_por_padre.borrow_mut() {
            indice.len = self.entities.len();
        }
        removed
    }

    /// Consulta DontDestroyOnLoad caminando la cadena de padres con
    /// el índice id->posición: O(profundidad), sin construir un
    /// mapa de toda la escena por consulta (la purga de colas de
    /// layout al entrar en teardown la llama por raíz encolada y
    /// el mapa por llamada dejaba ese paso en O(raíces × entidades)).
    /// `None` si la entidad no existe.
    pub fn es_dont_destroy_on_load(&self, entity_id: u64) -> Option<bool> {
        let mut actual = self.get_entity(entity_id)?;
        let mut visitados: std::collections::HashSet<u64> = std::collections::HashSet::new();
        loop {
            if actual.dont_destroy_on_load {
                return Some(true);
            }
            if !visitados.insert(actual.id) {
                return Some(false);
            }
            match actual.parent.and_then(|padre| self.get_entity(padre)) {
                Some(padre) => actual = padre,
                None => return Some(false),
            }
        }
    }

    /// Comprueba si `candidate_ancestor` es antecesor de `descendant_id` para evitar ciclos
    pub fn is_descendant_of(&self, candidate_ancestor: u64, descendant_id: u64) -> bool {
        // Guarda anti-ciclo: una cadena de padres corrupta (escena
        // manipulada) no debe colgar el reparentado.
        let mut visitados = std::collections::HashSet::new();
        let mut curr = Some(candidate_ancestor);
        while let Some(id) = curr {
            if id == descendant_id {
                return true;
            }
            if !visitados.insert(id) {
                return false;
            }
            curr = self.get_entity(id).and_then(|e| e.parent);
        }
        false
    }

    /// Emparenta `child_id` bajo `new_parent_id` (o `None` para raíz)
    pub fn reparent(&mut self, child_id: u64, new_parent_id: Option<u64>) -> bool {
        // Sin hijo o sin padre nuevo no se toca nada: antes se escribía
        // `parent = Some(inexistente)` y la entidad quedaba con padre
        // fantasma (avisos «padre inexistente» en cada matriz de mundo,
        // 1.514 en la prueba .127 al emparentar a objetos ya destruidos).
        if self.get_entity(child_id).is_none() {
            return false;
        }
        if let Some(pid) = new_parent_id {
            if self.get_entity(pid).is_none() {
                return false;
            }
            if pid == child_id || self.is_descendant_of(pid, child_id) {
                return false; // Evita auto-emparentamiento o ciclos circulares
            }
        }

        // Quitar de los hijos del padre anterior si lo tenía
        let old_parent = self.get_entity(child_id).and_then(|e| e.parent);
        if let Some(old_pid) = old_parent {
            if let Some(old_p) = self.get_entity_mut(old_pid) {
                old_p.children.retain(|&c| c != child_id);
            }
        }

        // Agregar al nuevo padre si existe
        if let Some(new_pid) = new_parent_id {
            if let Some(new_p) = self.get_entity_mut(new_pid) {
                if !new_p.children.contains(&child_id) {
                    new_p.children.push(child_id);
                }
            }
        }

        // Actualizar el puntero parent del hijo
        if let Some(child) = self.get_entity_mut(child_id) {
            child.parent = new_parent_id;
            true
        } else {
            false
        }
    }

    // Duplica una entidad con todo su subárbol: ids nuevos,
    // `parent`/`children` remapeados dentro de la copia y la raíz
    // copia como hermana de la original (mismo padre, registrada
    // en su lista de hijos). Devuelve el id de la raíz copia.

/// Remapea las referencias locales (`{"$ref": {"entity": id}}`) de los
/// campos serializados de los scripts de una entidad clonada: sin esto
/// un clon de prefab seguía apuntando a las entidades del asset (ids
/// locales del prefab) y sus campos de componente quedaban en null.
pub fn remapear_referencias_clon(ent: &mut EntityData, mapa: &std::collections::HashMap<u64, u64>) {
    fn remapear(valor: &mut serde_json::Value, mapa: &std::collections::HashMap<u64, u64>) {
        match valor {
            serde_json::Value::Array(items) => {
                for item in items {
                    remapear(item, mapa);
                }
            }
            serde_json::Value::Object(obj) => {
                if let Some(referencia) = obj.get_mut("$ref").and_then(|r| r.as_object_mut()) {
                    if let Some(vieja) = referencia.get("entity").and_then(|e| e.as_u64()) {
                        if let Some(nueva) = mapa.get(&vieja) {
                            referencia.insert(
                                "entity".to_string(),
                                serde_json::json!(nueva),
                            );
                        }
                    }
                    return;
                }
                for v in obj.values_mut() {
                    remapear(v, mapa);
                }
            }
            _ => {}
        }
    }
    if let Some(sd) = ent.script_data.as_mut() {
        for v in sd.campos.values_mut() {
            remapear(v, mapa);
        }
    }
    for sd in ent.scripts.iter_mut() {
        for v in sd.campos.values_mut() {
            remapear(v, mapa);
        }
    }
    let remapear_id = |id: &mut Option<u64>| {
        if let Some(viejo) = *id {
            if let Some(nuevo) = mapa.get(&viejo) { *id = Some(*nuevo); }
        }
    };
    if let Some(canvas) = ent.canvas.as_mut() { remapear_id(&mut canvas.camera); }
    if let Some(joint) = ent.joint.as_mut() { remapear_id(&mut joint.connected_entity); }
    if let Some(toggle) = ent.ui_toggle.as_mut() { remapear_id(&mut toggle.group); }
    if let Some(scroll) = ent.ui_scroll_rect.as_mut() {
        remapear_id(&mut scroll.content);
        remapear_id(&mut scroll.horizontal_scrollbar);
        remapear_id(&mut scroll.vertical_scrollbar);
    }
    derivar_ui_desde_scripts(ent, &|_| None);
}

    pub fn duplicate_entity(&mut self, id: u64) -> Option<u64> {
        // Recorrido del subárbol, la raíz primero.
        let mut orden: Vec<u64> = Vec::new();
        // Cada entidad del subárbol se duplica UNA vez: un hijo
        // repetido en `children` o un ciclo corrupto duplicaba
        // entidades con la misma identidad autorada (o no terminaba).
        let mut visitados = std::collections::HashSet::new();
        let mut pila = vec![id];
        while let Some(actual) = pila.pop() {
            if !visitados.insert(actual) {
                continue;
            }
            let Some(ent) = self.get_entity(actual) else {
                continue;
            };
            orden.push(actual);
            for hijo in ent.children.iter().rev() {
                pila.push(*hijo);
            }
        }
        if orden.is_empty() {
            return None;
        }
        let padre_raiz = self.get_entity(id).and_then(|e| e.parent);

        // Mapa de ids viejos a nuevos, en el orden del recorrido.
        let mut mapa: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        for viejo in &orden {
            let nuevo = self.next_entity_id;
            self.next_entity_id += 1;
            mapa.insert(*viejo, nuevo);
        }

        // Clonar con los punteros remapeados y empujar manteniendo
        // el índice de ids sincronizado, como hace create_entity.
        let clones: Vec<EntityData> = orden
            .iter()
            .filter_map(|viejo| {
                let mut copia = self.get_entity(*viejo)?.clone();
                copia.id = *mapa.get(viejo)?;
                copia.parent = if *viejo == id {
                    padre_raiz
                } else {
                    copia.parent.and_then(|p| mapa.get(&p).copied())
                };
                copia.children = copia
                    .children
                    .iter()
                    .filter_map(|h| mapa.get(h).copied())
                    .collect();
                Self::remapear_referencias_clon(&mut copia, &mapa);
                Some(copia)
            })
            .collect();
        let raiz_nueva = *mapa.get(&id)?;
        for copia in clones {
            let pos = self.entities.len();
            let cid = copia.id;
            self.entities.push(copia);
            self.id_index.borrow_mut().insert(cid, pos);
        }
        if let Some(pid) = padre_raiz {
            if let Some(p) = self.get_entity_mut(pid) {
                if !p.children.contains(&raiz_nueva) {
                    p.children.push(raiz_nueva);
                }
            }
        }
        Some(raiz_nueva)
    }

    /// Mueve una entidad hacia arriba en el orden visual de la jerarquía
    pub fn move_entity_up(&mut self, id: u64) -> bool {
        let parent = self.get_entity(id).and_then(|e| e.parent);
        if let Some(pid) = parent {
            if let Some(p) = self.get_entity_mut(pid) {
                if let Some(idx) = p.children.iter().position(|&c| c == id) {
                    if idx > 0 {
                        p.children.swap(idx, idx - 1);
                        return true;
                    }
                }
            }
        } else {
            // Entidad raíz: mover dentro del vector principal entities
            if let Some(idx) = self.entities.iter().position(|e| e.id == id) {
                if idx > 0 {
                    self.entities.swap(idx, idx - 1);
                    return true;
                }
            }
        }
        false
    }

    /// Mueve una entidad hacia abajo en el orden visual de la jerarquía
    pub fn move_entity_down(&mut self, id: u64) -> bool {
        let parent = self.get_entity(id).and_then(|e| e.parent);
        if let Some(pid) = parent {
            if let Some(p) = self.get_entity_mut(pid) {
                if let Some(idx) = p.children.iter().position(|&c| c == id) {
                    if idx + 1 < p.children.len() {
                        p.children.swap(idx, idx + 1);
                        return true;
                    }
                }
            }
        } else {
            // Entidad raíz: mover dentro del vector principal entities
            if let Some(idx) = self.entities.iter().position(|e| e.id == id) {
                if idx + 1 < self.entities.len() {
                    self.entities.swap(idx, idx + 1);
                    return true;
                }
            }
        }
        false
    }

    /// Inserta una entidad inmediatamente antes o después de otra (Drag & Drop en la jerarquía)
    pub fn insert_relative(&mut self, source_id: u64, target_id: u64, before: bool) -> bool {
        if source_id == target_id {
            return false;
        }
        // Prevenir ciclos: target_id no puede ser descendiente de source_id
        if self.is_descendant_of(target_id, source_id) {
            return false;
        }

        let target_parent = self.get_entity(target_id).and_then(|e| e.parent);
        let source_parent = self.get_entity(source_id).and_then(|e| e.parent);

        // Si los padres difieren, desenlazar de su padre anterior
        if source_parent != target_parent {
            if let Some(old_pid) = source_parent {
                if let Some(old_p) = self.get_entity_mut(old_pid) {
                    old_p.children.retain(|&c| c != source_id);
                }
            }
            if let Some(s) = self.get_entity_mut(source_id) {
                s.parent = target_parent;
            }
        }

        if let Some(pid) = target_parent {
            // Reordenar dentro de la lista de hijos del padre
            if let Some(p) = self.get_entity_mut(pid) {
                p.children.retain(|&c| c != source_id);
                if let Some(t_idx) = p.children.iter().position(|&c| c == target_id) {
                    let insert_idx = if before { t_idx } else { t_idx + 1 };
                    let clamped = insert_idx.min(p.children.len());
                    p.children.insert(clamped, source_id);
                    return true;
                } else {
                    p.children.push(source_id);
                    return true;
                }
            }
        } else {
            // Ambas son entidades raíz en self.entities
            if let Some(s_idx) = self.entities.iter().position(|e| e.id == source_id) {
                let ent = self.entities.remove(s_idx);
                if let Some(t_idx) = self.entities.iter().position(|e| e.id == target_id) {
                    let insert_idx = if before { t_idx } else { t_idx + 1 };
                    let clamped = insert_idx.min(self.entities.len());
                    self.entities.insert(clamped, ent);
                    return true;
                } else {
                    self.entities.push(ent);
                    return true;
                }
            }
        }
        false
    }

    /// Agrupa una o más entidades bajo un nuevo GameObject padre
    pub fn group_entities(&mut self, entity_ids: &[u64], group_name: &str) -> u64 {
        let group_id = self.create_entity(group_name.into(), vec!["Transform".into()]);
        for &eid in entity_ids {
            self.reparent(eid, Some(group_id));
        }
        group_id
    }

    /// Retorna la posición acumulada en espacio de mundo recorriendo la jerarquía.
    ///
    /// Composición real: `world = parent_world * local`, de modo que la rotación
    /// y la escala de los ancestros afectan al hijo. Véase
    /// [`SceneState::compute_world_matrices`] para la explicación del defecto que
    /// esta función tuvo (sumaba componentes ignorando rotación y escala).
    ///
    /// Los ciclos no pueden existir (`reparent` los rechaza), pero el recorrido
    /// lleva un tope de profundidad como red de seguridad para que una escena
    /// manipulada a mano nunca pueda colgar el motor.
    pub fn get_world_position(&self, id: u64) -> [f32; 3] {
        let m = self.compute_world_matrix(id);
        crate::math::mat4_translation(m)
    }

    /// Matriz de mundo de una entidad, componiendo la cadena de ancestros.
    ///
    /// Cacula la cadena raíz->hoja y compone de arriba abajo, que es el orden
    /// correcto: `T_world = T_root * ... * T_parent * T_local`.
    pub fn compute_world_matrix(&self, id: u64) -> [f32; 16] {
        // 1) Recolectar la cadena de ancestros, de la entidad hacia la raíz.
        let mut chain: Vec<&EntityData> = Vec::new();
        let mut curr = Some(id);
        let mut guard = 0;

        while let Some(eid) = curr {
            guard += 1;
            if guard > MAX_HIERARCHY_DEPTH {
                log::warn!(
                    "Jerarquía de más de {MAX_HIERARCHY_DEPTH} niveles en la entidad {id}; \
                     se trunca la composición de la matriz de mundo."
                );
                break;
            }
            match self.get_entity(eid) {
                Some(ent) => {
                    chain.push(ent);
                    curr = ent.parent;
                }
                None => {
                    // Padre inexistente: se trata como raíz para que la entidad
                    // siga siendo visible en lugar de desaparecer.
                    log::warn!("Entidad {id} referencia a un padre inexistente; se trata como raíz.");
                    break;
                }
            }
        }

        // 2) Componer desde la raíz (último de la cadena) hasta la entidad.
        let mut world = crate::math::mat4_identity();
        for ent in chain.iter().rev() {
            // Se compone con el cuaternión autoritativo, no con la vista Euler:
            // así una orientación acumulada por física o scripting se respeta
            // exactamente y no salta en gimbal lock.
            let local = crate::math::mat4_from_trs_quat(
                ent.transform.position,
                ent.transform.rotation_quat(),
                ent.transform.scale,
            );
            world = crate::math::mat4_mul(world, local);
        }

        world
    }

    /// Escribe una transformación en **espacio de mundo** sobre una entidad,
    /// convirtiéndola al transform LOCAL que la escena almacena.
    ///
    /// Es la ruta obligatoria para todo lo que produce resultados en mundo:
    /// el solucionador de Rapier3D y cualquier futura cinemática o IK. Escribir
    /// la posición de mundo directamente en `transform.position` corrompe a
    /// cualquier entidad con padre, porque esa componente es local.
    ///
    /// Devuelve `false` si la entidad no existe.
    pub fn set_world_transform(
        &mut self,
        id: u64,
        world_pos: [f32; 3],
        world_rot_quat: [f32; 4],
    ) -> bool {
        let parent_world = match self.get_entity(id).and_then(|e| e.parent) {
            Some(pid) => self.compute_world_matrix(pid),
            None => crate::math::mat4_identity(),
        };

        // local = parent^-1 * world  (sólo para la posición).
        let local_pos = match crate::math::mat4_inverse_affine(parent_world) {
            Some(inv) => crate::math::mat4_transform_point(inv, world_pos),
            None => {
                // Padre con escala cero en algún eje: no existe inversa. La
                // posición de mundo es la única información válida que se puede
                // conservar sin inventar valores.
                log::warn!(
                    "No se pudo convertir a local la entidad {id}: su padre tiene escala degenerada."
                );
                world_pos
            }
        };

        // local_rot = conj(parent_rot) * world_rot
        let parent_rot = crate::math::mat4_to_quat(parent_world);
        let parent_inv = [-parent_rot[0], -parent_rot[1], -parent_rot[2], parent_rot[3]];
        let local_rot = crate::math::quat_normalize(crate::math::quat_mul(parent_inv, world_rot_quat));

        if let Some(ent) = self.get_entity_mut(id) {
            ent.transform.position = local_pos;
            // El cuaternión local es la verdad; el Euler se deriva para el
            // Inspector. Guardar sólo el Euler descartaba precisión en cada
            // tick de física.
            ent.transform.set_rotation_quat(local_rot);
            true
        } else {
            false
        }
    }

    /// Matrices de mundo de **todas** las entidades, calculadas en una sola
    /// pasada topológica (padres antes que hijos).
    ///
    /// Es la ruta que debe usar el renderizado por frame: resolver cada entidad
    /// por separado con [`SceneState::compute_world_matrix`] es correcto pero
    /// cuesta `O(n * profundidad)`, mientras que esto es `O(n)`.
    ///
    /// Entidades cuyo padre no existe en la escena se tratan como raíces.
    pub fn compute_world_matrices(&self) -> std::collections::HashMap<u64, [f32; 16]> {
        let inicio = std::time::Instant::now();
        let mut store = self.transform_store.borrow_mut();
        if store.structure_differs(self) {
            store.rebuild(self);
        } else {
            store.refresh_locals(self);
        }
        let hechas = store.compute_world();
        let mapa = store.world_map();
        crate::transform_stats::record_pass(
            store.len() as u32,
            hechas as u32,
            store.max_depth,
            inicio.elapsed().as_micros() as u64,
        );
        mapa
    }
    /// IDs activos en jerarquía (Unity `activeInHierarchy`): la
    /// entidad y todos sus ancestros con `active` (activeSelf). Un
    /// padre inactivo oculta a todo su subárbol aunque los hijos
    /// sigan activos en sí mismos — p. ej. las armas no seleccionadas
    /// de un inventario, cuyos brazos comparten posición con la
    /// seleccionada y tapaban la primera persona al dibujarse.
    pub fn active_in_hierarchy_set(&self) -> std::collections::HashSet<u64> {
        let por_id: std::collections::HashMap<u64, &EntityData> =
            self.entities.iter().map(|e| (e.id, e)).collect();
        let mut memo: std::collections::HashMap<u64, bool> = std::collections::HashMap::new();
        fn activo(
            id: u64,
            por_id: &std::collections::HashMap<u64, &EntityData>,
            memo: &mut std::collections::HashMap<u64, bool>,
            profundidad: usize,
        ) -> bool {
            if let Some(v) = memo.get(&id) {
                return *v;
            }
            if profundidad > 512 {
                return false;
            }
            let Some(ent) = por_id.get(&id) else {
                return false;
            };
            let v = ent.active
                && ent
                    .parent
                    .map(|p| activo(p, por_id, memo, profundidad + 1))
                    .unwrap_or(true);
            memo.insert(id, v);
            v
        }
        self.entities
            .iter()
            .filter(|e| activo(e.id, &por_id, &mut memo, 0))
            .map(|e| e.id)
            .collect()
    }

    pub fn get_entity(&self, id: u64) -> Option<&EntityData> {
        let pos = self.index_lookup(id)?;
        self.entities.get(pos)
    }

    pub fn get_entity_mut(&mut self, id: u64) -> Option<&mut EntityData> {
        // Cualquier mutación por esta vía puede tocar `parent`:
        // el índice padre->hijos se reconstruye en la próxima baja.
        self.invalidar_indice_hijos();
        let pos = self.index_lookup(id)?;
        self.entities.get_mut(pos)
    }

    pub fn modify_transform(
        &mut self,
        id: u64,
        position: Option<[f32; 3]>,
        rotation: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
    ) -> bool {
        if let Some(entity) = self.get_entity_mut(id) {
            if let Some(pos) = position {
                entity.transform.position = pos;
            }
            if let Some(rot) = rotation {
                entity.transform.set_rotation_euler(rot);
            }
            if let Some(s) = scale {
                entity.transform.scale = s;
            }
            true
        } else {
            false
        }
    }

    pub fn modify_material(&mut self, id: u64, color: [f32; 3], wireframe: Option<bool>) -> bool {
        if let Some(entity) = self.get_entity_mut(id) {
            if let Some(ref mut mesh) = entity.mesh {
                mesh.color = color;
                if let Some(wf) = wireframe {
                    mesh.wireframe = wf;
                }
            } else {
                entity.mesh = Some(MeshData {
                    color,
                    wireframe: wireframe.unwrap_or(false),
                    shader: "triangle.vert.spv".into(),
                    model: String::new(),
                    object: String::new(),
                    material: String::new(),
                    materials: None,
                    shader_properties: Default::default(),
                    lightmap: None,
                });
            }
            true
        } else {
            false
        }
    }

    pub fn modify_script(&mut self, id: u64, script_name: Option<String>) -> bool {
        if let Some(entity) = self.get_entity_mut(id) {
            match script_name {
                Some(nombre) => {
                    let mut todos = entity.all_scripts();
                    if let Some(primero) = todos.first_mut() {
                        primero.class_name = nombre;
                    } else {
                        todos.push(ScriptComponentData {
                            class_name: nombre,
                            ..ScriptComponentData::default()
                        });
                    }
                    entity.set_scripts(todos);
                }
                None => entity.set_scripts(Vec::new()),
            }
            true
        } else {
            false
        }
    }

    /// Fija todos los scripts de la entidad (multi-script, MCP).
    pub fn set_entity_scripts(&mut self, id: u64, clases: Vec<String>) -> bool {
        if let Some(entity) = self.get_entity_mut(id) {
            entity.set_scripts(
                clases
                    .into_iter()
                    .map(|c| ScriptComponentData {
                        class_name: c,
                        ..ScriptComponentData::default()
                    })
                    .collect(),
            );
            true
        } else {
            false
        }
    }

    pub fn update_viewport_snapshot(&mut self, png_bytes: Vec<u8>) {
        self.viewport_snapshot_png = Some(png_bytes);
    }

    /// Cámara principal activa según la regla canónica: primero la
    /// primera activa con cámara y tag `MainCamera` (la regla de
    /// `Camera.main` en Unity); si ninguna lo lleva, la primera
    /// activa marcada `is_main` (marca propia del editor); si
    /// tampoco, la primera activa con cámara, para no dejar la
    /// vista sin cámara. `None` si no hay ninguna activa con cámara.
    fn camara_principal_activa(entities: &[EntityData]) -> Option<&EntityData> {
        // Unity: Camera.main solo ve cámaras activas EN JERARQUÍA
        // (activeInHierarchy). Con activeSelf, la PlayerCameraSpring
        // de un personaje aparcado bajo un padre inactivo ganaba a la
        // del personaje spawneado y la vista de juego quedaba fija en
        // ese personaje fantasma (medido NeoFPS 2026-12-19).
        let por_id: std::collections::HashMap<u64, &EntityData> =
            entities.iter().map(|e| (e.id, e)).collect();
        let activa_jerarquia = |e: &EntityData| {
            let mut cur = Some(e);
            let mut profundidad = 0;
            while let Some(ent) = cur {
                if !ent.active {
                    return false;
                }
                profundidad += 1;
                if profundidad > 512 {
                    return false;
                }
                cur = ent.parent.and_then(|p| por_id.get(&p).copied());
            }
            true
        };
        // Unity renderiza TODAS las cámaras activas por `depth`
        // ascendente; la imagen final es la de mayor depth que
        // limpia color. Con una sola vista, dentro de cada grupo
        // (tag MainCamera, is_main, resto) gana la de mayor depth:
        // la SceneCamera de fondo de NeoFPS (tag MainCamera,
        // depth -10) no debe tapar la PlayerCamera spawneada
        // (también MainCamera, depth 0), como pasaba en
        // FiringRange (retest Lu .122: cámara de escena sin FPS).
        let mejor = |pred: &dyn Fn(&EntityData) -> bool| {
            entities
                .iter()
                .filter(|e| activa_jerarquia(e) && e.camera.is_some() && pred(e))
                .fold(None, |mejor: Option<&EntityData>, e| match mejor {
                    Some(m)
                        if m.camera.as_ref().unwrap().depth
                            >= e.camera.as_ref().unwrap().depth =>
                    {
                        Some(m)
                    }
                    _ => Some(e),
                })
        };
        mejor(&|e: &EntityData| e.tag == TAG_CAMARA_PRINCIPAL)
            .or_else(|| mejor(&|e: &EntityData| e.camera.as_ref().is_some_and(|c| c.is_main)))
            .or_else(|| mejor(&|_: &EntityData| true))
    }

    /// Retorna la cámara activa que elige la regla canónica
    /// (tag MainCamera > is_main > primera activa con cámara).
    pub fn active_camera(&self) -> Option<&EntityData> {
        Self::camara_principal_activa(&self.entities)
    }

    /// Cámara de la vista (V7, P2b): la regla canónica que comparten
    /// la app (el resolver del canvas) y el editor (el aviso de
    /// fallback del Inspector). `selected_id` es la cámara elegida
    /// en la GameView del editor (None en standalone); si apunta a
    /// una entidad ACTIVA con cámara, esa es la cámara de la vista;
    /// si no, la cámara principal activa según la regla canónica
    /// (tag MainCamera > is_main > primera activa con cámara).
    /// Devuelve el id;
    /// None si no hay ninguna cámara válida. La cámara hardcodeada
    /// de fallback del standalone NO es una entidad: no cuenta.
    pub fn camara_de_la_vista(entities: &[EntityData], selected_id: Option<u64>) -> Option<u64> {
        // La seleccionada solo vale activa EN JERARQUÍA (Unity
        // activeInHierarchy): una cámara aparcada bajo un padre
        // inactivo no puede ganar la vista de juego.
        let por_id: std::collections::HashMap<u64, &EntityData> =
            entities.iter().map(|e| (e.id, e)).collect();
        let activa_jerarquia = |e: &EntityData| {
            let mut cur = Some(e);
            let mut profundidad = 0;
            while let Some(ent) = cur {
                if !ent.active {
                    return false;
                }
                profundidad += 1;
                if profundidad > 512 {
                    return false;
                }
                cur = ent.parent.and_then(|p| por_id.get(&p).copied());
            }
            true
        };
        selected_id
            .and_then(|cid| {
                entities
                    .iter()
                    .find(|e| e.id == cid && activa_jerarquia(e) && e.camera.is_some())
                    .map(|e| e.id)
            })
            .or_else(|| Self::camara_principal_activa(entities).map(|e| e.id))
    }

    /// Retorna la luz DIRECCIONAL activa de la escena: es la única
    /// que alimenta el término de sol (dirección, color y sombra CSM
    /// del frame). Antes devolvía la primera luz activa de cualquier
    /// tipo, así que en una escena sin direccional un Spot o un Point
    /// se promovía a sol y alumbraba todo como luz paralela, sin que
    /// su rango ni sus ángulos tuvieran efecto (defecto de campo del
    /// 2026-12-08, verificado por Análisis). Sin direccional, el
    /// término de sol queda a cero.
    pub fn main_light(&self) -> Option<&EntityData> {
        self.entities.iter().find(|e| {
            e.active
                && e.light
                    .as_ref()
                    .is_some_and(|l| l.light_type == "Directional")
        })
    }

    /// Guarda el estado de la escena en un archivo JSON en disco.
    ///
    /// Auditoría C9 (mitigación ante la ausencia de undo/redo): si el
    /// archivo ya existe, su contenido anterior se copia primero a
    /// `<escena>.snapshots/<nombre>-<millis>.json`, conservando las
    /// 10 instantáneas más recientes por escena.
    pub fn save_to_json(&self, path: &str) -> std::io::Result<()> {
        let json = serializar_escena(self.ui_schema_version, &self.entities)
            .map_err(std::io::Error::other)?;
        if let Some(parent) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(parent)?;
        }
        snapshot_previous_version(path);
        std::fs::write(path, json)
    }

    /// Sustituye por completo el conjunto de entidades de la escena.
    ///
    /// ITERACIÓN 5 — es el **único** punto donde el mundo se reemplaza de golpe.
    /// Tanto `load_from_json` como el `SceneManager` pasan por aquí, de modo que
    /// la invariante de `next_entity_id` (siempre mayor que cualquier id vivo,
    /// para que una entidad nueva no colisione con una cargada de disco) se
    /// mantiene en un solo sitio y no puede divergir entre ambos caminos.
    /// Ajustes de niebla de la escena (Fase 2): el FogData de la primera
    /// entidad que lo lleve, si alguna.
    pub fn fog_settings(&self) -> Option<FogData> {
        self.entities.iter().find_map(|e| e.fog)
    }

    /// Ambiente efectivo de la escena (G1): ver `resolve_ambient`.
    pub fn ambient_settings(&self) -> ResolvedAmbient {
        resolve_ambient(&self.entities)
    }

    /// Nombre de la entidad que aporta el ambiente efectivo (la
    /// primera activa con el componente), si alguna lo declara.
    pub fn ambient_carrier_name(&self) -> Option<String> {
        self.entities
            .iter()
            .find(|e| e.active && e.ambient.is_some())
            .map(|e| e.name.clone())
    }

    /// Caja de sombra efectiva de la escena (Sombras): ver `resolve_shadow`.
    pub fn shadow_settings(&self) -> ResolvedShadow {
        resolve_shadow(&self.entities)
    }

    /// Nombre de la entidad que aporta la caja de sombra efectiva (la
    /// primera activa con el componente), si alguna lo declara.
    pub fn shadow_carrier_name(&self) -> Option<String> {
        self.entities.iter().find(|e| e.active && e.shadow.is_some()).map(|e| e.name.clone())
    }

    /// Post efectivo de la escena (G2): ver `resolve_post`.
    pub fn post_settings(&self) -> ResolvedPost {
        resolve_post(&self.entities)
    }

    /// Nombre de la entidad que aporta el post efectivo (la primera
    /// activa con el componente), si alguna lo declara.
    pub fn post_carrier_name(&self) -> Option<String> {
        self.entities
            .iter()
            .find(|e| e.active && e.post.is_some())
            .map(|e| e.name.clone())
    }



/// Reparación de escenas importadas antes de guardar `m_Mesh` del
/// MeshCollider: si el collider de malla no trae referencia propia ni
/// malla renderizada en la entidad, hereda la del ancestro más cercano
/// con malla (patrón Unity PhysicsRough/PhysicsDetail bajo el objeto
/// renderizado). Sin esto caía a caja 0.5 y el suelo no existía.
pub fn reparar_mesh_collider_legado(entities: &mut [EntityData]) {
    use std::collections::HashMap;
    let malla_por_id: HashMap<u64, (String, String)> = entities
        .iter()
        .filter_map(|e| {
            e.mesh
                .as_ref()
                .filter(|m| !m.model.is_empty())
                .map(|m| (e.id, (m.model.clone(), m.object.clone())))
        })
        .collect();
    let padre_por_id: HashMap<u64, Option<u64>> =
        entities.iter().map(|e| (e.id, e.parent)).collect();
    for e in entities.iter_mut() {
        let Some(p) = e.physics.as_mut() else { continue };
        if matches!(p.mesh_collider, MeshColliderMode::None)
            || !p.mesh_collider_model.is_empty()
            || e.mesh.as_ref().is_some_and(|m| !m.model.is_empty())
        {
            continue;
        }
        let mut actual = e.parent;
        for _ in 0..64 {
            let Some(id) = actual else { break };
            if let Some((modelo, objeto)) = malla_por_id.get(&id) {
                p.mesh_collider_model = modelo.clone();
                p.mesh_collider_object = objeto.clone();
                break;
            }
            actual = padre_por_id.get(&id).copied().flatten();
        }
    }
}

    /// Sube la generación del mundo y devuelve la nueva. Para las
    /// vías que sustituyen el mundo sin pasar por `replace_entities`
    /// (p. ej. mutación directa de `entities`): sin el bump, las
    /// instancias de script viejas parecerían de la escena nueva si
    /// coinciden entity_id+clase+ocurrencia.
    pub fn bump_generation(&mut self) -> u64 {
        // Sobre el contador del proceso, no sobre `self.generation`:
        // una foto restaurada trae la generación de cuando se clonó
        // y sumarle 1 retrocedía por debajo de la vigente.
        self.generation = reservar_generacion_proceso();
        self.generation
    }

    pub fn replace_entities(&mut self, entities: Vec<EntityData>) {
        let generacion = reservar_generacion_proceso();
        self.replace_entities_con_generacion(entities, generacion);
    }

    /// Como `replace_entities` pero con una generación ya reservada
    /// del proceso: el pipeline de carga la reserva ANTES del
    /// teardown (la purga en C# necesita la generación nueva con la
    /// escena vieja aún viva) y confirma la sustitución con ella.
    pub fn replace_entities_con_generacion(
        &mut self,
        mut entities: Vec<EntityData>,
        generacion: u64,
    ) {
        // La sustitución completa estrena generación: todo lo sellado
        // con la anterior es obsoleto salvo supervivientes
        // DontDestroyOnLoad, que el llamante re-sella.
        self.generation = generacion;
        // Único punto de sustitución del mundo (carga, importador
        // directo, MCP): la coherencia tag/is_main se repara aquí.
        sincronizar_marca_camara_principal(&mut entities);
        // UI importada de Unity: derivar los datos nativos del Canvas
        // desde los campos uGUI (sin resolutor de sprites aquí; la app
        // puede rellenar rutas con su mapa de guids después).
        for e in &mut entities {
            derivar_ui_desde_scripts(e, &|_| None);
        }
        Self::reparar_mesh_collider_legado(&mut entities);
        self.entities = entities;
        self.invalidar_indice_hijos();
        self.next_entity_id = self.entities.iter().map(|e| e.id).max().unwrap_or(0) + 1;

        // Registro de LightProbes (PS-5): el mundo se sustituye de
        // golpe y el registro pasa a ser el de la escena entrante. El
        // formato de escena no tiene sección de probes
        // (`parsear_escena` no extrae ninguno), así que la escena
        // entrante aporta el conjunto vacío: el registro queda vacío
        // tras cualquier carga, de forma observable, no silenciosa.
        crate::probes::register_scene_probes(Vec::new());
    }

    /// Carga entidades desde un archivo JSON reemplazando la escena actual
    pub fn load_from_json(&mut self, path: &str) -> std::io::Result<()> {
        let json = std::fs::read_to_string(path)?;
        let (version, entities) =
            parsear_escena(&json).map_err(std::io::Error::other)?;
        self.ui_schema_version = version;
        self.replace_entities(entities);
        Ok(())
    }

    /// Instancia un Prefab dentro de la escena, reasignando IDs únicos y emparentando correctamente.
    pub fn instantiate_prefab(
        &mut self,
        prefab: &crate::prefab::Prefab,
        parent_id: Option<u64>,
        world_pos: Option<[f32; 3]>,
        fuente: Option<&str>,
    ) -> u64 {
        use std::collections::HashMap;
        let mut id_map: HashMap<u64, u64> = HashMap::new();

        let new_root_id = self.next_entity_id;
        self.next_entity_id += 1;
        id_map.insert(prefab.root_entity.id, new_root_id);

        for desc in &prefab.descendant_entities {
            // Id repetido en el asset (o igual al de la raíz): la
            // primera aparición manda; sin esto el mapa se pisaba y
            // dos entidades vivas compartían identidad de origen.
            if id_map.contains_key(&desc.id) {
                continue;
            }
            let new_id = self.next_entity_id;
            self.next_entity_id += 1;
            id_map.insert(desc.id, new_id);
        }

        // Padre pedido pero inexistente: la instancia nace raíz, nunca
        // con un padre fantasma.
        let parent_id = parent_id.filter(|pid| self.get_entity(*pid).is_some());
        let mut root_clone = prefab.root_entity.clone();
        root_clone.id = new_root_id;
        root_clone.parent = parent_id;
        if let Some(pos) = world_pos {
            root_clone.transform.position = pos;
        }
        root_clone.children = root_clone
            .children
            .iter()
            .filter_map(|cid| id_map.get(cid).copied())
            .collect();
        // Vínculo vivo: la raíz guarda fuente y huella; todos los clones, su id en el prefab.
        let vinculo = fuente.is_some();
        root_clone.prefab_source = fuente.map(str::to_owned);
        root_clone.prefab_hash = fuente.map(|_| prefab.huella());
        root_clone.prefab_local_id = vinculo.then_some(prefab.root_entity.id);
        root_clone.prefab_overrides = None;

        // Si se emparentó a un padre existente, añadir el nuevo id a sus hijos
        if let Some(pid) = parent_id {
            if let Some(p) = self.get_entity_mut(pid) {
                if !p.children.contains(&new_root_id) {
                    p.children.push(new_root_id);
                }
            }
        }

        // Prefab viejo con tag MainCamera sin is_main: el clon entra
        // ya coherente en la escena.
        Self::remapear_referencias_clon(&mut root_clone, &id_map);
        derivar_ui_desde_scripts(&mut root_clone, &|_| None);
        sincronizar_marca_camara_principal(std::slice::from_mut(&mut root_clone));
        self.entities.push(root_clone);

        // Ids del asset que cuelgan de una raíz anidada (sin contar la
        // propia raíz anidada): conservan el `prefab_local_id` que traen
        // del asset, que es su id en el asset interior.
        let mut dentro_de_anidada: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for desc in &prefab.descendant_entities {
            if desc.prefab_source.is_some() {
                let sub = crate::prefab::recorrer_subarbol(
                    std::iter::once(&prefab.root_entity).chain(&prefab.descendant_entities),
                    desc.id,
                );
                for n in sub.iter().skip(1) {
                    dentro_de_anidada.insert(n.e.id);
                }
            }
        }

        let mut descendientes_emitidos = std::collections::HashSet::new();
        for desc in &prefab.descendant_entities {
            if !descendientes_emitidos.insert(desc.id) {
                continue;
            }
            let mut desc_clone = desc.clone();
            let new_id = id_map[&desc.id];
            desc_clone.id = new_id;
            desc_clone.parent = desc.parent.and_then(|old_pid| id_map.get(&old_pid).copied());
            if desc.prefab_source.is_some() {
                // Raíz anidada: conserva SU vínculo (fuente y huella de su
                // asset, que trae el clon). Si esta instancia va vinculada,
                // su local_id es su hueco en el asset exterior; si no, se
                // queda con el que trae del asset (su id en el interior).
                if vinculo {
                    desc_clone.prefab_local_id = Some(desc.id);
                }
                desc_clone.prefab_overrides = None;
            } else if dentro_de_anidada.contains(&desc.id) {
                // Miembro de una instancia anidada: su local_id es su id
                // en el asset interior y viene ya en el clon.
                desc_clone.prefab_source = None;
                desc_clone.prefab_hash = None;
            } else {
                desc_clone.prefab_source = None;
                desc_clone.prefab_hash = None;
                desc_clone.prefab_local_id = vinculo.then_some(desc.id);
            }
            desc_clone.children = desc_clone
                .children
                .iter()
                .filter_map(|cid| id_map.get(cid).copied())
                .collect();
            Self::remapear_referencias_clon(&mut desc_clone, &id_map);
            derivar_ui_desde_scripts(&mut desc_clone, &|_| None);
            sincronizar_marca_camara_principal(std::slice::from_mut(&mut desc_clone));
            self.entities.push(desc_clone);
        }
        Self::reparar_mesh_collider_legado(&mut self.entities);

        new_root_id
    }

    /// Prefabs vivos (Fase A): sincroniza cada instancia vinculada con su asset.
    ///
    /// Por cada raíz con `prefab_source`: si el asset no se resuelve, o si la
    /// instancia se editó en la escena (su huella difiere de `prefab_hash`), no
    /// se toca y se devuelve un aviso. Si la instancia está intacta y el asset
    /// cambió, se re-expande conservando los ids de escena y, en la raíz, el
    /// transform y el padre externo.
    pub fn refrescar_instancias_prefab(
        &mut self,
        resolver: &dyn Fn(&str) -> Option<crate::prefab::Prefab>,
    ) -> Vec<String> {
        let raices: Vec<(u64, String, Option<String>)> = self
            .entities
            .iter()
            .filter_map(|e| {
                e.prefab_source
                    .as_ref()
                    .map(|s| (e.id, s.clone(), e.prefab_hash.clone()))
            })
            .collect();

        let mut avisos = Vec::new();
        for (raiz_id, fuente, guardada) in raices {
            // Una raíz anidada puede haber desaparecido al re-expandir
            // la instancia exterior que la contenía en esta misma pasada.
            if self.get_entity(raiz_id).is_none() {
                continue;
            }
            let Some(prefab) = resolver(&fuente) else {
                avisos.push(format!("#{raiz_id} ({fuente}): vínculo roto"));
                continue;
            };
            // La raíz se clavea con su id en SU asset: una raíz anidada
            // guarda en `prefab_local_id` su hueco en el asset exterior,
            // y con esa clave su huella nunca coincidiría con la del asset.
            let id_raiz_asset = prefab.root_entity.id;
            let huella_escena = crate::prefab::huella_subarbol(&self.entities, raiz_id, |e| {
                if e.id == raiz_id {
                    id_raiz_asset
                } else {
                    e.prefab_local_id.unwrap_or(u64::MAX)
                }
            });
            let huella_asset = prefab.huella();
            if guardada.as_deref() == Some(huella_escena.as_str()) {
                // Intacta: solo se mueve si el asset cambió.
                if huella_asset != huella_escena {
                    self.reexpandir_instancia(raiz_id, &prefab);
                    if let Some(raiz) = self.get_entity_mut(raiz_id) {
                        raiz.prefab_hash = Some(huella_asset);
                        raiz.prefab_overrides = None;
                    }
                }
                continue;
            }
            // Modificada pero el asset no derivó desde la base
            // guardada: es el estado normal de una instancia Unity
            // importada (overrides ya expandidos en la escena) y no
            // hay nada que actualizar. Avisar aquí era ruido en cada
            // carga (70 avisos en DemoFacility) sin pérdida alguna.
            if guardada.as_deref() == Some(huella_asset.as_str()) {
                continue;
            }
            // Modificada y asset derivado: sin diff guardado,
            // comportamiento de la Fase A (no se pisa en silencio).
            let overrides = self
                .get_entity(raiz_id)
                .and_then(|r| r.prefab_overrides.clone());
            let Some(overrides) = overrides.filter(|o| !o.esta_vacia()) else {
                avisos.push(format!(
                    "#{raiz_id} ({fuente}): instancia modificada: no actualizada"
                ));
                continue;
            };
            self.reexpandir_con_overrides(raiz_id, &fuente, &prefab, overrides, &mut avisos);
        }
        avisos
    }

    /// Prefab vivo (Fase D): recalcula el `prefab_overrides` de cada
    /// instancia vinculada contra su asset actual. Lo llama el editor al
    /// guardar la escena: la instancia intacta queda sin diff y la
    /// modificada guarda el suyo, para que el refresco de la próxima
    /// carga reaplique los cambios en vez de descartarlos. Con el
    /// vínculo roto no se toca el diff guardado.
    pub fn recalcular_overrides_prefab(
        &mut self,
        resolver: &dyn Fn(&str) -> Option<crate::prefab::Prefab>,
    ) {
        let raices: Vec<(u64, String, Option<String>)> = self
            .entities
            .iter()
            .filter_map(|e| {
                e.prefab_source
                    .as_ref()
                    .map(|f| (e.id, f.clone(), e.prefab_hash.clone()))
            })
            .collect();
        for (raiz_id, fuente, guardada) in raices {
            let Some(prefab) = resolver(&fuente) else {
                continue;
            };
            let id_raiz_asset = prefab.root_entity.id;
            let huella = crate::prefab::huella_subarbol(&self.entities, raiz_id, |e| {
                if e.id == raiz_id {
                    id_raiz_asset
                } else {
                    e.prefab_local_id.unwrap_or(u64::MAX)
                }
            });
            // Intacta respecto a su base guardada: sin diff y la base
            // no se toca (si el asset derivó, el refresco de la próxima
            // carga re-expande la intacta).
            if guardada.as_deref() == Some(huella.as_str()) {
                if let Some(raiz) = self.get_entity_mut(raiz_id) {
                    raiz.prefab_overrides = None;
                }
                continue;
            }
            let nuevo = match self.calcular_diff_prefab(raiz_id, &prefab) {
                Some(d) if !d.esta_vacia() => Some(d),
                _ => None,
            };
            if let Some(raiz) = self.get_entity_mut(raiz_id) {
                raiz.prefab_overrides = nuevo;
                // Atómico: el diff se calculó contra ESTE asset, así que
                // la base guardada pasa a ser su huella en la misma
                // escritura. Sin esto, hash (base vieja) y overrides
                // (diff contra el asset actual) quedaban desparejados y
                // la próxima carga leía «asset derivado» y re-expandía
                // reaplicando un diff que no era contra esa base: miles
                // de overrides huérfanos en instancias importadas cuyo
                // hash de importación no era la huella del asset
                // resuelto (variantes, prueba .127: 4.805/carga).
                raiz.prefab_hash = Some(prefab.huella());
            }
        }
    }

    /// Id de escena de la entidad vinculada del subárbol de `raiz_id`
    /// con ese `prefab_local_id`. Los local_id solo son únicos dentro de
    /// su instancia, así que la búsqueda va acotada: no entra en las
    /// instancias anidadas (raíces con `prefab_source`, que son frontera)
    /// y el local_id de la raíz del asset (`local_raiz`) resuelve a la
    /// propia raíz de la escena, cuyo local_id puede faltar o diferir.
    fn id_en_subarbol_prefab(
        &self,
        raiz_id: u64,
        local_id: u64,
        local_raiz: u64,
    ) -> Option<u64> {
        if local_id == local_raiz {
            return Some(raiz_id);
        }
        use std::collections::HashMap;
        let por_id: HashMap<u64, &EntityData> =
            self.entities.iter().map(|e| (e.id, e)).collect();
        let raiz = por_id.get(&raiz_id)?;
        // Preorden en orden de documento (hijos al revés en la pila):
        // ante un local_id duplicado por copiar-pegar, el primer
        // emparejamiento es la entidad vinculada original, no la copia.
        let mut pila: Vec<&EntityData> = raiz
            .children
            .iter()
            .filter_map(|c| por_id.get(c).copied())
            .rev()
            .collect();
        while let Some(e) = pila.pop() {
            // La raíz anidada SÍ es objetivo de overrides del padre
            // (variante Unity: scripts/script_data de la raíz), pero
            // no se desciende dentro de ella: su interior es suyo.
            if e.prefab_local_id == Some(local_id) {
                return Some(e.id);
            }
            if e.prefab_source.is_some() {
                continue;
            }
            pila.extend(
                e.children
                    .iter()
                    .filter_map(|c| por_id.get(c).copied())
                    .rev(),
            );
        }
        None
    }

    /// Prefab vivo (Fase D): re-expande la instancia `raiz_id` desde
    /// `prefab` (que ha derivado respecto a la base del diff) reaplicando
    /// `overrides`. Las entidades añadidas se despegan antes de expandir y
    /// se re-pegan después conservando su id de escena; las quitadas se
    /// borran tras expandir; las propiedades se escriben por
    /// `prefab_local_id` y las que ya no encajan (la entidad ya no está en
    /// el asset o el valor no aplica) quedan marcadas huérfanas con aviso,
    /// sin aplicarse a ciegas. Al final la raíz guarda la huella del asset
    /// nuevo como base y el diff actualizado.
    fn reexpandir_con_overrides(
        &mut self,
        raiz_id: u64,
        fuente: &str,
        prefab: &crate::prefab::Prefab,
        mut overrides: crate::prefab::PrefabOverrides,
        avisos: &mut Vec<String>,
    ) {
        use std::collections::HashSet;
        // Muta `entities` directamente (retain/reemplazo en sitio):
        // el índice padre->hijos no puede fiarse de la longitud.
        self.invalidar_indice_hijos();

        // 1. Despegar las raíces añadidas con el mismo criterio que
        // `calcular_diff_prefab`: recorriendo solo la parte vinculada,
        // es añadida la entidad sin local_id, la raíz de otra instancia
        // o la de local_id repetido. Lo que cuelga de una añadida viaja
        // con ella (no se recorre). «Local desconocido en el asset» NO
        // es criterio: con el asset nuevo en la mano, esa entidad es un
        // override que quedará huérfano, no una añadida.
        let local_raiz = prefab.root_entity.id;
        let por_id: std::collections::HashMap<u64, &EntityData> =
            self.entities.iter().map(|e| (e.id, e)).collect();
        let asset_por_id: std::collections::HashMap<u64, &EntityData> =
            std::iter::once(&prefab.root_entity)
                .chain(&prefab.descendant_entities)
                .map(|e| (e.id, e))
                .collect();
        let mut locales_vistos: HashSet<u64> = HashSet::from([local_raiz]);
        let mut visitadas: HashSet<u64> = HashSet::from([raiz_id]);
        // (id de escena, id del padre, local_id del padre, nombre, índice entre hermanos)
        let mut despegadas: Vec<(u64, u64, Option<u64>, String, usize)> = Vec::new();
        if let Some(raiz) = por_id.get(&raiz_id).copied() {
            let mut pila: Vec<&EntityData> = vec![raiz];
            while let Some(e) = pila.pop() {
                let mut vinculados: Vec<&EntityData> = Vec::new();
                for (indice, hijo) in e
                    .children
                    .iter()
                    .filter_map(|c| por_id.get(c).copied())
                    .enumerate()
                {
                    if !visitadas.insert(hijo.id) {
                        continue;
                    }
                    // La anidada ALMACENADA en el asset (su entidad en el
                    // asset también es raíz de instancia) no es añadida
                    // ni se desciende en ella: la re-expansión la
                    // reproduce desde el asset y su subárbol es suyo.
                    let es_almacenada = hijo.prefab_source.is_some()
                        && hijo.prefab_local_id.is_some_and(|l| {
                            asset_por_id
                                .get(&l)
                                .is_some_and(|a| a.prefab_source.is_some())
                        });
                    if es_almacenada {
                        if let Some(l) = hijo.prefab_local_id {
                            locales_vistos.insert(l);
                        }
                        continue;
                    }
                    let es_anadida = match hijo.prefab_local_id {
                        None => true,
                        Some(_) if hijo.prefab_source.is_some() => true,
                        Some(l) => !locales_vistos.insert(l),
                    };
                    if es_anadida {
                        let padre_local = if e.id == raiz_id {
                            Some(local_raiz)
                        } else {
                            e.prefab_local_id
                        };
                        despegadas.push((
                            hijo.id,
                            e.id,
                            padre_local,
                            hijo.name.clone(),
                            indice,
                        ));
                    } else {
                        vinculados.push(hijo);
                    }
                }
                pila.extend(vinculados.into_iter().rev());
            }
        }
        for (id, padre_escena, _, _, _) in &despegadas {
            if let Some(p) = self.get_entity_mut(*padre_escena) {
                p.children.retain(|c| c != id);
            }
            if let Some(e) = self.get_entity_mut(*id) {
                e.parent = None;
            }
        }

        // 2. Re-expandir desde el asset nuevo (las añadidas despegadas ya
        // no están en el subárbol: sobreviven a la sustitución).
        self.reexpandir_instancia(raiz_id, prefab);

        // 3. Borrar las quitadas que el asset nuevo vuelve a traer.
        for local in &overrides.quitadas {
            // La raíz nunca es una quitada de su propia instancia
            // (Unity: la raíz siempre existe); un diff viejo que la
            // liste no debe borrar el subárbol entero.
            if *local == local_raiz {
                continue;
            }
            let Some(objetivo) = self.id_en_subarbol_prefab(raiz_id, *local, local_raiz) else {
                continue;
            };
            let ids: HashSet<u64> = crate::prefab::recorrer_subarbol(&self.entities, objetivo)
                .iter()
                .map(|n| n.e.id)
                .collect();
            self.entities.retain(|e| !ids.contains(&e.id));
            for e in &mut self.entities {
                e.children.retain(|c| !ids.contains(c));
            }
        }

        // 4. Reaplicar las propiedades; la que no encaje queda huérfana.
        for entrada in &mut overrides.propiedades {
            let aplicada = self
                .id_en_subarbol_prefab(raiz_id, entrada.local_id, local_raiz)
                .and_then(|id| self.get_entity_mut(id))
                .map(|e| {
                    crate::prefab::escribir_path(e, &entrada.path, &entrada.valor).is_ok()
                })
                .unwrap_or(false);
            if aplicada {
                entrada.huerfana = false;
            } else {
                entrada.huerfana = true;
                avisos.push(format!(
                    "#{raiz_id} ({fuente}): override huérfano en local {} ({}): no aplicado",
                    entrada.local_id, entrada.path
                ));
            }
        }

        // 5. Re-pegar las añadidas bajo su padre vinculado, en su
        // posición entre hermanos si cabe; si el padre ya no está en el
        // asset, quedan sueltas con aviso.
        for (id, _, padre_local, nombre, indice) in &despegadas {
            let nuevo_padre =
                padre_local.and_then(|l| self.id_en_subarbol_prefab(raiz_id, l, local_raiz));
            match nuevo_padre {
                Some(p) => {
                    if let Some(e) = self.get_entity_mut(*id) {
                        e.parent = Some(p);
                    }
                    if let Some(padre) = self.get_entity_mut(p) {
                        if !padre.children.contains(id) {
                            let pos = (*indice).min(padre.children.len());
                            padre.children.insert(pos, *id);
                        }
                    }
                }
                None => {
                    avisos.push(format!(
                        "#{raiz_id} ({fuente}): entidad añadida «{nombre}» sin padre en el asset nuevo: queda suelta"
                    ));
                }
            }
        }

        // 6. La raíz guarda la nueva base y el diff actualizado. Las
        // quitadas que el asset nuevo ya no contiene se depuran: ya no
        // hay nada que quitar (las entradas de añadidas las regenera el
        // próximo cálculo del diff al guardar).
        overrides.quitadas.retain(|l| {
            prefab
                .descendant_entities
                .iter()
                .any(|e| e.id == *l)
        });
        if let Some(raiz) = self.get_entity_mut(raiz_id) {
            raiz.prefab_hash = Some(prefab.huella());
            raiz.prefab_overrides = Some(overrides);
        }
    }

    /// Prefab vivo (Fase D): overrides de la instancia `raiz_id` frente a
    /// `prefab`. None si la entidad no existe o no es raíz vinculada;
    /// Some(vacío) si la instancia está intacta. Las entidades se emparejan
    /// por `prefab_local_id`; la raíz siempre con la raíz del asset.
    pub fn calcular_diff_prefab(
        &self,
        raiz_id: u64,
        prefab: &crate::prefab::Prefab,
    ) -> Option<crate::prefab::PrefabOverrides> {
        use crate::prefab::{
            paths_comparables, valor_en_path, OverrideAnadida, OverridePropiedad, PrefabOverrides,
        };
        use std::collections::{HashMap, HashSet};

        let raiz = self.get_entity(raiz_id)?;
        raiz.prefab_source.as_ref()?;

        let por_id: HashMap<u64, &EntityData> =
            self.entities.iter().map(|e| (e.id, e)).collect();
        let asset_por_id: HashMap<u64, &EntityData> = std::iter::once(&prefab.root_entity)
            .chain(&prefab.descendant_entities)
            .map(|e| (e.id, e))
            .collect();
        let local_raiz = prefab.root_entity.id;

        // Entidades del asset bajo una raíz anidada almacenada: no son
        // miembros directos de esta instancia (el subárbol pertenece a
        // la anidada), así que nunca cuentan como quitadas de ésta.
        let bajo_anidada_asset: HashSet<u64> = {
            let nodos = crate::prefab::recorrer_subarbol(
                std::iter::once(&prefab.root_entity).chain(&prefab.descendant_entities),
                prefab.root_entity.id,
            );
            let mut excluidos = HashSet::new();
            for n in &nodos {
                if let Some(p) = n.padre {
                    if excluidos.contains(&p.id)
                        || (p.id != prefab.root_entity.id && p.prefab_source.is_some())
                    {
                        excluidos.insert(n.e.id);
                    }
                }
            }
            excluidos
        };

        // Preorden por la parte vinculada de la instancia. Un hijo sin
        // local_id (o con uno desconocido o repetido, o raíz de otra
        // instancia) es una añadida y no se recorre por dentro: lo que
        // cuelga de él pertenece a esa añadida.
        let mut parejas: Vec<(u64, &EntityData)> = Vec::new();
        let mut anadidas: Vec<OverrideAnadida> = Vec::new();
        let mut visitadas: HashSet<u64> = HashSet::from([raiz_id]);
        let mut locales_vistos: HashSet<u64> = HashSet::from([local_raiz]);
        let mut pila: Vec<(u64, &EntityData)> = vec![(local_raiz, raiz)];

        while let Some((local, e)) = pila.pop() {
            parejas.push((local, e));
            let mut indice = 0;
            let mut vinculados: Vec<(u64, &EntityData)> = Vec::new();
            for hijo in e.children.iter().filter_map(|c| por_id.get(c).copied()) {
                if !visitadas.insert(hijo.id) {
                    continue;
                }
                // Anidada ALMACENADA en el asset (su entidad en el asset
                // también es raíz de instancia): es pareja para comparar
                // sus propiedades como miembro, sin descender — su
                // subárbol es territorio de la instancia anidada.
                let es_almacenada = hijo.prefab_source.is_some()
                    && hijo.prefab_local_id.is_some_and(|l| {
                        asset_por_id
                            .get(&l)
                            .is_some_and(|a| a.prefab_source.is_some())
                    });
                if es_almacenada {
                    let l = hijo.prefab_local_id.unwrap();
                    locales_vistos.insert(l);
                    parejas.push((l, hijo));
                    continue;
                }
                // La raíz de una instancia anidada cuenta como añadida
                // (no se recorre), pero si su local_id existe en el asset
                // se marca visto: esa entidad del asset está presente en
                // la escena y no debe acabar en `quitadas` (el refresco
                // borraría la instancia anidada entera).
                if hijo.prefab_source.is_some() {
                    if let Some(l) = hijo.prefab_local_id {
                        if asset_por_id.contains_key(&l) {
                            locales_vistos.insert(l);
                        }
                    }
                }
                let vinculado = match hijo.prefab_local_id {
                    Some(l)
                        if hijo.prefab_source.is_none()
                            && asset_por_id.contains_key(&l)
                            && locales_vistos.insert(l) =>
                    {
                        Some(l)
                    }
                    _ => None,
                };
                match vinculado {
                    Some(l) => vinculados.push((l, hijo)),
                    None => {
                        anadidas.push(OverrideAnadida {
                            padre_local_id: Some(local),
                            nombre: hijo.name.clone(),
                            indice,
                            subarbol: None,
                        });
                        indice += 1;
                    }
                }
            }
            pila.extend(vinculados.into_iter().rev());
        }

        let mut propiedades: Vec<OverridePropiedad> = Vec::new();
        for &(local, e) in &parejas {
            let asset = asset_por_id[&local];
            for path in paths_comparables(e.id == raiz_id) {
                let en_escena = valor_en_path(e, path);
                if valor_en_path(asset, path) != en_escena {
                    propiedades.push(OverridePropiedad {
                        local_id: local,
                        path: path.to_string(),
                        valor: en_escena.unwrap_or(serde_json::Value::Null),
                        huerfana: false,
                    });
                }
            }
        }

        let quitadas: Vec<u64> = prefab
            .descendant_entities
            .iter()
            .map(|e| e.id)
            .filter(|id| {
                *id != local_raiz
                    && !locales_vistos.contains(id)
                    && !bajo_anidada_asset.contains(id)
            })
            .collect();

        Some(PrefabOverrides {
            propiedades,
            anadidas,
            quitadas,
        })
    }

    /// Revierte una instancia vinculada a su asset (Fase C): re-expande
    /// desde `prefab` DESCARTANDO las modificaciones de la instancia
    /// (incluidas las entidades añadidas en la escena) y deja la huella
    /// guardada en la del asset, para que la instancia vuelva a contar
    /// como intacta. La raíz conserva su transform y su padre externo,
    /// como en el refresco. Error si la entidad no es raíz de instancia.
    pub fn revertir_instancia_prefab(
        &mut self,
        raiz_id: u64,
        prefab: &crate::prefab::Prefab,
    ) -> Result<(), String> {
        match self.get_entity(raiz_id) {
            Some(e) if e.prefab_source.is_some() => {}
            Some(_) => {
                return Err(format!(
                    "La entidad #{raiz_id} no es raíz de una instancia de prefab"
                ))
            }
            None => return Err(format!("La entidad #{raiz_id} no existe en la escena")),
        }
        self.reexpandir_instancia(raiz_id, prefab);
        let huella = prefab.huella();
        if let Some(raiz) = self.get_entity_mut(raiz_id) {
            raiz.prefab_hash = Some(huella);
            raiz.prefab_overrides = None;
        }
        Ok(())
    }

    /// Desempaqueta una instancia (Fase C): corta el vínculo de todo el
    /// subárbol y deja las entidades como normales, horneando su estado
    /// actual (no se toca ningún otro dato). Error si la entidad no es
    /// raíz de instancia.
    pub fn desempaquetar_instancia(&mut self, raiz_id: u64) -> Result<(), String> {
        match self.get_entity(raiz_id) {
            Some(e) if e.prefab_source.is_some() => {}
            Some(_) => {
                return Err(format!(
                    "La entidad #{raiz_id} no es raíz de una instancia de prefab"
                ))
            }
            None => return Err(format!("La entidad #{raiz_id} no existe en la escena")),
        }
        let ids: Vec<u64> = crate::prefab::recorrer_subarbol(&self.entities, raiz_id)
            .iter()
            .map(|n| n.e.id)
            .collect();
        for id in ids {
            if let Some(e) = self.get_entity_mut(id) {
                e.prefab_local_id = None;
                e.prefab_overrides = None;
                if id == raiz_id {
                    e.prefab_source = None;
                    e.prefab_hash = None;
                }
            }
        }
        Ok(())
    }

    /// Convierte la instancia en entidades normales TAMBIÉN en sus
    /// instancias anidadas (el «Unpack Completely» de Unity): desempaqueta
    /// la raíz y después cada raíz anidada de su subárbol, de fuera hacia
    /// dentro.
    pub fn desempaquetar_instancia_completa(&mut self, raiz_id: u64) -> Result<(), String> {
        match self.get_entity(raiz_id) {
            Some(e) if e.prefab_source.is_some() => {}
            Some(_) => {
                return Err(format!(
                    "La entidad #{raiz_id} no es raíz de una instancia de prefab"
                ))
            }
            None => return Err(format!("La entidad #{raiz_id} no existe en la escena")),
        }
        let anidadas: Vec<u64> = crate::prefab::recorrer_subarbol(&self.entities, raiz_id)
            .iter()
            .filter(|n| n.e.id != raiz_id && n.e.prefab_source.is_some())
            .map(|n| n.e.id)
            .collect();
        self.desempaquetar_instancia(raiz_id)?;
        for id in anidadas {
            self.desempaquetar_instancia(id)?;
        }
        Ok(())
    }

    /// Sustituye el subárbol de la instancia `raiz_id` por el contenido de
    /// `prefab`, emparejando entidades por `prefab_local_id`. Conserva el id
    /// de escena de las que siguen en el asset, crea las nuevas y elimina las
    /// que ya no están. La raíz conserva transform, padre externo y vínculo.
    fn reexpandir_instancia(&mut self, raiz_id: u64, prefab: &crate::prefab::Prefab) {
        // Como `reexpandir_con_overrides`: mutación directa de
        // `entities`, índice padre->hijos invalidado.
        self.invalidar_indice_hijos();
        use crate::prefab::recorrer_subarbol;
        use std::collections::{HashMap, HashSet};

        let (transform, parent_externo, fuente, huella, local_raiz) = match self.get_entity(raiz_id) {
            Some(r) => (
                r.transform.clone(),
                r.parent,
                r.prefab_source.clone(),
                r.prefab_hash.clone(),
                r.prefab_local_id,
            ),
            None => return,
        };

        // Entidades actuales de la instancia: (id de escena, local_id).
        let nodos_escena = recorrer_subarbol(&self.entities, raiz_id);
        let actuales: Vec<(u64, Option<u64>)> = nodos_escena
            .iter()
            .map(|n| (n.e.id, n.e.prefab_local_id))
            .collect();
        // Clave de emparejado ACOTADA por frontera: los miembros de
        // una anidada conservan su local interior (1..7) y los de la
        // exterior el suyo (también 1..7). Clavear por local pelado
        // colisionaba ambos espacios: dos entidades nuevas recibían
        // el mismo id de escena y una pisaba a la otra (armas
        // NeoFPS: LocalWeapon sustituido por un miembro de óptica).
        // Ámbito = id de escena de la raíz anidada que lo contiene
        // (None en la exterior; la raíz anidada misma va en None,
        // claveada por su hueco).
        let mut ambito_escena: HashMap<u64, Option<u64>> = HashMap::new();
        let mut escena_por_local: HashMap<(Option<u64>, u64), u64> = HashMap::new();
        // Vínculo vivo de cada raíz anidada de la escena, para no
        // descartarlo al copiarla del snapshot del asset exterior.
        // Vínculo vivo de una raíz anidada: fuente, hash y overrides.
        type VinculoAnidada = (
            Option<String>,
            Option<String>,
            Option<crate::prefab::PrefabOverrides>,
        );
        let mut vinculo_anidada: HashMap<u64, VinculoAnidada> = HashMap::new();
        for n in &nodos_escena {
            let ambito = match n.padre {
                None => None,
                Some(p) => {
                    if p.id != raiz_id && p.prefab_source.is_some() {
                        Some(p.id)
                    } else {
                        ambito_escena.get(&p.id).copied().flatten()
                    }
                }
            };
            ambito_escena.insert(n.e.id, ambito);
            if n.e.id != raiz_id {
                if let Some(local) = n.e.prefab_local_id {
                    escena_por_local.insert((ambito, local), n.e.id);
                }
                if ambito.is_none() && n.e.prefab_source.is_some() {
                    vinculo_anidada.insert(
                        n.e.id,
                        (
                            n.e.prefab_source.clone(),
                            n.e.prefab_hash.clone(),
                            n.e.prefab_overrides.clone(),
                        ),
                    );
                }
            }
        }
        // La raíz sigue siendo la raíz aunque su id en el asset haya cambiado.
        escena_por_local.insert((None, prefab.root_entity.id), raiz_id);

        let nodos = recorrer_subarbol(
            std::iter::once(&prefab.root_entity).chain(&prefab.descendant_entities),
            prefab.root_entity.id,
        );
        // Categoría de cada entidad del asset respecto a las anidadas
        // ALMACENADAS: la raíz de una anidada y su subárbol se copian
        // del asset tal cual (su vínculo y sus ids locales interiores
        // son suyos), no como miembros de esta instancia. El recorrido
        // trae al padre siempre antes que al hijo.
        let mut es_raiz_anidada: HashSet<u64> = HashSet::new();
        let mut bajo_anidada: HashSet<u64> = HashSet::new();
        for n in &nodos {
            if let Some(p) = n.padre {
                if es_raiz_anidada.contains(&p.id) || bajo_anidada.contains(&p.id) {
                    bajo_anidada.insert(n.e.id);
                } else if n.e.prefab_source.is_some() {
                    es_raiz_anidada.insert(n.e.id);
                }
            }
        }
        // Ámbito asset de cada nodo: id (en el asset) de la raíz
        // anidada que lo contiene, si cuelga de una.
        let mut ambito_asset: HashMap<u64, Option<u64>> = HashMap::new();
        for n in &nodos {
            let ambito = match n.padre {
                None => None,
                Some(p) => {
                    if es_raiz_anidada.contains(&p.id) {
                        Some(p.id)
                    } else {
                        ambito_asset.get(&p.id).copied().flatten()
                    }
                }
            };
            ambito_asset.insert(n.e.id, ambito);
        }
        let mut asset_a_escena: HashMap<u64, u64> = HashMap::new();
        let mut ids_usados: HashSet<u64> = HashSet::new();
        for n in &nodos {
            // Clave acotada: exterior por id en el asset (la anidada,
            // por su hueco); bajo anidada, por (raíz anidada en
            // escena, local almacenado interior).
            let clave: Option<(Option<u64>, u64)> = if n.padre.is_none() {
                Some((None, prefab.root_entity.id))
            } else if bajo_anidada.contains(&n.e.id) {
                let ambito_esc = ambito_asset
                    .get(&n.e.id)
                    .copied()
                    .flatten()
                    .and_then(|raiz_anidada_asset| {
                        asset_a_escena.get(&raiz_anidada_asset).copied()
                    });
                match (ambito_esc, n.e.prefab_local_id) {
                    (Some(a), Some(local)) => Some((Some(a), local)),
                    _ => None,
                }
            } else {
                Some((None, n.e.id))
            };
            let mut id = match clave.and_then(|c| escena_por_local.get(&c)) {
                Some(&id) => id,
                None => {
                    let id = self.next_entity_id;
                    self.next_entity_id += 1;
                    id
                }
            };
            // Nunca dos entidades nuevas con el mismo id de escena.
            if !ids_usados.insert(id) {
                id = self.next_entity_id;
                self.next_entity_id += 1;
                ids_usados.insert(id);
            }
            asset_a_escena.insert(n.e.id, id);
        }

        let mut nuevas: Vec<EntityData> = Vec::with_capacity(nodos.len());
        for n in &nodos {
            let mut e = n.e.clone();
            e.id = asset_a_escena[&n.e.id];
            if n.padre.is_none() {
                // La raíz conserva el local que traía en la escena: si es
                // una raíz ANIDADA, ese local es su hueco en el asset
                // exterior, no su id en el suyo — pisarlo con el id del
                // asset la desvincula de la instancia exterior (su diff
                // la contaría como añadida y a su hueco como quitada).
                e.prefab_local_id = Some(local_raiz.unwrap_or(n.e.id));
            } else if es_raiz_anidada.contains(&n.e.id) {
                // Raíz de la anidada almacenada: su local pasa a ser
                // su hueco aquí y conserva el vínculo VIVO de la
                // escena (fuente/hash/overrides), no el del snapshot:
                // descartarlo hacía que su turno de refresco la viera
                // «modificada» y perdiera overrides como active=false.
                e.prefab_local_id = Some(n.e.id);
                if let Some((fuente_a, hash_a, overrides_a)) =
                    vinculo_anidada.get(&e.id)
                {
                    e.prefab_source = fuente_a.clone();
                    e.prefab_hash = hash_a.clone();
                    e.prefab_overrides = overrides_a.clone();
                }
            } else if bajo_anidada.contains(&n.e.id) {
                // Dentro de la anidada: copia literal del asset (local,
                // fuente y hash almacenados son los suyos).
                e.prefab_local_id = n.e.prefab_local_id;
                e.prefab_source = n.e.prefab_source.clone();
                e.prefab_hash = n.e.prefab_hash.clone();
            } else {
                e.prefab_local_id = Some(n.e.id);
                e.prefab_source = None;
                e.prefab_hash = None;
            }
            e.children = n
                .e
                .children
                .iter()
                .filter_map(|c| asset_a_escena.get(c).copied())
                .collect();
            match n.padre {
                Some(p) => e.parent = Some(asset_a_escena[&p.id]),
                None => {
                    e.transform = transform.clone();
                    e.parent = parent_externo;
                    e.prefab_source = fuente.clone();
                    e.prefab_hash = huella.clone();
                }
            }
            nuevas.push(e);
        }

        let conservadas: HashSet<u64> = nuevas.iter().map(|e| e.id).collect();
        let eliminadas: HashSet<u64> = actuales
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !conservadas.contains(id))
            .collect();
        self.entities.retain(|e| !eliminadas.contains(&e.id));
        for e in &mut self.entities {
            e.children.retain(|c| !eliminadas.contains(c));
        }
        for nueva in nuevas {
            match self.entities.iter().position(|e| e.id == nueva.id) {
                Some(i) => self.entities[i] = nueva,
                None => self.entities.push(nueva),
            }
        }
    }
}

/// Todas las referencias no vacías a `.physmat.json` de la escena: el
/// `material` de cada ColliderSpec y el `mesh_collider_material` de cada
/// entidad con física. Sin duplicados y ordenadas. Las instancias de prefab
/// son entidades de la escena con su PhysicsData, así que entran por aquí.
pub fn physmat_refs(scene: &SceneState) -> Vec<String> {
    let mut refs = std::collections::BTreeSet::new();
    for physics in scene.entities.iter().filter_map(|e| e.physics.as_ref()) {
        for spec in &physics.colliders {
            if !spec.material.is_empty() {
                refs.insert(spec.material.clone());
            }
        }
        if !physics.mesh_collider_material.is_empty() {
            refs.insert(physics.mesh_collider_material.clone());
        }
    }
    refs.into_iter().collect()
}

#[cfg(test)]
mod regression_physics_tests {
    use super::*;

    #[test]
    fn collider_sin_rigidbody_es_estatico() {
        // Regla refinada de D3m3tr10 (2026-11-18): un Collider sin
        // RigidBody es geometría estática, como en Unity.
        let entity = EntityData::new(
            1,
            "Cube".into(),
            vec!["Transform".into(), "MeshRenderer".into(), "Collider".into()],
        );
        let phys = entity.physics.as_ref().expect("Collider solo debe crear física estática");
        assert!(!phys.has_rigidbody);
        assert!(phys.has_collider);
        assert_eq!(phys.body_type, "Static");
    }

    #[test]
    fn default_de_creacion_sin_rigidbody() {
        // Corrección de D3m3tr10 (2026-11-19): el Default con el que se
        // CREAN entidades no trae Rigidbody; sí Collider.
        let phys = PhysicsData::default();
        assert!(!phys.has_rigidbody);
        assert!(phys.has_collider);
    }

    #[test]
    fn rigidbody_a_secas_trae_collider() {
        let entity = EntityData::new(1, "Cube".into(), vec!["RigidBody".into()]);
        let phys = entity.physics.as_ref().expect("RigidBody debe crear física");
        assert!(phys.has_rigidbody);
        assert!(phys.has_collider);
    }

    #[test]
    fn rigidbody_con_collider_es_dinamico() {
        let entity = EntityData::new(
            2,
            "Cube".into(),
            vec![
                "Transform".into(),
                "MeshRenderer".into(),
                "RigidBody".into(),
                "Collider".into(),
            ],
        );
        assert!(entity.physics.is_some());
        assert_eq!(entity.physics.as_ref().unwrap().body_type, "Dynamic");
    }

    #[test]
    fn static_collider_sin_rigidbody_no_crea_fisica() {
        let entity = EntityData::new(
            3,
            "Plane".into(),
            vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
        );
        assert!(entity.physics.is_none());
    }

    #[test]
    fn sin_componentes_de_fisica_no_hay_physics() {
        let entity = EntityData::new(4, "Vacio".into(), vec!["Transform".into()]);
        assert!(entity.physics.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luz_sin_campo_cast_shadow_en_el_json_nace_proyectando() {
        // Una escena guardada antes de que el campo existiera no trae
        // `cast_shadow`: la luz nace proyectando, como en Unity y como
        // fija LightData::default — nunca apagada por la ausencia.
        let json = r#"{"light_type":"Directional","color":[1.0,1.0,1.0],"intensity":1.0,"range":10.0}"#;
        let luz: LightData = serde_json::from_str(json).expect("la luz mínima debe cargar");
        assert!(luz.cast_shadow);
        // Y con el campo explícito se respeta tal cual.
        let json_off = r#"{"light_type":"Point","color":[1.0,1.0,1.0],"intensity":1.0,"range":10.0,"cast_shadow":false}"#;
        let luz_off: LightData = serde_json::from_str(json_off).expect("la luz debe cargar");
        assert!(!luz_off.cast_shadow);
    }

    #[test]
    fn duplicate_entity_copia_el_subarbol_con_ids_nuevos() {
        let mut sc = SceneState::new();
        let padre = sc.create_entity("Padre".into(), vec!["Transform".into()]);
        let hijo = sc.create_entity("Hijo".into(), vec!["Transform".into()]);
        let nieto = sc.create_entity("Nieto".into(), vec!["Transform".into()]);
        assert!(sc.reparent(hijo, Some(padre)));
        assert!(sc.reparent(nieto, Some(hijo)));
        let total = sc.entities.len();

        let copia = sc.duplicate_entity(padre).expect("la raíz debe existir");
        assert_ne!(copia, padre);
        assert_eq!(sc.entities.len(), total + 3);
        let raiz = sc.get_entity(copia).unwrap();
        assert_eq!(raiz.name, "Padre");
        assert_eq!(raiz.parent, None);
        assert_eq!(raiz.children.len(), 1);
        let hijo_copia = raiz.children[0];
        assert_ne!(hijo_copia, hijo);
        let hc = sc.get_entity(hijo_copia).unwrap();
        assert_eq!(hc.name, "Hijo");
        assert_eq!(hc.parent, Some(copia));
        assert_eq!(hc.children.len(), 1);
        let nieto_copia = hc.children[0];
        assert_eq!(sc.get_entity(nieto_copia).unwrap().name, "Nieto");
        assert_eq!(sc.get_entity(nieto_copia).unwrap().parent, Some(hijo_copia));
        // El original queda intacto.
        assert_eq!(sc.get_entity(padre).unwrap().children, vec![hijo]);
        assert!(sc.duplicate_entity(9999).is_none());
    }

    #[test]
    fn duplicate_entity_hijo_repetido_y_ciclo_no_duplican_identidad() {
        // Jerarquía corrupta: hijo repetido en `children` y ciclo
        // hijo->padre. Duplicar debe terminar y emitir cada entidad
        // del subárbol una sola vez, con ids nuevos únicos.
        let mut sc = SceneState::new();
        let padre = sc.create_entity("Padre".into(), vec!["Transform".into()]);
        let hijo = sc.create_entity("Hijo".into(), vec!["Transform".into()]);
        assert!(sc.reparent(hijo, Some(padre)));
        sc.get_entity_mut(padre).unwrap().children.push(hijo);
        sc.get_entity_mut(hijo).unwrap().children.push(padre);
        let total = sc.entities.len();

        let copia = sc.duplicate_entity(padre).expect("la raíz debe existir");
        assert_eq!(sc.entities.len(), total + 2, "padre+hijo una sola vez");
        let ids: std::collections::HashSet<u64> =
            sc.entities.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), sc.entities.len(), "sin ids repetidos");
        assert_ne!(copia, padre);

        // Cadena de padres en ciclo: is_descendant_of no cuelga.
        sc.get_entity_mut(padre).unwrap().parent = Some(hijo);
        assert!(!sc.is_descendant_of(padre, 9999));
        assert!(sc.is_descendant_of(padre, hijo));
    }

    #[test]
    fn create_ui_preset_reproduce_los_valores_del_editor() {
        // M4: los 9 presets con los valores exactos del menú del editor
        // (antes en HierarchyPanel::instantiate_preset); la creación no
        // emparenta (el llamador hace el reparent).
        let mut scene = SceneState::default();
        let id = scene.create_ui_preset(UiPreset::Canvas, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.name, "Canvas");
        assert!(ent.canvas.is_some());
        assert!(ent.parent.is_none());

        let id = scene.create_ui_preset(UiPreset::Texto, Some("MiTexto".into()));
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.name, "MiTexto");
        assert!(ent.ui_text.is_some());

        let id = scene.create_ui_preset(UiPreset::Boton, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.ui_text.as_ref().unwrap().text, "Button");

        let id = scene.create_ui_preset(UiPreset::Panel, None);
        let ent = scene.get_entity(id).unwrap();
        assert!(ent.parent.is_none(), "create_ui_preset no emparenta");
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [200.0, 200.0]);
        // C7 (defecto 5): el blanco por defecto va en el tinte, no en
        // el style_extra — si quedara en el style_extra, la cascada lo
        // convertiría en una anulación que pisaría cualquier Tinte.
        let img = ent.ui_image.as_ref().unwrap();
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);

        let id = scene.create_ui_preset(UiPreset::Imagen, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [200.0, 200.0]);
        // C7 (defecto 5): igual que el Panel — sin style_extra, tinte blanco.
        let img = ent.ui_image.as_ref().unwrap();
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);

        let id = scene.create_ui_preset(UiPreset::InputField, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [200.0, 40.0]);
        assert_eq!(
            ent.ui_input_field.as_ref().unwrap().color,
            [0.1, 0.1, 0.1, 1.0]
        );

        let id = scene.create_ui_preset(UiPreset::GrupoFila, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [400.0, 100.0]);
        let lg = ent.layout_group.as_ref().unwrap();
        assert_eq!(lg.direction, "horizontal");
        assert_eq!(lg.spacing, 8.0);
        // C7 (defecto 5): igual que el Panel — sin style_extra, tinte blanco.
        let img = ent.ui_image.as_ref().unwrap();
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);

        let id = scene.create_ui_preset(UiPreset::GrupoColumna, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [200.0, 300.0]);
        assert_eq!(ent.layout_group.as_ref().unwrap().direction, "vertical");
        // C7 (defecto 5): igual que el Panel — sin style_extra, tinte blanco.
        let img = ent.ui_image.as_ref().unwrap();
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);

        let id = scene.create_ui_preset(UiPreset::Rejilla, None);
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.rect_transform.as_ref().unwrap().size_delta, [400.0, 300.0]);
        assert!(ent.grid_layout_group.is_some());
        // C7 (defecto 5): igual que el Panel — sin style_extra, tinte blanco.
        let img = ent.ui_image.as_ref().unwrap();
        assert!(img.style_extra.is_empty(), "C7: sin background-color en style_extra");
        assert_eq!(img.color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn canvas_ancestro_de_devuelve_el_ancestro() {
        let mut scene = SceneState::default();
        let canvas = scene.create_ui_preset(UiPreset::Canvas, None);
        let texto = scene.create_ui_preset(UiPreset::Texto, None);
        assert!(scene.reparent(texto, Some(canvas)));
        let boton = scene.create_ui_preset(UiPreset::Boton, None);
        assert!(scene.reparent(boton, Some(texto)));
        let suelta = scene.create_entity(
            "Suelta".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        assert_eq!(scene.canvas_ancestro_de(boton), Some(canvas));
        assert_eq!(scene.canvas_ancestro_de(texto), Some(canvas));
        assert_eq!(scene.canvas_ancestro_de(canvas), Some(canvas));
        assert_eq!(scene.canvas_ancestro_de(suelta), None);
    }

    #[test]
    fn canvas_para_elemento_ui_crea_world_hijo_con_defaults() {
        let mut scene = SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let id = scene.canvas_para_elemento_ui(cubo).unwrap();
        let ent = scene.get_entity(id).unwrap();
        assert_eq!(ent.parent, Some(cubo));
        assert_eq!(ent.canvas.as_ref().unwrap().render_mode, "WorldSpace");
        assert_eq!(ent.transform.position, [0.0, 0.0, 1.05]);
        assert_eq!(ent.transform.scale, [0.00625, 0.00625, 0.00625]);
        assert_eq!(
            ent.rect_transform.as_ref().unwrap().size_delta,
            [200.0, 100.0]
        );

        let cubo_ent = scene.get_entity(cubo).unwrap();
        assert!(cubo_ent.children.contains(&id));
    }

    #[test]
    fn canvas_para_elemento_ui_es_idempotente() {
        let mut scene = SceneState::default();
        let cubo = scene.create_entity(
            "Cubo".into(),
            vec!["Transform".into(), "MeshRenderer".into()],
        );

        let primero = scene.canvas_para_elemento_ui(cubo).unwrap();
        let segundo = scene.canvas_para_elemento_ui(cubo).unwrap();
        assert_eq!(primero, segundo);

        let canvases = scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count();
        assert_eq!(canvases, 1);
    }

    #[test]
    fn canvas_para_elemento_ui_devuelve_ancestro_existente() {
        let mut scene = SceneState::default();
        let canvas = scene.create_ui_preset(UiPreset::Canvas, None);
        let texto = scene.create_ui_preset(UiPreset::Texto, None);
        assert!(scene.reparent(texto, Some(canvas)));

        let devuelto = scene.canvas_para_elemento_ui(texto).unwrap();
        assert_eq!(devuelto, canvas);

        let canvases = scene
            .entities
            .iter()
            .filter(|ent| ent.canvas.is_some())
            .count();
        assert_eq!(canvases, 1);
        assert_eq!(
            scene
                .get_entity(canvas)
                .unwrap()
                .canvas
                .as_ref()
                .unwrap()
                .render_mode,
            "ScreenSpaceOverlay"
        );
    }

    #[test]
    fn canvas_para_elemento_ui_none_si_no_existe() {
        let mut scene = SceneState::default();
        assert_eq!(scene.canvas_para_elemento_ui(9999), None);
    }

    #[test]
    fn resolve_ui_rect_esquina_inferior_izquierda_sample_scene() {
        // El «Score HUD Text» de SampleScene/Nivel2: ancla y pivote en la
        // esquina inferior izquierda (convención Unity), desplazamiento
        // [20, 20] y tamaño [250, 40]. En pantalla de 1280×720 debe quedar
        // a 20 px del borde izquierdo y a 20 px del borde inferior.
        let rt = RectTransformData {
            anchored_position: [20.0, 20.0],
            size_delta: [250.0, 40.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [0.0, 0.0],
            pivot: [0.0, 0.0],
        };
        let r = resolve_ui_rect(&rt, 1280.0, 720.0);
        assert_eq!(r, [20.0, 660.0, 250.0, 40.0]);
    }

    #[test]
    fn resolve_ui_rect_centrado_por_defecto() {
        // El RectTransform por defecto (ancla y pivote al centro,
        // posición [0,0], tamaño [160,40]) queda centrado en pantalla.
        let rt = RectTransformData::default();
        let r = resolve_ui_rect(&rt, 1280.0, 720.0);
        assert_eq!(r, [560.0, 340.0, 160.0, 40.0]);
    }

    #[test]
    fn ui_text_antiguo_sin_fuente_ni_alineacion_deserializa() {
        // Las escenas previas a la UI v2 no traen font/align.
        let t: UITextData = serde_json::from_str(
            r#"{"text":"Hola","font_size":20.0,"color":[1.0,1.0,1.0,1.0]}"#,
        )
        .unwrap();
        assert_eq!(t.font, "default");
        assert_eq!(t.align, "Left");
    }

    #[test]
    fn entidad_antigua_sin_input_field_deserializa() {
        let mut e = EntityData::new(9, "Campo".into(), vec!["RectTransform".into()]);
        let v = serde_json::to_value(&e).unwrap();
        let mut obj = v.as_object().unwrap().clone();
        obj.remove("ui_input_field");
        let old: EntityData =
            serde_json::from_value(serde_json::Value::Object(obj)).unwrap();
        assert!(old.ui_input_field.is_none());
        e.ui_input_field = Some(UIInputFieldData {
            text: "hola".into(),
            ..Default::default()
        });
        let back: EntityData =
            serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.ui_input_field.unwrap().text, "hola");
    }

    #[test]
    fn create_entity_materializa_input_field_e_imagen() {
        let mut scene = SceneState::default();
        let id = scene.create_entity(
            "Campo".into(),
            vec!["Transform".into(), "RectTransform".into(), "InputField".into()],
        );
        let ent = scene.get_entity(id).expect("la entidad existe");
        let campo = ent.ui_input_field.as_ref().expect("trae InputField");
        assert_eq!(campo.text, "");
        assert_eq!(campo.placeholder, "Escribe aquí...");
        assert_eq!(campo.font_size, 18.0);
        assert!(ent.rect_transform.is_some());
        let id2 = scene.create_entity(
            "Panel".into(),
            vec!["Transform".into(), "RectTransform".into(), "Image".into()],
        );
        let ent2 = scene.get_entity(id2).expect("la entidad existe");
        assert!(ent2.ui_image.is_some());
        assert!(ent2.rect_transform.is_some());
    }

    #[test]
    fn entidad_antigua_sin_ui_image_y_roundtrip_imagen() {
        let mut e = EntityData::new(9, "Icono".into(), vec!["RectTransform".into()]);
        let v = serde_json::to_value(&e).unwrap();
        let mut obj = v.as_object().unwrap().clone();
        obj.remove("ui_image");
        let old: EntityData =
            serde_json::from_value(serde_json::Value::Object(obj)).unwrap();
        assert!(old.ui_image.is_none());
        e.ui_image = Some(UIImageData {
            sprite: "textures/icono.png".into(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        });
        let back: EntityData =
            serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(
            back.ui_image.unwrap().sprite,
            "textures/icono.png"
        );
    }

    #[test]
    fn ancla_estirada_ocupa_el_span_del_padre() {
        // Anclas de esquina a esquina (0,0)-(1,1) con size_delta 0:
        // el rect ES el padre entero.
        let rt = RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [0.0, 0.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [1.0, 1.0],
            pivot: [0.5, 0.5],
        };
        let r = resolve_ui_rect_in(&rt, [10.0, 20.0, 400.0, 300.0]);
        assert_eq!(r, [10.0, 20.0, 400.0, 300.0]);
        // Banda superior: anclas (0,1)-(1,1), alto fijo de 50 por size_delta.
        let rt = RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [0.0, 50.0],
            anchor_min: [0.0, 1.0],
            anchor_max: [1.0, 1.0],
            pivot: [0.5, 1.0],
        };
        let r = resolve_ui_rect_in(&rt, [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(r, [0.0, 0.0, 1280.0, 50.0]);
    }

    #[test]
    fn ancla_estirada_vertical_pivot_abajo_y_arriba() {
        // Contenedor tipo BottomRight de un HUD Unity: anclas (1,0)-(1,1)
        // (estirado en Y), pivot (1,0) abajo-derecha, pos [-10,10],
        // size_delta [300,0] en canvas 1920x1080. El pivot (borde
        // inferior) queda 10 px sobre el borde inferior: rect
        // [1610,-10,300,1080]. Antes caía en y=-1090, fuera por arriba.
        let rt = RectTransformData {
            anchored_position: [-10.0, 10.0],
            size_delta: [300.0, 0.0],
            anchor_min: [1.0, 0.0],
            anchor_max: [1.0, 1.0],
            pivot: [1.0, 0.0],
        };
        let r = resolve_ui_rect(&rt, 1920.0, 1080.0);
        assert_eq!(r, [1610.0, -10.0, 300.0, 1080.0]);
        // Hijo contador anclado a la esquina inferior izquierda del
        // contenedor con pivot (1,0): visible abajo, [1310,926,300,144].
        let hijo = RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [300.0, 144.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [0.0, 0.0],
            pivot: [1.0, 0.0],
        };
        assert_eq!(resolve_ui_rect_in(&hijo, r), [1310.0, 926.0, 300.0, 144.0]);
        // Espejo: estirado en Y con pivot arriba (1) y pos y=-10 (10 px
        // hacia abajo desde el borde superior): rect [0,10,300,1080].
        let rt = RectTransformData {
            anchored_position: [0.0, -10.0],
            size_delta: [300.0, 0.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [0.0, 1.0],
            pivot: [0.0, 1.0],
        };
        assert_eq!(resolve_ui_rect(&rt, 1920.0, 1080.0), [0.0, 10.0, 300.0, 1080.0]);
    }

    #[test]
    fn canvas_scale_factor_interpolado() {
        let c = CanvasData::default(); // 1920×1080, match 0.5
        // Misma resolución que la referencia: factor 1.
        assert!((canvas_scale_factor(&c, 1920.0, 1080.0) - 1.0).abs() < 1e-5);
        // Mitad en ambas: 0.5 con cualquier match.
        assert!((canvas_scale_factor(&c, 960.0, 540.0) - 0.5).abs() < 1e-5);
        // 1280×720 frente a 1920×1080: 2/3 en ambos ejes.
        assert!((canvas_scale_factor(&c, 1280.0, 720.0) - 2.0 / 3.0).abs() < 1e-4);
    }

    #[test]
    fn layout_horizontal_recoloca_en_fila() {
        let g = LayoutGroupData {
            direction: "horizontal".into(),
            spacing: 10.0,
            padding: [5.0, 5.0, 5.0, 5.0],
            alignment: "start".into(),
            child_control_width: false,
            child_control_height: false,
            child_force_expand_width: false,
            child_force_expand_height: false,
        };
        let hijos = [[0.0, 0.0, 100.0, 40.0], [0.0, 0.0, 50.0, 40.0]];
        let out = layout_group_rects([0.0, 0.0, 300.0, 100.0], &g, &hijos);
        assert_eq!(out[0], [5.0, 5.0, 100.0, 40.0]);
        assert_eq!(out[1], [115.0, 5.0, 50.0, 40.0]);
    }


    #[test]
    fn resolve_ui_rect_tamano_minimo_y_ancla_superior() {
        // Tamaños por debajo de 10 px se claman como en el editor, y la
        // posición se calcula con el tamaño SIN clamar (paridad exacta).
        let rt = RectTransformData {
            anchored_position: [20.0, 20.0],
            size_delta: [4.0, 4.0],
            anchor_min: [0.0, 1.0],
            anchor_max: [0.0, 1.0],
            pivot: [0.0, 1.0],
        };
        let r = resolve_ui_rect(&rt, 1280.0, 720.0);
        assert_eq!(r, [20.0, -20.0, 10.0, 10.0]);
    }

    #[test]
    fn test_reparenting_and_hierarchy() {
        let mut scene = SceneState::new();
        let parent_id = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let child_id = scene.create_entity("Child".into(), vec!["Transform".into()]);

        assert!(scene.reparent(child_id, Some(parent_id)));
        assert_eq!(scene.get_entity(child_id).unwrap().parent, Some(parent_id));
        assert!(scene.get_entity(parent_id).unwrap().children.contains(&child_id));

        // Desemparentar
        assert!(scene.reparent(child_id, None));
        assert_eq!(scene.get_entity(child_id).unwrap().parent, None);
        assert!(!scene.get_entity(parent_id).unwrap().children.contains(&child_id));
    }

    #[test]
    fn test_cycle_prevention() {
        let mut scene = SceneState::new();
        let a = scene.create_entity("A".into(), vec!["Transform".into()]);
        let b = scene.create_entity("B".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);

        // A -> B -> C
        assert!(scene.reparent(b, Some(a)));
        assert!(scene.reparent(c, Some(b)));

        // Intentar hacer que A sea hijo de C (crearía un ciclo) debe fallar
        assert!(!scene.reparent(a, Some(c)));
        assert_eq!(scene.get_entity(a).unwrap().parent, None);
    }

    #[test]
    fn test_move_up_and_down() {
        let mut scene = SceneState::new();
        let e1 = scene.create_entity("E1".into(), vec!["Transform".into()]);
        let e2 = scene.create_entity("E2".into(), vec!["Transform".into()]);

        let n = scene.entities.len();
        assert_eq!(scene.entities[n - 2].id, e1);
        assert_eq!(scene.entities[n - 1].id, e2);

        // Mover e2 arriba (intercambia con e1)
        assert!(scene.move_entity_up(e2));
        assert_eq!(scene.entities[n - 2].id, e2);
        assert_eq!(scene.entities[n - 1].id, e1);

        // Mover e2 abajo (regresa al final)
        assert!(scene.move_entity_down(e2));
        assert_eq!(scene.entities[n - 2].id, e1);
        assert_eq!(scene.entities[n - 1].id, e2);

        // Probar reordenación entre hermanos hijos
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c1 = scene.create_entity("Child 1".into(), vec!["Transform".into()]);
        let c2 = scene.create_entity("Child 2".into(), vec!["Transform".into()]);
        scene.reparent(c1, Some(p));
        scene.reparent(c2, Some(p));

        assert_eq!(scene.get_entity(p).unwrap().children, vec![c1, c2]);
        assert!(scene.move_entity_up(c2));
        assert_eq!(scene.get_entity(p).unwrap().children, vec![c2, c1]);
        assert!(scene.move_entity_down(c2));
        assert_eq!(scene.get_entity(p).unwrap().children, vec![c1, c2]);
    }

    #[test]
    fn test_group_entities() {
        let mut scene = SceneState::new();
        let c1 = scene.create_entity("Cube 1".into(), vec!["Transform".into()]);
        let c2 = scene.create_entity("Cube 2".into(), vec!["Transform".into()]);

        let group_id = scene.group_entities(&[c1, c2], "Cubes Group");
        let group_ent = scene.get_entity(group_id).unwrap();
        assert_eq!(group_ent.name, "Cubes Group");
        assert_eq!(group_ent.children.len(), 2);
        assert!(group_ent.children.contains(&c1));
        assert!(group_ent.children.contains(&c2));

        assert_eq!(scene.get_entity(c1).unwrap().parent, Some(group_id));
        assert_eq!(scene.get_entity(c2).unwrap().parent, Some(group_id));
    }

    #[test]
    fn test_delete_entity_cleans_hierarchy() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c = scene.create_entity("Child".into(), vec!["Transform".into()]);
        scene.reparent(c, Some(p));

        scene.delete_entity(p);
        assert!(scene.get_entity(p).is_none());
        // El hijo debe quedar desemparentado a la raíz
        let child = scene.get_entity(c).unwrap();
        assert_eq!(child.parent, None);
    }

    #[test]
    fn test_delete_subtree_quita_todo_el_subarbol() {
        // Semántica de destrucción en juego (escalón 6 de la escalera,
        // 2026-11-28): borrar la raíz elimina hijos y nietos, sin
        // huérfanos, y la raíz sale de la lista de hijos de su padre.
        let mut scene = SceneState::new();
        let abuelo = scene.create_entity("Abuelo".into(), vec!["Transform".into()]);
        let raiz = scene.create_entity("Raiz".into(), vec!["Transform".into()]);
        let hijo = scene.create_entity("Hijo".into(), vec!["Transform".into()]);
        let nieto = scene.create_entity("Nieto".into(), vec!["Transform".into()]);
        let ajena = scene.create_entity("Ajena".into(), vec!["Transform".into()]);
        scene.reparent(raiz, Some(abuelo));
        scene.reparent(hijo, Some(raiz));
        scene.reparent(nieto, Some(hijo));

        let mut removed = scene.delete_subtree(raiz);
        removed.sort_unstable();
        let mut esperado = vec![raiz, hijo, nieto];
        esperado.sort_unstable();
        assert_eq!(removed, esperado);
        assert!(scene.get_entity(raiz).is_none());
        assert!(scene.get_entity(hijo).is_none());
        assert!(scene.get_entity(nieto).is_none());
        assert!(scene.get_entity(abuelo).is_some());
        assert!(scene.get_entity(ajena).is_some());
        assert!(scene.get_entity(abuelo).unwrap().children.is_empty());

        // Una hoja se borra sola y un id inexistente no borra nada.
        assert_eq!(scene.delete_subtree(ajena), vec![ajena]);
        assert!(scene.delete_subtree(999_999).is_empty());
    }

    // ---- Jerarquía: composición de matrices de mundo ------------------------

    #[test]
    fn test_hierarchy_rotation_is_inherited_in_world_matrix() {
        // Defecto corregido en ITERACIÓN 4: el hijo debe heredar la ROTACIÓN del
        // padre. Antes `get_world_position` sólo sumaba posiciones, de modo que
        // un hijo a +1 en X de un padre rotado 90 en Y reportaba [1,0,0] en vez
        // de [0,0,-1].
        let mut scene = SceneState::new();
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c = scene.create_entity("Child".into(), vec!["Transform".into()]);

        scene.modify_transform(p, Some([0.0, 0.0, 0.0]), Some([0.0, 90.0, 0.0]), None);
        scene.modify_transform(c, Some([1.0, 0.0, 0.0]), None, None);
        scene.reparent(c, Some(p));

        let wp = scene.get_world_position(c);
        assert!(wp[0].abs() < 1.0e-4, "x = {} (debería ser 0)", wp[0]);
        assert!(wp[1].abs() < 1.0e-4, "y = {}", wp[1]);
        assert!((wp[2] + 1.0).abs() < 1.0e-4, "z = {} (debería ser -1)", wp[2]);
    }

    #[test]
    fn test_hierarchy_scale_is_inherited_in_world_matrix() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c = scene.create_entity("Child".into(), vec!["Transform".into()]);

        scene.modify_transform(p, Some([0.0, 0.0, 0.0]), None, Some([2.0, 2.0, 2.0]));
        scene.modify_transform(c, Some([3.0, 0.0, 0.0]), None, None);
        scene.reparent(c, Some(p));

        let wp = scene.get_world_position(c);
        assert!((wp[0] - 6.0).abs() < 1.0e-4, "x = {} (debería ser 6)", wp[0]);
    }

    #[test]
    fn test_hierarchy_composes_three_levels() {
        let mut scene = SceneState::new();
        let a = scene.create_entity("A".into(), vec!["Transform".into()]);
        let b = scene.create_entity("B".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);

        scene.modify_transform(a, Some([10.0, 0.0, 0.0]), None, None);
        scene.modify_transform(b, Some([0.0, 5.0, 0.0]), None, None);
        scene.modify_transform(c, Some([0.0, 0.0, 2.0]), None, None);

        scene.reparent(b, Some(a));
        scene.reparent(c, Some(b));

        let wp = scene.get_world_position(c);
        assert!((wp[0] - 10.0).abs() < 1.0e-4, "x = {}", wp[0]);
        assert!((wp[1] - 5.0).abs() < 1.0e-4, "y = {}", wp[1]);
        assert!((wp[2] - 2.0).abs() < 1.0e-4, "z = {}", wp[2]);

        // La matriz de mundo del hijo debe coincidir con la ruta de la cadena.
        let m_chain = scene.compute_world_matrix(c);
        let all = scene.compute_world_matrices();
        let m_batch = all[&c];
        for i in 0..16 {
            assert!(
                (m_chain[i] - m_batch[i]).abs() < 1.0e-4,
                "la ruta por lote difiere de la ruta por cadena en el índice {i}"
            );
        }
    }

    #[test]
    fn test_world_matrices_batch_covers_every_entity() {
        let mut scene = SceneState::new();
        // La escena por defecto ya trae 4 entidades sin jerarquía.
        let p = scene.create_entity("P".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        scene.reparent(c, Some(p));

        let all = scene.compute_world_matrices();
        assert_eq!(
            all.len(),
            scene.entities.len(),
            "toda entidad debe tener matriz de mundo resuelta"
        );
        for ent in &scene.entities {
            assert!(all.contains_key(&ent.id), "falta la entidad {}", ent.id);
        }
    }

    #[test]
    fn reparent_a_padre_inexistente_no_crea_padre_fantasma() {
        let mut scene = SceneState::new();
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        assert!(!scene.reparent(c, Some(999_999)));
        assert_eq!(scene.get_entity(c).unwrap().parent, None);
        // Hijo inexistente: tampoco se anota en los hijos del padre.
        let p = scene.create_entity("P".into(), vec!["Transform".into()]);
        assert!(!scene.reparent(999_998, Some(p)));
        assert!(scene.get_entity(p).unwrap().children.is_empty());
    }

    #[test]
    fn delete_subtree_sigue_tambien_el_puntero_parent() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("P".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        // Inconsistencia importada: el hijo declara padre pero el
        // padre no lo lista en children.
        scene.get_entity_mut(c).unwrap().parent = Some(p);
        let removed = scene.delete_subtree(p);
        assert!(removed.contains(&p) && removed.contains(&c), "{removed:?}");
        assert!(scene.get_entity(c).is_none());
    }

    #[test]
    fn delete_subtree_indice_se_invalida_al_mutar_parent_por_api() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("P".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        let dummy = scene.create_entity("Dummy".into(), vec!["Transform".into()]);
        // Primera baja: construye el índice padre->hijos.
        assert_eq!(scene.delete_subtree(dummy), vec![dummy]);
        // Mutación de `parent` por la API con el índice ya vivo:
        // debe invalidarlo o el huérfano sobreviviría a la baja.
        scene.get_entity_mut(c).unwrap().parent = Some(p);
        let removed = scene.delete_subtree(p);
        assert!(removed.contains(&p) && removed.contains(&c), "{removed:?}");
        assert!(scene.get_entity(c).is_none());
    }

    #[test]
    fn delete_subtree_id_inexistente_borra_huerfanos_que_apuntan_a_el() {
        // Semántica del barrido anterior, conservada con el índice:
        // borrar un id que ya no existe limpia los huérfanos cuyo
        // `parent` apunta a él.
        let mut scene = SceneState::new();
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        scene.get_entity_mut(c).unwrap().parent = Some(999_999);
        let removed = scene.delete_subtree(999_999);
        assert_eq!(removed, vec![c]);
        assert!(scene.get_entity(c).is_none());
    }

    #[test]
    fn test_orphan_entity_is_treated_as_root_not_dropped() {
        // Un padre inexistente no debe hacer desaparecer al hijo de la escena.
        let mut scene = SceneState::new();
        let c = scene.create_entity("Huerfano".into(), vec!["Transform".into()]);
        scene.modify_transform(c, Some([7.0, 0.0, 0.0]), None, None);
        scene.get_entity_mut(c).unwrap().parent = Some(999_999);

        let all = scene.compute_world_matrices();
        assert!(all.contains_key(&c), "el huérfano debe seguir resolviéndose");
        let wp = scene.get_world_position(c);
        assert!((wp[0] - 7.0).abs() < 1.0e-4, "x = {}", wp[0]);
    }

    #[test]
    fn test_cyclic_hierarchy_does_not_hang() {
        // `reparent` rechaza ciclos, así que se fuerza uno a mano para probar la
        // red de seguridad: la resolución debe terminar, no colgarse.
        let mut scene = SceneState::new();
        let a = scene.create_entity("A".into(), vec!["Transform".into()]);
        let b = scene.create_entity("B".into(), vec!["Transform".into()]);
        scene.get_entity_mut(a).unwrap().parent = Some(b);
        scene.get_entity_mut(b).unwrap().parent = Some(a);

        let all = scene.compute_world_matrices();
        assert_eq!(all.len(), scene.entities.len());
        // Y la ruta por cadena también debe acotarse por MAX_HIERARCHY_DEPTH.
        let _ = scene.compute_world_matrix(a);
    }

    #[test]
    fn test_root_world_matrix_equals_local_matrix() {
        let mut scene = SceneState::new();
        let e = scene.create_entity("Raiz".into(), vec!["Transform".into()]);
        scene.modify_transform(e, Some([1.0, 2.0, 3.0]), Some([0.0, 45.0, 0.0]), Some([2.0, 2.0, 2.0]));

        let ent = scene.get_entity(e).unwrap();
        let expected = crate::math::mat4_from_trs_euler(
            ent.transform.position,
            ent.transform.rotation(),
            ent.transform.scale,
        );
        let actual = scene.compute_world_matrix(e);
        for i in 0..16 {
            assert!((expected[i] - actual[i]).abs() < 1.0e-5, "índice {i}");
        }
    }

    #[test]
    fn test_world_position_hierarchy() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c = scene.create_entity("Child".into(), vec!["Transform".into()]);
        scene.modify_transform(p, Some([10.0, 5.0, 0.0]), None, None);
        scene.modify_transform(c, Some([2.0, 1.0, 0.0]), None, None);
        scene.reparent(c, Some(p));

        let world_pos = scene.get_world_position(c);
        assert_eq!(world_pos, [12.0, 6.0, 0.0]);
    }

    #[test]
    fn test_insert_relative_drag_and_drop() {
        let mut scene = SceneState::new();
        let p = scene.create_entity("Parent".into(), vec!["Transform".into()]);
        let c1 = scene.create_entity("C1".into(), vec!["Transform".into()]);
        let c2 = scene.create_entity("C2".into(), vec!["Transform".into()]);
        let c3 = scene.create_entity("C3".into(), vec!["Transform".into()]);
        scene.reparent(c1, Some(p));
        scene.reparent(c2, Some(p));
        scene.reparent(c3, Some(p));

        assert_eq!(scene.get_entity(p).unwrap().children, vec![c1, c2, c3]);

        // Insertar c3 antes de c1 (subirlo al inicio de la lista de hermanos)
        assert!(scene.insert_relative(c3, c1, true));
        assert_eq!(scene.get_entity(p).unwrap().children, vec![c3, c1, c2]);

        // Insertar c3 después de c1 (bajarlo después de c1)
        assert!(scene.insert_relative(c3, c1, false));
        assert_eq!(scene.get_entity(p).unwrap().children, vec![c1, c3, c2]);

        // Prevención de ciclo: no se puede insertar un padre dentro de su hijo
        assert!(!scene.insert_relative(p, c1, true));
    }

    #[test]
    fn test_scene_serialization_and_canvas_ui() {
        let mut scene = SceneState::new();
        let canvas_id = scene.create_entity(
            "Main Canvas".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        let text_id = scene.create_entity(
            "Score Text".into(),
            vec!["Transform".into(), "RectTransform".into(), "Text".into()],
        );
        scene.reparent(text_id, Some(canvas_id));

        assert!(scene.get_entity(canvas_id).unwrap().canvas.is_some());
        assert!(scene.get_entity(text_id).unwrap().ui_text.is_some());

        let temp_path = std::env::temp_dir().join("test_scene.json");
        let temp_str = temp_path.to_str().unwrap();

        assert!(scene.save_to_json(temp_str).is_ok());

        let mut loaded_scene = SceneState::new();
        assert!(loaded_scene.load_from_json(temp_str).is_ok());

        assert_eq!(loaded_scene.entities.len(), scene.entities.len());
        let loaded_text = loaded_scene.get_entity(text_id).unwrap();
        assert_eq!(loaded_text.name, "Score Text");
        assert!(loaded_text.ui_text.is_some());
        assert_eq!(loaded_text.parent, Some(canvas_id));

        let _ = std::fs::remove_file(temp_path);
    }

    #[test]
    fn canvas_campos_p2_roundtrip() {
        // P2: camera / plane_distance / sorting_order sobreviven a
        // guardar + cargar; una escena vieja sin los campos carga con
        // los defaults (None / None / 0). P4: un sorting_order
        // NEGATIVO también sobrevive (el orden no es un rango 0..N).
        let mut scene = SceneState::new();
        let cam_id = scene.create_entity(
            "Cam".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        let canvas_id = scene.create_entity(
            "Main Canvas".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        let canvas_neg_id = scene.create_entity(
            "Canvas Atrás".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        {
            let canvas = scene.get_entity_mut(canvas_id).unwrap();
            let c = canvas.canvas.as_mut().unwrap();
            c.render_mode = MODO_CAMERA.into();
            c.camera = Some(cam_id);
            c.plane_distance = Some(2.5);
            c.sorting_order = 3;
        }
        {
            let canvas = scene.get_entity_mut(canvas_neg_id).unwrap();
            canvas.canvas.as_mut().unwrap().sorting_order = -2;
        }

        let temp_path = std::env::temp_dir().join("test_scene_canvas_p2.json");
        let temp_str = temp_path.to_str().unwrap();
        assert!(scene.save_to_json(temp_str).is_ok());

        let mut loaded = SceneState::new();
        assert!(loaded.load_from_json(temp_str).is_ok());
        let c = loaded
            .get_entity(canvas_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(c.render_mode, MODO_CAMERA);
        assert_eq!(c.camera, Some(cam_id));
        assert_eq!(c.plane_distance, Some(2.5));
        assert_eq!(c.sorting_order, 3);
        let c_neg = loaded
            .get_entity(canvas_neg_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(c_neg.sorting_order, -2);
        let _ = std::fs::remove_file(temp_path);

        // Escena vieja: el JSON del canvas no trae los campos nuevos.
        let viejo = serde_json::json!({
            "render_mode": "ScreenSpaceOverlay",
            "reference_resolution": [1920.0, 1080.0],
            "match_width_or_height": 0.5
        });
        let c_viejo: CanvasData = serde_json::from_value(viejo).unwrap();
        assert_eq!(c_viejo.camera, None);
        assert_eq!(c_viejo.plane_distance, None);
        assert_eq!(c_viejo.sorting_order, 0);
    }

    #[test]
    fn canvas_campos_p6_roundtrip() {
        // P6 (A2): World + referencia no estándar + match 0 y 1, y
        // sorting_order extremos sobreviven a guardar + cargar; una
        // escena v1 con campos INVÁLIDOS los CONSERVA en disco (la
        // migración no corre en v1 y guardar no normaliza: proteger
        // es trabajo del runtime — guarda del pase + resolver).
        let mut scene = SceneState::new();
        let canvas_w_id = scene.create_entity(
            "Canvas Mundo".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        let canvas_max_id = scene.create_entity(
            "Canvas Max".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        let canvas_min_id = scene.create_entity(
            "Canvas Min".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        let canvas_inv_id = scene.create_entity(
            "Canvas Inválido".into(),
            vec!["Transform".into(), "RectTransform".into(), "Canvas".into()],
        );
        {
            let c = scene
                .get_entity_mut(canvas_w_id)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.render_mode = MODO_WORLD.into();
            c.reference_resolution = [1280.0, 720.0];
            c.match_width_or_height = 0.0;
            c.sorting_order = 5;
        }
        {
            let c = scene
                .get_entity_mut(canvas_max_id)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.sorting_order = i32::MAX;
            c.match_width_or_height = 1.0;
        }
        {
            let c = scene
                .get_entity_mut(canvas_min_id)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.sorting_order = i32::MIN;
        }
        {
            // Cámara inexistente + distancia negativa + modo inválido:
            // en disco se conservan tal cual (v2, sin migración).
            let c = scene
                .get_entity_mut(canvas_inv_id)
                .unwrap()
                .canvas
                .as_mut()
                .unwrap();
            c.render_mode = MODO_CAMERA.into();
            c.camera = Some(9999);
            c.plane_distance = Some(-100.0);
        }

        let temp_path = std::env::temp_dir().join("test_scene_canvas_p6.json");
        let temp_str = temp_path.to_str().unwrap();
        assert!(scene.save_to_json(temp_str).is_ok());

        let mut loaded = SceneState::new();
        assert!(loaded.load_from_json(temp_str).is_ok());
        assert_eq!(loaded.ui_schema_version, 2);
        let cw = loaded
            .get_entity(canvas_w_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(cw.render_mode, MODO_WORLD);
        assert_eq!(cw.reference_resolution, [1280.0, 720.0]);
        assert_eq!(cw.match_width_or_height, 0.0);
        assert_eq!(cw.sorting_order, 5);
        let cmax = loaded
            .get_entity(canvas_max_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(cmax.sorting_order, i32::MAX);
        assert_eq!(cmax.match_width_or_height, 1.0);
        let cmin = loaded
            .get_entity(canvas_min_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(cmin.sorting_order, i32::MIN);
        let cinv = loaded
            .get_entity(canvas_inv_id)
            .unwrap()
            .canvas
            .as_ref()
            .unwrap();
        assert_eq!(cinv.camera, Some(9999));
        assert_eq!(cinv.plane_distance, Some(-100.0));
        let _ = std::fs::remove_file(temp_path);
    }

    #[test]
    fn camara_de_la_vista_regla_canonica() {
        // P2b: la seleccionada (activa con cámara) gana; si no apunta
        // a ninguna válida, la primera activa con cámara; si no hay
        // ninguna, None. OJO: SceneState::new() trae una escena por
        // defecto (Main Camera id 1), así que el test construye las
        // entidades a mano con EntityData::new.
        let mut a = EntityData::new(5, "A".into(), vec!["Transform".into(), "Camera".into()]);
        let b = EntityData::new(6, "B".into(), vec!["Transform".into(), "Camera".into()]);
        let ents = vec![a.clone(), b.clone()];
        assert_eq!(SceneState::camara_de_la_vista(&ents, Some(6)), Some(6));
        assert_eq!(SceneState::camara_de_la_vista(&ents, None), Some(5));
        assert_eq!(SceneState::camara_de_la_vista(&ents, Some(999)), Some(5));
        assert_eq!(SceneState::camara_de_la_vista(&[], None), None);
        a.active = false;
        let mut c = EntityData::new(7, "C".into(), vec!["Transform".into(), "Camera".into()]);
        c.active = false;
        let ents2 = vec![a, c];
        assert_eq!(SceneState::camara_de_la_vista(&ents2, Some(7)), None);
        assert_eq!(SceneState::camara_de_la_vista(&ents2, None), None);
        // P2c (pez Opus3-M1): la seleccionada inactiva y la
        // seleccionada activa sin cámara caen a la primera activa
        // con cámara.
        let mut d = EntityData::new(8, "D".into(), vec!["Transform".into(), "Camera".into()]);
        d.active = false;
        let e_sin_camara = EntityData::new(9, "E".into(), vec!["Transform".into()]);
        let ents3 = vec![d, e_sin_camara, b.clone()];
        assert_eq!(SceneState::camara_de_la_vista(&ents3, Some(8)), Some(6));
        assert_eq!(SceneState::camara_de_la_vista(&ents3, Some(9)), Some(6));
        assert_eq!(SceneState::camara_de_la_vista(&ents3, None), Some(6));
    }

    #[test]
    fn camara_principal_prioridad_tag_is_main_y_primera() {
        // La MainCamera no está primera: el tag manda sobre is_main y
        // sobre el orden de la lista.
        let primera = EntityData::new(1, "Primera".into(), vec!["Camera".into()]);
        let mut por_is_main = EntityData::new(2, "Marca".into(), vec!["Camera".into()]);
        por_is_main.camera.as_mut().unwrap().is_main = true;
        let mut por_tag = EntityData::new(3, "Principal".into(), vec!["Camera".into()]);
        por_tag.tag = TAG_CAMARA_PRINCIPAL.into();
        por_tag.camera.as_mut().unwrap().is_main = false;
        let ents = vec![primera, por_is_main, por_tag];

        assert_eq!(SceneState::camara_de_la_vista(&ents, None), Some(3));
        // Sin la etiquetada, manda is_main antes que el orden.
        assert_eq!(SceneState::camara_de_la_vista(&ents[..2], None), Some(2));
        assert_eq!(SceneState::camara_de_la_vista(&ents[..1], None), Some(1));
    }

    #[test]
    fn camara_principal_mayor_depth_gana_entre_maincamera() {
        // NeoFPS: SceneCamera (MainCamera, depth -10) + PlayerCamera
        // spawneada (MainCamera, depth 0): en Unity la de mayor
        // depth dibuja encima; la vista debe ser la del jugador.
        let mut fondo = EntityData::new(1, "SceneCamera".into(), vec!["Camera".into()]);
        fondo.tag = TAG_CAMARA_PRINCIPAL.into();
        fondo.camera.as_mut().unwrap().depth = -10.0;
        let mut jugador = EntityData::new(2, "PlayerCamera".into(), vec!["Camera".into()]);
        jugador.tag = TAG_CAMARA_PRINCIPAL.into();
        jugador.camera.as_mut().unwrap().depth = 0.0;
        let ents = vec![fondo, jugador];
        assert_eq!(SceneState::camara_de_la_vista(&ents, None), Some(2));
    }

    #[test]
    fn camara_principal_inactiva_no_gana_a_activa() {
        let mut tag_inactiva =
            EntityData::new(1, "Inactiva".into(), vec!["Camera".into()]);
        tag_inactiva.tag = TAG_CAMARA_PRINCIPAL.into();
        tag_inactiva.active = false;
        let mut activa_is_main =
            EntityData::new(2, "Marca".into(), vec!["Camera".into()]);
        activa_is_main.camera.as_mut().unwrap().is_main = true;
        let primera = EntityData::new(3, "Primera".into(), vec!["Camera".into()]);
        let ents = vec![tag_inactiva, activa_is_main, primera];

        assert_eq!(SceneState::camara_de_la_vista(&ents, None), Some(2));
        assert_eq!(SceneState::camara_de_la_vista(&ents[1..], None), Some(2));
        assert_eq!(SceneState::camara_de_la_vista(&ents[2..], None), Some(3));
    }

    #[test]
    fn camara_de_la_vista_respeta_principal_y_seleccion() {
        let mut principal =
            EntityData::new(10, "Principal".into(), vec!["Camera".into()]);
        principal.tag = TAG_CAMARA_PRINCIPAL.into();
        let seleccionada =
            EntityData::new(11, "Seleccionada".into(), vec!["Camera".into()]);
        let ents = vec![seleccionada, principal];
        // Sin selección manda la principal aunque no sea la primera.
        assert_eq!(SceneState::camara_de_la_vista(&ents, None), Some(10));
        // Una selección válida del editor sigue ganando.
        assert_eq!(SceneState::camara_de_la_vista(&ents, Some(11)), Some(11));
    }

    #[test]
    fn camara_nueva_no_nace_principal() {
        assert!(!CameraData::default().is_main);

        let arma = EntityData::new(
            1,
            "Weapon Camera".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        assert_eq!(arma.tag.as_str(), "Untagged");
        assert!(!arma.camera.as_ref().unwrap().is_main);

        let principal = EntityData::new(
            2,
            "Main Camera".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        assert_eq!(principal.tag.as_str(), TAG_CAMARA_PRINCIPAL);
        assert!(principal.camera.as_ref().unwrap().is_main);
    }

    #[test]
    fn parsear_escena_repara_tag_sin_is_main() {
        let mut entidad = EntityData::new(
            1,
            "Camara Importada".into(),
            vec!["Transform".into(), "Camera".into()],
        );
        entidad.tag = TAG_CAMARA_PRINCIPAL.into();
        entidad.camera.as_mut().unwrap().is_main = false;

        let mut valor = serde_json::to_value(&entidad).unwrap();
        valor["tag"] = serde_json::json!(TAG_CAMARA_PRINCIPAL);
        valor["camera"]["is_main"] = serde_json::json!(false);
        let escena = serde_json::json!({
            "ui_schema_version": 1,
            "entities": [valor],
        });
        let (_, ents) = parsear_escena(&escena.to_string()).unwrap();
        assert_eq!(ents.len(), 1);
        assert_eq!(ents[0].tag.as_str(), TAG_CAMARA_PRINCIPAL);
        assert!(ents[0].camera.as_ref().unwrap().is_main);

        // También en la rama de array desnudo.
        let mut valor_array = serde_json::to_value(&entidad).unwrap();
        valor_array["tag"] = serde_json::json!(TAG_CAMARA_PRINCIPAL);
        valor_array["camera"]["is_main"] = serde_json::json!(false);
        let (_, ents_array) =
            parsear_escena(&serde_json::to_string(&vec![valor_array]).unwrap()).unwrap();
        assert!(ents_array[0].camera.as_ref().unwrap().is_main);
    }

    #[test]
    fn parsear_escena_version_ui_tolerante_como_antes() {
        // Antes del parseo directo, la versión salía de un `Value`
        // con `as_u64`: null/string/float/negativo/>u32/objeto
        // caían a 0 sin tumbar la carga. El parseo directo a u32
        // convirtió eso en error de escena entera; se restaura la
        // tolerancia sin perder el parseo directo de entities.
        for (crudo, esperada) in [
            ("2", 2),
            ("0", 0),
            ("4294967295", u32::MAX),
            ("null", 0),
            ("\"2\"", 0),
            ("2.0", 0),
            ("-1", 0),
            ("4294967296", 0),
            ("true", 0),
            ("{}", 0),
            ("[]", 0),
        ] {
            let json = format!(r#"{{"ui_schema_version":{crudo},"entities":[]}}"#);
            let (version, ents) = parsear_escena(&json)
                .unwrap_or_else(|e| panic!("versión {crudo} no debe tumbar la carga: {e}"));
            assert_eq!(version, esperada, "versión cruda {crudo}");
            assert!(ents.is_empty());
        }
        // Sin campo: 0, como antes.
        let (version, _) = parsear_escena(r#"{"entities":[]}"#).unwrap();
        assert_eq!(version, 0);
    }

    #[test]
    fn guardar_crea_snapshot_de_la_version_anterior() {
        // Auditoría C9: al sobrescribir una escena queda su versión
        // anterior en <escena>.snapshots/, con poda a 10.
        let dir = std::env::temp_dir().join("glass_test_snapshot_c9");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Escena.scene.json");
        let path_str = path.to_string_lossy().to_string();

        let mut scene = SceneState::new();
        scene.create_entity("Uno".into(), vec![]);
        scene.save_to_json(&path_str).unwrap();
        let snap_dir = dir.join("Escena.scene.snapshots");
        assert!(!snap_dir.exists(), "sin versión previa no hay snapshot");

        scene.create_entity("Dos".into(), vec![]);
        scene.save_to_json(&path_str).unwrap();
        let snaps: Vec<_> = std::fs::read_dir(&snap_dir).unwrap().flatten().collect();
        assert_eq!(snaps.len(), 1);
        let contenido = std::fs::read_to_string(snaps[0].path()).unwrap();
        assert!(contenido.contains("Uno") && !contenido.contains("Dos"),
            "el snapshot guarda la versión ANTERIOR");

        // Poda: tras muchos guardados quedan como mucho 10.
        for i in 0..12 {
            scene.create_entity(format!("E{i}"), vec![]);
            scene.save_to_json(&path_str).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let snaps: Vec<_> = std::fs::read_dir(&snap_dir).unwrap().flatten().collect();
        assert!(snaps.len() <= 10, "poda a 10: {}", snaps.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_world_transform_converts_to_local_for_child() {
        // El padre está rotado 90 grados en Y y escalado x2. Escribir la
        // posición de mundo [0,0,-2] sobre el hijo debe guardar el offset LOCAL
        // [1,0,0], no el valor de mundo (que era el defecto original).
        let mut scene = SceneState::new();
        let p = scene.create_entity("P".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        scene.modify_transform(p, Some([0.0, 0.0, 0.0]), Some([0.0, 90.0, 0.0]), Some([2.0, 2.0, 2.0]));
        scene.reparent(c, Some(p));

        let world_rot = crate::math::euler_deg_to_quat([0.0, 90.0, 0.0]);
        assert!(scene.set_world_transform(c, [0.0, 0.0, -2.0], world_rot));

        let local = scene.get_entity(c).unwrap().transform.position;
        assert!(
            (local[0] - 1.0).abs() < 1.0e-4,
            "x = {} (local esperado 1)",
            local[0]
        );
        assert!(local[1].abs() < 1.0e-4, "y = {}", local[1]);
        assert!(local[2].abs() < 1.0e-4, "z = {}", local[2]);

        // Y al recomponer el mundo se recupera exactamente lo escrito.
        let back = scene.get_world_position(c);
        assert!(back[0].abs() < 1.0e-4, "world x = {}", back[0]);
        assert!(back[1].abs() < 1.0e-4, "world y = {}", back[1]);
        assert!((back[2] + 2.0).abs() < 1.0e-4, "world z = {}", back[2]);
    }

    #[test]
    fn set_world_transform_on_root_equals_local() {
        let mut scene = SceneState::new();
        let e = scene.create_entity("Raiz".into(), vec!["Transform".into()]);

        let rot = crate::math::euler_deg_to_quat([10.0, 20.0, 30.0]);
        assert!(scene.set_world_transform(e, [4.0, 5.0, 6.0], rot));

        let t = &scene.get_entity(e).unwrap().transform;
        assert!(t.position[0] - 4.0 < 1.0e-4 && 4.0 - t.position[0] < 1.0e-4);
        assert!(t.position[1] - 5.0 < 1.0e-4 && 5.0 - t.position[1] < 1.0e-4);
        assert!(t.position[2] - 6.0 < 1.0e-4 && 6.0 - t.position[2] < 1.0e-4);
    }

    #[test]
    fn rotation_quat_survives_a_script_round_trip() {
        // Contrato FFI: un script C# escribe un cuaternión y lo vuelve a leer.
        // Antes el puente convertía a Euler al escribir y de vuelta a cuaternión
        // al leer, así que una orientación compuesta acumulaba error y podía
        // saltar de rama en gimbal lock.
        let mut scene = SceneState::new();
        let e = scene.create_entity("Script".into(), vec!["Transform".into()]);

        // Cuaternión no trivial, ya normalizado.
        let q = crate::math::euler_deg_to_quat([23.0, -71.0, 44.0]);
        scene.set_world_transform(e, [1.0, 2.0, 3.0], q);

        let stored = scene.get_entity(e).unwrap().transform.rotation_quat();
        let dot = stored[0] * q[0] + stored[1] * q[1] + stored[2] * q[2] + stored[3] * q[3];
        assert!(
            (dot.abs() - 1.0).abs() < 1.0e-6,
            "el cuaternión no sobrevivió la ida y vuelta: dot = {dot}"
        );

        // Diez vueltas más no deben degradar la orientación (esto era lo que
        // fallaba con el rodeo por Euler).
        for _ in 0..10 {
            let cur = scene.get_entity(e).unwrap().transform.rotation_quat();
            scene.set_world_transform(e, [1.0, 2.0, 3.0], cur);
        }
        let after = scene.get_entity(e).unwrap().transform.rotation_quat();
        let drift = after[0] * q[0] + after[1] * q[1] + after[2] * q[2] + after[3] * q[3];
        assert!(
            (drift.abs() - 1.0).abs() < 1.0e-5,
            "la orientación derivó tras 10 vueltas: dot = {drift}"
        );
    }

    #[test]
    fn euler_setter_keeps_quaternion_in_sync() {
        let mut scene = SceneState::new();
        let e = scene.create_entity("Inspector".into(), vec!["Transform".into()]);

        // El Inspector escribe Euler; el cuaternión debe quedar coherente.
        scene.modify_transform(e, None, Some([0.0, 90.0, 0.0]), None);
        let q = scene.get_entity(e).unwrap().transform.rotation_quat();
        let expected = crate::math::euler_deg_to_quat([0.0, 90.0, 0.0]);
        let dot = q[0] * expected[0] + q[1] * expected[1] + q[2] * expected[2] + q[3] * expected[3];
        assert!((dot.abs() - 1.0).abs() < 1.0e-6, "dot = {dot}");

        // Y la vista Euler sigue siendo la que escribió el usuario.
        let view = scene.get_entity(e).unwrap().transform.rotation();
        assert!((view[1] - 90.0).abs() < 1.0e-3, "y = {}", view[1]);
    }

    #[test]
    fn transform_json_without_rotation_quat_still_loads() {
        // Compatibilidad: un `.scene.json` guardado antes de que existiera el
        // campo autoritativo no debe fallar al cargar, y no debe quedar con la
        // orientación en el cuaternión cero (que no es una rotación).
        let legacy = r#"{
            "position": [1.0, 2.0, 3.0],
            "rotation": [0.0, 45.0, 0.0],
            "scale": [1.0, 1.0, 1.0]
        }"#;

        let t: TransformData = serde_json::from_str(legacy).expect("transform antiguo debe cargar");

        let q = t.rotation_quat();
        assert!(
            q != [0.0, 0.0, 0.0, 0.0],
            "un cuaternión cero no es una rotación válida"
        );

        let expected = crate::math::euler_deg_to_quat([0.0, 45.0, 0.0]);
        let dot = q[0] * expected[0] + q[1] * expected[1] + q[2] * expected[2] + q[3] * expected[3];
        assert!((dot.abs() - 1.0).abs() < 1.0e-5, "dot = {dot}");
    }

    #[test]
    fn transform_json_round_trips_both_representations() {
        // Lo que se guarda debe poder recuperarse: si el cuaternión no se
        // serializa, la orientación autoritativa se pierde al guardar.
        let mut t = TransformData::default();
        t.set_rotation_quat(crate::math::euler_deg_to_quat([15.0, 160.0, -80.0]));

        let json = serde_json::to_string(&t).expect("debe serializar");
        assert!(
            json.contains("rotation_quat"),
            "el cuaternión autoritativo debe persistir: {json}"
        );

        let back: TransformData = serde_json::from_str(&json).expect("debe deserializar");
        let a = t.rotation_quat();
        let b = back.rotation_quat();
        let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
        assert!((dot.abs() - 1.0).abs() < 1.0e-6, "dot = {dot}");
    }

    // Rect [0,0,400,200] con padding [10,20,10,20] y spacing 10.
    // Hijos de tamaños conocidos (las posiciones iniciales no importan).
    fn rect_grupo() -> [f32; 4] {
        [0.0, 0.0, 400.0, 200.0]
    }
    fn hijos_grupo() -> Vec<[f32; 4]> {
        vec![[0.0, 0.0, 100.0, 40.0], [0.0, 0.0, 60.0, 30.0]]
    }
    fn grupo(dir: &str, align: &str) -> LayoutGroupData {
        LayoutGroupData {
            direction: dir.into(),
            spacing: 10.0,
            padding: [10.0, 20.0, 10.0, 20.0],
            alignment: align.into(),
            child_control_width: false,
            child_control_height: false,
            child_force_expand_width: false,
            child_force_expand_height: false,
        }
    }
    fn assert_rects(real: &[[f32; 4]], esperado: &[[f32; 4]]) {
        assert_eq!(real.len(), esperado.len(), "número de rects distinto");
        for (i, (r, e)) in real.iter().zip(esperado.iter()).enumerate() {
            for j in 0..4 {
                assert!(
                    (r[j] - e[j]).abs() < 1e-4,
                    "rect[{i}].{j} = {} != {}",
                    r[j],
                    e[j]
                );
            }
        }
    }

    #[test]
    fn layout_horizontal_9_posiciones() {
        // inner = 380x160; total = 100+60+10 = 170.
        // main: start=0, center=105, end=210.
        // cross (upper=start, middle=center, lower=end) sobre 160:
        //   hijo0(h=40): 0 / 60 / 120 ; hijo1(h=30): 0 / 65 / 130.
        let casos: &[(&str, [[f32; 4]; 2])] = &[
            ("upper_left",   [[10.0, 20.0, 100.0, 40.0], [120.0, 20.0, 60.0, 30.0]]),
            ("upper_center", [[115.0, 20.0, 100.0, 40.0], [225.0, 20.0, 60.0, 30.0]]),
            ("upper_right",  [[220.0, 20.0, 100.0, 40.0], [330.0, 20.0, 60.0, 30.0]]),
            ("middle_left",  [[10.0, 80.0, 100.0, 40.0], [120.0, 85.0, 60.0, 30.0]]),
            ("center",       [[115.0, 80.0, 100.0, 40.0], [225.0, 85.0, 60.0, 30.0]]),
            ("middle_right", [[220.0, 80.0, 100.0, 40.0], [330.0, 85.0, 60.0, 30.0]]),
            ("lower_left",   [[10.0, 140.0, 100.0, 40.0], [120.0, 150.0, 60.0, 30.0]]),
            ("lower_center", [[115.0, 140.0, 100.0, 40.0], [225.0, 150.0, 60.0, 30.0]]),
            ("lower_right",  [[220.0, 140.0, 100.0, 40.0], [330.0, 150.0, 60.0, 30.0]]),
        ];
        for (align, esperado) in casos {
            let real = layout_group_rects(rect_grupo(), &grupo("horizontal", align), &hijos_grupo());
            assert_rects(&real, esperado);
        }
    }

    #[test]
    fn layout_vertical_9_posiciones() {
        // inner = 380x160; main(vertical) = 160; total = 40+30+10 = 80.
        // main: start=0, center=40, end=80.
        // cross (left=start, center=center, right=end) sobre 380:
        //   hijo0(w=100): 0 / 140 / 280 ; hijo1(w=60): 0 / 160 / 320.
        let casos: &[(&str, [[f32; 4]; 2])] = &[
            ("upper_left",   [[10.0, 20.0, 100.0, 40.0], [10.0, 70.0, 60.0, 30.0]]),
            ("upper_center", [[150.0, 20.0, 100.0, 40.0], [170.0, 70.0, 60.0, 30.0]]),
            ("upper_right",  [[290.0, 20.0, 100.0, 40.0], [330.0, 70.0, 60.0, 30.0]]),
            ("middle_left",  [[10.0, 60.0, 100.0, 40.0], [10.0, 110.0, 60.0, 30.0]]),
            ("center",       [[150.0, 60.0, 100.0, 40.0], [170.0, 110.0, 60.0, 30.0]]),
            ("middle_right", [[290.0, 60.0, 100.0, 40.0], [330.0, 110.0, 60.0, 30.0]]),
            ("lower_left",   [[10.0, 100.0, 100.0, 40.0], [10.0, 150.0, 60.0, 30.0]]),
            ("lower_center", [[150.0, 100.0, 100.0, 40.0], [170.0, 150.0, 60.0, 30.0]]),
            ("lower_right",  [[290.0, 100.0, 100.0, 40.0], [330.0, 150.0, 60.0, 30.0]]),
        ];
        for (align, esperado) in casos {
            let real = layout_group_rects(rect_grupo(), &grupo("vertical", align), &hijos_grupo());
            assert_rects(&real, esperado);
        }
    }

    #[test]
    fn layout_alias_legados() {
        // "start"/"center"/"end" en horizontal deben reproducir el
        // comportamiento previo (mismo valor en ambos ejes).
        let g = rect_grupo();
        let h = hijos_grupo();
        let start = layout_group_rects(g, &grupo("horizontal", "start"), &h);
        assert_rects(&start, &[[10.0, 20.0, 100.0, 40.0], [120.0, 20.0, 60.0, 30.0]]);
        let center = layout_group_rects(g, &grupo("horizontal", "center"), &h);
        assert_rects(&center, &[[115.0, 80.0, 100.0, 40.0], [225.0, 85.0, 60.0, 30.0]]);
        let end = layout_group_rects(g, &grupo("horizontal", "end"), &h);
        assert_rects(&end, &[[220.0, 140.0, 100.0, 40.0], [330.0, 150.0, 60.0, 30.0]]);

        // Y lo mismo en vertical (bit a bit con el comportamiento previo).
        let v_start = layout_group_rects(g, &grupo("vertical", "start"), &h);
        assert_rects(&v_start, &[[10.0, 20.0, 100.0, 40.0], [10.0, 70.0, 60.0, 30.0]]);
        let v_center = layout_group_rects(g, &grupo("vertical", "center"), &h);
        assert_rects(&v_center, &[[150.0, 60.0, 100.0, 40.0], [170.0, 110.0, 60.0, 30.0]]);
        let v_end = layout_group_rects(g, &grupo("vertical", "end"), &h);
        assert_rects(&v_end, &[[290.0, 100.0, 100.0, 40.0], [330.0, 150.0, 60.0, 30.0]]);
    }

    #[test]
    fn layout_desconocido_igual_a_start() {
        let g = rect_grupo();
        let h = hijos_grupo();
        let desconocido = layout_group_rects(g, &grupo("horizontal", "lo_que_sea"), &h);
        let start = layout_group_rects(g, &grupo("horizontal", "start"), &h);
        assert_rects(&desconocido, &start);
        let desconocido_v = layout_group_rects(g, &grupo("vertical", "xyz"), &h);
        let start_v = layout_group_rects(g, &grupo("vertical", "start"), &h);
        assert_rects(&desconocido_v, &start_v);
    }

    #[test]
    fn resolver_alineacion_basico() {
        assert_eq!(resolver_alineacion("start", true), ("start", "start"));
        assert_eq!(resolver_alineacion("center", false), ("center", "center"));
        assert_eq!(resolver_alineacion("end", true), ("end", "end"));
        assert_eq!(resolver_alineacion("upper_left", true), ("start", "start"));
        assert_eq!(resolver_alineacion("upper_left", false), ("start", "start"));
        assert_eq!(resolver_alineacion("lower_right", true), ("end", "end"));
        assert_eq!(resolver_alineacion("lower_right", false), ("end", "end"));
        assert_eq!(resolver_alineacion("upper_right", true), ("end", "start"));
        assert_eq!(resolver_alineacion("upper_right", false), ("start", "end"));
        assert_eq!(resolver_alineacion("basura", true), ("start", "start"));
    }

    // ── V5b-1: Control Size + LayoutElement ──────────────────────────

    fn grupo_control(
        dir: &str,
        control_w: bool,
        control_h: bool,
        expand_w: bool,
        expand_h: bool,
    ) -> LayoutGroupData {
        LayoutGroupData {
            direction: dir.into(),
            spacing: 10.0,
            padding: [10.0, 20.0, 10.0, 20.0],
            alignment: "start".into(),
            child_control_width: control_w,
            child_control_height: control_h,
            child_force_expand_width: expand_w,
            child_force_expand_height: expand_h,
        }
    }

    fn elemento(
        min_w: Option<f32>,
        min_h: Option<f32>,
        pref_w: Option<f32>,
        pref_h: Option<f32>,
    ) -> LayoutElementData {
        LayoutElementData {
            min_width: min_w,
            min_height: min_h,
            preferred_width: pref_w,
            preferred_height: pref_h,
            flexible_width: 0.0,
            flexible_height: 0.0,
            ignore_layout: false,
        }
    }

    #[test]
    fn layout_control_width_toma_preferido() {
        // inner = 380x160; preferidos 80 y 120; total 80+120+10 = 210.
        let g = grupo_control("horizontal", true, false, false, false);
        let el0 = elemento(None, None, Some(80.0), None);
        let el1 = elemento(None, None, Some(120.0), None);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_rects(
            &out,
            &[[10.0, 20.0, 80.0, 40.0], [100.0, 20.0, 120.0, 30.0]],
        );
    }

    #[test]
    fn layout_control_height_y_cruzado_llena_interior() {
        // Vertical, control en ambos ejes: alto desde preferido, ancho =
        // todo el interior (380).
        let g = grupo_control("vertical", true, true, false, false);
        let el0 = elemento(None, None, None, Some(40.0));
        let el1 = elemento(None, None, None, Some(30.0));
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_rects(
            &out,
            &[[10.0, 20.0, 380.0, 40.0], [10.0, 70.0, 380.0, 30.0]],
        );
    }

    #[test]
    fn layout_force_expand_reparte_sobrante_a_partes_iguales() {
        // inner_main 380; preferidos 80+120 = 200; spacing 10; sobrante
        // 170 → 85 a cada hijo: 165 y 205.
        let g = grupo_control("horizontal", true, false, true, false);
        let el0 = elemento(None, None, Some(80.0), None);
        let el1 = elemento(None, None, Some(120.0), None);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_rects(
            &out,
            &[[10.0, 20.0, 165.0, 40.0], [185.0, 20.0, 205.0, 30.0]],
        );
    }

    #[test]
    fn layout_encoge_hacia_min_sin_bajar_de_min() {
        // Preferidos 300+200 = 500; disponible 370; mins 100 y 50
        // (suma 150 < 370): encoge proporcionalmente hacia min.
        // factor = (350-130)/350; tam0 = 100+200*factor = 225.7143;
        // tam1 = 50+150*factor = 144.2857.
        let g = grupo_control("horizontal", true, false, false, false);
        let el0 = elemento(Some(100.0), None, Some(300.0), None);
        let el1 = elemento(Some(50.0), None, Some(200.0), None);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[300.0, 40.0], [200.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_rects(
            &out,
            &[
                [10.0, 20.0, 225.7143, 40.0],
                [245.7143, 20.0, 144.2857, 30.0],
            ],
        );

        // Mins que suman más que lo disponible: todos quedan en su min
        // (y el bloque desborda, documentado).
        let el0b = elemento(Some(250.0), None, Some(300.0), None);
        let el1b = elemento(Some(200.0), None, Some(200.0), None);
        let out2 = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[300.0, 40.0], [200.0, 30.0]],
            &[Some(&el0b), Some(&el1b)],
        );
        assert_rects(
            &out2,
            &[[10.0, 20.0, 250.0, 40.0], [270.0, 20.0, 200.0, 30.0]],
        );
    }

    #[test]
    fn layout_ignore_layout_no_consume_espacio() {
        // Hijo 1 ignorado: conserva su rect y no consume spacing; solo
        // hay 1 spacing (entre el 0 y el 2).
        let g = grupo_control("horizontal", true, false, false, false);
        let el0 = elemento(None, None, Some(80.0), None);
        let mut el1 = elemento(None, None, Some(999.0), None);
        el1.ignore_layout = true;
        let el2 = elemento(None, None, Some(70.0), None);
        let hijos = [
            [0.0, 0.0, 100.0, 40.0],
            [0.0, 0.0, 60.0, 30.0],
            [0.0, 0.0, 50.0, 50.0],
        ];
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos,
            &[[80.0, 40.0], [999.0, 30.0], [70.0, 50.0]],
            &[Some(&el0), Some(&el1), Some(&el2)],
        );
        assert_rects(
            &out,
            &[
                [10.0, 20.0, 80.0, 40.0],
                [0.0, 0.0, 60.0, 30.0],
                [100.0, 20.0, 70.0, 50.0],
            ],
        );
    }

    #[test]
    fn layout_control_sin_control_identico_v5a() {
        // Los 4 flags en false y sin ignore_layout: byte a byte igual
        // que layout_group_rects, también con LayoutElement por defecto.
        let g = grupo_control("horizontal", false, false, false, false);
        let prefs = [[100.0, 40.0], [60.0, 30.0]];
        let esperado = layout_group_rects(rect_grupo(), &g, &hijos_grupo());
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &prefs,
            &[None, None],
        );
        assert_eq!(out, esperado);
        let el = LayoutElementData::default();
        let out2 = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &prefs,
            &[Some(&el), Some(&el)],
        );
        assert_eq!(out2, esperado);
    }

    #[test]
    fn preferidos_bottom_up_h_dentro_de_v() {
        // Árbol: raíz → VGroup → [HGroup → [ImgA, ImgB], ImgC].
        // ImgA pref [80,40], ImgB [120,40], HGroup [214,60] (alto
        // explícito 60), ImgC [100,50], VGroup [234,135], raíz [400,300].
        let mut gv = grupo_control("vertical", true, true, false, false);
        gv.spacing = 5.0;
        gv.padding = [10.0, 10.0, 10.0, 10.0];
        let mut gh = grupo_control("horizontal", true, true, false, false);
        gh.spacing = 4.0;
        gh.padding = [5.0, 5.0, 5.0, 5.0];
        let el_h = elemento(None, None, None, Some(60.0));
        let el_a = elemento(None, None, Some(80.0), None);
        let el_b = elemento(None, None, Some(120.0), None);
        let el_c = elemento(None, None, None, Some(50.0));
        let entradas = vec![
            EntradaPreferido {
                padre: None,
                hijos: &[1],
                activo: true,
                rect_actual: [0.0, 0.0, 400.0, 300.0],
                layout_group: None,
                layout_element: None,
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(0),
                hijos: &[2, 5],
                activo: true,
                rect_actual: [0.0, 0.0, 400.0, 300.0],
                layout_group: Some(&gv),
                layout_element: None,
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(1),
                hijos: &[3, 4],
                activo: true,
                rect_actual: [0.0, 0.0, 200.0, 60.0],
                layout_group: Some(&gh),
                layout_element: Some(&el_h),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(2),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 50.0, 40.0],
                layout_group: None,
                layout_element: Some(&el_a),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(2),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 50.0, 40.0],
                layout_group: None,
                layout_element: Some(&el_b),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(1),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 100.0, 30.0],
                layout_group: None,
                layout_element: Some(&el_c),
                texto: None,
                grid_layout: None,
            },
        ];
        let medir = |_t: &str, _tam: f32, _max: f32, _ls: f32| (0.0, 0.0);
        let pref = calcular_preferidos_bottom_up(&entradas, &medir);
        assert_eq!(pref[0], [400.0, 300.0]);
        assert_eq!(pref[1], [234.0, 135.0]);
        assert_eq!(pref[2], [214.0, 60.0]);
        assert_eq!(pref[3], [80.0, 40.0]);
        assert_eq!(pref[4], [120.0, 40.0]);
        assert_eq!(pref[5], [100.0, 50.0]);
    }

    #[test]
    fn preferidos_texto_usa_medidor_y_min_limita() {
        // Medidor falso: ancho = len * tam * 0.5, alto = tam * 1.2.
        let medir = |t: &str, tam: f32, _max: f32, _ls: f32| {
            (t.len() as f32 * tam * 0.5, tam * 1.2)
        };
        let el_min = elemento(Some(100.0), None, Some(50.0), None);
        let entradas = vec![
            EntradaPreferido {
                padre: None,
                hijos: &[1, 2],
                activo: true,
                rect_actual: [0.0, 0.0, 400.0, 300.0],
                layout_group: None,
                layout_element: None,
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(0),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 10.0, 10.0],
                layout_group: None,
                layout_element: None,
                texto: Some(("Hola", 20.0, 0.0)),
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(0),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 10.0, 10.0],
                layout_group: None,
                layout_element: Some(&el_min),
                texto: Some(("Hola", 20.0, 0.0)),
                grid_layout: None,
            },
        ];
        let pref = calcular_preferidos_bottom_up(&entradas, &medir);
        // "Hola" a 20: ancho 4*20*0.5 = 40, alto 20*1.2 = 24.
        assert_eq!(pref[1], [40.0, 24.0]);
        // Preferido explícito 50, pero min 100 manda.
        assert_eq!(pref[2], [100.0, 24.0]);
    }

    // ---- V5b-2: flexible, mínimos, contenido y fitter ----

    fn elemento_flex(
        pref_w: Option<f32>,
        pref_h: Option<f32>,
        flex_w: f32,
        flex_h: f32,
    ) -> LayoutElementData {
        LayoutElementData {
            min_width: None,
            min_height: None,
            preferred_width: pref_w,
            preferred_height: pref_h,
            flexible_width: flex_w,
            flexible_height: flex_h,
            ignore_layout: false,
        }
    }

    fn cerca(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn flexible_reparte_sobrante_en_proporcion_a_pesos() {
        // Grupo horizontal, control + expand en ancho. inner_main = 380,
        // preferidos 80 y 120, spacing 10: disponible 370, sobrante 170.
        // Pesos 1:2 → 170/3 y 340/3.
        let g = grupo_control("horizontal", true, false, true, false);
        let el0 = elemento_flex(Some(80.0), None, 1.0, 0.0);
        let el1 = elemento_flex(Some(120.0), None, 2.0, 0.0);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert!(cerca(out[0][2], 80.0 + 170.0 / 3.0), "w0 = {}", out[0][2]);
        assert!(cerca(out[1][2], 120.0 + 340.0 / 3.0), "w1 = {}", out[1][2]);
        assert!(cerca(out[0][0], 10.0), "x0 = {}", out[0][0]);
        assert!(
            cerca(out[1][0], 10.0 + (80.0 + 170.0 / 3.0) + 10.0),
            "x1 = {}",
            out[1][0]
        );
    }

    #[test]
    fn flexible_sin_expand_no_reparte() {
        // Mismo reparto sin force-expand: los tamaños quedan en preferido.
        let g = grupo_control("horizontal", true, false, false, false);
        let el0 = elemento_flex(Some(80.0), None, 1.0, 0.0);
        let el1 = elemento_flex(Some(120.0), None, 2.0, 0.0);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_eq!(out[0], [10.0, 20.0, 80.0, 40.0]);
        assert_eq!(out[1], [100.0, 20.0, 120.0, 30.0]);
    }

    #[test]
    fn flexible_cero_en_todos_reparte_a_partes_iguales() {
        // Sin pesos: comportamiento V5b-1 intacto (sobrante 170 / 2 = 85).
        let g = grupo_control("horizontal", true, false, true, false);
        let el0 = elemento_flex(Some(80.0), None, 0.0, 0.0);
        let el1 = elemento_flex(Some(120.0), None, 0.0, 0.0);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_eq!(out[0], [10.0, 20.0, 165.0, 40.0]);
        assert_eq!(out[1], [185.0, 20.0, 205.0, 30.0]);
    }

    #[test]
    fn flexible_negativo_se_trata_como_cero() {
        // Peso -5 en el primero: solo el segundo (peso 2) recibe sobrante.
        let g = grupo_control("horizontal", true, false, true, false);
        let el0 = elemento_flex(Some(80.0), None, -5.0, 0.0);
        let el1 = elemento_flex(Some(120.0), None, 2.0, 0.0);
        let out = layout_group_rects_control(
            rect_grupo(),
            &g,
            &hijos_grupo(),
            &[[80.0, 40.0], [120.0, 30.0]],
            &[Some(&el0), Some(&el1)],
        );
        assert_eq!(out[0], [10.0, 20.0, 80.0, 40.0]);
        assert_eq!(out[1], [100.0, 20.0, 290.0, 30.0]);
    }

    #[test]
    fn minimos_bottom_up_agrega_minimos() {
        // Mismo árbol que preferidos_bottom_up_h_dentro_de_v, con mínimos:
        // ImgA min_w 50, ImgB min_w 60, ImgC min_h 30, HGroup min_h 40.
        let mut gv = grupo_control("vertical", true, true, false, false);
        gv.spacing = 5.0;
        gv.padding = [10.0, 10.0, 10.0, 10.0];
        let mut gh = grupo_control("horizontal", true, true, false, false);
        gh.spacing = 4.0;
        gh.padding = [5.0, 5.0, 5.0, 5.0];
        let el_h = LayoutElementData {
            min_width: None,
            min_height: Some(40.0),
            preferred_width: None,
            preferred_height: Some(60.0),
            flexible_width: 0.0,
            flexible_height: 0.0,
            ignore_layout: false,
        };
        let el_a = LayoutElementData {
            min_width: Some(50.0),
            min_height: None,
            preferred_width: Some(80.0),
            preferred_height: None,
            flexible_width: 0.0,
            flexible_height: 0.0,
            ignore_layout: false,
        };
        let el_b = LayoutElementData {
            min_width: Some(60.0),
            min_height: None,
            preferred_width: Some(120.0),
            preferred_height: None,
            flexible_width: 0.0,
            flexible_height: 0.0,
            ignore_layout: false,
        };
        let el_c = LayoutElementData {
            min_width: None,
            min_height: Some(30.0),
            preferred_width: None,
            preferred_height: Some(50.0),
            flexible_width: 0.0,
            flexible_height: 0.0,
            ignore_layout: false,
        };
        let entradas = vec![
            EntradaPreferido {
                padre: None,
                hijos: &[1],
                activo: true,
                rect_actual: [0.0, 0.0, 400.0, 300.0],
                layout_group: None,
                layout_element: None,
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(0),
                hijos: &[2, 5],
                activo: true,
                rect_actual: [0.0, 0.0, 400.0, 300.0],
                layout_group: Some(&gv),
                layout_element: None,
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(1),
                hijos: &[3, 4],
                activo: true,
                rect_actual: [0.0, 0.0, 200.0, 60.0],
                layout_group: Some(&gh),
                layout_element: Some(&el_h),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(2),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 50.0, 40.0],
                layout_group: None,
                layout_element: Some(&el_a),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(2),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 50.0, 40.0],
                layout_group: None,
                layout_element: Some(&el_b),
                texto: None,
                grid_layout: None,
            },
            EntradaPreferido {
                padre: Some(1),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 100.0, 30.0],
                layout_group: None,
                layout_element: Some(&el_c),
                texto: None,
                grid_layout: None,
            },
        ];
        let medir = |_t: &str, _tam: f32, _max: f32, _ls: f32| (0.0, 0.0);
        let min = calcular_minimos_bottom_up(&entradas, &medir);
        // Hojas: solo su mínimo explícito por eje.
        assert_eq!(min[3], [50.0, 0.0]);
        assert_eq!(min[4], [60.0, 0.0]);
        assert_eq!(min[5], [0.0, 30.0]);
        // HGroup: ancho 50+60+4+10 = 124; alto explícito 40.
        assert_eq!(min[2], [124.0, 40.0]);
        // VGroup: alto 40+30+5+20 = 95; ancho máx(124, 0)+20 = 144.
        assert_eq!(min[1], [144.0, 95.0]);
        // Raíz sin grupo ni mínimo: (0,0).
        assert_eq!(min[0], [0.0, 0.0]);
    }

    #[test]
    fn minimos_grupo_vacio_es_solo_padding() {
        let g = grupo_control("horizontal", false, false, false, false);
        let entradas = vec![EntradaPreferido {
            padre: None,
            hijos: &[],
            activo: true,
            rect_actual: [0.0, 0.0, 400.0, 200.0],
            layout_group: Some(&g),
            layout_element: None,
            texto: None,
            grid_layout: None,
        }];
        let medir = |_t: &str, _tam: f32, _max: f32, _ls: f32| (0.0, 0.0);
        // Padding [10,20,10,20]: mínimo [20,40]; preferido = rect.
        assert_eq!(calcular_minimos_bottom_up(&entradas, &medir)[0], [20.0, 40.0]);
        assert_eq!(
            calcular_preferidos_bottom_up(&entradas, &medir)[0],
            [400.0, 200.0]
        );
    }

    #[test]
    fn ajustar_fitter_respeta_modos_por_eje() {
        let f = ContentSizeFitterData {
            horizontal_fit: "preferred".into(),
            vertical_fit: "min".into(),
        };
        assert_eq!(
            ajustar_fitter([5.0, 7.0, 100.0, 50.0], &f, [140.0, 70.0], [230.0, 80.0]),
            [5.0, 7.0, 230.0, 70.0]
        );
        let ninguno = ContentSizeFitterData::default();
        assert_eq!(
            ajustar_fitter([5.0, 7.0, 100.0, 50.0], &ninguno, [140.0, 70.0], [230.0, 80.0]),
            [5.0, 7.0, 100.0, 50.0]
        );
        // Valores desconocidos caen a none.
        let raro = ContentSizeFitterData {
            horizontal_fit: "expand".into(),
            vertical_fit: "".into(),
        };
        assert_eq!(
            ajustar_fitter([5.0, 7.0, 100.0, 50.0], &raro, [140.0, 70.0], [230.0, 80.0]),
            [5.0, 7.0, 100.0, 50.0]
        );
        assert_eq!(resolver_ajuste("min"), ModoAjuste::Minimo);
        assert_eq!(resolver_ajuste("preferred"), ModoAjuste::Preferido);
        assert_eq!(resolver_ajuste("none"), ModoAjuste::Ninguno);
        assert_eq!(resolver_ajuste("otra"), ModoAjuste::Ninguno);
    }

    #[test]
    fn fitter_serde_parcial_usa_none() {
        let f: ContentSizeFitterData =
            serde_json::from_str(r#"{"horizontal_fit":"preferred"}"#).unwrap();
        assert_eq!(f.horizontal_fit, "preferred");
        assert_eq!(f.vertical_fit, "none");
        let f2 = ContentSizeFitterData::default();
        assert_eq!(f2.horizontal_fit, "none");
        assert_eq!(f2.vertical_fit, "none");
    }

    #[test]
    fn desplazamiento_negrita_es_cinco_por_ciento_con_minimo() {
        assert!((desplazamiento_negrita(20.0) - 1.0).abs() < 1e-6);
        assert!((desplazamiento_negrita(4.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn ui_text_data_serde_parcial_usa_defecto() {
        let t: UITextData =
            serde_json::from_str(r#"{"text":"Hola","font_size":18.0,"color":[1,1,1,1]}"#).unwrap();
        assert!(!t.bold && !t.italic && !t.auto_size);
        assert_eq!(t.min_size, 10.0);
        assert_eq!(t.max_size, 0.0);
        assert_eq!(t.align, "Left");
    }

    #[test]
    fn ui_image_data_serde_parcial_usa_defecto() {
        let img: UIImageData =
            serde_json::from_str(
                r#"{"sprite":"textures/checker.png","color":[1,1,1,1],"preserve_aspect":false}"#,
            )
            .unwrap();
        assert_eq!(img.image_type, "Simple");
        assert_eq!(img.border, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(img.fill_amount, 1.0);
        assert_eq!(img.fill_method, "Horizontal");
        assert_eq!(img.fill_origin, 0);
    }

    #[test]
    fn resolver_tipo_imagen_desconocido_es_simple() {
        assert_eq!(resolver_tipo_imagen("Simple"), TipoImagen::Simple);
        assert_eq!(resolver_tipo_imagen("Sliced"), TipoImagen::Sliced);
        assert_eq!(resolver_tipo_imagen("Tiled"), TipoImagen::Tiled);
        assert_eq!(resolver_tipo_imagen("Filled"), TipoImagen::Filled);
        assert_eq!(resolver_tipo_imagen("Radial360"), TipoImagen::Simple);
        assert_eq!(resolver_tipo_imagen(""), TipoImagen::Simple);
    }

    #[test]
    fn resolver_metodo_relleno_radial_cae_a_horizontal() {
        assert_eq!(
            resolver_metodo_relleno("Horizontal"),
            MetodoRelleno::Horizontal
        );
        assert_eq!(
            resolver_metodo_relleno("Vertical"),
            MetodoRelleno::Vertical
        );
        assert_eq!(
            resolver_metodo_relleno("Radial90"),
            MetodoRelleno::Horizontal
        );
        assert_eq!(
            resolver_metodo_relleno("Radial360"),
            MetodoRelleno::Horizontal
        );
    }

    #[test]
    fn resolver_transicion_boton_desconocida_es_none() {
        assert_eq!(
            resolver_transicion_boton("None"),
            TransicionBoton::Ninguna
        );
        assert_eq!(
            resolver_transicion_boton("ColorTint"),
            TransicionBoton::TinteColor
        );
        assert_eq!(
            resolver_transicion_boton("SpriteSwap"),
            TransicionBoton::CambioSprite
        );
        assert_eq!(
            resolver_transicion_boton("Animation"),
            TransicionBoton::Animacion
        );
        assert_eq!(resolver_transicion_boton("Wobble"), TransicionBoton::Ninguna);
        assert_eq!(resolver_transicion_boton(""), TransicionBoton::Ninguna);
    }

    #[test]
    fn color_block_defecto_es_azul_legado() {
        let c = UIColorBlockData::default();
        assert_eq!(c.normal, [0.25, 0.55, 0.85, 1.0]);
        assert_eq!(c.highlighted, [0.35, 0.65, 0.95, 1.0]);
        assert_eq!(c.pressed, [0.15, 0.45, 0.75, 1.0]);
        assert_eq!(c.selected, [0.35, 0.65, 0.95, 1.0]);
        assert_eq!(c.disabled, [0.5, 0.5, 0.5, 0.5]);
        assert_eq!(c.color_multiplier, 1.0);
        assert_eq!(c.fade_duration, 0.1);
    }

    #[test]
    fn ui_button_data_serde_parcial_usa_defecto() {
        let b: UIButtonData = serde_json::from_value(serde_json::json!({
            "interactable": true,
            "target_graphic_color": [1.0, 0.0, 0.0, 1.0],
            "on_click_action": "saludar"
        }))
        .unwrap();
        assert_eq!(b.transition, "None");
        assert_eq!(b.colors, UIColorBlockData::default());
        assert_eq!(b.style_extra, "");
    }

    #[test]
    fn resolver_tipo_contenido_desconocido_es_estandar() {
        assert_eq!(
            resolver_tipo_contenido("Standard"),
            TipoContenido::Estandar
        );
        assert_eq!(
            resolver_tipo_contenido("IntegerNumber"),
            TipoContenido::Entero
        );
        assert_eq!(
            resolver_tipo_contenido("DecimalNumber"),
            TipoContenido::Decimal
        );
        assert_eq!(
            resolver_tipo_contenido("Password"),
            TipoContenido::Contrasena
        );
        assert_eq!(resolver_tipo_contenido("Pin"), TipoContenido::Pin);
        assert_eq!(
            resolver_tipo_contenido("Wobble"),
            TipoContenido::Estandar
        );
        assert_eq!(resolver_tipo_contenido(""), TipoContenido::Estandar);
    }

    #[test]
    fn validar_texto_input_filtra_por_tipo() {
        assert_eq!(
            validar_texto_input("12a34", "IntegerNumber", 0),
            "1234"
        );
        assert_eq!(
            validar_texto_input("-12.5.6", "DecimalNumber", 0),
            "-12.56"
        );
        assert_eq!(validar_texto_input("12a", "DecimalNumber", 0), "12");
        assert_eq!(
            validar_texto_input("a1!b2", "Alphanumeric", 0),
            "a1b2"
        );
        assert_eq!(
            validar_texto_input("Ana María-O'Neil 3", "Name", 0),
            "Ana María-O'Neil "
        );
        assert_eq!(
            validar_texto_input("a b@c.d-e_f+g", "EmailAddress", 0),
            "ab@c.d-e_f+g"
        );
        assert_eq!(validar_texto_input("1234a", "Pin", 0), "1234");
        assert_eq!(
            validar_texto_input("todo vale!", "Standard", 0),
            "todo vale!"
        );
        assert_eq!(
            validar_texto_input("todo vale!", "Password", 0),
            "todo vale!"
        );
        assert_eq!(
            validar_texto_input("todo vale!", "Custom", 0),
            "todo vale!"
        );
        assert_eq!(
            validar_texto_input("todo vale!", "Autocorrected", 0),
            "todo vale!"
        );
    }

    #[test]
    fn validar_texto_input_trunca_al_limite() {
        assert_eq!(validar_texto_input("123456", "Standard", 3), "123");
        assert_eq!(
            validar_texto_input("12a34", "IntegerNumber", 3),
            "123"
        );
        assert_eq!(
            validar_texto_input("123456", "Standard", 0),
            "123456"
        );
        assert_eq!(
            validar_texto_input("123456", "Standard", -1),
            "123456"
        );
        // Trunca por caracteres Unicode, no por bytes.
        assert_eq!(validar_texto_input("aéiou", "Standard", 3), "aéi");
    }

    #[test]
    fn ui_input_field_data_serde_parcial_usa_defecto() {
        let c: UIInputFieldData = serde_json::from_value(serde_json::json!({
            "text": "hola",
            "placeholder": "Escribe..."
        }))
        .unwrap();
        assert_eq!(c.content_type, "Standard");
        assert_eq!(c.character_limit, 0);
        assert_eq!(c.font_size, 18.0);
    }

    #[test]
    fn ui_toggle_data_serde_parcial_usa_defecto() {
        let c: UIToggleData =
            serde_json::from_value(serde_json::json!({ "is_on": true })).unwrap();
        assert!(c.is_on);
        assert_eq!(c.graphic, "");
        assert_eq!(c.group, None);
    }

    #[test]
    fn ui_toggle_group_data_serde_parcial_usa_defecto() {
        let c: UIToggleGroupData =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(!c.allow_switch_off);
    }

    #[test]
    fn ui_slider_data_serde_parcial_usa_defecto() {
        let s: UISliderData =
            serde_json::from_value(serde_json::json!({"value": 0.5})).unwrap();
        assert_eq!(s.min_value, 0.0);
        assert_eq!(s.max_value, 1.0);
        assert_eq!(s.value, 0.5);
        assert!(!s.whole_numbers);
        assert_eq!(s.direction, "LeftToRight");
        assert_eq!(s.fill_color, [0.2, 0.7, 0.3, 1.0]);
        assert_eq!(s.handle_color, [0.95, 0.95, 0.95, 1.0]);
    }

    #[test]
    fn ui_slider_data_serde_vacio_usa_defecto() {
        let s: UISliderData =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(s.min_value, 0.0);
        assert_eq!(s.max_value, 1.0);
        assert_eq!(s.value, 0.0);
        assert_eq!(s.direction, "LeftToRight");
    }

    fn slider(min: f32, max: f32, valor: f32) -> UISliderData {
        UISliderData {
            min_value: min,
            max_value: max,
            value: valor,
            ..Default::default()
        }
    }

    #[test]
    fn normalizar_slider_clampa_a_cero_uno() {
        assert_eq!(normalizar_slider(&slider(0.0, 10.0, 5.0)), 0.5);
        assert_eq!(normalizar_slider(&slider(0.0, 10.0, -3.0)), 0.0);
        assert_eq!(normalizar_slider(&slider(0.0, 10.0, 99.0)), 1.0);
        assert_eq!(normalizar_slider(&slider(5.0, 5.0, 5.0)), 0.0);
        assert_eq!(normalizar_slider(&slider(10.0, 0.0, 5.0)), 0.0);
    }

    #[test]
    fn valor_slider_desde_puntero_horizontal() {
        let s = slider(0.0, 1.0, 0.0);
        let rect = [100.0, 50.0, 160.0, 20.0];
        assert_eq!(valor_slider_desde_puntero(&s, rect, 100.0, 60.0), 0.0);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 180.0, 60.0), 0.5);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 260.0, 60.0), 1.0);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 0.0, 60.0), 0.0);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 999.0, 60.0), 1.0);
    }

    #[test]
    fn valor_slider_desde_puntero_derecha_a_izquierda() {
        let s = {
            let mut s = slider(0.0, 1.0, 0.0);
            s.direction = "RightToLeft".to_string();
            s
        };
        let rect = [100.0, 50.0, 160.0, 20.0];
        assert_eq!(valor_slider_desde_puntero(&s, rect, 100.0, 60.0), 1.0);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 180.0, 60.0), 0.5);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 260.0, 60.0), 0.0);
    }

    #[test]
    fn valor_slider_desde_puntero_vertical_abajo_arriba() {
        let s = {
            let mut s = slider(0.0, 1.0, 0.0);
            s.direction = "BottomToTop".to_string();
            s
        };
        let rect = [100.0, 50.0, 20.0, 160.0];
        // El eje Y crece hacia abajo: arriba del todo es el máximo.
        assert_eq!(valor_slider_desde_puntero(&s, rect, 110.0, 50.0), 1.0);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 110.0, 130.0), 0.5);
        assert_eq!(valor_slider_desde_puntero(&s, rect, 110.0, 210.0), 0.0);
    }

    #[test]
    fn valor_slider_numeros_enteros_redondea() {
        let mut s = slider(0.0, 10.0, 0.0);
        s.whole_numbers = true;
        assert_eq!(valor_slider_desde_fraccion(&s, 0.36), 4.0);
        assert_eq!(valor_slider_desde_fraccion(&s, 0.34), 3.0);
        let mut v = slider(0.0, 10.0, 0.0);
        v.whole_numbers = true;
        fijar_valor_slider(&mut v, 3.6);
        assert_eq!(v.value, 4.0);
        fijar_valor_slider(&mut v, 99.0);
        assert_eq!(v.value, 10.0);
        fijar_valor_slider(&mut v, -5.0);
        assert_eq!(v.value, 0.0);
    }

    #[test]
    fn resolver_direccion_slider_desconocida_es_izquierda_derecha() {
        assert_eq!(
            resolver_direccion_slider("LeftToRight"),
            DireccionSlider::IzquierdaDerecha
        );
        assert_eq!(
            resolver_direccion_slider("TopToBottom"),
            DireccionSlider::ArribaAbajo
        );
        assert_eq!(
            resolver_direccion_slider("Inventada"),
            DireccionSlider::IzquierdaDerecha
        );
        assert!(!direccion_slider_es_horizontal(
            DireccionSlider::AbajoArriba
        ));
    }

    #[test]
    fn ui_scrollbar_data_serde_parcial_usa_defecto() {
        let s: UIScrollbarData =
            serde_json::from_value(serde_json::json!({"value": 0.5})).unwrap();
        assert_eq!(s.value, 0.5);
        assert_eq!(s.size, 0.1);
        assert_eq!(s.number_of_steps, 0);
        assert_eq!(s.direction, "BottomToTop");
        assert_eq!(s.handle_color, [0.9, 0.9, 0.9, 1.0]);
    }

    #[test]
    fn ui_scrollbar_data_serde_vacio_usa_defecto() {
        let s: UIScrollbarData =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(s.value, 0.0);
        assert_eq!(s.size, 0.1);
        assert_eq!(s.direction, "BottomToTop");
    }

    fn scrollbar(valor: f32, tamano: f32, pasos: i32, direccion: &str) -> UIScrollbarData {
        UIScrollbarData {
            value: valor,
            size: tamano,
            number_of_steps: pasos,
            direction: direccion.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn rect_asa_scrollbar_cuatro_direcciones() {
        // L→R: value 0, size 0.25 → asa [100,50,40,20].
        let s = scrollbar(0.0, 0.25, 0, "LeftToRight");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 160.0, 20.0]),
            [100.0, 50.0, 40.0, 20.0]
        );
        // L→R: value 1 → asa al final.
        let s = scrollbar(1.0, 0.25, 0, "LeftToRight");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 160.0, 20.0]),
            [220.0, 50.0, 40.0, 20.0]
        );
        // R→L: value 0 → asa a la derecha.
        let s = scrollbar(0.0, 0.25, 0, "RightToLeft");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 160.0, 20.0]),
            [220.0, 50.0, 40.0, 20.0]
        );
        // B→T: value 0, size 0.25 → asa abajo [100,170,20,40].
        let s = scrollbar(0.0, 0.25, 0, "BottomToTop");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 20.0, 160.0]),
            [100.0, 170.0, 20.0, 40.0]
        );
        // T→B: value 0 → asa arriba.
        let s = scrollbar(0.0, 0.25, 0, "TopToBottom");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 20.0, 160.0]),
            [100.0, 50.0, 20.0, 40.0]
        );
        // B→T: value 0.5, size 0.2 → asa centrada: inicio 0.5*0.8*160
        // = 64 → y = 114, largo 32.
        let s = scrollbar(0.5, 0.2, 0, "BottomToTop");
        assert_eq!(
            rect_asa_scrollbar(&s, [100.0, 50.0, 20.0, 160.0]),
            [100.0, 114.0, 20.0, 32.0]
        );
    }

    #[test]
    fn valor_scrollbar_desde_puntero_centra_el_asa() {
        let s = scrollbar(0.0, 0.25, 0, "LeftToRight");
        let rect = [100.0, 50.0, 160.0, 20.0];
        // Puntero en el centro de la pista → el centro del asa va ahí:
        // value = (0.5 − 0.125)/0.75 = 0.5.
        assert_eq!(valor_scrollbar_desde_puntero(&s, rect, 180.0, 60.0), 0.5);
        // Puntero en el borde izquierdo → value 0.
        assert_eq!(valor_scrollbar_desde_puntero(&s, rect, 100.0, 60.0), 0.0);
        // Puntero en el borde derecho → value 1.
        assert_eq!(valor_scrollbar_desde_puntero(&s, rect, 260.0, 60.0), 1.0);
    }

    #[test]
    fn salto_pagina_scrollbar_avanza_una_pagina() {
        let s = scrollbar(0.0, 0.25, 0, "LeftToRight");
        let rect = [100.0, 50.0, 160.0, 20.0];
        // Clic más allá del asa (asa 100–140): +0.25.
        assert_eq!(salto_pagina_scrollbar(&s, rect, 210.0, 60.0), 0.25);
        // Clic sobre el asa: sin cambio.
        assert_eq!(salto_pagina_scrollbar(&s, rect, 120.0, 60.0), 0.0);
        // Clic antes del asa con value 0.5 (asa 160–200): −0.25.
        let s = scrollbar(0.5, 0.25, 0, "LeftToRight");
        assert_eq!(salto_pagina_scrollbar(&s, rect, 110.0, 60.0), 0.25);
    }

    #[test]
    fn valor_scrollbar_pasos_redondea() {
        let s = scrollbar(0.0, 0.2, 5, "LeftToRight");
        let rect = [100.0, 50.0, 160.0, 20.0];
        // Puntero al 55 %: value sin redondear 0.5625 → con 5 pasos
        // cae en 0.5.
        assert_eq!(valor_scrollbar_desde_puntero(&s, rect, 188.0, 60.0), 0.5);
        // fijar_valor_scrollbar también redondea y clampa.
        let mut v = scrollbar(0.0, 0.2, 5, "LeftToRight");
        fijar_valor_scrollbar(&mut v, 0.6);
        assert_eq!(v.value, 0.5);
        fijar_valor_scrollbar(&mut v, 2.0);
        assert_eq!(v.value, 1.0);
        fijar_valor_scrollbar(&mut v, -1.0);
        assert_eq!(v.value, 0.0);
    }

    #[test]
    fn resolver_direccion_scrollbar_desconocida_es_abajo_arriba() {
        assert_eq!(
            resolver_direccion_scrollbar("BottomToTop"),
            DireccionScrollbar::AbajoArriba
        );
        assert_eq!(
            resolver_direccion_scrollbar("LeftToRight"),
            DireccionScrollbar::IzquierdaDerecha
        );
        assert_eq!(
            resolver_direccion_scrollbar("Inventada"),
            DireccionScrollbar::AbajoArriba
        );
        assert!(direccion_scrollbar_es_horizontal(
            DireccionScrollbar::DerechaIzquierda
        ));
    }

    #[test]
    fn ui_dropdown_data_serde_parcial_usa_defecto() {
        let d: UIDropdownData = serde_json::from_value(
            serde_json::json!({"options": ["A", "B", "C"], "value": 2}),
        )
        .unwrap();
        assert_eq!(d.options, vec!["A", "B", "C"]);
        assert_eq!(d.value, 2);
    }

    #[test]
    fn ui_dropdown_data_serde_vacio_usa_defecto() {
        let d: UIDropdownData = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(d.options.is_empty());
        assert_eq!(d.value, 0);
    }

    fn dropdown(opciones: &[&str], valor: i32) -> UIDropdownData {
        UIDropdownData {
            options: opciones.iter().map(|s| s.to_string()).collect(),
            value: valor,
        }
    }

    #[test]
    fn fijar_valor_dropdown_clampa() {
        let mut d = dropdown(&["A", "B", "C"], 0);
        fijar_valor_dropdown(&mut d, 9);
        assert_eq!(d.value, 2);
        fijar_valor_dropdown(&mut d, -1);
        assert_eq!(d.value, 0);
        fijar_valor_dropdown(&mut d, 1);
        assert_eq!(d.value, 1);
        // Sin opciones no hay selección: el valor queda en 0.
        let mut d = dropdown(&[], 0);
        fijar_valor_dropdown(&mut d, 3);
        assert_eq!(d.value, 0);
    }

    #[test]
    fn texto_caption_dropdown_opcion_y_respaldo() {
        let d = dropdown(&["Rojo", "Verde", "Azul"], 1);
        assert_eq!(texto_caption_dropdown(&d, "Elegir"), "Verde");
        let d = dropdown(&["Rojo", "Verde", "Azul"], 7);
        assert_eq!(texto_caption_dropdown(&d, "Elegir"), "Elegir");
        let d = dropdown(&[], 0);
        assert_eq!(texto_caption_dropdown(&d, "Elegir"), "Elegir");
    }

    #[test]
    fn altura_fila_dropdown_minimo() {
        assert_eq!(altura_fila_dropdown(18.0), 26.0);
        assert_eq!(altura_fila_dropdown(5.0), 20.0);
    }

    #[test]
    fn rect_popup_dropdown_debajo_y_encima() {
        // Debajo: rect [100,50,160,30], 3 filas de 26 → popup
        // [100,80,160,78].
        assert_eq!(
            rect_popup_dropdown([100.0, 50.0, 160.0, 30.0], 3, 26.0, 1080.0),
            [100.0, 80.0, 160.0, 78.0]
        );
        // Encima: rect [100,1000,160,30] con canvas 1080: debajo no
        // cabe (1030+78 > 1080) → popup [100,922,160,78].
        assert_eq!(
            rect_popup_dropdown([100.0, 1000.0, 160.0, 30.0], 3, 26.0, 1080.0),
            [100.0, 922.0, 160.0, 78.0]
        );
    }

    #[test]
    fn rect_popup_dropdown_recorta_si_no_cabe() {
        // 50 filas de 26 = 1300 px: ni debajo (530+1300) ni encima
        // (500−1300) cabe en un canvas de 1080 → recortado.
        assert_eq!(
            rect_popup_dropdown([100.0, 500.0, 160.0, 30.0], 50, 26.0, 1080.0),
            [100.0, 530.0, 160.0, 550.0]
        );
    }

    #[test]
    fn fila_dropdown_en_punto_resuelve() {
        let popup = [100.0, 80.0, 160.0, 78.0];
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 150.0, 80.0), Some(0));
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 150.0, 105.0), Some(0));
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 150.0, 106.0), Some(1));
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 150.0, 157.0), Some(2));
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 150.0, 158.0), None);
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 99.0, 100.0), None);
        assert_eq!(fila_dropdown_en_punto(popup, 26.0, 260.0, 100.0), None);
    }

    #[test]
    fn ui_shadow_data_defectos_unity() {
        let s = UIShadowData::default();
        assert_eq!(s.effect_color, [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(s.effect_distance, [1.0, -1.0]);
        let o = UIOutlineData::default();
        assert_eq!(o.effect_color, [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(o.effect_distance, [1.0, -1.0]);
        assert!(o.use_graphic_alpha);
    }

    #[test]
    fn ui_shadow_data_serde_parcial_usa_defecto() {
        let s: UIShadowData =
            serde_json::from_value(serde_json::json!({"effect_color": [1.0, 0.0, 0.0, 1.0]}))
                .unwrap();
        assert_eq!(s.effect_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(s.effect_distance, [1.0, -1.0]);
        let o: UIOutlineData =
            serde_json::from_value(serde_json::json!({"use_graphic_alpha": false})).unwrap();
        assert_eq!(o.effect_color, [0.0, 0.0, 0.0, 0.5]);
        assert!(!o.use_graphic_alpha);
    }

    #[test]
    fn desplazamientos_efecto_convencion_unity() {
        // Shadow: (1,−1) en Unity = derecha 1, abajo 1 en pantalla.
        assert_eq!(desplazamiento_sombra([1.0, -1.0]), [1.0, 1.0]);
        assert_eq!(desplazamiento_sombra([12.0, -12.0]), [12.0, 12.0]);
        assert_eq!(desplazamiento_sombra([0.0, 5.0]), [0.0, -5.0]);
        // Outline: las 4 diagonales en pantalla.
        assert_eq!(
            desplazamientos_contorno([4.0, -4.0]),
            [[4.0, 4.0], [-4.0, 4.0], [4.0, -4.0], [-4.0, -4.0]]
        );
    }

    #[test]
    fn ui_mask_data_defectos_unity() {
        let m = UIMaskData::default();
        assert!(m.show_mask_graphic);
    }

    #[test]
    fn ui_mask_data_serde_parcial_usa_defecto() {
        let m: UIMaskData =
            serde_json::from_value(serde_json::json!({ "show_mask_graphic": false })).unwrap();
        assert!(!m.show_mask_graphic);
        let m: UIMaskData = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(m.show_mask_graphic);
    }

    #[test]
    fn ui_mask_se_materializa_desde_components() {
        let e = EntityData::new(1, "M".into(), vec!["Mask".into()]);
        assert!(e.ui_mask.is_some());
        assert!(e.ui_mask.unwrap().show_mask_graphic);
        let e = EntityData::new(2, "P".into(), vec!["Image".into()]);
        assert!(e.ui_mask.is_none());
    }

    #[test]
    fn ui_scroll_rect_data_defectos_unity() {
        let s = UIScrollRectData::default();
        assert!(s.horizontal);
        assert!(s.vertical);
        assert_eq!(s.movement_type, "Elastic");
        assert_eq!(s.elasticity, 0.1);
        assert!(s.inertia);
        assert_eq!(s.deceleration_rate, 0.135);
        assert_eq!(s.scroll_sensitivity, 1.0);
        assert_eq!(s.content, None);
        assert_eq!(s.horizontal_scrollbar, None);
        assert_eq!(s.vertical_scrollbar, None);
        assert_eq!(s.normalized_position, [0.0, 1.0]);
    }

    #[test]
    fn ui_scroll_rect_data_serde_parcial_usa_defecto() {
        let s: UIScrollRectData =
            serde_json::from_value(serde_json::json!({ "vertical": false })).unwrap();
        assert!(s.horizontal);
        assert!(!s.vertical);
        assert_eq!(s.movement_type, "Elastic");
        let s: UIScrollRectData = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(s.normalized_position, [0.0, 1.0]);
    }

    #[test]
    fn ui_scroll_rect_se_materializa_desde_components() {
        let e = EntityData::new(1, "V".into(), vec!["ScrollRect".into()]);
        assert!(e.ui_scroll_rect.is_some());
        assert_eq!(e.ui_scroll_rect.unwrap().movement_type, "Elastic");
        let e = EntityData::new(2, "P".into(), vec!["Image".into()]);
        assert!(e.ui_scroll_rect.is_none());
    }

    #[test]
    fn desplazamiento_scrollrect_sigue_la_convencion_unity() {
        // Viewport 300×200, contenido 300×600 (overflow vertical 400).
        // Arriba (y=1): sin desplazamiento.
        assert_eq!(
            desplazamiento_scrollrect([300.0, 200.0], [300.0, 600.0], [0.0, 1.0]),
            [0.0, 0.0]
        );
        // Abajo (y=0): el contenido sube 400.
        assert_eq!(
            desplazamiento_scrollrect([300.0, 200.0], [300.0, 600.0], [0.0, 0.0]),
            [0.0, -400.0]
        );
        // Mitad: sube 200.
        assert_eq!(
            desplazamiento_scrollrect([300.0, 200.0], [300.0, 600.0], [0.0, 0.5]),
            [0.0, -200.0]
        );
        // Horizontal: x=1 mueve a la izquierda todo el overflow.
        assert_eq!(
            desplazamiento_scrollrect([200.0, 200.0], [500.0, 200.0], [1.0, 1.0]),
            [-300.0, 0.0]
        );
        // Sin overflow no hay desplazamiento en ese eje.
        assert_eq!(
            desplazamiento_scrollrect([300.0, 200.0], [200.0, 100.0], [1.0, 0.0]),
            [0.0, 0.0]
        );
    }

    #[test]
    fn normalizada_desde_desplazamiento_es_la_inversa() {
        let vp = [300.0, 200.0];
        let ct = [300.0, 600.0];
        for ny in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let off = desplazamiento_scrollrect(vp, ct, [0.0, ny]);
            assert_eq!(normalizada_desde_desplazamiento(vp, ct, off), [0.0, ny]);
        }
        // Sin overflow vertical: y queda en 1.0 (arriba).
        assert_eq!(
            normalizada_desde_desplazamiento([300.0, 200.0], [300.0, 100.0], [0.0, -50.0]),
            [0.0, 1.0]
        );
    }

    #[test]
    fn fraccion_visible_scrollrect_es_viewport_entre_contenido() {
        assert_eq!(
            fraccion_visible_scrollrect([300.0, 200.0], [300.0, 600.0]),
            [1.0, 200.0 / 600.0]
        );
        assert_eq!(
            fraccion_visible_scrollrect([300.0, 200.0], [100.0, 100.0]),
            [1.0, 1.0]
        );
    }

    #[test]
    fn valor_scrollbar_desde_normalizada_respeta_la_direccion() {
        assert_eq!(valor_scrollbar_desde_normalizada(0.25, "BottomToTop"), 0.25);
        assert_eq!(valor_scrollbar_desde_normalizada(0.25, "TopToBottom"), 0.75);
        assert_eq!(valor_scrollbar_desde_normalizada(0.25, "LeftToRight"), 0.25);
        assert_eq!(valor_scrollbar_desde_normalizada(0.25, "RightToLeft"), 0.75);
        // La inversa es la misma función.
        assert_eq!(normalizada_desde_valor_scrollbar(0.75, "TopToBottom"), 0.25);
    }

    #[test]
    fn fijar_posicion_normalizada_scrollrect_clampa_solo_en_clamped() {
        let mut s = UIScrollRectData {
            movement_type: "Clamped".to_string(),
            ..Default::default()
        };
        fijar_posicion_normalizada_scrollrect(&mut s, [-0.5, 1.5]);
        assert_eq!(s.normalized_position, [0.0, 1.0]);
        let mut s = UIScrollRectData {
            movement_type: "Elastic".to_string(),
            ..Default::default()
        };
        fijar_posicion_normalizada_scrollrect(&mut s, [-0.5, 1.5]);
        assert_eq!(s.normalized_position, [-0.5, 1.5]);
        assert_eq!(resolver_tipo_movimiento_scrollrect("Raro"), "Elastic");
        assert_eq!(resolver_tipo_movimiento_scrollrect("Clamped"), "Clamped");
    }

    fn entidad_toggle(id: u64, grupo: Option<u64>, encendido: bool) -> EntityData {
        let mut e = EntityData::new(id, format!("T{id}"), vec!["Toggle".into()]);
        let t = e.ui_toggle.as_mut().unwrap();
        t.group = grupo;
        t.is_on = encendido;
        e
    }

    fn entidad_grupo(id: u64, permitir_apagar: bool) -> EntityData {
        let mut e = EntityData::new(id, format!("G{id}"), vec!["ToggleGroup".into()]);
        e.ui_toggle_group.as_mut().unwrap().allow_switch_off = permitir_apagar;
        e
    }

    #[test]
    fn encender_toggle_apaga_hermanos_del_grupo() {
        let entidades = vec![
            entidad_grupo(10, false),
            entidad_toggle(1, Some(10), true),
            entidad_toggle(2, Some(10), false),
            entidad_toggle(3, None, false),
        ];
        assert_eq!(
            escrituras_al_encender_toggle(&entidades, 2),
            vec![(2, true), (1, false)]
        );
    }

    #[test]
    fn encender_toggle_sin_grupo_solo_el_propio() {
        let entidades = vec![
            entidad_grupo(10, false),
            entidad_toggle(1, Some(10), true),
            entidad_toggle(3, None, false),
        ];
        assert_eq!(
            escrituras_al_encender_toggle(&entidades, 3),
            vec![(3, true)]
        );
    }

    #[test]
    fn clic_apagar_ultimo_sin_switch_off_no_cambia() {
        let entidades = vec![
            entidad_grupo(10, false),
            entidad_toggle(1, Some(10), true),
            entidad_toggle(2, Some(10), false),
        ];
        assert!(!puede_apagar_toggle(&entidades, 1));
    }

    #[test]
    fn clic_apagar_con_otro_encendido_si_cambia() {
        let entidades = vec![
            entidad_grupo(10, false),
            entidad_toggle(1, Some(10), true),
            entidad_toggle(2, Some(10), true),
        ];
        assert!(puede_apagar_toggle(&entidades, 1));
    }

    #[test]
    fn clic_apagar_con_allow_switch_off_si_cambia() {
        let entidades = vec![
            entidad_grupo(10, true),
            entidad_toggle(1, Some(10), true),
        ];
        assert!(puede_apagar_toggle(&entidades, 1));
    }

    #[test]
    fn grupo_huerfano_se_comporta_como_sin_grupo() {
        let entidades = vec![entidad_toggle(1, Some(999), true)];
        assert!(puede_apagar_toggle(&entidades, 1));
        assert_eq!(
            escrituras_al_encender_toggle(&entidades, 1),
            vec![(1, true)]
        );
    }

    #[test]
    fn ajustar_aspecto_respeta_modos() {
        let rect = [5.0, 7.0, 100.0, 50.0];
        let padre = Some([0.0, 0.0, 200.0, 100.0]);
        let modo = |m: &str, ratio: f32| UIAspectRatioFitterData {
            aspect_mode: m.into(),
            aspect_ratio: ratio,
        };
        // none: intacto.
        assert_eq!(ajustar_aspecto(rect, &modo("none", 2.0), padre), rect);
        // El ancho manda al alto: 100 / 2 = 50.
        assert_eq!(
            ajustar_aspecto(rect, &modo("width_controls_height", 2.0), padre),
            [5.0, 7.0, 100.0, 50.0]
        );
        assert_eq!(
            ajustar_aspecto(
                [5.0, 7.0, 100.0, 80.0],
                &modo("width_controls_height", 2.0),
                padre
            ),
            [5.0, 7.0, 100.0, 50.0]
        );
        // El alto manda al ancho: 50 * 2 = 100.
        assert_eq!(
            ajustar_aspecto(
                [5.0, 7.0, 60.0, 50.0],
                &modo("height_controls_width", 2.0),
                padre
            ),
            [5.0, 7.0, 100.0, 50.0]
        );
        // fit_in_parent: el padre es 200x100 (aspecto 2.0 = ratio) → cabe
        // entero: 200x100.
        assert_eq!(
            ajustar_aspecto(rect, &modo("fit_in_parent", 2.0), padre),
            [5.0, 7.0, 200.0, 100.0]
        );
        // fit_in_parent con padre más ancho (400x100, aspecto 4 > 2):
        // manda el alto → 200x100.
        assert_eq!(
            ajustar_aspecto(
                rect,
                &modo("fit_in_parent", 2.0),
                Some([0.0, 0.0, 400.0, 100.0])
            ),
            [5.0, 7.0, 200.0, 100.0]
        );
        // fit_in_parent con padre más alto (100x100, aspecto 1 < 2):
        // manda el ancho → 100x50.
        assert_eq!(
            ajustar_aspecto(
                rect,
                &modo("fit_in_parent", 2.0),
                Some([0.0, 0.0, 100.0, 100.0])
            ),
            [5.0, 7.0, 100.0, 50.0]
        );
        // envelope_parent con padre más ancho (400x100): manda el ancho
        // → 400x200 (cubre al padre).
        assert_eq!(
            ajustar_aspecto(
                rect,
                &modo("envelope_parent", 2.0),
                Some([0.0, 0.0, 400.0, 100.0])
            ),
            [5.0, 7.0, 400.0, 200.0]
        );
        // envelope_parent con padre más alto (100x100): manda el alto
        // → 200x100.
        assert_eq!(
            ajustar_aspecto(
                rect,
                &modo("envelope_parent", 2.0),
                Some([0.0, 0.0, 100.0, 100.0])
            ),
            [5.0, 7.0, 200.0, 100.0]
        );
        // Sin padre, fit/envelope no cambian nada.
        assert_eq!(ajustar_aspecto(rect, &modo("fit_in_parent", 2.0), None), rect);
        assert_eq!(
            ajustar_aspecto(rect, &modo("envelope_parent", 2.0), None),
            rect
        );
        // Ratio <= 0 se trata como 1.0.
        assert_eq!(
            ajustar_aspecto(
                [5.0, 7.0, 100.0, 80.0],
                &modo("width_controls_height", 0.0),
                padre
            ),
            [5.0, 7.0, 100.0, 100.0]
        );
        // Valores desconocidos caen a none.
        assert_eq!(
            ajustar_aspecto(rect, &modo("expand", 2.0), padre),
            rect
        );
        assert_eq!(resolver_modo_aspecto("width_controls_height"), ModoAspecto::AnchoMandaAlto);
        assert_eq!(resolver_modo_aspecto("height_controls_width"), ModoAspecto::AltoMandaAncho);
        assert_eq!(resolver_modo_aspecto("fit_in_parent"), ModoAspecto::AjustarAlPadre);
        assert_eq!(resolver_modo_aspecto("envelope_parent"), ModoAspecto::EnvolverAlPadre);
        assert_eq!(resolver_modo_aspecto("none"), ModoAspecto::Ninguno);
        assert_eq!(resolver_modo_aspecto("otra"), ModoAspecto::Ninguno);
    }

    #[test]
    fn aspect_fitter_serde_parcial_usa_defecto() {
        let f: UIAspectRatioFitterData =
            serde_json::from_str(r#"{"aspect_mode":"fit_in_parent"}"#).unwrap();
        assert_eq!(f.aspect_mode, "fit_in_parent");
        assert_eq!(f.aspect_ratio, 1.0);
        let f2 = UIAspectRatioFitterData::default();
        assert_eq!(f2.aspect_mode, "none");
        assert_eq!(f2.aspect_ratio, 1.0);
    }

    fn grid_base_3x2() -> GridLayoutGroupData {
        GridLayoutGroupData {
            cell_size: [100.0, 50.0],
            spacing: [10.0, 5.0],
            padding: [20.0, 10.0, 20.0, 10.0],
            start_corner: "upper_left".into(),
            start_axis: "horizontal".into(),
            alignment: "start".into(),
            constraint: "fixed_column_count".into(),
            constraint_count: 3,
        }
    }

    #[test]
    fn grid_columnas_fijas_3x2() {
        let grid = grid_base_3x2();
        let hijos = vec![[0.0, 0.0, 10.0, 10.0]; 6];
        let rects = layout_grid_rects([0.0, 0.0, 400.0, 300.0], &grid, &hijos);
        assert_eq!(
            rects,
            vec![
                [20.0, 10.0, 100.0, 50.0],
                [130.0, 10.0, 100.0, 50.0],
                [240.0, 10.0, 100.0, 50.0],
                [20.0, 65.0, 100.0, 50.0],
                [130.0, 65.0, 100.0, 50.0],
                [240.0, 65.0, 100.0, 50.0],
            ]
        );
    }

    #[test]
    fn grid_flexible_calcula_columnas_por_ancho() {
        let grid = GridLayoutGroupData {
            cell_size: [100.0, 50.0],
            spacing: [10.0, 10.0],
            padding: [0.0; 4],
            constraint: "flexible".into(),
            ..Default::default()
        };
        let hijos = vec![[0.0, 0.0, 10.0, 10.0]; 5];
        let rects = layout_grid_rects([0.0, 0.0, 350.0, 200.0], &grid, &hijos);
        assert_eq!(
            rects,
            vec![
                [0.0, 0.0, 100.0, 50.0],
                [110.0, 0.0, 100.0, 50.0],
                [220.0, 0.0, 100.0, 50.0],
                [0.0, 60.0, 100.0, 50.0],
                [110.0, 60.0, 100.0, 50.0],
            ]
        );
    }

    #[test]
    fn grid_filas_fijas_eje_vertical_y_esquina_lower_right() {
        let grid = GridLayoutGroupData {
            cell_size: [80.0, 40.0],
            spacing: [5.0, 5.0],
            padding: [0.0; 4],
            start_corner: "lower_right".into(),
            start_axis: "vertical".into(),
            constraint: "fixed_row_count".into(),
            constraint_count: 2,
            ..Default::default()
        };
        let hijos = vec![[0.0, 0.0, 10.0, 10.0]; 5];
        let rects = layout_grid_rects([0.0, 0.0, 400.0, 300.0], &grid, &hijos);
        assert_eq!(
            rects,
            vec![
                [170.0, 45.0, 80.0, 40.0],
                [170.0, 0.0, 80.0, 40.0],
                [85.0, 45.0, 80.0, 40.0],
                [85.0, 0.0, 80.0, 40.0],
                [0.0, 45.0, 80.0, 40.0],
            ]
        );
    }

    #[test]
    fn grid_alineacion_center_centra_bloque() {
        let grid = GridLayoutGroupData {
            cell_size: [100.0, 100.0],
            spacing: [0.0, 0.0],
            padding: [0.0; 4],
            alignment: "center".into(),
            constraint: "fixed_column_count".into(),
            constraint_count: 2,
            ..Default::default()
        };
        let hijos = vec![[0.0, 0.0, 10.0, 10.0]; 2];
        let rects = layout_grid_rects([0.0, 0.0, 400.0, 300.0], &grid, &hijos);
        assert_eq!(
            rects,
            vec![[100.0, 100.0, 100.0, 100.0], [200.0, 100.0, 100.0, 100.0]]
        );
    }

    #[test]
    fn grid_preferido_y_minimo_son_la_extension() {
        // Medidor falso: nunca se llama (sin texto en el árbol).
        let medir = |_t: &str, _tam: f32, _max: f32, _ls: f32| (0.0, 0.0);
        let grid = grid_base_3x2();
        let hijos_idx: Vec<usize> = (1..=5).collect();
        let mut entradas = vec![EntradaPreferido {
            padre: None,
            hijos: &hijos_idx,
            activo: true,
            rect_actual: [0.0, 0.0, 300.0, 200.0],
            layout_group: None,
            layout_element: None,
            texto: None,
            grid_layout: Some(&grid),
        }];
        for _ in 0..5 {
            entradas.push(EntradaPreferido {
                padre: Some(0),
                hijos: &[],
                activo: true,
                rect_actual: [0.0, 0.0, 50.0, 50.0],
                layout_group: None,
                layout_element: None,
                texto: None,
                grid_layout: None,
            });
        }
        let pref = calcular_preferidos_bottom_up(&entradas, &medir);
        let min = calcular_minimos_bottom_up(&entradas, &medir);
        assert_eq!(pref[0], [360.0, 125.0]);
        assert_eq!(min[0], [360.0, 125.0]);

        // Rejilla vacía con el mismo grid: pref = rect actual, min = padding.
        let nodos_vacio = vec![EntradaPreferido {
            padre: None,
            hijos: &[],
            activo: true,
            rect_actual: [0.0, 0.0, 300.0, 200.0],
            layout_group: None,
            layout_element: None,
            texto: None,
            grid_layout: Some(&grid),
        }];
        let pref = calcular_preferidos_bottom_up(&nodos_vacio, &medir);
        let min = calcular_minimos_bottom_up(&nodos_vacio, &medir);
        assert_eq!(pref[0], [300.0, 200.0]);
        assert_eq!(min[0], [40.0, 20.0]);
    }

    #[test]
    fn rect_mask2d_en_entity_data() {
        let ent = EntityData::new(4247, "Mask".into(), vec!["RectMask2D".into()]);
        let m = ent
            .rect_mask2d
            .expect("RectMask2D debería materializarse desde components");
        assert_eq!(m.padding, [0.0; 4]);
        assert_eq!(m.softness, 1.0);
    }

    #[test]
    fn rect_mask2d_serde_redondo() {
        let original = RectMask2DData {
            padding: [1.5, 2.5, 3.5, 4.5],
            softness: 2.5,
        };
        let json = serde_json::to_string(&original).unwrap();
        let leido: RectMask2DData = serde_json::from_str(&json).unwrap();
        assert_eq!(original, leido);
    }
}

#[cfg(test)]
mod tests_material {
    use super::*;

    /// 1) JSON parcial: los campos ausentes caen en sus defaults.
    #[test]
    fn serde_parcial_usa_defaults() {
        let json = r#"{"albedo":[1.0,0.5,0.25,1.0],"metallic":1.0}"#;
        let m: MaterialData = serde_json::from_str(json).unwrap();

        assert_eq!(m.albedo, [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(m.metallic, 1.0);
        // Campos no informados: defaults del motor.
        assert_eq!(m.roughness, 0.9);
        assert_eq!(m.tiling, [1.0, 1.0]);
        assert!(!m.transparent);
        assert_eq!(m.texture, "");
        assert_eq!(m.emissive, [0.0, 0.0, 0.0]);
        assert_eq!(m.emissive_intensity, 0.0);
        assert_eq!(m.offset, [0.0, 0.0]);
    }

    /// 2) Roundtrip completo con todos los campos no-default.
    #[test]
    fn roundtrip_completo() {
        let original = MaterialData {
            albedo: [0.2, 0.4, 0.6, 0.8],
            texture: "materials/madera.png".to_string(),
            metallic: 0.9,
            roughness: 0.15,
            emissive: [0.1, 0.2, 0.3],
            emissive_intensity: 2.5,
            tiling: [3.0, 4.0],
            offset: [0.25, 0.75],
            transparent: true,
            ..Default::default()
        };

        let json = serde_json::to_string(&original).unwrap();
        let recuperado: MaterialData = serde_json::from_str(&json).unwrap();

        assert_eq!(recuperado.albedo, original.albedo);
        assert_eq!(recuperado.texture, original.texture);
        assert_eq!(recuperado.metallic, original.metallic);
        assert_eq!(recuperado.roughness, original.roughness);
        assert_eq!(recuperado.emissive, original.emissive);
        assert_eq!(recuperado.emissive_intensity, original.emissive_intensity);
        assert_eq!(recuperado.tiling, original.tiling);
        assert_eq!(recuperado.offset, original.offset);
        assert!(recuperado.transparent);
    }

    /// 3) Escena antigua: `MeshData` sin el campo `material`
    ///    debe deserializar con `material == ""`.
    #[test]
    fn meshdata_antiguo_sin_material() {
        // `color`, `wireframe` y `shader` no tienen default, así
        // que deben aparecer; `model` y `material` sí lo tienen.
        let json = r#"{
            "color": [1.0, 0.0, 0.0],
            "wireframe": false,
            "shader": "standard"
        }"#;
        let mesh: MeshData = serde_json::from_str(json).unwrap();

        assert_eq!(mesh.material, "");
        assert_eq!(mesh.model, "");
        assert_eq!(mesh.shader, "standard");
        assert_eq!(mesh.color, [1.0, 0.0, 0.0]);
        assert!(!mesh.wireframe);
    }
}


#[cfg(test)]
mod scene_index_tests {
    use super::*;

    use crate::physics_material::PhysicsMaterial;

    // --- C2-A: Physics Material en el modelo de escena ---

    /// PhysicsData serializado como JSON, partiendo del default para no
    /// depender de qué campos son obligatorios en la carga.
    fn physics_json_con(extra: &[(&str, serde_json::Value)]) -> serde_json::Value {
        let mut v = serde_json::to_value(PhysicsData::default()).unwrap();
        let obj = v.as_object_mut().unwrap();
        for (k, val) in extra {
            obj.insert((*k).to_string(), val.clone());
        }
        v
    }

    #[test]
    fn escena_vieja_conserva_friction_y_restitution() {
        let json = physics_json_con(&[
            ("friction", serde_json::json!(0.3)),
            ("restitution", serde_json::json!(0.8)),
        ]);
        let cargado: PhysicsData = serde_json::from_value(json).unwrap();
        assert_eq!(cargado.legacy_friction, Some(0.3));
        assert_eq!(cargado.legacy_restitution, Some(0.8));

        // Equivalencia: el guardado reescribe las mismas claves y valores
        // (la serialización de f32 puede expandir el decimal: se compara
        // con tolerancia; la igualdad exacta la prueba la recarga).
        let guardado = serde_json::to_value(&cargado).unwrap();
        assert!((guardado["friction"].as_f64().unwrap() - 0.3).abs() < 1e-6);
        assert!((guardado["restitution"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        let recargado: PhysicsData = serde_json::from_value(guardado).unwrap();
        assert_eq!(recargado.legacy_friction, Some(0.3));
        assert_eq!(recargado.legacy_restitution, Some(0.8));
    }

    #[test]
    fn objeto_nuevo_sin_legado_y_fallback_project_default() {
        let p = PhysicsData::default();
        let v = serde_json::to_value(&p).unwrap();
        let obj = v.as_object().unwrap();
        assert!(!obj.contains_key("friction"));
        assert!(!obj.contains_key("restitution"));
        assert!(!obj.contains_key("mesh_collider_material"));
        assert_eq!(p.mesh_collider_material, "");
        assert!(!p.mesh_collider_is_trigger);
        assert_eq!(p.body_fallback_material(), PhysicsMaterial::PROJECT_DEFAULT);
    }

    #[test]
    fn fallback_compone_por_campos() {
        let solo_friccion = PhysicsData {
            legacy_friction: Some(0.3),
            ..PhysicsData::default()
        };
        let m = solo_friccion.body_fallback_material();
        assert_eq!(m.dynamic_friction, 0.3);
        assert_eq!(m.bounciness, 0.05);
        assert_eq!(m.static_friction, PhysicsMaterial::PROJECT_DEFAULT.static_friction);
        assert_eq!(m.friction_combine, PhysicsMaterial::PROJECT_DEFAULT.friction_combine);
        assert_eq!(m.bounce_combine, PhysicsMaterial::PROJECT_DEFAULT.bounce_combine);

        let solo_rebote = PhysicsData {
            legacy_restitution: Some(0.8),
            ..PhysicsData::default()
        };
        let m = solo_rebote.body_fallback_material();
        assert_eq!(m.dynamic_friction, 0.7);
        assert_eq!(m.bounciness, 0.8);
        assert_eq!(m.static_friction, PhysicsMaterial::PROJECT_DEFAULT.static_friction);
    }

    #[test]
    fn spec_sin_claves_nuevas_carga_defaults() {
        let spec: ColliderSpec =
            serde_json::from_str(r#"{"shape":"Capsule","size":[0.5,0.5,0.0]}"#).unwrap();
        assert_eq!(spec.material, "");
        assert_eq!(spec.direction, "Y");

        for forma in ["Box", "Sphere", "Capsule", "Cylinder", "Desconocida"] {
            let d = spec_por_defecto(forma);
            assert_eq!(d.material, "");
            assert_eq!(d.direction, "Y");
        }

        // El default no escribe las claves nuevas.
        let v = serde_json::to_value(spec_por_defecto("Capsule")).unwrap();
        let obj = v.as_object().unwrap();
        assert!(!obj.contains_key("material"));
        assert!(!obj.contains_key("direction"));

        // Un material asignado se conserva al serializar.
        let mut con_material = spec_por_defecto("Box");
        con_material.material = "Materials/Hielo.physmat.json".into();
        let v = serde_json::to_value(&con_material).unwrap();
        assert_eq!(v["material"].as_str(), Some("Materials/Hielo.physmat.json"));
        let recargado: ColliderSpec = serde_json::from_value(v).unwrap();
        assert_eq!(recargado.material, "Materials/Hielo.physmat.json");
    }

    fn entidad_con_physics(id: u64, physics: Option<PhysicsData>) -> EntityData {
        let mut e = EntityData::new(id, format!("E{id}"), vec![]);
        e.physics = physics;
        e
    }

    #[test]
    fn physmat_refs_unicas_y_ordenadas() {
        let hielo = "Materials/Hielo.physmat.json";
        let goma = "Materials/Goma.physmat.json";

        let mut spec_a = spec_por_defecto("Box");
        spec_a.material = hielo.into();
        let mut a = PhysicsData::default();
        a.anadir_collider(spec_a);
        a.mesh_collider_material = goma.into();

        // Entidad con física pero sin referencias.
        let b = PhysicsData::default();

        // Tercera entidad que repite la misma referencia.
        let mut spec_c = spec_por_defecto("Sphere");
        spec_c.material = hielo.into();
        let mut c = PhysicsData::default();
        c.anadir_collider(spec_c);

        let scene = SceneState {
            entities: vec![
                entidad_con_physics(1, Some(a)),
                entidad_con_physics(2, Some(b)),
                entidad_con_physics(3, None),
                entidad_con_physics(4, Some(c)),
            ],
            ..SceneState::default()
        };
        assert_eq!(physmat_refs(&scene), vec![goma.to_string(), hielo.to_string()]);
    }

    fn fresh_scene() -> SceneState {
        let mut s = SceneState::new();
        s.entities.clear();
        s.next_entity_id = 1;
        s.id_index.borrow_mut().clear();
        s
    }

    #[test]
    fn lookups_equivalentes_tras_crear_y_borrar_en_desorden() {
        let mut s = fresh_scene();
        let ids: Vec<u64> = (0..20).map(|i| s.create_entity(format!("E{i}"), vec![])).collect();

        // Borrar en desorden: pares primero, luego algunos impares
        for &id in ids.iter().step_by(2) {
            assert!(s.delete_entity(id));
        }
        for &id in ids.iter().skip(1).step_by(4) {
            assert!(s.delete_entity(id));
        }

        // Verificación cruzada: lo que queda en el Vec debe ser
        // exactamente lo que resuelve get_entity, y nada más.
        let restantes: std::collections::HashSet<u64> =
            s.entities.iter().map(|e| e.id).collect();
        for id in &ids {
            let existe_en_vec = restantes.contains(id);
            let existe_en_lookup = s.get_entity(*id).is_some();
            assert_eq!(existe_en_vec, existe_en_lookup, "id {id} inconsistente");
        }
        assert_eq!(s.entities.len(), restantes.len());
    }

    #[test]
    fn tolera_push_externo_directo_al_vec() {
        let mut s = fresh_scene();
        let a = s.create_entity("A".into(), vec![]);

        // Simula código externo (canvas_ui.rs tests) mutando el Vec sin pasar por create_entity.
        s.entities.push(EntityData::new(999, "Externa".into(), vec![]));

        // El índice está desincronizado en longitud; debe repararse sola.
        assert!(s.get_entity(999).is_some());
        assert!(s.get_entity(a).is_some());

        // Ahora retain externo que borra `a` sin pasar por delete_entity.
        s.entities.retain(|e| e.id != a);
        assert!(s.get_entity(a).is_none());
        assert!(s.get_entity(999).is_some());

        // create_entity tras la mutación externa sigue siendo correcto.
        let b = s.create_entity("B".into(), vec![]);
        assert!(s.get_entity(b).is_some());
        assert_eq!(s.entities.len(), 2);
    }

    #[test]
    fn delete_conserva_semantica_de_padre_e_hijos_con_swap_remove() {
        let mut s = fresh_scene();
        let padre = s.create_entity("Padre".into(), vec![]);
        let hijo1 = s.create_entity("Hijo1".into(), vec![]);
        let hijo2 = s.create_entity("Hijo2".into(), vec![]);
        let nieto = s.create_entity("Nieto".into(), vec![]);
        // relleno para forzar swap_remove no trivial
        let relleno = s.create_entity("Relleno".into(), vec![]);

        s.reparent(hijo1, Some(padre));
        s.reparent(hijo2, Some(padre));
        s.reparent(nieto, Some(hijo1));

        // Borrar hijo1: sus hijos (nieto) deben pasar al padre (abuelo),
        // y padre debe perder a hijo1 pero ganar a nieto.
        assert!(s.delete_entity(hijo1));

        assert!(s.get_entity(hijo1).is_none());
        let p = s.get_entity(padre).unwrap();
        assert!(!p.children.contains(&hijo1));
        assert!(p.children.contains(&hijo2));
        assert!(p.children.contains(&nieto));

        let n = s.get_entity(nieto).unwrap();
        assert_eq!(n.parent, Some(padre));

        // El resto de entidades siguen siendo resolubles tras el swap_remove.
        assert!(s.get_entity(hijo2).is_some());
        assert!(s.get_entity(relleno).is_some());
        assert!(s.get_entity(padre).is_some());
        assert_eq!(s.entities.len(), 4); // padre, hijo2, nieto, relleno
    }
    #[test]
    fn luz_sin_campos_spot_parsea_con_defaults() {
        let json = r#"{"light_type":"Point","color":[1.0,1.0,1.0],"intensity":1.0,"range":10.0}"#;
        let light: LightData = serde_json::from_str(json).unwrap();
        assert_eq!(light.spot_outer_deg, 45.0);
        assert_eq!(light.spot_inner_deg, 35.0);
    }

    #[test]
    fn luz_sin_campos_area_parsea_con_defaults() {
        let json = r#"{"light_type":"Point","color":[1.0,1.0,1.0],"intensity":1.0,"range":10.0}"#;
        let light = serde_json::from_str::<LightData>(json).unwrap();
        assert_eq!(light.area_width, 5.0);
        assert_eq!(light.area_height, 3.0);
    }

    #[test]
    fn spot_cone_cos_sanea() {
        let mut light = LightData {
            spot_outer_deg: 30.0,
            spot_inner_deg: 50.0,
            ..Default::default()
        };
        let (cos_outer, cos_inner) = light.spot_cone_cos();
        assert!((cos_inner - cos_outer).abs() < 1e-6);

        light.spot_outer_deg = 200.0;
        light.spot_inner_deg = 10.0;
        let (cos_outer, _) = light.spot_cone_cos();
        assert!((cos_outer - (179.0_f32 * 0.5).to_radians().cos()).abs() < 1e-6);

        // El ángulo guardado es el COMPLETO (como en Unity): un foco
        // de 45° alumbra un cono de 45°, así que el coseno que sale es
        // el del SEMIángulo (22,5°). Antes el test fijaba el ángulo
        // entero, que era el defecto de campo del 2026-12-08.
        light.spot_outer_deg = 45.0;
        light.spot_inner_deg = 35.0;
        let (cos_outer, cos_inner) = light.spot_cone_cos();
        assert!((cos_outer - 22.5_f32.to_radians().cos()).abs() < 1e-6);
        assert!((cos_inner - 17.5_f32.to_radians().cos()).abs() < 1e-6);
    }

    #[test]
    fn presets_de_perfil() {
        assert_eq!(LightProfileData::preset("Vela").unwrap().prioridad, 0.3);
        let linterna = LightProfileData::preset("LinternaArma").unwrap();
        assert_eq!(linterna.grupo, 1);
        assert_eq!(linterna.tope_por_objeto, 2);
        assert!(LightProfileData::preset("Panteon").unwrap().sombra_por_prioridad);
        assert!(LightProfileData::preset("Inexistente").is_none());
    }

    #[test]
    fn perfil_sin_campos_parsea_con_defaults() {
        let profile: LightProfileData = serde_json::from_str(r#"{"preset":"Custom"}"#).unwrap();
        assert_eq!(profile.tope_por_objeto, 4);
        assert_eq!(profile.prioridad, 1.0);
    }

    fn physics_data_base() -> PhysicsData {
        PhysicsData {
            has_rigidbody: false,
            has_collider: false,
            ..PhysicsData::default()
        }
    }

    fn spec_con_offset(shape: &str, x: f32) -> ColliderSpec {
        let mut spec = spec_por_defecto(shape);
        spec.offset = [x, 0.0, 0.0];
        spec
    }

    #[test]
    fn spec_por_defecto_devuelve_defaults_por_forma() {
        let b = spec_por_defecto("Box");
        assert_eq!(b.shape, "Box");
        assert_eq!(b.size, [0.5, 0.5, 0.5]);
        assert_eq!(b.offset, [0.0, 0.0, 0.0]);
        assert!(!b.is_trigger);
        let e = spec_por_defecto("Sphere");
        assert_eq!(e.shape, "Sphere");
        assert_eq!(e.size, [0.5, 0.0, 0.0]);
        let c = spec_por_defecto("Capsule");
        assert_eq!(c.shape, "Capsule");
        assert_eq!(c.size, [0.5, 0.5, 0.0]);
        let ci = spec_por_defecto("Cylinder");
        assert_eq!(ci.shape, "Cylinder");
        assert_eq!(ci.size, [0.5, 0.5, 0.0]);
    }

    #[test]
    fn spec_por_defecto_forma_desconocida_cae_a_box() {
        let spec = spec_por_defecto("Pyramid");
        assert_eq!(spec.shape, "Box");
        assert_eq!(spec.size, [0.5, 0.5, 0.5]);
    }

    #[test]
    fn mesh_collider_legado_hereda_malla_del_ancestro() {
        let mut padre = EntityData::new(1, "Floor".into(), vec![]);
        padre.mesh = Some(MeshData {
            model: "DemoFacility_Environment".into(),
            object: "DemoFacility_Tunnel".into(),
            ..Default::default()
        });
        let mut hijo = EntityData::new(2, "PhysicsRough".into(), vec![]);
        hijo.parent = Some(1);
        let fisica = PhysicsData {
            mesh_collider: MeshColliderMode::TriMesh,
            ..PhysicsData::default()
        };
        hijo.physics = Some(fisica);
        let mut entities = vec![padre, hijo];
        SceneState::reparar_mesh_collider_legado(&mut entities);
        let p = entities[1].physics.as_ref().unwrap();
        assert_eq!(p.mesh_collider_model, "DemoFacility_Environment");
        assert_eq!(p.mesh_collider_object, "DemoFacility_Tunnel");
    }

    #[test]
    fn anadir_collider_pone_has_collider() {
        let mut physics = physics_data_base();
        assert!(!physics.has_collider);
        physics.anadir_collider(spec_por_defecto("Sphere"));
        assert!(physics.has_collider);
        assert_eq!(physics.colliders.len(), 1);
        assert_eq!(physics.total_colliders(), 1);
    }

    #[test]
    fn duplicar_collider_inserta_tras_el_original_y_conserva_orden() {
        let mut physics = physics_data_base();
        physics.anadir_collider(spec_con_offset("Box", 0.0));
        physics.anadir_collider(spec_con_offset("Sphere", 1.0));
        physics.anadir_collider(spec_con_offset("Capsule", 2.0));
        assert!(physics.duplicar_collider(1));
        let formas: Vec<_> = physics
            .colliders
            .iter()
            .map(|c| c.shape.as_str())
            .collect();
        assert_eq!(formas, vec!["Box", "Sphere", "Sphere", "Capsule"]);
        let offsets: Vec<_> = physics.colliders.iter().map(|c| c.offset).collect();
        assert_eq!(
            offsets,
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
            ]
        );
    }

    #[test]
    fn duplicar_collider_fuera_de_rango_no_toca_nada() {
        let mut physics = physics_data_base();
        physics.anadir_collider(spec_con_offset("Box", 0.0));
        assert!(!physics.duplicar_collider(5));
        assert_eq!(physics.colliders.len(), 1);
    }

    #[test]
    fn quitar_ultimo_spec_sin_mesh_apaga_has_collider() {
        let mut physics = physics_data_base();
        physics.anadir_collider(spec_por_defecto("Box"));
        let quitado = physics.quitar_collider(0);
        assert!(quitado.is_some());
        assert!(physics.colliders.is_empty());
        assert!(!physics.has_collider);
        assert_eq!(physics.total_colliders(), 0);
    }

    #[test]
    fn quitar_spec_con_mesh_presente_conserva_has_collider() {
        let mut physics = physics_data_base();
        physics.anadir_collider(spec_por_defecto("Box"));
        physics.mesh_collider = MeshColliderMode::Convex;
        let quitado = physics.quitar_collider(0);
        assert!(quitado.is_some());
        assert!(physics.colliders.is_empty());
        assert!(physics.has_collider);
        assert_eq!(physics.total_colliders(), 1);
    }

    #[test]
    fn quitar_mesh_con_specs_conserva_has_collider_y_sin_specs_lo_apaga() {
        let mut con_specs = physics_data_base();
        con_specs.anadir_collider(spec_por_defecto("Box"));
        con_specs.mesh_collider = MeshColliderMode::Convex;
        con_specs.quitar_mesh_collider();
        assert!(matches!(con_specs.mesh_collider, MeshColliderMode::None));
        assert!(con_specs.has_collider);
        assert_eq!(con_specs.total_colliders(), 1);

        let mut sin_specs = physics_data_base();
        sin_specs.has_collider = true;
        sin_specs.mesh_collider = MeshColliderMode::Convex;
        sin_specs.quitar_mesh_collider();
        assert!(matches!(sin_specs.mesh_collider, MeshColliderMode::None));
        assert!(!sin_specs.has_collider);
        assert_eq!(sin_specs.total_colliders(), 0);
    }

    #[test]
    fn total_colliders_cubre_los_cuatro_estados() {
        let sin_collider = physics_data_base();
        assert_eq!(sin_collider.total_colliders(), 0);

        let mut legacy = physics_data_base();
        legacy.has_collider = true;
        assert_eq!(legacy.total_colliders(), 1);

        let mut specs = physics_data_base();
        specs.anadir_collider(spec_por_defecto("Box"));
        specs.anadir_collider(spec_por_defecto("Sphere"));
        assert_eq!(specs.total_colliders(), 2);

        let mut specs_mesh = physics_data_base();
        specs_mesh.anadir_collider(spec_por_defecto("Box"));
        specs_mesh.anadir_collider(spec_por_defecto("Sphere"));
        specs_mesh.mesh_collider = MeshColliderMode::Convex;
        assert_eq!(specs_mesh.total_colliders(), 3);
    }

const TOL: f32 = 1e-6;

    fn assert_f32(actual: f32, esperado: f32, que: &str) {
        assert!(
            (actual - esperado).abs() < TOL,
            "{que}: esperado {esperado}, obtenido {actual}"
        );
    }

    fn assert_opt_f32(actual: Option<f32>, esperado: f32, que: &str) {
        match actual {
            Some(v) => assert_f32(v, esperado, que),
            None => panic!("{que}: esperado Some({esperado}), obtenido None"),
        }
    }

    fn assert_arr3(actual: [f32; 3], esperado: [f32; 3], que: &str) {
        for i in 0..3 {
            assert_f32(actual[i], esperado[i], &format!("{que}[{i}]"));
        }
    }

    /// Busca una cadena exacta en cualquier nivel de un `serde_json::Value`.
    /// Se usa para comprobar `mesh` sin depender de su tipo concreto.
    fn json_contiene_cadena(v: &serde_json::Value, buscada: &str) -> bool {
        match v {
            serde_json::Value::String(s) => s == buscada,
            serde_json::Value::Array(xs) => xs.iter().any(|x| json_contiene_cadena(x, buscada)),
            serde_json::Value::Object(m) => m.values().any(|x| json_contiene_cadena(x, buscada)),
            _ => false,
        }
    }

    fn entidad<'a>(escena: &'a [EntityData], nombre: &str) -> &'a EntityData {
        escena
            .iter()
            .find(|e| e.name == nombre)
            .unwrap_or_else(|| panic!("la escena no contiene la entidad «{nombre}»"))
    }

    #[test]
    fn escena_antigua_real_carga_con_legado() {
        let texto = include_str!("../../../assets/scenes/PrimitivesPhysicsTest.scene.json");
        let (_, escena): (u32, Vec<EntityData>) =
            parsear_escena(texto).expect("la escena antigua debe deserializar");

        // «Suelo Fisico»
        let suelo = entidad(&escena, "Suelo Fisico");
        let fis = suelo
            .physics
            .as_ref()
            .expect("«Suelo Fisico» debe tener physics");

        assert_opt_f32(fis.legacy_friction, 0.1, "Suelo.legacy_friction");
        assert_opt_f32(fis.legacy_restitution, 0.6, "Suelo.legacy_restitution");
        assert!(
            fis.colliders.is_empty(),
            "una escena antigua no trae specs de collider; obtenidos {}",
            fis.colliders.len()
        );
        assert_eq!(fis.mesh_collider, MeshColliderMode::None);
        assert_arr3(fis.box_extents, [15.0, 0.5, 15.0], "Suelo.box_extents");
        assert_eq!(fis.body_type, "Static");

        let mat = fis.body_fallback_material();
        assert_f32(mat.dynamic_friction, 0.1, "Suelo.fallback.dynamic_friction");
        assert_f32(mat.bounciness, 0.6, "Suelo.fallback.bounciness");
        // Guardas explícitas contra caer en el defecto del proyecto (0.7 / 0.05).
        assert!((mat.dynamic_friction - 0.7).abs() > TOL, "usa el defecto 0.7 en vez del legado");
        assert!((mat.bounciness - 0.05).abs() > TOL, "usa el defecto 0.05 en vez del legado");

        // «Esfera»
        let esfera = entidad(&escena, "Esfera");
        let fis_esfera = esfera
            .physics
            .as_ref()
            .expect("«Esfera» debe tener physics");
        assert_opt_f32(fis_esfera.legacy_friction, 0.1, "Esfera.legacy_friction");

        let mesh = serde_json::to_value(&esfera.mesh).expect("mesh serializa");
        assert!(
            json_contiene_cadena(&mesh, "sphere"),
            "«Esfera» debe usar el modelo \"sphere\"; mesh = {mesh}"
        );
    }

    #[test]
    fn escena_de_bloque_conserva_referencia_trigger_y_malla() {
        let fisica_json = physics_json_con(&[
            (
                "colliders",
                serde_json::json!([{
                    "shape": "Box",
                    "size": [0.5, 0.5, 0.5],
                    "offset": [0.0, 0.0, 0.0],
                    "is_trigger": true,
                    "material": "materials/hielo",
                    "direction": "Y"
                }]),
            ),
            ("mesh_collider", serde_json::json!("Convex")),
            ("mesh_collider_material", serde_json::json!("materials/hielo")),
            ("mesh_collider_is_trigger", serde_json::json!(true)),
        ]);

        // Carga
        let fis: PhysicsData = serde_json::from_value(fisica_json)
            .expect("el JSON de bloque debe deserializar a PhysicsData");

        assert_eq!(fis.colliders.len(), 1, "debe haber exactamente un spec");
        let spec = &fis.colliders[0];
        assert_eq!(spec.material, "materials/hielo");
        assert!(spec.is_trigger, "el spec debe seguir siendo trigger");
        assert_eq!(fis.mesh_collider, MeshColliderMode::Convex);
        assert!(fis.mesh_collider_is_trigger);
        assert_eq!(fis.mesh_collider_material, "materials/hielo");

        // Guardado: cargar + guardar no debe reescribir los specs.
        let guardado = serde_json::to_value(&fis).expect("PhysicsData serializa");

        let specs = guardado["colliders"]
            .as_array()
            .expect("`colliders` guardado debe ser un array");
        assert_eq!(specs.len(), 1, "el guardado debe conservar un único spec");
        assert_eq!(specs[0]["material"], serde_json::json!("materials/hielo"));
        assert_eq!(specs[0]["is_trigger"], serde_json::json!(true));
        assert_eq!(guardado["mesh_collider_is_trigger"], serde_json::json!(true));
        assert_eq!(guardado["mesh_collider_material"], serde_json::json!("materials/hielo"));
        assert_eq!(guardado["mesh_collider"], serde_json::json!("Convex"));
    }

}

#[cfg(test)]
mod prefab_diff_tests {
    use super::*;
    use crate::prefab::{OverrideAnadida, OverridePropiedad, Prefab, PrefabOverrides};

    const FUENTE: &str = "assets/prefabs/diff_test.prefab.json";

    fn entidad(
        id: u64,
        nombre: &str,
        comps: &[&str],
        parent: Option<u64>,
        children: &[u64],
    ) -> EntityData {
        let mut e = EntityData::new(
            id,
            nombre.into(),
            comps.iter().map(|c| c.to_string()).collect(),
        );
        e.parent = parent;
        e.children = children.to_vec();
        e
    }

    /// Raiz(10) → A(11) → C(13, con malla); Raiz(10) → B(12).
    fn prefab_fixture() -> Prefab {
        Prefab {
            format_version: 1,
            name: "DiffTest".to_string(),
            root_entity: entidad(10, "Raiz", &["Transform"], None, &[11, 12]),
            descendant_entities: vec![
                entidad(11, "A", &["Transform"], Some(10), &[13]),
                entidad(12, "B", &["Transform"], Some(10), &[]),
                entidad(13, "C", &["Transform", "MeshRenderer"], Some(11), &[]),
            ],
            variant_of: None,
            variant_overrides: None,
        }
    }

    fn instanciar() -> (SceneState, Prefab, u64) {
        let prefab = prefab_fixture();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&prefab, None, None, Some(FUENTE));
        (scene, prefab, raiz)
    }

    fn id_de(scene: &SceneState, local: u64) -> u64 {
        scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(local))
            .map(|e| e.id)
            .expect("local_id presente en la instancia")
    }

    fn anadir_hijo(scene: &mut SceneState, padre: u64, nombre: &str) -> u64 {
        let id = scene.next_entity_id;
        scene.next_entity_id += 1;
        scene
            .entities
            .push(entidad(id, nombre, &["Transform"], Some(padre), &[]));
        scene.get_entity_mut(padre).unwrap().children.push(id);
        id
    }

    #[test]
    fn diff_sin_cambios_es_vacio() {
        let (scene, prefab, raiz) = instanciar();
        let diff = scene.calcular_diff_prefab(raiz, &prefab).expect("raíz vinculada");
        assert!(diff.esta_vacia());
    }

    #[test]
    fn diff_posicion_de_hijo() {
        let (mut scene, prefab, raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];

        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert_eq!(diff.propiedades.len(), 1);
        let p = &diff.propiedades[0];
        assert_eq!(p.local_id, 13);
        assert_eq!(p.path, "transform.position");
        assert_eq!(p.valor, serde_json::json!([1.0, 2.0, 3.0]));
        assert!(!p.huerfana);
        assert!(diff.anadidas.is_empty());
        assert!(diff.quitadas.is_empty());
    }

    #[test]
    fn diff_raiz_movida_y_renombrada_es_vacio() {
        let (mut scene, prefab, raiz) = instanciar();
        {
            let r = scene.get_entity_mut(raiz).unwrap();
            r.transform.position = [5.0, 0.0, -3.0];
            r.name = "Renombrada".into();
        }
        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert!(diff.esta_vacia());
    }

    #[test]
    fn diff_hijo_anadido_bajo_descendiente() {
        let (mut scene, prefab, raiz) = instanciar();
        let a = id_de(&scene, 11);
        let extra = anadir_hijo(&mut scene, a, "Extra");
        // La nieta cuelga de una añadida: solo cuenta la raíz del subárbol.
        anadir_hijo(&mut scene, extra, "Nieta");

        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert_eq!(diff.anadidas.len(), 1);
        let an = &diff.anadidas[0];
        assert_eq!(an.padre_local_id, Some(11));
        assert_eq!(an.nombre, "Extra");
        assert_eq!(an.indice, 0);
        assert!(diff.propiedades.is_empty());
        assert!(diff.quitadas.is_empty());
    }

    #[test]
    fn diff_hijos_anadidos_bajo_raiz() {
        let (mut scene, prefab, raiz) = instanciar();
        anadir_hijo(&mut scene, raiz, "Extra0");
        anadir_hijo(&mut scene, raiz, "Extra1");

        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert_eq!(diff.anadidas.len(), 2);
        assert!(diff.anadidas.iter().all(|a| a.padre_local_id == Some(10)));
        assert_eq!(diff.anadidas[0].nombre, "Extra0");
        assert_eq!(diff.anadidas[0].indice, 0);
        assert_eq!(diff.anadidas[1].nombre, "Extra1");
        assert_eq!(diff.anadidas[1].indice, 1);
    }

    #[test]
    fn diff_hijo_quitado() {
        let (mut scene, prefab, raiz) = instanciar();
        let b = id_de(&scene, 12);
        scene.entities.retain(|e| e.id != b);
        scene.get_entity_mut(raiz).unwrap().children.retain(|&c| c != b);

        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert_eq!(diff.quitadas, vec![12]);
        assert!(diff.anadidas.is_empty());
        assert!(diff.propiedades.is_empty());
    }

    #[test]
    fn diff_mesh_de_hijo() {
        let (mut scene, prefab, raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().mesh = None;

        let diff = scene.calcular_diff_prefab(raiz, &prefab).unwrap();
        assert_eq!(diff.propiedades.len(), 1);
        let p = &diff.propiedades[0];
        assert_eq!(p.local_id, 13);
        assert_eq!(p.path, "mesh");
        let esperado = crate::prefab::valor_en_path(scene.get_entity(c).unwrap(), "mesh")
            .unwrap_or(serde_json::Value::Null);
        assert_eq!(p.valor, esperado);
    }

    #[test]
    fn diff_no_raiz_vinculada_es_none() {
        let (mut scene, prefab, _raiz) = instanciar();
        let a = id_de(&scene, 11);
        assert!(scene.calcular_diff_prefab(a, &prefab).is_none());
        assert!(scene.calcular_diff_prefab(u64::MAX, &prefab).is_none());

        let suelta = scene.instantiate_prefab(&prefab, None, None, None);
        assert!(scene.calcular_diff_prefab(suelta, &prefab).is_none());
    }

    #[test]
    fn prefab_overrides_round_trip_json() {
        let mut e = entidad(7, "Inst", &["Transform"], None, &[]);
        e.prefab_source = Some(FUENTE.into());
        e.prefab_local_id = Some(10);
        e.prefab_overrides = Some(PrefabOverrides {
            propiedades: vec![OverridePropiedad {
                local_id: 13,
                path: "transform.position".into(),
                valor: serde_json::json!([1.0, 2.0, 3.0]),
                huerfana: false,
            }],
            anadidas: vec![OverrideAnadida {
                padre_local_id: Some(11),
                nombre: "Extra".into(),
                indice: 0,
                subarbol: None,
            }],
            quitadas: vec![12],
        });

        let json = serde_json::to_value(&e).unwrap();
        let vuelta: EntityData = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&vuelta).unwrap(), json);

        let o = vuelta.prefab_overrides.expect("overrides tras round-trip");
        assert_eq!(o.propiedades.len(), 1);
        assert_eq!(o.propiedades[0].path, "transform.position");
        assert_eq!(o.anadidas[0].padre_local_id, Some(11));
        assert_eq!(o.quitadas, vec![12]);
    }
}

#[cfg(test)]
mod prefab_refresco_diff_tests {
    use super::*;
    use crate::prefab::Prefab;

    const FUENTE: &str = "assets/prefabs/refresco_diff.prefab.json";

    fn entidad(
        id: u64,
        nombre: &str,
        comps: &[&str],
        parent: Option<u64>,
        children: &[u64],
    ) -> EntityData {
        let mut e = EntityData::new(
            id,
            nombre.into(),
            comps.iter().map(|c| c.to_string()).collect(),
        );
        e.parent = parent;
        e.children = children.to_vec();
        e
    }

    /// Raiz(10) → A(11) → C(13, con malla); Raiz(10) → B(12).
    fn prefab_fixture() -> Prefab {
        Prefab {
            format_version: 1,
            name: "RefrescoDiff".to_string(),
            root_entity: entidad(10, "Raiz", &["Transform"], None, &[11, 12]),
            descendant_entities: vec![
                entidad(11, "A", &["Transform"], Some(10), &[13]),
                entidad(12, "B", &["Transform"], Some(10), &[]),
                entidad(13, "C", &["Transform", "MeshRenderer"], Some(11), &[]),
            ],
            variant_of: None,
            variant_overrides: None,
        }
    }

    fn instanciar() -> (SceneState, Prefab, u64) {
        let prefab = prefab_fixture();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&prefab, None, None, Some(FUENTE));
        (scene, prefab, raiz)
    }

    fn id_de(scene: &SceneState, local: u64) -> u64 {
        scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(local))
            .map(|e| e.id)
            .expect("local_id presente en la instancia")
    }

    fn guardar_diff(scene: &mut SceneState, raiz: u64, prefab: &Prefab) {
        let diff = scene.calcular_diff_prefab(raiz, prefab).expect("raíz vinculada");
        assert!(!diff.esta_vacia(), "el test necesita un diff no vacío");
        scene.get_entity_mut(raiz).unwrap().prefab_overrides = Some(diff);
    }

    #[test]
    fn refresco_con_diff_trae_lo_nuevo_y_conserva_lo_propio() {
        let (mut scene, prefab, raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];
        guardar_diff(&mut scene, raiz, &prefab);

        // El asset deriva: B se renombra y C cambia a un tercer valor.
        let mut editado = prefab_fixture();
        editado.descendant_entities[1].name = "B2".to_string();
        editado.descendant_entities[2].transform.position = [9.0, 9.0, 9.0];
        let huella_editada = editado.huella();

        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");

        let c2 = id_de(&scene, 13);
        assert_eq!(
            scene.get_entity(c2).unwrap().transform.position,
            [1.0, 2.0, 3.0],
            "la instancia conserva SU posición (override reaplicado)"
        );
        let b = id_de(&scene, 12);
        assert_eq!(scene.get_entity(b).unwrap().name, "B2", "llega lo nuevo del asset");
        assert_eq!(
            scene.get_entity(raiz).unwrap().prefab_hash.as_deref(),
            Some(huella_editada.as_str()),
            "la base del diff pasa a ser el asset nuevo"
        );

        // Segundo refresco sin deriva: no-op silencioso.
        let avisos2 = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(avisos2.is_empty(), "segundo refresco: {avisos2:?}");
        assert_eq!(scene.get_entity(c2).unwrap().transform.position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn refresco_con_diff_marca_huerfano_y_aplica_el_resto() {
        let (mut scene, prefab, raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];
        let b = id_de(&scene, 12);
        scene.get_entity_mut(b).unwrap().name = "BMio".to_string();
        guardar_diff(&mut scene, raiz, &prefab);

        // El asset nuevo ya no tiene a C.
        let mut editado = prefab_fixture();
        editado.root_entity.children = vec![11, 12];
        editado.descendant_entities[0].children = vec![];
        editado.descendant_entities.retain(|e| e.id != 13);

        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(
            avisos.iter().any(|a| a.contains("huérfano")),
            "debe avisar del huérfano: {avisos:?}"
        );
        let b2 = id_de(&scene, 12);
        assert_eq!(scene.get_entity(b2).unwrap().name, "BMio", "el resto se aplica");
        assert!(
            scene.entities.iter().all(|e| e.prefab_local_id != Some(13)),
            "C desaparece con el asset"
        );
        let raiz_e = scene.get_entity(raiz).unwrap();
        let ov = raiz_e.prefab_overrides.as_ref().expect("diff conservado");
        let entrada_c = ov
            .propiedades
            .iter()
            .find(|p| p.local_id == 13)
            .expect("la entrada de C sigue en el diff");
        assert!(entrada_c.huerfana, "la entrada de C queda marcada huérfana");
        let entrada_b = ov
            .propiedades
            .iter()
            .find(|p| p.local_id == 12)
            .expect("la entrada de B sigue en el diff");
        assert!(!entrada_b.huerfana);
    }

    #[test]
    fn refresco_con_diff_respeta_quitadas() {
        let (mut scene, prefab, raiz) = instanciar();
        // La instancia quita a B (local 12).
        let b = id_de(&scene, 12);
        scene.entities.retain(|e| e.id != b);
        scene.get_entity_mut(raiz).unwrap().children.retain(|c| *c != b);
        guardar_diff(&mut scene, raiz, &prefab);

        // El asset deriva en A; B sigue existiendo en el asset.
        let mut editado = prefab_fixture();
        editado.descendant_entities[0].name = "A2".to_string();

        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
        assert!(
            scene.entities.iter().all(|e| e.prefab_local_id != Some(12)),
            "la quitada sigue ausente tras el refresco"
        );
        let a = id_de(&scene, 11);
        assert_eq!(scene.get_entity(a).unwrap().name, "A2");
    }

    #[test]
    fn refresco_con_diff_preserva_anadidas_con_su_id() {
        let (mut scene, prefab, raiz) = instanciar();
        let a = id_de(&scene, 11);
        let extra = scene.next_entity_id;
        scene.next_entity_id += 1;
        scene
            .entities
            .push(entidad(extra, "Extra", &["Transform"], Some(a), &[]));
        scene.get_entity_mut(a).unwrap().children.push(extra);
        guardar_diff(&mut scene, raiz, &prefab);

        let mut editado = prefab_fixture();
        editado.descendant_entities[1].name = "B2".to_string();

        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
        let extra_e = scene.get_entity(extra).expect("la añadida sobrevive al refresco");
        assert_eq!(extra_e.name, "Extra");
        assert_eq!(extra_e.parent, Some(a), "sigue hija del mismo padre");
        let b = id_de(&scene, 12);
        assert_eq!(scene.get_entity(b).unwrap().name, "B2");
    }

    #[test]
    fn refresco_sin_diff_no_toca_la_modificada() {
        let (mut scene, _prefab, _raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];
        // Sin prefab_overrides: comportamiento de la Fase A.

        let mut editado = prefab_fixture();
        editado.descendant_entities[1].name = "B2".to_string();
        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(
            avisos.iter().any(|a| a.contains("instancia modificada: no actualizada")),
            "aviso de la Fase A: {avisos:?}"
        );
        assert_eq!(scene.get_entity(c).unwrap().transform.position, [1.0, 2.0, 3.0]);
        let b = id_de(&scene, 12);
        assert_eq!(scene.get_entity(b).unwrap().name, "B", "no llega lo del asset");
    }

    #[test]
    fn refresco_modificada_sin_deriva_del_asset_es_silencioso() {
        // Instancia importada con overrides ya expandidos y asset
        // intacto: nada que actualizar, ningún aviso.
        let (mut scene, prefab, _raiz) = instanciar();
        let c = id_de(&scene, 13);
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];
        let avisos = scene.refrescar_instancias_prefab(&|_| Some(prefab.clone()));
        assert!(avisos.is_empty(), "sin deriva no avisa: {avisos:?}");
        assert_eq!(scene.get_entity(c).unwrap().transform.position, [1.0, 2.0, 3.0]);
    }
}

#[cfg(test)]
mod prefab_refresco_revision_tests {
    use super::*;
    use crate::prefab::Prefab;

    const FUENTE: &str = "assets/prefabs/revision.prefab.json";
    const INTERNO: &str = "assets/prefabs/interno.prefab.json";

    fn entidad(
        id: u64,
        nombre: &str,
        comps: &[&str],
        parent: Option<u64>,
        children: &[u64],
    ) -> EntityData {
        let mut e = EntityData::new(
            id,
            nombre.into(),
            comps.iter().map(|c| c.to_string()).collect(),
        );
        e.parent = parent;
        e.children = children.to_vec();
        e
    }

    fn prefab_fixture() -> Prefab {
        Prefab {
            format_version: 1,
            name: "Revision".to_string(),
            root_entity: entidad(10, "Raiz", &["Transform"], None, &[11, 12]),
            descendant_entities: vec![
                entidad(11, "A", &["Transform"], Some(10), &[13]),
                entidad(12, "B", &["Transform"], Some(10), &[]),
                entidad(13, "C", &["Transform", "MeshRenderer"], Some(11), &[]),
            ],
            variant_of: None,
            variant_overrides: None,
        }
    }

    fn prefab_interno() -> Prefab {
        Prefab {
            format_version: 1,
            name: "Interno".to_string(),
            root_entity: entidad(11, "Interno", &["Transform"], None, &[99]),
            descendant_entities: vec![entidad(99, "InternoHijo", &["Transform"], Some(11), &[])],
            variant_of: None,
            variant_overrides: None,
        }
    }

    fn id_de(scene: &SceneState, local: u64) -> u64 {
        scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(local))
            .map(|e| e.id)
            .expect("local_id presente")
    }

    #[test]
    fn instancia_anidada_sobrevive_al_refresco_con_deriva() {
        let prefab = prefab_fixture();
        let interno = prefab_interno();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&prefab, None, None, Some(FUENTE));

        // La escena pierde a A (11) y a C (13)...
        let a = id_de(&scene, 11);
        let c = id_de(&scene, 13);
        scene.entities.retain(|e| e.id != a && e.id != c);
        scene.get_entity_mut(raiz).unwrap().children.retain(|x| *x != a);

        // ...y bajo B cuelga una instancia anidada cuya raíz tiene
        // local_id 11 (el de A en el asset exterior).
        let b = id_de(&scene, 12);
        let in_raiz = scene.next_entity_id;
        scene.next_entity_id += 1;
        let in_hijo = scene.next_entity_id;
        scene.next_entity_id += 1;
        let mut r = entidad(in_raiz, "Interno", &["Transform"], Some(b), &[in_hijo]);
        r.prefab_source = Some(INTERNO.to_string());
        r.prefab_local_id = Some(11);
        r.prefab_hash = Some(interno.huella());
        scene.entities.push(r);
        let mut h = entidad(in_hijo, "InternoHijo", &["Transform"], Some(in_raiz), &[]);
        h.prefab_local_id = Some(99);
        scene.entities.push(h);
        scene.get_entity_mut(b).unwrap().children.push(in_raiz);

        // El diff NO debe contar el 11 como quitada (está presente como
        // raíz anidada) y SÍ como añadida.
        let diff = scene.calcular_diff_prefab(raiz, &prefab).expect("raíz vinculada");
        assert!(
            !diff.quitadas.contains(&11),
            "el local de la anidada no es una quitada: {diff:?}"
        );
        assert!(diff.quitadas.contains(&13));
        assert!(
            diff.anadidas.iter().any(|x| x.nombre == "Interno"),
            "la anidada cuenta como añadida: {diff:?}"
        );
        scene.get_entity_mut(raiz).unwrap().prefab_overrides = Some(diff);

        // El asset exterior deriva (B se renombra) y se refresca todo.
        let mut editado = prefab_fixture();
        editado.descendant_entities[1].name = "B2".to_string();
        let avisos = scene.refrescar_instancias_prefab(&|f: &str| {
            if f == INTERNO {
                Some(prefab_interno())
            } else {
                Some(editado.clone())
            }
        });
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
        let r2 = scene.get_entity(in_raiz).expect("la anidada sobrevive al refresco");
        let b2 = id_de(&scene, 12);
        assert_eq!(r2.parent, Some(b2), "la anidada sigue colgando de B");
        assert_eq!(scene.get_entity(b2).unwrap().name, "B2");
        assert!(scene.get_entity(in_hijo).is_some(), "el hijo de la anidada viaja con ella");
        assert!(
            scene.entities.iter().all(|e| e.prefab_local_id != Some(13)),
            "la quitada C sigue ausente"
        );
    }

    #[test]
    fn duplicado_por_copiar_pegar_sobrevive_y_no_roba_el_override() {
        let prefab = prefab_fixture();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&prefab, None, None, Some(FUENTE));
        let a = id_de(&scene, 11);
        let c = id_de(&scene, 13);

        // Copia de C con el mismo local_id (copiar-pegar en el editor).
        let copia = scene.next_entity_id;
        scene.next_entity_id += 1;
        let mut e = entidad(copia, "CCopia", &["Transform", "MeshRenderer"], Some(a), &[]);
        e.prefab_local_id = Some(13);
        scene.entities.push(e);
        scene.get_entity_mut(a).unwrap().children.push(copia);

        // Se mueve la C original: el override es del local 13.
        scene.get_entity_mut(c).unwrap().transform.position = [1.0, 2.0, 3.0];
        let diff = scene.calcular_diff_prefab(raiz, &prefab).expect("raíz vinculada");
        assert_eq!(diff.propiedades.len(), 1);
        assert!(
            diff.anadidas.iter().any(|x| x.nombre == "CCopia"),
            "la copia cuenta como añadida: {diff:?}"
        );
        scene.get_entity_mut(raiz).unwrap().prefab_overrides = Some(diff);

        let mut editado = prefab_fixture();
        editado.descendant_entities[1].name = "B2".to_string();
        let avisos = scene.refrescar_instancias_prefab(&|_| Some(editado.clone()));
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");

        let copia_e = scene.get_entity(copia).expect("la copia sobrevive al refresco");
        assert_eq!(copia_e.parent, Some(a));
        assert_eq!(
            copia_e.transform.position,
            [0.0, 0.0, 0.0],
            "la copia NO recibe el override del local 13"
        );
        assert_eq!(
            scene.get_entity(c).unwrap().transform.position,
            [1.0, 2.0, 3.0],
            "la vinculada original conserva su override"
        );
    }

    /// Asset exterior con una instancia anidada dentro: el descendiente
    /// 20 ES una raíz de instancia del asset INTERNO (su `prefab_local_id`
    /// en el asset, 11, es su id en el asset interior) y su hijo 21 trae
    /// el local_id interior 99. El 30 es un miembro normal.
    fn prefab_exterior_con_anidada() -> Prefab {
        let interno = prefab_interno();
        let mut anidada = entidad(20, "Interno", &["Transform"], Some(10), &[21]);
        anidada.prefab_source = Some(INTERNO.to_string());
        anidada.prefab_hash = Some(interno.huella());
        anidada.prefab_local_id = Some(11);
        let mut hijo_anidada = entidad(21, "InternoHijo", &["Transform"], Some(20), &[]);
        hijo_anidada.prefab_local_id = Some(99);
        Prefab {
            format_version: 1,
            name: "Exterior".to_string(),
            root_entity: entidad(10, "Exterior", &["Transform"], None, &[20, 30]),
            descendant_entities: vec![
                anidada,
                hijo_anidada,
                entidad(30, "Suelto", &["Transform"], Some(10), &[]),
            ],
            variant_of: None,
            variant_overrides: None,
        }
    }

    #[test]
    fn instanciar_preserva_el_vinculo_de_la_anidada() {
        let exterior = prefab_exterior_con_anidada();
        let interno = prefab_interno();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&exterior, None, None, Some(FUENTE));

        let por_local = |l: u64| {
            scene
                .entities
                .iter()
                .find(|e| e.prefab_local_id == Some(l))
                .unwrap_or_else(|| panic!("sin entidad con local {l}"))
        };
        // La anidada conserva SU vínculo; su local_id pasa a ser su hueco
        // en el asset exterior (20), no su id interior (11).
        let anidada = por_local(20);
        assert_eq!(anidada.prefab_source.as_deref(), Some(INTERNO));
        assert_eq!(anidada.prefab_hash.as_deref(), Some(interno.huella().as_str()));
        // Su hijo conserva el local_id interior (99).
        let hijo = por_local(99);
        assert_eq!(hijo.parent, Some(anidada.id));
        assert!(hijo.prefab_source.is_none());
        // El miembro normal recibe su local del exterior y ningún vínculo.
        let suelto = por_local(30);
        assert!(suelto.prefab_source.is_none());
        assert_eq!(scene.get_entity(raiz).unwrap().prefab_source.as_deref(), Some(FUENTE));
    }

    #[test]
    fn desempaquetar_completa_corta_tambien_la_anidada() {
        let exterior = prefab_exterior_con_anidada();
        // Desempaquetar normal: la anidada SIGUE vinculada.
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&exterior, None, None, Some(FUENTE));
        scene.desempaquetar_instancia(raiz).unwrap();
        assert!(
            scene.entities.iter().any(|e| e.prefab_source.is_some()),
            "el desempaquetado normal deja viva la anidada"
        );

        // Completa: no queda vínculo alguno en el subárbol.
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&exterior, None, None, Some(FUENTE));
        scene.desempaquetar_instancia_completa(raiz).unwrap();
        assert!(scene.entities.iter().all(|e| e.prefab_source.is_none()
            && e.prefab_hash.is_none()
            && e.prefab_local_id.is_none()
            && e.prefab_overrides.is_none()));
        // Y sobre una entidad normal, error claro.
        let suelto = scene.entities.iter().find(|e| e.name == "Suelto").unwrap().id;
        assert!(scene.desempaquetar_instancia_completa(suelto).is_err());
    }

    #[test]
    fn la_anidada_se_refresca_cuando_deriva_su_propio_asset() {
        // Regresión del test físico de la Fase E: la raíz anidada guarda
        // en `prefab_local_id` su hueco en el asset EXTERIOR (20), que no
        // es su id en el suyo (11); clavear su huella con ese hueco la
        // hacía leerse «modificada» para siempre y nunca se refrescaba.
        let exterior = prefab_exterior_con_anidada();
        let mut scene = SceneState::default();
        scene.instantiate_prefab(&exterior, None, None, Some(FUENTE));

        let mut interno_nuevo = prefab_interno();
        interno_nuevo.descendant_entities[0].name = "InternoHijo2".to_string();
        interno_nuevo.descendant_entities[0].transform.position = [9.0, 0.0, 0.0];
        let huella_nueva = interno_nuevo.huella();

        let avisos = scene.refrescar_instancias_prefab(&|f: &str| {
            if f == INTERNO {
                Some(interno_nuevo.clone())
            } else {
                Some(prefab_exterior_con_anidada())
            }
        });
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
        let hijo = scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(99))
            .expect("el hijo de la anidada sigue");
        assert_eq!(hijo.name, "InternoHijo2");
        assert_eq!(hijo.transform.position, [9.0, 0.0, 0.0]);
        let anidada = scene
            .entities
            .iter()
            .find(|e| e.prefab_source.as_deref() == Some(INTERNO))
            .expect("la anidada sigue vinculada");
        assert_eq!(anidada.prefab_hash.as_deref(), Some(huella_nueva.as_str()));
        // Su local sigue siendo su hueco en la exterior (20), no su id
        // interior (11): la re-expansión de la anidada no debe pisarlo,
        // o la exterior la contaría como añadida y a su hueco como
        // quitada en el próximo recálculo.
        assert_eq!(anidada.prefab_local_id, Some(20));
        scene.recalcular_overrides_prefab(&|f: &str| {
            if f == INTERNO {
                Some(interno_nuevo.clone())
            } else {
                Some(prefab_exterior_con_anidada())
            }
        });
        assert!(
            scene.entities.iter().all(|e| e.prefab_overrides.is_none()),
            "tras refrescar la anidada, el recálculo no fabrica diffs"
        );
    }

    #[test]
    fn recalcular_no_fabrica_diff_para_la_exterior_con_anidada_almacenada() {
        // La exterior intacta con anidada ALMACENADA en su asset: el
        // recálculo al guardar no debe inventarse añadidas/quitadas con
        // el subárbol anidado (su hijo interior no es una quitada ni la
        // anidada una añadida de la exterior).
        let exterior = prefab_exterior_con_anidada();
        let mut scene = SceneState::default();
        scene.instantiate_prefab(&exterior, None, None, Some(FUENTE));
        scene.recalcular_overrides_prefab(&|f: &str| {
            if f == INTERNO {
                Some(prefab_interno())
            } else {
                Some(prefab_exterior_con_anidada())
            }
        });
        assert!(
            scene.entities.iter().all(|e| e.prefab_overrides.is_none()),
            "ninguna instancia intacta debe ganar un diff fabricado"
        );
    }

    #[test]
    fn la_deriva_de_la_exterior_reexpande_sin_romper_la_anidada_almacenada() {
        // El asset exterior deriva en un miembro normal («Suelto» se
        // renombra): la re-expansión trae el cambio y la anidada
        // almacenada conserva su vínculo y los locales interiores.
        let mut exterior_nuevo = prefab_exterior_con_anidada();
        exterior_nuevo.descendant_entities[2].name = "Suelto2".to_string();
        let mut scene = SceneState::default();
        scene.instantiate_prefab(&prefab_exterior_con_anidada(), None, None, Some(FUENTE));
        let avisos = scene.refrescar_instancias_prefab(&|f: &str| {
            if f == INTERNO {
                Some(prefab_interno())
            } else {
                Some(exterior_nuevo.clone())
            }
        });
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
        assert!(scene.entities.iter().any(|e| e.name == "Suelto2"));
        let anidada = scene
            .entities
            .iter()
            .find(|e| e.prefab_source.as_deref() == Some(INTERNO))
            .expect("la anidada sigue vinculada tras re-expandir la exterior");
        assert_eq!(anidada.prefab_local_id, Some(20));
        let hijo = scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(99))
            .expect("el hijo de la anidada conserva su local interior");
        assert_eq!(hijo.name, "InternoHijo");
        assert_eq!(hijo.parent, Some(anidada.id));
    }
}

#[cfg(test)]
mod prefab_recalculo_tests {
    use super::*;
    use crate::prefab::Prefab;

    const FUENTE: &str = "assets/prefabs/recalculo.prefab.json";

    fn entidad(id: u64, nombre: &str, parent: Option<u64>, children: &[u64]) -> EntityData {
        let mut e = EntityData::new(id, nombre.into(), vec!["Transform".to_string()]);
        e.parent = parent;
        e.children = children.to_vec();
        e
    }

    fn fixture() -> Prefab {
        Prefab {
            format_version: 1,
            name: "Recalculo".to_string(),
            root_entity: entidad(10, "Raiz", None, &[11]),
            descendant_entities: vec![entidad(11, "Hijo", Some(10), &[])],
            variant_of: None,
            variant_overrides: None,
        }
    }

    #[test]
    fn recalculo_intacta_sin_diff_y_modificada_con_diff() {
        let prefab = fixture();
        let mut scene = SceneState::default();
        let raiz = scene.instantiate_prefab(&prefab, None, None, Some(FUENTE));

        // Intacta: sin diff.
        scene.recalcular_overrides_prefab(&|_| Some(fixture()));
        assert!(scene.get_entity(raiz).unwrap().prefab_overrides.is_none());

        // Modificada (posición del hijo): el recálculo guarda el diff.
        let hijo = scene
            .entities
            .iter()
            .find(|e| e.prefab_local_id == Some(11))
            .map(|e| e.id)
            .unwrap();
        scene.get_entity_mut(hijo).unwrap().transform.position = [3.0, 0.0, 0.0];
        scene.recalcular_overrides_prefab(&|_| Some(fixture()));
        let ov = scene
            .get_entity(raiz)
            .unwrap()
            .prefab_overrides
            .as_ref()
            .expect("la modificada guarda su diff");
        assert_eq!(ov.propiedades.len(), 1);
        assert_eq!(ov.propiedades[0].path, "transform.position");

        // Vínculo roto: el diff guardado no se toca.
        scene.recalcular_overrides_prefab(&|_| None);
        assert!(scene.get_entity(raiz).unwrap().prefab_overrides.is_some());

        // Hash atómico: si el asset derivó y la escena se guarda sin
        // refrescar, el diff se calcula contra el asset nuevo y la
        // base guardada pasa a ser ese asset en la misma escritura.
        // La próxima carga no re-expande ni reaplica nada (sin
        // huérfanos): silencio y la escena intacta.
        let mut derivado = fixture();
        derivado.descendant_entities[0].name = "Hijo2".to_string();
        let huella_derivada = derivado.huella();
        scene.recalcular_overrides_prefab(&|_| Some(derivado.clone()));
        let raiz_e = scene.get_entity(raiz).unwrap();
        assert_eq!(
            raiz_e.prefab_hash.as_deref(),
            Some(huella_derivada.as_str()),
            "la base del diff es el asset contra el que se calculó"
        );
        assert!(raiz_e.prefab_overrides.is_some());
        let avisos = scene.refrescar_instancias_prefab(&|_| Some(derivado.clone()));
        assert!(avisos.is_empty(), "sin deriva nueva no hay avisos: {avisos:?}");
        let hijo_e = scene.get_entity(hijo).unwrap();
        assert_eq!(hijo_e.transform.position, [3.0, 0.0, 0.0]);
        assert_eq!(hijo_e.name, "Hijo", "la escena no se re-expandió");
    }
}

#[cfg(test)]
mod g1_ambient_tests {
    use super::*;

    /// Conversión sRGB -> lineal (IEC 61966-2-1), usada solo para
    /// documentar en el test de dónde vienen los literales URP_*.
    fn srgb_to_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    const EPS: f32 = 1e-4;

    fn approx_eq3(a: [f32; 3], b: [f32; 3], eps: f32) {
        for i in 0..3 {
            assert!(
                (a[i] - b[i]).abs() <= eps,
                "canal {i}: {} vs {} (eps {eps})",
                a[i], b[i]
            );
        }
    }

    // --- Default / serde ---

    #[test]
    fn default_matches_urp_table() {
        let amb = AmbientComponent::default();
        assert_eq!(amb.sky, URP_AMBIENT_SKY);
        assert_eq!(amb.equator, URP_AMBIENT_EQUATOR);
        assert_eq!(amb.ground, URP_AMBIENT_GROUND);
        assert_eq!(amb.intensity, URP_AMBIENT_INTENSITY);
        // Los literales URP_* son los colores por defecto del gradient
        // de Unity (sRGB) convertidos a lineal: se comprueba la
        // conversión canal a canal con tolerancia de redondeo.
        let sky_srgb = [0.212, 0.227, 0.259];
        let equator_srgb = [0.114, 0.125, 0.133];
        let ground_srgb = [0.047, 0.043, 0.035];
        for i in 0..3 {
            assert!((srgb_to_linear(sky_srgb[i]) - URP_AMBIENT_SKY[i]).abs() < 2e-3);
            assert!((srgb_to_linear(equator_srgb[i]) - URP_AMBIENT_EQUATOR[i]).abs() < 2e-3);
            assert!((srgb_to_linear(ground_srgb[i]) - URP_AMBIENT_GROUND[i]).abs() < 2e-3);
        }
    }

    #[test]
    fn entity_without_key_resolves_to_none() {
        let e = EntityData::new(1, "E".into(), vec![]);
        let mut v = serde_json::to_value(&e).unwrap();
        v.as_object_mut().unwrap().remove("ambient");
        let back: EntityData = serde_json::from_value(v).unwrap();
        assert!(back.ambient.is_none());
    }

    #[test]
    fn entity_with_null_ambient_resolves_to_none() {
        let e = EntityData::new(1, "E".into(), vec![]);
        let mut v = serde_json::to_value(&e).unwrap();
        v.as_object_mut()
            .unwrap()
            .insert("ambient".into(), serde_json::Value::Null);
        let back: EntityData = serde_json::from_value(v).unwrap();
        assert!(back.ambient.is_none());
    }

    #[test]
    fn empty_object_resolves_to_default() {
        let amb: AmbientComponent = serde_json::from_str("{}").unwrap();
        assert_eq!(amb, AmbientComponent::default());
    }

    #[test]
    fn partial_object_fills_missing_with_default() {
        let amb: AmbientComponent = serde_json::from_str(r#"{ "intensity": 2.5 }"#).unwrap();
        assert_eq!(amb.sky, URP_AMBIENT_SKY);
        assert_eq!(amb.equator, URP_AMBIENT_EQUATOR);
        assert_eq!(amb.ground, URP_AMBIENT_GROUND);
        assert_eq!(amb.intensity, 2.5);
    }

    #[test]
    fn roundtrip_serialize_deserialize() {
        let amb = AmbientComponent {
            sky: [0.1, 0.2, 0.3],
            equator: [0.4, 0.5, 0.6],
            ground: [0.7, 0.8, 0.9],
            intensity: 3.0,
            skybox_material: Some("CieloDia".to_string()),
        };
        let json = serde_json::to_string(&amb).unwrap();
        let back: AmbientComponent = serde_json::from_str(&json).unwrap();
        assert_eq!(amb, back);
    }

    // --- Resolución ---

    fn entity_with_ambient(ambient: Option<AmbientComponent>) -> EntityData {
        let mut e = EntityData::new(1, "E".into(), vec![]);
        e.ambient = ambient;
        e
    }

    #[test]
    fn resolve_zero_carriers_is_legacy() {
        let entities = vec![entity_with_ambient(None), entity_with_ambient(None)];
        let resolved = resolve_ambient(&entities);
        assert_eq!(resolved.sky, LEGACY_AMBIENT_SKY);
        assert_eq!(resolved.equator, LEGACY_AMBIENT_EQUATOR);
        assert_eq!(resolved.ground, LEGACY_AMBIENT_GROUND);
        assert_eq!(resolved.intensity, None);
        assert_eq!(resolved.source, AmbientSource::Legacy);
        assert_eq!(resolved.extra_carriers, 0);
    }

    #[test]
    fn resolve_one_carrier_is_explicit() {
        let amb = AmbientComponent {
            sky: [0.1, 0.2, 0.3],
            equator: [0.4, 0.5, 0.6],
            ground: [0.7, 0.8, 0.9],
            intensity: 2.0,
            skybox_material: Some("CieloDia".to_string()),
        };
        let entities = vec![
            entity_with_ambient(None),
            entity_with_ambient(Some(amb.clone())),
        ];
        let resolved = resolve_ambient(&entities);
        assert_eq!(resolved.sky, amb.sky);
        assert_eq!(resolved.equator, amb.equator);
        assert_eq!(resolved.ground, amb.ground);
        assert_eq!(resolved.intensity, Some(2.0));
        assert_eq!(resolved.skybox_material.as_deref(), Some("CieloDia"));
        assert_eq!(resolved.source, AmbientSource::Explicit);
        assert_eq!(resolved.extra_carriers, 0);
    }

    #[test]
    fn resolve_two_carriers_uses_first_and_counts_extra() {
        let first = AmbientComponent {
            sky: [0.1, 0.1, 0.1],
            ..Default::default()
        };
        let second = AmbientComponent {
            sky: [0.9, 0.9, 0.9],
            ..Default::default()
        };
        let entities = vec![
            entity_with_ambient(Some(first.clone())),
            entity_with_ambient(Some(second)),
        ];
        let resolved = resolve_ambient(&entities);
        assert_eq!(resolved.sky, first.sky);
        assert_eq!(resolved.source, AmbientSource::Explicit);
        assert_eq!(resolved.extra_carriers, 1);
    }

    #[test]
    fn resolve_ignores_inactive_carrier() {
        let mut e = entity_with_ambient(Some(AmbientComponent::default()));
        e.active = false;
        let resolved = resolve_ambient(&[e]);
        assert_eq!(resolved.source, AmbientSource::Legacy);
        assert_eq!(resolved.intensity, None);
    }

    #[test]
    fn resolve_sanitizes_negative_and_non_finite_channels() {
        let amb = AmbientComponent {
            sky: [-1.0, f32::NAN, f32::INFINITY],
            equator: [f32::NEG_INFINITY, 0.5, -0.0001],
            ground: [0.0, 1.0, 2.0],
            intensity: f32::NAN,
            skybox_material: Some("  ".to_string()),
        };
        let entities = vec![entity_with_ambient(Some(amb))];
        let resolved = resolve_ambient(&entities);
        // No finito (NaN, ±∞) o negativo -> 0.0; el 2.0 HDR se conserva.
        assert_eq!(resolved.sky, [0.0, 0.0, 0.0]);
        assert_eq!(resolved.equator, [0.0, 0.5, 0.0]);
        assert_eq!(resolved.ground, [0.0, 1.0, 2.0]);
        assert_eq!(resolved.intensity, Some(1.0));
        // Nombre de skybox en blanco se sanea a None.
        assert_eq!(resolved.skybox_material, None);
    }

    #[test]
    fn resolve_clamps_intensity_to_0_8_range() {
        let too_high = AmbientComponent {
            intensity: 100.0,
            ..Default::default()
        };
        let too_low = AmbientComponent {
            intensity: -5.0,
            ..Default::default()
        };
        let r_high = resolve_ambient(&[entity_with_ambient(Some(too_high))]);
        let r_low = resolve_ambient(&[entity_with_ambient(Some(too_low))]);
        assert_eq!(r_high.intensity, Some(8.0));
        assert_eq!(r_low.intensity, Some(0.0));
    }

    // --- Equivalencia de fórmula ---

    fn old_formula(normal_y: f32, intensity: f32) -> [f32; 3] {
        let g = [0.62_f32, 0.58, 0.55];
        let s = [0.82_f32, 0.88, 1.0];
        let t = normal_y * 0.5 + 0.5;
        let hemi = 0.45 + 0.55 * t;
        let mix3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let color = mix3(g, s, t);
        [
            intensity * hemi * color[0],
            intensity * hemi * color[1],
            intensity * hemi * color[2],
        ]
    }

    fn new_formula(
        normal_y: f32,
        intensity: f32,
        sky: [f32; 3],
        equator: [f32; 3],
        ground: [f32; 3],
    ) -> [f32; 3] {
        let pole = if normal_y >= 0.0 { sky } else { ground };
        let t = normal_y.abs();
        let mix3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let color = mix3(equator, pole, t);
        [
            intensity * color[0],
            intensity * color[1],
            intensity * color[2],
        ]
    }

    #[test]
    fn equivalence_exact_at_stops_for_lit_and_unlit() {
        for intensity in [LEGACY_AMBIENT_INTENSITY_LIT, LEGACY_AMBIENT_INTENSITY_UNLIT] {
            for ny in [-1.0_f32, 0.0, 1.0] {
                let old = old_formula(ny, intensity);
                let new = new_formula(
                    ny,
                    intensity,
                    LEGACY_AMBIENT_SKY,
                    LEGACY_AMBIENT_EQUATOR,
                    LEGACY_AMBIENT_GROUND,
                );
                approx_eq3(old, new, EPS);
            }
        }
    }

    #[test]
    fn equivalence_error_bounded_over_201_samples() {
        let intensity = LEGACY_AMBIENT_INTENSITY_LIT;
        let s = [0.82_f32, 0.88, 1.0];
        let g = [0.62_f32, 0.58, 0.55];
        for i in 0..=200 {
            let ny = -1.0 + 2.0 * (i as f32) / 200.0;
            let old = old_formula(ny, intensity);
            let new = new_formula(
                ny,
                intensity,
                LEGACY_AMBIENT_SKY,
                LEGACY_AMBIENT_EQUATOR,
                LEGACY_AMBIENT_GROUND,
            );
            for c in 0..3 {
                let diff = new[c] - old[c];
                let upper = 0.034375 * intensity * (s[c] - g[c]);
                assert!(diff >= -1e-5, "canal {c} ny={ny}: diff {diff} < 0");
                assert!(
                    diff <= upper + 1e-5,
                    "canal {c} ny={ny}: diff {diff} > cota {upper}"
                );
            }
        }
    }

    #[test]
    fn equivalence_error_at_half_stops_matches_expected() {
        let intensity = LEGACY_AMBIENT_INTENSITY_LIT;
        let expected = [0.001719_f32, 0.002578, 0.003867];
        for &ny in &[0.5_f32, -0.5_f32] {
            let old = old_formula(ny, intensity);
            let new = new_formula(
                ny,
                intensity,
                LEGACY_AMBIENT_SKY,
                LEGACY_AMBIENT_EQUATOR,
                LEGACY_AMBIENT_GROUND,
            );
            for c in 0..3 {
                let diff = (new[c] - old[c]).abs();
                assert!(
                    (diff - expected[c]).abs() <= 1e-5,
                    "ny={ny} canal {c}: diff {diff} esperado {}",
                    expected[c]
                );
            }
        }
    }

    #[test]
    fn equivalence_continuous_at_zero() {
        let intensity = LEGACY_AMBIENT_INTENSITY_LIT;
        let eps = 1e-4_f32;
        let below = new_formula(
            -eps,
            intensity,
            LEGACY_AMBIENT_SKY,
            LEGACY_AMBIENT_EQUATOR,
            LEGACY_AMBIENT_GROUND,
        );
        let above = new_formula(
            eps,
            intensity,
            LEGACY_AMBIENT_SKY,
            LEGACY_AMBIENT_EQUATOR,
            LEGACY_AMBIENT_GROUND,
        );
        let at_zero = new_formula(
            0.0,
            intensity,
            LEGACY_AMBIENT_SKY,
            LEGACY_AMBIENT_EQUATOR,
            LEGACY_AMBIENT_GROUND,
        );
        approx_eq3(below, at_zero, 1e-3);
        approx_eq3(above, at_zero, 1e-3);
    }
}

// G5: valores re-autorados de la Demo FPS Polygon (look URP). El test
// carga la escena real y afirma los valores de diseño; si alguien los
// toca a mano en el JSON, esto lo caza.
#[cfg(test)]
mod g5_demo_values {
    use super::*;

    #[test]
    fn g5_demo_values() {
        let data = include_str!("../../../assets/scenes/DemoFpsPolygon.scene.json");
        // SIGNO X (.84): la escena ya es objeto v2; se parsea por el
        // punto único (parsear_escena), no como array desnudo.
        let entities: Vec<EntityData> = parsear_escena(data)
            .map(|(_, entities)| entities)
            .unwrap_or_else(|e| panic!("JSON inválido en DemoFpsPolygon.scene.json: {e}"));

        let post = resolve_post(&entities);
        assert!(
            (post.exposure - 1.0).abs() < 1e-6,
            "exposure debe ser 1.0, es {}",
            post.exposure
        );

        let ambient = resolve_ambient(&entities);
        assert_eq!(ambient.sky, URP_AMBIENT_SKY, "sky debe ser el valor URP de referencia");
        assert_eq!(
            ambient.equator, URP_AMBIENT_EQUATOR,
            "equator debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.ground, URP_AMBIENT_GROUND,
            "ground debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.intensity,
            Some(URP_AMBIENT_INTENSITY),
            "ambient intensity debe ser {}",
            URP_AMBIENT_INTENSITY
        );

        let sol = entities
            .iter()
            .find(|e| e.id == 2)
            .expect("no se encontró la entidad Sol (id 2)");
        let intensity = sol
            .light
            .as_ref()
            .expect("la entidad Sol no tiene light")
            .intensity;
        assert!(
            (intensity - 1.0).abs() < 1e-6,
            "intensidad autorada del Sol debe ser 1.0, es {intensity}"
        );
    }

    /// G5 Plat3D: migración SIN cambio de look. Las escenas de
    /// producto de Plat3D llevan escritos los valores equivalentes a
    /// los que el motor aplicaba por defecto (ambiente LEGACY y
    /// exposición 1,5): su aspecto está validado y este pin impide
    /// que una edición futura lo mueva sin querer.
    #[test]
    fn g5_plat3d_valores() {
        let escenas: [(&str, &str); 5] = [
            ("Plat3D_L1", include_str!("../../../assets/scenes/Plat3D_L1.scene.json")),
            ("Plat3D_L2", include_str!("../../../assets/scenes/Plat3D_L2.scene.json")),
            ("Plat3D_L3", include_str!("../../../assets/scenes/Plat3D_L3.scene.json")),
            ("Plat3D_Menu", include_str!("../../../assets/scenes/Plat3D_Menu.scene.json")),
            (
                "Plat3D_Victory",
                include_str!("../../../assets/scenes/Plat3D_Victory.scene.json"),
            ),
        ];
        for (nombre, data) in escenas {
            let entities: Vec<EntityData> = parsear_escena(data)
                .map(|(_, entities)| entities)
                .unwrap_or_else(|e| panic!("JSON inválido en {nombre}.scene.json: {e}"));

            let post = resolve_post(&entities);
            assert!(
                (post.exposure - LEGACY_POST_EXPOSURE).abs() < 1e-6,
                "{nombre}: exposure debe ser {LEGACY_POST_EXPOSURE}, es {}",
                post.exposure
            );

            let ambient = resolve_ambient(&entities);
            assert_eq!(ambient.sky, LEGACY_AMBIENT_SKY, "{nombre}: sky debe ser el LEGACY");
            assert_eq!(
                ambient.equator, LEGACY_AMBIENT_EQUATOR,
                "{nombre}: equator debe ser el LEGACY"
            );
            assert_eq!(
                ambient.ground, LEGACY_AMBIENT_GROUND,
                "{nombre}: ground debe ser el LEGACY"
            );
            assert_eq!(
                ambient.intensity,
                Some(LEGACY_AMBIENT_INTENSITY_LIT),
                "{nombre}: ambient intensity debe ser {LEGACY_AMBIENT_INTENSITY_LIT}"
            );

            let sol = entities
                .iter()
                .filter_map(|e| e.light.as_ref())
                .find(|l| l.light_type == "Directional")
                .unwrap_or_else(|| panic!("{nombre}: sin luz direccional"));
            assert!(
                (sol.intensity - 1.0).abs() < 1e-6,
                "{nombre}: la luz direccional debe valer 1.0, es {}",
                sol.intensity
            );
        }
    }

    /// G5 Fase9Escaparate: look NUEVO completo. A diferencia de
    /// Plat3D (que conserva su look), el escaparate pasa al ambiente
    /// URP de referencia con intensidad 1,0 y a exposición 1,0. El sol
    /// (0,45) y las puntuales (1,2 / 1,2 / 1,4) NO se tocan: este pin
    /// fija tanto lo que cambia como lo que queda intacto.
    #[test]
    fn g5_fase9_valores() {
        let data = include_str!("../../../assets/scenes/Fase9Escaparate.scene.json");
        let entities: Vec<EntityData> = parsear_escena(data)
            .map(|(_, entities)| entities)
            .unwrap_or_else(|e| panic!("JSON inválido en Fase9Escaparate.scene.json: {e}"));

        let ambient = resolve_ambient(&entities);
        assert_eq!(ambient.sky, URP_AMBIENT_SKY, "sky debe ser el valor URP de referencia");
        assert_eq!(
            ambient.equator, URP_AMBIENT_EQUATOR,
            "equator debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.ground, URP_AMBIENT_GROUND,
            "ground debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.intensity,
            Some(URP_AMBIENT_INTENSITY),
            "ambient intensity debe ser {}",
            URP_AMBIENT_INTENSITY
        );

        let post = resolve_post(&entities);
        assert!(
            (post.exposure - 1.0).abs() < 1e-6,
            "exposure debe ser 1.0, es {}",
            post.exposure
        );
        assert!(
            (post.intensity - LEGACY_POST_INTENSITY).abs() < 1e-6,
            "post intensity no se toca: debe ser {LEGACY_POST_INTENSITY}, es {}",
            post.intensity
        );
        assert!(
            (post.vignette - LEGACY_POST_VIGNETTE).abs() < 1e-6,
            "vignette no se toca: debe ser {LEGACY_POST_VIGNETTE}, es {}",
            post.vignette
        );

        let sol = entities
            .iter()
            .filter_map(|e| e.light.as_ref())
            .find(|l| l.light_type == "Directional")
            .expect("Fase9Escaparate: sin luz direccional");
        assert!(
            (sol.intensity - 0.45).abs() < 1e-6,
            "el sol no se toca: debe valer 0.45, es {}",
            sol.intensity
        );

        let mut puntuales: Vec<f32> = entities
            .iter()
            .filter_map(|e| e.light.as_ref())
            .filter(|l| l.light_type == "Point")
            .map(|l| l.intensity)
            .collect();
        puntuales.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(
            puntuales,
            vec![1.2, 1.2, 1.4],
            "las puntuales no se tocan: deben ser 1.2, 1.2 y 1.4"
        );
    }

    /// G5 DayNightTest: la escena del ciclo pasa al ambiente URP de
    /// referencia (día) y a exposición 1,0. El sol queda autorado a
    /// 1,05 — el pico contra el que `Plat3DDayNight` escribió su
    /// curva; el script ahora lee ese pico de la escena y escala —
    /// y la «Luz Nocturna» puntual sigue a 0,0 (la enciende
    /// Plat3DNightGlow de noche). La modulación del AMBIENTE por el
    /// ciclo queda fuera: no hay API de ambiente en scripting.
    #[test]
    fn g5_daynight_valores() {
        let data = include_str!("../../../assets/scenes/DayNightTest.scene.json");
        let entities: Vec<EntityData> = parsear_escena(data)
            .map(|(_, entities)| entities)
            .unwrap_or_else(|e| panic!("JSON inválido en DayNightTest.scene.json: {e}"));

        let ambient = resolve_ambient(&entities);
        assert_eq!(ambient.sky, URP_AMBIENT_SKY, "sky debe ser el valor URP de referencia");
        assert_eq!(
            ambient.equator, URP_AMBIENT_EQUATOR,
            "equator debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.ground, URP_AMBIENT_GROUND,
            "ground debe ser el valor URP de referencia"
        );
        assert_eq!(
            ambient.intensity,
            Some(URP_AMBIENT_INTENSITY),
            "ambient intensity debe ser {}",
            URP_AMBIENT_INTENSITY
        );

        let post = resolve_post(&entities);
        assert!(
            (post.exposure - 1.0).abs() < 1e-6,
            "exposure debe ser 1.0, es {}",
            post.exposure
        );

        let sol = entities
            .iter()
            .filter_map(|e| e.light.as_ref())
            .find(|l| l.light_type == "Directional")
            .expect("DayNightTest: sin luz direccional");
        assert!(
            (sol.intensity - 1.05).abs() < 1e-6,
            "el sol no se toca: debe valer 1.05 (pico de la curva), es {}",
            sol.intensity
        );

        let nocturna = entities
            .iter()
            .filter_map(|e| e.light.as_ref())
            .find(|l| l.light_type == "Point")
            .expect("DayNightTest: sin luz puntual (Luz Nocturna)");
        assert!(
            nocturna.intensity.abs() < 1e-6,
            "la Luz Nocturna no se toca: debe valer 0.0, es {}",
            nocturna.intensity
        );
    }
}

#[cfg(test)]
mod g2_post_tests {
    use super::*;

    #[test]
    fn post_default_values() {
        let p = PostComponent::default();
        assert_eq!(p.exposure, 1.0);
        assert_eq!(p.intensity, 0.3);
        assert_eq!(p.vignette, 0.22);
    }

    #[test]
    fn post_resolve_explicit() {
        let mut e = EntityData::new(1, "E".into(), vec!["Transform".into()]);
        e.post = Some(PostComponent { exposure: 1.0, intensity: 0.5, vignette: 0.1, ..Default::default() });
        let resolved = resolve_post(&[e]);
        assert_eq!(resolved.exposure, 1.0);
        assert_eq!(resolved.intensity, 0.5);
        assert_eq!(resolved.vignette, 0.1);
        assert_eq!(resolved.source, PostSource::Explicit);
    }

    #[test]
    fn post_resolve_first_active_wins() {
        let mut e1 = EntityData::new(1, "A".into(), vec!["Transform".into()]);
        e1.post = Some(PostComponent { exposure: 1.0, intensity: 0.4, vignette: 0.2, ..Default::default() });
        let mut e2 = EntityData::new(2, "B".into(), vec!["Transform".into()]);
        e2.post = Some(PostComponent { exposure: 2.0, intensity: 0.9, vignette: 0.9, ..Default::default() });
        e2.active = false;
        let resolved = resolve_post(&[e1, e2]);
        assert_eq!(resolved.exposure, 1.0);
        assert_eq!(resolved.intensity, 0.4);
        assert_eq!(resolved.vignette, 0.2);
        assert_eq!(resolved.source, PostSource::Explicit);
        assert_eq!(resolved.extra_carriers, 0);
    }

    #[test]
    fn post_resolve_legacy() {
        let e = EntityData::new(1, "E".into(), vec!["Transform".into()]);
        let resolved = resolve_post(&[e]);
        assert_eq!(resolved.exposure, 1.5);
        assert_eq!(resolved.intensity, 0.3);
        assert_eq!(resolved.vignette, 0.22);
        assert_eq!(resolved.source, PostSource::Legacy);
    }

    #[test]
    fn post_resolve_sanitizes() {
        let mut e = EntityData::new(1, "E".into(), vec!["Transform".into()]);
        e.post = Some(PostComponent {
            exposure: f32::NAN,
            intensity: -2.0,
            vignette: f32::INFINITY,
            ..Default::default()
        });
        let resolved = resolve_post(&[e.clone()]);
        assert_eq!(resolved.exposure, 1.0);
        assert_eq!(resolved.intensity, 0.3);
        assert_eq!(resolved.vignette, 0.22);

        e.post = Some(PostComponent { exposure: 99.0, intensity: 0.3, vignette: 0.22, ..Default::default() });
        let resolved = resolve_post(&[e]);
        assert_eq!(resolved.exposure, 8.0);
    }

    #[test]
    fn post_serde_roundtrip() {
        let json = r#"{"exposure": 2.0}"#;
        let parsed: PostComponent = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.exposure, 2.0);
        assert_eq!(parsed.intensity, 0.3);
        assert_eq!(parsed.vignette, 0.22);
        // Escena anterior a los campos PPSv2: defectos heredados.
        assert_eq!(parsed.tonemapper, 2);
        assert_eq!(parsed.bloom_threshold, 1.0);
        assert_eq!(parsed.vignette_color, [0.0, 0.0, 0.0]);
        assert_eq!(parsed.saturation, 0.0);
        assert_eq!(parsed.contrast, 0.0);
    }

    #[test]
    fn post_resolve_ppsv2_fields_and_sanitize() {
        let mut e = EntityData::new(1, "E".into(), vec!["Transform".into()]);
        e.post = Some(PostComponent {
            exposure: 0.5,
            intensity: 1.2,
            vignette: 0.4,
            tonemapper: 1,
            bloom_threshold: 0.8,
            vignette_color: [0.1, 0.0, 0.2],
            saturation: -20.0,
            contrast: 15.0,
        });
        let r = resolve_post(&[e.clone()]);
        assert_eq!(r.tonemapper, 1);
        assert_eq!(r.bloom_threshold, 0.8);
        assert_eq!(r.vignette_color, [0.1, 0.0, 0.2]);
        assert_eq!(r.saturation, -20.0);
        assert_eq!(r.contrast, 15.0);

        // Fuera de rango / no finitos: acotado o defecto, nunca NaN.
        e.post = Some(PostComponent {
            tonemapper: 7,
            bloom_threshold: f32::NAN,
            vignette_color: [-1.0, f32::INFINITY, 99.0],
            saturation: 500.0,
            contrast: f32::NAN,
            ..Default::default()
        });
        let r = resolve_post(&[e]);
        assert_eq!(r.tonemapper, 2);
        assert_eq!(r.bloom_threshold, 1.0);
        assert_eq!(r.vignette_color, [0.0, 0.0, 4.0]);
        assert_eq!(r.saturation, 100.0);
        assert_eq!(r.contrast, 0.0);

        // Sin portador: legacy completo, ACES y grading neutro.
        let r = resolve_post(&[]);
        assert_eq!(r.tonemapper, 2);
        assert_eq!(r.bloom_threshold, 1.0);
        assert_eq!(r.vignette_color, [0.0, 0.0, 0.0]);
        assert_eq!(r.saturation, 0.0);
        assert_eq!(r.contrast, 0.0);
    }
}

#[cfg(test)]
mod migrate_ambient_tests {


    use super::*;

    fn entity_with_light(id: u64, name: &str) -> EntityData {
        let mut e = EntityData::new(id, name.into(), vec!["Transform".into(), "Light".into()]);
        e.light = Some(LightData::default());
        e
    }

    #[test]
    fn migrate_adds_carrier_with_sun() {
        let mut entities = vec![
            entity_with_light(1, "Sun"),
            EntityData::new(2, "Other".into(), vec!["Transform".into()]),
        ];
        let result = migrate_scene_ambient(&mut entities, 3);
        assert_eq!(result, Some(LEGACY_AMBIENT_INTENSITY_LIT));
        assert_eq!(entities.len(), 3);
        let last = entities.last().unwrap();
        assert_eq!(last.name, "Ambiente");
        let amb = last.ambient.as_ref().unwrap();
        assert_eq!(amb.sky, LEGACY_AMBIENT_SKY);
        assert_eq!(amb.equator, LEGACY_AMBIENT_EQUATOR);
        assert_eq!(amb.ground, LEGACY_AMBIENT_GROUND);
        assert_eq!(amb.intensity, LEGACY_AMBIENT_INTENSITY_LIT);
    }

    #[test]
    fn migrate_adds_carrier_without_sun() {
        let mut entities = vec![EntityData::new(1, "Other".into(), vec!["Transform".into()])];
        let result = migrate_scene_ambient(&mut entities, 2);
        assert_eq!(result, Some(LEGACY_AMBIENT_INTENSITY_UNLIT));
        assert_eq!(
            entities.last().unwrap().ambient.as_ref().unwrap().intensity,
            LEGACY_AMBIENT_INTENSITY_UNLIT
        );
    }

    #[test]
    fn migrate_is_idempotent() {
        let mut entities = vec![entity_with_light(1, "Sun")];
        assert_eq!(
            migrate_scene_ambient(&mut entities, 2),
            Some(LEGACY_AMBIENT_INTENSITY_LIT)
        );
        let len_after_first = entities.len();
        assert_eq!(migrate_scene_ambient(&mut entities, 3), None);
        assert_eq!(entities.len(), len_after_first);
    }

    #[test]
    fn migrate_preserves_other_entities() {
        // EntityData no deriva PartialEq: se compara por su JSON.
        let original = vec![
            entity_with_light(1, "Sun"),
            EntityData::new(2, "Other".into(), vec!["Transform".into()]),
        ];
        let mut entities = original.clone();
        migrate_scene_ambient(&mut entities, 3);
        assert_eq!(
            serde_json::to_value(&entities[0]).unwrap(),
            serde_json::to_value(&original[0]).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&entities[1]).unwrap(),
            serde_json::to_value(&original[1]).unwrap()
        );
    }

    /// Verificación G1 de los ficheros reales: cada escena del
    /// directorio (GLASS_MIGRATE_DIR o ../../assets/scenes desde el
    /// crate) carga con el cargador del motor y resuelve su ambiente
    /// como Explicit con exactamente un portador. La migración en sí
    /// se hizo editando el JSON en su formato de lista (el guardador
    /// del motor escribe otro formato envuelto; ver el registro G1).
    /// `cargo test -p glass_core -- --ignored verify_scene_files_ambient`
    #[test]
    #[ignore]
    fn verify_scene_files_ambient() {
        let dir = std::env::var("GLASS_MIGRATE_DIR")
            .unwrap_or_else(|_| "../../assets/scenes".to_string());
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("no se pudo leer {dir}: {e}"))
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().ends_with(".scene.json"))
                    .unwrap_or(false)
            })
            .collect();
        paths.sort();
        assert!(!paths.is_empty(), "sin escenas en {dir}");
        for path in &paths {
            let mut state = SceneState::new();
            state
                .load_from_json(path.to_str().unwrap())
                .unwrap_or_else(|e| panic!("carga {}: {e}", path.display()));
            let amb = state.ambient_settings();
            assert_eq!(
                amb.source,
                AmbientSource::Explicit,
                "{} sin portador explícito",
                path.display()
            );
            assert_eq!(amb.extra_carriers, 0, "{} con portadores extra", path.display());
            assert_eq!(amb.sky, LEGACY_AMBIENT_SKY);
            assert_eq!(amb.equator, LEGACY_AMBIENT_EQUATOR);
            assert_eq!(amb.ground, LEGACY_AMBIENT_GROUND);
        }
        println!("verificadas {} escenas", paths.len());
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::*;

    /// Constructor de apoyo de los tests: entidad con nombre, estado
    /// activo y el componente de sombra dado.
    fn entidad(nombre: &str, active: bool, shadow: Option<ShadowComponent>) -> EntityData {
        let mut e = EntityData::new(0, nombre.to_string(), vec!["Transform".to_string()]);
        e.active = active;
        e.shadow = shadow;
        e
    }

    #[test]
    fn default_del_componente_es_el_historico() {
        assert_eq!(
            ShadowComponent::default(),
            ShadowComponent { half_extent: SHADOW_DEFAULT_HALF_EXTENT, map_size: SHADOW_DEFAULT_MAP_SIZE }
        );
    }

    #[test]
    fn sombra_sin_portador_es_legacy() {
        let r = resolve_shadow(&[]);
        assert_eq!(r.half_extent, 25.0);
        assert_eq!(r.map_size, 2048);
        assert_eq!(r.source, ShadowSource::Legacy);
        assert_eq!(r.extra_carriers, 0);

        // Ni las entidades sin componente ni las inactivas cambian eso.
        let r = resolve_shadow(&[entidad("Suelo", true, None), entidad("Ambiente", false, None)]);
        assert_eq!(r, ResolvedShadow::legacy());
    }

    #[test]
    fn sombra_con_portador_usa_sus_valores() {
        let e = entidad("Ambiente", true, Some(ShadowComponent { half_extent: 40.0, map_size: 4096 }));
        let r = resolve_shadow(&[e]);
        assert_eq!(
            r,
            ResolvedShadow { half_extent: 40.0, map_size: 4096, source: ShadowSource::Explicit, extra_carriers: 0 }
        );
    }

    #[test]
    fn half_extent_fuera_de_rango_se_recorta() {
        let e = entidad("Ambiente", true, Some(ShadowComponent { half_extent: 500.0, map_size: 2048 }));
        assert_eq!(resolve_shadow(&[e]).half_extent, 120.0);
    }

    #[test]
    fn half_extent_no_finito_cae_al_default() {
        let e = entidad("Ambiente", true, Some(ShadowComponent { half_extent: f32::NAN, map_size: 2048 }));
        assert_eq!(resolve_shadow(&[e]).half_extent, 25.0);
    }

    #[test]
    fn map_size_se_ajusta_al_permitido_mas_cercano() {
        // 3000 está a 952 de 2048 y a 1096 de 4096; 3500 al revés.
        let casos = [(3000u32, 2048u32), (3500, 4096), (0, 2048), (1, 1024), (1024, 1024), (1536, 2048), (100_000, 4096)];
        for (entrada, esperado) in casos {
            let e = entidad("Ambiente", true, Some(ShadowComponent { half_extent: 25.0, map_size: entrada }));
            assert_eq!(resolve_shadow(&[e]).map_size, esperado, "map_size de entrada {entrada}");
        }
    }

    #[test]
    fn portador_inactivo_se_ignora() {
        let inactivo = entidad("Ambiente viejo", false, Some(ShadowComponent { half_extent: 40.0, map_size: 4096 }));
        assert_eq!(resolve_shadow(std::slice::from_ref(&inactivo)), ResolvedShadow::legacy());

        let activo = entidad("Ambiente", true, Some(ShadowComponent { half_extent: 30.0, map_size: 1024 }));
        let r = resolve_shadow(&[inactivo, activo]);
        assert_eq!((r.half_extent, r.map_size), (30.0, 1024));
        assert_eq!(r.extra_carriers, 0);
    }

    #[test]
    fn dos_portadores_gana_el_primero() {
        let a = entidad("Ambiente", true, Some(ShadowComponent { half_extent: 40.0, map_size: 1024 }));
        let b = entidad("Ambiente Secundario", true, Some(ShadowComponent { half_extent: 60.0, map_size: 4096 }));
        let r = resolve_shadow(&[a, b]);
        assert_eq!((r.half_extent, r.map_size), (40.0, 1024));
        assert_eq!(r.source, ShadowSource::Explicit);
        assert_eq!(r.extra_carriers, 1);
    }
}

#[cfg(test)]
mod sombras_dato_escena {
    use super::*;

    /// Pin del bloque de sombras: las escenas autoradas llevan la caja
    /// como dato en su entidad de ajustes y resuelven a esos valores;
    /// una escena sin autorar resuelve a los históricos (25 m / 2048).
    fn resuelta(archivo: &str) -> ResolvedShadow {
        let entities: Vec<EntityData> = parsear_escena(archivo)
            .map(|(_, entities)| entities)
            .unwrap_or_else(|e| panic!("JSON inválido: {e}"));
        resolve_shadow(&entities)
    }

    #[test]
    fn escenas_autoradas_resuelven_a_su_caja() {
        let casos: [(&str, f32, u32); 9] = [
            (include_str!("../../../assets/scenes/DemoFpsPolygon.scene.json"), 40.0, 4096),
            (include_str!("../../../assets/scenes/DemoVerif.scene.json"), 40.0, 4096),
            (include_str!("../../../assets/scenes/Plat3D_L1.scene.json"), 20.0, 2048),
            (include_str!("../../../assets/scenes/Plat3D_L2.scene.json"), 20.0, 2048),
            (include_str!("../../../assets/scenes/Plat3D_L3.scene.json"), 20.0, 2048),
            (include_str!("../../../assets/scenes/Plat3D_Menu.scene.json"), 12.0, 2048),
            (include_str!("../../../assets/scenes/Plat3D_Victory.scene.json"), 12.0, 2048),
            (include_str!("../../../assets/scenes/DayNightTest.scene.json"), 12.0, 2048),
            (include_str!("../../../assets/scenes/Fase9Escaparate.scene.json"), 20.0, 2048),
        ];
        for (archivo, half, size) in casos {
            let r = resuelta(archivo);
            assert_eq!(r.source, ShadowSource::Explicit);
            assert_eq!((r.half_extent, r.map_size), (half, size));
        }
    }

    #[test]
    fn escena_sin_autorar_resuelve_legacy() {
        let r = resuelta(include_str!("../../../assets/scenes/AnimFsmTest.scene.json"));
        assert_eq!(r, ResolvedShadow::legacy());
    }

    #[test]
    fn derivar_ui_desde_scripts_ugui() {
        let mut e = EntityData::new(1, "Boton".into(), vec!["Script".into()]);
        let mut img = ScriptComponentData {
            class_name: "UnityEngine.UI.Image".into(),
            ..ScriptComponentData::default()
        };
        img.campos.insert(
            "m_Color".into(),
            serde_json::json!({"r": 0.0, "g": 0.0, "b": 0.0, "a": 0.55}),
        );
        img.campos.insert("m_RaycastTarget".into(), serde_json::json!(1));
        img.campos.insert("m_Type".into(), serde_json::json!(2));
        e.add_script(img);
        let mut txt = ScriptComponentData {
            class_name: "UnityEngine.UI.Text".into(),
            ..ScriptComponentData::default()
        };
        txt.campos
            .insert("m_Text".into(), serde_json::json!("Spawn"));
        txt.campos.insert(
            "m_FontData".into(),
            serde_json::json!({"m_FontSize": 24, "m_Alignment": 4}),
        );
        e.add_script(txt);
        derivar_ui_desde_scripts(&mut e, &|_| None);
        let ui = e.ui_image.clone().expect("ui_image derivado");
        assert_eq!(ui.color[3], 0.55);
        assert_eq!(ui.image_type, "Tiled");
        assert!(ui.raycast_target);
        let t = e.ui_text.clone().expect("ui_text derivado");
        assert_eq!(t.text, "Spawn");
        assert_eq!(t.font_size, 24.0);
        assert_eq!(t.align, "Center");
        assert!(e.components.iter().any(|c| c == "Image"));
        // Idempotente: no pisa lo derivado/autorado.
        derivar_ui_desde_scripts(&mut e, &|_| Some("x.png".into()));
        assert_eq!(e.ui_text.as_ref().unwrap().text, "Spawn");
    }

    #[test]
    fn derivar_ui_tmp_cadena_y_numero() {
        // TMP con campos uGUI y m_Text numerico YAML (contador).
        let mut e = EntityData::new(10, "Ammo".into(), vec!["Script".into()]);
        let mut tmp = ScriptComponentData {
            class_name: "TMPro.TextMeshProUGUI".into(),
            ..ScriptComponentData::default()
        };
        tmp.campos.insert("m_Text".into(), serde_json::json!(30));
        tmp.campos.insert(
            "m_FontData".into(),
            serde_json::json!({"m_FontSize": 36, "m_Alignment": 8}),
        );
        e.add_script(tmp);
        derivar_ui_desde_scripts(&mut e, &|_| None);
        let t = e.ui_text.clone().expect("ui_text TMP derivado");
        assert_eq!(t.text, "30");
        assert_eq!(t.font_size, 36.0);
        assert_eq!(t.align, "Right");
        assert!(e.components.iter().any(|c| c == "Text"));

        // TMP nativo: m_text cadena + m_fontSize/m_fontColor.
        let mut e2 = EntityData::new(11, "Salud".into(), vec!["Script".into()]);
        let mut tmp2 = ScriptComponentData {
            class_name: "TMPro.TextMeshProUGUI".into(),
            ..ScriptComponentData::default()
        };
        tmp2.campos
            .insert("m_text".into(), serde_json::json!("100"));
        tmp2.campos.insert("m_fontSize".into(), serde_json::json!(28));
        tmp2.campos.insert(
            "m_fontColor".into(),
            serde_json::json!({"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}),
        );
        e2.add_script(tmp2);
        derivar_ui_desde_scripts(&mut e2, &|_| None);
        let t2 = e2.ui_text.clone().expect("ui_text TMP nativo");
        assert_eq!(t2.text, "100");
        assert_eq!(t2.font_size, 28.0);
        assert_eq!(t2.color, [1.0, 0.0, 0.0, 1.0]);

        // UI.Text numerico flotante entero y decimal.
        for (valor, esperado) in [(serde_json::json!(4.0), "4"), (serde_json::json!(2.5), "2.5")] {
            let mut e3 = EntityData::new(12, "N".into(), vec!["Script".into()]);
            let mut tx = ScriptComponentData {
                class_name: "UnityEngine.UI.Text".into(),
                ..ScriptComponentData::default()
            };
            tx.campos.insert("m_Text".into(), valor);
            e3.add_script(tx);
            derivar_ui_desde_scripts(&mut e3, &|_| None);
            assert_eq!(e3.ui_text.unwrap().text, esperado);
        }
    }

    #[test]
    fn derivar_ui_boton_personalizado_selectable() {
        // Script de proyecto que hereda de Selectable con m_OnClick:
        // debe derivar ui_button aunque no sea UnityEngine.UI.Button.
        let mut e = EntityData::new(2, "SpawnButton".into(), vec!["Script".into()]);
        let mut btn = ScriptComponentData {
            class_name: "MultiInputButton".into(),
            ..ScriptComponentData::default()
        };
        for (k, v) in [
            ("m_OnClick", serde_json::json!({})),
            ("m_Interactable", serde_json::json!(1)),
            ("m_Transition", serde_json::json!(1)),
            ("m_Colors", serde_json::json!({})),
            ("m_TargetGraphic", serde_json::json!({})),
        ] {
            btn.campos.insert(k.into(), v);
        }
        e.add_script(btn);
        derivar_ui_desde_scripts(&mut e, &|_| None);
        assert!(e.ui_button.is_some(), "ui_button derivado de subclase");
        assert!(e.components.iter().any(|c| c == "Button"));

        // Un Selectable sin m_OnClick (Toggle/Slider) no se convierte.
        let mut t = EntityData::new(3, "Toggle".into(), vec!["Script".into()]);
        let mut tog = ScriptComponentData {
            class_name: "MiToggle".into(),
            ..ScriptComponentData::default()
        };
        for (k, v) in [
            ("m_OnValueChanged", serde_json::json!({})),
            ("m_Interactable", serde_json::json!(1)),
            ("m_Transition", serde_json::json!(1)),
            ("m_Colors", serde_json::json!({})),
            ("m_TargetGraphic", serde_json::json!({})),
        ] {
            tog.campos.insert(k.into(), v);
        }
        t.add_script(tog);
        derivar_ui_desde_scripts(&mut t, &|_| None);
        assert!(t.ui_button.is_none());
    }
}

#[cfg(test)]
mod generacion_escena_tests {
    use super::*;

    #[test]
    fn generacion_sube_en_replace_entities_y_con_bump() {
        // La generación es del proceso: otros tests en paralelo
        // reservan las suyas, así que se afirma monotonía, no valores.
        let mut scene = SceneState::new();
        assert_eq!(scene.generation, 0, "la escena nace en generación 0");
        scene.replace_entities(vec![EntityData::new(1, "A".into(), vec![])]);
        let g1 = scene.generation;
        assert!(g1 > 0);
        // Recargar LA MISMA escena (A→B→A) también estrena generación:
        // sin eso, una instancia vieja parecería de la escena nueva.
        scene.replace_entities(vec![EntityData::new(1, "A".into(), vec![])]);
        assert!(scene.generation > g1);
        let g2 = scene.generation;
        assert_eq!(scene.bump_generation(), scene.generation);
        assert!(scene.generation > g2);
    }

    #[test]
    fn foto_restaurada_no_retrocede_la_generacion() {
        // Ruta Play→2×LoadScene→Stop: la foto se clona al entrar en
        // Play, la generación avanza dos cargas, y al restaurar la
        // foto el bump debe quedar POR ENCIMA de la última carga,
        // no foto+1 (que retrocedía y duplicaba instancias vía
        // GetComponent bajo la generación vigente en C#).
        let mut scene = SceneState::new();
        scene.replace_entities(vec![EntityData::new(1, "A".into(), vec![])]);
        let foto = scene.clone();
        scene.replace_entities(vec![EntityData::new(1, "B".into(), vec![])]);
        scene.replace_entities(vec![EntityData::new(1, "C".into(), vec![])]);
        let vigente = scene.generation;
        let mut restaurada = foto;
        assert!(restaurada.generation < vigente, "la foto trae la generación vieja");
        restaurada.bump_generation();
        assert!(
            restaurada.generation > vigente,
            "restaurar nunca retrocede: {} > {vigente}",
            restaurada.generation
        );
    }

    #[test]
    fn script_refs_cuenta_ocurrencias_por_clase_en_orden() {
        let mut e = EntityData::new(7, "Doble".into(), vec!["Transform".into()]);
        for clase in ["Rotator", "Mover", "Rotator", "Rotator", "Mover"] {
            e.add_script(ScriptComponentData {
                class_name: clase.into(),
                ..ScriptComponentData::default()
            });
        }
        assert_eq!(
            e.script_refs(),
            vec![
                ("Rotator".to_string(), 0),
                ("Mover".to_string(), 0),
                ("Rotator".to_string(), 1),
                ("Rotator".to_string(), 2),
                ("Mover".to_string(), 1),
            ]
        );
        // Sin scripts, sin referencias; el singular heredado cuenta
        // como ocurrencia 0 de su clase.
        let sin = EntityData::new(8, "Vacia".into(), vec!["Transform".into()]);
        assert!(sin.script_refs().is_empty());
        let singular = EntityData::new(9, "Una".into(), vec!["Script".into()]);
        assert_eq!(
            singular.script_refs(),
            vec![("GlassEngine.Core.Scripts.PlayerController".to_string(), 0)]
        );
    }
}
