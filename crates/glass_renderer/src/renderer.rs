use crate::context::VulkanContext;
use crate::mesh::GpuMesh;
use crate::offscreen::{OffscreenTarget, SceneTextures};
use crate::pipeline::{GraphBlend, GraphPipelineSpv, GraphPipelineState, GraphSpecConstants, GraphicsPipeline, MeshPipelineLayouts, PipelineError};

use crate::swapchain::SwapchainContext;
use crate::sdf_atlas::SdfAtlas;
use crate::ui::{UiAtlasKind, UiRenderer, UiSegment};
use ash::vk;
use gpu_allocator::vulkan::{
    Allocation, AllocationCreateDesc, AllocationScheme, Allocator, AllocatorCreateDesc,
};
use gpu_allocator::MemoryLocation;
use std::sync::{Arc, Mutex};
use thiserror::Error;

const VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/triangle.vert.spv");
const FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/triangle.frag.spv");
const MESH_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/mesh.vert.spv");
const MESH_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/mesh.frag.spv");
const PBR_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/pbr.vert.spv");
/// Fragmento del modo wireframe de malla: color plano del objeto
/// para el pipeline gemelo en POLYGON_MODE_LINE.
const MESH_WIREFRAME_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/mesh_wireframe.frag.spv");
/// Fragmento de recorte alfa para la profundidad de grafos con la
/// propiedad especial `alpha_clip` (Fase 2S).
const DEPTH_CLIP_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/depth_clip.frag.spv");
const OUTLINE_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/outline.vert.spv");
const OUTLINE_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/outline.frag.spv");
/// Vértice del contorno de selección con piel (casco invertido deformado).
const OUTLINE_SKINNED_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/outline_skinned.vert.spv");
const PORTAL_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/portal.vert.spv");
const PORTAL_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/portal.frag.spv");
/// Quad de un canvas en modo ScreenSpaceCamera / WorldSpace (V7, P2b):
/// muestra la RT del canvas dentro del pase 3D, con test de
/// profundidad contra la escena.
const CANVAS_QUAD_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/canvas_quad.vert.spv");
const CANVAS_QUAD_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/canvas_quad.frag.spv");
const PARTICLE_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/particles.vert.spv");
const PARTICLE_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/particles.frag.spv");
const EDITOR_LINE_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/editor_line.vert.spv");
const EDITOR_LINE_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/editor_line.frag.spv");
const PBR_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/pbr.frag.spv");
const PBR_SKINNED_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/pbr_skinned.vert.spv");
/// Gemelo del PBR con el ACES dentro: el camino SIN post-procesado
/// (GLASS_POST=0), bit a bit el comportamiento anterior al bloque de
/// gráficos. El `pbr.frag` normal escribe lineal HDR y el ACES vive en
/// la pasada final del post.
const PBR_LEGACY_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/pbr_legacy.frag.spv");
const UNLIT_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/unlit.frag.spv");
const UNLIT_RETICULE_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/unlit_reticule.frag.spv");
const PBR_INSTANCED_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/pbr_instanced.vert.spv");
const PBR_INSTANCED_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/pbr_instanced.frag.spv");
const PBR_INSTANCED_LEGACY_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/pbr_instanced_legacy.frag.spv");
/// Skybox procedural estilo Unity (fileID 106): triángulo de pantalla
/// completa + dispersión Rayleigh/Mie por píxel.
const SKYBOX_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/skybox_procedural.vert.spv");
const SKYBOX_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/skybox_procedural.frag.spv");

/// Skybox procedural del frame para la vista de juego: base de la
/// cámara (para reconstruir el rayo por píxel), dirección/color del
/// sol (la direccional principal, `m_Sun` fileID 0 de Unity) y las
/// propiedades del material (`skybox_*` de `MaterialData`). La app lo
/// publica cada frame con `set_game_skybox`; None = sin skybox (el
/// clear cae al background, como antes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyboxFrame {
    pub camera_right: [f32; 3],
    pub camera_up: [f32; 3],
    pub camera_forward: [f32; 3],
    /// tan(fovY/2) de la cámara de juego.
    pub tan_half_fov: f32,
    /// Dirección HACIA el sol (normalizada).
    pub sun_dir: [f32; 3],
    /// Color del sol × intensidad (0 sin direccional: sin disco).
    pub sun_color: [f32; 3],
    pub tint: [f32; 3],
    pub ground: [f32; 3],
    pub exposure: f32,
    pub atmosphere: f32,
    /// 0 None, 1 Simple, 2 High Quality.
    pub sun_disk: i32,
    pub sun_size: f32,
    pub sun_convergence: f32,
}

/// Push constants del skybox (128 B, el mínimo garantizado de Vulkan):
/// el mismo layout que declara `skybox_procedural.frag`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyboxPushConstants {
    right_tan: [f32; 4],
    up_aspect: [f32; 4],
    fwd_exposure: [f32; 4],
    sun_atmosphere: [f32; 4],
    tint_sun_size: [f32; 4],
    ground_converg: [f32; 4],
    sun_color_disk: [f32; 4],
    params: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<SkyboxPushConstants>() == 128);

/// Listas de dibujo de un frame para `render_views`: las mallas,
/// pieles y portales de las vistas de escena y de juego, los
/// proyectores de sombra y las matrices de partículas. (Agrupadas
/// por el lint too_many_arguments de Clippy.)
pub struct FrameDraws<'a> {
    /// Vistas que se presentan este frame. Una vista no activa en el
    /// dock no se dibuja ni genera su mapa de sombras (capacidad
    /// general: en Play solo Juego; con dock partido, ambas).
    pub scene_visible: bool,
    pub game_visible: bool,
    pub scene_meshes: &'a [MeshDrawItem<'a>],
    pub game_meshes: Option<&'a [MeshDrawItem<'a>]>,
    pub scene_skinned: &'a [SkinnedDrawItem<'a>],
    pub game_skinned: Option<&'a [SkinnedDrawItem<'a>]>,
    /// Contorno de selección con piel de la vista de Escena (vacío si
    /// no hay selección con piel o sin editor).
    pub scene_outline_skinned: &'a [SkinnedDrawItem<'a>],
    pub shadow_casters: Option<&'a ShadowCasters<'a>>,
    pub scene_portal_draws: &'a [PortalDrawItem<'a>],
    pub game_portal_draws: Option<&'a [PortalDrawItem<'a>]>,
    /// Mallas con el flag wireframe de cada vista: se dibujan con el
    /// pipeline de líneas tras las opacas (o rellenas si el
    /// dispositivo no soporta el modo).
    pub scene_wireframe: &'a [MeshDrawItem<'a>],
    pub game_wireframe: Option<&'a [MeshDrawItem<'a>]>,
    /// Quads de canvas en modo ScreenSpaceCamera / WorldSpace de la
    /// vista de JUEGO (vacío si ningún canvas está en esos modos).
    /// Juego y Escena tienen cada una su propia lista y dibujan la suya;
    /// el doble pintado de cada RT es un coste aceptado en H4.
    pub game_canvas_quads: Option<&'a [CanvasQuadDrawItem]>,
    /// Quads de canvas en modo ScreenSpaceCamera / WorldSpace de la
    /// vista de ESCENA (editor; vacío si ningún canvas está en esos
    /// modos). La vista de Escena los dibuja con su propia lista;
    /// la de Juego usa `game_canvas_quads`.
    pub scene_canvas_quads: Option<&'a [CanvasQuadDrawItem]>,
    pub particle_vps: Option<([f32; 16], [f32; 16])>,
}

/// Proyector estático del pase de sombras: (malla, modelo, rangos).
pub type StaticCaster<'a> = (&'a GpuMesh, [f32; 16], Option<Vec<(u32, u32)>>, ([f32; 3], [f32; 3]));

/// Proyector de grafo del pase de sombras: (malla, modelo, nombre
/// del grafo, set de texturas, umbral alfa, rangos).
pub type GraphCaster<'a> = (
    &'a GpuMesh,
    [f32; 16],
    String,
    vk::DescriptorSet,
    Option<f32>,
    Option<Vec<(u32, u32)>>,
    ([f32; 3], [f32; 3]),
);

/// Proyector PBR con recorte alfa: (malla, modelo, set 0 con la
/// textura base, umbral de recorte YA AJUSTADO por el alfa del factor
/// —lo divide la app—, rangos).
pub type ClippedCaster<'a> = (
    &'a GpuMesh,
    [f32; 16],
    vk::DescriptorSet,
    f32,
    Option<Vec<(u32, u32)>>,
    ([f32; 3], [f32; 3]),
);

/// Proyectores del pase de sombras de un frame: mallas rígidas (malla +
/// matriz de modelo) y mallas con piel (malla + modelo + set de
/// articulaciones de la entidad). La MVP de luz la compone el renderer
/// con la VP fijada por `set_shadow_frame`.
/// Proyector con piel: (malla, modelo, set de articulaciones, cotas).
pub type SkinnedCaster<'a> =
    (&'a GpuMesh, [f32; 16], vk::DescriptorSet, ([f32; 3], [f32; 3]));

pub struct ShadowCasters<'a> {
    /// (malla, modelo, rangos a dibujar): `Some(rangos)` limita el
    /// pase a esos (first_index, index_count) — el nivel LOD activo
    /// (auditoría C3); `None` dibuja la malla entera.
    pub statics: &'a [StaticCaster<'a>],
    pub skinned: &'a [SkinnedCaster<'a>],
    /// Proyectores cuyo material es un grafo con pase Shadow (Fase 2S):
    /// (malla, matriz de modelo, nombre del grafo, set de texturas del
    /// grafo, umbral de recorte alfa si el grafo declara `alpha_clip`).
    pub graph_statics: &'a [GraphCaster<'a>],
    /// Proyectores de materiales PBR con `alpha_clip`: (malla, modelo,
    /// set 0 con la textura base, umbral de recorte ya ajustado por el
    /// alfa del factor, rangos). Se dibujan con el pipeline de
    /// profundidad PBR + `depth_clip.frag`.
    pub clipped_statics: &'a [ClippedCaster<'a>],
}
/// Qué vista procesa `render_post` (la de escena o la de juego).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PostView {
    Scene,
    Game,
}

/// Lote de dibujo de una malla CON piel, para una primitiva: malla (con
/// vértices `SkinnedVertex`), push constants como en el lote normal, set 0
/// con la textura del material y set 1 con el SSBO de articulaciones DE
/// ESA ENTIDAD (cada instancia animada tiene su propia pose), el rango
/// de índices de la primitiva, la ranura de luces del objeto (0 = global)
/// y, al final, el set 7 con los mapas de superficie del material
/// (quien compone el lote pasa el set neutro si la piel no trae mapas).
pub type SkinnedDrawItem<'a> = (
    &'a GpuMesh,
    MeshPushConstants,
    vk::DescriptorSet,
    vk::DescriptorSet,
    (u32, u32),
    // Ranura de luces del objeto; 0 = global.
    u32,
    // Set 7 (mapas de superficie); el neutro si el material no trae.
    vk::DescriptorSet,
    // Nombre de pipeline de superficie (`surface:<clave>`) o None =
    // piel PBR de siempre.
    Option<String>,
    // Cola de render del material: intercala la piel con las mallas
    // rígidas en el orden de Unity (lente 1995 antes que el arma).
    i32,
);

#[derive(Error, Debug)]
pub enum RendererError {
    #[error("Vulkan driver error: {0}")]
    Driver(#[from] vk::Result),
    #[error("Swapchain error: {0}")]
    Swapchain(#[from] crate::swapchain::SwapchainError),
    #[error("Offscreen error: {0}")]
    Offscreen(#[from] crate::offscreen::OffscreenError),
    #[error("Pipeline error: {0}")]
    Pipeline(#[from] crate::pipeline::PipelineError),
    #[error("GPU allocator initialization error: {0}")]
    Allocator(#[from] gpu_allocator::AllocationError),
    #[error("Descriptor error: {0}")]
    Descriptor(String),
}

/// Constantes empujadas por malla al shader.
///
/// Tamaño total: 208 bytes. El mínimo garantizado por Vulkan es 128 bytes, pero
/// toda GPU de escritorio expone 256; `context.rs` comprueba
/// `maxPushConstantsSize` al crear el dispositivo y aborta con un mensaje claro
/// si no alcanza, en lugar de fallar de forma silenciosa.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshPushConstants {
    /// Proyección * Vista * Modelo. Usado sólo para la posición en clip space.
    pub mvp: [f32; 16],
    /// Matriz de modelo. Necesaria aparte de `mvp` porque el fragment shader
    /// requiere la posición en espacio de mundo para el vector de vista real, y
    /// el vertex shader necesita transformar la normal.
    pub model: [f32; 16],
    pub light_dir: [f32; 4],       // xyz = dirección hacia la luz, w = ambiente
    pub light_color: [f32; 4],     // xyz = color * intensidad, w = banderas del material (M2: entero 0..31 como float)
    pub material_params: [f32; 4], // x=metallic, y=roughness, z=ao, w=has_sun (fuente única)
    pub object_color: [f32; 4],    // rgb = albedo, a = opacidad
    pub camera_pos: [f32; 4],      // xyz = posición de la cámara en mundo, w = alpha_cutoff (M2)
    pub lm_params: [f32; 4],       // x = índice en el UBO del lightmap (-1 = sin bake), y = tamaño del atlas px, z = normal_scale (M2), w = occlusion_strength (M2)
    pub emissive: [f32; 4],        // rgb = color emisivo, w = intensidad (Materiales v1; 0 = sin emisión)
    pub uv_transform: [f32; 4],    // xy = tiling, zw = offset de la UV de la textura base
}

/// Tamaño en bytes que el `pipeline_layout` debe declarar y que
/// `context.rs` valida contra `maxPushConstantsSize`.
pub const MESH_PUSH_CONSTANTS_SIZE: u32 = std::mem::size_of::<MeshPushConstants>() as u32;

/// Máximo de sets de canvas simultáneos (V7, P2b): uno por RT de
/// canvas. P4 (multi-canvas) lo sube a 32: el pool dimensiona SETS de
/// descriptor (baratos), no memoria — la memoria de las RTs es por
/// canvas (clamp 4096, bytes en el log) y se mide en el físico. Más
/// allá del tope, el pase degrada con gracia (warn + saltar ese canvas,
/// sin abortar el frame).
pub const MAX_CANVAS_SETS: usize = 32;

/// Vértice de partícula ya expandido por la CPU (Fase 8P): la
/// posición es la esquina del billboard en espacio de mundo.
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct ParticleVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

/// Buffers dinámicos de partículas de UNA vista: se reescriben
/// cada frame por memoria mapeada y crecen por duplicación.
pub struct ParticleBuffers {
    pub vertex_buffer: vk::Buffer,
    pub vertex_allocation: Option<Allocation>,
    pub index_buffer: vk::Buffer,
    pub index_allocation: Option<Allocation>,
    pub index_count: u32,
    pub vertex_capacity: usize,
    pub index_capacity: usize,
}

impl Default for ParticleBuffers {
    fn default() -> Self {
        Self {
            vertex_buffer: vk::Buffer::null(),
            vertex_allocation: None,
            index_buffer: vk::Buffer::null(),
            index_allocation: None,
            index_count: 0,
            vertex_capacity: 0,
            index_capacity: 0,
        }
    }
}


/// Datos POR INSTANCIA del render instanciado (96 B): lo que en el camino
/// de un draw por ítem viaja en los push constants y cambia de una entidad
/// a otra. Se lee en pbr_instanced.vert desde el binding 1 (rate INSTANCE).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    /// Matriz de modelo (columnas, locations 3..6).
    pub model: [f32; 16],
    /// rgb = albedo, a = opacidad (location 7).
    pub object_color: [f32; 4],
    /// x = índice en el UBO del lightmap (-1 = sin bake), y = tamaño del atlas px (location 8).
    pub lm_params: [f32; 4],
}

// Contrato con el vertex input de `new_mesh_pipeline_instanced`: sin
// relleno y con los offsets que declaran los atributos.
const _: () = {
    assert!(std::mem::size_of::<InstanceData>() == 96);
    assert!(std::mem::offset_of!(InstanceData, model) == 0);
    assert!(std::mem::offset_of!(InstanceData, object_color) == 64);
    assert!(std::mem::offset_of!(InstanceData, lm_params) == 80);
};

/// Push constants del camino instanciado (160 B): solo los campos por
/// vista y material. Se empujan desde el offset 0 dentro del rango de
/// 256 B que declara el layout de siempre.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstancedPushConstants {
    /// Proyección * Vista (el modelo va por instancia).
    pub vp: [f32; 16],
    pub light_dir: [f32; 4],
    pub light_color: [f32; 4],
    pub material_params: [f32; 4],
    pub camera_pos: [f32; 4],
    pub emissive: [f32; 4],
    pub uv_transform: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<InstancedPushConstants>() == 160);

impl InstancedPushConstants {
    /// Construye los push constants del grupo a partir de la VP de la
    /// vista y de un ítem representativo (copia sus campos por vista y
    /// material).
    pub fn from_item(vp: [f32; 16], item: &MeshPushConstants) -> Self {
        Self {
            vp,
            light_dir: item.light_dir,
            light_color: item.light_color,
            material_params: item.material_params,
            camera_pos: item.camera_pos,
            emissive: item.emissive,
            uv_transform: item.uv_transform,
        }
    }
}

/// Buffer dinámico de instancias de UNA vista: se reescribe cada frame
/// por memoria mapeada y crece por duplicación, como el de partículas.
pub struct InstanceBuffers {
    pub buffer: vk::Buffer,
    pub allocation: Option<Allocation>,
    pub capacity: usize,
}

impl Default for InstanceBuffers {
    fn default() -> Self {
        Self {
            buffer: vk::Buffer::null(),
            allocation: None,
            capacity: 0,
        }
    }
}

/// Vértice de las líneas del editor (rejilla): posición en mundo
/// y color RGBA (el alfa trae el desvanecido por distancia).
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct EditorLineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// Buffer dinámico de las líneas del editor: sin índices
/// (LINE_LIST), se reescribe cada frame por memoria mapeada
/// y crece por duplicación, como el de partículas.
pub struct EditorLineBuffers {
    pub vertex_buffer: vk::Buffer,
    pub vertex_allocation: Option<Allocation>,
    pub vertex_count: u32,
    pub vertex_capacity: usize,
}

impl Default for EditorLineBuffers {
    fn default() -> Self {
        Self {
            vertex_buffer: vk::Buffer::null(),
            vertex_allocation: None,
            vertex_count: 0,
            vertex_capacity: 0,
        }
    }
}

/// Push constants de la superficie de un portal (144 B):
/// el MVP de la vista que la dibuja, el MVP de la CÁMARA
/// VIRTUAL del portal enlazado (para el muestreo proyectivo
/// de su textura) y el color del anillo.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PortalPushConstants {
    pub mvp: [f32; 16],
    pub mvp_virtual: [f32; 16],
    pub rim: [f32; 4],
    /// Mitad local de la superficie en X e Y (el cubo glb
    /// abarca ±1, el plano integrado ±0,5): el anillo del
    /// borde se calcula desde la posición local normalizada
    /// por esto, NO desde el UV (el cubo trae UV de atlas y
    /// el anillo salía como una banda vertical).
    pub local_half: [f32; 2],
    pub _pad: [f32; 2],
}

/// Un dibujo de superficie de portal dentro de una vista:
/// la malla (el plano del portal), sus dos MVP y qué textura
/// de portal muestrea (0 = vista del portal A, 1 = la del B).
pub struct PortalDrawItem<'a> {
    pub mesh: &'a GpuMesh,
    pub push: PortalPushConstants,
    pub texture_index: usize,
    pub range: (u32, u32),
}

/// Push constants del quad de un canvas (V7, P2b): la MVP del quad
/// (vp de la vista × modelo del quad) y el flag de linealización
/// (1 = el target es HDR lineal: el color sRGB de la RT se
/// convierte a lineal; 0 = el target ya es sRGB). 80 B, dentro del
/// rango de push de 256 B del pipeline de mallas. El `mat4` va en el
/// offset 0 y el `uint` en el 64, como declara el GLSL.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CanvasQuadPush {
    pub mvp: [f32; 16],
    pub linealizar: u32,
    pub _pad: [u32; 3],
}

/// Un dibujo de quad de canvas dentro de la vista de juego: los
/// buffers de la malla unidad del renderer (por valor, no por
/// referencia: la malla es del renderer y el llamador la necesita
/// mientras el renderer se presta mutable a `render_views`; el
/// portal no tiene este problema porque su malla vive en la caché
/// de assets), la MVP + flag de linealización, el set que muestrea
/// la RT del canvas (creado con la RT) y el rango de índices del
/// quad (0..6).
pub struct CanvasQuadDrawItem {
    pub vertex_buffer: vk::Buffer,
    pub index_buffer: vk::Buffer,
    pub push: CanvasQuadPush,
    pub set: vk::DescriptorSet,
    pub range: (u32, u32),
}

/// Geometría de la malla unidad del quad de canvas (V7, P2b).
/// Vértices en XY (±0.5), normal +Z, UV 0..1 (origen arriba
/// izquierda, como la UI); los dos triángulos son CCW en el marco
/// local (Y arriba) — la cara +Z es la frontal con front_face
/// COUNTER_CLOCKWISE y cull BACK (P3, D5). P3c (peces: DS-M2):
/// función pura para que el test fije el winding y no se pueda
/// regenerar la malla con el winding invertido sin que el test
/// lo cace.
pub fn geometria_quad_canvas() -> ([[f32; 3]; 4], [[f32; 2]; 4], [u32; 6]) {
    (
        [
            [-0.5, 0.5, 0.0],
            [0.5, 0.5, 0.0],
            [0.5, -0.5, 0.0],
            [-0.5, -0.5, 0.0],
        ],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        [0, 3, 2, 0, 2, 1],
    )
}

/// El lote de mallas de una vista (alias del tipo que ya
/// viajaba por las firmas de render).
pub type MeshDrawItem<'a> = (
    &'a GpuMesh,
    MeshPushConstants,
    vk::DescriptorSet,
    Option<String>,
    (u32, u32),
    Option<vk::DescriptorSet>,
    // Ranura de luces del objeto; 0 = global.
    u32,
    // Set 7 (mapas de superficie del material PBR); null en los lotes
    // de grafo y en los internos (si el pipeline lo declara y el lote
    // no trae set, se enlaza el neutro del renderer).
    vk::DescriptorSet,
    // Cola de render del material (render_queue): la consume la app
    // al ordenar los lotes; aquí el orden ya viene fijado.
    // 2000 = la de siempre.
    i32,
);
const IDENTITY_MAT4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0,
    0.0, 0.0, 0.0, 1.0,
];

impl Default for MeshPushConstants {
    fn default() -> Self {
        Self {
            mvp: IDENTITY_MAT4,
            model: IDENTITY_MAT4,
            light_dir: [0.5, 1.0, 0.7, 1.0],
            light_color: [1.0, 1.0, 1.0, 7.0], // w = banderas por defecto (sombras+especular+entorno)
            material_params: [0.2, 0.5, 1.0, 1.0],
            object_color: [0.18, 0.55, 0.92, 1.0],
            camera_pos: [0.0, 0.0, 0.0, 0.5], // w = alpha_cutoff por defecto
            lm_params: [-1.0, 0.0, 1.0, 1.0], // z/w = escalas de mapas por defecto (M2)
            emissive: [0.0, 0.0, 0.0, 0.0],
            uv_transform: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

impl MeshPushConstants {
    pub fn new(mvp: [f32; 16]) -> Self {
        Self {
            mvp,
            ..Default::default()
        }
    }
}

impl MeshPushConstants {
    /// Extrae los campos por entidad para el buffer de instancias.
    pub fn instance_data(&self) -> InstanceData {
        InstanceData {
            model: self.model,
            object_color: self.object_color,
            lm_params: self.lm_params,
        }
    }
}

// El contrato con GLSL depende de que no haya relleno entre campos: si el
// compilador insertase padding, los offsets dejarían de coincidir y el shader
// leería basura sin ningún error de compilación.
const _: () = assert!(std::mem::size_of::<MeshPushConstants>() == 256);
const _: () = assert!(std::mem::align_of::<MeshPushConstants>() == 4);

pub const MAX_POINT_LIGHTS: usize = 8;
pub const POINT_LIGHTS_UBO_SIZE: u64 = 656;
/// Ranuras del buffer de luces: la 0 es el UBO global y las demás
/// son los UBO por objeto de la asignación de luces por objeto.
pub const POINT_LIGHT_SLOTS: u64 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointLightsUbo {
    pub pos_range: [[f32; 4]; MAX_POINT_LIGHTS],
    pub color_intensity: [[f32; 4]; MAX_POINT_LIGHTS],
    /// Sombra por luz (Fase 2): x = índice de cubo en el atlas o -1 sin
    /// sombra; y = plano lejano (el rango); z = bias en profundidad
    /// NDC; w = plano cercano de la proyección del cubo.
    pub shadow: [[f32; 4]; MAX_POINT_LIGHTS],
    /// Cono Spot (integración de iluminación): xyz = dirección de
    /// mundo normalizada, w = coseno del ángulo exterior. En Point
    /// queda a cero y no se usa.
    pub dir_cos: [[f32; 4]; MAX_POINT_LIGHTS],
    /// Cono Spot: x = coseno del ángulo interior, y = 1.0 si la luz
    /// es Spot (0.0 si es Point), zw sin uso.
    pub cone: [[f32; 4]; MAX_POINT_LIGHTS],
    pub count: u32,
    pub _pad: [u32; 3],
}

const _: () = assert!(std::mem::size_of::<PointLightsUbo>() == 656);

impl Default for PointLightsUbo {
    fn default() -> Self {
        Self {
            pos_range: [[0.0; 4]; MAX_POINT_LIGHTS],
            shadow: [[-1.0, 0.0, 0.0, 0.0]; MAX_POINT_LIGHTS],
            color_intensity: [[0.0; 4]; MAX_POINT_LIGHTS],
            dir_cos: [[0.0; 4]; MAX_POINT_LIGHTS],
            cone: [[0.0; 4]; MAX_POINT_LIGHTS],
            count: 0,
            _pad: [0; 3],
        }
    }
}

/// Una luz puntual con sombra para los pases de cubos (Fase 2): la app
/// publica hasta 4 por frame con set_point_shadow_lights, en el MISMO
/// orden en que asignó los índices de cubo del PointLightsUbo.
#[derive(Debug, Clone, Copy)]
pub struct PointShadowLight {
    pub pos: [f32; 3],
    /// Plano lejano de la proyección del cubo (el rango de la luz).
    pub far: f32,
}

/// SSBO del lightmap (set 5 del PBR): por entidad horneada, los 6
/// grupos (eje, signo) con su sub-rect en el atlas (rect, en UV) y
/// sus cotas 2D de mundo (bounds: mínimo y extensión). Ranura =
/// entidad*6 + eje*2 + signo. Grupo ausente: todo ceros. En modo
/// importado rect[idx*6] es el lightmapST y rect[idx*6+1].x la capa
/// del texture array de atlas. Era UBO de 64 entidades: una escena
/// Unity real trae cientos de renderers horneados (661 en la escena
/// principal de NeoFPS) y el resto quedaba sin lightmap en silencio;
/// como SSBO std430 el tope sube a 8192 sin pasar el límite de
/// uniform buffer (64 KiB típicos).
pub const MAX_LM_ENTITIES: usize = 8192;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LmDataUbo {
    pub rect: [[f32; 4]; MAX_LM_ENTITIES * 6],
    pub bounds: [[f32; 4]; MAX_LM_ENTITIES * 6],
}

const _: () = assert!(std::mem::size_of::<LmDataUbo>() == MAX_LM_ENTITIES * 6 * 32);

impl Default for LmDataUbo {
    fn default() -> Self {
        Self {
            rect: [[0.0; 4]; MAX_LM_ENTITIES * 6],
            bounds: [[0.0; 4]; MAX_LM_ENTITIES * 6],
        }
    }
}

fn create_point_lights_set_layout(
    device: &ash::Device,
) -> Result<vk::DescriptorSetLayout, vk::Result> {
    let binding = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding);
    unsafe { device.create_descriptor_set_layout(&info, None) }
}

/// Layout del set 4 del lightmap: el atlas como textura muestreable.
fn create_lm_tex_set_layout(
    device: &ash::Device,
) -> Result<vk::DescriptorSetLayout, vk::Result> {
    let binding = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding);
    unsafe { device.create_descriptor_set_layout(&info, None) }
}

/// Layout del set 5 del lightmap: el SSBO de grupos por entidad.
fn create_lm_data_set_layout(
    device: &ash::Device,
) -> Result<vk::DescriptorSetLayout, vk::Result> {
    let binding = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding);
    unsafe { device.create_descriptor_set_layout(&info, None) }
}

/// UBO del set 6 (IBL): parámetros del entorno en un vec4 —
/// x: intensidad, y: mip máximo del cubemap, z: 1.0 si hay entorno
/// válido (si es 0, el shader conserva el ambiente hemisférico),
/// w: 1.0 si el difuso IBL puede sustituir al ambiente (0 cuando la
/// escena trae ambiente explícito de RenderSettings: el difuso es
/// el de la escena y el IBL solo aporta el especular, como Unity
/// con AmbientMode trilight/flat frente a reflexiones).
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct IblParamsUbo {
    pub params: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<IblParamsUbo>() == 16);

impl Default for IblParamsUbo {
    fn default() -> Self {
        Self { params: [0.0; 4] }
    }
}

/// Layout del set 6 (IBL): cubemap de entorno + UBO de parámetros.
/// Set 4 (R2-D): binding 0 = color de escena, binding 1 = profundidad de
/// escena, ambos combined image sampler leídos en el fragment shader.
fn create_scene_set_layout(device: &ash::Device) -> vk::DescriptorSetLayout {
    let bindings = [
        vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT),
        vk::DescriptorSetLayoutBinding::default()
            .binding(1)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT),
    ];
    unsafe {
        device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )
            .expect("no se pudo crear el layout del set 4 (Scene Color/Depth)")
    }
}

fn create_ibl_set_layout(device: &ash::Device) -> Result<vk::DescriptorSetLayout, vk::Result> {
    let bindings = [
        vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT),
        vk::DescriptorSetLayoutBinding::default()
            .binding(1)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT),
    ];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    unsafe { device.create_descriptor_set_layout(&info, None) }
}

/// Layout del set 7 (mapas de superficie del material PBR): 4
/// muestreadores (normal, metálico-rugosidad, oclusión, emisivo),
/// solo fragmento. Una única instancia para todo el renderer: la
/// comparten los pipelines de la familia PBR y los sets que compone
/// la caché de assets.
fn create_material_maps_set_layout(device: &ash::Device) -> Result<vk::DescriptorSetLayout, vk::Result> {
    let bindings: Vec<vk::DescriptorSetLayoutBinding> = (0..4)
        .map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        })
        .collect();
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    unsafe { device.create_descriptor_set_layout(&info, None) }
}

/// Crea y sube un cubemap RGBA16F con mips precocinados en CPU.
/// `data` viene empaquetado nivel a nivel: por cada nivel, las 6 caras
/// (+X, -X, +Y, -Y, +Z, -Z) de (size>>nivel)² téxeles de 8 bytes.
pub fn create_ibl_cube(
    device: &ash::Device,
    allocator: &mut Allocator,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    size: u32,
    mip_levels: u32,
    data: &[u8],
) -> Result<IblCubeTexture, String> {
    unsafe {
        let (staging_buffer, staging_alloc) = crate::mesh::MeshLoader::create_buffer(
            device,
            allocator,
            data.len() as u64,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            "ibl_staging",
        )?;
        let mapped = staging_alloc
            .mapped_ptr()
            .ok_or_else(|| "Fallo al mapear staging IBL".to_string())?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), mapped.as_ptr() as *mut u8, data.len());

        let image_info = vk::ImageCreateInfo::default()
            .flags(vk::ImageCreateFlags::CUBE_COMPATIBLE)
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R16G16B16A16_SFLOAT)
            .extent(vk::Extent3D {
                width: size,
                height: size,
                depth: 1,
            })
            .mip_levels(mip_levels)
            .array_layers(6)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let image = device
            .create_image(&image_info, None)
            .map_err(|e| format!("Fallo al crear imagen IBL: {}", e))?;

        let requirements = device.get_image_memory_requirements(image);
        let image_alloc = allocator
            .allocate(&AllocationCreateDesc {
                name: "ibl_cube",
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })
            .map_err(|e| format!("Fallo al asignar memoria IBL: {}", e))?;
        device
            .bind_image_memory(image, image_alloc.memory(), image_alloc.offset())
            .map_err(|e| format!("Fallo al vincular memoria IBL: {}", e))?;

        let cmd = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .map_err(|e| format!("Fallo al asignar command buffer IBL: {}", e))?[0];

        device
            .begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|e| format!("Error al iniciar command buffer IBL: {}", e))?;

        let full_range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(0)
            .level_count(mip_levels)
            .base_array_layer(0)
            .layer_count(6);

        let to_transfer = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(full_range)
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_transfer],
        );

        let mut regions = Vec::with_capacity((mip_levels * 6) as usize);
        let mut offset = 0u64;
        for mip in 0..mip_levels {
            let lado = (size >> mip).max(1);
            for cara in 0..6 {
                regions.push(
                    vk::BufferImageCopy::default()
                        .buffer_offset(offset)
                        .buffer_row_length(0)
                        .buffer_image_height(0)
                        .image_subresource(
                            vk::ImageSubresourceLayers::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .mip_level(mip)
                                .base_array_layer(cara)
                                .layer_count(1),
                        )
                        .image_offset(vk::Offset3D::default().x(0).y(0).z(0))
                        .image_extent(vk::Extent3D {
                            width: lado,
                            height: lado,
                            depth: 1,
                        }),
                );
                offset += (lado as u64) * (lado as u64) * 8;
            }
        }
        device.cmd_copy_buffer_to_image(
            cmd,
            staging_buffer,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &regions,
        );

        let to_shader = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(full_range)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ);
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_shader],
        );

        device
            .end_command_buffer(cmd)
            .map_err(|e| format!("Error al finalizar command buffer IBL: {}", e))?;
        let fence = device
            .create_fence(&vk::FenceCreateInfo::default(), None)
            .map_err(|e| format!("Fallo al crear fence IBL: {}", e))?;
        let cmds = [cmd];
        device
            .queue_submit(
                queue,
                &[vk::SubmitInfo::default().command_buffers(&cmds)],
                fence,
            )
            .map_err(|e| format!("Error en queue_submit IBL: {}", e))?;
        // Fence temporal IBL: al tope se propaga sin destruir fence
        // ni staging (la GPU aún puede estar leyéndolo).
        crate::context::esperar_fence(device, fence, "subida IBL")
            .map_err(|e| format!("Error esperando fence IBL: {}", e))?;
        device.destroy_fence(fence, None);
        device.free_command_buffers(command_pool, &cmds);
        allocator
            .free(staging_alloc)
            .map_err(|e| format!("Fallo al liberar staging IBL: {}", e))?;
        device.destroy_buffer(staging_buffer, None);

        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::CUBE)
            .format(vk::Format::R16G16B16A16_SFLOAT)
            .subresource_range(full_range);
        let image_view = device
            .create_image_view(&view_info, None)
            .map_err(|e| format!("Fallo al crear vista IBL: {}", e))?;

        Ok(IblCubeTexture {
            image,
            allocation: Some(image_alloc),
            image_view,
        })
    }
}

/// Un cubemap de entorno vivo (IBL): imagen cúbica R16F con su cadena
/// de mips precocinada en CPU y su vista TYPE_CUBE.
pub struct IblCubeTexture {
    pub image: vk::Image,
    pub allocation: Option<Allocation>,
    pub image_view: vk::ImageView,
}

impl IblCubeTexture {
    pub fn destroy(&mut self, device: &ash::Device, allocator: &mut Allocator) {
        unsafe {
            device.destroy_image_view(self.image_view, None);
            if let Some(alloc) = self.allocation.take() {
                let _ = allocator.free(alloc);
            }
            device.destroy_image(self.image, None);
        }
    }
}

/// Una entrada viva del `graph_props_pool`: el set asignado, el buffer
/// CpuToGpu que respalda su binding 1 y el puntero mapeado para que
/// `update_graph_props_set` pueda volcar datos sin reabrir el mapeo.
/// R9 (G1): `packed_len` es la longitud LÓGICA del último empaquetado
/// subido y `last_uploaded` sus bytes; con ellos `update_graph_props_set`
/// decide entre mantener, subir o recrear el set.
pub struct GraphPropsEntry {
    pub set: vk::DescriptorSet,
    pub buffer: vk::Buffer,
    #[allow(dead_code)]
    pub allocation: Option<Allocation>,
    pub mapped: *mut u8,
    pub size: u64,
    pub packed_len: usize,
    pub last_uploaded: Vec<u8>,
}

/// Una cascada ya calculada por la app (`glass_core::math::CascadeVp`):
/// VP de la luz, radio de la caja, distancia `fin` de la cascada y sesgo
/// de normal en metros de mundo (viaja en `cascade_data.y`).
#[derive(Clone, Copy, Debug)]
pub struct ShadowCascadeFrame {
    pub vp: [f32; 16],
    pub radio: f32,
    pub fin: f32,
    pub bias_normal: f32,
}

