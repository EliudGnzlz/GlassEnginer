//! Conversión de materiales de Unity (`.mat`, ClassID 21) al
//! `MaterialData` del motor.
//!
//! El texto UnityYAML se recorre a mano sobre `serde_yaml::Value`:
//! Unity cambia campos entre versiones y aquí solo se leen los que
//! tienen equivalente en el motor. El módulo también expone, dentro
//! del crate, utilidades de lectura que reutiliza `fisico`.

use glass_core::scene::MaterialData;
use serde_yaml::Value;

use crate::documentos::DocumentoUnity;
use crate::shaderlab::ShaderLab;
use crate::RipperError;

/// GUID de los recursos extra integrados de Unity (shader Standard).
const GUID_RECURSOS_EXTRA: &str = "0000000000000000f000000000000000";
/// fileID del shader Standard dentro de los recursos extra.
const FILE_ID_STANDARD: i64 = 46;
/// fileID del shader Skybox/Procedural dentro de los recursos extra
/// (docs Unity «Procedural skybox»: Sun None/Simple/High Quality,
/// Sun Size, Sun Size Convergence, Atmosphere Thickness, Sky Tint,
/// Ground, Exposure; el disco usa la rotación de la luz direccional
/// principal / Sun Source de RenderSettings).
const FILE_ID_SKYBOX_PROCEDURAL: i64 = 106;
/// GUID del shader Lit de URP.
const GUID_URP_LIT: &str = "933532a4fcc9baf4fa0491de14d08ed7";

/// Convierte el texto UnityYAML de un `.mat` (ClassID 21) al
/// `MaterialData` del motor. `resolver` traduce el GUID de una
/// textura a su ruta ya importada (relativa a la raíz del proyecto,
/// p. ej. "Assets/Texturas/madera.png"); si devuelve None, la
/// textura aún no está importada.
///
/// Devuelve el material y los avisos de conversión. Un shader sin mapa
/// de propiedades conocido no es un error: se convierte por propiedades
/// convencionales con aviso explícito. Un archivo sin documento
/// `Material` sí es un error `RipperError::Conversion`.
pub fn convertir_material(
    ruta: &str,
    texto: &str,
    resolver: &dyn Fn(&str) -> Option<String>,
) -> Result<(MaterialData, Vec<String>), RipperError> {
    let (material, avisos) = documento_raiz(ruta, texto, "Material")?;
    convertir_material_valor(ruta, &material, avisos, resolver, None)
}

/// Como `convertir_material`, con el ShaderLab del shader del
/// material ya parseado (estado de superficie y stencil).
pub fn convertir_material_con_shaderlab(
    ruta: &str,
    texto: &str,
    resolver: &dyn Fn(&str) -> Option<String>,
    shaderlab: Option<&ShaderLab>,
) -> Result<(MaterialData, Vec<String>), RipperError> {
    let (material, avisos) = documento_raiz(ruta, texto, "Material")?;
    convertir_material_valor(ruta, &material, avisos, resolver, shaderlab)
}

/// Convierte un `.mat` ya parseado a documentos (YAML o binario).
pub fn convertir_material_docs(
    ruta: &str,
    docs: &[DocumentoUnity],
    resolver: &dyn Fn(&str) -> Option<String>,
) -> Result<(MaterialData, Vec<String>), RipperError> {
    let (material, avisos) = documento_raiz_docs(ruta, docs, "Material")?;
    convertir_material_valor(ruta, &material, avisos, resolver, None)
}

/// Como `convertir_material_docs`, resolviendo el ShaderLab por el
/// GUID de `m_Shader` contra los `.shader` del paquete.
pub fn convertir_material_docs_con_shaderlab(
    ruta: &str,
    docs: &[DocumentoUnity],
    resolver: &dyn Fn(&str) -> Option<String>,
    resolver_shader: &dyn Fn(&str) -> Option<ShaderLab>,
) -> Result<(MaterialData, Vec<String>), RipperError> {
    let (material, avisos) = documento_raiz_docs(ruta, docs, "Material")?;
    let guid = material
        .get("m_Shader")
        .and_then(|s| s.get("guid"))
        .and_then(texto_escalar)
        .unwrap_or_default();
    let shaderlab = resolver_shader(&guid);
    convertir_material_valor(ruta, &material, avisos, resolver, shaderlab.as_ref())
}

fn convertir_material_valor(
    ruta: &str,
    material: &Value,
    mut avisos: Vec<String>,
    resolver: &dyn Fn(&str) -> Option<String>,
    shaderlab: Option<&ShaderLab>,
) -> Result<(MaterialData, Vec<String>), RipperError> {
    let _ = ruta;
    let mut shader = Shader::detectar(material);
    let mut propiedades = Propiedades::leer(material, &mut avisos);
    // Otro Skybox/* de Unity (Cubemap, Panoramic, 6 Sided o una copia
    // del procedural fuera de los recursos extra): sin equivalente
    // todavía. Se declara con aviso y `skybox_kind = "unsupported"`
    // en vez de importarlo como PBR blanco en silencio.
    if matches!(shader, Shader::Generico(..)) && es_firma_skybox(&propiedades) {
        shader = Shader::SkyboxNoSoportado;
    }
    match &shader {
        Shader::Generico(guid, file_id) => avisos.push(match shaderlab {
            Some(sl) => format!(
                "shader «{}» (guid {guid}): estado ShaderLab aplicado (queue/mezcla/profundidad/stencil); el fragmento HLSL no se traduce, sombreado {} por propiedades convencionales",
                sl.nombre, sl.shading
            ),
            None => format!(
                "shader sin mapa de propiedades (guid {guid} fileID {file_id}): se convierte por propiedades convencionales"
            ),
        }),
        Shader::SkyboxNoSoportado => avisos.push(
            "shader Skybox/* no procedural (Cubemap/Panoramic/6 Sided o copia): sin equivalente en el motor todavía; se importa como skybox no soportado y no se dibuja"
                .to_string(),
        ),
        _ => {}
    }
    if matches!(shader, Shader::Generico(..)) {
        normalizar_generico(&mut propiedades);
    }
    let mut datos = MaterialData::default();
    aplicar(&mut datos, shader, &propiedades, resolver, &mut avisos, shaderlab);
    if let Some(sl) = shaderlab {
        aplicar_shaderlab(&mut datos, sl, &propiedades, resolver, &mut avisos);
    }
    // m_CustomRenderQueue: -1 = la del shader; >= 0 manda el material.
    if let Some(q) = material.get("m_CustomRenderQueue").and_then(entero) {
        if q >= 0 {
            datos.render_queue = q as i32;
        }
    }
    Ok((datos, avisos))
}

/// Shaders de Unity con mapa de propiedades conocido, más el genérico.
#[derive(Clone)]
enum Shader {
    Standard,
    UrpLit,
    /// Skybox/Procedural integrado de Unity (fileID 106).
    SkyboxProcedural,
    /// Otro Skybox/* detectado por su firma de propiedades.
    SkyboxNoSoportado,
    /// Shader sin mapa conocido; guid y fileID solo para el aviso.
    Generico(String, i64),
}

impl Shader {
    /// Decide el shader a partir de `m_Shader` (guid y fileID).
    fn detectar(material: &Value) -> Self {
        let shader = material.get("m_Shader");
        let guid = shader
            .and_then(|s| s.get("guid"))
            .and_then(texto_escalar)
            .unwrap_or_default();
        let file_id = shader
            .and_then(|s| s.get("fileID"))
            .and_then(entero)
            .unwrap_or(0);
        if guid.eq_ignore_ascii_case(GUID_RECURSOS_EXTRA) && file_id == FILE_ID_STANDARD {
            Self::Standard
        } else if guid.eq_ignore_ascii_case(GUID_RECURSOS_EXTRA)
            && file_id == FILE_ID_SKYBOX_PROCEDURAL
        {
            Self::SkyboxProcedural
        } else if guid.eq_ignore_ascii_case(GUID_URP_LIT) {
            Self::UrpLit
        } else {
            Self::Generico(guid, file_id)
        }
    }

