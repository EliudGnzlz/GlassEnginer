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

/// Resuelve la ruta de un atlas importado: la escena guarda la ruta
/// relativa a la carpeta de assets del proyecto (p. ej.
/// `NeoFPS/.../Lightmap-0_comp_light.png`), así que con el editor
/// lanzado desde el repo y el proyecto en otra carpeta hay que
/// resolver contra la raíz del proyecto, no contra el CWD. Esa
/// carpeta es `assets/` en proyectos GlassEnginer y `Assets/` con
/// mayúscula en proyectos importados tipo Unity; en Linux, sensible
/// a mayúsculas, hay que probar ambas. Orden:
/// `<raíz>/assets/<atlas>`, `<raíz>/Assets/<atlas>`,
/// `<raíz>/<atlas>`, `<atlas>`, `assets/<atlas>` y
/// `Assets/<atlas>` (CWD, vía `--scene`/standalone de siempre).
fn resolver_ruta_atlas(
    atlas: &str,
    raiz_proyecto: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let mut candidatas: Vec<std::path::PathBuf> = Vec::new();
    if let Some(raiz) = raiz_proyecto {
        candidatas.push(raiz.join("assets").join(atlas));
        candidatas.push(raiz.join("Assets").join(atlas));
        candidatas.push(raiz.join(atlas));
    }
    candidatas.push(std::path::PathBuf::from(atlas));
    candidatas.push(std::path::PathBuf::from("assets").join(atlas));
    candidatas.push(std::path::PathBuf::from("Assets").join(atlas));
    candidatas.into_iter().find(|r| r.exists())
}

/// LUT lineal→byte sRGB: 65536 entradas calculadas una sola vez con
/// la fórmula sRGB exacta. Sustituye 3 `powf` por píxel al decodificar
/// atlas (varios megapíxeles) por una indexación; el error frente a
/// `powf` directo es ≤1 en el byte final (test de barrido abajo).
fn lut_lineal_a_srgb() -> &'static [u8; 65536] {
    static LUT: std::sync::OnceLock<[u8; 65536]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = [0u8; 65536];
        for (i, entrada) in lut.iter_mut().enumerate() {
            let l = i as f32 / 65535.0;
            let s = if l <= 0.003_130_8 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            };
            *entrada = (s * 255.0).round() as u8;
        }
        lut
    })
}

/// Canal lineal (HDR recortado a [0,1]) → byte sRGB vía LUT.
/// NaN → 0: un texel corrupto no debe propagar un índice inválido.
fn lineal_a_srgb_byte(l: f32) -> u8 {
    if l.is_nan() {
        return 0;
    }
    let indice = (l.clamp(0.0, 1.0) * 65535.0).round() as usize;
    lut_lineal_a_srgb()[indice]
}

/// Lightmaps importados listos para subir: capas del atlas y
/// (entidad, ST, capa) por entidad con lightmap.
type LightmapsImportados = Option<(
    Vec<glass_renderer::mesh::GltfImageData>,
    Vec<(u64, [f32; 4], u32)>,
)>;

