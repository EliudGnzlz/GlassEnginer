use glass_core::scene::SceneState;
use glass_core::{CameraData, EntityData};
use glass_renderer::sdf_atlas::SdfAtlas;
use glass_renderer::ui::{UiAtlasKind, UiBatch, UiSegment, MODO_BORDE, MODO_COLOR, MODO_IMAGEN, MODO_SOMBRA};
use glass_ui::pintor::{MedidaImagen, ModoPintado, Segmento};


/// Fuentes disponibles para maquetar el Canvas: la incrustada
/// («default», la DejaVu) y las cargadas de assets/fonts por
/// nombre. La app mantiene los atlas de CPU (para medir) y el
/// renderer, los pases GPU con el mismo nombre.
pub struct UiFonts<'a> {
    pub default: &'a mut SdfAtlas,
    pub named: &'a mut std::collections::HashMap<String, SdfAtlas>,
}

impl<'a> UiFonts<'a> {
    /// Atlas y tipo de segmento para un nombre de fuente:
    /// «default», vacío o desconocido → la incrustada.
    /// Devuelve el atlas mutable: maquetar puede insertar glifos
    /// nuevos (V3, presupuesto por frame).
    pub fn resolve(&mut self, name: &str) -> (&mut SdfAtlas, UiAtlasKind) {
        if name.is_empty() || name == "default" {
            return (&mut *self.default, UiAtlasKind::Font);
        }
        match self.named.get_mut(name) {
            Some(atlas) => (atlas, UiAtlasKind::FontNamed(name.to_string())),
            None => (&mut *self.default, UiAtlasKind::Font),
        }
    }
}

/// Un clic completado sobre un botón del Canvas: qué entidad es y qué
/// acción declara su `UIButtonData` (`on_click_action`, el «On Click
/// Event» del inspector).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasButtonClick {
    pub entity_id: u64,
    pub entity_name: String,
    pub action: String,
}

/// Entrada del mapa de imágenes de la escena: uv en el atlas y tamaño
/// original en píxeles (necesario para `preserve_aspect`).
#[derive(Clone, Debug)]
pub struct UiImageEntry {
    pub uv: [f32; 4],
    pub pixel_size: (u32, u32),
}

/// Sprites de la escena indexados por nombre de sprite.
pub type UiSceneImages = std::collections::HashMap<String, UiImageEntry>;

/// Recoge los sprites distintos de las entidades activas (en orden de
/// primera aparición), los decodifica desde `assets_root` y los empaqueta
/// en un atlas. Devuelve el mapa de sprites y el atlas (si hubo alguno).
pub fn build_ui_scene_images(
    scene: &SceneState,
    assets_root: &std::path::Path,
) -> (UiSceneImages, Option<glass_renderer::UiImageAtlas>) {
    let mut mapa: UiSceneImages = UiSceneImages::new();

    // 1) nombres distintos, orden determinista = orden de aparición
    let mut nombres: Vec<String> = Vec::new();
    for ent in scene.entities.iter().filter(|e| e.active) {
        if let Some(img) = &ent.ui_image {
            if !img.sprite.is_empty() && !nombres.iter().any(|n| n == &img.sprite) {
                nombres.push(img.sprite.clone());
            }
        }
    }
    if nombres.is_empty() {
        return (mapa, None);
    }

    // 2) decodificación (los fallos se registran y se saltan)
    let mut decodificadas: Vec<(String, image::RgbaImage)> = Vec::new();
    for nombre in nombres {
        let ruta = assets_root.join(&nombre);
        match image::ImageReader::open(&ruta) {
            Ok(reader) => match reader.decode() {
                Ok(dinamica) => decodificadas.push((nombre, dinamica.to_rgba8())),
                Err(e) => log::warn!("no se pudo decodificar {:?}: {}", ruta, e),
            },
            Err(e) => log::warn!("no se pudo abrir {:?}: {}", ruta, e),
        }
    }
    if decodificadas.is_empty() {
        return (mapa, None);
    }

    // 3) empaquetado en el mismo orden de primera aparición
    let refs: Vec<(u32, u32, &[u8])> = decodificadas
        .iter()
        .map(|(_, img)| (img.width(), img.height(), img.as_raw().as_slice()))
        .collect();
    match glass_renderer::pack_ui_image_atlas(&refs, 2048) {
        Some(atlas) => {
            for ((nombre, img), uv) in decodificadas.iter().zip(atlas.uvs.iter()) {
                mapa.insert(
                    nombre.clone(),
                    UiImageEntry {
                        uv: *uv,
                        pixel_size: (img.width(), img.height()),
                    },
                );
            }
            (mapa, Some(atlas))
        }
        None => (mapa, None),
    }
}

/// Calcula el clip en coordenadas locales al quad, restando el origen del rect.
fn clip_local(
    seg_clip: &Option<([f32; 4], f32)>,
    rx: f32,
    ry: f32,
) -> Option<([f32; 4], f32)> {
    seg_clip.map(|(c, soft)| ([c[0] - rx, c[1] - ry, c[2], c[3]], soft))
}

/// Convierte UN segmento del pintor V2 en vértices del lote.
/// `uv_imagen`: sprite → uv [u0,v0,u1,v1] en el atlas de imágenes; si
/// devuelve None, el segmento de imagen se omite (sin vértices).
/// Devuelve true si emitió vértices.
pub fn push_segmento(
    lote: &mut UiBatch,
    atlas_fuente: &mut SdfAtlas,
    seg: &Segmento,
    uv_imagen: &dyn Fn(&str) -> Option<[f32; 4]>,
) -> bool {
    // Validar dimensiones del rect
    let rect = [seg.rect.x, seg.rect.y, seg.rect.ancho, seg.rect.alto];
    if rect[2] <= 0.0 || rect[3] <= 0.0 {
        return false;
    }

    // Clip en coordenadas locales al quad
    let cl = clip_local(&seg.clip, rect[0], rect[1]);

    match seg.modo {
        ModoPintado::Color => {
            // UV del texel sólido del atlas de fuentes
            let u = atlas_fuente.solid_uv[0];
            let v = atlas_fuente.solid_uv[1];
            let uv = [u, v, u, v];
            lote.push_quad_extendido(
                rect,
                uv,
                seg.color,
                MODO_COLOR,
                seg.radios,
                cl,
                seg.clip_radios,
                None,       // sin degradado
                0.0,        // sin desenfoque
            );
            true
        }
        ModoPintado::Degradado => {
            // UV del texel sólido (no importa realmente para degradado)
            let u = atlas_fuente.solid_uv[0];
            let v = atlas_fuente.solid_uv[1];
            let uv = [u, v, u, v];
            lote.push_quad_extendido(
                rect,
                uv,
                seg.color,
                MODO_COLOR,
                seg.radios,
                cl,
                seg.clip_radios,
                seg.degradado, // parámetros de degradado
                0.0,
            );
            true
        }
        ModoPintado::Sombra => {
            // UV del texel sólido
            let u = atlas_fuente.solid_uv[0];
            let v = atlas_fuente.solid_uv[1];
            let uv = [u, v, u, v];
            lote.push_quad_extendido(
                rect,
                uv,
                seg.color,
                MODO_SOMBRA,
                seg.radios,
                cl,
                seg.clip_radios,
                None,
                seg.desenfoque,
            );
            true
        }
        ModoPintado::Imagen => {
            // Obtener nombre del sprite; si no hay o está vacío → omitir
            let nombre = match &seg.sprite {
                Some(s) if !s.is_empty() => s.as_str(),
                _ => return false,
            };
            // Buscar UV en el atlas de imágenes
            let uv = match uv_imagen(nombre) {
                Some(uv) => uv,
                None => return false,
            };
            lote.push_quad_extendido(
                rect,
                uv,
                seg.color,       // tint
                MODO_IMAGEN,
                seg.radios,
                cl,
                seg.clip_radios,
                None,
                0.0,
            );
            true
        }
        ModoPintado::Texto => {
            // Obtener datos de texto; si no hay o el texto está vacío → omitir
            // El nombre de fuente viaja en la tupla, pero el atlas lo
            // resuelve el llamador y llega aquí como `atlas_fuente`.
            let (texto, font_size, align, _font, espaciado) = match &seg.texto {
                Some((t, fs, a, f, ls)) if !t.is_empty() => (t.as_str(), *fs, a.as_str(), f.as_str(), *ls),
                _ => return false,
            };
            // Medir ancho del texto para alineación (con letter-spacing).
            let medido = atlas_fuente.measure_con_espaciado(texto, font_size, espaciado);
            // Calcular origen X según alineación
            let ox = if medido <= 0.0 {
                rect[0]
            } else {
                match align {
                    "Center" => rect[0] + (rect[2] - medido) * 0.5,
                    "Right" => rect[0] + rect[2] - medido,
                    _ => rect[0], // "Left" u otro
                }
            };
            // Origen Y = parte superior del rect
            let origen = [ox, rect[1]];
            lote.push_text_extendido(
                atlas_fuente,
                origen,
                texto,
                font_size,
                seg.color,
                seg.radios,
                cl,
                seg.clip_radios,
                espaciado,
            );
            true
        }
        ModoPintado::Borde => {
            // UV del texel sólido; el ancho del borde viaja en desenfoque.
            let u = atlas_fuente.solid_uv[0];
            let v = atlas_fuente.solid_uv[1];
            let uv = [u, v, u, v];
            lote.push_quad_extendido(
                rect,
                uv,
                seg.color,
                MODO_BORDE,
                seg.radios,
                cl,
                seg.clip_radios,
                None,
                seg.desenfoque,
            );
            true
        }
    }
}

