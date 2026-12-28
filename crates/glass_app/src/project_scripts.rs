//! Compilación y carga de los scripts C# del proyecto abierto.
//!
//! El motor solo conoce las clases de la fachada (GlassEngine.Core.dll). Este
//! módulo compila los .cs bajo los Assets del proyecto contra la fachada y
//! devuelve la ruta del DLL resultante para que el host lo cargue.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime};

const NOMBRE_ENSAMBLADO: &str = "GlassProjectScripts";

/// Nombre único por compilación (PS-7): el ensamblado del proyecto se
/// carga en el contexto por defecto (identidad única para la
/// resolución por nombre de BinaryFormatter/Type.GetType, como en
/// Unity), donde una identidad ya cargada no se puede sustituir. Cada
/// compilación nueva lleva un sufijo único y carga como ensamblado
/// nuevo; el anterior queda cargado sin uso.
fn nombre_ensamblado_unico() -> String {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{NOMBRE_ENSAMBLADO}_{nanos:x}_{}", std::process::id())
}

/// DLL de scripts ya compilado en `bin` (nombre exacto o con sufijo
/// único), el más reciente si hay varios.
fn dll_existente(dir_bin: &Path) -> Option<PathBuf> {
    let mut mejor: Option<(SystemTime, PathBuf)> = None;
    for entrada in fs::read_dir(dir_bin).ok()?.flatten() {
        let ruta = entrada.path();
        let es_dll_scripts = ruta
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                n == format!("{NOMBRE_ENSAMBLADO}.dll")
                    || (n.starts_with(&format!("{NOMBRE_ENSAMBLADO}_")) && n.ends_with(".dll"))
            });
        if !es_dll_scripts {
            continue;
        }
        if let Some(m) = mtime(&ruta) {
            if mejor.as_ref().is_none_or(|(actual, _)| m > *actual) {
                mejor = Some((m, ruta));
            }
        }
    }
    mejor.map(|(_, ruta)| ruta)
}
const DIRECTORIOS_EXCLUIDOS: [&str; 4] = ["Editor", "bin", "obj", "Incompatibles"];
const MAX_LINEAS_ERROR: usize = 15;

/// DLL de scripts YA compilado del proyecto, sin compilar nada ni
/// recorrer los .cs: el más reciente de `.glass/scripts_build/bin`
/// si no es sospechosamente vacío. Es la vía del cambio de escena
/// (Unity compila al importar/entrar en Play, nunca al cargar una
/// escena): si el ensamblado del proyecto ya está cargado, cambiar
/// de escena solo recoge un DLL más nuevo que ya exista en disco;
/// compilar ahí convertía cada cambio en un `dotnet build`
/// síncrono y silencioso de minutos (frente .142).
pub fn dll_ya_compilado(raiz_proyecto: &Path) -> Option<PathBuf> {
    let dir_bin = absoluta(raiz_proyecto)
        .join(".glass")
        .join("scripts_build")
        .join("bin");
    dll_existente(&dir_bin).filter(|dll| !dll_sospechosamente_vacio(dll))
}

