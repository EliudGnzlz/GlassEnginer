//! Sonda E2E real Rust+CoreCLR+C# del Stop de una escena grande
//! tipo canvas HUD (frente Stop .142: FiringRange tardaba 129,1 s
//! en parar, 128,8 s en destroy, frente a 157 ms de
//! MinimalCharacter).
//!
//! Miles de instancias de SondaStopTeardown hacen en sus callbacks
//! la limpieza típica estilo Unity: desuscribirse de un evento
//! estático con miles de suscriptores, FindObjectOfType de un
//! manager ausente en OnDisable y Destroy(gameObject) en
//! OnDestroy. Antes del arreglo cada una de esas operaciones de la
//! fachada barría un registro entero (O(n) por callback, O(n²) en
//! el teardown); el test cronometra el Stop completo y exige
//! segundos, no minutos, con los contadores C# exactos (ningún
//! callback saltado para ir rápido) y un Play posterior funcional.
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada el test se
//! salta con evidencia en el log; en CI, donde dotnet build precede
//! a cargo test, corre de verdad. La sonda C# está gated por
//! GLASS_STOP_PROBE=1 y este test la enciende solo para sí.

use std::path::PathBuf;
use std::time::Instant;

use glass_scripting::host::InstanceKey;
use glass_scripting::ScriptHost;

const SONDA: &str = "GlassEngine.Core.Scripts.SondaStopTeardown";
const N: u64 = 3000;

fn sonda(host: &mut ScriptHost) -> serde_json::Value {
    let json = host
        .stop_teardown_probe()
        .expect("la fachada debe exportar StopTeardownProbe y la sonda debe estar gated-on");
    serde_json::from_str(&json).expect("JSON de sonda válido")
}

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave].as_i64().unwrap_or_else(|| panic!("{clave} en {v}"))
}

#[test]
fn e2e_stop_escena_grande_tipo_canvas_en_segundos_y_play_posterior() {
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
    std::env::set_var("GLASS_STOP_PROBE", "1");

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        return;
    }

    // --- Play: N instancias tipo HUD despiertas ---
    host.sync_generation(201);
    let t = Instant::now();
    for entidad in 0..N {
        host.create_instance_ex(InstanceKey::new(201, 10_000 + entidad, SONDA, 0))
            .expect("crear sonda HUD en Play");
    }
    host.update_all(0.016);
    let ms_play = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(host.active_instance_count() as u64, N);
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "awake"), N as i64, "Awake de todas: {v}");
    assert_eq!(conteo(&v, "vivas"), N as i64);

    // --- Stop cronometrado: destroy de todas ---
    let t = Instant::now();
    host.destroy_all_instances();
    let ms_stop = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "Stop sonda canvas: N={N} play={ms_play:.1} ms stop/destroy={ms_stop:.1} ms"
    );
    assert_eq!(host.active_instance_count(), 0, "registro Rust vacío tras Stop");
    let v = sonda(&mut host);
    assert_eq!(
        conteo(&v, "on_disable"),
        N as i64,
        "OnDisable entregado a todas, ninguno saltado: {v}"
    );
    assert_eq!(
        conteo(&v, "on_destroy"),
        N as i64,
        "OnDestroy entregado a todas, ninguno saltado ni duplicado: {v}"
    );
    assert_eq!(
        conteo(&v, "busquedas_sin_resultado"),
        N as i64,
        "cada OnDisable buscó el manager ausente: {v}"
    );
    assert_eq!(conteo(&v, "vivas"), 0, "cero vivas en C# tras Stop: {v}");
    // Cierre del frente: segundos, no minutos. El umbral es amplio
    // para CI compartida; el O(n²) anterior medía varios segundos
    // solo en esta sonda a N=2000 en la VM de desarrollo y crecía
    // con el cuadrado.
    assert!(
        ms_stop < 10_000.0,
        "Stop de {N} instancias tipo HUD debe tardar segundos, tardó {ms_stop:.1} ms"
    );

    // --- Play posterior funcional con ids reutilizados ---
    host.sync_generation(202);
    for entidad in 0..10u64 {
        host.create_instance_ex(InstanceKey::new(202, 10_000 + entidad, SONDA, 0))
            .expect("crear sonda en el Play posterior");
    }
    host.update_all(0.016);
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "awake"), N as i64 + 10, "segundo Play despierta: {v}");
    assert_eq!(conteo(&v, "vivas"), 10);

    let t = Instant::now();
    host.destroy_all_instances();
    let ms_stop2 = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("Stop sonda canvas (2º): stop/destroy={ms_stop2:.1} ms");
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "on_destroy"), N as i64 + 10);
    assert_eq!(conteo(&v, "vivas"), 0);
}

