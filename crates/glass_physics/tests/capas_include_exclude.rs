//! Sonda medida .144: Layer Overrides de Unity (Collider/Rigidbody
//! includeLayers/excludeLayers + layerOverridePriority) contra el
//! filtro nativo real. Cada escenario monta suelo (capa 2) + bola
//! (capa 1) que cae, da 240 substeps fijos y mide: y final de la
//! bola, eventos Enter del par y pares en contacto. Nada de OK
//! escrito: todo sale de la simulación.

use glass_physics::types::{ColliderConfig, ContactKind};
use glass_physics::{BodyHandle, BodyType, ColliderSlot, PhysicsWorld};

const DT: f32 = 1.0 / 60.0;
const BOLA: u64 = 10;
const SUELO: u64 = 20;
const CAPA_BOLA: u8 = 1;
const CAPA_SUELO: u8 = 2;

fn material() -> glass_core::PhysicsMaterial {
    glass_core::PhysicsMaterial {
        dynamic_friction: 0.5,
        bounciness: 0.0,
        ..glass_core::PhysicsMaterial::PROJECT_DEFAULT
    }
}

fn cfg(capa: u8) -> ColliderConfig {
    ColliderConfig {
        layer: capa,
        ..ColliderConfig::default()
    }
}

/// Mundo con suelo estático (cara superior en y=0) y bola dinámica
/// en y=2. Registra los slots (entidad, 0) para la API por collider.
fn mundo(suelo_trigger: bool) -> (PhysicsWorld, BodyHandle, BodyHandle) {
    let mut w = PhysicsWorld::new();
    let suelo = w.create_rigid_body(SUELO, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let mut cfg_suelo = cfg(CAPA_SUELO);
    cfg_suelo.is_trigger = suelo_trigger;
    let h_suelo = w
        .attach_box_collider_with_config(suelo, [10.0, 0.5, 10.0], &material(), "", cfg_suelo)
        .expect("collider suelo");
    w.registrar_slots_colliders(
        SUELO,
        vec![ColliderSlot { handle: h_suelo, fallback: material() }],
        None,
    );
    let bola = w.create_rigid_body(BOLA, BodyType::Dynamic, [0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let h_bola = w
        .attach_sphere_collider_with_config(bola, 0.5, &material(), "", cfg(CAPA_BOLA))
        .expect("collider bola");
    w.registrar_slots_colliders(
        BOLA,
        vec![ColliderSlot { handle: h_bola, fallback: material() }],
        None,
    );
    (w, bola, suelo)
}

struct Medida {
    y: f32,
    enters: usize,
    exits: usize,
    pares: usize,
}

fn medir(w: &mut PhysicsWorld, bola: BodyHandle, pasos: usize) -> Medida {
    let mut enters = 0;
    let mut exits = 0;
    for _ in 0..pasos {
        w.step(DT);
        for e in w.drain_contact_events() {
            if (e.a, e.b) == (BOLA, SUELO) {
                match e.kind {
                    ContactKind::Enter => enters += 1,
                    ContactKind::Exit => exits += 1,
                }
            }
        }
    }
    Medida {
        y: w.get_transform(bola).expect("bola").position[1],
        enters,
        exits,
        pares: w.contact_pairs().len(),
    }
}

fn assert_reposa(m: &Medida, caso: &str) {
    assert!(
        (m.y - 0.5).abs() < 0.05 && m.enters >= 1 && m.pares == 1,
        "{caso}: debería reposar en y≈0.5 con contacto; y={} enters={} pares={}",
        m.y, m.enters, m.pares
    );
}

fn assert_atraviesa(m: &Medida, caso: &str) {
    assert!(
        m.y < -2.0 && m.enters == 0 && m.pares == 0,
        "{caso}: debería atravesar sin contacto; y={} enters={} pares={}",
        m.y, m.enters, m.pares
    );
}

#[test]
fn defecto_sin_override_la_matriz_permite() {
    let (mut w, bola, _suelo) = mundo(false);
    assert_eq!(w.get_include_layers(bola), Some(0));
    assert_eq!(w.get_exclude_layers(bola), Some(0));
    assert_eq!(w.get_collider_include_layers(BOLA, 0), Some(0));
    assert_eq!(w.get_collider_exclude_layers(BOLA, 0), Some(0));
    assert_eq!(w.get_collider_layer_override_priority(BOLA, 0), Some(0));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "defecto");
}

#[test]
fn include_cero_no_es_lista_blanca() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_collider_include_layers(BOLA, 0, 0));
    assert!(w.set_include_layers(bola, 0));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "include=0 explícito");
}

