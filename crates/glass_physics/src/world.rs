use std::collections::{HashMap, HashSet, VecDeque};
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::pipeline::ChannelEventCollector;
use rapier3d::prelude::*;
use glass_core::scene::{JointData, WheelData};
use glass_core::TransformFfi;
use crate::material::{aplicar_material_en_sitio, apply_material, capsule_rotation, MaterialId, MaterialTable};
use glass_core::physics_material::PhysicsMaterial;
use rapier3d::na::UnitQuaternion;
use crate::types::{ContactInfo, ContactPointInfo, MAX_PUNTOS_CONTACTO,
    BodyHandle, BodyType, ColliderConfig, ColliderHandle, ColliderShape, ContactEvent,
    ContactKind,
};

/// Índice reservado para el Mesh Collider en las FFI `glass_collider_*`.
pub const INDICE_MESH_COLLIDER: u32 = u32::MAX;

/// Collider autorado y el material al que resuelve sin asset (legado del cuerpo o PROJECT_DEFAULT).
#[derive(Clone)]
pub struct ColliderSlot {
    pub handle: ColliderHandle,
    pub fallback: PhysicsMaterial,
}

/// Decisión (entity, index) → collider: el mapa se REGISTRA al adjuntar, en vez de
/// inferirse de `rb.colliders()`. Motivos: `rb.colliders()` mezcla el Mesh Collider y
/// cualquier collider añadido en runtime, y Rapier quita colliders del cuerpo con
/// `swap_remove`, así que tras una baja el orden de inserción deja de ser el de `colliders`.
/// `autorados[i]` es exactamente `colliders[i]` del componente; el Mesh Collider va aparte.
#[derive(Clone, Default)]
pub struct SlotsColliders {
    pub autorados: Vec<ColliderSlot>,
    pub mesh: Option<ColliderSlot>,
}

/// Layer Overrides efectivos de UN collider (Unity): unión de los del
/// propio collider y los de su Rigidbody. `include` añade capas a las
/// que la matriz ya permite, `exclude` las retira después (incluir y
/// excluir la misma capa = excluida) y `priority` es el
/// `Collider.layerOverridePriority` del collider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayerOverride {
    pub include: u32,
    pub exclude: u32,
    pub priority: i32,
}

/// Decisión de un collider sobre la capa del otro, según Unity:
/// `(matriz || include) && !exclude`. Devuelve también si el override
/// es relevante para ESTE par (la capa del otro está en include o en
/// exclude); un override sobre capas ajenas al par no cuenta como
/// decisión propia al arbitrar.
fn decision_capas(
    capa_propia: u32,
    capa_otra: u32,
    override_: LayerOverride,
    matriz_ignorada: &[u32; 32],
) -> (bool, bool) {
    let bit_otra = 1u32 << capa_otra;
    let matriz_permite = matriz_ignorada[capa_propia as usize] & bit_otra == 0;
    let incluido = override_.include & bit_otra != 0;
    let excluido = override_.exclude & bit_otra != 0;
    ((matriz_permite || incluido) && !excluido, incluido || excluido)
}

/// Arbitraje de par de Unity (`Collider.layerOverridePriority`):
/// si ambos deciden igual, esa decisión; si solo uno usa override
/// relevante para el par, manda ese; si ambos lo usan, manda la
/// prioridad mayor; a igual prioridad, no hay contacto.
pub fn capas_pueden_contactar(
    capa_a: u32,
    override_a: LayerOverride,
    capa_b: u32,
    override_b: LayerOverride,
    matriz_ignorada: &[u32; 32],
) -> bool {
    if capa_a > 31 || capa_b > 31 {
        return false;
    }
    let (decision_a, usa_a) = decision_capas(capa_a, capa_b, override_a, matriz_ignorada);
    let (decision_b, usa_b) = decision_capas(capa_b, capa_a, override_b, matriz_ignorada);
    if decision_a == decision_b {
        return decision_a;
    }
    match (usa_a, usa_b) {
        (true, false) => decision_a,
        (false, true) => decision_b,
        (true, true) => {
            if override_a.priority > override_b.priority {
                decision_a
            } else if override_b.priority > override_a.priority {
                decision_b
            } else {
                false
            }
        }
        // Sin overrides la matriz es simétrica y las decisiones
        // coinciden; si no coincidieran, no contactar es lo seguro.
        (false, false) => false,
    }
}

/// Marca de validez del override empaquetado en `Collider::user_data`
/// (u128 libre en este motor: nadie más lo escribe en colliders).
const CAPAS_USER_DATA_MAGIC: u128 = 1 << 96;

fn empaquetar_override(override_: LayerOverride) -> u128 {
    CAPAS_USER_DATA_MAGIC
        | override_.include as u128
        | (override_.exclude as u128) << 32
        | ((override_.priority as u32) as u128) << 64
}

fn desempaquetar_override(user_data: u128) -> LayerOverride {
    if user_data & CAPAS_USER_DATA_MAGIC == 0 {
        return LayerOverride::default();
    }
    LayerOverride {
        include: user_data as u32,
        exclude: (user_data >> 32) as u32,
        priority: ((user_data >> 64) as u32) as i32,
    }
}

/// Contacto entre memberships (posiblemente múltiples, ragdoll/CC):
/// hay contacto si algún par de capas lo permite según matriz y
/// overrides. Membership vacía no contacta por capas. Nunca bypass:
/// la matriz y los overrides se aplican por todos los bits.
pub fn memberships_pueden_contactar(
    memberships_a: u32,
    override_a: LayerOverride,
    memberships_b: u32,
    override_b: LayerOverride,
    matriz_ignorada: &[u32; 32],
) -> bool {
    let mut a = memberships_a;
    while a != 0 {
        let capa_a = a.trailing_zeros();
        a &= a - 1;
        let mut b = memberships_b;
        while b != 0 {
            let capa_b = b.trailing_zeros();
            b &= b - 1;
            if capas_pueden_contactar(capa_a, override_a, capa_b, override_b, matriz_ignorada) {
                return true;
            }
        }
    }
    false
}

/// Hook de Rapier que aplica la decisión de capas de Unity por par
/// exacto (contacto sólido e intersección trigger). Los grupos de
/// Rapier quedan como puerta gruesa (máscara base del collider); la
/// matriz y los overrides NO se hornean en el filter, porque un
/// filter por collider no puede expresar el arbitraje por prioridad
/// ni dejar las consultas (raycast/overlap) fuera de la matriz, como
/// en Unity. Solo lleva la foto de la matriz: el override efectivo
/// viaja empaquetado en el `user_data` de cada collider.
struct HookCapasUnity {
    matriz_ignorada: [u32; 32],
}

impl HookCapasUnity {
    fn par_puede_contactar(&self, context: &PairFilterContext) -> bool {
        let (Some(c1), Some(c2)) = (
            context.colliders.get(context.collider1),
            context.colliders.get(context.collider2),
        ) else {
            return true;
        };
        memberships_pueden_contactar(
            c1.collision_groups().memberships.bits(),
            desempaquetar_override(c1.user_data),
            c2.collision_groups().memberships.bits(),
            desempaquetar_override(c2.user_data),
            &self.matriz_ignorada,
        )
    }
}

impl PhysicsHooks for HookCapasUnity {
    fn filter_contact_pair(&self, context: &PairFilterContext) -> Option<SolverFlags> {
        if self.par_puede_contactar(context) {
            Some(SolverFlags::COMPUTE_IMPULSES)
        } else {
            None
        }
    }

    fn filter_intersection_pair(&self, context: &PairFilterContext) -> bool {
        self.par_puede_contactar(context)
    }
}

/// Rueda registrada (WheelCollider): suspensión por raycast sobre el
/// cuerpo `body_entity`; `local` es el centro de la rueda en el
/// espacio local de ese cuerpo.
pub struct WheelState {
    pub entity: u64,
    pub body_entity: u64,
    pub local: [f32; 3],
    pub data: WheelData,
    pub grounded: bool,
    pub compression: f32,
    pub rpm: f32,
}

pub struct PhysicsWorld {
    pub gravity: Vector<f32>,
    pub integration_parameters: IntegrationParameters,
    pub physics_pipeline: PhysicsPipeline,
    pub island_manager: IslandManager,
    pub broad_phase: DefaultBroadPhase,
    pub narrow_phase: NarrowPhase,
    pub impulse_joint_set: ImpulseJointSet,
    pub multibody_joint_set: MultibodyJointSet,
    pub ccd_solver: CCDSolver,
    pub rigid_body_set: RigidBodySet,
    pub collider_set: ColliderSet,
    pub query_pipeline: QueryPipeline,
    /// Huella (step, colliders, cuerpos) con la que se actualizó la
    /// QueryPipeline; si no cambia y no hay dirty, las consultas
    /// reutilizan el QBVH en vez de reconstruirlo por llamada.
    query_huella: Option<(u64, usize, usize)>,
    query_dirty: bool,
    pub characters: HashMap<u64, crate::character::CharacterState>,
    /// Entidades cuyo CC lo creó el editor desde el autorado: el FFI de scripts no puede reemplazarlos.
    pub characters_autorados: std::collections::HashSet<u64>,
    pub ragdolls: std::collections::HashMap<u64, crate::ragdoll::RagdollState>,
    /// Transform de cada entidad interpolada justo antes del último substep fijo.
    prev_transforms: std::collections::HashMap<u64, TransformFfi>,
    /// Entidades (no handles de cuerpo) con interpolación de render activada.
    interp_bodies: std::collections::HashSet<u64>,
    /// Topes de velocidad (lineal, angular) por cuerpo registrado. Solo
    /// afecta a los cuerpos presentes en el mapa.
    velocity_caps: std::collections::HashMap<u64, (f32, f32)>,
    /// Límite de velocidad de despenetración por cuerpo (m/s). Sin entrada = sin límite.
    depenetration_caps: std::collections::HashMap<u64, f32>,
    /// Posiciones al inicio del substep de los cuerpos con límite de
    /// despenetración: la separación de Rapier es POSICIONAL (medido: el
    /// cuerpo sale de la penetración con vy ≈ 0), así que el límite se
    /// aplica sobre el desplazamiento por substep, no sobre la velocidad.
    depenetration_prev: std::collections::HashMap<u64, [f32; 3]>,
    /// includeLayers por cuerpo (Unity): capas ADICIONALES a la matriz
    /// para todos sus colliders. Sin entrada = 0 (sin override).
    rb_include_layers: std::collections::HashMap<u64, u32>,
    /// excludeLayers por cuerpo (Unity). Sin entrada = 0 (ninguna).
    rb_exclude_layers: std::collections::HashMap<u64, u32>,
    /// Layer Overrides PROPIOS de cada collider (sin la parte del
    /// Rigidbody), clave = índice raw del ColliderHandle. El efectivo
    /// (propio | cuerpo) se empaqueta en el `user_data` del collider
    /// para el hook de par; ver `refresh_collider_override`.
    collider_overrides: std::collections::HashMap<u64, LayerOverride>,
    /// Máscara base de cada collider (su cfg.mask), clave = índice raw del
    /// ColliderHandle. Es la puerta gruesa de grupos de Rapier; la
    /// matriz y los overrides se deciden por par en el hook.
    layer_base_masks: std::collections::HashMap<u64, u32>,
    /// Matriz global de colisión entre capas (IgnoreLayerCollision de
    /// Unity): `ignore_layer_matrix[a]` es la máscara de capas con las que
    /// la capa `a` NO colisiona. Simétrica por construcción (set escribe
    /// ambos sentidos). Cero = todo colisiona con todo.
    ignore_layer_matrix: [u32; 32],
    material_table: MaterialTable,
    collider_material_ids: std::collections::HashMap<ColliderHandle, MaterialId>,
    /// (entity_id) → colliders autorados en orden de `colliders` + Mesh Collider.
    slots_colliders: HashMap<u64, SlotsColliders>,
    /// Instancia creada por `collider_get_material` para cada collider (si existe).
    instancia_de_collider: HashMap<ColliderHandle, MaterialId>,
    /// solverIterations TOTALES guardadas por cuerpo. Sin entrada = 4.
    solver_iterations: std::collections::HashMap<u64, i32>,
    /// solverVelocityIterations TOTALES guardadas por cuerpo. Sin entrada = 4.
    solver_velocity_iterations: std::collections::HashMap<u64, i32>,
    /// automaticCenterOfMass por cuerpo (Unity). Sin entrada = true.
    automatic_center_of_mass: std::collections::HashMap<u64, bool>,
    /// automaticInertiaTensor por cuerpo (Unity). Sin entrada = true.
    automatic_inertia_tensor: std::collections::HashMap<u64, bool>,
    /// Grupos de colisión originales de los colliders de un cuerpo con
    /// detectCollisions desactivado, guardados para poder restaurarlos.
    detect_disabled: std::collections::HashMap<u64, Vec<(rapier3d::geometry::ColliderHandle, rapier3d::geometry::InteractionGroups)>>,
    /// Override de centro de masa / inercia por cuerpo (paridad RB):
    /// objetivos (com local, inercia) y los colliders cuyas densidades se
    /// redujeron a la mitad para poder aplicar el override (ver
    /// `apply_mprops_override`).
    mprops_override: std::collections::HashMap<u64, MpropsOverride>,

    /// Handler de eventos de colisión de Rapier: vuelca los CollisionEvent
    /// de cada substep en el canal que drena `step()`.
    event_handler: ChannelEventCollector,
    event_receiver: crossbeam::channel::Receiver<CollisionEvent>,
    /// Receptor del canal de fuerzas de contacto: el colector de Rapier
    /// exige ambos canales; las fuerzas no se usan aún, se drena y descarta.
    force_event_receiver: crossbeam::channel::Receiver<ContactForceEvent>,
    /// Substeps totales ejecutados (reloj de los ContactEvent).
    step_count: u64,
    /// Eventos desde el último `drain_contact_events`.
    pending_contact_events: Vec<ContactEvent>,
    /// Anillo de los últimos 256 eventos, para inspección (MCP).
    contact_ring: VecDeque<ContactEvent>,
    /// Par de entidades ordenado -> pares de colliders crudos en contacto.
    pair_colliders: std::collections::HashMap<(u64, u64), std::collections::HashSet<(u32, u32)>>,
    /// Par de colliders crudo ordenado -> par de entidades dueño (registrado al Started).
    pair_owner: std::collections::HashMap<(u32, u32), (u64, u64)>,
    /// Par de entidades -> is_trigger con el que se emitió su Enter.
    pair_trigger: std::collections::HashMap<(u64, u64), bool>,
    /// Pares (a, b, is_trigger) en contacto o intersección tras el
    /// último substep; de aquí se deriva Stay.
    active_pairs: HashSet<(u64, u64, bool)>,

    /// Ruedas WheelCollider registradas.
    pub wheels: Vec<WheelState>,
    /// Joints creados (impulse) por entidad dueña.
    pub joints: Vec<(u64, ImpulseJointHandle)>,
    next_handle: u64,
    body_map: HashMap<BodyHandle, (RigidBodyHandle, u64)>, // BodyHandle -> (RapierHandle, entity_id)
    handle_lookup: HashMap<RigidBodyHandle, BodyHandle>,
    accumulator: f32,
    pub fixed_timestep: f32,

    /// Pool propio de la física: aísla el paralelismo de Rapier del pool
    /// global de rayon. Solo se usa dentro de `step()`.
    #[cfg(feature = "parallel")]
    pool: rayon::ThreadPool,
}

/// Aplica la configuración de la Fase 1 a un builder de collider: grupos
/// de interacción (capa propia + máscara), eventos de colisión activos
/// (los consume el registro de contactos del mundo) y modo sensor.
fn apply_config(builder: ColliderBuilder, cfg: ColliderConfig) -> ColliderBuilder {
    // Auditoría (menor): una capa ≥ 32 no cabe en los 32 grupos de
    // Rapier; se mapea con & 31 pero AVISANDO (antes era silencioso
    // y dos capas distintas acababan compartiendo grupo).
    if cfg.layer > 31 {
        log::warn!(
            "Física: capa {} fuera de rango (0..=31); se mapea a {} y puede compartir grupo con ella.",
            cfg.layer,
            cfg.layer & 31
        );
    }
    let groups = InteractionGroups::new(
        Group::from_bits_truncate(1u32 << (cfg.layer & 31)),
        Group::from_bits_truncate(cfg.mask),
    );
    builder
        .collision_groups(groups)
        .active_events(ActiveEvents::COLLISION_EVENTS)
        .active_collision_types(rapier3d::geometry::ActiveCollisionTypes::all())
        // El hook decide matriz + Layer Overrides por par exacto,
        // también para intersecciones (triggers).
        .active_hooks(ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::FILTER_INTERSECTION_PAIR)
        .user_data(empaquetar_override(LayerOverride {
            include: cfg.include_layers,
            exclude: cfg.exclude_layers,
            priority: cfg.layer_override_priority,
        }))
        .sensor(cfg.is_trigger)
}

/// Hilos del pool de física: GLASS_PHYSICS_THREADS si parsea a un valor >= 1;
/// si no, (available_parallelism - 1) acotado a [1, 4].
#[cfg(feature = "parallel")]
fn physics_thread_count() -> usize {
    std::env::var("GLASS_PHYSICS_THREADS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
                .saturating_sub(1)
                .clamp(1, 4)
        })
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

/// Override de centro de masa / inercia de un cuerpo, por componentes
/// separados (como en Unity: fijar solo el COM no congela la inercia,
/// y fijar solo la inercia no congela el COM): `com`/`inertia` son
/// `None` mientras ese componente siga siendo el natural de los
/// colliders. `halved` guarda los colliders cuyas densidades se
/// redujeron al aplicar el override (ver `apply_current_override`).
struct MpropsOverride {
    com: Option<[f32; 3]>,
    inertia: Option<([f32; 3], [f32; 4])>,
    halved: Vec<rapier3d::geometry::ColliderHandle>,
}

/// Factor por el que se reducen las densidades de los colliders al
/// aplicar un override de masa/inercia (ver `apply_mprops_override`).
const MPROPS_DENSITY_SCALE: f32 = 0.5;

impl PhysicsWorld {
    pub fn new() -> Self {
        let (event_sender, event_receiver) = crossbeam::channel::unbounded();
        let (force_sender, force_event_receiver) = crossbeam::channel::unbounded();

        #[cfg(feature = "parallel")]
        let pool = {
            let threads = physics_thread_count();
            log::info!("Física: pool paralelo con {threads} hilo(s).");
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .thread_name(|i| format!("glass-phys-{i}"))
                .start_handler(|_| {
                    glass_core::hilo_crash::preparar_hilo_actual();
                })
                .build()
                .expect("Física: no se pudo crear el pool de hilos de rayon")
        };

        Self {
            gravity: vector![0.0, -9.81, 0.0],
            integration_parameters: IntegrationParameters::default(),
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            query_pipeline: QueryPipeline::new(),
            query_huella: None,
            query_dirty: true,
            characters: HashMap::new(),
            characters_autorados: std::collections::HashSet::new(),
            ragdolls: HashMap::new(),
            prev_transforms: std::collections::HashMap::new(),
            interp_bodies: std::collections::HashSet::new(),
            velocity_caps: HashMap::new(),
            depenetration_caps: HashMap::new(),
            depenetration_prev: HashMap::new(),
            rb_include_layers: HashMap::new(),
            rb_exclude_layers: HashMap::new(),
            collider_overrides: HashMap::new(),
            layer_base_masks: HashMap::new(),
            ignore_layer_matrix: [0; 32],
            material_table: MaterialTable::default(),
            collider_material_ids: HashMap::new(),
            slots_colliders: HashMap::new(),
            instancia_de_collider: HashMap::new(),
            solver_iterations: HashMap::new(),
            solver_velocity_iterations: HashMap::new(),
            automatic_center_of_mass: HashMap::new(),
            automatic_inertia_tensor: HashMap::new(),
            detect_disabled: HashMap::new(),
            mprops_override: HashMap::new(),
            event_handler: ChannelEventCollector::new(event_sender, force_sender),
            event_receiver,
            force_event_receiver,
            step_count: 0,
            pending_contact_events: Vec::new(),
            contact_ring: VecDeque::new(),
            pair_colliders: std::collections::HashMap::new(),
            pair_owner: std::collections::HashMap::new(),
            pair_trigger: std::collections::HashMap::new(),
            active_pairs: HashSet::new(),
            wheels: Vec::new(),
            joints: Vec::new(),
            next_handle: 1,
            body_map: HashMap::new(),
            handle_lookup: HashMap::new(),
            accumulator: 0.0,
            fixed_timestep: 1.0 / 60.0,
            #[cfg(feature = "parallel")]
            pool,
        }
    }

    /// Steps the physics simulation using a fixed timestep accumulator to guarantee stability and prevent jitter.
    ///
    /// REGLA (feature `parallel`): `physics_pipeline.step` corre dentro del
    /// pool de rayon. Ningún PhysicsHooks ni EventHandler propio puede llamar
    /// a C# (ni tocar estado no Sync) porque podría ejecutarse en un hilo
    /// `glass-phys-*`. Los eventos solo se encolan y se procesan aquí, en el
    /// hilo llamante, en `collect_contact_events`.
    pub fn step(&mut self, dt: f32) {
        let dt = if dt.is_finite() && dt >= 0.0 { dt } else { 0.0 };
        if !self.accumulator.is_finite() {
            self.accumulator = 0.0;
        }
        self.accumulator += dt;
        let fixed_dt = self.fixed_timestep;
        self.integration_parameters.dt = fixed_dt;

        // Prevent spiral of death by capping max substeps per frame
        let mut substeps = 0;
        while self.accumulator >= fixed_dt && substeps < 4 {
            // Captura por substep: prev queda exactamente un paso fijo detrás
            // de curr, coherente con alpha = acumulador / fixed_timestep. Si el
            // frame no ejecuta substeps, prev se conserva y la mezcla avanza.
            let _t_sub = std::time::Instant::now();
            let _log = std::env::var_os("GLASS_FRAME_LOG").is_some();
            if _log { eprintln!("[step] substep {} bodies={} colliders={} caps_dep={} caps_vel={} contact_pairs={} intersection={}",
                self.step_count, self.rigid_body_set.len(), self.collider_set.len(),
                self.depenetration_caps.len(), self.velocity_caps.len(),
                self.narrow_phase.contact_pairs().count(), self.narrow_phase.intersection_pairs().count());
                // Censo pre-step: velocidades, NaN, CCD, AABB máximos.
                let (mut vmax, mut wmax, mut nan, mut ccd, mut dyn_n, mut dormidos) = (0f32, 0f32, 0usize, 0usize, 0usize, 0usize);
                for (_, rb) in self.rigid_body_set.iter() {
                    let v = rb.linvel().norm(); let w = rb.angvel().norm();
                    if !v.is_finite() || !w.is_finite() || !rb.translation().x.is_finite() { nan += 1; }
                    if v > vmax { vmax = v; eprintln!("[step] vmax entidad={} pos={:?} vel={:?} ccd={} dyn={}", rb.user_data, rb.translation(), rb.linvel(), rb.is_ccd_enabled(), rb.is_dynamic()); }
                    wmax = wmax.max(w);
                    if rb.is_ccd_enabled() { ccd += 1; }
                    if rb.is_dynamic() { dyn_n += 1; if rb.is_sleeping() { dormidos += 1; } }
                }
                let mut aabbs: Vec<(f32, u64)> = self.collider_set.iter().map(|(_, c)| {
                    let a = c.compute_aabb(); let e = a.extents();
                    (e.x.max(e.y).max(e.z), c.parent().and_then(|h| self.rigid_body_set.get(h)).map(|rb| rb.user_data as u64).unwrap_or(0))
                }).collect();
                aabbs.sort_by(|a, b| b.0.total_cmp(&a.0));
                eprintln!("[step] censo vmax={vmax:.2} wmax={wmax:.2} nan={nan} ccd={ccd} dinamicos={dyn_n} dormidos={dormidos} aabb_top={:?}", &aabbs[..aabbs.len().min(5)]);
            }
            self.capture_prev_transforms();
            self.capture_depenetration_prev();
            self.apply_wheels(fixed_dt);
            // Foto de la matriz para el hook de capas de este substep.
            let hook_capas = HookCapasUnity { matriz_ignorada: self.ignore_layer_matrix };
            #[cfg(feature = "parallel")]
            {
                // Préstamo disjunto explícito: el closure no captura `self` entero.
                let Self {
                    pool,
                    physics_pipeline,
                    gravity,
                    integration_parameters,
                    island_manager,
                    broad_phase,
                    narrow_phase,
                    rigid_body_set,
                    collider_set,
                    impulse_joint_set,
                    multibody_joint_set,
                    ccd_solver,
                    event_handler,
                    ..
                } = self;
                pool.install(|| {
                    physics_pipeline.step(
                        &*gravity,
                        &*integration_parameters,
                        island_manager,
                        broad_phase,
                        narrow_phase,
                        rigid_body_set,
                        collider_set,
                        impulse_joint_set,
                        multibody_joint_set,
                        ccd_solver,
                        None,
                        &hook_capas,
                        &*event_handler,
                    )
                });
            }
            #[cfg(not(feature = "parallel"))]
            self.physics_pipeline.step(
                &self.gravity,
                &self.integration_parameters,
                &mut self.island_manager,
                &mut self.broad_phase,
                &mut self.narrow_phase,
                &mut self.rigid_body_set,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                &mut self.ccd_solver,
                None,
                &hook_capas,
                &self.event_handler,
            );
            if _log { eprintln!("[step] pipeline {:.1}ms", _t_sub.elapsed().as_micros() as f64/1000.0); }
            self.accumulator -= fixed_dt;
            // Topes DESPUÉS del step: si se recorta antes, la gravedad
            // del propio substep vuelve a superar el tope (medido:
            // cap 1,0 → 1,12 tras un paso).
            self.apply_velocity_caps();
            // Despenetración también DESPUÉS: el solver del propio
            // substep volvería a superar el límite.
            self.apply_depenetration_caps(fixed_dt);
            substeps += 1;
            self.step_count += 1;
            if _log { eprintln!("[step] caps {:.1}ms", _t_sub.elapsed().as_micros() as f64/1000.0); }
            self.collect_contact_events();
            if _log { eprintln!("[step] collect {:.1}ms pending={}", _t_sub.elapsed().as_micros() as f64/1000.0, self.pending_contact_events.len()); }
            self.rebuild_active_pairs();
            if _log { eprintln!("[step] rebuild {:.1}ms active={}", _t_sub.elapsed().as_micros() as f64/1000.0, self.active_pairs.len()); }
        }
        // Tope de substeps alcanzado: se descarta el exceso para no arrastrar deuda.
        if substeps == 4 && self.accumulator >= fixed_dt {
            self.accumulator = 0.0;
        }
    }

    /// Drena el canal de eventos de Rapier tras un substep: convierte los
    /// CollisionEvent en ContactEvent de entidades (par ordenado), los
    /// acumula para `drain_contact_events` y los guarda en el anillo de
    /// inspección. Los eventos entre colliders del mismo cuerpo se
    /// descartan (no son contacto entre entidades).
    ///
    /// Determinismo: con la narrow phase paralela el orden de llegada al
    /// canal varía. Se drena todo y se ordena con clave total (Started
    /// antes que Stopped; dentro de cada grupo, por par crudo ordenado
    /// (índice, generación)). Un Stopped procesado antes que un Started
    /// del mismo substep generaría Enter/Exit espurios en entidades
    /// multi-collider.
    fn collect_contact_events(&mut self) {
        // Las fuerzas de contacto no se consumen: se drena su canal para
        // que no crezca sin límite.
        while self.force_event_receiver.try_recv().is_ok() {}

        let mut events: Vec<CollisionEvent> = self.event_receiver.try_iter().collect();
        // Los empates (mismo rango y mismo par) son indistinguibles para la
        // máquina de estados, así que el resultado es determinista.
        events.sort_unstable_by_key(|event| {
            let (rank, h1, h2) = match *event {
                CollisionEvent::Started(h1, h2, _) => (0u8, h1, h2),
                CollisionEvent::Stopped(h1, h2, _) => (1u8, h1, h2),
            };
            let (a, b) = (h1.into_raw_parts(), h2.into_raw_parts());
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            (rank, lo, hi)
        });

        for event in events {
            match event {
                CollisionEvent::Started(h1, h2, _) => {
                    let (Some(e1), Some(e2)) =
                        (self.entity_of_collider(h1), self.entity_of_collider(h2))
                    else {
                        continue;
                    };
                    if e1 == e2 {
                        continue;
                    }
                    let pair = if e1 < e2 { (e1, e2) } else { (e2, e1) };
                    let (r1, r2) = (h1.into_raw_parts().0, h2.into_raw_parts().0);
                    let key = if r1 < r2 { (r1, r2) } else { (r2, r1) };
                    self.pair_owner.insert(key, pair);
                    let set = self.pair_colliders.entry(pair).or_default();
                    let first = set.is_empty();
                    set.insert(key);
                    if first {
                        let is_trigger =
                            self.collider_set.get(h1).map(|c| c.is_sensor()).unwrap_or(false)
                                || self.collider_set.get(h2).map(|c| c.is_sensor()).unwrap_or(false);
                        self.pair_trigger.insert(pair, is_trigger);
                        let contact = if is_trigger {
                            None
                        } else {
                            self.contact_info(h1, h2, pair)
                        };
                        self.push_contact_event(pair, ContactKind::Enter, is_trigger, contact);
                    }
                }
                CollisionEvent::Stopped(h1, h2, _) => {
                    let (r1, r2) = (h1.into_raw_parts().0, h2.into_raw_parts().0);
                    let key = if r1 < r2 { (r1, r2) } else { (r2, r1) };
                    let pair = match self.pair_owner.remove(&key) {
                        Some(pair) => pair,
                        None => {
                            let (Some(e1), Some(e2)) =
                                (self.entity_of_collider(h1), self.entity_of_collider(h2))
                            else {
                                continue;
                            };
                            if e1 == e2 {
                                continue;
                            }
                            if e1 < e2 { (e1, e2) } else { (e2, e1) }
                        }
                    };
                    let now_empty = match self.pair_colliders.get_mut(&pair) {
                        Some(set) => {
                            set.remove(&key);
                            set.is_empty()
                        }
                        None => true,
                    };
                    if !now_empty {
                        continue;
                    }
                    self.pair_colliders.remove(&pair);
                    let is_trigger = match self.pair_trigger.remove(&pair) {
                        Some(t) => t,
                        None => {
                            self.collider_set.get(h1).map(|c| c.is_sensor()).unwrap_or(false)
                                || self.collider_set.get(h2).map(|c| c.is_sensor()).unwrap_or(false)
                        }
                    };
                    self.push_contact_event(pair, ContactKind::Exit, is_trigger, None);
                }
            }
        }
    }

    /// Datos del impacto de un par sólido: normal del primer manifold con
    /// puntos, punto medio en mundo, impulso máximo y velocidad relativa
    /// (pair.0 - pair.1). `None` si no hay manifold con puntos.
    fn contact_info(
        &self,
        h1: rapier3d::geometry::ColliderHandle,
        h2: rapier3d::geometry::ColliderHandle,
        pair: (u64, u64),
    ) -> Option<ContactInfo> {
        let pair_np = self.narrow_phase.contact_pair(h1, h2)?;
        let manifold = pair_np.manifolds.iter().find(|m| !m.points.is_empty())?;
        // local_p1 está en el espacio de collider1 del ContactPair, que puede
        // ser h2 si Rapier guardó el par en orden inverso.
        let c1 = self.collider_set.get(pair_np.collider1)?;
        let (t, r) = (c1.translation(), c1.rotation());

        let mut sum = [0.0f32; 3];
        let mut impulse = 0.0f32;
        for p in &manifold.points {
            let w = t + r * p.local_p1.coords;
            sum[0] += w.x;
            sum[1] += w.y;
            sum[2] += w.z;
            impulse = impulse.max(p.data.impulse);
        }
        let n = manifold.points.len() as f32;
        // La normal del manifold apunta de collider1 a collider2. La que
        // se entrega a `pair.0` debe apuntar DEL OTRO HACIA pair.0
        // (semántica Unity): si pair.0 es el dueño de collider1, se
        // invierte. El despacho espejo de la app la vuelve a invertir.
        let cruda = manifold.data.normal;
        let dueno1 = self
            .collider_set
            .get(pair_np.collider1)
            .and_then(|c| c.parent())
            .and_then(|p| self.rigid_body_set.get(p))
            .map(|rb| rb.user_data as u64);
        let signo = if dueno1 == Some(pair.0) { -1.0 } else { 1.0 };
        let normal = [cruda.x * signo, cruda.y * signo, cruda.z * signo];

        let vel = |e: u64| {
            self.get_body_by_entity(e)
                .and_then(|b| self.get_linear_velocity(b))
                .unwrap_or([0.0; 3])
        };
        let (va, vb) = (vel(pair.0), vel(pair.1));
        let relative_velocity = [va[0] - vb[0], va[1] - vb[1], va[2] - vb[2]];

        // El solver de Rapier aún no ha escrito el impulso en el
        // manifold cuando el evento Enter se recoge (mide 0): si es
        // cero, se estima el impulso del impacto como masa reducida
        // por velocidad de aproximación a lo largo de la normal.
        let impulse = if impulse > 0.0 {
            impulse
        } else {
            let masa = |e: u64| -> Option<f32> {
                let h = self.get_body_by_entity(e)?;
                let rb = self.rigid_body_set.get(
                    *self.body_map.get(&h).map(|(r, _)| r)?,
                )?;
                if rb.is_fixed() || rb.is_kinematic() {
                    None
                } else {
                    Some(rb.mass())
                }
            };
            let reducida = match (masa(pair.0), masa(pair.1)) {
                (Some(a), Some(b)) => a * b / (a + b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => 0.0,
            };
            let acercamiento = -(relative_velocity[0] * normal[0]
                + relative_velocity[1] * normal[1]
                + relative_velocity[2] * normal[2]);
            if acercamiento > 0.0 {
                reducida * acercamiento
            } else {
                0.0
            }
        };

        // Puntos individuales de TODOS los manifolds del par (lo que
        // Unity expone en Collision.contacts): mismo transform y
        // mismo signo de normal que el agregado; tope MAX_PUNTOS_CONTACTO.
        let mut puntos = [ContactPointInfo::default(); MAX_PUNTOS_CONTACTO];
        let mut n_puntos: usize = 0;
        'recolecta: for m in &pair_np.manifolds {
            let normal_m = [
                m.data.normal.x * signo,
                m.data.normal.y * signo,
                m.data.normal.z * signo,
            ];
            for p in &m.points {
                if n_puntos >= MAX_PUNTOS_CONTACTO {
                    break 'recolecta;
                }
                let w = t + r * p.local_p1.coords;
                puntos[n_puntos] = ContactPointInfo {
                    point: [w.x, w.y, w.z],
                    normal: normal_m,
                    separation: p.dist,
                    impulse: p.data.impulse,
                };
                n_puntos += 1;
            }
        }

        Some(ContactInfo {
            point: [sum[0] / n, sum[1] / n, sum[2] / n],
            normal,
            impulse,
            relative_velocity,
            points: puntos,
            point_count: n_puntos as u8,
        })
    }

    /// Registra un evento agregado (por par de entidades) en `pending` y en
    /// el anillo de inspección.
    fn push_contact_event(
        &mut self,
        pair: (u64, u64),
        kind: ContactKind,
        is_trigger: bool,
        contact: Option<ContactInfo>,
    ) {
        let ev = ContactEvent {
            a: pair.0,
            b: pair.1,
            kind,
            is_trigger,
            step: self.step_count,
            contact,
        };
        self.pending_contact_events.push(ev);
        if self.contact_ring.len() >= 256 {
            self.contact_ring.pop_front();
        }
        self.contact_ring.push_back(ev);
    }

    /// Reconstruye los pares activos desde la narrow phase: contactos con
    /// contacto real y pares de intersección (sensores) en verdadera
    /// intersección. Es la foto con la que los consumidores derivan Stay.
    fn rebuild_active_pairs(&mut self) {
        self.active_pairs.clear();
        for pair in self.narrow_phase.contact_pairs() {
            if !pair.has_any_active_contact {
                continue;
            }
            let (Some(e1), Some(e2)) = (
                self.entity_of_collider(pair.collider1),
                self.entity_of_collider(pair.collider2),
            ) else {
                continue;
            };
            if e1 == e2 {
                continue;
            }
            let is_trigger = self
                .collider_set
                .get(pair.collider1)
                .map(|c| c.is_sensor())
                .unwrap_or(false)
                || self
                    .collider_set
                    .get(pair.collider2)
                    .map(|c| c.is_sensor())
                    .unwrap_or(false);
            let (a, b) = if e1 < e2 { (e1, e2) } else { (e2, e1) };
            self.active_pairs.insert((a, b, is_trigger));
        }
        for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs() {
            if !intersecting {
                continue;
            }
            let (Some(e1), Some(e2)) = (self.entity_of_collider(h1), self.entity_of_collider(h2))
            else {
                continue;
            };
            if e1 == e2 {
                continue;
            }
            let (a, b) = if e1 < e2 { (e1, e2) } else { (e2, e1) };
            self.active_pairs.insert((a, b, true));
        }
    }

    /// Entidad propietaria de un collider, vía el `user_data` de su cuerpo.
    pub(crate) fn entity_of_collider(&self, h: rapier3d::geometry::ColliderHandle) -> Option<u64> {
        let collider = self.collider_set.get(h)?;
        let body = self.rigid_body_set.get(collider.parent()?)?;
        Some(body.user_data as u64)
    }

