//! Resolución de vínculos con la librería (R4-B, R0 §7.3) y desacoplado
//! (§7.4). Un vínculo es un `.graph.json` de proyecto con `format_version: 2`
//! y un campo `link` que apunta a un grafo de `assets/engine/shader_graphs/`
//! con overrides de propiedades y de `graph_settings`. La resolución carga
//! el origen, aplica los overrides y devuelve el grafo con el nombre del
//! vínculo y `link: None`.
use super::*;
use std::hash::{Hash, Hasher};
use std::path::Path;

impl ShaderGraph {
    /// Resuelve el vínculo contra la librería del repo. Sin `link`, devuelve
    /// el grafo tal cual y sin avisos.
    pub fn resolve_link(&self) -> Result<(ShaderGraph, Vec<GraphWarning>), GraphLoadError> {
        self.resolve_link_en(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/engine/shader_graphs"),
        )
    }

    /// Como `resolve_link`, contra un directorio de librería dado (los tests
    /// usan uno temporal para no depender del árbol real).
    pub fn resolve_link_en(
        &self,
        dir: &Path,
    ) -> Result<(ShaderGraph, Vec<GraphWarning>), GraphLoadError> {
        let Some(link) = &self.link else {
            return Ok((self.clone(), Vec::new()));
        };
        let path = dir.join(format!("{}.graph.json", link.library));
        let text = std::fs::read_to_string(&path)?;
        let mut graph = ShaderGraph::from_json(&text)?;
        if graph.link.is_some() {
            return Err(GraphError::LinkAnidado.into());
        }
        let mut warnings = Vec::new();
        for (name, value) in &link.overrides.properties {
            if let Some(prop) = graph.properties.iter_mut().find(|p| p.name == *name) {
                if !apply_property_override(prop, value) {
                    warnings.push(GraphWarning::InvalidPropertyOverride { name: name.clone() });
                }
            } else {
                warnings.push(GraphWarning::UnknownPropertyOverride { name: name.clone() });
            }
        }
        if let Some(settings) = &link.overrides.graph_settings {
            apply_settings_overrides(&mut graph.graph_settings, settings, &mut warnings);
        }
        graph.name = self.name.clone();
        graph.link = None;
        graph.detached_from = None;
        graph.format_version = 2;
        Ok((graph, warnings))
    }

    /// Desacopla el vínculo: resuelve y anota el origen con su hash
    /// (informativo, §7.4). Sin `link`, devuelve el grafo tal cual.
    pub fn detach_link(&self) -> Result<ShaderGraph, GraphLoadError> {
        self.detach_link_en(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/engine/shader_graphs"),
        )
    }

    /// Como `detach_link`, contra un directorio de librería dado.
    pub fn detach_link_en(&self, dir: &Path) -> Result<ShaderGraph, GraphLoadError> {
        let Some(link) = &self.link else {
            return Ok(self.clone());
        };
        let (mut graph, _warnings) = self.resolve_link_en(dir)?;
        let path = dir.join(format!("{}.graph.json", link.library));
        let text = std::fs::read_to_string(&path)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        graph.detached_from = Some(DetachedFrom {
            library: link.library.clone(),
            hash: format!("{:016x}", hasher.finish()),
        });
        Ok(graph)
    }
}

/// Sustituye el valor por defecto de una propiedad por el del override. El
/// valor JSON va en la forma etiquetada de `PropertyValue` (`{"Float": 1.0}`,
/// `{"Color": [...]}`); un valor que no encaje en el tipo declarado no se
/// aplica y el llamador avisa (`InvalidPropertyOverride`).
fn apply_property_override(prop: &mut PropertyDef, value: &serde_json::Value) -> bool {
    let Ok(mut json) = serde_json::to_value(&*prop) else {
        return false;
    };
    let Some(map) = json.as_object_mut() else {
        return false;
    };
    if !map.contains_key("default") {
        return false;
    }
    map.insert("default".to_string(), value.clone());
    match serde_json::from_value::<PropertyDef>(json) {
        Ok(new_prop) => {
            *prop = new_prop;
            true
        }
        Err(_) => false,
    }
}

/// Sustituye los campos de `graph_settings` que el override nombra. Una
/// clave desconocida —o `output_kind`, que no se puede sobrescribir sin
/// desacoplar— se ignora con aviso; un valor con tipo incorrecto deja el
/// campo como estaba (la deserialización del struct completo falla y no se
/// aplica nada).
fn apply_settings_overrides(
    settings: &mut GraphSettings,
    overrides: &serde_json::Value,
    warnings: &mut Vec<GraphWarning>,
) {
    let Ok(mut value) = serde_json::to_value(&*settings) else {
        return;
    };
    let Some(map) = value.as_object_mut() else {
        return;
    };
    let Some(ov) = overrides.as_object() else {
        return;
    };
    for (key, val) in ov {
        if key == "output_kind" || !map.contains_key(key) {
            warnings.push(GraphWarning::UnknownSettingsOverride { key: key.to_string() });
            continue;
        }
        map.insert(key.to_string(), val.clone());
    }
    if let Ok(new_settings) = serde_json::from_value::<GraphSettings>(value) {
        *settings = new_settings;
    }
}
