use std::io::Cursor;

use image::ImageFormat;

use crate::{MetaAsset, RipperError};

const FIRMA_PNG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Convierte los bytes de una textura de Unity en PNG, que es lo
/// único que carga el motor. Devuelve los bytes PNG y los avisos.
/// - png → se copia TAL CUAL (sin recodificar), tras comprobar que
///   la cabecera es PNG.
/// - jpg/jpeg/tga/bmp/gif → se decodifica con el crate `image` y se
///   codifica a PNG.
/// - exr → se decodifica lineal f32 (atlas de lightmap de Unity,
///   half/PIZ) y se guarda en PNG con los valores LINEALES crudos
///   recortados a 0..1, SIN curva sRGB: el runtime de lightmaps
///   (`load_imported_lightmaps`) aplica lineal→sRGB una sola vez al
///   cargar; codificar sRGB aquí la aplicaría dos veces. HDR >1 se
///   recorta (deuda sRGB8 declarada) y se avisa.
/// - psd y cualquier otra extensión → error Conversion con
///   motivo "formato de textura no convertible en v1: <ext>".
pub fn convertir_textura(
    ruta: &str,
    extension: &str,
    bytes: &[u8],
    meta: Option<&MetaAsset>,
) -> Result<(Vec<u8>, Vec<String>), RipperError> {
    let extension = extension.trim_start_matches('.').to_lowercase();

    let mut avisos_extra: Vec<String> = Vec::new();
    let png = match extension.as_str() {
        "exr" => {
            let atlas = crate::exr::decodificar_exr(bytes).map_err(|motivo| {
                RipperError::Conversion {
                    ruta: ruta.to_owned(),
                    motivo,
                }
            })?;
            let mut recortados = 0usize;
            let mut rgba = image::RgbaImage::new(atlas.ancho, atlas.alto);
            for (px, lineal) in rgba.pixels_mut().zip(&atlas.rgba) {
                let mut canal = [0u8; 4];
                for (i, v) in lineal.iter().enumerate() {
                    if *v > 1.0 {
                        recortados += 1;
                    }
                    canal[i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                *px = image::Rgba(canal);
            }
            if recortados > 0 {
                avisos_extra.push(format!(
                    "EXR HDR: {recortados} canales >1 recortados a 1 (PNG lineal 8-bit)"
                ));
            }
            let mut png = Vec::new();
            image::DynamicImage::ImageRgba8(rgba)
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
                .map_err(|error| RipperError::Conversion {
                    ruta: ruta.to_owned(),
                    motivo: format!("no se pudo codificar el EXR como PNG: {error}"),
                })?;
            png
        }
        "png" => {
            if !bytes.starts_with(&FIRMA_PNG) {
                return Err(RipperError::Conversion {
                    ruta: ruta.to_owned(),
                    motivo: "cabecera PNG no válida".to_owned(),
                });
            }
            bytes.to_vec()
        }
        "jpg" | "jpeg" | "tga" | "bmp" | "gif" => {
            let formato = match extension.as_str() {
                "jpg" | "jpeg" => ImageFormat::Jpeg,
                "tga" => ImageFormat::Tga,
                "bmp" => ImageFormat::Bmp,
                "gif" => ImageFormat::Gif,
                _ => unreachable!("la extensión ya ha sido validada"),
            };
            let imagen = image::load_from_memory_with_format(bytes, formato).map_err(|error| {
                RipperError::Conversion {
                    ruta: ruta.to_owned(),
                    motivo: format!("no se pudo decodificar la textura {extension}: {error}"),
                }
            })?;
            let mut png = Vec::new();
            imagen
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
                .map_err(|error| RipperError::Conversion {
                    ruta: ruta.to_owned(),
                    motivo: format!("no se pudo codificar la textura como PNG: {error}"),
                })?;
            png
        }
        _ => {
            return Err(RipperError::Conversion {
                ruta: ruta.to_owned(),
                motivo: format!("formato de textura no convertible en v1: {extension}"),
            });
        }
    };

    let png = aplicar_ajustes_canales(ruta, png, meta)?;
    avisos_extra.extend(avisos_de_ajustes(meta));
    Ok((png, avisos_extra))
}

/// Aplica la semántica de canales del TextureImporter de Unity que el
/// PNG crudo no trae: fuente del alfa (`alphaUsage`: None / FromInput /
/// FromGrayScale, esta última = media de RGB según la doc de Unity) y
/// textura SingleChannel (canal Alpha o Red). Sin esos ajustes el PNG
/// se devuelve tal cual.
///
/// El motor solo muestrea RGBA, así que el canal único se replica:
/// Alpha → (a,a,a,a) y Red → (r,r,r,255). Así un shader que lee `.a`
/// (retícula holo) o `.r` ve el valor de Unity, y la aproximación
/// unlit (textura × albedo × vertex color) ve el patrón en RGB en vez
/// de un quad lleno. Sin esto, una máscara RGB sin alfa con
/// alphaUsage=2 llegaba con alfa 1 en todo el quad.
fn aplicar_ajustes_canales(
    ruta: &str,
    png: Vec<u8>,
    meta: Option<&MetaAsset>,
) -> Result<Vec<u8>, RipperError> {
    let Some(textura) = meta.and_then(|m| m.textura.as_ref()) else {
        return Ok(png);
    };
    let single_channel = textura.tipo == "SingleChannel";
    let toca_alfa = matches!(textura.alpha_source.as_str(), "None" | "FromGrayScale");
    if !single_channel && !toca_alfa {
        return Ok(png);
    }

    let mut rgba = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .map_err(|error| RipperError::Conversion {
            ruta: ruta.to_owned(),
            motivo: format!("no se pudo decodificar la textura para ajustar canales: {error}"),
        })?
        .to_rgba8();

    for pixel in rgba.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let alfa = match textura.alpha_source.as_str() {
            "None" => 255,
            "FromGrayScale" => ((r as u32 + g as u32 + b as u32) / 3) as u8,
            _ => a,
        };
        pixel.0 = if single_channel && textura.single_channel_component == "Red" {
            [r, r, r, 255]
        } else if single_channel {
            // Componente Alpha (defecto de Unity si no se declara otro).
            [alfa, alfa, alfa, alfa]
        } else {
            [r, g, b, alfa]
        };
    }

    let mut salida = Vec::new();
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut Cursor::new(&mut salida), ImageFormat::Png)
        .map_err(|error| RipperError::Conversion {
            ruta: ruta.to_owned(),
            motivo: format!("no se pudo codificar la textura ajustada como PNG: {error}"),
        })?;
    Ok(salida)
}

