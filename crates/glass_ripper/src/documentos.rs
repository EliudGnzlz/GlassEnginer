//! Partición de archivos UnityYAML multidocumento y lectores de campos.
//!
//! Un archivo de Unity (escena o prefab) es una secuencia de documentos
//! que empiezan con `--- !u!<ClassID> &<fileID>` (con ` stripped`
//! opcional). Cada documento es un mapa con una única clave raíz que
//! nombra la clase (`GameObject:`, `Transform:`…).

use serde_yaml::Value;

use crate::binario;
use crate::materiales::{deduplicar_claves, entrecomillar_guids};

/// Un documento de un archivo UnityYAML.
#[derive(Debug, Clone)]
pub struct DocumentoUnity {
    /// ClassID de Unity (1 GameObject, 4 Transform…).
    pub clase: i32,
    /// fileID local del objeto dentro del archivo.
    pub file_id: i64,
    /// Cabecera con sufijo ` stripped` (ancla de una instancia de prefab).
    pub stripped: bool,
    /// El mapa bajo la clave raíz del documento (p. ej. el valor de
    /// "GameObject"). Value::Null si el documento no parseó.
    pub valor: Value,
    /// Nombre de la clave raíz ("GameObject", "Prefab"…).
    pub nombre: String,
}

/// Referencia de Unity `{fileID: N, guid: G, type: T}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefUnity {
    /// fileID del objeto referenciado (0 = referencia nula).
    pub file_id: i64,
    /// GUID del asset externo; None si la referencia es local.
    pub guid: Option<String>,
    /// Campo `type` de Unity (0 si falta).
    pub tipo: i32,
}

/// Lee una cabecera `--- !u!<clase> &<fileID>[ stripped]`.
fn cabecera(linea: &str) -> Option<(i32, i64, bool)> {
    let resto = linea.trim_end().strip_prefix("--- !u!")?;
    let mut partes = resto.split_whitespace();
    let clase = partes.next()?.parse().ok()?;
    let file_id = partes.next()?.strip_prefix('&')?.parse().ok()?;
    let stripped = partes.next() == Some("stripped");
    Some((clase, file_id, stripped))
}

/// Parsea el cuerpo de un documento y separa la clave raíz de su valor.
fn parsear_cuerpo(cuerpo: &str) -> (String, Value) {
    let texto = entrecomillar_guids(cuerpo);
    let raiz = match serde_yaml::from_str::<Value>(&texto) {
        Ok(v) => Some(v),
        Err(e) if e.to_string().contains("duplicate entry") => {
            serde_yaml::from_str::<Value>(&deduplicar_claves(&texto).0).ok()
        }
        Err(_) => None,
    };
    match raiz {
        Some(Value::Mapping(m)) => match m.into_iter().next() {
            Some((k, v)) => (k.as_str().unwrap_or_default().to_string(), v),
            None => (String::new(), Value::Null),
        },
        _ => (String::new(), Value::Null),
    }
}

fn documento(cab: (i32, i64, bool), cuerpo: &str) -> DocumentoUnity {
    let (nombre, mut valor) = parsear_cuerpo(cuerpo);
    expandir_referencias_serializadas(&mut valor);
    DocumentoUnity {
        clase: cab.0,
        file_id: cab.1,
        stripped: cab.2,
        valor,
        nombre,
    }
}


