//! Conversor de assets de datos de Unity (`.asset` YAML con un único
//! MonoBehaviour, típicamente un ScriptableObject de ajustes) a
//! `.asset.json` del motor.
//!
//! Formato de salida:
//! `{"guid": …, "name": …, "script": …, "fields": {…}}`. Los valores se
//! convierten como `valor_json` de escenas, salvo las referencias de Unity
//! (`{fileID, guid?, type?}`), que se conservan como `{"$ref": {…}}` (o
//! `null` si son la referencia vacía).

use std::collections::BTreeMap;

use serde_yaml::Value;

use crate::documentos::{campo, partir_documentos, referencia, texto_de};

/// Claves de metadatos de un MonoBehaviour que no son campos del script:
/// las 10 estándar de escenas más `m_PrefabParentObject` y
/// `m_PrefabInternal`, que traen los `.asset` serializados por versiones
/// antiguas de Unity (en los MonoBehaviour de escena no aparecen).
const CLAVES_METADATOS: [&str; 12] = [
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
    "m_PrefabParentObject",
    "m_PrefabInternal",
];

/// Asset de datos convertido. El orden de declaración fija el orden de
/// claves al serializar: guid, name, script, fields.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ActivoDatos {
    pub guid: String,
    pub name: String,
    pub script: String,
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// Convierte el texto UnityYAML de un `.asset` de datos. `clase_de_script`
/// resuelve el guid del script a su nombre completo de clase. Devuelve el
/// activo y los avisos (normalmente ninguno).
pub fn convertir_activo_datos(
    guid_fuente: &str,
    ruta: &str,
    texto: &str,
    clase_de_script: &dyn Fn(&str) -> Option<String>,
) -> Result<(ActivoDatos, Vec<String>), String> {
    let documentos = partir_documentos(texto);
    if documentos.len() != 1 {
        return Err(format!(
            "asset YAML sin conversor en v1: {ruta} tiene {} documentos (se esperaba 1 MonoBehaviour)",
            documentos.len()
        ));
    }
    let doc = &documentos[0];
    if doc.clase != 114 {
        return Err(format!(
            "asset YAML sin conversor en v1: {ruta} es de clase {} ({}), se esperaba 114 (MonoBehaviour)",
            doc.clase, doc.nombre
        ));
    }
    if doc.nombre != "MonoBehaviour" {
        return Err(format!(
            "asset YAML sin conversor en v1: {ruta} tiene clase 114 pero raíz «{}», se esperaba MonoBehaviour",
            doc.nombre
        ));
    }
    let v = &doc.valor;
    let Some(m) = v.as_mapping() else {
        return Err(format!(
            "asset YAML sin conversor en v1: {ruta}: el MonoBehaviour no parseó como mapeo"
        ));
    };

    let Some(guid_script) = campo(v, "m_Script")
        .and_then(referencia)
        .and_then(|r| r.guid)
    else {
        return Err("el asset no referencia un script".to_string());
    };
    let Some(script) = clase_de_script(&guid_script) else {
        return Err(format!(
            "script no convertido (guid {guid_script}): el asset se omite"
        ));
    };

    let name = texto_de(v, "m_Name").unwrap_or_default();

    let mut avisos = Vec::new();
    let mut campos = BTreeMap::new();
    for (k, valor) in m {
        let Some(k) = k.as_str() else { continue };
        if CLAVES_METADATOS.contains(&k) {
            continue;
        }
        match valor_json_con_refs(valor) {
            Some(j) => {
                campos.insert(k.to_string(), j);
            }
            None => avisos.push(format!("campo serializado no convertible: {k}")),
        }
    }

    let activo = ActivoDatos {
        guid: guid_fuente.to_string(),
        name,
        script,
        fields: campos.into_iter().collect(),
    };
    Ok((activo, avisos))
}

/// Como `valor_json` de escenas, pero un mapeo con clave `fileID` se
/// conserva como referencia (`$ref`) en vez de descartarse.
fn valor_json_con_refs(v: &Value) -> Option<serde_json::Value> {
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
                salida.push(valor_json_con_refs(item)?);
            }
            Some(serde_json::Value::Array(salida))
        }
        Value::Mapping(m) => {
            if m.keys().any(|k| k.as_str() == Some("fileID")) {
                return Some(json_de_referencia(v));
            }
            let mut salida = serde_json::Map::new();
            for (k, val) in m {
                let k = k.as_str()?;
                salida.insert(k.to_string(), valor_json_con_refs(val)?);
            }
            Some(serde_json::Value::Object(salida))
        }
        Value::Tagged(t) => valor_json_con_refs(&t.value),
    }
}