pub struct GlassRenderer {
    pub device: Arc<ash::Device>,
    pub allocator: Arc<Mutex<Allocator>>,
    pub swapchain: SwapchainContext,
    pub swapchain_render_pass: vk::RenderPass,
    pub swapchain_framebuffers: Vec<vk::Framebuffer>,
    pub offscreen: OffscreenTarget,
    /// Set 4 (R2-D): color y profundidad de escena. Se crea una vez en el
    /// constructor; ningún pipeline lo usa todavía (eso es R3).
    pub scene_set4_layout: vk::DescriptorSetLayout,
    /// Texturas de escena de la vista de Escena y de la vista de Juego.
    pub scene_textures: Option<SceneTextures>,
    pub game_textures: Option<SceneTextures>,
    /// Nombres de los pipelines de grafo registrados con mezcla != Opaque.
    /// Es lo que dispara el corte en `record_view_pass` sin tener que
    /// guardar la mezcla dentro de `GraphicsPipeline`.
    pub graph_transparent_names: std::collections::HashSet<String>,
    pub game_offscreen: OffscreenTarget,
    /// Objetivos LDR de presentación (bloque de gráficos): con el post
    /// activo, los objetivos de arriba son HDR (lineal, R16G16B16A16_
    /// SFLOAT) y la pasada final escribe aquí; la UI 2D, el blit del
    /// standalone y egui consumen ESTOS, con el formato y el layout de
    /// siempre. Sin post, el 3D se dibuja directamente aquí con los
    /// pipelines `*_legacy` y la cadena no se ejecuta.
    pub final_offscreen: OffscreenTarget,
    pub final_game_offscreen: OffscreenTarget,
    /// Preview diminuto (256×192, LDR) donde se dibuja la esfera del grafo (R5-C).
    pub graph_preview_offscreen: OffscreenTarget,
    /// Objetivos HDR de las vistas de portal (bloque Portales):
    /// la escena renderizada desde las cámaras virtuales de
    /// cada portal de la pareja. Las superficies de portal los
    /// muestrean con `portal_sets` (set 4, layout del lightmap).
    pub portal_targets: [OffscreenTarget; 2],
    /// Sets que muestrean `portal_targets` (uno por objetivo).
    pub portal_sets: [vk::DescriptorSet; 2],
    /// Pipelines de la superficie de portal (HDR y legacy).
    pub portal_pipeline: GraphicsPipeline,
    pub portal_pipeline_legacy: GraphicsPipeline,
    /// Pipelines del quad de canvas (V7, P2b): variante premultiplicada
    /// (mezcla ONE / ONE_MINUS_SRC_ALPHA, test de profundidad activo,
    /// sin escritura), HDR y legacy.
    pub canvas_quad_pipeline: GraphicsPipeline,
    pub canvas_quad_pipeline_legacy: GraphicsPipeline,
    /// Pipelines del skybox procedural (HDR y legacy): solo vista de
    /// juego v1 (la de Escena del editor no lo dibuja todavía).
    pub skybox_pipeline: GraphicsPipeline,
    pub skybox_pipeline_legacy: GraphicsPipeline,
    /// Malla unidad del quad de canvas (XY ±0.5, normal +Z, UV 0..1),
    /// propiedad del renderer: la dibujan todos los quads de canvas.
    pub canvas_quad_mesh: GpuMesh,
    /// Pool de los sets que muestrean las RT de los canvas (uno por
    /// RT, creado con ella y liberado con ella). FREE_DESCRIPTOR_SET:
    /// los sets se liberan al destruir la RT. Máximo 8 sets (P4 lo
    /// revisará con multi-canvas).
    pub canvas_descriptor_pool: vk::DescriptorPool,
    /// Sets de canvas en uso (para no superar el máximo del pool).
    pub canvas_sets_en_uso: u32,
    pub pipeline: GraphicsPipeline,
    pub mesh_pipeline: GraphicsPipeline,
    pub pbr_pipeline: GraphicsPipeline,
    /// Gemelos instanciados del PBR opaco (HDR y legacy): mismos layouts
    /// que `pbr_pipeline`, con el binding 1 por instancia.
    pub pbr_pipeline_instanced: GraphicsPipeline,
    pub pbr_pipeline_instanced_legacy: GraphicsPipeline,
    /// Gemelos WIREFRAME del PBR (POLYGON_MODE_LINE, fragmento plano):
    /// dibujan las mallas con `MeshData.wireframe`. `None` si el
    /// dispositivo no soporta fillModeNonSolid — entonces esas
    /// mallas se dibujan rellenas por el camino normal.
    pub mesh_wireframe_pipeline: Option<GraphicsPipeline>,
    pub mesh_wireframe_pipeline_legacy: Option<GraphicsPipeline>,
    /// Pipeline de mallas con piel (bloque de skinning): ver
    /// `pipeline::GraphicsPipeline::new_skinned_pipeline`.
    pub skinned_pipeline: GraphicsPipeline,
    /// Gemelos de los pipelines de arriba contra el render pass LDR y,
    /// en el PBR/piel, con el fragmento `pbr_legacy.frag` (ACES dentro):
    /// el camino sin post, bit a bit el de antes del bloque.
    pub triangle_pipeline_legacy: GraphicsPipeline,
    /// Pipeline de partículas (Fase 8P) y su gemelo legacy.
    pub particle_pipeline: GraphicsPipeline,
    pub particle_pipeline_legacy: GraphicsPipeline,
    /// Geometría de partículas del frame, por vista.
    pub particle_scene: ParticleBuffers,
    pub particle_game: ParticleBuffers,
    /// Buffers de instancias por vista (escena / juego).
    pub instance_scene: InstanceBuffers,
    pub instance_game: InstanceBuffers,
    /// Pipeline de líneas del editor (rejilla) y su gemelo legacy,
    /// con el buffer de vértices del frame y su view-proj.
    pub editor_line_pipeline: GraphicsPipeline,
    pub editor_line_pipeline_legacy: GraphicsPipeline,
    pub editor_line_buffers: EditorLineBuffers,
    pub editor_grid_vp: [f32; 16],
    /// Contorno de selección de la vista de Escena (casco invertido de
    /// la malla, sin escritura de profundidad), sin y con piel, cada
    /// uno con su gemelo legacy (render pass LDR).
    pub selection_outline_pipeline: GraphicsPipeline,
    pub selection_outline_pipeline_legacy: GraphicsPipeline,
    pub selection_outline_skinned_pipeline: GraphicsPipeline,
    pub selection_outline_skinned_pipeline_legacy: GraphicsPipeline,
    /// Draws de partículas grabados en el último render_views.
    pub particle_draws: std::cell::Cell<u32>,
    pub mesh_pipeline_legacy: GraphicsPipeline,
    pub pbr_pipeline_legacy: GraphicsPipeline,
    pub skinned_pipeline_legacy: GraphicsPipeline,
    /// Recursos del mapa de sombras del sol (módulo `shadow`).
    pub shadow: crate::shadow::ShadowResources,
    /// Cadena de post-procesado (módulo `post`).
    pub post: crate::post::PostChain,
    /// ¿Post activo? Se lee de `GLASS_POST` al crear el renderer
    /// (defecto: activo). Sin post, `render_post` no hace nada y
    /// `render_views` dibuja en los objetivos LDR con los pipelines
    /// legacy.
    pub post_enabled: bool,
    /// ¿La presentación (blit al swapchain y overlay del Canvas)
    /// usa la vista de JUEGO en vez de la de escena? Solo lo activa
    /// el binario con editor en modo standalone: allí la app es un
    /// juego, no el editor, y presentar la vista de escena dejaba
    /// fuera el FOV de la cámara de juego (la mira no se veía). En
    /// el binario puro no hace falta: su «vista de escena» ya es la
    /// de juego (vp_scene == vp_game).
    pub present_game: bool,
    /// Parámetros del post (umbral/intensidad del bloom, viñeta,
    /// exposición), con overrides de entorno al crear el renderer.
    pub post_settings: crate::post::PostSettings,
    /// Clear de la vista de juego publicado por la app desde la
    /// cámara activa (clear_flags/background Unity); None = fondo
    /// heredado del motor.
    game_clear: Option<[f32; 4]>,
    /// Skybox procedural publicado por la app para este frame (solo
    /// si la cámara de juego limpia con ClearFlags Skybox y la escena
    /// declara material procedural); None = no se dibuja.
    game_skybox: Option<SkyboxFrame>,
    /// ¿Sombras activas? De `GLASS_SHADOWS` (defecto: activas). Solo
    /// apaga el efecto: el pase se salta y el UBO se publica inactivo.
    pub shadows_enabled: bool,
    /// Cascadas del frame en curso (lado CPU; la vuelca
    /// `render_views` al UBO del set 2 tras el fence).
    shadow_cascades: [ShadowCascadeFrame; 4],
    /// Distancia D del cono de sombras (el inicio del fade es 0,9·D).
    shadow_distancia: f32,
    /// Actividad publicada por la app; GLASS_SHADOWS=0 la apaga después.
    shadow_activa: bool,
    /// Dirección de la cámara activa (xyz).
    shadow_cam_dir: [f32; 3],
    /// Segundo juego de cascadas: el de la vista de Escena del editor,
    /// ajustado a la cámara del editor. Con un solo ajuste (el de la
    /// cámara de juego), el shader de la vista Escena elegía cascada
    /// con SU ojo contra las cajas de la otra cámara: de ahí la cuña
    /// sobre la losa de Víctor y las sombras que desaparecían en esa
    /// vista. Recurso perezoso: solo existe si la app publica este
    /// ajuste (solo el editor lo hace; el player nunca, y sigue con
    /// el juego único de siempre).
    shadow_scene: Option<crate::shadow::ShadowResources>,
    shadow_cascades_scene: [ShadowCascadeFrame; 4],
    shadow_distancia_scene: f32,
    shadow_activa_scene: bool,
    shadow_cam_dir_scene: [f32; 3],
    /// Resultado del volcado del UBO de escena (tras GLASS_SHADOWS):
    /// si el pase de sombras de la vista se graba en este frame.
    sombras_escena_activas: bool,
    /// Layouts que `ShadowResources::new` pide y que nacen en el
    /// constructor; se guardan para crear el recurso de escena de
    /// forma perezosa en `set_shadow_cascades_scene`.
    shadow_joints_layout: vk::DescriptorSetLayout,
    shadow_filler_layout: vk::DescriptorSetLayout,
    /// Niebla del frame (Fase 2): viaja en el UBO de frame junto a la
    /// sombra; la publica la app con set_fog antes de render_views.
    fog_color_dist: [f32; 4],
    fog_far_mode: [f32; 4],
    /// Ambiente de escena del frame (G1): colores lineales del
    /// gradient; los publica la app con set_ambient. Arrancan en los
    /// valores heredados para que sin app el render sea el de siempre.
    ambient_sky: [f32; 4],
    ambient_equator: [f32; 4],
    ambient_ground: [f32; 4],
    /// Atlas de cubos de las sombras puntuales (Fase 2).
    point_shadows: crate::shadow::PointShadowResources,
    /// Luces con sombra del frame, en orden de ranura del UBO.
    point_shadow_lights: Vec<PointShadowLight>,
    /// Pool de sets del set 1 (SSBO de articulaciones) de los
    /// `JointBuffer` por entidad. Los sets se liberan con
    /// FREE_DESCRIPTOR_SET cuando el buffer de una entidad se destruye.
    pub joints_pool: vk::DescriptorPool,
    /// Pipelines de materiales de grafo, por nombre (`graph:<nombre>` en el
    /// `MeshData.shader` de la entidad). Comparten vertex shader y layout
    /// con el PBR; solo cambia el fragmento generado por el grafo.
    pub custom_pipelines: std::collections::HashMap<String, GraphicsPipeline>,
    /// Gemelos de los pipelines de grafo contra el render pass LDR
    /// (mismos SPV; los grafos no mapean tono en ninguna de las dos
    /// rutas). Solo se usan con el post desactivado.
    pub custom_pipelines_legacy: std::collections::HashMap<String, GraphicsPipeline>,
    /// Pipelines CON PIEL por estado de superficie ShaderLab
    /// (`surface:<clave>`), creados por `ensure_material_pipeline`
    /// junto a su gemelo rígido.
    pub custom_skinned_pipelines: std::collections::HashMap<String, GraphicsPipeline>,
    pub custom_skinned_pipelines_legacy: std::collections::HashMap<String, GraphicsPipeline>,
    /// Canal global de los grafos (bloques «punto de interacción» y
    /// «huella con forma», más el tiempo del motor y las ranuras de
    /// usuario de R6-A): layout del set 1 (`GraphGlobals`, 67 vec4
    /// UNIFORM_BUFFER leídos en vértices y fragmento) que comparten
    /// TODOS los pipelines de grafo y solo ellos — el PBR, las mallas y
    /// la piel conservan sus layouts de siempre. El Renderer posee el
    /// layout, el pool, el buffer y el set; el valor CPU vive en
    /// `graph_globals` y se vuelca al buffer al principio de
    /// `render_views`, tras la espera del fence (el mismo patrón de
    /// sincronización que los `JointBuffer`: un frame en vuelo).
    pub graph_globals_layout: vk::DescriptorSetLayout,
    /// Pipelines de profundidad por grafo con pase Shadow (Fase 2S):
    /// la etapa de vértices del grafo contra el render pass de sombras
    /// del sol. `graph_depth_clip_pipelines` es la variante con el
    /// fragmento de recorte alfa (grafos con propiedad `alpha_clip`).
    pub graph_depth_pipelines: std::collections::HashMap<String, (vk::Pipeline, vk::PipelineLayout)>,
    /// Grafos cuyo pipeline de profundidad lleva el fragmento de sombra
    /// sintetizado del Master Stack (R2): su fragmento muestrea el set 0
    /// aunque el proyector no traiga el `alpha_clip` legacy.
    pub graph_shadow_sintetizado: std::collections::HashSet<String>,
    pub graph_depth_clip_pipelines: std::collections::HashMap<String, (vk::Pipeline, vk::PipelineLayout)>,
    /// Layout del set 7 (mapas de superficie del material PBR): una
    /// única instancia que comparten todos los pipelines de la
    /// familia PBR y los sets que compone la caché de assets.
    pub material_maps_layout: vk::DescriptorSetLayout,
    /// Pipeline de profundidad con recorte alfa para materiales PBR
    /// (vértice PBR + depth_clip.frag): la sombra del sol de un
    /// material con alpha_clip se proyecta con él.
    pub pbr_depth_clip_pipeline: (vk::Pipeline, vk::PipelineLayout),
    /// Set 7 neutro del renderer (normal plana + blancas): respaldo
    /// para los lotes PBR sin set de mapas (dibujos internos) cuando
    /// el pipeline declara el set 7.
    pub material_maps_neutral_set: vk::DescriptorSet,
    /// Pool propio del set neutro (1 set, 4 descriptores).
    material_maps_neutral_pool: vk::DescriptorPool,
    /// Sampler del set neutro.
    material_maps_neutral_sampler: vk::Sampler,
    /// Texturas 1×1 del set neutro (plana UNORM, blanca): se conservan
    /// para que sus vistas sigan vivas.
    material_maps_neutral_textures: Option<(crate::mesh::GpuTexture, crate::mesh::GpuTexture)>,
    pub graph_outline_pipelines: std::collections::HashMap<String, GraphicsPipeline>,
    pub graph_outline_pipelines_legacy: std::collections::HashMap<String, GraphicsPipeline>,
    /// Contadores de enlaces del frame (Fase 2S, S6): se reinician al
    /// abrir `render_views` y los acumula el bucle de mallas de cada
    /// pase de vista.
    pub frame_pipeline_binds: std::cell::Cell<u32>,
    pub frame_descriptor_binds: std::cell::Cell<u32>,
    /// Draws indexados REALES del bucle de mallas en las vistas de
    /// escena y juego (render instanciado): un ítem suelto cuenta 1 y
    /// un grupo instanciado cuenta 1, así que este contador baja de N
    /// a ~grupos cuando la agrupación actúa. Lo resetea render_views.
    pub frame_draw_calls: std::cell::Cell<u32>,
    /// Pool del que sale el único set global (no se libera nunca).
    pub graph_globals_pool: vk::DescriptorPool,
    /// El set global ya enlazado al buffer; se enlaza en el índice 1 en
    /// cada dibujo con pipeline de grafo.
    pub graph_globals_set: vk::DescriptorSet,
    /// Buffer de los vec4 globales (32 B, CpuToGpu, mapeado
    /// persistentemente).
    pub graph_globals_buffer: vk::Buffer,
    #[allow(dead_code)]
    graph_globals_allocation: Option<Allocation>,
    graph_globals_mapped: *mut u8,
    /// Sampler de las texturas globales (R6-A2, set 1 binding 2): lineal
    /// + repeat, propio para no depender del de material.
    graph_global_textures_sampler: vk::Sampler,
    /// Vistas escritas en el binding 2 del set global (null = aún sin escribir).
    graph_global_textures_views: [vk::ImageView; glass_core::globals::GLOBAL_TEXTURE_SLOTS],
    /// Buffer de respaldo del binding 1 (propiedades de grafo) para las
    /// mallas que dibujan con el set global en vez de un set de
    /// instancia propio: 32 vec4 a cero, el tope de propiedades que
    /// `GraphPropsEntry` puede declarar. Sin este buffer el binding 1
    /// del set global quedaría sin escribir y la validación de Vulkan
    /// fallaría en cuanto el layout exige dos bindings.
    pub graph_props_dummy_buffer: vk::Buffer,
    #[allow(dead_code)]
    graph_props_dummy_allocation: Option<Allocation>,
    #[allow(dead_code)]
    graph_props_dummy_mapped: *mut u8,
    /// Pool de sets de propiedades por instancia (CL-2S2a): cada malla
    /// que publica sus propias propiedades de grafo (distintas del
    /// canal global) se lleva un set de aquí en vez de compartir
    /// `graph_globals_set`. 64 sets, 128 descriptores de UBO (2 por
    /// set, el máximo de bindings del layout).
    pub graph_props_pool: vk::DescriptorPool,
    /// Entradas vivas del pool anterior, indexadas por el
    /// `vk::DescriptorSet` que `create_graph_props_set` devolvió.
    pub graph_props_sets: Vec<GraphPropsEntry>,
    /// Valor actual del canal global, en el lado CPU: el bloque UBO
    /// completo (`GraphGlobalsBlock`, 67 vec4): punto de interacción
    /// (posición de mundo + radio en el w), forma de su huella (semiejes
    /// X/Z de la caja, rotación Y en radianes y discriminador 0 = esfera
    /// / 1 = caja), tiempo del motor en `engine_time.x` y las 64 ranuras
    /// de usuario. Inactivo =
    /// `glass_core::globals::initial_graph_globals_block()`.
    graph_globals: glass_core::globals::GraphGlobalsBlock,
    /// Set 3 de los pipelines PBR y de piel: el UBO de luces puntuales
    /// del frame (hasta 8 Point/Spot; la Spot emite con su cono).
    /// Mismo patrón de buffer mapeado CpuToGpu y de volcado
    /// por frame que el canal de grafos. El renderer posee layout, pool,
    /// buffer y set; el valor CPU vive en `point_lights` y la app lo
    /// publica con `set_point_lights` antes de `render_views`.
    pub point_lights_layout: vk::DescriptorSetLayout,
    /// Pool del que sale el único set de luces (no se libera nunca).
    pub point_lights_pool: vk::DescriptorPool,
    /// El set de luces ya enlazado al buffer; se enlaza en el índice 3
    /// en cada dibujo PBR o con piel.
    pub point_lights_set: vk::DescriptorSet,
    /// Buffer del UBO de luces (272 B, CpuToGpu, mapeado).
    pub point_lights_buffer: vk::Buffer,
    #[allow(dead_code)]
    point_lights_allocation: Option<Allocation>,
    point_lights_mapped: *mut u8,
    /// Valor actual del UBO de luces en el lado CPU.
    point_lights: PointLightsUbo,
    /// Paso entre ranuras del buffer de luces (656 alineado al
    /// `min_uniform_buffer_offset_alignment` del dispositivo).
    point_lights_stride: u64,
    /// Ranuras por objeto pendientes de volcar en `upload_frame_ubos`.
    object_lights_pending: Vec<(u32, PointLightsUbo)>,
    /// Render instanciado: contenido conocido de cada ranura de
    /// luces (hash FNV-1a de su UBO y copia para verificar) y su
    /// ranura canónica — la primera con el mismo contenido. Dos
    /// objetos con listas de luces idénticas comparten canónica y
    /// pueden agruparse aunque su ranura propia difiera.
    slot_hash: Vec<u64>,
    slot_ubo: Vec<Option<PointLightsUbo>>,
    slot_canon: Vec<u32>,
    slot_canon_dirty: bool,
    /// Sets 4 y 5 (lightmap horneado): atlas + UBO de grupos. Mismo
    /// patrón de propiedad que el set 3. Sin bake publicado, el set 4
    /// enlaza una textura 1×1 negra y el UBO está a ceros: el PBR se
    /// comporta como siempre (lm_params = -1 en cada dibujo).
    pub lm_tex_layout: vk::DescriptorSetLayout,
    pub lm_data_layout: vk::DescriptorSetLayout,
    /// Pool de los sets del lightmap (defecto, datos y atlas vigente).
    pub lm_pool: vk::DescriptorPool,
    /// Set 4 vigente: el del atlas publicado o el de la textura 1×1.
    pub lm_tex_set: vk::DescriptorSet,
    /// Set 4 de la textura 1×1 negra (al que vuelve `clear_lightmap`).
    lm_default_tex_set: vk::DescriptorSet,
    /// Set 4 reutilizable del atlas publicado: `set_lightmap` solo
    /// reescribe su enlace (el pool no admite liberar sets).
    lm_runtime_tex_set: vk::DescriptorSet,
    /// Set 5 ya enlazado al buffer de grupos.
    pub lm_data_set: vk::DescriptorSet,
    pub lm_data_buffer: vk::Buffer,
    #[allow(dead_code)]
    lm_data_allocation: Option<Allocation>,
    lm_data_mapped: *mut u8,
    /// Muestreador propio del atlas (lineal, clamp).
    lm_sampler: vk::Sampler,
    /// La textura 1×1 negra por defecto: nadie la lee por el campo, pero
    /// conservarla viva es su función (el set por defecto la muestrea).
    #[allow(dead_code)]
    lm_default_texture: Option<crate::mesh::GpuTexture>,
    /// El atlas publicado por `set_lightmap`, si lo hay.
    lm_atlas_texture: Option<crate::mesh::GpuTexture>,
    /// Entidad → índice en el UBO de grupos.
    lm_index: std::collections::HashMap<u64, u32>,
    /// Tamaño del atlas vigente (1 si no hay bake). Negativo =
    /// lightmap importado por UV2+ST (ver pbr.frag lm_uv).
    lm_atlas_size: f32,
    /// Set 6 (IBL de skybox): layout, pool y set único del renderer,
    /// UBO de parámetros mapeado y cubemap vigente. Sin entorno
    /// publicado, el cubemap es el 1×1 negro y `ibl_params.z = 0`:
    /// el shader conserva el ambiente hemisférico de siempre.
    pub ibl_set_layout: vk::DescriptorSetLayout,
    ibl_pool: vk::DescriptorPool,
    ibl_set: vk::DescriptorSet,
    ibl_params_buffer: vk::Buffer,
    #[allow(dead_code)]
    ibl_params_allocation: Option<Allocation>,
    ibl_params_mapped: *mut u8,
    ibl_sampler: vk::Sampler,
    ibl_cube_texture: Option<IblCubeTexture>,
    /// Pase 2D del Canvas de juego (sin egui) para el standalone: ver
    /// `render_ui_overlay` y el módulo `ui`.
    pub ui: UiRenderer,
    /// Pase 2D del atlas de imágenes del Canvas (UI v2); None si
    /// la escena activa no usa elementos Imagen.
    pub ui_images: Option<UiRenderer>,
    /// Pases 2D de fuentes con nombre (UI v2): una UiRenderer por
    /// fuente de assets/fonts usada por la escena; se crean bajo
    /// demanda con `ensure_named_font`.
    pub ui_named_fonts: std::collections::HashMap<String, UiRenderer>,
    pub command_pool: vk::CommandPool,
    pub command_buffer: vk::CommandBuffer,
    pub fence: vk::Fence,
    pub image_available_semaphore: vk::Semaphore,
    pub render_finished_semaphores: Vec<vk::Semaphore>,
    /// Descriptor set de respaldo para los caminos que dibujan sin pasar por
    /// la AssetCache (capturas offscreen): el set de la textura blanca por
    /// defecto. La app lo fija al crear esa textura; si queda nulo, los
    /// dibujos de ese camino no enlazan set (camino de deuda ya documentado
    /// en `render_offscreen_scene`).
    pub fallback_set: vk::DescriptorSet,
    /// Pool de queries de timestamp para medir la duración del pase principal
    /// (`render_views`). VK_NULL_HANDLE si el dispositivo o la familia gráfica
    /// no admiten timestamps: la telemetría queda desactivada sin tocar el render.
    /// En esta fase SOLO se mide `render_views`; portal/post/ui quedan fuera.
    timestamp_pool: vk::QueryPool,
    /// Periodo de los timestamps en ns/tick (`limits.timestamp_period`).
    timestamp_period: f32,
    /// Última duración medida del pase principal, en microsegundos.
    gpu_render_us: Option<u64>,
    /// Hay una query escrita en un frame en vuelo pendiente de leer.
    timestamp_pending: bool,
    /// Caché de readback de captura PS-6 (`leer_final_juego`): buffer de
    /// staging GpuToCpu reutilizable que solo crece, nulo hasta la primera
    /// captura. Se libera en Drop.
    captura_staging_buffer: vk::Buffer,
    /// Memoria del staging de captura; `None` mientras no exista buffer.
    captura_staging_allocation: Option<Allocation>,
    /// Bytes que admite el staging de captura actual (0 si no hay).
    captura_staging_capacidad: u64,
    /// Command buffer propio del readback, asignado de `command_pool` en
    /// la primera captura, para no tocar el `command_buffer` del frame.
    /// Se libera en Drop antes de destruir el pool.
    captura_command_buffer: vk::CommandBuffer,
    /// `nonCoherentAtomSize` del dispositivo: alineación exigida al
    /// invalidar la memoria mapeada del staging de captura (la memoria
    /// GpuToCpu no garantiza HOST_COHERENT).
    captura_atom_size: u64,
}

fn create_swapchain_render_pass(
    device: &ash::Device,
    format: vk::Format,
) -> Result<vk::RenderPass, vk::Result> {
    let attachments = [vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];

    let color_attachment_ref = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];

    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_attachment_ref)];

    let dependencies = [vk::SubpassDependency::default()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .src_access_mask(vk::AccessFlags::empty())
        .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];

    let create_info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(&subpasses)
        .dependencies(&dependencies);

    unsafe { device.create_render_pass(&create_info, None) }
}

fn create_swapchain_framebuffers(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    views: &[vk::ImageView],
    extent: vk::Extent2D,
) -> Result<Vec<vk::Framebuffer>, vk::Result> {
    let mut framebuffers = Vec::with_capacity(views.len());
    for &view in views {
        let attachments = [view];
        let create_info = vk::FramebufferCreateInfo::default()
            .render_pass(render_pass)
            .attachments(&attachments)
            .width(extent.width)
            .height(extent.height)
            .layers(1);
        let fb = unsafe { device.create_framebuffer(&create_info, None)? };
        framebuffers.push(fb);
    }
    Ok(framebuffers)
}

/// Grupo de dibujo instanciado: varios ítems con la misma clave
/// (malla, material, rango, luces y campos por vista/material de los
/// push constants) que se dibujan con UNA `cmd_draw_indexed` usando el
/// buffer de instancias de la vista.
#[derive(Debug, Clone, Copy)]
pub struct InstancedGroup {
    /// Índice del ítem representativo en la lista de la vista: de él
    /// salen la malla, los sets y los campos por vista/material.
    pub representative: usize,
    /// Rango de índices de la malla (compartido por el grupo).
    pub range: (u32, u32),
    /// Primera instancia del grupo en el buffer de la vista.
    pub first_instance: u32,
    /// Número de instancias del grupo.
    pub count: u32,
}

/// Plan de instanciado de una vista para un frame: los grupos, qué
/// ítems quedan agrupados (esos NO se dibujan por el camino por ítem)
/// y el contenido del buffer de instancias, en orden de grupo.
pub struct ViewInstancing {
    /// VP de la vista recuperada de los propios ítems (ver
    /// `plan_instancing`).
    pub vp: [f32; 16],
    pub groups: Vec<InstancedGroup>,
    pub grouped: Vec<bool>,
    pub instances: Vec<InstanceData>,
}

/// Clave de agrupación: identidad de los buffers de la malla, sets,
/// rango de índices, ranura de luces y los bits exactos de los campos
/// por vista/material de los push constants (los que el camino
/// instanciado sigue empujando una vez por grupo). Los campos por
/// entidad (model, object_color, lm_params) NO están en la clave: son
/// los que viajan por instancia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct InstancedKey {
    vertex_buffer: u64,
    index_buffer: u64,
    tex_set: u64,
    props_set: u64,
    light_slot: u32,
    range: (u32, u32),
    cola: i32,
    uniformes: [u32; 24],
}

impl InstancedKey {
    fn from_item(item: &MeshDrawItem, canon: &[u32]) -> Self {
        use ash::vk::Handle;
        let p = &item.1;
        let mut uniformes = [0u32; 24];
        let campos: [&[f32; 4]; 6] = [
            &p.light_dir,
            &p.light_color,
            &p.material_params,
            &p.camera_pos,
            &p.emissive,
            &p.uv_transform,
        ];
        for (i, c) in campos.iter().enumerate() {
            for (j, v) in c.iter().enumerate() {
                uniformes[i * 4 + j] = v.to_bits();
            }
        }
        Self {
            vertex_buffer: item.0.vertex_buffer.as_raw(),
            index_buffer: item.0.index_buffer.as_raw(),
            tex_set: item.2.as_raw(),
            props_set: item.5.map_or(0, |s| s.as_raw()),
            // La ranura entra canonizada: objetos con la misma
            // lista de luces comparten grupo aunque su ranura
            // propia difiera (el grupo enlaza la del representante,
            // de contenido idéntico).
            light_slot: canon.get(item.6 as usize).copied().unwrap_or(item.6),
            range: item.4,
            cola: item.8,
            uniformes,
        }
    }
}

/// Multiplicación de matrices 4×4 en columna mayor (la convención de
/// los push constants y de GLSL): `r = a · b`.
fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut r = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut s = 0.0f32;
            for k in 0..4 {
                s += a[k * 4 + row] * b[col * 4 + k];
            }
            r[col * 4 + row] = s;
        }
    }
    r
}

/// Inversa de una 4×4 en columna mayor por cofactores; `None` si el
/// determinante es ~0 (modelo degenerado: escala cero o similar). Se
/// llama una vez por vista y frame (recuperar la VP), así que prima
/// la claridad sobre la velocidad: elemento (fila, col) = m[col*4+fila]
/// y la inversa es la adjunta (cofactores traspuestos) entre el det.
fn mat4_inverse(m: &[f32; 16]) -> Option<[f32; 16]> {
    let e = |fila: usize, col: usize| m[col * 4 + fila];
    // Determinante 3×3 del menor (f, c): la matriz sin esa fila/columna.
    let menor = |f: usize, c: usize| -> f32 {
        let mut v = [0.0f32; 9];
        let mut k = 0;
        for col in 0..4 {
            if col == c {
                continue;
            }
            for fila in 0..4 {
                if fila == f {
                    continue;
                }
                v[k] = e(fila, col);
                k += 1;
            }
        }
        // v está en columna mayor: det de la 3×3 por la primera fila.
        v[0] * (v[4] * v[8] - v[5] * v[7]) - v[1] * (v[3] * v[8] - v[5] * v[6])
            + v[2] * (v[3] * v[7] - v[4] * v[6])
    };
    let cofactor = |f: usize, c: usize| -> f32 {
        let signo = if (f + c).is_multiple_of(2) { 1.0 } else { -1.0 };
        signo * menor(f, c)
    };
    let det: f32 = (0..4).map(|c| e(0, c) * cofactor(0, c)).sum();
    if det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for fila in 0..4 {
            // Adjunta: el cofactor traspuesto.
            out[col * 4 + fila] = cofactor(col, fila) * inv_det;
        }
    }
    Some(out)
}

/// Construye el plan de instanciado de una vista. Elegibles: solo los
/// ítems del PBR estándar (`shader_name == None`); los de grafo,
/// transparentes y contornos quedan fuera y se dibujan por ítem. Un
/// grupo necesita 2+ ítems con la misma clave; los grupos de 1 se
/// deshacen (dibujarlos por ítem evita el cambio de pipeline).
///
/// La VP de la vista no viaja en `MeshDrawItem` (cada ítem trae su
/// mvp = VP · model ya compuesto por la app), así que se recupera del
/// primer ítem con modelo invertible: VP = mvp · model⁻¹. Sin un
/// ítem así no hay plan y la vista entera va por ítem.
pub fn plan_instancing(meshes: &[MeshDrawItem], canon: &[u32]) -> Option<ViewInstancing> {
    // Diagnóstico general: GLASS_NO_INSTANCING=1 dibuja todo por ítem
    // (aislar el camino instanciado del resto, como GLASS_NO_CULL).
    if std::env::var_os("GLASS_NO_INSTANCING").is_some() {
        return None;
    }
    let mut vp: Option<[f32; 16]> = None;
    for item in meshes {
        if item.3.is_none() {
            if let Some(inv) = mat4_inverse(&item.1.model) {
                vp = Some(mat4_mul(&item.1.mvp, &inv));
                break;
            }
        }
    }
    let vp = vp?;

    use std::collections::HashMap;
    let mut indice: HashMap<InstancedKey, usize> = HashMap::new();
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for (i, item) in meshes.iter().enumerate() {
        if item.3.is_some() {
            continue;
        }
        let key = InstancedKey::from_item(item, canon);
        match indice.get(&key) {
            Some(&g) => grupos[g].push(i),
            None => {
                indice.insert(key, grupos.len());
                grupos.push(vec![i]);
            }
        }
    }

    let mut grouped = vec![false; meshes.len()];
    let mut instances: Vec<InstanceData> = Vec::new();
    let mut out: Vec<InstancedGroup> = Vec::new();
    for miembros in grupos {
        if miembros.len() < 2 {
            continue;
        }
        let first_instance = instances.len() as u32;
        for &i in &miembros {
            grouped[i] = true;
            instances.push(meshes[i].1.instance_data());
        }
        out.push(InstancedGroup {
            representative: miembros[0],
            range: meshes[miembros[0]].4,
            first_instance,
            count: miembros.len() as u32,
        });
    }
    if out.is_empty() {
        return None;
    }
    // Grupos en orden de cola: el bucle de dibujo los vence cuando
    // llega un ítem rígido de cola mayor (orden Unity).
    out.sort_by_key(|g| meshes[g.representative].8);
    Some(ViewInstancing {
        vp,
        groups: out,
        grouped,
        instances,
    })
}

/// R9 (G1): acción sobre el set de propiedades de un grafo ante un
/// empaquetado nuevo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphPropsSetAction {
    /// Bytes idénticos a lo último subido: no tocar nada (caso de cada frame).
    Keep,
    /// Misma longitud y bytes distintos: cambio de valor o reordenación sin
    /// cambio de tamaño. Basta con copiar en el buffer existente.
    Upload,
    /// Longitud distinta (se añade o quita una propiedad, o una reordenación
    /// cambia el padding std140) o el set aún no existe: recrear buffer y set.
    Recreate,
}

/// R9 (G1): `current_packed_len` es la longitud LÓGICA del último
/// empaquetado subido (no el tamaño reservado, que va redondeado). `None`
/// si el set no existe.
pub fn graph_props_set_action(
    current_packed_len: Option<usize>,
    last_uploaded: &[u8],
    packed: &[u8],
) -> GraphPropsSetAction {
    match current_packed_len {
        None => GraphPropsSetAction::Recreate,
        Some(len) if len != packed.len() => GraphPropsSetAction::Recreate,
        Some(_) if last_uploaded == packed => GraphPropsSetAction::Keep,
        Some(_) => GraphPropsSetAction::Upload,
    }
}

/// R9 (G1): tamaño a reservar para el UBO de propiedades. Es como mínimo
/// 16 bytes, porque Vulkan no admite buffers de tamaño 0 (caso de un grafo
/// sin propiedades), y va redondeado a 16 (std140).
pub fn graph_props_alloc_size(packed_len: usize) -> u64 {
    let len = packed_len.max(16);
    ((len + 15) & !15) as u64
}

