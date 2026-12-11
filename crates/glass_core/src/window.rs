use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::sync::{Arc, OnceLock};
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Icon, Window, WindowAttributes, WindowId};

#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub vsync: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "GlassEnginer".to_string(),
            width: 1280,
            height: 720,
            resizable: true,
            vsync: true,
        }
    }
}

/// Icono de ventana del motor, decodificado una sola vez del PNG
/// oficial embebido (el mismo de la bandeja del Hub, el AppImage y el
/// instalador). Sin él, la ventana y su botón de barra de tareas caen
/// al icono genérico del entorno.
fn icono_ventana() -> Option<Icon> {
    static ICONO: OnceLock<Option<Icon>> = OnceLock::new();
    ICONO
        .get_or_init(|| {
            let bytes = include_bytes!("../../../installer/glassenginer.png");
            let img = image::load_from_memory(bytes).ok()?.to_rgba8();
            let (ancho, alto) = img.dimensions();
            Icon::from_rgba(img.into_raw(), ancho, alto).ok()
        })
        .clone()
}

impl WindowConfig {
    pub fn to_window_attributes(&self) -> WindowAttributes {
        Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(LogicalSize::new(self.width as f64, self.height as f64))
            .with_resizable(self.resizable)
            .with_window_icon(icono_ventana())
    }
}

pub struct GlassWindow {
    pub inner: Arc<Window>,
}

impl GlassWindow {
    pub fn new(event_loop: &ActiveEventLoop, config: &WindowConfig) -> Result<Self, Box<dyn std::error::Error>> {
        let attrs = config.to_window_attributes();
        let window = Arc::new(event_loop.create_window(attrs)?);
        Ok(Self { inner: window })
    }

    pub fn id(&self) -> WindowId {
        self.inner.id()
    }

    pub fn request_redraw(&self) {
        self.inner.request_redraw();
    }

    pub fn set_title(&self, title: &str) {
        self.inner.set_title(title);
    }
}

impl HasWindowHandle for GlassWindow {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for GlassWindow {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        self.inner.display_handle()
    }
}

/// Título de la ventana del editor: con proyecto abierto manda su
/// nombre; sin proyecto, el del motor. Nunca el título fijo de hito
/// que traía el defecto de campo de D3m3tr10 (2026-12-04).
pub fn titulo_editor(nombre_proyecto: Option<&str>) -> String {
    match nombre_proyecto {
        Some(nombre) if !nombre.trim().is_empty() => format!("{} - GlassEnginer", nombre.trim()),
        _ => "GlassEnginer".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titulo_por_defecto_es_glassenginer() {
        assert_eq!(WindowConfig::default().title, "GlassEnginer");
    }

    #[test]
    fn titulo_con_proyecto_lleva_su_nombre() {
        assert_eq!(titulo_editor(Some("MiJuego")), "MiJuego - GlassEnginer");
        assert_eq!(titulo_editor(Some("  MiJuego  ")), "MiJuego - GlassEnginer");
        assert_eq!(titulo_editor(Some("   ")), "GlassEnginer");
        assert_eq!(titulo_editor(None), "GlassEnginer");
    }

    #[test]
    fn icono_oficial_decodifica() {
        let bytes = include_bytes!("../../../installer/glassenginer.png");
        let img = image::load_from_memory(bytes)
            .expect("el PNG oficial debe decodificar")
            .to_rgba8();
        assert_eq!(img.dimensions(), (256, 256));
        assert!(img.pixels().any(|p| p.0[3] > 0), "icono todo transparente");
        assert!(icono_ventana().is_some());
    }
}
