//! Sonda E2E real Rust+CoreCLR+C# del puente Canvas/DDOL.
//!
//! Mide, sin ningún `true` escrito:
//! - La fase Canvas corre en Edit (sin Play, sin tick de scripts):
//!   el suscriptor `Canvas.willRenderCanvases` y los elementos
//!   registrados para layout/gráfico se reconstruyen una vez y la
//!   cola queda drenada (la segunda fase reconstruye 0).
//! - La consulta DDOL por la API pública
//!   (`Object.IsDontDestroyOnLoad`): raíz marcada e hijo sin flag
//!   propio true (también vía Component), no marcada false.
//! - Tras un cambio de escena real (`repartir_cambio_escena` de
//!   glass_core, el mismo reparto que aplica la app) el
//!   superviviente sigue true y la no superviviente ya no existe.
//! - Tras Stop (teardown de instancias + restaurar la foto
//!   autorada previa a Play, la misma semántica de
//!   `restore_play_snapshot` de la app) la marca de Play ya no
//!   responde: raíz e hijo false.
//!
//! El puente de escena del test es un adaptador fino sobre una
//! `SceneState` real de glass_core —la misma escena y la misma
//! consulta `es_dont_destroy_on_load` que usa el puente de la
//! app—, no un falso que se auto-confirme.
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada (la VM de
//! desarrollo no tiene dotnet) el test se salta con evidencia en
//! el log; en CI, donde dotnet build precede a cargo test, corre
//! de verdad. La sonda C# está gated por GLASS_CANVAS_DDOL_PROBE=1
//! y este test la enciende solo para sí.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glass_core::scene::SceneState;
use glass_scripting::bridge::SceneBridge;
use glass_scripting::{register_scene_bridge, ScriptHost, TransformFfi};

/// Adaptador de escena real para la sonda: misma semántica que
/// `EngineSceneBridge` de la app para marcado y consulta DDOL.
struct PuenteEscenaReal {
    escena: Arc<Mutex<SceneState>>,
}

impl SceneBridge for PuenteEscenaReal {
    fn get_transform(&self, _entity_id: u64) -> Option<TransformFfi> {
        None
    }

    fn set_transform(&self, _entity_id: u64, _transform: TransformFfi) -> bool {
        false
    }

    fn get_parent(&self, entity_id: u64) -> Option<u64> {
        self.escena
            .lock()
            .ok()?
            .get_entity(entity_id)
            .and_then(|e| e.parent)
    }

    fn get_entity_name(&self, entity_id: u64) -> Option<String> {
        self.escena
            .lock()
            .ok()?
            .get_entity(entity_id)
            .map(|e| e.name.clone())
    }

    fn dont_destroy_on_load(&self, entity_id: u64) -> bool {
        let Ok(mut escena) = self.escena.lock() else {
            return false;
        };
        let Some(ent) = escena.get_entity_mut(entity_id) else {
            return false;
        };
        ent.dont_destroy_on_load = true;
        true
    }

    fn is_dont_destroy_on_load(&self, entity_id: u64) -> Option<bool> {
        let escena = self.escena.lock().ok()?;
        glass_core::scenes::es_dont_destroy_on_load(&escena.entities, entity_id)
    }
}

fn sonda(host: &mut ScriptHost, accion: i32, raiz: u64, hijo: u64, suelta: u64) -> serde_json::Value {
    let json = host
        .canvas_ddol_probe(accion, raiz, hijo, suelta)
        .expect("la fachada debe exportar CanvasDdolProbe y la sonda debe estar gated-on");
    serde_json::from_str(&json).expect("JSON de sonda válido")
}

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave].as_i64().unwrap_or_else(|| panic!("{clave} en {v}"))
}

fn bandera(v: &serde_json::Value, clave: &str) -> bool {
    v[clave].as_bool().unwrap_or_else(|| panic!("{clave} en {v}"))
}

