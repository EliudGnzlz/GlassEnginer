//! Ejes de entrada configurables al estilo Input Manager de Unity.
//!
//! El módulo separa los datos (`InputAxisDef`, serializable) del estado
//! (`AxisBank`, que suaviza los valores frame a frame y calcula los bordes
//! de botón). Incluye además:
//! - Ejes de ratón (`mouse = "x" | "y" | "scroll"`): respuesta directa
//!   `delta * sensitivity`, sin clamp ni suavizado.
//! - Nombres canónicos de tecla (80 bits) y máscaras held/down/up para FFI.

use serde::{Deserialize, Serialize};

// --- Valores por defecto usados por serde (valores estándar de Unity) ---

fn d_gravity() -> f32 { 3.0 }
fn d_dead() -> f32 { 0.001 }
fn d_sensitivity() -> f32 { 3.0 }

/// Definición de un eje de entrada (datos puros, serializable).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputAxisDef {
    pub name: String,
    #[serde(default)] pub positive: String,
    #[serde(default)] pub negative: String,
    #[serde(default)] pub alt_positive: String,
    #[serde(default)] pub alt_negative: String,
    #[serde(default = "d_gravity")] pub gravity: f32,
    #[serde(default = "d_dead")] pub dead: f32,
    #[serde(default = "d_sensitivity")] pub sensitivity: f32,
    #[serde(default)] pub snap: bool,
    #[serde(default)] pub invert: bool,
    /// Fuente de ratón: `""` (eje normal), `"x"`, `"y"` o `"scroll"`.
    #[serde(default)] pub mouse: String,
}

impl InputAxisDef {
    /// Eje de teclado con los valores por defecto de Unity.
    pub fn key(
        name: &str,
        positive: &str,
        negative: &str,
        alt_positive: &str,
        alt_negative: &str,
    ) -> Self {
        Self {
            name: name.to_string(),
            positive: positive.to_string(),
            negative: negative.to_string(),
            alt_positive: alt_positive.to_string(),
            alt_negative: alt_negative.to_string(),
            gravity: 3.0,
            dead: 0.001,
            sensitivity: 3.0,
            snap: false,
            invert: false,
            mouse: String::new(),
        }
    }

    /// Eje tipo botón: respuesta inmediata (gravity/sensitivity 1000).
    pub fn button(name: &str, positive: &str, alt_positive: &str) -> Self {
        Self {
            name: name.to_string(),
            positive: positive.to_string(),
            negative: String::new(),
            alt_positive: alt_positive.to_string(),
            alt_negative: String::new(),
            gravity: 1000.0,
            dead: 0.001,
            sensitivity: 1000.0,
            snap: false,
            invert: false,
            mouse: String::new(),
        }
    }

    /// Eje de ratón con los valores por defecto de Unity para ejes nuevos:
    /// sensibilidad 0.1, dead 0 y gravity 0 (sin suavizado ni clamp).
    pub fn mouse_axis(name: &str, mouse: &str) -> Self {
        Self {
            name: name.to_string(),
            positive: String::new(),
            negative: String::new(),
            alt_positive: String::new(),
            alt_negative: String::new(),
            gravity: 0.0,
            dead: 0.0,
            sensitivity: 0.1,
            snap: false,
            invert: false,
            mouse: mouse.to_string(),
        }
    }
}

/// Conjunto clásico de ejes de Unity adaptado a nombres de tecla canónicos,
/// más los ejes de ratón nuevos por defecto.
pub fn default_input_axes() -> Vec<InputAxisDef> {
    vec![
        InputAxisDef::key("Horizontal", "d", "a", "right", "left"),
        InputAxisDef::key("Vertical", "w", "s", "up", "down"),
        InputAxisDef::button("Jump", "space", ""),
        InputAxisDef::button("Fire1", "mouse0", "ctrl_left"),
        InputAxisDef::button("Fire2", "mouse1", ""),
        InputAxisDef::button("Fire3", "mouse2", ""),
        InputAxisDef::button("Submit", "return", ""),
        InputAxisDef::button("Cancel", "escape", ""),
        InputAxisDef::mouse_axis("Mouse X", "x"),
        InputAxisDef::mouse_axis("Mouse Y", "y"),
        InputAxisDef::mouse_axis("Mouse ScrollWheel", "scroll"),
    ]
}