#[test]
fn matriz_ignorada_sin_override_atraviesa() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "matriz 1-2 ignorada");
}

#[test]
fn collider_include_vence_a_la_matriz() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    assert_eq!(w.get_collider_include_layers(BOLA, 0), Some(1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "collider include sobre matriz");
}

#[test]
fn rigidbody_include_vence_a_la_matriz() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_include_layers(bola, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "rigidbody include sobre matriz");
}

#[test]
fn solo_el_otro_con_override_manda_su_decision() {
    // La matriz prohíbe 1-2; solo el suelo incluye la capa 1 y la
    // bola no usa override: manda la decisión del suelo (regla 2).
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_include_layers(SUELO, 0, 1 << CAPA_BOLA));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "override solo en el suelo");
}

#[test]
fn collider_exclude_atraviesa() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "collider exclude");
}

#[test]
fn include_y_exclude_misma_capa_excluye() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "include+exclude misma capa");
}

#[test]
fn exclude_todo_atraviesa_pero_las_consultas_siguen_viendo() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_collider_exclude_layers(BOLA, 0, u32::MAX));
    // Unity: include/exclude y la matriz no filtran consultas; el
    // raycast y el overlap usan su propia máscara.
    let hit = w.cast_ray_masked([0.0, 5.0, 0.0], [0.0, -1.0, 0.0], 20.0, u32::MAX, BOLA);
    assert!(hit.is_some(), "raycast debería seguir viendo el suelo");
    let solapes = w.overlap_sphere([0.0, 0.0, 0.0], 1.0, u32::MAX, BOLA);
    assert!(solapes.contains(&SUELO), "overlap debería ver el suelo: {solapes:?}");
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "exclude=~0");
}

#[test]
fn conflicto_prioridad_mayor_manda() {
    // Bola excluye el suelo (prioridad 5); suelo incluye la bola
    // (prioridad 1) con la matriz en contra: manda la bola, atraviesa.
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    assert!(w.set_collider_layer_override_priority(BOLA, 0, 5));
    assert!(w.set_collider_include_layers(SUELO, 0, 1 << CAPA_BOLA));
    assert!(w.set_collider_layer_override_priority(SUELO, 0, 1));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "prioridad bola 5 > suelo 1");

    // Prioridades al revés: manda el suelo, reposa.
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    assert!(w.set_collider_layer_override_priority(BOLA, 0, 1));
    assert!(w.set_collider_include_layers(SUELO, 0, 1 << CAPA_BOLA));
    assert!(w.set_collider_layer_override_priority(SUELO, 0, 5));
    assert_eq!(w.get_collider_layer_override_priority(SUELO, 0), Some(5));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "prioridad suelo 5 > bola 1");
}

#[test]
fn conflicto_igual_prioridad_no_contacta() {
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    assert!(w.set_collider_include_layers(SUELO, 0, 1 << CAPA_BOLA));
    // Ambas prioridades 0 por defecto.
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "igual prioridad");
}

#[test]
fn union_collider_y_rigidbody_exclude_manda() {
    // RB excluye + collider incluye la misma capa: excluye.
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_exclude_layers(bola, 1 << CAPA_SUELO));
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "RB exclude + collider include");

    // Collider excluye + RB incluye: excluye.
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_include_layers(bola, 1 << CAPA_SUELO));
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_atraviesa(&m, "collider exclude + RB include");
}

