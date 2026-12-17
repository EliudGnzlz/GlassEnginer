//! Slot del último frame de juego publicado por el anfitrión
//! (glass_app) para `ScreenCapture.CaptureScreenshotAsTexture` (PS-6).
//!
//! El anfitrión es quien renderiza, así que es quien ESCRIBE aquí: tras
//! los pases UI y antes del present, lee la imagen final de juego y la
//! publica. La fachada solo lee, a través del puente de captura
//! (`capture_screen_size` / `capture_screen_pixels` de `bindings`).
//!
//! Los píxeles se guardan en RGBA32 con la fila 0 ABAJO, que es la
//! convención de `Texture2D` de Unity. El readback de Vulkan entrega la
//! fila 0 arriba, así que el volteo se hace aquí, al publicar, una sola
//! vez por frame. Sin frame publicado la fachada responde «sin frame»;
//! este módulo nunca inventa píxeles.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

/// Frame de juego publicado por el anfitrión, listo para la fachada.
#[derive(Debug, Clone)]
pub struct FrameCapturado {
    /// Ancho en píxeles (siempre mayor que 0).
    pub width: u32,
    /// Alto en píxeles (siempre mayor que 0).
    pub height: u32,
    /// Número de publicación, monótono desde 1: permite a la fachada
    /// distinguir un frame nuevo de uno ya leído.
    pub secuencia: u64,
    /// Píxeles RGBA32, 4 bytes por píxel, `width * height * 4` bytes en
    /// total, con la fila 0 ABAJO (convención Texture2D).
    pub rgba: Vec<u8>,
}

/// Estado interno del slot. Separado del global para que los tests
/// trabajen sobre instancias locales sin pisarse entre hilos.
#[derive(Debug, Default)]
struct SlotCaptura {
    frame: Option<FrameCapturado>,
}

impl SlotCaptura {
    /// Publica un frame recibido con la fila 0 arriba (orden del
    /// readback Vulkan) y lo guarda volteado (fila 0 abajo). Devuelve la
    /// secuencia asignada, o `None` sin tocar el slot si las dimensiones
    /// son 0 o la longitud no es exactamente `width * height * 4`.
    fn publicar(&mut self, width: u32, height: u32, rgba_top_down: &[u8]) -> Option<u64> {
        if width == 0 || height == 0 {
            return None;
        }
        let bytes_fila = (width as usize).checked_mul(4)?;
        let total = bytes_fila.checked_mul(height as usize)?;
        if rgba_top_down.len() != total {
            return None;
        }
        // La fila de salida y es la fila de entrada height-1-y: recorrer
        // las filas de entrada en orden inverso las deja así.
        let mut rgba = Vec::with_capacity(total);
        for fila in rgba_top_down.chunks_exact(bytes_fila).rev() {
            rgba.extend_from_slice(fila);
        }
        let secuencia = self
            .frame
            .as_ref()
            .map_or(1, |previo| previo.secuencia.saturating_add(1));
        self.frame = Some(FrameCapturado {
            width,
            height,
            secuencia,
            rgba,
        });
        Some(secuencia)
    }

    /// Último frame publicado, si lo hay.
    fn actual(&self) -> Option<&FrameCapturado> {
        self.frame.as_ref()
    }
}

static SLOT: OnceLock<RwLock<SlotCaptura>> = OnceLock::new();

/// Demanda de captura: el readback síncrono del frame de juego solo
/// corre si algún script pidió captura (ScreenCapture) desde el
/// último frame publicado. Sin consumidor, leer la imagen final cada
/// frame de Play era coste puro (submit+fence+copia+volteo) y en
/// rasterizador por CPU serializaba el frame entero.
static SOLICITADA: AtomicBool = AtomicBool::new(false);

/// Marca que la fachada pidió captura: el anfitrión publicará el
/// próximo frame de juego que renderice.
pub fn solicitar_captura() {
    SOLICITADA.store(true, Ordering::Relaxed);
}

/// ¿Hay demanda pendiente? La consume al consultar: una petición,
/// un frame publicado.
pub fn captura_solicitada() -> bool {
    SOLICITADA.swap(false, Ordering::Relaxed)
}

fn slot() -> &'static RwLock<SlotCaptura> {
    SLOT.get_or_init(|| RwLock::new(SlotCaptura::default()))
}