/// Delta de ratón/rueda de un frame, en el espacio que entrega la app
/// (píxeles de ventana para dx/dy, líneas para scroll_y).
#[derive(Clone, Copy, Debug, Default)]
pub struct MouseDelta {
    pub dx: f32,
    pub dy: f32,
    pub scroll_y: f32,
}

/// Estado resultante de un frame de evaluación del banco de ejes.
#[derive(Clone, Debug)]
pub struct AxisFrame {
    pub values: Vec<f32>,
    pub raw: Vec<f32>,
    pub buttons: Vec<bool>,
    pub buttons_down: Vec<bool>,
    pub buttons_up: Vec<bool>,
}

/// Límite duro de ejes que soporta un banco.
const MAX_AXES: usize = 32;

/// Mueve `a` hacia `b` como máximo `max_delta` (nunca se pasa).
fn move_toward(a: f32, b: f32, max_delta: f32) -> f32 {
    let max_delta = max_delta.max(0.0);
    let delta = b - a;
    if delta.abs() <= max_delta {
        b
    } else {
        a + max_delta.copysign(delta)
    }
}

/// Banco con el estado por frame de un conjunto de ejes.
pub struct AxisBank {
    defs: Vec<InputAxisDef>,
    values: Vec<f32>,
    prev_buttons: Vec<bool>,
}

impl AxisBank {
    /// Crea el banco recortando la lista a 32 ejes como máximo.
    pub fn new(defs: Vec<InputAxisDef>) -> Self {
        let mut defs = defs;
        if defs.len() > MAX_AXES {
            defs.truncate(MAX_AXES);
        }
        let n = defs.len();
        Self {
            defs,
            values: vec![0.0; n],
            prev_buttons: vec![false; n],
        }
    }

    /// Definiciones registradas en el banco.
    pub fn defs(&self) -> &[InputAxisDef] {
        &self.defs
    }

