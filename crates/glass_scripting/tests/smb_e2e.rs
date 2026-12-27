//! Sonda E2E real Rust+CoreCLR+C# de StateMachineBehaviour.
//!
//! Escenario propio (distinto de NeoFPS): controlador sintético con
//! dos estados y máquina raíz, behaviours de la sonda C# adjuntos
//! (base con campo serializado `marca`, derivado, explosivo que lanza
//! en OnStateEnter y uno de máquina). El test avanza la FSM real
//! (`AnimatorData::advance`) frame a frame y despacha cada callback
//! por el host real; la sonda C# registra orden y valores medidos.
//! Asserts sobre el JSON de la sonda, sin ningún `true` escrito:
//! - Orden MachineEnter, Enter, Update, (fundido) Update+Enter,
//!   Update+Update, Exit+Update, con el explosivo registrando sus
//!   Update pese a lanzar en Enter (la excepción no tumba el resto).
//! - AnimatorStateInfo medido: hashes, capa, normalizedTime, length,
//!   speed y tagHash del Enter/Update.
//! - GetBehaviours<T> cuenta base+derivado+máquina, GetBehaviour
//!   devuelve la instancia que recibió Enter con su `marca`
//!   serializada, GetBehaviours(hash,capa) filtra, y un tipo sin
//!   adjuntos devuelve null (semántica Unity) en ambas APIs.
//! - Sub-máquina: entrar por Entry emite MachineEnter con el hash
//!   de la ruta completa de la máquina, salir por Exit emite
//!   MachineExit, y el Play directo a un sub-estado (y su salida)
//!   no emite ninguno de los dos, como en Unity.
//! - Caché de metadatos: al cambiar el contenido del controlador
//!   conservando el nombre, el registro C# se reconstruye (instancias
//!   y `marca` nuevas) y la caché Rust registra acierto/reconstrucción.
//!
//! Skip declarado por entorno sin dotnet/DLL (la VM de desarrollo no
//! tiene dotnet); en CI, donde dotnet build precede a cargo test,
//! corre de verdad y un skip es fallo. La sonda C# está gated por
//! GLASS_SMB=1 y este test la enciende solo para sí.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glass_core::animator::{
    AnimatorController, AnimatorMetadataCache, Condition, ConditionOp, LayerDef, ParamDef,
    ParamKind, StateBehaviourDef, StateDef, StateMachineDef, TransitionDef,
};
use glass_core::scene::{AnimatorData, SceneState};
use glass_scripting::bridge::SceneBridge;
use glass_scripting::{register_scene_bridge, ScriptHost, TransformFfi};

fn behaviour(class: &str, marca: Option<f64>) -> StateBehaviourDef {
    let mut fields = BTreeMap::new();
    if let Some(m) = marca {
        fields.insert("marca".to_string(), serde_json::json!(m));
    }
    StateBehaviourDef {
        class: class.to_string(),
        fields,
    }
}

fn estado(
    name: &str,
    clip: &str,
    speed: f32,
    tag: &str,
    behaviours: Vec<StateBehaviourDef>,
) -> StateDef {
    StateDef {
        name: name.to_string(),
        clip: clip.to_string(),
        speed,
        r#loop: true,
        blend: None,
        blend2d: None,
        root_motion: false,
        events: Vec::new(),
        tag: tag.to_string(),
        layer_index: 0,
        full_path: format!("Base Layer.{name}"),
        behaviours,
    }
}

fn controlador_sonda() -> AnimatorController {
    let mut deep = estado(
        "Deep",
        "walk",
        1.0,
        "",
        vec![behaviour("SondaSmbBehaviour", Some(3.0))],
    );
    deep.full_path = "Base Layer.Sub.Deep".to_string();
    let transicion = |from: &str, to: &str, param: &str| TransitionDef {
        from: from.to_string(),
        to: to.to_string(),
        conditions: vec![Condition {
            param: param.to_string(),
            op: ConditionOp::Eq,
            value: 1.0,
        }],
        fade: 0.0,
        exit_time: None,
        via_machine: None,
        exit_machine: None,
    };
    let mut via_walk = transicion("Walk", "Deep", "goDeep");
    via_walk.via_machine = Some("Base Layer.Sub".to_string());
    let mut via_idle = transicion("Idle", "Deep", "goDeep");
    via_idle.via_machine = Some("Base Layer.Sub".to_string());
    let mut salida = transicion("Deep", "Idle", "goOut");
    salida.exit_machine = Some("Base Layer.Sub".to_string());
    AnimatorController {
        parameters: vec![
            ParamDef {
                name: "goDeep".to_string(),
                kind: ParamKind::Bool,
                default: 0.0,
            },
            ParamDef {
                name: "goOut".to_string(),
                kind: ParamKind::Bool,
                default: 0.0,
            },
        ],
        states: vec![
            estado(
                "Idle",
                "idle",
                2.0,
                "EnSuelo",
                vec![
                    behaviour("SondaSmbBehaviour", Some(2.5)),
                    behaviour("SondaSmbExplosivo", None),
                ],
            ),
            estado(
                "Walk",
                "walk",
                1.0,
                "",
                vec![behaviour("SondaSmbDerivado", None)],
            ),
            deep,
        ],
        transitions: vec![via_walk, via_idle, salida],
        default_state: "Idle".to_string(),
        layers: vec![LayerDef {
            name: "Base Layer".to_string(),
            index: 0,
        }],
        state_machines: vec![
            StateMachineDef {
                path: "Base Layer".to_string(),
                layer_index: 0,
                behaviours: vec![behaviour("SondaSmbBehaviour", Some(7.0))],
            },
            StateMachineDef {
                path: "Base Layer.Sub".to_string(),
                layer_index: 0,
                behaviours: vec![behaviour("SondaSmbBehaviour", Some(11.0))],
            },
        ],
    }
}

