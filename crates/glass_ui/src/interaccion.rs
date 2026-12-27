use crate::api::{DestinoSoltar, DocumentoColocado, EstadoPseudo, SesionArrastre};
use glass_core::scene::{resolver_transicion_boton, TransicionBoton, UIButtonData};
use crate::documento::{grupo_bloquea_raycast, grupo_interactable, Documento};
use crate::pintor::{clip_para_nodo, dentro_rect_redondeado, MedidaImagenNula};

/// Devuelve los índices de `doc.nodos` en orden de pintado:
/// primero los nodos normales en orden DFS (0, 1, 2, …),
/// luego los de capa superior ordenados por (sort_order, posición DFS).
pub fn orden_pintado(_doc: &Documento, colocado: &DocumentoColocado) -> Vec<usize> {
    let mut normales: Vec<usize> = Vec::new();
    let mut superiores: Vec<(i32, usize, usize)> = Vec::new(); // (sort_order, dfs_pos, idx)

    for (dfs_pos, nc) in colocado.nodos.iter().enumerate() {
        let idx = nc.nodo;
        let es_superior = nc.estilos.override_sorting == Some(true);
        if es_superior {
            let so = nc.estilos.sort_order.unwrap_or(0);
            superiores.push((so, dfs_pos, idx));
        } else {
            normales.push(idx);
        }
    }

    // Los superiores se ordenan por (sort_order, posición DFS)
    superiores.sort_by_key(|&(so, dfs, _)| (so, dfs));

    let mut resultado = normales;
    for (_, _, idx) in superiores {
        resultado.push(idx);
    }
    resultado
}

/// Devuelve la entidad del nodo más al frente (último en orden de pintado)
/// que contenga el punto y sea raycast target válido.
///
/// Reglas de exclusión:
/// - Nodo inactivo
/// - `es_canvas_raiz == true`
/// - `raycast_target == false`
/// - Si tiene botón y `interactable == false`
/// - Si `doc.nodos.len() != colocado.nodos.len()` → None
pub fn hit_test(
    doc: &Documento,
    colocado: &DocumentoColocado,
    x: f32,
    y: f32,
) -> Option<u64> {
    if doc.nodos.len() != colocado.nodos.len() {
        return None;
    }

    let orden = orden_pintado(doc, colocado);

    // Recorremos al revés: el último pintado es el que está más arriba
    for &idx in orden.iter().rev() {
        let nodo = &doc.nodos[idx];
        let nc = &colocado.nodos[idx];

        if !nodo.activo {
            continue;
        }
        if nodo.es_canvas_raiz {
            continue;
        }
        if !nodo.raycast_target {
            continue;
        }
        // CanvasGroup: blocksRaycasts=false excluye el grupo entero
        // del raycast gráfico e interactable=false deshabilita su
        // entrada (manual Unity class-CanvasGroup).
        if !grupo_bloquea_raycast(doc, idx) || !grupo_interactable(doc, idx) {
            continue;
        }
        if !nc.rect.contiene(x, y) {
            continue;
        }
        // M2 (V5c): el punto debe estar dentro del clip heredado del
        // pintor (mismo rect + radios). La máscara en sí no se recorta
        // (el clip solo mira ancestros), así que sigue clicable entera.
        if let Some((clip_rect, clip_radios, _soft)) = clip_para_nodo(doc, colocado, idx, &MedidaImagenNula) {
            if !dentro_rect_redondeado(x, y, clip_rect, clip_radios) {
                continue;
            }
        }
        // Si tiene botón, debe ser interactable
        if let Some(ref btn) = nodo.boton {
            if !btn.interactable {
                continue;
            }
        }
        return Some(nodo.entidad);
    }
    None
}

/// Estado de pseudo-clase de un botón a partir de su situación en el
/// frame (Controles UI 5, D-V4-1): deshabilitado gana a todo; pulsado
/// exige estar bajo el puntero; seleccionado solo si no hay hover ni
/// pulsación. Función pura.
pub fn estado_boton(
    hover: bool,
    pulsado: bool,
    interactable: bool,
    seleccionado: bool,
) -> EstadoPseudo {
    if !interactable {
        return EstadoPseudo {
            disabled: true,
            ..EstadoPseudo::default()
        };
    }
    EstadoPseudo {
        hover,
        active: pulsado && hover,
        disabled: false,
        focus: false,
        selected: seleccionado && !hover && !pulsado,
    }
}