    /// Eventos de contacto desde el último drenado (Enter/Exit; Stay se
    /// deriva de `contact_pairs`).
    pub fn drain_contact_events(&mut self) -> Vec<ContactEvent> {
        std::mem::take(&mut self.pending_contact_events)
    }

    /// Pares en contacto o intersección tras el último substep, ordenados:
    /// (entidad_a, entidad_b, es_trigger).
    pub fn contact_pairs(&self) -> Vec<(u64, u64, bool)> {
        // Auditoría (menor): el mismo par puede estar como contacto
        // sólido (false) y como intersección de sensor (true) a la
        // vez; se fusiona en una sola entrada y manda el contacto.
        let mut fusion: std::collections::HashMap<(u64, u64), bool> =
            std::collections::HashMap::new();
        for &(a, b, is_trigger) in self.active_pairs.iter() {
            fusion
                .entry((a, b))
                .and_modify(|t| *t = *t && is_trigger)
                .or_insert(is_trigger);
        }
        let mut pairs: Vec<(u64, u64, bool)> =
            fusion.into_iter().map(|((a, b), t)| (a, b, t)).collect();
        pairs.sort_unstable();
        pairs
    }

    /// Últimos `limit` eventos del anillo de inspección, en orden cronológico.
    pub fn recent_contact_events(&self, limit: usize) -> Vec<ContactEvent> {
        let skip = self.contact_ring.len().saturating_sub(limit);
        self.contact_ring.iter().skip(skip).copied().collect()
    }

    /// Substeps totales ejecutados por el mundo.
    pub fn step_count(&self) -> u64 {
        self.step_count
    }

    /// Creates a rigid body in the physics world and maps it to an entity.
    pub fn create_rigid_body(
        &mut self,
        entity_id: u64,
        body_type: BodyType,
        pos: [f32; 3],
        rot: [f32; 4],
    ) -> BodyHandle {
        let rapier_type = match body_type {
            BodyType::Dynamic => RigidBodyType::Dynamic,
            BodyType::Static => RigidBodyType::Fixed,
            BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
        };

        // Note: nalgebra Quaternion takes (w, i, j, k) where i=x, j=y, k=z
        // Cuaternión inválido (norma ~0 o no finita) al crear: identidad,
        // nunca NaN (normalizar un cuaternión cero envenena el cuerpo).
        let norma2 = rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2] + rot[3] * rot[3];
        let unit_quat = if norma2.is_finite() && norma2 >= 1e-12 {
            let quat = nalgebra::Quaternion::new(rot[3], rot[0], rot[1], rot[2]);
            nalgebra::UnitQuaternion::from_quaternion(quat)
        } else {
            nalgebra::UnitQuaternion::identity()
        };

        let mut builder = RigidBodyBuilder::new(rapier_type)
            .translation(vector![pos[0], pos[1], pos[2]])
            .rotation(unit_quat.scaled_axis())
            .user_data(entity_id as u128);

        if rapier_type == RigidBodyType::Dynamic {
            // Las rotaciones quedan libres por defecto (estilo Unity);
            // el bloqueo pasa a ser opción por cuerpo vía set_locked_axes.
            builder = builder.linear_damping(1.5);
        }

        let rigid_body = builder.build();

        let rapier_handle = self.rigid_body_set.insert(rigid_body);
        let handle = self.next_handle;
        self.next_handle += 1;

        self.body_map.insert(handle, (rapier_handle, entity_id));
        self.handle_lookup.insert(rapier_handle, handle);