/// Huella de las fuentes de una compilación (rutas + mtime + tamaño
/// de cada .cs y mtime de la fachada): si cambia, la compilación
/// puede dar otro resultado; si no, reintentarla repite el mismo
/// fallo pagando minutos otra vez.
fn huella_compilacion(scripts: &[PathBuf], fachada_dll: &Path) -> u64 {
    fn mezclar(hash: &mut u64, bytes: &[u8]) {
        for byte in bytes {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    let mut ordenados: Vec<&PathBuf> = scripts.iter().collect();
    ordenados.sort();
    let mut hash: u64 = 0xcbf29ce484222325;
    for script in ordenados {
        mezclar(&mut hash, script.to_string_lossy().as_bytes());
        if let Ok(meta) = fs::metadata(script) {
            mezclar(&mut hash, &meta.len().to_le_bytes());
            if let Ok(m) = meta.modified() {
                if let Ok(d) = m.duration_since(SystemTime::UNIX_EPOCH) {
                    mezclar(&mut hash, &d.as_nanos().to_le_bytes());
                }
            }
        }
    }
    if let Some(m) = mtime(fachada_dll) {
        if let Ok(d) = m.duration_since(SystemTime::UNIX_EPOCH) {
            mezclar(&mut hash, &d.as_nanos().to_le_bytes());
        }
    }
    hash
}

/// Última compilación fallida (raíz, huella): Unity no recompila
/// unas fuentes que no cambiaron; sin esta memoria, cada cambio de
/// escena/entrada en Play reintentaba el `dotnet build` fallido
/// completo, en silencio hasta terminar (frente .142).
fn fallo_compilacion() -> &'static std::sync::Mutex<Option<(PathBuf, u64)>> {
    static FALLO: std::sync::OnceLock<std::sync::Mutex<Option<(PathBuf, u64)>>> =
        std::sync::OnceLock::new();
    FALLO.get_or_init(|| std::sync::Mutex::new(None))
}

fn compilacion_ya_fallo(raiz: &Path, huella: u64) -> bool {
    fallo_compilacion()
        .lock()
        .map(|f| f.as_ref().is_some_and(|(r, h)| r == raiz && *h == huella))
        .unwrap_or(false)
}

fn registrar_fallo_compilacion(raiz: &Path, huella: u64) {
    if let Ok(mut f) = fallo_compilacion().lock() {
        *f = Some((raiz.to_path_buf(), huella));
    }
}

fn limpiar_fallo_compilacion(raiz: &Path) {
    if let Ok(mut f) = fallo_compilacion().lock() {
        if f.as_ref().is_some_and(|(r, _)| r == raiz) {
            *f = None;
        }
    }
}

/// Compila (si hace falta) los scripts del proyecto y devuelve la ruta del
/// DLL. None si el proyecto no tiene scripts o si la compilación falla
/// (en ese caso ya se ha logueado el motivo).
pub fn asegurar_ensamblado_scripts(raiz_proyecto: &Path, raiz_motor: &Path) -> Option<PathBuf> {
    let raiz_proyecto = absoluta(raiz_proyecto);
    let raiz_motor = absoluta(raiz_motor);

    let raices = raices_assets(&raiz_proyecto);
    let scripts = recolectar_scripts(&raices);
    if scripts.is_empty() {
        return None;
    }

    let dir_build = raiz_proyecto.join(".glass").join("scripts_build");
    let dir_bin = dir_build.join("bin");
    let fachada_dll = raiz_motor
        .join("managed")
        .join("GlassEngine.Core")
        .join("bin")
        .join("Debug")
        .join("net8.0")
        .join("GlassEngine.Core.dll");

    if let Some(dll) = dll_existente(&dir_bin) {
        if esta_fresco(&dll, &scripts, &fachada_dll) && !dll_sospechosamente_vacio(&dll) {
            return Some(dll);
        }
    }
    // Mismas fuentes, mismo fallo: no pagar otro build completo
    // hasta que cambie un .cs o la fachada (la huella lo detecta).
    let mut huella = huella_compilacion(&scripts, &fachada_dll);
    if compilacion_ya_fallo(&raiz_proyecto, huella) {
        log::warn!(
            "Scripts del proyecto: la compilación ya falló con estas mismas fuentes ({} .cs); no se reintenta hasta que cambie un script o la fachada. Se sigue con el ensamblado ya cargado, si lo hay.",
            scripts.len()
        );
        return None;
    }
    // Compilar contra el DLL de fachada que el host carga (ya asegurado
    // vigente), nunca contra su proyecto: un ProjectReference puede
    // resolver a otra copia de la fachada o reconstruirla durante el
    // build de scripts, y los tipos compilados contra una identidad
    // distinta de la cargada no resuelven (retest Lu 161238a: 0 tipos
    // cargables). En Unity los scripts compilan contra los ensamblados
    // del motor ya cargados.
    asegurar_fachada_actualizada(&raiz_motor);
    // La fachada pudo recompilarse: la huella que se registra si el
    // build falla es la de las fuentes contra las que se compiló.
    huella = huella_compilacion(&scripts, &fachada_dll);
    if !fachada_dll.is_file() {
        log::error!(
            "No existe el DLL de la fachada en {}: no se pueden compilar los scripts del proyecto.",
            fachada_dll.display()
        );
        return None;
    }
    let nombre = nombre_ensamblado_unico();
    let dll = dir_bin.join(format!("{nombre}.dll"));


    if let Err(e) = fs::create_dir_all(&dir_build) {
        log::error!(
            "No se pudo crear el directorio de construcción de scripts {}: {e}",
            dir_build.display()
        );
        return None;
    }

    // obj limpio por compilación: la caché incremental de MSBuild
    // (project.assets, CoreCompileInputs) reutilizada entre versiones
    // del motor puede conservar referencias o items de otra pasada.
    let _ = fs::remove_dir_all(dir_build.join("obj"));
    let csproj = dir_build.join(format!("{NOMBRE_ENSAMBLADO}.csproj"));
    if let Err(e) = fs::write(&csproj, texto_csproj(&scripts, &fachada_dll, &nombre)) {
        log::error!("No se pudo escribir {}: {e}", csproj.display());
        return None;
    }

    let dotnet = std::env::var_os("GLASS_DOTNET")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "dotnet".into());

    // Anunciar ANTES de bloquear: un build de corpus grande tarda
    // minutos y sin esta línea el editor parecía congelado en
    // silencio (frente .142). La salida de dotnet llega al final.
    log::info!(
        "Compilando {} scripts del proyecto con dotnet build (síncrono; en corpus grande puede tardar minutos)…",
        scripts.len()
    );
    let inicio = Instant::now();
    let salida = match Command::new(&dotnet)
        .arg("build")
        .arg("--nologo")
        .arg("-v")
        .arg("q")
        .arg(&csproj)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .current_dir(&dir_build)
        .output()
    {
        Ok(salida) => salida,
        Err(e) => {
            log::error!(
                "No se pudo ejecutar {:?} para compilar los scripts del proyecto: {e}",
                dotnet
            );
            return None;
        }
    };
    let duracion = inicio.elapsed();

    if salida.status.success() && dll.is_file() {
        // Solo queda el DLL vigente: los de compilaciones anteriores
        // no deben resucitar por la vía de frescura.
        if let Ok(entradas) = fs::read_dir(&dir_bin) {
            for entrada in entradas.flatten() {
                let ruta = entrada.path();
                if ruta != dll
                    && ruta
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| {
                            n.starts_with(NOMBRE_ENSAMBLADO) && n.ends_with(".dll")
                        })
                {
                    let _ = fs::remove_file(&ruta);
                }
            }
        }
        let tamano = fs::metadata(&dll).map(|m| m.len()).unwrap_or(0);
        if dll_sospechosamente_vacio(&dll) {
            log::error!(
                "La compilación de scripts produjo un DLL sospechosamente vacío ({} bytes para {} archivos .cs): {}. No se carga; revisa la lista de Compile del csproj generado.",
                tamano,
                scripts.len(),
                dll.display()
            );
            registrar_fallo_compilacion(&raiz_proyecto, huella);
            return None;
        }
        limpiar_fallo_compilacion(&raiz_proyecto);
        log::info!(
            "Scripts del proyecto compilados: {} archivos .cs en {:.1} s -> {} ({} bytes, fachada {})",
            scripts.len(),
            duracion.as_secs_f64(),
            dll.display(),
            tamano,
            fachada_dll.display()
        );
        return Some(dll);
    }

    let mut texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    texto.push('\n');
    texto.push_str(&String::from_utf8_lossy(&salida.stderr));

    let mut errores = lineas_unicas(&texto, "error CS");
    if errores.is_empty() {
        // Sin errores de C#: puede ser un error de MSBuild o del SDK (MSBxxxx, NETSDKxxxx).
        errores = lineas_unicas(&texto, ": error ");
    }

    if errores.is_empty() {
        let ultimas: Vec<&str> = texto
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let desde = ultimas.len().saturating_sub(MAX_LINEAS_ERROR);
        log::error!(
            "La compilación de los scripts del proyecto falló (código {:?}, DLL generado: {}) sin errores reconocibles. Salida:\n{}",
            salida.status.code(),
            dll.is_file(),
            ultimas[desde..].join("\n")
        );
        registrar_fallo_compilacion(&raiz_proyecto, huella);
        return None;
    }

    let total = errores.len();
    let mut detalle = errores
        .iter()
        .take(MAX_LINEAS_ERROR)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if total > MAX_LINEAS_ERROR {
        detalle.push_str(&format!("\n... y {} más", total - MAX_LINEAS_ERROR));
    }
    log::error!(
        "La compilación de los scripts del proyecto falló con {total} errores únicos:\n{detalle}"
    );
    registrar_fallo_compilacion(&raiz_proyecto, huella);
    None
}