/// Adaptador de `MedidaImagen` sobre el mapa de sprites de la escena.
struct MedidaEscena<'a> {
    imagenes: &'a UiSceneImages,
}

impl MedidaImagen for MedidaEscena<'_> {
    fn tamano(&self, sprite: &str) -> Option<(f32, f32)> {
        self.imagenes
            .get(sprite)
            .map(|e| (e.pixel_size.0 as f32, e.pixel_size.1 as f32))
    }
}

/// Devuelve el lote del último segmento si ya es del mismo atlas;
/// si no, crea un segmento nuevo y devuelve su lote.
fn segmento_mut(segs: &mut Vec<UiSegment>, kind: UiAtlasKind) -> &mut UiBatch {
    let mismo = matches!(segs.last(), Some(s) if s.atlas == kind);
    if !mismo {
        segs.push(UiSegment { batch: UiBatch::default(), atlas: kind });
    }
    &mut segs.last_mut().expect("segmento recién creado").batch
}

/// Cámara resuelta para un canvas (P2, V7): la entidad cámara con sus
/// datos y su transform, clonados (el llamador no retiene el lock).
/// P2b usa `id`/`posicion`/`rotacion` para el modelo del quad; P2a solo
/// usa `datos` (el pase Overlay no necesita la cámara).
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CamaraResuelta {
    pub id: u64,
    pub datos: CameraData,
    pub posicion: [f32; 3],
    pub rotacion: [f32; 3], // Euler, como TransformData::rotation()
}

/// Resuelve la cámara de un canvas en modo Camera (P2, V7; ADR D1 con
/// la corrección de los peces P2): la cámara del canvas DEBE ser la
/// cámara de la vista, porque el quad se construye con `vp_game`.
///
/// - Cámara de la vista = `selected_id` (editor: la cámara elegida en
///   la GameView) si apunta a una entidad ACTIVA con cámara; si no, la
///   primera entidad ACTIVA con cámara (`Scene::active_camera()`).
/// - Campo `camera` del canvas = Some(id): solo vale si id ES la
///   cámara de la vista (y está activa); si apunta a otra cámara,
///   None (fallback a Overlay + aviso: no se mezcla su transform con
///   un `vp_game` de otra cámara).
/// - Campo None: la cámara de la vista (o None si no hay ninguna).
///
/// Sin cámara válida devuelve None: el llamador pinta el canvas como
/// Overlay (fallback D1). El pase solo recibe; el llamador resuelve.
pub fn resolver_camara_canvas(
    entities: &[EntityData],
    camera_campo: Option<u64>,
    selected_id: Option<u64>,
) -> Option<CamaraResuelta> {
    // La cámara de la vista es la regla canónica de glass_core
    // (SceneState::camara_de_la_vista): la seleccionada si es válida,
    // si no la primera activa con cámara.
    let id_vista = glass_core::scene::SceneState::camara_de_la_vista(entities, selected_id)?;
    if let Some(id_fijado) = camera_campo {
        if id_fijado != id_vista {
            return None;
        }
    }
    let vista = entities.iter().find(|e| e.id == id_vista)?;
    Some(CamaraResuelta {
        id: vista.id,
        datos: vista.camera.clone()?,
        posicion: vista.transform.position,
        rotacion: vista.transform.rotation(),
    })
}

/// Clave de orden de un canvas (V7, P4; D7-1): (sorting_order,
/// profundidad, índice de entidad). El orden de pintor es
/// lexicográfico: sorting_order ASC, profundidad DESC (el más cercano
/// — menor profundidad sobre el forward de la vista — se dibuja
/// DESPUÉS, encima), índice ASC. La profundidad es la Z de vista del
/// centro del quad; los documentos Overlay/fallback llevan 0.0
/// (constante: entre ellos la profundidad nunca discrimina).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClaveOrdenCanvas {
    pub sorting_order: i32,
    pub profundidad: f32,
    pub indice: usize,
}

impl ClaveOrdenCanvas {
    /// Comparación de orden de pintor (V7, P4): sorting_order ASC,
    /// profundidad DESC, índice ASC. La profundidad se compara con
    /// `total_cmp` (orden TOTAL, P4c): un NaN es el mayor valor, así
    /// que en DESC va primero (debajo, como el más lejano) y el
    /// comparador nunca rompe la transitividad del sort.
    pub fn comparar(&self, otra: &Self) -> std::cmp::Ordering {
        self.sorting_order
            .cmp(&otra.sorting_order)
            .then(otra.profundidad.total_cmp(&self.profundidad))
            .then(self.indice.cmp(&otra.indice))
    }
}

/// Ordena una lista de (elemento, clave) por la clave de pintor (V7,
/// P4): el primer elemento se dibuja primero (debajo) y el último
/// encima. La clave es total (el índice desempata siempre), así que
/// un sort inestable basta.
pub fn ordenar_por_clave<T>(items: &mut [(T, ClaveOrdenCanvas)]) {
    items.sort_by(|a, b| a.1.comparar(&b.1));
}

/// Canvas activos de la escena, en orden de entidad (V7, P4): cada
/// entrada es (índice en `scene.entities`, entidad). Sustituye a
/// `canvas_principal_entidad` (P2/P3: solo el primer canvas).
pub fn canvases_activos(entities: &[EntityData]) -> Vec<(usize, &EntityData)> {
    entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.active && e.canvas.is_some())
        .collect()
}

/// Forward de una cámara desde su rotación Euler (V7, P4): R·(0,0,-1).
/// Misma fórmula que `modelo_quad_canvas` (P2b).
pub fn forward_camara(rotacion_euler: [f32; 3]) -> [f32; 3] {
    use glass_core::math::{euler_deg_to_quat, quat_rotate_vec3};
    quat_rotate_vec3(euler_deg_to_quat(rotacion_euler), [0.0, 0.0, -1.0])
}

/// Profundidad de un punto sobre el forward de la vista (V7, P4):
/// proyección de (centro − pos_vista) sobre forward_vista. Es la Z de
/// vista del centro. Negativa = centro detrás de la cámara: en el
/// orden DESC de `ClaveOrdenCanvas` es la menor, así que se dibuja
/// última (encima); un quad totalmente detrás no se rasteriza (el
/// clipping lo descarta), así que en la práctica no se ve.
pub fn profundidad_desde_vista(
    centro: [f32; 3],
    pos_vista: [f32; 3],
    forward_vista: [f32; 3],
) -> f32 {
    (centro[0] - pos_vista[0]) * forward_vista[0]
        + (centro[1] - pos_vista[1]) * forward_vista[1]
        + (centro[2] - pos_vista[2]) * forward_vista[2]
}

/// Canvas que el pase Overlay debe pintar, en orden de pintor (V7,
/// P4): los Overlay y los Camera en fallback (según el mapa de decisión
/// del llamador), ordenados por (sorting_order ASC, índice ASC). El
/// último de la lista pinta encima. Los World nunca van aquí (los pinta
/// el pase World) y los Camera con cámara válida tampoco (los pinta el
/// pase Camera). La decisión de fallback viene del llamador (una sola
/// resolución por frame); aquí no se resuelve ninguna cámara. La
/// profundidad es 0.0 (constante) para estos documentos: el orden lo da
/// `ClaveOrdenCanvas::comparar`, la misma clave que los quads, para no
/// duplicar la lógica de orden (P4c).
pub fn orden_docs_overlay<'a>(
    entities: &'a [EntityData],
    canvas_fallback: &std::collections::HashMap<u64, bool>,
) -> Vec<(usize, &'a EntityData)> {
    use glass_core::scene::{MODO_CAMERA, MODO_OVERLAY};
    let mut lista: Vec<(usize, &EntityData)> = canvases_activos(entities)
        .into_iter()
        .filter(|(_, e)| {
            let c = e.canvas.as_ref().unwrap();
            c.render_mode == MODO_OVERLAY
                || (c.render_mode == MODO_CAMERA
                    && canvas_fallback.get(&e.id).copied().unwrap_or(false))
        })
        .collect();
    lista.sort_by(|(ia, ea), (ib, eb)| {
        ClaveOrdenCanvas {
            sorting_order: ea.canvas.as_ref().unwrap().sorting_order,
            profundidad: 0.0,
            indice: *ia,
        }
        .comparar(&ClaveOrdenCanvas {
            sorting_order: eb.canvas.as_ref().unwrap().sorting_order,
            profundidad: 0.0,
            indice: *ib,
        })
    });
    lista
}

