//! Sonda E2E real Rust+CoreCLR+C# del bloque abiertos
//! (blink/recarga/cursor).
//!
//! Ejecuta en la fachada `AbiertosProbe`: grafo y arma sintéticos
//! con listas polimórficas `[SerializeReference]` alimentadas con
//! el sobre exacto del ripper (`{rid, type:{class,ns,asm}, data}`),
//! parámetro vector del Animator contra el almacén nativo y
//! Cursor de la fachada. Asserts sobre valores medidos, sin ningún
//! `true` escrito:
//! - El grafo trae 2 parámetros y la búsqueda por clave
//!   "blinkTarget" encuentra el vector (1,2,3): antes del arreglo
//!   la lista nacía vacía/null y esa búsqueda era el ERROR
//!   blink-target persistente.
//! - rid compartido = misma instancia; rid -2 = null.
//! - Contador 30/60 → disparo 29/60 → recarga 30/59: antes el
//!   módulo nacía null y el contador no caía ni se restauraba.
//! - Animator.SetVector/GetVector por nombre (4,5,6) y por hash
//!   CRC32 (7,8,9) contra el puente nativo de este test.
//! - Cursor.lockState=Locked (1) y visible=false en la fachada.
//!
//! Skip declarado por entorno sin dotnet/DLL (la VM de desarrollo
//! no tiene dotnet); en CI, donde dotnet build precede a cargo
//! test, corre de verdad y un skip es fallo. La sonda C# está
//! gated por GLASS_ABIERTOS=1 y este test la enciende solo para sí.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glass_core::scene::SceneState;
use glass_scripting::bridge::SceneBridge;
use glass_scripting::{register_scene_bridge, ScriptHost, TransformFfi};

/// Adaptador de escena real para la sonda: entidad vacía y
/// jerarquía como el puente de la app, más el almacén vector del
/// Animator por entidad (misma semántica que `params_vector`).
struct PuenteEscenaReal {
    escena: Arc<Mutex<SceneState>>,
    vectores: Mutex<HashMap<(u64, String), [f32; 3]>>,
}

impl SceneBridge for PuenteEscenaReal {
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

    fn animator_set_vector(&self, entity_id: u64, param: &str, value: [f32; 3]) -> bool {
        if self
            .escena
            .lock()
            .map(|e| e.get_entity(entity_id).is_none())
            .unwrap_or(true)
        {
            return false;
        }
        self.vectores
            .lock()
            .map(|mut v| {
                v.insert((entity_id, param.to_string()), value);
            })
            .is_ok()
    }

    fn animator_get_vector(&self, entity_id: u64, param: &str) -> Option<[f32; 3]> {
        self.vectores
            .lock()
            .ok()?
            .get(&(entity_id, param.to_string()))
            .copied()
    }
}

fn en_ci() -> bool {
    std::env::var_os("CI").is_some_and(|v| v != "false" && !v.is_empty())
}

fn numero(v: &serde_json::Value, clave: &str) -> f64 {
    v[clave]
        .as_f64()
        .unwrap_or_else(|| panic!("{clave} en {v}"))
}

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave]
        .as_i64()
        .unwrap_or_else(|| panic!("{clave} en {v}"))
}

