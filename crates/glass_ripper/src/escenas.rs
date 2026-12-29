//! Conversión de escenas y prefabs de Unity (UnityYAML) a entidades de
//! glass_core. Escenas y prefabs comparten el mismo núcleo: GameObjects
//! planos → entidades, jerarquía por Transform y expansión de
//! instancias de prefab (PrefabInstance) sin vínculo vivo.

use std::collections::{HashMap, HashSet};

use glass_core::scene::{
    AmbientComponent, AnimatorData, AudioDistortionFilterData, AudioEchoFilterData,
    AudioFiltersData, AudioPassFilterData, AudioReverbFilterData, AudioSourceData, CameraData,
    CanvasData, CanvasGroupData,
    FogData, JointData, LightData, LightmapData, MeshData, PostComponent,
    ParticleEmitterData, ScriptComponentData, TransformData, WheelData, TAG_CAMARA_PRINCIPAL,
};
use glass_core::{EntityData, Prefab};
use serde_yaml::Value;

use crate::documentos::{
    booleano, campo, color, entero_de, flotante, partir_documentos, quat, referencia, texto_de,
    vec3, DocumentoUnity,
};
use crate::RipperError;
use crate::escena_fisica::fisica_de_entidad;
use crate::informe::InformeImportacion;
use crate::EstadoInforme;
use crate::instancias::{
    expandir_instancia, AnadidosInstancia, ComponenteAnadido, GameObjectAnadido,
    ResolutoresInstancia,
};

/// Resolutores que el importador proporciona a la conversión de escenas.
pub struct ContextoEscena<'a> {
    /// GUID → ruta importada del asset, relativa a `Assets/` (p. ej.
    /// "Models/X.glb", "Materiales/M.material.json",
    /// "Prefabs/P.prefab.json"); la forma relativa al proyecto
    /// ("Assets/...") solo la construye `fuente_proyecto` para
    /// `prefab_source`.
    pub rutas: &'a dyn Fn(&str) -> Option<String>,
    /// GUID de un .cs → class_name a guardar (el del script ya
    /// convertido por U4); None = no convertido (cuarentena/editor).
    pub clase_de_script: &'a dyn Fn(&str) -> Option<String>,
    /// GUID de un material físico 134 → ruta del .physmat.json
    /// importado, relativa a Assets (p. ej. "Materiales/H.physmat.json").
    pub physmat_de_guid: &'a dyn Fn(&str) -> Option<String>,
    /// (GUID del modelo, fileID de la submalla) → nombre del sub-objeto
    /// en la tabla del `.meta` (el nodo del FBX/GLB al que se enlaza la
    /// entidad). El nombre de la entidad en Unity no siempre coincide
    /// con el nodo (p. ej. «Prop_InfoLaptop» ↔ «DemoFacility_Prop_Laptop»).
    pub objeto_de_submalla: &'a dyn Fn(&str, i64) -> Option<String>,
    /// GUID de un perfil PPSv2 (`.asset`) → post ya parseado por el
    /// importador (`perfil_post_ppsv2`); None = no es perfil PPSv2 o
    /// no venía en el paquete. Lo consume el volumen global
    /// (MonoBehaviour con `sharedProfile`/`m_Profile`).
    pub post_de_guid: &'a dyn Fn(&str) -> Option<PostComponent>,
}

/// Resolutor vacío de perfiles PPSv2 (contextos de test sin perfiles).
#[cfg(test)]
pub(crate) fn sin_post(_: &str) -> Option<PostComponent> {
    None
}

/// Prefab convertido, listo para expandirse en escenas u otros prefabs.
pub struct PrefabConvertido {
    pub prefab: Prefab,
    /// fileID de Unity (de GameObject o de cualquiera de sus
    /// componentes) → id de la entidad convertida.
    pub entidad_por_fileid: HashMap<i64, u64>,
    /// fileID del documento de componente → nombre en `components`.
    pub componente_por_fileid: HashMap<i64, String>,
    pub guid_fuente: String,
}

/// Componentes que se agrupan por `m_GameObject`.
const CLASES_COMPONENTE: [i32; 43] = [
    4, 20, 23, 33, 54, 59, 64, 65, 81, 82, 95, 96, 108, 114, 120, 135, 136, 137, 143, 145, 146,
    147, 149, 153, 154, 164, 165, 168, 169, 170, 198, 199, 215, 218, 222, 223, 224, 225, 895512359,
    1773428102, 1818360608, 1818360609, 1818360610,
];

/// Clases de articulación Unity: Hinge 59, Spring 145, Character 147,
/// Fixed 149, Configurable 153.
fn es_joint(clase: i32) -> bool {
    matches!(clase, 59 | 145 | 147 | 149 | 153)
}

/// Claves estándar de un MonoBehaviour (no son campos del script).
pub(crate) const CLAVES_ESTANDAR: [&str; 10] = [
    "m_ObjectHideFlags",
    "m_CorrespondingSourceObject",
    "m_PrefabInstance",
    "m_PrefabAsset",
    "m_GameObject",
    "m_Enabled",
    "m_EditorHideFlags",
    "m_Script",
    "m_Name",
    "m_EditorClassIdentifier",
];

/// Avisos de un archivo: las cadenas idénticas se cuentan y se vuelcan
/// una sola vez, con «(×N)» si aparecieron más de una vez.
#[derive(Default)]
struct Avisos {
    orden: Vec<String>,
    cuenta: HashMap<String, usize>,
}

impl Avisos {
    fn sumar(&mut self, texto: String) {
        if let Some(n) = self.cuenta.get_mut(&texto) {
            *n += 1;
            return;
        }
        self.cuenta.insert(texto.clone(), 1);
        self.orden.push(texto);
    }

    fn lineas(&self) -> Vec<String> {
        self.orden
            .iter()
            .map(|t| match self.cuenta.get(t) {
                Some(&n) if n > 1 => format!("{t} (×{n})"),
                _ => t.clone(),
            })
            .collect()
    }
}

/// Transform crudo de una entidad, para montar la jerarquía después.
struct Jerarquia {
    entidad: u64,
    transform: i64,
    padre: i64,
    hijos: Vec<i64>,
}

/// Resultado del núcleo compartido.
struct Nucleo {
    entidades: Vec<EntityData>,
    /// Número de entidades planas (las primeras de `entidades`).
    planas: usize,
    /// fileID de los objetos planos → entidad.
    por_fileid: HashMap<i64, u64>,
    /// fileID de cada documento de componente → nombre que escribió en `components`.
    componente_por_fileid: HashMap<i64, String>,
    avisos: Avisos,
    /// Resumen por prefab (guid) de las instancias de la escena, para
    /// el informe de importación; vacío al convertir prefabs.
    resumen: Vec<(String, ResumenPrefab)>,
}

/// Resumen por prefab (guid) de las instancias de un archivo, para el
/// informe de escena.
struct ResumenPrefab {
    nombre: String,
    instancias: usize,
    entidades: usize,
    aplicadas: usize,
}

fn acumular_resumen(
    resumen: &mut Vec<(String, ResumenPrefab)>,
    guid: &str,
    nombre: &str,
    entidades: usize,
    aplicadas: usize,
) {
    match resumen.iter_mut().find(|(g, _)| g.as_str() == guid) {
        Some((_, r)) => {
            r.instancias += 1;
            r.entidades += entidades;
            r.aplicadas += aplicadas;
        }
        None => resumen.push((
            guid.to_string(),
            ResumenPrefab {
                nombre: nombre.to_string(),
                instancias: 1,
                entidades,
                aplicadas,
            },
        )),
    }
}

// Conversión de ejes Unity → motor (la misma que `crate::ejes`):
// posición z → −z, cuaternión (−x, −y, z, w), escala igual.
fn eje_posicion(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[1], -p[2]]
}

fn eje_rotacion(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], q[2], q[3]]
}

fn transform_unity(v: &Value) -> TransformData {
    let mut t = TransformData::default();
    let q = campo(v, "m_LocalRotation")
        .and_then(quat)
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    t.set_rotation_quat(eje_rotacion(q));
    if let Some(p) = campo(v, "m_LocalPosition").and_then(vec3) {
        t.position = eje_posicion(p);
    }
    if let Some(s) = campo(v, "m_LocalScale").and_then(vec3) {
        t.scale = s;
    }
    t
}

fn id_ref(v: &Value, clave: &str) -> i64 {
    campo(v, clave).and_then(referencia).map_or(0, |r| r.file_id)
}

pub(crate) fn guid_ref(v: &Value, clave: &str) -> Option<String> {
    campo(v, clave).and_then(referencia).and_then(|r| r.guid)
}

/// Un objeto ScriptableObject dentro de un `.asset` convertido
/// (paquete 2; convergencia: formato único, con `name` para que
/// `Resources.Load` pueda poner `instancia.name`): su fileID local, el
/// nombre del documento (`m_Name`), la clase C# y sus campos
/// serializados (con las referencias como etiqueta `$ref`, igual que en
/// `script_data.campos`).
#[derive(Debug, Clone, serde::Serialize)]
pub struct ObjetoScriptable {
    #[serde(rename = "fileID")]
    pub file_id: i64,
    pub name: String,
    pub class: String,
    pub fields: std::collections::BTreeMap<String, serde_json::Value>,
}

/// Un `.asset` convertido a JSON (paquete 2): el guid del archivo y sus
/// objetos (un .asset puede traer varios sub-assets, cada uno con su
/// fileID). Se escribe como `{stem}.so.json`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AssetScriptable {
    pub guid: String,
    pub objects: Vec<ObjetoScriptable>,
}

/// Parsea un perfil de Post Processing Stack v2 (`.asset` BIRP) por
/// estructura: documentos MonoBehaviour cuyo `m_Name` es el efecto
/// (`ColorGrading`, `Bloom`, `Vignette`) y parámetros serializados
/// como `{overrideState, value}`. Solo aplican los parámetros con
/// `overrideState` activo de efectos activos (`active`/`enabled` si
/// vienen); el resto queda en el defecto del propio PPSv2 (sin
/// grading: exposición 1 y tonemapper None; sin bloom/viñeta:
/// intensidad 0; umbral 1; color de viñeta negro), NO en el legado
/// del motor: un volumen global explícito sustituye al look heredado
/// igual que en Unity. `None` si ningún documento es un efecto PPSv2
/// conocido (no es un perfil).
pub fn perfil_post_ppsv2(docs: &[DocumentoUnity]) -> Option<PostComponent> {
    // Valor de un parámetro PPSv2 solo si su override está activo.
    fn parametro<'v>(v: &'v Value, clave: &str) -> Option<&'v Value> {
        let p = campo(v, clave)?;
        if campo(p, "overrideState").is_some() && !booleano(p, "overrideState") {
            return None;
        }
        campo(p, "value")
    }
    fn flotante_param(v: &Value, clave: &str) -> Option<f32> {
        let p = campo(v, clave)?;
        if campo(p, "overrideState").is_some() && !booleano(p, "overrideState") {
            return None;
        }
        flotante(p, "value")
    }
    fn entero_param(v: &Value, clave: &str) -> Option<i64> {
        let p = campo(v, clave)?;
        if campo(p, "overrideState").is_some() && !booleano(p, "overrideState") {
            return None;
        }
        entero_de(p, "value")
    }
    fn efecto_activo(v: &Value) -> bool {
        // `active` es booleano plano; `enabled` es parámetro PPSv2
        // {overrideState, value} en el asset real.
        let active_ok = campo(v, "active").is_none() || booleano(v, "active");
        let enabled_ok = match campo(v, "enabled") {
            None => true,
            Some(p) if campo(p, "value").is_some() => booleano(p, "value"),
            Some(_) => booleano(v, "enabled"),
        };
        active_ok && enabled_ok
    }

    let mut post = PostComponent {
        exposure: 1.0,
        intensity: 0.0,
        vignette: 0.0,
        tonemapper: 0,
        bloom_threshold: 1.0,
        vignette_color: [0.0, 0.0, 0.0],
        saturation: 0.0,
        contrast: 0.0,
    };
    let mut es_perfil = false;
    for doc in docs {
        if doc.clase != 114 {
            continue;
        }
        let v = &doc.valor;
        let nombre = texto_de(v, "m_Name").unwrap_or_default();
        match nombre.trim() {
            "ColorGrading" => {
                es_perfil = true;
                if !efecto_activo(v) {
                    continue;
                }
                if let Some(ev) = flotante_param(v, "postExposure") {
                    if ev.is_finite() {
                        post.exposure = 2.0f32.powf(ev);
                    }
                }
                if let Some(t) = entero_param(v, "tonemapper") {
                    post.tonemapper = (t as i32).clamp(0, 2);
                }
                if let Some(x) = flotante_param(v, "saturation") {
                    post.saturation = x;
                }
                if let Some(x) = flotante_param(v, "contrast") {
                    post.contrast = x;
                }
            }
            "Bloom" => {
                es_perfil = true;
                if !efecto_activo(v) {
                    continue;
                }
                if let Some(x) = flotante_param(v, "intensity") {
                    post.intensity = x;
                }
                if let Some(x) = flotante_param(v, "threshold") {
                    post.bloom_threshold = x;
                }
            }
            "Vignette" => {
                es_perfil = true;
                if !efecto_activo(v) {
                    continue;
                }
                if let Some(x) = flotante_param(v, "intensity") {
                    post.vignette = x;
                }
                if let Some(c) = parametro(v, "color").and_then(color) {
                    post.vignette_color = [c[0], c[1], c[2]];
                }
            }
            _ => {}
        }
    }
    es_perfil.then_some(post)
}

/// Convierte un `.asset` de Unity (YAML con documentos MonoBehaviour,
/// clase 114) al JSON de paquete 2. Cada documento necesita su
/// `m_Script` resoluble a clase C# (`clase_de_script`); sin él, el
/// objeto se omite con aviso. Sin ningún objeto resoluble, error.
#[cfg(test)]
pub(crate) fn convertir_scriptableobject(
    guid: &str,
    texto: &str,
    clase_de_script: &dyn Fn(&str) -> Option<String>,
) -> Result<(AssetScriptable, Vec<String>), String> {
    let docs = partir_documentos(texto);
    convertir_scriptableobject_docs(guid, &docs, clase_de_script)
}

pub(crate) fn convertir_scriptableobject_docs(
    guid: &str,
    docs: &[DocumentoUnity],
    clase_de_script: &dyn Fn(&str) -> Option<String>,
) -> Result<(AssetScriptable, Vec<String>), String> {
    let mut avisos = Vec::new();
    let mut objects = Vec::new();
    for doc in docs {
        if doc.clase != 114 {
            continue;
        }
        let Some(script_guid) = guid_ref(&doc.valor, "m_Script") else {
            avisos.push(format!(
                "objeto fileID {} sin m_Script: se omite",
                doc.file_id
            ));
            continue;
        };
        let Some(clase) = clase_de_script(&script_guid) else {
            avisos.push(format!(
                "script no convertido (guid {script_guid}): el objeto fileID {} se omite",
                doc.file_id
            ));
            continue;
        };
        let mut fields = std::collections::BTreeMap::new();
        if let Some(m) = doc.valor.as_mapping() {
            for (k, valor) in m {
                let Some(k) = k.as_str() else { continue };
                if CLAVES_ESTANDAR.contains(&k) || k == "serializedVersion" {
                    continue;
                }
                match valor_json(valor) {
                    Some(j) => {
                        fields.insert(k.to_string(), j);
                    }
                    None => avisos.push(format!(
                        "campo no convertible a JSON en {clase}: {k}"
                    )),
                }
            }
        }
        objects.push(ObjetoScriptable {
            file_id: doc.file_id,
            name: texto_de(&doc.valor, "m_Name").unwrap_or_default(),
            class: clase,
            fields,
        });
    }
    if objects.is_empty() {
        return Err(
            "el .asset no trae ningún ScriptableObject con script resoluble".to_string(),
        );
    }
    Ok((
        AssetScriptable {
            guid: guid.to_string(),
            objects,
        },
        avisos,
    ))
}

/// Convierte un valor YAML de Unity a JSON (C0b, campos serializados).
/// Una referencia a un objeto de Unity (`{fileID: ...}`) NO se descarta:
/// viaja como objeto etiquetado `{"$ref": {"guid", "fileID", "type"}}`
/// (convergencia: etiqueta única `$ref`; antes `$unityRef`). El lado C#
/// resuelve la etiqueta solo para campos ScriptableObject; para
/// cualquier otro tipo la rechaza con aviso. Una referencia nula
/// (`fileID: 0`) viaja como null. Devuelve `None` solo si el valor no
/// es convertible a JSON (p. ej. una clave de mapping no textual).
pub(crate) fn valor_json(v: &Value) -> Option<serde_json::Value> {
    match v {
        Value::Null => Some(serde_json::Value::Null),
        Value::Bool(b) => Some(serde_json::Value::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(serde_json::json!(i))
            } else if let Some(u) = n.as_u64() {
                Some(serde_json::json!(u))
            } else {
                n.as_f64().map(|f| serde_json::json!(f))
            }
        }
        Value::String(s) => Some(serde_json::Value::String(s.clone())),
        Value::Sequence(seq) => {
            let mut salida = Vec::with_capacity(seq.len());
            for item in seq {
                salida.push(valor_json(item)?);
            }
            Some(serde_json::Value::Array(salida))
        }
        Value::Mapping(m) => {
            if m.keys().any(|k| k.as_str() == Some("fileID")) {
                let r = referencia(v)?;
                if r.file_id == 0 {
                    return Some(serde_json::Value::Null);
                }
                let mut ref_json = serde_json::Map::new();
                ref_json.insert(
                    "guid".to_string(),
                    r.guid
                        .map(serde_json::Value::String)
                        .unwrap_or(serde_json::Value::Null),
                );
                ref_json.insert("fileID".to_string(), serde_json::json!(r.file_id));
                ref_json.insert("type".to_string(), serde_json::json!(r.tipo));
                let mut salida = serde_json::Map::new();
                salida.insert("$ref".to_string(), serde_json::Value::Object(ref_json));
                return Some(serde_json::Value::Object(salida));
            }
            let mut salida = serde_json::Map::new();
            for (k, val) in m {
                let k = k.as_str()?;
                salida.insert(k.to_string(), valor_json(val)?);
            }
            Some(serde_json::Value::Object(salida))
        }
        Value::Tagged(t) => valor_json(&t.value),
    }
}


/// Anota las referencias locales (`$ref` sin guid) de un valor JSON de
/// campos con la entidad convertida (`"entity"`), para que el runtime
/// resuelva Transform/GameObject/componente de la escena (en Unity una
/// referencia sin guid apunta a un objeto del mismo archivo). Con
/// `remapear` (expansión de prefab) una `entity` ya anotada en el
/// espacio del prefab pasa al id del clon; sin ella se resuelve el
/// fileID con `resolver`. Lo irresoluble con `marcar_nulo` queda
/// `"entity": null`: marca explícita para que una pasada posterior con
/// otro mapa no lo case por colisión de fileID.
pub(crate) fn anotar_refs_locales(
    valor: &mut serde_json::Value,
    resolver: &dyn Fn(i64) -> Option<u64>,
    remapear: Option<&HashMap<u64, u64>>,
    marcar_nulo: bool,
) {
    match valor {
        serde_json::Value::Array(items) => {
            for item in items {
                anotar_refs_locales(item, resolver, remapear, marcar_nulo);
            }
        }
        serde_json::Value::Object(mapa) => {
            let es_ref_local = mapa.get("$ref").is_some_and(|r| {
                r.get("guid").is_none_or(|g| g.is_null())
            });
            if es_ref_local {
                if let Some(r) = mapa.get_mut("$ref").and_then(|r| r.as_object_mut()) {
                    // Referencia escrita por una modificación de
                    // PrefabInstance: su fileID es del archivo
                    // contenedor. En la anotación de la expansión
                    // (marcar_nulo) se le quita la etiqueta y se deja
                    // sin resolver para la pasada del contenedor; en
                    // esa pasada se resuelve como cualquier local.
                    if r.remove("de_modificacion").is_some() && marcar_nulo {
                        // Si el fileID existe en el prefab fuente, la
                        // referencia es a un objeto de la propia
                        // instancia y resuelve al clon; si no, es del
                        // contenedor y queda para su pasada final.
                        let fid = r.get("fileID").and_then(|f| f.as_i64()).unwrap_or(0);
                        if let Some(ent) = resolver(fid) {
                            r.insert("entity".to_string(), serde_json::json!(ent));
                        }
                        return;
                    }
                    match r.get("entity").and_then(|e| e.as_u64()) {
                        Some(vieja) => {
                            if let Some(nueva) =
                                remapear.and_then(|m| m.get(&vieja).copied())
                            {
                                r.insert("entity".to_string(), serde_json::json!(nueva));
                            }
                        }
                        None if !r.contains_key("entity") => {
                            let fid = r.get("fileID").and_then(|f| f.as_i64()).unwrap_or(0);
                            match resolver(fid) {
                                Some(ent) => {
                                    r.insert("entity".to_string(), serde_json::json!(ent));
                                }
                                None if marcar_nulo => {
                                    r.insert("entity".to_string(), serde_json::Value::Null);
                                }
                                None => {}
                            }
                        }
                        None => {}
                    }
                }
                return;
            }
            for v in mapa.values_mut() {
                anotar_refs_locales(v, resolver, remapear, marcar_nulo);
            }
        }
        _ => {}
    }
}

/// Anota las referencias locales de los campos de script de una entidad.
pub(crate) fn anotar_refs_entidad(
    e: &mut EntityData,
    resolver: &dyn Fn(i64) -> Option<u64>,
    remapear: Option<&HashMap<u64, u64>>,
    marcar_nulo: bool,
) {
    if e.scripts.is_empty() && e.script_data.is_none() {
        return;
    }
    let mut scripts = e.all_scripts();
    for sd in &mut scripts {
        for v in sd.campos.values_mut() {
            anotar_refs_locales(v, resolver, remapear, marcar_nulo);
        }
    }
    if !scripts.is_empty() {
        e.set_scripts(scripts);
    }
}

/// fileIDs de una lista de `m_Modification` (`m_AddedGameObjects`,
/// `m_AddedComponents`): referencias `{fileID}` o, en versiones
/// recientes, entradas con `addedObject: {fileID}`. Sin ceros.
fn refs_modificacion(m: &Value, clave: &str) -> Vec<i64> {
    campo(m, clave)
        .and_then(Value::as_sequence)
        .map(|s| {
            s.iter()
                .filter_map(|x| {
                    referencia(x)
                        .filter(|r| r.file_id != 0)
                        .or_else(|| campo(x, "addedObject").and_then(referencia))
                })
                .map(|r| r.file_id)
                .filter(|&f| f != 0)
                .collect()
        })
        .unwrap_or_default()
}

/// Nombre que la conversión escribe en `components` para un documento
/// de componente (None: Transform/RectTransform o clase sin conversión).
fn minmax(v: Option<&Value>, def: [f32; 2]) -> [f32; 2] {
    let Some(v) = v else { return def; };
    let estado = entero_de(v, "minMaxState").unwrap_or(0);
    let scalar = flotante(v, "scalar");
    if estado == 3 {
        let a = flotante(v, "minScalar").or(scalar).unwrap_or(def[0]);
        let b = scalar.unwrap_or(def[1]);
        if a.is_finite() && b.is_finite() {
            if a <= b { [a, b] } else { [b, a] }
        } else {
            def
        }
    } else {
        match scalar {
            Some(s) if s.is_finite() => [s, s],
            _ => def,
        }
    }
}

fn nombre_componente(clase: i32) -> Option<&'static str> {
    Some(match clase {
        20 => "Camera",
        33 => "MeshFilter",
        108 => "Light",
        95 => "Animator",
        23 | 137 => "MeshRenderer",
        54 => "RigidBody",
        64 | 65 | 135 | 136 => "Collider",
        146 => "WheelCollider",
        59 => "HingeJoint",
        145 => "SpringJoint",
        147 => "CharacterJoint",
        149 => "FixedJoint",
        153 => "ConfigurableJoint",
        143 => "CharacterController",
        81 => "AudioListener",
        82 => "AudioSource",
        164 => "AudioReverbFilter",
        165 => "AudioHighPassFilter",
        168 => "AudioEchoFilter",
        169 => "AudioLowPassFilter",
        170 => "AudioDistortionFilter",
        96 => "TrailRenderer",
        120 => "LineRenderer",
        215 => "ReflectionProbe",
        218 => "Terrain",
        154 => "Collider",
        198 | 199 => "ParticleEmitter",
        222 => "CanvasRenderer",
        223 => "Canvas",
        225 => "CanvasGroup",
        // Constraints (ClassID grandes de Unity, referencia oficial):
        // sin esto el componente se omitía y GetComponent devolvía null.
        1773428102 => "ParentConstraint",
        895512359 => "AimConstraint",
        1818360608 => "PositionConstraint",
        1818360609 => "RotationConstraint",
        1818360610 => "ScaleConstraint",
        114 => "Script",
        _ => return None,
    })
}

fn sin_directorios(ruta: &str) -> &str {
    ruta.rsplit(['/', '\\']).next().unwrap_or(ruta)
}

fn quitar_extension(s: &str) -> &str {
    match s.rfind('.') {
        Some(i) if i > 0 => &s[..i],
        _ => s,
    }
}

/// Mesh builtin de Unity (guid de recursos por defecto + fileID
/// fijo) → primitiva del motor con el tamaño de Unity.
fn modelo_builtin(guid: &str, fid: i64) -> Option<&'static str> {
    if guid != "0000000000000000e000000000000000" {
        return None;
    }
    match fid {
        10202 => Some("unity_cube"),
        10206 => Some("cylinder"),
        10207 => Some("sphere"),
        10208 => Some("capsule"),
        10209 => Some("unity_plane"),
        10210 => Some("quad"),
        _ => None,
    }
}