/// Construye los segmentos de dibujo V2 en orden de pintor, agrupados
/// por atlas. Sin documento (escena sin Canvas) devuelve un vec vacío.
///
/// P4 (V7): pinta TODOS los documentos Overlay + TODOS los Camera en
/// fallback, en el orden de `orden_docs_overlay` (sorting_order, índice
/// de entidad); el último documento pinta entero encima del anterior
/// (el lote agrupa por atlas dentro de cada documento y la concatenación
/// preserva el orden entre documentos). Los World y los Camera con cámara
/// válida no van aquí: los pintan sus pases con su RT y su quad.
pub fn build_canvas_batch_v2(
    scene: &SceneState,
    fonts: &mut UiFonts<'_>,
    images: &UiSceneImages,
    screen_w: f32,
    screen_h: f32,
    canvas_fallback: &std::collections::HashMap<u64, bool>,
) -> Vec<UiSegment> {
    use glass_ui::derivacion::derivar_documentos;

    let docs = derivar_documentos(scene);
    let mut segs: Vec<UiSegment> = Vec::new();
    for (_, ent) in orden_docs_overlay(&scene.entities, canvas_fallback) {
        let Some(doc) = docs
            .iter()
            .find(|d| d.nodos[d.canvas_raiz].entidad == ent.id)
        else {
            continue;
        };
        // H-P4-1: NO se fusionan los segmentos por atlas aquí. El
        // `record` del renderer añade los vértices de cada segmento
        // con desplazamiento (offset), así que varios segmentos del
        // mismo atlas conservan el orden exacto del pintor. Fusionar
        // aquí rompería el entrelazado entre atlases (p. ej. un
        // Font del documento superior antes de un Image del inferior).
        segs.extend(build_canvas_batch_v2_documento(
            fonts, images, doc, screen_w, screen_h,
        ));
    }
    segs
}

/// Lote de UN documento (V7, P2b): el pase Camera construye el
/// lote del documento del canvas Camera con la pantalla = la
/// extensión de su RT, para que el canvas llene la RT. El pase
/// Overlay usa `build_canvas_batch_v2` (que elige el documento).
pub fn build_canvas_batch_v2_documento(
    fonts: &mut UiFonts<'_>,
    images: &UiSceneImages,
    doc: &glass_ui::documento::Documento,
    screen_w: f32,
    screen_h: f32,
) -> Vec<UiSegment> {
    use glass_ui::api::{colocar_documento, Viewport};
    use glass_ui::pintor::pintar_documento;

    let colocado = colocar_documento(
        doc,
        Viewport { ancho: screen_w, alto: screen_h },
    );
    let medida = MedidaEscena { imagenes: images };
    let segmentos = pintar_documento(doc, &colocado, &medida);
    let uv_imagen = |s: &str| images.get(s).map(|e| e.uv);

    let mut segs: Vec<UiSegment> = Vec::new();
    for seg in &segmentos {
        let (atlas, kind) = match seg.modo {
            ModoPintado::Texto => {
                let font = seg.texto.as_ref().map(|t| t.3.as_str()).unwrap_or("default");
                fonts.resolve(font)
            }
            ModoPintado::Imagen => (&mut *fonts.default, UiAtlasKind::Image),
            _ => (&mut *fonts.default, UiAtlasKind::Font),
        };
        let lote = segmento_mut(&mut segs, kind);
        push_segmento(lote, atlas, seg, &uv_imagen);
    }
    segs
}

/// Lote del documento de un canvas World (V7, P3): el layout se
/// maqueta con `s = 1` y el tamaño del rect del canvas (`rect_w` ×
/// `rect_h`, en px de layout), NO con el viewport. La escala del
/// Canvas Scaler no se aplica al tamaño en World (D8).
///
/// El `s` del layout se calcula desde `canvas_scale_factor(canvas,
/// viewport)`; para forzarlo a 1 sin tocar la firma pública de
/// `colocar_documento` se clona el documento y se pone la
/// `reference_resolution` del canvas raíz a [rect_w, rect_h] (con
/// referencia == viewport, `s` es exactamente 1 sea cual sea
/// `match_width_or_height`). La escena no se toca: solo la copia.
/// Las anclas y `anchored_position` del raíz se ignoran (el rect es
/// el tamaño del canvas; su colocación en el mundo la fija el
/// Transform + pivote).
pub fn build_canvas_batch_v2_documento_mundo(
    fonts: &mut UiFonts<'_>,
    images: &UiSceneImages,
    doc: &glass_ui::documento::Documento,
    rect_w: f32,
    rect_h: f32,
) -> Vec<UiSegment> {
    let mut doc_mundo = doc.clone();
    if let Some(canvas) = doc_mundo.nodos[doc_mundo.canvas_raiz]
        .canvas
        .as_mut()
    {
        canvas.reference_resolution = [rect_w, rect_h];
    }
    build_canvas_batch_v2_documento(fonts, images, &doc_mundo, rect_w, rect_h)
}

/// Modelo del quad de un canvas World (V7, P3): T(centro) ·
/// R(rotación del Transform) · S(rect × escala, 1).
///
/// `position` es donde cae el PIVOTE del rect (Unity), no su centro:
/// el centro del quad es pos − R·offset, con offset =
/// ((px−0.5)×W×sx, (py−0.5)×H×sy, 0). El pivote sigue la convención
/// Unity (px=0 izquierda, px=1 derecha; py=0 abajo, py=1 arriba) y
/// el offset se calcula en el marco local del quad (Y arriba): con
/// pivote (0, 1) — arriba-izquierda — el offset es (−W/2, +H/2, 0)
/// y el centro queda media altura POR DEBAJO de `position`, como
/// corresponde (el pivote está en el borde superior). Con pivote
/// (0.5, 0.5) el offset es 0 y el centro es `position`.
/// La escala Z del Transform se ignora (el quad es plano: S fija
/// Z = 1). La rotación es el cuaternión autoritativo del Transform.
pub fn modelo_quad_mundo(
    posicion: [f32; 3],
    rot_quat: [f32; 4],
    pivote: [f32; 2],
    rect_w: f32,
    rect_h: f32,
    escala: [f32; 3],
) -> [f32; 16] {
    use glass_core::math::{mat4_from_trs_quat, quat_rotate_vec3};
    let offset_local = [
        (pivote[0] - 0.5) * rect_w * escala[0],
        (pivote[1] - 0.5) * rect_h * escala[1],
        0.0,
    ];
    let offset_mundo = quat_rotate_vec3(rot_quat, offset_local);
    let centro = [
        posicion[0] - offset_mundo[0],
        posicion[1] - offset_mundo[1],
        posicion[2] - offset_mundo[2],
    ];
    mat4_from_trs_quat(
        centro,
        rot_quat,
        [rect_w * escala[0], rect_h * escala[1], 1.0],
    )
}

/// Distancia derivada del canvas a la cámara (V7, P2b; Q2(b)):
/// d = (h/2) / tan(fov/2), con h = alto del viewport en px. El
/// fov se clampéa a [1°, 179°] (sin el clamp, tan(90°) diverge y
/// tan(0°) divide por cero).
pub fn distancia_derivada(fov_deg: f32, alto_viewport: f32) -> f32 {
    let fov = fov_deg.clamp(1.0, 179.0).to_radians();
    (alto_viewport / 2.0) / (fov / 2.0).tan()
}

/// Modelo del quad de un canvas (V7, P2b): T(centro) · R(cámara) ·
/// S(ancho, alto, 1). El centro está a `distancia` delante de la
/// cámara, sobre su forward; la rotación es la de la cámara (su
/// +Z local apunta hacia la cámara, así que el quad la mira de
/// frente) y la escala es el tamaño del quad en unidades de mundo
/// (el rect raíz × s, o la extensión de la RT: lo mismo).
pub fn modelo_quad_canvas(
    camara: &CamaraResuelta,
    distancia: f32,
    ancho_mundo: f32,
    alto_mundo: f32,
) -> [f32; 16] {
    use glass_core::math::{euler_deg_to_quat, mat4_from_trs_quat, quat_rotate_vec3};
    let quat = euler_deg_to_quat(camara.rotacion);
    let forward = quat_rotate_vec3(quat, [0.0, 0.0, -1.0]);
    let centro = [
        camara.posicion[0] + forward[0] * distancia,
        camara.posicion[1] + forward[1] * distancia,
        camara.posicion[2] + forward[2] * distancia,
    ];
    mat4_from_trs_quat(centro, quat, [ancho_mundo, alto_mundo, 1.0])
}