/// Color objetivo de un botón con transición ColorTint según su estado
/// (Controles UI 5): el color del estado × color_multiplier (canales
/// fijados a 0..=1). Sin ColorTint devuelve target_graphic_color
/// (legado). Función pura.
pub fn color_objetivo_boton(boton: &UIButtonData, estado: &EstadoPseudo) -> [f32; 4] {
    if resolver_transicion_boton(&boton.transition) != TransicionBoton::TinteColor {
        return boton.target_graphic_color;
    }
    let base = if estado.disabled {
        boton.colors.disabled
    } else if estado.active {
        boton.colors.pressed
    } else if estado.hover {
        boton.colors.highlighted
    } else if estado.selected {
        boton.colors.selected
    } else {
        boton.colors.normal
    };
    let m = boton.colors.color_multiplier;
    [
        (base[0] * m).clamp(0.0, 1.0),
        (base[1] * m).clamp(0.0, 1.0),
        (base[2] * m).clamp(0.0, 1.0),
        (base[3] * m).clamp(0.0, 1.0),
    ]
}

/// Inicia un arrastre: busca el nodo draggable más al frente que contenga el punto.
///
/// Los nodos con `drag` presente pero `draggable == false` se saltan (no bloquean).
///
///
/// Campos de agarre:
/// - `agarre`: `[x - rect.x, y - rect.y]`
/// - `anclado_inicial`: `anchored_position` del `rect_transform` (o `[0.0, 0.0]`)
/// - `origen_inicial`: `[rect.x, rect.y]`
pub fn arrastre_pulsar(
    doc: &Documento,
    colocado: &DocumentoColocado,
    x: f32,
    y: f32,
) -> Option<SesionArrastre> {
    if doc.nodos.len() != colocado.nodos.len() {
        return None;
    }

    let orden = orden_pintado(doc, colocado);

    for &idx in orden.iter().rev() {
        let nodo = &doc.nodos[idx];
        let nc = &colocado.nodos[idx];

        if !nodo.activo {
            continue;
        }
        let drag = match &nodo.drag {
            Some(d) => d,
            None => continue,
        };
        if !drag.draggable {
            continue;
        }
        if !nc.rect.contiene(x, y) {
            continue;
        }
        // M2 (V5c): igual que hit_test, el arrastre no empieza fuera
        // del clip heredado.
        if let Some((clip_rect, clip_radios, _soft)) = clip_para_nodo(doc, colocado, idx, &MedidaImagenNula) {
            if !dentro_rect_redondeado(x, y, clip_rect, clip_radios) {
                continue;
            }
        }

        let agarre = [x - nc.rect.x, y - nc.rect.y];
        let anclado_inicial = nodo.rect_transform.anchored_position;
        let origen_inicial = [nc.rect.x, nc.rect.y];

        return Some(SesionArrastre {
            entidad: nodo.entidad,
            nombre: nodo.nombre.clone(),
            accion_inicio: drag.on_begin_drag.clone(),
            accion_fin: drag.on_drag_end.clone(),
            agarre,
            anclado_inicial,
            origen_inicial,
        });
    }
    None
}

/// Busca un destino de soltar bajo el punto, excluyendo la entidad arrastrada.
pub fn arrastre_soltar(
    doc: &Documento,
    colocado: &DocumentoColocado,
    arrastrada: u64,
    x: f32,
    y: f32,
) -> Option<DestinoSoltar> {
    if doc.nodos.len() != colocado.nodos.len() {
        return None;
    }

    let orden = orden_pintado(doc, colocado);

    for &idx in orden.iter().rev() {
        let nodo = &doc.nodos[idx];
        let nc = &colocado.nodos[idx];

        if !nodo.activo {
            continue;
        }
        if nodo.entidad == arrastrada {
            continue;
        }
        let drag = match &nodo.drag {
            Some(d) => d,
            None => continue,
        };
        if !drag.accepts_drop {
            continue;
        }
        if !nc.rect.contiene(x, y) {
            continue;
        }

        let anclado = nodo.rect_transform.anchored_position;

        return Some(DestinoSoltar {
            entidad: nodo.entidad,
            nombre: nodo.nombre.clone(),
            anclado,
            accion_soltar: drag.on_drop.clone(),
        });
    }
    None
}

/// Máquina de estados para detectar clics en botones.
///
/// Al pulsar registra la entidad bajo el puntero. Al soltar, si la suelta
/// cae en la misma entidad (o en un descendiente con botón), devuelve la
/// `on_click_action` del botón. Si la entidad pulsada no tiene botón,
/// burbujea por los ancestros hasta encontrar uno interactable.
pub const UMBRAL_CLIC_PX: f32 = 10.0;

pub struct RastreadorClic {
    pulsado: Option<u64>,
    pulsacion: Option<[f32; 2]>,
    umbral_px: f32,
}

impl Default for RastreadorClic {
    fn default() -> Self {
        Self::new()
    }
}

