use egui::{Color32, DragValue, RichText, Slider, Ui};
use glass_core::physics_material::{MaterialCombine, PhysicsMaterial};
use glass_core::scene::{validar_texto_input, MODO_CAMERA, MODO_OVERLAY, MODO_WORLD};
use glass_core::{
    AnimatorData,
    AudioSourceData, CameraData, CanvasData, CharacterData, ColliderSpec, ContentSizeFitterData,
    EntityData, GridLayoutGroupData, LayoutElementData, LayoutGroupData, LightData,
    MeshData, ParticleEmitterData, PhysicsData,
    RectMask2DData, RectTransformData, SceneState, ScriptComponentData, UIButtonData, UITextData,
    UIImageData, UIInputFieldData, UIRawImageData, UIAspectRatioFitterData,
    UIToggleData, UIToggleGroupData, UIShadowData, UIOutlineData, UIMaskData,
    UIScrollRectData, UISliderData, UIScrollbarData, UIDropdownData,
    UIColorBlockData,
    UIDragData,
};
use glass_ui::estilos::{StyleProps, TextOverflow};
use glass_ui::parser::{color_a_css, establecer_declaracion, parsear_estilo_extra};
use super::project::ArrastreAsset;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Busca los modelos que una entidad puede usar: los nombres (sin
/// extensión) de los `.glb` bajo `assets/`, que es lo que la precarga del
/// motor sube al AssetCache con esa misma clave.
/// Nombres de modelo disponibles (los .glb bajo la raíz de assets dada,
/// sin extensión). La raíz es la del proyecto abierto, no el CWD: antes
/// se escaneaba la ruta relativa `assets` y con el editor lanzado desde
/// el repo el Inspector avisaba «no está en assets/» de modelos que sí
/// estaban en el proyecto (FP_Arms, 2026-12-02).
fn scan_model_names_in(root: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<String>) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("glb"))
            {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    out.push(stem.to_string());
                }
            }
        }
    }
    let mut names = Vec::new();
    walk(root, 0, &mut names);
    // Primitivas integradas (D3): el motor las genera y las registra en
    // la caché por nombre (main.rs: cube, sphere, capsule, cylinder y
    // plane), así que son modelos válidos aunque no haya ningún .glb:
    // sin ellas el Inspector avisaba «no está en assets/» de sphere y
    // plane aunque se dibujaran bien. Un .glb del proyecto con el mismo
    // nombre gana en la caché, así que aquí el nombre solo se añade
    // (el dedup de abajo lo deja una vez).
    for prim in ["cube", "sphere", "plane", "capsule", "cylinder"] {
        names.push(prim.to_string());
    }
    names.sort();
    names.dedup();
    names
}

/// Busca los controladores que una entidad puede usar: los nombres (sin
/// extensión) de los `.animator.json` bajo `assets/animators/`.
/// Espejo de `scan_model_names_in` para la tarjeta Animator.
fn scan_animator_names_in(root: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<String>) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if let Some(nombre) = path.file_name().and_then(|n| n.to_str()) {
                const SUFIJO: &str = ".animator.json";
                if nombre.len() > SUFIJO.len() && nombre.to_ascii_lowercase().ends_with(SUFIJO) {
                    out.push(nombre[..nombre.len() - SUFIJO.len()].to_string());
                }
            }
        }
    }
    let mut names = Vec::new();
    walk(root, 0, &mut names);
    names.sort();
    names.dedup();
    names
}

/// Convierte `size` entre familias de forma (copia a nivel de módulo de
/// la que usa la sección legacy del Collider, para la materialización
/// del inferido al añadir un collider nuevo en P3):
/// · Box (half-extents) → Sphere: radio = x; → Capsule/Cylinder: [half_height = y, radio = x].
/// · Sphere (radio r) → Box: [r, r, r]; → Capsule/Cylinder: [r, r].
/// · Capsule ↔ Cylinder comparten disposición [half_height, radio]: se conserva.
fn tamano_convertido_modulo(desde: &str, hacia: &str, s: [f32; 3]) -> [f32; 3] {
    let familia = |t: &str| match t {
        "Box" => 0,
        "Sphere" => 1,
        _ => 2,
    };
    match (familia(desde), familia(hacia)) {
        (0, 1) => [s[0], 0.0, 0.0],
        (0, 2) => [s[1], s[0], 0.0],
        (1, 0) => [s[0], s[0], s[0]],
        (1, 2) => [s[0], s[0], 0.0],
        (2, 0) => [s[1], s[0], s[1]],
        (2, 1) => [s[1], 0.0, 0.0],
        _ => s,
    }
}

/// Forma que la física infiere del nombre de la malla integrada (la
/// misma regla exacta de la sección Collider: "sphere"/"capsule"/
/// "cylinder", cualquier otro nombre es Box).
fn forma_inferida_collider(modelo: &str) -> &'static str {
    match modelo {
        "sphere" => "Sphere",
        "capsule" => "Capsule",
        "cylinder" => "Cylinder",
        _ => "Box",
    }
}

/// Qué collider pide una entrada del menú «Añadir Componente» (P3).
#[derive(Clone, Copy)]
enum NuevoCollider {
    Primitiva(&'static str),
    Mesh,
}

/// Añade un collider a la entidad desde el menú «Añadir Componente»
/// (P3: cada collider es su propio componente, repetible). Crea la
/// PhysicsData si no hay; si la entidad vivía del collider inferido
/// legacy (lista vacía, sin mesh, con Collider), lo materializa primero
/// como spec para no perderlo — también al añadir el Mesh, porque fijar
/// el modo sacaría a la entidad del estado legacy.
fn anadir_collider_componente(
    entity: &mut glass_core::EntityData,
    modelo: &str,
    nuevo: NuevoCollider,
) {
    let era_collider = entity
        .physics
        .as_ref()
        .is_some_and(|p| p.has_collider);
    if entity.physics.is_none() {
        entity.physics = Some(PhysicsData {
            body_type: "Static".into(),
            has_rigidbody: false,
            has_collider: true,
            ..PhysicsData::default()
        });
    }
    let phys = entity.physics.as_mut().expect("physics recién asegurado");
    if era_collider
        && phys.colliders.is_empty()
        && phys.mesh_collider == glass_core::MeshColliderMode::None
    {
        let forma = forma_inferida_collider(modelo);
        let spec = glass_core::ColliderSpec {
            shape: forma.to_string(),
            size: tamano_convertido_modulo("Box", forma, phys.box_extents),
            offset: phys.box_offset,
            is_trigger: phys.is_trigger,
            material: String::new(),
            direction: "Y".to_string(),
            ..Default::default()
        };
        phys.colliders.push(spec);
    }
    phys.has_collider = true;
    match nuevo {
        NuevoCollider::Primitiva(forma) => {
            phys.anadir_collider(glass_core::spec_por_defecto(forma));
        }
        NuevoCollider::Mesh => {
            // Diseño §6.3: el alta de Mesh Collider nace en TriMesh
            // (Convex se marca después en el Inspector si se quiere).
            phys.mesh_collider = glass_core::MeshColliderMode::TriMesh;
        }
    }
    if !entity.components.iter().any(|c| c == "Collider") {
        entity.components.push("Collider".into());
    }
}

/// Las cinco entradas de collider del menú «Añadir Componente» (P3).
/// Devuelve true si se añadió algo (el llamador cierra el menú).
fn botones_collider_menu(
    ui: &mut Ui,
    entity: &mut glass_core::EntityData,
    modelo: &str,
    q: &str,
) -> bool {
    let coincide = |nombre: &str| q.is_empty() || nombre.to_lowercase().contains(q);
    let hay_mesh = entity
        .physics
        .as_ref()
        .is_some_and(|p| p.mesh_collider != glass_core::MeshColliderMode::None);
    for (nombre, etiqueta, forma) in [
        ("Box Collider", "🧊 Box Collider", "Box"),
        ("Sphere Collider", "🧊 Sphere Collider", "Sphere"),
        ("Capsule Collider", "🧊 Capsule Collider", "Capsule"),
        ("Cylinder Collider", "🧊 Cylinder Collider", "Cylinder"),
    ] {
        if coincide(nombre) && ui.button(etiqueta).clicked() {
            anadir_collider_componente(entity, modelo, NuevoCollider::Primitiva(forma));
            return true;
        }
    }
    if !hay_mesh && coincide("Mesh Collider") && ui.button("🧊 Mesh Collider").clicked() {
        anadir_collider_componente(entity, modelo, NuevoCollider::Mesh);
        return true;
    }
    false
}

/// ¿La entidad ya tiene un collider de esta forma (o el de malla)?
fn tiene_collider_forma(entity: &glass_core::EntityData, forma: &str) -> bool {
    entity.physics.as_ref().is_some_and(|p| {
        if forma == "Mesh" {
            p.mesh_collider != glass_core::MeshColliderMode::None
        } else {
            p.colliders.iter().any(|c| c.shape == forma)
        }
    })
}

/// [RequireComponent]: asegura en la entidad los componentes que la
/// clase del script exige y que el motor sabe crear, con las mismas
/// altas que da el menú «Añadir Componente». Es idempotente (solo
/// añade lo que falta), así que la tarjeta lo llama al pintar: cubrir
/// el requisito es también lo que impide quitarlo mientras el script
/// siga puesto, como en Unity. Los requisitos sin equivalente directo
/// (otros scripts — la entidad admite un solo script — o componentes
/// que el motor no tiene) no se fuerzan.
fn asegurar_componentes_requeridos(
    entity: &mut glass_core::EntityData,
    modelo: &str,
    requeridos: &[crate::panels::script_fields::ComponenteRequerido],
) {
    for req in requeridos {
        match req.name.as_str() {
            "Rigidbody" => match entity.physics.as_mut() {
                None => {
                    entity.physics = Some(PhysicsData {
                        has_rigidbody: true,
                        has_collider: false,
                        ..PhysicsData::default()
                    });
                    entity.components.push("RigidBody".into());
                }
                Some(phys) if !phys.has_rigidbody => {
                    phys.has_rigidbody = true;
                    if phys.body_type == "Static" {
                        phys.body_type = "Dynamic".into();
                    }
                    entity.components.push("RigidBody".into());
                }
                _ => {}
            },
            "BoxCollider" if !tiene_collider_forma(entity, "Box") => {
                anadir_collider_componente(entity, modelo, NuevoCollider::Primitiva("Box"));
            }
            "SphereCollider" if !tiene_collider_forma(entity, "Sphere") => {
                anadir_collider_componente(entity, modelo, NuevoCollider::Primitiva("Sphere"));
            }
            "CapsuleCollider" if !tiene_collider_forma(entity, "Capsule") => {
                anadir_collider_componente(entity, modelo, NuevoCollider::Primitiva("Capsule"));
            }
            "CylinderCollider" if !tiene_collider_forma(entity, "Cylinder") => {
                anadir_collider_componente(entity, modelo, NuevoCollider::Primitiva("Cylinder"));
            }
            "MeshCollider" if !tiene_collider_forma(entity, "Mesh") => {
                anadir_collider_componente(entity, modelo, NuevoCollider::Mesh);
            }
            "AudioSource" if entity.audio.is_none() => {
                entity.audio = Some(AudioSourceData::default());
                entity.components.push("AudioSource".into());
            }
            "Camera" if entity.camera.is_none() => {
                entity.camera = Some(CameraData::default());
                entity.components.push("Camera".into());
            }
            "Light" if entity.light.is_none() => {
                entity.light = Some(LightData::default());
                entity.components.push("Light".into());
            }
            "CharacterController" if entity.character.is_none() => {
                entity.character = Some(CharacterData::default());
                entity.components.push("CharacterController".into());
            }
            "MeshRenderer" if entity.mesh.is_none() => {
                entity.mesh = Some(MeshData::default());
                entity.components.push("MeshRenderer".into());
                entity.components.push("Material".into());
            }
            "RectTransform" if entity.rect_transform.is_none() => {
                entity.rect_transform = Some(RectTransformData::default());
                entity.components.push("RectTransform".into());
            }
            "Canvas" if entity.canvas.is_none() => {
                entity.canvas = Some(CanvasData::default());
                entity.components.push("Canvas".into());
            }
            _ => {}
        }
    }
}

/// Acción estructural pedida desde una sección de collider (P3): se
/// recoge mientras se pinta y se aplica después, para no mutar la lista
/// durante la iteración.
#[derive(Clone)]
pub enum AccionCollider {
    /// Copia el spec al portapapeles de colliders del Inspector.
    CopiarSpec(glass_core::ColliderSpec),
    /// Sustituye el spec `i` por el del portapapeles (con la lista
    /// vacía —sección virtual— materializa: push del pegado).
    PegarEn(usize),
    /// Inserta el portapapeles como spec nuevo tras el spec `i`.
    PegarComoNuevo(usize),
    Duplicar(usize),
    Quitar(usize),
    QuitarMesh,
}

/// Convierte `size` entre familias de forma: Box (half-extents) →
/// Sphere [radio=x]; → Capsule/Cylinder [half_height=y, radio=x].
/// Sphere → Box [r,r,r]; → Capsule/Cylinder [r,r]. Capsule/Cylinder
/// ([half_height, radio]) → Box [r, hh, r]; → Sphere radio=r.
/// Capsule ↔ Cylinder comparten disposición: se conserva.
pub fn tamano_convertido(desde: &str, hacia: &str, s: [f32; 3]) -> [f32; 3] {
    let familia = |t: &str| match t {
        "Box" => 0,
        "Sphere" => 1,
        _ => 2,
    };
    match (familia(desde), familia(hacia)) {
        (0, 1) => [s[0], 0.0, 0.0],
        (0, 2) => [s[1], s[0], 0.0],
        (1, 0) => [s[0], s[0], s[0]],
        (1, 2) => [s[0], s[0], 0.0],
        (2, 0) => [s[1], s[0], s[1]],
        (2, 1) => [s[1], 0.0, 0.0],
        _ => s,
    }
}

/// El spec que representa el collider heredado de lista vacía (la vía
/// sin specs): forma inferida del modelo, tamaño convertido desde
/// `box_extents`, centro `box_offset` y trigger del cuerpo.
pub fn spec_virtual(phys: &PhysicsData, modelo: &str) -> ColliderSpec {
    let shape = match modelo {
        "sphere" => "Sphere",
        "capsule" => "Capsule",
        "cylinder" => "Cylinder",
        _ => "Box",
    };
    ColliderSpec {
        shape: shape.to_string(),
        size: if modelo == "plane" {
            glass_core::primitives::PLANE_COLLIDER_HALF_EXTENTS
        } else {
            tamano_convertido("Box", shape, phys.box_extents)
        },
        offset: phys.box_offset,
        is_trigger: phys.is_trigger,
        material: String::new(),
        direction: "Y".to_string(),
        ..Default::default()
    }
}

/// Aplica las acciones estructurales de un frame sobre la lista de
/// colliders, reconstruyéndola una vez para que los índices (referidos
/// a la lista original) no se desplacen entre acciones del mismo
/// frame. `CopiarSpec` se ignora: lo resuelve el llamador. Devuelve
/// true si al final no quedan specs ni Mesh Collider.
pub fn aplicar_acciones_colliders(
    phys: &mut PhysicsData,
    acciones: &[AccionCollider],
    portapapeles: Option<&ColliderSpec>,
) -> bool {
    // Comparaciones por patrón: el enum no deriva PartialEq porque
    // ColliderSpec no lo implementa.
    let quitar = |i: usize| {
        acciones
            .iter()
            .any(|a| matches!(a, AccionCollider::Quitar(j) if *j == i))
    };
    let pegar_en = |i: usize| {
        acciones
            .iter()
            .any(|a| matches!(a, AccionCollider::PegarEn(j) if *j == i))
    };
    let pegar_nuevo = |i: usize| {
        acciones
            .iter()
            .any(|a| matches!(a, AccionCollider::PegarComoNuevo(j) if *j == i))
    };
    let duplicar = |i: usize| {
        acciones
            .iter()
            .any(|a| matches!(a, AccionCollider::Duplicar(j) if *j == i))
    };

    let originales = std::mem::take(&mut phys.colliders);
    let mut resultantes = Vec::new();

    let materializa_virtual =
        originales.is_empty() && portapapeles.is_some() && (pegar_en(0) || pegar_nuevo(0));
    if materializa_virtual {
        if let Some(copiado) = portapapeles {
            resultantes.push(copiado.clone());
        }
    } else {
        for (i, spec) in originales.into_iter().enumerate() {
            if quitar(i) {
                continue;
            }
            let resultante = if pegar_en(i) {
                portapapeles.cloned().unwrap_or(spec)
            } else {
                spec
            };
            resultantes.push(resultante.clone());
            if duplicar(i) {
                resultantes.push(resultante);
            }
            if pegar_nuevo(i) {
                if let Some(copiado) = portapapeles {
                    resultantes.push(copiado.clone());
                }
            }
        }
    }

    phys.colliders = resultantes;

    if acciones
        .iter()
        .any(|a| matches!(a, AccionCollider::QuitarMesh))
    {
        phys.mesh_collider = glass_core::MeshColliderMode::None;
    }

    phys.colliders.is_empty() && phys.mesh_collider == glass_core::MeshColliderMode::None
}


// ======================================================================
// P6: portapapeles de componentes, cabeceras con menú contextual y ✕,
// y el candado de escala proporcional del Transform.
// ======================================================================

/// Componentes del Inspector que participan en copiar/pegar y en el
/// botón ✕ de la cabecera. Rigidbody y Collider comparten PhysicsData:
/// cada uno copia solo su parte de campos.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TipoComponente {
    Transform,
    MeshRenderer,
    Animator,
    Rigidbody,
    ParticleEmitter,
    Collider,
    CharacterController,
    Camera,
    Light,
    Ambiente,
    Post,
    Script,
    AudioSource,
    Canvas,
    RectTransform,
    Texto,
    Boton,
    Imagen,
    InputField,
    Toggle,
    ToggleGroup,
    Slider,
    Scrollbar,
    Dropdown,
    Shadow,
    Outline,
    Mask,
    ScrollRect,
    DragDrop,
    LayoutGroup,
    LayoutElement,
    ContentSizeFitter,
    AspectRatioFitter,
    GridLayoutGroup,
    RectMask2D,
    RawImage,
}

impl TipoComponente {
    /// Nombre tal como aparece en `EntityData::components`.
    pub fn nombre(self) -> &'static str {
        match self {
            TipoComponente::Transform => "Transform",
            TipoComponente::MeshRenderer => "MeshRenderer",
            TipoComponente::Animator => "Animator",
            TipoComponente::ParticleEmitter => "ParticleEmitter",
            TipoComponente::Rigidbody => "Rigidbody",
            TipoComponente::Collider => "Collider",
            TipoComponente::CharacterController => "CharacterController",
            TipoComponente::Camera => "Camera",
            TipoComponente::Light => "Light",
            TipoComponente::Ambiente => "Ambiente",
            TipoComponente::Post => "Post",
            TipoComponente::Script => "Script",
            TipoComponente::AudioSource => "AudioSource",
            TipoComponente::Canvas => "Canvas",
            TipoComponente::RectTransform => "RectTransform",
            TipoComponente::Texto => "Text",
            TipoComponente::Boton => "Button",
            TipoComponente::Imagen => "Image",
            TipoComponente::InputField => "InputField",
            TipoComponente::Toggle => "Toggle",
            TipoComponente::ToggleGroup => "ToggleGroup",
            TipoComponente::Slider => "Slider",
            TipoComponente::Scrollbar => "Scrollbar",
            TipoComponente::Dropdown => "Dropdown",
            TipoComponente::Shadow => "Shadow",
            TipoComponente::Outline => "Outline",
            TipoComponente::Mask => "Mask",
            TipoComponente::ScrollRect => "ScrollRect",
            TipoComponente::DragDrop => "DragDrop",
            TipoComponente::LayoutGroup => "LayoutGroup",
            TipoComponente::LayoutElement => "LayoutElement",
            TipoComponente::ContentSizeFitter => "ContentSizeFitter",
            TipoComponente::AspectRatioFitter => "AspectRatioFitter",
            TipoComponente::GridLayoutGroup => "GridLayoutGroup",
            TipoComponente::RectMask2D => "RectMask2D",
            TipoComponente::RawImage => "RawImage",
        }
    }
}

/// Lo copiado con «Copiar datos» (es_componente = false: solo se puede
/// pegar sobre el mismo tipo) o con «Copiar componente» (true: se puede
/// pegar como componente nuevo en cualquier entidad).
#[derive(Clone, Debug)]
pub struct PortapapelesComponente {
    pub tipo: TipoComponente,
    pub json: String,
    pub es_componente: bool,
}

/// Lo que el usuario pidió desde la cabecera de un componente: se
/// recoge mientras se pinta y se aplica después de la sección, como el
/// resto de acciones diferidas del Inspector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccionCabecera {
    Nada,
    Quitar,
    CopiarDatos,
    CopiarComponente,
    PegarDatos,
    PegarComoNuevo,
    Reset,
    MoverArriba,
    MoverAbajo,
}

fn a_json<T: serde::Serialize>(v: &T) -> Option<String> {
    serde_json::to_string(v).ok()
}

fn registrar_nombre(components: &mut Vec<String>, nombre: &str) {
    if !components.iter().any(|c| c == nombre) {
        components.push(nombre.to_string());
    }
}

fn sustituir<T: serde::de::DeserializeOwned>(slot: &mut Option<T>, json: &str) -> bool {
    if slot.is_none() {
        return false;
    }
    match serde_json::from_str(json) {
        Ok(v) => {
            *slot = Some(v);
            true
        }
        Err(_) => false,
    }
}

fn crear<T: serde::de::DeserializeOwned>(
    slot: &mut Option<T>,
    json: &str,
    components: &mut Vec<String>,
    nombre: &str,
) -> bool {
    if slot.is_some() {
        return false;
    }
    let Ok(v) = serde_json::from_str(json) else {
        return false;
    };
    *slot = Some(v);
    registrar_nombre(components, nombre);
    true
}

/// Bloque «Estilo CSS» del Inspector (V4a): campos tipados para el
/// conjunto cerrado de StyleProps que entiende el pintor, el texto CSS
/// extra editable y los avisos de parseo en vivo (G-AUTOR4). Los campos
/// escriben de vuelta en el `style_extra` de la componente que posee el
/// estilo efectivo; los avisos se recalculan en cada frame.
fn bloque_estilo_css(ui: &mut Ui, css: &mut String, id_salt: &str) {
    // Bloque desplegable propio (Fase B): abierto solo si hay estilo
    // escrito, para no alargar la tarjeta cuando no se usa.
    egui::CollapsingHeader::new(RichText::new("Estilo CSS").small().italics())
        .id_salt(format!("bloque_css_{id_salt}"))
        .default_open(!css.trim().is_empty())
        .show(ui, |ui| bloque_estilo_css_cuerpo(ui, css, id_salt))
        .header_response
        .on_hover_text("El CSS manda sobre los campos del componente");
}

fn bloque_estilo_css_cuerpo(ui: &mut Ui, css: &mut String, id_salt: &str) {
    let extra = parsear_estilo_extra(css);
    let estilos = extra.base;

    egui::Grid::new(format!("css_grid_{id_salt}"))
        .num_columns(2)
        .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            // border-radius: 4 esquinas, en dos filas (el panel es estrecho y
            // las cuatro en una fila se salen por la derecha).
            let mut radios = estilos.border_radius.unwrap_or([0.0; 4]);
            for (n_fila, esquinas) in [[("TL", 0), ("TR", 1)], [("BR", 2), ("BL", 3)]]
                .into_iter()
                .enumerate()
            {
                if n_fila == 0 {
                    etiqueta_fija(ui, "Radio esquinas:");
                } else {
                    etiqueta_fija(ui, "");
                }
                let cambio = ui.columns(2, |cols| {
                    let mut cambio = false;
                    for (col, (etiqueta, i)) in esquinas.into_iter().enumerate() {
                        cambio |= cols[col]
                            .horizontal(|ui| {
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut radios[i])
                                        .speed(0.5)
                                        .range(0.0..=200.0)
                                        .prefix(format!("{etiqueta}: "))
                                        .suffix(" px"),
                                )
                                .changed()
                            })
                            .inner;
                    }
                    cambio
                });
                if cambio {
                    *css = establecer_declaracion(
                        css,
                        "border-radius",
                        &format!(
                            "{}px {}px {}px {}px",
                            radios[0], radios[1], radios[2], radios[3]
                        ),
                    );
                }
                ui.end_row();
            }

            // background-color.
            let mut fondo = estilos.background_color.unwrap_or([0.0, 0.0, 0.0, 1.0]);
            etiqueta_fija(ui, "Fondo:");
            if ui.color_edit_button_rgba_unmultiplied(&mut fondo).changed() {
                *css = establecer_declaracion(css, "background-color", &color_a_css(fondo));
            }
            ui.end_row();

            // background: degradado de 2 paradas (ángulo CSS + 2 colores).
            if let Some((ang_motor, paradas)) = estilos.background_gradient {
                if paradas.len() == 2 {
                    let mut ang_css = ang_motor + 90.0;
                    let mut c0 = paradas[0];
                    let mut c1 = paradas[1];
                    etiqueta_fija(ui, "Degradado:");
                    ui.horizontal(|ui| {
                        let mut cambio = ui
                            .add(DragValue::new(&mut ang_css).speed(1.0).suffix("°"))
                            .changed();
                        cambio |= ui.color_edit_button_rgba_unmultiplied(&mut c0).changed();
                        cambio |= ui.color_edit_button_rgba_unmultiplied(&mut c1).changed();
                        if cambio {
                            *css = establecer_declaracion(
                                css,
                                "background",
                                &format!(
                                    "linear-gradient({}deg, {}, {})",
                                    ang_css.round() as i32,
                                    color_a_css(c0),
                                    color_a_css(c1)
                                ),
                            );
                        }
                    });
                    ui.end_row();
                }
            }

            // border: ancho + color.
            let (mut ancho_borde, mut color_borde) = estilos.border.unwrap_or((0.0, [0.0, 0.0, 0.0, 1.0]));
            etiqueta_fija(ui, "Borde:");
            ui.horizontal(|ui| {
                let mut cambio = ui
                    .add(
                        DragValue::new(&mut ancho_borde)
                            .speed(0.5)
                            .range(0.0..=50.0)
                            .suffix(" px"),
                    )
                    .changed();
                cambio |= ui.color_edit_button_rgba_unmultiplied(&mut color_borde).changed();
                if cambio {
                    *css = establecer_declaracion(
                        css,
                        "border",
                        &format!("{}px {}", ancho_borde, color_a_css(color_borde)),
                    );
                }
            });
            ui.end_row();

            // opacity.
            let mut opacidad = estilos.opacity.unwrap_or(1.0);
            etiqueta_fija(ui, "Opacidad:");
            if ui
                .add_sized(
                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                    DragValue::new(&mut opacidad).speed(0.01).range(0.0..=1.0),
                )
                .changed()
            {
                *css = establecer_declaracion(css, "opacity", &format!("{opacidad:.2}"));
            }
            ui.end_row();

            // letter-spacing.
            let mut espaciado = estilos.letter_spacing.unwrap_or(0.0);
            etiqueta_fija(ui, "Espaciado letras:");
            if ui
                .add_sized(
                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                    DragValue::new(&mut espaciado).speed(0.5).range(0.0..=50.0).suffix(" px"),
                )
                .changed()
            {
                *css = establecer_declaracion(css, "letter-spacing", &format!("{espaciado}px"));
            }
            ui.end_row();

            // text-overflow.
            let overflow_txt = estilos.text_overflow.unwrap_or(TextOverflow::Envolver);
            etiqueta_fija(ui, "Desbordamiento:");
            let etiqueta = match overflow_txt {
                TextOverflow::Envolver => "Envolver",
                TextOverflow::Truncar => "Truncar",
                TextOverflow::PuntosSuspensivos => "Puntos suspensivos",
            };
            egui::ComboBox::from_id_salt("css_text_overflow")
                .selected_text(etiqueta)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    if ui.selectable_label(matches!(overflow_txt, TextOverflow::Envolver), "Envolver").clicked() {
                        *css = establecer_declaracion(css, "text-overflow", "wrap");
                    }
                    if ui.selectable_label(matches!(overflow_txt, TextOverflow::Truncar), "Truncar").clicked() {
                        *css = establecer_declaracion(css, "text-overflow", "truncate");
                    }
                    if ui.selectable_label(matches!(overflow_txt, TextOverflow::PuntosSuspensivos), "Puntos suspensivos").clicked() {
                        *css = establecer_declaracion(css, "text-overflow", "ellipsis");
                    }
                });
            ui.end_row();

            // overflow (visible/hidden): el parser lo guarda como texto.
            let overflow_oculto = estilos.overflow.as_deref() == Some("hidden");
            etiqueta_fija(ui, "Recorte:");
            let etiqueta = if overflow_oculto { "Oculto" } else { "Visible" };
            egui::ComboBox::from_id_salt("css_overflow")
                .selected_text(etiqueta)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    if ui.selectable_label(!overflow_oculto, "Visible").clicked() {
                        *css = establecer_declaracion(css, "overflow", "visible");
                    }
                    if ui.selectable_label(overflow_oculto, "Oculto").clicked() {
                        *css = establecer_declaracion(css, "overflow", "hidden");
                    }
                });
            ui.end_row();

            // width / height / min / max (px).
            for (prop, etiqueta, valor) in [
                ("width", "Ancho", estilos.width),
                ("height", "Alto", estilos.height),
                ("min-width", "Mín. ancho", estilos.min_width),
                ("min-height", "Mín. alto", estilos.min_height),
                ("max-width", "Máx. ancho", estilos.max_width),
                ("max-height", "Máx. alto", estilos.max_height),
            ] {
                let mut px = match valor {
                    Some(glass_ui::estilos::Dimension::Px(v)) => v,
                    _ => 0.0,
                };
                etiqueta_fija(ui, &format!("{etiqueta}:"));
                if ui
                    .add_sized(
                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                        DragValue::new(&mut px).speed(1.0).range(0.0..=4000.0).suffix(" px"),
                    )
                    .changed()
                {
                    *css = establecer_declaracion(css, prop, &format!("{px}px"));
                }
                ui.end_row();
            }

            // aspect-ratio (W / H).
            let ratio = estilos.aspect_ratio.unwrap_or(0.0);
            let mut ratio_w = ratio;
            let mut ratio_h = 1.0f32;
            etiqueta_fija(ui, "Proporción:");
            let cambio = ui.columns(2, |cols| {
                let mut cambio = false;
                cambio |= cols[0]
                    .horizontal(|ui| {
                        ui.add_sized(
                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                            DragValue::new(&mut ratio_w).speed(0.1).range(0.0..=100.0).prefix("W: "),
                        )
                        .changed()
                    })
                    .inner;
                cambio |= cols[1]
                    .horizontal(|ui| {
                        ui.add_sized(
                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                            DragValue::new(&mut ratio_h).speed(0.1).range(0.1..=100.0).prefix("H: "),
                        )
                        .changed()
                    })
                    .inner;
                cambio
            });
            if cambio && ratio_w > 0.0 {
                *css = establecer_declaracion(css, "aspect-ratio", &format!("{ratio_w} / {ratio_h}"));
            }
            ui.end_row();
        });

    // box-shadow: dx dy blur + color. Fuera del Grid a propósito: sus 3
    // DragValues + la muestra suman ~300 px y no caben en la columna de
    // valor (156 px); dentro del Grid inflaban la columna entera (medido
    // por diagnóstico: 482.75 px) y descolocaban Radio/Proporción. Aquí
    // queda como antes de C: etiqueta alineada a 973 y valores en horizontal
    // (la muestra puede quedar cortada en el borde, como antes).
    let mut sombra = estilos.box_shadow;
    ui.horizontal(|ui| {
        etiqueta_fija(ui, "Sombra:");
        let mut cambio = false;
        if let Some(s) = sombra.as_mut() {
            cambio |= ui.add(DragValue::new(&mut s.dx).speed(0.5).prefix("X: ").suffix(" px")).changed();
            cambio |= ui.add(DragValue::new(&mut s.dy).speed(0.5).prefix("Y: ").suffix(" px")).changed();
            cambio |= ui.add(DragValue::new(&mut s.desenfoque).speed(0.5).range(0.0..=100.0).prefix("Blur: ").suffix(" px")).changed();
            cambio |= ui.color_edit_button_rgba_unmultiplied(&mut s.color).changed();
        } else {
            let mut dx = 0.0f32;
            let mut dy = 0.0f32;
            let mut blur = 0.0f32;
            let mut c = [0.0, 0.0, 0.0, 1.0];
            cambio |= ui.add(DragValue::new(&mut dx).speed(0.5).prefix("X: ").suffix(" px")).changed();
            cambio |= ui.add(DragValue::new(&mut dy).speed(0.5).prefix("Y: ").suffix(" px")).changed();
            cambio |= ui.add(DragValue::new(&mut blur).speed(0.5).range(0.0..=100.0).prefix("Blur: ").suffix(" px")).changed();
            cambio |= ui.color_edit_button_rgba_unmultiplied(&mut c).changed();
            if cambio {
                sombra = Some(glass_ui::estilos::Sombra { dx, dy, desenfoque: blur, color: c });
            }
        }
        if cambio {
            if let Some(s) = sombra {
                *css = establecer_declaracion(
                    css,
                    "box-shadow",
                    &format!("{}px {}px {}px {}", s.dx, s.dy, s.desenfoque, color_a_css(s.color)),
                );
            }
        }
    });

    // Texto CSS extra + avisos en vivo.
    ui.label("CSS extra:");
    ui.text_edit_multiline(css);
    for aviso in &extra.avisos {
        ui.label(RichText::new(aviso).color(Color32::from_rgb(255, 120, 120)).small());
    }
    if extra.hover != StyleProps::default()
        || extra.active != StyleProps::default()
        || extra.disabled != StyleProps::default()
        || extra.focus != StyleProps::default()
        || extra.selected != StyleProps::default()
    {
        ui.label(
            RichText::new("Los bloques :hover / :active / :disabled / :focus / :selected se aplican en runtime según el estado del control.")
                .small()
                .italics(),
        );
    }
}


/// Deja un PhysicsData sin parte Collider (para extraer solo el RB).
fn neutralizar_collider(p: &mut PhysicsData) {
    p.has_collider = false;
    p.colliders.clear();
    p.mesh_collider = glass_core::MeshColliderMode::None;
}

/// Copia solo la parte Rigidbody de `src` en `dst` y activa el flag.
/// Los campos de capa/colisión son del cuerpo entero y no se tocan.
fn copiar_parte_rb(dst: &mut PhysicsData, src: &PhysicsData) {
    dst.body_type = src.body_type.clone();
    dst.mass = src.mass;
    dst.linear_damping = src.linear_damping;
    dst.angular_damping = src.angular_damping;
    dst.use_gravity = src.use_gravity;
    dst.constraints = src.constraints;
    dst.ccd = src.ccd;
    dst.interpolate = src.interpolate;
    dst.solver_iterations = src.solver_iterations;
    dst.solver_velocity_iterations = src.solver_velocity_iterations;
    dst.max_depenetration_velocity = src.max_depenetration_velocity;
    dst.automatic_center_of_mass = src.automatic_center_of_mass;
    dst.automatic_inertia_tensor = src.automatic_inertia_tensor;
    dst.include_layers = src.include_layers;
    dst.exclude_layers = src.exclude_layers;
    dst.has_rigidbody = true;
}

/// Copia solo la parte Collider de `src` en `dst` y activa el flag.
fn copiar_parte_collider(dst: &mut PhysicsData, src: &PhysicsData) {
    dst.colliders = src.colliders.clone();
    dst.mesh_collider = src.mesh_collider;
    dst.box_extents = src.box_extents;
    dst.box_offset = src.box_offset;
    dst.is_trigger = src.is_trigger;
    // Copia del legado de fricción/rebote (Option) y de los campos nuevos del Mesh Collider.
    dst.legacy_friction = src.legacy_friction;
    dst.legacy_restitution = src.legacy_restitution;
    dst.mesh_collider_material = src.mesh_collider_material.clone();
    dst.mesh_collider_is_trigger = src.mesh_collider_is_trigger;
    dst.mesh_collider_include_layers = src.mesh_collider_include_layers;
    dst.mesh_collider_exclude_layers = src.mesh_collider_exclude_layers;
    dst.mesh_collider_layer_override_priority =
        src.mesh_collider_layer_override_priority;
    dst.has_collider = true;
}

/// Foto serializable del componente Script (nombre + datos): la entidad
/// lo guarda en dos campos y el portapapeles lo trata como uno solo.
#[derive(serde::Serialize, serde::Deserialize)]
struct ScriptFoto {
    script: Option<String>,
    data: Option<ScriptComponentData>,
}

/// JSON del componente `tipo` de la entidad, o None si no lo tiene.
/// Un control consolida al soltar el arrastre, al hacer clic sin
/// arrastrar (pista del slider) o al perder el foco (Enter, teclado).
fn control_consolidado(r: &egui::Response) -> bool {
    r.drag_stopped() || r.clicked() || r.lost_focus()
}

/// Nombre visible de una regla de combinación (el mismo que
/// serializa serde en el archivo).
fn etiqueta_combine(regla: MaterialCombine) -> &'static str {
    match regla {
        MaterialCombine::Average => "Average",
        MaterialCombine::Minimum => "Minimum",
        MaterialCombine::Multiply => "Multiply",
        MaterialCombine::Maximum => "Maximum",
    }
}

/// Desplegable de MaterialCombine. Devuelve true si el usuario eligió
/// una opción (la consolidación de un combo es la propia elección).
fn combo_regla(ui: &mut Ui, etiqueta: &str, regla: &mut MaterialCombine) -> bool {
    let mut elegido = false;
    egui::ComboBox::from_label(etiqueta)
        .selected_text(etiqueta_combine(*regla))
        .show_ui(ui, |ui| {
            for opcion in [
                MaterialCombine::Average,
                MaterialCombine::Minimum,
                MaterialCombine::Multiply,
                MaterialCombine::Maximum,
            ] {
                if ui
                    .selectable_label(*regla == opcion, etiqueta_combine(opcion))
                    .clicked()
                {
                    *regla = opcion;
                    elegido = true;
                }
            }
        });
    elegido
}

/// Ruta relativa a Assets con separadores '/'. Fuera de Assets, la
/// ruta completa con '/'.
fn referencia_physmat(ruta: &Path, assets_root: &Path) -> String {
    if let Ok(rel) = ruta.strip_prefix(assets_root) {
        let partes: Vec<String> = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        if !partes.is_empty() {
            return partes.join("/");
        }
    }
    ruta.to_string_lossy().replace('\\', "/")
}

/// Nombre del archivo sin la extensión ".physmat.json".
fn nombre_physmat(ruta: &Path) -> String {
    const SUFIJO: &str = ".physmat.json";
    let nombre = ruta
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if nombre.len() > SUFIJO.len() && nombre.to_ascii_lowercase().ends_with(SUFIJO) {
        nombre[..nombre.len() - SUFIJO.len()].to_string()
    } else {
        nombre
    }
}

/// Nombre del archivo sin el sufijo ".material.json"; None si no lo tiene.
pub fn nombre_material(ruta: &Path) -> Option<String> {
    const SUFIJO: &str = ".material.json";
    let nombre = ruta
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())?;
    if nombre.len() > SUFIJO.len() && nombre.to_ascii_lowercase().ends_with(SUFIJO) {
        Some(nombre[..nombre.len() - SUFIJO.len()].to_string())
    } else {
        None
    }
}

/// Entidades de la escena abierta que usan el material `nombre` (por el
/// campo `mesh.material` o por `mesh.materials[i]`). Formato:
/// "NombreEntidad — material" / "NombreEntidad — materials[i]".
fn referencias_a_material(scene: &SceneState, nombre: &str) -> Vec<String> {
    let mut resultado: Vec<String> = Vec::new();
    if nombre.is_empty() {
        return resultado;
    }
    for entidad in &scene.entities {
        let Some(mesh) = &entidad.mesh else {
            continue;
        };
        if mesh.material == nombre {
            resultado.push(format!("{} — material", entidad.name));
        }
        if let Some(materials) = &mesh.materials {
            for (i, m) in materials.iter().enumerate() {
                if m == nombre {
                    resultado.push(format!("{} — materials[{i}]", entidad.name));
                }
            }
        }
    }
    resultado
}

/// Lista las referencias de los `.physmat.json` del proyecto,
/// relativas a la raíz de Assets con '/', ordenadas y sin duplicados.
/// Los errores de lectura se ignoran (una carpeta ilegible no aporta).
pub fn listar_physmats(assets_root: &Path) -> Vec<String> {
    fn recorrer(directorio: &Path, assets_root: &Path, referencias: &mut Vec<String>) {
        let Ok(entradas) = std::fs::read_dir(directorio) else {
            return;
        };
        for entrada in entradas.flatten() {
            let Ok(tipo) = entrada.file_type() else {
                continue;
            };
            if tipo.is_dir() {
                recorrer(&entrada.path(), assets_root, referencias);
            } else if tipo.is_file() {
                let nombre = entrada.file_name();
                if glass_core::physics_material::es_physmat(nombre.to_string_lossy().as_ref()) {
                    referencias.push(referencia_physmat(&entrada.path(), assets_root));
                }
            }
        }
    }

    let mut referencias = Vec::new();
    recorrer(assets_root, assets_root, &mut referencias);
    referencias.sort();
    referencias.dedup();
    referencias
}

/// Indica si `nombre` tiene extensión de imagen (png, jpg o jpeg),
/// sin distinguir mayúsculas y usando solo el nombre de archivo.
pub fn es_imagen(nombre: &str) -> bool {
    let ruta = Path::new(nombre);
    let Some(nombre_archivo) = ruta.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(stem) = ruta.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some(ext) = ruta.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if stem.is_empty() || (nombre_archivo.starts_with('.') && stem == nombre_archivo) {
        return false;
    }
    matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg")
}

/// Lista las imágenes de `assets_root`, con referencias relativas y
/// separadores '/'.
pub fn listar_imagenes(assets_root: &Path) -> Vec<String> {
    fn recorrer(dir: &Path, root: &Path, referencias: &mut Vec<String>) {
        let Ok(entradas) = std::fs::read_dir(dir) else {
            return;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            if ruta.is_dir() {
                recorrer(&ruta, root, referencias);
            } else if let Some(nombre) = ruta.file_name().and_then(|n| n.to_str()) {
                if es_imagen(nombre) {
                    referencias.push(referencia_physmat(&ruta, root));
                }
            }
        }
    }

    let mut referencias = Vec::new();
    recorrer(assets_root, assets_root, &mut referencias);
    referencias.sort();
    referencias.dedup();
    referencias
}

/// Convierte una ruta arrastrada en referencia relativa a `assets_root`
/// si es una imagen dentro de la raíz.
pub fn ref_de_arrastre_imagen(ruta: &Path, assets_root: &Path) -> Option<String> {
    if !es_imagen(ruta.file_name()?.to_str()?) {
        return None;
    }
    let ruta = ruta.canonicalize().ok()?;
    let assets_root = assets_root.canonicalize().ok()?;
    let relativa = ruta.strip_prefix(assets_root).ok()?;
    Some(relativa.to_string_lossy().replace('\\', "/"))
}

/// Selector de Sprite del componente Image, con respaldo de ruta manual.
pub fn campo_sprite_imagen(
    ui: &mut Ui,
    id_salt: &str,
    sprite: &mut String,
    disponibles: &[String],
    assets_root: &Path,
) -> bool {
    const ROJO: Color32 = Color32::from_rgb(235, 90, 90);
    const VERDE: Color32 = Color32::from_rgb(80, 200, 120);

    let estado = estado_referencia(sprite.as_str(), disponibles, assets_root);
    let texto = if sprite.is_empty() {
        RichText::new("<Sin imagen>").italics()
    } else if matches!(estado, EstadoRef::Missing) {
        RichText::new(format!("Missing: {}", sprite.as_str())).color(ROJO)
    } else {
        RichText::new(sprite.as_str())
    };

    let mut cambio = false;
    let mut elegido = sprite.clone();
    let respuesta = egui::ComboBox::from_id_salt(id_salt)
        .selected_text(texto)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut elegido, String::new(), "<Sin imagen>");
            if !sprite.is_empty() && matches!(estado, EstadoRef::Missing) {
                // Entrada informativa, no seleccionable.
                ui.label(RichText::new(format!("Missing: {}", sprite.as_str())).color(ROJO));
            }
            for disponible in disponibles {
                ui.selectable_value(&mut elegido, disponible.clone(), disponible.as_str());
            }
        })
        .response;

    if elegido != *sprite {
        *sprite = elegido;
        cambio = true;
    }

    // Realce durante el arrastre: verde si se aceptaría, rojo si no.
    if let Some(payload) = respuesta.dnd_hover_payload::<ArrastreAsset>() {
        let color = if ref_de_arrastre_imagen(&payload.ruta, assets_root).is_some() {
            VERDE
        } else {
            ROJO
        };
        ui.painter().rect_stroke(
            respuesta.rect,
            2.0,
            egui::Stroke::new(2.0, color),
            egui::StrokeKind::Outside,
        );
    }

    // Soltada: solo se acepta si da una referencia válida y distinta.
    if let Some(payload) = respuesta.dnd_release_payload::<ArrastreAsset>() {
        if let Some(nueva) = ref_de_arrastre_imagen(&payload.ruta, assets_root) {
            if nueva != *sprite {
                *sprite = nueva;
                cambio = true;
            }
        }
        // None: soltada rechazada, se ignora.
    }

    cambio
}

/// Estado de una referencia a `.physmat.json` para el campo Material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoRef {
    /// Cadena vacía: el collider usa el material de reserva.
    PorDefecto,
    /// La referencia existe (en la lista cacheada o en el disco).
    Valida,
    /// La referencia no se encuentra: se muestra como Missing.
    Missing,
}

/// Clasifica una referencia: vacía es PorDefecto; si está en la lista
/// de disponibles o el archivo existe en el disco es Valida (la lista
/// cacheada puede ir por detrás del disco); si no, Missing.
pub fn estado_referencia(
    referencia: &str,
    disponibles: &[String],
    assets_root: &Path,
) -> EstadoRef {
    if referencia.is_empty() {
        return EstadoRef::PorDefecto;
    }
    if disponibles.iter().any(|d| d == referencia) || assets_root.join(referencia).is_file() {
        EstadoRef::Valida
    } else {
        EstadoRef::Missing
    }
}

/// Referencia que deja una soltada sobre el campo Material: solo se
/// acepta un `.physmat.json` de dentro de la raíz de Assets.
pub fn ref_de_arrastre(ruta: &Path, assets_root: &Path) -> Option<String> {
    let nombre = ruta.file_name()?.to_str()?;
    if !glass_core::physics_material::es_physmat(nombre) {
        return None;
    }
    let rel = ruta.strip_prefix(assets_root).ok()?;
    if rel.as_os_str().is_empty() {
        return None;
    }
    Some(referencia_physmat(ruta, assets_root))
}

/// Devuelve, en orden de escena y sin duplicar por entidad+origen,
/// los pares (nombre de entidad, origen) que referencian el asset
/// `referencia`: la etiqueta del `shape` de cada collider que
/// coincide, más "Mesh Collider" si `mesh_collider_material`
/// coincide. Con `referencia` vacía devuelve vacío.
/// Object field del material físico de un collider (E4): desplegable
/// con «<Por defecto>» y los `.physmat.json` del proyecto, referencia
/// rota como «Missing: <ruta>» en rojo y soltada de assets aceptada
/// solo si es un Physics Material de dentro de la raíz. Devuelve true
/// solo si la referencia cambió.
pub fn campo_material_physmat(
    ui: &mut Ui,
    id_salt: &str,
    referencia: &mut String,
    disponibles: &[String],
    assets_root: &Path,
) -> bool {
    const ROJO: Color32 = Color32::from_rgb(235, 90, 90);
    const VERDE: Color32 = Color32::from_rgb(80, 200, 120);

    let estado = estado_referencia(referencia, disponibles, assets_root);
    let texto = match estado {
        EstadoRef::PorDefecto => RichText::new("<Por defecto>").weak(),
        EstadoRef::Valida => RichText::new(referencia.as_str()),
        EstadoRef::Missing => RichText::new(format!("Missing: {referencia}")).color(ROJO),
    };

    let mut cambiado = false;
    ui.horizontal(|ui| {
        etiqueta_fija(ui, "Material");

        let mut elegido = referencia.clone();
        let respuesta = egui::ComboBox::from_id_salt(id_salt)
            .selected_text(texto)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut elegido, String::new(), "<Por defecto>");
                if estado == EstadoRef::Missing {
                    // Entrada informativa, no seleccionable.
                    ui.label(RichText::new(format!("Missing: {referencia}")).color(ROJO));
                }
                for r in disponibles {
                    ui.selectable_value(&mut elegido, r.clone(), r.as_str());
                }
            })
            .response;

        if elegido != *referencia {
            *referencia = elegido;
            cambiado = true;
        }

        // Realce durante el arrastre: verde si se aceptaría, rojo si no.
        if let Some(payload) = respuesta.dnd_hover_payload::<ArrastreAsset>() {
            let color = if ref_de_arrastre(&payload.ruta, assets_root).is_some() {
                VERDE
            } else {
                ROJO
            };
            ui.painter().rect_stroke(
                respuesta.rect,
                2.0,
                egui::Stroke::new(2.0, color),
                egui::StrokeKind::Outside,
            );
        }

        // Soltada: solo se acepta si da una referencia válida y distinta.
        if let Some(payload) = respuesta.dnd_release_payload::<ArrastreAsset>() {
            if let Some(nueva) = ref_de_arrastre(&payload.ruta, assets_root) {
                if nueva != *referencia {
                    *referencia = nueva;
                    cambiado = true;
                }
            }
            // None: soltada rechazada, se ignora.
        }
    });

    cambiado
}

/// Indica si una dirección de cápsula es válida: `"X"`, `"Y"` o `"Z"`.
pub fn direccion_capsula_valida(d: &str) -> bool {
    matches!(d, "X" | "Y" | "Z")
}

/// Devuelve la dirección recibida si es válida, o `"Y"` para normalizar
/// valores inválidos al mostrar (el dato guardado no se pisa hasta que
/// el usuario elija otra en el desplegable, E5).
pub fn direccion_capsula(d: &str) -> &str {
    if direccion_capsula_valida(d) {
        d
    } else {
        "Y"
    }
}

fn referencias_a_physmat(scene: &SceneState, referencia: &str) -> Vec<(String, String)> {
    let mut resultado: Vec<(String, String)> = Vec::new();

    if referencia.is_empty() {
        return resultado;
    }

    for entidad in &scene.entities {
        let Some(physics) = &entidad.physics else {
            continue;
        };

        let mut origenes: Vec<&'static str> = Vec::new();
        for spec in &physics.colliders {
            if spec.material != referencia {
                continue;
            }
            let etiqueta: &'static str = match spec.shape.as_str() {
                "Box" => "Box Collider",
                "Sphere" => "Sphere Collider",
                "Capsule" => "Capsule Collider",
                "Cylinder" => "Cylinder Collider",
                _ => "Collider",
            };
            if !origenes.contains(&etiqueta) {
                origenes.push(etiqueta);
            }
        }

        if physics.mesh_collider_material == referencia {
            origenes.push("Mesh Collider");
        }

        for origen in origenes {
            resultado.push((entidad.name.clone(), origen.to_string()));
        }
    }

    resultado
}

pub fn extraer_componente(ent: &EntityData, tipo: TipoComponente) -> Option<String> {
    match tipo {
        TipoComponente::Transform => a_json(&ent.transform),
        TipoComponente::MeshRenderer => ent.mesh.as_ref().and_then(a_json),
        TipoComponente::Animator => ent.animator.as_ref().and_then(a_json),
        TipoComponente::ParticleEmitter => ent.particles.as_ref().and_then(a_json),
        TipoComponente::CharacterController => ent.character.as_ref().and_then(a_json),
        TipoComponente::Camera => ent.camera.as_ref().and_then(a_json),
        TipoComponente::Light => ent.light.as_ref().and_then(a_json),
        TipoComponente::Ambiente => ent.ambient.as_ref().and_then(a_json),
            TipoComponente::Post => ent.post.as_ref().and_then(a_json),
        TipoComponente::AudioSource => ent.audio.as_ref().and_then(a_json),
        TipoComponente::Canvas => ent.canvas.as_ref().and_then(a_json),
        TipoComponente::RectTransform => ent.rect_transform.as_ref().and_then(a_json),
        TipoComponente::Texto => ent.ui_text.as_ref().and_then(a_json),
        TipoComponente::Boton => ent.ui_button.as_ref().and_then(a_json),
        TipoComponente::Imagen => ent.ui_image.as_ref().and_then(a_json),
        TipoComponente::RawImage => ent.ui_raw_image.as_ref().and_then(a_json),
        TipoComponente::InputField => ent.ui_input_field.as_ref().and_then(a_json),
        TipoComponente::Toggle => ent.ui_toggle.as_ref().and_then(a_json),
        TipoComponente::ToggleGroup => ent.ui_toggle_group.as_ref().and_then(a_json),
        TipoComponente::Slider => ent.ui_slider.as_ref().and_then(a_json),
        TipoComponente::Scrollbar => ent.ui_scrollbar.as_ref().and_then(a_json),
        TipoComponente::Dropdown => ent.ui_dropdown.as_ref().and_then(a_json),
        TipoComponente::Shadow => ent.ui_shadow.as_ref().and_then(a_json),
        TipoComponente::Outline => ent.ui_outline.as_ref().and_then(a_json),
        TipoComponente::Mask => ent.ui_mask.as_ref().and_then(a_json),
        TipoComponente::ScrollRect => ent.ui_scroll_rect.as_ref().and_then(a_json),
        TipoComponente::DragDrop => ent.ui_drag.as_ref().and_then(a_json),
        TipoComponente::LayoutGroup => ent.layout_group.as_ref().and_then(a_json),
        TipoComponente::LayoutElement => ent.layout_element.as_ref().and_then(a_json),
        TipoComponente::ContentSizeFitter => ent.content_size_fitter.as_ref().and_then(a_json),
        TipoComponente::AspectRatioFitter => ent.aspect_ratio_fitter.as_ref().and_then(a_json),
        TipoComponente::GridLayoutGroup => ent.grid_layout_group.as_ref().and_then(a_json),
        TipoComponente::RectMask2D => ent.rect_mask2d.as_ref().and_then(a_json),
        TipoComponente::Script => {
            if ent.script.is_none() && ent.script_data.is_none() {
                None
            } else {
                a_json(&ScriptFoto {
                    script: ent.script.clone(),
                    data: ent.script_data.clone(),
                })
            }
        }
        TipoComponente::Rigidbody => ent
            .physics
            .as_ref()
            .filter(|p| p.has_rigidbody)
            .and_then(|p| {
                let mut c = p.clone();
                neutralizar_collider(&mut c);
                a_json(&c)
            }),
        TipoComponente::Collider => ent
            .physics
            .as_ref()
            .filter(|p| p.has_collider)
            .and_then(|p| {
                let mut c = p.clone();
                c.has_rigidbody = false;
                a_json(&c)
            }),
    }
}

/// Pega VALORES sobre el componente existente del mismo tipo. False si
/// la entidad no tiene ese componente o el JSON no casa.
pub fn aplicar_datos(ent: &mut EntityData, tipo: TipoComponente, json: &str) -> bool {
    match tipo {
        TipoComponente::Transform => match serde_json::from_str(json) {
            Ok(t) => {
                ent.transform = t;
                true
            }
            Err(_) => false,
        },
        TipoComponente::MeshRenderer => sustituir(&mut ent.mesh, json),
        TipoComponente::Animator => sustituir(&mut ent.animator, json),
        TipoComponente::ParticleEmitter => sustituir(&mut ent.particles, json),
        TipoComponente::CharacterController => sustituir(&mut ent.character, json),
        TipoComponente::Camera => sustituir(&mut ent.camera, json),
        TipoComponente::Light => sustituir(&mut ent.light, json),
        TipoComponente::Ambiente => sustituir(&mut ent.ambient, json),
            TipoComponente::Post => sustituir(&mut ent.post, json),
        TipoComponente::AudioSource => sustituir(&mut ent.audio, json),
        TipoComponente::Canvas => sustituir(&mut ent.canvas, json),
        TipoComponente::RectTransform => sustituir(&mut ent.rect_transform, json),
        TipoComponente::Texto => sustituir(&mut ent.ui_text, json),
        TipoComponente::Boton => sustituir(&mut ent.ui_button, json),
        TipoComponente::Imagen => sustituir(&mut ent.ui_image, json),
        TipoComponente::RawImage => sustituir(&mut ent.ui_raw_image, json),
        TipoComponente::InputField => sustituir(&mut ent.ui_input_field, json),
        TipoComponente::Toggle => sustituir(&mut ent.ui_toggle, json),
        TipoComponente::ToggleGroup => sustituir(&mut ent.ui_toggle_group, json),
        TipoComponente::Slider => sustituir(&mut ent.ui_slider, json),
        TipoComponente::Scrollbar => sustituir(&mut ent.ui_scrollbar, json),
        TipoComponente::Dropdown => sustituir(&mut ent.ui_dropdown, json),
        TipoComponente::Shadow => sustituir(&mut ent.ui_shadow, json),
        TipoComponente::Outline => sustituir(&mut ent.ui_outline, json),
        TipoComponente::Mask => sustituir(&mut ent.ui_mask, json),
        TipoComponente::ScrollRect => sustituir(&mut ent.ui_scroll_rect, json),
        TipoComponente::DragDrop => sustituir(&mut ent.ui_drag, json),
        TipoComponente::LayoutGroup => sustituir(&mut ent.layout_group, json),
        TipoComponente::LayoutElement => sustituir(&mut ent.layout_element, json),
        TipoComponente::ContentSizeFitter => sustituir(&mut ent.content_size_fitter, json),
        TipoComponente::AspectRatioFitter => sustituir(&mut ent.aspect_ratio_fitter, json),
        TipoComponente::GridLayoutGroup => sustituir(&mut ent.grid_layout_group, json),
        TipoComponente::RectMask2D => sustituir(&mut ent.rect_mask2d, json),
        TipoComponente::Script => {
            if ent.script.is_none() && ent.script_data.is_none() {
                return false;
            }
            match serde_json::from_str::<ScriptFoto>(json) {
                Ok(f) => {
                    ent.script = f.script;
                    ent.script_data = f.data;
                    true
                }
                Err(_) => false,
            }
        }
        TipoComponente::Rigidbody => {
            let Some(p) = ent.physics.as_mut().filter(|p| p.has_rigidbody) else {
                return false;
            };
            let Ok(srcp) = serde_json::from_str::<PhysicsData>(json) else {
                return false;
            };
            copiar_parte_rb(p, &srcp);
            true
        }
        TipoComponente::Collider => {
            let Some(p) = ent.physics.as_mut().filter(|p| p.has_collider) else {
                return false;
            };
            let Ok(srcp) = serde_json::from_str::<PhysicsData>(json) else {
                return false;
            };
            copiar_parte_collider(p, &srcp);
            true
        }
    }
}

/// Pega el componente como NUEVO en la entidad. False si ya lo tiene
/// (para los Option) o si es el Transform, que no se puede añadir.
pub fn instalar_componente(ent: &mut EntityData, tipo: TipoComponente, json: &str) -> bool {
    let nombre = tipo.nombre();
    match tipo {
        TipoComponente::Transform => false,
        TipoComponente::MeshRenderer => crear(&mut ent.mesh, json, &mut ent.components, nombre),
        TipoComponente::Animator => crear(&mut ent.animator, json, &mut ent.components, nombre),
        TipoComponente::ParticleEmitter => crear(&mut ent.particles, json, &mut ent.components, nombre),
        TipoComponente::CharacterController => {
            crear(&mut ent.character, json, &mut ent.components, nombre)
        }
        TipoComponente::Camera => crear(&mut ent.camera, json, &mut ent.components, nombre),
        TipoComponente::Light => crear(&mut ent.light, json, &mut ent.components, nombre),
        TipoComponente::Ambiente => crear(&mut ent.ambient, json, &mut ent.components, nombre),
            TipoComponente::Post => crear(&mut ent.post, json, &mut ent.components, nombre),
        TipoComponente::AudioSource => crear(&mut ent.audio, json, &mut ent.components, nombre),
        TipoComponente::Canvas => crear(&mut ent.canvas, json, &mut ent.components, nombre),
        TipoComponente::RectTransform => {
            crear(&mut ent.rect_transform, json, &mut ent.components, nombre)
        }
        TipoComponente::Texto => crear(&mut ent.ui_text, json, &mut ent.components, nombre),
        TipoComponente::Boton => crear(&mut ent.ui_button, json, &mut ent.components, nombre),
        TipoComponente::Imagen => crear(&mut ent.ui_image, json, &mut ent.components, nombre),
        TipoComponente::RawImage => crear(&mut ent.ui_raw_image, json, &mut ent.components, nombre),
        TipoComponente::InputField => {
            crear(&mut ent.ui_input_field, json, &mut ent.components, nombre)
        }
        TipoComponente::Toggle => crear(&mut ent.ui_toggle, json, &mut ent.components, nombre),
        TipoComponente::ToggleGroup => {
            crear(&mut ent.ui_toggle_group, json, &mut ent.components, nombre)
        }
        TipoComponente::Slider => crear(&mut ent.ui_slider, json, &mut ent.components, nombre),
        TipoComponente::Scrollbar => crear(&mut ent.ui_scrollbar, json, &mut ent.components, nombre),
        TipoComponente::Dropdown => crear(&mut ent.ui_dropdown, json, &mut ent.components, nombre),
        TipoComponente::Shadow => crear(&mut ent.ui_shadow, json, &mut ent.components, nombre),
        TipoComponente::Outline => crear(&mut ent.ui_outline, json, &mut ent.components, nombre),
        TipoComponente::Mask => crear(&mut ent.ui_mask, json, &mut ent.components, nombre),
        TipoComponente::ScrollRect => crear(&mut ent.ui_scroll_rect, json, &mut ent.components, nombre),
        TipoComponente::DragDrop => crear(&mut ent.ui_drag, json, &mut ent.components, nombre),
        TipoComponente::LayoutGroup => crear(&mut ent.layout_group, json, &mut ent.components, nombre),
        TipoComponente::LayoutElement => crear(&mut ent.layout_element, json, &mut ent.components, nombre),
        TipoComponente::ContentSizeFitter => crear(&mut ent.content_size_fitter, json, &mut ent.components, nombre),
        TipoComponente::AspectRatioFitter => crear(&mut ent.aspect_ratio_fitter, json, &mut ent.components, nombre),
        TipoComponente::GridLayoutGroup => crear(&mut ent.grid_layout_group, json, &mut ent.components, nombre),
        TipoComponente::RectMask2D => crear(&mut ent.rect_mask2d, json, &mut ent.components, nombre),
        TipoComponente::Script => {
            if ent.script.is_some() || ent.script_data.is_some() {
                return false;
            }
            match serde_json::from_str::<ScriptFoto>(json) {
                Ok(f) => {
                    ent.script = f.script;
                    ent.script_data = f.data;
                    registrar_nombre(&mut ent.components, nombre);
                    true
                }
                Err(_) => false,
            }
        }
        TipoComponente::Rigidbody => {
            let Ok(mut srcp) = serde_json::from_str::<PhysicsData>(json) else {
                return false;
            };
            match ent.physics.as_mut() {
                None => {
                    neutralizar_collider(&mut srcp);
                    srcp.has_rigidbody = true;
                    ent.physics = Some(srcp);
                }
                Some(p) => copiar_parte_rb(p, &srcp),
            }
            registrar_nombre(&mut ent.components, nombre);
            true
        }
        TipoComponente::Collider => {
            let Ok(mut srcp) = serde_json::from_str::<PhysicsData>(json) else {
                return false;
            };
            match ent.physics.as_mut() {
                None => {
                    srcp.has_rigidbody = false;
                    srcp.has_collider = true;
                    ent.physics = Some(srcp);
                }
                Some(p) => copiar_parte_collider(p, &srcp),
            }
            registrar_nombre(&mut ent.components, nombre);
            true
        }
    }
}

/// El menú contextual de la cabecera de un componente: copiar datos,
/// copiar componente, pegar datos (solo datos del mismo tipo) y pegar
/// componente como nuevo (solo si el portapapeles trae un componente).
pub fn menu_componente(
    ui: &mut Ui,
    tipo: TipoComponente,
    portapapeles: Option<&PortapapelesComponente>,
) -> AccionCabecera {
    let mut accion = AccionCabecera::Nada;
    if ui.button("📋 Copiar datos").clicked() {
        accion = AccionCabecera::CopiarDatos;
        ui.close();
    }
    if ui.button("📋 Copiar componente").clicked() {
        accion = AccionCabecera::CopiarComponente;
        ui.close();
    }
    ui.separator();
    let puede_datos = portapapeles.is_some_and(|p| !p.es_componente && p.tipo == tipo);
    if ui
        .add_enabled(puede_datos, egui::Button::new("📥 Pegar datos"))
        .clicked()
    {
        accion = AccionCabecera::PegarDatos;
        ui.close();
    }
    let puede_nuevo = tipo != TipoComponente::Transform
        && portapapeles.is_some_and(|p| p.es_componente);
    if ui
        .add_enabled(puede_nuevo, egui::Button::new("📥 Pegar componente como nuevo"))
        .clicked()
    {
        accion = AccionCabecera::PegarComoNuevo;
        ui.close();
    }
    ui.separator();
    if ui.button("⟲ Reset").clicked() {
        accion = AccionCabecera::Reset;
        ui.close();
    }
    if ui.button("↑ Move Up").clicked() {
        accion = AccionCabecera::MoverArriba;
        ui.close();
    }
    if ui.button("↓ Move Down").clicked() {
        accion = AccionCabecera::MoverAbajo;
        ui.close();
    }
    accion
}

/// JSON de valores por defecto de un componente, los mismos que al
/// añadirlo desde «Añadir Componente»: es lo que aplica Reset.
pub fn json_defecto_componente(ent: &EntityData, tipo: TipoComponente) -> Option<String> {
    match tipo {
        TipoComponente::Transform => a_json(&glass_core::TransformData::default()),
        TipoComponente::MeshRenderer => a_json(&MeshData::default()),
        TipoComponente::Animator => a_json(&AnimatorData::default()),
        TipoComponente::ParticleEmitter => a_json(&ParticleEmitterData::default()),
        TipoComponente::CharacterController => a_json(&CharacterData::default()),
        TipoComponente::Camera => a_json(&CameraData::default()),
        TipoComponente::Light => a_json(&LightData::default()),
        TipoComponente::Ambiente => a_json(&glass_core::scene::AmbientComponent {
            sky: glass_core::scene::LEGACY_AMBIENT_SKY,
            equator: glass_core::scene::LEGACY_AMBIENT_EQUATOR,
            ground: glass_core::scene::LEGACY_AMBIENT_GROUND,
            intensity: glass_core::scene::LEGACY_AMBIENT_INTENSITY_LIT,
            skybox_material: None,
        }),
        TipoComponente::Post => a_json(&glass_core::scene::PostComponent {
            exposure: glass_core::scene::LEGACY_POST_EXPOSURE,
            intensity: glass_core::scene::LEGACY_POST_INTENSITY,
            vignette: glass_core::scene::LEGACY_POST_VIGNETTE,
            ..Default::default()
        }),
        TipoComponente::AudioSource => a_json(&AudioSourceData::default()),
        TipoComponente::Canvas => a_json(&CanvasData::default()),
        TipoComponente::RectTransform => a_json(&RectTransformData::default()),
        TipoComponente::Texto => a_json(&UITextData::default()),
        TipoComponente::Boton => a_json(&UIButtonData::default()),
        TipoComponente::Imagen => a_json(&UIImageData::default()),
        TipoComponente::RawImage => a_json(&UIRawImageData::default()),
        TipoComponente::InputField => a_json(&UIInputFieldData::default()),
        TipoComponente::Toggle => a_json(&UIToggleData::default()),
        TipoComponente::ToggleGroup => a_json(&UIToggleGroupData::default()),
        TipoComponente::Slider => a_json(&UISliderData::default()),
        TipoComponente::Scrollbar => a_json(&UIScrollbarData::default()),
        TipoComponente::Dropdown => a_json(&UIDropdownData::default()),
        TipoComponente::Shadow => a_json(&UIShadowData::default()),
        TipoComponente::Outline => a_json(&UIOutlineData::default()),
        TipoComponente::Mask => a_json(&UIMaskData::default()),
        TipoComponente::ScrollRect => a_json(&UIScrollRectData::default()),
        TipoComponente::DragDrop => a_json(&UIDragData::default()),
        TipoComponente::LayoutGroup => a_json(&LayoutGroupData::default()),
        TipoComponente::LayoutElement => a_json(&LayoutElementData::default()),
        TipoComponente::ContentSizeFitter => a_json(&ContentSizeFitterData::default()),
        TipoComponente::AspectRatioFitter => a_json(&UIAspectRatioFitterData::default()),
        TipoComponente::GridLayoutGroup => a_json(&GridLayoutGroupData::default()),
        TipoComponente::RectMask2D => a_json(&RectMask2DData::default()),
        TipoComponente::Script => a_json(&ScriptFoto {
            script: ent.script.clone(),
            data: Some(ScriptComponentData {
                class_name: ent
                    .script_data
                    .as_ref()
                    .map(|d| d.class_name.clone())
                    .unwrap_or_default(),
                ..ScriptComponentData::default()
            }),
        }),
        TipoComponente::Rigidbody => {
            let mut c = PhysicsData {
                has_rigidbody: true,
                has_collider: false,
                ..PhysicsData::default()
            };
            neutralizar_collider(&mut c);
            a_json(&c)
        }
        TipoComponente::Collider => a_json(&PhysicsData {
            has_rigidbody: false,
            ..PhysicsData::default()
        }),
    }
}

/// Mueve el nombre del componente una posición en `components`
/// (persistido en la escena). El orden visual de tarjetas sigue
/// dictado por código hasta la Fase C de la auditoría.
pub fn mover_componente(components: &mut [String], nombre: &str, arriba: bool) -> bool {
    let Some(i) = components.iter().position(|c| c == nombre) else {
        return false;
    };
    if arriba {
        if i == 0 {
            return false;
        }
        components.swap(i, i - 1);
    } else {
        if i + 1 >= components.len() {
            return false;
        }
        components.swap(i, i + 1);
    }
    true
}

/// Elección hecha en el menú contextual de un spec. El menú no conoce
/// ni el spec ni su índice: devuelve este marcador y
/// `seccion_collider_spec`, que sí los conoce, lo traduce a
/// `AccionCollider`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccionMenuSpec {
    Copiar,
    Pegar,
    PegarComoNuevo,
    Quitar,
}

/// Menú contextual de la cabecera de un spec de collider. Con
/// `menu_completo == false` (Mesh Collider) solo ofrece «🗑 Quitar».
pub fn menu_collider_spec(
    ui: &mut Ui,
    hay_portapapeles: bool,
    menu_completo: bool,
) -> Option<AccionMenuSpec> {
    let mut accion = None;
    if menu_completo {
        if ui.button("📋 Copiar").clicked() {
            accion = Some(AccionMenuSpec::Copiar);
            ui.close();
        }
        if ui
            .add_enabled(hay_portapapeles, egui::Button::new("📥 Pegar"))
            .clicked()
        {
            accion = Some(AccionMenuSpec::Pegar);
            ui.close();
        }
        if ui
            .add_enabled(hay_portapapeles, egui::Button::new("📥 Pegar como nuevo"))
            .clicked()
        {
            accion = Some(AccionMenuSpec::PegarComoNuevo);
            ui.close();
        }
        ui.separator();
    }
    if ui.button("🗑 Quitar").clicked() {
        accion = Some(AccionMenuSpec::Quitar);
        ui.close();
    }
    accion
}

/// Ancho fijo de la columna de etiquetas de las filas del Inspector:
/// los controles de cada fila arrancan siempre en la misma x, sin
/// bailar según lo que mida el texto de su etiqueta.
pub const ANCHO_ETIQUETA_INSPECTOR: f32 = 156.0;

/// Etiqueta de fila con la columna fija del Inspector: reserva
/// siempre `ANCHO_ETIQUETA_INSPECTOR` y dibuja el texto a la
/// izquierda, para que el control que sigue quede alineado con los
/// de las demás filas de la tarjeta.
/// Gramática Unity: las etiquetas de fila no llevan «:» final.
pub fn etiqueta_sin_dos_puntos(texto: &str) -> &str {
    texto.strip_suffix(':').unwrap_or(texto)
}

/// Preset de anclas estilo Unity: columna 0..=3 (izquierda, centro,
/// derecha, estirar horizontal) y fila 0..=3 (arriba, centro, abajo,
/// estirar vertical). Devuelve (anchor_min, anchor_max, pivote).
pub fn preset_anclas(col: usize, fila: usize) -> ([f32; 2], [f32; 2], [f32; 2]) {
    let (min_x, max_x, piv_x) = match col {
        0 => (0.0, 0.0, 0.0),
        2 => (1.0, 1.0, 1.0),
        3 => (0.0, 1.0, 0.5),
        _ => (0.5, 0.5, 0.5),
    };
    let (min_y, max_y, piv_y) = match fila {
        0 => (1.0, 1.0, 1.0),
        2 => (0.0, 0.0, 0.0),
        3 => (0.0, 1.0, 0.5),
        _ => (0.5, 0.5, 0.5),
    };
    ([min_x, min_y], [max_x, max_y], [piv_x, piv_y])
}

/// Aplica un preset de anclas como Unity: sin modificador solo
/// anclas; Shift también fija el pivote; Alt también fija la
/// posición (anclada a 0 y, en eje estirado, size_delta del eje a 0).
pub fn aplicar_preset_anclas(
    rt: &mut RectTransformData,
    col: usize,
    fila: usize,
    shift: bool,
    alt: bool,
) {
    let (min, max, pivote) = preset_anclas(col, fila);
    rt.anchor_min = min;
    rt.anchor_max = max;
    if shift {
        rt.pivot = pivote;
    }
    if alt {
        rt.anchored_position = [0.0, 0.0];
        if col == 3 {
            rt.size_delta[0] = 0.0;
        }
        if fila == 3 {
            rt.size_delta[1] = 0.0;
        }
    }
}

/// Dibuja el diagrama de anclas: rect del padre, rect entre anclas y
/// punto de pivote. Sirve para el botón y para cada celda del popup,
/// también con valores personalizados.
fn pintar_diagrama_anclas(
    painter: &egui::Painter,
    rect: egui::Rect,
    anchor_min: [f32; 2],
    anchor_max: [f32; 2],
    pivot: [f32; 2],
    activo: bool,
) {
    let fondo = if activo {
        Color32::from_rgb(70, 110, 170)
    } else {
        Color32::from_rgb(45, 45, 50)
    };
    painter.rect_filled(rect, 3.0, fondo);
    painter.rect_stroke(
        rect,
        3.0,
        egui::Stroke::new(1.0, Color32::from_rgb(150, 150, 160)),
        egui::StrokeKind::Inside,
    );
    let a = rect.min
        + egui::vec2(
            anchor_min[0] * rect.width(),
            (1.0 - anchor_max[1]) * rect.height(),
        );
    let b = rect.min
        + egui::vec2(
            anchor_max[0] * rect.width(),
            (1.0 - anchor_min[1]) * rect.height(),
        );
    let rect_anclas = egui::Rect::from_two_pos(a, b).expand(2.0);
    painter.rect_filled(
        rect_anclas,
        1.0,
        Color32::from_rgba_unmultiplied(120, 190, 255, 90),
    );
    painter.rect_stroke(
        rect_anclas,
        1.0,
        egui::Stroke::new(1.5, Color32::from_rgb(120, 190, 255)),
        egui::StrokeKind::Inside,
    );
    let centro = a + (b - a) * egui::vec2(pivot[0], 1.0 - pivot[1]);
    painter.circle_filled(centro, 2.5, Color32::from_rgb(255, 210, 90));
}

/// Botón-diagrama Anchor Presets con su popup 4×4, como Unity.
/// Devuelve (columna, fila, shift, alt) si se eligió un preset.
pub fn boton_anchor_presets(
    ui: &mut Ui,
    id_salt: &str,
    rt: &RectTransformData,
) -> Option<(usize, usize, bool, bool)> {
    let mut elegido = None;
    ui.horizontal(|ui| {
        etiqueta_fija(ui, "Anchor Presets");
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, 38.0), egui::Sense::click());
        pintar_diagrama_anclas(
            ui.painter(),
            rect,
            rt.anchor_min,
            rt.anchor_max,
            rt.pivot,
            resp.hovered(),
        );
        let resp = resp.on_hover_text("Anchor Presets");
        let _ = id_salt;
        egui::Popup::from_toggle_button_response(&resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
            ui.label(RichText::new("Shift: también pivote").small().weak());
            ui.label(RichText::new("Alt: también posición").small().weak());
            ui.add_space(2.0);
            for fila in 0..4 {
                ui.horizontal(|ui| {
                    for col in 0..4 {
                        let (min, max, pivote) = preset_anclas(col, fila);
                        let activo = rt.anchor_min == min && rt.anchor_max == max;
                        let (celda, resp_celda) = ui
                            .allocate_exact_size(egui::vec2(40.0, 32.0), egui::Sense::click());
                        pintar_diagrama_anclas(ui.painter(), celda, min, max, pivote, activo);
                        if resp_celda.clicked() {
                            let mods = ui.input(|i| i.modifiers);
                            elegido = Some((col, fila, mods.shift, mods.alt));
                            ui.close();
                        }
                    }
                });
            }
            });
    });
    elegido
}

pub fn etiqueta_fija(ui: &mut Ui, texto: &str) {
    let texto = etiqueta_sin_dos_puntos(texto);
    ui.allocate_ui_with_layout(
        egui::vec2(ANCHO_ETIQUETA_INSPECTOR, 18.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(texto).wrap_mode(egui::TextWrapMode::Extend),
            );
        },
    );
}

/// Banda de fondo propia de la cabecera de una tarjeta del Inspector:
/// se pinta ANTES de los widgets de la cabecera para quedar detrás de
/// ellos y que se vea dónde empieza cada componente.
pub fn pintar_banda_cabecera(ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(
        rect.expand2(egui::vec2(3.0, 1.0)),
        3.0,
        Color32::from_rgb(56, 56, 60),
    );
}

/// Casilla fija del icono de una tarjeta: el glifo va centrado en su
/// propio hueco de 22 px, separado del título (no dentro de él).
pub fn celda_icono(ui: &mut Ui, icono: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 18.0), egui::Sense::hover());
    if !icono.is_empty() {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icono,
            egui::FontId::proportional(14.0),
            ui.visuals().text_color(),
        );
    }
}

/// Separa el glifo inicial de un título de tarjeta («🎥 Cámara» →
/// («🎥», «Cámara»)). Si el título no empieza por un token corto
/// seguido de espacio, no hay icono y el título queda entero.
pub fn dividir_icono_titulo(titulo: &str) -> (&str, &str) {
    match titulo.split_once(' ') {
        Some((icono, resto))
            if !icono.is_empty() && icono.chars().count() <= 3 && !resto.is_empty() =>
        {
            (icono, resto)
        }
        _ => ("", titulo),
    }
}

/// Sección de un spec de collider, gemela visual de
/// `seccion_componente`: mismo id `("seccion_componente", id_salt)`,
/// abierta por defecto, título que alterna, menú con clic derecho
/// sobre el título y también desde el botón ⋮, y ✕ a la derecha. Con `menu_completo == false` el
/// menú solo ofrece Quitar y se ignora `hay_portapapeles` (lo usa el
/// Mesh Collider, cuyo `spec_actual` es de relleno y cuyo Quitar
/// traduce el llamador a `QuitarMesh`). Devuelve el resultado del
/// cuerpo si se pintó (sección abierta).
#[allow(clippy::too_many_arguments)]
pub fn seccion_collider_spec<R>(
    ui: &mut Ui,
    id_salt: &str,
    titulo: &str,
    spec_actual: &ColliderSpec,
    indice: usize,
    hay_portapapeles: bool,
    menu_completo: bool,
    accion_out: &mut Option<AccionCollider>,
    editando: bool,
    alternar_edicion: &mut bool,
    cuerpo: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(("seccion_componente", id_salt));
    let estado =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let (icono, titulo_limpio) = dividir_icono_titulo(titulo);
    ui.add_space(3.0);
    let mut alternar = false;
    let mut cabecera = estado.show_header(ui, |ui| {
        pintar_banda_cabecera(ui);
        celda_icono(ui, icono);
        let resp_titulo = ui.add(
            egui::Button::new(RichText::new(titulo_limpio).strong())
                .frame(false)
                .wrap_mode(egui::TextWrapMode::Extend),
        );
        if resp_titulo.clicked() {
            alternar = true;
        }
        resp_titulo.context_menu(|ui| {
            if let Some(a) = menu_collider_spec(ui, hay_portapapeles && menu_completo, menu_completo)
            {
                *accion_out = Some(match a {
                    AccionMenuSpec::Copiar => AccionCollider::CopiarSpec(spec_actual.clone()),
                    AccionMenuSpec::Pegar => AccionCollider::PegarEn(indice),
                    AccionMenuSpec::PegarComoNuevo => AccionCollider::PegarComoNuevo(indice),
                    AccionMenuSpec::Quitar => AccionCollider::Quitar(indice),
                });
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Botón visible del menú de opciones de la tarjeta (el mismo
            // menú que abre el clic derecho sobre el título).
            ui.menu_button(RichText::new("⋮"), |ui| {
                if let Some(a) =
                    menu_collider_spec(ui, hay_portapapeles && menu_completo, menu_completo)
                {
                    *accion_out = Some(match a {
                        AccionMenuSpec::Copiar => AccionCollider::CopiarSpec(spec_actual.clone()),
                        AccionMenuSpec::Pegar => AccionCollider::PegarEn(indice),
                        AccionMenuSpec::PegarComoNuevo => {
                            AccionCollider::PegarComoNuevo(indice)
                        }
                        AccionMenuSpec::Quitar => AccionCollider::Quitar(indice),
                    });
                }
            })
            .response
            .on_hover_text("Opciones del collider");
            if ui
                .small_button("✕")
                .on_hover_text("Quitar collider")
                .clicked()
            {
                *accion_out = Some(AccionCollider::Quitar(indice));
            }
            if ui
                .selectable_label(editando, "Editar")
                .on_hover_text("Editar collider")
                .clicked()
            {
                *alternar_edicion = true;
            }
        });
    });
    if alternar {
        cabecera.toggle();
    }
    let (_, _, cuerpo_resp) = cabecera.body(cuerpo);
    cuerpo_resp.map(|r| r.inner)
}

/// Sección de componente con la cabecera común de tarjeta: banda
/// propia, flecha y título (el título también alterna), icono en su
/// casilla, menú contextual con clic derecho sobre el título y
/// también desde el botón ⋮ visible y, si es quitable, el botón ✕ a
/// la derecha de la cabecera. Sustituye a `ui.collapsing`: las
/// tarjetas nacen ABIERTAS, como en Unity, y conservan su id por
/// sección dentro del `push_id` de la entidad.
/// Devuelve la acción pedida y el resultado del cuerpo, si se pintó.
#[allow(clippy::too_many_arguments)]
pub fn seccion_componente<R>(
    ui: &mut Ui,
    id_salt: &str,
    titulo: &str,
    tipo: TipoComponente,
    quitable: bool,
    portapapeles: Option<&PortapapelesComponente>,
    accion_out: &mut AccionCabecera,
    cuerpo: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let mut sin_contexto: Option<String> = None;
    seccion_componente_ext(
        ui,
        id_salt,
        titulo,
        tipo,
        quitable,
        portapapeles,
        accion_out,
        &[],
        &mut sin_contexto,
        cuerpo,
    )
}

/// Como `seccion_componente`, pero el menú de la tarjeta (clic
/// derecho y botón ⋮) añade al final los ítems [ContextMenu] de la
/// clase del script: al pulsar uno, `contexto_out` recibe el nombre
/// del método a invocar sobre la instancia viva de la entidad.
#[allow(clippy::too_many_arguments)]
pub fn seccion_componente_ext<R>(
    ui: &mut Ui,
    id_salt: &str,
    titulo: &str,
    tipo: TipoComponente,
    quitable: bool,
    portapapeles: Option<&PortapapelesComponente>,
    accion_out: &mut AccionCabecera,
    menu_contexto: &[crate::panels::script_fields::ItemMenuContexto],
    contexto_out: &mut Option<String>,
    cuerpo: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(("seccion_componente", id_salt));
    let estado = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let (icono, titulo_limpio) = dividir_icono_titulo(titulo);
    ui.add_space(3.0);
    let mut alternar = false;
    let mut cabecera = estado.show_header(ui, |ui| {
        pintar_banda_cabecera(ui);
        celda_icono(ui, icono);
        let resp_titulo = ui.add(
            egui::Button::new(RichText::new(titulo_limpio).strong())
                .frame(false)
                .wrap_mode(egui::TextWrapMode::Extend),
        );
        if resp_titulo.clicked() {
            alternar = true;
        }
        resp_titulo.context_menu(|ui| {
            let a = menu_componente(ui, tipo, portapapeles);
            if a != AccionCabecera::Nada {
                *accion_out = a;
            }
            if !menu_contexto.is_empty() {
                ui.separator();
                for item in menu_contexto {
                    if ui.button(&item.item).clicked() {
                        *contexto_out = Some(item.method.clone());
                        ui.close();
                    }
                }
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Botón visible del menú de opciones de la tarjeta (el mismo
            // menú que abre el clic derecho sobre el título).
            ui.menu_button(RichText::new("⋮"), |ui| {
                let a = menu_componente(ui, tipo, portapapeles);
                if a != AccionCabecera::Nada {
                    *accion_out = a;
                }
                if !menu_contexto.is_empty() {
                    ui.separator();
                    for item in menu_contexto {
                        if ui.button(&item.item).clicked() {
                            *contexto_out = Some(item.method.clone());
                            ui.close();
                        }
                    }
                }
            })
            .response
            .on_hover_text("Opciones del componente");
            if quitable
                && ui
                    .small_button("✕")
                    .on_hover_text("Quitar componente")
                    .clicked()
                {
                    *accion_out = AccionCabecera::Quitar;
                }
        });
    });
    if alternar {
        cabecera.toggle();
    }
    let (_, _, cuerpo_resp) = cabecera.body(cuerpo);
    cuerpo_resp.map(|r| r.inner)
}

/// Escala proporcional del candado del Transform: cambiar un eje mueve
/// los otros dos guardando la proporción. Si el eje editado valía ~0 no
/// hay proporción que guardar y los demás reciben el mismo delta. El
/// valor nuevo se acota a ≥ 0 (con actual > 0, un nuevo negativo da
/// factor 0 y todo queda en 0) y ningún resultado es negativo ni NaN.
pub fn componentes_comunes(listas: &[Vec<String>]) -> Vec<String> {
    if listas.is_empty() {
        return Vec::new();
    }
    let primera = &listas[0];
    primera
        .iter()
        .filter(|item| listas[1..].iter().all(|lista| lista.contains(*item)))
        .cloned()
        .collect()
}

fn componentes_no_comunes(listas: &[Vec<String>]) -> Vec<String> {
    let mut union: Vec<String> = Vec::new();
    for lista in listas {
        for item in lista {
            if !union.contains(item) {
                union.push(item.clone());
            }
        }
    }
    let comunes = componentes_comunes(listas);
    union.retain(|item| !comunes.contains(item));
    union
}

fn valores_comunes(valores: &[[f32; 3]]) -> [Option<f32>; 3] {
    // Devuelve, por eje, `Some(v)` si todas las entradas coinciden en ese eje
    // y `None` si alguna difiere. Lista vacía -> [None, None, None].
    let mut resultado = [None, None, None];
    if let Some(primero) = valores.first() {
        resultado = [Some(primero[0]), Some(primero[1]), Some(primero[2])];
        for v in &valores[1..] {
            for (slot, valor) in resultado.iter_mut().zip(v.iter()) {
                if *slot != Some(*valor) {
                    *slot = None;
                }
            }
        }
    }
    resultado
}

pub fn escala_proporcional(actual: [f32; 3], eje: usize, nuevo: f32) -> [f32; 3] {
    if eje >= 3 {
        return actual;
    }
    let nuevo = if nuevo.is_finite() { nuevo.max(0.0) } else { 0.0 };
    let actual = actual.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 });
    let anterior = actual[eje];
    let mut resultado = actual;
    if anterior.abs() > 1.0e-6 {
        let factor = nuevo / anterior;
        for valor in &mut resultado {
            *valor = (*valor * factor).max(0.0);
        }
        resultado[eje] = nuevo;
    } else {
        let delta = nuevo - anterior;
        for (i, valor) in resultado.iter_mut().enumerate() {
            *valor = if i == eje {
                nuevo
            } else {
                (actual[i] + delta).max(0.0)
            };
        }
    }
    resultado
}

#[derive(Default)]
pub struct InspectorPanel {
    show_add_component_menu: bool,
    busqueda_componente: String,
    /// Al abrir el menú «Añadir Componente», el ScrollArea baja solo
    /// hasta él (en un Inspector largo nace bajo el pliegue).
    desplazar_a_menu: bool,
    /// Id de la raíz de instancia para la que se pide confirmación de
    /// reversión de prefab (Fase C); la ventana se muestra mientras viva.
    confirmando_revertir_prefab: Option<u64>,
    /// Desenlace de la última reversión de prefab (id de la raíz y
    /// mensaje), para mostrarlo en la sección Prefab del Inspector.
    resultado_revertir_prefab: Option<(u64, String)>,
    /// Fase D: acción de overrides pedida desde la sección Prefab; la
    /// ejecuta el handler con acceso a la escena, como el revertir.
    accion_override_prefab: Option<(u64, AccionOverridePrefab)>,
    /// Fase D: resultado de la última acción de overrides (id de la raíz, mensaje).
    resultado_override_prefab: Option<(u64, String)>,
    /// Fuente (ruta relativa al proyecto) del prefab pedido con «📂 Abrir»; la recoge el DockingManager.
    pub pending_abrir_prefab: Option<String>,
    /// Nombres de modelo disponibles (los .glb bajo `assets/`, sin
    /// extensión) para el selector de malla. Se cachean por entidad
    /// seleccionada y se refrescan al cambiar la selección o con el
    /// botón ↻ de la sección Mesh Renderer.
    model_names: Vec<String>,
    model_names_for: Option<u64>,
    model_names_dirty: bool,
    /// Último valor de `mesh.model` para el que ya se reescaneó la lista por
    /// no aparecer en ella; evita reescanear en cada frame cuando el modelo
    /// falta de verdad.
    rescan_for_model: Option<String>,
    /// Nombres de controlador disponibles (los `.animator.json` bajo
    /// `assets/animators/`, sin extensión) para el selector de
    /// controlador de la tarjeta Animator. Se cachean por entidad
    /// seleccionada y se refrescan al cambiar la selección o con el
    /// botón ↻ de la sección Animator.
    animator_names: Vec<String>,
    animator_names_for: Option<u64>,
    animator_names_dirty: bool,
    /// Último valor de `animator.controller` para el que ya se
    /// reescaneó la lista por no aparecer en ella; evita reescanear
    /// en cada frame cuando el controlador falta de verdad.
    rescan_for_controller: Option<String>,
    /// Portapapeles de componentes de P6 (copiar datos / componente).
    portapapeles: Option<PortapapelesComponente>,
    /// Toggles encendidos desde la tarjeta cuyo grupo aún no se ha
    /// aplicado (Controles UI 7): la tarjeta no puede recorrer la
    /// escena (la entidad está prestada en mutable); la exclusividad
    /// se aplica al inicio del siguiente render, con la escena libre.
    pendiente_toggle_exclusividad: Vec<u64>,
    /// Portapapeles propio de specs de collider (E3), independiente
    /// del portapapeles de componentes de P6.
    pub portapapeles_collider: Option<ColliderSpec>,
    /// Referencias de `.physmat.json` del proyecto, cacheadas para el
    /// campo Material de los colliders (E4); se recargan al cambiar
    /// la raíz de Assets.
    physmat_disponibles: Vec<String>,
    physmat_disponibles_root: Option<PathBuf>,
    /// Imágenes del proyecto para el selector de Sprite del componente
    /// Image; se recargan al cambiar la raíz de Assets.
    imagenes_disponibles: Vec<String>,
    imagenes_disponibles_root: Option<PathBuf>,
    /// Candado de escala proporcional del Transform y a qué entidad
    /// pertenece (se suelta al cambiar la selección).
    escala_bloqueada: bool,
    escala_bloqueada_para: Option<u64>,
    /// Indica si el Inspector está fijado en una selección concreta.
    inspector_fijado: bool,
    /// Entidades fijadas mientras el candado del Inspector está activo.
    fijado_ids: Vec<u64>,
    /// Entidad primaria fijada que representa al conjunto fijado.
    fijado_primaria: Option<u64>,
    /// Modo Debug: muestra los valores en crudo de las entidades seleccionadas.
    modo_debug: bool,
    /// ¿Alguna sección de collider (heredada, P3 o Character Controller)
    /// está EXPANDIDA en este frame? El viewport lo lee para dibujar el
    /// contorno del collider solo en edición (decisión del usuario,
    /// 2026-11-20). Se reinicia al principio de cada render.
    pub collider_activo: Option<(u64, crate::panels::gizmo_3d::ColliderActivo)>,
    /// Único collider en edición explícita (entidad, componente).
    pub collider_editando: Option<(u64, crate::panels::gizmo_3d::ColliderActivo)>,
    /// Asset .physmat.json cargado en el editor del Inspector (E2).
    physmat_ruta: Option<PathBuf>,
    /// Copia editable del material físico.
    physmat_valor: Option<PhysicsMaterial>,
    /// Error de carga del archivo actual (JSON inválido o lectura fallida).
    physmat_error: Option<String>,
    /// Último valor que coincide con el contenido del archivo.
    physmat_guardado: Option<PhysicsMaterial>,
    /// Error de la última escritura del archivo.
    physmat_error_guardado: Option<String>,
    /// (referencia relativa a Assets con '/', valor nuevo) pendiente de
    /// refresco en caliente; lo consume la app.
    pub pending_physmat_refresh: Option<(String, PhysicsMaterial)>,
    // (a) Campos nuevos junto a los del physmat.
    /// Asset .material.json cargado en el editor del Inspector (M3).
    material_ruta: Option<PathBuf>,
    /// Copia editable del material.
    material_valor: Option<glass_core::MaterialData>,
    /// Error de carga del archivo actual (JSON inválido o lectura fallida).
    material_error: Option<String>,
    /// Último valor que coincide con el contenido del archivo.
    material_guardado: Option<glass_core::MaterialData>,
    /// Error de la última escritura del archivo.
    material_error_guardado: Option<String>,
    /// (nombre, motivo) del último aviso de variante sin resolver emitido;
    /// para avisar una sola vez por selección/cambio.
    ultimo_aviso_variante: Option<(String, String)>,
    /// (nombre del material, valor nuevo) pendiente de refresco en caliente;
    /// lo consume la app.
    pub pending_material_refresh: Option<(String, glass_core::MaterialData)>,
    /// Textura de preview (esfera con el color base) cacheada.
    material_preview_tex: Option<egui::TextureHandle>,
    /// Albedo en bytes con el que se generó la textura de preview.
    material_preview_albedo: Option<[u8; 4]>,
    /// Descriptores de clase de script (del huésped .NET, export
    /// DescribeScriptClass) por nombre de clase: los rellena la app
    /// consultando al host; la tarjeta del script pinta desde aquí
    /// los campos serializados y sus atributos de Unity.
    pub descriptores_script:
        std::collections::HashMap<String, crate::panels::script_fields::DescripcionClaseScript>,
    /// Clases de script disponibles para «Añadir Componente», con su
    /// [AddComponentMenu] (export ListScriptClasses); las rellena la app.
    pub clases_script: Vec<crate::panels::script_fields::ClaseScriptMenu>,
    /// (entidad, método) pedido desde un ítem [ContextMenu] del menú
    /// de una tarjeta de script; lo invoca la app sobre la instancia
    /// viva de la entidad.
    pub pending_context_menu: Option<(u64, String)>,
    /// URL de un [HelpURL] pedida para abrir en el navegador del
    /// sistema; la abre la app.
    pub pending_abrir_url: Option<String>,

}

impl InspectorPanel {
    pub fn new() -> Self {
        Self {
            show_add_component_menu: false,
            busqueda_componente: String::new(),
            desplazar_a_menu: false,
            confirmando_revertir_prefab: None,
            resultado_revertir_prefab: None,
            accion_override_prefab: None,
            resultado_override_prefab: None,
            pending_abrir_prefab: None,
            model_names: Vec::new(),
            model_names_for: None,
            model_names_dirty: true,
            rescan_for_model: None,
            animator_names: Vec::new(),
            animator_names_for: None,
            animator_names_dirty: true,
            rescan_for_controller: None,
            collider_activo: None,
            collider_editando: None,
            physmat_ruta: None,
            physmat_valor: None,
            physmat_error: None,
            physmat_guardado: None,
            physmat_error_guardado: None,
            pending_physmat_refresh: None,
            pendiente_toggle_exclusividad: Vec::new(),
        material_ruta: None,
        material_valor: None,
        material_error: None,
        material_guardado: None,
        material_error_guardado: None,
        ultimo_aviso_variante: None,
        pending_material_refresh: None,
        material_preview_tex: None,
        material_preview_albedo: None,
        descriptores_script: std::collections::HashMap::new(),
        clases_script: Vec::new(),
        pending_context_menu: None,
        pending_abrir_url: None,

            portapapeles: None,
            portapapeles_collider: None,
            physmat_disponibles: Vec::new(),
            physmat_disponibles_root: None,
            imagenes_disponibles: Vec::new(),
            imagenes_disponibles_root: None,
            escala_bloqueada: false,
            escala_bloqueada_para: None,
            inspector_fijado: false,
            fijado_ids: Vec::new(),
            fijado_primaria: None,
            modo_debug: false,
        }
    }

    /// Aplica una acción de cabecera de P6 sobre la entidad. «Quitar»
    /// no pasa por aquí: cada sección lo traduce a su flag diferido de
    /// siempre, con su semántica exacta de retirada.
    fn ejecutar_accion_cabecera(
        &mut self,
        entity: &mut EntityData,
        tipo: TipoComponente,
        accion: AccionCabecera,
    ) {
        match accion {
            AccionCabecera::Nada | AccionCabecera::Quitar => {}
            AccionCabecera::CopiarDatos | AccionCabecera::CopiarComponente => {
                if let Some(json) = extraer_componente(entity, tipo) {
                    self.portapapeles = Some(PortapapelesComponente {
                        tipo,
                        json,
                        es_componente: accion == AccionCabecera::CopiarComponente,
                    });
                }
            }
            AccionCabecera::PegarDatos => {
                if let Some(pp) = self.portapapeles.as_ref() {
                    if pp.tipo == tipo {
                        let json = pp.json.clone();
                        aplicar_datos(entity, tipo, &json);
                    }
                }
            }
            AccionCabecera::PegarComoNuevo => {
                if let Some(pp) = self.portapapeles.as_ref() {
                    let (tipo_pp, json) = (pp.tipo, pp.json.clone());
                    instalar_componente(entity, tipo_pp, &json);
                }
            }
            AccionCabecera::Reset => {
                if let Some(json) = json_defecto_componente(entity, tipo) {
                    aplicar_datos(entity, tipo, &json);
                }
            }
            AccionCabecera::MoverArriba => {
                mover_componente(&mut entity.components, tipo.nombre(), true);
            }
            AccionCabecera::MoverAbajo => {
                mover_componente(&mut entity.components, tipo.nombre(), false);
            }
        }
    }

    /// Editor del asset .physmat.json seleccionado en el panel
    /// Proyecto (E2, §6.2 del diseño de colliders).
    pub fn render_physmat(
        &mut self,
        ui: &mut Ui,
        ruta: &Path,
        assets_root: &Path,
        scene_state: &Arc<Mutex<SceneState>>,
    ) {
        if self.physmat_ruta.as_deref() != Some(ruta) {
            self.cargar_physmat(ruta);
        }

        let referencia = referencia_physmat(ruta, assets_root);
        let ruta_visible = match ruta.strip_prefix(assets_root) {
            Ok(_) => format!("Assets/{referencia}"),
            Err(_) => ruta.display().to_string(),
        };

        ui.heading("Inspector");
        ui.separator();
        ui.label(
            RichText::new(format!("{} (Physics Material)", nombre_physmat(ruta)))
                .strong()
                .size(15.0),
        );
        ui.weak(format!("Ruta: {ruta_visible}"));
        ui.separator();

        if let Some(error) = self.physmat_error.clone() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("No se puede editar el material: {error}"),
            );
            if ui.button("Reintentar").clicked() {
                // Fuerza la relectura del archivo en el siguiente frame.
                self.physmat_ruta = None;
                ui.ctx().request_repaint();
            }
        } else {
            let mut consolidar = false;
            if let Some(valor) = self.physmat_valor.as_mut() {
                let r = ui.add(
                    egui::Slider::new(&mut valor.dynamic_friction, 0.0..=1.0)
                        .text("Dynamic Friction"),
                );
                consolidar |= control_consolidado(&r);

                let r = ui.add(
                    egui::Slider::new(&mut valor.static_friction, 0.0..=1.0)
                        .text("Static Friction"),
                );
                consolidar |= control_consolidado(&r);

                let r = ui.add(
                    egui::Slider::new(&mut valor.bounciness, 0.0..=1.0).text("Bounciness"),
                );
                consolidar |= control_consolidado(&r);

                consolidar |= combo_regla(ui, "Friction Combine", &mut valor.friction_combine);
                consolidar |= combo_regla(ui, "Bounce Combine", &mut valor.bounce_combine);

                ui.weak(
                    "Nota: Static Friction se guarda en el asset, pero el motor físico usa \
                     un solo coeficiente de fricción en esta versión.",
                );
            }
            if consolidar {
                self.guardar_physmat_si_cambio(ruta, &referencia);
            }
            if let Some(error) = &self.physmat_error_guardado {
                ui.colored_label(ui.visuals().error_fg_color, error.clone());
            }
        }

        ui.separator();
        ui.strong("Referenciado por");
        let referencias = scene_state
            .lock()
            .map(|scene| referencias_a_physmat(&scene, &referencia))
            .unwrap_or_default();
        if referencias.is_empty() {
            ui.weak("(ninguna entidad lo referencia todavía)");
        } else {
            for (nombre, origen) in &referencias {
                ui.label(format!("{nombre} — {origen}"));
            }
        }
    }

    fn cargar_physmat(&mut self, ruta: &Path) {
        let resultado = std::fs::read_to_string(ruta)
            .map_err(|e| format!("no se pudo leer el archivo: {e}"))
            .and_then(|texto| {
                PhysicsMaterial::from_json(&texto).map_err(|e| format!("JSON inválido: {e}"))
            });
        match resultado {
            Ok(material) => {
                self.physmat_valor = Some(material);
                self.physmat_guardado = Some(material);
                self.physmat_error = None;
            }
            Err(error) => {
                self.physmat_valor = None;
                self.physmat_guardado = None;
                self.physmat_error = Some(error);
            }
        }
        self.physmat_error_guardado = None;
        self.physmat_ruta = Some(ruta.to_path_buf());
    }

    /// Escribe el archivo solo si el valor editado difiere del último
    /// guardado, y deja el pendiente de refresco en caliente.
    fn guardar_physmat_si_cambio(&mut self, ruta: &Path, referencia: &str) {
        let Some(valor) = self.physmat_valor.as_ref() else {
            return;
        };
        let json = match serde_json::to_string_pretty(valor) {
            Ok(json) => json,
            Err(e) => {
                self.physmat_error_guardado =
                    Some(format!("No se pudo serializar el material: {e}"));
                return;
            }
        };
        let sin_cambios = self
            .physmat_guardado
            .as_ref()
            .and_then(|g| serde_json::to_string_pretty(g).ok())
            .is_some_and(|guardado| guardado == json);
        if sin_cambios {
            return;
        }
        match std::fs::write(ruta, &json) {
            Ok(()) => {
                let nuevo = *valor;
                self.physmat_guardado = Some(nuevo);
                self.physmat_error_guardado = None;
                self.pending_physmat_refresh = Some((referencia.to_string(), nuevo));
            }
            Err(e) => {
                self.physmat_error_guardado =
                    Some(format!("No se pudo guardar {}: {e}", ruta.display()));
            }
        }
    }

    fn cargar_material(&mut self, ruta: &Path) {
        let resultado = std::fs::read_to_string(ruta)
            .map_err(|e| format!("no se pudo leer el archivo: {e}"))
            .and_then(|texto| {
                serde_json::from_str::<glass_core::MaterialData>(&texto)
                    .map_err(|e| format!("JSON inválido: {e}"))
            });
        match resultado {
            Ok(material) => {
                self.material_valor = Some(material.clone());
                self.material_guardado = Some(material);
                self.material_error = None;
            }
            Err(error) => {
                self.material_valor = None;
                self.material_guardado = None;
                self.material_error = Some(error);
            }
        }
        self.material_error_guardado = None;
        self.material_ruta = Some(ruta.to_path_buf());
    }

    /// Escribe el archivo solo si el valor editado difiere del último
    /// guardado, y deja el pendiente de refresco en caliente.
    fn guardar_material_si_cambio(&mut self, ruta: &Path, nombre: &str) {
        let Some(valor) = self.material_valor.as_ref() else {
            return;
        };
        let json = match serde_json::to_string_pretty(valor) {
            Ok(json) => json,
            Err(e) => {
                self.material_error_guardado =
                    Some(format!("No se pudo serializar el material: {e}"));
                return;
            }
        };
        let sin_cambios = self
            .material_guardado
            .as_ref()
            .and_then(|g| serde_json::to_string_pretty(g).ok())
            .is_some_and(|guardado| guardado == json);
        if sin_cambios {
            return;
        }
        match std::fs::write(ruta, &json) {
            Ok(()) => {
                let nuevo = valor.clone();
                self.material_guardado = Some(nuevo.clone());
                self.material_error_guardado = None;
                self.pending_material_refresh = Some((nombre.to_string(), nuevo));
            }
            Err(e) => {
                self.material_error_guardado =
                    Some(format!("No se pudo guardar {}: {e}", ruta.display()));
            }
        }
    }

    /// True solo si este (nombre, motivo) no es el último aviso emitido.
    pub fn debe_emitir_aviso_variante(
        ultimo: &Option<(String, String)>,
        nombre: &str,
        motivo: &str,
    ) -> bool {
        ultimo.as_ref() != Some(&(nombre.to_string(), motivo.to_string()))
    }

    /// True si la variante redefine explícitamente `campo` en sus overrides.
    pub fn es_override(
        overrides: &Option<serde_json::Map<String, serde_json::Value>>,
        campo: &str,
    ) -> bool {
        overrides
            .as_ref()
            .is_some_and(|mapa| mapa.contains_key(campo))
    }

    /// Marca de una fila de valores resueltos: lo que la variante redefine
    /// frente a lo que hereda de la base.
    pub fn marca_resuelto(es_override: bool) -> &'static str {
        if es_override {
            "(override)"
        } else {
            "(heredado)"
        }
    }

    pub fn render_material(
        &mut self,
        ui: &mut Ui,
        ruta: &Path,
        assets_root: &Path,
        scene_state: &Arc<Mutex<SceneState>>,
    ) {
        if self.material_ruta.as_deref() != Some(ruta) {
            self.cargar_material(ruta);
        }

        let nombre = nombre_material(ruta).unwrap_or_else(|| ruta.display().to_string());
        let ruta_visible = match ruta.strip_prefix(assets_root) {
            Ok(rel) => {
                let partes: Vec<String> = rel
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                        _ => None,
                    })
                    .collect();
                format!("Assets/{}", partes.join("/"))
            }
            Err(_) => ruta.display().to_string(),
        };

        ui.heading("Inspector");
        ui.separator();
        ui.label(
            RichText::new(format!("🎨 {} (Material)", nombre))
                .strong()
                .size(15.0),
        );
        ui.weak(format!("Ruta: {ruta_visible}"));
        ui.separator();

        if let Some(error) = self.material_error.clone() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("No se puede editar el material: {error}"),
            );
            if ui.button("Reintentar").clicked() {
                // Fuerza la relectura en el siguiente frame.
                self.material_ruta = None;
                ui.ctx().request_repaint();
            }
        } else {
            // Preview (antes del préstamo mutable de material_valor):
            // Preview (antes del préstamo mutable de material_valor):
            // si es una variante, se usa el material resuelto.
            let mut aviso_variante: Option<String> = None;
            let mut material_resuelto: Option<glass_core::MaterialData> = None;
            let albedo_preview = if let Some(valor) = self.material_valor.as_ref() {
                let es_variante = valor
                    .variant_of
                    .as_deref()
                    .is_some_and(|base| !base.is_empty());
                if es_variante {
                    let cargar = |n: &str| {
                        if n == nombre.as_str() {
                            // El asset que se edita: el valor en memoria
                            // (puede llevar cambios sin guardar aún).
                            return Some(valor.clone());
                        }
                        let path = assets_root.join(format!("materials/{n}.material.json"));
                        std::fs::read_to_string(path)
                            .ok()
                            .and_then(|texto| {
                                serde_json::from_str::<glass_core::MaterialData>(&texto).ok()
                            })
                    };
                    match glass_core::material::resolver_variante_material(
                        nombre.as_str(),
                        cargar,
                        &mut Vec::new(),
                    ) {
                        Ok(resuelto) => {
                            self.ultimo_aviso_variante = None;
                            let albedo = resuelto.albedo;
                            material_resuelto = Some(resuelto);
                            Some(albedo)
                        }
                        Err(e) => {
                            if Self::debe_emitir_aviso_variante(
                                &self.ultimo_aviso_variante,
                                &nombre,
                                &e,
                            ) {
                                log::warn!(
                                    "Variante del material '{}' sin resolver para la preview: {e}",
                                    nombre
                                );
                                self.ultimo_aviso_variante =
                                    Some((nombre.clone(), e.clone()));
                            }
                            aviso_variante = Some(e);
                            Some(valor.albedo)
                        }
                    }
                } else {
                    self.ultimo_aviso_variante = None;
                    Some(valor.albedo)
                }
            } else {
                None
            };
            if let Some(albedo) = albedo_preview {
                let albedo_bytes: [u8; 4] = [
                    (albedo[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (albedo[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (albedo[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (albedo[3].clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
                let necesita = self.material_preview_tex.is_none()
                    || self.material_preview_albedo != Some(albedo_bytes);
                if necesita {
                    let modelo = super::miniatura_modelo::modelo_esfera_preview(albedo);
                    let pixeles = super::miniatura_modelo::renderizar_miniatura_modelo(
                        &modelo, 128,
                    );
                    let imagen = egui::ColorImage::from_rgba_unmultiplied(
                        [128, 128],
                        &pixeles,
                    );
                    let tex = ui.ctx().load_texture(
                        format!("material_preview_{}", ruta.display()),
                        imagen,
                        egui::TextureOptions::LINEAR,
                    );
                    self.material_preview_tex = Some(tex);
                    self.material_preview_albedo = Some(albedo_bytes);
                }
            }
            if let Some(tex) = &self.material_preview_tex {
                egui::CollapsingHeader::new("Vista previa")
                    .id_salt("material_vista_previa")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.image((tex.id(), egui::vec2(128.0, 128.0)))
                            .on_hover_text(
                                "Esfera con el color base (sin texturas ni PBR completo)",
                            );
                    });
            }
            if let Some(motivo) = &aviso_variante {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("Variante sin resolver: {motivo}"),
                );
            }
            ui.separator();

            let mut consolidar = false;
            if let Some(valor) = self.material_valor.as_mut() {
                // --- Shader ---
                let es_grafo = valor.shader.starts_with("graph:");
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Shader:");
                    egui::ComboBox::from_id_salt("material_shader_combo")
                        .selected_text(if es_grafo {
                            "Grafo"
                        } else {
                            "PBR (integrado)"
                        })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(!es_grafo, "PBR (integrado)")
                                .clicked()
                                && es_grafo
                            {
                                valor.shader = "pbr".to_string();
                                consolidar = true;
                            }
                            if ui.selectable_label(es_grafo, "Grafo").clicked() && !es_grafo {
                                valor.shader = "graph:".to_string();
                            }
                        });
                });
                if valor.shader.starts_with("graph:") {
                    let mut nombre_grafo = valor
                        .shader
                        .strip_prefix("graph:")
                        .unwrap_or("")
                        .to_string();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut nombre_grafo)
                            .hint_text("nombre del grafo"),
                    );
                    if r.changed() {
                        if nombre_grafo.trim().is_empty() {
                            valor.shader = "pbr".to_string();
                        } else {
                            valor.shader = format!("graph:{nombre_grafo}");
                        }
                        consolidar = true;
                    }
                    consolidar |= control_consolidado(&r);
                }

                // --- Superficie ---
                ui.separator();
                ui.strong("Superficie");

                fn def_pbr<'a>(
                    defs: &'a [glass_core::shader_graph::PropertyDef],
                    nombre: &str,
                ) -> &'a glass_core::shader_graph::PropertyDef {
                    defs.iter()
                        .find(|def| def.name.as_str() == nombre)
                        .unwrap_or_else(|| panic!("definicion PBR faltante: {nombre}"))
                }

                let defs_pbr = glass_core::material::defs_propiedades_pbr();
                let def_albedo = def_pbr(defs_pbr.as_slice(), "albedo");
                let def_texture = def_pbr(defs_pbr.as_slice(), "texture");
                let def_metallic = def_pbr(defs_pbr.as_slice(), "metallic");
                let def_roughness = def_pbr(defs_pbr.as_slice(), "roughness");
                let def_emissive = def_pbr(defs_pbr.as_slice(), "emissive");
                let def_emissive_intensity = def_pbr(defs_pbr.as_slice(), "emissive_intensity");
                let def_tiling = def_pbr(defs_pbr.as_slice(), "tiling");
                let def_offset = def_pbr(defs_pbr.as_slice(), "offset");
                let def_transparent = def_pbr(defs_pbr.as_slice(), "transparent");
                let metallic_min = def_metallic.min.unwrap_or(0.0);
                let metallic_max = def_metallic.max.unwrap_or(1.0);
                let roughness_min = def_roughness.min.unwrap_or(0.0);
                let roughness_max = def_roughness.max.unwrap_or(1.0);
                let emissive_intensity_min = def_emissive_intensity.min.unwrap_or(0.0) as f64;

                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_albedo.label.as_deref().unwrap_or("Albedo"));
                    let r = ui.color_edit_button_rgba_unmultiplied(&mut valor.albedo);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_texture.label.as_deref().unwrap_or("Textura"));
                    let r = ui.text_edit_singleline(&mut valor.texture);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_metallic.label.as_deref().unwrap_or("Metallic"));
                    let r = ui.add(egui::Slider::new(
                        &mut valor.metallic,
                        metallic_min..=metallic_max,
                    ));
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_roughness.label.as_deref().unwrap_or("Roughness"));
                    let r = ui.add(egui::Slider::new(
                        &mut valor.roughness,
                        roughness_min..=roughness_max,
                    ));
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Mapa de normales:");
                    let r = ui.text_edit_singleline(&mut valor.normal_texture);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Escala de normales");
                    let r = ui.add(
                        egui::DragValue::new(&mut valor.normal_scale)
                            .range(0.0..=4.0)
                            .speed(0.01),
                    );
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Mapa metálico/rugosidad:");
                    let r = ui.text_edit_singleline(&mut valor.metallic_roughness_texture);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Mapa de oclusión:");
                    let r = ui.text_edit_singleline(&mut valor.occlusion_texture);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Fuerza de oclusión");
                    let r = ui.add(
                        egui::DragValue::new(&mut valor.occlusion_strength)
                            .range(0.0..=2.0)
                            .speed(0.01),
                    );
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_emissive.label.as_deref().unwrap_or("Emisivo"));
                    let mut emisivo_rgba = [
                        valor.emissive[0],
                        valor.emissive[1],
                        valor.emissive[2],
                        1.0,
                    ];
                    let r = ui.color_edit_button_rgba_unmultiplied(&mut emisivo_rgba);
                    if r.changed() {
                        valor.emissive =
                            [emisivo_rgba[0], emisivo_rgba[1], emisivo_rgba[2]];
                    }
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(
                        ui,
                        def_emissive_intensity
                            .label
                            .as_deref()
                            .unwrap_or("Intensidad emisiva"),
                    );
                    let r = ui.add(
                        egui::DragValue::new(&mut valor.emissive_intensity)
                            .range(emissive_intensity_min..=f32::MAX as f64) // sin maximo en la def
                            .speed(0.01),
                    );
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Textura emisiva:");
                    let r = ui.text_edit_singleline(&mut valor.emissive_texture);
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_tiling.label.as_deref().unwrap_or("Tiling"));
                    ui.label(RichText::new("X").color(Color32::from_rgb(240, 90, 90)));
                    let r0 = ui.add(egui::DragValue::new(&mut valor.tiling[0]).speed(0.01));
                    consolidar |= control_consolidado(&r0);
                    ui.label(RichText::new("Y").color(Color32::from_rgb(120, 220, 120)));
                    let r1 = ui.add(egui::DragValue::new(&mut valor.tiling[1]).speed(0.01));
                    consolidar |= control_consolidado(&r1);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, def_offset.label.as_deref().unwrap_or("Offset"));
                    ui.label(RichText::new("X").color(Color32::from_rgb(240, 90, 90)));
                    let r0 = ui.add(egui::DragValue::new(&mut valor.offset[0]).speed(0.01));
                    consolidar |= control_consolidado(&r0);
                    ui.label(RichText::new("Y").color(Color32::from_rgb(120, 220, 120)));
                    let r1 = ui.add(egui::DragValue::new(&mut valor.offset[1]).speed(0.01));
                    consolidar |= control_consolidado(&r1);
                });

                // --- Opciones ---
                ui.separator();
                ui.strong("Opciones");
                let r = ui.checkbox(
                    &mut valor.transparent,
                    def_transparent.label.as_deref().unwrap_or("Transparente"),
                );
                consolidar |= control_consolidado(&r);
                let r = ui.checkbox(&mut valor.alpha_clip, "Recorte alfa");
                consolidar |= control_consolidado(&r);
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Corte");
                    let r = ui.add(
                        egui::DragValue::new(&mut valor.alpha_cutoff)
                            .range(0.0..=1.0)
                            .speed(0.01),
                    );
                    consolidar |= control_consolidado(&r);
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Cull:");
                    egui::ComboBox::from_id_salt("material_cull_combo")
                        .selected_text(match valor.cull.as_str() {
                            "back" => "Traseras (back)",
                            "front" => "Delanteras (front)",
                            _ => "Doble cara (both)",
                        })
                        .show_ui(ui, |ui| {
                            for opcion in ["both", "back", "front"] {
                                let etiqueta = match opcion {
                                    "back" => "Traseras (back)",
                                    "front" => "Delanteras (front)",
                                    _ => "Doble cara (both)",
                                };
                                if ui
                                    .selectable_value(
                                        &mut valor.cull,
                                        opcion.to_string(),
                                        etiqueta,
                                    )
                                    .changed()
                                {
                                    consolidar = true;
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Mezcla:");
                    ui.add_enabled_ui(valor.transparent, |ui| {
                        egui::ComboBox::from_id_salt("material_blend_combo")
                            .selected_text(valor.blend_mode.clone())
                            .show_ui(ui, |ui| {
                                for opcion in
                                    ["alpha", "premultiply", "additive", "multiply"]
                                {
                                    if ui
                                        .selectable_value(
                                            &mut valor.blend_mode,
                                            opcion.to_string(),
                                            opcion,
                                        )
                                        .changed()
                                    {
                                        consolidar = true;
                                    }
                                }
                            });
                    });
                });
                let r = ui.checkbox(&mut valor.preserve_specular, "Preservar especular");
                consolidar |= control_consolidado(&r);
                let r = ui.checkbox(&mut valor.receive_shadows, "Recibe sombras");
                consolidar |= control_consolidado(&r);
                let r = ui.checkbox(&mut valor.specular_highlights, "Brillos especulares");
                consolidar |= control_consolidado(&r);
                let r = ui.checkbox(&mut valor.env_reflections, "Reflejos de entorno");
                consolidar |= control_consolidado(&r);
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Cola de render");
                    let r = ui.add(
                        egui::DragValue::new(&mut valor.render_queue)
                            .range(0..=5000)
                            .speed(1),
                    );
                    consolidar |= control_consolidado(&r);
                });

                // --- Variante ---
                ui.separator();
                ui.strong("Variante");
                let mut variant_str = valor.variant_of.clone().unwrap_or_default();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut variant_str)
                        .hint_text("material base (opcional)"),
                );
                if r.changed() {
                    let t = variant_str.trim();
                    valor.variant_of =
                        if t.is_empty() { None } else { Some(t.to_string()) };
                }
                consolidar |= control_consolidado(&r);
                let tiene_variante = valor
                    .variant_of
                    .as_deref()
                    .is_some_and(|base| !base.is_empty());
                if !tiene_variante {
                    ui.label(
                        "Define un material base (variant_of) para añadir sobrescrituras.",
                    );
                } else {
                    const CAMPOS_OVERRIDE: &[&str] = &[
                        "albedo",
                        "texture",
                        "metallic",
                        "roughness",
                        "emissive",
                        "emissive_intensity",
                        "tiling",
                        "offset",
                        "transparent",
                        "shader",
                        "shader_properties",
                        "normal_texture",
                        "normal_scale",
                        "metallic_roughness_texture",
                        "occlusion_texture",
                        "occlusion_strength",
                        "emissive_texture",
                        "alpha_clip",
                        "alpha_cutoff",
                        "cull",
                        "blend_mode",
                        "preserve_specular",
                        "receive_shadows",
                        "render_queue",
                        "specular_highlights",
                        "env_reflections",
                    ];
                    ui.label("Sobrescrituras de la variante:");
                    let mut filas: Vec<(String, serde_json::Value)> = valor
                        .variant_overrides
                        .take()
                        .map(|mapa| mapa.into_iter().collect())
                        .unwrap_or_default();
                    filas.sort_by(|a, b| a.0.cmp(&b.0));
                    let mut borrar: Vec<usize> = Vec::new();
                    let mut error_override: Option<String> = None;
                    for (i, (clave, valor_json)) in filas.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let mut nueva_clave = clave.clone();
                            egui::ComboBox::from_id_salt(format!(
                                "material_override_campo_{i}"
                            ))
                            .selected_text(nueva_clave.clone())
                            .show_ui(ui, |ui| {
                                for campo in CAMPOS_OVERRIDE {
                                    if ui
                                        .selectable_label(
                                            nueva_clave.as_str() == *campo,
                                            *campo,
                                        )
                                        .clicked()
                                    {
                                        nueva_clave = (*campo).to_string();
                                    }
                                }
                            });
                            if nueva_clave.as_str() != clave.as_str() {
                                *clave = nueva_clave;
                                consolidar = true;
                            }
                            let mut texto = serde_json::to_string(&*valor_json)
                                .unwrap_or_else(|_| "null".to_string());
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut texto)
                                    .desired_width(160.0),
                            );
                            if r.changed() {
                                match serde_json::from_str::<serde_json::Value>(&texto) {
                                    Ok(v) => {
                                        *valor_json = v;
                                        consolidar = true;
                                    }
                                    Err(e) => {
                                        error_override = Some(format!(
                                            "JSON inválido en la sobrescritura '{}': {e}",
                                            clave.as_str()
                                        ));
                                    }
                                }
                            }
                            consolidar |= control_consolidado(&r);
                            if ui.button("Borrar").clicked() {
                                borrar.push(i);
                                consolidar = true;
                            }
                        });
                    }
                    for i in borrar.into_iter().rev() {
                        filas.remove(i);
                    }
                    if ui.button("Añadir sobrescritura").clicked() {
                        filas.push((
                            "albedo".to_string(),
                            serde_json::json!(1.0),
                        ));
                        consolidar = true;
                    }
                    if let Some(error) = &error_override {
                        ui.colored_label(ui.visuals().error_fg_color, error.clone());
                    }
                    let mut mapa = serde_json::Map::new();
                    for (clave, valor_json) in filas {
                        mapa.insert(clave, valor_json);
                    }
                    valor.variant_overrides = if mapa.is_empty() {
                        None
                    } else {
                        Some(mapa)
                    };
                }
                ui.weak(format!(
                    "Propiedades de grafo: {}.",
                    valor.shader_properties.len()
                ));

                // Valores resueltos de la variante (solo lectura): lo que el
                // material renderiza de verdad, con la marca de lo que la
                // variante redefine frente a lo que hereda de la base.
                if let Some(resuelto) = material_resuelto.as_ref() {
                    ui.separator();
                    ui.strong("Valores resueltos");
                    let marca = |campo: &str| {
                        Self::marca_resuelto(Self::es_override(&valor.variant_overrides, campo))
                    };
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Albedo:");
                        ui.label(format!(
                            "({:.2}, {:.2}, {:.2}, {:.2})",
                            resuelto.albedo[0],
                            resuelto.albedo[1],
                            resuelto.albedo[2],
                            resuelto.albedo[3]
                        ));
                        ui.weak(marca("albedo"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Textura:");
                        ui.label(if resuelto.texture.is_empty() {
                            "(sin textura)".to_string()
                        } else {
                            resuelto.texture.clone()
                        });
                        ui.weak(marca("texture"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Metálico:");
                        ui.label(format!("{:.2}", resuelto.metallic));
                        ui.weak(marca("metallic"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Rugosidad:");
                        ui.label(format!("{:.2}", resuelto.roughness));
                        ui.weak(marca("roughness"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Emisivo:");
                        ui.label(format!(
                            "({:.2}, {:.2}, {:.2})",
                            resuelto.emissive[0],
                            resuelto.emissive[1],
                            resuelto.emissive[2]
                        ));
                        ui.weak(marca("emissive"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Intensidad emisiva:");
                        ui.label(format!("{:.2}", resuelto.emissive_intensity));
                        ui.weak(marca("emissive_intensity"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Tiling:");
                        ui.label(format!("({:.2}, {:.2})", resuelto.tiling[0], resuelto.tiling[1]));
                        ui.weak(marca("tiling"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Offset:");
                        ui.label(format!("({:.2}, {:.2})", resuelto.offset[0], resuelto.offset[1]));
                        ui.weak(marca("offset"));
                    });
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Transparente:");
                        ui.label(if resuelto.transparent { "sí" } else { "no" });
                        ui.weak(marca("transparent"));
                    });
                }

            }
            if consolidar {
                self.guardar_material_si_cambio(ruta, nombre.as_str());
            }
            if let Some(error) = &self.material_error_guardado {
                ui.colored_label(ui.visuals().error_fg_color, error.clone());
            }
        }

        ui.separator();
        ui.strong("Referenciado por");
        let referencias = scene_state
            .lock()
            .map(|scene| referencias_a_material(&scene, nombre.as_str()))
            .unwrap_or_default();
        if referencias.is_empty() {
            ui.weak("(ninguna entidad lo referencia todavía)");
        } else {
            for linea in &referencias {
                ui.label(linea);
            }
        }
    }

    // P4 (V7): 8 argumentos (7 + self) — el Inspector renderiza
    // demasiadas cosas para agruparlas sin una refactorización mayor;
    // el parámetro extra es el aviso de pool lleno del canvas.
    #[allow(clippy::too_many_arguments)]
        pub fn render(
        &mut self,
        ui: &mut Ui,
        selected_id: Option<u64>,
        selected_ids: &[u64],
        scene_state: &Arc<Mutex<SceneState>>,
        model_bounds: &std::collections::HashMap<String, ([f32; 3], [f32; 3])>,
        assets_root: &Path,
        camara_seleccionada: Option<u64>,
        canvas_sin_set: &std::collections::HashSet<u64>,
    ) {
        let escena_bloqueada = if self.inspector_fijado {
            scene_state.lock().ok()
        } else {
            None
        };
        if let Some(scene) = escena_bloqueada {
            let existentes: Vec<u64> = scene.entities.iter().map(|e| e.id).collect();
            podar_ids_fijados(&mut self.fijado_ids, &mut self.fijado_primaria, &existentes);
        }
        if self.inspector_fijado && self.fijado_ids.is_empty() {
            self.inspector_fijado = false;
            self.fijado_primaria = None;
        }
        let ids_fijados = if self.inspector_fijado {
            self.fijado_ids.clone()
        } else {
            Vec::new()
        };
        let selected_ids: &[u64] = ids_efectivos(self.inspector_fijado, &ids_fijados, selected_ids);
        let selected_id = if self.inspector_fijado {
            self.fijado_primaria
        } else {
            selected_id
        };
        if self.physmat_disponibles_root.as_deref() != Some(assets_root) {
            self.physmat_disponibles = listar_physmats(assets_root);
            self.physmat_disponibles_root = Some(assets_root.to_path_buf());
        }

        if self.imagenes_disponibles_root.as_deref() != Some(assets_root) {
            self.imagenes_disponibles = listar_imagenes(assets_root);
            self.imagenes_disponibles_root = Some(assets_root.to_path_buf());
        }
        self.collider_activo = None;
        ui.horizontal(|ui| {
            ui.heading("Inspector");
            if self.inspector_fijado {
                ui.label(RichText::new("FIJADO").color(Color32::YELLOW));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        selected_id.is_some() || self.inspector_fijado,
                        egui::Button::new(if self.inspector_fijado { "🔒" } else { "🔓" }),
                    )
                    .on_hover_text(if self.inspector_fijado {
                        "Soltar el candado: el Inspector vuelve a seguir a la selección"
                    } else {
                        "Fijar el Inspector en la selección actual"
                    })
                    .clicked()
                {
                    if self.inspector_fijado {
                        self.inspector_fijado = false;
                        self.fijado_ids.clear();
                        self.fijado_primaria = None;
                    } else if let Some(id) = selected_id {
                        self.inspector_fijado = true;
                        self.fijado_ids = selected_ids.to_vec();
                        self.fijado_primaria = Some(id);
                    }
                }
                if ui
                    .selectable_label(self.modo_debug, "Debug")
                    .on_hover_text("Modo Debug: muestra los valores en crudo de la entidad")
                    .clicked()
                {
                    self.modo_debug = !self.modo_debug;
                }
                if let Some(id) = selected_id {
                    ui.label(RichText::new(format!("#{id}")).color(Color32::GRAY));
                }
            });
        });
        ui.separator();

        let mut scene = match scene_state.lock() {
            Ok(s) => s,
            Err(_) => return,
        };

        // Toggle (paquete 7): exclusividad aplazada por la tarjeta Is
        // On (se aplica aquí, con la escena libre y antes de tomar la
        // entidad en mutable).
        let pendientes_toggle = std::mem::take(&mut self.pendiente_toggle_exclusividad);
        for id in pendientes_toggle {
            let escrituras =
                glass_core::scene::escrituras_al_encender_toggle(&scene.entities, id);
            for (eid, valor) in escrituras {
                if let Some(e) = scene.entities.iter_mut().find(|e| e.id == eid) {
                    if let Some(t) = e.ui_toggle.as_mut() {
                        t.is_on = valor;
                    }
                }
            }
        }

        // Estado del vínculo de prefab de la seleccionada (Fase C): se
        // calcula con préstamos inmutables ANTES de tomar la entidad en
        // mutable, porque dentro del ScrollArea la entidad está prestada
        // y no se puede recorrer la escena.
        let info_prefab = selected_id.and_then(|id| {
            let raiz_proyecto = assets_root.parent().unwrap_or(assets_root);
            estado_instancia_prefab(&scene, id, raiz_proyecto).map(|estado| {
                let fuente = scene
                    .get_entity(id)
                    .and_then(|e| e.prefab_source.clone())
                    .unwrap_or_default();
                let variante_de = glass_core::prefab::Prefab::cargar_desde_proyecto(
                    raiz_proyecto,
                    &fuente,
                )
                .and_then(|p| p.variant_of);
                (fuente, estado, variante_de)
            })
        });

        // Lista de cámaras de la escena (P2, V7): snapshot (id, nombre,
        // fov) para el picker de cámara del Canvas. Se calcula ANTES de
        // tomar la entidad seleccionada en mutable: dentro de las
        // secciones la entidad está prestada y la escena no se puede
        // recorrer.
        let camaras_escena: Vec<(u64, String, f32)> = scene
            .entities
            .iter()
            .filter(|e| e.camera.is_some())
            .map(|e| {
                (
                    e.id,
                    e.name.clone(),
                    e.camera.as_ref().map(|c| c.fov).unwrap_or(60.0),
                )
            })
            .collect();

        // Lista de grupos de Toggle de la escena (paquete 7): snapshot
        // (id, nombre) para el picker de grupo de la tarjeta Toggle.
        // Se calcula ANTES de tomar la entidad en mutable, igual que
        // las cámaras.
        let grupos_toggle_escena: Vec<(u64, String)> = scene
            .entities
            .iter()
            .filter(|e| e.ui_toggle_group.is_some())
            .map(|e| (e.id, e.name.clone()))
            .collect();

        // Lista de Scrollbars de la escena (paquete 13): snapshot
        // (id, nombre) para los pickers de barra del ScrollRect.
        let scrollbars_escena: Vec<(u64, String)> = scene
            .entities
            .iter()
            .filter(|e| e.ui_scrollbar.is_some())
            .map(|e| (e.id, e.name.clone()))
            .collect();

        // Todas las entidades (id, nombre) para el picker de
        // contenido del ScrollRect (en la tarjeta se filtra a los
        // hijos del viewport).
        let entidades_escena: Vec<(u64, String)> = scene
            .entities
            .iter()
            .map(|e| (e.id, e.name.clone()))
            .collect();

        // Fallback del Canvas seleccionado (P2b, V7): true si está en
        // modo Camera y no tiene cámara válida (regla canónica: la
        // cámara de la vista, o el campo `camera` si es esa misma).
        // También se calcula ANTES de tomar la entidad en mutable.
        let canvas_sin_camara: bool = selected_id
            .and_then(|id| scene.get_entity(id))
            .and_then(|e| e.canvas.as_ref())
            .map(|c| {
                c.render_mode == MODO_CAMERA
                    && match glass_core::scene::SceneState::camara_de_la_vista(
                        &scene.entities,
                        camara_seleccionada,
                    ) {
                        Some(vista) => c.camera.map(|f| f != vista).unwrap_or(false),
                        None => true,
                    }
            })
            .unwrap_or(false);

                // H2 (NO APTO P1): la primaria puede no estar en la
                // multilista — las rutas de creación (ejecutar_accion, menú
                // GameObject, menú contextual 3D, nota_creacion) fijan solo
                // la primaria y la lista queda con los ids viejos. Si se
                // tomara el camino multi, el `unwrap()` de `primary_idx`
                // reventaría: se exige primaria presente en la lista y
                // existente en la escena, y si no, se cae al camino single.
                let es_multi = selected_ids.len() >= 2
                    && selected_id.is_some_and(|pid| {
                        selected_ids.contains(&pid)
                            && scene.entities.iter().any(|e| e.id == pid)
                    });
        let primary_id = selected_id;
        let mut multi_entities: Option<Vec<&mut EntityData>> = None;
        let entity: &mut EntityData;
        if es_multi {
            let mut ents: Vec<&mut EntityData> = scene
                .entities
                .iter_mut()
                .filter(|e| selected_ids.contains(&e.id))
                .collect();
            // Ordenar según el orden de selección
            ents.sort_by_key(|e| selected_ids.iter().position(|id| *id == e.id).unwrap());
            let pid = primary_id.unwrap();
            let primary_idx = ents.iter().position(|e| e.id == pid).unwrap();
            entity = ents.remove(primary_idx);
            multi_entities = Some(ents);
        } else {
            entity = match selected_id.and_then(|id| scene.entities.iter_mut().find(|e| e.id == id)) {
                Some(e) => e,
                None => {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("Ningún GameObject seleccionado.\nSelecciona uno en la Escena 3D o en la Jerarquía.").color(Color32::GRAY));
                    });
                    return;
                }
            };
        }

        // La lista de modelos del selector de malla se refresca al cambiar
        // la entidad seleccionada, cuando la sección pide un refresco, o
        // cuando el modelo actual no está en la lista cacheada: un horneado
        // de MeshForge o una conversión pueden crear el .glb sin cambiar la
        // selección, y dar el aviso "no está en assets/" con la lista vieja
        // sería falso. Si tras reescanear sigue sin aparecer, el aviso es
        // real y no se vuelve a reescanear para ese mismo valor.
        // El candado de escala es por entidad: al cambiar la selección
        // se suelta, como el resto de estado por selección del panel.
        if self.escala_bloqueada_para != Some(entity.id) {
            self.escala_bloqueada = false;
            self.escala_bloqueada_para = Some(entity.id);
        }

        let modelo_actual = entity
            .mesh
            .as_ref()
            .map(|m| m.model.clone())
            .unwrap_or_default();
        let falta_en_cache = !modelo_actual.is_empty()
            && !self.model_names.contains(&modelo_actual)
            && self.rescan_for_model.as_deref() != Some(modelo_actual.as_str());
        if self.model_names_dirty || self.model_names_for != Some(entity.id) || falta_en_cache {
            self.model_names = scan_model_names_in(assets_root);
            self.model_names_for = Some(entity.id);
            self.model_names_dirty = false;
            self.rescan_for_model = Some(modelo_actual);
        }

        // Lista de controladores disponibles (tarjeta Animator): mismo
        // caché por entidad seleccionada que `model_names`.
        let controlador_actual = entity
            .animator
            .as_ref()
            .map(|a| a.controller.clone())
            .unwrap_or_default();
        let falta_controlador_en_cache = !controlador_actual.is_empty()
            && !self.animator_names.contains(&controlador_actual)
            && self.rescan_for_controller.as_deref() != Some(controlador_actual.as_str());
        if self.animator_names_dirty || self.animator_names_for != Some(entity.id) || falta_controlador_en_cache {
            self.animator_names = scan_animator_names_in(&assets_root.join("animators"));
            self.animator_names_for = Some(entity.id);
            self.animator_names_dirty = false;
            self.rescan_for_controller = Some(controlador_actual);
        }

        // Foto del estado de la primaria para replicar componentes
        // añadidos en multi (a nivel de render: el espejo vive fuera
        // del ScrollArea, así que la foto también debe vivir aquí).
        let entidad_antes = if es_multi { Some((*entity).clone()) } else { None };
        let fisica_antes = if es_multi { entity.physics.clone() } else { None };
        let modelo_antes =
            entity.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default();

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.push_id(entity.id, |ui| {
                // ==========================================
                // 1. CABECERA DEL GAMEOBJECT ESTILO UNITY
                // ==========================================
                                if let Some(ref mut otros) = multi_entities {
                    // Ruta multi: cabecera
                    ui.horizontal(|ui| {
                        // Checkbox active: común o mixto
                        let mut active_comun = true;
                        let primer_active = entity.active;
                        for e in otros.iter() {
                            if e.active != primer_active {
                                active_comun = false;
                                break;
                            }
                        }
                        let mut active_val = if active_comun { primer_active } else { entity.active };
                        let resp = ui.checkbox(&mut active_val, "");
                        if !active_comun {
                            ui.label(RichText::new(" —").color(Color32::GRAY).small());
                        }
                        if resp.changed() {
                            entity.active = active_val;
                            for e in otros.iter_mut() {
                                e.active = active_val;
                            }
                        }

                        // Icono de la primaria
                        let icon = if entity.components.iter().any(|c| c == "Camera") {
                            "◎"
                        } else if entity.components.iter().any(|c| c == "Light") {
                            "☼"
                        } else if entity.components.iter().any(|c| c == "MeshRenderer") {
                            "⬡"
                        } else {
                            "▣"
                        };
                        ui.label(icon);

                        // Nombre solo primaria
                        ui.add_sized([(ui.available_width() - 170.0).max(130.0), 20.0], egui::TextEdit::singleline(&mut entity.name));

                        // Checkbox is_static: común o mixto
                        let mut static_comun = true;
                        let primer_static = entity.is_static;
                        for e in otros.iter() {
                            if e.is_static != primer_static {
                                static_comun = false;
                                break;
                            }
                        }
                        let mut static_val = if static_comun { primer_static } else { entity.is_static };
                        let resp = ui.checkbox(&mut static_val, "Static");
                        if !static_comun {
                            ui.label(RichText::new(" —").color(Color32::GRAY).small());
                        }
                        if resp.changed() {
                            entity.is_static = static_val;
                            for e in otros.iter_mut() {
                                e.is_static = static_val;
                            }
                        }

                        // Etiqueta "N objetos" + primaria
                        ui.label(RichText::new(format!("{} objetos", selected_ids.len())).color(Color32::GRAY));
                        ui.label(RichText::new(format!("#{}", primary_id.unwrap())).color(Color32::GRAY));
                    });
                    // TODO: combos Tag/Layer no incluidos en el ancla original; deben aplicarse a todas.
                } else {
                    // Ruta single: código original
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut entity.active, "");
                        let icon = if entity.components.iter().any(|c| c == "Camera") {
                            "◎"
                        } else if entity.components.iter().any(|c| c == "Light") {
                            "☼"
                        } else if entity.components.iter().any(|c| c == "MeshRenderer") {
                            "⬡"
                        } else {
                            "▣"
                        };
                        ui.label(icon);
                        ui.add_sized([(ui.available_width() - 170.0).max(130.0), 20.0], egui::TextEdit::singleline(&mut entity.name));
                        ui.checkbox(&mut entity.is_static, "Static");
                    });
                }

                                if es_multi {
                    // Etiquetas y capas en multi: se muestra el valor común si
                    // todas lo comparten; si es mixto, el de la primaria con
                    // " —". Cualquier cambio se escribe en todas.
                    let tag_comun = {
                        let mut comun: Option<String> = Some(entity.tag.clone());
                        if let Some(otros) = multi_entities.as_ref() {
                            for otra in otros.iter() {
                                let coincide = comun.as_deref() == Some(otra.tag.as_str());
                                if !coincide {
                                    comun = None;
                                    break;
                                }
                            }
                        }
                        comun
                    };
                    let layer_comun = {
                        let mut comun: Option<String> = Some(entity.layer.clone());
                        if let Some(otros) = multi_entities.as_ref() {
                            for otra in otros.iter() {
                                let coincide = comun.as_deref() == Some(otra.layer.as_str());
                                if !coincide {
                                    comun = None;
                                    break;
                                }
                            }
                        }
                        comun
                    };
                    let tag_texto = match &tag_comun {
                        Some(v) => v.clone(),
                        None => format!("{} —", entity.tag),
                    };
                    let layer_texto = match &layer_comun {
                        Some(v) => v.clone(),
                        None => format!("{} —", entity.layer),
                    };
                    ui.horizontal(|ui| {
                        etiqueta_fija(ui, "Tag:");
                        egui::ComboBox::from_id_salt(format!("tag_combo_{}", entity.id))
                            .selected_text(tag_texto)
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for opcion in [
                                    "Untagged",
                                    "Player",
                                    "MainCamera",
                                    "Platform",
                                    "Floor",
                                    "Obstacle",
                                ] {
                                    if ui
                                        .selectable_label(
                                            tag_comun.as_deref() == Some(opcion),
                                            opcion,
                                        )
                                        .clicked()
                                    {
                                        entity.tag = opcion.to_string();
                                        if let Some(otros) = multi_entities.as_mut() {
                                            for otra in otros.iter_mut() {
                                                otra.tag = opcion.to_string();
                                            }
                                        }
                                    }
                                }
                            });

                        ui.label("Layer:");
                        egui::ComboBox::from_id_salt(format!("layer_combo_{}", entity.id))
                            .selected_text(layer_texto)
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for opcion in [
                                    "Default",
                                    "TransparentFX",
                                    "Ignore Raycast",
                                    "Water",
                                    "UI",
                                ] {
                                    if ui
                                        .selectable_label(
                                            layer_comun.as_deref() == Some(opcion),
                                            opcion,
                                        )
                                        .clicked()
                                    {
                                        entity.layer = opcion.to_string();
                                        if let Some(otros) = multi_entities.as_mut() {
                                            for otra in otros.iter_mut() {
                                                otra.layer = opcion.to_string();
                                            }
                                        }
                                    }
                                }
                            });
                    });
                } else {
                ui.horizontal(|ui| {
                    etiqueta_fija(ui, "Tag:");
                    egui::ComboBox::from_id_salt(format!("tag_combo_{}", entity.id))
                        .selected_text(&entity.tag)
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut entity.tag, "Untagged".into(), "Untagged");
                            ui.selectable_value(&mut entity.tag, "Player".into(), "Player");
                            ui.selectable_value(&mut entity.tag, "MainCamera".into(), "MainCamera");
                            ui.selectable_value(&mut entity.tag, "Platform".into(), "Platform");
                            ui.selectable_value(&mut entity.tag, "Floor".into(), "Floor");
                            ui.selectable_value(&mut entity.tag, "Obstacle".into(), "Obstacle");
                        });

                    ui.label("Layer:");
                    egui::ComboBox::from_id_salt(format!("layer_combo_{}", entity.id))
                        .selected_text(&entity.layer)
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut entity.layer, "Default".into(), "Default");
                            ui.selectable_value(&mut entity.layer, "TransparentFX".into(), "TransparentFX");
                            ui.selectable_value(&mut entity.layer, "Ignore Raycast".into(), "Ignore Raycast");
                            ui.selectable_value(&mut entity.layer, "Water".into(), "Water");
                            ui.selectable_value(&mut entity.layer, "UI".into(), "UI");
                        });
                });
                }

                ui.separator();

                // ==========================================
                // 1b. PREFAB: fuente y estado del vínculo (Fase C)
                // ==========================================
                if let Some((fuente, estado, variante_de)) = &info_prefab {
                    ui.separator();
                    ui.label(RichText::new("Prefab").strong());
                    ui.label(RichText::new(fuente).small().color(Color32::GRAY));
                    if let Some(base) = variante_de {
                        ui.label(
                            RichText::new(format!("Variante de {base}"))
                                .small()
                                .color(Color32::LIGHT_BLUE),
                        );
                    }
                    match estado {
                        EstadoInstanciaPrefab::Intacta => {
                            ui.colored_label(
                                Color32::from_rgb(120, 200, 120),
                                "✓ Instancia intacta",
                            );
                        }
                        EstadoInstanciaPrefab::Modificada => {
                            ui.colored_label(
                                Color32::from_rgb(230, 180, 90),
                                "● Instancia modificada",
                            );
                        }
                        EstadoInstanciaPrefab::VinculoRoto => {
                            ui.colored_label(
                                Color32::from_rgb(230, 110, 110),
                                "⚠ Vínculo roto: el asset no se encuentra",
                            );
                        }
                    }
                    let puede_revertir = *estado != EstadoInstanciaPrefab::VinculoRoto;
                    if ui
                        .add_enabled(puede_revertir, egui::Button::new("↩ Revertir"))
                        .clicked()
                    {
                        self.confirmando_revertir_prefab = Some(entity.id);
                    }
                    if ui
                        .add_enabled(puede_revertir, egui::Button::new("📂 Abrir"))
                        .on_hover_text(
                            "Abre el asset del prefab para editarlo; Guardar escribe el .prefab.json",
                        )
                        .clicked()
                    {
                        self.pending_abrir_prefab = Some(fuente.clone());
                    }
                    if let Some((id, msg)) = &self.resultado_revertir_prefab {
                        if *id == entity.id {
                            ui.label(RichText::new(msg.as_str()).small());
                        }
                    }
                    // Fase D: lista de overrides de la instancia. Solo usa los
                    // datos del diff; la escena no se recorre aquí (la entidad
                    // está prestada en mutable).
                    if let Some(diff) = entity
                        .prefab_overrides
                        .as_ref()
                        .filter(|d| !d.esta_vacia())
                    {
                        let total =
                            diff.propiedades.len() + diff.anadidas.len() + diff.quitadas.len();
                        let mut accion: Option<AccionOverridePrefab> = None;
                        egui::CollapsingHeader::new(format!("Overrides ({total})"))
                            // Id fijo: el texto cambia con N y si no se
                            // cerraría el desplegable al aplicar/revertir.
                            .id_salt(("overrides_prefab", entity.id))
                            .show(ui, |ui| {
                                for p in &diff.propiedades {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{} · {}", p.local_id, p.path));
                                        ui.label(
                                            RichText::new(truncar_texto(&p.valor.to_string(), 24))
                                                .small()
                                                .color(Color32::GRAY),
                                        );
                                        if p.huerfana {
                                            ui.label(
                                                RichText::new("huérfana")
                                                    .small()
                                                    .color(Color32::from_rgb(220, 80, 80)),
                                            );
                                            if ui.small_button("Limpiar").clicked() {
                                                accion = Some(AccionOverridePrefab::LimpiarHuerfana {
                                                    local_id: p.local_id,
                                                    path: p.path.clone(),
                                                });
                                            }
                                        } else {
                                            if ui.small_button("Revertir").clicked() {
                                                accion = Some(AccionOverridePrefab::RevertirPropiedad {
                                                    local_id: p.local_id,
                                                    path: p.path.clone(),
                                                });
                                            }
                                            if ui.small_button("Aplicar").clicked() {
                                                accion = Some(AccionOverridePrefab::AplicarPropiedad {
                                                    local_id: p.local_id,
                                                    path: p.path.clone(),
                                                });
                                            }
                                        }
                                    });
                                }
                                for a in &diff.anadidas {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("+ {}", a.nombre));
                                        if ui.small_button("Revertir").clicked() {
                                            accion = Some(AccionOverridePrefab::RevertirAnadida {
                                                padre_local_id: a.padre_local_id,
                                                nombre: a.nombre.clone(),
                                                indice: a.indice,
                                            });
                                        }
                                        if ui.small_button("Aplicar").clicked() {
                                            accion = Some(AccionOverridePrefab::AplicarAnadida {
                                                padre_local_id: a.padre_local_id,
                                                nombre: a.nombre.clone(),
                                                indice: a.indice,
                                            });
                                        }
                                    });
                                }
                                for &local_id in &diff.quitadas {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("− local {local_id}"));
                                        if ui.small_button("Revertir").clicked() {
                                            accion = Some(AccionOverridePrefab::RevertirQuitada { local_id });
                                        }
                                        if ui.small_button("Aplicar").clicked() {
                                            accion = Some(AccionOverridePrefab::AplicarQuitada { local_id });
                                        }
                                    });
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.button("Aplicar todo").clicked() {
                                        accion = Some(AccionOverridePrefab::AplicarTodo);
                                    }
                                    if ui.button("Revertir todo").clicked() {
                                        accion = Some(AccionOverridePrefab::RevertirTodo);
                                    }
                                });
                            });
                        if let Some(a) = accion {
                            self.accion_override_prefab = Some((entity.id, a));
                        }
                    }
                    // Fuera del `if` del diff: el mensaje sigue visible
                    // cuando la última acción deja la instancia sin overrides.
                    if let Some((id, mensaje)) = &self.resultado_override_prefab {
                        if *id == entity.id {
                            ui.label(RichText::new(mensaje).small().color(Color32::GRAY));
                        }
                    }
                }

                // ==========================================
                // 2. COMPONENTE TRANSFORM (ESTILO UNITY)
                // Con RectTransform no se pinta (Fase B): la UI lleva
                // solo su tarjeta, como en Unity; rotación y escala
                // viven en la tarjeta RectTransform.
                // ==========================================
                if entity.rect_transform.is_none() {
                let mut reset_transform = false;
                let mut accion_transform = AccionCabecera::Nada;
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    pintar_banda_cabecera(ui);
                    celda_icono(ui, "📐");
                    let resp_titulo = ui.add(
                        egui::Label::new(RichText::new("Transform").strong())
                            .sense(egui::Sense::click()),
                    );
                    resp_titulo.context_menu(|ui| {
                        let a = menu_componente(
                            ui,
                            TipoComponente::Transform,
                            self.portapapeles.as_ref(),
                        );
                        if a != AccionCabecera::Nada {
                            accion_transform = a;
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Botón visible del menú de opciones de la tarjeta
                        // (el mismo menú del clic derecho sobre el título).
                        ui.menu_button(RichText::new("⋮"), |ui| {
                            let a = menu_componente(
                                ui,
                                TipoComponente::Transform,
                                self.portapapeles.as_ref(),
                            );
                            if a != AccionCabecera::Nada {
                                accion_transform = a;
                            }
                        })
                        .response
                        .on_hover_text("Opciones del componente");
                        if ui.small_button("⟲ Reset").clicked() {
                            reset_transform = true;
                        }
                    });
                });
                self.ejecutar_accion_cabecera(
                    entity,
                    TipoComponente::Transform,
                    accion_transform,
                );

                if reset_transform {
                    entity.transform.position = [0.0, 0.0, 0.0];
                    entity.transform.set_rotation_euler([0.0, 0.0, 0.0]);
                    entity.transform.scale = [1.0, 1.0, 1.0];
                    if let Some(ref mut otros) = multi_entities {
                        for e in otros.iter_mut() {
                            e.transform.position = [0.0, 0.0, 0.0];
                            e.transform.set_rotation_euler([0.0, 0.0, 0.0]);
                            e.transform.scale = [1.0, 1.0, 1.0];
                        }
                    }
                }

                                egui::Grid::new(format!("transform_grid_{}", entity.id))
                    .num_columns(2)
                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        let red = Color32::from_rgb(235, 75, 75);
                        let green = Color32::from_rgb(75, 205, 100);
                        let blue = Color32::from_rgb(70, 140, 245);

                        if es_multi {
                            // Valores comunes de todas las seleccionadas (la
                            // primaria incluida) para detectar los ejes mixtos.
                            let mut posiciones: Vec<[f32; 3]> = Vec::new();
                            let mut rotaciones: Vec<[f32; 3]> = Vec::new();
                            let mut escalas: Vec<[f32; 3]> = Vec::new();
                            posiciones.push(entity.transform.position);
                            rotaciones.push(entity.transform.rotation());
                            escalas.push(entity.transform.scale);
                            if let Some(otros) = multi_entities.as_ref() {
                                for otra in otros.iter() {
                                    posiciones.push(otra.transform.position);
                                    rotaciones.push(otra.transform.rotation());
                                    escalas.push(otra.transform.scale);
                                }
                            }
                            let pos_comun = valores_comunes(&posiciones);
                            let rot_comun = valores_comunes(&rotaciones);
                            let esc_comun = valores_comunes(&escalas);

                            // Posición (multi): cada eje se edita sobre una copia
                            // local; si el eje es mixto parte del valor de la
                            // primaria y se marca con "≠". Cualquier cambio se
                            // aplica a todas las seleccionadas.
                            etiqueta_fija(ui, "Posición");
                            let mut pos_local = [
                                pos_comun[0].unwrap_or(entity.transform.position[0]),
                                pos_comun[1].unwrap_or(entity.transform.position[1]),
                                pos_comun[2].unwrap_or(entity.transform.position[2]),
                            ];
                            let (pos_cambio_x, pos_cambio_y, pos_cambio_z) = ui.columns(3, |cols| {
                                (
                                    cols[0].horizontal(|ui| {
                                        ui.colored_label(red, "X");
                                        if pos_comun[0].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut pos_local[0]).speed(0.05),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[1].horizontal(|ui| {
                                        ui.colored_label(green, "Y");
                                        if pos_comun[1].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut pos_local[1]).speed(0.05),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[2].horizontal(|ui| {
                                        ui.colored_label(blue, "Z");
                                        if pos_comun[2].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut pos_local[2]).speed(0.05),
                                        )
                                        .changed()
                                    }).inner,
                                )
                            });
                            let pos_cambios = [pos_cambio_x, pos_cambio_y, pos_cambio_z];
                            for (eje, cambio) in pos_cambios.iter().enumerate() {
                                if *cambio {
                                    let nuevo = pos_local[eje];
                                    entity.transform.position[eje] = nuevo;
                                    if let Some(otros) = multi_entities.as_mut() {
                                        for otra in otros.iter_mut() {
                                            otra.transform.position[eje] = nuevo;
                                        }
                                    }
                                }
                            }
                            ui.end_row();

                            // Rotación (multi): se edita el Euler local y se
                            // reaplica el setter en cada entidad para no dejar
                            // el cuaternión autoritativo desactualizado.
                            etiqueta_fija(ui, "Rotación");
                            let rot_primaria = entity.transform.rotation();
                            let mut rot_local = [
                                rot_comun[0].unwrap_or(rot_primaria[0]),
                                rot_comun[1].unwrap_or(rot_primaria[1]),
                                rot_comun[2].unwrap_or(rot_primaria[2]),
                            ];
                            let (rot_cambio_x, rot_cambio_y, rot_cambio_z) = ui.columns(3, |cols| {
                                (
                                    cols[0].horizontal(|ui| {
                                        ui.colored_label(red, "X");
                                        if rot_comun[0].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut rot_local[0]).speed(0.5).suffix("°"),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[1].horizontal(|ui| {
                                        ui.colored_label(green, "Y");
                                        if rot_comun[1].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut rot_local[1]).speed(0.5).suffix("°"),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[2].horizontal(|ui| {
                                        ui.colored_label(blue, "Z");
                                        if rot_comun[2].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut rot_local[2]).speed(0.5).suffix("°"),
                                        )
                                        .changed()
                                    }).inner,
                                )
                            });
                            let rot_cambios = [rot_cambio_x, rot_cambio_y, rot_cambio_z];
                            for (eje, cambio) in rot_cambios.iter().enumerate() {
                                if *cambio {
                                    let nuevo = rot_local[eje];
                                    let mut euler = entity.transform.rotation();
                                    euler[eje] = nuevo;
                                    entity.transform.set_rotation_euler(euler);
                                    if let Some(otros) = multi_entities.as_mut() {
                                        for otra in otros.iter_mut() {
                                            let mut euler_otra = otra.transform.rotation();
                                            euler_otra[eje] = nuevo;
                                            otra.transform.set_rotation_euler(euler_otra);
                                        }
                                    }
                                }
                            }
                            ui.end_row();

                            // Escala (multi): el candado de proporción actúa
                            // por entidad, cada una con su escala actual.
                            let texto_candado = if self.escala_bloqueada {
                                "🔒 Escala"
                            } else {
                                "🔓 Escala"
                            };
                            if ui.small_button(texto_candado).clicked() {
                                self.escala_bloqueada = !self.escala_bloqueada;
                            }
                            let esc_primaria = entity.transform.scale;
                            let mut esc_local = [
                                esc_comun[0].unwrap_or(esc_primaria[0]),
                                esc_comun[1].unwrap_or(esc_primaria[1]),
                                esc_comun[2].unwrap_or(esc_primaria[2]),
                            ];
                            let (esc_cambio_x, esc_cambio_y, esc_cambio_z) = ui.columns(3, |cols| {
                                (
                                    cols[0].horizontal(|ui| {
                                        ui.colored_label(red, "X");
                                        if esc_comun[0].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut esc_local[0]).speed(0.02),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[1].horizontal(|ui| {
                                        ui.colored_label(green, "Y");
                                        if esc_comun[1].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut esc_local[1]).speed(0.02),
                                        )
                                        .changed()
                                    }).inner,
                                    cols[2].horizontal(|ui| {
                                        ui.colored_label(blue, "Z");
                                        if esc_comun[2].is_none() {
                                            ui.label("—");
                                        }
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut esc_local[2]).speed(0.02),
                                        )
                                        .changed()
                                    }).inner,
                                )
                            });
                            let esc_cambios = [esc_cambio_x, esc_cambio_y, esc_cambio_z];
                            for (eje, cambio) in esc_cambios.iter().enumerate() {
                                if *cambio {
                                    let nuevo = esc_local[eje];
                                    if self.escala_bloqueada {
                                        let escala_primaria = entity.transform.scale;
                                        entity.transform.scale =
                                            escala_proporcional(escala_primaria, eje, nuevo);
                                        if let Some(otros) = multi_entities.as_mut() {
                                            for otra in otros.iter_mut() {
                                                let escala_otra = otra.transform.scale;
                                                otra.transform.scale =
                                                    escala_proporcional(escala_otra, eje, nuevo);
                                            }
                                        }
                                    } else {
                                        entity.transform.scale[eje] = nuevo;
                                        if let Some(otros) = multi_entities.as_mut() {
                                            for otra in otros.iter_mut() {
                                                otra.transform.scale[eje] = nuevo;
                                            }
                                        }
                                    }
                                }
                            }
                            ui.end_row();
                        } else {
                        // Posición
                        etiqueta_fija(ui, "Posición");
                        ui.columns(3, |cols| {
                            cols[0].horizontal(|ui| {
                                ui.colored_label(red, "X");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut entity.transform.position[0]).speed(0.05));
                            });
                            cols[1].horizontal(|ui| {
                                ui.colored_label(green, "Y");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut entity.transform.position[1]).speed(0.05));
                            });
                            cols[2].horizontal(|ui| {
                                ui.colored_label(blue, "Z");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut entity.transform.position[2]).speed(0.05));
                            });
                        });
                        ui.end_row();

                        // Rotación. Se edita una copia del Euler y se reaplica
                        // por el setter para que el cuaternión autoritativo no
                        // quede desactualizado cuando el usuario mueve un campo.
                        etiqueta_fija(ui, "Rotación");
                        let mut rot_euler = entity.transform.rotation();
                        ui.columns(3, |cols| {
                            cols[0].horizontal(|ui| {
                                ui.colored_label(red, "X");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut rot_euler[0]).speed(0.5).suffix("°"),
                                );
                            });
                            cols[1].horizontal(|ui| {
                                ui.colored_label(green, "Y");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut rot_euler[1]).speed(0.5).suffix("°"),
                                );
                            });
                            cols[2].horizontal(|ui| {
                                ui.colored_label(blue, "Z");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut rot_euler[2]).speed(0.5).suffix("°"),
                                );
                            });
                        });
                        if rot_euler != entity.transform.rotation() {
                            entity.transform.set_rotation_euler(rot_euler);
                        }
                        ui.end_row();

                        // Escala, con el candado de proporción de P6:
                        // activado, cambiar un eje mueve los otros dos
                        // guardando la proporción (escala_proporcional).
                        let texto_candado = if self.escala_bloqueada {
                            "🔒 Escala"
                        } else {
                            "🔓 Escala"
                        };
                        if ui.small_button(texto_candado).clicked() {
                            self.escala_bloqueada = !self.escala_bloqueada;
                        }
                        let escala_antes = entity.transform.scale;
                        ui.columns(3, |cols| {
                            cols[0].horizontal(|ui| {
                                ui.colored_label(red, "X");
                                if ui
                                    .add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut entity.transform.scale[0]).speed(0.02),
                                    )
                                    .changed()
                                    && self.escala_bloqueada
                                {
                                    let n = entity.transform.scale[0];
                                    entity.transform.scale = escala_proporcional(escala_antes, 0, n);
                                }
                            });
                            cols[1].horizontal(|ui| {
                                ui.colored_label(green, "Y");
                                if ui
                                    .add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut entity.transform.scale[1]).speed(0.02),
                                    )
                                    .changed()
                                    && self.escala_bloqueada
                                {
                                    let n = entity.transform.scale[1];
                                    entity.transform.scale = escala_proporcional(escala_antes, 1, n);
                                }
                            });
                            cols[2].horizontal(|ui| {
                                ui.colored_label(blue, "Z");
                                if ui
                                    .add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut entity.transform.scale[2]).speed(0.02),
                                    )
                                    .changed()
                                    && self.escala_bloqueada
                                {
                                    let n = entity.transform.scale[2];
                                    entity.transform.scale = escala_proporcional(escala_antes, 2, n);
                                }
                            });
                        });
                        ui.end_row();
                        }
                    });

                ui.separator();

                                if es_multi {
                    let mut listas: Vec<Vec<String>> = Vec::new();
                    listas.push(entity.components.clone());
                    if let Some(otros) = multi_entities.as_ref() {
                        for e in otros.iter() {
                            listas.push(e.components.clone());
                        }
                    }
                    let no_comunes = componentes_no_comunes(&listas);
                    if !no_comunes.is_empty() {
                        ui.label(
                            RichText::new(format!("Componentes no comunes: {}", no_comunes.join(", ")))
                                .size(11.0)
                                .color(Color32::GRAY),
                        );
                    }
                }
                }
                // ==========================================
                                // 3. COMPONENTE MESH RENDERER & MATERIAL
                // ==========================================
                if es_multi {
                    let mut accion_mesh = AccionCabecera::Nada;
                    let mut remove_mesh = false;
                    let todas_tienen_mesh = entity.mesh.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|v| v.iter().all(|e| e.mesh.is_some()));
                    if todas_tienen_mesh {
                        let mut colores: Vec<[f32; 3]> = Vec::new();
                        let mut modelos: Vec<String> = Vec::new();
                        let mut wireframes: Vec<bool> = Vec::new();
                        let mut materiales: Vec<String> = Vec::new();
                        let mut shaders: Vec<String> = Vec::new();
                        if let Some(m) = entity.mesh.as_ref() {
                            colores.push(m.color);
                            modelos.push(m.model.clone());
                            wireframes.push(m.wireframe);
                            materiales.push(m.material.clone());
                            shaders.push(m.shader.clone());
                        }
                        if let Some(otros) = multi_entities.as_ref() {
                            for e in otros.iter() {
                                if let Some(m) = e.mesh.as_ref() {
                                    colores.push(m.color);
                                    modelos.push(m.model.clone());
                                    wireframes.push(m.wireframe);
                                    materiales.push(m.material.clone());
                                    shaders.push(m.shader.clone());
                                }
                            }
                        }
                        let prim_color = colores[0];
                        let prim_model = modelos[0].clone();
                        let prim_wireframe = wireframes[0];
                        let prim_material = materiales[0].clone();
                        let color_comun = valores_comunes(&colores);
                        let mut color_local = [
                            color_comun[0].unwrap_or(prim_color[0]),
                            color_comun[1].unwrap_or(prim_color[1]),
                            color_comun[2].unwrap_or(prim_color[2]),
                        ];
                        let color_mixto = color_comun.iter().any(|c| c.is_none());
                        let modelo_comun = if modelos.iter().all(|m| m == &modelos[0]) {
                            Some(modelos[0].clone())
                        } else {
                            None
                        };
                        let modelo_mixto = modelo_comun.is_none();
                        let mut modelo_local = modelo_comun.clone().unwrap_or_else(|| prim_model.clone());
                        let wireframe_comun = if wireframes.iter().all(|w| *w == wireframes[0]) {
                            Some(wireframes[0])
                        } else {
                            None
                        };
                        let wireframe_mixto = wireframe_comun.is_none();
                        let mut wireframe_local = wireframe_comun.unwrap_or(prim_wireframe);
                        let material_comun = if materiales.iter().all(|m| m == &materiales[0]) {
                            Some(materiales[0].clone())
                        } else {
                            None
                        };
                        let material_mixto = material_comun.is_none();
                        let mut material_local = material_comun.clone().unwrap_or_else(|| prim_material.clone());
                        let shader_comun = if shaders.iter().all(|s| s == &shaders[0]) {
                            Some(shaders[0].clone())
                        } else {
                            None
                        };
                        let mut cambio_color = false;
                        let mut cambio_modelo = false;
                        let mut cambio_wireframe = false;
                        let mut cambio_material = false;
                        seccion_componente(ui, "mesh", "◈ Mesh Renderer & Material", TipoComponente::MeshRenderer, true, self.portapapeles.as_ref(), &mut accion_mesh, |ui| {
                            egui::Grid::new(format!("mesh_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Color Albedo:");
                                    ui.horizontal(|ui| {
                                        if ui.color_edit_button_rgb(&mut color_local).changed() {
                                            cambio_color = true;
                                        }
                                        if color_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Modelo:");
                                    let selected_label = if modelo_local.is_empty() {
                                        "(Cubo por defecto)".to_string()
                                    } else {
                                        modelo_local.clone()
                                    };
                                    let selected_label = if modelo_mixto {
                                        format!("{} —", selected_label)
                                    } else {
                                        selected_label
                                    };
                                    // El ComboBox va SOLO en la celda (ancho completo): ComboBox::width()
                                    // es un MÍNIMO (combo_box.rs:344-363) y con wrap Extend el texto
                                    // "(Cubo por defecto)" crece hasta 150 px, echando el botón ↻ fuera
                                    // de la hoja. El ↻ baja como acción bajo el Grid (ver abajo).
                                    egui::ComboBox::from_id_salt(format!("model_combo_{}", entity.id))
                                        .selected_text(selected_label)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_value(&mut modelo_local, String::new(), "(Cubo por defecto)").changed() {
                                                cambio_modelo = true;
                                            }
                                            for name in &self.model_names {
                                                if ui.selectable_value(&mut modelo_local, name.clone(), name.as_str()).changed() {
                                                    cambio_modelo = true;
                                                }
                                            }
                                            if !modelo_local.is_empty() && !self.model_names.contains(&modelo_local) {
                                                let missing = modelo_local.clone();
                                                if ui.selectable_value(&mut modelo_local, missing.clone(), format!("{missing} (no está en assets/)")).changed() {
                                                    cambio_modelo = true;
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Material:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if material_mixto { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), egui::TextEdit::singleline(&mut material_local)).changed() {
                                            cambio_material = true;
                                        }
                                        if material_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                });
                            if ui.small_button("↻ Volver a buscar modelos").on_hover_text("Volver a buscar modelos en assets/").clicked() {
                                self.model_names_dirty = true;
                            }
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut wireframe_local, "Modo Wireframe").changed() {
                                    cambio_wireframe = true;
                                }
                                if wireframe_mixto {
                                    ui.label("—");
                                }
                            });
                            if !modelo_local.is_empty() && !self.model_names.contains(&modelo_local) {
                                ui.label(
                                    RichText::new("⚠ Ese modelo no está en assets/: al dibujar se usará el cubo.")
                                        .size(11.0)
                                        .color(Color32::from_rgb(200, 120, 0)),
                                );
                            }
                            if !material_local.is_empty() {
                                let ruta = format!(
                                    "assets/materials/{}.material.json",
                                    material_local
                                );
                                if std::path::Path::new(&ruta).exists() {
                                    ui.label("Activo encontrado en assets/materials/.");
                                } else if ui
                                    .small_button("➕ Crear material con valores por defecto")
                                    .clicked()
                                {
                                    let _ = std::fs::create_dir_all("assets/materials");
                                    let texto = serde_json::to_string_pretty(
                                        &glass_core::MaterialData::default(),
                                    )
                                    .unwrap_or_else(|_| "{}".to_string());
                                    let _ = std::fs::write(&ruta, texto);
                                }
                            }
                            if let Some(ref shader) = shader_comun {
                                ui.horizontal(|ui| { etiqueta_fija(ui, "Shader"); ui.label(shader); });
                            } else {
                                ui.horizontal(|ui| { etiqueta_fija(ui, "Shader"); ui.label("—"); });
                            }
                        });
                        if cambio_color || cambio_modelo || cambio_wireframe || cambio_material {
                            if let Some(m) = entity.mesh.as_mut() {
                                if cambio_color { m.color = color_local; }
                                if cambio_modelo { m.model = modelo_local.clone(); }
                                if cambio_wireframe { m.wireframe = wireframe_local; }
                                if cambio_material { m.material = material_local.clone(); }
                            }
                            if let Some(otros) = multi_entities.as_mut() {
                                for e in otros.iter_mut() {
                                    if let Some(m) = e.mesh.as_mut() {
                                        if cambio_color { m.color = color_local; }
                                        if cambio_modelo { m.model = modelo_local.clone(); }
                                        if cambio_wireframe { m.wireframe = wireframe_local; }
                                        if cambio_material { m.material = material_local.clone(); }
                                    }
                                }
                            }
                        }
                    }
                    if accion_mesh == AccionCabecera::Quitar {
                        remove_mesh = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::MeshRenderer, accion_mesh);
                    }
                    if remove_mesh {
                        entity.mesh = None;
                        entity.components.retain(|c| c != "MeshRenderer" && c != "Material");
                        if let Some(otros) = multi_entities.as_mut() {
                            for e in otros.iter_mut() {
                                e.mesh = None;
                                e.components.retain(|c| c != "MeshRenderer" && c != "Material");
                            }
                        }
                    }
                } else {
                let mut accion_mesh = AccionCabecera::Nada;
                let mut remove_mesh = false;
                if let Some(ref mut mesh) = entity.mesh {
                    seccion_componente(ui, "mesh", "◈ Mesh Renderer & Material", TipoComponente::MeshRenderer, true, self.portapapeles.as_ref(), &mut accion_mesh, |ui| {
                        egui::Grid::new(format!("mesh_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Color Albedo:");
                                crate::color::color_edit_linear_rgb(ui, &mut mesh.color);
                                ui.end_row();
                                etiqueta_fija(ui, "Modelo:");
                                let selected_label = if mesh.model.is_empty() {
                                    "(Cubo por defecto)".to_string()
                                } else {
                                    mesh.model.clone()
                                };
                                // ComboBox SOLO en la celda (ancho completo): ComboBox::width() es un
                                // MÍNIMO y con wrap Extend el texto crece y echaría el botón ↻ fuera
                                // de la hoja; el ↻ baja como acción bajo el Grid (ver abajo).
                                egui::ComboBox::from_id_salt(format!("model_combo_{}", entity.id))
                                    .selected_text(selected_label)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut mesh.model, String::new(), "(Cubo por defecto)");
                                        for name in &self.model_names {
                                            ui.selectable_value(&mut mesh.model, name.clone(), name.as_str());
                                        }
                                        if !mesh.model.is_empty() && !self.model_names.contains(&mesh.model) {
                                            let missing = mesh.model.clone();
                                            ui.selectable_value(&mut mesh.model, missing.clone(), format!("{missing} (no está en assets/)"));
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Material:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut mesh.material),
                                );
                                ui.end_row();
                            });
                        if ui.small_button("↻ Volver a buscar modelos").on_hover_text("Volver a buscar modelos en assets/").clicked() {
                            self.model_names_dirty = true;
                        }
                        if !mesh.model.is_empty() && !self.model_names.contains(&mesh.model) {
                            ui.label(
                                RichText::new("⚠ Ese modelo no está en assets/: al dibujar se usará el cubo.")
                                    .size(11.0)
                                    .color(Color32::from_rgb(200, 120, 0)),
                            );
                        }
                        ui.checkbox(&mut mesh.wireframe, "Modo Wireframe");
                        if !mesh.material.is_empty() {
                            let ruta = format!(
                                "assets/materials/{}.material.json",
                                mesh.material
                            );
                            if std::path::Path::new(&ruta).exists() {
                                ui.label("Activo encontrado en assets/materials/.");
                            } else if ui
                                .small_button("➕ Crear material con valores por defecto")
                                .clicked()
                            {
                                let _ = std::fs::create_dir_all("assets/materials");
                                let texto = serde_json::to_string_pretty(
                                    &glass_core::MaterialData::default(),
                                )
                                .unwrap_or_else(|_| "{}".to_string());
                                let _ = std::fs::write(&ruta, texto);
                            }
                        }
                        ui.horizontal(|ui| { etiqueta_fija(ui, "Shader"); ui.label(&mesh.shader); });
                    });
                }
                if accion_mesh == AccionCabecera::Quitar {
                    remove_mesh = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::MeshRenderer, accion_mesh);
                }
                if remove_mesh {
                    entity.mesh = None;
                    entity.components.retain(|c| c != "MeshRenderer" && c != "Material");
                }
                }

                // ==========================================
                // 3.4. COMPONENTE ANIMATOR (ANIMADOR)
                // ==========================================
                let mut accion_animator = AccionCabecera::Nada;

                let mut remove_animator = false;

                if es_multi {
                    let todas_tienen_animator = entity.animator.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.animator.is_some()));
                    if todas_tienen_animator {
                        let (
                            clip_prim,
                            speed_prim,
                            playing_prim,
                            controller_prim,
                        ) = {
                            let p = entity
                                .animator
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Animator");
                            (
                                p.clip.clone(),
                                p.speed,
                                p.playing,
                                p.controller.clone(),
                            )
                        };
                        let mut clip_comun = true;
                        let mut speed_comun = true;
                        let mut playing_comun = true;
                        let mut controller_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref a) = me.animator {
                                    if a.clip != clip_prim {
                                        clip_comun = false;
                                    }
                                    if a.speed != speed_prim {
                                        speed_comun = false;
                                    }
                                    if a.playing != playing_prim {
                                        playing_comun = false;
                                    }
                                    if a.controller != controller_prim {
                                        controller_comun = false;
                                    }
                                }
                            }
                        }
                        let mut clip_local = clip_prim.clone();
                        let mut speed_local = speed_prim;
                        let mut playing_local = playing_prim;
                        let mut controller_local = controller_prim.clone();
                        let nombre_controlador = if controller_comun {
                            if controller_local.is_empty() {
                                "Ninguno".to_string()
                            } else {
                                controller_local.clone()
                            }
                        } else {
                            "—".to_string()
                        };
                        seccion_componente(ui, "animator", "▶ Animator", TipoComponente::Animator, true, self.portapapeles.as_ref(), &mut accion_animator, |ui| {
                            egui::Grid::new(format!("animator_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Clip:");
                                    if clip_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut clip_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Velocidad:");
                                    if speed_comun {
                                        ui.add(egui::DragValue::new(&mut speed_local).speed(0.05));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Reproduciendo:");
                                    ui.checkbox(&mut playing_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Controlador:");
                                    if controller_comun {
                                        egui::ComboBox::from_id_salt(format!("animator_controller_{}", entity.id))
                                            .selected_text(nombre_controlador)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut controller_local, String::new(), "Ninguno");
                                                for name in &self.animator_names {
                                                    ui.selectable_value(&mut controller_local, name.clone(), name.as_str());
                                                }
                                                if !controller_local.is_empty() && !self.animator_names.contains(&controller_local) {
                                                    let missing = controller_local.clone();
                                                    ui.selectable_value(&mut controller_local, missing.clone(), format!("{missing} (no está en assets/animators/)"));
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            if ui.small_button("↻ Volver a buscar controladores").on_hover_text("Volver a buscar controladores en assets/animators/").clicked() {
                                self.animator_names_dirty = true;
                            }
                            if !controller_local.is_empty() && !self.animator_names.contains(&controller_local) {
                                ui.label(
                                    RichText::new("⚠ Ese controlador no está en assets/animators/: la entidad usará su clip.")
                                        .size(11.0)
                                        .color(Color32::from_rgb(200, 120, 0)),
                                );
                            }
                            ui.label("Sin controlador suena un único clip (vacío = primer clip del modelo). Los parámetros, estados y StateMachineBehaviours se editan en el .animator.json.");
                        });
                        let cambio_clip = clip_comun && clip_local != clip_prim;
                        let cambio_speed = speed_comun && speed_local != speed_prim;
                        let cambio_playing = playing_comun && playing_local != playing_prim;
                        let cambio_controller = controller_comun && controller_local != controller_prim;
                        let aplicar = |a: &mut glass_core::scene::AnimatorData| {
                            if cambio_clip {
                                a.clip = clip_local.clone();
                            }
                            if cambio_speed {
                                a.speed = speed_local;
                            }
                            if cambio_playing {
                                a.playing = playing_local;
                            }
                            if cambio_controller {
                                a.controller = controller_local.clone();
                            }
                        };
                        if let Some(a) = entity.animator.as_mut() {
                            aplicar(a);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(a) = me.animator.as_mut() {
                                    aplicar(a);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut anim) = entity.animator {
                    seccion_componente(ui, "animator", "▶ Animator", TipoComponente::Animator, true, self.portapapeles.as_ref(), &mut accion_animator, |ui| {
                        egui::Grid::new(format!("animator_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Clip:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut anim.clip),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Velocidad:");
                                ui.add(egui::DragValue::new(&mut anim.speed).speed(0.05));
                                ui.end_row();
                                etiqueta_fija(ui, "Reproduciendo:");
                                ui.checkbox(&mut anim.playing, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Controlador:");
                                egui::ComboBox::from_id_salt(format!("animator_controller_{}", entity.id))
                                    .selected_text(if anim.controller.is_empty() { "Ninguno".to_string() } else { anim.controller.clone() })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut anim.controller, String::new(), "Ninguno");
                                        for name in &self.animator_names {
                                            ui.selectable_value(&mut anim.controller, name.clone(), name.as_str());
                                        }
                                        if !anim.controller.is_empty() && !self.animator_names.contains(&anim.controller) {
                                            let missing = anim.controller.clone();
                                            ui.selectable_value(&mut anim.controller, missing.clone(), format!("{missing} (no está en assets/animators/)"));
                                        }
                                    });
                                ui.end_row();
                            });
                        if ui.small_button("↻ Volver a buscar controladores").on_hover_text("Volver a buscar controladores en assets/animators/").clicked() {
                            self.animator_names_dirty = true;
                        }
                        if !anim.controller.is_empty() && !self.animator_names.contains(&anim.controller) {
                            ui.label(
                                RichText::new("⚠ Ese controlador no está en assets/animators/: la entidad usará su clip.")
                                    .size(11.0)
                                    .color(Color32::from_rgb(200, 120, 0)),
                            );
                        }
                        ui.separator();
                        ui.label("Estado en vivo:");
                        egui::Grid::new(format!("animator_vivo_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Estado actual:");
                                // Sin controlador no hay máquina: el estado
                                // es el clip (igual que `Animator.GetCurrentState`
                                // en C#); con controlador, el estado del FSM.
                                let estado_mostrado = if anim.controller.is_empty() {
                                    anim.clip.clone()
                                } else {
                                    anim.current_state.clone()
                                };
                                ui.label(if estado_mostrado.is_empty() { "—".to_string() } else { estado_mostrado });
                                ui.end_row();
                                etiqueta_fija(ui, "Tiempo en estado:");
                                ui.label(if anim.controller.is_empty() { "—".to_string() } else { format!("{:.2} s", anim.state_time) });
                                ui.end_row();
                                etiqueta_fija(ui, "Fundido:");
                                ui.label(if anim.controller.is_empty() {
                                    "—".to_string()
                                } else {
                                    anim.fade_from_state.as_ref().map(|origen| format!("desde {origen} · {:.2}/{:.2} s", anim.fade_elapsed, anim.fade_duration)).unwrap_or_else(|| "—".to_string())
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Parámetros:");
                                let mut params: Vec<(&String, &f32)> = anim.params.iter().collect();
                                params.sort_by(|a, b| a.0.cmp(b.0));
                                let texto_params = if params.is_empty() {
                                    "—".to_string()
                                } else {
                                    params.iter().map(|(n, v)| format!("{n}={v:.2}")).collect::<Vec<_>>().join(", ")
                                };
                                ui.label(texto_params);
                                ui.end_row();
                            });
                        ui.label("Sin controlador suena un único clip (vacío = primer clip del modelo). Los parámetros, estados y StateMachineBehaviours se editan en el .animator.json.");
                    });
                }
                if accion_animator == AccionCabecera::Quitar {
                    remove_animator = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Animator, accion_animator);
                }
                if remove_animator {
                    entity.animator = None;
                    entity.components.retain(|c| c != "Animator");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.animator = None;
                                me.components.retain(|c| c != "Animator");
                            }
                        }
                    }
                }

                // ==========================================
                // 3.4b. COMPONENTE PARTICLEEMITTER (EMISOR DE PARTÍCULAS)
                // ==========================================
                let mut accion_particles = AccionCabecera::Nada;

                let mut remove_particles = false;

                if es_multi {
                    let todas_tienen_particles = entity.particles.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.particles.is_some()));
                    if todas_tienen_particles {
                        let (
                            max_prim,
                            rate_prim,
                            lifetime_prim,
                            start_speed_prim,
                            start_size_prim,
                            gravity_prim,
                            drag_prim,
                            shape_prim,
                            shape_radius_prim,
                            shape_extents_prim,
                            cone_angle_prim,
                            local_space_prim,
                            color_start_prim,
                            color_end_prim,
                            size_end_factor_prim,
                            rotation_speed_prim,
                            stretched_prim,
                            stretch_factor_prim,
                            seed_prim,
                            playing_prim,
                        ) = {
                            let p = entity
                                .particles
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene ParticleEmitter");
                            (
                                p.max_particles,
                                p.rate,
                                p.lifetime,
                                p.start_speed,
                                p.start_size,
                                p.gravity,
                                p.drag,
                                p.shape.clone(),
                                p.shape_radius,
                                p.shape_extents,
                                p.cone_angle,
                                p.local_space,
                                p.color_start,
                                p.color_end,
                                p.size_end_factor,
                                p.rotation_speed,
                                p.stretched,
                                p.stretch_factor,
                                p.seed,
                                p.playing,
                            )
                        };
                        let mut max_comun = true;
                        let mut rate_comun = true;
                        let mut lifetime_comun = true;
                        let mut start_speed_comun = true;
                        let mut start_size_comun = true;
                        let mut gravity_comun = true;
                        let mut drag_comun = true;
                        let mut shape_comun = true;
                        let mut shape_radius_comun = true;
                        let mut shape_extents_comun = true;
                        let mut cone_angle_comun = true;
                        let mut local_space_comun = true;
                        let mut color_start_comun = true;
                        let mut color_end_comun = true;
                        let mut size_end_factor_comun = true;
                        let mut rotation_speed_comun = true;
                        let mut stretched_comun = true;
                        let mut stretch_factor_comun = true;
                        let mut seed_comun = true;
                        let mut playing_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref e) = me.particles {
                                    if e.max_particles != max_prim {
                                        max_comun = false;
                                    }
                                    if e.rate != rate_prim {
                                        rate_comun = false;
                                    }
                                    if e.lifetime != lifetime_prim {
                                        lifetime_comun = false;
                                    }
                                    if e.start_speed != start_speed_prim {
                                        start_speed_comun = false;
                                    }
                                    if e.start_size != start_size_prim {
                                        start_size_comun = false;
                                    }
                                    if e.gravity != gravity_prim {
                                        gravity_comun = false;
                                    }
                                    if e.drag != drag_prim {
                                        drag_comun = false;
                                    }
                                    if e.shape != shape_prim {
                                        shape_comun = false;
                                    }
                                    if e.shape_radius != shape_radius_prim {
                                        shape_radius_comun = false;
                                    }
                                    if e.shape_extents != shape_extents_prim {
                                        shape_extents_comun = false;
                                    }
                                    if e.cone_angle != cone_angle_prim {
                                        cone_angle_comun = false;
                                    }
                                    if e.local_space != local_space_prim {
                                        local_space_comun = false;
                                    }
                                    if e.color_start != color_start_prim {
                                        color_start_comun = false;
                                    }
                                    if e.color_end != color_end_prim {
                                        color_end_comun = false;
                                    }
                                    if e.size_end_factor != size_end_factor_prim {
                                        size_end_factor_comun = false;
                                    }
                                    if e.rotation_speed != rotation_speed_prim {
                                        rotation_speed_comun = false;
                                    }
                                    if e.stretched != stretched_prim {
                                        stretched_comun = false;
                                    }
                                    if e.stretch_factor != stretch_factor_prim {
                                        stretch_factor_comun = false;
                                    }
                                    if e.seed != seed_prim {
                                        seed_comun = false;
                                    }
                                    if e.playing != playing_prim {
                                        playing_comun = false;
                                    }
                                }
                            }
                        }
                        let mut max_local = max_prim;
                        let mut rate_local = rate_prim;
                        let mut lifetime_local = lifetime_prim;
                        let mut start_speed_local = start_speed_prim;
                        let mut start_size_local = start_size_prim;
                        let mut gravity_local = gravity_prim;
                        let mut drag_local = drag_prim;
                        let mut shape_local = shape_prim.clone();
                        let mut shape_radius_local = shape_radius_prim;
                        let mut shape_extents_local = shape_extents_prim;
                        let mut cone_angle_local = cone_angle_prim;
                        let mut local_space_local = local_space_prim;
                        let mut color_start_local = color_start_prim;
                        let mut color_end_local = color_end_prim;
                        let mut size_end_factor_local = size_end_factor_prim;
                        let mut rotation_speed_local = rotation_speed_prim;
                        let mut stretched_local = stretched_prim;
                        let mut stretch_factor_local = stretch_factor_prim;
                        let mut seed_local = seed_prim;
                        let mut playing_local = playing_prim;
                        let nombre_forma = if shape_comun {
                            match shape_local.as_str() {
                                "point" => "Punto".to_string(),
                                "sphere" => "Esfera".to_string(),
                                "box" => "Caja".to_string(),
                                "cone" => "Cono".to_string(),
                                otro => otro.to_string(),
                            }
                        } else {
                            "—".to_string()
                        };
                        seccion_componente(ui, "particles", "● ParticleEmitter", TipoComponente::ParticleEmitter, true, self.portapapeles.as_ref(), &mut accion_particles, |ui| {
                            egui::Grid::new(format!("particles_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Máx. partículas:");
                                    if max_comun {
                                        ui.add(egui::DragValue::new(&mut max_local).speed(10));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Emisión (part/s):");
                                    if rate_comun {
                                        ui.add(egui::DragValue::new(&mut rate_local).speed(10));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Vida (s):");
                                    if lifetime_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut lifetime_local[0]).speed(0.05).prefix("Mín. "));
                                            ui.add(egui::DragValue::new(&mut lifetime_local[1]).speed(0.05).prefix("Máx. "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Velocidad inicial:");
                                    if start_speed_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut start_speed_local[0]).speed(0.05).prefix("Mín. "));
                                            ui.add(egui::DragValue::new(&mut start_speed_local[1]).speed(0.05).prefix("Máx. "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño inicial:");
                                    if start_size_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut start_size_local[0]).speed(0.05).prefix("Mín. "));
                                            ui.add(egui::DragValue::new(&mut start_size_local[1]).speed(0.05).prefix("Máx. "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Gravedad:");
                                    if gravity_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut gravity_local[0]).speed(0.05).prefix("X "));
                                            ui.add(egui::DragValue::new(&mut gravity_local[1]).speed(0.05).prefix("Y "));
                                            ui.add(egui::DragValue::new(&mut gravity_local[2]).speed(0.05).prefix("Z "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Resistencia:");
                                    if drag_comun {
                                        ui.add(egui::DragValue::new(&mut drag_local).speed(0.05));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Forma:");
                                    if shape_comun {
                                        egui::ComboBox::from_id_salt(format!("particles_shape_{}", entity.id))
                                            .selected_text(nombre_forma)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut shape_local, "point".to_string(), "Punto");
                                                ui.selectable_value(&mut shape_local, "sphere".to_string(), "Esfera");
                                                ui.selectable_value(&mut shape_local, "box".to_string(), "Caja");
                                                ui.selectable_value(&mut shape_local, "cone".to_string(), "Cono");
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Radio de forma:");
                                    if shape_radius_comun {
                                        ui.add(egui::DragValue::new(&mut shape_radius_local).speed(0.05));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Semiejes de caja:");
                                    if shape_extents_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut shape_extents_local[0]).speed(0.05).prefix("X "));
                                            ui.add(egui::DragValue::new(&mut shape_extents_local[1]).speed(0.05).prefix("Y "));
                                            ui.add(egui::DragValue::new(&mut shape_extents_local[2]).speed(0.05).prefix("Z "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Ángulo del cono (°):");
                                    if cone_angle_comun {
                                        ui.add(egui::DragValue::new(&mut cone_angle_local).speed(0.5));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Espacio local:");
                                    ui.checkbox(&mut local_space_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Color inicial:");
                                    if color_start_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut color_start_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Color final:");
                                    if color_end_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut color_end_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Factor tamaño final:");
                                    if size_end_factor_comun {
                                        ui.add(egui::DragValue::new(&mut size_end_factor_local).speed(0.05));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Vel. rotación:");
                                    if rotation_speed_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut rotation_speed_local[0]).speed(0.05).prefix("Mín. "));
                                            ui.add(egui::DragValue::new(&mut rotation_speed_local[1]).speed(0.05).prefix("Máx. "));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Estirado:");
                                    ui.checkbox(&mut stretched_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Factor de estirado:");
                                    if stretch_factor_comun {
                                        ui.add(egui::DragValue::new(&mut stretch_factor_local).speed(0.01));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Semilla:");
                                    if seed_comun {
                                        ui.add(egui::DragValue::new(&mut seed_local).speed(1));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Reproduciendo:");
                                    ui.checkbox(&mut playing_local, "");
                                    ui.end_row();
                                });
                            ui.label("Si el dato cambia en vivo, el pool se reinicia con la configuración nueva.");
                        });
                        let aplicar = |e: &mut glass_core::scene::ParticleEmitterData| {
                            if max_comun {
                                e.max_particles = max_local;
                            }
                            if rate_comun {
                                e.rate = rate_local;
                            }
                            if lifetime_comun {
                                e.lifetime = lifetime_local;
                            }
                            if start_speed_comun {
                                e.start_speed = start_speed_local;
                            }
                            if start_size_comun {
                                e.start_size = start_size_local;
                            }
                            if gravity_comun {
                                e.gravity = gravity_local;
                            }
                            if drag_comun {
                                e.drag = drag_local;
                            }
                            if shape_comun {
                                e.shape = shape_local.clone();
                            }
                            if shape_radius_comun {
                                e.shape_radius = shape_radius_local;
                            }
                            if shape_extents_comun {
                                e.shape_extents = shape_extents_local;
                            }
                            if cone_angle_comun {
                                e.cone_angle = cone_angle_local;
                            }
                            if local_space_comun {
                                e.local_space = local_space_local;
                            }
                            if color_start_comun {
                                e.color_start = color_start_local;
                            }
                            if color_end_comun {
                                e.color_end = color_end_local;
                            }
                            if size_end_factor_comun {
                                e.size_end_factor = size_end_factor_local;
                            }
                            if rotation_speed_comun {
                                e.rotation_speed = rotation_speed_local;
                            }
                            if stretched_comun {
                                e.stretched = stretched_local;
                            }
                            if stretch_factor_comun {
                                e.stretch_factor = stretch_factor_local;
                            }
                            if seed_comun {
                                e.seed = seed_local;
                            }
                            if playing_comun {
                                e.playing = playing_local;
                            }
                        };
                        if let Some(e) = entity.particles.as_mut() {
                            aplicar(e);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(e) = me.particles.as_mut() {
                                    aplicar(e);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut em) = entity.particles {
                    seccion_componente(ui, "particles", "● ParticleEmitter", TipoComponente::ParticleEmitter, true, self.portapapeles.as_ref(), &mut accion_particles, |ui| {
                        egui::Grid::new(format!("particles_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Máx. partículas:");
                                ui.add(egui::DragValue::new(&mut em.max_particles).speed(10));
                                ui.end_row();
                                etiqueta_fija(ui, "Emisión (part/s):");
                                ui.add(egui::DragValue::new(&mut em.rate).speed(10));
                                ui.end_row();
                                etiqueta_fija(ui, "Vida (s):");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.lifetime[0]).speed(0.05).prefix("Mín. "));
                                    ui.add(egui::DragValue::new(&mut em.lifetime[1]).speed(0.05).prefix("Máx. "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Velocidad inicial:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.start_speed[0]).speed(0.05).prefix("Mín. "));
                                    ui.add(egui::DragValue::new(&mut em.start_speed[1]).speed(0.05).prefix("Máx. "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño inicial:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.start_size[0]).speed(0.05).prefix("Mín. "));
                                    ui.add(egui::DragValue::new(&mut em.start_size[1]).speed(0.05).prefix("Máx. "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Gravedad:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.gravity[0]).speed(0.05).prefix("X "));
                                    ui.add(egui::DragValue::new(&mut em.gravity[1]).speed(0.05).prefix("Y "));
                                    ui.add(egui::DragValue::new(&mut em.gravity[2]).speed(0.05).prefix("Z "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Resistencia:");
                                ui.add(egui::DragValue::new(&mut em.drag).speed(0.05));
                                ui.end_row();
                                etiqueta_fija(ui, "Forma:");
                                egui::ComboBox::from_id_salt(format!("particles_shape_{}", entity.id))
                                    .selected_text(match em.shape.as_str() {
                                        "point" => "Punto".to_string(),
                                        "sphere" => "Esfera".to_string(),
                                        "box" => "Caja".to_string(),
                                        "cone" => "Cono".to_string(),
                                        otro => otro.to_string(),
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut em.shape, "point".to_string(), "Punto");
                                        ui.selectable_value(&mut em.shape, "sphere".to_string(), "Esfera");
                                        ui.selectable_value(&mut em.shape, "box".to_string(), "Caja");
                                        ui.selectable_value(&mut em.shape, "cone".to_string(), "Cono");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Radio de forma:");
                                ui.add(egui::DragValue::new(&mut em.shape_radius).speed(0.05));
                                ui.end_row();
                                etiqueta_fija(ui, "Semiejes de caja:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.shape_extents[0]).speed(0.05).prefix("X "));
                                    ui.add(egui::DragValue::new(&mut em.shape_extents[1]).speed(0.05).prefix("Y "));
                                    ui.add(egui::DragValue::new(&mut em.shape_extents[2]).speed(0.05).prefix("Z "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Ángulo del cono (°):");
                                ui.add(egui::DragValue::new(&mut em.cone_angle).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "Espacio local:");
                                ui.checkbox(&mut em.local_space, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Color inicial:");
                                ui.color_edit_button_rgba_unmultiplied(&mut em.color_start);
                                ui.end_row();
                                etiqueta_fija(ui, "Color final:");
                                ui.color_edit_button_rgba_unmultiplied(&mut em.color_end);
                                ui.end_row();
                                etiqueta_fija(ui, "Factor tamaño final:");
                                ui.add(egui::DragValue::new(&mut em.size_end_factor).speed(0.05));
                                ui.end_row();
                                etiqueta_fija(ui, "Vel. rotación:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut em.rotation_speed[0]).speed(0.05).prefix("Mín. "));
                                    ui.add(egui::DragValue::new(&mut em.rotation_speed[1]).speed(0.05).prefix("Máx. "));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Estirado:");
                                ui.checkbox(&mut em.stretched, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Factor de estirado:");
                                ui.add(egui::DragValue::new(&mut em.stretch_factor).speed(0.01));
                                ui.end_row();
                                etiqueta_fija(ui, "Semilla:");
                                ui.add(egui::DragValue::new(&mut em.seed).speed(1));
                                ui.end_row();
                                etiqueta_fija(ui, "Reproduciendo:");
                                ui.checkbox(&mut em.playing, "");
                                ui.end_row();
                            });
                        ui.label("Si el dato cambia en vivo, el pool se reinicia con la configuración nueva.");
                    });
                }
                if accion_particles == AccionCabecera::Quitar {
                    remove_particles = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::ParticleEmitter, accion_particles);
                }
                if remove_particles {
                    entity.particles = None;
                    entity.components.retain(|c| c != "ParticleEmitter");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.particles = None;
                                me.components.retain(|c| c != "ParticleEmitter");
                            }
                        }
                    }
                }


                // ==========================================
                                // 3.5. COMPONENTE CÁMARA (CAMERA ESTILO UNITY)
                // ==========================================
                if es_multi {
                    let mut accion_camera = AccionCabecera::Nada;
                    let mut remove_camera = false;
                    let todas_tienen_camera = entity.camera.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|v| v.iter().all(|e| e.camera.is_some()));
                    if todas_tienen_camera {
                        let mut fovs: Vec<f32> = Vec::new();
                        let mut nears: Vec<f32> = Vec::new();
                        let mut fars: Vec<f32> = Vec::new();
                        let mut is_mains: Vec<bool> = Vec::new();
                        if let Some(c) = entity.camera.as_ref() {
                            fovs.push(c.fov);
                            nears.push(c.near_clip);
                            fars.push(c.far_clip);
                            is_mains.push(c.is_main);
                        }
                        if let Some(otros) = multi_entities.as_ref() {
                            for e in otros.iter() {
                                if let Some(c) = e.camera.as_ref() {
                                    fovs.push(c.fov);
                                    nears.push(c.near_clip);
                                    fars.push(c.far_clip);
                                    is_mains.push(c.is_main);
                                }
                            }
                        }
                        let prim_fov = fovs[0];
                        let prim_near = nears[0];
                        let prim_far = fars[0];
                        let prim_is_main = is_mains[0];
                        let fov_comun = if fovs.iter().all(|v| *v == fovs[0]) { Some(fovs[0]) } else { None };
                        let fov_mixto = fov_comun.is_none();
                        let mut fov_local = fov_comun.unwrap_or(prim_fov);
                        let near_comun = if nears.iter().all(|v| *v == nears[0]) { Some(nears[0]) } else { None };
                        let near_mixto = near_comun.is_none();
                        let mut near_local = near_comun.unwrap_or(prim_near);
                        let far_comun = if fars.iter().all(|v| *v == fars[0]) { Some(fars[0]) } else { None };
                        let far_mixto = far_comun.is_none();
                        let mut far_local = far_comun.unwrap_or(prim_far);
                        let is_main_comun = if is_mains.iter().all(|v| *v == is_mains[0]) { Some(is_mains[0]) } else { None };
                        let is_main_mixto = is_main_comun.is_none();
                        let mut is_main_local = is_main_comun.unwrap_or(prim_is_main);
                        let mut cambio_fov = false;
                        let mut cambio_near = false;
                        let mut cambio_far = false;
                        let mut cambio_is_main = false;
                        seccion_componente(ui, "camera", "◎ Camera", TipoComponente::Camera, true, self.portapapeles.as_ref(), &mut accion_camera, |ui| {
                            egui::Grid::new(format!("camera_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Field of View:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if fov_mixto { 16.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), Slider::new(&mut fov_local, 10.0..=120.0).suffix("°")).changed() {
                                            cambio_fov = true;
                                        }
                                        if fov_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Near:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if near_mixto { 16.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut near_local).speed(0.01).range(0.01..=10.0)).changed() {
                                            cambio_near = true;
                                        }
                                        if near_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Far:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if far_mixto { 16.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut far_local).speed(1.0).range(1.0..=10000.0)).changed() {
                                            cambio_far = true;
                                        }
                                        if far_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                });
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut is_main_local, "Cámara Principal (Main Camera)").changed() {
                                    cambio_is_main = true;
                                }
                                if is_main_mixto {
                                    ui.label("—");
                                }
                            });
                        });
                        if cambio_fov || cambio_near || cambio_far || cambio_is_main {
                            if let Some(c) = entity.camera.as_mut() {
                                if cambio_fov { c.fov = fov_local; }
                                if cambio_near { c.near_clip = near_local; }
                                if cambio_far { c.far_clip = far_local; }
                                if cambio_is_main { c.is_main = is_main_local; }
                            }
                            if let Some(otros) = multi_entities.as_mut() {
                                for e in otros.iter_mut() {
                                    if let Some(c) = e.camera.as_mut() {
                                        if cambio_fov { c.fov = fov_local; }
                                        if cambio_near { c.near_clip = near_local; }
                                        if cambio_far { c.far_clip = far_local; }
                                        if cambio_is_main { c.is_main = is_main_local; }
                                    }
                                }
                            }
                        }
                    }
                    if accion_camera == AccionCabecera::Quitar {
                        remove_camera = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::Camera, accion_camera);
                    }
                    if remove_camera {
                        entity.camera = None;
                        entity.components.retain(|c| c != "Camera");
                        if let Some(otros) = multi_entities.as_mut() {
                            for e in otros.iter_mut() {
                                e.camera = None;
                                e.components.retain(|c| c != "Camera");
                            }
                        }
                    }
                } else {
                let mut accion_camera = AccionCabecera::Nada;
                let mut remove_camera = false;
                if let Some(ref mut cam) = entity.camera {
                    seccion_componente(ui, "camera", "◎ Camera", TipoComponente::Camera, true, self.portapapeles.as_ref(), &mut accion_camera, |ui| {
                        egui::Grid::new(format!("camera_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Field of View:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    Slider::new(&mut cam.fov, 10.0..=120.0).suffix("°"),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Near:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut cam.near_clip).speed(0.01).range(0.01..=10.0),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Far:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut cam.far_clip).speed(1.0).range(1.0..=10000.0),
                                );
                                ui.end_row();
                            });
                        ui.checkbox(&mut cam.is_main, "Cámara Principal (Main Camera)");
                    });
                }
                if accion_camera == AccionCabecera::Quitar {
                    remove_camera = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Camera, accion_camera);
                }
                if remove_camera {
                    entity.camera = None;
                    entity.components.retain(|c| c != "Camera");
                }
                }

                // ==========================================
                                // 3.6. COMPONENTE LUZ (LIGHT ESTILO UNITY)
                // ==========================================
                if es_multi {
                    let mut accion_light = AccionCabecera::Nada;
                    let mut remove_light = false;
                    let todas_tienen_light = entity.light.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|v| v.iter().all(|e| e.light.is_some()));
                    if todas_tienen_light {
                        let mut tipos: Vec<String> = Vec::new();
                        let mut colores: Vec<[f32; 3]> = Vec::new();
                        let mut intensidades: Vec<f32> = Vec::new();
                        let mut rangos: Vec<f32> = Vec::new();
                        let mut sombras: Vec<bool> = Vec::new();
                        let mut spot_outers: Vec<f32> = Vec::new();
                        let mut spot_inners: Vec<f32> = Vec::new();
                        let mut area_widths: Vec<f32> = Vec::new();
                        let mut area_heights: Vec<f32> = Vec::new();
                        if let Some(l) = entity.light.as_ref() {
                            tipos.push(l.light_type.clone());
                            colores.push(l.color);
                            intensidades.push(l.intensity);
                            rangos.push(l.range);
                            sombras.push(l.cast_shadow);
                            spot_outers.push(l.spot_outer_deg);
                            spot_inners.push(l.spot_inner_deg);
                            area_widths.push(l.area_width);
                            area_heights.push(l.area_height);
                        }
                        if let Some(otros) = multi_entities.as_ref() {
                            for e in otros.iter() {
                                if let Some(l) = e.light.as_ref() {
                                    tipos.push(l.light_type.clone());
                                    colores.push(l.color);
                                    intensidades.push(l.intensity);
                                    rangos.push(l.range);
                                    sombras.push(l.cast_shadow);
                                    spot_outers.push(l.spot_outer_deg);
                                    spot_inners.push(l.spot_inner_deg);
                                    area_widths.push(l.area_width);
                                    area_heights.push(l.area_height);
                                }
                            }
                        }
                        let prim_tipo = tipos[0].clone();
                        let prim_color = colores[0];
                        let prim_intensidad = intensidades[0];
                        let prim_rango = rangos[0];
                        let prim_sombra = sombras[0];
                        let prim_spot_outer = spot_outers[0];
                        let prim_spot_inner = spot_inners[0];
                        let prim_area_width = area_widths[0];
                        let prim_area_height = area_heights[0];
                        let tipo_comun = if tipos.iter().all(|t| t == &tipos[0]) {
                            Some(tipos[0].clone())
                        } else {
                            None
                        };
                        let tipo_mixto = tipo_comun.is_none();
                        let mut tipo_local = tipo_comun.clone().unwrap_or_else(|| prim_tipo.clone());
                        let tipo_para_cond = tipo_comun.as_deref().unwrap_or(&prim_tipo);
                        let color_comun = valores_comunes(&colores);
                        let mut color_local = [
                            color_comun[0].unwrap_or(prim_color[0]),
                            color_comun[1].unwrap_or(prim_color[1]),
                            color_comun[2].unwrap_or(prim_color[2]),
                        ];
                        let color_mixto = color_comun.iter().any(|c| c.is_none());
                        let intensidad_comun = if intensidades.iter().all(|v| *v == intensidades[0]) {
                            Some(intensidades[0])
                        } else {
                            None
                        };
                        let intensidad_mixto = intensidad_comun.is_none();
                        let mut intensidad_local = intensidad_comun.unwrap_or(prim_intensidad);
                        let rango_comun = if rangos.iter().all(|v| *v == rangos[0]) {
                            Some(rangos[0])
                        } else {
                            None
                        };
                        let rango_mixto = rango_comun.is_none();
                        let mut rango_local = rango_comun.unwrap_or(prim_rango);
                        let sombra_comun = if sombras.iter().all(|v| *v == sombras[0]) {
                            Some(sombras[0])
                        } else {
                            None
                        };
                        let sombra_mixto = sombra_comun.is_none();
                        let mut sombra_local = sombra_comun.unwrap_or(prim_sombra);
                        let spot_outer_comun = if spot_outers.iter().all(|v| *v == spot_outers[0]) {
                            Some(spot_outers[0])
                        } else {
                            None
                        };
                        let spot_outer_mixto = spot_outer_comun.is_none();
                        let mut spot_outer_local = spot_outer_comun.unwrap_or(prim_spot_outer);
                        let spot_inner_comun = if spot_inners.iter().all(|v| *v == spot_inners[0]) {
                            Some(spot_inners[0])
                        } else {
                            None
                        };
                        let spot_inner_mixto = spot_inner_comun.is_none();
                        let mut spot_inner_local = spot_inner_comun.unwrap_or(prim_spot_inner);
                        let area_width_comun = if area_widths.iter().all(|v| *v == area_widths[0]) {
                            Some(area_widths[0])
                        } else {
                            None
                        };
                        let area_width_mixto = area_width_comun.is_none();
                        let mut area_width_local = area_width_comun.unwrap_or(prim_area_width);
                        let area_height_comun = if area_heights.iter().all(|v| *v == area_heights[0]) {
                            Some(area_heights[0])
                        } else {
                            None
                        };
                        let area_height_mixto = area_height_comun.is_none();
                        let mut area_height_local = area_height_comun.unwrap_or(prim_area_height);
                        let mut cambio_tipo = false;
                        let mut cambio_color = false;
                        let mut cambio_intensidad = false;
                        let mut cambio_rango = false;
                        let mut cambio_sombra = false;
                        let mut cambio_spot_outer = false;
                        let mut cambio_spot_inner = false;
                        let mut cambio_area_width = false;
                        let mut cambio_area_height = false;
                        seccion_componente(ui, "light", "☼ Light", TipoComponente::Light, true, self.portapapeles.as_ref(), &mut accion_light, |ui| {
                            egui::Grid::new(format!("light_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Tipo de Luz:");
                                    let selected_label = if tipo_mixto {
                                        format!("{} —", tipo_local)
                                    } else {
                                        tipo_local.clone()
                                    };
                                    egui::ComboBox::from_id_salt(format!("light_type_{}", entity.id))
                                        .selected_text(selected_label)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_value(&mut tipo_local, "Directional".into(), "☼ Directional (Sol / Luz infinita)").changed() {
                                                cambio_tipo = true;
                                            }
                                            if ui.selectable_value(&mut tipo_local, "Point".into(), "✦ Point (Luz omnidireccional)").changed() {
                                                cambio_tipo = true;
                                            }
                                            if ui.selectable_value(&mut tipo_local, "Spot".into(), "⎚ Spot (Foco cónico)").changed() {
                                                cambio_tipo = true;
                                            }
                                            if ui.selectable_value(&mut tipo_local, "Area".into(), "▭ Area (Rectangular)").changed() {
                                                cambio_tipo = true;
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Color:");
                                    ui.horizontal(|ui| {
                                        if ui.color_edit_button_rgb(&mut color_local).changed() {
                                            cambio_color = true;
                                        }
                                        if color_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Intensidad:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if intensidad_mixto { 16.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut intensidad_local).speed(0.05).range(0.0..=10.0)).changed() {
                                            cambio_intensidad = true;
                                        }
                                        if intensidad_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    if tipo_para_cond != "Directional" {
                                        etiqueta_fija(ui, "Rango:");
                                        ui.horizontal(|ui| {
                                            let ancho = ui.available_width() - if rango_mixto { 16.0 } else { 0.0 };
                                            if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut rango_local).speed(0.2).range(0.1..=100.0).suffix(" m")).changed() {
                                                cambio_rango = true;
                                            }
                                            if rango_mixto {
                                                ui.label("—");
                                            }
                                        });
                                        ui.end_row();
                                    }
                                    // «Proyecta sombra» también para la direccional: su flag manda
                                    // sobre el pase de sombras del sol, como en Unity.
                                    etiqueta_fija(ui, "Proyecta sombra:");
                                    ui.horizontal(|ui| {
                                        if ui.checkbox(&mut sombra_local, "").changed() {
                                            cambio_sombra = true;
                                        }
                                        if sombra_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                    if tipo_para_cond == "Spot" {
                                        etiqueta_fija(ui, "Ángulo exterior:");
                                        ui.horizontal(|ui| {
                                            let ancho = ui.available_width() - if spot_outer_mixto { 16.0 } else { 0.0 };
                                            let respuesta = ui.add_sized(
                                                egui::vec2(ancho, ui.spacing().interact_size.y),
                                                DragValue::new(&mut spot_outer_local)
                                                    .speed(0.5)
                                                    .range(1.0..=179.0)
                                                    .suffix("°"),
                                            );
                                            if respuesta.changed() {
                                                cambio_spot_outer = true;
                                                if spot_inner_local > spot_outer_local {
                                                    spot_inner_local = spot_outer_local;
                                                    cambio_spot_inner = true;
                                                }
                                            }
                                            if spot_outer_mixto {
                                                ui.label("—");
                                            }
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Ángulo interior:");
                                        ui.horizontal(|ui| {
                                            let ancho = ui.available_width() - if spot_inner_mixto { 16.0 } else { 0.0 };
                                            let respuesta = ui.add_sized(
                                                egui::vec2(ancho, ui.spacing().interact_size.y),
                                                DragValue::new(&mut spot_inner_local)
                                                    .speed(0.5)
                                                    .range(0.0..=179.0)
                                                    .suffix("°"),
                                            );
                                            if respuesta.changed() {
                                                cambio_spot_inner = true;
                                                if spot_inner_local > spot_outer_local {
                                                    spot_inner_local = spot_outer_local;
                                                }
                                            }
                                            if spot_inner_mixto {
                                                ui.label("—");
                                            }
                                        });
                                        ui.end_row();
                                    }
                                    if tipo_para_cond == "Area" {
                                        etiqueta_fija(ui, "Ancho:");
                                        ui.horizontal(|ui| {
                                            let ancho = ui.available_width() - if area_width_mixto { 16.0 } else { 0.0 };
                                            if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut area_width_local).speed(0.1).range(0.1..=50.0).suffix(" m")).changed() {
                                                cambio_area_width = true;
                                            }
                                            if area_width_mixto {
                                                ui.label("—");
                                            }
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Alto:");
                                        ui.horizontal(|ui| {
                                            let ancho = ui.available_width() - if area_height_mixto { 16.0 } else { 0.0 };
                                            if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut area_height_local).speed(0.1).range(0.1..=50.0).suffix(" m")).changed() {
                                                cambio_area_height = true;
                                            }
                                            if area_height_mixto {
                                                ui.label("—");
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        });
                        if cambio_tipo || cambio_color || cambio_intensidad || cambio_rango || cambio_sombra || cambio_spot_outer || cambio_spot_inner || cambio_area_width || cambio_area_height {
                            if let Some(l) = entity.light.as_mut() {
                                if cambio_tipo { l.light_type = tipo_local.clone(); }
                                if cambio_color { l.color = color_local; }
                                if cambio_intensidad { l.intensity = intensidad_local; }
                                if cambio_rango { l.range = rango_local; }
                                if cambio_sombra { l.cast_shadow = sombra_local; }
                                if cambio_spot_outer { l.spot_outer_deg = spot_outer_local; }
                                if cambio_spot_inner { l.spot_inner_deg = spot_inner_local; }
                                if cambio_area_width { l.area_width = area_width_local; }
                                if cambio_area_height { l.area_height = area_height_local; }
                            }
                            if let Some(otros) = multi_entities.as_mut() {
                                for e in otros.iter_mut() {
                                    if let Some(l) = e.light.as_mut() {
                                        if cambio_tipo { l.light_type = tipo_local.clone(); }
                                        if cambio_color { l.color = color_local; }
                                        if cambio_intensidad { l.intensity = intensidad_local; }
                                        if cambio_rango { l.range = rango_local; }
                                        if cambio_sombra { l.cast_shadow = sombra_local; }
                                        if cambio_spot_outer { l.spot_outer_deg = spot_outer_local; }
                                        if cambio_spot_inner { l.spot_inner_deg = spot_inner_local; }
                                        if cambio_area_width { l.area_width = area_width_local; }
                                        if cambio_area_height { l.area_height = area_height_local; }
                                    }
                                }
                            }
                        }
                    }
                    if accion_light == AccionCabecera::Quitar {
                        remove_light = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::Light, accion_light);
                    }
                    if remove_light {
                        entity.light = None;
                        entity.components.retain(|c| c != "Light");
                        if let Some(otros) = multi_entities.as_mut() {
                            for e in otros.iter_mut() {
                                e.light = None;
                                e.components.retain(|c| c != "Light");
                            }
                        }
                    }
                } else {
                let mut accion_light = AccionCabecera::Nada;
                let mut remove_light = false;
                if let Some(ref mut light) = entity.light {
seccion_componente(ui, "light", "☼ Light", TipoComponente::Light, true, self.portapapeles.as_ref(), &mut accion_light, |ui| {
                        egui::Grid::new(format!("light_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Tipo de Luz:");
                                egui::ComboBox::from_id_salt(format!("light_type_{}", entity.id))
                                    .selected_text(&light.light_type)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut light.light_type, "Directional".into(), "☼ Directional (Sol / Luz infinita)");
                                        ui.selectable_value(&mut light.light_type, "Point".into(), "✦ Point (Luz omnidireccional)");
                                        ui.selectable_value(&mut light.light_type, "Spot".into(), "⎚ Spot (Foco cónico)");
                                        ui.selectable_value(&mut light.light_type, "Area".into(), "▭ Area (Rectangular)");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Color:");
                                crate::color::color_edit_linear_rgb(ui, &mut light.color);
                                ui.end_row();
                                etiqueta_fija(ui, "Intensidad:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut light.intensity).speed(0.05).range(0.0..=10.0),
                                );
                                ui.end_row();
                                if light.light_type != "Directional" {
                                    etiqueta_fija(ui, "Rango:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut light.range).speed(0.2).range(0.1..=100.0).suffix(" m"),
                                    );
                                    ui.end_row();
                                }
                                // «Proyecta sombra» también para la direccional: su flag manda
                                // sobre el pase de sombras del sol, como en Unity.
                                etiqueta_fija(ui, "Proyecta sombra:");
                                ui.checkbox(&mut light.cast_shadow, "");
                                ui.end_row();
                                if light.light_type == "Spot" {
                                    etiqueta_fija(ui, "Ángulo exterior:");
                                    let respuesta = ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut light.spot_outer_deg)
                                            .speed(0.5)
                                            .range(1.0..=179.0)
                                            .suffix("°"),
                                    );
                                    if respuesta.changed() && light.spot_inner_deg > light.spot_outer_deg {
                                        light.spot_inner_deg = light.spot_outer_deg;
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Ángulo interior:");
                                    let respuesta = ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut light.spot_inner_deg)
                                            .speed(0.5)
                                            .range(0.0..=179.0)
                                            .suffix("°"),
                                    );
                                    if respuesta.changed() && light.spot_inner_deg > light.spot_outer_deg {
                                        light.spot_inner_deg = light.spot_outer_deg;
                                    }
                                    ui.end_row();
                                }
                                if light.light_type == "Area" {
                                    etiqueta_fija(ui, "Ancho:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut light.area_width).speed(0.1).range(0.1..=50.0).suffix(" m"),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Alto:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut light.area_height).speed(0.1).range(0.1..=50.0).suffix(" m"),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
                }
                if accion_light == AccionCabecera::Quitar {
                    remove_light = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Light, accion_light);
                }
                if remove_light {
                    entity.light = None;
                    entity.components.retain(|c| c != "Light");
                }
                }

                // ==========================================
                // 3.7. COMPONENTE AMBIENTE DE ESCENA (G1)
                // ==========================================
                let mut accion_ambient = AccionCabecera::Nada;
                let mut remove_ambient = false;
                if let Some(ref mut amb) = entity.ambient {
                    seccion_componente(ui, "ambient", "◍ Ambiente", TipoComponente::Ambiente, true, self.portapapeles.as_ref(), &mut accion_ambient, |ui| {
                        egui::Grid::new(format!("ambient_grid_{}", entity.id))
                            .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Cielo:");
                                crate::color::color_edit_linear_rgb(ui, &mut amb.sky);
                                ui.end_row();
                                etiqueta_fija(ui, "Ecuador:");
                                crate::color::color_edit_linear_rgb(ui, &mut amb.equator);
                                ui.end_row();
                                etiqueta_fija(ui, "Suelo:");
                                crate::color::color_edit_linear_rgb(ui, &mut amb.ground);
                                ui.end_row();
                                etiqueta_fija(ui, "Intensidad:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut amb.intensity).speed(0.01).range(0.0..=8.0));
                                ui.end_row();
                            });
                        ui.label(RichText::new("Sin efecto donde haya IBL activo.").weak());
                    });
                }
                if accion_ambient == AccionCabecera::Quitar {
                    remove_ambient = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Ambiente, accion_ambient);
                }
                if remove_ambient {
                    entity.ambient = None;
                    entity.components.retain(|c| c != "Ambiente");
                }

                let mut accion_post = AccionCabecera::Nada;
                let mut remove_post = false;
                if let Some(ref mut post) = entity.post {
                    seccion_componente(ui, "post", "◐ Post", TipoComponente::Post, true, self.portapapeles.as_ref(), &mut accion_post, |ui| {
                        egui::Grid::new(format!("post_grid_{}", entity.id))
                            .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Exposición:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut post.exposure).speed(0.01).range(0.0..=8.0));
                                ui.end_row();
                                etiqueta_fija(ui, "Bloom:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut post.intensity).speed(0.01).range(0.0..=4.0));
                                ui.end_row();
                                etiqueta_fija(ui, "Viñeta:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut post.vignette).speed(0.01).range(0.0..=1.0));
                                ui.end_row();
                            });
                        ui.label(RichText::new("Sin portador, la escena usa los valores heredados (exposición 1,5).").weak());
                    });
                }
                if accion_post == AccionCabecera::Quitar {
                    remove_post = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Post, accion_post);
                }
                if remove_post {
                    entity.post = None;
                    entity.components.retain(|c| c != "Post");
                }


                // ==========================================
                // 4. COMPONENTES RIGIDBODY Y COLLIDER (RAPIER3D)
                // Separados como en Unity: un Collider sin Rigidbody es estático.
                // ==========================================
                let mut accion_rb = AccionCabecera::Nada;
                let mut remove_rigidbody = false;
                let mut remove_collider = false;
                // Datos de la entidad que la sección Collider necesita sin
                // volver a prestar `entity` (dentro va prestada mutable
                // vía `phys`): nombre del modelo, si tiene malla y sus
                // cotas locales para «Ajustar a la malla».
                let modelo_entidad: String =
                    entity.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default();
                let cotas_entidad = super::gizmo_3d::entity_local_bounds(entity, model_bounds);
                if let Some(ref mut phys) = entity.physics {
                                        let mostrar_rigidbody = if es_multi {
                        phys.has_rigidbody
                            && multi_entities.as_ref().is_some_and(|v| {
                                v.iter().all(|e| {
                                    e.physics.as_ref().is_some_and(|p| p.has_rigidbody)
                                })
                            })
                    } else {
                        phys.has_rigidbody
                    };
                    if mostrar_rigidbody {
                        seccion_componente(ui, "rigidbody", "⚙ Rigidbody", TipoComponente::Rigidbody, true, self.portapapeles.as_ref(), &mut accion_rb, |ui| {
                            if es_multi {
                                // Tipo de cuerpo
                                let mut tipo = phys.body_type.clone();
                                let mut tipo_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if p.body_type != tipo {
                                                tipo_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                egui::Grid::new(format!("rigidbody_grid_multi_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                    etiqueta_fija(ui, "Tipo de Cuerpo:");
                                    let texto = if tipo_mixto {
                                        format!("{} —", tipo)
                                    } else {
                                        tipo.clone()
                                    };
                                    egui::ComboBox::from_id_salt(format!("phys_type_{}", entity.id))
                                        .selected_text(texto)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut tipo, "Dynamic".into(), "Dynamic (Física y gravedad)");
                                            ui.selectable_value(&mut tipo, "Static".into(), "Static (Inmóvil)");
                                            ui.selectable_value(&mut tipo, "Kinematic".into(), "Kinematic (Controlado)");
                                        });
                                    ui.end_row();
                                if tipo != phys.body_type {
                                    phys.body_type = tipo.clone();
                                    if let Some(ref mut multi) = multi_entities {
                                        for other in multi.iter_mut() {
                                            if let Some(p) = other.physics.as_mut() {
                                                p.body_type = tipo.clone();
                                            }
                                        }
                                    }
                                }

                                // Masa
                                let mut masa = phys.mass;
                                let mut masa_mixta = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if (p.mass - masa).abs() > f32::EPSILON {
                                                masa_mixta = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                    etiqueta_fija(ui, "Masa:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if masa_mixta { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut masa).speed(0.1).range(0.01..=500.0).suffix(" kg")).changed() {
                                            phys.mass = masa;
                                            if let Some(ref mut multi) = multi_entities {
                                                for other in multi.iter_mut() {
                                                    if let Some(p) = other.physics.as_mut() {
                                                        p.mass = masa;
                                                    }
                                                }
                                            }
                                        }
                                        if masa_mixta {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();

                                // Drag lineal
                                let mut drag = phys.linear_damping;
                                let mut drag_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if (p.linear_damping - drag).abs() > f32::EPSILON {
                                                drag_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                    etiqueta_fija(ui, "Drag:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if drag_mixto { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut drag).speed(0.05).range(0.0..=100.0)).changed() {
                                            phys.linear_damping = drag;
                                            if let Some(ref mut multi) = multi_entities {
                                                for other in multi.iter_mut() {
                                                    if let Some(p) = other.physics.as_mut() {
                                                        p.linear_damping = drag;
                                                    }
                                                }
                                            }
                                        }
                                        if drag_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();

                                // Drag angular
                                let mut angular_drag = phys.angular_damping;
                                let mut angular_drag_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if (p.angular_damping - angular_drag).abs() > f32::EPSILON {
                                                angular_drag_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                    etiqueta_fija(ui, "Angular Drag:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if angular_drag_mixto { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut angular_drag).speed(0.05).range(0.0..=100.0)).changed() {
                                            phys.angular_damping = angular_drag;
                                            if let Some(ref mut multi) = multi_entities {
                                                for other in multi.iter_mut() {
                                                    if let Some(p) = other.physics.as_mut() {
                                                        p.angular_damping = angular_drag;
                                                    }
                                                }
                                            }
                                        }
                                        if angular_drag_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();


                                // Is Kinematic
                                let mut tipo_comun = Some(phys.body_type.clone());
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if tipo_comun.as_ref().is_some_and(|t| t != &p.body_type) {
                                                tipo_comun = None;
                                                break;
                                            }
                                        }
                                    }
                                }
                                let es_static = tipo_comun.as_deref() == Some("Static");
                                let mut kinematic = if let Some(ref t) = tipo_comun {
                                    t == "Kinematic"
                                } else {
                                    phys.body_type == "Kinematic"
                                };
                                    etiqueta_fija(ui, "Is Kinematic");
                                    if es_static {
                                        let mut apagada = false;
                                        ui.add_enabled(false, |ui: &mut Ui| ui.checkbox(&mut apagada, ""));
                                    } else {
                                        if ui.checkbox(&mut kinematic, "").changed() {
                                            let nuevo_tipo = if kinematic { "Kinematic" } else { "Dynamic" };
                                            phys.body_type = nuevo_tipo.into();
                                            if let Some(ref mut multi) = multi_entities {
                                                for other in multi.iter_mut() {
                                                    if let Some(p) = other.physics.as_mut() {
                                                        p.body_type = nuevo_tipo.into();
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    ui.end_row();

                                // Collision Detection
                                let mut ccd = phys.ccd;
                                let mut ccd_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if p.ccd != ccd {
                                                ccd_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                    etiqueta_fija(ui, "Collision Detection:");
                                    let texto = if ccd_mixto {
                                        format!("{} —", if ccd { "Continua" } else { "Discreta" })
                                    } else {
                                        if ccd { "Continua".to_string() } else { "Discreta".to_string() }
                                    };
                                    egui::ComboBox::from_id_salt(format!("phys_ccd_{}", selected_id.unwrap_or(0)))
                                        .selected_text(texto)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut ccd, false, "Discreta");
                                            ui.selectable_value(&mut ccd, true, "Continua");
                                        });
                                    ui.end_row();
                                if ccd != phys.ccd {
                                    phys.ccd = ccd;
                                    if let Some(ref mut multi) = multi_entities {
                                        for other in multi.iter_mut() {
                                            if let Some(p) = other.physics.as_mut() {
                                                p.ccd = ccd;
                                            }
                                        }
                                    }
                                }
                                });
                                // Use Gravity e Interpolate
                                let mut use_gravity = phys.use_gravity;
                                let mut gravity_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if p.use_gravity != use_gravity {
                                                gravity_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                let mut interpolate = phys.interpolate;
                                let mut interpolate_mixto = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if p.interpolate != interpolate {
                                                interpolate_mixto = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                ui.horizontal(|ui| {
                                    let label_g = if gravity_mixto { "Use Gravity (mixto)" } else { "Use Gravity" };
                                    if ui.checkbox(&mut use_gravity, label_g).changed() {
                                        phys.use_gravity = use_gravity;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(p) = other.physics.as_mut() {
                                                    p.use_gravity = use_gravity;
                                                }
                                            }
                                        }
                                    }
                                    let label_i = if interpolate_mixto { "Interpolate (mixto)" } else { "Interpolate" };
                                    if ui.checkbox(&mut interpolate, label_i).changed() {
                                        phys.interpolate = interpolate;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(p) = other.physics.as_mut() {
                                                    p.interpolate = interpolate;
                                                }
                                            }
                                        }
                                    }
                                });


                                // Constraints
                                macro_rules! casilla_bit_multi {
                                    ($ui:expr, $label:expr, $bit:expr) => {{
                                        let mut v = (phys.constraints & $bit) != 0;
                                        let mut mixto = false;
                                        if let Some(ref multi) = multi_entities {
                                            for other in multi.iter() {
                                                if let Some(p) = other.physics.as_ref() {
                                                    if ((p.constraints & $bit) != 0) != v {
                                                        mixto = true;
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                        let label = if mixto {
                                            format!("{} ≠", $label)
                                        } else {
                                            $label.to_string()
                                        };
                                        if $ui.checkbox(&mut v, label).changed() {
                                            if v {
                                                phys.constraints |= $bit;
                                            } else {
                                                phys.constraints &= !$bit;
                                            }
                                            if let Some(ref mut multi) = multi_entities {
                                                for other in multi.iter_mut() {
                                                    if let Some(p) = other.physics.as_mut() {
                                                        if v {
                                                            p.constraints |= $bit;
                                                        } else {
                                                            p.constraints &= !$bit;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }};
                                }
                                ui.label(RichText::new("Constraints").strong());
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        etiqueta_fija(ui, "Freeze Position");
                                        casilla_bit_multi!(ui, "X", 1);
                                        casilla_bit_multi!(ui, "Y", 2);
                                        casilla_bit_multi!(ui, "Z", 4);
                                    });
                                    ui.horizontal(|ui| {
                                        etiqueta_fija(ui, "Freeze Rotation");
                                        casilla_bit_multi!(ui, "X", 8);
                                        casilla_bit_multi!(ui, "Y", 16);
                                        casilla_bit_multi!(ui, "Z", 32);
                                    });
                                });

                                // Velocidad lineal (solo lectura)
                                let mut velocidad_mixta = false;
                                if let Some(ref multi) = multi_entities {
                                    for other in multi.iter() {
                                        if let Some(p) = other.physics.as_ref() {
                                            if p.linear_velocity != phys.linear_velocity {
                                                velocidad_mixta = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                if velocidad_mixta {
                                    ui.label(RichText::new("Velocidad Lineal: —").color(Color32::from_rgb(160, 210, 255)));
                                } else {
                                    ui.label(RichText::new(format!(
                                        "Velocidad Lineal: ({:.2}, {:.2}, {:.2}) m/s",
                                        phys.linear_velocity[0], phys.linear_velocity[1], phys.linear_velocity[2]
                                    )).color(Color32::from_rgb(160, 210, 255)));
                                }
                            } else {
                                // Lee/pone un bit de `phys.constraints` con una casilla.
                                macro_rules! casilla_bit {
                                    ($ui:expr, $label:expr, $bit:expr) => {{
                                        let mut v = (phys.constraints & $bit) != 0;
                                        if $ui.checkbox(&mut v, $label).changed() {
                                            if v {
                                                phys.constraints |= $bit;
                                            } else {
                                                phys.constraints &= !$bit;
                                            }
                                        }
                                    }};
                                }

                                egui::Grid::new(format!("rigidbody_grid_single_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                    etiqueta_fija(ui, "Tipo de Cuerpo:");
                                    egui::ComboBox::from_id_salt(format!("phys_type_{}", entity.id))
                                        .selected_text(&phys.body_type)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut phys.body_type, "Dynamic".into(), "Dynamic (Física y gravedad)");
                                            ui.selectable_value(&mut phys.body_type, "Static".into(), "Static (Inmóvil)");
                                            ui.selectable_value(&mut phys.body_type, "Kinematic".into(), "Kinematic (Controlado)");
                                        });
                                    ui.end_row();


                                    etiqueta_fija(ui, "Masa:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut phys.mass).speed(0.1).range(0.01..=500.0).suffix(" kg"),
                                    );
                                    ui.end_row();

                                    etiqueta_fija(ui, "Drag:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut phys.linear_damping).speed(0.05).range(0.0..=100.0),
                                    );
                                    ui.end_row();

                                    etiqueta_fija(ui, "Angular Drag:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut phys.angular_damping).speed(0.05).range(0.0..=100.0),
                                    );
                                    ui.end_row();


                                    etiqueta_fija(ui, "Is Kinematic");
                                    if phys.body_type == "Static" {
                                        let mut apagada = false;
                                        ui.add_enabled(false, |ui: &mut Ui| ui.checkbox(&mut apagada, ""));
                                    } else {
                                        let mut kinematic = phys.body_type == "Kinematic";
                                        if ui.checkbox(&mut kinematic, "").changed() {
                                            phys.body_type = if kinematic { "Kinematic" } else { "Dynamic" }.into();
                                        }
                                    }
                                    ui.end_row();

                                    etiqueta_fija(ui, "Collision Detection:");
                                    egui::ComboBox::from_id_salt(format!("phys_ccd_{}", selected_id.unwrap_or(0)))
                                        .selected_text(if phys.ccd { "Continua" } else { "Discreta" })
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut phys.ccd, false, "Discreta");
                                            ui.selectable_value(&mut phys.ccd, true, "Continua");
                                        });
                                    ui.end_row();
                                });
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut phys.use_gravity, "Use Gravity");
                                    ui.checkbox(&mut phys.interpolate, "Interpolate");
                                });


                                ui.label(RichText::new("Constraints").strong());
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        etiqueta_fija(ui, "Freeze Position");
                                        casilla_bit!(ui, "X", 1);
                                        casilla_bit!(ui, "Y", 2);
                                        casilla_bit!(ui, "Z", 4);
                                    });
                                    ui.horizontal(|ui| {
                                        etiqueta_fija(ui, "Freeze Rotation");
                                        casilla_bit!(ui, "X", 8);
                                        casilla_bit!(ui, "Y", 16);
                                        casilla_bit!(ui, "Z", 32);
                                    });
                                });

                                // Layer Overrides del Rigidbody (Unity):
                                // máscaras como entero con signo (bits).
                                ui.label(RichText::new("Layer Overrides").strong());
                                egui::Grid::new(format!(
                                    "phys_layer_overrides_{}",
                                    selected_id.unwrap_or(0)
                                ))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Include Layers:");
                                    let mut mascara = phys.include_layers as i32;
                                    if ui
                                        .add_sized(
                                            egui::vec2(
                                                ui.available_width(),
                                                ui.spacing().interact_size.y,
                                            ),
                                            DragValue::new(&mut mascara).speed(1.0),
                                        )
                                        .changed()
                                    {
                                        phys.include_layers = mascara as u32;
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Exclude Layers:");
                                    let mut mascara = phys.exclude_layers as i32;
                                    if ui
                                        .add_sized(
                                            egui::vec2(
                                                ui.available_width(),
                                                ui.spacing().interact_size.y,
                                            ),
                                            DragValue::new(&mut mascara).speed(1.0),
                                        )
                                        .changed()
                                    {
                                        phys.exclude_layers = mascara as u32;
                                    }
                                    ui.end_row();
                                });

                                ui.label(RichText::new(format!(
                                    "Velocidad Lineal: ({:.2}, {:.2}, {:.2}) m/s",
                                    phys.linear_velocity[0], phys.linear_velocity[1], phys.linear_velocity[2]
                                )).color(Color32::from_rgb(160, 210, 255)));
                            }
                        });
                    }

                                        let mostrar_collider = phys.has_collider
                        && multi_entities.as_ref().is_none_or(|otras| {
                            otras.iter().all(|e| {
                                e.physics.as_ref().is_some_and(|p| p.has_collider)
                            })
                        });
                    if mostrar_collider {
                        /// Campos comunes de un spec. Edita sobre copias locales de
                        /// center/size y solo escribe si cambian. Devuelve true si
                        /// cambió cualquier campo (trigger incluido).
                        fn editar_spec(
                            ui: &mut Ui,
                            spec: &mut glass_core::ColliderSpec,
                            modelo: &str,
                            cotas: ([f32; 3], [f32; 3]),
                            id_base: &str,
                            disponibles: &[String],
                            assets_root: &Path,
                        ) -> bool {
                            let trigger_cambiado = ui.checkbox(&mut spec.is_trigger, "Is Trigger").changed();

                            // Material (E4): object field completo con
                            // selector, Missing y arrastre.
                            let material_cambiado = campo_material_physmat(
                                ui,
                                &format!("{id_base}_material"),
                                &mut spec.material,
                                disponibles,
                                assets_root,
                            );

                            let mut center = spec.offset;
                            let mut size = spec.size;
                            let mut cambiado = false;
                            let mut direccion = spec.direction.clone();

                            egui::Grid::new(format!("collider_spec_grid_{id_base}"))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Center:");
                                let cambio = ui.horizontal(|ui| {
                                    let r_x = ui.add(DragValue::new(&mut center[0]).speed(0.05).prefix("X "));
                                    let r_y = ui.add(DragValue::new(&mut center[1]).speed(0.05).prefix("Y "));
                                    let r_z = ui.add(DragValue::new(&mut center[2]).speed(0.05).prefix("Z "));
                                    r_x.changed() || r_y.changed() || r_z.changed()
                                }).inner;
                                cambiado |= cambio;
                                ui.end_row();

                            match spec.shape.as_str() {
                                "Sphere" => {
                                        etiqueta_fija(ui, "Radius:");
                                        cambiado |= ui
                                            .add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                DragValue::new(&mut size[0]).speed(0.05).range(0.01..=f32::INFINITY),
                                            )
                                            .changed();
                                        ui.end_row();
                                }
                                "Capsule" => {
                                        etiqueta_fija(ui, "Radius:");
                                        cambiado |= ui
                                            .add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                DragValue::new(&mut size[1]).speed(0.05).range(0.01..=f32::INFINITY),
                                            )
                                            .changed();
                                        ui.end_row();
                                    let mut altura = 2.0 * (size[0] + size[1]);
                                        etiqueta_fija(ui, "Height:");
                                        if ui
                                            .add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                DragValue::new(&mut altura).speed(0.05).range(0.0..=f32::INFINITY),
                                            )
                                            .changed()
                                        {
                                            size[0] = (altura * 0.5 - size[1]).max(0.0);
                                            cambiado = true;
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Direction:");
                                        let direccion_anterior = direccion.clone();
                                        egui::ComboBox::from_id_salt(format!("{id_base}_direction"))
                                            .selected_text(direccion.as_str())
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut direccion, "X".to_string(), "X");
                                                ui.selectable_value(&mut direccion, "Y".to_string(), "Y");
                                                ui.selectable_value(&mut direccion, "Z".to_string(), "Z");
                                            });
                                        if direccion != direccion_anterior {
                                            cambiado = true;
                                        }
                                        ui.end_row();
                                }
                                "Cylinder" => {
                                        etiqueta_fija(ui, "Radius:");
                                        cambiado |= ui
                                            .add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                DragValue::new(&mut size[1]).speed(0.05).range(0.01..=f32::INFINITY),
                                            )
                                            .changed();
                                        ui.end_row();
                                    let mut altura = 2.0 * size[0];
                                        etiqueta_fija(ui, "Height:");
                                        if ui
                                            .add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                DragValue::new(&mut altura).speed(0.05).range(0.0..=f32::INFINITY),
                                            )
                                            .changed()
                                        {
                                            size[0] = altura.max(0.0) * 0.5;
                                            cambiado = true;
                                        }
                                        ui.end_row();
                                }
                                _ => {
                                    // Box (y cualquier forma desconocida): tamaño completo.
                                        etiqueta_fija(ui, "Size:");
                                        let cambio = ui.horizontal(|ui| {
                                            let mut completo_x = size[0] * 2.0;
                                            let r_x = ui.add(DragValue::new(&mut completo_x).speed(0.05).range(0.01..=f32::INFINITY).prefix("X "));
                                            if r_x.changed() {
                                                size[0] = completo_x.max(0.01) * 0.5;
                                            }
                                            let mut completo_y = size[1] * 2.0;
                                            let r_y = ui.add(DragValue::new(&mut completo_y).speed(0.05).range(0.01..=f32::INFINITY).prefix("Y "));
                                            if r_y.changed() {
                                                size[1] = completo_y.max(0.01) * 0.5;
                                            }
                                            let mut completo_z = size[2] * 2.0;
                                            let r_z = ui.add(DragValue::new(&mut completo_z).speed(0.05).range(0.01..=f32::INFINITY).prefix("Z "));
                                            if r_z.changed() {
                                                size[2] = completo_z.max(0.01) * 0.5;
                                            }
                                            r_x.changed() || r_y.changed() || r_z.changed()
                                        }).inner;
                                        cambiado |= cambio;
                                        ui.end_row();
                                }
                            }
                            });

                            if spec.shape == "Box" || spec.shape == "Sphere" {
                                let pulsado = ui
                                    .add_enabled_ui(!modelo.is_empty(), |ui| {
                                        ui.button("🎯 Ajustar a la malla").clicked()
                                    })
                                    .inner;
                                if pulsado {
                                    let (lo, hi) = cotas;
                                    for k in 0..3 {
                                        center[k] = (lo[k] + hi[k]) * 0.5;
                                    }
                                    if spec.shape == "Box" {
                                        for k in 0..3 {
                                            size[k] = ((hi[k] - lo[k]) * 0.5).max(0.005);
                                        }
                                    } else {
                                        let mayor = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
                                        size[0] = (mayor * 0.5).max(0.01);
                                    }
                                    cambiado = true;
                                }
                            }

                            // Layer Overrides del collider (Unity):
                            // máscaras como entero con signo (bits) y
                            // prioridad de arbitraje.
                            let mut capas_cambiado = false;
                            ui.label(RichText::new("Layer Overrides").strong());
                            egui::Grid::new(format!("collider_capas_grid_{id_base}"))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Include Layers:");
                                    let mut mascara = spec.include_layers as i32;
                                    if ui
                                        .add_sized(
                                            egui::vec2(
                                                ui.available_width(),
                                                ui.spacing().interact_size.y,
                                            ),
                                            DragValue::new(&mut mascara).speed(1.0),
                                        )
                                        .changed()
                                    {
                                        spec.include_layers = mascara as u32;
                                        capas_cambiado = true;
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Exclude Layers:");
                                    let mut mascara = spec.exclude_layers as i32;
                                    if ui
                                        .add_sized(
                                            egui::vec2(
                                                ui.available_width(),
                                                ui.spacing().interact_size.y,
                                            ),
                                            DragValue::new(&mut mascara).speed(1.0),
                                        )
                                        .changed()
                                    {
                                        spec.exclude_layers = mascara as u32;
                                        capas_cambiado = true;
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Priority:");
                                    if ui
                                        .add_sized(
                                            egui::vec2(
                                                ui.available_width(),
                                                ui.spacing().interact_size.y,
                                            ),
                                            DragValue::new(
                                                &mut spec.layer_override_priority,
                                            )
                                            .speed(1.0),
                                        )
                                        .changed()
                                    {
                                        capas_cambiado = true;
                                    }
                                    ui.end_row();
                                });

                            if cambiado {
                                spec.offset = center;
                                spec.size = size;
                                spec.direction = direccion;
                            }
                            trigger_cambiado || cambiado || material_cambiado || capas_cambiado
                        }

                        let hay_portapapeles = self.portapapeles_collider.is_some();
                        // Copia local: los cierres de las secciones no
                        // pueden tomar prestado self mientras tanto (E4).
                        let disponibles = self.physmat_disponibles.clone();
                        let mut acciones: Vec<AccionCollider> = Vec::new();
                        let entidad_id = entity.id;
                        let editando_actual = self.collider_editando;
                        let mut alternar_edicion: Option<crate::panels::gizmo_3d::ColliderActivo> = None;

                        if phys.colliders.is_empty()
                            && phys.mesh_collider == glass_core::MeshColliderMode::None
                        {
                            // Sección virtual respaldada por el legado. Comparte id con
                            // el spec 0 para seguir abierta tras materializar.
                            let spec_mostrado = spec_virtual(phys, &modelo_entidad);
                            let titulo = format!("🧊 {} Collider", spec_mostrado.shape);
                            let mut editado = spec_mostrado.clone();
                            let mut accion: Option<AccionCollider> = None;
                            let mut mostrar_editor_virtual = true;
                            if es_multi {
                                let json_principal = serde_json::to_string(&spec_mostrado).ok();
                                let mut todas_virtuales = true;
                                let mut specs_iguales = true;
                                if let Some(otras) = multi_entities.as_ref() {
                                    for otra in otras.iter() {
                                        let p = match otra.physics.as_ref() {
                                            Some(p) => p,
                                            None => {
                                                todas_virtuales = false;
                                                specs_iguales = false;
                                                break;
                                            }
                                        };
                                        if !p.colliders.is_empty()
                                            || p.mesh_collider != glass_core::MeshColliderMode::None
                                        {
                                            todas_virtuales = false;
                                            specs_iguales = false;
                                            break;
                                        }
                                        let spec_otra = spec_virtual(p, &modelo_entidad);
                                        let json_otra = serde_json::to_string(&spec_otra).ok();
                                        if json_principal != json_otra {
                                            specs_iguales = false;
                                            break;
                                        }
                                    }
                                }
                                mostrar_editor_virtual = todas_virtuales && specs_iguales;
                            }
                            if mostrar_editor_virtual {
                                let mut alternar = false;
                                let resultado = seccion_collider_spec(
                                    ui,
                                    "collider_spec_0",
                                    &titulo,
                                    &spec_mostrado,
                                    0,
                                    hay_portapapeles,
                                    true,
                                    &mut accion,
                                    editando_actual == Some((entidad_id, crate::panels::gizmo_3d::ColliderActivo::Spec(0))),
                                    &mut alternar,
                                    |ui| {
                                        editar_spec(
                                            ui,
                                            &mut editado,
                                            &modelo_entidad,
                                            cotas_entidad,
                                            "collider_spec_0",
                                            &disponibles,
                                            assets_root,
                                        )
                                    },
                                );
                                if alternar { alternar_edicion = Some(crate::panels::gizmo_3d::ColliderActivo::Spec(0)); }
                                if let Some(cambiado) = resultado {
                                    if cambiado {
                                        // Materialización en todas las seleccionadas.
                                        if es_multi {
                                            if let Some(otras) = multi_entities.as_mut() {
                                                for otra in otras.iter_mut() {
                                                    if let Some(ref mut phys_otra) = otra.physics {
                                                        phys_otra.colliders.push(editado.clone());
                                                    }
                                                }
                                            }
                                        }
                                        phys.colliders.push(editado);
                                    }
                                }
                                match accion {
                                    // No hay spec que borrar: se quita el componente.
                                    Some(AccionCollider::Quitar(_)) => remove_collider = true,
                                    Some(a) => acciones.push(a),
                                    None => {}
                                }
                            } else {
                                ui.colored_label(
                                    egui::Color32::GRAY,
                                    "Los colliders difieren entre las seleccionadas.",
                                );
                            }
                        } else {
                            let mut mostrar_editores = true;
                            if es_multi {
                                let n = phys.colliders.len();
                                if let Some(otras) = multi_entities.as_ref() {
                                    for otra in otras.iter() {
                                        let p = match otra.physics.as_ref() {
                                            Some(p) => p,
                                            None => {
                                                mostrar_editores = false;
                                                break;
                                            }
                                        };
                                        if p.colliders.len() != n {
                                            mostrar_editores = false;
                                            break;
                                        }
                                        for (spec_principal, spec_otra) in
                                            phys.colliders.iter().zip(p.colliders.iter())
                                        {
                                            if spec_principal.shape != spec_otra.shape {
                                                mostrar_editores = false;
                                                break;
                                            }
                                        }
                                        if !mostrar_editores {
                                            break;
                                        }
                                    }
                                }
                            }
                            if mostrar_editores {
                                for i in 0..phys.colliders.len() {
                                    let spec_actual = phys.colliders[i].clone();
                                    let titulo = format!("🧊 {} Collider", spec_actual.shape);
                                    let id_salt = format!("collider_spec_{i}");
                                    let mut accion: Option<AccionCollider> = None;
                                    let mut alternar = false;
                                    let spec = &mut phys.colliders[i];
                                    let resultado = seccion_collider_spec(
                                        ui,
                                        &id_salt,
                                        &titulo,
                                        &spec_actual,
                                        i,
                                        hay_portapapeles,
                                        true,
                                        &mut accion,
                                        editando_actual == Some((entidad_id, crate::panels::gizmo_3d::ColliderActivo::Spec(i))),
                                        &mut alternar,
                                        |ui| {
                                            editar_spec(
                                                ui,
                                                spec,
                                                &modelo_entidad,
                                                cotas_entidad,
                                                &format!("collider_spec_{i}"),
                                                &disponibles,
                                                assets_root,
                                            );
                                            let mut duplicar = false;
                                            ui.horizontal(|ui| {
                                                if ui.small_button("⧉ Duplicar").clicked() {
                                                    duplicar = true;
                                                }
                                            });
                                            duplicar
                                        },
                                    );
                                    if alternar { alternar_edicion = Some(crate::panels::gizmo_3d::ColliderActivo::Spec(i)); }
                                    if let Some(duplicar) = resultado {
                                        if duplicar {
                                            acciones.push(AccionCollider::Duplicar(i));
                                        }
                                    }
                                    if let Some(a) = accion {
                                        acciones.push(a);
                                    }
                                    if es_multi {
                                        let spec_copiado = phys.colliders[i].clone();
                                        if let Some(otras) = multi_entities.as_mut() {
                                            for otra in otras.iter_mut() {
                                                if let Some(ref mut phys_otra) = otra.physics {
                                                    if let Some(destino) =
                                                        phys_otra.colliders.get_mut(i)
                                                    {
                                                        *destino = spec_copiado.clone();
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            } else {
                                ui.colored_label(
                                    egui::Color32::GRAY,
                                    "Los colliders difieren entre las seleccionadas.",
                                );
                            }
                        }

                                                if es_multi {
                            // Modo común de mesh collider entre todas las seleccionadas.
                            let mut modo_comun = Some(phys.mesh_collider);
                            let mut trigger_comun = Some(phys.mesh_collider_is_trigger);
                            let mut material_comun = Some(phys.mesh_collider_material.clone());
                            let mut has_rigidbody_comun = Some(phys.has_rigidbody);
                            let mut body_type_comun = Some(phys.body_type.clone());
                            let mut modelos_iguales = true;
                            if let Some(otros) = multi_entities.as_ref() {
                                for e in otros.iter() {
                                    if let Some(p) = e.physics.as_ref() {
                                        if modo_comun != Some(p.mesh_collider) {
                                            modo_comun = None;
                                        }
                                        if trigger_comun != Some(p.mesh_collider_is_trigger) {
                                            trigger_comun = None;
                                        }
                                        if material_comun.as_ref() != Some(&p.mesh_collider_material) {
                                            material_comun = None;
                                        }
                                        if has_rigidbody_comun != Some(p.has_rigidbody) {
                                            has_rigidbody_comun = None;
                                        }
                                        if body_type_comun.as_ref() != Some(&p.body_type) {
                                            body_type_comun = None;
                                        }
                                    } else {
                                        modo_comun = None;
                                        trigger_comun = None;
                                        material_comun = None;
                                        has_rigidbody_comun = None;
                                        body_type_comun = None;
                                    }
                                    if e.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default()
                                        != modelo_entidad {
                                        modelos_iguales = false;
                                    }
                                }
                            }
                            match modo_comun {
                                Some(glass_core::MeshColliderMode::None) => {}
                                Some(modo) => {
                                    // Spec de relleno: con menu_completo = false no se copia ni pega.
                                    let relleno = glass_core::spec_por_defecto("Box");
                                    let mut accion: Option<AccionCollider> = None;
                                    let mut alternar = false;
                                    let _ = seccion_collider_spec(
                                        ui,
                                        "mesh_collider",
                                        "🧊 Mesh Collider",
                                        &relleno,
                                        0,
                                        false,
                                        false,
                                        &mut accion,
                                        editando_actual == Some((entidad_id, crate::panels::gizmo_3d::ColliderActivo::Malla)),
                                        &mut alternar,
                                        |ui| {
                                            // Is Trigger común o mixto.
                                            let etiqueta_trigger = if trigger_comun.is_some() {
                                                "Is Trigger"
                                            } else {
                                                "Is Trigger (mixto)"
                                            };
                                            let mut trigger = trigger_comun
                                                .unwrap_or(phys.mesh_collider_is_trigger);
                                            if ui.checkbox(&mut trigger, etiqueta_trigger).changed() {
                                                phys.mesh_collider_is_trigger = trigger;
                                                if let Some(otros) = multi_entities.as_mut() {
                                                    for e in otros.iter_mut() {
                                                        if let Some(p) = e.physics.as_mut() {
                                                            p.mesh_collider_is_trigger = trigger;
                                                        }
                                                    }
                                                }
                                            }
                                            // Material del Mesh Collider (E4): el
                                            // mismo object field que el de los specs.
                                            let mut material = material_comun
                                                .clone()
                                                .unwrap_or_else(|| phys.mesh_collider_material.clone());
                                            let material_antes = material.clone();
                                            let _ = campo_material_physmat(
                                                ui,
                                                "mesh_collider_material",
                                                &mut material,
                                                &disponibles,
                                                assets_root,
                                            );
                                            if material != material_antes {
                                                phys.mesh_collider_material = material.clone();
                                                if let Some(otros) = multi_entities.as_mut() {
                                                    for e in otros.iter_mut() {
                                                        if let Some(p) = e.physics.as_mut() {
                                                            p.mesh_collider_material = material.clone();
                                                        }
                                                    }
                                                }
                                            }
                                            // Convex derivado del modo común.
                                            let mut convex =
                                                modo == glass_core::MeshColliderMode::Convex;
                                            if ui.checkbox(&mut convex, "Convex").changed() {
                                                let nuevo_modo = if convex {
                                                    glass_core::MeshColliderMode::Convex
                                                } else {
                                                    glass_core::MeshColliderMode::TriMesh
                                                };
                                                phys.mesh_collider = nuevo_modo;
                                                if let Some(otros) = multi_entities.as_mut() {
                                                    for e in otros.iter_mut() {
                                                        if let Some(p) = e.physics.as_mut() {
                                                            p.mesh_collider = nuevo_modo;
                                                        }
                                                    }
                                                }
                                            }
                                            // Advertencia de TriMesh dinámico usando valores comunes.
                                            let has_rb = has_rigidbody_comun
                                                .unwrap_or(phys.has_rigidbody);
                                            let body_type = body_type_comun
                                                .clone()
                                                .unwrap_or_else(|| phys.body_type.clone());
                                            if phys.mesh_collider
                                                == glass_core::MeshColliderMode::TriMesh
                                                && has_rb
                                                && body_type != "Static"
                                            {
                                                ui.label(
                                                    RichText::new("En cuerpos dinámicos TriMesh se degrada a Convex al simular.")
                                                        .color(Color32::from_rgb(255, 190, 80)),
                                                );
                                            }
                                            // Mesh de solo lectura.
                                            if !modelos_iguales {
                                                ui.label("Mesh: —");
                                            } else if modelo_entidad.is_empty() {
                                                ui.label("Mesh: Ninguna");
                                                ui.label(
                                                    RichText::new("Sin malla usable: el collider de malla no se creará y se usarán los primitivos.")
                                                        .color(Color32::from_rgb(255, 190, 80)),
                                                );
                                            } else {
                                                ui.label(format!("Mesh: {modelo_entidad}"));
                                                ui.label(
                                                    RichText::new("Se adapta a la malla real del objeto.")
                                                        .weak(),
                                                );
                                            }
                                        },
                                    );
                                    if alternar { alternar_edicion = Some(crate::panels::gizmo_3d::ColliderActivo::Malla); }
                                    if let Some(AccionCollider::Quitar(_)) = accion {
                                        acciones.push(AccionCollider::QuitarMesh);
                                    }
                                }
                                None => {
                                    ui.label(
                                        RichText::new("Los colliders de malla difieren entre las seleccionadas.")
                                            .color(Color32::from_rgb(128, 128, 128)),
                                    );
                                }
                            }
                        } else if phys.mesh_collider != glass_core::MeshColliderMode::None {
                            // Spec de relleno: con menu_completo = false no se copia ni pega.
                            let relleno = glass_core::spec_por_defecto("Box");
                            let mut accion: Option<AccionCollider> = None;
                            let mut alternar = false;
                            let _ = seccion_collider_spec(
                                ui,
                                "mesh_collider",
                                "🧊 Mesh Collider",
                                &relleno,
                                0,
                                false,
                                false,
                                &mut accion,
                                editando_actual == Some((entidad_id, crate::panels::gizmo_3d::ColliderActivo::Malla)),
                                &mut alternar,
                                |ui| {
                                    // Orden del diseño (§6.3): Is Trigger,
                                    // Material, Convex, Mesh de solo lectura.
                                    ui.checkbox(&mut phys.mesh_collider_is_trigger, "Is Trigger");
                                    // Layer Overrides del Mesh Collider.
                                    ui.label(RichText::new("Layer Overrides").strong());
                                    egui::Grid::new("mesh_collider_capas_grid")
                                        .num_columns(2)
                                        .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                        .spacing([6.0, 4.0])
                                        .show(ui, |ui| {
                                            etiqueta_fija(ui, "Include Layers:");
                                            let mut mascara =
                                                phys.mesh_collider_include_layers as i32;
                                            if ui
                                                .add_sized(
                                                    egui::vec2(
                                                        ui.available_width(),
                                                        ui.spacing().interact_size.y,
                                                    ),
                                                    DragValue::new(&mut mascara).speed(1.0),
                                                )
                                                .changed()
                                            {
                                                phys.mesh_collider_include_layers =
                                                    mascara as u32;
                                            }
                                            ui.end_row();
                                            etiqueta_fija(ui, "Exclude Layers:");
                                            let mut mascara =
                                                phys.mesh_collider_exclude_layers as i32;
                                            if ui
                                                .add_sized(
                                                    egui::vec2(
                                                        ui.available_width(),
                                                        ui.spacing().interact_size.y,
                                                    ),
                                                    DragValue::new(&mut mascara).speed(1.0),
                                                )
                                                .changed()
                                            {
                                                phys.mesh_collider_exclude_layers =
                                                    mascara as u32;
                                            }
                                            ui.end_row();
                                            etiqueta_fija(ui, "Priority:");
                                            ui.add_sized(
                                                egui::vec2(
                                                    ui.available_width(),
                                                    ui.spacing().interact_size.y,
                                                ),
                                                DragValue::new(
                                                    &mut phys
                                                        .mesh_collider_layer_override_priority,
                                                )
                                                .speed(1.0),
                                            );
                                            ui.end_row();
                                        });
                                    // Material del Mesh Collider (E4): el
                                    // mismo object field que el de los specs.
                                    let _ = campo_material_physmat(
                                        ui,
                                        "mesh_collider_material",
                                        &mut phys.mesh_collider_material,
                                        &disponibles,
                                        assets_root,
                                    );
                                    let mut convex =
                                        phys.mesh_collider == glass_core::MeshColliderMode::Convex;
                                    if ui.checkbox(&mut convex, "Convex").changed() {
                                        phys.mesh_collider = if convex {
                                            glass_core::MeshColliderMode::Convex
                                        } else {
                                            glass_core::MeshColliderMode::TriMesh
                                        };
                                    }
                                    if phys.mesh_collider == glass_core::MeshColliderMode::TriMesh
                                        && phys.has_rigidbody
                                        && phys.body_type != "Static"
                                    {
                                        ui.label(
                                            RichText::new("En cuerpos dinámicos TriMesh se degrada a Convex al simular.")
                                                .color(Color32::from_rgb(255, 190, 80)),
                                        );
                                    }
                                    if modelo_entidad.is_empty() {
                                        ui.label("Mesh: Ninguna");
                                        ui.label(
                                            RichText::new("Sin malla usable: el collider de malla no se creará y se usarán los primitivos.")
                                                .color(Color32::from_rgb(255, 190, 80)),
                                        );
                                    } else {
                                        ui.label(format!("Mesh: {modelo_entidad}"));
                                        ui.label(
                                            RichText::new("Se adapta a la malla real del objeto.")
                                                .weak(),
                                        );
                                    }
                                },
                            );
                            if alternar { alternar_edicion = Some(crate::panels::gizmo_3d::ColliderActivo::Malla); }
                            if let Some(AccionCollider::Quitar(_)) = accion {
                                acciones.push(AccionCollider::QuitarMesh);
                            }
                        }

                        if let Some(kind) = alternar_edicion {
                            let destino = (entidad_id, kind);
                            self.collider_editando = if self.collider_editando == Some(destino) { None } else { Some(destino) };
                        }
                        self.collider_activo = self.collider_editando.filter(|(id, _)| *id == entidad_id);

                        // Copiar se resuelve aquí (gana la última del frame).
                        if let Some(spec) = acciones.iter().rev().find_map(|a| match a {
                            AccionCollider::CopiarSpec(s) => Some(s.clone()),
                            _ => None,
                        }) {
                            self.portapapeles_collider = Some(spec);
                        }

                                                // Solo se aplica si hay acciones estructurales. Con la lista
                        // vacía (sección virtual) aplicar devolvería true y quitaría
                        // el collider cada frame.
                        let hay_estructurales = acciones
                            .iter()
                            .any(|a| !matches!(a, AccionCollider::CopiarSpec(_)));
                        let mut quitar_por_acciones = false;
                        if hay_estructurales {
                            quitar_por_acciones |= aplicar_acciones_colliders(
                                phys,
                                &acciones,
                                self.portapapeles_collider.as_ref(),
                            );
                            if es_multi {
                                if let Some(otras) = multi_entities.as_mut() {
                                    for otra in otras.iter_mut() {
                                        if let Some(ref mut phys_otra) = otra.physics {
                                            quitar_por_acciones |= aplicar_acciones_colliders(
                                                phys_otra,
                                                &acciones,
                                                self.portapapeles_collider.as_ref(),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        if quitar_por_acciones {
                            remove_collider = true;
                        }
                    }
                }
                if accion_rb == AccionCabecera::Quitar {
                    remove_rigidbody = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Rigidbody, accion_rb);
                }
                                if remove_rigidbody {
                    fn quitar_rigidbody(ent: &mut EntityData) {
                        if let Some(ref mut phys) = ent.physics {
                            phys.has_rigidbody = false;
                        }
                        ent.components.retain(|c| c != "RigidBody");
                        let sin_componentes = ent
                            .physics
                            .as_ref()
                            .is_some_and(|p| !p.has_rigidbody && !p.has_collider);
                        if sin_componentes {
                            ent.physics = None;
                            ent.components.retain(|c| c != "StaticCollider");
                        }
                    }
                    quitar_rigidbody(&mut *entity);
                    if es_multi {
                        if let Some(ref mut multi) = multi_entities {
                            for ent in multi.iter_mut() {
                                quitar_rigidbody(ent);
                            }
                        }
                    }
                }
                                if remove_collider {
                    if let Some(ref mut phys) = entity.physics {
                        phys.has_collider = false;
                    }
                    entity.components.retain(|c| c != "Collider");
                    let sin_componentes = entity
                        .physics
                        .as_ref()
                        .is_some_and(|p| !p.has_rigidbody && !p.has_collider);
                    if sin_componentes {
                        entity.physics = None;
                        entity.components.retain(|c| c != "StaticCollider");
                    }
                    if es_multi {
                        if let Some(otras) = multi_entities.as_mut() {
                            for otra in otras.iter_mut() {
                                if let Some(ref mut phys) = otra.physics {
                                    phys.has_collider = false;
                                }
                                otra.components.retain(|c| c != "Collider");
                                let sin_componentes = otra
                                    .physics
                                    .as_ref()
                                    .is_some_and(|p| !p.has_rigidbody && !p.has_collider);
                                if sin_componentes {
                                    otra.physics = None;
                                    otra.components.retain(|c| c != "StaticCollider");
                                }
                            }
                        }
                    }
                }

                // ==========================================
                                // 4b. COMPONENTE CHARACTER CONTROLLER
                // ==========================================
                let mut accion_character = AccionCabecera::Nada;
                let mut remove_character = false;
                let mostrar_character = if es_multi {
                    entity.character.is_some()
                        && multi_entities.as_ref().is_some_and(|v| {
                            v.iter().all(|e| e.character.is_some())
                        })
                } else {
                    entity.character.is_some()
                };
                if mostrar_character {
                    if es_multi {
                        let cc = entity.character.as_mut().unwrap();
                        seccion_componente(ui, "character", "♟ Character Controller", TipoComponente::CharacterController, true, self.portapapeles.as_ref(), &mut accion_character, |ui| {
                            // Enabled
                            let mut enabled = cc.enabled;
                            let mut enabled_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if c.enabled != enabled {
                                            enabled_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            let label = if enabled_mixto { "Enabled (mixto)" } else { "Enabled" };
                            if ui.checkbox(&mut enabled, label).changed() {
                                cc.enabled = enabled;
                                if let Some(ref mut multi) = multi_entities {
                                    for other in multi.iter_mut() {
                                        if let Some(c) = other.character.as_mut() {
                                            c.enabled = enabled;
                                        }
                                    }
                                }
                            }
                            // Slope Limit
                            let mut slope = cc.slope_limit_deg;
                            let mut slope_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.slope_limit_deg - slope).abs() > f32::EPSILON {
                                            slope_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            egui::Grid::new(format!("character_grid_multi_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Slope Limit:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if slope_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut slope).speed(0.5).range(0.0..=90.0).suffix("°")).changed() {
                                        cc.slope_limit_deg = slope;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.slope_limit_deg = slope;
                                                }
                                            }
                                        }
                                    }
                                    if slope_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            // Step Offset
                            let mut step = cc.step_offset;
                            let mut step_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.step_offset - step).abs() > f32::EPSILON {
                                            step_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                                etiqueta_fija(ui, "Step Offset:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if step_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut step).speed(0.01).range(0.0..=2.0)).changed() {
                                        cc.step_offset = step;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.step_offset = step;
                                                }
                                            }
                                        }
                                    }
                                    if step_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            // Skin Width
                            let mut skin = cc.skin_width;
                            let mut skin_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.skin_width - skin).abs() > f32::EPSILON {
                                            skin_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                                etiqueta_fija(ui, "Skin Width:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if skin_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut skin).speed(0.001).range(0.001..=0.5)).changed() {
                                        cc.skin_width = skin;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.skin_width = skin;
                                                }
                                            }
                                        }
                                    }
                                    if skin_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            // Min Move Distance
                            let mut min_move = cc.min_move_distance;
                            let mut min_move_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.min_move_distance - min_move).abs() > f32::EPSILON {
                                            min_move_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                                etiqueta_fija(ui, "Min Move Distance:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if min_move_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut min_move).speed(0.0005).range(0.0..=0.1)).changed() {
                                        cc.min_move_distance = min_move;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.min_move_distance = min_move;
                                                }
                                            }
                                        }
                                    }
                                    if min_move_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            // Center (comun por eje con el helper
                            // valores_comunes, como el Transform).
                            let mut centros: Vec<[f32; 3]> = vec![cc.center];
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        centros.push(c.center);
                                    }
                                }
                            }
                            let centro_comun = valores_comunes(&centros);
                            let mut center = [
                                centro_comun[0].unwrap_or(cc.center[0]),
                                centro_comun[1].unwrap_or(cc.center[1]),
                                centro_comun[2].unwrap_or(cc.center[2]),
                            ];
                            let center_mixto = centro_comun.iter().any(|c| c.is_none());
                                etiqueta_fija(ui, if center_mixto { "Center (mixto):" } else { "Center:" });
                                let mut cx = center[0];
                                let mut cy = center[1];
                                let mut cz = center[2];
                                let cambio = ui.horizontal(|ui| {
                                    let r_x = ui.add(DragValue::new(&mut cx).speed(0.01).prefix("X "));
                                    let r_y = ui.add(DragValue::new(&mut cy).speed(0.01).prefix("Y "));
                                    let r_z = ui.add(DragValue::new(&mut cz).speed(0.01).prefix("Z "));
                                    r_x.changed() || r_y.changed() || r_z.changed()
                                }).inner;
                                if cambio {
                                    center = [cx, cy, cz];
                                    cc.center = center;
                                    if let Some(ref mut multi) = multi_entities {
                                        for other in multi.iter_mut() {
                                            if let Some(c) = other.character.as_mut() {
                                                c.center = center;
                                            }
                                        }
                                    }
                                }
                                ui.end_row();
                            // Radius
                            let mut radius = cc.radius;
                            let mut radius_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.radius - radius).abs() > f32::EPSILON {
                                            radius_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                                etiqueta_fija(ui, "Radius:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if radius_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut radius).speed(0.01).range(0.01..=2.0)).changed() {
                                        cc.radius = radius;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.radius = radius;
                                                }
                                            }
                                        }
                                        let min_h = radius * 2.0 + 0.02;
                                        if cc.height < min_h {
                                            cc.height = min_h;
                                        }
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    if c.height < min_h {
                                                        c.height = min_h;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if radius_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            // Height
                            let mut height = cc.height;
                            let mut height_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if (c.height - height).abs() > f32::EPSILON {
                                            height_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            let mut radio_comun = Some(cc.radius);
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if radio_comun.as_ref().is_some_and(|r| (r - c.radius).abs() > f32::EPSILON) {
                                            radio_comun = None;
                                            break;
                                        }
                                    }
                                }
                            }
                            let radio_para_min = radio_comun.unwrap_or(cc.radius);
                            let min_h = radio_para_min * 2.0 + 0.02;
                                etiqueta_fija(ui, "Height:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if height_mixto { 36.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut height).speed(0.01).range(min_h..=10.0)).changed() {
                                        cc.height = height;
                                        if let Some(ref mut multi) = multi_entities {
                                            for other in multi.iter_mut() {
                                                if let Some(c) = other.character.as_mut() {
                                                    c.height = height;
                                                }
                                            }
                                        }
                                    }
                                    if height_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            });
                            // Detect Collisions
                            let mut detect = cc.detect_collisions;
                            let mut detect_mixto = false;
                            if let Some(ref multi) = multi_entities {
                                for other in multi.iter() {
                                    if let Some(c) = other.character.as_ref() {
                                        if c.detect_collisions != detect {
                                            detect_mixto = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            let label = if detect_mixto { "Detect Collisions (mixto)" } else { "Detect Collisions" };
                            if ui.checkbox(&mut detect, label).changed() {
                                cc.detect_collisions = detect;
                                if let Some(ref mut multi) = multi_entities {
                                    for other in multi.iter_mut() {
                                        if let Some(c) = other.character.as_mut() {
                                            c.detect_collisions = detect;
                                        }
                                    }
                                }
                            }
                        });
                        if ui.selectable_label(self.collider_editando == Some((entity.id, crate::panels::gizmo_3d::ColliderActivo::Personaje)), "Editar collider").clicked() {
                            let destino = (entity.id, crate::panels::gizmo_3d::ColliderActivo::Personaje);
                            self.collider_editando = if self.collider_editando == Some(destino) { None } else { Some(destino) };
                        }
                        self.collider_activo = self.collider_editando.filter(|(id, _)| *id == entity.id);
                    } else {
                        if let Some(ref mut cc) = entity.character {
                            seccion_componente(ui, "character", "♟ Character Controller", TipoComponente::CharacterController, true, self.portapapeles.as_ref(), &mut accion_character, |ui| {
                                ui.checkbox(&mut cc.enabled, "Enabled");
                                egui::Grid::new(format!("character_grid_single_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                    etiqueta_fija(ui, "Slope Limit:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.slope_limit_deg).speed(0.5).range(0.0..=90.0).suffix("°"),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Step Offset:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.step_offset).speed(0.01).range(0.0..=2.0),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Skin Width:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.skin_width).speed(0.001).range(0.001..=0.5),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Min Move Distance:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.min_move_distance).speed(0.0005).range(0.0..=0.1),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Center:");
                                    ui.horizontal(|ui| {
                                        ui.add(DragValue::new(&mut cc.center[0]).speed(0.01).prefix("X "));
                                        ui.add(DragValue::new(&mut cc.center[1]).speed(0.01).prefix("Y "));
                                        ui.add(DragValue::new(&mut cc.center[2]).speed(0.01).prefix("Z "));
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Radius:");
                                    let resp = ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.radius).speed(0.01).range(0.01..=2.0),
                                    );
                                    // La cápsula exige height ≥ 2·radio + 0.02
                                    // (half_height = height/2 − radius ≥ 0.01, el
                                    // mínimo que el runtime garantiza al crearla).
                                    if resp.changed() && cc.height < cc.radius * 2.0 + 0.02 {
                                        cc.height = cc.radius * 2.0 + 0.02;
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Height:");
                                    // Mínimo conjunto con el radio: la cápsula no
                                    // puede bajar de 2·radio + 0.02 (ver Radius).
                                    let min_h = cc.radius * 2.0 + 0.02;
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        DragValue::new(&mut cc.height).speed(0.01).range(min_h..=10.0),
                                    );
                                    ui.end_row();
                                });
                                ui.checkbox(&mut cc.detect_collisions, "Detect Collisions");
                            });
                            if ui.selectable_label(self.collider_editando == Some((entity.id, crate::panels::gizmo_3d::ColliderActivo::Personaje)), "Editar collider").clicked() {
                                let destino = (entity.id, crate::panels::gizmo_3d::ColliderActivo::Personaje);
                                self.collider_editando = if self.collider_editando == Some(destino) { None } else { Some(destino) };
                            }
                            self.collider_activo = self.collider_editando.filter(|(id, _)| *id == entity.id);
                        }
                    }
                }
                if accion_character == AccionCabecera::Quitar {
                    remove_character = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::CharacterController, accion_character);
                }
                if remove_character {
                    fn quitar_character(ent: &mut EntityData) {
                        ent.character = None;
                        ent.components.retain(|c| c != "CharacterController");
                    }
                    quitar_character(&mut *entity);
                    if es_multi {
                        if let Some(ref mut multi) = multi_entities {
                            for ent in multi.iter_mut() {
                                quitar_character(ent);
                            }
                        }
                    }
                }

                                // ==========================================
                // 5. COMPONENTE SCRIPT C# (.NET CORECLR)
                // ==========================================
                let es_multi_script = es_multi
                    && entity.script.is_some()
                    && multi_entities.as_ref().is_some_and(|otras| otras.iter().all(|e| e.script.is_some()));

                if es_multi_script {
                    let mut accion_script = AccionCabecera::Nada;
                    let mut remove_script = false;

                    let nombre_comun = multi_entities.as_ref().is_some_and(|otras| {
                        entity.script.as_ref().is_some_and(|prim| {
                            otras.iter().all(|e| e.script.as_deref() == Some(prim.as_str()))
                        })
                    });
                    let mut nombre_script = if nombre_comun {
                        entity.script.clone().unwrap_or_default()
                    } else {
                        "—".to_string()
                    };
                    let nombre_script_inicial = nombre_script.clone();

                    let todas_script_data = entity.script_data.is_some()
                        && multi_entities.as_ref().is_some_and(|otras| otras.iter().all(|e| e.script_data.is_some()));

                    let mut move_speed = entity.script_data.as_ref().map(|d| d.move_speed).unwrap_or(0.0);
                    let mut jump_velocity = entity.script_data.as_ref().map(|d| d.jump_velocity).unwrap_or(0.0);
                    let mut auto_demo = entity.script_data.as_ref().map(|d| d.auto_demo).unwrap_or(false);

                    let (move_speed_mixto, jump_velocity_mixto, auto_demo_mixto) = if todas_script_data {
                        if let (Some(prim), Some(otras)) = (entity.script_data.as_ref(), multi_entities.as_ref()) {
                            (
                                otras.iter().any(|e| e.script_data.as_ref().is_some_and(|d| d.move_speed.to_bits() != prim.move_speed.to_bits())),
                                otras.iter().any(|e| e.script_data.as_ref().is_some_and(|d| d.jump_velocity.to_bits() != prim.jump_velocity.to_bits())),
                                otras.iter().any(|e| e.script_data.as_ref().is_some_and(|d| d.auto_demo != prim.auto_demo)),
                            )
                        } else {
                            (false, false, false)
                        }
                    } else {
                        (false, false, false)
                    };

                    let mut cambio_move_speed = false;
                    let mut cambio_jump_velocity = false;
                    let mut cambio_auto_demo = false;
                    let mut cambio_campos_script = false;
                    let mut metodo_contexto: Option<String> = None;
                    let mut abrir_ayuda: Option<String> = None;
                    let desc_script = self.descriptores_script.get(&nombre_script).cloned();

                    seccion_componente_ext(ui, "script", "§ Script", TipoComponente::Script, true, self.portapapeles.as_ref(), &mut accion_script, desc_script.as_ref().map(|d| d.context_menu.as_slice()).unwrap_or(&[]), &mut metodo_contexto, |ui| {
                        egui::Grid::new(format!("script_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Script:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut nombre_script),
                                );
                                ui.end_row();
                            });
                        
                        if todas_script_data {
                            ui.label(RichText::new("Variables Públicas").strong().color(Color32::from_rgb(255, 220, 100)));
                        
                            egui::Grid::new(format!("script_vars_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Move Speed:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if move_speed_mixto { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut move_speed).speed(0.1).range(0.5..=25.0).suffix(" m/s")).changed() {
                                            cambio_move_speed = true;
                                        }
                                        if move_speed_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                        
                                    etiqueta_fija(ui, "Jump Velocity:");
                                    ui.horizontal(|ui| {
                                        let ancho = ui.available_width() - if jump_velocity_mixto { 36.0 } else { 0.0 };
                                        if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), DragValue::new(&mut jump_velocity).speed(0.1).range(1.0..=30.0).suffix(" m/s")).changed() {
                                            cambio_jump_velocity = true;
                                        }
                                        if jump_velocity_mixto {
                                            ui.label("—");
                                        }
                                    });
                                    ui.end_row();
                                });
                        
                            let etiqueta_auto_demo = if auto_demo_mixto {
                                "AutoDemo (Simulación Guiada) (mixto)"
                            } else {
                                "AutoDemo (Simulación Guiada)"
                            };
                            if ui.checkbox(&mut auto_demo, etiqueta_auto_demo).changed() {
                                cambio_auto_demo = true;
                            }
                        }
                        
                        // Campos serializados reales de la clase (con
                        // sus atributos), si el huésped la describió.
                        if let Some(desc) = &desc_script {
                            if todas_script_data {
                                let modelo = entity.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default();
                                asegurar_componentes_requeridos(entity, &modelo, &desc.require_component);
                                if let Some(url) = &desc.help_url {
                                    if ui.small_button("❓ Ayuda del componente").on_hover_text(url).clicked() {
                                        abrir_ayuda = Some(url.clone());
                                    }
                                }
                                ui.label(RichText::new("Campos del script").strong().color(Color32::from_rgb(255, 220, 100)));
                                if let Some(datos) = entity.script_data.as_mut() {
                                    if crate::panels::script_fields::pintar_campos(ui, &desc.fields, &mut datos.campos, &format!("script_multi_{}", entity.id)) {
                                        cambio_campos_script = true;
                                    }
                                }
                            }
                        }
                        
                        
                    });

                    if let Some(metodo) = metodo_contexto {
                        self.pending_context_menu = Some((entity.id, metodo));
                    }
                    if let Some(url) = abrir_ayuda {
                        self.pending_abrir_url = Some(url);
                    }
                    if cambio_campos_script {
                        if let (Some(prim), Some(otras)) = (entity.script_data.as_ref(), multi_entities.as_mut()) {
                            let mapa = prim.campos.clone();
                            for e in otras.iter_mut() {
                                if let Some(d) = e.script_data.as_mut() {
                                    d.campos = mapa.clone();
                                }
                            }
                        }
                    }

                    if accion_script == AccionCabecera::Quitar {
                        remove_script = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::Script, accion_script);
                    }

                    if remove_script {
                        entity.set_scripts(Vec::new());
                        entity.components.retain(|c| c != "Script");
                        if let Some(otras) = multi_entities.as_mut() {
                            for e in otras.iter_mut() {
                                e.script = None;
                                e.script_data = None;
                                e.components.retain(|c| c != "Script");
                            }
                        }
                    } else {
                        if nombre_script != nombre_script_inicial {
                            entity.script = Some(nombre_script.clone());
                            if let Some(otras) = multi_entities.as_mut() {
                                for e in otras.iter_mut() {
                                    e.script = Some(nombre_script.clone());
                                }
                            }
                        }

                        let cambio_script_data = cambio_move_speed || cambio_jump_velocity || cambio_auto_demo;
                        if cambio_script_data {
                            if let Some(d) = entity.script_data.as_mut() {
                                if cambio_move_speed {
                                    d.move_speed = move_speed;
                                }
                                if cambio_jump_velocity {
                                    d.jump_velocity = jump_velocity;
                                }
                                if cambio_auto_demo {
                                    d.auto_demo = auto_demo;
                                }
                            }
                            if let Some(otras) = multi_entities.as_mut() {
                                for e in otras.iter_mut() {
                                    if let Some(d) = e.script_data.as_mut() {
                                        if cambio_move_speed {
                                            d.move_speed = move_speed;
                                        }
                                        if cambio_jump_velocity {
                                            d.jump_velocity = jump_velocity;
                                        }
                                        if cambio_auto_demo {
                                            d.auto_demo = auto_demo;
                                        }
                                    }
                                }
                            }
                            if let Some(d) = entity.script_data.as_ref() {
                                glass_scripting::set_script_params(glass_scripting::ScriptParamsFfi {
                                    move_speed: d.move_speed,
                                    jump_velocity: d.jump_velocity,
                                    auto_demo: d.auto_demo as u8,
                                });
                            }
                        }
                    }
                } else if !es_multi {
                    let mut accion_script = AccionCabecera::Nada;
                    let mut remove_script = false;
                    let mut metodo_contexto: Option<String> = None;
                    let mut abrir_ayuda: Option<String> = None;
                    let desc_script = entity
                        .script
                        .as_deref()
                        .and_then(|nombre| self.descriptores_script.get(nombre))
                        .cloned();
                    // Multi-script: los demás scripts de la entidad,
                    // visibles en su tarjeta (el primero se edita abajo).
                    let clases_todas = entity.script_classes();
                    if clases_todas.len() > 1 {
                        ui.label(format!(
                            "§ {} scripts: {}",
                            clases_todas.len(),
                            clases_todas.join(", ")
                        ));
                    }
                    if let Some(ref mut script_name) = entity.script {
                        seccion_componente_ext(ui, "script", "§ Script", TipoComponente::Script, true, self.portapapeles.as_ref(), &mut accion_script, desc_script.as_ref().map(|d| d.context_menu.as_slice()).unwrap_or(&[]), &mut metodo_contexto, |ui| {
                            egui::Grid::new(format!("script_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Script:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        egui::TextEdit::singleline(script_name),
                                    );
                                    ui.end_row();
                                });
                            
                            if let Some(ref mut script_data) = entity.script_data {
                                ui.label(RichText::new("Variables Públicas").strong().color(Color32::from_rgb(255, 220, 100)));
                            
                                egui::Grid::new(format!("script_vars_grid_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                        etiqueta_fija(ui, "Move Speed:");
                                        if ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut script_data.move_speed).speed(0.1).range(0.5..=25.0).suffix(" m/s"),
                                        ).changed() {
                                            glass_scripting::set_script_params(glass_scripting::ScriptParamsFfi {
                                                move_speed: script_data.move_speed,
                                                jump_velocity: script_data.jump_velocity,
                                                auto_demo: script_data.auto_demo as u8,
                                            });
                                        }
                                        ui.end_row();
                            
                                        etiqueta_fija(ui, "Jump Velocity:");
                                        if ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut script_data.jump_velocity).speed(0.1).range(1.0..=30.0).suffix(" m/s"),
                                        ).changed() {
                                            glass_scripting::set_script_params(glass_scripting::ScriptParamsFfi {
                                                move_speed: script_data.move_speed,
                                                jump_velocity: script_data.jump_velocity,
                                                auto_demo: script_data.auto_demo as u8,
                                            });
                                        }
                                        ui.end_row();
                                    });
                            
                                if ui.checkbox(&mut script_data.auto_demo, "AutoDemo (Simulación Guiada)").changed() {
                                    glass_scripting::set_script_params(glass_scripting::ScriptParamsFfi {
                                        move_speed: script_data.move_speed,
                                        jump_velocity: script_data.jump_velocity,
                                        auto_demo: script_data.auto_demo as u8,
                                    });
                                }
                            }
                            
                            // Campos serializados reales de la clase
                            // (con sus atributos), si el huésped la
                            // describió: se pintan sobre script_data.
                            // ([RequireComponent] se asegura tras la
                            // sección: aquí `entity` va prestada a
                            // trozos por el nombre del script.)
                            if let Some(desc) = &desc_script {
                                if let Some(url) = &desc.help_url {
                                    if ui.small_button("❓ Ayuda del componente").on_hover_text(url).clicked() {
                                        abrir_ayuda = Some(url.clone());
                                    }
                                }
                                if entity.script_data.is_none() {
                                    entity.script_data = Some(ScriptComponentData::default());
                                }
                                if let Some(datos) = entity.script_data.as_mut() {
                                    ui.label(RichText::new("Campos del script").strong().color(Color32::from_rgb(255, 220, 100)));
                                    crate::panels::script_fields::pintar_campos(ui, &desc.fields, &mut datos.campos, &format!("script_{}", entity.id));
                                }
                            }
                            
                                
                        });
                    }
                    if let Some(metodo) = metodo_contexto {
                        self.pending_context_menu = Some((entity.id, metodo));
                    }
                    if let Some(url) = abrir_ayuda {
                        self.pending_abrir_url = Some(url);
                    }
                    // [RequireComponent]: con la sección ya pintada la
                    // entidad está libre; se aseguran los componentes
                    // que la clase exige.
                    if let Some(desc) = &desc_script {
                        let modelo = entity.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default();
                        asegurar_componentes_requeridos(entity, &modelo, &desc.require_component);
                    }
                    if accion_script == AccionCabecera::Quitar {
                        remove_script = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::Script, accion_script);
                    }
                    if remove_script {
                        entity.set_scripts(Vec::new());
                        entity.components.retain(|c| c != "Script");
                    }
                }

                                // ==========================================
                // 6. COMPONENTE AUDIOSOURCE (KIRA 2D/3D)
                // ==========================================
                let es_multi_audio = es_multi
                    && entity.audio.is_some()
                    && multi_entities.as_ref().is_some_and(|otras| otras.iter().all(|e| e.audio.is_some()));

                if es_multi_audio {
                    let mut accion_audio = AccionCabecera::Nada;
                    let mut remove_audio = false;
                    let entity_id = entity.id;

                    let clip_comun = multi_entities.as_ref().is_some_and(|otras| {
                        entity.audio.as_ref().is_some_and(|prim| {
                            otras.iter().all(|e| e.audio.as_ref().is_some_and(|a| a.clip_name.as_str() == prim.clip_name.as_str()))
                        })
                    });
                    let mut clip_name = if clip_comun {
                        entity.audio.as_ref().map(|a| a.clip_name.clone()).unwrap_or_default()
                    } else {
                        "—".to_string()
                    };
                    let clip_name_inicial = clip_name.clone();

                    let mut volumen = entity.audio.as_ref().map(|a| a.volume).unwrap_or(0.0);
                    let mut pitch = entity.audio.as_ref().map(|a| a.pitch).unwrap_or(0.0);

                    let (volumen_mixto, pitch_mixto) = if let (Some(prim), Some(otras)) = (entity.audio.as_ref(), multi_entities.as_ref()) {
                        (
                            otras.iter().any(|e| e.audio.as_ref().is_some_and(|a| a.volume.to_bits() != prim.volume.to_bits())),
                            otras.iter().any(|e| e.audio.as_ref().is_some_and(|a| a.pitch.to_bits() != prim.pitch.to_bits())),
                        )
                    } else {
                        (false, false)
                    };

                    let mut cambio_volumen = false;
                    let mut cambio_pitch = false;
                    let mut probar_audio = false;

                    seccion_componente(ui, "audio", "♫ AudioSource", TipoComponente::AudioSource, true, self.portapapeles.as_ref(), &mut accion_audio, |ui| {
                        egui::Grid::new(format!("audio_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Audio Clip:");
                                egui::ComboBox::from_id_salt(format!("audio_clip_{}", entity_id))
                                    .selected_text(&clip_name)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut clip_name, "beep_440".into(), "beep_440 (Tono grave 440 Hz)");
                                        ui.selectable_value(&mut clip_name, "beep_880".into(), "beep_880 (Tono agudo 880 Hz)");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Volumen:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if volumen_mixto { 16.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), Slider::new(&mut volumen, 0.0..=1.0)).changed() {
                                        cambio_volumen = true;
                                    }
                                    if volumen_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Pitch:");
                                ui.horizontal(|ui| {
                                    let ancho = ui.available_width() - if pitch_mixto { 16.0 } else { 0.0 };
                                    if ui.add_sized(egui::vec2(ancho, ui.spacing().interact_size.y), Slider::new(&mut pitch, 0.1..=3.0)).changed() {
                                        cambio_pitch = true;
                                    }
                                    if pitch_mixto {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            });
                        
                        ui.horizontal(|ui| {
                            if ui.button("▶ Probar Audio (Preescucha)").clicked() {
                                probar_audio = true;
                            }
                        });
                    });

                    if accion_audio == AccionCabecera::Quitar {
                        remove_audio = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::AudioSource, accion_audio);
                    }

                    if remove_audio {
                        entity.audio = None;
                        entity.components.retain(|c| c != "AudioSource");
                        if let Some(otras) = multi_entities.as_mut() {
                            for e in otras.iter_mut() {
                                e.audio = None;
                                e.components.retain(|c| c != "AudioSource");
                            }
                        }
                    } else {
                        if clip_name != clip_name_inicial {
                            if let Some(audio) = entity.audio.as_mut() {
                                audio.clip_name = clip_name.clone();
                            }
                            if let Some(otras) = multi_entities.as_mut() {
                                for e in otras.iter_mut() {
                                    if let Some(audio) = e.audio.as_mut() {
                                        audio.clip_name = clip_name.clone();
                                    }
                                }
                            }
                        }

                        if cambio_volumen {
                            if let Some(audio) = entity.audio.as_mut() {
                                audio.volume = volumen;
                            }
                            if let Some(otras) = multi_entities.as_mut() {
                                for e in otras.iter_mut() {
                                    if let Some(audio) = e.audio.as_mut() {
                                        audio.volume = volumen;
                                    }
                                }
                            }
                        }

                        if cambio_pitch {
                            if let Some(audio) = entity.audio.as_mut() {
                                audio.pitch = pitch;
                            }
                            if let Some(otras) = multi_entities.as_mut() {
                                for e in otras.iter_mut() {
                                    if let Some(audio) = e.audio.as_mut() {
                                        audio.pitch = pitch;
                                    }
                                }
                            }
                        }

                        if probar_audio {
                            if let Some(audio) = entity.audio.as_ref() {
                                if let Some(audio_sys) = glass_audio::get_global_audio_system() {
                                    audio_sys.play_2d(&audio.clip_name, audio.volume, audio.pitch, false);
                                }
                            }
                        }
                    }
                } else if !es_multi {
                    let mut accion_audio = AccionCabecera::Nada;
                    let mut remove_audio = false;
                    if let Some(ref mut audio) = entity.audio {
                        seccion_componente(ui, "audio", "♫ AudioSource", TipoComponente::AudioSource, true, self.portapapeles.as_ref(), &mut accion_audio, |ui| {
                            egui::Grid::new(format!("audio_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Audio Clip:");
                                    egui::ComboBox::from_id_salt(format!("audio_clip_{}", entity.id))
                                        .selected_text(&audio.clip_name)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut audio.clip_name, "beep_440".into(), "beep_440 (Tono grave 440 Hz)");
                                            ui.selectable_value(&mut audio.clip_name, "beep_880".into(), "beep_880 (Tono agudo 880 Hz)");
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Volumen:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        Slider::new(&mut audio.volume, 0.0..=1.0),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Pitch:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        Slider::new(&mut audio.pitch, 0.1..=3.0),
                                    );
                                    ui.end_row();
                                });
                            
                            ui.horizontal(|ui| {
                                if ui.button("▶ Probar Audio (Preescucha)").clicked() {
                                    if let Some(audio_sys) = glass_audio::get_global_audio_system() {
                                        audio_sys.play_2d(&audio.clip_name, audio.volume, audio.pitch, false);
                                    }
                                }
                            });
                        });
                    }
                    if accion_audio == AccionCabecera::Quitar {
                        remove_audio = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::AudioSource, accion_audio);
                    }
                    if remove_audio {
                        entity.audio = None;
                        entity.components.retain(|c| c != "AudioSource");
                    }
                }

                // ==========================================
                // 6.5. COMPONENTES DE UI (CANVAS, RECTTRANSFORM, TEXT, BUTTON)
                // ==========================================
                // Estilo CSS efectivo del nodo (V4a): la derivación toma el
                // style_extra efectivo, en el orden Imagen > Texto > Botón
                // (derivacion.rs): manda el primer CSS NO VACÍO; si
                // ninguno trae CSS, el editor lo muestra el primer
                // componente presente (comportamiento anterior). Sin esto,
                // un Botón+Texto con el CSS vacío en el Texto dejaba el
                // `:hover` del Botón fuera del editor y de la cascada.
                // Los campos de componente que el estilo pisa se muestran
                // desactivados con la marca «controlado por estilo».
                let estilos_candidatos: [(&str, Option<String>); 4] = [
                    ("Image", entity.ui_image.as_ref().map(|i| i.style_extra.clone())),
                    ("RawImage", entity.ui_raw_image.as_ref().map(|r| r.style_extra.clone())),
                    ("Text", entity.ui_text.as_ref().map(|t| t.style_extra.clone())),
                    ("Button", entity.ui_button.as_ref().map(|b| b.style_extra.clone())),
                ];
                let css_efectivo = estilos_candidatos
                    .iter()
                    .find_map(|(_, css)| css.as_ref().filter(|c| !c.is_empty()).cloned())
                    .or_else(|| estilos_candidatos.iter().find_map(|(_, css)| css.clone()));
                let estilos_efectivos: StyleProps = css_efectivo
                    .as_deref()
                    .map(|css| parsear_estilo_extra(css).base)
                    .unwrap_or_default();
                // Componente que posee el estilo efectivo (mismo orden que
                // la derivación): su sección muestra el editor CSS; las
                // demás solo una nota.
                let dueno_estilo: &str = estilos_candidatos
                    .iter()
                    .find(|(_, css)| css.as_ref().is_some_and(|c| !c.is_empty()))
                    .map(|(dueno, _)| *dueno)
                    .unwrap_or_else(|| {
                        estilos_candidatos
                            .iter()
                            .find(|(_, css)| css.is_some())
                            .map(|(dueno, _)| *dueno)
                            .unwrap_or("")
                    });

                                let mut accion_canvas = AccionCabecera::Nada;
                let mut remove_canvas = false;
                let mostrar_canvas = if es_multi {
                    entity.canvas.is_some() && multi_entities.as_ref().is_none_or(|v| v.iter().all(|e| e.canvas.is_some()))
                } else {
                    entity.canvas.is_some()
                };
                if mostrar_canvas {
                    if let Some(ref mut canvas) = entity.canvas {
                        seccion_componente(ui, "canvas", "▦ Canvas", TipoComponente::Canvas, true, self.portapapeles.as_ref(), &mut accion_canvas, |ui| {
                            if es_multi {
                                // Calcular valores comunes
                                let mut render_mode_comun = Some(canvas.render_mode.clone());
                                let mut sorting_order_comun = Some(canvas.sorting_order);
                                let mut camera_comun = Some(canvas.camera);
                                let mut plane_distance_comun = Some(canvas.plane_distance);
                                let mut ref_res_x_comun = Some(canvas.reference_resolution[0]);
                                let mut ref_res_y_comun = Some(canvas.reference_resolution[1]);

                                if let Some(ref multis) = multi_entities {
                                    for e in multis.iter() {
                                        if let Some(c) = e.canvas.as_ref() {
                                            if let Some(ref v) = render_mode_comun {
                                                if c.render_mode != *v { render_mode_comun = None; }
                                            }
                                            if let Some(v) = sorting_order_comun {
                                                if c.sorting_order != v { sorting_order_comun = None; }
                                            }
                                            if let Some(v) = camera_comun {
                                                if c.camera != v { camera_comun = None; }
                                            }
                                            if let Some(v) = plane_distance_comun {
                                                if c.plane_distance != v { plane_distance_comun = None; }
                                            }
                                            if let Some(v) = ref_res_x_comun {
                                                if c.reference_resolution[0] != v { ref_res_x_comun = None; }
                                            }
                                            if let Some(v) = ref_res_y_comun {
                                                if c.reference_resolution[1] != v { ref_res_y_comun = None; }
                                            }
                                        }
                                    }
                                }

                                let modo_para_avisos = render_mode_comun.clone().unwrap_or_else(|| canvas.render_mode.clone());
                                egui::Grid::new(format!("canvas_grid_multi_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .show(ui, |ui| {
                                    etiqueta_fija(ui, "Modo de Render:");
                                    let mixed = render_mode_comun.is_none();
                                    let mut modo_editado = render_mode_comun.clone().unwrap_or_else(|| canvas.render_mode.clone());
                                    let mut modo_cambiado = false;
                                    egui::ComboBox::from_id_salt(format!("canvas_render_mode_multi_{}", entity.id))
                                        .selected_text(if mixed { "—".to_string() } else { modo_editado.clone() })
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_value(&mut modo_editado, MODO_OVERLAY.into(), "Screen Space - Overlay").clicked() {
                                                modo_cambiado = true;
                                            }
                                            if ui.selectable_value(&mut modo_editado, MODO_CAMERA.into(), "Screen Space - Camera").clicked() {
                                                modo_cambiado = true;
                                            }
                                            if ui.selectable_value(&mut modo_editado, MODO_WORLD.into(), "World Space").clicked() {
                                                modo_cambiado = true;
                                            }
                                        });
                                    if modo_cambiado {
                                        if let Some(ref mut multis) = multi_entities {
                                            for e in multis.iter_mut() {
                                                if let Some(ref mut c) = e.canvas {
                                                    c.render_mode = modo_editado.clone();
                                                }
                                            }
                                        }
                                        canvas.render_mode = modo_editado.clone();
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Orden:");
                                    let mixed = sorting_order_comun.is_none();
                                    let mut orden_editado = sorting_order_comun.unwrap_or(canvas.sorting_order);
                                    let response = ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut orden_editado)
                                        .prefix(if mixed { "— " } else { "" }))
                                        .on_hover_text("A igualdad de orden manda la distancia a la cámara (Camera/World); a igualdad de distancia, el orden de la jerarquía. El coplanar se rompe por orden, no por geometría.");
                                    if response.changed() {
                                        if let Some(ref mut multis) = multi_entities {
                                            for e in multis.iter_mut() {
                                                if let Some(ref mut c) = e.canvas {
                                                    c.sorting_order = orden_editado;
                                                }
                                            }
                                        }
                                        canvas.sorting_order = orden_editado;
                                    }
                                    ui.end_row();
                                    if modo_para_avisos == MODO_CAMERA {
                                        etiqueta_fija(ui, "Cámara:");
                                        let mixed = camera_comun.is_none();
                                        let mut camara_editada = camera_comun.unwrap_or(canvas.camera);
                                        let texto_actual = if mixed {
                                            "—".to_string()
                                        } else {
                                            camara_editada
                                                .and_then(|id| {
                                                    camaras_escena
                                                        .iter()
                                                        .find(|(cid, _, _)| *cid == id)
                                                        .map(|(_, nombre, _)| nombre.clone())
                                                })
                                                .unwrap_or_else(|| "(Cámara de la vista)".to_string())
                                        };
                                        let mut camara_cambiada = false;
                                        egui::ComboBox::from_id_salt(format!("canvas_camera_multi_{}", entity.id))
                                            .selected_text(texto_actual)
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                if ui.selectable_value(&mut camara_editada, None, "(Cámara de la vista)").clicked() {
                                                    camara_cambiada = true;
                                                }
                                                for (id, nombre, _) in &camaras_escena {
                                                    if ui.selectable_value(&mut camara_editada, Some(*id), nombre).clicked() {
                                                        camara_cambiada = true;
                                                    }
                                                }
                                            });
                                        if camara_cambiada {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut c) = e.canvas {
                                                        c.camera = camara_editada;
                                                    }
                                                }
                                            }
                                            canvas.camera = camara_editada;
                                        }
                                        ui.end_row();
                                        // Distancia fija: casilla en una fila y valor en la siguiente (juntas no caben en 144 px).
                                        let mixed_distancia = plane_distance_comun.is_none();
                                        let mut distancia_fija_editada = plane_distance_comun.map(|opt| opt.is_some()).unwrap_or_else(|| canvas.plane_distance.is_some());
                                        let valor_comun = plane_distance_comun.and_then(|opt| opt);
                                        etiqueta_fija(ui, "Distancia fija:");
                                        let checkbox_response = ui.horizontal(|ui| {
                                            let r = ui.checkbox(&mut distancia_fija_editada, "");
                                            if mixed_distancia {
                                                ui.label("—");
                                            }
                                            r
                                        }).inner;
                                        if checkbox_response.changed() {
                                            if distancia_fija_editada {
                                                let fov_elegido = canvas.camera.and_then(|id| camaras_escena.iter().find(|(cid, _, _)| *cid == id).map(|(_, _, fov)| *fov)).unwrap_or(60.0);
                                                let derivada = (canvas.reference_resolution[1] / 2.0) / (fov_elegido.to_radians() / 2.0).tan();
                                                canvas.plane_distance = Some(derivada);
                                                if let Some(ref mut multis) = multi_entities {
                                                    for e in multis.iter_mut() {
                                                        if let Some(ref mut c) = e.canvas {
                                                            let fov = c.camera.and_then(|id| camaras_escena.iter().find(|(cid, _, _)| *cid == id).map(|(_, _, fov)| *fov)).unwrap_or(60.0);
                                                            let d = (c.reference_resolution[1] / 2.0) / (fov.to_radians() / 2.0).tan();
                                                            c.plane_distance = Some(d);
                                                        }
                                                    }
                                                }
                                            } else {
                                                canvas.plane_distance = None;
                                                if let Some(ref mut multis) = multi_entities {
                                                    for e in multis.iter_mut() {
                                                        if let Some(ref mut c) = e.canvas {
                                                            c.plane_distance = None;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "");
                                        ui.horizontal(|ui| {
                                            if let Some(d) = valor_comun {
                                                let mut d_editada = d;
                                                let resp = ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut d_editada).prefix("d: ").speed(0.1));
                                                if resp.changed() {
                                                    if let Some(ref mut multis) = multi_entities {
                                                        for e in multis.iter_mut() {
                                                            if let Some(ref mut c) = e.canvas {
                                                                c.plane_distance = Some(d_editada);
                                                            }
                                                        }
                                                    }
                                                    canvas.plane_distance = Some(d_editada);
                                                }
                                            } else if mixed_distancia {
                                                let mut d_editada = canvas.plane_distance.unwrap_or(0.0);
                                                let resp = ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut d_editada).prefix("— d: ").speed(0.1));
                                                if resp.changed() {
                                                    if let Some(ref mut multis) = multi_entities {
                                                        for e in multis.iter_mut() {
                                                            if let Some(ref mut c) = e.canvas {
                                                                c.plane_distance = Some(d_editada);
                                                            }
                                                        }
                                                    }
                                                    canvas.plane_distance = Some(d_editada);
                                                }
                                            } else {
                                                let fov_elegido = canvas.camera.and_then(|id| camaras_escena.iter().find(|(cid, _, _)| *cid == id).map(|(_, _, fov)| *fov)).unwrap_or(60.0);
                                                let derivada = (canvas.reference_resolution[1] / 2.0) / (fov_elegido.to_radians() / 2.0).tan();
                                                ui.label(format!("derivada ({derivada:.1})"));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                    etiqueta_fija(ui, "Resolución Ref:");
                                    let en_world = modo_para_avisos == MODO_WORLD;
                                    let mixed_x = ref_res_x_comun.is_none();
                                    let mixed_y = ref_res_y_comun.is_none();
                                    let mut w = ref_res_x_comun.unwrap_or(canvas.reference_resolution[0]);
                                    let mut h = ref_res_y_comun.unwrap_or(canvas.reference_resolution[1]);
                                    let (resp_w, resp_h) = ui.add_enabled_ui(!en_world, |ui| {
                                        ui.horizontal(|ui| {
                                            let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                            let r_w = ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut w).prefix(if mixed_x { "— W: " } else { "W: " }));
                                            let r_h = ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut h).prefix(if mixed_y { "— H: " } else { "H: " }));
                                            (r_w, r_h)
                                        }).inner
                                    }).inner;
                                    if resp_w.changed() || resp_h.changed() {
                                        if let Some(ref mut multis) = multi_entities {
                                            for e in multis.iter_mut() {
                                                if let Some(ref mut c) = e.canvas {
                                                    c.reference_resolution[0] = w;
                                                    c.reference_resolution[1] = h;
                                                }
                                            }
                                        }
                                        canvas.reference_resolution[0] = w;
                                        canvas.reference_resolution[1] = h;
                                    }
                                    ui.end_row();
                                    });
                                if canvas_sin_set.contains(&entity.id) {
                                    ui.label(egui::RichText::new(
                                        "⚠ Sin set de canvas libre o RT no creada: no se pinta.",
                                    ).color(egui::Color32::YELLOW));
                                }
                                if modo_para_avisos == MODO_CAMERA && canvas_sin_camara {
                                    ui.label(egui::RichText::new(
                                        "⚠ Sin cámara válida: se pinta como Overlay (ver log).",
                                    ).color(egui::Color32::YELLOW));
                                }
                                if modo_para_avisos == MODO_WORLD {
                                    ui.label(egui::RichText::new(
                                        "⚠ En World Space el tamaño lo fija el rect (size_delta) y la escala del Transform; la Resolución de referencia no afecta al tamaño en el mundo.",
                                    ).color(egui::Color32::YELLOW));
                                }
                            } else {
                                // Ruta single: código original intacto
                                egui::Grid::new(format!("canvas_grid_single_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .show(ui, |ui| {
                                    etiqueta_fija(ui, "Modo de Render:");
                                    egui::ComboBox::from_id_salt(format!("canvas_render_mode_{}", entity.id))
                                        .selected_text(&canvas.render_mode)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut canvas.render_mode, MODO_OVERLAY.into(), "Screen Space - Overlay");
                                            ui.selectable_value(&mut canvas.render_mode, MODO_CAMERA.into(), "Screen Space - Camera");
                                            ui.selectable_value(&mut canvas.render_mode, MODO_WORLD.into(), "World Space");
                                        });
                                    ui.end_row();
                                    // P4 (V7): orden de dibujo entre canvases
                                    // (D7): a mayor sorting_order, más encima.
                                    // A igualdad de orden manda la distancia a
                                    // la cámara (Camera/World); a igualdad de
                                    // distancia, el
                                    // orden de la jerarquía. El coplanar se rompe
                                    // por orden, no por geometría.
                                    etiqueta_fija(ui, "Orden:");
                                    ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut canvas.sorting_order))
                                        .on_hover_text("A igualdad de orden manda la distancia a la cámara (Camera/World); a igualdad de distancia, el orden de la jerarquía. El coplanar se rompe por orden, no por geometría.");
                                    ui.end_row();
                                    // P3 (V7): Q11 retiró — World ya pinta como
                                    // quad en la vista de juego. Ningún modo
                                    // muestra ya el aviso de «sin efecto».
                                    // P2: campos de Camera (solo en ese modo).
                                    if canvas.render_mode == MODO_CAMERA {
                                        // P2b (V7): aviso de fallback si no hay
                                        // cámara válida (el canvas se pinta como
                                        // Overlay; el detalle está en el log).
                                        etiqueta_fija(ui, "Cámara:");
                                        let texto_actual = canvas
                                            .camera
                                            .and_then(|id| {
                                                camaras_escena
                                                    .iter()
                                                    .find(|(cid, _, _)| *cid == id)
                                                    .map(|(_, nombre, _)| nombre.clone())
                                            })
                                            .unwrap_or_else(|| "(Cámara de la vista)".to_string());
                                        egui::ComboBox::from_id_salt(format!("canvas_camera_{}", entity.id))
                                            .selected_text(texto_actual)
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(
                                                    &mut canvas.camera,
                                                    None,
                                                    "(Cámara de la vista)",
                                                );
                                                for (id, nombre, _) in &camaras_escena {
                                                    ui.selectable_value(
                                                        &mut canvas.camera,
                                                        Some(*id),
                                                        nombre,
                                                    );
                                                }
                                            });
                                        ui.end_row();
                                        // La distancia derivada con la altura de
                                        // referencia y el fov de la cámara elegida:
                                        // al activar la fija, el canvas conserva
                                        // su tamaño en pantalla.
                                        let fov_elegido = canvas
                                            .camera
                                            .and_then(|id| {
                                                camaras_escena
                                                    .iter()
                                                    .find(|(cid, _, _)| *cid == id)
                                                    .map(|(_, _, fov)| *fov)
                                            })
                                            .unwrap_or(60.0);
                                        let derivada = (canvas.reference_resolution[1] / 2.0)
                                            / (fov_elegido.to_radians() / 2.0).tan();
                                        etiqueta_fija(ui, "Distancia fija:");
                                        let mut distancia_fija = canvas.plane_distance.is_some();
                                        if ui.checkbox(&mut distancia_fija, "").changed() {
                                            canvas.plane_distance =
                                                if distancia_fija { Some(derivada) } else { None };
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "");
                                        ui.horizontal(|ui| {
                                            if let Some(d) = canvas.plane_distance.as_mut() {
                                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(d).prefix("d: ").speed(0.1));
                                            } else {
                                                ui.label(format!("derivada ({derivada:.1})"));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                    // P3 (V7, D8): en World Space el tamaño lo
                                    // fijan el rect (size_delta) y la escala del
                                    // Transform; la Resolución de referencia no
                                    // afecta al tamaño en el mundo — queda
                                    // deshabilitada, con aviso visible.
                                    etiqueta_fija(ui, "Resolución Ref:");
                                    let en_world = canvas.render_mode == MODO_WORLD;
                                    // Los DragValue escriben directos en canvas.reference_resolution: no hace falta changed().
                                    ui.add_enabled_ui(!en_world, |ui| {
                                        ui.horizontal(|ui| {
                                            let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                            ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut canvas.reference_resolution[0]).prefix("W: "));
                                            ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut canvas.reference_resolution[1]).prefix("H: "));
                                        }).inner
                                    });
                                    ui.end_row();
                                    });
                                if canvas_sin_set.contains(&entity.id) {
                                    ui.label(egui::RichText::new(
                                        "⚠ Sin set de canvas libre o RT no creada: no se pinta.",
                                    ).color(egui::Color32::YELLOW));
                                }
                                // P3 (V7): Q11 retiró — World ya pinta como
                                // quad en la vista de juego. Ningún modo
                                // muestra ya el aviso de «sin efecto».
                                // P2: campos de Camera (solo en ese modo).
                                if canvas.render_mode == MODO_CAMERA && canvas_sin_camara {
                                    ui.label(egui::RichText::new(
                                        "⚠ Sin cámara válida: se pinta como Overlay (ver log).",
                                    ).color(egui::Color32::YELLOW));
                                }
                                if canvas.render_mode == MODO_WORLD {
                                    ui.label(egui::RichText::new(
                                        "⚠ En World Space el tamaño lo fija el rect (size_delta) y la escala del Transform; la Resolución de referencia no afecta al tamaño en el mundo.",
                                    ).color(egui::Color32::YELLOW));
                                }
                            }
                        });
                    }
                }
                if accion_canvas == AccionCabecera::Quitar {
                    remove_canvas = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Canvas, accion_canvas);
                }
                if remove_canvas {
                    entity.canvas = None;
                    entity.components.retain(|c| c != "Canvas");
                    if es_multi {
                        if let Some(ref mut multis) = multi_entities {
                            for e in multis.iter_mut() {
                                e.canvas = None;
                                e.components.retain(|c| c != "Canvas");
                            }
                        }
                    }
                }

                                let mut accion_rect = AccionCabecera::Nada;

                let mut remove_rect = false;
                let mostrar_rect = if es_multi {
                    entity.rect_transform.is_some() && multi_entities.as_ref().is_none_or(|v| v.iter().all(|e| e.rect_transform.is_some()))
                } else {
                    entity.rect_transform.is_some()
                };
                if mostrar_rect {
                    if let Some(ref mut rt) = entity.rect_transform {
                        seccion_componente(ui, "rect", "⊡ RectTransform", TipoComponente::RectTransform, true, self.portapapeles.as_ref(), &mut accion_rect, |ui| {
                            if let Some((col, fila, shift, alt)) =
                                boton_anchor_presets(ui, &format!("rect_{}", entity.id), rt)
                            {
                                aplicar_preset_anclas(rt, col, fila, shift, alt);
                                if let Some(ref mut multis) = multi_entities {
                                    for e in multis.iter_mut() {
                                        if let Some(ref mut r) = e.rect_transform {
                                            aplicar_preset_anclas(r, col, fila, shift, alt);
                                        }
                                    }
                                }
                            }
                            if es_multi {
                                // Calcular valores comunes
                                let mut anchored_pos_comun = Some(rt.anchored_position);
                                let mut size_delta_comun = Some(rt.size_delta);
                                let mut pivot_comun = Some(rt.pivot);
                                let mut anchor_min_comun = Some(rt.anchor_min);
                                let mut anchor_max_comun = Some(rt.anchor_max);

                                if let Some(ref multis) = multi_entities {
                                    for e in multis.iter() {
                                        if let Some(r) = e.rect_transform.as_ref() {
                                            if let Some(v) = anchored_pos_comun { if r.anchored_position != v { anchored_pos_comun = None; } }
                                            if let Some(v) = size_delta_comun { if r.size_delta != v { size_delta_comun = None; } }
                                            if let Some(v) = pivot_comun { if r.pivot != v { pivot_comun = None; } }
                                            if let Some(v) = anchor_min_comun { if r.anchor_min != v { anchor_min_comun = None; } }
                                            if let Some(v) = anchor_max_comun { if r.anchor_max != v { anchor_max_comun = None; } }
                                        }
                                    }
                                }

                                egui::Grid::new(format!("rect_transform_grid_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                        etiqueta_fija(ui, "Posición Anclada:");
                                        let mixed = anchored_pos_comun.is_none();
                                        let mut x = anchored_pos_comun.map(|v| v[0]).unwrap_or(rt.anchored_position[0]);
                                        let mut y = anchored_pos_comun.map(|v| v[1]).unwrap_or(rt.anchored_position[1]);
                                        let (resp_x, resp_y) = ui.columns(2, |cols| {
                                            (
                                                cols[0].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut x).speed(1.0).prefix(if mixed { "— X: " } else { "X: " }),
                                                    )
                                                }).inner,
                                                cols[1].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut y).speed(1.0).prefix(if mixed { "— Y: " } else { "Y: " }),
                                                    )
                                                }).inner,
                                            )
                                        });
                                        if resp_x.changed() || resp_y.changed() {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut r) = e.rect_transform {
                                                        r.anchored_position = [x, y];
                                                    }
                                                }
                                            }
                                            rt.anchored_position = [x, y];
                                        }
                                        ui.end_row();

                                        etiqueta_fija(ui, "Tamaño Delta:");
                                        let mixed = size_delta_comun.is_none();
                                        let mut w = size_delta_comun.map(|v| v[0]).unwrap_or(rt.size_delta[0]);
                                        let mut h = size_delta_comun.map(|v| v[1]).unwrap_or(rt.size_delta[1]);
                                        let (resp_w, resp_h) = ui.columns(2, |cols| {
                                            (
                                                cols[0].add_enabled_ui(estilos_efectivos.width.is_none(), |ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut w).speed(1.0).prefix(if mixed { "— W: " } else { "W: " }),
                                                    )
                                                }).inner,
                                                cols[1].add_enabled_ui(estilos_efectivos.height.is_none(), |ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut h).speed(1.0).prefix(if mixed { "— H: " } else { "H: " }),
                                                    )
                                                }).inner,
                                            )
                                        });
                                        if resp_w.changed() || resp_h.changed() {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut r) = e.rect_transform {
                                                        if estilos_efectivos.width.is_none() { r.size_delta[0] = w; }
                                                        if estilos_efectivos.height.is_none() { r.size_delta[1] = h; }
                                                    }
                                                }
                                            }
                                            if estilos_efectivos.width.is_none() { rt.size_delta[0] = w; }
                                            if estilos_efectivos.height.is_none() { rt.size_delta[1] = h; }
                                        }
                                        if estilos_efectivos.width.is_some() || estilos_efectivos.height.is_some() {
                                            ui.label(RichText::new("controlado por estilo").small().italics());
                                        }
                                        ui.end_row();

                                        etiqueta_fija(ui, "Pivote:");
                                        let mixed = pivot_comun.is_none();
                                        let mut x = pivot_comun.map(|v| v[0]).unwrap_or(rt.pivot[0]);
                                        let mut y = pivot_comun.map(|v| v[1]).unwrap_or(rt.pivot[1]);
                                        let (resp_x, resp_y) = ui.columns(2, |cols| {
                                            (
                                                cols[0].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut x).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— X: " } else { "X: " }),
                                                    )
                                                }).inner,
                                                cols[1].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut y).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— Y: " } else { "Y: " }),
                                                    )
                                                }).inner,
                                            )
                                        });
                                        if resp_x.changed() || resp_y.changed() {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut r) = e.rect_transform {
                                                        r.pivot = [x, y];
                                                    }
                                                }
                                            }
                                            rt.pivot = [x, y];
                                        }
                                        ui.end_row();

                                        etiqueta_fija(ui, "Ancla Mín:");
                                        let mixed = anchor_min_comun.is_none();
                                        let mut x = anchor_min_comun.map(|v| v[0]).unwrap_or(rt.anchor_min[0]);
                                        let mut y = anchor_min_comun.map(|v| v[1]).unwrap_or(rt.anchor_min[1]);
                                        let (resp_x, resp_y) = ui.columns(2, |cols| {
                                            (
                                                cols[0].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut x).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— X: " } else { "X: " }),
                                                    )
                                                }).inner,
                                                cols[1].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut y).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— Y: " } else { "Y: " }),
                                                    )
                                                }).inner,
                                            )
                                        });
                                        if resp_x.changed() || resp_y.changed() {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut r) = e.rect_transform {
                                                        r.anchor_min = [x, y];
                                                    }
                                                }
                                            }
                                            rt.anchor_min = [x, y];
                                        }
                                        ui.end_row();

                                        etiqueta_fija(ui, "Ancla Máx:");
                                        let mixed = anchor_max_comun.is_none();
                                        let mut x = anchor_max_comun.map(|v| v[0]).unwrap_or(rt.anchor_max[0]);
                                        let mut y = anchor_max_comun.map(|v| v[1]).unwrap_or(rt.anchor_max[1]);
                                        let (resp_x, resp_y) = ui.columns(2, |cols| {
                                            (
                                                cols[0].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut x).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— X: " } else { "X: " }),
                                                    )
                                                }).inner,
                                                cols[1].horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut y).speed(0.05).range(0.0..=1.0).prefix(if mixed { "— Y: " } else { "Y: " }),
                                                    )
                                                }).inner,
                                            )
                                        });
                                        if resp_x.changed() || resp_y.changed() {
                                            if let Some(ref mut multis) = multi_entities {
                                                for e in multis.iter_mut() {
                                                    if let Some(ref mut r) = e.rect_transform {
                                                        r.anchor_max = [x, y];
                                                    }
                                                }
                                            }
                                            rt.anchor_max = [x, y];
                                        }
                                        ui.end_row();
                                    });
                            } else {
                                // Ruta single: código original intacto
                                egui::Grid::new(format!("rect_transform_grid_{}", entity.id))
                                    .num_columns(2)
                                    .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                    .spacing([6.0, 4.0])
                                    .show(ui, |ui| {
                                        etiqueta_fija(ui, "Posición Anclada:");
                                        ui.columns(2, |cols| {
                                            cols[0].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchored_position[0]).speed(1.0).prefix("X: "),
                                                )
                                            });
                                            cols[1].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchored_position[1]).speed(1.0).prefix("Y: "),
                                                )
                                            });
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Tamaño Delta:");
                                        ui.columns(2, |cols| {
                                            cols[0].add_enabled_ui(estilos_efectivos.width.is_none(), |ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.size_delta[0]).speed(1.0).prefix("W: "),
                                                )
                                            });
                                            cols[1].add_enabled_ui(estilos_efectivos.height.is_none(), |ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.size_delta[1]).speed(1.0).prefix("H: "),
                                                )
                                            });
                                        });
                                        if estilos_efectivos.width.is_some()
                                            || estilos_efectivos.height.is_some()
                                        {
                                            ui.label(RichText::new("controlado por estilo").small().italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Pivote:");
                                        ui.columns(2, |cols| {
                                            cols[0].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.pivot[0]).speed(0.05).range(0.0..=1.0).prefix("X: "),
                                                )
                                            });
                                            cols[1].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.pivot[1]).speed(0.05).range(0.0..=1.0).prefix("Y: "),
                                                )
                                            });
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Ancla Mín:");
                                        ui.columns(2, |cols| {
                                            cols[0].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchor_min[0]).speed(0.05).range(0.0..=1.0).prefix("X: "),
                                                )
                                            });
                                            cols[1].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchor_min[1]).speed(0.05).range(0.0..=1.0).prefix("Y: "),
                                                )
                                            });
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Ancla Máx:");
                                        ui.columns(2, |cols| {
                                            cols[0].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchor_max[0]).speed(0.05).range(0.0..=1.0).prefix("X: "),
                                                )
                                            });
                                            cols[1].horizontal(|ui| {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut rt.anchor_max[1]).speed(0.05).range(0.0..=1.0).prefix("Y: "),
                                                )
                                            });
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Rotación");
                                        ui.columns(3, |cols| {
                                            let mut euler = entity.transform.rotation();
                                            for (i, col) in cols.iter_mut().enumerate() {
                                                let letra = ["X", "Y", "Z"][i];
                                                col.horizontal(|ui| {
                                                    if ui
                                                        .add_sized(
                                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                            DragValue::new(&mut euler[i]).speed(0.5).prefix(format!("{letra} ")),
                                                        )
                                                        .changed()
                                                    {
                                                        entity.transform.set_rotation_euler(euler);
                                                    }
                                                });
                                            }
                                        });
                                        ui.end_row();
                                        etiqueta_fija(ui, "Escala");
                                        ui.columns(3, |cols| {
                                            for (i, col) in cols.iter_mut().enumerate() {
                                                let letra = ["X", "Y", "Z"][i];
                                                col.horizontal(|ui| {
                                                    ui.add_sized(
                                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                        DragValue::new(&mut entity.transform.scale[i]).speed(0.01).prefix(format!("{letra} ")),
                                                    );
                                                });
                                            }
                                        });
                                        ui.end_row();
                                    });
                            }
                        });
                    }
                }
                if accion_rect == AccionCabecera::Quitar {
                    remove_rect = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::RectTransform, accion_rect);
                }
                if remove_rect {
                    entity.rect_transform = None;
                    entity.components.retain(|c| c != "RectTransform");
                    if es_multi {
                        if let Some(ref mut multis) = multi_entities {
                            for e in multis.iter_mut() {
                                e.rect_transform = None;
                                e.components.retain(|c| c != "RectTransform");
                            }
                        }
                    }
                }

                                let mut accion_text = AccionCabecera::Nada;

                let mut remove_text = false;

                if es_multi {
                    let todas_tienen_text = entity.ui_text.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_text.is_some()));
                    if todas_tienen_text {
                        let (texto_prim, tamano_prim, color_prim, fuente_prim, align_prim, raycast_prim, style_prim, bold_prim, italic_prim, auto_prim, min_prim, max_prim) = {
                            let p = entity
                                .ui_text
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Text");
                            (
                                p.text.clone(),
                                p.font_size,
                                p.color,
                                p.font.clone(),
                                p.align.clone(),
                                p.raycast_target,
                                p.style_extra.clone(),
                                p.bold,
                                p.italic,
                                p.auto_size,
                                p.min_size,
                                p.max_size,
                            )
                        };

                        let mut texto_comun = true;
                        let mut tamano_comun = true;
                        let mut color_comun = true;
                        let mut fuente_comun = true;
                        let mut align_comun = true;
                        let mut raycast_comun = true;
                        let mut bold_comun = true;
                        let mut italic_comun = true;
                        let mut auto_comun = true;
                        let mut min_comun = true;
                        let mut max_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref t) = me.ui_text {
                                    if t.text != texto_prim {
                                        texto_comun = false;
                                    }
                                    if t.font_size != tamano_prim {
                                        tamano_comun = false;
                                    }
                                    if t.color != color_prim {
                                        color_comun = false;
                                    }
                                    if t.font != fuente_prim {
                                        fuente_comun = false;
                                    }
                                    if t.align != align_prim {
                                        align_comun = false;
                                    }
                                    if t.raycast_target != raycast_prim {
                                        raycast_comun = false;
                                    }
                                    if t.bold != bold_prim {
                                        bold_comun = false;
                                    }
                                    if t.italic != italic_prim {
                                        italic_comun = false;
                                    }
                                    if t.auto_size != auto_prim {
                                        auto_comun = false;
                                    }
                                    if t.min_size != min_prim {
                                        min_comun = false;
                                    }
                                    if t.max_size != max_prim {
                                        max_comun = false;
                                    }
                                }
                            }
                        }

                        let mut texto_local = texto_prim.clone();
                        let mut tamano_local = tamano_prim;
                        let mut color_local = color_prim;
                        let mut fuente_local = fuente_prim.clone();
                        let mut align_local = align_prim.clone();
                        let mut raycast_local = raycast_prim;
                        let mut bold_local = bold_prim;
                        let mut italic_local = italic_prim;
                        let mut auto_local = auto_prim;
                        let mut min_local = min_prim;
                        let mut max_local = max_prim;
                        let mut style_local = style_prim.clone();
                        let mut align_editado = false;

                        seccion_componente(ui, "text", "T Text (TMP)", TipoComponente::Texto, true, self.portapapeles.as_ref(), &mut accion_text, |ui| {
                            egui::Grid::new(format!("text_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Texto:");
                                    if texto_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut texto_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño:");
                                    if tamano_comun {
                                        ui.add_enabled_ui(estilos_efectivos.font_size.is_none(), |ui| {
                                            if estilos_efectivos.font_size.is_some() {
                                                ui.add(
                                                    DragValue::new(&mut tamano_local).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                                );
                                            } else {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut tamano_local).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                                );
                                            }
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.font_size.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Color:");
                                    if color_comun {
                                        ui.add_enabled_ui(estilos_efectivos.color.is_none(), |ui| {
                                            ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.color.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Fuente:");
                                    if fuente_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut fuente_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Alineación:");
                                    // C5C: ComboBox en vez de 3 selectable_label: en una celda
                                    // del Grid cada widget avanza de columna y las 3 etiquetas
                                    // marchaban 162 px cada una hasta fuera de la hoja (la 2ª y
                                    // la 3ª quedaban invisibles) e inflaban el max_rect del
                                    // cuerpo, lo que rompía las filas columns() del bloque CSS.
                                    egui::ComboBox::from_id_salt(format!("text_align_{}", entity.id))
                                        .selected_text(if align_comun {
                                            match align_local.as_str() {
                                                "Left" => "Izquierda",
                                                "Center" => "Centro",
                                                "Right" => "Derecha",
                                                otro => otro,
                                            }
                                        } else {
                                            "—"
                                        })
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for (valor, etiqueta) in [("Left", "Izquierda"), ("Center", "Centro"), ("Right", "Derecha")] {
                                                if ui.selectable_value(&mut align_local, valor.to_string(), etiqueta).clicked() {
                                                    align_editado = true;
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Negrita:");
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut bold_local, "");
                                        if !bold_comun {
                                            ui.label(RichText::new("—").small().italics());
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Cursiva:");
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut italic_local, "");
                                        if !italic_comun {
                                            ui.label(RichText::new("—").small().italics());
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Auto-ajustar:");
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut auto_local, "");
                                        if !auto_comun {
                                            ui.label(RichText::new("—").small().italics());
                                        }
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño mín.:");
                                    if min_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut min_local).speed(0.5).range(1.0..=200.0).suffix(" px"),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño máx.:");
                                    if max_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut max_local).speed(0.5).range(0.0..=200.0).suffix(" px"),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Nombre del .ttf en assets/fonts (sin extensión) o «default».");
                            ui.label(RichText::new("Tamaño máx. 0 = sin tope (manda el Tamaño).").small().italics());
                            ui.checkbox(&mut raycast_local, "Raycast Target (recibe clics)");
                            if !raycast_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            if dueno_estilo == "Text" {
                                bloque_estilo_css(ui, &mut style_local, "text_multi");
                            } else if !dueno_estilo.is_empty() {
                                ui.label(
                                    RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                        .small()
                                        .italics(),
                                )
                                .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                            }
                        });

                        let cambio_texto = texto_comun && texto_local != texto_prim;
                        let cambio_tamano = tamano_comun && tamano_local != tamano_prim;
                        let cambio_color = color_comun && color_local != color_prim;
                        let cambio_fuente = fuente_comun && fuente_local != fuente_prim;
                        let cambio_align = align_editado;
                        let cambio_raycast = raycast_local != raycast_prim;
                        let cambio_bold = bold_local != bold_prim;
                        let cambio_italic = italic_local != italic_prim;
                        let cambio_auto = auto_local != auto_prim;
                        let cambio_min = min_comun && min_local != min_prim;
                        let cambio_max = max_comun && max_local != max_prim;
                        let cambio_style = dueno_estilo == "Text" && style_local != style_prim;

                        if let Some(t) = entity.ui_text.as_mut() {
                            if cambio_texto {
                                t.text = texto_local.clone();
                            }
                            if cambio_tamano {
                                t.font_size = tamano_local;
                            }
                            if cambio_color {
                                t.color = color_local;
                            }
                            if cambio_fuente {
                                t.font = fuente_local.clone();
                            }
                            if cambio_align {
                                t.align = align_local.clone();
                            }
                            if cambio_raycast {
                                t.raycast_target = raycast_local;
                            }
                            if cambio_bold {
                                t.bold = bold_local;
                            }
                            if cambio_italic {
                                t.italic = italic_local;
                            }
                            if cambio_auto {
                                t.auto_size = auto_local;
                            }
                            if cambio_min {
                                t.min_size = min_local;
                            }
                            if cambio_max {
                                t.max_size = max_local;
                            }
                            if cambio_style {
                                t.style_extra = style_local.clone();
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(t) = me.ui_text.as_mut() {
                                    if cambio_texto {
                                        t.text = texto_local.clone();
                                    }
                                    if cambio_tamano {
                                        t.font_size = tamano_local;
                                    }
                                    if cambio_color {
                                        t.color = color_local;
                                    }
                                    if cambio_fuente {
                                        t.font = fuente_local.clone();
                                    }
                                    if cambio_align {
                                        t.align = align_local.clone();
                                    }
                                    if cambio_raycast {
                                        t.raycast_target = raycast_local;
                                    }
                                    if cambio_bold {
                                        t.bold = bold_local;
                                    }
                                    if cambio_italic {
                                        t.italic = italic_local;
                                    }
                                    if cambio_auto {
                                        t.auto_size = auto_local;
                                    }
                                    if cambio_min {
                                        t.min_size = min_local;
                                    }
                                    if cambio_max {
                                        t.max_size = max_local;
                                    }
                                    if cambio_style {
                                        t.style_extra = style_local.clone();
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut txt) = entity.ui_text {
                    seccion_componente(ui, "text", "T Text (TMP)", TipoComponente::Texto, true, self.portapapeles.as_ref(), &mut accion_text, |ui| {
                        egui::Grid::new(format!("text_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Texto:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut txt.text),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño:");
                                ui.add_enabled_ui(estilos_efectivos.font_size.is_none(), |ui| {
                                    if estilos_efectivos.font_size.is_some() {
                                        ui.add(
                                            DragValue::new(&mut txt.font_size).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                        );
                                    } else {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut txt.font_size).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                        );
                                    }
                                });
                                if estilos_efectivos.font_size.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Color:");
                                ui.add_enabled_ui(estilos_efectivos.color.is_none(), |ui| {
                                    ui.color_edit_button_rgba_unmultiplied(&mut txt.color);
                                });
                                if estilos_efectivos.color.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Fuente:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut txt.font),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Alineación:");
                                // C5C: ComboBox en vez de 3 selectable_label (ver la nota en la
                                // rama multi: marchaban como celdas separadas e inflaban el
                                // max_rect del cuerpo hasta 1616.75, rompiendo el bloque CSS).
                                egui::ComboBox::from_id_salt(format!("text_align_{}", entity.id))
                                    .selected_text(match txt.align.as_str() {
                                        "Left" => "Izquierda",
                                        "Center" => "Centro",
                                        "Right" => "Derecha",
                                        otro => otro,
                                    })
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for (valor, etiqueta) in [("Left", "Izquierda"), ("Center", "Centro"), ("Right", "Derecha")] {
                                            ui.selectable_value(&mut txt.align, valor.to_string(), etiqueta);
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Negrita:");
                                ui.checkbox(&mut txt.bold, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Cursiva:");
                                ui.checkbox(&mut txt.italic, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Auto-ajustar:");
                                ui.checkbox(&mut txt.auto_size, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño mín.:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut txt.min_size).speed(0.5).range(1.0..=200.0).suffix(" px"),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño máx.:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    DragValue::new(&mut txt.max_size).speed(0.5).range(0.0..=200.0).suffix(" px"),
                                );
                                ui.end_row();
                            });
                        ui.label("Nombre del .ttf en assets/fonts (sin extensión) o «default».");
                        ui.label(RichText::new("Tamaño máx. 0 = sin tope (manda el Tamaño).").small().italics());
                        ui.checkbox(&mut txt.raycast_target, "Raycast Target (recibe clics)");
                        if dueno_estilo == "Text" {
                            bloque_estilo_css(ui, &mut txt.style_extra, "text_single");
                        } else if !dueno_estilo.is_empty() {
                            ui.label(
                                RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                    .small()
                                    .italics(),
                            )
                            .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                        }
                    });
                }
                if accion_text == AccionCabecera::Quitar {
                    remove_text = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Texto, accion_text);
                }
                if remove_text {
                    entity.ui_text = None;
                    entity.components.retain(|c| c != "Text");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_text = None;
                                me.components.retain(|c| c != "Text");
                            }
                        }
                    }
                }

                                let mut accion_btn = AccionCabecera::Nada;

                let mut remove_btn = false;

                if es_multi {
                    let todas_tienen_btn = entity.ui_button.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_button.is_some()));
                    if todas_tienen_btn {
                        let (inter_prim, color_prim, click_prim, style_prim, trans_prim, colors_prim) = {
                            let p = entity
                                .ui_button
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Button");
                            (
                                p.interactable,
                                p.target_graphic_color,
                                p.on_click_action.clone(),
                                p.style_extra.clone(),
                                p.transition.clone(),
                                p.colors.clone(),
                            )
                        };

                        let mut inter_comun = true;
                        let mut color_comun = true;
                        let mut click_comun = true;
                        let mut trans_comun = true;
                        let mut colors_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref b) = me.ui_button {
                                    if b.interactable != inter_prim {
                                        inter_comun = false;
                                    }
                                    if b.target_graphic_color != color_prim {
                                        color_comun = false;
                                    }
                                    if b.on_click_action != click_prim {
                                        click_comun = false;
                                    }
                                    if b.transition != trans_prim {
                                        trans_comun = false;
                                    }
                                    if b.colors != colors_prim {
                                        colors_comun = false;
                                    }
                                }
                            }
                        }

                        let mut inter_local = inter_prim;
                        let mut color_local = color_prim;
                        let mut click_local = click_prim.clone();
                        let mut style_local = style_prim.clone();
                        let mut trans_local = trans_prim.clone();
                        let mut colors_local: UIColorBlockData = colors_prim.clone();

                        seccion_componente(ui, "button", "◉ Button", TipoComponente::Boton, true, self.portapapeles.as_ref(), &mut accion_btn, |ui| {
                            ui.checkbox(&mut inter_local, "Interactable (Habilitado)");
                            if !inter_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            egui::Grid::new(format!("button_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Color Botón:");
                                    if color_comun {
                                        ui.add_enabled_ui(
                                            estilos_efectivos.background_color.is_none(),
                                            |ui| {
                                                ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                            },
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.background_color.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Transición:");
                                    if trans_comun {
                                        egui::ComboBox::from_id_salt(format!("button_transition_{}", entity.id))
                                            .selected_text(trans_local.as_str())
                                            .show_ui(ui, |ui| {
                                                for t in ["None", "ColorTint", "SpriteSwap", "Animation"] {
                                                    ui.selectable_value(&mut trans_local, t.to_string(), t);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    if trans_comun && trans_local == "ColorTint" {
                                        etiqueta_fija(ui, "Normal:");
                                        if colors_comun {
                                            ui.color_edit_button_rgba_unmultiplied(&mut colors_local.normal);
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Destacado:");
                                        if colors_comun {
                                            ui.color_edit_button_rgba_unmultiplied(&mut colors_local.highlighted);
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Pulsado:");
                                        if colors_comun {
                                            ui.color_edit_button_rgba_unmultiplied(&mut colors_local.pressed);
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Seleccionado:");
                                        if colors_comun {
                                            ui.color_edit_button_rgba_unmultiplied(&mut colors_local.selected);
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Deshabilitado:");
                                        if colors_comun {
                                            ui.color_edit_button_rgba_unmultiplied(&mut colors_local.disabled);
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Multiplicador:");
                                        if colors_comun {
                                            ui.add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                egui::DragValue::new(&mut colors_local.color_multiplier)
                                                    .speed(0.05)
                                                    .range(0.0..=5.0),
                                            );
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Fundido (s):");
                                        if colors_comun {
                                            ui.add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                egui::DragValue::new(&mut colors_local.fade_duration)
                                                    .speed(0.01)
                                                    .range(0.0..=1.0),
                                            );
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                    }
                                    etiqueta_fija(ui, "On Click Event:");
                                    if click_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut click_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            if trans_comun && trans_local != "ColorTint" {
                                ui.label(
                                    RichText::new("Con Transición: ColorTint, los colores de estado mandan sobre el Color Botón.")
                                        .small()
                                        .italics(),
                                );
                            }
                            if dueno_estilo == "Button" {
                                bloque_estilo_css(ui, &mut style_local, "button_multi");
                            } else if !dueno_estilo.is_empty() {
                                ui.label(
                                    RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                        .small()
                                        .italics(),
                                )
                                .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                            }
                        });

                        let cambio_inter = inter_local != inter_prim;
                        let cambio_color = color_comun && color_local != color_prim;
                        let cambio_click = click_comun && click_local != click_prim;
                        let cambio_style = dueno_estilo == "Button" && style_local != style_prim;
                        let cambio_trans = trans_comun && trans_local != trans_prim;
                        let cambio_colors = colors_comun && colors_local != colors_prim;

                        if let Some(b) = entity.ui_button.as_mut() {
                            if cambio_inter {
                                b.interactable = inter_local;
                            }
                            if cambio_color {
                                b.target_graphic_color = color_local;
                            }
                            if cambio_click {
                                b.on_click_action = click_local.clone();
                            }
                            if cambio_style {
                                b.style_extra = style_local.clone();
                            }
                            if cambio_trans {
                                b.transition = trans_local.clone();
                            }
                            if cambio_colors {
                                b.colors = colors_local.clone();
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(b) = me.ui_button.as_mut() {
                                    if cambio_inter {
                                        b.interactable = inter_local;
                                    }
                                    if cambio_color {
                                        b.target_graphic_color = color_local;
                                    }
                                    if cambio_click {
                                        b.on_click_action = click_local.clone();
                                    }
                                    if cambio_style {
                                        b.style_extra = style_local.clone();
                                    }
                                    if cambio_trans {
                                        b.transition = trans_local.clone();
                                    }
                                    if cambio_colors {
                                        b.colors = colors_local.clone();
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut btn) = entity.ui_button {
                    seccion_componente(ui, "button", "◉ Button", TipoComponente::Boton, true, self.portapapeles.as_ref(), &mut accion_btn, |ui| {
                        ui.checkbox(&mut btn.interactable, "Interactable (Habilitado)");
                        egui::Grid::new(format!("button_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Color Botón:");
                                ui.add_enabled_ui(estilos_efectivos.background_color.is_none(), |ui| {
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.target_graphic_color);
                                });
                                if estilos_efectivos.background_color.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Transición:");
                                egui::ComboBox::from_id_salt(format!("button_transition_{}", entity.id))
                                    .selected_text(btn.transition.as_str())
                                    .show_ui(ui, |ui| {
                                        for t in ["None", "ColorTint", "SpriteSwap", "Animation"] {
                                            ui.selectable_value(&mut btn.transition, t.to_string(), t);
                                        }
                                    });
                                ui.end_row();
                                if btn.transition == "ColorTint" {
                                    etiqueta_fija(ui, "Normal:");
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.colors.normal);
                                    ui.end_row();
                                    etiqueta_fija(ui, "Destacado:");
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.colors.highlighted);
                                    ui.end_row();
                                    etiqueta_fija(ui, "Pulsado:");
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.colors.pressed);
                                    ui.end_row();
                                    etiqueta_fija(ui, "Seleccionado:");
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.colors.selected);
                                    ui.end_row();
                                    etiqueta_fija(ui, "Deshabilitado:");
                                    ui.color_edit_button_rgba_unmultiplied(&mut btn.colors.disabled);
                                    ui.end_row();
                                    etiqueta_fija(ui, "Multiplicador:");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        egui::DragValue::new(&mut btn.colors.color_multiplier)
                                            .speed(0.05)
                                            .range(0.0..=5.0),
                                    );
                                    ui.end_row();
                                    etiqueta_fija(ui, "Fundido (s):");
                                    ui.add_sized(
                                        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                        egui::DragValue::new(&mut btn.colors.fade_duration)
                                            .speed(0.01)
                                            .range(0.0..=1.0),
                                    );
                                    ui.end_row();
                                }
                                etiqueta_fija(ui, "On Click Event:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut btn.on_click_action),
                                );
                                ui.end_row();
                            });
                        if btn.transition != "ColorTint" {
                            ui.label(
                                RichText::new("Con Transición: ColorTint, los colores de estado mandan sobre el Color Botón.")
                                    .small()
                                    .italics(),
                            );
                        }
                        if dueno_estilo == "Button" {
                            bloque_estilo_css(ui, &mut btn.style_extra, "button_single");
                        } else if !dueno_estilo.is_empty() {
                            ui.label(
                                RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                    .small()
                                    .italics(),
                            )
                            .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                        }
                    });
                }
                if accion_btn == AccionCabecera::Quitar {
                    remove_btn = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Boton, accion_btn);
                }
                if remove_btn {
                    entity.ui_button = None;
                    entity.components.retain(|c| c != "Button");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_button = None;
                                me.components.retain(|c| c != "Button");
                            }
                        }
                    }
                }

                                let mut accion_img = AccionCabecera::Nada;

                let mut remove_img = false;

                if es_multi {
                    let todas_tienen_img = entity.ui_image.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_image.is_some()));
                    if todas_tienen_img {
                        let (sprite_prim, color_prim, aspecto_prim, raycast_prim, style_prim, tipo_prim, borde_prim, fill_prim, metodo_prim, origen_prim) = {
                            let p = entity
                                .ui_image
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Image");
                            (p.sprite.clone(), p.color, p.preserve_aspect, p.raycast_target, p.style_extra.clone(), p.image_type.clone(), p.border, p.fill_amount, p.fill_method.clone(), p.fill_origin)
                        };

                        let mut sprite_comun = true;
                        let mut color_comun = true;
                        let mut aspecto_comun = true;
                        let mut raycast_comun = true;
                        let mut tipo_comun = true;
                        let mut borde_comun = true;
                        let mut fill_comun = true;
                        let mut metodo_comun = true;
                        let mut origen_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref img) = me.ui_image {
                                    if img.sprite != sprite_prim {
                                        sprite_comun = false;
                                    }
                                    if img.color != color_prim {
                                        color_comun = false;
                                    }
                                    if img.preserve_aspect != aspecto_prim {
                                        aspecto_comun = false;
                                    }
                                    if img.raycast_target != raycast_prim {
                                        raycast_comun = false;
                                    }
                                    if img.image_type != tipo_prim {
                                        tipo_comun = false;
                                    }
                                    if img.border != borde_prim {
                                        borde_comun = false;
                                    }
                                    if img.fill_amount != fill_prim {
                                        fill_comun = false;
                                    }
                                    if img.fill_method != metodo_prim {
                                        metodo_comun = false;
                                    }
                                    if img.fill_origin != origen_prim {
                                        origen_comun = false;
                                    }
                                }
                            }
                        }

                        let mut sprite_local = sprite_prim.clone();
                        let mut color_local = color_prim;
                        let mut aspecto_local = aspecto_prim;
                        let mut raycast_local = raycast_prim;
                        let mut style_local = style_prim.clone();
                        let mut tipo_local = tipo_prim.clone();
                        let mut borde_local = borde_prim;
                        let mut fill_local = fill_prim;
                        let mut metodo_local = metodo_prim.clone();
                        let mut origen_local = origen_prim;

                        seccion_componente(ui, "image", "▣ Image", TipoComponente::Imagen, true, self.portapapeles.as_ref(), &mut accion_img, |ui| {
                            egui::Grid::new(format!("image_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Sprite:");
                                    if sprite_comun {
                                        ui.horizontal(|ui| {
                                            campo_sprite_imagen(
                                                ui,
                                                "sprite_imagen_multi",
                                                &mut sprite_local,
                                                &self.imagenes_disponibles,
                                                assets_root,
                                            );
                                            ui.add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                egui::TextEdit::singleline(&mut sprite_local),
                                            );
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tinte:");
                                    if color_comun {
                                        ui.add_enabled_ui(
                                            estilos_efectivos.background_color.is_none(),
                                            |ui| {
                                                ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                            },
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.background_color.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    // Image finos (paquete 4): Tipo + Borde (Sliced)
                                    // + Cantidad/Método/Origen (Filled).
                                    etiqueta_fija(ui, "Tipo:");
                                    if tipo_comun {
                                        egui::ComboBox::from_id_salt(format!("image_type_{}", entity.id))
                                            .selected_text(tipo_local.as_str())
                                            .show_ui(ui, |ui| {
                                                for t in ["Simple", "Sliced", "Tiled", "Filled"] {
                                                    ui.selectable_value(&mut tipo_local, t.to_string(), t);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    if tipo_comun && tipo_local == "Sliced" {
                                        etiqueta_fija(ui, "Borde:");
                                        if borde_comun {
                                            ui.horizontal(|ui| {
                                                let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                                ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut borde_local[0]).prefix("Izq ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                                ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut borde_local[2]).prefix("Der ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                            });
                                        } else {
                                            ui.label(RichText::new("—").small().italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "");
                                        if borde_comun {
                                            ui.horizontal(|ui| {
                                                let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                                ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut borde_local[1]).prefix("Inf ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                                ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut borde_local[3]).prefix("Sup ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                            });
                                        } else {
                                            ui.label(RichText::new("—").small().italics());
                                        }
                                        ui.end_row();
                                    }
                                    if tipo_comun && tipo_local == "Filled" {
                                        etiqueta_fija(ui, "Cantidad:");
                                        if fill_comun {
                                            ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut fill_local).speed(0.01).range(0.0..=1.0));
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Método:");
                                        if metodo_comun {
                                            egui::ComboBox::from_id_salt(format!("image_fill_method_{}", entity.id))
                                                .selected_text(metodo_local.as_str())
                                                .show_ui(ui, |ui| {
                                                    for m in ["Horizontal", "Vertical"] {
                                                        ui.selectable_value(&mut metodo_local, m.to_string(), m);
                                                    }
                                                });
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                        etiqueta_fija(ui, "Origen:");
                                        if origen_comun {
                                            let opciones: [(&str, i32); 2] = if metodo_local == "Vertical" {
                                                [("Abajo", 0), ("Arriba", 1)]
                                            } else {
                                                [("Izquierda", 0), ("Derecha", 1)]
                                            };
                                            let texto_origen = opciones.iter().find(|(_, v)| *v == origen_local).map(|(t, _)| *t).unwrap_or("Izquierda");
                                            egui::ComboBox::from_id_salt(format!("image_fill_origin_{}", entity.id))
                                                .selected_text(texto_origen)
                                                .show_ui(ui, |ui| {
                                                    for (t, v) in opciones {
                                                        ui.selectable_value(&mut origen_local, v, t);
                                                    }
                                                });
                                        } else {
                                            ui.label(RichText::new("—").italics());
                                        }
                                        ui.end_row();
                                    }
                                });
                            ui.label("Ruta relativa a assets/, p. ej. textures/icono.png");
                            ui.checkbox(&mut aspecto_local, "Preserve Aspect (encajar sin deformar)");
                            if !aspecto_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            ui.checkbox(&mut raycast_local, "Raycast Target (recibe clics)");
                            if !raycast_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            bloque_estilo_css(ui, &mut style_local, "image_multi");
                        });

                        let cambio_sprite = sprite_comun && sprite_local != sprite_prim;
                        let cambio_color = color_comun && color_local != color_prim;
                        let cambio_aspecto = aspecto_local != aspecto_prim;
                        let cambio_raycast = raycast_local != raycast_prim;
                        let cambio_style = style_local != style_prim;
                        let cambio_tipo = tipo_comun && tipo_local != tipo_prim;
                        let cambio_borde = tipo_comun && tipo_local == "Sliced" && borde_comun && borde_local != borde_prim;
                        let cambio_fill = tipo_comun && tipo_local == "Filled" && fill_comun && fill_local != fill_prim;
                        let cambio_metodo = tipo_comun && tipo_local == "Filled" && metodo_comun && metodo_local != metodo_prim;
                        let cambio_origen = tipo_comun && tipo_local == "Filled" && origen_comun && origen_local != origen_prim;

                        if let Some(img) = entity.ui_image.as_mut() {
                            if cambio_sprite {
                                img.sprite = sprite_local.clone();
                            }
                            if cambio_color {
                                img.color = color_local;
                            }
                            if cambio_aspecto {
                                img.preserve_aspect = aspecto_local;
                            }
                            if cambio_raycast {
                                img.raycast_target = raycast_local;
                            }
                            if cambio_style {
                                img.style_extra = style_local.clone();
                            }
                            if cambio_tipo {
                                img.image_type = tipo_local.clone();
                            }
                            if cambio_borde {
                                img.border = borde_local;
                            }
                            if cambio_fill {
                                img.fill_amount = fill_local;
                            }
                            if cambio_metodo {
                                img.fill_method = metodo_local.clone();
                            }
                            if cambio_origen {
                                img.fill_origin = origen_local;
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(img) = me.ui_image.as_mut() {
                                    if cambio_sprite {
                                        img.sprite = sprite_local.clone();
                                    }
                                    if cambio_color {
                                        img.color = color_local;
                                    }
                                    if cambio_aspecto {
                                        img.preserve_aspect = aspecto_local;
                                    }
                                    if cambio_raycast {
                                        img.raycast_target = raycast_local;
                                    }
                                    if cambio_style {
                                        img.style_extra = style_local.clone();
                                    }
                                    if cambio_tipo {
                                        img.image_type = tipo_local.clone();
                                    }
                                    if cambio_borde {
                                        img.border = borde_local;
                                    }
                                    if cambio_fill {
                                        img.fill_amount = fill_local;
                                    }
                                    if cambio_metodo {
                                        img.fill_method = metodo_local.clone();
                                    }
                                    if cambio_origen {
                                        img.fill_origin = origen_local;
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut img) = entity.ui_image {
                    seccion_componente(ui, "image", "▣ Image", TipoComponente::Imagen, true, self.portapapeles.as_ref(), &mut accion_img, |ui| {
                        egui::Grid::new(format!("image_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Sprite:");
                                campo_sprite_imagen(
                                    ui,
                                    "sprite_imagen",
                                    &mut img.sprite,
                                    &self.imagenes_disponibles,
                                    assets_root,
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Tinte:");
                                ui.add_enabled_ui(estilos_efectivos.background_color.is_none(), |ui| {
                                    ui.color_edit_button_rgba_unmultiplied(&mut img.color);
                                });
                                if estilos_efectivos.background_color.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                // Image finos (paquete 4): Tipo + Borde (Sliced)
                                // + Cantidad/Método/Origen (Filled).
                                etiqueta_fija(ui, "Tipo:");
                                egui::ComboBox::from_id_salt(format!("image_type_{}", entity.id))
                                    .selected_text(img.image_type.as_str())
                                    .show_ui(ui, |ui| {
                                        for t in ["Simple", "Sliced", "Tiled", "Filled"] {
                                            ui.selectable_value(&mut img.image_type, t.to_string(), t);
                                        }
                                    });
                                ui.end_row();
                                if img.image_type == "Sliced" {
                                    etiqueta_fija(ui, "Borde:");
                                    ui.horizontal(|ui| {
                                        let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                        ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut img.border[0]).prefix("Izq ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                        ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut img.border[2]).prefix("Der ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "");
                                    ui.horizontal(|ui| {
                                        let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                        ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut img.border[1]).prefix("Inf ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                        ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut img.border[3]).prefix("Sup ").speed(1.0).range(0.0..=1024.0).suffix(" px"));
                                    });
                                    ui.end_row();
                                }
                                if img.image_type == "Filled" {
                                    etiqueta_fija(ui, "Cantidad:");
                                    ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut img.fill_amount).speed(0.01).range(0.0..=1.0));
                                    ui.end_row();
                                    etiqueta_fija(ui, "Método:");
                                    egui::ComboBox::from_id_salt(format!("image_fill_method_{}", entity.id))
                                        .selected_text(img.fill_method.as_str())
                                        .show_ui(ui, |ui| {
                                            for m in ["Horizontal", "Vertical"] {
                                                ui.selectable_value(&mut img.fill_method, m.to_string(), m);
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Origen:");
                                    {
                                        let opciones: [(&str, i32); 2] = if img.fill_method == "Vertical" {
                                            [("Abajo", 0), ("Arriba", 1)]
                                        } else {
                                            [("Izquierda", 0), ("Derecha", 1)]
                                        };
                                        let texto_origen = opciones.iter().find(|(_, v)| *v == img.fill_origin).map(|(t, _)| *t).unwrap_or("Izquierda");
                                        egui::ComboBox::from_id_salt(format!("image_fill_origin_{}", entity.id))
                                            .selected_text(texto_origen)
                                            .show_ui(ui, |ui| {
                                                for (t, v) in opciones {
                                                    ui.selectable_value(&mut img.fill_origin, v, t);
                                                }
                                            });
                                    }
                                    ui.end_row();
                                }
                            });
                        ui.text_edit_singleline(&mut img.sprite);
                        ui.label("Ruta relativa a assets/, p. ej. textures/icono.png");
                        ui.checkbox(&mut img.preserve_aspect, "Preserve Aspect (encajar sin deformar)");
                        ui.checkbox(&mut img.raycast_target, "Raycast Target (recibe clics)");
                        bloque_estilo_css(ui, &mut img.style_extra, "image_single");
                    });
                }
                if accion_img == AccionCabecera::Quitar {
                    remove_img = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Imagen, accion_img);
                }
                if remove_img {
                    entity.ui_image = None;
                    entity.components.retain(|c| c != "Image");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_image = None;
                                me.components.retain(|c| c != "Image");
                            }
                        }
                    }
                }

                let mut accion_raw = AccionCabecera::Nada;

                let mut remove_raw = false;

                if es_multi {
                    let todas_tienen_raw = entity.ui_raw_image.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_raw_image.is_some()));
                    if todas_tienen_raw {
                        let (textura_prim, color_prim, uv_prim, raycast_prim, style_prim) = {
                            let p = entity
                                .ui_raw_image
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene RawImage");
                            (p.texture.clone(), p.color, p.uv_rect, p.raycast_target, p.style_extra.clone())
                        };

                        let mut textura_comun = true;
                        let mut color_comun = true;
                        let mut uv_comun = true;
                        let mut raycast_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref raw) = me.ui_raw_image {
                                    if raw.texture != textura_prim {
                                        textura_comun = false;
                                    }
                                    if raw.color != color_prim {
                                        color_comun = false;
                                    }
                                    if raw.uv_rect != uv_prim {
                                        uv_comun = false;
                                    }
                                    if raw.raycast_target != raycast_prim {
                                        raycast_comun = false;
                                    }
                                }
                            }
                        }

                        let mut textura_local = textura_prim.clone();
                        let mut color_local = color_prim;
                        let mut uv_local = uv_prim;
                        let mut raycast_local = raycast_prim;
                        let mut style_local = style_prim.clone();

                        seccion_componente(ui, "rawimage", "▣ RawImage", TipoComponente::RawImage, true, self.portapapeles.as_ref(), &mut accion_raw, |ui| {
                            egui::Grid::new(format!("raw_image_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Textura:");
                                    if textura_comun {
                                        ui.horizontal(|ui| {
                                            campo_sprite_imagen(
                                                ui,
                                                "textura_raw_multi",
                                                &mut textura_local,
                                                &self.imagenes_disponibles,
                                                assets_root,
                                            );
                                            ui.add_sized(
                                                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                egui::TextEdit::singleline(&mut textura_local),
                                            );
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    // UV Rect en 2 filas de 2 (mitades, G):
                                    // 4 DragValue no caben en una sola fila.
                                    etiqueta_fija(ui, "UV Rect:");
                                    if uv_comun {
                                        ui.horizontal(|ui| {
                                            let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                            ui.add_sized(
                                                egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                                DragValue::new(&mut uv_local[0]).prefix("X ").speed(0.01).range(0.0..=1.0),
                                            );
                                            ui.add_sized(
                                                egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                                DragValue::new(&mut uv_local[1]).prefix("Y ").speed(0.01).range(0.0..=1.0),
                                            );
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "");
                                    if uv_comun {
                                        ui.horizontal(|ui| {
                                            let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                            ui.add_sized(
                                                egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                                DragValue::new(&mut uv_local[2]).prefix("W ").speed(0.01).range(0.0..=1.0),
                                            );
                                            ui.add_sized(
                                                egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                                DragValue::new(&mut uv_local[3]).prefix("H ").speed(0.01).range(0.0..=1.0),
                                            );
                                        });
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tinte:");
                                    if color_comun {
                                        ui.add_enabled_ui(
                                            estilos_efectivos.background_color.is_none(),
                                            |ui| {
                                                ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                            },
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.background_color.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Ruta relativa a assets/, p. ej. textures/icono.png");
                            ui.checkbox(&mut raycast_local, "Raycast Target (recibe clics)");
                            if !raycast_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            bloque_estilo_css(ui, &mut style_local, "raw_image_multi");
                        });

                        let cambio_textura = textura_comun && textura_local != textura_prim;
                        let cambio_color = color_comun && color_local != color_prim;
                        let cambio_uv = uv_comun && uv_local != uv_prim;
                        let cambio_raycast = raycast_local != raycast_prim;
                        let cambio_style = style_local != style_prim;

                        if let Some(raw) = entity.ui_raw_image.as_mut() {
                            if cambio_textura {
                                raw.texture = textura_local.clone();
                            }
                            if cambio_color {
                                raw.color = color_local;
                            }
                            if cambio_uv {
                                raw.uv_rect = uv_local;
                            }
                            if cambio_raycast {
                                raw.raycast_target = raycast_local;
                            }
                            if cambio_style {
                                raw.style_extra = style_local.clone();
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(raw) = me.ui_raw_image.as_mut() {
                                    if cambio_textura {
                                        raw.texture = textura_local.clone();
                                    }
                                    if cambio_color {
                                        raw.color = color_local;
                                    }
                                    if cambio_uv {
                                        raw.uv_rect = uv_local;
                                    }
                                    if cambio_raycast {
                                        raw.raycast_target = raycast_local;
                                    }
                                    if cambio_style {
                                        raw.style_extra = style_local.clone();
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut raw) = entity.ui_raw_image {
                    seccion_componente(ui, "rawimage", "▣ RawImage", TipoComponente::RawImage, true, self.portapapeles.as_ref(), &mut accion_raw, |ui| {
                        egui::Grid::new(format!("raw_image_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Textura:");
                                campo_sprite_imagen(
                                    ui,
                                    "textura_raw",
                                    &mut raw.texture,
                                    &self.imagenes_disponibles,
                                    assets_root,
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "UV Rect:");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(
                                        egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                        DragValue::new(&mut raw.uv_rect[0]).prefix("X ").speed(0.01).range(0.0..=1.0),
                                    );
                                    ui.add_sized(
                                        egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                        DragValue::new(&mut raw.uv_rect[1]).prefix("Y ").speed(0.01).range(0.0..=1.0),
                                    );
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(
                                        egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                        DragValue::new(&mut raw.uv_rect[2]).prefix("W ").speed(0.01).range(0.0..=1.0),
                                    );
                                    ui.add_sized(
                                        egui::vec2(ancho_mitad, ui.spacing().interact_size.y),
                                        DragValue::new(&mut raw.uv_rect[3]).prefix("H ").speed(0.01).range(0.0..=1.0),
                                    );
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Tinte:");
                                ui.add_enabled_ui(estilos_efectivos.background_color.is_none(), |ui| {
                                    ui.color_edit_button_rgba_unmultiplied(&mut raw.color);
                                });
                                if estilos_efectivos.background_color.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                            });
                        ui.text_edit_singleline(&mut raw.texture);
                        ui.label("Ruta relativa a assets/, p. ej. textures/icono.png");
                        ui.checkbox(&mut raw.raycast_target, "Raycast Target (recibe clics)");
                        bloque_estilo_css(ui, &mut raw.style_extra, "raw_image_single");
                    });
                }
                if accion_raw == AccionCabecera::Quitar {
                    remove_raw = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::RawImage, accion_raw);
                }
                if remove_raw {
                    entity.ui_raw_image = None;
                    entity.components.retain(|c| c != "RawImage");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_raw_image = None;
                                me.components.retain(|c| c != "RawImage");
                            }
                        }
                    }
                }

                                let mut accion_input = AccionCabecera::Nada;

                let mut remove_input = false;

                if es_multi {
                    let todas_tienen_input = entity.ui_input_field.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_input_field.is_some()));
                    if todas_tienen_input {
                        let (
                            texto_prim,
                            placeholder_prim,
                            tamano_prim,
                            color_prim,
                            tipo_prim,
                            limite_prim,
                        ) = {
                            let p = entity
                                .ui_input_field
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene InputField");
                            (
                                p.text.clone(),
                                p.placeholder.clone(),
                                p.font_size,
                                p.color,
                                p.content_type.clone(),
                                p.character_limit,
                            )
                        };

                        let mut texto_comun = true;
                        let mut placeholder_comun = true;
                        let mut tamano_comun = true;
                        let mut color_comun = true;
                        let mut tipo_comun = true;
                        let mut limite_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref c) = me.ui_input_field {
                                    if c.text != texto_prim {
                                        texto_comun = false;
                                    }
                                    if c.placeholder != placeholder_prim {
                                        placeholder_comun = false;
                                    }
                                    if c.font_size != tamano_prim {
                                        tamano_comun = false;
                                    }
                                    if c.color != color_prim {
                                        color_comun = false;
                                    }
                                    if c.content_type != tipo_prim {
                                        tipo_comun = false;
                                    }
                                    if c.character_limit != limite_prim {
                                        limite_comun = false;
                                    }
                                }
                            }
                        }

                        let mut texto_local = texto_prim.clone();
                        let mut placeholder_local = placeholder_prim.clone();
                        let mut tamano_local = tamano_prim;
                        let mut color_local = color_prim;
                        let mut tipo_local = tipo_prim.clone();
                        let mut limite_local = limite_prim;

                        seccion_componente(ui, "inputfield", "▭ InputField", TipoComponente::InputField, true, self.portapapeles.as_ref(), &mut accion_input, |ui| {
                            egui::Grid::new(format!("input_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Texto:");
                                    if texto_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut texto_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Placeholder:");
                                    if placeholder_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut placeholder_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño:");
                                    if tamano_comun {
                                        ui.add_enabled_ui(estilos_efectivos.font_size.is_none(), |ui| {
                                            if estilos_efectivos.font_size.is_some() {
                                                ui.add(
                                                    DragValue::new(&mut tamano_local).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                                );
                                            } else {
                                                ui.add_sized(
                                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                                    DragValue::new(&mut tamano_local).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                                );
                                            }
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.font_size.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Color:");
                                    if color_comun {
                                        ui.add_enabled_ui(estilos_efectivos.color.is_none(), |ui| {
                                            ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    if estilos_efectivos.color.is_some() {
                                        ui.label(RichText::new("controlado por estilo").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tipo de contenido:");
                                    if tipo_comun {
                                        egui::ComboBox::from_id_salt(format!("input_content_type_{}", entity.id))
                                            .selected_text(tipo_local.as_str())
                                            .show_ui(ui, |ui| {
                                                for t in [
                                                    "Standard",
                                                    "Autocorrected",
                                                    "IntegerNumber",
                                                    "DecimalNumber",
                                                    "Alphanumeric",
                                                    "Name",
                                                    "EmailAddress",
                                                    "Password",
                                                    "Pin",
                                                    "Custom",
                                                ] {
                                                    ui.selectable_value(&mut tipo_local, t.to_string(), t);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Límite de caracteres:");
                                    if limite_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::DragValue::new(&mut limite_local).speed(1.0).range(0..=1024),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("La conducta interactiva (teclear, caret, selección) llega en V6; la presentación (fondo + texto) ya es real. El tipo y el límite se aplican al fijar el valor.");
                            if !dueno_estilo.is_empty() {
                                ui.label(
                                    RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                        .small()
                                        .italics(),
                                )
                                .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                            }
                        });

                        // El texto se revalida con el tipo y el límite
                        // NUEVOS: cambiar el tipo también limpia el valor
                        // (p. ej. pasar a IntegerNumber quita las letras).
                        let texto_validado =
                            validar_texto_input(&texto_local, &tipo_local, limite_local);
                        let cambio_texto = texto_comun && texto_validado != texto_prim;
                        let cambio_placeholder = placeholder_comun && placeholder_local != placeholder_prim;
                        let cambio_tamano = tamano_comun && tamano_local != tamano_prim;
                        let cambio_color = color_comun && color_local != color_prim;
                        let cambio_tipo = tipo_comun && tipo_local != tipo_prim;
                        let cambio_limite = limite_comun && limite_local != limite_prim;

                        if let Some(c) = entity.ui_input_field.as_mut() {
                            if cambio_texto {
                                c.text = texto_validado.clone();
                            }
                            if cambio_placeholder {
                                c.placeholder = placeholder_local.clone();
                            }
                            if cambio_tamano {
                                c.font_size = tamano_local;
                            }
                            if cambio_color {
                                c.color = color_local;
                            }
                            if cambio_tipo {
                                c.content_type = tipo_local.clone();
                            }
                            if cambio_limite {
                                c.character_limit = limite_local;
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(c) = me.ui_input_field.as_mut() {
                                    if cambio_texto {
                                        c.text = texto_validado.clone();
                                    }
                                    if cambio_placeholder {
                                        c.placeholder = placeholder_local.clone();
                                    }
                                    if cambio_tamano {
                                        c.font_size = tamano_local;
                                    }
                                    if cambio_color {
                                        c.color = color_local;
                                    }
                                    if cambio_tipo {
                                        c.content_type = tipo_local.clone();
                                    }
                                    if cambio_limite {
                                        c.character_limit = limite_local;
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut campo) = entity.ui_input_field {
                    seccion_componente(ui, "inputfield", "▭ InputField", TipoComponente::InputField, true, self.portapapeles.as_ref(), &mut accion_input, |ui| {
                        egui::Grid::new(format!("input_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Texto:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut campo.text),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Placeholder:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut campo.placeholder),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño:");
                                ui.add_enabled_ui(estilos_efectivos.font_size.is_none(), |ui| {
                                    if estilos_efectivos.font_size.is_some() {
                                        ui.add(
                                            DragValue::new(&mut campo.font_size).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                        );
                                    } else {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            DragValue::new(&mut campo.font_size).speed(0.5).range(8.0..=120.0).suffix(" px"),
                                        );
                                    }
                                });
                                if estilos_efectivos.font_size.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Color:");
                                ui.add_enabled_ui(estilos_efectivos.color.is_none(), |ui| {
                                    ui.color_edit_button_rgba_unmultiplied(&mut campo.color);
                                });
                                if estilos_efectivos.color.is_some() {
                                    ui.label(RichText::new("controlado por estilo").small().italics());
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Tipo de contenido:");
                                egui::ComboBox::from_id_salt(format!("input_content_type_{}", entity.id))
                                    .selected_text(campo.content_type.as_str())
                                    .show_ui(ui, |ui| {
                                        for t in [
                                            "Standard",
                                            "Autocorrected",
                                            "IntegerNumber",
                                            "DecimalNumber",
                                            "Alphanumeric",
                                            "Name",
                                            "EmailAddress",
                                            "Password",
                                            "Pin",
                                            "Custom",
                                        ] {
                                            ui.selectable_value(&mut campo.content_type, t.to_string(), t);
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Límite de caracteres:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::DragValue::new(&mut campo.character_limit).speed(1.0).range(0..=1024),
                                );
                                ui.end_row();
                            });
                        // Sin V6 no hay tecleo en vivo: el valor se valida
                        // al fijarlo; aquí, cada frame, es idempotente.
                        campo.text = validar_texto_input(
                            &campo.text,
                            &campo.content_type,
                            campo.character_limit,
                        );
                        ui.label("La conducta interactiva (teclear, caret, selección) llega en V6; la presentación (fondo + texto) ya es real. El tipo y el límite se aplican al fijar el valor.");
                        if !dueno_estilo.is_empty() {
                            ui.label(
                                RichText::new(format!("Estilo CSS: {dueno_estilo}"))
                                    .small()
                                    .italics(),
                            )
                            .on_hover_text("El estilo CSS efectivo es el de ese componente (Imagen > Texto > Botón)");
                        }
                    });
                }
                if accion_input == AccionCabecera::Quitar {
                    remove_input = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::InputField, accion_input);
                }
                if remove_input {
                    entity.ui_input_field = None;
                    entity.components.retain(|c| c != "InputField");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_input_field = None;
                                me.components.retain(|c| c != "InputField");
                            }
                        }
                    }
                }

                                // ---------- Toggle (Controles UI 7) ----------
                                let mut accion_toggle = AccionCabecera::Nada;

                let mut remove_toggle = false;

                if es_multi {
                    let todas_tienen_toggle = entity.ui_toggle.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_toggle.is_some()));
                    if todas_tienen_toggle {
                        let (on_prim, graphic_prim, group_prim) = {
                            let p = entity
                                .ui_toggle
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Toggle");
                            (p.is_on, p.graphic.clone(), p.group)
                        };

                        let mut on_comun = true;
                        let mut graphic_comun = true;
                        let mut group_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref t) = me.ui_toggle {
                                    if t.is_on != on_prim {
                                        on_comun = false;
                                    }
                                    if t.graphic != graphic_prim {
                                        graphic_comun = false;
                                    }
                                    if t.group != group_prim {
                                        group_comun = false;
                                    }
                                }
                            }
                        }

                        let mut on_local = on_prim;
                        let mut graphic_local = graphic_prim.clone();
                        let mut group_local = group_prim;

                        seccion_componente(ui, "toggle", "☑ Toggle", TipoComponente::Toggle, true, self.portapapeles.as_ref(), &mut accion_toggle, |ui| {
                            egui::Grid::new(format!("toggle_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Encendido:");
                                    ui.checkbox(&mut on_local, "");
                                    if !on_comun {
                                        ui.label(RichText::new("—").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Graphic (marca):");
                                    if graphic_comun {
                                        campo_sprite_imagen(ui, &format!("toggle_graphic_{}", entity.id), &mut graphic_local, &self.imagenes_disponibles, assets_root);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Grupo:");
                                    if group_comun {
                                        let nombre_grupo = group_local.and_then(|id| grupos_toggle_escena.iter().find(|(gid, _)| *gid == id).map(|(_, n)| n.clone())).unwrap_or_else(|| "Sin grupo".to_string());
                                        egui::ComboBox::from_id_salt(format!("toggle_group_{}", entity.id))
                                            .selected_text(nombre_grupo)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut group_local, None, "Sin grupo");
                                                for (gid, gnombre) in &grupos_toggle_escena {
                                                    ui.selectable_value(&mut group_local, Some(*gid), gnombre.as_str());
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("El clic en Play conmuta el estado; en un grupo solo uno puede estar encendido. Sin grupo, la marca es el glifo «✓».");
                        });

                        let cambio_on = on_comun && on_local != on_prim;
                        let cambio_graphic = graphic_comun && graphic_local != graphic_prim;
                        let cambio_group = group_comun && group_local != group_prim;

                        if let Some(t) = entity.ui_toggle.as_mut() {
                            if cambio_on {
                                t.is_on = on_local;
                            }
                            if cambio_graphic {
                                t.graphic = graphic_local.clone();
                            }
                            if cambio_group {
                                t.group = group_local;
                            }
                        }
                        if cambio_on && on_local {
                            self.pendiente_toggle_exclusividad.push(entity.id);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(t) = me.ui_toggle.as_mut() {
                                    if cambio_on {
                                        t.is_on = on_local;
                                    }
                                    if cambio_graphic {
                                        t.graphic = graphic_local.clone();
                                    }
                                    if cambio_group {
                                        t.group = group_local;
                                    }
                                }
                                if cambio_on && on_local {
                                    self.pendiente_toggle_exclusividad.push(me.id);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut tog) = entity.ui_toggle {
                    let on_antes = tog.is_on;
                    seccion_componente(ui, "toggle", "☑ Toggle", TipoComponente::Toggle, true, self.portapapeles.as_ref(), &mut accion_toggle, |ui| {
                        egui::Grid::new(format!("toggle_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Encendido:");
                                ui.checkbox(&mut tog.is_on, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Graphic (marca):");
                                campo_sprite_imagen(ui, &format!("toggle_graphic_{}", entity.id), &mut tog.graphic, &self.imagenes_disponibles, assets_root);
                                ui.end_row();
                                etiqueta_fija(ui, "Grupo:");
                                let nombre_grupo = tog.group.and_then(|id| grupos_toggle_escena.iter().find(|(gid, _)| *gid == id).map(|(_, n)| n.clone())).unwrap_or_else(|| "Sin grupo".to_string());
                                egui::ComboBox::from_id_salt(format!("toggle_group_{}", entity.id))
                                    .selected_text(nombre_grupo)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut tog.group, None, "Sin grupo");
                                        for (gid, gnombre) in &grupos_toggle_escena {
                                            ui.selectable_value(&mut tog.group, Some(*gid), gnombre.as_str());
                                        }
                                    });
                                ui.end_row();
                            });
                        ui.label("El clic en Play conmuta el estado; en un grupo solo uno puede estar encendido. Sin grupo, la marca es el glifo «✓».");
                    });
                    if tog.is_on && !on_antes {
                        self.pendiente_toggle_exclusividad.push(entity.id);
                    }
                }
                if accion_toggle == AccionCabecera::Quitar {
                    remove_toggle = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Toggle, accion_toggle);
                }
                if remove_toggle {
                    entity.ui_toggle = None;
                    entity.components.retain(|c| c != "Toggle");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_toggle = None;
                                me.components.retain(|c| c != "Toggle");
                            }
                        }
                    }
                }

                                // ---------- ToggleGroup (Controles UI 7) ----------
                                let mut accion_togglegroup = AccionCabecera::Nada;

                let mut remove_togglegroup = false;

                if es_multi {
                    let todas_tienen_grupo = entity.ui_toggle_group.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_toggle_group.is_some()));
                    if todas_tienen_grupo {
                        let allow_prim = entity
                            .ui_toggle_group
                            .as_ref()
                            .expect("la sección solo se muestra si la primaria tiene ToggleGroup")
                            .allow_switch_off;
                        let mut allow_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref g) = me.ui_toggle_group {
                                    if g.allow_switch_off != allow_prim {
                                        allow_comun = false;
                                    }
                                }
                            }
                        }
                        let mut allow_local = allow_prim;
                        seccion_componente(ui, "togglegroup", "☑ ToggleGroup", TipoComponente::ToggleGroup, true, self.portapapeles.as_ref(), &mut accion_togglegroup, |ui| {
                            egui::Grid::new(format!("togglegroup_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Permitir apagar:");
                                    ui.checkbox(&mut allow_local, "");
                                    if !allow_comun {
                                        ui.label(RichText::new("—").small().italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Si está apagado, el último Toggle encendido del grupo no se puede apagar con un clic.");
                        });
                        let cambio_allow = allow_comun && allow_local != allow_prim;
                        if let Some(g) = entity.ui_toggle_group.as_mut() {
                            if cambio_allow {
                                g.allow_switch_off = allow_local;
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(g) = me.ui_toggle_group.as_mut() {
                                    if cambio_allow {
                                        g.allow_switch_off = allow_local;
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut grupo) = entity.ui_toggle_group {
                    seccion_componente(ui, "togglegroup", "☑ ToggleGroup", TipoComponente::ToggleGroup, true, self.portapapeles.as_ref(), &mut accion_togglegroup, |ui| {
                        egui::Grid::new(format!("togglegroup_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Permitir apagar:");
                                ui.checkbox(&mut grupo.allow_switch_off, "");
                                ui.end_row();
                            });
                        ui.label("Si está apagado, el último Toggle encendido del grupo no se puede apagar con un clic.");
                    });
                }
                if accion_togglegroup == AccionCabecera::Quitar {
                    remove_togglegroup = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::ToggleGroup, accion_togglegroup);
                }
                if remove_togglegroup {
                    entity.ui_toggle_group = None;
                    entity.components.retain(|c| c != "ToggleGroup");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_toggle_group = None;
                                me.components.retain(|c| c != "ToggleGroup");
                            }
                        }
                    }
                }

                                // ---------- Slider (Controles UI 8) ----------
                                let mut accion_slider = AccionCabecera::Nada;

                let mut remove_slider = false;

                if es_multi {
                    let todas_tienen_slider = entity.ui_slider.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_slider.is_some()));
                    if todas_tienen_slider {
                        let (min_prim, max_prim, valor_prim, enteros_prim, dir_prim, relleno_prim, asa_prim) = {
                            let p = entity
                                .ui_slider
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Slider");
                            (
                                p.min_value,
                                p.max_value,
                                p.value,
                                p.whole_numbers,
                                p.direction.clone(),
                                p.fill_color,
                                p.handle_color,
                            )
                        };
                        let mut min_comun = true;
                        let mut max_comun = true;
                        let mut valor_comun = true;
                        let mut enteros_comun = true;
                        let mut dir_comun = true;
                        let mut relleno_comun = true;
                        let mut asa_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref s) = me.ui_slider {
                                    if s.min_value != min_prim {
                                        min_comun = false;
                                    }
                                    if s.max_value != max_prim {
                                        max_comun = false;
                                    }
                                    if s.value != valor_prim {
                                        valor_comun = false;
                                    }
                                    if s.whole_numbers != enteros_prim {
                                        enteros_comun = false;
                                    }
                                    if s.direction != dir_prim {
                                        dir_comun = false;
                                    }
                                    if s.fill_color != relleno_prim {
                                        relleno_comun = false;
                                    }
                                    if s.handle_color != asa_prim {
                                        asa_comun = false;
                                    }
                                }
                            }
                        }
                        let mut min_local = min_prim;
                        let mut max_local = max_prim;
                        let mut valor_local = valor_prim;
                        let mut enteros_local = enteros_prim;
                        let mut dir_local = dir_prim.clone();
                        let mut relleno_local = relleno_prim;
                        let mut asa_local = asa_prim;
                        seccion_componente(ui, "slider", "▭ Slider", TipoComponente::Slider, true, self.portapapeles.as_ref(), &mut accion_slider, |ui| {
                            egui::Grid::new(format!("slider_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Mínimo:");
                                    if min_comun {
                                        ui.add(egui::DragValue::new(&mut min_local).speed(0.1));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Máximo:");
                                    if max_comun {
                                        ui.add(egui::DragValue::new(&mut max_local).speed(0.1));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Valor:");
                                    if valor_comun {
                                        ui.add(egui::DragValue::new(&mut valor_local).speed(0.1));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Números enteros:");
                                    ui.checkbox(&mut enteros_local, "");
                                    if !enteros_comun {
                                        ui.label(RichText::new("—").small().italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Dirección:");
                                    if dir_comun {
                                        egui::ComboBox::from_id_salt(format!("slider_direction_{}", entity.id))
                                            .selected_text(match dir_local.as_str() {
                                                "RightToLeft" => "Derecha → Izquierda",
                                                "BottomToTop" => "Abajo → Arriba",
                                                "TopToBottom" => "Arriba → Abajo",
                                                _ => "Izquierda → Derecha",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut dir_local, "LeftToRight".to_string(), "Izquierda → Derecha");
                                                ui.selectable_value(&mut dir_local, "RightToLeft".to_string(), "Derecha → Izquierda");
                                                ui.selectable_value(&mut dir_local, "BottomToTop".to_string(), "Abajo → Arriba");
                                                ui.selectable_value(&mut dir_local, "TopToBottom".to_string(), "Arriba → Abajo");
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Relleno:");
                                    if relleno_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut relleno_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Asa:");
                                    if asa_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut asa_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("El arrastre en Play mueve el valor; un clic en la pista salta a esa posición. La pista es el color de la Image.");
                        });
                        let cambio_min = min_comun && min_local != min_prim;
                        let cambio_max = max_comun && max_local != max_prim;
                        let cambio_valor = valor_comun && valor_local != valor_prim;
                        let cambio_enteros = enteros_comun && enteros_local != enteros_prim;
                        let cambio_dir = dir_comun && dir_local != dir_prim;
                        let cambio_relleno = relleno_comun && relleno_local != relleno_prim;
                        let cambio_asa = asa_comun && asa_local != asa_prim;
                        let aplicar = |s: &mut glass_core::scene::UISliderData| {
                            if cambio_min {
                                s.min_value = min_local;
                            }
                            if cambio_max {
                                s.max_value = max_local;
                            }
                            if cambio_valor {
                                s.value = valor_local;
                            }
                            if cambio_enteros {
                                s.whole_numbers = enteros_local;
                            }
                            if cambio_dir {
                                s.direction = dir_local.clone();
                            }
                            if cambio_relleno {
                                s.fill_color = relleno_local;
                            }
                            if cambio_asa {
                                s.handle_color = asa_local;
                            }
                            let v = s.value;
                            glass_core::scene::fijar_valor_slider(s, v);
                        };
                        if let Some(s) = entity.ui_slider.as_mut() {
                            aplicar(s);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(s) = me.ui_slider.as_mut() {
                                    aplicar(s);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut sld) = entity.ui_slider {
                    seccion_componente(ui, "slider", "▭ Slider", TipoComponente::Slider, true, self.portapapeles.as_ref(), &mut accion_slider, |ui| {
                        egui::Grid::new(format!("slider_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Mínimo:");
                                ui.add(egui::DragValue::new(&mut sld.min_value).speed(0.1));
                                ui.end_row();
                                etiqueta_fija(ui, "Máximo:");
                                ui.add(egui::DragValue::new(&mut sld.max_value).speed(0.1));
                                ui.end_row();
                                etiqueta_fija(ui, "Valor:");
                                ui.add(egui::DragValue::new(&mut sld.value).speed(0.1));
                                ui.end_row();
                                etiqueta_fija(ui, "Números enteros:");
                                ui.checkbox(&mut sld.whole_numbers, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Dirección:");
                                egui::ComboBox::from_id_salt(format!("slider_direction_{}", entity.id))
                                    .selected_text(match sld.direction.as_str() {
                                        "RightToLeft" => "Derecha → Izquierda",
                                        "BottomToTop" => "Abajo → Arriba",
                                        "TopToBottom" => "Arriba → Abajo",
                                        _ => "Izquierda → Derecha",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sld.direction, "LeftToRight".to_string(), "Izquierda → Derecha");
                                        ui.selectable_value(&mut sld.direction, "RightToLeft".to_string(), "Derecha → Izquierda");
                                        ui.selectable_value(&mut sld.direction, "BottomToTop".to_string(), "Abajo → Arriba");
                                        ui.selectable_value(&mut sld.direction, "TopToBottom".to_string(), "Arriba → Abajo");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Relleno:");
                                ui.color_edit_button_rgba_unmultiplied(&mut sld.fill_color);
                                ui.end_row();
                                etiqueta_fija(ui, "Asa:");
                                ui.color_edit_button_rgba_unmultiplied(&mut sld.handle_color);
                                ui.end_row();
                            });
                        ui.label("El arrastre en Play mueve el valor; un clic en la pista salta a esa posición. La pista es el color de la Image.");
                    });
                    // El valor se clampa al editar mínimo/máximo/valor.
                    let v = sld.value;
                    glass_core::scene::fijar_valor_slider(sld, v);
                }
                if accion_slider == AccionCabecera::Quitar {
                    remove_slider = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Slider, accion_slider);
                }
                if remove_slider {
                    entity.ui_slider = None;
                    entity.components.retain(|c| c != "Slider");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_slider = None;
                                me.components.retain(|c| c != "Slider");
                            }
                        }
                    }
                }

                                // ---------- Scrollbar (Controles UI 9) ----------
                                let mut accion_scrollbar = AccionCabecera::Nada;

                let mut remove_scrollbar = false;

                if es_multi {
                    let todas_tienen_scrollbar = entity.ui_scrollbar.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_scrollbar.is_some()));
                    if todas_tienen_scrollbar {
                        let (valor_prim, tamano_prim, pasos_prim, dir_prim, asa_prim) = {
                            let p = entity
                                .ui_scrollbar
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Scrollbar");
                            (
                                p.value,
                                p.size,
                                p.number_of_steps,
                                p.direction.clone(),
                                p.handle_color,
                            )
                        };
                        let mut valor_comun = true;
                        let mut tamano_comun = true;
                        let mut pasos_comun = true;
                        let mut dir_comun = true;
                        let mut asa_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref s) = me.ui_scrollbar {
                                    if s.value != valor_prim {
                                        valor_comun = false;
                                    }
                                    if s.size != tamano_prim {
                                        tamano_comun = false;
                                    }
                                    if s.number_of_steps != pasos_prim {
                                        pasos_comun = false;
                                    }
                                    if s.direction != dir_prim {
                                        dir_comun = false;
                                    }
                                    if s.handle_color != asa_prim {
                                        asa_comun = false;
                                    }
                                }
                            }
                        }
                        let mut valor_local = valor_prim;
                        let mut tamano_local = tamano_prim;
                        let mut pasos_local = pasos_prim;
                        let mut dir_local = dir_prim.clone();
                        let mut asa_local = asa_prim;
                        seccion_componente(ui, "scrollbar", "▥ Scrollbar", TipoComponente::Scrollbar, true, self.portapapeles.as_ref(), &mut accion_scrollbar, |ui| {
                            egui::Grid::new(format!("scrollbar_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Valor:");
                                    if valor_comun {
                                        ui.add(egui::DragValue::new(&mut valor_local).speed(0.01).range(0.0..=1.0));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tamaño del asa:");
                                    if tamano_comun {
                                        ui.add(egui::DragValue::new(&mut tamano_local).speed(0.01).range(0.0..=1.0));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "N.º de pasos:");
                                    if pasos_comun {
                                        ui.add(egui::DragValue::new(&mut pasos_local).range(0..=100));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Dirección:");
                                    if dir_comun {
                                        egui::ComboBox::from_id_salt(format!("scrollbar_direction_{}", entity.id))
                                            .selected_text(match dir_local.as_str() {
                                                "LeftToRight" => "Izquierda → Derecha",
                                                "RightToLeft" => "Derecha → Izquierda",
                                                "TopToBottom" => "Arriba → Abajo",
                                                _ => "Abajo → Arriba",
                                            })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut dir_local, "LeftToRight".to_string(), "Izquierda → Derecha");
                                                ui.selectable_value(&mut dir_local, "RightToLeft".to_string(), "Derecha → Izquierda");
                                                ui.selectable_value(&mut dir_local, "BottomToTop".to_string(), "Abajo → Arriba");
                                                ui.selectable_value(&mut dir_local, "TopToBottom".to_string(), "Arriba → Abajo");
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Asa:");
                                    if asa_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut asa_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("El arrastre del asa en Play mueve el valor; un clic en la pista salta una página. La pista es el color de la Image.");
                        });
                        let cambio_valor = valor_comun && valor_local != valor_prim;
                        let cambio_tamano = tamano_comun && tamano_local != tamano_prim;
                        let cambio_pasos = pasos_comun && pasos_local != pasos_prim;
                        let cambio_dir = dir_comun && dir_local != dir_prim;
                        let cambio_asa = asa_comun && asa_local != asa_prim;
                        let aplicar = |s: &mut glass_core::scene::UIScrollbarData| {
                            if cambio_valor {
                                s.value = valor_local;
                            }
                            if cambio_tamano {
                                s.size = tamano_local;
                            }
                            if cambio_pasos {
                                s.number_of_steps = pasos_local;
                            }
                            if cambio_dir {
                                s.direction = dir_local.clone();
                            }
                            if cambio_asa {
                                s.handle_color = asa_local;
                            }
                            let v = s.value;
                            glass_core::scene::fijar_valor_scrollbar(s, v);
                        };
                        if let Some(s) = entity.ui_scrollbar.as_mut() {
                            aplicar(s);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(s) = me.ui_scrollbar.as_mut() {
                                    aplicar(s);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut sb) = entity.ui_scrollbar {
                    seccion_componente(ui, "scrollbar", "▥ Scrollbar", TipoComponente::Scrollbar, true, self.portapapeles.as_ref(), &mut accion_scrollbar, |ui| {
                        egui::Grid::new(format!("scrollbar_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Valor:");
                                ui.add(egui::DragValue::new(&mut sb.value).speed(0.01).range(0.0..=1.0));
                                ui.end_row();
                                etiqueta_fija(ui, "Tamaño del asa:");
                                ui.add(egui::DragValue::new(&mut sb.size).speed(0.01).range(0.0..=1.0));
                                ui.end_row();
                                etiqueta_fija(ui, "N.º de pasos:");
                                ui.add(egui::DragValue::new(&mut sb.number_of_steps).range(0..=100));
                                ui.end_row();
                                etiqueta_fija(ui, "Dirección:");
                                egui::ComboBox::from_id_salt(format!("scrollbar_direction_{}", entity.id))
                                    .selected_text(match sb.direction.as_str() {
                                        "LeftToRight" => "Izquierda → Derecha",
                                        "RightToLeft" => "Derecha → Izquierda",
                                        "TopToBottom" => "Arriba → Abajo",
                                        _ => "Abajo → Arriba",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sb.direction, "LeftToRight".to_string(), "Izquierda → Derecha");
                                        ui.selectable_value(&mut sb.direction, "RightToLeft".to_string(), "Derecha → Izquierda");
                                        ui.selectable_value(&mut sb.direction, "BottomToTop".to_string(), "Abajo → Arriba");
                                        ui.selectable_value(&mut sb.direction, "TopToBottom".to_string(), "Arriba → Abajo");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Asa:");
                                ui.color_edit_button_rgba_unmultiplied(&mut sb.handle_color);
                                ui.end_row();
                            });
                        ui.label("El arrastre del asa en Play mueve el valor; un clic en la pista salta una página. La pista es el color de la Image.");
                    });
                    // El valor se clampa (y redondea a pasos) al editar.
                    let v = sb.value;
                    glass_core::scene::fijar_valor_scrollbar(sb, v);
                }
                if accion_scrollbar == AccionCabecera::Quitar {
                    remove_scrollbar = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Scrollbar, accion_scrollbar);
                }
                if remove_scrollbar {
                    entity.ui_scrollbar = None;
                    entity.components.retain(|c| c != "Scrollbar");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_scrollbar = None;
                                me.components.retain(|c| c != "Scrollbar");
                            }
                        }
                    }
                }

                                // ---------- Dropdown (Controles UI 10) ----------
                                let mut accion_dropdown = AccionCabecera::Nada;

                let mut remove_dropdown = false;

                if es_multi {
                    let todas_tienen_dropdown = entity.ui_dropdown.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_dropdown.is_some()));
                    if todas_tienen_dropdown {
                        let (opciones_prim, valor_prim) = {
                            let p = entity
                                .ui_dropdown
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Dropdown");
                            (p.options.clone(), p.value)
                        };
                        let mut opciones_comun = true;
                        let mut valor_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref d) = me.ui_dropdown {
                                    if d.options != opciones_prim {
                                        opciones_comun = false;
                                    }
                                    if d.value != valor_prim {
                                        valor_comun = false;
                                    }
                                }
                            }
                        }
                        let opciones_local = opciones_prim.clone();
                        let mut valor_local = valor_prim;
                        let mut opciones_texto = opciones_local.join("\n");
                        seccion_componente(ui, "dropdown", "▾ Dropdown", TipoComponente::Dropdown, true, self.portapapeles.as_ref(), &mut accion_dropdown, |ui| {
                            egui::Grid::new(format!("dropdown_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Opciones:");
                                    if opciones_comun {
                                        ui.add(egui::TextEdit::multiline(&mut opciones_texto).desired_rows(3));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Valor:");
                                    if valor_comun {
                                        if opciones_local.is_empty() {
                                            ui.label(RichText::new("—").italics());
                                        } else {
                                            let texto_seleccion = if valor_local >= 0
                                                && (valor_local as usize) < opciones_local.len()
                                            {
                                                opciones_local[valor_local as usize].clone()
                                            } else {
                                                "—".to_string()
                                            };
                                            egui::ComboBox::from_id_salt(format!("dropdown_value_{}", entity.id))
                                                .selected_text(texto_seleccion)
                                                .show_ui(ui, |ui| {
                                                    for (i, opt) in opciones_local.iter().enumerate() {
                                                        ui.selectable_value(&mut valor_local, i as i32, opt);
                                                    }
                                                });
                                        }
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Una opción por línea. El caption muestra la opción seleccionada; en Play, el clic abre la lista y elegir una opción cambia el valor.");
                        });
                        let cambio_opciones = opciones_comun
                            && opciones_texto.lines().map(|l| l.to_string()).collect::<Vec<String>>() != opciones_prim;
                        let cambio_valor = valor_comun && valor_local != valor_prim;
                        let aplicar = |d: &mut glass_core::scene::UIDropdownData| {
                            if cambio_opciones {
                                d.options = opciones_texto.lines().map(|l| l.to_string()).collect();
                            }
                            if cambio_valor {
                                d.value = valor_local;
                            }
                            let v = d.value;
                            glass_core::scene::fijar_valor_dropdown(d, v);
                        };
                        if let Some(d) = entity.ui_dropdown.as_mut() {
                            aplicar(d);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(d) = me.ui_dropdown.as_mut() {
                                    aplicar(d);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut dd) = entity.ui_dropdown {
                    let mut opciones_texto = dd.options.join("\n");
                    seccion_componente(ui, "dropdown", "▾ Dropdown", TipoComponente::Dropdown, true, self.portapapeles.as_ref(), &mut accion_dropdown, |ui| {
                        egui::Grid::new(format!("dropdown_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Opciones:");
                                ui.add(egui::TextEdit::multiline(&mut opciones_texto).desired_rows(3));
                                ui.end_row();
                                etiqueta_fija(ui, "Valor:");
                                if dd.options.is_empty() {
                                    ui.label(RichText::new("—").italics());
                                } else {
                                    let opciones = dd.options.clone();
                                    let texto_seleccion = if dd.value >= 0
                                        && (dd.value as usize) < opciones.len()
                                    {
                                        opciones[dd.value as usize].clone()
                                    } else {
                                        "—".to_string()
                                    };
                                    egui::ComboBox::from_id_salt(format!("dropdown_value_{}", entity.id))
                                        .selected_text(texto_seleccion)
                                        .show_ui(ui, |ui| {
                                            for (i, opt) in opciones.iter().enumerate() {
                                                ui.selectable_value(&mut dd.value, i as i32, opt);
                                            }
                                        });
                                }
                                ui.end_row();
                            });
                        ui.label("Una opción por línea. El caption muestra la opción seleccionada; en Play, el clic abre la lista y elegir una opción cambia el valor.");
                    });
                    // Las opciones se reescriben desde la multilínea y el
                    // valor se clampa al nuevo largo.
                    let nuevas: Vec<String> =
                        opciones_texto.lines().map(|l| l.to_string()).collect();
                    if nuevas != dd.options {
                        dd.options = nuevas;
                    }
                    let v = dd.value;
                    glass_core::scene::fijar_valor_dropdown(dd, v);
                }
                if accion_dropdown == AccionCabecera::Quitar {
                    remove_dropdown = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Dropdown, accion_dropdown);
                }
                if remove_dropdown {
                    entity.ui_dropdown = None;
                    entity.components.retain(|c| c != "Dropdown");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_dropdown = None;
                                me.components.retain(|c| c != "Dropdown");
                            }
                        }
                    }
                }

                                // ---------- Shadow (Controles UI 11) ----------
                                let mut accion_shadow = AccionCabecera::Nada;

                let mut remove_shadow = false;

                if es_multi {
                    let todas_tienen_shadow = entity.ui_shadow.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_shadow.is_some()));
                    if todas_tienen_shadow {
                        let (color_prim, dist_prim) = {
                            let p = entity
                                .ui_shadow
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Shadow");
                            (p.effect_color, p.effect_distance)
                        };
                        let mut color_comun = true;
                        let mut dist_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref s) = me.ui_shadow {
                                    if s.effect_color != color_prim {
                                        color_comun = false;
                                    }
                                    if s.effect_distance != dist_prim {
                                        dist_comun = false;
                                    }
                                }
                            }
                        }
                        let mut color_local = color_prim;
                        let mut dist_local = dist_prim;
                        seccion_componente(ui, "shadow", "◐ Shadow", TipoComponente::Shadow, true, self.portapapeles.as_ref(), &mut accion_shadow, |ui| {
                            egui::Grid::new(format!("shadow_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Color del efecto:");
                                    if color_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Distancia X:");
                                    if dist_comun {
                                        ui.add(egui::DragValue::new(&mut dist_local[0]).speed(0.5));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Distancia Y:");
                                    if dist_comun {
                                        ui.add(egui::DragValue::new(&mut dist_local[1]).speed(0.5));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Una copia del gráfico desplazada detrás de él. Distancia en convención Unity: (1,−1) = derecha 1, abajo 1.");
                        });
                        let aplicar = |s: &mut glass_core::scene::UIShadowData| {
                            if color_comun {
                                s.effect_color = color_local;
                            }
                            if dist_comun {
                                s.effect_distance = dist_local;
                            }
                        };
                        if let Some(s) = entity.ui_shadow.as_mut() {
                            aplicar(s);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(s) = me.ui_shadow.as_mut() {
                                    aplicar(s);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut shd) = entity.ui_shadow {
                    seccion_componente(ui, "shadow", "◐ Shadow", TipoComponente::Shadow, true, self.portapapeles.as_ref(), &mut accion_shadow, |ui| {
                        egui::Grid::new(format!("shadow_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Color del efecto:");
                                ui.color_edit_button_rgba_unmultiplied(&mut shd.effect_color);
                                ui.end_row();
                                etiqueta_fija(ui, "Distancia X:");
                                ui.add(egui::DragValue::new(&mut shd.effect_distance[0]).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "Distancia Y:");
                                ui.add(egui::DragValue::new(&mut shd.effect_distance[1]).speed(0.5));
                                ui.end_row();
                            });
                        ui.label("Una copia del gráfico desplazada detrás de él. Distancia en convención Unity: (1,−1) = derecha 1, abajo 1.");
                    });
                }
                if accion_shadow == AccionCabecera::Quitar {
                    remove_shadow = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Shadow, accion_shadow);
                }
                if remove_shadow {
                    entity.ui_shadow = None;
                    entity.components.retain(|c| c != "Shadow");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_shadow = None;
                                me.components.retain(|c| c != "Shadow");
                            }
                        }
                    }
                }

                                // ---------- Outline (Controles UI 11) ----------
                                let mut accion_outline = AccionCabecera::Nada;

                let mut remove_outline = false;

                if es_multi {
                    let todas_tienen_outline = entity.ui_outline.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_outline.is_some()));
                    if todas_tienen_outline {
                        let (color_prim, dist_prim, alfa_prim) = {
                            let p = entity
                                .ui_outline
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Outline");
                            (p.effect_color, p.effect_distance, p.use_graphic_alpha)
                        };
                        let mut color_comun = true;
                        let mut dist_comun = true;
                        let mut alfa_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref o) = me.ui_outline {
                                    if o.effect_color != color_prim {
                                        color_comun = false;
                                    }
                                    if o.effect_distance != dist_prim {
                                        dist_comun = false;
                                    }
                                    if o.use_graphic_alpha != alfa_prim {
                                        alfa_comun = false;
                                    }
                                }
                            }
                        }
                        let mut color_local = color_prim;
                        let mut dist_local = dist_prim;
                        let mut alfa_local = alfa_prim;
                        seccion_componente(ui, "outline", "▢ Outline", TipoComponente::Outline, true, self.portapapeles.as_ref(), &mut accion_outline, |ui| {
                            egui::Grid::new(format!("outline_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Color del efecto:");
                                    if color_comun {
                                        ui.color_edit_button_rgba_unmultiplied(&mut color_local);
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Distancia X:");
                                    if dist_comun {
                                        ui.add(egui::DragValue::new(&mut dist_local[0]).speed(0.5));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Distancia Y:");
                                    if dist_comun {
                                        ui.add(egui::DragValue::new(&mut dist_local[1]).speed(0.5));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Usar alfa del gráfico:");
                                    if alfa_comun {
                                        ui.checkbox(&mut alfa_local, "");
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Cuatro copias del gráfico en las diagonales. El contorno suave por glifo (SDF) no es esto: llega con las deudas D-V3.");
                        });
                        let aplicar = |o: &mut glass_core::scene::UIOutlineData| {
                            if color_comun {
                                o.effect_color = color_local;
                            }
                            if dist_comun {
                                o.effect_distance = dist_local;
                            }
                            if alfa_comun {
                                o.use_graphic_alpha = alfa_local;
                            }
                        };
                        if let Some(o) = entity.ui_outline.as_mut() {
                            aplicar(o);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(o) = me.ui_outline.as_mut() {
                                    aplicar(o);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut out) = entity.ui_outline {
                    seccion_componente(ui, "outline", "▢ Outline", TipoComponente::Outline, true, self.portapapeles.as_ref(), &mut accion_outline, |ui| {
                        egui::Grid::new(format!("outline_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Color del efecto:");
                                ui.color_edit_button_rgba_unmultiplied(&mut out.effect_color);
                                ui.end_row();
                                etiqueta_fija(ui, "Distancia X:");
                                ui.add(egui::DragValue::new(&mut out.effect_distance[0]).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "Distancia Y:");
                                ui.add(egui::DragValue::new(&mut out.effect_distance[1]).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "Usar alfa del gráfico:");
                                ui.checkbox(&mut out.use_graphic_alpha, "");
                                ui.end_row();
                            });
                        ui.label("Cuatro copias del gráfico en las diagonales. El contorno suave por glifo (SDF) no es esto: llega con las deudas D-V3.");
                    });
                }
                if accion_outline == AccionCabecera::Quitar {
                    remove_outline = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Outline, accion_outline);
                }
                if remove_outline {
                    entity.ui_outline = None;
                    entity.components.retain(|c| c != "Outline");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_outline = None;
                                me.components.retain(|c| c != "Outline");
                            }
                        }
                    }
                }

                                // ---------- Mask (Controles UI 12) ----------
                                let mut accion_mask = AccionCabecera::Nada;

                let mut remove_mask = false;

                if es_multi {
                    let todas_tienen_mask = entity.ui_mask.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_mask.is_some()));
                    if todas_tienen_mask {
                        let mostrar_prim = {
                            let p = entity
                                .ui_mask
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene Mask");
                            p.show_mask_graphic
                        };
                        let mut mostrar_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref m) = me.ui_mask {
                                    if m.show_mask_graphic != mostrar_prim {
                                        mostrar_comun = false;
                                    }
                                }
                            }
                        }
                        let mut mostrar_local = mostrar_prim;
                        seccion_componente(ui, "mask", "◑ Mask", TipoComponente::Mask, true, self.portapapeles.as_ref(), &mut accion_mask, |ui| {
                            egui::Grid::new(format!("mask_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Mostrar gráfico de la máscara:");
                                    if mostrar_comun {
                                        ui.checkbox(&mut mostrar_local, "");
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Recorta a sus hijos con el alfa de su sprite (sin sprite, por rect). Con el gráfico oculto, la máscara solo recorta.");
                        });
                        let aplicar = |m: &mut glass_core::scene::UIMaskData| {
                            if mostrar_comun {
                                m.show_mask_graphic = mostrar_local;
                            }
                        };
                        if let Some(m) = entity.ui_mask.as_mut() {
                            aplicar(m);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(m) = me.ui_mask.as_mut() {
                                    aplicar(m);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut mk) = entity.ui_mask {
                    seccion_componente(ui, "mask", "◑ Mask", TipoComponente::Mask, true, self.portapapeles.as_ref(), &mut accion_mask, |ui| {
                        egui::Grid::new(format!("mask_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Mostrar gráfico de la máscara:");
                                ui.checkbox(&mut mk.show_mask_graphic, "");
                                ui.end_row();
                            });
                        ui.label("Recorta a sus hijos con el alfa de su sprite (sin sprite, por rect). Con el gráfico oculto, la máscara solo recorta.");
                    });
                }
                if accion_mask == AccionCabecera::Quitar {
                    remove_mask = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::Mask, accion_mask);
                }
                if remove_mask {
                    entity.ui_mask = None;
                    entity.components.retain(|c| c != "Mask");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_mask = None;
                                me.components.retain(|c| c != "Mask");
                            }
                        }
                    }
                }

                                // ---------- ScrollRect (Controles UI 13) ----------
                                let mut accion_scroll_rect = AccionCabecera::Nada;

                let mut remove_scroll_rect = false;

                if es_multi {
                    let todas_tienen_scroll_rect = entity.ui_scroll_rect.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_scroll_rect.is_some()));
                    if todas_tienen_scroll_rect {
                        let (
                            h_prim,
                            v_prim,
                            mov_prim,
                            el_prim,
                            in_prim,
                            dec_prim,
                            sen_prim,
                            cont_prim,
                            hb_prim,
                            vb_prim,
                            norm_prim,
                        ) = {
                            let p = entity
                                .ui_scroll_rect
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene ScrollRect");
                            (
                                p.horizontal,
                                p.vertical,
                                p.movement_type.clone(),
                                p.elasticity,
                                p.inertia,
                                p.deceleration_rate,
                                p.scroll_sensitivity,
                                p.content,
                                p.horizontal_scrollbar,
                                p.vertical_scrollbar,
                                p.normalized_position,
                            )
                        };
                        let mut h_comun = true;
                        let mut v_comun = true;
                        let mut mov_comun = true;
                        let mut el_comun = true;
                        let mut in_comun = true;
                        let mut dec_comun = true;
                        let mut sen_comun = true;
                        let mut cont_comun = true;
                        let mut hb_comun = true;
                        let mut vb_comun = true;
                        let mut norm_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref s) = me.ui_scroll_rect {
                                    if s.horizontal != h_prim {
                                        h_comun = false;
                                    }
                                    if s.vertical != v_prim {
                                        v_comun = false;
                                    }
                                    if s.movement_type != mov_prim {
                                        mov_comun = false;
                                    }
                                    if s.elasticity != el_prim {
                                        el_comun = false;
                                    }
                                    if s.inertia != in_prim {
                                        in_comun = false;
                                    }
                                    if s.deceleration_rate != dec_prim {
                                        dec_comun = false;
                                    }
                                    if s.scroll_sensitivity != sen_prim {
                                        sen_comun = false;
                                    }
                                    if s.content != cont_prim {
                                        cont_comun = false;
                                    }
                                    if s.horizontal_scrollbar != hb_prim {
                                        hb_comun = false;
                                    }
                                    if s.vertical_scrollbar != vb_prim {
                                        vb_comun = false;
                                    }
                                    if s.normalized_position != norm_prim {
                                        norm_comun = false;
                                    }
                                }
                            }
                        }
                        let mut h_local = h_prim;
                        let mut v_local = v_prim;
                        let mut mov_local = mov_prim.clone();
                        let mut el_local = el_prim;
                        let mut in_local = in_prim;
                        let mut dec_local = dec_prim;
                        let mut sen_local = sen_prim;
                        let mut cont_local = cont_prim;
                        let mut hb_local = hb_prim;
                        let mut vb_local = vb_prim;
                        let mut norm_local = norm_prim;
                        let hijos_viewport: Vec<(u64, String)> = entity
                            .children
                            .iter()
                            .filter_map(|cid| {
                                entidades_escena
                                    .iter()
                                    .find(|(id, _)| id == cid)
                                    .map(|(id, n)| (*id, n.clone()))
                            })
                            .collect();
                        let nombre_contenido = if cont_comun {
                            cont_local
                                .and_then(|id| {
                                    entidades_escena
                                        .iter()
                                        .find(|(eid, _)| *eid == id)
                                        .map(|(_, n)| n.clone())
                                })
                                .unwrap_or_else(|| "Ninguno".to_string())
                        } else {
                            "—".to_string()
                        };
                        let nombre_hb = if hb_comun {
                            hb_local
                                .and_then(|id| {
                                    scrollbars_escena
                                        .iter()
                                        .find(|(eid, _)| *eid == id)
                                        .map(|(_, n)| n.clone())
                                })
                                .unwrap_or_else(|| "Ninguna".to_string())
                        } else {
                            "—".to_string()
                        };
                        let nombre_vb = if vb_comun {
                            vb_local
                                .and_then(|id| {
                                    scrollbars_escena
                                        .iter()
                                        .find(|(eid, _)| *eid == id)
                                        .map(|(_, n)| n.clone())
                                })
                                .unwrap_or_else(|| "Ninguna".to_string())
                        } else {
                            "—".to_string()
                        };
                        seccion_componente(ui, "scrollrect", "▤ ScrollRect", TipoComponente::ScrollRect, true, self.portapapeles.as_ref(), &mut accion_scroll_rect, |ui| {
                            if entity.rect_mask2d.is_none() {
                                ui.label(RichText::new("⚠ Sin RectMask2D el contenido no se recorta.").color(egui::Color32::YELLOW));
                            }
                            egui::Grid::new(format!("scrollrect_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Horizontal:");
                                    ui.checkbox(&mut h_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Vertical:");
                                    ui.checkbox(&mut v_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Tipo de movimiento:");
                                    if mov_comun {
                                        egui::ComboBox::from_id_salt(format!("scrollrect_mov_{}", entity.id))
                                            .selected_text(if mov_local == "Clamped" { "Limitado" } else { "Elástico" })
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut mov_local, "Elastic".to_string(), "Elástico");
                                                ui.selectable_value(&mut mov_local, "Clamped".to_string(), "Limitado");
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Elasticidad:");
                                    if el_comun {
                                        ui.add(egui::DragValue::new(&mut el_local).speed(0.01).range(0.0..=1.0));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Inercia:");
                                    ui.checkbox(&mut in_local, "");
                                    ui.end_row();
                                    etiqueta_fija(ui, "Deceleración:");
                                    if dec_comun {
                                        ui.add(egui::DragValue::new(&mut dec_local).speed(0.01).range(0.0..=1.0));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Sensibilidad:");
                                    if sen_comun {
                                        ui.add(egui::DragValue::new(&mut sen_local).speed(0.05));
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Contenido:");
                                    if cont_comun {
                                        egui::ComboBox::from_id_salt(format!("scrollrect_contenido_{}", entity.id))
                                            .selected_text(nombre_contenido)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut cont_local, None, "Ninguno");
                                                for (cid, cnombre) in &hijos_viewport {
                                                    ui.selectable_value(&mut cont_local, Some(*cid), cnombre);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Barra horizontal:");
                                    if hb_comun {
                                        egui::ComboBox::from_id_salt(format!("scrollrect_hb_{}", entity.id))
                                            .selected_text(nombre_hb)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut hb_local, None, "Ninguna");
                                                for (sid, snombre) in &scrollbars_escena {
                                                    ui.selectable_value(&mut hb_local, Some(*sid), snombre);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Barra vertical:");
                                    if vb_comun {
                                        egui::ComboBox::from_id_salt(format!("scrollrect_vb_{}", entity.id))
                                            .selected_text(nombre_vb)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(&mut vb_local, None, "Ninguna");
                                                for (sid, snombre) in &scrollbars_escena {
                                                    ui.selectable_value(&mut vb_local, Some(*sid), snombre);
                                                }
                                            });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "Posición normalizada:");
                                    if norm_comun {
                                        ui.horizontal(|ui| {
                                            ui.add(egui::DragValue::new(&mut norm_local[0]).speed(0.01).prefix("X ").range(0.0..=1.0));
                                            ui.add(egui::DragValue::new(&mut norm_local[1]).speed(0.01).prefix("Y ").range(0.0..=1.0));
                                        });
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("El contenido se desplaza con rueda o arrastre en Play; el viewport no recorta solo, necesita RectMask2D. La barra enlazada sigue la posición.");
                        });
                        let cambio_h = h_comun && h_local != h_prim;
                        let cambio_v = v_comun && v_local != v_prim;
                        let cambio_mov = mov_comun && mov_local != mov_prim;
                        let cambio_el = el_comun && el_local != el_prim;
                        let cambio_in = in_comun && in_local != in_prim;
                        let cambio_dec = dec_comun && dec_local != dec_prim;
                        let cambio_sen = sen_comun && sen_local != sen_prim;
                        let cambio_cont = cont_comun && cont_local != cont_prim;
                        let cambio_hb = hb_comun && hb_local != hb_prim;
                        let cambio_vb = vb_comun && vb_local != vb_prim;
                        let cambio_norm = norm_comun && norm_local != norm_prim;
                        let aplicar = |s: &mut glass_core::scene::UIScrollRectData| {
                            if cambio_h {
                                s.horizontal = h_local;
                            }
                            if cambio_v {
                                s.vertical = v_local;
                            }
                            if cambio_mov {
                                s.movement_type = mov_local.clone();
                            }
                            if cambio_el {
                                s.elasticity = el_local;
                            }
                            if cambio_in {
                                s.inertia = in_local;
                            }
                            if cambio_dec {
                                s.deceleration_rate = dec_local;
                            }
                            if cambio_sen {
                                s.scroll_sensitivity = sen_local;
                            }
                            if cambio_cont {
                                s.content = cont_local;
                            }
                            if cambio_hb {
                                s.horizontal_scrollbar = hb_local;
                            }
                            if cambio_vb {
                                s.vertical_scrollbar = vb_local;
                            }
                            if cambio_norm {
                                glass_core::scene::fijar_posicion_normalizada_scrollrect(s, norm_local);
                            }
                        };
                        if let Some(s) = entity.ui_scroll_rect.as_mut() {
                            aplicar(s);
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(s) = me.ui_scroll_rect.as_mut() {
                                    aplicar(s);
                                }
                            }
                        }
                    }
                } else if let Some(ref mut sr) = entity.ui_scroll_rect {
                    let hijos_viewport: Vec<(u64, String)> = entity
                        .children
                        .iter()
                        .filter_map(|cid| {
                            entidades_escena
                                .iter()
                                .find(|(id, _)| id == cid)
                                .map(|(id, n)| (*id, n.clone()))
                        })
                        .collect();
                    let nombre_contenido = sr
                        .content
                        .and_then(|id| {
                            entidades_escena
                                .iter()
                                .find(|(eid, _)| *eid == id)
                                .map(|(_, n)| n.clone())
                        })
                        .unwrap_or_else(|| "Ninguno".to_string());
                    let nombre_hb = sr
                        .horizontal_scrollbar
                        .and_then(|id| {
                            scrollbars_escena
                                .iter()
                                .find(|(eid, _)| *eid == id)
                                .map(|(_, n)| n.clone())
                        })
                        .unwrap_or_else(|| "Ninguna".to_string());
                    let nombre_vb = sr
                        .vertical_scrollbar
                        .and_then(|id| {
                            scrollbars_escena
                                .iter()
                                .find(|(eid, _)| *eid == id)
                                .map(|(_, n)| n.clone())
                        })
                        .unwrap_or_else(|| "Ninguna".to_string());
                    seccion_componente(ui, "scrollrect", "▤ ScrollRect", TipoComponente::ScrollRect, true, self.portapapeles.as_ref(), &mut accion_scroll_rect, |ui| {
                        if entity.rect_mask2d.is_none() {
                            ui.label(RichText::new("⚠ Sin RectMask2D el contenido no se recorta.").color(egui::Color32::YELLOW));
                        }
                        egui::Grid::new(format!("scrollrect_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "Horizontal:");
                                ui.checkbox(&mut sr.horizontal, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Vertical:");
                                ui.checkbox(&mut sr.vertical, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Tipo de movimiento:");
                                egui::ComboBox::from_id_salt(format!("scrollrect_mov_{}", entity.id))
                                    .selected_text(if sr.movement_type == "Clamped" { "Limitado" } else { "Elástico" })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sr.movement_type, "Elastic".to_string(), "Elástico");
                                        ui.selectable_value(&mut sr.movement_type, "Clamped".to_string(), "Limitado");
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Elasticidad:");
                                ui.add(egui::DragValue::new(&mut sr.elasticity).speed(0.01).range(0.0..=1.0));
                                ui.end_row();
                                etiqueta_fija(ui, "Inercia:");
                                ui.checkbox(&mut sr.inertia, "");
                                ui.end_row();
                                etiqueta_fija(ui, "Deceleración:");
                                ui.add(egui::DragValue::new(&mut sr.deceleration_rate).speed(0.01).range(0.0..=1.0));
                                ui.end_row();
                                etiqueta_fija(ui, "Sensibilidad:");
                                ui.add(egui::DragValue::new(&mut sr.scroll_sensitivity).speed(0.05));
                                ui.end_row();
                                etiqueta_fija(ui, "Contenido:");
                                egui::ComboBox::from_id_salt(format!("scrollrect_contenido_{}", entity.id))
                                    .selected_text(nombre_contenido)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sr.content, None, "Ninguno");
                                        for (cid, cnombre) in &hijos_viewport {
                                            ui.selectable_value(&mut sr.content, Some(*cid), cnombre);
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Barra horizontal:");
                                egui::ComboBox::from_id_salt(format!("scrollrect_hb_{}", entity.id))
                                    .selected_text(nombre_hb)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sr.horizontal_scrollbar, None, "Ninguna");
                                        for (sid, snombre) in &scrollbars_escena {
                                            ui.selectable_value(&mut sr.horizontal_scrollbar, Some(*sid), snombre);
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Barra vertical:");
                                egui::ComboBox::from_id_salt(format!("scrollrect_vb_{}", entity.id))
                                    .selected_text(nombre_vb)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut sr.vertical_scrollbar, None, "Ninguna");
                                        for (sid, snombre) in &scrollbars_escena {
                                            ui.selectable_value(&mut sr.vertical_scrollbar, Some(*sid), snombre);
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Posición normalizada:");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut sr.normalized_position[0]).speed(0.01).prefix("X ").range(0.0..=1.0));
                                    ui.add(egui::DragValue::new(&mut sr.normalized_position[1]).speed(0.01).prefix("Y ").range(0.0..=1.0));
                                });
                                ui.end_row();
                            });
                        ui.label("El contenido se desplaza con rueda o arrastre en Play; el viewport no recorta solo, necesita RectMask2D. La barra enlazada sigue la posición.");
                    });
                    // La posición normalizada respeta el tipo de
                    // movimiento elegido (Limitado la fija a [0,1]).
                    glass_core::scene::fijar_posicion_normalizada_scrollrect(
                        sr,
                        sr.normalized_position,
                    );
                }
                if accion_scroll_rect == AccionCabecera::Quitar {
                    remove_scroll_rect = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::ScrollRect, accion_scroll_rect);
                }
                if remove_scroll_rect {
                    entity.ui_scroll_rect = None;
                    entity.components.retain(|c| c != "ScrollRect");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_scroll_rect = None;
                                me.components.retain(|c| c != "ScrollRect");
                            }
                        }
                    }
                }

                                let mut accion_drag = AccionCabecera::Nada;

                let mut remove_drag = false;

                if es_multi {
                    let todas_tienen_drag = entity.ui_drag.is_some()
                        && multi_entities
                            .as_ref()
                            .is_none_or(|mes| mes.iter().all(|me| me.ui_drag.is_some()));
                    if todas_tienen_drag {
                        let (drag_prim, drop_prim, begin_prim, end_prim, dropact_prim) = {
                            let p = entity
                                .ui_drag
                                .as_ref()
                                .expect("la sección solo se muestra si la primaria tiene DragDrop");
                            (
                                p.draggable,
                                p.accepts_drop,
                                p.on_begin_drag.clone(),
                                p.on_drag_end.clone(),
                                p.on_drop.clone(),
                            )
                        };

                        let mut drag_comun = true;
                        let mut drop_comun = true;
                        let mut begin_comun = true;
                        let mut end_comun = true;
                        let mut dropact_comun = true;
                        if let Some(ref mes) = multi_entities {
                            for me in mes.iter() {
                                if let Some(ref d) = me.ui_drag {
                                    if d.draggable != drag_prim {
                                        drag_comun = false;
                                    }
                                    if d.accepts_drop != drop_prim {
                                        drop_comun = false;
                                    }
                                    if d.on_begin_drag != begin_prim {
                                        begin_comun = false;
                                    }
                                    if d.on_drag_end != end_prim {
                                        end_comun = false;
                                    }
                                    if d.on_drop != dropact_prim {
                                        dropact_comun = false;
                                    }
                                }
                            }
                        }

                        let mut drag_local = drag_prim;
                        let mut drop_local = drop_prim;
                        let mut begin_local = begin_prim.clone();
                        let mut end_local = end_prim.clone();
                        let mut dropact_local = dropact_prim.clone();

                        seccion_componente(ui, "drag", "✥ Drag & Drop", TipoComponente::DragDrop, true, self.portapapeles.as_ref(), &mut accion_drag, |ui| {
                            ui.checkbox(&mut drag_local, "Draggable (se puede arrastrar)");
                            if !drag_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            ui.checkbox(&mut drop_local, "Accepts Drop (recibe sueltas)");
                            if !drop_comun {
                                ui.label(RichText::new("—").small().italics());
                            }
                            egui::Grid::new(format!("drag_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "On Begin Drag:");
                                    if begin_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut begin_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "On Drag End:");
                                    if end_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut end_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                    etiqueta_fija(ui, "On Drop:");
                                    if dropact_comun {
                                        ui.add_sized(
                                            egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                            egui::TextEdit::singleline(&mut dropact_local),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").italics());
                                    }
                                    ui.end_row();
                                });
                            ui.label("Métodos del script de esta entidad; DragDrop.DraggedEntityId / DropTargetEntityId dan la pareja del gesto.");
                        });

                        let cambio_drag = drag_local != drag_prim;
                        let cambio_drop = drop_local != drop_prim;
                        let cambio_begin = begin_comun && begin_local != begin_prim;
                        let cambio_end = end_comun && end_local != end_prim;
                        let cambio_dropact = dropact_comun && dropact_local != dropact_prim;

                        if let Some(d) = entity.ui_drag.as_mut() {
                            if cambio_drag {
                                d.draggable = drag_local;
                            }
                            if cambio_drop {
                                d.accepts_drop = drop_local;
                            }
                            if cambio_begin {
                                d.on_begin_drag = begin_local.clone();
                            }
                            if cambio_end {
                                d.on_drag_end = end_local.clone();
                            }
                            if cambio_dropact {
                                d.on_drop = dropact_local.clone();
                            }
                        }
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                if let Some(d) = me.ui_drag.as_mut() {
                                    if cambio_drag {
                                        d.draggable = drag_local;
                                    }
                                    if cambio_drop {
                                        d.accepts_drop = drop_local;
                                    }
                                    if cambio_begin {
                                        d.on_begin_drag = begin_local.clone();
                                    }
                                    if cambio_end {
                                        d.on_drag_end = end_local.clone();
                                    }
                                    if cambio_dropact {
                                        d.on_drop = dropact_local.clone();
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(ref mut drag) = entity.ui_drag {
                    seccion_componente(ui, "drag", "✥ Drag & Drop", TipoComponente::DragDrop, true, self.portapapeles.as_ref(), &mut accion_drag, |ui| {
                        ui.checkbox(&mut drag.draggable, "Draggable (se puede arrastrar)");
                        ui.checkbox(&mut drag.accepts_drop, "Accepts Drop (recibe sueltas)");
                        egui::Grid::new(format!("drag_grid_{}", entity.id))
                            .num_columns(2)
                            .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                etiqueta_fija(ui, "On Begin Drag:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut drag.on_begin_drag),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "On Drag End:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut drag.on_drag_end),
                                );
                                ui.end_row();
                                etiqueta_fija(ui, "On Drop:");
                                ui.add_sized(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::TextEdit::singleline(&mut drag.on_drop),
                                );
                                ui.end_row();
                            });
                        ui.label("Métodos del script de esta entidad; DragDrop.DraggedEntityId / DropTargetEntityId dan la pareja del gesto.");
                    });
                }
                if accion_drag == AccionCabecera::Quitar {
                    remove_drag = true;
                } else {
                    self.ejecutar_accion_cabecera(entity, TipoComponente::DragDrop, accion_drag);
                }
                if remove_drag {
                    entity.ui_drag = None;
                    entity.components.retain(|c| c != "DragDrop");
                    if es_multi {
                        if let Some(ref mut mes) = multi_entities {
                            for me in mes.iter_mut() {
                                me.ui_drag = None;
                                me.components.retain(|c| c != "DragDrop");
                            }
                        }
                    }
                }

                // Sección LayoutGroup (V5a): dirección, espaciado, padding y
                // alineación de 9 posiciones (+ alias legados).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.layout_group.is_some()),
                        None => true,
                    };
                    if entity.layout_group.is_some() && todos_tienen {
                        // Valores comunes entre la primaria y las demás seleccionadas.
                        let mut dir_comun = entity.layout_group.as_ref().map(|g| g.direction.clone());
                        let mut spacing_comun = entity.layout_group.as_ref().map(|g| g.spacing);
                        let mut padding_comun = {
                            let p = entity.layout_group.as_ref().unwrap().padding;
                            [Some(p[0]), Some(p[1]), Some(p[2]), Some(p[3])]
                        };
                        let mut align_comun = entity.layout_group.as_ref().map(|g| g.alignment.clone());
                        let mut bool_comun = [
                            entity.layout_group.as_ref().map(|g| g.child_control_width),
                            entity.layout_group.as_ref().map(|g| g.child_control_height),
                            entity.layout_group.as_ref().map(|g| g.child_force_expand_width),
                            entity.layout_group.as_ref().map(|g| g.child_force_expand_height),
                        ];
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(g) = e.layout_group.as_ref() {
                                    if dir_comun.as_deref() != Some(g.direction.as_str()) {
                                        dir_comun = None;
                                    }
                                    if spacing_comun.is_some() && spacing_comun != Some(g.spacing) {
                                        spacing_comun = None;
                                    }
                                    for i in 0..4 {
                                        if padding_comun[i].is_some() && padding_comun[i] != Some(g.padding[i]) {
                                            padding_comun[i] = None;
                                        }
                                    }
                                    if align_comun.as_deref() != Some(g.alignment.as_str()) {
                                        align_comun = None;
                                    }
                                    if bool_comun[0].is_some() && bool_comun[0] != Some(g.child_control_width) {
                                        bool_comun[0] = None;
                                    }
                                    if bool_comun[1].is_some() && bool_comun[1] != Some(g.child_control_height) {
                                        bool_comun[1] = None;
                                    }
                                    if bool_comun[2].is_some() && bool_comun[2] != Some(g.child_force_expand_width) {
                                        bool_comun[2] = None;
                                    }
                                    if bool_comun[3].is_some() && bool_comun[3] != Some(g.child_force_expand_height) {
                                        bool_comun[3] = None;
                                    }
                                }
                            }
                        }

                        let mut accion_layout = AccionCabecera::Nada;
                        let mut remove_layout = false;
                        let mut nuevo_dir: Option<String> = None;
                        let mut nuevo_spacing: Option<f32> = None;
                        let mut nuevo_padding: [Option<f32>; 4] = [None; 4];
                        let mut nuevo_align: Option<String> = None;
                        let mut nuevo_bool: [Option<bool>; 4] = [None; 4];

                        seccion_componente(ui, "layout_group", "▦ LayoutGroup", TipoComponente::LayoutGroup, true, self.portapapeles.as_ref(), &mut accion_layout, |ui| {
                            ui.label("Padding [izq, arriba, der, abajo]");

                            egui::Grid::new(format!("layout_group_grid_multi_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Dirección:");
                                let etiqueta_dir = dir_comun.clone().unwrap_or_else(|| "—".to_string());
                                egui::ComboBox::from_id_salt("layout_dir_multi")
                                    .selected_text(etiqueta_dir)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(dir_comun.as_deref() == Some("horizontal"), "Horizontal").clicked() {
                                            nuevo_dir = Some("horizontal".into());
                                        }
                                        if ui.selectable_label(dir_comun.as_deref() == Some("vertical"), "Vertical").clicked() {
                                            nuevo_dir = Some("vertical".into());
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Espaciado:");
                                if let Some(v) = spacing_comun {
                                    let mut v_mut = v;
                                    if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                        nuevo_spacing = Some(v_mut);
                                    }
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    if let Some(v) = padding_comun[0] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            nuevo_padding[0] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    if let Some(v) = padding_comun[1] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            nuevo_padding[1] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    if let Some(v) = padding_comun[2] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            nuevo_padding[2] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    if let Some(v) = padding_comun[3] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            nuevo_padding[3] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();

                                let opciones = [
                                    "upper_left", "upper_center", "upper_right",
                                    "middle_left", "center", "middle_right",
                                    "lower_left", "lower_center", "lower_right",
                                    "start", "end",
                                ];
                                let etiqueta_align = align_comun.clone().unwrap_or_else(|| "—".to_string());
                                etiqueta_fija(ui, "Alineación:");
                                egui::ComboBox::from_id_salt("layout_align_multi")
                                    .selected_text(etiqueta_align)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for v in opciones.iter() {
                                            if ui.selectable_label(align_comun.as_deref() == Some(*v), *v).clicked() {
                                                nuevo_align = Some((*v).to_string());
                                            }
                                        }
                                    });
                                ui.end_row();

                            });

                            // Control Size y Force Expand.
                            ui.horizontal(|ui| {
                                let mut valor = bool_comun[0].unwrap_or(false);
                                if ui.checkbox(&mut valor, "Controlar ancho").changed() {
                                    nuevo_bool[0] = Some(valor);
                                }
                                if bool_comun[0].is_none() {
                                    ui.label("—");
                                }
                                let mut valor = bool_comun[1].unwrap_or(false);
                                if ui.checkbox(&mut valor, "Controlar alto").changed() {
                                    nuevo_bool[1] = Some(valor);
                                }
                                if bool_comun[1].is_none() {
                                    ui.label("—");
                                }
                            });
                            ui.horizontal(|ui| {
                                let mut valor = bool_comun[2].unwrap_or(false);
                                if ui.checkbox(&mut valor, "Expandir ancho").changed() {
                                    nuevo_bool[2] = Some(valor);
                                }
                                if bool_comun[2].is_none() {
                                    ui.label("—");
                                }
                                let mut valor = bool_comun[3].unwrap_or(false);
                                if ui.checkbox(&mut valor, "Expandir alto").changed() {
                                    nuevo_bool[3] = Some(valor);
                                }
                                if bool_comun[3].is_none() {
                                    ui.label("—");
                                }
                            });
                        });

                        if accion_layout == AccionCabecera::Quitar {
                            remove_layout = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::LayoutGroup, accion_layout);
                        }

                        // Aplicar cambios de valor común a todas las seleccionadas.
                        if let Some(v) = nuevo_dir {
                            if let Some(ref mut g) = entity.layout_group {
                                g.direction = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.layout_group {
                                        g.direction = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = nuevo_spacing {
                            if let Some(ref mut g) = entity.layout_group {
                                g.spacing = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.layout_group {
                                        g.spacing = v;
                                    }
                                }
                            }
                        }
                        for i in 0..4 {
                            if let Some(v) = nuevo_padding[i] {
                                if let Some(ref mut g) = entity.layout_group {
                                    g.padding[i] = v;
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut g) = e.layout_group {
                                            g.padding[i] = v;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(v) = nuevo_align {
                            if let Some(ref mut g) = entity.layout_group {
                                g.alignment = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.layout_group {
                                        g.alignment = v.clone();
                                    }
                                }
                            }
                        }
                        for (i, nuevo) in nuevo_bool.iter().enumerate() {
                            if let Some(v) = *nuevo {
                                if let Some(ref mut g) = entity.layout_group {
                                    match i {
                                        0 => g.child_control_width = v,
                                        1 => g.child_control_height = v,
                                        2 => g.child_force_expand_width = v,
                                        3 => g.child_force_expand_height = v,
                                        _ => {}
                                    }
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut g) = e.layout_group {
                                            match i {
                                                0 => g.child_control_width = v,
                                                1 => g.child_control_height = v,
                                                2 => g.child_force_expand_width = v,
                                                3 => g.child_force_expand_height = v,
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if remove_layout {
                            entity.layout_group = None;
                            entity.components.retain(|c| c != "LayoutGroup");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.layout_group = None;
                                    e.components.retain(|c| c != "LayoutGroup");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_layout = AccionCabecera::Nada;

                    let mut remove_layout = false;
                    if let Some(ref mut grupo) = entity.layout_group {
                        seccion_componente(ui, "layout_group", "▦ LayoutGroup", TipoComponente::LayoutGroup, true, self.portapapeles.as_ref(), &mut accion_layout, |ui| {
                            ui.label("Padding [izq, arriba, der, abajo]");

                            egui::Grid::new(format!("layout_group_grid_single_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Dirección:");
                                egui::ComboBox::from_id_salt("layout_dir")
                                    .selected_text(if grupo.direction == "vertical" { "Vertical" } else { "Horizontal" })
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(grupo.direction == "horizontal", "Horizontal").clicked() {
                                            grupo.direction = "horizontal".into();
                                        }
                                        if ui.selectable_label(grupo.direction == "vertical", "Vertical").clicked() {
                                            grupo.direction = "vertical".into();
                                        }
                                    });
                                ui.end_row();
                                etiqueta_fija(ui, "Espaciado:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut grupo.spacing).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut grupo.padding[0]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut grupo.padding[1]).speed(0.5));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut grupo.padding[2]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut grupo.padding[3]).speed(0.5));
                                });
                                ui.end_row();

                                let opciones = [
                                    "upper_left", "upper_center", "upper_right",
                                    "middle_left", "center", "middle_right",
                                    "lower_left", "lower_center", "lower_right",
                                    "start", "end",
                                ];
                                let etiqueta = grupo.alignment.clone();
                                etiqueta_fija(ui, "Alineación:");
                                egui::ComboBox::from_id_salt("layout_align")
                                    .selected_text(etiqueta)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for v in opciones.iter() {
                                            if ui.selectable_label(grupo.alignment == *v, *v).clicked() {
                                                grupo.alignment = (*v).to_string();
                                            }
                                        }
                                    });
                                ui.end_row();

                            });

                            // Control Size y Force Expand (V5b-1): con control
                            // el grupo toma el preferido del hijo; con expand
                            // reparte el sobrante a partes iguales.
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut grupo.child_control_width, "Controlar ancho");
                                ui.checkbox(&mut grupo.child_control_height, "Controlar alto");
                            });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut grupo.child_force_expand_width, "Expandir ancho");
                                ui.checkbox(&mut grupo.child_force_expand_height, "Expandir alto");
                            });
                        });
                    }
                    if accion_layout == AccionCabecera::Quitar {
                        remove_layout = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::LayoutGroup, accion_layout);
                    }
                    if remove_layout {
                        entity.layout_group = None;
                        entity.components.retain(|c| c != "LayoutGroup");
                    }
                }

                // Sección LayoutElement (V5b-1): tamaños de layout del hijo.
                // Cada tamaño opcional lleva su casilla (sin marcar = None:
                // mínimo 0, preferido medido).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.layout_element.is_some()),
                        None => true,
                    };
                    if entity.layout_element.is_some() && todos_tienen {
                        let el_primaria = entity.layout_element.as_ref().unwrap();
                        let mut min_width_comun = Some(el_primaria.min_width);
                        let mut min_height_comun = Some(el_primaria.min_height);
                        let mut preferred_width_comun = Some(el_primaria.preferred_width);
                        let mut preferred_height_comun = Some(el_primaria.preferred_height);
                        let mut flexible_width_comun = Some(el_primaria.flexible_width);
                        let mut flexible_height_comun = Some(el_primaria.flexible_height);
                        let mut ignore_layout_comun = Some(el_primaria.ignore_layout);
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(el) = e.layout_element.as_ref() {
                                    if min_width_comun != Some(el.min_width) {
                                        min_width_comun = None;
                                    }
                                    if min_height_comun != Some(el.min_height) {
                                        min_height_comun = None;
                                    }
                                    if preferred_width_comun != Some(el.preferred_width) {
                                        preferred_width_comun = None;
                                    }
                                    if preferred_height_comun != Some(el.preferred_height) {
                                        preferred_height_comun = None;
                                    }
                                    if flexible_width_comun.is_some() && flexible_width_comun != Some(el.flexible_width) {
                                        flexible_width_comun = None;
                                    }
                                    if flexible_height_comun.is_some() && flexible_height_comun != Some(el.flexible_height) {
                                        flexible_height_comun = None;
                                    }
                                    if ignore_layout_comun.is_some() && ignore_layout_comun != Some(el.ignore_layout) {
                                        ignore_layout_comun = None;
                                    }
                                }
                            }
                        }

                        let mut accion_element = AccionCabecera::Nada;
                        let mut remove_element = false;
                        let mut cambio_min_width: Option<Option<f32>> = None;
                        let mut cambio_min_height: Option<Option<f32>> = None;
                        let mut cambio_preferred_width: Option<Option<f32>> = None;
                        let mut cambio_preferred_height: Option<Option<f32>> = None;
                        let mut cambio_flexible_width: Option<f32> = None;
                        let mut cambio_flexible_height: Option<f32> = None;
                        let mut cambio_ignore_layout: Option<bool> = None;

                        seccion_componente(ui, "layout_element", "▧ LayoutElement", TipoComponente::LayoutElement, true, self.portapapeles.as_ref(), &mut accion_element, |ui| {
                            let fila_opcional = |ui: &mut Ui, etiqueta: &str, comun: Option<Option<f32>>, cambio: &mut Option<Option<f32>>| {
                                etiqueta_fija(ui, etiqueta);
                                ui.horizontal(|ui| {
                                    let mut check = matches!(comun, Some(Some(_)));
                                    if ui.checkbox(&mut check, "").changed() {
                                        if check {
                                            *cambio = Some(Some(0.0));
                                        } else {
                                            *cambio = Some(None);
                                        }
                                    }
                                    if check {
                                        let mut valor = match comun {
                                            Some(Some(v)) => v,
                                            _ => 0.0,
                                        };
                                        if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut valor).speed(0.5)).changed() {
                                            *cambio = Some(Some(valor));
                                        }
                                    } else if comun.is_none() {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                            };
                            egui::Grid::new(format!("layout_element_grid_multi_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                fila_opcional(ui, "Mín. ancho:", min_width_comun, &mut cambio_min_width);
                                fila_opcional(ui, "Mín. alto:", min_height_comun, &mut cambio_min_height);
                                fila_opcional(ui, "Pref. ancho:", preferred_width_comun, &mut cambio_preferred_width);
                                fila_opcional(ui, "Pref. alto:", preferred_height_comun, &mut cambio_preferred_height);

                                etiqueta_fija(ui, "Flex. ancho:");
                                if let Some(v) = flexible_width_comun {
                                    let mut v_mut = v;
                                    if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                        cambio_flexible_width = Some(v_mut);
                                    }
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();
                                etiqueta_fija(ui, "Flex. alto:");
                                if let Some(v) = flexible_height_comun {
                                    let mut v_mut = v;
                                    if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                        cambio_flexible_height = Some(v_mut);
                                    }
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();

                            });

                            ui.horizontal(|ui| {
                                let mut valor_ignore = ignore_layout_comun.unwrap_or(false);
                                if ui.checkbox(&mut valor_ignore, "Ignorar en el layout").changed() {
                                    cambio_ignore_layout = Some(valor_ignore);
                                }
                                if ignore_layout_comun.is_none() {
                                    ui.label("—");
                                }
                            });
                        });

                        if accion_element == AccionCabecera::Quitar {
                            remove_element = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::LayoutElement, accion_element);
                        }

                        // Aplicar cambios de valor común a todas las seleccionadas.
                        if let Some(v) = cambio_min_width {
                            if let Some(ref mut el) = entity.layout_element {
                                el.min_width = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.min_width = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_min_height {
                            if let Some(ref mut el) = entity.layout_element {
                                el.min_height = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.min_height = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_preferred_width {
                            if let Some(ref mut el) = entity.layout_element {
                                el.preferred_width = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.preferred_width = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_preferred_height {
                            if let Some(ref mut el) = entity.layout_element {
                                el.preferred_height = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.preferred_height = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_flexible_width {
                            if let Some(ref mut el) = entity.layout_element {
                                el.flexible_width = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.flexible_width = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_flexible_height {
                            if let Some(ref mut el) = entity.layout_element {
                                el.flexible_height = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.flexible_height = v;
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_ignore_layout {
                            if let Some(ref mut el) = entity.layout_element {
                                el.ignore_layout = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut el) = e.layout_element {
                                        el.ignore_layout = v;
                                    }
                                }
                            }
                        }

                        if remove_element {
                            entity.layout_element = None;
                            entity.components.retain(|c| c != "LayoutElement");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.layout_element = None;
                                    e.components.retain(|c| c != "LayoutElement");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_element = AccionCabecera::Nada;
                    let mut remove_element = false;
                    if let Some(ref mut el) = entity.layout_element {
                        seccion_componente(ui, "layout_element", "▧ LayoutElement", TipoComponente::LayoutElement, true, self.portapapeles.as_ref(), &mut accion_element, |ui| {
                            let fila_opcional = |ui: &mut Ui, etiqueta: &str, valor: &mut Option<f32>| {
                                etiqueta_fija(ui, etiqueta);
                                ui.horizontal(|ui| {
                                    let mut usar = valor.is_some();
                                    if ui.checkbox(&mut usar, "").changed() {
                                        *valor = if usar { Some(0.0) } else { None };
                                    }
                                    if let Some(v) = valor.as_mut() {
                                        ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(v).speed(0.5));
                                    }
                                });
                                ui.end_row();
                            };
                            egui::Grid::new(format!("layout_element_grid_single_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                fila_opcional(ui, "Mín. ancho:", &mut el.min_width);
                                fila_opcional(ui, "Mín. alto:", &mut el.min_height);
                                fila_opcional(ui, "Pref. ancho:", &mut el.preferred_width);
                                fila_opcional(ui, "Pref. alto:", &mut el.preferred_height);
                            // Pesos flexibles (V5b-2): con Force Expand en el
                            // grupo, el sobrante se reparte en proporción a
                            // estos pesos; 0 = sin peso.
                                etiqueta_fija(ui, "Flex. ancho:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut el.flexible_width).speed(0.5));
                                ui.end_row();
                                etiqueta_fija(ui, "Flex. alto:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut el.flexible_height).speed(0.5));
                                ui.end_row();
                            });
                            ui.checkbox(&mut el.ignore_layout, "Ignorar en el layout");
                        });
                    }
                    if accion_element == AccionCabecera::Quitar {
                        remove_element = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::LayoutElement, accion_element);
                    }
                    if remove_element {
                        entity.layout_element = None;
                        entity.components.retain(|c| c != "LayoutElement");
                    }
                }

                // Sección ContentSizeFitter (V5b-2, G6): el grupo se ajusta
                // a su contenido por eje (none / min / preferred).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.content_size_fitter.is_some()),
                        None => true,
                    };
                    if entity.content_size_fitter.is_some() && todos_tienen {
                        let mut horizontal_comun = entity.content_size_fitter.as_ref().map(|f| f.horizontal_fit.clone());
                        let mut vertical_comun = entity.content_size_fitter.as_ref().map(|f| f.vertical_fit.clone());
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(f) = e.content_size_fitter.as_ref() {
                                    if horizontal_comun.as_deref() != Some(f.horizontal_fit.as_str()) {
                                        horizontal_comun = None;
                                    }
                                    if vertical_comun.as_deref() != Some(f.vertical_fit.as_str()) {
                                        vertical_comun = None;
                                    }
                                }
                            }
                        }

                        let mut accion_fitter = AccionCabecera::Nada;
                        let mut remove_fitter = false;
                        let mut cambio_horizontal: Option<String> = None;
                        let mut cambio_vertical: Option<String> = None;

                        seccion_componente(ui, "content_size_fitter", "↔ ContentSizeFitter", TipoComponente::ContentSizeFitter, true, self.portapapeles.as_ref(), &mut accion_fitter, |ui| {
                            let opciones = ["none", "min", "preferred"];
                            let actual_h = horizontal_comun.clone().unwrap_or_else(|| "—".to_string());
                            let actual_v = vertical_comun.clone().unwrap_or_else(|| "—".to_string());
                            egui::Grid::new(format!("fitter_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Ajuste ancho");
                                    egui::ComboBox::from_id_salt("fitter_horizontal_multi")
                                        .width(ui.available_width())
                                        .selected_text(actual_h)
                                        .show_ui(ui, |ui| {
                                            for v in opciones.iter() {
                                                if ui.selectable_label(horizontal_comun.as_deref() == Some(*v), *v).clicked() {
                                                    cambio_horizontal = Some((*v).to_string());
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Ajuste alto");
                                    egui::ComboBox::from_id_salt("fitter_vertical_multi")
                                        .width(ui.available_width())
                                        .selected_text(actual_v)
                                        .show_ui(ui, |ui| {
                                            for v in opciones.iter() {
                                                if ui.selectable_label(vertical_comun.as_deref() == Some(*v), *v).clicked() {
                                                    cambio_vertical = Some((*v).to_string());
                                                }
                                            }
                                        });
                                    ui.end_row();
                                });
                        });

                        if accion_fitter == AccionCabecera::Quitar {
                            remove_fitter = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::ContentSizeFitter, accion_fitter);
                        }

                        if let Some(v) = cambio_horizontal {
                            if let Some(ref mut fitter) = entity.content_size_fitter {
                                fitter.horizontal_fit = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut fitter) = e.content_size_fitter {
                                        fitter.horizontal_fit = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_vertical {
                            if let Some(ref mut fitter) = entity.content_size_fitter {
                                fitter.vertical_fit = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut fitter) = e.content_size_fitter {
                                        fitter.vertical_fit = v.clone();
                                    }
                                }
                            }
                        }

                        if remove_fitter {
                            entity.content_size_fitter = None;
                            entity.components.retain(|c| c != "ContentSizeFitter");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.content_size_fitter = None;
                                    e.components.retain(|c| c != "ContentSizeFitter");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_fitter = AccionCabecera::Nada;
                    let mut remove_fitter = false;
                    if let Some(ref mut fitter) = entity.content_size_fitter {
                        seccion_componente(ui, "content_size_fitter", "↔ ContentSizeFitter", TipoComponente::ContentSizeFitter, true, self.portapapeles.as_ref(), &mut accion_fitter, |ui| {
                            let opciones = ["none", "min", "preferred"];
                            egui::Grid::new(format!("fitter_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    for (etiqueta, campo) in [
                                        ("Ajuste ancho", &mut fitter.horizontal_fit),
                                        ("Ajuste alto", &mut fitter.vertical_fit),
                                    ] {
                                        let salt = format!("fitter_{}", etiqueta);
                                        let actual = campo.clone();
                                        etiqueta_fija(ui, etiqueta);
                                        egui::ComboBox::from_id_salt(salt)
                                            .width(ui.available_width())
                                            .selected_text(actual)
                                            .show_ui(ui, |ui| {
                                                for v in opciones.iter() {
                                                    if ui.selectable_label(*campo == *v, *v).clicked() {
                                                        *campo = (*v).to_string();
                                                    }
                                                }
                                            });
                                        ui.end_row();
                                    }
                                });
                        });
                    }
                    if accion_fitter == AccionCabecera::Quitar {
                        remove_fitter = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::ContentSizeFitter, accion_fitter);
                    }
                    if remove_fitter {
                        entity.content_size_fitter = None;
                        entity.components.retain(|c| c != "ContentSizeFitter");
                    }
                }

                // Sección AspectRatioFitter (Controles UI 2): el propio
                // RectTransform se ajusta a la proporción (none /
                // width_controls_height / height_controls_width /
                // fit_in_parent / envelope_parent).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.aspect_ratio_fitter.is_some()),
                        None => true,
                    };
                    if entity.aspect_ratio_fitter.is_some() && todos_tienen {
                        let mut modo_comun = entity.aspect_ratio_fitter.as_ref().map(|f| f.aspect_mode.clone());
                        let mut ratio_comun = entity.aspect_ratio_fitter.as_ref().map(|f| f.aspect_ratio);
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(f) = e.aspect_ratio_fitter.as_ref() {
                                    if modo_comun.as_deref() != Some(f.aspect_mode.as_str()) {
                                        modo_comun = None;
                                    }
                                    if ratio_comun != Some(f.aspect_ratio) {
                                        ratio_comun = None;
                                    }
                                }
                            }
                        }

                        let mut accion_aspect = AccionCabecera::Nada;
                        let mut remove_aspect = false;
                        let mut cambio_modo: Option<String> = None;
                        let mut cambio_ratio: Option<f32> = None;

                        seccion_componente(ui, "aspect_ratio_fitter", "▧ AspectRatioFitter", TipoComponente::AspectRatioFitter, true, self.portapapeles.as_ref(), &mut accion_aspect, |ui| {
                            let opciones = ["none", "width_controls_height", "height_controls_width", "fit_in_parent", "envelope_parent"];
                            let actual_m = modo_comun.clone().unwrap_or_else(|| "—".to_string());
                            egui::Grid::new(format!("aspect_fitter_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Modo de ajuste");
                                    egui::ComboBox::from_id_salt("aspect_fitter_mode_multi")
                                        .width(ui.available_width())
                                        .selected_text(actual_m)
                                        .show_ui(ui, |ui| {
                                            for v in opciones.iter() {
                                                if ui.selectable_label(modo_comun.as_deref() == Some(*v), *v).clicked() {
                                                    cambio_modo = Some((*v).to_string());
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Proporción");
                                    if let Some(v) = ratio_comun {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.01).range(0.01..=100.0)).changed() {
                                            cambio_ratio = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.end_row();
                                });
                        });

                        if accion_aspect == AccionCabecera::Quitar {
                            remove_aspect = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::AspectRatioFitter, accion_aspect);
                        }

                        if let Some(v) = cambio_modo {
                            if let Some(ref mut f) = entity.aspect_ratio_fitter {
                                f.aspect_mode = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut f) = e.aspect_ratio_fitter {
                                        f.aspect_mode = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_ratio {
                            if let Some(ref mut f) = entity.aspect_ratio_fitter {
                                f.aspect_ratio = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut f) = e.aspect_ratio_fitter {
                                        f.aspect_ratio = v;
                                    }
                                }
                            }
                        }

                        if remove_aspect {
                            entity.aspect_ratio_fitter = None;
                            entity.components.retain(|c| c != "AspectRatioFitter");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.aspect_ratio_fitter = None;
                                    e.components.retain(|c| c != "AspectRatioFitter");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_aspect = AccionCabecera::Nada;
                    let mut remove_aspect = false;
                    if let Some(ref mut f) = entity.aspect_ratio_fitter {
                        seccion_componente(ui, "aspect_ratio_fitter", "▧ AspectRatioFitter", TipoComponente::AspectRatioFitter, true, self.portapapeles.as_ref(), &mut accion_aspect, |ui| {
                            let opciones = ["none", "width_controls_height", "height_controls_width", "fit_in_parent", "envelope_parent"];
                            egui::Grid::new(format!("aspect_fitter_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Modo de ajuste");
                                    egui::ComboBox::from_id_salt("aspect_fitter_mode_single")
                                        .width(ui.available_width())
                                        .selected_text(f.aspect_mode.clone())
                                        .show_ui(ui, |ui| {
                                            for v in opciones.iter() {
                                                if ui.selectable_label(f.aspect_mode == *v, *v).clicked() {
                                                    f.aspect_mode = (*v).to_string();
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Proporción");
                                    ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut f.aspect_ratio).speed(0.01).range(0.01..=100.0));
                                    ui.end_row();
                                });
                        });
                    }
                    if accion_aspect == AccionCabecera::Quitar {
                        remove_aspect = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::AspectRatioFitter, accion_aspect);
                    }
                    if remove_aspect {
                        entity.aspect_ratio_fitter = None;
                        entity.components.retain(|c| c != "AspectRatioFitter");
                    }
                }

                // Sección GridLayoutGroup (V5b-3, G5): rejilla de celdas
                // de tamaño fijo (cell_size, spacing, padding, esquina y
                // eje de llenado, alineación del bloque, constraint).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.grid_layout_group.is_some()),
                        None => true,
                    };
                    if entity.grid_layout_group.is_some() && todos_tienen {
                        let g_primaria = entity.grid_layout_group.as_ref().unwrap();
                        let mut cell_comun = [Some(g_primaria.cell_size[0]), Some(g_primaria.cell_size[1])];
                        let mut spacing_comun = [Some(g_primaria.spacing[0]), Some(g_primaria.spacing[1])];
                        let mut padding_comun = [
                            Some(g_primaria.padding[0]),
                            Some(g_primaria.padding[1]),
                            Some(g_primaria.padding[2]),
                            Some(g_primaria.padding[3]),
                        ];
                        let mut start_corner_comun = Some(g_primaria.start_corner.clone());
                        let mut start_axis_comun = Some(g_primaria.start_axis.clone());
                        let mut alignment_comun = Some(g_primaria.alignment.clone());
                        let mut constraint_comun = Some(g_primaria.constraint.clone());
                        let mut constraint_count_comun = Some(g_primaria.constraint_count);
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(g) = e.grid_layout_group.as_ref() {
                                    for i in 0..2 {
                                        if cell_comun[i].is_some() && cell_comun[i] != Some(g.cell_size[i]) {
                                            cell_comun[i] = None;
                                        }
                                        if spacing_comun[i].is_some() && spacing_comun[i] != Some(g.spacing[i]) {
                                            spacing_comun[i] = None;
                                        }
                                    }
                                    for i in 0..4 {
                                        if padding_comun[i].is_some() && padding_comun[i] != Some(g.padding[i]) {
                                            padding_comun[i] = None;
                                        }
                                    }
                                    if start_corner_comun.as_deref() != Some(g.start_corner.as_str()) {
                                        start_corner_comun = None;
                                    }
                                    if start_axis_comun.as_deref() != Some(g.start_axis.as_str()) {
                                        start_axis_comun = None;
                                    }
                                    if alignment_comun.as_deref() != Some(g.alignment.as_str()) {
                                        alignment_comun = None;
                                    }
                                    if constraint_comun.as_deref() != Some(g.constraint.as_str()) {
                                        constraint_comun = None;
                                    }
                                    if constraint_count_comun.is_some() && constraint_count_comun != Some(g.constraint_count) {
                                        constraint_count_comun = None;
                                    }
                                }
                            }
                        }

                        let mut accion_grid = AccionCabecera::Nada;
                        let mut remove_grid = false;
                        let mut cambio_cell: [Option<f32>; 2] = [None; 2];
                        let mut cambio_spacing: [Option<f32>; 2] = [None; 2];
                        let mut cambio_padding: [Option<f32>; 4] = [None; 4];
                        let mut cambio_start_corner: Option<String> = None;
                        let mut cambio_start_axis: Option<String> = None;
                        let mut cambio_alignment: Option<String> = None;
                        let mut cambio_constraint: Option<String> = None;
                        let mut cambio_constraint_count: Option<u32> = None;

                        seccion_componente(ui, "grid_layout_group", "▦ GridLayoutGroup", TipoComponente::GridLayoutGroup, true, self.portapapeles.as_ref(), &mut accion_grid, |ui| {
                            ui.label("Padding [izq, arr, der, aba]");

                            egui::Grid::new(format!("grid_layout_grid_multi_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Tamaño celda:");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    for i in 0..2 {
                                        if let Some(v) = cell_comun[i] {
                                            let mut v_mut = v;
                                            if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                                cambio_cell[i] = Some(v_mut);
                                            }
                                        } else {
                                            ui.label("—");
                                        }
                                    }
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Espaciado:");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    for i in 0..2 {
                                        if let Some(v) = spacing_comun[i] {
                                            let mut v_mut = v;
                                            if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                                cambio_spacing[i] = Some(v_mut);
                                            }
                                        } else {
                                            ui.label("—");
                                        }
                                    }
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    if let Some(v) = padding_comun[0] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            cambio_padding[0] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    if let Some(v) = padding_comun[1] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            cambio_padding[1] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    if let Some(v) = padding_comun[2] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            cambio_padding[2] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    if let Some(v) = padding_comun[3] {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                            cambio_padding[3] = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                });
                                ui.end_row();

                            let combo_string = |ui: &mut Ui, etiqueta: &str, actual: &Option<String>, salt: &str, opciones: &[&str], cambio: &mut Option<String>| {
                                let texto = actual.clone().unwrap_or_else(|| "—".to_string());
                                etiqueta_fija(ui, etiqueta);
                                egui::ComboBox::from_id_salt(salt)
                                    .selected_text(texto)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for v in opciones.iter() {
                                            if ui.selectable_label(actual.as_deref() == Some(*v), *v).clicked() {
                                                *cambio = Some((*v).to_string());
                                            }
                                        }
                                    });
                                ui.end_row();
                            };
                            combo_string(
                                ui,
                                "Esquina inicio:",
                                &start_corner_comun,
                                "grid_start_corner_multi",
                                &["upper_left", "upper_right", "lower_left", "lower_right"],
                                &mut cambio_start_corner,
                            );
                            combo_string(
                                ui,
                                "Eje llenado:",
                                &start_axis_comun,
                                "grid_start_axis_multi",
                                &["horizontal", "vertical"],
                                &mut cambio_start_axis,
                            );
                            combo_string(
                                ui,
                                "Alineación:",
                                &alignment_comun,
                                "grid_alignment_multi",
                                &["upper_left", "upper_center", "upper_right", "middle_left", "center", "middle_right", "lower_left", "lower_center", "lower_right", "start", "end"],
                                &mut cambio_alignment,
                            );
                            combo_string(
                                ui,
                                "Constraint:",
                                &constraint_comun,
                                "grid_constraint_multi",
                                &["flexible", "fixed_column_count", "fixed_row_count"],
                                &mut cambio_constraint,
                            );

                                etiqueta_fija(ui, "Nº columnas/filas:");
                                if let Some(v) = constraint_count_comun {
                                    let mut v_mut = v;
                                    if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut)).changed() {
                                        cambio_constraint_count = Some(v_mut);
                                    }
                                } else {
                                    ui.label("—");
                                }
                                ui.end_row();
                            });
                        });

                        if accion_grid == AccionCabecera::Quitar {
                            remove_grid = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::GridLayoutGroup, accion_grid);
                        }

                        // Aplicar cambios de valor común a todas las seleccionadas.
                        for i in 0..2 {
                            if let Some(v) = cambio_cell[i] {
                                if let Some(ref mut g) = entity.grid_layout_group {
                                    g.cell_size[i] = v;
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut g) = e.grid_layout_group {
                                            g.cell_size[i] = v;
                                        }
                                    }
                                }
                            }
                        }
                        for i in 0..2 {
                            if let Some(v) = cambio_spacing[i] {
                                if let Some(ref mut g) = entity.grid_layout_group {
                                    g.spacing[i] = v;
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut g) = e.grid_layout_group {
                                            g.spacing[i] = v;
                                        }
                                    }
                                }
                            }
                        }
                        for i in 0..4 {
                            if let Some(v) = cambio_padding[i] {
                                if let Some(ref mut g) = entity.grid_layout_group {
                                    g.padding[i] = v;
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut g) = e.grid_layout_group {
                                            g.padding[i] = v;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_start_corner {
                            if let Some(ref mut g) = entity.grid_layout_group {
                                g.start_corner = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.grid_layout_group {
                                        g.start_corner = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_start_axis {
                            if let Some(ref mut g) = entity.grid_layout_group {
                                g.start_axis = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.grid_layout_group {
                                        g.start_axis = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_alignment {
                            if let Some(ref mut g) = entity.grid_layout_group {
                                g.alignment = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.grid_layout_group {
                                        g.alignment = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_constraint {
                            if let Some(ref mut g) = entity.grid_layout_group {
                                g.constraint = v.clone();
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.grid_layout_group {
                                        g.constraint = v.clone();
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_constraint_count {
                            if let Some(ref mut g) = entity.grid_layout_group {
                                g.constraint_count = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut g) = e.grid_layout_group {
                                        g.constraint_count = v;
                                    }
                                }
                            }
                        }

                        if remove_grid {
                            entity.grid_layout_group = None;
                            entity.components.retain(|c| c != "GridLayoutGroup");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.grid_layout_group = None;
                                    e.components.retain(|c| c != "GridLayoutGroup");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_grid = AccionCabecera::Nada;
                    let mut remove_grid = false;
                    if let Some(ref mut grid) = entity.grid_layout_group {
                        seccion_componente(ui, "grid_layout_group", "▦ GridLayoutGroup", TipoComponente::GridLayoutGroup, true, self.portapapeles.as_ref(), &mut accion_grid, |ui| {
                            ui.label("Padding [izq, arr, der, aba]");

                            egui::Grid::new(format!("grid_layout_grid_single_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                etiqueta_fija(ui, "Tamaño celda:");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.cell_size[0]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.cell_size[1]).speed(0.5));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "Espaciado:");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.spacing[0]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.spacing[1]).speed(0.5));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.padding[0]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.padding[1]).speed(0.5));
                                });
                                ui.end_row();
                                etiqueta_fija(ui, "");
                                ui.horizontal(|ui| {
                                    let ancho_mitad = (ui.available_width() - 8.0) / 2.0;
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.padding[2]).speed(0.5));
                                    ui.add_sized(egui::vec2(ancho_mitad, ui.spacing().interact_size.y), DragValue::new(&mut grid.padding[3]).speed(0.5));
                                });
                                ui.end_row();
                                for (etiqueta, campo, opciones) in [
                                    ("Esquina inicio:", &mut grid.start_corner, ["upper_left", "upper_right", "lower_left", "lower_right"].as_slice()),
                                    ("Eje llenado:", &mut grid.start_axis, ["horizontal", "vertical"].as_slice()),
                                    ("Alineación:", &mut grid.alignment, ["upper_left", "upper_center", "upper_right", "middle_left", "center", "middle_right", "lower_left", "lower_center", "lower_right", "start", "end"].as_slice()),
                                    ("Constraint:", &mut grid.constraint, ["flexible", "fixed_column_count", "fixed_row_count"].as_slice()),
                                ] {
                                    let salt = format!("grid_{}", etiqueta);
                                    let actual = campo.clone();
                                    etiqueta_fija(ui, etiqueta);
                                    egui::ComboBox::from_id_salt(salt)
                                        .selected_text(actual)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for v in opciones.iter() {
                                                if ui.selectable_label(*campo == *v, *v).clicked() {
                                                    *campo = (*v).to_string();
                                                }
                                            }
                                        });
                                    ui.end_row();
                                }
                                etiqueta_fija(ui, "Nº columnas/filas:");
                                ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut grid.constraint_count));
                                ui.end_row();
                            });
                        });
                    }
                    if accion_grid == AccionCabecera::Quitar {
                        remove_grid = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::GridLayoutGroup, accion_grid);
                    }
                    if remove_grid {
                        entity.grid_layout_group = None;
                        entity.components.retain(|c| c != "GridLayoutGroup");
                    }
                }

                // Sección RectMask2D (V5c, M1+M5): la máscara recorta a
                // sus descendientes con su rect menos el padding, con
                // borde suave `softness` (px de pantalla).
                                if es_multi {
                    let todos_tienen = match multi_entities.as_ref() {
                        Some(multi) => multi.iter().all(|e| e.rect_mask2d.is_some()),
                        None => true,
                    };
                    if entity.rect_mask2d.is_some() && todos_tienen {
                        let mask_primaria = entity.rect_mask2d.as_ref().unwrap();
                        let mut padding_comun = [
                            Some(mask_primaria.padding[0]),
                            Some(mask_primaria.padding[1]),
                            Some(mask_primaria.padding[2]),
                            Some(mask_primaria.padding[3]),
                        ];
                        let mut softness_comun = Some(mask_primaria.softness);
                        if let Some(multi) = multi_entities.as_ref() {
                            for e in multi.iter() {
                                if let Some(mask) = e.rect_mask2d.as_ref() {
                                    for i in 0..4 {
                                        if padding_comun[i].is_some() && padding_comun[i] != Some(mask.padding[i]) {
                                            padding_comun[i] = None;
                                        }
                                    }
                                    if softness_comun.is_some() && softness_comun != Some(mask.softness) {
                                        softness_comun = None;
                                    }
                                }
                            }
                        }

                        let mut accion_mask = AccionCabecera::Nada;
                        let mut remove_mask = false;
                        let mut cambio_padding: [Option<f32>; 4] = [None; 4];
                        let mut cambio_softness: Option<f32> = None;

                        seccion_componente(ui, "rect_mask2d", "▦ RectMask2D", TipoComponente::RectMask2D, true, self.portapapeles.as_ref(), &mut accion_mask, |ui| {
                            egui::Grid::new(format!("mask_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Padding:");
                                    ui.horizontal(|ui| {
                                        for i in 0..4 {
                                            if let Some(v) = padding_comun[i] {
                                                let mut v_mut = v;
                                                if ui.add(egui::DragValue::new(&mut v_mut).speed(0.5)).changed() {
                                                    cambio_padding[i] = Some(v_mut);
                                                }
                                            } else {
                                                ui.label("—");
                                            }
                                        }
                                        ui.label(RichText::new("[izq, arr, der, aba]").weak());
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Softness");
                                    if let Some(v) = softness_comun {
                                        let mut v_mut = v;
                                        if ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::DragValue::new(&mut v_mut).speed(0.1)).changed() {
                                            cambio_softness = Some(v_mut);
                                        }
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.end_row();
                                });
                        });

                        if accion_mask == AccionCabecera::Quitar {
                            remove_mask = true;
                        } else {
                            self.ejecutar_accion_cabecera(entity, TipoComponente::RectMask2D, accion_mask);
                        }

                        for i in 0..4 {
                            if let Some(v) = cambio_padding[i] {
                                if let Some(ref mut mask) = entity.rect_mask2d {
                                    mask.padding[i] = v;
                                }
                                if let Some(multi) = multi_entities.as_mut() {
                                    for e in multi.iter_mut() {
                                        if let Some(ref mut mask) = e.rect_mask2d {
                                            mask.padding[i] = v;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(v) = cambio_softness {
                            if let Some(ref mut mask) = entity.rect_mask2d {
                                mask.softness = v;
                            }
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    if let Some(ref mut mask) = e.rect_mask2d {
                                        mask.softness = v;
                                    }
                                }
                            }
                        }

                        if remove_mask {
                            entity.rect_mask2d = None;
                            entity.components.retain(|c| c != "RectMask2D");
                            if let Some(multi) = multi_entities.as_mut() {
                                for e in multi.iter_mut() {
                                    e.rect_mask2d = None;
                                    e.components.retain(|c| c != "RectMask2D");
                                }
                            }
                        }
                    }
                } else {
                    let mut accion_mask = AccionCabecera::Nada;
                    let mut remove_mask = false;
                    if let Some(ref mut mask) = entity.rect_mask2d {
                        seccion_componente(ui, "rect_mask2d", "▦ RectMask2D", TipoComponente::RectMask2D, true, self.portapapeles.as_ref(), &mut accion_mask, |ui| {
                            egui::Grid::new(format!("mask_grid_{}", entity.id))
                                .num_columns(2)
                                .min_col_width(ANCHO_ETIQUETA_INSPECTOR)
                                .spacing([6.0, 4.0])
                                .show(ui, |ui| {
                                    etiqueta_fija(ui, "Padding:");
                                    ui.horizontal(|ui| {
                                        for v in mask.padding.iter_mut() {
                                            ui.add(DragValue::new(v).speed(0.5));
                                        }
                                        ui.label(RichText::new("[izq, arr, der, aba]").weak());
                                    });
                                    ui.end_row();
                                    etiqueta_fija(ui, "Softness");
                                    ui.add_sized(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), DragValue::new(&mut mask.softness).speed(0.1));
                                    ui.end_row();
                                });
                        });
                    }
                    if accion_mask == AccionCabecera::Quitar {
                        remove_mask = true;
                    } else {
                        self.ejecutar_accion_cabecera(entity, TipoComponente::RectMask2D, accion_mask);
                    }
                    if remove_mask {
                        entity.rect_mask2d = None;
                        entity.components.retain(|c| c != "RectMask2D");
                    }
                }


                // ==========================================
                // 7. BOTÓN "AÑADIR COMPONENTE" ESTILO UNITY
                if self.modo_debug {
                    if let Some(otras) = multi_entities.as_ref() {
                        for ent in otras {
                            ui.collapsing(format!("Debug — {} (#{})", ent.name, ent.id), |ui| {
                                for (etiqueta, valor) in pares_debug_entidad(ent) {
                                    ui.label(
                                        RichText::new(format!("{etiqueta}: {valor}")).monospace(),
                                    );
                                }
                            });
                        }
                    }
                    ui.collapsing(format!("Debug — {} (#{})", entity.name, entity.id), |ui| {
                        for (etiqueta, valor) in pares_debug_entidad(entity) {
                            ui.label(
                                RichText::new(format!("{etiqueta}: {valor}")).monospace(),
                            );
                        }
                    });
                }
                // ==========================================
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    if !self.show_add_component_menu && !self.busqueda_componente.is_empty() {
                        // Cierre centralizado: cualquier camino que cierre
                        // el menú (toggle o elegir un componente) deja la
                        // búsqueda limpia para la próxima apertura.
                        self.busqueda_componente.clear();
                    }
                    if ui.button("➕ Añadir Componente").clicked() {
                        self.show_add_component_menu = !self.show_add_component_menu;
                        if self.show_add_component_menu {
                            // Al abrir, el ScrollArea baja solo hasta el
                            // menú: si no, en un Inspector largo el menú
                            // nace bajo el pliegue y parece que el botón
                            // no hace nada.
                            self.desplazar_a_menu = true;
                        } else {
                            self.busqueda_componente.clear();
                        }
                    }
                });

                if self.show_add_component_menu {
                    let respuesta_menu = ui.group(|ui| {
                        ui.label(RichText::new("Selecciona Componente a Añadir").strong());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.busqueda_componente)
                                .hint_text("Buscar componente…"),
                        );

                        let q = self.busqueda_componente.trim().to_lowercase();
                        let coincide = |nombre: &str| q.is_empty() || nombre.to_lowercase().contains(&q);
                        // Cabecera de categoría: solo si alguna entrada
                        // suya casa con la búsqueda.
                        let categoria = |ui: &mut Ui, nombre: &str, entradas: &[&str]| {
                            if entradas.iter().any(|e| coincide(e)) {
                                ui.add_space(4.0);
                                ui.label(RichText::new(nombre).strong().weak());
                            }
                        };

                        let mut hay_resultados = false;
                        hay_resultados |= coincide("MeshRenderer");
                        hay_resultados |= coincide("Rigidbody");
                        hay_resultados |= coincide("Box Collider");
                        hay_resultados |= coincide("Sphere Collider");
                        hay_resultados |= coincide("Capsule Collider");
                        hay_resultados |= coincide("Cylinder Collider");
                        hay_resultados |= coincide("Mesh Collider");
                        hay_resultados |= coincide("Script");
                        hay_resultados |= coincide("AudioSource");
                        hay_resultados |= coincide("CharacterController");
                        hay_resultados |= coincide("Camera");
                        hay_resultados |= coincide("Light");
                        hay_resultados |= coincide("Ambiente");
                        hay_resultados |= coincide("Post");
                        hay_resultados |= coincide("Canvas");
                        hay_resultados |= coincide("RectTransform");
                        hay_resultados |= coincide("Text");
                        hay_resultados |= coincide("Button");
                        hay_resultados |= coincide("Image");
                        hay_resultados |= coincide("RawImage");
                        hay_resultados |= coincide("InputField");
                        hay_resultados |= coincide("Toggle");
                        hay_resultados |= coincide("ToggleGroup");
                        hay_resultados |= coincide("Slider");
                        hay_resultados |= coincide("Scrollbar");
                        hay_resultados |= coincide("Dropdown");
                        hay_resultados |= coincide("Shadow");
                        hay_resultados |= coincide("Outline");
                        hay_resultados |= coincide("Mask");
                        hay_resultados |= coincide("ScrollRect");
                        hay_resultados |= coincide("Animator");
                        hay_resultados |= coincide("ParticleEmitter");
                        hay_resultados |= coincide("DragDrop");
                        hay_resultados |= coincide("LayoutGroup");
                        hay_resultados |= coincide("LayoutElement");
                        hay_resultados |= coincide("ContentSizeFitter");
                        hay_resultados |= coincide("AspectRatioFitter");
                        hay_resultados |= coincide("GridLayoutGroup");
                        hay_resultados |= coincide("RectMask2D");

                        if !hay_resultados && !q.is_empty() {
                            ui.label(RichText::new("Sin componentes que coincidan.").weak());
                        }

                        categoria(ui, "Mesh", &["MeshRenderer"]);
                        if coincide("MeshRenderer") && entity.mesh.is_none() && ui.button("◈ MeshRenderer & Material").clicked() {
                            entity.mesh = Some(MeshData::default());
                            entity.components.push("MeshRenderer".into());
                            entity.components.push("Material".into());
                            self.show_add_component_menu = false;
                        }

                        categoria(ui, "Animation", &["Animator", "ParticleEmitter"]);
                        if coincide("Animator") && entity.animator.is_none() && ui.button("▶ Animator").clicked() {
                            entity.animator = Some(AnimatorData::default());
                            entity.components.push("Animator".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("ParticleEmitter") && entity.particles.is_none() && ui.button("● ParticleEmitter").clicked() {
                            entity.particles = Some(ParticleEmitterData::default());
                            entity.components.push("ParticleEmitter".into());
                            self.show_add_component_menu = false;
                        }

                        categoria(ui, "Physics", &["Rigidbody", "Box Collider", "Sphere Collider", "Capsule Collider", "Cylinder Collider", "Mesh Collider", "CharacterController"]);
                        if entity.physics.is_none() {
                            if coincide("Rigidbody") && ui.button("⚙ Rigidbody").clicked() {
                                entity.physics = Some(PhysicsData {
                                    has_rigidbody: true,
                                    has_collider: false,
                                    ..PhysicsData::default()
                                });
                                entity.components.push("RigidBody".into());
                                self.show_add_component_menu = false;
                            }
                            // P3: cada collider es su componente; estas
                            // entradas crean la PhysicsData al vuelo.
                            if botones_collider_menu(ui, entity, &modelo_entidad, &q) {
                                self.show_add_component_menu = false;
                            }
                        } else if let Some(ref mut phys) = entity.physics {
                            if coincide("Rigidbody") && !phys.has_rigidbody && ui.button("⚙ Añadir Rigidbody").clicked() {
                                phys.has_rigidbody = true;
                                // Un cuerpo que era «Static» SOLO por no
                                // tener Rigidbody (el Collider solo nace
                                // estático) pasa a dinámico al añadirlo,
                                // como en Unity: si no, el Rigidbody nuevo
                                // quedaría fijo y no caería. Un tipo
                                // deliberado (Kinematic) no se toca.
                                if phys.body_type == "Static" {
                                    phys.body_type = "Dynamic".into();
                                }
                                entity.components.push("RigidBody".into());
                                self.show_add_component_menu = false;
                            }
                        }

                        // P3: con física ya presente, los colliders se
                        // añaden uno a uno y son repetibles (fuera del
                        // préstamo de `phys`, el helper toma la entidad).
                        if entity.physics.is_some()
                            && botones_collider_menu(ui, entity, &modelo_entidad, &q)
                        {
                            self.show_add_component_menu = false;
                        }

                        if coincide("CharacterController") && entity.character.is_none() && ui.button("♟ Character Controller").clicked() {
                            entity.character = Some(CharacterData::default());
                            entity.components.push("CharacterController".into());
                            self.show_add_component_menu = false;
                        }

                        categoria(ui, "Scripts", &["Script"]);
                        if coincide("Script") && ui.button("§ Script").clicked() {
                            entity.add_script(ScriptComponentData::default());
                            self.show_add_component_menu = false;
                        }

                        // Clases de script del proyecto y de la
                        // fachada, agrupadas por su [AddComponentMenu]
                        // (sin atributo: «Scripts/<Clase>»). La entidad
                        // admite un solo script: con uno puesto, estas
                        // entradas siempre salen: multi-script como
                        // Unity, añadir anexa sin tirar los demás.
                        if !self.clases_script.is_empty() {
                            let mut clases: Vec<&crate::panels::script_fields::ClaseScriptMenu> =
                                self.clases_script.iter().collect();
                            clases.sort_by(|a, b| {
                                let ruta = |c: &crate::panels::script_fields::ClaseScriptMenu| {
                                    c.add_component_menu.clone().unwrap_or_else(|| format!("Scripts/{}", c.name))
                                };
                                ruta(a)
                                    .cmp(&ruta(b))
                                    .then(a.add_component_order.cmp(&b.add_component_order))
                            });
                            for clase in clases {
                                let ruta = clase
                                    .add_component_menu
                                    .clone()
                                    .unwrap_or_else(|| format!("Scripts/{}", clase.name));
                                if (coincide(&clase.name) || coincide(&ruta))
                                    && ui.button(format!("§ {ruta}")).clicked() {
                                        entity.add_script(ScriptComponentData {
                                            class_name: clase.full_name.clone(),
                                            ..ScriptComponentData::default()
                                        });
                                        self.show_add_component_menu = false;
                                    }
                            }
                        }

                        categoria(ui, "Audio", &["AudioSource"]);
                        if coincide("AudioSource") && entity.audio.is_none() && ui.button("♫ AudioSource").clicked() {
                            entity.audio = Some(AudioSourceData::default());
                            entity.components.push("AudioSource".into());
                            self.show_add_component_menu = false;
                        }

                        categoria(ui, "Rendering", &["Camera", "Light", "Ambiente", "Post"]);
                        if coincide("Camera") && entity.camera.is_none() && ui.button("◎ Camera").clicked() {
                            entity.camera = Some(CameraData::default());
                            entity.components.push("Camera".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Light") && entity.light.is_none() && ui.button("☼ Light").clicked() {
                            entity.light = Some(LightData::default());
                            entity.components.push("Light".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Ambiente") && entity.ambient.is_none() && ui.button("◍ Ambiente").clicked() {
                            // Se inicializa con los valores heredados:
                            // añadir el componente no cambia el look
                            // de una escena actual (diseño G1 §5.1).
                            entity.ambient = Some(glass_core::scene::AmbientComponent {
                                sky: glass_core::scene::LEGACY_AMBIENT_SKY,
                                equator: glass_core::scene::LEGACY_AMBIENT_EQUATOR,
                                ground: glass_core::scene::LEGACY_AMBIENT_GROUND,
                                intensity: glass_core::scene::LEGACY_AMBIENT_INTENSITY_LIT,
                                skybox_material: None,
                            });
                            entity.components.push("Ambiente".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Post") && entity.post.is_none() && ui.button("◐ Post").clicked() {
                            entity.post = Some(glass_core::scene::PostComponent {
                                exposure: glass_core::scene::LEGACY_POST_EXPOSURE,
                                intensity: glass_core::scene::LEGACY_POST_INTENSITY,
                                vignette: glass_core::scene::LEGACY_POST_VIGNETTE,
                                ..Default::default()
                            });
                            entity.components.push("Post".into());
                            self.show_add_component_menu = false;
                        }

                        categoria(ui, "UI", &["Canvas", "RectTransform", "Text", "Button", "Image", "RawImage", "InputField", "Toggle", "ToggleGroup", "Slider", "Scrollbar", "Dropdown", "Shadow", "Outline", "Mask", "ScrollRect", "DragDrop", "LayoutGroup", "LayoutElement", "ContentSizeFitter", "AspectRatioFitter", "GridLayoutGroup", "RectMask2D"]);
                        if coincide("Canvas") && entity.canvas.is_none() && ui.button("▦ Canvas").clicked() {
                            entity.canvas = Some(CanvasData::default());
                            entity.components.push("Canvas".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("RectTransform") && entity.rect_transform.is_none() && ui.button("⊡ RectTransform").clicked() {
                            entity.rect_transform = Some(RectTransformData::default());
                            entity.components.push("RectTransform".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Text") && entity.ui_text.is_none() && ui.button("T Text (TMP)").clicked() {
                            entity.ui_text = Some(UITextData::default());
                            entity.components.push("Text".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Button") && entity.ui_button.is_none() && ui.button("◉ Button").clicked() {
                            entity.ui_button = Some(UIButtonData::default());
                            entity.components.push("Button".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Image") && entity.ui_image.is_none() && ui.button("▣ Image").clicked() {
                            entity.ui_image = Some(UIImageData::default());
                            entity.components.push("Image".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("RawImage") && entity.ui_raw_image.is_none() && ui.button("▣ RawImage").clicked() {
                            entity.ui_raw_image = Some(UIRawImageData::default());
                            entity.components.push("RawImage".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("InputField") && entity.ui_input_field.is_none() && ui.button("▭ InputField").clicked() {
                            entity.ui_input_field = Some(UIInputFieldData::default());
                            entity.components.push("InputField".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Toggle") && entity.ui_toggle.is_none() && ui.button("☑ Toggle").clicked() {
                            entity.ui_toggle = Some(UIToggleData::default());
                            entity.components.push("Toggle".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("ToggleGroup") && entity.ui_toggle_group.is_none() && ui.button("☑ ToggleGroup").clicked() {
                            entity.ui_toggle_group = Some(UIToggleGroupData::default());
                            entity.components.push("ToggleGroup".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Slider") && entity.ui_slider.is_none() && ui.button("▭ Slider").clicked() {
                            entity.ui_slider = Some(UISliderData::default());
                            entity.components.push("Slider".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Scrollbar") && entity.ui_scrollbar.is_none() && ui.button("▥ Scrollbar").clicked() {
                            entity.ui_scrollbar = Some(UIScrollbarData::default());
                            entity.components.push("Scrollbar".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Dropdown") && entity.ui_dropdown.is_none() && ui.button("▾ Dropdown").clicked() {
                            entity.ui_dropdown = Some(UIDropdownData::default());
                            entity.components.push("Dropdown".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Shadow") && entity.ui_shadow.is_none() && ui.button("◐ Shadow").clicked() {
                            entity.ui_shadow = Some(UIShadowData::default());
                            entity.components.push("Shadow".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Outline") && entity.ui_outline.is_none() && ui.button("▢ Outline").clicked() {
                            entity.ui_outline = Some(UIOutlineData::default());
                            entity.components.push("Outline".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("Mask") && entity.ui_mask.is_none() && ui.button("◐ Mask").clicked() {
                            entity.ui_mask = Some(UIMaskData::default());
                            entity.components.push("Mask".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("ScrollRect") && entity.ui_scroll_rect.is_none() && ui.button("◐ ScrollRect").clicked() {
                            entity.ui_scroll_rect = Some(UIScrollRectData::default());
                            entity.components.push("ScrollRect".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("DragDrop") && entity.ui_drag.is_none() && ui.button("✥ Drag & Drop").clicked() {
                            entity.ui_drag = Some(UIDragData::default());
                            entity.components.push("DragDrop".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("LayoutGroup") && entity.layout_group.is_none() && ui.button("▦ LayoutGroup").clicked() {
                            entity.layout_group = Some(LayoutGroupData::default());
                            entity.components.push("LayoutGroup".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("LayoutElement") && entity.layout_element.is_none() && ui.button("▧ LayoutElement").clicked() {
                            entity.layout_element = Some(LayoutElementData::default());
                            entity.components.push("LayoutElement".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("ContentSizeFitter") && entity.content_size_fitter.is_none() && ui.button("↔ ContentSizeFitter").clicked() {
                            entity.content_size_fitter = Some(ContentSizeFitterData::default());
                            entity.components.push("ContentSizeFitter".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("AspectRatioFitter") && entity.aspect_ratio_fitter.is_none() && ui.button("▧ AspectRatioFitter").clicked() {
                            entity.aspect_ratio_fitter = Some(UIAspectRatioFitterData::default());
                            entity.components.push("AspectRatioFitter".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("GridLayoutGroup") && entity.grid_layout_group.is_none() && ui.button("▦ GridLayoutGroup").clicked() {
                            entity.grid_layout_group = Some(GridLayoutGroupData::default());
                            entity.components.push("GridLayoutGroup".into());
                            self.show_add_component_menu = false;
                        }

                        if coincide("RectMask2D") && entity.rect_mask2d.is_none() && ui.button("▦ RectMask2D").clicked() {
                            entity.rect_mask2d = Some(RectMask2DData::default());
                            entity.components.push("RectMask2D".into());
                            self.show_add_component_menu = false;
                        }
                    });
                    if self.desplazar_a_menu {
                        // El menú nace bajo el botón: si el Inspector
                        // es largo, queda bajo el pliegue; bajar el
                        // ScrollArea hasta él en el mismo frame.
                        ui.scroll_to_rect(respuesta_menu.response.rect, Some(egui::Align::BOTTOM));
                        self.desplazar_a_menu = false;
                    }
                }
            });
        });

                if es_multi {
            if let Some(ref entidad_antes) = entidad_antes {
                let nombres_nuevos: Vec<String> = entity.components.iter()
                    .filter(|c| !entidad_antes.components.contains(*c))
                    .cloned()
                    .collect();

                if entidad_antes.mesh.is_none() && entity.mesh.is_some() {
                    let nuevo = entity.mesh.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.mesh.is_none() {
                                e.mesh = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.physics.is_none() && entity.physics.is_some() {
                    let nuevo = entity.physics.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.physics.is_none() {
                                e.physics = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.script.is_none() && entity.script.is_some() {
                    let nuevo = entity.script.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.script.is_none() {
                                e.script = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.script_data.is_none() && entity.script_data.is_some() {
                    let nuevo = entity.script_data.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.script_data.is_none() {
                                e.script_data = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.audio.is_none() && entity.audio.is_some() {
                    let nuevo = entity.audio.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.audio.is_none() {
                                e.audio = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.character.is_none() && entity.character.is_some() {
                    let nuevo = entity.character.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.character.is_none() {
                                e.character = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.camera.is_none() && entity.camera.is_some() {
                    let nuevo = entity.camera.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.camera.is_none() {
                                e.camera = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.light.is_none() && entity.light.is_some() {
                    let nuevo = entity.light.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.light.is_none() {
                                e.light = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.canvas.is_none() && entity.canvas.is_some() {
                    let nuevo = entity.canvas.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.canvas.is_none() {
                                e.canvas = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.rect_transform.is_none() && entity.rect_transform.is_some() {
                    let nuevo = entity.rect_transform.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.rect_transform.is_none() {
                                e.rect_transform = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.ui_text.is_none() && entity.ui_text.is_some() {
                    let nuevo = entity.ui_text.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.ui_text.is_none() {
                                e.ui_text = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.ui_button.is_none() && entity.ui_button.is_some() {
                    let nuevo = entity.ui_button.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.ui_button.is_none() {
                                e.ui_button = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.ui_image.is_none() && entity.ui_image.is_some() {
                    let nuevo = entity.ui_image.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.ui_image.is_none() {
                                e.ui_image = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.ui_input_field.is_none() && entity.ui_input_field.is_some() {
                    let nuevo = entity.ui_input_field.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.ui_input_field.is_none() {
                                e.ui_input_field = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.ui_drag.is_none() && entity.ui_drag.is_some() {
                    let nuevo = entity.ui_drag.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.ui_drag.is_none() {
                                e.ui_drag = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.layout_group.is_none() && entity.layout_group.is_some() {
                    let nuevo = entity.layout_group.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.layout_group.is_none() {
                                e.layout_group = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.layout_element.is_none() && entity.layout_element.is_some() {
                    let nuevo = entity.layout_element.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.layout_element.is_none() {
                                e.layout_element = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.content_size_fitter.is_none() && entity.content_size_fitter.is_some() {
                    let nuevo = entity.content_size_fitter.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.content_size_fitter.is_none() {
                                e.content_size_fitter = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.grid_layout_group.is_none() && entity.grid_layout_group.is_some() {
                    let nuevo = entity.grid_layout_group.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.grid_layout_group.is_none() {
                                e.grid_layout_group = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if entidad_antes.rect_mask2d.is_none() && entity.rect_mask2d.is_some() {
                    let nuevo = entity.rect_mask2d.clone();
                    if let Some(multi) = multi_entities.as_mut() {
                        for e in multi.iter_mut() {
                            if e.rect_mask2d.is_none() {
                                e.rect_mask2d = nuevo.clone();
                                for nombre in &nombres_nuevos {
                                    if !e.components.contains(nombre) {
                                        e.components.push(nombre.clone());
                                    }
                                }
                            }
                        }
                    }
                }

                // Rigidbody añadido sobre una física existente.
                if let Some(fisica_antes) = fisica_antes.as_ref() {
                    let rigido_ahora = entity.physics.as_ref().map(|p| p.has_rigidbody).unwrap_or(false);
                    if !fisica_antes.has_rigidbody && rigido_ahora {
                        if let Some(multi) = multi_entities.as_mut() {
                            for e in multi.iter_mut() {
                                let tiene_fisica = e.physics.is_some();
                                if let Some(ref mut phys) = e.physics {
                                    phys.has_rigidbody = true;
                                    if phys.body_type == "Static" {
                                        phys.body_type = "Dynamic".to_string();
                                    }
                                }
                                if tiene_fisica {
                                    let nombre = "RigidBody";
                                    if !e.components.contains(&nombre.to_string()) {
                                        e.components.push(nombre.to_string());
                                    }
                                }
                            }
                        }
                    }
                }

                // Colliders añadidos desde el menú de colliders.
                let colliders_antes = fisica_antes.as_ref().map(|p| p.colliders.len()).unwrap_or(0);
                if let Some(phys_primaria) = entity.physics.as_ref() {
                    if phys_primaria.colliders.len() > colliders_antes {
                        let nuevas_specs: Vec<_> =
                            phys_primaria.colliders[colliders_antes..].to_vec();
                        if let Some(multi) = multi_entities.as_mut() {
                            for e in multi.iter_mut() {
                                let mismo_modelo = e.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default() == modelo_antes.as_str();
                                if mismo_modelo {
                                    let tiene_fisica = e.physics.is_some();
                                    if let Some(ref mut phys) = e.physics {
                                        phys.colliders.extend(nuevas_specs.iter().cloned());
                                        phys.has_collider = true;
                                    }
                                    if tiene_fisica {
                                        let nombre = "Collider";
                                        if !e.components.contains(&nombre.to_string()) {
                                            e.components.push(nombre.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Modo de MeshCollider modificado.
                let mesh_antes = fisica_antes.as_ref().map(|p| p.mesh_collider);
                let mesh_ahora = entity.physics.as_ref().map(|p| p.mesh_collider);
                if mesh_antes != mesh_ahora {
                    if let Some(nuevo_modo) = mesh_ahora {
                        if let Some(multi) = multi_entities.as_mut() {
                            for e in multi.iter_mut() {
                                let mismo_modelo = e.mesh.as_ref().map(|m| m.model.clone()).unwrap_or_default() == modelo_antes.as_str();
                                if mismo_modelo {
                                    let tiene_fisica = e.physics.is_some();
                                    if let Some(ref mut phys) = e.physics {
                                        phys.mesh_collider = nuevo_modo;
                                    }
                                    if tiene_fisica {
                                        let nombre = "MeshCollider";
                                        if !e.components.contains(&nombre.to_string()) {
                                            e.components.push(nombre.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Confirmación y aplicación diferida de la reversión de prefab
        // (Fase C): la ventana vive en el panel y la reversión se aplica
        // aquí, con el préstamo mutable de la entidad ya soltado.
        let mut revertir_pendiente: Option<u64> = None;
        if let Some(id) = self.confirmando_revertir_prefab {
            if selected_id == Some(id) {
                let mut cerrar = false;
                egui::Window::new("↩ Revertir instancia")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            "Se descartarán los cambios de esta instancia y se \
                             re-expandirá desde su prefab.",
                        );
                        ui.horizontal(|ui| {
                            if ui.button("↩ Revertir").clicked() {
                                revertir_pendiente = Some(id);
                                cerrar = true;
                            }
                            if ui.button("Cancelar").clicked() {
                                cerrar = true;
                            }
                        });
                    });
                if cerrar {
                    self.confirmando_revertir_prefab = None;
                }
            } else {
                self.confirmando_revertir_prefab = None;
            }
        }
        if let Some(id) = revertir_pendiente {
            let raiz_proyecto = assets_root.parent().unwrap_or(assets_root);
            let fuente = scene.get_entity(id).and_then(|e| e.prefab_source.clone());
            let mensaje = match fuente
                .as_ref()
                .and_then(|f| glass_core::prefab::Prefab::cargar_desde_proyecto(raiz_proyecto, f))
            {
                Some(prefab) => match scene.revertir_instancia_prefab(id, &prefab) {
                    Ok(()) => format!("Instancia revertida a {}", fuente.unwrap_or_default()),
                    Err(e) => e,
                },
                None => "No se pudo cargar el prefab de origen".to_string(),
            };
            self.resultado_revertir_prefab = Some((id, mensaje));
        }

        // Acción diferida de overrides (Fase D): se ejecuta aquí, con el
        // préstamo mutable de la entidad ya soltado, igual que el revertir.
        if let Some((raiz_id, accion)) = self.accion_override_prefab.take() {
            let raiz_proyecto = assets_root.parent().unwrap_or(assets_root);
            let mensaje = ejecutar_accion_override(&mut scene, raiz_id, raiz_proyecto, accion);
            self.resultado_override_prefab = Some((raiz_id, mensaje));
        }
    }
}

/// Acción sobre una entrada (o sobre todas) del diff de una instancia de
/// prefab (Fase D). Se pide desde la UI y se ejecuta en el handler.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AccionOverridePrefab {
    RevertirPropiedad { local_id: u64, path: String },
    AplicarPropiedad { local_id: u64, path: String },
    LimpiarHuerfana { local_id: u64, path: String },
    RevertirAnadida { padre_local_id: Option<u64>, nombre: String, indice: usize },
    AplicarAnadida { padre_local_id: Option<u64>, nombre: String, indice: usize },
    RevertirQuitada { local_id: u64 },
    AplicarQuitada { local_id: u64 },
    RevertirTodo,
    AplicarTodo,
}

/// Estado de una instancia de prefab frente a su asset (Fase C).
#[derive(Debug, Clone, PartialEq, Eq)]
enum EstadoInstanciaPrefab {
    /// El asset no se encuentra en el proyecto.
    VinculoRoto,
    /// La huella del subárbol coincide con la guardada al instanciar.
    Intacta,
    /// La huella difiere: la instancia tiene cambios locales.
    Modificada,
}

/// Estado del vínculo de la entidad `raiz_id`: `None` si no existe o no
/// es raíz de una instancia de prefab.
/// Recorre en preorden la parte vinculada de la instancia `raiz_id`, con
/// el criterio de `SceneState::calcular_diff_prefab`: un hijo está
/// vinculado si tiene `prefab_local_id`, no es raíz de otra instancia
/// (frontera) y su local_id no se ha visto antes en el recorrido. El
/// conjunto de vistos se siembra con el local_id de la raíz. Por cada hijo
/// NO vinculado (raíz de una añadida) llama a `anadida(padre, padre_es_raiz,
/// hijo)` y no baja por él. Devuelve local_id → id de escena de las
/// vinculadas (sin la raíz).
fn recorrer_vinculadas<'a>(
    entities: &'a [glass_core::EntityData],
    raiz_id: u64,
    mut anadida: impl FnMut(&'a glass_core::EntityData, bool, &'a glass_core::EntityData),
) -> std::collections::HashMap<u64, u64> {
    use glass_core::EntityData;
    use std::collections::{HashMap, HashSet};

    let por_id: HashMap<u64, &'a EntityData> = entities.iter().map(|e| (e.id, e)).collect();
    let mut mapa = HashMap::new();
    let Some(raiz) = por_id.get(&raiz_id).copied() else {
        return mapa;
    };
    let mut vistos: HashSet<u64> = raiz.prefab_local_id.into_iter().collect();
    // Pila de (nodo, padre). Los hijos se apilan en orden inverso para
    // visitarlos en el orden de `children` (preorden real: el local_id se
    // marca como visto al visitar el nodo, no al apilarlo).
    let mut pila: Vec<(&'a EntityData, &'a EntityData)> = raiz
        .children
        .iter()
        .rev()
        .filter_map(|id| por_id.get(id).map(|h| (*h, raiz)))
        .collect();
    while let Some((nodo, padre)) = pila.pop() {
        let vinculado = nodo.prefab_source.is_none()
            && nodo.prefab_local_id.is_some_and(|l| vistos.insert(l));
        if vinculado {
            if let Some(l) = nodo.prefab_local_id {
                mapa.insert(l, nodo.id);
            }
            pila.extend(
                nodo.children
                    .iter()
                    .rev()
                    .filter_map(|id| por_id.get(id).map(|h| (*h, nodo))),
            );
        } else {
            anadida(padre, padre.id == raiz_id, nodo);
        }
    }
    mapa
}

/// Fase D: localiza la raíz de la `indice`-ésima entidad añadida bajo el
/// padre vinculado `padre_local_id` dentro del subárbol de `raiz_id`:
/// una añadida es la primera entidad sin vínculo válido de su rama
/// (sin local_id, raíz de otra instancia o local_id repetido), con el
/// mismo criterio que `SceneState::calcular_diff_prefab`. Devuelve su
/// id de escena.
fn localizar_anadida(
    entities: &[glass_core::EntityData],
    raiz_id: u64,
    padre_local_id: Option<u64>,
    nombre: &str,
    indice: usize,
) -> Option<u64> {
    let mut cuenta = 0usize;
    let mut encontrada = None;
    recorrer_vinculadas(entities, raiz_id, |padre, padre_es_raiz, hijo| {
        if encontrada.is_some() {
            return;
        }
        // La raíz cuenta con su propio local_id; `None` en el diff también
        // designa a la raíz (mismo convenio que `Prefab::anadir_entidad`).
        let casa_padre = padre.prefab_local_id == padre_local_id
            || (padre_es_raiz && padre_local_id.is_none());
        if casa_padre && hijo.name == nombre {
            if cuenta == indice {
                encontrada = Some(hijo.id);
            }
            cuenta += 1;
        }
    });
    encontrada
}

/// Ids de escena del subárbol completo de `raiz_id` en preorden (incluye
/// instancias anidadas). Tolera ciclos e ids colgantes.
fn subarbol_preorden(entities: &[glass_core::EntityData], raiz_id: u64) -> Vec<u64> {
    use std::collections::{HashMap, HashSet};

    let por_id: HashMap<u64, &glass_core::EntityData> =
        entities.iter().map(|e| (e.id, e)).collect();
    let mut orden = Vec::new();
    let mut vistos = HashSet::new();
    let mut pila = vec![raiz_id];
    while let Some(id) = pila.pop() {
        if !vistos.insert(id) {
            continue;
        }
        let Some(e) = por_id.get(&id) else { continue };
        orden.push(id);
        pila.extend(e.children.iter().rev().copied());
    }
    orden
}

/// Entidad del asset con ese id local (la raíz incluida).
fn entidad_asset(
    asset: &glass_core::prefab::Prefab,
    local_id: u64,
) -> Option<&glass_core::EntityData> {
    if asset.root_entity.id == local_id {
        Some(&asset.root_entity)
    } else {
        asset.descendant_entities.iter().find(|e| e.id == local_id)
    }
}

/// Recorta `texto` a `max` caracteres (no bytes) con elipsis.
fn truncar_texto(texto: &str, max: usize) -> String {
    if texto.chars().count() <= max {
        texto.to_string()
    } else {
        let mut s: String = texto.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// Ejecuta una acción de overrides sobre la instancia `raiz_id` y devuelve
/// el mensaje de resultado para el Inspector (Fase D).
fn ejecutar_accion_override(
    scene: &mut SceneState,
    raiz_id: u64,
    raiz_proyecto: &Path,
    accion: AccionOverridePrefab,
) -> String {
    let Some(fuente) = scene.get_entity(raiz_id).and_then(|e| e.prefab_source.clone()) else {
        return "La entidad ya no es raíz de una instancia de prefab".to_string();
    };
    let Some(asset) = glass_core::prefab::Prefab::cargar_desde_proyecto(raiz_proyecto, &fuente)
    else {
        return format!("Vínculo roto: no se pudo cargar {fuente}");
    };
    let mut ctx = CtxOverride { scene, raiz_id, raiz_proyecto, fuente, asset };

    use AccionOverridePrefab as A;
    let resultado: Result<String, String> = match accion {
        A::RevertirPropiedad { local_id, path } => ctx
            .revertir_propiedad(local_id, &path)
            .map(|()| "Override revertido".to_string()),
        A::AplicarPropiedad { local_id, path } => ctx
            .aplicar_propiedad(local_id, &path)
            .map(|()| "Override aplicado al prefab".to_string()),
        A::LimpiarHuerfana { local_id, path } => {
            ctx.quitar_propiedad(local_id, &path);
            Ok("Override huérfano limpiado".to_string())
        }
        A::RevertirAnadida { padre_local_id, nombre, indice } => ctx
            .revertir_anadida(padre_local_id, &nombre, indice)
            .map(|()| "Override revertido: entidad añadida eliminada".to_string()),
        A::AplicarAnadida { padre_local_id, nombre, indice } => ctx
            .aplicar_anadida(padre_local_id, &nombre, indice)
            .map(|()| "Override aplicado al prefab: entidad añadida".to_string()),
        A::RevertirQuitada { local_id } => ctx
            .revertir_quitada(local_id)
            .map(|()| "Override revertido: entidad restaurada".to_string()),
        A::AplicarQuitada { local_id } => ctx
            .aplicar_quitada(local_id)
            .map(|()| "Override aplicado al prefab: entidad eliminada".to_string()),
        A::RevertirTodo => ctx.ejecutar_todo(false, "Overrides revertidos"),
        A::AplicarTodo => ctx.ejecutar_todo(true, "Overrides aplicados al prefab"),
    };
    ctx.limpiar_si_vacio();
    resultado.unwrap_or_else(|e| e)
}

/// Estado de trabajo de una acción de overrides: la escena, la raíz de la
/// instancia y el asset cargado (se reutiliza entre pasos de un «todo»).
struct CtxOverride<'a> {
    scene: &'a mut SceneState,
    raiz_id: u64,
    raiz_proyecto: &'a Path,
    fuente: String,
    asset: glass_core::prefab::Prefab,
}

impl CtxOverride<'_> {
    /// Id de escena de la entidad vinculada con ese local_id. La raíz del
    /// asset casa con la raíz de la instancia; el resto se busca en la
    /// parte vinculada, sin entrar en instancias anidadas.
    fn id_escena_de_local(&self, local_id: u64) -> Option<u64> {
        if local_id == self.asset.root_entity.id {
            return Some(self.raiz_id);
        }
        recorrer_vinculadas(&self.scene.entities, self.raiz_id, |_, _, _| {})
            .get(&local_id)
            .copied()
    }

    /// Profundidad de una entidad en el asset (0 = raíz); acotada por si
    /// el asset trae un ciclo.
    fn profundidad_asset(&self, local_id: u64) -> usize {
        let mut d = 0;
        let mut actual = entidad_asset(&self.asset, local_id);
        while let Some(p) = actual.and_then(|e| e.parent) {
            d += 1;
            if d > 10_000 {
                break;
            }
            actual = entidad_asset(&self.asset, p);
        }
        d
    }

    /// Descarta los cambios en memoria del asset recargándolo de disco,
    /// para que un fallo a medias no se cuele en un guardado posterior.
    fn descartar_cambios_asset(&mut self) {
        if let Some(a) =
            glass_core::prefab::Prefab::cargar_desde_proyecto(self.raiz_proyecto, &self.fuente)
        {
            self.asset = a;
        }
    }

    /// Guarda el asset en su ruta real y actualiza el hash de la raíz.
    fn guardar_asset(&mut self) -> Result<(), String> {
        let Some(ruta) = glass_core::prefab::Prefab::resolver_ruta(self.raiz_proyecto, &self.fuente)
        else {
            self.descartar_cambios_asset();
            return Err("Vínculo roto: no se encuentra el asset".to_string());
        };
        if let Err(e) = self.asset.save_to_file(&ruta) {
            self.descartar_cambios_asset();
            return Err(format!("No se pudo guardar el prefab: {e}"));
        }
        let huella = self.asset.huella();
        if let Some(r) = self.scene.get_entity_mut(self.raiz_id) {
            r.prefab_hash = Some(huella);
        }
        Ok(())
    }

    fn quitar_propiedad(&mut self, local_id: u64, path: &str) {
        if let Some(d) = self
            .scene
            .get_entity_mut(self.raiz_id)
            .and_then(|r| r.prefab_overrides.as_mut())
        {
            d.propiedades.retain(|p| !(p.local_id == local_id && p.path == path));
        }
    }

    /// Quita la añadida y corre un puesto las de su grupo (mismo padre y
    /// nombre) con índice mayor: la entidad deja de contar como añadida.
    fn quitar_anadida(&mut self, padre: Option<u64>, nombre: &str, indice: usize) {
        if let Some(d) = self
            .scene
            .get_entity_mut(self.raiz_id)
            .and_then(|r| r.prefab_overrides.as_mut())
        {
            d.anadidas.retain(|a| {
                !(a.padre_local_id == padre && a.nombre == nombre && a.indice == indice)
            });
            for a in d.anadidas.iter_mut() {
                if a.padre_local_id == padre && a.nombre == nombre && a.indice > indice {
                    a.indice -= 1;
                }
            }
        }
    }

    fn quitar_quitadas(&mut self, locales: &[u64]) {
        if let Some(d) = self
            .scene
            .get_entity_mut(self.raiz_id)
            .and_then(|r| r.prefab_overrides.as_mut())
        {
            d.quitadas.retain(|l| !locales.contains(l));
        }
    }

    fn limpiar_si_vacio(&mut self) {
        if let Some(r) = self.scene.get_entity_mut(self.raiz_id) {
            if r.prefab_overrides.as_ref().is_some_and(|d| d.esta_vacia()) {
                r.prefab_overrides = None;
            }
        }
    }

    fn revertir_propiedad(&mut self, local_id: u64, path: &str) -> Result<(), String> {
        let origen =
            entidad_asset(&self.asset, local_id).ok_or("la entidad ya no existe en el prefab")?;
        let valor = glass_core::prefab::valor_en_path(origen, path)
            .ok_or_else(|| format!("el prefab no define «{path}»"))?;
        let destino = self
            .id_escena_de_local(local_id)
            .ok_or("la entidad no está en la instancia")?;
        let entidad = self
            .scene
            .get_entity_mut(destino)
            .ok_or("la entidad no está en la instancia")?;
        glass_core::prefab::escribir_path(entidad, path, &valor)?;
        self.quitar_propiedad(local_id, path);
        Ok(())
    }

    fn aplicar_propiedad(&mut self, local_id: u64, path: &str) -> Result<(), String> {
        let valor = self
            .scene
            .get_entity(self.raiz_id)
            .and_then(|r| r.prefab_overrides.as_ref())
            .and_then(|d| {
                d.propiedades
                    .iter()
                    .find(|p| p.local_id == local_id && p.path == path)
            })
            .map(|p| p.valor.clone())
            .ok_or("el override ya no está en el diff")?;
        if let Err(e) = self.asset.aplicar_propiedad(local_id, path, &valor) {
            self.descartar_cambios_asset();
            return Err(e);
        }
        self.guardar_asset()?;
        self.quitar_propiedad(local_id, path);
        Ok(())
    }

    fn revertir_anadida(&mut self, padre: Option<u64>, nombre: &str, indice: usize) -> Result<(), String> {
        let id = localizar_anadida(&self.scene.entities, self.raiz_id, padre, nombre, indice)
            .ok_or("no se encuentra la entidad añadida en la escena")?;
        let borrar: std::collections::HashSet<u64> =
            subarbol_preorden(&self.scene.entities, id).into_iter().collect();
        self.scene.entities.retain(|e| !borrar.contains(&e.id));
        for e in self.scene.entities.iter_mut() {
            e.children.retain(|c| !borrar.contains(c));
        }
        self.quitar_anadida(padre, nombre, indice);
        Ok(())
    }

    fn aplicar_anadida(&mut self, padre: Option<u64>, nombre: &str, indice: usize) -> Result<(), String> {
        let id = localizar_anadida(&self.scene.entities, self.raiz_id, padre, nombre, indice)
            .ok_or("no se encuentra la entidad añadida en la escena")?;
        let orden = subarbol_preorden(&self.scene.entities, id);
        // Copia de los datos antes de tocar el asset; también comprueba que
        // no haya instancias anidadas, cuyo vínculo se rompería.
        let mut datos_orden = Vec::with_capacity(orden.len());
        for eid in &orden {
            let e = self
                .scene
                .get_entity(*eid)
                .ok_or("el subárbol añadido cambió durante la operación")?;
            if e.prefab_source.is_some() {
                return Err("no se puede aplicar una instancia de prefab anidada".to_string());
            }
            let mut datos = e.clone();
            datos.children.clear();
            datos.prefab_local_id = None;
            datos_orden.push((*eid, e.parent, datos));
        }
        // id de escena → local asignado en el asset.
        let mut asignados: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        for (eid, padre_escena, datos) in &datos_orden {
            let padre_local = if *eid == id {
                padre
            } else {
                match padre_escena.and_then(|p| asignados.get(&p).copied()) {
                    Some(l) => Some(l),
                    None => {
                        self.descartar_cambios_asset();
                        return Err("subárbol añadido inconsistente".to_string());
                    }
                }
            };
            match self.asset.anadir_entidad(datos.clone(), padre_local) {
                Ok(l) => {
                    asignados.insert(*eid, l);
                }
                Err(e) => {
                    self.descartar_cambios_asset();
                    return Err(e);
                }
            }
        }
        self.guardar_asset()?;
        for (eid, local) in asignados {
            if let Some(e) = self.scene.get_entity_mut(eid) {
                e.prefab_local_id = Some(local);
            }
        }
        self.quitar_anadida(padre, nombre, indice);
        Ok(())
    }

    fn revertir_quitada(&mut self, local_id: u64) -> Result<(), String> {
        // Ya restaurada (p. ej. al revertir antes una quitada ancestro).
        if self.id_escena_de_local(local_id).is_some() {
            self.quitar_quitadas(&[local_id]);
            return Ok(());
        }
        let mut todas = Vec::with_capacity(1 + self.asset.descendant_entities.len());
        todas.push(self.asset.root_entity.clone());
        todas.extend(self.asset.descendant_entities.iter().cloned());
        let nodos = glass_core::prefab::recorrer_subarbol(&todas, local_id);
        let primero = nodos.first().ok_or("la entidad ya no existe en el prefab")?;
        let padre_asset = primero.e.parent.ok_or("la raíz del prefab no se puede restaurar")?;
        let padre_escena = self
            .id_escena_de_local(padre_asset)
            .ok_or("su padre tampoco está en la instancia: revierte antes esa quitada")?;

        // Se construye todo antes de tocar la escena para no dejarla a medias.
        let mut mapa: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        mapa.insert(padre_asset, padre_escena);
        let mut siguiente = self.scene.next_entity_id;
        let mut nuevas = Vec::with_capacity(nodos.len());
        let mut locales = Vec::with_capacity(nodos.len());
        for nodo in &nodos {
            let mut nueva = nodo.e.clone();
            let local = nueva.id;
            // Preorden: el padre ya está en el mapa.
            let padre = nueva
                .parent
                .and_then(|p| mapa.get(&p).copied())
                .ok_or("subárbol del prefab inconsistente")?;
            nueva.id = siguiente;
            siguiente += 1;
            nueva.parent = Some(padre);
            nueva.children.clear();
            nueva.prefab_local_id = Some(local);
            mapa.insert(local, nueva.id);
            locales.push(local);
            nuevas.push(nueva);
        }
        self.scene.next_entity_id = siguiente;
        for nueva in nuevas {
            if let Some(p) = nueva.parent.and_then(|p| self.scene.get_entity_mut(p)) {
                p.children.push(nueva.id);
            }
            self.scene.entities.push(nueva);
        }
        // Las quitadas descendientes quedan restauradas con el subárbol.
        self.quitar_quitadas(&locales);
        Ok(())
    }

    fn aplicar_quitada(&mut self, local_id: u64) -> Result<(), String> {
        // Si ya no está en el asset la eliminó un ancestro: solo se limpia.
        if entidad_asset(&self.asset, local_id).is_some() {
            if let Err(e) = self.asset.eliminar_entidad(local_id) {
                self.descartar_cambios_asset();
                return Err(e);
            }
            self.guardar_asset()?;
        }
        self.quitar_quitadas(&[local_id]);
        Ok(())
    }

    /// Aplica o revierte todas las entradas sobre una copia del diff;
    /// anota los errores y sigue con el resto.
    fn ejecutar_todo(&mut self, aplicar: bool, ok: &str) -> Result<String, String> {
        let Some(diff) = self
            .scene
            .get_entity(self.raiz_id)
            .and_then(|r| r.prefab_overrides.clone())
        else {
            return Ok("La instancia no tiene overrides".to_string());
        };
        let mut errores: Vec<String> = Vec::new();

        for p in &diff.propiedades {
            let r = if p.huerfana {
                // Una huérfana no se puede aplicar; al revertir todo se limpia.
                if !aplicar {
                    self.quitar_propiedad(p.local_id, &p.path);
                }
                Ok(())
            } else if aplicar {
                self.aplicar_propiedad(p.local_id, &p.path)
            } else {
                self.revertir_propiedad(p.local_id, &p.path)
            };
            if let Err(e) = r {
                errores.push(format!("{} · {}: {e}", p.local_id, p.path));
            }
        }

        // Índice descendente: el corrimiento de índices al quitar una
        // añadida no afecta a las que quedan por procesar.
        let mut anadidas: Vec<_> = diff.anadidas.iter().collect();
        anadidas.sort_by_key(|a| std::cmp::Reverse(a.indice));
        for a in anadidas {
            let r = if aplicar {
                self.aplicar_anadida(a.padre_local_id, &a.nombre, a.indice)
            } else {
                self.revertir_anadida(a.padre_local_id, &a.nombre, a.indice)
            };
            if let Err(e) = r {
                errores.push(format!("+ {}: {e}", a.nombre));
            }
        }

        let mut quitadas = diff.quitadas.clone();
        if !aplicar {
            // Padres antes que hijos: el hijo se reinserta bajo su padre.
            quitadas.sort_by_key(|l| self.profundidad_asset(*l));
        }
        for l in quitadas {
            let r = if aplicar {
                self.aplicar_quitada(l)
            } else {
                self.revertir_quitada(l)
            };
            if let Err(e) = r {
                errores.push(format!("− local {l}: {e}"));
            }
        }

        if errores.is_empty() {
            Ok(ok.to_string())
        } else {
            Err(format!("{ok} con errores: {}", errores.join("; ")))
        }
    }
}

fn estado_instancia_prefab(
    scene: &SceneState,
    raiz_id: u64,
    raiz_proyecto: &Path,
) -> Option<EstadoInstanciaPrefab> {
    let raiz = scene.get_entity(raiz_id)?;
    let fuente = raiz.prefab_source.as_ref()?;
    let hash_guardado = raiz.prefab_hash.clone();
    // Solo existencia: el contenido del asset no hace falta para el
    // estado (la huella se compara con el hash guardado) y parsearlo
    // entero en cada repintado del Inspector saldría caro.
    match glass_core::prefab::Prefab::resolver_ruta(raiz_proyecto, fuente) {
        None => Some(EstadoInstanciaPrefab::VinculoRoto),
        Some(_) => {
            // La clave es el id LOCAL del asset, no el id de escena: el
            // hash guardado se calculó con ids locales al instanciar, y
            // ambos solo coinciden por casualidad en escenas vacías (la
            // misma clave que usa `refrescar_instancias_prefab`).
            let huella_actual = glass_core::prefab::huella_subarbol(
                scene.entities.iter(),
                raiz_id,
                |e| e.prefab_local_id.unwrap_or(u64::MAX),
            );
            if Some(huella_actual) == hash_guardado {
                return Some(EstadoInstanciaPrefab::Intacta);
            }
            // Una raíz ANIDADA guarda en `prefab_local_id` su hueco en el
            // asset exterior, no su id en el suyo: su huella con la clave
            // de arriba nunca coincide. Solo en ese caso (la comparación
            // directa falló) se carga el asset para reclavear la raíz con
            // su id en su propio asset.
            let es_anidada = scene
                .entities
                .iter()
                .filter(|e| e.prefab_source.is_some() && e.id != raiz_id)
                .any(|otra| {
                    glass_core::prefab::recorrer_subarbol(scene.entities.iter(), otra.id)
                        .iter()
                        .any(|n| n.e.id == raiz_id)
                });
            if es_anidada {
                if let Some(asset) =
                    glass_core::prefab::Prefab::cargar_desde_proyecto(raiz_proyecto, fuente)
                {
                    let id_raiz_asset = asset.root_entity.id;
                    let huella_anidada = glass_core::prefab::huella_subarbol(
                        scene.entities.iter(),
                        raiz_id,
                        |e| {
                            if e.id == raiz_id {
                                id_raiz_asset
                            } else {
                                e.prefab_local_id.unwrap_or(u64::MAX)
                            }
                        },
                    );
                    if Some(huella_anidada) == hash_guardado {
                        return Some(EstadoInstanciaPrefab::Intacta);
                    }
                }
            }
            Some(EstadoInstanciaPrefab::Modificada)
        }
    }
}

pub(crate) fn podar_ids_fijados(ids: &mut Vec<u64>, primaria: &mut Option<u64>, existentes: &[u64]) {
    ids.retain(|id| existentes.contains(id));
    if ids.is_empty() {
        *primaria = None;
    } else {
        match *primaria {
            Some(id) if ids.contains(&id) => {}
            _ => *primaria = ids.last().copied(),
        }
    }
}

pub(crate) fn ids_efectivos<'a>(fijado: bool, fijados: &'a [u64], seleccion: &'a [u64]) -> &'a [u64] {
    if fijado {
        fijados
    } else {
        seleccion
    }
}

pub(crate) fn par_json<T: serde::Serialize>(valor: &T) -> String {
    serde_json::to_string(valor).unwrap_or_else(|_| "<sin serializar>".to_string())
}

pub(crate) fn pares_debug_entidad(ent: &EntityData) -> Vec<(String, String)> {
    let mut pares = Vec::new();
    pares.push(("id".to_string(), format!("{}", ent.id)));
    pares.push(("parent".to_string(), format!("{:?}", ent.parent)));
    pares.push(("children".to_string(), format!("{:?}", ent.children)));
    pares.push((
        "prefab_source".to_string(),
        ent.prefab_source
            .as_ref()
            .map(|valor| valor.to_string())
            .unwrap_or_else(|| "<ninguno>".to_string()),
    ));
    pares.push((
        "prefab_hash".to_string(),
        ent.prefab_hash
            .as_ref()
            .map(|valor| valor.to_string())
            .unwrap_or_else(|| "<ninguno>".to_string()),
    ));
    pares.push((
        "prefab_local_id".to_string(),
        ent.prefab_local_id
            .as_ref()
            .map(|valor| valor.to_string())
            .unwrap_or_else(|| "<ninguno>".to_string()),
    ));
    pares.push(("active".to_string(), format!("{}", ent.active)));
    pares.push(("is_static".to_string(), format!("{}", ent.is_static)));
    pares.push(("tag".to_string(), ent.tag.clone()));
    pares.push(("layer".to_string(), ent.layer.clone()));
    pares.push(("transform".to_string(), par_json(&ent.transform)));

    if let Some(valor) = &ent.mesh {
        pares.push(("mesh".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.script {
        pares.push(("script".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.script_data {
        pares.push(("script_data".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.physics {
        pares.push(("physics".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.character {
        pares.push(("character".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.audio {
        pares.push(("audio".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.particles {
        pares.push(("particles".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.camera {
        pares.push(("camera".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.light {
        pares.push(("light".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.light_profile {
        pares.push(("light_profile".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.fog {
        pares.push(("fog".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.canvas {
        pares.push(("canvas".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.rect_transform {
        pares.push(("rect_transform".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.ui_text {
        pares.push(("ui_text".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.ui_button {
        pares.push(("ui_button".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.ui_input_field {
        pares.push(("ui_input_field".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.ui_image {
        pares.push(("ui_image".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.ui_drag {
        pares.push(("ui_drag".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.layout_group {
        pares.push(("layout_group".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.layout_element {
        pares.push(("layout_element".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.content_size_fitter {
        pares.push(("content_size_fitter".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.grid_layout_group {
        pares.push(("grid_layout_group".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.rect_mask2d {
        pares.push(("rect_mask2d".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.animator {
        pares.push(("animator".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.portal {
        pares.push(("portal".to_string(), par_json(valor)));
    }
    if let Some(valor) = &ent.prefab_overrides {
        pares.push(("prefab_overrides".to_string(), par_json(valor)));
    }

    pares
}

#[cfg(test)]
mod tests {
    #[test]
    fn pares_debug_entidad_incluye_identidad_y_script_data() {
        let mut ent = EntityData::new(7, "Entidad".to_string(), Vec::new());
        ent.parent = Some(3);
        ent.children = vec![8];
        let script_data = ScriptComponentData::default();
        let script_data_json = super::par_json(&script_data);
        ent.script_data = Some(script_data);

        let pares = super::pares_debug_entidad(&ent);
        assert!(pares.iter().any(|(etiqueta, valor)| etiqueta == "id" && valor == "7"));
        assert!(pares.iter().any(|(etiqueta, valor)| etiqueta == "parent" && valor == "Some(3)"));
        assert!(pares.iter().any(|(etiqueta, valor)| etiqueta == "children" && valor.contains('8')));
        assert!(pares
            .iter()
            .any(|(etiqueta, valor)| etiqueta == "script_data" && valor == &script_data_json));
    }

    #[test]
    fn pares_debug_entidad_sin_payloads_solo_identidad_y_transform() {
        let ent = EntityData::new(9, "Sin payloads".to_string(), Vec::new());
        let pares = super::pares_debug_entidad(&ent);
        assert_eq!(pares.len(), 11);
        assert!(pares.iter().any(|(etiqueta, _)| etiqueta == "transform"));
    }

    #[test]
    fn render_con_primaria_fuera_de_la_multilista_no_revienta() {
        // H2 (NO APTO P1): con una multiselección activa [A, B], crear un
        // elemento UI fija solo la primaria (C) y la multilista queda con
        // los ids viejos. El camino multi asumía que la primaria estaba en
        // la lista y el `unwrap()` de `primary_idx` reventaba. El render
        // debe caer al camino single y mostrar C, sin pánico.
        let mut scene = SceneState::default();
        let a = scene.create_entity("A".into(), vec!["Transform".into()]);
        let b = scene.create_entity("B".into(), vec!["Transform".into()]);
        let c = scene.create_entity("C".into(), vec!["Transform".into()]);
        let scene_state = std::sync::Arc::new(std::sync::Mutex::new(scene));
        let ctx = egui::Context::default();
        let mut panel = super::InspectorPanel::default();
        let mut salida = ctx.run_ui(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.render(
                    ui,
                    Some(c),
                    &[a, b],
                    &scene_state,
                    &std::collections::HashMap::new(),
                    std::path::Path::new("assets"),
                    None,
                    &std::collections::HashSet::new(),
                );
            });
        });
        // El atlas de fuentes queda como delta de texturas sin aplicar en
        // este test sin backend: se descarta a propósito (si no, epaint
        // revienta al soltar el `FullOutput`).
        salida.textures_delta.clear();
        // Llegar aquí sin pánico es la aserción: antes del arreglo el
        // render reventaba en el `unwrap()` de `primary_idx`.
    }

    #[test]
    fn pares_debug_entidad_incluye_physics() {
        let mut ent = EntityData::new(11, "Física".to_string(), Vec::new());
        ent.physics = Some(PhysicsData { ..Default::default() });
        let pares = super::pares_debug_entidad(&ent);
        assert!(pares
            .iter()
            .any(|(etiqueta, valor)| etiqueta == "physics" && valor.contains("has_rigidbody")));
    }
    #[test]
    fn podar_ids_fijados_conserva_primaria_si_sigue() {
        let mut ids = vec![1, 2, 3];
        let mut primaria = Some(2);
        super::podar_ids_fijados(&mut ids, &mut primaria, &[1, 2, 4]);
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(primaria, Some(2));
    }

    #[test]
    fn podar_ids_fijados_vacia_la_lista_y_limpia_la_primaria() {
        let mut ids = vec![1, 2];
        let mut primaria = Some(1);
        super::podar_ids_fijados(&mut ids, &mut primaria, &[3, 4]);
        assert!(ids.is_empty());
        assert_eq!(primaria, None);
    }

    #[test]
    fn podar_ids_fijados_primaria_ausente_pasa_al_ultimo() {
        let mut ids = vec![1, 2, 3];
        let mut primaria = Some(99);
        super::podar_ids_fijados(&mut ids, &mut primaria, &[1, 2, 3]);
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(primaria, Some(3));
    }

    #[test]
    fn ids_efectivos_fijado_devuelve_los_fijados() {
        let fijados: [u64; 2] = [10, 20];
        let seleccion: [u64; 1] = [30];
        assert_eq!(
            super::ids_efectivos(true, &fijados, &seleccion),
            fijados.as_slice()
        );
    }

    #[test]
    fn ids_efectivos_libre_devuelve_la_seleccion() {
        let fijados: [u64; 2] = [10, 20];
        let seleccion: [u64; 1] = [30];
        assert_eq!(
            super::ids_efectivos(false, &fijados, &seleccion),
            seleccion.as_slice()
        );
    }
    #[test]
    fn componentes_comunes_interseccion_parcial() {
        let listas = vec![
            vec!["Transform".to_string(), "MeshRenderer".to_string(), "Camera".to_string()],
            vec!["Transform".to_string(), "MeshRenderer".to_string()],
            vec!["Transform".to_string(), "Camera".to_string()],
        ];
        let comunes = super::componentes_comunes(&listas);
        assert_eq!(comunes, vec!["Transform".to_string()]);
    }

    #[test]
    fn preset_anclas_esquinas_centro_y_estirado() {
        assert_eq!(
            super::preset_anclas(0, 0),
            ([0.0, 1.0], [0.0, 1.0], [0.0, 1.0])
        );
        assert_eq!(
            super::preset_anclas(2, 2),
            ([1.0, 0.0], [1.0, 0.0], [1.0, 0.0])
        );
        assert_eq!(
            super::preset_anclas(1, 1),
            ([0.5, 0.5], [0.5, 0.5], [0.5, 0.5])
        );
        assert_eq!(
            super::preset_anclas(3, 3),
            ([0.0, 0.0], [1.0, 1.0], [0.5, 0.5])
        );
        assert_eq!(
            super::preset_anclas(3, 0),
            ([0.0, 1.0], [1.0, 1.0], [0.5, 1.0])
        );
    }

    #[test]
    fn aplicar_preset_shift_pivote_alt_posicion() {
        let mut rt = super::RectTransformData {
            anchored_position: [40.0, -25.0],
            size_delta: [200.0, 80.0],
            anchor_min: [0.5, 0.5],
            anchor_max: [0.5, 0.5],
            pivot: [0.5, 0.5],
        };
        // Sin modificador: solo anclas.
        super::aplicar_preset_anclas(&mut rt, 0, 0, false, false);
        assert_eq!(rt.anchor_min, [0.0, 1.0]);
        assert_eq!(rt.pivot, [0.5, 0.5]);
        assert_eq!(rt.anchored_position, [40.0, -25.0]);
        // Shift: también pivote.
        super::aplicar_preset_anclas(&mut rt, 2, 2, true, false);
        assert_eq!(rt.pivot, [1.0, 0.0]);
        assert_eq!(rt.anchored_position, [40.0, -25.0]);
        // Alt: también posición; estirar H pone size_delta x a 0.
        super::aplicar_preset_anclas(&mut rt, 3, 0, false, true);
        assert_eq!(rt.anchored_position, [0.0, 0.0]);
        assert_eq!(rt.size_delta, [0.0, 80.0]);
        // Shift+Alt: todo.
        rt.anchored_position = [10.0, 10.0];
        super::aplicar_preset_anclas(&mut rt, 0, 2, true, true);
        assert_eq!(rt.anchor_min, [0.0, 0.0]);
        assert_eq!(rt.pivot, [0.0, 0.0]);
        assert_eq!(rt.anchored_position, [0.0, 0.0]);
    }

    #[test]
    fn mover_componente_reordena_y_respeta_bordes() {
        let mut c = vec!["Transform".to_string(), "Camera".to_string(), "Light".to_string()];
        assert!(super::mover_componente(&mut c, "Light", true));
        assert_eq!(c, vec!["Transform", "Light", "Camera"]);
        assert!(!super::mover_componente(&mut c, "Transform", true));
        assert!(super::mover_componente(&mut c, "Transform", false));
        assert_eq!(c, vec!["Light", "Transform", "Camera"]);
        assert!(!super::mover_componente(&mut c, "Camera", false));
        assert!(!super::mover_componente(&mut c, "AudioSource", true));
    }

    #[test]
    fn reset_aplica_valores_por_defecto() {
        let mut ent = super::EntityData::new(1, "X".to_string(), vec!["Camera".to_string()]);
        ent.camera = Some(super::CameraData {
            fov: 123.0,
            ..super::CameraData::default()
        });
        let json = super::json_defecto_componente(&ent, super::TipoComponente::Camera)
            .expect("json defecto");
        assert!(super::aplicar_datos(
            &mut ent,
            super::TipoComponente::Camera,
            &json
        ));
        assert_eq!(ent.camera.as_ref().map(|c| c.fov), Some(super::CameraData::default().fov));
    }

    #[test]
    fn etiquetas_sin_dos_puntos_finales() {
        assert_eq!(super::etiqueta_sin_dos_puntos("Masa:"), "Masa");
        assert_eq!(super::etiqueta_sin_dos_puntos("Material"), "Material");
        assert_eq!(super::etiqueta_sin_dos_puntos(""), "");
    }

    #[test]
    fn componentes_comunes_lista_vacia() {
        let listas: Vec<Vec<String>> = Vec::new();
        let comunes = super::componentes_comunes(&listas);
        assert!(comunes.is_empty());
    }

    #[test]
    fn componentes_no_comunes_solo_algunas() {
        let listas = vec![
            vec!["Transform".to_string(), "MeshRenderer".to_string()],
            vec!["Transform".to_string(), "Camera".to_string()],
        ];
        let no_comunes = super::componentes_no_comunes(&listas);
        assert_eq!(no_comunes, vec!["MeshRenderer".to_string(), "Camera".to_string()]);
    }
    use super::{
        aplicar_acciones_colliders, aplicar_datos, direccion_capsula, direccion_capsula_valida,
        es_imagen, escala_proporcional, estado_instancia_prefab, estado_referencia,
        extraer_componente, instalar_componente, listar_imagenes, listar_physmats,
        localizar_anadida, ref_de_arrastre, ref_de_arrastre_imagen, referencias_a_physmat,
        scan_model_names_in, spec_virtual, tamano_convertido, valores_comunes, AccionCollider, EstadoInstanciaPrefab,
        EstadoRef, TipoComponente,
    };
    use glass_core::physics_material::PhysicsMaterial;
    use glass_core::{CameraData, ColliderSpec, EntityData, PhysicsData, SceneState, ScriptComponentData};
    use std::path::{Path, PathBuf};

    /// Crea un directorio temporal único para un test. Si ya existe (resto de
    /// una ejecución anterior con el mismo pid), lo borra antes.
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glass_inspector_test_{}_{}",
            tag,
            std::process::id()
        ));
        if dir.exists() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        std::fs::create_dir_all(&dir).expect("crear directorio temporal");
        dir
    }

    #[test]
    fn estado_instancia_prefab_cubre_los_casos() {
        use glass_core::prefab::Prefab;
        let raiz_proyecto = temp_dir("prefab_estado");
        let assets = raiz_proyecto.join("Assets");
        std::fs::create_dir_all(&assets).unwrap();
        let fuente = "Assets/mi_prefab.prefab.json";

        // Asset: raíz + hijo, guardado en el proyecto temporal.
        let mut origen = SceneState::new();
        let r = origen.create_entity("Raiz".into(), vec!["Transform".into()]);
        let h = origen.create_entity("Hijo".into(), vec!["Transform".into()]);
        assert!(origen.reparent(h, Some(r)));
        let prefab = Prefab::from_entity(&origen, r).unwrap();
        prefab.save_to_file(assets.join("mi_prefab.prefab.json")).unwrap();

        // Instancia vinculada en una escena de trabajo. El relleno previo
        // desplaza los ids de escena para que NUNCA coincidan con los ids
        // locales del asset: con la clave equivocada (id de escena) este
        // test pasaba en falso y una instancia recién creada se leía
        // «Modificada» en escenas reales (cazado en el test físico de C).
        let mut scene = SceneState::new();
        for i in 0..3 {
            scene.create_entity(format!("Relleno{i}"), vec!["Transform".into()]);
        }
        let inst = scene.instantiate_prefab(&prefab, None, None, Some(fuente));
        let raiz_inst = scene.get_entity(inst).unwrap();
        assert_ne!(
            raiz_inst.id,
            raiz_inst.prefab_local_id.unwrap(),
            "el test exige ids de escena distintos de los locales"
        );

        // Entidad normal: sin estado.
        let normal = scene.create_entity("Normal".into(), vec!["Transform".into()]);
        assert_eq!(estado_instancia_prefab(&scene, normal, &raiz_proyecto), None);

        // Recién instanciada: intacta.
        assert_eq!(
            estado_instancia_prefab(&scene, inst, &raiz_proyecto),
            Some(EstadoInstanciaPrefab::Intacta)
        );

        // Tocada (el tag entra en la huella): modificada.
        let hijo = scene.get_entity(inst).unwrap().children[0];
        scene.get_entity_mut(hijo).unwrap().tag = "Tocado".into();
        assert_eq!(
            estado_instancia_prefab(&scene, inst, &raiz_proyecto),
            Some(EstadoInstanciaPrefab::Modificada)
        );

        // Sin asset: vínculo roto.
        std::fs::remove_file(assets.join("mi_prefab.prefab.json")).unwrap();
        assert_eq!(
            estado_instancia_prefab(&scene, inst, &raiz_proyecto),
            Some(EstadoInstanciaPrefab::VinculoRoto)
        );

        let _ = std::fs::remove_dir_all(&raiz_proyecto);
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("crear carpeta padre");
        }
        std::fs::write(path, b"").expect("crear archivo");
    }

    #[test]
    fn recoge_stems_glb_recursivo_ordenado_y_sin_duplicados() {
        let root = temp_dir("recoge");
        touch(&root.join("nave.glb"));
        touch(&root.join("nave.GLB")); // duplicado por mayúsculas
        touch(&root.join("sub").join("torreta.glb"));
        touch(&root.join("sub").join("profundo").join("base.GLB"));
        touch(&root.join("notas.txt"));
        touch(&root.join("sprite.png"));

        let names = scan_model_names_in(&root);

        assert_eq!(
            names,
            vec![
                "base".to_string(),
                "capsule".to_string(),
                "cube".to_string(),
                "cylinder".to_string(),
                "nave".to_string(),
                "plane".to_string(),
                "sphere".to_string(),
                "torreta".to_string()
            ]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn raiz_inexistente_devuelve_solo_primitivas() {
        // Las primitivas integradas (D3) no dependen del disco: una raíz
        // inexistente sigue devolviendo sus 5 nombres, y nada más.
        let root = temp_dir("inexistente");
        let missing = root.join("no_existe");
        assert_eq!(
            scan_model_names_in(&missing),
            vec![
                "capsule".to_string(),
                "cube".to_string(),
                "cylinder".to_string(),
                "plane".to_string(),
                "sphere".to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- P6: portapapeles de componentes ----

    fn ent_p6() -> EntityData {
        EntityData::new(1, "E".to_string(), vec!["Transform".to_string()])
    }

    #[test]
    fn p6_transform_extraer_y_aplicar() {
        let mut a = ent_p6();
        a.transform.position = [1.0, 2.0, 3.0];
        let mut b = ent_p6();
        let json = extraer_componente(&a, TipoComponente::Transform).unwrap();
        assert!(aplicar_datos(&mut b, TipoComponente::Transform, &json));
        assert_eq!(b.transform.position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn p6_extraer_rigidbody_no_arrastra_colliders() {
        let mut a = ent_p6();
        let mut p = PhysicsData {
            has_rigidbody: true,
            has_collider: true,
            ..Default::default()
        };
        p.colliders.push(ColliderSpec {
            shape: "Box".to_string(),
            size: [0.5, 0.5, 0.5],
            offset: [0.0, 0.0, 0.0],
            is_trigger: false,
            material: String::new(),
            direction: "Y".to_string(),
            ..Default::default()
        });
        a.physics = Some(p);
        let json = extraer_componente(&a, TipoComponente::Rigidbody).unwrap();
        let copia: PhysicsData = serde_json::from_str(&json).unwrap();
        assert!(copia.has_rigidbody);
        assert!(!copia.has_collider);
        assert!(copia.colliders.is_empty());
        assert_eq!(copia.mesh_collider, glass_core::MeshColliderMode::None);
    }

    #[test]
    fn p6_aplicar_datos_collider_no_toca_la_masa() {
        let mut origen = ent_p6();
        let po = PhysicsData {
            has_collider: true,
            is_trigger: true,
            mass: 1.0,
            ..Default::default()
        };
        origen.physics = Some(po);
        let mut destino = ent_p6();
        let pd = PhysicsData {
            has_rigidbody: true,
            has_collider: true,
            is_trigger: false,
            mass: 5.0,
            ..Default::default()
        };
        destino.physics = Some(pd);
        let json = extraer_componente(&origen, TipoComponente::Collider).unwrap();
        assert!(aplicar_datos(&mut destino, TipoComponente::Collider, &json));
        let p = destino.physics.as_ref().unwrap();
        assert_eq!(p.mass, 5.0);
        assert!(p.has_rigidbody);
        assert!(p.is_trigger);
    }

    #[test]
    fn p6_instalar_camera_crea_y_registra_y_segunda_vez_falla() {
        let mut e = ent_p6();
        assert!(e.camera.is_none());
        let json = serde_json::to_string(&CameraData::default()).unwrap();
        assert!(instalar_componente(&mut e, TipoComponente::Camera, &json));
        assert!(e.camera.is_some());
        assert_eq!(e.components.iter().filter(|c| *c == "Camera").count(), 1);
        assert!(!instalar_componente(&mut e, TipoComponente::Camera, &json));
        assert_eq!(e.components.iter().filter(|c| *c == "Camera").count(), 1);
    }

    // ---- P6: candado de escala proporcional ----

    fn assert_escala(actual: [f32; 3], esperada: [f32; 3]) {
        for i in 0..3 {
            assert!(
                (actual[i] - esperada[i]).abs() < 1.0e-6,
                "eje {i}: esperado {}, obtenido {}",
                esperada[i],
                actual[i]
            );
        }
    }

    #[test]
    fn p6_escala_uniforme() {
        assert_escala(escala_proporcional([2.0, 2.0, 2.0], 0, 3.0), [3.0, 3.0, 3.0]);
    }

    #[test]
    fn p6_escala_no_uniforme() {
        assert_escala(escala_proporcional([1.0, 2.0, 4.0], 1, 1.0), [0.5, 1.0, 2.0]);
    }

    #[test]
    fn p6_escala_editar_a_cero_sin_nan() {
        let r = escala_proporcional([1.0, 2.0, 4.0], 1, 0.0);
        assert_escala(r, [0.0, 0.0, 0.0]);
        assert!(r.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn p6_escala_eje_en_cero_aplica_delta() {
        assert_escala(escala_proporcional([0.0, 2.0, 2.0], 0, 1.0), [1.0, 3.0, 3.0]);
        // Delta 0 (editar 0 a 0): los demás ejes no se tocan.
        assert_escala(escala_proporcional([0.0, 0.5, 2.0], 0, 0.0), [0.0, 0.5, 2.0]);
    }

    #[test]
    fn p6_escala_nuevo_negativo_anula_la_proporcion() {
        assert_escala(escala_proporcional([1.0, 2.0, 4.0], 1, -1.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn p6_escala_eje_fuera_de_rango_no_toca() {
        assert_eq!(escala_proporcional([1.0, 2.0, 4.0], 3, 8.0), [1.0, 2.0, 4.0]);
    }
    fn spec_physmat(shape: &str, material: &str) -> glass_core::ColliderSpec {
        let mut s = glass_core::spec_por_defecto(shape);
        s.material = material.to_string();
        s
    }

    fn entidad_physmat(
        id: u64,
        nombre: &str,
        physics: Option<PhysicsData>,
    ) -> EntityData {
        let mut e = EntityData::new(id, nombre.to_string(), Vec::new());
        e.physics = physics;
        e
    }

    #[test]
    fn referencias_lista_entidades_y_origenes() {
        const REF: &str = "materials/hielo.physmat.json";
        const OTRA: &str = "materials/roca.physmat.json";
        let pa = PhysicsData {
            colliders: vec![spec_physmat("Box", REF)],
            mesh_collider_material: OTRA.to_string(),
            ..Default::default()
        };
        let pb = PhysicsData {
            colliders: vec![spec_physmat("Sphere", OTRA)],
            mesh_collider_material: REF.to_string(),
            ..Default::default()
        };
        let mut scene = SceneState::default();
        scene.entities = vec![
                entidad_physmat(1, "A", Some(pa)),
                entidad_physmat(2, "B", Some(pb)),
                entidad_physmat(3, "C", None),
            ];

        assert_eq!(
            referencias_a_physmat(&scene, REF),
            vec![
                ("A".to_string(), "Box Collider".to_string()),
                ("B".to_string(), "Mesh Collider".to_string()),
            ],
            "debe listar A con Box Collider y B con Mesh Collider, en orden de escena"
        );
    }

    #[test]
    fn referencias_vacias_si_nadie_o_ref_vacia() {
        const REF: &str = "materials/hielo.physmat.json";
        const OTRA: &str = "materials/roca.physmat.json";
        let pa = PhysicsData {
            colliders: vec![spec_physmat("Box", OTRA)],
            mesh_collider_material: OTRA.to_string(),
            ..Default::default()
        };
        let mut scene = SceneState::default();
        scene.entities = vec![entidad_physmat(1, "A", Some(pa))];
        assert!(
            referencias_a_physmat(&scene, REF).is_empty(),
            "sin coincidencias debe devolver vacío"
        );

        let pb = PhysicsData {
            colliders: vec![spec_physmat("Box", "")],
            ..Default::default()
        };
        let mut scene_vacia = SceneState::default();
        scene_vacia.entities = vec![entidad_physmat(2, "B", Some(pb))];
        assert!(
            referencias_a_physmat(&scene_vacia, "").is_empty(),
            "con referencia vacía debe devolver vacío aunque haya specs con material vacío"
        );
    }

    #[test]
    fn referencias_no_duplica_el_mismo_origen() {
        const REF: &str = "materials/hielo.physmat.json";
        let pa = PhysicsData {
            colliders: vec![spec_physmat("Box", REF), spec_physmat("Box", REF)],
            ..Default::default()
        };
        let mut scene = SceneState::default();
        scene.entities = vec![entidad_physmat(1, "A", Some(pa))];
        assert_eq!(
            referencias_a_physmat(&scene, REF),
            vec![("A".to_string(), "Box Collider".to_string())],
            "dos specs Box con la misma referencia deben aparecer una sola vez"
        );
    }

    fn dir_temporal_physmat(nombre: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let ruta = std::env::temp_dir().join(format!(
            "glass_editor_physmat_{}_{}_{}",
            std::process::id(),
            nombre,
            nanos
        ));
        std::fs::create_dir_all(&ruta).unwrap();
        ruta
    }

    #[test]
    fn listar_recoge_recursivo_y_ordenado() {
        let raiz = dir_temporal_physmat("recursivo_ordenado");
        std::fs::create_dir_all(raiz.join("materials/sub")).unwrap();
        for archivo in [
            "Hielo.physmat.json",
            "materials/Roca.physmat.json",
            "materials/sub/Hielo2.physmat.json",
            "notas.txt",
            "Falso.physmat.json.txt",
        ] {
            std::fs::write(raiz.join(archivo), "").unwrap();
        }
        assert_eq!(
            listar_physmats(&raiz),
            vec![
                "Hielo.physmat.json".to_string(),
                "materials/Roca.physmat.json".to_string(),
                "materials/sub/Hielo2.physmat.json".to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn listar_raiz_inexistente_devuelve_vacio() {
        let raiz = dir_temporal_physmat("raiz_inexistente");
        std::fs::remove_dir_all(&raiz).unwrap();
        assert!(listar_physmats(&raiz).is_empty());
    }

    #[test]
    fn estado_segun_lista_y_disco() {
        let raiz = dir_temporal_physmat("estado_referencia");
        let disponibles = Vec::new();
        std::fs::write(raiz.join("Suelo.physmat.json"), "").unwrap();
        assert_eq!(
            estado_referencia("Suelo.physmat.json", &disponibles, &raiz),
            EstadoRef::Valida
        );
        assert_eq!(
            estado_referencia("Ausente.physmat.json", &disponibles, &raiz),
            EstadoRef::Missing
        );
        assert_eq!(
            estado_referencia("", &disponibles, &raiz),
            EstadoRef::PorDefecto
        );
        let disponibles = vec!["SoloEnLista.physmat.json".to_string()];
        assert_eq!(
            estado_referencia("SoloEnLista.physmat.json", &disponibles, &raiz),
            EstadoRef::Valida
        );
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn arrastre_physmat_dentro_devuelve_referencia() {
        let raiz = dir_temporal_inspector("e4_arrastre_physmat_dentro");
        let materials = raiz.join("materials");
        std::fs::create_dir_all(&materials).unwrap();
        let dentro = materials.join("Hielo.physmat.json");
        std::fs::write(&dentro, b"").unwrap();
        assert_eq!(
            ref_de_arrastre(&dentro, &raiz),
            Some("materials/Hielo.physmat.json".to_string())
        );
        let en_raiz = raiz.join("Hielo.physmat.json");
        std::fs::write(&en_raiz, b"").unwrap();
        assert_eq!(
            ref_de_arrastre(&en_raiz, &raiz),
            Some("Hielo.physmat.json".to_string())
        );
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn arrastre_rechaza_otros_assets() {
        let raiz = dir_temporal_inspector("e4_arrastre_rechaza_otros");
        let material = raiz.join("Pared.material.json");
        std::fs::write(&material, b"").unwrap();
        assert_eq!(ref_de_arrastre(&material, &raiz), None);
        let glb = raiz.join("Modelo.glb");
        std::fs::write(&glb, b"").unwrap();
        assert_eq!(ref_de_arrastre(&glb, &raiz), None);
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn arrastre_rechaza_fuera_de_la_raiz() {
        let raiz = dir_temporal_inspector("e4_arrastre_rechaza_fuera");
        let hermano = raiz.parent().unwrap().join(format!(
            "e4_arrastre_physmat_hermano_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&hermano).unwrap();
        let fuera = hermano.join("Fuera.physmat.json");
        std::fs::write(&fuera, b"").unwrap();
        assert_eq!(ref_de_arrastre(&fuera, &raiz), None);
        let _ = std::fs::remove_dir_all(raiz);
        let _ = std::fs::remove_dir_all(hermano);
    }

    #[test]
    fn listar_respeta_mayusculas_del_sufijo() {
        let raiz = dir_temporal_inspector("e4_listar_mayusculas_sufijo");
        let archivo = raiz.join("Roca.PHYSMAT.JSON");
        std::fs::write(&archivo, b"").unwrap();
        let lista = listar_physmats(&raiz);
        assert!(lista.iter().any(|r| r.as_str() == "Roca.PHYSMAT.JSON"));
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn estado_referencia_casos_borde() {
        let raiz = dir_temporal_inspector("e4_estado_referencia_bordes");
        let sin_lista: Vec<String> = Vec::new();
        assert!(matches!(
            estado_referencia("inexistente/NoExiste.physmat.json", &sin_lista, &raiz),
            EstadoRef::Missing
        ));
        let carpeta = raiz.join("Carpeta");
        std::fs::create_dir_all(&carpeta).unwrap();
        let ref_exacta = "Carpeta/Hielo.physmat.json";
        let lista_caja_distinta = vec!["carpeta/hielo.physmat.json".to_string()];
        // La lista compara exacto: otra capitalización no valida.
        assert!(matches!(
            estado_referencia(ref_exacta, &lista_caja_distinta, &raiz),
            EstadoRef::Missing
        ));
        let exacto = carpeta.join("Hielo.physmat.json");
        std::fs::write(&exacto, b"").unwrap();
        assert!(matches!(
            estado_referencia(ref_exacta, &lista_caja_distinta, &raiz),
            EstadoRef::Valida
        ));
        let otro = carpeta.join("Otra.physmat.json");
        std::fs::write(&otro, b"").unwrap();
        assert!(matches!(
            estado_referencia("Carpeta/NoEsta.physmat.json", &lista_caja_distinta, &raiz),
            EstadoRef::Missing
        ));
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn direccion_capsula_normaliza() {
        assert!(direccion_capsula_valida("X"));
        assert!(direccion_capsula_valida("Y"));
        assert!(direccion_capsula_valida("Z"));
        assert!(!direccion_capsula_valida(""));
        assert!(!direccion_capsula_valida("x"));
        assert!(!direccion_capsula_valida("W"));
        assert_eq!(direccion_capsula("W"), "Y");
        assert_eq!(direccion_capsula("Z"), "Z");
        assert_eq!(direccion_capsula(""), "Y");
    }

    #[test]
    fn quitar_mesh_no_toca_specs_ni_al_reves() {
        let mut phys = PhysicsData {
            colliders: vec![
                glass_core::spec_por_defecto("Box"),
                glass_core::spec_por_defecto("Sphere"),
            ],
            mesh_collider: glass_core::MeshColliderMode::Convex,
            ..Default::default()
        };
        let specs_originales = phys.colliders.clone();

        // QuitarMesh solo toca el mesh_collider; quedan specs: devuelve false.
        let mutado = aplicar_acciones_colliders(&mut phys, &[AccionCollider::QuitarMesh], None);
        assert!(!mutado, "quitar solo el mesh debe devolver false porque quedan specs");
        assert_eq!(phys.colliders.len(), 2, "no deben desaparecer specs");
        assert_eq!(phys.mesh_collider, glass_core::MeshColliderMode::None);
        for (orig, actual) in specs_originales.iter().zip(phys.colliders.iter()) {
            assert_eq!(orig.shape, actual.shape, "el shape del spec no debe cambiar");
            assert_eq!(orig.size, actual.size, "el size del spec no debe cambiar");
        }

        // Quitar los dos specs en un lote (índices de la lista original):
        // sin specs y sin mesh, la función devuelve true.
        let mutado = aplicar_acciones_colliders(
            &mut phys,
            &[AccionCollider::Quitar(0), AccionCollider::Quitar(1)],
            None,
        );
        assert!(mutado, "sin specs y sin mesh la función debe devolver true");
        assert!(phys.colliders.is_empty(), "no deben quedar specs");
        assert_eq!(phys.mesh_collider, glass_core::MeshColliderMode::None);
    }

    fn dir_temporal_inspector(nombre: &str) -> PathBuf {
        let raiz = std::env::temp_dir().join(format!(
            "glass_editor_inspector_{}_{}",
            nombre,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        raiz
    }

    #[test]
    fn guardar_physmat_escribe_el_archivo_y_deja_pendiente() {
        let dir = dir_temporal_inspector("guardar_physmat");
        let ruta = dir.join("Hielo.physmat.json");
        let plantilla = serde_json::to_string_pretty(&PhysicsMaterial::NEW_ASSET).unwrap();
        std::fs::write(&ruta, &plantilla).unwrap();

        let mut panel = super::InspectorPanel::new();
        panel.cargar_physmat(&ruta);
        assert!(panel.physmat_error.is_none());
        panel.physmat_valor.as_mut().unwrap().dynamic_friction = 0.15;
        panel.guardar_physmat_si_cambio(&ruta, "Hielo.physmat.json");

        let escrito: PhysicsMaterial =
            serde_json::from_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
        assert_eq!(escrito.dynamic_friction, 0.15, "el archivo debe tener la fricción nueva");
        let (referencia, valor) = panel
            .pending_physmat_refresh
            .take()
            .expect("debe quedar el pendiente de refresco en caliente");
        assert_eq!(referencia, "Hielo.physmat.json");
        assert_eq!(valor.dynamic_friction, 0.15);

        // Sin cambios nuevos, guardar no vuelve a dejar pendiente.
        panel.guardar_physmat_si_cambio(&ruta, "Hielo.physmat.json");
        assert!(
            panel.pending_physmat_refresh.is_none(),
            "sin cambios no debe generarse otro pendiente"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cargar_physmat_invalido_da_error_y_no_toca_el_archivo() {
        let dir = dir_temporal_inspector("physmat_invalido");
        let ruta = dir.join("Roto.physmat.json");
        std::fs::write(&ruta, "{esto no es json").unwrap();

        let mut panel = super::InspectorPanel::new();
        panel.cargar_physmat(&ruta);

        assert!(panel.physmat_error.is_some(), "el JSON inválido debe dar error de carga");
        assert!(panel.physmat_valor.is_none(), "sin valor editable si el archivo no parsea");
        assert_eq!(
            std::fs::read_to_string(&ruta).unwrap(),
            "{esto no es json",
            "el archivo inválido no se toca"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn spec_completa(
        shape: &str,
        material: &str,
        direction: &str,
        size: [f32; 3],
    ) -> ColliderSpec {
        ColliderSpec {
            shape: shape.to_string(),
            size,
            offset: [0.0; 3],
            is_trigger: false,
            material: material.to_string(),
            direction: direction.to_string(),
            ..Default::default()
        }
    }

    fn assert_spec(
        spec: &ColliderSpec,
        shape: &str,
        material: &str,
        direction: &str,
        size: [f32; 3],
    ) {
        assert_eq!(spec.shape, shape);
        assert_eq!(spec.material, material);
        assert_eq!(spec.direction, direction);
        assert_eq!(spec.size, size);
    }

    #[test]
    fn quitar_el_del_medio_no_toca_a_los_demas() {
        let mut phys = PhysicsData {
            colliders: vec![
                spec_completa("Box", "madera", "Y", [1.0, 2.0, 3.0]),
                spec_completa("Sphere", "metal", "X", [4.0, 0.0, 0.0]),
                spec_completa("Capsule", "piedra", "Z", [0.5, 2.0, 0.0]),
            ],
            ..Default::default()
        };

        aplicar_acciones_colliders(&mut phys, &[AccionCollider::Quitar(1)], None);

        assert_eq!(phys.colliders.len(), 2);
        assert_spec(&phys.colliders[0], "Box", "madera", "Y", [1.0, 2.0, 3.0]);
        assert_spec(&phys.colliders[1], "Capsule", "piedra", "Z", [0.5, 2.0, 0.0]);
    }

    #[test]
    fn pegar_copia_tambien_material_y_direction() {
        let copiado = spec_completa(
            "Capsule",
            "materials/hielo.physmat.json",
            "X",
            [0.25, 1.5, 0.0],
        );
        let mut phys = PhysicsData {
            colliders: vec![spec_completa("Box", "madera", "Y", [1.0; 3])],
            ..Default::default()
        };

        aplicar_acciones_colliders(&mut phys, &[AccionCollider::PegarEn(0)], Some(&copiado));

        assert_eq!(phys.colliders.len(), 1);
        assert_spec(
            &phys.colliders[0],
            "Capsule",
            "materials/hielo.physmat.json",
            "X",
            [0.25, 1.5, 0.0],
        );
    }

    #[test]
    fn pegar_como_nuevo_inserta_tras_el_indice() {
        let copiado = spec_completa("Capsule", "hielo", "X", [0.25, 2.0, 0.0]);
        let mut phys = PhysicsData {
            colliders: vec![
                spec_completa("Box", "madera", "Y", [1.0; 3]),
                spec_completa("Sphere", "metal", "Y", [0.5, 0.0, 0.0]),
            ],
            ..Default::default()
        };

        aplicar_acciones_colliders(
            &mut phys,
            &[AccionCollider::PegarComoNuevo(0)],
            Some(&copiado),
        );

        assert_eq!(phys.colliders.len(), 3);
        assert_spec(&phys.colliders[0], "Box", "madera", "Y", [1.0; 3]);
        assert_spec(&phys.colliders[1], "Capsule", "hielo", "X", [0.25, 2.0, 0.0]);
        assert_spec(&phys.colliders[2], "Sphere", "metal", "Y", [0.5, 0.0, 0.0]);
    }

    #[test]
    fn quitar_el_ultimo_sin_mesh_devuelve_true() {
        let mut phys = PhysicsData {
            colliders: vec![spec_completa("Box", "", "Y", [0.5; 3])],
            ..Default::default()
        };
        assert!(aplicar_acciones_colliders(
            &mut phys,
            &[AccionCollider::Quitar(0)],
            None
        ));
    }

    #[test]
    fn quitar_el_ultimo_con_mesh_devuelve_false() {
        let mut phys = PhysicsData {
            colliders: vec![spec_completa("Box", "", "Y", [0.5; 3])],
            mesh_collider: glass_core::MeshColliderMode::Convex,
            ..Default::default()
        };
        assert!(!aplicar_acciones_colliders(
            &mut phys,
            &[AccionCollider::Quitar(0)],
            None
        ));
    }

    #[test]
    fn spec_virtual_de_caja_y_de_esfera() {
        let phys = PhysicsData {
            box_extents: [0.5, 0.25, 0.5],
            box_offset: [0.0, 1.0, 0.0],
            is_trigger: true,
            ..Default::default()
        };

        let caja = spec_virtual(&phys, "");
        assert_spec(&caja, "Box", "", "Y", [0.5, 0.25, 0.5]);
        assert_eq!(caja.offset, [0.0, 1.0, 0.0]);
        assert!(caja.is_trigger);

        let esfera = spec_virtual(&phys, "sphere");
        assert_spec(&esfera, "Sphere", "", "Y", [0.5, 0.0, 0.0]);
        assert_eq!(esfera.offset, [0.0, 1.0, 0.0]);
        assert!(esfera.is_trigger);

        // Plano: huella local 1x1 (semiejes 0,5) y grosor total 0,02,
        // aunque box_extents legado traiga la caja sobredimensionada.
        let plano = spec_virtual(&phys, "plane");
        assert_spec(&plano, "Box", "", "Y", [0.5, 0.01, 0.5]);
    }

    fn spec_simple(shape: &str, material: &str) -> ColliderSpec {
        let mut s = glass_core::spec_por_defecto(shape);
        s.material = material.to_string();
        s.direction = "Y".to_string();
        s
    }

    #[test]
    fn acciones_del_mismo_frame_no_desplazan_indices() {
        let mut p = PhysicsData {
            colliders: vec![
                spec_simple("Box", "box"),
                spec_simple("Sphere", "sphere"),
                spec_simple("Capsule", "capsule"),
            ],
            ..Default::default()
        };
        let acciones = [AccionCollider::Quitar(0), AccionCollider::Duplicar(2)];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, None);

        assert!(!quedan);
        assert_eq!(p.colliders.len(), 3);
        assert_eq!(p.colliders[0].shape, "Sphere");
        assert_eq!(p.colliders[0].material, "sphere");
        assert_eq!(p.colliders[1].shape, "Capsule");
        assert_eq!(p.colliders[1].material, "capsule");
        assert_eq!(p.colliders[2].shape, "Capsule");
        assert_eq!(p.colliders[2].material, "capsule");
    }

    #[test]
    fn copiar_spec_es_ignorada_por_aplicar() {
        let mut p = PhysicsData {
            colliders: vec![spec_simple("Box", "box")],
            ..Default::default()
        };
        let otra = spec_simple("Sphere", "otra");
        let acciones = [AccionCollider::CopiarSpec(otra)];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, None);

        assert!(!quedan);
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].shape, "Box");
        assert_eq!(p.colliders[0].material, "box");
    }

    #[test]
    fn pegar_sin_portapapeles_no_hace_nada() {
        let mut p = PhysicsData {
            colliders: vec![spec_simple("Box", "box")],
            ..Default::default()
        };
        let acciones = [AccionCollider::PegarEn(0), AccionCollider::PegarComoNuevo(0)];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, None);

        assert!(!quedan);
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].shape, "Box");
    }

    #[test]
    fn indices_fuera_de_rango_se_ignoran() {
        let mut p = PhysicsData {
            colliders: vec![spec_simple("Box", "box")],
            ..Default::default()
        };
        let clip = spec_simple("Sphere", "clip");
        let acciones = [
            AccionCollider::Quitar(7),
            AccionCollider::Duplicar(9),
            AccionCollider::PegarEn(4),
        ];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, Some(&clip));

        assert!(!quedan);
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].shape, "Box");
        assert_eq!(p.colliders[0].material, "box");
    }

    #[test]
    fn pegar_en_virtual_materializa() {
        let mut p = PhysicsData {
            colliders: Vec::new(),
            ..Default::default()
        };
        let clip = spec_simple("Sphere", "clip");
        let acciones = [AccionCollider::PegarEn(0)];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, Some(&clip));

        assert!(!quedan);
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].shape, "Sphere");
        assert_eq!(p.colliders[0].material, "clip");
    }

    #[test]
    fn quitar_todo_y_mesh_devuelve_true() {
        let mut p = PhysicsData {
            colliders: vec![spec_simple("Box", "box")],
            ..Default::default()
        };
        p.mesh_collider = glass_core::MeshColliderMode::TriMesh;
        let acciones = [AccionCollider::Quitar(0), AccionCollider::QuitarMesh];

        let quedan = aplicar_acciones_colliders(&mut p, &acciones, None);

        assert!(quedan);
        assert!(p.colliders.is_empty());
        assert!(matches!(p.mesh_collider, glass_core::MeshColliderMode::None));
    }

    #[test]
    fn spec_virtual_capsula_convierte_tamanos() {
        let p = PhysicsData {
            box_extents: [0.4, 0.9, 0.4],
            box_offset: [1.0, 2.0, 3.0],
            is_trigger: true,
            ..Default::default()
        };

        let s = spec_virtual(&p, "capsule");

        assert_eq!(s.shape, "Capsule");
        assert_eq!(s.size, [0.9, 0.4, 0.0]);
        assert_eq!(s.offset, [1.0, 2.0, 3.0]);
        assert!(s.is_trigger);
        assert_eq!(s.material, "");
        assert_eq!(s.direction, "Y");
    }

    #[test]
    fn conversiones_entre_familias() {
        assert_eq!(tamano_convertido("Sphere", "Box", [0.3, 0.0, 0.0]), [0.3, 0.3, 0.3]);
        assert_eq!(tamano_convertido("Capsule", "Sphere", [0.8, 0.3, 0.0]), [0.3, 0.0, 0.0]);
        assert_eq!(tamano_convertido("Box", "Capsule", [0.2, 0.7, 0.2]), [0.7, 0.2, 0.0]);
        assert_eq!(tamano_convertido("Capsule", "Cylinder", [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        assert_eq!(tamano_convertido("Box", "Box", [0.1, 0.2, 0.3]), [0.1, 0.2, 0.3]);
    }

    #[test]
    fn spec_virtual_de_entidad_antigua_muestra_el_legado() {
        let phys = PhysicsData {
            box_extents: [15.0, 0.5, 15.0],
            legacy_friction: Some(0.1),
            legacy_restitution: Some(0.6),
            ..Default::default()
        };

        let spec = spec_virtual(&phys, "");
        assert_eq!(spec.shape, "Box");
        assert_eq!(spec.size, [15.0, 0.5, 15.0]);
        assert_eq!(spec.offset, phys.box_offset);
        assert_eq!(spec.material, "");

        let material = phys.body_fallback_material();
        assert!((material.dynamic_friction - 0.1).abs() < 1e-6);
        assert!((material.bounciness - 0.6).abs() < 1e-6);
    }

    #[test]
    fn spec_virtual_de_esfera_antigua() {
        let phys = PhysicsData {
            box_extents: [0.5, 0.5, 0.5],
            legacy_friction: Some(0.1),
            legacy_restitution: Some(0.6),
            ..Default::default()
        };

        let spec = spec_virtual(&phys, "sphere");
        assert_eq!(spec.shape, "Sphere");
        assert!((spec.size[0] - 0.5).abs() < 1e-6);
        assert_eq!(spec.material, "");
    }

    /// Entidad mínima para los tests de `localizar_anadida`.
    fn ent_prefab(
        id: u64,
        nombre: &str,
        padre: Option<u64>,
        hijos: &[u64],
        local: Option<u64>,
    ) -> EntityData {
        let mut e = EntityData::new(id, nombre.to_string(), vec!["Transform".to_string()]);
        e.parent = padre;
        e.children = hijos.to_vec();
        e.prefab_local_id = local;
        e
    }

    /// Raíz vinculada (local 0) con un hijo vinculado «Puerta» (local 1),
    /// dos añadidas «Extra» bajo la raíz y una añadida «Luz» bajo Puerta.
    fn fixture_anadidas() -> Vec<EntityData> {
        let mut raiz = ent_prefab(1, "Casa", None, &[2, 3, 4], Some(0));
        raiz.prefab_source = Some("prefabs/casa.prefab".to_string());
        vec![
            raiz,
            ent_prefab(2, "Puerta", Some(1), &[5], Some(1)),
            ent_prefab(3, "Extra", Some(1), &[], None),
            ent_prefab(4, "Extra", Some(1), &[], None),
            ent_prefab(5, "Luz", Some(2), &[], None),
        ]
    }

    #[test]
    fn localizar_anadida_distingue_por_indice() {
        let ents = fixture_anadidas();
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Extra", 0), Some(3));
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Extra", 1), Some(4));
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Extra", 2), None);
        // `None` como padre designa a la raíz.
        assert_eq!(localizar_anadida(&ents, 1, None, "Extra", 1), Some(4));
    }

    #[test]
    fn localizar_anadida_bajo_descendiente() {
        let ents = fixture_anadidas();
        assert_eq!(localizar_anadida(&ents, 1, Some(1), "Luz", 0), Some(5));
        // Mismo nombre, otro padre: no casa.
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Luz", 0), None);
    }

    #[test]
    fn localizar_anadida_nombre_ausente() {
        let ents = fixture_anadidas();
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Nada", 0), None);
        // Raíz inexistente.
        assert_eq!(localizar_anadida(&ents, 99, Some(0), "Extra", 0), None);
    }

    #[test]
    fn localizar_anadida_local_repetido_e_instancia_anidada() {
        let mut ents = fixture_anadidas();
        ents[0].children.extend([6, 7]);
        // Local repetido: la segunda «Puerta» (local 1 otra vez) es añadida.
        ents.push(ent_prefab(6, "Puerta", Some(1), &[], Some(1)));
        // Raíz de otra instancia: frontera, cuenta como añadida.
        let mut anidada = ent_prefab(7, "Arbol", Some(1), &[], Some(9));
        anidada.prefab_source = Some("prefabs/arbol.prefab".to_string());
        ents.push(anidada);
                assert_eq!(localizar_anadida(&ents, 1, Some(0), "Puerta", 0), Some(6));
        assert_eq!(localizar_anadida(&ents, 1, Some(0), "Arbol", 0), Some(7));
    }

    #[test]
    fn valores_comunes_todos_los_ejes_coinciden() {
        let valores = [[1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 2.0, 3.0]];
        assert_eq!(
            valores_comunes(&valores),
            [Some(1.0), Some(2.0), Some(3.0)]
        );
    }

    #[test]
    fn valores_comunes_un_eje_mixto() {
        let valores = [[1.0, 2.0, 3.0], [1.0, 5.0, 3.0], [1.0, 2.0, 3.0]];
        assert_eq!(valores_comunes(&valores), [Some(1.0), None, Some(3.0)]);
    }

    #[test]
    fn valores_comunes_lista_vacia() {
        let valores: &[[f32; 3]] = &[];
        assert_eq!(valores_comunes(valores), [None, None, None]);
    }

    #[test]
    fn listar_imagenes_recorre_y_filtra() {
        let raiz = temp_dir("c2_listar");
        std::fs::create_dir_all(raiz.join("textures")).unwrap();
        std::fs::create_dir_all(raiz.join("sub/deep")).unwrap();
        std::fs::create_dir_all(raiz.join("vacia")).unwrap();
        std::fs::write(raiz.join("textures/a.png"), b"x").unwrap();
        std::fs::write(raiz.join("textures/B.JPG"), b"x").unwrap();
        std::fs::write(raiz.join("sub/deep/c.jpeg"), b"x").unwrap();
        std::fs::write(raiz.join("notas.txt"), b"x").unwrap();
        std::fs::write(raiz.join("escena.scene.json"), b"x").unwrap();
        std::fs::write(raiz.join("mat.physmat.json"), b"x").unwrap();

        assert_eq!(
            listar_imagenes(&raiz),
            vec![
                "sub/deep/c.jpeg".to_string(),
                "textures/B.JPG".to_string(),
                "textures/a.png".to_string(),
            ]
        );

        std::fs::remove_dir_all(&raiz).unwrap();
    }

    #[test]
    fn es_imagen_casos() {
        assert!(es_imagen("a.png"));
        assert!(es_imagen("b.JPG"));
        assert!(es_imagen("c.jpeg"));
        assert!(es_imagen("d.JPEG"));
        assert!(!es_imagen("e.txt"));
        assert!(!es_imagen("f.png.bak"));
        assert!(!es_imagen("g"));
        assert!(!es_imagen(".png"));
    }

    #[test]
    fn ref_de_arrastre_imagen_casos() {
        let raiz = temp_dir("c2_arrastre");
        std::fs::create_dir_all(raiz.join("textures")).unwrap();
        std::fs::write(raiz.join("textures/a.png"), b"x").unwrap();
        std::fs::write(raiz.join("notas.txt"), b"x").unwrap();

        assert_eq!(
            ref_de_arrastre_imagen(&raiz.join("textures/a.png"), &raiz),
            Some("textures/a.png".to_string())
        );
        assert_eq!(
            ref_de_arrastre_imagen(&raiz.join("notas.txt"), &raiz),
            None
        );
        let fuera = std::env::temp_dir().join(format!("c2_fuera_{}.png", std::process::id()));
        assert_eq!(ref_de_arrastre_imagen(&fuera, &raiz), None);

        std::fs::remove_dir_all(&raiz).unwrap();
    }
}

#[cfg(test)]
mod tests_material_editor {
    use super::*;

    fn crear_dir(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glass_editor_{nombre}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cargar_material_ok_y_guardar_escribe() {
        let dir = crear_dir("mat_ok");
        let ruta = dir.join("oro.material.json");
        // JSON v1 mínimo (campos que el importador rellena con defaults).
        let inicial = r#"{
  "albedo": [1.0, 1.0, 1.0, 1.0],
  "texture": "",
  "metallic": 0.0,
  "roughness": 0.45,
  "emissive": [0.0, 0.0, 0.0],
  "emissive_intensity": 0.0,
  "tiling": [1.0, 1.0],
  "offset": [0.0, 0.0],
  "transparent": false
}"#;
        std::fs::write(&ruta, inicial).unwrap();

        let mut panel = InspectorPanel::default();
        panel.cargar_material(&ruta);
        assert!(panel.material_error.is_none(), "carga sin error");
        let cargado = panel.material_valor.as_ref().unwrap();
        assert!((cargado.roughness - 0.45).abs() < f32::EPSILON);

        panel.material_valor.as_mut().unwrap().roughness = 0.7;
        panel.guardar_material_si_cambio(&ruta, "oro");

        let reescrito = std::fs::read_to_string(&ruta).unwrap();
        let releido: glass_core::MaterialData =
            serde_json::from_str(&reescrito).unwrap();
        assert!((releido.roughness - 0.7).abs() < f32::EPSILON);

        let (nombre, valor) = panel
            .pending_material_refresh
            .as_ref()
            .expect("pending_material_refresh debe quedar puesto");
        assert_eq!(nombre, "oro");
        assert!((valor.roughness - 0.7).abs() < f32::EPSILON);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cargar_material_invalido_da_error_y_no_toca_el_archivo() {
        let dir = crear_dir("mat_mal");
        let ruta = dir.join("roto.material.json");
        let contenido = "{ esto no es json }";
        std::fs::write(&ruta, contenido).unwrap();

        let mut panel = InspectorPanel::default();
        panel.cargar_material(&ruta);
        assert!(
            panel.material_error.is_some(),
            "un JSON inválido debe dejar error"
        );
        assert!(panel.material_valor.is_none());

        // El archivo no se modificó al cargar.
        let leido = std::fs::read_to_string(&ruta).unwrap();
        assert_eq!(leido, contenido);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_aviso_variante {
    use super::*;

    #[test]
    fn debe_emitir_sin_ultimo() {
        assert!(InspectorPanel::debe_emitir_aviso_variante(&None, "oro", "ciclo"));
    }

    #[test]
    fn debe_emitir_mismo_nombre_y_motivo_no() {
        let ultimo = Some(("oro".to_string(), "ciclo".to_string()));
        assert!(!InspectorPanel::debe_emitir_aviso_variante(&ultimo, "oro", "ciclo"));
    }

    #[test]
    fn debe_emitir_mismo_nombre_otro_motivo_si() {
        let ultimo = Some(("oro".to_string(), "ciclo".to_string()));
        assert!(InspectorPanel::debe_emitir_aviso_variante(&ultimo, "oro", "falta base"));
    }

    #[test]
    fn debe_emitir_otro_nombre_mismo_motivo_si() {
        let ultimo = Some(("oro".to_string(), "ciclo".to_string()));
        assert!(InspectorPanel::debe_emitir_aviso_variante(&ultimo, "plata", "ciclo"));
    }

    #[test]
    fn es_override_casos() {
        assert!(!InspectorPanel::es_override(&None, "albedo"));
        let mut mapa = serde_json::Map::new();
        mapa.insert(
            "albedo".to_string(),
            serde_json::Value::Array(vec![
                serde_json::Value::from(1.0),
                serde_json::Value::from(0.0),
                serde_json::Value::from(0.0),
                serde_json::Value::from(1.0),
            ]),
        );
        let overrides = Some(mapa);
        assert!(InspectorPanel::es_override(&overrides, "albedo"));
        assert!(!InspectorPanel::es_override(&overrides, "metallic"));
    }

    #[test]
    fn marca_resuelto_textos() {
        assert_eq!(InspectorPanel::marca_resuelto(true), "(override)");
        assert_eq!(InspectorPanel::marca_resuelto(false), "(heredado)");
    }
}