impl GlassRenderer {
    pub fn new(context: &VulkanContext, width: u32, height: u32) -> Result<Self, RendererError> {
        let device = Arc::new(unsafe {
            ash::Device::load(context.instance.fp_v1_0(), context.device.handle())
        });

        // 1. Inicializar GPU Allocator compartido
        let allocator = Arc::new(Mutex::new(Allocator::new(&AllocatorCreateDesc {
            instance: context.instance.clone(),
            device: context.device.clone(),
            physical_device: context.physical_device,
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })?));

        // 2. Inicializar Swapchain
        let swapchain = SwapchainContext::new(
            &context.instance,
            device.clone(),
            crate::swapchain::SwapchainTarget {
                surface_loader: &context.surface_loader,
                surface: context.surface,
                physical_device: context.physical_device,
                width,
                height,
                old_swapchain: None,
            },
        )?;

        // 3. Crear RenderPass y Framebuffers para Swapchain
        let swapchain_render_pass = create_swapchain_render_pass(&device, swapchain.format)?;
        let swapchain_framebuffers = create_swapchain_framebuffers(
            &device,
            swapchain_render_pass,
            &swapchain.image_views,
            swapchain.extent,
        )?;

        // Flags del bloque de gráficos, leídos una sola vez del
        // entorno: GLASS_POST=0 apaga la cadena de post y
        // GLASS_SHADOWS=0 las sombras (ver el módulo `post`).
        let post_enabled = std::env::var("GLASS_POST").map(|v| v != "0").unwrap_or(true);
        let shadows_enabled = std::env::var("GLASS_SHADOWS").map(|v| v != "0").unwrap_or(true);
        let post_settings = crate::post::PostSettings::from_env();

        // Layouts del set 2 de sombras (el real, para PBR/piel, y el de
        // relleno, para grafos): se crean antes que los pipelines que
        // los referencian en sus layouts.
        let shadow_set_layout = crate::shadow::ShadowResources::create_set_layout(&device)?;
        let shadow_dummy_layout = crate::shadow::ShadowResources::create_dummy_layout(&device)?;

        // 4. Viewports Offscreen desacoplados (1280x720): los de
        // escena/juego en HDR lineal R16G16B16A16_SFLOAT (ahí se dibuja
        // el 3D con el post activo) y los de presentación en el UNORM
        // LDR de siempre (los consume la UI, el blit y egui; sin post,
        // el 3D se dibuja directamente en ellos).
        // R5-C: preview del grafo. Compatible con los pipelines gemelos
        // legacy: mismo formato, profundidad y muestras que
        // `final_offscreen`, solo cambia el tamaño.
        let graph_preview_offscreen = OffscreenTarget::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            256,
            192,
        )?;
        let offscreen = OffscreenTarget::with_format(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1280,
            720,
            vk::Format::R16G16B16A16_SFLOAT,
        )?;
        let game_offscreen = OffscreenTarget::with_format(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1280,
            720,
            vk::Format::R16G16B16A16_SFLOAT,
        )?;
        let final_offscreen = OffscreenTarget::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1280,
            720,
        )?;
        let final_game_offscreen = OffscreenTarget::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1280,
            720,
        )?;

        // 5. Inicializar Pipelines Gráficos (Triángulo por defecto + Mallas 3D + Cook-Torrance PBR)
        // Los de la ruta con post se crean contra el render pass HDR;
        // sus gemelos `*_legacy`, contra el LDR (y el PBR/piel legacy
        // con el fragmento que lleva el ACES dentro).
        let pipeline = GraphicsPipeline::new(device.clone(), offscreen.render_pass, VERT_SPV, FRAG_SPV)?;
        let triangle_pipeline_legacy = GraphicsPipeline::new(device.clone(), final_offscreen.render_pass, VERT_SPV, FRAG_SPV)?;
        let skybox_pipeline = GraphicsPipeline::new_skybox_pipeline(device.clone(), offscreen.render_pass, SKYBOX_VERT_SPV, SKYBOX_FRAG_SPV)?;
        let skybox_pipeline_legacy = GraphicsPipeline::new_skybox_pipeline(device.clone(), final_offscreen.render_pass, SKYBOX_VERT_SPV, SKYBOX_FRAG_SPV)?;
        let particle_pipeline = GraphicsPipeline::new_particle_pipeline(device.clone(), offscreen.render_pass, PARTICLE_VERT_SPV, PARTICLE_FRAG_SPV)?;
        let particle_pipeline_legacy = GraphicsPipeline::new_particle_pipeline(device.clone(), final_offscreen.render_pass, PARTICLE_VERT_SPV, PARTICLE_FRAG_SPV)?;
        let editor_line_pipeline = GraphicsPipeline::new_editor_line_pipeline(device.clone(), offscreen.render_pass, EDITOR_LINE_VERT_SPV, EDITOR_LINE_FRAG_SPV)?;
        let editor_line_pipeline_legacy = GraphicsPipeline::new_editor_line_pipeline(device.clone(), final_offscreen.render_pass, EDITOR_LINE_VERT_SPV, EDITOR_LINE_FRAG_SPV)?;
        // Contorno de selección de la vista de Escena: mismo par de
        // shaders que el contorno toon (y su variante con piel), sin
        // escritura de profundidad, para los dos render passes.
        let selection_outline_pipeline = GraphicsPipeline::new_selection_outline_pipeline(device.clone(), offscreen.render_pass, OUTLINE_VERT_SPV, OUTLINE_FRAG_SPV)?;
        let selection_outline_pipeline_legacy = GraphicsPipeline::new_selection_outline_pipeline(device.clone(), final_offscreen.render_pass, OUTLINE_VERT_SPV, OUTLINE_FRAG_SPV)?;
        let selection_outline_skinned_pipeline = GraphicsPipeline::new_selection_outline_skinned_pipeline(device.clone(), offscreen.render_pass, OUTLINE_SKINNED_VERT_SPV, OUTLINE_FRAG_SPV)?;
        let selection_outline_skinned_pipeline_legacy = GraphicsPipeline::new_selection_outline_skinned_pipeline(device.clone(), final_offscreen.render_pass, OUTLINE_SKINNED_VERT_SPV, OUTLINE_FRAG_SPV)?;
        // Layout del set 3 (luces puntuales): lo comparten los pipelines
        // PBR y de piel, en sus dos variantes de pase.
        let point_lights_layout = create_point_lights_set_layout(&device)?;
        let lm_tex_layout = create_lm_tex_set_layout(&device)?;
        let lm_data_layout = create_lm_data_set_layout(&device)?;
        let ibl_layout = create_ibl_set_layout(&device)?;
        // R2-D: layout del set 4 (color y profundidad de escena). Se crea
        // una sola vez; el descriptor set de cada vista lo escribe
        // SceneTextures al (re)crearse. Ningún pipeline lo usa en R2.
        let scene_set4_layout = create_scene_set_layout(&device);
        let material_maps_layout = create_material_maps_set_layout(&device)?;
        let mesh_pipeline = GraphicsPipeline::new_mesh_pipeline(device.clone(), offscreen.render_pass, MESH_VERT_SPV, MESH_FRAG_SPV, MeshPipelineLayouts::default())?;
        let mesh_pipeline_legacy = GraphicsPipeline::new_mesh_pipeline(device.clone(), final_offscreen.render_pass, MESH_VERT_SPV, MESH_FRAG_SPV, MeshPipelineLayouts::default())?;
        let pbr_pipeline = GraphicsPipeline::new_mesh_pipeline(device.clone(), offscreen.render_pass, PBR_VERT_SPV, PBR_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;
        let pbr_pipeline_legacy = GraphicsPipeline::new_mesh_pipeline(device.clone(), final_offscreen.render_pass, PBR_VERT_SPV, PBR_LEGACY_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;
        // Gemelos instanciados del PBR opaco: mismos layouts que pbr_pipeline;
        // el vertex lee model/object_color/lm_params del binding 1.
        let pbr_pipeline_instanced = GraphicsPipeline::new_mesh_pipeline_instanced(device.clone(), offscreen.render_pass, PBR_INSTANCED_VERT_SPV, PBR_INSTANCED_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: None })?;
        let pbr_pipeline_instanced_legacy = GraphicsPipeline::new_mesh_pipeline_instanced(device.clone(), final_offscreen.render_pass, PBR_INSTANCED_VERT_SPV, PBR_INSTANCED_LEGACY_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: None })?;
        // Gemelos wireframe del PBR: solo si el dispositivo soporta
        // fillModeNonSolid (activado en el contexto); sin él quedan
        // None y el flag de la malla se dibuja relleno.
        let (mesh_wireframe_pipeline, mesh_wireframe_pipeline_legacy) =
            if crate::pipeline::fill_mode_non_solid() {
                (
                    Some(GraphicsPipeline::new_mesh_pipeline_wireframe(device.clone(), offscreen.render_pass, PBR_VERT_SPV, MESH_WIREFRAME_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?),
                    Some(GraphicsPipeline::new_mesh_pipeline_wireframe(device.clone(), final_offscreen.render_pass, PBR_VERT_SPV, MESH_WIREFRAME_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?),
                )
            } else {
                (None, None)
            };
        let skinned_pipeline = GraphicsPipeline::new_skinned_pipeline(device.clone(), offscreen.render_pass, PBR_SKINNED_VERT_SPV, PBR_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;
        let skinned_pipeline_legacy = GraphicsPipeline::new_skinned_pipeline(device.clone(), final_offscreen.render_pass, PBR_SKINNED_VERT_SPV, PBR_LEGACY_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;

        // Objetivos y pipelines de las vistas de portal (bloque
        // Portales): dos HDR de 1024² (las vistas desde cada
        // portal de la pareja), sus pipelines de superficie
        // (muestrean el objetivo contrario vía el set 4, con el
        // layout de textura del lightmap) y los sets que los
        // exponen.
        // OJO: cada with_format en su PROPIA sentencia — el
        // guardián temporal de allocator.lock() vive hasta el
        // fin de la sentencia; dentro de un literal de array
        // compartido, el segundo lock se autobloqueaba.
        let portal_target_a = OffscreenTarget::with_format(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1024,
            1024,
            vk::Format::R16G16B16A16_SFLOAT,
        )?;
        let portal_target_b = OffscreenTarget::with_format(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1024,
            1024,
            vk::Format::R16G16B16A16_SFLOAT,
        )?;
        let portal_targets = [portal_target_a, portal_target_b];
        let portal_pipeline = GraphicsPipeline::new_mesh_pipeline(
            device.clone(),
            offscreen.render_pass,
            PORTAL_VERT_SPV,
            PORTAL_FRAG_SPV,
            MeshPipelineLayouts { lm: Some((lm_tex_layout, lm_data_layout)), ..Default::default() },
        )?;
        let portal_pipeline_legacy = GraphicsPipeline::new_mesh_pipeline(
            device.clone(),
            final_offscreen.render_pass,
            PORTAL_VERT_SPV,
            PORTAL_FRAG_SPV,
            MeshPipelineLayouts { lm: Some((lm_tex_layout, lm_data_layout)), ..Default::default() },
        )?;
        let portal_sets = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(2)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(2);
            let pool = device.create_descriptor_pool(&pool_info, None)?;
            let layouts = [lm_tex_layout, lm_tex_layout];
            let alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            let sets = device.allocate_descriptor_sets(&alloc_info)?;
            for (i, set) in sets.iter().enumerate() {
                let image_info = [vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(portal_targets[i].color_view)
                    .sampler(portal_targets[i].sampler)];
                let write = [vk::WriteDescriptorSet::default()
                    .dst_set(*set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&image_info)];
                device.update_descriptor_sets(&write, &[]);
            }
            let mut it = sets.into_iter();
            [it.next().unwrap(), it.next().unwrap()]
        };
        // Quad de canvas (V7, P2b): pipelines premultiplicados (HDR y
        // legacy), malla unidad (XY ±0.5, normal +Z, UV 0..1) y pool
        // de los sets que muestrean las RT de los canvas (uno por RT,
        // creado con ella).
        // P3 (V7): cull BACK en ambos (una sola cara, D5) — la cara
        // +Z es la frontal (CCW en local, igual que la cara +Z del
        // cubo generado); la −Z se descarta. El quad Camera también
        // pasa a BACK: siempre está delante de su cámara (d > 0).
        let canvas_quad_pipeline = GraphicsPipeline::new_mesh_pipeline_premultiplied(
            device.clone(),
            offscreen.render_pass,
            CANVAS_QUAD_VERT_SPV,
            CANVAS_QUAD_FRAG_SPV,
            MeshPipelineLayouts { lm: Some((lm_tex_layout, lm_data_layout)), ..Default::default() },
            vk::CullModeFlags::BACK,
        )?;
        let canvas_quad_pipeline_legacy = GraphicsPipeline::new_mesh_pipeline_premultiplied(
            device.clone(),
            final_offscreen.render_pass,
            CANVAS_QUAD_VERT_SPV,
            CANVAS_QUAD_FRAG_SPV,
            MeshPipelineLayouts { lm: Some((lm_tex_layout, lm_data_layout)), ..Default::default() },
            vk::CullModeFlags::BACK,
        )?;
        let canvas_descriptor_pool = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(MAX_CANVAS_SETS as u32)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(MAX_CANVAS_SETS as u32)
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET);
            device.create_descriptor_pool(&pool_info, None)?
        };
        // Variantes transparentes del PBR (Materiales v1): mismos
        // layouts que el PBR (el fragmento declara los sets 3/4/5,
        // así que NO pueden crearse como pipelines de grafo) con
        // mezcla por alfa. Se registran en los mapas de pipelines
        // con nombre reservado tras construir el renderer.
        let pbr_transparent = GraphicsPipeline::new_mesh_pipeline_transparent(device.clone(), offscreen.render_pass, PBR_VERT_SPV, PBR_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;
        let pbr_transparent_legacy = GraphicsPipeline::new_mesh_pipeline_transparent(device.clone(), final_offscreen.render_pass, PBR_VERT_SPV, PBR_LEGACY_FRAG_SPV, MeshPipelineLayouts { shadow: Some(shadow_set_layout), point_lights: Some(point_lights_layout), lm: Some((lm_tex_layout, lm_data_layout)), ibl: Some(ibl_layout), scene: None, material_maps: Some(material_maps_layout) })?;


        // Recursos del mapa de sombras: imagen D32, UBO de frame, set
        // real (set 2 del PBR/piel) y de relleno (set 2 de grafos) y
        // los dos pipelines de profundidad — el de piel enlaza el set 1
        // de articulaciones, cuyo layout posee el pipeline con piel.
        let shadow = crate::shadow::ShadowResources::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1024,
            shadow_set_layout,
            shadow_dummy_layout,
            skinned_pipeline
                .joints_set_layout
                .ok_or_else(|| RendererError::Descriptor("pipeline con piel sin layout de articulaciones".into()))?,
            pbr_pipeline
                .descriptor_set_layout
                .ok_or_else(|| RendererError::Descriptor("pipeline PBR sin layout de textura".into()))?,
            PBR_VERT_SPV,
            PBR_SKINNED_VERT_SPV,
        )?;

        // Pipeline de profundidad con recorte alfa de la familia PBR
        // (vértice PBR + depth_clip.frag sobre el render pass de
        // sombras): la pasada del sol lo usa para los materiales con
        // alpha_clip (M2); su set 0 es el layout de textura del PBR.
        let pbr_depth_clip_pipeline = GraphicsPipeline::new_depth_pipeline_pbr_clip(
            device.clone(),
            shadow.render_pass,
            PBR_VERT_SPV,
            DEPTH_CLIP_FRAG_SPV,
            pbr_pipeline
                .descriptor_set_layout
                .ok_or_else(|| RendererError::Descriptor("pipeline PBR sin layout de textura".into()))?,
        )?;

// post-procesado.
        // Atlas de cubos de las sombras puntuales (Fase 2): se crea tras
        // los recursos del sol porque sus framebuffers usan su render
        // pass, y su vista se escribe en el binding 2 del set 2 real
        // antes del primer frame.
        let point_shadows = crate::shadow::PointShadowResources::new(
            &device,
            &mut allocator.lock().unwrap(),
            shadow.render_pass,
        )?;
        shadow.write_point_shadow_set(&device, point_shadows.sample_view, point_shadows.sampler);

        // Cadena de post-procesado: bright/blur a media resolución y la
        // pasada final contra el render pass LDR de presentación.
        let post = crate::post::PostChain::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            1280,
            720,
            final_offscreen.render_pass,
        )?;

        // Pool de sets de articulaciones: un STORAGE_BUFFER por entidad
        // con piel viva; 256 cubre de sobra los personajes/NPC del bloque.
        let joints_pool = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(256)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(256)
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET);
            device.create_descriptor_pool(&pool_info, None)?
        };

        // 5a2. Sampler de las texturas globales (R6-A2, set 1 binding 2):
        // propio, para no depender del de material. Lineal + repeat.
        let graph_global_textures_sampler = unsafe {
            let info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::REPEAT)
                .address_mode_v(vk::SamplerAddressMode::REPEAT)
                .address_mode_w(vk::SamplerAddressMode::REPEAT)
                .min_lod(0.0)
                .max_lod(vk::LOD_CLAMP_NONE);
            device.create_sampler(&info, None)?
        };

        // 5b. Canal global de los grafos: layout + pool + buffer + set del
        // UBO `GraphGlobals` (dos vec4). Se crea una sola vez y lo comparten
        // todos los pipelines de grafo; ningún otro pipeline lo declara.
        // Mismo patrón de buffer mapeado CpuToGpu que los JointBuffer.
        let (
            graph_globals_layout,
            graph_globals_pool,
            graph_globals_set,
            graph_globals_buffer,
            graph_globals_allocation,
            graph_globals_mapped,
            graph_props_dummy_buffer,
            graph_props_dummy_allocation,
            graph_props_dummy_mapped,
        ) = unsafe {
                let bindings = [
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
                    // Binding 1: propiedades de grafo (CL-2S2a). Todos los
                    // pipelines de grafo lo declaran en el mismo layout que
                    // el canal de interacción, así que el set global y
                    // cualquier set de instancia de `graph_props_pool` son
                    // intercambiables desde el punto de vista del layout.
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(1)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
                    // Binding 2 (R6-A2): texturas globales. Los bindings 0 y 1
                    // no se mueven; un shader que no lo declara sigue siendo
                    // compatible (el layout es superconjunto) y, al no usarlo
                    // estáticamente, no exige descriptores válidos.
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(2)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(glass_core::globals::GLOBAL_TEXTURE_SLOTS as u32)
                        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
                ];
                let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
                let layout = device.create_descriptor_set_layout(&layout_info, None)?;

                let pool_sizes = [
                    vk::DescriptorPoolSize::default()
                        .ty(vk::DescriptorType::UNIFORM_BUFFER)
                        .descriptor_count(2),
                    vk::DescriptorPoolSize::default()
                        .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(glass_core::globals::GLOBAL_TEXTURE_SLOTS as u32),
                ];
                let pool_info = vk::DescriptorPoolCreateInfo::default()
                    .pool_sizes(&pool_sizes)
                    .max_sets(1);
                let pool = device.create_descriptor_pool(&pool_info, None)?;

                let size = glass_core::globals::GRAPH_GLOBALS_UBO_SIZE as u64;
                let buffer_info = vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let buffer = device.create_buffer(&buffer_info, None)?;
                let mem_reqs = device.get_buffer_memory_requirements(buffer);
                let allocation = allocator
                    .lock()
                    .unwrap()
                    .allocate(&AllocationCreateDesc {
                        name: "graph_globals",
                        requirements: mem_reqs,
                        location: MemoryLocation::CpuToGpu,
                        linear: true,
                        allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                    })
                    .map_err(RendererError::Allocator)?;
                device.bind_buffer_memory(buffer, allocation.memory(), allocation.offset())?;

                // Buffer de respaldo del binding 1: 512 B (32 vec4), el
                // tope de propiedades que declara un `GraphPropsEntry`.
                let props_dummy_size = (std::mem::size_of::<[f32; 4]>() * 32) as u64;
                let props_dummy_buffer_info = vk::BufferCreateInfo::default()
                    .size(props_dummy_size)
                    .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let props_dummy_buffer = device.create_buffer(&props_dummy_buffer_info, None)?;
                let props_dummy_mem_reqs = device.get_buffer_memory_requirements(props_dummy_buffer);
                let props_dummy_allocation = allocator
                    .lock()
                    .unwrap()
                    .allocate(&AllocationCreateDesc {
                        name: "graph_props_dummy",
                        requirements: props_dummy_mem_reqs,
                        location: MemoryLocation::CpuToGpu,
                        linear: true,
                        allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                    })
                    .map_err(RendererError::Allocator)?;
                device.bind_buffer_memory(
                    props_dummy_buffer,
                    props_dummy_allocation.memory(),
                    props_dummy_allocation.offset(),
                )?;
                let props_dummy_mapped = props_dummy_allocation
                    .mapped_ptr()
                    .map(|p| p.as_ptr() as *mut u8)
                    .ok_or(RendererError::Descriptor(
                        "el buffer de propiedades de grafo no quedó mapeado".into(),
                    ))?;
                std::ptr::write_bytes(props_dummy_mapped, 0, props_dummy_size as usize);

                let layouts = [layout];
                let set_alloc_info = vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&layouts);
                let set = device
                    .allocate_descriptor_sets(&set_alloc_info)?
                    .into_iter()
                    .next()
                    .ok_or(RendererError::Descriptor("pool de globales sin sets".into()))?;
                let buffer_desc = [vk::DescriptorBufferInfo::default()
                    .buffer(buffer)
                    .offset(0)
                    .range(size)];
                let props_dummy_desc = [vk::DescriptorBufferInfo::default()
                    .buffer(props_dummy_buffer)
                    .offset(0)
                    .range(props_dummy_size)];
                let write = [
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&buffer_desc),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&props_dummy_desc),
                ];
                device.update_descriptor_sets(&write, &[]);

                let mapped = allocation
                    .mapped_ptr()
                    .map(|p| p.as_ptr() as *mut u8)
                    .ok_or(RendererError::Descriptor(
                        "el buffer de globales de grafo no quedó mapeado".into(),
                    ))?;
                // Valor inicial: el bloque completo (interacción inactiva,
                // tiempo 0, ranuras a cero), para que un grafo que use el
                // nodo antes de que nadie publique se vea normal.
                let initial = glass_core::globals::initial_graph_globals_block();
                std::ptr::copy_nonoverlapping(
                    initial.as_ptr() as *const u8,
                    mapped,
                    std::mem::size_of::<glass_core::globals::GraphGlobalsBlock>(),
                );
                (
                    layout,
                    pool,
                    set,
                    buffer,
                    Some(allocation),
                    mapped,
                    props_dummy_buffer,
                    Some(props_dummy_allocation),
                    props_dummy_mapped,
                )
            };

        // Pool de sets de propiedades por instancia (CL-2S2a): comparte
        // layout con el canal global pero cada instancia que lo pida
        // obtiene su propio set y su propio buffer de binding 1.
        let graph_props_pool = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(128)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(64);
            device.create_descriptor_pool(&pool_info, None)?
        };
        let graph_props_sets: Vec<GraphPropsEntry> = Vec::new();

        // 5c. Luces puntuales: pool + buffer + set del UBO (set 3).
        // Mismo patrón que 5b; el contenido inicial es todo ceros
        // (count = 0: ninguna luz, resultado idéntico al de antes).
        let (point_lights_pool, point_lights_set, point_lights_buffer,
             point_lights_allocation, point_lights_mapped, point_lights_stride) = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .descriptor_count(1)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(1);
            let pool = device.create_descriptor_pool(&pool_info, None)?;

            fn alinear_arriba(v: u64, a: u64) -> u64 {
                if a == 0 { v } else { v.div_ceil(a) * a }
            }
            let point_lights_stride = alinear_arriba(
                POINT_LIGHTS_UBO_SIZE,
                context.physical_device_properties.limits.min_uniform_buffer_offset_alignment,
            );
            let size = point_lights_stride * POINT_LIGHT_SLOTS;
            let buffer_info = vk::BufferCreateInfo::default()
                .size(size)
                .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = device.create_buffer(&buffer_info, None)?;
            let mem_reqs = device.get_buffer_memory_requirements(buffer);
            let allocation = allocator
                .lock()
                .unwrap()
                .allocate(&AllocationCreateDesc {
                    name: "point_lights",
                    requirements: mem_reqs,
                    location: MemoryLocation::CpuToGpu,
                    linear: true,
                    allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                })
                .map_err(RendererError::Allocator)?;
            device.bind_buffer_memory(buffer, allocation.memory(), allocation.offset())?;

            let layouts = [point_lights_layout];
            let set_alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            let set = device
                .allocate_descriptor_sets(&set_alloc_info)?
                .into_iter()
                .next()
                .ok_or(RendererError::Descriptor("pool de luces puntuales sin sets".into()))?;

            let buffer_desc = [vk::DescriptorBufferInfo::default()
                .buffer(buffer)
                .offset(0)
                .range(POINT_LIGHTS_UBO_SIZE)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .buffer_info(&buffer_desc)];
            device.update_descriptor_sets(&write, &[]);

            let mapped = allocation
                .mapped_ptr()
                .map(|p| p.as_ptr() as *mut u8)
                .ok_or(RendererError::Descriptor(
                    "el buffer de luces puntuales no quedó mapeado".into(),
                ))?;
            std::ptr::write_bytes(mapped, 0, size as usize);

            (pool, set, buffer, Some(allocation), mapped, point_lights_stride)
        };

        // 6. Command Pool y Buffers
        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(context.queue_families.graphics_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = unsafe { device.create_command_pool(&pool_info, None)? };

        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info)?[0] };

        // Malla unidad del quad de canvas (V7, P2b): va aquí, tras
        // crear el command pool, porque la subida usa un command
        // buffer temporal del pool. La malla es propiedad del
        // renderer y la dibujan todos los quads de canvas.
        let canvas_quad_mesh = {
            use crate::mesh::Vertex;
            let (posiciones, uvs, indices) = geometria_quad_canvas();
            let vertices = [
                Vertex { position: posiciones[0], normal: [0.0, 0.0, 1.0], uv: uvs[0] , ..Default::default() },
                Vertex { position: posiciones[1], normal: [0.0, 0.0, 1.0], uv: uvs[1] , ..Default::default() },
                Vertex { position: posiciones[2], normal: [0.0, 0.0, 1.0], uv: uvs[2] , ..Default::default() },
                Vertex { position: posiciones[3], normal: [0.0, 0.0, 1.0], uv: uvs[3] , ..Default::default() },
            ];
            crate::mesh::MeshLoader::upload_to_gpu(
                &device,
                &mut allocator.lock().unwrap(),
                &vertices,
                &indices,
                context.graphics_queue,
                command_pool,
            )
            .map_err(RendererError::Descriptor)?
        };

        // 6c. Lightmap (sets 4 y 5): pool, UBO de grupos a ceros,
        // muestreador propio y textura 1×1 negra por defecto con su
        // set. Sin bake publicado, los dibujos PBR enlazan esto y el
        // shader no muestrea nada (lm_params = -1): coste cero.
        let (lm_pool, lm_data_set, lm_data_buffer, lm_data_allocation,
             lm_data_mapped, lm_sampler, lm_default_tex_set,
             lm_runtime_tex_set, lm_default_texture) = unsafe {
            let pool_sizes = [
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(2),
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1),
            ];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(3);
            let pool = device.create_descriptor_pool(&pool_info, None)?;

            let size = std::mem::size_of::<LmDataUbo>() as u64;
            let buffer_info = vk::BufferCreateInfo::default()
                .size(size)
                .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = device.create_buffer(&buffer_info, None)?;
            let mem_reqs = device.get_buffer_memory_requirements(buffer);
            let allocation = allocator
                .lock()
                .unwrap()
                .allocate(&AllocationCreateDesc {
                    name: "lightmap_groups",
                    requirements: mem_reqs,
                    location: MemoryLocation::CpuToGpu,
                    linear: true,
                    allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                })
                .map_err(RendererError::Allocator)?;
            device.bind_buffer_memory(buffer, allocation.memory(), allocation.offset())?;

            let layouts = [lm_data_layout];
            let set_alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            let data_set = device
                .allocate_descriptor_sets(&set_alloc_info)?
                .into_iter()
                .next()
                .ok_or(RendererError::Descriptor(
                    "pool del lightmap sin set de datos".into(),
                ))?;
            let buffer_desc = [vk::DescriptorBufferInfo::default()
                .buffer(buffer)
                .offset(0)
                .range(size)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(data_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&buffer_desc)];
            device.update_descriptor_sets(&write, &[]);

            let mapped = allocation
                .mapped_ptr()
                .map(|p| p.as_ptr() as *mut u8)
                .ok_or(RendererError::Descriptor(
                    "el UBO del lightmap no quedó mapeado".into(),
                ))?;
            std::ptr::write_bytes(mapped, 0, size as usize);

            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR);
            let sampler = device.create_sampler(&sampler_info, None)?;

            let default_tex = crate::mesh::MeshLoader::upload_texture_array_to_gpu(
                &device,
                &mut allocator.lock().unwrap(),
                &[crate::mesh::GltfImageData {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 0, 255],
                }],
                context.graphics_queue,
                command_pool,
            )
            .map_err(RendererError::Descriptor)?;

            let tex_layouts = [lm_tex_layout, lm_tex_layout];
            let tex_alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&tex_layouts);
            let mut tex_sets = device
                .allocate_descriptor_sets(&tex_alloc_info)?
                .into_iter();
            let default_set = tex_sets.next().ok_or(RendererError::Descriptor(
                "pool del lightmap sin set de textura".into(),
            ))?;
            let runtime_set = tex_sets.next().ok_or(RendererError::Descriptor(
                "pool del lightmap sin set runtime".into(),
            ))?;
            let image_info = [vk::DescriptorImageInfo::default()
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .image_view(default_tex.image_view)
                .sampler(sampler)];
            let write = [
                vk::WriteDescriptorSet::default()
                    .dst_set(default_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&image_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(runtime_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&image_info),
            ];
            device.update_descriptor_sets(&write, &[]);

            (
                pool,
                data_set,
                buffer,
                Some(allocation),
                mapped,
                sampler,
                default_set,
                runtime_set,
                Some(default_tex),
            )
        };

        // 6d-bis. Set 7 neutro del renderer (mapas de superficie):
        // normal plana UNORM y blanca 1×1 propias, con su pool y su
        // sampler. Lo enlaza el bucle de dibujo cuando un lote de la
        // familia PBR llega sin set de mapas (dibujos internos como
        // render_offscreen_scene, que no pasan por la caché).
        let (material_maps_neutral_pool, material_maps_neutral_set, material_maps_neutral_sampler, material_maps_neutral_textures) = unsafe {
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(4)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(1);
            let pool = device.create_descriptor_pool(&pool_info, None)?;
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR);
            let sampler = device.create_sampler(&sampler_info, None)?;
            let plana = crate::mesh::MeshLoader::upload_texture_to_gpu_con_formato(
                &device,
                &mut allocator.lock().unwrap(),
                &crate::mesh::GltfImageData { width: 1, height: 1, rgba: vec![128, 128, 255, 255] },
                context.graphics_queue,
                command_pool,
                vk::Format::R8G8B8A8_UNORM,
            )
            .map_err(RendererError::Descriptor)?;
            let blanca = crate::mesh::MeshLoader::upload_texture_to_gpu(
                &device,
                &mut allocator.lock().unwrap(),
                &crate::mesh::ImagenModelo::Rgba(crate::mesh::GltfImageData { width: 1, height: 1, rgba: vec![255, 255, 255, 255] }),
                context.graphics_queue,
                command_pool,
            )
            .map_err(RendererError::Descriptor)?;
            let layouts_ne = [material_maps_layout];
            let set_alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts_ne);
            let set = device
                .allocate_descriptor_sets(&set_alloc_info)?
                .into_iter()
                .next()
                .ok_or(RendererError::Descriptor("pool de mapas sin set neutro".into()))?;
            let vistas = [plana.image_view, blanca.image_view, blanca.image_view, blanca.image_view];
            let image_infos: Vec<vk::DescriptorImageInfo> = vistas
                .iter()
                .map(|v| {
                    vk::DescriptorImageInfo::default()
                        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .image_view(*v)
                        .sampler(sampler)
                })
                .collect();
            let writes: Vec<vk::WriteDescriptorSet> = (0..4)
                .map(|b| {
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(b)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(std::slice::from_ref(&image_infos[b as usize]))
                })
                .collect();
            device.update_descriptor_sets(&writes, &[]);
            (pool, set, sampler, (plana, blanca))
        };

        // 6e. IBL (set 6): pool propio, UBO de parámetros a ceros,
        // muestreador lineal con mips y cubemap 1×1 negro por defecto.
        let (ibl_pool, ibl_set, ibl_params_buffer, ibl_params_allocation,
             ibl_params_mapped, ibl_sampler, ibl_cube_texture) = unsafe {
            let pool_sizes = [
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1),
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(1),
            ];
            let ibl_pool = device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(1)
                        .pool_sizes(&pool_sizes),
                    None,
                )
                .map_err(|e| RendererError::Descriptor(format!("{e:?}")))?;

            let ibl_params_buffer = device
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(16)
                        .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )
                .map_err(|e| RendererError::Descriptor(format!("{e:?}")))?;

            let ibl_params_requirements =
                device.get_buffer_memory_requirements(ibl_params_buffer);
            let ibl_params_allocation = allocator
                .lock()
                .unwrap()
                .allocate(&AllocationCreateDesc {
                    name: "ibl_params",
                    requirements: ibl_params_requirements,
                    location: MemoryLocation::CpuToGpu,
                    linear: true,
                    allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                })
                .map_err(RendererError::Allocator)?;
            device.bind_buffer_memory(
                ibl_params_buffer,
                ibl_params_allocation.memory(),
                ibl_params_allocation.offset(),
            )?;
            let ibl_params_mapped = ibl_params_allocation
                .mapped_ptr()
                .map(|p| p.as_ptr() as *mut u8)
                .ok_or(RendererError::Descriptor(
                    "el buffer de parámetros IBL no quedó mapeado".into(),
                ))?;
            std::ptr::write_bytes(ibl_params_mapped, 0, 16);

            let ibl_sampler = device
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .anisotropy_enable(false)
                        .max_lod(8.0),
                    None,
                )
                .map_err(|e| RendererError::Descriptor(format!("{e:?}")))?;

            let ibl_cube = create_ibl_cube(
                &device,
                &mut allocator.lock().unwrap(),
                context.graphics_queue,
                command_pool,
                1,
                1,
                &[0u8; 48],
            )
            .map_err(RendererError::Descriptor)?;

            let ibl_set = device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(ibl_pool)
                        .set_layouts(&[ibl_layout]),
                )
                .map_err(|e| RendererError::Descriptor(format!("{e:?}")))?
                .into_iter()
                .next()
                .ok_or(RendererError::Descriptor("pool IBL sin sets".into()))?;

            let image_info = [vk::DescriptorImageInfo::default()
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .image_view(ibl_cube.image_view)
                .sampler(ibl_sampler)];
            let buffer_info = [vk::DescriptorBufferInfo::default()
                .buffer(ibl_params_buffer)
                .offset(0)
                .range(16)];
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(ibl_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&image_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(ibl_set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&buffer_info),
            ];
            device.update_descriptor_sets(&writes, &[]);

            (
                ibl_pool,
                ibl_set,
                ibl_params_buffer,
                Some(ibl_params_allocation),
                ibl_params_mapped,
                ibl_sampler,
                Some(ibl_cube),
            )
        };

        // 6b. Pase 2D del Canvas (UI de juego sin egui): necesita la cola
        // y el pool para la subida única del atlas de fuente.
        let ui = UiRenderer::new(
            device.clone(),
            &mut allocator.lock().unwrap(),
            context.graphics_queue,
            command_pool,
        )?;

        // 6d. Query pool de timestamps para la telemetría del pase principal.
        // Si la familia gráfica no admite timestamps (valid_bits = 0) o el
        // periodo es 0, se deja el handle nulo y la medición se desactiva.
        let queue_family_props = unsafe {
            context
                .instance
                .get_physical_device_queue_family_properties(context.physical_device)
        };
        let timestamp_valid_bits = queue_family_props
            .get(context.queue_families.graphics_family as usize)
            .map(|props| props.timestamp_valid_bits)
            .unwrap_or(0);
        let timestamp_period = context.physical_device_properties.limits.timestamp_period;
        let timestamp_pool = if timestamp_valid_bits > 0 && timestamp_period > 0.0 {
            let pool_info = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::TIMESTAMP)
                .query_count(2);
            unsafe { device.create_query_pool(&pool_info, None)? }
        } else {
            log::warn!(
                "Timestamps GPU no admitidos (valid_bits={}, period={}); telemetría GPU desactivada",
                timestamp_valid_bits,
                timestamp_period
            );
            vk::QueryPool::null()
        };

        // 7. Sincronización
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let fence = unsafe { device.create_fence(&fence_info, None)? };

        let semaphore_info = vk::SemaphoreCreateInfo::default();
        let image_available_semaphore = unsafe { device.create_semaphore(&semaphore_info, None)? };
        let render_finished_semaphores = (0..swapchain.images.len())
            .map(|_| unsafe { device.create_semaphore(&semaphore_info, None) })
            .collect::<Result<Vec<_>, _>>()?;

        log::info!("GlassRenderer inicializado con éxito con soporte de Swapchain, PBR y Viewports Offscreen independientes (Scene & Game).");

        // Layouts que el recurso de sombras de la vista de Escena
        // necesitará si se crea (es perezoso): se capturan aquí porque
        // los pipelines se mueven al literal de abajo.
        let shadow_joints_layout = skinned_pipeline
            .joints_set_layout
            .ok_or_else(|| RendererError::Descriptor("pipeline con piel sin layout de articulaciones".into()))?;
        let shadow_filler_layout = pbr_pipeline
            .descriptor_set_layout
            .ok_or_else(|| RendererError::Descriptor("pipeline PBR sin layout de textura".into()))?;

        Ok(Self {
            device,
            allocator,
            swapchain,
            swapchain_render_pass,
            swapchain_framebuffers,
            offscreen,
            game_offscreen,
            scene_set4_layout,
            scene_textures: None,
            game_textures: None,
            graph_transparent_names: std::collections::HashSet::new(),
            final_offscreen,
            final_game_offscreen,
            graph_preview_offscreen,
            portal_targets,
            portal_sets,
            portal_pipeline,
            portal_pipeline_legacy,
            canvas_quad_pipeline,
            canvas_quad_pipeline_legacy,
            skybox_pipeline,
            skybox_pipeline_legacy,
            canvas_quad_mesh,
            canvas_descriptor_pool,
            canvas_sets_en_uso: 0,
            pipeline,
            mesh_pipeline,
            pbr_pipeline,
            pbr_pipeline_instanced,
            skinned_pipeline,
            triangle_pipeline_legacy,
            particle_pipeline,
            particle_pipeline_legacy,
            particle_scene: ParticleBuffers::default(),
            particle_game: ParticleBuffers::default(),
            instance_scene: InstanceBuffers::default(),
            instance_game: InstanceBuffers::default(),
            editor_line_pipeline,
            editor_line_pipeline_legacy,
            selection_outline_pipeline,
            selection_outline_pipeline_legacy,
            selection_outline_skinned_pipeline,
            selection_outline_skinned_pipeline_legacy,
            editor_line_buffers: EditorLineBuffers::default(),
            editor_grid_vp: [0.0; 16],
            particle_draws: std::cell::Cell::new(0),
            mesh_pipeline_legacy,
            pbr_pipeline_legacy,
            pbr_pipeline_instanced_legacy,
            mesh_wireframe_pipeline,
            mesh_wireframe_pipeline_legacy,
            skinned_pipeline_legacy,
            shadow,
            point_shadows,
            point_shadow_lights: Vec::new(),
            post,
            post_enabled,
            present_game: false,
            post_settings,
            game_clear: None,
            game_skybox: None,
            shadows_enabled,
//        shadow_params: [...]` del constructor. ------------------------------

            shadow_cascades: [ShadowCascadeFrame {
                vp: IDENTITY_MAT4,
                radio: 0.0,
                fin: 0.0,
                bias_normal: crate::shadow::bias_normal_mundo(),
            }; 4],
            shadow_distancia: 0.0,
            shadow_activa: false,
            shadow_cam_dir: [0.0, 0.0, -1.0],
            shadow_scene: None,
            shadow_cascades_scene: [ShadowCascadeFrame {
                vp: IDENTITY_MAT4,
                radio: 0.0,
                fin: 0.0,
                bias_normal: crate::shadow::bias_normal_mundo(),
            }; 4],
            shadow_distancia_scene: 0.0,
            shadow_activa_scene: false,
            shadow_cam_dir_scene: [0.0, 0.0, -1.0],
            sombras_escena_activas: false,
            shadow_joints_layout,
            shadow_filler_layout,
            fog_color_dist: [0.0; 4],
            fog_far_mode: [0.0; 4],
            ambient_sky: [
                glass_core::scene::LEGACY_AMBIENT_SKY[0],
                glass_core::scene::LEGACY_AMBIENT_SKY[1],
                glass_core::scene::LEGACY_AMBIENT_SKY[2],
                0.0,
            ],
            ambient_equator: [
                glass_core::scene::LEGACY_AMBIENT_EQUATOR[0],
                glass_core::scene::LEGACY_AMBIENT_EQUATOR[1],
                glass_core::scene::LEGACY_AMBIENT_EQUATOR[2],
                0.0,
            ],
            ambient_ground: [
                glass_core::scene::LEGACY_AMBIENT_GROUND[0],
                glass_core::scene::LEGACY_AMBIENT_GROUND[1],
                glass_core::scene::LEGACY_AMBIENT_GROUND[2],
                0.0,
            ],
            joints_pool,
            custom_pipelines: std::collections::HashMap::from([(
                "material_transparent".to_string(),
                pbr_transparent,
            )]),
            custom_pipelines_legacy: std::collections::HashMap::from([(
                "material_transparent".to_string(),
                pbr_transparent_legacy,
            )]),
            custom_skinned_pipelines: std::collections::HashMap::new(),
            custom_skinned_pipelines_legacy: std::collections::HashMap::new(),
            graph_globals_layout,
            graph_globals_pool,
            graph_globals_set,
            graph_global_textures_sampler,
            graph_global_textures_views: [vk::ImageView::null(); glass_core::globals::GLOBAL_TEXTURE_SLOTS],
            graph_depth_pipelines: std::collections::HashMap::new(),
            graph_shadow_sintetizado: std::collections::HashSet::new(),
            graph_depth_clip_pipelines: std::collections::HashMap::new(),
            material_maps_layout,
            pbr_depth_clip_pipeline,
            material_maps_neutral_set,
            material_maps_neutral_pool,
            material_maps_neutral_sampler,
            material_maps_neutral_textures: Some(material_maps_neutral_textures),
            graph_outline_pipelines: std::collections::HashMap::new(),
            graph_outline_pipelines_legacy: std::collections::HashMap::new(),
            frame_pipeline_binds: std::cell::Cell::new(0),
            frame_descriptor_binds: std::cell::Cell::new(0),
            frame_draw_calls: std::cell::Cell::new(0),
            graph_globals_buffer,
            graph_globals_allocation,
            graph_globals_mapped,
            graph_props_dummy_buffer,
            graph_props_dummy_allocation,
            graph_props_dummy_mapped,
            graph_props_pool,
            graph_props_sets,
            graph_globals: glass_core::globals::initial_graph_globals_block(),
            point_lights_layout,
            point_lights_pool,
            point_lights_set,
            point_lights_buffer,
            point_lights_allocation,
            point_lights_mapped,
            point_lights: PointLightsUbo::default(),
            point_lights_stride,
            object_lights_pending: Vec::new(),
            slot_hash: vec![u64::MAX; POINT_LIGHT_SLOTS as usize],
            slot_ubo: vec![None; POINT_LIGHT_SLOTS as usize],
            slot_canon: (0..POINT_LIGHT_SLOTS as u32).collect(),
            slot_canon_dirty: false,
            lm_tex_layout,
            lm_data_layout,
            lm_pool,
            lm_tex_set: lm_default_tex_set,
            lm_default_tex_set,
            lm_runtime_tex_set,
            lm_data_set,
            lm_data_buffer,
            lm_data_allocation,
            lm_data_mapped,
            lm_sampler,
            lm_default_texture,
            lm_atlas_texture: None,
            lm_index: std::collections::HashMap::new(),
            lm_atlas_size: 1.0,
            ibl_set_layout: ibl_layout,
            ibl_pool,
            ibl_set,
            ibl_params_buffer,
            ibl_params_allocation,
            ibl_params_mapped,
            ibl_sampler,
            ibl_cube_texture,
            ui,
            ui_images: None,
            ui_named_fonts: std::collections::HashMap::new(),
            command_pool,
            command_buffer,
            fence,
            image_available_semaphore,
            render_finished_semaphores,
            fallback_set: vk::DescriptorSet::null(),
            timestamp_pool,
            timestamp_period,
            gpu_render_us: None,
            timestamp_pending: false,
            captura_staging_buffer: vk::Buffer::null(),
            captura_staging_allocation: None,
            captura_staging_capacidad: 0,
            captura_command_buffer: vk::CommandBuffer::null(),
            captura_atom_size: context
                .physical_device_properties
                .limits
                .non_coherent_atom_size
                .max(1),
        })
    }

    /// Duración del último pase principal (`render_views`) medida con
    /// timestamps GPU, en microsegundos. `None` si el dispositivo no admite
    /// timestamps o si aún no se ha leído ninguna medición.
    pub fn last_gpu_render_us(&self) -> Option<u64> {
        self.gpu_render_us
    }

    pub fn render_finished_for(&self, image_index: u32) -> vk::Semaphore {
        self.render_finished_semaphores[image_index as usize]
    }

    /// Crea el buffer de matrices de articulación de UNA entidad con piel
    /// (capacidad = nº de articulaciones de su piel), con su set del pool
    /// de articulaciones. La app guarda uno por entidad y lo reescribe
    /// cada frame con la pose evaluada.
    pub fn create_joint_buffer(
        &self,
        joint_count: usize,
    ) -> Result<crate::skin::JointBuffer, RendererError> {
        let layout = self
            .skinned_pipeline
            .joints_set_layout
            .ok_or_else(|| RendererError::Descriptor("pipeline con piel sin layout de set 1".into()))?;
        crate::skin::JointBuffer::new(
            &self.device,
            &mut self.allocator.lock().unwrap(),
            self.joints_pool,
            layout,
            joint_count,
        )
        .map_err(RendererError::Descriptor)
    }

    /// Dibuja los lotes con piel de una pasada. Se llama DESPUÉS de los
    /// lotes normales: enlaza el pipeline con piel una vez y, por lote,
    /// los sets 0 (textura) y 1 (articulaciones) en una sola llamada —
    /// dejar el set 0 de un dibujo anterior enlazado sería justo el fallo
    /// que el diseño quiere imposibilitar al ser explícito.
    unsafe fn draw_skinned(&self, cmd: vk::CommandBuffer, items: &[SkinnedDrawItem<'_>], legacy: bool, es_escena: bool) {
        let mut bound: *const GraphicsPipeline = std::ptr::null();
        for (mesh, push_consts, tex_set, joints_set, range, light_slot, maps_set, nombre, _cola) in items {
            if std::env::var_os("GLASS_QUEUE_LOG").is_some() && !es_escena {
                static CUENTA_P: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let np = CUENTA_P.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if np < 120 {
                    log::info!("SKIN_LOG n={} cola={} shader={:?} rango={:?} color={:?} mesh_v={}", np, _cola, nombre, range, push_consts.object_color, mesh.vertex_count);
                }
            }
            let pipe = match nombre {
                Some(n) => {
                    let mapa = if legacy { &self.custom_skinned_pipelines_legacy } else { &self.custom_skinned_pipelines };
                    mapa.get(n).unwrap_or(if legacy { &self.skinned_pipeline_legacy } else { &self.skinned_pipeline })
                }
                None => if legacy { &self.skinned_pipeline_legacy } else { &self.skinned_pipeline },
            };
            if !std::ptr::eq(bound, pipe) {
                self.device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe.pipeline);
                bound = pipe;
                self.frame_pipeline_binds.set(self.frame_pipeline_binds.get() + 1);
            }
            let sets = [*tex_set, *joints_set];
            self.device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, pipe.layout, 0, &sets, &[]);
            self.device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, pipe.layout, 2, &[self.set_sombra(es_escena)], &[]);
            self.bind_point_lights_set(cmd, pipe, *light_slot);
            self.bind_lightmap_sets(cmd, pipe);
            self.bind_ibl_set(cmd, pipe);
            self.bind_material_maps_set(cmd, pipe, *maps_set);
            self.device.cmd_push_constants(cmd, pipe.layout, vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT, 0, bytemuck::bytes_of(push_consts));
            self.device.cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
            self.device.cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
            self.device.cmd_draw_indexed(cmd, range.1, 1, range.0, 0, 0);
            self.frame_draw_calls.set(self.frame_draw_calls.get() + 1);
        }
    }

    /// Contorno de selección de las mallas con piel: como `draw_skinned`
    /// pero con la pipeline de selección con piel y enlazando SOLO los
    /// sets 0 (textura) y 1 (articulaciones). Sin sombras, luces,
    /// lightmap ni IBL: outline_skinned.vert solo declara el set 1.
    unsafe fn draw_skinned_outline(&self, cmd: vk::CommandBuffer, items: &[SkinnedDrawItem<'_>], legacy: bool) {
        let pipe = if legacy {
            &self.selection_outline_skinned_pipeline_legacy
        } else {
            &self.selection_outline_skinned_pipeline
        };
        self.device.cmd_bind_pipeline(
            cmd,
            vk::PipelineBindPoint::GRAPHICS,
            pipe.pipeline,
        );
        for (mesh, push_consts, tex_set, joints_set, range, _light_slot, _maps_set, _nombre, _cola) in items {
            let sets = [*tex_set, *joints_set];
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                0,
                &sets,
                &[],
            );
            let push_bytes = bytemuck::bytes_of(push_consts);
            self.device.cmd_push_constants(
                cmd,
                pipe.layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                push_bytes,
            );
            self.device
                .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
            self.device
                .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
            self.device
                .cmd_draw_indexed(cmd, range.1, 1, range.0, 0, 0);
        }
    }

    /// Registra un pipeline de fragmento personalizado (material de grafo)
    /// bajo `name`. Mismo vertex shader y mismo layout que el PBR.
    pub fn register_fragment_pipeline(&mut self, name: &str, frag_spv: &[u8]) -> Result<(), RendererError> {
        self.register_graph_pipeline(name, GraphPipelineSpv { vert: None, frag: frag_spv, shadow_frag: None, outline_vert: None }, GraphPipelineState::legacy(false), None, false)
    }

    /// Fija el canal global que leerán los grafos desde el frame
    /// siguiente: el bloque UBO completo (interacción + tiempo +
    /// globales de usuario). El valor se vuelca al UBO global al
    /// principio de `render_views`, tras la espera del fence; llamarlo
    /// entre frames es siempre seguro. Para desactivar el efecto de
    /// interacción, publicar
    /// `glass_core::shader_graph::INTERACTION_GLOBALS_INACTIVE` en los
    /// dos primeros vec4 del bloque.
    pub fn set_graph_globals(&mut self, globals: glass_core::globals::GraphGlobalsBlock) {
        self.graph_globals = globals;
    }

    /// R6-A2: amarra las texturas globales (set 1, binding 2). `views[i]` es
    /// la vista ya resuelta de la ranura i (por defecto si no hay
    /// publicación). Solo escribe si algo cambió; el set no se recrea.
    pub fn set_graph_global_textures(
        &mut self,
        views: &[vk::ImageView; glass_core::globals::GLOBAL_TEXTURE_SLOTS],
    ) {
        if self.graph_global_textures_views == *views || views.iter().any(|v| *v == vk::ImageView::null()) {
            return;
        }
        // El set es único y lo usan todos los frames en vuelo: sin
        // UPDATE_AFTER_BIND no se puede reescribir mientras la GPU lo lee.
        // Cambia rara vez (publicar/limpiar/cargar modelo): esperar es aceptable.
        unsafe {
            if let Err(e) = crate::context::esperar_device_idle(&self.device, "texturas globales") {
                log::warn!("texturas globales: device_wait_idle falló ({e:?}); se reintenta el próximo frame");
                return;
            }
            let infos: Vec<vk::DescriptorImageInfo> = views
                .iter()
                .map(|v| {
                    vk::DescriptorImageInfo::default()
                        .sampler(self.graph_global_textures_sampler)
                        .image_view(*v)
                        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                })
                .collect();
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(self.graph_globals_set)
                .dst_binding(2)
                .dst_array_element(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&infos)];
            self.device.update_descriptor_sets(&write, &[]);
        }
        self.graph_global_textures_views = *views;
    }

    /// El canal global vigente en el lado CPU.
    pub fn graph_globals(&self) -> glass_core::globals::GraphGlobalsBlock {
        self.graph_globals
    }

    /// Fija la VP de la luz y los parámetros de sombra del frame
    /// siguiente (`params.w = 1` activa el efecto; ver `shadow::
    /// ShadowUbo`). El valor se vuelca al UBO del set 2 al principio de
    /// `render_views`, tras la espera del fence, y el pase de
    /// profundidad se graba con los proyectores que acompañen a esa
    /// llamada. Sin luz en la escena, la app publica `params.w = 0`.
    /// Contadores de enlaces acumulados por el último `render_views`
    /// (Fase 2S, S6): (pipelines enlazados, descriptor sets enlazados)
    /// en los bucles de mallas de los pases de vista.
    pub fn frame_bind_counts(&self) -> (u32, u32) {
        (self.frame_pipeline_binds.get(), self.frame_descriptor_binds.get())
    }

    /// Draws reales del bucle de mallas del último frame (ver el campo).
    pub fn frame_draw_calls(&self) -> u32 {
        self.frame_draw_calls.get()
    }

    /// Publica las 4 cascadas del frame (calculadas por la app con
    /// `glass_core::math::cascade_vps`) y los datos globales del cono.
    /// Solo toca estado de CPU: el UBO se vuelca en `render_views`.
    pub fn set_shadow_cascades(
        &mut self,
        cascades: [ShadowCascadeFrame; 4],
        distancia: f32,
        activa: bool,
        cam_dir: [f32; 3],
    ) {
        self.shadow_cascades = cascades;
        self.shadow_distancia = distancia;
        self.shadow_activa = activa;
        self.shadow_cam_dir = cam_dir;
    }

    /// Publica el ajuste de cascadas de la vista de Escena del editor
    /// (calculado contra la cámara del editor, no contra la de juego).
    /// El recurso (atlas + UBO + set propios) se crea la primera vez
    /// que se publica: es perezoso porque solo el editor llama aquí;
    /// el player nunca paga el segundo atlas. Si la creación falla,
    /// se anota y la vista de Escena sigue con el ajuste de juego
    /// (el comportamiento anterior a este arreglo).
    pub fn set_shadow_cascades_scene(
        &mut self,
        cascades: [ShadowCascadeFrame; 4],
        distancia: f32,
        activa: bool,
        cam_dir: [f32; 3],
    ) {
        self.shadow_cascades_scene = cascades;
        self.shadow_distancia_scene = distancia;
        self.shadow_activa_scene = activa;
        self.shadow_cam_dir_scene = cam_dir;
        if self.shadow_scene.is_none() {
            let creado = {
                let mut allocator = self.allocator.lock().unwrap();
                crate::shadow::ShadowResources::new(
                    self.device.clone(),
                    &mut allocator,
                    self.shadow.size,
                    self.shadow.set_layout,
                    self.shadow.dummy_layout,
                    self.shadow_joints_layout,
                    self.shadow_filler_layout,
                    PBR_VERT_SPV,
                    PBR_SKINNED_VERT_SPV,
                )
            };
            match creado {
                Ok(res) => {
                    // El set nace con los bindings 0 (UBO) y 1 (atlas)
                    // escritos; el 2 (atlas de cubos de las puntuales)
                    // lo escribe el renderer tras crear el recurso,
                    // como hace con el de juego en el init: sin esta
                    // escritura el set queda incompleto y el shader
                    // no debe ejecutarse con él (en llvmpipe la vista
                    // salía iluminada pero sin ninguna sombra).
                    res.write_point_shadow_set(
                        &self.device,
                        self.point_shadows.sample_view,
                        self.point_shadows.sampler,
                    );
                    self.shadow_scene = Some(res);
                }
                Err(e) => eprintln!(
                    "[sombra] no se pudo crear el recurso de la vista de escena: {e:?}"
                ),
            }
        }
    }

    /// Recrea el array de sombras del sol con el nuevo TAMAÑO DE CAPA (el
    /// `map_size` resuelto de la escena activa). Espera al device en
    /// reposo y delega en `ShadowResources::resize`, que rehace imagen,
    /// vistas, framebuffers y el binding 1 del set. Si el tamaño ya
    /// coincide, no hace nada.
    pub fn set_shadow_map_size(&mut self, size: u32) -> Result<(), crate::offscreen::OffscreenError> {
        if self.shadow.size == size {
            return Ok(());
        }
        unsafe {
            crate::context::esperar_device_idle(&self.device, "resize de sombras")
                .map_err(crate::offscreen::OffscreenError::Driver)?;
        }
        let mut allocator = self.allocator.lock().unwrap();
        self.shadow.resize(&self.device, &mut allocator, size)?;
        // El recurso de la vista de Escena, si existe, sigue al mismo
        // tamaño de capa: los dos atlas siempre miden lo mismo.
        if let Some(res) = &mut self.shadow_scene {
            res.resize(&self.device, &mut allocator, size)?;
        }
        Ok(())
    }

    /// Enlaza el set 2 (sombras) del frame al pipeline dado. Desde R2
    /// todos los pipelines que declaran set 2 — PBR, piel y grafos —
    /// comparten el MISMO layout real (`self.shadow.set_layout`) y enlazan
    /// el mismo descriptor set único del frame, así que ya no se discrimina
    /// por `globals_set_layout`: un grafo Lit puede muestrear sombras. El
    /// set de relleno queda sin uso (se conserva en `ShadowResources` por
    /// compatibilidad de construcción, pero no se enlaza). El pipeline de
    /// mallas (Lambert) sigue sin declarar set 2 y no entra aquí. Desde
    /// el arreglo de la sombra de Víctor hay DOS sets con el mismo
    /// layout (el de juego y el de la vista de Escena, cada uno con su
    /// ajuste de cascadas): `es_escena` elige cuál se enlaza.
    /// Set 2 que le toca a una vista: el de SU ajuste de cascadas.
    /// La vista de Escena usa el suyo si el editor lo publicó; si no
    /// existe (el player nunca lo publica), cae al de juego, que es
    /// el comportamiento de siempre.
    fn set_sombra(&self, es_escena: bool) -> vk::DescriptorSet {
        if es_escena {
            if let Some(res) = &self.shadow_scene {
                return res.set;
            }
        }
        self.shadow.set
    }

    unsafe fn bind_shadow_set(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline, es_escena: bool) {
        if pipe.shadow_set_layout.is_some() {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                2,
                &[self.set_sombra(es_escena)],
                &[],
            );
        }
    }

    /// Publica el UBO de luces puntuales del frame siguiente: la app lo
    /// recolecta de la escena (las 8 Point más cercanas a la cámara) y
    /// `render_views` lo vuelca al buffer tras la espera del fence.
    pub fn set_point_lights(&mut self, lights: PointLightsUbo) {
        self.point_lights = lights;
    }

    /// Publica el UBO de luces de UN objeto (su ranura se vuelca en
    /// `upload_frame_ubos`). La ranura 0 es el global: no usarla aquí.
    pub fn set_object_lights(&mut self, slot: u32, lights: PointLightsUbo) {
        if slot == 0 || slot as u64 >= POINT_LIGHT_SLOTS {
            return;
        }
        self.object_lights_pending.push((slot, lights));
    }

    /// Apunta el contenido de una ranura de luces recién volcada
    /// (render instanciado: la canónica agrupa por contenido).
    fn registrar_ranura_luz(&mut self, slot: u32, ubo: PointLightsUbo) {
        let i = slot as usize;
        if i >= self.slot_hash.len() {
            return;
        }
        let h = {
            let mut hash: u64 = 0xcbf29ce484222325;
            for b in bytemuck::bytes_of(&ubo) {
                hash ^= *b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
            hash
        };
        if self.slot_hash[i] != h {
            self.slot_hash[i] = h;
            self.slot_ubo[i] = Some(ubo);
            self.slot_canon_dirty = true;
        }
    }

    /// Mapa ranura → ranura canónica (la primera con el mismo
    /// contenido de luces; una ranura de contenido desconocido es su
    /// propia canónica). Se reconstruye solo cuando un volcado
    /// cambia algún contenido; la verificación por bytes descarta
    /// las colisiones del hash.
    fn canonical_slot_map(&mut self) -> &[u32] {
        if self.slot_canon_dirty {
            self.slot_canon_dirty = false;
            let mut por_hash: std::collections::HashMap<u64, Vec<u32>> =
                std::collections::HashMap::new();
            for slot in 0..POINT_LIGHT_SLOTS as u32 {
                let i = slot as usize;
                self.slot_canon[i] = slot;
                let Some(ubo) = self.slot_ubo[i] else {
                    continue;
                };
                let candidatas = por_hash.entry(self.slot_hash[i]).or_default();
                let mut canon = slot;
                for &c in candidatas.iter() {
                    let igual = self.slot_ubo[c as usize]
                        .map(|u| bytemuck::bytes_of(&u) == bytemuck::bytes_of(&ubo))
                        .unwrap_or(false);
                    if igual {
                        canon = c;
                        break;
                    }
                }
                if canon == slot {
                    candidatas.push(slot);
                }
                self.slot_canon[i] = canon;
            }
        }
        &self.slot_canon
    }

    /// Paso entre ranuras del buffer de luces, en bytes.
    pub fn point_lights_stride(&self) -> u64 {
        self.point_lights_stride
    }

    /// Publica la niebla del frame (Fase 2): color lineal, distancias de
    /// inicio y total en metros y si está activa. Viaja en el UBO de
    /// frame (set 2) junto a los parámetros de sombra.
    pub fn set_fog(&mut self, color: [f32; 3], near: f32, far: f32, enabled: bool) {
        self.fog_color_dist = [color[0], color[1], color[2], near];
        self.fog_far_mode = [far, if enabled { 1.0 } else { 0.0 }, 0.0, 0.0];
    }

    /// Publica el ambiente de escena del frame (G1): los tres colores
    /// lineales del gradient. Viaja en el UBO de frame (set 2) junto a
    /// la sombra y la niebla; la intensidad va en light_dir.w.
    pub fn set_ambient(&mut self, sky: [f32; 3], equator: [f32; 3], ground: [f32; 3]) {
        self.ambient_sky = [sky[0], sky[1], sky[2], 0.0];
        self.ambient_equator = [equator[0], equator[1], equator[2], 0.0];
        self.ambient_ground = [ground[0], ground[1], ground[2], 0.0];
    }


    /// Publica el post de escena del frame (G2): exposición,
    /// intensidad del bloom y viñeta resueltas por la app desde la
    /// escena activa (la app lo llama cada frame, como `set_ambient`).
    /// El umbral y la rodilla del bloom permanecen constantes del
    /// motor y no viajan por aquí.
    pub fn set_post(&mut self, settings: crate::post::PostSettings) {
        self.post_settings = settings;
    }

    /// Publica el color de clear de la vista de juego (la app lo
    /// resuelve cada frame desde la cámara de juego: SolidColor =
    /// background; Skybox = background como fallback bajo el skybox
    /// procedural si lo hay; DepthOnly/Nothing = background,
    /// declarado, porque el render pass limpia siempre). None =
    /// fondo heredado.
    pub fn set_game_clear(&mut self, clear: Option<[f32; 4]>) {
        self.game_clear = clear;
    }

    /// Publica el skybox procedural de la vista de juego de este
    /// frame. La app solo lo publica si la cámara limpia con
    /// ClearFlags Skybox (1) y la escena declara un material
    /// procedural; en cualquier otro caso publica None y el fondo
    /// es el clear de siempre. Solo vista de juego v1: la vista de
    /// Escena del editor y las de portal no lo dibujan.
    pub fn set_game_skybox(&mut self, skybox: Option<SkyboxFrame>) {
        self.game_skybox = skybox;
    }

    /// ¿Hay skybox procedural publicado para el frame en curso?
    pub fn game_skybox_active(&self) -> bool {
        self.game_skybox.is_some()
    }

/// Publica las luces puntuales con sombra del frame (Fase 2), en el
    /// mismo orden de ranuras que el PointLightsUbo.
    pub fn set_point_shadow_lights(&mut self, lights: Vec<PointShadowLight>) {
        self.point_shadow_lights = lights;
    }

    /// Enlaza el set 3 en un dibujo cuyo pipeline lo declara (PBR; la
    /// piel lo enlaza dentro de `draw_skinned`). Los grafos y el
    /// Lambert no lo declaran y no lo reciben.
    unsafe fn bind_point_lights_set(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline, slot: u32) {
        if pipe.point_lights_set_layout.is_some() {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                3,
                &[self.point_lights_set],
                &[(slot as u64 * self.point_lights_stride) as u32],
            );
        }
    }


    /// Espera a que la GPU termine todo lo enviado: el punto seguro
    /// para reescribir un descriptor set único o destruir una vista
    /// que un set enlazado referenciaba. Sin UPDATE_AFTER_BIND, un
    /// set no se puede alterar entre grabar el comando y que la cola
    /// lo complete, ni destruir su imageView mientras un frame en
    /// vuelo lo usa (VUID-vkCmdDraw-None-08114). Solo para
    /// transiciones raras (atlas UI, lightmap, IBL, canvas), como ya
    /// hace `set_graph_global_textures`; nunca por frame.
    fn esperar_gpu_para_reescribir(&self, contexto: &str) {
        unsafe {
            if let Err(e) = crate::context::esperar_device_idle(&self.device, contexto) {
                log::warn!("{contexto}: device_wait_idle falló ({e:?})");
            }
        }
    }

    /// Publica la textura array de atlas en el set 4 y deja el SSBO
    /// a ceros, listo para escribir rect/bounds por ranura.
    fn publicar_atlas_lm(&mut self, tex: crate::mesh::GpuTexture) {
        self.esperar_gpu_para_reescribir("lightmap");
        let image_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(tex.image_view)
            .sampler(self.lm_sampler)];
        let write = [vk::WriteDescriptorSet::default()
            .dst_set(self.lm_runtime_tex_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(&image_info)];
        unsafe { self.device.update_descriptor_sets(&write, &[]) };
        if let Some(mut prev) = self.lm_atlas_texture.take() {
            prev.destroy(&self.device, &mut self.allocator.lock().unwrap());
        }
        self.lm_atlas_texture = Some(tex);
        self.lm_tex_set = self.lm_runtime_tex_set;
        self.lm_index.clear();
        unsafe {
            std::ptr::write_bytes(self.lm_data_mapped, 0, std::mem::size_of::<LmDataUbo>());
        }
    }

    /// Escribe rect[slot] en el SSBO mapeado (sin construir el
    /// LmDataUbo entero en pila: a 8192 entidades son 1,5 MiB).
    fn lm_escribir_rect(&self, slot: usize, valor: [f32; 4]) {
        unsafe {
            let base = self.lm_data_mapped as *mut [f32; 4];
            std::ptr::write(base.add(slot), valor);
        }
    }

    fn lm_escribir_bounds(&self, slot: usize, valor: [f32; 4]) {
        unsafe {
            let base = self.lm_data_mapped as *mut [f32; 4];
            std::ptr::write(base.add(MAX_LM_ENTITIES * 6 + slot), valor);
        }
    }

    /// Publica el lightmap horneado de la escena (bake, etapa 3b):
    /// sube el atlas, rellena el UBO de grupos y deja el set 4
    /// apuntando a él. `groups[i]` corresponde a `entities[i]`; la
    /// ranura de cada grupo es i*6 + eje*2 + signo. El atlas llega
    /// codificado en sRGB y la textura es SRGB: al muestrear se
    /// recupera el valor lineal horneado.
    pub fn set_lightmap(
        &mut self,
        queue: vk::Queue,
        rgba: &[u8],
        size: u32,
        entities: &[u64],
        groups: &[Vec<glass_core::lightmap::LmGroupRect>],
    ) -> Result<(), String> {
        let tex = crate::mesh::MeshLoader::upload_texture_array_to_gpu(
            &self.device,
            &mut self.allocator.lock().unwrap(),
            &[crate::mesh::GltfImageData {
                width: size,
                height: size,
                rgba: rgba.to_vec(),
            }],
            queue,
            self.command_pool,
        )?;
        self.publicar_atlas_lm(tex);
        self.lm_atlas_size = size as f32;
        let fsize = size as f32;
        for (i, gs) in groups.iter().enumerate().take(MAX_LM_ENTITIES) {
            if let Some(&e) = entities.get(i) {
                self.lm_index.insert(e, i as u32);
            }
            for g in gs {
                let slot = i * 6 + g.axis as usize * 2 + g.negative as usize;
                self.lm_escribir_rect(slot, [
                    g.x as f32 / fsize,
                    g.y as f32 / fsize,
                    g.w as f32 / fsize,
                    g.h as f32 / fsize,
                ]);
                self.lm_escribir_bounds(slot, [
                    g.min_u,
                    g.min_v,
                    g.max_u - g.min_u,
                    g.max_v - g.min_v,
                ]);
            }
        }
        Ok(())
    }

    /// Publica los atlas de lightmap IMPORTADOS (Unity) como
    /// texture array: una capa por atlas de LightmapSettings y, por
    /// entidad, su lightmapST en rect[idx*6] y su capa en
    /// rect[idx*6+1].x. El shader muestrea uv2*ST en esa capa
    /// (lm_params.y negativo marca el modo importado). Todas las
    /// capas comparten tamaño (el cargador rellena con padding los
    /// atlas menores y ajusta el ST).
    pub fn set_imported_lightmaps(
        &mut self,
        queue: vk::Queue,
        capas: &[crate::mesh::GltfImageData],
        entidades_st_capa: &[(u64, [f32; 4], u32)],
    ) -> Result<(), String> {
        if capas.is_empty() {
            return Err("lightmaps importados sin atlas".to_string());
        }
        let (ancho, alto) = (capas[0].width, capas[0].height);
        let tex = crate::mesh::MeshLoader::upload_texture_array_to_gpu(
            &self.device,
            &mut self.allocator.lock().unwrap(),
            capas,
            queue,
            self.command_pool,
        )?;
        self.publicar_atlas_lm(tex);
        self.lm_atlas_size = -(ancho.max(alto) as f32);
        for (i, (e, st, capa)) in entidades_st_capa.iter().enumerate().take(MAX_LM_ENTITIES) {
            self.lm_index.insert(*e, i as u32);
            self.lm_escribir_rect(i * 6, *st);
            self.lm_escribir_rect(i * 6 + 1, [*capa as f32, 0.0, 0.0, 0.0]);
        }
        Ok(())
    }

    /// Retira el lightmap publicado: el set 4 vuelve a la textura
    /// 1×1, el UBO se pone a ceros y el atlas se destruye.
    pub fn clear_lightmap(&mut self) {
        self.esperar_gpu_para_reescribir("lightmap");
        self.lm_tex_set = self.lm_default_tex_set;
        if let Some(mut prev) = self.lm_atlas_texture.take() {
            prev.destroy(&self.device, &mut self.allocator.lock().unwrap());
        }
        self.lm_index.clear();
        self.lm_atlas_size = 1.0;
        unsafe {
            std::ptr::write_bytes(
                self.lm_data_mapped,
                0,
                std::mem::size_of::<LmDataUbo>(),
            );
        }
    }

    /// Publica un cubemap de entorno nuevo (IBL): crea la imagen,
    /// reescribe el binding 0 del set 6 y destruye el cubo anterior.
    /// `rgba16f` va empaquetado nivel a nivel, 6 caras por nivel
    /// (ver `create_ibl_cube`).
    pub fn set_ibl_cubemap(
        &mut self,
        queue: vk::Queue,
        size: u32,
        mip_levels: u32,
        rgba16f: &[u8],
    ) -> Result<(), String> {
        let new_cube = {
            let mut allocator = self.allocator.lock().unwrap();
            create_ibl_cube(
                &self.device,
                &mut allocator,
                queue,
                self.command_pool,
                size,
                mip_levels,
                rgba16f,
            )?
        };

        self.esperar_gpu_para_reescribir("IBL");
        let image_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(new_cube.image_view)
            .sampler(self.ibl_sampler)];
        let write = [vk::WriteDescriptorSet::default()
            .dst_set(self.ibl_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(&image_info)];
        unsafe {
            self.device.update_descriptor_sets(&write, &[]);
        }

        if let Some(mut old_cube) = self.ibl_cube_texture.take() {
            old_cube.destroy(&self.device, &mut self.allocator.lock().unwrap());
        }

        self.ibl_cube_texture = Some(new_cube);

        Ok(())
    }

    /// Fija los parámetros del entorno (set 6, binding 1): intensidad,
    /// mip máximo del cubemap, si hay entorno válido y si el difuso
    /// IBL sustituye al ambiente (`diffuse`; false con ambiente
    /// explícito de escena, el especular se mantiene). Sin entorno,
    /// el shader conserva el ambiente hemisférico de siempre.
    pub fn set_ibl_params(
        &mut self,
        intensity: f32,
        max_mip: f32,
        available: bool,
        diffuse: bool,
    ) {
        let ubo = IblParamsUbo {
            params: [
                intensity,
                max_mip,
                if available { 1.0 } else { 0.0 },
                if diffuse { 1.0 } else { 0.0 },
            ],
        };
        let bytes = bytemuck::bytes_of(&ubo);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ibl_params_mapped, bytes.len());
        }
    }

    /// Enlaza el set 6 (IBL) si el pipeline lo declara.
    unsafe fn bind_ibl_set(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline) {
        if pipe.ibl_set_layout.is_some() {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                6,
                &[self.ibl_set],
                &[],
            );
        }
    }

    /// Enlaza el set 4 (texturas de escena) en un dibujo cuyo pipeline lo
    /// declara (grafos con SceneColor/SceneDepth; el resto conserva su
    /// layout sin él). La vista es la de Escena o la del Juego según el
    /// pase; si la vista aún no tiene sus texturas (la copia no se hizo),
    /// no se enlaza nada.
    unsafe fn bind_scene_set(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline, es_escena: bool) {
        if pipe.scene_set_layout.is_some() {
            let vista = if es_escena { &self.scene_textures } else { &self.game_textures };
            if let Some(t) = vista.as_ref() {
                self.device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipe.layout,
                    4,
                    &[t.descriptor_set],
                    &[],
                );
            }
        }
    }

    /// Enlaza el set 7 (mapas de superficie) si el pipeline lo
    /// declara: el set del lote, o el neutro del renderer si el lote
    /// no trae ninguno (dibujos internos). La familia la decide el
    /// campo del pipeline, nunca el nombre del material.
    unsafe fn bind_material_maps_set(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline, set: vk::DescriptorSet) {
        if pipe.material_maps_set_layout.is_some() {
            let s = if set == vk::DescriptorSet::null() {
                self.material_maps_neutral_set
            } else {
                set
            };
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                7,
                &[s],
                &[],
            );

        }
    }

    /// Push `lm_params` para una entidad: [índice, tamaño del
    /// atlas, 0, 0] si está horneada; [-1, 0, 0, 0] si no.
    pub fn lm_params_for(&self, entity: u64) -> [f32; 4] {
        match self.lm_index.get(&entity) {
            Some(&idx) => [idx as f32, self.lm_atlas_size, 0.0, 0.0],
            None => [-1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Enlaza los sets 4 y 5 en un dibujo cuyo pipeline los declara
    /// (PBR y piel; los demás conservan su layout sin ellos).
    unsafe fn bind_lightmap_sets(&self, cmd: vk::CommandBuffer, pipe: &GraphicsPipeline) {
        if pipe.lm_set_layouts.is_some() {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                4,
                &[self.lm_tex_set],
                &[],
            );
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                5,
                &[self.lm_data_set],
                &[],
            );
        }
    }

    /// Registra un material de grafo bajo `name`: su fragmento y, si el
    /// grafo declara etapa de vértices (`vert_spv`), también su vertex
    /// shader de desplazamiento. Sin vértice se usa el estándar PBR, así
    /// que los grafos sin sub-red de vértices se comportan como siempre.
    /// El layout es el del PBR MÁS el set 1 con el UBO global de los
    /// grafos (`GraphGlobals`): es lo único que distingue a estos
    /// pipelines de los de malla.
    ///
    /// `state` fija mezcla, escritura de profundidad y culling (ver
    /// `GraphicsPipeline::new_graph_pipeline`). Los grafos legacy llegan
    /// con `GraphPipelineState::legacy(transparent)`, que reproduce bit a
    /// bit los dos pipelines de siempre (el grafo lo declara con el
    /// marcador hermano del .spv); los Master Stack llegan con el estado
    /// resuelto a partir de su sidecar `graph_<nombre>.settings.json`.
    pub fn register_graph_pipeline(
        &mut self,
        name: &str,
        spvs: GraphPipelineSpv<'_>,
        state: GraphPipelineState,
        sidecar: Option<&glass_core::shader_graph::GraphPipelineSidecar>,
        // (c2): el grafo usa SceneColor/SceneDepth → el pipeline lleva
        // el set 4 con las texturas de escena; si no, layout sin set 4.
        uses_scene_textures: bool,
    ) -> Result<(), RendererError> {
        // Constantes de especialización (interfaz §2.3): los valores efectivos
        // del grafo que fija el renderer. Solo un Master que permite
        // sobrescritura de material las lleva; legacy y Masters sin ella crean
        // el pipeline sin `specialization_info`, como hoy.
        let spec = sidecar
            .filter(|s| s.allow_material_override)
            .map(|s| GraphSpecConstants {
                alpha_clip: s.alpha_clipping,
                receive_shadows: s.receive_shadows,
                alpha_clip_threshold: s.alpha_clip_threshold,
            });
        let pipeline = GraphicsPipeline::new_graph_pipeline(
            self.device.clone(),
            self.offscreen.render_pass,
            spvs.vert.unwrap_or(PBR_VERT_SPV),
            spvs.frag,
            self.graph_globals_layout,
            state,
            MeshPipelineLayouts {
                shadow: Some(self.shadow.set_layout),
                point_lights: Some(self.point_lights_layout),
                scene: if uses_scene_textures {
                    Some(self.scene_set4_layout)
                } else {
                    None
                },
                ibl: Some(self.ibl_set_layout),
                ..Default::default()
            },
            spec,
        )?;
        let graph_set0 = pipeline.descriptor_set_layout;
        self.custom_pipelines.insert(name.to_string(), pipeline);
        // Gemelo contra el render pass LDR para la ruta sin post
        // (mismos SPV: los grafos no mapean tono en ninguna ruta).
        let pipeline_legacy = GraphicsPipeline::new_graph_pipeline(
            self.device.clone(),
            self.final_offscreen.render_pass,
            spvs.vert.unwrap_or(PBR_VERT_SPV),
            spvs.frag,
            self.graph_globals_layout,
            state,
            MeshPipelineLayouts {
                shadow: Some(self.shadow.set_layout),
                point_lights: Some(self.point_lights_layout),
                scene: if uses_scene_textures {
                    Some(self.scene_set4_layout)
                } else {
                    None
                },
                ibl: Some(self.ibl_set_layout),
                ..Default::default()
            },
            spec,
        )?;
        self.custom_pipelines_legacy.insert(name.to_string(), pipeline_legacy);
        // R2-D: el corte de la pasada de vista necesita saber qué pipelines
        // de grafo son transparentes sin añadir campos a GraphicsPipeline.
        // Un re-registro opaco retira el nombre del conjunto.
        if state.blend != GraphBlend::Opaque {
            self.graph_transparent_names.insert(name.to_string());
        } else {
            self.graph_transparent_names.remove(name);
        }

        // Pipelines de profundidad del grafo (Fase 2S): si el grafo
        // declara el pase Shadow, su sombra del sol se proyecta con su
        // etapa de vértices (desplazamiento incluido); un grafo sin
        // etapa propia usa el vértice PBR estándar, como en el pase
        // hacia adelante. Desde R2, un Master cuyo editor sintetizó el
        // fragmento de sombra (`graph_<n>.shadow.spv`) usa ESE fragmento
        // y no crea la variante legacy con recorte: el sintetizado ya
        // recorta él mismo. Un grafo sin él conserva el camino de
        // siempre: sin fragmento, más `DEPTH_CLIP_FRAG_SPV` si declara la
        // propiedad especial `alpha_clip` (Float). El cull es el efectivo
        // del material (B1-R8): NONE para legacy, sin regresión.
        {
            let vert = spvs.vert.unwrap_or(PBR_VERT_SPV);
            let pases = glass_core::shader_graph::graph_passes(name)
                .unwrap_or_else(|| vec![glass_core::shader_graph::PassKind::Forward]);
            if pases.contains(&glass_core::shader_graph::PassKind::Shadow) {
                // El fragmento sintetizado muestrea la textura base, así que
                // el pase de sombras debe enlazarle el set 0 aunque el
                // proyector no traiga el umbral `alpha_clip` legacy. Si el
                // pipeline no llega a crearse, el bucle de proyectores lo
                // salta igual (no hay entrada en `graph_depth_pipelines`).
                if spvs.shadow_frag.is_some() {
                    self.graph_shadow_sintetizado.insert(name.to_string());
                } else {
                    // Pez R2-C/D: sin fragmento sintetizado el nombre no
                    // debe quedar en el conjunto (recarga tras borrar el .spv).
                    self.graph_shadow_sintetizado.remove(name);
                }
                if let Some(set0) = graph_set0 {
                    match spvs.shadow_frag {
                        // Master con fragmento de sombra sintetizado: él
                        // mismo recorta, no se crea la variante legacy.
                        Some(spv) => {
                            match GraphicsPipeline::new_depth_pipeline_graph(
                                self.device.clone(),
                                self.shadow.render_pass,
                                vert,
                                Some(spv),
                                set0,
                                self.graph_globals_layout,
                                state.cull,
                            ) {
                                Ok(p) => {
                                    self.graph_depth_pipelines.insert(name.to_string(), p);
                                }
                                Err(e) => log::warn!(
                                    "Renderer: fallo creando la profundidad de sombra del grafo '{}': {}",
                                    name, e
                                ),
                            }
                        }
                        // Camino legacy intacto: sin fragmento + variante
                        // con recorte si la propiedad `alpha_clip` existe.
                        None => {
                            match GraphicsPipeline::new_depth_pipeline_graph(
                                self.device.clone(),
                                self.shadow.render_pass,
                                vert,
                                None,
                                set0,
                                self.graph_globals_layout,
                                state.cull,
                            ) {
                                Ok(p) => {
                                    self.graph_depth_pipelines.insert(name.to_string(), p);
                                }
                                Err(e) => log::warn!(
                                    "Renderer: fallo creando la profundidad de sombra del grafo '{}': {}",
                                    name, e
                                ),
                            }
                            let con_clip = glass_core::shader_graph::graph_schema(name)
                                .map(|props| {
                                    props.iter().any(|p| {
                                        p.name == "alpha_clip"
                                            && matches!(p.kind, glass_core::shader_graph::PropertyKind::Float)
                                    })
                                })
                                .unwrap_or(false);
                            if con_clip {
                                match GraphicsPipeline::new_depth_pipeline_graph(
                                    self.device.clone(),
                                    self.shadow.render_pass,
                                    vert,
                                    Some(DEPTH_CLIP_FRAG_SPV),
                                    set0,
                                    self.graph_globals_layout,
                                    state.cull,
                                ) {
                                    Ok(p) => {
                                        self.graph_depth_clip_pipelines.insert(name.to_string(), p);
                                    }
                                    Err(e) => log::warn!(
                                        "Renderer: fallo creando la profundidad con recorte del grafo '{}': {}",
                                        name, e
                                    ),
                                }
                            }
                        }
                    }
                }
            }
        }
        // Pipelines de contorno (Fase 2S, S5): si el grafo declara el
        // pase Outline, su gemelo de contorno en ambas rutas (HDR y
        // LDR). La app los pide con el nombre "outline:<grafo>". Desde R2
        // el vértice es el sintetizado del Master si el editor lo escribió
        // (`graph_<n>.outline.vert.spv`); si no, el estándar. El fragmento
        // es siempre el del casco invertido (cull FRONT fijo).
        {
            let outline_vert = spvs.outline_vert.unwrap_or(OUTLINE_VERT_SPV);
            let pases_o = glass_core::shader_graph::graph_passes(name)
                .unwrap_or_else(|| vec![glass_core::shader_graph::PassKind::Forward]);
            if pases_o.contains(&glass_core::shader_graph::PassKind::Outline) {
                match GraphicsPipeline::new_outline_pipeline(
                    self.device.clone(),
                    self.offscreen.render_pass,
                    outline_vert,
                    OUTLINE_FRAG_SPV,
                ) {
                    Ok(p) => {
                        self.graph_outline_pipelines.insert(name.to_string(), p);
                    }
                    Err(e) => log::warn!(
                        "Renderer: fallo creando el contorno del grafo '{}': {}",
                        name, e
                    ),
                }
                match GraphicsPipeline::new_outline_pipeline(
                    self.device.clone(),
                    self.final_offscreen.render_pass,
                    outline_vert,
                    OUTLINE_FRAG_SPV,
                ) {
                    Ok(p) => {
                        self.graph_outline_pipelines_legacy
                            .insert(name.to_string(), p);
                    }
                    Err(e) => log::warn!(
                        "Renderer: fallo creando el contorno LDR del grafo '{}': {}",
                        name, e
                    ),
                }
            }
        }
        log::info!(
            "Renderer: material de grafo '{}' registrado{}{}",
            name,
            if spvs.vert.is_some() { " (con desplazamiento de vértices)" } else { "" },
            if state.blend != GraphBlend::Opaque { " (transparente)" } else { "" }
        );
        Ok(())
    }

    /// Carga como materiales todos los `graph_<nombre>.frag.spv` de un
    /// directorio de shaders. Si junto a un fragmento existe su hermano
    /// `graph_<nombre>.vert.spv` (el grafo declara etapa de vértices), el
    /// pipeline se crea con ese vértice. Si el `.graph.json` del grafo
    /// declara `transparent: true` (resolviendo el vínculo si lo es), el
    /// pipeline se crea con mezcla alfa y sin escritura de
    /// profundidad. Un archivo que falle se registra y se sigue.
    /// Recarga en caliente de los materiales de grafo (auditoría C2):
    /// espera a que la GPU quede libre y vuelve a registrar todos los
    /// pipelines de grafo desde los .spv en disco, sustituyendo los
    /// anteriores. La invoca la app cuando el vigía detecta un
    /// `graph_*.spv` modificado.
    pub fn reload_graph_materials(&mut self, shaders_dir: &std::path::Path) {
        unsafe {
            let _ = crate::context::esperar_device_idle(&self.device, "recarga de grafos");
        }
        self.load_graph_materials(shaders_dir);
    }

    /// Carga perezosa de los materiales de grafo del directorio de
    /// shaders: por cada `graph_<nombre>.frag.spv` registra su pipeline.
    ///
    /// El estado de pipeline sale del sidecar
    /// `graph_<nombre>.settings.json` (lo publica la app para los grafos
    /// Master Stack) cuando existe y parsea: MANDA sobre el marcador
    /// campo `transparent` del JSON del grafo. Sin sidecar se usa ese
    /// campo (`GraphPipelineState::legacy`); con sidecar ilegible se
    /// avisa y se cae también al campo `transparent` del JSON.
    pub fn load_graph_materials(&mut self, shaders_dir: &std::path::Path) {
        // R4-A: proyecto primero, librería después. Un nombre en
        // proyecto tapa al de librería (se avisa con el warning de
        // resolución y el de librería no se registra). El `.graph.json`
        // de cada candidato viaja con él: en proyecto vive en
        // `../shader_graphs`, en librería junto al `.spv`.
        let lib_dir = shaders_dir.join("../engine/shader_graphs");
        let mut candidatos: Vec<(std::path::PathBuf, String, std::path::PathBuf)> =
            Vec::new();
        let mut vistos: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for dir in [shaders_dir.to_path_buf(), lib_dir.clone()] {
            let de_libreria = dir == lib_dir;
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(rest) = fname.strip_prefix("graph_") {
                    if let Some(name) = rest.strip_suffix(".frag.spv") {
                        if !vistos.insert(name.to_string()) {
                            if de_libreria {
                                log::info!(
                                    "Renderer: el grafo de proyecto (precedencia diseñada) '{}' tapa al de la librería del motor del mismo nombre",
                                    name
                                );
                            }
                            continue;
                        }
                        let ruta_grafo = if de_libreria {
                            dir.join(format!("{name}.graph.json"))
                        } else {
                            shaders_dir
                                .join("../shader_graphs")
                                .join(format!("{name}.graph.json"))
                        };
                        candidatos.push((path, name.to_string(), ruta_grafo));
                    }
                }
            }
        }
        for (path, name, ruta_grafo) in candidatos {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let dir_spv = path.parent().unwrap_or(shaders_dir);
                            let vert_path = dir_spv.join(format!("graph_{}.vert.spv", name));
                            // Solo «no existe» es el caso normal (grafo sin
                            // etapa de vértices); cualquier otro error de
                            // lectura se avisa, no se traga como ausencia.
                            let vert_bytes = match std::fs::read(&vert_path) {
                                Ok(b) => Some(b),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                                Err(e) => {
                                    log::warn!(
                                        "Renderer: no se pudo leer el vértice del grafo '{}' ({:?}: {}); se usa el vértice estándar",
                                        name, vert_path, e
                                    );
                                    None
                                }
                            };
                            // R2: fragmento de sombra sintetizado del Master
                            // (solo lo escribe el editor si el grafo recorta
                            // alfa). Su ausencia es el caso normal, sin aviso;
                            // cualquier otro error de lectura se avisa y se
                            // trata como ausente.
                            let shadow_path =
                                dir_spv.join(format!("graph_{}.shadow.spv", name));
                            let shadow_bytes = match std::fs::read(&shadow_path) {
                                Ok(b) => Some(b),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                                Err(e) => {
                                    log::warn!(
                                        "Renderer: no se pudo leer el fragmento de sombra del grafo '{}' ({:?}: {}); se usa el camino legacy sin recorte sintetizado",
                                        name, shadow_path, e
                                    );
                                    None
                                }
                            };
                            // R2: vértice sintetizado del contorno (solo lo
                            // escribe el editor si el grafo tiene outline).
                            // Mismo criterio de ausencia silenciosa.
                            let outline_path =
                                dir_spv.join(format!("graph_{}.outline.vert.spv", name));
                            let outline_bytes = match std::fs::read(&outline_path) {
                                Ok(b) => Some(b),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                                Err(e) => {
                                    log::warn!(
                                        "Renderer: no se pudo leer el vértice de contorno del grafo '{}' ({:?}: {}); se usa el vértice de contorno estándar",
                                        name, outline_path, e
                                    );
                                    None
                                }
                            };
                            // R1b-B1: el sidecar de un Master Stack manda
                            // sobre el marcador. Si existe pero no parsea,
                            // se avisa y se sigue con el campo `transparent`
                            // del JSON, que es lo que hacía el grafo antes de tener ajustes.
                            // R2: el struct parseado se conserva (`sidecar_ok`)
                            // porque de él salen el estado, las constantes de
                            // especialización y la ruta del set 2 real.
                            let sidecar_path =
                                dir_spv.join(format!("graph_{}.settings.json", name));
                            let sidecar_ok: Option<
                                glass_core::shader_graph::GraphPipelineSidecar,
                            > = if sidecar_path.exists() {
                                match std::fs::read_to_string(&sidecar_path) {
                                    Ok(txt) => {
                                        match serde_json::from_str::<
                                            glass_core::shader_graph::GraphPipelineSidecar,
                                        >(&txt)
                                        {
                                            Ok(sidecar) => Some(sidecar),
                                            Err(e) => {
                                                log::warn!(
                                                    "Renderer: el sidecar {:?} del grafo '{}' no parsea ({}); se usa el campo `transparent` del JSON",
                                                    sidecar_path, name, e
                                                );
                                                None
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        log::warn!(
                                            "Renderer: no se pudo leer el sidecar {:?} del grafo '{}' ({}); se usa el campo `transparent` del JSON",
                                            sidecar_path, name, e
                                        );
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            // (c2): si el .graph.json del grafo existe y usa
                            // SceneColor/SceneDepth, el pipeline lleva el set 4.
                            // El parseo se comparte con `transparent` (abajo):
                            // ausente o inválido → opaco, con aviso.
                            let grafo_resuelto = {
                                let ruta = &ruta_grafo;
                                std::fs::read_to_string(ruta)
                                    .ok()
                                    .and_then(|txt| {
                                        glass_core::shader_graph::ShaderGraph::from_json(&txt).ok()
                                    })
                                    .map(|g| {
                                        // R4-B: un vínculo usa las texturas
                                        // de escena de su origen resuelto.
                                        if g.link.is_some() {
                                            g.resolve_link().map(|(r, _)| r).unwrap_or(g)
                                        } else {
                                            g
                                        }
                                    })
                            };
                            let usa_texturas_escena = grafo_resuelto
                                .as_ref()
                                .map(|g| {
                                    let (color, depth) = g.uses_scene_textures();
                                    color || depth
                                })
                                .unwrap_or(false);
                            let transparent = match grafo_resuelto.as_ref() {
                                Some(g) => g.transparent,
                                None => {
                                    log::warn!(
                                        "Renderer: no se pudo leer/parsear el .graph.json del grafo '{}'; se trata como opaco",
                                        name
                                    );
                                    false
                                }
                            };
                            let state = sidecar_ok
                                .as_ref()
                                .map(GraphPipelineState::from_sidecar)
                                .unwrap_or_else(|| GraphPipelineState::legacy(transparent));
                            if let Err(e) = self.register_graph_pipeline(
                                &name,
                                GraphPipelineSpv {
                                    vert: vert_bytes.as_deref(),
                                    frag: &bytes,
                                    shadow_frag: shadow_bytes.as_deref(),
                                    outline_vert: outline_bytes.as_deref(),
                                },
                                state,
                                sidecar_ok.as_ref(),
                                usa_texturas_escena,
                            ) {
                                log::error!("Renderer: fallo registrando material de grafo '{}': {}", name, e);
                            }
                        }
                        Err(e) => log::error!("Renderer: no se pudo leer {:?}: {}", path, e),
                    }
        }
    }

    /// Enlaza el set 1 con el UBO global cuando el pipeline del lote es
    /// de grafo (su layout lo declara). Para el resto de pipelines no
    /// hace nada: ni el PBR ni el de piel conocen ese set. Se llama en
    /// cada dibujo, como el set 0 de textura: los layouts de grafo y PBR
    /// son handles distintos aunque el set 0 tenga el mismo contenido,
    /// así que ningún enlace se hereda entre pipelines.
    unsafe fn bind_graph_globals(
        &self,
        cmd: vk::CommandBuffer,
        pipe: &GraphicsPipeline,
        props_set: Option<vk::DescriptorSet>,
    ) {
        if pipe.globals_set_layout.is_some() {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                pipe.layout,
                1,
                &[props_set.unwrap_or(self.graph_globals_set)],
                &[],
            );
        }
    }

    /// Crea un buffer y un set de propiedades de grafo para una
    /// instancia (CL-2S2a): el binding 0 comparte el buffer de
    /// `graph_globals` (el canal de interacción sigue siendo global),
    /// el binding 1 apunta a un buffer propio con `data`. `data` se
    /// copia tal cual; si es menor de 16 B el buffer se crea igual con
    /// 16 B (el mínimo de un UBO con sentido) y solo se copian los
    /// bytes de `data`. Devuelve `None` y loguea si falla la creación
    /// del buffer, la asignación de memoria o el mapeo.
    /// Registra de forma perezosa una variante de la familia PBR por
    /// cull y modo de mezcla. Gramática del nombre: base
    /// `material` | `material_transparent` | `material_premultiplied`
    /// | `material_additive` | `material_multiply`, con sufijo opcional
    /// `_cull_back` / `_cull_front`. Hereda los layouts del PBR base
    /// más el set 7; devuelve `false` si el nombre no encaja o la
    /// creación falla.
    pub fn ensure_material_pipeline(&mut self, name: &str) -> bool {
        if self.custom_pipelines.contains_key(name) {
            return true;
        }
        // Estado de superficie ShaderLab (`surface:<clave>`): crea el
        // pipeline rígido y el con piel, HDR y legacy, con fragmento
        // PBR o unlit según el sombreado declarado.
        if let Some(clave) = name.strip_prefix("surface:") {
            let Some(estado) = glass_core::SurfaceState::desde_clave(clave) else {
                log::warn!("clave de superficie inválida: {}", name);
                return false;
            };
            let layouts = MeshPipelineLayouts {
                shadow: self.pbr_pipeline.shadow_set_layout,
                point_lights: self.pbr_pipeline.point_lights_set_layout,
                lm: self.pbr_pipeline.lm_set_layouts,
                ibl: self.pbr_pipeline.ibl_set_layout,
                scene: None,
                material_maps: Some(self.material_maps_layout),
            };
            let unlit = estado.shading.starts_with("unlit");
            let frag_unlit: &[u8] = if estado.shading == "unlit_reticule" { UNLIT_RETICULE_FRAG_SPV } else { UNLIT_FRAG_SPV };
            let device = self.pbr_pipeline.device.clone();
            let rigido = GraphicsPipeline::new_mesh_pipeline_surface(
                device.clone(), self.offscreen.render_pass, PBR_VERT_SPV,
                if unlit { frag_unlit } else { PBR_FRAG_SPV }, layouts, &estado,
            );
            let rigido_legacy = GraphicsPipeline::new_mesh_pipeline_surface(
                device.clone(), self.final_offscreen.render_pass, PBR_VERT_SPV,
                if unlit { frag_unlit } else { PBR_LEGACY_FRAG_SPV }, layouts, &estado,
            );
            let piel = GraphicsPipeline::new_skinned_pipeline_surface(
                device.clone(), self.offscreen.render_pass, PBR_SKINNED_VERT_SPV,
                if unlit { frag_unlit } else { PBR_FRAG_SPV }, layouts, &estado,
            );
            let piel_legacy = GraphicsPipeline::new_skinned_pipeline_surface(
                device, self.final_offscreen.render_pass, PBR_SKINNED_VERT_SPV,
                if unlit { frag_unlit } else { PBR_LEGACY_FRAG_SPV }, layouts, &estado,
            );
            match (rigido, rigido_legacy, piel, piel_legacy) {
                (Ok(a), Ok(b), Ok(c), Ok(d)) => {
                    self.custom_pipelines.insert(name.to_string(), a);
                    self.custom_pipelines_legacy.insert(name.to_string(), b);
                    self.custom_skinned_pipelines.insert(name.to_string(), c);
                    self.custom_skinned_pipelines_legacy.insert(name.to_string(), d);
                    return true;
                }
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
                    log::warn!("no se pudo crear el pipeline de superficie «{}»: {}", name, e);
                    return false;
                }
            }
        }
        // La base debe encajar en la gramática; si no, no es una
        // variante de material (puede ser un grafo) y no se crea nada.
        let base_sin_cull = name
            .strip_suffix("_cull_back")
            .or_else(|| name.strip_suffix("_cull_front"))
            .unwrap_or(name);
        if !matches!(
            base_sin_cull,
            "material" | "material_transparent" | "material_premultiplied" | "material_additive" | "material_multiply"
        ) {
            return false;
        }
        // Sufijo de cull (opcional).
        let (base, cull) = if let Some(b) = name.strip_suffix("_cull_back") {
            (b, vk::CullModeFlags::BACK)
        } else if let Some(b) = name.strip_suffix("_cull_front") {
            (b, vk::CullModeFlags::FRONT)
        } else {
            (name, vk::CullModeFlags::NONE)
        };
        let layouts = MeshPipelineLayouts {
            shadow: self.pbr_pipeline.shadow_set_layout,
            point_lights: self.pbr_pipeline.point_lights_set_layout,
            lm: self.pbr_pipeline.lm_set_layouts,
            ibl: self.pbr_pipeline.ibl_set_layout,
            scene: None,
            material_maps: Some(self.material_maps_layout),
        };
        // Un constructor por (base, render pass); el transparente
        // siempre pinta con mezcla y el cull NONE tiene su atajo.
        let build = |device: Arc<ash::Device>, render_pass: vk::RenderPass, vert: &[u8], frag: &[u8]| -> Result<GraphicsPipeline, PipelineError> {
            match base {
                "material" => {
                    if cull == vk::CullModeFlags::NONE {
                        GraphicsPipeline::new_mesh_pipeline(device, render_pass, vert, frag, layouts)
                    } else {
                        GraphicsPipeline::new_mesh_pipeline_cull(device, render_pass, vert, frag, layouts, cull)
                    }
                }
                "material_transparent" => {
                    if cull == vk::CullModeFlags::NONE {
                        GraphicsPipeline::new_mesh_pipeline_transparent(device, render_pass, vert, frag, layouts)
                    } else {
                        GraphicsPipeline::new_mesh_pipeline_transparent_cull(device, render_pass, vert, frag, layouts, cull)
                    }
                }
                "material_premultiplied" => {
                    GraphicsPipeline::new_mesh_pipeline_premultiplied(device, render_pass, vert, frag, layouts, cull)
                }
                "material_additive" => GraphicsPipeline::new_mesh_pipeline_mezcla(
                    device,
                    render_pass,
                    vert,
                    frag,
                    layouts,
                    cull,
                    vk::BlendFactor::SRC_ALPHA,
                    vk::BlendFactor::ONE,
                ),
                "material_multiply" => GraphicsPipeline::new_mesh_pipeline_mezcla(
                    device,
                    render_pass,
                    vert,
                    frag,
                    layouts,
                    cull,
                    vk::BlendFactor::DST_COLOR,
                    vk::BlendFactor::ZERO,
                ),
                _ => unreachable!("base ya validada al entrar en ensure_material_pipeline"),
            }
        };
        let device = self.pbr_pipeline.device.clone();
        let tonemapped = build(
            device.clone(),
            self.offscreen.render_pass,
            PBR_VERT_SPV,
            PBR_FRAG_SPV,
        );
        let legacy = build(
            device,
            self.final_offscreen.render_pass,
            PBR_VERT_SPV,
            PBR_LEGACY_FRAG_SPV,
        );
        match (tonemapped, legacy) {
            (Ok(p), Ok(pl)) => {
                self.custom_pipelines.insert(name.to_string(), p);
                self.custom_pipelines_legacy.insert(name.to_string(), pl);
                true
            }
            (Err(e), _) | (_, Err(e)) => {
                log::warn!("no se pudo crear el pipeline de material «{}»: {}", name, e);
                false
            }
        }
    }

    /// R9 (G1): crea y mapea el buffer CpuToGpu de un set de propiedades.
    /// Devuelve (buffer, allocation, puntero mapeado). Lo usan
    /// `create_graph_props_set` y la recreación de `update_graph_props_set`.
    fn alloc_graph_props_buffer(&mut self, size: u64) -> Option<(vk::Buffer, Allocation, *mut u8)> {
        unsafe {
            let buffer_info = vk::BufferCreateInfo::default()
                .size(size)
                .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = match self.device.create_buffer(&buffer_info, None) {
                Ok(b) => b,
                Err(e) => {
                    log::error!("graph_props: fallo al crear buffer: {e:?}");
                    return None;
                }
            };
            let mem_reqs = self.device.get_buffer_memory_requirements(buffer);
            let allocation = match self.allocator.lock().unwrap().allocate(&AllocationCreateDesc {
                name: "graph_props_instance",
                requirements: mem_reqs,
                location: MemoryLocation::CpuToGpu,
                linear: true,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            }) {
                Ok(a) => a,
                Err(e) => {
                    log::error!("graph_props: fallo al asignar memoria: {e:?}");
                    self.device.destroy_buffer(buffer, None);
                    return None;
                }
            };
            if let Err(e) = self
                .device
                .bind_buffer_memory(buffer, allocation.memory(), allocation.offset())
            {
                log::error!("graph_props: fallo al enlazar memoria: {e:?}");
                self.device.destroy_buffer(buffer, None);
                return None;
            }
            let mapped = match allocation.mapped_ptr() {
                Some(p) => p.as_ptr() as *mut u8,
                None => {
                    log::error!("graph_props: el buffer de instancia no quedó mapeado");
                    self.device.destroy_buffer(buffer, None);
                    return None;
                }
            };
            Some((buffer, allocation, mapped))
        }
    }

    pub fn create_graph_props_set(&mut self, data: &[u8]) -> Option<vk::DescriptorSet> {
        let size = graph_props_alloc_size(data.len());
        let (buffer, allocation, mapped) = self.alloc_graph_props_buffer(size)?;
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len());

            let layouts = [self.graph_globals_layout];
            let set_alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(self.graph_props_pool)
                .set_layouts(&layouts);
            let set = match self.device.allocate_descriptor_sets(&set_alloc_info) {
                Ok(mut sets) => match sets.pop() {
                    Some(s) => s,
                    None => {
                        log::error!("graph_props: pool de propiedades sin sets");
                        self.device.destroy_buffer(buffer, None);
                        return None;
                    }
                },
                Err(e) => {
                    log::error!("graph_props: fallo al asignar set: {e:?}");
                    self.device.destroy_buffer(buffer, None);
                    return None;
                }
            };
            let globals_desc = [vk::DescriptorBufferInfo::default()
                .buffer(self.graph_globals_buffer)
                .offset(0)
                .range(glass_core::globals::GRAPH_GLOBALS_UBO_SIZE as u64)];
            let props_desc = [vk::DescriptorBufferInfo::default()
                .buffer(buffer)
                .offset(0)
                .range(size)];
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&globals_desc),
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&props_desc),
            ];
            self.device.update_descriptor_sets(&writes, &[]);

            self.graph_props_sets.push(GraphPropsEntry {
                set,
                buffer,
                allocation: Some(allocation),
                mapped,
                size,
                packed_len: data.len(),
                last_uploaded: data.to_vec(),
            });
            Some(set)
        }
    }

    /// Actualiza los datos de un set creado por `create_graph_props_set`.
    /// R9 (G1): si los bytes son idénticos a lo último subido no toca nada;
    /// si cambia solo el valor, copia en el buffer existente; si cambia la
    /// longitud empaquetada (se añade/quita una propiedad o cambia el
    /// padding), recrea el buffer y reescribe el descriptor del MISMO set
    /// (el handle no cambia, así que quien lo guarda no tiene que
    /// enterarse). No hace nada si `set` no corresponde a ninguna entrada.
    pub fn update_graph_props_set(&mut self, set: vk::DescriptorSet, data: &[u8]) {
        let Some(idx) = self.graph_props_sets.iter().position(|e| e.set == set) else {
            log::warn!("graph_props: update sobre un set desconocido");
            return;
        };
        let action = {
            let entry = &self.graph_props_sets[idx];
            graph_props_set_action(Some(entry.packed_len), &entry.last_uploaded, data)
        };
        match action {
            GraphPropsSetAction::Keep => {}
            GraphPropsSetAction::Upload => {
                let entry = &self.graph_props_sets[idx];
                unsafe {
                    std::ptr::copy_nonoverlapping(data.as_ptr(), entry.mapped, data.len());
                }
                let entry = &mut self.graph_props_sets[idx];
                entry.last_uploaded = data.to_vec();
            }
            GraphPropsSetAction::Recreate => {
                self.recreate_graph_props_buffer(idx, data);
            }
        }
    }

    /// R9 (G1): recrea el buffer de la entrada `idx` con el tamaño del
    /// nuevo empaquetado y reescribe el binding 1 del MISMO set. El set
    /// sobrevive: solo cambia el buffer que lo respalda. Solo ocurre al
    /// cambiar el esquema, así que el `device_wait_idle` es aceptable.
    fn recreate_graph_props_buffer(&mut self, idx: usize, data: &[u8]) {
        let size = graph_props_alloc_size(data.len());
        unsafe {
            let _ =
                crate::context::esperar_device_idle(&self.device, "recrear props de grafo");
        }
        // R9 (pez): reservar el buffer nuevo ANTES de tocar el viejo. Si la
        // reserva falla, la entrada queda intacta y el material sigue con
        // el buffer anterior (degradado, pero válido); antes se destruía
        // primero y un fallo dejaba el handle destruido, el puntero
        // mapeado colgando y el set apuntando al buffer destruido.
        let Some((buffer, allocation, mapped)) = self.alloc_graph_props_buffer(size) else {
            log::error!("graph_props: no se pudo recrear el buffer de propiedades");
            return;
        };
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len());
        }
        let set = self.graph_props_sets[idx].set;
        let props_desc = [vk::DescriptorBufferInfo::default()
            .buffer(buffer)
            .offset(0)
            .range(size)];
        let writes = [vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .buffer_info(&props_desc)];
        unsafe {
            self.device.update_descriptor_sets(&writes, &[]);
        }
        let (old_buffer, old_allocation) = {
            let entry = &mut self.graph_props_sets[idx];
            let old = (entry.buffer, entry.allocation.take());
            entry.buffer = buffer;
            entry.allocation = Some(allocation);
            entry.mapped = mapped;
            entry.size = size;
            entry.packed_len = data.len();
            entry.last_uploaded = data.to_vec();
            old
        };
        unsafe {
            self.device.destroy_buffer(old_buffer, None);
        }
        // La allocation se libera al soltarla, tras destruir el buffer
        // (mismo orden que los caminos de error de `create_…`).
        drop(old_allocation);
    }

    /// El pipeline de un lote: el del grafo si lo pide y existe; si
    /// no, PBR. Con `legacy` (post desactivado) se usan los gemelos
    /// creados contra el render pass LDR.
    fn pipeline_for(&self, shader_name: &Option<String>, legacy: bool) -> &GraphicsPipeline {
        match shader_name {
            Some(name) => {
                if name == "__contorno_seleccion" {
                    return if legacy {
                        &self.selection_outline_pipeline_legacy
                    } else {
                        &self.selection_outline_pipeline
                    };
                }
                if let Some(grafo) = name.strip_prefix("outline:") {
                    let mapa = if legacy {
                        &self.graph_outline_pipelines_legacy
                    } else {
                        &self.graph_outline_pipelines
                    };
                    if let Some(p) = mapa.get(grafo) {
                        return p;
                    }
                }
                let mapa = if legacy { &self.custom_pipelines_legacy } else { &self.custom_pipelines };
                match mapa.get(name) {
                    Some(p) => p,
                    None => {
                        // Diagnóstico general: un nombre de pipeline sin
                        // registrar cae al PBR opaco (profundidad LEqual,
                        // sin stencil): se avisa una vez por nombre.
                        static AVISADOS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
                            std::sync::OnceLock::new();
                        let avisados = AVISADOS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
                        if avisados.lock().map(|mut v| v.insert(name.clone())).unwrap_or(false) {
                            log::warn!("pipeline '{}' no registrado: se dibuja con el PBR por defecto", name);
                        }
                        if legacy { &self.pbr_pipeline_legacy } else { &self.pbr_pipeline }
                    }
                }
            }
            None => {
                if legacy { &self.pbr_pipeline_legacy } else { &self.pbr_pipeline }
            }
        }
    }

    /// Recrea el Swapchain y sus framebuffers cuando la ventana nativa cambia de tamaño.
    pub fn resize(
        &mut self,
        context: &VulkanContext,
        width: u32,
        height: u32,
    ) -> Result<(), RendererError> {
        if width == 0 || height == 0 || (width == self.swapchain.extent.width && height == self.swapchain.extent.height) {
            return Ok(());
        }
        unsafe {
            crate::context::esperar_device_idle(&self.device, "resize de swapchain")?;
            for fb in self.swapchain_framebuffers.drain(..) {
                self.device.destroy_framebuffer(fb, None);
            }
            for semaphore in self.render_finished_semaphores.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
        }
        let old_swapchain = self.swapchain.swapchain;
        self.swapchain = SwapchainContext::new(
            &context.instance,
            self.device.clone(),
            crate::swapchain::SwapchainTarget {
                surface_loader: &context.surface_loader,
                surface: context.surface,
                physical_device: context.physical_device,
                width,
                height,
                old_swapchain: Some(old_swapchain),
            },
        )?;
        let semaphore_info = vk::SemaphoreCreateInfo::default();
        self.render_finished_semaphores = (0..self.swapchain.images.len())
            .map(|_| unsafe { self.device.create_semaphore(&semaphore_info, None) })
            .collect::<Result<Vec<_>, _>>()?;
        self.swapchain_framebuffers = create_swapchain_framebuffers(
            &self.device,
            self.swapchain_render_pass,
            &self.swapchain.image_views,
            self.swapchain.extent,
        )?;
        log::debug!(
            "Swapchain redimensionado exitosamente a {}x{}",
            width,
            height
        );
        Ok(())
    }

    /// Crea un DescriptorSet para la textura offscreen compatible con egui_ash_renderer (Scene View).
    pub fn create_offscreen_descriptor_set(
        &self,
    ) -> Result<(vk::DescriptorSetLayout, vk::DescriptorPool, vk::DescriptorSet), RendererError> {
        let layout = egui_ash_renderer::vulkan::create_vulkan_descriptor_set_layout(&self.device)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let pool = egui_ash_renderer::vulkan::create_vulkan_descriptor_pool(&self.device, 16)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let set = egui_ash_renderer::vulkan::create_vulkan_descriptor_set(
            &self.device,
            layout,
            pool,
            self.final_offscreen.color_view,
            self.final_offscreen.sampler,
        )
        .map_err(|e| RendererError::Descriptor(e.to_string()))?;

        Ok((layout, pool, set))
    }

    /// Igual que `create_offscreen_descriptor_set`, pero muestreando el
    /// preview del grafo (R5-C).
    pub fn create_graph_preview_descriptor_set(
        &self,
    ) -> Result<(vk::DescriptorSetLayout, vk::DescriptorPool, vk::DescriptorSet), RendererError> {
        let layout = egui_ash_renderer::vulkan::create_vulkan_descriptor_set_layout(&self.device)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let pool = egui_ash_renderer::vulkan::create_vulkan_descriptor_pool(&self.device, 16)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let set = egui_ash_renderer::vulkan::create_vulkan_descriptor_set(
            &self.device,
            layout,
            pool,
            self.graph_preview_offscreen.color_view,
            self.graph_preview_offscreen.sampler,
        )
        .map_err(|e| RendererError::Descriptor(e.to_string()))?;

        Ok((layout, pool, set))
    }

    /// ¿Existe ya el pipeline gemelo legacy del grafo `name` (con el
    /// prefijo `graph:` incluido)? (R5-C)
    pub fn has_graph_pipeline_legacy(&self, name: &str) -> bool {
        self.custom_pipelines_legacy.contains_key(name)
    }

    /// Crea un DescriptorSet para la textura de juego compatible con egui_ash_renderer (Game View).
    pub fn create_game_offscreen_descriptor_set(
        &self,
    ) -> Result<(vk::DescriptorSetLayout, vk::DescriptorPool, vk::DescriptorSet), RendererError> {
        let layout = egui_ash_renderer::vulkan::create_vulkan_descriptor_set_layout(&self.device)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let pool = egui_ash_renderer::vulkan::create_vulkan_descriptor_pool(&self.device, 16)
            .map_err(|e| RendererError::Descriptor(e.to_string()))?;
        let set = egui_ash_renderer::vulkan::create_vulkan_descriptor_set(
            &self.device,
            layout,
            pool,
            self.final_game_offscreen.color_view,
            self.final_game_offscreen.sampler,
        )
        .map_err(|e| RendererError::Descriptor(e.to_string()))?;

        Ok((layout, pool, set))
    }

    /// Renderiza ambas vistas (Scene View y Game View) de manera desacoplada e independiente en un solo comando de GPU.
    /// Vuelca los UBO del frame (globales de grafo, luces
    /// puntuales y sombras) a la memoria mapeada, con la GPU en
    /// reposo tras el fence. Devuelve los parámetros de sombra
    /// efectivos (con GLASS_SHADOWS=0 ya aplicados). Lo usan
    /// `render_views` y `render_portal_views`.
    fn upload_frame_ubos(&mut self) -> bool {
        unsafe {
        // Canal global de los grafos: con la GPU ya en reposo tras el
        // fence, el bloque UBO completo del frame se vuelca al buffer
        // mapeado (el mismo patrón de sincronización que los JointBuffer).
        std::ptr::copy_nonoverlapping(
            self.graph_globals.as_ptr() as *const u8,
            self.graph_globals_mapped,
            std::mem::size_of::<glass_core::globals::GraphGlobalsBlock>(),
        );

        // UBO de luces puntuales del frame (mismo patrón y momento).
        let pl_bytes = bytemuck::bytes_of(&self.point_lights);
        std::ptr::copy_nonoverlapping(
            pl_bytes.as_ptr(),
            self.point_lights_mapped,
            pl_bytes.len(),
        );
        self.registrar_ranura_luz(0, self.point_lights);

        // Ranuras por objeto pendientes de volcar.
        let pending = std::mem::take(&mut self.object_lights_pending);
        for (slot, ubo) in pending {
            let bytes = bytemuck::bytes_of(&ubo);
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.point_lights_mapped
                    .add((slot as u64 * self.point_lights_stride) as usize),
                bytes.len(),
            );
            self.registrar_ranura_luz(slot, ubo);
        }

        // UBO de sombras del frame (mismo patrón): la VP fijada por
        // la app y los parámetros, con el flag de actividad
        // combinado con el del renderer (GLASS_SHADOWS=0 lo apaga
        // aunque la app lo publique activo).
        // UBO de sombras del frame (CSM de 4 cascadas): las VP y los datos
        // por cascada publicados por la app, con el flag de actividad
        // combinado con el del renderer (GLASS_SHADOWS=0 lo apaga aunque
        // la app lo publique activo).
        let activa = self.volcar_ubo_sombra(
            &self.shadow,
            &self.shadow_cascades,
            self.shadow_distancia,
            self.shadow_activa,
            self.shadow_cam_dir,
        );
        // El juego de la vista de Escena, si el editor lo publicó:
        // mismo frame, otro ajuste (el de la cámara del editor).
        let activa_escena = match &self.shadow_scene {
            Some(res) => self.volcar_ubo_sombra(
                res,
                &self.shadow_cascades_scene,
                self.shadow_distancia_scene,
                self.shadow_activa_scene,
                self.shadow_cam_dir_scene,
            ),
            None => false,
        };
        self.sombras_escena_activas = activa_escena;
        activa
        }
    }

    /// Vuelca el UBO de sombras de UN juego de cascadas en su recurso
    /// y devuelve si su pase queda activo (la actividad publicada por
    /// la app combinada con el interruptor del renderer:
    /// GLASS_SHADOWS=0 lo apaga aunque la app lo publique activo).
    /// La niebla y el ambiente viajan en el mismo UBO pero son del
    /// frame, no de la vista: ambos juegos llevan los mismos valores.
    /// Lo que cambia por vista es el ajuste: VP, cortes, bias por
    /// cascada y la dirección de la cámara con la que el shader
    /// selecciona la cascada.
    fn volcar_ubo_sombra(
        &self,
        res: &crate::shadow::ShadowResources,
        cascadas: &[ShadowCascadeFrame; 4],
        distancia: f32,
        activa_pub: bool,
        cam_dir: [f32; 3],
    ) -> bool {
        let activa = activa_pub && self.shadows_enabled;
        let light_vp: [[f32; 16]; 4] = std::array::from_fn(|i| cascadas[i].vp);
        let inv_size = 1.0 / res.size as f32;
        let cascade_data: [[f32; 4]; 4] = std::array::from_fn(|i| {
            let c = cascadas[i];
            [inv_size, c.bias_normal, c.fin, c.radio]
        });
        res.write_ubo(&crate::shadow::ShadowUbo {
            light_vp,
            cascade_data,
            misc: [
                distancia,
                0.9 * distancia,
                if activa { 1.0 } else { 0.0 },
                crate::shadow::SHADOW_DEPTH_BIAS,
            ],
            cam_dir: [cam_dir[0], cam_dir[1], cam_dir[2], 0.0],
            fog_color_dist: self.fog_color_dist,
            fog_far_mode: self.fog_far_mode,
            ambient_sky: self.ambient_sky,
            ambient_equator: self.ambient_equator,
            ambient_ground: self.ambient_ground,
        });
        activa
    }

    /// Pase de profundidad del array de sombras: una capa por cascada, con
    /// los proyectores estáticos, con piel y de grafo. La VP de cada capa
    /// es la del juego de cascadas dado (`res` es su atlas y sus
    /// pipelines; `cascadas`, su ajuste): el de juego para la vista de
    /// Juego y los portales, el de escena para la vista de Escena.
    fn record_shadow_pass(
        &self,
        cmd: vk::CommandBuffer,
        casters: &ShadowCasters,
        active: bool,
        res: &crate::shadow::ShadowResources,
        cascadas: &[ShadowCascadeFrame; 4],
    ) {
        // Con el canal activo el pase se graba SIEMPRE, aunque no haya
        // proyectores: el begin limpia la capa a 1,0. Si se saltara, el
        // shader muestrearía profundidad vieja (o sin inicializar) y
        // aparecerían sombras fantasma o cortes rectos sin geometría.
        if active {
            for (layer, cascada) in cascadas.iter().enumerate() {
                let light_vp = cascada.vp;
                let frustum_capa = glass_core::math::Frustum::from_view_proj(&light_vp);
                unsafe { res.begin_pass_layer(&self.device, cmd, layer); }
                self.record_casters(cmd, casters, res, light_vp, &frustum_capa);
                unsafe { self.device.cmd_end_render_pass(cmd); }
            }
        }
    }

    /// Dibuja TODOS los proyectores del frame en el pase ya comenzado,
    /// con culling contra el frustum de la luz/cara/cascada.
    fn record_casters(
        &self,
        cmd: vk::CommandBuffer,
        casters: &ShadowCasters,
        res: &crate::shadow::ShadowResources,
        light_vp: [f32; 16],
        frustum_capa: &glass_core::math::Frustum,
    ) {
        unsafe {
                if !casters.statics.is_empty() {
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        res.depth_pipeline,
                    );
                    for (mesh, model, rangos, cotas) in casters.statics {
                        if !frustum_capa.intersects_aabb(cotas.0, cotas.1) { continue; }
                        let pc = MeshPushConstants {
                            mvp: glass_core::mat4_mul(light_vp, *model),
                            model: *model,
                            ..Default::default()
                        };
                        self.device.cmd_push_constants(
                            cmd,
                            res.depth_layout,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            bytemuck::bytes_of(&pc),
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                        self.device
                            .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                        match rangos {
                            Some(rs) => {
                                for (first, count) in rs {
                                    self.device.cmd_draw_indexed(cmd, *count, 1, *first, 0, 0);
                                }
                            }
                            None => {
                                self.device.cmd_draw_indexed(cmd, mesh.index_count, 1, 0, 0, 0);
                            }
                        }
                    }
                }
                // Proyectores PBR con recorte alfa: pipeline de
                // profundidad PBR + depth_clip.frag, enlazado una vez.
                if !casters.clipped_statics.is_empty() {
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pbr_depth_clip_pipeline.0,
                    );
                    for (mesh, model, tex_set, cutoff, rangos, cotas) in casters.clipped_statics {
                        if !frustum_capa.intersects_aabb(cotas.0, cotas.1) { continue; }
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.pbr_depth_clip_pipeline.1,
                            0,
                            &[*tex_set],
                            &[],
                        );
                        let pc = MeshPushConstants {
                            mvp: glass_core::mat4_mul(light_vp, *model),
                            model: *model,
                            material_params: [*cutoff, 0.0, 0.0, 0.0],
                            ..Default::default()
                        };
                        self.device.cmd_push_constants(
                            cmd,
                            self.pbr_depth_clip_pipeline.1,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            bytemuck::bytes_of(&pc),
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                        self.device
                            .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                        match rangos {
                            Some(rs) => {
                                for (first, count) in rs {
                                    self.device.cmd_draw_indexed(cmd, *count, 1, *first, 0, 0);
                                }
                            }
                            None => {
                                self.device.cmd_draw_indexed(cmd, mesh.index_count, 1, 0, 0, 0);
                            }
                        }
                    }
                }
                if !casters.skinned.is_empty() {
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        res.depth_skinned_pipeline,
                    );
                    for (mesh, model, joints_set, cotas) in casters.skinned {
                        if !frustum_capa.intersects_aabb(cotas.0, cotas.1) { continue; }
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            res.depth_skinned_layout,
                            1,
                            &[*joints_set],
                            &[],
                        );
                        let pc = MeshPushConstants {
                            mvp: glass_core::mat4_mul(light_vp, *model),
                            model: *model,
                            ..Default::default()
                        };
                        self.device.cmd_push_constants(
                            cmd,
                            res.depth_skinned_layout,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            bytemuck::bytes_of(&pc),
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                        self.device
                            .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                        self.device.cmd_draw_indexed(cmd, mesh.index_count, 1, 0, 0, 0);
                    }
                }
                if !casters.graph_statics.is_empty() {
                    // Proyectores de grafo (Fase 2S): profundidad con la
                    // etapa de vértices del grafo; la variante con
                    // recorte si la entidad trae umbral `alpha_clip` y
                    // el grafo tiene ese pipeline.
                    let mut bound_pipe: vk::Pipeline = vk::Pipeline::null();
                    for (mesh, model, graph, tex_set, alpha_clip, rangos, cotas) in casters.graph_statics {
                        if !frustum_capa.intersects_aabb(cotas.0, cotas.1) { continue; }
                        let elegido = match alpha_clip {
                            Some(_) => self
                                .graph_depth_clip_pipelines
                                .get(graph)
                                .or_else(|| self.graph_depth_pipelines.get(graph)),
                            None => self.graph_depth_pipelines.get(graph),
                        };
                        let Some((pipe, layout)) = elegido else { continue };
                        if bound_pipe != *pipe {
                            self.device.cmd_bind_pipeline(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                *pipe,
                            );
                            bound_pipe = *pipe;
                        }
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            *layout,
                            1,
                            &[self.graph_globals_set],
                            &[],
                        );
                        // R2: un grafo con fragmento de sombra sintetizado
                        // muestrea la textura base aunque el proyector no
                        // traiga el umbral `alpha_clip` legacy; sin set 0
                        // enlazado leería un descriptor sin escribir.
                        if alpha_clip.is_some()
                            || self.graph_shadow_sintetizado.contains(graph)
                        {
                            self.device.cmd_bind_descriptor_sets(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                *layout,
                                0,
                                &[*tex_set],
                                &[],
                            );
                        }
                        let pc = MeshPushConstants {
                            mvp: glass_core::mat4_mul(light_vp, *model),
                            model: *model,
                            material_params: [alpha_clip.unwrap_or(0.0), 0.0, 0.0, 0.0],
                            ..Default::default()
                        };
                        self.device.cmd_push_constants(
                            cmd,
                            *layout,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            bytemuck::bytes_of(&pc),
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                        self.device
                            .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                        // Pasada de medios (resto de C3): también los
                        // proyectores de grafo respetan el nivel LOD
                        // activo si la app pasa rangos.
                        match rangos {
                            Some(rs) => {
                                for (first, count) in rs {
                                    self.device.cmd_draw_indexed(cmd, *count, 1, *first, 0, 0);
                                }
                            }
                            None => {
                                self.device.cmd_draw_indexed(cmd, mesh.index_count, 1, 0, 0, 0);
                            }
                        }
                    }
                }
        }
    }

    /// Pases de profundidad de los cubos de las luces puntuales con
    /// sombra (Fase 2): por cada luz publicada (máx. 4) se renderizan
    /// las 6 caras de su cubo del atlas con los mismos pipelines de
    /// profundidad del sol y TODOS los proyectores del frame. Las caras
    /// se graban aunque no haya proyectores: el begin las limpia a 1,0
    /// y el shader nunca muestrea el atlas sin inicializar (antes, sin
    /// sol no había proyectores, el pase no se grababa y la luz puntual
    /// quedaba apagada o partida por un corte recto según la basura de
    /// memoria que hubiera en el atlas).
    fn record_point_shadow_passes(&self, cmd: vk::CommandBuffer, casters: &ShadowCasters) {
        for (slot, luz) in self.point_shadow_lights.iter().enumerate() {
            let vps = crate::shadow::point_shadow_face_vps(luz.pos, 0.1, luz.far);
            for (cara, vp) in vps.iter().enumerate() {
                let frustum_cara = glass_core::math::Frustum::from_view_proj(vp);
                unsafe { self.point_shadows.begin_face_pass(&self.device, cmd, slot * 6 + cara); }
                self.record_casters(cmd, casters, &self.shadow, *vp, &frustum_cara);
                unsafe {
                    self.device.cmd_end_render_pass(cmd);
                }
            }
        }
    }

    /// Sube la geometría de las líneas del editor (la rejilla de la
    /// vista de escena) y su view-proj. Espejo de `set_particle_frame`
    /// sin índices: buffer mapeado que crece por duplicación; la
    /// escritura es segura porque la app llama entre frames, con el
    /// fence del frame anterior ya esperado. Con `verts` vacío el
    /// contador queda a cero y el pase no dibuja nada.
    pub fn set_editor_grid_lines(&mut self, vp: [f32; 16], verts: &[EditorLineVertex]) {
        self.editor_grid_vp = vp;
        let device = self.device.clone();
        let allocator = self.allocator.clone();
        let buffers = &mut self.editor_line_buffers;
        // El contador solo se publica al final, tras la copia: si algo
        // falla a mitad, la rejilla no se dibuja este frame y el
        // crecimiento se reintenta en el siguiente.
        buffers.vertex_count = 0;
        if verts.is_empty() {
            return;
        }
        unsafe {
            if verts.len() > buffers.vertex_capacity {
                // Crecer: crear el buffer nuevo en variables locales y
                // confirmar el intercambio solo cuando está listo.
                let nueva_capacidad = verts.len().next_power_of_two().max(1024);
                let size = (nueva_capacidad * std::mem::size_of::<EditorLineVertex>()) as u64;
                let info = vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let mut nuevo: Option<(vk::Buffer, Allocation)> = None;
                if let Ok(buffer) = device.create_buffer(&info, None) {
                    let mem_reqs = device.get_buffer_memory_requirements(buffer);
                    let allocation = allocator.lock().unwrap().allocate(&AllocationCreateDesc {
                        name: "editor_line_vertices",
                        requirements: mem_reqs,
                        location: MemoryLocation::CpuToGpu,
                        linear: true,
                        allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                    });
                    match allocation {
                        Ok(allocation)
                            if device
                                .bind_buffer_memory(
                                    buffer,
                                    allocation.memory(),
                                    allocation.offset(),
                                )
                                .is_ok() =>
                        {
                            nuevo = Some((buffer, allocation));
                        }
                        Ok(allocation) => {
                            let _ = allocator.lock().unwrap().free(allocation);
                            device.destroy_buffer(buffer, None);
                        }
                        Err(_) => {
                            device.destroy_buffer(buffer, None);
                        }
                    }
                }
                match nuevo {
                    Some((buffer, allocation)) => {
                        if buffers.vertex_buffer != vk::Buffer::null() {
                            device.destroy_buffer(buffers.vertex_buffer, None);
                        }
                        if let Some(a) = buffers.vertex_allocation.take() {
                            let _ = allocator.lock().unwrap().free(a);
                        }
                        buffers.vertex_buffer = buffer;
                        buffers.vertex_allocation = Some(allocation);
                        buffers.vertex_capacity = nueva_capacidad;
                    }
                    None => return,
                }
            }
            if let Some(alloc) = &buffers.vertex_allocation {
                if let Some(ptr) = alloc.mapped_ptr() {
                    std::ptr::copy_nonoverlapping(
                        verts.as_ptr() as *const u8,
                        ptr.as_ptr() as *mut u8,
                        std::mem::size_of_val(verts),
                    );
                    buffers.vertex_count = verts.len() as u32;
                }
            }
        }
    }

    /// Graba UNA vista de la escena en un objetivo (Scene, Game o
    /// una vista de portal): pase de color+profundidad con las
    /// mallas, las superficies de portal y la piel. Extraído de
    /// `render_views` (bloque Portales) para no triplicar el
    /// bucle de dibujo; el comportamiento de Scene/Game es el de
    /// siempre.
    #[allow(clippy::too_many_arguments)]
    /// (Re)crea las SceneTextures de una vista si su extent o su formato
    /// de color difieren de los del offscreen activo. Se llama desde
    /// `render_views` (&mut self), nunca desde `record_view_pass` (&self).
    fn ensure_scene_textures(&mut self, es_escena: bool, extent: vk::Extent2D, color_format: vk::Format) {
        let recreate = {
            let slot = if es_escena { &self.scene_textures } else { &self.game_textures };
            match slot.as_ref() {
                Some(t) => {
                    t.extent.width != extent.width
                        || t.extent.height != extent.height
                        || t.color_format != color_format
                }
                None => true,
            }
        };
        if !recreate {
            return;
        }
        let mut allocator = self.allocator.lock().unwrap();
        let slot = if es_escena { &mut self.scene_textures } else { &mut self.game_textures };
        if let Some(mut old) = slot.take() {
            old.destroy(&mut allocator);
        }
        match SceneTextures::new(
            self.device.clone(),
            &mut allocator,
            self.scene_set4_layout,
            extent.width.max(1),
            extent.height.max(1),
            color_format,
        ) {
            Ok(t) => *slot = Some(t),
            Err(e) => log::error!("SceneTextures: no se pudo crear: {}", e),
        }
    }

    /// Layouts que R3 meterá en los pipeline layouts de grafo:
    /// (set 4 = color y profundidad de escena, set 5 = IBL).
    pub fn scene_set_layouts(&self) -> (vk::DescriptorSetLayout, vk::DescriptorSetLayout) {
        (self.scene_set4_layout, self.ibl_set_layout)
    }

    /// Corte en la frontera transparente (R2-D): cierra la pasada de vista,
    /// copia color y profundidad del offscreen a las texturas de escena y
    /// reanuda con el render pass de CARGA. Como máximo una vez por pasada.
    ///
    /// FRONTERA ANOTADA: los transparentes PBR integrados no disparan el
    /// corte en R2; la copia refleja opacos + lo ya dibujado hasta el primer
    /// transparente DE GRAFO. Se refinará en R3 si un nodo lo necesita.
    fn record_scene_cut(
        &self,
        cmd: vk::CommandBuffer,
        target: &OffscreenTarget,
        scene: &SceneTextures,
    ) {
        unsafe {
            self.device.cmd_end_render_pass(cmd);

            let copy_extent = vk::Extent3D {
                width: target.extent.width,
                height: target.extent.height,
                depth: 1,
            };
            let color_range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1);
            let depth_range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1);

            // 1. Offscreen -> TRANSFER_SRC; escena -> TRANSFER_DST.
            // El color del offscreen queda en SHADER_READ_ONLY_OPTIMAL (su
            // finalLayout) y la profundidad en
            // DEPTH_STENCIL_ATTACHMENT_OPTIMAL (finalLayout del depth).
            let preparar = [
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(target.color_image)
                    .subresource_range(color_range),
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .old_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
                    .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(target.depth_image)
                    .subresource_range(depth_range),
                // El contenido previo de la escena se descarta: se copia la
                // imagen entera, así que UNDEFINED como oldLayout es válido.
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::empty())
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(scene.color_image)
                    .subresource_range(color_range),
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::empty())
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(scene.depth_image)
                    .subresource_range(depth_range),
            ];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &preparar,
            );

            // 2. Copias (color y profundidad con aspect DEPTH).
            let color_copy = vk::ImageCopy::default()
                .src_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .dst_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .extent(copy_extent);
            self.device.cmd_copy_image(
                cmd,
                target.color_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                scene.color_image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[color_copy],
            );

            let depth_copy = vk::ImageCopy::default()
                .src_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .dst_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .extent(copy_extent);
            self.device.cmd_copy_image(
                cmd,
                target.depth_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                scene.depth_image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[depth_copy],
            );

            // 3. Layouts de destino: escena en SHADER_READ_ONLY_OPTIMAL (como
            // el set 4 declara) y offscreen otra vez en los initialLayout del
            // pass de carga.
            let terminar = [
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ)
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(scene.color_image)
                    .subresource_range(color_range),
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ)
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(scene.depth_image)
                    .subresource_range(depth_range),
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .dst_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                            | vk::AccessFlags::SHADER_READ,
                    )
                    .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(target.color_image)
                    .subresource_range(color_range),
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .dst_access_mask(
                        vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                            | vk::AccessFlags::SHADER_READ,
                    )
                    .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .new_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(target.depth_image)
                    .subresource_range(depth_range),
            ];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &terminar,
            );

            // 4. Reanudar la pasada con el pass de CARGA (load_op = LOAD).
            // Los clear values se pasan igual: con LOAD el driver los ignora.
            let clear_values = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.06, 0.09, 0.14, 1.0],
                    },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];
            let begin_load = vk::RenderPassBeginInfo::default()
                .render_pass(target.render_pass_load)
                .framebuffer(target.framebuffer_load)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: target.extent,
                })
                .clear_values(&clear_values);
            self.device.cmd_begin_render_pass(
                cmd,
                &begin_load,
                vk::SubpassContents::INLINE,
            );

            // begin_render_pass resetea el estado dinámico y los binds.
            let viewport = [vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: target.extent.width as f32,
                height: target.extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            }];
            self.device.cmd_set_viewport(cmd, 0, &viewport);

            let scissor = [vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: target.extent,
            }];
            self.device.cmd_set_scissor(cmd, 0, &scissor);

            scene.valid_this_frame.set(true);
        }
    }

    /// Dibuja grupos instanciados ya vencidos por cola de render.
    /// Unity dibuja opacos (cola <=2500) antes que transparentes y
    /// cada cola en orden: un grupo opaco NO puede esperar al final
    /// del bucle rígido, porque pintaría sobre transparentes ya
    /// dibujados (la retícula holográfica quedaba tapada por el
    /// entorno instanciado, que pasaba el depth test contra el
    /// cristal sin escritura de profundidad).
    #[allow(clippy::too_many_arguments)]
    fn draw_instanced_groups(
        &self,
        cmd: vk::CommandBuffer,
        plan: &ViewInstancing,
        groups: &[InstancedGroup],
        meshes: &[MeshDrawItem],
        legacy: bool,
        es_escena: bool,
    ) {
        unsafe {
        // Render instanciado: un draw por grupo con el
        // pipeline gemelo. Los sets se enlazan como en el
        // camino por ítem, con los layouts del pipeline
        // instanciado (idénticos a los del PBR).
        {
            let buffers = if es_escena {
                &self.instance_scene
            } else {
                &self.instance_game
            };
            if buffers.buffer != vk::Buffer::null() {
                let pipe = if legacy {
                    &self.pbr_pipeline_instanced_legacy
                } else {
                    &self.pbr_pipeline_instanced
                };
                self.device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipe.pipeline,
                );
                self.frame_pipeline_binds
                    .set(self.frame_pipeline_binds.get() + 1);
                for group in groups {
                    let (mesh, push_consts, tex_set, _shader, _range, props_set, light_slot, maps_set, _cola) =
                        &meshes[group.representative];
                    if *tex_set != vk::DescriptorSet::null()
                        && pipe.descriptor_set_layout.is_some()
                    {
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            pipe.layout,
                            0,
                            &[*tex_set],
                            &[],
                        );
                    }
                    self.bind_graph_globals(cmd, pipe, *props_set);
                    self.bind_shadow_set(cmd, pipe, es_escena);
                    self.bind_point_lights_set(cmd, pipe, *light_slot);
                    self.bind_lightmap_sets(cmd, pipe);
                    self.bind_ibl_set(cmd, pipe);
                    self.bind_scene_set(cmd, pipe, es_escena);
                    self.bind_material_maps_set(cmd, pipe, *maps_set);
                    {
                        let mut desc = 0u32;
                        if *tex_set != vk::DescriptorSet::null()
                            && pipe.descriptor_set_layout.is_some()
                        {
                            desc += 1;
                        }
                        if pipe.globals_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.shadow_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.point_lights_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.scene_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.material_maps_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.lm_set_layouts.is_some() {
                            desc += 2;
                        }
                        self.frame_descriptor_binds
                            .set(self.frame_descriptor_binds.get() + desc);
                    }
                    let push = InstancedPushConstants::from_item(plan.vp, push_consts);
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytemuck::bytes_of(&push),
                    );
                    self.device.cmd_bind_vertex_buffers(
                        cmd,
                        0,
                        &[mesh.vertex_buffer, buffers.buffer],
                        &[0, 0],
                    );
                    self.device.cmd_bind_index_buffer(
                        cmd,
                        mesh.index_buffer,
                        0,
                        vk::IndexType::UINT32,
                    );
                    self.device.cmd_draw_indexed(
                        cmd,
                        group.range.1,
                        group.count,
                        group.range.0,
                        0,
                        group.first_instance,
                    );
                    self.frame_draw_calls
                        .set(self.frame_draw_calls.get() + 1);
                }
            }
        }
        }
    }

    // Los parámetros son las listas de dibujo del frame de UNA vista y se
    // conservan sueltos a propósito: la firma incluye parámetros muertos
    // mantenidos para no tocar a los llamadores en esta fase, y agruparlos
    // sería un refactor aparte del bucle de render, no un arreglo de lint.
    #[allow(clippy::too_many_arguments)]
    fn record_view_pass(
        &self,
        cmd: vk::CommandBuffer,
        target: &OffscreenTarget,
        // Color de clear de ESTA vista (escena/portales: el heredado;
        // juego: el de su cámara si la app lo publicó).
        // `_fallback_triangle` queda de la extracción del bloque
        // Portales: el pase dibuja el triángulo de respaldo siempre
        // que no haya mallas.
        clear: [f32; 4],
        meshes: &[MeshDrawItem],
        skinned: &[SkinnedDrawItem],
        // Contorno de selección con piel (solo lo usa la vista de Escena).
        outline_skinned: &[SkinnedDrawItem],
        portal_draws: &[PortalDrawItem],
        // Quads de canvas (V7, P2b): la vista de Juego y, desde H4, la
        // de Escena traen su propia lista; las vistas de portal pasan &[].
        canvas_quads: &[CanvasQuadDrawItem],
        _legacy: bool,
        _fallback_triangle: bool,
        particle_vp: Option<([f32; 16], bool)>,
        es_escena: bool,
        // Plan de instanciado de la vista (render instanciado): los
        // ítems agrupados se saltan en el bucle por ítem y se dibujan
        // tras él, una draw por grupo. None = todo por ítem.
        instancing: Option<&ViewInstancing>,
        // Solo la vista de juego dibuja el skybox procedural v1.
        dibujar_skybox: bool,
        // Mallas con el flag wireframe de la vista: se dibujan al
        // final de las opacas con el pipeline de líneas (o rellenas
        // con su pipeline normal si el dispositivo no lo soporta).
        wireframe_meshes: &[MeshDrawItem],
    ) {
        unsafe {
            // Con post: el 3D va al objetivo HDR y los pipelines son
            // los de siempre; sin post: directo al LDR con los
            // gemelos legacy (ACES dentro del PBR). El objetivo lo
            // elige el llamante (Escena/Game/portal): pisarlo aquí
            // con `final_offscreen` dejaba Game legacy vacío porque
            // su pase se dibujaba en el objetivo de Escena.
            let legacy = !self.post_enabled;
            // R2-D (pez): la validez de las texturas de escena es por
            // frame; el corte de ESTA pasada la volverá a poner a true.
            {
                let vista = if es_escena { &self.scene_textures } else { &self.game_textures };
                if let Some(t) = vista {
                    t.valid_this_frame.set(false);
                }
            }
            let clear_values = [
                vk::ClearValue {
                    color: vk::ClearColorValue { float32: clear },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];

            let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                .render_pass(target.render_pass)
                .framebuffer(target.framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: target.extent,
                })
                .clear_values(&clear_values);

            self.device.cmd_begin_render_pass(
                cmd,
                &render_pass_begin_info,
                vk::SubpassContents::INLINE,
            );

            let viewport = [vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: target.extent.width as f32,
                height: target.extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            }];
            self.device.cmd_set_viewport(cmd, 0, &viewport);

            let scissor = [vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: target.extent,
            }];
            self.device.cmd_set_scissor(cmd, 0, &scissor);

            // Skybox procedural tras el clear y antes de las mallas:
            // triángulo de pantalla completa a z = 1, LESS_OR_EQUAL
            // sin escribir profundidad. Las mallas lo tapan; queda
            // solo donde no hay geometría, como el fondo de Unity.
            if dibujar_skybox {
                if let Some(sky) = self.game_skybox {
                    let pipe = if legacy {
                        &self.skybox_pipeline_legacy
                    } else {
                        &self.skybox_pipeline
                    };
                    let aspect = if target.extent.height > 0 {
                        target.extent.width as f32 / target.extent.height as f32
                    } else {
                        16.0 / 9.0
                    };
                    let push = SkyboxPushConstants {
                        right_tan: [sky.camera_right[0], sky.camera_right[1], sky.camera_right[2], sky.tan_half_fov],
                        up_aspect: [sky.camera_up[0], sky.camera_up[1], sky.camera_up[2], aspect],
                        fwd_exposure: [sky.camera_forward[0], sky.camera_forward[1], sky.camera_forward[2], sky.exposure],
                        sun_atmosphere: [sky.sun_dir[0], sky.sun_dir[1], sky.sun_dir[2], sky.atmosphere],
                        tint_sun_size: [sky.tint[0], sky.tint[1], sky.tint[2], sky.sun_size],
                        ground_converg: [sky.ground[0], sky.ground[1], sky.ground[2], sky.sun_convergence],
                        sun_color_disk: [sky.sun_color[0], sky.sun_color[1], sky.sun_color[2], sky.sun_disk as f32],
                        params: [if legacy { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                    };
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipe.pipeline,
                    );
                    self.frame_pipeline_binds
                        .set(self.frame_pipeline_binds.get() + 1);
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytemuck::bytes_of(&push),
                    );
                    self.device.cmd_draw(cmd, 3, 1, 0, 0);
                    self.frame_draw_calls.set(self.frame_draw_calls.get() + 1);
                }
            }

            if !meshes.is_empty() || !skinned.is_empty() || !portal_draws.is_empty() || !wireframe_meshes.is_empty() {
                // Texturas de escena de ESTA vista. En legacy (sin post) el
                // target es el offscreen final y su layout/uso difiere: no
                // se corta, la pasada queda exactamente como hoy.
                let scene_tex: Option<&SceneTextures> = if legacy {
                    None
                } else if es_escena {
                    self.scene_textures.as_ref()
                } else {
                    self.game_textures.as_ref()
                };
                let mut cut_done = false;

                // El pipeline se enlaza por lote: PBR por defecto o el
                // material de grafo que pida la entidad.
                let mut bound: *const GraphicsPipeline = std::ptr::null();
                // Piel intercalada por cola de render (orden Unity):
                // la lente de la mira (1995) escribe el stencil antes
                // de que el arma con piel (2000, NotEqual) se dibuje.
                let mut piel_pendiente = 0usize;
                let mut inst_pendiente = 0usize;
                for (idx, (mesh, push_consts, tex_set, shader_name, range, props_set, light_slot, maps_set, cola)) in
                    meshes.iter().enumerate()
                {
                    while piel_pendiente < skinned.len() && skinned[piel_pendiente].8 < *cola {
                        self.draw_skinned(cmd, &skinned[piel_pendiente..piel_pendiente + 1], legacy, es_escena);
                        piel_pendiente += 1;
                        bound = std::ptr::null();
                    }
                    if std::env::var_os("GLASS_QUEUE_LOG").is_some() && *cola >= 2900 && !es_escena {
                        static CUENTA_Q: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                        let nq = CUENTA_Q.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if nq < 400 {
                            log::info!("QUEUE_LOG n={} idx={} cola={} shader={:?} rango={:?} color={:?} mesh_v={} mesh_i={} piel_pendiente={}/{} legacy={}",
                                nq, idx, cola, shader_name, range, push_consts.object_color,
                                mesh.vertex_count, mesh.index_count, piel_pendiente, skinned.len(), legacy);
                        }
                    }
                    // Grupos instanciados vencidos por cola: se
                    // dibujan ANTES que este ítem (un opaco agrupado
                    // tras los transparentes taparía, p. ej., la
                    // retícula de una mira holográfica).
                    if let Some(plan) = instancing {
                        let desde = inst_pendiente;
                        while inst_pendiente < plan.groups.len()
                            && meshes[plan.groups[inst_pendiente].representative].8 < *cola
                        {
                            inst_pendiente += 1;
                        }
                        if inst_pendiente > desde {
                            self.draw_instanced_groups(cmd, plan, &plan.groups[desde..inst_pendiente], meshes, legacy, es_escena);
                            bound = std::ptr::null();
                        }
                    }
                    // Ítem agrupado: lo dibuja su grupo instanciado
                    // cuando venza su cola.
                    if let Some(plan) = instancing {
                        if plan.grouped[idx] {
                            continue;
                        }
                    }

                    // Corte en la frontera transparente (R2-D), UNA sola vez
                    // por pasada de vista: cierra el pass, copia color y
                    // profundidad a las texturas de escena y reanuda con el
                    // pass de CARGA. Disparan los pipelines de grafo cuya
                    // mezcla no es Opaque y los contornos (nombre outline:*).
                    //
                    // FRONTERA ANOTADA: los transparentes PBR integrados no
                    // disparan el corte en R2; la copia refleja opacos + lo
                    // ya dibujado hasta el primer transparente DE GRAFO. Se
                    // refinará en R3 si un nodo lo necesita.
                    let dispara_corte = shader_name.as_deref().is_some_and(|n| {
                        self.graph_transparent_names.contains(n) || n.starts_with("outline:")
                    });
                    if !cut_done && dispara_corte {
                        if let Some(scene) = scene_tex {
                            self.record_scene_cut(cmd, target, scene);
                            // begin_render_pass invalida el pipeline enlazado.
                            bound = std::ptr::null();
                            cut_done = true;
                        }
                    }


                    let pipe = self.pipeline_for(shader_name, legacy);
                    if !std::ptr::eq(bound, pipe) {
                        self.device.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            pipe.pipeline,
                        );
                        bound = pipe;
                        self.frame_pipeline_binds
                            .set(self.frame_pipeline_binds.get() + 1);
                    }
                    // El set 0 solo se enlaza si el pipeline del lote lo
                    // declara: los pipelines de contorno (selección y
                    // toon) tienen layout SIN sets — su shader solo lee
                    // push constants — y enlazarles el set de texturas
                    // del modelo es UB que mata el driver (Bug I:
                    // 0xc0000005 al soltar un modelo y dibujar su
                    // contorno de selección). Es la misma guarda que
                    // ya usan los sets 2/3/4/5/6 en este bucle.
                    if *tex_set != vk::DescriptorSet::null() && pipe.descriptor_set_layout.is_some() {
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            pipe.layout,
                            0,
                            &[*tex_set],
                            &[],
                        );
                    }
                    self.bind_graph_globals(cmd, pipe, *props_set);
                    self.bind_shadow_set(cmd, pipe, es_escena);
                    self.bind_point_lights_set(cmd, pipe, *light_slot);
                    self.bind_lightmap_sets(cmd, pipe);
            self.bind_ibl_set(cmd, pipe);
                    self.bind_scene_set(cmd, pipe, es_escena);
                    self.bind_material_maps_set(cmd, pipe, *maps_set);

                    {
                        let mut desc = 0u32;
                        if *tex_set != vk::DescriptorSet::null() && pipe.descriptor_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.globals_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.shadow_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.point_lights_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.scene_set_layout.is_some() {
                            desc += 1;
                        }
                        if pipe.lm_set_layouts.is_some() {
                            desc += 2;
                        }
                        if pipe.material_maps_set_layout.is_some() {
                            desc += 1;
                        }
                        self.frame_descriptor_binds
                            .set(self.frame_descriptor_binds.get() + desc);
                    }
                    let push_bytes = bytemuck::bytes_of(push_consts);
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        push_bytes,
                    );

                    self.device
                        .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                    self.device
                        .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                    // Rango de índices del lote: (0, total) para mallas
                    // enteras; un subrango por primitiva en modelos
                    // glTF con varios materiales.
                    self.device
                        .cmd_draw_indexed(cmd, range.1, 1, range.0, 0, 0);
                    self.frame_draw_calls
                        .set(self.frame_draw_calls.get() + 1);
                }
                while piel_pendiente < skinned.len() && skinned[piel_pendiente].8 <= 2000 {
                    self.draw_skinned(cmd, &skinned[piel_pendiente..piel_pendiente + 1], legacy, es_escena);
                    piel_pendiente += 1;
                }
                if let Some(plan) = instancing {
                    self.draw_instanced_groups(cmd, plan, &plan.groups[inst_pendiente..], meshes, legacy, es_escena);
                }
                if !portal_draws.is_empty() {
                    let pipe = if legacy {
                        &self.portal_pipeline_legacy
                    } else {
                        &self.portal_pipeline
                    };
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipe.pipeline,
                    );
                    for d in portal_draws {
                        let set = self.portal_sets[d.texture_index.min(1)];
                        self.device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            pipe.layout,
                            4,
                            &[set],
                            &[],
                        );
                        self.device.cmd_push_constants(
                            cmd,
                            pipe.layout,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            bytemuck::bytes_of(&d.push),
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[d.mesh.vertex_buffer], &[0]);
                        self.device.cmd_bind_index_buffer(
                            cmd,
                            d.mesh.index_buffer,
                            0,
                            vk::IndexType::UINT32,
                        );
                        self.device
                            .cmd_draw_indexed(cmd, d.range.1, 1, d.range.0, 0, 0);
                    }
                }
                // Mallas con el flag wireframe: tras las opacas, con
                // el pipeline de líneas (POLYGON_MODE_LINE) y el
                // color propio de cada malla. Sin el pipeline (el
                // dispositivo no soporta fillModeNonSolid) cada ítem
                // se dibuja relleno con su pipeline normal: el flag
                // se degrada, no desaparece la malla.
                if !wireframe_meshes.is_empty() {
                    let pipe_linea = if legacy {
                        self.mesh_wireframe_pipeline_legacy.as_ref()
                    } else {
                        self.mesh_wireframe_pipeline.as_ref()
                    };
                    let mut bound_wf: *const GraphicsPipeline = std::ptr::null();
                    for (mesh, push_consts, tex_set, shader_name, range, props_set, light_slot, maps_set, _cola) in wireframe_meshes.iter() {
                        let pipe = match pipe_linea {
                            Some(p) => p,
                            None => self.pipeline_for(shader_name, legacy),
                        };
                        if !std::ptr::eq(bound_wf, pipe) {
                            self.device.cmd_bind_pipeline(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                pipe.pipeline,
                            );
                            bound_wf = pipe;
                            self.frame_pipeline_binds
                                .set(self.frame_pipeline_binds.get() + 1);
                        }
                        if *tex_set != vk::DescriptorSet::null() && pipe.descriptor_set_layout.is_some() {
                            self.device.cmd_bind_descriptor_sets(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                pipe.layout,
                                0,
                                &[*tex_set],
                                &[],
                            );
                        }
                        self.bind_graph_globals(cmd, pipe, *props_set);
                        self.bind_shadow_set(cmd, pipe, es_escena);
                        self.bind_point_lights_set(cmd, pipe, *light_slot);
                        self.bind_lightmap_sets(cmd, pipe);
                        self.bind_ibl_set(cmd, pipe);
                        self.bind_scene_set(cmd, pipe, es_escena);
                        self.bind_material_maps_set(cmd, pipe, *maps_set);
                        let push_bytes = bytemuck::bytes_of(push_consts);
                        self.device.cmd_push_constants(
                            cmd,
                            pipe.layout,
                            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                            0,
                            push_bytes,
                        );
                        self.device
                            .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
                        self.device
                            .cmd_bind_index_buffer(cmd, mesh.index_buffer, 0, vk::IndexType::UINT32);
                        self.device
                            .cmd_draw_indexed(cmd, range.1, 1, range.0, 0, 0);
                        self.frame_draw_calls
                            .set(self.frame_draw_calls.get() + 1);
                    }
                }
                if piel_pendiente < skinned.len() {
                    self.draw_skinned(cmd, &skinned[piel_pendiente..], legacy, es_escena);
                }
                // Contorno de selección con piel: tras las pieles, solo
                // en la vista de Escena.
                if es_escena && !outline_skinned.is_empty() {
                    self.draw_skinned_outline(cmd, outline_skinned, legacy);
                }
            }
            // Quads de canvas (V7, P2b): tras las mallas y los portales,
            // dentro del mismo pase 3D para que el test de profundidad
            // contra la escena tape el canvas donde un modelo esté
            // delante. Fuera de la guarda de mallas/portales/piel:
            // un canvas en una escena vacía también debe pintarse.
            // La vista de Escena nunca trae quads (la UI runtime no
            // se muestra en la vista de Escena, como el Overlay).
            if !canvas_quads.is_empty() {
                let pipe = if legacy {
                    &self.canvas_quad_pipeline_legacy
                } else {
                    &self.canvas_quad_pipeline
                };
                self.device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipe.pipeline,
                );
                for d in canvas_quads {
                    self.device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipe.layout,
                        4,
                        &[d.set],
                        &[],
                    );
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytemuck::bytes_of(&d.push),
                    );
                    self.device
                        .cmd_bind_vertex_buffers(cmd, 0, &[d.vertex_buffer], &[0]);
                    self.device.cmd_bind_index_buffer(
                        cmd,
                        d.index_buffer,
                        0,
                        vk::IndexType::UINT32,
                    );
                    self.device
                        .cmd_draw_indexed(cmd, d.range.1, 1, d.range.0, 0, 0);
                }
            }
            // Sin mallas no se dibuja nada: el triángulo de respaldo
            // (el «hello triangle» de los primeros hitos) aparecía como
            // un triángulo gigante en cualquier vista sin mallas
            // (escena vacía, solo cámaras/luces) — defecto reportado
            // por el probador y eliminado aquí de raíz.

            // Partículas (Fase 8P): al final del pase, tras las
            // mallas, con su pipeline transparente. La geometría
            // la subió la app con set_particle_frame y el VP es el
            // de ESTA vista.
            if let Some((vp, is_game)) = particle_vp {
                let buffers = if is_game {
                    &self.particle_game
                } else {
                    &self.particle_scene
                };
                if buffers.index_count > 0 && buffers.vertex_buffer != vk::Buffer::null() {
                    let pipe = if legacy {
                        &self.particle_pipeline_legacy
                    } else {
                        &self.particle_pipeline
                    };
                    let push = MeshPushConstants::new(vp);
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipe.pipeline,
                    );
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytemuck::bytes_of(&push),
                    );
                    self.device
                        .cmd_bind_vertex_buffers(cmd, 0, &[buffers.vertex_buffer], &[0]);
                    self.device.cmd_bind_index_buffer(
                        cmd,
                        buffers.index_buffer,
                        0,
                        vk::IndexType::UINT32,
                    );
                    self.device
                        .cmd_draw_indexed(cmd, buffers.index_count, 1, 0, 0, 0);
                    self.particle_draws.set(self.particle_draws.get() + 1);
                }
            }

            // Rejilla del editor: solo en la vista de escena, al final
            // del pase y con depth test (sin escribir profundidad):
            // los modelos la tapan, como en Unity. La geometría la
            // subió la app con set_editor_grid_lines.
            if es_escena {
                let lineas = &self.editor_line_buffers;
                if lineas.vertex_count > 0 && lineas.vertex_buffer != vk::Buffer::null() {
                    let pipe = if legacy {
                        &self.editor_line_pipeline_legacy
                    } else {
                        &self.editor_line_pipeline
                    };
                    let push = MeshPushConstants::new(self.editor_grid_vp);
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipe.pipeline,
                    );
                    self.device.cmd_push_constants(
                        cmd,
                        pipe.layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytemuck::bytes_of(&push),
                    );
                    self.device
                        .cmd_bind_vertex_buffers(cmd, 0, &[lineas.vertex_buffer], &[0]);
                    self.device.cmd_draw(cmd, lineas.vertex_count, 1, 0, 0);
                }
            }

            self.device.cmd_end_render_pass(cmd);
        }
    }


    /// Sube la geometría de partículas de una vista (Fase 8P):
    /// buffers mapeados que crecen por duplicación; la escritura
    /// es segura porque la app llama entre frames, con el fence
    /// del frame anterior ya esperado.
    pub fn set_particle_frame(
        &mut self,
        game: bool,
        verts: &[ParticleVertex],
        indices: &[u32],
    ) {
        let device = self.device.clone();
        let allocator = self.allocator.clone();
        let buffers = if game {
            &mut self.particle_game
        } else {
            &mut self.particle_scene
        };
        buffers.index_count = indices.len() as u32;
        if verts.is_empty() || indices.is_empty() {
            return;
        }
        unsafe {
            if verts.len() > buffers.vertex_capacity || indices.len() > buffers.index_capacity {
                // Crecer: destruir lo viejo y crear con el doble.
                if buffers.vertex_buffer != vk::Buffer::null() {
                    device.destroy_buffer(buffers.vertex_buffer, None);
                }
                if buffers.index_buffer != vk::Buffer::null() {
                    device.destroy_buffer(buffers.index_buffer, None);
                }
                let mut alloc = allocator.lock().unwrap();
                if let Some(a) = buffers.vertex_allocation.take() {
                    let _ = alloc.free(a);
                }
                if let Some(a) = buffers.index_allocation.take() {
                    let _ = alloc.free(a);
                }
                buffers.vertex_capacity = verts.len().next_power_of_two().max(1024);
                buffers.index_capacity = indices.len().next_power_of_two().max(1536);
                let mut mk = |size: u64,
                          usage: vk::BufferUsageFlags,
                          nombre: &'static str|
                 -> Option<(vk::Buffer, Allocation)> {
                    let info = vk::BufferCreateInfo::default()
                        .size(size)
                        .usage(usage)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE);
                    let buffer = device.create_buffer(&info, None).ok()?;
                    let mem_reqs = device.get_buffer_memory_requirements(buffer);
                    let allocation = alloc
                        .allocate(&AllocationCreateDesc {
                            name: nombre,
                            requirements: mem_reqs,
                            location: MemoryLocation::CpuToGpu,
                            linear: true,
                            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                        })
                        .ok()?;
                    device
                        .bind_buffer_memory(buffer, allocation.memory(), allocation.offset())
                        .ok()?;
                    Some((buffer, allocation))
                };
                if let Some((b, a)) = mk(
                    (buffers.vertex_capacity * std::mem::size_of::<ParticleVertex>()) as u64,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                    "particles_vertices",
                ) {
                    buffers.vertex_buffer = b;
                    buffers.vertex_allocation = Some(a);
                }
                if let Some((b, a)) = mk(
                    (buffers.index_capacity * std::mem::size_of::<u32>()) as u64,
                    vk::BufferUsageFlags::INDEX_BUFFER,
                    "particles_indices",
                ) {
                    buffers.index_buffer = b;
                    buffers.index_allocation = Some(a);
                }
            }
            if let Some(alloc) = &buffers.vertex_allocation {
                if let Some(ptr) = alloc.mapped_ptr() {
                    std::ptr::copy_nonoverlapping(
                        verts.as_ptr() as *const u8,
                        ptr.as_ptr() as *mut u8,
                        std::mem::size_of_val(verts),
                    );
                }
            }
            if let Some(alloc) = &buffers.index_allocation {
                if let Some(ptr) = alloc.mapped_ptr() {
                    std::ptr::copy_nonoverlapping(
                        indices.as_ptr() as *const u8,
                        ptr.as_ptr() as *mut u8,
                        std::mem::size_of_val(indices),
                    );
                }
            }
        }
    }

    /// Sube las instancias de una vista (`game` = vista de juego) al buffer
    /// mapeado. Si no caben, recrea el buffer con la siguiente potencia de
    /// dos (mínimo 1024 instancias), como `set_particle_frame`.
    pub fn set_instance_frame(&mut self, game: bool, instances: &[InstanceData]) {
        let device = self.device.clone();
        let allocator = self.allocator.clone();
        let buffers = if game {
            &mut self.instance_game
        } else {
            &mut self.instance_scene
        };
        if instances.is_empty() {
            return;
        }
        unsafe {
            if instances.len() > buffers.capacity {
                // Crecer: destruir lo viejo y crear con la nueva capacidad.
                if buffers.buffer != vk::Buffer::null() {
                    device.destroy_buffer(buffers.buffer, None);
                    buffers.buffer = vk::Buffer::null();
                }
                let mut alloc = allocator.lock().unwrap();
                if let Some(a) = buffers.allocation.take() {
                    let _ = alloc.free(a);
                }
                // Si la creación falla, el buffer queda nulo y la capacidad
                // a 0: nada que destruir dos veces y se reintenta el frame
                // siguiente.
                buffers.capacity = 0;
                let capacity = instances.len().next_power_of_two().max(1024);
                let info = vk::BufferCreateInfo::default()
                    .size((capacity * std::mem::size_of::<InstanceData>()) as u64)
                    .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let Ok(buffer) = device.create_buffer(&info, None) else {
                    return;
                };
                let mem_reqs = device.get_buffer_memory_requirements(buffer);
                let allocation = match alloc.allocate(&AllocationCreateDesc {
                    name: "instances",
                    requirements: mem_reqs,
                    location: MemoryLocation::CpuToGpu,
                    linear: true,
                    allocation_scheme: AllocationScheme::GpuAllocatorManaged,
                }) {
                    Ok(a) => a,
                    Err(_) => {
                        device.destroy_buffer(buffer, None);
                        return;
                    }
                };
                if device
                    .bind_buffer_memory(buffer, allocation.memory(), allocation.offset())
                    .is_err()
                {
                    device.destroy_buffer(buffer, None);
                    let _ = alloc.free(allocation);
                    return;
                }
                buffers.buffer = buffer;
                buffers.allocation = Some(allocation);
                buffers.capacity = capacity;
            }
            if let Some(alloc) = &buffers.allocation {
                if let Some(ptr) = alloc.mapped_ptr() {
                    std::ptr::copy_nonoverlapping(
                        instances.as_ptr() as *const u8,
                        ptr.as_ptr() as *mut u8,
                        std::mem::size_of_val(instances),
                    );
                }
            }
        }
    }

    /// Draws de partículas del último render_views.
    pub fn particle_draws_last_frame(&self) -> u32 {
        self.particle_draws.get()
    }

    pub fn render_views(
        &mut self,
        queue: vk::Queue,
        draws: FrameDraws<'_>,
    ) -> Result<(), RendererError> {
        let FrameDraws {
            scene_visible,
            game_visible,
            scene_meshes,
            game_meshes,
            scene_skinned,
            game_skinned,
            scene_outline_skinned,
            shadow_casters,
            scene_portal_draws,
            game_portal_draws,
            game_canvas_quads,
            scene_canvas_quads,
            particle_vps,
            scene_wireframe,
            game_wireframe,
        } = draws;
        unsafe {
            // Fence de frame (serie): al tope se propaga SIN resetear;
            // el frame se salta y la siguiente espera recoge el fence
            // cuando la GPU termine. Resetear a ciegas permitiría
            // regrabar el command buffer aún en uso.
            crate::context::esperar_fence(&self.device, self.fence, "render_views")?;
            self.device.reset_fences(&[self.fence])?;
            // Contadores de enlaces del frame (Fase 2S, S6).
            self.frame_pipeline_binds.set(0);
            self.particle_draws.set(0);
            self.frame_descriptor_binds.set(0);
            self.frame_draw_calls.set(0);

            // Lectura de la query del frame anterior: el fence ya garantizó
            // que ese trabajo terminó, así que WAIT no bloquea. La telemetría
            // nunca rompe el render: un error del driver descarta la medición.
            if self.timestamp_pending {
                self.timestamp_pending = false;
                if self.timestamp_pool != vk::QueryPool::null() {
                    let mut ticks = [0u64; 2];
                    let flags = vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT;
                    match self.device.get_query_pool_results(self.timestamp_pool, 0, &mut ticks, flags) {
                        Ok(()) => {
                            let delta_ticks = ticks[1].saturating_sub(ticks[0]);
                            self.gpu_render_us = Some(
                                (delta_ticks as f64 * self.timestamp_period as f64 / 1000.0).round() as u64,
                            );
                        }
                        Err(err) => {
                            log::warn!("Fallo leyendo la query de timestamps GPU: {:?}", err);
                        }
                    }
                }
            }

            let sombras_activas = self.upload_frame_ubos();

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            // Reset del pool y timestamp inicial (TOP_OF_PIPE) del pase.
            if self.timestamp_pool != vk::QueryPool::null() {
                self.device.cmd_reset_query_pool(cmd, self.timestamp_pool, 0, 2);
                self.device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, self.timestamp_pool, 0);
            }

            // --------------------------------------------------------------------
            // 0. Pase de profundidad del mapa de sombras (antes de las
            // vistas: el PBR lo muestrea en ambas). Sin proyectores o
            // con el efecto apagado no se graba.
            // --------------------------------------------------------------------
            // Atlas de sombras: inicializar layouts una vez aunque
            // no haya proyectores/luces (se muestrean siempre).
                self.shadow.asegurar_atlas_inicializado(&self.device, cmd);
                if let Some(res) = &self.shadow_scene {
                    res.asegurar_atlas_inicializado(&self.device, cmd);
                }
                self.point_shadows.asegurar_atlas_inicializado(&self.device, cmd);
            if let Some(casters) = shadow_casters {
                if game_visible {
                    self.record_shadow_pass(cmd, casters, sombras_activas, &self.shadow, &self.shadow_cascades);
                }
                // El pase del ajuste de Escena, en su propio atlas:
                // cada vista muestrea el mapa calculado contra SU
                // cámara (defecto de la sombra de Víctor).
                if scene_visible {
                    if let Some(res) = &self.shadow_scene {
                        let activas_escena = self.sombras_escena_activas;
                        self.record_shadow_pass(cmd, casters, activas_escena, res, &self.shadow_cascades_scene);
                    }
                }
                if scene_visible || game_visible {
                    self.record_point_shadow_passes(cmd, casters);
                }
            }

            // --------------------------------------------------------------------
            // 1. Pass para Scene View (Cámara libre de Edición con Gizmos)
            // --------------------------------------------------------------------
            if scene_visible {
                let legacy = !self.post_enabled;
                // Render instanciado: plan de la vista y subida del
                // buffer de instancias antes de grabar el pase (la
                // subida es &mut: va antes de tomar el objetivo).
                let scene_instancing = {
                    let canon = self.canonical_slot_map();
                    plan_instancing(scene_meshes, canon)
                };
                if let Some(plan) = &scene_instancing {
                    self.set_instance_frame(false, &plan.instances);
                }
                if !legacy {
                    self.ensure_scene_textures(true, self.offscreen.extent, self.offscreen.color_format);
                }
                let scene_target = if legacy { &self.final_offscreen } else { &self.offscreen };
                self.record_view_pass(
                    cmd,
                    scene_target,
                    [0.06, 0.09, 0.14, 1.0],
                    scene_meshes,
                    scene_skinned,
                    scene_outline_skinned,
                    scene_portal_draws,
                    scene_canvas_quads.unwrap_or(&[]),
                    legacy,
                    true,
                    particle_vps.map(|(vp, _)| (vp, false)),
                    true,
                    scene_instancing.as_ref(),
                    false,
                    scene_wireframe,
                );
            }

            // --------------------------------------------------------------------
            // 2. Pass para Game View (Cámara activa Main Camera del juego)
            // --------------------------------------------------------------------
            if game_visible {
                let legacy = !self.post_enabled;
                let game_slice = game_meshes.unwrap_or(&[]);
                let game_instancing = {
                    let canon = self.canonical_slot_map();
                    plan_instancing(game_slice, canon)
                };
                if let Some(plan) = &game_instancing {
                    self.set_instance_frame(true, &plan.instances);
                }
                if !legacy {
                    self.ensure_scene_textures(false, self.game_offscreen.extent, self.game_offscreen.color_format);
                }
                let game_target = if legacy { &self.final_game_offscreen } else { &self.game_offscreen };
                self.record_view_pass(
                    cmd,
                    game_target,
                    // Sin cámara con background publicado, el fondo
                    // heredado exacto de siempre.
                    self.game_clear.unwrap_or([0.06, 0.09, 0.14, 1.0]),
                    game_slice,
                    game_skinned.unwrap_or(&[]),
                    &[],
                    game_portal_draws.unwrap_or(&[]),
                    game_canvas_quads.unwrap_or(&[]),
                    legacy,
                    false,
                    particle_vps.map(|(_, vp)| (vp, true)),
                    false,
                    game_instancing.as_ref(),
                    true,
                    game_wireframe.unwrap_or(&[]),
                );
            }

            // Timestamp final del pase principal (BOTTOM_OF_PIPE).
            if self.timestamp_pool != vk::QueryPool::null() {
                self.device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, self.timestamp_pool, 1);
            }

            self.device.end_command_buffer(cmd)?;

            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];

            self.device.queue_submit(queue, &submit_info, self.fence)?;
            // El trabajo quedó en vuelo: su query se lee al inicio del
            // próximo render_views, tras esperar este mismo fence.
            if self.timestamp_pool != vk::QueryPool::null() {
                self.timestamp_pending = true;
            }
        }

        Ok(())
    }

    /// Renderiza las dos vistas de portal (bloque Portales):
    /// la escena desde las cámaras virtuales de cada portal de
    /// la pareja, a `portal_targets`. Sin post y SIN superficies
    /// de portal dentro (recursión 0 en v1: un portal no se ve a
    /// sí mismo ni al otro en su propia vista). Debe llamarse
    /// ANTES de `render_views`, que muestrea estas texturas; la
    /// disciplina de fence es la misma (serie por frame).
    pub fn render_portal_views(
        &mut self,
        queue: vk::Queue,
        view_a: (&[MeshDrawItem], &[SkinnedDrawItem]),
        view_b: (&[MeshDrawItem], &[SkinnedDrawItem]),
        shadow_casters: Option<&ShadowCasters<'_>>,
    ) -> Result<(), RendererError> {
        unsafe {
            // Fence de frame compartido con render_views: propagar sin
            // resetear al tope; las vistas de portal de este frame se
            // saltan y el fence queda para la siguiente espera.
            crate::context::esperar_fence(&self.device, self.fence, "render_portal_views")?;
            self.device.reset_fences(&[self.fence])?;
            let sombras_activas = self.upload_frame_ubos();

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            if let Some(casters) = shadow_casters {
                self.record_shadow_pass(cmd, casters, sombras_activas, &self.shadow, &self.shadow_cascades);
            }

            let clear = [0.06, 0.09, 0.14, 1.0];
            // Se clona la referencia al objetivo para no pelear
            // con el préstamo de &self de record_view_pass.
            let target_a = &self.portal_targets[0];
            self.record_view_pass(cmd, target_a, clear, view_a.0, view_a.1, &[], &[], &[], false, false, None, false, None, false, &[]);
            let target_b = &self.portal_targets[1];
            self.record_view_pass(cmd, target_b, clear, view_b.0, view_b.1, &[], &[], &[], false, false, None, false, None, false, &[]);

            self.device.end_command_buffer(cmd)?;
            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }
        Ok(())
    }

    /// Renderiza múltiples mallas 3D a la textura offscreen desacoplada (Scene View)
    /// LIMITACIÓN CONOCIDA (deuda declarada, no silenciosa):
    /// este camino sólo empaqueta el MVP. `model` queda en identidad,
    /// `camera_pos` en cero y `light_dir`/`light_color`/`material_params`
    /// en sus valores por defecto, así que el shader PBR recibe una cámara
    /// en el origen y sin luz. Sirve para el blit de standalone y para
    /// pruebas de humo del pipeline, pero NO para capturar el viewport con
    /// iluminación correcta. La ruta del editor usa `render_frame` con
    /// push constants completos.
    pub fn render_offscreen_scene(
        &mut self,
        queue: vk::Queue,
        meshes: &[(&GpuMesh, [f32; 16])],
    ) -> Result<(), RendererError> {
        let pc_list: Vec<MeshDrawItem> = meshes
            .iter()
            .map(|(m, mvp)| (*m, MeshPushConstants::new(*mvp), self.fallback_set, None, (0, m.index_count), None, 0, vk::DescriptorSet::null(), 2000))
            .collect();
        self.render_views(queue, FrameDraws {
            scene_visible: true,
            game_visible: false,
            scene_meshes: &pc_list,
            game_meshes: None,
            scene_skinned: &[],
            game_skinned: None,
            scene_outline_skinned: &[],
            shadow_casters: None,
            scene_portal_draws: &[],
            game_portal_draws: None,
            game_canvas_quads: None,
            scene_canvas_quads: None,
            particle_vps: None,
            scene_wireframe: &[],
            game_wireframe: None,
        })
    }

    /// Renderiza la escena 3D a la textura offscreen desacoplada (con soporte opcional de malla 3D indexada)
    pub fn render_offscreen_mesh(
        &mut self,
        queue: vk::Queue,
        mesh_data: Option<(&GpuMesh, [f32; 16])>,
    ) -> Result<(), RendererError> {
        match mesh_data {
            Some(data) => self.render_offscreen_scene(queue, &[data]),
            None => self.render_offscreen_scene(queue, &[]),
        }
    }

    pub fn render_offscreen(&mut self, queue: vk::Queue) -> Result<(), RendererError> {
        self.render_offscreen_mesh(queue, None)
    }

    /// Limpia el objetivo LDR de la vista de juego
    /// (`final_game_offscreen`) sin dibujar nada: un pase vacío con
    /// LOAD CLEAR. H-M5-2: la UI de la GameView hace LOAD sobre este
    /// objetivo y nada lo escribe cuando la vista de juego no quedó
    /// fresca (sin pase 3D este frame), así que sin esta limpieza
    /// queda la UI de la escena anterior. La app lo llama solo en
    /// ese caso: con vista fresca el 3D (post en HDR, directo en
    /// legacy) ya lo escribió y limpiarlo borraría el 3D.
    /// Dibuja un único ítem del grafo en `graph_preview_offscreen` (R5-C).
    ///
    /// No reutiliza `record_view_pass`: su corte R2-D copiaría el
    /// color del preview a las
    /// texturas de escena reales. Aquí no hay corte (el blending del grafo
    /// basta) y no se toca `valid_this_frame`.
    pub fn render_graph_preview(
        &mut self,
        queue: vk::Queue,
        item: MeshDrawItem<'_>,
    ) -> Result<(), RendererError> {
        let (mesh, push_consts, tex_set, shader_name, range, props_set, light_slot, maps_set, _cola) =
            item;

        // El llamante garantiza Some(<nombre pelado>); si no, no dibujamos
        // PBR por accidente. El nombre va pelado como en la escena: los
        // mapas de pipelines se indexan por el nombre del grafo y
        // `pipeline_for` NO quita el prefijo "graph:".
        if shader_name.is_none() {
            return Ok(());
        }

        // Gemelos legacy: pipelines del grafo contra el render pass LDR.
        let pipe = self.pipeline_for(&shader_name, true);

        unsafe {
            // Fence de frame: propagar sin resetear al tope; la preview
            // se salta este frame en vez de regrabar sobre GPU ocupada.
            crate::context::esperar_fence(&self.device, self.fence, "render_graph_preview")?;
            self.device.reset_fences(&[self.fence])?;

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            self.shadow.asegurar_atlas_inicializado(&self.device, cmd);
            self.point_shadows.asegurar_atlas_inicializado(&self.device, cmd);
            let target = &self.graph_preview_offscreen;
            let clear_values = [
                vk::ClearValue { color: vk::ClearColorValue { float32: [0.02, 0.02, 0.03, 1.0] } },
                vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
            ];
            let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                .render_pass(target.render_pass)
                .framebuffer(target.framebuffer)
                .render_area(vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent: target.extent })
                .clear_values(&clear_values);
            self.device.cmd_begin_render_pass(
                cmd,
                &render_pass_begin_info,
                vk::SubpassContents::INLINE,
            );

            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: target.extent.width as f32,
                height: target.extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            self.device.cmd_set_viewport(cmd, 0, &[viewport]);
            self.device.cmd_set_scissor(
                cmd,
                0,
                &[vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent: target.extent }],
            );

            self.device
                .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe.pipeline);

            // Misma guarda que el bucle de `record_view_pass`: los
            // pipelines sin sets (contorno) mueren si se les enlaza un
            // descriptor set.
            if tex_set != vk::DescriptorSet::null() && pipe.descriptor_set_layout.is_some() {
                self.device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipe.layout,
                    0,
                    &[tex_set],
                    &[],
                );
            }

            self.bind_graph_globals(cmd, pipe, props_set);
            self.bind_shadow_set(cmd, pipe, false);
            self.bind_point_lights_set(cmd, pipe, light_slot);
            self.bind_lightmap_sets(cmd, pipe);
            self.bind_ibl_set(cmd, pipe);
            self.bind_scene_set(cmd, pipe, /* es_escena */ false);
            self.bind_material_maps_set(cmd, pipe, maps_set);

            let push_bytes = bytemuck::bytes_of(&push_consts);
            self.device.cmd_push_constants(
                cmd,
                pipe.layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                push_bytes,
            );

            self.device.cmd_bind_index_buffer(
                cmd,
                mesh.index_buffer,
                0,
                vk::IndexType::UINT32,
            );
            self.device
                .cmd_bind_vertex_buffers(cmd, 0, &[mesh.vertex_buffer], &[0]);
            self.device.cmd_draw_indexed(cmd, range.1, 1, range.0, 0, 0);

            self.device.cmd_end_render_pass(cmd);
            self.device.end_command_buffer(cmd)?;

            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }

        Ok(())
    }

    pub fn limpiar_final_game_offscreen(&mut self, queue: vk::Queue) -> Result<(), RendererError> {
        unsafe {
            // Fence de frame: propagar sin resetear al tope; la limpieza
            // se salta y el fence queda para la siguiente espera.
            crate::context::esperar_fence(&self.device, self.fence, "limpiar_final_game_offscreen")?;
            self.device.reset_fences(&[self.fence])?;
            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;
            let target = &self.final_game_offscreen;
            let clear_values = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.02, 0.02, 0.03, 1.0],
                    },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];
            let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                .render_pass(target.render_pass)
                .framebuffer(target.framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: target.extent,
                })
                .clear_values(&clear_values);
            self.device.cmd_begin_render_pass(
                cmd,
                &render_pass_begin_info,
                vk::SubpassContents::INLINE,
            );
            self.device.cmd_end_render_pass(cmd);
            self.device.end_command_buffer(cmd)?;
            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }
        Ok(())
    }

    /// Lee `final_game_offscreen` (LDR `R8G8B8A8_UNORM`, layout
    /// `SHADER_READ_ONLY_OPTIMAL`) a CPU y devuelve
    /// `(width, height, RGBA con la fila 0 ARRIBA)`. El volteo a fila 0
    /// abajo lo hace el slot de captura al publicar.
    ///
    /// Coste declarado: readback SÍNCRONO (submit, espera de un fence
    /// propio y copia a CPU). La app lo llama solo con la simulación
    /// corriendo. No toca `self.fence` ni `self.command_buffer` (los del
    /// frame): usa un command buffer propio cacheado y un fence temporal
    /// creado en cada llamada.
    ///
    /// Devuelve `Ok(None)` si el extent es 0. Devuelve error si el
    /// formato no es `R8G8B8A8_UNORM`: lo es por construcción, y si
    /// cambiara, copiar los bytes como RGBA mentiría.
    pub fn leer_final_juego(
        &mut self,
        queue: vk::Queue,
    ) -> Result<Option<(u32, u32, Vec<u8>)>, RendererError> {
        let extent = self.final_game_offscreen.extent;
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }
        let formato = self.final_game_offscreen.color_format;
        if formato != vk::Format::R8G8B8A8_UNORM {
            return Err(RendererError::Descriptor(format!(
                "captura PS-6: final_game_offscreen tiene formato {formato:?}; \
                 el readback solo admite R8G8B8A8_UNORM"
            )));
        }
        let nbytes = (extent.width as u64)
            .checked_mul(extent.height as u64)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| {
                RendererError::Descriptor("captura PS-6: extent desbordado".into())
            })?;

        // Staging: solo crece. Destruir o reutilizar el anterior es seguro
        // porque cada llamada espera su fence antes de volver, así que la
        // copia previa ya terminó.
        if self.captura_staging_capacidad < nbytes {
            // Primero se deja la caché vacía y coherente (buffer nulo,
            // capacidad 0); si la creación del nuevo falla, queda así y la
            // siguiente llamada lo reintenta.
            if self.captura_staging_buffer != vk::Buffer::null() {
                unsafe {
                    self.device
                        .destroy_buffer(self.captura_staging_buffer, None);
                }
                self.captura_staging_buffer = vk::Buffer::null();
            }
            self.captura_staging_capacidad = 0;
            if let Some(a) = self.captura_staging_allocation.take() {
                self.allocator.lock().unwrap().free(a)?;
            }

            let info = vk::BufferCreateInfo::default()
                .size(nbytes)
                .usage(vk::BufferUsageFlags::TRANSFER_DST)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = unsafe { self.device.create_buffer(&info, None)? };
            let requirements = unsafe { self.device.get_buffer_memory_requirements(buffer) };
            let asignacion = self.allocator.lock().unwrap().allocate(&AllocationCreateDesc {
                name: "captura_staging",
                requirements,
                location: MemoryLocation::GpuToCpu,
                linear: true,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            });
            let allocation = match asignacion {
                Ok(a) => a,
                Err(e) => {
                    unsafe { self.device.destroy_buffer(buffer, None) };
                    return Err(e.into());
                }
            };
            let enlace = unsafe {
                self.device
                    .bind_buffer_memory(buffer, allocation.memory(), allocation.offset())
            };
            if let Err(e) = enlace {
                unsafe { self.device.destroy_buffer(buffer, None) };
                self.allocator.lock().unwrap().free(allocation).unwrap_or(());
                return Err(e.into());
            }
            self.captura_staging_buffer = buffer;
            self.captura_staging_allocation = Some(allocation);
            self.captura_staging_capacidad = nbytes;
        }

        // El pool del renderer nunca se resetea ni se recrea (solo se
        // destruye en Drop, tras liberar este command buffer), así que
        // cachear el handle es seguro.
        if self.captura_command_buffer == vk::CommandBuffer::null() {
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(self.command_pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1);
            let buffers = unsafe { self.device.allocate_command_buffers(&info)? };
            self.captura_command_buffer = buffers[0];
        }

        let cmd = self.captura_command_buffer;
        let imagen = self.final_game_offscreen.color_image;
        let staging = self.captura_staging_buffer;

        // La última escritura sobre la imagen fue el pase UI o el render
        // pass principal (COLOR_ATTACHMENT_OUTPUT) y el muestreo posterior
        // es FRAGMENT_SHADER (egui o blit). Es la misma cola: el orden de
        // submits más estas barreras cubre el peligro, y al devolver el
        // layout a SHADER_READ_ONLY_OPTIMAL el present no nota el readback.
        // La barrera TRANSFER -> HOST hace visibles a CPU los bytes copiados.
        unsafe {
            // El pool se creó con RESET_COMMAND_BUFFER: begin reinicia la
            // grabación anterior, ya terminada por la espera del fence.
            self.device.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let rango = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let a_src = [vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::SHADER_READ,
                )
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(imagen)
                .subresource_range(rango)];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &a_src,
            );
            let region = [vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: extent.width,
                    height: extent.height,
                    depth: 1,
                })];
            self.device.cmd_copy_image_to_buffer(
                cmd,
                imagen,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                staging,
                &region,
            );
            let de_vuelta = [vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                .dst_access_mask(vk::AccessFlags::SHADER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(imagen)
                .subresource_range(rango)];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &de_vuelta,
            );
            let a_host = [vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &a_host,
                &[],
                &[],
            );
            self.device.end_command_buffer(cmd)?;
        }

        // El fence temporal se crea tras grabar para que un fallo de
        // grabación no lo deje huérfano, y se destruye antes de
        // propagar el resultado del submit o la espera, salvo timeout
        // de la espera (abajo). Si el submit falló, el fence queda sin
        // señalizar y se destruye sin esperarlo.
        let fence = unsafe {
            self.device
                .create_fence(&vk::FenceCreateInfo::default(), None)?
        };
        let cmds = [cmd];
        let submit = [vk::SubmitInfo::default().command_buffers(&cmds)];
        let enviado = unsafe { self.device.queue_submit(queue, &submit, fence) };
        // Si el submit falló, el fence nunca se señalizará: destruirlo
        // es seguro. Si la espera llega al tope, la GPU aún puede
        // señalizarlo: se filtra a propósito en vez de destruir un
        // fence en uso, y el error se propaga sin leer el readback.
        let espera = match enviado {
            Ok(()) => unsafe {
                crate::context::esperar_fence(&self.device, fence, "readback final")
            },
            Err(e) => Err(e),
        };
        if espera.is_ok() || enviado.is_err() {
            unsafe { self.device.destroy_fence(fence, None) };
        } else {
            log::error!("readback final: fence filtrado tras timeout para no destruirlo en uso");
        }
        espera?;

        // Invalidar la memoria mapeada antes de leerla: GpuToCpu no
        // garantiza HOST_COHERENT, y sin invalidación la CPU podría leer
        // bytes obsoletos de un frame anterior (revisión cruzada PS-6).
        // Offset alineado hacia abajo al átomo y WHOLE_SIZE: rango
        // válido sin conocer el tamaño del objeto de memoria.
        if let Some(a) = self.captura_staging_allocation.as_ref() {
            let atom = self.captura_atom_size;
            // SAFETY: la asignación vive en la caché y no se libera
            // mientras este método corre (cada llamada espera su fence).
            let memoria = unsafe { a.memory() };
            let rangos = [vk::MappedMemoryRange::default()
                .memory(memoria)
                .offset(a.offset() & !(atom - 1))
                .size(vk::WHOLE_SIZE)];
            unsafe {
                self.device.invalidate_mapped_memory_ranges(&rangos)?;
            }
        }
        let ptr = self
            .captura_staging_allocation
            .as_ref()
            .and_then(|a| a.mapped_ptr())
            .ok_or_else(|| {
                RendererError::Descriptor(
                    "captura PS-6: el staging de captura no tiene memoria mapeada".into(),
                )
            })?;
        let mut pixeles = vec![0u8; nbytes as usize];
        unsafe {
            std::ptr::copy_nonoverlapping(
                ptr.as_ptr() as *const u8,
                pixeles.as_mut_ptr(),
                pixeles.len(),
            );
        }
        Ok(Some((extent.width, extent.height, pixeles)))
    }

    /// Métricas de la fuente de la UI, para que la app construya los
    /// lotes del Canvas (`UiBatch`) con el mismo atlas que muestrea el
    /// pase 2D.
    pub fn ui_font(&self) -> &SdfAtlas {
        self.ui.font()
    }

    /// Acceso mutable a la fuente de la UI (inserción dinámica de
    /// glifos y avance de frame, V3).
    pub fn ui_font_mut(&mut self) -> &mut SdfAtlas {
        self.ui.font_mut()
    }

    /// Reinicia el presupuesto de inserción de glifos del pase en
    /// todas las fuentes de UI (por defecto y con nombre). La app lo
    /// llama una vez por pase de UI, antes de maquetar el Canvas
    /// (V3; P2c: con dos pases por frame —Overlay + Camera— el
    /// presupuesto es por pase, no por frame).
    pub fn avanzar_frame_fuentes_ui(&mut self) {
        self.ui.avanzar_frame_fuente();
        for pass in self.ui_named_fonts.values_mut() {
            pass.avanzar_frame_fuente();
        }
    }

    /// Ejecuta la cadena de post-procesado sobre una vista (bright-pass
    /// + blur + pasada final con ACES y viñeta) y deja el resultado en
    ///   su objetivo LDR de presentación. Misma disciplina de
    ///   sincronización serializada que el resto del renderer (fence
    ///   compartido, un solo command buffer). Sin post activo
    ///   (GLASS_POST=0) no hace nada: en ese modo `render_views` ya
    ///   dibujó el 3D directamente en el objetivo LDR.
    pub fn render_post(
        &mut self,
        queue: vk::Queue,
        view: PostView,
    ) -> Result<(), RendererError> {
        if !self.post_enabled {
            return Ok(());
        }
        let settings = self.post_settings;
        unsafe {
            // Fence de frame: propagar sin resetear al tope; el post se
            // salta este frame, sin tocar el command buffer en uso.
            crate::context::esperar_fence(&self.device, self.fence, "render_post")?;
            self.device.reset_fences(&[self.fence])?;

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            match view {
                PostView::Scene => {
                    let (src, dst) = (&self.offscreen, &self.final_offscreen);
                    self.post.record(&self.device, cmd, src, dst, &settings)?;
                }
                PostView::Game => {
                    let (src, dst) = (&self.game_offscreen, &self.final_game_offscreen);
                    self.post.record(&self.device, cmd, src, dst, &settings)?;
                }
            }

            self.device.end_command_buffer(cmd)?;
            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }
        Ok(())
    }

    /// Dibuja el lote de UI del Canvas sobre la textura offscreen (la que
    /// presenta el blit del standalone), DESPUÉS del 3D y con la misma
    /// disciplina de sincronización serializada del resto del renderer:
    /// espera el fence compartido, graba en el command buffer único y
    /// envía señalándolo. Quien llame después (el blit) volverá a esperar
    /// ese mismo fence antes de leer la imagen.
    pub fn render_ui_overlay(
        &mut self,
        queue: vk::Queue,
        segments: &[UiSegment],
    ) -> Result<(), RendererError> {
        if segments.iter().all(|s| s.batch.is_empty()) {
            return Ok(());
        }

        // Páginas SDF nuevas de este frame (inserción dinámica): se
        // suben a GPU antes de grabar los segmentos que las usan (V3b).
        {
            let mut alloc = self.allocator.lock().unwrap();
            self.ui
                .sincronizar_atlas(&mut alloc, queue, self.command_pool)?;
            for pass in self.ui_named_fonts.values_mut() {
                pass.sincronizar_atlas(&mut alloc, queue, self.command_pool)?;
            }
        }
        unsafe {
            // Fence de frame: propagar sin resetear al tope; el overlay
            // se salta este frame y el fence queda pendiente.
            crate::context::esperar_fence(&self.device, self.fence, "render_ui_overlay")?;
            self.device.reset_fences(&[self.fence])?;

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            // H-P4-1 (V7, P4): cada pase de UI reinicia el
            // desplazamiento de vértices de sus atlas: los segmentos
            // se añaden con offset en el mismo command buffer.
            self.ui.reset_vertex_offset();
            if let Some(ui_img) = &mut self.ui_images {
                ui_img.reset_vertex_offset();
            }
            for pass in self.ui_named_fonts.values_mut() {
                pass.reset_vertex_offset();
            }

            // Segmentos en orden de pintor; cada pase de render es
            // LOAD/STORE, así que encadenan sobre el mismo target.
            for seg in segments {
                if seg.batch.is_empty() {
                    continue;
                }
                let target = if self.present_game {
                    &self.final_game_offscreen
                } else {
                    &self.final_offscreen
                };
                match &seg.atlas {
                    UiAtlasKind::Font => self.ui.record(cmd, target, &seg.batch),
                    UiAtlasKind::Image => {
                        if let Some(ui_img) = &mut self.ui_images {
                            ui_img.record(cmd, target, &seg.batch);
                        }
                    }
                    UiAtlasKind::FontNamed(name) => {
                        if let Some(pass) = self.ui_named_fonts.get_mut(name) {
                            pass.record(cmd, target, &seg.batch);
                        }
                    }
                }
            }

            self.device.end_command_buffer(cmd)?;

            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }
        Ok(())
    }

    /// Pinta un canvas en su propia RT (V7, P2b): espeja
    /// `render_ui_overlay` con el mismo patrón de sincronización
    /// (fence de serie por frame + submit en la misma cola) pero
    /// con dos diferencias:
    ///
    /// 1. El target es la RT del canvas, no el final de la vista.
    /// 2. ANTES de los segmentos se limpia la RT: begin+end de su
    ///    PROPIO render pass (load CLEAR, color (0,0,0,0) + depth 1.0),
    ///    sin dibujos. Un `vkCmdClearColorImage` no valía: exigiría
    ///    transiciones de layout a mano; el pase propio ya las trae.
    ///
    /// El pase UI (LOAD) encadena después sobre el framebuffer ya
    /// limpio; los dos pases son compatibles (1 subpase, mismos
    /// formatos UNORM + D32). La app llama a este método ANTES de
    /// `render_views`, que muestrea la RT en el quad: el orden de
    /// envío en la misma cola + la disciplina de fence es la
    /// sincronización (el mismo precedente que `render_portal_views`).
    pub fn render_ui_en_rt(
        &mut self,
        queue: vk::Queue,
        target: &OffscreenTarget,
        segments: &[UiSegment],
    ) -> Result<(), RendererError> {
        // P2c: la limpieza corre SIEMPRE, también con segmentos
        // vacíos — si no, la RT conserva el frame anterior y el
        // quad lo muestra como fantasma (peces P2c: Opus1-B1, DS-M1).
        let hay_contenido = !segments.iter().all(|s| s.batch.is_empty());

        // Páginas SDF nuevas de este frame (igual que en Overlay).
        // Solo hacen falta si hay contenido que dibujar.
        if hay_contenido {
            let mut alloc = self.allocator.lock().unwrap();
            self.ui
                .sincronizar_atlas(&mut alloc, queue, self.command_pool)?;
            for pass in self.ui_named_fonts.values_mut() {
                pass.sincronizar_atlas(&mut alloc, queue, self.command_pool)?;
            }
        }
        unsafe {
            // Fence de frame: propagar sin resetear al tope; la UI en RT
            // se salta este frame y el fence queda pendiente.
            crate::context::esperar_fence(&self.device, self.fence, "render_ui_en_rt")?;
            self.device.reset_fences(&[self.fence])?;

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            // 1. Limpieza con el render pass propio de la RT.
            let clear_values = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.0, 0.0, 0.0, 0.0],
                    },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];
            let rp_begin = vk::RenderPassBeginInfo::default()
                .render_pass(target.render_pass)
                .framebuffer(target.framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: target.extent,
                })
                .clear_values(&clear_values);
            self.device
                .cmd_begin_render_pass(cmd, &rp_begin, vk::SubpassContents::INLINE);
            self.device.cmd_end_render_pass(cmd);

            // H-P4-1 (V7, P4): reinicio del desplazamiento de
            // vértices de los atlas para esta RT (igual que en Overlay).
            self.ui.reset_vertex_offset();
            if let Some(ui_img) = &mut self.ui_images {
                ui_img.reset_vertex_offset();
            }
            for pass in self.ui_named_fonts.values_mut() {
                pass.reset_vertex_offset();
            }

            // 2. Segmentos en orden de pintor (pase UI con LOAD).
            for seg in segments {
                if seg.batch.is_empty() {
                    continue;
                }
                match &seg.atlas {
                    UiAtlasKind::Font => self.ui.record(cmd, target, &seg.batch),
                    UiAtlasKind::Image => {
                        if let Some(ui_img) = &mut self.ui_images {
                            ui_img.record(cmd, target, &seg.batch);
                        }
                    }
                    UiAtlasKind::FontNamed(name) => {
                        if let Some(pass) = self.ui_named_fonts.get_mut(name) {
                            pass.record(cmd, target, &seg.batch);
                        }
                    }
                }
            }

            self.device.end_command_buffer(cmd)?;

            let command_buffers = [cmd];
            let submit_info = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }
        Ok(())
    }

    /// Crea el set que muestrea la RT de un canvas (V7, P2b): set 4
    /// con el layout de textura del lightmap, binding 0, con la vista
    /// de color de la RT y su sampler (layout SHADER_READ_ONLY_OPTIMAL,
    /// el estado en el que el pase UI deja la RT). El set vive lo que
    /// vive la RT: la app lo libera con `liberar_set_canvas` al
    /// destruirla. Máximo MAX_CANVAS_SETS sets simultáneos.
    ///
    /// P4 (V7, peces: Opus3-B1): la reserva y la vinculación van
    /// SEPARADAS — el set se reserva ANTES de crear la RT y se vincula
    /// DESPUÉS. Si la RT no se puede crear, el llamador libera el set
    /// reservado; si el set no se puede reservar (pool lleno), no se
    /// crea RT ninguna (sin fuga de GPU ni RT huérfana: antes la RT se
    /// creaba primero y su `?` soltaba el local sin destruirlo, porque
    /// `OffscreenTarget` no tiene Drop).
    pub fn reservar_set_canvas(&mut self) -> Result<vk::DescriptorSet, RendererError> {
        if self.canvas_sets_en_uso >= MAX_CANVAS_SETS as u32 {
            return Err(RendererError::Descriptor(format!(
                "sin sets de canvas libres (máximo {MAX_CANVAS_SETS})"
            )));
        }
        unsafe {
            let layouts = [self.lm_tex_layout];
            let alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(self.canvas_descriptor_pool)
                .set_layouts(&layouts);
            let set = self.device.allocate_descriptor_sets(&alloc_info)?[0];
            self.canvas_sets_en_uso += 1;
            Ok(set)
        }
    }

    /// Vincula un set reservado a la RT que va a muestrear (V7, P4):
    /// escribe el image_info (color_view + sampler del target) en el
    /// set. No falla (update_descriptor_sets no devuelve error).
    pub fn vincular_set_canvas(&mut self, set: vk::DescriptorSet, target: &OffscreenTarget) {
        unsafe {
            let image_info = [vk::DescriptorImageInfo::default()
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .image_view(target.color_view)
                .sampler(target.sampler)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&image_info)];
            self.device.update_descriptor_sets(&write, &[]);
        }
    }

    /// Libera el set de la RT de un canvas (V7, P2b). Se llama al
    /// destruir la RT; sin esto el slot del pool se perdería hasta
    /// el reinicio (el pool se creó con FREE_DESCRIPTOR_SET).
    pub fn liberar_set_canvas(&mut self, set: vk::DescriptorSet) {
        if set == vk::DescriptorSet::null() {
            return;
        }
        // El llamador destruye la RT justo después: ni el set ni su
        // vista pueden seguir en uso en un frame en vuelo.
        self.esperar_gpu_para_reescribir("canvas");
        unsafe {
            let _ = self
                .device
                .free_descriptor_sets(self.canvas_descriptor_pool, &[set]);
        }
        self.canvas_sets_en_uso = self.canvas_sets_en_uso.saturating_sub(1);
    }
    /// 2D, sustituyendo el anterior si lo había. `rgba` es el
    /// atlas cuadrado empaquetado por `pack_ui_image_atlas`.
    pub fn set_ui_image_atlas(
        &mut self,
        queue: vk::Queue,
        rgba: Vec<u8>,
        size: u32,
    ) -> Result<(), RendererError> {
        // Crear ANTES de destruir: si la creación falla, el atlas
        // vigente y los bindings de máscara que lo referencian
        // quedan intactos (antes se destruía primero y un fallo
        // dejaba la máscara apuntando a una vista destruida).
        let renderer = UiRenderer::new_for_texture(
            self.device.clone(),
            &mut self.allocator.lock().unwrap(),
            queue,
            self.command_pool,
            rgba,
            size,
        )?;
        self.esperar_gpu_para_reescribir("atlas de imágenes UI");
        // Máscara (Controles UI 12): el pase de imágenes ya nace con
        // su binding 1 apuntando a su propio atlas; el pase de fuente
        // y los de fuentes con nombre necesitan re-enlazarse a él.
        let vista_mascara = renderer.atlas_view();
        self.ui.set_mask_texture(vista_mascara);
        for pass in self.ui_named_fonts.values_mut() {
            pass.set_mask_texture(vista_mascara);
        }
        if let Some(mut old) = self.ui_images.take() {
            old.destroy(&mut self.allocator.lock().unwrap());
        }
        self.ui_images = Some(renderer);
        Ok(())
    }

    /// Crea el pase 2D de una fuente con nombre (assets/fonts) si
    /// aún no existe; si ya existe, no hace nada. Los bytes son el
    /// .ttf completo.
    pub fn ensure_named_font(
        &mut self,
        queue: vk::Queue,
        name: &str,
        font_bytes: &[u8],
    ) -> Result<(), RendererError> {
        if self.ui_named_fonts.contains_key(name) {
            return Ok(());
        }
        let renderer = UiRenderer::new_with_font_bytes(
            self.device.clone(),
            &mut self.allocator.lock().unwrap(),
            queue,
            self.command_pool,
            font_bytes,
        )?;
        self.ui_named_fonts.insert(name.to_string(), renderer);
        // Máscara (Controles UI 12): una fuente con nombre creada
        // DESPUÉS del atlas de imágenes nace con su binding 1 en su
        // propio atlas; re-enlazarla al atlas de imágenes si existe.
        if let Some(img) = &self.ui_images {
            let vista = img.atlas_view();
            if let Some(pass) = self.ui_named_fonts.get_mut(name) {
                pass.set_mask_texture(vista);
            }
        }
        Ok(())
    }

    /// ¿Ya existe el pase de esta fuente con nombre?
    pub fn has_named_font(&self, name: &str) -> bool {
        self.ui_named_fonts.contains_key(name)
    }

    /// Descarta el pase de imágenes del Canvas (la escena nueva no
    /// usa elementos Imagen).
    pub fn clear_ui_image_atlas(&mut self) {
        if let Some(mut old) = self.ui_images.take() {
            self.esperar_gpu_para_reescribir("atlas de imágenes UI");
            // La máscara (binding 1) de la fuente y de las fuentes
            // con nombre apuntaba a este atlas: vuelve al atlas
            // propio de cada pase ANTES de destruirlo. Sin esto,
            // cada draw de texto posterior enlazaba un descriptor
            // con la vista destruida (VUID-vkCmdDraw-None-08114,
            // 575 ERROR en Play NeoFPS limpio: la lista de sprites
            // activos se vacía y el texto del HUD sigue dibujando).
            self.ui.reset_mask_texture();
            for pass in self.ui_named_fonts.values_mut() {
                pass.reset_mask_texture();
            }
            old.destroy(&mut self.allocator.lock().unwrap());
        }
    }

    /// Presenta la textura offscreen directamente sobre una imagen del Swapchain mediante hardware blit.
    /// Utilizado en modo Standalone (runtime de juego) para máximo rendimiento sin overhead de UI.
    pub fn blit_offscreen_to_swapchain(
        &mut self,
        queue: vk::Queue,
        image_index: u32,
    ) -> Result<(), RendererError> {
        let swapchain_image = self.swapchain.images[image_index as usize];
        let offscreen_image = if self.present_game {
            self.final_game_offscreen.color_image
        } else {
            self.final_offscreen.color_image
        };

        unsafe {
            // Fence de frame previo al present: propagar sin resetear al
            // tope; no se presenta este frame (rompería el present
            // regrabar/resetear con la GPU aún en el frame anterior)
            // y el fence queda para la siguiente espera.
            crate::context::esperar_fence(&self.device, self.fence, "blit_offscreen_to_swapchain")?;
            self.device.reset_fences(&[self.fence])?;

            let cmd = self.command_buffer;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device.begin_command_buffer(cmd, &begin_info)?;

            // 1. Transición del buffer offscreen de SHADER_READ_ONLY_OPTIMAL a TRANSFER_SRC_OPTIMAL
            let barrier_offscreen_src = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(offscreen_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_access_mask(vk::AccessFlags::SHADER_READ)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ);

            // 2. Transición de la imagen del Swapchain de UNDEFINED a TRANSFER_DST_OPTIMAL
            let barrier_swapchain_dst = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(swapchain_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_access_mask(vk::AccessFlags::empty())
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);

            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier_offscreen_src, barrier_swapchain_dst],
            );

            // 3. Hardware Blit con escalado bilineal automático si el swapchain difiere de la resolución interna
            let blit_region = vk::ImageBlit::default()
                .src_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_offsets([
                    vk::Offset3D { x: 0, y: 0, z: 0 },
                    vk::Offset3D {
                        x: self.final_offscreen.extent.width as i32,
                        y: self.final_offscreen.extent.height as i32,
                        z: 1,
                    },
                ])
                .dst_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .dst_offsets([
                    vk::Offset3D { x: 0, y: 0, z: 0 },
                    vk::Offset3D {
                        x: self.swapchain.extent.width as i32,
                        y: self.swapchain.extent.height as i32,
                        z: 1,
                    },
                ]);

            self.device.cmd_blit_image(
                cmd,
                offscreen_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                swapchain_image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[blit_region],
                vk::Filter::LINEAR,
            );

            // 4. Transición de la imagen del swapchain a PRESENT_SRC_KHR para la presentación
            let barrier_swapchain_present = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(swapchain_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::MEMORY_READ);

            // 5. Transición del buffer offscreen de vuelta a SHADER_READ_ONLY_OPTIMAL
            let barrier_offscreen_restore = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(offscreen_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);

            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier_swapchain_present, barrier_offscreen_restore],
            );

            self.device.end_command_buffer(cmd)?;

            let wait_semaphores = [self.image_available_semaphore];
            let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let signal_semaphores = [self.render_finished_for(image_index)];
            let command_buffers = [cmd];

            let submit_info = [vk::SubmitInfo::default()
                .wait_semaphores(&wait_semaphores)
                .wait_dst_stage_mask(&wait_stages)
                .command_buffers(&command_buffers)
                .signal_semaphores(&signal_semaphores)];

            self.device.queue_submit(queue, &submit_info, self.fence)?;
        }

        Ok(())
    }
}