/// Asegura que el DLL de la fachada que el ScriptHost va a cargar
/// corresponde a sus fuentes. Si el DLL falta o es más antiguo que
/// algún .cs/.csproj de la fachada, se recompila ANTES de inicializar
/// el host: cargar una fachada vieja y compilar después los scripts
/// del proyecto contra la fachada nueva dejaba los tipos del proyecto
/// irresolubles (GetTypes los descarta en silencio cuando su base o
/// sus atributos no existen en la fachada cargada; retest Lu af959bd:
/// 1003 scripts compilados y ensamblado cargado, pero las 5 clases de
/// la escena no resolvían). En Unity los ensamblados del motor ya
/// están cargados y vigentes cuando se compilan los scripts.
/// Sin fuentes de la fachada (instalación) no hay nada que asegurar.
pub fn asegurar_fachada_actualizada(raiz_motor: &Path) {
    let dir_fachada = raiz_motor.join("managed").join("GlassEngine.Core");
    let csproj = dir_fachada.join("GlassEngine.Core.csproj");
    if !csproj.is_file() {
        return;
    }
    let dll = dir_fachada
        .join("bin")
        .join("Debug")
        .join("net8.0")
        .join("GlassEngine.Core.dll");
    if !fachada_desactualizada(&dir_fachada, &dll) {
        return;
    }
    log::info!(
        "Fachada C# desactualizada respecto a sus fuentes: recompilando antes de cargar el ScriptHost."
    );
    let dotnet = std::env::var_os("GLASS_DOTNET")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "dotnet".into());
    let salida = Command::new(&dotnet)
        .arg("build")
        .arg("--nologo")
        .arg("-v")
        .arg("q")
        .arg(&csproj)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .current_dir(&dir_fachada)
        .output();
    let runtimeconfig = dll.with_file_name("GlassEngine.Core.runtimeconfig.json");
    match salida {
        Ok(s) if s.status.success() && dll.is_file() && runtimeconfig.is_file() => {
            log::info!("Fachada C# recompilada: {}", dll.display());
        }
        Ok(s) => {
            log::error!(
                "La recompilación de la fachada C# falló (código {:?}); el ScriptHost cargará el DLL existente y los scripts del proyecto pueden no resolver.",
                s.status.code()
            );
        }
        Err(e) => {
            log::error!(
                "No se pudo ejecutar {:?} para recompilar la fachada C#: {e}",
                dotnet
            );
        }
    }
}

