//! Despachador de eventos de puntero (F10, pieza del despachador):
//! la máquina de estados que convierte el estado del ratón de cada
//! frame (entidad bajo el puntero según el hit-test, bordes de
//! pulsación/liberación y posición) en la secuencia de eventos de
//! `UnityEngine.EventSystems` de Unity: Enter/Exit al cambiar el
//! hover, Down al pulsar, Up al soltar, Click si la suelta cae sobre
//! lo pulsado sin arrastrar, y BeginDrag/Drag/EndDrag/Drop cuando la
//! pulsación supera el umbral de arrastre.
//!
//! Es lógica pura sobre entidades (u64): no conoce la escena ni C#.
//! La app lo alimenta por frame con el resultado del hit-test y
//! entrega cada evento al host de scripts, que lo despacha en la
//! fachada con `ExecuteEvents`. El umbral de arrastre por defecto
//! reutiliza el del clic del Canvas (`UMBRAL_CLIC_PX` = 10 px, el
//! `pixelDragThreshold` de Unity), para que un gesto no sea clic
//! para una ruta y arrastre para la otra.

use crate::interaccion::UMBRAL_CLIC_PX;

/// Un evento de puntero listo para despachar a la entidad destino.
/// `objetivo` es la entidad que recibe el evento en la fachada (el
/// equivalente al GameObject de Unity sobre el que corre
/// `ExecuteEvents`); la burbuja por la jerarquía la hace C#.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventoPuntero {
    /// El puntero entró en la entidad (IPointerEnterHandler).
    Enter { objetivo: u64 },
    /// El puntero salió de la entidad (IPointerExitHandler).
    Exit { objetivo: u64 },
    /// Pulsación sobre la entidad (IPointerDownHandler).
    Down { objetivo: u64 },
    /// Liberación: la recibe la entidad PULSADA (IPointerUpHandler),
    /// caiga el puntero donde caiga, como en Unity.
    Up { objetivo: u64 },
    /// Clic completo: pulsación y suelta sobre la misma entidad sin
    /// arrastre (IPointerClickHandler; en un Button dispara onClick).
    Click { objetivo: u64 },
    /// La pulsación superó el umbral: empieza el arrastre
    /// (IBeginDragHandler sobre lo pulsado).
    BeginDrag { objetivo: u64 },
    /// Arrastre en curso, un evento por frame (IDragHandler).
    Drag { objetivo: u64 },
    /// Fin del arrastre (IEndDragHandler sobre lo arrastrado).
    EndDrag { objetivo: u64 },
    /// Suelta de un arrastre sobre otra entidad (IDropHandler sobre
    /// la entidad bajo el puntero al soltar).
    Drop { objetivo: u64 },
}

impl EventoPuntero {
    pub fn objetivo(&self) -> u64 {
        match *self {
            EventoPuntero::Enter { objetivo }
            | EventoPuntero::Exit { objetivo }
            | EventoPuntero::Down { objetivo }
            | EventoPuntero::Up { objetivo }
            | EventoPuntero::Click { objetivo }
            | EventoPuntero::BeginDrag { objetivo }
            | EventoPuntero::Drag { objetivo }
            | EventoPuntero::EndDrag { objetivo }
            | EventoPuntero::Drop { objetivo } => objetivo,
        }
    }

    /// Código estable del tipo de evento en la frontera con C#
    /// (`RuntimeBridge.DispatchPointerEvent`): no reordenar.
    pub fn codigo(&self) -> i32 {
        match self {
            EventoPuntero::Enter { .. } => 0,
            EventoPuntero::Exit { .. } => 1,
            EventoPuntero::Down { .. } => 2,
            EventoPuntero::Up { .. } => 3,
            EventoPuntero::Click { .. } => 4,
            EventoPuntero::BeginDrag { .. } => 5,
            EventoPuntero::Drag { .. } => 6,
            EventoPuntero::EndDrag { .. } => 7,
            EventoPuntero::Drop { .. } => 8,
        }
    }