/// Expande el registro `references` de `[SerializeReference]` de
/// UnityYAML: el documento guarda los campos como `{rid: N}` y el
/// registro `references.RefIds` trae por rid el tipo concreto
/// (`{class, ns, asm}`) y los datos. Sin expandir, el campo viajaba
/// como `{rid}` pelado y el runtime creaba la instancia vacía o
/// rechazaba el tipo abstracto: un grafo con parámetros
/// polimórficos nacía sin parámetros. La expansión deja la misma
/// forma que decodifica el ripper binario
/// (`{rid, type: {class, ns, asm}, data: {...}}`), recursiva en
/// `data` (un referenciado puede contener otros), y retira la clave
/// `references` para que no viaje como campo del script. `rid < 0`
/// o rid sin entrada en el registro es referencia nula
/// (`data: null`), como en Unity. El rid se conserva: la identidad
/// compartida (dos campos con el mismo rid = misma instancia) la
/// restaura el runtime con su caché por rid. Un ciclo de
/// referenciados se corta al tope de profundidad dejando el
/// `{rid}` sin expandir, que el runtime resuelve contra su caché
/// o deja en null con aviso: nunca recursión infinita.
fn expandir_referencias_serializadas(valor: &mut Value) {
    let Some(mapa) = valor.as_mapping_mut() else {
        return;
    };
    // Solo es registro SerializeReference si trae RefIds: un campo
    // del usuario llamado `references` sin esa forma no se toca.
    let es_registro = mapa
        .get(Value::String("references".to_string()))
        .and_then(|r| campo(r, "RefIds"))
        .is_some_and(Value::is_sequence);
    if !es_registro {
        return;
    }
    let Some(registro) = mapa.remove(Value::String("references".to_string())) else {
        return;
    };
    let mut entradas: std::collections::HashMap<i64, (Value, Value)> =
        std::collections::HashMap::new();
    if let Some(ref_ids) = campo(&registro, "RefIds").and_then(Value::as_sequence) {
        for entrada in ref_ids {
            let Some(rid) = entero_de(entrada, "rid") else {
                continue;
            };
            let tipo = campo(entrada, "type").cloned().unwrap_or(Value::Null);
            let datos = campo(entrada, "data").cloned().unwrap_or(Value::Null);
            entradas.insert(rid, (tipo, datos));
        }
    }
    if entradas.is_empty() {
        return;
    }
    expandir_valor(valor, &entradas, 0);
}

/// Tope de expansión de referenciados anidados (ciclos incluidos).
const PROF_MAX_REFERENCIADO: usize = 64;

fn expandir_valor(
    valor: &mut Value,
    entradas: &std::collections::HashMap<i64, (Value, Value)>,
    prof: usize,
) {
    match valor {
        Value::Sequence(seq) => {
            for item in seq.iter_mut() {
                expandir_valor(item, entradas, prof);
            }
        }
        Value::Mapping(mapa) => {
            // Campo referenciado: mapa con la única clave `rid`.
            if mapa.len() == 1 {
                if let Some(rid) = mapa
                    .get(Value::String("rid".to_string()))
                    .and_then(entero_valor)
                {
                    if prof >= PROF_MAX_REFERENCIADO {
                        return;
                    }
                    // rid positivo sin entrada: no es un referenciado
                    // de este documento (struct ajeno {rid} o dato
                    // corrupto); se deja intacto, no se anula.
                    if rid >= 0 && !entradas.contains_key(&rid) {
                        return;
                    }
                    let (tipo, mut datos) = if rid < 0 {
                        (Value::Null, Value::Null)
                    } else {
                        match entradas.get(&rid) {
                            Some((t, d)) => (t.clone(), d.clone()),
                            None => (Value::Null, Value::Null),
                        }
                    };
                    expandir_valor(&mut datos, entradas, prof + 1);
                    let mut sobre = serde_yaml::Mapping::new();
                    sobre.insert(
                        Value::String("rid".to_string()),
                        Value::Number(rid.into()),
                    );
                    sobre.insert(Value::String("type".to_string()), tipo);
                    sobre.insert(Value::String("data".to_string()), datos);
                    *valor = Value::Mapping(sobre);
                    return;
                }
            }
            for (_, v) in mapa.iter_mut() {
                expandir_valor(v, entradas, prof);
            }
        }
        Value::Tagged(t) => expandir_valor(&mut t.value, entradas, prof),
        _ => {}
    }
}

/// Parte un archivo UnityYAML en sus documentos, en orden de aparición.
/// Un documento que no parsea se conserva con `valor: Value::Null`.
pub fn partir_documentos(texto: &str) -> Vec<DocumentoUnity> {
    // Sin la marca BOM inicial (exportaciones de Windows), la
    // primera línea `%YAML` no casaría con el filtro de cabeceras.
    let texto = texto.trim_start_matches('\u{feff}');
    let mut docs = Vec::new();
    let mut actual: Option<((i32, i64, bool), String)> = None;
    let lineas = texto
        .lines()
        .filter(|l| !l.starts_with("%YAML") && !l.starts_with("%TAG"));
    for linea in lineas {
        if let Some(cab) = cabecera(linea) {
            if let Some((c, cuerpo)) = actual.take() {
                docs.push(documento(c, &cuerpo));
            }
            actual = Some((cab, String::new()));
        } else if let Some((_, cuerpo)) = actual.as_mut() {
            cuerpo.push_str(linea);
            cuerpo.push('\n');
        }
    }
    if let Some((c, cuerpo)) = actual {
        docs.push(documento(c, &cuerpo));
    }
    docs
}