/// "Assets/Models/Casa.glb" → "Casa".
fn nombre_modelo(ruta: &str) -> String {
    let base = sin_directorios(ruta);
    base.strip_suffix(".glb")
        .unwrap_or_else(|| quitar_extension(base))
        .to_string()
}

/// "Assets/Materiales/Madera.material.json" → "Madera".
fn nombre_material(ruta: &str) -> String {
    let base = sin_directorios(ruta);
    let base = base.strip_suffix(".json").unwrap_or(base);
    base.strip_suffix(".material").unwrap_or(base).to_string()
}

/// Ruta del plan → `prefab_source` (relativa al PROYECTO, ver
/// `ruta_fuente_prefab` en glass_core): el plan da rutas relativas a
/// `Assets/` (p. ej. "Prefabs/Casa.prefab.json"), así que se antepone
/// el componente si falta; si ya lo trae, se deja tal cual. Sin el
/// componente, el resolver del editor no encuentra el asset y el
/// vínculo nace roto (cazado en el test físico de FiringRange).
fn fuente_proyecto(ruta: &str) -> String {
    let primero = ruta.split('/').next().unwrap_or("");
    if primero.eq_ignore_ascii_case("assets") {
        ruta.to_string()
    } else {
        format!("Assets/{ruta}")
    }
}

/// "Assets/Anim/Jugador.controller.json" → "Jugador".
fn nombre_controlador(ruta: &str) -> String {
    let base = sin_directorios(ruta);
    let base = base.strip_suffix(".json").unwrap_or(base);
    quitar_extension(base).to_string()
}

fn anadir_componente(e: &mut EntityData, nombre: &str) {
    if !e.components.iter().any(|c| c == nombre) {
        e.components.push(nombre.to_string());
    }
}

/// WheelCollider de Unity → `WheelData` (campos serializados; motor/
/// freno/dirección son de runtime y nacen a 0, como en Unity).
fn rueda_de(v: &Value) -> WheelData {
    let mut w = WheelData {
        enabled: campo(v, "m_Enabled").is_none() || booleano(v, "m_Enabled"),
        ..Default::default()
    };
    if let Some(c) = campo(v, "m_Center").and_then(vec3) {
        w.center = c;
    }
    if let Some(x) = flotante(v, "m_Radius") {
        w.radius = x;
    }
    if let Some(x) = flotante(v, "m_SuspensionDistance") {
        w.suspension_distance = x;
    }
    if let Some(muelle) = campo(v, "m_SuspensionSpring") {
        if let Some(x) = flotante(muelle, "spring") {
            w.suspension_spring = x;
        }
        if let Some(x) = flotante(muelle, "damper") {
            w.suspension_damper = x;
        }
        if let Some(x) = flotante(muelle, "targetPosition") {
            w.suspension_target_position = x;
        }
    }
    if let Some(x) = flotante(v, "m_Mass") {
        w.mass = x;
    }
    if let Some(x) = flotante(v, "m_ForceAppPointDistance") {
        w.force_app_point_distance = x;
    }
    let friccion = |clave: &str, destino: &mut [f32; 5]| {
        if let Some(f) = campo(v, clave) {
            for (i, nombre) in [
                "extremumSlip",
                "extremumValue",
                "asymptoteSlip",
                "asymptoteValue",
                "stiffness",
            ]
            .iter()
            .enumerate()
            {
                if let Some(x) = flotante(f, nombre) {
                    destino[i] = x;
                }
            }
        }
    };
    friccion("m_ForwardFriction", &mut w.forward_friction);
    friccion("m_SidewaysFriction", &mut w.sideways_friction);
    w
}

/// Valor de filtro acotado al rango de Unity; ausente o no finito
/// deja el defecto, como hace Unity al cargar.
fn filtro_acotado(v: &Value, clave: &str, defecto: f32, min: f32, max: f32) -> f32 {
    match flotante(v, clave) {
        Some(x) if x.is_finite() => x.clamp(min, max),
        _ => defecto,
    }
}

/// Filtro de audio de Unity (clases 164/165/168/169/170) →
/// `AudioFiltersData`. Campos serializados del YAML de Unity
/// (manual de cada filtro); `m_Enabled` ausente = encendido, como
/// el resto de componentes. Si el GameObject trae dos filtros del
/// mismo tipo (Unity lo permite y conserva ambos; decisión del
/// motor, como AudioSource en esta conversión), se usa el último.
fn aplicar_filtro_audio(filtros: &mut AudioFiltersData, clase: i32, v: &Value) {
    let enabled = campo(v, "m_Enabled").is_none() || booleano(v, "m_Enabled");
    match clase {
        169 => {
            filtros.low_pass = Some(AudioPassFilterData {
                enabled,
                cutoff_frequency: filtro_acotado(v, "m_CutoffFrequency", 5000.0, 10.0, 22000.0),
                resonance_q: filtro_acotado(v, "m_LowpassResonanceQ", 1.0, 1.0, 10.0),
            });
        }
        165 => {
            filtros.high_pass = Some(AudioPassFilterData {
                enabled,
                cutoff_frequency: filtro_acotado(v, "m_CutoffFrequency", 5000.0, 10.0, 22000.0),
                resonance_q: filtro_acotado(v, "m_HighpassResonanceQ", 1.0, 1.0, 10.0),
            });
        }
        170 => {
            filtros.distortion = Some(AudioDistortionFilterData {
                enabled,
                distortion_level: filtro_acotado(v, "m_DistortionLevel", 0.5, 0.0, 1.0),
            });
        }
        168 => {
            filtros.echo = Some(AudioEchoFilterData {
                enabled,
                delay: filtro_acotado(v, "m_Delay", 500.0, 10.0, 5000.0),
                decay_ratio: filtro_acotado(v, "m_DecayRatio", 0.5, 0.0, 1.0),
                dry_mix: filtro_acotado(v, "m_DryMix", 1.0, 0.0, 1.0),
                wet_mix: filtro_acotado(v, "m_WetMix", 1.0, 0.0, 1.0),
            });
        }
        164 => {
            filtros.reverb = Some(AudioReverbFilterData {
                enabled,
                reverb_preset: entero_de(v, "m_ReverbPreset").unwrap_or(1).clamp(0, 27) as i32,
                dry_level: filtro_acotado(v, "m_DryLevel", 0.0, -10000.0, 0.0),
                room: filtro_acotado(v, "m_Room", -1000.0, -10000.0, 0.0),
                room_hf: filtro_acotado(v, "m_RoomHF", -100.0, -10000.0, 0.0),
                room_lf: filtro_acotado(v, "m_RoomLF", 0.0, -10000.0, 0.0),
                decay_time: filtro_acotado(v, "m_DecayTime", 1.49, 0.1, 20.0),
                decay_hf_ratio: filtro_acotado(v, "m_DecayHFRatio", 0.83, 0.1, 2.0),
                reflections_level: filtro_acotado(v, "m_ReflectionsLevel", -2602.0, -10000.0, 1000.0),
                reflections_delay: filtro_acotado(v, "m_ReflectionsDelay", 0.007, 0.0, 0.3),
                reverb_level: filtro_acotado(v, "m_ReverbLevel", 200.0, -10000.0, 2000.0),
                reverb_delay: filtro_acotado(v, "m_ReverbDelay", 0.011, 0.0, 0.1),
                hf_reference: filtro_acotado(v, "m_HFReference", 5000.0, 1000.0, 20000.0),
                lf_reference: filtro_acotado(v, "m_LFReference", 250.0, 20.0, 1000.0),
                density: filtro_acotado(v, "m_Density", 100.0, 0.0, 100.0),
                diffusion: filtro_acotado(v, "m_Diffusion", 100.0, 0.0, 100.0),
            });
        }
        _ => {}
    }
}

/// Límite/drive de joint Unity → [limit|spring, bounciness|damper, contact|fuerza].
fn limite_de(v: &Value, clave: &str, nombres: [&str; 3]) -> Option<[f32; 3]> {
    let c = campo(v, clave)?;
    Some([
        flotante(c, nombres[0]).unwrap_or(0.0),
        flotante(c, nombres[1]).unwrap_or(0.0),
        flotante(c, nombres[2]).unwrap_or(0.0),
    ])
}

/// Joint de Unity (familia completa) → `JointData`. El connectedBody
/// se resuelve después, cuando todas las entidades existen.
fn joint_de(clase: i32, v: &Value) -> JointData {
    let mut j = JointData {
        kind: match clase {
            59 => "Hinge",
            145 => "Spring",
            147 => "Character",
            149 => "Fixed",
            _ => "Configurable",
        }
        .to_string(),
        ..Default::default()
    };
    if let Some(c) = campo(v, "m_Anchor").and_then(vec3) {
        j.anchor = c;
    }
    if let Some(c) = campo(v, "m_ConnectedAnchor").and_then(vec3) {
        j.connected_anchor = c;
    }
    if let Some(x) = entero_de(v, "m_AutoConfigureConnectedAnchor") {
        j.auto_configure_connected_anchor = x != 0;
    }
    if let Some(c) = campo(v, "m_Axis").and_then(vec3) {
        j.axis = c;
    }
    if let Some(c) = campo(v, "m_SecondaryAxis").and_then(vec3) {
        j.secondary_axis = c;
    }
    let movimiento = |clave: &str| entero_de(v, clave).unwrap_or(0).clamp(0, 2) as u8;
    j.x_motion = movimiento("m_XMotion");
    j.y_motion = movimiento("m_YMotion");
    j.z_motion = movimiento("m_ZMotion");
    j.angular_x_motion = movimiento("m_AngularXMotion");
    j.angular_y_motion = movimiento("m_AngularYMotion");
    j.angular_z_motion = movimiento("m_AngularZMotion");
    if let Some(l) = limite_de(v, "m_LinearLimit", ["limit", "bounciness", "contactDistance"]) {
        j.linear_limit = l;
    }
    // Angular X trae bajo/alto en Unity; se guarda el de mayor magnitud.
    let bajo = limite_de(v, "m_LowAngularXLimit", ["limit", "bounciness", "contactDistance"]);
    let alto = limite_de(v, "m_HighAngularXLimit", ["limit", "bounciness", "contactDistance"]);
    j.angular_x_limit = match (bajo, alto) {
        (Some(b), Some(a)) => {
            if b[0].abs() >= a[0].abs() {
                b
            } else {
                a
            }
        }
        (Some(b), None) => b,
        (None, Some(a)) => a,
        (None, None) => limite_de(v, "m_AngularXLimit", ["limit", "bounciness", "contactDistance"])
            .unwrap_or([0.0; 3]),
    };
    if let Some(l) = limite_de(v, "m_AngularYLimit", ["limit", "bounciness", "contactDistance"]) {
        j.angular_y_limit = l;
    }
    if let Some(l) = limite_de(v, "m_AngularZLimit", ["limit", "bounciness", "contactDistance"]) {
        j.angular_z_limit = l;
    }
    // CharacterJoint: twist/swing a los límites angulares.
    if clase == 147 {
        if let Some(l) = limite_de(v, "m_HighTwistLimit", ["limit", "bounciness", "contactDistance"]) {
            j.angular_x_limit = l;
        }
        if let Some(l) = limite_de(v, "m_Swing1Limit", ["limit", "bounciness", "contactDistance"]) {
            j.angular_y_limit = l;
        }
        if let Some(l) = limite_de(v, "m_Swing2Limit", ["limit", "bounciness", "contactDistance"]) {
            j.angular_z_limit = l;
        }
        j.angular_x_motion = 1;
        j.angular_y_motion = 1;
        j.angular_z_motion = 1;
    }
    let drive = ["positionSpring", "positionDamper", "maximumForce"];
    if let Some(d) = limite_de(v, "m_XDrive", drive) {
        j.x_drive = d;
    }
    if let Some(d) = limite_de(v, "m_YDrive", drive) {
        j.y_drive = d;
    }
    if let Some(d) = limite_de(v, "m_ZDrive", drive) {
        j.z_drive = d;
    }
    if let Some(d) = limite_de(v, "m_AngularXDrive", drive) {
        j.angular_x_drive = d;
    }
    if let Some(d) = limite_de(v, "m_AngularYZDrive", drive) {
        j.angular_yz_drive = d;
    }
    if let Some(c) = campo(v, "m_TargetPosition").and_then(vec3) {
        j.target_position = c;
    }
    if let Some(q) = campo(v, "m_TargetRotation").and_then(quat) {
        j.target_rotation = q;
    }
    if let Some(x) = flotante(v, "m_BreakForce") {
        j.break_force = x;
    }
    if let Some(x) = flotante(v, "m_BreakTorque") {
        j.break_torque = x;
    }
    if campo(v, "m_EnableCollision").is_some() {
        j.enable_collision = booleano(v, "m_EnableCollision");
    }
    // HingeJoint
    j.use_motor = booleano(v, "m_UseMotor");
    if let Some(motor) = campo(v, "m_Motor") {
        j.motor_target_velocity = flotante(motor, "targetVelocity").unwrap_or(0.0);
        j.motor_force = flotante(motor, "force").unwrap_or(0.0);
    }
    j.use_limits = booleano(v, "m_UseLimits");
    if let Some(limites) = campo(v, "m_Limits") {
        j.limits = [
            flotante(limites, "min").unwrap_or(0.0),
            flotante(limites, "max").unwrap_or(0.0),
        ];
    }
    // SpringJoint
    j.spring = flotante(v, "m_Spring").unwrap_or(0.0);
    j.damper = flotante(v, "m_Damper").unwrap_or(0.0);
    j.min_distance = flotante(v, "m_MinDistance").unwrap_or(0.0);
    j.max_distance = flotante(v, "m_MaxDistance").unwrap_or(0.0);
    j
}

fn entidad_vacia(id: u64) -> EntityData {
    EntityData {
        canvas_group: None,
        audio_filters: None,
        id,
        active: true,
        name: String::new(),
        tag: "Untagged".to_string(),
        layer: "Default".to_string(),
        is_static: false,
        dont_destroy_on_load: false,
        components: Vec::new(),
        transform: TransformData::default(),
        mesh: None,
        script: None,
        script_data: None,
        scripts: Vec::new(),
        physics: None,
        character: None,
        wheel: None,
        joint: None,
        audio: None,
        particles: None,
        camera: None,
        light: None,
        light_profile: None,
        fog: None,
        ambient: None,
        post: None,
        shadow: None,
        canvas: None,
        rect_transform: None,
        ui_text: None,
        ui_button: None,
        ui_input_field: None,
        ui_toggle: None,
        ui_toggle_group: None,
            ui_slider: None,
            ui_scrollbar: None,
            ui_dropdown: None,
            ui_shadow: None,
            ui_outline: None,
            ui_mask: None, ui_scroll_rect: None,
        ui_image: None,
        ui_raw_image: None,
        layout_group: None,
        layout_element: None,
        content_size_fitter: None,
        aspect_ratio_fitter: None,
        grid_layout_group: None,
        rect_mask2d: None,
        ui_drag: None,
        animator: None,
        portal: None,
        parent: None,
        children: Vec::new(),
        prefab_source: None,
        prefab_hash: None,
        prefab_local_id: None,
        prefab_overrides: None,
    }
}

/// Enlaza `hijo` bajo `padre` (manda el último enlace; sin duplicados).
fn enlazar(entidades: &mut [EntityData], pos: &HashMap<u64, usize>, hijo: u64, padre: u64) {
    if hijo == padre {
        return;
    }
    let (Some(&ih), Some(&ip)) = (pos.get(&hijo), pos.get(&padre)) else {
        return;
    };
    if let Some(anterior) = entidades[ih].parent {
        if anterior == padre {
            return;
        }
        if let Some(&ia) = pos.get(&anterior) {
            entidades[ia].children.retain(|&c| c != hijo);
        }
    }
    entidades[ih].parent = Some(padre);
    if !entidades[ip].children.contains(&hijo) {
        entidades[ip].children.push(hijo);
    }
}

/// Estado mutable de la conversión de las entidades planas.
struct Estado<'c, 'a> {
    ctx: &'c ContextoEscena<'a>,
    avisos: Avisos,
    componente_por_fileid: HashMap<i64, String>,
    entidad_de_transform: HashMap<i64, u64>,
    /// fileID de componente físico (Rigidbody) → entidad dueña.
    entidad_de_componente: HashMap<i64, u64>,
    /// (entidad con joint, fileID del connectedBody) por resolver al
    /// final, cuando todas las entidades existen.
    joints_pendientes: Vec<(u64, i64)>,
    jerarquia: Vec<Jerarquia>,
    submallas: HashMap<String, HashSet<i64>>,
    orden_submallas: Vec<String>,
}

impl<'c, 'a> Estado<'c, 'a> {
    fn new(ctx: &'c ContextoEscena<'a>) -> Self {
        Estado {
            ctx,
            avisos: Avisos::default(),
            componente_por_fileid: HashMap::new(),
            entidad_de_transform: HashMap::new(),
            entidad_de_componente: HashMap::new(),
            joints_pendientes: Vec::new(),
            jerarquia: Vec::new(),
            submallas: HashMap::new(),
            orden_submallas: Vec::new(),
        }
    }

    fn nombre_capa(&mut self, n: i64) -> String {
        match n {
            0 => "Default".to_string(),
            1 => "TransparentFX".to_string(),
            2 => "Ignore Raycast".to_string(),
            4 => "Water".to_string(),
            5 => "UI".to_string(),
            otro => {
                self.avisos
                    .sumar(format!("capa de Unity sin nombre en el motor: Layer {otro}"));
                format!("Layer {otro}")
            }
        }
    }

    /// Convierte un GameObject plano y sus componentes en una entidad.
    fn entidad(&mut self, id: u64, go: &Value, comps: &[&DocumentoUnity]) -> EntityData {
        let mut e = entidad_vacia(id);
        e.name = texto_de(go, "m_Name").unwrap_or_default();
        e.active = campo(go, "m_IsActive").is_none() || booleano(go, "m_IsActive");
        e.tag = texto_de(go, "m_TagString")
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untagged".to_string());
        let capa = entero_de(go, "m_Layer").unwrap_or(0);
        e.layer = self.nombre_capa(capa);
        if entero_de(go, "m_StaticEditorFlags").unwrap_or(0) != 0 {
            e.is_static = true;
            anadir_componente(&mut e, "StaticCollider");
        }

        let mut con_transform = false;
        let mut filtro: Option<&Value> = None;
        let mut renderer: Option<&DocumentoUnity> = None;
        let mut fisica: Vec<(i32, &Value)> = Vec::new();
        let mut fisica_ids: Vec<(i32, i64)> = Vec::new();
        for &c in comps {
            let v = &c.valor;
            match c.clase {
                4 | 224 => {
                    self.entidad_de_transform.insert(c.file_id, id);
                    if con_transform {
                        self.avisos
                            .sumar("GameObject con varios Transform: se usa el primero".to_string());
                    } else {
                        con_transform = true;
                        e.transform = transform_unity(v);
                        if c.clase == 224 {
                            self.aplicar_componente_doc(&mut e, c);
                        }
                        let hijos = campo(v, "m_Children")
                            .and_then(Value::as_sequence)
                            .map(|s| {
                                s.iter()
                                    .filter_map(referencia)
                                    .map(|r| r.file_id)
                                    .filter(|&f| f != 0)
                                    .collect()
                            })
                            .unwrap_or_default();
                        self.jerarquia.push(Jerarquia {
                            entidad: id,
                            transform: c.file_id,
                            padre: id_ref(v, "m_Father"),
                            hijos,
                        });
                    }
                }
                33 => {
                    filtro = campo(v, "m_Mesh");
                    anadir_componente(&mut e, "MeshFilter");
                    self.componente_por_fileid
                        .insert(c.file_id, "MeshFilter".to_string());
                }
                23 | 137 => {
                    if renderer.is_some() {
                        self.avisos
                            .sumar("GameObject con varios renderers: se usa el primero".to_string());
                    } else {
                        renderer = Some(c);
                    }
                }
                20 | 81 | 82 | 95 | 96 | 108 | 120 | 164 | 165 | 168 | 169 | 170 | 198 | 199 | 215 | 218 | 222 | 223 | 225
                | 895512359 | 1773428102 | 1818360608 | 1818360609 | 1818360610 => {
                    self.aplicar_componente_doc(&mut e, c);
                    if let Some(nombre) = nombre_componente(c.clase) {
                        anadir_componente(&mut e, nombre);
                        self.componente_por_fileid.insert(c.file_id, nombre.to_string());
                    }
                }
                114 => {
                    let antes = e.scripts.len();
                    self.aplicar_componente_doc(&mut e, c);
                    if e.scripts.len() > antes {
                        anadir_componente(&mut e, "Script");
                        let clase = e
                            .scripts
                            .last()
                            .map(|d| {
                                d.class_name
                                    .rsplit('.')
                                    .next()
                                    .unwrap_or(&d.class_name)
                                    .to_string()
                            })
                            .unwrap_or_else(|| "Script".to_string());
                        self.componente_por_fileid.insert(c.file_id, clase);
                    }
                }
                54 | 64 | 65 | 135 | 136 | 143 => {
                    fisica.push((c.clase, v));
                    fisica_ids.push((c.clase, c.file_id));
                    self.entidad_de_componente.insert(c.file_id, id);
                }
                146 => {
                    e.wheel = Some(rueda_de(v));
                    anadir_componente(&mut e, "WheelCollider");
                    self.componente_por_fileid
                        .insert(c.file_id, "WheelCollider".to_string());
                    self.entidad_de_componente.insert(c.file_id, id);
                }
                clase if es_joint(clase) => {
                    e.joint = Some(joint_de(clase, v));
                    let nombre = nombre_componente(clase).unwrap_or("Joint");
                    anadir_componente(&mut e, nombre);
                    self.componente_por_fileid
                        .insert(c.file_id, nombre.to_string());
                    self.entidad_de_componente.insert(c.file_id, id);
                    let conectado = id_ref(v, "m_ConnectedBody");
                    if conectado != 0 {
                        self.joints_pendientes.push((id, conectado));
                    }
                }
                _ => {}
            }
        }

        if !con_transform {
            self.avisos.sumar(format!(
                "GameObject sin Transform: {} usa el transform por defecto",
                e.name
            ));
        }
        if let Some(r) = renderer {
            e.mesh = Some(self.malla(r, filtro));
            anadir_componente(&mut e, "MeshRenderer");
            self.componente_por_fileid.insert(r.file_id, "MeshRenderer".to_string());
        }
        if !fisica.is_empty() {
            let ctx = self.ctx;
            let f = fisica_de_entidad(&fisica, &|g: Option<&str>| {
                g.and_then(|g| (ctx.physmat_de_guid)(g))
            });
            for a in f.avisos {
                self.avisos.sumar(a);
            }
            if fisica.iter().any(|(c, _)| *c == 54) {
                anadir_componente(&mut e, "RigidBody");
                for &(_, fid) in fisica_ids.iter().filter(|(c, _)| *c == 54) {
                    self.componente_por_fileid.insert(fid, "RigidBody".to_string());
                }
            }
            if let Some(mut p) = f.physics {
                p.layer = capa.clamp(0, 31) as u8;
                // MeshCollider.m_Mesh: la malla del collider puede no
                // ser la renderizada ni tener MeshRenderer (PhysicsRough
                // de NeoFPS). Sin esto el collider caía a caja 0.5 y el
                // suelo no existía para los casts.
                if let Some((_, v)) = fisica.iter().find(|(c, _)| *c == 64) {
                    let ref_malla = campo(v, "m_Mesh");
                    p.mesh_collider_model = self.modelo_de(ref_malla);
                    p.mesh_collider_object = self.objeto_de(ref_malla);
                }
                if p.has_collider {
                    anadir_componente(&mut e, "Collider");
                    for &(_, fid) in fisica_ids
                        .iter()
                        .filter(|(c, _)| matches!(*c, 64 | 65 | 135 | 136))
                    {
                        self.componente_por_fileid.insert(fid, "Collider".to_string());
                    }
                }
                e.physics = Some(p);
            }
            if f.character.is_some() {
                anadir_componente(&mut e, "CharacterController");
                for &(_, fid) in fisica_ids.iter().filter(|(c, _)| *c == 143) {
                    self.componente_por_fileid.insert(fid, "CharacterController".to_string());
                }
            }
            e.character = f.character;
        }
        e
    }