    /// Color que se traduce a `albedo`.
    fn color_base(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_Color",
            Self::UrpLit => "_BaseColor",
        }
    }

    /// Color base de la otra familia de shader: se ignora en silencio.
    fn color_gemelo(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_BaseColor",
            Self::UrpLit => "_Color",
        }
    }

    /// Textura que se traduce a `texture`, `tiling` y `offset`.
    fn textura_base(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_MainTex",
            Self::UrpLit => "_BaseMap",
        }
    }

    /// Textura base de la otra familia de shader: se ignora en silencio.
    fn textura_gemela(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_BaseMap",
            Self::UrpLit => "_MainTex",
        }
    }

    /// Float de suavidad; `roughness` = 1 − suavidad.
    fn suavidad(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_Glossiness",
            Self::UrpLit => "_Smoothness",
        }
    }

    /// Suavidad de la otra familia de shader: se ignora en silencio.
    fn suavidad_gemela(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_Smoothness",
            Self::UrpLit => "_Glossiness",
        }
    }

    /// Float que decide si el material es transparente.
    fn modo(&self) -> &'static str {
        match self {
            Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..) => "_Mode",
            Self::UrpLit => "_Surface",
        }
    }

    /// Standard: `_Mode` 2 (Fade) o 3 (Transparent) → transparente.
    /// URP Lit: `_Surface` 1 → transparente. Lo demás, opaco.
    /// Standard `_Mode` 1 (Cutout) es opaco con recorte alfa (ver `recorte`).
    fn transparente(&self, valor: f32, avisos: &mut Vec<String>) -> bool {
        match (self, valor.round() as i64) {
            (_, 0) => false,
            (Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..), 2 | 3) | (Self::UrpLit, 1) => true,
            (Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..), 1) => false,
            _ => {
                avisos.push(format!(
                    "{} con valor no reconocido ({valor}): se importa como opaco",
                    self.modo()
                ));
                false
            }
        }
    }

    /// Standard `_Mode` 1 (Cutout) → recorte alfa.
    fn recorte(&self, valor: f32) -> bool {
        matches!(
            (self, valor.round() as i64),
            (Self::Standard | Self::SkyboxProcedural | Self::SkyboxNoSoportado | Self::Generico(..), 1)
        )
    }
}

/// Normaliza alias convencionales en materiales de shader desconocido
/// para que `Generico` se comporte como `Standard`: `_BaseColor` pasa a
/// `_Color`, `_BaseMap`/`_BaseColorMap`/`_AlbedoMap` a `_MainTex`,
/// `_Smoothness` a `_Glossiness` y `_Surface` a `_Mode` (1→3, 0→0),
/// solo cuando la propiedad destino no está ya presente.
fn normalizar_generico(propiedades: &mut Propiedades) {
    if !propiedades.colores.iter().any(|(n, _)| n == "_Color") {
        if let Some(e) = propiedades.colores.iter_mut().find(|(n, _)| n == "_BaseColor") {
            e.0 = "_Color".to_string();
        }
    }
    let tiene_main = propiedades
        .texturas
        .iter()
        .any(|(n, v)| n == "_MainTex" && tiene_textura(v));
    if !tiene_main {
        if let Some(e) = propiedades
            .texturas
            .iter_mut()
            .find(|(n, _)| matches!(n.as_str(), "_BaseMap" | "_BaseColorMap" | "_AlbedoMap"))
        {
            e.0 = "_MainTex".to_string();
        }
    }
    if !propiedades.flotantes.iter().any(|(n, _)| n == "_Glossiness") {
        if let Some(e) = propiedades.flotantes.iter_mut().find(|(n, _)| n == "_Smoothness") {
            e.0 = "_Glossiness".to_string();
        }
    }
    if !propiedades.flotantes.iter().any(|(n, _)| n == "_Mode") {
        if let Some(pos) = propiedades.flotantes.iter().position(|(n, _)| n == "_Surface") {
            if let Some(x) = numero(&propiedades.flotantes[pos].1) {
                let nuevo = if x.round() as i64 == 1 { 3.0 } else { 0.0 };
                propiedades.flotantes[pos] =
                    ("_Mode".to_string(), Value::Number(serde_yaml::Number::from(nuevo)));
            }
        }
    }
}

/// Propiedades guardadas del material, en el orden del archivo.
struct Propiedades {
    texturas: Vec<(String, Value)>,
    flotantes: Vec<(String, Value)>,
    colores: Vec<(String, Value)>,
}

impl Propiedades {
    fn leer(material: &Value, avisos: &mut Vec<String>) -> Self {
        let guardadas = material.get("m_SavedProperties");
        Self {
            texturas: leer_lista(guardadas, "m_TexEnvs", avisos),
            flotantes: leer_lista(guardadas, "m_Floats", avisos),
            colores: leer_lista(guardadas, "m_Colors", avisos),
        }
    }
}

/// Lee una lista de `m_SavedProperties` en cualquiera de sus formas:
/// secuencia de mapas de una clave, secuencia de `first`/`second`, o
/// mapa directo nombre → valor.
fn leer_lista(
    guardadas: Option<&Value>,
    lista: &str,
    avisos: &mut Vec<String>,
) -> Vec<(String, Value)> {
    let mut salida = Vec::new();
    match guardadas.and_then(|g| g.get(lista)) {
        None | Some(Value::Null) => {}
        Some(Value::Sequence(entradas)) => {
            for entrada in entradas {
                match entrada_propiedad(entrada) {
                    Some(propiedad) => salida.push(propiedad),
                    None => avisos.push(format!("entrada no reconocida en {lista}: se ignora")),
                }
            }
        }
        Some(Value::Mapping(mapa)) => {
            for (clave, valor) in mapa.iter() {
                match texto_escalar(clave) {
                    Some(nombre) => salida.push((nombre, valor.clone())),
                    None => avisos.push(format!("entrada no reconocida en {lista}: se ignora")),
                }
            }
        }
        Some(_) => avisos.push(format!("{lista} con formato no reconocido: se ignora")),
    }
    salida
}

/// Extrae (nombre, valor) de una entrada de propiedad. Con `first` y
/// `second`, el nombre es `first.name` (o `first` si es escalar); si
/// no, la entrada debe ser un mapa de una sola clave.
fn entrada_propiedad(entrada: &Value) -> Option<(String, Value)> {
    if let (Some(primero), Some(segundo)) = (entrada.get("first"), entrada.get("second")) {
        let nombre = match primero.get("name") {
            Some(nombre) => texto_escalar(nombre)?,
            None => texto_escalar(primero)?,
        };
        return Some((nombre, segundo.clone()));
    }
    match entrada {
        Value::Mapping(mapa) if mapa.len() == 1 => {
            let (clave, valor) = mapa.iter().next()?;
            Some((texto_escalar(clave)?, valor.clone()))
        }
        _ => None,
    }
}

/// Flotantes que el motor representa directamente (además de suavidad y modo).
const FLOTANTES_MAPEADOS: &[&str] = &[
    "_Metallic",
    "_BumpScale",
    "_OcclusionStrength",
    "_Cutoff",
    "_AlphaClip",
    "_Cull",
    "_ReceiveShadows",
    "_SpecularHighlights",
    "_EnvironmentReflections",
    "_BlendModePreserveSpecular",
];

/// Flotantes sin equivalente que no pierden nada si tienen el valor por
/// defecto de Unity. Si el valor difiere, se avisa.
const FLOTANTES_INERTES: &[(&str, f32)] = &[
    ("_ZWrite", 1.0),
    ("_SrcBlend", 1.0),
    ("_SrcBlendAlpha", 1.0),
    ("_DstBlend", 0.0),
    ("_DstBlendAlpha", 0.0),
    ("_Blend", 0.0),
    ("_AlphaToMask", 0.0),
    ("_GlossMapScale", 1.0),
    ("_Parallax", 0.005),
    ("_QueueOffset", 0.0),
    ("_SmoothnessTextureChannel", 0.0),
    ("_WorkflowMode", 1.0),
    ("_ClearCoatMask", 0.0),
    ("_ClearCoatSmoothness", 0.0),
    ("_DetailAlbedoMapScale", 1.0),
    ("_DetailNormalMapScale", 1.0),
    ("_GlossyReflections", 1.0),
];

const TOLERANCIA_INERTE: f32 = 1e-6;

