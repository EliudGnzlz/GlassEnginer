//! Sonda E2E real Rust+CoreCLR+C# de generación de escena.
//!
//! Sustituye a la antigua sonda falsa que cronometraba vaciar un
//! HashMap: aquí las instancias son GlassBehaviour reales
//! (SondaGeneracionEscena) creadas por el puente, y los conteos
//! OnDisable/OnDestroy/Update los mide el lado C#
//! (SceneGenerationProbe), no un `true` escrito.
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada (la VM de
//! desarrollo no tiene dotnet) el test se salta con evidencia en el
//! log; en CI, donde dotnet build precede a cargo test, corre de
//! verdad. Nunca simula el resultado.

use std::collections::HashSet;
use std::path::PathBuf;

use glass_scripting::host::InstanceKey;
use glass_scripting::ScriptHost;

const SONDA: &str = "GlassEngine.Core.Scripts.SondaGeneracionEscena";

fn sonda(host: &mut ScriptHost) -> serde_json::Value {
    let json = host
        .scene_generation_probe()
        .expect("la fachada debe exportar SceneGenerationProbe");
    serde_json::from_str(&json).expect("JSON de sonda válido")
}

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave].as_i64().unwrap_or_else(|| panic!("{clave} en {v}"))
}

#[test]
fn e2e_play_stop_play_y_escenas_ids_solapados() {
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
    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
        return;
    }

    // --- Play (generación 101): tres instancias reales ---
    host.sync_generation(101);
    for entidad in [7u64, 8, 9] {
        host.create_instance_ex(InstanceKey::new(101, entidad, SONDA, 0))
            .expect("crear sonda en Play");
    }
    // Clon misma clase dos veces en la misma entidad: ocurrencia 1
    // es otra instancia, no dedupe contra la 0.
    host.create_instance_ex(InstanceKey::new(101, 7, SONDA, 1))
        .expect("segunda ocurrencia de la sonda");
    assert_eq!(host.active_instance_count(), 4);
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "awake"), 4, "cuatro Awake reales: {v}");
    assert_eq!(conteo(&v, "vivas_sonda"), 4);

    host.update_all(0.016);
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "update"), 4, "tick a las cuatro vivas: {v}");

    // --- Stop: OnDisable y OnDestroy de todas, cero vivas ---
    host.destroy_all_instances();
    assert_eq!(host.active_instance_count(), 0, "registro Rust vacío tras Stop");
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "on_disable"), 4, "OnDisable real de las cuatro: {v}");
    assert_eq!(conteo(&v, "on_destroy"), 4, "OnDestroy real de las cuatro: {v}");
    assert_eq!(conteo(&v, "vivas"), 0, "cero vivas en C# tras Stop: {v}");

    // --- Play otra vez (generación 102, ids reutilizados) ---
    host.sync_generation(102);
    host.create_instance_ex(InstanceKey::new(102, 7, SONDA, 0))
        .expect("crear sonda en el segundo Play");
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "awake"), 5);
    assert_eq!(conteo(&v, "vivas_sonda"), 1);

    // --- A→B→A con ids solapados: solo despierta la activa ---
    // B (103): purga de la generación anterior sin supervivientes.
    let destruidas = host.destroy_stale(103, &HashSet::new());
    assert_eq!(destruidas, 1, "la instancia de A muere al cargar B");
    host.create_instance_ex(InstanceKey::new(103, 7, SONDA, 0))
        .expect("crear sonda en B con el mismo id");
    // A otra vez (104): mismo id+clase+ocurrencia, otra generación.
    let destruidas = host.destroy_stale(104, &HashSet::new());
    assert_eq!(destruidas, 1, "la instancia de B muere al volver a A");
    host.create_instance_ex(InstanceKey::new(104, 7, SONDA, 0))
        .expect("crear sonda en la segunda A");
    assert_eq!(host.active_instance_count(), 1, "solo la activa vive en Rust");

    let antes = sonda(&mut host);
    host.update_all(0.016);
    let v = sonda(&mut host);
    assert_eq!(
        conteo(&v, "update"),
        conteo(&antes, "update") + 1,
        "solo ticka la instancia activa: {v}"
    );
    let generaciones: Vec<u64> = v["generaciones_actualizadas"]
        .as_array()
        .expect("lista de generaciones")
        .iter()
        .filter_map(|g| g.as_u64())
        .collect();
    assert_eq!(
        generaciones.last(),
        Some(&104),
        "el último Update es de la generación activa: {generaciones:?}"
    );
    assert_eq!(conteo(&v, "vivas_sonda"), 1);
    assert_eq!(conteo(&v, "generacion_vigente"), 104);

    // Una clave obsoleta no resucita.
    assert!(
        host.create_instance_ex(InstanceKey::new(101, 7, SONDA, 0)).is_err(),
        "crear con generación superada debe fallar"
    );

    host.destroy_all_instances();
    let v = sonda(&mut host);
    assert_eq!(conteo(&v, "vivas"), 0, "cero vivas al final: {v}");
}