#[test]
fn trigger_respeta_exclude_e_include() {
    // Sin override: el trigger dispara Enter y la bola lo atraviesa.
    let (mut w, bola, _suelo) = mundo(true);
    let m = medir(&mut w, bola, 240);
    assert!(
        m.enters == 1 && m.y < -2.0,
        "trigger sin override: enters={} y={}",
        m.enters, m.y
    );

    // Con exclude: ni Enter de trigger.
    let (mut w, bola, _suelo) = mundo(true);
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert!(
        m.enters == 0 && m.y < -2.0,
        "trigger con exclude: enters={} y={}",
        m.enters, m.y
    );

    // Matriz en contra + include: el trigger vuelve a disparar.
    let (mut w, bola, _suelo) = mundo(true);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert!(
        m.enters == 1 && m.y < -2.0,
        "trigger matriz+include: enters={} y={}",
        m.enters, m.y
    );
}

#[test]
fn cambio_en_runtime_exclude_suelta_e_include_agarra() {
    // Reposa y al excluir en caliente cae, con Exit del par.
    let (mut w, bola, _suelo) = mundo(false);
    let m = medir(&mut w, bola, 180);
    assert_reposa(&m, "antes del exclude en runtime");
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert!(
        m.y < -2.0 && m.exits >= 1 && m.pares == 0,
        "exclude en runtime: y={} exits={} pares={}",
        m.y, m.exits, m.pares
    );

    // Cae con la matriz en contra y al incluir en caliente reposa.
    let (mut w, bola, _suelo) = mundo(false);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 10);
    assert!(m.y > 1.0, "aún cayendo sobre el suelo: y={}", m.y);
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    assert_reposa(&m, "include en runtime");
}