/// Firma de propiedades de un Skybox/* de Unity que no es el
/// procedural integrado: colores del procedural en un shader ajeno,
/// las seis caras del 6 Sided, o el par `_Tex` + `_Tint`/`_Rotation`
/// del Cubemap/Panoramic. Un material PBR normal no trae ninguna.
fn es_firma_skybox(propiedades: &Propiedades) -> bool {
    let color = |n: &str| propiedades.colores.iter().any(|(c, _)| c == n);
    let flotante = |n: &str| propiedades.flotantes.iter().any(|(c, _)| c == n);
    let textura = |n: &str| {
        propiedades
            .texturas
            .iter()
            .any(|(c, v)| c == n && tiene_textura(v))
    };
    color("_SkyTint")
        || color("_GroundColor")
        || flotante("_AtmosphereThickness")
        || flotante("_SunDisk")
        || ["_FrontTex", "_BackTex", "_LeftTex", "_RightTex", "_UpTex", "_DownTex"]
            .iter()
            .any(|n| textura(n))
        || (textura("_Tex") && (color("_Tint") || flotante("_Rotation")))
}

/// Aplica Skybox/Procedural (fileID 106) sobre los campos `skybox_*`
/// del material, con los rangos de las propiedades de Unity. Lo que
/// el material no declara conserva el default de Unity; una
/// propiedad ajena al shader se avisa, no se pierde en silencio.
fn aplicar_skybox_procedural(
    datos: &mut MaterialData,
    propiedades: &Propiedades,
    avisos: &mut Vec<String>,
) {
    datos.skybox_kind = "procedural".to_string();
    for (nombre, entorno) in &propiedades.texturas {
        if tiene_textura(entorno) {
            avisos.push(sin_equivalente(nombre));
        }
    }
    for (nombre, valor) in &propiedades.flotantes {
        let Some(x) = numero(valor) else {
            avisos.push(format!("la propiedad {nombre} no es numérica: se ignora"));
            continue;
        };
        match nombre.as_str() {
            "_Exposure" => datos.skybox_exposure = x.clamp(0.0, 8.0),
            "_AtmosphereThickness" => datos.skybox_atmosphere = x.clamp(0.0, 5.0),
            "_SunDisk" => datos.skybox_sun_disk = (x.round() as i32).clamp(0, 2),
            "_SunSize" => datos.skybox_sun_size = x.clamp(0.0, 1.0),
            "_SunSizeConvergence" => datos.skybox_sun_convergence = x.clamp(1.0, 10.0),
            // Propiedades guardadas de un shader anterior (Standard/
            // URP): Unity las conserva en el .mat pero el shader
            // skybox no las lee; no pierden nada ni avisan.
            n if FLOTANTES_MAPEADOS.contains(&n)
                || FLOTANTES_INERTES.iter().any(|(i, _)| *i == n)
                || matches!(n, "_Glossiness" | "_Smoothness" | "_Mode" | "_Surface") => {}
            _ => avisos.push(sin_equivalente(nombre)),
        }
    }
    for (nombre, valor) in &propiedades.colores {
        let destino = match nombre.as_str() {
            "_SkyTint" => &mut datos.skybox_tint,
            "_GroundColor" => &mut datos.skybox_ground,
            // Colores guardados del shader anterior: inertes aquí.
            "_Color" | "_BaseColor" | "_EmissionColor" | "_SpecColor" => continue,
            _ => {
                avisos.push(sin_equivalente(nombre));
                continue;
            }
        };
        match color(valor) {
            Some(rgba) => *destino = [rgba[0], rgba[1], rgba[2]],
            None => avisos.push(format!(
                "el color {nombre} tiene un formato no reconocido: se ignora"
            )),
        }
    }
}


/// Valor numérico de un comando ShaderLab: literal, `[_Prop]`
/// (guardada en el material o default de Properties) o nombre.
fn valor_shaderlab(
    valor: &str,
    sl: &ShaderLab,
    propiedades: &Propiedades,
) -> Option<f32> {
    let v = valor.trim();
    if let Some(prop) = v.strip_prefix("[_").and_then(|r| r.strip_suffix(']')) {
        let nombre = format!("_{prop}");
        if let Some((_, guardado)) = propiedades.flotantes.iter().find(|(n, _)| *n == nombre) {
            if let Some(x) = numero(guardado) {
                return Some(x);
            }
        }
        return sl.defaults_num.get(&nombre).copied();
    }
    v.parse().ok()
}

/// Nombre de un comando que puede venir como `[_Prop]` numérica
/// (enums de Unity: BlendFactor, CompareFunction, CullMode…).
fn nombre_shaderlab(
    valor: &str,
    sl: &ShaderLab,
    propiedades: &Propiedades,
    enum_numerico: &[&str],
) -> String {
    let v = valor.trim();
    if v.starts_with('[') {
        if let Some(x) = valor_shaderlab(v, sl, propiedades) {
            let i = x.round() as i64;
            if i >= 0 && (i as usize) < enum_numerico.len() {
                return enum_numerico[i as usize].to_string();
            }
        }
        return String::new();
    }
    v.to_string()
}

const ENUM_BLEND: &[&str] = &[
    "Zero", "One", "DstColor", "SrcColor", "OneMinusDstColor", "SrcAlpha",
    "OneMinusSrcColor", "DstAlpha", "OneMinusDstAlpha", "SrcAlphaSaturate",
    "OneMinusSrcAlpha",
];
const ENUM_COMP: &[&str] = &[
    "Never", "Never", "Less", "Equal", "LEqual", "Greater", "NotEqual",
    "GEqual", "Always",
];
const ENUM_CULL: &[&str] = &["Off", "Front", "Back"];