    pub fn nombre(&self) -> &'static str {
        match self {
            EventoPuntero::Enter { .. } => "PointerEnter",
            EventoPuntero::Exit { .. } => "PointerExit",
            EventoPuntero::Down { .. } => "PointerDown",
            EventoPuntero::Up { .. } => "PointerUp",
            EventoPuntero::Click { .. } => "PointerClick",
            EventoPuntero::BeginDrag { .. } => "BeginDrag",
            EventoPuntero::Drag { .. } => "Drag",
            EventoPuntero::EndDrag { .. } => "EndDrag",
            EventoPuntero::Drop { .. } => "Drop",
        }
    }
}

/// Estado del gesto en curso del despachador.
#[derive(Debug, Clone, Copy, Default)]
pub struct DespachadorPuntero {
    /// Entidad bajo el puntero en el último frame alimentado.
    hover: Option<u64>,
    /// Entidad pulsada que aún no se ha soltado.
    pulsado: Option<u64>,
    /// Posición de la pulsación en curso (espacio del Canvas).
    press_pos: [f32; 2],
    /// La pulsación en curso ya superó el umbral de arrastre.
    arrastrando: bool,
    /// Umbral en píxeles para distinguir clic de arrastre.
    umbral_px: f32,
}

impl DespachadorPuntero {
    pub fn new() -> Self {
        Self {
            umbral_px: UMBRAL_CLIC_PX,
            ..Default::default()
        }
    }

    pub fn set_umbral_px(&mut self, umbral_px: f32) {
        self.umbral_px = umbral_px.max(0.0);
    }

    pub fn hover(&self) -> Option<u64> {
        self.hover
    }

    pub fn pulsado(&self) -> Option<u64> {
        self.pulsado
    }

    pub fn arrastrando(&self) -> bool {
        self.arrastrando
    }

    /// Cancela el gesto en curso sin emitir eventos (cambio de
    /// escena, fin de Play…): el estado vuelve a vacío.
    pub fn cancelar(&mut self) {
        self.hover = None;
        self.pulsado = None;
        self.arrastrando = false;
    }