/// Mismo nombre de controlador, contenido distinto: sin Deep ni
/// sub-máquina y otra `marca` en Idle. La caché debe invalidar.
fn controlador_sonda_v2() -> AnimatorController {
    let mut c = controlador_sonda();
    c.states.retain(|e| e.name != "Deep");
    c.state_machines.retain(|m| m.path != "Base Layer.Sub");
    c.transitions.clear();
    c.states[0].behaviours[0] = behaviour("SondaSmbBehaviour", Some(9.5));
    c
}

fn duracion(clip: &str) -> Option<f32> {
    match clip {
        "idle" => Some(2.0),
        "walk" => Some(1.0),
        _ => None,
    }
}

/// CRC32 IEEE, el mismo hash que `Animator.StringToHash` de Unity y
/// de la fachada (ver SondaHashAnimator).
fn string_to_hash(texto: &str) -> i32 {
    if texto.is_empty() {
        return 0;
    }
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in texto.bytes() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    (!crc) as i32
}

struct PuenteSmb {
    escena: Arc<Mutex<SceneState>>,
    controlador: Arc<Mutex<AnimatorController>>,
    cache: Arc<Mutex<AnimatorMetadataCache>>,
}

impl SceneBridge for PuenteSmb {
    fn get_transform(&self, entity_id: u64) -> Option<TransformFfi> {
        let escena = self.escena.lock().ok()?;
        let ent = escena.get_entity(entity_id)?;
        Some(TransformFfi {
            position: ent.transform.position,
            rotation: ent.transform.rotation_quat(),
            scale: ent.transform.scale,
        })
    }

    fn set_transform(&self, entity_id: u64, transform: TransformFfi) -> bool {
        let Ok(mut escena) = self.escena.lock() else {
            return false;
        };
        let Some(ent) = escena.get_entity_mut(entity_id) else {
            return false;
        };
        ent.transform.position = transform.position;
        ent.transform.set_rotation_quat(transform.rotation);
        ent.transform.scale = transform.scale;
        true
    }

    fn get_parent(&self, entity_id: u64) -> Option<u64> {
        self.escena
            .lock()
            .ok()?
            .get_entity(entity_id)
            .and_then(|e| e.parent)
    }

    fn get_children(&self, entity_id: u64) -> Vec<u64> {
        let Ok(escena) = self.escena.lock() else {
            return Vec::new();
        };
        escena
            .get_entity(entity_id)
            .map(|e| e.children.clone())
            .unwrap_or_default()
    }

    fn get_entity_name(&self, entity_id: u64) -> Option<String> {
        self.escena
            .lock()
            .ok()?
            .get_entity(entity_id)
            .map(|e| e.name.clone())
    }

    fn set_parent(&self, entity_id: u64, parent_id: Option<u64>) -> bool {
        let Ok(mut escena) = self.escena.lock() else {
            return false;
        };
        escena.reparent(entity_id, parent_id)
    }

    fn create_empty_entity(&self, name: &str) -> Option<u64> {
        let Ok(mut escena) = self.escena.lock() else {
            return None;
        };
        let nombre = if name.is_empty() { "Entity" } else { name };
        Some(escena.create_entity(nombre.to_string(), vec!["Transform".to_string()]))
    }

    fn animator_state_machine_json(&self, entity_id: u64) -> Option<String> {
        let escena = self.escena.lock().ok()?;
        let ent = escena.get_entity(entity_id)?;
        let animator = ent.animator.as_ref()?;
        if animator.controller.is_empty() {
            return None;
        }
        let controlador = self.controlador.lock().ok()?;
        let mut cache = self.cache.lock().ok()?;
        let (json, _de_cache) =
            cache.get_or_build(&controlador, &animator.controller, &|st| {
                duracion(&st.clip)
            });
        Some(json)
    }
}