/// Control clickeado al soltar (Controles UI 7): un botón aporta su
/// acción; un Toggle solo su entidad (el cambio de estado lo aplica
/// quien recibe el clic, con la exclusividad del grupo).
#[derive(Debug, Clone, PartialEq)]
pub enum ClicCompletado {
    Boton(u64, String),
    Toggle(u64),
    Dropdown(u64),
}

impl RastreadorClic {
    /// Crea un rastreador sin pulsación activa.
    pub fn new() -> Self {
        Self {
            pulsado: None,
            pulsacion: None,
            umbral_px: UMBRAL_CLIC_PX,
        }
    }

    pub fn set_umbral_px(&mut self, umbral_px: f32) {
        self.umbral_px = umbral_px;
    }

    /// Registra la pulsación. Devuelve la entidad bajo el puntero, o None.
    pub fn pulsar(
        &mut self,
        doc: &Documento,
        colocado: &DocumentoColocado,
        x: f32,
        y: f32,
    ) -> Option<u64> {
        let ent = hit_test(doc, colocado, x, y);
        self.pulsado = ent;
        self.pulsacion = ent.map(|_| [x, y]);
        ent
    }

    /// Al soltar devuelve (entidad del botón, acción) si corresponde, y
    /// limpia el estado. La entidad es la del BOTÓN que aporta la acción
    /// (el propio nodo o su ancestro más cercano con botón interactable),
    /// no el nodo golpeado: si el clic cae sobre el texto hijo de un
    /// botón, la acción debe invocarse en el botón (ahí vive el script),
    /// no en la etiqueta. Un clic en un Toggle devuelve None aquí
    /// (no es un botón): usar `soltar_control`.
    pub fn soltar(
        &mut self,
        doc: &Documento,
        colocado: &DocumentoColocado,
        x: f32,
        y: f32,
    ) -> Option<(u64, String)> {
        match self.soltar_control(doc, colocado, x, y)? {
            ClicCompletado::Boton(ent, accion) => Some((ent, accion)),
            ClicCompletado::Toggle(_) => None,
            ClicCompletado::Dropdown(_) => None,
        }
    }

    /// Al soltar devuelve el control clickeado (botón o Toggle) si el
    /// gesto es un clic válido (misma entidad pulsada y suelta, dentro
    /// del umbral), y limpia el estado. El Toggle se resuelve como el
    /// botón: el propio nodo o su ancestro más cercano con Toggle.
    pub fn soltar_control(
        &mut self,
        doc: &Documento,
        colocado: &DocumentoColocado,
        x: f32,
        y: f32,
    ) -> Option<ClicCompletado> {
        let idx = self.gesto_completado(doc, colocado, x, y)?;
        if let Some((ent, accion)) = Self::accion_boton(doc, idx) {
            return Some(ClicCompletado::Boton(ent, accion));
        }
        if let Some(ent) = Self::toggle_en(doc, idx) {
            return Some(ClicCompletado::Toggle(ent));
        }
        Self::dropdown_en(doc, idx).map(ClicCompletado::Dropdown)
    }

    /// Núcleo común del gesto: consume la pulsación y devuelve el índice
    /// del nodo clickeado si la suelta cae en la misma entidad y dentro
    /// del umbral de movimiento.
    fn gesto_completado(
        &mut self,
        doc: &Documento,
        colocado: &DocumentoColocado,
        x: f32,
        y: f32,
    ) -> Option<usize> {
        let ent_pulsada = self.pulsado.take()?;
        let pulsacion = self.pulsacion.take()?;
        let dx = x - pulsacion[0];
        let dy = y - pulsacion[1];
        if dx.hypot(dy) >= self.umbral_px {
            return None;
        }
        let ent_suelta = hit_test(doc, colocado, x, y)?;
        if ent_suelta != ent_pulsada {
            return None;
        }
        doc.nodos.iter().position(|n| n.entidad == ent_pulsada)
    }

    /// Devuelve la entidad actualmente pulsada.
    pub fn pulsado(&self) -> Option<u64> {
        self.pulsado
    }

    /// Cancela un gesto a medias (p. ej. al cambiar de escena).
    pub fn cancelar(&mut self) {
        self.pulsado = None;
        self.pulsacion = None;
    }

    /// Entidad del Toggle del nodo o de su ancestro más cercano con
    /// Toggle. Un botón no interactable en la cadena bloquea la
    /// burbuja (como en `accion_boton`).
    fn toggle_en(doc: &Documento, mut idx: usize) -> Option<u64> {
        loop {
            let nodo = &doc.nodos[idx];
            if nodo.toggle.is_some() {
                return Some(nodo.entidad);
            }
            if let Some(ref btn) = nodo.boton {
                if !btn.interactable {
                    return None;
                }
            }
            idx = nodo.padre?;
        }
    }

