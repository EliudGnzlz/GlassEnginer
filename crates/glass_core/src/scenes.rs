//! Gestión de escenas: carga real, diferida y observable.
//!
//! ITERACIÓN 5 — el stub de `SceneManager.LoadScene`.
//!
//! Hasta la Iteración 4 `SceneManager.LoadScene` sólo imprimía un log en C#:
//! no existía ninguna ruta en el motor que cargara una escena desde disco en
//! tiempo de ejecución. La carga inicial ocurría una única vez al arrancar
//! (`scene.load_from_json(&default_scene)`), de modo que el flujo de juego real
//! —menú → nivel 1 → nivel 2, o morir y reiniciar— era imposible.
//!
//! Este módulo cierra ese hueco con tres decisiones de diseño:
//!
//! 1. **Carga diferida al fin de frame.** `request_load` sólo anota la petición;
//!    `apply_pending` la ejecuta cuando el frame ya terminó su simulación. Es la
//!    semántica de Unity (`LoadScene` no es inmediato) y, aquí, la única segura:
//!    un script de C# puede pedir la carga desde dentro de su propio `Update`,
//!    mientras el motor itera entidades y tiene el mutex de la escena tomado.
//!    Destruir el mundo en ese instante sería un préstamo mutable vivo.
//! 2. **Toda la sustitución en un único punto.** `apply_pending` reemplaza las
//!    entidades, reasigna la tabla de cuerpos físicos y devuelve la lista de
//!    entidades que traen script, para que el llamante (que sí conoce el
//!    `ScriptHost` y el `PhysicsWorld`) haga el relevo sin acoplarlos aquí.
//! 3. **Fallos explícitos y no destructivos.** Si la escena no existe o el JSON
//!    es inválido, la escena activa **no se toca** y el error sube al llamante.
//!    Una escena rota no puede dejar el motor en un mundo vacío.

use crate::scene::SceneState;
use crate::vfs::{AssetVfs, VfsError};
use std::path::PathBuf;

/// Motivo por el que una carga de escena no pudo completarse.
#[derive(Debug)]
pub enum SceneError {
    /// No hay raíz de assets: no se encontró `project.json` subiendo por los padres.
    NoProjectRoot,
    /// El nombre no resolvió a ningún archivo de escena existente.
    NotFound { requested: String, available: Vec<String> },
    /// Ruta que escapa de la raíz de assets.
    InvalidPath(VfsError),
    /// Error de E/S al leer el archivo.
    Io { path: PathBuf, source: std::io::Error },
    /// El archivo existe pero no es una escena válida.
    Parse { path: PathBuf, message: String },
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SceneError::NoProjectRoot => write!(
                f,
                "no se encontró 'project.json' subiendo por los directorios padres: \
                 no hay raíz de assets desde la que resolver escenas"
            ),
            SceneError::NotFound { requested, available } => {
                write!(f, "escena '{requested}' no encontrada")?;
                if available.is_empty() {
                    write!(f, " (no hay escenas en assets/scenes)")
                } else {
                    write!(f, " (disponibles: {})", available.join(", "))
                }
            }
            SceneError::InvalidPath(e) => write!(f, "ruta de escena inválida: {e}"),
            SceneError::Io { path, source } => {
                write!(f, "error de E/S leyendo '{}': {source}", path.display())
            }
            SceneError::Parse { path, message } => {
                write!(f, "escena inválida '{}': {message}", path.display())
            }
        }
    }
}

impl std::error::Error for SceneError {}

/// Resultado de aplicar una carga pendiente.
#[derive(Debug, Clone)]
pub struct SceneLoaded {
    /// Nombre corto de la escena (sin ruta ni extensión).
    pub name: String,
    /// Clave de asset de la escena cargada.
    pub asset_key: String,
    /// Generación del mundo tras la carga (`SceneState::generation`
    /// ya incrementada por `replace_entities`): sella las instancias
    /// nuevas y marca como obsoletas las de generaciones anteriores.
    pub generation: u64,
    /// Ids de las entidades DontDestroyOnLoad que sobrevivieron al
    /// cambio (con sus descendientes): sus instancias de script NO
    /// se destruyen ni se reinstancian, se re-sellan a `generation`.
    pub survivor_ids: std::collections::HashSet<u64>,
    /// Entidades que traen componente `Script`, para que el llamante instancie
    /// sus clases en el `ScriptHost`: (entidad, clase, ocurrencia de
    /// esa clase en la entidad). Incluye también las supervivientes;
    /// el llamante las distingue por `survivor_ids`.
    pub scripted: Vec<(u64, String, u32)>,
    /// Ids de todas las entidades cargadas.
    pub entity_ids: Vec<u64>,
}

/// Carga de escena preparada y aún no confirmada (ver
/// `SceneManager::preparar_carga_pendiente`): entidades ya parseadas
/// y repartidas con los supervivientes DontDestroyOnLoad, y la
/// generación del proceso reservada para sellarla. Entre preparar y
/// confirmar, el llamante destruye lo saliente con la escena vieja
/// viva; la escena nueva todavía no existe para ningún callback.
#[derive(Debug, Clone)]
pub struct CargaPreparada {
    pub name: String,
    pub asset_key: String,
    pub path: PathBuf,
    pub version: u32,
    pub entities: Vec<crate::scene::EntityData>,
    pub survivor_ids: std::collections::HashSet<u64>,
    pub generation: u64,
}

/// Gestor de escenas del motor.
pub struct SceneManager {
    vfs: AssetVfs,
    /// Escena activa: nombre corto, tal como lo reporta `GetActiveSceneName`.
    active_name: String,
    /// Clave de asset de la escena activa.
    active_key: String,
    /// Archivo del que salió la escena activa, si salió de uno. Es la
    /// ÚNICA fuente de verdad de «dónde se guarda esta escena»: la fijan
    /// `apply_pending` (la ruta resuelta de la clave) y `set_active_file`
    /// (aperturas directas del editor), y la limpian `set_active_name`
    /// (escenas armadas en código, sin archivo). Antes la ruta vivía en
    /// espejos de la app y del layout que algunas vías de carga no
    /// actualizaban, y «Save Scene» acababa escribiendo por la clave
    /// sobre el archivo de OTRA escena (defecto S1).
    active_path: Option<std::path::PathBuf>,
    /// Petición pendiente de aplicar al fin de frame.
    pending: Option<String>,
    /// Solicitudes cuyo `apply_pending` ya se consumió, para estadísticas y tests.
    applied_count: u64,
}

impl SceneManager {
    /// Crea un gestor anclado a una raíz de proyecto explícita.
    pub fn new(root: impl AsRef<std::path::Path>) -> Self {
        Self {
            vfs: AssetVfs::new(root),
            active_name: "Untitled".to_string(),
            active_key: String::new(),
            active_path: None,
            pending: None,
            applied_count: 0,
        }
    }