/// Lightmaps importados de la escena (entidades con
/// `mesh.lightmap`): decodifica TODOS los atlas referenciados
/// (EXR half/PIZ o PNG), los normaliza a un tamaño común con
/// padding (el texture array exige capas iguales) ajustando el ST
/// de cada entidad, y devuelve capas + (entidad, ST, capa).
/// HDR >1 se recorta al pasar a sRGB8 (deuda declarada).
pub fn load_imported_lightmaps(
    entities: &[glass_core::scene::EntityData],
    raiz_proyecto: Option<&std::path::Path>,
) -> LightmapsImportados {
    // Atlas únicos en orden de índice Unity y ruta: capa estable.
    let mut atlas_unicos: Vec<(i32, String)> = Vec::new();
    for e in entities {
        if let Some(lm) = e.mesh.as_ref().and_then(|m| m.lightmap.as_ref()) {
            let clave = (lm.index, lm.atlas.clone());
            if !atlas_unicos.contains(&clave) {
                atlas_unicos.push(clave);
            }
        }
    }
    if atlas_unicos.is_empty() {
        return None;
    }
    atlas_unicos.sort();
    // Decodificación en paralelo entre núcleos (como la fase CPU de
    // la carga de modelos): leer + decodificar + convertir a sRGB no
    // toca la GPU ni estado compartido, y en serie eran decenas de
    // atlas de 1024² en el hilo del frame al abrir la escena — el
    // trabajo que Unity manda a su hilo de carga en segundo plano.
    // El orden de `atlas_unicos` se conserva (capa estable) y el
    // conteo de ausentes/errores es el mismo que en serie.
    let t_decode = std::time::Instant::now();
    let rutas: Vec<Option<std::path::PathBuf>> = atlas_unicos
        .iter()
        .map(|(_, atlas)| resolver_ruta_atlas(atlas, raiz_proyecto))
        .collect();
    let atlas_ausentes = rutas.iter().filter(|r| r.is_none()).count();
    let decodificar = |ruta: &Option<std::path::PathBuf>| {
        ruta.as_ref().and_then(|ruta| {
            let bytes = std::fs::read(ruta).ok()?;
            match image::load_from_memory(&bytes) {
                Ok(i) => {
                    let img = i.to_rgba32f();
                    let (w, h) = (img.width(), img.height());
                    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                    for px in img.pixels() {
                        for &canal in &px.0[..3] {
                            rgba.push(lineal_a_srgb_byte(canal));
                        }
                        rgba.push(255);
                    }
                    Some((w, h, rgba))
                }
                Err(e) => {
                    log::error!(
                        "Lightmap importado {} no decodifica: {e}",
                        ruta.display()
                    );
                    None
                }
            }
        })
    };
    let decodificados: Vec<Option<(u32, u32, Vec<u8>)>> = if rutas.len() > 1 {
        let hilos = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(rutas.len());
        let trozo = rutas.len().div_ceil(hilos);
        std::thread::scope(|s| {
            let handles: Vec<_> = rutas
                .chunks(trozo)
                .map(|parte| {
                    s.spawn(|| {
                        glass_core::hilo_crash::preparar_hilo_actual();
                        parte.iter().map(&decodificar).collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        })
    } else {
        rutas.iter().map(&decodificar).collect()
    };
    let (mut max_w, mut max_h) = (0u32, 0u32);
    for (w, h, _) in decodificados.iter().flatten() {
        max_w = max_w.max(*w);
        max_h = max_h.max(*h);
    }
    if atlas_ausentes > 0 {
        // Sin este aviso, una escena con lightmaps cuyos atlas no se
        // encuentran (proyecto movido, CWD distinto) se veía igual
        // que una sin lightmaps: conteos en la escena, nada muestreado.
        log::warn!(
            "Lightmaps importados: {atlas_ausentes} de {} atlas no encontrados en disco (raíz de proyecto: {})",
            atlas_unicos.len(),
            raiz_proyecto
                .map(|r| r.display().to_string())
                .unwrap_or_else(|| "ninguna".to_string())
        );
    }
    if max_w == 0 || max_h == 0 {
        return None;
    }
    // Capas con padding arriba a la izquierda (filas de imagen
    // desde arriba); el ST se ajusta en `st_con_padding`.
    let mut capas = Vec::new();
    let mut capa_de_atlas: Vec<Option<u32>> = Vec::new();
    // Dimensiones por atlas para el ajuste de ST de abajo (las capas
    // se mueven, ya no se puede leer de `decodificados`).
    let mut dimensiones: Vec<Option<(u32, u32)>> = Vec::new();
    for decodificado in decodificados {
        match decodificado {
            Some((w, h, rgba)) => {
                dimensiones.push(Some((w, h)));
                // Una sola copia: el atlas que ya trae el tamaño
                // común se mueve tal cual; solo el menor paga la
                // capa con padding (antes todos pagaban una copia
                // extra de megapíxeles en el hilo del frame).
                let capa = if w == max_w && h == max_h {
                    rgba
                } else {
                    let mut capa = vec![0u8; (max_w * max_h * 4) as usize];
                    for fila in 0..h {
                        let src = (fila * w * 4) as usize;
                        let dst = (fila * max_w * 4) as usize;
                        capa[dst..dst + (w * 4) as usize]
                            .copy_from_slice(&rgba[src..src + (w * 4) as usize]);
                    }
                    capa
                };
                capa_de_atlas.push(Some(capas.len() as u32));
                capas.push(glass_renderer::mesh::GltfImageData {
                    width: max_w,
                    height: max_h,
                    rgba: capa,
                });
            }
            None => {
                dimensiones.push(None);
                capa_de_atlas.push(None);
            }
        }
    }
    let mut entidades = Vec::new();
    for e in entities {
        let Some(lm) = e.mesh.as_ref().and_then(|m| m.lightmap.as_ref()) else {
            continue;
        };
        let Some(pos) = atlas_unicos
            .iter()
            .position(|(i, a)| *i == lm.index && a == &lm.atlas)
        else {
            continue;
        };
        let (Some(capa), Some((w, h))) = (capa_de_atlas[pos], dimensiones[pos]) else {
            continue;
        };
        entidades.push((e.id, st_con_padding(lm.st, w, h, max_w, max_h), capa));
    }
    if entidades.is_empty() {
        return None;
    }
    log::info!(
        "Lightmaps importados: {} atlas ({}x{}), {} entidades (decode+conversión en {:.1} ms)",
        capas.len(),
        max_w,
        max_h,
        entidades.len(),
        t_decode.elapsed().as_secs_f64() * 1000.0
    );
    Some((capas, entidades))
}

/// Ajusta un lightmapST cuando su atlas (w×h) se rellena con
/// padding hasta (max_w×max_h) anclado arriba a la izquierda.
/// Medido en el físico multi-atlas: en este motor la v de textura
/// crece hacia abajo en filas de imagen (v=0 = primera fila), así
/// que el atlas menor ocupa la franja v en [0, h/max_h] y el ST
/// solo se escala, sin desplazamiento.
fn st_con_padding(st: [f32; 4], w: u32, h: u32, max_w: u32, max_h: u32) -> [f32; 4] {
    let (sx, sy) = (w as f32 / max_w as f32, h as f32 / max_h as f32);
    [st[0] * sx, st[1] * sy, st[2] * sx, st[3] * sy]
}

#[cfg(test)]
mod tests {
    use super::{
        lineal_a_srgb_byte, load_imported_lightmaps, resolver_ruta_atlas, st_con_padding,
    };

    #[test]
    fn atlas_se_resuelve_contra_la_raiz_del_proyecto() {
        // La escena guarda la ruta relativa a assets/ del proyecto;
        // con el editor en otro CWD solo la raíz la encuentra.
        let raiz = std::env::temp_dir().join(format!(
            "glass-lm-atlas-test-{}",
            std::process::id()
        ));
        let dir = raiz.join("assets").join("Escena");
        std::fs::create_dir_all(&dir).unwrap();
        let archivo = dir.join("Lightmap-0_comp_light.png");
        std::fs::write(&archivo, b"png").unwrap();
        let resuelta = resolver_ruta_atlas(
            "Escena/Lightmap-0_comp_light.png",
            Some(&raiz),
        );
        assert_eq!(resuelta.as_deref(), Some(archivo.as_path()));
        // Proyecto importado tipo Unity: la carpeta es Assets/ con
        // mayúscula y la escena referencia sin prefijo; en Linux
        // solo la candidata con mayúscula lo encuentra.
        let raiz_unity = std::env::temp_dir().join(format!(
            "glass-lm-atlas-test-unity-{}",
            std::process::id()
        ));
        let dir_unity = raiz_unity.join("Assets").join("Escena");
        std::fs::create_dir_all(&dir_unity).unwrap();
        let archivo_unity = dir_unity.join("Lightmap-0_comp_light.png");
        std::fs::write(&archivo_unity, b"png").unwrap();
        let resuelta_unity = resolver_ruta_atlas(
            "Escena/Lightmap-0_comp_light.png",
            Some(&raiz_unity),
        );
        assert_eq!(
            resuelta_unity.as_deref(),
            Some(archivo_unity.as_path())
        );
        let _ = std::fs::remove_dir_all(&raiz_unity);
        // Sin raíz y sin archivo en el CWD: ausente, no inventado.
        assert!(resolver_ruta_atlas(
            "Escena/NoExiste_comp_light.png",
            Some(&raiz)
        )
        .is_none());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn st_padding_atlas_menor() {
        // Atlas 512x256 en capa 1024x1024: escala x a la mitad e
        // y a un cuarto, sin desplazamiento (v crece hacia abajo).
        let st = st_con_padding([0.5, 0.5, 0.25, 0.25], 512, 256, 1024, 1024);
        assert_eq!(st, [0.25, 0.125, 0.125, 0.0625]);
        // Sin padding, identidad.
        let st = st_con_padding([0.5, 0.5, 0.25, 0.25], 1024, 1024, 1024, 1024);
        assert_eq!(st, [0.5, 0.5, 0.25, 0.25]);
    }

    #[test]
    fn lut_srgb_contra_powf_diferencia_maxima_uno() {
        // Barrido denso de [0,1] contra la fórmula directa con powf.
        for i in 0..=100_000u32 {
            let l = i as f32 / 100_000.0;
            let s = if l <= 0.003_130_8 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            };
            let directo = (s * 255.0).round() as i32;
            let lut = lineal_a_srgb_byte(l) as i32;
            assert!(
                (lut - directo).abs() <= 1,
                "l={l}: LUT {lut} vs powf {directo}"
            );
        }
        assert_eq!(lineal_a_srgb_byte(f32::NAN), 0);
        assert_eq!(lineal_a_srgb_byte(0.0), 0);
        assert_eq!(lineal_a_srgb_byte(1.0), 255);
        // HDR >1 y negativos se recortan como antes del LUT.
        assert_eq!(lineal_a_srgb_byte(4.0), 255);
        assert_eq!(lineal_a_srgb_byte(-1.0), 0);
    }

    /// Sonda medida de la carga de lightmaps importados: N atlas
    /// PNG generados en disco (como los de una escena grande tipo
    /// DemoFacility, 57 atlas de 1024² medidos en la prueba .127),
    /// decodificados por la vía real. Comprueba conteo, orden de
    /// capas (color distinto por atlas), padding del atlas menor y
    /// deja el tiempo medido en la salida (`-- --nocapture`).
    #[test]
    fn sonda_lightmaps_paralelo_orden_y_tiempo() {
        const ATLAS: usize = 24;
        const LADO: u32 = 512;
        let raiz = std::env::temp_dir().join(format!(
            "glass-lm-sonda-{}",
            std::process::id()
        ));
        let dir = raiz.join("Assets").join("Escena");
        std::fs::create_dir_all(&dir).unwrap();
        let mut entidades = Vec::new();
        for i in 0..ATLAS {
            // El último atlas es menor: ejercita la capa con padding.
            let lado = if i + 1 == ATLAS { LADO / 2 } else { LADO };
            let color = [(i * 10) as u8, 200, 30, 255];
            let img = image::RgbaImage::from_pixel(lado, lado, image::Rgba(color));
            img.save(dir.join(format!("Lightmap-{i}_comp_light.png")))
                .unwrap();
            let json = format!(
                r#"{{"id": {}, "active": true, "name": "E{i}", "tag": "Untagged",
                "layer": "Default", "is_static": true, "components": [], "children": [],
                "transform": {{"position": [0.0,0.0,0.0], "scale": [1.0,1.0,1.0], "rotation": [0.0,0.0,0.0]}},
                "mesh": {{"color": [1.0,1.0,1.0], "wireframe": false, "shader": "", "model": "m",
                "lightmap": {{"atlas": "Escena/Lightmap-{i}_comp_light.png", "index": {i},
                "st": [1.0, 1.0, 0.0, 0.0]}}}}}}"#,
                1000 + i
            );
            entidades.push(
                serde_json::from_str::<glass_core::scene::EntityData>(&json)
                    .expect("entidad de sonda"),
            );
        }
        let t = std::time::Instant::now();
        let (capas, ents) =
            load_imported_lightmaps(&entidades, Some(&raiz)).expect("lightmaps de sonda");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "sonda lightmaps: {ATLAS} atlas de {LADO}x{LADO} decodificados+convertidos en {ms:.1} ms ({} hilos disponibles)",
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
        );
        assert_eq!(capas.len(), ATLAS);
        assert_eq!(ents.len(), ATLAS);
        for (i, capa) in capas.iter().enumerate() {
            assert_eq!((capa.width, capa.height), (LADO, LADO));
            // Orden de capa = índice de atlas: el canal rojo crece
            // con i (tras lineal->sRGB sigue siendo monótono).
            if i > 0 {
                assert!(capa.rgba[0] > capas[i - 1].rgba[0], "capa {i} fuera de orden");
            }
            assert_eq!(ents[i].2, i as u32);
        }
        // Atlas menor: ST escalado a la mitad y padding a cero fuera
        // de su franja.
        assert_eq!(ents[ATLAS - 1].1, [0.5, 0.5, 0.0, 0.0]);
        let menor = &capas[ATLAS - 1];
        let fuera = ((LADO - 1) * LADO * 4) as usize;
        assert_eq!(&menor.rgba[fuera..fuera + 4], &[0, 0, 0, 0]);
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