    /// Devuelve la entidad del Dropdown del nodo o de su ancestro más
    /// cercano con Dropdown (Controles UI 10): el clic sobre el
    /// control cerrado abre el popup.
    fn dropdown_en(doc: &Documento, mut idx: usize) -> Option<u64> {
        loop {
            let nodo = &doc.nodos[idx];
            if nodo.dropdown.is_some() {
                return Some(nodo.entidad);
            }
            if let Some(ref btn) = nodo.boton {
                if !btn.interactable {
                    return None;
                }
            }
            idx = nodo.padre?;
        }
    }

    /// Busca (entidad del botón, acción) del nodo o de su ancestro más
    /// cercano con botón interactable.
    fn accion_boton(doc: &Documento, mut idx: usize) -> Option<(u64, String)> {
        loop {
            let nodo = &doc.nodos[idx];
            if let Some(ref btn) = nodo.boton {
                if btn.interactable {
                    return Some((nodo.entidad, btn.on_click_action.clone()));
                } else {
                    // Botón no interactable: no burbujea más
                    return None;
                }
            }
            // Subir al padre
            idx = nodo.padre?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{DocumentoColocado, MapaTexto, NodoColocado, RectColocado};
    use crate::documento::{Documento, NodoDocumento, TipoGraphic};
    use crate::estilos::StyleProps;
    use glass_core::scene::{RectMask2DData, RectTransformData, UIButtonData, UIDragData};

    /// Helper: documento con canvas raíz + un botón.
    fn doc_boton(interactable: bool) -> (Documento, DocumentoColocado) {
        let nodos = vec![
            NodoDocumento {
                canvas_group: None,
                entidad: 1,
                nombre: "Canvas".into(),
                padre: None,
                hijos: vec![1],
                graphic: TipoGraphic::Ninguno,
                es_canvas: true,
                es_canvas_raiz: true,
                activo: true,
                rect_transform: RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                anchor_min: [0.5, 0.5],
                anchor_max: [0.5, 0.5],
                pivot: [0.5, 0.5],
            },
                canvas: None,
                imagen: None,
                texto: None,
                boton: None, toggle: None, slider: None, scrollbar: None, dropdown: None, shadow: None, outline: None, mask: None, scroll_rect: None,
                drag: None,
                layout_group: None,
                layout_element: None,
            content_size_fitter: None,
            aspect_ratio_fitter: None,
grid_layout_group: None,
rect_mask2d: None,
                style_extra: String::new(),
                raycast_target: false,
            },
            NodoDocumento {
                canvas_group: None,
                entidad: 2,
                nombre: "Play".into(),
                padre: Some(0),
                hijos: vec![],
                graphic: TipoGraphic::Ninguno,
                es_canvas: false,
                es_canvas_raiz: false,
                activo: true,
                rect_transform: RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                anchor_min: [0.5, 0.5],
                anchor_max: [0.5, 0.5],
                pivot: [0.5, 0.5],
            },
                canvas: None,
                imagen: None,
                texto: None,
                boton: Some(UIButtonData {
                    interactable,
                    target_graphic_color: [1.0, 1.0, 1.0, 1.0],
                    on_click_action: "StartGame".to_string(),
                    style_extra: String::new(),
                    colors: Default::default(),
                    transition: "None".into(),
                }),
                toggle: None, slider: None, scrollbar: None, dropdown: None, shadow: None, outline: None, mask: None, scroll_rect: None,
                drag: None,
                layout_group: None,
                layout_element: None,
            content_size_fitter: None,
            aspect_ratio_fitter: None,
grid_layout_group: None,
rect_mask2d: None,
                style_extra: String::new(),
                raycast_target: true,
            },
        ];
        let doc = Documento {
            canvas_raiz: 0,
            nodos,
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0,
                    entidad: 1,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps::default(),
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1,
                    entidad: 2,
                    rect: RectColocado { x: 530.0, y: 332.0, ancho: 220.0, alto: 56.0 },
                    estilos: StyleProps::default(),
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        (doc, colocado)
    }

    fn nodo_base(entidad: u64, padre: Option<usize>, hijos: Vec<usize>) -> NodoDocumento {
        NodoDocumento {
            canvas_group: None,
            entidad,
            nombre: format!("nodo-{entidad}"),
            padre,
            hijos,
            graphic: TipoGraphic::Ninguno,
            es_canvas: false,
            es_canvas_raiz: false,
            activo: true,
            rect_transform: RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                anchor_min: [0.5, 0.5],
                anchor_max: [0.5, 0.5],
                pivot: [0.5, 0.5],
            },
            canvas: None,
            imagen: None,
            texto: None,
            boton: None, toggle: None, slider: None, scrollbar: None, dropdown: None, shadow: None, outline: None, mask: None, scroll_rect: None,
            drag: None,
            layout_group: None,
            layout_element: None,
            content_size_fitter: None,
            aspect_ratio_fitter: None,
grid_layout_group: None,
rect_mask2d: None,
            style_extra: String::new(),
            raycast_target: true,
        }
    }

