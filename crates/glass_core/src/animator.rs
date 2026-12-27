//! Máquina de estados de animación v1 (estilo Animator de Unity, reducido).
//! Tipos serializables del controlador + `AnimatorData::advance`, que es la
//! lógica de decisión testeable (sin GPU ni ficheros): avanza el estado,
//! evalúa transiciones y devuelve qué clips/tiempos/peso tocan este frame.

use serde::{Deserialize, Serialize};
use crate::scene::AnimatorData;

/// Definición de un comportamiento de estado (StateMachineBehaviour)
/// serializado desde el controlador.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StateBehaviourDef {
    pub class: String,
    #[serde(default)]
    pub fields: std::collections::BTreeMap<String, serde_json::Value>,
}

/// Capa declarada del controlador.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayerDef {
    pub name: String,
    #[serde(default)]
    pub index: usize,
}

/// Metadatos de una máquina de estados del controlador.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StateMachineDef {
    pub path: String,
    #[serde(default)]
    pub layer_index: usize,
    #[serde(default)]
    pub behaviours: Vec<StateBehaviourDef>,
}

/// `Animator.StringToHash` de Unity: CRC32 IEEE del UTF-8, con la
/// cadena vacía en 0. Es el mismo hash que calcula la fachada C#, de
/// modo que editor, Rust y C# coinciden en `fullPathHash`,
/// `shortNameHash`, `tagHash` y `stateMachinePathHash`.
pub fn animator_string_to_hash(texto: &str) -> i32 {
    if texto.is_empty() {
        return 0;
    }
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in texto.bytes() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    (!crc) as i32
}

/// Nombre corto de una ruta Unity: segmento tras el último `.`.
pub fn ruta_nombre_corto(ruta: &str) -> &str {
    match ruta.rfind('.') {
        Some(pos) => &ruta[pos + 1..],
        None => ruta,
    }
}

// ---------------------------------------------------------------------------
// Tipos del controlador (serializables)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamKind {
    Bool,
    Float,
    Trigger,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamDef {
    pub name: String,
    pub kind: ParamKind,
    /// Valor por defecto (bool/trigger se guardan como 0/1).
    #[serde(default)]
    pub default: f32,
}

fn default_speed() -> f32 {
    1.0
}
fn default_loop() -> bool {
    true
}
fn default_fade() -> f32 {
    0.15
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDef {
    pub name: String,
    /// Nombre del clip dentro del .glb del modelo.
    pub clip: String,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default = "default_loop", rename = "loop")]
    pub r#loop: bool,
    /// Blend tree 1D opcional (Fase 4): si está presente, `clip` se
    /// ignora y la pose del estado mezcla los clips hijos según el
    /// parámetro.
    #[serde(default)]
    pub blend: Option<BlendTree1D>,
    /// Blend tree 2D opcional: si está presente, manda sobre
    /// `blend` y sobre `clip` (precedencia: blend2d > blend > clip).
    #[serde(default)]
    pub blend2d: Option<BlendTree2D>,
    /// Root motion: el desplazamiento del nodo raíz del clip
    /// mueve el transform de la entidad y la pose fija la raíz
    /// en su traslación de reposo.
    #[serde(default)]
    pub root_motion: bool,
    /// Eventos de animación declarados en este estado.
    #[serde(default)]
    pub events: Vec<AnimEvent>,
    /// Tag opcional del estado.
    #[serde(default)]
    pub tag: String,
    /// Capa del estado dentro del controlador.
    #[serde(default)]
    pub layer_index: usize,
    /// Ruta completa del estado (p. ej. "SM.Capa.Estado").
    #[serde(default)]
    pub full_path: String,
    /// Comportamientos asociados al estado.
    #[serde(default)]
    pub behaviours: Vec<StateBehaviourDef>,
}

impl StateDef {
    /// Devuelve `full_path` si está informado; si no, `name`.
    pub fn full_path_or_name(&self) -> &str {
        if self.full_path.is_empty() {
            &self.name
        } else {
            &self.full_path
        }
    }

    /// Nombre corto: segmento tras el último `.` de `full_path` o, en su
    /// defecto, tras el último `/` de `name`.
    pub fn short_name(&self) -> &str {
        if !self.full_path.is_empty() {
            if let Some(pos) = self.full_path.rfind('.') {
                &self.full_path[pos + 1..]
            } else {
                &self.full_path
            }
        } else if let Some(pos) = self.name.rfind('/') {
            &self.name[pos + 1..]
        } else {
            &self.name
        }
    }
}

/// Un hijo de un blend tree 1D: un clip que entra en la mezcla al
/// llegar el parámetro a su umbral.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendChild {
    /// Nombre del clip dentro del .glb del modelo.
    pub clip: String,
    /// Valor del parámetro al que este hijo pesa 1.
    pub threshold: f32,
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// Eventos de animación declarados en este hijo del blend tree.
    #[serde(default)]
    pub events: Vec<AnimEvent>,
}

/// Blend tree 1D (Fase 4): mezcla clips según un parámetro float,
/// estilo Unity: cada hijo pesa según la distancia del parámetro a
/// su umbral, con reparto lineal entre umbrales vecinos.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendTree1D {
    /// Nombre del parámetro float que gobierna la mezcla.
    pub param: String,
    pub children: Vec<BlendChild>,
}

/// Pesos de los hijos de un blend tree para un valor del parámetro.
/// Los hijos se ordenan por umbral; fuera de rango manda el hijo
/// extremo (peso 1); entre dos umbrales el reparto es lineal. Solo
/// se devuelven los hijos con peso > 0. Función pura.
pub fn blend_weights(tree: &BlendTree1D, value: f32) -> Vec<(&BlendChild, f32)> {
    let mut sorted: Vec<&BlendChild> = tree.children.iter().collect();
    sorted.sort_by(|a, b| a.threshold.partial_cmp(&b.threshold).unwrap_or(std::cmp::Ordering::Equal));
    // Auditoría M-22: thresholds duplicados se colapsan (manda el
    // PRIMERO del grupo en el JSON). Sin colapsar, justo por encima
    // del punto duplicado la mezcla saltaba de un hijo a otro.
    let mut slots: Vec<&BlendChild> = Vec::with_capacity(sorted.len());
    for c in sorted {
        let duplicado = slots
            .last()
            .map(|p: &&BlendChild| (p.threshold - c.threshold).abs() <= 1e-6)
            .unwrap_or(false);
        if !duplicado {
            slots.push(c);
        }
    }
    let sorted = slots;
    if sorted.is_empty() {
        return Vec::new();
    }
    if sorted.len() == 1 || value <= sorted[0].threshold {
        return vec![(sorted[0], 1.0)];
    }
    let last = sorted.len() - 1;
    if value >= sorted[last].threshold {
        return vec![(sorted[last], 1.0)];
    }
    for i in 0..last {
        let (a, b) = (sorted[i], sorted[i + 1]);
        if value >= a.threshold && value <= b.threshold {
            let span = b.threshold - a.threshold;
            let wb = if span > 1e-6 { (value - a.threshold) / span } else { 0.0 };
            let wa = 1.0 - wb;
            let mut out = Vec::new();
            if wa > 0.0 {
                out.push((a, wa));
            }
            if wb > 0.0 {
                out.push((b, wb));
            }
            return out;
        }
    }
    vec![(sorted[last], 1.0)]
}

/// Un hijo de un blend tree 2D: un clip situado en una posición
/// (x, y) del espacio de los dos parámetros.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendChild2D {
    /// Nombre del clip dentro del .glb del modelo.
    pub clip: String,
    /// Posición (x, y) en el espacio de los parámetros.
    pub position: [f32; 2],
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// Eventos de animación declarados en este hijo del blend tree.
    #[serde(default)]
    pub events: Vec<AnimEvent>,
}

/// Blend tree 2D: mezcla clips según DOS parámetros float
/// (p. ej. SpeedX/SpeedY para locomoción direccional). Cada hijo
/// pesa por distancia inversa al cuadrado a su posición (Shepard),
/// normalizado a suma 1.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendTree2D {
    /// Nombre del parámetro float del eje X.
    pub param_x: String,
    /// Nombre del parámetro float del eje Y.
    pub param_y: String,
    pub children: Vec<BlendChild2D>,
}

/// Pesos de los hijos de un blend tree 2D para el punto (x, y).
/// Coincidencia (casi) exacta con la posición de un hijo ⇒ ese
/// hijo pesa 1. En el resto, peso = (1/d²) normalizado; se podan
/// los pesos <= 1e-3 y se renormaliza. Solo pesos > 0. Función pura.
pub fn blend_weights_2d(tree: &BlendTree2D, x: f32, y: f32) -> Vec<(&BlendChild2D, f32)> {
    if tree.children.is_empty() {
        return Vec::new();
    }
    if tree.children.len() == 1 {
        return vec![(&tree.children[0], 1.0)];
    }
    let mut inv: Vec<f32> = Vec::with_capacity(tree.children.len());
    for c in &tree.children {
        let dx = x - c.position[0];
        let dy = y - c.position[1];
        let d2 = dx * dx + dy * dy;
        if d2 <= 1e-12 {
            return vec![(c, 1.0)];
        }
        inv.push(1.0 / d2);
    }
    let suma: f32 = inv.iter().sum();
    if suma <= 0.0 || !suma.is_finite() {
        return vec![(&tree.children[0], 1.0)];
    }
    let mut out: Vec<(&BlendChild2D, f32)> = tree
        .children
        .iter()
        .zip(inv.iter())
        .map(|(c, i)| (c, i / suma))
        .filter(|(_, w)| *w > 1e-3)
        .collect();
    let s2: f32 = out.iter().map(|(_, w)| *w).sum();
    if s2 > 0.0 {
        for (_, w) in out.iter_mut() {
            *w /= s2;
        }
    }
    out
}

/// Hijos ponderados (clip, eventos, peso) de un estado con blend
/// tree, sea 1D o 2D (el 2D manda si están los dos). `None` si el
/// estado no tiene blend de ningún tipo. Solo pesos > 0.
fn weighted_children<'a>(
    st: &'a StateDef,
    params: &std::collections::HashMap<String, f32>,
) -> Option<Vec<(&'a str, &'a Vec<AnimEvent>, f32)>> {
    if let Some(t2) = &st.blend2d {
        let x = params.get(&t2.param_x).copied().unwrap_or(0.0);
        let y = params.get(&t2.param_y).copied().unwrap_or(0.0);
        return Some(
            blend_weights_2d(t2, x, y)
                .into_iter()
                .map(|(c, w)| (c.clip.as_str(), &c.events, w))
                .collect(),
        );
    }
    st.blend.as_ref().map(|t| {
        let v = params.get(&t.param).copied().unwrap_or(0.0);
        blend_weights(t, v)
            .into_iter()
            .map(|(c, w)| (c.clip.as_str(), &c.events, w))
            .collect()
    })
}

/// Clip de referencia de un estado para `exit_time`: el suyo, o el
/// hijo de menor umbral si es un estado con blend tree.
/// Clip de referencia de un estado para medir tiempos (exit_time):
/// en un estado con blend tree, el hijo DOMINANTE según el valor
/// actual del parámetro (auditoría M-23: antes era siempre el de
/// menor threshold, aunque su peso fuese 0); sin blend, su clip.
pub fn state_reference_clip(
    controller: &AnimatorController,
    state_name: &str,
    params: &std::collections::HashMap<String, f32>,
) -> Option<String> {
    let st = controller.state(state_name)?;
    match weighted_children(st, params) {
        Some(hijos) => hijos
            .iter()
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(clip, _, _)| clip.to_string()),
        None => Some(st.clip.clone()),
    }
}

/// Tramo de avance de un clip al recolectar eventos: del instante
/// `prev` al `next` (segundos), sobre un clip de duración `dur`, en
/// el estado `state`. (Agrupa los parámetros de la ventana para no
/// pasarlos sueltos: lint too_many_arguments de Clippy.)
struct TramoClip<'a> {
    state: &'a str,
    clip: &'a str,
    prev: f32,
    next: f32,
    dur: f32,
    bucle: bool,
}