/// Aplica el estado ShaderLab del shader sobre el material ya
/// convertido por propiedades: queue, mezcla, máscara, profundidad,
/// cull, stencil y sombreado. La textura/color base caen a la
/// primera propiedad declarada del shader si no hubo _MainTex/_Color
/// (p. ej. `_ReticuleAlpha` de la retícula holográfica).
fn aplicar_shaderlab(
    datos: &mut MaterialData,
    sl: &ShaderLab,
    propiedades: &Propiedades,
    resolver: &dyn Fn(&str) -> Option<String>,
    avisos: &mut Vec<String>,
) {
    if let Some(q) = sl.queue {
        datos.render_queue = q;
    }
    datos.shading = sl.shading.clone();
    datos.vertex_color = sl.vertex_color;
    datos.blend_src = nombre_shaderlab(&sl.blend_src, sl, propiedades, ENUM_BLEND);
    datos.blend_dst = nombre_shaderlab(&sl.blend_dst, sl, propiedades, ENUM_BLEND);
    datos.blend_src_alpha =
        nombre_shaderlab(&sl.blend_src_alpha, sl, propiedades, ENUM_BLEND);
    datos.blend_dst_alpha =
        nombre_shaderlab(&sl.blend_dst_alpha, sl, propiedades, ENUM_BLEND);
    datos.blend_op = sl.blend_op.clone();
    datos.blend_op_alpha = sl.blend_op_alpha.clone();
    datos.color_mask = sl.color_mask.clone();
    datos.depth_write = Some(match sl.depth_write.as_str() {
        "Off" | "off" => false,
        "On" | "on" => true,
        otro => valor_shaderlab(otro, sl, propiedades).is_none_or(|x| x >= 0.5),
    });
    // Surface transparente de Unity: el código generado lleva
    // ZWrite Off salvo comando explícito, y el modo alpha decide si
    // el especular sobrevive al alfa (premul) o se apaga con él
    // (fade/blend). Sin esto el cristal holográfico (alpha:fade,
    // alfa 0,02) conservaba el especular compensado 1/alfa y se
    // veía beige opaco.
    if sl.es_surface && !sl.alpha_mode.is_empty() {
        if !sl.depth_write_explicito {
            datos.depth_write = Some(false);
        }
        match sl.alpha_mode.as_str() {
            "premul" => {
                datos.preserve_specular = true;
                datos.blend_mode = "premultiply".into();
            }
            _ => {
                datos.preserve_specular = false;
                datos.blend_mode = "alpha".into();
            }
        }
    }
    datos.depth_test = nombre_shaderlab(&sl.depth_test, sl, propiedades, ENUM_COMP);
    datos.cull = match nombre_shaderlab(&sl.cull, sl, propiedades, ENUM_CULL).as_str() {
        "Front" => "front".into(),
        "Off" => "both".into(),
        _ => "back".into(),
    };
    // Transparente en el sentido de ordenación de Unity: cola en el
    // rango transparente (>= 2501) o mezcla sin queue declarada.
    datos.transparent = datos.render_queue > 2500
        || (sl.queue.is_none() && !datos.blend_src.is_empty());
    if let Some(st) = &sl.stencil {
        datos.stencil_enabled = true;
        let entero_de = |v: &str, defecto: u32| -> u32 {
            valor_shaderlab(v, sl, propiedades)
                .map(|x| (x.round() as i64).clamp(0, 255) as u32)
                .unwrap_or(defecto)
        };
        datos.stencil_ref = entero_de(&st.ref_, 0);
        datos.stencil_read_mask = entero_de(&st.read_mask, 255);
        datos.stencil_write_mask = entero_de(&st.write_mask, 255);
        let comp = |v: &str| nombre_shaderlab(v, sl, propiedades, ENUM_COMP);
        datos.stencil_comp = if st.comp.is_empty() { "Always".into() } else { comp(&st.comp) };
        datos.stencil_pass = if st.pass.is_empty() { "Keep".into() } else { st.pass.clone() };
        datos.stencil_fail = if st.fail.is_empty() { "Keep".into() } else { st.fail.clone() };
        datos.stencil_zfail = if st.zfail.is_empty() { "Keep".into() } else { st.zfail.clone() };
        datos.stencil_comp_front = comp(&st.comp_front);
        datos.stencil_pass_front = st.pass_front.clone();
        datos.stencil_fail_front = st.fail_front.clone();
        datos.stencil_zfail_front = st.zfail_front.clone();
        datos.stencil_comp_back = comp(&st.comp_back);
        datos.stencil_pass_back = st.pass_back.clone();
        datos.stencil_fail_back = st.fail_back.clone();
        datos.stencil_zfail_back = st.zfail_back.clone();
    }
    if datos.texture.is_empty() {
        for nombre in &sl.texturas {
            if let Some((_, entorno)) = propiedades
                .texturas
                .iter()
                .find(|(n, v)| n == nombre && tiene_textura(v))
            {
                aplicar_textura(datos, nombre, entorno, resolver, avisos);
                break;
            }
        }
    }
    // Color del surf: `o.Albedo = _GlassColor.rgb` manda sobre el
    // `_Color` convencional (que puede ser otro color sin uso).
    let color_de = |nombre: &str| -> Option<[f32; 4]> {
        propiedades.colores.iter().find(|(n, _)| n == nombre)
            .and_then(|(_, v)| color(v))
            .or_else(|| sl.defaults_color.get(nombre).copied())
    };
    if !sl.surf_albedo.is_empty() {
        if let Some(rgba) = color_de(&sl.surf_albedo) {
            datos.albedo = rgba;
        }
    }
    if !sl.surf_alpha.is_empty() {
        if let Some(rgba) = color_de(&sl.surf_alpha) {
            datos.albedo[3] = rgba[3];
        }
    }
    if sl.shading == "unlit_reticule" {
        let max_i = propiedades.flotantes.iter()
            .find(|(n, _)| n == "_MaxIntensity")
            .and_then(|(_, v)| numero(v))
            .or_else(|| sl.defaults_num.get("_MaxIntensity").copied())
            .unwrap_or(1.0);
        datos.emissive_intensity = max_i;
    }
    // Color base: si el material no guardó _Color/_BaseColor, el
    // primer color declarado del shader (guardado o su default).
    let guardo_base = propiedades
        .colores
        .iter()
        .any(|(n, _)| n == "_Color" || n == "_BaseColor");
    if !guardo_base && sl.surf_albedo.is_empty() {
        for nombre in &sl.colores {
            if let Some((_, valor)) = propiedades.colores.iter().find(|(n, _)| n == nombre) {
                if let Some(rgba) = color(valor) {
                    datos.albedo = rgba;
                    break;
                }
            }
            if let Some(rgba) = sl.defaults_color.get(nombre) {
                datos.albedo = *rgba;
                break;
            }
        }
    }
    if sl.pases > 1 {
        avisos.push(format!(
            "shader «{}» con {} pases: solo se aplica el estado del primero",
            sl.nombre, sl.pases
        ));
    }
}

/// Aplica el mapa de propiedades del shader sobre `datos`.
fn aplicar(
    datos: &mut MaterialData,
    shader: Shader,
    propiedades: &Propiedades,
    resolver: &dyn Fn(&str) -> Option<String>,
    avisos: &mut Vec<String>,
    shaderlab: Option<&ShaderLab>,
) {
    match shader {
        Shader::SkyboxProcedural => {
            aplicar_skybox_procedural(datos, propiedades, avisos);
            return;
        }
        Shader::SkyboxNoSoportado => {
            datos.skybox_kind = "unsupported".to_string();
            return;
        }
        _ => {}
    }
    // Flujo especular solo si `_WorkflowMode` existe, es numérico y vale < 0.5.
    let flujo_especular = propiedades
        .flotantes
        .iter()
        .find(|(n, _)| n.as_str() == "_WorkflowMode")
        .and_then(|(_, v)| numero(v))
        .is_some_and(|w| w < 0.5);

    for (nombre, entorno) in &propiedades.texturas {
        let nombre = nombre.as_str();
        if nombre == shader.textura_base() {
            aplicar_textura(datos, nombre, entorno, resolver, avisos);
            continue;
        }
        if nombre == shader.textura_gemela() {
            continue;
        }
        // Una ranura vacía no pierde nada: nunca avisa.
        if !tiene_textura(entorno) {
            continue;
        }
        match nombre {
            "_BumpMap" => {
                datos.normal_texture = ruta_textura(nombre, entorno, resolver, avisos);
            }
            "_OcclusionMap" => {
                datos.occlusion_texture = ruta_textura(nombre, entorno, resolver, avisos);
            }
            "_EmissionMap" => {
                datos.emissive_texture = ruta_textura(nombre, entorno, resolver, avisos);
            }
            "_MetallicGlossMap" | "_SpecGlossMap" => avisos.push(format!(
                "la propiedad {nombre} no se convierte: su empaquetado de canales difiere del mapa metálico-rugosidad del motor"
            )),
            _ => {
                if !shaderlab.is_some_and(|sl| sl.texturas.iter().any(|t| t == nombre)) {
                    avisos.push(sin_equivalente(nombre));
                }
            }
        }
    }

    for (nombre, valor) in &propiedades.flotantes {
        let nombre = nombre.as_str();
        if nombre == shader.suavidad_gemela() {
            continue;
        }
        // Legado de la familia Standard que URP no lee nunca: en un
        // material URP son inertes diga lo que diga el valor guardado
        // (el vivo es _EnvironmentReflections, ya mapeado).
        if matches!(shader, Shader::UrpLit)
            && ["_GlossMapScale", "_GlossyReflections"].contains(&nombre)
        {
            continue;
        }
        let mapeado = FLOTANTES_MAPEADOS.contains(&nombre)
            || nombre == shader.suavidad()
            || nombre == shader.modo();
        let defecto_inerte = FLOTANTES_INERTES
            .iter()
            .find(|(n, _)| *n == nombre)
            .map(|&(_, d)| d);
        if !mapeado && defecto_inerte.is_none() {
            if !shaderlab.is_some_and(|sl| sl.defaults_num.contains_key(nombre)) {
                avisos.push(sin_equivalente(nombre));
            }
            continue;
        }
        let Some(x) = numero(valor) else {
            avisos.push(format!("la propiedad {nombre} no es numérica: se ignora"));
            continue;
        };
        if let Some(defecto) = defecto_inerte {
            // Con ShaderLab, _ZWrite/_SrcBlend/… alimentan los
            // comandos [_Prop] del pase: no son inertes.
            if shaderlab.is_none() && (x - defecto).abs() > TOLERANCIA_INERTE {
                avisos.push(sin_equivalente(nombre));
            }
            continue;
        }
        match nombre {
            "_Metallic" => datos.metallic = x.clamp(0.0, 1.0),
            "_BumpScale" => datos.normal_scale = x,
            "_OcclusionStrength" => datos.occlusion_strength = x.clamp(0.0, 1.0),
            "_Cutoff" => datos.alpha_cutoff = x,
            "_AlphaClip" => {
                if x >= 0.5 {
                    datos.alpha_clip = true;
                }
            }
            "_Cull" => match x.round() as i64 {
                0 => datos.cull = "both".to_string(),
                1 => datos.cull = "front".to_string(),
                2 => datos.cull = "back".to_string(),
                _ => avisos.push(sin_equivalente(nombre)),
            },
            "_ReceiveShadows" => datos.receive_shadows = x >= 0.5,
            "_SpecularHighlights" => datos.specular_highlights = x >= 0.5,
            "_EnvironmentReflections" => datos.env_reflections = x >= 0.5,
            "_BlendModePreserveSpecular" => datos.preserve_specular = x >= 0.5,
            n if n == shader.suavidad() => {
                datos.roughness = (1.0 - x).clamp(0.0, 1.0);
            }
            _ => {
                // Único caso restante: shader.modo().
                datos.transparent = shader.transparente(x, avisos);
                if shader.recorte(x) {
                    datos.alpha_clip = true;
                }
            }
        }
    }

    for (nombre, valor) in &propiedades.colores {
        let nombre = nombre.as_str();
        if nombre == shader.color_gemelo() {
            continue;
        }
        if nombre == "_SpecColor" {
            if flujo_especular {
                avisos.push(sin_equivalente(nombre));
            }
            continue;
        }
        let es_base = nombre == shader.color_base();
        if !es_base && nombre != "_EmissionColor" {
            if !shaderlab.is_some_and(|sl| sl.colores.iter().any(|c| c == nombre)) {
                avisos.push(sin_equivalente(nombre));
            }
            continue;
        }
        let Some(rgba) = color(valor) else {
            avisos.push(format!("el color {nombre} tiene un formato no reconocido: se ignora"));
            continue;
        };
        if es_base {
            datos.albedo = rgba;
        } else {
            let (rgb, intensidad) = emision([rgba[0], rgba[1], rgba[2]]);
            datos.emissive = rgb;
            datos.emissive_intensity = intensidad;
        }
    }
}

