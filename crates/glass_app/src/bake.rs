//! El horneado vive en glass_mcp::bake (compartido con la
//! tool MCP glass_bake_lightmap); aquí queda el cargador de
//! runtime y la re-exportación para la ruta GLASS_BAKE.
pub use glass_mcp::bake::bake_scene_lightmap;

/// Lightmap cargado en runtime para una escena: el atlas y, por
/// entidad horneada (mismo orden que `entities`), sus grupos
/// (eje, signo) con sub-rect y cotas de mundo.
pub struct LightmapRuntime {
    pub atlas_size: u32,
    pub rgba: Vec<u8>,
    pub entities: Vec<u64>,
    pub groups: Vec<Vec<glass_core::lightmap::LmGroupRect>>,
}

/// Carga `assets/lightmaps/<escena>.lm.json` + `.lm.png` si existen
/// para la escena dada (ruta del .scene.json). None si no hay bake.
pub fn load_lightmap_runtime(scene_path: &str) -> Option<LightmapRuntime> {
    let stem = std::path::Path::new(scene_path)
        .file_stem()?
        .to_string_lossy()
        .replace(".scene", "");
    let json_path = format!("assets/lightmaps/{stem}.lm.json");
    let png_path = format!("assets/lightmaps/{stem}.lm.png");
    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).ok()?).ok()?;
    let img = image::open(&png_path).ok()?.to_rgba8();
    let atlas_size = meta["atlas_size"].as_u64()? as u32;
    if img.width() != atlas_size || img.height() != atlas_size {
        return None;
    }
    let entities: Vec<u64> = meta["entities"]
        .as_array()?
        .iter()
        .filter_map(|v| v.as_u64())
        .collect();
    let mut groups = Vec::with_capacity(entities.len());
    for ent_groups in meta["groups"].as_array()? {
        let mut gs = Vec::new();
        for g in ent_groups.as_array()? {
            gs.push(glass_core::lightmap::LmGroupRect {
                axis: g["axis"].as_u64()? as u8,
                negative: g["negative"].as_bool()?,
                x: g["x"].as_u64()? as u32,
                y: g["y"].as_u64()? as u32,
                w: g["w"].as_u64()? as u32,
                h: g["h"].as_u64()? as u32,
                min_u: g["min_u"].as_f64()? as f32,
                max_u: g["max_u"].as_f64()? as f32,
                min_v: g["min_v"].as_f64()? as f32,
                max_v: g["max_v"].as_f64()? as f32,
            });
        }
        groups.push(gs);
    }
    if groups.len() != entities.len() {
        return None;
    }
    Some(LightmapRuntime {
        atlas_size,
        rgba: img.into_raw(),
        entities,
        groups,
    })
}

/// Lightmap importado de la escena (entidades con `mesh.lightmap`):
/// decodifica el atlas (EXR half/PIZ o PNG) del primer atlas
/// referenciado y devuelve RGBA sRGB + ST por entidad de ese atlas.
/// Multi-atlas es deuda declarada: entidades de otros atlas no se
/// publican en este tramo. HDR >1 se recorta al pasar a sRGB8.
pub fn load_imported_lightmap(
    entities: &[glass_core::scene::EntityData],
) -> Option<(Vec<u8>, u32, u32, Vec<(u64, [f32; 4])>)> {
    let primero = entities.iter().find_map(|e| e.mesh.as_ref()?.lightmap.as_ref())?;
    let atlas = primero.atlas.clone();
    let ruta = [atlas.clone(), format!("assets/{atlas}")]
        .into_iter()
        .find(|r| std::path::Path::new(r).exists())?;
    let bytes = std::fs::read(&ruta).ok()?;
    let img = match image::load_from_memory(&bytes) {
        Ok(i) => i.to_rgba32f(),
        Err(e) => { log::error!("Lightmap importado {ruta} no decodifica: {e}"); return None; }
    };
    let (w, h) = (img.width(), img.height());
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in img.pixels() {
        for ch in 0..3 {
            let l = px.0[ch].clamp(0.0, 1.0);
            let s = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            rgba.push((s * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    let sts: Vec<(u64, [f32; 4])> = entities
        .iter()
        .filter_map(|e| {
            let lm = e.mesh.as_ref()?.lightmap.as_ref()?;
            (lm.atlas == atlas).then_some((e.id, lm.st))
        })
        .collect();
    if sts.is_empty() { return None; }
    log::info!("Lightmap importado {ruta}: {w}x{h}, {} entidades", sts.len());
    Some((rgba, w, h, sts))
}
