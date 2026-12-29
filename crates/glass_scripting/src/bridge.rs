use std::sync::{OnceLock, RwLock};
use crate::bindings::TransformFfi;

/// Motivo por el que el motor rechazó una petición de carga de escena.
///
/// Es un tipo y no un `String` para que los puntos de entrada FFI puedan mapear
/// el fallo a un código numérico estable sin inspeccionar mensajes de texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneLoadRejection {
    /// La escena pedida no existe en el proyecto.
    NotFound(String),
    /// El nombre o la ruta resuelta escapan de la raíz del proyecto.
    Invalid(String),
    /// El motor todavía no tiene escena cargable (sin proyecto, sin VFS).
    Unavailable(String),
}

impl SceneLoadRejection {
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m) | Self::Invalid(m) | Self::Unavailable(m) => m,
        }
    }
}

impl std::fmt::Display for SceneLoadRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// Sin componente de física: la entidad spawneada es solo visual.
pub const SPAWN_PHYSICS_NONE: i32 = 0;
/// Cuerpo estático (Rapier `Fixed`): suelo, muros, piezas de una sala.
pub const SPAWN_PHYSICS_STATIC: i32 = 1;
/// Cuerpo dinámico: cae, choca y su transform lo escribe la física.
pub const SPAWN_PHYSICS_DYNAMIC: i32 = 2;
/// Cuerpo cinemático: lo mueve el script, empuja a los dinámicos.
pub const SPAWN_PHYSICS_KINEMATIC: i32 = 3;

/// Especificación de una entidad a crear en la escena viva a petición de
/// un script (bloque de instanciación). Es el tipo ya saneado que cruza
/// del FFI (`bindings::SpawnSpecFfi`) al motor: cadenas como `String`
/// (vacía = ausente), cuaternión de rotación y el tipo de física como
/// una de las constantes `SPAWN_PHYSICS_*`.
///
/// La transformada es la LOCAL de la entidad (relativa a `parent_id` si
/// lo hay; con 0, la raíz, local == mundo). El motor deriva la de mundo
/// para crear el cuerpo físico, igual que hace la reconstrucción de
/// escena con las entidades autoradas.
#[derive(Debug, Clone)]
pub struct SpawnSpec {
    /// Nombre de la entidad; vacío -> "Entity".
    pub name: String,
    /// Nombre del modelo en el AssetCache ("cube", "sphere", "capsule",
    /// "cylinder", "plane" o un .glb importado). Vacío = el cubo por
    /// defecto del render, como una entidad autorada sin modelo.
    pub model: String,
    /// Clase GlassBehaviour a adjuntar; vacía = sin script. La instancia
    /// NO se crea dentro de esta llamada: el motor la encola y la app la
    /// crea antes del siguiente `update_all` (ver la reconciliación en
    /// glass_app), para no instanciar C# en mitad de un callback FFI.
    pub script: String,
    /// Entidad padre; 0 = raíz de la escena.
    pub parent_id: u64,
    pub position: [f32; 3],
    /// Cuaternión `[x, y, z, w]`; el FFI lo sustituye por la identidad
    /// si llega degenerado (longitud ~0).
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// Color plano del material; solo se aplica si `has_color`.
    pub color: [f32; 3],
    pub has_color: bool,
    /// Una de las constantes `SPAWN_PHYSICS_*`.
    pub physics: i32,
}