/// Traduce el entorno de la textura principal: `m_Scale` → `tiling`,
/// `m_Offset` → `offset` (mismo convenio en Unity y en el motor) y
/// `m_Texture` → `texture` mediante el resolvedor.
fn aplicar_textura(
    datos: &mut MaterialData,
    nombre: &str,
    entorno: &Value,
    resolver: &dyn Fn(&str) -> Option<String>,
    avisos: &mut Vec<String>,
) {
    if let Some(escala) = entorno.get("m_Scale").and_then(vec2) {
        datos.tiling = escala;
    }
    if let Some(desplazamiento) = entorno.get("m_Offset").and_then(vec2) {
        datos.offset = desplazamiento;
    }
    if !tiene_textura(entorno) {
        return;
    }
    datos.texture = ruta_textura(nombre, entorno, resolver, avisos);
}

/// `false` si la ranura no tiene textura asignada: fileID 0, o GUID vacío o de ceros.
fn tiene_textura(entorno: &Value) -> bool {
    let file_id = entorno
        .get("m_Texture")
        .and_then(|t| t.get("fileID"))
        .and_then(entero)
        .unwrap_or(0);
    file_id != 0 && !guid_textura(entorno).bytes().all(|b| b == b'0')
}

fn guid_textura(entorno: &Value) -> String {
    entorno
        .get("m_Texture")
        .and_then(|t| t.get("guid"))
        .and_then(texto_escalar)
        .map(|g| g.to_string())
        .unwrap_or_default()
}

/// Resuelve la ruta de una ranura que ya pasó `tiene_textura`.
/// Si el GUID aún no está importado, avisa y devuelve cadena vacía.
fn ruta_textura(
    nombre: &str,
    entorno: &Value,
    resolver: &dyn Fn(&str) -> Option<String>,
    avisos: &mut Vec<String>,
) -> String {
    let guid = guid_textura(entorno);
    match resolver(&guid) {
        Some(ruta) => relativa_a_assets(&ruta),
        None => {
            avisos.push(format!(
                "la textura {nombre} (guid {guid}) aún no está importada"
            ));
            String::new()
        }
    }
}

/// Pasa una ruta relativa al proyecto ("Assets/...") a relativa a
/// `assets/`.
fn relativa_a_assets(ruta: &str) -> String {
    let ruta = ruta.replace('\\', "/");
    ruta.strip_prefix("Assets/")
        .unwrap_or(ruta.as_str())
        .to_string()
}

/// Emisión: con alguna componente > 1 (HDR), la intensidad es la
/// componente mayor y el rgb se normaliza por ella; si no, rgb tal cual
/// e intensidad 1 (0 si el color es negro).
fn emision(rgb: [f32; 3]) -> ([f32; 3], f32) {
    let maximo = rgb.iter().copied().fold(0.0_f32, f32::max);
    if maximo > 1.0 {
        (rgb.map(|c| c / maximo), maximo)
    } else {
        let negro = rgb.iter().all(|c| c.abs() <= f32::EPSILON);
        (rgb, if negro { 0.0 } else { 1.0 })
    }
}

fn sin_equivalente(nombre: &str) -> String {
    format!("propiedad sin equivalente en el material del motor: {nombre}")
}

/// Lee `{r, g, b, a}`; las componentes ausentes valen 0 (a = 1).
fn color(valor: &Value) -> Option<[f32; 4]> {
    if !matches!(valor, Value::Mapping(_)) {
        return None;
    }
    let componente = |clave: &str, defecto: f32| {
        valor.get(clave).and_then(numero).unwrap_or(defecto)
    };
    Some([
        componente("r", 0.0),
        componente("g", 0.0),
        componente("b", 0.0),
        componente("a", 1.0),
    ])
}

/// Lee `{x, y}`; exige ambas componentes.
fn vec2(valor: &Value) -> Option<[f32; 2]> {
    Some([numero(valor.get("x")?)?, numero(valor.get("y")?)?])
}

/// Texto de un escalar YAML (cadena, número o booleano).
fn texto_escalar(valor: &Value) -> Option<String> {
    match valor {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Coerción tolerante a `f32`: enteros, flotantes o cadenas numéricas.
/// Los valores no finitos se descartan.
pub(crate) fn numero(valor: &Value) -> Option<f32> {
    let x = match valor {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }?;
    x.is_finite().then_some(x as f32)
}

/// Coerción tolerante a entero (los flotantes se redondean).
pub(crate) fn entero(valor: &Value) -> Option<i64> {
    match valor {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|x| x.round() as i64)),
        Value::String(s) => {
            let s = s.trim();
            s.parse::<i64>()
                .ok()
                .or_else(|| s.parse::<f64>().ok().map(|x| x.round() as i64))
        }
        _ => None,
    }
}

pub(crate) fn error_conversion(ruta: &str, motivo: impl Into<String>) -> RipperError {
    RipperError::Conversion {
        ruta: ruta.to_string(),
        motivo: motivo.into(),
    }
}

/// Busca en documentos ya parseados el documento con nombre `clave`.
pub(crate) fn documento_raiz_docs(
    ruta: &str,
    docs: &[DocumentoUnity],
    clave: &str,
) -> Result<(Value, Vec<String>), RipperError> {
    docs.iter()
        .find(|d| d.nombre == clave)
        .map(|d| (d.valor.clone(), Vec::new()))
        .ok_or_else(|| error_conversion(ruta, format!("no se encontró el documento {clave}")))
}

/// Busca, en un archivo UnityYAML posiblemente multidocumento, el
/// documento cuyo mapa raíz tiene la clave `clave` y devuelve su valor.
pub(crate) fn documento_raiz(
    ruta: &str,
    texto: &str,
    clave: &str,
) -> Result<(Value, Vec<String>), RipperError> {
    let texto = entrecomillar_guids(texto.trim_start_matches('\u{feff}'));
    let mut error_yaml: Option<String> = None;
    for trozo in trocear_documentos(&texto) {
        match serde_yaml::from_str::<Value>(&trozo) {
            Ok(documento) => {
                if let Some(valor) = documento.get(clave) {
                    return Ok((valor.clone(), Vec::new()));
                }
            }
            Err(e) => {
                // Unity escribe a veces la misma clave dos veces en un
                // mapa (p. ej. varias `m_Texture` en un entorno de
                // textura) y serde_yaml lo rechaza; su lector lo
                // tolera. Se reintenta conservando la primera
                // aparición de cada clave duplicada.
                if e.to_string().contains("duplicate entry") {
                    let (depurado, quitadas) = deduplicar_claves(&trozo);
                    if quitadas > 0 {
                        if let Ok(documento) = serde_yaml::from_str::<Value>(&depurado) {
                            if let Some(valor) = documento.get(clave) {
                                let aviso = format!(
                                    "el YAML trae {quitadas} clave(s) duplicada(s) en un mismo mapa: se conserva la primera aparición de cada una"
                                );
                                return Ok((valor.clone(), vec![aviso]));
                            }
                        }
                    }
                }
                if error_yaml.is_none() {
                    error_yaml = Some(e.to_string());
                }
            }
        }
    }
    let motivo = match error_yaml {
        Some(e) => format!("no se encontró el documento {clave} (YAML inválido: {e})"),
        None => format!("no se encontró el documento {clave}"),
    };
    Err(error_conversion(ruta, motivo))
}