    /// Descubre la raíz subiendo por los padres y construye el gestor.
    pub fn locate() -> Result<Self, SceneError> {
        Ok(Self::new(
            AssetVfs::locate().ok_or(SceneError::NoProjectRoot)?.root(),
        ))
    }

    /// VFS subyacente, para que el editor explore assets con la misma raíz.
    pub fn vfs(&self) -> &AssetVfs {
        &self.vfs
    }

    /// Nombre de la escena activa.
    pub fn active_scene_name(&self) -> &str {
        &self.active_name
    }

    /// Clave de asset de la escena activa (vacía si nunca se cargó ninguna).
    pub fn active_scene_key(&self) -> &str {
        &self.active_key
    }

    /// Nombres de las escenas disponibles en `assets/scenes`; sin raíz de proyecto no se ofrece ninguna, pues las del payload del motor no son del usuario.
    pub fn available_scenes(&self) -> Vec<String> {
        if !self.vfs.es_raiz_de_proyecto() {
            return Vec::new();
        }
        self.vfs.list_scenes()
    }

    /// Número de cargas aplicadas con éxito.
    pub fn applied_count(&self) -> u64 {
        self.applied_count
    }

    /// `true` si hay una carga esperando al fin de frame.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Petición pendiente, si la hay.
    pub fn pending_request(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    /// **Valida** la petición sin encolarla.
    ///
    /// Se separa de `request_load` para que tanto el editor como el puente FFI
    /// puedan dar un error inmediato y preciso (con la lista de escenas
    /// disponibles) en lugar de fallar silenciosamente al fin del frame.
    pub fn validate(&self, name: &str) -> Result<String, SceneError> {
        self.vfs
            .resolve_scene(name)
            .ok_or_else(|| SceneError::NotFound {
                requested: name.trim().to_string(),
                available: self.available_scenes(),
            })
    }

    /// Encola una carga para el fin del frame actual.
    ///
    /// Devuelve la clave de asset validada: si esto retorna `Ok`, la escena
    /// existe y es legible, así que el `apply_pending` posterior sólo puede
    /// fallar por un JSON corrupto o por un borrado entre ambos momentos.
    pub fn request_load(&mut self, name: &str) -> Result<String, SceneError> {
        let key = self.validate(name)?;
        self.pending = Some(key.clone());
        Ok(key)
    }

    /// Cancela la petición pendiente.
    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    /// Aplica la petición pendiente, si la hay.
    ///
    /// Devuelve `Ok(None)` cuando no había nada que hacer, `Ok(Some(_))` cuando
    /// la escena se sustituyó realmente, y `Err(_)` cuando falló —en cuyo caso
    /// la escena anterior queda intacta.
    ///
    /// Atajo preparar+confirmar sin teardown intermedio: quien tenga
    /// instancias de script vivas (la app) debe usar
    /// `preparar_carga_pendiente` + teardown + `confirmar_carga`, para
    /// destruir lo saliente con la escena vieja aún viva (orden Unity).
    pub fn apply_pending(&mut self, scene: &mut SceneState) -> Result<Option<SceneLoaded>, SceneError> {
        let Some(carga) = self.preparar_carga_pendiente(scene)? else {
            return Ok(None);
        };
        Ok(Some(self.confirmar_carga(scene, carga)))
    }

    /// Prepara la carga pendiente SIN sustituir la escena: lee y
    /// parsea el archivo, reparte DontDestroyOnLoad contra la escena
    /// actual y reserva la generación nueva del proceso. Si falla,
    /// la escena anterior queda intacta (ni `ui_schema_version` se
    /// toca). El llamante destruye lo saliente con la escena vieja
    /// viva —supervivientes explícitos en `carga.survivor_ids`— y
    /// después confirma con `confirmar_carga`. Una carga preparada y
    /// no confirmada solo quema una generación (hueco monótono).
    pub fn preparar_carga_pendiente(
        &mut self,
        scene: &SceneState,
    ) -> Result<Option<CargaPreparada>, SceneError> {
        let Some(key) = self.pending.take() else {
            return Ok(None);
        };
        self.preparar_carga_clave(&key, &scene.entities).map(Some)
    }

    /// Toma la petición pendiente sin preparar nada: el llamante
    /// puede soltar los candados del gestor y de la escena antes de
    /// leer/parsear el archivo (una escena de corpus tarda y con
    /// ambos candados tomados bloqueaba MCP, scripts y cualquier
    /// hilo que pidiera la escena: parte del silencio .142).
    pub fn tomar_pendiente(&mut self) -> Option<String> {
        self.pending.take()
    }

    /// Prepara la carga de `key` contra las entidades actuales
    /// (foto para el reparto DontDestroyOnLoad), sin sustituir
    /// nada. No necesita el candado de la escena viva: solo la foto.
    pub fn preparar_carga_clave(
        &self,
        key: &str,
        entidades_actuales: &[crate::scene::EntityData],
    ) -> Result<CargaPreparada, SceneError> {
        preparar_carga_con_vfs(&self.vfs, key, entidades_actuales)
    }
}


/// Prepara una carga con un VFS clonado, sin tocar el gestor: la
/// app clona el VFS (una ruta) bajo candado breve y lee/parsea la
/// escena con TODOS los candados sueltos.
pub fn preparar_carga_con_vfs(
    vfs: &AssetVfs,
    key: &str,
    entidades_actuales: &[crate::scene::EntityData],
) -> Result<CargaPreparada, SceneError> {
    let key = key.to_string();
    let path = vfs.resolve(&key).map_err(SceneError::InvalidPath)?;

    let json = std::fs::read_to_string(&path).map_err(|e| SceneError::Io {
        path: path.clone(),
        source: e,
    })?;

    let (version, entities) = crate::scene::parsear_escena(&json).map_err(|e| {
        SceneError::Parse {
            path: path.clone(),
            message: e,
        }
    })?;

    // DontDestroyOnLoad (Unity): las entidades marcadas de la escena
    // actual —con todos sus descendientes— NO se destruyen: se suman a
    // la escena nueva. Sus ids se conservan intactos (sus instancias de
    // script y sus wrappers de C# siguen vivos con ese id); los ids de
    // la escena nueva que choquen con una superviviente se reasignan.
    let (nuevas, supervivientes) = repartir_cambio_escena(entidades_actuales, entities);
    let survivor_ids: std::collections::HashSet<u64> =
        supervivientes.iter().map(|e| e.id).collect();
    let mut todas = nuevas;
    todas.extend(supervivientes);

    Ok(CargaPreparada {
        name: short_scene_name(&key),
        asset_key: key,
        path,
        version,
        entities: todas,
        survivor_ids,
        generation: crate::scene::reservar_generacion_proceso(),
    })
}

impl SceneManager {