// Lectores numéricos locales: aceptan números, textos numéricos y
// booleanos, como los de `crate::materiales`.
fn numero_de(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

fn entero_valor(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

/// Valor de `clave` en un mapa; None si no es mapa o falta la clave.
pub fn campo<'a>(v: &'a Value, clave: &str) -> Option<&'a Value> {
    v.as_mapping()?.get(Value::String(clave.to_string()))
}

/// Lee una referencia `{fileID, guid?, type?}`; un escalar (nulo) → None.
pub fn referencia(v: &Value) -> Option<RefUnity> {
    v.as_mapping()?;
    Some(RefUnity {
        file_id: entero_de(v, "fileID").unwrap_or(0),
        guid: texto_de(v, "guid").filter(|g| !g.is_empty()),
        tipo: entero_de(v, "type").map_or(0, |t| t as i32),
    })
}

/// Vector `{x, y, z}`.
pub fn vec3(v: &Value) -> Option<[f32; 3]> {
    Some([flotante(v, "x")?, flotante(v, "y")?, flotante(v, "z")?])
}

/// Cuaternión `{x, y, z, w}`.
pub fn quat(v: &Value) -> Option<[f32; 4]> {
    Some([
        flotante(v, "x")?,
        flotante(v, "y")?,
        flotante(v, "z")?,
        flotante(v, "w")?,
    ])
}

/// Color `{r, g, b, a}` (alfa 1 si falta).
pub fn color(v: &Value) -> Option<[f32; 4]> {
    Some([
        flotante(v, "r")?,
        flotante(v, "g")?,
        flotante(v, "b")?,
        flotante(v, "a").unwrap_or(1.0),
    ])
}

/// Número en coma flotante bajo `clave`.
pub fn flotante(v: &Value, clave: &str) -> Option<f32> {
    campo(v, clave).and_then(numero_de).map(|f| f as f32)
}

/// Entero bajo `clave`.
pub fn entero_de(v: &Value, clave: &str) -> Option<i64> {
    campo(v, clave).and_then(entero_valor)
}

/// Booleano de Unity: número != 0 o `true`; ausente = false.
pub fn booleano(v: &Value, clave: &str) -> bool {
    campo(v, clave).is_some_and(|x| match x {
        Value::Bool(b) => *b,
        Value::String(s) if s.trim().eq_ignore_ascii_case("true") => true,
        otro => numero_de(otro).is_some_and(|n| n != 0.0),
    })
}

/// Texto bajo `clave` (los números y booleanos se pasan a texto).
pub fn texto_de(v: &Value, clave: &str) -> Option<String> {
    match campo(v, clave)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Decodifica un asset serializado de Unity a documentos: YAML (UTF-8 o
/// Windows-1252) vía el parser existente, o binario SerializedFile vía
/// `binario.rs`.
pub fn documentos_de_bytes(bytes: &[u8]) -> Result<Vec<DocumentoUnity>, String> {
    let sin_bom = quitar_bom(bytes);
    if sin_bom.starts_with(b"%YAML") {
        let texto = decodificar_texto(bytes);
        return Ok(partir_documentos(&texto));
    }
    if binario::es_serialized_file(bytes) {
        return binario::documentos_binarios(bytes);
    }
    if parece_serialized_file(bytes) {
        // Cabecera con forma de SerializedFile (p.ej. versión no soportada):
        // delegamos para obtener el error claro en vez de tratarlo como texto.
        return binario::documentos_binarios(bytes);
    }
    let texto = decodificar_texto(bytes);
    Ok(partir_documentos(&texto))
}

fn quitar_bom(bytes: &[u8]) -> &[u8] {
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        &bytes[3..]
    } else {
        bytes
    }
}

/// Detecta una cabecera con forma de SerializedFile aunque la versión no esté
/// soportada, para devolver un error claro en lugar de intentar decodificar
/// binario como texto.
fn parece_serialized_file(bytes: &[u8]) -> bool {
    if bytes.len() < 20 {
        return false;
    }
    let version = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if !(1..=999).contains(&version) {
        return false;
    }
    let len = bytes.len() as u64;
    if version >= 22 {
        if bytes.len() < 48 {
            return false;
        }
        let mut a = [0u8; 8];
        a.copy_from_slice(&bytes[16..24]);
        let meta = i64::from_be_bytes(a);
        a.copy_from_slice(&bytes[24..32]);
        let file = i64::from_be_bytes(a);
        a.copy_from_slice(&bytes[32..40]);
        let data = i64::from_be_bytes(a);
        meta >= 0
            && file >= 0
            && data >= 0
            && (meta as u64) <= len
            && (data as u64) <= len
            && (data as u64) >= 48
    } else {
        let meta = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as u64;
        let file = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as u64;
        let data = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as u64;
        (file == len || data <= len) && data >= 20 && meta <= len
    }
}

fn decodificar_texto(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let mut salida = String::with_capacity(bytes.len());
            for &b in bytes {
                salida.push(byte_win1252(b));
            }
            salida
        }
    }
}

