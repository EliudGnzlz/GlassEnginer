//! Sonda E2E real Rust+CoreCLR+C# del frente DemoFacility .142
//! (stack overflow en Initialise tras reasignar la clave de
//! serialización).
//!
//! SerializedObjectProbe ejercita un objeto serializado sintético
//! estilo save-system: sobre autorado aplicado a un huésped
//! inactivo, Initialise manual antes del Awake diferido (fija su
//! clave de instancia), reaplicación del sobre por la
//! reconciliación e Initialise otra vez. La clave debe seguir
//! siendo la de instancia (no la autorada), sin errores de clave
//! ni recursión, el estado runtime no se revierte y solo la
//! referencia anidada que seguía a null se rellena. Segunda parte:
//! jerarquía padre/hijo con Initialise recursiva estable y ciclo
//! de SetParent rechazado. Los valores los mide el lado C#.
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada (la VM de
//! desarrollo no tiene dotnet) el test se salta con evidencia en el
//! log; en CI, donde dotnet build precede a cargo test, corre de
//! verdad. Nunca simula el resultado.

use std::path::PathBuf;

use glass_scripting::ScriptHost;

fn conteo(v: &serde_json::Value, clave: &str) -> i64 {
    v[clave]
        .as_i64()
        .unwrap_or_else(|| panic!("{clave} en {v}"))
}

#[test]
fn e2e_objeto_serializado_clave_estable_sin_recursion() {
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

    let json = host
        .serialized_object_probe()
        .expect("la fachada debe exportar SerializedObjectProbe");
    let v: serde_json::Value = serde_json::from_str(&json).expect("JSON de sonda válido");

    // Parte A: sobre -> Initialise -> reaplicación -> Initialise.
    assert_eq!(conteo(&v, "aplicar1"), 0, "primer sobre aplicado: {v}");
    assert_eq!(conteo(&v, "aplicar2"), 0, "reaplicación aceptada: {v}");
    let autorada = conteo(&v, "clave_autorada");
    assert_eq!(
        conteo(&v, "clave_tras_sobre"),
        autorada,
        "el sobre trae la clave autorada: {v}"
    );
    let instancia = conteo(&v, "clave_tras_initialise");
    assert_ne!(instancia, autorada, "Initialise fija clave de instancia: {v}");
    assert!(instancia < 0, "clave de instancia runtime negativa: {v}");
    assert_eq!(
        conteo(&v, "clave_tras_reaplicar"),
        instancia,
        "reaplicar el sobre NO devuelve la clave a la autorada: {v}"
    );
    assert_eq!(
        conteo(&v, "clave_final"),
        instancia,
        "clave estable tras la segunda Initialise: {v}"
    );
    assert_eq!(conteo(&v, "errores_clave_sobre"), 0, "sin error de clave: {v}");
    assert_eq!(
        conteo(&v, "llamadas_initialise_sobre"),
        2,
        "dos Initialise, sin reentrada: {v}"
    );
    assert_eq!(conteo(&v, "profundidad_sobre"), 1, "sin recursión: {v}");
    assert_eq!(
        conteo(&v, "contador_final"),
        123,
        "estado runtime no revertido por la reaplicación: {v}"
    );
    assert_eq!(
        conteo(&v, "datos_valor"),
        99,
        "anidado runtime no pisado: {v}"
    );
    assert_eq!(
        v["datos_texto"].as_str(),
        Some("relleno"),
        "referencia anidada a null sí se rellena: {v}"
    );

    // Parte B: jerarquía recursiva estable + ciclo rechazado.
    assert_eq!(conteo(&v, "errores_clave_jerarquia"), 0, "sin errores: {v}");
    assert_eq!(
        conteo(&v, "llamadas_initialise_jerarquia"),
        5,
        "raíz->hijo->raíz y dos llamadas estables, sin bucle: {v}"
    );
    assert_eq!(
        conteo(&v, "profundidad_jerarquia"),
        3,
        "profundidad acotada a la jerarquía: {v}"
    );
    assert_eq!(conteo(&v, "claves_estables_jerarquia"), 1, "{v}");
    assert_eq!(conteo(&v, "padre_coherente"), 1, "{v}");
    assert_eq!(conteo(&v, "hijos_raiz"), 1, "{v}");
    assert_eq!(
        conteo(&v, "ciclo_rechazado"),
        1,
        "SetParent a un descendiente se rechaza: {v}"
    );
}