        handle
    }

    /// Attaches an axis-aligned box collider to a rigid body.
    /// Registra un collider recién insertado en la tabla de materiales
    /// (internando su referencia) y aplica el filtro de capas vigente.
    /// Devuelve el handle del mundo (u64) del collider.
    fn register_attached_collider(
        &mut self,
        rapier_handle: rapier3d::prelude::ColliderHandle,
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> ColliderHandle {
        let material_id = self.material_table.registrar(material_ref, material);
        let key = self.register_collider_layers(rapier_handle);
        self.collider_material_ids.insert(key, material_id);
        key
    }

    /// Diagnóstico/tests: el MaterialId del collider (None si el collider
    /// no se registró por esta vía).
    pub fn collider_material_id(&self, handle: ColliderHandle) -> Option<MaterialId> {
        self.collider_material_ids.get(&handle).copied()
    }

pub fn registrar_slots_colliders(
        &mut self,
        entity_id: u64,
        autorados: Vec<ColliderSlot>,
        mesh: Option<ColliderSlot>,
    ) {
        self.slots_colliders
            .insert(entity_id, SlotsColliders { autorados, mesh });
    }

    pub fn olvidar_slots_colliders(&mut self, entity_id: u64) {
        if let Some(s) = self.slots_colliders.remove(&entity_id) {
            for slot in s.autorados.iter().chain(s.mesh.iter()) {
                self.instancia_de_collider.remove(&slot.handle);
            }
        }
    }

    /// Collider vivo en (entity, index); `INDICE_MESH_COLLIDER` = Mesh Collider.
    fn slot_collider(&self, entity_id: u64, index: u32) -> Option<ColliderSlot> {
        let s = self.slots_colliders.get(&entity_id)?;
        let slot = if index == INDICE_MESH_COLLIDER {
            s.mesh.clone()?
        } else {
            s.autorados.get(index as usize)?.clone()
        };
        // El collider sigue vivo en Rapier (el handle u64 es el índice
        // crudo de `into_raw_parts().0`, sin generación).
        let vivo = self
            .collider_set
            .iter()
            .any(|(ch, _)| ch.into_raw_parts().0 as u64 == slot.handle);
        if vivo {
            Some(slot)
        } else {
            None
        }
    }

    /// Material efectivo: asset/instancia si el id resuelve; si no, legado/defecto del slot.
    fn material_efectivo(&self, slot: &ColliderSlot) -> PhysicsMaterial {
        let id = self.collider_material_id(slot.handle).unwrap_or(MaterialId(0));
        self.material_table
            .por_id(id)
            .unwrap_or(slot.fallback)
    }

    pub fn crear_material_instancia(&mut self, material: PhysicsMaterial) -> MaterialId {
        self.material_table.registrar_instancia(material)
    }

    pub fn material_por_id(&self, id: MaterialId) -> Option<PhysicsMaterial> {
        self.material_table.por_id(id)
    }

    /// Actualiza el material guardado y lo aplica en sitio a todos los colliders vivos con ese
    /// id (mismo camino que `refresh_asset`: `set_material` aplica en sitio y despierta al padre).
    pub fn actualizar_material_por_id(&mut self, id: MaterialId, material: PhysicsMaterial) -> bool {
        if !self.material_table.actualizar_por_id(id, material) {
            return false;
        }
        let handles: Vec<ColliderHandle> = self
            .collider_material_ids
            .iter()
            .filter(|(_, m)| **m == id)
            .map(|(h, _)| *h)
            .collect();
        for h in handles {
            self.set_material(h, &material);
        }
        true
    }

    /// `MaterialId` del collider; 0 si resuelve por legado/defecto o si no existe.
    pub fn collider_shared_material(&self, entity_id: u64, index: u32) -> MaterialId {
        self.slot_collider(entity_id, index)
            .and_then(|s| self.collider_material_id(s.handle))
            .unwrap_or(MaterialId(0))
    }

    /// Asigna el material compartido. `MaterialId(0)` limpia a legado/defecto y lo reaplica.
    pub fn set_collider_shared_material(&mut self, entity_id: u64, index: u32, id: MaterialId) -> bool {
        let Some(slot) = self.slot_collider(entity_id, index) else {
            return false;
        };
        let material = if id.0 == 0 {
            slot.fallback
        } else {
            match self.material_table.por_id(id) {
                Some(m) => m,
                None => return false,
            }
        };
        self.collider_material_ids.insert(slot.handle, id);
        self.set_material(slot.handle, &material)
    }

    /// Instancia por collider: la primera llamada clona el material efectivo en un id nuevo y
    /// re-apunta el collider a él (un `refresh_asset` de la referencia compartida ya no lo toca).
    /// Las siguientes devuelven el mismo id mientras el collider siga apuntando a esa instancia.
    pub fn instanciar_material_collider(&mut self, entity_id: u64, index: u32) -> MaterialId {
        let Some(slot) = self.slot_collider(entity_id, index) else {
            return MaterialId(0);
        };
        let actual = self.collider_material_id(slot.handle).unwrap_or(MaterialId(0));
        if self.instancia_de_collider.get(&slot.handle) == Some(&actual) && actual.0 != 0 {
            return actual;
        }
        let efectivo = self.material_efectivo(&slot);
        let nuevo = self.material_table.registrar_instancia(efectivo);
        if nuevo.0 == 0 {
            return MaterialId(0);
        }
        self.collider_material_ids.insert(slot.handle, nuevo);
        self.instancia_de_collider.insert(slot.handle, nuevo);
        self.set_material(slot.handle, &efectivo);
        nuevo
    }

    #[cfg(test)]
    pub(crate) fn test_cuerpo_con_colliders(
        &mut self,
        entity_id: u64,
        ids: &[MaterialId],
    ) -> (RigidBodyHandle, Vec<ColliderHandle>) {
        let rb = self.rigid_body_set.insert(RigidBodyBuilder::dynamic().build());
        let mut slots = Vec::new();
        let mut handles = Vec::new();
        for id in ids {
            let rapier = self.collider_set.insert_with_parent(
                ColliderBuilder::ball(0.5).build(),
                rb,
                &mut self.rigid_body_set,
            );
            // La clave u64 del mundo es el índice crudo del handle de Rapier.
            let h: ColliderHandle = rapier.into_raw_parts().0 as u64;
            self.collider_material_ids.insert(h, *id);
            let fallback = PhysicsMaterial::PROJECT_DEFAULT;
            let m = self.material_table.por_id(*id).unwrap_or(PhysicsMaterial::PROJECT_DEFAULT);
            self.set_material(h, &m);
            slots.push(ColliderSlot { handle: h, fallback });
            handles.push(h);
        }
        self.registrar_slots_colliders(entity_id, slots, None);
        (rb, handles)
    }

    #[cfg(test)]
    pub(crate) fn test_material_table_mut(&mut self) -> &mut MaterialTable {
        &mut self.material_table
    }

    #[cfg(test)]
    pub(crate) fn test_rapier(&mut self) -> (&mut RigidBodySet, &ColliderSet) {
        (&mut self.rigid_body_set, &self.collider_set)
    }

    /// Registra el slot de un collider adjuntado por la vía de scripts
    /// (los `attach_*_collider` sin config, que usan las FFI): el material
    /// pasado ES el fallback, porque en esa vía no hay asset. No duplica:
    /// si el handle ya tiene slot para la entidad, no hace nada (el attach
    /// de caja de la FFI devuelve el primer collider si el cuerpo ya tenía).
    fn registrar_slot_script(&mut self, body_handle: BodyHandle, handle: ColliderHandle, fallback: PhysicsMaterial) {
        let Some((_, entity_id)) = self.body_map.get(&body_handle) else {
            return;
        };
        let entity_id = *entity_id;
        let slots = self.slots_colliders.entry(entity_id).or_default();
        if slots.autorados.iter().any(|s| s.handle == handle) {
            return;
        }
        slots.autorados.push(ColliderSlot { handle, fallback });
    }

    /// Refresco en caliente de un Physics Material (§5.3).
    ///
    /// Actualiza en sitio todos los colliders vivos cuyo `MaterialId`
    /// corresponde a `referencia`. No reconstruye ningún collider, así que
    /// se conservan los handles y los contactos. El nuevo material surte
    /// efecto en el siguiente step. También sustituye la copia guardada en
    /// la tabla para que no diverja de los vivos.
    ///
    /// Si la referencia es desconocida, no hace nada y devuelve 0. No toca
    /// colliders sin material (`MaterialId(0)`) ni los de otras
    /// referencias. Devuelve cuántos colliders se actualizaron.
    pub fn refresh_asset(&mut self, referencia: &str, nuevo: &PhysicsMaterial) -> usize {
        let Some(id) = self.material_table.actualizar(referencia, nuevo) else {
            return 0;
        };
        if id == MaterialId(0) {
            return 0;
        }

        let claves: std::collections::HashSet<ColliderHandle> = self
            .collider_material_ids
            .iter()
            .filter(|(_, material_id)| **material_id == id)
            .map(|(clave, _)| *clave)
            .collect();
        if claves.is_empty() {
            return 0;
        }

        let mut actualizados = 0;
        let mut padres: Vec<rapier3d::prelude::RigidBodyHandle> = Vec::new();
        for (ch, collider) in self.collider_set.iter_mut() {
            if claves.contains(&(ch.into_raw_parts().0 as u64)) {
                aplicar_material_en_sitio(collider, nuevo);
                if let Some(padre) = collider.parent() {
                    if !padres.contains(&padre) {
                        padres.push(padre);
                    }
                }
                actualizados += 1;
            }
        }
        // Un cuerpo dormido no nota el cambio de fricción hasta despertar:
        // sin esto, bajar la fricción de un cuerpo en reposo no tendría el
        // efecto «en el siguiente step» que promete el §5.3.
        for padre in padres {
            if let Some(rb) = self.rigid_body_set.get_mut(padre) {
                rb.wake_up(true);
            }
        }
        actualizados
    }

    /// Aplica `material` en sitio a un único collider, identificado por la
    /// clave del mundo `handle`.
    ///
    /// No reconstruye el collider ni cambia su `MaterialId`, así que un
    /// `refresh_asset` posterior de su referencia volverá a sobrescribirlo.
    /// El cambio surte efecto en el siguiente step. Devuelve `true` si el
    /// collider existía.
    pub fn set_material(&mut self, handle: ColliderHandle, material: &PhysicsMaterial) -> bool {
        let encontrado = self
            .collider_set
            .iter_mut()
            .find(|(ch, _)| ch.into_raw_parts().0 as u64 == handle)
            .map(|(_, collider)| {
                let padre = collider.parent();
                aplicar_material_en_sitio(collider, material);
                padre
            });
        match encontrado {
            Some(padre) => {
                if let Some(padre) = padre {
                    if let Some(rb) = self.rigid_body_set.get_mut(padre) {
                        rb.wake_up(true);
                    }
                }
                true
            }
            None => false,
        }
    }

    /// Diagnóstico/tests: la rotación local del collider Rapier.
    pub fn collider_rotation(
        &self,
        handle: ColliderHandle,
    ) -> Option<UnitQuaternion<f32>> {
        self.collider_set
            .iter()
            .find(|(ch, _)| ch.into_raw_parts().0 as u64 == handle)
            .map(|(_, c)| c.position().rotation)
    }

    /// Diagnóstico/tests: fricción registrada del collider `handle` (clave u64).
    #[cfg(test)]
    pub(crate) fn friccion_de_collider(&self, handle: ColliderHandle) -> Option<f32> {
        self.collider_set
            .iter()
            .find(|(ch, _)| ch.into_raw_parts().0 as u64 == handle)
            .map(|(_, c)| c.friction())
    }

    pub fn attach_box_collider_with_config(
        &mut self,
        body_handle: BodyHandle,
        half_extents: [f32; 3],
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        let builder = apply_material(
            ColliderBuilder::cuboid(half_extents[0], half_extents[1], half_extents[2]),
            material,
        );
        let collider = apply_config(builder, cfg).build();

        let collider_handle = self.collider_set.insert_with_parent(
            collider,
            rapier_handle,
            &mut self.rigid_body_set,
        );

        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Sin configuración (capa 0, máscara completa, no trigger): la firma
    /// histórica delega en la versión con `ColliderConfig`.
    pub fn attach_box_collider(
        &mut self,
        body_handle: BodyHandle,
        half_extents: [f32; 3],
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> Option<ColliderHandle> {
        let handle = self.attach_box_collider_with_config(body_handle, half_extents, material, material_ref, ColliderConfig::default())?;
        self.registrar_slot_script(body_handle, handle, *material);
        Some(handle)
    }

    /// Attaches a sphere collider to a rigid body.
    pub fn attach_sphere_collider_with_config(
        &mut self,
        body_handle: BodyHandle,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        let builder = apply_material(ColliderBuilder::ball(radius), material);
        let collider = apply_config(builder, cfg).build();

        let collider_handle = self.collider_set.insert_with_parent(
            collider,
            rapier_handle,
            &mut self.rigid_body_set,
        );

        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Sin configuración (capa 0, máscara completa, no trigger): la firma
    /// histórica delega en la versión con `ColliderConfig`.
    pub fn attach_sphere_collider(
        &mut self,
        body_handle: BodyHandle,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> Option<ColliderHandle> {
        let handle = self.attach_sphere_collider_with_config(body_handle, radius, material, material_ref, ColliderConfig::default())?;
        self.registrar_slot_script(body_handle, handle, *material);
        Some(handle)
    }

    /// Attaches a capsule collider to a rigid body. `half_height` es
    /// la mitad del TRAMO RECTO (sin casquetes), como en Rapier.
    pub fn attach_capsule_collider_with_config(
        &mut self,
        body_handle: BodyHandle,
        half_height: f32,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        let builder = apply_material(ColliderBuilder::capsule_y(half_height, radius), material);
        let collider = apply_config(builder, cfg).build();

        let collider_handle = self.collider_set.insert_with_parent(
            collider,
            rapier_handle,
            &mut self.rigid_body_set,
        );

        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Sin configuración (capa 0, máscara completa, no trigger): la firma
    /// histórica delega en la versión con `ColliderConfig`.
    pub fn attach_capsule_collider(
        &mut self,
        body_handle: BodyHandle,
        half_height: f32,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> Option<ColliderHandle> {
        let handle = self.attach_capsule_collider_with_config(body_handle, half_height, radius, material, material_ref, ColliderConfig::default())?;
        self.registrar_slot_script(body_handle, handle, *material);
        Some(handle)
    }

    /// Attaches a cylinder collider to a rigid body. `half_height` es
    /// la mitad de la altura total.
    pub fn attach_cylinder_collider_with_config(
        &mut self,
        body_handle: BodyHandle,
        half_height: f32,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        let builder = apply_material(ColliderBuilder::cylinder(half_height, radius), material);
        let collider = apply_config(builder, cfg).build();

        let collider_handle = self.collider_set.insert_with_parent(
            collider,
            rapier_handle,
            &mut self.rigid_body_set,
        );

        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Sin configuración (capa 0, máscara completa, no trigger): la firma
    /// histórica delega en la versión con `ColliderConfig`.
    pub fn attach_cylinder_collider(
        &mut self,
        body_handle: BodyHandle,
        half_height: f32,
        radius: f32,
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> Option<ColliderHandle> {
        let handle = self.attach_cylinder_collider_with_config(body_handle, half_height, radius, material, material_ref, ColliderConfig::default())?;
        self.registrar_slot_script(body_handle, handle, *material);
        Some(handle)
    }

    /// Adjunta el collider descrito por un `ColliderShape` (la vía
    /// que usa la reconstrucción de escena: la forma ya viene derivada
    /// de la malla por `collider_shape_for_builtin`). Delega en los
    /// attach específicos para que exista una sola construcción de
    /// cada forma en el crate.
    pub fn attach_collider(
        &mut self,
        body_handle: BodyHandle,
        shape: ColliderShape,
        material: &PhysicsMaterial,
        material_ref: &str,
    ) -> Option<ColliderHandle> {
        match shape {
            ColliderShape::Cuboid { half_extents } => {
                self.attach_box_collider(body_handle, half_extents, material, material_ref)
            }
            ColliderShape::Ball { radius } => {
                self.attach_sphere_collider(body_handle, radius, material, material_ref)
            }
            ColliderShape::Capsule { half_height, radius } => {
                self.attach_capsule_collider(body_handle, half_height, radius, material, material_ref)
            }
            ColliderShape::Cylinder { half_height, radius } => {
                self.attach_cylinder_collider(body_handle, half_height, radius, material, material_ref)
            }
        }
    }

    /// Como `attach_collider` pero con la configuración de la Fase 1
    /// (capa, máscara y trigger) aplicada al collider creado.
    pub fn attach_collider_with_config(
        &mut self,
        body_handle: BodyHandle,
        shape: ColliderShape,
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        match shape {
            ColliderShape::Cuboid { half_extents } => self.attach_box_collider_with_config(body_handle, half_extents, material, material_ref, cfg, ),
            ColliderShape::Ball { radius } => {
                self.attach_sphere_collider_with_config(body_handle, radius, material, material_ref, cfg)
            }
            ColliderShape::Capsule { half_height, radius } => self
                .attach_capsule_collider_with_config(body_handle, half_height, radius, material, material_ref, cfg),
            ColliderShape::Cylinder { half_height, radius } => self
                .attach_cylinder_collider_with_config(body_handle, half_height, radius, material, material_ref, cfg),
        }
    }

    /// Collider convexo a partir de una nube de puntos (el «mesh collider»
    /// asequible de la caja de herramientas: Rapier calcula el hull). Si los
    /// puntos son degenerados (coplanarios o repetidos), devuelve None y no
    /// crea nada.
    pub fn attach_convex_collider(
        &mut self,
        body_handle: BodyHandle,
        points: &[[f32; 3]],
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        if points.is_empty()
            || points.len() < 4
            || points.iter().any(|p| !p.iter().all(|c| c.is_finite()))
        {
            return None;
        }
        let rapier_points: Vec<Point<f32>> =
            points.iter().map(|p| Point::new(p[0], p[1], p[2])).collect();
        let hull = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ColliderBuilder::convex_hull(&rapier_points)
        })) {
            Ok(hull) => hull?,
            Err(_) => {
                log::warn!(
                    "attach_convex_collider: convex_hull entró en pánico ({} puntos); collider descartado",
                    rapier_points.len()
                );
                return None;
            }
        };
        let builder = apply_material(hull, material);
        let collider = apply_config(builder, cfg).build();
        let collider_handle = self.collider_set.insert_with_parent(
            collider,
            rapier_handle,
            &mut self.rigid_body_set,
        );
        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Igual que `attach_collider_with_config`, pero con un desplazamiento local
    /// `offset` respecto al origen del cuerpo (el collider se inserta con parent,
    /// de modo que Rapier interpreta la `translation` como relativa al cuerpo).
    // 8 argumentos (7 + self): la arity la fija el contrato de C3
    // (forma, material, ref, config, offset y dirección); no se puede
    // agrupar sin romper a los llamadores.
    #[allow(clippy::too_many_arguments)]
    pub fn attach_collider_with_config_at(
        &mut self,
        body_handle: BodyHandle,
        shape: ColliderShape,
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
        offset: [f32; 3],
        direction: &str,
    ) -> Option<ColliderHandle> {
        // El cuerpo debe existir; si no, no hay nada que hacer.
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        // Builder según la forma geométrica.
        let builder = match shape {
            ColliderShape::Cuboid { half_extents } => {
                ColliderBuilder::cuboid(half_extents[0], half_extents[1], half_extents[2])
            }
            ColliderShape::Ball { radius } => ColliderBuilder::ball(radius),
            ColliderShape::Capsule {
                half_height,
                radius,
            } => ColliderBuilder::capsule_y(half_height, radius)
                .rotation(capsule_rotation(direction)),
            ColliderShape::Cylinder {
                half_height,
                radius,
            } => ColliderBuilder::cylinder(half_height, radius),
        };
        let builder = apply_material(builder, material)
            // Offset relativo al cuerpo padre (se respeta al usar insert_with_parent).
            .translation(vector![offset[0], offset[1], offset[2]]);

        let collider = apply_config(builder, cfg).build();
        let collider_handle =
            self.collider_set
                .insert_with_parent(collider, rapier_handle, &mut self.rigid_body_set);
        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Añade un collider de malla triangular (trimesh) al cuerpo indicado.
    /// La malla es estática en el espacio local del cuerpo (no hay offset:
    /// los vértices vienen ya en coordenadas locales del cuerpo).
    pub fn attach_trimesh_collider(
        &mut self,
        body_handle: BodyHandle,
        vertices: &[[f32; 3]],
        indices: &[[u32; 3]],
        material: &PhysicsMaterial,
        material_ref: &str,
        cfg: ColliderConfig,
    ) -> Option<ColliderHandle> {
        // El cuerpo debe existir.
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;

        // Validación previa OBLIGATORIA: parry 0.18 no devuelve Err ante
        // índices fuera de rango — indexa los vértices al reconstruir su
        // QBVH y entra en pánico. Sin esta guarda, una malla corrupta
        // tumbaría el motor en vez de devolver None.
        if vertices.is_empty() || indices.is_empty() {
            return None;
        }
        let n_vertices = vertices.len() as u32;
        if indices.iter().flatten().any(|&i| i >= n_vertices) {
            return None;
        }
        if vertices.iter().flatten().any(|c| !c.is_finite()) {
            return None;
        }
        // Una malla cuyos triángulos son TODOS degenerados (índices
        // repetidos o área cero) no colisiona con nada útil: se rechaza
        // entera. Los triángulos degenerados sueltos dentro de una malla
        // válida se dejan pasar (Rapier los tolera).
        // Auditoría (menor): el juicio es RELATIVO a la propia malla
        // (antes, un umbral absoluto de 1e-12 sobre el área² rechazaba
        // mallas válidas en escala milimétrica y aceptaba degeneradas
        // en modelos enormes): basta que exista UN triángulo con área
        // real frente al mayor de la malla.
        let mut max_cruz2 = 0.0f32;
        for t in indices.iter() {
            if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                continue;
            }
            let a = vertices[t[0] as usize];
            let b = vertices[t[1] as usize];
            let c = vertices[t[2] as usize];
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cruz = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            let cruz2: f32 = cruz.iter().map(|v| v * v).sum();
            if cruz2 > max_cruz2 {
                max_cruz2 = cruz2;
            }
        }
        if !matches!(
            max_cruz2.partial_cmp(&0.0),
            Some(std::cmp::Ordering::Greater)
        ) {
            return None;
        }

        // Conversión a los tipos de Rapier.
        let puntos: Vec<Point<f32>> = vertices
            .iter()
            .map(|v| Point::new(v[0], v[1], v[2]))
            .collect();
        let triangulos: Vec<[u32; 3]> = indices.to_vec();

        // `trimesh` devuelve Result; este método devuelve Option -> .ok()?
        // (malla degenerada, índices fuera de rango, etc. -> None, sin pánico).
        let builder = ColliderBuilder::trimesh(puntos, triangulos).ok()?;
        let builder = apply_material(builder, material);
        let collider = apply_config(builder, cfg).build();
        let collider_handle =
            self.collider_set
                .insert_with_parent(collider, rapier_handle, &mut self.rigid_body_set);
        Some(self.register_attached_collider(collider_handle, material, material_ref))
    }

    /// Gets the current transform of a rigid body.
    pub fn get_transform(&self, body_handle: BodyHandle) -> Option<TransformFfi> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let rb = self.rigid_body_set.get(rapier_handle)?;
        let translation = rb.translation();
        let rotation = rb.rotation();
        let quat = rotation.quaternion();

        Some(TransformFfi {
            position: [translation.x, translation.y, translation.z],
            rotation: [quat.i, quat.j, quat.k, quat.w],
            scale: [1.0, 1.0, 1.0],
        })
    }

    /// Directly sets the transform of a rigid body (e.g. for kinematic bodies or teleporting).
    pub fn set_transform(&mut self, body_handle: BodyHandle, pos: [f32; 3], rot: [f32; 4]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        // Un cuaternión de norma ~0 o no finita no es una rotación válida:
        // normalizarlo produciría NaN y envenenaría el cuerpo (hallado por
        // la sonda física RBCC100: PublishTransform con el transform por
        // defecto (0,0,0,0) dejaba el cuerpo con rotación NaN).
        let norma2 = rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2] + rot[3] * rot[3];
        if !norma2.is_finite() || norma2 < 1e-12 {
            return false;
        }

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            let quat = nalgebra::Quaternion::new(rot[3], rot[0], rot[1], rot[2]);
            let unit_quat = nalgebra::UnitQuaternion::from_quaternion(quat);
            rb.set_translation(vector![pos[0], pos[1], pos[2]], true);
            rb.set_rotation(unit_quat, true);
            true
        } else {
            false
        }
    }

    /// Applies an instantaneous linear impulse to a rigid body.
    pub fn apply_impulse(&mut self, body_handle: BodyHandle, impulse: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.apply_impulse(vector![impulse[0], impulse[1], impulse[2]], true);
            true
        } else {
            false
        }
    }

    /// Applies a continuous force to a rigid body.
    pub fn apply_force(&mut self, body_handle: BodyHandle, force: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.add_force(vector![force[0], force[1], force[2]], true);
            true
        } else {
            false
        }
    }

    /// Fuerza en coordenadas locales del cuerpo, rotada a mundo con la rotación actual.
    pub fn add_relative_force(&mut self, body_handle: BodyHandle, force: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            let world_force = *rb.rotation() * vector![force[0], force[1], force[2]];
            rb.add_force(world_force, true);
            true
        } else {
            false
        }
    }

    /// Impulso en coordenadas locales del cuerpo, rotado a mundo con la rotación actual.
    pub fn apply_relative_impulse(&mut self, body_handle: BodyHandle, impulse: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            let world_impulse = *rb.rotation() * vector![impulse[0], impulse[1], impulse[2]];
            rb.apply_impulse(world_impulse, true);
            true
        } else {
            false
        }
    }

    /// Suma viva de fuerzas de usuario desde el último `reset_forces` (Rapier no resetea por paso).
    pub fn get_accumulated_force(&self, body_handle: BodyHandle) -> Option<[f32; 3]> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let f = self.rigid_body_set.get(rapier_handle)?.user_force();
        Some([f.x, f.y, f.z])
    }

    /// Suma viva de torques de usuario desde el último `reset_torques` (Rapier no resetea por paso).
    pub fn get_accumulated_torque(&self, body_handle: BodyHandle) -> Option<[f32; 3]> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let t = self.rigid_body_set.get(rapier_handle)?.user_torque();
        Some([t.x, t.y, t.z])
    }

    /// Gets the linear velocity of a rigid body.
    pub fn get_linear_velocity(&self, body_handle: BodyHandle) -> Option<[f32; 3]> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let rb = self.rigid_body_set.get(rapier_handle)?;
        let linvel = rb.linvel();
        Some([linvel.x, linvel.y, linvel.z])
    }

    /// Sets the linear velocity of a rigid body directly.
    pub fn set_linear_velocity(&mut self, body_handle: BodyHandle, linvel: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.set_linvel(vector![linvel[0], linvel[1], linvel[2]], true);
            true
        } else {
            false
        }
    }

    /// Gets the angular velocity of a rigid body.
    pub fn get_angular_velocity(&self, body_handle: BodyHandle) -> Option<[f32; 3]> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let rb = self.rigid_body_set.get(rapier_handle)?;
        let angvel = rb.angvel();
        Some([angvel.x, angvel.y, angvel.z])
    }

    /// Sets the angular velocity of a rigid body directly.
    pub fn set_angular_velocity(&mut self, body_handle: BodyHandle, angvel: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.set_angvel(vector![angvel[0], angvel[1], angvel[2]], true);
            true
        } else {
            false
        }
    }

    /// Applies a continuous torque to a rigid body.
    pub fn add_torque(&mut self, body_handle: BodyHandle, torque: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.add_torque(vector![torque[0], torque[1], torque[2]], true);
            true
        } else {
            false
        }
    }

    /// Applies an instantaneous torque impulse to a rigid body.
    pub fn apply_torque_impulse(&mut self, body_handle: BodyHandle, impulse: [f32; 3]) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.apply_torque_impulse(vector![impulse[0], impulse[1], impulse[2]], true);
            true
        } else {
            false
        }
    }

    /// Applies a continuous force at a specific world point of a rigid body.
    pub fn add_force_at_point(
        &mut self,
        body_handle: BodyHandle,
        force: [f32; 3],
        point: [f32; 3],
    ) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.add_force_at_point(
                vector![force[0], force[1], force[2]],
                point![point[0], point[1], point[2]],
                true,
            );
            true
        } else {
            false
        }
    }

    /// Applies an instantaneous impulse at a specific world point of a rigid body.
    pub fn apply_impulse_at_point(
        &mut self,
        body_handle: BodyHandle,
        impulse: [f32; 3],
        point: [f32; 3],
    ) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.apply_impulse_at_point(
                vector![impulse[0], impulse[1], impulse[2]],
                point![point[0], point[1], point[2]],
                true,
            );
            true
        } else {
            false
        }
    }

    /// Applies an instantaneous explosion impulse to a rigid body.
    ///
    /// `center` es el centro de la explosión; `upwards` desplaza el centro
    /// efectivo hacia arriba antes de calcular la dirección (pero no afecta
    /// a la distancia usada para la atenuación, que siempre usa `center`
    /// sin desplazar). Si `distancia >= radius` o `radius <= 0` no hace nada
    /// y devuelve `false`.
    pub fn explosion_impulse(
        &mut self,
        body_handle: BodyHandle,
        center: [f32; 3],
        radius: f32,
        force: f32,
        upwards: f32,
    ) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if radius <= 0.0 {
            return false;
        }

        let rb = match self.rigid_body_set.get_mut(rapier_handle) {
            Some(rb) => rb,
            None => return false,
        };

        let world_com = rb.position() * rb.mass_properties().local_mprops.local_com;
        let center_point = point![center[0], center[1], center[2]];
        let distance = (world_com - center_point).norm();
        if distance >= radius {
            return false;
        }

        let effective_center = point![center[0], center[1] - upwards, center[2]];
        let mut dir = world_com - effective_center;
        if distance < 1e-5 {
            dir = vector![0.0, 1.0, 0.0];
        } else {
            dir = dir.normalize();
        }

        let factor = 1.0 - distance / radius;
        let impulse = dir * (force * factor);
        rb.apply_impulse_at_point(impulse, world_com, true);
        true
    }

    /// Applies a continuous explosion force to a rigid body. Misma semántica
    /// que [`PhysicsWorld::explosion_impulse`] pero usando `add_force_at_point`.
    pub fn explosion_force(
        &mut self,
        body_handle: BodyHandle,
        center: [f32; 3],
        radius: f32,
        force: f32,
        upwards: f32,
    ) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if radius <= 0.0 {
            return false;
        }

        let rb = match self.rigid_body_set.get_mut(rapier_handle) {
            Some(rb) => rb,
            None => return false,
        };

        let world_com = rb.position() * rb.mass_properties().local_mprops.local_com;
        let center_point = point![center[0], center[1], center[2]];
        let distance = (world_com - center_point).norm();
        if distance >= radius {
            return false;
        }

        let effective_center = point![center[0], center[1] - upwards, center[2]];
        let mut dir = world_com - effective_center;
        if distance < 1e-5 {
            dir = vector![0.0, 1.0, 0.0];
        } else {
            dir = dir.normalize();
        }

        let factor = 1.0 - distance / radius;
        let force_vec = dir * (force * factor);
        rb.add_force_at_point(force_vec, world_com, true);
        true
    }

    /// Sets the velocity caps (max linear, max angular) for a registered
    /// rigid body. Los valores no finitos o negativos se guardan como
    /// `f32::INFINITY` (sin tope).
    pub fn set_velocity_caps(&mut self, body_handle: BodyHandle, max_linear: f32, max_angular: f32) {
        let lin = if max_linear.is_finite() && max_linear >= 0.0 {
            max_linear
        } else {
            f32::INFINITY
        };
        let ang = if max_angular.is_finite() && max_angular >= 0.0 {
            max_angular
        } else {
            f32::INFINITY
        };
        self.velocity_caps.insert(body_handle, (lin, ang));
    }

    /// Fija la velocidad máxima (m/s) con la que un contacto penetrante puede
    /// separar el cuerpo. No finito o negativo = sin límite. `false` si el cuerpo no existe.
    pub fn set_max_depenetration_velocity(&mut self, body_handle: BodyHandle, max: f32) -> bool {
        if !self.body_map.contains_key(&body_handle) {
            return false;
        }
        let v = if max.is_finite() && max >= 0.0 {
            max
        } else {
            f32::INFINITY
        };
        self.depenetration_caps.insert(body_handle, v);
        true
    }

    /// `None` si el cuerpo no existe; `Some(INFINITY)` si no tiene límite.
    pub fn get_max_depenetration_velocity(&self, body_handle: BodyHandle) -> Option<f32> {
        if !self.body_map.contains_key(&body_handle) {
            return None;
        }
        Some(
            self.depenetration_caps
                .get(&body_handle)
                .copied()
                .unwrap_or(f32::INFINITY),
        )
    }

    pub fn clear_max_depenetration_velocity(&mut self, body_handle: BodyHandle) {
        self.depenetration_caps.remove(&body_handle);
    }

    /// Guarda la posición de los cuerpos con límite finito al inicio del
    /// substep (antes de que corra el pipeline).
    fn capture_depenetration_prev(&mut self) {
        self.depenetration_prev.clear();
        if self.depenetration_caps.is_empty() {
            return;
        }
        for (&bh, &limite) in self.depenetration_caps.iter() {
            if !limite.is_finite() {
                continue;
            }
            let Some(&(rh, _)) = self.body_map.get(&bh) else {
                continue;
            };
            let Some(rb) = self.rigid_body_set.get(rh) else {
                continue;
            };
            let tr = rb.translation();
            self.depenetration_prev.insert(bh, [tr.x, tr.y, tr.z]);
        }
    }

    /// Aplica el límite de velocidad de despenetración tras cada substep.
    /// La separación de Rapier es posicional (el solver corrige la posición
    /// sin dejar velocidad medible: verificado con sonda, vy ≈ 0 mientras
    /// el cuerpo sale), así que el límite se hace cumplir sobre el
    /// DESPLAZAMIENTO de separación del substep: si el cuerpo se separó
    /// más de `limite * dt` a lo largo de la normal de un contacto
    /// penetrante, se devuelve el exceso. Como guarda adicional se recorta
    /// también la componente de velocidad lineal en esa dirección.
    fn apply_depenetration_caps(&mut self, dt: f32) {
        if self.depenetration_caps.is_empty() {
            return;
        }
        let limitados: Vec<(u64, RigidBodyHandle, f32)> = self
            .depenetration_caps
            .iter()
            .filter(|(_, limite)| limite.is_finite())
            .filter_map(|(bh, limite)| self.body_map.get(bh).map(|&(rh, _)| (*bh, rh, *limite)))
            .collect();

        for (bh, rh, limite) in limitados {
            let Some(prev) = self.depenetration_prev.get(&bh).copied() else {
                continue;
            };
            let Some(rb) = self.rigid_body_set.get(rh) else {
                continue;
            };
            if rb.is_sleeping() {
                continue;
            }
            let tr = rb.translation();
            let mut pos = [tr.x, tr.y, tr.z];
            let mut linvel = *rb.linvel();
            let mut movido = false;
            let mut velocidad_tocada = false;

            for pair in self.narrow_phase.contact_pairs() {
                if !pair.has_any_active_contact {
                    continue;
                }
                for manifold in &pair.manifolds {
                    let signo = if manifold.data.rigid_body2 == Some(rh) {
                        1.0
                    } else if manifold.data.rigid_body1 == Some(rh) {
                        -1.0
                    } else {
                        continue;
                    };
                    if !manifold.points.iter().any(|pt| pt.dist < 0.0) {
                        continue;
                    }
                    let dir = manifold.data.normal * signo;
                    // Desplazamiento de separación de este substep.
                    let disp = (pos[0] - prev[0]) * dir.x
                        + (pos[1] - prev[1]) * dir.y
                        + (pos[2] - prev[2]) * dir.z;
                    let max_disp = limite * dt;
                    if disp > max_disp {
                        let exceso = disp - max_disp;
                        pos[0] -= dir.x * exceso;
                        pos[1] -= dir.y * exceso;
                        pos[2] -= dir.z * exceso;
                        movido = true;
                    }
                    // Guarda de velocidad: misma cota sobre la velocidad viva.
                    let v_sep = linvel.dot(&dir);
                    if v_sep > limite {
                        linvel -= dir * (v_sep - limite);
                        velocidad_tocada = true;
                    }
                }
            }

            if movido || velocidad_tocada {
                if let Some(rb) = self.rigid_body_set.get_mut(rh) {
                    if movido {
                        rb.set_translation(vector![pos[0], pos[1], pos[2]], true);
                    }
                    if velocidad_tocada {
                        rb.set_linvel(linvel, true);
                    }
                }
            }
        }
    }

    /// Clears the velocity caps for a rigid body.
    pub fn clear_velocity_caps(&mut self, body_handle: BodyHandle) {
        self.velocity_caps.remove(&body_handle);
    }

    /// Recorta la velocidad lineal y angular de todos los cuerpos con topes
    /// configurados. Se invoca una vez por substep.
    fn apply_velocity_caps(&mut self) {
        for (&body_handle, &(max_linear, max_angular)) in self.velocity_caps.iter() {
            let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
                Some(v) => v,
                None => continue,
            };
            if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
                if max_linear.is_finite() {
                    let linvel = *rb.linvel();
                    let speed = linvel.norm();
                    if speed > max_linear && speed > 0.0 {
                        rb.set_linvel(linvel * (max_linear / speed), true);
                    }
                }
                if max_angular.is_finite() {
                    let angvel = *rb.angvel();
                    let speed = angvel.norm();
                    if speed > max_angular && speed > 0.0 {
                        rb.set_angvel(angvel * (max_angular / speed), true);
                    }
                }
            }
        }
    }

    /// Pone a dormir un cuerpo rígido.
    pub fn sleep_body(&mut self, body_handle: BodyHandle) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.sleep();
            true
        } else {
            false
        }
    }

    /// Despierta un cuerpo rígido.
    pub fn wake_body(&mut self, body_handle: BodyHandle) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            rb.wake_up(true);
            true
        } else {
            false
        }
    }

    /// Indica si un cuerpo rígido está durmiendo.
    pub fn is_sleeping(&self, body_handle: BodyHandle) -> Option<bool> {
        let &(rapier_handle, _) = self.body_map.get(&body_handle)?;
        let rb = self.rigid_body_set.get(rapier_handle)?;
        Some(rb.is_sleeping())
    }

    /// Fija el umbral de sueño de un cuerpo con la semántica de energía
    /// específica al estilo Unity (por defecto `0.005`). Se traduce a los
    /// umbrales de velocidad lineal/angular de Rapier con:
    /// `lin = sqrt(2.0 * threshold)`, `ang = lin * 1.25` (la razón 1.25 viene
    /// de los valores por defecto de Rapier, 0.5 lineal / 0.4 angular). Si
    /// `threshold <= 0.0` se fija `lin = -1.0` y `ang = -1.0`, lo que en
    /// Rapier significa que el cuerpo nunca duerme automáticamente.
    pub fn set_sleep_threshold(&mut self, body_handle: BodyHandle, threshold: f32) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        if let Some(rb) = self.rigid_body_set.get_mut(rapier_handle) {
            let (lin, ang) = if threshold > 0.0 {
                let lin = (2.0 * threshold).sqrt();
                (lin, lin * 1.25)
            } else {
                (-1.0, -1.0)
            };
            let act = rb.activation_mut();
            act.normalized_linear_threshold = lin;
            act.angular_threshold = ang;
            true
        } else {
            false
        }
    }

    /// Activa o desactiva la detección de colisiones de un cuerpo sin
    /// eliminarlo de la simulación. Internamente fija el filtro de los
    /// colliders del cuerpo a `Group::NONE` (conservando la membresía
    /// original) para que no participen en el solver ni en consultas con
    /// grupos, y restaura los grupos originales al reactivar.
    ///
    /// Si el cuerpo se elimina mientras tiene la detección desactivada, la
    /// entrada de `detect_disabled` queda huérfana; esto es inofensivo
    /// porque los handles de cuerpo no se reutilizan sin volver a registrar
    /// una entrada nueva.
    pub fn set_detect_collisions(&mut self, body_handle: BodyHandle, enabled: bool) -> bool {
        let &(rapier_handle, _) = match self.body_map.get(&body_handle) {
            Some(v) => v,
            None => return false,
        };

        let collider_handles: Vec<rapier3d::geometry::ColliderHandle> = match self
            .rigid_body_set
            .get(rapier_handle)
        {
            Some(rb) => rb.colliders().to_vec(),
            None => return false,
        };

        if !enabled {
            if self.detect_disabled.contains_key(&body_handle) {
                return true;
            }
            let mut saved = Vec::with_capacity(collider_handles.len());
            for handle in collider_handles {
                if let Some(collider) = self.collider_set.get_mut(handle) {
                    let original_groups = collider.collision_groups();
                    saved.push((handle, original_groups));
                    collider.set_collision_groups(rapier3d::geometry::InteractionGroups::new(
                        original_groups.memberships,
                        rapier3d::geometry::Group::NONE,
                    ));
                }
            }
            self.detect_disabled.insert(body_handle, saved);
        } else if let Some(saved) = self.detect_disabled.remove(&body_handle) {
            // Restaurar primero los grupos guardados (si un collider no
            // tenía base registrada, su filter restaurado pasa a ser la
            // base) y recalcular después: la matriz de capas ignoradas o
            // el include/exclude pueden haber cambiado mientras la
            // detección estaba desactivada.
            let handles: Vec<rapier3d::geometry::ColliderHandle> =
                saved.iter().map(|(h, _)| *h).collect();
            for (handle, original_groups) in saved {
                if let Some(collider) = self.collider_set.get_mut(handle) {
                    collider.set_collision_groups(original_groups);
                }
            }
            for handle in handles {
                self.recompute_collider_filter(handle);
            }
        }

        true
    }

    /// Removes a rigid body and its attached colliders.
    pub fn set_locked_axes(&mut self, body_handle: BodyHandle, bits: u8) -> bool {
        if let Some((handle, _)) = self.get_rapier_handle(body_handle) {
            if let Some(body) = self.rigid_body_set.get_mut(handle) {
                let mut axes = rapier3d::dynamics::LockedAxes::empty();
                if bits & 1 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_X;
                }
                if bits & 2 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_Y;
                }
                if bits & 4 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_Z;
                }
                if bits & 8 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_X;
                }
                if bits & 16 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_Y;
                }
                if bits & 32 != 0 {
                    axes |= rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_Z;
                }
                body.set_locked_axes(axes, true);
                return true;
            }
        }
        false
    }

    pub fn set_mass(&mut self, handle: BodyHandle, mass: f32) -> bool {
        if !mass.is_finite() || mass <= 0.0 {
            return false;
        }
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        // Con un override de COM/inercia activo las densidades están a
        // la mitad: restaurarlas primero para que `current` sea la masa
        // natural y el factor salga bien (la reaplicación del override
        // al final vuelve a reducirlas).
        self.restore_mprops_densities(handle);
        let Some(rb) = self.rigid_body_set.get(rapier) else {
            return false;
        };
        // Se suma la masa de los colliders (no rb.mass()) porque rb.mass() no se
        // actualiza hasta el siguiente step: dos set_mass seguidos acumularían el factor.
        let colliders: Vec<(rapier3d::geometry::ColliderHandle, f32, f32)> = rb
            .colliders()
            .iter()
            .filter_map(|&ch| self.collider_set.get(ch).map(|c| (ch, c.density(), c.mass())))
            .collect();
        let current: f32 = colliders.iter().map(|&(_, _, m)| m).sum();
        if current <= 1e-6 {
            // Sin colliders no hay densidades que reescalar y, sin masa,
            // el cuerpo queda inerte ante la gravedad y flota para siempre.
            let Some(cuerpo_rapier) = self.rigid_body_set.get_mut(rapier) else {
                return false;
            };
            cuerpo_rapier.set_additional_mass_properties(
                MassProperties::from_cuboid(mass, vector![0.5, 0.5, 0.5]),
                true,
            );
            return true;
        }
        let factor = mass / current;
        for (ch, density, _) in colliders {
            if let Some(c) = self.collider_set.get_mut(ch) {
                c.set_density(density * factor);
            }
        }
        // Con un override de COM/inercia activo, el reescalado de
        // densidades mueve S y el override quedaría obsoleto: se
        // reaplica con los mismos componentes fijados (apply restaura
        // las densidades a su natural —ahora la nueva masa— y vuelve a
        // reducirlas a la mitad; lo no fijado toma el natural nuevo).
        if self.mprops_override.contains_key(&handle) {
            return self.apply_current_override(handle);
        }
        true
    }

    pub fn get_mass(&self, handle: BodyHandle) -> Option<f32> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        self.rigid_body_set.get(rapier).map(|rb| rb.mass())
    }

    /// Centro de masa en el espacio LOCAL del cuerpo. Si hay un override
    /// de COM activo se devuelve su objetivo (siempre fresco, aunque las
    /// `local_mprops` cacheadas de Rapier aún no se hayan actualizado).
    pub fn get_center_of_mass(&self, handle: BodyHandle) -> Option<[f32; 3]> {
        if let Some(com) = self.com_override_activo(handle) {
            return Some(com);
        }
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let com = rb.mass_properties().local_mprops.local_com;
        Some(com.coords.into())
    }

    /// Centro de masa en espacio MUNDIAL (fresco, recalculado desde la
    /// pose actual, no desde el campo `world_com` que puede desactualizarse).
    pub fn get_world_center_of_mass(&self, handle: BodyHandle) -> Option<[f32; 3]> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let local_com = self.effective_local_com(handle, rb);
        let world_com = rb.position() * local_com;
        Some(world_com.coords.into())
    }

    /// COM local efectivo: el objetivo del override de COM si lo hay;
    /// si no, el de las `local_mprops` de Rapier.
    fn effective_local_com(&self, handle: BodyHandle, rb: &RigidBody) -> Point<f32> {
        if let Some(com) = self.com_override_activo(handle) {
            return Point::new(com[0], com[1], com[2]);
        }
        rb.mass_properties().local_mprops.local_com
    }

    /// COM manual del override, solo si automaticCenterOfMass está en false.
    fn com_override_activo(&self, handle: BodyHandle) -> Option<[f32; 3]> {
        if self
            .automatic_center_of_mass
            .get(&handle)
            .copied()
            .unwrap_or(true)
        {
            return None;
        }
        self.mprops_override.get(&handle).and_then(|ov| ov.com)
    }

    /// Inercia manual del override, solo si automaticInertiaTensor está en false.
    fn inertia_override_activo(&self, handle: BodyHandle) -> Option<([f32; 3], [f32; 4])> {
        if self
            .automatic_inertia_tensor
            .get(&handle)
            .copied()
            .unwrap_or(true)
        {
            return None;
        }
        self.mprops_override.get(&handle).and_then(|ov| ov.inertia)
    }

    /// Suma de las propiedades de masa de SOLO los colliders del cuerpo
    /// (sin la masa adicional establecida vía `set_additional_mass_properties`),
    /// cada una transformada a la pose local del cuerpo.
    fn colliders_mass_properties(&self, rb: &RigidBody) -> MassProperties {
        let mut total = MassProperties::default();
        let inv_pose = rb.position().inverse();
        for &h in rb.colliders() {
            if let Some(co) = self.collider_set.get(h) {
                let local = inv_pose * co.position();
                total += co.mass_properties().transform_by(&local);
            }
        }
        total
    }

    /// Inercia principal saneada desde `inv_principal_inertia_sqrt`: si
    /// alguna componente es 0 (eje sin inercia, p. ej. masa cero), se
    /// sustituye por una inercia enorme (1e9) para evitar una división
    /// por cero al invertir.
    fn inercia_principal_saneada(inv_sqrt: Vector<f32>) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for i in 0..3 {
            let s = inv_sqrt[i];
            out[i] = if s > 0.0 { 1.0 / (s * s) } else { 1.0e9 };
        }
        out
    }

    /// Restaura las densidades de los colliders reducidos por un override
    /// anterior a su valor natural (× 1/0.5) y vacía la lista de
    /// reducidos, para que una reaplicación parta de densidades naturales.
    /// Un collider añadido después del override no está en la lista y no
    /// se toca.
    fn restore_mprops_densities(&mut self, handle: BodyHandle) {
        if let Some(ov) = self.mprops_override.get_mut(&handle) {
            let halved = std::mem::take(&mut ov.halved);
            for ch in halved {
                if let Some(co) = self.collider_set.get_mut(ch) {
                    let d = co.density();
                    co.set_density(d / MPROPS_DENSITY_SCALE);
                }
            }
        }
    }

    /// Aplica (o limpia) el override de COM/inercia guardado en
    /// `mprops_override` para el cuerpo.
    ///
    /// POR QUÉ NO VALE `adicional = D - S` A SECAS: la suma/resta de
    /// `MassProperties` de parry es ponderada por masa. Cuando el total
    /// deseado D y la suma de colliders S tienen la MISMA masa (el caso
    /// normal al fijar solo el centro de masa o solo la inercia), la
    /// resta da una masa adicional de masa CERO, cuyo centro de masa es
    /// degenerado (0) y al sumarla de vuelta no mueve el COM: el override
    /// no se aplica y el getter lo lee sin cambiar (verificado en tests:
    /// `set_center_of_mass([0.2, 0, 0])` se leía `[0, 0, 0]`). La
    /// solución es reducir primero a la mitad la contribución de los
    /// colliders (densidades × 0.5, sin tocar la geometría): la adicional
    /// pasa a tener masa M/2 > 0 y el álgebra vuelve a estar bien
    /// definida. La masa total sigue siendo M y el COM/inercia totales
    /// quedan exactamente en el objetivo.
    ///
    /// Los componentes no fijados (`None`) toman su valor natural de los
    /// colliders, así que un `set_mass` posterior (que reescala las
    /// densidades) fluye a la inercia si solo se fijó el COM, como en
    /// Unity. Si no queda ningún componente fijado, el override se
    /// LIMPIA del todo (densidades restauradas, adicional a cero,
    /// entrada borrada) en vez de dejar un override fantasma.
    fn apply_current_override(&mut self, handle: BodyHandle) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        // 1. Restaurar las densidades a su valor natural (deshacer el
        // halve de un override anterior, solo en los colliders que se
        // redujeron entonces; un collider añadido después no se toca).
        self.restore_mprops_densities(handle);
        let Some(rb) = self.rigid_body_set.get(rapier) else {
            return false;
        };
        // 2. S natural (fresco, del ColliderSet) y masa total M: se suma
        // de los colliders, NO se lee rb.mass() (desactualizado hasta el
        // siguiente step tras un cambio de densidad, como en set_mass).
        let natural = self.colliders_mass_properties(rb);
        let masa_total = natural.mass();
        if !masa_total.is_finite() || masa_total <= 1e-6 {
            // Sin masa no se puede sostener un override: limpiar el
            // estado para no dejar la entrada huérfana con densidades
            // naturales y una adicional obsoleta.
            if let Some(rb) = self.rigid_body_set.get_mut(rapier) {
                rb.set_additional_mass_properties(MassProperties::default(), true);
                rb.recompute_mass_properties_from_colliders(&self.collider_set);
            }
            self.mprops_override.remove(&handle);
            return false;
        }
        let com_natural: [f32; 3] = natural.local_com.coords.into();
        let inercia_natural =
            Self::inercia_principal_saneada(natural.inv_principal_inertia_sqrt);
        let qn = natural.principal_inertia_local_frame.quaternion();
        let frame_natural = [qn.i, qn.j, qn.k, qn.w];
        // 3. Resolver objetivos: lo fijado manda; lo demás, natural.
        // El valor manual solo manda si el toggle automático está en false.
        let com_obj = self.com_override_activo(handle);
        let inertia_obj = self.inertia_override_activo(handle);
        // Sin componentes fijados no hay nada que aplicar: limpiar.
        if com_obj.is_none() && inertia_obj.is_none() {
            let Some(rb) = self.rigid_body_set.get_mut(rapier) else {
                return false;
            };
            rb.set_additional_mass_properties(MassProperties::default(), true);
            rb.recompute_mass_properties_from_colliders(&self.collider_set);
            self.mprops_override.remove(&handle);
            return true;
        }
        let com_objetivo = com_obj.unwrap_or(com_natural);
        let (tensor, rot) = inertia_obj.unwrap_or((inercia_natural, frame_natural));
        if !com_objetivo.iter().all(|v| v.is_finite())
            || !tensor.iter().all(|v| v.is_finite())
            || !rot.iter().all(|v| v.is_finite())
            || tensor.iter().any(|v| *v <= 0.0)
        {
            return false;
        }
        let frame_objetivo_q = nalgebra::UnitQuaternion::from_quaternion(
            nalgebra::Quaternion::new(rot[3], rot[0], rot[1], rot[2]),
        );
        // 4. Reducir los colliders a la mitad (densidades × 0.5).
        let mut halved_nuevo = Vec::new();
        for &ch in rb.colliders() {
            if let Some(co) = self.collider_set.get_mut(ch) {
                let d = co.density();
                co.set_density(d * MPROPS_DENSITY_SCALE);
                halved_nuevo.push(ch);
            }
        }
        // S' = S/2: misma COM, mitad de masa e inercia. Se recalcula
        // desde el ColliderSet para no depender de cachés.
        let Some(rb) = self.rigid_body_set.get(rapier) else {
            return false;
        };
        let mitad = self.colliders_mass_properties(rb);
        // 5. D con masa M y objetivos; adicional = D - S' (masa M/2).
        let total_deseado = MassProperties::with_principal_inertia_frame(
            Point::new(com_objetivo[0], com_objetivo[1], com_objetivo[2]),
            masa_total,
            Vector::new(tensor[0], tensor[1], tensor[2]),
            frame_objetivo_q,
        );
        let adicional = total_deseado - mitad;
        let Some(rb) = self.rigid_body_set.get_mut(rapier) else {
            return false;
        };
        rb.set_additional_mass_properties(adicional, true);
        rb.recompute_mass_properties_from_colliders(&self.collider_set);
        if let Some(ov) = self.mprops_override.get_mut(&handle) {
            ov.halved = halved_nuevo;
        }
        true
    }

    /// Total actual (inercia principal + frame) del cuerpo: la fijada si
    /// la hay; si no, la natural de los colliders (fresca). OJO: con un
    /// override activo las densidades están a la mitad y la inercia de S
    /// también; la natural es el doble (la escala uniforme de densidades
    /// escala la inercia linealmente).
    fn total_inertia(&self, handle: BodyHandle) -> Option<([f32; 3], [f32; 4])> {
        let halved = self.mprops_override.contains_key(&handle);
        if halved {
            if let Some(inertia) = self.inertia_override_activo(handle) {
                return Some(inertia);
            }
        }
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let s = self.colliders_mass_properties(rb);
        let mut inercia = Self::inercia_principal_saneada(s.inv_principal_inertia_sqrt);
        if halved {
            for v in inercia.iter_mut() {
                *v /= MPROPS_DENSITY_SCALE;
            }
        }
        let q = s.principal_inertia_local_frame.quaternion();
        Some((inercia, [q.i, q.j, q.k, q.w]))
    }

    /// Garantiza que existe una entrada de override para el cuerpo (con
    /// ambos componentes en `None`) y la devuelve para fijar uno de ellos.
    fn mprops_entry(&mut self, handle: BodyHandle) -> &mut MpropsOverride {
        self.mprops_override.entry(handle).or_insert(MpropsOverride {
            com: None,
            inertia: None,
            halved: Vec::new(),
        })
    }

    /// Fija el centro de masa del cuerpo, conservando su inercia actual
    /// (fijada o natural).
    pub fn set_center_of_mass(&mut self, handle: BodyHandle, com: [f32; 3]) -> bool {
        if !com.iter().all(|v| v.is_finite()) {
            return false;
        }
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.mprops_entry(handle).com = Some(com);
        self.automatic_center_of_mass.insert(handle, false);
        self.apply_current_override(handle)
    }

    /// Restaura el centro de masa al que derivan únicamente los colliders,
    /// conservando la inercia actual (fijada o natural).
    pub fn reset_center_of_mass(&mut self, handle: BodyHandle) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.automatic_center_of_mass.insert(handle, true);
        if let Some(ov) = self.mprops_override.get_mut(&handle) {
            ov.com = None;
        } else {
            return true; // Sin override no hay nada que restaurar.
        }
        self.apply_current_override(handle)
    }

    /// Tensor de inercia principal actual (diagonal, en el frame devuelto)
    /// y el frame como cuaternión (x, y, z, w).
    pub fn get_inertia_tensor(&self, handle: BodyHandle) -> Option<([f32; 3], [f32; 4])> {
        self.total_inertia(handle)
    }

    /// Fija el tensor de inercia principal (diagonal) y su frame,
    /// conservando el centro de masa actual (fijado o natural).
    pub fn set_inertia_tensor(
        &mut self,
        handle: BodyHandle,
        tensor: [f32; 3],
        rotation: [f32; 4],
    ) -> bool {
        if !tensor.iter().all(|v| v.is_finite() && *v > 0.0)
            || !rotation.iter().all(|v| v.is_finite())
        {
            return false;
        }
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.mprops_entry(handle).inertia = Some((tensor, rotation));
        self.automatic_inertia_tensor.insert(handle, false);
        self.apply_current_override(handle)
    }

    /// Restaura la inercia principal y su frame a los que derivan
    /// únicamente de los colliders, conservando el centro de masa actual
    /// (fijado o natural).
    pub fn reset_inertia_tensor(&mut self, handle: BodyHandle) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.automatic_inertia_tensor.insert(handle, true);
        if let Some(ov) = self.mprops_override.get_mut(&handle) {
            ov.inertia = None;
        } else {
            return true; // Sin override no hay nada que restaurar.
        }
        self.apply_current_override(handle)
    }

    /// automaticCenterOfMass (Unity). A false sin COM manual guardado congela
    /// el COM efectivo actual como manual. A true el natural vuelve a mandar;
    /// el manual guardado se ignora (y se descarta si tampoco queda inercia manual activa).
    pub fn set_automatic_center_of_mass(&mut self, handle: BodyHandle, automatic: bool) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        if !automatic {
            let tiene_manual = self
                .mprops_override
                .get(&handle)
                .is_some_and(|ov| ov.com.is_some());
            if !tiene_manual {
                let Some(com) = self.get_center_of_mass(handle) else {
                    return false;
                };
                self.mprops_entry(handle).com = Some(com);
            }
        }
        self.automatic_center_of_mass.insert(handle, automatic);
        self.apply_current_override(handle)
    }

    /// automaticCenterOfMass del cuerpo (defecto true). None si no existe.
    pub fn get_automatic_center_of_mass(&self, handle: BodyHandle) -> Option<bool> {
        self.get_rapier_handle(handle)?;
        Some(
            self.automatic_center_of_mass
                .get(&handle)
                .copied()
                .unwrap_or(true),
        )
    }

    /// automaticInertiaTensor (Unity). Misma semántica que
    /// set_automatic_center_of_mass, con snapshot de la inercia efectiva.
    pub fn set_automatic_inertia_tensor(&mut self, handle: BodyHandle, automatic: bool) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        if !automatic {
            let tiene_manual = self
                .mprops_override
                .get(&handle)
                .is_some_and(|ov| ov.inertia.is_some());
            if !tiene_manual {
                let Some(inertia) = self.total_inertia(handle) else {
                    return false;
                };
                self.mprops_entry(handle).inertia = Some(inertia);
            }
        }
        self.automatic_inertia_tensor.insert(handle, automatic);
        self.apply_current_override(handle)
    }

    /// automaticInertiaTensor del cuerpo (defecto true). None si no existe.
    pub fn get_automatic_inertia_tensor(&self, handle: BodyHandle) -> Option<bool> {
        self.get_rapier_handle(handle)?;
        Some(
            self.automatic_inertia_tensor
                .get(&handle)
                .copied()
                .unwrap_or(true),
        )
    }

    /// ClosestPointOnBounds (Unity): punto más cercano a `point` sobre los AABB
    /// mundiales de los colliders del cuerpo. Punto interior → el propio punto.
    /// None si el cuerpo no existe, no tiene colliders o el punto no es finito.
    pub fn closest_point_on_bounds(&self, handle: BodyHandle, point: [f32; 3]) -> Option<[f32; 3]> {
        if !point.iter().all(|v| v.is_finite()) {
            return None;
        }
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        rb.colliders()
            .iter()
            .filter_map(|&ch| self.collider_set.get(ch))
            .map(|collider| {
                let aabb = collider.compute_aabb();
                let candidato: [f32; 3] = std::array::from_fn(|i| {
                    point[i].clamp(aabb.mins.coords[i], aabb.maxs.coords[i])
                });
                let d2: f32 = (0..3).map(|i| (candidato[i] - point[i]).powi(2)).sum();
                (candidato, d2)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(candidato, _)| candidato)
    }

    /// Velocidad lineal de un punto del cuerpo, dado en coordenadas MUNDIALES.
    pub fn get_point_velocity(&self, handle: BodyHandle, point: [f32; 3]) -> Option<[f32; 3]> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let world_com = rb.position() * self.effective_local_com(handle, rb);
        let p = Point::new(point[0], point[1], point[2]);
        let r = p - world_com;
        let v = rb.linvel() + rb.angvel().cross(&r);
        Some([v.x, v.y, v.z])
    }

    /// Velocidad lineal de un punto del cuerpo, dado en coordenadas LOCALES,
    /// devuelta también en coordenadas LOCALES del cuerpo.
    pub fn get_relative_point_velocity(
        &self,
        handle: BodyHandle,
        local_point: [f32; 3],
    ) -> Option<[f32; 3]> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let local_p = Point::new(local_point[0], local_point[1], local_point[2]);
        let world_p = rb.position() * local_p;
        let world_com = rb.position() * self.effective_local_com(handle, rb);
        let r = world_p - world_com;
        let v_world = rb.linvel() + rb.angvel().cross(&r);
        let v_local = rb.rotation().inverse_transform_vector(&v_world);
        Some([v_local.x, v_local.y, v_local.z])
    }

    /// Mueve un cuerpo CINEMÁTICO a la pose indicada (posición + rotación)
    /// para el siguiente step. Devuelve false si el cuerpo no es cinemático.
    pub fn move_kinematic(&mut self, handle: BodyHandle, pos: [f32; 3], quat: [f32; 4]) -> bool {
        if !pos.iter().all(|v| v.is_finite()) || !quat.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let Some(rb) = self.rigid_body_set.get_mut(rapier) else {
            return false;
        };
        if rb.body_type() != RigidBodyType::KinematicPositionBased {
            return false;
        }
        let rotation = nalgebra::UnitQuaternion::from_quaternion(nalgebra::Quaternion::new(
            quat[3], quat[0], quat[1], quat[2],
        ));
        let translation = Translation::from(vector![pos[0], pos[1], pos[2]]);
        rb.set_next_kinematic_position(Isometry::from_parts(translation, rotation));
        true
    }

    /// Mueve solo la rotación de un cuerpo CINEMÁTICO para el siguiente
    /// step, conservando la traslación programada. Devuelve false si el
    /// cuerpo no es cinemático.
    pub fn move_kinematic_rotation(&mut self, handle: BodyHandle, quat: [f32; 4]) -> bool {
        if !quat.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let Some(rb) = self.rigid_body_set.get_mut(rapier) else {
            return false;
        };
        if rb.body_type() != RigidBodyType::KinematicPositionBased {
            return false;
        }
        let rotation = nalgebra::UnitQuaternion::from_quaternion(nalgebra::Quaternion::new(
            quat[3], quat[0], quat[1], quat[2],
        ));
        rb.set_next_kinematic_rotation(rotation);
        true
    }

    /// Barre todos los colliders de un cuerpo en su pose actual, en la
    /// dirección `dir`, hasta `max_dist`, excluyendo el propio cuerpo.
    /// Devuelve el impacto más cercano entre todos sus colliders.
    pub fn sweep_body(&mut self, handle: BodyHandle, dir: [f32; 3], max_dist: f32) -> Option<ShapeHit> {
        if !dir.iter().all(|v| v.is_finite()) || !max_dist.is_finite() || max_dist <= 0.0 {
            return None;
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return None;
        }
        let dir_vec = dir_vec.normalize();

        let (rapier, _) = self.get_rapier_handle(handle)?;
        let collider_handles: Vec<rapier3d::geometry::ColliderHandle> =
            self.rigid_body_set.get(rapier)?.colliders().to_vec();
        if collider_handles.is_empty() {
            return None;
        }

        self.ensure_query_pipeline();

        let pred = move |_h: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled() && collider.parent() != Some(rapier)
        };
        let filter = QueryFilter::default().predicate(&pred).exclude_sensors();
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);

        let mut mejor: Option<ShapeHit> = None;
        for ch in collider_handles {
            let Some(co) = self.collider_set.get(ch) else { continue };
            let shape = co.shape();
            let pose = *co.position();
            if let Some((hit_handle, hit)) = self.query_pipeline.cast_shape(
                &self.rigid_body_set,
                &self.collider_set,
                &pose,
                &dir_vec,
                shape,
                options,
                filter,
            ) {
                if let Some(entity_id) = self.entity_of_collider(hit_handle) {
                    let candidato = ShapeHit {
                        entity_id,
                        point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                        normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                        distance: hit.time_of_impact,
                        barycentric: [0.0; 3],
                        triangle_index: -1,
                    };
                    if mejor.map(|m| candidato.distance < m.distance).unwrap_or(true) {
                        mejor = Some(candidato);
                    }
                }
            }
        }
        mejor
    }

    /// Como `sweep_body`, pero recoge el impacto más cercano POR ENTIDAD
    /// golpeada entre todos los colliders del cuerpo, ordenado por
    /// distancia ascendente.
    ///
    /// `cast_shape` devuelve solo el PRIMER impacto de cada barrido, así
    /// que se itera: en cada vuelta se toma el impacto más cercano entre
    /// todos los colliders del cuerpo, se anota su entidad y se repite el
    /// barrido excluyendo el cuerpo de esa entidad (por su handle de
    /// Rapier, sin tocar `self` dentro del predicado), hasta que no
    /// quede nada o se llegue al tope de iteraciones.
    pub fn sweep_body_all(&mut self, handle: BodyHandle, dir: [f32; 3], max_dist: f32) -> Vec<ShapeHit> {
        if !dir.iter().all(|v| v.is_finite()) || !max_dist.is_finite() || max_dist <= 0.0 {
            return Vec::new();
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return Vec::new();
        }
        let dir_vec = dir_vec.normalize();

        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return Vec::new();
        };
        let collider_handles: Vec<rapier3d::geometry::ColliderHandle> = match self
            .rigid_body_set
            .get(rapier)
        {
            Some(rb) => rb.colliders().to_vec(),
            None => return Vec::new(),
        };
        if collider_handles.is_empty() {
            return Vec::new();
        }

        self.ensure_query_pipeline();
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);

        let mut resultado: Vec<ShapeHit> = Vec::new();
        let mut excluidos: std::collections::HashSet<rapier3d::dynamics::RigidBodyHandle> =
            std::collections::HashSet::new();
        for _ in 0..64 {
            // Mejor impacto de esta vuelta entre todos los colliders.
            let mut mejor: Option<ShapeHit> = None;
            let mut mejor_cuerpo: Option<rapier3d::dynamics::RigidBodyHandle> = None;
            for ch in &collider_handles {
                let Some(co) = self.collider_set.get(*ch) else { continue };
                let shape = co.shape();
                let pose = *co.position();
                let pred = |_h: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
                    collider.is_enabled()
                        && match collider.parent() {
                            Some(p) => p != rapier && !excluidos.contains(&p),
                            None => true,
                        }
                };
                let filter = QueryFilter::default().predicate(&pred).exclude_sensors();
                if let Some((hit_handle, hit)) = self.query_pipeline.cast_shape(
                    &self.rigid_body_set,
                    &self.collider_set,
                    &pose,
                    &dir_vec,
                    shape,
                    options,
                    filter,
                ) {
                    if let Some(entity_id) = self.entity_of_collider(hit_handle) {
                        let candidato = ShapeHit {
                            entity_id,
                            point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                            normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                            distance: hit.time_of_impact,
                            barycentric: [0.0; 3],
                            triangle_index: -1,
                        };
                        if mejor.map(|m| candidato.distance < m.distance).unwrap_or(true) {
                            mejor = Some(candidato);
                            mejor_cuerpo = self
                                .collider_set
                                .get(hit_handle)
                                .and_then(|c| c.parent());
                        }
                    }
                }
            }
            match (mejor, mejor_cuerpo) {
                (Some(h), Some(cuerpo)) => {
                    excluidos.insert(cuerpo);
                    resultado.push(h);
                }
                _ => break,
            }
        }

        resultado.sort_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal));
        resultado
    }

    pub fn set_linear_damping(&mut self, handle: BodyHandle, damping: f32) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.set_linear_damping(damping);
                true
            }
            None => false,
        }
    }

    pub fn get_linear_damping(&self, handle: BodyHandle) -> Option<f32> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        self.rigid_body_set.get(rapier).map(|rb| rb.linear_damping())
    }

    pub fn set_angular_damping(&mut self, handle: BodyHandle, damping: f32) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.set_angular_damping(damping);
                true
            }
            None => false,
        }
    }

    pub fn get_angular_damping(&self, handle: BodyHandle) -> Option<f32> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        self.rigid_body_set.get(rapier).map(|rb| rb.angular_damping())
    }

    /// Fija las iteraciones TOTALES del solver para el cuerpo. Rapier solo admite
    /// iteraciones adicionales sobre la base global, así que se guarda
    /// `n - base` saturado a 0. Los valores negativos cuentan como 0.
    /// Defecto de solverIterations y solverVelocityIterations: la base de Rapier en este motor.
    const DEFAULT_SOLVER_ITERATIONS: i32 = 4;

    /// Guarda solverIterations (TOTAL) del cuerpo y aplica el contador de Rapier.
    /// Rapier 0.23 tiene un único contador adicional por cuerpo, compartido con
    /// solverVelocityIterations: manda el máximo de ambas (ver apply_solver_iterations).
    pub fn set_solver_iterations(&mut self, handle: BodyHandle, iterations: i32) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.solver_iterations.insert(handle, iterations);
        self.apply_solver_iterations(handle)
    }

    /// Guarda solverVelocityIterations (TOTAL) del cuerpo. Rapier 0.23 solo tiene
    /// un contador adicional por cuerpo (set_additional_solver_iterations), compartido
    /// con solverIterations: se aplica
    /// additional = max(solver_iterations, solver_velocity_iterations) - base global,
    /// saturado a 0.
    pub fn set_solver_velocity_iterations(&mut self, handle: BodyHandle, iterations: i32) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        self.solver_velocity_iterations.insert(handle, iterations);
        self.apply_solver_iterations(handle)
    }

    /// Devuelve el valor GUARDADO de solverVelocityIterations (4 si nunca se fijó),
    /// no el efectivo. El efectivo lo da get_solver_iterations.
    pub fn get_solver_velocity_iterations(&self, handle: BodyHandle) -> Option<i32> {
        self.get_rapier_handle(handle)?;
        Some(
            self.solver_velocity_iterations
                .get(&handle)
                .copied()
                .unwrap_or(Self::DEFAULT_SOLVER_ITERATIONS),
        )
    }

    /// additional = max(solver, velocity) - base global, saturado a 0.
    fn apply_solver_iterations(&mut self, handle: BodyHandle) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let solver = self
            .solver_iterations
            .get(&handle)
            .copied()
            .unwrap_or(Self::DEFAULT_SOLVER_ITERATIONS);
        let velocity = self
            .solver_velocity_iterations
            .get(&handle)
            .copied()
            .unwrap_or(Self::DEFAULT_SOLVER_ITERATIONS);
        let base = self.integration_parameters.num_solver_iterations.get();
        let additional = (solver.max(velocity).max(0) as usize).saturating_sub(base);
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.set_additional_solver_iterations(additional);
                true
            }
            None => false,
        }
    }

    /// Devuelve las iteraciones TOTALES (base global + adicionales del cuerpo).
    pub fn get_solver_iterations(&self, handle: BodyHandle) -> Option<i32> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let base = self.integration_parameters.num_solver_iterations.get();
        self.rigid_body_set.get(rapier).map(|rb| {
            i32::try_from(base.saturating_add(rb.additional_solver_iterations()))
                .unwrap_or(i32::MAX)
        })
    }

    /// `Rigidbody.includeLayers` de Unity: capas ADICIONALES a la
    /// matriz que todos los colliders del cuerpo pueden contactar.
    /// Defecto 0 (sin override: manda la matriz); 0 no bloquea nada.
    /// Se propaga al momento al override efectivo de cada collider
    /// (también a los añadidos después, vía `register_collider_layers`)
    /// y despierta el cuerpo para que un contacto vivo se reevalúe.
    pub fn set_include_layers(&mut self, handle: BodyHandle, mask: u32) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        if self.rb_include_layers.get(&handle).copied().unwrap_or(0) == mask {
            return true;
        }
        self.rb_include_layers.insert(handle, mask);
        self.apply_layer_filter(handle)
    }

    /// None si el cuerpo no existe; Some(0) por defecto (Unity).
    pub fn get_include_layers(&self, handle: BodyHandle) -> Option<u32> {
        self.get_rapier_handle(handle)?;
        Some(self.rb_include_layers.get(&handle).copied().unwrap_or(0))
    }

    /// `Rigidbody.excludeLayers` de Unity: capas que ningún collider
    /// del cuerpo contacta, aunque la matriz o el include las permitan
    /// (excluir manda sobre incluir). Defecto 0.
    pub fn set_exclude_layers(&mut self, handle: BodyHandle, mask: u32) -> bool {
        if self.get_rapier_handle(handle).is_none() {
            return false;
        }
        if self.rb_exclude_layers.get(&handle).copied().unwrap_or(0) == mask {
            return true;
        }
        self.rb_exclude_layers.insert(handle, mask);
        self.apply_layer_filter(handle)
    }

    /// None si el cuerpo no existe; Some(0) por defecto.
    pub fn get_exclude_layers(&self, handle: BodyHandle) -> Option<u32> {
        self.get_rapier_handle(handle)?;
        Some(self.rb_exclude_layers.get(&handle).copied().unwrap_or(0))
    }

    /// Handle Rapier vivo del slot (entity, index), si existe.
    fn rapier_collider_de_slot(
        &self,
        entity_id: u64,
        index: u32,
    ) -> Option<rapier3d::geometry::ColliderHandle> {
        let slot = self.slot_collider(entity_id, index)?;
        self.collider_set
            .iter()
            .find(|(ch, _)| ch.into_raw_parts().0 as u64 == slot.handle)
            .map(|(ch, _)| ch)
    }

    /// Override propio guardado de un collider (sin la parte del
    /// cuerpo); defecto todo cero si nunca se fijó.
    fn override_propio(&self, ch: rapier3d::geometry::ColliderHandle) -> LayerOverride {
        let key = ch.into_raw_parts().0 as u64;
        self.collider_overrides.get(&key).copied().unwrap_or_default()
    }

    /// Fuerza que Rapier reevalúe en el próximo substep los pares ya
    /// registrados de un collider cuyo filtro de capas cambió.
    ///
    /// Raíz (peces .144): el par solapado ya existe en el grafo de la
    /// narrow-phase, pero Rapier solo lo re-filtra (hook de capas) si
    /// algún collider del par tiene un cambio que
    /// `needs_narrow_phase_update` acepte. Reescribir `user_data` solo
    /// marca MODIFIED (no basta) y despertar cuerpos no marca nada en
    /// colliders estáticos: un par denegado, solapado y quieto quedaba
    /// sin contacto/intersección ni Enter al permitirlo, hasta que un
    /// AABB cambiara. `set_collision_groups` con el mismo valor es
    /// no-op en Rapier 0.23, así que se alterna un bit del filter y
    /// se restaura en la misma llamada: los grupos finales son
    /// idénticos (ningún substep ve el intermedio) y queda marcado
    /// GROUPS, el cambio que la narrow-phase usa para re-filtrar por
    /// grupos. No toca forma, material, sensor ni el grafo: el par no
    /// se duplica y Enter/Exit solo salen si el estado cambia.
    fn forzar_refiltrado_capas(&mut self, ch: rapier3d::geometry::ColliderHandle) {
        if let Some(collider) = self.collider_set.get_mut(ch) {
            let groups = collider.collision_groups();
            collider.set_collision_groups(InteractionGroups::new(
                groups.memberships,
                Group::from_bits_truncate(groups.filter.bits() ^ 1),
            ));
            collider.set_collision_groups(groups);
        }
    }

    /// Fija el override propio de un collider y refresca su efectivo.
    fn fijar_override_propio(
        &mut self,
        ch: rapier3d::geometry::ColliderHandle,
        override_: LayerOverride,
    ) -> bool {
        let key = ch.into_raw_parts().0 as u64;
        if self.override_propio(ch) == override_ {
            return true;
        }
        self.collider_overrides.insert(key, override_);
        self.refresh_collider_override(ch);
        self.forzar_refiltrado_capas(ch);
        // Despierta todo: el otro cuerpo del par puede estar dormido
        // (p. ej. cambiar la prioridad del suelo bajo una bola en
        // reposo) y el par debe reevaluarse en el siguiente substep.
        for (_, rb) in self.rigid_body_set.iter_mut() {
            rb.wake_up(true);
        }
        true
    }

    /// `Collider.includeLayers` del collider (entity, index):
    /// `INDICE_MESH_COLLIDER` para el Mesh Collider. false si el slot
    /// no existe (entidad sin colliders registrados).
    pub fn set_collider_include_layers(&mut self, entity_id: u64, index: u32, mask: u32) -> bool {
        let Some(ch) = self.rapier_collider_de_slot(entity_id, index) else {
            return false;
        };
        let mut override_ = self.override_propio(ch);
        override_.include = mask;
        self.fijar_override_propio(ch, override_)
    }

    /// None si el slot no existe; Some(0) por defecto (Unity).
    pub fn get_collider_include_layers(&self, entity_id: u64, index: u32) -> Option<u32> {
        let ch = self.rapier_collider_de_slot(entity_id, index)?;
        Some(self.override_propio(ch).include)
    }

    /// `Collider.excludeLayers` del collider (entity, index).
    pub fn set_collider_exclude_layers(&mut self, entity_id: u64, index: u32, mask: u32) -> bool {
        let Some(ch) = self.rapier_collider_de_slot(entity_id, index) else {
            return false;
        };
        let mut override_ = self.override_propio(ch);
        override_.exclude = mask;
        self.fijar_override_propio(ch, override_)
    }

    /// None si el slot no existe; Some(0) por defecto.
    pub fn get_collider_exclude_layers(&self, entity_id: u64, index: u32) -> Option<u32> {
        let ch = self.rapier_collider_de_slot(entity_id, index)?;
        Some(self.override_propio(ch).exclude)
    }

    /// `Collider.layerOverridePriority` del collider (entity, index).
    pub fn set_collider_layer_override_priority(
        &mut self,
        entity_id: u64,
        index: u32,
        priority: i32,
    ) -> bool {
        let Some(ch) = self.rapier_collider_de_slot(entity_id, index) else {
            return false;
        };
        let mut override_ = self.override_propio(ch);
        override_.priority = priority;
        self.fijar_override_propio(ch, override_)
    }

    /// None si el slot no existe; Some(0) por defecto (Unity).
    pub fn get_collider_layer_override_priority(
        &self,
        entity_id: u64,
        index: u32,
    ) -> Option<i32> {
        let ch = self.rapier_collider_de_slot(entity_id, index)?;
        Some(self.override_propio(ch).priority)
    }

    /// Reempaqueta en el `user_data` del collider su override
    /// EFECTIVO: propio | Rigidbody (include y exclude por unión; la
    /// prioridad es solo del collider, como en Unity).
    fn refresh_collider_override(&mut self, ch: rapier3d::geometry::ColliderHandle) {
        let propio = self.override_propio(ch);
        let body_handle = self
            .collider_set
            .get(ch)
            .and_then(|c| c.parent())
            .and_then(|p| self.handle_lookup.get(&p).copied());
        let (rb_include, rb_exclude) = match body_handle {
            Some(h) => (
                self.rb_include_layers.get(&h).copied().unwrap_or(0),
                self.rb_exclude_layers.get(&h).copied().unwrap_or(0),
            ),
            None => (0, 0),
        };
        let efectivo = LayerOverride {
            include: propio.include | rb_include,
            exclude: propio.exclude | rb_exclude,
            priority: propio.priority,
        };
        if let Some(collider) = self.collider_set.get_mut(ch) {
            collider.user_data = empaquetar_override(efectivo);
        }
    }

    /// Recalcula la puerta gruesa de grupos de UN collider: filter =
    /// base (cfg.mask registrada; si no hay registro, el filter
    /// actual pasa a ser la base). La matriz y los overrides no van
    /// en el filter: los decide el hook por par, así las consultas
    /// (raycast/overlap) no heredan la matriz, como en Unity. Si el
    /// cuerpo tiene detectCollisions desactivado, el filter queda a
    /// NONE (nadie resucita colisiones reescribiendo capas).
    fn recompute_collider_filter(&mut self, ch: rapier3d::geometry::ColliderHandle) {
        let Some((groups, parent)) = self
            .collider_set
            .get(ch)
            .map(|c| (c.collision_groups(), c.parent()))
        else {
            return;
        };
        let key = ch.into_raw_parts().0 as u64;
        let base = *self
            .layer_base_masks
            .entry(key)
            .or_insert(groups.filter.bits());
        let body_handle = parent.and_then(|p| self.handle_lookup.get(&p).copied());
        let detect_off = body_handle
            .map(|h| self.detect_disabled.contains_key(&h))
            .unwrap_or(false);
        let filter = if detect_off { 0 } else { base };
        if let Some(collider) = self.collider_set.get_mut(ch) {
            collider.set_collision_groups(InteractionGroups::new(
                groups.memberships,
                Group::from_bits_truncate(filter),
            ));
        }
        self.refresh_collider_override(ch);
        // Si el filter final coincide con el anterior, Rapier no marcó
        // GROUPS y el par solapado quieto no se re-filtraría (ver
        // `forzar_refiltrado_capas`).
        self.forzar_refiltrado_capas(ch);
    }

    /// Refresca el override efectivo de todos los colliders del
    /// cuerpo y lo despierta (un contacto vivo debe reevaluarse con
    /// las capas nuevas en el siguiente substep).
    fn apply_layer_filter(&mut self, handle: BodyHandle) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let Some(rb) = self.rigid_body_set.get(rapier) else {
            return false;
        };
        let colliders = rb.colliders().to_vec();
        for ch in colliders {
            self.recompute_collider_filter(ch);
        }
        for (_, rb) in self.rigid_body_set.iter_mut() {
            rb.wake_up(true);
        }
        true
    }

    /// Registra un collider recién insertado: su base (cfg.mask), su
    /// override propio (el que `apply_config` empaquetó en user_data;
    /// sin marca = sin override) y su efectivo con la parte del
    /// cuerpo ya vigente. Devuelve el raw u64 del handle.
    fn register_collider_layers(&mut self, collider_handle: rapier3d::prelude::ColliderHandle) -> u64 {
        let key = collider_handle.into_raw_parts().0 as u64;
        if let Some(collider) = self.collider_set.get(collider_handle) {
            self.layer_base_masks
                .insert(key, collider.collision_groups().filter.bits());
            let propio = desempaquetar_override(collider.user_data);
            self.collider_overrides.insert(key, propio);
        }
        self.recompute_collider_filter(collider_handle);
        key
    }

    /// Gravedad del mundo (Physics.gravity de Unity).
    pub fn gravity(&self) -> [f32; 3] {
        [self.gravity.x, self.gravity.y, self.gravity.z]
    }

    /// Fija la gravedad del mundo. No finita = se ignora (false).
    pub fn set_gravity(&mut self, gravity: [f32; 3]) -> bool {
        if !gravity.iter().all(|v| v.is_finite()) {
            return false;
        }
        self.gravity = vector![gravity[0], gravity[1], gravity[2]];
        true
    }

    /// GetIgnoreLayerCollision de Unity: ¿las capas `a` y `b` se
    /// ignoran entre sí? Capas fuera de 0..=31 devuelven false.
    pub fn get_ignore_layer_collision(&self, a: u32, b: u32) -> bool {
        if a > 31 || b > 31 {
            return false;
        }
        self.ignore_layer_matrix[a as usize] & (1u32 << b) != 0
    }

    /// IgnoreLayerCollision de Unity: marca (o desmarca) el par de
    /// capas como ignorado, en ambos sentidos. La matriz la lee el
    /// hook de par, pero Rapier solo re-filtra un par ya registrado
    /// si un collider suyo cambió (ver `forzar_refiltrado_capas`):
    /// se fuerza el re-filtrado de los colliders de las capas `a` y
    /// `b` (acotado a afectados; el barrido para encontrarlos es
    /// O(colliders), como el despertar de cuerpos) y se despiertan
    /// los cuerpos. Capas fuera de 0..=31 devuelve false.
    pub fn set_ignore_layer_collision(&mut self, a: u32, b: u32, ignore: bool) -> bool {
        if a > 31 || b > 31 {
            return false;
        }
        if self.get_ignore_layer_collision(a, b) == ignore {
            return true;
        }
        if ignore {
            self.ignore_layer_matrix[a as usize] |= 1u32 << b;
            self.ignore_layer_matrix[b as usize] |= 1u32 << a;
        } else {
            self.ignore_layer_matrix[a as usize] &= !(1u32 << b);
            self.ignore_layer_matrix[b as usize] &= !(1u32 << a);
        }
        let afectados: Vec<rapier3d::geometry::ColliderHandle> = self
            .collider_set
            .iter()
            .filter(|(_, c)| {
                let m = c.collision_groups().memberships.bits();
                m & ((1u32 << a) | (1u32 << b)) != 0
            })
            .map(|(ch, _)| ch)
            .collect();
        for ch in afectados {
            self.forzar_refiltrado_capas(ch);
        }
        for (_, rb) in self.rigid_body_set.iter_mut() {
            rb.wake_up(true);
        }
        true
    }

    /// Collider.enabled de Unity, a nivel de entidad: activa o
    /// desactiva TODOS los colliders nativos de la entidad (la fachada
    /// no distingue colliders individuales de una misma entidad).
    /// false si la entidad no tiene cuerpo o no tiene colliders.
    pub fn set_colliders_enabled(&mut self, entity_id: u64, enabled: bool) -> bool {
        let Some(handle) = self.get_body_by_entity(entity_id) else {
            return false;
        };
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let colliders: Vec<rapier3d::geometry::ColliderHandle> = match self
            .rigid_body_set
            .get(rapier)
        {
            Some(rb) => rb.colliders().to_vec(),
            None => return false,
        };
        if colliders.is_empty() {
            return false;
        }
        for ch in colliders {
            if let Some(collider) = self.collider_set.get_mut(ch) {
                collider.set_enabled(enabled);
            }
        }
        true
    }

    /// None si la entidad no tiene cuerpo o colliders; Some(true) solo
    /// si TODOS sus colliders están habilitados.
    pub fn colliders_enabled(&self, entity_id: u64) -> Option<bool> {
        let handle = self.get_body_by_entity(entity_id)?;
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let colliders = rb.colliders();
        if colliders.is_empty() {
            return None;
        }
        Some(colliders.iter().all(|ch| {
            self.collider_set
                .get(*ch)
                .map(|c| c.is_enabled())
                .unwrap_or(false)
        }))
    }

    /// Forma del primer collider de la entidad: (codigo, size, offset).
    /// Codigos: 0 Box (half_extents), 1 Sphere ([radio,0,0]),
    /// 2 Capsule ([half_height, radio, 0]), 3 Mesh/otro.
    pub fn collider_shape(&self, entity_id: u64) -> Option<(i32, [f32; 3], [f32; 3])> {
        let handle = self.get_body_by_entity(entity_id)?;
        let (rapier, _) = self.get_rapier_handle(handle)?;
        let rb = self.rigid_body_set.get(rapier)?;
        let ch = *rb.colliders().first()?;
        let c = self.collider_set.get(ch)?;
        let ct = c.translation();
        let bt = rb.translation();
        let offset = [ct.x - bt.x, ct.y - bt.y, ct.z - bt.z];
        let shape = c.shape();
        if let Some(cub) = shape.as_cuboid() {
            let h = cub.half_extents;
            Some((0, [h.x, h.y, h.z], offset))
        } else if let Some(ball) = shape.as_ball() {
            Some((1, [ball.radius, 0.0, 0.0], offset))
        } else if let Some(cap) = shape.as_capsule() {
            Some((2, [cap.half_height(), cap.radius, 0.0], offset))
        } else {
            Some((3, [0.0, 0.0, 0.0], offset))
        }
    }

    pub fn set_gravity_scale(&mut self, handle: BodyHandle, scale: f32) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.set_gravity_scale(scale, true);
                true
            }
            None => false,
        }
    }

    pub fn get_gravity_scale(&self, handle: BodyHandle) -> Option<f32> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        self.rigid_body_set.get(rapier).map(|rb| rb.gravity_scale())
    }

    pub fn set_ccd_enabled(&mut self, handle: BodyHandle, enabled: bool) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.enable_ccd(enabled);
                true
            }
            None => false,
        }
    }

    pub fn ccd_enabled(&self, handle: BodyHandle) -> Option<bool> {
        let (rapier, _) = self.get_rapier_handle(handle)?;
        self.rigid_body_set.get(rapier).map(|rb| rb.is_ccd_enabled())
    }

    pub fn set_body_type(&mut self, handle: BodyHandle, tipo: BodyType) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let rapier_type = match tipo {
            BodyType::Dynamic => RigidBodyType::Dynamic,
            BodyType::Static => RigidBodyType::Fixed,
            BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) => {
                rb.set_body_type(rapier_type, true);
                true
            }
            None => false,
        }
    }

    pub fn move_position(&mut self, handle: BodyHandle, pos: [f32; 3]) -> bool {
        let Some((rapier, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        match self.rigid_body_set.get_mut(rapier) {
            Some(rb) if rb.body_type() == RigidBodyType::KinematicPositionBased => {
                rb.set_next_kinematic_translation(vector![pos[0], pos[1], pos[2]]);
                true
            }
            _ => false,
        }
    }

    pub fn get_locked_axes(&self, body_handle: BodyHandle) -> Option<u8> {
        if let Some((handle, _)) = self.get_rapier_handle(body_handle) {
            if let Some(body) = self.rigid_body_set.get(handle) {
                let axes = body.locked_axes();
                let mut bits: u8 = 0;
                if axes.contains(rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_X) {
                    bits |= 1;
                }
                if axes.contains(rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_Y) {
                    bits |= 2;
                }
                if axes.contains(rapier3d::dynamics::LockedAxes::TRANSLATION_LOCKED_Z) {
                    bits |= 4;
                }
                if axes.contains(rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_X) {
                    bits |= 8;
                }
                if axes.contains(rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_Y) {
                    bits |= 16;
                }
                if axes.contains(rapier3d::dynamics::LockedAxes::ROTATION_LOCKED_Z) {
                    bits |= 32;
                }
                return Some(bits);
            }
        }
        None
    }

    pub fn remove_rigid_body(&mut self, body_handle: BodyHandle) -> bool {
        if let Some((rapier_handle, entity_id)) = self.body_map.remove(&body_handle) {
            self.handle_lookup.remove(&rapier_handle);
            self.olvidar_slots_colliders(entity_id);
            self.mprops_override.remove(&body_handle);
            // Capas: sin limpieza, un collider nuevo que reutilice el
            // índice raw heredaría override/base del muerto.
            self.rb_include_layers.remove(&body_handle);
            self.rb_exclude_layers.remove(&body_handle);
            if let Some(rb) = self.rigid_body_set.get(rapier_handle) {
                for ch in rb.colliders() {
                    let key = ch.into_raw_parts().0 as u64;
                    self.collider_overrides.remove(&key);
                    self.layer_base_masks.remove(&key);
                }
            }
            self.rigid_body_set.remove(
                rapier_handle,
                &mut self.island_manager,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                true,
            );
            true
        } else {
            false
        }
    }

    /// Returns a bulk list of (entity_id, TransformFfi) for all active
    /// dynamic and kinematic bodies to synchronize back to SceneState.
    /// Kinematic bodies must sync too: in Unity, `Rigidbody.MovePosition`
    /// on a kinematic body moves its Transform (that is how character
    /// controllers built on a kinematic Rigidbody + capsule move).
    /// Syncing only dynamic bodies left such characters frozen at their
    /// authored position while their internal velocity advanced.
    /// Fixed bodies stay out: their pose is authored and syncing would
    /// overwrite script-driven Transform changes every frame.
    pub fn sync_all_transforms(&self) -> Vec<(u64, TransformFfi)> {
        let mut results = Vec::with_capacity(self.body_map.len());
        for (&_body_handle, &(rapier_handle, entity_id)) in &self.body_map {
            if let Some(rb) = self.rigid_body_set.get(rapier_handle) {
                if rb.is_dynamic() || rb.is_kinematic() {
                    let translation = rb.translation();
                    let quat = rb.rotation().quaternion();
                    results.push((
                        entity_id,
                        TransformFfi {
                            position: [translation.x, translation.y, translation.z],
                            rotation: [quat.i, quat.j, quat.k, quat.w],
                            scale: [1.0, 1.0, 1.0],
                        },
                    ));
                }
            }
        }
        results
    }

    /// Posiciones de TODOS los cuerpos, incluidos los estáticos.
    /// Solo para la comprobación de teletransporte escena->cuerpo:
    /// en Unity, mover el Transform de un collider estático actualiza
    /// su pose física en el siguiente paso (docs: "the physics system
    /// detects the change and updates its internal spatial structures
    /// during the next physics step"). Sin los estáticos en esta
    /// lista, mover la raíz de un objeto con colliders estáticos
    /// hijos dejaba los colliders en el sitio viejo y los raycasts
    /// atravesaban el objeto movido. No usar para sincronizar de
    /// vuelta a la escena: eso es `sync_all_transforms`.
    pub fn posiciones_todos_cuerpos(&self) -> Vec<(u64, [f32; 3])> {
        let mut results = Vec::with_capacity(self.body_map.len());
        for (&_body_handle, &(rapier_handle, entity_id)) in &self.body_map {
            if let Some(rb) = self.rigid_body_set.get(rapier_handle) {
                let t = rb.translation();
                results.push((entity_id, [t.x, t.y, t.z]));
            }
        }
        results
    }

    /// Fracción del paso fijo acumulada sin simular, en [0, 1].
    pub fn interpolation_alpha(&self) -> f32 {
        if self.fixed_timestep <= 0.0 {
            return 1.0;
        }
        (self.accumulator / self.fixed_timestep).clamp(0.0, 1.0)
    }

    /// Activa o desactiva la interpolación de render. La clave es la ENTIDAD.
    pub fn set_interpolation(&mut self, entity_id: u64, enabled: bool) {
        if enabled {
            self.interp_bodies.insert(entity_id);
        } else {
            self.interp_bodies.remove(&entity_id);
            self.prev_transforms.remove(&entity_id);
        }
    }

    /// Guarda el transform actual de los cuerpos dinámicos y cinemáticos
    /// interpolados (la interpolación de Unity también aplica a
    /// Rigidbodies cinemáticos movidos con MovePosition).
    /// Reconstruye el mapa entero: las entidades sin cuerpo vivo de esos
    /// tipos pierden su entrada.
    fn capture_prev_transforms(&mut self) {
        self.prev_transforms.clear();
        if self.interp_bodies.is_empty() {
            return;
        }
        for &(rapier_handle, entity_id) in self.body_map.values() {
            if !self.interp_bodies.contains(&entity_id) {
                continue;
            }
            let Some(rb) = self.rigid_body_set.get(rapier_handle) else {
                continue;
            };
            if !rb.is_dynamic() && !rb.is_kinematic() {
                continue;
            }
            let translation = rb.translation();
            let quat = rb.rotation().quaternion();
            self.prev_transforms.insert(
                entity_id,
                TransformFfi {
                    position: [translation.x, translation.y, translation.z],
                    rotation: [quat.i, quat.j, quat.k, quat.w],
                    scale: [1.0, 1.0, 1.0],
                },
            );
        }
    }

    /// Como `sync_all_transforms`, pero mezcla prev→curr con `interpolation_alpha`
    /// en las entidades interpoladas. Saltos de más de 2 m se devuelven sin mezclar.
    pub fn sync_all_transforms_interpolated(&self) -> Vec<(u64, TransformFfi)> {
        use rapier3d::na::{Quaternion, UnitQuaternion};
        const SALTO_MAX: f32 = 2.0;

        let mut results = self.sync_all_transforms();
        if self.prev_transforms.is_empty() {
            return results;
        }
        let alpha = self.interpolation_alpha();
        let to_uq = |r: [f32; 4]| {
            UnitQuaternion::from_quaternion(Quaternion::new(r[3], r[0], r[1], r[2]))
        };

        for (entity_id, curr) in results.iter_mut() {
            if !self.interp_bodies.contains(entity_id) {
                continue;
            }
            let Some(prev) = self.prev_transforms.get(entity_id) else {
                continue;
            };
            let p = prev.position;
            let c = curr.position;
            let d = [c[0] - p[0], c[1] - p[1], c[2] - p[2]];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > SALTO_MAX * SALTO_MAX {
                continue;
            }
            curr.position = [
                p[0] + d[0] * alpha,
                p[1] + d[1] * alpha,
                p[2] + d[2] * alpha,
            ];
            let q0 = to_uq(prev.rotation);
            let q1 = to_uq(curr.rotation);
            // try_slerp: slerp hace panic con cuaterniones casi idénticos.
            let q = q0.try_slerp(&q1, alpha, 1.0e-6).unwrap_or(q1);
            let q = q.quaternion();
            curr.rotation = [q.i, q.j, q.k, q.w];
        }
        results
    }


    /// Registra una rueda sobre el cuerpo de `body_entity` (el
    /// Rigidbody de la propia entidad o de un ancestro, como Unity).
    /// `world_pos` es el centro de la rueda en mundo al registrar.
    pub fn register_wheel(
        &mut self,
        entity: u64,
        body_entity: u64,
        world_pos: [f32; 3],
        data: WheelData,
    ) -> bool {
        let Some(handle) = self.get_body_by_entity(body_entity) else {
            return false;
        };
        let Some((rh, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let Some(rb) = self.rigid_body_set.get(rh) else {
            return false;
        };
        let local = rb
            .position()
            .inverse_transform_point(&point![world_pos[0], world_pos[1], world_pos[2]]);
        self.wheels.retain(|w| w.entity != entity);
        self.wheels.push(WheelState {
            entity,
            body_entity,
            local: [local.x, local.y, local.z],
            data,
            grounded: false,
            compression: 0.0,
            rpm: 0.0,
        });
        true
    }

    pub fn wheel_count(&self) -> usize {
        self.wheels.len()
    }

    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    /// Actualiza motor/freno/dirección de una rueda (runtime C#).
    pub fn set_wheel_drive(
        &mut self,
        entity: u64,
        motor_torque: f32,
        brake_torque: f32,
        steer_angle: f32,
    ) -> bool {
        let Some(w) = self.wheels.iter_mut().find(|w| w.entity == entity) else {
            return false;
        };
        w.data.motor_torque = motor_torque;
        w.data.brake_torque = brake_torque;
        w.data.steer_angle = steer_angle;
        true
    }

    /// Crea el joint de Rapier equivalente a un JointData de Unity
    /// entre el cuerpo de `entity` y el de `connected` (o un cuerpo
    /// fijo en el origen si connected es None: conectado al mundo).
    pub fn register_joint(
        &mut self,
        entity: u64,
        connected: Option<u64>,
        data: &JointData,
    ) -> bool {
        let Some(handle) = self.get_body_by_entity(entity) else {
            return false;
        };
        let Some((rh1, _)) = self.get_rapier_handle(handle) else {
            return false;
        };
        let rh2 = match connected.and_then(|c| self.get_body_by_entity(c)) {
            Some(h2) => match self.get_rapier_handle(h2) {
                Some((rh, _)) => rh,
                None => return false,
            },
            None => {
                // Conectado al mundo: cuerpo fijo sin collider.
                self.rigid_body_set
                    .insert(RigidBodyBuilder::fixed().build())
            }
        };
        if rh1 == rh2 {
            return false;
        }
        let mut locked = JointAxesMask::empty();
        let ejes = [
            (JointAxis::LinX, data.x_motion),
            (JointAxis::LinY, data.y_motion),
            (JointAxis::LinZ, data.z_motion),
            (JointAxis::AngX, data.angular_x_motion),
            (JointAxis::AngY, data.angular_y_motion),
            (JointAxis::AngZ, data.angular_z_motion),
        ];
        match data.kind.as_str() {
            "Fixed" => locked = JointAxesMask::all(),
            "Hinge" => {
                locked = JointAxesMask::all()
                    & !JointAxesMask::from(JointAxis::AngX);
            }
            "Spring" => {
                locked = JointAxesMask::ANG_AXES;
            }
            _ => {
                for (eje, movimiento) in ejes {
                    if movimiento == 0 {
                        locked |= JointAxesMask::from(eje);
                    }
                }
            }
        }
        // autoConfigureConnectedAnchor de Unity: el ancla conectada
        // nace coincidiendo con el anchor en mundo (el serializado
        // se ignora). Con cuerpo conectado va en su espacio local;
        // contra el mundo, en coordenadas de mundo.
        let connected_anchor = if data.auto_configure_connected_anchor {
            let Some(rb1) = self.rigid_body_set.get(rh1) else { return false; };
            let anchor_mundo = rb1.position()
                * point![data.anchor[0], data.anchor[1], data.anchor[2]];
            match self.rigid_body_set.get(rh2) {
                Some(rb2) if connected.is_some() => {
                    let local = rb2.position().inverse() * anchor_mundo;
                    [local.x, local.y, local.z]
                }
                _ => [anchor_mundo.x, anchor_mundo.y, anchor_mundo.z],
            }
        } else {
            data.connected_anchor
        };
        let mut builder = GenericJointBuilder::new(locked)
            .local_anchor1(point![data.anchor[0], data.anchor[1], data.anchor[2]])
            .local_anchor2(point![
                connected_anchor[0],
                connected_anchor[1],
                connected_anchor[2]
            ])
            .contacts_enabled(data.enable_collision);
        // Límites (movimiento Limited de Unity = 1).
        let limite = |builder: GenericJointBuilder, eje: JointAxis, lim: [f32; 3]| {
            if lim[0] > 0.0 {
                builder.limits(eje, [-lim[0].to_radians(), lim[0].to_radians()])
            } else {
                builder
            }
        };
        if data.angular_x_motion == 1 || data.kind == "Character" {
            builder = limite(builder, JointAxis::AngX, data.angular_x_limit);
        }
        if data.angular_y_motion == 1 || data.kind == "Character" {
            builder = limite(builder, JointAxis::AngY, data.angular_y_limit);
        }
        if data.angular_z_motion == 1 || data.kind == "Character" {
            builder = limite(builder, JointAxis::AngZ, data.angular_z_limit);
        }
        if data.kind == "Hinge" && data.use_limits {
            builder = builder.limits(
                JointAxis::AngX,
                [data.limits[0].to_radians(), data.limits[1].to_radians()],
            );
        }
        // Drives de posición (muelle/amortiguador de Unity) como
        // motores de posición de Rapier por eje.
        let drive = |builder: GenericJointBuilder, eje: JointAxis, d: [f32; 3], objetivo: f32| {
            if d[0] > 0.0 || d[1] > 0.0 {
                // Unity JointDrive: positionSpring/positionDamper son
                // FUERZA (N/m, N·s/m), no aceleración. El modelo por
                // defecto de Rapier (AccelerationBased) multiplica la
                // rigidez sin dividir por la masa: un spring de 10000
                // con 2,87 m de estiramiento lanzaba el cuerpo a
                // 1117 m/s en un substep y el siguiente step no volvía
                // (AABB predicha de 116 m, broadphase/CCD explosivos).
                let b = builder
                    .motor_position(eje, objetivo, d[0], d[1])
                    .motor_model(eje, MotorModel::ForceBased);
                if d[2] > 0.0 && d[2].is_finite() {
                    b.motor_max_force(eje, d[2])
                } else {
                    b
                }
            } else {
                builder
            }
        };
        builder = drive(builder, JointAxis::LinX, data.x_drive, data.target_position[0]);
        builder = drive(builder, JointAxis::LinY, data.y_drive, data.target_position[1]);
        builder = drive(builder, JointAxis::LinZ, data.z_drive, data.target_position[2]);
        builder = drive(builder, JointAxis::AngX, data.angular_x_drive, 0.0);
        builder = drive(builder, JointAxis::AngY, data.angular_yz_drive, 0.0);
        builder = drive(builder, JointAxis::AngZ, data.angular_yz_drive, 0.0);
        if data.kind == "Hinge" && data.use_motor {
            builder = builder.motor_velocity(
                JointAxis::AngX,
                data.motor_target_velocity.to_radians(),
                1.0,
            );
            if data.motor_force > 0.0 {
                builder = builder.motor_max_force(JointAxis::AngX, data.motor_force);
            }
        }
        if data.kind == "Spring" && data.spring > 0.0 {
            // Muelle lineal sobre la distancia entre anclas: motor de
            // posición en los 3 ejes con el spring/damper de Unity.
            for eje in [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ] {
                builder = builder
                    .motor_position(eje, 0.0, data.spring, data.damper)
                    .motor_model(eje, MotorModel::ForceBased);
            }
        }
        let joint = builder.build();
        let h = self.impulse_joint_set.insert(rh1, rh2, joint, true);
        self.joints.push((entity, h));
        true
    }

    /// Fuerzas de suspensión/tracción de las ruedas (raycast estilo
    /// Unity WheelCollider), antes de cada substep.
    fn apply_wheels(&mut self, dt: f32) {
        if self.wheels.is_empty() {
            return;
        }
        // Primero raycasts (necesitan &mut self), luego fuerzas.
        struct Golpe {
            idx: usize,
            distancia: f32,
            normal: [f32; 3],
            centro: [f32; 3],
            arriba: [f32; 3],
            adelante: [f32; 3],
            derecha: [f32; 3],
        }
        let mut golpes: Vec<Option<Golpe>> = Vec::with_capacity(self.wheels.len());
        for idx in 0..self.wheels.len() {
            let (body_entity, local, data) = {
                let w = &self.wheels[idx];
                (w.body_entity, w.local, w.data.clone())
            };
            self.wheels[idx].grounded = false;
            self.wheels[idx].compression = 0.0;
            if !data.enabled {
                golpes.push(None);
                continue;
            }
            let Some(handle) = self.get_body_by_entity(body_entity) else {
                golpes.push(None);
                continue;
            };
            let Some((rh, _)) = self.get_rapier_handle(handle) else {
                golpes.push(None);
                continue;
            };
            let Some(rb) = self.rigid_body_set.get(rh) else {
                golpes.push(None);
                continue;
            };
            let centro_local = point![
                local[0] + data.center[0],
                local[1] + data.center[1],
                local[2] + data.center[2]
            ];
            let centro = rb.position().transform_point(&centro_local);
            let rot = rb.position().rotation;
            let arriba = rot * vector![0.0, 1.0, 0.0];
            let dir = -arriba;
            let max_dist = data.suspension_distance + data.radius;
            let hit = self.cast_ray(
                [centro.x, centro.y, centro.z],
                [dir.x, dir.y, dir.z],
                max_dist,
                body_entity,
            );
            match hit {
                Some(h) => {
                    let steer = data.steer_angle.to_radians();
                    let adelante_local = vector![steer.sin(), 0.0, steer.cos()];
                    let derecha_local = vector![steer.cos(), 0.0, -steer.sin()];
                    let adelante = rot * adelante_local;
                    let derecha = rot * derecha_local;
                    golpes.push(Some(Golpe {
                        idx,
                        distancia: h.distance,
                        normal: h.normal,
                        centro: [centro.x, centro.y, centro.z],
                        arriba: [arriba.x, arriba.y, arriba.z],
                        adelante: [adelante.x, adelante.y, adelante.z],
                        derecha: [derecha.x, derecha.y, derecha.z],
                    }));
                }
                None => golpes.push(None),
            }
        }
        for golpe in golpes.into_iter() {
            let Some(g) = golpe else {
                continue;
            };
            let w = &mut self.wheels[g.idx];
            let data = w.data.clone();
            let body_entity = w.body_entity;
            let recorrido = data.suspension_distance.max(1e-4);
            let compresion_m = (recorrido + data.radius - g.distancia).clamp(0.0, recorrido);
            w.grounded = true;
            w.compression = compresion_m / recorrido;
            let Some(handle) = self.get_body_by_entity(body_entity) else {
                continue;
            };
            let Some((rh, _)) = self.get_rapier_handle(handle) else {
                continue;
            };
            let Some(rb) = self.rigid_body_set.get_mut(rh) else {
                continue;
            };
            let punto = point![g.centro[0], g.centro[1], g.centro[2]];
            let vel = rb.velocity_at_point(&punto);
            let arriba = vector![g.arriba[0], g.arriba[1], g.arriba[2]];
            let adelante = vector![g.adelante[0], g.adelante[1], g.adelante[2]];
            let derecha = vector![g.derecha[0], g.derecha[1], g.derecha[2]];
            let normal = vector![g.normal[0], g.normal[1], g.normal[2]];
            // Suspensión: muelle sobre la compresión respecto a la
            // posición objetivo + amortiguador sobre la velocidad
            // vertical del punto.
            let objetivo = recorrido * (1.0 - data.suspension_target_position.clamp(0.0, 1.0));
            let vel_arriba = vel.dot(&arriba);
            let fuerza_suspension = (data.suspension_spring * (compresion_m - objetivo)
                - data.suspension_damper * vel_arriba)
                .max(0.0);
            let mut fuerza = arriba * fuerza_suspension;
            // Tracción/freno longitudinal y fricción lateral, con
            // tope de la curva de fricción de Unity (valor extremo ×
            // carga normal × rigidez).
            let vel_adelante = vel.dot(&adelante);
            let vel_derecha = vel.dot(&derecha);
            self.wheels[g.idx].rpm =
                if data.radius > 1e-4 { vel_adelante / data.radius * 60.0 / std::f32::consts::TAU } else { 0.0 };
            let tope_long = fuerza_suspension
                * data.forward_friction[1].max(0.0)
                * data.forward_friction[4].max(0.0);
            let mut fuerza_long = if data.radius > 1e-4 {
                data.motor_torque / data.radius
            } else {
                0.0
            };
            if data.brake_torque > 0.0 && data.radius > 1e-4 {
                let freno = data.brake_torque / data.radius;
                fuerza_long -= vel_adelante.signum() * freno.min(vel_adelante.abs() * rb.mass().max(1.0) * 60.0);
            }
            fuerza += adelante * fuerza_long.clamp(-tope_long, tope_long);
            let tope_lat = fuerza_suspension
                * data.sideways_friction[1].max(0.0)
                * data.sideways_friction[4].max(0.0);
            let fuerza_lat =
                (-vel_derecha * rb.mass().max(1.0) * 10.0).clamp(-tope_lat, tope_lat);
            fuerza += derecha * fuerza_lat;
            let _ = normal;
            // Impulso, no fuerza: Rapier no resetea fuerzas por
            // paso y se acumularían sin fin.
            rb.apply_impulse_at_point(fuerza * dt, punto, true);
        }
        // Ruedas sin golpe en este substep: no grounded. Se
        // recalcula desde los golpes aplicados arriba no es
        // posible (ya consumidos); el grounded se refresca en
        // cada apply_wheels poniendo a false las que no golpean
        // en la fase de raycast.
    }

    pub fn body_count(&self) -> usize {
        self.rigid_body_set.len()
    }

    pub fn collider_count(&self) -> usize {
        self.collider_set.len()
    }

    /// Finds an existing rigid body handle by entity ID if registered.
    pub fn get_body_by_entity(&self, entity_id: u64) -> Option<BodyHandle> {
        self.body_map.iter().find(|(_, &(_, eid))| eid == entity_id).map(|(&h, _)| h)
    }

    /// Returns the internal Rapier handle and entity_id for a BodyHandle.
    pub fn get_rapier_handle(&self, body_handle: BodyHandle) -> Option<(RigidBodyHandle, u64)> {
        self.body_map.get(&body_handle).copied()
    }

    /// Diagnóstico/tests: (fricción, restitución) con los que cada
    /// collider de Rapier del cuerpo quedó registrado, en el orden
    /// de `RigidBody::colliders`. Es la lectura que usan los tests
    /// dorados del bloque de Physics Material. Ojo: son los
    /// coeficientes por collider; lo que el solver aplica por par de
    /// contacto pasa además por la regla de combinación.
    pub fn collider_friction_restitution(&self, body_handle: BodyHandle) -> Vec<(f32, f32)> {
        let Some((rapier_handle, _)) = self.get_rapier_handle(body_handle) else {
            return Vec::new();
        };
        let Some(rb) = self.rigid_body_set.get(rapier_handle) else {
            return Vec::new();
        };
        rb.colliders()
            .iter()
            .filter_map(|&ch| self.collider_set.get(ch))
            .map(|c| (c.friction(), c.restitution()))
            .collect()
    }

    /// Diagnóstico/tests: las reglas de combinación de cada collider de
    /// Rapier del cuerpo, en el orden de `RigidBody::colliders`.
    /// Hermana de `collider_friction_restitution`: los tests de C6 la usan
    /// para probar que `set_shared` aplica los combines en vivo, no solo
    /// fricción/restitución.
    pub fn collider_combine_rules(
        &self,
        body_handle: BodyHandle,
    ) -> Vec<(CoefficientCombineRule, CoefficientCombineRule)> {
        let Some((rapier_handle, _)) = self.get_rapier_handle(body_handle) else {
            return Vec::new();
        };
        let Some(rb) = self.rigid_body_set.get(rapier_handle) else {
            return Vec::new();
        };
        rb.colliders()
            .iter()
            .filter_map(|&ch| self.collider_set.get(ch))
            .map(|c| (c.friction_combine_rule(), c.restitution_combine_rule()))
            .collect()
    }

    /// Diagnóstico/tests: el tipo de forma de cada collider de
    /// Rapier del cuerpo ("cuboid", "convex", "trimesh", "ball",
    /// "capsule", "otro"), en el orden de `RigidBody::colliders`.
    /// Los tests dorados lo usan para probar que la ruta ejercida
    /// creó la forma esperada y no cayó a un collider de respaldo.
    pub fn collider_shape_kinds(&self, body_handle: BodyHandle) -> Vec<&'static str> {
        let Some((rapier_handle, _)) = self.get_rapier_handle(body_handle) else {
            return Vec::new();
        };
        let Some(rb) = self.rigid_body_set.get(rapier_handle) else {
            return Vec::new();
        };
        rb.colliders()
            .iter()
            .filter_map(|&ch| self.collider_set.get(ch))
            .map(|c| {
                let shape = c.shape();
                if shape.as_cuboid().is_some() {
                    "cuboid"
                } else if shape.as_convex_polyhedron().is_some() {
                    "convex"
                } else if shape.as_trimesh().is_some() {
                    "trimesh"
                } else if shape.as_ball().is_some() {
                    "ball"
                } else if shape.as_capsule().is_some() {
                    "capsule"
                } else {
                    "otro"
                }
            })
            .collect()
    }

    /// Diagnóstico/tests: masa del cuerpo según `RigidBody::mass()`
    /// de Rapier. Rapier la recalcula de forma diferida: hay que dar
    /// un `step` antes de leerla tras crear o modificar el cuerpo.
    /// En cuerpos estáticos o cinemáticos devuelve la masa local
    /// calculada por densidad, no la efectiva (infinita).
    pub fn body_mass(&self, body_handle: BodyHandle) -> Option<f32> {
        let (rapier_handle, _) = self.get_rapier_handle(body_handle)?;
        self.rigid_body_set.get(rapier_handle).map(|rb| rb.mass())
    }


    /// Actualiza la QueryPipeline solo si el mundo cambió desde la
    /// última consulta (huella step/conteos o dirty explícito por
    /// teleport/alta/baja). Antes cada consulta reconstruía el QBVH.
    pub fn ensure_query_pipeline(&mut self) {
        let huella = (self.step_count, self.collider_set.len(), self.rigid_body_set.len());
        if self.query_dirty || self.query_huella != Some(huella) {
            self.query_pipeline.update(&self.collider_set);
            self.query_huella = Some(huella);
            self.query_dirty = false;
        }
    }

    pub fn mark_query_dirty(&mut self) { self.query_dirty = true; }

    fn filtro_consulta<'a, F>(
        mask: u32,
        opts: QueryOptions,
        pred: &'a F,
    ) -> QueryFilter<'a>
    where
        F: Fn(rapier3d::geometry::ColliderHandle, &Collider) -> bool,
    {
        let f = QueryFilter::default()
            .groups(InteractionGroups::new(
                Group::all(),
                Group::from_bits_truncate(mask),
            ))
            .predicate(pred);
        if opts.hit_triggers { f } else { f.exclude_sensors() }
    }

    /// Baricéntricas + índice de triángulo si el collider es TriMesh
    /// y la feature es una cara; (-1, cero) en caso contrario.
    fn datos_triangulo(
        &self,
        handle: rapier3d::geometry::ColliderHandle,
        feature: rapier3d::geometry::FeatureId,
        point: [f32; 3],
    ) -> ([f32; 3], i32) {
        use rapier3d::geometry::FeatureId;
        let FeatureId::Face(idx) = feature else { return ([0.0; 3], -1) };
        let Some(collider) = self.collider_set.get(handle) else { return ([0.0; 3], -1) };
        let Some(mesh) = collider.shape().as_trimesh() else { return ([0.0; 3], -1) };
        // Parry codifica la backface como Face(indice + n_triangulos).
        let idx = (idx as usize) % mesh.indices().len().max(1);
        let Some(tri) = mesh.indices().get(idx) else { return ([0.0; 3], -1) };
        let pos = collider.position();
        let v: Vec<[f32; 3]> = tri.iter().map(|&i| {
            let p = pos.transform_point(&mesh.vertices()[i as usize]);
            [p.x, p.y, p.z]
        }).collect();
        let (a, b, c) = (v[0], v[1], v[2]);
        let sub = |x: [f32;3], y: [f32;3]| [x[0]-y[0], x[1]-y[1], x[2]-y[2]];
        let dot = |x: [f32;3], y: [f32;3]| x[0]*y[0]+x[1]*y[1]+x[2]*y[2];
        let (v0, v1, v2) = (sub(b, a), sub(c, a), sub(point, a));
        let (d00, d01, d11) = (dot(v0,v0), dot(v0,v1), dot(v1,v1));
        let (d20, d21) = (dot(v2,v0), dot(v2,v1));
        let denom = d00 * d11 - d01 * d01;
        if denom.abs() < 1e-12 { return ([0.0; 3], idx as i32); }
        let vb = (d11 * d20 - d01 * d21) / denom;
        let vc = (d00 * d21 - d01 * d20) / denom;
        ([1.0 - vb - vc, vb, vc], idx as i32)
    }

    /// Lanza un rayo contra los colliders del mundo y devuelve el primer
    /// impacto (entidad, punto, normal y distancia). La QueryPipeline se
    /// actualiza en cada llamada: el mundo se reconstruye al cambiar de
    /// escena y los scripts crean/destruyen cuerpos en runtime, así que una
    /// pipeline cacheada quedaría obsoleta; el coste es asumible para los
    /// pocos raycasts por frame que hace el gameplay (suelo, espada).
    /// `exclude_entity` (0 = ninguna) ignora los colliders de esa entidad.
    pub fn cast_ray_masked(&mut self, origin: [f32; 3], dir: [f32; 3], max_dist: f32, mask: u32, exclude_entity: u64) -> Option<RayHit> {
        self.cast_ray_masked_opts(origin, dir, max_dist, mask, exclude_entity, QueryOptions::default())
    }

    pub fn cast_ray_masked_opts(
        &mut self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Option<RayHit> {
        if !origin.iter().chain(dir.iter()).all(|v| v.is_finite())
            || !max_dist.is_finite()
            || max_dist <= 0.0
        {
            return None;
        }
        let dir_v = vector![dir[0], dir[1], dir[2]];
        let len = dir_v.magnitude();
        if !len.is_finite() || len < 1e-8 {
            return None;
        }
        let ray = Ray::new(point![origin[0], origin[1], origin[2]], dir_v / len);
        self.ensure_query_pipeline();
        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        // Ojo: el handle aquí es el de Rapier, no el alias propio del crate.
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);
        // Semántica Unity: un rayo cuyo origen está dentro de un
        // collider no lo detecta (Rapier solid=true lo da en t=0: se
        // descarta) y las backfaces de malla solo cuentan con
        // queriesHitBackfaces (normal a favor del rayo). Por eso se
        // recorren las intersecciones y se elige la válida más
        // cercana, en vez del primer impacto crudo de Rapier.
        let dir_n = ray.dir;
        let mut mejor: Option<RayHit> = None;
        let mut mejor_feature = rapier3d::geometry::FeatureId::Unknown;
        let mut mejor_handle = None;
        self.query_pipeline.intersections_with_ray(
            &self.rigid_body_set,
            &self.collider_set,
            &ray,
            max_dist,
            true,
            filter,
            |handle, intersection| {
                if intersection.time_of_impact <= 0.0 {
                    return true;
                }
                if !opts.hit_backfaces
                    && intersection.normal.dot(&dir_n) > 0.0
                    && self.collider_set.get(handle)
                        .map(|c| c.shape().as_trimesh().is_some())
                        .unwrap_or(false)
                {
                    return true;
                }
                if mejor.as_ref().map(|m| intersection.time_of_impact < m.distance).unwrap_or(true) {
                    if let Some(entity_id) = self.entity_of_collider(handle) {
                        let point = ray.point_at(intersection.time_of_impact);
                        mejor = Some(RayHit {
                            entity_id,
                            point: [point.x, point.y, point.z],
                            normal: [intersection.normal.x, intersection.normal.y, intersection.normal.z],
                            distance: intersection.time_of_impact,
                            barycentric: [0.0; 3],
                            triangle_index: -1,
                        });
                        mejor_feature = intersection.feature;
                        mejor_handle = Some(handle);
                    }
                }
                true
            },
        );
        if let (Some(hit), Some(handle)) = (&mut mejor, mejor_handle) {
            let (bary, tri) = self.datos_triangulo(handle, mejor_feature, hit.point);
            hit.barycentric = bary;
            hit.triangle_index = tri;
        }
        mejor
    }

    /// Lanza un rayo contra los colliders del mundo y devuelve el primer
    /// impacto (entidad, punto, normal y distancia). La QueryPipeline se
    /// actualiza en cada llamada: el mundo se reconstruye al cambiar de
    /// escena y los scripts crean/destruyen cuerpos en runtime, así que una
    /// pipeline cacheada quedaría obsoleta; el coste es asumible para los
    /// pocos raycasts por frame que hace el gameplay (suelo, espada).
    /// `exclude_entity` (0 = ninguna) ignora los colliders de esa entidad.
    /// Sin máscara: delega en `cast_ray_masked` con todas las capas.
    pub fn cast_ray(
        &mut self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
        exclude_entity: u64,
    ) -> Option<RayHit> {
        self.cast_ray_masked(origin, dir, max_dist, u32::MAX, exclude_entity)
    }

    /// pertenezca a esa entidad.
    pub fn cast_sphere(
        &mut self,
        origin: [f32; 3],
        radius: f32,
        dir: [f32; 3],
        max_dist: f32,
        mask: u32,
        exclude_entity: u64,
    ) -> Option<ShapeHit> {
        if !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
            || !radius.is_finite()
            || radius <= 0.0
            || !max_dist.is_finite()
            || max_dist <= 0.0
        {
            return None;
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return None;
        }
        let dir_vec = dir_vec.normalize();

        self.ensure_query_pipeline();

        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, QueryOptions::default(), &pred);

        let shape_pos = Isometry::translation(origin[0], origin[1], origin[2]);
        let ball = Ball::new(radius);
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);

        self.query_pipeline
            .cast_shape(
                &self.rigid_body_set,
                &self.collider_set,
                &shape_pos,
                &dir_vec,
                &ball,
                options,
                filter,
            )
            .and_then(|(handle, hit)| {
                self.entity_of_collider(handle).map(|entity_id| ShapeHit {
                    entity_id,
                    point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                    normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                    distance: hit.time_of_impact,
                    barycentric: [0.0; 3],
                    triangle_index: -1,
                })
            })
    }

    /// pertenezca a esa entidad.
    pub fn cast_capsule(
        &mut self,
        barrido: BarridoCapsula,
        mask: u32,
        exclude_entity: u64,
    ) -> Option<ShapeHit> {
        let BarridoCapsula { origin, half_height, radius, dir, max_dist } = barrido;
        if !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
            || !radius.is_finite()
            || radius <= 0.0
            || !half_height.is_finite()
            || half_height < 0.0
            || !max_dist.is_finite()
            || max_dist <= 0.0
        {
            return None;
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return None;
        }
        let dir_vec = dir_vec.normalize();

        self.ensure_query_pipeline();

        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, QueryOptions::default(), &pred);

        let shape_pos = Isometry::translation(origin[0], origin[1], origin[2]);
        let capsule = Capsule::new_y(half_height, radius);
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);

        self.query_pipeline
            .cast_shape(
                &self.rigid_body_set,
                &self.collider_set,
                &shape_pos,
                &dir_vec,
                &capsule,
                options,
                filter,
            )
            .and_then(|(handle, hit)| {
                self.entity_of_collider(handle).map(|entity_id| ShapeHit {
                    entity_id,
                    point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                    normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                    distance: hit.time_of_impact,
                    barycentric: [0.0; 3],
                    triangle_index: -1,
                })
            })
    }

    /// cuerpo rígido padre pertenezca a esa entidad.
    pub fn overlap_sphere(&mut self, center: [f32; 3], radius: f32, mask: u32, exclude_entity: u64) -> Vec<u64> {
        self.overlap_sphere_opts(center, radius, mask, exclude_entity, QueryOptions::default())
    }

    pub fn overlap_sphere_opts(
        &mut self,
        center: [f32; 3],
        radius: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Vec<u64> {
        if !center.iter().all(|v| v.is_finite()) || !radius.is_finite() || radius <= 0.0 {
            return Vec::new();
        }

        self.ensure_query_pipeline();

        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);

        let shape_pos = Isometry::translation(center[0], center[1], center[2]);
        let ball = Ball::new(radius);

        let mut entities = Vec::new();
        self.query_pipeline.intersections_with_shape(
            &self.rigid_body_set,
            &self.collider_set,
            &shape_pos,
            &ball,
            filter,
            |handle| {
                if let Some(entity_id) = self.entity_of_collider(handle) {
                    entities.push(entity_id);
                }
                true
            },
        );

        entities.sort_unstable();
        entities.dedup();
        entities
    }

    /// cuerpo rígido padre pertenezca a esa entidad.
    pub fn overlap_box(
        &mut self,
        center: [f32; 3],
        half_extents: [f32; 3],
        mask: u32,
        exclude_entity: u64,
    ) -> Vec<u64> {
        if !center.iter().all(|v| v.is_finite())
            || !half_extents.iter().all(|v| v.is_finite() && *v > 0.0)
        {
            return Vec::new();
        }

        self.ensure_query_pipeline();

        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, QueryOptions::default(), &pred);

        let shape_pos = Isometry::translation(center[0], center[1], center[2]);
        let cuboid = Cuboid::new(Vector::new(
            half_extents[0],
            half_extents[1],
            half_extents[2],
        ));

        let mut entities = Vec::new();
        self.query_pipeline.intersections_with_shape(
            &self.rigid_body_set,
            &self.collider_set,
            &shape_pos,
            &cuboid,
            filter,
            |handle| {
                if let Some(entity_id) = self.entity_of_collider(handle) {
                    entities.push(entity_id);
                }
                true
            },
        );

        entities.sort_unstable();
        entities.dedup();
        entities
    }

    /// Como `overlap_box`, pero la caja va ROTADA por el cuaternión
    /// dado (fachada F-Dungeon: `Physics.OverlapBox` de Unity acepta
    /// orientación). Con identidad equivale a `overlap_box`.
    pub fn overlap_box_rot(&mut self, center: [f32; 3], half_extents: [f32; 3], rotation_quat: [f32; 4], mask: u32, exclude_entity: u64) -> Vec<u64> {
        self.overlap_box_rot_opts(center, half_extents, rotation_quat, mask, exclude_entity, QueryOptions::default())
    }

    pub fn overlap_box_rot_opts(
        &mut self,
        center: [f32; 3],
        half_extents: [f32; 3],
        rotation_quat: [f32; 4],
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Vec<u64> {
        use rapier3d::na::{Quaternion, Translation3};

        if !center.iter().all(|v| v.is_finite())
            || !half_extents.iter().all(|v| v.is_finite() && *v > 0.0)
            || !rotation_quat.iter().all(|v| v.is_finite())
        {
            return Vec::new();
        }

        self.ensure_query_pipeline();

        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);

        let rot = UnitQuaternion::from_quaternion(Quaternion::new(
            rotation_quat[3],
            rotation_quat[0],
            rotation_quat[1],
            rotation_quat[2],
        ));
        let shape_pos = Isometry::from_parts(
            Translation3::new(center[0], center[1], center[2]),
            rot,
        );
        let cuboid = Cuboid::new(Vector::new(
            half_extents[0],
            half_extents[1],
            half_extents[2],
        ));

        let mut entities = Vec::new();
        self.query_pipeline.intersections_with_shape(
            &self.rigid_body_set,
            &self.collider_set,
            &shape_pos,
            &cuboid,
            filter,
            |handle| {
                if let Some(entity_id) = self.entity_of_collider(handle) {
                    entities.push(entity_id);
                }
                true
            },
        );

        entities.sort_unstable();
        entities.dedup();
        entities
    }

    /// Como `cast_ray_masked`, pero devuelve TODOS los impactos del
    /// rayo (RaycastAll/RaycastNonAlloc de Unity), ordenados por
    /// distancia ascendente. Un impacto por collider: una entidad con
    /// dos colliders en el camino aparece dos veces, como en Unity.
    pub fn cast_ray_all(&mut self, origin: [f32; 3], dir: [f32; 3], max_dist: f32, mask: u32, exclude_entity: u64) -> Vec<RayHit> {
        self.cast_ray_all_opts(origin, dir, max_dist, mask, exclude_entity, QueryOptions::default())
    }

    pub fn cast_ray_all_opts(
        &mut self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Vec<RayHit> {
        if !origin.iter().chain(dir.iter()).all(|v| v.is_finite())
            || !max_dist.is_finite()
            || max_dist <= 0.0
        {
            return Vec::new();
        }
        let dir_v = vector![dir[0], dir[1], dir[2]];
        let len = dir_v.magnitude();
        if !len.is_finite() || len < 1e-8 {
            return Vec::new();
        }
        let ray = Ray::new(point![origin[0], origin[1], origin[2]], dir_v / len);
        self.ensure_query_pipeline();
        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);
        let mut hits: Vec<RayHit> = Vec::new();
        self.query_pipeline.intersections_with_ray(
            &self.rigid_body_set,
            &self.collider_set,
            &ray,
            max_dist,
            true,
            filter,
            |handle, intersection| {
                if intersection.time_of_impact <= 0.0 {
                    return true;
                }
                if !opts.hit_backfaces
                    && intersection.normal.dot(&ray.dir) > 0.0
                    && self.collider_set.get(handle)
                        .map(|c| c.shape().as_trimesh().is_some())
                        .unwrap_or(false)
                {
                    return true;
                }
                if let Some(entity_id) = self.entity_of_collider(handle) {
                    let point = ray.point_at(intersection.time_of_impact);
                    let (barycentric, triangle_index) =
                        self.datos_triangulo(handle, intersection.feature, [point.x, point.y, point.z]);
                    hits.push(RayHit {
                        entity_id,
                        point: [point.x, point.y, point.z],
                        normal: [
                            intersection.normal.x,
                            intersection.normal.y,
                            intersection.normal.z,
                        ],
                        distance: intersection.time_of_impact,
                        barycentric,
                        triangle_index,
                    });
                }
                true
            },
        );
        hits.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits
    }

    /// Prepara la forma de un barrido (pose + shape de Rapier) o None
    /// si los parámetros no son válidos.
    fn preparar_forma(
        forma: &FormaBarrido,
    ) -> Option<(Isometry<f32>, Box<dyn rapier3d::geometry::Shape>)> {
        use rapier3d::na::{Quaternion, Translation3};
        match *forma {
            FormaBarrido::Esfera { centro, radio } => {
                if !centro.iter().all(|v| v.is_finite()) || !radio.is_finite() || radio <= 0.0 {
                    return None;
                }
                Some((
                    Isometry::translation(centro[0], centro[1], centro[2]),
                    Box::new(Ball::new(radio)),
                ))
            }
            FormaBarrido::Capsula { p0, p1, radio } => {
                if !p0.iter().chain(p1.iter()).all(|v| v.is_finite())
                    || !radio.is_finite()
                    || radio <= 0.0
                {
                    return None;
                }
                Some((
                    Isometry::identity(),
                    Box::new(Capsule::new(
                        point![p0[0], p0[1], p0[2]],
                        point![p1[0], p1[1], p1[2]],
                        radio,
                    )),
                ))
            }
            FormaBarrido::Caja {
                centro,
                mitades,
                rotacion,
            } => {
                if !centro.iter().all(|v| v.is_finite())
                    || !mitades.iter().all(|v| v.is_finite() && *v > 0.0)
                    || !rotacion.iter().all(|v| v.is_finite())
                {
                    return None;
                }
                let norma2 = rotacion.iter().map(|v| v * v).sum::<f32>();
                let rot = if norma2 >= 1e-12 {
                    UnitQuaternion::from_quaternion(Quaternion::new(
                        rotacion[3], rotacion[0], rotacion[1], rotacion[2],
                    ))
                } else {
                    UnitQuaternion::identity()
                };
                Some((
                    Isometry::from_parts(
                        Translation3::new(centro[0], centro[1], centro[2]),
                        rot,
                    ),
                    Box::new(Cuboid::new(Vector::new(mitades[0], mitades[1], mitades[2]))),
                ))
            }
        }
    }

    /// Barrido de forma genérico (SphereCast/CapsuleCast/BoxCast de
    /// Unity): primer impacto de la forma moviéndose en `dir`.
    pub fn cast_forma(&mut self, forma: &FormaBarrido, dir: [f32; 3], max_dist: f32, mask: u32, exclude_entity: u64) -> Option<ShapeHit> {
        self.cast_forma_opts(forma, dir, max_dist, mask, exclude_entity, QueryOptions::default())
    }

    pub fn cast_forma_opts(
        &mut self,
        forma: &FormaBarrido,
        dir: [f32; 3],
        max_dist: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Option<ShapeHit> {
        let (pose, shape) = Self::preparar_forma(forma)?;
        if !dir.iter().all(|v| v.is_finite()) || !max_dist.is_finite() || max_dist <= 0.0 {
            return None;
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return None;
        }
        let dir_vec = dir_vec.normalize();
        self.ensure_query_pipeline();
        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);
        self.query_pipeline
            .cast_shape(
                &self.rigid_body_set,
                &self.collider_set,
                &pose,
                &dir_vec,
                &*shape,
                options,
                filter,
            )
            .and_then(|(handle, hit)| {
                self.entity_of_collider(handle).map(|entity_id| ShapeHit {
                    entity_id,
                    point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                    normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                    distance: hit.time_of_impact,
                    barycentric: [0.0; 3],
                    triangle_index: -1,
                })
            })
    }

    /// Como `cast_forma`, pero TODOS los impactos (…CastAll/…CastNonAlloc
    /// de Unity), ordenados por distancia. `cast_shape` devuelve solo
    /// el primero, así que se itera excluyendo los colliders ya
    /// golpeados (tope 1024 impactos).
    pub fn cast_forma_todas(&mut self, forma: &FormaBarrido, dir: [f32; 3], max_dist: f32, mask: u32, exclude_entity: u64) -> Vec<ShapeHit> {
        self.cast_forma_todas_opts(forma, dir, max_dist, mask, exclude_entity, QueryOptions::default())
    }

    pub fn cast_forma_todas_opts(
        &mut self,
        forma: &FormaBarrido,
        dir: [f32; 3],
        max_dist: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Vec<ShapeHit> {
        let Some((pose, shape)) = Self::preparar_forma(forma) else {
            return Vec::new();
        };
        if !dir.iter().all(|v| v.is_finite()) || !max_dist.is_finite() || max_dist <= 0.0 {
            return Vec::new();
        }
        let dir_vec = Vector::new(dir[0], dir[1], dir[2]);
        if dir_vec.norm_squared() < f32::EPSILON {
            return Vec::new();
        }
        let dir_vec = dir_vec.normalize();
        self.ensure_query_pipeline();
        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let options = ShapeCastOptions::with_max_time_of_impact(max_dist);
        let mut resultado: Vec<ShapeHit> = Vec::new();
        let mut excluidos: std::collections::HashSet<rapier3d::geometry::ColliderHandle> =
            std::collections::HashSet::new();
        for _ in 0..1024 {
            let pred = |handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
                collider.is_enabled()
                    && !excluidos.contains(&handle)
                    && match (excluded_rb, collider.parent()) {
                        (Some(ex), Some(parent)) => parent != ex,
                        _ => true,
                    }
            };
            let filter = Self::filtro_consulta(mask, opts, &pred);
            let Some((handle, hit)) = self.query_pipeline.cast_shape(
                &self.rigid_body_set,
                &self.collider_set,
                &pose,
                &dir_vec,
                &*shape,
                options,
                filter,
            ) else {
                break;
            };
            excluidos.insert(handle);
            if let Some(entity_id) = self.entity_of_collider(handle) {
                resultado.push(ShapeHit {
                    entity_id,
                    point: [hit.witness1.x, hit.witness1.y, hit.witness1.z],
                    normal: [hit.normal1.x, hit.normal1.y, hit.normal1.z],
                    distance: hit.time_of_impact,
                barycentric: [0.0; 3],
                triangle_index: -1,
                });
            }
        }
        resultado.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        resultado
    }

    /// Ids de las entidades cuyos colliders intersectan la cápsula
    /// entre `p0` y `p1` (OverlapCapsule de Unity). Sin duplicados.
    pub fn overlap_capsule(&mut self, p0: [f32; 3], p1: [f32; 3], radius: f32, mask: u32, exclude_entity: u64) -> Vec<u64> {
        self.overlap_capsule_opts(p0, p1, radius, mask, exclude_entity, QueryOptions::default())
    }

    pub fn overlap_capsule_opts(
        &mut self,
        p0: [f32; 3],
        p1: [f32; 3],
        radius: f32,
        mask: u32,
        exclude_entity: u64,
        opts: QueryOptions,
    ) -> Vec<u64> {
        if !p0.iter().chain(p1.iter()).all(|v| v.is_finite())
            || !radius.is_finite()
            || radius <= 0.0
        {
            return Vec::new();
        }
        self.ensure_query_pipeline();
        let excluded_rb = if exclude_entity != 0 {
            self.get_body_by_entity(exclude_entity)
                .and_then(|bh| self.get_rapier_handle(bh))
                .map(|(rh, _)| rh)
        } else {
            None
        };
        let pred = |_handle: rapier3d::geometry::ColliderHandle, collider: &Collider| -> bool {
            collider.is_enabled()
                && match (excluded_rb, collider.parent()) {
                    (Some(ex), Some(parent)) => parent != ex,
                    _ => true,
                }
        };
        let filter = Self::filtro_consulta(mask, opts, &pred);
        let capsule = Capsule::new(
            point![p0[0], p0[1], p0[2]],
            point![p1[0], p1[1], p1[2]],
            radius,
        );
        let mut entities = Vec::new();
        self.query_pipeline.intersections_with_shape(
            &self.rigid_body_set,
            &self.collider_set,
            &Isometry::identity(),
            &capsule,
            filter,
            |handle| {
                if let Some(entity_id) = self.entity_of_collider(handle) {
                    entities.push(entity_id);
                }
                true
            },
        );
        entities.sort_unstable();
        entities.dedup();
        entities
    }
}