    /// Aplica los datos de un documento de componente sobre `e` (directos:
    /// Camera, Light, Animator, MonoBehaviour, RectTransform; MeshRenderer
    /// sin MeshFilter; física de un solo documento). No toca `components`:
    /// el nombre lo pone quien llama (`entidad` o la expansión).
    fn aplicar_componente_doc(&mut self, e: &mut EntityData, doc: &DocumentoUnity) {
        let v = &doc.valor;
        match doc.clase {
            20 => {
                let tag = e.tag.clone();
                e.camera = Some(self.camara(v, &tag));
            }
            108 => e.light = Some(self.luz(v)),
            82 => {
                if e.audio.is_some() {
                    self.avisos.sumar(
                        "GameObject con varios AudioSource: se usa el último".to_string(),
                    );
                }
                e.audio = Some(self.audio_source(v));
            }
            198 => {
                if e.particles.is_some() {
                    self.avisos.sumar(
                        "GameObject con varios ParticleSystem: se usa el último".to_string(),
                    );
                }
                e.particles = Some(self.particulas(v));
            }
            199 => {
                // ParticleSystemRenderer: compañero del ParticleSystem;
                // si llega solo, el emisor existe con valores por defecto.
                if e.particles.is_none() {
                    e.particles = Some(ParticleEmitterData::default());
                }
            }
            222 => {
                // CanvasRenderer: marcador de dibujo UI; el gráfico lo
                // aportan Text/Image/etc. Sin dato propio v1 (se pierde
                // m_CullTransparentMesh, declarado).
            }
            223 => e.canvas = Some(self.canvas(v)),
            225 => {
                // CanvasGroup: dato serializado completo (manual Unity
                // class-CanvasGroup). Sin esto el alfa de un Fade a 0
                // o a 1 se perdía y el pintor no podía componer el
                // grupo; el marcador en `components` sigue para que la
                // fachada materialice el componente como en Unity.
                e.canvas_group = Some(CanvasGroupData {
                    alpha: flotante(v, "m_Alpha").unwrap_or(1.0).clamp(0.0, 1.0),
                    interactable: campo(v, "m_Interactable").is_none_or(|_| booleano(v, "m_Interactable")),
                    blocks_raycasts: campo(v, "m_BlocksRaycasts")
                        .is_none_or(|_| booleano(v, "m_BlocksRaycasts")),
                    ignore_parent_groups: booleano(v, "m_IgnoreParentGroups"),
                });
            }
            // Filtros de audio (.151): los valores serializados de
            // Unity viajan en `audio_filters`; sin esto el filtro
            // materializado nacía con los defectos y el valor
            // autorado se perdía (deuda marcada por NVIDIA en .150).
            164 | 165 | 168 | 169 | 170 => {
                let filtros = e.audio_filters.get_or_insert_with(Default::default);
                aplicar_filtro_audio(filtros, doc.clase, v);
            }
            95 => e.animator = Some(self.animator(v)),
            114 => {
                // `monobehaviour` añade "Script"; se deshace si no estaba.
                let habia = e.components.iter().any(|c| c == "Script");
                self.monobehaviour(v, e);
                if !habia {
                    e.components.retain(|c| c != "Script");
                }
            }
            224 => {
                let r = e.rect_transform.get_or_insert_with(Default::default);
                r.anchored_position = vec2(v, "m_AnchoredPosition").unwrap_or(r.anchored_position);
                r.size_delta = vec2(v, "m_SizeDelta").unwrap_or(r.size_delta);
                r.anchor_min = vec2(v, "m_AnchorMin").unwrap_or(r.anchor_min);
                r.anchor_max = vec2(v, "m_AnchorMax").unwrap_or(r.anchor_max);
                r.pivot = vec2(v, "m_Pivot").unwrap_or(r.pivot);
            }
            23 | 137 => e.mesh = Some(self.malla(doc, None)),
            146 => e.wheel = Some(rueda_de(v)),
            clase if es_joint(clase) => {
                e.joint = Some(joint_de(clase, v));
                let conectado = id_ref(v, "m_ConnectedBody");
                if conectado != 0 {
                    self.joints_pendientes.push((e.id, conectado));
                }
            }
            54 | 64 | 65 | 135 | 136 | 143 => {
                let ctx = self.ctx;
                let f = fisica_de_entidad(&[(doc.clase, v)], &|g: Option<&str>| {
                    g.and_then(|g| (ctx.physmat_de_guid)(g))
                });
                for a in f.avisos {
                    self.avisos.sumar(a);
                }
                if let Some(mut p) = f.physics {
                    if let Some(previa) = &e.physics {
                        p.layer = previa.layer;
                    }
                    if doc.clase == 64 {
                        let ref_malla = campo(v, "m_Mesh");
                        p.mesh_collider_model = self.modelo_de(ref_malla);
                        p.mesh_collider_object = self.objeto_de(ref_malla);
                    }
                    e.physics = Some(p);
                }
                if f.character.is_some() {
                    e.character = f.character;
                }
            }
            _ => {}
        }
    }


    fn audio_source(&mut self, v: &Value) -> AudioSourceData {
        let enabled = entero_de(v, "m_Enabled").is_some_and(|x| x != 0);
        let play_on_awake = entero_de(v, "m_PlayOnAwake").is_some_and(|x| x != 0);
        let mute = entero_de(v, "Mute").is_some_and(|x| x != 0);
    
        let mut clip_name = String::new();
        if let Some(clip) = campo(v, "m_audioClip") {
            if let Some(r) = referencia(clip) {
                if r.file_id != 0 {
                    if let Some(guid) = r.guid.as_deref() {
                        if let Some(ruta) = (self.ctx.rutas)(guid) {
                            clip_name = nombre_modelo(&ruta);
                        }
                    }
                }
            }
        }
    
        let mut volume = flotante(v, "m_Volume").map_or(1.0, |x| x.clamp(0.0, 1.0));
        if mute {
            volume = 0.0;
        }
        let pitch = flotante(v, "m_Pitch").map_or(1.0, |x| x.clamp(0.1, 3.0));
    
        AudioSourceData {
            clip_name,
            volume,
            pitch,
            is_playing: enabled && play_on_awake,
            bus: String::from("sfx"),
        }
    }

    fn canvas(&mut self, v: &Value) -> CanvasData {
        let render_mode = match entero_de(v, "m_RenderMode").unwrap_or(0) {
            1 => "ScreenSpaceCamera".to_string(),
            2 => "WorldSpace".to_string(),
            _ => "ScreenSpaceOverlay".to_string(),
        };
    
        let plane_distance = if render_mode == "ScreenSpaceCamera" {
            flotante(v, "m_PlaneDistance").filter(|d| *d > 0.0)
        } else {
            None
        };
    
        let sorting_order = entero_de(v, "m_SortingOrder").unwrap_or(0) as i32;
    
        CanvasData {
            render_mode,
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
            camera: None,
            plane_distance,
            sorting_order,
        }
    }

    fn particulas(&mut self, v: &Value) -> ParticleEmitterData {
        let sane = |x: f32, def: f32, min: f32, max: f32| -> f32 {
            if x.is_finite() { x.clamp(min, max) } else { def }
        };
        let clamp_pair = |p: [f32; 2], def: [f32; 2], min: f32, max: f32| -> [f32; 2] {
            let a = sane(p[0], def[0], min, max);
            let b = sane(p[1], def[1], min, max);
            if a <= b { [a, b] } else { [b, a] }
        };
    
        let init = campo(v, "InitialModule");
    
        let max_particles = init
            .and_then(|i| entero_de(i, "maxNumParticles"))
            .unwrap_or(2000)
            .clamp(1, 1_000_000) as usize;
    
        let rate = match campo(v, "EmissionModule") {
            Some(em) => {
                let enabled = campo(em, "enabled")
                    .map(|_| booleano(em, "enabled"))
                    .unwrap_or(true);
                if !enabled {
                    0.0
                } else {
                    let r = campo(em, "rateOverTime")
                        .and_then(|rt| {
                            flotante(rt, "scalar")
                                .or_else(|| flotante(rt, "minScalar"))
                        })
                        .unwrap_or(700.0);
                    sane(r, 700.0, 0.0, 1_000_000.0)
                }
            }
            None => 700.0,
        };
    
        let lifetime = clamp_pair(
            minmax(init.and_then(|i| campo(i, "startLifetime")), [1.6, 2.8]),
            [1.6, 2.8],
            0.01,
            1000.0,
        );
        let start_speed = clamp_pair(
            minmax(init.and_then(|i| campo(i, "startSpeed")), [1.2, 2.4]),
            [1.2, 2.4],
            0.0,
            1000.0,
        );
        let start_size = clamp_pair(
            minmax(init.and_then(|i| campo(i, "startSize")), [0.35, 0.6]),
            [0.35, 0.6],
            0.0,
            1000.0,
        );
    
        let gravity = match init
            .and_then(|i| campo(i, "gravityModifier"))
            .and_then(|g| flotante(g, "scalar"))
        {
            Some(m) if m.is_finite() => [0.0, sane(9.81 * m, 1.2, -1000.0, 1000.0), 0.0],
            _ => [0.0, 1.2, 0.0],
        };
    
        let shape_module = campo(v, "ShapeModule");
        let (shape, shape_radius, shape_extents, cone_angle) = match shape_module {
            Some(sm) => {
                let enabled = campo(sm, "enabled")
                    .map(|_| booleano(sm, "enabled"))
                    .unwrap_or(true);
                let shape = if !enabled {
                    "point".to_string()
                } else {
                    match entero_de(sm, "type").unwrap_or(2) {
                        2 => "cone".to_string(),
                        3 => "box".to_string(),
                        0 | 1 => "sphere".to_string(),
                        _ => "point".to_string(),
                    }
                };
                let radius = sane(
                    flotante(sm, "radius").unwrap_or(0.45),
                    0.45,
                    0.0,
                    10000.0,
                );
                let angle = sane(
                    flotante(sm, "angle").unwrap_or(18.0),
                    18.0,
                    0.0,
                    180.0,
                );
                let mut ext = campo(sm, "boxThickness").and_then(vec3)
                    .or_else(|| campo(sm, "scale").and_then(vec3))
                    .unwrap_or([0.5, 0.5, 0.5]);
                for e in &mut ext {
                    *e = sane(*e, 0.5, 0.0, 10000.0);
                }
                (shape, radius, ext, angle)
            }
            None => ("cone".to_string(), 0.45, [0.5, 0.5, 0.5], 18.0),
        };
    
        let parse_color = |c: &Value, def: [f32; 4]| -> [f32; 4] {
            let raw = campo(c, "color").and_then(color)
                .or_else(|| campo(c, "minColor").and_then(color))
                .or_else(|| campo(c, "maxColor").and_then(color))
                .or_else(|| {
                    let r = flotante(c, "r");
                    let g = flotante(c, "g");
                    let b = flotante(c, "b");
                    let a = flotante(c, "a");
                    match (r, g, b, a) {
                        (Some(r), Some(g), Some(b), Some(a)) => Some([r, g, b, a]),
                        _ => None,
                    }
                })
                .unwrap_or(def);
            let mut out = raw;
            for i in 0..3 {
                out[i] = sane(out[i], def[i], 0.0, 10.0);
            }
            out[3] = sane(out[3], def[3], 0.0, 1.0);
            out
        };
    
        let color_start = init
            .and_then(|i| campo(i, "startColor"))
            .map(|sc| parse_color(sc, [1.0, 0.55, 0.12, 0.85]))
            .unwrap_or([1.0, 0.55, 0.12, 0.85]);
    
        let color_end = [0.75, 0.08, 0.02, 0.0];
    
        let seed_i = entero_de(v, "randomSeed")
            .or_else(|| init.and_then(|i| entero_de(i, "randomSeed")))
            .unwrap_or(1);
        let seed = if seed_i <= 0 {
            1
        } else {
            seed_i.min(u32::MAX as i64) as u32
        };
    
        let playing = campo(v, "playOnAwake")
            .map(|_| booleano(v, "playOnAwake"))
            .unwrap_or(true);
    
        let local_space = init
            .and_then(|i| entero_de(i, "simulationSpace"))
            .unwrap_or(0)
            == 0;
    
        ParticleEmitterData {
            max_particles,
            rate,
            lifetime,
            start_speed,
            start_size,
            gravity,
            drag: 0.0,
            shape,
            shape_radius,
            shape_extents,
            cone_angle,
            local_space,
            color_start,
            color_end,
            size_end_factor: 0.25,
            rotation_speed: [-1.2, 1.2],
            stretched: false,
            stretch_factor: 0.08,
            seed,
            playing,
        }
    }

    fn malla(&mut self, r: &DocumentoUnity, filtro: Option<&Value>) -> MeshData {
        let rv = &r.valor;
        let ref_malla = if r.clase == 137 {
            self.avisos.sumar(
                "SkinnedMeshRenderer: se importa como malla estática; los huesos van en la fase de animación"
                    .to_string(),
            );
            campo(rv, "m_Mesh")
        } else {
            filtro
        };
        let model = self.modelo_de(ref_malla);
        let object = self.objeto_de(ref_malla);
        let materiales = self.materiales_de(campo(rv, "m_Materials"));
        let material = materiales.first().cloned().unwrap_or_default();
        // Multimaterial Unity: m_Materials[i] pinta el submesh i. Sin
        // guardar la lista, el material único tapaba todos los rangos
        // (el cristal/stencil de la mira holo quedaba marrón opaco y la
        // retícula no pasaba el stencil Equal).
        let materials = if materiales.len() > 1 {
            Some(materiales)
        } else {
            None
        };
        if campo(rv, "m_Enabled").is_some() && !booleano(rv, "m_Enabled") {
            self.avisos
                .sumar("MeshRenderer deshabilitado: la entidad conserva la malla".to_string());
        }
        MeshData {
            model,
            object,
            material,
            materials,
            ..Default::default()
        }
    }

    /// Nombre del sub-objeto (nodo del GLB) al que apunta la referencia
    /// de malla, desde la tabla de sub-objetos del `.meta` del modelo.
    /// Vacío si la referencia no trae GUID o la tabla no lo cubre: el
    /// motor cae entonces al enlace por nombre de entidad.
    fn objeto_de(&mut self, ref_malla: Option<&Value>) -> String {
        let Some((guid, fid)) = ref_malla.and_then(referencia).and_then(|r| {
            let fid = r.file_id;
            r.guid.map(|g| (g, fid))
        }) else {
            return String::new();
        };
        (self.ctx.objeto_de_submalla)(&guid, fid).unwrap_or_default()
    }

    fn modelo_de(&mut self, ref_malla: Option<&Value>) -> String {
        let con_guid = ref_malla.and_then(referencia).and_then(|r| {
            let fid = r.file_id;
            r.guid.map(|g| (g, fid))
        });
        let Some((guid, fid)) = con_guid else {
            self.avisos
                .sumar("malla no resuelta (sin guid): model vacío".to_string());
            return String::new();
        };
        // Meshes builtin de Unity: guid de recursos por defecto
        // (0000000000000000e000000000000000, type 0) + fileID fijo
        // (10202 Cube, 10206 Cylinder, 10207 Sphere, 10208 Capsule,
        // 10209 Plane, 10210 Quad). Sin esto la entidad quedaba sin
        // geometría: la retícula holográfica de NeoFPS es un Quad
        // builtin a 500 m y no se dibujaba nada. Sphere/Capsule/
        // Cylinder del motor ya miden como Unity; Cube/Plane/Quad
        // van a primitivas con el tamaño de Unity.
        if let Some(nombre) = modelo_builtin(&guid, fid) {
            return nombre.to_string();
        }
        if !self.submallas.contains_key(&guid) {
            self.orden_submallas.push(guid.clone());
        }
        self.submallas.entry(guid.clone()).or_default().insert(fid);
        match (self.ctx.rutas)(&guid) {
            Some(ruta) => nombre_modelo(&ruta),
            None => {
                self.avisos
                    .sumar(format!("malla no resuelta (guid {guid}): model vacío"));
                String::new()
            }
        }
    }

    /// Todos los materiales del renderer, en orden de submesh.
    fn materiales_de(&mut self, lista: Option<&Value>) -> Vec<String> {
        let Some(seq) = lista.and_then(Value::as_sequence) else {
            return Vec::new();
        };
        seq.iter().map(|item| self.material_de_ref(item)).collect()
    }

    fn material_de_ref(&mut self, item: &Value) -> String {
        let Some(r) = referencia(item) else {
            return String::new();
        };
        match r.guid {
            Some(g) => match (self.ctx.rutas)(&g) {
                Some(ruta) => {
                    if ruta.ends_with(".material.json") {
                        nombre_material(&ruta)
                    } else {
                        self.avisos.sumar(format!(
                            "material incrustado en el asset (guid {g}): se usa el material del propio asset"
                        ));
                        String::new()
                    }
                }
                None => {
                    self.avisos
                        .sumar(format!("material no resuelto (guid {g}): sin material"));
                    String::new()
                }
            },
            None => {
                if r.file_id != 0 {
                    self.avisos
                        .sumar("material local del archivo no resuelto: sin material".to_string());
                }
                String::new()
            }
        }
    }

    fn camara(&mut self, v: &Value, tag: &str) -> CameraData {
        let d = CameraData::default();
        let fov = flotante(v, "field of view")
            .or_else(|| flotante(v, "m_FieldOfView"))
            .unwrap_or(d.fov);
        let near_clip = flotante(v, "near clip plane")
            .or_else(|| flotante(v, "m_NearClipPlane"))
            .unwrap_or(d.near_clip);
        let far_clip = flotante(v, "far clip plane")
            .or_else(|| flotante(v, "m_FarClipPlane"))
            .unwrap_or(d.far_clip);
        let fov = if booleano(v, "orthographic") {
            self.avisos.sumar(
                "cámara ortográfica importada como perspectiva (fov por defecto)".to_string(),
            );
            60.0
        } else {
            fov
        };
        // ClearFlags/CullingMask/Background/Depth como Unity
        // (Camera BIRP): sin ellos la vista caía a cielo heredado y
        // dibujaba capas que la cámara overlay excluye.
        let clear_flags = entero_de(v, "m_ClearFlags").unwrap_or(1) as i32;
        let background = campo(v, "m_BackGroundColor")
            .and_then(color)
            .unwrap_or([0.19215687, 0.3019608, 0.4745098, 0.0]);
        let culling_mask = campo(v, "m_CullingMask")
            .and_then(|m| entero_de(m, "m_Bits"))
            .map(|b| b as i32)
            .unwrap_or(-1);
        CameraData {
            fov,
            near_clip,
            far_clip,
            is_main: tag == TAG_CAMARA_PRINCIPAL,
            clear_flags,
            background,
            culling_mask,
            depth: flotante(v, "m_Depth").unwrap_or(0.0),
        }
    }

    fn luz(&mut self, v: &Value) -> LightData {
        let base = LightData::default();
        let light_type = match entero_de(v, "m_Type") {
            Some(0) => "Spot",
            Some(1) => "Directional",
            Some(2) => "Point",
            Some(3) => "Area",
            otro => {
                self.avisos.sumar(format!(
                    "tipo de luz desconocido ({}): se importa como Point",
                    otro.map_or_else(|| "ausente".to_string(), |t| t.to_string())
                ));
                "Point"
            }
        }
        .to_string();
        let color_rgb = campo(v, "m_Color")
            .and_then(color)
            .map_or(base.color, |c| [c[0], c[1], c[2]]);
        let (spot_outer_deg, spot_inner_deg) = if light_type == "Spot" {
            let outer = flotante(v, "m_SpotAngle").unwrap_or(base.spot_outer_deg);
            (outer, flotante(v, "m_InnerSpotAngle").unwrap_or(outer * 0.8))
        } else {
            (base.spot_outer_deg, base.spot_inner_deg)
        };
        let cast_shadow = campo(v, "m_Shadows")
            .and_then(|s| entero_de(s, "m_Type"))
            .unwrap_or(0)
            != 0;
        // Unity: luz Baked con contribución horneada
        // (m_BakingOutput.isBaked) no se evalúa en runtime.
        // lightmapBakeType: 1 Mixed, 2 Baked, 4 Realtime (flags).
        let baked = entero_de(v, "m_Lightmapping").is_some_and(|t| t & 2 != 0 && t & 1 == 0)
            || campo(v, "m_BakingOutput").is_some_and(|b| {
                booleano(b, "isBaked")
                    && entero_de(b, "lightmapBakeType").is_some_and(|t| t & 2 != 0 && t & 1 == 0)
            });
        LightData {
            light_type,
            color: color_rgb,
            baked,
            intensity: flotante(v, "m_Intensity").unwrap_or(base.intensity),
            range: flotante(v, "m_Range").unwrap_or(base.range),
            cast_shadow,
            spot_outer_deg,
            spot_inner_deg,
            ..base
        }
    }

    fn animator(&mut self, v: &Value) -> AnimatorData {
        let Some(guid) = guid_ref(v, "m_Controller") else {
            return AnimatorData::default();
        };
        self.avisos.sumar(
            "el controlador de Animator no se convierte en v1; queda la referencia por nombre"
                .to_string(),
        );
        let controller = match (self.ctx.rutas)(&guid) {
            Some(ruta) => nombre_controlador(&ruta),
            None => {
                self.avisos
                    .sumar(format!("controlador de Animator no resuelto (guid {guid})"));
                String::new()
            }
        };
        AnimatorData {
            controller,
            ..Default::default()
        }
    }

    fn monobehaviour(&mut self, v: &Value, e: &mut EntityData) {
        // Volumen de post PPSv2 (PostProcessVolume): se reconoce por
        // su referencia de perfil (`sharedProfile`, o `m_Profile` en
        // variantes), no por el guid del script (DLL de PPS). Solo el
        // volumen GLOBAL activo publica post de escena, como Unity:
        // el local depende de la posición de la cámara y no se
        // aplica (aviso declarado). El perfil ya viene parseado del
        // importador por `post_de_guid`.
        let perfil_guid = guid_ref(v, "sharedProfile").or_else(|| guid_ref(v, "m_Profile"));
        if let Some(guid) = perfil_guid {
            let global = campo(v, "m_IsGlobal").is_none() || booleano(v, "m_IsGlobal");
            let habilitado = campo(v, "m_Enabled").is_none() || booleano(v, "m_Enabled");
            match (self.ctx.post_de_guid)(&guid) {
                Some(post) if global && habilitado => {
                    e.post = Some(post);
                    anadir_componente(e, "Post");
                }
                Some(_) if !global => {
                    self.avisos.sumar(
                        "volumen PPSv2 local (m_IsGlobal=0): no se aplica, solo el global"
                            .to_string(),
                    );
                }
                Some(_) => {
                    self.avisos.sumar(
                        "volumen PPSv2 global deshabilitado: no se aplica".to_string(),
                    );
                }
                None => {
                    self.avisos.sumar(format!(
                        "perfil PPSv2 no resuelto (guid {guid}): el volumen se omite"
                    ));
                }
            }
            return;
        }
        if campo(v, "m_Enabled").is_some() && !booleano(v, "m_Enabled") {
            self.avisos
                .sumar("MonoBehaviour deshabilitado: se importa activo".to_string());
        }
        let Some(guid) = guid_ref(v, "m_Script") else {
            self.avisos
                .sumar("MonoBehaviour sin script referenciado: se omite".to_string());
            return;
        };
        // Scripts integrados de Unity sin .cs en el paquete: su guid
        // es fijo y la fachada tiene la clase (EventSystem de uGUI).
        // Scripts en DLL integrada (guid de la DLL): la clase la
        // distingue el fileID, no el guid. Identificados por campos
        // serializados en YAML real (Image=m_Sprite, CanvasScaler=
        // m_UiScaleMode, GraphicRaycaster=m_IgnoreReversedGraphics,
        // LayoutElement=m_IgnoreLayout, ContentSizeFitter=
        // m_HorizontalFit, TextMeshProUGUI=m_FontData).
        let file_id_script = campo(v, "m_Script")
            .and_then(referencia)
            .map(|r| r.file_id)
            .unwrap_or(11500000);
        let clase_dll = match (guid.as_str(), file_id_script) {
            (_, -765806418) => Some("UnityEngine.UI.Image".to_string()),
            (_, 708705254) => Some("TMPro.TextMeshProUGUI".to_string()),
            (_, 1980459831) => Some("UnityEngine.UI.CanvasScaler".to_string()),
            (_, 1301386320) => Some("UnityEngine.UI.GraphicRaycaster".to_string()),
            (_, 1679637790) => Some("UnityEngine.UI.LayoutElement".to_string()),
            (_, 1741964061) => Some("UnityEngine.UI.ContentSizeFitter".to_string()),
            (_, 1297475563) => Some("UnityEngine.UI.VerticalLayoutGroup".to_string()),
            (_, -619905303) => Some("UnityEngine.EventSystems.EventSystem".to_string()),
            (_, 1077351063) => Some("UnityEngine.EventSystems.StandaloneInputModule".to_string()),
            _ => None,
        };
        let clase_integrada = clase_dll.or_else(|| match guid.as_str() {
            // uGUI / EventSystems: guids fijos de Unity, clases en la fachada.
            "fe87c0e1cc204ed48ad3b37840f39efc" => Some("UnityEngine.UI.Image".to_string()),
            "5f7201a12d95ffc409449d95f23cf332" => Some("UnityEngine.UI.Text".to_string()),
            "4e29b1a8efbd4b44bb3f3716e73f07ff" => Some("UnityEngine.UI.Button".to_string()),
            "1aa08ab6e0800fa44ae55d278d1423e3" => Some("UnityEngine.UI.ScrollRect".to_string()),
            "31a19414c41e5ae4aae2af33fee712f6" => Some("UnityEngine.UI.Mask".to_string()),
            "306cc8c2b49d7114eaa3623786fc2126" => Some("UnityEngine.UI.LayoutElement".to_string()),
            "3245ec927659c4140ac4f8d17403cc18" => Some("UnityEngine.UI.ContentSizeFitter".to_string()),
            "dc42784cf147c0c48a680349fa168899" => Some("UnityEngine.UI.GraphicRaycaster".to_string()),
            "0cd44c1031e13a943bb63640046fad76" => Some("UnityEngine.UI.CanvasScaler".to_string()),
            // Identificados por sus campos serializados en YAML real:
            "76c392e42b5098c458856cdf6ecaaaa1" => Some("UnityEngine.EventSystems.EventSystem".to_string()),
            "d199490a83bb2b844b9695cbf13b01ef" => Some("UnityEngine.UI.InputField".to_string()),
            "1344c3c82d62a2a41a3576d8abb8e3ea" => Some("UnityEngine.UI.RawImage".to_string()),
            "2a4db7a114972834c8e4117be1d82ba3" => Some("UnityEngine.UI.Slider".to_string()),
            "86710e43de46f6f4bac7c8e50813a599" => Some("UnityEngine.UI.AspectRatioFitter".to_string()),
            "4f231c4fb786f3946a6b90b886c48677" => Some("UnityEngine.EventSystems.StandaloneInputModule".to_string()),
            "f5f67c52d1564df4a8936ccd202a3bd8" => Some("TMPro.TextMeshProUGUI".to_string()),
            // TMP de otra version del paquete (Highway): mismo
            // componente, guid distinto de DLL.
            "f4688fdb7df04437aeb418b961361dc5" => Some("TMPro.TextMeshProUGUI".to_string()),
            "59f8146938fff824cb5fd77236b75775" => Some("UnityEngine.UI.VerticalLayoutGroup".to_string()),
            "30649d3a9faa99c48a7b1166b86bf2a0" => Some("UnityEngine.UI.HorizontalLayoutGroup".to_string()),
            _ => None,
        });
        // TMP identificado por campos serializados, no solo por
        // guid/fileID: m_text junto a m_fontAsset es TMP en
        // cualquier version (m_FontData es UI.Text, no TMP).
        let clase_campos = if campo(v, "m_text").is_some()
            && campo(v, "m_fontAsset").is_some()
        {
            Some("TMPro.TextMeshProUGUI".to_string())
        } else {
            None
        };
        let Some(clase) = (self.ctx.clase_de_script)(&guid)
            .or(clase_integrada)
            .or(clase_campos)
        else {
            self.avisos.sumar(format!(
                "script no convertido (guid {guid}): el MonoBehaviour se omite"
            ));
            return;
        };
        // C0b: los campos serializados del script ya tienen hueco
        // (ScriptComponentData.campos) y viajan a la escena convertida.
        // Las referencias a objetos de Unity ({fileID: ...}) viajan como
        // etiqueta `$ref` (convergencia): el runtime las resuelve para
        // campos ScriptableObject y avisa en C# para el resto.
        let mut campos = std::collections::BTreeMap::new();
        if let Some(m) = v.as_mapping() {
            for (k, valor) in m {
                let Some(k) = k.as_str() else { continue };
                if CLAVES_ESTANDAR.contains(&k)
                    || matches!(k, "move_speed" | "jump_velocity" | "auto_demo")
                {
                    continue;
                }
                match valor_json(valor) {
                    Some(j) => {
                        campos.insert(k.to_string(), j);
                    }
                    None => {
                        self.avisos.sumar(format!(
                            "campo serializado no convertible a JSON: {k}"
                        ));
                    }
                }
            }
        }
        let base = ScriptComponentData::default();
        let corto = clase.rsplit('.').next().unwrap_or(&clase).to_string();
        let datos = ScriptComponentData {
            move_speed: flotante(v, "move_speed").unwrap_or(base.move_speed),
            jump_velocity: flotante(v, "jump_velocity").unwrap_or(base.jump_velocity),
            auto_demo: if campo(v, "auto_demo").is_some() {
                booleano(v, "auto_demo")
            } else {
                base.auto_demo
            },
            class_name: clase,
            campos,
        };
        let _ = corto;
        e.add_script(datos);
        anadir_componente(e, "Script");
        // uGUI: derivar también el dato nativo del Canvas (pintor y
        // hit-test) con la ruta del sprite resuelta por guid.
        let ctx = self.ctx;
        glass_core::scene::derivar_ui_desde_scripts(e, &|guid| {
            (ctx.rutas)(guid)
        });
    }
}

