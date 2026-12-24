//! Estado del ratón alimentado por los eventos de winit.
//!
//! `MouseState` es el acumulador que `window_event` alimenta con
//! `CursorMoved` / `MouseInput` / `MouseWheel` y que `render_frame`
//! consume una vez por frame con `take_frame`:
//!
//! - La posición se guarda en píxeles físicos de ventana, tal y como la
//!   entrega winit. El delta se acumula por diferencia con la posición
//!   anterior; el primer `CursorMoved` no genera delta.
//! - `left_held` / `right_held` / `middle_held` reflejan el estado continuo
//!   de los tres botones.
//! - Cada botón tiene sus bordes down/up: registran la transición aunque
//!   pulsación y liberación caigan entre dos frames, y se limpian al
//!   consumirlos, entregando cada transición exactamente una vez.
//! - La rueda se acumula en líneas en un acumulador propio para el input
//!   de juego, independiente de `rueda_acumulada` del ScrollRect.

/// Estado del ratón entre eventos de winit y frames de render.
#[derive(Debug, Clone, Copy)]
pub struct MouseState {
    /// Última posición conocida, en píxeles físicos de ventana
    /// (origen arriba a la izquierda, como entrega winit).
    pub pos: (f64, f64),
    /// Botón izquierdo actualmente pulsado.
    pub left_held: bool,
    /// Botón derecho actualmente pulsado (Input v2: «mouse1»).
    pub right_held: bool,
    /// Botón central actualmente pulsado (Input v2: «mouse2»).
    pub middle_held: bool,
    left_down_edge: bool,
    left_up_edge: bool,
    right_down_edge: bool,
    right_up_edge: bool,
    middle_down_edge: bool,
    middle_up_edge: bool,
    last_pos: Option<(f64, f64)>,
    delta_x: f32,
    delta_y: f32,
    scroll_x: f32,
    scroll_y: f32,
}

/// Estado consumido una vez por frame (deltas, rueda y máscaras de botones).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MouseFrame {
    /// Delta acumulado del frame en píxeles de ventana, +derecha.
    pub delta_x: f32,
    /// Delta acumulado del frame en píxeles de ventana, +abajo.
    pub delta_y: f32,
    /// Rueda acumulada del frame en líneas, +derecha.
    pub scroll_x: f32,
    /// Rueda acumulada del frame en líneas, +arriba/adelante.
    pub scroll_y: f32,
    /// bit0 izquierdo, bit1 derecho, bit2 central (estado continuo).
    pub held: u32,
    /// bit0 izquierdo, bit1 derecho, bit2 central (borde de bajada).
    pub down: u32,
    /// bit0 izquierdo, bit1 derecho, bit2 central (borde de subida).
    pub up: u32,
}

impl Default for MouseState {
    fn default() -> Self {
        Self::new()
    }
}

impl MouseState {
    pub fn new() -> Self {
        Self {
            pos: (0.0, 0.0),
            left_held: false,
            right_held: false,
            middle_held: false,
            left_down_edge: false,
            left_up_edge: false,
            right_down_edge: false,
            right_up_edge: false,
            middle_down_edge: false,
            middle_up_edge: false,
            last_pos: None,
            delta_x: 0.0,
            delta_y: 0.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
        }
    }

    /// Registra un `CursorMoved` de winit. El primer evento solo fija la
    /// posición de referencia (sin delta); los siguientes acumulan la
    /// diferencia respecto al anterior.
    pub fn on_cursor_moved(&mut self, x: f64, y: f64) {
        if let Some((lx, ly)) = self.last_pos {
            self.delta_x += (x - lx) as f32;
            self.delta_y += (y - ly) as f32;
        }
        self.last_pos = Some((x, y));
        self.pos = (x, y);
    }

    /// Delta relativo crudo (DeviceEvent::MouseMotion) con el cursor
    /// capturado: no depende de la posición ni se agota en el borde.
    pub fn on_mouse_motion(&mut self, dx: f64, dy: f64) {
        self.delta_x += dx as f32;
        self.delta_y += dy as f32;
    }

    /// Fija la referencia de posición sin generar delta (warp al
    /// centro al capturar, para no inventar un salto).
    pub fn reset_last_pos(&mut self, x: f64, y: f64) {
        self.last_pos = Some((x, y));
        self.pos = (x, y);
    }