#[test]
fn e2e_fase_canvas_en_edit_y_consulta_ddol() {
    let _ = env_logger::builder().is_test(true).try_init();

    let assembly_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../managed/GlassEngine.Core/bin/Debug/net8.0");
    if !assembly_dir.join("GlassEngine.Core.dll").exists() {
        eprintln!(
            "SKIP declarado por entorno: no existe {} (sin dotnet no hay DLL; en CI se compila antes de cargo test)",
            assembly_dir.display()
        );
        return;
    }
    // La sonda C# solo responde con la variable encendida.
    std::env::set_var("GLASS_CANVAS_DDOL_PROBE", "1");

    // Escena autorada: raíz con hijo y una entidad suelta.
    let escena = Arc::new(Mutex::new(SceneState::new()));
    let (raiz, hijo, suelta) = {
        let mut e = escena.lock().unwrap();
        let raiz = e.create_entity("RaizDdol".into(), vec!["Transform".into()]);
        let hijo = e.create_entity("HijoDdol".into(), vec!["Transform".into()]);
        assert!(e.reparent(hijo, Some(raiz)), "el hijo cuelga de la raíz");
        let suelta = e.create_entity("Suelta".into(), vec!["Transform".into()]);
        (raiz, hijo, suelta)
    };
    // Foto autorada previa a Play (la que Stop restaura en la app).
    let foto_autorada = escena.lock().unwrap().clone();
    register_scene_bridge(Box::new(PuenteEscenaReal {
        escena: escena.clone(),
    }));

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
        return;
    }

    // --- Preparar en Edit: sin Play, sin tick de scripts ---
    let antes = sonda(&mut host, 0, raiz, hijo, suelta);
    assert!(bandera(&antes, "preparada"), "sonda preparada: {antes}");
    assert!(!bandera(&antes, "is_playing"), "estamos en Edit, no en Play: {antes}");
    assert!(
        bandera(&antes, "consulta_disponible"),
        "el puente de consulta DDOL debe estar conectado: {antes}"
    );
    assert!(
        bandera(&antes, "fase_anunciada"),
        "el host anunció la fase Canvas al inicializar: {antes}"
    );
    assert!(!bandera(&antes, "ddol_raiz"), "sin marcar aún: {antes}");
    assert!(!bandera(&antes, "ddol_hijo"), "sin marcar aún: {antes}");
    assert!(!bandera(&antes, "ddol_suelta"), "sin marcar: {antes}");
    let fases_edit_antes = conteo(&antes, "fases_edit");
    let fases_juego_antes = conteo(&antes, "fases_juego");
    let callback_antes = conteo(&antes, "callback_will_render");
    let layout_antes = conteo(&antes, "rebuild_layout");
    let grafico_antes = conteo(&antes, "rebuild_grafico");
    let layout_completado_antes = conteo(&antes, "layout_completado");
    let grafico_completado_antes = conteo(&antes, "grafico_completado");

    // --- Fase Canvas en Edit: drena layout + gráfico una vez ---
    let reconstruidos = host
        .canvas_update_phase(false)
        .expect("la fachada debe exportar CanvasUpdatePhase");
    assert_eq!(reconstruidos, 2, "un elemento layout + uno gráfico");
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert_eq!(conteo(&v, "fases_edit"), fases_edit_antes + 1, "fase en Edit: {v}");
    assert_eq!(conteo(&v, "fases_juego"), fases_juego_antes, "sin fase de juego: {v}");
    assert_eq!(
        conteo(&v, "callback_will_render"),
        callback_antes + 1,
        "willRenderCanvases corrió en Edit: {v}"
    );
    assert_eq!(conteo(&v, "rebuild_layout"), layout_antes + 1, "layout drenado: {v}");
    assert_eq!(conteo(&v, "layout_completado"), layout_completado_antes + 1, "LayoutComplete entregado: {v}");
    assert_eq!(conteo(&v, "rebuild_grafico"), grafico_antes + 1, "gráfico drenado: {v}");
    assert_eq!(conteo(&v, "grafico_completado"), grafico_completado_antes + 1, "GraphicUpdateComplete entregado: {v}");
    assert_eq!(conteo(&v, "fallos_ultima_fase"), 0, "sin fallos de fase: {v}");

    // Segunda fase en Edit: cola drenada, no se reconstruye dos
    // veces; el evento sí corre por frame pintado.
    let reconstruidos = host.canvas_update_phase(false).expect("fase en Edit");
    assert_eq!(reconstruidos, 0, "cola drenada: nada que reconstruir");
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert_eq!(conteo(&v, "rebuild_layout"), layout_antes + 1, "sin doble layout: {v}");
    assert_eq!(conteo(&v, "rebuild_grafico"), grafico_antes + 1, "sin doble gráfico: {v}");
    assert_eq!(
        conteo(&v, "callback_will_render"),
        callback_antes + 2,
        "el evento corre en cada fase: {v}"
    );

    // --- Marcar DDOL por la API pública y consultar ---
    let v = sonda(&mut host, 2, raiz, hijo, suelta);
    assert!(bandera(&v, "ddol_raiz"), "raíz marcada true: {v}");
    assert!(bandera(&v, "ddol_hijo"), "hijo de raíz marcada true: {v}");
    assert!(
        bandera(&v, "ddol_hijo_componente"),
        "consulta vía Component true: {v}"
    );
    assert!(!bandera(&v, "ddol_suelta"), "no marcada false: {v}");

    // --- Cambio de escena real: superviviente sí, suelta no ---
    {
        let mut e = escena.lock().unwrap();
        let nueva = vec![glass_core::scene::EntityData::new(
            900,
            "EscenaNueva".into(),
            vec!["Transform".into()],
        )];
        let (nuevas, supervivientes) =
            glass_core::scenes::repartir_cambio_escena(&e.entities, nueva);
        let ids_supervivientes: Vec<u64> = supervivientes.iter().map(|s| s.id).collect();
        assert!(
            ids_supervivientes.contains(&raiz) && ids_supervivientes.contains(&hijo),
            "raíz e hijo sobreviven al reparto: {ids_supervivientes:?}"
        );
        assert!(
            !ids_supervivientes.contains(&suelta),
            "la suelta no sobrevive: {ids_supervivientes:?}"
        );
        e.entities = nuevas.into_iter().chain(supervivientes).collect();
        assert_eq!(
            glass_core::scenes::es_dont_destroy_on_load(&e.entities, suelta),
            None,
            "la no superviviente ya no existe tras el cambio"
        );
    }
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert!(bandera(&v, "ddol_raiz"), "superviviente sigue true: {v}");
    assert!(bandera(&v, "ddol_hijo"), "hijo superviviente sigue true: {v}");
    assert!(!bandera(&v, "ddol_suelta"), "purgada responde false: {v}");

    // --- Fase en juego: mismo drenaje, contador de juego ---
    let fases_juego_antes = conteo(&v, "fases_juego");
    let _ = host.canvas_update_phase(true).expect("fase en juego");
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert_eq!(
        conteo(&v, "fases_juego"),
        fases_juego_antes + 1,
        "fase de juego contada: {v}"
    );

    // --- Stop: teardown + foto autorada, la marca no responde ---
    host.destroy_all_instances();
    {
        let mut e = escena.lock().unwrap();
        *e = foto_autorada;
    }
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert!(!bandera(&v, "ddol_raiz"), "tras Stop la raíz autorada no está marcada: {v}");
    assert!(!bandera(&v, "ddol_hijo"), "tras Stop el hijo tampoco: {v}");
    assert!(!bandera(&v, "ddol_suelta"), "tras Stop la suelta tampoco: {v}");

    // --- Fallback DLL nueva + motor anterior (sin anuncio) ---
    // Limpiar y re-preparar deja elementos sucios otra vez; la
    // acción 4 retira el anuncio y corre el tick Play: el tick
    // debe drenar como fallback (sin fase del motor).
    let _ = sonda(&mut host, 3, raiz, hijo, suelta);
    let antes_legacy = sonda(&mut host, 0, raiz, hijo, suelta);
    let layout_legacy = conteo(&antes_legacy, "rebuild_layout");
    let grafico_legacy = conteo(&antes_legacy, "rebuild_grafico");
    let v = sonda(&mut host, 4, raiz, hijo, suelta);
    assert!(
        !bandera(&v, "fase_anunciada"),
        "sin anuncio en la simulación de motor anterior: {v}"
    );
    assert_eq!(
        conteo(&v, "rebuild_layout"),
        layout_legacy + 1,
        "el tick de fallback drenó layout: {v}"
    );
    assert_eq!(
        conteo(&v, "rebuild_grafico"),
        grafico_legacy + 1,
        "el tick de fallback drenó gráfico: {v}"
    );
    // La primera fase real re-anuncia: desde ahí el tick ya no drena.
    let reconstruidos = host.canvas_update_phase(false).expect("fase real");
    assert_eq!(reconstruidos, 0, "el fallback ya había drenado");
    let v = sonda(&mut host, 1, raiz, hijo, suelta);
    assert!(bandera(&v, "fase_anunciada"), "la fase real re-anuncia: {v}");

    // --- Idempotencia de registros + colecciones (.142 peces) ---
    // Register→Unregister→Register antes de leer/drenar no duplica
    // en GraphicRegistry ni en las tres colas de
    // CanvasUpdateRegistry, y la reaplicación solo-referencias-
    // nulas rellena los elementos null de arrays/listas vivos sin
    // pisar los presentes ni su identidad (acción 5 de la sonda,
    // conteos medidos en C#).
    let v = sonda(&mut host, 5, raiz, hijo, suelta);
    let idem = &v["idempotencia"];
    assert_eq!(conteo(idem, "registro_grafico_tras_realta"), 1, "una copia tras re-alta: {idem}");
    assert_eq!(conteo(idem, "registro_grafico_tras_baja"), 0, "baja efectiva: {idem}");
    assert_eq!(conteo(idem, "registro_grafico_realta_tras_limpieza"), 1, "re-alta tras limpieza entra: {idem}");
    assert_eq!(conteo(idem, "rebuild_layout_tras_realta"), 1, "layout una vez: {idem}");
    assert_eq!(conteo(idem, "rebuild_grafico_tras_realta"), 1, "gráfico una vez: {idem}");
    assert_eq!(conteo(idem, "rebuild_sucio_tras_realta"), 1, "sucio una vez: {idem}");
    assert!(bandera(idem, "refs0_misma_identidad"), "refs[0] presente no se pisa: {idem}");
    assert_eq!(conteo(idem, "refs1_entidad"), raiz as i64, "refs[1] null rellenado: {idem}");
    assert!(bandera(idem, "refs2_sigue_nula"), "refs[2] null del sobre sigue null: {idem}");
    assert_eq!(conteo(idem, "lista0_entidad"), raiz as i64, "lista[0] null rellenado: {idem}");
    assert!(bandera(idem, "lista1_misma_identidad"), "lista[1] presente no se pisa: {idem}");
    assert!(bandera(idem, "anidada0_misma_identidad"), "anidada viva no se sustituye: {idem}");
    assert_eq!(conteo(idem, "anidada0_dentro_entidad"), hijo as i64, "ref null dentro de elemento anidado: {idem}");
    assert_eq!(conteo(idem, "anidada0_valor_vivo"), 7, "valor vivo no pisado por el sobre: {idem}");
    assert_eq!(conteo(idem, "anidada1_valor"), 5, "elemento null creado desde el sobre: {idem}");
    assert_eq!(conteo(idem, "anidada1_dentro_entidad"), raiz as i64, "ref del elemento creado: {idem}");
    assert_eq!(idem["identidad_viva"].as_str(), Some("viva"), "identidad viva intacta: {idem}");

    // Limpiar la sonda (desuscribir/desregistrar) y el puente.
    let v = sonda(&mut host, 3, raiz, hijo, suelta);
    assert!(!bandera(&v, "preparada"), "sonda limpia al final: {v}");
    register_scene_bridge(Box::new(glass_scripting::bridge::NullBridge));
    std::env::remove_var("GLASS_CANVAS_DDOL_PROBE");
}