    /// Alimenta un frame y devuelve los eventos que produce, en
    /// orden de despacho.
    ///
    /// - `hover`: entidad bajo el puntero este frame (hit-test ya
    ///   hecho por la app; None = vacío o puntero fuera del Canvas).
    /// - `down_edge` / `up_edge`: bordes del botón izquierdo del
    ///   ratón consumidos este frame.
    /// - `pos`: posición del puntero en el mismo espacio que usó el
    ///   hit-test (píxeles del Canvas).
    pub fn alimentar(
        &mut self,
        hover: Option<u64>,
        down_edge: bool,
        up_edge: bool,
        pos: [f32; 2],
    ) -> Vec<EventoPuntero> {
        let mut eventos = Vec::new();

        // Enter/Exit por cambio de hover (también durante un
        // arrastre, como en Unity).
        if hover != self.hover {
            if let Some(anterior) = self.hover {
                eventos.push(EventoPuntero::Exit { objetivo: anterior });
            }
            if let Some(nuevo) = hover {
                eventos.push(EventoPuntero::Enter { objetivo: nuevo });
            }
            self.hover = hover;
        }

        if down_edge {
            if let Some(objetivo) = hover {
                self.pulsado = Some(objetivo);
                self.press_pos = pos;
                self.arrastrando = false;
                eventos.push(EventoPuntero::Down { objetivo });
            } else {
                self.pulsado = None;
                self.arrastrando = false;
            }
        }

        // Arrastre: se detecta por distancia desde la pulsación
        // mientras el botón sigue abajo (sin borde de suelta).
        if !up_edge {
            if let Some(objetivo) = self.pulsado {
                let dx = pos[0] - self.press_pos[0];
                let dy = pos[1] - self.press_pos[1];
                if !self.arrastrando && dx.hypot(dy) >= self.umbral_px {
                    self.arrastrando = true;
                    eventos.push(EventoPuntero::BeginDrag { objetivo });
                }
                if self.arrastrando {
                    eventos.push(EventoPuntero::Drag { objetivo });
                }
            }
        }

        if up_edge {
            if let Some(objetivo) = self.pulsado.take() {
                eventos.push(EventoPuntero::Up { objetivo });
                if self.arrastrando {
                    eventos.push(EventoPuntero::EndDrag { objetivo });
                    if let Some(destino) = hover {
                        if destino != objetivo {
                            eventos.push(EventoPuntero::Drop { objetivo: destino });
                        }
                    }
                } else if hover == Some(objetivo) {
                    eventos.push(EventoPuntero::Click { objetivo });
                }
                self.arrastrando = false;
            }
        }

        eventos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_exit_al_cambiar_el_hover() {
        let mut d = DespachadorPuntero::new();
        assert_eq!(
            d.alimentar(Some(7), false, false, [0.0, 0.0]),
            vec![EventoPuntero::Enter { objetivo: 7 }]
        );
        assert!(d.alimentar(Some(7), false, false, [1.0, 0.0]).is_empty());
        assert_eq!(
            d.alimentar(Some(9), false, false, [2.0, 0.0]),
            vec![
                EventoPuntero::Exit { objetivo: 7 },
                EventoPuntero::Enter { objetivo: 9 },
            ]
        );
        assert_eq!(
            d.alimentar(None, false, false, [3.0, 0.0]),
            vec![EventoPuntero::Exit { objetivo: 9 }]
        );
    }

    #[test]
    fn clic_completo_down_up_click_sobre_lo_mismo() {
        let mut d = DespachadorPuntero::new();
        d.alimentar(Some(3), false, false, [10.0, 10.0]);
        assert_eq!(
            d.alimentar(Some(3), true, false, [10.0, 10.0]),
            vec![EventoPuntero::Down { objetivo: 3 }]
        );
        assert_eq!(
            d.alimentar(Some(3), false, true, [11.0, 10.0]),
            vec![
                EventoPuntero::Up { objetivo: 3 },
                EventoPuntero::Click { objetivo: 3 },
            ]
        );
    }

    #[test]
    fn soltar_fuera_no_es_clic_pero_up_llega_a_lo_pulsado() {
        let mut d = DespachadorPuntero::new();
        d.alimentar(Some(3), true, false, [10.0, 10.0]);
        let evs = d.alimentar(Some(4), false, true, [12.0, 10.0]);
        assert_eq!(
            evs,
            vec![
                EventoPuntero::Exit { objetivo: 3 },
                EventoPuntero::Enter { objetivo: 4 },
                EventoPuntero::Up { objetivo: 3 },
            ]
        );
    }

    #[test]
    fn arrastre_begin_drag_enddrag_y_drop() {
        let mut d = DespachadorPuntero::new();
        d.alimentar(Some(3), true, false, [10.0, 10.0]);
        let evs = d.alimentar(Some(3), false, false, [30.0, 10.0]);
        assert_eq!(
            evs,
            vec![
                EventoPuntero::BeginDrag { objetivo: 3 },
                EventoPuntero::Drag { objetivo: 3 },
            ]
        );
        let evs = d.alimentar(Some(8), false, true, [40.0, 10.0]);
        assert_eq!(
            evs,
            vec![
                EventoPuntero::Exit { objetivo: 3 },
                EventoPuntero::Enter { objetivo: 8 },
                EventoPuntero::Up { objetivo: 3 },
                EventoPuntero::EndDrag { objetivo: 3 },
                EventoPuntero::Drop { objetivo: 8 },
            ]
        );
    }

    #[test]
    fn pulsar_en_vacio_no_genera_down_ni_click() {
        let mut d = DespachadorPuntero::new();
        assert!(d.alimentar(None, true, false, [0.0, 0.0]).is_empty());
        assert!(d.alimentar(None, false, true, [0.0, 0.0]).is_empty());
    }

    #[test]
    fn codigos_estables_para_la_frontera() {
        assert_eq!(EventoPuntero::Enter { objetivo: 1 }.codigo(), 0);
        assert_eq!(EventoPuntero::Click { objetivo: 1 }.codigo(), 4);
        assert_eq!(EventoPuntero::Drop { objetivo: 1 }.codigo(), 8);
    }
}