/// Núcleo compartido por escenas y prefabs.
fn ejecutar_nucleo(
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    vincular: bool,
    informar_resumen: bool,
) -> Nucleo {
    let mut est = Estado::new(ctx);

    // 1. Índices: componentes por GameObject, stripped por instancia y
    //    clases omitidas (ClassID, nombre de la primera clave, cuenta).
    let mut omitidas: Vec<(i32, String, usize)> = Vec::new();
    let mut componentes: HashMap<i64, Vec<&DocumentoUnity>> = HashMap::new();
    let mut stripped_de: HashMap<i64, Vec<&DocumentoUnity>> = HashMap::new();
    for d in docs {
        if d.stripped {
            stripped_de
                .entry(id_ref(&d.valor, "m_PrefabInstance"))
                .or_default()
                .push(d);
        } else if CLASES_COMPONENTE.contains(&d.clase) {
            componentes
                .entry(id_ref(&d.valor, "m_GameObject"))
                .or_default()
                .push(d);
        } else if d.clase != 1 && d.clase != 1001 && d.clase != 104 {
            match omitidas.iter_mut().find(|o| o.0 == d.clase) {
                Some(o) => o.2 += 1,
                None => omitidas.push((d.clase, d.nombre.clone(), 1)),
            }
        }
    }

    // Pre-escaneo de añadidos de instancias (m_AddedGameObjects y
    // m_AddedComponents) de prefabs convertidos: sus entradas salen de
    // `componentes`; el paso 4 los convierte sobre la expansión.
    let doc_por_fileid: HashMap<i64, &DocumentoUnity> =
        docs.iter().map(|d| (d.file_id, d)).collect();
    let mut added_gos: HashSet<i64> = HashSet::new();
    let mut added_comps: HashSet<i64> = HashSet::new();
    let mut added_comps_por_instancia: HashMap<i64, Vec<i64>> = HashMap::new();
    for d in docs
        .iter()
        .filter(|d| d.clase == 1001 && !d.stripped && d.nombre != "Prefab")
    {
        let convertido = guid_ref(&d.valor, "m_SourcePrefab")
            .is_some_and(|g| prefabs.contains_key(&g));
        if !convertido {
            continue;
        }
        let Some(m) = campo(&d.valor, "m_Modification") else {
            continue;
        };
        added_gos.extend(refs_modificacion(m, "m_AddedGameObjects"));
        added_comps.extend(refs_modificacion(m, "m_AddedComponents"));
        // Formato viejo de Unity: sin m_AddedComponents; el componente
        // añadido a una variante/instancia es un documento cuyo
        // m_GameObject es el GO stripped de esa instancia.
        if let Some(stripped) = stripped_de.get(&d.file_id) {
            let gos_stripped: HashSet<i64> = stripped
                .iter()
                .filter(|g| g.clase == 1)
                .map(|g| g.file_id)
                .collect();
            for lista in componentes.values() {
                for c in lista {
                    if gos_stripped.contains(&id_ref(&c.valor, "m_GameObject"))
                        && added_comps.insert(c.file_id)
                    {
                        added_comps_por_instancia
                            .entry(d.file_id)
                            .or_default()
                            .push(c.file_id);
                    }
                }
            }
        }
    }
    let mut added_componentes: HashMap<i64, Vec<&DocumentoUnity>> = HashMap::new();
    for go in &added_gos {
        if let Some(lista) = componentes.remove(go) {
            added_componentes.insert(*go, lista);
        }
    }
    for lista in componentes.values_mut() {
        lista.retain(|c| !added_comps.contains(&c.file_id));
    }

    // 2. Entidades planas, en orden de documento.
    let mut entidades: Vec<EntityData> = Vec::new();
    let mut pos: HashMap<u64, usize> = HashMap::new();
    let mut por_fileid: HashMap<i64, u64> = HashMap::new();
    let mut gos: HashSet<i64> = HashSet::new();
    let mut siguiente_id: u64 = 1;
    for d in docs
        .iter()
        .filter(|d| d.clase == 1 && !d.stripped && !added_gos.contains(&d.file_id))
    {
        let id = siguiente_id;
        siguiente_id += 1;
        let comps = componentes
            .get(&d.file_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let e = est.entidad(id, &d.valor, comps);
        gos.insert(d.file_id);
        por_fileid.insert(d.file_id, id);
        for c in comps {
            por_fileid.insert(c.file_id, id);
        }
        pos.insert(id, entidades.len());
        entidades.push(e);
    }
    let planas = entidades.len();
    for (go, lista) in &componentes {
        if !gos.contains(go) {
            for _ in lista {
                est.avisos.sumar(
                    "componente sobre un objeto de instancia o sin GameObject: no se aplica en v1"
                        .to_string(),
                );
            }
        }
    }

    // 3. Jerarquía entre entidades planas: primero el orden de
    //    m_Children, después los padres declarados (manda el hijo).
    let padre_declarado: HashMap<i64, i64> = est
        .jerarquia
        .iter()
        .map(|j| (j.transform, j.padre))
        .collect();
    for j in &est.jerarquia {
        for h in &j.hijos {
            let (Some(&hid), Some(&decl)) =
                (est.entidad_de_transform.get(h), padre_declarado.get(h))
            else {
                continue;
            };
            if decl == j.transform || decl == 0 {
                enlazar(&mut entidades, &pos, hid, j.entidad);
            }
        }
    }
    let mut pendientes: Vec<(u64, i64)> = Vec::new();
    for j in est.jerarquia.iter().filter(|j| j.padre != 0) {
        match est.entidad_de_transform.get(&j.padre) {
            Some(&p) => enlazar(&mut entidades, &pos, j.entidad, p),
            None => pendientes.push((j.entidad, j.padre)),
        }
    }

    // 4. Instancias de prefab: expandir todas y registrar anclajes;
    //    los padres se resuelven después (pueden apuntar a stripped de
    //    instancias posteriores).
    let nulo = Value::Null;
    let mut anclajes: HashMap<i64, u64> = HashMap::new();
    let mut raices: Vec<(u64, i64)> = Vec::new();
    let resolver_material = |g: &str| (ctx.rutas)(g).map(|r| nombre_material(&r));
    let resolver_modelo = |g: &str| (ctx.rutas)(g).map(|r| nombre_modelo(&r));
    let mut resumen: Vec<(String, ResumenPrefab)> = Vec::new();
    for d in docs.iter().filter(|d| d.clase == 1001 && !d.stripped) {
        if d.nombre == "Prefab" {
            // Instancia legada (anterior a 2018.3): Unity ya serializó la
            // copia entera como objetos planos (paso 2). No se re-expande;
            // solo se escribe el vínculo con el prefab de origen.
            let v = &d.valor;
            let resuelta = guid_ref(v, "m_ParentPrefab")
                .and_then(|g| prefabs.get(&g).map(|f| (g, f)));
            let Some((guid, fuente)) = resuelta.filter(|_| vincular) else {
                est.avisos
                    .sumar("instancia de prefab legado (anterior a 2018.3): omitida".to_string());
                continue;
            };
            let nombre = &fuente.prefab.name;
            let raiz_fid = id_ref(v, "m_RootGameObject");
            let Some(&raiz) = por_fileid.get(&raiz_fid) else {
                est.avisos.sumar(format!(
                    "instancia legada de {nombre}: raíz no resuelta (m_RootGameObject {raiz_fid}), la copia queda plana sin vínculo"
                ));
                continue;
            };
            let Some(ruta) = (ctx.rutas)(&guid) else {
                est.avisos.sumar(format!(
                    "instancia legada de {nombre}: prefab sin ruta importada (guid {guid}), la copia queda plana sin vínculo"
                ));
                continue;
            };
            let huella = fuente.prefab.huella();
            // Copia: la raíz y cada GameObject plano cuyo m_PrefabInternal
            // apunta a este documento «Prefab».
            let copia: Vec<i64> = std::iter::once(raiz_fid)
                .chain(
                    docs.iter()
                        .filter(|g| {
                            g.clase == 1
                                && !g.stripped
                                && g.file_id != raiz_fid
                                && id_ref(&g.valor, "m_PrefabInternal") == d.file_id
                        })
                        .map(|g| g.file_id),
                )
                .collect();
            let mut vinculadas = 0;
            for fid in copia {
                let Some(i) = por_fileid.get(&fid).and_then(|id| pos.get(id)).copied() else {
                    continue;
                };
                let origen = doc_por_fileid
                    .get(&fid)
                    .map_or(0, |g| id_ref(&g.valor, "m_PrefabParentObject"));
                let local = (origen != 0)
                    .then(|| fuente.entidad_por_fileid.get(&origen).copied())
                    .flatten();
                let e = &mut entidades[i];
                if e.id == raiz {
                    e.prefab_source = Some(ruta.clone());
                    e.prefab_hash = Some(huella.clone());
                }
                e.prefab_local_id = local;
                if local.is_none() {
                    est.avisos.sumar(format!(
                        "instancia de {nombre}: {} sin objeto de origen en el prefab (m_PrefabParentObject {origen}), prefab_local_id vacío",
                        e.name
                    ));
                }
                vinculadas += 1;
            }
            acumular_resumen(&mut resumen, &guid, nombre, vinculadas, 0);
            continue;
        }
        let v = &d.valor;
        let Some(guid) = guid_ref(v, "m_SourcePrefab") else {
            est.avisos
                .sumar("PrefabInstance sin m_SourcePrefab: omitida".to_string());
            continue;
        };
        let Some(fuente) = prefabs.get(&guid) else {
            est.avisos
                .sumar(format!("instancia de prefab no convertido (guid {guid}): omitida"));
            continue;
        };
        let resolver_componente = |f: i64| {
            fuente
                .entidad_por_fileid
                .get(&f)
                .zip(fuente.componente_por_fileid.get(&f))
                .map(|(id, nombre)| (*id, nombre.clone()))
        };
        let resolutores = ResolutoresInstancia {
            material: &resolver_material,
            modelo: &resolver_modelo,
            componente_de_fileid: Some(&resolver_componente),
        };
        let fuente_ruta = vincular
            .then(|| (ctx.rutas)(&guid))
            .flatten()
            .map(|r| fuente_proyecto(&r));
        let modificacion = campo(v, "m_Modification").unwrap_or(&nulo);
        // Añadidos de la instancia: GameObjects nuevos (ids antes de los
        // clones) y componentes nuevos sobre clones o sobre añadidos.
        let mut informe_anadidos: Vec<String> = Vec::new();
        let mut anadidos = AnadidosInstancia::default();
        let mut id_de_anadido: HashMap<i64, u64> = HashMap::new();
        let mut objetos: Vec<(EntityData, i64)> = Vec::new();
        for f in refs_modificacion(modificacion, "m_AddedGameObjects") {
            let Some(go) = doc_por_fileid
                .get(&f)
                .filter(|g| g.clase == 1 && !g.stripped)
            else {
                informe_anadidos.push(format!(
                    "GameObject añadido (fileID {f}) no está en el archivo: omitido"
                ));
                continue;
            };
            let id = siguiente_id;
            siguiente_id += 1;
            let comps: Vec<&DocumentoUnity> = added_componentes
                .get(&f)
                .map(|l| {
                    l.iter()
                        .copied()
                        .filter(|c| !added_comps.contains(&c.file_id))
                        .collect()
                })
                .unwrap_or_default();
            let padre_fid = comps
                .iter()
                .find(|c| matches!(c.clase, 4 | 224))
                .map_or(0, |t| id_ref(&t.valor, "m_Father"));
            objetos.push((est.entidad(id, &go.valor, &comps), padre_fid));
            id_de_anadido.insert(f, id);
            for c in &comps {
                id_de_anadido.insert(c.file_id, id);
            }
        }

        // Id de clon PREVISTO: `expandir_instancia` numera los clones
        // desde `*siguiente_id` (ya avanzado por los añadidos) en el orden
        // raíz + `descendant_entities` del asset, así que la entidad del
        // asset en la posición i (raíz = 0) se clona con `base + i`. Si
        // instancias.rs cambia ese orden, la comprobación tras la
        // expansión lo avisa.
        let base = siguiente_id;
        let posicion: HashMap<u64, u64> = std::iter::once(&fuente.prefab.root_entity)
            .chain(&fuente.prefab.descendant_entities)
            .enumerate()
            .map(|(i, e)| (e.id, i as u64))
            .collect();
        // fileID de escena → (id previsto, fileID de origen en el prefab
        // si es un objeto del prefab). Añadido → su id; stripped de esta
        // instancia → clon previsto; 0 o irresoluble → None.
        let destino = |f: i64| -> Option<(u64, Option<i64>)> {
            if f == 0 {
                return None;
            }
            if let Some(&id) = id_de_anadido.get(&f) {
                return Some((id, None));
            }
            let s = doc_por_fileid.get(&f)?;
            if !s.stripped || id_ref(&s.valor, "m_PrefabInstance") != d.file_id {
                return None;
            }
            let origen = id_ref(&s.valor, "m_CorrespondingSourceObject");
            let asset = fuente.entidad_por_fileid.get(&origen)?;
            posicion.get(asset).map(|&i| (base + i, Some(origen)))
        };
        for (entidad, padre_fid) in objetos {
            let padre = destino(padre_fid).map(|(id, _)| id);
            if padre.is_none() && padre_fid != 0 {
                informe_anadidos.push(format!(
                    "padre del GameObject añadido {} no resuelto (Transform {padre_fid}): queda en la raíz",
                    entidad.name
                ));
            }
            anadidos.objetos.push(GameObjectAnadido { entidad, padre });
        }
        let mut datos_anadidos: Vec<(&DocumentoUnity, u64, Option<i64>)> = Vec::new();
        let mut refs_anadidos = refs_modificacion(modificacion, "m_AddedComponents");
        if let Some(extra) = added_comps_por_instancia.get(&d.file_id) {
            for f in extra {
                if !refs_anadidos.contains(f) {
                    refs_anadidos.push(*f);
                }
            }
        }
        for f in refs_anadidos {
            let Some(&doc) = doc_por_fileid.get(&f) else {
                informe_anadidos.push(format!(
                    "componente añadido (fileID {f}) no está en el archivo: omitido"
                ));
                continue;
            };
            let Some(nombre) = nombre_componente(doc.clase) else {
                informe_anadidos.push(format!(
                    "componente añadido de ClassID {} (fileID {f}) sin conversión: omitido",
                    doc.clase
                ));
                continue;
            };
            let Some((entidad, origen)) = destino(id_ref(&doc.valor, "m_GameObject")) else {
                informe_anadidos.push(format!(
                    "componente añadido {nombre} (fileID {f}): GameObject destino no resuelto, omitido"
                ));
                continue;
            };
            anadidos.componentes.push(ComponenteAnadido {
                entidad,
                nombre: nombre.to_string(),
            });
            datos_anadidos.push((doc, entidad, origen));
        }

        let mut exp = expandir_instancia(
            fuente,
            modificacion,
            &mut siguiente_id,
            &resolutores,
            fuente_ruta.as_deref(),
            &anadidos,
        );
        exp.informe.extend(informe_anadidos);
        // Datos de cada componente añadido sobre su entidad en la
        // expansión (el nombre ya lo puso `expandir_instancia`).
        for (doc, previsto, origen) in datos_anadidos {
            let real = origen
                .and_then(|o| exp.entidad_por_fileid.get(&o).copied())
                .unwrap_or(previsto);
            if real != previsto {
                exp.informe.push(format!(
                    "componente añadido (fileID {}): clon previsto {previsto}, la expansión dio {real}",
                    doc.file_id
                ));
            }
            match exp.entidades.iter_mut().find(|e| e.id == real) {
                Some(e) => est.aplicar_componente_doc(e, doc),
                None => exp.informe.push(format!(
                    "componente añadido (fileID {}): entidad {real} fuera de la expansión, datos sin aplicar",
                    doc.file_id
                )),
            }
        }
        // Unity identifica un objeto de una instancia anidada dentro
        // del asset contenedor con el fileID del objeto en su prefab
        // fuente XOR el fileID de la PrefabInstance (medido en
        // NeoFPS: el RectTransform «Fade» de HUD.prefab, 224178861146475920,
        // dentro de HudAndMenuCanvas con PI 6088336196279364546, es
        // 6296715075057870418; la variante FiringRange_HudAndMenuCanvas
        // lo referencia así en su stripped). Registrar esos fileIDs
        // compuestos en los mapas de este archivo hace que una
        // variante/escena que instancia ESTE prefab resuelva
        // modificaciones, stripped y padres que apuntan a objetos de
        // instancias anidadas, en cadena por niveles (cada nivel XOR
        // su PI). Sin esto, esos destinos caían «no resueltos» y un
        // prefab anidado añadido bajo un descendiente heredado
        // quedaba huérfano («prefab sin GameObject raíz»).
        for (fid_fuente, clon) in &exp.entidad_por_fileid {
            por_fileid.insert(fid_fuente ^ d.file_id, *clon);
        }
        for (fid_fuente, nombre) in &fuente.componente_por_fileid {
            if exp.entidad_por_fileid.contains_key(fid_fuente) {
                est.componente_por_fileid
                    .insert(fid_fuente ^ d.file_id, nombre.clone());
            }
        }
        // Los añadidos de la instancia existen como documentos de
        // ESTE archivo: su fileID plano es el que una variante de
        // este prefab usaría para referenciarlos.
        for (fid, id) in &id_de_anadido {
            por_fileid.insert(*fid, *id);
        }
        let anclas = stripped_de
            .get(&d.file_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for s in anclas {
            let origen = id_ref(&s.valor, "m_CorrespondingSourceObject");
            if let Some(&ent) = exp.entidad_por_fileid.get(&origen) {
                anclajes.insert(s.file_id, ent);
            }
        }
        if let Some(raiz) = exp.entidades.first() {
            raices.push((raiz.id, id_ref(modificacion, "m_TransformParent")));
        }
        est.avisos.sumar(format!(
            "instancia de {}: {} entidades, {} modificaciones aplicadas, expandida {} vínculo vivo",
            fuente.prefab.name,
            exp.entidades.len(),
            exp.aplicadas,
            if fuente_ruta.is_some() { "con" } else { "sin" }
        ));
        acumular_resumen(
            &mut resumen,
            &guid,
            &fuente.prefab.name,
            exp.entidades.len(),
            exp.aplicadas,
        );
        for a in exp.avisos {
            est.avisos.sumar(a);
        }
        for l in exp.informe {
            est.avisos.sumar(format!("instancia de {}: {l}", fuente.prefab.name));
        }
        for e in exp.entidades {
            pos.insert(e.id, entidades.len());
            entidades.push(e);
        }
    }
    for (raiz, padre_fid) in raices.into_iter().filter(|r| r.1 != 0) {
        let padre = est
            .entidad_de_transform
            .get(&padre_fid)
            .or_else(|| anclajes.get(&padre_fid))
            .copied();
        match padre {
            Some(p) => enlazar(&mut entidades, &pos, raiz, p),
            None => est.avisos.sumar(format!(
                "padre de instancia no resuelto (fileID {padre_fid}): la raíz queda sin padre"
            )),
        }
    }
    for (hijo, padre_fid) in pendientes {
        match anclajes.get(&padre_fid) {
            Some(&p) => enlazar(&mut entidades, &pos, hijo, p),
            None => est.avisos.sumar(format!(
                "padre no resuelto (Transform {padre_fid}): la entidad queda sin padre"
            )),
        }
    }

    // Informe por prefab, solo en escenas (no en la conversión de prefabs).
    if informar_resumen {
        for (_, r) in &resumen {
            est.avisos.sumar(format!(
                "Prefab {}: {} instancia(s), {} entidades, {} modificaciones aplicadas",
                r.nombre, r.instancias, r.entidades, r.aplicadas
            ));
        }
    }

    // 5. Avisos de cierre por archivo.
    for guid in &est.orden_submallas {
        let n = est.submallas.get(guid).map_or(0, HashSet::len);
        if n > 1 {
            est.avisos.sumar(format!(
                "el FBX {guid} se referencia por sub-mallas ({n} fileID): el motor usa el modelo entero por archivo"
            ));
        }
    }
    for (clase, nombre, n) in &omitidas {
        let nombre = if nombre.is_empty() { "desconocida" } else { nombre };
        est.avisos
            .sumar(format!("ClassID {clase} ({nombre}): {n} documentos omitidos"));
    }

    // Referencias locales de campos (Transform/GameObject/componente
    // de la escena): se anota la entidad convertida. Los clones ya
    // traen la suya de la expansión (o la marca null); aquí se
    // resuelven las planas y las de añadidos contra el mapa del
    // archivo (GameObjects, componentes y anclajes stripped).
    {
        let resolver = |fid: i64| {
            por_fileid
                .get(&fid)
                .or_else(|| anclajes.get(&fid))
                .copied()
        };
        for e in &mut entidades {
            anotar_refs_entidad(e, &resolver, None, false);
        }
    }

    // connectedBody de joints: fileID del Rigidbody conectado →
    // entidad convertida (plana, anclaje de instancia o componente).
    for (entidad_id, conectado_fid) in std::mem::take(&mut est.joints_pendientes) {
        let destino = est
            .entidad_de_componente
            .get(&conectado_fid)
            .copied()
            .or_else(|| por_fileid.get(&conectado_fid).copied())
            .or_else(|| anclajes.get(&conectado_fid).copied());
        match destino {
            Some(destino) => {
                if let Some(e) = entidades.iter_mut().find(|e| e.id == entidad_id) {
                    if let Some(j) = &mut e.joint {
                        j.connected_entity = Some(destino);
                    }
                }
            }
            None => est.avisos.sumar(format!(
                "joint con connectedBody no resuelto (fileID {conectado_fid}): queda conectado al mundo"
            )),
        }
    }

    // RenderSettings (ClassID 104, ajustes de escena de Unity: ambiente
    // y niebla por escena, docs RenderSettings/AmbientMode): se
    // materializa como entidad portadora «RenderSettings» con el
    // AmbientComponent/FogData del motor. Sin esto la escena caía al
    // ambiente heredado brillante y el entorno se veía lavado/blanco
    // (NeoFPS DemoFacility 2026-12-20: ambiente Unity oscuro 0,1 con
    // intensidad 1,5 frente a cielo heredado 0,82).
    // AmbientMode Unity: 0 Skybox, 1 Trilight, 3 Flat, 4 Custom.
    // Skybox/Custom se aproximan con los colores trilight guardados
    // (el probe del skybox no se convierte todavía); la intensidad
    // m_AmbientIntensity solo multiplica en modo Skybox, como Unity.
    if let Some(d) = docs.iter().find(|d| d.clase == 104) {
        let v = &d.valor;
        let rgb = |clave: &str| -> Option<[f32; 3]> {
            campo(v, clave).and_then(color).map(|c| [c[0], c[1], c[2]])
        };
        let modo = entero_de(v, "m_AmbientMode").unwrap_or(0);
        let (sky, equator, ground) = if modo == 3 {
            let plano = rgb("m_AmbientLight")
                .or_else(|| rgb("m_AmbientSkyColor"))
                .unwrap_or([0.0; 3]);
            (plano, plano, plano)
        } else {
            (
                rgb("m_AmbientSkyColor").unwrap_or([0.0; 3]),
                rgb("m_AmbientEquatorColor").unwrap_or([0.0; 3]),
                rgb("m_AmbientGroundColor").unwrap_or([0.0; 3]),
            )
        };
        let intensity = if modo == 0 || modo == 4 {
            flotante(v, "m_AmbientIntensity").unwrap_or(1.0)
        } else {
            1.0
        };
        // Skybox de la escena (Unity RenderSettings.skybox): el guid
        // de m_SkyboxMaterial resuelve por el plan de importación a
        // la ruta del .material.json y de ahí al nombre del activo,
        // como los materiales de renderer (`material_de`). Sin
        // material (fileID 0) queda None: el clear Skybox cae al
        // background (el skybox por defecto de Unity no se sintetiza
        // todavía, deuda declarada). m_Sun fileID 0 = la direccional
        // principal de la escena, que es la que el motor publica
        // como sol; un m_Sun explícito a otra luz se avisa.
        let skybox_material = campo(v, "m_SkyboxMaterial")
            .and_then(referencia)
            .and_then(|r| match r.guid {
                Some(g) => match (ctx.rutas)(&g) {
                    Some(ruta) if ruta.ends_with(".material.json") => {
                        Some(nombre_material(&ruta))
                    }
                    Some(ruta) => {
                        est.avisos.sumar(format!(
                            "m_SkyboxMaterial (guid {g}) resuelve a {ruta}, no a un material: sin skybox"
                        ));
                        None
                    }
                    None => {
                        est.avisos.sumar(format!(
                            "m_SkyboxMaterial no resuelto (guid {g}): sin skybox"
                        ));
                        None
                    }
                },
                None => {
                    if r.file_id != 0 {
                        est.avisos.sumar(
                            "m_SkyboxMaterial local del archivo no resuelto: sin skybox"
                                .to_string(),
                        );
                    }
                    None
                }
            });
        if campo(v, "m_Sun")
            .and_then(referencia)
            .is_some_and(|r| r.file_id != 0)
        {
            est.avisos.sumar(
                "m_Sun explícito de RenderSettings: el disco del skybox usa la direccional principal de la escena"
                    .to_string(),
            );
        }
        let nuevo_id = entidades.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mut portadora = entidad_vacia(nuevo_id);
        portadora.name = "RenderSettings".to_string();
        portadora.components = vec!["Transform".to_string(), "Ambiente".to_string()];
        portadora.ambient = Some(AmbientComponent {
            sky,
            equator,
            ground,
            intensity,
            skybox_material,
        });
        if booleano(v, "m_Fog") {
            // FogMode Unity: 1 Linear, 2 Exponential, 3 ExpSquared.
            // El motor tiene niebla lineal: la exponencial se aproxima
            // con far = 1/densidad (declarado; a densidades típicas de
            // interior el efecto es despreciable en ambos modelos).
            let fog_mode = entero_de(v, "m_FogMode").unwrap_or(1);
            let (near, far) = if fog_mode == 1 {
                (
                    flotante(v, "m_LinearFogStart").unwrap_or(0.0),
                    flotante(v, "m_LinearFogEnd").unwrap_or(500.0),
                )
            } else {
                let densidad = flotante(v, "m_FogDensity").unwrap_or(0.01).max(1e-6);
                (0.0, (1.0 / densidad).min(10000.0))
            };
            portadora.components.push("Niebla".to_string());
            portadora.fog = Some(FogData {
                color: rgb("m_FogColor").unwrap_or([0.5, 0.5, 0.5]),
                near,
                far,
            });
        }
        entidades.push(portadora);
    }

    Nucleo {
        entidades,
        planas,
        por_fileid,
        componente_por_fileid: est.componente_por_fileid,
        avisos: est.avisos,
        resumen,
    }
}

#[cfg(test)]
fn convertir_escena_interno(
    texto: &str,
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
) -> (Vec<EntityData>, Vec<String>) {
    let (entidades, avisos, _) = convertir_escena_con_resumen(texto, ctx, prefabs);
    (entidades, avisos)
}

/// Como `convertir_escena_interno`, más el resumen por prefab (guid)
/// de las instancias de la escena.
#[cfg(test)]
fn convertir_escena_con_resumen(
    texto: &str,
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
) -> (Vec<EntityData>, Vec<String>, Vec<(String, ResumenPrefab)>) {
    let docs = partir_documentos(texto);
    convertir_escena_con_resumen_docs(&docs, ctx, prefabs, None)
}

/// Resolutor de LightingData: GUID del asset referenciado por el
/// LightmapSettings (clase 157) de la escena -> censo ya parseado.
pub type ResolutorLightingData<'a> =
    &'a dyn Fn(&str) -> Option<crate::lighting_data::CensoLightingData>;

fn convertir_escena_con_resumen_docs(
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    lighting: Option<ResolutorLightingData>,
) -> (Vec<EntityData>, Vec<String>, Vec<(String, ResumenPrefab)>) {
    let mut n = ejecutar_nucleo(docs, ctx, prefabs, true, true);
    if let Some(resolver) = lighting {
        aplicar_lighting_data_escena(docs, ctx, resolver, &mut n);
    }
    let avisos = n.avisos.lineas();
    (n.entidades, avisos, n.resumen)
}

/// Aplica el LightingData de la escena a las entidades convertidas.
///
/// Unity no serializa lightmapIndex/lightmapScaleOffset en el
/// Renderer del YAML: viven en el LightingDataAsset que referencia
/// el LightmapSettings (clase 157, `m_LightingDataAsset`), con la
/// identidad de cada renderer en `m_LightmappedRendererDataIDs`
/// (targetObject = fileID en el prefab fuente, targetPrefab =
/// fileID de la PrefabInstance en la escena; 0 = objeto plano de la
/// escena). El fileID compuesto de un objeto de instancia en la
/// escena es targetObject XOR targetPrefab (el mismo esquema de los
/// stripped, medido en el corpus), y es la clave que el núcleo ya
/// registró en `por_fileid` al expandir. Sin esto, ningún renderer
/// importado traía `mesh.lightmap` y el runtime no publicaba nada.
fn aplicar_lighting_data_escena(
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    resolver: ResolutorLightingData,
    n: &mut Nucleo,
) {
    let Some(guid) = docs
        .iter()
        .find(|d| d.clase == 157)
        .and_then(|d| guid_ref(&d.valor, "m_LightingDataAsset"))
    else {
        return;
    };
    let Some(censo) = resolver(&guid) else {
        n.avisos.sumar(format!(
            "LightingData {guid} referenciado por la escena no está en el paquete: lightmaps sin aplicar"
        ));
        return;
    };
    let (aplicados, sin_resolver, sin_atlas) =
        aplicar_censo_lighting(&censo, &n.por_fileid, &mut n.entidades, ctx.rutas);
    n.avisos.sumar(format!(
        "lightmaps LightingData: {aplicados} renderers aplicados de {} ({} atlas), {sin_resolver} sin entidad, {sin_atlas} sin atlas en el paquete",
        censo.renderers.len(),
        censo.atlas.len()
    ));
}

/// Núcleo del mapeo, separado para test: devuelve
/// (aplicados, sin entidad resuelta, sin atlas resoluble).
/// Índices 65535/65534 (sin lightmap / escala 0 en Unity) se saltan.
fn aplicar_censo_lighting(
    censo: &crate::lighting_data::CensoLightingData,
    por_fileid: &HashMap<i64, u64>,
    entidades: &mut [EntityData],
    rutas: &dyn Fn(&str) -> Option<String>,
) -> (usize, usize, usize) {
    let (mut aplicados, mut sin_resolver, mut sin_atlas) = (0, 0, 0);
    for (renderer, id) in censo.renderers.iter().zip(&censo.ids) {
        if renderer.indice_atlas >= 65534 {
            continue;
        }
        let clave = if id.target_prefab != 0 {
            id.target_object ^ id.target_prefab
        } else {
            id.target_object
        };
        let Some(&entidad) = por_fileid.get(&clave) else {
            sin_resolver += 1;
            continue;
        };
        let Some(atlas) = censo
            .atlas
            .get(renderer.indice_atlas as usize)
            .and_then(|a| a.guid.as_deref())
            .and_then(rutas)
        else {
            sin_atlas += 1;
            continue;
        };
        let Some(e) = entidades.iter_mut().find(|e| e.id == entidad) else {
            sin_resolver += 1;
            continue;
        };
        let mesh = e.mesh.get_or_insert_with(MeshData::default);
        mesh.lightmap = Some(LightmapData {
            atlas,
            index: renderer.indice_atlas as i32,
            st: renderer.st,
        });
        aplicados += 1;
    }
    (aplicados, sin_resolver, sin_atlas)
}

/// Vector 2D de Unity (`{x, y}`), sin conversión de ejes.
fn vec2(v: &Value, clave: &str) -> Option<[f32; 2]> {
    let c = campo(v, clave)?;
    let eje = |k: &str| campo(c, k).and_then(Value::as_f64).map(|x| x as f32);
    Some([eje("x")?, eje("y")?])
}

/// Cabecera de un prefab legado (anterior a 2018.3): documento
/// `!u!1001` «Prefab» con `m_RootGameObject` y `m_IsPrefabParent`.
fn es_cabecera_legada(d: &DocumentoUnity) -> bool {
    d.clase == 1001 && d.nombre == "Prefab" && !d.stripped
}

#[cfg(test)]
fn convertir_prefab_interno(
    guid: &str,
    texto: &str,
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
) -> Result<(PrefabConvertido, Vec<String>), String> {
    let docs = partir_documentos(texto);
    convertir_prefab_interno_docs(guid, &docs, ctx, prefabs)
}

fn convertir_prefab_interno_docs(
    guid: &str,
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
) -> Result<(PrefabConvertido, Vec<String>), String> {
    // La cabecera legada se aparta antes del núcleo: dentro del propio
    // prefab no es una instancia (el aviso de instancia legada queda
    // para las escenas) y solo aporta la raíz señalada.
    let (cabeceras, docs): (Vec<_>, Vec<_>) = docs
        .iter()
        .cloned()
        .partition(es_cabecera_legada);
    let raiz_legada = cabeceras
        .first()
        .map(|c| id_ref(&c.valor, "m_RootGameObject"))
        .filter(|&f| f != 0);
    let mut n = ejecutar_nucleo(&docs, ctx, prefabs, true, false);
// Fase E: si el archivo es una variante de Unity, se guarda COMO
    // variante (base + diff), no aplanada.
    if let Some((guid_base, fuente_base)) = detectar_variante(&docs, ctx, prefabs) {
        if let Some(base) = prefabs.get(&guid_base) {
            if let Some((prefab, diff, mapa_ids)) = derivar_variante(&n, base, &fuente_base) {
                // El snapshot vive en el espacio de ids resuelto (base +
                // añadidas): el mapa fileID debe apuntar a esos ids, no
                // a los de la expansión, o una escena que instancie la
                // variante aplicaría modificaciones a clones equivocados.
                let entidad_por_fileid: HashMap<i64, u64> = n
                    .por_fileid
                    .iter()
                    .filter_map(|(fid, id)| mapa_ids.get(id).map(|nuevo| (*fid, *nuevo)))
                    .collect();
                let mut avisos = n.avisos.lineas();
                avisos.push(format!(
                    "variante de {fuente_base}: {} propiedades, {} añadidas, {} quitadas",
                    diff.propiedades.len(),
                    diff.anadidas.len(),
                    diff.quitadas.len()
                ));
                let convertido = PrefabConvertido {
                    prefab,
                    entidad_por_fileid,
                    componente_por_fileid: n.componente_por_fileid,
                    guid_fuente: guid.to_string(),
                };
                return Ok((convertido, avisos));
            }
        }
    }
    let raices: Vec<usize> = n.entidades[..n.planas]
        .iter()
        .enumerate()
        .filter(|(_, e)| e.parent.is_none())
        .map(|(i, _)| i)
        .collect();
    let senalada = raiz_legada
        .and_then(|f| n.por_fileid.get(&f))
        .and_then(|&id| raices.iter().copied().find(|&i| n.entidades[i].id == id));
    // Sin GameObject propio la raíz puede ser la de una instancia
    // expandida (variante cuya base no se pudo derivar como variante):
    // se aplana con aviso antes que dejar el prefab sin convertir.
    let hay_instancia = docs
        .iter()
        .any(|d| d.clase == 1001 && !d.stripped && d.nombre == "PrefabInstance");
    let expandida = if raices.is_empty() && hay_instancia {
        let todas: Vec<usize> = n
            .entidades
            .iter()
            .enumerate()
            .filter(|(_, e)| e.parent.is_none())
            .map(|(i, _)| i)
            .collect();
        (todas.len() == 1).then(|| todas[0])
    } else {
        None
    };
    if expandida.is_some() {
        n.avisos.sumar(
            "prefab sin GameObject propio: raíz tomada de la instancia expandida (aplanado)"
                .to_string(),
        );
    }
    let Some(iraiz) = senalada.or_else(|| raices.first().copied()).or(expandida) else {
        return Err("prefab sin GameObject raíz".to_string());
    };
    if raices.len() > 1 {
        let criterio = if senalada.is_some() {
            "la señalada por m_RootGameObject"
        } else {
            "la primera"
        };
        n.avisos.sumar(format!(
            "el prefab tiene {} raíces: se usa {criterio}",
            raices.len()
        ));
    }
    let raiz = n.entidades.remove(iraiz);
    let prefab = Prefab {
        format_version: 1,
        name: raiz.name.clone(),
        root_entity: raiz,
        descendant_entities: n.entidades,
        variant_of: None,
        variant_overrides: None,
    };
    Ok((
        PrefabConvertido {
            prefab,
            entidad_por_fileid: n.por_fileid,
            componente_por_fileid: n.componente_por_fileid,
            guid_fuente: guid.to_string(),
        },
        n.avisos.lineas(),
    ))
}

// Construcción del error de conversión de RipperError (variante con
// ruta y motivo).
fn error_conversion(ruta: &str, motivo: &str) -> RipperError {
    RipperError::Conversion {
        ruta: ruta.to_string(),
        motivo: motivo.to_string(),
    }
}

fn volcar_informe(
    informe: &mut InformeImportacion,
    guid: &str,
    ruta: &str,
    detalle: &str,
    avisos: &[String],
) {
    let estado = if avisos.is_empty() {
        EstadoInforme::Convertido
    } else {
        EstadoInforme::ConvertidoConAvisos
    };
    informe.anadir(guid, Some(ruta), estado, detalle);
    for a in avisos {
        informe.anadir(guid, Some(ruta), EstadoInforme::ConvertidoConAvisos, a.as_str());
    }
}

/// Convierte un `.prefab` de Unity en un `glass_core::Prefab`.
/// Los prefabs anidados deben estar ya en `prefabs` (por guid).
pub fn convertir_prefab(
    guid: &str,
    ruta: &str,
    texto: &str,
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    informe: &mut InformeImportacion,
) -> Result<PrefabConvertido, RipperError> {
    let docs = partir_documentos(texto);
    convertir_prefab_docs(guid, ruta, &docs, ctx, prefabs, informe)
}

/// Como `convertir_prefab`, con documentos ya parseados (YAML o binario).
/// En error NO anota línea en el informe: la anota quien llama (antes se
/// duplicaba entre conversor e importador).
pub fn convertir_prefab_docs(
    guid: &str,
    ruta: &str,
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    informe: &mut InformeImportacion,
) -> Result<PrefabConvertido, RipperError> {
    match convertir_prefab_interno_docs(guid, docs, ctx, prefabs) {
        Ok((convertido, avisos)) => {
            let detalle = format!(
                "prefab: {} entidades, raíz {}",
                1 + convertido.prefab.descendant_entities.len(),
                convertido.prefab.name
            );
            volcar_informe(informe, guid, ruta, &detalle, &avisos);
            Ok(convertido)
        }
        Err(motivo) => Err(error_conversion(ruta, &motivo)),
    }
}

/// Convierte un `.unity` en la lista de entidades de la escena del motor
/// (raíces e instancias expandidas en la misma lista).
pub fn convertir_escena(
    guid: &str,
    ruta: &str,
    texto: &str,
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    informe: &mut InformeImportacion,
) -> Result<Vec<EntityData>, RipperError> {
    let docs = partir_documentos(texto);
    convertir_escena_docs(guid, ruta, &docs, ctx, prefabs, None, informe)
}

/// Como `convertir_escena`, con documentos ya parseados (YAML o binario).
/// Una escena con GameObjects/PrefabInstance que convierte a 0 entidades
/// es NO CONVERTIDO (nunca convertido vacío en silencio); una escena sin
/// GameObjects convierte con aviso explícito. En error anota la línea.
pub fn convertir_escena_docs(
    guid: &str,
    ruta: &str,
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
    lighting: Option<ResolutorLightingData>,
    informe: &mut InformeImportacion,
) -> Result<Vec<EntityData>, RipperError> {
    let (entidades, mut avisos, resumen) =
        convertir_escena_con_resumen_docs(docs, ctx, prefabs, lighting);
    // La portadora RenderSettings no cuenta como entidad de escena
    // para el aviso de escena vacía.
    if entidades.iter().all(|e| e.name == "RenderSettings") {
        let hay_go = docs.iter().any(|d| {
            (d.clase == 1 && !d.stripped) || (d.clase == 1001 && d.nombre == "PrefabInstance")
        });
        if hay_go {
            let motivo = "escena con GameObjects o PrefabInstance pero 0 entidades convertidas";
            informe.anadir(guid, Some(ruta), EstadoInforme::NoConvertido, motivo);
            return Err(error_conversion(ruta, motivo));
        }
        avisos.push("escena sin GameObjects: 0 entidades".to_string());
    }
    let detalle = format!("escena: {} entidades", entidades.len());
    volcar_informe(informe, guid, ruta, &detalle, &avisos);
    for (guid_prefab, r) in &resumen {
        informe.acumular_prefab(
            guid,
            guid_prefab,
            &r.nombre,
            r.instancias,
            r.entidades,
            r.aplicadas,
        );
    }
    Ok(entidades)
}


#[cfg(test)]
mod tests_escena_vacia {
    use super::*;

    fn ctx_vacio<'a>(
        rutas: &'a dyn Fn(&str) -> Option<String>,
        clase: &'a dyn Fn(&str) -> Option<String>,
        physmat: &'a dyn Fn(&str) -> Option<String>,
        objeto: &'a dyn Fn(&str, i64) -> Option<String>,
    ) -> ContextoEscena<'a> {
        ContextoEscena {
            rutas,
            clase_de_script: clase,
            physmat_de_guid: physmat,
            objeto_de_submalla: objeto,
            post_de_guid: &sin_post,
        }
    }

    #[test]
    fn meshes_builtin_unity_mapean_a_primitivas() {
        let g = "0000000000000000e000000000000000";
        assert_eq!(modelo_builtin(g, 10210), Some("quad"));
        assert_eq!(modelo_builtin(g, 10202), Some("unity_cube"));
        assert_eq!(modelo_builtin(g, 10209), Some("unity_plane"));
        assert_eq!(modelo_builtin(g, 10207), Some("sphere"));
        assert_eq!(modelo_builtin(g, 99999), None);
        assert_eq!(modelo_builtin("0123456789abcdef0123456789abcdef", 10210), None);
    }

    #[test]
    fn escena_solo_settings_convierte_con_aviso() {
        let rutas = |_: &str| -> Option<String> { None };
        let clase = |_: &str| -> Option<String> { None };
        let physmat = |_: &str| -> Option<String> { None };
        let objeto = |_: &str, _: i64| -> Option<String> { None };
        let ctx = ctx_vacio(&rutas, &clase, &physmat, &objeto);
        let mut informe = InformeImportacion::nuevo();
        let entidades = convertir_escena(
            "guid-escena",
            "Assets/Escena.unity",
            "%YAML 1.1\n--- !u!104 &1\nRenderSettings:\n  m_ObjectHideFlags: 0\n",
            &ctx,
            &HashMap::new(),
            &mut informe,
        )
        .expect("escena solo-settings convierte con aviso");
        assert_eq!(entidades.len(), 1);
        assert_eq!(entidades[0].name, "RenderSettings");
        assert!(informe.lineas.iter().any(|l| {
            l.guid == "guid-escena"
                && matches!(l.estado, EstadoInforme::ConvertidoConAvisos)
                && l.detalle.contains("escena sin GameObjects: 0 entidades")
        }));
        assert!(!informe
            .lineas
            .iter()
            .any(|l| matches!(l.estado, EstadoInforme::Convertido)));
    }

    #[test]
    fn prefab_con_error_no_anota_linea() {
        let rutas = |_: &str| -> Option<String> { None };
        let clase = |_: &str| -> Option<String> { None };
        let physmat = |_: &str| -> Option<String> { None };
        let objeto = |_: &str, _: i64| -> Option<String> { None };
        let ctx = ctx_vacio(&rutas, &clase, &physmat, &objeto);
        let mut informe = InformeImportacion::nuevo();
        let resultado = convertir_prefab(
            "guid-prefab",
            "Assets/P.prefab",
            "%YAML 1.1\n--- !u!104 &1\nRenderSettings:\n  m_ObjectHideFlags: 0\n",
            &ctx,
            &HashMap::new(),
            &mut informe,
        );
        assert!(resultado.is_err());
        assert!(informe.lineas.is_empty());
    }
}