    /// Índice del eje por nombre (insensible a mayúsculas).
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.defs
            .iter()
            .position(|d| d.name.eq_ignore_ascii_case(name))
    }

    /// Valor suavizado actual del eje (0 si no existe).
    pub fn value_of(&self, name: &str) -> f32 {
        match self.index_of(name) {
            Some(i) => self.values[i],
            None => 0.0,
        }
    }

    /// Avanza el estado de todos los ejes y devuelve el frame resultante.
    pub fn update(
        &mut self,
        dt: f32,
        down: &dyn Fn(&str) -> bool,
        analog: &dyn Fn(usize) -> f32,
    ) -> AxisFrame {
        self.update_with_pad(dt, down, analog, &|_| false, &|_| 0.0)
    }

    /// Como `update`, con dos fuentes más del MANDO (gamepad):
    /// `pad_axis(i)` se suma al objetivo antes del clamp (el
    /// llamante decide el signo, p. ej. el stick izquierdo para
    /// Horizontal/Vertical) y `pad_button(i)` se suma al botón
    /// del eje (p. ej. el botón A para Jump).
    ///
    /// Conserva la firma histórica: delega en `update_full` con delta
    /// de ratón cero.
    pub fn update_with_pad(
        &mut self,
        dt: f32,
        down: &dyn Fn(&str) -> bool,
        analog: &dyn Fn(usize) -> f32,
        pad_button: &dyn Fn(usize) -> bool,
        pad_axis: &dyn Fn(usize) -> f32,
    ) -> AxisFrame {
        self.update_full(
            dt,
            down,
            analog,
            pad_button,
            pad_axis,
            MouseDelta::default(),
        )
    }

    /// Versión completa: además del mando recibe el delta de ratón/rueda
    /// del frame para los ejes `mouse = "x" | "y" | "scroll"`.
    pub fn update_full(
        &mut self,
        dt: f32,
        down: &dyn Fn(&str) -> bool,
        analog: &dyn Fn(usize) -> f32,
        pad_button: &dyn Fn(usize) -> bool,
        pad_axis: &dyn Fn(usize) -> f32,
        mouse: MouseDelta,
    ) -> AxisFrame {
        let n = self.defs.len();
        let mut frame = AxisFrame {
            values: vec![0.0; n],
            raw: vec![0.0; n],
            buttons: vec![false; n],
            buttons_down: vec![false; n],
            buttons_up: vec![false; n],
        };

        for i in 0..n {
            let def = &self.defs[i];

            // Ejes de ratón: valor directo delta*sensitivity, sin dead,
            // sin clamp a [-1,1], sin suavizado y con botón siempre falso.
            if !def.mouse.is_empty() {
                let mut v = if def.mouse.eq_ignore_ascii_case("x") {
                    mouse.dx * def.sensitivity
                } else if def.mouse.eq_ignore_ascii_case("y") {
                    // dy positivo es hacia abajo en ventana; Unity usa Y
                    // positiva hacia arriba.
                    -mouse.dy * def.sensitivity
                } else if def.mouse.eq_ignore_ascii_case("scroll") {
                    mouse.scroll_y * def.sensitivity
                } else {
                    0.0
                };
                if def.invert {
                    v = -v;
                }
                self.values[i] = v;
                self.prev_buttons[i] = false;
                frame.values[i] = v;
                frame.raw[i] = v;
                frame.buttons[i] = false;
                frame.buttons_down[i] = false;
                frame.buttons_up[i] = false;
                continue;
            }

            // Lado positivo / negativo del eje (teclas o botones)
            let pos = (!def.positive.is_empty() && down(&def.positive))
                || (!def.alt_positive.is_empty() && down(&def.alt_positive));
            let neg = (!def.negative.is_empty() && down(&def.negative))
                || (!def.alt_negative.is_empty() && down(&def.alt_negative));

            let a = analog(i);
            // El botón del mando suma como el lado positivo (una
            // pulsación de A en Jump también lleva su valor a 1).
            let pad_btn = pad_button(i);
            let mut target = ((pos as i32 - neg as i32) as f32
                + a
                + pad_axis(i)
                + if pad_btn { 1.0 } else { 0.0 })
            .clamp(-1.0, 1.0);
            if def.invert {
                target = -target;
            }

            // Valor crudo tras aplicar zona muerta
            let raw = if target.abs() < def.dead { 0.0 } else { target };

            // El botón del eje mira el lado positivo ANTES de invertir
            let button = pos || a > def.dead || pad_btn;

            // Suavizado con snap opcional al cambiar de signo
            let mut v = self.values[i];
            if def.snap && target != 0.0 && v != 0.0 && target.signum() != v.signum() {
                v = 0.0;
            }
            let rate = if target != 0.0 { def.sensitivity } else { def.gravity };
            v = move_toward(v, target, rate * dt.max(0.0));
            if target == 0.0 && v.abs() < def.dead {
                v = 0.0;
            }
            self.values[i] = v;

            // Bordes de botón
            let prev = self.prev_buttons[i];
            frame.buttons_down[i] = button && !prev;
            frame.buttons_up[i] = !button && prev;
            self.prev_buttons[i] = button;

            frame.values[i] = v;
            frame.raw[i] = raw;
            frame.buttons[i] = button;
        }

        frame
    }
}

// --- Nombres canónicos de tecla y máscaras de 80 bits ---

/// Número de teclas canónicas publicadas por FFI.
pub const KEY_COUNT: usize = 80;

/// Orden EXACTO de bits del contrato FFI de teclado.
pub const KEY_NAMES: [&str; KEY_COUNT] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
    "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "space", "return", "escape", "tab", "backspace", "delete", "insert",
    "home", "end", "pageup", "pagedown",
    "up", "down", "left", "right",
    "shift_left", "shift_right", "ctrl_left", "ctrl_right",
    "alt_left", "alt_right",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
    "comma", "period", "minus", "equals", "semicolon", "apostrophe",
    "lbracket", "rbracket", "backslash", "slash", "grave",
];

/// Índice de bit (0..80) de un nombre canónico de tecla.
pub fn key_bit_index(name: &str) -> Option<u32> {
    KEY_NAMES
        .iter()
        .position(|&n| n == name)
        .map(|i| i as u32)
}

/// Nombre canónico de la tecla en el índice de bit dado.
pub fn key_name_for_index(index: usize) -> Option<&'static str> {
    KEY_NAMES.get(index).copied()
}

