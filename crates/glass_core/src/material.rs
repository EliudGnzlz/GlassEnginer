//! Formato del activo de material (v2): `MaterialData`, el shader
//! efectivo de una entidad y su resolución. La GPU que consume estos
//! campos vive en glass_renderer/glass_app; aquí solo hay datos.

use crate::scene::MeshData;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use crate::shader_graph::{PropertyDef, PropertyKind, PropertyValue};

/// Definiciones canónicas de las 9 propiedades PBR de un material, con
/// sus metadatos (etiqueta, rango, HDR, tooltip) al estilo de las
/// `PropertyDef` de los grafos. Es la única fuente de verdad de nombres,
/// tipos y defaults: los nombres coinciden exactamente con los campos
/// (serde) de `MaterialData` y los defaults con `MaterialData::default`.
pub fn defs_propiedades_pbr() -> Vec<PropertyDef> {
    vec![
        PropertyDef {
            name: "albedo".to_string(),
            kind: PropertyKind::Color,
            default: PropertyValue::Color([1.0, 1.0, 1.0, 1.0]),
            label: Some("Albedo".to_string()),
            min: None,
            max: None,
            hdr: false,
            tooltip: Some(
                "Color base del material; el canal alfa es la opacidad.".to_string(),
            ),
        },
        PropertyDef {
            name: "texture".to_string(),
            kind: PropertyKind::Texture2D,
            default: PropertyValue::Texture(String::new()),
            label: Some("Textura".to_string()),
            min: None,
            max: None,
            hdr: false,
            tooltip: Some(
                "Textura base (ruta relativa a assets/; vacío = blanco 1×1).".to_string(),
            ),
        },
        PropertyDef {
            name: "metallic".to_string(),
            kind: PropertyKind::Float,
            default: PropertyValue::Float(0.0),
            label: Some("Metálico".to_string()),
            min: Some(0.0),
            max: Some(1.0),
            hdr: false,
            tooltip: Some("Grado de metalicidad de la superficie (0..1).".to_string()),
        },
        PropertyDef {
            name: "roughness".to_string(),
            kind: PropertyKind::Float,
            default: PropertyValue::Float(0.9),
            label: Some("Rugosidad".to_string()),
            min: Some(0.0),
            max: Some(1.0),
            hdr: false,
            tooltip: Some("Rugosidad de la superficie (0..1).".to_string()),
        },
        PropertyDef {
            name: "emissive".to_string(),
            kind: PropertyKind::Vec3,
            default: PropertyValue::Vec3([0.0, 0.0, 0.0]),
            label: Some("Emisivo".to_string()),
            min: Some(0.0),
            max: None,
            hdr: true,
            tooltip: Some(
                "Color emisivo (HDR): se suma × intensidad y alimenta el bloom.".to_string(),
            ),
        },
        PropertyDef {
            name: "emissive_intensity".to_string(),
            kind: PropertyKind::Float,
            default: PropertyValue::Float(0.0),
            label: Some("Intensidad emisiva".to_string()),
            min: Some(0.0),
            max: None,
            hdr: false,
            tooltip: Some("Multiplicador del color emisivo (sin máximo).".to_string()),
        },
        PropertyDef {
            name: "tiling".to_string(),
            kind: PropertyKind::Vec2,
            default: PropertyValue::Vec2([1.0, 1.0]),
            label: Some("Repetición".to_string()),
            min: None,
            max: None,
            hdr: false,
            tooltip: Some("Repeticiones de la UV por eje.".to_string()),
        },
        PropertyDef {
            name: "offset".to_string(),
            kind: PropertyKind::Vec2,
            default: PropertyValue::Vec2([0.0, 0.0]),
            label: Some("Desplazamiento".to_string()),
            min: None,
            max: None,
            hdr: false,
            tooltip: Some("Desplazamiento de la UV por eje.".to_string()),
        },
        PropertyDef {
            name: "transparent".to_string(),
            kind: PropertyKind::Bool,
            default: PropertyValue::Bool(false),
            label: Some("Transparente".to_string()),
            min: None,
            max: None,
            hdr: false,
            tooltip: Some(
                "Activa el pipeline transparente (mezcla por alfa, sin escritura de profundidad)."
                    .to_string(),
            ),
        },
    ]
}

