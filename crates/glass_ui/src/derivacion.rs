//! Derivación escena → documento(s). Reglas (diseño de la fase,
//! defecto 10 de la revisión cruzada):
//! - Un nodo por cada entidad con `rect_transform` bajo un Canvas.
//! - Un Canvas raíz abre documento; un Canvas anidado es un nodo más
//!   del documento padre (hereda rect y escala; solo aporta frontera
//!   de invalidación y override sorting).
//! - Como máximo un Graphic por nodo: imagen y texto a la vez →
//!   manda la imagen y se anota el aviso (la migración separa el
//!   texto en un hijo sintético antes de derivar).
//! - Inactivos: la entidad o cualquier ancestro UI inactivo marca el
//!   nodo `activo = false`.
//! - El subárbol de un Canvas se recorre por la jerarquía de la
//!   escena (parent/children); las entidades sin rect_transform no
//!   son nodos pero SÍ se atraviesan (sus hijos UI cuelgan del
//!   ancestro UI más cercano).

use std::collections::{HashMap, HashSet};

use glass_core::scene::{
    EntityData, RectTransformData, SceneState, TipoContenido, UIImageData,
    UIInputFieldData, UITextData, resolver_tipo_contenido,
    validar_texto_input,
};

/// Texto visible de un InputField (V4, Q1): el valor si no está vacío;
/// si lo está, el placeholder con el alfa a la mitad. El resto sale del
/// campo (tamaño, color, fuente por defecto, alineación izquierda).
fn texto_de_input(inp: &UIInputFieldData) -> UITextData {
    // El valor se valida con su tipo y su límite (el archivo de escena
    // o un MCP anterior pueden traerlo en crudo); la contraseña se
    // enmascara SOLO en pantalla: el valor guardado sigue siendo el real.
    let valor = validar_texto_input(&inp.text, &inp.content_type, inp.character_limit);
    let (texto, color) = if valor.is_empty() {
        let mut c = inp.color;
        c[3] *= 0.5;
        (inp.placeholder.clone(), c)
    } else if resolver_tipo_contenido(&inp.content_type) == TipoContenido::Contrasena {
        ("•".repeat(valor.chars().count()), inp.color)
    } else {
        (valor, inp.color)
    };
    UITextData {
        text: texto,
        font_size: inp.font_size,
        color,
        font: "default".into(),
        align: "Left".into(),
        style_extra: String::new(),
        bold: false,
        italic: false,
        auto_size: false,
        min_size: 10.0,
        max_size: 0.0,
        raycast_target: true,
    }
}

use crate::documento::{Documento, NodoDocumento, TipoGraphic};

/// Nodo de una entidad que no cuelga de ningún Canvas (p. ej. para
/// `glass_ui_style_get` sobre una entidad suelta): sin padre, activa según
/// la entidad y con su RectTransform (o uno a pantalla completa si no
/// tiene, igual que la raíz de `derivar_documento`). La resolución de
/// estilo no usa padre ni hijos, así que el nodo es fiel para la cascada.
pub fn nodo_suelto(ent: &EntityData) -> NodoDocumento {
    let mut avisos = Vec::new();
    let rect = match &ent.rect_transform {
        Some(r) => r.clone(),
        None => RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [0.0, 0.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [1.0, 1.0],
            pivot: [0.5, 0.5],
        },
    };
    construir_nodo(ent, None, ent.active, rect, false, &mut avisos)
}

pub fn derivar_documentos(scene: &SceneState) -> Vec<Documento> {
    let by_id: HashMap<u64, &EntityData> = scene.entities.iter().map(|e| (e.id, e)).collect();

    // Orden de documentos = orden de las raíces en `scene.entities`.
    scene
        .entities
        .iter()
        .filter(|e| e.canvas.is_some() && !tiene_ancestro_canvas(e, &by_id))
        .map(|raiz| derivar_documento(raiz, &by_id))
        .collect()
}

/// Sube por la cadena `parent` buscando un Canvas. Un ciclo o un padre
/// que no existe en la escena cortan la búsqueda (sin ancestro Canvas).
fn tiene_ancestro_canvas(ent: &EntityData, by_id: &HashMap<u64, &EntityData>) -> bool {
    let mut visitados = HashSet::new();
    visitados.insert(ent.id);
    let mut actual = ent.parent;
    while let Some(id) = actual {
        if !visitados.insert(id) {
            return false;
        }
        let Some(padre) = by_id.get(&id) else {
            return false;
        };
        if padre.canvas.is_some() {
            return true;
        }
        actual = padre.parent;
    }
    false
}