/// Recoge los ajustes de importación que el motor no puede representar.
fn avisos_de_ajustes(meta: Option<&MetaAsset>) -> Vec<String> {
    let Some(textura) = meta.and_then(|meta| meta.textura.as_ref()) else {
        return Vec::new();
    };

    // Adaptado al integrar (Rayo): el TexturaInfo real de U1 trae los
    // ajustes ya decodificados como texto (tipo, filtro, wraps) y el
    // sRGB como bool, no como enteros opcionales del .meta crudo.
    let mut avisos = Vec::new();
    if !textura.srgb {
        avisos.push(
            "textura marcada como lineal (sRGB desactivado en Unity); el motor la tratará como sRGB"
                .to_owned(),
        );
    }
    if textura.tipo == "NormalMap" {
        avisos.push(
            "textura de tipo NormalMap: el material del motor no tiene ranura de normales en v1"
                .to_owned(),
        );
    }
    if textura.filtro != "Bilinear" || textura.wrap_u != "Repeat" || textura.wrap_v != "Repeat" {
        avisos.push(
            "el motor usa un único modo de filtrado/envoltura para todas las texturas (v1)"
                .to_owned(),
        );
    }
    avisos
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageBuffer, Rgb};

    use super::*;
    use crate::TexturaInfo;

    const PNG_MINIMO: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0,
        1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 8, 215, 99, 248,
        207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68,
        174, 66, 96, 130,
    ];

    fn meta_con_textura(textura: TexturaInfo) -> MetaAsset {
        MetaAsset {
            guid: "guid-de-prueba".to_owned(),
            importer: "TextureImporter".to_owned(),
            sub_objetos: Vec::new(),
            global_scale: None,
            use_file_scale: None,
            textura: Some(textura),
            clips: Vec::new(),
        }
    }

    #[test]
    fn copia_un_png_sin_recodificar() {
        let (convertido, avisos) =
            convertir_textura("pixel.png", "PNG", PNG_MINIMO, None).unwrap();

        assert_eq!(convertido, PNG_MINIMO);
        assert!(avisos.is_empty());
    }

    #[test]
    fn convierte_un_jpeg_a_png_de_uno_por_uno() {
        let imagen = DynamicImage::ImageRgb8(ImageBuffer::from_pixel(1, 1, Rgb([255, 0, 0])));
        let mut jpeg = Vec::new();
        imagen
            .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
            .unwrap();

        let (png, avisos) =
            convertir_textura("rojo.jpeg", "JpEg", &jpeg, None).unwrap();
        assert!(png.starts_with(&FIRMA_PNG));
        assert!(avisos.is_empty());

        let decodificada =
            image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap();
        assert_eq!((decodificada.width(), decodificada.height()), (1, 1));
    }

    #[test]
    fn rechaza_los_formatos_no_convertibles() {
        let resultado = convertir_textura("textura.psd", "PSD", &[], None);
        match resultado {
            Err(RipperError::Conversion { motivo, .. }) => {
                assert_eq!(motivo, "formato de textura no convertible en v1: psd");
            }
            _ => panic!("un PSD debe producir un error de conversión"),
        }
    }

    #[test]
    fn avisa_de_color_lineal_y_mapa_de_normales() {
        let meta = meta_con_textura(TexturaInfo {
            tipo: "NormalMap".to_owned(),
            srgb: false,
            filtro: "Bilinear".to_owned(),
            wrap_u: "Repeat".to_owned(),
            wrap_v: "Repeat".to_owned(),
            ..Default::default()
        });

        let (_, avisos) =
            convertir_textura("normal.png", "png", PNG_MINIMO, Some(&meta)).unwrap();
        assert_eq!(avisos.len(), 2);
        assert_eq!(
            avisos[0],
            "textura marcada como lineal (sRGB desactivado en Unity); el motor la tratará como sRGB"
        );
        assert_eq!(
            avisos[1],
            "textura de tipo NormalMap: el material del motor no tiene ranura de normales en v1"
        );
    }

    fn png_de_pixeles(pixeles: &[[u8; 4]]) -> Vec<u8> {
        let mut img = image::RgbaImage::new(pixeles.len() as u32, 1);
        for (x, p) in pixeles.iter().enumerate() {
            img.put_pixel(x as u32, 0, image::Rgba(*p));
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn pixeles_de(png: &[u8]) -> Vec<[u8; 4]> {
        image::load_from_memory_with_format(png, ImageFormat::Png)
            .unwrap()
            .to_rgba8()
            .pixels()
            .map(|p| p.0)
            .collect()
    }

    #[test]
    fn single_channel_alpha_con_alfa_desde_gris_replica_el_patron() {
        // Máscara RGB sin alfa como la retícula holo: blanco = patrón,
        // negro = fondo. Unity genera el alfa desde la media RGB.
        let png = png_de_pixeles(&[[255, 255, 255, 255], [0, 0, 0, 255], [90, 60, 30, 255]]);
        let meta = meta_con_textura(TexturaInfo {
            tipo: "SingleChannel".to_owned(),
            alpha_source: "FromGrayScale".to_owned(),
            single_channel_component: "Alpha".to_owned(),
            ..Default::default()
        });
        let (convertido, _) =
            convertir_textura("mascara.png", "png", &png, Some(&meta)).unwrap();
        assert_eq!(
            pixeles_de(&convertido),
            vec![[255, 255, 255, 255], [0, 0, 0, 0], [60, 60, 60, 60]]
        );
    }

    #[test]
    fn single_channel_red_replica_el_rojo_y_alfa_uno() {
        let png = png_de_pixeles(&[[200, 10, 20, 30]]);
        let meta = meta_con_textura(TexturaInfo {
            tipo: "SingleChannel".to_owned(),
            alpha_source: "FromGrayScale".to_owned(),
            single_channel_component: "Red".to_owned(),
            ..Default::default()
        });
        let (convertido, _) =
            convertir_textura("mascara.png", "png", &png, Some(&meta)).unwrap();
        assert_eq!(pixeles_de(&convertido), vec![[200, 200, 200, 255]]);
    }

    #[test]
    fn alfa_desde_gris_sin_single_channel_conserva_rgb() {
        let png = png_de_pixeles(&[[90, 60, 30, 255]]);
        let meta = meta_con_textura(TexturaInfo {
            tipo: "Default".to_owned(),
            alpha_source: "FromGrayScale".to_owned(),
            ..Default::default()
        });
        let (convertido, _) =
            convertir_textura("albedo.png", "png", &png, Some(&meta)).unwrap();
        assert_eq!(pixeles_de(&convertido), vec![[90, 60, 30, 60]]);
    }

    #[test]
    fn no_avisa_de_los_ajustes_habituales() {
        let meta = meta_con_textura(TexturaInfo {
            tipo: "Default".to_owned(),
            srgb: true,
            filtro: "Bilinear".to_owned(),
            wrap_u: "Repeat".to_owned(),
            wrap_v: "Repeat".to_owned(),
            ..Default::default()
        });

        let (_, avisos) =
            convertir_textura("albedo.png", "png", PNG_MINIMO, Some(&meta)).unwrap();
        assert!(avisos.is_empty());
    }

    #[test]
    fn exr_lightmap_guarda_lineal_crudo_sin_curva_srgb() {
        // Atlas EXR de Unity: lineal 0.25 debe quedar 64 (crudo),
        // no 137 (sRGB); el runtime aplica la curva una sola vez.
        // HDR 4.0 recorta a 255 y avisa.
        let mut img = image::Rgba32FImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([0.25, 0.5, 1.0, 1.0]));
        img.put_pixel(1, 0, image::Rgba([4.0, 0.0, 0.0, 1.0]));
        let mut bytes = Cursor::new(Vec::new());
        img.write_to(&mut bytes, ImageFormat::OpenExr).unwrap();
        let (png, avisos) =
            convertir_textura("Lightmap-0_comp_light.exr", "exr", bytes.get_ref(), None)
                .unwrap();
        assert_eq!(
            pixeles_de(&png),
            vec![[64, 128, 255, 255], [255, 0, 0, 255]]
        );
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(avisos[0].contains("recortados"), "{avisos:?}");
    }
}