/// Recolecta los eventos de animación disparados al avanzar el
/// tramo de clip dado.
fn recolectar_eventos(
    defs: &[AnimEvent],
    tramo: TramoClip<'_>,
    out: &mut Vec<FiredAnimEvent>,
) {
    let TramoClip { state, clip, prev, next, dur, bucle } = tramo;
    if dur <= 0.0 || defs.is_empty() || next <= prev {
        return;
    }
    for def in defs {
        let at = def.time.clamp(0.0, 1.0) * dur;
        let dispara = if bucle {
            // En bucle: subir el instante del evento hasta el primer ciclo
            // posterior a `prev`; como mucho un disparo por evento.
            let mut t = at;
            if t <= prev {
                t += (((prev - t) / dur).floor() + 1.0) * dur;
            }
            t <= next
        } else {
            prev < at && at <= next
        };
        if dispara {
            out.push(FiredAnimEvent {
                state: state.to_string(),
                clip: clip.to_string(),
                name: def.name.clone(),
                value: def.value,
                text: def.text.clone(),
                time: at,
            });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionOp {
    Eq,
    NotEq,
    Greater,
    Less,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Condition {
    pub param: String,
    pub op: ConditionOp,
    pub value: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitionDef {
    /// Nombre de estado origen, o "*" para AnyState.
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default = "default_fade")]
    pub fade: f32,
    /// Fracción normalizada 0..1 sobre la duración del clip origen; None = inmediata.
    #[serde(default)]
    pub exit_time: Option<f32>,
    /// Ruta completa de la máquina destino cuando la transición entra
    /// por su nodo Entry (`m_DstStateMachine` de Unity): solo entonces
    /// se emite `OnStateMachineEnter`. Una transición directa a un
    /// sub-estado (`m_DstState`) lo deja en `None` y no lo emite,
    /// como en Unity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_machine: Option<String>,
    /// Ruta completa de la máquina que se abandona por su nodo Exit
    /// (`m_IsExit` de Unity): solo entonces se emite
    /// `OnStateMachineExit` de esa máquina (y de las anidadas dentro
    /// de ella que contengan al estado origen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_machine: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorController {
    #[serde(default)]
    pub parameters: Vec<ParamDef>,
    #[serde(default)]
    pub states: Vec<StateDef>,
    #[serde(default)]
    pub transitions: Vec<TransitionDef>,
    #[serde(default)]
    pub default_state: String,
    /// Capas declaradas del controlador.
    #[serde(default)]
    pub layers: Vec<LayerDef>,
    /// Metadatos de las máquinas de estados del controlador.
    #[serde(default)]
    pub state_machines: Vec<StateMachineDef>,
}

impl AnimatorController {
    pub fn state(&self, name: &str) -> Option<&StateDef> {
        self.states.iter().find(|s| s.name == name)
    }

    pub fn layer_name(&self, index: usize) -> Option<&str> {
        self.layers
            .iter()
            .find(|layer| layer.index == index)
            .map(|layer| layer.name.as_str())
    }

    pub fn state_machine_metadata_json(
        &self,
        controller_name: &str,
        duration: &dyn Fn(&StateDef) -> Option<f32>,
    ) -> String {
        let layers: Vec<serde_json::Value> = self
            .layers
            .iter()
            .map(|layer| {
                serde_json::json!({
                    "name": &layer.name,
                    "index": layer.index,
                })
            })
            .collect();
        let states: Vec<serde_json::Value> = self
            .states
            .iter()
            .map(|state| {
                let length = duration(state).unwrap_or(0.0);
                let full_path = state.full_path_or_name();
                let behaviours: Vec<serde_json::Value> = state
                    .behaviours
                    .iter()
                    .map(|behaviour| {
                        serde_json::json!({
                            "class": &behaviour.class,
                            "fields": &behaviour.fields,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "name": &state.name,
                    "fullPath": full_path,
                    "fullPathHash": animator_string_to_hash(full_path),
                    "shortName": state.short_name(),
                    "shortNameHash": animator_string_to_hash(state.short_name()),
                    "tag": &state.tag,
                    "tagHash": animator_string_to_hash(&state.tag),
                    "layerIndex": state.layer_index,
                    "speed": state.speed,
                    "length": length,
                    "behaviours": behaviours,
                })
            })
            .collect();
        let state_machines: Vec<serde_json::Value> = self
            .state_machines
            .iter()
            .map(|machine| {
                let behaviours: Vec<serde_json::Value> = machine
                    .behaviours
                    .iter()
                    .map(|behaviour| {
                        serde_json::json!({
                            "class": &behaviour.class,
                            "fields": &behaviour.fields,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "path": &machine.path,
                    "fullPath": &machine.path,
                    "fullPathHash": animator_string_to_hash(&machine.path),
                    "shortName": ruta_nombre_corto(&machine.path),
                    "layerIndex": machine.layer_index,
                    "behaviours": behaviours,
                })
            })
            .collect();
        serde_json::json!({
            "controller": controller_name,
            "fingerprint": format!("{:016x}", self.metadata_fingerprint(controller_name, duration)),
            "layers": layers,
            "states": states,
            "stateMachines": state_machines,
        })
        .to_string()
    }

    /// Huella del contenido que alimenta los metadatos: nombre del
    /// controlador, capas, estados (ruta, tag, capa, velocidad, clip
    /// y duración resuelta, behaviours con sus campos) y máquinas
    /// (ruta, capa, behaviours). Cambiar controlador, clips (su
    /// duración), capas o behaviours cambia la huella; es la clave
    /// de invalidación de `AnimatorMetadataCache` y viaja en el JSON
    /// para que C# invalide su registro con la misma señal.
    pub fn metadata_fingerprint(
        &self,
        controller_name: &str,
        duration: &dyn Fn(&StateDef) -> Option<f32>,
    ) -> u64 {
        fn mezcla(h: &mut u64, bytes: &[u8]) {
            for b in bytes {
                *h ^= u64::from(*b);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            *h ^= 0xff;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        fn behaviours(h: &mut u64, lista: &[StateBehaviourDef]) {
            mezcla(h, lista.len().to_le_bytes().as_slice());
            for b in lista {
                mezcla(h, b.class.as_bytes());
                for (k, v) in &b.fields {
                    mezcla(h, k.as_bytes());
                    mezcla(h, v.to_string().as_bytes());
                }
            }
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        mezcla(&mut h, controller_name.as_bytes());
        mezcla(&mut h, self.default_state.as_bytes());
        for layer in &self.layers {
            mezcla(&mut h, layer.name.as_bytes());
            mezcla(&mut h, layer.index.to_le_bytes().as_slice());
        }
        for state in &self.states {
            mezcla(&mut h, state.name.as_bytes());
            mezcla(&mut h, state.full_path_or_name().as_bytes());
            mezcla(&mut h, state.tag.as_bytes());
            mezcla(&mut h, state.layer_index.to_le_bytes().as_slice());
            mezcla(&mut h, state.speed.to_bits().to_le_bytes().as_slice());
            mezcla(&mut h, state.clip.as_bytes());
            let length = duration(state).unwrap_or(0.0);
            mezcla(&mut h, length.to_bits().to_le_bytes().as_slice());
            behaviours(&mut h, &state.behaviours);
        }
        for machine in &self.state_machines {
            mezcla(&mut h, machine.path.as_bytes());
            mezcla(&mut h, machine.layer_index.to_le_bytes().as_slice());
            behaviours(&mut h, &machine.behaviours);
        }
        h
    }


    pub fn param(&self, name: &str) -> Option<&ParamDef> {
        self.parameters.iter().find(|p| p.name == name)
    }

    /// Carga desde JSON, con el mismo patrón que `Prefab::load_from_file`:
    /// devuelve `Err(String)` con contexto legible.
    pub fn load_from_file(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("No se pudo leer '{}': {}", path.display(), e))?;
        serde_json::from_str(&text)
            .map_err(|e| format!("JSON inválido en '{}': {}", path.display(), e))
    }
}

/// Caché de metadatos del Animator de UN controlador: guarda el JSON
/// ya construido y lo sirve mientras la huella del contenido no
/// cambie. La huella cubre controlador, capas, estados, clips (por
/// su duración resuelta) y behaviours, así que cambiar cualquiera de
/// ellos invalida sin servir datos viejos. Contadores medibles para
/// sonda: aciertos y fallos (reconstrucciones).
#[derive(Debug, Default)]
pub struct AnimatorMetadataCache {
    huella: Option<u64>,
    json: String,
    pub aciertos: u64,
    pub reconstrucciones: u64,
}

impl AnimatorMetadataCache {
    /// JSON de metadatos vigente; `true` si salió de la caché.
    pub fn get_or_build(
        &mut self,
        controller: &AnimatorController,
        controller_name: &str,
        duration: &dyn Fn(&StateDef) -> Option<f32>,
    ) -> (String, bool) {
        let huella = controller.metadata_fingerprint(controller_name, duration);
        if self.huella == Some(huella) {
            self.aciertos += 1;
            return (self.json.clone(), true);
        }
        self.json = controller.state_machine_metadata_json(controller_name, duration);
        self.huella = Some(huella);
        self.reconstrucciones += 1;
        (self.json.clone(), false)
    }

    /// Invalida a mano (p. ej. al recargar el proyecto).
    pub fn invalidate(&mut self) {
        self.huella = None;
        self.json.clear();
    }
}

// ---------------------------------------------------------------------------
// Salida de un paso de simulación
// ---------------------------------------------------------------------------

/// Una muestra de clip con su reloj y su peso en la pose del frame.
/// La suma de pesos de la salida es 1 (salvo pesos descartados por
/// redondeo al filtrar los ~0).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipSample {
    pub clip: String,
    pub time: f32,
    pub weight: f32,
}

/// Evento de animación declarado en un estado o en un hijo de blend tree.
/// `time` está normalizado en 0..1 sobre la duración del clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimEvent {
    /// Nombre del evento.
    pub name: String,
    /// Instante normalizado (0..1) dentro de la duración del clip.
    pub time: f32,
    /// Valor numérico opcional asociado al evento.
    #[serde(default)]
    pub value: Option<f32>,
    /// Texto opcional asociado al evento.
    #[serde(default)]
    pub text: Option<String>,
}

/// Evento de animación ya disparado en un frame concreto.
#[derive(Debug, Clone, PartialEq)]
pub struct FiredAnimEvent {
    /// Estado que lo disparó.
    pub state: String,
    /// Nombre del clip dentro del .glb del modelo.
    pub clip: String,
    /// Nombre del evento.
    pub name: String,
    /// Valor numérico opcional asociado al evento.
    pub value: Option<f32>,
    /// Texto opcional asociado al evento.
    pub text: Option<String>,
    /// Instante absoluto (segundos) dentro del clip.
    pub time: f32,
}

/// Qué hay que muestrear este frame: la lista de clips con sus
/// tiempos y pesos. Un estado normal aporta un sample a peso 1; un
/// estado con blend tree aporta sus hijos; durante un fundido van
/// los samples del origen escalados por (1−w) y los del destino por w.
#[derive(Debug, Clone, PartialEq)]
pub struct StateChangeEvent {
    /// Estado que se entra o se sale.
    pub state: String,
    /// true = entrada (OnStateEnter); false = salida (OnStateExit).
    pub entered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateCallbackKind {
    Enter,
    Update,
    Exit,
    MachineEnter,
    MachineExit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateCallbackEvent {
    pub kind: StateCallbackKind,
    /// Estado que disparó el callback (en máquina, el estado cuya
    /// entrada/salida cruzó el Entry/Exit).
    pub state: String,
    /// Ruta completa del sujeto del callback: del estado en
    /// Enter/Update/Exit y de la MÁQUINA en MachineEnter/MachineExit
    /// (es la que hashea `stateMachinePathHash` de Unity).
    pub full_path: String,
    /// `Animator.StringToHash(full_path)`, calculado en el motor.
    #[serde(default)]
    pub full_path_hash: i32,
    pub short_name: String,
    #[serde(default)]
    pub short_name_hash: i32,
    pub tag: String,
    #[serde(default)]
    pub tag_hash: i32,
    pub layer_index: usize,
    pub normalized_time: f32,
    pub length: f32,
    pub speed: f32,
    /// Ruta completa de la máquina en MachineEnter/MachineExit;
    /// vacía en callbacks de estado.
    pub machine_path: String,
    #[serde(default)]
    pub machine_path_hash: i32,
}

/// Cómo se entra en un estado a efectos de `OnStateMachineEnter`:
/// Unity solo lo emite al pasar por el nodo Entry de la máquina.
#[derive(Debug, Clone, PartialEq)]
enum EntradaMaquina {
    /// Alta inicial / estado prefijado al habilitarse el Animator:
    /// se entra por el Entry de cada máquina que contiene al estado.
    Completa,
    /// Transición directa a un sub-estado o Play/CrossFade: sin
    /// MachineEnter nuevo.
    Directa,
    /// Transición al nodo de esta máquina (`via_machine`): se entra
    /// por su Entry y el de las sub-máquinas a las que encadena su
    /// estado por defecto. Los ancestros no se anuncian: su Entry
    /// no se cruza en esta transición.
    Via(String),
}

/// Cómo se sale de un estado a efectos de `OnStateMachineExit`:
/// Unity solo lo emite al pasar por el nodo Exit de la máquina.
#[derive(Debug, Clone, PartialEq)]
enum SalidaMaquina {
    /// Cambio de controlador en caliente: se abandona todo.
    Completa,
    /// Transición directa o Play/CrossFade: sin MachineExit.
    Directa,
    /// Transición IsExit de esta máquina (`exit_machine`).
    ViaExit(String),
}

/// Contexto de una salida de estado/máquina (StateMachineBehaviours):
/// controlador vigente, estado que sale, su tiempo, tipo de salida y
/// estado destino si lo hay.
struct SalidaEstado<'a> {
    controller: &'a AnimatorController,
    estado: &'a str,
    tiempo: f32,
    salida: &'a SalidaMaquina,
    destino: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdvanceOutput {
    pub samples: Vec<ClipSample>,
    /// Eventos de animación disparados en este frame.
    pub fired_events: Vec<FiredAnimEvent>,
    /// Cambios de estado del frame — entradas y salidas — para StateMachineBehaviours.
    pub state_events: Vec<StateChangeEvent>,
    pub state_callbacks: Vec<StateCallbackEvent>,
}

fn smb_crear_callback_estado<F>(
    controller: &AnimatorController,
    nombre_estado: &str,
    kind: StateCallbackKind,
    tiempo: f32,
    clip_duration: &F,
    machine_path: &str,
    params: &std::collections::HashMap<String, f32>,
) -> StateCallbackEvent
where
    F: Fn(&str) -> Option<f32>,
{
    match controller.state(nombre_estado) {
        Some(state) => {
            // Longitud del clip de referencia (hijo dominante si hay
            // blend tree), la misma medida que exit_time.
            let length = state_reference_clip(controller, nombre_estado, params)
                .and_then(|clip| clip_duration(&clip))
                .unwrap_or(0.0);
            let normalized_time = if length > 0.0 { tiempo / length } else { 0.0 };
            StateCallbackEvent {
                kind,
                state: nombre_estado.to_string(),
                full_path: state.full_path_or_name().to_string(),
                full_path_hash: animator_string_to_hash(state.full_path_or_name()),
                short_name: state.short_name().to_string(),
                short_name_hash: animator_string_to_hash(state.short_name()),
                tag: state.tag.clone(),
                tag_hash: animator_string_to_hash(&state.tag),
                layer_index: state.layer_index,
                normalized_time,
                length,
                speed: state.speed,
                machine_path: machine_path.to_string(),
                machine_path_hash: animator_string_to_hash(machine_path),
            }
        }
        None => StateCallbackEvent {
            kind,
            state: nombre_estado.to_string(),
            full_path: nombre_estado.to_string(),
            full_path_hash: animator_string_to_hash(nombre_estado),
            short_name: ruta_nombre_corto(nombre_estado).to_string(),
            short_name_hash: animator_string_to_hash(ruta_nombre_corto(nombre_estado)),
            tag: String::new(),
            tag_hash: 0,
            layer_index: 0,
            normalized_time: 0.0,
            length: 0.0,
            speed: 1.0,
            machine_path: machine_path.to_string(),
            machine_path_hash: animator_string_to_hash(machine_path),
        },
    }
}

// ---------------------------------------------------------------------------
// Runtime: avance de la máquina de estados sobre `AnimatorData`
// ---------------------------------------------------------------------------

impl AnimatorData {
    /// Avanza un frame del controlador y devuelve qué muestrear.
    ///
    /// - Inicializa el estado actual y los parámetros por defecto si hace falta.
    /// - Avanza el tiempo del estado (× speed; clampa al final si no-loop).
    /// - Si hay fundido en curso, avanza temporizadores y el tiempo del origen.
    /// - Si no hay fundido, procesa una petición pendiente (Play/CrossFade) o,
    ///   en su defecto, evalúa transiciones del estado y de AnyState en orden.
    ///
    /// No conoce clips reales: la duración se pide por `clip_duration(clip)`.
    /// Avanza los relojes de los hijos del blend tree de un estado.
    fn advance_blend_clocks(
        controller: &AnimatorController,
        state_name: &str,
        times: &mut std::collections::HashMap<String, f32>,
        dt: f32,
    ) {
        let Some(st) = controller.state(state_name) else {
            return;
        };
        if let Some(tree) = &st.blend {
            for child in &tree.children {
                *times.entry(child.clip.clone()).or_insert(0.0) += dt * st.speed * child.speed;
            }
        }
        if let Some(tree) = &st.blend2d {
            for child in &tree.children {
                *times.entry(child.clip.clone()).or_insert(0.0) += dt * st.speed * child.speed;
            }
        }
    }

    /// Samples de un estado (sin fundido): su clip, o los hijos de su
    /// blend tree con los pesos del parámetro y sus relojes propios.
    fn state_samples(
        &self,
        controller: &AnimatorController,
        state_name: &str,
        times: &std::collections::HashMap<String, f32>,
    ) -> Vec<ClipSample> {
        let Some(st) = controller.state(state_name) else {
            return Vec::new();
        };
        match weighted_children(st, &self.params) {
            None => vec![ClipSample {
                clip: st.clip.clone(),
                time: self.state_time_for(state_name),
                weight: 1.0,
            }],
            Some(hijos) => hijos
                .into_iter()
                .map(|(clip, _, w)| ClipSample {
                    clip: clip.to_string(),
                    time: times.get(clip).copied().unwrap_or(0.0),
                    weight: w,
                })
                .collect(),
        }
    }

    /// El reloj «del estado» usado para el sample de un estado sin
    /// blend: state_time si es el actual, fade_from_time si es el
    /// origen del fundido.
    fn state_time_for(&self, state_name: &str) -> f32 {
        if self.fade_from_state.as_deref() == Some(state_name) {
            self.fade_from_time
        } else {
            self.state_time
        }
    }

    fn smb_maquina_contiene_estado(
        maquina: &StateMachineDef,
        estado: &str,
        controller: &AnimatorController,
    ) -> bool {
        let Some(state) = controller.state(estado) else {
            return false;
        };
        if maquina.layer_index != state.layer_index {
            return false;
        }
        let prefijo = format!("{}.", maquina.path);
        state.full_path_or_name().starts_with(&prefijo)
    }

    fn smb_maquina_contiene_activo(
        &self,
        maquina: &StateMachineDef,
        controller: &AnimatorController,
        destino: Option<&str>,
    ) -> bool {
        // En un salto instantáneo el destino aún no recibió Enter
        // cuando sale el origen: si vive en la misma máquina, la
        // máquina no se abandona (sin MachineExit/Enter espurios).
        if let Some(estado) = destino {
            if Self::smb_maquina_contiene_estado(maquina, estado, controller) {
                return true;
            }
        }
        if let Some(estado) = self.smb_entered.as_deref() {
            if Self::smb_maquina_contiene_estado(maquina, estado, controller) {
                return true;
            }
        }
        if let Some(estado) = self.smb_exiting.as_deref() {
            if Self::smb_maquina_contiene_estado(maquina, estado, controller) {
                return true;
            }
        }
        false
    }

    /// Registra la contención en las máquinas del estado y emite
    /// `MachineEnter` solo de las que la ruta cruza por su Entry
    /// (Unity: una transición directa a un sub-estado no lo emite).
    /// `full_path` del evento es la ruta de la MÁQUINA.
    fn smb_emitir_machine_enter<F>(
        &mut self,
        controller: &AnimatorController,
        estado: &str,
        tiempo: f32,
        clip_duration: &F,
        callbacks: &mut Vec<StateCallbackEvent>,
        entrada: &EntradaMaquina,
    ) where
        F: Fn(&str) -> Option<f32>,
    {
        let mut candidatas: Vec<(usize, usize, String)> = Vec::new();
        for maquina in &controller.state_machines {
            if Self::smb_maquina_contiene_estado(maquina, estado, controller) {
                candidatas.push((
                    maquina.path.matches('.').count(),
                    maquina.layer_index,
                    maquina.path.clone(),
                ));
            }
        }
        candidatas.sort_by_key(|(profundidad, _, _)| *profundidad);
        for (_, layer_index, path) in candidatas {
            if !self.smb_machines.iter().any(|p| p == &path) {
                self.smb_machines.push(path.clone());
            }
            let por_entry = match entrada {
                EntradaMaquina::Completa => true,
                EntradaMaquina::Directa => false,
                // Entry de la máquina destino y de las sub-máquinas
                // descendientes que contienen al estado (cadena de
                // Entry por defecto), nunca de sus ancestros.
                EntradaMaquina::Via(via) => {
                    &path == via || path.starts_with(&format!("{via}."))
                }
            };
            if !por_entry || self.smb_machines_announced.iter().any(|p| p == &path) {
                continue;
            }
            self.smb_machines_announced.push(path.clone());
            let mut evento = smb_crear_callback_estado(
                controller,
                estado,
                StateCallbackKind::MachineEnter,
                tiempo,
                clip_duration,
                &path,
                &self.params,
            );
            evento.layer_index = layer_index;
            evento.full_path = path.clone();
            evento.full_path_hash = animator_string_to_hash(&path);
            evento.short_name = ruta_nombre_corto(&path).to_string();
            evento.short_name_hash = animator_string_to_hash(ruta_nombre_corto(&path));
            evento.tag = String::new();
            evento.tag_hash = 0;
            callbacks.push(evento);
        }
    }

    fn smb_emitir_entrada_estado<F>(
        &mut self,
        controller: &AnimatorController,
        estado: &str,
        tiempo: f32,
        clip_duration: &F,
        callbacks: &mut Vec<StateCallbackEvent>,
        entrada: &EntradaMaquina,
    ) where
        F: Fn(&str) -> Option<f32>,
    {
        self.smb_emitir_machine_enter(
            controller,
            estado,
            tiempo,
            clip_duration,
            callbacks,
            entrada,
        );
        callbacks.push(smb_crear_callback_estado(
            controller,
            estado,
            StateCallbackKind::Enter,
            tiempo,
            clip_duration,
            "",
            &self.params,
        ));
        self.smb_entered = Some(estado.to_string());
    }

    /// Retira de la contención las máquinas que ya no contienen a
    /// ningún estado activo y emite `MachineExit` solo de las que la
    /// ruta abandona por su Exit (Unity: salir con una transición
    /// directa no lo emite). `full_path` es la ruta de la MÁQUINA.
    fn smb_emitir_machine_exit<F>(
        &mut self,
        ctx: &SalidaEstado<'_>,
        clip_duration: &F,
        callbacks: &mut Vec<StateCallbackEvent>,
    ) where
        F: Fn(&str) -> Option<f32>,
    {
        let mut candidatas: Vec<(usize, usize, String)> = Vec::new();
        for path_registrado in self.smb_machines.clone() {
            if let Some(maquina) = ctx.controller
                .state_machines
                .iter()
                .find(|maquina| maquina.path.as_str() == path_registrado.as_str())
            {
                if matches!(ctx.salida, SalidaMaquina::Completa)
                    || (Self::smb_maquina_contiene_estado(maquina, ctx.estado, ctx.controller)
                        && !self.smb_maquina_contiene_activo(maquina, ctx.controller, ctx.destino))
                {
                    candidatas.push((
                        maquina.path.matches('.').count(),
                        maquina.layer_index,
                        maquina.path.clone(),
                    ));
                }
            } else if matches!(ctx.salida, SalidaMaquina::Completa) {
                candidatas.push((path_registrado.matches('.').count(), 0, path_registrado));
            }
        }
        candidatas.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (_, layer_index, path) in candidatas {
            if let Some(pos) = self.smb_machines.iter().position(|p| p == &path) {
                self.smb_machines.remove(pos);
            }
            let anunciada = self
                .smb_machines_announced
                .iter()
                .position(|p| p == &path)
                .map(|pos| self.smb_machines_announced.remove(pos))
                .is_some();
            let por_exit = match ctx.salida {
                SalidaMaquina::Completa => true,
                SalidaMaquina::Directa => false,
                // Exit de la máquina declarada, de las anidadas
                // dentro de ella y de los ancestros que también se
                // abandonan en la misma salida anidada (cadena de
                // Exit hacia fuera): ninguna anunciada se retira en
                // silencio.
                SalidaMaquina::ViaExit(exit) => {
                    exit == &path
                        || path.starts_with(&format!("{exit}."))
                        || exit.starts_with(&format!("{path}."))
                }
            };
            if !por_exit || !anunciada {
                continue;
            }
            let mut evento = smb_crear_callback_estado(
                ctx.controller,
                ctx.estado,
                StateCallbackKind::MachineExit,
                ctx.tiempo,
                clip_duration,
                &path,
                &self.params,
            );
            evento.layer_index = layer_index;
            evento.full_path = path.clone();
            evento.full_path_hash = animator_string_to_hash(&path);
            evento.short_name = ruta_nombre_corto(&path).to_string();
            evento.short_name_hash = animator_string_to_hash(ruta_nombre_corto(&path));
            evento.tag = String::new();
            evento.tag_hash = 0;
            callbacks.push(evento);
        }
    }

    fn smb_emitir_salida_estado<F>(
        &mut self,
        ctx: &SalidaEstado<'_>,
        clip_duration: &F,
        callbacks: &mut Vec<StateCallbackEvent>,
    ) where
        F: Fn(&str) -> Option<f32>,
    {
        callbacks.push(smb_crear_callback_estado(
            ctx.controller,
            ctx.estado,
            StateCallbackKind::Exit,
            ctx.tiempo,
            clip_duration,
            "",
            &self.params,
        ));
        if self.smb_entered.as_deref() == Some(ctx.estado) {
            self.smb_entered = None;
        }
        if self.smb_exiting.as_deref() == Some(ctx.estado) {
            self.smb_exiting = None;
            self.smb_exit_machine = None;
        }
        self.smb_emitir_machine_exit(ctx, clip_duration, callbacks);
    }

    pub fn advance<F>(
        &mut self,
        dt: f32,
        controller: &AnimatorController,
        clip_duration: F,
    ) -> AdvanceOutput
    where
        F: Fn(&str) -> Option<f32>,
    {
        let mut callbacks: Vec<StateCallbackEvent> = Vec::new();
        // Estado a la entrada del frame (para StateMachineBehaviours):
        // si no existe en el controlador (p. ej. el primer frame, con
        // current_state vacío), no cuenta como «salida» de nada.
        let estado_previo = self.current_state.clone();
        let previo_valido = controller.state(&estado_previo).is_some();
        let estado_previo_vacio = estado_previo.is_empty();
        let estado_actual_era_valido = previo_valido;
        let hubo_cambio_controlador_actual = !previo_valido && !estado_previo_vacio;

        if hubo_cambio_controlador_actual {
            let tiempo_previo = self.state_time;
            self.smb_emitir_salida_estado(
                &SalidaEstado {
                    controller,
                    estado: &estado_previo,
                    tiempo: tiempo_previo,
                    salida: &SalidaMaquina::Completa,
                    destino: None,
                },
                &clip_duration,
                &mut callbacks,
            );
        }

        // Inicializar estado actual si hace falta.
        let asignacion_inicial = !estado_actual_era_valido;
        if asignacion_inicial {
            self.current_state = controller.default_state.clone();
            self.state_time = 0.0;
        }
        // Higiene ante un cambio de controlador en caliente (auditoría,
        // menor): un fundido cuyo origen ya no existe en el
        // controlador vigente se descarta, y los relojes de blend de
        // clips ajenos a este controlador se podan.
        if let Some(from) = self.fade_from_state.clone() {
            if controller.state(&from).is_none() {
                let tiempo_saliente = self.fade_from_time;
                self.smb_emitir_salida_estado(
                    &SalidaEstado {
                        controller,
                        estado: &from,
                        tiempo: tiempo_saliente,
                        salida: &SalidaMaquina::Completa,
                        destino: None,
                    },
                    &clip_duration,
                    &mut callbacks,
                );
                self.fade_from_state = None;
                self.fade_from_time = 0.0;
                self.fade_blend_times.clear();
            }
        }
        // Estado prefijado (persistido o tras carga) sin Enter
        // registrado: como en Unity al habilitarse el Animator,
        // recibe MachineEnter+Enter de verdad; si no, su Exit
        // posterior llegaría sin Enter previo.
        let prefijado_sin_enter = estado_actual_era_valido
            && self.smb_entered.is_none()
            && self.smb_exiting.is_none();
        if prefijado_sin_enter {
            let estado_prefijado = self.current_state.clone();
            let tiempo_prefijado = self.state_time;
            self.smb_emitir_entrada_estado(
                controller,
                &estado_prefijado,
                tiempo_prefijado,
                &clip_duration,
                &mut callbacks,
                &EntradaMaquina::Completa,
            );
        }
        // Alta inicial (o cambio de controlador que obliga a reasignar):
        // Enter del estado inicial, sin Update en este frame.
        if asignacion_inicial && controller.state(&self.current_state).is_some() {
            let estado_inicial = self.current_state.clone();
            self.smb_emitir_entrada_estado(
                controller,
                &estado_inicial,
                0.0,
                &clip_duration,
                &mut callbacks,
                &EntradaMaquina::Completa,
            );
        }
        {
            let mut validos: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for st in &controller.states {
                if !st.clip.is_empty() {
                    validos.insert(st.clip.as_str());
                }
                if let Some(tree) = &st.blend {
                    for ch in &tree.children {
                        validos.insert(ch.clip.as_str());
                    }
                }
                if let Some(tree) = &st.blend2d {
                    for ch in &tree.children {
                        validos.insert(ch.clip.as_str());
                    }
                }
            }
            self.blend_times.retain(|k, _| validos.contains(k.as_str()));
            self.fade_blend_times.retain(|k, _| validos.contains(k.as_str()));
        }
        // Inicializar parámetros que falten con sus valores por defecto.
        for p in &controller.parameters {
            let init = match p.kind {
                ParamKind::Bool | ParamKind::Trigger => {
                    if p.default != 0.0 { 1.0 } else { 0.0 }
                }
                ParamKind::Float => p.default,
            };
            self.params.entry(p.name.clone()).or_insert(init);
        }

        // Acumulador de eventos de animación disparados en este frame.
        let mut eventos: Vec<FiredAnimEvent> = Vec::new();
        let prev_state_time = self.state_time;
        // Tiempo del ciclo en curso SIN envolver por la duración del
        // clip: con exit_time = 1,0 y estado en loop, la fracción
        // envuelta nunca llega a 1 y la transición no dispararía
        // jamás (Draw de NeoFPS, clip real de 0,5 s). El cruce del
        // final del ciclo es lo que dispara, como en Unity.
        let tiempo_ciclo = prev_state_time
            + dt * controller
                .state(&self.current_state)
                .map(|s| s.speed)
                .unwrap_or(1.0);
        let prev_blend_times = self.blend_times.clone();
        // 1) Avanzar el tiempo del estado actual (× speed; clamp si no-loop).
        let (cur_speed, cur_loop) = controller
            .state(&self.current_state)
            .map(|s| (s.speed, s.r#loop))
            .unwrap_or((1.0, true));
        self.state_time += dt * cur_speed;
        if !cur_loop {
            if let Some(d) = controller
                .state(&self.current_state)
                .and_then(|s| clip_duration(&s.clip))
            {
                if d > 0.0 && self.state_time > d {
                    self.state_time = d;
                }
            }
        } else if controller
            .state(&self.current_state)
            .map(|s| s.blend.is_none() && s.blend2d.is_none())
            .unwrap_or(false)
        {
            // Auditoría (menor): en loop, el reloj del estado se
            // envuelve por la duración de su clip para no perder
            // precisión f32 en sesiones largas (la muestra envuelve
            // igual al muestrear; el exit_time usa el ciclo en curso).
            if let Some(d) = controller
                .state(&self.current_state)
                .and_then(|s| clip_duration(&s.clip))
            {
                if d > 0.0 && self.state_time > d {
                    self.state_time %= d;
                }
            }
        }

        // Relojes de los hijos del blend tree del estado actual.
        Self::advance_blend_clocks(controller, &self.current_state.clone(), &mut self.blend_times, dt);

        // Evaluar los eventos del estado actual.
        if let Some(st) = controller.state(&self.current_state).cloned() {
            match weighted_children(&st, &self.params) {
                Some(hijos) => {
                    for (clip, evts, w) in hijos {
                        if w <= 0.0 {
                            continue;
                        }
                        if let Some(d) = clip_duration(clip) {
                            let prev = prev_blend_times.get(clip).copied().unwrap_or(0.0);
                            let next = self.blend_times.get(clip).copied().unwrap_or(prev);
                            recolectar_eventos(
                                evts,
                                TramoClip {
                                    state: &st.name,
                                    clip,
                                    prev,
                                    next,
                                    dur: d,
                                    bucle: true,
                                },
                                &mut eventos,
                            );
                        }
                    }
                }
                None => {
                    if let Some(d) = clip_duration(&st.clip) {
                        let next_eval = if cur_loop {
                            prev_state_time + dt * cur_speed
                        } else {
                            (prev_state_time + dt * cur_speed).min(d)
                        };
                        recolectar_eventos(
                            &st.events,
                            TramoClip {
                                state: &st.name,
                                clip: &st.clip,
                                prev: prev_state_time,
                                next: next_eval,
                                dur: d,
                                bucle: cur_loop,
                            },
                            &mut eventos,
                        );
                    }
                }
            }
        }

        if self.fade_from_state.is_some() {
            // 2a) Fundido en curso: avanzar temporizadores y tiempo del origen.
            self.fade_elapsed += dt;
            let prev_fade_from_time = self.fade_from_time;
            let prev_fade_blend_times = self.fade_blend_times.clone();
            if let Some(from) = self.fade_from_state.clone() {
                let (fs_speed, fs_loop) = controller
                    .state(&from)
                    .map(|s| (s.speed, s.r#loop))
                    .unwrap_or((1.0, true));
                self.fade_from_time += dt * fs_speed;
                if !fs_loop {
                    if let Some(d) = controller.state(&from).and_then(|s| clip_duration(&s.clip)) {
                        if d > 0.0 && self.fade_from_time > d {
                            self.fade_from_time = d;
                        }
                    }
                }
            }
            if let Some(from) = self.fade_from_state.clone() {
                Self::advance_blend_clocks(controller, &from, &mut self.fade_blend_times, dt);

                // Evaluar los eventos del estado origen del fundido.
                if let Some(st) = controller.state(&from).cloned() {
                    let (fs_speed, fs_loop) = (st.speed, st.r#loop);
                    match weighted_children(&st, &self.params) {
                        Some(hijos) => {
                            for (clip, evts, w) in hijos {
                                if w <= 0.0 {
                                    continue;
                                }
                                if let Some(d) = clip_duration(clip) {
                                    let prev = prev_fade_blend_times
                                        .get(clip)
                                        .copied()
                                        .unwrap_or(0.0);
                                    let next = self
                                        .fade_blend_times
                                        .get(clip)
                                        .copied()
                                        .unwrap_or(prev);
                                    recolectar_eventos(
                                        evts,
                                        TramoClip {
                                            state: &st.name,
                                            clip,
                                            prev,
                                            next,
                                            dur: d,
                                            bucle: true,
                                        },
                                        &mut eventos,
                                    );
                                }
                            }
                        }
                        None => {
                            if let Some(d) = clip_duration(&st.clip) {
                                let next_eval = if fs_loop {
                                    prev_fade_from_time + dt * fs_speed
                                } else {
                                    (prev_fade_from_time + dt * fs_speed).min(d)
                                };
                                recolectar_eventos(
                                    &st.events,
                                    TramoClip {
                                        state: &st.name,
                                        clip: &st.clip,
                                        prev: prev_fade_from_time,
                                        next: next_eval,
                                        dur: d,
                                        bucle: fs_loop,
                                    },
                                    &mut eventos,
                                );
                            }
                        }
                    }
                }
            }
            if self.fade_duration <= 0.0 || self.fade_elapsed >= self.fade_duration {
                if let Some(from) = self.fade_from_state.clone() {
                    // Solo sale quien entró y aún no salió: un origen
                    // ya despedido (p. ej. salto instantáneo previo)
                    // no recibe un segundo OnStateExit.
                    if self.smb_exiting.as_deref() == Some(from.as_str())
                        || self.smb_entered.as_deref() == Some(from.as_str())
                    {
                        let tiempo_saliente = self.fade_from_time;
                        let salida = match self.smb_exit_machine.clone() {
                            Some(exit) => SalidaMaquina::ViaExit(exit),
                            None => SalidaMaquina::Directa,
                        };
                        self.smb_emitir_salida_estado(
                            &SalidaEstado {
                                controller,
                                estado: &from,
                                tiempo: tiempo_saliente,
                                salida: &salida,
                                destino: None,
                            },
                            &clip_duration,
                            &mut callbacks,
                        );
                    }
                }
                self.fade_from_state = None;
                self.fade_from_time = 0.0;
                self.fade_blend_times.clear();
                if controller.state(&self.current_state).is_some() {
                    let actual = self.current_state.clone();
                    let tiempo = self.state_time;
                    callbacks.push(smb_crear_callback_estado(
                        controller,
                        &actual,
                        StateCallbackKind::Update,
                        tiempo,
                        &clip_duration,
                        "",
                        &self.params,
                    ));
                }
            } else {
                // Auditoría (menor): durante el fundido TAMBIÉN se
                // atienden las peticiones y las transiciones (antes
                // esperaban a que acabase y los triggers disparaban
                // tarde). Si algo dispara, el fundido en curso se
                // completa en el acto y el nuevo arranca desde el
                // estado destino (el salto de pose queda acotado al
                // peso que le quedaba al origen saliente).
                let mut fired: Option<(String, f32, EntradaMaquina, SalidaMaquina)> = None;
                if let Some((name, fade)) = self.pending_play.take() {
                    if controller.state(&name).is_some() && name != self.current_state {
                        fired = Some((
                            name,
                            fade.max(0.0),
                            EntradaMaquina::Directa,
                            SalidaMaquina::Directa,
                        ));
                    }
                }
                if fired.is_none() {
                    fired = self.eval_transitions(controller, &clip_duration, tiempo_ciclo);
                }
                if let Some((to, fade, entrada, salida)) = fired {
                    let from_viejo = self.fade_from_state.clone().unwrap_or_default();
                    let actual_viejo = self.current_state.clone();
                    let tiempo_saliente_viejo = self.fade_from_time;
                    let tiempo_actual_viejo = self.state_time;
                    if fade <= 0.0 {
                        self.smb_emitir_salida_estado(
                            &SalidaEstado {
                                controller,
                                estado: &actual_viejo,
                                tiempo: tiempo_actual_viejo,
                                salida: &salida,
                                destino: Some(&to),
                            },
                            &clip_duration,
                            &mut callbacks,
                        );
                        if !from_viejo.is_empty() {
                            let salida_vieja = match self.smb_exit_machine.clone() {
                                Some(exit) => SalidaMaquina::ViaExit(exit),
                                None => SalidaMaquina::Directa,
                            };
                            self.smb_emitir_salida_estado(
                                &SalidaEstado {
                                    controller,
                                    estado: &from_viejo,
                                    tiempo: tiempo_saliente_viejo,
                                    salida: &salida_vieja,
                                    destino: Some(&to),
                                },
                                &clip_duration,
                                &mut callbacks,
                            );
                        }
                    } else {
                        callbacks.push(smb_crear_callback_estado(
                            controller,
                            &actual_viejo,
                            StateCallbackKind::Update,
                            tiempo_actual_viejo,
                            &clip_duration,
                            "",
                            &self.params,
                        ));
                        if !from_viejo.is_empty() {
                            let salida_vieja = match self.smb_exit_machine.clone() {
                                Some(exit) => SalidaMaquina::ViaExit(exit),
                                None => SalidaMaquina::Directa,
                            };
                            self.smb_emitir_salida_estado(
                                &SalidaEstado {
                                    controller,
                                    estado: &from_viejo,
                                    tiempo: tiempo_saliente_viejo,
                                    salida: &salida_vieja,
                                    destino: Some(&to),
                                },
                                &clip_duration,
                                &mut callbacks,
                            );
                        }
                        self.smb_exiting = Some(actual_viejo.clone());
                        self.smb_exit_machine = match &salida {
                            SalidaMaquina::ViaExit(exit) => Some(exit.clone()),
                            _ => None,
                        };
                    }
                    self.fade_from_state = None;
                    self.fade_from_time = 0.0;
                    self.fade_blend_times.clear();
                    self.fade_elapsed = 0.0;
                    self.fade_duration = 0.0;
                    self.start_fade(to.clone(), fade);
                    self.smb_emitir_entrada_estado(
                        controller,
                        &to,
                        0.0,
                        &clip_duration,
                        &mut callbacks,
                        &entrada,
                    );
                } else {
                    if let Some(from) = self.fade_from_state.clone() {
                        let tiempo_saliente = self.fade_from_time;
                        callbacks.push(smb_crear_callback_estado(
                            controller,
                            &from,
                            StateCallbackKind::Update,
                            tiempo_saliente,
                            &clip_duration,
                            "",
                            &self.params,
                        ));
                    }
                    let actual = self.current_state.clone();
                    let tiempo_actual = self.state_time;
                    callbacks.push(smb_crear_callback_estado(
                        controller,
                        &actual,
                        StateCallbackKind::Update,
                        tiempo_actual,
                        &clip_duration,
                        "",
                        &self.params,
                    ));
                }
            }
        } else {
            // 2b) Sin fundido: petición pendiente (Play/CrossFade) o transiciones.
            let mut fired: Option<(String, f32, EntradaMaquina, SalidaMaquina)> = None;
            if let Some((name, fade)) = self.pending_play.take() {
                if controller.state(&name).is_some() && name != self.current_state {
                    fired = Some((
                        name,
                        fade.max(0.0),
                        EntradaMaquina::Directa,
                        SalidaMaquina::Directa,
                    ));
                }
            }
            if fired.is_none() {
                fired = self.eval_transitions(controller, &clip_duration, tiempo_ciclo);
            }
            if let Some((to, fade, entrada, salida)) = fired {
                let actual_previo = self.current_state.clone();
                let tiempo_previo = self.state_time;
                if fade <= 0.0 {
                    self.smb_emitir_salida_estado(
                        &SalidaEstado {
                            controller,
                            estado: &actual_previo,
                            tiempo: tiempo_previo,
                            salida: &salida,
                            destino: Some(&to),
                        },
                        &clip_duration,
                        &mut callbacks,
                    );
                } else {
                    if !asignacion_inicial {
                        callbacks.push(smb_crear_callback_estado(
                            controller,
                            &actual_previo,
                            StateCallbackKind::Update,
                            tiempo_previo,
                            &clip_duration,
                            "",
                            &self.params,
                        ));
                    }
                    self.smb_exiting = Some(actual_previo.clone());
                    self.smb_exit_machine = match &salida {
                        SalidaMaquina::ViaExit(exit) => Some(exit.clone()),
                        _ => None,
                    };
                }
                self.start_fade(to.clone(), fade);
                self.smb_emitir_entrada_estado(
                    controller,
                    &to,
                    0.0,
                    &clip_duration,
                    &mut callbacks,
                    &entrada,
                );
            } else if !asignacion_inicial
                && controller.state(&self.current_state).is_some()
            {
                let actual = self.current_state.clone();
                let tiempo = self.state_time;
                callbacks.push(smb_crear_callback_estado(
                    controller,
                    &actual,
                    StateCallbackKind::Update,
                    tiempo,
                    &clip_duration,
                    "",
                    &self.params,
                ));
            }
        }

        // Cambios de estado del frame (StateMachineBehaviours):
        // comparación entrada/salida de advance — cubre transiciones,
        // peticiones Play/CrossFade y el alta inicial. En un fundido,
        // la entrada/salida se notifica al ARRANCAR el fundido (el
        // estado destino ya es el actual), no al completarse.
        let mut cambios_estado: Vec<StateChangeEvent> = Vec::new();
        if estado_previo != self.current_state {
            if previo_valido {
                cambios_estado.push(StateChangeEvent {
                    state: estado_previo.clone(),
                    entered: false,
                });
            }
            cambios_estado.push(StateChangeEvent {
                state: self.current_state.clone(),
                entered: true,
            });
        }

        // 3) Construir la muestra del frame.
        if let Some(from) = self.fade_from_state.clone() {
            let w = if self.fade_duration > 0.0 {
                (self.fade_elapsed / self.fade_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let mut samples = Vec::new();
            for mut s in self.state_samples(controller, &from, &self.fade_blend_times) {
                s.weight *= 1.0 - w;
                if s.weight > 0.0001 {
                    samples.push(s);
                }
            }
            let destino = self.current_state.clone();
            for mut s in self.state_samples(controller, &destino, &self.blend_times) {
                s.weight *= w;
                if s.weight > 0.0001 {
                    samples.push(s);
                }
            }
            AdvanceOutput {
                samples,
                fired_events: eventos,
                state_events: cambios_estado,
                state_callbacks: callbacks,
            }
        } else {
            let actual = self.current_state.clone();
            AdvanceOutput {
                samples: self.state_samples(controller, &actual, &self.blend_times),
                fired_events: eventos,
                state_events: cambios_estado,
                state_callbacks: callbacks,
            }
        }
    }

    /// Inicia un fundido hacia `to`. Con `fade <= 0` el salto es instantáneo.
    fn start_fade(&mut self, to: String, fade: f32) {
        if fade <= 0.0 {
            self.current_state = to;
            self.state_time = 0.0;
            self.fade_from_state = None;
            self.fade_from_time = 0.0;
            self.blend_times.clear();
            self.fade_blend_times.clear();
        } else {
            self.fade_from_state = Some(self.current_state.clone());
            self.fade_from_time = self.state_time;
            self.fade_duration = fade;
            self.fade_elapsed = 0.0;
            // Los relojes de blend del estado saliente pasan a ser
            // los del origen del fundido; el destino arranca de cero.
            self.fade_blend_times = std::mem::take(&mut self.blend_times);
            self.current_state = to;
            self.state_time = 0.0;
        }
    }

    /// Evalúa transiciones del estado actual y de AnyState en orden de
    /// declaración. Devuelve el destino (con su fundido) y consume los
    /// triggers usados por la transición que dispara.
    fn eval_transitions<F>(
        &mut self,
        controller: &AnimatorController,
        clip_duration: &F,
        tiempo_ciclo: f32,
    ) -> Option<(String, f32, EntradaMaquina, SalidaMaquina)>
    where
        F: Fn(&str) -> Option<f32>,
    {
        let current = self.current_state.clone();
        let state_time = self.state_time;
        let mut chosen: Option<(
            String,
            f32,
            Vec<String>,
            EntradaMaquina,
            SalidaMaquina,
        )> = None;

        for tr in &controller.transitions {
            // Solo transiciones desde el estado actual o AnyState.
            if tr.from != "*" && tr.from != current {
                continue;
            }
            // Nada de auto-retransiciones (evita re-disparar al llegar).
            if tr.to == current {
                continue;
            }
            // Condiciones.
            let mut ok = true;
            for cond in &tr.conditions {
                let v = self.params.get(&cond.param).copied().unwrap_or(0.0);
                let pass = match cond.op {
                    ConditionOp::Eq => (v - cond.value).abs() < 1e-5,
                    ConditionOp::NotEq => (v - cond.value).abs() >= 1e-5,
                    ConditionOp::Greater => v > cond.value,
                    ConditionOp::Less => v < cond.value,
                };
                if !pass {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            // exit_time: fracción normalizada sobre la duración del
            // clip de referencia del estado actual (en blend, el hijo
            // dominante — M-23). En estados con loop la fracción es la
            // del ciclo en curso (state_time % duración); sin loop, la
            // del tiempo clamped.
            if let Some(et) = tr.exit_time {
                let src_clip = state_reference_clip(controller, &current, &self.params);
                let dur = src_clip.as_deref().and_then(clip_duration);
                match dur {
                    Some(d) if d > 0.0 => {
                        let en_loop = controller
                            .state(&current)
                            .map(|s| s.r#loop)
                            .unwrap_or(true);
                        let fraccion = if en_loop {
                            // Sin envolver: puede pasar de 1 el frame
                            // que cruza el final del ciclo.
                            tiempo_ciclo / d
                        } else {
                            state_time / d
                        };
                        if fraccion < et {
                            continue;
                        }
                    }
                    // Clip sin duración conocida (p. ej. controlador
                    // importado cuyo clip aún no existe en el modelo):
                    // la fracción se mide contra 1 s de referencia, de
                    // modo que la máquina sigue avanzando en vez de
                    // quedar clavada en el estado para siempre.
                    _ => {
                        if state_time < et {
                            continue;
                        }
                    }
                }
            }
            // Triggers referenciados por la transición (se consumen al disparar).
            let mut triggers = Vec::new();
            for cond in &tr.conditions {
                if let Some(pd) = controller.param(&cond.param) {
                    if pd.kind == ParamKind::Trigger {
                        triggers.push(cond.param.clone());
                    }
                }
            }
            let entrada = match &tr.via_machine {
                Some(via) => EntradaMaquina::Via(via.clone()),
                None => EntradaMaquina::Directa,
            };
            let salida = match &tr.exit_machine {
                Some(exit) => SalidaMaquina::ViaExit(exit.clone()),
                None => SalidaMaquina::Directa,
            };
            chosen = Some((tr.to.clone(), tr.fade, triggers, entrada, salida));
            break;
        }

        if let Some((to, fade, triggers, entrada, salida)) = chosen {
            for t in triggers {
                if let Some(v) = self.params.get_mut(&t) {
                    *v = 0.0; // trigger consumido
                }
            }
            Some((to, fade, entrada, salida))
        } else {
            None
        }
    }
}#[cfg(test)]
mod fsm_tests {
    use super::*;
    use std::collections::HashMap;

    fn condition(param: &str, op: ConditionOp, value: f32) -> Condition {
        Condition {
            param: param.to_string(),
            op,
            value,
        }
    }

    fn transition(
        from: &str,
        to: &str,
        conditions: Vec<Condition>,
        fade: f32,
        exit_time: Option<f32>,
    ) -> TransitionDef {
        TransitionDef {
            from: from.to_string(),
            to: to.to_string(),
            conditions,
            fade,
            exit_time,
            via_machine: None,
            exit_machine: None,
        }
    }

    fn state(name: &str, clip: &str, looping: bool) -> StateDef {
        StateDef {
            name: name.to_string(),
            clip: clip.to_string(),
            speed: 1.0,
            r#loop: looping,
            blend: None,
            blend2d: None,
            root_motion: false,
            events: Vec::new(),
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        }
    }

    /// Idle (loop) / Walk (loop) / Jump (no loop), con las transiciones
    /// del enunciado: Idle<->Walk por el bool `walk` con fundido 0,25;
    /// AnyState->Jump por el trigger `jump`; Jump->Idle al agotar el
    /// clip (exit_time 1,0, sin fundido).
    fn controller() -> AnimatorController {
        AnimatorController {
            default_state: "Idle".to_string(),
            parameters: vec![
                ParamDef { name: "walk".to_string(), kind: ParamKind::Bool, default: 0.0 },
                ParamDef { name: "jump".to_string(), kind: ParamKind::Trigger, default: 0.0 },
            ],
            states: vec![
                state("Idle", "idle", true),
                state("Walk", "walk", true),
                state("Jump", "jump", false),
            ],
            transitions: vec![
                transition("Idle", "Walk", vec![condition("walk", ConditionOp::Eq, 1.0)], 0.25, None),
                transition("Walk", "Idle", vec![condition("walk", ConditionOp::Eq, 0.0)], 0.25, None),
                transition("*", "Jump", vec![condition("jump", ConditionOp::Eq, 1.0)], 0.1, None),
                transition("Jump", "Idle", vec![], 0.0, Some(1.0)),
            ],
            layers: Vec::new(),
            state_machines: Vec::new(),
        }
    }

    fn clip_duration(clip: &str) -> Option<f32> {
        match clip {
            "idle" | "walk" => Some(2.0),
            "jump" => Some(0.8),
            _ => None,
        }
    }

    fn animator() -> AnimatorData {
        AnimatorData {
            controller: "fsm".to_string(),
            playing: true,
            params: HashMap::new(),
            ..Default::default()
        }
    }

    #[test]
    fn arranca_en_el_estado_por_defecto() {
        let c = controller();
        let mut a = animator();
        let out = a.advance(0.0, &c, clip_duration);
        assert_eq!(a.current_state, "Idle");
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
        assert_eq!(out.samples[0].weight, 1.0);
    }

    #[test]
    fn walk_entra_con_fundido_y_termina_en_walk() {
        let c = controller();
        let mut a = animator();
        a.advance(0.0, &c, clip_duration);
        a.params.insert("walk".to_string(), 1.0);

        // El frame que dispara la transición arranca el fundido (peso 0).
        let out = a.advance(0.125, &c, clip_duration);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
        assert_eq!(a.current_state, "Walk");

        // A mitad del fundido (0,25 s): dos clips y peso intermedio.
        let out = a.advance(0.125, &c, clip_duration);
        assert_eq!(out.samples.len(), 2);
        let w_walk = out.samples.iter().find(|s| s.clip == "walk").map(|s| s.weight).unwrap_or(0.0);
        assert!(w_walk > 0.0 && w_walk < 1.0, "peso walk {w_walk}");
        let suma: f32 = out.samples.iter().map(|s| s.weight).sum();
        assert!((suma - 1.0).abs() < 1e-4, "suma {suma}");

        // Completado el fundido: solo walk, peso 1.
        let out = a.advance(0.125, &c, clip_duration);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "walk");
        assert_eq!(out.samples[0].weight, 1.0);
    }

    #[test]
    fn el_trigger_dispara_una_sola_vez() {
        let c = controller();
        let mut a = animator();
        a.advance(0.0, &c, clip_duration);
        a.params.insert("jump".to_string(), 1.0);

        let out = a.advance(0.01, &c, clip_duration);
        assert_eq!(a.current_state, "Jump");
        // El frame que dispara abre el fundido con peso 0 del destino:
        // la muestra sigue siendo solo idle.
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
        // A mitad del fundido de entrada, jump ya pesa.
        let out = a.advance(0.05, &c, clip_duration);
        let w_jump = out.samples.iter().find(|s| s.clip == "jump").map(|s| s.weight).unwrap_or(0.0);
        assert!(w_jump > 0.0 && w_jump < 1.0, "peso jump {w_jump}");
        // El trigger quedó consumido al disparar.
        assert_eq!(a.params.get("jump").copied().unwrap_or(0.0), 0.0);

        // El fundido de entrada se completa; la salida por exit_time se
        // evalúa en un frame posterior y vuelve a Idle...
        a.advance(1.0, &c, clip_duration);
        assert_eq!(a.current_state, "Jump");
        a.advance(0.02, &c, clip_duration);
        assert_eq!(a.current_state, "Idle");
        // ...y no se re-dispara solo: el trigger ya no está.
        let out = a.advance(0.02, &c, clip_duration);
        assert_eq!(a.current_state, "Idle");
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
    }

    #[test]
    fn jump_vuelve_a_idle_al_agotar_exit_time() {
        let c = controller();
        let mut a = animator();
        a.advance(0.0, &c, clip_duration);
        a.params.insert("jump".to_string(), 1.0);
        a.advance(0.01, &c, clip_duration);
        assert_eq!(a.current_state, "Jump");

        // A mitad del clip (y con el fundido de entrada ya cerrado) sigue.
        a.advance(0.5, &c, clip_duration);
        assert_eq!(a.current_state, "Jump");

        // Al agotar la duración (exit_time 1,0) vuelve a Idle.
        a.advance(0.6, &c, clip_duration);
        assert_eq!(a.current_state, "Idle");
    }

    #[test]
    fn exit_time_uno_en_loop_dispara_al_cruzar_el_ciclo() {
        // Draw de NeoFPS: estado en loop, clip real de 0,5 s y salida
        // por exit_time 1,0. La fracción envuelta nunca llega a 1:
        // debe disparar el frame que cruza el final del ciclo.
        let mut c = controller();
        c.default_state = "Draw".to_string();
        c.states.push(state("Draw", "draw", true));
        c.transitions
            .push(transition("Draw", "Idle", vec![], 0.0, Some(1.0)));
        let dur = |clip: &str| match clip {
            "draw" => Some(0.5),
            otro => clip_duration(otro),
        };
        let mut a = animator();
        a.advance(0.0, &c, dur);
        assert_eq!(a.current_state, "Draw");
        a.advance(0.4, &c, dur);
        assert_eq!(a.current_state, "Draw");
        a.advance(0.2, &c, dur);
        assert_eq!(a.current_state, "Idle");
    }

    #[test]
    fn exit_time_sin_duracion_conocida_no_clava_el_estado() {
        // Controlador importado: el clip del estado no existe en el
        // modelo (duración desconocida). La salida por exit_time debe
        // disparar al cumplirse el tiempo de referencia (1 s), no
        // quedarse en Jump para siempre.
        let c = controller();
        let mut a = animator();
        let sin_duracion = |_: &str| -> Option<f32> { None };
        a.advance(0.0, &c, sin_duracion);
        a.params.insert("jump".to_string(), 1.0);
        a.advance(0.01, &c, sin_duracion);
        assert_eq!(a.current_state, "Jump");
        a.advance(0.5, &c, sin_duracion);
        assert_eq!(a.current_state, "Jump");
        a.advance(0.6, &c, sin_duracion);
        assert_eq!(a.current_state, "Idle");
    }

    #[test]
    fn sin_parametros_no_hay_transiciones_espontaneas() {
        let c = controller();
        let mut a = animator();
        for _ in 0..20 {
            let out = a.advance(0.1, &c, clip_duration);
            assert_eq!(out.samples.len(), 1);
            assert_eq!(out.samples[0].clip, "idle");
            assert_eq!(a.current_state, "Idle");
        }
    }

    #[test]
    fn blend_tree_mezcla_por_parametro() {
        // Controlador con un único estado Locomocion (blend por Speed:
        // idle@0, walk@2.5, jump@5 como tercer clip) y sin transiciones.
        let mut c = controller();
        c.default_state = "Locomocion".to_string();
        c.parameters.push(ParamDef { name: "Speed".to_string(), kind: ParamKind::Float, default: 0.0 });
        c.states.push(StateDef {
            name: "Locomocion".to_string(),
            clip: String::new(),
            speed: 1.0,
            r#loop: true,
            blend: Some(BlendTree1D {
                param: "Speed".to_string(),
                children: vec![
                    BlendChild { clip: "idle".to_string(), threshold: 0.0, speed: 1.0, events: Vec::new() },
                    BlendChild { clip: "walk".to_string(), threshold: 2.5, speed: 1.0, events: Vec::new() },
                    BlendChild { clip: "jump".to_string(), threshold: 5.0, speed: 1.0, events: Vec::new() },
                ],
            }),
            blend2d: None,
            root_motion: false,
            events: Vec::new(),
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        });
        c.transitions.clear();
        let mut a = animator();
        let out = a.advance(0.1, &c, clip_duration);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
        a.params.insert("Speed".to_string(), 1.25);
        let out = a.advance(0.1, &c, clip_duration);
        assert_eq!(out.samples.len(), 2);
        let w_idle = out.samples.iter().find(|s| s.clip == "idle").unwrap().weight;
        let w_walk = out.samples.iter().find(|s| s.clip == "walk").unwrap().weight;
        assert!((w_idle - 0.5).abs() < 1e-4, "idle {w_idle}");
        assert!((w_walk - 0.5).abs() < 1e-4, "walk {w_walk}");
        a.params.insert("Speed".to_string(), 9.0);
        let out = a.advance(0.1, &c, clip_duration);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "jump");
        assert_eq!(out.samples[0].weight, 1.0);
    }

    #[test]
    fn blend_con_thresholds_duplicados_no_salta() {
        // Auditoría M-22: [idle@0, walk@0, jump@1] — el duplicado se
        // colapsa (manda idle) y justo por encima de 0 no hay salto.
        let tree = BlendTree1D {
            param: "Speed".to_string(),
            children: vec![
                BlendChild { clip: "idle".to_string(), threshold: 0.0, speed: 1.0, events: Vec::new() },
                BlendChild { clip: "walk".to_string(), threshold: 0.0, speed: 1.0, events: Vec::new() },
                BlendChild { clip: "jump".to_string(), threshold: 1.0, speed: 1.0, events: Vec::new() },
            ],
        };
        let w0 = blend_weights(&tree, 0.0);
        assert_eq!(w0.len(), 1);
        assert_eq!(w0[0].0.clip, "idle");
        let w = blend_weights(&tree, 0.001);
        assert!(w.iter().all(|(c, _)| c.clip != "walk"), "walk no debe aparecer: {w:?}");
        let dominante = w.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(c, _)| c).unwrap();
        assert_eq!(dominante.clip, "idle");
        let mitad = blend_weights(&tree, 0.5);
        assert_eq!(mitad.len(), 2);
        assert!((mitad.iter().map(|(_, x)| x).sum::<f32>() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn exit_time_en_blend_usa_el_clip_dominante() {
        // Auditoría M-23: con Speed alta manda jump (0,8 s), no idle
        // (2,0 s): a 0,5 s de estado la fracción ya supera 0,5.
        let mut c = controller();
        c.default_state = "Locomocion".to_string();
        c.parameters.push(ParamDef { name: "Speed".to_string(), kind: ParamKind::Float, default: 0.0 });
        c.states.push(StateDef {
            name: "Locomocion".to_string(),
            clip: String::new(),
            speed: 1.0,
            r#loop: true,
            blend: Some(BlendTree1D {
                param: "Speed".to_string(),
                children: vec![
                    BlendChild { clip: "idle".to_string(), threshold: 0.0, speed: 1.0, events: Vec::new() },
                    BlendChild { clip: "jump".to_string(), threshold: 5.0, speed: 1.0, events: Vec::new() },
                ],
            }),
            blend2d: None,
            root_motion: false,
            events: Vec::new(),
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        });
        c.transitions.push(transition("Locomocion", "Idle", vec![], 0.0, Some(0.5)));

        let mut a = animator();
        a.current_state = "Locomocion".to_string();
        a.params.insert("Speed".to_string(), 5.0);
        a.state_time = 0.5;
        a.advance(0.0, &c, clip_duration);
        assert_eq!(a.current_state, "Idle", "con el dominante (jump, 0,8 s) la fracción 0,625 dispara");

        // Control: con Speed 0 manda idle (2,0 s) y 0,5 s no basta.
        let mut b = animator();
        b.current_state = "Locomocion".to_string();
        b.params.insert("Speed".to_string(), 0.0);
        b.state_time = 0.5;
        b.advance(0.0, &c, clip_duration);
        assert_eq!(b.current_state, "Locomocion");
    }

    #[test]
    fn transicion_durante_el_fundido_no_espera() {
        // Auditoría (menor): un trigger a mitad de fundido dispara ya.
        let c = controller();
        let mut a = animator();
        a.advance(0.0, &c, clip_duration);
        a.params.insert("walk".to_string(), 1.0);
        a.advance(0.016, &c, clip_duration);
        assert_eq!(a.current_state, "Walk");
        assert!(a.fade_from_state.is_some(), "el fundido Idle->Walk sigue en curso");
        a.params.insert("jump".to_string(), 1.0);
        a.advance(0.016, &c, clip_duration);
        assert_eq!(a.current_state, "Jump", "el trigger no espera al fin del fundido");
    }

    #[test]
    fn el_reloj_en_loop_se_envuelve() {
        // Auditoría (menor): state_time no crece sin límite en loop.
        let c = controller();
        let mut a = animator();
        a.advance(0.0, &c, clip_duration);
        a.state_time = 5.0; // idle dura 2,0 s
        a.advance(0.0, &c, clip_duration);
        assert!((a.state_time - 1.0).abs() < 1e-4, "state_time={}", a.state_time);
    }
}

#[cfg(test)]
mod tests_eventos {
    use super::*;
    use crate::scene::AnimatorData;

    fn ev(name: &str, time: f32) -> AnimEvent {
        AnimEvent {
            name: name.to_string(),
            time,
            value: None,
            text: None,
        }
    }

    fn state_def(
        name: &str,
        clip: &str,
        speed: f32,
        bucle: bool,
        blend: Option<BlendTree1D>,
        events: Vec<AnimEvent>,
    ) -> StateDef {
        StateDef {
            name: name.to_string(),
            clip: clip.to_string(),
            speed,
            r#loop: bucle,
            blend,
            blend2d: None,
            root_motion: false,
            events,
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        }
    }

    fn child_def(clip: &str, threshold: f32, events: Vec<AnimEvent>) -> BlendChild {
        BlendChild {
            clip: clip.to_string(),
            threshold,
            speed: 1.0,
            events,
        }
    }

    fn controller(states: Vec<StateDef>, default_state: &str) -> AnimatorController {
        AnimatorController {
            parameters: vec![],
            states,
            transitions: vec![],
            default_state: default_state.to_string(),
            layers: Vec::new(),
            state_machines: Vec::new(),
        }
    }

    fn animator(current_state: &str) -> AnimatorData {
        AnimatorData {
            current_state: current_state.to_string(),
            ..Default::default()
        }
    }

    fn estado(name: &str, clip: &str, bucle: bool) -> StateDef {
        state_def(name, clip, 1.0, bucle, None, Vec::new())
    }

    fn smb_ctrl_tres() -> AnimatorController {
        AnimatorController {
            parameters: Vec::new(),
            states: vec![
                estado("idle", "idle", true),
                estado("walk", "walk", true),
                estado("run", "jump", true),
            ],
            transitions: Vec::new(),
            default_state: "idle".to_string(),
            layers: Vec::new(),
            state_machines: Vec::new(),
        }
    }

    fn smb_ctrl_maquinas() -> AnimatorController {
        let mut dentro = estado("idle", "idle", true);
        dentro.full_path = "SM.Sub.Idle".to_string();
        dentro.layer_index = 0;
        let mut fuera = estado("otro", "walk", true);
        fuera.full_path = "Otro".to_string();
        fuera.layer_index = 0;
        AnimatorController {
            parameters: Vec::new(),
            states: vec![dentro, fuera],
            transitions: Vec::new(),
            default_state: "idle".to_string(),
            layers: Vec::new(),
            state_machines: vec![
                StateMachineDef {
                    path: "SM".to_string(),
                    layer_index: 0,
                    behaviours: Vec::new(),
                },
                StateMachineDef {
                    path: "SM.Sub".to_string(),
                    layer_index: 0,
                    behaviours: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn smb_secuencia_con_fundido() {
        let c = smb_ctrl_tres();
        let mut a = AnimatorData::default();
        let out = a.advance(0.0, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, vec![StateCallbackKind::Enter]);
        assert_eq!(out.state_callbacks[0].state, "idle");

        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, vec![StateCallbackKind::Update]);

        a.pending_play = Some(("walk".to_string(), 0.5));
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![StateCallbackKind::Update, StateCallbackKind::Enter]
        );
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "walk");

        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![StateCallbackKind::Update, StateCallbackKind::Update]
        );
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "walk");

        let out = a.advance(0.5, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![StateCallbackKind::Exit, StateCallbackKind::Update]
        );
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "walk");
    }

    #[test]
    fn smb_salto_instantaneo() {
        let c = smb_ctrl_tres();
        let mut a = AnimatorData::default();
        let _ = a.advance(0.0, &c, dur);
        a.pending_play = Some(("walk".to_string(), 0.0));
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, vec![StateCallbackKind::Exit, StateCallbackKind::Enter]);
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "walk");
    }

    #[test]
    fn smb_interrupcion_de_fundido() {
        let c = smb_ctrl_tres();
        let mut a = AnimatorData::default();
        let _ = a.advance(0.0, &c, dur);
        a.pending_play = Some(("walk".to_string(), 0.5));
        let _ = a.advance(0.1, &c, dur);

        a.pending_play = Some(("run".to_string(), 0.3));
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                StateCallbackKind::Update,
                StateCallbackKind::Exit,
                StateCallbackKind::Enter
            ]
        );
        assert_eq!(out.state_callbacks[0].state, "walk");
        assert_eq!(out.state_callbacks[1].state, "idle");
        assert_eq!(out.state_callbacks[2].state, "run");
    }

    #[test]
    fn smb_maquina_y_submaquina() {
        let c = smb_ctrl_maquinas();
        let mut a = AnimatorData::default();
        let out = a.advance(0.0, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                StateCallbackKind::MachineEnter,
                StateCallbackKind::MachineEnter,
                StateCallbackKind::Enter
            ]
        );
        assert_eq!(out.state_callbacks[0].machine_path, "SM");
        assert_eq!(out.state_callbacks[1].machine_path, "SM.Sub");
        // full_path del callback de máquina = ruta de la máquina
        // (la que hashea stateMachinePathHash), no la del estado.
        assert_eq!(out.state_callbacks[0].full_path, "SM");
        assert_eq!(out.state_callbacks[1].full_path, "SM.Sub");
        assert_eq!(out.state_callbacks[1].full_path_hash, 1146651169);
        assert_eq!(out.state_callbacks[1].machine_path_hash, 1146651169);
        assert_eq!(out.state_callbacks[1].short_name, "Sub");
        assert_eq!(out.state_callbacks[2].full_path, "SM.Sub.Idle");

        // Play directo a un estado de fuera: Unity no pasa por el
        // Exit de la sub-máquina, sin MachineExit.
        a.pending_play = Some(("otro".to_string(), 0.0));
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![StateCallbackKind::Exit, StateCallbackKind::Enter]
        );
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "otro");
    }

    #[test]
    fn smb_entry_exit_solo_por_nodos_de_maquina() {
        // Unity: OnStateMachineEnter/Exit solo al pasar por el
        // Entry/Exit de la sub-máquina; la transición directa a un
        // sub-estado no los emite (ni su salida posterior por Exit,
        // sin Enter anunciado que cerrar).
        let mut fuera = estado("fuera", "walk", true);
        fuera.full_path = "SM.Fuera".to_string();
        let mut dentro = estado("idle", "idle", true);
        dentro.full_path = "SM.Sub.Idle".to_string();
        let transicion = |from: &str, to: &str, param: &str| TransitionDef {
            from: from.to_string(),
            to: to.to_string(),
            conditions: vec![Condition {
                param: param.to_string(),
                op: ConditionOp::Eq,
                value: 1.0,
            }],
            fade: 0.0,
            exit_time: None,
            via_machine: None,
            exit_machine: None,
        };
        let mut via = transicion("fuera", "idle", "go");
        via.via_machine = Some("SM.Sub".to_string());
        let directa = transicion("fuera", "idle", "direct");
        let mut salida = transicion("idle", "fuera", "out");
        salida.exit_machine = Some("SM.Sub".to_string());
        let c = AnimatorController {
            parameters: vec![
                ParamDef { name: "go".to_string(), kind: ParamKind::Bool, default: 0.0 },
                ParamDef { name: "direct".to_string(), kind: ParamKind::Bool, default: 0.0 },
                ParamDef { name: "out".to_string(), kind: ParamKind::Bool, default: 0.0 },
            ],
            states: vec![fuera, dentro],
            transitions: vec![via, directa, salida],
            default_state: "fuera".to_string(),
            layers: Vec::new(),
            state_machines: vec![
                StateMachineDef { path: "SM".to_string(), layer_index: 0, behaviours: Vec::new() },
                StateMachineDef { path: "SM.Sub".to_string(), layer_index: 0, behaviours: Vec::new() },
            ],
        };
        let kinds = |out: &AdvanceOutput| {
            out.state_callbacks.iter().map(|e| e.kind).collect::<Vec<_>>()
        };
        let mut a = AnimatorData::default();
        let out = a.advance(0.0, &c, dur);
        assert_eq!(
            kinds(&out),
            vec![StateCallbackKind::MachineEnter, StateCallbackKind::Enter]
        );
        assert_eq!(out.state_callbacks[0].full_path, "SM");

        // Entrada por Entry de SM.Sub.
        a.params.insert("go".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(
            kinds(&out),
            vec![
                StateCallbackKind::Exit,
                StateCallbackKind::MachineEnter,
                StateCallbackKind::Enter
            ]
        );
        assert_eq!(out.state_callbacks[1].full_path, "SM.Sub");
        assert_eq!(out.state_callbacks[1].full_path_hash, 1146651169);
        assert_eq!(out.state_callbacks[2].full_path, "SM.Sub.Idle");

        // Salida por Exit de SM.Sub (SM sigue anunciada).
        a.params.insert("go".to_string(), 0.0);
        a.params.insert("out".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(
            kinds(&out),
            vec![
                StateCallbackKind::Exit,
                StateCallbackKind::MachineExit,
                StateCallbackKind::Enter
            ]
        );
        assert_eq!(out.state_callbacks[1].full_path, "SM.Sub");
        assert_eq!(out.state_callbacks[1].full_path_hash, 1146651169);

        // Transición directa al sub-estado: sin MachineEnter.
        a.params.insert("out".to_string(), 0.0);
        a.params.insert("direct".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(
            kinds(&out),
            vec![StateCallbackKind::Exit, StateCallbackKind::Enter]
        );

        // Salida por Exit sin Enter anunciado: sin MachineExit.
        a.params.insert("direct".to_string(), 0.0);
        a.params.insert("out".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(
            kinds(&out),
            vec![StateCallbackKind::Exit, StateCallbackKind::Enter]
        );
    }


    #[test]
    fn smb_entry_exit_anidados_sin_falsos_ni_perdidos() {
        // Peces: entrar por Entry de SM.Sub anuncia Sub y la
        // sub-máquina encadenada Inner, pero no un ancestro que se
        // entró directo; salir por Exit de Inner hacia fuera de SM
        // emite MachineExit de Inner, Sub y SM, ninguno en silencio.
        let mk = |name: &str, full: &str| {
            let mut e = estado(name, "idle", true);
            e.full_path = full.to_string();
            e
        };
        let tr = |from: &str, to: &str, param: &str| TransitionDef {
            from: from.to_string(),
            to: to.to_string(),
            conditions: vec![Condition {
                param: param.to_string(),
                op: ConditionOp::Eq,
                value: 1.0,
            }],
            fade: 0.0,
            exit_time: None,
            via_machine: None,
            exit_machine: None,
        };
        let mut via = tr("fuera", "idle", "go");
        via.via_machine = Some("SM.Sub".to_string());
        let mut salida = tr("idle", "lejos", "out");
        salida.exit_machine = Some("SM.Sub.Inner".to_string());
        let c = AnimatorController {
            parameters: vec![
                ParamDef { name: "go".to_string(), kind: ParamKind::Bool, default: 0.0 },
                ParamDef { name: "out".to_string(), kind: ParamKind::Bool, default: 0.0 },
            ],
            states: vec![
                mk("fuera", "SM.Fuera"),
                mk("idle", "SM.Sub.Inner.Idle"),
                mk("lejos", "Lejos"),
            ],
            transitions: vec![via, salida],
            default_state: "fuera".to_string(),
            layers: Vec::new(),
            state_machines: vec![
                StateMachineDef { path: "SM".to_string(), layer_index: 0, behaviours: Vec::new() },
                StateMachineDef { path: "SM.Sub".to_string(), layer_index: 0, behaviours: Vec::new() },
                StateMachineDef { path: "SM.Sub.Inner".to_string(), layer_index: 0, behaviours: Vec::new() },
            ],
        };
        let mut a = AnimatorData::default();
        let out = a.advance(0.0, &c, dur);
        assert_eq!(out.state_callbacks[0].full_path, "SM");
        a.params.insert("go".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        let enters: Vec<_> = out
            .state_callbacks
            .iter()
            .filter(|e| e.kind == StateCallbackKind::MachineEnter)
            .map(|e| e.full_path.as_str())
            .collect();
        assert_eq!(enters, vec!["SM.Sub", "SM.Sub.Inner"]);
        a.params.insert("go".to_string(), 0.0);
        a.params.insert("out".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        let exits: Vec<_> = out
            .state_callbacks
            .iter()
            .filter(|e| e.kind == StateCallbackKind::MachineExit)
            .map(|e| e.full_path.as_str())
            .collect();
        assert_eq!(exits, vec!["SM.Sub.Inner", "SM.Sub", "SM"]);
    }

    #[test]
    fn string_to_hash_como_unity() {
        // CRC32 IEEE, valores medidos fuera del motor.
        assert_eq!(animator_string_to_hash(""), 0);
        assert_eq!(animator_string_to_hash("Idle"), 2081823275);
        assert_eq!(animator_string_to_hash("Base Layer"), 756556552);
        assert_eq!(animator_string_to_hash("Base Layer.Sub"), -958656955);
    }

    #[test]
    fn cache_metadatos_invalida_al_cambiar_contenido() {
        let mut c = smb_ctrl_maquinas();
        c.layers = vec![LayerDef { name: "SM".to_string(), index: 0 }];
        let mut cache = AnimatorMetadataCache::default();
        let (json1, hit) = cache.get_or_build(&c, "ctrl", &|st| dur(&st.clip));
        assert!(!hit);
        let v: serde_json::Value = serde_json::from_str(&json1).unwrap();
        assert_eq!(v["states"][0]["fullPath"], "SM.Sub.Idle");
        assert_eq!(
            v["states"][0]["fullPathHash"],
            animator_string_to_hash("SM.Sub.Idle")
        );
        assert_eq!(v["stateMachines"][1]["fullPath"], "SM.Sub");
        assert_eq!(v["stateMachines"][1]["fullPathHash"], 1146651169);
        assert!(v["fingerprint"].as_str().is_some_and(|f| f.len() == 16));

        // Segunda llamada idéntica: acierto, mismo JSON.
        let (json2, hit) = cache.get_or_build(&c, "ctrl", &|st| dur(&st.clip));
        assert!(hit);
        assert_eq!(json1, json2);
        assert_eq!(cache.aciertos, 1);
        assert_eq!(cache.reconstrucciones, 1);

        // Cambia la duración del clip: invalida.
        let (json3, hit) = cache.get_or_build(&c, "ctrl", &|_| Some(9.0));
        assert!(!hit);
        assert_ne!(json1, json3);

        // Cambia la capa: invalida y sirve el dato nuevo.
        c.layers[0].name = "OtraCapa".to_string();
        let (json4, hit) = cache.get_or_build(&c, "ctrl", &|_| Some(9.0));
        assert!(!hit);
        assert!(json4.contains("OtraCapa"), "{json4}");

        // Cambia un campo de behaviour: invalida.
        c.states[0].behaviours.push(StateBehaviourDef {
            class: "X".to_string(),
            fields: [("marca".to_string(), serde_json::json!(1))]
                .into_iter()
                .collect(),
        });
        let (_, hit) = cache.get_or_build(&c, "ctrl", &|_| Some(9.0));
        assert!(!hit);
        c.states[0].behaviours[0]
            .fields
            .insert("marca".to_string(), serde_json::json!(2));
        let (json5, hit) = cache.get_or_build(&c, "ctrl", &|_| Some(9.0));
        assert!(!hit);
        assert!(json5.contains("\"marca\":2"), "{json5}");

        // Cambia el nombre de controlador: invalida.
        let (_, hit) = cache.get_or_build(&c, "otro_ctrl", &|_| Some(9.0));
        assert!(!hit);
        assert_eq!(cache.reconstrucciones, 6);
    }

    #[test]
    fn smb_salto_instantaneo_misma_maquina_sin_machine_exit() {
        // Peces 2026-12-27: Idle->Walk instantáneo dentro de la
        // misma máquina no dispara MachineExit/MachineEnter, y el
        // frame siguiente no repite el Exit del origen.
        let mut walk = estado("walk", "walk", true);
        walk.full_path = "SM.Sub.Walk".to_string();
        let mut c = smb_ctrl_maquinas();
        c.states.push(walk);
        let mut a = AnimatorData::default();
        let _ = a.advance(0.0, &c, dur);
        a.pending_play = Some(("walk".to_string(), 0.0));
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, vec![StateCallbackKind::Exit, StateCallbackKind::Enter]);
        assert_eq!(out.state_callbacks[0].state, "idle");
        assert_eq!(out.state_callbacks[1].state, "walk");
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, vec![StateCallbackKind::Update]);
        assert_eq!(out.state_callbacks[0].state, "walk");
    }

    #[test]
    fn smb_estado_prefijado_recibe_enter() {
        // Peces 2026-12-27: estado persistido sin Enter registrado
        // recibe MachineEnter+Enter al primer advance.
        let c = smb_ctrl_maquinas();
        let mut a = animator("idle");
        let out = a.advance(0.1, &c, dur);
        let kinds: Vec<_> = out.state_callbacks.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                StateCallbackKind::MachineEnter,
                StateCallbackKind::MachineEnter,
                StateCallbackKind::Enter,
                StateCallbackKind::Update
            ]
        );
    }

    #[test]
    fn smb_evento_con_metadatos() {
        let mut st = estado("idle", "idle", true);
        st.speed = 2.0;
        st.tag = "etiqueta".to_string();
        st.layer_index = 2;
        st.full_path = "L2.Capa.Idle".to_string();
        let c = AnimatorController {
            parameters: Vec::new(),
            states: vec![st],
            transitions: Vec::new(),
            default_state: "idle".to_string(),
            layers: vec![LayerDef {
                name: "Capa".to_string(),
                index: 2,
            }],
            state_machines: Vec::new(),
        };
        assert_eq!(c.layer_name(2), Some("Capa"));
        let mut a = AnimatorData::default();
        let _ = a.advance(0.0, &c, dur);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(out.state_callbacks.len(), 1);
        let cb = &out.state_callbacks[0];
        assert_eq!(cb.kind, StateCallbackKind::Update);
        assert_eq!(cb.tag, "etiqueta");
        assert_eq!(cb.layer_index, 2);
        assert_eq!(cb.full_path, "L2.Capa.Idle");
        assert_eq!(cb.full_path_hash, -1743570239);
        assert_eq!(cb.short_name, "Idle");
        assert_eq!(cb.short_name_hash, 2081823275);
        assert_eq!(cb.tag_hash, animator_string_to_hash("etiqueta"));
        assert!((cb.length - 2.0).abs() < 1e-6);
        assert!((cb.normalized_time - 0.1).abs() < 1e-6);
        assert!((cb.speed - 2.0).abs() < 1e-6);
    }

    fn dur(clip: &str) -> Option<f32> {
        match clip {
            "idle" | "walk" => Some(2.0),
            "jump" => Some(0.8),
            _ => None,
        }
    }

    #[test]
    fn evento_simple_loop_dispara_al_cruzar() {
        let c = controller(
            vec![state_def(
                "Walk",
                "walk",
                1.0,
                true,
                None,
                vec![ev("Paso", 0.5)],
            )],
            "Walk",
        );
        let mut a = animator("Walk");

        let out = a.advance(0.6, &c, dur);
        assert!(out.fired_events.is_empty());

        let out = a.advance(0.6, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
        let e = &out.fired_events[0];
        assert_eq!(e.name.as_str(), "Paso");
        assert_eq!(e.state.as_str(), "Walk");
        assert!((e.time - 1.0).abs() < 1e-4, "time={}", e.time);
    }

    #[test]
    fn evento_al_envolver_el_ciclo() {
        let c = controller(
            vec![state_def(
                "Walk",
                "walk",
                1.0,
                true,
                None,
                vec![ev("Paso", 0.9)],
            )],
            "Walk",
        );
        let mut a = animator("Walk");
        a.state_time = 1.5;

        let out = a.advance(0.6, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
    }

    #[test]
    fn evento_no_loop_una_sola_vez() {
        let c = controller(
            vec![state_def(
                "Jump",
                "jump",
                1.0,
                false,
                None,
                vec![ev("Aterrizar", 0.75)],
            )],
            "Jump",
        );
        let mut a = animator("Jump");

        let out = a.advance(0.5, &c, dur);
        assert!(out.fired_events.is_empty());

        let out = a.advance(0.5, &c, dur);
        assert_eq!(out.fired_events.len(), 1);

        let out = a.advance(0.5, &c, dur);
        assert!(out.fired_events.is_empty());
    }

    #[test]
    fn evento_en_hijo_de_blend() {
        let tree = BlendTree1D {
            param: "Speed".to_string(),
            children: vec![
                child_def("idle", 0.0, vec![]),
                child_def("walk", 2.5, vec![ev("PasoWalk", 0.5)]),
            ],
        };
        let c = controller(
            vec![state_def(
                "Locomocion",
                "walk",
                1.0,
                true,
                Some(tree),
                vec![],
            )],
            "Locomocion",
        );
        let mut a = animator("Locomocion");
        a.params.insert("Speed".to_string(), 2.5);

        let out = a.advance(1.2, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
        assert_eq!(out.fired_events[0].clip.as_str(), "walk");
    }

    #[test]
    fn blend2d_pesos_basicos() {
        let tree = BlendTree2D {
            param_x: "X".to_string(),
            param_y: "Y".to_string(),
            children: vec![
                BlendChild2D { clip: "a".to_string(), position: [-1.0, -1.0], speed: 1.0, events: vec![] },
                BlendChild2D { clip: "b".to_string(), position: [1.0, -1.0], speed: 1.0, events: vec![] },
                BlendChild2D { clip: "c".to_string(), position: [-1.0, 1.0], speed: 1.0, events: vec![] },
                BlendChild2D { clip: "d".to_string(), position: [1.0, 1.0], speed: 1.0, events: vec![] },
            ],
        };
        // En el centro, las cuatro esquinas pesan lo mismo.
        let w = blend_weights_2d(&tree, 0.0, 0.0);
        assert_eq!(w.len(), 4);
        for (_, peso) in &w {
            assert!((peso - 0.25).abs() < 1e-4, "peso {peso}");
        }
        // Sobre la posición de un hijo, ese hijo pesa 1.
        let w = blend_weights_2d(&tree, 1.0, 1.0);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].0.clip, "d");
        assert_eq!(w[0].1, 1.0);
        // La suma es 1 en un punto arbitrario.
        let w = blend_weights_2d(&tree, 0.3, -0.7);
        let suma: f32 = w.iter().map(|(_, p)| p).sum();
        assert!((suma - 1.0).abs() < 1e-5, "suma {suma}");
        // Árbol vacío y de un solo hijo.
        let vacio = BlendTree2D { param_x: "X".to_string(), param_y: "Y".to_string(), children: vec![] };
        assert!(blend_weights_2d(&vacio, 0.0, 0.0).is_empty());
        let uno = BlendTree2D {
            param_x: "X".to_string(),
            param_y: "Y".to_string(),
            children: vec![BlendChild2D { clip: "a".to_string(), position: [3.0, 4.0], speed: 1.0, events: vec![] }],
        };
        let w = blend_weights_2d(&uno, 0.0, 0.0);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].1, 1.0);
    }

    #[test]
    fn blend2d_mezcla_por_parametros() {
        let st = StateDef {
            name: "Movimiento".to_string(),
            clip: String::new(),
            speed: 1.0,
            r#loop: true,
            blend: None,
            blend2d: Some(BlendTree2D {
                param_x: "SpeedX".to_string(),
                param_y: "SpeedY".to_string(),
                children: vec![
                    BlendChild2D { clip: "idle".to_string(), position: [0.0, 0.0], speed: 1.0, events: vec![] },
                    BlendChild2D { clip: "walk".to_string(), position: [2.0, 0.0], speed: 1.0, events: vec![] },
                    BlendChild2D { clip: "jump".to_string(), position: [0.0, 2.0], speed: 1.0, events: vec![] },
                ],
            }),
            root_motion: false,
            events: vec![],
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        };
        let c = controller(vec![st], "Movimiento");
        let mut a = animator("Movimiento");
        // En (0,0) solo idle.
        let out = a.advance(0.1, &c, dur);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "idle");
        assert_eq!(out.samples[0].weight, 1.0);
        // En (1,1) los tres están a la misma distancia² (2): tercios.
        a.params.insert("SpeedX".to_string(), 1.0);
        a.params.insert("SpeedY".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(out.samples.len(), 3);
        for s in &out.samples {
            assert!((s.weight - 1.0 / 3.0).abs() < 1e-3, "{} {}", s.clip, s.weight);
        }
        // Sobre walk, solo walk.
        a.params.insert("SpeedX".to_string(), 2.0);
        a.params.insert("SpeedY".to_string(), 0.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(out.samples.len(), 1);
        assert_eq!(out.samples[0].clip, "walk");
    }

    #[test]
    fn evento_en_hijo_de_blend2d() {
        let st = StateDef {
            name: "Movimiento".to_string(),
            clip: String::new(),
            speed: 1.0,
            r#loop: true,
            blend: None,
            blend2d: Some(BlendTree2D {
                param_x: "SpeedX".to_string(),
                param_y: "SpeedY".to_string(),
                children: vec![
                    BlendChild2D { clip: "idle".to_string(), position: [0.0, 0.0], speed: 1.0, events: vec![] },
                    BlendChild2D { clip: "walk".to_string(), position: [2.5, 0.0], speed: 1.0, events: vec![ev("PasoWalk", 0.5)] },
                ],
            }),
            root_motion: false,
            events: vec![],
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        };
        let c = controller(vec![st], "Movimiento");
        let mut a = animator("Movimiento");
        a.params.insert("SpeedX".to_string(), 2.5);
        a.params.insert("SpeedY".to_string(), 0.0);

        let out = a.advance(1.2, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
        assert_eq!(out.fired_events[0].clip.as_str(), "walk");
    }

    #[test]
    fn hijo_sin_peso_no_dispara() {
        let tree = BlendTree1D {
            param: "Speed".to_string(),
            children: vec![
                child_def("idle", 0.0, vec![]),
                child_def("walk", 2.5, vec![ev("PasoWalk", 0.5)]),
            ],
        };
        let c = controller(
            vec![state_def(
                "Locomocion",
                "walk",
                1.0,
                true,
                Some(tree),
                vec![],
            )],
            "Locomocion",
        );
        let mut a = animator("Locomocion");
        a.params.insert("Speed".to_string(), 0.0);

        let out = a.advance(1.2, &c, dur);
        assert!(out.fired_events.is_empty());
    }

    #[test]
    fn dt_gigante_una_sola_ocurrencia() {
        let c = controller(
            vec![state_def(
                "Walk",
                "walk",
                1.0,
                true,
                None,
                vec![ev("Paso", 0.5)],
            )],
            "Walk",
        );
        let mut a = animator("Walk");

        let out = a.advance(5.5, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
    }

    #[test]
    fn speed_doble_llega_antes() {
        let c = controller(
            vec![state_def(
                "Walk",
                "walk",
                2.0,
                true,
                None,
                vec![ev("Paso", 0.5)],
            )],
            "Walk",
        );
        let mut a = animator("Walk");

        let out = a.advance(0.6, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
    }

    #[test]
    fn origen_del_fundido_sigue_disparando() {
        let c = controller(
            vec![
                state_def("Walk", "walk", 1.0, true, None, vec![]),
                state_def("Idle", "idle", 1.0, true, None, vec![ev("PasoIdle", 0.5)]),
            ],
            "Walk",
        );
        let mut a = animator("Walk");
        a.fade_from_state = Some("Idle".to_string());
        a.fade_from_time = 0.9;
        a.fade_duration = 1.0;
        a.fade_elapsed = 0.0;

        let out = a.advance(0.2, &c, dur);
        assert_eq!(out.fired_events.len(), 1);
        assert_eq!(out.fired_events[0].state.as_str(), "Idle");
    }

    #[test]
    fn sin_cruce_no_hay_eventos() {
        let c = controller(
            vec![state_def(
                "Walk",
                "walk",
                1.0,
                true,
                None,
                vec![ev("Paso", 0.5)],
            )],
            "Walk",
        );
        let mut a = animator("Walk");

        let out = a.advance(0.3, &c, dur);
        assert!(out.fired_events.is_empty());
    }
}

#[cfg(test)]
mod tests_estados {
    use super::*;
    use crate::scene::AnimatorData;

    fn dur(clip: &str) -> Option<f32> {
        match clip {
            "idle" | "walk" => Some(2.0),
            "jump" => Some(0.8),
            _ => None,
        }
    }

    fn estado(name: &str, clip: &str, bucle: bool) -> StateDef {
        StateDef {
            name: name.to_string(),
            clip: clip.to_string(),
            speed: 1.0,
            r#loop: bucle,
            blend: None,
            blend2d: None,
            root_motion: false,
            events: Vec::new(),
            tag: String::new(),
            layer_index: 0,
            full_path: String::new(),
            behaviours: Vec::new(),
        }
    }

    fn ctrl() -> AnimatorController {
        AnimatorController {
            layers: Vec::new(),
            state_machines: Vec::new(),
            parameters: vec![
                ParamDef { name: "walk".to_string(), kind: ParamKind::Bool, default: 0.0 },
                ParamDef { name: "jump".to_string(), kind: ParamKind::Trigger, default: 0.0 },
            ],
            states: vec![
                estado("Idle", "idle", true),
                estado("Walk", "walk", true),
                estado("Jump", "jump", false),
            ],
            transitions: vec![
                TransitionDef {
                    from: "Idle".to_string(),
                    to: "Walk".to_string(),
                    conditions: vec![Condition {
                        param: "walk".to_string(),
                        op: ConditionOp::Eq,
                        value: 1.0,
                    }],
                    fade: 0.25,
                    exit_time: None,
                    via_machine: None,
                    exit_machine: None,
                },
                TransitionDef {
                    from: "Walk".to_string(),
                    to: "Idle".to_string(),
                    conditions: vec![Condition {
                        param: "walk".to_string(),
                        op: ConditionOp::Eq,
                        value: 0.0,
                    }],
                    fade: 0.25,
                    exit_time: None,
                    via_machine: None,
                    exit_machine: None,
                },
                TransitionDef {
                    from: "*".to_string(),
                    to: "Jump".to_string(),
                    conditions: vec![Condition {
                        param: "jump".to_string(),
                        op: ConditionOp::Eq,
                        value: 1.0,
                    }],
                    fade: 0.1,
                    exit_time: None,
                    via_machine: None,
                    exit_machine: None,
                },
            ],
            default_state: "Idle".to_string(),
        }
    }

    fn anim(current: &str) -> AnimatorData {
        AnimatorData {
            current_state: current.to_string(),
            ..Default::default()
        }
    }

    fn resumen(out: &AdvanceOutput) -> Vec<(&str, bool)> {
        out.state_events.iter().map(|e| (e.state.as_str(), e.entered)).collect()
    }

    #[test]
    fn primer_avance_solo_enter_sin_exit() {
        let c = ctrl();
        let mut a = anim("");
        let out = a.advance(0.1, &c, dur);
        assert_eq!(resumen(&out), vec![("Idle", true)]);
    }

    #[test]
    fn ya_en_estado_no_emite_enter() {
        let c = ctrl();
        let mut a = anim("Idle");
        let out = a.advance(0.1, &c, dur);
        assert!(out.state_events.is_empty());
    }

    #[test]
    fn transicion_exit_luego_enter() {
        let c = ctrl();
        let mut a = anim("Idle");
        a.params.insert("walk".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(resumen(&out), vec![("Idle", false), ("Walk", true)]);
    }

    #[test]
    fn sin_cambio_frames_siguientes_vacios() {
        let c = ctrl();
        let mut a = anim("Idle");
        a.params.insert("walk".to_string(), 1.0);
        let _ = a.advance(0.1, &c, dur);
        // El fundido (0,25 s) se completa en estos frames: sin eventos.
        assert!(a.advance(0.1, &c, dur).state_events.is_empty());
        assert!(a.advance(0.3, &c, dur).state_events.is_empty());
    }

    #[test]
    fn crossfade_notifica_al_arrancar_no_al_completar() {
        let c = ctrl();
        let mut a = anim("Idle");
        a.pending_play = Some(("Walk".to_string(), 0.5));
        let out = a.advance(0.1, &c, dur);
        assert_eq!(resumen(&out), vec![("Idle", false), ("Walk", true)]);
        assert!(a.advance(0.6, &c, dur).state_events.is_empty());
    }

    #[test]
    fn play_instantaneo_mismo_frame() {
        let c = ctrl();
        let mut a = anim("Idle");
        a.pending_play = Some(("Walk".to_string(), 0.0));
        let out = a.advance(0.1, &c, dur);
        assert_eq!(resumen(&out), vec![("Idle", false), ("Walk", true)]);
    }

    #[test]
    fn anystate_trigger_cambia_desde_walk() {
        let c = ctrl();
        let mut a = anim("Walk");
        // walk=1 mantiene falsa la condición de vuelta a Idle: así la
        // transición que dispara es la de AnyState (orden de declaración).
        a.params.insert("walk".to_string(), 1.0);
        a.params.insert("jump".to_string(), 1.0);
        let out = a.advance(0.1, &c, dur);
        assert_eq!(resumen(&out), vec![("Walk", false), ("Jump", true)]);
    }
}