fn derivar_documento(raiz: &EntityData, by_id: &HashMap<u64, &EntityData>) -> Documento {
    let mut nodos: Vec<NodoDocumento> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();
    let mut visitados: HashSet<u64> = HashSet::new();
    visitados.insert(raiz.id);

    // La raíz siempre es nodo; sin RectTransform se sintetiza uno a
    // pantalla completa.
    let rect_raiz = match &raiz.rect_transform {
        Some(rect) => rect.clone(),
        None => {
            avisos.push(format!(
                "Canvas raíz '{}' (id {}) sin RectTransform: se sintetiza uno a pantalla completa",
                raiz.name, raiz.id
            ));
            RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                anchor_min: [0.0, 0.0],
                anchor_max: [1.0, 1.0],
                pivot: [0.5, 0.5],
            }
        }
    };
    let canvas_raiz = nodos.len();
    nodos.push(construir_nodo(raiz, None, raiz.active, rect_raiz, true, &mut avisos));

    // Pila del DFS en pre-orden: (entidad, nodo ancestro UI más
    // cercano, todos los ancestros recorridos activos). Los hijos se
    // apilan invertidos para respetar el orden guardado en `children`.
    let mut pila: Vec<(u64, usize, bool)> = raiz
        .children
        .iter()
        .rev()
        .map(|&h| (h, canvas_raiz, raiz.active))
        .collect();

    while let Some((id, ancestro_ui, ancestros_activos)) = pila.pop() {
        // Ciclos o hijos repetidos: cada entidad se procesa una vez.
        if !visitados.insert(id) {
            continue;
        }
        // Hijo que no existe en la escena: se ignora.
        let Some(ent) = by_id.get(&id).copied() else {
            continue;
        };

        let activo = ancestros_activos && ent.active;
        let mut ancestro_hijos = ancestro_ui;

        if let Some(rect) = &ent.rect_transform {
            let indice = nodos.len();
            nodos.push(construir_nodo(
                ent,
                Some(ancestro_ui),
                activo,
                rect.clone(),
                false,
                &mut avisos,
            ));
            nodos[ancestro_ui].hijos.push(indice);
            ancestro_hijos = indice;
        }
        // Sin rect: se atraviesa y sus hijos cuelgan del ancestro UI.

        pila.extend(
            ent.children
                .iter()
                .rev()
                .map(|&h| (h, ancestro_hijos, activo)),
        );
    }

    Documento {
        canvas_raiz,
        nodos,
        avisos,
    }
}