/// true si el DLL de la fachada falta o algún fuente (.cs/.csproj,
/// fuera de bin/obj) es más nuevo que él.
fn fachada_desactualizada(dir_fachada: &Path, dll: &Path) -> bool {
    // Sin runtimeconfig el ScriptHost no inicializa aunque el DLL exista.
    if !dll
        .with_file_name("GlassEngine.Core.runtimeconfig.json")
        .is_file()
    {
        return true;
    }
    let Some(mtime_dll) = mtime(dll) else {
        return true;
    };
    fn hay_fuente_mas_nueva(dir: &Path, mtime_dll: SystemTime) -> bool {
        let Ok(entradas) = fs::read_dir(dir) else {
            return false;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            let Ok(tipo) = entrada.file_type() else {
                continue;
            };
            if tipo.is_dir() {
                let excluido = entrada
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n == "bin" || n == "obj");
                if !excluido && hay_fuente_mas_nueva(&ruta, mtime_dll) {
                    return true;
                }
            } else if ruta
                .extension()
                .is_some_and(|e| e == "cs" || e == "csproj")
                && mtime(&ruta).is_some_and(|m| m > mtime_dll)
            {
                return true;
            }
        }
        false
    }
    hay_fuente_mas_nueva(dir_fachada, mtime_dll)
}

/// Un DLL de scripts con tipos reales pesa cientos de KB; uno de
/// pocos KB es un ensamblado vacío (sin Compile efectivos), que al
/// cargar da 0 tipos y ninguna clase resuelve.
fn dll_sospechosamente_vacio(dll: &Path) -> bool {
    fs::metadata(dll).map(|m| m.len() < 8192).unwrap_or(true)
}