/// Quita las apariciones posteriores de claves repetidas dentro de
/// un mismo mapa en bloque (la segunda `m_Texture:` y su sub-bloque),
/// conservando la primera. Devuelve el texto y cuántas se quitaron.
/// Los mapas en flujo (`{...}`) no se tocan.
pub(crate) fn deduplicar_claves(texto: &str) -> (String, usize) {
    use std::collections::HashSet;
    // Marcos de mapas en bloque abiertos: (indentación de la clave,
    // claves ya vistas en ese mapa).
    let mut marcos: Vec<(usize, HashSet<String>)> = Vec::new();
    let mut salida: Vec<&str> = Vec::new();
    let mut quitadas = 0usize;
    // Si > 0, estamos descartando el sub-bloque de una clave
    // duplicada: se saltan las líneas más indentadas que ese valor.
    let mut descartando_desde: Option<usize> = None;

    for linea in texto.lines() {
        let indent = linea.len() - linea.trim_start_matches(' ').len();
        let contenido = linea.trim_start();
        if contenido.is_empty() || contenido.starts_with('#') {
            if descartando_desde.is_none() {
                salida.push(linea);
            }
            continue;
        }
        if let Some(corte) = descartando_desde {
            if indent > corte {
                continue;
            }
            descartando_desde = None;
        }
        // Al bajar la indentación se cierran los mapas más profundos.
        while marcos.last().is_some_and(|(i, _)| *i > indent) {
            marcos.pop();
        }
        // Entrada de secuencia: el ítem abre un mapa nuevo para sus
        // claves (a indentación + 2) y cierra los del ítem anterior.
        let (efectiva, resto) = if let Some(r) = contenido.strip_prefix("- ") {
            while marcos.last().is_some_and(|(i, _)| *i > indent + 2) {
                marcos.pop();
            }
            (indent + 2, r)
        } else if contenido == "-" {
            (indent + 2, "")
        } else {
            (indent, contenido)
        };
        if let Some(clave) = clave_de_linea(resto) {
            if marcos.last().is_some_and(|(i, _)| *i < efectiva) || marcos.is_empty() {
                marcos.push((efectiva, HashSet::new()));
            }
            if let Some((i, vistas)) = marcos.last_mut() {
                if *i == efectiva && !vistas.insert(clave) {
                    quitadas += 1;
                    descartando_desde = Some(indent);
                    continue;
                }
            }
        }
        salida.push(linea);
    }
    (salida.join("\n"), quitadas)
}

/// La clave de una línea `clave: ...` o `clave:` si la hay; las
/// claves de UnityYAML son identificadores simples.
fn clave_de_linea(resto: &str) -> Option<String> {
    let pos = resto.find(':')?;
    let clave = &resto[..pos];
    let tras = &resto[pos..];
    let clave_valida = !clave.is_empty()
        && clave
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if clave_valida && (tras == ":" || tras.starts_with(": ")) {
        Some(clave.to_string())
    } else {
        None
    }
}

/// Trocea por las líneas `--- !u!<class> &<fileID>` y descarta las
/// directivas `%YAML`/`%TAG`, cuyas etiquetas no interesan aquí.
fn trocear_documentos(texto: &str) -> Vec<String> {
    let mut trozos = Vec::new();
    let mut actual = String::new();
    for linea in texto.lines() {
        if linea.starts_with("---") {
            if !actual.trim().is_empty() {
                trozos.push(std::mem::take(&mut actual));
            }
            actual.clear();
            continue;
        }
        if linea.starts_with('%') {
            continue;
        }
        actual.push_str(linea);
        actual.push('\n');
    }
    if !actual.trim().is_empty() {
        trozos.push(actual);
    }
    trozos
}

