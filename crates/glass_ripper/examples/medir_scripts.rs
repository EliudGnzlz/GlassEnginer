//! Medición CV-1 del convertidor: corre el corpus de scripts `.cs` de un
//! `.unitypackage` por `convertir_script` y compila EN LOTE los
//! convertidos contra la fachada real, para catalogar por qué cae cada
//! script (la lista medida que alimenta el diccionario CV-2).
//!
//! Uso: medir_scripts <paquete.unitypackage> <dir_trabajo> <fachada.csproj>
//!
//! Salidas en <dir_trabajo>:
//! - `resumen.txt`: conteos y grupos de error principales.
//! - `errores.tsv`: archivo \t código \t mensaje (una fila por error).
//! - `clasificacion.tsv`: ruta \t clase (editor|bloqueado|convertido)
//!   \t detalle (elementos bloqueantes, si los hay).

use glass_ripper::convertidor::convertir_script;
use glass_ripper::paquete::leer_paquete;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn escapar_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Extrae el primer término entre comillas simples de un mensaje de
/// error del compilador (el símbolo implicado, si lo hay).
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
    if args.len() != 4 {
        eprintln!("uso: medir_scripts <paquete> <dir_trabajo> <fachada.csproj>");
        std::process::exit(2);
    }
    let ruta_paquete = PathBuf::from(&args[1]);
    let dir = PathBuf::from(&args[2]);
    let fachada = PathBuf::from(&args[3]);
    let fachada = fs::canonicalize(&fachada).expect("fachada canonicalizable");

    let lectura = leer_paquete(&ruta_paquete).expect("leer el paquete");

    let src = dir.join("src");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&src).expect("crear src");

    let mut clasificacion: Vec<String> = Vec::new();
    let mut n_editor = 0usize;
    let mut n_bloqueado = 0usize;
    let mut n_convertido = 0usize;
    let mut bloqueantes: BTreeMap<String, usize> = BTreeMap::new();
    // ruta relativa dentro de src/ por cada script convertido
    let mut convertidos: Vec<String> = Vec::new();

    for entrada in &lectura.entradas {
        let Some(ruta) = &entrada.ruta else { continue };
        if !ruta.ends_with(".cs") {
            continue;
        }
        let Some(asset) = &entrada.asset else { continue };
        let texto = String::from_utf8_lossy(asset);
        let r = convertir_script(ruta, &texto);
        if r.es_editor {
            n_editor += 1;
            clasificacion.push(format!("{ruta}\teditor\t"));
        } else if r.codigo.is_none() {
            n_bloqueado += 1;
            let elementos: Vec<String> = r
                .marcas
                .iter()
                .filter(|m| m.bloqueante)
                .map(|m| {
                    *bloqueantes.entry(m.elemento.clone()).or_default() += 1;
                    m.elemento.clone()
                })
                .collect();
            clasificacion.push(format!(
                "{ruta}\tbloqueado\t{}",
                elementos.join(",")
            ));
        } else {
            n_convertido += 1;
            let destino = src.join(ruta);
            if let Some(padre) = destino.parent() {
                fs::create_dir_all(padre).expect("crear carpeta del script");
            }
            fs::write(&destino, r.codigo.unwrap()).expect("escribir script convertido");
            convertidos.push(ruta.clone());
            clasificacion.push(format!("{ruta}\tconvertido\t"));
        }
    }

    // Proyecto en lote: todos los convertidos contra la fachada.
    let proyecto = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
         \x20 <PropertyGroup>\n\
         \x20   <TargetFramework>net8.0</TargetFramework>\n\
         \x20   <ImplicitUsings>disable</ImplicitUsings>\n\
         \x20   <Nullable>enable</Nullable>\n\
         \x20   <EnableDefaultCompileItems>false</EnableDefaultCompileItems>\n\
         \x20 </PropertyGroup>\n\
         \x20 <ItemGroup>\n\
         \x20   <Compile Include=\"src/**/*.cs\" />\n\
         \x20   <ProjectReference Include=\"{}\" />\n\
         \x20 </ItemGroup>\n\
         </Project>\n",
        escapar_xml(&fachada.to_string_lossy())
    );
    fs::write(dir.join("Medicion.csproj"), proyecto).expect("escribir csproj");

    let salida = Command::new("dotnet")
        .args(["build", "--nologo", "-v", "q"])
        .current_dir(&dir)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .output()
        .expect("ejecutar dotnet");
    let texto_salida = format!(
        "{}\n{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );

    // Errores: «ruta(linea,col): error CS1234: mensaje [proyecto]».
    let mut errores_tsv: Vec<String> = Vec::new();
    let mut grupos: BTreeMap<String, usize> = BTreeMap::new();
    let mut archivos_con_error: BTreeMap<String, usize> = BTreeMap::new();
    for linea in texto_salida.lines() {
        let Some(pos) = linea.find("): error CS") else {
            continue;
        };
        let (antes, despues) = linea.split_at(pos + 2);
        let archivo = antes
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(antes)
            .split('(')
            .next()
            .unwrap_or(antes)
            .to_string();
        let resto = &despues["error ".len()..];
        let Some(fin_codigo) = resto.find(':') else {
            continue;
        };
        let codigo = resto[..fin_codigo].trim().to_string();
        let mensaje = resto[fin_codigo + 1..]
            .split(" [")
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let clave = format!("{codigo} {}", simbolo(&mensaje));
        *grupos.entry(clave).or_default() += 1;
        *archivos_con_error.entry(archivo.clone()).or_default() += 1;
        errores_tsv.push(format!("{archivo}\t{codigo}\t{mensaje}"));
    }

    let con_error = archivos_con_error.len();
    let mut resumen = String::new();
    resumen.push_str(&format!(
        "scripts totales: {}\neditor: {n_editor}\nbloqueados por el convertidor: {n_bloqueado}\nconvertidos: {n_convertido}\narchivos convertidos con error en lote: {con_error}\nerrores totales en lote: {}\n",
        n_editor + n_bloqueado + n_convertido,
        errores_tsv.len()
    ));
    resumen.push_str("\n== elementos bloqueantes del convertidor ==\n");
    for (k, v) in &bloqueantes {
        resumen.push_str(&format!("{v}\t{k}\n"));
    }
    resumen.push_str("\n== grupos de error (código + símbolo) ==\n");
    let mut grupos_vec: Vec<_> = grupos.iter().collect();
    grupos_vec.sort_by(|a, b| b.1.cmp(a.1));
    for (k, v) in grupos_vec.iter().take(80) {
        resumen.push_str(&format!("{}\t{}\n", v, k));
    }
    resumen.push_str("\n== archivos con más errores ==\n");
    let mut arch_vec: Vec<_> = archivos_con_error.iter().collect();
    arch_vec.sort_by(|a, b| b.1.cmp(a.1));
    for (k, v) in arch_vec.iter().take(40) {
        resumen.push_str(&format!("{}\t{}\n", v, k));
    }

    fs::write(dir.join("resumen.txt"), &resumen).expect("escribir resumen");
    fs::write(dir.join("errores.tsv"), errores_tsv.join("\n")).expect("escribir errores");
    fs::write(
        dir.join("clasificacion.tsv"),
        clasificacion.join("\n"),
    )
    .expect("escribir clasificación");
    print!("{resumen}");
    let _ = Path::new(&args[0]);
    let _ = convertidos;
}
