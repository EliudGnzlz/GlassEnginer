//! Decodificador OpenEXR para atlas de lightmap importados.
//!
//! Unity hornea los lightmaps como EXR half (en NeoFPS v1.1.33:
//! 1024×1024, compresión PIZ). El crate `exr` (vía la feature `exr`
//! de `image`) decodifica PIZ/half de forma lossless; aquí se
//! expone el resultado como RGBA lineal `f32` sin cuantizar a u8,
//! que es lo que el muestreo HDR necesita. Valores >1 se conservan.

/// Atlas EXR decodificado: RGBA lineal por píxel, fila mayor.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasExr {
    pub ancho: u32,
    pub alto: u32,
    /// `ancho*alto` píxeles RGBA lineales (alfa 1 si el EXR es RGB).
    pub rgba: Vec<[f32; 4]>,
}

/// Decodifica los bytes de un `.exr` (half/float, PIZ incluido).
pub fn decodificar_exr(bytes: &[u8]) -> Result<AtlasExr, String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::OpenExr)
        .map_err(|e| format!("EXR no decodifica: {e}"))?;
    let rgba = img.to_rgba32f();
    let (ancho, alto) = (rgba.width(), rgba.height());
    if ancho == 0 || alto == 0 {
        return Err("EXR sin píxeles".to_string());
    }
    Ok(AtlasExr {
        ancho,
        alto,
        rgba: rgba.pixels().map(|p| p.0).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn exr_hdr_conserva_valores_sobre_uno() {
        // EXR sintético 2×1 con valores HDR: si el camino cuantizara
        // a u8, el 4.0 y el 0.25 se perderían.
        let mut img = image::Rgba32FImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([4.0, 0.25, 0.5, 1.0]));
        img.put_pixel(1, 0, image::Rgba([0.0, 2.0, 1.0, 1.0]));
        let mut bytes = Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::OpenExr)
            .expect("escribir EXR sintético");
        let atlas = decodificar_exr(bytes.get_ref()).expect("decodificar EXR");
        assert_eq!((atlas.ancho, atlas.alto), (2, 1));
        assert!((atlas.rgba[0][0] - 4.0).abs() < 0.01, "{:?}", atlas.rgba[0]);
        assert!((atlas.rgba[0][1] - 0.25).abs() < 0.01);
        assert!((atlas.rgba[1][1] - 2.0).abs() < 0.01);
    }

    #[test]
    fn exr_corrupto_es_error_no_panico() {
        assert!(decodificar_exr(b"no es un exr").is_err());
    }
}