/// Entrecomilla los valores `guid: <hex>` para que YAML no lea como
/// número un GUID de solo dígitos (perdería ceros y precisión).
pub(crate) fn entrecomillar_guids(texto: &str) -> String {
    const CLAVE: &str = "guid: ";
    let mut salida = String::with_capacity(texto.len() + 32);
    let mut resto = texto;
    while let Some(posicion) = resto.find(CLAVE) {
        let (antes, despues) = resto.split_at(posicion + CLAVE.len());
        salida.push_str(antes);
        let fin = despues
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(despues.len());
        if fin > 0 {
            salida.push('"');
            salida.push_str(&despues[..fin]);
            salida.push('"');
        }
        resto = &despues[fin..];
    }
    salida.push_str(resto);
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID_MADERA: &str = "8a3f0c1d2e4b5a6978c0d1e2f3a4b5c6";

    fn resolver_prueba(guid: &str) -> Option<String> {
        match guid {
            GUID_MADERA => Some("Assets/Texturas/madera.png".to_string()),
            "c0ffee00c0ffee00c0ffee00c0ffee00" => Some("Assets/Cristal.png".to_string()),
            _ => None,
        }
    }

    fn exito<T>(r: Result<T, RipperError>) -> T {
        match r {
            Ok(v) => v,
            Err(RipperError::Conversion { motivo, .. }) => panic!("conversión fallida: {motivo}"),
            Err(_) => panic!("error inesperado"),
        }
    }

    fn cerca(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn cerca_n(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| cerca(*x, *y))
    }

    fn tiene(avisos: &[String], texto: &str) -> bool {
        avisos.contains(&texto.to_owned())
    }

    fn comprobar_madera(m: &MaterialData) {
        assert!(cerca_n(&m.albedo, &[1.0, 0.5, 0.25, 1.0]));
        assert_eq!(m.texture, "Texturas/madera.png");
        assert!(cerca_n(&m.tiling, &[2.0, 2.0]));
        assert!(cerca_n(&m.offset, &[0.25, 0.5]));
        assert!(cerca(m.metallic, 0.5));
        assert!(cerca(m.roughness, 0.25));
        assert!(cerca_n(&m.emissive, &[0.0, 0.0, 0.0]));
        assert!(cerca(m.emissive_intensity, 0.0));
        assert!(!m.transparent);
    }

    const STANDARD_ACTUAL: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!114 &3
MonoBehaviour:
  m_Name: Ajeno
--- !u!21 &2100000
Material:
  serializedVersion: 6
  m_Name: Madera
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_ShaderKeywords:
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _MainTex:
        m_Texture: {fileID: 2800000, guid: 8a3f0c1d2e4b5a6978c0d1e2f3a4b5c6, type: 3}
        m_Scale: {x: 2, y: 2}
        m_Offset: {x: 0.25, y: 0.5}
    m_Floats:
    - _Glossiness: 0.75
    - _Metallic: 0.5
    - _Mode: 0
    m_Colors:
    - _Color: {r: 1, g: 0.5, b: 0.25, a: 1}
    - _EmissionColor: {r: 0, g: 0, b: 0, a: 1}
"#;

    const STANDARD_V2: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  serializedVersion: 3
  m_Name: Madera
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_SavedProperties:
    serializedVersion: 2
    m_TexEnvs:
    - first:
        name: _MainTex
      second:
        m_Texture: {fileID: 2800000, guid: 8a3f0c1d2e4b5a6978c0d1e2f3a4b5c6, type: 3}
        m_Scale: {x: 2, y: 2}
        m_Offset: {x: 0.25, y: 0.5}
    m_Floats:
    - first:
        name: _Glossiness
      second: 0.75
    - first:
        name: _Metallic
      second: 0.5
    - first:
        name: _Mode
      second: 0
    m_Colors:
    - first:
        name: _Color
      second: {r: 1, g: 0.5, b: 0.25, a: 1}
    - first:
        name: _EmissionColor
      second: {r: 0, g: 0, b: 0, a: 1}
"#;

    #[test]
    fn standard_forma_actual() {
        let (m, avisos) = exito(convertir_material("Madera.mat", STANDARD_ACTUAL, &resolver_prueba));
        comprobar_madera(&m);
        assert!(avisos.is_empty(), "{avisos:?}");
    }

    #[test]
    fn standard_forma_first_second_da_lo_mismo() {
        let (actual, _) = exito(convertir_material("Madera.mat", STANDARD_ACTUAL, &resolver_prueba));
        let (v2, avisos) = exito(convertir_material("Madera.mat", STANDARD_V2, &resolver_prueba));
        comprobar_madera(&v2);
        assert!(avisos.is_empty(), "{avisos:?}");
        assert!(cerca_n(&actual.albedo, &v2.albedo));
        assert_eq!(actual.texture, v2.texture);
        assert!(cerca_n(&actual.tiling, &v2.tiling));
        assert!(cerca_n(&actual.offset, &v2.offset));
        assert!(cerca(actual.metallic, v2.metallic));
        assert!(cerca(actual.roughness, v2.roughness));
        assert!(cerca_n(&actual.emissive, &v2.emissive));
        assert!(cerca(actual.emissive_intensity, v2.emissive_intensity));
        assert_eq!(actual.transparent, v2.transparent);
    }

    #[test]
    fn urp_lit_transparente() {
        let texto = r#"--- !u!21 &2100000
Material:
  m_Name: Cristal
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _BaseMap:
        m_Texture: {fileID: 2800000, guid: c0ffee00c0ffee00c0ffee00c0ffee00, type: 3}
        m_Scale: {x: 3, y: 1}
        m_Offset: {x: 0, y: 0.5}
    m_Floats:
    - _Metallic: 0
    - _Smoothness: 0.9
    - _Surface: 1
    m_Colors:
    - _BaseColor: {r: 0.2, g: 0.4, b: 0.6, a: 0.5}
"#;
        let (m, avisos) = exito(convertir_material("Cristal.mat", texto, &resolver_prueba));
        assert!(cerca_n(&m.albedo, &[0.2, 0.4, 0.6, 0.5]));
        assert_eq!(m.texture, "Cristal.png");
        assert!(cerca_n(&m.tiling, &[3.0, 1.0]));
        assert!(cerca_n(&m.offset, &[0.0, 0.5]));
        assert!(cerca(m.metallic, 0.0));
        assert!(cerca(m.roughness, 0.1));
        assert!(m.transparent);
        assert!(avisos.is_empty(), "{avisos:?}");
    }

    #[test]
    fn emision_hdr() {
        let texto = r#"Material:
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_SavedProperties:
    m_Colors:
    - _EmissionColor: {r: 2, g: 1, b: 0.5, a: 1}
"#;
        let (m, avisos) = exito(convertir_material("Lava.mat", texto, &resolver_prueba));
        assert!(cerca(m.emissive_intensity, 2.0));
        assert!(cerca_n(&m.emissive, &[1.0, 0.5, 0.25]));
        assert!(avisos.is_empty(), "{avisos:?}");
    }

    #[test]
    fn shader_desconocido_convierte_generico() {
        let texto = r#"Material:
  m_Shader: {fileID: 4800000, guid: 1234abcd1234abcd1234abcd1234abcd, type: 3}
  m_SavedProperties:
    m_TexEnvs:
    - _BaseMap:
        m_Texture: {fileID: 2800000, guid: c0ffee00c0ffee00c0ffee00c0ffee00, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _Smoothness: 0.25
    - _Surface: 1
    m_Colors:
    - _BaseColor: {r: 1, g: 0, b: 0, a: 1}
"#;
        let (m, avisos) = exito(convertir_material("Raro.mat", texto, &resolver_prueba));
        assert!(cerca_n(&m.albedo, &[1.0, 0.0, 0.0, 1.0]));
        assert_eq!(m.texture, "Cristal.png");
        assert!(cerca(m.roughness, 0.75));
        assert!(m.transparent);
        assert!(tiene(
            &avisos,
            "shader sin mapa de propiedades (guid 1234abcd1234abcd1234abcd1234abcd fileID 4800000): se convierte por propiedades convencionales"
        ));
        // Mismo GUID que Standard pero otro fileID (p. ej. Specular):
        // también convierte genérico con aviso, no error.
        let especular = r#"Material:
  m_Shader: {fileID: 45, guid: 0000000000000000f000000000000000, type: 0}
"#;
        let (_, avisos) = exito(convertir_material("Especular.mat", especular, &resolver_prueba));
        assert!(avisos.iter().any(|a| a.contains("shader sin mapa de propiedades")));
    }

    #[test]
    fn propiedades_ajenas_avisan() {
        // Propiedades que el motor no representa Y que traen datos:
        // una textura real en una ranura sin equivalente, un flotante
        // desconocido y un color desconocido. (Las ranuras vacías y
        // los equivalentes nuevos —_BumpMap, _OcclusionMap,
        // _BumpScale— ya no avisan: ver los tests de R-A.)
        let texto = r#"Material:
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_SavedProperties:
    m_TexEnvs:
    - _ParallaxMap:
        m_Texture: {fileID: 2800000, guid: 12345678901234567890123456789012, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _CustomFloat: 2
    m_Colors:
    - _CustomColor: {r: 1, g: 0, b: 0, a: 1}
"#;
        let (_, avisos) = exito(convertir_material("Roca.mat", texto, &resolver_prueba));
        assert!(tiene(&avisos, "propiedad sin equivalente en el material del motor: _ParallaxMap"));
        assert!(tiene(&avisos, "propiedad sin equivalente en el material del motor: _CustomFloat"));
        assert!(tiene(&avisos, "propiedad sin equivalente en el material del motor: _CustomColor"));
    }

    #[test]
    fn textura_no_resuelta_avisa_y_queda_vacia() {
        // GUID de solo dígitos: debe llegar intacto al resolvedor y al aviso.
        let texto = r#"Material:
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_SavedProperties:
    m_TexEnvs:
    - _MainTex:
        m_Texture: {fileID: 2800000, guid: 12345678901234567890123456789012, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
"#;
        let (m, avisos) = exito(convertir_material("Sin.mat", texto, &resolver_prueba));
        assert_eq!(m.texture, "");
        assert!(tiene(
            &avisos,
            "la textura _MainTex (guid 12345678901234567890123456789012) aún no está importada"
        ));
    }

    #[test]
    fn sin_documento_material_es_error() {
        match convertir_material("X.mat", "MonoBehaviour:\n  m_Name: X\n", &resolver_prueba) {
            Err(RipperError::Conversion { motivo, .. }) => {
                assert!(motivo.contains("no se encontró el documento Material"));
            }
            _ => panic!("se esperaba error de conversión"),
        }
    }

    #[test]
    fn claves_duplicadas_se_toleran_conservando_la_primera() {
        // Caso real (Synty Polygon Kaiju, Kaiju_02_01_A.mat): Unity
        // escribe varias `m_Texture` en el mismo entorno; serde_yaml
        // lo rechaza y el conversor reintenta sin las repetidas.
        let texto = r#"Material:
  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}
  m_SavedProperties:
    m_TexEnvs:
    - _MainTex:
        m_Texture: {fileID: 2800000, guid: 8a3f0c1d2e4b5a6978c0d1e2f3a4b5c6, type: 3}
        m_Texture: {fileID: 2800000, guid: c0ffee00c0ffee00c0ffee00c0ffee00, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
"#;
        let (m, avisos) = exito(convertir_material("Dup.mat", texto, &resolver_prueba));
        assert_eq!(m.texture, "Texturas/madera.png");
        assert!(avisos.iter().any(|a| a.contains("duplicada")));
    }

    // ── Paquete R-A: mapeos nuevos y silencio inerte ──
    // Estos tests llaman a `convertir_material` directamente con un resolvedor
    // propio: las firmas de `exito`, `resolver_prueba`, `cerca` y el guid de
    // STANDARD_ACTUAL no estaban en el contexto, y así no se depende de ellos.

    const GUID_TEXTURA_R_A: &str = "5f3c9e1a2b4d4c6e8a0b1c2d3e4f5a6b";
    const RUTA_TEXTURA_R_A: &str = "Assets/Texturas/Prueba.png";

    fn convertir_r_a(texto: &str) -> (MaterialData, Vec<String>) {
        let resolver = |guid: &str| (guid == GUID_TEXTURA_R_A).then(|| RUTA_TEXTURA_R_A.to_string());
        match convertir_material("Assets/Materiales/Prueba.mat", texto, &resolver) {
            Ok(r) => r,
            Err(_) => panic!("la conversión debía tener éxito"),
        }
    }

    const URP_LIT_COMPLETO: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  serializedVersion: 8
  m_ObjectHideFlags: 0
  m_Name: Naranja
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _BaseMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    - _BumpMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    - _EmissionMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    - _MainTex:
        m_Texture: {fileID: 2800000, guid: 5f3c9e1a2b4d4c6e8a0b1c2d3e4f5a6b, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    - _MetallicGlossMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    - _OcclusionMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _BumpScale: 1
    - _Cull: 2
    - _Cutoff: 0.5
    - _Glossiness: 0
    - _GlossMapScale: 0
    - _GlossyReflections: 0
    - _Metallic: 0
    - _OcclusionStrength: 1
    - _Smoothness: 0.5
    - _WorkflowMode: 1
    - _ZWrite: 1
    m_Colors:
    - _BaseColor: {r: 1, g: 0.52, b: 0, a: 1}
    - _Color: {r: 1, g: 0.52, b: 0, a: 1}
    - _SpecColor: {r: 0.2, g: 0.2, b: 0.2, a: 1}
";

    #[test]
    fn urp_lit_completo_sin_avisos() {
        let (datos, avisos) = convertir_r_a(URP_LIT_COMPLETO);
        let esperado = [1.0_f32, 0.52, 0.0, 1.0];
        for (canal, (a, e)) in datos.albedo.iter().zip(esperado).enumerate() {
            assert!((a - e).abs() < 1e-6, "albedo[{canal}] = {a}, esperado {e}");
        }
        assert!(
            (datos.roughness - 0.5).abs() < 1e-6,
            "roughness = {}",
            datos.roughness
        );
        assert_eq!(datos.cull, "back");
        assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
    }

    const URP_BUMP_CON_TEXTURA: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  serializedVersion: 8
  m_ObjectHideFlags: 0
  m_Name: ConNormal
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _BumpMap:
        m_Texture: {fileID: 2800000, guid: 5f3c9e1a2b4d4c6e8a0b1c2d3e4f5a6b, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _Metallic: 0
    m_Colors:
    - _BaseColor: {r: 1, g: 1, b: 1, a: 1}
";

    #[test]
    fn urp_bump_con_textura_mapea_normal() {
        let (datos, avisos) = convertir_r_a(URP_BUMP_CON_TEXTURA);
        assert_eq!(datos.normal_texture, relativa_a_assets(RUTA_TEXTURA_R_A));
        assert!(!datos.normal_texture.is_empty());
        assert!(
            !avisos.iter().any(|a| a.contains("_BumpMap")),
            "avisos inesperados por _BumpMap: {avisos:?}"
        );
    }

    const URP_METALLIC_GLOSS_CON_TEXTURA: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  serializedVersion: 8
  m_ObjectHideFlags: 0
  m_Name: ConMetallicGloss
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _MetallicGlossMap:
        m_Texture: {fileID: 2800000, guid: 5f3c9e1a2b4d4c6e8a0b1c2d3e4f5a6b, type: 3}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _Metallic: 0
    m_Colors:
    - _BaseColor: {r: 1, g: 1, b: 1, a: 1}
";

    #[test]
    fn metallic_gloss_con_textura_avisa_y_no_mapea() {
        let (datos, avisos) = convertir_r_a(URP_METALLIC_GLOSS_CON_TEXTURA);
        assert!(datos.metallic_roughness_texture.is_empty());
        assert_eq!(avisos.len(), 1, "avisos: {avisos:?}");
        assert!(
            avisos[0].contains("empaquetado de canales"),
            "aviso: {}",
            avisos[0]
        );
    }

    const URP_ZWRITE_CERO: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  serializedVersion: 8
  m_ObjectHideFlags: 0
  m_Name: SinZWrite
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs:
    - _BaseMap:
        m_Texture: {fileID: 0}
        m_Scale: {x: 1, y: 1}
        m_Offset: {x: 0, y: 0}
    m_Floats:
    - _ZWrite: 0
    m_Colors:
    - _BaseColor: {r: 1, g: 1, b: 1, a: 1}
";

    #[test]
    fn zwrite_cero_avisa() {
        let (_, avisos) = convertir_r_a(URP_ZWRITE_CERO);
        assert_eq!(avisos.len(), 1, "avisos: {avisos:?}");
        assert!(avisos[0].contains("_ZWrite"), "aviso: {}", avisos[0]);
    }

    const SKYBOX_PROCEDURAL: &str = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!21 &2100000\nMaterial:\n  serializedVersion: 6\n  m_Name: CieloDia\n  m_Shader: {fileID: 106, guid: 0000000000000000f000000000000000, type: 0}\n  m_ShaderKeywords: _SUNDISK_HIGH_QUALITY\n  m_SavedProperties:\n    serializedVersion: 3\n    m_TexEnvs: []\n    m_Floats:\n    - _Glossiness: 0.5\n    - _Metallic: 0\n    - _Mode: 0\n    - _AtmosphereThickness: 1\n    - _Exposure: 1\n    - _SunDisk: 2\n    - _SunSize: 0.05\n    - _SunSizeConvergence: 5\n    m_Colors:\n    - _Color: {r: 1, g: 1, b: 1, a: 1}\n    - _GroundColor: {r: 0.321, g: 0.367, b: 0.441, a: 1}\n    - _SkyTint: {r: 0.187, g: 0.252, b: 0.257, a: 1}\n";

    #[test]
    fn skybox_procedural_fileid_106_mapea_propiedades() {
        let (datos, avisos) = convertir_r_a(SKYBOX_PROCEDURAL);
        assert_eq!(datos.skybox_kind, "procedural");
        assert!(cerca_n(&datos.skybox_tint, &[0.187, 0.252, 0.257]));
        assert!(cerca_n(&datos.skybox_ground, &[0.321, 0.367, 0.441]));
        assert!(cerca(datos.skybox_exposure, 1.0));
        assert!(cerca(datos.skybox_atmosphere, 1.0));
        assert_eq!(datos.skybox_sun_disk, 2);
        assert!(cerca(datos.skybox_sun_size, 0.05));
        assert!(cerca(datos.skybox_sun_convergence, 5.0));
        assert!(avisos.is_empty(), "avisos: {avisos:?}");
    }

    #[test]
    fn skybox_procedural_sin_propiedades_usa_defaults_unity() {
        let texto = SKYBOX_PROCEDURAL.replace(
            "    m_Floats:\n    - _Glossiness: 0.5\n    - _Metallic: 0\n    - _Mode: 0\n    - _AtmosphereThickness: 1\n    - _Exposure: 1\n    - _SunDisk: 2\n    - _SunSize: 0.05\n    - _SunSizeConvergence: 5\n",
            "    m_Floats: []\n",
        );
        let (datos, _) = convertir_r_a(&texto);
        assert_eq!(datos.skybox_kind, "procedural");
        assert!(cerca(datos.skybox_exposure, 1.3));
        assert_eq!(datos.skybox_sun_disk, 2);
        assert!(cerca(datos.skybox_sun_size, 0.04));
    }

    const SKYBOX_CUBEMAP: &str = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!21 &2100000\nMaterial:\n  serializedVersion: 6\n  m_Name: CieloCubo\n  m_Shader: {fileID: 103, guid: 0000000000000000f000000000000000, type: 0}\n  m_SavedProperties:\n    serializedVersion: 3\n    m_TexEnvs:\n    - _Tex:\n        m_Texture: {fileID: 8900000, guid: 8a3f0c1d2e4b5a6978c0d1e2f3a4b5c6, type: 3}\n        m_Scale: {x: 1, y: 1}\n        m_Offset: {x: 0, y: 0}\n    m_Floats:\n    - _Exposure: 1\n    - _Rotation: 0\n    m_Colors:\n    - _Tint: {r: 0.5, g: 0.5, b: 0.5, a: 0.5}\n";

    #[test]
    fn skybox_no_procedural_avisa_y_queda_no_soportado() {
        let (datos, avisos) = convertir_r_a(SKYBOX_CUBEMAP);
        assert_eq!(datos.skybox_kind, "unsupported");
        assert_eq!(avisos.len(), 1, "avisos: {avisos:?}");
        assert!(avisos[0].contains("Skybox/* no procedural"), "aviso: {}", avisos[0]);
    }
}