/// Publica el frame de juego leído por el anfitrión, con la fila 0
/// arriba (orden del readback Vulkan); el slot lo guarda volteado.
/// Devuelve la secuencia asignada, o `None` si las dimensiones no
/// cuadran con la longitud del búfer (en ese caso el frame anterior se
/// conserva intacto).
pub fn publicar_frame(width: u32, height: u32, rgba_top_down: &[u8]) -> Option<u64> {
    let mut cell = slot()
        .write()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    cell.publicar(width, height, rgba_top_down)
}

/// Copia del último frame publicado, píxeles incluidos.
pub fn frame_actual() -> Option<FrameCapturado> {
    let cell = slot()
        .read()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    cell.actual().cloned()
}

/// Ejecuta `f` sobre el último frame publicado bajo el candado de
/// lectura, sin clonar los píxeles. Lo usan los bindings del puente.
/// `f` debe ser breve: mientras corre, el anfitrión no puede publicar.
pub fn con_frame_actual<R>(f: impl FnOnce(&FrameCapturado) -> R) -> Option<R> {
    let cell = slot()
        .read()
        .unwrap_or_else(|envenenado| envenenado.into_inner());
    cell.actual().map(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROJO: [u8; 4] = [255, 0, 0, 255];
    const AZUL: [u8; 4] = [0, 0, 255, 255];

    /// Frame 2x2 en orden de readback: fila superior roja, inferior azul.
    fn frame_2x2_top_down() -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&ROJO);
        v.extend_from_slice(&ROJO);
        v.extend_from_slice(&AZUL);
        v.extend_from_slice(&AZUL);
        v
    }

    #[test]
    fn demanda_de_captura_se_consume_una_vez() {
        let _ = captura_solicitada();
        assert!(!captura_solicitada());
        solicitar_captura();
        assert!(captura_solicitada());
        assert!(!captura_solicitada());
    }

    #[test]
    fn slot_vacio_no_tiene_frame() {
        let slot = SlotCaptura::default();
        assert!(slot.actual().is_none());
    }

    #[test]
    fn publicar_voltea_las_filas() {
        let mut slot = SlotCaptura::default();
        assert_eq!(slot.publicar(2, 2, &frame_2x2_top_down()), Some(1));
        let frame = slot.actual().expect("frame publicado");
        assert_eq!(frame.width, 2);
        assert_eq!(frame.height, 2);
        // Fila 0 (abajo) es la que en el readback era la inferior: azul.
        assert_eq!(&frame.rgba[0..4], &AZUL);
        assert_eq!(&frame.rgba[4..8], &AZUL);
        assert_eq!(&frame.rgba[8..12], &ROJO);
        assert_eq!(&frame.rgba[12..16], &ROJO);
    }

    #[test]
    fn secuencia_crece_y_guarda_el_ultimo() {
        let mut slot = SlotCaptura::default();
        assert_eq!(slot.publicar(2, 2, &frame_2x2_top_down()), Some(1));
        let segundo = [7u8; 4];
        assert_eq!(slot.publicar(1, 1, &segundo), Some(2));
        let frame = slot.actual().expect("frame publicado");
        assert_eq!(frame.secuencia, 2);
        assert_eq!(frame.width, 1);
        assert_eq!(frame.height, 1);
        assert_eq!(frame.rgba, segundo.to_vec());
    }

    #[test]
    fn tamano_invalido_no_sustituye_el_frame() {
        let mut slot = SlotCaptura::default();
        assert_eq!(slot.publicar(2, 2, &frame_2x2_top_down()), Some(1));
        // Longitud incorrecta para 2x2.
        assert_eq!(slot.publicar(2, 2, &[0u8; 12]), None);
        // Ancho 0.
        assert_eq!(slot.publicar(0, 2, &[]), None);
        let frame = slot.actual().expect("frame previo intacto");
        assert_eq!(frame.secuencia, 1);
        assert_eq!(frame.rgba, {
            let mut v = Vec::new();
            v.extend_from_slice(&AZUL);
            v.extend_from_slice(&AZUL);
            v.extend_from_slice(&ROJO);
            v.extend_from_slice(&ROJO);
            v
        });
    }
}