impl Drop for GlassRenderer {
    fn drop(&mut self) {
        unsafe {
            crate::context::esperar_device_idle(&self.device, "Drop de GlassRenderer")
                .unwrap_or(());
            for fb in self.swapchain_framebuffers.drain(..) {
                self.device.destroy_framebuffer(fb, None);
            }
            self.device
                .destroy_render_pass(self.swapchain_render_pass, None);
            self.device.destroy_semaphore(self.image_available_semaphore, None);
            for semaphore in self.render_finished_semaphores.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
            self.device.destroy_fence(self.fence, None);
            if self.timestamp_pool != vk::QueryPool::null() {
                self.device.destroy_query_pool(self.timestamp_pool, None);
            }
            // Caché de readback PS-6. El command buffer pertenece a
            // command_pool, así que se libera antes de destruir el pool.
            // El device_wait_idle del principio garantiza que nada lo usa.
            if self.captura_command_buffer != vk::CommandBuffer::null() {
                self.device
                    .free_command_buffers(self.command_pool, &[self.captura_command_buffer]);
                self.captura_command_buffer = vk::CommandBuffer::null();
            }
            if self.captura_staging_buffer != vk::Buffer::null() {
                self.device
                    .destroy_buffer(self.captura_staging_buffer, None);
                self.captura_staging_buffer = vk::Buffer::null();
            }
            if let Some(a) = self.captura_staging_allocation.take() {
                let mut allocator = self.allocator.lock().unwrap();
                allocator.free(a).unwrap_or(());
            }
            self.captura_staging_capacidad = 0;
            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_descriptor_pool(self.joints_pool, None);
            self.device
                .destroy_descriptor_pool(self.canvas_descriptor_pool, None);
            self.canvas_quad_mesh
                .destroy(&self.device, &mut self.allocator.lock().unwrap());
            // Buffer de líneas del editor (rejilla).
            if self.editor_line_buffers.vertex_buffer != vk::Buffer::null() {
                self.device
                    .destroy_buffer(self.editor_line_buffers.vertex_buffer, None);
                self.editor_line_buffers.vertex_buffer = vk::Buffer::null();
            }
            if let Some(a) = self.editor_line_buffers.vertex_allocation.take() {
                let _ = self.allocator.lock().unwrap().free(a);
            }
            for buffers in [&mut self.particle_scene, &mut self.particle_game] {
                if buffers.vertex_buffer != vk::Buffer::null() {
                    self.device.destroy_buffer(buffers.vertex_buffer, None);
                }
                if buffers.index_buffer != vk::Buffer::null() {
                    self.device.destroy_buffer(buffers.index_buffer, None);
                }
                let mut alloc = self.allocator.lock().unwrap();
                if let Some(a) = buffers.vertex_allocation.take() {
                    let _ = alloc.free(a);
                }
                if let Some(a) = buffers.index_allocation.take() {
                    let _ = alloc.free(a);
                }
            }
        // Buffers de instancias (mismo patrón que los de partículas).
        {
            let mut alloc = self.allocator.lock().unwrap();
            for buffers in [&mut self.instance_scene, &mut self.instance_game] {
                if buffers.buffer != vk::Buffer::null() {
                    self.device.destroy_buffer(buffers.buffer, None);
                    buffers.buffer = vk::Buffer::null();
                }
                if let Some(a) = buffers.allocation.take() {
                    let _ = alloc.free(a);
                }
                buffers.capacity = 0;
            }
        }
            self.device.destroy_buffer(self.graph_globals_buffer, None);
            self.device.destroy_buffer(self.graph_props_dummy_buffer, None);
            self.device
                .destroy_descriptor_pool(self.graph_globals_pool, None);
            for entry in self.graph_props_sets.drain(..) {
                self.device.destroy_buffer(entry.buffer, None);
            }
            self.device
                .destroy_descriptor_pool(self.graph_props_pool, None);
            // Set 7 (M2): pool neutro (libera el set), sampler,
            // texturas 1×1, el layout compartido y el pipeline de
            // profundidad con recorte de la familia PBR.
            self.device
                .destroy_descriptor_pool(self.material_maps_neutral_pool, None);
            self.device
                .destroy_sampler(self.material_maps_neutral_sampler, None);
            if let Some((mut plana, mut blanca)) = self.material_maps_neutral_textures.take() {
                let mut alloc = self.allocator.lock().unwrap();
                plana.destroy(&self.device, &mut alloc);
                blanca.destroy(&self.device, &mut alloc);
            }
            self.device
                .destroy_descriptor_set_layout(self.material_maps_layout, None);
            self.device.destroy_pipeline(self.pbr_depth_clip_pipeline.0, None);
            self.device
                .destroy_pipeline_layout(self.pbr_depth_clip_pipeline.1, None);
            self.device
                .destroy_descriptor_set_layout(self.graph_globals_layout, None);
            self.device
                .destroy_sampler(self.graph_global_textures_sampler, None);
            // Set 6 (IBL): pool y UBO de parámetros creados en el init;
            // se destruyen aquí como el resto de pools del renderer
            // (sin esto, además, los campos quedaban «nunca leídos» y
            // el CI con -D warnings no compilaba glass_renderer).
            self.device.destroy_descriptor_pool(self.ibl_pool, None);
            self.device.destroy_buffer(self.ibl_params_buffer, None);
            // Set 4 (R2-D): primero las texturas (sus pools y sets usan el
            // layout) y después el layout, en ese orden.
            {
                let mut allocator = self.allocator.lock().unwrap();
                if let Some(mut t) = self.scene_textures.take() {
                    t.destroy(&mut allocator);
                }
                if let Some(mut t) = self.game_textures.take() {
                    t.destroy(&mut allocator);
                }
            }
            self.device
                .destroy_descriptor_set_layout(self.scene_set4_layout, None);
        }
        self.ui.destroy(&mut self.allocator.lock().unwrap());
        if let Some(ui_img) = &mut self.ui_images {
            ui_img.destroy(&mut self.allocator.lock().unwrap());
        }
        for pass in self.ui_named_fonts.values_mut() {
            pass.destroy(&mut self.allocator.lock().unwrap());
        }
        self.post
            .destroy(&self.device, &mut self.allocator.lock().unwrap());
        self.shadow.destroy_with_device(
            &self.device,
            &mut self.allocator.lock().unwrap(),
        );
        if let Some(res) = &mut self.shadow_scene {
            res.destroy_with_device(
                &self.device,
                &mut self.allocator.lock().unwrap(),
            );
        }
        self.point_shadows.destroy_with_device(
            &self.device,
            &mut self.allocator.lock().unwrap(),
        );
        self.offscreen
            .destroy(&mut self.allocator.lock().unwrap());
        self.game_offscreen
            .destroy(&mut self.allocator.lock().unwrap());
        self.final_offscreen
            .destroy(&mut self.allocator.lock().unwrap());
        self.final_game_offscreen
            .destroy(&mut self.allocator.lock().unwrap());
    }
}