/// Forma de un barrido genérico (`cast_forma` / `cast_forma_todas`):
/// esfera, cápsula entre dos puntos o caja orientada, en espacio de
/// mundo (las formas de SphereCast/CapsuleCast/BoxCast de Unity).
#[derive(Debug, Clone, Copy)]
pub enum FormaBarrido {
    Esfera { centro: [f32; 3], radio: f32 },
    Capsula { p0: [f32; 3], p1: [f32; 3], radio: f32 },
    Caja {
        centro: [f32; 3],
        mitades: [f32; 3],
        /// Cuaternión de orientación en orden x, y, z, w.
        rotacion: [f32; 4],
    },
}

/// Parámetros de un barrido de cápsula (eje Y) en `cast_capsule`:
/// origen, media altura del tramo cilíndrico, radio, dirección y
/// distancia máxima. (Agrupados para no pasarlos sueltos: lint
/// too_many_arguments de Clippy.)
#[derive(Debug, Clone, Copy)]
pub struct BarridoCapsula {
    pub origin: [f32; 3],
    pub half_height: f32,
    pub radius: f32,
    pub dir: [f32; 3],
    pub max_dist: f32,
}

/// Resultado de una consulta de forma (shape cast): como `RayHit` pero el
/// punto y la normal son los del contacto de la forma barrida (witness del
/// collider golpeado).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeHit {
    pub entity_id: u64,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub distance: f32,
    /// Coordenadas baricéntricas si el impacto es contra un triángulo
    /// de malla; (0,0,0) en caso contrario (Unity: solo MeshCollider).
    pub barycentric: [f32; 3],
    /// Índice del triángulo golpeado; -1 si no es malla.
    pub triangle_index: i32,
}