fn en_ci() -> bool {
    std::env::var_os("CI").is_some_and(|v| v != "false" && !v.is_empty())
}

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave]
        .as_i64()
        .unwrap_or_else(|| panic!("{clave} en {v}"))
}

#[test]
fn e2e_state_machine_behaviour() {
    let _ = env_logger::builder().is_test(true).try_init();

    let assembly_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../managed/GlassEngine.Core/bin/Debug/net8.0");
    if !assembly_dir.join("GlassEngine.Core.dll").exists() {
        assert!(
            !en_ci(),
            "en CI la DLL debe existir (dotnet build precede a cargo test): no existe {}",
            assembly_dir.display()
        );
        eprintln!(
            "SKIP declarado por entorno: no existe {} (sin dotnet no hay DLL; en CI se compila antes de cargo test)",
            assembly_dir.display()
        );
        return;
    }

    // Escena real con una entidad Animator + controlador de la sonda.
    let escena = Arc::new(Mutex::new(SceneState::new()));
    let entidad = {
        let mut escena = escena.lock().unwrap();
        let id = escena.create_entity(
            "SondaSmb".to_string(),
            vec!["Transform".to_string(), "Animator".to_string()],
        );
        let ent = escena.get_entity_mut(id).expect("entidad creada");
        ent.animator = Some(AnimatorData {
            controller: "sonda_smb".to_string(),
            ..Default::default()
        });
        id
    };

    std::env::set_var("GLASS_SMB", "1");
    std::env::set_var("GLASS_SMB_ENTITY", entidad.to_string());
    let controlador_compartido = Arc::new(Mutex::new(controlador_sonda()));
    let cache_compartida = Arc::new(Mutex::new(AnimatorMetadataCache::default()));
    register_scene_bridge(Box::new(PuenteSmb {
        escena: escena.clone(),
        controlador: controlador_compartido.clone(),
        cache: cache_compartida.clone(),
    }));

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        assert!(!en_ci(), "en CI CoreCLR debe inicializar: {e:?}");
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
        std::env::remove_var("GLASS_SMB");
        std::env::remove_var("GLASS_SMB_ENTITY");
        return;
    }

    // Avance real de la FSM, despachando cada callback por el host.
    let controlador = controlador_sonda();
    let mut anim = AnimatorData {
        controller: "sonda_smb".to_string(),
        ..Default::default()
    };
    // (dt, Play pendiente, parámetro a fijar antes del frame)
    type FrameSonda = (
        f32,
        Option<(&'static str, f32)>,
        Option<(&'static str, f32)>,
    );
    let frames: [FrameSonda; 9] = [
        (0.0, None, None), // alta: MachineEnter raíz + Enter Idle
        (0.1, None, None), // Update Idle
        (0.1, Some(("Walk", 0.5)), None), // fundido: Update Idle + Enter Walk
        (0.1, None, None), // fundido: Update Idle + Update Walk
        (0.5, None, None), // completa: Exit Idle + Update Walk
        (0.1, None, Some(("goDeep", 1.0))), // Entry Sub: Exit Walk + MachineEnter Sub + Enter Deep
        (0.1, Some(("Idle", 0.0)), Some(("goDeep", 0.0))), // Play directo fuera: sin MachineExit
        (0.1, None, Some(("goDeep", 1.0))), // Entry Sub otra vez
        (0.1, None, Some(("goOut", 1.0))),  // Exit Sub: MachineExit Sub
    ];
    for (dt, play, param) in frames {
        if let Some((nombre, valor)) = param {
            anim.params.insert(nombre.to_string(), valor);
        }
        if param == Some(("goOut", 1.0)) {
            anim.params.insert("goDeep".to_string(), 0.0);
        }
        if let Some((destino, fade)) = play {
            anim.pending_play = Some((destino.to_string(), fade));
        }
        let out = anim.advance(dt, &controlador, duracion);
        for callback in &out.state_callbacks {
            assert!(
                host.dispatch_state_machine_behaviour(entidad, "sonda_smb", callback),
                "la fachada debe exportar DispatchStateMachineBehaviour"
            );
        }
    }

    let json = host
        .smb_probe()
        .expect("la fachada debe exportar SmbProbeRun y la sonda debe estar gated-on");
    eprintln!("sonda smb: {json}");
    let v: serde_json::Value = serde_json::from_str(&json).expect("JSON de sonda válido");

    // Orden exacto de callbacks registrados en C#.
    let registro: Vec<String> = v["registro"]
        .as_array()
        .expect("registro array")
        .iter()
        .map(|e| e.as_str().unwrap_or_default().to_string())
        .collect();
    let tipos: Vec<&str> = registro
        .iter()
        .map(|e| e.split(':').next().unwrap_or_default())
        .collect();
    assert_eq!(
        tipos,
        vec![
            "MachineEnter", // raíz, alta
            "Enter",        // Idle
            "Update",       // Idle
            "ExplosivoUpdate",
            "Update", // Idle (fundido)
            "ExplosivoUpdate",
            "Enter",  // Walk
            "Update", // Idle (fundido)
            "ExplosivoUpdate",
            "Update",       // Walk
            "Exit",         // Idle
            "Update",       // Walk
            "Exit",         // Walk
            "MachineEnter", // Sub por Entry
            "Enter",        // Deep
            "Exit",         // Deep (Play directo: sin MachineExit)
            "Enter",        // Idle
            "Exit",         // Idle
            "MachineEnter", // Sub por Entry otra vez
            "Enter",        // Deep
            "Exit",         // Deep
            "MachineExit",  // Sub por Exit
            "Enter",        // Idle
        ],
        "orden de callbacks: {registro:?}"
    );
    // MachineEnter/MachineExit de la sub-máquina con el hash de su
    // ruta completa, no el del estado.
    assert_eq!(
        registro[13],
        format!("MachineEnter:{}", string_to_hash("Base Layer.Sub")),
        "machine enter sub: {registro:?}"
    );
    assert_eq!(
        registro[21],
        format!("MachineExit:{}", string_to_hash("Base Layer.Sub")),
        "machine exit sub: {registro:?}"
    );

    // MachineEnter con el hash de la ruta de la máquina.
    assert_eq!(
        registro[0],
        format!("MachineEnter:{}", string_to_hash("Base Layer")),
        "machine enter: {registro:?}"
    );
    // Enter Idle medido: shortNameHash, capa 0, normalized 0,
    // length 2, speed 2, tagHash de EnSuelo.
    assert_eq!(
        registro[1],
        format!(
            "Enter:{}:0:0:2:2:{}",
            string_to_hash("Idle"),
            string_to_hash("EnSuelo")
        ),
        "enter idle: {registro:?}"
    );
    // Update Idle: state_time 0,1s x speed 2 = 0,2; normalized 0,1.
    assert_eq!(
        registro[2],
        format!(
            "Update:{}:0:0.1:2:2:{}",
            string_to_hash("Idle"),
            string_to_hash("EnSuelo")
        ),
        "update idle: {registro:?}"
    );

    // GetBehaviour(s): base Idle + derivado Walk + base Deep +
    // base máquina raíz + base sub-máquina.
    assert_eq!(conteo(&v, "get_behaviours_base_count"), 5, "{v}");
    assert_eq!(conteo(&v, "contiene_ultima"), 1, "{v}");
    assert_eq!(conteo(&v, "get_behaviours_ausente_es_null"), 1, "{v}");
    assert_eq!(conteo(&v, "get_behaviour_ausente_es_null"), 1, "{v}");
    assert_eq!(conteo(&v, "get_behaviours_por_hash_count"), 1, "{v}");
    assert_eq!(v["marca"].as_f64(), Some(2.5), "marca serializada: {v}");
    assert_eq!(conteo(&v, "explosivo_updates"), 3, "{v}");
    assert_eq!(conteo(&v, "animator_entity"), entidad as i64, "{v}");
    assert_eq!(conteo(&v, "layer_count"), 1, "{v}");
    assert_eq!(v["layer_name_0"].as_str(), Some("Base Layer"), "{v}");

    // Caché de metadatos: mismo nombre de controlador, contenido
    // nuevo. El registro C# debe reconstruirse (marca nueva,
    // instancias nuevas, sin Deep/Sub) y la caché Rust debe haber
    // reconstruido al menos dos veces con algún acierto.
    *controlador_compartido.lock().unwrap() = controlador_sonda_v2();
    let json2 = host
        .smb_probe()
        .expect("la sonda debe responder tras cambiar el controlador");
    eprintln!("sonda smb v2: {json2}");
    let v2: serde_json::Value =
        serde_json::from_str(&json2).expect("JSON de sonda v2 válido");
    assert_eq!(conteo(&v2, "get_behaviours_base_count"), 3, "{v2}");
    assert_eq!(v2["marca"].as_f64(), Some(9.5), "marca nueva: {v2}");
    assert_eq!(
        conteo(&v2, "contiene_ultima"),
        0,
        "instancias reconstruidas, no las viejas: {v2}"
    );
    assert_eq!(conteo(&v2, "get_behaviours_por_hash_count"), 1, "{v2}");
    {
        let cache = cache_compartida.lock().unwrap();
        assert!(
            cache.reconstrucciones >= 2,
            "reconstrucciones={}",
            cache.reconstrucciones
        );
        assert!(cache.aciertos >= 1, "aciertos={}", cache.aciertos);
    }

    register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
    std::env::remove_var("GLASS_SMB");
    std::env::remove_var("GLASS_SMB_ENTITY");
}
