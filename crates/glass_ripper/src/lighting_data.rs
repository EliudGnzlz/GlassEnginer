//! Censo de `LightingData.asset` de Unity (clase 1120, LightingDataAsset).
//!
//! Unity guarda los lightmaps horneados de una escena fuera del YAML de
//! la escena: el `LightmapSettings` solo referencia el LightingData, y
//! dentro de él viven la lista de atlas (`m_Lightmaps`, PPtr a los EXR),
//! los datos por renderer (`m_LightmappedRendererData`: índice de atlas
//! y scale/offset `lightmapST` sobre la UV2) y la identidad de cada
//! renderer en la escena (`m_LightmappedRendererDataIDs`:
//! `targetPrefab` = fileID de la PrefabInstance en la escena,
//! `targetObject` = fileID del objeto dentro del prefab fuente).
//!
//! Este módulo censa (el decodificador EXR vive en `crate::exr`): decodifica el SerializedFile con el lector
//! general (`binario::documentos_binarios`, type tree incluido, así que
//! vale para cualquier versión de Unity que traiga type tree) y extrae
//! esas listas como datos tipados. No muestrea nada: para dibujar los
//! lightmaps importados faltan el decodificador EXR, la UV2 por vértice
//! (que en los FBX con `generateSecondaryUV` ni siquiera viene en el
//! archivo: la generó Unity al importar) y un muestreo por UV2+ST en el
//! renderer, que hoy solo conoce su atlas propio por proyección planar.

use serde::Serialize;
use serde_yaml::Value;

use crate::binario;
use crate::documentos::DocumentoUnity;

/// ClassID de LightingDataAsset en Unity.
pub const CLASE_LIGHTING_DATA: i32 = 1120;
/// ClassID de LightProbes en Unity (objeto compañero en el mismo asset).
pub const CLASE_LIGHT_PROBES: i32 = 258;

/// Un atlas de lightmap referenciado por el LightingData.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LightmapAtlas {
    /// GUID del EXR de color (`m_Lightmap`); None si la referencia es nula.
    pub guid: Option<String>,
    /// GUID del EXR direccional (`m_DirLightmap`), si el bake lo trajo.
    pub guid_direccional: Option<String>,
    /// GUID del EXR de shadowmask (`m_ShadowMask`), si lo hay.
    pub guid_shadowmask: Option<String>,
}

/// Datos de lightmap de un renderer horneado (`RendererData`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RendererLightmap {
    /// Índice en la lista de atlas (`lightmapIndex`; 65535 = sin lightmap).
    pub indice_atlas: u16,
    /// Scale/offset sobre la UV2: uv_atlas = uv2 * xy + zw (`lightmapST`).
    pub st: [f32; 4],
    /// GUID de la malla UV alternativa (`uvMesh`) si Unity la guardó;
    /// en la práctica viene nula y la UV2 vive en la malla importada.
    pub uv_mesh_guid: Option<String>,
}

/// Identidad de un renderer horneado dentro de la escena
/// (`SceneObjectIdentifier`, en el mismo orden que `RendererLightmap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct IdRendererEscena {
    /// fileID del objeto dentro del prefab fuente (0 si es de la escena).
    pub target_object: i64,
    /// fileID de la PrefabInstance en la escena (0 si no viene de prefab).
    pub target_prefab: i64,
}

/// Censo completo de un LightingData.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CensoLightingData {
    /// `m_Name` del asset (p. ej. "LightingData").
    pub nombre: String,
    /// GUID de la escena dueña (`m_Scene`).
    pub escena_guid: Option<String>,
    /// `m_LightmapsMode` (0 = NonDirectional, 1 = CombinedDirectional…).
    pub modo: i64,
    /// Atlas en orden: el índice de `RendererLightmap` apunta aquí.
    pub atlas: Vec<LightmapAtlas>,
    /// Un `RendererData` por renderer horneado.
    pub renderers: Vec<RendererLightmap>,
    /// Identidad en escena de cada renderer, mismo orden y longitud.
    pub ids: Vec<IdRendererEscena>,
    /// Luces con salida de bake (`m_Lights` / `m_LightBakingOutputs`).
    pub luces: usize,
    /// GUIDs de los cubemaps de reflection probes horneados.
    pub reflection_probes_guid: Vec<Option<String>>,
    /// Reflection probes identificados en la escena
    /// (`m_BakedReflectionProbes`; puede diferir en 1 del nº de cubemaps
    /// si la escena trae la sonda por defecto).
    pub reflection_probes_escena: usize,
    /// Si el asset trae también el objeto LightProbes (clase 258).
    pub trae_light_probes: bool,
}

