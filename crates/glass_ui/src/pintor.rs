use crate::api::{DocumentoColocado, NodoColocado, RectColocado};
use crate::documento::{alfa_grupo, Documento, NodoDocumento, TipoGraphic};
use crate::estilos::StyleProps;
use glass_core::scene::{
    canvas_scale_factor, desplazamiento_sombra, desplazamientos_contorno,
    direccion_slider_es_horizontal, normalizar_slider, rect_asa_scrollbar,
    resolver_direccion_slider, resolver_metodo_relleno, resolver_tipo_imagen,
    DireccionSlider, MetodoRelleno, TipoImagen, UIImageData,
};

/// Tipo de primitiva de pintado.
#[derive(Debug, Clone, PartialEq)]
pub enum ModoPintado {
    Color,
    Degradado,
    Imagen,
    Texto,
    Sombra,
    Borde,
}

/// Degradado de un segmento: (ángulo, t0, t1, c0, c1).
pub type Degradado = (f32, f32, f32, [f32; 4], [f32; 4]);

/// Clip heredado de un nodo: (rect, radios de esquina, softness).
/// `None` = sin recorte.
type ClipHeredado = Option<([f32; 4], [f32; 4], f32)>;

/// Máscara alfa que recorta a un segmento (Controles UI 12, deuda M4):
/// el rect colocado del ancestro Mask más cercano + el sprite cuya alfa
/// es la forma + su rect UV dentro de la textura. El shader muestrea el
/// alfa del sprite en el rect de la máscara (coords locales al nodo).
#[derive(Debug, Clone, PartialEq)]
pub struct MascaraSegmento {
    /// Rect de la máscara en coords colocadas (pantalla/canvas).
    pub rect: [f32; 4],
    /// Nombre del sprite de la máscara en el atlas de imágenes.
    pub sprite: String,
    /// Rect UV [x, y, w, h] del sprite dentro de su textura.
    pub uv_rect: [f32; 4],
}

/// Primitiva de pintado lista para rasterizar (solo CPU).
#[derive(Debug, Clone)]
pub struct Segmento {
    pub entidad: u64,
    pub modo: ModoPintado,
    /// Rect redondeado a píxel físico.
    pub rect: RectColocado,
    /// Color RGBA con alfa premultiplicado.
    pub color: [f32; 4],
    /// (ángulo, t0, t1, c0, c1) — solo para Degradado.
    pub degradado: Option<Degradado>,
    /// Border radius (4 esquinas), 0 si no hay.
    pub radios: [f32; 4],
    /// (rect de clip [x,y,w,h], softness en px); None = sin recorte.
    pub clip: Option<([f32; 4], f32)>,
    /// Radios de esquina del rect de clip (M3, V5c): los del ancestro
    /// que recorta; [0;4] si el clip es rectangular o no hay clip.
    /// Viajan aparte del rect porque el clip es LOCAL al nodo y los
    /// radios son invariantes a traslación (px de pantalla).
    pub clip_radios: [f32; 4],
    /// Máscara alfa (Controles UI 12): el ancestro Mask más cercano
    /// con sprite resoluble. None = sin máscara alfa (el ancestro
    /// sin sprite recorta por rect, que ya lleva el clip).
    pub mascara: Option<MascaraSegmento>,
    /// (texto, font_size, align, font, letter_spacing, bold, italic) —
    /// solo para Texto (bold/italic: Text finos, sintéticos).
    pub texto: Option<(String, f32, String, String, f32, bool, bool)>,
    /// Ruta del sprite — solo para Imagen.
    pub sprite: Option<String>,
    /// Rect UV normalizado [x, y, w, h] dentro de la textura (RawImage);
    /// [0,0,1,1] = textura entera. Solo para Imagen.
    pub uv_rect: [f32; 4],
    /// Pertenece a capa superior (override_sorting).
    pub capa_superior: bool,
    /// Posición final en la lista de pintado (0 = primero).
    pub orden: usize,
    /// Desenfoque en px (Sombra: blur; Borde: ancho del borde).
    pub desenfoque: f32,
}

/// Trait para consultar el tamaño original de un sprite.
pub trait MedidaImagen {
    fn tamano(&self, sprite: &str) -> Option<(f32, f32)>;
}

/// Implementación nula: siempre devuelve None.
pub struct MedidaImagenNula;
impl MedidaImagen for MedidaImagenNula {
    fn tamano(&self, _sprite: &str) -> Option<(f32, f32)> {
        None
    }
}

/// Redondea un rect a píxeles físicos; ancho/alto negativos → 0.
fn redondear_rect(r: &RectColocado) -> RectColocado {
    let ancho = r.ancho.round();
    let alto = r.alto.round();
    RectColocado {
        x: r.x.round(),
        y: r.y.round(),
        ancho: if ancho < 0.0 { 0.0 } else { ancho },
        alto: if alto < 0.0 { 0.0 } else { alto },
    }
}

/// Premultiplica un color RGBA por una opacidad adicional.
fn premultiplicar(color: [f32; 4], opacity: f32) -> [f32; 4] {
    let a = color[3] * opacity;
    [color[0] * a, color[1] * a, color[2] * a, a]
}

/// Intersección de dos rects dados como [x, y, w, h]. Devuelve None si es vacía.
fn intersectar_rects(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 0.0 || h <= 0.0 {
        None
    } else {
        Some([x0, y0, w, h])
    }
}

/// Determina si un nodo es de capa superior.
fn es_capa_superior(estilos: &StyleProps) -> bool {
    estilos.override_sorting == Some(true)
}

/// Pinta un documento colocado y devuelve la lista de segmentos ordenada.
/// Divide el rect de una imagen en piezas (rect, UV) según su tipo
/// (Image finos, paquete 4). La UV de salida ya viene compuesta con
/// `img.uv_rect` (`v = 0` es la parte SUPERIOR de la textura, como en
/// RawImage). El pintor emite un Segmento por pieza; sin shader nuevo.
/// Función pura.
pub fn dividir_imagen(
    rect: RectColocado,
    tamano_textura: Option<(f32, f32)>,
    img: &UIImageData,
    escala: f32,
) -> Vec<(RectColocado, [f32; 4])> {
    let base = img.uv_rect;
    // Compone una UV en espacio de textura (0..1) con el uv_rect base.
    let componer = |u: [f32; 4]| -> [f32; 4] {
        [
            base[0] + u[0] * base[2],
            base[1] + u[1] * base[3],
            u[2] * base[2],
            u[3] * base[3],
        ]
    };
    let simple = || vec![(rect, componer([0.0, 0.0, 1.0, 1.0]))];
    if rect.ancho <= 0.0 || rect.alto <= 0.0 {
        return Vec::new();
    }
    match resolver_tipo_imagen(&img.image_type) {
        TipoImagen::Simple => simple(),
        TipoImagen::Filled => {
            let amount = img.fill_amount.clamp(0.0, 1.0);
            if amount <= 0.0 {
                return Vec::new();
            }
            if amount >= 1.0 {
                return simple();
            }
            match resolver_metodo_relleno(&img.fill_method) {
                MetodoRelleno::Horizontal => {
                    if img.fill_origin == 1 {
                        // Derecha: visible = derecha.
                        vec![(
                            RectColocado {
                                x: rect.x + rect.ancho * (1.0 - amount),
                                y: rect.y,
                                ancho: rect.ancho * amount,
                                alto: rect.alto,
                            },
                            componer([1.0 - amount, 0.0, amount, 1.0]),
                        )]
                    } else {
                        vec![(
                            RectColocado {
                                x: rect.x,
                                y: rect.y,
                                ancho: rect.ancho * amount,
                                alto: rect.alto,
                            },
                            componer([0.0, 0.0, amount, 1.0]),
                        )]
                    }
                }
                MetodoRelleno::Vertical => {
                    if img.fill_origin == 0 {
                        // Abajo: visible = mitad inferior (v = 0 arriba).
                        vec![(
                            RectColocado {
                                x: rect.x,
                                y: rect.y + rect.alto * (1.0 - amount),
                                ancho: rect.ancho,
                                alto: rect.alto * amount,
                            },
                            componer([0.0, 1.0 - amount, 1.0, amount]),
                        )]
                    } else {
                        // Arriba: visible = mitad superior.
                        vec![(
                            RectColocado {
                                x: rect.x,
                                y: rect.y,
                                ancho: rect.ancho,
                                alto: rect.alto * amount,
                            },
                            componer([0.0, 0.0, 1.0, amount]),
                        )]
                    }
                }
            }
        }
        TipoImagen::Sliced => {
            let Some((sw, sh)) = tamano_textura else {
                return simple();
            };
            if sw <= 0.0 || sh <= 0.0 {
                return simple();
            }
            // Borde en px, orden Unity (izq, inf, der, sup). Negativos a 0;
            // si izq+der supera el ancho (o inf+sup el alto), ambas se
            // reescalan en proporción para que la UV no se invierta.
            let mut b = img.border;
            b[0] = b[0].max(0.0);
            b[1] = b[1].max(0.0);
            b[2] = b[2].max(0.0);
            b[3] = b[3].max(0.0);
            if b[0] + b[2] > sw {
                let k = sw / (b[0] + b[2]);
                b[0] *= k;
                b[2] *= k;
            }
            if b[1] + b[3] > sh {
                let k = sh / (b[1] + b[3]);
                b[1] *= k;
                b[3] *= k;
            }
            // Las esquinas NO escalan con el rect (como en Unity: el borde se
            // mide en px de textura, 1 ref/px — la misma convención que Tiled
            // y que preserve_aspect). Si el rect es menor que las dos esquinas,
            // se reescalan en proporción (GetAdjustedBorders).
            // El rect llega ya escalado por el canvas (colocar_documento
            // aplica `s`); el borde viene en px de textura sin escalar, así
            // que se multiplica por `escala` para comparar en el mismo
            // espacio. Sin esto, con s < 1 el reescalado se disparaba
            // siempre y la esquina acababa siendo la mitad del rect.
            let mut cl = b[0] * escala;
            let mut cr = b[2] * escala;
            let mut ct = b[3] * escala;
            let mut cb = b[1] * escala;
            if cl + cr > rect.ancho && cl + cr > 0.0 {
                let k = rect.ancho / (cl + cr);
                cl *= k;
                cr *= k;
            }
            if ct + cb > rect.alto && ct + cb > 0.0 {
                let k = rect.alto / (ct + cb);
                ct *= k;
                cb *= k;
            }
            let u = [0.0, b[0] / sw, 1.0 - b[2] / sw, 1.0];
            let v = [0.0, b[3] / sh, 1.0 - b[1] / sh, 1.0];
            let xs = [
                rect.x,
                rect.x + cl,
                rect.x + rect.ancho - cr,
                rect.x + rect.ancho,
            ];
            let ys = [
                rect.y,
                rect.y + ct,
                rect.y + rect.alto - cb,
                rect.y + rect.alto,
            ];
            let mut piezas = Vec::new();
            for j in 0..3 {
                for i in 0..3 {
                    let w = xs[i + 1] - xs[i];
                    let h = ys[j + 1] - ys[j];
                    if w > 0.0 && h > 0.0 {
                        piezas.push((
                            RectColocado {
                                x: xs[i],
                                y: ys[j],
                                ancho: w,
                                alto: h,
                            },
                            componer([u[i], v[j], u[i + 1] - u[i], v[j + 1] - v[j]]),
                        ));
                    }
                }
            }
            piezas
        }
        TipoImagen::Tiled => {
            let Some((sw, sh)) = tamano_textura else {
                return simple();
            };
            if sw <= 0.0 || sh <= 0.0 {
                return simple();
            }
            // Baldosa = textura entera a 1 ref/px (en el espacio escalado
            // del rect: sw * escala); las de borde se recortan en rect y UV.
            let tw = sw * escala;
            let th = sh * escala;
            let nx = (rect.ancho / tw).ceil().max(1.0) as i32;
            let ny = (rect.alto / th).ceil().max(1.0) as i32;
            let mut piezas = Vec::new();
            for j in 0..ny {
                for i in 0..nx {
                    let x0 = rect.x + i as f32 * tw;
                    let y0 = rect.y + j as f32 * th;
                    let w = (rect.x + rect.ancho - x0).min(tw);
                    let h = (rect.y + rect.alto - y0).min(th);
                    if w > 0.0 && h > 0.0 {
                        piezas.push((
                            RectColocado {
                                x: x0,
                                y: y0,
                                ancho: w,
                                alto: h,
                            },
                            componer([0.0, 0.0, w / tw, h / th]),
                        ));
                    }
                }
            }
            piezas
        }
    }
}

