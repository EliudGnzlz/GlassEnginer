//! Sonda E2E real Rust+CoreCLR+C# del dorado layout-ui.
//!
//! Ejecuta en la fachada el escenario fijo de `LayoutDoradoProbe`
//! (padre 200x100 con HorizontalLayoutGroup spacing 10, 3 hijos
//! 50x20, hijo1 con LayoutElement.ignoreLayout) y aserta los
//! valores medidos, sin ningún `true` escrito:
//! - x de los hijos 25/0/85: el grupo coloca hijo0 e hijo2 con
//!   spacing y el hijo1 ignoreLayout queda sin tocar en 0.
//! - Cola por raíz: marcar la misma raíz 3 veces reconstruye 1;
//!   marcar dos raíces distintas reconstruye 2.
//! - Ascenso desde un hijo: marcar hijo0 reconstruye su raíz 1
//!   vez y hijo0 sigue en x=25.
//! - ContentSizeFitter PreferredSize horizontal: el padre queda
//!   en sizeDelta 110x100 (2 hijos en layout de 50 + spacing 10).
//! - Fases por eje con centinelas: Vertical, Horizontal y Grid
//!   corren una fase y el eje contrario queda en su centinela;
//!   corre la otra y el primer eje no se mueve.
//! - Anidado Grid→Horizontal: el nieto recibe el alto nuevo que
//!   el Grid asigna a su padre en la fase vertical (80, y=40);
//!   si esa fase corriera bottom-up repartiría el alto viejo
//!   (10, y=5) y este dorado fallaría.
//! - ContentSizeFitter solo vertical (90x60, ancho intacto) y
//!   AspectRatioFitter en WidthControlsHeight (80x40) y
//!   HeightControlsWidth (120x60).
//!
//! La sonda se llama dos veces y ambas deben dar los mismos
//! dorados: cada medición reconstruye el escenario limpio, así
//! que la doble invocación del protocolo de búfer es idempotente.
//!
//! El puente de escena del test es un adaptador fino sobre una
//! `SceneState` real de glass_core —la misma creación de entidad
//! vacía, reparentado y enumeración de hijos que usa el puente
//! de la app—, porque el escenario nace con `new GameObject()`:
//! sin puente no hay entidad nativa y el recorrido de
//! descendientes de la fachada no encuentra los controladores
//! (medido en CI: posiciones 0 y fitter sin aplicar, con los
//! deltas de cola correctos).
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada (la VM de
//! desarrollo no tiene dotnet) el test se salta con evidencia en
//! el log; en CI, donde dotnet build precede a cargo test, corre
//! de verdad —y ahí un skip es fallo, no salida silenciosa—. La
//! sonda C# está gated por GLASS_LAYOUT_DORADO=1 y este test la
//! enciende solo para sí.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glass_core::scene::SceneState;
use glass_scripting::bridge::SceneBridge;
use glass_scripting::{register_scene_bridge, ScriptHost, TransformFfi};

/// Adaptador de escena real para la sonda: misma semántica que
/// `EngineSceneBridge` de la app para entidad vacía y jerarquía.
struct PuenteEscenaReal {
    escena: Arc<Mutex<SceneState>>,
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

fn asertar_dorados(v: &serde_json::Value) {
    assert_eq!(
        numero(v, "hijo0_x"),
        25.0,
        "hijo0 colocado por el grupo: {v}"
    );
    assert_eq!(
        numero(v, "hijo1_x"),
        0.0,
        "hijo1 ignoreLayout sin tocar: {v}"
    );
    assert_eq!(numero(v, "hijo2_x"), 85.0, "hijo2 tras spacing: {v}");
    // La fase vertical reparte el alto del padre (100) a los hijos
    // en layout: y=50 centrado; el ignoreLayout queda en 0.
    assert_eq!(numero(v, "hijo0_y"), 50.0, "hijo0 alto repartido: {v}");
    assert_eq!(numero(v, "hijo1_y"), 0.0, "hijo1 ignoreLayout sin tocar: {v}");
    assert_eq!(numero(v, "hijo2_y"), 50.0, "hijo2 alto repartido: {v}");
    assert_eq!(
        conteo(v, "cola_misma_raiz_delta"),
        1,
        "misma raíz marcada 3 veces reconstruye 1: {v}"
    );
    assert_eq!(
        conteo(v, "cola_raices_distintas_delta"),
        2,
        "dos raíces distintas reconstruyen 2: {v}"
    );
    assert_eq!(
        conteo(v, "ascenso_delta"),
        1,
        "marcar un hijo reconstruye su raíz 1 vez: {v}"
    );
    assert_eq!(
        numero(v, "ascenso_hijo0_x"),
        25.0,
        "hijo0 sigue en su sitio tras el ascenso: {v}"
    );
    assert_eq!(
        numero(v, "fitter_size_delta_x"),
        110.0,
        "fitter PreferredSize: 50+10+50: {v}"
    );
    assert_eq!(
        numero(v, "fitter_size_delta_y"),
        100.0,
        "fitter solo horizontal: el alto no cambia: {v}"
    );
    // Aislamiento de fase, Vertical: la horizontal coloca x=100
    // (ancho controlado 200) sin tocar el centinela y=9 ni
    // sizeDelta.y=20; la vertical coloca y=190/155 sin mover x.
    assert_eq!(numero(v, "vert_x_tras_h"), 100.0, "vertical fase H x: {v}");
    assert_eq!(numero(v, "vert_y_tras_h"), 9.0, "vertical fase H no toca y: {v}");
    assert_eq!(
        numero(v, "vert_size_y_tras_h"),
        20.0,
        "vertical fase H no toca sizeDelta.y: {v}"
    );
    assert_eq!(numero(v, "vert_x_tras_v"), 100.0, "vertical fase V no mueve x: {v}");
    assert_eq!(numero(v, "vert_y_tras_v"), 190.0, "vertical fase V hijo0 y: {v}");
    assert_eq!(
        numero(v, "vert_hijo1_y_tras_v"),
        155.0,
        "vertical fase V hijo1 tras spacing: {v}"
    );
    // Aislamiento de fase, Horizontal: la vertical reparte el alto
    // 100 (y=50) sin tocar el centinela x=7 ni sizeDelta.x=50; la
    // horizontal coloca x=25 sin mover y.
    assert_eq!(numero(v, "horiz_x_tras_v"), 7.0, "horizontal fase V no toca x: {v}");
    assert_eq!(numero(v, "horiz_y_tras_v"), 50.0, "horizontal fase V y: {v}");
    assert_eq!(
        numero(v, "horiz_size_x_tras_v"),
        50.0,
        "horizontal fase V no toca sizeDelta.x: {v}"
    );
    assert_eq!(numero(v, "horiz_x_tras_h"), 25.0, "horizontal fase H x: {v}");
    assert_eq!(numero(v, "horiz_y_tras_h"), 50.0, "horizontal fase H no mueve y: {v}");
    // Aislamiento de fase, Grid celda 40x30 spacing 10/5 2 columnas:
    // la horizontal coloca hijo1 x=70 sin tocar centinela y=9 ni
    // sizeDelta.y=10; la vertical coloca hijo2 y=150 (segunda fila)
    // sin mover el x=70 de hijo1.
    assert_eq!(numero(v, "grid_x_tras_h"), 70.0, "grid fase H hijo1 x: {v}");
    assert_eq!(numero(v, "grid_y_tras_h"), 9.0, "grid fase H no toca y: {v}");
    assert_eq!(
        numero(v, "grid_size_y_tras_h"),
        10.0,
        "grid fase H no toca sizeDelta.y: {v}"
    );
    assert_eq!(numero(v, "grid_x_tras_v"), 70.0, "grid fase V no mueve x: {v}");
    assert_eq!(
        numero(v, "grid_hijo2_y_tras_v"),
        150.0,
        "grid fase V hijo2 segunda fila: {v}"
    );
    // Anidado top-down: el Grid asigna al grupo hijo sizeDelta.y=80
    // e y=160 en la fase vertical y el grupo reparte después ese
    // alto al nieto (sizeDelta.y=80, y=40, x=25 de la fase H).
    // Bottom-up daría nieto 10/y=5.
    assert_eq!(
        numero(v, "anidado_inner_size_y"),
        80.0,
        "grid asigna alto al grupo hijo: {v}"
    );
    assert_eq!(numero(v, "anidado_inner_y"), 160.0, "grupo hijo y: {v}");
    assert_eq!(numero(v, "anidado_nieto_x"), 25.0, "nieto x fase H: {v}");
    assert_eq!(
        numero(v, "anidado_nieto_y"),
        40.0,
        "nieto y con alto nuevo (top-down): {v}"
    );
    assert_eq!(
        numero(v, "anidado_nieto_size_y"),
        80.0,
        "nieto sizeDelta.y con alto nuevo (top-down): {v}"
    );
    // Fitters por eje.
    assert_eq!(
        numero(v, "fitter_vertical_size_x"),
        90.0,
        "fitter solo vertical: el ancho no cambia: {v}"
    );
    assert_eq!(
        numero(v, "fitter_vertical_size_y"),
        60.0,
        "fitter vertical PreferredSize: 20+10+30: {v}"
    );
    assert_eq!(numero(v, "aspecto_ancho_x"), 80.0, "aspecto ancho intacto: {v}");
    assert_eq!(
        numero(v, "aspecto_ancho_y"),
        40.0,
        "WidthControlsHeight ratio 2: 80/2: {v}"
    );
    assert_eq!(
        numero(v, "aspecto_alto_x"),
        120.0,
        "HeightControlsWidth ratio 2: 60*2: {v}"
    );
    assert_eq!(numero(v, "aspecto_alto_y"), 60.0, "aspecto alto intacto: {v}");
    // Anidado top-down horizontal: el Grid asigna ancho 100 al
    // grupo vertical hijo y este reparte ese ancho al nieto
    // (sizeDelta.x=100, x=50); bottom-up daría 10/x=5.
    assert_eq!(numero(v, "anidado_h_nieto_x"), 50.0, "nieto H x top-down: {v}");
    assert_eq!(
        numero(v, "anidado_h_nieto_size_x"),
        100.0,
        "nieto H sizeDelta.x top-down: {v}"
    );
    assert_eq!(numero(v, "anidado_h_nieto_y"), 70.0, "nieto H y: {v}");
    // El fitter vertical dimensiona antes de que el grupo coloque:
    // hijos en y=50/15 dentro del alto nuevo 60.
    assert_eq!(
        numero(v, "fitter_vertical_hijo0_y"),
        50.0,
        "fitter vertical hijo0 y: {v}"
    );
    assert_eq!(
        numero(v, "fitter_vertical_hijo1_y"),
        15.0,
        "fitter vertical hijo1 y: {v}"
    );
    // Aspecto en grupo: la fase vertical estira el alto a 100 y
    // HeightControlsWidth recalcula el ancho a 200.
    assert_eq!(
        numero(v, "aspecto_grupo_size_x"),
        200.0,
        "aspecto en grupo ancho recalculado en fase V: {v}"
    );
    assert_eq!(
        numero(v, "aspecto_grupo_size_y"),
        100.0,
        "aspecto en grupo alto estirado: {v}"
    );
    // Preferred 0 declarado ocupa 0: hijo0 x=0, hijo1 x=25.
    assert_eq!(numero(v, "pref_cero_hijo0_x"), 0.0, "preferred 0 hijo0 x: {v}");
    assert_eq!(numero(v, "pref_cero_hijo1_x"), 25.0, "preferred 0 hijo1 x: {v}");
    // Aspecto WidthControlsHeight en grupo vertical: el alto se
    // recalcula a 50 en la fase horizontal y el hermano se coloca
    // debajo en la vertical (y=140).
    assert_eq!(
        numero(v, "aspecto_grupo_v_size_y"),
        50.0,
        "aspecto en grupo vertical alto recalculado: {v}"
    );
    assert_eq!(
        numero(v, "aspecto_grupo_v_hermano_y"),
        140.0,
        "hermano bajo el alto recalculado: {v}"
    );
    // Empate de fitter a igual prioridad: manda el máximo (50),
    // no el primer componente (0).
    assert_eq!(
        numero(v, "fitter_empate_size_x"),
        50.0,
        "fitter empate igual prioridad gana el máximo: {v}"
    );
}

#[test]
fn e2e_dorado_layout() {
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
    // La sonda C# solo responde con la variable encendida.
    std::env::set_var("GLASS_LAYOUT_DORADO", "1");
    register_scene_bridge(Box::new(PuenteEscenaReal {
        escena: Arc::new(Mutex::new(SceneState::new())),
    }));

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        assert!(!en_ci(), "en CI CoreCLR debe inicializar: {e:?}");
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
        std::env::remove_var("GLASS_LAYOUT_DORADO");
        return;
    }

    for pasada in 1..=2 {
        let json = host
            .layout_dorado_probe()
            .expect("la fachada debe exportar LayoutDoradoProbeRun y la sonda debe estar gated-on");
        let v: serde_json::Value = serde_json::from_str(&json).expect("JSON de sonda válido");
        eprintln!("sonda layout dorado pasada {pasada}: {json}");
        asertar_dorados(&v);
    }

    register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
    std::env::remove_var("GLASS_LAYOUT_DORADO");
}