    /// Confirma una carga preparada: sustituye las entidades con la
    /// generación reservada y marca la escena activa. Nada puede
    /// fallar aquí (el parseo ya ocurrió al preparar).
    pub fn confirmar_carga(
        &mut self,
        scene: &mut SceneState,
        carga: CargaPreparada,
    ) -> SceneLoaded {
        scene.ui_schema_version = carga.version;
        let n_supervivientes = carga.survivor_ids.len();
        scene.replace_entities_con_generacion(carga.entities, carga.generation);
        if n_supervivientes > 0 {
            log::info!(
                "DontDestroyOnLoad: {n_supervivientes} entidad(es) sobreviven al cambio a '{}'.",
                carga.name
            );
        }

        // `script_data.class_name` es la fuente de verdad (lleva además los
        // parámetros del componente), pero una escena antigua o editada a mano
        // puede traer sólo el campo `script` de la primera versión del formato.
        // Se prefieren los datos estructurados y se cae al string.
        let scripted: Vec<(u64, String, u32)> = scene
            .entities
            .iter()
            .flat_map(|e| {
                e.script_refs()
                    .into_iter()
                    .map(move |(c, ocurrencia)| (e.id, c, ocurrencia))
            })
            .collect();

        self.active_name = carga.name;
        self.active_key = carga.asset_key;
        self.active_path = Some(carga.path);
        self.applied_count += 1;

        SceneLoaded {
            name: self.active_name.clone(),
            asset_key: self.active_key.clone(),
            generation: scene.generation,
            survivor_ids: carga.survivor_ids,
            scripted,
            entity_ids: scene.entities.iter().map(|e| e.id).collect(),
        }
    }

    /// Clave de asset donde debe guardarse la escena activa.
    ///
    /// Si la escena activa vino de un archivo, se reescribe ese mismo archivo.
    /// Si se armó en código (`setup_*_scene`) o con `File > New Scene`, todavía
    /// no tiene archivo: se propone `<SCENES_DIR>/<nombre activo>.scene.json`.
    /// Antes el editor tenía `"assets/scenes/SampleScene.scene.json"` escrito a
    /// mano en cinco sitios, así que guardar una escena distinta pisaba la
    /// primera y el nombre que reportaba el puente no correspondía al archivo.
    pub fn save_key(&self) -> String {
        if !self.active_key.is_empty() {
            return self.active_key.clone();
        }
        scene_key_for_name(&self.active_name)
    }

    /// Ruta absoluta donde guardar la escena activa: el archivo del que
    /// salió, si lo tiene; si no, la que propone `save_key()`.
    pub fn save_path(&self) -> Result<std::path::PathBuf, SceneError> {
        if let Some(path) = &self.active_path {
            return Ok(path.clone());
        }
        self.vfs
            .resolve(&self.save_key())
            .map_err(SceneError::InvalidPath)
    }

    /// Archivo del que salió la escena activa, si salió de uno.
    pub fn active_file(&self) -> Option<&std::path::Path> {
        self.active_path.as_deref()
    }

    /// Marca la escena activa sin cargar nada de disco.
    ///
    /// Lo usan los constructores de escena en código (`setup_*_scene`), que
    /// arman el mundo a mano y no pasan por un archivo: la escena queda
    /// sin archivo asociado y su guardado pasa por «Save Scene As».
    pub fn set_active_name(&mut self, name: &str) {
        self.active_name = name.to_string();
        self.active_key.clear();
        self.active_path = None;
    }