/// Impacto de un raycast: entidad golpeada y geometría del contacto.
#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub entity_id: u64,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub distance: f32,
    pub barycentric: [f32; 3],
    pub triangle_index: i32,
}

/// Opciones de consulta estilo Unity ya resueltas (el global
/// queriesHitTriggers/queriesHitBackfaces y el QueryTriggerInteraction
/// por llamada se resuelven en la fachada C#).
#[derive(Debug, Clone, Copy, Default)]
pub struct QueryOptions {
    pub hit_triggers: bool,
    pub hit_backfaces: bool,
}
impl QueryOptions {
    pub fn from_flags(flags: i32) -> Self {
        Self { hit_triggers: flags & 1 != 0, hit_backfaces: flags & 2 != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::collider_shape_for_builtin;
    use glass_core::physics_material::MaterialCombine;

    /// Helper local (C3): material ad hoc para los tests de materiales.
    fn material(dynamic_friction: f32, bounciness: f32) -> PhysicsMaterial {
        PhysicsMaterial {
            dynamic_friction,
            bounciness,
            ..PhysicsMaterial::PROJECT_DEFAULT
        }
    }

    #[test]
    fn materiales_distintos_conservan_valores_por_collider() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 9001, true, [0.0, 0.0, 0.0]);

        world
            .attach_box_collider(body, [0.5, 0.5, 0.5], &material(0.2, 0.8), "")
            .unwrap();
        world
            .attach_sphere_collider(body, 0.5, &material(0.9, 0.1), "")
            .unwrap();

        assert_eq!(
            world.collider_friction_restitution(body),
            vec![(0.2, 0.8), (0.9, 0.1)]
        );
    }