/// MVP del quad de un canvas (V7, P2b): vp de la vista × modelo.
pub fn mvp_quad_canvas(vp: &[f32; 16], modelo: &[f32; 16]) -> [f32; 16] {
    glass_core::math::mat4_mul(*vp, *modelo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::scene::{CanvasData, MODO_CAMERA, MODO_OVERLAY, MODO_WORLD};
    use glass_ui::api::RectColocado;
    use glass_ui::pintor::{ModoPintado, Segmento};
    use glass_renderer::sdf_atlas::SdfAtlas;
    use glass_renderer::ui::{UiBatch, MODO_COLOR, MODO_IMAGEN, MODO_SOMBRA, MODO_TEXTO};

    /// Construye el atlas de fuentes real con DejaVuSans.
    fn atlas() -> SdfAtlas {
        SdfAtlas::build(include_bytes!("../../../assets/fonts/DejaVuSans.ttf"))
            .expect("No se pudo construir SdfAtlas con DejaVuSans.ttf")
    }

    // --- resolver_camara_canvas (P2, V7) ---

    fn camara_entidad(id: u64, fov: f32, is_main: bool) -> EntityData {
        let mut e = EntityData::new(id, format!("camara{id}"), Vec::new());
        e.camera = Some(CameraData { fov, near_clip: 0.1, far_clip: 1000.0, is_main });
        e
    }

    #[test]
    fn resolver_camara_canvas_sin_campo_toma_la_vista() {
        let entidades = vec![
            camara_entidad(1, 50.0, false),
            camara_entidad(2, 60.0, true),
        ];
        // Sin campo y sin selección: la primera activa (la vista).
        let r = resolver_camara_canvas(&entidades, None, None).expect("debe haber cámara");
        assert_eq!(r.id, 1);
        assert_eq!(r.datos.fov, 50.0);
        // Sin campo y con selección: la seleccionada.
        let r = resolver_camara_canvas(&entidades, None, Some(2)).expect("debe haber cámara");
        assert_eq!(r.id, 2);
        assert_eq!(r.datos.fov, 60.0);
    }

    #[test]
    fn resolver_camara_canvas_campo_igual_a_la_vista() {
        let entidades = vec![
            camara_entidad(1, 50.0, false),
            camara_entidad(2, 60.0, false),
        ];
        let r = resolver_camara_canvas(&entidades, Some(2), Some(2)).expect("debe haber cámara");
        assert_eq!(r.id, 2);
        assert_eq!(r.datos.fov, 60.0);
    }

    #[test]
    fn resolver_camara_canvas_campo_distinto_de_la_vista_es_none() {
        // El campo apunta a otra cámara distinta de la de la vista:
        // fallback a Overlay (None), no se mezcla su transform con
        // el vp_game de otra cámara (peces P2, DeepSeek B1).
        let entidades = vec![
            camara_entidad(1, 50.0, false),
            camara_entidad(2, 60.0, false),
        ];
        assert!(resolver_camara_canvas(&entidades, Some(1), Some(2)).is_none());
        assert!(resolver_camara_canvas(&entidades, Some(2), None).is_none());
    }

    #[test]
    fn resolver_camara_canvas_sin_camaras_es_none() {
        let entidades = vec![EntityData::new(1, "vacia".to_string(), Vec::new())];
        assert!(resolver_camara_canvas(&entidades, None, None).is_none());
        assert!(resolver_camara_canvas(&[], None, None).is_none());
    }

    #[test]
    fn resolver_camara_canvas_salta_camara_inactiva() {
        let mut inactiva = camara_entidad(1, 50.0, true);
        inactiva.active = false;
        let entidades = vec![
            inactiva,
            camara_entidad(2, 60.0, false),
        ];
        // La seleccionada inactiva no vale: cae a la primera activa.
        let r = resolver_camara_canvas(&entidades, None, Some(1)).expect("debe haber cámara");
        assert_eq!(r.id, 2);
        assert_eq!(r.datos.fov, 60.0);
        // Solo inactiva: None.
        let solo_inactiva = vec![{
            let mut e = camara_entidad(1, 50.0, true);
            e.active = false;
            e
        }];
        assert!(resolver_camara_canvas(&solo_inactiva, None, None).is_none());
    }

    #[test]
    fn resolver_camara_canvas_devuelve_transform() {
        let mut cam = camara_entidad(1, 60.0, false);
        cam.transform.position = [1.0, 2.0, 3.0];
        cam.transform.set_rotation_euler([10.0, 20.0, 30.0]);
        let entidades = vec![cam];
        let r = resolver_camara_canvas(&entidades, None, None).expect("debe haber cámara");
        assert_eq!(r.posicion, [1.0, 2.0, 3.0]);
        assert_eq!(r.rotacion, [10.0, 20.0, 30.0]);
    }

    // --- quad del canvas (P2b, V7) ---

    fn camara_resuelta(pos: [f32; 3], rot: [f32; 3]) -> CamaraResuelta {
        CamaraResuelta {
            id: 1,
            datos: CameraData { fov: 60.0, near_clip: 0.1, far_clip: 1000.0, is_main: true },
            posicion: pos,
            rotacion: rot,
        }
    }

    #[test]
    fn distancia_derivada_60_720() {
        // d = 360 / tan(30°) = 623.538...
        let d = distancia_derivada(60.0, 720.0);
        assert!((d - 623.538).abs() < 0.01, "d = {d}");
        // Clamp: fov 0 y 180 no divergen ni dividen por cero.
        assert!(distancia_derivada(0.0, 720.0).is_finite());
        assert!(distancia_derivada(180.0, 720.0).is_finite());
        assert!(distancia_derivada(0.0, 720.0) > distancia_derivada(60.0, 720.0));
    }

    #[test]
    fn modelo_quad_canvas_camara_identidad() {
        // Cámara en el origen mirando a -Z: el centro queda en (0,0,-d)
        // y el modelo es T·S (sin rotación). Column-major: la
        // traslación vive en [12..15], la escala en la diagonal.
        let cam = camara_resuelta([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        let modelo = modelo_quad_canvas(&cam, 10.0, 4.0, 2.0);
        assert_eq!(&modelo[12..15], &[0.0, 0.0, -10.0]);
        assert_eq!(modelo[0], 4.0);
        assert_eq!(modelo[5], 2.0);
        assert_eq!(modelo[10], 1.0);
    }

    #[test]
    fn modelo_quad_canvas_camara_girada_180() {
        // Cámara girada 180° en Y: mira a +Z, el centro queda en
        // (0,0,+d) y el quad queda girado con ella (su normal +Z
        // apunta hacia la cámara).
        let cam = camara_resuelta([1.0, 2.0, 3.0], [0.0, 180.0, 0.0]);
        let modelo = modelo_quad_canvas(&cam, 5.0, 4.0, 2.0);
        // La traslación pasa por el cuaternio (seno/coseno en f32):
        // igualdad exacta no vale, tolerancia 1e-5 como en m[0]/m[10].
        for (i, esperado) in [1.0, 2.0, 8.0].iter().enumerate() {
            assert!(
                (modelo[12 + i] - esperado).abs() < 1e-5,
                "m[{}] = {}",
                12 + i,
                modelo[12 + i]
            );
        }
        // La rotación 180° en Y invierte X y Z del modelo.
        assert!((modelo[0] + 4.0).abs() < 1e-5, "m[0] = {}", modelo[0]);
        assert!((modelo[10] + 1.0).abs() < 1e-5, "m[10] = {}", modelo[10]);
    }

    #[test]
    fn mvp_quad_canvas_es_vp_por_modelo() {
        // Con vp = identidad, la MVP es el modelo.
        let cam = camara_resuelta([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        let modelo = modelo_quad_canvas(&cam, 10.0, 4.0, 2.0);
        let mvp = mvp_quad_canvas(&glass_core::math::mat4_identity(), &modelo);
        assert_eq!(mvp, modelo);
    }

    // --- orden multi-canvas (P4, V7) ---

    fn canvas_entidad(id: u64, modo: &str) -> EntityData {
        let mut e = EntityData::new(id, format!("canvas{id}"), Vec::new());
        e.canvas = Some(CanvasData { render_mode: modo.to_string(), ..Default::default() });
        e
    }

    fn canvas_orden(id: u64, modo: &str, sorting_order: i32) -> EntityData {
        let mut e = canvas_entidad(id, modo);
        e.canvas.as_mut().unwrap().sorting_order = sorting_order;
        e
    }

    #[test]
    fn clave_orden_canvas_ordena_sorting_luego_profundidad_luego_indice() {
        // sorting_order manda; a igualdad, el más LEJANO (mayor
        // profundidad) va PRIMERO (debajo) y el más cercano DESPUÉS
        // (encima); a igualdad también, el índice menor primero.
        let mut claves = [
            ClaveOrdenCanvas { sorting_order: 1, profundidad: 100.0, indice: 0 },
            ClaveOrdenCanvas { sorting_order: 0, profundidad: 600.0, indice: 1 },
            ClaveOrdenCanvas { sorting_order: 0, profundidad: 300.0, indice: 2 },
            ClaveOrdenCanvas { sorting_order: 0, profundidad: 300.0, indice: 0 },
        ];
        claves.sort_by(|a, b| a.comparar(b));
        assert_eq!(claves[0].indice, 1, "order 0, el más lejano primero");
        assert_eq!(claves[1].indice, 0, "order 0, prof 300, índice menor");
        assert_eq!(claves[2].indice, 2, "order 0, prof 300, índice mayor");
        assert_eq!(claves[3].sorting_order, 1, "order 1, el último (encima)");
    }

    #[test]
    fn clave_orden_canvas_nan_es_el_mas_lejano_y_total() {
        // P4c (pez Opus3-M1): un NaN no debe romper la transitividad
        // del sort. Con total_cmp el NaN es el mayor valor, así que en
        // DESC va primero (debajo, como el más lejano) y el orden es
        // total y determinista.
        let mut claves = [
            ClaveOrdenCanvas { sorting_order: 0, profundidad: 300.0, indice: 1 },
            ClaveOrdenCanvas { sorting_order: 0, profundidad: f32::NAN, indice: 0 },
            ClaveOrdenCanvas { sorting_order: 0, profundidad: 100.0, indice: 2 },
        ];
        claves.sort_by(|a, b| a.comparar(b));
        assert_eq!(claves[0].indice, 0, "NaN primero (el más lejano)");
        assert_eq!(claves[1].indice, 1, "después 300");
        assert_eq!(claves[2].indice, 2, "último 100 (el más cercano)");
        // Transitividad: comparar por pares no se contradice.
        assert_eq!(
            claves[0].comparar(&claves[1]),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            claves[1].comparar(&claves[2]),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            claves[0].comparar(&claves[2]),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn ordenar_por_clave_mueve_el_elemento_con_su_clave() {
        let mut items: Vec<(&str, ClaveOrdenCanvas)> = vec![
            ("arriba", ClaveOrdenCanvas { sorting_order: 1, profundidad: 0.0, indice: 0 }),
            ("abajo", ClaveOrdenCanvas { sorting_order: 0, profundidad: 0.0, indice: 1 }),
        ];
        ordenar_por_clave(&mut items);
        assert_eq!(items[0].0, "abajo");
        assert_eq!(items[1].0, "arriba");
    }

    #[test]
    fn profundidad_desde_vista_proyecta_sobre_forward() {
        // Vista en el origen mirando a -Z: la profundidad es -z del
        // centro; lo lateral no cuenta (no es distancia 3D).
        let pos = [0.0, 0.0, 0.0];
        let fwd = [0.0, 0.0, -1.0];
        assert_eq!(profundidad_desde_vista([0.0, 0.0, -300.0], pos, fwd), 300.0);
        assert_eq!(profundidad_desde_vista([10.0, 5.0, -300.0], pos, fwd), 300.0);
        assert_eq!(profundidad_desde_vista([0.0, 0.0, 5.0], pos, fwd), -5.0);
        // Vista girada 180° en Y (mira a +Z): el signo se invierte.
        assert_eq!(
            profundidad_desde_vista([0.0, 0.0, 300.0], pos, [0.0, 0.0, 1.0]),
            300.0
        );
    }

    #[test]
    fn forward_camara_mira_a_menos_z() {
        assert_eq!(forward_camara([0.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        let f = forward_camara([0.0, 180.0, 0.0]);
        assert!((f[2] - 1.0).abs() < 1e-5, "f = {f:?}");
        // P4c (pez Opus3-m5): pitch puro 90° — cubre Rx, que la
        // rotación pura en Y no distingue. Convención del motor
        // (Rz·Ry·Rx, regla de la mano derecha): pitch POSITIVO mira
        // ARRIBA (R_x(90°)·[0,0,-1] = [0,1,0]); el test original lo
        // esperaba al revés y el motor tenía razón.
        let f = forward_camara([90.0, 0.0, 0.0]);
        assert!((f[0]).abs() < 1e-5, "f = {f:?}");
        assert!((f[1] - 1.0).abs() < 1e-5, "f = {f:?}");
        assert!((f[2]).abs() < 1e-5, "f = {f:?}");
    }

    #[test]
    fn canvases_activos_salta_inactivos_y_sin_canvas() {
        let mut inactivo = canvas_entidad(1, MODO_WORLD);
        inactivo.active = false;
        let entidades = vec![
            inactivo,
            canvas_entidad(2, MODO_CAMERA),
            EntityData::new(3, "sin canvas".to_string(), Vec::new()),
            canvas_entidad(4, MODO_OVERLAY),
        ];
        let activos = canvases_activos(&entidades);
        assert_eq!(activos.len(), 2);
        assert_eq!(activos[0].0, 1);
        assert_eq!(activos[0].1.id, 2);
        assert_eq!(activos[1].0, 3);
        assert_eq!(activos[1].1.id, 4);
    }

    #[test]
    fn orden_docs_overlay_ordena_por_sorting_y_entidad() {
        // Overlay order 1, Overlay order 0, Camera en fallback order 0,
        // Camera con cámara (no va), World (no va), Overlay inactivo (no va).
        let mut fb = std::collections::HashMap::new();
        fb.insert(3, true);
        let entidades = vec![
            canvas_orden(1, MODO_OVERLAY, 1),
            canvas_orden(2, MODO_OVERLAY, 0),
            canvas_orden(3, MODO_CAMERA, 0),
            canvas_orden(4, MODO_CAMERA, 0),
            canvas_orden(5, MODO_WORLD, 0),
            {
                let mut e = canvas_orden(6, MODO_OVERLAY, 0);
                e.active = false;
                e
            },
        ];
        let orden = orden_docs_overlay(&entidades, &fb);
        // order 0 primero (índice asc): id 2, id 3 (fallback); luego order 1: id 1.
        assert_eq!(orden.len(), 3);
        assert_eq!(orden[0].1.id, 2);
        assert_eq!(orden[1].1.id, 3);
        assert_eq!(orden[2].1.id, 1);
    }

    #[test]
    fn orden_docs_overlay_sin_canvas_devuelve_vacio() {
        assert!(orden_docs_overlay(&[], &std::collections::HashMap::new()).is_empty());
        let solo_inactivo = vec![{
            let mut e = canvas_entidad(1, MODO_OVERLAY);
            e.active = false;
            e
        }];
        assert!(orden_docs_overlay(&solo_inactivo, &std::collections::HashMap::new()).is_empty());
    }

    #[test]
    fn lote_overlay_dos_documentos_conserva_orden_pintor() {
        // H-P4-1 (V7, P4): dos canvas Overlay, orden 0 (blanco) y
        // orden 1 (azul). El lote debe traer un segmento Font por
        // documento, en orden de pintor (el blanco primero, debajo);
        // el renderer dibuja cada segmento con offset, así que los
        // dos llegan a pantalla (antes, el segundo sobrescribía los
        // vértices del primero y solo se veía el último documento).
        use glass_core::{EntityData, RectTransformData};
        fn raiz(id: u64, orden: i32, hijo: u64) -> EntityData {
            let mut c = EntityData::new(id, format!("canvas{id}"), Vec::new());
            c.active = true;
            c.children = vec![hijo];
            c.canvas = Some(CanvasData {
                render_mode: MODO_OVERLAY.to_string(),
                reference_resolution: [1280.0, 720.0],
                match_width_or_height: 0.5,
                sorting_order: orden,
                ..Default::default()
            });
            c.rect_transform = Some(RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                anchor_min: [0.0, 0.0],
                anchor_max: [1.0, 1.0],
                pivot: [0.5, 0.5],
            });
            c
        }
        fn panel(id: u64, padre: u64, color: [f32; 4]) -> EntityData {
            let mut p = EntityData::new(id, format!("panel{id}"), Vec::new());
            p.active = true;
            p.parent = Some(padre);
            p.rect_transform = Some(RectTransformData {
                anchored_position: [0.0, 0.0],
                size_delta: [600.0, 400.0],
                anchor_min: [0.5, 0.5],
                anchor_max: [0.5, 0.5],
                pivot: [0.5, 0.5],
            });
            p.ui_image = Some(glass_core::UIImageData {
                color,
                sprite: String::new(),
                style_extra: String::new(),
                ..Default::default()
            });
            p
        }
        let mut scene = SceneState::default();
        scene.replace_entities(vec![
            raiz(1, 0, 11),
            panel(11, 1, [1.0, 1.0, 1.0, 1.0]),
            raiz(2, 1, 12),
            panel(12, 2, [0.0, 0.0, 1.0, 1.0]),
        ]);
        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 1280.0, 720.0, &std::collections::HashMap::new());
        let no_vacios: Vec<_> = segs.iter().filter(|s| !s.batch.is_empty()).collect();
        assert_eq!(no_vacios.len(), 2, "un segmento Font por documento");
        assert_eq!(no_vacios[0].atlas, UiAtlasKind::Font);
        assert_eq!(no_vacios[1].atlas, UiAtlasKind::Font);
        // El primer segmento es el blanco (orden 0) y el segundo el
        // azul (orden 1): el orden de pintor se conserva.
        let blanco = no_vacios[0].batch.vertices().iter().any(|v| v.color == [1.0, 1.0, 1.0, 1.0]);
        let azul = no_vacios[1].batch.vertices().iter().any(|v| v.color == [0.0, 0.0, 1.0, 1.0]);
        assert!(blanco, "el primer segmento lleva el blanco (orden 0)");
        assert!(azul, "el segundo segmento lleva el azul (orden 1)");
    }

    /// Función de búsqueda de UV de prueba.
    fn uv_prueba(nombre: &str) -> Option<[f32; 4]> {
        if nombre == "textures/cuadro.png" {
            Some([0.0, 0.0, 0.5, 0.5])
        } else {
            None
        }
    }

    /// Helper: crea un Segmento de tipo Color con valores por defecto.
    fn seg_color(rect: [f32; 4], color: [f32; 4]) -> Segmento {
        Segmento {
            entidad: 0,
            modo: ModoPintado::Color,
            rect: RectColocado { x: rect[0], y: rect[1], ancho: rect[2], alto: rect[3] },
            color,
            degradado: None,
            radios: [0.0; 4],
            clip: None,
            clip_radios: [0.0; 4],
            texto: None,
            sprite: None,
            capa_superior: false,
            orden: 0,
            desenfoque: 0.0,
        }
    }

    /// Helper: crea un Segmento de tipo Texto.
    fn seg_texto(
        rect: [f32; 4], color: [f32; 4], texto: &str, font_size: f32, align: &str,
    ) -> Segmento {
        Segmento {
            entidad: 0,
            modo: ModoPintado::Texto,
            rect: RectColocado { x: rect[0], y: rect[1], ancho: rect[2], alto: rect[3] },
            color,
            degradado: None,
            radios: [0.0; 4],
            clip: None,
            clip_radios: [0.0; 4],
            texto: Some((texto.to_string(), font_size, align.to_string(), "default".to_string(), 0.0)),
            sprite: None,
            capa_superior: false,
            orden: 0,
            desenfoque: 0.0,
        }
    }

    #[test]
    fn segmento_color_emite_seis_vertices_con_modo() {
        let mut at = atlas();
        let mut lote = UiBatch::new();
        let seg = seg_color([10.0, 20.0, 100.0, 40.0], [0.5, 0.0, 0.0, 0.5]);
        let ok = push_segmento(&mut lote, &mut at, &seg, &uv_prueba);
        assert!(ok);
        assert_eq!(lote.vertex_count(), 6);
        let verts = lote.vertices();
        for v in verts {
            assert_eq!(v.pack1[1], MODO_COLOR, "modo debe ser MODO_COLOR");
            assert_eq!(v.color, [0.5, 0.0, 0.0, 0.5]);
        }
        // Primera esquina (sup-izq)
        assert_eq!(verts[0].pos[0], 10.0);
        assert_eq!(verts[0].pos[1], 20.0);
        assert_eq!(verts[0].local[0], 0.0);
        assert_eq!(verts[0].local[1], 0.0);
        assert_eq!(verts[0].tamano[0], 100.0);
        assert_eq!(verts[0].tamano[1], 40.0);
    }

    #[test]
    fn segmento_degradado_tres_paradas_emite_doce() {
        let mut at = atlas();
        let mut lote = UiBatch::new();
        // Primera parada: t0=0, t1=0.5, ángulo 90
        let mut s1 = seg_color([10.0, 20.0, 100.0, 40.0], [1.0, 1.0, 1.0, 1.0]);
        s1.modo = ModoPintado::Degradado;
        s1.degradado = Some((90.0, 0.0, 0.5, [1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]));
        assert!(push_segmento(&mut lote, &mut at, &s1, &uv_prueba));
        // Segunda parada: t0=0.5, t1=1.0, ángulo 90
        let mut s2 = seg_color([10.0, 20.0, 100.0, 40.0], [1.0, 1.0, 1.0, 1.0]);
        s2.modo = ModoPintado::Degradado;
        s2.degradado = Some((90.0, 0.5, 1.0, [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]));
        assert!(push_segmento(&mut lote, &mut at, &s2, &uv_prueba));
        assert_eq!(lote.vertex_count(), 12);
        let verts = lote.vertices();
        // Primeros 6: ángulo=90, t0=0, t1=0.5
        for v in &verts[..6] {
            assert_eq!(v.pack1[2], 90.0, "ángulo debe ser 90");
            assert_eq!(v.pack1[3], 0.0, "t0 debe ser 0.0");
            assert_eq!(v.pack2[0], 0.5, "t1 debe ser 0.5");
        }
        // Últimos 6: ángulo=90, t0=0.5, t1=1.0
        for v in &verts[6..12] {
            assert_eq!(v.pack1[2], 90.0, "ángulo debe ser 90");
            assert_eq!(v.pack1[3], 0.5, "t0 debe ser 0.5");
            assert_eq!(v.pack2[0], 1.0, "t1 debe ser 1.0");
        }
    }

    #[test]
    fn segmento_texto_emite_por_glifo_y_centra() {
        let mut at = atlas();
        // Verificar que el atlas contiene los glifos A y B
        assert!(at.glifo('A').size[0] > 0.0, "El atlas no contiene el glifo 'A'");
        assert!(at.glifo('B').size[0] > 0.0, "El atlas no contiene el glifo 'B'");
        let mut lote = UiBatch::new();
        let seg = seg_texto([0.0, 0.0, 200.0, 40.0], [1.0, 1.0, 1.0, 1.0], "AB", 32.0, "Center");
        let ok = push_segmento(&mut lote, &mut at, &seg, &uv_prueba);
        assert!(ok);
        // 2 glifos × 6 vértices = 12
        assert_eq!(lote.vertex_count(), 12, "Se esperan 12 vértices para 2 glifos");
        let verts = lote.vertices();
        for v in verts {
            assert_eq!(v.pack1[1], MODO_TEXTO, "modo debe ser MODO_TEXTO");
        }
        // El texto está centrado: el primer vértice no empieza en x=0
        assert!(verts[0].pos[0] > 0.0, "El texto centrado no debe empezar en x=0");
    }

    #[test]
    fn segmento_imagen_sin_uv_no_emite() {
        let mut at = atlas();
        // Sprite inexistente → false, 0 vértices
        let mut lote = UiBatch::new();
        let mut seg = seg_color([0.0, 0.0, 64.0, 64.0], [1.0, 1.0, 1.0, 1.0]);
        seg.modo = ModoPintado::Imagen;
        seg.sprite = Some("textures/inexistente.png".to_string());
        assert!(!push_segmento(&mut lote, &mut at, &seg, &uv_prueba));
        assert_eq!(lote.vertex_count(), 0);
        // Sprite existente → true, 6 vértices
        let mut lote2 = UiBatch::new();
        seg.sprite = Some("textures/cuadro.png".to_string());
        assert!(push_segmento(&mut lote2, &mut at, &seg, &uv_prueba));
        assert_eq!(lote2.vertex_count(), 6);
        let verts = lote2.vertices();
        for v in verts {
            assert_eq!(v.pack1[1], MODO_IMAGEN, "modo debe ser MODO_IMAGEN");
        }
    }

    #[test]
    fn segmento_clip_se_convierte_a_local() {
        let mut at = atlas();
        let mut lote = UiBatch::new();
        let mut seg = seg_color([10.0, 20.0, 100.0, 40.0], [1.0, 0.0, 0.0, 1.0]);
        seg.clip = Some(([15.0, 25.0, 50.0, 20.0], 2.0));
        assert!(push_segmento(&mut lote, &mut at, &seg, &uv_prueba));
        assert_eq!(lote.vertex_count(), 6);
        let verts = lote.vertices();
        for v in verts {
            // clip local = [15-10, 25-20, 50, 20] = [5, 5, 50, 20]
            assert_eq!(v.clip[0], 5.0, "clip_x local");
            assert_eq!(v.clip[1], 5.0, "clip_y local");
            assert_eq!(v.clip[2], 50.0, "clip_ancho");
            assert_eq!(v.clip[3], 20.0, "clip_alto");
            // softness en pack1[0]
            assert_eq!(v.pack1[0], 2.0, "softness del clip");
        }
    }

    #[test]
    fn segmento_sombra_lleva_desenfoque() {
        let mut at = atlas();
        let mut lote = UiBatch::new();
        let mut seg = seg_color([0.0, 0.0, 80.0, 80.0], [0.0, 0.0, 0.0, 0.5]);
        seg.modo = ModoPintado::Sombra;
        seg.desenfoque = 8.0;
        assert!(push_segmento(&mut lote, &mut at, &seg, &uv_prueba));
        assert_eq!(lote.vertex_count(), 6);
        let verts = lote.vertices();
        for v in verts {
            assert_eq!(v.pack1[1], MODO_SOMBRA, "modo debe ser MODO_SOMBRA");
            assert_eq!(v.pack2[1], 8.0, "desenfoque debe ser 8.0");
        }
    }

    // --- build_canvas_batch_v2 (V2): port de los tests del lote viejo ---

    fn canvas_raiz() -> glass_core::EntityData {
        use glass_core::{CanvasData, EntityData, RectTransformData};
        let mut canvas = EntityData::new(1, "Canvas".to_string(), Vec::new());
        canvas.children = vec![2, 3];
        canvas.active = true;
        canvas.canvas = Some(CanvasData {
            render_mode: "ScreenSpaceOverlay".to_string(),
            reference_resolution: [800.0, 600.0],
            match_width_or_height: 0.5,
            ..Default::default()
        });
        canvas.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [0.0, 0.0],
            anchor_min: [0.0, 0.0],
            anchor_max: [1.0, 1.0],
            pivot: [0.5, 0.5],
        });
        canvas
    }

    fn imagenes(uv: [f32; 4], pixel_size: (u32, u32)) -> UiSceneImages {
        let mut m = UiSceneImages::new();
        m.insert(
            "sprite.png".to_string(),
            UiImageEntry { uv, pixel_size },
        );
        m
    }

    #[test]
    fn lote_v2_imagen_y_luego_boton() {
        use glass_core::{EntityData, RectTransformData};
        let mut scene = SceneState::default();
        let mut e_img = EntityData::new(2, "imagen".to_string(), Vec::new());
        e_img.active = true;
        e_img.parent = Some(1);
        e_img.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [200.0, 100.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        e_img.ui_image = Some(glass_core::UIImageData {
            sprite: "sprite.png".to_string(),
            ..Default::default()
        });
        let mut e_btn = EntityData::new(3, "boton".to_string(), Vec::new());
        e_btn.active = true;
        e_btn.parent = Some(1);
        e_btn.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [220.0, 56.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        e_btn.ui_button = Some(glass_core::UIButtonData::default());
        e_btn.ui_text = Some(glass_core::UITextData {
            text: "OK".to_string(),
            font_size: 16.0,
            ..Default::default()
        });
        scene.replace_entities(vec![canvas_raiz(), e_img, e_btn]);

        let imgs = imagenes([0.0, 0.0, 0.5, 0.5], (200, 100));
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &std::collections::HashMap::new());
        // La cascada V2 pinta el fondo del componente antes que su
        // contenido: fondo blanco de la imagen, la imagen, fondo azul
        // del botón + su texto (mismo atlas Font, un solo segmento).
        assert_eq!(segs.len(), 3, "fondo imagen + imagen + fondo botón y texto");
        assert_eq!(segs[0].atlas, UiAtlasKind::Font);
        assert_eq!(segs[1].atlas, UiAtlasKind::Image);
        assert_eq!(segs[2].atlas, UiAtlasKind::Font);
        assert_eq!(segs[0].batch.vertex_count(), 6);
        assert_eq!(segs[1].batch.vertex_count(), 6);
        assert_eq!(segs[2].batch.vertex_count(), 18);
    }


    #[test]
    fn lote_v2_fuente_desconocida_cae_al_atlas_por_defecto() {
        use glass_core::{EntityData, RectTransformData};
        let mut scene = SceneState::default();
        let mut canvas = canvas_raiz();
        canvas.children = vec![2];
        let mut e_txt = EntityData::new(2, "texto".to_string(), Vec::new());
        e_txt.active = true;
        e_txt.parent = Some(1);
        e_txt.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [220.0, 56.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        e_txt.ui_text = Some(glass_core::UITextData {
            text: "A\u{20ac}\u{e000}".to_string(),
            font_size: 16.0,
            font: "fuente_que_no_existe".to_string(),
            ..Default::default()
        });
        scene.replace_entities(vec![canvas, e_txt]);

        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &std::collections::HashMap::new());
        // Cadena de reserva: fuente de proyecto ausente -> atlas por
        // defecto; '€' se inserta dinámicamente; U+E000 no tiene
        // contorno y se sustituye por '?'. El lote es un solo segmento
        // de texto (3 glifos x 6 vértices) en el atlas Font.
        assert_eq!(segs.len(), 1, "solo el segmento de texto");
        assert_eq!(segs[0].atlas, UiAtlasKind::Font);
        assert_eq!(segs[0].batch.vertex_count(), 18);
    }

    #[test]
    fn lote_v2_sin_canvas_devuelve_vacio() {
        let scene = SceneState::default();
        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &std::collections::HashMap::new());
        assert!(segs.is_empty());
    }

    #[test]
    fn lote_v2_camera_en_fallback_se_pinta_como_overlay() {
        // H-P2b-3: un canvas Camera sin cámara válida lo pinta el
        // pase Overlay (fallback D1); con cámara válida el pase
        // Overlay lo salta (lo pinta su RT).
        use glass_core::{EntityData, RectTransformData};
        let mut scene = SceneState::default();
        let mut canvas = canvas_raiz();
        canvas
            .canvas
            .as_mut()
            .unwrap()
            .render_mode = glass_core::scene::MODO_CAMERA.to_string();
        canvas.children = vec![2];
        let mut e_txt = EntityData::new(2, "texto".to_string(), Vec::new());
        e_txt.active = true;
        e_txt.parent = Some(1);
        e_txt.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [220.0, 56.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        e_txt.ui_text = Some(glass_core::UITextData {
            text: "A".to_string(),
            font_size: 16.0,
            ..Default::default()
        });
        scene.replace_entities(vec![canvas, e_txt]);

        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs_sin_fallback = build_canvas_batch_v2(
            &scene,
            &mut fonts,
            &imgs,
            800.0,
            600.0,
            &std::collections::HashMap::new(),
        );
        assert!(
            segs_sin_fallback.is_empty(),
            "con cámara válida el pase Overlay salta el canvas Camera"
        );
        let mut fb = std::collections::HashMap::new();
        fb.insert(1, true);
        let segs_fallback =
            build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &fb);
        assert_eq!(segs_fallback.len(), 1, "en fallback D1 se pinta como Overlay");
        assert_eq!(segs_fallback[0].atlas, UiAtlasKind::Font);
        assert_eq!(segs_fallback[0].batch.vertex_count(), 6);
        // P4c (pez Opus3-m1): con {1: false} (en el mapa pero sin
        // fallback) se comporta como sin fallback: no se pinta.
        let mut fb_falso = std::collections::HashMap::new();
        fb_falso.insert(1, false);
        let segs_falso =
            build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &fb_falso);
        assert!(
            segs_falso.is_empty(),
            "con fallback=false el pase Overlay salta el canvas Camera"
        );
    }

    #[test]
    fn lote_v2_world_no_se_pinta_como_overlay() {
        // P3 (V7): el pase Overlay ya NO pinta un canvas World (lo
        // pinta el pase World como quad). El test P2c afirmaba lo
        // contrario (temporal DS-B1); ahora afirma el salto.
        use glass_core::{EntityData, RectTransformData};
        let mut scene = SceneState::default();
        let mut canvas = canvas_raiz();
        canvas
            .canvas
            .as_mut()
            .unwrap()
            .render_mode = glass_core::scene::MODO_WORLD.to_string();
        canvas.children = vec![2];
        let mut e_txt = EntityData::new(2, "texto".to_string(), Vec::new());
        e_txt.active = true;
        e_txt.parent = Some(1);
        e_txt.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [220.0, 56.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        e_txt.ui_text = Some(glass_core::UITextData {
            text: "A".to_string(),
            font_size: 16.0,
            ..Default::default()
        });
        scene.replace_entities(vec![canvas, e_txt]);

        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 800.0, 600.0, &std::collections::HashMap::new());
        assert_eq!(segs.len(), 0, "World no se pinta como Overlay (lo pinta el pase World)");
    }

    #[test]
    fn lote_v2_mundo_s_igual_1_con_referencia_distinta() {
        // P3 (V7, A1): el lote World se maqueta con s = 1 aunque la
        // referencia de la escena sea distinta del rect. Canvas World
        // con referencia [1920,1080] y rect 800×600; el hijo panel
        // (ancla centro, pivote centro, [200,100]) debe caer en
        // [300,250,200,100] — con s ≠ 1 caería en otro sitio.
        // P3c (peces: DS-M6): el raíz lleva anclas PARCIALES y
        // anchored_position ≠ 0 — colocar_documento ignora las
        // anclas del raíz (rect = [0,0,W,H] siempre), así que el
        // panel debe caer en el mismo sitio que con anclas llenas.
        use glass_core::{EntityData, RectTransformData};
        use glass_ui::derivacion::derivar_documentos;
        let mut scene = SceneState::default();
        let mut canvas = canvas_raiz();
        canvas
            .canvas
            .as_mut()
            .unwrap()
            .render_mode = glass_core::scene::MODO_WORLD.to_string();
        canvas
            .canvas
            .as_mut()
            .unwrap()
            .reference_resolution = [1920.0, 1080.0];
        canvas.rect_transform = Some(RectTransformData {
            anchored_position: [50.0, 60.0],
            size_delta: [800.0, 600.0],
            anchor_min: [0.2, 0.3],
            anchor_max: [0.8, 0.7],
            pivot: [0.5, 0.5],
        });
        canvas.children = vec![11];
        let mut panel = EntityData::new(11, "Panel".to_string(), Vec::new());
        panel.active = true;
        panel.parent = Some(1);
        panel.rect_transform = Some(RectTransformData {
            anchored_position: [0.0, 0.0],
            size_delta: [200.0, 100.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        });
        panel.ui_image = Some(glass_core::UIImageData {
            color: [1.0, 0.0, 0.0, 1.0],
            sprite: String::new(),
            style_extra: String::new(),
            ..Default::default()
        });
        scene.replace_entities(vec![canvas, panel]);

        let docs = derivar_documentos(&scene);
        assert_eq!(docs.len(), 1);
        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2_documento_mundo(&mut fonts, &imgs, &docs[0], 800.0, 600.0);
        assert_eq!(segs.len(), 1);
        let verts = segs[0].batch.vertices();
        assert_eq!(verts.len(), 6);
        let (mut xmin, mut xmax) = (f32::MAX, f32::MIN);
        let (mut ymin, mut ymax) = (f32::MAX, f32::MIN);
        for v in verts {
            xmin = xmin.min(v.pos[0]);
            xmax = xmax.max(v.pos[0]);
            ymin = ymin.min(v.pos[1]);
            ymax = ymax.max(v.pos[1]);
        }
        assert_eq!((xmin, ymin), (300.0, 250.0), "panel en [300,250] con s = 1");
        assert_eq!((xmax, ymax), (500.0, 350.0), "panel en [500,350] con s = 1");
    }

    // --- quad World (P3, V7) ---

    #[test]
    fn modelo_quad_mundo_centro() {
        // Pivote centro, sin rotación: el centro es position y el
        // modelo es T·S.
        let modelo = modelo_quad_mundo(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.5, 0.5],
            800.0,
            600.0,
            [1.0, 1.0, 1.0],
        );
        assert_eq!(&modelo[12..15], &[0.0, 0.0, 0.0]);
        assert_eq!(modelo[0], 800.0);
        assert_eq!(modelo[5], 600.0);
        assert_eq!(modelo[10], 1.0);
    }

    #[test]
    fn modelo_quad_mundo_pivote_arriba_izquierda() {
        // Pivote (0,1) = arriba-izquierda (Unity): la esquina
        // superior izquierda del quad cae en position. El offset
        // local es (-400, +300, 0); el centro queda en
        // (10+400, 20-300, 30).
        let modelo = modelo_quad_mundo(
            [10.0, 20.0, 30.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 1.0],
            800.0,
            600.0,
            [1.0, 1.0, 1.0],
        );
        assert_eq!(&modelo[12..15], &[410.0, -280.0, 30.0]);
        assert_eq!(modelo[0], 800.0);
        assert_eq!(modelo[5], 600.0);
    }

    #[test]
    fn modelo_quad_mundo_pivote_girado_180() {
        // Yaw 180° + pivote (0,1): la rotación invierte X y Z del
        // offset (-400, +300, 0) → (400, 300, 0); el centro queda en
        // (10-400, 20-300, 30) = (-390, -280, 30). La escala X del
        // modelo queda invertida (m[0] = -800).
        use glass_core::math::euler_deg_to_quat;
        let modelo = modelo_quad_mundo(
            [10.0, 20.0, 30.0],
            euler_deg_to_quat([0.0, 180.0, 0.0]),
            [0.0, 1.0],
            800.0,
            600.0,
            [1.0, 1.0, 1.0],
        );
        // La traslación pasa por el cuaternio (seno/coseno en f32):
        // con yaw 180° el error acumulado llega a ~3.4e-5 en Z
        // (m[14]), así que la tolerancia es 1e-4, no 1e-5.
        for (i, esperado) in [-390.0, -280.0, 30.0].iter().enumerate() {
            assert!(
                (modelo[12 + i] - esperado).abs() < 1e-4,
                "m[{}] = {}",
                12 + i,
                modelo[12 + i]
            );
        }
        assert!((modelo[0] + 800.0).abs() < 1e-5, "m[0] = {}", modelo[0]);
        assert!((modelo[5] - 600.0).abs() < 1e-5, "m[5] = {}", modelo[5]);
    }

    #[test]
    fn modelo_quad_mundo_escala_no_uniforme() {
        // Escala [2,1,1]: el quad mide el doble de ancho en el mundo
        // y el offset del pivote también se escala en X.
        let modelo = modelo_quad_mundo(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 1.0],
            800.0,
            600.0,
            [2.0, 1.0, 1.0],
        );
        assert_eq!(&modelo[12..15], &[800.0, -300.0, 0.0]);
        assert_eq!(modelo[0], 1600.0);
        assert_eq!(modelo[5], 600.0);
    }

    #[test]
    fn lote_v2_imagen_semitransparente_premultiplica() {
        // B2 (V7 P2b): una imagen sin sprite y con alfa 0.5 debe
        // llegar al lote con el color premultiplicado (rgb*a, a).
        use glass_core::{EntityData, RectTransformData};
        let mut scene = SceneState::default();
        let mut canvas = canvas_raiz();
        // Referencia = viewport del test (1280×720): factor 1 y rects
        // en píxeles directos (canvas_raiz trae 800×600).
        canvas
            .canvas
            .as_mut()
            .unwrap()
            .reference_resolution = [1280.0, 720.0];
        canvas.children = vec![11];
        let mut panel = EntityData::new(11, "Panel".to_string(), Vec::new());
        panel.active = true;
        panel.parent = Some(1);
        panel.rect_transform = Some(RectTransformData {
            anchored_position: [1000.0, -600.0],
            size_delta: [200.0, 100.0],
            anchor_min: [0.0, 1.0],
            anchor_max: [0.0, 1.0],
            pivot: [0.5, 0.5],
        });
        panel.ui_image = Some(glass_core::UIImageData {
            color: [0.0, 0.0, 1.0, 0.5],
            sprite: String::new(),
            style_extra: String::new(),
            ..Default::default()
        });
        scene.replace_entities(vec![canvas, panel]);

        let imgs = UiSceneImages::new();
        let mut font = atlas();
        let mut fonts = UiFonts { default: &mut font, named: &mut std::collections::HashMap::new() };
        let segs = build_canvas_batch_v2(&scene, &mut fonts, &imgs, 1280.0, 720.0, &std::collections::HashMap::new());
        assert_eq!(segs.len(), 1);
        let verts = segs[0].batch.vertices();
        assert_eq!(verts.len(), 6);
        // El quad del panel cubre (900,550)-(1100,650): buscar un
        // vértice suyo y comprobar su color premultiplicado.
        let v = verts
            .iter()
            .find(|v| v.pos[0] == 900.0 && v.pos[1] == 550.0)
            .expect("vértice del panel en (900,550)");
        assert_eq!(v.color, [0.0, 0.0, 0.5, 0.5]);
    }
}

#[cfg(test)]
mod tests_texto_v2 {
    use super::*;
    use glass_core::scene::parsear_escena;

    #[test]
    fn texto_v2_uvs_son_glifo_no_solido() {
        let json = std::fs::read_to_string("../../assets/scenes/CanvasUiTest.scene.json")
            .expect("leer escena");
        let (_v, entities) = parsear_escena(&json).expect("parsear");
        let mut scene = SceneState::default();
        scene.replace_entities(entities);
        let docs = glass_ui::derivacion::derivar_documentos(&scene);
        let doc = &docs[0];
        let colocado = glass_ui::api::colocar_documento(
            doc,
            glass_ui::api::Viewport { ancho: 1280.0, alto: 720.0 },
        );
        let mut atlas = SdfAtlas::build(include_bytes!("../../../assets/fonts/DejaVuSans.ttf"))
            .expect("atlas");
        let segs = glass_ui::pintor::pintar_documento(doc, &colocado, &glass_ui::pintor::MedidaImagenNula);
        let mut lote = UiBatch::new();
        for seg in &segs {
            if seg.modo == ModoPintado::Texto {
                push_segmento(&mut lote, &mut atlas, seg, &|_| None);
            }
        }
        assert!(!lote.vertices().is_empty(), "sin vértices de texto");
        let sol = atlas.solid_uv;
        let mut n_solido = 0usize;
        for v in lote.vertices() {
            // UV del texel sólido = (sol[0], sol[1]) en las 4 esquinas.
            if (v.uv[0] - sol[0]).abs() < 1e-6 && (v.uv[1] - sol[1]).abs() < 1e-6 {
                n_solido += 1;
            }
        }
        eprintln!(
            "vértices texto: {}, con UV sólido: {}, primer UV: {:?}",
            lote.vertices().len(),
            n_solido,
            lote.vertices().first().map(|v| v.uv)
        );
        assert_eq!(n_solido, 0, "vértices de texto con UV del texel sólido");
    }
}

#[cfg(test)]
mod tests_drag_escena {
    use super::*;
    use glass_core::scene::parsear_escena;

    /// Escena de arrastre como fixture dentro del repo (la misma
    /// escena física de P4c). Se incrusta en compilación con
    /// `include_str!`: sin rutas absolutas de la VM ni dependencia
    /// del directorio de trabajo — el CI de GitHub la tiene porque
    /// viaja en el repo (el test anterior leía una ruta absoluta de
    /// /home/hatch y era la causa de los exit 101 de P4c/P4d/f32639f).
    const ESCENA_ARRASTRE: &str =
        include_str!("../tests/fixtures/EscenaArrastre.scene.json");

    fn cerca(a: [f32; 4], b: [f32; 4]) {
        for i in 0..4 {
            assert!((a[i] - b[i]).abs() < 0.5, "rect {:?} != esperado {:?}", a, b);
        }
    }

    #[test]
    fn drag_escena_rects_paso_a_paso() {
        let (_v, entities) = parsear_escena(ESCENA_ARRASTRE).expect("parsear");
        let mut scene = SceneState::default();
        scene.replace_entities(entities);
        let vp = glass_ui::api::Viewport { ancho: 1280.0, alto: 720.0 };
        let colocar = |scene: &SceneState| {
            let docs = glass_ui::derivacion::derivar_documentos(scene);
            let doc = docs.into_iter().next().expect("doc");
            let col = glass_ui::api::colocar_documento(&doc, vp);
            let panel = col.nodos.iter().zip(doc.nodos.iter()).find(|(_, n)| n.entidad == 20).unwrap();
            let rect = panel.0.rect;
            (doc, col, rect)
        };
        let (doc, col, r0) = colocar(&scene);
        eprintln!("antes: panel rect={:?}", r0);
        // 120×120 con factor 2/3 (referencia 1920×1080 a 1280×720):
        // centro (506.67, 360), rect [466.67, 320, 80, 80].
        cerca([r0.x, r0.y, r0.ancho, r0.alto], [466.67, 320.0, 80.0, 80.0]);
        let ses = glass_ui::api::arrastre_pulsar(&doc, &col, 507.0, 360.0).expect("pulsar");
        drop(doc);
        drop(col);
        eprintln!("sesión: entidad={} anclado_inicial={:?} agarre={:?} origen={:?}", ses.entidad, ses.anclado_inicial, ses.agarre, ses.origen_inicial);
        // follow hasta el centro de la casilla, como el arrastre físico
        let nueva = ses.follow(773.0, 360.0);
        eprintln!("follow(773,360)={:?}", nueva);
        assert!((nueva[0] - 66.0).abs() < 0.5 && (nueva[1] - 0.0).abs() < 0.5,
            "follow(773,360) = {:?}, esperado [66, 0]", nueva);
        if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == 20) {
            ent.rect_transform.as_mut().unwrap().anchored_position = nueva;
        }
        let (doc2, col2, r1) = colocar(&scene);
        eprintln!("tras follow: panel rect={:?}", r1);
        cerca([r1.x, r1.y, r1.ancho, r1.alto], [644.0, 320.0, 80.0, 80.0]);
        let destino = glass_ui::api::arrastre_soltar(&doc2, &col2, 20, 773.0, 360.0).expect("destino");
        eprintln!("destino: entidad={} anclado={:?} acción={}", destino.entidad, destino.anclado, destino.accion_soltar);
        assert_eq!(destino.entidad, 21, "el destino debe ser la casilla");
        assert_eq!(destino.accion_soltar, "SoltarEnCasilla");
        assert!((destino.anclado[0] - 200.0).abs() < 0.5 && (destino.anclado[1] - 0.0).abs() < 0.5,
            "anclado destino = {:?}, esperado [200, 0]", destino.anclado);
        if let Some(ent) = scene.entities.iter_mut().find(|e| e.id == 20) {
            ent.rect_transform.as_mut().unwrap().anchored_position = destino.anclado;
        }
        let (_doc3, _col3, r2) = colocar(&scene);
        eprintln!("tras soltar: panel rect={:?}", r2);
        cerca([r2.x, r2.y, r2.ancho, r2.alto], [733.33, 320.0, 80.0, 80.0]);
        assert!(r2.ancho < 100.0, "el panel no debe estirarse: {:?}", r2);
    }
}