#[cfg(test)]
mod push_constant_contract_tests {
    use super::*;
    use std::mem::offset_of;

    /// Los offsets que los cuatro shaders GLSL documentan en sus comentarios.
    /// Si alguien reordena o añade un campo en Rust sin tocar el GLSL, este test
    /// falla aquí en vez de producir geometría deformada silenciosa en pantalla.
    const GLSL_OFFSETS: [(&str, usize, usize); 8] = [
        ("mvp", 0, 64),
        ("model", 64, 64),
        ("light_dir", 128, 16),
        ("light_color", 144, 16),
        ("material_params", 160, 16),
        ("object_color", 176, 16),
        ("camera_pos", 192, 16),
        ("lm_params", 208, 16),
    ];

    #[test]
    fn offsets_coinciden_con_glsl() {
        let reales: [(&str, usize, usize); 8] = [
            (
                "mvp",
                offset_of!(MeshPushConstants, mvp),
                std::mem::size_of::<[f32; 16]>(),
            ),
            (
                "model",
                offset_of!(MeshPushConstants, model),
                std::mem::size_of::<[f32; 16]>(),
            ),
            (
                "light_dir",
                offset_of!(MeshPushConstants, light_dir),
                std::mem::size_of::<[f32; 4]>(),
            ),
            (
                "light_color",
                offset_of!(MeshPushConstants, light_color),
                std::mem::size_of::<[f32; 4]>(),
            ),
            (
                "material_params",
                offset_of!(MeshPushConstants, material_params),
                std::mem::size_of::<[f32; 4]>(),
            ),
            (
                "object_color",
                offset_of!(MeshPushConstants, object_color),
                std::mem::size_of::<[f32; 4]>(),
            ),
            (
                "camera_pos",
                offset_of!(MeshPushConstants, camera_pos),
                std::mem::size_of::<[f32; 4]>(),
            ),
            (
                "lm_params",
                offset_of!(MeshPushConstants, lm_params),
                std::mem::size_of::<[f32; 4]>(),
            ),
        ];
        assert_eq!(reales, GLSL_OFFSETS, "El layout de MeshPushConstants ya no coincide con el bloque push_constant de los shaders .vert/.frag");
    }