/// Contenido del .csproj que compila los scripts del proyecto contra
/// el DLL de fachada cargado. La lista de Compile es explícita (los
/// .cs recolectados por el motor), no un glob: un glob puede evaluar
/// a cero items por caracteres de ruta, mayúsculas o Exclude, y el
/// build "con éxito" produce un ensamblado vacío con 0 tipos.
fn texto_csproj(scripts: &[PathBuf], fachada_dll: &Path, nombre: &str) -> String {
    let mut compile = String::new();
    for script in scripts {
        let r = escapar_xml(&escapar_msbuild(&ruta_msbuild(script)));
        compile.push_str(&format!("    <Compile Include=\"{r}\" />\n"));
    }
    let fachada = escapar_xml(&escapar_msbuild(&ruta_msbuild(fachada_dll)));

    format!(
        r#"<Project Sdk="Microsoft.NET.Sdk">
  <!-- Generado por GlassEngine: no editar a mano, se reescribe en cada compilación. -->
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <ImplicitUsings>disable</ImplicitUsings>
    <Nullable>enable</Nullable>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <!-- El motor soporta Input System (fachada UnityInputSystem);
         el Input clásico sigue disponible por API sin el define
         legacy, igual que en el conversor de importación. -->
    <DefineConstants>$(DefineConstants);ENABLE_INPUT_SYSTEM;ENABLE_LEGACY_INPUT_MANAGER</DefineConstants>
    <!-- PS-6: BinaryFormatter de los scripts de guardado Unity (SYSLIB0011). -->
    <NoWarn>$(NoWarn);SYSLIB0011</NoWarn>
    <EnableDefaultCompileItems>false</EnableDefaultCompileItems>
    <AssemblyName>{nombre}</AssemblyName>
    <OutputPath>bin\</OutputPath>
    <!-- Sin esto el SDK añade net8.0\ a OutputPath y el DLL no queda en bin\. -->
    <AppendTargetFrameworkToOutputPath>false</AppendTargetFrameworkToOutputPath>
    <AppendRuntimeIdentifierToOutputPath>false</AppendRuntimeIdentifierToOutputPath>
  </PropertyGroup>
  <ItemGroup>
{compile}  </ItemGroup>
  <ItemGroup>
    <!-- Referencia directa al DLL de fachada que el host carga, con
         Private=false: una copia junto al DLL de scripts podría
         cargarse dos veces y duplicar los tipos (GlassBehaviour). -->
    <Reference Include="GlassEngine.Core">
      <HintPath>{fachada}</HintPath>
      <Private>false</Private>
    </Reference>
  </ItemGroup>
</Project>
"#
    )
}

/// true si el DLL existe y no es más antiguo que ningún script ni que la
/// fachada construida (esta última solo cuenta si existe).
fn esta_fresco(dll: &Path, scripts: &[PathBuf], fachada_dll: &Path) -> bool {
    let Some(mtime_dll) = mtime(dll) else {
        return false;
    };
    let scripts_ok = scripts
        .iter()
        .all(|s| mtime(s).is_some_and(|m| mtime_dll >= m));
    if !scripts_ok {
        return false;
    }
    if fachada_dll.exists() {
        return mtime(fachada_dll).is_some_and(|m| mtime_dll >= m);
    }
    true
}

fn mtime(ruta: &Path) -> Option<SystemTime> {
    fs::metadata(ruta).and_then(|m| m.modified()).ok()
}

/// `Assets` y `assets` directos bajo la raíz del proyecto. Se listan las
/// entradas reales para no duplicar la misma carpeta en sistemas de archivos
/// que no distinguen mayúsculas.
fn raices_assets(raiz_proyecto: &Path) -> Vec<PathBuf> {
    let mut raices = Vec::new();
    let Ok(entradas) = fs::read_dir(raiz_proyecto) else {
        return raices;
    };
    for entrada in entradas.flatten() {
        let es_assets = matches!(entrada.file_name().to_str(), Some("Assets") | Some("assets"));
        let ruta = entrada.path();
        if es_assets && ruta.is_dir() {
            raices.push(ruta);
        }
    }
    raices.sort();
    raices
}