pub fn pintar_documento(
    doc: &Documento,
    colocado: &DocumentoColocado,
    imagenes: &dyn MedidaImagen,
) -> Vec<Segmento> {
    // Validación: las longitudes deben coincidir.
    if doc.nodos.len() != colocado.nodos.len() {
        return Vec::new();
    }

    let nodos_doc = &doc.nodos;
    let nodos_col = &colocado.nodos;

    // Pre-calcular clips heredados por overflow:hidden y RectMask2D.
    // Para cada nodo colocado (en orden DFS), almacenamos el clip activo
    // (rect + radios de esquina del ancestro que recorta, M3 + softness
    // de la máscara más interna, M5). La escala del canvas se calcula
    // una vez: el padding de la máscara se autoriza en px de canvas.
    let escala = escala_del_canvas(doc, colocado);
    let mut clips: Vec<ClipHeredado> = vec![None; nodos_col.len()];

    for (i, nc) in nodos_col.iter().enumerate() {
        let idx = nc.nodo;
        let nd = &nodos_doc[idx];

        // Si este nodo es de capa superior, no hereda clip.
        if es_capa_superior(&nc.estilos) {
            clips[i] = None;
        } else {
            // Buscar el clip del padre (por la cadena de ancestros en el documento).
            if nd.padre.is_some() {
                clips[i] = calcular_clip_para_nodo(idx, nodos_doc, nodos_col, escala, imagenes);
            }
        }

        // Si este nodo tiene overflow hidden y NO es capa superior,
        // actualizar el clip para sus hijos (lo haremos cuando los hijos busquen).
        // No hace falta almacenar aquí, se calcula al buscar ancestro.
    }

    // Recolectar segmentos separados en normales y de capa superior.
    let mut normales: Vec<Segmento> = Vec::new();
    let mut superiores: Vec<(i32, usize, Vec<Segmento>)> = Vec::new(); // (sort_order, pos_dfs, segs)

    for (pos_dfs, nc) in nodos_col.iter().enumerate() {
        let idx = nc.nodo;
        let nd = &nodos_doc[idx];

        // Saltar nodos inactivos.
        if !nd.activo {
            continue;
        }

        let estilos = &nc.estilos;
        // CanvasGroup: el alfa del grupo (producto de ancestros)
        // compone con la opacidad CSS del nodo, una sola vez aquí;
        // la fachada C# solo escribe el dato del grupo, no hornea
        // colores de hijos (evita la doble multiplicación).
        let opacity = estilos.opacity.unwrap_or(1.0) * alfa_grupo(doc, idx);

        // Si opacity es 0, no emitir nada.
        if opacity == 0.0 {
            continue;
        }

        let rect = redondear_rect(&nc.rect);
        let radios = estilos.border_radius.unwrap_or([0.0; 4]);
        let sup = es_capa_superior(estilos);

        // Calcular clip para este nodo.
        let clip_rect = if sup {
            None
        } else {
            clips[pos_dfs].map(|(r, _, _)| r)
        };

        // Radios del clip (M3), limitados a la mitad del lado menor del
        // rect de clip: un radio mayor degenera el SDF en el shader.
        let clip_radios = clips[pos_dfs].map_or([0.0; 4], |(cr, ra, _)| {
            let tope = cr[2].min(cr[3]) * 0.5;
            [ra[0].min(tope), ra[1].min(tope), ra[2].min(tope), ra[3].min(tope)]
        });

        // Softness del clip (M5): la de la máscara más interna; 1.0 si
        // el clip es solo CSS (el comportamiento de siempre).
        let clip_soft = clips[pos_dfs].map_or(1.0, |(_, _, s)| s);

        // Máscara alfa (Controles UI 12): el ancestro Mask más cercano
        // con sprite. La capa superior rompe la cadena, como el clip.
        let mascara_nodo = if sup {
            None
        } else {
            mascara_alfa_para_nodo(idx, nodos_doc, nodos_col, imagenes)
        };

        // Si el clip resulta en intersección vacía con el rect del nodo, no emitir.
        let clip_val = clip_rect.map(|cr| (cr, clip_soft));

        // Verificar si el clip hace invisible al nodo.
        if let Some(cr) = clip_rect {
            let r_arr = [rect.x, rect.y, rect.ancho, rect.alto];
            if intersectar_rects(r_arr, cr).is_none() {
                continue;
            }
        }

        let mut segs_nodo: Vec<Segmento> = Vec::new();

        // --- Sombra ---
        if let Some(ref sombra) = estilos.box_shadow {
            let sr = RectColocado {
                x: rect.x + sombra.dx,
                y: rect.y + sombra.dy,
                ancho: rect.ancho,
                alto: rect.alto,
            };
            let sc = premultiplicar(sombra.color, opacity);
            // La sombra también se recorta si hay clip.
            if let Some(cr) = clip_rect {
                let sr_arr = [sr.x, sr.y, sr.ancho, sr.alto];
                if intersectar_rects(sr_arr, cr).is_none() {
                    // Sombra fuera de clip, no emitir sombra pero seguir con el nodo.
                } else {
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Sombra,
                        rect: sr,
                        color: sc,
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: None,
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0, // se asigna después
                        desenfoque: sombra.desenfoque,
                    });
                }
            } else {
                segs_nodo.push(Segmento {
                    entidad: nc.entidad,
                    modo: ModoPintado::Sombra,
                    rect: sr,
                    color: sc,
                    degradado: None,
                    radios,
                    clip: clip_val,
                    mascara: mascara_nodo.clone(),
                    clip_radios,
                    texto: None,
                    sprite: None,
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    capa_superior: sup,
                    orden: 0,
                    desenfoque: sombra.desenfoque,
                });
            }
        }

        // --- Fondo: degradado o color ---
        let mut tiene_fondo = false;
        if let Some((angulo, ref paradas)) = estilos.background_gradient {
            if paradas.len() >= 2 {
                tiene_fondo = true;
                let n = paradas.len();
                for i in 0..n - 1 {
                    let t0 = i as f32 / (n - 1) as f32;
                    let t1 = (i + 1) as f32 / (n - 1) as f32;
                    let c0 = premultiplicar(paradas[i], opacity);
                    let c1 = premultiplicar(paradas[i + 1], opacity);
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Degradado,
                        rect,
                        color: c0,
                        degradado: Some((angulo, t0, t1, c0, c1)),
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: None,
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
            } else if paradas.len() == 1 {
                tiene_fondo = true;
                let c = premultiplicar(paradas[0], opacity);
                segs_nodo.push(Segmento {
                    entidad: nc.entidad,
                    modo: ModoPintado::Color,
                    rect,
                    color: c,
                    degradado: None,
                    radios,
                    clip: clip_val,
                    mascara: mascara_nodo.clone(),
                    clip_radios,
                    texto: None,
                    sprite: None,
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    capa_superior: sup,
                    orden: 0,
                    desenfoque: 0.0,
                });
            }
        }
        // Image finos (Filled): el tinte viaja como background_color
        // (parser.rs: capa_componente) y se pinta como rect de color a
        // tamaño completo ANTES de las piezas. Con Simple/Sliced/Tiled
        // las piezas cubren el rect y el rect queda oculto; con Filled
        // parcial el rect asomaba en la zona sin rellenar (blanco por
        // defecto) y tapaba el fondo. El tinte ya va aplicado en cada
        // pieza (tint), así que el rect sobra solo cuando el fondo ES
        // el tinte (sin background-color CSS) y la imagen emite piezas.
        // Con sprite vacío se conserva el rect (una Image sin sprite
        // pinta su color).
        // Button finos (ColorTint): el color de estado con fundido
        // manda sobre el fondo (y sobre el tinte, abajo). Sin override,
        // el fondo es el de la cascada, como siempre.
        let fondo_efectivo = nc.color_boton.or(estilos.background_color);
        let relleno_parcial = nd.imagen.as_ref().is_some_and(|img| {
            matches!(
                resolver_tipo_imagen(&img.image_type),
                TipoImagen::Filled
            ) && img.fill_amount < 1.0
                && !img.sprite.is_empty()
                && (estilos.background_color == Some(img.color)
                    || nc.color_boton.is_some())
        });
        // Toggle con Image: el tinte es de la caja, no de la fila; el
        // fondo a tamaño completo no se pinta (lo pinta la rama Toggle).
        let fondo_suprimido =
            nd.graphic == TipoGraphic::Toggle && nd.imagen.is_some();
        // Mask de formas (paquete 12): el tinte ya viaja en cada pieza
        // (premultiplicar en la rama Imagen), así que el rect de fondo
        // sobra cuando el fondo ES el tinte y la imagen emite piezas.
        // Con un sprite opaco el rect quedaba oculto; con un sprite con
        // transparencia (p. ej. el círculo de la Mask) asomaba como un
        // cuadrado detrás del sprite. Sin background-color CSS ni color
        // de estado de botón, el fondo es solo el tinte: se suprime.
        let fondo_es_tinte_con_piezas = nd.imagen.as_ref().is_some_and(|img| {
            !img.sprite.is_empty()
                && nc.color_boton.is_none()
                && estilos.background_color == Some(img.color)
        });
        if !tiene_fondo && !relleno_parcial && !fondo_suprimido && !fondo_es_tinte_con_piezas {
            if let Some(bg) = fondo_efectivo {
                tiene_fondo = true;
                let c = premultiplicar(bg, opacity);
                segs_nodo.push(Segmento {
                    entidad: nc.entidad,
                    modo: ModoPintado::Color,
                    rect,
                    color: c,
                    degradado: None,
                    radios,
                    clip: clip_val,
                    mascara: mascara_nodo.clone(),
                    clip_radios,
                    texto: None,
                    sprite: None,
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    capa_superior: sup,
                    orden: 0,
                    desenfoque: 0.0,
                });
            }
        }

        // --- Borde (Q3): banda hacia dentro del rect, sobre el fondo ---
        if let Some((ancho, color_borde)) = estilos.border {
            if ancho > 0.0 {
                let bc = premultiplicar(color_borde, opacity);
                segs_nodo.push(Segmento {
                    entidad: nc.entidad,
                    modo: ModoPintado::Borde,
                    rect,
                    color: bc,
                    degradado: None,
                    radios,
                    clip: clip_val,
                    mascara: mascara_nodo.clone(),
                    clip_radios,
                    texto: None,
                    sprite: None,
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    capa_superior: sup,
                    orden: 0,
                    desenfoque: ancho,
                });
            }
        }

        // --- Imagen ---
        let mut tiene_imagen = false;
        if nd.graphic == TipoGraphic::Imagen || nd.graphic == TipoGraphic::InputField {
            if let Some(ref img) = nd.imagen {
                if !img.sprite.is_empty() {
                    tiene_imagen = true;
                    let tint = premultiplicar(
                        nc.color_boton.unwrap_or(img.color),
                        opacity,
                    );
                    let mut ir = rect;
                    let tamano_tex = imagenes.tamano(&img.sprite);
                    if img.preserve_aspect {
                        if let Some((sw, sh)) = tamano_tex {
                            if sw > 0.0 && sh > 0.0 {
                                let escala_w = rect.ancho / sw;
                                let escala_h = rect.alto / sh;
                                let escala = escala_w.min(escala_h);
                                let nw = sw * escala;
                                let nh = sh * escala;
                                ir = RectColocado {
                                    x: rect.x + (rect.ancho - nw) / 2.0,
                                    y: rect.y + (rect.alto - nh) / 2.0,
                                    ancho: nw,
                                    alto: nh,
                                };
                            }
                        }
                    }
                    // Image finos: Simple emite una pieza; Sliced 9,
                    // Tiled la rejilla, Filled una recortada. La escala del
                    // canvas se pasa para que borde/baldosa (px de textura)
                    // se comparen con el rect ya escalado en el mismo espacio.
                    let escala = escala_del_canvas(doc, colocado);
                    for (sub_rect, sub_uv) in dividir_imagen(ir, tamano_tex, img, escala) {
                        segs_nodo.push(Segmento {
                            entidad: nc.entidad,
                            modo: ModoPintado::Imagen,
                            rect: sub_rect,
                            color: tint,
                            degradado: None,
                            radios,
                            clip: clip_val,
                            mascara: mascara_nodo.clone(),
                            clip_radios,
                            texto: None,
                            sprite: Some(img.sprite.clone()),
                            uv_rect: sub_uv,
                            capa_superior: sup,
                            orden: 0,
                            desenfoque: 0.0,
                        });
                    }
                }
            }
        }

        // --- Texto ---
        let mut tiene_texto = false;
        if nd.graphic == TipoGraphic::Texto || nd.graphic == TipoGraphic::InputField {
            if let Some(ref txt) = nd.texto {
                tiene_texto = true;
                // V3c: el texto visible puede quedar vacío por
                // desbordamiento; en ese caso no se emite segmento.
                if !nc.mapa_texto.texto_visible.is_empty() {
                    let base_color = estilos.color.unwrap_or(txt.color);
                    let tc = premultiplicar(base_color, opacity);
                    let fs = estilos.font_size.unwrap_or(txt.font_size);
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Texto,
                        rect,
                        color: tc,
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: Some((
                            nc.mapa_texto.texto_visible.clone(),
                            fs,
                            txt.align.clone(),
                            txt.font.clone(),
                            estilos.letter_spacing.unwrap_or(0.0),
                            txt.bold,
                            txt.italic,
                        )),
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
            }
        }

        // --- Toggle (Controles UI 7): caja + marca + etiqueta ---
        // El rect es el control entero: la caja es un cuadrado de lado
        // min(ancho, alto) a la izquierda; la etiqueta ocupa el resto
        // (hueco de 6 px). La marca es el sprite `graphic` o el glifo
        // «✓» cuando está encendido.
        if nd.graphic == TipoGraphic::Toggle {
            if let Some(ref tog) = nd.toggle {
                let lado = rect.ancho.min(rect.alto);
                let caja = RectColocado {
                    x: rect.x,
                    y: rect.y + (rect.alto - lado) / 2.0,
                    ancho: lado,
                    alto: lado,
                };
                let mut caja_pintada = false;
                if let Some(ref img) = nd.imagen {
                    if !img.sprite.is_empty() {
                        caja_pintada = true;
                        let tint = premultiplicar(img.color, opacity);
                        segs_nodo.push(Segmento {
                            entidad: nc.entidad,
                            modo: ModoPintado::Imagen,
                            rect: caja,
                            color: tint,
                            degradado: None,
                            radios,
                            clip: clip_val,
                            mascara: mascara_nodo.clone(),
                            clip_radios,
                            texto: None,
                            sprite: Some(img.sprite.clone()),
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            capa_superior: sup,
                            orden: 0,
                            desenfoque: 0.0,
                        });
                    }
                }
                if !caja_pintada {
                    let base = nd
                        .imagen
                        .as_ref()
                        .map(|img| img.color)
                        .unwrap_or([0.85, 0.85, 0.85, 1.0]);
                    let bc = premultiplicar(base, opacity);
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Color,
                        rect: caja,
                        color: bc,
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: None,
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
                if tog.is_on {
                    if !tog.graphic.is_empty() {
                        let inset = lado * 0.15;
                        let marca = RectColocado {
                            x: caja.x + inset,
                            y: caja.y + inset,
                            ancho: lado - 2.0 * inset,
                            alto: lado - 2.0 * inset,
                        };
                        segs_nodo.push(Segmento {
                            entidad: nc.entidad,
                            modo: ModoPintado::Imagen,
                            rect: marca,
                            color: premultiplicar([1.0, 1.0, 1.0, 1.0], opacity),
                            degradado: None,
                            radios,
                            clip: clip_val,
                            mascara: mascara_nodo.clone(),
                            clip_radios,
                            texto: None,
                            sprite: Some(tog.graphic.clone()),
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            capa_superior: sup,
                            orden: 0,
                            desenfoque: 0.0,
                        });
                    } else {
                        segs_nodo.push(Segmento {
                            entidad: nc.entidad,
                            modo: ModoPintado::Texto,
                            rect: caja,
                            color: premultiplicar([0.12, 0.12, 0.12, 1.0], opacity),
                            degradado: None,
                            radios,
                            clip: clip_val,
                            mascara: mascara_nodo.clone(),
                            clip_radios,
                            texto: Some((
                                "\u{2713}".to_string(),
                                lado,
                                "Center".to_string(),
                                "default".to_string(),
                                0.0,
                                false,
                                false,
                            )),
                            sprite: None,
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            capa_superior: sup,
                            orden: 0,
                            desenfoque: 0.0,
                        });
                    }
                }
                if let Some(ref txt) = nd.texto {
                    tiene_texto = true;
                    if !nc.mapa_texto.texto_visible.is_empty() {
                        let base_color = estilos.color.unwrap_or(txt.color);
                        let tc = premultiplicar(base_color, opacity);
                        let fs = estilos.font_size.unwrap_or(txt.font_size);
                        let etiqueta = RectColocado {
                            x: rect.x + lado + 6.0,
                            y: rect.y,
                            ancho: (rect.ancho - lado - 6.0).max(0.0),
                            alto: rect.alto,
                        };
                        segs_nodo.push(Segmento {
                            entidad: nc.entidad,
                            modo: ModoPintado::Texto,
                            rect: etiqueta,
                            color: tc,
                            degradado: None,
                            radios,
                            clip: clip_val,
                            mascara: mascara_nodo.clone(),
                            clip_radios,
                            texto: Some((
                                nc.mapa_texto.texto_visible.clone(),
                                fs,
                                txt.align.clone(),
                                txt.font.clone(),
                                estilos.letter_spacing.unwrap_or(0.0),
                                txt.bold,
                                txt.italic,
                            )),
                            sprite: None,
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            capa_superior: sup,
                            orden: 0,
                            desenfoque: 0.0,
                        });
                    }
                }
            }
        }

        // --- Slider (Controles UI 8): relleno + asa ---
        // El fondo (Color del Image) ya se pintó arriba como pista; el
        // relleno va del borde inicial al centro del asa y el asa es un
        // cuadrado de lado = eje menor, centrado en la posición del valor.
        if nd.graphic == TipoGraphic::Slider {
            if let Some(ref sld) = nd.slider {
                let direccion = resolver_direccion_slider(&sld.direction);
                let horizontal = direccion_slider_es_horizontal(direccion);
                let frac = normalizar_slider(sld);
                let lado = rect.ancho.min(rect.alto);
                // Centro del asa sobre el eje, con el cuadrado entero
                // dentro del rect (el clamp usa max para no invertir el
                // rango cuando el lado es mayor que el eje).
                let (cx, cy) = if horizontal {
                    let centro = match direccion {
                        DireccionSlider::DerechaIzquierda => {
                            rect.x + (1.0 - frac) * rect.ancho
                        }
                        _ => rect.x + frac * rect.ancho,
                    };
                    (
                        centro.clamp(
                            rect.x + lado / 2.0,
                            (rect.x + rect.ancho - lado / 2.0).max(rect.x + lado / 2.0),
                        ),
                        rect.y + rect.alto / 2.0,
                    )
                } else {
                    let centro = match direccion {
                        DireccionSlider::ArribaAbajo => rect.y + frac * rect.alto,
                        _ => rect.y + (1.0 - frac) * rect.alto,
                    };
                    (
                        rect.x + rect.ancho / 2.0,
                        centro.clamp(
                            rect.y + lado / 2.0,
                            (rect.y + rect.alto - lado / 2.0).max(rect.y + lado / 2.0),
                        ),
                    )
                };
                // Relleno: del borde inicial al centro del asa.
                let relleno = if horizontal {
                    match direccion {
                        DireccionSlider::DerechaIzquierda => RectColocado {
                            x: cx,
                            y: rect.y,
                            ancho: (rect.x + rect.ancho - cx).max(0.0),
                            alto: rect.alto,
                        },
                        _ => RectColocado {
                            x: rect.x,
                            y: rect.y,
                            ancho: (cx - rect.x).max(0.0),
                            alto: rect.alto,
                        },
                    }
                } else {
                    match direccion {
                        DireccionSlider::ArribaAbajo => RectColocado {
                            x: rect.x,
                            y: rect.y,
                            ancho: rect.ancho,
                            alto: (cy - rect.y).max(0.0),
                        },
                        _ => RectColocado {
                            x: rect.x,
                            y: cy,
                            ancho: rect.ancho,
                            alto: (rect.y + rect.alto - cy).max(0.0),
                        },
                    }
                };
                if relleno.ancho > 0.0 && relleno.alto > 0.0 {
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Color,
                        rect: relleno,
                        color: premultiplicar(sld.fill_color, opacity),
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: None,
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
                // Asa.
                let asa = RectColocado {
                    x: cx - lado / 2.0,
                    y: cy - lado / 2.0,
                    ancho: lado,
                    alto: lado,
                };
                segs_nodo.push(Segmento {
                    entidad: nc.entidad,
                    modo: ModoPintado::Color,
                    rect: asa,
                    color: premultiplicar(sld.handle_color, opacity),
                    degradado: None,
                    radios,
                    clip: clip_val,
                    mascara: mascara_nodo.clone(),
                    clip_radios,
                    texto: None,
                    sprite: None,
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    capa_superior: sup,
                    orden: 0,
                    desenfoque: 0.0,
                });
            }
        }

        // --- Scrollbar (Controles UI 9): asa ---
        // El fondo (Color del Image) ya se pintó arriba como pista; el
        // asa es un rect Color con su color propio, de largo size * eje
        // y posición value*(1−size) en el sentido de la dirección.
        if nd.graphic == TipoGraphic::Scrollbar {
            if let Some(ref sb) = nd.scrollbar {
                let asa_rect = rect_asa_scrollbar(sb, [rect.x, rect.y, rect.ancho, rect.alto]);
                if asa_rect[2] > 0.0 && asa_rect[3] > 0.0 {
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Color,
                        rect: RectColocado {
                            x: asa_rect[0],
                            y: asa_rect[1],
                            ancho: asa_rect[2],
                            alto: asa_rect[3],
                        },
                        color: premultiplicar(sb.handle_color, opacity),
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: None,
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
            }
        }

        // --- Dropdown (Controles UI 10): caption + flecha ---
        // El fondo (Color del Image) ya se pintó arriba como pista; el
        // caption es el texto_visible del mapa (la opción seleccionada,
        // medido por el layout) y la flecha «▾» va a la derecha.
        if nd.graphic == TipoGraphic::Dropdown {
            if let Some(ref txt) = nd.texto {
                tiene_texto = true;
                if !nc.mapa_texto.texto_visible.is_empty() {
                    let base_color = estilos.color.unwrap_or(txt.color);
                    let tc = premultiplicar(base_color, opacity);
                    let fs = estilos.font_size.unwrap_or(txt.font_size);
                    let caption = RectColocado {
                        x: rect.x + 6.0,
                        y: rect.y,
                        ancho: (rect.ancho - 28.0).max(0.0),
                        alto: rect.alto,
                    };
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Texto,
                        rect: caption,
                        color: tc,
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: Some((
                            nc.mapa_texto.texto_visible.clone(),
                            fs,
                            txt.align.clone(),
                            txt.font.clone(),
                            estilos.letter_spacing.unwrap_or(0.0),
                            txt.bold,
                            txt.italic,
                        )),
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                    let flecha = RectColocado {
                        x: rect.x + rect.ancho - 22.0,
                        y: rect.y,
                        ancho: 16.0,
                        alto: rect.alto,
                    };
                    segs_nodo.push(Segmento {
                        entidad: nc.entidad,
                        modo: ModoPintado::Texto,
                        rect: flecha,
                        color: tc,
                        degradado: None,
                        radios,
                        clip: clip_val,
                        mascara: mascara_nodo.clone(),
                        clip_radios,
                        texto: Some((
                            "\u{25be}".to_string(),
                            fs,
                            "Center".to_string(),
                            txt.font.clone(),
                            0.0,
                            false,
                            false,
                        )),
                        sprite: None,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        capa_superior: sup,
                        orden: 0,
                        desenfoque: 0.0,
                    });
                }
            }
        }

        // --- Botón sin graphic propio ---
        if !tiene_fondo && !tiene_imagen && !tiene_texto {
            if let Some(boton) = nd.boton.as_ref() {
            let bc = premultiplicar(
                nc.color_boton.unwrap_or(boton.target_graphic_color),
                opacity,
            );
            segs_nodo.push(Segmento {
                entidad: nc.entidad,
                modo: ModoPintado::Color,
                rect,
                color: bc,
                degradado: None,
                radios,
                clip: clip_val,
                mascara: mascara_nodo.clone(),
                clip_radios,
                texto: None,
                sprite: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                capa_superior: sup,
                orden: 0,
                desenfoque: 0.0,
            });
            }
        }

        // --- Mask (Controles UI 12): con show_mask_graphic=false el
        // gráfico propio de la máscara no se pinta (solo recorta). Se
        // conservan Sombra (box_shadow CSS) y Borde (estilos, no el
        // gráfico); el resto de segmentos propios del nodo se quitan
        // ANTES de la inyección de Shadow/Outline, para que el efecto
        // tampoco copie un gráfico oculto.
        if nd.mask.is_some_and(|m| !m.show_mask_graphic) {
            segs_nodo.retain(|s| {
                matches!(s.modo, ModoPintado::Sombra | ModoPintado::Borde)
            });
        }

        // --- Shadow / Outline (Controles UI 11): copias desplazadas
        // del gráfico detrás de él (modelo Unity). Se copian los
        // segmentos Texto e Imagen del nodo, y los Color solo cuando
        // el graphic es Ninguno (el fondo de un panel pelado); ni la
        // Sombra (box_shadow), ni el Borde, ni el Degradado se copian.
        // Las copias se insertan justo antes del primer segmento
        // gráfico, así que pintan detrás del gráfico pero después del
        // fondo y el borde. Con los dos efectos: primero las 4 del
        // Outline, luego la del Shadow. El efecto NO cambia el
        // hit-test (usa el rect del nodo).
        if nd.shadow.is_some() || nd.outline.is_some() {
            let escala = escala_del_canvas(doc, colocado);
            // (desplazamiento en pantalla, color del efecto, usa alfa
            // del gráfico original).
            let mut copias: Vec<([f32; 2], [f32; 4], bool)> = Vec::new();
            if let Some(o) = nd.outline.as_ref() {
                for d in desplazamientos_contorno(o.effect_distance) {
                    copias.push((
                        [d[0] * escala, d[1] * escala],
                        o.effect_color,
                        o.use_graphic_alpha,
                    ));
                }
            }
            if let Some(s) = nd.shadow.as_ref() {
                let d = desplazamiento_sombra(s.effect_distance);
                copias.push(([d[0] * escala, d[1] * escala], s.effect_color, false));
            }
            let copiable = |seg: &Segmento| {
                matches!(seg.modo, ModoPintado::Texto | ModoPintado::Imagen)
                    || (nd.graphic == TipoGraphic::Ninguno
                        && matches!(seg.modo, ModoPintado::Color))
            };
            if let Some(idx) = segs_nodo.iter().position(&copiable) {
                let mut efectos: Vec<Segmento> = Vec::new();
                for seg in segs_nodo.iter() {
                    if !copiable(seg) {
                        continue;
                    }
                    for (desp, color_efecto, usa_alfa) in &copias {
                        let c = if *usa_alfa {
                            // El alfa de la copia se multiplica por el
                            // alfa del segmento original (que ya trae la
                            // opacidad del nodo).
                            premultiplicar(*color_efecto, seg.color[3])
                        } else {
                            premultiplicar(*color_efecto, opacity)
                        };
                        let mut copia = seg.clone();
                        copia.rect = RectColocado {
                            x: seg.rect.x + desp[0],
                            y: seg.rect.y + desp[1],
                            ancho: seg.rect.ancho,
                            alto: seg.rect.alto,
                        };
                        copia.color = c;
                        efectos.push(copia);
                    }
                }
                let mut resto = segs_nodo.split_off(idx);
                segs_nodo.extend(efectos);
                segs_nodo.append(&mut resto);
            }
        }

        if sup {
            let so = estilos.sort_order.unwrap_or(0);
            superiores.push((so, pos_dfs, segs_nodo));
        } else {
            normales.extend(segs_nodo);
        }
    }

    // Ordenar superiores por sort_order ascendente, luego por pos_dfs.
    superiores.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    // Unir: normales primero, luego superiores.
    let mut resultado: Vec<Segmento> = normales;
    for (_, _, segs) in superiores {
        resultado.extend(segs);
    }

    // Asignar índice de orden final.
    for (i, seg) in resultado.iter_mut().enumerate() {
        seg.orden = i;
    }

    resultado
}

/// Busca el clip heredado recorriendo ancestros en el documento.
/// Devuelve (rect, radios): el rect es la intersección de los rects de
/// los ancestros con overflow:hidden; los radios son los de la esquina
/// del ancestro que recorta (M3, V5c).
///
/// Regla por esquina (spike M3): cada borde del rect resultado lo pone
/// el ancestro que gana ese borde (max en x0/y0, min en x1/y1). Si el
/// ganador del borde X y el del borde Y de una esquina es el MISMO
/// ancestro, la esquina lleva su radio; si son DISTINTOS, lleva el
/// MÍNIMO de ambos (recorta de menos antes que de más: un radio mayor
/// con el centro desplazado comería contenido visible). Un solo
/// ancestro es exacto. La intersección de dos rects redondeados con
/// centros de arco distintos no cabe en un solo (rect, radios): el
/// error residual es un filete de 1-2 px en la diagonal de la esquina
/// cuando anidan dos ancestros redondeados con bordes desplazados.
/// Acumulador del clip: rect + radios por esquina + por borde, el
/// ancestro ganador (posición en la cadena) y sus radios completos, más
/// la softness del clip (la del ancestro MÁS INTERNO que aporta clip).
struct Acum {
    rect: [f32; 4],
    // gan_id[0..4] = x0, y0, x1, y1; gan_ra[i] = radios del ganador.
    gan_id: [usize; 4],
    gan_ra: [[f32; 4]; 4],
    softness: f32,
}

/// Intersecta el rect aportado `(r_arr, ra, softness)` con el clip
/// acumulado. La softness del resultado es la del aporte (el último
/// aplicado gana: el recorrido va de raíz a padre directo, así que el
/// ancestro más interno manda). Si la intersección queda vacía, el
/// rect resultante tiene w/h <= 0 y el llamador devuelve el clip cero.
fn aplicar_aporte_a_clip(
    clip_actual: Option<Acum>,
    pos_cadena: usize,
    r_arr: [f32; 4],
    ra: [f32; 4],
    softness: f32,
) -> Option<Acum> {
    match clip_actual {
        None => Some(Acum {
            rect: r_arr,
            gan_id: [pos_cadena; 4],
            gan_ra: [ra; 4],
            softness,
        }),
        Some(prev) => {
            let x0 = prev.rect[0].max(r_arr[0]);
            let y0 = prev.rect[1].max(r_arr[1]);
            let x1 = (prev.rect[0] + prev.rect[2]).min(r_arr[0] + r_arr[2]);
            let y1 = (prev.rect[1] + prev.rect[3]).min(r_arr[1] + r_arr[3]);
            let w = x1 - x0;
            let h = y1 - y0;
            let mut gan_id = prev.gan_id;
            let mut gan_ra = prev.gan_ra;
            if r_arr[0] > prev.rect[0] {
                gan_id[0] = pos_cadena;
                gan_ra[0] = ra;
            }
            if r_arr[1] > prev.rect[1] {
                gan_id[1] = pos_cadena;
                gan_ra[1] = ra;
            }
            if r_arr[0] + r_arr[2] < prev.rect[0] + prev.rect[2] {
                gan_id[2] = pos_cadena;
                gan_ra[2] = ra;
            }
            if r_arr[1] + r_arr[3] < prev.rect[1] + prev.rect[3] {
                gan_id[3] = pos_cadena;
                gan_ra[3] = ra;
            }
            Some(Acum {
                rect: [x0, y0, w, h],
                gan_id,
                gan_ra,
                softness,
            })
        }
    }
}

/// Factor de escala del canvas (para escalar el padding de RectMask2D,
/// que se autoriza en px de canvas). Se calcula desde el canvas raíz:
/// su rect colocado es el tamaño de pantalla del canvas.
fn escala_del_canvas(doc: &Documento, colocado: &DocumentoColocado) -> f32 {
    let idx_raiz = match doc.nodos.iter().position(|n| n.es_canvas_raiz) {
        Some(i) => i,
        None => return 1.0,
    };
    let canvas = match doc.nodos[idx_raiz].canvas.as_ref() {
        Some(c) => c,
        None => return 1.0,
    };
    let rect = match colocado.nodos.iter().find(|nc| nc.nodo == idx_raiz) {
        Some(nc) => &nc.rect,
        None => return 1.0,
    };
    canvas_scale_factor(canvas, rect.ancho, rect.alto)
}

/// Clip heredado de un nodo, para compartir entre el pintor y el
/// hit-test (M2): calcula la escala del canvas y delega. `imagenes`
/// decide si una Mask ancestro recorta por alfa (con sprite) o por
/// rect (sin sprite); el hit-test pasa `MedidaImagenNula` y la Mask
/// siempre recorta por rect (paridad Unity: el raycast prueba el rect,
/// no el alfa).
pub fn clip_para_nodo(
    doc: &Documento,
    colocado: &DocumentoColocado,
    doc_idx: usize,
    imagenes: &dyn MedidaImagen,
) -> ClipHeredado {
    let escala = escala_del_canvas(doc, colocado);
    calcular_clip_para_nodo(doc_idx, &doc.nodos, &colocado.nodos, escala, imagenes)
}

/// ¿Está el punto dentro del rect redondeado? Misma SDF que el shader
/// (pasos 4/6 de ui.frag): radio por cuadrante respecto al centro,
/// `dist = length(max(q, 0)) - rad`; dentro si `dist <= 0`.
/// Sin radios, el rect normal. La banda suave no cuenta (borde duro).
pub(crate) fn dentro_rect_redondeado(
    x: f32,
    y: f32,
    rect: [f32; 4],
    radios: [f32; 4],
) -> bool {
    if radios.iter().all(|&r| r == 0.0) {
        return x >= rect[0] && y >= rect[1] && x <= rect[0] + rect[2] && y <= rect[1] + rect[3];
    }
    let cx = rect[0] + rect[2] * 0.5;
    let cy = rect[1] + rect[3] * 0.5;
    let half = [rect[2] * 0.5, rect[3] * 0.5];
    let rad = if x < cx {
        if y < cy {
            radios[0]
        } else {
            radios[3]
        }
    } else if y < cy {
        radios[1]
    } else {
        radios[2]
    };
    let qx = (x - cx).abs() - (half[0] - rad);
    let qy = (y - cy).abs() - (half[1] - rad);
    let dx = qx.max(0.0);
    let dy = qy.max(0.0);
    (dx * dx + dy * dy).sqrt() - rad <= 0.0
}

/// Máscara alfa que recorta a un nodo (Controles UI 12, deuda M4): el
/// ancestro Mask MÁS CERCANO con sprite resoluble. None = sin máscara
/// alfa: o no hay Mask ancestro, o la más cercana no tiene sprite (su
/// recorte por rect ya lo lleva el clip). Las máscaras anidadas no se
/// intersectan en v1 (ANOTADO): solo manda la más cercana.
fn mascara_alfa_para_nodo(
    doc_idx: usize,
    nodos_doc: &[NodoDocumento],
    nodos_col: &[NodoColocado],
    imagenes: &dyn MedidaImagen,
) -> Option<MascaraSegmento> {
    let mut cur = nodos_doc[doc_idx].padre;
    while let Some(anc_idx) = cur {
        if nodos_doc[anc_idx].mask.is_some() {
            let con_sprite = nodos_doc[anc_idx].imagen.as_ref().and_then(|img| {
                if img.sprite.is_empty() {
                    None
                } else {
                    imagenes.tamano(&img.sprite).map(|_| img)
                }
            });
            return match con_sprite {
                Some(img) => {
                    let rect = nodos_col
                        .iter()
                        .find(|nc| nc.nodo == anc_idx)
                        .map(|nc| [nc.rect.x, nc.rect.y, nc.rect.ancho, nc.rect.alto])?;
                    Some(MascaraSegmento {
                        rect,
                        sprite: img.sprite.clone(),
                        uv_rect: img.uv_rect,
                    })
                }
                None => None,
            };
        }
        cur = nodos_doc[anc_idx].padre;
    }
    None
}

fn calcular_clip_para_nodo(
    doc_idx: usize,
    nodos_doc: &[NodoDocumento],
    nodos_col: &[NodoColocado],
    escala: f32,
    imagenes: &dyn MedidaImagen,
) -> ClipHeredado {
    let mut clip_actual: Option<Acum> = None;

    // Recopilar cadena de ancestros (sin incluir el nodo mismo).
    let mut cadena = Vec::new();
    let mut cur = nodos_doc[doc_idx].padre;
    while let Some(c) = cur {
        cadena.push(c);
        cur = nodos_doc[c].padre;
    }

    // Recorrer de raíz a padre directo.
    for (pos_cadena, &anc_idx) in cadena.iter().rev().enumerate() {
        let nc_opt = nodos_col.iter().find(|nc| nc.nodo == anc_idx);
        if let Some(nc) = nc_opt {
            if es_capa_superior(&nc.estilos) {
                // Capa superior rompe la cadena de clip.
                clip_actual = None;
                continue;
            }
            // Caso CSS: ancestro con overflow:hidden. Su radio es el
            // border_radius del propio ancestro (ya escalado por D-V4-2).
            if nc.estilos.overflow.as_deref() == Some("hidden") {
                let r = redondear_rect(&nc.rect);
                let r_arr = [r.x, r.y, r.ancho, r.alto];
                let ra = nc.estilos.border_radius.unwrap_or([0.0; 4]);
                clip_actual = aplicar_aporte_a_clip(clip_actual, pos_cadena, r_arr, ra, 1.0);
                if let Some(a) = &clip_actual {
                    if a.rect[2] <= 0.0 || a.rect[3] <= 0.0 {
                        // Intersección vacía: el hijo no está dentro de
                        // los dos ancestros a la vez → clip de tamaño
                        // cero (el pintor descarta el nodo; antes
                        // quedaba sin clip y se pintaba entero).
                        return Some(([0.0; 4], [0.0; 4], a.softness));
                    }
                }
            }
            // Caso RectMask2D (V5c, M1 + M5): el ancestro recorta a sus
            // descendientes con su rect MENOS el padding (px de canvas
            // escalados). Un ancestro puede aportar POR AMBOS casos a la
            // vez (overflow:hidden en su estilo + componente máscara):
            // por eso NO hay `continue` tras el caso CSS.
            if let Some(mask) = &nodos_doc[anc_idx].rect_mask2d {
                let p = mask.padding;
                let ancho = (nc.rect.ancho - (p[0] + p[2]) * escala).max(0.0);
                let alto = (nc.rect.alto - (p[1] + p[3]) * escala).max(0.0);
                let r_arr = [
                    nc.rect.x + p[0] * escala,
                    nc.rect.y + p[1] * escala,
                    ancho,
                    alto,
                ];
                let ra = nc.estilos.border_radius.unwrap_or([0.0; 4]);
                clip_actual =
                    aplicar_aporte_a_clip(clip_actual, pos_cadena, r_arr, ra, mask.softness.max(0.0));
                if let Some(a) = &clip_actual {
                    if a.rect[2] <= 0.0 || a.rect[3] <= 0.0 {
                        return Some(([0.0; 4], [0.0; 4], a.softness));
                    }
                }
            }
            // Caso Mask (Controles UI 12, deuda M4): el ancestro
            // recorta a sus descendientes a la forma de su gráfico. CON
            // sprite resoluble, el recorte es por alfa y lo lleva
            // `Segmento.mascara` (aquí no aporta nada); SIN sprite, la
            // Mask recorta por rect, como RectMask2D sin padding. Un
            // ancestro puede aportar por varios casos a la vez, por eso
            // tampoco hay `continue` aquí.
            if nodos_doc[anc_idx].mask.is_some() {
                let con_sprite = nodos_doc[anc_idx].imagen.as_ref().is_some_and(|img| {
                    !img.sprite.is_empty() && imagenes.tamano(&img.sprite).is_some()
                });
                if !con_sprite {
                    let r_arr = [nc.rect.x, nc.rect.y, nc.rect.ancho, nc.rect.alto];
                    let ra = nc.estilos.border_radius.unwrap_or([0.0; 4]);
                    clip_actual =
                        aplicar_aporte_a_clip(clip_actual, pos_cadena, r_arr, ra, 1.0);
                    if let Some(a) = &clip_actual {
                        if a.rect[2] <= 0.0 || a.rect[3] <= 0.0 {
                            return Some(([0.0; 4], [0.0; 4], a.softness));
                        }
                    }
                }
            }
        }
    }

    clip_actual.map(|a| {
        // Esquina = (borde X, borde Y): sup-izq (x0,y0), sup-der (x1,y0),
        // inf-der (x1,y1), inf-izq (x0,y1). Mismo ganador → su radio;
        // distintos → el mínimo.
        let esquina = |ix: usize, iy: usize, i: usize| {
            if a.gan_id[ix] == a.gan_id[iy] {
                a.gan_ra[ix][i]
            } else {
                a.gan_ra[ix][i].min(a.gan_ra[iy][i])
            }
        };
        let radios = [
            esquina(0, 1, 0),
            esquina(2, 1, 1),
            esquina(2, 3, 2),
            esquina(0, 3, 3),
        ];
        (a.rect, radios, a.softness)
    })
}

/// Gestor de invalidación para un documento/sub-Canvas.
pub struct Pintor {
    sucio: bool,
}

impl Default for Pintor {
    fn default() -> Self {
        Self::new()
    }
}

impl Pintor {
    /// Crea un pintor nuevo (sucio = true para la primera pasada).
    pub fn new() -> Self {
        Self { sucio: true }
    }

    /// Marca el pintor como sucio (necesita repintado).
    pub fn marcar_sucio(&mut self) {
        self.sucio = true;
    }

    /// Consulta si necesita repintado.
    pub fn esta_sucio(&self) -> bool {
        self.sucio
    }

    /// Si está sucio pinta y devuelve los segmentos; si no, devuelve None.
    pub fn pintar_si_sucio(
        &mut self,
        doc: &Documento,
        colocado: &DocumentoColocado,
        imagenes: &dyn MedidaImagen,
    ) -> Option<Vec<Segmento>> {
        if !self.sucio {
            return None;
        }
        let segs = pintar_documento(doc, colocado, imagenes);
        self.sucio = false;
        Some(segs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{
        DocumentoColocado, EstadoPseudo, MapaTexto, NodoColocado, RectColocado,
    };
    use crate::documento::{Documento, NodoDocumento, TipoGraphic};
    use crate::estilos::{StyleProps, Sombra};
    use glass_core::scene::{
        CanvasData, RectMask2DData, UIButtonData, UIDropdownData, UIImageData, UIMaskData,
        UIOutlineData, UIScrollbarData, UIShadowData, UISliderData, UIToggleData,
    };

    /// Helper: crea un NodoDocumento mínimo activo sin graphic.
    fn nodo_base(entidad: u64, padre: Option<usize>, hijos: Vec<usize>) -> NodoDocumento {
        NodoDocumento {
            canvas_group: None,
            entidad, nombre: String::new(),
            padre,
            hijos,
            graphic: TipoGraphic::Ninguno,
            es_canvas: false,
            es_canvas_raiz: false,
            activo: true,
            rect_transform: glass_core::scene::RectTransformData {
                anchored_position: [0.0; 2],
                size_delta: [0.0; 2],
                anchor_min: [0.0; 2],
                anchor_max: [0.0; 2],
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
        }
    }

    #[test]
    fn pintor_ordena_dfs_y_redondea() {
        // 2 nodos con fondo, comprobar redondeo y orden DFS.
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(1, None, vec![]),
                nodo_base(2, None, vec![]),
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 1,
                    rect: RectColocado { x: 10.4, y: 20.6, ancho: 100.2, alto: 40.8 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 2,
                    rect: RectColocado { x: 5.1, y: 5.9, ancho: 50.0, alto: 30.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // Primer segmento: rect redondeado de nodo 1.
        assert_eq!(segs[0].rect.x, 10.0);
        assert_eq!(segs[0].rect.y, 21.0);
        assert_eq!(segs[0].rect.ancho, 100.0);
        assert_eq!(segs[0].rect.alto, 41.0);
        assert_eq!(segs[0].orden, 0);
        // Segundo segmento: rect redondeado de nodo 2.
        assert_eq!(segs[1].rect.x, 5.0);
        assert_eq!(segs[1].rect.y, 6.0);
        assert_eq!(segs[1].rect.ancho, 50.0);
        assert_eq!(segs[1].rect.alto, 30.0);
        assert_eq!(segs[1].orden, 1);
    }

    #[test]
    fn pintor_canvas_group_multiplica_alfa_e_ignore_parent_corta() {
        // Unity class-CanvasGroup: alfa del grupo x alfa del elemento,
        // grupos anidados se multiplican e ignoreParentGroups corta
        // la herencia de los superiores.
        let grupo = |alpha: f32, ignore: bool| {
            Some(glass_core::scene::CanvasGroupData {
                alpha,
                ignore_parent_groups: ignore,
                ..Default::default()
            })
        };
        let mut raiz = nodo_base(1, None, vec![1]);
        raiz.canvas_group = grupo(0.5, false);
        let mut hijo = nodo_base(2, Some(0), vec![2]);
        hijo.canvas_group = grupo(0.5, false);
        let mut nieto = nodo_base(3, Some(1), vec![]);
        nieto.canvas_group = grupo(1.0, true);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![raiz, hijo, nieto],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: (0..3)
                .map(|i| NodoColocado {
                    nodo: i,
                    entidad: (i + 1) as u64,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 10.0, alto: 10.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None,
                })
                .collect(),
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 3);
        // premultiplicado: alfa efectivo 0.5, 0.25 y 1.0 (ignore corta).
        assert_eq!(segs[0].color[3], 0.5);
        assert_eq!(segs[1].color[3], 0.25);
        assert_eq!(segs[2].color[3], 1.0);
    }

    #[test]
    fn pintor_borde_emite_segmento_borde() {
        // Nodo con fondo + borde: Color y luego Borde, con el ancho en desenfoque.
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_base(1, None, vec![])],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect: RectColocado { x: 10.0, y: 20.0, ancho: 100.0, alto: 40.0 },
                estilos: StyleProps {
                    background_color: Some([0.0, 0.0, 0.0, 1.0]),
                    border: Some((3.0, [0.0, 1.0, 0.0, 1.0])),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[1].modo, ModoPintado::Borde);
        assert_eq!(segs[1].desenfoque, 3.0);
        assert_eq!(segs[1].color, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(segs[1].rect.ancho, 100.0);
    }

    #[test]
    fn pintor_input_field_emite_imagen_y_texto() {
        // Un nodo InputField pinta el fondo (imagen) y el texto
        // sintetizado en el mismo nodo.
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::InputField;
        nodo.imagen = Some(UIImageData {
            sprite: "textures/campo.png".into(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        });
        nodo.texto = Some(glass_core::scene::UITextData {
            text: "Escribe...".into(),
            ..Default::default()
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect: RectColocado { x: 10.0, y: 20.0, ancho: 200.0, alto: 40.0 },
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto {
                    celdas: vec![],
                    texto_visible: "Escribe...".into(),
                },
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Imagen);
        assert_eq!(segs[1].modo, ModoPintado::Texto);
    }

    fn nodo_toggle(encendido: bool, con_imagen: bool) -> NodoDocumento {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Toggle;
        nodo.toggle = Some(UIToggleData {
            is_on: encendido,
            graphic: String::new(),
            group: None,
        });
        nodo.texto = Some(glass_core::scene::UITextData {
            text: "Opción".into(),
            ..Default::default()
        });
        if con_imagen {
            nodo.imagen = Some(UIImageData {
                sprite: String::new(),
                color: [1.0, 0.0, 0.0, 1.0],
                ..Default::default()
            });
        }
        nodo
    }

    fn colocado_toggle() -> DocumentoColocado {
        DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect: RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 20.0 },
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto {
                    celdas: vec![],
                    texto_visible: "Opción".into(),
                },
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        }
    }

    #[test]
    fn pintor_toggle_apagado_emite_caja_y_etiqueta() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_toggle(false, false)],
            avisos: vec![],
        };
        let segs = pintar_documento(&doc, &colocado_toggle(), &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // Caja: cuadrado 20×20 a la izquierda, gris por defecto.
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 20.0, ancho: 20.0, alto: 20.0 });
        assert_eq!(segs[0].color, [0.85, 0.85, 0.85, 1.0]);
        // Etiqueta: a la derecha de la caja con hueco de 6 px.
        assert_eq!(segs[1].modo, ModoPintado::Texto);
        assert_eq!(segs[1].rect.x, 36.0);
        assert_eq!(segs[1].rect.ancho, 134.0);
    }

    #[test]
    fn pintor_toggle_encendido_emite_marca() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_toggle(true, false)],
            avisos: vec![],
        };
        let segs = pintar_documento(&doc, &colocado_toggle(), &MedidaImagenNula);
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        // Marca: glifo «✓» sobre la caja, oscuro.
        assert_eq!(segs[1].modo, ModoPintado::Texto);
        assert_eq!(segs[1].rect, RectColocado { x: 10.0, y: 20.0, ancho: 20.0, alto: 20.0 });
        assert_eq!(segs[1].color, [0.12, 0.12, 0.12, 1.0]);
        assert_eq!(
            segs[1].texto.as_ref().unwrap().0,
            "\u{2713}"
        );
        assert_eq!(segs[2].modo, ModoPintado::Texto);
    }

    #[test]
    fn pintor_toggle_con_imagen_tinte_en_caja_no_en_fila() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_toggle(false, true)],
            avisos: vec![],
        };
        let segs = pintar_documento(&doc, &colocado_toggle(), &MedidaImagenNula);
        // Sin fondo a tamaño completo (el tinte rojo es de la caja):
        // caja roja + etiqueta.
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].rect.ancho, 20.0);
        assert_eq!(segs[0].color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(segs[1].modo, ModoPintado::Texto);
    }

    fn nodo_slider(valor: f32, direccion: &str) -> NodoDocumento {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Slider;
        nodo.slider = Some(UISliderData {
            value: valor,
            direction: direccion.to_string(),
            ..UISliderData::default()
        });
        nodo
    }

    fn colocado_slider(rect: RectColocado) -> DocumentoColocado {
        DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        }
    }

    #[test]
    fn pintor_slider_medio_emite_relleno_y_asa() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_slider(0.5, "LeftToRight")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 20.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        // Sin fondo (sin imagen ni background_color): relleno + asa.
        assert_eq!(segs.len(), 2);
        // Relleno: del borde izquierdo al centro del asa (90).
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 20.0, ancho: 80.0, alto: 20.0 });
        assert_eq!(segs[0].color, [0.2, 0.7, 0.3, 1.0]);
        // Asa: cuadrado 20×20 centrado en (90, 30).
        assert_eq!(segs[1].modo, ModoPintado::Color);
        assert_eq!(segs[1].rect, RectColocado { x: 80.0, y: 20.0, ancho: 20.0, alto: 20.0 });
        assert_eq!(segs[1].color, [0.95, 0.95, 0.95, 1.0]);
    }

    #[test]
    fn pintor_slider_cero_relleno_hasta_centro_del_asa() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_slider(0.0, "LeftToRight")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 20.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // El asa queda en el borde inicial (centro 20) y el relleno
        // llega hasta su centro: 10 px.
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 20.0, ancho: 10.0, alto: 20.0 });
        assert_eq!(segs[1].rect, RectColocado { x: 10.0, y: 20.0, ancho: 20.0, alto: 20.0 });
    }

    #[test]
    fn pintor_slider_vertical_abajo_arriba() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_slider(0.25, "BottomToTop")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 20.0, alto: 160.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // Valor 0.25 desde abajo: el asa queda en y=140 (centro) y el
        // relleno va de ahí al borde inferior (40 px).
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 140.0, ancho: 20.0, alto: 40.0 });
        assert_eq!(segs[1].rect, RectColocado { x: 10.0, y: 130.0, ancho: 20.0, alto: 20.0 });
    }

    fn nodo_scrollbar(valor: f32, tamano: f32, direccion: &str) -> NodoDocumento {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Scrollbar;
        nodo.scrollbar = Some(UIScrollbarData {
            value: valor,
            size: tamano,
            direction: direccion.to_string(),
            ..UIScrollbarData::default()
        });
        nodo
    }

    #[test]
    fn pintor_scrollbar_horizontal_asa_a_la_izquierda() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_scrollbar(0.0, 0.25, "LeftToRight")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 20.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        // Sin fondo (sin imagen): solo el asa, 40 px a la izquierda.
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 20.0, ancho: 40.0, alto: 20.0 });
        assert_eq!(segs[0].color, [0.9, 0.9, 0.9, 1.0]);
    }

    #[test]
    fn pintor_scrollbar_vertical_abajo_arriba_asa_abajo() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_scrollbar(0.0, 0.25, "BottomToTop")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 20.0, alto: 160.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        assert_eq!(segs.len(), 1);
        // Valor 0 desde abajo: el asa (40 px) queda en el borde inferior.
        assert_eq!(segs[0].rect, RectColocado { x: 10.0, y: 140.0, ancho: 20.0, alto: 40.0 });
    }

    #[test]
    fn pintor_scrollbar_valor_medio_asa_centrada() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_scrollbar(0.5, 0.2, "LeftToRight")],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 20.0 };
        let segs = pintar_documento(&doc, &colocado_slider(rect), &MedidaImagenNula);
        assert_eq!(segs.len(), 1);
        // Inicio del asa = 0.5*0.8*160 = 64 → x = 74, largo 32.
        assert_eq!(segs[0].rect, RectColocado { x: 74.0, y: 20.0, ancho: 32.0, alto: 20.0 });
    }

    fn nodo_dropdown(opciones: &[&str], valor: i32) -> NodoDocumento {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Dropdown;
        nodo.dropdown = Some(UIDropdownData {
            options: opciones.iter().map(|s| s.to_string()).collect(),
            value: valor,
        });
        nodo.texto = Some(glass_core::scene::UITextData {
            text: String::new(),
            ..Default::default()
        });
        nodo
    }

    fn colocado_dropdown(rect: RectColocado, caption: &str) -> DocumentoColocado {
        DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto { celdas: vec![], texto_visible: caption.into() },
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        }
    }

    #[test]
    fn pintor_dropdown_caption_y_flecha() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_dropdown(&["Rojo", "Verde", "Azul"], 1)],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 30.0 };
        let segs = pintar_documento(&doc, &colocado_dropdown(rect, "Verde"), &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // Caption: todo el rect menos 6 px a la izquierda y 22 px de
        // flecha a la derecha.
        assert_eq!(segs[0].modo, ModoPintado::Texto);
        assert_eq!(segs[0].rect, RectColocado { x: 16.0, y: 20.0, ancho: 132.0, alto: 30.0 });
        let (texto, _, _, _, _, _, _) = segs[0].texto.as_ref().unwrap();
        assert_eq!(texto, "Verde");
        // Flecha «▾» en los últimos 22 px.
        assert_eq!(segs[1].modo, ModoPintado::Texto);
        assert_eq!(segs[1].rect, RectColocado { x: 148.0, y: 20.0, ancho: 16.0, alto: 30.0 });
        let (texto, _, _, _, _, _, _) = segs[1].texto.as_ref().unwrap();
        assert_eq!(texto, "\u{25be}");
    }

    #[test]
    fn pintor_dropdown_sin_caption_no_emite_texto() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_dropdown(&[], 0)],
            avisos: vec![],
        };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 30.0 };
        let segs = pintar_documento(&doc, &colocado_dropdown(rect, ""), &MedidaImagenNula);
        assert!(segs.is_empty());
    }

    /// Helper: nodo Texto con el texto visible dado.
    fn nodo_texto_shadow(texto: &str) -> NodoDocumento {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Texto;
        nodo.texto = Some(glass_core::scene::UITextData {
            text: texto.into(),
            ..Default::default()
        });
        nodo
    }

    fn colocado_texto(rect: RectColocado, visible: &str) -> DocumentoColocado {
        DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto { celdas: vec![], texto_visible: visible.into() },
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        }
    }

    #[test]
    fn pintor_shadow_texto_una_copia_desplazada() {
        let mut nodo = nodo_texto_shadow("SOMBRA");
        nodo.shadow = Some(UIShadowData {
            effect_color: [1.0, 0.0, 0.0, 1.0],
            effect_distance: [12.0, -12.0],
        });
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 30.0 };
        let segs = pintar_documento(&doc, &colocado_texto(rect, "SOMBRA"), &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // La copia va ANTES del texto real, desplazada (12, 12) en
        // pantalla (la distancia (12,−12) es convención Unity, Y arriba).
        assert_eq!(segs[0].modo, ModoPintado::Texto);
        assert_eq!(segs[0].rect, RectColocado { x: 22.0, y: 32.0, ancho: 160.0, alto: 30.0 });
        assert_eq!(segs[0].color, [1.0, 0.0, 0.0, 1.0]);
        let (texto, _, _, _, _, _, _) = segs[0].texto.as_ref().unwrap();
        assert_eq!(texto, "SOMBRA");
        // El texto real, intacto y detrás de nada (es el último).
        assert_eq!(segs[1].modo, ModoPintado::Texto);
        assert_eq!(segs[1].rect, rect);
        assert_eq!(segs[1].color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn pintor_outline_texto_cuatro_copias_diagonales() {
        let mut nodo = nodo_texto_shadow("CONTORNO");
        nodo.outline = Some(UIOutlineData {
            effect_color: [1.0, 0.0, 0.0, 1.0],
            effect_distance: [4.0, -4.0],
            use_graphic_alpha: true,
        });
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 30.0 };
        let segs = pintar_documento(&doc, &colocado_texto(rect, "CONTORNO"), &MedidaImagenNula);
        assert_eq!(segs.len(), 5);
        // Las 4 diagonales en pantalla, antes del texto real.
        let esperados = [
            (14.0, 24.0),
            (6.0, 24.0),
            (14.0, 16.0),
            (6.0, 16.0),
        ];
        for (i, (x, y)) in esperados.iter().enumerate() {
            assert_eq!(segs[i].modo, ModoPintado::Texto);
            assert_eq!(segs[i].rect.x, *x);
            assert_eq!(segs[i].rect.y, *y);
            assert_eq!(segs[i].color, [1.0, 0.0, 0.0, 1.0]);
        }
        assert_eq!(segs[4].modo, ModoPintado::Texto);
        assert_eq!(segs[4].rect, rect);
    }

    #[test]
    fn pintor_outline_usa_alfa_del_grafico() {
        // Texto semitransparente (alfa 0.5): con use_graphic_alpha la
        // copia hereda ese alfa (0.5 × 1.0 del efecto); sin él, el
        // efecto va con su alfa tal cual.
        let mut nodo = nodo_texto_shadow("A");
        nodo.texto = Some(glass_core::scene::UITextData {
            text: "A".into(),
            color: [1.0, 1.0, 1.0, 0.5],
            ..Default::default()
        });
        nodo.outline = Some(UIOutlineData {
            effect_color: [1.0, 0.0, 0.0, 1.0],
            effect_distance: [4.0, -4.0],
            use_graphic_alpha: true,
        });
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 160.0, alto: 30.0 };
        let segs = pintar_documento(&doc, &colocado_texto(rect, "A"), &MedidaImagenNula);
        assert_eq!(segs.len(), 5);
        assert_eq!(segs[0].color, [0.5, 0.0, 0.0, 0.5]);
        // El texto real conserva su alfa 0.5.
        assert_eq!(segs[4].color, [0.5, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn pintor_shadow_imagen_copia_sprite() {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Imagen;
        nodo.imagen = Some(UIImageData {
            sprite: "test.png".into(),
            color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        });
        nodo.shadow = Some(UIShadowData {
            effect_color: [0.0, 0.0, 0.0, 0.8],
            effect_distance: [10.0, -10.0],
        });
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 90.0, alto: 90.0 };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Imagen);
        assert_eq!(segs[0].rect, RectColocado { x: 20.0, y: 30.0, ancho: 90.0, alto: 90.0 });
        assert_eq!(segs[0].color, [0.0, 0.0, 0.0, 0.8]);
        assert_eq!(segs[0].sprite.as_deref(), Some("test.png"));
        assert_eq!(segs[1].modo, ModoPintado::Imagen);
        assert_eq!(segs[1].rect, rect);
    }

    #[test]
    fn pintor_shadow_panel_sin_graphic_copia_fondo() {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.shadow = Some(UIShadowData {
            effect_color: [0.0, 0.0, 0.0, 0.5],
            effect_distance: [5.0, -5.0],
        });
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 100.0, alto: 50.0 };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps {
                    background_color: Some([0.2, 0.6, 0.9, 1.0]),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].rect, RectColocado { x: 15.0, y: 25.0, ancho: 100.0, alto: 50.0 });
        assert_eq!(segs[0].color, [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(segs[1].modo, ModoPintado::Color);
        assert_eq!(segs[1].rect, rect);
    }

    #[test]
    fn pintor_shadow_sin_segmentos_graficos_no_emite() {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.shadow = Some(UIShadowData::default());
        let doc = Documento { canvas_raiz: 0, nodos: vec![nodo], avisos: vec![] };
        let rect = RectColocado { x: 10.0, y: 20.0, ancho: 100.0, alto: 50.0 };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect,
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert!(segs.is_empty());
    }

    #[test]
    fn pintor_texto_lleva_negrita_y_cursiva_del_dato() {
        let mut nodo = nodo_base(1, None, vec![]);
        nodo.graphic = TipoGraphic::Texto;
        nodo.texto = Some(glass_core::scene::UITextData {
            text: "Hola".into(),
            bold: true,
            italic: true,
            ..Default::default()
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 1,
                rect: RectColocado { x: 10.0, y: 20.0, ancho: 200.0, alto: 40.0 },
                estilos: StyleProps::default(),
                mapa_texto: MapaTexto {
                    celdas: vec![],
                    texto_visible: "Hola".into(),
                },
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].modo, ModoPintado::Texto);
        let (texto, _, _, _, _, bold, italic) = segs[0].texto.as_ref().unwrap();
        assert_eq!(texto, "Hola");
        assert!(*bold);
        assert!(*italic);
    }

    #[test]
    fn pintor_degradado_tres_paradas_subdivide() {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nodo_base(10, None, vec![])],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0, entidad: 10,
                rect: RectColocado { x: 0.0, y: 0.0, ancho: 100.0, alto: 50.0 },
                estilos: StyleProps {
                    background_gradient: Some((90.0, vec![
                        [1.0, 0.0, 0.0, 1.0],
                        [0.0, 1.0, 0.0, 1.0],
                        [0.0, 0.0, 1.0, 1.0],
                    ])),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 2);
        // Banda 0: t0=0, t1=0.5, rojo → verde.
        assert_eq!(segs[0].modo, ModoPintado::Degradado);
        let d0 = segs[0].degradado.unwrap();
        assert!((d0.0 - 90.0).abs() < 0.001); // ángulo
        assert!((d0.1 - 0.0).abs() < 0.001);  // t0
        assert!((d0.2 - 0.5).abs() < 0.001);  // t1
        assert_eq!(d0.3, [1.0, 0.0, 0.0, 1.0]); // c0 rojo premul (a=1)
        assert_eq!(d0.4, [0.0, 1.0, 0.0, 1.0]); // c1 verde
        // Banda 1: t0=0.5, t1=1.0, verde → azul.
        let d1 = segs[1].degradado.unwrap();
        assert!((d1.1 - 0.5).abs() < 0.001);
        assert!((d1.2 - 1.0).abs() < 0.001);
        assert_eq!(d1.3, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(d1.4, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn pintor_imagen_sin_sprite_color_semitransparente_premultiplica() {
        // H-P2b-3 (caso B2): una imagen sin sprite pinta su color como
        // fondo (capa_componente); con alfa 0.5 el segmento debe salir
        // premultiplicado [0.5, 0, 0, 0.5], no opaco.
        let n0 = nodo_base(20, None, vec![]);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![n0],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 20,
                rect: RectColocado { x: 10.0, y: 10.0, ancho: 80.0, alto: 60.0 },
                estilos: StyleProps {
                    background_color: Some([1.0, 0.0, 0.0, 0.5]),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 1, "solo el fondo del color semitransparente");
        assert_eq!(segs[0].color, [0.5, 0.0, 0.0, 0.5]);
    }

    #[test]
    fn pintor_sombra_antes_que_fondo_y_opacity_cero_no_emite() {
        let n0 = nodo_base(20, None, vec![]);
        // Nodo con sombra + fondo.
        let n1 = nodo_base(21, None, vec![]);
        // Nodo con opacity 0.
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![n0, n1],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 20,
                    rect: RectColocado { x: 10.0, y: 10.0, ancho: 80.0, alto: 60.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        box_shadow: Some(Sombra {
                            dx: 4.0, dy: 4.0, desenfoque: 8.0,
                            color: [0.0, 0.0, 0.0, 0.5],
                        }),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 21,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 50.0, alto: 50.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        opacity: Some(0.0),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        // Solo el nodo 20 emite: sombra + fondo = 2 segmentos.
        // El nodo 21 con opacity 0 no emite nada.
        assert_eq!(segs.len(), 2);
        // Segmento 0 = Sombra.
        assert_eq!(segs[0].modo, ModoPintado::Sombra);
        assert_eq!(segs[0].rect.x, 14.0); // 10 + 4
        assert_eq!(segs[0].rect.y, 14.0); // 10 + 4
        assert_eq!(segs[0].desenfoque, 8.0);
        // Color premultiplicado: [0*0.5, 0*0.5, 0*0.5, 0.5]
        assert_eq!(segs[0].color, [0.0, 0.0, 0.0, 0.5]);
        // Segmento 1 = Color blanco.
        assert_eq!(segs[1].modo, ModoPintado::Color);
        assert_eq!(segs[1].color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn pintor_capa_superior_al_final_sin_clip() {
        // Canvas raíz (idx 0) con 3 hijos: A (idx 1), B (idx 2 hijo de A), C (idx 3).
        // A tiene overflow hidden; B es hijo normal de A; C tiene override_sorting.
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1, 3]),       // raíz
                {
                    let n = nodo_base(101, Some(0), vec![2]); // A
                    n
                },
                nodo_base(102, Some(1), vec![]),         // B hijo de A
                nodo_base(103, Some(0), vec![]),         // C capa superior
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 500.0, alto: 500.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 10.0, y: 10.0, ancho: 200.0, alto: 200.0 },
                    estilos: StyleProps {
                        overflow: Some("hidden".to_string()),
                        background_color: Some([0.5, 0.5, 0.5, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 20.0, y: 20.0, ancho: 50.0, alto: 50.0 },
                    estilos: StyleProps {
                        background_color: Some([0.0, 1.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 3, entidad: 103,
                    rect: RectColocado { x: 15.0, y: 15.0, ancho: 60.0, alto: 60.0 },
                    estilos: StyleProps {
                        override_sorting: Some(true),
                        sort_order: Some(5),
                        background_color: Some([0.0, 0.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        // A emite fondo, B emite fondo con clip, C emite fondo al final.
        // Raíz no tiene fondo → 0 segmentos de raíz.
        assert_eq!(segs.len(), 3);
        // B (entidad 102) debe tener clip = rect de A.
        let seg_b = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_b.clip.is_some());
        let (cr, _soft) = seg_b.clip.unwrap();
        assert_eq!(cr, [10.0, 10.0, 200.0, 200.0]);
        // C (entidad 103) es el último segmento y sin clip.
        let ultimo = &segs[segs.len() - 1];
        assert_eq!(ultimo.entidad, 103);
        assert!(ultimo.clip.is_none());
        assert!(ultimo.capa_superior);
    }

    #[test]
    fn pintor_clip_redondeado_lleva_radios_del_ancestro() {
        // Spike M3 (V5c): panel con overflow:hidden y border-radius 60,
        // hijo rojo que sobresale por la derecha. El segmento del hijo
        // debe llevar el rect del panel como clip y sus radios [60;4].
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),            // raíz
                nodo_base(101, Some(0), vec![2]),         // panel
                nodo_base(102, Some(1), vec![]),          // hijo
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        overflow: Some("hidden".to_string()),
                        border_radius: Some([60.0; 4]),
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 200.0, y: 160.0, ancho: 600.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_hijo.clip.is_some());
        let (cr, _soft) = seg_hijo.clip.unwrap();
        assert_eq!(cr, [100.0, 100.0, 600.0, 400.0]);
        assert_eq!(seg_hijo.clip_radios, [60.0; 4]);
        // El panel no lleva clip (su padre no recorta).
        let seg_panel = segs.iter().find(|s| s.entidad == 101).unwrap();
        assert!(seg_panel.clip.is_none());
        assert_eq!(seg_panel.clip_radios, [0.0; 4]);
    }

    #[test]
    fn pintor_mascara_recorta_descendientes_y_encoge_padding() {
        // V5c (M1+M5): máscara con padding [10,5,10,5] y softness 2.5.
        // El hijo lleva el rect de la máscara encogido y softness 2.5;
        // la propia máscara NO lleva clip (recorta solo descendientes).
        // Escala del canvas = 1.0 (nodo_base no marca canvas raíz).
        let mut mascara = nodo_base(101, Some(0), vec![2]);
        mascara.rect_mask2d = Some(RectMask2DData {
            padding: [10.0, 5.0, 10.0, 5.0],
            softness: 2.5,
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]), // raíz
                mascara,                        // máscara
                nodo_base(102, Some(1), vec![]), // hijo
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 200.0, y: 160.0, ancho: 600.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_hijo.clip.is_some());
        let (cr, soft) = seg_hijo.clip.unwrap();
        assert_eq!(cr, [110.0, 105.0, 580.0, 390.0]);
        assert_eq!(soft, 2.5);
        let seg_mascara = segs.iter().find(|s| s.entidad == 101).unwrap();
        assert!(seg_mascara.clip.is_none());
    }

    #[test]
    fn pintor_mascara_padding_escala_con_canvas() {
        // V5d (pez DeepSeek m4): el padding de RectMask2D se autoriza en px
        // de canvas y se escala por el factor del canvas. Con referencia
        // 1920x1080 y viewport 1280x720 (s=2/3), padding [30,15,30,15]
        // encoge [100,100,600,400] a [120,110,560,380]. La softness es px
        // de pantalla y NO se escala (sigue 2.5).
        let mut raiz = nodo_base(100, None, vec![1]);
        raiz.es_canvas_raiz = true;
        raiz.canvas = Some(CanvasData::default()); // 1920x1080, match 0.5
        let mut mascara = nodo_base(101, Some(0), vec![2]);
        mascara.rect_mask2d = Some(RectMask2DData {
            padding: [30.0, 15.0, 30.0, 15.0],
            softness: 2.5,
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                raiz,
                mascara,
                nodo_base(102, Some(1), vec![]),
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 200.0, y: 160.0, ancho: 600.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_hijo.clip.is_some());
        let (cr, soft) = seg_hijo.clip.unwrap();
        assert_eq!(cr, [120.0, 110.0, 560.0, 380.0]);
        assert_eq!(soft, 2.5);
    }

    #[test]
    fn pintor_mascara_y_css_se_intersectan() {
        // V5c (A6): ancestro CSS overflow:hidden [50,50,700,500] + máscara
        // [100,100,600,400] padding 0 softness 3.0. El clip del hijo es
        // la intersección [100,100,600,400] y la softness es la de la
        // máscara (la más interna).
        let mut mascara = nodo_base(102, Some(1), vec![3]);
        mascara.rect_mask2d = Some(RectMask2DData {
            padding: [0.0; 4],
            softness: 3.0,
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),       // raíz
                nodo_base(101, Some(0), vec![2]),    // panel CSS
                mascara,                             // máscara
                nodo_base(103, Some(2), vec![]),     // hijo
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 50.0, y: 50.0, ancho: 700.0, alto: 500.0 },
                    estilos: StyleProps {
                        overflow: Some("hidden".to_string()),
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 3, entidad: 103,
                    rect: RectColocado { x: 200.0, y: 160.0, ancho: 600.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        let seg_hijo = segs.iter().find(|s| s.entidad == 103).unwrap();
        assert!(seg_hijo.clip.is_some());
        let (cr, soft) = seg_hijo.clip.unwrap();
        assert_eq!(cr, [100.0, 100.0, 600.0, 400.0]);
        assert_eq!(soft, 3.0);
    }

    #[test]
    fn pintor_capa_superior_rompe_mascara() {
        // V5c (A6): máscara en la raíz, capa superior en medio, hijo
        // debajo de la capa superior → el hijo NO lleva clip de la máscara.
        let mut mascara = nodo_base(101, Some(0), vec![2]);
        mascara.rect_mask2d = Some(RectMask2DData {
            padding: [0.0; 4],
            softness: 1.0,
        });
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),       // raíz
                mascara,                             // máscara
                nodo_base(102, Some(1), vec![3]),    // capa superior
                nodo_base(103, Some(2), vec![]),     // hijo
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 600.0, alto: 400.0 },
                    estilos: StyleProps {
                        override_sorting: Some(true),
                        background_color: Some([0.0, 0.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 3, entidad: 103,
                    rect: RectColocado { x: 200.0, y: 160.0, ancho: 600.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        let seg_hijo = segs.iter().find(|s| s.entidad == 103).unwrap();
        assert!(seg_hijo.clip.is_none());
    }

    /// Medidor de prueba: solo el sprite del círculo existe (160×160).
    struct MedidaCirculo;
    impl MedidaImagen for MedidaCirculo {
        fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
            if sprite == "textures/circulo.png" {
                Some((160.0, 160.0))
            } else {
                None
            }
        }
    }

    /// Nodo Mask 101 con el sprite dado ("" = sin sprite) y el flag
    /// de mostrar gráfico dado.
    fn nodo_mascara(sprite: &str, mostrar: bool) -> NodoDocumento {
        let mut n = nodo_base(101, Some(0), vec![2]);
        n.mask = Some(UIMaskData {
            show_mask_graphic: mostrar,
        });
        if !sprite.is_empty() {
            n.imagen = Some(UIImageData {
                sprite: sprite.into(),
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                ..Default::default()
            });
            n.graphic = TipoGraphic::Imagen;
        }
        n
    }

    /// Escena mínima para Mask: raíz 100, máscara 101 [100,100,160,160]
    /// con hijo 102 [80,80,200,200] (fondo rojo, más grande que la
    /// máscara a propósito).
    fn doc_con_mascara(mascara: NodoDocumento) -> (Documento, DocumentoColocado) {
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),
                mascara,
                nodo_base(102, Some(1), vec![]),
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 160.0, alto: 160.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 80.0, y: 80.0, ancho: 200.0, alto: 200.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        (doc, colocado)
    }

    #[test]
    fn pintor_mask_alfa_en_hijo_con_sprite() {
        // Paquete 12: Mask con sprite resoluble → el hijo lleva la
        // máscara alfa (rect de la máscara + sprite + uv); la propia
        // máscara NO se recorta a sí misma.
        let (doc, colocado) =
            doc_con_mascara(nodo_mascara("textures/circulo.png", true));
        let segs = pintar_documento(&doc, &colocado, &MedidaCirculo);
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        let m = seg_hijo.mascara.as_ref().expect("el hijo lleva máscara");
        assert_eq!(m.rect, [100.0, 100.0, 160.0, 160.0]);
        assert_eq!(m.sprite, "textures/circulo.png");
        assert_eq!(m.uv_rect, [0.0, 0.0, 1.0, 1.0]);
        // Con alfa no hay clip rectangular añadido.
        assert!(seg_hijo.clip.is_none());
        let seg_mascara = segs.iter().find(|s| s.entidad == 101).unwrap();
        assert!(seg_mascara.mascara.is_none());
    }

    #[test]
    fn pintor_mask_sin_sprite_recorta_por_rect() {
        // Paquete 12: Mask sin sprite → el hijo lleva clip = rect de
        // la máscara (como RectMask2D sin padding) y ninguna alfa.
        let (doc, colocado) = doc_con_mascara(nodo_mascara("", true));
        let segs = pintar_documento(&doc, &colocado, &MedidaCirculo);
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_hijo.mascara.is_none());
        assert!(seg_hijo.clip.is_some());
        let (cr, soft) = seg_hijo.clip.unwrap();
        assert_eq!(cr, [100.0, 100.0, 160.0, 160.0]);
        assert_eq!(soft, 1.0);
    }

    #[test]
    fn pintor_mask_show_false_oculta_grafico_propio() {
        // Paquete 12: con show_mask_graphic=false la máscara no emite
        // sus propios segmentos gráficos (ni fondo ni imagen); el hijo
        // sigue recortado por la alfa.
        let (doc, colocado) =
            doc_con_mascara(nodo_mascara("textures/circulo.png", false));
        let segs = pintar_documento(&doc, &colocado, &MedidaCirculo);
        assert!(segs.iter().find(|s| s.entidad == 101).is_none());
        let seg_hijo = segs.iter().find(|s| s.entidad == 102).unwrap();
        assert!(seg_hijo.mascara.is_some());
    }

    #[test]
    fn pintor_mask_anidada_gana_la_mas_cercana() {
        // Paquete 12: dos Mask anidadas con el mismo sprite; el hijo
        // lleva el rect de la más cercana (la interior), no el de la
        // exterior.
        let mut exterior = nodo_mascara("textures/circulo.png", true);
        exterior.hijos = vec![2];
        let mut interior = nodo_base(102, Some(1), vec![3]);
        interior.mask = Some(UIMaskData {
            show_mask_graphic: true,
        });
        interior.imagen = Some(UIImageData {
            sprite: "textures/circulo.png".into(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        });
        interior.graphic = TipoGraphic::Imagen;
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),
                exterior,
                interior,
                nodo_base(103, Some(2), vec![]),
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 400.0, alto: 400.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 100.0, y: 100.0, ancho: 160.0, alto: 160.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 3, entidad: 103,
                    rect: RectColocado { x: 80.0, y: 80.0, ancho: 200.0, alto: 200.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaCirculo);
        let seg_hijo = segs.iter().find(|s| s.entidad == 103).unwrap();
        let m = seg_hijo.mascara.as_ref().expect("el hijo lleva máscara");
        assert_eq!(m.rect, [100.0, 100.0, 160.0, 160.0]);
    }

    #[test]
    fn pintor_interseccion_vacia_descarta_el_nodo() {
        // V5d (pez DeepSeek M1): dos ancestros con overflow:hidden cuyos
        // rects NO se intersectan ([50,50,200,200] y [400,400,200,200]).
        // El clip del hijo es de tamaño cero y el pintor lo descarta: no
        // emite ningún segmento para él (antes del arreglo del spike, el
        // hijo quedaba sin clip y se pintaba entero).
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![
                nodo_base(100, None, vec![1]),       // raíz
                nodo_base(101, Some(0), vec![2]),    // panel A
                nodo_base(102, Some(1), vec![3]),    // panel B
                nodo_base(103, Some(2), vec![]),     // hijo
            ],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![
                NodoColocado {
                    nodo: 0, entidad: 100,
                    rect: RectColocado { x: 0.0, y: 0.0, ancho: 1280.0, alto: 720.0 },
                    estilos: StyleProps { ..Default::default() },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 1, entidad: 101,
                    rect: RectColocado { x: 50.0, y: 50.0, ancho: 200.0, alto: 200.0 },
                    estilos: StyleProps {
                        overflow: Some("hidden".to_string()),
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 2, entidad: 102,
                    rect: RectColocado { x: 400.0, y: 400.0, ancho: 200.0, alto: 200.0 },
                    estilos: StyleProps {
                        overflow: Some("hidden".to_string()),
                        background_color: Some([1.0, 1.0, 1.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
                NodoColocado {
                    nodo: 3, entidad: 103,
                    rect: RectColocado { x: 450.0, y: 450.0, ancho: 100.0, alto: 100.0 },
                    estilos: StyleProps {
                        background_color: Some([1.0, 0.0, 0.0, 1.0]),
                        ..Default::default()
                    },
                    mapa_texto: MapaTexto::default(),
                    estado: EstadoPseudo::default(),
                    color_boton: None},
            ],
        };
        assert_eq!(
            clip_para_nodo(&doc, &colocado, 3, &MedidaImagenNula),
            Some(([0.0; 4], [0.0; 4], 1.0))
        );
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert!(segs.iter().find(|s| s.entidad == 103).is_none());
    }

    #[test]
    fn pintor_preserve_aspect_encaja_sin_deformar() {
        // Medidor de prueba que devuelve 400×400 para el sprite dado.
        struct MedidaPrueba;
        impl MedidaImagen for MedidaPrueba {
            fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
                if sprite == "textures/cuadro.png" {
                    Some((400.0, 400.0))
                } else {
                    None
                }
            }
        }

        let mut nd = nodo_base(50, None, vec![]);
        nd.graphic = TipoGraphic::Imagen;
        nd.imagen = Some(UIImageData {
            sprite: "textures/cuadro.png".to_string(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
            preserve_aspect: true,
            image_type: "Simple".to_string(),
            border: [0.0; 4],
            fill_amount: 1.0,
            fill_method: "Horizontal".to_string(),
            fill_origin: 0,
            style_extra: String::new(),
            raycast_target: false,
        });

        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nd.clone()],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0, entidad: 50,
                rect: RectColocado { x: 0.0, y: 0.0, ancho: 200.0, alto: 100.0 },
                estilos: StyleProps { ..Default::default() },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };

        // Con medidor que devuelve tamaño → letterbox.
        let segs = pintar_documento(&doc, &colocado, &MedidaPrueba);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].modo, ModoPintado::Imagen);
        // escala = min(200/400, 100/400) = 0.25; tamaño = 100×100; centrado x=50.
        assert_eq!(segs[0].rect.x, 50.0);
        assert_eq!(segs[0].rect.y, 0.0);
        assert_eq!(segs[0].rect.ancho, 100.0);
        assert_eq!(segs[0].rect.alto, 100.0);

        // Con MedidaImagenNula → rect completo.
        let segs2 = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs2.len(), 1);
        assert_eq!(segs2[0].rect.ancho, 200.0);
        assert_eq!(segs2[0].rect.alto, 100.0);
    }

    fn img_finos(sprite: &str) -> UIImageData {
        UIImageData {
            sprite: sprite.to_string(),
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        }
    }

    fn rect_prueba(x: f32, y: f32, w: f32, h: f32) -> RectColocado {
        RectColocado {
            x,
            y,
            ancho: w,
            alto: h,
        }
    }

    #[test]
    fn dividir_imagen_simple_devuelve_una_pieza() {
        let img = img_finos("textures/checker.png");
        let piezas = dividir_imagen(rect_prueba(10.0, 20.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0.x, 10.0);
        assert_eq!(piezas[0].0.ancho, 90.0);
        assert_eq!(piezas[0].1, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn dividir_imagen_sliced_nueve_piezas_esquinas_fijas() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Sliced".to_string();
        img.border = [32.0, 32.0, 32.0, 32.0];
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 9);
        // Esquina superior-izquierda: 32 ref fijos (borde en px, 1 ref/px).
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 32.0, 32.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 0.25, 0.25]);
        // Esquina superior-derecha.
        assert_eq!(piezas[2].0, rect_prueba(58.0, 0.0, 32.0, 32.0));
        assert_eq!(piezas[2].1, [0.75, 0.0, 0.25, 0.25]);
        // Centro: 26x26 ref, UV central.
        assert_eq!(piezas[4].0, rect_prueba(32.0, 32.0, 26.0, 26.0));
        assert_eq!(piezas[4].1, [0.25, 0.25, 0.5, 0.5]);
        // Esquina inferior-derecha.
        assert_eq!(piezas[8].0, rect_prueba(58.0, 58.0, 32.0, 32.0));
        assert_eq!(piezas[8].1, [0.75, 0.75, 0.25, 0.25]);
    }

    #[test]
    fn dividir_imagen_sliced_escala_reduce_la_esquina_sin_reescalar() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Sliced".to_string();
        img.border = [32.0, 32.0, 32.0, 32.0];
        // Rect 45x45 a escala 0.5 (90 ref en pantalla): la esquina es
        // 32 * 0.5 = 16 y NO se dispara el reescalado (32 < 45).
        // Sin el factor, 32 + 32 > 45 reescalaba la esquina a 22.5.
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 45.0, 45.0), Some((128.0, 128.0)), &img, 0.5);
        assert_eq!(piezas.len(), 9);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 16.0, 16.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 0.25, 0.25]);
        assert_eq!(piezas[4].0, rect_prueba(16.0, 16.0, 13.0, 13.0));
    }

    #[test]
    fn dividir_imagen_sliced_rect_pequeno_reescala_bordes() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Sliced".to_string();
        img.border = [32.0, 32.0, 32.0, 32.0];
        // Rect 30x30 < 32+32: las esquinas se reescalan a 15 ref y el
        // centro y los bordes quedan a cero (solo 4 piezas).
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 30.0, 30.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 4);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 15.0, 15.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 0.25, 0.25]);
        assert_eq!(piezas[3].0, rect_prueba(15.0, 15.0, 15.0, 15.0));
    }

    #[test]
    fn dividir_imagen_sliced_borde_mayor_que_textura_se_reescala() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Sliced".to_string();
        img.border = [100.0, 100.0, 100.0, 100.0];
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        // 100+100 > 128: se reescala a 64 por lado; el centro y los bordes
        // quedan a cero y solo sobreviven las 4 esquinas.
        assert_eq!(piezas.len(), 4);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 45.0, 45.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(piezas[3].0, rect_prueba(45.0, 45.0, 45.0, 45.0));
        assert_eq!(piezas[3].1, [0.5, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn dividir_imagen_tiled_repite_la_textura() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Tiled".to_string();
        // Rect 256x256, textura 128: 2x2 baldosas con UV entera.
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 256.0, 256.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 4);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 128.0, 128.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(piezas[3].0, rect_prueba(128.0, 128.0, 128.0, 128.0));
        // Rect 200x200: 2x2 baldosas, las de borde recortadas (72/128).
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 200.0, 200.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 4);
        assert_eq!(piezas[1].0, rect_prueba(128.0, 0.0, 72.0, 128.0));
        assert!((piezas[1].1[2] - 0.5625).abs() < 1e-6);
        assert_eq!(piezas[3].0, rect_prueba(128.0, 128.0, 72.0, 72.0));
    }

    #[test]
    fn dividir_imagen_filled_horizontal_mitad() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Filled".to_string();
        img.fill_amount = 0.5;
        img.fill_method = "Horizontal".to_string();
        img.fill_origin = 0;
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 45.0, 90.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 0.5, 1.0]);
        // Origen Derecha: la mitad pintada queda a la derecha.
        img.fill_origin = 1;
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0, rect_prueba(45.0, 0.0, 45.0, 90.0));
        assert_eq!(piezas[0].1, [0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn dividir_imagen_filled_vertical_mitad() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Filled".to_string();
        img.fill_amount = 0.5;
        img.fill_method = "Vertical".to_string();
        // Origen Abajo: visible = mitad inferior (v = 0 arriba).
        img.fill_origin = 0;
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 45.0, 90.0, 45.0));
        assert_eq!(piezas[0].1, [0.0, 0.5, 1.0, 0.5]);
        // Origen Arriba: visible = mitad superior.
        img.fill_origin = 1;
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 90.0, 45.0));
        assert_eq!(piezas[0].1, [0.0, 0.0, 1.0, 0.5]);
    }

    #[test]
    fn dividir_imagen_filled_cero_no_emite_y_uno_es_simple() {
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Filled".to_string();
        img.fill_amount = 0.0;
        assert!(dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0).is_empty());
        img.fill_amount = 1.0;
        let piezas = dividir_imagen(rect_prueba(0.0, 0.0, 90.0, 90.0), Some((128.0, 128.0)), &img, 1.0);
        assert_eq!(piezas.len(), 1);
        assert_eq!(piezas[0].0, rect_prueba(0.0, 0.0, 90.0, 90.0));
    }

    #[test]
    fn pintor_imagen_sliced_emite_nueve_segmentos() {
        struct MedidaPrueba;
        impl MedidaImagen for MedidaPrueba {
            fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
                if sprite == "textures/checker.png" {
                    Some((128.0, 128.0))
                } else {
                    None
                }
            }
        }
        let mut nd = nodo_base(60, None, vec![]);
        nd.graphic = TipoGraphic::Imagen;
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Sliced".to_string();
        img.border = [32.0, 32.0, 32.0, 32.0];
        nd.imagen = Some(img);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nd],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 60,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 90.0,
                    alto: 90.0,
                },
                estilos: StyleProps {
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaPrueba);
        assert_eq!(segs.len(), 9);
        assert!(segs.iter().all(|s| s.modo == ModoPintado::Imagen));
        assert_eq!(segs[0].rect, rect_prueba(0.0, 0.0, 32.0, 32.0));
        assert_eq!(segs[0].uv_rect, [0.0, 0.0, 0.25, 0.25]);
        assert_eq!(segs[4].rect, rect_prueba(32.0, 32.0, 26.0, 26.0));
    }

    #[test]
    fn pintor_imagen_filled_parcial_no_emite_rect_de_tinte() {
        // El tinte viaja como background_color (parser.rs: capa_componente)
        // y se pinta como rect de color a tamaño completo. Con Filled
        // parcial ese rect tapaba la zona sin rellenar: solo debe quedar
        // la pieza recortada. Con Simple el rect de tinte también sobra
        // (el tinte ya va en la pieza; paquete 12: con un sprite con
        // transparencia asomaba como un cuadrado detrás del sprite):
        // solo queda la pieza (control).
        struct MedidaPrueba;
        impl MedidaImagen for MedidaPrueba {
            fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
                if sprite == "textures/checker.png" {
                    Some((128.0, 128.0))
                } else {
                    None
                }
            }
        }
        let mut nd = nodo_base(61, None, vec![]);
        nd.graphic = TipoGraphic::Imagen;
        let mut img = img_finos("textures/checker.png");
        img.image_type = "Filled".to_string();
        img.fill_amount = 0.5;
        nd.imagen = Some(img);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nd],
            avisos: vec![],
        };
        let estilos_tinte = StyleProps {
            background_color: Some([1.0, 1.0, 1.0, 1.0]),
            ..Default::default()
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 61,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 90.0,
                    alto: 90.0,
                },
                estilos: estilos_tinte.clone(),
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaPrueba);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].modo, ModoPintado::Imagen);
        assert_eq!(segs[0].rect, rect_prueba(0.0, 0.0, 45.0, 90.0));
        // Control: Simple con el mismo tinte tampoco emite el rect de
        // fondo (el tinte ya va en la pieza): solo la pieza.
        let mut nd2 = nodo_base(62, None, vec![]);
        nd2.graphic = TipoGraphic::Imagen;
        nd2.imagen = Some(img_finos("textures/checker.png"));
        let doc2 = Documento {
            canvas_raiz: 0,
            nodos: vec![nd2],
            avisos: vec![],
        };
        let colocado2 = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 62,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 90.0,
                    alto: 90.0,
                },
                estilos: estilos_tinte,
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None}],
        };
        let segs2 = pintar_documento(&doc2, &colocado2, &MedidaPrueba);
        assert_eq!(segs2.len(), 1);
        assert_eq!(segs2[0].modo, ModoPintado::Imagen);
    }

    #[test]
    fn pintor_imagen_con_sprite_y_fondo_css_si_emite_rect() {
        // El rect de fondo se conserva cuando el fondo NO es solo el
        // tinte: un background-color CSS distinto del tinte es un fondo
        // real y debe quedar detrás de las piezas (aunque el sprite
        // tenga transparencia).
        struct MedidaPrueba;
        impl MedidaImagen for MedidaPrueba {
            fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
                if sprite == "textures/checker.png" {
                    Some((128.0, 128.0))
                } else {
                    None
                }
            }
        }
        let mut nd = nodo_base(63, None, vec![]);
        nd.graphic = TipoGraphic::Imagen;
        nd.imagen = Some(img_finos("textures/checker.png"));
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nd],
            avisos: vec![],
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 63,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 90.0,
                    alto: 90.0,
                },
                estilos: StyleProps {
                    background_color: Some([0.2, 0.6, 0.9, 1.0]),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaPrueba);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].color, [0.2, 0.6, 0.9, 1.0]);
        assert_eq!(segs[1].modo, ModoPintado::Imagen);
    }

    #[test]
    fn pintor_boton_colortint_usa_color_de_estado() {
        // Botón sin graphic propio, ColorTint, estado pulsado y color
        // con fundido rojo: el fondo es el rojo, no el azul de la
        // cascada. Sin override, manda la cascada (control).
        let boton = UIButtonData {
            transition: "ColorTint".into(),
            ..UIButtonData::default()
        };
        let mut nd = nodo_base(70, None, vec![]);
        nd.boton = Some(boton);
        let doc = Documento {
            canvas_raiz: 0,
            nodos: vec![nd],
            avisos: vec![],
        };
        let estilos_fondo = StyleProps {
            background_color: Some([0.25, 0.55, 0.85, 1.0]),
            ..Default::default()
        };
        let colocado = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 70,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 200.0,
                    alto: 60.0,
                },
                estilos: estilos_fondo.clone(),
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo {
                    active: true,
                    hover: true,
                    ..EstadoPseudo::default()
                },
                color_boton: Some([0.9, 0.1, 0.1, 1.0]),
            }],
        };
        let segs = pintar_documento(&doc, &colocado, &MedidaImagenNula);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].modo, ModoPintado::Color);
        assert_eq!(segs[0].color, [0.9, 0.1, 0.1, 1.0]);
        // Control: sin override, el fondo es el azul de la cascada.
        let colocado2 = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 70,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 200.0,
                    alto: 60.0,
                },
                estilos: estilos_fondo,
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo::default(),
                color_boton: None,
            }],
        };
        let segs2 = pintar_documento(&doc, &colocado2, &MedidaImagenNula);
        assert_eq!(segs2.len(), 1);
        assert_eq!(segs2[0].modo, ModoPintado::Color);
        assert_eq!(segs2[0].color, [0.25, 0.55, 0.85, 1.0]);

        // Botón CON imagen: el tinte de la pieza es el override y el
        // fondo también (fondo + pieza, los dos rojos).
        let mut nd2 = nodo_base(71, None, vec![]);
        nd2.graphic = TipoGraphic::Imagen;
        nd2.imagen = Some(img_finos("textures/checker.png"));
        nd2.boton = Some(UIButtonData {
            transition: "ColorTint".into(),
            ..UIButtonData::default()
        });
        let doc2 = Documento {
            canvas_raiz: 0,
            nodos: vec![nd2],
            avisos: vec![],
        };
        let colocado3 = DocumentoColocado {
            nodos: vec![NodoColocado {
                nodo: 0,
                entidad: 71,
                rect: RectColocado {
                    x: 0.0,
                    y: 0.0,
                    ancho: 90.0,
                    alto: 90.0,
                },
                estilos: StyleProps {
                    background_color: Some([1.0, 1.0, 1.0, 1.0]),
                    ..Default::default()
                },
                mapa_texto: MapaTexto::default(),
                estado: EstadoPseudo {
                    hover: true,
                    ..EstadoPseudo::default()
                },
                color_boton: Some([0.9, 0.1, 0.1, 1.0]),
            }],
        };
        let segs3 = pintar_documento(&doc2, &colocado3, &MedidaImagenNula);
        assert_eq!(segs3.len(), 2);
        assert_eq!(segs3[0].modo, ModoPintado::Color);
        assert_eq!(segs3[1].modo, ModoPintado::Imagen);
        assert!(segs3.iter().all(|s| s.color == [0.9, 0.1, 0.1, 1.0]));
    }
}
