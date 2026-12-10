//! Censo del convertidor sobre un PROYECTO de Unity en carpeta (no
//! un .unitypackage): corre todos los `.cs` bajo el directorio dado
//! por el MISMO camino real de producción que `medir_lote`
//! (`procesar_scripts_lote` + `crear_verificador_lote`) y resume el
//! veredicto por script: editor / convertido / cuarentena, con el
//! detalle por archivo y las causas agrupadas.
//!
//! Pensado para proyectos pequeños y propios (p. ej. el Dungeon
//! Procedural de D3m3tr10: 12 scripts), donde el veredicto por
//! archivo ES el informe.
//!
//! Uso: medir_carpeta <dir_del_proyecto>
//! Las rutas que ve el convertidor son relativas al directorio dado
//! (así la clasificación de editor por carpeta «Editor» funciona
//! igual que con el paquete). Hace falta `dotnet` en el PATH (o
//! GLASS_DOTNET) y la fachada localizable (GLASS_FACADE_CSPROJ o el
//! árbol del repo como CWD).

use glass_ripper::entorno::crear_verificador_lote;
use glass_ripper::scripts::{procesar_scripts_lote_con_estadisticas, DestinoScript};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

fn recoger(dir: &Path, raiz: &Path, items: &mut Vec<(String, String)>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    let mut rutas: Vec<PathBuf> = entradas.flatten().map(|e| e.path()).collect();
    rutas.sort();
    for ruta in rutas {
        if ruta.is_dir() {
            recoger(&ruta, raiz, items);
        } else if ruta.extension().is_some_and(|e| e == "cs") {
            if let Ok(texto) = std::fs::read_to_string(&ruta) {
                let rel = ruta
                    .strip_prefix(raiz)
                    .unwrap_or(&ruta)
                    .to_string_lossy()
                    .replace('\\', "/");
                items.push((rel, texto));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        eprintln!("uso: medir_carpeta <dir_del_proyecto>");
        std::process::exit(2);
    }
    let raiz = PathBuf::from(&args[1]);
    let mut items: Vec<(String, String)> = Vec::new();
    recoger(&raiz, &raiz, &mut items);
    items.sort();
    let verificador = crear_verificador_lote();
    println!("verificador en lote: {}", verificador.is_some());
    let (resultados, estadisticas) =
        procesar_scripts_lote_con_estadisticas(&items, verificador.as_deref());

    let mut n_editor = 0usize;
    let mut n_convertido = 0usize;
    let mut n_cuarentena = 0usize;
    let mut grupos: BTreeMap<String, usize> = BTreeMap::new();
    println!("\n== veredicto por script ==");
    for ((ruta, _), p) in items.iter().zip(resultados.iter()) {
        match p.destino {
            DestinoScript::Editor => {
                n_editor += 1;
                println!("EDITOR      {ruta}");
            }
            DestinoScript::Convertido => {
                n_convertido += 1;
                println!("CONVERTIDO  {ruta}");
            }
            DestinoScript::Cuarentena => {
                n_cuarentena += 1;
                println!("CUARENTENA  {ruta}");
                for m in &p.marcas {
                    if m.bloqueante {
                        println!("            - [{}] {}", m.elemento, m.motivo);
                    }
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
    println!("\nscripts: {}", resultados.len());
    println!("editor: {n_editor}");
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
    if !grupos.is_empty() {
        let mut vec: Vec<_> = grupos.iter().collect();
        vec.sort_by(|a, b| b.1.cmp(a.1));
        println!("\n== causas de cuarentena (código + símbolo) ==");
        for (k, v) in vec.iter().take(30) {
            println!("{}\t{}", v, k);
        }
    }
    if !estadisticas.convergio {
        eprintln!("ERROR: la cascada no convergió; la cifra de punto fijo no es válida");
        std::process::exit(1);
    }
}