fn recolectar_scripts(raices: &[PathBuf]) -> Vec<PathBuf> {
    let mut scripts = Vec::new();
    for raiz in raices {
        recorrer(raiz, &mut scripts);
    }
    scripts
}

/// Recorrido recursivo sin seguir enlaces simbólicos a directorios (evita ciclos).
fn recorrer(dir: &Path, scripts: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let Ok(tipo) = entrada.file_type() else {
            continue;
        };
        let ruta = entrada.path();
        if tipo.is_dir() {
            let excluido = entrada
                .file_name()
                .to_str()
                .is_some_and(|n| DIRECTORIOS_EXCLUIDOS.contains(&n));
            if !excluido {
                recorrer(&ruta, scripts);
            }
        } else if ruta.extension().is_some_and(|e| e == "cs") {
            scripts.push(ruta);
        }
    }
}

/// Líneas (recortadas) que contienen `patron`, sin repetir y en orden de aparición.
fn lineas_unicas(texto: &str, patron: &str) -> Vec<String> {
    let mut vistas = HashSet::new();
    texto
        .lines()
        .map(str::trim)
        .filter(|l| l.contains(patron))
        .filter(|l| vistas.insert(l.to_string()))
        .map(str::to_string)
        .collect()
}

fn absoluta(ruta: &Path) -> PathBuf {
    if ruta.is_absolute() {
        return ruta.to_path_buf();
    }
    std::env::current_dir()
        .map(|d| d.join(ruta))
        .unwrap_or_else(|_| ruta.to_path_buf())
}

/// Ruta como texto sin separador final (los globs añaden su propio `/`).
fn ruta_msbuild(ruta: &Path) -> String {
    let texto = ruta.display().to_string();
    let recortado = texto.trim_end_matches(['/', '\\']);
    if recortado.is_empty() {
        texto
    } else {
        recortado.to_string()
    }
}

/// Caracteres con significado especial en las listas de items de MSBuild.
fn escapar_msbuild(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '%' => salida.push_str("%25"),
            ';' => salida.push_str("%3B"),
            '$' => salida.push_str("%24"),
            '@' => salida.push_str("%40"),
            '*' => salida.push_str("%2A"),
            '?' => salida.push_str("%3F"),
            _ => salida.push(c),
        }
    }
    salida
}

