//! Sonda del lector binario: decodifica archivos SerializedFile sueltos
//! y resume documentos por clase. Uso: `sonda_binario <archivo>...`

use std::collections::BTreeMap;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut fallo = false;
    for ruta in std::env::args().skip(1) {
        let bytes = match std::fs::read(&ruta) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{ruta}: no se pudo leer: {e}");
                fallo = true;
                continue;
            }
        };
        match glass_ripper::documentos::documentos_de_bytes(&bytes) {
            Ok(docs) => {
                let mut por_clase: BTreeMap<i32, usize> = BTreeMap::new();
                let mut stripped = 0usize;
                for d in &docs {
                    *por_clase.entry(d.clase).or_default() += 1;
                    if d.stripped {
                        stripped += 1;
                    }
                }
                let resumen: Vec<String> = por_clase
                    .iter()
                    .map(|(c, n)| format!("{c}:{n}"))
                    .collect();
                println!(
                    "{ruta}: {} documentos, {stripped} stripped [{}]",
                    docs.len(),
                    resumen.join(" ")
                );
            }
            Err(e) => {
                eprintln!("{ruta}: ERROR {e}");
                fallo = true;
            }
        }
    }
    if fallo {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