/// Activo de material estilo Unity (Canvas no: materiales 3D,
/// bloque «Materiales v1/v2»): vive en
/// `assets/materials/<nombre>.material.json` y una entidad lo
/// referencia con `MeshData.material`. Sustituye por completo a
/// los parámetros por defecto (y a los del glTF) de la entidad.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialData {
    /// Color albedo (rgba); la componente a es la opacidad.
    #[serde(default = "default_material_albedo")]
    pub albedo: [f32; 4],
    /// Textura base: ruta relativa a `assets/` ("" = sin textura,
    /// se muestrea el blanco 1×1).
    #[serde(default)]
    pub texture: String,
    #[serde(default)]
    pub metallic: f32,
    /// 0.9 mate tipo Unity cuando no hay material (el histórico
    /// 0.45 daba mancha arcoíris especular+IBL en planos grandes).
    #[serde(default = "default_material_roughness")]
    pub roughness: f32,
    /// Color emisivo (rgb); se suma tal cual × intensidad (HDR:
    /// con intensidad > 1 alimenta el bloom del post-procesado).
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default)]
    pub emissive_intensity: f32,
    /// Repeticiones de la UV (tiling de Unity).
    #[serde(default = "default_material_tiling")]
    pub tiling: [f32; 2],
    /// Desplazamiento de la UV.
    #[serde(default)]
    pub offset: [f32; 2],
    /// true = pipeline transparente (mezcla por alfa, sin
    /// escritura de profundidad).
    #[serde(default)]
    pub transparent: bool,

    /// Shader efectivo del activo: "pbr" o "graph:<nombre>".
    #[serde(default = "default_material_shader")]
    pub shader: String,
    /// Activo base del que es variante (la resolución de variantes
    /// es otro paquete; aquí solo se guarda el formato).
    #[serde(default)]
    pub variant_of: Option<String>,
    /// Sobrescrituras de la variante.
    #[serde(default)]
    pub variant_overrides: Option<serde_json::Map<String, serde_json::Value>>,
    /// Valores de las propiedades cuando `shader` es de grafo.
    #[serde(default)]
    pub shader_properties: HashMap<String, serde_json::Value>,

    /// Mapa normal y su escala.
    #[serde(default)]
    pub normal_texture: String,
    #[serde(default = "default_material_normal_scale")]
    pub normal_scale: f32,
    /// Mapa metálico-rugosidad combinado.
    #[serde(default)]
    pub metallic_roughness_texture: String,
    /// Mapa de oclusión y su fuerza.
    #[serde(default)]
    pub occlusion_texture: String,
    #[serde(default = "default_material_occlusion_strength")]
    pub occlusion_strength: f32,
    /// Mapa emisivo.
    #[serde(default)]
    pub emissive_texture: String,

    /// Opciones de superficie.
    #[serde(default)]
    pub alpha_clip: bool,
    #[serde(default = "default_material_alpha_cutoff")]
    pub alpha_cutoff: f32,
    #[serde(default = "default_material_cull")]
    pub cull: String,
    #[serde(default = "default_material_blend")]
    pub blend_mode: String,
    #[serde(default = "default_material_preserve_specular")]
    pub preserve_specular: bool,
    #[serde(default = "default_material_receive_shadows")]
    pub receive_shadows: bool,
    #[serde(default = "default_material_render_queue")]
    pub render_queue: i32,
    #[serde(default = "default_material_specular_highlights")]
    pub specular_highlights: bool,
    #[serde(default = "default_material_env_reflections")]
    pub env_reflections: bool,

    /// Skybox (shader Unity `Skybox/Procedural`, fileID 106): tipo de
    /// skybox del activo. "" = material normal (no skybox);
    /// "procedural" = se dibuja como fondo de la vista de juego cuando
    /// la cámara limpia con ClearFlags Skybox y la escena lo declara
    /// en `AmbientComponent.skybox_material`; "unsupported" = otro
    /// `Skybox/*` de Unity sin equivalente todavía (declarado en el
    /// aviso de importación, no se dibuja).
    #[serde(default)]
    pub skybox_kind: String,
    /// `_SkyTint` de Unity (rgb lineal): tiñe la dispersión Rayleigh.
    #[serde(default = "default_skybox_tint")]
    pub skybox_tint: [f32; 3],
    /// `_GroundColor` de Unity (rgb lineal): color bajo el horizonte.
    #[serde(default = "default_skybox_ground")]
    pub skybox_ground: [f32; 3],
    /// `_Exposure` de Unity: multiplicador HDR del cielo.
    #[serde(default = "default_skybox_exposure")]
    pub skybox_exposure: f32,
    /// `_AtmosphereThickness` de Unity (0..5): densidad Rayleigh.
    #[serde(default = "default_skybox_atmosphere")]
    pub skybox_atmosphere: f32,
    /// `_SunDisk` de Unity: 0 None, 1 Simple, 2 High Quality.
    #[serde(default = "default_skybox_sun_disk")]
    pub skybox_sun_disk: i32,
    /// `_SunSize` de Unity (0..1).
    #[serde(default = "default_skybox_sun_size")]
    pub skybox_sun_size: f32,
    /// `_SunSizeConvergence` de Unity (1..10, solo High Quality).
    #[serde(default = "default_skybox_sun_convergence")]
    pub skybox_sun_convergence: f32,
}

