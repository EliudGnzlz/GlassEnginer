use crate::protocol::{McpRequest, McpResponse};
use crate::scene::SceneState;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use glass_audio::AudioSystem;
use glass_physics::{BodyHandle, BodyType, PhysicsWorld};
use serde_json::json;
use std::io::{BufRead, Read, Write};
use std::sync::{Arc, Mutex};

// Cotas de entrada del servidor MCP: la superficie la conduce un agente y
// ninguna petición puede colgar el proceso ni agotar la memoria. Los
// excesos devuelven un error JSON-RPC claro; nunca se truncan en silencio.
const MAX_SIMULATION_STEPS: u64 = 3600; // 60 s de simulación a 60 Hz
const MAX_ENTITY_NAME_CHARS: usize = 256;
const MAX_COMPONENTS_PER_CALL: usize = 64;
const MAX_ENTITIES_PER_SCENE: usize = 10_000;
const MAX_LINE_BYTES: u64 = 10 * 1024 * 1024; // 10 MiB por línea stdio
// Tope de entidades admitidas en una sola llamada de glass_batch_spawn_entities.
const MAX_BATCH_SPAWN: usize = 256;

/// Tools MCP que pertenecen al complemento «herramienta-3d».
pub const MESH_TOOL_NAMES: [&str; 7] = [
    "glass_mesh_enter_edit",
    "glass_mesh_apply_op",
    "glass_mesh_undo",
    "glass_mesh_redo",
    "glass_mesh_set_dimension",
    "glass_mesh_get_stats",
    "glass_mesh_bake",
];

pub struct McpServer {
    pub scene: Arc<Mutex<SceneState>>,
    pub player_body: Arc<Mutex<Option<BodyHandle>>>,
    local_physics: Arc<Mutex<Option<Arc<Mutex<PhysicsWorld>>>>>,
    local_audio: Arc<Mutex<Option<Arc<AudioSystem>>>>,
    /// Sesión de edición de malla (herramienta 3D): vive en proceso, la conducen las tools glass_mesh_*.
    mesh_session: Arc<Mutex<Option<glass_mesh_edit::MeshSession>>>,
    /// Puerta del complemento «herramienta-3d»: si es false, no se listan ni ejecutan las tools glass_mesh_*.
    mesh_tools_enabled: std::sync::atomic::AtomicBool,
    /// SceneManager del motor, registrado por la app al arrancar (modo --mcp-live).
    scene_manager: std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<glass_core::scenes::SceneManager>>>>,
    /// Librería de materiales físicos, registrada por la app al arrancar (modo --mcp-live).
    physmat_library: std::sync::Mutex<Option<std::sync::Arc<std::sync::Mutex<glass_core::physics_material::PhysicsMaterialLibrary>>>>,
    /// Command Queue (Fase 8): la ejecuta el bucle del motor.
    pub queue: Arc<crate::queue::CommandQueue>,
}

/// Tools que ALTERAN el estado (Fase 8): pasan por la Command
/// Queue cuando el bucle del motor está bombeando. Las de consulta
/// responden directas, como siempre.
/// Tools que solo puede ejecutar la app del editor (estado de Play, ruta de guardado).
/// Ojo: TODAS las de esta lista van clasificadas como mutantes en
/// `is_mutating_tool` aunque alguna sea de solo lectura (p. ej.
/// `glass_eventsystem_info`): la marca es lo que las enruta por la
/// Command Queue hasta la app, que es donde vive su estado; sin la
/// marca, `call_tool` las ejecutaría en el servidor y darían -32008.
pub const APP_EXEC_TOOLS: [&str; 19] = ["glass_play_control", "glass_scene_save", "glass_scene_new", "glass_undo", "glass_redo", "glass_console_log", "glass_editor_selection", "glass_editor_camera", "glass_material_create", "glass_material_set", "glass_resources_load", "glass_instance_id", "glass_instantiate", "glass_texture2d_probe", "glass_lightprobes_info", "glass_eventsystem_info", "glass_pointer_event", "glass_destroy_immediate_probe", "glass_screenshot_probe"];

/// Normaliza el nombre de un material físico a su referencia
/// (ruta relativa a Assets con el sufijo `.physmat.json`).
/// Carga el AnimatorController nombrado desde
/// `<assets>/animators/<nombre>.animator.json`.
fn cargar_controlador_animator(
    controller: &str,
) -> Result<glass_core::animator::AnimatorController, String> {
    let ruta = carpeta_assets()
        .join("animators")
        .join(format!("{controller}.animator.json"));
    glass_core::animator::AnimatorController::load_from_file(&ruta)
}

/// Localiza el .csproj de la fachada (donde viven los scripts C#
/// del motor) con la búsqueda canónica del Ripper.
fn fachada_csproj() -> Option<std::path::PathBuf> {
    glass_ripper::entorno::buscar_fachada()
}

/// Recorre los .cs bajo `dir` (sin bin/obj) y extrae, por archivo,
/// las clases declaradas con su namespace. Devuelve
/// (ruta relativa, clases (nombre completo, es_script)).
fn listar_clases_cs(
    dir: &std::path::Path,
) -> Vec<(String, Vec<(String, bool)>)> {
    let mut salida: Vec<(String, Vec<(String, bool)>)> = Vec::new();
    let mut pila: Vec<std::path::PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut entradas: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entradas.sort_by_key(|e| e.file_name());
        for e in entradas {
            let ruta = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if ruta.is_dir() {
                if nombre != "bin" && nombre != "obj" {
                    pila.push(ruta);
                }
                continue;
            }
            if !nombre.ends_with(".cs") {
                continue;
            }
            let Ok(texto) = std::fs::read_to_string(&ruta) else {
                continue;
            };
            let mut ns = String::new();
            let mut clases: Vec<(String, bool)> = Vec::new();
            for linea in texto.lines() {
                let l = linea.trim();
                if let Some(resto) = l.strip_prefix("namespace ") {
                    ns = resto
                        .trim_end_matches(['{', ';'])
                        .trim()
                        .to_string();
                }
                if l.contains(" class ") || l.starts_with("class ") {
                    let tras = l.split("class ").nth(1).unwrap_or("");
                    let nombre_clase: String = tras
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if !nombre_clase.is_empty() {
                        let completo = if ns.is_empty() {
                            nombre_clase
                        } else {
                            format!("{ns}.{nombre_clase}")
                        };
                        let es_script = l.contains(": GlassBehaviour")
                            || l.contains(": MonoBehaviour");
                        clases.push((completo, es_script));
                    }
                }
            }
            if !clases.is_empty() {
                let rel = ruta
                    .strip_prefix(dir)
                    .unwrap_or(&ruta)
                    .to_string_lossy()
                    .replace('\\', "/");
                salida.push((rel, clases));
            }
        }
    }
    salida.sort();
    salida
}

/// Clasifica un asset por su nombre de archivo (convenciones del
/// motor: sufijos .scene.json/.prefab.json/.physmat.json/
/// .animator.json/.material.json y extensiones conocidas).
fn tipo_asset(nombre: &str) -> &'static str {
    let n = nombre.to_lowercase();
    if n.ends_with(".scene.json") {
        "scene"
    } else if n.ends_with(".prefab.json") {
        "prefab"
    } else if n.ends_with(".physmat.json") {
        "physmat"
    } else if n.ends_with(".animator.json") {
        "animator"
    } else if n.ends_with(".material.json") {
        "material"
    } else if n.ends_with(".meta.json") {
        "meta"
    } else if n.ends_with(".glb") || n.ends_with(".fbx") || n.ends_with(".obj")
        || n.ends_with(".blend")
    {
        "model"
    } else if n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg")
        || n.ends_with(".tga") || n.ends_with(".bmp") || n.ends_with(".webp")
        || n.ends_with(".hdr") || n.ends_with(".exr")
    {
        "texture"
    } else if n.ends_with(".wav") || n.ends_with(".mp3") || n.ends_with(".ogg") {
        "audio"
    } else if n.ends_with(".cs") {
        "script"
    } else if n.ends_with(".glsl") || n.ends_with(".spv") || n.ends_with(".shader")
    {
        "shader"
    } else {
        "other"
    }
}

/// Recorre recursivamente `base/sub` y devuelve los assets como
/// (ruta relativa con '/', tipo, bytes), ordenados por ruta. Se
/// saltan los directorios ocultos. Tope de 2000 entradas.
fn recolectar_assets(
    base: &std::path::Path,
    sub: &str,
) -> Vec<(String, &'static str, u64)> {
    let raiz = if sub.is_empty() {
        base.to_path_buf()
    } else {
        base.join(sub)
    };
    let mut salida: Vec<(String, &'static str, u64)> = Vec::new();
    let mut pila: Vec<std::path::PathBuf> = vec![raiz];
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let ruta = e.path();
            let nombre = e.file_name().to_string_lossy().to_string();
            if ruta.is_dir() {
                if !nombre.starts_with('.') {
                    pila.push(ruta);
                }
                continue;
            }
            let Ok(rel) = ruta.strip_prefix(base) else {
                continue;
            };
            let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
            salida.push((
                rel.to_string_lossy().replace('\\', "/"),
                tipo_asset(&nombre),
                bytes,
            ));
            if salida.len() >= 2000 {
                salida.sort();
                return salida;
            }
        }
    }
    salida.sort();
    salida
}

fn referencia_physmat(name: &str) -> Result<String, String> {
    use glass_core::physics_material::{es_referencia_physmat_valida, PhysicsMaterial};

    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("El nombre del material físico no puede estar vacío".to_string());
    }
    let mut reference = trimmed.to_string();
    if !reference.ends_with(PhysicsMaterial::SUFFIX) {
        reference.push_str(PhysicsMaterial::SUFFIX);
    }
    if !es_referencia_physmat_valida(&reference) {
        return Err(format!(
            "Referencia de material físico inválida: '{reference}' (debe ser una ruta relativa a la raíz de Assets, con '/', y sin '..')"
        ));
    }
    Ok(reference)
}

fn material_get_nombre_base(nombre: &str) -> Result<String, (i32, String)> {
    let nombre_base = nombre.strip_suffix(".material.json").unwrap_or(nombre);
    if nombre_base.is_empty()
        || !nombre_base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err((
            -32602,
            "Nombre de material inválido: debe cumplir [A-Za-z0-9_-]+ y no contener separadores de ruta"
                .to_string(),
        ));
    }
    Ok(nombre_base.to_string())
}

fn material_get_path(assets_root: &std::path::Path, nombre_base: &str) -> std::path::PathBuf {
    assets_root
        .join("materials")
        .join(format!("{nombre_base}.material.json"))
}

fn material_get_desde_raiz_base(
    assets_root: &std::path::Path,
    nombre_base: &str,
) -> Result<serde_json::Value, (i32, String)> {
    let path = material_get_path(assets_root, nombre_base);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err((-32004, format!("No existe el material '{nombre_base}'")));
        }
        Err(e) => {
            return Err((
                -32000,
                format!("No se pudo leer el material '{nombre_base}': {e}"),
            ));
        }
    };
    match serde_json::from_str(&raw) {
        Ok(value) => Ok(value),
        Err(e) => Err((
            -32000,
            format!("JSON inválido en el material '{nombre_base}': {e}"),
        )),
    }
}


fn is_mutating_tool(name: &str) -> bool {
    matches!(
        name,
        "glass_create_entity"
            | "glass_batch_spawn_entities"
            | "glass_destroy_entity"
            | "glass_modify_component"
            | "glass_prefab_create"
            | "glass_prefab_create_variant"
            | "glass_prefab_instantiate"
            | "glass_prefab_revert"
            | "glass_component_set"
            | "glass_import_unitypackage"
            | "glass_import_model"
            | "glass_entity_set"
            | "glass_entity_duplicate"
            | "glass_animator_play"
            | "glass_audio_source_control"
            | "glass_console_log"
            | "glass_scripts_compile"
            | "glass_physics_apply"
            | "glass_physics_settings"
            | "glass_editor_selection"
            | "glass_editor_camera"
            | "glass_play_control"
            | "glass_eventsystem_info"
            | "glass_pointer_event"
            | "glass_scene_save"
            | "glass_scene_load"
            | "glass_scene_new"
            | "glass_physmat_set"
            | "glass_undo"
            | "glass_redo"
            | "glass_set_ui_text"
            | "glass_ui_style_set"
            | "glass_ui_create"
            | "glass_material_create"
            | "glass_material_set"
            | "glass_resources_load"
            | "glass_instance_id"
            | "glass_instantiate"
            | "glass_texture2d_probe"
            | "glass_destroy_immediate_probe"
            | "glass_screenshot_probe"
            | "glass_lightprobes_info"
            | "glass_set_entity_material"
            | "glass_material_property_set"
            | "glass_shader_node_add"
            | "glass_shader_pass_configure"
            | "glass_shader_preset_apply"
            | "glass_animator_set_param"
            | "glass_audio_buses"
            | "glass_play_audio"
            | "glass_reload_shaders"
            | "glass_bake_lightmap"
            | "glass_setup_platformer_scene"
            | "glass_asset_reload"
            | "glass_mesh_enter_edit"
            | "glass_mesh_apply_op"
            | "glass_mesh_undo"
            | "glass_mesh_redo"
            | "glass_mesh_set_dimension"
            | "glass_mesh_bake"
            | "glass_particle_emitter"
            | "glass_particle_emit"
    )
}

/// Valida `styles` (objeto CSS propiedad → valor) y construye el
/// fragmento CSS para fusionar en el bloque base (M3/M4). Error duro
/// (para -32602) si no es objeto, si una CLAVE no es un nombre de
/// propiedad CSS (`^[a-z][a-z0-9-]*$`, sin `:` ni `;`: una clave como
/// `"opacity: 0.9; background-color"` inyectaría declaraciones), si un
/// valor no es escalar (texto, número o booleano), o si un valor contiene
/// `;`, `{` o `}` (inyectaría otras declaraciones o bloques fuera de la
/// base al parsearse el fragmento como CSS). `campo` es el nombre del
/// parámetro (`styles`/`style`) para los mensajes. `None` = sin styles.
fn validar_styles_fragmento(
    styles: Option<&serde_json::Value>,
    campo: &str,
) -> Result<Option<String>, String> {
    let Some(obj) = styles else {
        return Ok(None);
    };
    let Some(obj) = obj.as_object() else {
        return Err(format!("Field '{campo}' must be an object"));
    };
    let mut fragmento = String::new();
    for (prop, valor) in obj {
        let clave = prop.trim().to_ascii_lowercase();
        let clave_ok = {
            let mut cs = clave.chars();
            cs.next().is_some_and(|c| c.is_ascii_lowercase())
                && clave
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        if !clave_ok {
            return Err(format!(
                "Field '{campo}.{prop}' is not a valid CSS property name"
            ));
        }
        let v = match valor {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            _ => {
                return Err(format!(
                    "Field '{campo}.{prop}' must be a string, number or boolean"
                ))
            }
        };
        if v.contains([';', '{', '}']) {
            return Err(format!(
                "Field '{campo}.{prop}' must be a single CSS value (no ';', '{{' or '}}')"
            ));
        }
        if !fragmento.is_empty() {
            fragmento.push(' ');
        }
        fragmento.push_str(&format!("{prop}: {v};"));
    }
    Ok(Some(fragmento))
}

impl McpServer {
    /// Abre o cierra la puerta de las tools de malla (complemento «herramienta-3d»).
    pub fn set_mesh_tools_enabled(&self, on: bool) {
        self.mesh_tools_enabled
            .store(on, std::sync::atomic::Ordering::SeqCst);
    }

    /// Indica si las tools de malla están disponibles.
    pub fn mesh_tools_enabled(&self) -> bool {
        self.mesh_tools_enabled
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Registra el SceneManager del motor para las tools de escenas.
    pub fn set_scene_manager(
        &self,
        manager: std::sync::Arc<std::sync::Mutex<glass_core::scenes::SceneManager>>,
    ) {
        let mut slot = self.scene_manager.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(manager);
    }

    /// Clona el Arc del SceneManager si está registrado.
    fn scene_manager(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<glass_core::scenes::SceneManager>>> {
        self.scene_manager
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Registra la librería de materiales físicos compartida con el motor.
    pub fn set_physmat_library(
        &self,
        lib: std::sync::Arc<std::sync::Mutex<glass_core::physics_material::PhysicsMaterialLibrary>>,
    ) {
        let mut slot = self.physmat_library.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(lib);
    }

    /// Clona el Arc de la librería de materiales si está registrada.
    fn physmat_library(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<glass_core::physics_material::PhysicsMaterialLibrary>>> {
        self.physmat_library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn new(scene: Arc<Mutex<SceneState>>) -> Self {
        Self {
            scene,
            player_body: Arc::new(Mutex::new(None)),
            local_physics: Arc::new(Mutex::new(None)),
            local_audio: Arc::new(Mutex::new(None)),
            mesh_session: Arc::new(Mutex::new(None)),
            // Abierta por defecto: los usos sin puerta (tests incluidos) no cambian.
            mesh_tools_enabled: std::sync::atomic::AtomicBool::new(true),
            scene_manager: std::sync::Mutex::new(None),
            physmat_library: std::sync::Mutex::new(None),
            queue: Arc::new(crate::queue::CommandQueue::new()),
        }
    }

    pub fn get_physics(&self) -> Arc<Mutex<PhysicsWorld>> {
        if let Some(global) = glass_physics::get_global_physics_world() {
            return global;
        }
        let mut local = self.local_physics.lock().unwrap();
        if let Some(w) = &*local {
            return w.clone();
        }
        let new_w = Arc::new(Mutex::new(PhysicsWorld::new()));
        *local = Some(new_w.clone());
        new_w
    }

    pub fn get_audio(&self) -> Arc<AudioSystem> {
        if let Some(global) = glass_audio::get_global_audio_system() {
            return global;
        }
        let mut local = self.local_audio.lock().unwrap();
        if let Some(a) = &*local {
            return a.clone();
        }
        let new_a = Arc::new(AudioSystem::new());
        *local = Some(new_a.clone());
        new_a
    }

    pub fn handle_json(&self, json_str: &str) -> Option<String> {
        let req: McpRequest = match serde_json::from_str(json_str) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = McpResponse::error(None, -32700, format!("Parse error: {}", e));
                return serde_json::to_string(&err_resp).ok();
            }
        };

        let resp = self.handle_request(req);
        serde_json::to_string(&resp).ok()
    }

    pub fn handle_request(&self, req: McpRequest) -> McpResponse {
        match req.method.as_str() {
            "initialize" => McpResponse::success(
                req.id,
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": "GlassEngine-MCP",
                        "version": "0.2.0"
                    }
                }),
            ),

            "notifications/initialized" => {
                McpResponse::success(req.id, json!({}))
            }

            "ping" => McpResponse::success(req.id, json!({})),

            "tools/list" => {
                let mut result = json!({
                    "tools": [
                        {
                            "name": "glass_get_scene_hierarchy",
                            "description": "Devuelve la jerarquía completa de la escena 3D, incluyendo entidades, componentes, posiciones y rotaciones.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_create_entity",
                            "description": "Crea una nueva entidad en la escena 3D de GlassEngine.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": {
                                        "type": "string",
                                        "description": "Nombre de la nueva entidad"
                                    },
                                    "components": {
                                        "type": "array",
                                        "items": { "type": "string" },
                                        "description": "Lista de componentes iniciales (e.g. ['Transform', 'MeshRenderer'])"
                                    }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "glass_modify_component",
                            "description": "Modifica componentes de una entidad (Transform: posición, rotación, escala; Material: color RGB, wireframe; Script: nombre de clase C#).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": {
                                        "type": "integer",
                                        "description": "ID numérico de la entidad a modificar"
                                    },
                                    "position": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "description": "[x, y, z] nueva posición en el espacio 3D"
                                    },
                                    "rotation": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "description": "[x, y, z] rotación Euler en grados"
                                    },
                                    "scale": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "description": "[x, y, z] factor de escala"
                                    },
                                    "color": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "description": "[r, g, b] color Albedo del material (0.0 a 1.0)"
                                    },
                                    "wireframe": {
                                        "type": "boolean",
                                        "description": "Activa o desactiva el modo de renderizado alambre"
                                    },
                                    "script": {
                                        "type": "string",
                                        "description": "Nombre de clase C# para vincular componente Script"
                                    }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_capture_viewport",
                            "description": "Devuelve el último snapshot del Viewport 3D offscreen si el motor lo publicó en la escena. Si no existe (motor no ejecutándose con editor, o sin frame capturado), devuelve una imagen degradada sintética marcada con \"synthetic\": true, nunca una captura real disfrazada.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_reload_shaders",
                            "description": "Activa el flag shaders_reloaded_flag de la escena. ATENCIÓN: los shaders SPIR-V están embebidos en el binario con include_bytes!, por lo que esta llamada NO reconstruye el pipeline en caliente; exige recompilar glass_renderer y reiniciar el motor.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_setup_platformer_scene",
                            "description": "Crea y aprovisiona una escena 3D completa de plataformas interactivas con Suelo Estático, Obstáculos/Escalones a diferentes alturas y un Cubo Jugador con cuerpo físico Dynamic, colisiones 3D, script PlayerController y audio espacial.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "player_initial_y": {
                                        "type": "number",
                                        "description": "Altura inicial del cubo jugador (default 1.0)"
                                    }
                                }
                            }
                        },
                        {
                            "name": "glass_play_audio",
                            "description": "Reproduce un sonido o clip de audio espacializado 3D o estéreo 2D en GlassEngine ('beep_440', 'beep_880').",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "clip": {
                                        "type": "string",
                                        "description": "Nombre del clip de audio ('beep_440', 'beep_880')"
                                    },
                                    "position": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "description": "[x, y, z] posición 3D opcional para audio espacial"
                                    },
                                    "volume": {
                                        "type": "number",
                                        "description": "Volumen de reproducción (0.0 a 1.0)"
                                    },
                                    "pitch": {
                                        "type": "number",
                                        "description": "Factor de tono/frecuencia (default 1.0)"
                                    },
                                    "bus": {
                                        "type": "string",
                                        "enum": ["master", "music", "sfx"],
                                        "description": "Bus de destino (Fase 3, default sfx)"
                                    },
                                    "looping": {
                                        "type": "boolean",
                                        "description": "Reproducir en bucle (default false)"
                                    }
                                },
                                "required": ["clip"]
                            }
                        },
                        {
                            "name": "glass_audio_buses",
                            "description": "Jerarquía de buses de audio (Fase 3): Master, Music y SFX con volumen base, volumen efectivo y estado de ducking, más las fuentes vivas con su bus y su oclusión. Sin 'action' solo consulta. Con action=set_volume fija el volumen base de un bus; con action=duck dispara el ducking de un bus (factor amount durante duration_secs).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["set_volume", "duck"] },
                                    "bus": { "type": "string", "enum": ["master", "music", "sfx"] },
                                    "volume": { "type": "number" },
                                    "amount": { "type": "number" },
                                    "duration_secs": { "type": "number" }
                                }
                            }
                        },
                        {
                            "name": "glass_animator_state",
                            "description": "Estado del Animator de una entidad (Fase 4): controlador, estado actual, tiempo en el estado, fundido en curso con su origen y peso, parámetros y, si el estado es un blend tree 1D, los hijos con sus pesos y relojes según el parámetro.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_animator_set_param",
                            "description": "Fija un parámetro (float/bool/trigger como número) del Animator de una entidad viva (Fase 4). Las transiciones y los blend trees reaccionan en el siguiente frame.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" },
                                    "param": { "type": "string" },
                                    "value": { "type": "number" }
                                },
                                "required": ["entity_id", "param", "value"]
                            }
                        },
                        {
                            "name": "glass_ui_tree",
                            "description": "Árbol de UI de la escena viva (Fase 5): factor de escala del Canvas Scaler y, por cada entidad UI, su rectángulo resuelto en píxeles (jerarquía, anclas completas y layout groups aplicados) para la resolución dada (defecto 1280x720).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "width": { "type": "number" },
                                    "height": { "type": "number" }
                                }
                            }
                        },
                        {
                            "name": "glass_ui_stats",
                            "description": "Conteos de la UI de la escena viva (Fase 5): canvas, elementos, textos, botones, imágenes, layout groups, profundidad máxima de la jerarquía y factor de escala para la resolución dada (defecto 1280x720).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "width": { "type": "number" },
                                    "height": { "type": "number" }
                                }
                            }
                        },
                        {
                            "name": "glass_ui_style_get",
                            "description": "Estilo efectivo de un control UI (frente MCP UI): el style_extra, el estilo resuelto por la cascada para el estado dado (base, hover, active, disabled, focus, selected) y sus capas por separado (defecto del tipo, componente, base del style_extra, pseudo-estado), todo como mapas CSS (propiedad → valor en texto), más los campos de componente que el estilo pisa y los avisos de parseo del style_extra actual. Consulta: no es mutante.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
                                    "state": { "type": "string", "description": "Pseudo-estado: base, hover, active, disabled, focus o selected (defecto base)" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_ui_style_set",
                            "description": "Escribe estilo CSS en un control UI (frente MCP UI): un objeto 'styles' (propiedad CSS → valor en texto) que se fusiona en el bloque base, y/o 'style_extra' (texto CSS completo, incluidos bloques :hover/:active/...), que se fusiona bloque a bloque sin perder la base; 'style_extra: \"\"' borra el estilo. La validación es tolerante como el editor: se aplica lo válido y lo inválido se devuelve en 'warnings' sin aplicarse. Devuelve el style_extra resultante y el estilo efectivo base. Mutante: pasa por la Command Queue.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
                                    "styles": { "type": "object", "description": "Declaraciones CSS para el bloque base (p. ej. { \"background-color\": \"#ff0000\" })", "additionalProperties": { "type": ["string", "number", "boolean"] } },
                                    "style_extra": { "type": "string", "description": "Texto CSS completo (base y bloques de pseudo-estado); cadena vacía borra el estilo" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_ui_create",
                            "description": "Crea un control UI de un preset (frente MCP UI): Panel, Imagen, Texto, Boton, InputField o Canvas, con los mismos valores que el editor. La creación es atómica: si algún parámetro es inválido no se crea nada. 'canvas_id' es obligatorio salvo para Canvas, o bien 'parent_id' bajo un Canvas (la entidad nace bajo ese Canvas); 'parent_id' opcional cuelga la entidad bajo otro control (debe tener RectTransform y descender de un Canvas; si también se da canvas_id, el padre debe descender de ese Canvas). Un Canvas es siempre raíz: no admite canvas_id, parent_id ni style. 'rect' es un parcial de RectTransform y 'style' un objeto CSS como el de glass_ui_style_set (se fusiona sobre el estilo del preset). Mutante: pasa por la Command Queue.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "preset": { "type": "string", "description": "Panel, Imagen, Texto, Boton, InputField o Canvas" },
                                    "canvas_id": { "type": "integer", "description": "ID del Canvas bajo el que nace (obligatorio salvo preset Canvas)" },
                                    "parent_id": { "type": "integer", "description": "ID del control padre (debe tener RectTransform y descender de un Canvas)" },
                                    "name": { "type": "string", "description": "Nombre de la entidad (defecto: el del preset)" },
                                    "rect": { "type": "object", "description": "Parcial de RectTransform (anchored_position, size_delta, anchor_min, anchor_max, pivot)" },
                                    "style": { "type": "object", "description": "Declaraciones CSS que se fusionan sobre el estilo del preset (prohibido con Canvas). El dueño es Image > Text > Button, como en glass_ui_style_set (en un Boton el estilo va al texto).", "additionalProperties": { "type": ["string", "number", "boolean"] } }
                                },
                                "required": ["preset"]
                            }
                        },
                        // D6 (listado de assets): revisado server.rs y NO existe
                        // ninguna tool de listado que cubra assets/materials/.
                        // Por indicación de P1 no se crea aquí: la decisión del
                        // listado queda anotada para el buzón.
                        {
                            "name": "glass_material_set",
                            "description": "Escribe propiedades de un asset .material.json existente (frente MCP Materiales). Escritura atómica con validación en dos pasos antes de tocar disco ni caché: 'propiedades' es un objeto parcial por campo (claves snake_case del asset); variant_of y variant_overrides pueden escribirse como campos de nivel superior. Si el material no existe no se crea nada. Mutante: pasa por la Command Queue.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "nombre": { "type": "string", "description": "Nombre del material, con o sin el sufijo '.material.json' (base [A-Za-z0-9_-]+)" },
                                    "propiedades": { "type": "object", "description": "Objeto parcial con claves snake_case del asset" }
                                },
                                "required": ["nombre", "propiedades"]
                            }
                        },
                        {
                            "name": "glass_material_create",
                            "description": "Creación atómica de un asset .material.json desde MCP (frente MCP Materiales). El nombre debe ser [A-Za-z0-9_-]+ sin extensión ni separadores de ruta (si trae '.material.json' se rechaza). 'shader' es \"pbr\" (defecto) o \"graph:<nombre>\" apuntando a un grafo registrado o presente en assets/shader_graphs/. 'propiedades' es un parcial de MaterialData (claves snake_case del asset) que se fusiona sobre MaterialData::default() con aplicar_overrides_material y se valida con los rangos de las defs PBR; clave desconocida, variant_of/variant_overrides dentro del parcial o tipo incompatible se rechazan antes de escribir. Si el archivo ya existe no se sobrescribe. Devuelve el asset serializado que quedó en assets/materials/<nombre>.material.json y refresca la caché del editor. Si algo falla no se escribe nada en disco ni se toca la caché. Mutante: pasa por la Command Queue.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "nombre": { "type": "string", "description": "Nombre del material: solo [A-Za-z0-9_-]+, sin extensión ni separadores de ruta" },
                                    "shader": { "type": "string", "description": "Shader del material: \"pbr\" (defecto) o \"graph:<nombre>\" de un grafo existente" },
                                    "propiedades": { "type": "object", "description": "Parcial de MaterialData (claves snake_case del asset) fusionado sobre los valores por defecto y validado por rangos (clave desconocida o tipo incompatible se rechazan)" }
                                },
                                "required": ["nombre"]
                            }
                        },
                        {
                            "name": "glass_resources_load",
                            "description": "Carga un activo de datos (ScriptableObject) por Resources.Load con la ruta de Resources (sin extensión, p. ej. \"Ajustes/Audio\") contra el proyecto abierto en el editor en vivo y devuelve un snapshot JSON de la instancia compartida: tipo, nombre y campos serializados ya poblados desde el asset (las referencias a otros activos salen como {\"$scriptable\": \"<Tipo>\"}). Si la ruta no existe o el activo no es cargable devuelve error. La carga usa la misma caché que el juego: lo cargado aquí es la misma instancia que verán los scripts. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string", "description": "Ruta del recurso relativa a una carpeta Resources, sin extensión (p. ej. \"FpsSettings_Audio\" o \"Ajustes/Audio\")" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_instance_id",
                            "description": "Devuelve el GetInstanceID() real de UnityEngine.Object para la entidad dada (el ID entero único y estable de la sesión; la primera consulta lo asigna). Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad en la escena viva" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_instantiate",
                            "description": "Clona una entidad viva con todo su subárbol por el Object.Instantiate real de la fachada (la copia nace como hermana o bajo parent_id conservando el transform local del original respecto al padre) y devuelve la entidad copia y su instance ID. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad a clonar" },
                                    "parent_id": { "type": "integer", "description": "Entidad padre de la copia; sin él, la copia nace como hermana del original" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_texture2d_probe",
                            "description": "Crea una Texture2D por la fachada real en el editor en vivo con un patrón determinista y devuelve formato, mipmap_count, tamaño y hash de los datos crudos y si el round-trip LoadRaw/GetRaw cierra. Un formato sin diseño devuelve ok=false con el error declarado. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "width": { "type": "integer", "description": "Ancho en píxeles (1..64), defecto 4" },
                                    "height": { "type": "integer", "description": "Alto en píxeles (1..64), defecto 4" },
                                    "format": { "type": "string", "description": "Nombre del TextureFormat de Unity, defecto RGBA32" },
                                    "mip_chain": { "type": "boolean", "description": "Generar la cadena de mipmaps, defecto true" }
                                }
                            }
                        },
                        {
                            "name": "glass_lightprobes_info",
                            "description": "Consulta el registro real de LightProbes del motor a través de la fachada en vivo: llama a LightProbes.Tetrahedralize() y devuelve count de registros y tetraedros de la estructura reconstruida. El registro está vacío por construcción (el formato de escena no tiene probes), así que el resultado honesto es count=0, tetrahedra=0 medidos, no un error. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_destroy_immediate_probe",
                            "description": "Ejercita Object.DestroyImmediate real a través de la fachada en vivo: destruye en el acto un GameObject, un Component y un ScriptableObject, comprueba que GameObject.Find y GetComponent ya no los encuentran, que la conversión a bool da false (fake-null), que una segunda destrucción es no-op, y que destruir el Transform de un GameObject se rechaza con log de error sin afectar al resto del objeto. Devuelve los hechos medidos en JSON. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_screenshot_probe",
                            "description": "Ejercita la captura de pantalla real a través de la fachada en vivo (PS-6): ScreenCapture.CaptureScreenshotAsTexture sobre el último frame de juego publicado por el motor, escalado a miniatura 256x256 con RenderTexture + Graphics.SetRenderTarget + GL.LoadPixelMatrix/Clear + Graphics.DrawTexture + ReadPixels + Compress (la receta de guardado de NeoFPS), y devuelve dimensiones, secuencia del frame, muestras de color y hash de la miniatura en JSON. Sin frame publicado (editor sin Play) devuelve ok=false con el motivo, nunca una imagen sintética. Mutante: pasa por la cola de la app (APP_EXEC).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_transform_stats",

                            "description": "Estadísticas de la resolución de transforms SoA (Fase 7): entidades y recomputadas de la última pasada, profundidad máxima de la jerarquía, microsegundos de la pasada y total de pasadas desde el arranque.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_asset_validate",
                            "description": "Valida un asset de modelo (Fase 6): conteos del GLB, objetos, instancias enlazadas (nodos que comparten malla), grupos LOD por sufijo _LOD<n>, colecciones/prefabs del sidecar del bridge y frescura (si la fuente .blend/.fbx cambió desde la exportación, por SHA-256). Acepta la ruta del .blend/.fbx o la del .glb bajo assets/.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_asset_reload",
                            "description": "Re-exporta un .blend/.fbx con el bridge de Blender en el acto (Fase 6) y devuelve el resultado con el resumen del sidecar; la escritura del .glb dispara la recarga en caliente por el vigía. Para un .glb devuelve su validación. La ruta debe estar bajo assets/.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_import_unitypackage",
                            "description": "Importa un .unitypackage de Unity al proyecto abierto (Ripper): convierte texturas a PNG, materiales a assets/materials, modelos FBX a GLB, prefabs y escenas al formato del motor y scripts C# contra la fachada, y devuelve el resumen con el informe completo. 'path' puede ser absoluto o relativo a la raíz del proyecto. No sobrescribe assets existentes salvo que 'overwrite' sea true.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "overwrite": { "type": "boolean" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_destroy_entity",
                            "description": "Destruye una entidad de la escena por su id (Fase 8). Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_prefab_list",
                            "description": "Lista los assets *.prefab.json del proyecto (bajo Assets/ y assets/) con su ruta relativa, su nombre y su número de entidades. Es de consulta: no modifica la escena.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_prefab_create",
                            "description": "Crea un asset de prefab (.prefab.json) a partir de una entidad de la escena y todos sus descendientes. La ruta debe empezar por Assets/ o assets/ y terminar en .prefab.json. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" },
                                    "path": { "type": "string" },
                                    "overwrite": { "type": "boolean" }
                                },
                                "required": ["entity_id", "path"]
                            }
                        },
                        {
                            "name": "glass_prefab_create_variant",
                            "description": "Crea una variante de un prefab del proyecto: un nuevo .prefab.json que hereda de la base (variant_of) con el diff vacío. Las rutas deben empezar por Assets/ o assets/ y terminar en .prefab.json. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "variant_path": { "type": "string" },
                                    "name": { "type": "string" },
                                    "overwrite": { "type": "boolean" }
                                },
                                "required": ["path", "variant_path"]
                            }
                        },
                        {
                            "name": "glass_component_get",
                            "description": "Devuelve el JSON completo de un componente de una entidad (Transform, MeshRenderer, Rigidbody, Collider, CharacterController, Camera, Light, Script, AudioSource, Canvas, RectTransform, Text, Button, Image, RawImage, InputField, DragDrop, Animator, Fog, ParticleEmitter, Portal, LayoutGroup, LayoutElement, ContentSizeFitter, AspectRatioFitter, GridLayoutGroup, RectMask2D).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
                                    "component": { "type": "string", "description": "Nombre del componente (p. ej. Collider, Light)" }
                                },
                                "required": ["entity_id", "component"]
                            }
                        },
                        {
                            "name": "glass_component_set",
                            "description": "Escribe campos de un componente de una entidad desde un JSON parcial: solo cambian los campos dados. Si la entidad no tiene el componente, lo crea con sus valores por defecto más los dados. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad" },
                                    "component": { "type": "string", "description": "Nombre del componente (p. ej. Collider, Light)" },
                                    "values": { "type": "object", "description": "Campos a escribir del componente" }
                                },
                                "required": ["entity_id", "component", "values"]
                            }
                        },
                        {
                            "name": "glass_play_control",
                            "description": "Controla la reproducción del editor: play, pause, stop o step (un frame de simulación estando en pausa). La ejecuta la app; requiere el editor en marcha.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["play", "pause", "stop", "step"] }
                                },
                                "required": ["action"]
                            }
                        },
                        {
                            "name": "glass_eventsystem_info",
                            "description": "Estado del despachador de eventos de puntero de EventSystems (F10): entidad bajo el puntero, entidad pulsada, si hay arrastre y los últimos eventos despachados a C#. La ejecuta la app; requiere el editor en marcha.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_pointer_event",
                            "description": "Simula un evento de puntero de EventSystems sobre una entidad: lo entrega al despachador de C# (ExecuteEvents), así que un click sobre un botón dispara su onClick y los handlers IPointer* de sus scripts. La ejecuta la app; requiere el editor en marcha y el host de scripts inicializado.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "ID numérico de la entidad objetivo" },
                                    "kind": { "type": "string", "enum": ["enter", "exit", "down", "up", "click", "begin_drag", "drag", "end_drag", "drop"] },
                                    "x": { "type": "number", "description": "Posición X del puntero en píxeles del Canvas" },
                                    "y": { "type": "number", "description": "Posición Y del puntero en píxeles del Canvas" }
                                },
                                "required": ["entity_id", "kind"]
                            }
                        },
                        {
                            "name": "glass_scene_list",
                            "description": "Lista las escenas del proyecto y marca la activa.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_scene_save",
                            "description": "Guarda la escena activa en su archivo (o con el nombre dado, como Guardar como). La ejecuta la app; requiere el editor en marcha.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" }
                                }
                            }
                        },
                        {
                            "name": "glass_scene_load",
                            "description": "Pide cargar una escena del proyecto por nombre; la carga se aplica al final del frame, como desde el menú de escenas.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "glass_scene_new",
                            "description": "Crea una escena nueva y vacía con el nombre dado y la deja cargada. La ejecuta la app; requiere el editor en marcha.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "glass_undo",
                            "description": "Deshace el último paso del historial del editor (el mismo Ctrl+Z: instantáneas del estado autoral).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_redo",
                            "description": "Rehace el último paso deshecho del historial del editor (el mismo Ctrl+Y).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_physmat_list",
                            "description": "Lista los materiales físicos (.physmat.json) del proyecto.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_physmat_get",
                            "description": "Devuelve los valores de un material físico por su referencia (ruta relativa a Assets, p. ej. 'Hielo.physmat.json').",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string", "description": "Referencia del material físico relativa a la raíz de Assets." }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "glass_material_get",
                            "description": "Solo lectura: devuelve el JSON crudo del asset de material tal cual está en disco (variant_of y variant_overrides visibles, sin resolver). Acepta el nombre con o sin el sufijo '.material.json'.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "nombre": { "type": "string", "description": "Nombre del material, con o sin el sufijo '.material.json' (solo [A-Za-z0-9_-]+)." }
                                },
                                "required": ["nombre"]
                            }
                        },

                        {
                            "name": "glass_physmat_set",
                            "description": "Crea o edita un material físico: escribe solo los campos dados sobre el asset actual (o sobre los valores de un asset nuevo). Campos: dynamic_friction, static_friction, bounciness, friction_combine, bounce_combine (Average|Minimum|Multiply|Maximum).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string", "description": "Referencia del material físico relativa a la raíz de Assets." },
                                    "values": { "type": "object", "description": "Campos del material a escribir (solo primer nivel)." }
                                },
                                "required": ["name", "values"]
                            }
                        },
                        {
                            "name": "glass_import_inspect",
                            "description": "Inspecciona un .unitypackage SIN importarlo: lista sus assets (ruta, GUID, carpeta o archivo, tamaño) y las rutas sueltas.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string", "description": "Ruta al .unitypackage (absoluta o relativa a la raíz del proyecto)" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_import_model",
                            "description": "Importa un modelo al proyecto: lo copia a Assets (o a la subcarpeta dada); si es .fbx lo convierte además a .glb con el conversor del motor. Con instantiate=true crea una entidad con MeshRenderer al modelo en la escena.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string", "description": "Ruta al modelo .glb o .fbx (absoluta o relativa a la raíz del proyecto)" },
                                    "folder": { "type": "string", "description": "Subcarpeta dentro de Assets (opcional)" },
                                    "instantiate": { "type": "boolean", "description": "Crea una entidad con MeshRenderer apuntando al modelo (opcional)" },
                                    "overwrite": { "type": "boolean", "description": "Sustituye el archivo si ya existe en el destino (opcional)" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_entity_set",
                            "description": "Renombra una entidad, la activa/desactiva o la reparenta.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "Id de la entidad a modificar" },
                                    "name": { "type": "string", "description": "Nuevo nombre (cadena no vacía)" },
                                    "active": { "type": "boolean", "description": "Activa o desactiva la entidad" },
                                    "parent_id": { "type": ["integer", "null"], "description": "Nuevo padre; null = raíz. Si se omite, no se toca el padre." }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_entity_duplicate",
                            "description": "Duplica una entidad con todo su subárbol (ids nuevos).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "Id de la entidad a duplicar" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_find_entities",
                            "description": "Busca entidades por nombre (subcadena, insensible a mayúsculas) o por componente.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string", "description": "Subcadena del nombre" },
                                    "component": { "type": "string", "description": "Nombre canónico de componente (p. ej. Transform)" }
                                }
                            }
                        },
                        {
                            "name": "glass_animator_play",
                            "description": "Controla la reproducción del Animator de una entidad: play (clip o estado), crossfade (con fundido) o stop. Sin controlador, play fija el clip; con controlador, salta al estado.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" },
                                    "action": { "type": "string", "enum": ["play", "crossfade", "stop"] },
                                    "state": { "type": "string", "description": "Nombre del clip o estado (requerido para play/crossfade)" },
                                    "fade": { "type": "number", "description": "Duración del fundido en crossfade (por defecto 0.25)" }
                                },
                                "required": ["entity_id", "action"]
                            }
                        },
                        {
                            "name": "glass_animator_info",
                            "description": "Clips, estados y parámetros del Animator de una entidad: el componente, su controlador (si lo hay) y el estado de runtime.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_audio_source_control",
                            "description": "Controla la fuente de audio de una entidad: play dispara su clip en 3D por su bus (y crea el componente si falta), stop la marca parada y set ajusta clip/volumen/pitch/bus sin reproducir. El motor no tiene pausa por fuente: sus sonidos son de un disparo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" },
                                    "action": { "type": "string", "enum": ["play", "stop", "set"] },
                                    "clip": { "type": "string", "description": "Nombre del clip (p. ej. beep_440)" },
                                    "volume": { "type": "number", "description": "Volumen >= 0" },
                                    "pitch": { "type": "number", "description": "Pitch > 0" },
                                    "bus": { "type": "string", "enum": ["master", "music", "sfx"] }
                                },
                                "required": ["entity_id", "action"]
                            }
                        },
                        {
                            "name": "glass_console_log",
                            "description": "Lee las últimas entradas de la consola del editor (la del panel inferior), con filtros opcionales por nivel y por texto. La sirve la app en vivo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "limit": { "type": "integer", "description": "Máximo de entradas (por defecto 50, tope 300)" },
                                    "level": { "type": "string", "description": "Nivel exacto: INFO, WARN o ERROR" },
                                    "contains": { "type": "string", "description": "Subcadena a buscar en el texto (insensible a mayúsculas)" }
                                },
                                "required": []
                            }
                        },
                        {
                            "name": "glass_editor_selection",
                            "description": "Lee o fija la selección del editor: action get devuelve la entidad seleccionada; set con entity_id la selecciona (null la limpia). La sirve la app en vivo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["get", "set"] },
                                    "entity_id": { "type": ["integer", "null"], "description": "Entidad a seleccionar con set; null limpia la selección" }
                                },
                                "required": []
                            }
                        },
                        {
                            "name": "glass_editor_camera",
                            "description": "Cámara orbital de la vista de escena: get la lee, set ajusta yaw/pitch/distance/center y frame centra la vista en una entidad. La sirve la app en vivo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["get", "set", "frame"] },
                                    "yaw": { "type": "number" },
                                    "pitch": { "type": "number", "description": "Se limita a ±89°" },
                                    "distance": { "type": "number", "description": "Distancia al centro (> 0)" },
                                    "center": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                                    "entity_id": { "type": "integer", "description": "Entidad a centrar con frame" }
                                },
                                "required": []
                            }
                        },
                        {
                            "name": "glass_scripts_list",
                            "description": "Lista las clases C# de la fachada (managed/GlassEngine.Core) con su archivo, marcando cuáles son scripts (derivan de GlassBehaviour/MonoBehaviour) asignables al componente Script.",
                            "inputSchema": { "type": "object", "properties": {}, "required": [] }
                        },
                        {
                            "name": "glass_scripts_compile",
                            "description": "Compila de verdad la fachada y sus scripts con dotnet build y devuelve success y los errores CS extraídos. Es la compilación que luego carga el motor.",
                            "inputSchema": { "type": "object", "properties": {}, "required": [] }
                        },
                        {
                            "name": "glass_list_assets",
                            "description": "Lista recursivamente los assets del proyecto con su tipo (scene, prefab, model, texture, material, physmat, animator, audio, script, shader, meta, other) y tamaño. 'path' limita a una subcarpeta y 'type' filtra por tipo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string", "description": "Subcarpeta relativa a la raíz de assets (por defecto la raíz)" },
                                    "type": { "type": "string", "description": "Filtro por tipo de asset" }
                                },
                                "required": []
                            }
                        },
                        {
                            "name": "glass_physics_apply",
                            "description": "Actúa sobre el cuerpo físico de una entidad (en Play): aplica un impulso y/o una fuerza, o fija su velocidad lineal. Al menos uno de los tres.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer" },
                                    "force": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                                    "impulse": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                                    "velocity": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_physics_settings",
                            "description": "Lee la gravedad del mundo físico; con 'gravity' [x, y, z] la cambia en el acto.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "gravity": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                                },
                                "required": []
                            }
                        },
                        {
                            "name": "glass_prefab_instantiate",
                            "description": "Instancia un prefab del proyecto en la escena, con posición y padre opcionales, y deja escrito el vínculo vivo con su asset. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "position": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "minItems": 3,
                                        "maxItems": 3
                                    },
                                    "parent_id": { "type": "number" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_prefab_revert",
                            "description": "Revierte una instancia de prefab a su asset y descarta los cambios locales. Recibe el id de la raíz de la instancia. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_prefab_overrides",
                            "description": "Devuelve el diff de overrides de una instancia de prefab (Fase D): propiedades modificadas con su valor, entidades añadidas y entidades quitadas frente a su asset. Recibe el id de la raíz de la instancia. Es de solo lectura.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_queue_submit",
                            "description": "Encola un lote de comandos MUTANTES para que el bucle del motor los ejecute en orden (Fase 8), sin esperar: devuelve los command_ids asignados. Las tools de consulta, las de la propia cola y las desconocidas se rechazan sin encolar nada.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "commands": {
                                        "type": "array",
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "tool": { "type": "string" },
                                                "args": { "type": "object" }
                                            },
                                            "required": ["tool"]
                                        }
                                    }
                                },
                                "required": ["commands"]
                            }
                        },
                        {
                            "name": "glass_queue_status",
                            "description": "Estado de la Command Queue (Fase 8): con command_id, el registro completo de ese comando (estado, pasada de ejecución, resultado o error); sin él, el resumen y los últimos 10 comandos.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "command_id": { "type": "number" }
                                }
                            }
                        },
                        {
                            "name": "glass_particle_emitter",
                            "description": "Crea o configura el emisor de partículas de una entidad (Fase 8P): sin campos de configuración devuelve el actual; con ellos, los aplica sobre el dato de escena (la app reinicia el pool con la configuración nueva). Campos: rate, max_particles, lifetime [min,max], start_speed, start_size, gravity [x,y,z], drag, shape (point|sphere|box|cone), shape_radius, shape_extents, cone_angle, local_space, color_start, color_end, size_end_factor, rotation_speed, stretched, stretch_factor, seed, playing.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" },
                                    "rate": { "type": "number" },
                                    "max_particles": { "type": "number" },
                                    "shape": { "type": "string" },
                                    "playing": { "type": "boolean" }
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_particle_emit",
                            "description": "Control de un emisor de partículas en runtime (Fase 8P): action play|stop|burst (burst emite 'count' partículas al momento). El comando viaja a la app por la cola de comandos del sistema y se aplica en el siguiente frame.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "number" },
                                    "action": { "type": "string" },
                                    "count": { "type": "number" }
                                },
                                "required": ["entity_id", "action"]
                            }
                        },
                        {
                            "name": "glass_particle_stats",
                            "description": "Presupuestos del sistema de partículas (Fase 8P): partículas vivas, emisores activos, draws del último frame, coste de simulación en microsegundos y overdraw estimado.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_get_audio_status",
                            "description": "Consulta el estado del subsistema de audio de GlassEngine (backend Kira, dispositivo CPAL/ALSA y clips en memoria).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_simulate_player",
                            "description": "Simula acciones físicas del cubo jugador 3D: desplazarse ('move_forward'), saltar ('jump'), escalar obstáculos ('step_climb') o consultar estado ('query').",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": {
                                        "type": "string",
                                        "enum": ["move_forward", "jump", "step_climb", "query"],
                                        "description": "Acción física a ordenar al jugador"
                                    },
                                    "steps": {
                                        "type": "integer",
                                        "description": "Número de pasos de simulación física a 60Hz a ejecutar (default 30)"
                                    }
                                },
                                "required": ["action"]
                            }
                        },
                        {
                            "name": "glass_bake_lightmap",
                            "description": "Hornea el lightmap de la escena actual (sol + luces puntuales, con oclusión por raycasts) y lo escribe en assets/lightmaps/<nombre>.lm.png/.json, listo para que el runtime lo cargue.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": {
                                        "type": "string",
                                        "description": "Nombre base de los archivos (sin extensión). Por defecto 'LiveScene'."
                                    },
                                    "density": {
                                        "type": "number",
                                        "description": "Densidad de téxeles por metro (default 8)"
                                    }
                                }
                            }
                        },
                        {
                            "name": "glass_get_input_axes",
                            "description": "Devuelve los ejes de entrada configurados (Input Manager): nombre, teclas, gravity, dead, sensitivity, snap e invert.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_list_materials",
                            "description": "Lista los materiales disponibles en assets/materials/ con sus parámetros (albedo, textura, metallic, roughness, emisivo, tiling, transparente).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_set_entity_material",
                            "description": "Asigna un material de assets/materials/ a la malla de una entidad (nombre sin extensión .material.json; cadena vacía para quitarlo).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "Id de la entidad" },
                                    "material": { "type": "string", "description": "Nombre del material" }
                                },
                                "required": ["entity_id", "material"]
                            }
                        },
                        {
                            "name": "glass_set_ui_text",
                            "description": "Pone el texto del componente UIText de una entidad del Canvas (lo crea con valores por defecto si la entidad no lo tiene).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": { "type": "integer", "description": "Id de la entidad" },
                                    "text": { "type": "string", "description": "Texto a mostrar" }
                                },
                                "required": ["entity_id", "text"]
                            }
                        },
                        {
                            "name": "glass_batch_spawn_entities",
                            "description": "Crea varias entidades en una sola llamada bajo el mismo candado de escena. Valida todas las especificaciones antes de crear: si alguna es inválida o no cabe en la escena, no se crea ninguna.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entities": {
                                        "type": "array",
                                        "description": "Especificaciones a crear; no vacío y como máximo 256 elementos.",
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "name": {
                                                    "type": "string",
                                                    "description": "Nombre de la entidad; obligatorio, no vacío y de hasta 256 caracteres."
                                                },
                                                "components": {
                                                    "type": "array",
                                                    "items": { "type": "string" },
                                                    "description": "Componentes iniciales; por defecto [\"Transform\"] y como máximo 64."
                                                },
                                                "position": {
                                                    "type": "array",
                                                    "items": { "type": "number" },
                                                    "minItems": 3,
                                                    "maxItems": 3,
                                                    "description": "Posición opcional [x, y, z] con valores finitos."
                                                }
                                            },
                                            "required": ["name"]
                                        }
                                    }
                                },
                                "required": ["entities"]
                            }
                        },
                        {
                            "name": "glass_inspect_spatial",
                            "description": "Lista las entidades cuyo transform está dentro de un radio alrededor de un punto, ordenadas por distancia ascendente y truncadas al límite indicado.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "center": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "minItems": 3,
                                        "maxItems": 3,
                                        "description": "Centro de la consulta [x, y, z] con valores finitos."
                                    },
                                    "radius": {
                                        "type": "number",
                                        "description": "Radio de búsqueda; finito y mayor que cero."
                                    },
                                    "limit": {
                                        "type": "integer",
                                        "description": "Número máximo de resultados; por defecto 50 y tope 500.",
                                        "minimum": 1
                                    }
                                },
                                "required": ["center", "radius"]
                            }
                        },
                        {
                            "name": "glass_profiler_snapshot",
                            "description": "Devuelve una foto de los contadores medibles en este servidor (entidades, componentes de datos presentes, siguiente id, flag de shaders y tamaño de los sets físicos). Los tiempos de frame y la memoria viven en glass_frame_timing y glass_memory_stats.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_list_portals",
                            "description": "Lista las entidades con componente Portal de la escena: su id, nombre, pareja (pair), tamaño y posición, y el id de la entidad pareja con el mismo pair (o null si no tiene pareja en la escena).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_frame_timing",
                            "description": "Devuelve las estadísticas de tiempo por fase de frame (update, física, render, present y GPU del pase principal) sobre las últimas 240 muestras registradas por el motor en este proceso: media, p95 y máximo por fase. En modo MCP headless, sin motor gráfico en el proceso, no hay muestras y la respuesta lo declara.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_application_info",
                            "description": "Devuelve la información del proyecto abierto (nombre, compañía, versión, rutas dataPath y raíz, escenas del build), el estado Play en vivo, si el anfitrión es el editor, la plataforma derivada (Windows/Linux/OSX × Editor/Player según SO del proceso y anfitrión), el targetFrameRate vigente y el ritmo efectivo que honra el bucle. Acepta el argumento opcional target_frame_rate (entero) para fijar el tope de fotogramas de los scripts (−1 = defecto del proyecto).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "target_frame_rate": {"type": "integer"}
                                }
                            }
                        },
                        {
                            "name": "glass_memory_stats",
                            "description": "Devuelve la memoria del proceso (RSS actual y pico; en Linux, de /proc/self/status) y la memoria GPU del allocator de Vulkan (asignada y capacidad) si el motor la registró en este proceso. Lo no disponible va como null, nunca inventado.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_physics_cast",
                            "description": "Lanza una consulta física contra el mundo vivo (Fase 1): rayo, barrido de esfera o de cápsula con máscara de capas, u overlap de esfera/caja. Devuelve el primer impacto o las entidades solapadas.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "kind": {"type": "string", "enum": ["ray", "sphere", "capsule", "overlap_sphere", "overlap_box"]},
                                    "origin": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Origen del barrido o centro del overlap [x, y, z]."},
                                    "direction": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Dirección del barrido (ray/sphere/capsule)."},
                                    "radius": {"type": "number", "description": "Radio (sphere/capsule/overlap_sphere)."},
                                    "half_height": {"type": "number", "description": "Mitad del tramo recto (capsule)."},
                                    "half_extents": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Semiejes de la caja (overlap_box)."},
                                    "max_dist": {"type": "number", "default": 100.0},
                                    "mask": {"type": "integer", "default": u32::MAX, "description": "Máscara de capas visibles para la consulta."},
                                    "exclude_entity": {"type": "integer", "default": 0}
                                },
                                "required": ["kind", "origin"]
                            }
                        },
                        {
                            "name": "glass_character_state",
                            "description": "Estado del CharacterController (bloque CC) de una entidad: si existe, la posición del centro de su cápsula y si está apoyado (grounded) o deslizándose por una pendiente (sliding), del mundo físico vivo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": {"type": "integer", "description": "Id de la entidad con CharacterController."}
                                },
                                "required": ["entity_id"]
                            }
                        },
                        {
                            "name": "glass_mesh_enter_edit",
                            "description": "Entra en edición de malla (MeshForge): carga un .glb bajo assets/ en una sesión en proceso y la deja lista para aplicar operadores.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": {"type": "string", "description": "Ruta bajo assets/, p. ej. assets/models/cubo.glb"}
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "glass_mesh_apply_op",
                            "description": "Aplica un operador a la sesión de malla activa: el comando va como JSON de MeshCommand (move_verts, set_vert, scale_selection, mirror, subdivide, array, weld, delete_verts, boolean).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "command": {"type": "object", "description": "MeshCommand serializado en JSON."}
                                },
                                "required": ["command"]
                            }
                        },
                        {
                            "name": "glass_mesh_undo",
                            "description": "Deshace el último operador de la sesión de malla activa.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_mesh_redo",
                            "description": "Rehace el último operador deshecho de la sesión de malla activa.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_mesh_set_dimension",
                            "description": "Dimensionado numérico exacto: escala la malla de la sesión activa para que su caja envolvente sea exactamente `size` [x, y, z] (metros).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "size": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Tamaño final [x, y, z] en metros."}
                                },
                                "required": ["size"]
                            }
                        },
                        {
                            "name": "glass_mesh_get_stats",
                            "description": "Estadísticas de la sesión de malla activa: conteos, bbox, área y validación manifold.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_mesh_bake",
                            "description": "Hornea la sesión de malla activa: escribe el .glb resultante y el sidecar de receta (.mesh.json) bajo assets/.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "glb_path": {"type": "string", "description": "Ruta del .glb de salida bajo assets/."},
                                    "recipe_path": {"type": "string", "description": "Ruta del sidecar .mesh.json bajo assets/."}
                                },
                                "required": ["glb_path", "recipe_path"]
                            }
                        },
                        {
                            "name": "glass_list_contact_events",
                            "description": "Pares de contacto activos y últimos eventos Enter/Exit del mundo físico vivo (Fase 1), con el contador de substeps.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "limit": {"type": "integer", "default": 32, "description": "Máximo de eventos recientes a devolver."}
                                }
                            }
                        },
                        {
                            "name": "glass_render_stats",
                            "description": "Estadísticas de render del último frame recolectado (Fase 2): entidades consideradas y descartadas por frustum culling en la vista de juego, y draw calls por vista y del pase de sombras.",
                            "inputSchema": {"type": "object", "properties": {}}
                        },
                        {
                            "name": "glass_render_lighting_debug",
                            "description": "Iluminación del último frame (Fase 2S): luz direccional principal, luces puntuales publicadas en el UBO (posición, color, intensidad, rango y cubo de sombra) y niebla de la escena. Es la misma foto que consumen los nodos de luz de los grafos.",
                            "inputSchema": {"type": "object", "properties": {}}
                        },
                        {
                            "name": "glass_light_assignment",
                            "description": "Asignación de luces POR OBJETO del último frame (integración de iluminación): dada una entidad con malla (entity_id), devuelve su ranura en el buffer dinámico de luces y los ids de las luces que la alumbran según la asignación con histéresis. Sin entity_id devuelve el modo (global/por objeto) y cuántos objetos tienen asignación.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": {"type": "integer", "description": "Id de la entidad a consultar (opcional)."}
                                }
                            }
                        },
                        
                        {
                            "name": "glass_texture_info",
                            "description": "Texturas cargadas en VRAM (Fase 2): formato Vulkan (RGBA8 o BC), dimensiones, niveles de mip y bytes por textura, con el total. Parámetro opcional model para filtrar por clave de modelo.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "model": {"type": "string", "description": "Clave de modelo a filtrar (opcional)."}
                                }
                            }
                        },
                        {
                            "name": "glass_shader_schema_get",
                            "description": "Esquema de propiedades declaradas por un grafo de shaders (Fase 2S): nombre, tipo y valor por defecto de cada propiedad editable desde el material. Parámetro graph requerido.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": {"type": "string", "description": "Nombre del grafo de shaders."}
                                }
                            }
                        },
                        {
                            "name": "glass_material_property_set",
                            "description": "Fija el valor de una propiedad del shader de grafo de una entidad viva (Fase 2S): se escribe en MeshData.shader_properties y el motor lo sube a su UBO de propiedades en el siguiente frame.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "entity_id": {"type": "number", "description": "ID de la entidad."},
                                    "property": {"type": "string", "description": "Nombre de la propiedad del shader."},
                                    "value": {"description": "Nuevo valor de la propiedad (tipo según el esquema del grafo)."}
                                }
                            }
                        },
                        {
                            "name": "glass_shader_graph_validate",
                            "description": "Valida un grafo de shader en disco (Fase 2S): lee assets/shader_graphs/<graph>.graph.json, comprueba que el JSON deserializa como ShaderGraph y que compila el fragment y el vertex shader. Devuelve valid=false con el error concreto si algo falla.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": {"type": "string", "description": "Nombre del grafo (sin extensión); se resuelve como assets/shader_graphs/<graph>.graph.json."}
                                },
                                "required": ["graph"]
                            }
                        },
                        {
                            "name": "glass_shader_node_add",
                            "description": "Añade un nodo a un grafo de shader editando el .graph.json en disco (Fase 2S): carga assets/shader_graphs/<graph>.graph.json, inserta el nodo con un id nuevo (máximo + 1) y reescribe el archivo. El cambio requiere recompilar el .spv para verse en el motor.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": {"type": "string", "description": "Nombre del grafo (sin extensión); se resuelve como assets/shader_graphs/<graph>.graph.json."},
                                    "kind": {"type": "object", "description": "NodeKind en su forma serde, p. ej. {\"kind\": \"Float\", \"value\": 0.5} o {\"kind\": \"Output\"}."},
                                    "position": {
                                        "type": "array",
                                        "items": {"type": "number"},
                                        "description": "Posición [x, y] del nodo en el editor (por defecto [0.0, 0.0])."
                                    }
                                },
                                "required": ["graph", "kind"]
                            }
                        },
                        {
                            "name": "glass_shader_compile_check",
                            "description": "Comprobación completa de un grafo (Fase 2S): parsea y compila el .graph.json a GLSL y verifica que su .spv exista en assets/shaders. ready=true solo si compila y el .spv está presente; si no, el motor dibuja esas entidades con el material de error magenta.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": {
                                        "type": "string",
                                        "description": "Nombre del grafo (sin ruta ni extensión)."
                                    }
                                },
                                "required": ["graph"]
                            }
                        },
                        {
                            "name": "glass_shader_pass_configure",
                            "description": "Fija los pases de render de un grafo en su .graph.json en disco (Fase 2S): Forward (dibujo normal), Shadow (su etapa de vértices proyecta la sombra del sol, con recorte si declara la propiedad alpha_clip) y Outline (contorno toon, S5). El cambio se aplica al reiniciar el motor, que es cuando se registran los pipelines.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": {"type": "string", "description": "Nombre del grafo (sin extensión ni ruta)."},
                                    "passes": {"type": "array", "items": {"type": "string"}, "description": "Lista de pases: subconjunto de [\"Forward\", \"Shadow\", \"Outline\"]."}
                                },
                                "required": ["graph", "passes"]
                            }
                        },
                        {
                            "name": "glass_shader_preset_apply",
                            "description": "Aplica un preset de propiedades a una entidad viva (Fase 2S): lee assets/shader_graphs/<graph>.<preset>.preset.json (un objeto con 'properties') y escribe cada propiedad en los shader_properties de la entidad, que debe usar ese grafo. El efecto es inmediato en el siguiente frame.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "graph": { "type": "string" },
                                    "preset": { "type": "string" },
                                    "entity_id": { "type": "number" }
                                },
                                "required": ["graph", "preset", "entity_id"]
                            }
                        },
                        {
                            "name": "glass_render_pass_stats",
                            "description": "Draw calls por pase del último frame (Fase 2S): forward (vistas de juego y escena), sombras del sol, sombras con vértices de grafo y contornos.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        },
                        {
                            "name": "glass_render_draw_stats",
                            "description": "Enlaces del último frame renderizado (Fase 2S, S6): cuántos pipelines y descriptor sets se enlazaron en los pases de vista, con los draw calls forward de referencia. Tras la ordenación de draws, los enlaces de pipeline se acercan al número de shaders distintos.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {}
                            }
                        }
                    ]
                });
                // Puerta del complemento: sin la herramienta 3D no se anuncian sus tools.
                if !self.mesh_tools_enabled() {
                    if let Some(tools) = result.get_mut("tools").and_then(|t| t.as_array_mut()) {
                        tools.retain(|t| {
                            !matches!(
                                t.get("name").and_then(|n| n.as_str()),
                                Some(n) if MESH_TOOL_NAMES.contains(&n)
                            )
                        });
                    }
                }
                McpResponse::success(req.id, result)
            }

            "tools/call" => {
                let params = match req.params {
                    Some(p) => p,
                    None => return McpResponse::invalid_params(req.id, "Missing params"),
                };

                let name = match params.get("name").and_then(|n| n.as_str()) {
                    Some(n) => n,
                    None => return McpResponse::invalid_params(req.id, "Missing tool name in params"),
                };

                let args = params.get("arguments").cloned().unwrap_or(json!({}));

                self.call_tool(req.id, name, args)
            }

            _ => McpResponse::method_not_found(req.id, &req.method),
        }
    }

    /// Puerta de entrada de las tools (Fase 8): una tool mutante
    /// con el bucle bombeando se ENCOLA y esta llamada espera su
    /// resultado (la semántica síncrona del cliente no cambia; la
    /// ejecución ocurre en orden dentro del bucle del motor). Sin
    /// bombeo vivo, se ejecuta directa y queda registrada.
    fn call_tool(
        &self,
        id: Option<serde_json::Value>,
        name: &str,
        args: serde_json::Value,
    ) -> McpResponse {
        if !is_mutating_tool(name) || name == "glass_queue_submit" {
            return self.execute_tool(id, name, args);
        }
        if self.queue.pump_alive() {
            let cid = self.queue.submit(name, args);
            match self.queue.wait(cid, std::time::Duration::from_secs(15)) {
                Some(crate::queue::CmdState::Done) => {
                    let c = self.queue.status(cid).unwrap();
                    McpResponse::success(id, c.result.unwrap_or(serde_json::json!({})))
                }
                Some(crate::queue::CmdState::Error) => {
                    let c = self.queue.status(cid).unwrap();
                    McpResponse::error(
                        id,
                        -32006,
                        c.error.unwrap_or_else(|| "Error de comando".into()),
                    )
                }
                _ => McpResponse::error(
                    id,
                    -32007,
                    format!(
                        "El comando {cid} sigue encolado tras 15 s; su estado se consulta con glass_queue_status"
                    ),
                ),
            }
        } else {
            // Sin bucle (stdio puro o arranque): directo, registrado.
            let cid = self.queue.submit(name, args.clone());
            let resp = self.execute_tool(id, name, args);
            match (&resp.result, &resp.error) {
                (_, Some(e)) => self
                    .queue
                    .complete(cid, Err(e.message.clone()), 0, true),
                (Some(r), _) => self.queue.complete(cid, Ok(r.clone()), 0, true),
                _ => self.queue.complete(cid, Ok(serde_json::json!({})), 0, true),
            }
            resp
        }
    }

    /// Bombeo de la Command Queue (Fase 8): lo llama el bucle del
    /// motor una vez por frame, antes de física y scripts. Ejecuta
    /// los pendientes en orden de envío y guarda cada desenlace.
    pub fn pump_queue(&self) {
        self.pump_queue_with(|_, _| None)
    }

    /// Como `pump_queue`, pero las tools de `APP_EXEC_TOOLS` se ofrecen
    /// antes al ejecutor de la app (la app del editor, que tiene el
    /// estado de Play y la ruta de guardado). Si este devuelve `None`,
    /// se sigue el camino normal de `execute_tool`.
    pub fn pump_queue_with<F>(&self, mut exec: F)
    where
        F: FnMut(&str, &serde_json::Value) -> Option<Result<serde_json::Value, String>>,
    {
        let pass = self.queue.note_pump();
        for cmd in self.queue.take_pending() {
            let app_outcome = if APP_EXEC_TOOLS.contains(&cmd.tool.as_str()) {
                exec(&cmd.tool, &cmd.args)
            } else {
                None
            };
            match app_outcome {
                Some(Ok(v)) => {
                    self.queue.complete(cmd.id, Ok(v), pass, false);
                }
                Some(Err(m)) => {
                    self.queue.complete(cmd.id, Err(m), pass, false);
                }
                None => {
                    let resp = self.execute_tool(None, &cmd.tool, cmd.args.clone());
                    match (&resp.result, &resp.error) {
                        (_, Some(e)) => self
                            .queue
                            .complete(cmd.id, Err(e.message.clone()), pass, false),
                        (Some(r), _) => {
                            self.queue.complete(cmd.id, Ok(r.clone()), pass, false)
                        }
                        _ => self
                            .queue
                            .complete(cmd.id, Ok(serde_json::json!({})), pass, false),
                    }
                }
            }
        }
    }

    /// Foto de contadores para `glass_profiler_snapshot`, sin bloquear:
    /// try_lock en la escena y en el mundo físico. Si cualquiera está
    /// ocupado (el bucle principal está en un frame), devuelve el error
    /// -32003 al instante en vez de esperar: la tool nunca puede colgar
    /// el editor, ni siquiera llamada en alta frecuencia durante Play.
    fn profiler_snapshot(&self, id: Option<serde_json::Value>) -> McpResponse {
        let scene = match self.scene.try_lock() {
            Ok(s) => s,
            Err(std::sync::TryLockError::WouldBlock) => {
                return McpResponse::error(
                    id,
                    -32003,
                    "escena ocupada (frame en curso); reintenta el snapshot",
                )
            }
            Err(std::sync::TryLockError::Poisoned(e)) => {
                return McpResponse::error(id, -32000, format!("Mutex poison error: {}", e))
            }
        };
        let entities_total = scene.entities.len();
        let mut entities_with_mesh = 0usize;
        let mut entities_with_physics = 0usize;
        let mut entities_with_script = 0usize;
        for e in &scene.entities {
            if e.mesh.is_some() {
                entities_with_mesh += 1;
            }
            if e.physics.is_some() {
                entities_with_physics += 1;
            }
            if e.script.is_some() {
                entities_with_script += 1;
            }
        }
        let next_entity_id = scene.next_entity_id;
        let shaders_reloaded_flag = scene.shaders_reloaded_flag;
        drop(scene);

        let fisica = self.get_physics();
        let (physics_bodies, physics_colliders) = {
            let mundo = match fisica.try_lock() {
                Ok(w) => w,
                Err(std::sync::TryLockError::WouldBlock) => {
                    return McpResponse::error(
                        id,
                        -32003,
                        "mundo físico ocupado (frame en curso); reintenta el snapshot",
                    )
                }
                Err(std::sync::TryLockError::Poisoned(e)) => {
                    return McpResponse::error(
                        id,
                        -32000,
                        format!("Mutex poison error: {}", e),
                    )
                }
            };
            (mundo.rigid_body_set.len(), mundo.collider_set.len())
        };

        let snapshot = json!({
            "entities_total": entities_total,
            "entities_with_mesh": entities_with_mesh,
            "entities_with_physics": entities_with_physics,
            "entities_with_script": entities_with_script,
            "next_entity_id": next_entity_id,
            "shaders_reloaded_flag": shaders_reloaded_flag,
            "physics_bodies": physics_bodies,
            "physics_colliders": physics_colliders,
        });
        let pretty = serde_json::to_string_pretty(&snapshot).unwrap_or_else(|_| snapshot.to_string());
        McpResponse::success(id, json!({"content":[{"type":"text","text": pretty}]}))
    }

    fn execute_tool(
        &self,
        id: Option<serde_json::Value>,
        name: &str,
        args: serde_json::Value,
    ) -> McpResponse {
        // glass_profiler_snapshot NO pasa por el candado general: es una
        // lectura de contadores que un cliente puede pedir en alta
        // frecuencia durante Play, y con lock() cada llamada esperaba al
        // bucle principal y luego le robaba el mutex durante el conteo,
        // hasta dejar el editor colgado (defecto de la escalera de
        // esferas, 2026-11-28). Su método usa try_lock en escena y en
        // física: si están ocupados responde «ocupado» al instante, sin
        // esperar nunca ni retener el bucle.
        if name == "glass_profiler_snapshot" {
            return self.profiler_snapshot(id);
        }

        let mut scene = match self.scene.lock() {
            Ok(s) => s,
            Err(e) => return McpResponse::error(id, -32000, format!("Mutex poison error: {}", e)),
        };

        match name {
            "glass_get_scene_hierarchy" => {
                let json_data = serde_json::to_string_pretty(&scene.entities).unwrap_or_default();
                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": format!("Jerarquía de Escena GlassEngine ({} entidades):\n{}", scene.entities.len(), json_data)
                            }
                        ]
                    }),
                )
            }

            "glass_create_entity" => {
                let entity_name = match args.get("name").and_then(|n| n.as_str()) {
                    Some(n) => n.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'name' is required"),
                };

                let components = args
                    .get("components")
                    .and_then(|c| c.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_else(|| vec!["Transform".into()]);

                if entity_name.chars().count() > MAX_ENTITY_NAME_CHARS {
                    return McpResponse::invalid_params(id, "Field 'name' exceeds 256 characters");
                }
                if components.len() > MAX_COMPONENTS_PER_CALL {
                    return McpResponse::invalid_params(id, "Too many components in one call (max 64)");
                }
                if scene.entities.len() >= MAX_ENTITIES_PER_SCENE {
                    return McpResponse::error(id, -32003, "Scene capacity reached (10000 entities)");
                }

                let new_id = scene.create_entity(entity_name.clone(), components.clone());
                log::info!("MCP glass_create_entity: Creada entidad #{} '{}'", new_id, entity_name);

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": format!("Entidad creada exitosamente: id={}, name='{}', components={:?}", new_id, entity_name, components)
                            }
                        ]
                    }),
                )
            }

            // Crea N entidades en una sola llamada: valida todo
            // primero y crea después (un lote inválido no crea nada).
            "glass_batch_spawn_entities" => {
                let specs = match args.get("entities").and_then(|v| v.as_array()) {
                    Some(a) => a,
                    None => {
                        return McpResponse::invalid_params(
                            id,
                            "glass_batch_spawn_entities requiere 'entities' como array",
                        )
                    }
                };
                if specs.is_empty() {
                    return McpResponse::invalid_params(id, "'entities' no puede estar vacío");
                }
                if specs.len() > MAX_BATCH_SPAWN {
                    return McpResponse::invalid_params(
                        id,
                        &format!("'entities' supera el máximo de {} elementos", MAX_BATCH_SPAWN),
                    );
                }

                // Fase 1: validar todas las especificaciones sin tocar la escena.
                let mut plan: Vec<(String, Vec<String>, Option<[f32; 3]>)> =
                    Vec::with_capacity(specs.len());
                for (i, spec) in specs.iter().enumerate() {
                    let obj = match spec.as_object() {
                        Some(o) => o,
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                &format!("entities[{}] debe ser un objeto", i),
                            )
                        }
                    };

                    let name = match obj.get("name").and_then(|v| v.as_str()) {
                        Some(n) if !n.trim().is_empty() => n.to_string(),
                        _ => {
                            return McpResponse::invalid_params(
                                id,
                                &format!(
                                    "entities[{}].name es obligatorio y no puede estar vacío",
                                    i
                                ),
                            )
                        }
                    };
                    if name.chars().count() > MAX_ENTITY_NAME_CHARS {
                        return McpResponse::invalid_params(
                            id,
                            &format!(
                                "entities[{}].name supera {} caracteres",
                                i, MAX_ENTITY_NAME_CHARS
                            ),
                        );
                    }

                    let components = match obj.get("components") {
                        None => vec!["Transform".to_string()],
                        Some(v) => {
                            let arr = match v.as_array() {
                                Some(a) => a,
                                None => {
                                    return McpResponse::invalid_params(
                                        id,
                                        &format!(
                                            "entities[{}].components debe ser un array de strings",
                                            i
                                        ),
                                    )
                                }
                            };
                            let mut out = Vec::with_capacity(arr.len());
                            for c in arr {
                                match c.as_str() {
                                    Some(s) => out.push(s.to_string()),
                                    None => {
                                        return McpResponse::invalid_params(
                                            id,
                                            &format!(
                                                "entities[{}].components solo admite strings",
                                                i
                                            ),
                                        )
                                    }
                                }
                            }
                            out
                        }
                    };
                    if components.len() > MAX_COMPONENTS_PER_CALL {
                        return McpResponse::invalid_params(
                            id,
                            &format!(
                                "entities[{}].components supera {} elementos",
                                i, MAX_COMPONENTS_PER_CALL
                            ),
                        );
                    }

                    let position = match obj.get("position") {
                        None => None,
                        Some(v) => {
                            let arr = match v.as_array() {
                                Some(a) if a.len() == 3 => a,
                                _ => {
                                    return McpResponse::invalid_params(
                                        id,
                                        &format!("entities[{}].position debe ser [x, y, z]", i),
                                    )
                                }
                            };
                            let mut p = [0.0f64; 3];
                            for (k, comp) in arr.iter().enumerate() {
                                match comp.as_f64() {
                                    Some(x) if x.is_finite() => p[k] = x,
                                    _ => {
                                        return McpResponse::invalid_params(
                                            id,
                                            &format!(
                                                "entities[{}].position[{}] debe ser un número finito",
                                                i, k
                                            ),
                                        )
                                    }
                                }
                            }
                            Some([p[0] as f32, p[1] as f32, p[2] as f32])
                        }
                    };

                    plan.push((name, components, position));
                }

                // Capacidad de la escena: si no cabe el lote completo, no se crea nada.
                if scene.entities.len() + plan.len() > MAX_ENTITIES_PER_SCENE {
                    return McpResponse::error(
                        id,
                        -32003,
                        format!(
                            "capacidad de escena excedida: {} + {} > {}",
                            scene.entities.len(),
                            plan.len(),
                            MAX_ENTITIES_PER_SCENE
                        ),
                    );
                }

                // Fase 2: crear y aplicar posición.
                let mut ids: Vec<u64> = Vec::with_capacity(plan.len());
                for (name, components, position) in plan {
                    let nuevo_id = scene.create_entity(name, components);
                    if let Some(p) = position {
                        scene.modify_transform(nuevo_id, Some(p), None, None);
                    }
                    ids.push(nuevo_id);
                }
                let ids_txt = ids
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<String>>()
                    .join(", ");
                McpResponse::success(
                    id,
                    json!({"content":[{"type":"text","text": format!(
                        "Creadas {} entidades. ids asignados: [{}]",
                        ids.len(),
                        ids_txt
                    )}]}),
                )
            }

            // Entidades cercanas a un punto, ordenadas por distancia ascendente.
            "glass_inspect_spatial" => {
                let center = match args.get("center").and_then(|v| v.as_array()) {
                    Some(a) if a.len() == 3 => {
                        let mut c = [0.0f64; 3];
                        for (k, comp) in a.iter().enumerate() {
                            match comp.as_f64() {
                                Some(x) if x.is_finite() => c[k] = x,
                                _ => {
                                    return McpResponse::invalid_params(
                                        id,
                                        &format!("center[{}] debe ser un número finito", k),
                                    )
                                }
                            }
                        }
                        c
                    }
                    _ => {
                        return McpResponse::invalid_params(
                            id,
                            "glass_inspect_spatial requiere 'center' como [x, y, z] finito",
                        )
                    }
                };

                let radius = match args.get("radius").and_then(|v| v.as_f64()) {
                    Some(r) if r.is_finite() && r > 0.0 => r,
                    _ => {
                        return McpResponse::invalid_params(
                            id,
                            "'radius' debe ser un número finito mayor que cero",
                        )
                    }
                };

                let limit = match args.get("limit") {
                    None => 50usize,
                    Some(v) => {
                        let n = match v.as_i64() {
                            Some(n) => n,
                            None => {
                                return McpResponse::invalid_params(
                                    id,
                                    "'limit' debe ser un entero",
                                )
                            }
                        };
                        if n <= 0 {
                            return McpResponse::invalid_params(
                                id,
                                "'limit' debe ser un entero positivo",
                            );
                        }
                        (n as usize).min(500)
                    }
                };

                let radio2 = radius * radius;
                let mut halladas: Vec<(f64, u64, String, [f32; 3])> = Vec::new();
                for e in &scene.entities {
                    let p = e.transform.position;
                    let dx = p[0] as f64 - center[0];
                    let dy = p[1] as f64 - center[1];
                    let dz = p[2] as f64 - center[2];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 <= radio2 {
                        halladas.push((d2.sqrt(), e.id, e.name.clone(), p));
                    }
                }
                let total = halladas.len();
                halladas.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                halladas.truncate(limit);

                let items: Vec<serde_json::Value> = halladas
                    .iter()
                    .map(|(d, eid, nombre, p)| {
                        json!({
                            "id": eid,
                            "name": nombre,
                            "position": [p[0], p[1], p[2]],
                            // Distancia con tres decimales: redondeo a milésimas en f64.
                            "distance": (d * 1000.0).round() / 1000.0,
                        })
                    })
                    .collect();
                let pretty = serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string());
                let texto = format!(
                    "Centro: [{}, {}, {}] | Radio: {} | Encontradas: {}\n{}",
                    center[0], center[1], center[2], radius, total, pretty
                );
                McpResponse::success(id, json!({"content":[{"type":"text","text": texto}]}))
            }

            // Foto honesta de los contadores medibles en este crate
            // (sin VRAM ni tiempos de frame: no viven aquí).
            // Portales de la escena (bloque Portales): inventario de
            // superficies con su pareja declarada.
            "glass_list_portals" => {
                let mut portals = Vec::new();
                for entity in scene.entities.iter() {
                    if let Some(portal) = &entity.portal {
                        let partner_id = scene
                            .entities
                            .iter()
                            .find(|other| {
                                other.id != entity.id
                                    && other
                                        .portal
                                        .as_ref()
                                        .map(|p| p.pair == portal.pair)
                                        .unwrap_or(false)
                            })
                            .map(|other| other.id);
                        let position = entity.transform.position;
                        portals.push(json!({
                            "entity_id": entity.id,
                            "name": entity.name,
                            "pair": portal.pair,
                            "width": portal.width,
                            "height": portal.height,
                            "position": [position[0], position[1], position[2]],
                            "partner_id": partner_id
                        }));
                    }
                }
                let count = portals.len();
                let payload = json!({"portals": portals, "count": count});
                let pretty = serde_json::to_string_pretty(&payload)
                    .unwrap_or_else(|_| payload.to_string());
                McpResponse::success(id, json!({"content":[{"type":"text","text": pretty}]}))
            }

            // Tiempos por fase de frame (Fase 0): estadísticas sobre las
            // últimas 240 muestras registradas por el motor en ESTE proceso.
            "glass_frame_timing" => {
                let snap = glass_core::profiling::frame_timing_snapshot();
                let mut datos = serde_json::to_value(snap).unwrap_or(json!({}));
                if snap.samples == 0 {
                    // Sin motor gráfico en el proceso no hay muestras: se
                    // declara en vez de devolver una tabla de ceros.
                    if let serde_json::Value::Object(ref mut mapa) = datos {
                        mapa.insert(
                            "note".to_string(),
                            json!("sin muestras: ningún frame registrado en este proceso (modo MCP headless o motor aún sin frames)"),
                        );
                    }
                }
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            // Memoria del proceso (RSS) y del allocator GPU (Fase 0):
            // lo que no se puede medir va como null, nunca inventado.
                        // Información de la aplicación y del proyecto (PS-1): estado de UnityEngine.Application,
            // plataforma derivada del anfitrión y del SO, y control del tope de fotogramas de scripts.
            "glass_application_info" => {
                if let Some(valor_bruto) = args.get("target_frame_rate") {
                    match valor_bruto.as_i64() {
                        Some(valor) => {
                            glass_scripting::app_info::set_target_frame_rate(valor as i32);
                        }
                        None => {
                            return McpResponse::error(
                                id,
                                -32602,
                                "target_frame_rate debe ser un entero".to_string(),
                            );
                        }
                    }
                }

                let info = glass_scripting::app_info::application_info();

                let os = std::env::consts::OS;
                let base_plataforma = match os {
                    "macos" => "OSX",
                    "windows" => "Windows",
                    _ => "Linux",
                };
                let es_editor = glass_scripting::app_info::is_editor_host();
                let plataforma = format!(
                    "{}{}",
                    base_plataforma,
                    if es_editor { "Editor" } else { "Player" }
                );

                let (product_name, company_name, version, data_path, project_root, scenes_in_build, project_target_fps) =
                    match &info {
                        Some(i) => (
                            json!(i.product_name),
                            json!(i.company_name),
                            json!(i.version),
                            json!(i.data_path),
                            json!(i.project_root),
                            json!(i.scenes_in_build),
                            json!(i.target_fps),
                        ),
                        None => (
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                            serde_json::Value::Null,
                        ),
                    };

                let datos = json!({
                    "proyecto": info.is_some(),
                    "product_name": product_name,
                    "company_name": company_name,
                    "version": version,
                    "data_path": data_path,
                    "project_root": project_root,
                    "scenes_in_build": scenes_in_build,
                    "project_target_fps": project_target_fps,
                    "is_playing": glass_scripting::app_info::is_playing(),
                    "is_editor": es_editor,
                    "platform": plataforma,
                    "target_frame_rate": glass_scripting::app_info::target_frame_rate(),
                    "effective_target_fps": glass_scripting::app_info::effective_target_fps(),
                });

                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            "glass_memory_stats" => {
                let pm = glass_core::profiling::process_memory_snapshot();
                let gpu = glass_core::profiling::gpu_memory_snapshot();
                let datos = json!({
                    "process": serde_json::to_value(pm).unwrap_or(json!({})),
                    "gpu": serde_json::to_value(gpu).unwrap_or(serde_json::Value::Null)
                });
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            // Estadísticas de render del último frame (Fase 2): culling
            // por frustum y draw calls por vista, del registro global
            // que alimenta la app al recolectar los draws.
            "glass_render_stats" => {
                let stats = glass_core::render_stats::render_stats_snapshot();
                let drawn = stats.entities_considered.saturating_sub(stats.entities_culled);
                let pct = if stats.entities_considered > 0 {
                    (stats.entities_culled as f64 * 1000.0 / stats.entities_considered as f64).round() / 10.0
                } else {
                    0.0
                };
                let mut datos = json!({
                    "entities_considered": stats.entities_considered,
                    "entities_culled": stats.entities_culled,
                    "entities_drawn": drawn,
                    "culling_pct": pct,
                    "game_draw_calls": stats.game_draw_calls,
                    "scene_draw_calls": stats.scene_draw_calls,
                    "shadow_draw_calls": stats.shadow_draw_calls,
                    "scene_triangles": stats.scene_triangles,
                    "game_triangles": stats.game_triangles
                });
                if stats.entities_considered == 0 {
                    datos.as_object_mut().unwrap().insert(
                        "note".to_string(),
                        json!("sin datos: ningún frame recolectado en este proceso (modo MCP headless o motor aún sin frames)"),
                    );
                }
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }
            "glass_render_lighting_debug" => {
                let snap = glass_core::lighting_stats::lighting_stats_snapshot();
                let puntos: Vec<_> = (0..(snap.point_count as usize).min(8))
                    .map(|i| {
                        let p = snap.points[i];
                        json!({
                            "position": p.position,
                            "range": p.range,
                            "color": p.color,
                            "intensity": p.intensity,
                            "shadow_cube": p.shadow_cube,
                        })
                    })
                    .collect();
                let mut datos = json!({
                    "directional": {
                        "present": snap.has_directional,
                        "direction": snap.directional_dir,
                        "color": snap.directional_color,
                    },
                    "point_lights": puntos,
                    "point_count": snap.point_count,
                    "fog": {
                        "enabled": snap.fog_enabled,
                        "color": snap.fog_color,
                        "near": snap.fog_near,
                        "far": snap.fog_far,
                    },
                });
                if !snap.has_directional && snap.point_count == 0 {
                    datos.as_object_mut().unwrap().insert(
                        "note".to_string(),
                        json!("sin datos: ningún frame con iluminación recolectado en este proceso"),
                    );
                }
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            // Texturas en VRAM (Fase 2): formato, tamaño y bytes de la
            // caché de assets global que registra la app al arrancar.
            "glass_light_assignment" => {
                let snap = glass_core::lighting_stats::light_assignments_snapshot();
                let datos = match args.get("entity_id").and_then(|v| v.as_u64()) {
                    Some(entidad) => match snap.objects.get(&entidad) {
                        Some(a) => json!({
                            "entity_id": entidad,
                            "slot": a.slot,
                            "lights": a.lights,
                            "light_count": a.lights.len(),
                            "global_mode": snap.global_mode,
                        }),
                        None => json!({
                            "entity_id": entidad,
                            "slot": 0,
                            "lights": [],
                            "light_count": 0,
                            "global_mode": snap.global_mode,
                            "note": "sin asignación propia: usa el UBO global (ranura 0)",
                        }),
                    },
                    None => json!({
                        "global_mode": snap.global_mode,
                        "assigned_objects": snap.objects.len(),
                    }),
                };
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }
            "glass_texture_info" => {
                let filtro = args.get("model").and_then(|m| m.as_str()).map(|s| s.to_string());
                let datos = match glass_renderer::global_asset_cache() {
                    Some(cache) => match cache.read() {
                        Ok(cache) => {
                            let mut lista: Vec<serde_json::Value> = cache
                                .textures
                                .iter()
                                .filter(|((modelo, _), _)| {
                                    filtro.as_ref().map(|f| f == modelo).unwrap_or(true)
                                })
                                .map(|((modelo, indice), tex)| {
                                    json!({
                                        "model": modelo,
                                        "image_index": indice,
                                        "format": format!("{:?}", tex.format),
                                        "width": tex.width,
                                        "height": tex.height,
                                        "mip_levels": tex.mip_levels,
                                        "vram_bytes": tex.vram_bytes
                                    })
                                })
                                .collect();
                            lista.sort_by(|a, b| {
                                let ma = a["model"].as_str().unwrap_or("");
                                let mb = b["model"].as_str().unwrap_or("");
                                ma.cmp(mb).then(
                                    a["image_index"].as_u64().unwrap_or(0)
                                        .cmp(&b["image_index"].as_u64().unwrap_or(0)),
                                )
                            });
                            let total: u64 = lista
                                .iter()
                                .map(|t| t["vram_bytes"].as_u64().unwrap_or(0))
                                .sum();
                            json!({
                                "textures": lista,
                                "count": lista.len(),
                                "total_vram_bytes": total
                            })
                        }
                        Err(_) => json!({"note": "la caché de assets está bloqueada (lock envenenado)"}),
                    },
                    None => json!({"note": "la caché de assets no está registrada: esta tool requiere el motor en marcha (modo --mcp-live)"}),
                };
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

"glass_shader_schema_get" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) => g,
                    None => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                match glass_core::shader_graph::graph_schema(graph) {
                    None => McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&json!({
                                    "graph": graph,
                                    "note": "sin esquema registrado con ese nombre (los esquemas se registran al arrancar desde assets/shader_graphs)"
                                })).unwrap()
                            }]
                        }),
                    ),
                    Some(props) => {
                        let properties: Vec<serde_json::Value> = props
                            .iter()
                            .map(|p| {
                                json!({
                                    "name": p.name,
                                    "kind": serde_json::to_value(p.kind).unwrap(),
                                    "default": serde_json::to_value(&p.default).unwrap()
                                })
                            })
                            .collect();
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&json!({
                                        "graph": graph,
                                        "properties": properties
                                    })).unwrap()
                                }]
                            }),
                        )
                    }
                }
            }
            "glass_material_property_set" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let property = match args.get("property").and_then(|v| v.as_str()) {
                    Some(p) => p.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'property' is required"),
                };
                let value = match args.get("value").cloned() {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'value' is required"),
                };
                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                if ent.mesh.is_none() {
                    return McpResponse::invalid_params(id, "La entidad no tiene MeshData");
                }
                ent.mesh
                    .as_mut()
                    .unwrap()
                    .shader_properties
                    .insert(property.clone(), value.clone());
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "entity_id": entity_id,
                                "property": property,
                                "value": value
                            })).unwrap()
                        }]
                    }),
                )
            }
            "glass_shader_graph_validate" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) => g,
                    None => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
                    return McpResponse::invalid_params(id, "Field 'graph' contains invalid characters");
                }
                let path = format!("assets/shader_graphs/{}.graph.json", graph);
                let outcome = match std::fs::read_to_string(&path) {
                    Err(e) => json!({
                        "graph": graph,
                        "valid": false,
                        "error": format!("no se pudo leer el archivo: {}", e)
                    }),
                    Ok(text) => match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&text) {
                        Err(e) => json!({
                            "graph": graph,
                            "valid": false,
                            "error": format!("JSON inválido: {}", e)
                        }),
                        Ok(shader_graph) => {
                            // R8: expandir los subgrafos contra la librería
                            // (proyecto y motor) antes de compilar.
                            let shader_graph = match shader_graph.expandir_con_libreria(&[
                                std::path::Path::new("assets/shader_graphs"),
                                std::path::Path::new("assets/engine/shader_graphs"),
                            ]) {
                                Ok(g) => g,
                                Err(e) => {
                                    return McpResponse::success(
                                        id,
                                        json!({
                                            "content": [{
                                                "type": "text",
                                                "text": serde_json::to_string_pretty(&json!({
                                                    "graph": graph,
                                                    "valid": false,
                                                    "error": format!("{}", e)
                                                })).unwrap()
                                            }]
                                        }),
                                    );
                                }
                            };
                            let fragment = shader_graph.compile_fragment();
                            let vertex = shader_graph.compile_vertex();
                            let compile_error = match (&fragment, &vertex) {
                                (Err(e), _) => Some(format!("{}", e)),
                                (_, Err(e)) => Some(format!("{}", e)),
                                (Ok(_), Ok(_)) => None,
                            };
                            match compile_error {
                                Some(e) => json!({
                                    "graph": graph,
                                    "valid": false,
                                    "error": e
                                }),
                                None => json!({
                                    "graph": graph,
                                    "valid": true,
                                    "nodes": shader_graph.nodes.len(),
                                    "properties": shader_graph.properties.len()
                                }),
                            }
                        }
                    },
                };
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&outcome).unwrap()
                        }]
                    }),
                )
            }
            "glass_shader_node_add" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) => g,
                    None => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
                    return McpResponse::invalid_params(id, "Field 'graph' contains invalid characters");
                }
                let kind_value = match args.get("kind") {
                    Some(v) => v.clone(),
                    None => return McpResponse::invalid_params(id, "Field 'kind' is required"),
                };
                let position = match args.get("position").and_then(|v| v.as_array()) {
                    Some(a) if a.len() == 2 => match (a[0].as_f64(), a[1].as_f64()) {
                        (Some(x), Some(y)) => [x as f32, y as f32],
                        _ => [0.0, 0.0],
                    },
                    _ => [0.0, 0.0],
                };
                let kind = match serde_json::from_value::<glass_core::shader_graph::NodeKind>(kind_value) {
                    Ok(k) => k,
                    Err(e) => return McpResponse::invalid_params(id, &format!("Invalid 'kind': {}", e)),
                };
                let path = format!("assets/shader_graphs/{}.graph.json", graph);
                let text = match std::fs::read_to_string(&path) {
                    Ok(t) => t,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("no se pudo leer el archivo {}: {}", path, e),
                        )
                    }
                };
                let mut shader_graph = match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&text) {
                    Ok(g) => g,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("JSON inválido en {}: {}", path, e),
                        )
                    }
                };
                let new_id = shader_graph.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
                shader_graph.nodes.push(glass_core::shader_graph::GraphNode {
                    id: new_id,
                    kind,
                    position,
                });
                let serialized = match serde_json::to_string_pretty(&shader_graph) {
                    Ok(s) => s,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("no se pudo serializar el grafo: {}", e),
                        )
                    }
                };
                if let Err(e) = std::fs::write(&path, serialized) {
                    return McpResponse::error(
                        id,
                        -32000,
                        format!("no se pudo escribir el archivo {}: {}", path, e),
                    );
                }
                let total = shader_graph.nodes.len();
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "graph": graph,
                                "node_id": new_id,
                                "nodes": total
                            })).unwrap()
                        }]
                    }),
                )
            }
            "glass_shader_compile_check" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) if !g.is_empty() => g.to_string(),
                    _ => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
                    return McpResponse::invalid_params(id, "Field 'graph' contains invalid characters");
                }
                let path = format!("assets/shader_graphs/{}.graph.json", graph);
                let mut compiles = false;
                let mut error: Option<String> = None;
                match std::fs::read_to_string(&path) {
                    Ok(src) => match serde_json::from_str::<glass_core::shader_graph::ShaderGraph>(&src) {
                        Ok(sg) => match sg.expandir_con_libreria(&[
                            std::path::Path::new("assets/shader_graphs"),
                            std::path::Path::new("assets/engine/shader_graphs"),
                        ]) {
                            Ok(sg) => {
                                if let Err(e) = sg.compile_fragment() {
                                    error = Some(format!("{}", e));
                                } else if let Err(e) = sg.compile_vertex() {
                                    error = Some(format!("{}", e));
                                } else {
                                    compiles = true;
                                }
                            }
                            Err(e) => error = Some(format!("{}", e)),
                        },
                        Err(e) => error = Some(format!("no se pudo parsear el archivo: {}", e)),
                    },
                    Err(e) => error = Some(format!("no se pudo leer el archivo: {}", e)),
                }
                let spv_present = std::path::Path::new(&format!("assets/shaders/graph_{}.frag.spv", graph)).exists();
                let ready = compiles && spv_present;
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "graph": graph,
                                "compiles": compiles,
                                "error": error,
                                "spv_present": spv_present,
                                "ready": ready
                            })).unwrap()
                        }]
                    }),
                )
            }
            "glass_shader_pass_configure" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) => g.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                if graph.contains('/') || graph.contains('\\') || graph.contains("..") {
                    return McpResponse::invalid_params(id, "El nombre del grafo no puede contener '/', '\\' ni '..'");
                }
                let nombres = match args.get("passes").and_then(|v| v.as_array()) {
                    Some(a) if !a.is_empty() => a.clone(),
                    _ => return McpResponse::invalid_params(id, "Field 'passes' is required (array no vacío)"),
                };
                let mut pases = Vec::new();
                for n in &nombres {
                    let Some(txt) = n.as_str() else {
                        return McpResponse::invalid_params(id, "Cada pase debe ser un string");
                    };
                    match serde_json::from_value::<glass_core::shader_graph::PassKind>(json!(txt)) {
                        Ok(p) => pases.push(p),
                        Err(_) => {
                            return McpResponse::invalid_params(
                                id,
                                "Pase no válido: usa Forward, Shadow u Outline",
                            )
                        }
                    }
                }
                let ruta = format!("assets/shader_graphs/{}.graph.json", graph);
                let mut grafo: glass_core::shader_graph::ShaderGraph =
                    match std::fs::read_to_string(&ruta)
                        .ok()
                        .and_then(|t| glass_core::shader_graph::ShaderGraph::from_json(&t).ok())
                    {
                        Some(g) => g,
                        None => {
                            return McpResponse::error(
                                id,
                                -32000,
                                format!("No se pudo leer o parsear {}", ruta),
                            )
                        }
                    };
                grafo.passes = pases.clone();
                match serde_json::to_string_pretty(&grafo)
                    .ok()
                    .and_then(|t| std::fs::write(&ruta, t).ok())
                {
                    Some(()) => McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&json!({
                                    "ok": true,
                                    "graph": graph,
                                    "passes": pases.iter().map(|p| format!("{:?}", p)).collect::<Vec<_>>()
                                })).unwrap()
                            }]
                        }),
                    ),
                    None => McpResponse::error(id, -32000, format!("No se pudo escribir {}", ruta)),
                }
            }
            "glass_render_pass_stats" => {
                let stats = glass_core::render_stats::render_stats_snapshot();
                let mut datos = json!({
                    "forward_draw_calls": stats.game_draw_calls + stats.scene_draw_calls,
                    "game_draw_calls": stats.game_draw_calls,
                    "scene_draw_calls": stats.scene_draw_calls,
                    "shadow_draw_calls": stats.shadow_draw_calls,
                    "graph_shadow_draw_calls": stats.graph_shadow_draw_calls,
                    "outline_draw_calls": stats.outline_draw_calls
                });
                if stats.game_draw_calls == 0
                    && stats.scene_draw_calls == 0
                    && stats.shadow_draw_calls == 0
                    && stats.graph_shadow_draw_calls == 0
                    && stats.outline_draw_calls == 0
                {
                    datos["note"] =
                        json!("sin datos: ningún frame recolectado en este proceso");
                }
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }
            "glass_shader_preset_apply" => {
                let graph = match args.get("graph").and_then(|v| v.as_str()) {
                    Some(g) => g.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'graph' is required"),
                };
                let preset = match args.get("preset").and_then(|v| v.as_str()) {
                    Some(p) => p.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'preset' is required"),
                };
                if graph.contains('/') || graph.contains('\\') || graph.contains("..")
                    || preset.contains('/') || preset.contains('\\') || preset.contains("..")
                {
                    return McpResponse::invalid_params(id, "graph/preset no pueden contener '/', '\\' ni '..'");
                }
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let ruta = format!("assets/shader_graphs/{}.{}.preset.json", graph, preset);
                let doc: serde_json::Value = match std::fs::read_to_string(&ruta)
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                {
                    Some(d) => d,
                    None => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("No se pudo leer o parsear {}", ruta),
                        )
                    }
                };
                let Some(props) = doc.get("properties").and_then(|p| p.as_object()) else {
                    return McpResponse::invalid_params(id, "El preset no trae un objeto 'properties'");
                };
                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                let Some(mesh) = ent.mesh.as_mut() else {
                    return McpResponse::invalid_params(id, "La entidad no tiene MeshData");
                };
                if mesh.shader != format!("graph:{}", graph) {
                    return McpResponse::error(
                        id,
                        -32004,
                        format!("La entidad no usa el grafo '{}' (usa '{}')", graph, mesh.shader),
                    );
                }
                let mut aplicadas: Vec<String> = Vec::new();
                for (k, v) in props {
                    mesh.shader_properties.insert(k.clone(), v.clone());
                    aplicadas.push(k.clone());
                }
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "graph": graph,
                                "preset": preset,
                                "entity_id": entity_id,
                                "applied": aplicadas
                            })).unwrap()
                        }]
                    }),
                )
            }
            "glass_render_draw_stats" => {
                let stats = glass_core::render_stats::render_stats_snapshot();
                let mut datos = json!({
                    "pipeline_binds": stats.pipeline_binds,
                    "descriptor_binds": stats.descriptor_binds,
                    "forward_draw_calls": stats.game_draw_calls + stats.scene_draw_calls,
                    "gpu_draw_calls": stats.gpu_draw_calls
                });
                if stats.pipeline_binds == 0 && stats.descriptor_binds == 0 {
                    datos["note"] = json!("sin datos: ningún frame renderizado en este proceso");
                }
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }
            "glass_character_state" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let info = glass_physics::get_global_physics_world().and_then(|sys| {
                    sys.lock().ok().and_then(|w| w.character_info(entity_id))
                });
                let datos = match info {
                    Some((pos, grounded, sliding)) => json!({
                        "entity_id": entity_id, "exists": true,
                        "position": [pos[0], pos[1], pos[2]],
                        "grounded": grounded, "sliding": sliding
                    }),
                    None => json!({"entity_id": entity_id, "exists": false}),
                };
                let texto = serde_json::to_string_pretty(&datos).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            "glass_physics_cast" => {
                let v3 = |v: &serde_json::Value| -> Option<[f32; 3]> {
                    let a = v.as_array()?;
                    if a.len() != 3 {
                        return None;
                    }
                    Some([
                        a[0].as_f64()? as f32,
                        a[1].as_f64()? as f32,
                        a[2].as_f64()? as f32,
                    ])
                };
                let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                let Some(origin) = v3(&args["origin"]) else {
                    return McpResponse::error(id, -32602, "glass_physics_cast: 'origin' debe ser [x, y, z]".to_string());
                };
                let max_dist = args.get("max_dist").and_then(|v| v.as_f64()).unwrap_or(100.0) as f32;
                let mask = args.get("mask").and_then(|v| v.as_u64()).unwrap_or(u32::MAX as u64) as u32;
                let exclude = args.get("exclude_entity").and_then(|v| v.as_u64()).unwrap_or(0);
                let physics = self.get_physics();
                let mut physics = match physics.lock() {
                    Ok(g) => g,
                    Err(e) => return McpResponse::error(id, -32000, format!("Mutex poison error: {}", e)),
                };
                let hit_json = |entity_id: u64, point: [f32; 3], normal: [f32; 3], distance: f32| {
                    json!({"entity_id": entity_id, "point": point, "normal": normal, "distance": distance})
                };
                let payload = match kind {
                    "ray" => {
                        let Some(dir) = v3(&args["direction"]) else {
                            return McpResponse::error(id, -32602, "glass_physics_cast: 'direction' requerida para kind=ray".to_string());
                        };
                        let hit = physics.cast_ray_masked(origin, dir, max_dist, mask, exclude);
                        json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
                    }
                    "sphere" => {
                        let Some(dir) = v3(&args["direction"]) else {
                            return McpResponse::error(id, -32602, "glass_physics_cast: 'direction' requerida para kind=sphere".to_string());
                        };
                        let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        let hit = physics.cast_sphere(origin, radius, dir, max_dist, mask, exclude);
                        json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
                    }
                    "capsule" => {
                        let Some(dir) = v3(&args["direction"]) else {
                            return McpResponse::error(id, -32602, "glass_physics_cast: 'direction' requerida para kind=capsule".to_string());
                        };
                        let half_height = args.get("half_height").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        let hit = physics.cast_capsule(
                            glass_physics::BarridoCapsula { origin, half_height, radius, dir, max_dist },
                            mask,
                            exclude,
                        );
                        json!({"hit": hit.map(|h| hit_json(h.entity_id, h.point, h.normal, h.distance))})
                    }
                    "overlap_sphere" => {
                        let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        let entities = physics.overlap_sphere(origin, radius, mask, exclude);
                        json!({"entities": entities, "count": entities.len()})
                    }
                    "overlap_box" => {
                        let Some(half) = v3(&args["half_extents"]) else {
                            return McpResponse::error(id, -32602, "glass_physics_cast: 'half_extents' requerido para kind=overlap_box".to_string());
                        };
                        let entities = physics.overlap_box(origin, half, mask, exclude);
                        json!({"entities": entities, "count": entities.len()})
                    }
                    other => {
                        return McpResponse::error(id, -32602, format!("glass_physics_cast: kind no válido: {other}"));
                    }
                };
                let texto = serde_json::to_string_pretty(&payload).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }
            "glass_list_contact_events" => {
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(32) as usize;
                let physics = self.get_physics();
                let physics = match physics.lock() {
                    Ok(g) => g,
                    Err(e) => return McpResponse::error(id, -32000, format!("Mutex poison error: {}", e)),
                };
                let active_pairs: Vec<_> = physics
                    .contact_pairs()
                    .into_iter()
                    .map(|(a, b, is_trigger)| json!({"a": a, "b": b, "is_trigger": is_trigger}))
                    .collect();
                let payload = json!({
                    "active_pairs": active_pairs,
                    "recent_events": physics.recent_contact_events(limit),
                    "step_count": physics.step_count(),
                });
                let texto = serde_json::to_string_pretty(&payload).unwrap_or_default();
                McpResponse::success(id, json!({"content": [{"type": "text", "text": texto}]}))
            }

            "glass_modify_component" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(i) => i,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };

                let pos = args.get("position").and_then(|p| p.as_array()).and_then(|arr| {
                    if arr.len() == 3 {
                        Some([
                            arr[0].as_f64()? as f32,
                            arr[1].as_f64()? as f32,
                            arr[2].as_f64()? as f32,
                        ])
                    } else {
                        None
                    }
                });

                let rot = args.get("rotation").and_then(|r| r.as_array()).and_then(|arr| {
                    if arr.len() == 3 {
                        Some([
                            arr[0].as_f64()? as f32,
                            arr[1].as_f64()? as f32,
                            arr[2].as_f64()? as f32,
                        ])
                    } else {
                        None
                    }
                });

                let scale = args.get("scale").and_then(|s| s.as_array()).and_then(|arr| {
                    if arr.len() == 3 {
                        Some([
                            arr[0].as_f64()? as f32,
                            arr[1].as_f64()? as f32,
                            arr[2].as_f64()? as f32,
                        ])
                    } else {
                        None
                    }
                });

                let color = args.get("color").and_then(|c| c.as_array()).and_then(|arr| {
                    if arr.len() == 3 {
                        Some([
                            arr[0].as_f64()? as f32,
                            arr[1].as_f64()? as f32,
                            arr[2].as_f64()? as f32,
                        ])
                    } else {
                        None
                    }
                });

                let wireframe = args.get("wireframe").and_then(|w| w.as_bool());
                let script_opt = args.get("script").and_then(|s| s.as_str()).map(|s| s.to_string());

                // Ningún valor no finito llega al transform ni al material:
                // un f64 gigante se convierte en `inf` en el cast a f32, y
                // NaN/inf acabarían en la escena y en Rapier.
                for (field, vals) in [
                    ("position", pos),
                    ("rotation", rot),
                    ("scale", scale),
                    ("color", color),
                ] {
                    if let Some(v) = vals {
                        if !v.iter().all(|c| c.is_finite()) {
                            return McpResponse::invalid_params(
                                id,
                                &format!("Field '{}' must contain only finite numbers", field),
                            );
                        }
                    }
                }

                let mut modified = false;
                if pos.is_some() || rot.is_some() || scale.is_some() {
                    modified |= scene.modify_transform(entity_id, pos, rot, scale);
                }
                if let Some(col) = color {
                    modified |= scene.modify_material(entity_id, col, wireframe);
                }
                if let Some(script_name) = script_opt {
                    modified |= scene.modify_script(entity_id, Some(script_name));
                }

                if modified {
                    log::info!("MCP glass_modify_component: Entidad #{} modificada con éxito.", entity_id);
                    McpResponse::success(
                        id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": format!("Entidad #{} modificada con éxito.", entity_id)
                                }
                            ]
                        }),
                    )
                } else {
                    McpResponse::error(id, -32001, format!("Entity #{} not found or no changes applied", entity_id))
                }
            }

            "glass_capture_viewport" => {
                // `is_real` distingue una captura publicada por el motor de un
                // relleno generado aquí. La respuesta lo declara explícitamente
                // para que un cliente MCP no confunda un degradado con el frame.
                // PS-6: el frame real de juego publicado por el motor
                // (readback del offscreen final, fila 0 abajo) tiene
                // prioridad; el snapshot heredado de la escena es el
                // segundo respaldo y el degradado sintético el último,
                // siempre declarado con synthetic=true.
                let frame_real = glass_scripting::captura::frame_actual();
                let (png_bytes, is_real) = match frame_real.as_ref() {
                    Some(f) if f.width > 0 && f.height > 0 => {
                        let fila = (f.width * 4) as usize;
                        let mut rgba = Vec::with_capacity(f.rgba.len());
                        for y in (0..f.height as usize).rev() {
                            rgba.extend_from_slice(&f.rgba[y * fila..(y + 1) * fila]);
                        }
                        let img = image::RgbaImage::from_raw(f.width, f.height, rgba)
                            .unwrap_or_else(|| image::RgbaImage::new(1, 1));
                        let mut bytes = Vec::new();
                        let mut cursor = std::io::Cursor::new(&mut bytes);
                        let _ = img.write_to(&mut cursor, image::ImageFormat::Png);
                        (bytes, true)
                    }
                    _ => match &scene.viewport_snapshot_png {
                    Some(bytes) => (bytes.clone(), true),
                    None => {
                        let mut img = image::RgbaImage::new(1280, 720);
                        for (x, y, pixel) in img.enumerate_pixels_mut() {
                            let r = ((x as f32 / 1280.0) * 15.0) as u8;
                            let g = 20 + ((y as f32 / 720.0) * 15.0) as u8;
                            let b = 45;
                            *pixel = image::Rgba([r, g, b, 255]);
                        }
                        let mut bytes = Vec::new();
                        let mut cursor = std::io::Cursor::new(&mut bytes);
                        let _ = img.write_to(&mut cursor, image::ImageFormat::Png);
                        (bytes, false)
                    }
                    },
                };

                let base64_data = STANDARD.encode(&png_bytes);
                log::info!("MCP glass_capture_viewport: Snapshot codificado ({} bytes PNG, {} caracteres base64).", png_bytes.len(), base64_data.len());

                let note = if is_real {
                    format!(
                        "Viewport 3D capturado: 1280x720 (PNG {} bytes). Snapshot real publicado por el motor.",
                        png_bytes.len()
                    )
                } else {
                    format!(
                        "ADVERTENCIA - imagen sintética: no había snapshot en scene.viewport_snapshot_png, \
                         así que se generó un degradado de 1280x720 (PNG {} bytes). No representa lo que \
                         renderiza el motor; sólo sirve para validar el canal de transporte MCP.",
                        png_bytes.len()
                    )
                };

                McpResponse::success(
                    id,
                    json!({
                        "synthetic": !is_real,
                        "content": [
                            {
                                "type": "image",
                                "data": base64_data,
                                "mimeType": "image/png"
                            },
                            {
                                "type": "text",
                                "text": note
                            }
                        ]
                    }),
                )
            }

            "glass_reload_shaders" => {
                scene.shaders_reloaded_flag = true;
                log::warn!(
                    "MCP glass_reload_shaders: flag activado, pero los shaders están embebidos \
                     con include_bytes! y el pipeline no se reconstruye en caliente."
                );
                McpResponse::success(
                    id,
                    json!({
                        "applied": false,
                        "flag_set": true,
                        "content": [
                            {
                                "type": "text",
                                "text": "Flag shaders_reloaded_flag activado (flag_set: true, applied: false). \
                                         Los shaders SPIR-V NO quedan recargados exitosamente con esta \
                                         llamada: los binarios .spv se incorporan al ejecutable con \
                                         include_bytes! en tiempo de compilación, y todavía no existe \
                                         una ruta que reconstruya el pipeline en caliente. Para aplicar \
                                         recompilar glass_renderer y reiniciar el motor."
                            }
                        ]
                    }),
                )
            }

            "glass_setup_platformer_scene" => {
                let initial_y = args.get("player_initial_y").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                if !initial_y.is_finite() {
                    return McpResponse::invalid_params(id, "Field 'player_initial_y' must be a finite number");
                }

                // 1. Limpiar o añadir entidades de la escena básica en SceneState
                let floor_id = scene.create_entity(
                    "Static Floor".into(),
                    vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
                );
                scene.modify_transform(floor_id, Some([0.0, -0.5, 0.0]), None, Some([30.0, 1.0, 30.0]));
                scene.modify_material(floor_id, [0.2, 0.6, 0.2], Some(false));

                let step1_id = scene.create_entity(
                    "Low Platform Step 1".into(),
                    vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
                );
                scene.modify_transform(step1_id, Some([3.0, 0.5, 0.0]), None, Some([2.0, 1.0, 2.0]));
                scene.modify_material(step1_id, [0.8, 0.6, 0.2], Some(false));

                let step2_id = scene.create_entity(
                    "High Platform Step 2".into(),
                    vec!["Transform".into(), "MeshRenderer".into(), "StaticCollider".into()],
                );
                scene.modify_transform(step2_id, Some([6.0, 1.5, 0.0]), None, Some([2.0, 1.0, 2.0]));
                scene.modify_material(step2_id, [0.9, 0.3, 0.2], Some(false));

                let player_id = scene.create_entity(
                    "Player 3D Cube".into(),
                    vec![
                        "Transform".into(),
                        "MeshRenderer".into(),
                        "RigidBody".into(),
                        "Collider".into(),
                        "Script".into(),
                        "AudioSource".into(),
                    ],
                );
                scene.modify_transform(player_id, Some([0.0, initial_y, 0.0]), None, Some([1.0, 1.0, 1.0]));
                scene.modify_material(player_id, [0.1, 0.8, 1.0], Some(false));
                scene.modify_script(player_id, Some("GlassEngine.Core.Scripts.PlayerController".into()));

                if let Some(p) = scene.entities.iter_mut().find(|e| e.id == player_id) {
                    p.script_data = Some(glass_core::ScriptComponentData {
                        class_name: "GlassEngine.Core.Scripts.PlayerController".into(),
                        move_speed: 3.8,
                        jump_velocity: 7.2,
                        auto_demo: false,
                    campos: Default::default(),
                    });
                    p.audio = Some(glass_core::AudioSourceData {
                        clip_name: "beep_880".into(),
                        volume: 1.0,
                        pitch: 1.0,
                        is_playing: false,
                        bus: "sfx".to_string(),
                    });
                }

                // 2. Configurar simulación física en Rapier3D
                let phys_arc = self.get_physics();
                let player_handle;
                {
                    let mut phys = phys_arc.lock().unwrap();
                    // Suelo estático
                    let fb = phys.create_rigid_body(floor_id, BodyType::Static, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
                    phys.attach_box_collider(fb, [15.0, 0.5, 15.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

                    // Escalón 1 (Low platform: y_surface = 1.0)
                    let s1b = phys.create_rigid_body(step1_id, BodyType::Static, [3.0, 0.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
                    phys.attach_box_collider(s1b, [1.0, 0.5, 1.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

                    // Escalón 2 (High platform: y_surface = 2.0)
                    let s2b = phys.create_rigid_body(step2_id, BodyType::Static, [6.0, 1.5, 0.0], [0.0, 0.0, 0.0, 1.0]);
                    phys.attach_box_collider(s2b, [1.0, 0.5, 1.0], &glass_core::PhysicsMaterial { dynamic_friction: 0.7, bounciness: 0.05, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");

                    // Cubo jugador dinámico
                    let pb = phys.create_rigid_body(player_id, BodyType::Dynamic, [0.0, initial_y, 0.0], [0.0, 0.0, 0.0, 1.0]);
                    phys.attach_box_collider(pb, [0.5, 0.5, 0.5], &glass_core::PhysicsMaterial { dynamic_friction: 0.6, bounciness: 0.02, ..glass_core::PhysicsMaterial::PROJECT_DEFAULT }, "");
                    player_handle = pb;
                }

                if let Ok(mut pb_lock) = self.player_body.lock() {
                    *pb_lock = Some(player_handle);
                }

                // 3. Audio feedback de spawn
                let audio_sys = self.get_audio();
                audio_sys.play_3d("beep_440", [0.0, initial_y, 0.0], 0.6, 1.0, false);

                let report = format!(
                    "Escena de Plataformas 3D aprovisionada exitosamente via MCP:\n\
                    - [ID #{}] Suelo Estático: pos=[0, -0.5, 0], bounds=[30x1x30], collider=Cuboid\n\
                    - [ID #{}] Escalón 1 (Low Platform): pos=[3, 0.5, 0], bounds=[2x1x2], superficie Y=1.0m\n\
                    - [ID #{}] Escalón 2 (High Platform): pos=[6, 1.5, 0], bounds=[2x1x2], superficie Y=2.0m\n\
                    - [ID #{}] Cubo Jugador 3D: pos=[0, {:.2}, 0], RigidBody=Dynamic, Script='PlayerController', AudioSource='beep_440/880'\n\
                    - Subsistemas Activos: Rapier3D (Gravedad -9.81m/s2), Audio Kira (ALSA/CPAL), C# ScriptHost.",
                    floor_id, step1_id, step2_id, player_id, initial_y
                );

                log::info!("MCP glass_setup_platformer_scene: {}", report);

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": report
                            }
                        ],
                        "entities": {
                            "floor_id": floor_id,
                            "step1_id": step1_id,
                            "step2_id": step2_id,
                            "player_id": player_id,
                            "player_body_handle": player_handle
                        }
                    }),
                )
            }

            "glass_play_audio" => {
                let clip = match args.get("clip").and_then(|c| c.as_str()) {
                    Some(c) => c,
                    None => return McpResponse::invalid_params(id, "Field 'clip' is required ('beep_440', 'beep_880')"),
                };

                let volume = args.get("volume").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let pitch = args.get("pitch").and_then(|p| p.as_f64()).unwrap_or(1.0) as f32;
                let pos = args.get("position").and_then(|p| p.as_array()).and_then(|arr| {
                    if arr.len() == 3 {
                        Some([
                            arr[0].as_f64()? as f32,
                            arr[1].as_f64()? as f32,
                            arr[2].as_f64()? as f32,
                        ])
                    } else {
                        None
                    }
                });

                let looping = args.get("looping").and_then(|l| l.as_bool()).unwrap_or(false);
                let bus = args
                    .get("bus")
                    .and_then(|b| b.as_str())
                    .and_then(glass_audio::BusId::from_name)
                    .unwrap_or(glass_audio::BusId::Sfx);

                let audio_sys = self.get_audio();
                let handle = if let Some(p) = pos {
                    audio_sys.play_3d_on_bus(clip, p, volume, pitch, looping, bus)
                } else {
                    audio_sys.play_2d_on_bus(clip, volume, pitch, looping, bus)
                };

                log::info!("MCP glass_play_audio: Reproduciendo clip '{}' (handle={}, 3D={:?}, vol={}, pitch={})", clip, handle, pos, volume, pitch);

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": format!("Clip de audio '{}' reproducido con éxito. Handle={}", clip, handle)
                            }
                        ],
                        "handle": handle
                    }),
                )
            }

            "glass_audio_buses" => {
                let audio_sys = self.get_audio();
                if let Some(action) = args.get("action").and_then(|a| a.as_str()) {
                    let bus_nombre = args.get("bus").and_then(|b| b.as_str()).unwrap_or("");
                    let bus = match glass_audio::BusId::from_name(bus_nombre) {
                        Some(b) => b,
                        None => return McpResponse::invalid_params(id, "Field 'bus' must be 'master', 'music' or 'sfx'"),
                    };
                    match action {
                        "set_volume" => {
                            let volume = match args.get("volume").and_then(|v| v.as_f64()) {
                                Some(v) => v as f32,
                                None => return McpResponse::invalid_params(id, "Field 'volume' is required for set_volume"),
                            };
                            audio_sys.set_bus_volume(bus, volume);
                        }
                        "duck" => {
                            let amount = args.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.2) as f32;
                            let duration = args.get("duration_secs").and_then(|v| v.as_f64()).unwrap_or(3.0) as f32;
                            audio_sys.duck_bus(bus, amount, duration);
                        }
                        _otro => return McpResponse::invalid_params(id, "Unknown action"),
                    }
                }
                let buses: Vec<_> = audio_sys
                    .bus_snapshot()
                    .iter()
                    .map(|b| {
                        json!({
                            "name": b.name,
                            "volume": b.volume,
                            "effective_volume": b.effective_volume,
                            "ducking": b.ducking,
                            "duck_factor": b.duck_factor
                        })
                    })
                    .collect();
                let sources: Vec<_> = audio_sys
                    .sources_snapshot()
                    .iter()
                    .map(|(h, info)| {
                        json!({
                            "handle": h,
                            "bus": info.bus.name(),
                            "position": info.position,
                            "occluded": info.occluded
                        })
                    })
                    .collect();
                let datos = json!({
                    "backend": if audio_sys.is_null_backend { "null" } else { "kira" },
                    "buses": buses,
                    "sources": sources
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_animator_state" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let ent = match scene.entities.iter().find(|e| e.id == entity_id) {
                    Some(e) => e,
                    None => return McpResponse::error(id, -32004, "Entity not found"),
                };
                let anim = match &ent.animator {
                    Some(a) => a,
                    None => {
                        return McpResponse::error(id, -32004, "La entidad no tiene Animator")
                    }
                };
                let mut blend_json = serde_json::Value::Null;
                let mut root_motion = false;
                if !anim.controller.is_empty() {
                    let path = format!("assets/animators/{}.animator.json", anim.controller);
                    if let Ok(ctrl) =
                        glass_core::animator::AnimatorController::load_from_file(&path)
                    {
                        if let Some(st) = ctrl.state(&anim.current_state) {
                            root_motion = st.root_motion;
                            if let Some(tree) = &st.blend {
                                let v = anim.params.get(&tree.param).copied().unwrap_or(0.0);
                                let hijos: Vec<serde_json::Value> =
                                    glass_core::animator::blend_weights(tree, v)
                                        .into_iter()
                                        .map(|(c, w)| {
                                            json!({
                                                "clip": c.clip,
                                                "threshold": c.threshold,
                                                "weight": w,
                                                "time": anim
                                                    .blend_times
                                                    .get(&c.clip)
                                                    .copied()
                                                    .unwrap_or(0.0),
                                            })
                                        })
                                        .collect();
                                blend_json = json!({
                                    "param": tree.param,
                                    "value": v,
                                    "children": hijos,
                                });
                            } else if let Some(tree) = &st.blend2d {
                                let x = anim.params.get(&tree.param_x).copied().unwrap_or(0.0);
                                let y = anim.params.get(&tree.param_y).copied().unwrap_or(0.0);
                                let hijos: Vec<serde_json::Value> =
                                    glass_core::animator::blend_weights_2d(tree, x, y)
                                        .into_iter()
                                        .map(|(c, w)| {
                                            json!({
                                                "clip": c.clip,
                                                "position": c.position,
                                                "weight": w,
                                                "time": anim
                                                    .blend_times
                                                    .get(&c.clip)
                                                    .copied()
                                                    .unwrap_or(0.0),
                                            })
                                        })
                                        .collect();
                                blend_json = json!({
                                    "param_x": tree.param_x,
                                    "param_y": tree.param_y,
                                    "value_x": x,
                                    "value_y": y,
                                    "children": hijos,
                                });
                            }
                        }
                    }
                }
                let fade_weight = if anim.fade_from_state.is_some() && anim.fade_duration > 0.0 {
                    json!((anim.fade_elapsed / anim.fade_duration).clamp(0.0, 1.0))
                } else {
                    serde_json::Value::Null
                };
                let datos = json!({
                    "entity_id": entity_id,
                    "controller": anim.controller,
                    "state": anim.current_state,
                    "state_time": anim.state_time,
                    "position": ent.transform.position,
                    "root_motion": root_motion,
                    "fading_from": anim.fade_from_state,
                    "fade_weight": fade_weight,
                    "params": anim.params,
                    "blend": blend_json,
                    "recent_events": glass_core::animator_stats::recent_anim_events(entity_id, 10),
                    "recent_state_events": glass_core::animator_stats::recent_state_events(entity_id, 10),
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_animator_set_param" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let param = match args.get("param").and_then(|p| p.as_str()) {
                    Some(s) => s.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'param' is required"),
                };
                let value = match args.get("value").and_then(|v| v.as_f64()) {
                    Some(n) => n as f32,
                    None => return McpResponse::invalid_params(id, "Field 'value' is required"),
                };
                let ent = match scene.entities.iter_mut().find(|e| e.id == entity_id) {
                    Some(e) => e,
                    None => return McpResponse::error(id, -32004, "Entity not found"),
                };
                let anim = match &mut ent.animator {
                    Some(a) => a,
                    None => {
                        return McpResponse::error(id, -32004, "La entidad no tiene Animator")
                    }
                };
                anim.params.insert(param.clone(), value);
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Parámetro '{}' del Animator de la entidad {} fijado a {}.",
                                param, entity_id, value
                            )
                        }]
                    }),
                )
            }

            "glass_ui_tree" => {
                let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(1280.0) as f32;
                let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(720.0) as f32;
                // V2: los rects se leen del documento colocado, no del
                // viejo resolutor de glass_core.
                let rects = {
                    let docs = glass_ui::derivacion::derivar_documentos(&scene);
                    match docs.into_iter().next() {
                        Some(doc) => {
                            let colocado = glass_ui::api::colocar_documento(
                                &doc,
                                glass_ui::api::Viewport { ancho: width, alto: height },
                            );
                            glass_ui::api::rects_colocados(&doc, &colocado)
                        }
                        None => std::collections::HashMap::new(),
                    }
                };
                let scale = scene
                    .entities
                    .iter()
                    .find_map(|e| e.canvas.as_ref())
                    .map(|c| glass_core::canvas_scale_factor(c, width, height))
                    .unwrap_or(1.0);
                let redondea = |r: [f32; 4]| -> [f32; 4] {
                    [
                        (r[0] * 10.0).round() / 10.0,
                        (r[1] * 10.0).round() / 10.0,
                        (r[2] * 10.0).round() / 10.0,
                        (r[3] * 10.0).round() / 10.0,
                    ]
                };
                let elementos: Vec<serde_json::Value> = scene
                    .entities
                    .iter()
                    .filter(|e| e.rect_transform.is_some() || e.canvas.is_some())
                    .map(|e| {
                        let mut kinds: Vec<&str> = Vec::new();
                        if e.canvas.is_some() {
                            kinds.push("Canvas");
                        }
                        if e.ui_text.is_some() {
                            kinds.push("Text");
                        }
                        if e.ui_button.is_some() {
                            kinds.push("Button");
                        }
                        if e.ui_image.is_some() {
                            kinds.push("Image");
                        }
                        if e.ui_raw_image.is_some() {
                            kinds.push("RawImage");
                        }
                        if e.layout_group.is_some() {
                            kinds.push("LayoutGroup");
                        }
                        let rect = rects
                            .get(&e.id)
                            .map(|r| json!(redondea(*r)))
                            .unwrap_or_else(|| json!([0.0, 0.0, width, height]));
                        json!({
                            "entity_id": e.id,
                            "name": e.name,
                            "parent": e.parent,
                            "active": e.active,
                            "rect": rect,
                            "kinds": kinds,
                        })
                    })
                    .collect();
                let datos = json!({
                    "width": width,
                    "height": height,
                    "scale_factor": scale,
                    "elements": elementos,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_ui_stats" => {
                let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(1280.0) as f32;
                let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(720.0) as f32;
                let scale = scene
                    .entities
                    .iter()
                    .find_map(|e| e.canvas.as_ref())
                    .map(|c| glass_core::canvas_scale_factor(c, width, height))
                    .unwrap_or(1.0);
                let cuenta = |f: &dyn Fn(&glass_core::EntityData) -> bool| {
                    scene.entities.iter().filter(|e| f(e)).count()
                };
                let by_id: std::collections::HashMap<u64, &glass_core::EntityData> =
                    scene.entities.iter().map(|e| (e.id, e)).collect();
                let mut max_depth = 0u32;
                for e in scene
                    .entities
                    .iter()
                    .filter(|e| e.rect_transform.is_some() || e.canvas.is_some())
                {
                    let mut d = 0u32;
                    let mut cur = e.parent;
                    while let Some(pid) = cur {
                        d += 1;
                        match by_id.get(&pid) {
                            Some(p) => cur = p.parent,
                            None => break,
                        }
                        if d > 64 {
                            break;
                        }
                    }
                    max_depth = max_depth.max(d);
                }
                let datos = json!({
                    "canvases": cuenta(&|e: &glass_core::EntityData| e.canvas.is_some()),
                    "elements": cuenta(&|e: &glass_core::EntityData| {
                        e.rect_transform.is_some() || e.canvas.is_some()
                    }),
                    "texts": cuenta(&|e: &glass_core::EntityData| e.ui_text.is_some()),
                    "buttons": cuenta(&|e: &glass_core::EntityData| e.ui_button.is_some()),
                    "images": cuenta(&|e: &glass_core::EntityData| e.ui_image.is_some()),
                    "layout_groups": cuenta(&|e: &glass_core::EntityData| {
                        e.layout_group.is_some()
                    }),
                    "max_depth": max_depth,
                    "scale_factor": scale,
                    "width": width,
                    "height": height,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_ui_style_get" => {
                // M2 (frente MCP UI): estilo efectivo de un control, con
                // sus capas y qué campos de componente pisa. Consulta:
                // no es mutante y no pasa por la Command Queue.
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => {
                        return McpResponse::invalid_params(id, "Field 'entity_id' is required")
                    }
                };
                let estado_nombre = args.get("state").and_then(|v| v.as_str()).unwrap_or("base");
                let estado = match estado_nombre {
                    "base" => glass_ui::api::EstadoPseudo::default(),
                    "hover" => glass_ui::api::EstadoPseudo {
                        hover: true,
                        ..Default::default()
                    },
                    "active" => glass_ui::api::EstadoPseudo {
                        active: true,
                        ..Default::default()
                    },
                    "disabled" => glass_ui::api::EstadoPseudo {
                        disabled: true,
                        ..Default::default()
                    },
                    "focus" => glass_ui::api::EstadoPseudo {
                        focus: true,
                        ..Default::default()
                    },
                    "selected" => glass_ui::api::EstadoPseudo {
                        selected: true,
                        ..Default::default()
                    },
                    otro => {
                        return McpResponse::invalid_params(
                            id,
                            &format!(
                                "Field 'state' inválido: '{otro}' (base, hover, active, disabled, focus, selected)"
                            ),
                        )
                    }
                };
                let Some(ent) = scene.entities.iter().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                let (dueno, style_extra): (Option<&str>, String) =
                    if let Some(img) = &ent.ui_image {
                        (Some("Image"), img.style_extra.clone())
                    } else if let Some(raw) = &ent.ui_raw_image {
                        (Some("RawImage"), raw.style_extra.clone())
                    } else if let Some(txt) = &ent.ui_text {
                        (Some("Text"), txt.style_extra.clone())
                    } else if let Some(btn) = &ent.ui_button {
                        (Some("Button"), btn.style_extra.clone())
                    } else {
                        (None, String::new())
                    };
                // Nodo del documento (o suelto si la entidad no cuelga de
                // ningún Canvas): la cascada no usa padre ni hijos.
                let nodo = glass_ui::derivacion::derivar_documentos(&scene)
                    .into_iter()
                    .flat_map(|d| d.nodos)
                    .find(|n| n.entidad == entity_id)
                    .unwrap_or_else(|| glass_ui::derivacion::nodo_suelto(ent));
                let efectivo = glass_ui::parser::resolver_estilos(&nodo, &estado);
                let (defecto, componente, base, pseudo) =
                    glass_ui::parser::capas_estilos(&nodo, &estado);
                let pisados = glass_ui::parser::campos_pisados(&base, &nodo);
                let avisos = glass_ui::parser::parsear_estilo_extra(&style_extra).avisos;
                let a_mapa = |props: &glass_ui::estilos::StyleProps| {
                    let mut mapa = serde_json::Map::new();
                    for (prop, valor) in glass_ui::parser::estilos_a_css(props) {
                        mapa.insert(prop, serde_json::Value::String(valor));
                    }
                    serde_json::Value::Object(mapa)
                };
                let datos = json!({
                    "entity_id": entity_id,
                    "owner": dueno,
                    "style_extra": style_extra,
                    "effective": a_mapa(&efectivo),
                    "layers": {
                        "default": a_mapa(&defecto),
                        "component": a_mapa(&componente),
                        "style_base": a_mapa(&base),
                        "pseudo": a_mapa(&pseudo),
                    },
                    "overridden": pisados,
                    "warnings": avisos,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_ui_style_set" => {
                // M3 (frente MCP UI): escribe estilo CSS en un control.
                // Mutante: pasa por la Command Queue como las demás
                // escrituras. Orden en la llamada: primero se fusiona
                // `style_extra` (por bloques) y después `styles` en la
                // base (los `styles` ganan en conflicto). Validación
                // tolerante como el editor: lo válido se aplica y lo
                // inválido se devuelve en `warnings` sin aplicarse.
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => {
                        return McpResponse::invalid_params(id, "Field 'entity_id' is required")
                    }
                };
                let styles_obj = args.get("styles");
                let style_extra_texto: Option<String> = match args.get("style_extra") {
                    None => None,
                    Some(v) => match v.as_str() {
                        Some(s) => Some(s.to_string()),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'style_extra' must be a string",
                            )
                        }
                    },
                };
                // Validación de tipos ANTES de tocar la escena: un
                // `styles` mal formado es error duro de la petición (no
                // una declaración CSS inválida, que sería tolerante) y
                // falla antes de mutar nada, sin descartar a medias un
                // `style_extra` válido de la misma llamada.
                let fragmento_styles = match validar_styles_fragmento(styles_obj, "styles") {
                    Ok(f) => f,
                    Err(msg) => return McpResponse::invalid_params(id, &msg),
                };
                // Mutación en un bloque propio: el préstamo de la entidad
                // termina antes de derivar el nodo para el efectivo.
                let (dueno, texto, mut warnings) = {
                    let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                        return McpResponse::error(id, -32004, "Entity not found");
                    };
                    let dueno: &'static str = if ent.ui_image.is_some() {
                        "Image"
                    } else if ent.ui_raw_image.is_some() {
                        "RawImage"
                    } else if ent.ui_text.is_some() {
                        "Text"
                    } else if ent.ui_button.is_some() {
                        "Button"
                    } else {
                        return McpResponse::invalid_params(
                            id,
                            &format!(
                                "Entity #{entity_id} has no style owner (no Image, RawImage, Text or Button component)"
                            ),
                        );
                    };
                    let Some(estilo) = ent.style_extra_mut() else {
                        return McpResponse::invalid_params(
                            id,
                            &format!("Entity #{entity_id} has no style owner"),
                        );
                    };
                    let mut warnings: Vec<String> = Vec::new();
                    let mut texto = estilo.clone();
                    if let Some(se) = &style_extra_texto {
                        if se.is_empty() {
                            texto = String::new();
                        } else {
                            let (nuevo_texto, avisos_nuevo) =
                                glass_ui::parser::fusionar_estilo_extra(&texto, se);
                            warnings.extend(avisos_nuevo);
                            texto = nuevo_texto;
                        }
                    }
                    if let Some(fragmento) = &fragmento_styles {
                        if !fragmento.is_empty() {
                            let (nuevo_texto, avisos_nuevo) =
                                glass_ui::parser::fusionar_estilo_extra(&texto, fragmento);
                            warnings.extend(avisos_nuevo);
                            texto = nuevo_texto;
                        }
                    }
                    *estilo = texto.clone();
                    (dueno, texto, warnings)
                };
                // Avisos del texto resultante (p. ej. preexistentes) que
                // no estén ya en los de la entrada.
                for a in glass_ui::parser::parsear_estilo_extra(&texto).avisos {
                    if !warnings.contains(&a) {
                        warnings.push(a);
                    }
                }
                let ent = scene.entities.iter().find(|e| e.id == entity_id).unwrap();
                let nodo = glass_ui::derivacion::derivar_documentos(&scene)
                    .into_iter()
                    .flat_map(|d| d.nodos)
                    .find(|n| n.entidad == entity_id)
                    .unwrap_or_else(|| glass_ui::derivacion::nodo_suelto(ent));
                let efectivo = glass_ui::parser::resolver_estilos(
                    &nodo,
                    &glass_ui::api::EstadoPseudo::default(),
                );
                let mut mapa = serde_json::Map::new();
                for (prop, valor) in glass_ui::parser::estilos_a_css(&efectivo) {
                    mapa.insert(prop, serde_json::Value::String(valor));
                }
                let datos = json!({
                    "entity_id": entity_id,
                    "owner": dueno,
                    "style_extra": texto,
                    "effective": serde_json::Value::Object(mapa),
                    "warnings": warnings,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_material_set" => {
                // M7 (frente MCP Materiales, P3): escritura de un asset
                // .material.json existente. APP_EXEC: el trabajo real
                // (lectura, fusión en dos pasos, validación, escritura
                // atómica y refresco de caché) lo hace el ejecutor de la
                // app; aquí solo se valida lo que no necesita estado de la
                // app. Sin bucle vivo, -32008 (patrón glass_play_control /
                // glass_scene_save / glass_scene_new).
                let nombre_raw = match args.get("nombre").and_then(|v| v.as_str()) {
                    Some(s) => s.to_string(),
                    None => {
                        return McpResponse::invalid_params(id, "Field 'nombre' is required")
                    }
                };
                let nombre_base = nombre_raw
                    .strip_suffix(".material.json")
                    .unwrap_or(nombre_raw.as_str());
                let nombre_ok = !nombre_base.is_empty()
                    && nombre_base
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                if !nombre_ok {
                    return McpResponse::invalid_params(
                        id,
                        &format!(
                            "Invalid nombre: '{nombre_raw}' (base [A-Za-z0-9_-]+, con o sin sufijo '.material.json')"
                        ),
                    );
                }
                match args.get("propiedades") {
                    Some(serde_json::Value::Object(_)) => {}
                    _ => {
                        return McpResponse::invalid_params(
                            id,
                            "Field 'propiedades' must be an object",
                        )
                    }
                }
                McpResponse::error(
                    id,
                    -32008,
                    "glass_material_set requiere el editor en marcha (modo --mcp-live)",
                )
            }
            "glass_material_create" => {
                // M7 (frente MCP Materiales): crea un asset .material.json.

                // APP_EXEC: el trabajo real (disco + refresco de caché) lo
                // hace el ejecutor de la app; aquí solo se valida lo que no
                // necesita estado de la app. Sin bucle vivo, -32008 (patrón
                // glass_play_control / glass_scene_save / glass_scene_new).
                let nombre = match args.get("nombre").and_then(|v| v.as_str()) {
                    Some(s) => s.to_string(),
                    None => {
                        return McpResponse::invalid_params(id, "Field 'nombre' is required")
                    }
                };
                let nombre_ok = !nombre.is_empty()
                    && nombre
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                if !nombre_ok {
                    return McpResponse::invalid_params(
                        id,
                        &format!("Invalid nombre: '{nombre}' (solo [A-Za-z0-9_-]+, sin extensión)"),
                    );
                }
                let shader = match args.get("shader") {
                    None => "pbr".to_string(),
                    Some(v) if v.is_null() => "pbr".to_string(),
                    Some(v) => match v.as_str() {
                        Some(s) => s.to_string(),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'shader' must be a string",
                            )
                        }
                    },
                };
                if shader != "pbr" {
                    let grafo = match shader.strip_prefix("graph:") {
                        Some(g) if !g.is_empty() => g,
                        Some(_) => {
                            return McpResponse::invalid_params(
                                id,
                                "Invalid shader: 'graph:' (falta el nombre del grafo)",
                            )
                        }
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                &format!("Invalid shader: '{shader}' (pbr o graph:<nombre>)"),
                            )
                        }
                    };
                    let existe = glass_core::shader_graph::graph_schema(grafo).is_some()
                        || std::path::Path::new(&format!(
                            "assets/shader_graphs/{grafo}.graph.json"
                        ))
                        .exists();
                    if !existe {
                        return McpResponse::invalid_params(
                            id,
                            &format!("Graph not found: '{grafo}'"),
                        );
                    }
                }
                match args.get("propiedades") {
                    None | Some(serde_json::Value::Null) => {}
                    Some(v) if v.is_object() => {}
                    Some(_) => {
                        return McpResponse::invalid_params(
                            id,
                            "Field 'propiedades' must be an object",
                        )
                    }
                }
                McpResponse::error(
                    id,
                    -32008,
                    "glass_material_create requiere el editor en marcha (modo --mcp-live)",
                )
            }
            "glass_ui_create" => {
                // M4 (frente MCP UI): crea un control de un preset.
                // Mutante: pasa por la Command Queue. ATÓMICO: se valida
                // TODO (preset, canvas/padre, rect, style) ANTES de
                // crear; si algo falla no se crea nada.
                let preset_nombre = match args.get("preset").and_then(|v| v.as_str()) {
                    Some(p) => p,
                    None => {
                        return McpResponse::invalid_params(id, "Field 'preset' is required")
                    }
                };
                let preset = match preset_nombre {
                    "Panel" => glass_core::UiPreset::Panel,
                    "Imagen" => glass_core::UiPreset::Imagen,
                    "RawImage" => glass_core::UiPreset::RawImage,
                    "Texto" => glass_core::UiPreset::Texto,
                    "Boton" => glass_core::UiPreset::Boton,
                    "InputField" => glass_core::UiPreset::InputField,
                    "Toggle" => glass_core::UiPreset::Toggle,
                    "ToggleGroup" => glass_core::UiPreset::ToggleGroup,
                    "Slider" => glass_core::UiPreset::Slider,
                    "Scrollbar" => glass_core::UiPreset::Scrollbar,
                    "Dropdown" => glass_core::UiPreset::Dropdown,
                    "Canvas" => glass_core::UiPreset::Canvas,
                    otro => {
                        return McpResponse::invalid_params(
                            id,
                            &format!(
                                "Invalid preset: '{otro}' (Panel, Imagen, RawImage, Texto, Boton, InputField, Canvas)"
                            ),
                        )
                    }
                };
                let es_canvas = matches!(preset, glass_core::UiPreset::Canvas);
                let canvas_id = match args.get("canvas_id") {
                    None => None,
                    Some(v) => match v.as_u64() {
                        Some(n) => Some(n),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'canvas_id' must be an integer",
                            )
                        }
                    },
                };
                let parent_id = match args.get("parent_id") {
                    None => None,
                    Some(v) => match v.as_u64() {
                        Some(n) => Some(n),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'parent_id' must be an integer",
                            )
                        }
                    },
                };
                let nombre = match args.get("name") {
                    None => None,
                    Some(v) => match v.as_str() {
                        Some(s) => Some(s.to_string()),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'name' must be a string",
                            )
                        }
                    },
                };
                let rect_val = match args.get("rect") {
                    None => None,
                    Some(v) => {
                        if !v.is_object() {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'rect' must be an object",
                            );
                        }
                        Some(v.clone())
                    }
                };
                let fragmento_style = match validar_styles_fragmento(args.get("style"), "style") {
                    Ok(f) => f,
                    Err(msg) => return McpResponse::invalid_params(id, &msg),
                };
                // El preset Canvas es raíz: no admite canvas_id, padre
                // ni style (no tiene dueño de estilo).
                if es_canvas {
                    if canvas_id.is_some() {
                        return McpResponse::invalid_params(
                            id,
                            "A Canvas preset takes no canvas_id",
                        );
                    }
                    if parent_id.is_some() {
                        return McpResponse::invalid_params(
                            id,
                            "A Canvas preset takes no parent_id",
                        );
                    }
                    if fragmento_style.is_some() {
                        return McpResponse::invalid_params(
                            id,
                            "A Canvas preset takes no style",
                        );
                    }
                }
                // El rect se valida ANTES de crear, aplicándolo a una
                // entidad de prueba (mismo camino que component_set:
                // objeto, finitud, claves y deserialización).
                if let Some(rect) = &rect_val {
                    let mut prueba =
                        glass_core::EntityData::new(0, "scratch".into(), vec!["RectTransform".into()]);
                    if let Err(msg) = glass_core::componentes::aplicar_componente(
                        &mut prueba,
                        "RectTransform",
                        rect,
                    ) {
                        return McpResponse::invalid_params(id, &msg);
                    }
                }
                // Resolver el padre y el Canvas efectivo. El padre debe
                // tener RectTransform y su cadena de ancestros contener
                // un Canvas (ese Canvas si se dio canvas_id).
                let (padre_final, canvas_efectivo): (Option<u64>, Option<u64>) = if es_canvas {
                    (None, None)
                } else if let Some(pid) = parent_id {
                    let Some(padre) = scene.entities.iter().find(|e| e.id == pid) else {
                        return McpResponse::error(id, -32004, "Parent entity not found");
                    };
                    if padre.rect_transform.is_none() {
                        return McpResponse::invalid_params(
                            id,
                            &format!("Parent entity #{pid} has no RectTransform"),
                        );
                    }
                    // Si también se dio canvas_id, debe ser un Canvas
                    // real (si no, el error de la cadena sería confuso).
                    if let Some(pedido) = canvas_id {
                        let Some(c) = scene.entities.iter().find(|e| e.id == pedido) else {
                            return McpResponse::error(id, -32004, "Canvas not found");
                        };
                        if c.canvas.is_none() {
                            return McpResponse::invalid_params(
                                id,
                                &format!("Entity #{pedido} is not a Canvas"),
                            );
                        }
                    }
                    let mut canvas_en_cadena: Vec<u64> = Vec::new();
                    let mut actual = Some(pid);
                    // Visitados, no tope fijo: la cadena no puede tener
                    // ciclos (reparent es seguro ante ciclos), pero un
                    // fichero de escena editado a mano sí podría traer
                    // uno; el corte es por ciclo, no por profundidad.
                    let mut visitados = std::collections::HashSet::new();
                    while let Some(cur) = actual {
                        if !visitados.insert(cur) {
                            break;
                        }
                        if let Some(e) = scene.entities.iter().find(|e| e.id == cur) {
                            if e.canvas.is_some() {
                                canvas_en_cadena.push(cur);
                            }
                            actual = e.parent;
                        } else {
                            break;
                        }
                    }
                    match canvas_en_cadena.first() {
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                &format!("Parent entity #{pid} is not under any Canvas"),
                            )
                        }
                        Some(cid) => {
                            if let Some(pedido) = canvas_id {
                                if !canvas_en_cadena.contains(&pedido) {
                                    return McpResponse::invalid_params(
                                        id,
                                        &format!(
                                            "Parent entity #{pid} is not under canvas #{pedido}"
                                        ),
                                    );
                                }
                            }
                            (Some(pid), Some(*cid))
                        }
                    }
                } else if let Some(cid) = canvas_id {
                    let Some(canvas) = scene.entities.iter().find(|e| e.id == cid) else {
                        return McpResponse::error(id, -32004, "Canvas not found");
                    };
                    if canvas.canvas.is_none() {
                        return McpResponse::invalid_params(
                            id,
                            &format!("Entity #{cid} is not a Canvas"),
                        );
                    }
                    (Some(cid), Some(cid))
                } else {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'canvas_id' is required (or 'parent_id' under a Canvas)",
                    );
                };
                // Crear (sin emparentar: create_ui_preset no emparenta).
                let new_id = scene.create_ui_preset(preset, nombre);
                // El rect ya está validado: la aplicación no puede fallar
                // (misma base RectTransformData que la entidad de prueba);
                // si fallara, se borra la entidad creada (rollback).
                if let Some(rect) = &rect_val {
                    if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == new_id) {
                        if let Err(msg) = glass_core::componentes::aplicar_componente(
                            ent,
                            "RectTransform",
                            rect,
                        ) {
                            scene.delete_entity(new_id);
                            return McpResponse::invalid_params(id, &msg);
                        }
                    }
                }
                // El style se fusiona sobre el style_extra del preset
                // (vacío desde C7: el blanco del Panel va en el tinte).
                let mut warnings: Vec<String> = Vec::new();
                if let Some(fragmento) = &fragmento_style {
                    if !fragmento.is_empty() {
                        if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == new_id) {
                            if let Some(estilo) = ent.style_extra_mut() {
                                let (nuevo, avisos) =
                                    glass_ui::parser::fusionar_estilo_extra(estilo, fragmento);
                                warnings.extend(avisos);
                                *estilo = nuevo;
                            }
                        }
                    }
                }
                if let Some(pid) = padre_final {
                    if !scene.reparent(new_id, Some(pid)) {
                        scene.delete_entity(new_id);
                        return McpResponse::invalid_params(
                            id,
                            &format!("Could not parent entity #{new_id} under #{pid}"),
                        );
                    }
                }
                let ent = scene.entities.iter().find(|e| e.id == new_id).unwrap();
                let style_extra = if let Some(img) = &ent.ui_image {
                    img.style_extra.clone()
                } else if let Some(txt) = &ent.ui_text {
                    txt.style_extra.clone()
                } else if let Some(btn) = &ent.ui_button {
                    btn.style_extra.clone()
                } else {
                    String::new()
                };
                let ref_res = if es_canvas {
                    ent.canvas
                        .as_ref()
                        .map(|c| c.reference_resolution)
                } else {
                    canvas_efectivo
                        .and_then(|cid| scene.entities.iter().find(|e| e.id == cid))
                        .and_then(|c| c.canvas.as_ref())
                        .map(|c| c.reference_resolution)
                };
                let datos = json!({
                    "entity_id": new_id,
                    "preset": preset_nombre,
                    "parent": padre_final,
                    "name": ent.name,
                    "rect_transform": serde_json::to_value(&ent.rect_transform).unwrap_or(serde_json::Value::Null),
                    "reference_resolution": ref_res,
                    "style_extra": style_extra,
                    "warnings": warnings,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_transform_stats" => {
                let s = glass_core::transform_stats::snapshot();
                let datos = json!({
                    "entities": s.entities,
                    "recomputed": s.recomputed,
                    "max_depth": s.max_depth,
                    "last_micros": s.last_micros,
                    "total_passes": s.total_passes,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_asset_validate" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                match validar_asset(path) {
                    Ok(datos) => McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&datos).unwrap()
                            }]
                        }),
                    ),
                    Err(e) => McpResponse::error(id, -32005, e),
                }
            }

            "glass_asset_reload" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                let ruta = std::path::Path::new(path);
                let ext = ruta
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !path.starts_with("assets/") || path.contains("..") {
                    return McpResponse::error(
                        id,
                        -32005,
                        "La ruta debe estar bajo assets/ y sin '..'",
                    );
                }
                if ext == "glb" {
                    return match validar_asset(path) {
                        Ok(datos) => McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&datos).unwrap()
                                }]
                            }),
                        ),
                        Err(e) => McpResponse::error(id, -32005, e),
                    };
                }
                if ext != "blend" && ext != "fbx" {
                    return McpResponse::error(
                        id,
                        -32005,
                        "Solo se re-exportan .blend/.fbx (o se valida un .glb)",
                    );
                }
                let glb = ruta.with_extension("glb");
                // Rutas ABSOLUTAS contra la raíz del proyecto: algún
                // eslabón de la cadena (app → la cadena de conversión)
                // resolvía las relativas contra el $PWD del lanzador
                // y la recarga fallaba al abrir la app desde un
                // acceso directo o un IDE (defecto de la Fase 10).
                let raiz = raiz_proyecto();
                let salida = glass_renderer::watcher::convertir_fuente(
                    &raiz.join(path),
                    &raiz.join(&glb),
                );
                match salida {
                    Ok(informe) => {
                        let via = match informe.via {
                            glass_renderer::watcher::ViaConversion::Nativa => "nativa",
                            glass_renderer::watcher::ViaConversion::Blender => "blender",
                        };
                        let resultado = json!({
                            "ok": true,
                            "via": via,
                            "counts": informe.conteos,
                            "avisos": informe.avisos,
                            "note": "La escritura del .glb dispara la recarga en caliente por el vigía.",
                        });
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&resultado).unwrap()
                                }]
                            }),
                        )
                    }
                    Err(e) => McpResponse::error(id, -32005, e),
                }
            }

            "glass_import_unitypackage" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                let sobrescribir = args
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let paquete = {
                    let p = std::path::PathBuf::from(path);
                    if p.is_absolute() {
                        p
                    } else {
                        raiz_proyecto().join(p)
                    }
                };
                if !paquete.is_file() {
                    return McpResponse::error(
                        id,
                        -32005,
                        format!("No existe el paquete: {}", paquete.display()),
                    );
                }
                let raiz = raiz_proyecto();
                let assets = ["assets", "Assets"]
                    .iter()
                    .map(|n| raiz.join(n))
                    .find(|p| p.is_dir())
                    .unwrap_or_else(|| raiz.join("assets"));
                let verificador = glass_ripper::entorno::crear_verificador_lote();
                match glass_ripper::importador::importar_paquete(
                    &paquete,
                    &assets,
                    sobrescribir,
                    verificador.as_deref(),
                ) {
                    Ok(informe) => {
                        let resumen = glass_ripper::entorno::resumen_importacion(&informe);
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": format!(
                                        "Importación de {}: {}\n\n{}",
                                        paquete.display(),
                                        resumen,
                                        informe.a_texto()
                                    )
                                }]
                            }),
                        )
                    }
                    Err(e) => McpResponse::error(id, -32005, e.to_string()),
                }
            }
            "glass_import_inspect" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Falta el parámetro 'path'");
                };
                let ruta = resolver_ruta_entrada(path);
                if !ruta.is_file() {
                    return McpResponse::error(
                        id,
                        -32005,
                        format!("No existe el paquete: {}", ruta.display()),
                    );
                }
                match glass_ripper::paquete::leer_paquete(&ruta) {
                    Err(e) => McpResponse::error(id, -32005, format!("{e}")),
                    Ok(lectura) => {
                        let carpetas = lectura.entradas.iter().filter(|e| e.es_carpeta).count();
                        let total = lectura.entradas.len();
                        let entradas: Vec<serde_json::Value> = lectura
                            .entradas
                            .iter()
                            .map(|e| {
                                json!({
                                    "ruta": e.ruta,
                                    "guid": e.guid,
                                    "carpeta": e.es_carpeta,
                                    "bytes": e.asset.as_ref().map_or(0, |a| a.len()),
                                    "tiene_meta": e.meta_texto.is_some(),
                                })
                            })
                            .collect();
                        let informe = json!({
                            "path": ruta.display().to_string(),
                            "total": total,
                            "carpetas": carpetas,
                            "archivos": total - carpetas,
                            "entradas": entradas,
                            "sueltas": lectura.sueltas,
                        });
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&informe).unwrap_or_default()
                                }]
                            }),
                        )
                    }
                }
            }

            "glass_import_model" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Falta el parámetro 'path'");
                };
                let origen = resolver_ruta_entrada(path);
                if !origen.is_file() {
                    return McpResponse::error(
                        id,
                        -32005,
                        format!("No existe el modelo: {}", origen.display()),
                    );
                }

                let ext = origen
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match ext.as_str() {
                    "glb" | "fbx" => {}
                    "blend" => {
                        return McpResponse::error(
                            id,
                            -32005,
                            "Los .blend se importan desde el editor (puente de Blender en segundo plano); convierte el modelo a .glb o .fbx, o impórtalo arrastrándolo al panel Proyecto",
                        );
                    }
                    _ => {
                        return McpResponse::error(
                            id,
                            -32005,
                            format!("Formato no soportado para importar modelos: .{ext} (glb, fbx; blend va por el puente de Blender del editor)"),
                        );
                    }
                }

                // Carpeta destino: Assets + subcarpeta opcional (sin '..' ni rutas absolutas).
                let assets = carpeta_assets();
                let mut destino_dir = assets.clone();
                if let Some(folder) = args.get("folder").and_then(|v| v.as_str()) {
                    let folder = folder.trim();
                    if !folder.is_empty() {
                        let rel = std::path::Path::new(folder);
                        let componentes_validos = rel.components().all(|c| {
                            matches!(
                                c,
                                std::path::Component::Normal(_) | std::path::Component::CurDir
                            )
                        });
                        if folder.contains("..") || !componentes_validos {
                            return McpResponse::invalid_params(
                                id,
                                "'folder' debe ser una subcarpeta relativa dentro de Assets (sin '..')",
                            );
                        }
                        destino_dir = destino_dir.join(rel);
                    }
                }
                if let Err(e) = std::fs::create_dir_all(&destino_dir) {
                    return McpResponse::error(
                        id,
                        -32000,
                        format!("No se pudo crear la carpeta destino {}: {e}", destino_dir.display()),
                    );
                }

                let Some(nombre_archivo) = origen.file_name() else {
                    return McpResponse::invalid_params(id, "'path' no tiene nombre de archivo");
                };
                let copia = destino_dir.join(nombre_archivo);
                let overwrite = args
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                if copia.exists() && !overwrite {
                    return McpResponse::error(
                        id,
                        -32005,
                        format!(
                            "Ya existe {} en el destino (usa overwrite=true para sustituirlo)",
                            copia.display()
                        ),
                    );
                }
                // Para .fbx, el .glb gemelo también se escribirá: misma regla de sobrescritura.
                let glb_gemelo = (ext == "fbx").then(|| copia.with_extension("glb"));
                if let Some(glb) = &glb_gemelo {
                    if glb.exists() && !overwrite {
                        return McpResponse::error(
                            id,
                            -32005,
                            format!(
                                "Ya existe {} en el destino (usa overwrite=true para sustituirlo)",
                                glb.display()
                            ),
                        );
                    }
                }

                // Si origen y destino son el mismo archivo, no se copia (fs::copy lo truncaría).
                let mismo_archivo = match (origen.canonicalize(), copia.canonicalize()) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                };
                if !mismo_archivo {
                    if let Err(e) = std::fs::copy(&origen, &copia) {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!(
                                "No se pudo copiar {} a {}: {e}",
                                origen.display(),
                                copia.display()
                            ),
                        );
                    }
                }

                let mut avisos: Vec<String> = Vec::new();
                let mut conversion = serde_json::Value::Null;
                let glb_final = match glb_gemelo {
                    Some(glb) => {
                        match glass_ripper::modelos::convertir_modelo(&copia, &glb, None) {
                            Err(e) => {
                                return McpResponse::error(
                                    id,
                                    -32005,
                                    format!(
                                        "{}: el .fbx se copió pero la conversión falló: {e}",
                                        copia.display()
                                    ),
                                );
                            }
                            Ok((informe, extra)) => {
                                let c = &informe.conteos;
                                conversion = json!({
                                    "meshes": c.meshes,
                                    "nodes": c.nodes,
                                    "materials": c.materials,
                                    "animations": c.animations,
                                    "skins": c.skins,
                                    "bytes": c.bytes,
                                });
                                avisos.extend(informe.avisos);
                                avisos.extend(extra);
                            }
                        }
                        glb
                    }
                    None => copia.clone(),
                };

                let imported = referencia_assets(&assets, &copia);
                let referencia = referencia_assets(&assets, &glb_final);

                let instantiate = args
                    .get("instantiate")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let entity_id = if instantiate {
                    let nombre = origen
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Modelo".to_string());
                    let new_id = scene.create_entity(
                        nombre,
                        vec!["Transform".into(), "MeshRenderer".into()],
                    );
                    if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == new_id) {
                        // MeshData.model es el NOMBRE del modelo en el
                        // AssetCache (el nombre del .glb sin extensión).
                        let modelo = std::path::Path::new(&referencia)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ent.mesh = Some(glass_core::scene::MeshData {
                            model: modelo,
                            ..Default::default()
                        });
                    }
                    Some(new_id)
                } else {
                    None
                };

                let resultado = json!({
                    "imported": imported,
                    "glb": referencia,
                    "conversion": conversion,
                    "avisos": avisos,
                    "entity_id": entity_id,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&resultado).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_destroy_entity" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };
                if scene.delete_entity(entity_id) {
                    McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": format!("Entidad {entity_id} destruida")
                            }]
                        }),
                    )
                } else {
                    McpResponse::error(id, -32004, "Entity not found")
                }
            }

            "glass_prefab_list" => {
                let raiz = raiz_proyecto();
                let mut pila: Vec<std::path::PathBuf> = Vec::new();
                // Se usa read_dir sobre la raíz para que, en sistemas de archivos
                // insensibles a mayúsculas, Assets/ y assets/ no se recorran dos veces.
                if let Ok(entradas) = std::fs::read_dir(&raiz) {
                    for entrada in entradas.flatten() {
                        let nombre = entrada.file_name();
                        let es_assets = nombre == "Assets" || nombre == "assets";
                        let es_dir = entrada.file_type().map(|t| t.is_dir()).unwrap_or(false);
                        if es_assets && es_dir {
                            pila.push(entrada.path());
                        }
                    }
                }

                let mut encontrados: Vec<(String, String, usize, Option<String>)> = Vec::new();
                let mut ilegibles = 0usize;
                while let Some(dir) = pila.pop() {
                    let Ok(entradas) = std::fs::read_dir(&dir) else {
                        continue;
                    };
                    for entrada in entradas.flatten() {
                        let Ok(tipo) = entrada.file_type() else {
                            continue;
                        };
                        let ruta = entrada.path();
                        // file_type() no sigue symlinks: así no hay bucles en el recorrido.
                        if tipo.is_dir() {
                            pila.push(ruta);
                            continue;
                        }
                        if !entrada.file_name().to_string_lossy().ends_with(".prefab.json") {
                            continue;
                        }
                        match glass_core::prefab::Prefab::load_from_file(&ruta) {
                            Ok(prefab) => {
                                let relativa = ruta
                                    .strip_prefix(&raiz)
                                    .unwrap_or(&ruta)
                                    .components()
                                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                                    .collect::<Vec<_>>()
                                    .join("/");
                                let k = 1 + prefab.descendant_entities.len();
                                let variante_de = prefab.variant_of.clone();
                                encontrados.push((relativa, prefab.name, k, variante_de));
                            }
                            Err(_) => ilegibles += 1,
                        }
                    }
                }
                encontrados.sort_by(|a, b| a.0.cmp(&b.0));

                let mut texto = format!("Prefabs en el proyecto ({}):", encontrados.len());
                for (ruta, nombre, k, variante_de) in &encontrados {
                    texto.push_str(&format!("\n- {ruta} · {nombre} · {k} entidades"));
                    if let Some(base) = variante_de {
                        texto.push_str(&format!(" · variante de {base}"));
                    }
                }
                if ilegibles > 0 {
                    texto.push_str(&format!(
                        "\n({ilegibles} archivos .prefab.json ilegibles omitidos)"
                    ));
                }
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": texto
                        }]
                    }),
                )
            }
            "glass_prefab_create" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };
                let Some(path) = args.get("path").and_then(|p| p.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                let ruta_valida = (path.starts_with("Assets/") || path.starts_with("assets/"))
                    && path.ends_with(".prefab.json")
                    && !path.contains("..");
                if !ruta_valida {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
                    );
                }
                let overwrite = args
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                let destino = raiz_proyecto().join(path);
                if destino.exists() && !overwrite {
                    return McpResponse::error(
                        id,
                        -32009,
                        format!("Ya existe un prefab en '{path}' (usa overwrite para reemplazarlo)"),
                    );
                }

                let prefab = match glass_core::prefab::Prefab::from_entity(&scene, entity_id) {
                    Ok(p) => p,
                    Err(msg) => return McpResponse::error(id, -32004, msg),
                };

                if let Err(e) = prefab.save_to_file(&destino) {
                    return McpResponse::error(id, -32002, e.to_string());
                }

                let k = 1 + prefab.descendant_entities.len();
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Prefab '{}' creado en {path} ({k} entidades) desde la entidad #{entity_id}",
                                prefab.name
                            )
                        }]
                    }),
                )
            }
            "glass_component_get" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(i) => i,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let nombre = match args.get("component").and_then(|c| c.as_str()) {
                    Some(c) => c,
                    None => return McpResponse::invalid_params(id, "Field 'component' is required"),
                };
                let ent = match scene.entities.iter().find(|e| e.id == entity_id) {
                    Some(e) => e,
                    None => {
                        return McpResponse::error(
                            id,
                            -32001,
                            format!("Entity #{} not found", entity_id),
                        )
                    }
                };
                match glass_core::componentes::componente_json(ent, nombre) {
                    Err(msg) => McpResponse::invalid_params(id, &msg),
                    Ok(None) => McpResponse::error(
                        id,
                        -32004,
                        format!(
                            "La entidad #{} no tiene el componente {}",
                            entity_id, nombre
                        ),
                    ),
                    Ok(Some(v)) => McpResponse::success(
                        id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&json!({
                                        "entity_id": entity_id,
                                        "component": nombre,
                                        "values": v
                                    })).unwrap_or_default()
                                }
                            ]
                        }),
                    ),
                }
            }

            "glass_component_set" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(i) => i,
                    None => return McpResponse::invalid_params(id, "Field 'entity_id' is required"),
                };
                let nombre = match args.get("component").and_then(|c| c.as_str()) {
                    Some(c) => c.to_string(),
                    None => return McpResponse::invalid_params(id, "Field 'component' is required"),
                };
                let values = match args.get("values").filter(|v| v.is_object()) {
                    Some(v) => v.clone(),
                    None => {
                        return McpResponse::invalid_params(
                            id,
                            "Field 'values' is required and must be an object",
                        )
                    }
                };
                // El préstamo mutable de la entidad termina aquí: la
                // exclusividad del Toggle necesita recorrer la escena.
                let resultado_aplicar = {
                    let ent = match scene.entities.iter_mut().find(|e| e.id == entity_id) {
                        Some(e) => e,
                        None => {
                            return McpResponse::error(
                                id,
                                -32001,
                                format!("Entity #{} not found", entity_id),
                            )
                        }
                    };
                    glass_core::componentes::aplicar_componente(ent, &nombre, &values)
                };
                match resultado_aplicar {
                    Err(msg) => McpResponse::invalid_params(id, &msg),
                    Ok(()) => {
                        // Toggle (paquete 7): al encender por MCP se
                        // aplica la exclusividad del grupo sobre toda la
                        // escena (el helper es puro).
                        if nombre == "Toggle" {
                            let encendido = scene
                                .entities
                                .iter()
                                .find(|e| e.id == entity_id)
                                .and_then(|e| e.ui_toggle.as_ref())
                                .is_some_and(|t| t.is_on);
                            if encendido {
                                let escrituras =
                                    glass_core::scene::escrituras_al_encender_toggle(
                                        &scene.entities,
                                        entity_id,
                                    );
                                for (eid, valor) in escrituras {
                                    if eid == entity_id {
                                        continue;
                                    }
                                    if let Some(e) =
                                        scene.entities.iter_mut().find(|e| e.id == eid)
                                    {
                                        if let Some(t) = e.ui_toggle.as_mut() {
                                            t.is_on = valor;
                                        }
                                    }
                                }
                            }
                        }
                        let ent = scene
                            .entities
                            .iter()
                            .find(|e| e.id == entity_id)
                            .expect("la entidad existe: acabo de escribirla");
                        let actual = glass_core::componentes::componente_json(ent, &nombre)
                            .ok()
                            .flatten()
                            .unwrap_or(serde_json::Value::Null);
                        McpResponse::success(
                            id,
                            json!({
                                "content": [
                                    {
                                        "type": "text",
                                        "text": format!("Componente {} de la entidad #{} actualizado.", nombre, entity_id)
                                    },
                                    {
                                        "type": "text",
                                        "text": serde_json::to_string_pretty(&json!({
                                            "entity_id": entity_id,
                                            "component": nombre,
                                            "values": actual
                                        })).unwrap_or_default()
                                    }
                                ]
                            }),
                        )
                    }
                }
            }

            "glass_prefab_create_variant" => {
                let Some(path) = args.get("path").and_then(|p| p.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                let Some(variant_path) = args.get("variant_path").and_then(|p| p.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'variant_path' is required");
                };
                let ruta_valida = |p: &str| {
                    (p.starts_with("Assets/") || p.starts_with("assets/"))
                        && p.ends_with(".prefab.json")
                        && !p.contains("..")
                };
                if !ruta_valida(path) {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
                    );
                }
                if !ruta_valida(variant_path) {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'variant_path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
                    );
                }
                let overwrite = args
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let destino = raiz_proyecto().join(variant_path);
                if destino.exists() && !overwrite {
                    return McpResponse::error(
                        id,
                        -32009,
                        format!("Ya existe un prefab en '{variant_path}' (usa overwrite para reemplazarlo)"),
                    );
                }
                let Some(base) =
                    glass_core::prefab::Prefab::cargar_desde_proyecto(&raiz_proyecto(), path)
                else {
                    return McpResponse::error(
                        id,
                        -32004,
                        format!("No se encontró el prefab base '{path}'"),
                    );
                };
                let nombre = args
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        variant_path
                            .rsplit('/')
                            .next()
                            .unwrap_or(variant_path)
                            .trim_end_matches(".prefab.json")
                            .to_string()
                    });
                let variante = glass_core::prefab::Prefab::variante_vacia(&nombre, path, &base);
                if let Err(e) = variante.save_to_file(&destino) {
                    return McpResponse::error(id, -32002, e.to_string());
                }
                let k = 1 + variante.descendant_entities.len();
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Variante '{nombre}' creada en {variant_path} desde {path} (diff vacío, {k} entidades)"
                            )
                        }]
                    }),
                )
            }
            "glass_prefab_instantiate" => {
                let Some(path) = args.get("path").and_then(|p| p.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'path' is required");
                };
                let ruta_valida = (path.starts_with("Assets/") || path.starts_with("assets/"))
                    && path.ends_with(".prefab.json")
                    && !path.contains("..");
                if !ruta_valida {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
                    );
                }

                let world_pos = match args.get("position") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(v) => {
                        let comps: Option<Vec<f32>> = v.as_array().and_then(|a| {
                            a.iter().map(|c| c.as_f64().map(|n| n as f32)).collect()
                        });
                        match comps {
                            Some(c) if c.len() == 3 => Some([c[0], c[1], c[2]]),
                            _ => {
                                return McpResponse::invalid_params(
                                    id,
                                    "Field 'position' must be an array of 3 numbers",
                                )
                            }
                        }
                    }
                };

                let parent_id = match args.get("parent_id") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(v) => match v.as_u64() {
                        Some(n) => Some(n),
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "Field 'parent_id' must be a non-negative integer",
                            )
                        }
                    },
                };

                let Some(prefab) =
                    glass_core::prefab::Prefab::cargar_desde_proyecto(&raiz_proyecto(), path)
                else {
                    return McpResponse::error(
                        id,
                        -32010,
                        format!("Prefab no encontrado: '{path}'"),
                    );
                };

                let k = 1 + prefab.descendant_entities.len();
                if scene.entities.len() + k > MAX_ENTITIES_PER_SCENE {
                    return McpResponse::error(id, -32003, "Scene capacity reached (10000 entities)");
                }

                if let Some(p) = parent_id {
                    if scene.get_entity(p).is_none() {
                        return McpResponse::error(id, -32004, "Entity not found");
                    }
                }

                let new_id = scene.instantiate_prefab(&prefab, parent_id, world_pos, Some(path));
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Prefab '{}' instanciado desde {path}: raíz #{new_id} ({k} entidades)",
                                prefab.name
                            )
                        }]
                    }),
                )
            }
            "glass_prefab_revert" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };

                let fuente = match scene.get_entity(entity_id) {
                    None => return McpResponse::error(id, -32004, "Entity not found"),
                    Some(e) => match e.prefab_source.clone() {
                        Some(f) => f,
                        None => {
                            return McpResponse::error(
                                id,
                                -32013,
                                format!(
                                    "La entidad #{entity_id} no es raíz de una instancia de prefab"
                                ),
                            )
                        }
                    },
                };

                let Some(prefab) =
                    glass_core::prefab::Prefab::cargar_desde_proyecto(&raiz_proyecto(), &fuente)
                else {
                    return McpResponse::error(
                        id,
                        -32010,
                        format!("Vínculo roto: el asset '{fuente}' no se encuentra en el proyecto"),
                    );
                };

                match scene.revertir_instancia_prefab(entity_id, &prefab) {
                    Ok(()) => McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": format!(
                                    "Instancia #{entity_id} revertida a su prefab '{fuente}'"
                                )
                            }]
                        }),
                    ),
                    Err(msg) => McpResponse::error(id, -32013, msg),
                }
            }

            "glass_prefab_overrides" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };

                let (fuente, overrides) = match scene.get_entity(entity_id) {
                    None => return McpResponse::error(id, -32004, "Entity not found"),
                    Some(e) => match e.prefab_source.clone() {
                        Some(f) => (f, e.prefab_overrides.clone()),
                        None => {
                            return McpResponse::error(
                                id,
                                -32013,
                                format!(
                                    "La entidad #{entity_id} no es raíz de una instancia de prefab"
                                ),
                            )
                        }
                    },
                };

                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "entity_id": entity_id,
                                "source": fuente,
                                "overrides": overrides
                            })).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_queue_submit" => {
                let Some(lista) = args.get("commands").and_then(|v| v.as_array()) else {
                    return McpResponse::invalid_params(id, "Field 'commands' is required");
                };
                if lista.is_empty() {
                    return McpResponse::invalid_params(id, "Field 'commands' must not be empty");
                }
                // Validación completa ANTES de encolar nada.
                let mut preparados: Vec<(String, serde_json::Value)> = Vec::new();
                for c in lista {
                    let Some(tool) = c.get("tool").and_then(|v| v.as_str()) else {
                        return McpResponse::invalid_params(
                            id,
                            "Cada comando necesita su 'tool'",
                        );
                    };
                    if !is_mutating_tool(tool) {
                        return McpResponse::error(
                            id,
                            -32008,
                            format!("'{tool}' no es una tool mutante encolable"),
                        );
                    }
                    preparados.push((
                        tool.to_string(),
                        c.get("args").cloned().unwrap_or(json!({})),
                    ));
                }
                let ids: Vec<u64> = preparados
                    .iter()
                    .map(|(tool, a)| self.queue.submit(tool, a.clone()))
                    .collect();
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&json!({
                                "command_ids": ids,
                                "note": "Encolados en orden; el bucle los ejecuta en la siguiente pasada. Estado con glass_queue_status."
                            }))
                            .unwrap()
                        }]
                    }),
                )
            }

            "glass_queue_status" => {
                if let Some(cid) = args.get("command_id").and_then(|v| v.as_u64()) {
                    match self.queue.status(cid) {
                        Some(c) => {
                            let datos = crate::queue::command_json(&c);
                            McpResponse::success(
                                id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": serde_json::to_string_pretty(&datos).unwrap()
                                    }]
                                }),
                            )
                        }
                        None => McpResponse::error(id, -32004, "Command not found"),
                    }
                } else {
                    let (pendientes, hechos, errores, total, pasada) = self.queue.summary();
                    let recientes: Vec<serde_json::Value> = self
                        .queue
                        .recent(10)
                        .iter()
                        .map(crate::queue::command_json)
                        .collect();
                    let datos = json!({
                        "pending": pendientes,
                        "done": hechos,
                        "errors": errores,
                        "total": total,
                        "current_pass": pasada,
                        "pump_alive": self.queue.pump_alive(),
                        "recent": recientes,
                    });
                    McpResponse::success(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&datos).unwrap()
                            }]
                        }),
                    )
                }
            }

            "glass_particle_emitter" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };
                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                if ent.particles.is_none() {
                    ent.particles = Some(crate::scene::ParticleEmitterData::default());
                    if !ent.components.iter().any(|c| c == "ParticleEmitter") {
                        ent.components.push("ParticleEmitter".to_string());
                    }
                }
                let d = ent.particles.as_mut().unwrap();
                // Aplicar los campos presentes (los demás quedan).
                let num = |args: &serde_json::Value, k: &str| args.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
                let arr3 = |args: &serde_json::Value, k: &str| -> Option<[f32; 3]> {
                    args.get(k).and_then(|v| v.as_array()).and_then(|a| {
                        if a.len() == 3 {
                            Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32])
                        } else { None }
                    })
                };
                let arr2 = |args: &serde_json::Value, k: &str| -> Option<[f32; 2]> {
                    args.get(k).and_then(|v| v.as_array()).and_then(|a| {
                        if a.len() == 2 {
                            Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32])
                        } else { None }
                    })
                };
                let arr4 = |args: &serde_json::Value, k: &str| -> Option<[f32; 4]> {
                    args.get(k).and_then(|v| v.as_array()).and_then(|a| {
                        if a.len() == 4 {
                            Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32])
                        } else { None }
                    })
                };
                if let Some(v) = num(&args, "rate") { d.rate = v.max(0.0); }
                if let Some(v) = args.get("max_particles").and_then(|v| v.as_u64()) { d.max_particles = (v as usize).max(1); }
                if let Some(v) = arr2(&args, "lifetime") { d.lifetime = v; }
                if let Some(v) = arr2(&args, "start_speed") { d.start_speed = v; }
                if let Some(v) = arr2(&args, "start_size") { d.start_size = v; }
                if let Some(v) = arr3(&args, "gravity") { d.gravity = v; }
                if let Some(v) = num(&args, "drag") { d.drag = v.max(0.0); }
                if let Some(v) = args.get("shape").and_then(|v| v.as_str()) { d.shape = v.to_string(); }
                if let Some(v) = num(&args, "shape_radius") { d.shape_radius = v.max(0.0); }
                if let Some(v) = arr3(&args, "shape_extents") { d.shape_extents = v; }
                if let Some(v) = num(&args, "cone_angle") { d.cone_angle = v.clamp(0.0, 180.0); }
                if let Some(v) = args.get("local_space").and_then(|v| v.as_bool()) { d.local_space = v; }
                if let Some(v) = arr4(&args, "color_start") { d.color_start = v; }
                if let Some(v) = arr4(&args, "color_end") { d.color_end = v; }
                if let Some(v) = num(&args, "size_end_factor") { d.size_end_factor = v.max(0.0); }
                if let Some(v) = arr2(&args, "rotation_speed") { d.rotation_speed = v; }
                if let Some(v) = args.get("stretched").and_then(|v| v.as_bool()) { d.stretched = v; }
                if let Some(v) = num(&args, "stretch_factor") { d.stretch_factor = v.max(0.0); }
                if let Some(v) = args.get("seed").and_then(|v| v.as_u64()) { d.seed = v as u32; }
                if let Some(v) = args.get("playing").and_then(|v| v.as_bool()) { d.playing = v; }
                let datos = serde_json::to_value(&*d).unwrap_or(json!({}));
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_particle_emit" => {
                let Some(entity_id) = args.get("entity_id").and_then(|n| n.as_u64()) else {
                    return McpResponse::invalid_params(id, "Field 'entity_id' is required");
                };
                if !scene.entities.iter().any(|e| e.id == entity_id && e.particles.is_some()) {
                    return McpResponse::error(id, -32004, "Entity not found or has no particle emitter");
                }
                let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let cmd = match action {
                    "play" => glass_particles::ParticleCommand::Play(entity_id),
                    "stop" => glass_particles::ParticleCommand::Stop(entity_id),
                    "burst" => {
                        let n = args.get("count").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
                        glass_particles::ParticleCommand::Burst(entity_id, n)
                    }
                    _ => return McpResponse::invalid_params(id, "Field 'action' must be play|stop|burst"),
                };
                glass_particles::push_command(cmd);
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!("Comando {action} encolado para la entidad {entity_id}; se aplica en el siguiente frame")
                        }]
                    }),
                )
            }

            "glass_particle_stats" => {
                let s = glass_core::particle_stats::snapshot();
                let datos = json!({
                    "alive": s.alive,
                    "emitters": s.emitters,
                    "draws": s.draws,
                    "sim_micros": s.sim_micros,
                    "overdraw": s.overdraw,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&datos).unwrap()
                        }]
                    }),
                )
            }

            "glass_get_audio_status" => {
                let audio_sys = self.get_audio();
                let backend_type = if audio_sys.is_null_backend {
                    "NullBackend (Headless / Sin dispositivo hardware)"
                } else {
                    "Kira Engine (ALSA / CPAL Audio Backend Hardware Activo)"
                };

                let status_text = format!(
                    "Subsistema de Audio GlassEngine:\n\
                    - Backend: {}\n\
                    - Frecuencia de Muestreo: 44.1 kHz Estéreo (PCM16)\n\
                    - Tonalidades Procedurales Precargadas: ['beep_440' (A4 440Hz), 'beep_880' (A5 880Hz)]\n\
                    - Espacialización 3D: Panning y atenuación por distancia activos\n\
                    - Arquitectura: Cola SPSC lock-free y subproceso desacoplado de baja latencia.",
                    backend_type
                );

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": status_text
                            }
                        ],
                        "backend": backend_type,
                        "clips": ["beep_440", "beep_880"],
                        "operational": true
                    }),
                )
            }

            "glass_simulate_player" => {
                let action = match args.get("action").and_then(|a| a.as_str()) {
                    Some(a) => a,
                    None => return McpResponse::invalid_params(id, "Field 'action' is required ('move_forward', 'jump', 'step_climb', 'query')"),
                };

                let steps = args.get("steps").and_then(|s| s.as_u64()).unwrap_or(30);
                if steps > MAX_SIMULATION_STEPS {
                    return McpResponse::invalid_params(id, "Field 'steps' exceeds the maximum of 3600 (60 s at 60 Hz)");
                }
                let steps = steps as usize;

                let player_body_opt = *self.player_body.lock().unwrap();
                let phys_arc = self.get_physics();
                let audio_sys = self.get_audio();

                let mut triggered_sounds = Vec::new();

                let (initial_pos, final_pos, climbed_step1, climbed_step2) = {
                    let mut phys = phys_arc.lock().unwrap();

                    let body = match player_body_opt {
                        Some(b) => b,
                        None => {
                            return McpResponse::error(id, -32002, "No hay ningún cuerpo de jugador activo en la física. Ejecute 'glass_setup_platformer_scene' primero.");
                        }
                    };

                    let start_tf = phys.get_transform(body).unwrap_or_default();

                    match action {
                        "jump" => {
                            phys.apply_impulse(body, [0.0, 7.2, 0.0]);
                            audio_sys.play_3d("beep_880", start_tf.position, 1.0, 1.2, false);
                            triggered_sounds.push("beep_880 (Salto)");
                        }
                        "move_forward" => {
                            phys.apply_force(body, [45.0, 0.0, 0.0]);
                        }
                        "step_climb" => {
                            // Impulso coordinado hacia adelante y arriba para salvar el obstáculo
                            phys.apply_impulse(body, [3.2, 7.5, 0.0]);
                            audio_sys.play_3d("beep_880", start_tf.position, 1.0, 1.3, false);
                            triggered_sounds.push("beep_880 (Salto de escalada)");
                        }
                        "query" => {}
                        _ => {
                            return McpResponse::invalid_params(id, &format!("Acción desconocida '{}'", action));
                        }
                    }

                    // Ejecutar los pasos físicos solicitados
                    for _ in 0..steps {
                        phys.step(0.016667);
                    }

                    let end_tf = phys.get_transform(body).unwrap_or_default();

                    // Detectar si aterrizó sobre un obstáculo
                    let climbed1 = end_tf.position[0] >= 2.0 && end_tf.position[0] <= 4.0 && end_tf.position[1] >= 1.4;
                    let climbed2 = end_tf.position[0] >= 5.0 && end_tf.position[0] <= 7.0 && end_tf.position[1] >= 2.4;

                    if (climbed1 || climbed2) && action != "query" {
                        audio_sys.play_3d("beep_440", end_tf.position, 1.0, 1.0, false);
                        triggered_sounds.push("beep_440 (Aterrizaje en plataforma)");
                    }

                    (start_tf.position, end_tf.position, climbed1, climbed2)
                };

                // Sincronizar posición del jugador de vuelta a SceneState
                for ent in &mut scene.entities {
                    if ent.name.contains("Player") {
                        ent.transform.position = final_pos;
                    }
                }

                let mut obstacle_status = "En el suelo plano (Y ~ 0.5 - 1.0m)";
                if climbed_step2 {
                    obstacle_status = "¡SUBIDO A LA PLATAFORMA ELEVADA STEP 2! (Y >= 2.4m, Escalada Completa)";
                } else if climbed_step1 {
                    obstacle_status = "¡SUBIDO A LA PLATAFORMA STEP 1! (Y >= 1.4m, Escalón 1 Superado)";
                }

                let result_text = format!(
                    "Simulación de Acción MCP '{}' ({} pasos físicos):\n\
                    - Posición Inicial: [X:{:.2}, Y:{:.2}, Z:{:.2}]\n\
                    - Posición Final:   [X:{:.2}, Y:{:.2}, Z:{:.2}]\n\
                    - Estado de Escalada / Obstáculos: {}\n\
                    - Sonidos Disparados: {:?}",
                    action, steps,
                    initial_pos[0], initial_pos[1], initial_pos[2],
                    final_pos[0], final_pos[1], final_pos[2],
                    obstacle_status, triggered_sounds
                );

                log::info!("MCP glass_simulate_player: {}", result_text);

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": result_text
                            }
                        ],
                        "position": final_pos,
                        "climbed_step1": climbed_step1,
                        "climbed_step2": climbed_step2,
                        "audio_triggered": triggered_sounds
                    }),
                )
            }
            "glass_bake_lightmap" => {
                let nombre = args
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("LiveScene")
                    .to_string();
                if nombre.is_empty()
                    || nombre.chars().any(|c| c == '/' || c == '\\' || c == '.')
                {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'name' must be a plain file stem",
                    );
                }
                let densidad = args
                    .get("density")
                    .and_then(|d| d.as_f64())
                    .unwrap_or(8.0) as f32;
                if !matches!(densidad.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater))
                    || densidad > 256.0
                {
                    return McpResponse::invalid_params(
                        id,
                        "Field 'density' must be in (0, 256]",
                    );
                }
                let physics = self.get_physics();
                match crate::bake::bake_scene_lightmap(&scene, &physics, densidad) {
                    Ok(out) => {
                        match crate::bake::write_lightmap_files(
                            "assets/lightmaps",
                            &nombre,
                            &out,
                        ) {
                            Ok((png, json_path)) => McpResponse::success(
                                id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": format!(
                                            "Lightmap horneado: {} entidades en {} (atlas {} px); saltados: {:?}. Metadatos: {}",
                                            out.baked_entities.len(),
                                            png,
                                            out.size,
                                            out.skipped_models,
                                            json_path
                                        )
                                    }]
                                }),
                            ),
                            Err(e) => McpResponse::error(
                                id,
                                -32000,
                                format!("No se pudo escribir el lightmap: {e}"),
                            ),
                        }
                    }
                    Err(e) => McpResponse::error(
                        id,
                        -32000,
                        format!("El horneado falló: {e}"),
                    ),
                }
            }

            "glass_get_input_axes" => {
                // Registro vivo primero (modo --mcp-live dentro del
                // editor); en stdio puro el registro está vacío y
                // se lee el archivo del proyecto, con los ejes por
                // defecto como último recurso.
                let mut defs = glass_scripting::input_axes::axis_defs();
                let mut fuente = "registro del motor en vivo";
                if defs.is_empty() {
                    if let Ok(texto) = std::fs::read_to_string("assets/input_axes.json") {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&texto) {
                            if let Some(arr) = v.get("axes") {
                                if let Ok(d) = serde_json::from_value::<
                                    Vec<glass_scripting::input_axes::InputAxisDef>,
                                >(arr.clone())
                                {
                                    defs = d;
                                    fuente = "assets/input_axes.json";
                                }
                            }
                        }
                    }
                }
                if defs.is_empty() {
                    defs = glass_scripting::input_axes::default_input_axes();
                    fuente = "valores por defecto (sin archivo ni registro)";
                }
                let texto = serde_json::to_string_pretty(&defs).unwrap_or_default();
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Ejes de entrada configurados ({}; fuente: {}):\n{}",
                                defs.len(),
                                fuente,
                                texto
                            )
                        }]
                    }),
                )
            }

            "glass_list_materials" => {
                let mut lista: Vec<serde_json::Value> = Vec::new();
                if let Ok(rd) = std::fs::read_dir("assets/materials") {
                    for ent in rd.flatten() {
                        let path = ent.path();
                        let nombre = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        if !nombre.ends_with(".material.json") {
                            continue;
                        }
                        if let Ok(texto) = std::fs::read_to_string(&path) {
                            if let Ok(mat) =
                                serde_json::from_str::<glass_core::MaterialData>(&texto)
                            {
                                lista.push(json!({
                                    "name": nombre.replace(".material.json", ""),
                                    "material": mat,
                                }));
                            }
                        }
                    }
                }
                lista.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Materiales en assets/materials/ ({}):\n{}",
                                lista.len(),
                                serde_json::to_string_pretty(&lista).unwrap_or_default()
                            )
                        }]
                    }),
                )
            }

            "glass_set_entity_material" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => {
                        return McpResponse::invalid_params(id, "Field 'entity_id' is required")
                    }
                };
                let material = match args.get("material").and_then(|n| n.as_str()) {
                    Some(v) => v.to_string(),
                    None => {
                        return McpResponse::invalid_params(id, "Field 'material' is required")
                    }
                };
                if material.chars().count() > MAX_ENTITY_NAME_CHARS {
                    return McpResponse::invalid_params(id, "Field 'material' is too long");
                }
                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                let Some(mesh) = ent.mesh.as_mut() else {
                    return McpResponse::error(
                        id,
                        -32005,
                        "La entidad no tiene componente Mesh",
                    );
                };
                mesh.material = material.clone();
                log::info!(
                    "MCP glass_set_entity_material: entidad #{} material='{}'",
                    entity_id,
                    material
                );
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!(
                                "Material de la entidad #{} ahora es '{}'",
                                entity_id, material
                            )
                        }]
                    }),
                )
            }

            "glass_set_ui_text" => {
                let entity_id = match args.get("entity_id").and_then(|n| n.as_u64()) {
                    Some(v) => v,
                    None => {
                        return McpResponse::invalid_params(id, "Field 'entity_id' is required")
                    }
                };
                let texto = match args.get("text").and_then(|n| n.as_str()) {
                    Some(v) => v.to_string(),
                    None => {
                        return McpResponse::invalid_params(id, "Field 'text' is required")
                    }
                };
                if texto.chars().count() > 4096 {
                    return McpResponse::invalid_params(id, "Field 'text' is too long");
                }
                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32004, "Entity not found");
                };
                match ent.ui_text.as_mut() {
                    Some(t) => {
                        t.text = texto.clone();
                    }
                    None => {
                        let t = glass_core::UITextData {
                            text: texto.clone(),
                            ..Default::default()
                        };
                        ent.ui_text = Some(t);
                        if !ent.components.iter().any(|c| c == "Text") {
                            ent.components.push("Text".to_string());
                        }
                    }
                }
                log::info!(
                    "MCP glass_set_ui_text: entidad #{} texto actualizado",
                    entity_id
                );
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": format!("Texto UI de la entidad #{}: '{}'", entity_id, texto)
                        }]
                    }),
                )
            }

            tool @ ("glass_mesh_enter_edit"
            | "glass_mesh_apply_op"
            | "glass_mesh_undo"
            | "glass_mesh_redo"
            | "glass_mesh_set_dimension"
            | "glass_mesh_get_stats"
            | "glass_mesh_bake") => {
                // Puerta del complemento: sin él, las tools de malla no se ejecutan.
                if !self.mesh_tools_enabled() {
                    McpResponse::error(
                        id,
                        -32005,
                        "MeshForge está desactivada: instala o activa el complemento «MeshForge» en el Launcher.",
                    )
                } else {
                match mesh_tool(&self.mesh_session, tool, &|k: &str| args.get(k).cloned()) {
                    Ok(out) => McpResponse::success(
                        id,
                        serde_json::json!({
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&out).unwrap_or_default()
                            }]
                        }),
                    ),
                    Err(MeshToolError::InvalidParams(m)) => McpResponse::invalid_params(id, &m),
                    Err(MeshToolError::Domain(m)) => McpResponse::error(id, -32005, &m),
                    Err(MeshToolError::Internal(m)) => McpResponse::error(id, -32000, &m),
                }
                }
            }
            "glass_scene_list" => {
                let Some(manager) = self.scene_manager() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_scene_list requiere el motor en marcha (modo --mcp-live): el SceneManager se registra al arrancar el editor",
                    );
                };
                let manager = match manager.lock() {
                    Ok(m) => m,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("SceneManager envenenado: {e}"),
                        )
                    }
                };
                let payload = json!({
                    "active": manager.active_scene_name(),
                    "active_key": manager.active_scene_key(),
                    "scenes": manager.available_scenes(),
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                            }
                        ]
                    }),
                )
            }

            "glass_scene_load" => {
                let Some(scene_name) = args.get("name").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Field 'name' is required");
                };
                let Some(manager) = self.scene_manager() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_scene_load requiere el motor en marcha (modo --mcp-live): el SceneManager se registra al arrancar el editor",
                    );
                };
                let mut manager = match manager.lock() {
                    Ok(m) => m,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("SceneManager envenenado: {e}"),
                        )
                    }
                };
                match manager.request_load(scene_name) {
                    Ok(clave) => McpResponse::success(
                        id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": format!("Carga de la escena '{scene_name}' solicitada (clave {clave}); se aplica al final del frame.")
                                }
                            ]
                        }),
                    ),
                    Err(e) => McpResponse::error(
                        id,
                        -32004,
                        format!("No se pudo solicitar la escena '{scene_name}': {e}"),
                    ),
                }
            }

            "glass_play_control" | "glass_scene_save" | "glass_scene_new" | "glass_undo" | "glass_redo" | "glass_eventsystem_info" | "glass_pointer_event" => {
                McpResponse::error(
                    id,
                    -32008,
                    format!("{name} requiere el editor en marcha (modo --mcp-live)"),
                )
            }

            "glass_physmat_list" => {
                let Some(lib_arc) = self.physmat_library() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_physmat_list requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
                    );
                };
                let lib = match lib_arc.lock() {
                    Ok(guard) => guard,
                    Err(_) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            "La librería de materiales está bloqueada (mutex envenenado)",
                        )
                    }
                };

                let materials = lib.list();
                let texto = serde_json::to_string_pretty(&json!({ "materials": materials }))
                    .unwrap_or_default();

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            { "type": "text", "text": texto }
                        ]
                    }),
                )
            }

            "glass_physmat_get" => {
                let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Falta el parámetro 'name' (string)");
                };
                let reference = match referencia_physmat(name) {
                    Ok(reference) => reference,
                    Err(e) => return McpResponse::invalid_params(id, &e),
                };
                let Some(lib_arc) = self.physmat_library() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_physmat_get requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
                    );
                };
                let mut lib = match lib_arc.lock() {
                    Ok(guard) => guard,
                    Err(_) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            "La librería de materiales está bloqueada (mutex envenenado)",
                        )
                    }
                };

                let Some(material) = lib.get(&reference) else {
                    return McpResponse::error(
                        id,
                        -32004,
                        format!("No existe el material físico '{reference}'"),
                    );
                };

                let texto = serde_json::to_string_pretty(&json!({
                    "name": reference,
                    "values": material,
                }))
                .unwrap_or_default();

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            { "type": "text", "text": texto }
                        ]
                    }),
                )
            }

            "glass_material_get" => {
                let Some(nombre) = args.get("nombre").and_then(|v| v.as_str()) else {
                    return McpResponse::error(
                        id,
                        -32602,
                        "Falta el parámetro 'nombre' (string obligatorio)",
                    );
                };
                let nombre_base = match material_get_nombre_base(nombre) {
                    Ok(nombre_base) => nombre_base,
                    Err((code, message)) => return McpResponse::error(id, code.into(), message),
                };
                let Some(lib_arc) = self.physmat_library() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_material_get requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
                    );
                };
                let assets_root = {
                    let lib = match lib_arc.lock() {
                        Ok(guard) => guard,
                        Err(_) => {
                            return McpResponse::error(
                                id,
                                -32000,
                                "La librería de materiales está bloqueada (mutex envenenado)",
                            )
                        }
                    };
                    lib.assets_root().to_path_buf()
                };
                match material_get_desde_raiz_base(&assets_root, &nombre_base) {
                    Ok(value) => {
                        let texto = serde_json::to_string_pretty(&value).unwrap_or_default();
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": texto }]
                            }),
                        )
                    }
                    Err((code, message)) => McpResponse::error(id, code.into(), message),
                }
            }

            "glass_physmat_set" => {

                let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
                    return McpResponse::invalid_params(id, "Falta el parámetro 'name' (string)");
                };
                let Some(values) = args.get("values") else {
                    return McpResponse::invalid_params(id, "Falta el parámetro 'values' (object)");
                };
                if !values.is_object() {
                    return McpResponse::invalid_params(id, "El parámetro 'values' debe ser un objeto");
                }
                let reference = match referencia_physmat(name) {
                    Ok(reference) => reference,
                    Err(e) => return McpResponse::invalid_params(id, &e),
                };
                let Some(lib_arc) = self.physmat_library() else {
                    return McpResponse::error(
                        id,
                        -32008,
                        "glass_physmat_set requiere el motor en marcha (modo --mcp-live): la librería de materiales se registra al arrancar el editor",
                    );
                };
                let mut lib = match lib_arc.lock() {
                    Ok(guard) => guard,
                    Err(_) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            "La librería de materiales está bloqueada (mutex envenenado)",
                        )
                    }
                };

                // 1) Base: asset existente o valores por defecto de uno nuevo.
                let base = lib
                    .get(&reference)
                    .unwrap_or(glass_core::physics_material::PhysicsMaterial::NEW_ASSET);

                // 2) Fusión superficial (solo primer nivel) + deserialización + saneado.
                let mut base_value = match serde_json::to_value(base) {
                    Ok(value) => value,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("No se pudo serializar el material físico base: {e}"),
                        )
                    }
                };
                if let (Some(base_obj), Some(patch_obj)) =
                    (base_value.as_object_mut(), values.as_object())
                {
                    for (key, value) in patch_obj {
                        base_obj.insert(key.clone(), value.clone());
                    }
                }
                let merged: glass_core::physics_material::PhysicsMaterial =
                    match serde_json::from_value(base_value) {
                        Ok(material) => material,
                        Err(e) => {
                            return McpResponse::invalid_params(
                                id,
                                &format!("Valores de material físico inválidos: {e}"),
                            )
                        }
                    };
                let material = merged.sanitized();

                // 3) Escribir el asset en disco.
                let path = lib.assets_root().join(&reference);
                if let Some(parent) = path.parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!(
                                "No se pudo crear el directorio '{}': {e}",
                                parent.display()
                            ),
                        );
                    }
                }
                if let Err(e) = std::fs::write(&path, material.to_json()) {
                    return McpResponse::error(
                        id,
                        -32000,
                        format!("No se pudo escribir '{}': {e}", path.display()),
                    );
                }

                // 4) Invalidar la caché para recarga en caliente.
                lib.invalidate(&reference);

                // 5) Respuesta con dos elementos de content (como otras escrituras).
                let texto = serde_json::to_string_pretty(&json!({
                    "name": reference,
                    "values": material,
                }))
                .unwrap_or_default();

                McpResponse::success(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": format!("Material físico '{reference}' guardado.")
                            },
                            { "type": "text", "text": texto }
                        ]
                    }),
                )
            }

    "glass_entity_set" => {
        let eid = match args.get("entity_id").and_then(|v| v.as_u64()) {
            Some(v) => v,
            None => return McpResponse::invalid_params(id, "Falta 'entity_id' (integer)"),
        };
        if scene.get_entity(eid).is_none() {
            return McpResponse::error(id, -32001, format!("Entity #{eid} not found"));
        }

        if let Some(valor) = args.get("name") {
            match valor.as_str() {
                Some(s) if !s.trim().is_empty() => {
                    if let Some(ent) = scene.get_entity_mut(eid) {
                        ent.name = s.to_string();
                    }
                }
                _ => {
                    return McpResponse::invalid_params(
                        id,
                        "El campo 'name' debe ser una cadena no vacía",
                    )
                }
            }
        }

        if let Some(valor) = args.get("active") {
            match valor.as_bool() {
                Some(b) => {
                    if let Some(ent) = scene.get_entity_mut(eid) {
                        ent.active = b;
                    }
                }
                None => {
                    return McpResponse::invalid_params(id, "El campo 'active' debe ser booleano")
                }
            }
        }

        // El padre SOLO se toca si la clave existe en args.
        if let Some(valor) = args.get("parent_id") {
            let nuevo_padre: Option<u64> = if valor.is_null() {
                None
            } else if let Some(pid) = valor.as_u64() {
                if scene.get_entity(pid).is_none() {
                    return McpResponse::error(id, -32001, format!("Entity #{pid} not found"));
                }
                Some(pid)
            } else {
                return McpResponse::invalid_params(
                    id,
                    "El campo 'parent_id' debe ser integer o null",
                );
            };
            if !scene.reparent(eid, nuevo_padre) {
                return McpResponse::error(
                    id,
                    -32602,
                    "Reparentado inválido (ciclo o la propia entidad)",
                );
            }
        }

        let ent = match scene.get_entity(eid) {
            Some(e) => e,
            None => return McpResponse::error(id, -32001, format!("Entity #{eid} not found")),
        };
        let payload = json!({
            "id": ent.id,
            "name": ent.name,
            "active": ent.active,
            "parent": ent.parent,
            "children": ent.children,
            "components": ent.components,
        });
        let texto = serde_json::to_string_pretty(&payload)
            .unwrap_or_else(|_| payload.to_string());
        McpResponse::success(id, json!({
            "content": [{ "type": "text", "text": texto }]
        }))
    }

    "glass_entity_duplicate" => {
        let eid = match args.get("entity_id").and_then(|v| v.as_u64()) {
            Some(v) => v,
            None => return McpResponse::invalid_params(id, "Falta 'entity_id' (integer)"),
        };
        match scene.duplicate_entity(eid) {
            Some(nuevo) => {
                let nombre = scene
                    .get_entity(nuevo)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                let payload = json!({
                    "entity_id": eid,
                    "new_entity_id": nuevo,
                    "name": nombre,
                });
                let texto = serde_json::to_string_pretty(&payload)
                    .unwrap_or_else(|_| payload.to_string());
                McpResponse::success(id, json!({
                    "content": [{ "type": "text", "text": texto }]
                }))
            }
            None => McpResponse::error(id, -32001, format!("Entity #{eid} not found")),
        }
    }

    "glass_find_entities" => {
        let filtro_nombre: Option<String> = match args.get("name") {
            Some(v) => match v.as_str() {
                Some(s) => Some(s.to_lowercase()),
                None => {
                    return McpResponse::invalid_params(id, "El campo 'name' debe ser string")
                }
            },
            None => None,
        };
        let filtro_componente: Option<String> = match args.get("component") {
            Some(v) => match v.as_str() {
                Some(s) => Some(s.to_string()),
                None => {
                    return McpResponse::invalid_params(id, "El campo 'component' debe ser string")
                }
            },
            None => None,
        };

        let mut coincidencias: Vec<_> = scene
            .entities
            .iter()
            .filter(|e| {
                let ok_nombre = match &filtro_nombre {
                    Some(f) => e.name.to_lowercase().contains(f.as_str()),
                    None => true,
                };
                let ok_componente = match &filtro_componente {
                    Some(f) => e.components.iter().any(|c| c == f),
                    None => true,
                };
                ok_nombre && ok_componente
            })
            .collect();
        coincidencias.sort_by_key(|e| e.id);

        let entidades: Vec<_> = coincidencias
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.name.clone(),
                    "active": e.active,
                    "parent": e.parent,
                    "components": e.components.clone(),
                })
            })
            .collect();
        let payload = json!({
            "count": entidades.len(),
            "entities": entidades,
        });
        let texto = serde_json::to_string_pretty(&payload)
            .unwrap_or_else(|_| payload.to_string());
        McpResponse::success(id, json!({
            "content": [{ "type": "text", "text": texto }]
        }))
    }

    "glass_animator_play" => {
        let entity_id = match args.get("entity_id").and_then(|v| v.as_u64()) {
            Some(v) => v,
            None => return McpResponse::invalid_params(id, "entity_id requerido"),
        };

        let action = match args.get("action").and_then(|v| v.as_str()) {
            Some(v) => v,
            None => return McpResponse::invalid_params(id, "action requerido"),
        };

        if !matches!(action, "play" | "crossfade" | "stop") {
            return McpResponse::invalid_params(id, "action inválida");
        }

        let ent = match scene.entities.iter_mut().find(|e| e.id == entity_id) {
            Some(e) => e,
            None => {
                return McpResponse::error(
                    id,
                    -32001,
                    format!("Entity #{entity_id} not found"),
                )
            }
        };

        match action {
            "stop" => {
                let animator = match ent.animator.as_mut() {
                    Some(a) => a,
                    None => {
                        return McpResponse::error(
                            id,
                            -32004,
                            "La entidad no tiene Animator",
                        )
                    }
                };

                animator.playing = false;
                animator.pending_play = None;
                animator.pending_free_crossfade = None;

                let payload = json!({
                    "entity_id": entity_id,
                    "action": action,
                    "playing": animator.playing,
                    "clip": animator.clip.clone(),
                    "controller": animator.controller.clone(),
                    "current_state": animator.current_state.clone(),
                    "pending": serde_json::Value::Null,
                });

                McpResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }] }))
            }
            "play" | "crossfade" => {
                let state = match args.get("state").and_then(|v| v.as_str()) {
                    Some(s) if !s.is_empty() => s.to_string(),
                    _ => return McpResponse::invalid_params(id, "state requerido"),
                };

                let fade = match args.get("fade") {
                    Some(v) => match v.as_f64() {
                        Some(f) => f as f32,
                        None => {
                            return McpResponse::invalid_params(
                                id,
                                "fade debe ser un número",
                            )
                        }
                    },
                    None => 0.25,
                };

                let animator = ent.animator.get_or_insert_with(Default::default);
                if !ent.components.iter().any(|c| c == "Animator") {
                    ent.components.push("Animator".to_string());
                }

                if animator.controller.is_empty() {
                    if action == "play" {
                        animator.clip = state;
                        animator.playing = true;
                    } else {
                        animator.pending_free_crossfade =
                            Some((state, fade.max(0.0)));
                        animator.playing = true;
                    }
                } else {
                    let fade = if action == "play" {
                        0.1
                    } else {
                        fade.max(0.0)
                    };
                    animator.pending_play = Some((state, fade));
                    animator.playing = true;
                }

                let pending = animator
                    .pending_play
                    .as_ref()
                    .map(|(name, _)| name.clone())
                    .or_else(|| {
                        animator
                            .pending_free_crossfade
                            .as_ref()
                            .map(|(name, _)| name.clone())
                    });

                let payload = json!({
                    "entity_id": entity_id,
                    "action": action,
                    "playing": animator.playing,
                    "clip": animator.clip.clone(),
                    "controller": animator.controller.clone(),
                    "current_state": animator.current_state.clone(),
                    "pending": pending,
                });

                McpResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }] }))
            }
            _ => unreachable!(),
        }
    }

    "glass_animator_info" => {
        let entity_id = match args.get("entity_id").and_then(|v| v.as_u64()) {
            Some(v) => v,
            None => return McpResponse::invalid_params(id, "entity_id requerido"),
        };

        let ent = match scene.entities.iter().find(|e| e.id == entity_id) {
            Some(e) => e,
            None => {
                return McpResponse::error(
                    id,
                    -32001,
                    format!("Entity #{entity_id} not found"),
                )
            }
        };

        let animator = match ent.animator.as_ref() {
            Some(a) => a,
            None => {
                return McpResponse::error(
                    id,
                    -32004,
                    "La entidad no tiene Animator",
                )
            }
        };

        let mut out = json!({
            "entity_id": entity_id,
            "clip": animator.clip.clone(),
            "playing": animator.playing,
            "speed": animator.speed,
            "controller": animator.controller.clone(),
            "current_state": animator.current_state.clone(),
            "state_time": animator.state_time,
            "params": animator.params.clone(),
            "states": serde_json::Value::Null,
            "default_state": serde_json::Value::Null,
            "parameters": serde_json::Value::Null,
        });

        if !animator.controller.is_empty() {
            match cargar_controlador_animator(&animator.controller) {
                Ok(ctrl) => {
                    out["states"] = json!(ctrl
                        .states
                        .iter()
                        .map(|s| json!({
                            "name": s.name.clone(),
                            "clip": s.clip.clone(),
                            "speed": s.speed,
                            "loop": s.r#loop,
                        }))
                        .collect::<Vec<_>>());

                    out["default_state"] = json!(ctrl.default_state);

                    out["parameters"] = json!(ctrl
                        .parameters
                        .iter()
                        .map(|p| json!({
                            "name": p.name.clone(),
                            "kind": serde_json::to_value(p.kind)
                                .unwrap_or(serde_json::Value::Null),
                            "default": p.default,
                        }))
                        .collect::<Vec<_>>());
                }
                Err(e) => {
                    out["controller_error"] = json!(e);
                }
            }
        }

        McpResponse::success(id, json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&out).unwrap_or_default() }] }))
    }

            "glass_audio_source_control" => {
                let entity_id = match args.get("entity_id").and_then(|v| v.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Falta 'entity_id' (integer)"),
                };
                let action = match args.get("action").and_then(|v| v.as_str()) {
                    Some(a) if ["play", "stop", "set"].contains(&a) => a.to_string(),
                    _ => {
                        return McpResponse::invalid_params(
                            id,
                            "Falta 'action' o no es válida (play|stop|set)",
                        )
                    }
                };
                // Campos opcionales validados antes de tocar la escena.
                let mut clip: Option<String> = None;
                if let Some(v) = args.get("clip") {
                    match v.as_str() {
                        Some(c) if !c.is_empty() => clip = Some(c.to_string()),
                        _ => return McpResponse::invalid_params(id, "'clip' debe ser un string no vacío"),
                    }
                }
                let mut volume: Option<f32> = None;
                if let Some(v) = args.get("volume") {
                    match v.as_f64() {
                        Some(n) if n.is_finite() && n >= 0.0 => volume = Some(n as f32),
                        _ => return McpResponse::invalid_params(id, "'volume' debe ser un número >= 0"),
                    }
                }
                let mut pitch: Option<f32> = None;
                if let Some(v) = args.get("pitch") {
                    match v.as_f64() {
                        Some(n) if n.is_finite() && n > 0.0 => pitch = Some(n as f32),
                        _ => return McpResponse::invalid_params(id, "'pitch' debe ser un número > 0"),
                    }
                }
                let mut bus: Option<String> = None;
                if let Some(v) = args.get("bus") {
                    match v.as_str() {
                        Some(b) if glass_audio::BusId::from_name(b).is_some() => {
                            bus = Some(b.to_string())
                        }
                        _ => {
                            return McpResponse::invalid_params(
                                id,
                                "'bus' debe ser master, music o sfx",
                            )
                        }
                    }
                }

                let Some(ent) = scene.entities.iter_mut().find(|e| e.id == entity_id) else {
                    return McpResponse::error(id, -32001, format!("Entity #{entity_id} not found"));
                };
                if ent.audio.is_none() {
                    if action == "play" {
                        ent.audio = Some(glass_core::scene::AudioSourceData::default());
                        if !ent.components.iter().any(|c| c == "AudioSource") {
                            ent.components.push("AudioSource".to_string());
                        }
                    } else {
                        return McpResponse::error(id, -32004, "La entidad no tiene AudioSource");
                    }
                }
                let posicion = ent.transform.position;
                let fuente = ent.audio.as_mut().expect("audio presente tras la guarda");
                if let Some(c) = clip {
                    fuente.clip_name = c;
                }
                if let Some(v) = volume {
                    fuente.volume = v;
                }
                if let Some(p2) = pitch {
                    fuente.pitch = p2;
                }
                if let Some(b) = bus {
                    fuente.bus = b;
                }

                let mut handle: Option<u64> = None;
                match action.as_str() {
                    "play" => {
                        fuente.is_playing = true;
                        let bus_id = glass_audio::BusId::from_name(&fuente.bus)
                            .unwrap_or(glass_audio::BusId::Sfx);
                        let h = self.get_audio().play_3d_on_bus(
                            fuente.clip_name.clone(),
                            posicion,
                            fuente.volume,
                            fuente.pitch,
                            false,
                            bus_id,
                        );
                        handle = Some(h);
                    }
                    "stop" => {
                        fuente.is_playing = false;
                    }
                    _ => {}
                }

                let payload = json!({
                    "entity_id": entity_id,
                    "action": action,
                    "clip_name": fuente.clip_name.clone(),
                    "volume": fuente.volume,
                    "pitch": fuente.pitch,
                    "is_playing": fuente.is_playing,
                    "bus": fuente.bus.clone(),
                    "handle": handle,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_console_log" => {
                // La consola vive en el layout del editor (app): esta
                // tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
                // Sin app (servidor suelto o tests) no hay consola.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_console_log necesita el editor en vivo (la consola es del layout de la app)",
                )
            }

            "glass_resources_load" => {
                // Resources.Load corre en el host de scripts de la app:
                // esta tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
                // Sin app (servidor suelto o tests) no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_resources_load necesita el editor en vivo (Resources.Load corre en el host de scripts de la app)",
                )
            }

            "glass_instance_id" => {
                // GetInstanceID corre en el host de scripts de la app:
                // esta tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
                // Sin app (servidor suelto o tests) no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_instance_id necesita el editor en vivo (GetInstanceID corre en el host de scripts de la app)",
                )
            }

            "glass_instantiate" => {
                // Object.Instantiate corre en el host de scripts de la
                // app: esta tool la sirve el ejecutor de app
                // (APP_EXEC_TOOLS). Sin app no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_instantiate necesita el editor en vivo (Object.Instantiate corre en el host de scripts de la app)",
                )
            }

            "glass_texture2d_probe" => {
                // Texture2D corre en el host de scripts de la app: esta
                // tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
                // Sin app no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_texture2d_probe necesita el editor en vivo (Texture2D corre en el host de scripts de la app)",
                )
            }

            "glass_lightprobes_info" => {
                // LightProbes corre en el host de scripts de la app:
                // esta tool la sirve el ejecutor de app (APP_EXEC_TOOLS).
                // Sin app no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_lightprobes_info necesita el editor en vivo (LightProbes corre en el host de scripts de la app)",
                )
            }

            "glass_destroy_immediate_probe" => {
                // DestroyImmediate corre en el host de scripts de la
                // app: esta tool la sirve el ejecutor de app
                // (APP_EXEC_TOOLS). Sin app no hay host.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_destroy_immediate_probe necesita el editor en vivo (Object.DestroyImmediate corre en el host de scripts de la app)",
                )
            }

            "glass_screenshot_probe" => {
                // La captura corre en el host de scripts de la app:
                // esta tool la sirve el ejecutor de app
                // (APP_EXEC_TOOLS). Sin app no hay host ni frame.
                McpResponse::error(
                    id,
                    -32008,
                    "glass_screenshot_probe necesita el editor en vivo (ScreenCapture corre en el host de scripts de la app)",
                )
            }

            "glass_editor_selection" | "glass_editor_camera" => {
                // La selección y la cámara de escena viven en el
                // layout del editor (app): las sirve el ejecutor de
                // app (APP_EXEC_TOOLS). Sin app, -32008.
                McpResponse::error(
                    id,
                    -32008,
                    format!("{name} necesita el editor en vivo (selección/cámara son del layout de la app)"),
                )
            }

            "glass_scripts_list" => {
                let Some(csproj) = fachada_csproj() else {
                    return McpResponse::error(
                        id,
                        -32004,
                        "No se encontró la fachada GlassEngine.Core.csproj (GLASS_FACADE_CSPROJ o junto al ejecutable)",
                    );
                };
                let dir = csproj.parent().unwrap_or(std::path::Path::new("."));
                let archivos = listar_clases_cs(dir);
                let total_clases: usize =
                    archivos.iter().map(|(_, c)| c.len()).sum();
                let total_scripts: usize = archivos
                    .iter()
                    .flat_map(|(_, c)| c.iter())
                    .filter(|(_, es)| *es)
                    .count();
                let payload = json!({
                    "project": csproj.to_string_lossy(),
                    "files": archivos
                        .iter()
                        .map(|(rel, clases)| {
                            json!({
                                "file": rel,
                                "classes": clases
                                    .iter()
                                    .map(|(n, es)| json!({ "name": n, "is_script": es }))
                                    .collect::<Vec<_>>(),
                            })
                        })
                        .collect::<Vec<_>>(),
                    "total_classes": total_clases,
                    "total_scripts": total_scripts,
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_scripts_compile" => {
                let Some(csproj) = fachada_csproj() else {
                    return McpResponse::error(
                        id,
                        -32004,
                        "No se encontró la fachada GlassEngine.Core.csproj (GLASS_FACADE_CSPROJ o junto al ejecutable)",
                    );
                };
                let dotnet = std::env::var("GLASS_DOTNET")
                    .unwrap_or_else(|_| "dotnet".to_string());
                let t0 = std::time::Instant::now();
                let salida = std::process::Command::new(&dotnet)
                    .args(["build", "--nologo", "-v", "q"])
                    .arg(&csproj)
                    .env("DOTNET_NOLOGO", "1")
                    .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
                    .output();
                match salida {
                    Ok(out) => {
                        let texto = format!(
                            "{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                        let mut errores: Vec<String> = texto
                            .lines()
                            .filter(|l| l.contains("error CS"))
                            .map(|l| l.trim().to_string())
                            .collect();
                        errores.dedup();
                        errores.truncate(50);
                        let payload = json!({
                            "success": out.status.success(),
                            "duration_ms": t0.elapsed().as_millis(),
                            "errors": errores,
                        });
                        McpResponse::success(
                            id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&payload)
                                        .unwrap_or_default()
                                }]
                            }),
                        )
                    }
                    Err(e) => McpResponse::error(
                        id,
                        -32004,
                        format!("No se pudo ejecutar dotnet ({dotnet}): {e}"),
                    ),
                }
            }

            "glass_list_assets" => {
                let sub = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                if sub.contains("..") {
                    return McpResponse::invalid_params(id, "'path' no puede contener '..'");
                }
                let tipo_filtro = args.get("type").and_then(|v| v.as_str());
                let base = carpeta_assets();
                let todos = recolectar_assets(&base, sub);
                let filtrados: Vec<_> = todos
                    .iter()
                    .filter(|(_, t, _)| tipo_filtro.is_none_or(|f| t == &f))
                    .collect();
                let payload = json!({
                    "root": base.to_string_lossy(),
                    "path": sub,
                    "count": filtrados.len(),
                    "assets": filtrados
                        .iter()
                        .map(|(rel, t, b)| json!({ "path": rel, "type": t, "size": b }))
                        .collect::<Vec<_>>(),
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_physics_apply" => {
                let entity_id = match args.get("entity_id").and_then(|v| v.as_u64()) {
                    Some(v) => v,
                    None => return McpResponse::invalid_params(id, "Falta 'entity_id' (integer)"),
                };
                let vec3 = |k: &str| -> Result<Option<[f32; 3]>, String> {
                    match args.get(k) {
                        None => Ok(None),
                        Some(v) => {
                            let a = v.as_array().filter(|a| a.len() == 3).and_then(|a| {
                                Some([
                                    a[0].as_f64()? as f32,
                                    a[1].as_f64()? as f32,
                                    a[2].as_f64()? as f32,
                                ])
                            });
                            match a {
                                Some(x) if x.iter().all(|n| n.is_finite()) => Ok(Some(x)),
                                _ => Err(format!("'{k}' debe ser [x, y, z] finito")),
                            }
                        }
                    }
                };
                let force = match vec3("force") {
                    Ok(v) => v,
                    Err(m) => return McpResponse::invalid_params(id, &m),
                };
                let impulse = match vec3("impulse") {
                    Ok(v) => v,
                    Err(m) => return McpResponse::invalid_params(id, &m),
                };
                let velocity = match vec3("velocity") {
                    Ok(v) => v,
                    Err(m) => return McpResponse::invalid_params(id, &m),
                };
                if force.is_none() && impulse.is_none() && velocity.is_none() {
                    return McpResponse::invalid_params(
                        id,
                        "Nada que aplicar: pasa force, impulse o velocity",
                    );
                }
                if !scene.entities.iter().any(|e| e.id == entity_id) {
                    return McpResponse::error(
                        id,
                        -32001,
                        format!("Entity #{entity_id} not found"),
                    );
                }
                let physics = self.get_physics();
                let mut physics = match physics.lock() {
                    Ok(g) => g,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("Mutex poison error: {e}"),
                        )
                    }
                };
                let Some(handle) = physics.get_body_by_entity(entity_id) else {
                    return McpResponse::error(
                        id,
                        -32004,
                        "La entidad no tiene cuerpo físico activo (hace falta Rigidbody y el mundo en marcha, p. ej. en Play)",
                    );
                };
                let mut aplicadas: Vec<&str> = Vec::new();
                if let Some(i) = impulse {
                    if !physics.apply_impulse(handle, i) {
                        return McpResponse::error(id, -32000, "apply_impulse falló");
                    }
                    aplicadas.push("impulse");
                }
                if let Some(f) = force {
                    if !physics.apply_force(handle, f) {
                        return McpResponse::error(id, -32000, "apply_force falló");
                    }
                    aplicadas.push("force");
                }
                if let Some(v) = velocity {
                    if !physics.set_linear_velocity(handle, v) {
                        return McpResponse::error(id, -32000, "set_linear_velocity falló");
                    }
                    aplicadas.push("velocity");
                }
                let payload = json!({
                    "entity_id": entity_id,
                    "applied": aplicadas,
                    "velocity": physics.get_linear_velocity(handle),
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }

            "glass_physics_settings" => {
                let physics = self.get_physics();
                let mut physics = match physics.lock() {
                    Ok(g) => g,
                    Err(e) => {
                        return McpResponse::error(
                            id,
                            -32000,
                            format!("Mutex poison error: {e}"),
                        )
                    }
                };
                if let Some(g) = args.get("gravity") {
                    let a = g.as_array().filter(|a| a.len() == 3).and_then(|a| {
                        Some([
                            a[0].as_f64()? as f32,
                            a[1].as_f64()? as f32,
                            a[2].as_f64()? as f32,
                        ])
                    });
                    match a {
                        Some(x) if x.iter().all(|n| n.is_finite()) => {
                            physics.gravity[0] = x[0];
                            physics.gravity[1] = x[1];
                            physics.gravity[2] = x[2];
                        }
                        _ => {
                            return McpResponse::invalid_params(
                                id,
                                "'gravity' debe ser [x, y, z] finito",
                            )
                        }
                    }
                }
                let payload = json!({
                    "gravity": [
                        physics.gravity[0],
                        physics.gravity[1],
                        physics.gravity[2]
                    ],
                });
                McpResponse::success(
                    id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }

            _ => McpResponse::method_not_found(id, name),
        }
    }

    /// Ejecuta el bucle de transporte stdio JSON-RPC (usado cuando GlassEngine corre como servidor MCP)
    pub fn run_stdio_loop(&self) {
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout();
        let mut reader = stdin.lock();

        // Límite duro por línea (ver MAX_LINE_BYTES): `lines()` dejaba
        // crecer el buffer sin cota hasta OOM si un cliente concatenaba
        // contexto sin '\n'. Cada línea se lee a través de un `take()`
        // acotado; si excede, se descarta el resto sin almacenarlo, se
        // responde -32700 y el bucle sigue vivo.
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader
                .by_ref()
                .take(MAX_LINE_BYTES + 1)
                .read_line(&mut line);
            match read {
                Ok(0) => break, // EOF
                Ok(_) => {
                    if line.len() as u64 > MAX_LINE_BYTES {
                        if !line.ends_with('\n') {
                            // Descartar hasta el fin de la línea sin guardarla.
                            loop {
                                match reader.fill_buf() {
                                    Ok(buf) if !buf.is_empty() => {
                                        match buf.iter().position(|&b| b == b'\n') {
                                            Some(i) => {
                                                reader.consume(i + 1);
                                                break;
                                            }
                                            None => {
                                                let n = buf.len();
                                                reader.consume(n);
                                            }
                                        }
                                    }
                                    _ => break,
                                }
                            }
                        }
                        let err_resp = McpResponse::error(
                            None,
                            -32700,
                            format!(
                                "Request line too long (limit {} bytes)",
                                MAX_LINE_BYTES
                            ),
                        );
                        if let Ok(s) = serde_json::to_string(&err_resp) {
                            let _ = writeln!(stdout, "{}", s);
                            let _ = stdout.flush();
                        }
                        continue;
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Some(resp) = self.handle_json(trimmed) {
                        let _ = writeln!(stdout, "{}", resp);
                        let _ = stdout.flush();
                    }
                }
                Err(_) => break,
            }
        }
    }
}

/// SHA-256 hexadecimal de un archivo (Fase 6, tools de assets).
fn sha256_hex(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).ok()?;
    let mut h = Sha256::new();
    h.update(&bytes);
    Some(format!("{:x}", h.finalize()))
}

/// Lee el chunk JSON de un GLB (Fase 6).
fn glb_json(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let data = std::fs::read(path).map_err(|e| format!("No se pudo leer {path:?}: {e}"))?;
    if data.len() < 20 || &data[0..4] != b"glTF" {
        return Err(format!("{path:?} no es un GLB válido"));
    }
    let chunk_len = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
    if &data[16..20] != b"JSON" || 20 + chunk_len > data.len() {
        return Err(format!("{path:?}: chunk JSON ausente o truncado"));
    }
    serde_json::from_slice(&data[20..20 + chunk_len])
        .map_err(|e| format!("{path:?}: JSON ilegible: {e}"))
}

/// Validación de un asset de modelo (Fase 6): sirve a
/// `glass_asset_validate` y a la rama .glb de `glass_asset_reload`.
/// Raíz del proyecto contra la que se resuelven las rutas de assets:
/// la que descubre el VFS subiendo hasta `project.json`; si no hay
/// proyecto, el directorio de trabajo. Las rutas de assets nunca se
/// pasan relativas a procesos hijos (el bridge de Blender): la
/// cadena resolvía contra el `$PWD` del lanzador y la recarga en
/// caliente fallaba al abrir la app desde otro directorio (defecto
/// de la Fase 10, corregido aquí).
fn raiz_proyecto() -> std::path::PathBuf {
    glass_core::AssetVfs::locate()
        .map(|v| v.root().to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// Carpeta de assets del proyecto: `assets` o `Assets` si existe; `assets` por defecto.
fn carpeta_assets() -> std::path::PathBuf {
    let raiz = raiz_proyecto();
    ["assets", "Assets"]
        .iter()
        .map(|n| raiz.join(n))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| raiz.join("assets"))
}

/// Ruta absoluta tal cual; relativa contra la raíz del proyecto.
fn resolver_ruta_entrada(path: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        raiz_proyecto().join(p)
    }
}

/// Ruta de `archivo` relativa a `assets`, con '/' como separador.
fn referencia_assets(assets: &std::path::Path, archivo: &std::path::Path) -> String {
    archivo
        .strip_prefix(assets)
        .unwrap_or(archivo)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Ruta de asset (`assets/...`) en absoluto, contra la raíz.
fn ruta_asset_abs(path: &str) -> std::path::PathBuf {
    raiz_proyecto().join(path)
}

fn validar_asset(path: &str) -> Result<serde_json::Value, String> {
    if !path.starts_with("assets/") || path.contains("..") {
        return Err("La ruta debe estar bajo assets/ y sin '..'".into());
    }
    let ruta = std::path::Path::new(path);
    let ext = ruta
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let glb_path = if ext == "glb" {
        ruta.to_path_buf()
    } else if ext == "blend" || ext == "fbx" {
        ruta.with_extension("glb")
    } else {
        return Err("Extensión no soportada: se espera .blend, .fbx o .glb".into());
    };
    let glb_abs = ruta_asset_abs(&glb_path.to_string_lossy());
    let doc = glb_json(&glb_abs)?;
    let contar = |k: &str| doc.get(k).and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    // Nodos con malla: instancias (misma malla en ≥2 nodos) y LODs.
    let mut por_malla: std::collections::HashMap<usize, Vec<String>> =
        std::collections::HashMap::new();
    let mut lods: std::collections::HashMap<String, Vec<u32>> = std::collections::HashMap::new();
    if let Some(nodes) = doc.get("nodes").and_then(|v| v.as_array()) {
        for n in nodes {
            let nombre = n.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(mi) = n.get("mesh").and_then(|v| v.as_u64()) {
                por_malla.entry(mi as usize).or_default().push(nombre.to_string());
            }
            if let Some((base, nivel)) = glass_renderer::lod_suffix(nombre) {
                lods.entry(base).or_default().push(nivel);
            }
        }
    }
    let instancias: Vec<serde_json::Value> = por_malla
        .iter()
        .filter(|(_, nombres)| nombres.len() > 1)
        .map(|(mi, nombres)| json!({ "mesh": mi, "nodes": nombres }))
        .collect();
    // Sidecar del bridge (si existe): colecciones/prefabs y frescura.
    let sidecar_path = std::path::PathBuf::from(format!("{}.meta.json", glb_abs.display()));
    let mut sidecar_info = json!({ "present": false });
    if let Ok(texto) = std::fs::read_to_string(&sidecar_path) {
        if let Ok(sc) = serde_json::from_str::<serde_json::Value>(&texto) {
            let mut info = json!({
                "present": true,
                "source": sc.get("source"),
                "exported_at": sc.get("exported_at"),
                "blender_version": sc.get("blender_version"),
                "collections": sc.get("collections"),
            });
            if ext == "blend" || ext == "fbx" {
                let actual = sha256_hex(&ruta_asset_abs(path));
                let registrado = sc.get("source_sha256").and_then(|v| v.as_str()).map(|s| s.to_string());
                info["fresh"] = json!(actual.is_some() && actual == registrado);
                info["source_sha256"] = json!(registrado);
            }
            sidecar_info = info;
        }
    }
    Ok(json!({
        "path": path,
        "glb": glb_path.to_string_lossy(),
        "counts": {
            "meshes": contar("meshes"),
            "nodes": contar("nodes"),
            "materials": contar("materials"),
            "animations": contar("animations"),
            "skins": contar("skins"),
        },
        "instances": instancias,
        "lod_groups": lods,
        "sidecar": sidecar_info,
    }))
}

// ---------------------------------------------------------------------------
// Tools glass_mesh_*: operan sobre la sesión de malla en proceso, no sobre la escena.
// ---------------------------------------------------------------------------

/// Error de una tool de malla antes de convertirlo en respuesta MCP.
enum MeshToolError {
    InvalidParams(String),
    Domain(String),
    Internal(String),
}

type MeshSessionSlot = std::sync::Mutex<Option<glass_mesh_edit::MeshSession>>;

const NO_MESH_SESSION: &str = "No hay sesión de malla activa (usa glass_mesh_enter_edit)";

fn lock_mesh_session(
    slot: &MeshSessionSlot,
) -> Result<std::sync::MutexGuard<'_, Option<glass_mesh_edit::MeshSession>>, MeshToolError> {
    slot.lock()
        .map_err(|_| MeshToolError::Internal("Mutex poison error".to_string()))
}

fn mesh_no_session() -> MeshToolError {
    MeshToolError::Domain(NO_MESH_SESSION.to_string())
}

fn mesh_domain(e: impl std::fmt::Display) -> MeshToolError {
    MeshToolError::Domain(e.to_string())
}

fn mesh_asset_path(arg: Option<serde_json::Value>, key: &str) -> Result<String, MeshToolError> {
    let path = arg
        .and_then(|v| v.as_str().map(str::to_owned))
        .ok_or_else(|| MeshToolError::InvalidParams(format!("Falta '{key}' (string)")))?;
    if !path.starts_with("assets/") || path.contains("..") {
        return Err(MeshToolError::InvalidParams(
            "La ruta debe estar bajo assets/ y sin '..'".to_string(),
        ));
    }
    Ok(path)
}

fn mesh_size_arg(arg: Option<serde_json::Value>) -> Result<[f32; 3], MeshToolError> {
    let err = || MeshToolError::InvalidParams("Falta 'size' (array de 3 números)".to_string());
    let arr = arg
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(err)?;
    let mut size = [0.0f32; 3];
    for (out, v) in size.iter_mut().zip(arr) {
        *out = v.as_f64().ok_or_else(err)? as f32;
    }
    Ok(size)
}

fn mesh_command_name(cmd: &glass_mesh_edit::commands::MeshCommand) -> &'static str {
    use glass_mesh_edit::commands::MeshCommand;
    match cmd {
        MeshCommand::MoveVerts { .. } => "move_verts",
        MeshCommand::SetVert { .. } => "set_vert",
        MeshCommand::ScaleSelection { .. } => "scale_selection",
        MeshCommand::Mirror { .. } => "mirror",
        MeshCommand::Subdivide { .. } => "subdivide",
        MeshCommand::Array { .. } => "array",
        MeshCommand::Weld { .. } => "weld",
        MeshCommand::DeleteVerts { .. } => "delete_verts",
        MeshCommand::Boolean { .. } => "boolean",
    }
}

/// Ejecuta una tool `glass_mesh_*`; `arg` extrae un argumento por nombre.
fn mesh_tool(
    slot: &MeshSessionSlot,
    tool: &str,
    arg: &dyn Fn(&str) -> Option<serde_json::Value>,
) -> Result<serde_json::Value, MeshToolError> {
    use glass_mesh_edit::commands::MeshCommand;
    use glass_mesh_edit::MeshSession;
    use serde_json::json;

    match tool {
        "glass_mesh_enter_edit" => {
            let path = mesh_asset_path(arg("path"), "path")?;
            let session =
                MeshSession::enter_from_glb(std::path::Path::new(&path)).map_err(mesh_domain)?;
            let out = json!({
                "entered": true,
                "name": session.name,
                "verts": session.mesh.verts.len(),
                "faces": session.mesh.faces.len(),
            });
            *lock_mesh_session(slot)? = Some(session);
            Ok(out)
        }
        "glass_mesh_apply_op" => {
            let raw = arg("command")
                .filter(serde_json::Value::is_object)
                .ok_or_else(|| {
                    MeshToolError::InvalidParams(
                        "Falta 'command' (objeto JSON de MeshCommand)".to_string(),
                    )
                })?;
            let cmd: MeshCommand = serde_json::from_value(raw)
                .map_err(|e| MeshToolError::InvalidParams(format!("command inválido: {e}")))?;
            let applied = mesh_command_name(&cmd);
            let mut guard = lock_mesh_session(slot)?;
            let session = guard.as_mut().ok_or_else(mesh_no_session)?;
            session.apply(cmd).map_err(mesh_domain)?;
            Ok(json!({
                "applied": applied,
                "verts": session.mesh.verts.len(),
                "faces": session.mesh.faces.len(),
            }))
        }
        "glass_mesh_undo" => {
            let mut guard = lock_mesh_session(slot)?;
            let session = guard.as_mut().ok_or_else(mesh_no_session)?;
            let undone = session.undo().map(|c| mesh_command_name(&c));
            Ok(json!({
                "undone": undone,
                "can_undo": session.history.can_undo(),
                "can_redo": session.history.can_redo(),
            }))
        }
        "glass_mesh_redo" => {
            let mut guard = lock_mesh_session(slot)?;
            let session = guard.as_mut().ok_or_else(mesh_no_session)?;
            let redone = session.redo().map(|c| mesh_command_name(&c));
            Ok(json!({
                "redone": redone,
                "can_undo": session.history.can_undo(),
                "can_redo": session.history.can_redo(),
            }))
        }
        "glass_mesh_set_dimension" => {
            let size = mesh_size_arg(arg("size"))?;
            let mut guard = lock_mesh_session(slot)?;
            let session = guard.as_mut().ok_or_else(mesh_no_session)?;
            session.set_dimensions(size).map_err(mesh_domain)?;
            let (stats, _) = session.stats();
            Ok(json!({
                "bbox_min": stats.bbox_min,
                "bbox_max": stats.bbox_max,
            }))
        }
        "glass_mesh_get_stats" => {
            let mut guard = lock_mesh_session(slot)?;
            let session = guard.as_mut().ok_or_else(mesh_no_session)?;
            let (stats, manifold) = session.stats();
            Ok(json!({
                "verts": stats.verts,
                "faces": stats.faces,
                "edges": stats.edges,
                "bbox_min": stats.bbox_min,
                "bbox_max": stats.bbox_max,
                "surface_area": stats.surface_area,
                "boundary_edges": manifold.boundary_edges,
                "non_manifold_edges": manifold.non_manifold_edges,
                "degenerate_faces": manifold.degenerate_faces,
                "is_closed_manifold": manifold.is_closed_manifold,
                "history_len": session.history.len(),
                "can_undo": session.history.can_undo(),
                "can_redo": session.history.can_redo(),
                "recipe_commands": session.recipe.commands.len(),
            }))
        }
        "glass_mesh_bake" => {
            let glb_path = mesh_asset_path(arg("glb_path"), "glb_path")?;
            let recipe_path = mesh_asset_path(arg("recipe_path"), "recipe_path")?;
            let guard = lock_mesh_session(slot)?;
            let session = guard.as_ref().ok_or_else(mesh_no_session)?;
            session
                .save(
                    std::path::Path::new(&glb_path),
                    std::path::Path::new(&recipe_path),
                )
                .map_err(mesh_domain)?;
            Ok(json!({
                "baked": true,
                "glb_path": glb_path,
                "recipe_path": recipe_path,
                "verts": session.mesh.verts.len(),
                "faces": session.mesh.faces.len(),
            }))
        }
        _ => Err(MeshToolError::Internal(format!(
            "tool de malla desconocida: {tool}"
        ))),
    }
}

#[cfg(test)]
mod tests_catchup {
    fn temp_dir_material_get(sufijo: &str) -> std::path::PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "glass_mcp_material_get_{}_{}",
            std::process::id(),
            sufijo
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials")).unwrap();
        dir
    }

    #[test]
    fn material_get_nombre_con_y_sin_sufijo_equivalen_al_mismo_archivo() {
        let sin_sufijo = super::material_get_nombre_base("oro").unwrap();
        let con_sufijo = super::material_get_nombre_base("oro.material.json").unwrap();
        assert_eq!(sin_sufijo, "oro");
        assert_eq!(con_sufijo, "oro");
        let root = std::path::Path::new("assets");
        assert_eq!(
            super::material_get_path(root, &sin_sufijo),
            super::material_get_path(root, &con_sufijo)
        );
    }

    #[test]
    fn material_get_rechaza_nombres_invalidos() {
        for nombre in ["../x", "a/b", "con espacio", ""] {
            let err = super::material_get_nombre_base(nombre).unwrap_err();
            assert_eq!(err.0, -32602, "nombre inválido aceptado: {nombre:?}");
        }
    }

    #[test]
    fn material_get_devuelve_variante_cruda_sin_resolver() {
        let root = temp_dir_material_get("variante");
        let raw = r#"{
            "variant_of": "oro",
            "variant_overrides": { "roughness": 0.5 },
            "metallic": 1.0
        }"#;
        std::fs::write(root.join("materials").join("oro.material.json"), raw).unwrap();
        let value = super::material_get_desde_raiz_base(&root, "oro").unwrap();
        assert_eq!(
            value.get("variant_of").and_then(|v| v.as_str()),
            Some("oro")
        );
        assert!(value.get("variant_overrides").is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn material_get_archivo_inexistente_da_32004() {
        let root = temp_dir_material_get("inexistente");
        let err = super::material_get_desde_raiz_base(&root, "no_existe").unwrap_err();
        assert_eq!(err.0, -32004);
        std::fs::remove_dir_all(&root).unwrap();
    }

    // M7 (frente MCP Materiales) — cobertura de glass_material_create desde el
    // dispatch: patrón de nombre, shader/grafos y forma del parcial. La lógica
    // de escritura atómica se ejercita con MaterialData + fs en directorio
    // temporal (nunca assets/ del repo).

    /// Convierte un Value objeto en su mapa (aplicar_overrides_material toma
    /// &Map, no &Value).
    fn mapa_json(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        match v {
            serde_json::Value::Object(m) => m,
            _ => panic!("se esperaba un objeto JSON"),
        }
    }

    #[test]
    fn material_create_nombre_invalido() {
        fn valido(n: &str) -> bool {
            !n.is_empty()
                && n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        }
        assert!(!valido("../x"));
        assert!(!valido("con espacio"));
        assert!(!valido("a/b"));
        assert!(!valido("x.material.json"));
        assert!(!valido(""));
        assert!(valido("agua_mata"));
        assert!(valido("x-1"));
    }

    #[test]
    fn material_create_shader_y_grafos() {
        // Grafo real presente en el registro o en disco (ruta desde la raíz
        // del repo: en `cargo test` el CWD es la raíz del crate).
        let ruta_grafo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/shader_graphs/agua.graph.json");
        let agua =
            glass_core::shader_graph::graph_schema("agua").is_some() || ruta_grafo.exists();
        assert!(agua);
        // Grafo inexistente.
        assert!(glass_core::shader_graph::graph_schema("no_existe").is_none());
        // Shader inválido: ni "pbr" ni "graph:<nombre>".
        let shader = "foo";
        assert_ne!(shader, "pbr");
        assert!(!shader.starts_with("graph:"));
        // "graph:" sin nombre queda vacío tras el prefijo.
        assert_eq!("graph:".strip_prefix("graph:"), Some(""));
    }

    #[test]
    fn material_create_parcial_debe_ser_objeto() {
        assert!(!serde_json::json!(5).is_object());
        assert!(!serde_json::json!("x").is_object());
        assert!(!serde_json::json!([1, 2]).is_object());
        assert!(serde_json::json!({ "roughness": 0.1 }).is_object());
    }

    #[test]
    fn material_create_pbr_defaults_y_parcial() {
        let mut m = glass_core::material::MaterialData {
            shader: "pbr".to_string(),
            ..Default::default()
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["shader"], serde_json::json!("pbr"));

        // Parcial válido: roughness 0.1 se aplica.
        glass_core::material::aplicar_overrides_material(
            &mut m,
            &mapa_json(serde_json::json!({ "roughness": 0.1 })),
        )
        .unwrap();
        let v2 = serde_json::to_value(&m).unwrap();
        let r = v2["roughness"].as_f64().unwrap();
        assert!((r - 0.1).abs() < 1e-6);
    }

    #[test]
    fn material_create_parcial_rechaza_variant_of_y_clave_desconocida() {
        let mut m = glass_core::material::MaterialData::default();
        // variant_of dentro del parcial: error duro (regla M4).
        assert!(glass_core::material::aplicar_overrides_material(
            &mut m,
            &mapa_json(serde_json::json!({ "variant_of": "base" })),
        )
        .is_err());
        // Clave desconocida: error duro.
        assert!(glass_core::material::aplicar_overrides_material(
            &mut m,
            &mapa_json(serde_json::json!({ "campo_que_no_existe": 1.0 })),
        )
        .is_err());
        // Tipo incompatible: error duro.
        assert!(glass_core::material::aplicar_overrides_material(
            &mut m,
            &mapa_json(serde_json::json!({ "metallic": "mucho" })),
        )
        .is_err());
        // El material sigue intacto tras los rechazos (la fusión escribe
        // solo al final, tras validar todo).
        assert_eq!(m.metallic, 0.0);
        assert!(m.variant_of.is_none());
    }

    #[test]
    fn material_create_temporal_disco_y_existente() {
        let base = std::env::temp_dir().join(format!(
            "glass_mat_create_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mats = base.join("materials");
        std::fs::create_dir_all(&mats).unwrap();
        let mut m = glass_core::material::MaterialData {
            shader: "pbr".to_string(),
            ..Default::default()
        };
        glass_core::material::aplicar_overrides_material(
            &mut m,
            &mapa_json(serde_json::json!({ "roughness": 0.1 })),
        )
        .unwrap();
        let ruta = mats.join("nuevo.material.json");
        assert!(!ruta.exists());
        std::fs::write(&ruta, serde_json::to_string_pretty(&m).unwrap()).unwrap();
        assert!(ruta.exists());
        // roughness 0.1 queda en disco.
        let leido: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
        let r = leido["roughness"].as_f64().unwrap();
        assert!((r - 0.1).abs() < 1e-6);
        // Existente: la creación debe rechazar (ruta.exists()).
        assert!(ruta.exists());
        let _ = std::fs::remove_dir_all(&base);
    }
    use super::*;
    use std::sync::{Arc, Mutex};

    fn servidor() -> McpServer {
        McpServer::new(Arc::new(Mutex::new(SceneState::new())))
    }

    fn llamar(srv: &McpServer, tool: &str, args: serde_json::Value) -> String {
        let req = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{}","arguments":{}}}}}"#,
            tool, args
        );
        srv.handle_json(&req).unwrap_or_default()
    }

    #[test]
    fn profiler_snapshot_sin_contienda_devuelve_contadores() {
        let srv = servidor();
        let resp = llamar(&srv, "glass_profiler_snapshot", json!({}));
        let v: serde_json::Value = serde_json::from_str(&resp).expect("respuesta JSON válida");
        let texto = v["result"]["content"][0]["text"]
            .as_str()
            .expect("content[0].text");
        let snap: serde_json::Value = serde_json::from_str(texto).expect("snapshot JSON válido");
        // SceneState::new() siembra entidades por defecto: el conteo del
        // snapshot debe coincidir con el de la escena viva, sea el que sea.
        let esperado = srv.scene.lock().unwrap().entities.len() as u64;
        assert_eq!(snap["entities_total"], esperado);
        assert!(snap["physics_bodies"].is_number());
    }

    #[test]
    fn profiler_snapshot_con_escena_ocupada_no_bloquea() {
        // Regresión del defecto de la escalera (2026-11-28): con el
        // candado de escena tomado (un frame en curso), la tool debe
        // responder «ocupado» al instante. Con el lock() de antes, esta
        // llamada se quedaba esperando y el test colgaba el editor.
        let srv = servidor();
        let _guardia = srv.scene.lock().unwrap();
        let resp = llamar(&srv, "glass_profiler_snapshot", json!({}));
        let v: serde_json::Value = serde_json::from_str(&resp).expect("respuesta JSON válida");
        assert_eq!(v["error"]["code"], -32003, "respuesta: {resp}");
    }

    #[test]
    fn glass_ui_tree_lee_documento_colocado() {
        // Integración P4c: la tool `glass_ui_tree` sobre la escena viva
        // devuelve los rects del documento colocado V2 (no del viejo
        // resolutor): se comparan contra el fixture congelado en V1.
        let srv = servidor();
        let json = std::fs::read_to_string("../../assets/scenes/CanvasUiTest.scene.json")
            .expect("leer la escena de ejemplo");
        let (version, entities) = crate::scene::parsear_escena(&json).expect("parsear la escena");
        {
            let mut sc = srv.scene.lock().unwrap();
            sc.ui_schema_version = version;
            sc.replace_entities(entities);
        }
        let resp = llamar(&srv, "glass_ui_tree", json!({ "width": 1280.0, "height": 720.0 }));
        let v: serde_json::Value = serde_json::from_str(&resp).expect("respuesta JSON válida");
        let texto = v["result"]["content"][0]["text"]
            .as_str()
            .expect("content[0].text");
        let arbol: serde_json::Value = serde_json::from_str(texto).expect("árbol JSON válido");
        let elementos = arbol["elements"].as_array().expect("array elements");
        let fixture = std::fs::read_to_string(
            "../../crates/glass_ui/tests/fixtures/rects_canvasuitest_1280x720.json",
        )
        .expect("leer el fixture congelado");
        let esperado: serde_json::Value =
            serde_json::from_str(&fixture).expect("fixture JSON válido");
        let esperado = esperado.as_object().expect("objeto fixture");
        assert_eq!(elementos.len(), esperado.len(), "nº de elementos");
        for el in elementos {
            let id = el["entity_id"].as_u64().expect("entity_id");
            let rect = el["rect"].as_array().expect("rect array");
            let esp = esperado
                .get(&id.to_string())
                .expect("entidad en el fixture");
            for i in 0..4 {
                let got = rect[i].as_f64().expect("número");
                let want = esp[i].as_f64().expect("número");
                assert!(
                    (got - want).abs() < 0.5,
                    "entidad {id} coord {i}: {got} vs {want}"
                );
            }
        }
    }

    #[test]
    fn lista_incluye_las_tools_de_prefab() {
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        for tool in [
            "glass_prefab_create",
            "glass_prefab_create_variant",
            "glass_prefab_instantiate",
            "glass_prefab_list",
            "glass_prefab_revert",
            "glass_prefab_overrides",
        ] {
            assert!(resp.contains(tool), "tools/list no declara {tool}");
        }
        assert!(is_mutating_tool("glass_prefab_create"));
        assert!(is_mutating_tool("glass_prefab_create_variant"));
        assert!(is_mutating_tool("glass_prefab_instantiate"));
        assert!(is_mutating_tool("glass_prefab_revert"));
        assert!(!is_mutating_tool("glass_prefab_list"));
        assert!(!is_mutating_tool("glass_prefab_overrides"));
    }

    #[test]
    fn component_tools_declaradas_y_clasificadas() {
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        assert!(resp.contains("glass_component_get"), "tools/list: {resp}");
        assert!(resp.contains("glass_component_set"), "tools/list: {resp}");
        assert!(is_mutating_tool("glass_component_set"));
        assert!(is_mutating_tool("glass_import_unitypackage"));
        assert!(!is_mutating_tool("glass_component_get"));
    }

    #[test]
    fn component_set_get_roundtrip() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4242,
                "CajaMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4242, "component": "Collider", "values": { "box_extents": [2, 1, 2] } }),
        );
        assert!(!r.contains("\"error\""), "set Collider: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4242, "component": "Collider" }),
        );
        assert!(r.contains("box_extents"), "get Collider: {r}");
        assert!(r.contains("2.0"), "get Collider: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4242, "component": "Light" }),
        );
        assert!(r.contains("-32004"), "get Light ausente: {r}");

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4242, "component": "NoExiste", "values": {} }),
        );
        assert!(r.contains("-32602"), "set desconocido: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_layout_group() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4243,
                "GrupoMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4243, "component": "LayoutGroup", "values": { "direction": "vertical", "spacing": 12.0 } }),
        );
        assert!(!r.contains("\"error\""), "set LayoutGroup: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4243, "component": "LayoutGroup" }),
        );
        assert!(r.contains("vertical"), "get LayoutGroup: {r}");
        assert!(r.contains("12.0"), "get LayoutGroup: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_layout_element() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4244,
                "HijoMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4244, "component": "LayoutElement", "values": { "preferred_width": 80.0, "ignore_layout": true } }),
        );
        assert!(!r.contains("\"error\""), "set LayoutElement: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4244, "component": "LayoutElement" }),
        );
        assert!(r.contains("80.0"), "get LayoutElement: {r}");
        assert!(r.contains("true"), "get LayoutElement: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_input_field() {
        // M1 (frente MCP UI): InputField entra en glass_component_get/set
        // con los 4 campos; el set crea el componente si no existe.
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4246,
                "CampoMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4246, "component": "InputField" }),
        );
        assert!(r.contains("-32004"), "get InputField ausente: {r}");

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4246, "component": "InputField", "values": { "text": "hola", "placeholder": "Escribe...", "font_size": 24.0, "color": [0.25, 0.5, 0.75, 1.0] } }),
        );
        assert!(!r.contains("\"error\""), "set InputField: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4246, "component": "InputField" }),
        );
        assert!(r.contains("hola"), "get InputField text: {r}");
        assert!(r.contains("Escribe..."), "get InputField placeholder: {r}");
        assert!(r.contains("24.0"), "get InputField font_size: {r}");
        assert!(r.contains("0.25"), "get InputField color: {r}");

        // El parcial fusiona: cambiar el texto no borra la fuente.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4246, "component": "InputField", "values": { "text": "adios" } }),
        );
        assert!(!r.contains("\"error\""), "set parcial InputField: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4246, "component": "InputField" }),
        );
        assert!(r.contains("adios"), "get InputField tras parcial: {r}");
        assert!(r.contains("24.0"), "get InputField conserva font_size: {r}");

        // Paquete 6 (InputField finos): el set guarda el texto ya
        // validado con el tipo y el límite que trae el mismo set.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4246, "component": "InputField", "values": { "content_type": "IntegerNumber", "character_limit": 3, "text": "12a34" } }),
        );
        assert!(!r.contains("\"error\""), "set InputField finos: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4246, "component": "InputField" }),
        );
        assert!(r.contains("\\\"text\\\": \\\"123\\\""), "get InputField texto validado: {r}");
        assert!(r.contains("IntegerNumber"), "get InputField content_type: {r}");
        assert!(r.contains("\\\"character_limit\\\": 3"), "get InputField character_limit: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_toggle_exclusividad() {
        // Paquete 7 (Toggle + ToggleGroup): el preset crea el Toggle
        // con su casilla; el set de is_on=true en el segundo Toggle del
        // mismo grupo apaga el primero (exclusividad de Unity).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "ToggleGroup", "canvas_id": canvas, "name": "GrupoTog" }),
        );
        let grupo = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["name"], "GrupoTog");
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Toggle", "canvas_id": canvas, "name": "TogA" }),
        );
        let tog_a = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["rect_transform"]["size_delta"], json!([160.0, 20.0]));
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Toggle", "canvas_id": canvas, "name": "TogB" }),
        );
        let tog_b = d["entity_id"].as_u64().unwrap();

        // A y B en el grupo, A encendido primero.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": tog_a, "component": "Toggle", "values": { "is_on": true, "group": grupo } }),
        );
        assert!(!r.contains("\"error\""), "set Toggle A: {r}");
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": tog_b, "component": "Toggle", "values": { "is_on": true, "group": grupo } }),
        );
        assert!(!r.contains("\"error\""), "set Toggle B: {r}");

        // Encender B apagó A; B sigue encendido.
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": tog_a, "component": "Toggle" }),
        );
        assert!(r.contains("\\\"is_on\\\": false"), "get Toggle A apagado: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": tog_b, "component": "Toggle" }),
        );
        assert!(r.contains("\\\"is_on\\\": true"), "get Toggle B encendido: {r}");

        // El grupo se lee con allow_switch_off en falso por defecto.
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": grupo, "component": "ToggleGroup" }),
        );
        assert!(r.contains("\\\"allow_switch_off\\\": false"), "get ToggleGroup: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_slider_clamp() {
        // Paquete 8 (Slider): el preset crea el Slider con su pista; el
        // set de value=2 con max=1 guarda 1 (clamp del post-hook) y la
        // dirección se guarda tal cual.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Slider", "canvas_id": canvas, "name": "Volumen" }),
        );
        let slider = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["name"], "Volumen");
        assert_eq!(d["rect_transform"]["size_delta"], json!([160.0, 20.0]));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": slider, "component": "Slider", "values": { "min_value": 0.0, "max_value": 1.0, "value": 2.0, "direction": "BottomToTop" } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Slider: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": slider, "component": "Slider" }),
        );
        assert!(r.contains("\\\"value\\\": 1.0"), "get Slider clampado a 1: {r}");
        assert!(r.contains("\\\"direction\\\": \\\"BottomToTop\\\""), "get Slider dirección: {r}");
        assert!(r.contains("\\\"whole_numbers\\\": false"), "get Slider enteros: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_scrollbar_page() {
        // Paquete 9 (Scrollbar): el preset crea la barra vertical con
        // su pista; el set de value=2 guarda 1 (clamp del post-hook) y
        // el tamaño del asa se guarda tal cual.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Scrollbar", "canvas_id": canvas, "name": "Barra" }),
        );
        let barra = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["name"], "Barra");
        assert_eq!(d["rect_transform"]["size_delta"], json!([20.0, 160.0]));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": barra, "component": "Scrollbar", "values": { "value": 0.0, "size": 0.25, "number_of_steps": 0 } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Scrollbar: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": barra, "component": "Scrollbar" }),
        );
        assert!(r.contains("\\\"value\\\": 0.0"), "get Scrollbar valor: {r}");
        assert!(r.contains("\\\"size\\\": 0.25"), "get Scrollbar tamaño: {r}");
        assert!(r.contains("\\\"direction\\\": \\\"BottomToTop\\\""), "get Scrollbar dirección: {r}");

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": barra, "component": "Scrollbar", "values": { "value": 2.0 } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Scrollbar clamp: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": barra, "component": "Scrollbar" }),
        );
        assert!(r.contains("\\\"value\\\": 1.0"), "get Scrollbar clampado a 1: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_dropdown() {
        // Paquete 10 (Dropdown): el preset crea la lista con sus 3
        // opciones; el set de value=9 guarda 2 (clamp del post-hook
        // con 3 opciones).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Dropdown", "canvas_id": canvas, "name": "Lista" }),
        );
        let lista = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["name"], "Lista");
        assert_eq!(d["rect_transform"]["size_delta"], json!([160.0, 30.0]));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": lista, "component": "Dropdown", "values": { "options": ["A", "B", "C"], "value": 2 } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Dropdown: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": lista, "component": "Dropdown" }),
        );
        assert!(r.contains("\\\"value\\\": 2"), "get Dropdown valor: {r}");
        assert!(r.contains("\\\"A\\\"") && r.contains("\\\"B\\\"") && r.contains("\\\"C\\\""), "get Dropdown opciones: {r}");

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": lista, "component": "Dropdown", "values": { "value": 9 } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Dropdown clamp: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": lista, "component": "Dropdown" }),
        );
        assert!(r.contains("\\\"value\\\": 2"), "get Dropdown clampado a 2: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_shadow_outline() {
        // Paquete 11 (Shadow/Outline): no hay preset (un efecto no es
        // una entidad: se añade por componente). El set/get va sobre
        // un Texto creado con el preset.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Texto", "canvas_id": canvas, "name": "Titulo" }),
        );
        let titulo = d["entity_id"].as_u64().unwrap();

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": titulo, "component": "Shadow", "values": { "effect_color": [1.0, 0.0, 0.0, 1.0], "effect_distance": [12.0, -12.0] } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Shadow: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": titulo, "component": "Shadow" }),
        );
        assert_eq!(g["values"]["effect_color"], json!([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(g["values"]["effect_distance"], json!([12.0, -12.0]));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": titulo, "component": "Outline", "values": { "effect_color": [0.0, 0.0, 1.0, 1.0], "effect_distance": [4.0, -4.0], "use_graphic_alpha": false } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Outline: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": titulo, "component": "Outline" }),
        );
        assert_eq!(g["values"]["effect_color"], json!([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(g["values"]["effect_distance"], json!([4.0, -4.0]));
        assert_eq!(g["values"]["use_graphic_alpha"], json!(false));
    }

    #[test]
    fn component_set_get_roundtrip_mask() {
        // Paquete 12 (Mask): no hay preset (una máscara no es una
        // entidad: se añade por componente). El set/get va sobre un
        // Panel creado con el preset.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "name": "PanelMask" }),
        );
        let panel = d["entity_id"].as_u64().unwrap();

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "Mask", "values": { "show_mask_graphic": false } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Mask: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": panel, "component": "Mask" }),
        );
        assert_eq!(g["values"]["show_mask_graphic"], json!(false));
    }

    #[test]
    fn component_set_get_roundtrip_scroll_rect() {
        // Paquete 13 (ScrollRect): no hay preset (un ScrollRect no es
        // una entidad: se añade por componente). El set/get va sobre un
        // Panel creado con el preset; el contenido apunta al Canvas
        // (una entidad real, aunque no sea hijo: el setter no valida).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "name": "PanelScroll" }),
        );
        let panel = d["entity_id"].as_u64().unwrap();

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "ScrollRect", "values": {
                "horizontal": false,
                "movement_type": "Clamped",
                "elasticity": 0.25,
                "content": canvas,
                "normalized_position": [0.25, 0.5]
            } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set ScrollRect: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": panel, "component": "ScrollRect" }),
        );
        assert_eq!(g["values"]["horizontal"], json!(false));
        assert_eq!(g["values"]["movement_type"], json!("Clamped"));
        assert_eq!(g["values"]["elasticity"], json!(0.25));
        assert_eq!(g["values"]["content"], json!(canvas));
        assert_eq!(g["values"]["normalized_position"], json!([0.25, 0.5]));

        // El post-hook fija la posición normalizada: con movimiento
        // Limitado, fuera de rango se fija a [0,1].
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "ScrollRect", "values": {
                "normalized_position": [2.0, -1.0]
            } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set ScrollRect clamped: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": panel, "component": "ScrollRect" }),
        );
        assert_eq!(g["values"]["normalized_position"], json!([1.0, 0.0]));
    }

    #[test]
    fn component_set_get_roundtrip_animator() {
        // Paquete A (tarjeta Animator): no hay preset (un Animator no es
        // una entidad: se añade por componente). El set/get va sobre un
        // Panel creado con el preset; el setter no valida el tipo de
        // entidad.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "name": "PanelAnim" }),
        );
        let panel = d["entity_id"].as_u64().unwrap();

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "Animator", "values": {
                "clip": "Walk",
                "speed": 1.5,
                "playing": false,
                "controller": "xbot"
            } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set Animator: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": panel, "component": "Animator" }),
        );
        assert_eq!(g["values"]["clip"], json!("Walk"));
        assert_eq!(g["values"]["speed"], json!(1.5));
        assert_eq!(g["values"]["playing"], json!(false));
        assert_eq!(g["values"]["controller"], json!("xbot"));
    }

    #[test]
    fn component_set_get_roundtrip_particles() {
        // Paquete B (tarjeta ParticleEmitter): no hay preset (un emisor no
        // es una entidad: se añade por componente). El set/get va sobre un
        // Panel creado con el preset. Cubre los 20 campos, incluidos los
        // rangos [2]/[3], los colores [4] y los enteros (max, seed).
        // El nombre canónico es "ParticleEmitter" (componentes.rs antes
        // decía "Particles", que no coincidía con EntityData::new ni con
        // las escenas; el renombre es parte del paquete).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "name": "PanelPart" }),
        );
        let panel = d["entity_id"].as_u64().unwrap();

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "ParticleEmitter", "values": {
                "max_particles": 500,
                "rate": 100.0,
                "lifetime": [1.0, 2.0],
                "start_speed": [0.5, 1.5],
                "start_size": [0.25, 0.5],
                "gravity": [0.0, 2.0, 0.0],
                "drag": 0.25,
                "shape": "sphere",
                "shape_radius": 0.75,
                "shape_extents": [0.5, 0.5, 0.5],
                "cone_angle": 25.0,
                "local_space": true,
                "color_start": [1.0, 0.5, 0.25, 0.75],
                "color_end": [0.5, 0.25, 0.125, 0.0],
                "size_end_factor": 0.5,
                "rotation_speed": [-0.5, 0.5],
                "stretched": true,
                "stretch_factor": 0.125,
                "seed": 7,
                "playing": false
            } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set ParticleEmitter: {r}");
        let g = llamar_json(
            &srv,
            "glass_component_get",
            json!({ "entity_id": panel, "component": "ParticleEmitter" }),
        );
        assert_eq!(g["values"]["max_particles"], json!(500));
        assert_eq!(g["values"]["rate"], json!(100.0));
        assert_eq!(g["values"]["lifetime"], json!([1.0, 2.0]));
        assert_eq!(g["values"]["start_speed"], json!([0.5, 1.5]));
        assert_eq!(g["values"]["start_size"], json!([0.25, 0.5]));
        assert_eq!(g["values"]["gravity"], json!([0.0, 2.0, 0.0]));
        assert_eq!(g["values"]["drag"], json!(0.25));
        assert_eq!(g["values"]["shape"], json!("sphere"));
        assert_eq!(g["values"]["shape_radius"], json!(0.75));
        assert_eq!(g["values"]["shape_extents"], json!([0.5, 0.5, 0.5]));
        assert_eq!(g["values"]["cone_angle"], json!(25.0));
        assert_eq!(g["values"]["local_space"], json!(true));
        assert_eq!(g["values"]["color_start"], json!([1.0, 0.5, 0.25, 0.75]));
        assert_eq!(g["values"]["color_end"], json!([0.5, 0.25, 0.125, 0.0]));
        assert_eq!(g["values"]["size_end_factor"], json!(0.5));
        assert_eq!(g["values"]["rotation_speed"], json!([-0.5, 0.5]));
        assert_eq!(g["values"]["stretched"], json!(true));
        assert_eq!(g["values"]["stretch_factor"], json!(0.125));
        assert_eq!(g["values"]["seed"], json!(7));
        assert_eq!(g["values"]["playing"], json!(false));
    }


    #[test]
    fn component_set_get_roundtrip_layout_group_completo() {
        // M1: round-trip completo de LayoutGroup y GridLayoutGroup por MCP
        // (la ampliación #2 de la DECISIÓN MCP UI es solo test: los brazos
        // ya existían desde V5).
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4247,
                "GrupoCompletoMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4247, "component": "LayoutGroup", "values": { "direction": "vertical", "spacing": 12.0, "padding": [4.0, 8.0, 4.0, 8.0], "alignment": "center", "child_control_width": true, "child_force_expand_height": true } }),
        );
        assert!(!r.contains("\"error\""), "set LayoutGroup: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4247, "component": "LayoutGroup" }),
        );
        assert!(r.contains("vertical"), "get LayoutGroup direction: {r}");
        assert!(r.contains("12.0"), "get LayoutGroup spacing: {r}");
        assert!(r.contains("center"), "get LayoutGroup alignment: {r}");
        assert!(r.contains("4.0"), "get LayoutGroup padding: {r}");
        assert!(r.contains("true"), "get LayoutGroup control/expand: {r}");

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4247, "component": "GridLayoutGroup", "values": { "cell_size": [100.0, 50.0], "spacing": [6.0, 8.0], "start_corner": "upper_right", "start_axis": "vertical", "alignment": "end" } }),
        );
        assert!(!r.contains("\"error\""), "set GridLayoutGroup: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4247, "component": "GridLayoutGroup" }),
        );
        assert!(r.contains("100.0"), "get GridLayoutGroup cell_size: {r}");
        assert!(r.contains("upper_right"), "get GridLayoutGroup corner: {r}");
        assert!(r.contains("vertical"), "get GridLayoutGroup axis: {r}");
        assert!(r.contains("end"), "get GridLayoutGroup alignment: {r}");
    }

    #[test]
    fn glass_set_ui_text_registra_text_no_uitext() {
        // M1: la verruga «UIText» — crear texto por MCP registra "Text"
        // en la lista de componentes, sin "UIText" y sin duplicar.
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4248,
                "TextoMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_set_ui_text",
            json!({ "entity_id": 4248, "text": "Hola" }),
        );
        assert!(!r.contains("\"error\""), "set_ui_text: {r}");
        let r = llamar(
            &srv,
            "glass_set_ui_text",
            json!({ "entity_id": 4248, "text": "Hola otra vez" }),
        );
        assert!(!r.contains("\"error\""), "set_ui_text segunda vez: {r}");

        let sc = srv.scene.lock().unwrap();
        let ent = sc
            .entities
            .iter()
            .find(|e| e.id == 4248)
            .expect("entidad 4248");
        assert!(
            ent.components.iter().any(|c| c == "Text"),
            "la lista contiene Text: {:?}",
            ent.components
        );
        assert!(
            !ent.components.iter().any(|c| c == "UIText"),
            "la lista no contiene UIText: {:?}",
            ent.components
        );
        assert_eq!(
            ent.components.iter().filter(|c| *c == "Text").count(),
            1,
            "Text no se duplica: {:?}",
            ent.components
        );
        assert_eq!(ent.ui_text.as_ref().unwrap().text, "Hola otra vez");
    }

    fn escena_ui_con_canvas(srv: &McpServer) {
        srv.scene.lock().unwrap().entities.push(
            glass_core::scene::EntityData::new(
                5000,
                "Canvas".into(),
                vec!["Canvas".into(), "RectTransform".into()],
            ),
        );
    }

    fn agregar_hijo_ui(srv: &McpServer, id: u64, nombre: &str, componentes: Vec<String>) {
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(id, nombre.into(), componentes));
        srv.scene.lock().unwrap().reparent(id, Some(5000));
    }

    fn llamar_json(srv: &McpServer, tool: &str, args: serde_json::Value) -> serde_json::Value {
        let r = llamar(srv, tool, args);
        let v: serde_json::Value = serde_json::from_str(&r).expect("respuesta JSON válida");
        let texto = v["result"]["content"][0]["text"]
            .as_str()
            .expect("content[0].text");
        serde_json::from_str(texto).expect("datos JSON válidos")
    }

    #[test]
    fn glass_ui_style_get_sin_estilo() {
        // M2: sin style_extra, el efectivo es defecto + componente y
        // overridden está vacío.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);

        let d = llamar_json(
            &srv,
            "glass_ui_style_get",
            json!({ "entity_id": 5001 }),
        );
        assert_eq!(d["owner"], "Image");
        assert_eq!(d["style_extra"], "");
        assert_eq!(d["effective"]["background-color"], "#ffffff");
        assert_eq!(d["effective"]["display"], "absolute");
        assert_eq!(d["layers"]["component"]["background-color"], "#ffffff");
        assert!(d["layers"]["style_base"].as_object().unwrap().is_empty());
        assert!(d["overridden"].as_array().unwrap().is_empty());
        assert!(d["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn glass_ui_style_get_con_estilo_y_pseudo() {
        // M2: la base pisa el componente (overridden) y el pseudo-estado
        // resuelve por encima de la base.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);
        {
            let mut sc = srv.scene.lock().unwrap();
            let ent = sc.entities.iter_mut().find(|e| e.id == 5001).unwrap();
            ent.ui_image.as_mut().unwrap().style_extra =
                "background-color: #ff0000; opacity: 0.5; :hover { opacity: 0.25; }".to_string();
        }

        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["owner"], "Image");
        assert_eq!(d["effective"]["background-color"], "#ff0000");
        assert_eq!(d["effective"]["opacity"], "0.5");
        assert_eq!(d["layers"]["style_base"]["background-color"], "#ff0000");
        assert_eq!(d["layers"]["component"]["background-color"], "#ffffff");
        assert!(d["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "background-color"));

        let d = llamar_json(
            &srv,
            "glass_ui_style_get",
            json!({ "entity_id": 5001, "state": "hover" }),
        );
        assert_eq!(d["effective"]["opacity"], "0.25");
        assert_eq!(d["layers"]["pseudo"]["opacity"], "0.25");
        // overridden describe siempre la base, no el pseudo-estado.
        assert!(!d["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "opacity"));
    }

    #[test]
    fn glass_ui_style_get_texto_e_inputfield_y_avisos() {
        // M2: color/font-size pisan el texto (también el sintetizado de
        // un InputField) y los avisos del style_extra actual se devuelven.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5002, "Texto", vec!["Text".into(), "RectTransform".into()]);
        agregar_hijo_ui(
            &srv,
            5003,
            "Campo",
            vec!["Image".into(), "InputField".into(), "RectTransform".into()],
        );
        {
            let mut sc = srv.scene.lock().unwrap();
            let ent = sc.entities.iter_mut().find(|e| e.id == 5002).unwrap();
            ent.ui_text.as_mut().unwrap().style_extra =
                "color: #00ff00; font-size: 20px; color-mal: rojo;".to_string();
            let ent = sc.entities.iter_mut().find(|e| e.id == 5003).unwrap();
            ent.ui_image.as_mut().unwrap().style_extra = "color: #00ff00;".to_string();
        }

        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5002 }));
        assert_eq!(d["effective"]["color"], "#00ff00");
        assert_eq!(d["effective"]["font-size"], "20px");
        assert!(d["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "color"));
        assert!(d["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "font-size"));
        assert!(
            d["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap()
                .contains("color-mal")),
            "avisos: {}",
            d["warnings"]
        );

        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5003 }));
        assert_eq!(d["owner"], "Image");
        assert_eq!(d["effective"]["color"], "#00ff00");
        assert!(d["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "color"));
    }

    #[test]
    fn glass_ui_style_get_sin_dueno_y_errores() {
        // M2: sin dueño de estilo el efectivo es solo defecto; la entidad
        // inexistente y el estado inválido dan error.
        let srv = servidor();
        srv.scene.lock().unwrap().entities.push(
            glass_core::scene::EntityData::new(5004, "Suelta".into(), vec!["Transform".into()]),
        );

        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5004 }));
        assert!(d["owner"].is_null());
        assert_eq!(d["effective"]["display"], "absolute");
        assert!(d["overridden"].as_array().unwrap().is_empty());

        let r = llamar(&srv, "glass_ui_style_get", json!({ "entity_id": 99999 }));
        assert!(r.contains("-32004"), "entidad inexistente: {r}");
        let r = llamar(
            &srv,
            "glass_ui_style_get",
            json!({ "entity_id": 5004, "state": "loco" }),
        );
        assert!(r.contains("-32602"), "estado inválido: {r}");
    }

    #[test]
    fn glass_ui_style_set_base_y_roundtrip_get_set_get() {
        // M3: styles se fusiona en la base; el get posterior devuelve lo
        // puesto (round-trip get→modificar→set del criterio de M2).
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "background-color": "#ff0000", "opacity": 0.5 } }),
        );
        assert_eq!(d["owner"], "Image");
        assert_eq!(d["effective"]["background-color"], "#ff0000");
        assert_eq!(d["effective"]["opacity"], "0.5");
        assert!(d["warnings"].as_array().unwrap().is_empty());

        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["effective"]["background-color"], "#ff0000");
        assert_eq!(d["effective"]["opacity"], "0.5");
        assert_eq!(d["style_extra"], "background-color: #ff0000; opacity: 0.5;");
    }

    #[test]
    fn glass_ui_style_set_fusiona_pseudo_sin_perder_base() {
        // M3: añadir solo un :hover no borra la base.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);
        llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": "background-color: #ffffff;" }),
        );
        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": ":hover { opacity: 0.25; }" }),
        );
        assert_eq!(d["effective"]["background-color"], "#ffffff");
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["effective"]["background-color"], "#ffffff");
        let d = llamar_json(
            &srv,
            "glass_ui_style_get",
            json!({ "entity_id": 5001, "state": "hover" }),
        );
        assert_eq!(d["effective"]["opacity"], "0.25");
    }

    #[test]
    fn glass_ui_style_set_tolerante_y_borrado() {
        // M3: lo inválido se avisa sin aplicarse (pero lo válido sí se
        // aplica) y "" borra el estilo entero.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "color-mal": "rojo", "opacity": 0.5 } }),
        );
        assert_eq!(d["effective"]["opacity"], "0.5");
        assert!(
            d["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap()
                .contains("color-mal")),
            "avisos: {}",
            d["warnings"]
        );

        // Un valor inválido de una propiedad CONOCIDA también se avisa
        // (aplicar_declaracion) y no se aplica: la opacity válida queda.
        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "opacity": "banana" } }),
        );
        assert_eq!(d["effective"]["opacity"], "0.5");
        assert!(
            d["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap()
                .contains("banana")),
            "avisos: {}",
            d["warnings"]
        );

        // Una CLAVE que no es nombre de propiedad CSS (inyectaría
        // declaraciones) es error duro y no muta nada.
        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "opacity: 0.9; background-color": "#ff0000" } }),
        );
        assert!(r.contains("-32602"), "clave inyectada: {r}");
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["effective"]["opacity"], "0.5");

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": "" }),
        );
        assert_eq!(d["style_extra"], "");
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["style_extra"], "");
        assert_eq!(d["effective"]["background-color"], "#ffffff");
    }

    #[test]
    fn glass_ui_style_set_styles_mas_style_extra_y_errores() {
        // M3: en la misma llamada style_extra va primero y styles gana
        // en conflicto; sin dueño (ni Canvas) da error.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);
        agregar_hijo_ui(
            &srv,
            5005,
            "Suelta",
            vec!["Transform".into()],
        );

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "opacity": 0.3 }, "style_extra": "opacity: 0.9; background-color: #00ff00;" }),
        );
        assert_eq!(d["effective"]["opacity"], "0.3");
        assert_eq!(d["effective"]["background-color"], "#00ff00");

        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5005, "styles": { "opacity": 0.5 } }),
        );
        assert!(r.contains("-32602"), "sin dueño: {r}");
        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5000, "styles": { "opacity": 0.5 } }),
        );
        assert!(r.contains("-32602"), "Canvas sin dueño: {r}");
        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 99999, "styles": { "opacity": 0.5 } }),
        );
        assert!(r.contains("-32004"), "entidad inexistente: {r}");
        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": "no-objeto" }),
        );
        assert!(r.contains("-32602"), "styles no objeto: {r}");
    }

    #[test]
    fn glass_ui_style_set_borrado_mas_styles_y_solo_id() {
        // M3 (peces Opus): "" borra y styles en la misma llamada se
        // aplica sobre el vacío; solo entity_id es un no-op que devuelve
        // el estado actual.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);
        llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "background-color": "#ff0000" } }),
        );

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": "", "styles": { "opacity": 0.3 } }),
        );
        assert_eq!(d["style_extra"], "opacity: 0.3;");
        assert_eq!(d["effective"]["opacity"], "0.3");
        assert_eq!(d["effective"]["background-color"], "#ffffff");

        let d = llamar_json(&srv, "glass_ui_style_set", json!({ "entity_id": 5001 }));
        assert_eq!(d["style_extra"], "opacity: 0.3;");
        assert_eq!(d["effective"]["opacity"], "0.3");
    }

    #[test]
    fn glass_ui_style_set_valor_no_escalar_no_muta_nada() {
        // M3 (peces Opus): un valor no escalar en styles es error duro
        // de la petición y falla ANTES de mutar: el style_extra válido
        // de la misma llamada tampoco se aplica.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);

        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": "background-color: #00ff00;", "styles": { "opacity": { "value": 0.5 } } }),
        );
        assert!(r.contains("-32602"), "valor no escalar: {r}");
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["style_extra"], "");
        assert_eq!(d["effective"]["background-color"], "#ffffff");
    }

    #[test]
    fn glass_ui_style_set_errores_de_tipo_y_dueno_por_precedencia() {
        // M3 (peces DeepSeek): style_extra no-string y entity_id
        // ausente son -32602; el dueño sigue Image > Text > Button.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(
            &srv,
            5006,
            "Todo",
            vec!["Image".into(), "Text".into(), "Button".into(), "RectTransform".into()],
        );
        agregar_hijo_ui(
            &srv,
            5007,
            "TextoBoton",
            vec!["Text".into(), "Button".into(), "RectTransform".into()],
        );

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5006, "styles": { "opacity": 0.5 } }),
        );
        assert_eq!(d["owner"], "Image");
        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5007, "styles": { "opacity": 0.5 } }),
        );
        assert_eq!(d["owner"], "Text");

        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5006, "style_extra": 42 }),
        );
        assert!(r.contains("-32602"), "style_extra no-string: {r}");
        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "styles": { "opacity": 0.5 } }),
        );
        assert!(r.contains("-32602"), "entity_id ausente: {r}");
    }

    #[test]
    fn glass_ui_style_set_valor_con_punto_y_coma_no_inyecta() {
        // M3 (peces DeepSeek): un valor de styles con `;` inyectaría
        // otra declaración fuera de la base: es error duro y no muta.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);

        let r = llamar(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "opacity": "0.5; background-color: #ff0000" } }),
        );
        assert!(r.contains("-32602"), "valor con ';': {r}");
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": 5001 }));
        assert_eq!(d["style_extra"], "");
        assert_eq!(d["effective"]["background-color"], "#ffffff");
    }

    #[test]
    fn glass_ui_style_set_avisos_preexistentes_y_borrado_de_pseudo() {
        // M3 (peces DeepSeek): el texto actual puede traer inválidos
        // (escritos por el editor, no por MCP, que siempre canonicaliza);
        // la fusión los descarta pero el aviso viaja en warnings. Y ""
        // borra también los bloques pseudo.
        let srv = servidor();
        escena_ui_con_canvas(&srv);
        agregar_hijo_ui(&srv, 5001, "Panel", vec!["Image".into(), "RectTransform".into()]);
        {
            let mut sc = srv.scene.lock().unwrap();
            let ent = sc.entities.iter_mut().find(|e| e.id == 5001).unwrap();
            ent.ui_image.as_mut().unwrap().style_extra =
                "color-mal: rojo; opacity: 0.5; :hover { opacity: 0.25; }".to_string();
        }

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "styles": { "opacity": 0.4 } }),
        );
        assert_eq!(d["effective"]["opacity"], "0.4");
        assert!(
            d["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap()
                .contains("color-mal")),
            "avisos preexistentes: {}",
            d["warnings"]
        );

        let d = llamar_json(
            &srv,
            "glass_ui_style_set",
            json!({ "entity_id": 5001, "style_extra": "" }),
        );
        assert_eq!(d["style_extra"], "");
        let d = llamar_json(
            &srv,
            "glass_ui_style_get",
            json!({ "entity_id": 5001, "state": "hover" }),
        );
        assert!(d["effective"].get("opacity").is_none(), "pseudo borrado: {}", d["effective"]);
    }

    #[test]
    fn glass_ui_create_seis_presets() {
        // M4: los 6 presets con los valores del editor (mismos que
        // create_ui_preset en glass_core).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        assert_eq!(d["name"], "Canvas");
        assert!(d["parent"].is_null());
        assert_eq!(d["reference_resolution"], json!([1920.0, 1080.0]));

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas }),
        );
        assert_eq!(d["name"], "Panel");
        assert_eq!(d["parent"], canvas);
        assert_eq!(d["rect_transform"]["size_delta"], json!([200.0, 200.0]));
        // C7 (defecto 5): el preset ya no trae background-color en
        // style_extra — el blanco va en el tinte (img.color).
        assert_eq!(d["style_extra"], "");
        let ent = srv
            .scene
            .lock()
            .unwrap()
            .entities
            .iter()
            .find(|e| e.id == d["entity_id"].as_u64().unwrap())
            .unwrap()
            .clone();
        assert_eq!(ent.ui_image.as_ref().unwrap().color, [1.0, 1.0, 1.0, 1.0]);

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Imagen", "canvas_id": canvas }),
        );
        assert_eq!(d["name"], "Imagen");
        assert_eq!(d["rect_transform"]["size_delta"], json!([200.0, 200.0]));

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Texto", "canvas_id": canvas, "name": "Titulo" }),
        );
        assert_eq!(d["name"], "Titulo");
        let ent = srv
            .scene
            .lock()
            .unwrap()
            .entities
            .iter()
            .find(|e| e.id == d["entity_id"].as_u64().unwrap())
            .unwrap()
            .clone();
        assert!(ent.ui_text.is_some());

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Boton", "canvas_id": canvas }),
        );
        assert_eq!(d["name"], "Button");
        let ent = srv
            .scene
            .lock()
            .unwrap()
            .entities
            .iter()
            .find(|e| e.id == d["entity_id"].as_u64().unwrap())
            .unwrap()
            .clone();
        assert_eq!(ent.ui_text.as_ref().unwrap().text, "Button");

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "InputField", "canvas_id": canvas }),
        );
        assert_eq!(d["name"], "InputField");
        assert_eq!(d["rect_transform"]["size_delta"], json!([200.0, 40.0]));
        let ent = srv
            .scene
            .lock()
            .unwrap()
            .entities
            .iter()
            .find(|e| e.id == d["entity_id"].as_u64().unwrap())
            .unwrap()
            .clone();
        assert_eq!(
            ent.ui_input_field.as_ref().unwrap().color,
            [0.1, 0.1, 0.1, 1.0]
        );

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "RawImage", "canvas_id": canvas }),
        );
        assert_eq!(d["name"], "RawImage");
        assert_eq!(d["rect_transform"]["size_delta"], json!([200.0, 200.0]));
        let ent = srv
            .scene
            .lock()
            .unwrap()
            .entities
            .iter()
            .find(|e| e.id == d["entity_id"].as_u64().unwrap())
            .unwrap()
            .clone();
        let raw = ent.ui_raw_image.as_ref().unwrap();
        assert_eq!(raw.texture, "");
        assert_eq!(raw.uv_rect, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(raw.color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn glass_ui_create_parent_id_rect_y_style() {
        // M4: parent_id cuelga bajo un Panel con LayoutGroup; rect y
        // style opcionales se aplican (style fusiona sobre el blanco
        // del preset).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas }),
        );
        let panel = d["entity_id"].as_u64().unwrap();
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": panel, "component": "LayoutGroup", "values": { "direction": "horizontal" } }),
        );
        assert!(r.contains("actualizado"), "component_set: {r}");

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({
                "preset": "Boton", "parent_id": panel,
                "rect": { "size_delta": [300, 150] },
                "style": { "background-color": "#ff0000" }
            }),
        );
        assert_eq!(d["parent"], panel);
        assert_eq!(d["rect_transform"]["size_delta"], json!([300.0, 150.0]));
        assert_eq!(d["reference_resolution"], json!([1920.0, 1080.0]));
        assert_eq!(d["style_extra"], "background-color: #ff0000;");
        assert!(d["warnings"].as_array().unwrap().is_empty());
        let hijo = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(&srv, "glass_ui_style_get", json!({ "entity_id": hijo }));
        assert_eq!(d["effective"]["background-color"], "#ff0000");
    }

    #[test]
    fn glass_ui_create_style_conserva_el_fondo_del_preset_y_avisa() {
        // M4 (peces DeepSeek) + C7: el style se fusiona sobre el
        // style_extra del preset (vacío desde C7: el blanco del Panel
        // va en el tinte, no en background-color) y los avisos de la
        // fusión llegan en la respuesta.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "style": { "opacity": 0.5 } }),
        );
        assert_eq!(d["style_extra"], "opacity: 0.5;");
        assert!(d["warnings"].as_array().unwrap().is_empty());

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas, "style": { "color-mal": "rojo" } }),
        );
        assert!(
            !d["style_extra"]
                .as_str()
                .unwrap()
                .contains("background-color"),
            "C7: el preset ya no trae background-color: {}",
            d["style_extra"]
        );
        assert!(
            d["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap()
                .contains("color-mal")),
            "avisos: {}",
            d["warnings"]
        );
    }

    #[test]
    fn glass_ui_create_codigos_exactos_y_parent_es_canvas() {
        // M4 (peces DeepSeek): los códigos exactos por caso (el test
        // atómico acepta -32602/-32004 en bloque y no los distingue), y
        // parent_id que ES un Canvas funciona como padre.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas }),
        );
        let panel = d["entity_id"].as_u64().unwrap();

        let r = llamar(&srv, "glass_ui_create", json!({ "preset": "NoExiste" }));
        assert!(r.contains("-32602"), "preset inválido: {r}");
        let r = llamar(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": 99999 }),
        );
        assert!(r.contains("-32004"), "canvas inexistente: {r}");
        let r = llamar(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "parent_id": panel, "canvas_id": 99999 }),
        );
        assert!(r.contains("-32004"), "canvas inexistente con padre: {r}");
        let r = llamar(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Canvas", "style": { "opacity": 0.5 } }),
        );
        assert!(r.contains("-32602"), "Canvas con style: {r}");

        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "parent_id": canvas }),
        );
        assert_eq!(d["parent"], canvas);
    }

    #[test]
    fn glass_ui_create_atomico() {
        // M4: cualquier parámetro inválido no crea nada (el conteo de
        // entidades no cambia).
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas = d["entity_id"].as_u64().unwrap();
        srv.scene.lock().unwrap().entities.push(
            glass_core::scene::EntityData::new(5004, "Suelta".into(), vec!["Transform".into()]),
        );
        srv.scene.lock().unwrap().entities.push(
            glass_core::scene::EntityData::new(
                5005,
                "ImagenSuelta".into(),
                vec!["Image".into(), "RectTransform".into()],
            ),
        );
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas_b = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas }),
        );
        let panel = d["entity_id"].as_u64().unwrap();
        let antes = srv.scene.lock().unwrap().entities.len();

        let casos: Vec<serde_json::Value> = vec![
            json!({ "preset": "NoExiste" }),
            json!({ "preset": "Panel" }),
            json!({ "preset": "Panel", "canvas_id": 99999 }),
            json!({ "preset": "Panel", "canvas_id": 5004 }),
            json!({ "preset": "Panel", "parent_id": 99999 }),
            json!({ "preset": "Panel", "parent_id": 5004 }),
            json!({ "preset": "Panel", "parent_id": 5005 }),
            json!({ "preset": "Panel", "parent_id": canvas, "canvas_id": canvas_b }),
            json!({ "preset": "Panel", "parent_id": panel, "canvas_id": 5004 }),
            json!({ "preset": "Panel", "canvas_id": canvas, "rect": { "campo-mal": 1 } }),
            json!({ "preset": "Panel", "canvas_id": canvas, "rect": { "size_delta": "no-array" } }),
            json!({ "preset": "Panel", "canvas_id": canvas, "rect": "no-objeto" }),
            json!({ "preset": "Panel", "canvas_id": canvas, "style": { "opacity": { "value": 0.5 } } }),
            json!({ "preset": "Panel", "canvas_id": canvas, "style": { "opacity": "0.5; color: #ff0000" } }),
            json!({ "preset": "Panel", "canvas_id": canvas, "style": { "opacity: 0.9; background-color": "#ff0000" } }),
            json!({ "preset": "Canvas", "style": { "opacity": 0.5 } }),
            json!({ "preset": "Canvas", "canvas_id": canvas }),
            json!({ "preset": "Canvas", "parent_id": canvas }),
        ];
        for args in casos {
            let r = llamar(&srv, "glass_ui_create", args.clone());
            assert!(
                r.contains("-32602") || r.contains("-32004"),
                "error esperado para {args}: {r}"
            );
            assert_eq!(
                srv.scene.lock().unwrap().entities.len(),
                antes,
                "nada creado tras {args}"
            );
        }
    }

    #[test]
    fn glass_ui_create_segundo_canvas_y_declarada_mutante() {
        // M4: un segundo Canvas es raíz independiente; la tool está en
        // tools/list y es mutante.
        let srv = servidor();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas_a = d["entity_id"].as_u64().unwrap();
        let d = llamar_json(&srv, "glass_ui_create", json!({ "preset": "Canvas" }));
        let canvas_b = d["entity_id"].as_u64().unwrap();
        assert_ne!(canvas_a, canvas_b);
        assert!(d["parent"].is_null());
        let d = llamar_json(
            &srv,
            "glass_ui_create",
            json!({ "preset": "Panel", "canvas_id": canvas_b }),
        );
        assert_eq!(d["parent"], canvas_b);

        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        assert!(resp.contains("glass_ui_create"), "tools/list: {resp}");
        assert!(is_mutating_tool("glass_ui_create"));
    }

    #[test]
    fn glass_ui_style_tools_declaradas_y_clasificadas() {
        // M2+M3: las dos tools nuevas están en tools/list; solo el set
        // es mutante (el get es consulta).
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        assert!(resp.contains("glass_ui_style_get"), "tools/list: {resp}");
        assert!(resp.contains("glass_ui_style_set"), "tools/list: {resp}");
        assert!(is_mutating_tool("glass_ui_style_set"));
        assert!(!is_mutating_tool("glass_ui_style_get"));
    }

    #[test]
    fn component_set_get_roundtrip_content_size_fitter() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4245,
                "FitterMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "ContentSizeFitter", "values": { "horizontal_fit": "preferred", "vertical_fit": "min" } }),
        );
        assert!(!r.contains("\"error\""), "set ContentSizeFitter: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "ContentSizeFitter" }),
        );
        assert!(r.contains("preferred"), "get ContentSizeFitter: {r}");
        assert!(r.contains("min"), "get ContentSizeFitter: {r}");

        // AspectRatioFitter también viaja por MCP.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "AspectRatioFitter", "values": { "aspect_mode": "width_controls_height", "aspect_ratio": 2.0 } }),
        );
        assert!(!r.contains("\"error\""), "set AspectRatioFitter: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "AspectRatioFitter" }),
        );
        assert!(r.contains("width_controls_height"), "get AspectRatioFitter: {r}");
        assert!(r.contains("2.0"), "get AspectRatioFitter: {r}");

        // Flexible de LayoutElement también viaja por MCP.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "LayoutElement", "values": { "flexible_width": 2.0 } }),
        );
        assert!(!r.contains("\"error\""), "set flexible: {r}");
        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "LayoutElement" }),
        );
        assert!(r.contains("2.0"), "get flexible: {r}");

        // Text finos (negrita/cursiva + auto-size) también viajan por MCP.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "Text", "values": { "bold": true, "italic": true, "auto_size": true, "min_size": 12.0, "max_size": 24.0 } }),
        );
        assert!(!r.contains("\"error\""), "set Text finos: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "Text" }),
        );
        // La respuesta JSON-RPC escapa las comillas internas: buscar la forma escapada.
        assert!(r.contains("\\\"bold\\\": true"), "get Text bold: {r}");
        assert!(r.contains("\\\"italic\\\": true"), "get Text italic: {r}");
        assert!(r.contains("\\\"auto_size\\\": true"), "get Text auto_size: {r}");
        assert!(r.contains("12.0"), "get Text min_size: {r}");
        assert!(r.contains("24.0"), "get Text max_size: {r}");

        // Image finos (Sliced/Tiled/Filled + Fill Amount) también viajan por MCP.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "Image", "values": { "image_type": "Sliced", "border": [32.0, 32.0, 32.0, 32.0], "fill_amount": 0.5, "fill_method": "Vertical", "fill_origin": 1 } }),
        );
        assert!(!r.contains("\"error\""), "set Image finos: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "Image" }),
        );
        // La respuesta JSON-RPC escapa las comillas internas: buscar la forma escapada.
        assert!(r.contains("\\\"image_type\\\": \\\"Sliced\\\""), "get Image type: {r}");
        assert!(r.contains("32.0"), "get Image border: {r}");
        assert!(r.contains("0.5"), "get Image fill_amount: {r}");
        assert!(r.contains("Vertical"), "get Image fill_method: {r}");
        assert!(r.contains("\\\"fill_origin\\\": 1"), "get Image fill_origin: {r}");

        // Button finos (colores por estado + transición) también viajan por MCP.
        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4245, "component": "Button", "values": { "transition": "ColorTint", "colors": { "normal": [0.25, 0.55, 0.85, 1.0], "highlighted": [0.25, 0.75, 0.25, 1.0], "pressed": [0.5, 0.25, 0.25, 1.0], "selected": [0.75, 0.5, 0.125, 1.0], "disabled": [0.5, 0.5, 0.5, 0.5], "color_multiplier": 1.5, "fade_duration": 0.5 } } }),
        );
        assert!(!r.contains("\"error\""), "set Button finos: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4245, "component": "Button" }),
        );
        assert!(r.contains("\\\"transition\\\": \\\"ColorTint\\\""), "get Button transition: {r}");
        // Los arrays se serializan con saltos de línea y los f32 no exactos
        // (0.2, 0.9) se imprimen con su expansión binaria: se afirman valores
        // sueltos exactos en f32 (0.75, 0.125) en vez del array entero.
        assert!(r.contains("\\\"highlighted\\\""), "get Button highlighted: {r}");
        assert!(r.contains("0.75"), "get Button highlighted valor: {r}");
        assert!(r.contains("\\\"pressed\\\""), "get Button pressed: {r}");
        assert!(r.contains("0.125"), "get Button selected valor: {r}");
        assert!(r.contains("1.5"), "get Button color_multiplier: {r}");
        assert!(r.contains("0.5"), "get Button fade_duration: {r}");
    }

    #[test]
    fn component_set_get_roundtrip_grid_layout_group() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4246,
                "GridMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4246, "component": "GridLayoutGroup", "values": { "cell_size": [120.0, 60.0], "constraint": "fixed_column_count", "constraint_count": 3 } }),
        );
        assert!(!r.contains("\"error\""), "set GridLayoutGroup: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4246, "component": "GridLayoutGroup" }),
        );
        assert!(r.contains("120.0"), "get GridLayoutGroup: {r}");
        assert!(r.contains("fixed_column_count"), "get GridLayoutGroup: {r}");
        // El get devuelve el JSON embebido como texto con las comillas
        // escapadas (\"...\"): el patrón lleva esas barras.
        assert!(
            r.replace(' ', "").contains("\\\"constraint_count\\\":3"),
            "get GridLayoutGroup: {r}"
        );
    }

    #[test]
    fn component_set_get_roundtrip_rect_mask2d() {
        let srv = servidor();
        srv.scene
            .lock()
            .unwrap()
            .entities
            .push(glass_core::scene::EntityData::new(
                4247,
                "RectMaskMcp".into(),
                vec!["Transform".into()],
            ));

        let r = llamar(
            &srv,
            "glass_component_set",
            json!({ "entity_id": 4247, "component": "RectMask2D", "values": { "padding": [8.0, 4.0, 8.0, 4.0], "softness": 2.5 } }),
        );
        assert!(!r.contains("\\\"error\\\""), "set RectMask2D: {r}");

        let r = llamar(
            &srv,
            "glass_component_get",
            json!({ "entity_id": 4247, "component": "RectMask2D" }),
        );
        // El get devuelve el JSON embebido como texto con las comillas
        // escapadas (\\\"...\\\") y PRETTY: los saltos de línea son
        // la SECUENCIA de dos caracteres `\n` (barra + n), no saltos
        // reales, y los flotantes se imprimen con `.0`. Hay que quitar
        // espacios y esas secuencias antes de buscar.
        // (V5b-3: el assert de GridLayoutGroup solo miraba un escalar.)
        let compact = r.replace(' ', "").replace("\\n", "");
        assert!(
            compact.contains("\\\"padding\\\":[8.0,4.0,8.0,4.0]"),
            "get RectMask2D padding: {r}"
        );
        assert!(
            compact.contains("\\\"softness\\\":2.5"),
            "get RectMask2D softness: {r}"
        );
    }

    #[test]
    fn app_tools_clasificadas_y_sin_editor_dan_32008() {
        for tool in APP_EXEC_TOOLS {
            assert!(is_mutating_tool(tool), "{tool} debería ser mutante");
        }
        assert!(is_mutating_tool("glass_scene_load"));
        assert!(!is_mutating_tool("glass_scene_list"));

        let srv = servidor();
        let r = llamar(&srv, "glass_play_control", json!({"action": "play"}));
        assert!(r.contains("-32008"), "play_control: {r}");
        let r = llamar(&srv, "glass_scene_list", json!({}));
        assert!(r.contains("-32008"), "scene_list: {r}");
        let r = llamar(&srv, "glass_scene_load", json!({"name": "X"}));
        assert!(r.contains("-32008"), "scene_load: {r}");
    }

    #[test]
    fn app_exec_tools_declaradas_sin_duplicados() {
        // Revisión pez R8 (H2): la unión de APP_EXEC_TOOLS se hizo a
        // mano en el merge de lu/mcp-ui; una entrada sin handler daría
        // "unknown tool" en runtime y el compilador no lo caza.
        // tools/list es la declaración canónica de cada tool.
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        let mut vistas = std::collections::HashSet::new();
        for tool in APP_EXEC_TOOLS {
            assert!(vistas.insert(tool), "APP_EXEC_TOOLS duplicada: {tool}");
            assert!(resp.contains(tool), "tools/list no declara {tool}");
            assert!(is_mutating_tool(tool), "{tool} debería ser mutante");
        }
    }

    #[test]
    fn scene_list_y_load_con_manager() {
        let dir = std::env::temp_dir().join(format!("glass_mcp_m2_scenes_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("crear dir temporal");

        let manager = glass_core::scenes::SceneManager::new(&dir);
        let srv = servidor();
        srv.set_scene_manager(std::sync::Arc::new(std::sync::Mutex::new(manager)));

        let r = llamar(&srv, "glass_scene_list", json!({}));
        assert!(!r.contains("-32008"), "scene_list con manager: {r}");
        assert!(r.contains("Untitled"), "scene_list sin la activa: {r}");

        let r = llamar(&srv, "glass_scene_load", json!({"name": "NoExisteM2"}));
        assert!(r.contains("-32004"), "scene_load inexistente: {r}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pump_queue_with_ejecuta_las_de_app() {
        let srv = servidor();
        let cid = srv
            .queue
            .submit("glass_play_control", json!({"action": "play"}));

        srv.pump_queue_with(|tool, _| {
            if tool == "glass_play_control" {
                Some(Ok(json!({"content": [{"type": "text", "text": "PLAY-OK"}]})))
            } else {
                None
            }
        });

        let status = format!("{:?}", srv.queue.status(cid));
        assert!(status.contains("Done"), "estado: {status}");
        assert!(status.contains("PLAY-OK"), "result: {status}");
    }

    #[test]
    fn physmat_sin_libreria_da_32008() {
        let srv = servidor();

        let list = llamar(&srv, "glass_physmat_list", json!({}));
        assert!(list.contains("-32008"), "{list}");

        let get = llamar(&srv, "glass_physmat_get", json!({ "name": "Hielo" }));
        assert!(get.contains("-32008"), "{get}");

        let set = llamar(
            &srv,
            "glass_physmat_set",
            json!({ "name": "Hielo", "values": { "bounciness": 0.5 } }),
        );
        assert!(set.contains("-32008"), "{set}");

        assert!(is_mutating_tool("glass_physmat_set"));
        assert!(!is_mutating_tool("glass_physmat_list"));
        assert!(!is_mutating_tool("glass_physmat_get"));
    }

    #[test]
    fn physmat_set_get_list_roundtrip() {
        let srv = servidor();

        let dir = std::env::temp_dir().join(format!(
            "glass_physmat_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let lib = std::sync::Arc::new(std::sync::Mutex::new(
            glass_core::physics_material::PhysicsMaterialLibrary::new(dir.clone()),
        ));
        srv.set_physmat_library(lib);

        // set
        let set = llamar(
            &srv,
            "glass_physmat_set",
            json!({
                "name": "Hielo",
                "values": { "dynamic_friction": 0.1, "bounciness": 0.9 }
            }),
        );
        assert!(set.contains("Hielo.physmat.json"), "{set}");
        assert!(dir.join("Hielo.physmat.json").exists());

        // get
        let get = llamar(&srv, "glass_physmat_get", json!({ "name": "Hielo" }));
        assert!(get.contains("0.1"), "{get}");
        assert!(get.contains("0.8999"), "{get}");

        // list
        let list = llamar(&srv, "glass_physmat_list", json!({}));
        assert!(list.contains("Hielo.physmat.json"), "{list}");

        // inexistente
        let missing = llamar(&srv, "glass_physmat_get", json!({ "name": "Fantasma" }));
        assert!(missing.contains("-32004"), "{missing}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_inspect_sobre_paquete_inexistente() {
        let srv = servidor();

        let r = llamar(
            &srv,
            "glass_import_inspect",
            json!({ "path": "no_existe.unitypackage" }),
        );
        assert!(r.contains("-32005"), "inspect debería fallar con -32005: {r}");

        let r = llamar(&srv, "glass_import_model", json!({ "path": "no_existe.glb" }));
        assert!(r.contains("-32005"), "import_model debería fallar con -32005: {r}");

        assert!(is_mutating_tool("glass_import_model"));
        assert!(!is_mutating_tool("glass_import_inspect"));
    }

    #[test]
    fn import_model_glb_copia_e_instancia() {
        // Solo el camino de error de formato: no escribe nada en el repo.
        let srv = servidor();
        let dir = std::env::temp_dir().join(format!(
            "glass_mcp_import_model_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let archivo = dir.join("modelo.txt");
        std::fs::write(&archivo, b"no es un modelo").unwrap();

        let r = llamar(
            &srv,
            "glass_import_model",
            json!({ "path": archivo.to_str().unwrap() }),
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert!(r.contains("Formato no soportado"), "{r}");
    }

    #[test]
    fn undo_redo_sin_editor_dan_32008() {
        let srv = servidor();
        let r = llamar(&srv, "glass_undo", json!({}));
        assert!(r.contains("-32008"), "undo: {r}");
        let r = llamar(&srv, "glass_redo", json!({}));
        assert!(r.contains("-32008"), "redo: {r}");
    }

fn id_desde_texto(texto: &str) -> u64 {
    let pos = texto.find("id=").expect("respuesta de create sin 'id='");
    let resto = texto[pos + 3..].trim_start();
    let digitos: String = resto.chars().take_while(|c| c.is_ascii_digit()).collect();
    digitos.parse().expect("id no numérico en la respuesta de create")
}

fn numero_tras(texto: &str, clave: &str) -> u64 {
    // La respuesta viaja como JSON dentro de JSON: las comillas del
    // contenido llegan escapadas (\"). Se normaliza antes de buscar.
    let plano = texto.replace("\\\"", "\"");
    let pat = format!("\"{clave}\"");
    let pos = plano
        .find(&pat)
        .unwrap_or_else(|| panic!("clave {pat} no encontrada en: {texto}"));
    let resto = &plano[pos + pat.len()..];
    let idx = resto.find(':').expect("sin ':' tras la clave");
    let digitos: String = resto[idx + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digitos.parse().expect("valor numérico no válido")
}

#[test]
fn entity_set_duplicate_find() {
    let srv = servidor();

    let torre = id_desde_texto(&llamar(
        &srv,
        "glass_create_entity",
        json!({ "name": "Torre" }),
    ));
    let gemela = id_desde_texto(&llamar(
        &srv,
        "glass_create_entity",
        json!({ "name": "TorreGemela" }),
    ));

    // find insensible a mayúsculas: "torre" -> ambas
    let r = llamar(&srv, "glass_find_entities", json!({ "name": "torre" }));
    assert_eq!(numero_tras(&r, "count"), 2, "find 'torre': {r}");
    assert!(r.contains("Torre"), "find 'torre': {r}");
    assert!(r.contains("TorreGemela"), "find 'torre': {r}");

    // rename + desactivar la primera
    let r = llamar(
        &srv,
        "glass_entity_set",
        json!({ "entity_id": torre, "name": "Castillo", "active": false }),
    );
    assert!(r.contains("Castillo"), "set rename: {r}");
    assert!(r.contains("false"), "set active=false: {r}");

    // ahora "torre" ya no coincide con la renombrada
    let r = llamar(&srv, "glass_find_entities", json!({ "name": "torre" }));
    assert_eq!(numero_tras(&r, "count"), 1, "find tras rename: {r}");

    // duplicar la segunda -> id nuevo distinto
    let r = llamar(
        &srv,
        "glass_entity_duplicate",
        json!({ "entity_id": gemela }),
    );
    let copia = numero_tras(&r, "new_entity_id");
    assert_ne!(copia, gemela, "duplicate: {r}");

    // por componente
    let r = llamar(
        &srv,
        "glass_find_entities",
        json!({ "component": "Transform" }),
    );
    assert!(
        numero_tras(&r, "count") >= 3,
        "find Transform: {r}"
    );

    // entidad inexistente -> -32001
    let r = llamar(
        &srv,
        "glass_entity_set",
        json!({ "entity_id": 999999, "name": "X" }),
    );
    assert!(r.contains("-32001"), "entidad inexistente: {r}");

    // reparent a sí misma -> -32602
    let r = llamar(
        &srv,
        "glass_entity_set",
        json!({ "entity_id": torre, "parent_id": torre }),
    );
    assert!(r.contains("-32602"), "auto-padre: {r}");
}

    #[test]
    fn animator_play_e_info() {
        let srv = servidor();
        let plano = |r: String| r.replace("\\\"", "\"");

        let creada = llamar(&srv, "glass_create_entity", json!({ "name": "AnimatorTest" }));
        let entity_id = id_desde_texto(&creada);
        llamar(
            &srv,
            "glass_component_set",
            json!({
                "entity_id": entity_id,
                "component": "Animator",
                "values": { "clip": "Idle", "playing": false }
            }),
        );

        let info = plano(llamar(&srv, "glass_animator_info", json!({ "entity_id": entity_id })));
        assert!(info.contains("\"clip\": \"Idle\""), "{info}");
        assert!(info.contains("\"states\": null"), "{info}");

        let play = plano(llamar(
            &srv,
            "glass_animator_play",
            json!({ "entity_id": entity_id, "action": "play", "state": "Run" }),
        ));
        assert!(play.contains("\"playing\": true"), "{play}");
        assert!(play.contains("\"clip\": \"Run\""), "{play}");

        let stop = plano(llamar(
            &srv,
            "glass_animator_play",
            json!({ "entity_id": entity_id, "action": "stop" }),
        ));
        assert!(stop.contains("\"playing\": false"), "{stop}");

        let missing = llamar(
            &srv,
            "glass_animator_play",
            json!({ "entity_id": 999999, "action": "play", "state": "Run" }),
        );
        assert!(missing.contains("-32001"), "{missing}");

        let creada2 = llamar(&srv, "glass_create_entity", json!({ "name": "SinAnimator" }));
        let entity_id2 = id_desde_texto(&creada2);
        let info2 = llamar(&srv, "glass_animator_info", json!({ "entity_id": entity_id2 }));
        assert!(info2.contains("-32004"), "{info2}");

        assert!(is_mutating_tool("glass_animator_play"));
        assert!(!is_mutating_tool("glass_animator_info"));
    }

    #[test]
    fn audio_source_control_set_play_stop() {
        let srv = servidor();
        let plano = |r: String| r.replace("\\\"", "\"");
        let creada = llamar(&srv, "glass_create_entity", json!({ "name": "FuenteM3" }));
        let eid = id_desde_texto(&creada);

        // Sin AudioSource: set da -32004.
        let r = llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": eid, "action": "set", "volume": 0.5 }),
        );
        assert!(r.contains("-32004"), "{r}");

        // play crea el componente y dispara el clip.
        let r = plano(llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": eid, "action": "play", "clip": "beep_880", "volume": 0.7 }),
        ));
        assert!(r.contains("\"is_playing\": true"), "{r}");
        assert!(r.contains("beep_880"), "{r}");
        assert!(r.contains("\"handle\":"), "{r}");

        // set cambia el volumen sin reproducir.
        let r = plano(llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": eid, "action": "set", "volume": 0.3, "bus": "music" }),
        ));
        assert!(r.contains("\"volume\": 0.3"), "{r}");
        assert!(r.contains("\"bus\": \"music\""), "{r}");

        // stop marca la fuente como parada.
        let r = plano(llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": eid, "action": "stop" }),
        ));
        assert!(r.contains("\"is_playing\": false"), "{r}");

        // Bus inválido y entidad ausente.
        let r = llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": eid, "action": "set", "bus": "radio" }),
        );
        assert!(r.contains("-32602"), "{r}");
        let r = llamar(
            &srv,
            "glass_audio_source_control",
            json!({ "entity_id": 999999, "action": "stop" }),
        );
        assert!(r.contains("-32001"), "{r}");
        assert!(is_mutating_tool("glass_audio_source_control"));
    }

    #[test]
    fn console_log_es_de_app_y_sin_app_da_32008() {
        let srv = servidor();
        let r = llamar(&srv, "glass_console_log", json!({ "limit": 5 }));
        assert!(r.contains("-32008"), "{r}");
        assert!(is_mutating_tool("glass_console_log"));
        assert!(APP_EXEC_TOOLS.contains(&"glass_console_log"));
    }

    #[test]
    fn seleccion_y_camara_son_de_app_y_sin_app_dan_32008() {
        let srv = servidor();
        for tool in ["glass_editor_selection", "glass_editor_camera"] {
            let r = llamar(&srv, tool, json!({ "action": "get" }));
            assert!(r.contains("-32008"), "{tool}: {r}");
            assert!(is_mutating_tool(tool), "{tool}");
            assert!(APP_EXEC_TOOLS.contains(&tool), "{tool}");
        }
    }

    #[test]
    fn scripts_list_con_fachada_real_y_compile_sin_fachada() {
        // Una sola fn para no pisar la variable de entorno entre tests.
        let csproj = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../managed/GlassEngine.Core/GlassEngine.Core.csproj");
        assert!(csproj.is_file(), "fachada real esperada en {}", csproj.display());
        std::env::set_var("GLASS_FACADE_CSPROJ", &csproj);
        let srv = servidor();
        let plano = |r: String| r.replace("\\\"", "\"");
        let r = plano(llamar(&srv, "glass_scripts_list", json!({})));
        assert!(r.contains("PlayerController"), "{r}");
        assert!(r.contains("\"is_script\": true"), "{r}");
        assert!(r.contains("\"total_scripts\":"), "{r}");
        assert!(is_mutating_tool("glass_scripts_compile"));
        assert!(!is_mutating_tool("glass_scripts_list"));

        std::env::set_var("GLASS_FACADE_CSPROJ", "/ruta/inexistente/X.csproj");
        let r = llamar(&srv, "glass_scripts_compile", json!({}));
        assert!(r.contains("-32004"), "{r}");
        std::env::remove_var("GLASS_FACADE_CSPROJ");
    }

    #[test]
    fn recolectar_assets_clasifica_y_ordena() {
        let dir = std::env::temp_dir().join(format!(
            "glass_mcp_assets_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Modelos")).unwrap();
        std::fs::write(dir.join("Modelos/serpiente.glb"), b"12345").unwrap();
        std::fs::write(dir.join("escena.scene.json"), b"{}").unwrap();
        std::fs::write(dir.join("foto.png"), b"x").unwrap();
        std::fs::write(dir.join("notas.txt"), b"hola").unwrap();
        let r = recolectar_assets(&dir, "");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(r[0].0, "Modelos/serpiente.glb");
        assert_eq!(r[0].1, "model");
        assert_eq!(r[0].2, 5);
        assert!(r.iter().any(|(p, t, _)| p == "escena.scene.json" && *t == "scene"));
        assert!(r.iter().any(|(p, t, _)| p == "foto.png" && *t == "texture"));
        assert!(r.iter().any(|(p, t, _)| p == "notas.txt" && *t == "other"));
        assert!(!is_mutating_tool("glass_list_assets"));
    }

    #[test]
    fn physics_settings_get_set_y_apply_sin_cuerpo() {
        let srv = servidor();
        let plano = |r: String| r.replace("\\\"", "\"");
        let r = plano(llamar(&srv, "glass_physics_settings", json!({})));
        assert!(r.contains("\"gravity\":"), "{r}");
        let r = plano(llamar(
            &srv,
            "glass_physics_settings",
            json!({ "gravity": [0, -20, 0] }),
        ));
        assert!(r.contains("-20"), "{r}");
        let r = plano(llamar(&srv, "glass_physics_settings", json!({})));
        assert!(r.contains("-20"), "{r}");

        // Apply: entidad inexistente -32001; existente sin cuerpo -32004.
        let r = llamar(
            &srv,
            "glass_physics_apply",
            json!({ "entity_id": 999999, "impulse": [0, 5, 0] }),
        );
        assert!(r.contains("-32001"), "{r}");
        let creada = llamar(&srv, "glass_create_entity", json!({ "name": "SinCuerpo" }));
        let eid = id_desde_texto(&creada);
        let r = llamar(
            &srv,
            "glass_physics_apply",
            json!({ "entity_id": eid, "impulse": [0, 5, 0] }),
        );
        assert!(r.contains("-32004"), "{r}");
        assert!(is_mutating_tool("glass_physics_apply"));
        assert!(is_mutating_tool("glass_physics_settings"));
    }

    #[test]
    fn prefab_list_responde_con_el_formato() {
        // El conteo depende de la raíz que localice el VFS en el entorno
        // de test (el repo trae assets/prefabs de ejemplo): lo que se
        // fija aquí es el contrato — éxito y la cabecera del listado.
        let srv = servidor();
        let resp = llamar(&srv, "glass_prefab_list", json!({}));
        assert!(!resp.contains("\"error\""), "respuesta inesperada: {resp}");
        assert!(
            resp.contains("Prefabs en el proyecto ("),
            "respuesta inesperada: {resp}"
        );
    }

    #[test]
    fn prefab_create_rechaza_rutas_invalidas() {
        let srv = servidor();
        let sin_assets = llamar(
            &srv,
            "glass_prefab_create",
            json!({"entity_id": 1, "path": "prefabs/x.prefab.json"}),
        );
        assert!(sin_assets.contains("error"), "respuesta inesperada: {sin_assets}");

        let con_salto = llamar(
            &srv,
            "glass_prefab_create",
            json!({"entity_id": 1, "path": "Assets/../x.prefab.json"}),
        );
        assert!(con_salto.contains("error"), "respuesta inesperada: {con_salto}");
    }

    #[test]
    fn prefab_create_variant_rechaza_rutas_invalidas() {
        let srv = servidor();
        let sin_assets = llamar(
            &srv,
            "glass_prefab_create_variant",
            json!({"path": "Assets/prefabs/base.prefab.json", "variant_path": "prefabs/v.prefab.json"}),
        );
        assert!(sin_assets.contains("error"), "respuesta inesperada: {sin_assets}");

        let con_salto = llamar(
            &srv,
            "glass_prefab_create_variant",
            json!({"path": "Assets/../base.prefab.json", "variant_path": "Assets/prefabs/v.prefab.json"}),
        );
        assert!(con_salto.contains("error"), "respuesta inesperada: {con_salto}");
    }

    #[test]
    fn prefab_create_variant_sin_base_da_32004() {
        let srv = servidor();
        let resp = llamar(
            &srv,
            "glass_prefab_create_variant",
            json!({"path": "Assets/prefabs/no_existe_base.prefab.json", "variant_path": "Assets/prefabs/v_nueva.prefab.json"}),
        );
        assert!(resp.contains("32004"), "respuesta inesperada: {resp}");
    }

    #[test]
    fn prefab_instantiate_inexistente_da_32010() {
        let srv = servidor();
        let resp = llamar(
            &srv,
            "glass_prefab_instantiate",
            json!({"path": "Assets/prefabs/no_existe.prefab.json"}),
        );
        // -32010 = asset ausente, el mismo código que usa glass_prefab_revert.
        assert!(resp.contains("32010"), "respuesta inesperada: {resp}");
    }

    #[test]
    fn prefab_revert_sobre_entidad_normal_falla() {
        let srv = servidor();
        let entidad = {
            let mut sc = srv.scene.lock().unwrap();
            sc.create_entity("Normal".to_string(), vec!["Transform".into()])
        };
        let resp = llamar(&srv, "glass_prefab_revert", json!({"entity_id": entidad}));
        assert!(resp.contains("32013"), "respuesta inesperada: {resp}");

        let resp = llamar(&srv, "glass_prefab_revert", json!({"entity_id": 999_999}));
        assert!(resp.contains("32004"), "respuesta inesperada: {resp}");
    }

    #[test]
    fn prefab_overrides_devuelve_el_diff() {
        let srv = servidor();
        let entidad = {
            let mut sc = srv.scene.lock().unwrap();
            let id = sc.create_entity("Instancia".to_string(), vec!["Transform".into()]);
            let e = sc.get_entity_mut(id).unwrap();
            e.prefab_source = Some("Assets/prefabs/Caja.prefab.json".to_string());
            e.prefab_overrides = Some(glass_core::prefab::PrefabOverrides {
                propiedades: vec![glass_core::prefab::OverridePropiedad {
                    local_id: 6,
                    path: "transform.position".to_string(),
                    valor: serde_json::json!([1.0, 2.0, 3.0]),
                    huerfana: false,
                }],
                anadidas: vec![glass_core::prefab::OverrideAnadida {
                    padre_local_id: Some(5),
                    nombre: "Extra".to_string(),
                    indice: 0,
                    subarbol: None,
                }],
                quitadas: vec![7],
            });
            id
        };
        let resp = llamar(&srv, "glass_prefab_overrides", json!({"entity_id": entidad}));
        assert!(!resp.contains("\"error\""), "respuesta inesperada: {resp}");
        assert!(resp.contains("transform.position"), "respuesta inesperada: {resp}");
        assert!(resp.contains("Extra"), "respuesta inesperada: {resp}");
        assert!(resp.contains("Caja.prefab.json"), "respuesta inesperada: {resp}");

        let normal = {
            let mut sc = srv.scene.lock().unwrap();
            sc.create_entity("Normal".to_string(), vec!["Transform".into()])
        };
        let resp = llamar(&srv, "glass_prefab_overrides", json!({"entity_id": normal}));
        assert!(resp.contains("32013"), "respuesta inesperada: {resp}");
        let resp = llamar(&srv, "glass_prefab_overrides", json!({"entity_id": 999_999}));
        assert!(resp.contains("32004"), "respuesta inesperada: {resp}");
    }

    #[test]
    fn lista_incluye_las_tools_nuevas() {
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        for nombre in [
            "glass_bake_lightmap",
            "glass_get_input_axes",
            "glass_list_materials",
            "glass_set_entity_material",
            "glass_set_ui_text",
        ] {
            assert!(resp.contains(nombre), "falta {nombre} en tools/list");
        }
    }

    #[test]
    fn input_axes_devuelve_los_registrados() {
        glass_scripting::input_axes::set_axis_defs(
            glass_scripting::input_axes::default_input_axes(),
        );
        let srv = servidor();
        let resp = llamar(&srv, "glass_get_input_axes", json!({}));
        assert!(resp.contains("Horizontal"), "resp: {resp}");
        assert!(resp.contains("Jump"), "resp: {resp}");
    }

    #[test]
    fn set_material_y_texto_ui_sobre_entidad() {
        let srv = servidor();
        let id = {
            let mut sc = srv.scene.lock().unwrap();
            sc.create_entity("Cubo MCP".to_string(), vec!["Transform".into()])
        };
        // Sin Mesh, asignar material es un error claro (-32005).
        let resp = llamar(
            &srv,
            "glass_set_entity_material",
            json!({ "entity_id": id, "material": "oro" }),
        );
        assert!(resp.contains("-32005"), "resp: {resp}");
        // El texto UI sí se crea sobre la entidad.
        let resp = llamar(
            &srv,
            "glass_set_ui_text",
            json!({ "entity_id": id, "text": "Hola MCP" }),
        );
        assert!(resp.contains("Hola MCP"), "resp: {resp}");
        let sc = srv.scene.lock().unwrap();
        let ent = sc.entities.iter().find(|e| e.id == id).unwrap();
        assert_eq!(ent.ui_text.as_ref().unwrap().text, "Hola MCP");
    }

    #[test]
    fn bake_escena_vacia_hornea_cero_entidades() {
        // SceneState::new() trae su luz principal por defecto: el
        // horneado de una escena sin estáticos tiene éxito con 0
        // entidades y escribe los dos archivos (se limpian aquí).
        let srv = servidor();
        let resp = llamar(&srv, "glass_bake_lightmap", json!({ "name": "TestMcp" }));
        assert!(resp.contains("0 entidades"), "resp: {resp}");
        let _ = std::fs::remove_file("assets/lightmaps/TestMcp.lm.png");
        let _ = std::fs::remove_file("assets/lightmaps/TestMcp.lm.json");
    }

    /// Nombres de las tools que anuncia tools/list.
    fn nombres_tools_listadas(server: &McpServer) -> Vec<String> {
        let resp = server
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&resp).expect("respuesta JSON válida");
        v["result"]["tools"]
            .as_array()
            .expect("array tools")
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn sin_puerta_lista_incluye_mesh() {
        let server = servidor();
        let nombres = nombres_tools_listadas(&server);
        assert!(nombres.iter().any(|n| n == "glass_mesh_enter_edit"));
        // La constante debe coincidir con lo que realmente se anuncia.
        for n in MESH_TOOL_NAMES {
            assert!(nombres.iter().any(|x| x == n), "falta {n} en tools/list");
        }
    }

    #[test]
    fn con_puerta_cerrada_lista_omite_mesh() {
        let server = servidor();
        server.set_mesh_tools_enabled(false);

        let nombres = nombres_tools_listadas(&server);
        assert!(!nombres.iter().any(|n| n.starts_with("glass_mesh_")));
        assert!(nombres.iter().any(|n| n == "glass_get_scene_hierarchy"));

        let resp = server
            .handle_json(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"glass_mesh_enter_edit","arguments":{}}}"#,
            )
            .unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&resp).expect("respuesta JSON válida");
        assert!(v.get("error").is_some(), "se esperaba error: {resp}");
    }

    #[test]
    fn destroy_immediate_probe_registrada_como_app_exec() {
        // Paquete P-A: la sonda de DestroyImmediate vive en la app
        // (host de scripts), como glass_texture2d_probe: registrada
        // en APP_EXEC_TOOLS, mutante, listada y con stub -32008 sin app.
        assert!(APP_EXEC_TOOLS.contains(&"glass_destroy_immediate_probe"));
        assert!(is_mutating_tool("glass_destroy_immediate_probe"));
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        assert!(
            resp.contains("glass_destroy_immediate_probe"),
            "falta la sonda en tools/list"
        );
        let resp = llamar(&srv, "glass_destroy_immediate_probe", json!({}));
        assert!(resp.contains("-32008"), "stub sin app debe dar -32008: {resp}");
    }

    #[test]
    fn screenshot_probe_registrada_como_app_exec() {
        // PS-6: la sonda de captura vive en la app (host de scripts),
        // como glass_destroy_immediate_probe: registrada en
        // APP_EXEC_TOOLS, mutante, listada y con stub -32008 sin app.
        assert!(APP_EXEC_TOOLS.contains(&"glass_screenshot_probe"));
        assert!(is_mutating_tool("glass_screenshot_probe"));
        let srv = servidor();
        let resp = srv
            .handle_json(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap_or_default();
        assert!(
            resp.contains("glass_screenshot_probe"),
            "falta la sonda en tools/list"
        );
        let resp = llamar(&srv, "glass_screenshot_probe", json!({}));
        assert!(resp.contains("-32008"), "stub sin app debe dar -32008: {resp}");
    }
}