/// Contrato entre el runtime de scripting (C#) y la escena viva del motor.
///
/// Los métodos de escena tienen implementación por defecto para que un
/// `SceneBridge` que sólo quiera transformadas siga compilando, y para que
/// `NullBridge` no tenga que enumerarlos.
pub trait SceneBridge: Send + Sync + 'static {
    fn get_transform(&self, entity_id: u64) -> Option<TransformFfi>;
    fn set_transform(&self, entity_id: u64, transform: TransformFfi) -> bool;

    /// Padre de la entidad en la jerarquía de la escena (paquete
    /// F-Dungeon: la fachada gana Transform.parent/SetParent).
    /// `None` = raíz o entidad inexistente. Por defecto sin
    /// jerarquía: un puente sin escena jerárquica responde raíz.
    fn get_parent(&self, _entity_id: u64) -> Option<u64> {
        None
    }

    /// Hijos directos de la entidad, en orden de escena (F-Dungeon:
    /// Transform.Find/GetChild/GetComponentsInChildren). Por
    /// defecto, ninguno.
    fn get_children(&self, _entity_id: u64) -> Vec<u64> {
        Vec::new()
    }

    /// Número de hijos directos sin clonar la lista: recorrer un
    /// subárbol pedía childCount + GetChild(i) por nodo y cada
    /// llamada clonaba el Vec de hijos (O(k²) en un padre con k
    /// hijos, típico canvas). Por defecto cae a get_children; el
    /// puente de la app lo sobrescribe leyendo la escena en sitio.
    fn get_child_count(&self, entity_id: u64) -> usize {
        self.get_children(entity_id).len()
    }

    /// Hijo directo por índice sin clonar la lista (ver
    /// get_child_count). `None` si no existe.
    fn get_child(&self, entity_id: u64, index: usize) -> Option<u64> {
        self.get_children(entity_id).get(index).copied()
    }

    /// Nombre real de la entidad en la escena (F-Dungeon): los
    /// wrappers que la fachada crea al enumerar la jerarquía
    /// necesitan el nombre verdadero, no «Entity».
    fn get_entity_name(&self, _entity_id: u64) -> Option<String> {
        None
    }

    /// Reparenta la entidad (`None` = raíz). Devuelve `false` si la
    /// entidad o el padre no existen o el cambio crearía un ciclo.
    fn set_parent(&self, _entity_id: u64, _parent_id: Option<u64>) -> bool {
        false
    }

    /// Transform de la entidad compuesto en espacio de MUNDO
    /// (posición, rotación y escala a través de la cadena de
    /// padres). Por defecto, el local: sin jerarquía coinciden.
    fn get_world_transform(&self, entity_id: u64) -> Option<TransformFfi> {
        self.get_transform(entity_id)
    }

    /// Escribe posición y rotación en espacio de MUNDO (la escena
    /// las convierte a local). Por defecto cae al `set_transform`
    /// local: sin jerarquía coinciden.
    fn set_world_transform(
        &self,
        entity_id: u64,
        position: [f32; 3],
        rotation_quat: [f32; 4],
    ) -> bool {
        // Sin jerarquía, mundo = local: se conserva la escala actual.
        let scale = self
            .get_transform(entity_id)
            .map(|t| t.scale)
            .unwrap_or([1.0, 1.0, 1.0]);
        self.set_transform(
            entity_id,
            TransformFfi {
                position,
                rotation: rotation_quat,
                scale,
            },
        )
    }

    /// Encola una carga de escena para el final del frame actual, siguiendo la
    /// semántica diferida de `SceneManager.LoadScene` de Unity: el llamante
    /// retorna de inmediato y la escena cambia cuando el frame termina, nunca a
    /// mitad de frame con la GPU y la física leyendo el mundo.
    fn request_scene_load(&self, name: &str) -> Result<(), SceneLoadRejection> {
        Err(SceneLoadRejection::Unavailable(format!(
            "el motor no soporta carga de escenas en este puente (pedido: '{name}')"
        )))
    }

    /// Nombre corto de la escena activa, o `None` si todavía no hay proyecto.
    fn active_scene_name(&self) -> Option<String> {
        None
    }

    /// Escenas disponibles en el proyecto, ordenadas.
    fn available_scenes(&self) -> Vec<String> {
        Vec::new()
    }

    /// Pide que la entidad reproduzca un clip de animación (bloque de
    /// skinning): el motor crea o actualiza su componente `Animator` con
    /// ese clip y `playing = true`. Devuelve `true` si la entidad existe.
    /// Por defecto no hace nada: un puente sin escena animable (o el
    /// inerte) responde que la entidad no está, igual que `set_transform`.
    fn animator_play(&self, _entity_id: u64, _clip: &str) -> bool {
        false
    }

    /// Fija un parámetro del controlador de animación de la entidad
    /// (bloque FSM): `kind` 0 = bool, 1 = float, 2 = trigger. Por
    /// defecto no hace nada, como `animator_play`.
    fn animator_set_param(&self, _entity_id: u64, _param: &str, _kind: i32, _value: f32) -> bool {
        false
    }

    /// Estado actual de la máquina de la entidad (bloque FSM): con
    /// controlador, el nombre del estado; sin controlador, el clip.
    fn animator_current_state(&self, _entity_id: u64) -> String {
        String::new()
    }

    /// Salto con fundido (bloque FSM): a un estado si la entidad tiene
    /// controlador, o crossfade libre entre clips si no lo tiene.
    fn animator_crossfade(&self, _entity_id: u64, _name: &str, _fade: f32) -> bool {
        false
    }

    /// Fija un parámetro vector (`Animator.SetVector`): almacén
    /// propio por entidad, el controlador no declara vectores.
    /// Por defecto no hace nada, como `animator_set_param`.
    fn animator_set_vector(&self, _entity_id: u64, _param: &str, _value: [f32; 3]) -> bool {
        false
    }

    /// Lee un parámetro vector (`Animator.GetVector`): `None` si la
    /// entidad no existe, no tiene Animator o nunca se fijó.
    fn animator_get_vector(&self, _entity_id: u64, _param: &str) -> Option<[f32; 3]> {
        None
    }

    /// Lee un parámetro del controlador (PE-2): el valor del almacén; si
    /// no está fijado pero el controlador lo declara, su `default`. `None`
    /// si la entidad no existe, no tiene Animator o el parámetro no existe.
    /// Por defecto no hace nada, como `animator_set_param`.
    fn animator_get_param(&self, _entity_id: u64, _param: &str) -> Option<f32> {
        None
    }

    /// Pone un parámetro a 0.0 (PE-2, `Animator.ResetTrigger`). `true` si
    /// estaba fijado o está declarado; `false` si no existe, sin insertar
    /// nada.
    fn animator_reset_trigger(&self, _entity_id: u64, _param: &str) -> bool {
        false
    }

    /// Número de parámetros declarados por el controlador (PE-2): 0 sin
    /// controlador, `None` si la entidad no existe o no tiene Animator.
    fn animator_parameter_count(&self, _entity_id: u64) -> Option<i32> {
        None
    }

    /// i-ésimo parámetro declarado (PE-2): nombre y tipo con los valores
    /// del enum de la fachada (Float=1, Int=3, Bool=4, Trigger=9). `None`
    /// si el índice está fuera de rango o no hay Animator.
    fn animator_parameter_at(&self, _entity_id: u64, _index: i32) -> Option<(String, i32)> {
        None
    }

    /// Nombres de estado (PE-3): (actual = destino en fundido, origen del
    /// fundido o cadena vacía). `None` si no hay Animator.
    fn animator_state_names(&self, _entity_id: u64) -> Option<(String, String)> {
        None
    }

    /// Relojes de la máquina (PE-3), en el orden de `AnimatorStateClocks`.
    /// `None` si no hay Animator.
    fn animator_state_times(&self, _entity_id: u64) -> Option<AnimatorStateClocks> {
        None
    }

    /// `true` si la entidad tiene un controlador que carga (PE-4).
    fn animator_has_controller(&self, _entity_id: u64) -> bool {
        false
    }

    /// Metadatos StateMachineBehaviour del controlador de la entidad
    /// como JSON (capas, estados con tag/ruta/behaviours y máquinas):
    /// lo consume el registro C# de instancias y GetBehaviour(s).
    /// `None` si no hay entidad, Animator o controlador que cargue.
    fn animator_state_machine_json(&self, _entity_id: u64) -> Option<String> {
        None
    }

    /// Color de la luz de la entidad (bloque de luces): muta
    /// `light.color` del componente. El motor ya lee
    /// `light.color * light.intensity` cada frame, así que basta con
    /// mutar `LightData`. Por defecto no hace nada, como
    /// `animator_set_param`.
    fn light_set_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32) -> bool {
        false
    }

    /// Intensidad de la luz de la entidad (bloque de luces): muta
    /// `light.intensity` del componente (el motor la acota a >= 0.0).
    /// Por defecto no hace nada, como `animator_set_param`.
    fn light_set_intensity(&self, _entity_id: u64, _intensity: f32) -> bool {
        false
    }

    /// Lee la intensidad de la luz de la entidad (bloque de luces): es una
    /// lectura REAL del componente del motor, no del campo local de C#.
    /// Por defecto devuelve `None`, igual que `light_set_intensity` da
    /// `false` cuando no hay puente.
    fn light_get_intensity(&self, _entity_id: u64) -> Option<f32> {
        None
    }

    /// Tipo de la luz de la entidad (bloque de luces): muta
    /// `light.light_type` del componente. 0 = Directional, 1 = Point,
    /// 2 = Spot. Por defecto no hace nada, como `animator_set_param`.
    fn light_set_type(&self, _entity_id: u64, _tipo: i32) -> bool {
        false
    }

    /// Rango de la luz de la entidad (bloque de luces): muta
    /// `light.range` del componente (el motor la acota a >= 0.0).
    /// Por defecto no hace nada, como `animator_set_param`.
    fn light_set_range(&self, _entity_id: u64, _range: f32) -> bool {
        false
    }

    /// Ángulos del cono Spot de la luz de la entidad (bloque de luces):
    /// muta los ángulos exterior e interior (en grados) del componente.
    /// Por defecto no hace nada, como `animator_set_param`.
    fn light_set_spot_angles(&self, _entity_id: u64, _outer_deg: f32, _inner_deg: f32) -> bool {
        false
    }

    /// Interruptor de sombra de la luz de la entidad (bloque de luces):
    /// muta `light.cast_shadow` del componente. Por defecto no hace
    /// nada, como `animator_set_param`.
    fn light_set_cast_shadow(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Lee el interruptor de sombra de la luz de la entidad (bloque de
    /// luces): lectura REAL del componente del motor. Por defecto
    /// devuelve `None`, como `light_get_intensity`.
    fn light_get_cast_shadow(&self, _entity_id: u64) -> Option<bool> {
        None
    }
    /// Muta el campo `ui_text.text` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text(&self, _entity_id: u64, _text: &str) -> bool {
        false
    }

    /// Muta el campo `ui_text.font_size` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_font_size(&self, _entity_id: u64, _size: f32) -> bool {
        false
    }

    /// Muta el campo `ui_text.color` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_image.sprite` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_sprite(&self, _entity_id: u64, _sprite: &str) -> bool {
        false
    }

    /// Muta el campo `ui_image.color` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_raw_image.texture` de la entidad indicada (RawImage).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_raw_image_texture(&self, _entity_id: u64, _texture: &str) -> bool {
        false
    }

    /// Muta el campo `ui_raw_image.color` de la entidad indicada (RawImage).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_raw_image_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_raw_image.uv_rect` de la entidad indicada (RawImage).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_raw_image_uv_rect(&self, _entity_id: u64, _x: f32, _y: f32, _w: f32, _h: f32) -> bool {
        false
    }

    /// Muta el campo `aspect_ratio_fitter.aspect_mode` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_aspect_ratio_fitter_mode(&self, _entity_id: u64, _mode: &str) -> bool {
        false
    }

    /// Muta el campo `aspect_ratio_fitter.aspect_ratio` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_aspect_ratio_fitter_ratio(&self, _entity_id: u64, _ratio: f32) -> bool {
        false
    }

    /// Muta el campo `ui_text.bold` de la entidad indicada (Text finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_bold(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_text.italic` de la entidad indicada (Text finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_italic(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_text.auto_size` de la entidad indicada (Text finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_auto_size(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_text.min_size` de la entidad indicada (Text finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_min_size(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_text.max_size` de la entidad indicada (Text finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_text_max_size(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_image.image_type` de la entidad indicada (Image finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_type(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_image.border` de la entidad indicada (Image finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_border(&self, _entity_id: u64, _l: f32, _b: f32, _r: f32, _t: f32) -> bool {
        false
    }

    /// Muta el campo `ui_image.fill_amount` de la entidad indicada (Image finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_fill_amount(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_image.fill_method` de la entidad indicada (Image finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_fill_method(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_image.fill_origin` de la entidad indicada (Image finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_image_fill_origin(&self, _entity_id: u64, _value: i32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.normal` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_normal(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Sube la malla UI personalizada de una entidad
    /// (Graphic.OnPopulateMesh). Respaldo por defecto: almacén
    /// global de glass_core, que el pase UI pinta.
    fn ui_set_custom_mesh(
        &self,
        entity_id: u64,
        vertices: Vec<glass_core::ui_mesh::UiMeshVertex>,
        indices: Vec<u32>,
        texture_name: String,
    ) -> bool {
        glass_core::ui_mesh::set_custom_mesh(
            entity_id,
            glass_core::ui_mesh::UiCustomMesh {
                vertices,
                indices,
                texture_name,
            },
        )
    }

    /// Libera la malla UI personalizada de una entidad.
    fn ui_clear_custom_mesh(&self, entity_id: u64) -> bool {
        glass_core::ui_mesh::clear_custom_mesh(entity_id)
    }

    /// Muta el campo `ui_button.colors.highlighted` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_highlighted(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.pressed` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_pressed(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.selected` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_selected(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.disabled` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_disabled(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.color_multiplier` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color_multiplier(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.colors.fade_duration` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_fade_duration(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_button.transition` de la entidad indicada (Button finos).
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_transition(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.text` de la entidad indicada
    /// (InputField finos): el valor se valida con el tipo y el límite
    /// vigentes antes de guardarlo. Devuelve `false` si el puente no
    /// está vinculado o la entidad no tiene InputField.
    fn ui_set_input_text(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.placeholder` de la entidad indicada
    /// (InputField finos). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene InputField.
    fn ui_set_input_placeholder(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.font_size` de la entidad indicada
    /// (InputField finos). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene InputField.
    fn ui_set_input_font_size(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.color` de la entidad indicada
    /// (InputField finos). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene InputField.
    fn ui_set_input_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.content_type` de la entidad indicada
    /// (InputField finos). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene InputField.
    fn ui_set_input_content_type(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_input_field.character_limit` de la entidad indicada
    /// (InputField finos; se fija a >= 0). Devuelve `false` si el puente
    /// no está vinculado o la entidad no tiene InputField.
    fn ui_set_input_character_limit(&self, _entity_id: u64, _value: i32) -> bool {
        false
    }

    /// Muta el campo `ui_toggle.is_on` de la entidad indicada (Toggle,
    /// paquete 7 de controles): al encender aplica la exclusividad del
    /// grupo (los hermanos se apagan). Devuelve `false` si el puente
    /// no está vinculado o la entidad no tiene Toggle.
    fn ui_set_toggle_is_on(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_toggle.graphic` de la entidad indicada (Toggle).
    /// Devuelve `false` si el puente no está vinculado o la entidad no
    /// tiene Toggle.
    fn ui_set_toggle_graphic(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_toggle.group` de la entidad indicada (Toggle):
    /// id de la entidad con el ToggleGroup (0 = sin grupo).
    /// Devuelve `false` si el puente no está vinculado o la entidad no
    /// tiene Toggle.
    fn ui_set_toggle_group(&self, _entity_id: u64, _value: u64) -> bool {
        false
    }

    /// Muta el campo `ui_toggle_group.allow_switch_off` de la entidad
    /// indicada (ToggleGroup). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene ToggleGroup.
    fn ui_set_toggle_group_allow_switch_off(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_slider.min_value` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_min_value(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_slider.max_value` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_max_value(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_slider.value` de la entidad indicada (Slider),
    /// con clamp a [min,max] + redondeo si whole_numbers. Devuelve
    /// `false` si el puente no está vinculado o la entidad no tiene
    /// Slider.
    fn ui_set_slider_value(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_slider.whole_numbers` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_whole_numbers(&self, _entity_id: u64, _value: bool) -> bool {
        false
    }

    /// Muta el campo `ui_slider.direction` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_direction(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_slider.fill_color` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_fill_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_slider.handle_color` de la entidad indicada
    /// (Slider). Devuelve `false` si el puente no está vinculado o la
    /// entidad no tiene Slider.
    fn ui_set_slider_handle_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_scrollbar.value` de la entidad indicada
    /// (Scrollbar), con clamp 0..=1 + redondeo a pasos. Devuelve
    /// `false` si el puente no está vinculado o la entidad no tiene
    /// Scrollbar.
    fn ui_set_scrollbar_value(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_scrollbar.size` de la entidad indicada
    /// (Scrollbar). Devuelve `false` si el puente no está vinculado o
    /// la entidad no tiene Scrollbar.
    fn ui_set_scrollbar_size(&self, _entity_id: u64, _value: f32) -> bool {
        false
    }

    /// Muta el campo `ui_scrollbar.number_of_steps` de la entidad
    /// indicada (Scrollbar). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene Scrollbar.
    fn ui_set_scrollbar_number_of_steps(&self, _entity_id: u64, _value: i32) -> bool {
        false
    }

    /// Muta el campo `ui_scrollbar.direction` de la entidad indicada
    /// (Scrollbar). Devuelve `false` si el puente no está vinculado o
    /// la entidad no tiene Scrollbar.
    fn ui_set_scrollbar_direction(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_scrollbar.handle_color` de la entidad indicada
    /// (Scrollbar). Devuelve `false` si el puente no está vinculado o
    /// la entidad no tiene Scrollbar.
    fn ui_set_scrollbar_handle_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `ui_dropdown.options` de la entidad indicada
    /// (Dropdown): las opciones como UNA cadena con saltos de línea.
    /// Devuelve `false` si el puente no está vinculado o la entidad
    /// no tiene Dropdown.
    fn ui_set_dropdown_options(&self, _entity_id: u64, _value: &str) -> bool {
        false
    }

    /// Muta el campo `ui_dropdown.value` de la entidad indicada
    /// (Dropdown), con clamp a 0..=len−1. Devuelve `false` si el
    /// puente no está vinculado o la entidad no tiene Dropdown.
    fn ui_set_dropdown_value(&self, _entity_id: u64, _value: i32) -> bool {
        false
    }

    /// Muta el campo `ui_shadow.effect_color` de la entidad indicada
    /// (Shadow). Devuelve `false` si el puente no está vinculado o
    /// la entidad no tiene Shadow.
    fn ui_set_shadow_effect_color(
        &self,
        _entity_id: u64,
        _r: f32,
        _g: f32,
        _b: f32,
        _a: f32,
    ) -> bool {
        false
    }

    /// Muta el campo `ui_shadow.effect_distance` de la entidad indicada
    /// (Shadow), en convención Unity (Y arriba). Devuelve `false` si
    /// el puente no está vinculado o la entidad no tiene Shadow.
    fn ui_set_shadow_effect_distance(
        &self,
        _entity_id: u64,
        _x: f32,
        _y: f32,
    ) -> bool {
        false
    }

    /// Muta el campo `ui_outline.effect_color` de la entidad indicada
    /// (Outline). Devuelve `false` si el puente no está vinculado o
    /// la entidad no tiene Outline.
    fn ui_set_outline_effect_color(
        &self,
        _entity_id: u64,
        _r: f32,
        _g: f32,
        _b: f32,
        _a: f32,
    ) -> bool {
        false
    }

    /// Muta el campo `ui_outline.effect_distance` de la entidad
    /// indicada (Outline), en convención Unity (Y arriba). Devuelve
    /// `false` si el puente no está vinculado o la entidad no tiene
    /// Outline.
    fn ui_set_outline_effect_distance(
        &self,
        _entity_id: u64,
        _x: f32,
        _y: f32,
    ) -> bool {
        false
    }

    /// Muta el campo `ui_outline.use_graphic_alpha` de la entidad
    /// indicada (Outline). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene Outline.
    fn ui_set_outline_use_graphic_alpha(
        &self,
        _entity_id: u64,
        _value: bool,
    ) -> bool {
        false
    }
    /// Muta el campo `ui_mask.show_mask_graphic` de la entidad
    /// indicada (Mask). Devuelve `false` si el puente no está
    /// vinculado o la entidad no tiene Mask.
    fn ui_set_mask_show_mask_graphic(
        &self,
        _entity_id: u64,
        _value: bool,
    ) -> bool {
        false
    }
    /// Si el contenido se desplaza en horizontal. (ScrollRect).
    fn ui_set_scroll_rect_horizontal(
        &self,
        _entity_id: u64,
        _value: bool,
    ) -> bool {
        false
    }
    /// Si el contenido se desplaza en vertical. (ScrollRect).
    fn ui_set_scroll_rect_vertical(
        &self,
        _entity_id: u64,
        _value: bool,
    ) -> bool {
        false
    }
    /// Tipo de movimiento: "Elastic" o "Clamped". (ScrollRect).
    fn ui_set_scroll_rect_movement_type(
        &self,
        _entity_id: u64,
        _value: &str,
    ) -> bool {
        false
    }
    /// Elasticidad del muelle (0..=1). (ScrollRect).
    fn ui_set_scroll_rect_elasticity(
        &self,
        _entity_id: u64,
        _value: f32,
    ) -> bool {
        false
    }
    /// Si el contenido conserva inercia al soltar. (ScrollRect).
    fn ui_set_scroll_rect_inertia(
        &self,
        _entity_id: u64,
        _value: bool,
    ) -> bool {
        false
    }
    /// Freno de la inercia (0..=1; se aplica como rate ^ (1/60)). (ScrollRect).
    fn ui_set_scroll_rect_deceleration_rate(
        &self,
        _entity_id: u64,
        _value: f32,
    ) -> bool {
        false
    }
    /// Sensibilidad de la rueda (px por muesca a 1.0: 40). (ScrollRect).
    fn ui_set_scroll_rect_scroll_sensitivity(
        &self,
        _entity_id: u64,
        _value: f32,
    ) -> bool {
        false
    }
    /// Entidad del contenido (0 = ninguna). (ScrollRect).
    fn ui_set_scroll_rect_content(
        &self,
        _entity_id: u64,
        _value: u64,
    ) -> bool {
        false
    }
    /// Scrollbar horizontal enlazada (0 = ninguna). (ScrollRect).
    fn ui_set_scroll_rect_horizontal_scrollbar(
        &self,
        _entity_id: u64,
        _value: u64,
    ) -> bool {
        false
    }
    /// Scrollbar vertical enlazada (0 = ninguna). (ScrollRect).
    fn ui_set_scroll_rect_vertical_scrollbar(
        &self,
        _entity_id: u64,
        _value: u64,
    ) -> bool {
        false
    }
    /// Posición normalizada (0..=1 por eje; respeta el movimiento). (ScrollRect).
    fn ui_set_scroll_rect_normalized_position(
        &self,
        _entity_id: u64,
        _x: f32,
        _y: f32,
    ) -> bool {
        false
    }

    /// Muta el campo `ui_button.target_graphic_color` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_button_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta el campo `rect_transform.anchored_position` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_anchored_pos(&self, _entity_id: u64, _x: f32, _y: f32) -> bool {
        false
    }

    /// Muta el campo `rect_transform.size_delta` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_size_delta(&self, _entity_id: u64, _w: f32, _h: f32) -> bool {
        false
    }

    /// Muta la declaración `background-color` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_background_color(&self, _entity_id: u64, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta la declaración `border-radius` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_border_radius(&self, _entity_id: u64, _tl: f32, _tr: f32, _br: f32, _bl: f32) -> bool {
        false
    }

    /// Muta la declaración `opacity` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_opacity(&self, _entity_id: u64, _opacity: f32) -> bool {
        false
    }

    /// Muta la declaración `overflow` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_overflow(&self, _entity_id: u64, _overflow: &str) -> bool {
        false
    }

    /// Muta la declaración `letter-spacing` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_letter_spacing(&self, _entity_id: u64, _px: f32) -> bool {
        false
    }

    /// Muta la declaración `border` del style_extra de la entidad.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_border(&self, _entity_id: u64, _width: f32, _r: f32, _g: f32, _b: f32, _a: f32) -> bool {
        false
    }

    /// Muta `rect_transform.anchor_min` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_anchor_min(&self, _entity_id: u64, _x: f32, _y: f32) -> bool {
        false
    }

    /// Muta `rect_transform.anchor_max` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_anchor_max(&self, _entity_id: u64, _x: f32, _y: f32) -> bool {
        false
    }

    /// Muta `rect_transform.pivot` de la entidad indicada.
    /// Devuelve `false` si el puente no está vinculado o la entidad no existe.
    fn ui_set_pivot(&self, _entity_id: u64, _x: f32, _y: f32) -> bool {
        false
    }
    /// Entidad del último arrastre del Canvas (UI v2, drag &
    /// drop): la lee C# como `DragDrop.DraggedEntityId`.
    fn ui_dragged_id(&self) -> u64 {
        0
    }

    /// Casilla que recibió la última suelta (0 = en vacío): la lee
    /// C# como `DragDrop.DropTargetEntityId`.
    fn ui_drop_target_id(&self) -> u64 {
        0
    }

    /// Info del botón nativo de la entidad (F10, despachador): si la
    /// entidad tiene componente `ui_button` en la escena, devuelve
    /// `Some(interactable)`; si no tiene botón, `None`. La usa la
    /// fachada para materializar el `UnityEngine.UI.Button` de la
    /// entidad (mismo patrón que Rigidbody con `GetBodyHandle`).
    fn ui_button_info(&self, _entity_id: u64) -> Option<bool> {
        None
    }

    /// Crea una entidad NUEVA en la escena viva (bloque de
    /// instanciación): malla, transformada, física inferida de la malla
    /// y, si el spec trae clase, el componente de script declarado (la
    /// instancia C# la crea la app en su reconciliación, no aquí).
    /// Devuelve el id asignado, o `None` si el puente no crea entidades
    /// o el spec es inaceptable (p. ej. un padre que no existe).
    ///
    /// La aplicación es INMEDIATA, no diferida como la carga de escenas:
    /// quien llama es un script en su Update/Awake y ningún Mutex de
    /// escena o física está retenido en ese punto del frame, así que el
    /// id devuelto ya es utilizable por el propio script en la misma
    /// llamada (semántica de `Instantiate` de Unity).
    fn spawn_entity(&self, _spec: &SpawnSpec) -> Option<u64> {
        None
    }

    /// Instancia un Prefab en la escena viva (bloque de instanciación
    /// desde `.prefab.json`): el motor ya resolvió la ruta y cargó el
    /// archivo, así que este método solo recibe la ruta final (por si
    /// el puente quiere registrar de dónde vino) y la posición de
    /// mundo de la raíz. Devuelve el id de la entidad raíz creada, o
    /// `None` si el puente no soporta prefabs o la carga/instanciación
    /// falló (el motivo va al log del lado que la implementa). Por
    /// defecto no hace nada, igual que `spawn_entity`.
    fn instantiate_prefab(&self, _path: &str, _position: [f32; 3]) -> Option<u64> {
        None
    }

    /// Destruye una entidad de la escena viva: sale del grafo (sus
    /// hijos se reemparentan, la semántica de borrado del editor) y su
    /// cuerpo y colliders salen del mundo de Rapier. Las instancias de
    /// script que tuviera las dispone la reconciliación de la app en el
    /// frame en curso (su `OnDestroy` corre ahí, nunca dentro de esta
    /// llamada). Devuelve `true` si la entidad existía.
    fn destroy_entity(&self, _entity_id: u64) -> bool {
        false
    }

    /// Marca una entidad con DontDestroyOnLoad de Unity: el cambio de
    /// escena no la destruye a ella ni a sus descendientes (el
    /// `SceneManager` las suma a la escena nueva, con sus ids intactos).
    /// `Destroy` sigue pudiendo destruirla. Devuelve `true` si la
    /// entidad existe.
    fn dont_destroy_on_load(&self, _entity_id: u64) -> bool {
        false
    }

    /// Consulta DontDestroyOnLoad de una entidad viva: `Some(true)`
    /// si ella o un ancestro lleva la marca (el subárbol de una
    /// raíz marcada sobrevive entero, como en Unity), `Some(false)`
    /// si existe sin marca en su cadena y `None` si no existe. La
    /// usa la fachada (`Object.IsDontDestroyOnLoad`) y quien purga
    /// colas por cambio de escena/Stop sin borrar supervivientes.
    /// Por defecto `None`: sin puente no se inventa supervivencia.
    fn is_dont_destroy_on_load(&self, _entity_id: u64) -> Option<bool> {
        None
    }

    /// Clona una entidad viva con todo su subárbol (petición de
    /// `Object.Instantiate` desde C#): la raíz copia nace como hermana
    /// de la original, con los cuerpos físicos de las copias creados y
    /// los scripts de las copias encolados para la reconciliación.
    /// Devuelve el id de la raíz copia, o `None` si la entidad no
    /// existe o el motor no soporta clonar. Por defecto no hace nada.
    fn clone_entity(&self, _entity_id: u64) -> Option<u64> {
        None
    }

    /// Crea una entidad VACÍA en la escena viva (paquete 4): como el
    /// `new GameObject()` de Unity — solo Transform, sin malla, sin
    /// física y sin script. Devuelve su id, o `None` si no se pudo
    /// crear. Por defecto sin puente.
    fn create_empty_entity(&self, _name: &str) -> Option<u64> {
        None
    }

    /// Contenido del `.so.json` del ScriptableObject con este guid
    /// (paquete 2): el runtime lo usa para resolver un campo
    /// ScriptableObject al asset compartido. `None` si el guid no está
    /// en el índice (`assets/.glass/guids.json`) o el archivo no se
    /// puede leer. Por defecto sin índice.
    fn scriptable_object_json(&self, _guid: &str) -> Option<String> {
        None
    }

    /// Activa o desactiva una entidad (la base de los pools): una
    /// entidad inactiva no se dibuja, y su cuerpo sale del mundo físico
    /// al desactivarla y vuelve a crearse —desde su `PhysicsData` y la
    /// forma inferida de su malla— al reactivarla. Devuelve `true` si
    /// la entidad existe.
    fn set_entity_active(&self, _entity_id: u64, _active: bool) -> bool {
        false
    }

    /// Fija la niebla de la escena en vivo (color RGB lineal, cerca y
    /// lejos): escribe el `FogData` de la primera entidad que lo
    /// tenga (la app lo lee cada frame). Pensado para sistemas de
    /// clima en scripts. Devuelve `true` si había niebla que fijar.
    fn set_fog(&self, _color: [f32; 3], _near: f32, _far: f32) -> bool {
        false
    }

    /// Fija el FOV (grados) de la cámara principal en vivo: escribe
    /// el `CameraData` de la cámara main (la app lo lee cada frame).
    /// Pensado para miras con zoom en scripts. Devuelve `true` si
    /// había cámara principal que ajustar.
    fn set_camera_fov(&self, _fov: f32) -> bool {
        false
    }

    /// Primera entidad ACTIVA con ese nombre exacto, en orden de
    /// escena (la búsqueda de `GameObject.Find` de Unity: solo
    /// activas). `None` si no hay ninguna.
    fn find_entity_by_name(&self, _name: &str) -> Option<u64> {
        None
    }

    /// Todas las entidades ACTIVAS con ese tag exacto, en orden de
    /// escena (las búsquedas por tag de Unity: solo activas).
    fn find_entities_by_tag(&self, _tag: &str) -> Vec<u64> {
        Vec::new()
    }

    /// La entidad de cámara activa número `index` en orden de
    /// escena (0 = la primera). `None` si no hay tantas.
    fn find_camera_entity(&self, _index: usize) -> Option<u64> {
        None
    }

    /// El tag de una entidad; `None` si no existe.
    fn get_entity_tag(&self, _entity_id: u64) -> Option<String> {
        None
    }

    /// activeSelf autorado de una entidad; `None` si no existe
    /// (.153: ancestro inactivo sin script invisible a la fachada).
    fn get_entity_active(&self, _entity_id: u64) -> Option<bool> {
        None
    }

    /// El nombre de capa de una entidad (la escena guarda la capa
    /// como nombre, p. ej. "Default"; el índice 0-31 lo resuelve la
    /// fachada con su tabla LayerMask); `None` si no existe
    /// (frente núcleo: GameObject.layer).
    fn get_entity_layer(&self, _entity_id: u64) -> Option<String> {
        None
    }

    /// Escribe el nombre de capa de una entidad. `false` si no existe.
    fn set_entity_layer(&self, _entity_id: u64, _layer: &str) -> bool {
        false
    }

    /// Reordena la entidad entre sus hermanos (índice acotado al
    /// rango válido). `false` si la entidad no existe (frente
    /// núcleo: Transform.SetSiblingIndex/SetAsFirst/LastSibling).
    fn set_sibling_index(&self, _entity_id: u64, _index: usize) -> bool {
        false
    }

    /// True si la entidad tiene RectTransform (objeto de UI): en Unity
    /// su `transform` ES un RectTransform y el código hace
    /// `transform as RectTransform` sin comprobar null.
    fn has_rect_transform(&self, _entity_id: u64) -> bool {
        false
    }

    /// True si la entidad declara el componente nativo `nombre` en su
    /// lista de componentes (p. ej. "CanvasGroup"): la fachada lo
    /// materializa en GetComponent como en Unity.
    fn has_component(&self, _entity_id: u64, _nombre: &str) -> bool {
        false
    }

    /// CanvasGroup serializado de la entidad: (alpha, banderas) con
    /// bit0 interactable, bit1 blocksRaycasts, bit2
    /// ignoreParentGroups; `None` si la entidad no tiene grupo.
    fn canvas_group(&self, _entity_id: u64) -> Option<(f32, i32)> {
        None
    }

    /// Escribe el CanvasGroup nativo (la fachada C# es la dueña del
    /// valor en Play; el pintor compone el alfa desde este dato).
    fn set_canvas_group(&self, _entity_id: u64, _alpha: f32, _banderas: i32) -> bool {
        false
    }

    /// Filtros de audio serializados de la entidad como JSON
    /// (`AudioFiltersData`, .151): la fachada los aplica al
    /// materializar cada filtro importado. `None` sin filtros.
    fn audio_filters_json(&self, _entity_id: u64) -> Option<String> {
        None
    }

    /// Clases de script declaradas por la entidad: la fachada las usa
    /// para materializar el componente en GetComponent antes de que
    /// la reconciliación del frame cree la instancia (Unity devuelve
    /// el componente de un clon en el acto).
    fn entity_script_classes(&self, _entity_id: u64) -> Vec<String> {
        Vec::new()
    }

    /// Sobre JSON de datos serializados de un script de la entidad:
    /// la fachada lo aplica al materializar el componente en
    /// GetComponent (clon recién instanciado), porque en Unity los
    /// campos serializados ya vienen puestos al devolverlo y la
    /// reconciliación del frame llegaría tarde.
    fn entity_script_data(&self, _entity_id: u64, _clase: &str) -> Option<String> {
        None
    }

    /// Número de entidades de la escena viva, o `None` sin puente.
    fn entity_count(&self) -> Option<usize> {
        None
    }

    /// Devuelve TODOS los pares (entity_id, transform) de la escena
    /// en una sola lectura.
    ///
    /// El host lo usa para cruzar la frontera FFI una única vez por
    /// frame en lugar de N veces (ver `get_transforms_batch`). El
    /// default vacío es deliberado: un puente que no soporte lotes
    /// simplemente reporta N = 0 y C# cae al camino de una entidad
    /// por llamada, sin romper nada.
    fn all_transforms(&self) -> Vec<(u64, TransformFfi)> {
        Vec::new()
    }

    /// (cuerpos, colliders) del mundo físico vivo, o `None` sin puente.
    /// Son los conteos del propio Rapier (`RigidBodySet::len` /
    /// `ColliderSet::len` a través de `PhysicsWorld`), no una
    /// contabilidad paralela: es la cifra que un generador usa para
    /// verificar que tras borrar una sala todo volvió a la base.
    fn physics_counts(&self) -> Option<(usize, usize)> {
        None
    }
}

/// Puente inerte: usado antes de que exista una escena real y en tests.
pub struct NullBridge;
impl SceneBridge for NullBridge {
    fn get_transform(&self, _: u64) -> Option<TransformFfi> {
        None
    }
    fn set_transform(&self, _: u64, _: TransformFfi) -> bool {
        false
    }
}

static SCENE_BRIDGE: OnceLock<RwLock<Box<dyn SceneBridge>>> = OnceLock::new();

/// Empaqueta un handle generacional de material: indice de slot en los 24
/// bits bajos y generacion en los 8 altos. Si el indice no cabe en 24 bits
/// devuelve 0, que nunca es un handle valido.
pub fn empaquetar_handle(indice: u32, generacion: u32) -> u32 {
    if indice > 0x00FF_FFFF {
        return 0;
    }
    ((generacion & 0xFF) << 24) | indice
}

/// Desempaqueta un handle generacional: devuelve (indice, generacion).
pub fn desempaquetar_handle(handle: u32) -> (u32, u32) {
    (handle & 0x00FF_FFFF, handle >> 24)
}

/// Puente de materiales (M5): da a C# acceso a los materiales compartidos e
/// instanciados de los `MeshRenderer`. Los handles son generacionales: uno
/// obsoleto devuelve error explicito y nunca escribe.
pub trait MaterialBridge: Send + Sync + 'static {
    /// Handle del material compartido efectivo del rango, o `None` si la
    /// entidad no tiene mesh o el rango no existe.
    fn material_shared_handle(&self, _entity_id: u64, _range: u32) -> Option<u32> {
        None
    }

    /// Handle de la instancia del rango, creandola desde el material efectivo
    /// si no existe. `None` en los mismos casos que el compartido.
    fn material_instance_handle(&self, _entity_id: u64, _range: u32) -> Option<u32> {
        None
    }

    /// Nombre del compartido; `None` si el handle es obsoleto o no es un compartido.
    fn material_shared_name(&self, _handle: u32) -> Option<String> {
        None
    }

    /// `MaterialData` completo como JSON snake_case; `None` si el handle es obsoleto.
    fn material_get_json(&self, _handle: u32) -> Option<String> {
        None
    }

    /// Asigna por nombre el material compartido del rango.
    fn material_set_shared(&self, _entity_id: u64, _range: u32, _nombre: &str) -> Result<(), String> {
        Err("puente de materiales no conectado".to_string())
    }

    /// Fusiona un JSON parcial sobre el material del handle.
    fn material_set_json(&self, _handle: u32, _json: &str) -> Result<(), String> {
        Err("puente de materiales no conectado".to_string())
    }

    /// Libera la instancia; `false` si el handle es obsoleto o es un compartido.
    fn material_release_instance(&self, _handle: u32) -> bool {
        false
    }

    /// Numero de rangos de material; 0 sin mesh o con el modelo sin cargar.
    fn material_range_count(&self, _entity_id: u64) -> u32 {
        0
    }

    /// Ultimo error del puente, "" si no hay.
    fn material_last_error(&self) -> String {
        String::new()
    }

    /// Handle del material compartido por nombre de activo, o None.
    fn material_by_name_handle(&self, _nombre: &str) -> Option<u32> {
        None
    }

    /// Color de MaterialPropertyBlock por (entidad, indice de material);
    /// `range = -1` es el bloque de todo el renderer, como el overload
    /// sin indice de Unity. `color = None` limpia ese bloque.
    fn material_set_property_color(
        &self,
        _entity_id: u64,
        _range: i32,
        _color: Option<[f32; 4]>,
    ) -> Result<(), String> {
        Err("puente de materiales no conectado".to_string())
    }
}

/// Puente de materiales inerte: usa todos los valores por defecto.
pub struct NullMaterialBridge;
impl MaterialBridge for NullMaterialBridge {}

static MATERIAL_BRIDGE: OnceLock<RwLock<Box<dyn MaterialBridge>>> = OnceLock::new();

/// Error producido en la capa FFI (p. ej. UTF-8 invalido) antes de llegar al
/// puente. Tiene prioridad sobre el del puente en `material_last_error`.
static MATERIAL_FFI_ERROR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn get_material_bridge_cell() -> &'static RwLock<Box<dyn MaterialBridge>> {
    MATERIAL_BRIDGE.get_or_init(|| RwLock::new(Box::new(NullMaterialBridge)))
}

/// Registra el puente de materiales del motor.
pub fn register_material_bridge(bridge: Box<dyn MaterialBridge>) {
    if let Ok(mut cell) = get_material_bridge_cell().write() {
        *cell = bridge;
    }
    material_clear_ffi_error();
}

pub(crate) fn material_set_ffi_error(msg: String) {
    if let Ok(mut e) = MATERIAL_FFI_ERROR.lock() {
        *e = msg;
    }
}

pub(crate) fn material_clear_ffi_error() {
    if let Ok(mut e) = MATERIAL_FFI_ERROR.lock() {
        e.clear();
    }
}

pub(crate) fn material_shared_handle(entity_id: u64, range: u32) -> Option<u32> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_shared_handle(entity_id, range)
    } else {
        None
    }
}

pub(crate) fn material_set_property_color(
    entity_id: u64,
    range: i32,
    color: Option<[f32; 4]>,
) -> Result<(), String> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_set_property_color(entity_id, range, color)
    } else {
        Err("puente de materiales no conectado".to_string())
    }
}

pub(crate) fn material_instance_handle(entity_id: u64, range: u32) -> Option<u32> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_instance_handle(entity_id, range)
    } else {
        None
    }
}

pub(crate) fn material_shared_name(handle: u32) -> Option<String> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_shared_name(handle)
    } else {
        None
    }
}

pub(crate) fn material_get_json(handle: u32) -> Option<String> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_get_json(handle)
    } else {
        None
    }
}

pub(crate) fn material_set_shared(entity_id: u64, range: u32, nombre: &str) -> Result<(), String> {
    material_clear_ffi_error();
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_set_shared(entity_id, range, nombre)
    } else {
        Err("candado del puente de materiales envenenado".to_string())
    }
}

pub(crate) fn material_set_json(handle: u32, json: &str) -> Result<(), String> {
    material_clear_ffi_error();
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_set_json(handle, json)
    } else {
        Err("candado del puente de materiales envenenado".to_string())
    }
}

pub(crate) fn material_release_instance(handle: u32) -> bool {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_release_instance(handle)
    } else {
        false
    }
}

pub(crate) fn material_range_count(entity_id: u64) -> u32 {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_range_count(entity_id)
    } else {
        0
    }
}

pub(crate) fn material_by_name_handle(nombre: &str) -> Option<u32> {
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_by_name_handle(nombre)
    } else {
        None
    }
}

pub(crate) fn material_last_error() -> String {
    if let Ok(e) = MATERIAL_FFI_ERROR.lock() {
        if !e.is_empty() {
            return e.clone();
        }
    }
    if let Ok(cell) = get_material_bridge_cell().read() {
        cell.material_last_error()
    } else {
        String::new()
    }
}


/// Puente de mallas dinámicas (Mesh de Unity): hoy colores por vértice
/// (`Mesh.colors32`/`colors`). La instancia (`MeshFilter.mesh`, clon en
/// Unity) tiñe solo su entidad; el compartido (`sharedMesh`) tiñe el
/// modelo para todas las entidades que lo dibujan.
pub trait MeshBridge: Send + Sync + 'static {
    fn mesh_set_vertex_colors(
        &self,
        _entity_id: u64,
        _shared: bool,
        _colors: &[[f32; 4]],
    ) -> Result<(), String> {
        Err("puente de mallas no conectado".to_string())
    }
    fn mesh_vertex_count(&self, _entity_id: u64) -> u32 {
        0
    }
}

pub struct NullMeshBridge;
impl MeshBridge for NullMeshBridge {}

static MESH_BRIDGE: OnceLock<RwLock<Box<dyn MeshBridge>>> = OnceLock::new();

fn get_mesh_bridge_cell() -> &'static RwLock<Box<dyn MeshBridge>> {
    MESH_BRIDGE.get_or_init(|| RwLock::new(Box::new(NullMeshBridge)))
}

pub fn register_mesh_bridge(bridge: Box<dyn MeshBridge>) {
    if let Ok(mut cell) = get_mesh_bridge_cell().write() {
        *cell = bridge;
    }
}

pub(crate) fn mesh_set_vertex_colors(
    entity_id: u64,
    shared: bool,
    colors: &[[f32; 4]],
) -> Result<(), String> {
    if let Ok(cell) = get_mesh_bridge_cell().read() {
        cell.mesh_set_vertex_colors(entity_id, shared, colors)
    } else {
        Err("candado del puente de mallas envenenado".to_string())
    }
}

pub(crate) fn mesh_vertex_count(entity_id: u64) -> u32 {
    if let Ok(cell) = get_mesh_bridge_cell().read() {
        cell.mesh_vertex_count(entity_id)
    } else {
        0
    }
}

fn get_bridge_cell() -> &'static RwLock<Box<dyn SceneBridge>> {
    SCENE_BRIDGE.get_or_init(|| RwLock::new(Box::new(NullBridge)))
}

/// Registers the engine scene bridge connecting C# runtime calls to the actual scene entities.
pub fn register_scene_bridge(bridge: Box<dyn SceneBridge>) {
    if let Ok(mut cell) = get_bridge_cell().write() {
        *cell = bridge;
    }
}

pub(crate) fn read_entity_transform(entity_id: u64) -> Option<TransformFfi> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_transform(entity_id)
    } else {
        None
    }
}

pub(crate) fn write_entity_transform(entity_id: u64, transform: TransformFfi) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_transform(entity_id, transform)
    } else {
        false
    }
}

/// Padre de la entidad (F-Dungeon); `None` = raíz o inexistente.
pub(crate) fn read_entity_parent(entity_id: u64) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_parent(entity_id)
    } else {
        None
    }
}

/// Número de hijos directos sin clonar la lista (recorrido de
/// subárbol en teardown/SetActive/GetComponentsInChildren).
pub(crate) fn read_entity_child_count(entity_id: u64) -> usize {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_child_count(entity_id)
    } else {
        0
    }
}

/// Hijo directo por índice sin clonar la lista.
pub(crate) fn read_entity_child(entity_id: u64, index: usize) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_child(entity_id, index)
    } else {
        None
    }
}

/// Nombre real de la entidad (F-Dungeon).
pub(crate) fn read_entity_name(entity_id: u64) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_entity_name(entity_id)
    } else {
        None
    }
}

/// Reparenta la entidad (F-Dungeon); `None` = raíz.
pub(crate) fn write_entity_parent(entity_id: u64, parent_id: Option<u64>) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_parent(entity_id, parent_id)
    } else {
        false
    }
}

/// Transform de mundo de la entidad (F-Dungeon).
pub(crate) fn read_entity_world_transform(entity_id: u64) -> Option<TransformFfi> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_world_transform(entity_id)
    } else {
        None
    }
}

/// Escribe posición y rotación de mundo de la entidad (F-Dungeon).
pub(crate) fn write_entity_world_transform(
    entity_id: u64,
    position: [f32; 3],
    rotation_quat: [f32; 4],
) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_world_transform(entity_id, position, rotation_quat)
    } else {
        false
    }
}

/// Lee el lote completo de transforms de la escena activa.
///
/// Análoga a `read_entity_transform`, pero devuelve todos los pares
/// con una sola toma del candado del puente. Si el puente no está
/// registrado o el candado está envenenado se devuelve un vector
/// vacío: el lote vacío es un estado válido, no un error (el
/// contrato FFI sólo distingue tamaños, no fallos de lectura).
pub(crate) fn read_all_transforms() -> Vec<(u64, TransformFfi)> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.all_transforms()
    } else {
        Vec::new()
    }
}

/// Reenvía al motor una petición de carga de escena procedente de C#.
pub(crate) fn request_scene_load(name: &str) -> Result<(), SceneLoadRejection> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.request_scene_load(name)
    } else {
        Err(SceneLoadRejection::Unavailable(
            "puente de escena bloqueado por un hilo en pánico".to_string(),
        ))
    }
}

/// Contenido del `.so.json` del ScriptableObject con este guid (paquete
/// 2), o `None` si no hay índice o no se puede leer.
pub(crate) fn scriptable_object_json(guid: &str) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.scriptable_object_json(guid)
    } else {
        None
    }
}

pub(crate) fn read_active_scene_name() -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.active_scene_name()
    } else {
        None
    }
}

pub(crate) fn read_available_scenes() -> Vec<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.available_scenes()
    } else {
        Vec::new()
    }
}

/// Reenvía al motor un `Animator.Play` procedente de C#.
pub(crate) fn animator_play(entity_id: u64, clip: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_play(entity_id, clip)
    } else {
        false
    }
}

/// Fija un parámetro del controlador (bloque FSM) a través del puente
/// activo; sin puente, no hace nada.
pub(crate) fn animator_set_param(entity_id: u64, param: &str, kind: i32, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_set_param(entity_id, param, kind, value)
    } else {
        false
    }
}

/// Estado actual de la máquina (bloque FSM) a través del puente activo.
pub(crate) fn animator_current_state(entity_id: u64) -> String {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_current_state(entity_id)
    } else {
        String::new()
    }
}

/// Salto con fundido (bloque FSM) a través del puente activo.
pub(crate) fn animator_crossfade(entity_id: u64, name: &str, fade: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_crossfade(entity_id, name, fade)
    } else {
        false
    }
}


/// Relojes de la máquina de estados (PE-3), en el mismo orden que
/// `bindings::StateTimes`: (state_time, state_duration, fade_from_time,
/// fade_from_duration, in_transition, fade_duration, fade_elapsed).
/// Tiempos y duraciones en segundos.
pub type AnimatorStateClocks = (f32, f32, f32, f32, bool, f32, f32);

/// Fija un parámetro vector a través del puente activo.
pub(crate) fn animator_set_vector(entity_id: u64, param: &str, value: [f32; 3]) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_set_vector(entity_id, param, value)
    } else {
        false
    }
}

/// Lee un parámetro vector a través del puente activo; sin puente, `None`.
pub(crate) fn animator_get_vector(entity_id: u64, param: &str) -> Option<[f32; 3]> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_get_vector(entity_id, param)
    } else {
        None
    }
}

/// Lee un parámetro del controlador (PE-2) a través del puente activo;
/// sin puente, `None`.
pub(crate) fn animator_get_param(entity_id: u64, param: &str) -> Option<f32> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_get_param(entity_id, param)
    } else {
        None
    }
}

/// Pone un parámetro a 0.0 (PE-2) a través del puente activo.
pub(crate) fn animator_reset_trigger(entity_id: u64, param: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_reset_trigger(entity_id, param)
    } else {
        false
    }
}

/// Número de parámetros declarados (PE-2) a través del puente activo.
pub(crate) fn animator_parameter_count(entity_id: u64) -> Option<i32> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_parameter_count(entity_id)
    } else {
        None
    }
}

/// i-ésimo parámetro declarado (PE-2) a través del puente activo.
pub(crate) fn animator_parameter_at(entity_id: u64, index: i32) -> Option<(String, i32)> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_parameter_at(entity_id, index)
    } else {
        None
    }
}

/// Nombres de estado (PE-3) a través del puente activo.
pub(crate) fn animator_state_names(entity_id: u64) -> Option<(String, String)> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_state_names(entity_id)
    } else {
        None
    }
}

/// Relojes de la máquina (PE-3) a través del puente activo.
pub(crate) fn animator_state_times(entity_id: u64) -> Option<AnimatorStateClocks> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_state_times(entity_id)
    } else {
        None
    }
}

/// Presencia de controlador (PE-4) a través del puente activo.
pub(crate) fn animator_has_controller(entity_id: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_has_controller(entity_id)
    } else {
        false
    }
}

/// Metadatos StateMachineBehaviour (JSON) a través del puente activo.
pub(crate) fn animator_state_machine_json(entity_id: u64) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.animator_state_machine_json(entity_id)
    } else {
        None
    }
}

/// Fija el color de la luz de la entidad a través del puente activo;
/// sin puente, no hace nada.
pub(crate) fn light_set_color(entity_id: u64, r: f32, g: f32, b: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_color(entity_id, r, g, b)
    } else {
        false
    }
}

/// Fija la intensidad de la luz de la entidad a través del puente activo;
/// sin puente, no hace nada.
pub(crate) fn light_set_intensity(entity_id: u64, intensity: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_intensity(entity_id, intensity)
    } else {
        false
    }
}

/// Lee la intensidad de la luz de la entidad a través del puente activo;
/// sin puente, devuelve `None`.
pub(crate) fn light_get_intensity(entity_id: u64) -> Option<f32> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_get_intensity(entity_id)
    } else {
        None
    }
}

/// Fija el tipo de la luz de la entidad a través del puente activo;
/// sin puente, no hace nada.
pub(crate) fn light_set_type(entity_id: u64, tipo: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_type(entity_id, tipo)
    } else {
        false
    }
}

/// Fija el rango de la luz de la entidad a través del puente activo;
/// sin puente, no hace nada.
pub(crate) fn light_set_range(entity_id: u64, range: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_range(entity_id, range)
    } else {
        false
    }
}

/// Fija los ángulos del cono Spot de la luz de la entidad a través del
/// puente activo; sin puente, no hace nada.
pub(crate) fn light_set_spot_angles(entity_id: u64, outer_deg: f32, inner_deg: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_spot_angles(entity_id, outer_deg, inner_deg)
    } else {
        false
    }
}

/// Fija el interruptor de sombra de la luz de la entidad a través del
/// puente activo; sin puente, no hace nada.
pub(crate) fn light_set_cast_shadow(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_set_cast_shadow(entity_id, value)
    } else {
        false
    }
}

/// Lee el interruptor de sombra de la luz de la entidad a través del
/// puente activo; sin puente, devuelve `None`.
pub(crate) fn light_get_cast_shadow(entity_id: u64) -> Option<bool> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.light_get_cast_shadow(entity_id)
    } else {
        None
    }
}

/// Despacha la mutación de `ui_text.text` al puente activo.
pub(crate) fn ui_set_text(entity_id: u64, text: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text(entity_id, text)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.font_size` al puente activo.
pub(crate) fn ui_set_font_size(entity_id: u64, size: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_font_size(entity_id, size)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.color` al puente activo.
pub(crate) fn ui_set_text_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.sprite` al puente activo.
pub(crate) fn ui_set_image_sprite(entity_id: u64, sprite: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_sprite(entity_id, sprite)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.color` al puente activo.
pub(crate) fn ui_set_image_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_raw_image.texture` al puente activo.
pub(crate) fn ui_set_raw_image_texture(entity_id: u64, texture: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_raw_image_texture(entity_id, texture)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_raw_image.color` al puente activo.
pub(crate) fn ui_set_raw_image_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_raw_image_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_raw_image.uv_rect` al puente activo.
pub(crate) fn ui_set_raw_image_uv_rect(entity_id: u64, x: f32, y: f32, w: f32, h: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_raw_image_uv_rect(entity_id, x, y, w, h)
    } else {
        false
    }
}

/// Despacha la mutación de `aspect_ratio_fitter.aspect_mode` al puente activo.
pub(crate) fn ui_set_aspect_ratio_fitter_mode(entity_id: u64, mode: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_aspect_ratio_fitter_mode(entity_id, mode)
    } else {
        false
    }
}

/// Despacha la mutación de `aspect_ratio_fitter.aspect_ratio` al puente activo.
pub(crate) fn ui_set_aspect_ratio_fitter_ratio(entity_id: u64, ratio: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_aspect_ratio_fitter_ratio(entity_id, ratio)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.bold` al puente activo (Text finos).
pub(crate) fn ui_set_text_bold(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_bold(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.italic` al puente activo (Text finos).
pub(crate) fn ui_set_text_italic(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_italic(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.auto_size` al puente activo (Text finos).
pub(crate) fn ui_set_text_auto_size(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_auto_size(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.min_size` al puente activo (Text finos).
pub(crate) fn ui_set_text_min_size(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_min_size(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_text.max_size` al puente activo (Text finos).
pub(crate) fn ui_set_text_max_size(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_text_max_size(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.image_type` al puente activo (Image finos).
pub(crate) fn ui_set_image_type(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_type(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.border` al puente activo (Image finos).
pub(crate) fn ui_set_image_border(entity_id: u64, l: f32, b: f32, r: f32, t: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_border(entity_id, l, b, r, t)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.fill_amount` al puente activo (Image finos).
pub(crate) fn ui_set_image_fill_amount(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_fill_amount(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.fill_method` al puente activo (Image finos).
pub(crate) fn ui_set_image_fill_method(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_fill_method(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_image.fill_origin` al puente activo (Image finos).
pub(crate) fn ui_set_image_fill_origin(entity_id: u64, value: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_image_fill_origin(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.normal` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_normal(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_normal(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.highlighted` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_highlighted(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_highlighted(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.pressed` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_pressed(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_pressed(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.selected` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_selected(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_selected(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.disabled` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_disabled(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_disabled(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.color_multiplier` al puente activo (Button finos).
pub(crate) fn ui_set_button_color_multiplier(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color_multiplier(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.colors.fade_duration` al puente activo (Button finos).
pub(crate) fn ui_set_button_fade_duration(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_fade_duration(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.transition` al puente activo (Button finos).
pub(crate) fn ui_set_button_transition(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_transition(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.text` al puente activo (InputField finos).
pub(crate) fn ui_set_input_text(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_text(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.placeholder` al puente activo (InputField finos).
pub(crate) fn ui_set_input_placeholder(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_placeholder(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.font_size` al puente activo (InputField finos).
pub(crate) fn ui_set_input_font_size(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_font_size(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.color` al puente activo (InputField finos).
pub(crate) fn ui_set_input_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.content_type` al puente activo (InputField finos).
pub(crate) fn ui_set_input_content_type(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_content_type(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_input_field.character_limit` al puente activo (InputField finos).
pub(crate) fn ui_set_input_character_limit(entity_id: u64, value: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_input_character_limit(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_toggle.is_on` al puente activo (Toggle).
pub(crate) fn ui_set_toggle_is_on(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_toggle_is_on(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_toggle.graphic` al puente activo (Toggle).
pub(crate) fn ui_set_toggle_graphic(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_toggle_graphic(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_toggle.group` al puente activo (Toggle).
pub(crate) fn ui_set_toggle_group(entity_id: u64, value: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_toggle_group(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_toggle_group.allow_switch_off` al puente activo.
pub(crate) fn ui_set_toggle_group_allow_switch_off(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_toggle_group_allow_switch_off(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.min_value` al puente activo.
pub(crate) fn ui_set_slider_min_value(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_min_value(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.max_value` al puente activo.
pub(crate) fn ui_set_slider_max_value(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_max_value(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.value` al puente activo.
pub(crate) fn ui_set_slider_value(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_value(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.whole_numbers` al puente activo.
pub(crate) fn ui_set_slider_whole_numbers(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_whole_numbers(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.direction` al puente activo.
pub(crate) fn ui_set_slider_direction(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_direction(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.fill_color` al puente activo.
pub(crate) fn ui_set_slider_fill_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_fill_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_slider.handle_color` al puente activo.
pub(crate) fn ui_set_slider_handle_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_slider_handle_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_scrollbar.value` al puente activo.
pub(crate) fn ui_set_scrollbar_value(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scrollbar_value(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_scrollbar.size` al puente activo.
pub(crate) fn ui_set_scrollbar_size(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scrollbar_size(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_scrollbar.number_of_steps` al puente activo.
pub(crate) fn ui_set_scrollbar_number_of_steps(entity_id: u64, value: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scrollbar_number_of_steps(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_scrollbar.direction` al puente activo.
pub(crate) fn ui_set_scrollbar_direction(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scrollbar_direction(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_scrollbar.handle_color` al puente activo.
pub(crate) fn ui_set_scrollbar_handle_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scrollbar_handle_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_dropdown.options` al puente activo.
pub(crate) fn ui_set_dropdown_options(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_dropdown_options(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_dropdown.value` al puente activo.
pub(crate) fn ui_set_dropdown_value(entity_id: u64, value: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_dropdown_value(entity_id, value)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_shadow.effect_color` al puente activo.
pub(crate) fn ui_set_shadow_effect_color(
    entity_id: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_shadow_effect_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_shadow.effect_distance` al puente activo.
pub(crate) fn ui_set_shadow_effect_distance(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_shadow_effect_distance(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_outline.effect_color` al puente activo.
pub(crate) fn ui_set_outline_effect_color(
    entity_id: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_outline_effect_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_outline.effect_distance` al puente activo.
pub(crate) fn ui_set_outline_effect_distance(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_outline_effect_distance(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_outline.use_graphic_alpha` al puente activo.
pub(crate) fn ui_set_outline_use_graphic_alpha(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_outline_use_graphic_alpha(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_mask.show_mask_graphic` al puente activo.
pub(crate) fn ui_set_mask_show_mask_graphic(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_mask_show_mask_graphic(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_horizontal(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_horizontal(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_vertical(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_vertical(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_movement_type(entity_id: u64, value: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_movement_type(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_elasticity(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_elasticity(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_inertia(entity_id: u64, value: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_inertia(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_deceleration_rate(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_deceleration_rate(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_scroll_sensitivity(entity_id: u64, value: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_scroll_sensitivity(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_content(entity_id: u64, value: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_content(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_horizontal_scrollbar(entity_id: u64, value: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_horizontal_scrollbar(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_vertical_scrollbar(entity_id: u64, value: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_vertical_scrollbar(entity_id, value)
    } else {
        false
    }
}
/// Despacha la mutación de `ui_scroll_rect` al puente activo.
pub(crate) fn ui_set_scroll_rect_normalized_position(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_scroll_rect_normalized_position(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `ui_button.target_graphic_color` al puente activo.
pub(crate) fn ui_set_button_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_button_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `rect_transform.anchored_position` al puente activo.
pub(crate) fn ui_set_anchored_pos(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_anchored_pos(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `rect_transform.size_delta` al puente activo.
pub(crate) fn ui_set_size_delta(entity_id: u64, w: f32, h: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_size_delta(entity_id, w, h)
    } else {
        false
    }
}

/// Despacha la mutación de `background-color` al puente activo.
pub(crate) fn ui_set_background_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_background_color(entity_id, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `border-radius` al puente activo.
pub(crate) fn ui_set_border_radius(entity_id: u64, tl: f32, tr: f32, br: f32, bl: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_border_radius(entity_id, tl, tr, br, bl)
    } else {
        false
    }
}

/// Despacha la mutación de `opacity` al puente activo.
pub(crate) fn ui_set_opacity(entity_id: u64, opacity: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_opacity(entity_id, opacity)
    } else {
        false
    }
}

/// Despacha la mutación de `overflow` al puente activo.
pub(crate) fn ui_set_overflow(entity_id: u64, overflow: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_overflow(entity_id, overflow)
    } else {
        false
    }
}

/// Despacha la mutación de `letter-spacing` al puente activo.
pub(crate) fn ui_set_letter_spacing(entity_id: u64, px: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_letter_spacing(entity_id, px)
    } else {
        false
    }
}

/// Despacha la mutación de `border` al puente activo.
pub(crate) fn ui_set_border(entity_id: u64, width: f32, r: f32, g: f32, b: f32, a: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_border(entity_id, width, r, g, b, a)
    } else {
        false
    }
}

/// Despacha la mutación de `anchor_min` al puente activo.
pub(crate) fn ui_set_anchor_min(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_anchor_min(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `anchor_max` al puente activo.
pub(crate) fn ui_set_anchor_max(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_anchor_max(entity_id, x, y)
    } else {
        false
    }
}

/// Despacha la mutación de `pivot` al puente activo.
pub(crate) fn ui_set_pivot(entity_id: u64, x: f32, y: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_pivot(entity_id, x, y)
    } else {
        false
    }
}

/// Entidad del último arrastre del Canvas a través del puente activo.
pub(crate) fn ui_dragged_id() -> u64 {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_dragged_id()
    } else {
        0
    }
}

/// Info del botón nativo de la entidad a través del puente activo
/// (F10): `Some(interactable)` si la entidad tiene `ui_button`.
pub(crate) fn ui_button_info(entity_id: u64) -> Option<bool> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_button_info(entity_id)
    } else {
        None
    }
}

/// Casilla de la última suelta a través del puente activo.
pub(crate) fn ui_drop_target_id() -> u64 {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_drop_target_id()
    } else {
        0
    }
}

/// Reenvía al motor un spawn de entidad procedente de C#.
pub(crate) fn spawn_entity(spec: &SpawnSpec) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.spawn_entity(spec)
    } else {
        None
    }
}

/// Reenvía al motor una instanciación de prefab procedente de C#.
pub(crate) fn instantiate_prefab(path: &str, position: [f32; 3]) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.instantiate_prefab(path, position)
    } else {
        None
    }
}


/// Reenvía al motor un destroy de entidad procedente de C#.
pub(crate) fn destroy_entity(entity_id: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.destroy_entity(entity_id)
    } else {
        false
    }
}

/// Reenvía al motor un DontDestroyOnLoad procedente de C#.
pub(crate) fn dont_destroy_on_load(entity_id: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.dont_destroy_on_load(entity_id)
    } else {
        false
    }
}

/// Consulta al motor si una entidad es superviviente
/// DontDestroyOnLoad (ella o un ancestro marcado). `None` si no
/// existe o no hay puente.
pub(crate) fn is_dont_destroy_on_load(entity_id: u64) -> Option<bool> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.is_dont_destroy_on_load(entity_id)
    } else {
        None
    }
}

/// Reenvía al motor un clon de entidad procedente de C#
/// (`Object.Instantiate` sobre un GameObject con entidad).
pub(crate) fn clone_entity(entity_id: u64) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.clone_entity(entity_id)
    } else {
        None
    }
}

/// Reenvía al motor la creación de una entidad vacía procedente de C#.
pub(crate) fn create_empty_entity(name: &str) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.create_empty_entity(name)
    } else {
        None
    }
}

/// Reenvía al motor un cambio de activo de entidad procedente de C#.
pub(crate) fn set_entity_active(entity_id: u64, active: bool) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_entity_active(entity_id, active)
    } else {
        false
    }
}

/// Reenvía al motor un cambio de niebla procedente de C#.
pub(crate) fn set_fog(color: [f32; 3], near: f32, far: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_fog(color, near, far)
    } else {
        false
    }
}

/// Reenvía al motor un cambio de FOV de la cámara principal.
pub(crate) fn set_camera_fov(fov: f32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_camera_fov(fov)
    } else {
        false
    }
}

/// Primera entidad activa con ese nombre exacto (búsqueda de escena).
pub(crate) fn find_entity_by_name(name: &str) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.find_entity_by_name(name)
    } else {
        None
    }
}

/// Todas las entidades activas con ese tag exacto, en orden de escena.
pub(crate) fn find_entities_by_tag(tag: &str) -> Vec<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.find_entities_by_tag(tag)
    } else {
        Vec::new()
    }
}

/// La entidad de cámara activa número `index` en orden de escena.
pub(crate) fn find_camera_entity(index: usize) -> Option<u64> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.find_camera_entity(index)
    } else {
        None
    }
}

/// El tag de una entidad de la escena viva.
pub(crate) fn get_entity_tag(entity_id: u64) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_entity_tag(entity_id)
    } else {
        None
    }
}

/// activeSelf autorado de una entidad de la escena viva.
pub(crate) fn get_entity_active(entity_id: u64) -> Option<bool> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_entity_active(entity_id)
    } else {
        None
    }
}

/// El nombre de capa de una entidad de la escena viva.
pub(crate) fn get_entity_layer(entity_id: u64) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.get_entity_layer(entity_id)
    } else {
        None
    }
}

/// Escribe el nombre de capa de una entidad de la escena viva.
pub(crate) fn set_entity_layer(entity_id: u64, layer: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_entity_layer(entity_id, layer)
    } else {
        false
    }
}

/// Reordena una entidad entre sus hermanos en la escena viva.
pub(crate) fn set_sibling_index(entity_id: u64, index: usize) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_sibling_index(entity_id, index)
    } else {
        false
    }
}

/// True si la entidad tiene RectTransform según el puente instalado.
pub(crate) fn has_rect_transform(entity_id: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.has_rect_transform(entity_id)
    } else {
        false
    }
}

/// True si la entidad declara el componente nativo según el puente.
pub(crate) fn has_component(entity_id: u64, nombre: &str) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.has_component(entity_id, nombre)
    } else {
        false
    }
}

/// Estado de cursor pedido por la fachada (Cursor.lockState/visible
/// de Unity): modo 0 None, 1 Locked, 2 Confined + visibilidad. La
/// app lo aplica a la ventana cada frame; sin esto el delta se
/// agotaba en el borde de la ventana y el pitch no llegaba al cielo.
static CURSOR_MODO: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static CURSOR_VISIBLE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub fn set_cursor(modo: i32, visible: bool) {
    CURSOR_MODO.store(modo, std::sync::atomic::Ordering::SeqCst);
    CURSOR_VISIBLE.store(visible, std::sync::atomic::Ordering::SeqCst);
}

pub fn cursor() -> (i32, bool) {
    (
        CURSOR_MODO.load(std::sync::atomic::Ordering::SeqCst),
        CURSOR_VISIBLE.load(std::sync::atomic::Ordering::SeqCst),
    )
}

/// Observabilidad de foco/grab del cursor, publicada por la app y
/// leída por el MCP (`glass_input_state`). Unity avisa de que el
/// estado del cursor puede cambiarlo el SO o el propio editor
/// (Escape, cambio de aplicación) y de que hay que comprobarlo al
/// recuperar el foco: sin separar lo pedido de lo conseguido, un
/// Locked que cae a Confined en la plataforma queda enmascarado.
/// - `solicitado_*`: lo que pidió la fachada (`Cursor.lockState`).
/// - `efectivo_modo`: intención tras las reglas de Play/Escape.
/// - `grab_actual`: resultado de la última llamada de grab
///   (0 None, 1 Locked, 2 Confined); `None` = desconocido (aún sin
///   aplicar, error, o foco perdido sin liberación confirmada).
/// - `visible_comandado`: visibilidad enviada a la ventana; winit
///   no la confirma, así que es comandada, no verificada.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorObservabilidad {
    pub solicitado_modo: i32,
    pub solicitado_visible: bool,
    pub efectivo_modo: i32,
    pub visible_comandado: bool,
    pub grab_actual: Option<i32>,
    pub grab_error: Option<String>,
    pub liberado_escape: bool,
    pub ventana_enfocada: Option<bool>,
    pub cambios_foco: u64,
    pub cambios_grab: u64,
    pub ultimo_motivo: String,
    /// Eventos de entrada recibidos de winit desde el arranque
    /// (teclado, botones de ratón, movimiento). Separan «el evento
    /// no llega a la ventana» (foco OS) de «llega pero no llega al
    /// personaje»: si no suben al pulsar, la ventana no tiene foco.
    pub eventos_teclado: u64,
    pub eventos_raton: u64,
    pub eventos_movimiento: u64,
}

impl Default for CursorObservabilidad {
    fn default() -> Self {
        Self {
            solicitado_modo: 0,
            solicitado_visible: true,
            efectivo_modo: 0,
            visible_comandado: true,
            grab_actual: None,
            grab_error: None,
            liberado_escape: false,
            ventana_enfocada: None,
            cambios_foco: 0,
            cambios_grab: 0,
            ultimo_motivo: "sin_aplicar".to_string(),
            eventos_teclado: 0,
            eventos_raton: 0,
            eventos_movimiento: 0,
        }
    }
}

impl CursorObservabilidad {
    /// Lo conseguido no coincide con la intención efectiva (p. ej.
    /// Locked pedido y Confined conseguido, o grab desconocido).
    pub fn mismatch(&self) -> bool {
        self.grab_actual != Some(self.efectivo_modo)
    }
}

static CURSOR_OBS: std::sync::Mutex<CursorObservabilidad> =
    std::sync::Mutex::new(CursorObservabilidad {
        solicitado_modo: 0,
        solicitado_visible: true,
        efectivo_modo: 0,
        visible_comandado: true,
        grab_actual: None,
        grab_error: None,
        liberado_escape: false,
        ventana_enfocada: None,
        cambios_foco: 0,
        cambios_grab: 0,
        ultimo_motivo: String::new(),
        eventos_teclado: 0,
        eventos_raton: 0,
        eventos_movimiento: 0,
    });

/// Línea de log exacta del estado del cursor: los mismos campos
/// que el MCP `glass_input_state`, para que una pasada limpia se
/// transcriba del log sin abrir el MCP. `visible` es comandada
/// (winit no la confirma) y se nombra así.
pub fn linea_log_cursor(obs: &CursorObservabilidad) -> String {
    let modo = |m: i32| match m {
        1 => "locked",
        2 => "confined",
        _ => "none",
    };
    format!(
        "Cursor: requested_mode={} requested_visible={} effective_mode={} commanded_visible={} grab_actual={} grab_error={} mismatch={} released_by_escape={} window_focused={} focus_changes={} grab_changes={} winit_keyboard_events={} winit_mouse_button_events={} winit_mouse_motion_events={} last_reason={}",
        modo(obs.solicitado_modo),
        obs.solicitado_visible,
        modo(obs.efectivo_modo),
        obs.visible_comandado,
        obs.grab_actual.map(modo).unwrap_or("unknown"),
        obs.grab_error.as_deref().unwrap_or("-"),
        obs.mismatch(),
        obs.liberado_escape,
        match obs.ventana_enfocada {
            Some(true) => "true",
            Some(false) => "false",
            None => "unknown",
        },
        obs.cambios_foco,
        obs.cambios_grab,
        obs.eventos_teclado,
        obs.eventos_raton,
        obs.eventos_movimiento,
        obs.ultimo_motivo,
    )
}

/// Clave de deduplicación del log: la línea sin los contadores
/// (que suben con cada evento winit y no deben loguear por frame).
fn clave_log_cursor(obs: &CursorObservabilidad) -> String {
    let mut sin = obs.clone();
    sin.cambios_foco = 0;
    sin.cambios_grab = 0;
    sin.eventos_teclado = 0;
    sin.eventos_raton = 0;
    sin.eventos_movimiento = 0;
    linea_log_cursor(&sin)
}

static CURSOR_LOG_ULTIMA: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Publica el estado observable; los contadores solo suben cuando
/// el foco o el grab cambian de verdad (publicar cada frame el
/// mismo estado no los infla). Al cambiar la tupla de estado se
/// loguea la línea exacta una sola vez (sin spam por frame).
pub fn publicar_cursor_observabilidad(mut nueva: CursorObservabilidad) {
    if let Ok(mut actual) = CURSOR_OBS.lock() {
        nueva.cambios_foco = actual.cambios_foco
            + u64::from(
                actual.ventana_enfocada.is_some()
                    && actual.ventana_enfocada != nueva.ventana_enfocada,
            );
        nueva.cambios_grab = actual.cambios_grab
            + u64::from(actual.grab_actual != nueva.grab_actual);
        *actual = nueva.clone();
    }
    let clave = clave_log_cursor(&nueva);
    if let Ok(mut ultima) = CURSOR_LOG_ULTIMA.lock() {
        if ultima.as_deref() != Some(clave.as_str()) {
            log::info!("{}", linea_log_cursor(&nueva));
            *ultima = Some(clave);
        }
    }
}

pub fn cursor_observabilidad() -> CursorObservabilidad {
    CURSOR_OBS
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// CanvasGroup de una entidad según el puente instalado.
pub(crate) fn canvas_group(entity_id: u64) -> Option<(f32, i32)> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.canvas_group(entity_id)
    } else {
        None
    }
}

/// Escribe el CanvasGroup nativo según el puente instalado.
pub(crate) fn set_canvas_group(entity_id: u64, alpha: f32, banderas: i32) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.set_canvas_group(entity_id, alpha, banderas)
    } else {
        false
    }
}

/// JSON de filtros de audio serializados según el puente instalado.
pub(crate) fn audio_filters_json(entity_id: u64) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.audio_filters_json(entity_id)
    } else {
        None
    }
}

/// Clases de script de una entidad según el puente instalado.
pub(crate) fn entity_script_classes(entity_id: u64) -> Vec<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.entity_script_classes(entity_id)
    } else {
        Vec::new()
    }
}

/// Sobre de datos de un script de una entidad según el puente.
pub(crate) fn entity_script_data(entity_id: u64, clase: &str) -> Option<String> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.entity_script_data(entity_id, clase)
    } else {
        None
    }
}

/// Número de entidades vivas según el puente instalado.
pub(crate) fn entity_count() -> Option<usize> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.entity_count()
    } else {
        None
    }
}

/// Conteos del mundo físico según el puente instalado.
pub(crate) fn physics_counts() -> Option<(usize, usize)> {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.physics_counts()
    } else {
        None
    }
}

#[cfg(test)]
mod material_handle_tests {
    use super::*;

    #[test]
    fn handle_ida_y_vuelta_con_indice_grande_y_generacion_255() {
        let h = empaquetar_handle(0x00FF_FFFE, 255);
        assert_ne!(h, 0);
        assert_eq!(desempaquetar_handle(h), (0x00FF_FFFE, 255));
    }

    #[test]
    fn indice_que_no_cabe_en_24_bits_da_cero() {
        assert_eq!(empaquetar_handle(0x0100_0000, 1), 0);
    }
}

/// Despacha la subida de malla UI personalizada al puente activo.
pub(crate) fn ui_set_custom_mesh(
    entity_id: u64,
    vertices: Vec<glass_core::ui_mesh::UiMeshVertex>,
    indices: Vec<u32>,
    texture_name: String,
) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_set_custom_mesh(entity_id, vertices, indices, texture_name)
    } else {
        false
    }
}

/// Despacha la liberación de malla UI personalizada al puente activo.
pub(crate) fn ui_clear_custom_mesh(entity_id: u64) -> bool {
    if let Ok(cell) = get_bridge_cell().read() {
        cell.ui_clear_custom_mesh(entity_id)
    } else {
        false
    }
}

#[cfg(test)]
mod cursor_observabilidad_tests {
    use super::*;

    fn obs(grab: Option<i32>, foco: Option<bool>) -> CursorObservabilidad {
        CursorObservabilidad {
            solicitado_modo: 1,
            solicitado_visible: false,
            efectivo_modo: 1,
            visible_comandado: false,
            grab_actual: grab,
            grab_error: None,
            liberado_escape: false,
            ventana_enfocada: foco,
            cambios_foco: 0,
            cambios_grab: 0,
            ultimo_motivo: "test".to_string(),
            eventos_teclado: 0,
            eventos_raton: 0,
            eventos_movimiento: 0,
        }
    }

    #[test]
    fn locked_que_cae_a_confined_es_mismatch_visible() {
        // El fallback de plataforma no se enmascara como Locked.
        assert!(obs(Some(2), Some(true)).mismatch());
        assert!(!obs(Some(1), Some(true)).mismatch());
        // Grab desconocido (foco perdido) también es mismatch.
        assert!(obs(None, Some(false)).mismatch());
    }

    #[test]
    fn linea_log_cursor_campos_exactos() {
        assert_eq!(
            linea_log_cursor(&obs(Some(1), Some(true))),
            "Cursor: requested_mode=locked requested_visible=false effective_mode=locked commanded_visible=false grab_actual=locked grab_error=- mismatch=false released_by_escape=false window_focused=true focus_changes=0 grab_changes=0 winit_keyboard_events=0 winit_mouse_button_events=0 winit_mouse_motion_events=0 last_reason=test"
        );
        let caida = linea_log_cursor(&obs(Some(2), Some(false)));
        assert!(caida.contains("grab_actual=confined"), "{caida}");
        assert!(caida.contains("mismatch=true"), "{caida}");
        assert!(caida.contains("window_focused=false"), "{caida}");
        assert!(linea_log_cursor(&obs(None, None)).contains("grab_actual=unknown"));
    }

    #[test]
    fn contadores_solo_suben_con_cambio_real() {
        publicar_cursor_observabilidad(obs(Some(1), Some(true)));
        let base = cursor_observabilidad();
        // Republicar lo mismo (cada frame) no infla contadores.
        publicar_cursor_observabilidad(obs(Some(1), Some(true)));
        let misma = cursor_observabilidad();
        assert_eq!(misma.cambios_foco, base.cambios_foco);
        assert_eq!(misma.cambios_grab, base.cambios_grab);
        // Perder foco y grab desconocido: +1 y +1.
        publicar_cursor_observabilidad(obs(None, Some(false)));
        let perdida = cursor_observabilidad();
        assert_eq!(perdida.cambios_foco, base.cambios_foco + 1);
        assert_eq!(perdida.cambios_grab, base.cambios_grab + 1);
    }
}