fn campo<'a>(valor: &'a Value, nombre: &str) -> Option<&'a Value> {
    valor.as_mapping()?.get(Value::String(nombre.to_string()))
}

fn secuencia<'a>(valor: &'a Value, nombre: &str) -> &'a [Value] {
    match campo(valor, nombre) {
        Some(Value::Sequence(s)) => s,
        _ => &[],
    }
}

fn entero(valor: &Value, nombre: &str) -> i64 {
    campo(valor, nombre).and_then(Value::as_i64).unwrap_or(0)
}

fn flotante(valor: &Value, nombre: &str) -> f32 {
    campo(valor, nombre)
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32
}

/// GUID de un PPtr `{fileID, guid, type}`; None si es nulo o local.
fn guid_pptr(valor: Option<&Value>) -> Option<String> {
    let valor = valor?;
    if entero(valor, "fileID") == 0 {
        return None;
    }
    campo(valor, "guid")?.as_str().map(str::to_string)
}

/// Extrae el censo de los documentos ya decodificados de un asset.
/// Devuelve None si ningún documento es un LightingDataAsset.
pub fn censar_documentos(docs: &[DocumentoUnity]) -> Option<CensoLightingData> {
    let doc = docs.iter().find(|d| d.clase == CLASE_LIGHTING_DATA)?;
    let v = &doc.valor;
    let atlas = secuencia(v, "m_Lightmaps")
        .iter()
        .map(|lm| LightmapAtlas {
            guid: guid_pptr(campo(lm, "m_Lightmap")),
            guid_direccional: guid_pptr(campo(lm, "m_DirLightmap")),
            guid_shadowmask: guid_pptr(campo(lm, "m_ShadowMask")),
        })
        .collect();
    let renderers = secuencia(v, "m_LightmappedRendererData")
        .iter()
        .map(|r| {
            let st = campo(r, "lightmapST").cloned().unwrap_or(Value::Null);
            RendererLightmap {
                indice_atlas: entero(r, "lightmapIndex") as u16,
                st: [
                    flotante(&st, "x"),
                    flotante(&st, "y"),
                    flotante(&st, "z"),
                    flotante(&st, "w"),
                ],
                uv_mesh_guid: guid_pptr(campo(r, "uvMesh")),
            }
        })
        .collect();
    let ids = secuencia(v, "m_LightmappedRendererDataIDs")
        .iter()
        .map(|i| IdRendererEscena {
            target_object: entero(i, "targetObject"),
            target_prefab: entero(i, "targetPrefab"),
        })
        .collect();
    Some(CensoLightingData {
        nombre: campo(v, "m_Name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        escena_guid: guid_pptr(campo(v, "m_Scene")),
        modo: entero(v, "m_LightmapsMode"),
        atlas,
        renderers,
        ids,
        luces: secuencia(v, "m_Lights").len(),
        reflection_probes_guid: secuencia(v, "m_BakedReflectionProbeCubemaps")
            .iter()
            .map(|p| guid_pptr(Some(p)))
            .collect(),
        reflection_probes_escena: secuencia(v, "m_BakedReflectionProbes").len(),
        trae_light_probes: docs.iter().any(|d| d.clase == CLASE_LIGHT_PROBES),
    })
}

/// Censa los bytes de un `LightingData.asset` binario. None si el
/// archivo no contiene un LightingDataAsset; Err si no decodifica.
pub fn censar_lighting_data(bytes: &[u8]) -> Result<Option<CensoLightingData>, String> {
    let docs = binario::documentos_binarios(bytes)?;
    Ok(censar_documentos(&docs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_yaml::Mapping;

    fn mapa(pares: &[(&str, Value)]) -> Value {
        let mut m = Mapping::new();
        for (k, v) in pares {
            m.insert(Value::String(k.to_string()), v.clone());
        }
        Value::Mapping(m)
    }

    fn pptr(file_id: i64, guid: Option<&str>) -> Value {
        let mut pares = vec![("fileID", Value::Number(file_id.into()))];
        if let Some(g) = guid {
            pares.push(("guid", Value::String(g.to_string())));
            pares.push(("type", Value::Number(3.into())));
        }
        mapa(&pares)
    }

    #[test]
    fn censo_desde_documentos() {
        let valor = mapa(&[
            ("m_Name", Value::String("LightingData".into())),
            ("m_Scene", pptr(102900000, Some("escena-guid"))),
            ("m_LightmapsMode", Value::Number(0.into())),
            (
                "m_Lightmaps",
                Value::Sequence(vec![mapa(&[
                    ("m_Lightmap", pptr(2800000, Some("lm0"))),
                    ("m_DirLightmap", pptr(0, None)),
                    ("m_ShadowMask", pptr(0, None)),
                ])]),
            ),
            (
                "m_LightmappedRendererData",
                Value::Sequence(vec![mapa(&[
                    ("uvMesh", pptr(0, None)),
                    ("lightmapIndex", Value::Number(0.into())),
                    (
                        "lightmapST",
                        mapa(&[
                            ("x", Value::Number(0.5.into())),
                            ("y", Value::Number(0.5.into())),
                            ("z", Value::Number(0.25.into())),
                            ("w", Value::Number(0.125.into())),
                        ]),
                    ),
                ])]),
            ),
            (
                "m_LightmappedRendererDataIDs",
                Value::Sequence(vec![mapa(&[
                    ("targetObject", Value::Number(1234567890123i64.into())),
                    ("targetPrefab", Value::Number(481714226.into())),
                ])]),
            ),
            ("m_Lights", Value::Sequence(vec![Value::Null])),
            (
                "m_BakedReflectionProbeCubemaps",
                Value::Sequence(vec![pptr(8900000, Some("rp0"))]),
            ),
            ("m_BakedReflectionProbes", Value::Sequence(vec![])),
        ]);
        let docs = vec![
            DocumentoUnity {
                clase: CLASE_LIGHT_PROBES,
                file_id: 25800002,
                stripped: false,
                valor: Value::Null,
                nombre: "LightProbes".into(),
            },
            DocumentoUnity {
                clase: CLASE_LIGHTING_DATA,
                file_id: 112000000,
                stripped: false,
                valor,
                nombre: "LightingDataAsset".into(),
            },
        ];
        let c = censar_documentos(&docs).expect("debe censar");
        assert_eq!(c.nombre, "LightingData");
        assert_eq!(c.escena_guid.as_deref(), Some("escena-guid"));
        assert_eq!(c.atlas.len(), 1);
        assert_eq!(c.atlas[0].guid.as_deref(), Some("lm0"));
        assert_eq!(c.atlas[0].guid_direccional, None);
        assert_eq!(c.renderers.len(), 1);
        assert_eq!(c.renderers[0].indice_atlas, 0);
        assert_eq!(c.renderers[0].st, [0.5, 0.5, 0.25, 0.125]);
        assert_eq!(c.renderers[0].uv_mesh_guid, None);
        assert_eq!(c.ids[0].target_prefab, 481714226);
        assert_eq!(c.ids[0].target_object, 1234567890123);
        assert_eq!(c.luces, 1);
        assert_eq!(c.reflection_probes_guid[0].as_deref(), Some("rp0"));
        assert!(c.trae_light_probes);
    }

    #[test]
    fn sin_lighting_data_devuelve_none() {
        assert!(censar_documentos(&[]).is_none());
    }
}