    fn update_button(
        held: &mut bool,
        down_edge: &mut bool,
        up_edge: &mut bool,
        pressed: bool,
    ) {
        if pressed && !*held {
            *down_edge = true;
        } else if !pressed && *held {
            *up_edge = true;
        }
        *held = pressed;
    }

    /// Registra un `MouseInput` del botón izquierdo de winit.
    /// Las repeticiones del mismo estado no generan bordes nuevos.
    pub fn on_left_button(&mut self, pressed: bool) {
        Self::update_button(
            &mut self.left_held,
            &mut self.left_down_edge,
            &mut self.left_up_edge,
            pressed,
        );
    }

    /// Registra un `MouseInput` del botón derecho.
    pub fn on_right_button(&mut self, pressed: bool) {
        Self::update_button(
            &mut self.right_held,
            &mut self.right_down_edge,
            &mut self.right_up_edge,
            pressed,
        );
    }

    /// Registra un `MouseInput` del botón central.
    pub fn on_middle_button(&mut self, pressed: bool) {
        Self::update_button(
            &mut self.middle_held,
            &mut self.middle_down_edge,
            &mut self.middle_up_edge,
            pressed,
        );
    }

    /// Reset de botones al perder foco la ventana (Unity resetea
    /// los dispositivos): ningún botón queda pegado si su
    /// liberación ocurrió con otra ventana enfocada.
    pub fn reset_buttons(&mut self) {
        self.left_held = false;
        self.right_held = false;
        self.middle_held = false;
        self.left_down_edge = false;
        self.left_up_edge = false;
        self.right_down_edge = false;
        self.right_up_edge = false;
        self.middle_down_edge = false;
        self.middle_up_edge = false;
        self.delta_x = 0.0;
        self.delta_y = 0.0;
        self.last_pos = None;
    }

    /// Acumula rueda en líneas (+x derecha, +y arriba/adelante, semántica
    /// winit 0.30). El llamante conserva su propio acumulador para ScrollRect.
    pub fn on_scroll(&mut self, scroll_x: f32, scroll_y: f32) {
        self.scroll_x += scroll_x;
        self.scroll_y += scroll_y;
    }

    /// Consume todo el estado pendiente del frame: deltas, rueda, máscaras
    /// de botones (held/down/up) y bordes. El estado continuo `*_held` y la
    /// posición no se limpian.
    pub fn take_frame(&mut self) -> MouseFrame {
        // Toque sub-frame (down+up entre dos frames, típico con
        // frames lentos): en Unity el down se ve un frame y el up
        // al siguiente; entregar ambos juntos hacía que el script
        // presionara y soltara antes de su FixedUpdate (disparo
        // de Lu en FiringRange). Se difiere el up un frame y el
        // botón cuenta como held en este.
        let mut diferir_up = [false; 3];
        for (i, (held_b, down_b, up_b)) in [
            (self.left_held, self.left_down_edge, self.left_up_edge),
            (self.right_held, self.right_down_edge, self.right_up_edge),
            (self.middle_held, self.middle_down_edge, self.middle_up_edge),
        ]
        .iter()
        .enumerate()
        {
            diferir_up[i] = *down_b && *up_b && !*held_b;
        }
        let held = (self.left_held as u32)
            | ((self.right_held as u32) << 1)
            | ((self.middle_held as u32) << 2)
            | (diferir_up[0] as u32)
            | ((diferir_up[1] as u32) << 1)
            | ((diferir_up[2] as u32) << 2);
        let down = (self.left_down_edge as u32)
            | ((self.right_down_edge as u32) << 1)
            | ((self.middle_down_edge as u32) << 2);
        let up = ((self.left_up_edge && !diferir_up[0]) as u32)
            | (((self.right_up_edge && !diferir_up[1]) as u32) << 1)
            | (((self.middle_up_edge && !diferir_up[2]) as u32) << 2);

        let frame = MouseFrame {
            delta_x: self.delta_x,
            delta_y: self.delta_y,
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            held,
            down,
            up,
        };

        self.delta_x = 0.0;
        self.delta_y = 0.0;
        self.scroll_x = 0.0;
        self.scroll_y = 0.0;
        self.left_down_edge = false;
        self.left_up_edge = diferir_up[0];
        self.right_down_edge = false;
        self.right_up_edge = diferir_up[1];
        self.middle_down_edge = false;
        self.middle_up_edge = diferir_up[2];
        frame
    }