/// Ruta real de escena del teardown objeto a objeto: el
/// `Destroy(gameObject)` de cada OnDestroy llega al puente de la
/// app, que llama `SceneState::delete_subtree` por objeto
/// (`EngineSceneBridge::destroy_entity` en glass_app, no enlazable
/// desde este test: se mide la misma llamada que él hace, sobre
/// una `SceneState` real). La sonda C# de arriba no instala
/// puente, así que ese camino quedaba sin medir y su umbral de
/// 10 s no lo cubría. Antes, cada `delete_subtree` barría
/// `entities` entero buscando huérfanos por puntero `parent`
/// (O(n) por objeto, O(n²) el teardown); con el índice
/// padre->hijos la baja queda acotada al subárbol. Se incluyen
/// huérfanos inconsistentes (parent sin listar en children) para
/// que la semántica medida sea la completa, no la fácil.
#[test]
fn teardown_objeto_a_objeto_sobre_scene_state_real_en_segundos() {
    use glass_core::scene::SceneState;

    const HIJOS: usize = 20_000;
    const HUERFANOS: usize = 100;

    let mut escena = SceneState::new();
    let base = escena.entities.len();
    let raiz = escena.create_entity("CanvasHud".into(), vec!["Transform".into()]);
    let mut hijos = Vec::with_capacity(HIJOS);
    for i in 0..HIJOS {
        let hijo = escena.create_entity(format!("Hud{i}"), vec!["Transform".into()]);
        assert!(escena.reparent(hijo, Some(raiz)));
        hijos.push(hijo);
    }
    // Inconsistencia importada: declaran padre pero la raíz no los
    // lista en children; solo salen por el puntero parent.
    let mut huerfanos = Vec::with_capacity(HUERFANOS);
    for i in 0..HUERFANOS {
        let huerfano = escena.create_entity(format!("Huerfano{i}"), vec!["Transform".into()]);
        escena.get_entity_mut(huerfano).unwrap().parent = Some(raiz);
        huerfanos.push(huerfano);
    }
    assert_eq!(escena.entities.len(), base + 1 + HIJOS + HUERFANOS);

    // Teardown objeto a objeto, como Destroy en cada OnDestroy.
    let t = Instant::now();
    for hijo in &hijos {
        assert_eq!(escena.delete_subtree(*hijo), vec![*hijo]);
    }
    let ms_hijos = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(escena.entities.len(), base + 1 + HUERFANOS);
    assert!(
        escena.get_entity(raiz).unwrap().children.is_empty(),
        "la raíz queda sin hijos listados tras el teardown"
    );

    // La raíz se lleva también a los huérfanos por puntero parent.
    let t = Instant::now();
    let eliminadas = escena.delete_subtree(raiz);
    let ms_raiz = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(eliminadas.len(), 1 + HUERFANOS, "{eliminadas:?}");
    for huerfano in &huerfanos {
        assert!(escena.get_entity(*huerfano).is_none());
    }
    assert_eq!(escena.entities.len(), base);

    eprintln!(
        "Teardown SceneState real: {HIJOS} hijos objeto a objeto en {ms_hijos:.1} ms; \
         raíz+{HUERFANOS} huérfanos en {ms_raiz:.1} ms"
    );
    // Umbral honesto, medido en debug en la VM de desarrollo:
    // con el índice completo (huérfanos + posición de hermano)
    // 201 ms; solo quitando el barrido de huérfanos pero dejando
    // el `retain` de la lista de hermanos, 7,0 s; el barrido
    // original sumaba además n²/2 comprobaciones de pertenencia.
    // 3 s deja margen amplio a CI compartida sin tapar el O(n²).
    assert!(
        ms_hijos < 3_000.0,
        "teardown de {HIJOS} objetos debe tardar segundos, tardó {ms_hijos:.1} ms"
    );
}