#[test]
fn override_es_por_collider_no_global() {
    // Dos bolas en la misma capa sobre el mismo suelo: solo la que
    // excluye atraviesa.
    let (mut w, bola, _suelo) = mundo(false);
    let otra = w.create_rigid_body(11, BodyType::Dynamic, [3.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let h_otra = w
        .attach_sphere_collider_with_config(otra, 0.5, &material(), "", cfg(CAPA_BOLA))
        .expect("collider otra");
    w.registrar_slots_colliders(
        11,
        vec![ColliderSlot { handle: h_otra, fallback: material() }],
        None,
    );
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 240);
    let y_otra = w.get_transform(otra).expect("otra").position[1];
    assert!(m.y < -2.0, "la que excluye atraviesa: y={}", m.y);
    assert!(
        (y_otra - 0.5).abs() < 0.05,
        "la otra reposa en el mismo suelo: y={y_otra}"
    );
}

#[test]
fn decision_pura_bordes() {
    use glass_physics::{capas_pueden_contactar, LayerOverride};
    let matriz = [0u32; 32];
    let sin = LayerOverride::default();
    // Capa 31 (bit alto) sin override: la matriz permite.
    assert!(capas_pueden_contactar(31, sin, 0, sin, &matriz));
    // Exclude con bit 31.
    let excluye31 = LayerOverride { include: 0, exclude: 1 << 31, priority: 0 };
    assert!(!capas_pueden_contactar(0, excluye31, 31, sin, &matriz));
    // Include todo + exclude todo: excluye.
    let todo = LayerOverride { include: u32::MAX, exclude: u32::MAX, priority: 0 };
    assert!(!capas_pueden_contactar(1, todo, 2, sin, &matriz));
    // Override sobre capa ajena al par no cuenta como decisión:
    // la matriz prohíbe 1-2 y A solo incluye la 7; B incluye la 1.
    let mut matriz_ignorada = [0u32; 32];
    matriz_ignorada[1] = 1 << 2;
    matriz_ignorada[2] = 1 << 1;
    let incluye7 = LayerOverride { include: 1 << 7, exclude: 0, priority: 9 };
    let incluye1 = LayerOverride { include: 1 << 1, exclude: 0, priority: 0 };
    assert!(capas_pueden_contactar(1, incluye7, 2, incluye1, &matriz_ignorada));
    // Capas fuera de rango: no contacta.
    assert!(!capas_pueden_contactar(32, sin, 0, sin, &matriz));
}

#[test]
fn slot_inexistente_no_finge() {
    let (mut w, _bola, _suelo) = mundo(false);
    assert!(!w.set_collider_include_layers(999, 0, 1));
    assert!(!w.set_collider_exclude_layers(BOLA, 7, 1));
    assert!(!w.set_collider_layer_override_priority(BOLA, 7, 1));
    assert_eq!(w.get_collider_include_layers(999, 0), None);
    assert_eq!(w.get_collider_layer_override_priority(BOLA, 7), None);
}

/// Mundo con la bola ya solapada con el suelo (centro y=0.25, radio
/// 0.5, cara superior del suelo en y=0) y quieta: nadie cambia su
/// AABB, así que Rapier no reevalúa el par por posición. Es el caso
/// peces .144: permitir en caliente un par ya solapado y en reposo
/// debe registrar contacto/intersección + Enter sin mover ningún
/// cuerpo. Con bola estática nadie marca POSITION en el substep
/// (medido: sin arreglo pares=0 enters=0 tras permitir); la
/// cinemática queda en el set activo de Rapier y se reevalúa sola,
/// pero se mide igual para que el arreglo no la rompa.
fn mundo_solapado(suelo_trigger: bool, tipo_bola: BodyType) -> (PhysicsWorld, BodyHandle, BodyHandle) {
    let mut w = PhysicsWorld::new();
    let suelo = w.create_rigid_body(SUELO, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let mut cfg_suelo = cfg(CAPA_SUELO);
    cfg_suelo.is_trigger = suelo_trigger;
    let h_suelo = w
        .attach_box_collider_with_config(suelo, [10.0, 0.5, 10.0], &material(), "", cfg_suelo)
        .expect("collider suelo");
    w.registrar_slots_colliders(
        SUELO,
        vec![ColliderSlot { handle: h_suelo, fallback: material() }],
        None,
    );
    let bola = w.create_rigid_body(BOLA, tipo_bola, [0.0, 0.25, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let h_bola = w
        .attach_sphere_collider_with_config(bola, 0.5, &material(), "", cfg(CAPA_BOLA))
        .expect("collider bola");
    w.registrar_slots_colliders(
        BOLA,
        vec![ColliderSlot { handle: h_bola, fallback: material() }],
        None,
    );
    (w, bola, suelo)
}

#[test]
fn permitir_matriz_con_solape_quieto_registra_par_y_enter() {
    // Sólido: matriz denegada con solape quieto, luego permitir sin
    // mover cuerpos. Antes del arreglo: pares=0 enters=0 para siempre.
    let (mut w, bola, _suelo) = mundo_solapado(false, BodyType::Static);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.exits == 0 && m.pares == 0,
        "denegado solapado: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
    assert!(w.set_ignore_layer_collision(1, 2, false));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1 && (m.y - 0.25).abs() < 0.001,
        "permitido sin mover: enters={} exits={} pares={} y={}",
        m.enters, m.exits, m.pares, m.y
    );
    // Y al revés, también quieto: denegar suelta con Exit, sin duplicar.
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.exits == 1 && m.pares == 0,
        "denegado de nuevo: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
    assert!(w.set_ignore_layer_collision(1, 2, false));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1,
        "permitido otra vez: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );

    // Trigger: misma secuencia sobre la intersección.
    let (mut w, bola, _suelo) = mundo_solapado(true, BodyType::Static);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.pares == 0,
        "trigger denegado solapado: enters={} pares={}",
        m.enters, m.pares
    );
    assert!(w.set_ignore_layer_collision(1, 2, false));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1 && (m.y - 0.25).abs() < 0.001,
        "trigger permitido sin mover: enters={} exits={} pares={} y={}",
        m.enters, m.exits, m.pares, m.y
    );

    // Bola cinemática quieta en el trigger (caso Unity típico): el
    // arreglo no debe duplicar el Enter ni perder el par.
    let (mut w, bola, _suelo) = mundo_solapado(true, BodyType::Kinematic);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.pares == 0,
        "trigger cinemático denegado: enters={} pares={}",
        m.enters, m.pares
    );
    assert!(w.set_ignore_layer_collision(1, 2, false));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1,
        "trigger cinemático permitido sin mover: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
}