/// Albedo por defecto: blanco opaco.
fn default_material_albedo() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

/// Rugosidad por defecto mate tipo Unity (0.9).
fn default_material_roughness() -> f32 {
    0.9
}

/// Tiling por defecto: sin repetición.
fn default_material_tiling() -> [f32; 2] {
    [1.0, 1.0]
}

/// Shader por defecto.
fn default_material_shader() -> String {
    "pbr".to_string()
}

/// Escala normal por defecto.
fn default_material_normal_scale() -> f32 {
    1.0
}

/// Fuerza de oclusión por defecto.
fn default_material_occlusion_strength() -> f32 {
    1.0
}

/// Corte de alfa por defecto.
fn default_material_alpha_cutoff() -> f32 {
    0.5
}

/// Culling por defecto.
fn default_material_cull() -> String {
    "both".to_string()
}

/// Modo de mezcla por defecto.
fn default_material_blend() -> String {
    "alpha".to_string()
}

/// Reflejo especular preservado por defecto.
fn default_material_preserve_specular() -> bool {
    true
}

/// Recepción de sombras por defecto.
fn default_material_receive_shadows() -> bool {
    true
}

/// Cola de render por defecto.
fn default_material_render_queue() -> i32 {
    2000
}

/// Brillos especulares por defecto.
fn default_material_specular_highlights() -> bool {
    true
}

/// Reflexiones de entorno por defecto.
fn default_material_env_reflections() -> bool {
    true
}

/// `_SkyTint` por defecto de Unity Skybox/Procedural.
fn default_skybox_tint() -> [f32; 3] {
    [0.5, 0.5, 0.5]
}

/// `_GroundColor` por defecto de Unity Skybox/Procedural.
fn default_skybox_ground() -> [f32; 3] {
    [0.369, 0.349, 0.341]
}

/// `_Exposure` por defecto de Unity Skybox/Procedural.
fn default_skybox_exposure() -> f32 {
    1.3
}

/// `_AtmosphereThickness` por defecto de Unity Skybox/Procedural.
fn default_skybox_atmosphere() -> f32 {
    1.0
}

/// `_SunDisk` por defecto de Unity Skybox/Procedural (High Quality).
fn default_skybox_sun_disk() -> i32 {
    2
}

/// `_SunSize` por defecto de Unity Skybox/Procedural.
fn default_skybox_sun_size() -> f32 {
    0.04
}

/// `_SunSizeConvergence` por defecto de Unity Skybox/Procedural.
fn default_skybox_sun_convergence() -> f32 {
    5.0
}

