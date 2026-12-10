//! Garantía de compilación real de los scripts convertidos contra la fachada.
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Compila un script contra la fachada real mediante un proyecto temporal.
pub fn verificar_compilacion(
    codigo: &str,
    nombre_archivo: &str,
    proyecto_core: &Path,
    dir_trabajo: &Path,
) -> Result<(), Vec<String>> {
    if let Err(error) = preparar_directorio(dir_trabajo) {
        return Err(vec![format!(
            "no se pudo preparar el directorio de compilación: {error}"
        )]);
    }

    let proyecto_core = match fs::canonicalize(proyecto_core) {
        Ok(ruta) => ruta,
        Err(error) => {
            return Err(vec![format!(
                "no se pudo resolver el proyecto de la fachada: {error}"
            )]);
        }
    };

    let nombre_archivo = nombre_archivo
        .rsplit(['/', '\\'])
        .find(|parte| !parte.is_empty())
        .unwrap_or("Script.cs");
    let ruta_script = dir_trabajo.join(nombre_archivo);

    if let Err(error) = fs::write(&ruta_script, codigo) {
        return Err(vec![format!("no se pudo escribir el script: {error}")]);
    }

    let proyecto = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
         \x20 <PropertyGroup>\n\
         \x20   <TargetFramework>net8.0</TargetFramework>\n\
         \x20   <ImplicitUsings>disable</ImplicitUsings>\n\
         \x20   <Nullable>enable</Nullable>\n\
         \x20   <AllowUnsafeBlocks>true</AllowUnsafeBlocks>\n\
         \x20   <NoWarn>$(NoWarn);SYSLIB0011</NoWarn>\n\
         \x20   <EnableDefaultCompileItems>false</EnableDefaultCompileItems>\n\
         \x20 </PropertyGroup>\n\
         \x20 <ItemGroup>\n\
         \x20   <Compile Include=\"{}\" />\n\
         \x20   <ProjectReference Include=\"{}\" />\n\
         \x20 </ItemGroup>\n\
         </Project>\n",
        escapar_xml(nombre_archivo),
        escapar_xml(&proyecto_core.to_string_lossy())
    );

    if let Err(error) = fs::write(dir_trabajo.join("Prueba.csproj"), proyecto) {
        return Err(vec![format!("no se pudo escribir el proyecto araña: {error}")]);
    }

    let salida = match Command::new("dotnet")
        .args(["build", "--nologo", "-v", "q"])
        .current_dir(dir_trabajo)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .output()
    {
        Ok(salida) => salida,
        Err(error) => return Err(vec![format!("no se pudo ejecutar dotnet: {error}")]),
    };

    if salida.status.success() {
        return Ok(());
    }

    let texto = format!(
        "{}\n{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );
    let errores = extraer_errores(&texto);
    if errores.is_empty() {
        // Ajuste al integrar (Rayo): sin errores CS, la causa real
        // (p. ej. «No .NET SDKs were found») va en el mensaje, no se
        // esconde tras un texto genérico.
        let cola: Vec<&str> = texto
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let detalle = cola[cola.len().saturating_sub(3)..].join(" | ");
        Err(vec![format!(
            "dotnet build falló sin líneas «error CS» en la salida: {detalle}"
        )])
    } else {
        Err(errores)
    }
}