    #[test]
    fn cuerpo_estatico_recibe_material_recto() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 9001, false, [0.0, 0.0, 0.0]);

        world
            .attach_box_collider(body, [0.5, 0.5, 0.5], &material(0.9, 0.1), "static-material")
            .unwrap();

        assert_eq!(world.collider_friction_restitution(body), vec![(0.9, 0.1)]);
    }

    #[test]
    fn capsula_x_usa_rotacion_menos_noventa_sobre_z() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 9001, true, [0.0, 0.0, 0.0]);

        let handle = world
            .attach_collider_with_config_at(
                body,
                ColliderShape::Capsule {
                    half_height: 0.5,
                    radius: 0.25,
                },
                &PhysicsMaterial::PROJECT_DEFAULT,
                "",
                ColliderConfig::default(),
                [0.0, 0.0, 0.0],
                "X",
            )
            .unwrap();

        let actual = world.collider_rotation(handle).unwrap();
        let expected = UnitQuaternion::from_axis_angle(
            &Vector::z_axis(),
            -std::f32::consts::FRAC_PI_2,
        );
        assert!(actual.angle_to(&expected) < 1.0e-5);
    }

    #[test]
    fn capsula_z_usa_rotacion_noventa_sobre_x() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 9001, true, [0.0, 0.0, 0.0]);

        let handle = world
            .attach_collider_with_config_at(
                body,
                ColliderShape::Capsule {
                    half_height: 0.5,
                    radius: 0.25,
                },
                &PhysicsMaterial::PROJECT_DEFAULT,
                "",
                ColliderConfig::default(),
                [0.0, 0.0, 0.0],
                "Z",
            )
            .unwrap();

        let actual = world.collider_rotation(handle).unwrap();
        let expected = UnitQuaternion::from_axis_angle(
            &Vector::x_axis(),
            std::f32::consts::FRAC_PI_2,
        );
        assert!(actual.angle_to(&expected) < 1.0e-5);
    }

    #[test]
    fn misma_referencia_comparte_material_id() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 9001, true, [0.0, 0.0, 0.0]);

        let first = world
            .attach_box_collider(body, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "materials/shared")
            .unwrap();
        let second = world
            .attach_sphere_collider(body, 0.5, &PhysicsMaterial::PROJECT_DEFAULT, "materials/shared")
            .unwrap();
        let third = world
            .attach_sphere_collider(body, 0.5, &PhysicsMaterial::PROJECT_DEFAULT, "materials/other")
            .unwrap();

        let first_id = world.collider_material_id(first).unwrap();
        assert_eq!(world.collider_material_id(second), Some(first_id));
        assert_ne!(world.collider_material_id(third), Some(first_id));
        assert_ne!(first_id, MaterialId(0));
    }

    #[test]
    fn apply_material_mapea_los_cuatro_combines() {
        let cases = [
            (MaterialCombine::Average, CoefficientCombineRule::Average),
            (MaterialCombine::Minimum, CoefficientCombineRule::Min),
            (MaterialCombine::Multiply, CoefficientCombineRule::Multiply),
            (MaterialCombine::Maximum, CoefficientCombineRule::Max),
        ];

        for (combine, expected) in cases {
            let collider = apply_material(
                ColliderBuilder::ball(0.5),
                &PhysicsMaterial {
                    friction_combine: combine,
                    bounce_combine: combine,
                    ..PhysicsMaterial::PROJECT_DEFAULT
                },
            )
            .build();

            assert_eq!(collider.friction_combine_rule(), expected);
            assert_eq!(collider.restitution_combine_rule(), expected);
        }
    }


    /// DORADO (bloque Physics Material, C0): la ruta FFI/mundo recibe
    /// (restitution, friction) en el orden de su firma y Rapier recibe
    /// los valores RECTOS, sin el cruce de las rutas de autorado.
    #[test]
    fn dorado_ffi_recto() {
        let mut world = PhysicsWorld::new();
        let body = world.create_rigid_body(42, BodyType::Dynamic, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world.attach_box_collider(body, [0.5, 0.5, 0.5], &PhysicsMaterial { dynamic_friction: 0.3, bounciness: 0.8, ..PhysicsMaterial::PROJECT_DEFAULT }, "");
        let materiales = world.collider_friction_restitution(body);
        assert_eq!(materiales.len(), 1);
        assert!((materiales[0].0 - 0.3).abs() <= 1e-6, "friction recta: {}", materiales[0].0);
        assert!((materiales[0].1 - 0.8).abs() <= 1e-6, "restitution recta: {}", materiales[0].1);
    }

    /// DORADO (bloque Physics Material, C0): el material del
    /// CharacterController va RECTO: set_character_material(e, 0.3, 0.8)
    /// se lee de vuelta como (0.3, 0.8), sin el cruce de autorado.
    #[test]
    fn dorado_character_recto() {
        let mut world = PhysicsWorld::new();
        let cfg = crate::character::CharacterConfig {
            radius: 0.4,
            height: 1.6,
            skin: 0.02,
            step_offset: 0.3,
            slope_limit_deg: 45.0,
            snap: 0.2,
        };
        assert!(world.create_character(777, [0.0, 0.0, 0.0], cfg));
        assert!(world.set_character_material(777, 0.3, 0.8));
        assert_eq!(world.get_character_material(777), Some((0.3, 0.8)));
        // Y el collider Rapier de verdad, no solo el estado: la ruta
        // del CharacterController aplica (fricción, restitución)
        // rectos (re-endurecido en el re-análisis de C0: comparar
        // setter contra getter solo probaba la simetría interna).
        assert_eq!(
            world.character_collider_friction_restitution(777),
            Some((0.3, 0.8))
        );
    }

    /// Mundo mínimo: suelo fijo (caja ancha con la superficie en
    /// y = 0) y pasos de 1/60 hasta que el cuerpo de prueba se asiente.
    #[test]
    fn angular_damping_set_get() {
        let (mut world, _suelo) = mundo_con_suelo();
        let bola = world.create_rigid_body(20, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);

        assert!(world.set_angular_damping(bola, 2.5));
        assert_eq!(world.get_angular_damping(bola), Some(2.5));

        assert!(world.set_angular_damping(bola, 0.0));
        assert_eq!(world.get_angular_damping(bola), Some(0.0));

        assert!(!world.set_angular_damping(9999, 1.0));
        assert_eq!(world.get_angular_damping(9999), None);
    }

    #[test]
    fn solver_iterations_total() {
        let (mut world, _suelo) = mundo_con_suelo();
        let bola = world.create_rigid_body(20, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);

        assert!(world.set_solver_iterations(bola, 6));
        assert_eq!(world.get_solver_iterations(bola), Some(6));

        assert!(world.set_solver_iterations(bola, 4));
        assert_eq!(world.get_solver_iterations(bola), Some(4));

        // 0 adicionales: queda la base de Rapier (4).
        assert!(world.set_solver_iterations(bola, 0));
        assert_eq!(world.get_solver_iterations(bola), Some(4));

        assert!(world.set_solver_iterations(bola, 10));
        assert_eq!(world.get_solver_iterations(bola), Some(10));

        assert!(!world.set_solver_iterations(9999, 6));
        assert_eq!(world.get_solver_iterations(9999), None);
    }

    #[test]
    fn angular_damping_frena_rotacion() {
        let (mut world, _suelo) = mundo_con_suelo();
        // Con collider: sin él el cuerpo no tiene masa/inercia y Rapier
        // anula la velocidad angular en el primer paso. A y = 8 no tocan
        // el suelo en los 60 pasos (caerían ~4,9 m en 1 s).
        let frenado = world.create_rigid_body(30, BodyType::Dynamic, [0.0, 8.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let libre = world.create_rigid_body(31, BodyType::Dynamic, [5.0, 8.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(frenado, [1.0, 1.0, 1.0], &PhysicsMaterial { dynamic_friction: 0.0, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider frenado");
        world
            .attach_box_collider(libre, [1.0, 1.0, 1.0], &PhysicsMaterial { dynamic_friction: 0.0, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider libre");

        assert!(world.set_angular_damping(frenado, 5.0));
        assert!(world.set_angular_damping(libre, 0.0));
        assert!(world.set_angular_velocity(frenado, [0.0, 10.0, 0.0]));
        assert!(world.set_angular_velocity(libre, [0.0, 10.0, 0.0]));

        for _ in 0..60 {
            world.step(1.0 / 60.0);
        }

        let v1 = world.get_angular_velocity(frenado).expect("cuerpo frenado debe existir");
        let v2 = world.get_angular_velocity(libre).expect("cuerpo libre debe existir");
        let n1 = (v1[0] * v1[0] + v1[1] * v1[1] + v1[2] * v1[2]).sqrt();
        let n2 = (v2[0] * v2[0] + v2[1] * v2[1] + v2[2] * v2[2]).sqrt();

        assert!(n1 < n2, "con damping 5.0 ({n1}) debe girar menos que con 0.0 ({n2})");
    }

    fn cuerpo_dinamico_box(world: &mut PhysicsWorld, id: u64) -> u64 {
        let h = world.create_rigid_body(id, BodyType::Dynamic, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(h, [0.5, 0.5, 0.5], &PhysicsMaterial { dynamic_friction: 0.0, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider box");
        h
    }

    fn aprox(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn set_transform_rechaza_cuaternion_cero() {
        // Regresión sonda RBCC100: un cuaternión (0,0,0,0) normalizado
        // produce NaN y envenena el cuerpo; set_transform debe rechazarlo.
        let (mut world, _suelo) = mundo_con_suelo();
        let h = world.create_rigid_body(77, BodyType::Dynamic, [0.0, 8.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        assert!(!world.set_transform(h, [0.0, 8.0, 0.0], [0.0, 0.0, 0.0, 0.0]));
        assert!(world.set_transform(h, [0.0, 9.0, 0.0], [0.0, 0.0, 0.0, 1.0]));
        // Crear con cuaternión cero cae a identidad, nunca a NaN.
        let h2 = world.create_rigid_body(78, BodyType::Dynamic, [0.0, 8.0, 0.0], [0.0, 0.0, 0.0, 0.0]);
        let t2 = world.get_transform(h2).expect("transform h2");
        assert!(t2.rotation.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn estatico_teletransportado_impacta_en_sitio_nuevo() {
        // Como Unity: mover el Transform de un collider estático
        // actualiza su pose física. La lista de teletransporte debe
        // incluir estáticos y el raycast debe ver el sitio nuevo.
        let (mut world, _suelo) = mundo_con_suelo();
        let h = world.create_rigid_body(88, BodyType::Static, [0.0, 1.0, 5.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(h, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .expect("collider estatico");
        assert!(
            world.posiciones_todos_cuerpos().iter().any(|(id, p)| *id == 88 && aprox(*p, [0.0, 1.0, 5.0])),
            "el estatico debe estar en la lista de teletransporte"
        );
        assert!(world.set_transform(h, [3.0, 1.0, 5.0], [0.0, 0.0, 0.0, 1.0]));
        world.step(1.0 / 60.0);
        let hit_nuevo = world.cast_ray([3.0, 1.0, 0.0], [0.0, 0.0, 1.0], 100.0, 0);
        assert!(hit_nuevo.is_some(), "raycast debe impactar el estatico movido");
        let hit_viejo = world.cast_ray([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 100.0, 0);
        assert!(
            hit_viejo.map(|h| h.distance).unwrap_or(999.0) > 10.0,
            "en el sitio viejo ya no debe haber collider"
        );
    }

    #[test]
    fn add_relative_force_rota_con_el_cuerpo() {
        let (mut world, _suelo) = mundo_con_suelo();

        let rotado = cuerpo_dinamico_box(&mut world, 40);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!(world.set_transform(rotado, [0.0, 5.0, 0.0], [0.0, s, 0.0, s]));
        assert!(world.add_relative_force(rotado, [0.0, 0.0, 10.0]));
        let f = world.get_accumulated_force(rotado).unwrap();
        assert!(aprox(f, [10.0, 0.0, 0.0]), "rotado: {f:?}");

        let sin_rotar = cuerpo_dinamico_box(&mut world, 41);
        assert!(world.add_relative_force(sin_rotar, [0.0, 0.0, 10.0]));
        let f = world.get_accumulated_force(sin_rotar).unwrap();
        assert!(aprox(f, [0.0, 0.0, 10.0]), "sin rotar: {f:?}");
    }

    #[test]
    fn accumulated_force_y_torque() {
        let (mut world, _suelo) = mundo_con_suelo();
        let h = cuerpo_dinamico_box(&mut world, 42);

        assert!(world.apply_force(h, [1.0, 2.0, 3.0]));
        assert!(world.add_torque(h, [0.0, 5.0, 0.0]));

        assert!(aprox(world.get_accumulated_force(h).unwrap(), [1.0, 2.0, 3.0]));
        assert!(aprox(world.get_accumulated_torque(h).unwrap(), [0.0, 5.0, 0.0]));

        assert!(world.get_accumulated_force(9999).is_none());
        assert!(world.get_accumulated_torque(9999).is_none());
    }

    #[test]
    fn add_relative_force_handle_invalido() {
        let (mut world, _suelo) = mundo_con_suelo();
        assert!(!world.add_relative_force(9999, [0.0, 0.0, 10.0]));
        assert!(!world.apply_relative_impulse(9999, [0.0, 0.0, 10.0]));
    }

    #[test]
    fn max_depenetration_velocity_frena_salida() {
        let (mut world, _suelo) = mundo_con_suelo();
        let limitada =
            world.create_rigid_body(100, BodyType::Dynamic, [-3.0, 0.2, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(limitada, [0.5; 3], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider limitada");
        let libre =
            world.create_rigid_body(101, BodyType::Dynamic, [3.0, 0.2, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(libre, [0.5; 3], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider libre");
        assert!(world.set_max_depenetration_velocity(limitada, 0.2));

        for _ in 0..30 {
            world.step(1.0 / 60.0);
        }

        let y_limitada = world.get_transform(limitada).expect("transform limitada").position[1];
        let y_libre = world.get_transform(libre).expect("transform libre").position[1];
        assert!(y_limitada < 0.4, "limitada salio demasiado: y = {y_limitada}");
        assert!(y_libre > 0.45, "libre no salio: y = {y_libre}");
    }

    #[test]
    fn max_depenetration_velocity_no_frena_caida_libre() {
        let (mut world, _suelo) = mundo_con_suelo();
        let h = world.create_rigid_body(102, BodyType::Dynamic, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world.attach_box_collider(h, [0.5; 3], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "").expect("collider");
        assert!(world.set_max_depenetration_velocity(h, 0.2));

        for _ in 0..30 {
            world.step(1.0 / 60.0);
        }

        let vy = world.get_linear_velocity(h).expect("velocidad")[1];
        assert!(vy < -3.0, "la caida libre se freno: vy = {vy}");
    }

    #[test]
    fn max_depenetration_velocity_set_get() {
        let (mut world, _suelo) = mundo_con_suelo();
        let h = world.create_rigid_body(103, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);

        assert!(world.set_max_depenetration_velocity(h, 1.5));
        assert_eq!(world.get_max_depenetration_velocity(h), Some(1.5));

        assert!(world.set_max_depenetration_velocity(h, -1.0));
        assert_eq!(world.get_max_depenetration_velocity(h), Some(f32::INFINITY));

        assert!(!world.set_max_depenetration_velocity(9999, 1.0));
        assert_eq!(world.get_max_depenetration_velocity(9999), None);
    }

    fn grupos_rb3(world: &PhysicsWorld, h: BodyHandle, i: usize) -> InteractionGroups {
        let (rapier, _) = world.get_rapier_handle(h).expect("cuerpo");
        let ch = world.rigid_body_set[rapier].colliders()[i];
        world.collider_set[ch].collision_groups()
    }

    /// Añade una caja al cuerpo y pone su membership en `capa` (filter intacto).
    fn caja_en_capa_rb3(world: &mut PhysicsWorld, h: BodyHandle, capa: u32) {
        world
            .attach_box_collider(h, [0.5, 0.5, 0.5], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider");
        let (rapier, _) = world.get_rapier_handle(h).expect("cuerpo");
        let ch = world.rigid_body_set[rapier].colliders()[0];
        let collider = world.collider_set.get_mut(ch).expect("collider");
        let g = collider.collision_groups();
        collider.set_collision_groups(InteractionGroups::new(
            Group::from_bits_truncate(1u32 << capa),
            g.filter,
        ));
    }

    /// Decisión de capas del par según el hook: capas desde el
    /// membership y override efectivo desde el user_data empaquetado.
    fn colisionan_rb3(world: &PhysicsWorld, a: BodyHandle, b: BodyHandle) -> bool {
        let override_de = |h: BodyHandle| {
            let (rapier, _) = world.get_rapier_handle(h).expect("cuerpo");
            let ch = world.rigid_body_set[rapier].colliders()[0];
            desempaquetar_override(world.collider_set[ch].user_data)
        };
        capas_pueden_contactar(
            grupos_rb3(world, a, 0).memberships.bits().trailing_zeros(),
            override_de(a),
            grupos_rb3(world, b, 0).memberships.bits().trailing_zeros(),
            override_de(b),
            &world.ignore_layer_matrix,
        )
    }

    #[test]
    fn rb3_include_layers_es_adicional_a_la_matriz_no_lista_blanca() {
        let (mut world, _) = mundo_con_suelo();
        let a = world.create_rigid_body(9101, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let b = world.create_rigid_body(9102, BodyType::Dynamic, [2.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let c = world.create_rigid_body(9103, BodyType::Dynamic, [4.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        caja_en_capa_rb3(&mut world, a, 1);
        caja_en_capa_rb3(&mut world, b, 2);
        caja_en_capa_rb3(&mut world, c, 3);
        // La matriz prohíbe 1-3; include=0 (defecto) no añade nada.
        assert!(world.set_ignore_layer_collision(1, 3, true));
        assert!(colisionan_rb3(&world, a, b));
        assert!(!colisionan_rb3(&world, a, c));
        // include añade la capa 3 pese a la matriz y NO bloquea la 2:
        // en Unity includeLayers no es una lista blanca.
        assert!(world.set_include_layers(a, 1u32 << 3));
        assert!(colisionan_rb3(&world, a, c));
        assert!(colisionan_rb3(&world, a, b));
        assert_eq!(grupos_rb3(&world, a, 0).memberships.bits(), 1u32 << 1);
        assert_eq!(world.get_include_layers(a), Some(1u32 << 3));
    }

    #[test]
    fn rb3_exclude_layers_no_colisiona_con_capa_excluida() {
        let (mut world, _) = mundo_con_suelo();
        let a = world.create_rigid_body(9111, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let b = world.create_rigid_body(9112, BodyType::Dynamic, [2.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        caja_en_capa_rb3(&mut world, a, 1);
        caja_en_capa_rb3(&mut world, b, 2);
        assert!(colisionan_rb3(&world, a, b));
        assert!(world.set_exclude_layers(a, 1u32 << 2));
        assert!(!colisionan_rb3(&world, a, b));
        assert_eq!(world.get_exclude_layers(a), Some(1u32 << 2));
    }

    #[test]
    fn rb3_quitar_exclude_restaura_la_colision_y_la_base() {
        let (mut world, _) = mundo_con_suelo();
        let a = world.create_rigid_body(9121, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let b = world.create_rigid_body(9122, BodyType::Dynamic, [2.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        caja_en_capa_rb3(&mut world, a, 1);
        caja_en_capa_rb3(&mut world, b, 2);
        assert!(world.set_exclude_layers(a, 1u32 << 2));
        assert!(world.set_exclude_layers(a, 1u32 << 2));
        assert!(!colisionan_rb3(&world, a, b));
        // Un collider añadido después nace ya con el override efectivo
        // del cuerpo (exclude capa 2 en su user_data); su filter de
        // grupos sigue siendo la base, la decisión va en el hook.
        world
            .attach_box_collider(a, [0.25, 0.25, 0.25], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider");
        let (rapier, _) = world.get_rapier_handle(a).expect("cuerpo");
        let ch = world.rigid_body_set[rapier].colliders()[1];
        assert_eq!(
            desempaquetar_override(world.collider_set[ch].user_data).exclude,
            1u32 << 2
        );
        assert_eq!(grupos_rb3(&world, a, 1).filter.bits(), u32::MAX);
        assert!(world.set_exclude_layers(a, 0));
        assert!(colisionan_rb3(&world, a, b));
        assert_eq!(grupos_rb3(&world, a, 0).filter.bits(), u32::MAX);
        assert_eq!(grupos_rb3(&world, a, 1).filter.bits(), u32::MAX);
    }

    #[test]
    fn rb3_layers_handle_invalido_y_defectos() {
        let (mut world, _) = mundo_con_suelo();
        assert!(!world.set_include_layers(u64::MAX, 1));
        assert!(!world.set_exclude_layers(u64::MAX, 1));
        assert_eq!(world.get_include_layers(u64::MAX), None);
        assert_eq!(world.get_exclude_layers(u64::MAX), None);
        let a = world.create_rigid_body(9131, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        // Defectos Unity: sin override en ningún sentido.
        assert_eq!(world.get_include_layers(a), Some(0));
        assert_eq!(world.get_exclude_layers(a), Some(0));
    }

    #[test]
    fn rb3_solver_velocity_manda_el_maximo() {
        let (mut world, _) = mundo_con_suelo();
        let a = world.create_rigid_body(9141, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        assert!(world.set_solver_iterations(a, 6));
        assert!(world.set_solver_velocity_iterations(a, 10));
        assert_eq!(world.get_solver_iterations(a), Some(10));
        assert_eq!(world.get_solver_velocity_iterations(a), Some(10));
    }

    #[test]
    fn rb3_solver_velocity_menor_no_baja_solver() {
        let (mut world, _) = mundo_con_suelo();
        let a = world.create_rigid_body(9151, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        assert!(world.set_solver_iterations(a, 6));
        assert!(world.set_solver_velocity_iterations(a, 3));
        assert_eq!(world.get_solver_iterations(a), Some(6));
        assert_eq!(world.get_solver_velocity_iterations(a), Some(3));
    }

    #[test]
    fn rb3_solver_velocity_handle_invalido_y_defecto() {
        let (mut world, _) = mundo_con_suelo();
        assert!(!world.set_solver_velocity_iterations(u64::MAX, 8));
        assert_eq!(world.get_solver_velocity_iterations(u64::MAX), None);
        let a = world.create_rigid_body(9161, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(world.get_solver_velocity_iterations(a), Some(4));
    }

    // ---- CCX: excludeLayers del CharacterController ----

    /// Suelo estático (caja de semiextensiones 30x0.5x10, cara superior en
    /// y = 0) con el membership de su collider en `1 << capa`, filter intacto.
    fn suelo_en_capa_ccx(world: &mut PhysicsWorld, capa: u32) {
        let suelo = world.create_rigid_body(9201, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(suelo, [30.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider ccx");
        let (rapier, _) = world.get_rapier_handle(suelo).expect("handle ccx");
        let ch = world.rigid_body_set[rapier].colliders()[0];
        let collider = world.collider_set.get_mut(ch).expect("collider ccx");
        let g = collider.collision_groups();
        collider.set_collision_groups(InteractionGroups::new(
            Group::from_bits_truncate(1u32 << capa),
            g.filter,
        ));
    }

    /// El CC autorado (del editor) manda: la vía de scripts
    /// (`create_character`, la del FFI) no puede reemplazarlo, y al
    /// destruirlo la marca se retira y la vía normal vuelve a funcionar.
    #[test]
    fn cc_autorado_bloquea_la_via_de_scripts() {
        let (mut world, _suelo) = mundo_con_suelo();
        assert!(world.create_character_autorado(
            42,
            [0.0, 1.0, 0.0],
            cfg_ccx(),
            [0.0, 0.0, 0.0],
            0.001,
            true,
            true,
        ));
        // La vía de scripts no lo reemplaza ni lo destruye.
        assert!(!world.create_character(42, [5.0, 1.0, 5.0], cfg_ccx()));
        let (pos, _, _) = world.character_info(42).expect("el autorado sigue vivo");
        assert!((pos[0]).abs() < 0.01 && (pos[2]).abs() < 0.01);
        // Al destruirlo, la marca se va y la vía normal vuelve.
        assert!(world.destroy_character(42));
        assert!(world.create_character(42, [5.0, 1.0, 5.0], cfg_ccx()));
    }

    fn cfg_ccx() -> crate::character::CharacterConfig {
        crate::character::CharacterConfig {
            radius: 0.35,
            height: 1.8,
            skin: 0.02,
            step_offset: 0.4,
            slope_limit_deg: 45.0,
            snap: 0.3,
        }
    }

    /// Crea el personaje en y = 2.5, aplica (include, exclude) si vienen y lo
    /// deja caer 240 pasos a 1 m/s; devuelve la y final.
    fn cae_ccx(world: &mut PhysicsWorld, id: u64, mascara: Option<(u32, u32)>) -> f32 {
        assert!(world.create_character(id, [0.0, 2.5, 0.0], cfg_ccx()));
        if let Some((include, exclude)) = mascara {
            assert!(world.set_character_include_layers(id, include));
            assert!(world.set_character_exclude_layers(id, exclude));
        }
        let dt = 1.0 / 60.0;
        let mut y = 2.5_f32;
        for _ in 0..240 {
            let (aplicado, ..) = world
                .move_character(id, [0.0, -dt, 0.0], dt)
                .expect("el personaje existe");
            y += aplicado[1];
        }
        y
    }

    #[test]
    fn ccx_exclude_defecto_y_get_set() {
        let mut world = PhysicsWorld::new();
        assert!(world.create_character(9210, [0.0, 2.5, 0.0], cfg_ccx()));
        assert_eq!(world.get_character_exclude_layers(9210), Some(0));
        assert!(world.set_character_exclude_layers(9210, 0x4));
        assert_eq!(world.get_character_exclude_layers(9210), Some(0x4));
        assert!(!world.set_character_exclude_layers(u64::MAX, 0x4));
        assert_eq!(world.get_character_exclude_layers(u64::MAX), None);
    }

    #[test]
    fn ccx_sin_exclude_aterriza_en_suelo_de_capa() {
        let mut world = PhysicsWorld::new();
        suelo_en_capa_ccx(&mut world, 3);
        let y = cae_ccx(&mut world, 9211, None);
        assert!((y - 0.91).abs() < 0.06, "debería aterrizar en ≈0.91, y = {y}");
    }

    #[test]
    fn ccx_exclude_atraviesa_el_suelo_excluido() {
        let mut world = PhysicsWorld::new();
        suelo_en_capa_ccx(&mut world, 3);
        let y = cae_ccx(&mut world, 9212, Some((u32::MAX, 1 << 3)));
        assert!(y < 0.0, "debería atravesar el suelo excluido, y = {y}");
    }

    #[test]
    fn ccx_exclude_manda_sobre_include() {
        let mut w1 = PhysicsWorld::new();
        suelo_en_capa_ccx(&mut w1, 3);
        let y1 = cae_ccx(&mut w1, 9213, Some((1 << 3, 1 << 3)));
        assert!(y1 < 0.0, "include & !exclude = 0: debería atravesar, y = {y1}");

        let mut w2 = PhysicsWorld::new();
        suelo_en_capa_ccx(&mut w2, 3);
        let y2 = cae_ccx(&mut w2, 9214, Some((1 << 3, 0)));
        assert!((y2 - 0.91).abs() < 0.06, "solo include: debería aterrizar en ≈0.91, y = {y2}");

        let mut w3 = PhysicsWorld::new();
        suelo_en_capa_ccx(&mut w3, 3);
        let y3 = cae_ccx(&mut w3, 9215, Some((u32::MAX, 1 << 3)));
        assert!(y3 < 0.0, "exclude sobre include todo-unos: debería atravesar, y = {y3}");
    }

    fn rb4_cerca(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    fn rb4_cuerpo_caja(world: &mut PhysicsWorld, id: u64) -> BodyHandle {
        let h = world.create_rigid_body(id, BodyType::Dynamic, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(h, [0.5, 0.5, 0.5], &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider rb4");
        h
    }

    #[test]
    fn rb4_fijar_com_desactiva_automatico_y_true_vuelve_al_natural() {
        let (mut world, _) = mundo_con_suelo();
        let h = rb4_cuerpo_caja(&mut world, 9401);
        let natural = world.get_center_of_mass(h).expect("COM natural");
        let manual = [0.3, -0.2, 0.1];
        assert!(!rb4_cerca(natural, manual));

        assert!(world.set_center_of_mass(h, manual));
        assert_eq!(world.get_automatic_center_of_mass(h), Some(false));
        assert!(rb4_cerca(world.get_center_of_mass(h).unwrap(), manual));

        assert!(world.set_automatic_center_of_mass(h, true));
        assert_eq!(world.get_automatic_center_of_mass(h), Some(true));
        let vuelto = world.get_center_of_mass(h).unwrap();
        assert!(rb4_cerca(vuelto, natural));
        assert!(!rb4_cerca(vuelto, manual));

        assert!(world.set_center_of_mass(h, manual));
        assert!(world.reset_center_of_mass(h));
        assert_eq!(world.get_automatic_center_of_mass(h), Some(true));
        assert!(rb4_cerca(world.get_center_of_mass(h).unwrap(), natural));
    }

    #[test]
    fn rb4_automatico_com_a_false_congela_el_valor_actual() {
        let (mut world, _) = mundo_con_suelo();
        let h = rb4_cuerpo_caja(&mut world, 9402);
        let antes = world.get_center_of_mass(h).expect("COM natural");
        assert!(world.set_automatic_center_of_mass(h, false));
        assert_eq!(world.get_automatic_center_of_mass(h), Some(false));
        assert!(rb4_cerca(world.get_center_of_mass(h).unwrap(), antes));
    }

    #[test]
    fn rb4_fijar_inercia_desactiva_automatico_y_true_vuelve_a_la_natural() {
        let (mut world, _) = mundo_con_suelo();
        let h = rb4_cuerpo_caja(&mut world, 9403);
        let natural = world.total_inertia(h).expect("inercia natural").0;

        assert!(world.set_inertia_tensor(h, [2.0, 2.0, 2.0], [0.0, 0.0, 0.0, 1.0]));
        assert_eq!(world.get_automatic_inertia_tensor(h), Some(false));
        assert!(rb4_cerca(world.total_inertia(h).unwrap().0, [2.0, 2.0, 2.0]));

        assert!(world.set_automatic_inertia_tensor(h, true));
        assert_eq!(world.get_automatic_inertia_tensor(h), Some(true));
        let vuelta = world.total_inertia(h).unwrap().0;
        if !rb4_cerca(natural, [2.0, 2.0, 2.0]) {
            assert!(!rb4_cerca(vuelta, [2.0, 2.0, 2.0]));
        }

        assert!(world.set_inertia_tensor(h, [2.0, 2.0, 2.0], [0.0, 0.0, 0.0, 1.0]));
        assert!(world.reset_inertia_tensor(h));
        assert_eq!(world.get_automatic_inertia_tensor(h), Some(true));
    }

    #[test]
    fn rb4_automaticos_handle_invalido_y_defecto() {
        let (mut world, _) = mundo_con_suelo();
        let invalido: BodyHandle = u64::MAX;
        assert!(!world.set_automatic_center_of_mass(invalido, false));
        assert!(!world.set_automatic_inertia_tensor(invalido, false));
        assert_eq!(world.get_automatic_center_of_mass(invalido), None);
        assert_eq!(world.get_automatic_inertia_tensor(invalido), None);

        let h = rb4_cuerpo_caja(&mut world, 9405);
        assert_eq!(world.get_automatic_center_of_mass(h), Some(true));
        assert_eq!(world.get_automatic_inertia_tensor(h), Some(true));
    }

    #[test]
    fn rb4_closest_point_on_bounds() {
        let (mut world, _) = mundo_con_suelo();
        let h = rb4_cuerpo_caja(&mut world, 9406);
        assert!(rb4_cerca(
            world.closest_point_on_bounds(h, [3.0, 0.25, 0.0]).unwrap(),
            [0.5, 0.25, 0.0]
        ));
        assert!(rb4_cerca(
            world.closest_point_on_bounds(h, [2.0, 2.0, 2.0]).unwrap(),
            [0.5, 0.5, 0.5]
        ));
        assert!(rb4_cerca(
            world.closest_point_on_bounds(h, [0.1, 0.0, 0.0]).unwrap(),
            [0.1, 0.0, 0.0]
        ));

        let sin_colliders =
            world.create_rigid_body(9407, BodyType::Dynamic, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        assert!(world.closest_point_on_bounds(sin_colliders, [1.0, 0.0, 0.0]).is_none());
        assert!(world.closest_point_on_bounds(u64::MAX, [1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn rigidbody_sin_collider_cae_con_gravedad() {
        let mut world = PhysicsWorld::new();
        let cuerpo = world.create_rigid_body(
            40,
            BodyType::Dynamic,
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        );

        assert!(world.set_mass(cuerpo, 2.0));

        for _ in 0..60 {
            world.step(1.0 / 60.0);
        }

        let transform = world.get_transform(cuerpo).expect("transform del cuerpo");
        assert!(transform.position[1] < 2.0);
    }

    fn mundo_con_suelo() -> (PhysicsWorld, u64) {
        let mut world = PhysicsWorld::new();
        let suelo = world.create_rigid_body(10, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world
            .attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
            .expect("collider suelo");
        (world, suelo)
    }

    fn asentar(world: &mut PhysicsWorld, pasos: usize) {
        for _ in 0..pasos {
            world.step(1.0 / 60.0);
        }
    }

    #[test]
    fn bola_por_inferencia_descansa_a_la_altura_de_su_radio() {
        // Esfera de escala 2 (radio mundial 1) soltada sobre el suelo:
        // con Ball descansa con el centro a y ≈ 1; con la caja de
        // siempre (box_extents 0,5) quedaría a y ≈ 0,5, medio cuerpo
        // hundido. Es el test que distingue la forma nueva de la vieja.
        let (mut world, _suelo) = mundo_con_suelo();
        let shape = collider_shape_for_builtin("sphere", [2.0, 2.0, 2.0], [0.5, 0.5, 0.5]);
        assert_eq!(shape, ColliderShape::Ball { radius: 1.0 });
        let bola = world.create_rigid_body(20, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world.attach_collider(bola, shape, &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "").expect("collider bola");
        asentar(&mut world, 180);
        let t = world.get_transform(bola).expect("transform bola");
        assert!(
            (t.position[1] - 1.0).abs() < 0.05,
            "la bola debía descansar con el centro a su radio (1,0); está a {}",
            t.position[1]
        );
    }

    #[test]
    fn capsula_por_inferencia_se_apoya_de_pie_estable() {
        // Cápsula de preset (escala [1,2,1]): half_height 1,5 + radio
        // 0,5 → apoyada de pie el centro queda a 2,0, y quieta.
        let (mut world, _suelo) = mundo_con_suelo();
        let shape = collider_shape_for_builtin("capsule", [1.0, 2.0, 1.0], [0.5, 0.5, 0.5]);
        let capsula = world.create_rigid_body(30, BodyType::Dynamic, [0.0, 4.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world.attach_collider(capsula, shape, &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "").expect("collider cápsula");
        asentar(&mut world, 240);
        let t = world.get_transform(capsula).expect("transform cápsula");
        assert!(
            (t.position[1] - 2.0).abs() < 0.05,
            "la cápsula debía apoyar de pie con el centro a 2,0; está a {}",
            t.position[1]
        );
        // Y sigue ahí tras más pasos (apoyo estable, no equilibrio fugaz).
        let y1 = t.position[1];
        asentar(&mut world, 60);
        let t2 = world.get_transform(capsula).expect("transform cápsula 2");
        assert!((t2.position[1] - y1).abs() < 0.01, "la cápsula no quedó estable");
    }

    #[test]
    fn cilindro_por_inferencia_se_apoya_sobre_su_tapa() {
        let (mut world, _suelo) = mundo_con_suelo();
        let shape = collider_shape_for_builtin("cylinder", [1.0, 1.0, 1.0], [0.5, 0.5, 0.5]);
        let cilindro = world.create_rigid_body(40, BodyType::Dynamic, [2.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        world.attach_collider(cilindro, shape, &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "").expect("collider cilindro");
        asentar(&mut world, 240);
        let t = world.get_transform(cilindro).expect("transform cilindro");
        assert!(
            (t.position[1] - 1.0).abs() < 0.05,
            "el cilindro (half_height 1) debía descansar con el centro a 1,0; está a {}",
            t.position[1]
        );
    }
#[test]
fn capas_cruzadas_no_colisionan_entre_si() {
    let mut world = PhysicsWorld::new();

    // Suelo estático (entidad 1, capa 0 por defecto).
    let ground = world.create_rigid_body(1, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(ground, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    // Dos esferas dinámicas en la MISMA posición, en capas que se ignoran mutuamente.
    // Ambas ven la capa 0 (suelo) porque el bit 0 sigue puesto.
    let bh2 = world.create_rigid_body(2, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider_with_config(bh2, 0.5, &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 1, mask: !(1u32 << 2), is_trigger: false, ..ColliderConfig::default() }, );

    let bh3 = world.create_rigid_body(3, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider_with_config(bh3, 0.5, &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 2u8, mask: !(1u32 << 1), is_trigger: false, ..ColliderConfig::default() }, );

    // Dejar caer ambas hasta que reposen.
    for _ in 0..240 {
        world.step(1.0 / 60.0);
    }

    let y2 = world.get_transform(bh2).unwrap().position[1];
    let y3 = world.get_transform(bh3).unwrap().position[1];

    // Ambas deben descansar sobre el suelo (si colisionaran, una quedaría ~1.0 más alta).
    assert!((y2 - 0.5).abs() < 0.15, "esfera 2 fuera de rango: y = {}", y2);
    assert!((y3 - 0.5).abs() < 0.15, "esfera 3 fuera de rango: y = {}", y3);

    // El par (2,3) no debe aparecer como contacto.
    let pairs = world.contact_pairs();
    assert!(
        !pairs.iter().any(|&(a, b, _)| (a == 2 && b == 3) || (a == 3 && b == 2)),
        "las esferas de capas cruzadas no deberían colisionar entre sí",
    );
}

#[test]
fn trigger_no_bloquea_y_genera_eventos() {
    let mut world = PhysicsWorld::new();

    // Suelo estático (entidad 1).
    let ground = world.create_rigid_body(1, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(ground, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    // Caja sensor estática (entidad 4): no debe bloquear.
    let sensor = world.create_rigid_body(4, BodyType::Static, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider_with_config(sensor, [1.0, 1.0, 1.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 0, mask: u32::MAX, is_trigger: true, ..ColliderConfig::default() }, );

    // Esfera dinámica que atraviesa el sensor (entidad 5).
    let sphere = world.create_rigid_body(5, BodyType::Dynamic, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(sphere, 0.5, &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    for _ in 0..300 {
        world.step(1.0 / 60.0);
    }

    // La esfera debe haber atravesado el sensor y reposar sobre el suelo.
    let y = world.get_transform(sphere).unwrap().position[1];
    assert!(y < 1.0, "la esfera debería estar por debajo del sensor: y = {}", y);

    // Drenar una vez al final: deben aparecer un Enter y un Exit del par (4,5) como trigger
let eventos = world.drain_contact_events();
    // Debe registrarse el ciclo completo del par (4,5) como trigger
    let mut hubo_enter = false;
    let mut hubo_exit = false;
    for ev in &eventos {
        if ((ev.a == 4 && ev.b == 5) || (ev.a == 5 && ev.b == 4)) && ev.is_trigger {
            match ev.kind {
                ContactKind::Enter => hubo_enter = true,
                ContactKind::Exit => hubo_exit = true,
            }
        }
    }
    assert!(hubo_enter, "Debe existir un Enter del par (4,5) con is_trigger=true");
    assert!(hubo_exit, "Debe existir un Exit del par (4,5) con is_trigger=true");
}

#[test]
fn colision_normal_genera_enter_y_par_activo() {
    let mut world = PhysicsWorld::new();
    // Suelo estático (entidad 1): superficie en y=0
    let suelo = world.create_rigid_body(1, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");
    // Esfera dinámica (entidad 2) que caerá sobre el suelo
    let esfera = world.create_rigid_body(2, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(esfera, 0.5, &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    // Simular la caída drenando eventos en cada step para capturar el Enter
    let mut hubo_enter = false;
    for _ in 0..300 {
        world.step(1.0 / 60.0);
        for ev in world.drain_contact_events() {
            let es_par = (ev.a == 1 && ev.b == 2) || (ev.a == 2 && ev.b == 1);
            if es_par && !ev.is_trigger && matches!(ev.kind, ContactKind::Enter) {
                hubo_enter = true;
            }
        }
    }
    assert!(hubo_enter, "Debe generarse un Enter normal entre suelo (1) y esfera (2)");

    // Tras depositarse, el par debe figurar como contacto activo
    let pares = world.contact_pairs();
    let activo = pares.iter().any(|&(a, b, _)| (a == 1 && b == 2) || (a == 2 && b == 1));
    assert!(activo, "El par (1,2) debe figurar como activo en contact_pairs()");
}

#[test]
fn exit_al_teletransportar() {
    let mut world = PhysicsWorld::new();
    // Suelo estático (entidad 1)
    let suelo = world.create_rigid_body(1, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");
    // Esfera dinámica (entidad 2) que cae y reposa
    let esfera = world.create_rigid_body(2, BodyType::Dynamic, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(esfera, 0.5, &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    // Dejar caer hasta reposar y limpiar los eventos de la caída
    for _ in 0..300 {
        world.step(1.0 / 60.0);
        world.drain_contact_events();
    }
    // Confirmar que hay contacto activo antes de teletransportar
    let pares = world.contact_pairs();
    assert!(
        pares.iter().any(|&(a, b, _)| (a == 1 && b == 2) || (a == 2 && b == 1)),
        "La esfera debe estar en contacto con el suelo antes de teletransportar"
    );

    // Teletransportar la esfera muy lejos y avanzar unos steps
    world.set_transform(esfera, [0.0, 100.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let mut hubo_exit = false;
    for _ in 0..3 {
        world.step(1.0 / 60.0);
        for ev in world.drain_contact_events() {
            let es_par = (ev.a == 1 && ev.b == 2) || (ev.a == 2 && ev.b == 1);
            if es_par && !ev.is_trigger && matches!(ev.kind, ContactKind::Exit) {
                hubo_exit = true;
            }
        }
        if hubo_exit {
            break;
        }
    }
    assert!(hubo_exit, "Debe emitirse un Exit normal al teletransportar la esfera fuera del contacto");
}

#[test]
fn sync_incluye_cinematico_movido_con_move_position() {
    // Unity: Rigidbody.MovePosition sobre un cuerpo cinemático mueve su
    // Transform. La sincronización física->escena debe incluir los
    // cinemáticos (los controladores de personaje tipo NeoCC se mueven
    // así); los fijos quedan fuera para no pisar el Transform autorado.
    let mut world = PhysicsWorld::new();
    let personaje = world.create_rigid_body(
        10,
        BodyType::Kinematic,
        [0.0, 0.0, 4.0],
        [0.0, 0.0, 0.0, 1.0],
    );
    world.attach_capsule_collider(
        personaje,
        0.9,
        0.4,
        &PhysicsMaterial::PROJECT_DEFAULT,
        "",
    );
    let fijo = world.create_rigid_body(11, BodyType::Static, [5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(fijo, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "");

    assert!(world.move_position(personaje, [0.0, 0.0, 5.0]));
    world.step(1.0 / 60.0);

    let sync = world.sync_all_transforms();
    let pos = sync
        .iter()
        .find(|(id, _)| *id == 10)
        .map(|(_, tf)| tf.position)
        .expect("el cinemático debe sincronizarse a la escena");
    assert!(
        (pos[2] - 5.0).abs() < 0.01,
        "la posición sincronizada debe ser la de MovePosition, fue {pos:?}"
    );
    assert!(
        sync.iter().all(|(id, _)| *id != 11),
        "el cuerpo fijo no debe sincronizarse"
    );
}

#[test]
fn cast_sphere_acierta_suelo_con_normal_arriba() {
    let mut world = PhysicsWorld::new();
    // Suelo estático (entidad 1): superficie en y=0
    let suelo = world.create_rigid_body(1, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");
    // Un step para que se actualice el pipeline de consultas
    world.step(1.0 / 60.0);

    // Lanzar una esfera hacia abajo desde por encima del suelo
    let hit = world
        .cast_sphere([0.0, 2.0, 0.0], 0.1, [0.0, -1.0, 0.0], 5.0, u32::MAX, 0)
        .expect("El cast_sphere debe acertar el suelo");

    // La cara superior del suelo tiene normal hacia arriba (~+y)
    assert!(
        hit.normal[1] > 0.9,
        "La normal del impacto debe apuntar hacia arriba (y≈1), se obtuvo {:?}",
        hit.normal
    );
    assert!(
        (hit.distance - 1.9).abs() < 0.05,
        "La distancia de contacto debe ser ≈1.9, se obtuvo {}",
        hit.distance
    );
}

#[test]
fn cast_ray_masked_respeta_mascara() {
    // Dos esferas estáticas en la misma posición en el eje del rayo,
    // pero en capas distintas: la máscara solo debe permitir impactar una.
    let mut world = PhysicsWorld::new();

    let bh_capa0 = world.create_rigid_body(1, BodyType::Static, [0.0, 0.0, 5.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider_with_config(bh_capa0, 0.5, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 0, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() }, );

    let bh_capa1 = world.create_rigid_body(2, BodyType::Static, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider_with_config(bh_capa1, 0.5, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 1, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() }, );

    // Máscara que solo incluye la capa 1 (bit 1): debe impactar la esfera lejana,
    // ignorando la cercana que está en capa 0.
    let mascara_capa1 = 1u32 << 1;
    let hit = world.cast_ray_masked([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0, mascara_capa1, 0);

    assert!(hit.is_some());
    let hit = hit.unwrap();
    assert_eq!(hit.entity_id, 2);
}

#[test]
fn overlap_sphere_lista_solo_lo_de_dentro() {
    // Tres cuerpos: dos dentro del radio de la esfera de consulta, uno fuera.
    let mut world = PhysicsWorld::new();

    let bh_dentro1 = world.create_rigid_body(1, BodyType::Static, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(bh_dentro1, 0.3, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    let bh_dentro2 = world.create_rigid_body(2, BodyType::Static, [-1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(bh_dentro2, 0.3, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    let bh_fuera = world.create_rigid_body(3, BodyType::Static, [50.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(bh_fuera, 0.3, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    let resultado = world.overlap_sphere([0.0, 0.0, 0.0], 5.0, u32::MAX, 0);

    assert_eq!(resultado.len(), 2);
    assert!(resultado.contains(&1));
    assert!(resultado.contains(&2));
    assert!(!resultado.contains(&3));
}

#[test]
fn convex_hull_sostiene_como_caja() {
    // Un casco convexo con forma de caja debe comportarse como un suelo sólido:
    // una esfera dinámica que cae sobre él debe quedar apoyada en su superficie.
    let mut world = PhysicsWorld::new();

    let puntos_caja = [
        [-10.0, -0.5, -10.0],
        [10.0, -0.5, -10.0],
        [-10.0, -0.5, 10.0],
        [10.0, -0.5, 10.0],
        [-10.0, 0.5, -10.0],
        [10.0, 0.5, -10.0],
        [-10.0, 0.5, 10.0],
        [10.0, 0.5, 10.0],
    ];

    let bh_suelo = world.create_rigid_body(1, BodyType::Static, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let collider = world.attach_convex_collider(bh_suelo, &puntos_caja, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig { layer: 0, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() }, );
    assert!(collider.is_some());

    let bh_esfera = world.create_rigid_body(2, BodyType::Dynamic, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    world.attach_sphere_collider(bh_esfera, 0.5, &PhysicsMaterial { dynamic_friction: 0.5, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "");

    // Suficientes substeps para que la esfera caiga y se asiente sobre el casco convexo.
    for _ in 0..200 {
        world.step(1.0 / 60.0);
    }

    let transform = world.get_transform(bh_esfera).unwrap();
    let altura_final = transform.position[1];

    // La superficie del "suelo" convexo está en y=0.5, y el radio de la esfera es 0.5,
    // por lo que debe reposar cerca de y=1.0, sin atravesarlo ni quedar flotando.
    assert!(altura_final > 0.9 && altura_final < 1.1);
}




    // ------------------------------------------------------------------
    // Helpers DS-1.5a
    // ------------------------------------------------------------------

    /// Crea un cuerpo con la API de Fase 1. Los dinámicos van con rotaciones
    /// bloqueadas y damping 1.5 para que caigan frenados (lo aplica
    /// create_rigid_body a todo dinámico del mundo).
    fn crear_cuerpo(
        world: &mut PhysicsWorld,
        entidad: u64,
        dinamico: bool,
        pos: [f32; 3],
    ) -> BodyHandle {
        world.create_rigid_body(
            entidad,
            if dinamico { BodyType::Dynamic } else { BodyType::Static },
            pos,
            [0.0, 0.0, 0.0, 1.0],
        )
    }


    #[test]
    fn rueda_sostiene_el_chasis_sobre_el_suelo() {
        let mut world = PhysicsWorld::new();
        let suelo = crear_cuerpo(&mut world, 1, false, [0.0, -0.5, 0.0]);
        world
            .attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .unwrap();
        let chasis = crear_cuerpo(&mut world, 2, true, [0.0, 1.0, 0.0]);
        world
            .attach_box_collider(chasis, [0.8, 0.3, 1.6], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .unwrap();
        world.set_mass(chasis, 200.0);
        // 4 ruedas en las esquinas, centro a 0,35 del suelo al inicio.
        for (i, (x, z)) in [(0.7, 1.2), (-0.7, 1.2), (0.7, -1.2), (-0.7, -1.2)]
            .iter()
            .enumerate()
        {
            let data = WheelData {
                radius: 0.35,
                suspension_distance: 0.3,
                ..WheelData::default()
            };
            assert!(world.register_wheel(10 + i as u64, 2, [*x, 0.65, *z], data));
        }
        assert_eq!(world.wheel_count(), 4);
        for _ in 0..240 {
            world.step(1.0 / 60.0);
        }
        let pos = world.get_transform(chasis).unwrap().position;
        assert!(pos[1] > 0.4 && pos[1] < 1.2, "chasis a y={} (debe flotar sobre la suspensión)", pos[1]);
        assert!(world.wheels.iter().all(|w| w.grounded));
    }

    #[test]
    fn joint_fijo_une_dos_cuerpos() {
        let mut world = PhysicsWorld::new();
        let a = crear_cuerpo(&mut world, 1, true, [0.0, 5.0, 0.0]);
        world
            .attach_box_collider(a, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .unwrap();
        let b = crear_cuerpo(&mut world, 2, true, [1.0, 5.0, 0.0]);
        world
            .attach_box_collider(b, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .unwrap();
        let joint = JointData {
            kind: "Fixed".to_string(),
            anchor: [0.5, 0.0, 0.0],
            connected_anchor: [-0.5, 0.0, 0.0],
            ..JointData::default()
        };
        assert!(world.register_joint(1, Some(2), &joint));
        assert_eq!(world.joint_count(), 1);
        for _ in 0..120 {
            world.step(1.0 / 60.0);
        }
        let pa = world.get_transform(a).unwrap().position;
        let pb = world.get_transform(b).unwrap().position;
        let dist = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2) + (pb[2] - pa[2]).powi(2)).sqrt();
        assert!((dist - 1.0).abs() < 0.15, "distancia entre cuerpos {dist}");
        assert!(pa[1] < 4.0, "deben caer juntos, y={}", pa[1]);
    }

    #[test]
    fn spring_joint_es_fuerza_no_aceleracion() {
        // Regresión DemoFacility: Target con SpringJoint spring=10000,
        // masa 5 y ancla del mundo a 2,87 m. Con el modelo de
        // aceleración de Rapier salía a 1117 m/s en un substep y el
        // siguiente step no volvía. Unity: spring es fuerza (N/m).
        let mut world = PhysicsWorld::new();
        let a = crear_cuerpo(&mut world, 1, true, [4.15, 1.5, -5.576]);
        world
            .attach_box_collider(a, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .unwrap();
        world.set_mass(a, 5.0);
        let joint = JointData {
            kind: "Spring".to_string(),
            anchor: [0.0, 0.25, 0.0],
            connected_anchor: [4.15, 1.75, -8.447],
            auto_configure_connected_anchor: false,
            spring: 10000.0,
            damper: 0.5,
            ..JointData::default()
        };
        assert!(world.register_joint(1, None, &joint));
        let mut vmax = 0.0f32;
        for _ in 0..120 {
            world.step(1.0 / 60.0);
            let v = world.get_linear_velocity(a).unwrap();
            vmax = vmax.max((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        }
        assert!(vmax < 200.0, "velocidad máxima del spring {vmax} m/s");
        let pos = world.get_transform(a).unwrap().position;
        assert!(pos.iter().all(|c| c.is_finite()), "posición no finita {pos:?}");
    }

    /// Lanza un rayo y devuelve la entidad impactada (si la hay).
    fn rayo_entidad(
        world: &mut PhysicsWorld,
        origen: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> Option<u64> {
        world
            .cast_ray(origen, dir, max_dist, 0)
            .map(|hit| hit.entity_id)
    }

    /// Añade a `verts`/`idx` una caja alineada a ejes: 8 vértices y 12 triángulos.
    fn anadir_caja(
        min: [f32; 3],
        max: [f32; 3],
        verts: &mut Vec<[f32; 3]>,
        idx: &mut Vec<[u32; 3]>,
    ) {
        let base = verts.len() as u32;
        verts.extend_from_slice(&[
            [min[0], min[1], min[2]], // 0
            [max[0], min[1], min[2]], // 1
            [max[0], max[1], min[2]], // 2
            [min[0], max[1], min[2]], // 3
            [min[0], min[1], max[2]], // 4
            [max[0], min[1], max[2]], // 5
            [max[0], max[1], max[2]], // 6
            [min[0], max[1], max[2]], // 7
        ]);
        let caras: [[u32; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2], // -Z
            [4, 5, 6],
            [4, 6, 7], // +Z
            [0, 4, 7],
            [0, 7, 3], // -X
            [1, 2, 6],
            [1, 6, 5], // +X
            [0, 1, 5],
            [0, 5, 4], // -Y
            [3, 7, 6],
            [3, 6, 2], // +Y
        ];
        for c in caras {
            idx.push([base + c[0], base + c[1], base + c[2]]);
        }
    }

    /// Canal en U abierto por arriba, a lo largo de Z:
    /// fondo x[-1.2,1.2] y[-0.2,0] + paredes x[±1.0,±1.2] y[0,1], z[-2,2].
    /// 24 vértices y 36 triángulos en total.
    fn canal_en_u() -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let mut verts = Vec::with_capacity(24);
        let mut idx = Vec::with_capacity(36);
        // Fondo
        anadir_caja([-1.2, -0.2, -2.0], [1.2, 0.0, 2.0], &mut verts, &mut idx);
        // Pared izquierda
        anadir_caja([-1.2, 0.0, -2.0], [-1.0, 1.0, 2.0], &mut verts, &mut idx);
        // Pared derecha
        anadir_caja([1.0, 0.0, -2.0], [1.2, 1.0, 2.0], &mut verts, &mut idx);
        assert_eq!(verts.len(), 24);
        assert_eq!(idx.len(), 36);
        (verts, idx)
    }

    // ------------------------------------------------------------------
    // Tests DS-1.5a
    // ------------------------------------------------------------------

    #[test]
    fn offset_dos_esferas_reposa_y_rayo_localiza() {
        let mut world = PhysicsWorld::new();

        // Suelo estático: caja half [10, 0.5, 10] en y = -0.5 (superficie en y = 0).
        let suelo = crear_cuerpo(&mut world, 1, false, [0.0, -0.5, 0.0]);
        world
            .attach_collider_with_config(suelo, ColliderShape::Cuboid {
                    half_extents: [10.0, 0.5, 10.0],
                }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("collider del suelo");

        // Cuerpo dinámico con DOS esferas desplazadas en x.
        let esfera = crear_cuerpo(&mut world, 2, true, [0.0, 3.0, 0.0]);
        world
            .attach_collider_with_config_at(esfera, ColliderShape::Ball { radius: 0.5 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), [-1.2, 0.0, 0.0], "Y")
            .expect("esfera izquierda");
        world
            .attach_collider_with_config_at(esfera, ColliderShape::Ball { radius: 0.5 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), [1.2, 0.0, 0.0], "Y")
            .expect("esfera derecha");

        for _ in 0..300 {
            world.step(1.0 / 60.0);
        }

        // Reposa apoyado en ambas esferas: centro a y ≈ 0.5.
        let y = world.get_transform(esfera).unwrap().position[1];
        assert!((y - 0.5).abs() < 0.1, "y del cuerpo = {y}");

        // Rayo por el centro: pasa entre las dos esferas, NO toca la entidad 2.
        let central = rayo_entidad(&mut world, [0.0, 5.0, 0.0], [0.0, -1.0, 0.0], 10.0);
        assert_ne!(central, Some(2), "el rayo central tocó las esferas: {central:?}");

        // Rayo sobre la esfera derecha: SÍ toca la entidad 2.
        let lateral = rayo_entidad(&mut world, [1.2, 5.0, 0.0], [0.0, -1.0, 0.0], 10.0);
        assert_eq!(lateral, Some(2), "el rayo lateral no tocó las esferas: {lateral:?}");
    }

    #[test]
    fn compuesto_dos_cajas_un_cuerpo_caso_casa() {
        // P3, el caso de la casa: UN cuerpo estático con DOS Box
        // Collider desplazados (las «paredes»). Una bola sobre la
        // segunda caja descansa sobre ELLA (no sobre el origen del
        // cuerpo); una bola en el hueco entre ambas cae al suelo.
        let mut world = PhysicsWorld::new();
        let suelo = crear_cuerpo(&mut world, 1, false, [0.0, -0.5, 0.0]);
        world
            .attach_collider_with_config(suelo, ColliderShape::Cuboid { half_extents: [10.0, 0.5, 10.0] }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("collider del suelo");

        let casa = crear_cuerpo(&mut world, 2, false, [0.0, 0.0, 0.0]);
        for x in [-2.0, 2.0] {
            world
                .attach_collider_with_config_at(casa, ColliderShape::Cuboid { half_extents: [0.5, 1.0, 0.5] }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), [x, 1.0, 0.0], "Y")
                .expect("caja de la casa");
        }

        // Bola sobre la caja derecha: su techo está a y = 2,0; la bola
        // (radio 0,5) descansa con el centro a ≈ 2,5.
        let bola_d = crear_cuerpo(&mut world, 3, true, [2.0, 4.0, 0.0]);
        world
            .attach_collider_with_config(bola_d, ColliderShape::Ball { radius: 0.5 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("bola derecha");
        // Bola en el hueco central: cae al suelo (centro a ≈ 0,5).
        let bola_c = crear_cuerpo(&mut world, 4, true, [0.0, 4.0, 0.0]);
        world
            .attach_collider_with_config(bola_c, ColliderShape::Ball { radius: 0.5 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("bola central");

        for _ in 0..300 {
            world.step(1.0 / 60.0);
        }
        let yd = world.get_transform(bola_d).unwrap().position[1];
        assert!((yd - 2.5).abs() < 0.1, "la bola derecha debía descansar sobre la segunda caja (y≈2,5); está a {yd}");
        let yc = world.get_transform(bola_c).unwrap().position[1];
        assert!((yc - 0.5).abs() < 0.1, "la bola central debía caer al suelo (y≈0,5); está a {yc}");
    }

    #[test]
    fn trimesh_canal_recibe_esfera_en_el_fondo() {
        let mut world = PhysicsWorld::new();

        let (verts, idx) = canal_en_u();

        // Canal estático (UN solo cuerpo con el trimesh completo).
        let canal = crear_cuerpo(&mut world, 1, false, [0.0, 0.0, 0.0]);
        world
            .attach_trimesh_collider(canal, &verts, &idx, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default())
            .expect("trimesh del canal");

        // Esfera dinámica que debe caer DENTRO del canal.
        let esfera = crear_cuerpo(&mut world, 2, true, [0.0, 3.0, 0.0]);
        world
            .attach_collider_with_config(esfera, ColliderShape::Ball { radius: 0.4 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("esfera");

        for _ in 0..300 {
            world.step(1.0 / 60.0);
        }

        let pos = world.get_transform(esfera).unwrap().position;
        assert!((pos[1] - 0.4).abs() < 0.1, "la esfera no reposa en el fondo: y = {}", pos[1]);
        assert!(pos[0].abs() < 0.3, "la esfera se salió del canal: x = {}", pos[0]);
    }

    #[test]
    fn hull_del_canal_deja_la_esfera_sobre_el_borde() {
        let mut world = PhysicsWorld::new();

        let (verts, _idx) = canal_en_u();

        // Mismo canal, pero como nube de puntos convexa: el hull cierra la boca a y = 1.
        let canal = crear_cuerpo(&mut world, 1, false, [0.0, 0.0, 0.0]);
        world
            .attach_convex_collider(canal, &verts, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default())
            .expect("hull del canal");

        let esfera = crear_cuerpo(&mut world, 2, true, [0.0, 3.0, 0.0]);
        world
            .attach_collider_with_config(esfera, ColliderShape::Ball { radius: 0.4 }, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), )
            .expect("esfera");

        for _ in 0..300 {
            world.step(1.0 / 60.0);
        }

        // Contraste clave: con hull la esfera NO entra, reposa sobre la tapa a y ≈ 1.4.
        let pos = world.get_transform(esfera).unwrap().position;
        assert!(
            (pos[1] - 1.4).abs() < 0.15,
            "la esfera no reposa sobre el hull: y = {}",
            pos[1]
        );
    }

    #[test]
    fn trimesh_degenerado_devuelve_none() {
        let mut world = PhysicsWorld::new();

        let cuerpo = crear_cuerpo(&mut world, 1, false, [0.0, 0.0, 0.0]);

        // Índices que referencian vértices inexistentes -> Err en Rapier -> None.
        let verts = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let idx = vec![[0u32, 1u32, 7u32]];

        let resultado =
            world.attach_trimesh_collider(cuerpo, &verts, &idx, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default());
        assert!(resultado.is_none(), "un trimesh inválido debe devolver None");

        // Caso adicional: todos los vértices idénticos (malla degenerada).
        let verts_rep = vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let idx_rep = vec![[0u32, 1u32, 2u32]];
        let resultado_rep = world.attach_trimesh_collider(cuerpo, &verts_rep, &idx_rep, &PhysicsMaterial { dynamic_friction: 0.8, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", ColliderConfig::default(), );
        assert!(resultado_rep.is_none(), "una malla degenerada debe devolver None");
    }


    /// Puerta multinúcleo (Fase B): determinismo entre ejecuciones.
    /// 10 mundos idénticos (pila de cajas + una bola, una sola isla
    /// grande de contactos) corren 600 pasos; el hash de los bits de
    /// posiciones y velocidades finales debe ser idéntico en los 10.
    /// Con la feature `parallel` esto valida que el solver paralelo
    /// no introduce deriva entre ejecuciones en esta escena.
    #[test]
    fn determinismo_entre_ejecuciones_x10() {
        fn correr() -> u64 {
            let (mut world, _suelo) = mundo_con_suelo();
            let mut cuerpos = Vec::new();
            let mut id = 100u64;
            for x in 0..3 {
                for z in 0..2 {
                    for y in 0..2 {
                        id += 1;
                        let b = world.create_rigid_body(
                            id,
                            BodyType::Dynamic,
                            [x as f32 * 1.1 - 1.1, 2.0 + y as f32 * 1.05, z as f32 * 1.1 - 0.55],
                            [0.0, 0.0, 0.0, 1.0],
                        );
                        world
                            .attach_box_collider(b, [0.5, 0.5, 0.5], &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
                            .expect("collider caja");
                        cuerpos.push(b);
                    }
                }
            }
            id += 1;
            let bola = world.create_rigid_body(id, BodyType::Dynamic, [0.0, 6.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
            world
                .attach_collider(bola, ColliderShape::Ball { radius: 0.5 }, &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "")
                .expect("collider bola");
            cuerpos.push(bola);
            asentar(&mut world, 600);
            let mut hash: u64 = 0xcbf29ce484222325;
            for b in &cuerpos {
                let t = world.get_transform(*b).expect("transform");
                let v = world.get_linear_velocity(*b).expect("velocidad");
                for x in t.position.iter().chain(v.iter()) {
                    for byte in x.to_bits().to_le_bytes() {
                        hash ^= byte as u64;
                        hash = hash.wrapping_mul(0x100000001b3);
                    }
                }
            }
            hash
        }
        let referencia = correr();
        for _ in 1..10 {
            assert_eq!(correr(), referencia);
        }
    }

    /// Puerta multinúcleo (Fase B): la secuencia de ContactEvent que
    /// ve C# debe ser idéntica entre ejecuciones aunque la narrow
    /// phase emita en paralelo. Escena con entidades multi-collider
    /// (el caso del Enter/Exit espurio): dos cuerpos con dos
    /// colliders cada uno caen sobre el suelo y luego se retira uno
    /// (Exit). 20 mundos frescos, secuencias idénticas.
    #[test]
    fn secuencia_de_eventos_identica_x20() {
        fn correr() -> Vec<(u64, u64, u8, bool, u64)> {
            let (mut world, _suelo) = mundo_con_suelo();
            let cfg = ColliderConfig::default();
            let mut cuerpos = Vec::new();
            for (n, x) in [(200u64, -2.0f32), (300u64, 2.0f32)] {
                let b = world.create_rigid_body(n, BodyType::Dynamic, [x, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
                for dx in [-0.6f32, 0.6] {
                    world
                        .attach_collider_with_config_at(b, ColliderShape::Cuboid { half_extents: [0.5, 0.5, 0.5] }, &PhysicsMaterial { dynamic_friction: 0.9, bounciness: 0.0, ..PhysicsMaterial::PROJECT_DEFAULT }, "", cfg, [dx, 0.0, 0.0], "Y")
                        .expect("collider offset");
                }
                cuerpos.push(b);
            }
            let mut secuencia = Vec::new();
            for paso in 0..240 {
                world.step(1.0 / 60.0);
                if paso == 150 {
                    world.remove_rigid_body(cuerpos[0]);
                }
                for ev in world.drain_contact_events() {
                    let kind = match ev.kind {
                        ContactKind::Enter => 0u8,
                        ContactKind::Exit => 1u8,
                    };
                    secuencia.push((ev.a, ev.b, kind, ev.is_trigger, ev.step));
                }
            }
            secuencia
        }
        let referencia = correr();
        assert!(!referencia.is_empty());
        for _ in 1..20 {
            assert_eq!(correr(), referencia);
        }
    }

    fn comprobar_material(
        world: &PhysicsWorld,
        body: BodyHandle,
        esperado: (f32, f32),
        contexto: &str,
    ) {
        let valores = world.collider_friction_restitution(body);
        assert_eq!(valores.len(), 1, "{contexto}: el cuerpo debe tener un collider");
        let tolerancia = 1.0e-6;
        assert!(
            (valores[0].0 - esperado.0).abs() <= tolerancia,
            "{contexto}: fricción esperada {}, obtenida {}",
            esperado.0,
            valores[0].0
        );
        assert!(
            (valores[0].1 - esperado.1).abs() <= tolerancia,
            "{contexto}: restitución esperada {}, obtenida {}",
            esperado.1,
            valores[0].1
        );
    }

    #[test]
    fn refresco_solo_afecta_a_los_que_referencian() {
        let mut world = PhysicsWorld::default();
        let material_inicial = material(1.0, 0.0);

        let cuerpo_a = crear_cuerpo(&mut world, 1, true, [0.0, 5.0, 0.0]);
        let collider_a = world
            .attach_box_collider(
                cuerpo_a,
                [0.5, 0.5, 0.5],
                &material_inicial,
                "materials/hielo",
            )
            .expect("debe crearse el collider de A");

        let cuerpo_b = crear_cuerpo(&mut world, 2, true, [3.0, 5.0, 0.0]);
        let collider_b = world
            .attach_box_collider(
                cuerpo_b,
                [0.5, 0.5, 0.5],
                &material_inicial,
                "materials/roca",
            )
            .expect("debe crearse el collider de B");

        let cuerpo_c = crear_cuerpo(&mut world, 3, true, [6.0, 5.0, 0.0]);
        let collider_c = world
            .attach_box_collider(cuerpo_c, [0.5, 0.5, 0.5], &material_inicial, "")
            .expect("debe crearse el collider de C");

        let id_a = world.collider_material_id(collider_a);
        let id_b = world.collider_material_id(collider_b);
        let id_c = world.collider_material_id(collider_c);

        let actualizados = world.refresh_asset("materials/hielo", &material(0.25, 0.5));
        assert_eq!(
            actualizados, 1,
            "solo el collider que referencia materials/hielo debe actualizarse"
        );

        comprobar_material(&world, cuerpo_a, (0.25, 0.5), "A tras refrescar hielo");
        comprobar_material(&world, cuerpo_b, (1.0, 0.0), "B tras refrescar hielo");
        comprobar_material(&world, cuerpo_c, (1.0, 0.0), "C tras refrescar hielo");

        assert_eq!(
            world.collider_material_id(collider_a),
            id_a,
            "el MaterialId de A no debe cambiar al refrescar"
        );
        assert_eq!(
            world.collider_material_id(collider_b),
            id_b,
            "el MaterialId de B no debe cambiar al refrescar"
        );
        assert_eq!(
            world.collider_material_id(collider_c),
            id_c,
            "el MaterialId de C no debe cambiar al refrescar"
        );

        let actualizados = world.refresh_asset("materials/inexistente", &material(0.1, 0.1));
        assert_eq!(
            actualizados, 0,
            "una referencia desconocida no debe actualizar ningún collider"
        );

        comprobar_material(&world, cuerpo_a, (0.25, 0.5), "A tras referencia inexistente");
        comprobar_material(&world, cuerpo_b, (1.0, 0.0), "B tras referencia inexistente");
        comprobar_material(&world, cuerpo_c, (1.0, 0.0), "C tras referencia inexistente");

        assert_eq!(world.collider_material_id(collider_a), id_a);
        assert_eq!(world.collider_material_id(collider_b), id_b);
        assert_eq!(world.collider_material_id(collider_c), id_c);
    }

    #[test]
    fn refresh_asset_actualiza_dos_colliders_compartidos() {
        let mut world = PhysicsWorld::new();

        let material_inicial = material(1.0, 0.0);

        let cuerpo_1 = crear_cuerpo(&mut world, 1, true, [0.0, 1.0, 0.0]);
        let collider_1 = world
            .attach_box_collider(
                cuerpo_1,
                [0.5, 0.5, 0.5],
                &material_inicial,
                "materials/hielo",
            )
            .expect("collider de hielo 1");

        let cuerpo_2 = crear_cuerpo(&mut world, 2, true, [2.0, 1.0, 0.0]);
        let collider_2 = world
            .attach_box_collider(
                cuerpo_2,
                [0.5, 0.5, 0.5],
                &material_inicial,
                "materials/hielo",
            )
            .expect("collider de hielo 2");

        let cuerpo_3 = crear_cuerpo(&mut world, 3, true, [4.0, 1.0, 0.0]);
        let _collider_3 = world
            .attach_box_collider(
                cuerpo_3,
                [0.5, 0.5, 0.5],
                &material_inicial,
                "materials/roca",
            )
            .expect("collider de roca");

        let id_1_antes = world.collider_material_id(collider_1);
        let id_2_antes = world.collider_material_id(collider_2);

        let actualizados = world.refresh_asset("materials/hielo", &material(0.25, 0.5));
        assert_eq!(
            actualizados, 2,
            "el refresco debe actualizar exactamente los dos colliders compartidos de hielo"
        );

        comprobar_material(
            &world,
            cuerpo_1,
            (0.25, 0.5),
            "el cuerpo 1 debe usar los valores refrescados de hielo",
        );
        comprobar_material(
            &world,
            cuerpo_2,
            (0.25, 0.5),
            "el cuerpo 2 debe usar los valores refrescados de hielo",
        );
        comprobar_material(
            &world,
            cuerpo_3,
            (1.0, 0.0),
            "el cuerpo de roca no debe cambiar con el refresco de hielo",
        );

        assert_eq!(
            world.collider_material_id(collider_1),
            id_1_antes,
            "el id estable por referencia no debe cambiar para el collider de hielo 1"
        );
        assert_eq!(
            world.collider_material_id(collider_2),
            id_2_antes,
            "el id estable por referencia no debe cambiar para el collider de hielo 2"
        );
    }

    #[test]
    fn cuerpo_con_legado_usa_sus_valores_efectivos() {
        let mut world = PhysicsWorld::new();
        let cuerpo = crear_cuerpo(&mut world, 1, true, [0.0, 1.0, 0.0]);

        let material_legado = material(0.1, 0.6);
        let _collider = world
            .attach_box_collider(
                cuerpo,
                [0.5, 0.5, 0.5],
                &material_legado,
                "",
            )
            .expect("collider con material de legado");

        let efectivos = world.collider_friction_restitution(cuerpo);
        assert_eq!(
            efectivos,
            vec![(0.1, 0.6)],
            "Play debe usar los valores efectivos del material de legado, no el defecto del proyecto (0.7, 0.05)"
        );

        comprobar_material(
            &world,
            cuerpo,
            (0.1, 0.6),
            "el cuerpo autorado con legado debe conservar sus valores efectivos",
        );
    }

    /// E6: el cfg del collider de malla manda: con `is_trigger` la lámina
    /// convexa deja pasar; sin él, detiene. Es el comportamiento que el
    /// campo `mesh_collider_is_trigger` produce al llegar al mundo.
    #[test]
    fn mesh_trigger_deja_pasar_y_solido_detiene() {
        fn montar(is_trigger: bool) -> (PhysicsWorld, BodyHandle) {
            let mut world = PhysicsWorld::default();
            let mat = material(0.5, 0.0);
            let centro = [0.0f32, 1.0, 0.0];
            let half = [2.0f32, 0.1, 2.0];
            let mut puntos: Vec<[f32; 3]> = Vec::with_capacity(8);
            for &sx in &[-1.0f32, 1.0] {
                for &sy in &[-1.0f32, 1.0] {
                    for &sz in &[-1.0f32, 1.0] {
                        puntos.push([
                            centro[0] + sx * half[0],
                            centro[1] + sy * half[1],
                            centro[2] + sz * half[2],
                        ]);
                    }
                }
            }
            let lamina = crear_cuerpo(&mut world, 1, false, [0.0, 0.0, 0.0]);
            let cfg = ColliderConfig { is_trigger, ..Default::default() };
            assert!(
                world
                    .attach_convex_collider(lamina, &puntos, &mat, "lamina", cfg)
                    .is_some(),
                "no se pudo adjuntar el collider convexo de la lámina"
            );
            let caja = crear_cuerpo(&mut world, 2, true, [0.0, 3.0, 0.0]);
            assert!(
                world
                    .attach_box_collider(caja, [0.3, 0.3, 0.3], &mat, "caja")
                    .is_some(),
                "no se pudo adjuntar la caja"
            );
            (world, caja)
        }

        // Lámina sólida: la caja se apoya en y = 1.0 + 0.1 + 0.3 = 1.4.
        let (mut world, caja) = montar(false);
        for _ in 0..240 {
            world.step(1.0 / 60.0);
        }
        let y = world.get_transform(caja).expect("transform de la caja").position[1];
        assert!((y - 1.4).abs() < 0.05, "con lámina sólida la caja debe quedar en y ≈ 1.4, pero y = {y}");

        // Lámina trigger: la caja la atraviesa y sigue cayendo.
        let (mut world, caja) = montar(true);
        for _ in 0..240 {
            world.step(1.0 / 60.0);
        }
        let y = world.get_transform(caja).expect("transform de la caja").position[1];
        assert!(y < 0.5, "con lámina trigger la caja debe atravesarla y caer, pero y = {y}");
    }

    /// E5: la dirección de la cápsula manda en la física por el camino
    /// real (`attach_collider_with_config_at` con `direction`). Sobre un
    /// suelo plano con la cara superior en y=0, la cápsula de
    /// half_height 0.5 y radio 0.3 reposa con el centro a 0.8 si va en Y
    /// (de pie) y a 0.3 si va en X o en Z (tumbada). Este test es el que
    /// dirime la coherencia en Play del §8 de E5 sin geometría de escena
    /// de por medio.
    #[test]
    fn capsula_segun_direccion_reposa_a_su_altura() {
        for (direccion, altura_esperada) in [("Y", 0.8), ("X", 0.3), ("Z", 0.3)] {
            let mut world = PhysicsWorld::default();
            let suelo = crear_cuerpo(&mut world, 20, false, [0.0, -0.5, 0.0]);
            world
                .attach_box_collider(suelo, [5.0, 0.5, 5.0], &material(0.7, 0.0), "")
                .expect("collider del suelo");
            let cuerpo = crear_cuerpo(&mut world, 21, true, [0.0, 1.2, 0.0]);
            world
                .attach_collider_with_config_at(
                    cuerpo,
                    ColliderShape::Capsule { half_height: 0.5, radius: 0.3 },
                    &material(0.7, 0.0),
                    "",
                    ColliderConfig::default(),
                    [0.0, 0.0, 0.0],
                    direccion,
                )
                .expect("collider de la cápsula");
            for _ in 0..240 {
                world.step(1.0 / 60.0);
            }
            let pos = world
                .get_transform(cuerpo)
                .expect("transform de la cápsula")
                .position;
            assert!(
                (pos[1] - altura_esperada).abs() < 0.05,
                "direction {direccion}: centro en reposo {}, esperado ≈{altura_esperada}",
                pos[1]
            );
        }
    }

    #[test]
    fn caja_en_rampa_se_desliza_tras_refrescar() {
        // Con Average, la primera fase usa fricción 1.0 > tan(30°) y la segunda
        // usa 0.5 < tan(30°), por lo que se conserva la estructura de dos fases.
        let mut world = PhysicsWorld::default();

        let rampa = world.create_rigid_body(
            10,
            BodyType::Static,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, -0.258_819, 0.965_926],
        );
        world
            .attach_box_collider(
                rampa,
                [5.0, 0.5, 5.0],
                &material(1.0, 0.0),
                "materials/rampa",
            )
            .expect("debe crearse el collider de la rampa");

        let caja = crear_cuerpo(&mut world, 11, true, [0.51, 0.884, 0.0]);
        let collider_caja = world
            .attach_box_collider(
                caja,
                [0.5, 0.5, 0.5],
                &material(1.0, 0.0),
                "materials/hielo",
            )
            .expect("debe crearse el collider de la caja");
        let handle_antes = collider_caja;
        let material_id_antes = world.collider_material_id(collider_caja);

        // Dejamos asentar el contacto antes de tomar la referencia de desplazamiento.
        for _ in 0..60 {
            world.step(1.0 / 60.0);
        }
        let posicion_asentada = world
            .get_transform(caja)
            .expect("debe existir la transformación asentada de la caja")
            .position;

        for _ in 0..120 {
            world.step(1.0 / 60.0);
        }
        let posicion_alta_friccion = world
            .get_transform(caja)
            .expect("debe existir la transformación de la caja tras la primera fase")
            .position;

        let desplazamiento_x = posicion_alta_friccion[0] - posicion_asentada[0];
        let desplazamiento_z = posicion_alta_friccion[2] - posicion_asentada[2];
        let desplazamiento_horizontal = desplazamiento_x.hypot(desplazamiento_z);
        assert!(
            desplazamiento_horizontal < 0.05,
            "con fricción alta la caja no debe deslizarse: desplazamiento horizontal {desplazamiento_horizontal}"
        );

        let actualizados = world.refresh_asset("materials/hielo", &material(0.0, 0.0));
        assert_eq!(
            actualizados, 1,
            "el refresco debe actualizar únicamente el collider de la caja"
        );

        for _ in 0..120 {
            world.step(1.0 / 60.0);
        }
        let posicion_baja_friccion = world
            .get_transform(caja)
            .expect("debe existir la transformación de la caja tras la segunda fase")
            .position;

        let delta = [
            posicion_baja_friccion[0] - posicion_alta_friccion[0],
            posicion_baja_friccion[1] - posicion_alta_friccion[1],
            posicion_baja_friccion[2] - posicion_alta_friccion[2],
        ];
        let desplazamiento_pendiente =
            delta[0] * 0.866_025_4 + delta[1] * -0.5;
        assert!(
            desplazamiento_pendiente > 0.3,
            "con fricción baja la caja debe deslizarse por la pendiente: desplazamiento {desplazamiento_pendiente}"
        );

        assert_eq!(
            collider_caja, handle_antes,
            "el refresco no debe sustituir el handle del collider"
        );
        assert_eq!(
            world.collider_material_id(collider_caja),
            material_id_antes,
            "el refresco debe conservar el MaterialId del collider"
        );
    }
    #[test]
    fn apply_character_material_mapea_campos_nombrados() {
        use glass_core::physics_material::PhysicsMaterial;

        let mut world = PhysicsWorld::new();
        let cfg = crate::character::CharacterConfig {
            radius: 0.4,
            height: 1.6,
            skin: 0.02,
            step_offset: 0.3,
            slope_limit_deg: 45.0,
            snap: 0.2,
        };
        assert!(world.create_character(777, [0.0, 0.0, 0.0], cfg));

        let material = PhysicsMaterial {
            dynamic_friction: 0.3,
            bounciness: 0.8,
            ..PhysicsMaterial::PROJECT_DEFAULT
        };
        assert!(world.apply_character_material(777, &material));
        assert_eq!(world.get_character_material(777), Some((0.3, 0.8)));
        assert_eq!(
            world.character_collider_friction_restitution(777),
            Some((0.3, 0.8))
        );

        let invalido = PhysicsMaterial {
            dynamic_friction: -0.5,
            ..PhysicsMaterial::PROJECT_DEFAULT
        };
        assert!(!world.apply_character_material(777, &invalido));
        assert_eq!(world.get_character_material(777), Some((0.3, 0.8)));
        assert_eq!(
            world.character_collider_friction_restitution(777),
            Some((0.3, 0.8))
        );
    }

    fn config_dorada_cc() -> crate::character::CharacterConfig {
        crate::character::CharacterConfig {
            radius: 0.4,
            height: 1.6,
            skin: 0.02,
            step_offset: 0.3,
            slope_limit_deg: 45.0,
            snap: 0.2,
        }
    }

    fn afirmar_material_cc(material: &PhysicsMaterial, dinamica: f32, restitucion: f32) {
        assert!(
            (material.dynamic_friction - dinamica).abs() < 1e-6,
            "dynamic_friction esperada {} pero se obtuvo {}",
            dinamica, material.dynamic_friction
        );
        assert!(
            (material.bounciness - restitucion).abs() < 1e-6,
            "bounciness esperada {} pero se obtuvo {}",
            restitucion, material.bounciness
        );
    }

    #[test]
    fn cc_nuevo_recibe_project_default_via_fallback() {
        let mut world = PhysicsWorld::new();
        assert!(
            world.create_character(42, [0.0, 0.0, 0.0], config_dorada_cc()),
            "el personaje 42 debería crearse correctamente"
        );

        let material = glass_core::PhysicsData::default().body_fallback_material();
        afirmar_material_cc(&material, 0.7, 0.05);

        assert!(
            world.apply_character_material(42, &material),
            "apply_character_material(42) debería devolver true para un personaje existente"
        );
        assert_eq!(
            world.get_character_material(42),
            Some((0.7, 0.05)),
            "el personaje 42 debería tener (0.7, 0.05) por el material de reserva del proyecto"
        );
        assert_eq!(
            world.character_collider_friction_restitution(42),
            Some((0.7, 0.05)),
            "el collider Rapier del personaje 42 debería reflejar (0.7, 0.05)"
        );
    }

    #[test]
    fn cc_con_legado_aplica_su_legado_via_fallback() {
        let mut world = PhysicsWorld::new();
        assert!(
            world.create_character(43, [0.0, 0.0, 0.0], config_dorada_cc()),
            "el personaje 43 debería crearse correctamente"
        );

        let data = glass_core::PhysicsData {
            legacy_friction: Some(0.3),
            legacy_restitution: Some(0.8),
            ..Default::default()
        };
        let material = data.body_fallback_material();
        afirmar_material_cc(&material, 0.3, 0.8);

        assert!(
            world.apply_character_material(43, &material),
            "apply_character_material(43) debería devolver true para un personaje existente"
        );
        assert_eq!(
            world.get_character_material(43),
            Some((0.3, 0.8)),
            "una escena vieja debe conservar su legado exacto (0.3, 0.8) en el personaje 43"
        );
        assert_eq!(
            world.character_collider_friction_restitution(43),
            Some((0.3, 0.8)),
            "el collider Rapier del personaje 43 debería reflejar el legado exacto (0.3, 0.8)"
        );
    }

    #[test]
    fn apply_character_material_entidad_inexistente_devuelve_false() {
        let mut world = PhysicsWorld::new();
        assert!(
            !world.apply_character_material(9999, &PhysicsMaterial::PROJECT_DEFAULT),
            "apply_character_material(9999) debería devolver false si no existe el personaje"
        );
        assert_eq!(
            world.get_character_material(9999),
            None,
            "el personaje 9999 no existe y su material debe ser None"
        );
    }

    // ── Fachada de física: gravedad, matriz de capas, enabled, consultas ──

    fn caja_en_capa(
        world: &mut PhysicsWorld,
        entidad: u64,
        dinamico: bool,
        pos: [f32; 3],
        capa: u32,
    ) -> BodyHandle {
        let body = crear_cuerpo(world, entidad, dinamico, pos);
        world
            .attach_box_collider_with_config(
                body,
                [0.5, 0.5, 0.5],
                &PhysicsMaterial::PROJECT_DEFAULT,
                "",
                ColliderConfig {
                    layer: capa as u8,
                    mask: u32::MAX,
                    is_trigger: false,
                    ..ColliderConfig::default()
                },
            )
            .expect("collider caja");
        body
    }

    #[test]
    fn gravedad_round_trip_y_rechaza_no_finitos() {
        let mut world = PhysicsWorld::new();
        assert_eq!(world.gravity(), [0.0, -9.81, 0.0]);
        assert!(world.set_gravity([1.0, -3.7, 0.5]));
        assert_eq!(world.gravity(), [1.0, -3.7, 0.5]);
        assert!(!world.set_gravity([f32::NAN, 0.0, 0.0]));
        assert_eq!(world.gravity(), [1.0, -3.7, 0.5], "un NaN no toca la gravedad");
    }

    #[test]
    fn gravedad_cero_no_hace_caer_y_la_inversa_sube() {
        let mut world = PhysicsWorld::new();
        assert!(world.set_gravity([0.0, 0.0, 0.0]));
        let quieta = caja_en_capa(&mut world, 1, true, [0.0, 5.0, 0.0], 0);
        asentar(&mut world, 60);
        let t = world.get_transform(quieta).expect("transform");
        assert!((t.position[1] - 5.0).abs() < 0.01, "sin gravedad no cae: {}", t.position[1]);

        assert!(world.set_gravity([0.0, 9.81, 0.0]));
        asentar(&mut world, 60);
        let t = world.get_transform(quieta).expect("transform");
        assert!(t.position[1] > 6.0, "con gravedad inversa sube: {}", t.position[1]);
    }

    #[test]
    fn matriz_ignore_layer_es_simetrica_y_valida_capas() {
        let mut world = PhysicsWorld::new();
        assert!(!world.get_ignore_layer_collision(1, 2));
        assert!(world.set_ignore_layer_collision(1, 2, true));
        assert!(world.get_ignore_layer_collision(1, 2));
        assert!(world.get_ignore_layer_collision(2, 1), "simétrica");
        assert!(!world.get_ignore_layer_collision(1, 3));
        assert!(world.set_ignore_layer_collision(2, 1, false));
        assert!(!world.get_ignore_layer_collision(1, 2));
        assert!(!world.set_ignore_layer_collision(32, 1, true), "capa fuera de rango");
        assert!(!world.get_ignore_layer_collision(32, 1));
        assert!(world.set_ignore_layer_collision(5, 5, true), "una capa consigo misma");
        assert!(world.get_ignore_layer_collision(5, 5));
    }

    #[test]
    fn capas_ignoradas_se_atraviesan_y_al_designorar_vuelven_a_chocar() {
        // Suelo en capa 2, caja dinámica en capa 1: con la matriz
        // ignorando 1↔2 la caja atraviesa el suelo; sin ignorar, descansa.
        let mut world = PhysicsWorld::new();
        let suelo = crear_cuerpo(&mut world, 10, false, [0.0, -0.5, 0.0]);
        world
            .attach_box_collider_with_config(
                suelo,
                [10.0, 0.5, 10.0],
                &PhysicsMaterial::PROJECT_DEFAULT,
                "",
                ColliderConfig { layer: 2u8, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() },
            )
            .expect("collider suelo");
        let caja = caja_en_capa(&mut world, 20, true, [0.0, 2.0, 0.0], 1);

        assert!(world.set_ignore_layer_collision(1, 2, true));
        asentar(&mut world, 120);
        let t = world.get_transform(caja).expect("transform caja");
        assert!(t.position[1] < -1.0, "debía atravesar el suelo ignorado: {}", t.position[1]);

        // Mundo nuevo sin ignorar: descansa sobre el suelo (centro a 0,5).
        let mut world2 = PhysicsWorld::new();
        let suelo2 = crear_cuerpo(&mut world2, 10, false, [0.0, -0.5, 0.0]);
        world2
            .attach_box_collider_with_config(
                suelo2,
                [10.0, 0.5, 10.0],
                &PhysicsMaterial::PROJECT_DEFAULT,
                "",
                ColliderConfig { layer: 2u8, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() },
            )
            .expect("collider suelo");
        let caja2 = caja_en_capa(&mut world2, 20, true, [0.0, 2.0, 0.0], 1);
        asentar(&mut world2, 180);
        let t2 = world2.get_transform(caja2).expect("transform caja2");
        assert!((t2.position[1] - 0.5).abs() < 0.05, "debía descansar a 0,5: {}", t2.position[1]);
    }

    #[test]
    fn collider_deshabilitado_no_se_ve_ni_sostiene() {
        let mut world = PhysicsWorld::new();
        let suelo = crear_cuerpo(&mut world, 10, false, [0.0, -0.5, 0.0]);
        world
            .attach_box_collider(suelo, [10.0, 0.5, 10.0], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .expect("collider suelo");

        assert_eq!(world.colliders_enabled(10), Some(true));
        assert_eq!(world.colliders_enabled(999), None, "sin cuerpo: None");
        assert!(rayo_entidad(&mut world, [0.0, 5.0, 0.0], [0.0, -1.0, 0.0], 20.0) == Some(10));

        assert!(world.set_colliders_enabled(10, false));
        assert_eq!(world.colliders_enabled(10), Some(false));
        assert_eq!(
            rayo_entidad(&mut world, [0.0, 5.0, 0.0], [0.0, -1.0, 0.0], 20.0),
            None,
            "el rayo atraviesa el suelo deshabilitado"
        );
        assert!(
            world.overlap_sphere([0.0, 0.0, 0.0], 2.0, u32::MAX, 0).is_empty(),
            "el solape ignora el suelo deshabilitado"
        );

        // Una caja cae a través del suelo deshabilitado.
        let caja = caja_en_capa(&mut world, 20, true, [0.0, 2.0, 0.0], 0);
        asentar(&mut world, 120);
        let t = world.get_transform(caja).expect("transform caja");
        assert!(t.position[1] < -1.0, "debía caer a través: {}", t.position[1]);

        // Rehabilitar devuelve la visibilidad a las consultas.
        assert!(world.set_colliders_enabled(10, true));
        assert_eq!(world.colliders_enabled(10), Some(true));
        assert!(rayo_entidad(&mut world, [0.0, 5.0, 0.0], [0.0, -1.0, 0.0], 20.0) == Some(10));
        assert!(!world.set_colliders_enabled(999, true), "entidad sin cuerpo: false");
    }

    #[test]
    fn cast_ray_all_ordenado_y_respeta_mascara() {
        let mut world = PhysicsWorld::new();
        caja_en_capa(&mut world, 1, false, [0.0, 0.0, 5.0], 0);
        caja_en_capa(&mut world, 2, false, [0.0, 0.0, 10.0], 1);
        caja_en_capa(&mut world, 3, false, [0.0, 0.0, 15.0], 0);

        let hits = world.cast_ray_all([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0, u32::MAX, 0);
        let ids: Vec<u64> = hits.iter().map(|h| h.entity_id).collect();
        assert_eq!(ids, vec![1, 2, 3], "tres impactos ordenados por distancia");
        assert!(hits[0].distance < hits[1].distance && hits[1].distance < hits[2].distance);
        assert!((hits[0].distance - 4.5).abs() < 0.01, "cara a 4,5: {}", hits[0].distance);

        // Máscara solo capa 0: la caja de capa 1 desaparece.
        let hits = world.cast_ray_all([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0, 1, 0);
        let ids: Vec<u64> = hits.iter().map(|h| h.entity_id).collect();
        assert_eq!(ids, vec![1, 3]);

        // Distancia máxima corta el alcance.
        let hits = world.cast_ray_all([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 6.0, u32::MAX, 0);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn raycast_triggers_origen_dentro_y_backfaces() {
        let mut world = PhysicsWorld::new();
        // Trigger en z=5, sólido en z=10.
        let bt = crear_cuerpo(&mut world, 1, false, [0.0, 0.0, 5.0]);
        world.attach_box_collider_with_config(bt, [0.5, 0.5, 0.5],
            &PhysicsMaterial::PROJECT_DEFAULT, "",
            ColliderConfig { layer: 0, mask: u32::MAX, is_trigger: true, ..ColliderConfig::default() }).expect("trigger");
        caja_en_capa(&mut world, 2, false, [0.0, 0.0, 10.0], 0);
        let o = [0.0, 0.0, 0.0]; let d = [0.0, 0.0, 1.0];
        // Sin triggers: gana el sólido; con triggers: el trigger.
        let h = world.cast_ray_masked_opts(o, d, 100.0, u32::MAX, 0,
            QueryOptions { hit_triggers: false, hit_backfaces: false }).expect("solido");
        assert_eq!(h.entity_id, 2);
        let h = world.cast_ray_masked_opts(o, d, 100.0, u32::MAX, 0,
            QueryOptions { hit_triggers: true, hit_backfaces: false }).expect("trigger");
        assert_eq!(h.entity_id, 1);
        // Origen dentro del sólido (z=10): Unity no lo detecta.
        let h = world.cast_ray_masked([0.0, 0.0, 10.0], d, 100.0, u32::MAX, 0);
        assert!(h.is_none(), "origen dentro no detecta: {h:?}");
        // Overlap con/sin triggers.
        let ids = world.overlap_sphere_opts([0.0, 0.0, 5.0], 1.0, u32::MAX, 0,
            QueryOptions { hit_triggers: false, hit_backfaces: false });
        assert!(!ids.contains(&1));
        let ids = world.overlap_sphere_opts([0.0, 0.0, 5.0], 1.0, u32::MAX, 0,
            QueryOptions { hit_triggers: true, hit_backfaces: false });
        assert!(ids.contains(&1));
    }

    #[test]
    fn raycast_trimesh_backface_barycentric_triangle_index() {
        let mut world = PhysicsWorld::new();
        let body = crear_cuerpo(&mut world, 7, false, [0.0, 0.0, 5.0]);
        // Triángulo en plano z=0 local, normal +Z (visto desde -Z es frontal
        // para un rayo +Z... la normal geométrica apunta -Z con este orden:
        // se comprueba el comportamiento con ambas opciones).
        let verts = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        world.attach_trimesh_collider(body, &verts, &[[0, 1, 2]],
            &PhysicsMaterial::PROJECT_DEFAULT, "",
            ColliderConfig { layer: 0, mask: u32::MAX, is_trigger: false, ..ColliderConfig::default() }).expect("trimesh");
        let o = [0.0, 0.0, 0.0]; let d = [0.0, 0.0, 1.0];
        let sin = world.cast_ray_masked_opts(o, d, 100.0, u32::MAX, 0,
            QueryOptions { hit_triggers: false, hit_backfaces: false });
        let con = world.cast_ray_masked_opts(o, d, 100.0, u32::MAX, 0,
            QueryOptions { hit_triggers: false, hit_backfaces: true })
            .expect("con backfaces siempre hay impacto");
        assert_eq!(con.entity_id, 7);
        assert_eq!(con.triangle_index, 0);
        let suma: f32 = con.barycentric.iter().sum();
        assert!((suma - 1.0).abs() < 0.01, "baricentricas suman 1: {:?}", con.barycentric);
        // Una de las dos configuraciones es la frontal; la otra debe
        // diferir solo si el impacto era backface.
        if let Some(sin) = sin {
            assert_eq!(sin.triangle_index, 0);
        }
    }

    #[test]
    fn cast_forma_esfera_capsula_caja_y_todas() {
        let mut world = PhysicsWorld::new();
        caja_en_capa(&mut world, 1, false, [0.0, 0.0, 5.0], 0);
        caja_en_capa(&mut world, 2, false, [0.0, 0.0, 10.0], 0);

        // Esfera r=0,5 desde el origen hacia +Z: toca la primera caja
        // (cara a 4,5) cuando su centro avanza 4,0.
        let esfera = FormaBarrido::Esfera { centro: [0.0, 0.0, 0.0], radio: 0.5 };
        let hit = world
            .cast_forma(&esfera, [0.0, 0.0, 1.0], 100.0, u32::MAX, 0)
            .expect("impacto esfera");
        assert_eq!(hit.entity_id, 1);
        assert!((hit.distance - 4.0).abs() < 0.05, "distancia esfera: {}", hit.distance);

        let todas = world.cast_forma_todas(&esfera, [0.0, 0.0, 1.0], 100.0, u32::MAX, 0);
        let ids: Vec<u64> = todas.iter().map(|h| h.entity_id).collect();
        assert_eq!(ids, vec![1, 2], "SphereCastAll ordenado");

        // Cápsula vertical r=0,4 entre y=-0,5..0,5.
        let capsula = FormaBarrido::Capsula { p0: [0.0, -0.5, 0.0], p1: [0.0, 0.5, 0.0], radio: 0.4 };
        let hit = world
            .cast_forma(&capsula, [0.0, 0.0, 1.0], 100.0, u32::MAX, 0)
            .expect("impacto cápsula");
        assert_eq!(hit.entity_id, 1);
        assert!((hit.distance - 4.1).abs() < 0.05, "distancia cápsula: {}", hit.distance);

        // Caja mitades 0,25 sin rotación: cara a 4,5, avanza 4,25.
        let caja = FormaBarrido::Caja {
            centro: [0.0, 0.0, 0.0],
            mitades: [0.25, 0.25, 0.25],
            rotacion: [0.0, 0.0, 0.0, 1.0],
        };
        let hit = world
            .cast_forma(&caja, [0.0, 0.0, 1.0], 100.0, u32::MAX, 0)
            .expect("impacto caja");
        assert_eq!(hit.entity_id, 1);
        assert!((hit.distance - 4.25).abs() < 0.05, "distancia caja: {}", hit.distance);

        // Cuaternión cero = identidad (defecto de BoxCast en Unity).
        let caja_cero = FormaBarrido::Caja {
            centro: [0.0, 0.0, 0.0],
            mitades: [0.25, 0.25, 0.25],
            rotacion: [0.0, 0.0, 0.0, 0.0],
        };
        assert!(world.cast_forma(&caja_cero, [0.0, 0.0, 1.0], 100.0, u32::MAX, 0).is_some());

        // Dirección contraria: sin impactos.
        assert!(world.cast_forma(&esfera, [0.0, 0.0, -1.0], 100.0, u32::MAX, 0).is_none());
        assert!(world.cast_forma_todas(&esfera, [0.0, 0.0, -1.0], 100.0, u32::MAX, 0).is_empty());
    }

    #[test]
    fn overlap_capsule_encuentra_sin_duplicados_y_respeta_mascara() {
        let mut world = PhysicsWorld::new();
        caja_en_capa(&mut world, 1, false, [0.0, 0.0, 0.0], 0);
        caja_en_capa(&mut world, 2, false, [0.0, 3.0, 0.0], 1);
        caja_en_capa(&mut world, 3, false, [10.0, 0.0, 0.0], 0);

        // Cápsula vertical de y=-1 a y=4, r=0,6: toca 1 y 2, no 3.
        let ids = world.overlap_capsule([0.0, -1.0, 0.0], [0.0, 4.0, 0.0], 0.6, u32::MAX, 0);
        assert_eq!(ids, vec![1, 2]);

        // Máscara solo capa 1: solo la 2.
        let ids = world.overlap_capsule([0.0, -1.0, 0.0], [0.0, 4.0, 0.0], 0.6, 0b10, 0);
        assert_eq!(ids, vec![2]);

        // Radio inválido: vacío.
        assert!(world.overlap_capsule([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.0, u32::MAX, 0).is_empty());
    }

}
#[cfg(test)]
mod tests_ffi_material {
    use super::*;
    use crate::ffi::{
        glass_collider_get_material, glass_collider_get_shared_material,
        glass_collider_set_shared_material, glass_physics_material_create,
        glass_physics_material_get, glass_physics_material_set,
        register_global_physics_world,
    };
    use crate::types::{BodyHandle, BodyType};
    use glass_core::physics_material::PhysicsMaterial;
    use std::sync::{Arc, Mutex};

    static FFI_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn registrar(world: PhysicsWorld) -> Arc<Mutex<PhysicsWorld>> {
        let world = Arc::new(Mutex::new(world));
        register_global_physics_world(world.clone());
        world
    }

    fn crear_mat(df: f32, sf: f32, b: f32, fc: i32, bc: i32) -> u32 {
        unsafe { glass_physics_material_create(df, sf, b, fc, bc) }
    }

    fn leer_mat(id: u32) -> Option<(f32, f32, f32, i32, i32)> {
        let mut df = 0.0f32;
        let mut sf = 0.0f32;
        let mut b = 0.0f32;
        let mut fc = -1i32;
        let mut bc = -1i32;
        let ok = unsafe {
            glass_physics_material_get(id, &mut df, &mut sf, &mut b, &mut fc, &mut bc)
        };
        if ok == 1 { Some((df, sf, b, fc, bc)) } else { None }
    }

    fn escribir_mat(id: u32, df: f32, sf: f32, b: f32, fc: i32, bc: i32) -> i32 {
        unsafe { glass_physics_material_set(id, df, sf, b, fc, bc) }
    }

    /// Cuerpo con un collider registrado en slots (misma vía que el
    /// autorado: el slot es lo que resuelve (entity, index) → collider).
    /// Devuelve (entity_id, body_handle).
    fn cuerpo(world: &mut PhysicsWorld, ent: u64) -> (u64, BodyHandle) {
        let bh = world.create_rigid_body(ent, BodyType::Dynamic, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let h = world
            .attach_box_collider(bh, [0.5, 0.5, 0.5], &PhysicsMaterial::PROJECT_DEFAULT, "")
            .expect("collider del cuerpo de test");
        world.registrar_slots_colliders(
            ent,
            vec![ColliderSlot { handle: h, fallback: PhysicsMaterial::PROJECT_DEFAULT }],
            None,
        );
        (ent, bh)
    }

    fn friccion(world: &PhysicsWorld, bh: BodyHandle) -> (f32, f32) {
        let v = world.collider_friction_restitution(bh);
        assert_eq!(v.len(), 1);
        v[0]
    }

    fn assert_aprox(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "esperado {b}, obtenido {a}");
    }

    #[test]
    fn material_create_get_set() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let _world = registrar(PhysicsWorld::new());

        let id = crear_mat(0.2, 0.3, 0.4, 1, 2);
        assert_ne!(id, 0, "material_create devolvió 0");
        let (df, sf, b, fc, bc) = leer_mat(id).expect("material_get falló");
        assert_aprox(df, 0.2);
        assert_aprox(sf, 0.3);
        assert_aprox(b, 0.4);
        assert_eq!(fc, 1);
        assert_eq!(bc, 2);

        assert_eq!(escribir_mat(id, 0.5, 0.6, 0.7, 3, 1), 1);
        let (df, sf, b, fc, bc) = leer_mat(id).expect("material_get tras set falló");
        assert_aprox(df, 0.5);
        assert_aprox(sf, 0.6);
        assert_aprox(b, 0.7);
        assert_eq!(fc, 3);
        assert_eq!(bc, 1);

        let mut out_df = 1.0f32;
        let mut out_sf = 1.0f32;
        let mut out_b = 1.0f32;
        let mut out_fc = 99i32;
        let mut out_bc = 99i32;
        let ok = unsafe {
            glass_physics_material_get(
                0xDEAD_BEEF,
                &mut out_df,
                &mut out_sf,
                &mut out_b,
                &mut out_fc,
                &mut out_bc,
            )
        };
        assert_eq!(ok, 0);
        assert_eq!(out_df, 0.0);
        assert_eq!(out_sf, 0.0);
        assert_eq!(out_b, 0.0);
        assert_eq!(out_fc, 0);
        assert_eq!(out_bc, 0);

        assert_eq!(escribir_mat(0xDEAD_BEEF, 0.1, 0.2, 0.3, 0, 0), 0);
    }

    #[test]
    fn shared_material_null_en_fallback() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (ent, _) = cuerpo(&mut world, 1);
        let _world = registrar(world);

        let id = unsafe { glass_collider_get_shared_material(ent, 0) };
        assert_eq!(id, 0, "un collider sin material asignado debe devolver 0");
    }

    #[test]
    fn set_shared_cambia_el_vivo() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (ent, bh) = cuerpo(&mut world, 1);
        let world = registrar(world);

        let mat = crear_mat(0.2, 0.2, 0.9, 0, 0);
        assert_ne!(mat, 0);
        assert_eq!(
            unsafe { glass_collider_set_shared_material(ent, 0, mat) },
            1
        );
        assert_eq!(
            unsafe { glass_collider_get_shared_material(ent, 0) },
            mat
        );

        let (f, r) = friccion(&world.lock().unwrap(), bh);
        assert_aprox(f, 0.2);
        assert_aprox(r, 0.9);
    }

    #[test]
    fn instancia_no_afecta_al_vecino() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (a, bha) = cuerpo(&mut world, 1);
        let (b, bhb) = cuerpo(&mut world, 2);
        // Asset compartido con referencia real: es el que refresh_asset
        // actualiza por nombre (la vía FFI no tiene referencia).
        let asset = world.test_material_table_mut().registrar(
            "assets/hielo.physmat",
            &PhysicsMaterial {
                dynamic_friction: 0.2,
                static_friction: 0.2,
                bounciness: 0.9,
                ..PhysicsMaterial::PROJECT_DEFAULT
            },
        );
        assert_ne!(asset.0, 0);
        let world = registrar(world);

        assert_eq!(unsafe { glass_collider_set_shared_material(a, 0, asset.0) }, 1);
        assert_eq!(unsafe { glass_collider_set_shared_material(b, 0, asset.0) }, 1);

        let inst = unsafe { glass_collider_get_material(a, 0) };
        assert_ne!(inst, 0);
        assert_ne!(inst, asset.0, "la instancia debe tener id propio");
        let inst2 = unsafe { glass_collider_get_material(a, 0) };
        assert_eq!(inst2, inst, "la instancia debe ser estable entre llamadas");

        assert_eq!(escribir_mat(inst, 0.9, 0.9, 0.1, 0, 0), 1);

        {
            let w = world.lock().unwrap();
            let (fa, ra) = friccion(&w, bha);
            assert_aprox(fa, 0.9);
            assert_aprox(ra, 0.1);
            let (fb, rb) = friccion(&w, bhb);
            assert_aprox(fb, 0.2);
            assert_aprox(rb, 0.9);
        }

        let n = world.lock().unwrap().refresh_asset(
            "assets/hielo.physmat",
            &PhysicsMaterial {
                dynamic_friction: 0.4,
                static_friction: 0.4,
                bounciness: 0.5,
                ..PhysicsMaterial::PROJECT_DEFAULT
            },
        );
        assert!(n >= 1, "refresh_asset debió actualizar al menos un collider");

        {
            let w = world.lock().unwrap();
            let (fa, ra) = friccion(&w, bha);
            assert_aprox(fa, 0.9);
            assert_aprox(ra, 0.1);
            let (fb, rb) = friccion(&w, bhb);
            assert_aprox(fb, 0.4);
            assert_aprox(rb, 0.5);
        }
    }

    #[test]
    fn set_shared_a_cero_limpia_a_fallback() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (ent, bh) = cuerpo(&mut world, 1);
        let (_fresh, bhf) = cuerpo(&mut world, 2);
        let world = registrar(world);

        let mat = crear_mat(0.1, 0.1, 0.8, 0, 0);
        assert_ne!(mat, 0);
        assert_eq!(unsafe { glass_collider_set_shared_material(ent, 0, mat) }, 1);
        assert_eq!(unsafe { glass_collider_set_shared_material(ent, 0, 0) }, 1);

        let w = world.lock().unwrap();
        let despues = friccion(&w, bh);
        let fallback = friccion(&w, bhf);
        assert_aprox(despues.0, fallback.0);
        assert_aprox(despues.1, fallback.1);
    }

    #[test]
    fn combines_por_valores_unity() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let _world = registrar(PhysicsWorld::new());

        for (entrada, esperado) in [(1, 1), (2, 2), (7, 0)] {
            let id = crear_mat(0.5, 0.5, 0.5, entrada, entrada);
            assert_ne!(id, 0, "material_create con combine {entrada} devolvió 0");
            let (_, _, _, fc, bc) = leer_mat(id).expect("material_get falló");
            assert_eq!(fc, esperado, "friction_combine para entrada {entrada}");
            assert_eq!(bc, esperado, "bounce_combine para entrada {entrada}");
        }
    }

    #[test]
    fn entradas_no_finitas_rechazadas() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let _world = registrar(PhysicsWorld::new());

        assert_eq!(crear_mat(f32::NAN, 0.5, 0.5, 0, 0), 0);
        assert_eq!(crear_mat(0.5, f32::INFINITY, 0.5, 0, 0), 0);
        assert_eq!(crear_mat(0.5, 0.5, f32::NEG_INFINITY, 0, 0), 0);

        let id = crear_mat(0.5, 0.5, 0.5, 0, 0);
        assert_ne!(id, 0);

        assert_eq!(escribir_mat(id, f32::NAN, 0.9, 0.9, 0, 0), 0);
        let (df, sf, b, _, _) = leer_mat(id).expect("material_get falló");
        assert_aprox(df, 0.5);
        assert_aprox(sf, 0.5);
        assert_aprox(b, 0.5);
    }

    #[test]
    fn indice_fuera_de_rango() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (ent, _) = cuerpo(&mut world, 1);
        let _world = registrar(world);

        assert_eq!(unsafe { glass_collider_get_shared_material(ent, 99) }, 0);
        assert_eq!(unsafe { glass_collider_set_shared_material(ent, 99, 1) }, 0);
        assert_eq!(unsafe { glass_collider_get_shared_material(999_999, 0) }, 0);
        assert_eq!(unsafe { glass_collider_set_shared_material(999_999, 0, 1) }, 0);
    }

    /// El hueco que el test físico de C6 dejó al descubierto: los tests de
    /// C6 comprobaban fricción/restitución en vivo tras `set_shared`, pero
    /// ningún test leía las reglas de combinación del collider vivo. Un
    /// material con bounciness 1 y bounceCombine Maximum que llegara con
    /// Average pasaba todos los tests y rebotaba a ~0,29 en el editor.
    #[test]
    fn set_shared_aplica_los_combines_en_vivo() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();
        let (ent, bh) = cuerpo(&mut world, 1);
        let world = registrar(world);

        // bounciness 1, friction Average (0), bounce Maximum (3): los mismos
        // valores que el script PhysicsMaterialBounceTest crea por C#.
        let mat = crear_mat(0.0, 0.0, 1.0, 0, 3);
        assert_ne!(mat, 0);
        assert_eq!(
            unsafe { glass_collider_set_shared_material(ent, 0, mat) },
            1
        );

        let w = world.lock().unwrap();
        let (f, r) = friccion(&w, bh);
        assert_aprox(f, 0.0);
        assert_aprox(r, 1.0);
        let reglas = w.collider_combine_rules(bh);
        assert_eq!(reglas.len(), 1);
        assert_eq!(reglas[0].0, CoefficientCombineRule::Average);
        assert_eq!(reglas[0].1, CoefficientCombineRule::Max);
    }

    /// Rebote de punta a punta por la vía FFI, a paso fijo 1/60: suelo
    /// legado 0.05/Average y bola con material C# (bounciness 1, Maximum).
    /// Con Maximum el par combina a max(1.0, 0.05) = 1.0 y la bola debe
    /// volver casi a su altura de caída (ratio > 0.9). Es el mismo rebote
    /// que el test físico mide en el editor, sin su reloj ni su lentitud.
    #[test]
    fn rebote_maximum_llega_cerca_de_la_caida() {
        use glass_core::physics_material::MaterialCombine;
        use rapier3d::dynamics::CoefficientCombineRule;

        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let mut world = PhysicsWorld::new();

        // Suelo estático, cara superior en y=0.5, legado 0.7/0.05 Average.
        let legado = PhysicsMaterial {
            dynamic_friction: 0.7,
            static_friction: 0.7,
            bounciness: 0.05,
            friction_combine: MaterialCombine::Average,
            bounce_combine: MaterialCombine::Average,
        };
        let suelo = world.create_rigid_body(
            201,
            BodyType::Static,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        );
        world
            .attach_box_collider(suelo, [5.0, 0.5, 5.0], &legado, "")
            .expect("collider del suelo");

        // Bola dinámica en y=4 por la vía de script (attach + slot).
        let bola = world.create_rigid_body(
            202,
            BodyType::Dynamic,
            [0.0, 4.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        );
        world
            .attach_sphere_collider(bola, 0.5, &PhysicsMaterial::PROJECT_DEFAULT, "")
            .expect("collider de la bola");
        // Igual que el script C#: sin amortiguación, para que el ratio mida
        // solo restitution + combine (el motor crea los dinámicos con 1.5).
        assert!(world.set_linear_damping(bola, 0.0));
        let world = registrar(world);

        let mat = crear_mat(0.0, 0.0, 1.0, 0, 3);
        assert_ne!(mat, 0);
        assert_eq!(
            unsafe { glass_collider_set_shared_material(202, 0, mat) },
            1
        );

        let (rapier_bola, _) = world
            .lock()
            .unwrap()
            .get_rapier_handle(bola)
            .expect("handle rapier de la bola");
        let reglas = world.lock().unwrap().collider_combine_rules(bola);
        assert_eq!(reglas.len(), 1);
        assert_eq!(reglas[0].1, CoefficientCombineRule::Max);

        // Caída (3 m hasta el contacto en y=1.0) + rebote, a 1/60 fijo.
        let mut impacto = false;
        let mut apex = 0.0f32;
        for _ in 0..600 {
            world.lock().unwrap().step(1.0 / 60.0);
            let y = world
                .lock()
                .unwrap()
                .rigid_body_set
                .get(rapier_bola)
                .expect("cuerpo de la bola")
                .translation()
                .y;
            if !impacto {
                if y <= 1.02 {
                    impacto = true;
                }
            } else if y > apex {
                apex = y;
            }
            if impacto && y > 3.9 {
                break;
            }
        }
        assert!(impacto, "la bola nunca llegó al suelo");
        let ratio = (apex - 1.0) / 3.0;
        assert!(
            ratio > 0.9,
            "rebote con Maximum: ratio {ratio}, apex {apex} (se esperaba > 0.9)"
        );
    }
}