impl Default for MaterialData {
    fn default() -> Self {
        // Coherente con las funciones `default_*`: no usar
        // `#[derive(Default)]` porque varios valores no son ceros.
        Self {
            albedo: default_material_albedo(),
            texture: String::new(),
            metallic: 0.0,
            roughness: default_material_roughness(),
            emissive: [0.0, 0.0, 0.0],
            emissive_intensity: 0.0,
            tiling: default_material_tiling(),
            offset: [0.0, 0.0],
            transparent: false,
            shader: default_material_shader(),
            variant_of: None,
            variant_overrides: None,
            shader_properties: HashMap::new(),
            normal_texture: String::new(),
            normal_scale: default_material_normal_scale(),
            metallic_roughness_texture: String::new(),
            occlusion_texture: String::new(),
            occlusion_strength: default_material_occlusion_strength(),
            emissive_texture: String::new(),
            alpha_clip: false,
            alpha_cutoff: default_material_alpha_cutoff(),
            cull: default_material_cull(),
            blend_mode: default_material_blend(),
            preserve_specular: default_material_preserve_specular(),
            receive_shadows: default_material_receive_shadows(),
            render_queue: default_material_render_queue(),
            specular_highlights: default_material_specular_highlights(),
            env_reflections: default_material_env_reflections(),
            skybox_kind: String::new(),
            skybox_tint: default_skybox_tint(),
            skybox_ground: default_skybox_ground(),
            skybox_exposure: default_skybox_exposure(),
            skybox_atmosphere: default_skybox_atmosphere(),
            skybox_sun_disk: default_skybox_sun_disk(),
            skybox_sun_size: default_skybox_sun_size(),
            skybox_sun_convergence: default_skybox_sun_convergence(),
        }
    }
}

/// Shader efectivo de una entidad: el del activo si lo hay; si no,
/// el campo heredado de la malla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderEfectivo {
    Pbr,
    Grafo(String),
}

/// Resuelve el shader efectivo y las propiedades que le corresponden.
pub fn resolver_shader<'a>(
    mesh: &'a MeshData,
    material: Option<&'a MaterialData>,
) -> (
    ShaderEfectivo,
    &'a std::collections::HashMap<String, serde_json::Value>,
) {
    let (shader, propiedades) = if let Some(material) = material {
        (&material.shader, &material.shader_properties)
    } else {
        (&mesh.shader, &mesh.shader_properties)
    };

    let efectivo = if let Some(nombre) = shader.strip_prefix("graph:") {
        ShaderEfectivo::Grafo(nombre.to_string())
    } else {
        ShaderEfectivo::Pbr
    };

    (efectivo, propiedades)
}

/// Aplica `variant_overrides` sobre un material ya resuelto.
pub fn aplicar_overrides_material(
    base: &mut MaterialData,
    overrides: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let valor = serde_json::to_value(&*base)
        .map_err(|e| format!("no se pudo serializar el material base: {e}"))?;
    let mut objeto = match valor {
        serde_json::Value::Object(objeto) => objeto,
        _ => return Err("el material base no se serializó como objeto".to_string()),
    };

    for (clave, nuevo) in overrides {
        if clave == "variant_of" || clave == "variant_overrides" {
            return Err(format!(
                "campo no permitido en variant_overrides: '{clave}'"
            ));
        }
        if !objeto.contains_key(clave) {
            return Err(format!(
                "clave desconocida en variant_overrides: '{clave}'"
            ));
        }

        if clave == "shader_properties" {
            let nuevo_obj = nuevo.as_object().ok_or_else(|| {
                "valor incompatible para el campo 'shader_properties': se esperaba un objeto JSON"
                    .to_string()
            })?;
            let actual = objeto
                .get_mut("shader_properties")
                .and_then(|v| v.as_object_mut())
                .ok_or_else(|| {
                    "shader_properties del material base no es un objeto JSON".to_string()
                })?;
            for (k, v) in nuevo_obj {
                actual.insert(k.clone(), v.clone());
            }
            continue;
        }

        let anterior = objeto.insert(clave.clone(), nuevo.clone());
        let prueba = serde_json::Value::Object(objeto.clone());
        if let Err(e) = serde_json::from_value::<MaterialData>(prueba) {
            match anterior {
                Some(anterior) => {
                    objeto.insert(clave.clone(), anterior);
                }
                None => {
                    objeto.remove(clave);
                }
            }
            return Err(format!(
                "valor incompatible para el campo '{clave}': {e}"
            ));
        }
    }

    let material = serde_json::from_value::<MaterialData>(serde_json::Value::Object(objeto))
        .map_err(|e| format!("no se pudo aplicar variant_overrides: {e}"))?;
    *base = material;
    Ok(())
}

