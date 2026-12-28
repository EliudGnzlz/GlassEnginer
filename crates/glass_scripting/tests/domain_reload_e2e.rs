//! Sonda E2E real Rust+CoreCLR+C# de domain reload (frente 3,
//! cierre .127).
//!
//! DomainReloadProbe muta SondaDomainReload como un primer Play
//! (contador 7, inicializador pisado a 99, lista con 2 elementos,
//! handler suscrito al evento propio y a SceneManager.sceneLoaded),
//! corre el mismo núcleo de reset que producción
//! (ResetEstaticosUsuario) y simula un segundo Play: el contador
//! debe volver a 0, el inicializador a 5, la lista fresca vacía y
//! el handler existir una sola vez, no duplicado. Los valores los
//! mide el lado C#, no un `true` escrito.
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
fn e2e_domain_reload_contador_a_cero_y_handler_no_duplica() {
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

    // Sin proyecto cargado el reset es un 0 honesto, no un error.
    assert_eq!(
        host.reset_user_statics(),
        Some(0),
        "sin ensamblado de proyecto no hay campos que reiniciar"
    );

    let json = host
        .domain_reload_probe()
        .expect("la fachada debe exportar DomainReloadProbe");
    let v: serde_json::Value = serde_json::from_str(&json).expect("JSON de sonda válido");

    // Play 1 medido: la mutación ocurrió de verdad.
    assert_eq!(
        conteo(&v, "contador_antes"),
        7,
        "contador mutado en Play 1: {v}"
    );
    assert_eq!(
        conteo(&v, "inicializador_antes"),
        99,
        "inicializador pisado: {v}"
    );
    assert_eq!(conteo(&v, "lista_antes"), 2, "lista con elementos: {v}");
    assert_eq!(
        conteo(&v, "llamadas_handler_play1"),
        1,
        "handler propio corre una vez: {v}"
    );
    assert_eq!(
        conteo(&v, "handlers_escena_play1"),
        1,
        "un handler de escena: {v}"
    );

    // Tras el reset: semántica Unity de domain reload.
    assert_eq!(
        conteo(&v, "contador_despues"),
        0,
        "contador vuelve a 0: {v}"
    );
    assert_eq!(
        conteo(&v, "inicializador_despues"),
        5,
        "el inicializador se restaura (no un simple default a 0): {v}"
    );
    assert_eq!(
        conteo(&v, "lista_despues"),
        0,
        "lista fresca vacía, no null: {v}"
    );
    assert_eq!(
        conteo(&v, "solo_lectura_despues"),
        42,
        "readonly a su nacimiento: {v}"
    );
    assert_eq!(
        conteo(&v, "solo_lectura_array_despues"),
        1,
        "readonly array restaurado elemento a elemento: {v}"
    );
    assert_eq!(
        conteo(&v, "solo_lectura_set_despues"),
        1,
        "readonly HashSet sin lo añadido en Play: {v}"
    );
    assert_eq!(
        conteo(&v, "evento_propio_vacio_despues"),
        1,
        "evento estático propio sin suscriptores del Play anterior: {v}"
    );
    assert_eq!(
        conteo(&v, "handlers_escena_tras_reset"),
        0,
        "suscriptor de SceneManager del Play anterior quitado: {v}"
    );
    assert!(
        conteo(&v, "suscriptores_limpiados") >= 1,
        "la limpieza quitó al menos el handler de la sonda: {v}"
    );
    assert_eq!(
        conteo(&v, "fallos"),
        0,
        "reset sin fallos por campo/tipo: {v}"
    );
    assert!(conteo(&v, "campos") >= 5, "campos reiniciados medidos: {v}");
    assert!(
        conteo(&v, "snapshots") >= 1,
        "snapshot de iniciales aplicado (mecanismo real, el cctor no se re-invoca en .NET Core): {v}"
    );

    // .149 clones profundos: mutar el interior de objetos anidados
    // en Play no sobrevive al reset ni contamina el snapshot.
    for (clave, esperado) in [
        ("nodo_valor_despues", 3),
        ("nodo_hijos_despues", 1),
        ("nodos_valor_despues", 4),
        ("mapa_valor_despues", 5),
        ("arreglo_valor_despues", 6),
        ("readonly_nodos_valor_despues", 7),
        ("readonly_nodo_valor_despues", 8),
        ("readonly_nodo_hijos_despues", 1),
        ("compartido_valor_despues", 9),
        ("compartidos_misma_instancia_despues", 1),
        ("ciclico_valor_despues", 10),
        ("ciclico_autorreferencia_despues", 1),
    ] {
        assert_eq!(
            conteo(&v, clave),
            esperado,
            "clon profundo {clave}: {v}"
        );
    }

    // Play 2: el mismo Awake no duplica el handler.
    assert_eq!(
        conteo(&v, "handlers_escena_play2"),
        1,
        "segundo Play: un solo handler de escena, no dos: {v}"
    );
    assert_eq!(
        conteo(&v, "llamadas_handler_play2"),
        1,
        "segundo Play: el handler propio corre una vez, no dos: {v}"
    );
}
