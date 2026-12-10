//! Medición del camino REAL de importación de scripts (CV-2): corre el
//! corpus `.cs` de un `.unitypackage` por `procesar_scripts_lote` con
//! el verificador en lote de producción (`crear_verificador_lote`) y
//! resume el veredicto por script: editor / convertido / cuarentena,
//! con los símbolos de error más frecuentes entre las cuarentenas.
//!
//! Uso: medir_lote <paquete.unitypackage>
//! Hace falta `dotnet` en el PATH (o GLASS_DOTNET) y la fachada
//! localizable (GLASS_FACADE_CSPROJ o el árbol del repo como CWD).

use glass_ripper::entorno::crear_verificador_lote;
use glass_ripper::paquete::leer_paquete;
use glass_ripper::scripts::{procesar_scripts_lote_con_estadisticas, DestinoScript};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn simbolo(mensaje: &str) -> &str {
    let Some(ini) = mensaje.find('\'') else {
        return "";
    };
    let resto = &mensaje[ini + 1..];
    match resto.find('\'') {
        Some(fin) => &resto[..fin],
        None => "",
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        eprintln!("uso: medir_lote <paquete.unitypackage>");
        std::process::exit(2);
    }
    let lectura = leer_paquete(&PathBuf::from(&args[1])).expect("leer el paquete");
    let mut items: Vec<(String, String)> = Vec::new();
    for entrada in &lectura.entradas {
        let (Some(ruta), Some(asset)) = (&entrada.ruta, &entrada.asset) else {
            continue;
        };
        if !ruta.ends_with(".cs") {
            continue;
        }
        items.push((ruta.clone(), String::from_utf8_lossy(asset).into_owned()));
    }
    let verificador = crear_verificador_lote();
    println!("verificador en lote: {}", verificador.is_some());
    let (resultados, estadisticas) =
        procesar_scripts_lote_con_estadisticas(&items, verificador.as_deref());

    let mut n_editor = 0usize;
    let mut n_convertido = 0usize;
    let mut n_cuarentena = 0usize;
    let mut n_explicados = 0usize;
    let mut grupos: BTreeMap<String, usize> = BTreeMap::new();
    for p in &resultados {
        match p.destino {
            DestinoScript::Editor => n_editor += 1,
            DestinoScript::Convertido => n_convertido += 1,
            DestinoScript::Cuarentena => {
                n_cuarentena += 1;
                if p.marcas
                    .iter()
                    .any(|m| m.elemento != "compilación" && m.bloqueante)
                {
                    n_explicados += 1;
                }
                for m in &p.marcas {
                    if m.elemento == "compilación" {
                        let codigo = m
                            .motivo
                            .split("error ")
                            .nth(1)
                            .and_then(|r| r.split(':').next())
                            .unwrap_or("")
                            .trim();
                        let clave = format!("{codigo} {}", simbolo(&m.motivo));
                        *grupos.entry(clave).or_default() += 1;
                    }
                }
            }
        }
    }
    println!("scripts: {}", resultados.len());
    println!("editor: {n_editor}");
    // Cifra titular: punto fijo (cascada completa). Ronda 0 y
    // ronda 8 quedan como diagnóstico/continuidad histórica.
    println!("convertidos: {n_convertido}");
    println!(
        "supervivientes ronda 0: {}",
        estadisticas.supervivientes_ronda_0
    );
    println!(
        "convertidos ronda 8 (histórico): {}",
        estadisticas.convertidos_ronda_8
    );
    println!(
        "convertidos punto fijo: {}",
        estadisticas.convertidos_punto_fijo
    );
    println!(
        "rondas de cascada: {} (convergió: {})",
        estadisticas.rondas,
        if estadisticas.convergio { "sí" } else { "NO" }
    );
    println!("cuarentena: {n_cuarentena}");
    println!("cuarentena con explicación de sistema ausente: {n_explicados}");
    let mut vec: Vec<_> = grupos.iter().collect();
    vec.sort_by(|a, b| b.1.cmp(a.1));
    println!("\n== causas de cuarentena (código + símbolo) ==");
    for (k, v) in vec.iter().take(30) {
        println!("{}\t{}", v, k);
    }
    if !estadisticas.convergio {
        eprintln!("ERROR: la cascada no convergió; la cifra de punto fijo no es válida");
        std::process::exit(1);
    }
}