    fn canvas_raiz(hijos: Vec<usize>) -> NodoDocumento {
        let mut n = nodo_base(1, None, hijos);
        n.es_canvas = true;
        n.es_canvas_raiz = true;
        n.raycast_target = false;
        n
    }

    fn nc(nodo: usize, entidad: u64, rect: RectColocado) -> NodoColocado {
        NodoColocado { nodo, entidad, rect, estilos: StyleProps::default(), mapa_texto: MapaTexto::default(), estado: EstadoPseudo::default(), color_boton: None}
    }

    #[test]
    fn hit_test_gana_el_ultimo_y_respeta_bordes() {
        // Dos botones solapados en el mismo rect; el nodo 2 (entidad 3) va después en DFS
        let mut n1 = nodo_base(2, Some(0), vec![]);
        n1.boton = Some(UIButtonData {
            interactable: true,
            target_graphic_color: [1.0; 4],
            on_click_action: "A".to_string(),
            style_extra: String::new(),
            colors: Default::default(),
            transition: "None".into(),
        });
        let mut n2 = nodo_base(3, Some(0), vec![]);
        n2.boton = Some(UIButtonData {
            interactable: true,
            target_graphic_color: [1.0; 4],
            on_click_action: "B".to_string(),
            style_extra: String::new(),
            colors: Default::default(),
            transition: "None".into(),
        });

        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1, 2]), n1, n2],
            avisos: vec![],
        };
        let r = RectColocado { x: 530.0, y: 332.0, ancho: 220.0, alto: 56.0 };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 2, r),
                nc(2, 3, r),
            ],
        };

        // Centro: gana el último en DFS (entidad 3)
        assert_eq!(hit_test(&doc, &colocado, 640.0, 360.0), Some(3));
        // Borde superior-izquierdo: dentro
        assert_eq!(hit_test(&doc, &colocado, 530.0, 332.0), Some(3));
        // Borde derecho: fuera (x = 530 + 220 = 750)
        assert_eq!(hit_test(&doc, &colocado, 750.0, 360.0), None);
        // Borde inferior: fuera (y = 332 + 56 = 388)
        assert_eq!(hit_test(&doc, &colocado, 640.0, 388.0), None);
    }

    #[test]
    fn hit_test_omite_inactivo_no_raycast_y_no_interactuable() {
        // Inactivo
        {
            let (mut doc, colocado) = doc_boton(true);
            doc.nodos[1].activo = false;
            assert_eq!(hit_test(&doc, &colocado, 640.0, 360.0), None);
        }
        // raycast_target false
        {
            let (mut doc, colocado) = doc_boton(true);
            doc.nodos[1].raycast_target = false;
            assert_eq!(hit_test(&doc, &colocado, 640.0, 360.0), None);
        }
        // interactable false
        {
            let (doc, colocado) = doc_boton(false);
            assert_eq!(hit_test(&doc, &colocado, 640.0, 360.0), None);
        }
    }

    #[test]
    fn hit_test_capa_superior_gana_aunque_vaya_antes_en_dfs() {
        // Panel superior (nodo 1, entidad 3) va ANTES en DFS que botón (nodo 2, entidad 2)
        let mut panel = nodo_base(3, Some(0), vec![]);
        panel.boton = None; // sin botón, solo raycast
        let mut boton = nodo_base(2, Some(0), vec![]);
        boton.boton = Some(UIButtonData {
            interactable: true,
            target_graphic_color: [1.0; 4],
            on_click_action: "X".to_string(),
            style_extra: String::new(),
            colors: Default::default(),
            transition: "None".into(),
        });

        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1, 2]), panel, boton.clone()],
            avisos: vec![],
        };
        let r = RectColocado { x: 530.0, y: 332.0, ancho: 220.0, alto: 56.0 };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                NodoColocado {
                    nodo: 1,
                    entidad: 3,
                    rect: r,
                    estilos: StyleProps {
                        override_sorting: Some(true),
                        sort_order: Some(0),
                        ..StyleProps::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                nc(2, 2, r),
            ],
        };

        // El panel superior gana aunque va antes en DFS
        assert_eq!(hit_test(&doc, &colocado, 640.0, 360.0), Some(3));

        // Dos superiores: gana el de mayor sort_order
        let mut panel2 = nodo_base(4, Some(0), vec![]);
        panel2.boton = None;
        let doc2 = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1, 2, 3]), {
                let mut p = nodo_base(3, Some(0), vec![]);
                p.boton = None;
                p
            }, {
                let mut p = nodo_base(4, Some(0), vec![]);
                p.boton = None;
                p
            }, boton.clone()],
            avisos: vec![],
        };
        let colocado2 = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                NodoColocado {
                    nodo: 1, entidad: 3, rect: r,
                    estilos: StyleProps {
                        override_sorting: Some(true),
                        sort_order: Some(0),
                        ..StyleProps::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 4, rect: r,
                    estilos: StyleProps {
                        override_sorting: Some(true),
                        sort_order: Some(5),
                        ..StyleProps::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                nc(3, 2, r),
            ],
        };
        // sort_order 5 (entidad 4) gana sobre sort_order 0 (entidad 3)
        assert_eq!(hit_test(&doc2, &colocado2, 640.0, 360.0), Some(4));
    }

    #[test]
    fn hit_test_respeta_clip_de_mascara_y_esquina_redondeada() {
        // V5c (M2): canvas -> fondo (idx 1, entidad 13, debajo) + mascara
        // (idx 2, entidad 11, [100,100,600,400] radios 60) -> hijo
        // (idx 3, entidad 12, [100,60,700,200], sobresale por arriba y
        // por la derecha). El orden de pintado es el orden del vec:
        // el fondo va ANTES que la mascara para quedar debajo.
        let mut mascara = nodo_base(11, Some(0), vec![3]);
        mascara.rect_mask2d = Some(RectMask2DData {
            padding: [0.0; 4],
            softness: 1.0,
        });
        let hijo = nodo_base(12, Some(2), vec![]);
        let fondo = nodo_base(13, Some(0), vec![]);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1, 2]), fondo.clone(), mascara, hijo],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 13, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                NodoColocado {
                    nodo: 2, entidad: 11,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        border_radius: Some([60.0; 4]),
                        ..StyleProps::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                nc(3, 12, RectColocado { x: 100.0, y: 60.0, ancho: 700.0, alto: 200.0 }),
            ],
        };
        // (a) Dentro del hijo y del clip -> el hijo.
        assert_eq!(hit_test(&doc, &colocado, 300.0, 200.0), Some(12));
        // (b) Dentro del rect del hijo pero fuera del clip (x > 700) ->
        // gana el fondo que hay detras.
        assert_eq!(hit_test(&doc, &colocado, 750.0, 200.0), Some(13));
        // (c) En la esquina cuadrada del rect del hijo pero fuera del
        // arco de la mascara (dist a (160,160) = 74 > 60): el hijo no
        // es clicable; la propia mascara si (su clip no se aplica a si
        // misma).
        assert_eq!(hit_test(&doc, &colocado, 110.0, 105.0), Some(11));
        // (d) El arrastre tampoco empieza fuera del clip.
        let mut hijo_drag = nodo_base(12, Some(2), vec![]);
        hijo_drag.drag = Some(UIDragData {
            draggable: true,
            accepts_drop: false,
            on_begin_drag: "begin".to_string(),
            on_drag_end: "end".to_string(),
            on_drop: String::new(),
        });
        let doc_drag = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1, 2]), fondo, {
                let mut m = nodo_base(11, Some(0), vec![3]);
                m.rect_mask2d = Some(RectMask2DData { padding: [0.0; 4], softness: 1.0 });
                m
            }, hijo_drag],
            avisos: vec![],
        };
        assert!(arrastre_pulsar(&doc_drag, &colocado, 750.0, 200.0).is_none());
        assert!(arrastre_pulsar(&doc_drag, &colocado, 300.0, 200.0).is_some());
    }

    #[test]
    fn arrastre_pulsar_devuelve_sesion_con_agarre_y_follow() {

        let mut draggable_nodo = nodo_base(5, Some(0), vec![]);
        draggable_nodo.drag = Some(UIDragData {
            draggable: true,
            accepts_drop: false,
            on_begin_drag: "begin".to_string(),
            on_drag_end: "end".to_string(),
            on_drop: String::new(),
        });
        // Sin rect_transform → anclado_inicial = [0,0]

        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1]), draggable_nodo],
            avisos: vec![],
        };
        let r = RectColocado { x: 350.0, y: 250.0, ancho: 100.0, alto: 100.0 };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 5, r),
            ],
        };

        let sesion = arrastre_pulsar(&doc, &colocado, 400.0, 300.0).unwrap();
        assert_eq!(sesion.entidad, 5);
        assert_eq!(sesion.accion_inicio, "begin");
        assert_eq!(sesion.accion_inicio, "begin");
        assert_eq!(sesion.accion_fin, "end");
        assert_eq!(sesion.agarre, [50.0, 50.0]);
        // P6 (D16): la Y va invertida (anchored_position crece hacia
        // arriba): arrastrar +100 en Y baja el puntero y SUBE el anclado.
        assert_eq!(sesion.follow(500.0, 400.0), [100.0, -100.0]);
        assert!(arrastre_pulsar(&doc, &colocado, 10.0, 10.0).is_none());
    }

    #[test]
    fn arrastre_soltar_excluye_arrastrado_y_devuelve_destino() {
        let r = RectColocado { x: 350.0, y: 250.0, ancho: 100.0, alto: 100.0 };
        let mut casilla = nodo_base(10, Some(0), vec![]);
        casilla.drag = Some(UIDragData {
            draggable: false,
            accepts_drop: true,
            on_begin_drag: String::new(),
            on_drag_end: String::new(),
            on_drop: "soltar".into(),
        });
        casilla.rect_transform = RectTransformData {
            anchored_position: [10.0, 10.0],
            size_delta: [100.0, 100.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        };
        let mut arrastrado = nodo_base(2, Some(0), vec![]);
        arrastrado.drag = Some(UIDragData {
            draggable: true,
            accepts_drop: false,
            on_begin_drag: "begin".into(),
            on_drag_end: "end".into(),
            on_drop: String::new(),
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![10, 2]), casilla, arrastrado.clone()],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 10, r),
                nc(2, 2, r),
            ],
        };
        let destino = arrastre_soltar(&doc, &colocado, 2, 400.0, 300.0).expect("la casilla");
        assert_eq!(destino.entidad, 10);
        assert_eq!(destino.accion_soltar, "soltar");
        assert_eq!(destino.anclado, [10.0, 10.0]);
        // Sin casilla: solo el arrastrado bajo el punto -> None.
        let doc2 = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![2]), arrastrado],
            avisos: vec![],
        };
        let colocado2 = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 2, r),
            ],
        };
        assert!(arrastre_soltar(&doc2, &colocado2, 2, 400.0, 300.0).is_none());
    }

    #[test]
    fn rastreador_clic_completo_y_cancelaciones() {
        let (doc, colocado) = doc_boton(true);
        let mut r = RastreadorClic::new();
        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(r.soltar(&doc, &colocado, 645.0, 355.0), Some((2, "StartGame".to_string())));
        // Suelta fuera: se cancela.
        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(r.soltar(&doc, &colocado, 20.0, 20.0), None);
        // Pulsación fuera: no hay clic aunque se suelte dentro.
        assert_eq!(r.pulsar(&doc, &colocado, 20.0, 20.0), None);
        assert_eq!(r.soltar(&doc, &colocado, 640.0, 360.0), None);
        // Botón no interactable: ni pulsar ni soltar dan acción.
        let (doc_no, colocado_no) = doc_boton(false);
        assert_eq!(r.pulsar(&doc_no, &colocado_no, 640.0, 360.0), None);
        assert_eq!(r.soltar(&doc_no, &colocado_no, 640.0, 360.0), None);
        // Burbuja: el hit es un hijo texto sin botón con ancestro botón.
        let mut hijo = nodo_base(3, Some(1), vec![]);
        hijo.graphic = TipoGraphic::Texto;
        hijo.raycast_target = true;
        let (mut doc_b, colocado_b) = doc_boton(true);
        doc_b.nodos[1].hijos = vec![2];
        doc_b.nodos.push(hijo);
        let mut colocado_b = colocado_b;
        colocado_b.nodos.push(nc(2, 3, RectColocado { x: 600.0, y: 340.0, ancho: 80.0, alto: 20.0 }));
        assert_eq!(r.pulsar(&doc_b, &colocado_b, 640.0, 350.0), Some(3));
        assert_eq!(r.soltar(&doc_b, &colocado_b, 640.0, 350.0), Some((2, "StartGame".to_string())));
    }

    #[test]
    fn rastreador_clic_toggle_devuelve_toggle_no_boton() {
        // Toggle (paquete 7): el clic completo devuelve Toggle por
        // soltar_control y None por soltar (no es un botón).
        let mut tog = nodo_base(3, Some(0), vec![]);
        tog.graphic = TipoGraphic::Toggle;
        tog.toggle = Some(glass_core::scene::UIToggleData::default());
        tog.raycast_target = true;
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![3]), tog],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 3, RectColocado { x: 100.0, y: 100.0, ancho: 160.0, alto: 20.0 }),
            ],
        };
        let mut r = RastreadorClic::new();
        assert_eq!(r.pulsar(&doc, &colocado, 110.0, 110.0), Some(3));
        assert_eq!(
            r.soltar_control(&doc, &colocado, 112.0, 108.0),
            Some(ClicCompletado::Toggle(3))
        );
        // soltar (solo botones) no ve el Toggle.
        assert_eq!(r.pulsar(&doc, &colocado, 110.0, 110.0), Some(3));
        assert_eq!(r.soltar(&doc, &colocado, 112.0, 108.0), None);
        // Suelta lejos: ni Toggle ni botón.
        assert_eq!(r.pulsar(&doc, &colocado, 110.0, 110.0), Some(3));
        assert_eq!(r.soltar_control(&doc, &colocado, 400.0, 400.0), None);
    }

    #[test]
    fn umbral_clic_corto_dispara_accion() {
        let (doc, colocado) = doc_boton(true);
        let mut r = RastreadorClic::new();

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(
            r.soltar(&doc, &colocado, 640.0, 360.0),
            Some((2, "StartGame".to_string()))
        );

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(
            r.soltar(&doc, &colocado, 645.0, 360.0),
            Some((2, "StartGame".to_string()))
        );
    }

    #[test]
    fn umbral_diez_px_no_dispara_accion() {
        let (doc, colocado) = doc_boton(true);
        let mut r = RastreadorClic::new();

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(r.soltar(&doc, &colocado, 650.0, 360.0), None);

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(r.soltar(&doc, &colocado, 650.0, 361.0), None);
    }

    #[test]
    fn umbral_nueve_px_dispara_accion() {
        let (doc, colocado) = doc_boton(true);
        let mut r = RastreadorClic::new();

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(
            r.soltar(&doc, &colocado, 649.0, 360.0),
            Some((2, "StartGame".to_string()))
        );
    }

    #[test]
    fn umbral_configurable() {
        let (doc, colocado) = doc_boton(true);
        let mut r = RastreadorClic::new();
        r.set_umbral_px(20.0);

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(
            r.soltar(&doc, &colocado, 655.0, 360.0),
            Some((2, "StartGame".to_string()))
        );

        assert_eq!(r.pulsar(&doc, &colocado, 640.0, 360.0), Some(2));
        assert_eq!(r.soltar(&doc, &colocado, 665.0, 360.0), None);
    }

    #[test]
    fn umbral_punto_de_pulsacion_desde_sesion_arrastre() {
        let mut draggable_nodo = nodo_base(5, Some(0), vec![]);
        draggable_nodo.drag = Some(UIDragData {
            draggable: true,
            accepts_drop: false,
            on_begin_drag: "begin".to_string(),
            on_drag_end: "end".to_string(),
            on_drop: String::new(),
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![canvas_raiz(vec![1]), draggable_nodo],
            avisos: vec![],
        };
        let r = RectColocado { x: 350.0, y: 250.0, ancho: 100.0, alto: 100.0 };
        let colocado = DocumentoColocado {
            nodos: vec![
                nc(0, 1, RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 }),
                nc(1, 5, r),
            ],
        };
        let sesion = arrastre_pulsar(&doc, &colocado, 400.0, 300.0).expect("sesion");
        let punto_pulsacion = [
            sesion.origen_inicial[0] + sesion.agarre[0],
            sesion.origen_inicial[1] + sesion.agarre[1],
        ];
        assert_eq!(punto_pulsacion, [400.0, 300.0]);
    }

    #[test]
    fn estado_boton_deshabilitado_gana_a_todo() {
        let e = estado_boton(true, true, false, true);
        assert!(e.disabled);
        assert!(!e.hover && !e.active && !e.selected);
    }

    #[test]
    fn estado_boton_activo_exige_hover() {
        assert!(estado_boton(true, true, true, false).active);
        assert!(!estado_boton(false, true, true, false).active);
        assert!(!estado_boton(false, true, true, false).hover);
    }

    #[test]
    fn estado_boton_seleccionado_solo_sin_hover_ni_pulsado() {
        assert!(estado_boton(false, false, true, true).selected);
        assert!(!estado_boton(true, false, true, true).selected);
        assert!(!estado_boton(false, true, true, true).selected);
    }

    #[test]
    fn color_objetivo_boton_por_estado_y_multiplicador() {
        let b = UIButtonData {
            transition: "ColorTint".into(),
            colors: glass_core::scene::UIColorBlockData {
                color_multiplier: 2.0,
                ..Default::default()
            },
            ..UIButtonData::default()
        };
        assert_eq!(
            color_objetivo_boton(&b, &estado_boton(false, false, true, false)),
            [0.5, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            color_objetivo_boton(&b, &estado_boton(true, false, true, false)),
            [0.7, 1.0, 1.0, 1.0]
        );
        assert_eq!(
            color_objetivo_boton(&b, &estado_boton(true, true, true, false)),
            [0.3, 0.9, 1.0, 1.0]
        );
        assert_eq!(
            color_objetivo_boton(&b, &estado_boton(false, false, false, false)),
            [1.0, 1.0, 1.0, 1.0]
        );
    }

    #[test]
    fn color_objetivo_boton_sin_colortint_es_legado() {
        let b = UIButtonData::default();
        let e = estado_boton(true, false, true, false);
        assert_eq!(color_objetivo_boton(&b, &e), b.target_graphic_color);
    }
}