#[cfg(test)]
mod tests_prefab_legado {
    use super::*;

    const GUID_MODELO: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
    const GUID_MATERIAL: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

    /// Prefab legado mínimo: la cabecera señala «RaizLegada», pero antes
    /// aparece «Suelto», otra entidad sin padre. «Hijo» lleva malla y
    /// material.
    const PREFAB_LEGADO: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1001 &100100000
Prefab:
  m_ObjectHideFlags: 1
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications: []
    m_RemovedComponents: []
  m_ParentPrefab: {fileID: 0}
  m_RootGameObject: {fileID: 1000011}
  m_IsPrefabParent: 1
--- !u!1 &1000010
GameObject:
  m_ObjectHideFlags: 0
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  serializedVersion: 5
  m_Component:
  - component: {fileID: 4000010}
  m_Layer: 0
  m_Name: Suelto
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4000010
Transform:
  m_ObjectHideFlags: 1
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  m_GameObject: {fileID: 1000010}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
  m_RootOrder: 0
--- !u!1 &1000011
GameObject:
  m_ObjectHideFlags: 0
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  serializedVersion: 5
  m_Component:
  - component: {fileID: 4000011}
  m_Layer: 0
  m_Name: RaizLegada
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4000011
Transform:
  m_ObjectHideFlags: 1
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  m_GameObject: {fileID: 1000011}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 4000012}
  m_Father: {fileID: 0}
  m_RootOrder: 1
--- !u!1 &1000012
GameObject:
  m_ObjectHideFlags: 0
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  serializedVersion: 5
  m_Component:
  - component: {fileID: 4000012}
  - component: {fileID: 33000012}
  - component: {fileID: 23000012}
  m_Layer: 0
  m_Name: Hijo
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4000012
Transform:
  m_ObjectHideFlags: 1
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  m_GameObject: {fileID: 1000012}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 4000011}
  m_RootOrder: 0
--- !u!33 &33000012
MeshFilter:
  m_ObjectHideFlags: 1
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  m_GameObject: {fileID: 1000012}
  m_Mesh: {fileID: 4300000, guid: a1b2c3d4e5f60718293a4b5c6d7e8f90, type: 3}
--- !u!23 &23000012
MeshRenderer:
  m_ObjectHideFlags: 1
  m_PrefabParentObject: {fileID: 0}
  m_PrefabInternal: {fileID: 100100000}
  m_GameObject: {fileID: 1000012}
  m_Enabled: 1
  m_CastShadows: 1
  m_ReceiveShadows: 1
  m_Materials:
  - {fileID: 2100000, guid: 0f1e2d3c4b5a69788796a5b4c3d2e1f0, type: 2}