fn escapar_xml(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => salida.push_str("&amp;"),
            '<' => salida.push_str("&lt;"),
            '>' => salida.push_str("&gt;"),
            '"' => salida.push_str("&quot;"),
            _ => salida.push(c),
        }
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn dir_temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glass_project_scripts_{nombre}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn crear_con_mtime(ruta: &Path, momento: SystemTime) {
        if let Some(padre) = ruta.parent() {
            fs::create_dir_all(padre).unwrap();
        }
        let archivo = fs::File::create(ruta).unwrap();
        archivo.set_modified(momento).unwrap();
    }

    #[test]
    fn csproj_lista_explicita_y_referencia_al_dll_de_fachada() {
        let scripts = vec![
            PathBuf::from("/proyecto/Assets/Jugador.cs"),
            PathBuf::from("/proyecto/assets/Enemigo.cs"),
        ];
        let fachada =
            PathBuf::from("/motor/managed/GlassEngine.Core/bin/Debug/net8.0/GlassEngine.Core.dll");
        let texto = texto_csproj(&scripts, &fachada, "GlassProjectScripts_abc_1");

        for script in &scripts {
            assert!(texto.contains(&format!(
                "<Compile Include=\"{}\" />",
                script.display()
            )));
        }
        assert!(!texto.contains("/**/*.cs"), "sin glob: lista explícita");
        assert!(texto.contains("<Reference Include=\"GlassEngine.Core\">"));
        assert!(texto.contains(&format!("<HintPath>{}</HintPath>", fachada.display())));
        assert!(!texto.contains("ProjectReference"));
        assert!(texto.contains("<EnableDefaultCompileItems>false</EnableDefaultCompileItems>"));
        assert!(texto.contains("<AssemblyName>GlassProjectScripts_abc_1</AssemblyName>"));
    }

    #[test]
    fn csproj_escapa_rutas() {
        let texto = texto_csproj(
            &[PathBuf::from("/a&b/Assets/Jugador;1.cs")],
            Path::new("/motor/<x>/GlassEngine.Core.dll"),
            "GlassProjectScripts_abc_1",
        );
        assert!(texto.contains("/a&amp;b/Assets/Jugador%3B1.cs"));
        assert!(texto.contains("/motor/&lt;x&gt;/GlassEngine.Core.dll"));
    }

    #[test]
    fn dll_mas_nuevo_que_los_scripts_esta_fresco() {
        let dir = dir_temporal("fresco");
        let base = SystemTime::now() - Duration::from_secs(1000);
        let cs = dir.join("Assets").join("Jugador.cs");
        let dll = dir.join("bin").join("GlassProjectScripts.dll");
        crear_con_mtime(&cs, base);
        crear_con_mtime(&dll, base + Duration::from_secs(10));

        assert!(esta_fresco(&dll, &[cs], &dir.join("no_existe.dll")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn script_o_fachada_mas_nuevos_que_el_dll_no_estan_frescos() {
        let dir = dir_temporal("no_fresco");
        let base = SystemTime::now() - Duration::from_secs(1000);
        let cs_viejo = dir.join("Assets").join("Viejo.cs");
        let cs_nuevo = dir.join("Assets").join("Nuevo.cs");
        let dll = dir.join("bin").join("GlassProjectScripts.dll");
        let fachada = dir.join("GlassEngine.Core.dll");
        crear_con_mtime(&cs_viejo, base);
        crear_con_mtime(&dll, base + Duration::from_secs(10));
        crear_con_mtime(&cs_nuevo, base + Duration::from_secs(20));

        let scripts = vec![cs_viejo.clone(), cs_nuevo];
        assert!(!esta_fresco(&dll, &scripts, &dir.join("no_existe.dll")));

        // Fachada reconstruida después del DLL: tampoco está fresco.
        crear_con_mtime(&fachada, base + Duration::from_secs(30));
        assert!(!esta_fresco(&dll, std::slice::from_ref(&cs_viejo), &fachada));

        // DLL inexistente: nunca fresco.
        assert!(!esta_fresco(&dir.join("falta.dll"), &[cs_viejo], &fachada));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fachada_desactualizada_si_fuente_mas_nueva_o_dll_ausente() {
        let dir = dir_temporal("fachada");
        let base = SystemTime::now() - Duration::from_secs(1000);
        let dll = dir.join("bin/Debug/net8.0/GlassEngine.Core.dll");
        crear_con_mtime(&dir.join("RuntimeBridge.cs"), base);
        crear_con_mtime(&dll, base + Duration::from_secs(10));
        crear_con_mtime(
            &dll.with_file_name("GlassEngine.Core.runtimeconfig.json"),
            base + Duration::from_secs(10),
        );
        // Generado en obj/ más nuevo: no cuenta como fuente.
        crear_con_mtime(
            &dir.join("obj/Debug/Generado.cs"),
            base + Duration::from_secs(20),
        );
        assert!(!fachada_desactualizada(&dir, &dll));

        crear_con_mtime(
            &dir.join("Hosting/Nuevo.cs"),
            base + Duration::from_secs(30),
        );
        assert!(fachada_desactualizada(&dir, &dll));
        assert!(fachada_desactualizada(&dir, &dir.join("falta.dll")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nombre_unico_y_dll_existente() {
        let nombre = nombre_ensamblado_unico();
        assert!(nombre.starts_with("GlassProjectScripts_"));

        let dir = dir_temporal("dll_existente");
        let bin = dir.join("bin");
        let base = SystemTime::now() - Duration::from_secs(1000);
        crear_con_mtime(&bin.join("GlassProjectScripts.dll"), base);
        crear_con_mtime(
            &bin.join("GlassProjectScripts_abc_1.dll"),
            base + Duration::from_secs(10),
        );
        crear_con_mtime(&bin.join("Otro.dll"), base + Duration::from_secs(20));
        assert_eq!(
            dll_existente(&bin),
            Some(bin.join("GlassProjectScripts_abc_1.dll"))
        );
        assert_eq!(dll_existente(&dir.join("no_existe")), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dll_ya_compilado_no_compila_y_descarta_el_vacio() {
        let dir = dir_temporal("ya_compilado");
        let bin = dir.join(".glass/scripts_build/bin");
        let base = SystemTime::now() - Duration::from_secs(1000);
        // Sin DLL: None (y no se crea nada: no compila).
        assert_eq!(dll_ya_compilado(&dir), None);
        assert!(!bin.exists());
        // DLL vacío sospechoso: se descarta.
        crear_con_mtime(&bin.join("GlassProjectScripts.dll"), base);
        assert_eq!(dll_ya_compilado(&dir), None);
        // DLL con contenido: se recoge el más reciente.
        let bueno = bin.join("GlassProjectScripts_abc_1.dll");
        fs::write(&bueno, vec![0u8; 16384]).unwrap();
        assert_eq!(dll_ya_compilado(&dir), Some(bueno));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn huella_y_memoria_de_fallo_solo_con_las_mismas_fuentes() {
        let dir = dir_temporal("huella_fallo");
        let base = SystemTime::now() - Duration::from_secs(1000);
        let cs = dir.join("Assets/Jugador.cs");
        crear_con_mtime(&cs, base);
        let fachada = dir.join("GlassEngine.Core.dll");
        crear_con_mtime(&fachada, base);

        let h1 = huella_compilacion(std::slice::from_ref(&cs), &fachada);
        assert_eq!(h1, huella_compilacion(std::slice::from_ref(&cs), &fachada));
        // Tocar el script cambia la huella: se puede reintentar.
        crear_con_mtime(&cs, base + Duration::from_secs(10));
        let h2 = huella_compilacion(std::slice::from_ref(&cs), &fachada);
        assert_ne!(h1, h2);

        registrar_fallo_compilacion(&dir, h1);
        assert!(compilacion_ya_fallo(&dir, h1));
        assert!(!compilacion_ya_fallo(&dir, h2), "fuentes nuevas: reintento");
        assert!(!compilacion_ya_fallo(&dir.join("otro"), h1));
        limpiar_fallo_compilacion(&dir);
        assert!(!compilacion_ya_fallo(&dir, h1));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Sonda del frente .142: una compilación que falla (dotnet
    /// falso que duerme 1 s y sale con error) se pagaba ENTERA en
    /// cada cambio de escena, en silencio. Con la memoria de fallo
    /// por huella, la segunda llamada con las mismas fuentes
    /// vuelve en ms sin relanzar dotnet.
    #[cfg(unix)]
    #[test]
    fn compilacion_fallida_no_se_repaga_con_las_mismas_fuentes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir_temporal("fallo_no_repaga");
        let proyecto = dir.join("proyecto");
        let motor = dir.join("motor");
        fs::create_dir_all(proyecto.join("Assets")).unwrap();
        fs::write(proyecto.join("Assets/A.cs"), "class A {}").unwrap();
        let fachada = motor.join("managed/GlassEngine.Core/bin/Debug/net8.0");
        fs::create_dir_all(&fachada).unwrap();
        fs::write(fachada.join("GlassEngine.Core.dll"), vec![0u8; 16384]).unwrap();
        fs::write(fachada.join("GlassEngine.Core.runtimeconfig.json"), "{}").unwrap();
        let dotnet_falso = dir.join("dotnet-falso.sh");
        fs::write(
            &dotnet_falso,
            "#!/bin/sh\nsleep 1\necho 'A.cs(1,1): error CS0001: fallo de sonda'\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&dotnet_falso, fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("GLASS_DOTNET", &dotnet_falso);

        let t = Instant::now();
        assert!(asegurar_ensamblado_scripts(&proyecto, &motor).is_none());
        let ms_primera = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        assert!(asegurar_ensamblado_scripts(&proyecto, &motor).is_none());
        let ms_segunda = t.elapsed().as_secs_f64() * 1000.0;
        std::env::remove_var("GLASS_DOTNET");
        eprintln!(
            "sonda compilación fallida: primera {ms_primera:.0} ms, segunda (mismas fuentes) {ms_segunda:.0} ms"
        );
        assert!(ms_primera >= 900.0, "la primera paga el build: {ms_primera:.0} ms");
        assert!(ms_segunda < 500.0, "la segunda no repaga: {ms_segunda:.0} ms");
        let _ = fs::remove_dir_all(&dir);
    }
}