    #[test]
    fn tamano_y_alineacion_son_los_esperados() {
        assert_eq!(MESH_PUSH_CONSTANTS_SIZE, 256);
        assert_eq!(std::mem::align_of::<MeshPushConstants>(), 4);
        // Todos los offsets deben caer en múltiplo de 16 para respetar std140.
        for (nombre, off, tam) in GLSL_OFFSETS {
            assert_eq!(off % 16, 0, "campo '{nombre}' no está alineado a 16 bytes");
            assert!(off + tam <= 256, "campo '{nombre}' desborda los 256 bytes");
        }
    }

    #[test]
    fn canvas_quad_push_coincide_con_glsl() {
        // canvas_quad.vert/.frag declaran: mat4 mvp (offset 0) y
        // uint linealizar (offset 64). El rango de push del pipeline
        // de mallas es 256 B, así que los 80 B caben.
        assert_eq!(std::mem::size_of::<CanvasQuadPush>(), 80);
        assert_eq!(offset_of!(CanvasQuadPush, mvp), 0);
        assert_eq!(offset_of!(CanvasQuadPush, linealizar), 64);
        assert!(std::mem::size_of::<CanvasQuadPush>() <= MESH_PUSH_CONSTANTS_SIZE as usize);
    }

    #[test]
    fn quad_canvas_winding_ccw_y_uv() {
        // P3c (peces: DS-M2): el winding del quad queda fijado por
        // test. Cada triángulo es CCW en local (Y arriba): el área
        // con signo (shoelace) es positiva. Si fuese CW, el cull
        // BACK (P3, D5) descartaría la cara +Z y el canvas
        // desaparecería del frente (B1 lo probó en físico).
        let (pos, uv, idx) = geometria_quad_canvas();
        for tri in [[idx[0], idx[1], idx[2]], [idx[3], idx[4], idx[5]]] {
            let (a, b, c) = (
                pos[tri[0] as usize],
                pos[tri[1] as usize],
                pos[tri[2] as usize],
            );
            let area2 = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(area2 > 0.0, "triángulo {tri:?} no es CCW (área con signo {area2})");
        }
        // UV: TL (0,0), TR (1,0), BR (1,1), BL (0,1) — sin espejo.
        assert_eq!(uv, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        // 6 índices, 4 vértices, rango válido.
        assert_eq!(idx.len(), 6);
        assert!(idx.iter().all(|&i| (i as usize) < pos.len()));
    }

    #[test]
    fn default_es_identidad_y_new_solo_cambia_la_mvp() {
        let d = MeshPushConstants::default();
        assert_eq!(d.mvp, IDENTITY_MAT4);
        assert_eq!(d.model, IDENTITY_MAT4, "el modelo por defecto debe ser identidad, no basura");

        let m = [7.0_f32; 16];
        let n = MeshPushConstants::new(m);
        assert_eq!(n.mvp, m);
        assert_eq!(n.model, IDENTITY_MAT4);
        assert_eq!(n.camera_pos, d.camera_pos);
    }

    #[test]
    fn bytemuck_serializa_exactamente_256_bytes() {
        let pc = MeshPushConstants::default();
        let bytes = bytemuck::bytes_of(&pc);
        assert_eq!(bytes.len(), 256);
        assert_eq!(bytes.len(), MESH_PUSH_CONSTANTS_SIZE as usize);
    }
}

#[cfg(test)]
mod point_lights_ubo_tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn point_lights_ubo_respeta_std140() {
        assert_eq!(offset_of!(PointLightsUbo, pos_range), 0);
        assert_eq!(offset_of!(PointLightsUbo, color_intensity), 128);
        assert_eq!(offset_of!(PointLightsUbo, shadow), 256);
        assert_eq!(offset_of!(PointLightsUbo, dir_cos), 384);
        assert_eq!(offset_of!(PointLightsUbo, cone), 512);
        assert_eq!(offset_of!(PointLightsUbo, count), 640);
        assert_eq!(offset_of!(PointLightsUbo, _pad), 644);
        assert_eq!(std::mem::size_of::<PointLightsUbo>(), 656);
        assert_eq!(POINT_LIGHTS_UBO_SIZE, 656);
    }