/// Referencia de Unity → `null` (vacía) o `{"$ref": {fileID, guid?, type}}`.
fn json_de_referencia(v: &Value) -> serde_json::Value {
    let Some(r) = referencia(v) else {
        return serde_json::json!({ "$ref": { "fileID": 0 } });
    };
    if r.file_id == 0 && r.guid.is_none() {
        return serde_json::Value::Null;
    }
    let mut interior = serde_json::Map::new();
    interior.insert("fileID".to_string(), serde_json::json!(r.file_id));
    if let Some(g) = r.guid {
        interior.insert("guid".to_string(), serde_json::Value::String(g));
    }
    interior.insert("type".to_string(), serde_json::json!(r.tipo));
    serde_json::json!({ "$ref": serde_json::Value::Object(interior) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    const GUID_SCRIPT: &str = "fef93f568759573488c04b32668200ed";
    const GUID_ASSET: &str = "c0ffee00c0ffee00c0ffee00c0ffee00";
    const GUID_OTRO: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

    /// Asset con la cabecera real de NeoFPS seguido de `campos`.
    fn asset(guid_script: &str, campos: &str) -> String {
        let mut s = String::from(
            "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!114 &11400000\nMonoBehaviour:\n",
        );
        s.push_str("  m_ObjectHideFlags: 0\n  m_PrefabParentObject: {fileID: 0}\n");
        s.push_str("  m_PrefabInternal: {fileID: 0}\n  m_GameObject: {fileID: 0}\n");
        s.push_str("  m_Enabled: 1\n  m_EditorHideFlags: 0\n");
        s.push_str("  m_Script: {fileID: 11500000, guid: ");
        s.push_str(guid_script);
        s.push_str(", type: 3}\n  m_Name: FpsSettings_Audio\n  m_EditorClassIdentifier: \n");
        s.push_str(campos);
        s
    }

    fn convertir(texto: &str) -> Result<(ActivoDatos, Vec<String>), String> {
        let clases: HashMap<&str, &str> =
            HashMap::from([(GUID_SCRIPT, "NeoFPS.FpsAudioSettings")]);
        let resolver = |g: &str| clases.get(g).map(|c| c.to_string());
        convertir_activo_datos(
            GUID_ASSET,
            "Assets/NeoFPS/Resources/FpsSettings_Audio.asset",
            texto,
            &resolver,
        )
    }

    #[test]
    fn ajustes_con_escalares() {
        let texto = asset(
            GUID_SCRIPT,
            "  m_MixerResource: NeoFpsAudioMixer\n  m_MasterVolume: 0.75\n  m_Mute: false\n  m_Canales: 8\n",
        );
        let (activo, avisos) = convertir(&texto).expect("debe convertir");
        assert!(avisos.is_empty());
        assert_eq!(activo.guid, GUID_ASSET);
        assert_eq!(activo.name, "FpsSettings_Audio");
        assert_eq!(activo.script, "NeoFPS.FpsAudioSettings");
        assert_eq!(
            serde_json::Value::Object(activo.fields.clone()),
            json!({
                "m_MixerResource": "NeoFpsAudioMixer",
                "m_MasterVolume": 0.75,
                "m_Mute": false,
                "m_Canales": 8
            })
        );
        // Ninguna clave de metadatos se cuela en fields.
        for k in CLAVES_METADATOS {
            assert!(!activo.fields.contains_key(k), "{k} no debe estar en fields");
        }
        // Orden de claves al serializar.
        let json = serde_json::to_string(&activo).unwrap();
        let pos = |k: &str| json.find(&format!("\"{k}\"")).unwrap();
        assert!(pos("guid") < pos("name"));
        assert!(pos("name") < pos("script"));
        assert!(pos("script") < pos("fields"));
    }

    #[test]
    fn referencias_se_conservan() {
        let texto = asset(
            GUID_SCRIPT,
            &format!(
                "  m_Clip: {{fileID: 11400000, guid: {GUID_OTRO}, type: 3}}\n  m_Vacio: {{fileID: 0}}\n"
            ),
        );
        let (activo, _) = convertir(&texto).expect("debe convertir");
        assert_eq!(
            activo.fields["m_Clip"],
            json!({ "$ref": { "fileID": 11400000, "guid": GUID_OTRO, "type": 3 } })
        );
        assert_eq!(activo.fields["m_Vacio"], serde_json::Value::Null);
    }

    #[test]
    fn documento_que_no_es_monobehaviour() {
        let texto = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!1 &1\nGameObject:\n  m_Name: Cubo\n";
        let err = convertir(texto).unwrap_err();
        assert!(err.starts_with("asset YAML sin conversor en v1:"), "{err}");
        assert!(err.contains("clase 1"), "{err}");

        let dos = format!("{}--- !u!114 &2\nMonoBehaviour:\n  m_Name: Otro\n", asset(GUID_SCRIPT, ""));
        let err = convertir(&dos).unwrap_err();
        assert!(err.starts_with("asset YAML sin conversor en v1:"), "{err}");
        assert!(err.contains("2 documentos"), "{err}");
    }

    #[test]
    fn script_no_resuelto() {
        let texto = asset(GUID_OTRO, "  m_Valor: 1\n");
        let err = convertir(&texto).unwrap_err();
        assert_eq!(
            err,
            format!("script no convertido (guid {GUID_OTRO}): el asset se omite")
        );
    }

    #[test]
    fn referencias_en_profundidad() {
        let texto = asset(
            GUID_SCRIPT,
            &format!(
                "  m_Config:\n    m_Velocidad: 2\n    m_Objetivo: {{fileID: 5, guid: {GUID_OTRO}, type: 3}}\n  m_Lista:\n  - {{fileID: 0}}\n  - {{fileID: 7}}\n  - m_Peso: 1\n    m_Clip: {{fileID: 8300000, guid: {GUID_OTRO}, type: 3}}\n"
            ),
        );
        let (activo, avisos) = convertir(&texto).expect("debe convertir");
        assert!(avisos.is_empty());
        assert_eq!(
            activo.fields["m_Config"],
            json!({
                "m_Velocidad": 2,
                "m_Objetivo": { "$ref": { "fileID": 5, "guid": GUID_OTRO, "type": 3 } }
            })
        );
        assert_eq!(
            activo.fields["m_Lista"],
            json!([
                null,
                { "$ref": { "fileID": 7, "type": 0 } },
                {
                    "m_Peso": 1,
                    "m_Clip": { "$ref": { "fileID": 8300000, "guid": GUID_OTRO, "type": 3 } }
                }
            ])
        );
    }
}
