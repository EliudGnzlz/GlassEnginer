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
//!
//! La sonda se llama dos veces y ambas deben dar los mismos
//! dorados: cada medición reconstruye el escenario limpio, así
//! que la doble invocación del protocolo de búfer es idempotente.
//!
//! Skip declarado por entorno: sin dotnet/DLL compilada (la VM de
//! desarrollo no tiene dotnet) el test se salta con evidencia en
//! el log; en CI, donde dotnet build precede a cargo test, corre
//! de verdad —y ahí un skip es fallo, no salida silenciosa—. La
//! sonda C# está gated por GLASS_LAYOUT_DORADO=1 y este test la
//! enciende solo para sí.

use std::path::PathBuf;

use glass_scripting::ScriptHost;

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
    // y medido y presente en el JSON (sin dorado fijado: depende
    // de la alineación vertical del grupo, no de este escenario).
    let _ = numero(v, "hijo0_y");
    let _ = numero(v, "hijo1_y");
    let _ = numero(v, "hijo2_y");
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

    let mut host = ScriptHost::new();
    if let Err(e) = host.initialize(&assembly_dir) {
        assert!(!en_ci(), "en CI CoreCLR debe inicializar: {e:?}");
        eprintln!("SKIP declarado por entorno: CoreCLR no inicializa aquí: {e:?}");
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

    std::env::remove_var("GLASS_LAYOUT_DORADO");
}