fn construir_nodo(
    ent: &EntityData,
    padre: Option<usize>,
    activo: bool,
    rect_transform: RectTransformData,
    es_canvas_raiz: bool,
    avisos: &mut Vec<String>,
) -> NodoDocumento {
    // RawImage (paquete 1 de controles): se convierte a UIImageData con
    // el uv_rect de la textura; el pintor recorta la UV por ese rect.
    // Si hay Image Y RawImage, manda Image (misma regla que Imagen+Texto).
    let mut imagen = ent.ui_image.clone();
    if imagen.is_none() {
        if let Some(raw) = &ent.ui_raw_image {
            imagen = Some(UIImageData {
                sprite: raw.texture.clone(),
                color: raw.color,
                preserve_aspect: false,
                image_type: "Simple".to_string(),
                border: [0.0; 4],
                fill_amount: 1.0,
                fill_method: "Horizontal".to_string(),
                fill_origin: 0,
                style_extra: raw.style_extra.clone(),
                uv_rect: raw.uv_rect,
                raycast_target: raw.raycast_target,
            });
        }
    } else if ent.ui_raw_image.is_some() {
        avisos.push(format!(
            "Entidad '{}' (id {}) tiene UIImage y UIRawImage: manda la imagen; la RawImage queda fuera hasta que la migración la separe en un hijo",
            ent.name, ent.id
        ));
    }
    let texto_real = ent.ui_text.clone();
    let boton = ent.ui_button.clone();
    let input = ent.ui_input_field.clone();
    let toggle = ent.ui_toggle.clone();
    let slider = ent.ui_slider.clone();
    let scrollbar = ent.ui_scrollbar.clone();
    let dropdown = ent.ui_dropdown.clone();
    let shadow = ent.ui_shadow;
    let outline = ent.ui_outline;
    let mask = ent.ui_mask;
    let scroll_rect = ent.ui_scroll_rect.clone();

    // InputField (V4, Q1): el texto que se ve se sintetiza del campo —
    // el valor si no está vacío, el placeholder atenuado si lo está — y
    // el fondo lo pone la imagen del nodo. Sin ui_text en la entidad.
    let texto = if let Some(ref inp) = input {
        Some(texto_de_input(inp))
    } else {
        texto_real.clone()
    };

    let graphic = if toggle.is_some() {
        TipoGraphic::Toggle
    } else if slider.is_some() {
        TipoGraphic::Slider
    } else if scrollbar.is_some() {
        TipoGraphic::Scrollbar
    } else if dropdown.is_some() {
        TipoGraphic::Dropdown
    } else if input.is_some() {
        TipoGraphic::InputField
    } else if imagen.is_some() {
        if texto_real.is_some() && toggle.is_none() && dropdown.is_none() {
            avisos.push(format!(
                "Entidad '{}' (id {}) tiene UIImage y UIText: manda la imagen; el texto queda fuera hasta que la migración lo separe en un hijo",
                ent.name, ent.id
            ));
        }
        TipoGraphic::Imagen
    } else if texto.is_some() {
        TipoGraphic::Texto
    } else {
        TipoGraphic::Ninguno
    };

    let style_extra = if let Some(i) = &imagen {
        i.style_extra.clone()
    } else if let Some(t) = &texto {
        t.style_extra.clone()
    } else if let Some(b) = &boton {
        b.style_extra.clone()
    } else {
        String::new()
    };
    // D-V4-1 (Button finos): si el Graphic ganador no trae CSS, el
    // style_extra del Botón sí llega a la cascada. Sin esto, un
    // Botón+Texto con el CSS vacío en el Texto dejaba muerto el
    // `:hover`/`:active` del Botón (el caso más común: cada Casilla).
    let style_extra = if style_extra.is_empty() {
        boton.as_ref().map_or_default(|b| b.style_extra.clone())
    } else {
        style_extra
    };

    // Un botón sin Graphic sigue recibiendo eventos.
    let raycast_target = if let Some(i) = &imagen {
        i.raycast_target
    } else if let Some(t) = &texto {
        t.raycast_target
    } else {
        boton.is_some()
            || toggle.is_some()
            || slider.is_some()
            || scrollbar.is_some()
            || dropdown.is_some()
    };

    NodoDocumento {
        entidad: ent.id,
        nombre: ent.name.clone(),
        padre,
        hijos: Vec::new(),
        graphic,
        es_canvas: ent.canvas.is_some(),
        es_canvas_raiz,
        activo,
        rect_transform,
        canvas: ent.canvas.clone(),
        canvas_group: ent.canvas_group,
        imagen,
        texto,
        boton,
        toggle,
        slider,
        scrollbar,
        dropdown,
        shadow,
        outline,
        mask,
        scroll_rect,
        drag: ent.ui_drag.clone(),
        layout_group: ent.layout_group.clone(),
        layout_element: ent.layout_element.clone(),
        content_size_fitter: ent.content_size_fitter.clone(),
        aspect_ratio_fitter: ent.aspect_ratio_fitter.clone(),
        grid_layout_group: ent.grid_layout_group.clone(),
        rect_mask2d: ent.rect_mask2d.clone(),
        style_extra,
        raycast_target,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::scene::{
        parsear_escena, CanvasData, UIButtonData, UIDropdownData, UIInputFieldData, UIImageData,
        UIMaskData, UIOutlineData, UIRawImageData, UIScrollRectData, UIShadowData, UIScrollbarData,
        UISliderData, UITextData, UIToggleData,
    };

    fn entidad(id: u64, nombre: &str) -> EntityData {
        let mut e = EntityData::new(id, nombre.to_string(), Vec::new());
        e.active = true;
        e
    }

    fn rect() -> RectTransformData {
        RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [100.0, 100.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        }
    }

    fn canvas() -> CanvasData {
        CanvasData {
            render_mode: "ScreenSpaceOverlay".to_string(),
            reference_resolution: [1920.0, 1080.0],
            match_width_or_height: 0.5,
            ..Default::default()
        }
    }

    // Se asume `Default` en los datos de Graphic (campos con serde default).
    fn imagen(style: &str) -> UIImageData {
        UIImageData {
            style_extra: style.to_string(),
            raycast_target: true,
            ..Default::default()
        }
    }

    fn texto(style: &str) -> UITextData {
        UITextData {
            style_extra: style.to_string(),
            raycast_target: false,
            ..Default::default()
        }
    }

    fn canvas_raiz(id: u64) -> EntityData {
        let mut e = entidad(id, "Canvas");
        e.canvas = Some(canvas());
        e.rect_transform = Some(rect());
        e
    }

    fn enlazar(ents: &mut [EntityData], padre: u64, hijo: u64) {
        for e in ents.iter_mut() {
            if e.id == padre {
                e.children.push(hijo);
            }
            if e.id == hijo {
                e.parent = Some(padre);
            }
        }
    }

    fn escena(ents: Vec<EntityData>) -> SceneState {
        let mut s = SceneState::default();
        s.replace_entities(ents);
        s
    }

    fn nodo_de(doc: &Documento, id: u64) -> &NodoDocumento {
        doc.nodos
            .iter()
            .find(|n| n.entidad == id)
            .expect("nodo de la entidad")
    }

    fn comprobar_consistencia(doc: &Documento) {
        for (i, n) in doc.nodos.iter().enumerate() {
            for &h in &n.hijos {
                assert_eq!(doc.nodos[h].padre, Some(i));
            }
            if let Some(p) = n.padre {
                assert!(doc.nodos[p].hijos.contains(&i));
            }
        }
    }

    #[test]
    fn sin_canvas_no_hay_documentos() {
        let mut a = entidad(1, "A");
        a.rect_transform = Some(rect());
        let mut ents = vec![a, entidad(2, "B")];
        enlazar(&mut ents, 1, 2);
        assert!(derivar_documentos(&escena(ents)).is_empty());
    }

    #[test]
    fn input_field_vacio_muestra_placeholder_atenuado() {
        let mut campo = entidad(2, "Campo");
        campo.rect_transform = Some(rect());
        campo.ui_image = Some(imagen(""));
        campo.ui_input_field = Some(UIInputFieldData {
            text: String::new(),
            placeholder: "Escribe...".into(),
            font_size: 20.0,
            color: [1.0, 1.0, 1.0, 1.0],
            content_type: "Standard".into(),
            character_limit: 0,
        });
        let mut ents = vec![canvas_raiz(1), campo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::InputField);
        let txt = n.texto.as_ref().expect("texto sintetizado");
        assert_eq!(txt.text, "Escribe...");
        assert_eq!(txt.font_size, 20.0);
        assert_eq!(txt.color[3], 0.5);
    }

    #[test]
    fn input_field_con_valor_muestra_el_valor() {
        let mut campo = entidad(2, "Campo");
        campo.rect_transform = Some(rect());
        campo.ui_image = Some(imagen(""));
        campo.ui_input_field = Some(UIInputFieldData {
            text: "hola".into(),
            placeholder: "Escribe...".into(),
            font_size: 20.0,
            color: [1.0, 1.0, 1.0, 1.0],
            content_type: "Standard".into(),
            character_limit: 0,
        });
        let mut ents = vec![canvas_raiz(1), campo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::InputField);
        let txt = n.texto.as_ref().expect("texto sintetizado");
        assert_eq!(txt.text, "hola");
        assert_eq!(txt.color[3], 1.0);
    }

    #[test]
    fn input_field_password_enmascara_el_valor() {
        let mut campo = entidad(2, "Campo");
        campo.rect_transform = Some(rect());
        campo.ui_image = Some(imagen(""));
        campo.ui_input_field = Some(UIInputFieldData {
            text: "secreto".into(),
            placeholder: "Escribe...".into(),
            font_size: 20.0,
            color: [1.0, 1.0, 1.0, 1.0],
            content_type: "Password".into(),
            character_limit: 0,
        });
        let mut ents = vec![canvas_raiz(1), campo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        let txt = n.texto.as_ref().expect("texto sintetizado");
        assert_eq!(txt.text, "•••••••");
        assert_eq!(txt.color[3], 1.0);
    }

    #[test]
    fn input_field_entero_filtra_y_trunca_en_pantalla() {
        let mut campo = entidad(2, "Campo");
        campo.rect_transform = Some(rect());
        campo.ui_image = Some(imagen(""));
        campo.ui_input_field = Some(UIInputFieldData {
            text: "12a34".into(),
            placeholder: "Escribe...".into(),
            font_size: 20.0,
            color: [1.0, 1.0, 1.0, 1.0],
            content_type: "IntegerNumber".into(),
            character_limit: 3,
        });
        let mut ents = vec![canvas_raiz(1), campo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        let txt = n.texto.as_ref().expect("texto sintetizado");
        assert_eq!(txt.text, "123");
    }

    #[test]
    fn toggle_gana_como_graphic_y_conserva_texto_sin_aviso() {
        // Toggle (paquete 7): el nodo lleva imagen de fondo Y etiqueta
        // por diseño (como InputField): no se emite la advertencia
        // «UIImage y UIText» y el texto se conserva.
        let mut hijo = entidad(2, "Opción");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen(""));
        hijo.ui_text = Some(texto(""));
        hijo.ui_toggle = Some(UIToggleData {
            is_on: true,
            graphic: String::new(),
            group: None,
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let doc = &docs[0];
        let n = nodo_de(doc, 2);
        assert_eq!(n.graphic, TipoGraphic::Toggle);
        assert!(n.toggle.as_ref().is_some_and(|t| t.is_on));
        assert!(n.texto.is_some());
        assert!(doc.avisos.is_empty());
        assert!(n.raycast_target);
    }

    #[test]
    fn toggle_sin_graphic_sigue_con_raycast() {
        let mut hijo = entidad(2, "Solo");
        hijo.rect_transform = Some(rect());
        hijo.ui_toggle = Some(UIToggleData::default());
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Toggle);
        assert!(n.raycast_target);
    }

    #[test]
    fn slider_gana_como_graphic_y_tiene_raycast() {
        let mut hijo = entidad(2, "Volumen");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen(""));
        hijo.ui_slider = Some(UISliderData {
            value: 0.5,
            ..UISliderData::default()
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Slider);
        assert!(n.slider.as_ref().is_some_and(|s| s.value == 0.5));
        assert!(n.raycast_target);
    }

    #[test]
    fn slider_sin_imagen_sigue_con_raycast() {
        let mut hijo = entidad(2, "Solo");
        hijo.rect_transform = Some(rect());
        hijo.ui_slider = Some(UISliderData::default());
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Slider);
        assert!(n.raycast_target);
    }

    #[test]
    fn scrollbar_gana_como_graphic_y_tiene_raycast() {
        let mut hijo = entidad(2, "Barra");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen(""));
        hijo.ui_scrollbar = Some(UIScrollbarData {
            value: 0.25,
            size: 0.25,
            ..UIScrollbarData::default()
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Scrollbar);
        assert!(n.scrollbar.as_ref().is_some_and(|s| s.value == 0.25));
        assert!(n.raycast_target);
    }

    #[test]
    fn scrollbar_sin_imagen_sigue_con_raycast() {
        let mut hijo = entidad(2, "Solo");
        hijo.rect_transform = Some(rect());
        hijo.ui_scrollbar = Some(UIScrollbarData::default());
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Scrollbar);
        assert!(n.raycast_target);
    }

    #[test]
    fn dropdown_gana_como_graphic_y_tiene_raycast() {
        let mut hijo = entidad(2, "Lista");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen(""));
        hijo.ui_text = Some(texto("Elegir"));
        hijo.ui_dropdown = Some(UIDropdownData {
            options: vec!["Rojo".into(), "Verde".into()],
            value: 1,
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Dropdown);
        assert!(n
            .dropdown
            .as_ref()
            .is_some_and(|d| d.options.len() == 2 && d.value == 1));
        assert!(n.raycast_target);
        // Sin aviso Imagen+Texto: el Dropdown los consume en un nodo.
        assert!(docs[0].avisos.is_empty());
    }

    #[test]
    fn dropdown_sin_imagen_sigue_con_raycast() {
        let mut hijo = entidad(2, "Solo");
        hijo.rect_transform = Some(rect());
        hijo.ui_dropdown = Some(UIDropdownData::default());
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Dropdown);
        assert!(n.raycast_target);
    }

    #[test]
    fn shadow_y_outline_viajan_al_nodo() {
        let mut hijo = entidad(2, "Texto");
        hijo.rect_transform = Some(rect());
        hijo.ui_text = Some(texto("Hola"));
        hijo.ui_shadow = Some(UIShadowData {
            effect_color: [1.0, 0.0, 0.0, 1.0],
            effect_distance: [12.0, -12.0],
        });
        hijo.ui_outline = Some(UIOutlineData {
            effect_color: [0.0, 0.0, 1.0, 1.0],
            effect_distance: [4.0, -4.0],
            use_graphic_alpha: false,
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.graphic, TipoGraphic::Texto);
        assert!(n.shadow.is_some_and(|s| s.effect_color == [1.0, 0.0, 0.0, 1.0]
            && s.effect_distance == [12.0, -12.0]));
        assert!(n.outline.is_some_and(|o| o.effect_color == [0.0, 0.0, 1.0, 1.0]
            && o.effect_distance == [4.0, -4.0]
            && !o.use_graphic_alpha));
    }

    #[test]
    fn mask_viaja_al_nodo() {
        let mut hijo = entidad(2, "Mascara");
        hijo.rect_transform = Some(rect());
        hijo.ui_mask = Some(UIMaskData {
            show_mask_graphic: false,
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert!(n.mask.is_some_and(|m| !m.show_mask_graphic));
    }

    #[test]
    fn scroll_rect_viaja_al_nodo() {
        let mut hijo = entidad(2, "Vista");
        hijo.rect_transform = Some(rect());
        hijo.ui_scroll_rect = Some(UIScrollRectData {
            vertical: false,
            ..Default::default()
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert!(n.scroll_rect.as_ref().is_some_and(|s| !s.vertical));
    }

    #[test]
    fn jerarquia_con_intermedio_sin_rect() {
        let mut nieto = entidad(3, "Nieto");
        nieto.rect_transform = Some(rect());
        nieto.ui_image = Some(imagen(""));
        let mut ents = vec![canvas_raiz(1), entidad(2, "Intermedio"), nieto];
        enlazar(&mut ents, 1, 2);
        enlazar(&mut ents, 2, 3);

        let docs = derivar_documentos(&escena(ents));
        assert_eq!(docs.len(), 1);
        let doc = &docs[0];
        assert_eq!(doc.nodos.len(), 2);
        let n = nodo_de(doc, 3);
        assert_eq!(n.padre, Some(0));
        assert_eq!(n.graphic, TipoGraphic::Imagen);
        assert!(doc.nodos[0].hijos.contains(&1));
        comprobar_consistencia(doc);
    }

    #[test]
    fn boton_texto_con_css_vacio_hereda_hover_del_boton() {
        let mut hijo = entidad(2, "BotonTexto");
        hijo.rect_transform = Some(rect());
        hijo.ui_text = Some(texto(""));
        hijo.ui_button = Some(UIButtonData {
            style_extra: ":hover{ background-color: #00ff00; }".to_string(),
            ..Default::default()
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.style_extra, ":hover{ background-color: #00ff00; }");
    }

    #[test]
    fn boton_texto_con_css_en_texto_manda_texto() {
        let mut hijo = entidad(2, "BotonTexto");
        hijo.rect_transform = Some(rect());
        hijo.ui_text = Some(texto("color: blue;"));
        hijo.ui_button = Some(UIButtonData {
            style_extra: ":hover{ background-color: #00ff00; }".to_string(),
            ..Default::default()
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let n = nodo_de(&docs[0], 2);
        assert_eq!(n.style_extra, "color: blue;");
    }

    #[test]
    fn imagen_y_texto_avisa_y_manda_imagen() {
        let mut hijo = entidad(2, "Ambos");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen("color: red;"));
        hijo.ui_text = Some(texto("color: blue;"));
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let doc = &docs[0];
        let n = nodo_de(doc, 2);
        assert_eq!(n.graphic, TipoGraphic::Imagen);
        assert_eq!(n.style_extra, "color: red;");
        assert!(!doc.avisos.is_empty());
    }

    #[test]
    fn raw_image_deriva_como_imagen_con_su_uv_rect() {
        // RawImage (paquete 1 de controles): se convierte a imagen con
        // la textura, el tinte y el uvRect; el Graphic es Imagen.
        let mut hijo = entidad(2, "Cruda");
        hijo.rect_transform = Some(rect());
        hijo.ui_raw_image = Some(UIRawImageData {
            texture: "textures/test_icon.png".into(),
            uv_rect: [0.0, 0.0, 0.5, 0.5],
            color: [1.0, 0.0, 1.0, 1.0],
            style_extra: String::new(),
            raycast_target: true,
        });
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let doc = &docs[0];
        let n = nodo_de(doc, 2);
        assert_eq!(n.graphic, TipoGraphic::Imagen);
        let img = n.imagen.as_ref().expect("imagen convertida");
        assert_eq!(img.sprite, "textures/test_icon.png");
        assert_eq!(img.uv_rect, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(img.color, [1.0, 0.0, 1.0, 1.0]);
        assert!(!img.preserve_aspect);
        assert!(doc.avisos.is_empty());
    }

    #[test]
    fn imagen_y_raw_image_avisa_y_manda_imagen() {
        let mut hijo = entidad(2, "Ambas");
        hijo.rect_transform = Some(rect());
        hijo.ui_image = Some(imagen(""));
        hijo.ui_raw_image = Some(UIRawImageData::default());
        let mut ents = vec![canvas_raiz(1), hijo];
        enlazar(&mut ents, 1, 2);

        let docs = derivar_documentos(&escena(ents));
        let doc = &docs[0];
        let n = nodo_de(doc, 2);
        assert_eq!(n.graphic, TipoGraphic::Imagen);
        assert!(!doc.avisos.is_empty());
    }

    #[test]
    fn inactivo_se_propaga() {
        let mut intermedio = entidad(2, "Intermedio");
        intermedio.active = false;
        let mut hoja = entidad(3, "Hoja");
        hoja.rect_transform = Some(rect());
        let mut ents = vec![canvas_raiz(1), intermedio, hoja];
        enlazar(&mut ents, 1, 2);
        enlazar(&mut ents, 2, 3);

        let docs = derivar_documentos(&escena(ents));
        let doc = &docs[0];
        assert!(doc.nodos[doc.canvas_raiz].activo);
        assert!(!nodo_de(doc, 3).activo);
    }

    #[test]
    fn canvas_anidado_mismo_documento() {
        let mut anidado = canvas_raiz(2);
        anidado.name = "Anidado".to_string();
        let mut hoja = entidad(3, "Hoja");
        hoja.rect_transform = Some(rect());
        let mut ents = vec![canvas_raiz(1), anidado, hoja];
        enlazar(&mut ents, 1, 2);
        enlazar(&mut ents, 2, 3);

        let docs = derivar_documentos(&escena(ents));
        assert_eq!(docs.len(), 1);
        let doc = &docs[0];
        let n = nodo_de(doc, 2);
        assert!(n.es_canvas && !n.es_canvas_raiz);
        let h = nodo_de(doc, 3);
        assert_eq!(h.padre.map(|p| doc.nodos[p].entidad), Some(2));
        comprobar_consistencia(doc);
    }

    #[test]
    fn dos_raices_dos_documentos() {
        let ents = vec![canvas_raiz(1), canvas_raiz(2)];
        let docs = derivar_documentos(&escena(ents));
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].nodos[docs[0].canvas_raiz].entidad, 1);
        assert_eq!(docs[1].nodos[docs[1].canvas_raiz].entidad, 2);
    }

    #[test]
    fn escena_real_canvas_ui_test() {
        let json = include_str!("../../../assets/scenes/CanvasUiTest.scene.json");
        let (_version, entidades) = parsear_escena(json).expect("CanvasUiTest.scene.json parsea");
        let scene = escena(entidades);

        let docs = derivar_documentos(&scene);
        assert_eq!(docs.len(), 1);
        let doc = &docs[0];
        assert!(doc.nodos[doc.canvas_raiz].es_canvas_raiz);

        let mut ids = HashSet::new();
        for n in &doc.nodos {
            assert!(ids.insert(n.entidad), "entidad {} repetida", n.entidad);
        }
        comprobar_consistencia(doc);
    }
}