    /// Consume los bordes pendientes del botón izquierdo (API histórica,
    /// solo tests: el frame real usa `take_frame`).
    #[cfg(test)]
    pub fn take_edges(&mut self) -> (bool, bool) {
        let edges = (self.left_down_edge, self.left_up_edge);
        self.left_down_edge = false;
        self.left_up_edge = false;
        edges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_posicion_sigue_al_cursor() {
        let mut m = MouseState::new();
        m.on_cursor_moved(120.0, 45.0);
        assert_eq!(m.pos, (120.0, 45.0));
        m.on_cursor_moved(121.5, 46.25);
        assert_eq!(m.pos, (121.5, 46.25));
    }

    #[test]
    fn primer_cursor_moved_no_genera_delta_y_el_segundo_si() {
        let mut m = MouseState::new();
        m.on_cursor_moved(100.0, 200.0);
        let f = m.take_frame();
        assert_eq!((f.delta_x, f.delta_y), (0.0, 0.0));

        m.on_cursor_moved(110.0, 195.0);
        m.on_cursor_moved(112.0, 200.0);
        let f = m.take_frame();
        assert_eq!(f.delta_x, 12.0);
        assert_eq!(f.delta_y, 0.0);

        // El delta se consume una sola vez.
        let f = m.take_frame();
        assert_eq!((f.delta_x, f.delta_y), (0.0, 0.0));
    }

    #[test]
    fn pulsar_genera_borde_de_bajada_una_sola_vez() {
        let mut m = MouseState::new();
        m.on_left_button(true);
        assert!(m.left_held);
        assert_eq!(m.take_edges(), (true, false));
        // Sin eventos nuevos, el borde no se repite en el frame siguiente.
        assert_eq!(m.take_edges(), (false, false));
        assert!(m.left_held, "el estado continuo sobrevive al consumo de bordes");
    }

    #[test]
    fn soltar_genera_borde_de_subida_y_apaga_held() {
        let mut m = MouseState::new();
        m.on_left_button(true);
        let _ = m.take_edges();
        m.on_left_button(false);
        assert!(!m.left_held);
        assert_eq!(m.take_edges(), (false, true));
    }

    #[test]
    fn clic_rapido_antes_del_frame_entrega_ambos_bordes() {
        let mut m = MouseState::new();
        m.on_left_button(true);
        m.on_left_button(false);
        assert_eq!(m.take_edges(), (true, true));
        assert!(!m.left_held);
    }

    #[test]
    fn estados_repetidos_no_generan_bordes() {
        let mut m = MouseState::new();
        m.on_left_button(true);
        m.on_left_button(true);
        assert_eq!(m.take_edges(), (true, false));
        m.on_left_button(false);
        m.on_left_button(false);
        assert_eq!(m.take_edges(), (false, true));
    }

    #[test]
    fn liberar_sin_pulsar_no_genera_borde() {
        let mut m = MouseState::new();
        m.on_left_button(false);
        assert_eq!(m.take_edges(), (false, false));
        assert!(!m.left_held);
    }

    #[test]
    fn bordes_y_mascaras_de_derecho_y_central() {
        let mut m = MouseState::new();

        m.on_right_button(true);
        let f = m.take_frame();
        assert_eq!(f.held & 2, 2);
        assert_eq!(f.down & 2, 2);
        assert_eq!(f.up & 2, 0);

        // Repetición sin liberación: sin borde nuevo.
        m.on_right_button(true);
        let f = m.take_frame();
        assert_eq!(f.down & 2, 0);
        assert_eq!(f.held & 2, 2);

        m.on_middle_button(true);
        let f = m.take_frame();
        assert_eq!(f.held & 4, 4);
        assert_eq!(f.down & 4, 4);

        m.on_right_button(false);
        m.on_middle_button(false);
        let f = m.take_frame();
        assert_eq!(f.held & 6, 0);
        assert_eq!(f.up & 2, 2);
        assert_eq!(f.up & 4, 4);
    }

    #[test]
    fn clic_rapido_derecho_entrega_ambos_bordes() {
        // Toque sub-frame: down+held este frame, up al siguiente.
        let mut m = MouseState::new();
        m.on_right_button(true);
        m.on_right_button(false);
        let f = m.take_frame();
        assert_eq!(f.held & 2, 2);
        assert_eq!(f.down & 2, 2);
        assert_eq!(f.up & 2, 0);
        let f = m.take_frame();
        assert_eq!(f.held & 2, 0);
        assert_eq!(f.up & 2, 2);
    }

    /// Sonda ADS toggle al primer intento: un consumidor que
    /// alterna estado en el borde de bajada del botón derecho
    /// entra con el primer clic y sale con el segundo, sin
    /// re-alternar mientras se mantiene ni al soltar.
    #[test]
    fn toggle_derecho_primer_clic_entra_segundo_sale() {
        let mut m = MouseState::new();
        let mut apuntando = false;
        let mut alternancias = 0;
        fn frame(m: &mut MouseState, apuntando: &mut bool, alternancias: &mut i32) -> MouseFrame {
            let f = m.take_frame();
            if f.down & 2 != 0 {
                *apuntando = !*apuntando;
                *alternancias += 1;
            }
            f
        }
        // Primer clic derecho: entra en ese mismo frame.
        m.on_right_button(true);
        let f = frame(&mut m, &mut apuntando, &mut alternancias);
        assert!(apuntando && f.held & 2 != 0);
        // Mantenido varios frames: no re-alterna.
        for _ in 0..5 {
            frame(&mut m, &mut apuntando, &mut alternancias);
        }
        assert!(apuntando && alternancias == 1);
        // Soltar no alterna; segundo clic sale al primer intento.
        m.on_right_button(false);
        frame(&mut m, &mut apuntando, &mut alternancias);
        assert!(apuntando && alternancias == 1);
        m.on_right_button(true);
        frame(&mut m, &mut apuntando, &mut alternancias);
        assert!(!apuntando && alternancias == 2);
        m.on_right_button(false);
        frame(&mut m, &mut apuntando, &mut alternancias);
        assert!(!apuntando && alternancias == 2);
    }

    #[test]
    fn rueda_se_acumula_y_se_consume_una_vez() {
        let mut m = MouseState::new();
        m.on_scroll(1.0, -2.0);
        m.on_scroll(0.5, 3.0);
        let f = m.take_frame();
        assert_eq!(f.scroll_x, 1.5);
        assert_eq!(f.scroll_y, 1.0);
        let f = m.take_frame();
        assert_eq!((f.scroll_x, f.scroll_y), (0.0, 0.0));
    }

    #[test]
    fn toque_subframe_difiere_el_up_un_frame() {
        let mut m = MouseState::new();
        m.on_left_button(true);
        m.on_left_button(false);
        let f1 = m.take_frame();
        assert_eq!(f1.down, 1);
        assert_eq!(f1.up, 0);
        assert_eq!(f1.held, 1);
        let f2 = m.take_frame();
        assert_eq!(f2.down, 0);
        assert_eq!(f2.up, 1);
        assert_eq!(f2.held, 0);
    }

    #[test]
    fn reset_buttons_al_perder_foco_no_deja_botones_pegados() {
        let mut m = MouseState::new();
        m.on_cursor_moved(0.0, 0.0);
        m.on_cursor_moved(9.0, 9.0);
        m.on_left_button(true);
        m.on_right_button(true);
        m.reset_buttons();
        let f = m.take_frame();
        assert_eq!((f.held, f.down, f.up), (0, 0, 0));
        assert_eq!((f.delta_x, f.delta_y), (0.0, 0.0));
        // El primer movimiento tras recuperar foco no inventa delta.
        m.on_cursor_moved(100.0, 100.0);
        let f = m.take_frame();
        assert_eq!((f.delta_x, f.delta_y), (0.0, 0.0));
    }

    #[test]
    fn take_frame_combina_delta_rueda_y_botones() {
        let mut m = MouseState::new();
        m.on_cursor_moved(0.0, 0.0);
        m.on_cursor_moved(5.0, 7.0);
        m.on_left_button(true);
        m.on_middle_button(true);
        m.on_scroll(0.0, 1.0);
        let f = m.take_frame();
        assert_eq!(f.delta_x, 5.0);
        assert_eq!(f.delta_y, 7.0);
        assert_eq!(f.scroll_y, 1.0);
        assert_eq!(f.held, 1 | 4);
        assert_eq!(f.down, 1 | 4);
        assert_eq!(f.up, 0);
    }
}