"#;

    fn convertir(texto: &str) -> Result<(PrefabConvertido, Vec<String>), String> {
        let rutas = |g: &str| match g {
            GUID_MODELO => Some("Assets/Models/ModeloPlano.glb".to_string()),
            GUID_MATERIAL => Some("Assets/Materiales/MatOscuro.material.json".to_string()),
            _ => None,
        };
        let sin_script = |_: &str| -> Option<String> { None };
        let sin_physmat = |_: &str| -> Option<String> { None };
        let submalla = |_: &str, _: i64| Some("NodoPlano".to_string());
        let ctx = ContextoEscena {
            rutas: &rutas,
            clase_de_script: &sin_script,
            physmat_de_guid: &sin_physmat,
            objeto_de_submalla: &submalla,
            post_de_guid: &sin_post,
        };
        convertir_prefab_interno("guid-prefab-legado", texto, &ctx, &HashMap::new())
    }

    #[test]
    fn mesh_collider_sin_renderer_conserva_su_malla() {
        // PhysicsRough de NeoFPS: MeshCollider con m_Mesh propio y sin
        // MeshFilter/MeshRenderer. La referencia debe viajar en la
        // física; si se pierde, el suelo cae a caja 0.5 y no hay grounding.
        let texto = r#"
--- !u!1 &1000001
GameObject:
  m_Component:
  - component: {fileID: 4000001}
  - component: {fileID: 6400001}
  m_Layer: 9
  m_Name: PhysicsRough
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4000001
Transform:
  m_GameObject: {fileID: 1000001}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!64 &6400001
MeshCollider:
  m_GameObject: {fileID: 1000001}
  m_Material: {fileID: 0}
  m_IsTrigger: 0
  m_Convex: 0
  m_Mesh: {fileID: 4300000, guid: a1b2c3d4e5f60718293a4b5c6d7e8f90, type: 3}
"#;
        let (conv, _avisos) = convertir(texto).expect("convierte");
        let fisica = conv
            .prefab
            .root_entity
            .physics
            .as_ref()
            .expect("física presente");
        assert_eq!(fisica.mesh_collider_model, "ModeloPlano");
        assert_eq!(fisica.mesh_collider_object, "NodoPlano");
        assert!(conv.prefab.root_entity.mesh.is_none());
    }

    #[test]
    fn legado_usa_la_raiz_de_la_cabecera() {
        let (conv, avisos) = convertir(PREFAB_LEGADO).expect("el prefab legado debe convertirse");
        let prefab = &conv.prefab;
        assert_eq!(prefab.name, "RaizLegada");
        assert_eq!(prefab.root_entity.name, "RaizLegada");
        assert_eq!(
            conv.entidad_por_fileid.get(&1000011),
            Some(&prefab.root_entity.id)
        );
        let hijo = prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Hijo")
            .expect("falta la entidad Hijo");
        assert_eq!(hijo.parent, Some(prefab.root_entity.id));
        let detalle = format!("{hijo:?}");
        assert!(detalle.contains("ModeloPlano"), "Hijo sin malla: {detalle}");
        assert!(detalle.contains("MatOscuro"), "Hijo sin material: {detalle}");
        assert!(
            !avisos.iter().any(|a| a.contains("prefab legado")),
            "aviso de instancia legada en el propio prefab: {avisos:?}"
        );
        assert!(
            avisos.iter().any(|a| a.contains("2 raíces: se usa la señalada")),
            "{avisos:?}"
        );
    }

    #[test]
    fn material_incrustado_en_el_modelo_queda_vacio() {
        // El GUID del «material» resuelve a la ruta de un modelo
        // (.glb): es un material incrustado en el FBX, no un material
        // autónomo. La malla queda sin nombre de material (el motor
        // usa el del propio modelo) y el informe lo anota.
        let rutas = |g: &str| match g {
            GUID_MODELO => Some("Assets/Models/ModeloPlano.glb".to_string()),
            GUID_MATERIAL => Some("Assets/Models/ModeloPlano.glb".to_string()),
            _ => None,
        };
        let sin_script = |_: &str| -> Option<String> { None };
        let sin_physmat = |_: &str| -> Option<String> { None };
        let submalla = |_: &str, _: i64| Some("NodoPlano".to_string());
        let ctx = ContextoEscena {
            rutas: &rutas,
            clase_de_script: &sin_script,
            physmat_de_guid: &sin_physmat,
            objeto_de_submalla: &submalla,
            post_de_guid: &sin_post,
        };
        let (conv, avisos) =
            convertir_prefab_interno("guid-prefab-legado", PREFAB_LEGADO, &ctx, &HashMap::new())
                .expect("el prefab legado debe convertirse");
        let hijo = conv
            .prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Hijo")
            .expect("falta la entidad Hijo");
        let mesh = hijo.mesh.as_ref().expect("Hijo debe llevar malla");
        assert_eq!(
            mesh.material, "",
            "el material incrustado no debe nombrar el .glb"
        );
        assert!(
            avisos
                .iter()
                .any(|a| a.contains("material incrustado en el asset")),
            "falta el aviso de material incrustado: {avisos:?}"
        );
    }

    #[test]
    fn legado_sin_raiz_resoluble_usa_la_primera() {
        let texto = PREFAB_LEGADO.replace(
            "m_RootGameObject: {fileID: 1000011}",
            "m_RootGameObject: {fileID: 999}",
        );
        let (conv, avisos) = convertir(&texto).expect("el prefab legado debe convertirse");
        assert_eq!(conv.prefab.root_entity.name, "Suelto");
        assert!(
            avisos.iter().any(|a| a.contains("2 raíces: se usa la primera")),
            "{avisos:?}"
        );
        assert!(!avisos.iter().any(|a| a.contains("prefab legado")), "{avisos:?}");
    }
}

/// Si los documentos forman una variante de Unity, devuelve el guid de
/// la base y la fuente que el núcleo escribirá en la raíz expandida.
/// Unity serializa la variante como la PrefabInstance de la base con
/// `m_TransformParent: {fileID: 0}` (sin padre: es la raíz del archivo,
/// docs.unity.com «YAML serialization of prefabs»), los objetos
/// heredados como stripped y los añadidos como documentos propios; un
/// prefab anidado añadido a la variante es otra PrefabInstance cuyo
/// `m_TransformParent` cuelga de un Transform stripped (p. ej. las
/// ópticas ScopeSniperRedDot de NeoFPS: variante de la mira con el
/// punto rojo anidado y un componente añadido a la raíz, sin ningún
/// GameObject plano). Por eso la raíz es la única instancia sin padre
/// y las demás deben colgar de algo; con una sola instancia se acepta
/// también sin esa marca (formato de variantes ya convertido antes).
/// Ningún GameObject propio salvo los añadidos por alguna instancia.
fn detectar_variante(
    docs: &[DocumentoUnity],
    ctx: &ContextoEscena,
    prefabs: &HashMap<String, PrefabConvertido>,
) -> Option<(String, String)> {
    let instancias: Vec<&DocumentoUnity> = docs
        .iter()
        .filter(|d| d.clase == 1001 && !d.stripped && d.nombre == "PrefabInstance")
        .collect();
    if instancias.is_empty() {
        return None;
    }
    let sin_padre = |d: &DocumentoUnity| {
        campo(&d.valor, "m_Modification")
            .is_some_and(|m| id_ref(m, "m_TransformParent") == 0)
    };
    let raices: Vec<&DocumentoUnity> =
        instancias.iter().copied().filter(|d| sin_padre(d)).collect();
    let instancia = match (instancias.len(), raices.len()) {
        (1, _) => instancias[0],
        (_, 1) => raices[0],
        _ => return None,
    };
    let guid_base = guid_ref(&instancia.valor, "m_SourcePrefab")?;
    if !prefabs.contains_key(&guid_base) {
        return None;
    }
    let anadidos: std::collections::HashSet<i64> = instancias
        .iter()
        .filter_map(|d| campo(&d.valor, "m_Modification"))
        .flat_map(|m| refs_modificacion(m, "m_AddedGameObjects"))
        .collect();
    let propios = docs
        .iter()
        .filter(|d| d.clase == 1 && !d.stripped)
        .all(|d| anadidos.contains(&d.file_id));
    if !propios {
        return None;
    }
    let ruta = (ctx.rutas)(guid_base.as_str())?;
    let fuente = fuente_proyecto(&ruta);
    Some((guid_base, fuente))
}

/// Construye el `Prefab` de una variante a partir de la expansión del
/// núcleo: el snapshot es la expansión materializada (sin el vínculo de
/// la raíz, que lo expresa `variant_of`) y el diff sale de comparar la
/// expansión, remapeada a los ids locales de la base, contra la base.
/// `None` si la expansión no trae la raíz vinculada esperada o el diff
/// no se puede derivar (el llamante sigue entonces el camino normal).
fn derivar_variante(
    n: &Nucleo,
    base: &PrefabConvertido,
    fuente_base: &str,
) -> Option<(
    Prefab,
    glass_core::prefab::PrefabOverrides,
    HashMap<u64, u64>,
)> {
    // Criterio fuerte: la raíz expandida es la entidad vinculada a la base
    // cuyo id local es la raíz de la base.
    let id_raiz_base = base.prefab.root_entity.id;
    let raiz_exp = n.entidades.iter().find(|e| {
        e.prefab_source.as_deref() == Some(fuente_base)
            && e.prefab_local_id == Some(id_raiz_base)
    })?;
    // Una variante tiene una sola raíz expandida; si otra instancia
    // añadida quedó huérfana (su padre no resolvió), no es la variante
    // que el diff puede expresar y se sigue el camino normal. Pero una
    // raíz extra vinculada a la base es un descendiente heredado cuyo
    // padre ya no resolvía EN LA BASE (p. ej. Firearm_Prototype_
    // Swappable: «Proxies» de la base cuelga de un Transform stripped
    // de una instancia de modelo FBX omitida, y la base convierte con
    // 2 raíces): la variante hereda esa topología, como en Unity, y
    // el diff lo identifica por su id local en la base.
    let ids_base: std::collections::HashSet<u64> = std::iter::once(id_raiz_base)
        .chain(base.prefab.descendant_entities.iter().map(|e| e.id))
        .collect();
    let huerfana_anadida = n.entidades.iter().any(|e| {
        e.parent.is_none()
            && e.id != raiz_exp.id
            // Los descendientes expandidos no llevan prefab_source
            // (solo la raíz de la instancia); su vínculo es el id local.
            && !(e
                .prefab_source
                .as_deref()
                .is_none_or(|f| f == fuente_base)
                && e.prefab_local_id
                    .is_some_and(|l| l != id_raiz_base && ids_base.contains(&l)))
    });
    if huerfana_anadida {
        return None;
    }
    // Remapeo: id de la expansión -> id para el diff. Los vinculados a
    // la base usan su id local en la base; los añadidos reciben ids por
    // encima del máximo de la base, en orden de aparición. Añadido es
    // todo subárbol que no viene de la base: GameObjects propios (sin
    // id local) y prefabs anidados añadidos a la variante, cuya raíz
    // trae vínculo a OTRO prefab y cuyos ids locales son de ese otro
    // asset (colisionarían con los de la base si se reusaran).
    let max_base = id_raiz_base.max(
        base.prefab
            .descendant_entities
            .iter()
            .map(|e| e.id)
            .max()
            .unwrap_or(0),
    );
    let por_id: HashMap<u64, &EntityData> =
        n.entidades.iter().map(|e| (e.id, e)).collect();
    let es_anadida = |e: &EntityData| {
        let mut actual = e;
        loop {
            if actual.prefab_local_id.is_none() {
                return true;
            }
            if actual
                .prefab_source
                .as_deref()
                .is_some_and(|f| f != fuente_base)
            {
                return true;
            }
            match actual.parent.and_then(|p| por_id.get(&p)) {
                Some(padre) => actual = padre,
                None => return false,
            }
        }
    };
    let mut mapa: HashMap<u64, u64> = HashMap::new();
    let mut siguiente = max_base + 1;
    for e in &n.entidades {
        let nuevo = match e.prefab_local_id {
            Some(l) if !es_anadida(e) => l,
            _ => {
                let v = siguiente;
                siguiente += 1;
                v
            }
        };
        mapa.insert(e.id, nuevo);
    }
    let remapear = |e: &EntityData| -> EntityData {
        let mut c = e.clone();
        c.id = mapa[&e.id];
        c.parent = e.parent.and_then(|p| mapa.get(&p).copied());
        c.children = e.children.iter().filter_map(|h| mapa.get(h).copied()).collect();
        // El vínculo a la BASE lo expresa variant_of (solo la raíz lo
        // trae); el de una instancia anidada se conserva: sigue siendo
        // instancia dentro de la variante, como en Unity.
        if c.prefab_source.as_deref() == Some(fuente_base) {
            c.prefab_source = None;
            c.prefab_hash = None;
        }
        c.prefab_local_id = None;
        c.prefab_overrides = None;
        c
    };
    let mut raiz_diff = remapear(raiz_exp);
    raiz_diff.parent = None;
    let editado = glass_core::Prefab {
        format_version: 1,
        name: raiz_diff.name.clone(),
        root_entity: raiz_diff,
        descendant_entities: n
            .entidades
            .iter()
            .filter(|e| e.id != raiz_exp.id)
            .map(remapear)
            .collect(),
        variant_of: None,
        variant_overrides: None,
    };
    let diff = glass_core::Prefab::calcular_diff_entre(&base.prefab, &editado)?;
    // Snapshot: la materialización en el espacio de ids RESUELTO (los
    // de `editado`: id local en la base para los heredados, >max_base
    // para las añadidas), no en el de la expansión. Antes el snapshot
    // llevaba ids de expansión y la resolución en runtime (base+diff)
    // vivía en otro espacio: la huella guardada en las instancias de
    // escena nunca era la del asset resuelto y el diff de instancia
    // emparejaba por local_id entidades equivocadas (4.805 overrides
    // huérfanos por carga en el HUD variante de la prueba .127).
    let prefab = glass_core::Prefab {
        format_version: 1,
        name: editado.name.clone(),
        root_entity: editado.root_entity.clone(),
        descendant_entities: editado.descendant_entities.clone(),
        variant_of: Some(fuente_base.to_string()),
        variant_overrides: Some(diff.clone()),
    };
    Some((prefab, diff, mapa))
}

#[cfg(test)]
mod tests {
    use super::*;

/// Variante de la Casa: mueve la Puerta a x=7 y añade «Extra» bajo la raíz.
    const VARIANTE: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &700
GameObject:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  serializedVersion: 6
  m_Component:
  - component: {fileID: 701}
  m_Layer: 0
  m_Name: Extra
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &701
Transform:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_GameObject: {fileID: 700}
  serializedVersion: 2
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 2, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 5001}
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    serializedVersion: 3
    m_TransformParent: {fileID: 0}
    m_Modifications:
    - target: {fileID: 401, guid: 11112222333344445555666677778888, type: 3}
      propertyPath: m_LocalPosition.x
      value: 7
      objectReference: {fileID: 0}
    m_RemovedComponents: []
    m_RemovedGameObjects: []
    m_AddedGameObjects:
    - targetCorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
      insertIndex: -1
      addedObject: {fileID: 700}
    m_AddedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
--- !u!4 &5001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
";

    /// Un GameObject propio (no añadido) que contiene una instancia de la Casa.
    const PROPIO_E_INSTANCIA: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &800
GameObject:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  serializedVersion: 6
  m_Component:
  - component: {fileID: 801}
  m_Layer: 0
  m_Name: Propio
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &801
Transform:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_GameObject: {fileID: 800}
  serializedVersion: 2
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 5001}
  m_Father: {fileID: 0}
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    serializedVersion: 3
    m_TransformParent: {fileID: 801}
    m_Modifications: []
    m_RemovedComponents: []
    m_RemovedGameObjects: []
    m_AddedGameObjects: []
    m_AddedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
--- !u!4 &5001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
";

    fn como_f64s(v: &serde_json::Value) -> Vec<f64> {
        v.as_array()
            .expect("se esperaba un array")
            .iter()
            .map(|x| x.as_f64().expect("se esperaba un número"))
            .collect()
    }

    #[test]
    fn variante_se_convierte_como_variante() {
        let (convertido, avisos) = convertir_prefab_interno(
            "guid-variante",
            VARIANTE,
            &ctx_con_prefab(),
            &prefabs_casa(),
        )
        .expect("la variante se convierte");
        let prefab = &convertido.prefab;
        assert_eq!(prefab.variant_of.as_deref(), Some("Assets/Prefabs/Casa.prefab"));
        let diff = prefab.variant_overrides.as_ref().expect("la variante trae su diff");
        assert_eq!(diff.propiedades.len(), 1);
        let p = &diff.propiedades[0];
        assert_eq!(p.local_id, 2);
        assert_eq!(p.path, "transform.position");
        // En espacio del motor (la conversión voltea la Z de Unity):
        // la Puerta de la base está en [0, 0, -1] y la variante la mueve en X.
        assert_eq!(como_f64s(&p.valor), vec![7.0, 0.0, -1.0]);
        assert_eq!(diff.anadidas.len(), 1);
        let a = &diff.anadidas[0];
        let sub = a.subarbol.as_ref().expect("la añadida trae snapshot");
        assert_eq!(sub.len(), 1);
        assert_eq!(sub[0].name, "Extra");
        assert!(diff.quitadas.is_empty());
        assert_eq!(1 + prefab.descendant_entities.len(), 3);
        assert!(prefab.root_entity.prefab_source.is_none());
        assert!(avisos.iter().any(|l| l.contains("variante de")));
    }

    #[test]
    fn variante_de_base_con_descendiente_huerfano_se_convierte() {
        // Como Firearm_Prototype_Swappable: la base ya trae un
        // descendiente sin padre resuelto (colgaba de una instancia
        // omitida); la variante lo hereda vinculado a la base y no
        // debe caer en «prefab sin GameObject raíz».
        let mut prefabs = prefabs_casa();
        let base = prefabs.get_mut(G_PREFAB).unwrap();
        let puerta = base
            .prefab
            .descendant_entities
            .iter_mut()
            .find(|e| e.name == "Puerta")
            .unwrap();
        puerta.parent = None;
        let (convertido, avisos) = convertir_prefab_interno(
            "guid-variante-huerfana",
            VARIANTE,
            &ctx_con_prefab(),
            &prefabs,
        )
        .expect("la variante de base con huérfano heredado se convierte");
        assert_eq!(
            convertido.prefab.variant_of.as_deref(),
            Some("Assets/Prefabs/Casa.prefab")
        );
        assert_eq!(1 + convertido.prefab.descendant_entities.len(), 3);
        assert!(avisos.iter().any(|l| l.contains("variante de")), "{avisos:?}");
    }

    #[test]
    fn variante_resuelta_contra_la_base_da_la_materializacion() {
        let (convertido, _) = convertir_prefab_interno(
            "guid-variante",
            VARIANTE,
            &ctx_con_prefab(),
            &prefabs_casa(),
        )
        .expect("la variante se convierte");
        let dir = std::env::temp_dir()
            .join(format!("glass_ripper_variante_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let casa = prefabs_casa();
        let base = &casa[G_PREFAB].prefab;
        std::fs::write(
            dir.join("Casa.prefab.json"),
            serde_json::to_string_pretty(base).unwrap(),
        )
        .unwrap();
        let mut variante = convertido.prefab.clone();
        variante.variant_of = Some("Casa.prefab.json".to_string());
        std::fs::write(
            dir.join("Variante.prefab.json"),
            serde_json::to_string_pretty(&variante).unwrap(),
        )
        .unwrap();
        let cargado = glass_core::Prefab::cargar_desde_proyecto(&dir, "Variante.prefab.json")
            .expect("la variante se resuelve contra la base");
        let todas: Vec<&EntityData> = std::iter::once(&cargado.root_entity)
            .chain(cargado.descendant_entities.iter())
            .collect();
        let puerta = todas.iter().find(|e| e.name == "Puerta").expect("falta la Puerta");
        assert_eq!(
            como_f64s(&serde_json::to_value(puerta.transform.position).unwrap()),
            vec![7.0, 0.0, -1.0]
        );
        let extra = todas.iter().find(|e| e.name == "Extra").expect("falta Extra");
        assert_eq!(
            como_f64s(&serde_json::to_value(extra.transform.position).unwrap()),
            vec![0.0, 2.0, 0.0]
        );
        assert_eq!(extra.parent, Some(cargado.root_entity.id));
        // Mismo espacio de ids: la variante resuelta (base+diff) y su
        // snapshot materializado dan la misma huella, y la añadida
        // conserva su id en ambas. Sin esto, las instancias en escena
        // guardaban una huella que nunca era la del asset resuelto.
        assert_eq!(
            cargado.huella(),
            convertido.prefab.huella(),
            "resuelta y snapshot deben compartir espacio de ids"
        );
        let extra_snap = convertido
            .prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Extra")
            .expect("Extra en el snapshot");
        assert_eq!(extra.id, extra_snap.id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefab_con_gameobject_propio_no_es_variante() {
        let (convertido, _) = convertir_prefab_interno(
            "guid-propio",
            PROPIO_E_INSTANCIA,
            &ctx_con_prefab(),
            &prefabs_casa(),
        )
        .expect("se convierte por el camino normal");
        assert!(convertido.prefab.variant_of.is_none());
    }

    /// Variante sin ningún GameObject plano, como las ópticas
    /// ScopeSniperRedDot de NeoFPS: la base (Casa) con
    /// `m_TransformParent: {fileID: 0}`, un prefab anidado añadido
    /// (Punto) colgando del Transform stripped de la raíz y un
    /// MonoBehaviour añadido sobre el GameObject stripped de la raíz.
    const VARIANTE_ANIDADA: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!114 &900
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_GameObject: {fileID: 5002}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  m_Name:
--- !u!1001 &6000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 5001}
    m_Modifications:
    - target: {fileID: 200, guid: 22223333444455556666777788889999, type: 3}
      propertyPath: m_Name
      value: PuntoRojo
      objectReference: {fileID: 0}
    - target: {fileID: 201, guid: 22223333444455556666777788889999, type: 3}
      propertyPath: m_LocalPosition.y
      value: 3
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 22223333444455556666777788889999, type: 3}
--- !u!1 &6002 stripped
GameObject:
  m_CorrespondingSourceObject: {fileID: 200, guid: 22223333444455556666777788889999, type: 3}
  m_PrefabInstance: {fileID: 6000}
  m_PrefabAsset: {fileID: 0}
--- !u!4 &6001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 201, guid: 22223333444455556666777788889999, type: 3}
  m_PrefabInstance: {fileID: 6000}
  m_PrefabAsset: {fileID: 0}
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications:
    - target: {fileID: 100, guid: 11112222333344445555666677778888, type: 3}
      propertyPath: m_Name
      value: CasaVariante
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
--- !u!1 &5002 stripped
GameObject:
  m_CorrespondingSourceObject: {fileID: 100, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
--- !u!4 &5001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
";

    #[test]
    fn variante_con_anidado_y_componente_anadido_se_convierte() {
        let (convertido, avisos) = convertir_prefab_interno(
            "guid-variante-anidada",
            VARIANTE_ANIDADA,
            &ctx_con_prefab(),
            &prefabs_casa_y_punto(),
        )
        .expect("la variante con anidado se convierte");
        let prefab = &convertido.prefab;
        assert_eq!(prefab.variant_of.as_deref(), Some("Assets/Prefabs/Casa.prefab"));
        assert_eq!(prefab.name, "CasaVariante");
        // Componente añadido sobre la raíz heredada.
        assert!(
            prefab
                .root_entity
                .all_scripts()
                .iter()
                .any(|s| s.class_name == "Juego.Jugador"),
            "falta el script añadido en la raíz: {:?}",
            prefab.root_entity.all_scripts()
        );
        // Anidado bajo la raíz, con su hijo y su override de nombre.
        let punto = prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "PuntoRojo")
            .expect("falta el prefab anidado");
        assert_eq!(punto.parent, Some(prefab.root_entity.id));
        assert_eq!(
            punto.prefab_source.as_deref(),
            Some("Assets/Prefabs/Punto.prefab")
        );
        let lente = prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Lente")
            .expect("falta el hijo del anidado");
        assert_eq!(lente.parent, Some(punto.id));
        // Diff: el anidado entra como subárbol añadido (sus ids locales
        // colisionan con los de la base y no deben leerse como
        // modificaciones de la Casa/Puerta).
        let diff = prefab.variant_overrides.as_ref().expect("trae diff");
        assert_eq!(diff.anadidas.len(), 1, "{diff:?}");
        assert_eq!(diff.anadidas[0].nombre, "PuntoRojo");
        assert_eq!(diff.anadidas[0].subarbol.as_ref().map(Vec::len), Some(2));
        assert!(diff.quitadas.is_empty(), "{diff:?}");
        assert!(avisos.iter().any(|l| l.contains("variante de")), "{avisos:?}");
    }


    #[test]
    fn variante_anade_bajo_descendiente_de_instancia_anidada() {
        // Como FiringRange_HudAndMenuCanvas / Legacy_SwimmingHudAndMenuCanvas
        // de NeoFPS: variante de un prefab que ya trae una instancia
        // anidada (Contenedor = Propio + Casa), con otro prefab
        // anidado añadido colgando de un descendiente de esa instancia
        // (la Puerta) y una modificación sobre ese mismo descendiente.
        // Unity referencia la Puerta dentro del Contenedor con su
        // fileID en la Casa (401) XOR el fileID de la PrefabInstance
        // de la Casa en el Contenedor (5000) = 4633.
        let mut prefabs = prefabs_casa_y_punto();
        let (contenedor, _) = convertir_prefab_interno(
            G_PREFAB3,
            PROPIO_E_INSTANCIA,
            &ctx_con_prefab(),
            &prefabs,
        )
        .expect("el contenedor se convierte");
        let puerta_id = contenedor
            .prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Puerta")
            .expect("falta la Puerta anidada")
            .id;
        assert_eq!(contenedor.entidad_por_fileid.get(&4633), Some(&puerta_id));
        prefabs.insert(G_PREFAB3.to_string(), contenedor);

        let variante = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1001 &6000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 7001}
    m_Modifications:
    - target: {fileID: 200, guid: 22223333444455556666777788889999, type: 3}
      propertyPath: m_Name
      value: PuntoEnPuerta
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 22223333444455556666777788889999, type: 3}
--- !u!1001 &7000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications:
    - target: {fileID: 4633, guid: 3333444455556666777788889999aaaa, type: 3}
      propertyPath: m_LocalPosition.x
      value: 9
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 3333444455556666777788889999aaaa, type: 3}
--- !u!4 &7001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 4633, guid: 3333444455556666777788889999aaaa, type: 3}
  m_PrefabInstance: {fileID: 7000}
  m_PrefabAsset: {fileID: 0}