fn asertar(v: &serde_json::Value) {
    // Blink: grafo con parámetros y vector encontrado por clave.
    assert_eq!(conteo(v, "parametros"), 2, "parámetros del grafo: {v}");
    assert_eq!(
        conteo(v, "blink_encontrado"),
        1,
        "blinkTarget por clave: {v}"
    );
    assert_eq!(numero(v, "blink_x"), 1.0, "blink x: {v}");
    assert_eq!(numero(v, "blink_y"), 2.0, "blink y: {v}");
    assert_eq!(numero(v, "blink_z"), 3.0, "blink z: {v}");
    assert_eq!(
        conteo(v, "compartido_misma_instancia"),
        1,
        "rid compartido misma instancia: {v}"
    );
    assert_eq!(conteo(v, "nulo_es_null"), 1, "rid -2 null: {v}");
    // Recarga: caída tras disparo y restauración tras recargar.
    assert_eq!(conteo(v, "antes_cargador"), 30, "antes cargador: {v}");
    assert_eq!(conteo(v, "antes_reserva"), 60, "antes reserva: {v}");
    assert_eq!(conteo(v, "tras_disparo_cargador"), 29, "disparo cae: {v}");
    assert_eq!(
        conteo(v, "tras_disparo_reserva"),
        60,
        "disparo reserva: {v}"
    );
    assert_eq!(
        conteo(v, "tras_recarga_cargador"),
        30,
        "recarga restaura: {v}"
    );
    assert_eq!(
        conteo(v, "tras_recarga_reserva"),
        59,
        "recarga reserva: {v}"
    );
    // Animator vector nombre + hash.
    assert_eq!(numero(v, "vector_nombre_x"), 4.0, "vector nombre x: {v}");
    assert_eq!(numero(v, "vector_nombre_y"), 5.0, "vector nombre y: {v}");
    assert_eq!(numero(v, "vector_nombre_z"), 6.0, "vector nombre z: {v}");
    assert_eq!(numero(v, "vector_hash_x"), 7.0, "vector hash x: {v}");
    assert_eq!(numero(v, "vector_hash_y"), 8.0, "vector hash y: {v}");
    assert_eq!(numero(v, "vector_hash_z"), 9.0, "vector hash z: {v}");
    // Cursor fachada Locked + invisible.
    assert_eq!(conteo(v, "cursor_modo"), 1, "cursor Locked: {v}");
    assert_eq!(conteo(v, "cursor_visible"), 0, "cursor invisible: {v}");
    // Cableado HUD .142: heredado privado, SerializeField de otra
    // copia y Awake tras deserializar (sin NRE de HUD).
    assert_eq!(conteo(v, "hud_contents"), 1, "m_Contents heredado: {v}");
    assert_eq!(conteo(v, "hud_foraneo"), 1, "SerializeField foraneo: {v}");
    assert_eq!(conteo(v, "awake_vio_contents"), 1, "Awake tras campos: {v}");
    // .153 lote: activar en la primera pasada no despierta Awake;
    // la segunda pasada rellena la referencia y Awake la ve.
    assert_eq!(
        conteo(v, "lote_awake_tras_primera"),
        0,
        "Awake no corre en primera pasada: {v}"
    );
    assert_eq!(
        conteo(v, "lote_segunda_codigo"),
        0,
        "segunda pasada no rechazada -3: {v}"
    );
    assert_eq!(
        conteo(v, "lote_awake_vio_contents"),
        1,
        "Awake ve referencia de segunda pasada: {v}"
    );
    // .146 blink primer Play: OnEnable del sub-objeto SO tras
    // deserializar todo el asset (antes veía 0 parámetros).
    assert_eq!(
        conteo(v, "so_parametros_vistos"),
        2,
        "OnEnable hijo ve parámetros del contenedor: {v}"
    );
    assert_eq!(conteo(v, "so_onenable_hijo"), 1, "OnEnable hijo una vez: {v}");
    assert_eq!(
        conteo(v, "so_onenable_contenedor"),
        1,
        "OnEnable contenedor una vez: {v}"
    );
    assert_eq!(
        conteo(v, "so_segunda_misma_instancia"),
        1,
        "segunda resolución misma instancia: {v}"
    );
    // .152 blink primer Play: ciclo SO de domain reload. Sin el
    // ciclo los deltas eran 0 (único OnEnable en Edit) y el
    // registro runtime no se reconstruía para Play.
    assert_eq!(
        conteo(v, "so_delta_ondisable_ciclo1"),
        1,
        "OnDisable SO en domain reload: {v}"
    );
    assert_eq!(
        conteo(v, "so_registro_tras_disable"),
        0,
        "registro runtime borrado en OnDisable: {v}"
    );
    assert_eq!(
        conteo(v, "so_delta_onenable_ciclo1"),
        1,
        "OnEnable SO tras domain reload: {v}"
    );
    assert_eq!(
        conteo(v, "so_registro_tras_enable"),
        2,
        "registro runtime reconstruido en OnEnable: {v}"
    );
    assert_eq!(
        conteo(v, "so_blink_tras_enable"),
        1,
        "blinkTarget (1,2,3) en el registro tras el ciclo: {v}"
    );
    assert_eq!(
        conteo(v, "so_delta_onenable_ciclo2"),
        2,
        "segundo ciclo: un OnEnable más, sin duplicar: {v}"
    );
    assert_eq!(
        conteo(v, "so_registro_tras_ciclo2"),
        2,
        "registro sin duplicar tras segundo ciclo: {v}"
    );
    assert_eq!(
        conteo(v, "so_secuencia_ciclo"),
        1,
        "secuencia off/on/off/on por ResetUserStatics real: {v}"
    );
    assert_eq!(
        conteo(v, "so_reentrante_delta_ondisable"),
        1,
        "SO resuelto en OnDisable recibe su OnDisable: {v}"
    );
    assert_eq!(
        conteo(v, "so_reentrante_delta_onenable"),
        1,
        "SO reentrante un solo OnEnable por ciclo: {v}"
    );
}

#[test]
fn e2e_abiertos_blink_recarga_cursor() {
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
    std::env::set_var("GLASS_ABIERTOS", "1");
    register_scene_bridge(Box::new(PuenteEscenaReal {
        escena: Arc::new(Mutex::new(SceneState::new())),
        vectores: Mutex::new(HashMap::new()),
    }));

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        assert!(!en_ci(), "en CI CoreCLR debe inicializar: {e:?}");
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
        std::env::remove_var("GLASS_ABIERTOS");
        return;
    }

    for pasada in 1..=2 {
        let json = host
            .abiertos_probe()
            .expect("la fachada debe exportar AbiertosProbeRun y la sonda debe estar gated-on");
        let v: serde_json::Value = serde_json::from_str(&json).expect("JSON de sonda válido");
        eprintln!("sonda abiertos pasada {pasada}: {json}");
        asertar(&v);
    }

    register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
    std::env::remove_var("GLASS_ABIERTOS");
}