/// Compila EN LOTE un conjunto de scripts contra la fachada en un solo
/// proyecto y reparte los errores por archivo.
///
/// `scripts`: (ruta relativa, código). Devuelve un mapa ruta → errores
/// de ESE archivo; un script sin entrada en el mapa compila limpio. La
/// unidad es el conjunto porque los scripts de un paquete se
/// referencian entre sí: compilarlos de uno en uno manda a cuarentena
/// scripts sanos (medición CV-1 sobre NeoFPS, 2026-12-02). Si la
/// compilación falla sin errores CS atribuibles (p. ej. falta el
/// SDK), TODOS los scripts reciben el mismo error de infraestructura.
pub fn verificar_compilacion_lote(
    scripts: &[(String, String)],
    proyecto_core: &Path,
    dir_trabajo: &Path,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut por_archivo: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    if scripts.is_empty() {
        return por_archivo;
    }
    let para_todos = |por_archivo: &mut std::collections::BTreeMap<String, Vec<String>>,
                      mensaje: String| {
        for (ruta, _) in scripts {
            por_archivo
                .entry(ruta.clone())
                .or_default()
                .push(mensaje.clone());
        }
    };

    if let Err(error) = preparar_directorio(dir_trabajo) {
        para_todos(
            &mut por_archivo,
            format!("no se pudo preparar el directorio de compilación: {error}"),
        );
        return por_archivo;
    }
    let proyecto_core = match fs::canonicalize(proyecto_core) {
        Ok(ruta) => ruta,
        Err(error) => {
            para_todos(
                &mut por_archivo,
                format!("no se pudo resolver el proyecto de la fachada: {error}"),
            );
            return por_archivo;
        }
    };

    let src = dir_trabajo.join("src");
    for (ruta, codigo) in scripts {
        let destino = src.join(ruta);
        let escrito = destino
            .parent()
            .map(fs::create_dir_all)
            .transpose()
            .and_then(|_| fs::write(&destino, codigo));
        if let Err(error) = escrito {
            por_archivo
                .entry(ruta.clone())
                .or_default()
                .push(format!("no se pudo escribir el script: {error}"));
        }
    }
    if !por_archivo.is_empty() {
        // Sin el conjunto completo la compilación no es representativa:
        // los errores de escritura ya están repartidos y el resto no
        // se juzga.
        let faltantes: Vec<String> = por_archivo.keys().cloned().collect();
        for (ruta, _) in scripts {
            if !faltantes.contains(ruta) {
                por_archivo.entry(ruta.clone()).or_default().push(
                    "verificación en lote abortada: no se pudieron escribir todos los scripts"
                        .to_string(),
                );
            }
        }
        return por_archivo;
    }

    let proyecto = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
         \x20 <PropertyGroup>\n\
         \x20   <TargetFramework>net8.0</TargetFramework>\n\
         \x20   <ImplicitUsings>disable</ImplicitUsings>\n\
         \x20   <Nullable>enable</Nullable>\n\
         \x20   <AllowUnsafeBlocks>true</AllowUnsafeBlocks>\n\
         \x20   <NoWarn>$(NoWarn);SYSLIB0011</NoWarn>\n\
         \x20   <EnableDefaultCompileItems>false</EnableDefaultCompileItems>\n\
         \x20 </PropertyGroup>\n\
         \x20 <ItemGroup>\n\
         \x20   <Compile Include=\"src/**/*.cs\" />\n\
         \x20   <ProjectReference Include=\"{}\" />\n\
         \x20 </ItemGroup>\n\
         </Project>\n",
        escapar_xml(&proyecto_core.to_string_lossy())
    );
    if let Err(error) = fs::write(dir_trabajo.join("Lote.csproj"), proyecto) {
        para_todos(
            &mut por_archivo,
            format!("no se pudo escribir el proyecto en lote: {error}"),
        );
        return por_archivo;
    }

    let salida = match Command::new("dotnet")
        .args(["build", "--nologo", "-v", "q"])
        .current_dir(dir_trabajo)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .output()
    {
        Ok(salida) => salida,
        Err(error) => {
            para_todos(
                &mut por_archivo,
                format!("no se pudo ejecutar dotnet: {error}"),
            );
            return por_archivo;
        }
    };
    if salida.status.success() {
        return por_archivo;
    }

    let texto = format!(
        "{}\n{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );
    let mut atribuidos = 0usize;
    for (ruta, errores) in extraer_errores_por_archivo(&texto, scripts) {
        atribuidos += errores.len();
        por_archivo.entry(ruta).or_default().extend(errores);
    }
    if atribuidos == 0 {
        let cola: Vec<&str> = texto
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let detalle = cola[cola.len().saturating_sub(3)..].join(" | ");
        para_todos(
            &mut por_archivo,
            format!(
                "dotnet build falló sin líneas «error CS» en la salida: {detalle}"
            ),
        );
    }
    por_archivo
}

/// Reparte las líneas «error CS» de una salida de `dotnet build` entre
/// los scripts del lote: la ruta de cada error se casa con el script
/// cuya ruta relativa es su sufijo. Sin tope (la versión de un solo
/// script corta a 10) y sin duplicados por línea completa.
fn extraer_errores_por_archivo(
    salida: &str,
    scripts: &[(String, String)],
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut por_archivo: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let mut vistas = HashSet::new();
    for linea in salida.lines().map(str::trim) {
        let Some(pos_error) = linea.find("): error CS") else {
            continue;
        };
        if !vistas.insert(linea.to_string()) {
            continue;
        }
        // La ruta termina en el '(' que abre «(línea,col)» justo antes
        // de «): error CS»; el mensaje puede traer más paréntesis
        // («(are you missing an assembly reference?)»), así que no
        // sirve el último '(' de la línea.
        let Some(fin_ruta) = linea[..pos_error].rfind('(') else {
            continue;
        };
        let ruta_error = linea[..fin_ruta].replace('\\', "/");
        let Some((ruta, _)) = scripts
            .iter()
            .find(|(r, _)| ruta_error.ends_with(r.as_str()))
        else {
            continue;
        };
        por_archivo
            .entry(ruta.clone())
            .or_default()
            .push(linea.to_string());
    }
    por_archivo
}

/// Vacía el directorio de trabajo sin seguir enlaces simbólicos a directorios.
fn preparar_directorio(dir_trabajo: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir_trabajo)?;
    for entrada in fs::read_dir(dir_trabajo)? {
        let entrada = entrada?;
        if entrada.file_type()?.is_dir() {
            fs::remove_dir_all(entrada.path())?;
        } else {
            fs::remove_file(entrada.path())?;
        }
    }
    Ok(())
}