"#;
        let (convertido, avisos) =
            convertir_prefab_interno("guid-variante-hud", variante, &ctx_con_prefab(), &prefabs)
                .expect("la variante sobre anidado se convierte");
        let prefab = &convertido.prefab;
        assert_eq!(
            prefab.variant_of.as_deref(),
            Some("Assets/Prefabs/Contenedor.prefab")
        );
        let puerta = prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "Puerta")
            .expect("falta la Puerta heredada");
        assert!(
            casi(puerta.transform.position[0], 9.0),
            "la modificación sobre el descendiente anidado no se aplicó: {:?}",
            puerta.transform.position
        );
        let punto = prefab
            .descendant_entities
            .iter()
            .find(|e| e.name == "PuntoEnPuerta")
            .expect("falta el prefab añadido");
        assert_eq!(punto.parent, Some(puerta.id));
        let diff = prefab.variant_overrides.as_ref().expect("trae diff");
        assert_eq!(diff.anadidas.len(), 1, "{diff:?}");
        assert_eq!(diff.anadidas[0].nombre, "PuntoEnPuerta");
        assert!(avisos.iter().any(|l| l.contains("variante de")), "{avisos:?}");
        assert!(
            !avisos.iter().any(|l| l.contains("no resuelto")),
            "{avisos:?}"
        );
    }

    /// Referencia local de escena en un campo (Transform de otro
    /// objeto, sin guid): el $ref sale anotado con la entidad
    /// convertida para que el runtime lo resuelva.
    #[test]
    fn referencia_local_de_escena_anota_entidad() {
        let texto = r#"%YAML 1.1
--- !u!1 &100
GameObject:
  m_Component:
  - component: {fileID: 400}
  - component: {fileID: 11400}
  m_Name: Jugador
  m_IsActive: 1
--- !u!4 &400
Transform:
  m_GameObject: {fileID: 100}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!114 &11400
MonoBehaviour:
  m_GameObject: {fileID: 100}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  objetivo: {fileID: 401}
  roto: {fileID: 999}
--- !u!1 &101
GameObject:
  m_Component:
  - component: {fileID: 401}
  m_Name: Camara
  m_IsActive: 1
--- !u!4 &401
Transform:
  m_GameObject: {fileID: 101}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 1, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
"#;
        let (entidades, _) =
            convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let jugador = entidades.iter().find(|e| e.name == "Jugador").unwrap();
        let camara = entidades.iter().find(|e| e.name == "Camara").unwrap();
        let campos = &jugador.all_scripts()[0].campos;
        assert_eq!(
            campos.get("objetivo"),
            Some(&serde_json::json!({"$ref": {"guid": null, "fileID": 401, "type": 0, "entity": camara.id}}))
        );
        // Irresoluble en escena plana: sin anotación (el runtime avisa).
        assert_eq!(
            campos.get("roto"),
            Some(&serde_json::json!({"$ref": {"guid": null, "fileID": 999, "type": 0}}))
        );
    }

    const G_MALLA: &str = "0123456789abcdef0123456789abcdef";
    const G_MAT: &str = "fedcba9876543210fedcba9876543210";
    const G_SCRIPT: &str = "aaaabbbbccccddddeeeeffff00001111";
    const G_PREFAB: &str = "11112222333344445555666677778888";
    const G_PREFAB2: &str = "22223333444455556666777788889999";
    const G_PREFAB3: &str = "3333444455556666777788889999aaaa";

    fn rutas(g: &str) -> Option<String> {
        match g {
            G_MALLA => Some("Assets/Models/Casa.glb".to_string()),
            G_MAT => Some("Assets/Materiales/Madera.material.json".to_string()),
            "48b62adad89705e4792091968096dfc3" => {
                Some("Assets/Materiales/CieloDia.material.json".to_string())
            }
            "bbbbccccddddeeeeffff000011112222" => Some("Audio/disparo.wav".to_string()),
            _ => None,
        }
    }

    fn clases(g: &str) -> Option<String> {
        (g == G_SCRIPT).then(|| "Juego.Jugador".to_string())
    }

    fn sin_physmat(_: &str) -> Option<String> {
        None
    }

    fn sin_objeto(_: &str, _: i64) -> Option<String> {
        None
    }

    fn ctx() -> ContextoEscena<'static> {
        ContextoEscena {
            rutas: &rutas,
            clase_de_script: &clases,
            physmat_de_guid: &sin_physmat,
            objeto_de_submalla: &sin_objeto,
            post_de_guid: &sin_post,
        }
    }

    fn casi(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    const PREFAB: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &100
GameObject:
  m_ObjectHideFlags: 0
  m_Component:
  - component: {fileID: 400}
  - component: {fileID: 3300}
  - component: {fileID: 2300}
  m_Layer: 0
  m_Name: Casa
  m_TagString: Untagged
  m_IsActive: 1
  m_StaticEditorFlags: 0
--- !u!4 &400
Transform:
  m_GameObject: {fileID: 100}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 1, y: 2, z: 3}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 401}
  m_Father: {fileID: 0}
--- !u!33 &3300
MeshFilter:
  m_GameObject: {fileID: 100}
  m_Mesh: {fileID: 4300000, guid: 0123456789abcdef0123456789abcdef, type: 3}
--- !u!23 &2300
MeshRenderer:
  m_GameObject: {fileID: 100}
  m_Enabled: 1
  m_Materials:
  - {fileID: 2100000, guid: fedcba9876543210fedcba9876543210, type: 2}
--- !u!1 &101
GameObject:
  m_Component:
  - component: {fileID: 401}
  - component: {fileID: 6500}
  m_Layer: 0
  m_Name: Puerta
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &401
Transform:
  m_GameObject: {fileID: 101}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 1}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 400}
--- !u!65 &6500
BoxCollider:
  m_GameObject: {fileID: 101}
  m_IsTrigger: 0
  m_Enabled: 1
  m_Size: {x: 2, y: 4, z: 6}
  m_Center: {x: 0, y: 0, z: 0}
"#;

    const ESCENA: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &6000
GameObject:
  m_Component:
  - component: {fileID: 6001}
  m_Layer: 0
  m_Name: Suelo
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &6001
Transform:
  m_GameObject: {fileID: 6000}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications:
    - target: {fileID: 100, guid: 11112222333344445555666677778888, type: 3}
      propertyPath: m_Name
      value: CasaNueva
      objectReference: {fileID: 0}
    - target: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
      propertyPath: m_LocalPosition.z
      value: 5
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
--- !u!4 &5001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
"#;

    #[test]
    fn prefab_con_jerarquia_malla_y_collider() {
        let (conv, _) = convertir_prefab_interno(G_PREFAB, PREFAB, &ctx(), &HashMap::new()).unwrap();
        let raiz = &conv.prefab.root_entity;
        assert_eq!(raiz.id, 1);
        assert_eq!(raiz.name, "Casa");
        assert_eq!(conv.prefab.name, "Casa");
        assert_eq!(raiz.children, vec![2]);
        assert!(casi(raiz.transform.position[2], -3.0));
        let mesh = raiz.mesh.as_ref().unwrap();
        assert_eq!(mesh.model, "Casa");
        assert_eq!(mesh.material, "Madera");
        assert!(raiz.components.iter().any(|c| c == "MeshRenderer"));

        assert_eq!(conv.prefab.descendant_entities.len(), 1);
        let hijo = &conv.prefab.descendant_entities[0];
        assert_eq!(hijo.parent, Some(1));
        let p = hijo.physics.as_ref().unwrap();
        assert_eq!(p.body_type, "Static");
        assert!(!p.has_rigidbody);
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].shape, "Box");
        let s = p.colliders[0].size;
        assert!(casi(s[0], 1.0) && casi(s[1], 2.0) && casi(s[2], 3.0));
        assert!(hijo.components.iter().any(|c| c == "Collider"));

        assert_eq!(conv.entidad_por_fileid.get(&2300), Some(&1));
        assert_eq!(conv.entidad_por_fileid.get(&6500), Some(&2));
        assert_eq!(conv.guid_fuente, G_PREFAB);
    }

    #[test]
    fn escena_con_instancia_expandida() {
        let (conv, _) = convertir_prefab_interno(G_PREFAB, PREFAB, &ctx(), &HashMap::new()).unwrap();
        let mut prefabs = HashMap::new();
        prefabs.insert(G_PREFAB.to_string(), conv);
        let (ents, avisos) = convertir_escena_interno(ESCENA, &ctx(), &prefabs);
        assert_eq!(ents.len(), 3);
        assert_eq!(ents[0].name, "Suelo");
        assert_eq!(ents[0].id, 1);
        let raiz = &ents[1];
        assert_eq!(raiz.id, 2);
        assert_eq!(raiz.name, "CasaNueva");
        assert!(raiz.parent.is_none());
        let p = raiz.transform.position;
        assert!(casi(p[0], 1.0) && casi(p[1], 2.0) && casi(p[2], -5.0));
        assert_eq!(ents[2].parent, Some(2));
        assert!(avisos.iter().any(|a| a.contains("expandida sin vínculo vivo")));
    }


    #[test]
    fn audio_particulas_canvasrenderer_y_canvas_importan() {
        let texto = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  - component: {fileID: 82}
  - component: {fileID: 198}
  - component: {fileID: 199}
  - component: {fileID: 222}
  - component: {fileID: 223}
  m_Layer: 5
  m_Name: HUD
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &2
Transform:
  m_GameObject: {fileID: 1}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!82 &82
AudioSource:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_audioClip: {fileID: 8300000, guid: bbbbccccddddeeeeffff000011112222, type: 3}
  m_PlayOnAwake: 1
  m_Volume: 0.5
  m_Pitch: 1.5
  Loop: 0
  Mute: 0
--- !u!198 &198
ParticleSystem:
  m_GameObject: {fileID: 1}
  lengthInSec: 2
  looping: 1
  playOnAwake: 1
  randomSeed: 42
  InitialModule:
    enabled: 1
    startLifetime: {minMaxState: 3, scalar: 2, minScalar: 1}
    startSpeed: {minMaxState: 0, scalar: 5}
    startSize: {minMaxState: 0, scalar: 0.3}
    startColor: {minMaxState: 0, color: {r: 1, g: 0.5, b: 0, a: 1}}
    gravityModifier: {minMaxState: 0, scalar: 1}
    maxNumParticles: 500
    simulationSpace: 1
  EmissionModule:
    enabled: 1
    rateOverTime: {minMaxState: 0, scalar: 120}
  ShapeModule:
    enabled: 1
    type: 2
    radius: 0.2
    angle: 25
--- !u!199 &199
ParticleSystemRenderer:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
--- !u!222 &222
CanvasRenderer:
  m_GameObject: {fileID: 1}
  m_CullTransparentMesh: 0
--- !u!223 &223
Canvas:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_RenderMode: 1
  m_Camera: {fileID: 0}
  m_PlaneDistance: 10
  m_SortingOrder: 3
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        assert_eq!(ents.len(), 1);
        let e = &ents[0];
        let audio = e.audio.as_ref().expect("AudioSource importado");
        assert_eq!(audio.clip_name, "disparo");
        assert!(casi(audio.volume, 0.5) && casi(audio.pitch, 1.5) && audio.is_playing);
        let p = e.particles.as_ref().expect("ParticleSystem importado");
        assert_eq!(p.max_particles, 500);
        assert!(casi(p.rate, 120.0) && casi(p.lifetime[0], 1.0) && casi(p.lifetime[1], 2.0));
        assert!(casi(p.start_speed[0], 5.0) && casi(p.gravity[1], 9.81));
        assert_eq!(p.shape, "cone");
        assert_eq!(p.seed, 42);
        assert!(p.playing && !p.local_space);
        let c = e.canvas.as_ref().expect("Canvas importado");
        assert_eq!(c.render_mode, "ScreenSpaceCamera");
        assert_eq!(c.plane_distance, Some(10.0));
        assert_eq!(c.sorting_order, 3);
        for nombre in ["AudioSource", "ParticleEmitter", "CanvasRenderer", "Canvas"] {
            assert!(e.components.iter().any(|x| x == nombre), "falta {nombre}");
        }
        assert!(
            !avisos.iter().any(|a| a.contains("documentos omitidos")),
            "avisos: {avisos:?}"
        );
    }

    #[test]
    fn filtros_audio_serializados_importan_valores_y_acotan() {
        // .151: clases 164/165/168/169/170 con valores autorados
        // (uno apagado, varios fuera de rango) viajan a
        // `audio_filters`; sin esto nacían con los defectos.
        let texto = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  - component: {fileID: 164}
  - component: {fileID: 165}
  - component: {fileID: 168}
  - component: {fileID: 169}
  - component: {fileID: 170}
  m_Layer: 0
  m_Name: FuenteFiltrada
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &2
Transform:
  m_GameObject: {fileID: 1}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!169 &169
AudioLowPassFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_CutoffFrequency: 1200
  m_LowpassResonanceQ: 99
--- !u!165 &165
AudioHighPassFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 0
  m_CutoffFrequency: 300
  m_HighpassResonanceQ: 2.5
--- !u!170 &170
AudioDistortionFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_DistortionLevel: 0.75
--- !u!168 &168
AudioEchoFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_Delay: 250
  m_DecayRatio: 0.4
  m_DryMix: 0.8
  m_WetMix: 0.6
--- !u!164 &164
AudioReverbFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_ReverbPreset: 8
  m_DryLevel: -500
  m_Room: -2000
  m_RoomHF: -300
  m_RoomLF: -100
  m_DecayTime: 3.5
  m_DecayHFRatio: 1.2
  m_ReflectionsLevel: -1000
  m_ReflectionsDelay: 0.05
  m_ReverbLevel: 500
  m_ReverbDelay: 0.03
  m_HFReference: 8000
  m_LFReference: 200
  m_Density: 80
  m_Diffusion: 70
"#;
        let (ents, _avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        assert_eq!(ents.len(), 1);
        let f = ents[0].audio_filters.expect("filtros importados");
        let low = f.low_pass.expect("low_pass");
        assert!(low.enabled && casi(low.cutoff_frequency, 1200.0));
        assert!(
            casi(low.resonance_q, 10.0),
            "Q acotado a 10: {}",
            low.resonance_q
        );
        let high = f.high_pass.expect("high_pass");
        assert!(!high.enabled && casi(high.cutoff_frequency, 300.0) && casi(high.resonance_q, 2.5));
        let dist = f.distortion.expect("distortion");
        assert!(dist.enabled && casi(dist.distortion_level, 0.75));
        let echo = f.echo.expect("echo");
        assert!(echo.enabled && casi(echo.delay, 250.0) && casi(echo.decay_ratio, 0.4));
        assert!(casi(echo.dry_mix, 0.8) && casi(echo.wet_mix, 0.6));
        let rev = f.reverb.expect("reverb");
        assert!(rev.enabled && rev.reverb_preset == 8);
        assert!(
            casi(rev.decay_time, 3.5) && casi(rev.room, -2000.0) && casi(rev.reverb_level, 500.0)
        );
        assert!(casi(rev.hf_reference, 8000.0) && casi(rev.density, 80.0));
        for nombre in [
            "AudioLowPassFilter",
            "AudioHighPassFilter",
            "AudioDistortionFilter",
            "AudioEchoFilter",
            "AudioReverbFilter",
        ] {
            assert!(
                ents[0].components.iter().any(|x| x == nombre),
                "falta {nombre}"
            );
        }
        // Ida y vuelta JSON: el puente C# lee estas claves exactas.
        let json = serde_json::to_string(&f).unwrap();
        for clave in [
            "low_pass",
            "cutoff_frequency",
            "high_pass",
            "distortion_level",
            "decay_ratio",
            "reverb_preset",
            "decay_time",
        ] {
            assert!(json.contains(clave), "JSON sin {clave}: {json}");
        }
        let vuelta: glass_core::scene::AudioFiltersData = serde_json::from_str(&json).unwrap();
        assert_eq!(vuelta, f);

        // Bordes (peces .151): m_Enabled ausente = encendido,
        // duplicado del mismo tipo = último (decisión del motor),
        // preset fuera de rango acotado a 0..=27.
        let texto2 = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  - component: {fileID: 169}
  - component: {fileID: 269}
  - component: {fileID: 164}
  m_Layer: 0
  m_Name: Bordes
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &2
Transform:
  m_GameObject: {fileID: 1}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!169 &169
AudioLowPassFilter:
  m_GameObject: {fileID: 1}
  m_CutoffFrequency: 900
  m_LowpassResonanceQ: 2
--- !u!169 &269
AudioLowPassFilter:
  m_GameObject: {fileID: 1}
  m_Enabled: 0
  m_CutoffFrequency: 700
  m_LowpassResonanceQ: 3
--- !u!164 &164
AudioReverbFilter:
  m_GameObject: {fileID: 1}
  m_ReverbPreset: 99
"#;
        let (ents2, _) = convertir_escena_interno(texto2, &ctx(), &HashMap::new());
        let f2 = ents2[0].audio_filters.expect("filtros borde");
        let low2 = f2.low_pass.expect("low_pass borde");
        assert!(!low2.enabled && casi(low2.cutoff_frequency, 700.0), "último duplicado manda");
        let rev2 = f2.reverb.expect("reverb borde");
        assert!(rev2.enabled, "m_Enabled ausente = encendido");
        assert_eq!(rev2.reverb_preset, 27);
    }

    #[test]
    fn camara_con_espacios_y_luz_puntual() {
        let texto = r#"--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 3}
  m_Layer: 0
  m_Name: Camara
  m_TagString: MainCamera
  m_IsActive: 1
--- !u!20 &3
Camera:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  near clip plane: 0.3
  far clip plane: 500
  field of view: 70
  orthographic: 0
--- !u!1 &10
GameObject:
  m_Component:
  - component: {fileID: 11}
  m_Layer: 0
  m_Name: Luz
  m_TagString: Untagged
  m_IsActive: 1
--- !u!108 &11
Light:
  m_GameObject: {fileID: 10}
  m_Type: 2
  m_Color: {r: 1, g: 0.5, b: 0.25, a: 1}
  m_Intensity: 2
  m_Range: 15
  m_Shadows:
    m_Type: 1
"#;
        let (ents, _) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let cam = ents[0].camera.as_ref().unwrap();
        assert!(casi(cam.fov, 70.0) && casi(cam.near_clip, 0.3) && casi(cam.far_clip, 500.0));
        assert!(cam.is_main);
        let luz = ents[1].light.as_ref().unwrap();
        assert_eq!(luz.light_type, "Point");
        assert!(casi(luz.color[1], 0.5) && casi(luz.color[2], 0.25));
        assert!(casi(luz.intensity, 2.0) && casi(luz.range, 15.0));
        assert!(luz.cast_shadow);
    }

    #[test]
    fn monobehaviour_resuelto_y_no_resuelto() {
        let texto = r#"--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  m_Layer: 0
  m_Name: Jugador
  m_IsActive: 1
--- !u!114 &2
MonoBehaviour:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  m_EditorClassIdentifier: 
  move_speed: 3
  vida: 10
--- !u!1 &5
GameObject:
  m_Component:
  - component: {fileID: 6}
  m_Layer: 0
  m_Name: Otro
  m_IsActive: 1
--- !u!114 &6
MonoBehaviour:
  m_GameObject: {fileID: 5}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: 99998888777766665555444433332222, type: 3}
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        assert_eq!(ents[0].script.as_deref(), Some("Jugador"));
        let datos = ents[0].script_data.as_ref().unwrap();
        assert_eq!(datos.class_name, "Juego.Jugador");
        assert!(casi(datos.move_speed, 3.0));
        assert!(ents[0].components.iter().any(|c| c == "Script"));
        // C0b: `vida: 10` ya no se pierde ni avisa «sin hueco»: viaja en campos.
        assert_eq!(datos.campos.get("vida"), Some(&serde_json::json!(10)));
        assert!(!avisos.iter().any(|a| a.contains("sin hueco en script_data")));
        assert!(ents[1].script.is_none());
        assert!(!ents[1].components.iter().any(|c| c == "Script"));
        assert!(avisos.iter().any(|a| a.contains("script no convertido")));
    }

    /// Paquete 2 (convergencia: etiqueta `$ref`, nombre por objeto): un
    /// `.asset` con un MonoBehaviour y su script resoluble convierte a
    /// `AssetScriptable` con clase, nombre, campos y la referencia
    /// anidada como `$ref`; un segundo objeto sin script resoluble
    /// se omite con aviso.
    #[test]
    fn convertir_scriptableobject_basico() {
        let texto = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!114 &123
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  m_Name: Datos
  m_EditorClassIdentifier:
  puntos: 42
  etiqueta: compartido
  otro: {fileID: 456, guid: 22223333444455556666777788889999, type: 2}
--- !u!114 &124
MonoBehaviour:
  m_Script: {fileID: 11500000, guid: 00001111222233334444555566667777, type: 3}
  puntos: 1
"#;
        let clase = |g: &str| match g {
            "aaaabbbbccccddddeeeeffff00001111" => Some("DatosPrueba".to_string()),
            _ => None,
        };
        let (asset, avisos) =
            convertir_scriptableobject("11112222333344445555666677778888", texto, &clase)
                .expect("el .asset debe convertir");
        assert_eq!(asset.guid, "11112222333344445555666677778888");
        assert_eq!(asset.objects.len(), 1);
        let obj = &asset.objects[0];
        assert_eq!(obj.file_id, 123);
        assert_eq!(obj.name, "Datos");
        assert_eq!(obj.class, "DatosPrueba");
        assert_eq!(obj.fields.get("puntos"), Some(&serde_json::json!(42)));
        assert_eq!(
            obj.fields.get("etiqueta"),
            Some(&serde_json::json!("compartido"))
        );
        assert_eq!(
            obj.fields.get("otro"),
            Some(&serde_json::json!({"$ref": {"guid": "22223333444455556666777788889999", "fileID": 456, "type": 2}}))
        );
        assert!(!obj.fields.contains_key("m_Script"));
        assert!(!obj.fields.contains_key("m_Name"));
        assert!(avisos.iter().any(|a| a.contains("script no convertido")));
    }

    /// Paquete 2: un `.asset` sin ningún objeto con script resoluble no
    /// convierte (error, no un JSON vacío).
    #[test]
    fn convertir_scriptableobject_sin_script_resoluble() {
        let texto = r#"--- !u!114 &1
MonoBehaviour:
  m_Script: {fileID: 11500000, guid: 00001111222233334444555566667777, type: 3}
  puntos: 1
"#;
        let clase = |_: &str| None;
        assert!(convertir_scriptableobject("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", texto, &clase)
            .is_err());
    }

    /// Convergencia: una referencia `{fileID, guid, type}` viaja como
    /// etiqueta `$ref` en vez de descartarse; la nula (`fileID: 0`) viaja
    /// como null; una referencia anidada dentro de un struct no se lleva
    /// por delante el resto de sus campos; una referencia sin guid viaja
    /// con `"guid": null` (el lado C# la trata como local).
    #[test]
    fn valor_json_transporta_referencia_unity() {
        let v: Value = serde_yaml::from_str(
            "datos: {fileID: 123, guid: aaaabbbbccccddddeeeeffff00001111, type: 2}",
        )
        .unwrap();
        let j = valor_json(&v["datos"]).unwrap();
        assert_eq!(
            j,
            serde_json::json!({"$ref": {"guid": "aaaabbbbccccddddeeeeffff00001111", "fileID": 123, "type": 2}})
        );

        let nulo: Value = serde_yaml::from_str("datos: {fileID: 0}").unwrap();
        assert_eq!(valor_json(&nulo["datos"]).unwrap(), serde_json::Value::Null);

        let anidado: Value = serde_yaml::from_str(
            "ajustes: {puntos: 7, datos: {fileID: 9, guid: \"11112222333344445555666677778888\", type: 2}}",
        )
        .unwrap();
        assert_eq!(
            valor_json(&anidado["ajustes"]).unwrap(),
            serde_json::json!({"puntos": 7, "datos": {"$ref": {"guid": "11112222333344445555666677778888", "fileID": 9, "type": 2}}})
        );

        let sin_guid: Value = serde_yaml::from_str("datos: {fileID: 7}").unwrap();
        assert_eq!(
            valor_json(&sin_guid["datos"]).unwrap(),
            serde_json::json!({"$ref": {"guid": null, "fileID": 7, "type": 0}})
        );

        let lista: Value = serde_yaml::from_str(
            "lista: [{fileID: 1, guid: aaaabbbbccccddddeeeeffff00001111, type: 2}, {fileID: 0}]",
        )
        .unwrap();
        assert_eq!(
            valor_json(&lista["lista"]).unwrap(),
            serde_json::json!([
                {"$ref": {"guid": "aaaabbbbccccddddeeeeffff00001111", "fileID": 1, "type": 2}},
                null
            ])
        );
    }

    /// Paquete 2 (convergencia: etiqueta `$ref`): el campo
    /// ScriptableObject de un MonoBehaviour llega a `script_data.campos`
    /// como etiqueta `$ref` (antes se descartaba con «fuera de C0b v1»).
    #[test]
    fn monobehaviour_transporta_campo_scriptableobject() {
        let texto = r#"--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  m_Layer: 0
  m_Name: UsaDatos
  m_IsActive: 1
--- !u!114 &2
MonoBehaviour:
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  datos: {fileID: 123, guid: 11112222333344445555666677778888, type: 2}
  puntos: 5
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let datos = ents[0].script_data.as_ref().unwrap();
        assert_eq!(
            datos.campos.get("datos"),
            Some(&serde_json::json!({"$ref": {"guid": "11112222333344445555666677778888", "fileID": 123, "type": 2}}))
        );
        assert_eq!(datos.campos.get("puntos"), Some(&serde_json::json!(5)));
        assert!(!avisos.iter().any(|a| a.contains("fuera de C0b")));
    }

    #[test]
    fn clase_desconocida_contada() {
        let texto = r#"--- !u!104 &2
RenderSettings:
  m_Fog: 0
--- !u!104 &3
RenderSettings:
  m_Fog: 1
--- !u!1 &4
GameObject:
  m_Name: Vacio
  m_IsActive: 1
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        // RenderSettings ya no se omite: entra como entidad portadora
        // de ambiente/niebla (el primero de los dos documentos manda).
        assert_eq!(ents.len(), 2);
        let rs = ents.iter().find(|e| e.name == "RenderSettings").unwrap();
        assert!(rs.ambient.is_some());
        assert!(rs.fog.is_none());
        assert!(!avisos.iter().any(|a| a.contains("ClassID 104")));
    }

    #[test]
    fn rendersettings_resuelve_skybox_material() {
        let texto = r#"--- !u!104 &2
RenderSettings:
  m_Fog: 0
  m_SkyboxMaterial: {fileID: 2100000, guid: 48b62adad89705e4792091968096dfc3, type: 2}
  m_Sun: {fileID: 0}
--- !u!1 &4
GameObject:
  m_Name: Vacio
  m_IsActive: 1
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let rs = ents.iter().find(|e| e.name == "RenderSettings").unwrap();
        assert_eq!(
            rs.ambient.as_ref().unwrap().skybox_material.as_deref(),
            Some("CieloDia")
        );
        assert!(!avisos.iter().any(|a| a.contains("m_SkyboxMaterial")), "{avisos:?}");
    }

    #[test]
    fn rendersettings_skybox_no_resuelto_avisa() {
        let texto = r#"--- !u!104 &2
RenderSettings:
  m_Fog: 0
  m_SkyboxMaterial: {fileID: 2100000, guid: 11112222333344445555666677778888, type: 2}
--- !u!1 &4
GameObject:
  m_Name: Vacio
  m_IsActive: 1
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let rs = ents.iter().find(|e| e.name == "RenderSettings").unwrap();
        assert_eq!(rs.ambient.as_ref().unwrap().skybox_material, None);
        assert!(
            avisos.iter().any(|a| a.contains("m_SkyboxMaterial no resuelto")),
            "{avisos:?}"
        );
    }

    #[test]
    fn prefab_legado_es_error() {
        let texto = "--- !u!1001 &100100000\nPrefab:\n  m_ObjectHideFlags: 1\n";
        assert!(convertir_prefab_interno(G_PREFAB, texto, &ctx(), &HashMap::new()).is_err());
    }

    fn rutas_con_prefab(g: &str) -> Option<String> {
        if g == G_PREFAB {
            Some("Assets/Prefabs/Casa.prefab".to_string())
        } else if g == G_PREFAB2 {
            Some("Assets/Prefabs/Punto.prefab".to_string())
        } else if g == G_PREFAB3 {
            Some("Assets/Prefabs/Contenedor.prefab".to_string())
        } else {
            rutas(g)
        }
    }

    fn ctx_con_prefab() -> ContextoEscena<'static> {
        ContextoEscena {
            rutas: &rutas_con_prefab,
            clase_de_script: &clases,
            physmat_de_guid: &sin_physmat,
            objeto_de_submalla: &sin_objeto,
            post_de_guid: &sin_post,
        }
    }

    fn prefabs_casa() -> HashMap<String, PrefabConvertido> {
        let (conv, _) =
            convertir_prefab_interno(G_PREFAB, PREFAB, &ctx(), &HashMap::new()).unwrap();
        let mut prefabs = HashMap::new();
        prefabs.insert(G_PREFAB.to_string(), conv);
        prefabs
    }

    /// Prefab anidado de la variante: raíz con un hijo (ids locales
    /// 1 y 2, los mismos que la Casa: colisión deliberada).
    const PREFAB_PUNTO: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &200