    /// Marca la escena activa como salida de un archivo concreto.
    ///
    /// La usan las aperturas directas del editor (`open_scene_file`), que
    /// no pasan por `apply_pending`: sin este registro, el gestor seguía
    /// creyendo activa la escena anterior y «Save Scene» escribía sobre
    /// su archivo (defecto S1). `key` es la clave VFS del archivo, o
    /// vacía si vive fuera del proyecto (la ruta manda igual).
    pub fn set_active_file(&mut self, name: &str, key: &str, path: std::path::PathBuf) {
        self.active_name = name.to_string();
        self.active_key = key.to_string();
        self.active_path = Some(path);
    }
}

/// `<SCENES_DIR>/<nombre saneado>.scene.json`.
///
/// El nombre se sanea para que no pueda escapar de `assets/scenes` con `/` o
/// `..`, y cae a `SampleScene` cuando está vacío o es el marcador `Untitled`.
pub fn scene_key_for_name(name: &str) -> String {
    let name = name.trim();
    let name = if name.is_empty() || name == "Untitled" {
        "SampleScene"
    } else {
        name
    };
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim();
    let safe = if safe.is_empty() { "SampleScene" } else { safe };
    format!("{}/{}.scene.json", crate::vfs::SCENES_DIR, safe)
}

/// `"assets/scenes/Nivel1.scene.json"` → `"Nivel1"`. Corta por `/` y por
/// `\`: en Windows la clave puede ser una ruta con barras invertidas (o
/// verbatim `\\?\C:\...`) y el nombre corto debe salir igual.
pub fn short_scene_name(asset_key: &str) -> String {
    let file = asset_key.rsplit(['/', '\\']).next().unwrap_or(asset_key);
    let stem = file.strip_suffix(".scene.json").unwrap_or(file);
    stem.to_string()
}

/// Consulta DontDestroyOnLoad de una entidad viva: `Some(true)` si
/// ella o cualquier ancestro lleva la marca (en Unity el DDOL aplica
/// a la raíz y preserva todo su subárbol, así que un hijo de una
/// raíz marcada ES superviviente aunque su propio flag esté a
/// false), `Some(false)` si existe y ningún ancestro está marcado,
/// y `None` si la entidad no existe en la lista. Es exactamente el
/// cierre que `repartir_cambio_escena` conserva al cambiar de
/// escena (marcadas + descendientes), leído en sentido inverso
/// subiendo por `parent`: quien purga colas por cambio de escena o
/// Stop puede preguntar por cualquier nodo sin reconstruir el
/// cierre entero. Un ciclo de padres corrupto no cuelga la
/// consulta: cada id se visita una sola vez y, si el ciclo no
/// contiene marca, responde `Some(false)`. Un `parent` que apunta a
/// una entidad ausente corta la subida (el subárbol superviviente
/// desprendido de su padre no superviviente ya nace con
/// `parent = None`; un padre ausente sin marca propia no inventa
/// supervivencia).
pub fn es_dont_destroy_on_load(
    entidades: &[crate::scene::EntityData],
    entity_id: u64,
) -> Option<bool> {
    use std::collections::{HashMap, HashSet};

    let por_id: HashMap<u64, &crate::scene::EntityData> =
        entidades.iter().map(|e| (e.id, e)).collect();
    let mut actual = por_id.get(&entity_id)?;
    let mut visitados: HashSet<u64> = HashSet::new();
    loop {
        if actual.dont_destroy_on_load {
            return Some(true);
        }
        if !visitados.insert(actual.id) {
            return Some(false);
        }
        match actual.parent.and_then(|padre| por_id.get(&padre)) {
            Some(padre) => actual = padre,
            None => return Some(false),
        }
    }
}

/// Reparte un cambio de escena entre lo que llega y lo que se queda
/// (DontDestroyOnLoad de Unity).
///
/// Devuelve `(nuevas, supervivientes)`:
///
/// - `supervivientes`: las entidades de la escena actual marcadas con
///   `dont_destroy_on_load` y TODOS sus descendientes (cierre por
///   `children`, como en Unity). Conservan sus ids intactos: sus
///   instancias de script y sus wrappers de C# siguen vivos con ese id
///   y reasignarlos los rompería. Un hijo marcado de un padre NO marcado
///   se desprende (`parent = None`); sus `children` quedan solo con
///   supervivientes.
/// - `nuevas`: las entidades de la escena que se carga, con los ids que
///   choquen con una superviviente reasignados por encima del máximo de
///   ambas listas. Las referencias `parent`/`children` dentro de la
///   escena nueva siguen el remapeo: la escena nueva es dato inerte y
///   nada vivo la referencia, así que reasignarla a ella es seguro.
///
/// Sin marcas, devuelve la escena nueva tal cual y una lista vacía:
/// la sustitución pura de siempre.
pub fn repartir_cambio_escena(
    actual: &[crate::scene::EntityData],
    nuevas: Vec<crate::scene::EntityData>,
) -> (Vec<crate::scene::EntityData>, Vec<crate::scene::EntityData>) {
    use std::collections::{HashMap, HashSet};

    // Cierre de supervivientes: marcadas + descendientes por `children`.
    let por_id: HashMap<u64, &crate::scene::EntityData> =
        actual.iter().map(|e| (e.id, e)).collect();
    let mut ids_supervivientes: HashSet<u64> = HashSet::new();
    let mut pila: Vec<u64> = actual
        .iter()
        .filter(|e| e.dont_destroy_on_load)
        .map(|e| e.id)
        .collect();
    while let Some(id) = pila.pop() {
        if !ids_supervivientes.insert(id) {
            continue;
        }
        if let Some(ent) = por_id.get(&id) {
            for hijo in &ent.children {
                pila.push(*hijo);
            }
        }
    }
    if ids_supervivientes.is_empty() {
        return (nuevas, Vec::new());
    }

    // Las supervivientes se clonan con sus ids intactos; el padre que no
    // sobrevive se suelta y los hijos que no sobreviven se podan (no
    // pueden, por construcción: el cierre incluye a los descendientes).
    let mut supervivientes: Vec<crate::scene::EntityData> = actual
        .iter()
        .filter(|e| ids_supervivientes.contains(&e.id))
        .cloned()
        .collect();
    for ent in &mut supervivientes {
        if let Some(padre) = ent.parent {
            if !ids_supervivientes.contains(&padre) {
                ent.parent = None;
            }
        }
        ent.children
            .retain(|hijo| ids_supervivientes.contains(hijo));
    }

    // La escena nueva reasigna solo los ids que choquen con una
    // superviviente; el resto queda como viene de disco.
    let mut max_id = nuevas
        .iter()
        .map(|e| e.id)
        .chain(ids_supervivientes.iter().copied())
        .max()
        .unwrap_or(0);
    let mut remapeo: HashMap<u64, u64> = HashMap::new();
    let mut nuevas = nuevas;
    for ent in nuevas.iter_mut() {
        if ids_supervivientes.contains(&ent.id) {
            max_id += 1;
            remapeo.insert(ent.id, max_id);
            ent.id = max_id;
        }
    }
    if !remapeo.is_empty() {
        for ent in nuevas.iter_mut() {
            if let Some(padre) = ent.parent {
                if let Some(nuevo) = remapeo.get(&padre) {
                    ent.parent = Some(*nuevo);
                }
            }
            for hijo in ent.children.iter_mut() {
                if let Some(nuevo) = remapeo.get(hijo) {
                    *hijo = *nuevo;
                }
            }
            // Las referencias serializadas ($ref entity) siguen el
            // mismo remapeo: sin esto apuntaban al id viejo, que
            // ahora es la superviviente DontDestroyOnLoad, y el
            // objeto nuevo heredaba la identidad de la superviviente.
            crate::scene::SceneState::remapear_referencias_clon(ent, &remapeo);
        }
    }

    (nuevas, supervivientes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_marcador_de_proyecto_no_se_ofrecen_escenas() {
        let raiz = std::env::temp_dir().join(format!("glass_scenes_sin_marcador_{}", std::process::id()));
        let scenes = raiz.join("assets/scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::write(scenes.join("Ejemplo.scene.json"), "[]").unwrap();

        let manager = SceneManager::new(&raiz);
        assert!(manager.available_scenes().is_empty());

        std::fs::write(raiz.join("project.glass"), "{}").unwrap();
        assert!(manager.available_scenes().contains(&"Ejemplo".to_string()));

        std::fs::remove_dir_all(&raiz).ok();
    }

    fn tmp_project(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("glass_scenes_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(base.join("assets/scenes")).unwrap();
        // `ProjectSettings` exige todos los campos (sin `#[serde(default)]`),
        // así que el proyecto de prueba se escribe completo.
        std::fs::write(
            base.join("project.json"),
            r#"{"name":"T","version":"0.1.0","company_name":"T","default_scene":"assets/scenes/Nivel1.scene.json",
                "scenes_in_build":["assets/scenes/Nivel1.scene.json"],"window_width":1280,"window_height":720,
                "fullscreen":false,"target_fps":60,"vsync":true}"#,
        )
        .unwrap();
        base
    }

    /// Escena vacía real. `SceneState::new()` siembra una escena de demo con
    /// cámara, luz y suelo, que aquí sólo ensuciaría los recuentos.
    fn empty_scene() -> SceneState {
        let mut scene = SceneState::new();
        scene.entities.clear();
        scene.next_entity_id = 1;
        scene
    }

    /// Escribe una escena en disco **serializándola con el propio motor**, en
    /// lugar de con un JSON literal. Así el test no se rompe cuando
    /// `EntityData` gana un campo: sigue ejercitando el mismo camino que el
    /// editor y valida de paso el round-trip de serialización.
    fn write_scene(base: &std::path::Path, name: &str, build: impl FnOnce(&mut SceneState)) {
        let mut scene = empty_scene();
        build(&mut scene);
        scene
            .save_to_json(&base.join(format!("assets/scenes/{name}.scene.json")).to_string_lossy())
            .unwrap();
    }

    #[test]
    fn nombre_corto_quita_ruta_y_doble_extension() {
        assert_eq!(short_scene_name("assets/scenes/Nivel1.scene.json"), "Nivel1");
        assert_eq!(short_scene_name("Nivel1.scene.json"), "Nivel1");
        assert_eq!(short_scene_name("C:\\Proyectos\\Juego\\Assets\\Scenes\\Nivel1.scene.json"), "Nivel1");
        assert_eq!(short_scene_name("\\\\?\\C:\\Users\\Diseno\\GlassProjects\\MiJuego\\Assets\\Scenes\\SampleScene.scene.json"), "SampleScene");
        assert_eq!(short_scene_name("Suelto"), "Suelto");
    }

    #[test]
    fn carga_real_sustituye_la_escena_y_reporta_scripts() {
        let base = tmp_project("load");
        write_scene(&base, "Nivel1", |s| {
            let jugador = s.create_entity(
                "Jugador".into(),
                vec!["Transform".into(), "Script".into()],
            );
            s.modify_transform(jugador, Some([1.0, 2.0, 3.0]), None, None);
            s.create_entity("Piso".into(), vec!["Transform".into()]);
        });

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        scene.create_entity("Basura".into(), vec!["Transform".into()]);

        let key = mgr.request_load("Nivel1").expect("debe validar");
        assert_eq!(key, "assets/scenes/Nivel1.scene.json");
        assert!(mgr.has_pending());

        let loaded = mgr
            .apply_pending(&mut scene)
            .expect("debe aplicar")
            .expect("debe haber carga");

        // La escena anterior fue reemplazada por completo, no fusionada.
        assert_eq!(scene.entities.len(), 2);
        assert!(scene.entities.iter().all(|e| e.name != "Basura"));
        // El nombre corto se reporta sin ruta ni extensión, y los ids cargados
        // son los del archivo.
        assert_eq!(loaded.name, "Nivel1");
        assert_eq!(loaded.entity_ids.len(), 2);
        // `next_entity_id` quedó por encima del mayor id del archivo, así que
        // una entidad creada después no colisiona con las cargadas.
        assert!(scene.next_entity_id > loaded.entity_ids.iter().copied().max().unwrap());
        // Solo la entidad con componente Script llega como script a instanciar.
        assert_eq!(loaded.scripted.len(), 1);
        assert_eq!(loaded.scripted[0].0, jugador_id(&scene));
        assert_eq!(
            loaded.scripted[0].1,
            "GlassEngine.Core.Scripts.PlayerController"
        );
        assert_eq!(loaded.scripted[0].2, 0, "primera ocurrencia de la clase");
        assert_eq!(loaded.generation, scene.generation);
        assert!(loaded.survivor_ids.is_empty(), "sin DontDestroyOnLoad no hay supervivientes");
        // Y queda registrada como activa.
        assert_eq!(mgr.active_scene_name(), "Nivel1");
        assert_eq!(mgr.applied_count(), 1);
        assert!(!mgr.has_pending(), "la petición se consume al aplicarse");

        std::fs::remove_dir_all(&base).ok();
    }

    /// Id de la entidad llamada "Jugador" en la escena ya cargada.
    fn jugador_id(scene: &SceneState) -> u64 {
        scene
            .entities
            .iter()
            .find(|e| e.name == "Jugador")
            .expect("la escena cargada debe tener un Jugador")
            .id
    }

    /// DontDestroyOnLoad: la marcada y sus descendientes sobreviven al
    /// cambio; la no marcada, no. Las supervivientes conservan su id.
    #[test]
    fn dont_destroy_preserva_marcada_y_descendientes() {
        let base = tmp_project("ddl");
        write_scene(&base, "Nivel2", |s| {
            s.create_entity("Piso2".into(), vec!["Transform".into()]);
        });

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        let guardian = scene.create_entity("Guardián".into(), vec!["Transform".into()]);
        let hijo = scene.create_entity("Hijo".into(), vec!["Transform".into()]);
        scene.reparent(hijo, Some(guardian));
        scene.create_entity("Efímero".into(), vec!["Transform".into()]);
        scene.get_entity_mut(guardian).unwrap().dont_destroy_on_load = true;

        mgr.request_load("Nivel2").expect("debe validar");
        let loaded = mgr
            .apply_pending(&mut scene)
            .expect("debe aplicar")
            .expect("debe haber carga");

        let nombres: Vec<&str> = scene.entities.iter().map(|e| e.name.as_str()).collect();
        assert!(nombres.contains(&"Guardián"), "la marcada sobrevive: {nombres:?}");
        assert!(nombres.contains(&"Hijo"), "el descendiente sobrevive: {nombres:?}");
        assert!(nombres.contains(&"Piso2"), "la escena nueva llega: {nombres:?}");
        assert!(!nombres.contains(&"Efímero"), "la no marcada se destruye: {nombres:?}");
        // Ids intactos: la superviviente sigue siendo la misma entidad.
        let g = scene.entities.iter().find(|e| e.name == "Guardián").unwrap();
        assert_eq!(g.id, guardian);
        let h = scene.entities.iter().find(|e| e.name == "Hijo").unwrap();
        assert_eq!(h.parent, Some(guardian), "el hijo sigue emparentado");
        assert_eq!(loaded.entity_ids.len(), 3);

        std::fs::remove_dir_all(&base).ok();
    }

    /// DontDestroyOnLoad: si la escena nueva trae un id que choca con una
    /// superviviente, se reasigna SOLO la nueva (con sus referencias).
    #[test]
    fn dont_destroy_reasigna_solo_la_colision_de_la_nueva() {
        let base = tmp_project("ddl_col");
        // La escena nueva trae a mano el mismo id que tendrá la marcada
        // (la primera entidad creada en la escena actual es id 1).
        write_scene(&base, "Nivel2", |s| {
            let piso = s.create_entity("Piso2".into(), vec!["Transform".into()]);
            assert_eq!(piso, 1, "la escena nueva arranca en id 1");
        });

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        let guardian = scene.create_entity("Guardián".into(), vec!["Transform".into()]);
        assert_eq!(guardian, 1, "la marcada también es id 1");
        scene.get_entity_mut(guardian).unwrap().dont_destroy_on_load = true;

        mgr.request_load("Nivel2").expect("debe validar");
        mgr.apply_pending(&mut scene).expect("debe aplicar");

        assert_eq!(scene.entities.len(), 2, "una superviviente + una nueva");
        let g = scene.entities.iter().find(|e| e.name == "Guardián").unwrap();
        assert_eq!(g.id, 1, "la superviviente conserva su id");
        let p = scene.entities.iter().find(|e| e.name == "Piso2").unwrap();
        assert_ne!(p.id, 1, "la nueva se reasignó fuera de la colisión");
        assert!(scene.next_entity_id > p.id.max(g.id));

        std::fs::remove_dir_all(&base).ok();
    }

    /// DontDestroyOnLoad: al reasignar la colisión de la escena
    /// nueva, sus referencias serializadas ($ref entity) siguen el
    /// remapeo; si no, apuntaban a la superviviente y el objeto
    /// nuevo heredaba su identidad.
    #[test]
    fn dont_destroy_remapea_referencias_serializadas_de_la_nueva() {
        let mut guardian = crate::scene::EntityData::new(1, "Guardián".into(), vec![]);
        guardian.dont_destroy_on_load = true;
        let mut nueva = crate::scene::EntityData::new(1, "Nueva".into(), vec![]);
        let mut sd = crate::scene::ScriptComponentData {
            class_name: "Sonda".into(),
            move_speed: 0.0,
            jump_velocity: 0.0,
            auto_demo: false,
            campos: std::collections::BTreeMap::new(),
        };
        sd.campos.insert(
            "objetivo".into(),
            serde_json::json!({"$ref": {"entity": 1}}),
        );
        nueva.scripts = vec![sd];

        let (nuevas, supervivientes) =
            repartir_cambio_escena(&[guardian], vec![nueva]);
        assert_eq!(supervivientes[0].id, 1, "superviviente intacta");
        assert_ne!(nuevas[0].id, 1, "la nueva se reasignó");
        let ref_id = nuevas[0].scripts[0].campos["objetivo"]["$ref"]["entity"]
            .as_u64()
            .unwrap();
        assert_eq!(ref_id, nuevas[0].id, "el $ref sigue a la nueva, no a la superviviente");
    }

    /// DontDestroyOnLoad: un hijo marcado de un padre NO marcado se
    /// desprende y sobrevive como raíz.
    #[test]
    fn dont_destroy_hijo_marcado_se_desprende_del_padre() {
        let base = tmp_project("ddl_hijo");
        write_scene(&base, "Nivel2", |s| {
            s.create_entity("Piso2".into(), vec!["Transform".into()]);
        });

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        let padre = scene.create_entity("Padre".into(), vec!["Transform".into()]);
        let hijo = scene.create_entity("Hijo".into(), vec!["Transform".into()]);
        scene.reparent(hijo, Some(padre));
        scene.get_entity_mut(hijo).unwrap().dont_destroy_on_load = true;

        mgr.request_load("Nivel2").expect("debe validar");
        mgr.apply_pending(&mut scene).expect("debe aplicar");

        let nombres: Vec<&str> = scene.entities.iter().map(|e| e.name.as_str()).collect();
        assert!(nombres.contains(&"Hijo"), "el hijo marcado sobrevive: {nombres:?}");
        assert!(!nombres.contains(&"Padre"), "el padre no marcado se destruye: {nombres:?}");
        let h = scene.entities.iter().find(|e| e.name == "Hijo").unwrap();
        assert_eq!(h.parent, None, "el hijo queda como raíz");
        assert!(h.children.is_empty());

        std::fs::remove_dir_all(&base).ok();
    }

    /// DontDestroyOnLoad: sin marcas, el cambio es la sustitución pura
    /// de siempre (sin supervivientes ni remapeos).
    #[test]
    fn dont_destroy_sin_marcas_sustitucion_pura() {
        let (nuevas, supervivientes) = repartir_cambio_escena(
            &[crate::scene::EntityData::new(1, "Vieja".into(), vec![])],
            vec![crate::scene::EntityData::new(2, "Nueva".into(), vec![])],
        );
        assert!(supervivientes.is_empty());
        assert_eq!(nuevas.len(), 1);
        assert_eq!(nuevas[0].id, 2, "la nueva conserva su id sin colisiones");
    }

    /// Consulta DDOL: la raíz marcada y todo su subárbol responden
    /// true (aunque el hijo no lleve flag propio), el no marcado
    /// false y el inexistente None. Un ciclo de padres sin marca no
    /// cuelga ni inventa supervivencia.
    #[test]
    fn es_dont_destroy_on_load_por_raiz_y_subarbol() {
        let mut raiz = crate::scene::EntityData::new(1, "Raiz".into(), vec![]);
        raiz.dont_destroy_on_load = true;
        raiz.children = vec![2];
        let mut hijo = crate::scene::EntityData::new(2, "Hijo".into(), vec![]);
        hijo.parent = Some(1);
        hijo.children = vec![3];
        let mut nieto = crate::scene::EntityData::new(3, "Nieto".into(), vec![]);
        nieto.parent = Some(2);
        let suelta = crate::scene::EntityData::new(4, "Suelta".into(), vec![]);
        let entidades = vec![raiz, hijo, nieto, suelta];

        assert_eq!(es_dont_destroy_on_load(&entidades, 1), Some(true));
        assert_eq!(es_dont_destroy_on_load(&entidades, 2), Some(true), "hijo de raíz marcada");
        assert_eq!(es_dont_destroy_on_load(&entidades, 3), Some(true), "nieto de raíz marcada");
        assert_eq!(es_dont_destroy_on_load(&entidades, 4), Some(false));
        assert_eq!(es_dont_destroy_on_load(&entidades, 999), None);

        // Ciclo de padres corrupto sin marca: false, sin colgar.
        let mut a = crate::scene::EntityData::new(10, "A".into(), vec![]);
        a.parent = Some(11);
        let mut b = crate::scene::EntityData::new(11, "B".into(), vec![]);
        b.parent = Some(10);
        assert_eq!(es_dont_destroy_on_load(&[a, b], 10), Some(false));
    }

    #[test]
    fn escena_inexistente_no_toca_la_escena_activa() {
        let base = tmp_project("missing");
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        scene.create_entity("Intacta".into(), vec!["Transform".into()]);

        let err = mgr.request_load("NoExiste").expect_err("debe fallar");
        match err {
            SceneError::NotFound { requested, .. } => assert_eq!(requested, "NoExiste"),
            otro => panic!("se esperaba NotFound, llegó {otro:?}"),
        }
        // Un fallo de validación no deja nada encolado ni destruye el mundo.
        assert!(!mgr.has_pending());
        assert_eq!(scene.entities.len(), 1);
        assert_eq!(scene.entities[0].name, "Intacta");

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn json_corrupto_deja_la_escena_anterior_intacta() {
        let base = tmp_project("corrupt");
        std::fs::write(
            base.join("assets/scenes/Rota.scene.json"),
            "{ esto no es una lista de entidades }",
        )
        .unwrap();
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        scene.create_entity("Intacta".into(), vec!["Transform".into()]);

        // La validación sólo comprueba existencia, así que la petición se encola.
        mgr.request_load("Rota").expect("existe, debe encolar");
        let err = mgr.apply_pending(&mut scene).expect_err("debe fallar al parsear");
        assert!(matches!(err, SceneError::Parse { .. }), "llegó {err:?}");

        // Ésta es la garantía del módulo: la escena anterior sobrevive.
        assert_eq!(scene.entities.len(), 1);
        assert_eq!(scene.entities[0].name, "Intacta");
        assert_eq!(mgr.applied_count(), 0);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn nombre_vacio_usa_la_escena_por_defecto_del_proyecto() {
        let base = tmp_project("default");
        write_scene(&base, "Nivel1", |_| {});
        let mgr = SceneManager::new(&base);

        assert_eq!(
            mgr.validate("").expect("debe resolver el default").as_str(),
            "assets/scenes/Nivel1.scene.json"
        );
        assert_eq!(
            mgr.validate("<default>").expect("alias del default").as_str(),
            "assets/scenes/Nivel1.scene.json"
        );

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn peticion_pendiente_se_puede_cancelar() {
        let base = tmp_project("cancel");
        write_scene(&base, "Nivel1", |_| {});
        let mut mgr = SceneManager::new(&base);

        mgr.request_load("Nivel1").unwrap();
        assert!(mgr.has_pending());
        mgr.cancel_pending();
        assert!(!mgr.has_pending());

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn sin_peticion_pendiente_no_hay_nada_que_aplicar() {
        let base = tmp_project("idle");
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        scene.create_entity("Intacta".into(), vec!["Transform".into()]);

        assert!(mgr.apply_pending(&mut scene).unwrap().is_none());
        assert_eq!(scene.entities.len(), 1);
        assert_eq!(mgr.applied_count(), 0);

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn clave_de_guardado_sigue_la_escena_activa_y_no_un_literal() {
        let base = tmp_project("savekey");
        write_scene(&base, "Nivel1", |s| {
            s.create_entity("Uno".into(), vec!["Transform".into()]);
        });
        write_scene(&base, "Nivel2", |s| {
            s.create_entity("Dos".into(), vec!["Transform".into()]);
        });

        let mut mgr = SceneManager::new(&base);

        // Sin archivo asociado todavía: se propone uno derivado del nombre.
        mgr.set_active_name("Nivel2");
        assert_eq!(mgr.save_key(), "assets/scenes/Nivel2.scene.json");

        // Tras cargar, se reescribe exactamente el archivo de origen.
        mgr.request_load("Nivel1").unwrap();
        let mut scene = empty_scene();
        mgr.apply_pending(&mut scene).unwrap().unwrap();
        assert_eq!(mgr.save_key(), "assets/scenes/Nivel1.scene.json");

        // Y la ruta resuelta existe y es escribible por el motor.
        let path = mgr.save_path().unwrap();
        assert!(path.ends_with("assets/scenes/Nivel1.scene.json"));
        scene.save_to_json(&path.to_string_lossy()).unwrap();
        assert!(path.exists());

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn archivo_activo_es_la_unica_fuente_del_destino_de_guardado() {
        // Defecto S1: la identidad de la escena activa (nombre, clave y
        // archivo) vive SOLO en el gestor; cada vía de sustitución la
        // actualiza y «guardar» escribe en el archivo registrado.
        let base = tmp_project("s1");
        write_scene(&base, "Nivel1", |s| {
            s.create_entity("Uno".into(), vec!["Transform".into()]);
        });
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();

        // Carga por el gestor: el archivo queda registrado.
        mgr.request_load("Nivel1").unwrap();
        mgr.apply_pending(&mut scene).unwrap().unwrap();
        let origen = mgr.active_file().unwrap().to_path_buf();
        assert!(origen.ends_with("assets/scenes/Nivel1.scene.json"));
        assert_eq!(mgr.save_path().unwrap(), origen);

        // Apertura directa (open_scene_file): otro archivo, incluso
        // fuera del proyecto y sin clave VFS: manda la ruta registrada.
        let externa = base.join("fuera/NivelExterno.scene.json");
        mgr.set_active_file("NivelExterno", "", externa.clone());
        assert_eq!(mgr.active_scene_name(), "NivelExterno");
        assert_eq!(mgr.save_path().unwrap(), externa);

        // Escena armada en código: sin archivo; el destino vuelve a ser
        // la propuesta derivada del nombre, nunca el archivo anterior.
        mgr.set_active_name("Nivel2");
        assert!(mgr.active_file().is_none());
        assert!(mgr
            .save_path()
            .unwrap()
            .ends_with("assets/scenes/Nivel2.scene.json"));

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn clave_de_guardado_sanea_nombres_peligrosos() {
        // Ni el marcador `Untitled` ni una ruta con `..` pueden producir una
        // clave que escape de `assets/scenes`.
        assert_eq!(scene_key_for_name("Untitled"), "assets/scenes/SampleScene.scene.json");
        assert_eq!(scene_key_for_name("   "), "assets/scenes/SampleScene.scene.json");
        assert_eq!(
            scene_key_for_name("../../etc/passwd"),
            // Los puntos también se sustituyen: no queda ni un `..` en la clave.
            "assets/scenes/______etc_passwd.scene.json"
        );
        // Guiones y espacios son legítimos y se conservan.
        assert_eq!(
            scene_key_for_name("Nivel 2 - Suelo"),
            "assets/scenes/Nivel 2 - Suelo.scene.json"
        );
    }

    #[test]
    fn ciclos_de_carga_sucesivos_son_independientes() {
        let base = tmp_project("cycle");
        write_scene(&base, "Nivel1", |s| {
            s.create_entity("Uno".into(), vec!["Transform".into()]);
        });
        write_scene(&base, "Nivel2", |s| {
            s.create_entity("Dos".into(), vec!["Transform".into()]);
            s.create_entity("Tres".into(), vec!["Transform".into()]);
        });
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();

        for (nombre, esperado) in [("Nivel1", 1usize), ("Nivel2", 2), ("Nivel1", 1)] {
            mgr.request_load(nombre).unwrap();
            let loaded = mgr.apply_pending(&mut scene).unwrap().unwrap();
            assert_eq!(loaded.name, nombre);
            assert_eq!(scene.entities.len(), esperado);
            assert_eq!(mgr.active_scene_name(), nombre);
        }
        assert_eq!(mgr.applied_count(), 3);

        std::fs::remove_dir_all(&base).ok();
    }

    /// Generación + supervivientes + ocurrencias en el resultado de
    /// la carga: la marcada DontDestroyOnLoad (con su hijo) llega en
    /// `survivor_ids`, la generación es la del mundo ya sustituido y
    /// una clase repetida en la escena nueva trae ocurrencias 0 y 1.
    #[test]
    fn carga_reporta_generacion_supervivientes_y_ocurrencias() {
        let base = tmp_project("gen_surv");
        write_scene(&base, "Nivel2", |s| {
            let doble = s.create_entity("Doble".into(), vec!["Transform".into()]);
            for _ in 0..2 {
                s.get_entity_mut(doble).unwrap().add_script(
                    crate::scene::ScriptComponentData {
                        class_name: "Rotator".into(),
                        ..crate::scene::ScriptComponentData::default()
                    },
                );
            }
        });

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        let guardian = scene.create_entity("Guardián".into(), vec!["Script".into()]);
        let hijo = scene.create_entity("Hijo".into(), vec!["Transform".into()]);
        scene.reparent(hijo, Some(guardian));
        scene.create_entity("Efímero".into(), vec!["Script".into()]);
        scene.get_entity_mut(guardian).unwrap().dont_destroy_on_load = true;
        let generacion_antes = scene.generation;

        mgr.request_load("Nivel2").expect("debe validar");
        let loaded = mgr
            .apply_pending(&mut scene)
            .expect("debe aplicar")
            .expect("debe haber carga");

        assert!(loaded.generation > generacion_antes, "generación del proceso, monótona");
        assert_eq!(loaded.generation, scene.generation);
        assert_eq!(
            loaded.survivor_ids,
            std::collections::HashSet::from([guardian, hijo]),
            "la marcada y su descendiente, nadie más"
        );
        // La clase repetida de la escena nueva: ocurrencias 0 y 1 en
        // la misma entidad; la superviviente sigue en `scripted`
        // (el llamante la distingue por survivor_ids y no la
        // reinstancia).
        let doble_id = scene
            .entities
            .iter()
            .find(|e| e.name == "Doble")
            .unwrap()
            .id;
        let rotators: Vec<u32> = loaded
            .scripted
            .iter()
            .filter(|(id, clase, _)| *id == doble_id && clase == "Rotator")
            .map(|(_, _, ocurrencia)| *ocurrencia)
            .collect();
        assert_eq!(rotators, vec![0, 1]);
        assert!(
            loaded.scripted.iter().any(|(id, _, _)| *id == guardian),
            "la superviviente con script sigue reportada: {:?}",
            loaded.scripted
        );

        std::fs::remove_dir_all(&base).ok();
    }

    /// Sonda A→B→A a nivel datos: volver a la escena A produce el
    /// MISMO (entidad, clase, ocurrencia) que la primera vez, pero
    /// con generación distinta y creciente en cada carga. Sin la
    /// generación, la instancia de la primera A parecería válida
    /// para la segunda.
    #[test]
    fn sonda_a_b_a_generacion_distingue_la_vuelta() {
        let base = tmp_project("gen_aba");
        write_scene(&base, "EscenaA", |s| {
            s.create_entity("Jugador".into(), vec!["Transform".into(), "Script".into()]);
        });
        write_scene(&base, "EscenaB", |s| {
            s.create_entity("Otro".into(), vec!["Transform".into(), "Script".into()]);
        });
        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();

        let mut cargas = Vec::new();
        for nombre in ["EscenaA", "EscenaB", "EscenaA"] {
            mgr.request_load(nombre).unwrap();
            cargas.push(mgr.apply_pending(&mut scene).unwrap().unwrap());
        }

        assert!(
            cargas[0].generation < cargas[1].generation
                && cargas[1].generation < cargas[2].generation,
            "cada carga estrena generación (del proceso, monótona): {:?}",
            cargas.iter().map(|c| c.generation).collect::<Vec<_>>()
        );
        assert_eq!(
            cargas[0].scripted, cargas[2].scripted,
            "A y A reportan el mismo (entidad, clase, ocurrencia)"
        );
        assert_ne!(
            cargas[0].generation, cargas[2].generation,
            "pero la generación las distingue"
        );
        assert!(cargas.iter().all(|c| c.survivor_ids.is_empty()));

        std::fs::remove_dir_all(&base).ok();
    }

    /// Sonda sintética de cambio de escena a escala de corpus
    /// (frente .142: MinimalCharacter→FiringRange congelado con
    /// silencio de log): A→B→A tras foto de Play/Stop, con
    /// entidades, scripts, canvas con hijos y un superviviente
    /// DontDestroyOnLoad. Mide cada fase de datos (preparar =
    /// leer+parsear+repartir DDOL, confirmar = sustituir) y exige
    /// que ninguna se acerque al orden de minutos del informe: si
    /// el cambio se congela en campo, el término dominante NO está
    /// en esta ruta de datos y el watchdog de fases de la app debe
    /// nombrar la fase real (compilación, destroy C#, modelos,
    /// lightmaps). Imprime los ms con `--nocapture`.
    #[test]
    fn sonda_cambio_escena_a_b_a_tras_play_stop_escala_corpus() {
        let base = tmp_project("aba_corpus");
        let poblar = |s: &mut SceneState, prefijo: &str| {
            let canvas = s.create_entity(
                format!("{prefijo}Canvas"),
                vec!["Transform".into(), "Canvas".into()],
            );
            if let Some(e) = s.get_entity_mut(canvas) {
                e.canvas = Some(crate::scene::CanvasData::default());
            }
            for i in 0..700 {
                let hijo = s.create_entity(
                    format!("{prefijo}Ui{i}"),
                    vec!["Transform".into(), "RectTransform".into()],
                );
                s.reparent(hijo, Some(canvas));
            }
            for i in 0..1300 {
                let comps = if i % 4 == 0 {
                    vec!["Transform".into(), "Script".into(), "Physics".into()]
                } else {
                    vec!["Transform".into(), "Physics".into()]
                };
                s.create_entity(format!("{prefijo}Ent{i}"), comps);
            }
        };
        write_scene(&base, "EscenaA", |s| poblar(s, "A"));
        write_scene(&base, "EscenaB", |s| poblar(s, "B"));

        let mut mgr = SceneManager::new(&base);
        let mut scene = empty_scene();
        let guardian =
            scene.create_entity("Guardián".into(), vec!["Transform".into(), "Script".into()]);
        scene.get_entity_mut(guardian).unwrap().dont_destroy_on_load = true;

        for (paso, nombre) in ["EscenaA", "EscenaB", "EscenaA"].iter().enumerate() {
            // Play/Stop: foto autorada (clon) y restauración (clon +
            // bump), como restore_play_snapshot a nivel datos.
            let t = std::time::Instant::now();
            let foto = scene.clone();
            let ms_foto = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            scene = foto;
            scene.bump_generation();
            let ms_stop = t.elapsed().as_secs_f64() * 1000.0;
            if paso > 0 {
                // La foto de Stop no trae DDOL de Play: se re-marca
                // para que el superviviente siga cruzando cambios.
                if let Some(e) = scene.get_entity_mut(guardian) {
                    e.dont_destroy_on_load = true;
                }
            }

            mgr.request_load(nombre).unwrap();
            let t = std::time::Instant::now();
            let carga = mgr
                .preparar_carga_pendiente(&scene)
                .unwrap()
                .expect("carga preparada");
            let ms_preparar = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let loaded = mgr.confirmar_carga(&mut scene, carga);
            let ms_confirmar = t.elapsed().as_secs_f64() * 1000.0;

            eprintln!(
                "sonda A->B->A paso {paso} {nombre}: foto {ms_foto:.1} ms, stop {ms_stop:.1} ms, preparar {ms_preparar:.1} ms, confirmar {ms_confirmar:.1} ms, {} entidades, {} scripted, {} supervivientes",
                loaded.entity_ids.len(),
                loaded.scripted.len(),
                loaded.survivor_ids.len()
            );
            assert_eq!(
                loaded.entity_ids.len(),
                2002,
                "2001 de la escena + guardián"
            );
            assert!(loaded.survivor_ids.contains(&guardian));
            assert!(loaded.scripted.len() >= 325);
            for (fase, ms) in [
                ("foto", ms_foto),
                ("stop", ms_stop),
                ("preparar", ms_preparar),
                ("confirmar", ms_confirmar),
            ] {
                assert!(ms < 5_000.0, "fase {fase} de datos tardó {ms:.1} ms");
            }
        }

        std::fs::remove_dir_all(&base).ok();
    }}