#[test]
fn quitar_exclude_con_solape_quieto_registra_par_y_enter() {
    // Exclude de collider denegando el solape quieto; quitarlo en
    // caliente sin mover cuerpos debe registrar par + Enter.
    let (mut w, bola, _suelo) = mundo_solapado(false, BodyType::Static);
    assert!(w.set_collider_exclude_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.exits == 0 && m.pares == 0,
        "exclude solapado: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
    assert!(w.set_collider_exclude_layers(BOLA, 0, 0));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1 && (m.y - 0.25).abs() < 0.001,
        "exclude quitado sin mover: enters={} exits={} pares={} y={}",
        m.enters, m.exits, m.pares, m.y
    );

    // Trigger con exclude de Rigidbody: quitarlo también registra.
    let (mut w, bola, _suelo) = mundo_solapado(true, BodyType::Static);
    assert!(w.set_exclude_layers(bola, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.pares == 0,
        "trigger RB exclude solapado: enters={} pares={}",
        m.enters, m.pares
    );
    assert!(w.set_exclude_layers(bola, 0));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1,
        "trigger RB exclude quitado sin mover: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
}

#[test]
fn include_runtime_con_solape_quieto_registra_par_y_enter() {
    // Matriz denegada con solape quieto; el include de collider en
    // caliente (que vence a la matriz) debe registrar par + Enter
    // sin mover cuerpos. Ídem el include de Rigidbody.
    let (mut w, bola, _suelo) = mundo_solapado(false, BodyType::Static);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.pares == 0,
        "matriz denegada solapado: enters={} pares={}",
        m.enters, m.pares
    );
    assert!(w.set_collider_include_layers(BOLA, 0, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1 && (m.y - 0.25).abs() < 0.001,
        "collider include sin mover: enters={} exits={} pares={} y={}",
        m.enters, m.exits, m.pares, m.y
    );

    let (mut w, bola, _suelo) = mundo_solapado(true, BodyType::Static);
    assert!(w.set_ignore_layer_collision(1, 2, true));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 0 && m.pares == 0,
        "trigger matriz denegada solapado: enters={} pares={}",
        m.enters, m.pares
    );
    assert!(w.set_include_layers(bola, 1 << CAPA_SUELO));
    let m = medir(&mut w, bola, 30);
    assert!(
        m.enters == 1 && m.exits == 0 && m.pares == 1,
        "trigger RB include sin mover: enters={} exits={} pares={}",
        m.enters, m.exits, m.pares
    );
}

#[test]
fn membership_multiple_no_salta_matriz_ni_overrides() {
    use glass_physics::world::{memberships_pueden_contactar, LayerOverride};
    let mut matriz = [0u32; 32];
    matriz[1] = 1 << 2;
    matriz[2] = 1 << 1;
    matriz[3] = 1 << 2;
    matriz[2] |= 1 << 3;
    let sin = LayerOverride::default();
    // Multi-bit (1|3) contra capa 2: matriz deniega ambos -> sin contacto.
    assert!(!memberships_pueden_contactar(0b1010, sin, 0b0100, sin, &matriz));
    // Include de capa 2 levanta uno de los pares -> contacto.
    let inc = LayerOverride { include: 1 << 2, exclude: 0, priority: 0 };
    assert!(memberships_pueden_contactar(0b1010, inc, 0b0100, sin, &matriz));
    // Membership vacía nunca contacta por capas.
    assert!(!memberships_pueden_contactar(0, inc, 0b0100, sin, &matriz));
}