GameObject:
  m_Component:
  - component: {fileID: 201}
  m_Layer: 0
  m_Name: Punto
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &201
Transform:
  m_GameObject: {fileID: 200}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 203}
  m_Father: {fileID: 0}
--- !u!1 &202
GameObject:
  m_Component:
  - component: {fileID: 203}
  m_Layer: 0
  m_Name: Lente
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &203
Transform:
  m_GameObject: {fileID: 202}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 1}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 201}
"#;

    fn prefabs_casa_y_punto() -> HashMap<String, PrefabConvertido> {
        let mut prefabs = prefabs_casa();
        let (conv, _) =
            convertir_prefab_interno(G_PREFAB2, PREFAB_PUNTO, &ctx(), &HashMap::new()).unwrap();
        prefabs.insert(G_PREFAB2.to_string(), conv);
        prefabs
    }

    #[test]
    fn rect_transform_en_base_convierte_valores() {
        let texto = r#"--- !u!1 &1
GameObject:
  m_Component:
  - component: {fileID: 2}
  m_Layer: 5
  m_Name: Panel
  m_TagString: Untagged
  m_IsActive: 1
--- !u!224 &2
RectTransform:
  m_GameObject: {fileID: 1}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 1, y: 2, z: 3}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
  m_AnchorMin: {x: 0, y: 0}
  m_AnchorMax: {x: 1, y: 1}
  m_AnchoredPosition: {x: 10, y: 20}
  m_SizeDelta: {x: 100, y: 50}
  m_Pivot: {x: 0.5, y: 0.5}
"#;
        let (ents, _) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        assert_eq!(ents.len(), 1);
        let r = ents[0].rect_transform.as_ref().expect("falta rect_transform");
        assert_eq!(r.anchor_min, [0.0, 0.0]);
        assert_eq!(r.anchor_max, [1.0, 1.0]);
        assert_eq!(r.anchored_position, [10.0, 20.0]);
        assert_eq!(r.size_delta, [100.0, 50.0]);
        assert_eq!(r.pivot, [0.5, 0.5]);
        let p = ents[0].transform.position;
        assert!(casi(p[0], 1.0) && casi(p[1], 2.0) && casi(p[2], -3.0));
    }

    #[test]
    fn vinculo_en_escenas_y_en_prefabs() {
        // Fase E: el anidado dentro de un prefab convertido conserva su
        // vínculo vivo (antes de la Fase E se aplanaba sin vínculo, la
        // decisión C de la Fase B; la escena ya lo escribía).
        let prefabs = prefabs_casa();
        let huella = prefabs[G_PREFAB].prefab.huella();

        let (como_prefab, _) =
            convertir_prefab_interno("guid-contenedor", ESCENA, &ctx_con_prefab(), &prefabs)
                .unwrap();
        let expandidas = &como_prefab.prefab.descendant_entities;
        assert_eq!(expandidas.len(), 2);
        let raiz_anidada = expandidas
            .iter()
            .find(|e| e.name == "CasaNueva")
            .expect("falta la raíz anidada");
        assert_eq!(raiz_anidada.prefab_source.as_deref(), Some("Assets/Prefabs/Casa.prefab"));
        assert_eq!(raiz_anidada.prefab_hash, Some(huella.clone()));
        assert_eq!(raiz_anidada.prefab_local_id, Some(1));
        let puerta_anidada = expandidas
            .iter()
            .find(|e| e.name == "Puerta")
            .expect("falta Puerta");
        assert_eq!(puerta_anidada.prefab_local_id, Some(2));
        assert!(puerta_anidada.prefab_source.is_none());

        let (ents, _) = convertir_escena_interno(ESCENA, &ctx_con_prefab(), &prefabs);
        assert_eq!(ents.len(), 3);
        let raiz = ents
            .iter()
            .find(|e| e.name == "CasaNueva")
            .expect("falta la raíz expandida");
        assert_eq!(raiz.prefab_source.as_deref(), Some("Assets/Prefabs/Casa.prefab"));
        assert_eq!(raiz.prefab_hash, Some(huella));
        assert_eq!(raiz.prefab_local_id, Some(1));
        let puerta = ents.iter().find(|e| e.name == "Puerta").expect("falta Puerta");
        assert_eq!(puerta.parent, Some(raiz.id));
        assert_eq!(puerta.prefab_local_id, Some(2));
    }

    #[test]
    fn fuente_proyecto_antepone_assets_si_falta() {
        assert_eq!(
            fuente_proyecto("Prefabs/Casa.prefab.json"),
            "Assets/Prefabs/Casa.prefab.json"
        );
        assert_eq!(
            fuente_proyecto("Assets/Prefabs/Casa.prefab.json"),
            "Assets/Prefabs/Casa.prefab.json"
        );
        assert_eq!(
            fuente_proyecto("assets/Prefabs/Casa.prefab.json"),
            "assets/Prefabs/Casa.prefab.json"
        );
    }

    #[test]
    fn vinculo_con_ruta_de_plan_corta() {
        // El plan de producción da rutas relativas a `Assets/` (sin el
        // componente, porque `espejo` lo quita): la fuente escrita debe
        // ser igualmente la relativa al proyecto. Antes del arreglo, la
        // instancia nacía con "Prefabs/..." y el editor la dejaba como
        // vínculo roto.
        fn rutas_cortas(g: &str) -> Option<String> {
            if g == G_PREFAB {
                Some("Prefabs/Casa.prefab.json".to_string())
            } else {
                rutas(g)
            }
        }
        let ctx_corto = ContextoEscena {
            rutas: &rutas_cortas,
            clase_de_script: &clases,
            physmat_de_guid: &sin_physmat,
            objeto_de_submalla: &sin_objeto,
            post_de_guid: &sin_post,
        };
        let prefabs = prefabs_casa();
        let (ents, _) = convertir_escena_interno(ESCENA, &ctx_corto, &prefabs);
        let raiz = ents
            .iter()
            .find(|e| e.name == "CasaNueva")
            .expect("falta la raíz expandida");
        assert_eq!(
            raiz.prefab_source.as_deref(),
            Some("Assets/Prefabs/Casa.prefab.json")
        );
    }

    #[test]
    fn instancia_legada_escribe_vinculo_sin_reexpandir() {
        let texto = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1001 &900
Prefab:
  m_ObjectHideFlags: 1
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications: []
    m_RemovedComponents: []
  m_ParentPrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
  m_RootGameObject: {fileID: 7000}
  m_IsPrefabParent: 0
--- !u!1 &7000
GameObject:
  m_ObjectHideFlags: 0
  m_PrefabParentObject: {fileID: 100, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInternal: {fileID: 900}
  m_Component:
  - component: {fileID: 7001}
  m_Layer: 0
  m_Name: Casa
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &7001
Transform:
  m_PrefabParentObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInternal: {fileID: 900}
  m_GameObject: {fileID: 7000}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 1, y: 2, z: 3}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 7011}
  m_Father: {fileID: 0}
--- !u!1 &7010
GameObject:
  m_ObjectHideFlags: 0
  m_PrefabParentObject: {fileID: 101, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInternal: {fileID: 900}
  m_Component:
  - component: {fileID: 7011}
  m_Layer: 0
  m_Name: Puerta
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &7011
Transform:
  m_PrefabParentObject: {fileID: 401, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInternal: {fileID: 900}
  m_GameObject: {fileID: 7010}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 1}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 7001}
"#;
        let prefabs = prefabs_casa();
        let huella = prefabs[G_PREFAB].prefab.huella();
        let (ents, avisos) = convertir_escena_interno(texto, &ctx_con_prefab(), &prefabs);
        assert_eq!(ents.len(), 2, "{ents:?}");
        assert!(
            !avisos.iter().any(|a| a.contains("omitida") || a.contains("no resuelta") || a.contains("vacío")),
            "{avisos:?}"
        );
        let (casa, puerta) = (&ents[0], &ents[1]);
        assert_eq!(casa.name, "Casa");
        assert_eq!(casa.prefab_source.as_deref(), Some("Assets/Prefabs/Casa.prefab"));
        assert_eq!(casa.prefab_hash, Some(huella));
        assert_eq!(casa.prefab_local_id, Some(1));
        assert_eq!(puerta.name, "Puerta");
        assert_eq!(puerta.prefab_source, None);
        assert_eq!(puerta.prefab_local_id, Some(2));
        assert_eq!(casa.parent, None);
        assert_eq!(casa.children, vec![puerta.id]);
        assert_eq!(puerta.parent, Some(casa.id));
    }

    #[test]
    fn added_gameobject_y_componente_aplicados() {
        let texto = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1001 &5000
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications: []
    m_RemovedComponents: []
    m_AddedGameObjects:
    - {fileID: 8000}
    m_AddedComponents:
    - {fileID: 8100}
  m_SourcePrefab: {fileID: 100100000, guid: 11112222333344445555666677778888, type: 3}
--- !u!4 &5001 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 400, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
--- !u!1 &5002 stripped
GameObject:
  m_CorrespondingSourceObject: {fileID: 100, guid: 11112222333344445555666677778888, type: 3}
  m_PrefabInstance: {fileID: 5000}
  m_PrefabAsset: {fileID: 0}
--- !u!1 &8000
GameObject:
  m_Component:
  - component: {fileID: 8001}
  m_Layer: 0
  m_Name: Anadido
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &8001
Transform:
  m_GameObject: {fileID: 8000}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 1, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 5001}
--- !u!108 &8100
Light:
  m_GameObject: {fileID: 5002}
  m_Enabled: 1
  m_Type: 2
  m_Color: {r: 1, g: 1, b: 1, a: 1}
  m_Intensity: 3
  m_Range: 10
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx_con_prefab(), &prefabs_casa());
        assert_eq!(ents.len(), 3, "{ents:?}");
        let raiz = ents
            .iter()
            .find(|e| e.name == "Casa")
            .expect("falta la raíz expandida");
        let anadido = ents
            .iter()
            .find(|e| e.name == "Anadido")
            .expect("falta el GameObject añadido");
        assert_eq!(anadido.parent, Some(raiz.id));
        assert_eq!(anadido.prefab_local_id, None);
        assert!(raiz.components.iter().any(|c| c == "Light"), "{:?}", raiz.components);
        let luz = raiz.light.as_ref().expect("la luz añadida no se aplicó");
        assert!(casi(luz.intensity, 3.0));
        assert!(
            !avisos
                .iter()
                .any(|a| a.contains("omitido") || a.contains("no resuelto") || a.contains("no se aplica")),
            "{avisos:?}"
        );
    }

    #[test]
    fn wheel_y_configurable_joint_convierten_con_connected_body() {
        let texto = r#"%YAML 1.1
--- !u!1 &100
GameObject:
  m_Component:
  - component: {fileID: 400}
  - component: {fileID: 5400}
  m_Name: Chasis
  m_IsActive: 1
--- !u!4 &400
Transform:
  m_GameObject: {fileID: 100}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 1, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children:
  - {fileID: 401}
  m_Father: {fileID: 0}
--- !u!54 &5400
Rigidbody:
  m_GameObject: {fileID: 100}
  m_Mass: 1200
--- !u!1 &101
GameObject:
  m_Component:
  - component: {fileID: 401}
  - component: {fileID: 14600}
  - component: {fileID: 15300}
  m_Name: Rueda
  m_IsActive: 1
--- !u!4 &401
Transform:
  m_GameObject: {fileID: 101}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0.8, y: -0.3, z: 1.2}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 400}
--- !u!146 &14600
WheelCollider:
  m_GameObject: {fileID: 101}
  m_Enabled: 1
  m_Center: {x: 0, y: 0, z: 0}
  m_Radius: 0.35
  m_SuspensionDistance: 0.25
  m_SuspensionSpring: {spring: 40000, damper: 5000, targetPosition: 0.5}
  m_ForceAppPointDistance: 0
  m_Mass: 25
  m_ForwardFriction: {extremumSlip: 0.4, extremumValue: 1, asymptoteSlip: 0.8, asymptoteValue: 0.5, stiffness: 1.2}
  m_SidewaysFriction: {extremumSlip: 0.2, extremumValue: 1, asymptoteSlip: 0.5, asymptoteValue: 0.75, stiffness: 1}
--- !u!153 &15300
ConfigurableJoint:
  m_GameObject: {fileID: 101}
  m_ConnectedBody: {fileID: 5400}
  m_Anchor: {x: 0, y: 0, z: 0}
  m_Axis: {x: 1, y: 0, z: 0}
  m_ConnectedAnchor: {x: 0.8, y: -0.3, z: 1.2}
  m_SecondaryAxis: {x: 0, y: 1, z: 0}
  m_XMotion: 0
  m_YMotion: 1
  m_ZMotion: 0
  m_AngularXMotion: 2
  m_AngularYMotion: 0
  m_AngularZMotion: 0
  m_LinearLimit: {limit: 0.25, bounciness: 0, contactDistance: 0}
  m_XDrive: {positionSpring: 40000, positionDamper: 5000, maximumForce: 100000, useAcceleration: 0}
  m_BreakForce: .inf
  m_BreakTorque: .inf
  m_EnableCollision: 0
"#;
        let (ents, avisos) = convertir_escena_interno(texto, &ctx(), &HashMap::new());
        let chasis = ents.iter().find(|e| e.name == "Chasis").expect("falta Chasis");
        let rueda = ents.iter().find(|e| e.name == "Rueda").expect("falta Rueda");
        let w = rueda.wheel.as_ref().expect("WheelCollider no convertido");
        assert!(casi(w.radius, 0.35));
        assert!(casi(w.suspension_spring, 40000.0));
        assert!(casi(w.forward_friction[4], 1.2));
        assert!(rueda.components.iter().any(|c| c == "WheelCollider"));
        let j = rueda.joint.as_ref().expect("ConfigurableJoint no convertido");
        assert_eq!(j.kind, "Configurable");
        assert_eq!(j.y_motion, 1);
        assert_eq!(j.angular_x_motion, 2);
        assert_eq!(j.connected_entity, Some(chasis.id));
        assert!(rueda.components.iter().any(|c| c == "ConfigurableJoint"));
        assert!(
            !avisos.iter().any(|a| a.contains("146") || a.contains("153")),
            "{avisos:?}"
        );
    }

    #[test]
    fn resumen_llega_a_convertir_escena() {
        let prefabs = prefabs_casa();
        let mut informe = InformeImportacion::default();
        let Ok(ents) = convertir_escena(
            "99990000aaaabbbbccccddddeeeeffff",
            "Assets/Scenes/Pueblo.unity",
            ESCENA,
            &ctx_con_prefab(),
            &prefabs,
            &mut informe,
        ) else {
            panic!("convertir_escena falló");
        };
        let expandidas = ents.iter().filter(|e| e.name != "Suelo").count();
        assert_eq!(expandidas, 2);
        assert_eq!(informe.prefabs.len(), 1);
        let resumen = format!("{:?}", informe.prefabs);
        for esperado in [
            G_PREFAB.to_string(),
            "\"Casa\"".to_string(),
            "instancias: 1".to_string(),
            format!("entidades: {expandidas}"),
            "aplicadas: 2".to_string(),
        ] {
            assert!(resumen.contains(&esperado), "falta {esperado} en {resumen}");
        }
        let texto = informe.a_texto();
        assert!(
            texto.contains(
                "Prefab Casa (guid 11112222333344445555666677778888): 1 instancia(s) en 1 escena(s), "
            ),
            "{texto}"
        );
    }
}

#[cfg(test)]
mod tests_ppsv2 {
    use super::*;

    const PERFIL: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!114 &11400000
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_Script: {fileID: 11500000, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
  m_Name: PerfilJuego
  settings:
  - {fileID: -111}
  - {fileID: -222}
  - {fileID: -333}
--- !u!114 &-111
MonoBehaviour:
  m_ObjectHideFlags: 3
  m_Script: {fileID: 11500000, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 3}
  m_Name: ColorGrading
  active: 1
  enabled:
    overrideState: 1
    value: 1
  tonemapper:
    overrideState: 1
    value: 1
  postExposure:
    overrideState: 1
    value: 0.5
  saturation:
    overrideState: 1
    value: -20
  contrast:
    overrideState: 0
    value: 50
--- !u!114 &-222
MonoBehaviour:
  m_ObjectHideFlags: 3
  m_Script: {fileID: 11500000, guid: cccccccccccccccccccccccccccccccc, type: 3}
  m_Name: Bloom
  active: 1
  intensity:
    overrideState: 1
    value: 0.65
  threshold:
    overrideState: 1
    value: 0.8
--- !u!114 &-333
MonoBehaviour:
  m_ObjectHideFlags: 3
  m_Script: {fileID: 11500000, guid: dddddddddddddddddddddddddddddddd, type: 3}
  m_Name: Vignette
  active: 1
  color:
    overrideState: 1
    value: {r: 0.1, g: 0, b: 0.2, a: 1}
  intensity:
    overrideState: 1
    value: 0.4
"#;

    #[test]
    fn perfil_ppsv2_parsea_override_y_valores() {
        let docs = partir_documentos(PERFIL);
        let post = perfil_post_ppsv2(&docs).expect("es un perfil PPSv2");
        assert_eq!(post.tonemapper, 1);
        assert!((post.exposure - 2.0f32.powf(0.5)).abs() < 1e-6);
        assert_eq!(post.saturation, -20.0);
        // contrast sin override: defecto PPSv2, no el 50 serializado.
        assert_eq!(post.contrast, 0.0);
        assert_eq!(post.intensity, 0.65);
        assert_eq!(post.bloom_threshold, 0.8);
        assert_eq!(post.vignette, 0.4);
        assert_eq!(post.vignette_color, [0.1, 0.0, 0.2]);
    }

    #[test]
    fn perfil_ppsv2_efecto_inactivo_y_no_perfil() {
        // Bloom desactivado: intensidad/umbral quedan en defecto PPSv2.
        let texto = PERFIL.replace(
            "  m_Name: Bloom\n  active: 1",
            "  m_Name: Bloom\n  active: 0",
        );
        let post = perfil_post_ppsv2(&partir_documentos(&texto)).unwrap();
        assert_eq!(post.intensity, 0.0);
        assert_eq!(post.bloom_threshold, 1.0);
        // Sin documentos de efecto no es un perfil.
        let docs = partir_documentos(
            "--- !u!114 &1\nMonoBehaviour:\n  m_Name: OtraCosa\n  active: 1\n",
        );
        assert!(perfil_post_ppsv2(&docs).is_none());
    }

    const GUID_PERFIL: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

    fn escena_volumen(extra_volumen: &str) -> String {
        format!(
            r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &1000010
GameObject:
  m_ObjectHideFlags: 0
  serializedVersion: 6
  m_Component:
  - component: {{fileID: 4000010}}
  - component: {{fileID: 11400010}}
  m_Layer: 0
  m_Name: PostVolume
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4000010
Transform:
  m_ObjectHideFlags: 0
  m_GameObject: {{fileID: 1000010}}
  m_LocalRotation: {{x: 0, y: 0, z: 0, w: 1}}
  m_LocalPosition: {{x: 0, y: 0, z: 0}}
  m_LocalScale: {{x: 1, y: 1, z: 1}}
  m_Children: []
  m_Father: {{fileID: 0}}
--- !u!114 &11400010
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_GameObject: {{fileID: 1000010}}
{extra_volumen}  m_Script: {{fileID: 11500000, guid: ffffffffffffffffffffffffffffffff, type: 3}}
  m_Name:
  sharedProfile: {{fileID: 11400000, guid: {GUID_PERFIL}, type: 2}}
"#
        )
    }

    fn ctx_con_perfil<'a>(
        post_de_guid: &'a dyn Fn(&str) -> Option<PostComponent>,
    ) -> ContextoEscena<'a> {
        ContextoEscena {
            rutas: &|_| None,
            clase_de_script: &|_| None,
            physmat_de_guid: &|_| None,
            objeto_de_submalla: &|_, _| None,
            post_de_guid,
        }
    }

    #[test]
    fn volumen_global_publica_post_en_escena() {
        let post = perfil_post_ppsv2(&partir_documentos(PERFIL)).unwrap();
        let resolver = |g: &str| (g == GUID_PERFIL).then_some(post);
        // Sin m_IsGlobal también cuenta como global (variantes viejas).
        for extra in ["  m_Enabled: 1\n  m_IsGlobal: 1\n", "  m_Enabled: 1\n"] {
            let (ents, avisos) = convertir_escena_interno(
                &escena_volumen(extra),
                &ctx_con_perfil(&resolver),
                &HashMap::new(),
            );
            let e = ents.iter().find(|e| e.name == "PostVolume").unwrap();
            assert_eq!(e.post, Some(post), "extra={extra:?} avisos={avisos:?}");
            assert!(e.components.iter().any(|c| c == "Post"));
            assert!(!e.components.iter().any(|c| c == "Script"));
        }
        // Local o deshabilitado: no publica.
        for extra in [
            "  m_Enabled: 1\n  m_IsGlobal: 0\n",
            "  m_Enabled: 0\n  m_IsGlobal: 1\n",
        ] {
            let (ents, _) = convertir_escena_interno(
                &escena_volumen(extra),
                &ctx_con_perfil(&resolver),
                &HashMap::new(),
            );
            let e = ents.iter().find(|e| e.name == "PostVolume").unwrap();
            assert!(e.post.is_none(), "extra={extra:?}");
        }
    }

    #[test]
    fn censo_lighting_mapea_plano_instancia_y_salta_sin_lightmap() {
        use crate::lighting_data::{CensoLightingData, IdRendererEscena, LightmapAtlas, RendererLightmap};
        let atlas = |g: &str| LightmapAtlas {
            guid: Some(g.to_string()),
            guid_direccional: None,
            guid_shadowmask: None,
        };
        let censo = CensoLightingData {
            nombre: "LightingData".into(),
            escena_guid: None,
            modo: 0,
            atlas: vec![atlas("lm0"), atlas("lm1")],
            renderers: vec![
                RendererLightmap { indice_atlas: 1, st: [0.5, 0.25, 0.1, 0.2], uv_mesh_guid: None },
                RendererLightmap { indice_atlas: 0, st: [1.0, 1.0, 0.0, 0.0], uv_mesh_guid: None },
                RendererLightmap { indice_atlas: 65535, st: [0.0; 4], uv_mesh_guid: None },
                RendererLightmap { indice_atlas: 0, st: [1.0; 4], uv_mesh_guid: None },
            ],
            ids: vec![
                IdRendererEscena { target_object: 111, target_prefab: 0 },
                IdRendererEscena { target_object: 222, target_prefab: 333 },
                IdRendererEscena { target_object: 444, target_prefab: 0 },
                IdRendererEscena { target_object: 999, target_prefab: 0 },
            ],
            luces: 0,
            reflection_probes_guid: vec![],
            reflection_probes_escena: 0,
            trae_light_probes: false,
        };
        let mut entidades: Vec<EntityData> = [7u64, 8].into_iter().map(|id| {
            let mut e = entidad_vacia(id);
            e.mesh = Some(MeshData::default());
            e
        }).collect();
        let por_fileid: HashMap<i64, u64> = [(111, 7), (222 ^ 333, 8)].into_iter().collect();
        let rutas = |g: &str| Some(format!("Escena/Lightmap-{g}.png"));
        let (aplicados, sin_resolver, sin_atlas) =
            aplicar_censo_lighting(&censo, &por_fileid, &mut entidades, &rutas);
        assert_eq!((aplicados, sin_resolver, sin_atlas), (2, 1, 0));
        let lm0 = entidades[0].mesh.as_ref().unwrap().lightmap.as_ref().unwrap();
        assert_eq!(lm0.index, 1);
        assert_eq!(lm0.st, [0.5, 0.25, 0.1, 0.2]);
        assert!(lm0.atlas.ends_with("lm1.png"));
        let lm1 = entidades[1].mesh.as_ref().unwrap().lightmap.as_ref().unwrap();
        assert_eq!(lm1.index, 0);
    }
}