static PREV_KEYS_HELD: std::sync::Mutex<[u64; 2]> = std::sync::Mutex::new([0, 0]);

/// Calcula los bordes down/up de las máscaras de teclado respecto al
/// frame anterior y actualiza el estado previo global.
pub fn key_masks(held: [u64; 2]) -> ([u64; 2], [u64; 2], [u64; 2]) {
    let mut prev = PREV_KEYS_HELD.lock().unwrap_or_else(|e| e.into_inner());
    let down = [held[0] & !prev[0], held[1] & !prev[1]];
    let up = [prev[0] & !held[0], prev[1] & !held[1]];
    *prev = held;
    (held, down, up)
}

/// Reinicia el estado previo de las máscaras (útil en tests).
pub fn reset_key_masks() {
    let mut prev = PREV_KEYS_HELD.lock().unwrap_or_else(|e| e.into_inner());
    *prev = [0, 0];
}

// --- Registro global de definiciones ---

static DEFS: std::sync::RwLock<Vec<InputAxisDef>> = std::sync::RwLock::new(Vec::new());

/// Escribe el registro global de definiciones (lo hace la app al arrancar).
pub fn set_axis_defs(defs: Vec<InputAxisDef>) {
    if let Ok(mut w) = DEFS.write() {
        *w = defs;
    }
}