/// Resuelve base + diff de una variante en memoria, sin tocar disco.
/// La entrada pública es genérica sobre el cargador; la recursión pasa
/// por `resolver_variante_rec` con un `&dyn Fn` de tipo fijo: recursar
/// con `&cargar_crudo` directamente envolvería el tipo en otro `&` por
/// nivel y el compilador agotaría el límite de recursión.
pub fn resolver_variante_material<F>(
    nombre: &str,
    cargar_crudo: F,
    cadena: &mut Vec<String>,
) -> Result<MaterialData, String>
where
    F: Fn(&str) -> Option<MaterialData>,
{
    resolver_variante_rec(nombre, &cargar_crudo, cadena)
}

fn resolver_variante_rec(
    nombre: &str,
    cargar_crudo: &dyn Fn(&str) -> Option<MaterialData>,
    cadena: &mut Vec<String>,
) -> Result<MaterialData, String> {
    if cadena.iter().any(|n| n == nombre) {
        let mut ciclo = cadena.clone();
        ciclo.push(nombre.to_string());
        return Err(format!(
            "ciclo de variantes detectado: {}",
            ciclo.join(" -> ")
        ));
    }

    let crudo =
        cargar_crudo(nombre).ok_or_else(|| format!("asset no encontrado: {nombre}"))?;

    let Some(base_nombre) = crudo.variant_of.clone() else {
        return Ok(crudo);
    };

    cadena.push(nombre.to_string());
    let mut resuelto = resolver_variante_rec(&base_nombre, cargar_crudo, cadena)?;
    if let Some(overrides) = crudo.variant_overrides.as_ref() {
        aplicar_overrides_material(&mut resuelto, overrides).map_err(|e| {
            format!(
                "overrides de la variante {nombre} sobre {base_nombre}: {e}"
            )
        })?;
    }
    resuelto.variant_of = crudo.variant_of.clone();
    resuelto.variant_overrides = None;
    Ok(resuelto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::MeshData;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn material_v1_oro_deserializa_con_defaults_v2() {
        let json_oro = r#"{"albedo": [1.0, 0.766, 0.336, 1.0], "texture": "", "metallic": 1.0, "roughness": 0.28, "emissive": [0.0, 0.0, 0.0], "emissive_intensity": 0.0, "tiling": [1.0, 1.0], "offset": [0.0, 0.0], "transparent": false}"#;
        let m: MaterialData = serde_json::from_str(json_oro).expect("material oro v1");

        assert_eq!(m.albedo, [1.0, 0.766, 0.336, 1.0]);
        assert_eq!(m.texture, "");
        assert_eq!(m.metallic, 1.0);
        assert_eq!(m.roughness, 0.28);
        assert_eq!(m.emissive, [0.0, 0.0, 0.0]);
        assert_eq!(m.emissive_intensity, 0.0);
        assert_eq!(m.tiling, [1.0, 1.0]);
        assert_eq!(m.offset, [0.0, 0.0]);
        assert!(!m.transparent);

        assert_eq!(m.shader, "pbr");
        assert_eq!(m.variant_of, None);
        assert_eq!(m.variant_overrides, None);
        assert!(m.shader_properties.is_empty());
        assert_eq!(m.normal_texture, "");
        assert_eq!(m.normal_scale, 1.0);
        assert_eq!(m.metallic_roughness_texture, "");
        assert_eq!(m.occlusion_texture, "");
        assert_eq!(m.occlusion_strength, 1.0);
        assert_eq!(m.emissive_texture, "");
        assert!(!m.alpha_clip);
        assert_eq!(m.alpha_cutoff, 0.5);
        assert_eq!(m.cull, "both");
        assert_eq!(m.blend_mode, "alpha");
        assert!(m.preserve_specular);
        assert!(m.receive_shadows);
        assert_eq!(m.render_queue, 2000);
        assert!(m.specular_highlights);
        assert!(m.env_reflections);
        // Sin campos skybox: material normal con defaults de Unity.
        assert_eq!(m.skybox_kind, "");
        assert_eq!(m.skybox_tint, [0.5, 0.5, 0.5]);
        assert_eq!(m.skybox_ground, [0.369, 0.349, 0.341]);
        assert_eq!(m.skybox_exposure, 1.3);
        assert_eq!(m.skybox_atmosphere, 1.0);
        assert_eq!(m.skybox_sun_disk, 2);
        assert_eq!(m.skybox_sun_size, 0.04);
        assert_eq!(m.skybox_sun_convergence, 5.0);
    }

    #[test]
    fn material_skybox_procedural_ida_y_vuelta() {
        let json = r#"{"skybox_kind":"procedural","skybox_tint":[0.187,0.252,0.257],"skybox_ground":[0.321,0.367,0.441],"skybox_exposure":1.0,"skybox_atmosphere":1.0,"skybox_sun_disk":2,"skybox_sun_size":0.05,"skybox_sun_convergence":5.0}"#;
        let m: MaterialData = serde_json::from_str(json).expect("skybox procedural");
        assert_eq!(m.skybox_kind, "procedural");
        assert_eq!(m.skybox_tint, [0.187, 0.252, 0.257]);
        assert_eq!(m.skybox_ground, [0.321, 0.367, 0.441]);
        assert_eq!(m.skybox_exposure, 1.0);
        assert_eq!(m.skybox_sun_disk, 2);
        assert_eq!(m.skybox_sun_size, 0.05);
        let vuelta: MaterialData =
            serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(vuelta.skybox_kind, "procedural");
        assert_eq!(vuelta.skybox_tint, m.skybox_tint);
    }

    #[test]
    fn material_default_igual_a_json_vacio() {
        let desde_json: MaterialData = serde_json::from_str("{}").expect("material vacío");
        assert_eq!(
            serde_json::to_value(MaterialData::default()).unwrap(),
            serde_json::to_value(desde_json).unwrap()
        );
    }

    #[test]
    fn material_v2_ida_y_vuelta() {
        let mut variantes = serde_json::Map::new();
        variantes.insert("intensidad".to_string(), json!(1.5));

        let mut shader_properties = HashMap::new();
        shader_properties.insert("color".to_string(), json!([0.1, 0.2, 0.3, 1.0]));
        shader_properties.insert("fuerza".to_string(), json!(2.0));

        let original = MaterialData {
            albedo: [0.1, 0.2, 0.3, 0.4],
            texture: "base.png".to_string(),
            metallic: 0.6,
            roughness: 0.7,
            emissive: [0.9, 0.8, 0.7],
            emissive_intensity: 3.0,
            tiling: [2.0, 3.0],
            offset: [0.25, 0.75],
            transparent: true,
            shader: "graph:agua".to_string(),
            variant_of: Some("agua_base".to_string()),
            variant_overrides: Some(variantes),
            shader_properties,
            normal_texture: "normal.png".to_string(),
            normal_scale: 0.5,
            metallic_roughness_texture: "mr.png".to_string(),
            occlusion_texture: "ao.png".to_string(),
            occlusion_strength: 0.8,
            emissive_texture: "emision.png".to_string(),
            alpha_clip: true,
            alpha_cutoff: 0.25,
            cull: "front".to_string(),
            blend_mode: "blend".to_string(),
            preserve_specular: false,
            receive_shadows: false,
            render_queue: 3000,
            specular_highlights: false,
            env_reflections: false,
            skybox_kind: "procedural".to_string(),
            skybox_tint: [0.187, 0.252, 0.257],
            skybox_ground: [0.321, 0.367, 0.441],
            skybox_exposure: 1.0,
            skybox_atmosphere: 1.0,
            skybox_sun_disk: 2,
            skybox_sun_size: 0.05,
            skybox_sun_convergence: 5.0,
        };

        let serializado = serde_json::to_string(&original).unwrap();
        let vuelta: MaterialData = serde_json::from_str(&serializado).unwrap();

        assert_eq!(
            serde_json::to_value(&original).unwrap(),
            serde_json::to_value(&vuelta).unwrap()
        );
    }

    #[test]
    fn resolver_shader_cuatro_casos() {
        {
            let mesh = MeshData::default();
            let mut props = HashMap::new();
            props.insert("ola".to_string(), json!(1.0));
            let material = MaterialData {
                shader: "graph:agua".to_string(),
                shader_properties: props,
                ..Default::default()
            };

            let (shader, props) = resolver_shader(&mesh, Some(&material));
            assert_eq!(shader, ShaderEfectivo::Grafo("agua".to_string()));
            assert_eq!(props, &material.shader_properties);
        }

        {
            let mesh = MeshData::default();
            let mut props = HashMap::new();
            props.insert("brillo".to_string(), json!(0.5));
            let material = MaterialData {
                shader: "pbr".to_string(),
                shader_properties: props,
                ..Default::default()
            };

            let (shader, props) = resolver_shader(&mesh, Some(&material));
            assert_eq!(shader, ShaderEfectivo::Pbr);
            assert_eq!(props, &material.shader_properties);
        }

        {
            let mut props = HashMap::new();
            props.insert("fuerza".to_string(), json!(4.0));
            let mesh = MeshData {
                shader: "graph:x".to_string(),
                shader_properties: props,
                ..Default::default()
            };

            let (shader, props) = resolver_shader(&mesh, None);
            assert_eq!(shader, ShaderEfectivo::Grafo("x".to_string()));
            assert_eq!(props, &mesh.shader_properties);
        }

        {
            let mut props = HashMap::new();
            props.insert("ignorada".to_string(), json!(true));
            let mesh = MeshData {
                shader: "triangle.vert.spv".to_string(),
                shader_properties: props,
                ..Default::default()
            };

            let (shader, props) = resolver_shader(&mesh, None);
            assert_eq!(shader, ShaderEfectivo::Pbr);
            assert_eq!(props, &mesh.shader_properties);
        }
    }

    #[test]
    fn mesh_data_materials_serde() {
        let sin: MeshData = serde_json::from_str(
            r#"{"color": [0.0, 0.0, 0.0], "wireframe": false, "shader": "x"}"#,
        )
        .expect("MeshData sin materials");
        assert_eq!(sin.materials, None);

        let con: MeshData = serde_json::from_str(
            r#"{"color": [0.0, 0.0, 0.0], "wireframe": false, "shader": "x", "materials": ["a", "b"]}"#,
        )
        .expect("MeshData con materials");
        assert_eq!(
            con.materials,
            Some(vec!["a".to_string(), "b".to_string()])
        );
    }

    fn overrides_material(
        pares: &[(&str, serde_json::Value)],
    ) -> serde_json::Map<String, serde_json::Value> {
        pares
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn resolver_variante_cadena_de_tres_solo_pisa_presentes() {
        let mut props_base = HashMap::new();
        props_base.insert("a".to_string(), json!(1));
        props_base.insert("b".to_string(), json!(2));
        let base = MaterialData {
            albedo: [0.2, 0.3, 0.4, 1.0],
            metallic: 0.1,
            roughness: 0.8,
            texture: "base.png".to_string(),
            shader_properties: props_base,
            ..Default::default()
        };
        let medio = MaterialData {
            variant_of: Some("base".to_string()),
            variant_overrides: Some(overrides_material(&[
                ("metallic", json!(0.5)),
                ("texture", json!("medio.png")),
                ("shader_properties", json!({"b": 20, "c": 3})),
            ])),
            ..Default::default()
        };
        let hoja = MaterialData {
            variant_of: Some("medio".to_string()),
            variant_overrides: Some(overrides_material(&[
                ("roughness", json!(0.2)),
                ("shader_properties", json!({"c": 30, "d": 4})),
            ])),
            ..Default::default()
        };
        let mut mapa: HashMap<&str, MaterialData> = HashMap::new();
        mapa.insert("base", base);
        mapa.insert("medio", medio);
        mapa.insert("hoja", hoja);

        let resuelto =
            resolver_variante_material("hoja", |n| mapa.get(n).cloned(), &mut Vec::new())
                .expect("cadena de tres resuelta");

        assert_eq!(resuelto.albedo, [0.2, 0.3, 0.4, 1.0]);
        assert_eq!(resuelto.metallic, 0.5);
        assert_eq!(resuelto.roughness, 0.2);
        assert_eq!(resuelto.texture, "medio.png");
        assert_eq!(resuelto.shader_properties["a"], json!(1));
        assert_eq!(resuelto.shader_properties["b"], json!(20));
        assert_eq!(resuelto.shader_properties["c"], json!(30));
        assert_eq!(resuelto.shader_properties["d"], json!(4));
        assert_eq!(resuelto.variant_of, Some("medio".to_string()));
        assert_eq!(resuelto.variant_overrides, None);
    }

    #[test]
    fn resolver_variante_detecta_ciclo() {
        let a = MaterialData {
            variant_of: Some("b".to_string()),
            ..Default::default()
        };
        let b = MaterialData {
            variant_of: Some("a".to_string()),
            ..Default::default()
        };
        let mut mapa: HashMap<&str, MaterialData> = HashMap::new();
        mapa.insert("a", a);
        mapa.insert("b", b);

        let error =
            resolver_variante_material("a", |n| mapa.get(n).cloned(), &mut Vec::new())
                .expect_err("ciclo detectado");
        assert_eq!(error, "ciclo de variantes detectado: a -> b -> a");
    }

    #[test]
    fn resolver_variante_base_ausente() {
        let a = MaterialData {
            variant_of: Some("no_existe".to_string()),
            ..Default::default()
        };
        let mut mapa: HashMap<&str, MaterialData> = HashMap::new();
        mapa.insert("a", a);

        let error =
            resolver_variante_material("a", |n| mapa.get(n).cloned(), &mut Vec::new())
                .expect_err("base ausente");
        assert_eq!(error, "asset no encontrado: no_existe");
    }

    #[test]
    fn aplicar_overrides_rechaza_clave_desconocida() {
        let mut base = MaterialData::default();
        let overrides = overrides_material(&[("no_existe", json!(1))]);
        let error = aplicar_overrides_material(&mut base, &overrides)
            .expect_err("clave desconocida");
        assert!(error.contains("no_existe"));
    }

    #[test]
    fn aplicar_overrides_rechaza_tipo_incompatible() {
        let mut base = MaterialData::default();
        let overrides = overrides_material(&[("metallic", json!("no-numero"))]);
        let error = aplicar_overrides_material(&mut base, &overrides)
            .expect_err("tipo incompatible");
        assert!(error.contains("metallic"));
    }

    #[test]
    fn aplicar_overrides_fusiona_shader_properties_por_clave() {
        let mut props = HashMap::new();
        props.insert("x".to_string(), json!(1));
        props.insert("y".to_string(), json!(2));
        let mut base = MaterialData {
            shader_properties: props,
            ..Default::default()
        };
        let overrides =
            overrides_material(&[("shader_properties", json!({"y": 20, "z": 30}))]);
        aplicar_overrides_material(&mut base, &overrides).expect("fusión válida");
        assert_eq!(base.shader_properties["x"], json!(1));
        assert_eq!(base.shader_properties["y"], json!(20));
        assert_eq!(base.shader_properties["z"], json!(30));

        let overrides =
            overrides_material(&[("shader_properties", json!("no-objeto"))]);
        let error = aplicar_overrides_material(&mut base, &overrides)
            .expect_err("objeto esperado");
        assert!(error.contains("shader_properties"));
    }

    #[test]
    fn resolver_variante_conserva_variant_of_y_limpia_overrides() {
        let base = MaterialData::default();
        let variante = MaterialData {
            variant_of: Some("base".to_string()),
            variant_overrides: Some(overrides_material(&[("metallic", json!(0.7))])),
            ..Default::default()
        };
        let mut mapa: HashMap<&str, MaterialData> = HashMap::new();
        mapa.insert("base", base);
        mapa.insert("variante", variante);

        let resuelto =
            resolver_variante_material("variante", |n| mapa.get(n).cloned(), &mut Vec::new())
                .expect("variante resuelta");
        assert_eq!(resuelto.variant_of, Some("base".to_string()));
        assert_eq!(resuelto.variant_overrides, None);
        assert_eq!(resuelto.metallic, 0.7);
    }

    #[test]
    fn resolver_variante_sin_variant_of_devuelve_crudo_tal_cual() {
        let mut overrides = serde_json::Map::new();
        overrides.insert("metallic".to_string(), json!(0.9));
        let crudo = MaterialData {
            variant_overrides: Some(overrides),
            metallic: 0.3,
            ..Default::default()
        };
        let mut mapa: HashMap<&str, MaterialData> = HashMap::new();
        mapa.insert("solo", crudo.clone());

        let resuelto =
            resolver_variante_material("solo", |n| mapa.get(n).cloned(), &mut Vec::new())
                .expect("sin variante");
        assert_eq!(
            serde_json::to_value(&resuelto).unwrap(),
            serde_json::to_value(&crudo).unwrap()
        );
    }
}