/// Extrae errores del compilador conservando su orden, sin duplicados.
fn extraer_errores(salida: &str) -> Vec<String> {
    let mut vistas = HashSet::new();
    let mut errores = Vec::new();

    for linea in salida.lines().map(str::trim) {
        if linea.contains("error CS") && vistas.insert(linea.to_string()) {
            errores.push(linea.to_string());
            if errores.len() == 10 {
                break;
            }
        }
    }

    errores
}

fn escapar_xml(texto: &str) -> String {
    let mut escapado = String::with_capacity(texto.len());
    for caracter in texto.chars() {
        match caracter {
            '&' => escapado.push_str("&amp;"),
            '<' => escapado.push_str("&lt;"),
            '>' => escapado.push_str("&gt;"),
            '"' => escapado.push_str("&quot;"),
            '\'' => escapado.push_str("&apos;"),
            _ => escapado.push(caracter),
        }
    }
    escapado
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn extrae_errores_sin_duplicados_y_con_tope() {
        let mut salida = String::from("aviso previo\n");
        salida.push_str("Foo.cs(1,1): error CS0001: duplicado\n");
        salida.push_str("Foo.cs(1,1): error CS0001: duplicado\n");
        for numero in 2..=12 {
            salida.push_str(&format!(
                "Foo.cs({numero},1): error CS{numero:04}: error distinto\n"
            ));
        }

        let errores = extraer_errores(&salida);

        assert_eq!(errores.len(), 10);
        assert_eq!(errores[0], "Foo.cs(1,1): error CS0001: duplicado");
        assert_eq!(
            errores.iter().filter(|error| *error == &errores[0]).count(),
            1
        );
        assert!(errores[9].contains("error CS0010"));
    }

    #[test]
    fn compila_con_dotnet_real_si_se_solicita() {
        let Some(proyecto_core) = std::env::var_os("GLASS_RIPPER_PRUEBA_DOTNET") else {
            return;
        };
        let proyecto_core = PathBuf::from(proyecto_core);
        let base = directorio_temporal();

        let valido = "using UnityEngine;\npublic class PruebaDirecta : MonoBehaviour { }\n";
        let resultado = verificar_compilacion(
            valido,
            "Assets/PruebaDirecta.cs",
            &proyecto_core,
            &base.join("valido"),
        );
        assert!(resultado.is_ok(), "script directo rechazado: {resultado:?}");

        let corrutina = "using UnityEngine;\nusing System.Collections;\n\
                        public class PruebaCorrutina : MonoBehaviour {\n\
                        public void Iniciar() { StartCoroutine(Rutina()); }\n\
                        private IEnumerator Rutina() { yield break; }\n\
                        }\n";
        let resultado = verificar_compilacion(
            corrutina,
            "PruebaCorrutina.cs",
            &proyecto_core,
            &base.join("corrutina"),
        );
        assert!(resultado.is_ok(), "{:?}", resultado);

        let _ = fs::remove_dir_all(base);

    }

    #[test]
    fn errores_en_lote_se_reparten_por_archivo_sin_duplicados() {
        let scripts = vec![
            ("Assets/A.cs".to_string(), String::new()),
            ("Assets/Sub/B.cs".to_string(), String::new()),
        ];
        let salida = "/tmp/x/src/Assets/A.cs(3,5): error CS0246: falta X [/tmp/x/Lote.csproj]\n\
                      /tmp/x/src/Assets/Sub/B.cs(1,1): error CS1002: ; esperado [/tmp/x/Lote.csproj]\n\
                      /tmp/x/src/Assets/A.cs(3,5): error CS0246: falta X [/tmp/x/Lote.csproj]\n\
                      /tmp/x/src/Assets/A.cs(6,19): error CS0234: The type or namespace name 'Events' does not exist in the namespace 'UnityEngine' (are you missing an assembly reference?) [/tmp/x/Lote.csproj]\n\
                      /tmp/x/src/Otro.cs(9,9): error CS0001: no es del lote [/tmp/x/Lote.csproj]\n";
        let por_archivo = extraer_errores_por_archivo(salida, &scripts);
        assert_eq!(por_archivo.len(), 2);
        assert_eq!(por_archivo["Assets/A.cs"].len(), 2);
        assert!(por_archivo["Assets/A.cs"][0].contains("CS0246"));
        assert!(por_archivo["Assets/A.cs"][1].contains("CS0234"));
        assert_eq!(por_archivo["Assets/Sub/B.cs"].len(), 1);
        assert!(por_archivo["Assets/Sub/B.cs"][0].contains("CS1002"));
    }

    fn directorio_temporal() -> PathBuf {
        let instante = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("el reloj del sistema debe ser posterior a UNIX_EPOCH")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "glass_ripper_compilacion_{}_{}",
            std::process::id(),
            instante
        ))
    }
}