/// Devuelve una copia de las definiciones registradas globalmente.
pub fn axis_defs() -> Vec<InputAxisDef> {
    DEFS.read().map(|g| g.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_suma_al_boton() {
        let mut b = AxisBank::new(vec![InputAxisDef::button("Jump", "space", "")]);
        let f1 = b.update_with_pad(0.016, &|_| false, &|_| 0.0, &|_| true, &|_| 0.0);
        assert!(f1.buttons[0] && f1.buttons_down[0]);
        assert!((f1.values[0] - 1.0).abs() < 1e-5);
        let f2 = b.update_with_pad(0.016, &|_| false, &|_| 0.0, &|_| false, &|_| 0.0);
        assert!(!f2.buttons[0] && f2.buttons_up[0]);
    }

    #[test]
    fn pad_axis_mueve_el_eje() {
        let mut b = AxisBank::new(vec![InputAxisDef::key(
            "Horizontal", "d", "a", "right", "left",
        )]);
        let f = b.update_with_pad(1.0, &|_| false, &|_| 0.0, &|_| false, &|_| 0.5);
        assert!((f.raw[0] - 0.5).abs() < 1e-5);
        // La rampa (sensibilidad 3 en 1 s) alcanza el objetivo 0,5.
        assert!((f.values[0] - 0.5).abs() < 1e-5);
    }

    fn banco_default() -> AxisBank {
        AxisBank::new(default_input_axes())
    }

    #[test]
    fn rampa_horizontal() {
        let mut bank = banco_default();
        let h = bank.index_of("horizontal").unwrap();
        let k = |n: &str| n == "d";

        // 0.1 s con sensibilidad 3 => ~0.3
        let f = bank.update(0.1, &k, &|_| 0.0);
        assert!((f.values[h] - 0.3).abs() < 1e-4);

        // Un segundo completo satura en 1.0 y no lo sobrepasa
        let f = bank.update(1.0, &k, &|_| 0.0);
        assert!((f.values[h] - 1.0).abs() < 1e-6);
        let f = bank.update(1.0, &k, &|_| 0.0);
        assert!(f.values[h] <= 1.0 + 1e-6);
    }

    #[test]
    fn retorno_con_gravedad() {
        let mut bank = banco_default();
        let h = bank.index_of("Horizontal").unwrap();

        bank.update(1.0, &|n| n == "d", &|_| 0.0);
        assert!((bank.value_of("Horizontal") - 1.0).abs() < 1e-6);

        // Al soltar decae con gravity 3: de 1.0 a ~0.7 en 0.1 s
        let f = bank.update(0.1, &|_| false, &|_| 0.0);
        assert!((f.values[h] - 0.7).abs() < 1e-4);
    }

    #[test]
    fn jump_es_inmediato() {
        let mut bank = banco_default();
        let j = bank.index_of("Jump").unwrap();

        // Con dt 0.016 y sensibilidad 1000 llega a 1.0 en un solo frame
        let f = bank.update(0.016, &|n| n == "space", &|_| 0.0);
        assert!((f.values[j] - 1.0).abs() < 1e-6);
        assert!(f.buttons[j]);
        assert!(f.buttons_down[j]);
        assert!(!f.buttons_up[j]);

        // Al soltar, el borde de subida aparece una sola vez
        let f = bank.update(0.016, &|_| false, &|_| 0.0);
        assert!(!f.buttons_down[j]);
        assert!(f.buttons_up[j]);
    }

    #[test]
    fn snap_cambia_de_signo() {
        let mut def = InputAxisDef::key("Test", "d", "a", "", "");
        def.snap = true;
        let mut bank = AxisBank::new(vec![def]);

        // Llevar el eje a -0.8 (3 * 0.2666... = 0.8)
        let f = bank.update(0.266_666_68, &|n| n == "a", &|_| 0.0);
        assert!((f.values[0] + 0.8).abs() < 1e-4);

        // Con snap, pulsar el lado positivo salta a >= 0 en un frame
        let f = bank.update(0.016, &|n| n == "d", &|_| 0.0);
        assert!(f.values[0] >= 0.0);
    }

    #[test]
    fn dead_analogico() {
        let def = InputAxisDef::key("Analog", "", "", "", "");
        let mut bank = AxisBank::new(vec![def]);

        // Por debajo de la zona muerta: raw 0 y botón apagado
        let f = bank.update(0.016, &|_| false, &|_| 0.0005);
        assert_eq!(f.raw[0], 0.0);
        assert!(!f.buttons[0]);

        // Por encima: el valor crudo pasa tal cual
        let f = bank.update(0.016, &|_| false, &|_| 0.5);
        assert!((f.raw[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn eje_invertido() {
        let mut def = InputAxisDef::key("Inv", "d", "a", "", "");
        def.invert = true;
        let mut bank = AxisBank::new(vec![def]);

        let f = bank.update(0.016, &|n| n == "d", &|_| 0.0);
        assert!((f.raw[0] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn serde_rellena_defaults() {
        // JSON parcial: solo el nombre, el resto debe tomar los defaults
        let json = r#"{ "name": "Prueba" }"#;
        let def: InputAxisDef = serde_json::from_str(json).unwrap();
        assert!((def.gravity - 3.0).abs() < 1e-6);
        assert!((def.dead - 0.001).abs() < 1e-6);
        assert!((def.sensitivity - 3.0).abs() < 1e-6);
        assert!(def.positive.is_empty());
        assert!(def.negative.is_empty());
        assert!(!def.snap);
        assert!(!def.invert);
        assert!(def.mouse.is_empty());
    }

    #[test]
    fn ejes_de_raton_por_defecto() {
        let defs = default_input_axes();
        let mx = defs.iter().find(|d| d.name == "Mouse X").unwrap();
        let my = defs.iter().find(|d| d.name == "Mouse Y").unwrap();
        let ms = defs.iter().find(|d| d.name == "Mouse ScrollWheel").unwrap();
        assert_eq!(mx.mouse, "x");
        assert_eq!(my.mouse, "y");
        assert_eq!(ms.mouse, "scroll");
        for d in [mx, my, ms] {
            assert!((d.sensitivity - 0.1).abs() < 1e-6);
            assert_eq!(d.dead, 0.0);
            assert_eq!(d.gravity, 0.0);
        }
    }

    #[test]
    fn ejes_de_raton_sin_suavizado_ni_clamp() {
        let mut bank = banco_default();
        let ix = bank.index_of("Mouse X").unwrap();
        let iy = bank.index_of("Mouse Y").unwrap();
        let is = bank.index_of("Mouse ScrollWheel").unwrap();

        let f = bank.update_full(
            0.016,
            &|_| false,
            &|_| 0.0,
            &|_| false,
            &|_| 0.0,
            MouseDelta { dx: 10.0, dy: 10.0, scroll_y: 2.0 },
        );
        assert!((f.values[ix] - 1.0).abs() < 1e-6);
        // dy hacia abajo en ventana => Mouse Y negativa (arriba positivo)
        assert!((f.values[iy] + 1.0).abs() < 1e-6);
        assert!((f.values[is] - 0.2).abs() < 1e-6);
        assert!(!f.buttons[ix] && !f.buttons_down[ix] && !f.buttons_up[ix]);

        // Sin clamp a [-1,1]: 100 px * 0.1 = 10 en un solo frame
        let f = bank.update_full(
            0.016,
            &|_| false,
            &|_| 0.0,
            &|_| false,
            &|_| 0.0,
            MouseDelta { dx: 100.0, dy: 0.0, scroll_y: 0.0 },
        );
        assert!((f.values[ix] - 10.0).abs() < 1e-5);

        // update_with_pad delega con delta cero: los ejes de ratón no se mueven
        let f = bank.update_with_pad(0.016, &|_| false, &|_| 0.0, &|_| false, &|_| 0.0);
        assert_eq!(f.values[ix], 0.0);
        assert_eq!(f.values[iy], 0.0);
    }

    #[test]
    fn eje_de_raton_invertido() {
        let mut def = InputAxisDef::mouse_axis("Mouse X Inv", "x");
        def.invert = true;
        let mut bank = AxisBank::new(vec![def]);
        let f = bank.update_full(
            0.016,
            &|_| false,
            &|_| 0.0,
            &|_| false,
            &|_| 0.0,
            MouseDelta { dx: 10.0, dy: 0.0, scroll_y: 0.0 },
        );
        assert!((f.values[0] + 1.0).abs() < 1e-6);
        assert!(!f.buttons[0]);
    }

    #[test]
    fn nombres_canonicos_de_tecla() {
        assert_eq!(key_bit_index("a"), Some(0));
        assert_eq!(key_bit_index("z"), Some(25));
        assert_eq!(key_bit_index("0"), Some(26));
        assert_eq!(key_bit_index("9"), Some(35));
        assert_eq!(key_bit_index("space"), Some(36));
        assert_eq!(key_bit_index("pagedown"), Some(46));
        assert_eq!(key_bit_index("up"), Some(47));
        assert_eq!(key_bit_index("right"), Some(50));
        assert_eq!(key_bit_index("shift_left"), Some(51));
        assert_eq!(key_bit_index("alt_right"), Some(56));
        assert_eq!(key_bit_index("f1"), Some(57));
        assert_eq!(key_bit_index("f12"), Some(68));
        assert_eq!(key_bit_index("comma"), Some(69));
        assert_eq!(key_bit_index("grave"), Some(79));
        assert_eq!(key_bit_index("nope"), None);
        for (i, name) in KEY_NAMES.iter().enumerate() {
            assert_eq!(key_bit_index(name), Some(i as u32));
            assert_eq!(key_name_for_index(i), Some(*name));
        }
        assert_eq!(key_name_for_index(KEY_COUNT), None);
    }

    #[test]
    fn mascaras_de_teclas_con_bordes() {
        reset_key_masks();
        // "a" = bit 0 (palabra 0); "f12" = bit 68 => palabra 1, bit 4
        let a = 1u64;
        let f12 = 1u64 << (68 - 64);

        let (held, down, up) = key_masks([a, 0]);
        assert_eq!(held, [a, 0]);
        assert_eq!(down, [a, 0]);
        assert_eq!(up, [0, 0]);

        let (_, down, up) = key_masks([a, f12]);
        assert_eq!(down, [0, f12]);
        assert_eq!(up, [0, 0]);

        let (_, down, up) = key_masks([0, 0]);
        assert_eq!(down, [0, 0]);
        assert_eq!(up, [a, f12]);

        // Sonda recarga (R): el borde de bajada se entrega una
        // sola vez aunque la tecla siga pulsada, y el de subida
        // al soltar; un segundo toque vuelve a entregar down.
        reset_key_masks();
        let r = 1u64 << key_bit_index("r").expect("r canónica");
        let (held, down, _) = key_masks([r, 0]);
        assert_eq!((held, down), ([r, 0], [r, 0]));
        let (_, down, _) = key_masks([r, 0]);
        assert_eq!(down, [0, 0], "mantenida: sin down repetido");
        let (_, _, up) = key_masks([0, 0]);
        assert_eq!(up, [r, 0]);
        let (_, down, _) = key_masks([r, 0]);
        assert_eq!(down, [r, 0], "segundo toque: down otra vez");

        reset_key_masks();
    }
}