    #[test]
    fn point_lights_default_no_ilumina() {
        let ubo = PointLightsUbo::default();
        assert_eq!(ubo.count, 0);
        assert_eq!(ubo.pos_range, [[0.0; 4]; MAX_POINT_LIGHTS]);
        assert_eq!(ubo.color_intensity, [[0.0; 4]; MAX_POINT_LIGHTS]);
    }

    #[test]
    fn point_lights_bytemuck_serializa_656_bytes() {
        let ubo = PointLightsUbo::default();
        assert_eq!(bytemuck::bytes_of(&ubo).len(), 656);
        assert_eq!(bytemuck::bytes_of(&ubo).len(), POINT_LIGHTS_UBO_SIZE as usize);
    }
}

#[cfg(test)]
mod instancing_tests {
    use super::*;
    use ash::vk::Handle;

    fn identidad() -> Vec<u32> {
        (0..POINT_LIGHT_SLOTS as u32).collect()
    }

    fn traslacion(x: f32, y: f32, z: f32) -> [f32; 16] {
        let mut m = IDENTITY_MAT4;
        m[12] = x;
        m[13] = y;
        m[14] = z;
        m
    }

    fn item<'a>(
        mesh: &'a GpuMesh,
        model: [f32; 16],
        vp: &[f32; 16],
    ) -> MeshDrawItem<'a> {
        let mut push = MeshPushConstants {
            model,
            ..Default::default()
        };
        push.mvp = mat4_mul(vp, &model);
        (
            mesh,
            push,
            vk::DescriptorSet::null(),
            None,
            (0, 36),
            None,
            0,
            vk::DescriptorSet::null(),
            2000,
        )
    }

    fn malla_fake(raw: u64) -> GpuMesh {
        GpuMesh {
            vertex_buffer: vk::Buffer::from_raw(raw),
            vertex_allocation: None,
            index_buffer: vk::Buffer::from_raw(raw + 1),
            index_allocation: None,
            index_count: 36,
            vertex_count: 24,
        }
    }

    #[test]
    fn mat4_inversa_desace_la_multiplicacion() {
        // TRS: escala (2, 3, 4) + traslación.
        let mut m = traslacion(5.0, -2.0, 7.0);
        m[0] = 2.0;
        m[5] = 3.0;
        m[10] = 4.0;
        let inv = mat4_inverse(&m).expect("invertible");
        let prod = mat4_mul(&m, &inv);
        for i in 0..16 {
            assert!(
                (prod[i] - IDENTITY_MAT4[i]).abs() < 1e-5,
                "prod[{i}] = {}",
                prod[i]
            );
        }
    }

    #[test]
    fn mat4_inversa_degenerada_es_none() {
        let mut m = IDENTITY_MAT4;
        m[0] = 0.0; // escala x a cero
        assert!(mat4_inverse(&m).is_none());
    }

    #[test]
    fn plan_agrupa_repetidos_y_recupera_la_vp() {
        let mesh = malla_fake(0x1000);
        let vp = traslacion(0.0, 0.0, -10.0);
        let items = vec![
            item(&mesh, traslacion(0.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(1.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(2.0, 0.0, 0.0), &vp),
        ];
        let plan = plan_instancing(&items, &identidad()).expect("hay grupo");
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].count, 3);
        assert_eq!(plan.groups[0].first_instance, 0);
        assert_eq!(plan.instances.len(), 3);
        assert!(plan.grouped.iter().all(|g| *g));
        for i in 0..16 {
            assert!((plan.vp[i] - vp[i]).abs() < 1e-5, "vp[{i}]");
        }
        // Las instancias conservan el modelo de cada ítem.
        assert_eq!(plan.instances[1].model[12], 1.0);
        assert_eq!(plan.instances[2].model[12], 2.0);
    }

    #[test]
    fn plan_no_agrupa_distinto_material_ni_shader_ni_solitarios() {
        let mesh = malla_fake(0x2000);
        let vp = traslacion(0.0, 0.0, -10.0);
        let mut distinto_material = item(&mesh, traslacion(9.0, 0.0, 0.0), &vp);
        distinto_material.1.material_params = [0.9, 0.1, 1.0, 1.0];
        let mut con_shader = item(&mesh, traslacion(8.0, 0.0, 0.0), &vp);
        con_shader.3 = Some("material_transparent".to_string());
        let items = vec![
            item(&mesh, traslacion(0.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(1.0, 0.0, 0.0), &vp),
            distinto_material,
            con_shader,
        ];
        let plan = plan_instancing(&items, &identidad()).expect("el par idéntico agrupa");
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].count, 2);
        assert!(plan.grouped[0] && plan.grouped[1]);
        assert!(!plan.grouped[2] && !plan.grouped[3]);
    }

    #[test]
    fn plan_sin_grupo_devuelve_none() {
        let mesh = malla_fake(0x3000);
        let otra = malla_fake(0x4000);
        let vp = traslacion(0.0, 0.0, -10.0);
        let items = vec![
            item(&mesh, traslacion(0.0, 0.0, 0.0), &vp),
            item(&otra, traslacion(1.0, 0.0, 0.0), &vp),
        ];
        assert!(plan_instancing(&items, &identidad()).is_none());
        assert!(plan_instancing(&[], &identidad()).is_none());
    }

    #[test]
    fn plan_agrupa_por_ranura_canonizada() {
        // Dos objetos con ranuras PROPIAS distintas (3 y 7) pero la
        // misma lista de luces (canónica 3): agrupan. Con la
        // identidad no agrupan.
        let mesh = malla_fake(0x3000);
        let vp = traslacion(0.0, 0.0, -10.0);
        let mut items = vec![
            item(&mesh, traslacion(0.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(1.0, 0.0, 0.0), &vp),
        ];
        items[0].6 = 3;
        items[1].6 = 7;
        assert!(plan_instancing(&items, &identidad()).is_none());
        let mut canon = identidad();
        canon[7] = 3;
        let plan = plan_instancing(&items, &canon).expect("la canónica agrupa");
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].count, 2);
    }

    #[test]
    fn plan_no_mezcla_colas_y_ordena_grupos_por_cola() {
        // La cola es orden de dibujo Unity: ítems idénticos en
        // colas distintas no comparten grupo (un opaco agrupado
        // tras los transparentes tapaba la retícula holográfica),
        // y los grupos salen ordenados para vencerlos en el bucle.
        let mesh = malla_fake(0x5000);
        let vp = traslacion(0.0, 0.0, -10.0);
        let mut items = vec![
            item(&mesh, traslacion(0.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(1.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(2.0, 0.0, 0.0), &vp),
            item(&mesh, traslacion(3.0, 0.0, 0.0), &vp),
        ];
        items[0].8 = 3000;
        items[1].8 = 3000;
        items[2].8 = 2000;
        items[3].8 = 2000;
        let plan = plan_instancing(&items, &identidad()).expect("dos grupos");
        assert_eq!(plan.groups.len(), 2);
        assert_eq!(items[plan.groups[0].representative].8, 2000);
        assert_eq!(items[plan.groups[1].representative].8, 3000);
    }

    #[test]
    fn instance_data_extrae_los_campos_por_entidad() {
        let push = MeshPushConstants {
            model: traslacion(3.0, 4.0, 5.0),
            object_color: [0.1, 0.2, 0.3, 0.4],
            lm_params: [7.0, 2048.0, 0.0, 0.0],
            ..Default::default()
        };
        let d = push.instance_data();
        assert_eq!(d.model[12], 3.0);
        assert_eq!(d.object_color, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(d.lm_params, [7.0, 2048.0, 0.0, 0.0]);
        let pc = InstancedPushConstants::from_item(IDENTITY_MAT4, &push);
        assert_eq!(pc.vp, IDENTITY_MAT4);
        assert_eq!(pc.material_params, push.material_params);
        assert_eq!(std::mem::size_of::<InstanceData>(), 96);
        assert_eq!(std::mem::size_of::<InstancedPushConstants>(), 160);
    }
}

#[cfg(test)]
mod r9_graph_props_set_tests {
    use super::{graph_props_alloc_size, graph_props_set_action, GraphPropsSetAction};

    // Empaquetado sintético std140: Color = vec4 (16 B), Float = 4 B.
    fn color(r: f32, g: f32, b: f32, a: f32) -> Vec<u8> {
        [r, g, b, a].iter().flat_map(|v| v.to_le_bytes()).collect()
    }
    fn float(v: f32) -> Vec<u8> {
        v.to_le_bytes().to_vec()
    }

    #[test]
    fn sin_cambios_no_recrea_cada_frame() {
        let a = [color(1.0, 0.0, 0.0, 1.0), float(0.5)].concat();
        for _ in 0..1000 {
            assert_eq!(graph_props_set_action(Some(a.len()), &a, &a), GraphPropsSetAction::Keep);
        }
    }

    #[test]
    fn cambio_de_valor_solo_sube() {
        let a = [color(1.0, 0.0, 0.0, 1.0), float(0.5)].concat();
        let b = [color(0.0, 0.0, 1.0, 1.0), float(0.5)].concat();
        assert_eq!(graph_props_set_action(Some(a.len()), &a, &b), GraphPropsSetAction::Upload);
    }

    #[test]
    fn propiedad_anadida_en_medio_recrea_y_no_trunca() {
        // Antes: [Color, Rough]. Después: [Color, Metal (nueva), Rough].
        let antes = [color(1.0, 0.0, 0.0, 1.0), float(0.25)].concat();
        let despues = [color(1.0, 0.0, 0.0, 1.0), float(0.9), float(0.25)].concat();
        // Con el comportamiento antiguo (copia min) se perdían bytes y Rough
        // quedaba desplazada.
        assert!(antes.len().min(despues.len()) < despues.len());
        assert_eq!(
            graph_props_set_action(Some(antes.len()), &antes, &despues),
            GraphPropsSetAction::Recreate
        );
        assert!(graph_props_alloc_size(despues.len()) as usize >= despues.len());
        // Tras recrear, el frame siguiente es Keep.
        assert_eq!(
            graph_props_set_action(Some(despues.len()), &despues, &despues),
            GraphPropsSetAction::Keep
        );
    }

    #[test]
    fn propiedad_quitada_recrea() {
        let antes = [color(1.0, 0.0, 0.0, 1.0), float(0.9), float(0.25)].concat();
        let despues = [color(1.0, 0.0, 0.0, 1.0), float(0.25)].concat();
        assert_eq!(
            graph_props_set_action(Some(antes.len()), &antes, &despues),
            GraphPropsSetAction::Recreate
        );
    }

    #[test]
    fn reordenar() {
        // Mismo tamaño: basta con subir.
        let a = [float(0.1), float(0.2)].concat();
        let b = [float(0.2), float(0.1)].concat();
        assert_eq!(graph_props_set_action(Some(a.len()), &a, &b), GraphPropsSetAction::Upload);
        // El padding std140 cambia el tamaño: recrear.
        let c = [float(0.1), vec![0u8; 12], color(0.0, 0.0, 0.0, 1.0)].concat();
        let d = [color(0.0, 0.0, 0.0, 1.0), float(0.1)].concat();
        assert_eq!(graph_props_set_action(Some(c.len()), &c, &d), GraphPropsSetAction::Recreate);
    }

    #[test]
    fn set_inexistente_o_vacio() {
        assert_eq!(graph_props_set_action(None, &[], &[]), GraphPropsSetAction::Recreate);
        assert_eq!(graph_props_alloc_size(0), 16);
        assert_eq!(graph_props_alloc_size(20), 32);
    }
}