/// Tabla mínima Windows-1252 para 0x80..0x9F; los bytes no definidos se
/// sustituyen por U+FFFD para no introducir caracteres de control en YAML.
fn byte_win1252(b: u8) -> char {
    match b {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        0x00..=0x7F => b as char,
        _ => '\u{FFFD}',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &3057725258070210309
GameObject:
  m_ObjectHideFlags: 0
  m_Component:
  - component: {fileID: 11}
  - component: {fileID: 12}
  - component: {fileID: 13}
  m_Layer: 0
  m_Name: Caja
  m_IsActive: 1
--- !u!4 &11
Transform:
  m_GameObject: {fileID: 3057725258070210309}
  m_LocalPosition: {x: 1, y: 2, z: 3}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
--- !u!33 &12
MeshFilter:
  m_GameObject: {fileID: 3057725258070210309}
  m_Mesh: {fileID: 4300000, guid: 12345678901234567890123456789012, type: 3}
--- !u!23 &13
MeshRenderer:
  m_GameObject: {fileID: 3057725258070210309}
  m_Enabled: 1
"#;

    fn casi(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn parte_mini_prefab() {
        let docs = partir_documentos(MINI);
        assert_eq!(docs.len(), 4);
        let clases: Vec<i32> = docs.iter().map(|d| d.clase).collect();
        assert_eq!(clases, vec![1, 4, 33, 23]);
        assert_eq!(docs[0].file_id, 3_057_725_258_070_210_309);
        assert_eq!(docs[3].file_id, 13);
        assert!(docs.iter().all(|d| !d.stripped));
        assert_eq!(docs[0].nombre, "GameObject");
        assert_eq!(texto_de(&docs[0].valor, "m_Name").as_deref(), Some("Caja"));
        assert!(booleano(&docs[0].valor, "m_IsActive"));
        let malla = campo(&docs[2].valor, "m_Mesh").and_then(referencia).unwrap();
        assert_eq!(malla.file_id, 4_300_000);
        assert_eq!(
            malla.guid.as_deref(),
            Some("12345678901234567890123456789012")
        );
        assert_eq!(malla.tipo, 3);
    }


    #[test]
    fn expande_referencias_serializadas() {
        // Grafo tipo Unity: parámetros polimórficos [SerializeReference]
        // como {rid} + registro references.RefIds con tipo y datos.
        let texto = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!114 &100\nMonoBehaviour:\n  m_Name: Grafo\n  m_Parametros:\n  - rid: 11\n  - rid: 12\n  - rid: -2\n  - rid: 99\n  m_Compartido: {rid: 11}\n  references:\n    version: 2\n    RefIds:\n    - rid: 11\n      type: {class: ParametroVector, ns: Juego.Grafo, asm: Assembly-CSharp}\n      data:\n        m_Nombre: blinkTarget\n        m_Valor: {x: 1, y: 2, z: 3}\n        m_Hijo: {rid: 12}\n    - rid: 12\n      type: {class: ParametroTrigger, ns: Juego.Grafo, asm: Assembly-CSharp}\n      data:\n        m_Nombre: blink\n";
        let docs = partir_documentos(texto);
        assert_eq!(docs.len(), 1);
        let v = &docs[0].valor;
        // El registro no viaja como campo.
        assert!(campo(v, "references").is_none());
        let params = campo(v, "m_Parametros")
            .and_then(Value::as_sequence)
            .unwrap();
        assert_eq!(params.len(), 4);
        // Vector expandido con tipo y datos, hijo anidado expandido.
        let p0 = &params[0];
        assert_eq!(entero_de(p0, "rid"), Some(11));
        assert_eq!(
            campo(p0, "type").and_then(|t| texto_de(t, "class")).as_deref(),
            Some("ParametroVector")
        );
        let datos = campo(p0, "data").unwrap();
        assert_eq!(texto_de(datos, "m_Nombre").as_deref(), Some("blinkTarget"));
        assert_eq!(
            campo(datos, "m_Valor").and_then(vec3),
            Some([1.0, 2.0, 3.0])
        );
        let hijo = campo(datos, "m_Hijo").unwrap();
        assert_eq!(
            campo(hijo, "type").and_then(|t| texto_de(t, "class")).as_deref(),
            Some("ParametroTrigger")
        );
        // rid -2: referencia nula explícita. Rid positivo sin
        // entrada: intacto (struct ajeno {rid}, no se anula).
        assert!(campo(&params[2], "data").is_some_and(Value::is_null));
        assert_eq!(entero_de(&params[3], "rid"), Some(99));
        assert!(campo(&params[3], "data").is_none());
        // Compartido: mismo rid conservado para la identidad runtime.
        assert_eq!(
            campo(v, "m_Compartido").and_then(|c| entero_de(c, "rid")),
            Some(11)
        );
    }

    #[test]
    fn referencias_ciclicas_no_cuelgan() {
        let texto = "--- !u!114 &100\nMonoBehaviour:\n  m_Raiz: {rid: 1}\n  references:\n    version: 2\n    RefIds:\n    - rid: 1\n      type: {class: Nodo, ns: Juego, asm: Assembly-CSharp}\n      data:\n        m_Siguiente: {rid: 1}\n";
        let docs = partir_documentos(texto);
        assert_eq!(docs.len(), 1);
        assert!(campo(&docs[0].valor, "m_Raiz").is_some());
    }

    #[test]
    fn documento_stripped() {
        let texto = "--- !u!4 &77 stripped\nTransform:\n  m_PrefabInstance: {fileID: 5}\n";
        let docs = partir_documentos(texto);
        assert_eq!(docs.len(), 1);
        assert!(docs[0].stripped);
        assert_eq!(docs[0].clase, 4);
        assert_eq!(docs[0].file_id, 77);
        let r = campo(&docs[0].valor, "m_PrefabInstance").and_then(referencia).unwrap();
        assert_eq!(r.file_id, 5);
        assert!(r.guid.is_none());
    }

    #[test]
    fn tolera_claves_duplicadas() {
        let texto = "--- !u!1 &10\nGameObject:\n  m_Name: A\n  m_Name: B\n";
        let docs = partir_documentos(texto);
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].nombre, "GameObject");
        assert!(!docs[0].valor.is_null());
    }

    #[test]
    fn referencias_y_vectores() {
        let v: Value = serde_yaml::from_str(
            "a: {fileID: 7}\nb: {fileID: 9, guid: abcdef0123456789abcdef0123456789, type: 2}\nc: \np: {x: 1, y: 2.5, z: -3}\nq: {x: 0, y: 0, z: 0, w: 1}\nk: {r: 1, g: 0.5, b: 0.25, a: 1}\n",
        )
        .unwrap();
        let a = campo(&v, "a").and_then(referencia).unwrap();
        assert_eq!((a.file_id, a.guid.clone(), a.tipo), (7, None, 0));
        let b = campo(&v, "b").and_then(referencia).unwrap();
        assert_eq!(b.guid.as_deref(), Some("abcdef0123456789abcdef0123456789"));
        assert_eq!(b.tipo, 2);
        assert!(campo(&v, "c").and_then(referencia).is_none());
        let p = campo(&v, "p").and_then(vec3).unwrap();
        assert!(casi(p[0], 1.0) && casi(p[1], 2.5) && casi(p[2], -3.0));
        let q = campo(&v, "q").and_then(quat).unwrap();
        assert!(casi(q[3], 1.0));
        let k = campo(&v, "k").and_then(color).unwrap();
        assert!(casi(k[1], 0.5) && casi(k[2], 0.25));
    }
}
