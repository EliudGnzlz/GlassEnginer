use ash::vk;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;

/// Soporte del dispositivo para `fillModeNonSolid` (lo fija el
/// contexto al crear el dispositivo lógico): sin él no se puede
/// crear el pipeline wireframe (POLYGON_MODE_LINE) y el flag de
/// la malla se degrada a relleno.
static FILL_MODE_NON_SOLID: AtomicBool = AtomicBool::new(false);

pub fn set_fill_mode_non_solid(soportado: bool) {
    FILL_MODE_NON_SOLID.store(soportado, Ordering::Relaxed);
}

pub fn fill_mode_non_solid() -> bool {
    FILL_MODE_NON_SOLID.load(Ordering::Relaxed)
}

#[derive(Error, Debug)]
pub enum PipelineError {
    #[error("Vulkan driver error: {0}")]
    Driver(#[from] vk::Result),
    #[error("Failed to load shader bytes")]
    ShaderLoadError,
}

/// Layouts de descriptores opcionales que enlaza una pipeline de
/// mallas: sombras, luces puntuales, lightmaps, IBL y mapas de
/// superficie (set 7, solo familia PBR). Viajan juntos porque todas
/// las variantes de pipeline los comparten (agrupados por el lint
/// too_many_arguments de Clippy).
#[derive(Clone, Copy, Default)]
pub struct MeshPipelineLayouts {
    pub shadow: Option<vk::DescriptorSetLayout>,
    pub point_lights: Option<vk::DescriptorSetLayout>,
    pub lm: Option<(vk::DescriptorSetLayout, vk::DescriptorSetLayout)>,
    pub ibl: Option<vk::DescriptorSetLayout>,
    /// Set 4 (texturas de escena: color + profundidad) en los pipelines
    /// de grafo cuyo grafo usa SceneColor/SceneDepth. En el PBR el set 4
    /// es el lightmap, pero un grafo nunca pide lm y el PBR nunca pide
    /// escena, así que el índice no colisiona en ningún pipeline.
    pub scene: Option<vk::DescriptorSetLayout>,
    /// Set 7 (mapas de superficie: normal, metálico-rugosidad,
    /// oclusión y emisivo): solo lo declara la familia PBR.
    pub material_maps: Option<vk::DescriptorSetLayout>,

}
pub struct GraphicsPipeline {
    pub device: Arc<ash::Device>,
    pub layout: vk::PipelineLayout,
    pub pipeline: vk::Pipeline,
    /// Layout del set 0 (sampler de la textura base), solo en los pipelines
    /// de malla (`new_mesh_pipeline`); el pipeline de pantalla completa no
    /// muestrea texturas por descriptor y lo deja en `None`.
    pub descriptor_set_layout: Option<vk::DescriptorSetLayout>,
    /// Layout del set 1 cuando el pipeline consume un set extra (hoy solo
    /// el pipeline con piel: el SSBO de matrices de articulación).
    /// `None` en todos los demás pipelines.
    pub joints_set_layout: Option<vk::DescriptorSetLayout>,
    /// Layout del set 1 en los pipelines de GRAFO: el UBO global
    /// `GraphGlobals` (punto de interacción). Es un set DISTINTO del de
    /// articulaciones aunque comparta índice: cada pipeline declara el
    /// suyo y el bucle de dibujo enlaza el que toca según el pipeline.
    /// `None` fuera de los pipelines de grafo.
    pub globals_set_layout: Option<vk::DescriptorSetLayout>,
    /// Layout del set 2 (UBO de frame + sampler de comparación del mapa
    /// de sombras) en los pipelines que reciben sombra: PBR y piel. El
    /// layout lo crea y posee `shadow::ShadowResources`; el pipeline
    /// solo lo referencia (no se destruye en el Drop, como el de
    /// globales de grafo). En los pipelines de grafo el set 2 es un UBO
    /// vacío de relleno (ver el módulo `shadow`).
    pub shadow_set_layout: Option<vk::DescriptorSetLayout>,
    /// Layout del set 3 (UBO de luces puntuales) en los pipelines que
    /// las aplican: PBR y piel. `None` en mallas Lambert, grafos y
    /// pantalla completa. El set lo posee el renderer y se enlaza en
    /// cada dibujo de esos pipelines.
    pub point_lights_set_layout: Option<vk::DescriptorSetLayout>,
    /// Sets 4 (textura del atlas) y 5 (UBO de grupos) del lightmap
    /// horneado: solo los pipelines cuyo fragmento es el PBR los
    /// declaran; el resto conserva su layout de siempre.
    pub lm_set_layouts: Option<(vk::DescriptorSetLayout, vk::DescriptorSetLayout)>,
    /// Set 6 (IBL de skybox): cubemap de entorno + UBO de parámetros.
    /// Solo los pipelines cuyo fragmento es el PBR lo declaran.
    pub ibl_set_layout: Option<vk::DescriptorSetLayout>,
    /// Set 4 (texturas de escena) en los pipelines de grafo que usan
    /// SceneColor/SceneDepth. `None` fuera de ellos; el bucle de dibujo
    /// enlaza el set solo cuando este layout existe.
    pub scene_set_layout: Option<vk::DescriptorSetLayout>,
    /// Set 7 (mapas de superficie: normal, metálico-rugosidad,
    /// oclusión y emisivo). Solo los pipelines de la familia PBR
    /// (opaco, variantes de material y piel) lo declaran.
    pub material_maps_set_layout: Option<vk::DescriptorSetLayout>,
}

/// Mezcla con la que se compone un pipeline de grafo (R1b-B1).
/// `Opaque` no es "mezcla opaca": es el pipeline sin mezcla de siempre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphBlend {
    Opaque,
    Alpha,
    Premultiply,
    Additive,
    Multiply,
}

/// Estado de pipeline resuelto de un material de grafo: lo único que
/// distingue a los pipelines de grafo entre sí. `legacy` reproduce bit a
/// bit los dos pipelines de siempre (opaco / transparente);
/// `from_sidecar` traduce los ajustes de un Master Stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphPipelineState {
    pub blend: GraphBlend,
    pub depth_write: bool,
    pub cull: vk::CullModeFlags,
}

/// Las etapas SPIR-V de un material de grafo al registrar su pipeline:
/// el fragmento es obligatorio; vértice, fragmento de sombra y vértice
/// de contorno son opcionales (sin etapa propia se usa la estándar).
#[derive(Debug, Clone, Copy)]
pub struct GraphPipelineSpv<'a> {
    pub vert: Option<&'a [u8]>,
    pub frag: &'a [u8],
    pub shadow_frag: Option<&'a [u8]>,
    pub outline_vert: Option<&'a [u8]>,
}

impl GraphPipelineState {
    /// Estado de los grafos legacy: opaco → {Opaque, escribe, sin
    /// culling}; transparente → {Alpha, no escribe, sin culling}. Es,
    /// literalmente, el `transparent: bool` de antes.
    pub fn legacy(transparent: bool) -> Self {
        if transparent {
            Self {
                blend: GraphBlend::Alpha,
                depth_write: false,
                cull: vk::CullModeFlags::NONE,
            }
        } else {
            Self {
                blend: GraphBlend::Opaque,
                depth_write: true,
                cull: vk::CullModeFlags::NONE,
            }
        }
    }

    /// Traduce el sidecar de un Master Stack. En superficie opaca el
    /// `blend` del JSON se ignora (no hay mezcla que aplicar);
    /// `DepthWrite::Auto` escribe en opaco y no escribe en transparente.
    pub fn from_sidecar(s: &glass_core::shader_graph::GraphPipelineSidecar) -> Self {
        use glass_core::shader_graph::{BlendMode, DepthWrite, RenderFace, SurfaceMode};

        let blend = match s.surface {
            SurfaceMode::Opaque => GraphBlend::Opaque,
            SurfaceMode::Transparent => match s.blend {
                BlendMode::Alpha => GraphBlend::Alpha,
                BlendMode::Premultiply => GraphBlend::Premultiply,
                BlendMode::Additive => GraphBlend::Additive,
                BlendMode::Multiply => GraphBlend::Multiply,
            },
        };

        let depth_write = match s.depth_write {
            DepthWrite::Auto => s.surface == SurfaceMode::Opaque,
            DepthWrite::On => true,
            DepthWrite::Off => false,
        };

        let cull = match s.render_face {
            RenderFace::Front => vk::CullModeFlags::BACK,
            RenderFace::Back => vk::CullModeFlags::FRONT,
            RenderFace::Both => vk::CullModeFlags::NONE,
        };

        Self {
            blend,
            depth_write,
            cull,
        }
    }

    /// Attachment de color del pipeline. En opaco solo se fija la
    /// máscara RGBA y `blend_enable(false)`: bit a bit el de hoy (los
    /// factores se quedan en su default y no los lee el driver).
    pub fn blend_attachment(&self) -> vk::PipelineColorBlendAttachmentState {
        let attachment = vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        match self.blend {
            GraphBlend::Opaque => attachment.blend_enable(false),
            GraphBlend::Alpha => attachment
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD),
            GraphBlend::Premultiply => attachment
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD),
            GraphBlend::Additive => attachment
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE)
                .alpha_blend_op(vk::BlendOp::ADD),
            GraphBlend::Multiply => attachment
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::DST_COLOR)
                .dst_color_blend_factor(vk::BlendFactor::ZERO)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ZERO)
                .alpha_blend_op(vk::BlendOp::ADD),
        }
    }
}

/// Constantes de especialización del fragmento de un grafo Master con
/// `allow_material_override` (interfaz §2.3): los valores efectivos del
/// grafo que el renderer fija al crear el pipeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphSpecConstants {
    pub alpha_clip: bool,
    pub receive_shadows: bool,
    pub alpha_clip_threshold: f32,

}


/// Factor de mezcla ShaderLab → Vulkan.
pub fn blend_factor(nombre: &str) -> vk::BlendFactor {
    match nombre {
        "Zero" => vk::BlendFactor::ZERO,
        "One" => vk::BlendFactor::ONE,
        "DstColor" => vk::BlendFactor::DST_COLOR,
        "SrcColor" => vk::BlendFactor::SRC_COLOR,
        "OneMinusDstColor" => vk::BlendFactor::ONE_MINUS_DST_COLOR,
        "SrcAlpha" => vk::BlendFactor::SRC_ALPHA,
        "OneMinusSrcColor" => vk::BlendFactor::ONE_MINUS_SRC_COLOR,
        "DstAlpha" => vk::BlendFactor::DST_ALPHA,
        "OneMinusDstAlpha" => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
        "SrcAlphaSaturate" => vk::BlendFactor::SRC_ALPHA_SATURATE,
        _ => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
    }
}

pub fn blend_op(nombre: &str) -> vk::BlendOp {
    match nombre {
        "Sub" => vk::BlendOp::SUBTRACT,
        "RevSub" => vk::BlendOp::REVERSE_SUBTRACT,
        "Min" => vk::BlendOp::MIN,
        "Max" => vk::BlendOp::MAX,
        _ => vk::BlendOp::ADD,
    }
}

/// Comparación ShaderLab (ZTest/Comp) → Vulkan. Ojo al orden de
/// operandos del stencil: Unity compara (ref & readMask) Comp
/// (buffer & readMask) y Vulkan compara ref contra buffer con la
/// misma semántica de CompareOp, así que el nombre viaja tal cual.
pub fn compare_op(nombre: &str) -> vk::CompareOp {
    match nombre {
        "Never" => vk::CompareOp::NEVER,
        "Less" => vk::CompareOp::LESS,
        "Equal" => vk::CompareOp::EQUAL,
        "Greater" => vk::CompareOp::GREATER,
        "NotEqual" => vk::CompareOp::NOT_EQUAL,
        "GEqual" => vk::CompareOp::GREATER_OR_EQUAL,
        "Always" => vk::CompareOp::ALWAYS,
        _ => vk::CompareOp::LESS_OR_EQUAL,
    }
}

pub fn stencil_op(nombre: &str) -> vk::StencilOp {
    match nombre {
        "Zero" => vk::StencilOp::ZERO,
        "Replace" => vk::StencilOp::REPLACE,
        "IncrSat" => vk::StencilOp::INCREMENT_AND_CLAMP,
        "DecrSat" => vk::StencilOp::DECREMENT_AND_CLAMP,
        "Invert" => vk::StencilOp::INVERT,
        "IncrWrap" => vk::StencilOp::INCREMENT_AND_WRAP,
        "DecrWrap" => vk::StencilOp::DECREMENT_AND_WRAP,
        _ => vk::StencilOp::KEEP,
    }
}

pub fn color_mask(nombre: &str) -> vk::ColorComponentFlags {
    if nombre == "0" {
        return vk::ColorComponentFlags::empty();
    }
    let mut m = vk::ColorComponentFlags::empty();
    if nombre.contains('R') { m |= vk::ColorComponentFlags::R; }
    if nombre.contains('G') { m |= vk::ColorComponentFlags::G; }
    if nombre.contains('B') { m |= vk::ColorComponentFlags::B; }
    if nombre.contains('A') { m |= vk::ColorComponentFlags::A; }
    if m.is_empty() { vk::ColorComponentFlags::RGBA } else { m }
}

pub fn cull_mode(nombre: &str) -> vk::CullModeFlags {
    match nombre {
        "back" => vk::CullModeFlags::BACK,
        "front" => vk::CullModeFlags::FRONT,
        _ => vk::CullModeFlags::NONE,
    }
}

/// Estado depth/stencil de un SurfaceState ShaderLab. La base
/// Comp/Pass/Fail/ZFail se aplica a la cara que se dibuja: front
/// con Cull Back/Off, back con Cull Front/Off (docs Unity); las
/// variantes Front/Back explícitas pisan su cara.
pub fn depth_stencil_de_superficie(
    e: &glass_core::SurfaceState,
) -> vk::PipelineDepthStencilStateCreateInfo<'static> {
    let cara = |comp: &str, pass: &str, fail: &str, zfail: &str| {
        vk::StencilOpState::default()
            .fail_op(stencil_op(fail))
            .pass_op(stencil_op(pass))
            .depth_fail_op(stencil_op(zfail))
            .compare_op(compare_op(comp))
            .compare_mask(e.stencil_read_mask)
            .write_mask(e.stencil_write_mask)
            .reference(e.stencil_ref)
    };
    let inerte = cara("Always", "Keep", "Keep", "Keep");
    let base = cara(&e.stencil_comp, &e.stencil_pass, &e.stencil_fail, &e.stencil_zfail);
    let front = if !e.stencil_comp_front.is_empty()
        || !e.stencil_pass_front.is_empty()
        || !e.stencil_fail_front.is_empty()
        || !e.stencil_zfail_front.is_empty()
    {
        cara(
            if e.stencil_comp_front.is_empty() { &e.stencil_comp } else { &e.stencil_comp_front },
            if e.stencil_pass_front.is_empty() { &e.stencil_pass } else { &e.stencil_pass_front },
            if e.stencil_fail_front.is_empty() { &e.stencil_fail } else { &e.stencil_fail_front },
            if e.stencil_zfail_front.is_empty() { &e.stencil_zfail } else { &e.stencil_zfail_front },
        )
    } else if e.cull == "front" {
        inerte
    } else {
        base
    };
    let back = if !e.stencil_comp_back.is_empty()
        || !e.stencil_pass_back.is_empty()
        || !e.stencil_fail_back.is_empty()
        || !e.stencil_zfail_back.is_empty()
    {
        cara(
            if e.stencil_comp_back.is_empty() { &e.stencil_comp } else { &e.stencil_comp_back },
            if e.stencil_pass_back.is_empty() { &e.stencil_pass } else { &e.stencil_pass_back },
            if e.stencil_fail_back.is_empty() { &e.stencil_fail } else { &e.stencil_fail_back },
            if e.stencil_zfail_back.is_empty() { &e.stencil_zfail } else { &e.stencil_zfail_back },
        )
    } else if e.cull == "front" || e.cull == "both" {
        base
    } else {
        inerte
    };
    vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(e.depth_write)
        .depth_compare_op(compare_op(&e.depth_test))
        .depth_bounds_test_enable(false)
        .stencil_test_enable(e.stencil_enabled)
        .front(front)
        .back(back)
}

/// Attachment de color de un SurfaceState ShaderLab.
pub fn blend_de_superficie(
    e: &glass_core::SurfaceState,
) -> vk::PipelineColorBlendAttachmentState {
    let attachment = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(color_mask(&e.color_mask));
    if e.blend_src.is_empty() {
        attachment.blend_enable(false)
    } else {
        attachment
            .blend_enable(true)
            .src_color_blend_factor(blend_factor(&e.blend_src))
            .dst_color_blend_factor(blend_factor(&e.blend_dst))
            .color_blend_op(blend_op(&e.blend_op))
            .src_alpha_blend_factor(blend_factor(&e.blend_src_alpha))
            .dst_alpha_blend_factor(blend_factor(&e.blend_dst_alpha))
            .alpha_blend_op(blend_op(&e.blend_op_alpha))
    }
}

impl GraphicsPipeline {
    pub fn new(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;

        let entry_point = c"main";

        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        // 1. Vertex Input (usamos gl_VertexIndex, no requiere buffers de vértices)
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default();

        // 2. Input Assembly
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        // 3. Dynamic Viewport & Scissor
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        // 4. Rasterizer
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(false);

        // 5. Multisampling
        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        // 6. Depth Stencil
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        // 7. Color Blending
        let color_blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(false)];

        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);

        // 8. Pipeline Layout
        let layout_info = vk::PipelineLayoutCreateInfo::default();
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        // 9. Pipeline Creation
        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        let pipeline = pipelines[0];

        // Limpiar módulos de shader una vez creado el pipeline
        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        log::info!("GraphicsPipeline creado exitosamente con depth-testing.");

        Ok(Self {
            device,
            layout,
            pipeline,
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    /// Crea un pipeline gráfico con soporte de atributos de vértices y matriz MVP (PushConstants) para mallas 3D
    pub fn new_mesh_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, false, layouts, None, false, None, None, None, vk::PolygonMode::FILL, None)
    }

    /// Gemelo WIREFRAME de `new_mesh_pipeline`: mismo vértice, mismo
    /// layout y mismos sets; el fragmento es el plano del modo
    /// wireframe y el rasterizador va en POLYGON_MODE_LINE, así la
    /// malla se dibuja por sus aristas. Exige el feature
    /// fillModeNonSolid del dispositivo (el llamador lo comprueba
    /// con `fill_mode_non_solid()` antes de crearla).
    pub fn new_mesh_pipeline_wireframe(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, false, layouts, None, false, None, None, None, vk::PolygonMode::LINE, None)
    }


    /// Gemelo INSTANCIADO de `new_mesh_pipeline` (opaco): mismo estado,
    /// mismos sets y mismo rango de push constants (256 B; el camino
    /// instanciado empuja solo 160 B). Añade el binding 1 por instancia
    /// (stride 96 B, `InstanceData`): locations 3..6 = columnas de la
    /// matriz de modelo, 7 = object_color, 8 = lm_params.
    pub fn new_mesh_pipeline_instanced(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, true, layouts, None, false, None, None, None, vk::PolygonMode::FILL, None)

    }

    /// Igual que `new_mesh_pipeline` pero transparente (mezcla por
    /// alfa y sin escritura de profundidad): la variante del PBR
    /// para los materiales con `transparent: true` (Materiales v1).
    pub fn new_mesh_pipeline_transparent(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, true, false, layouts, None, false, None, None, None, vk::PolygonMode::FILL, None)
    }

    /// Variante opaca con cull elegible: la familia de materiales PBR
    /// registra así sus variantes `_cull_back` / `_cull_front` (el
    /// registro es perezoso, ver `ensure_material_pipeline`).
    pub fn new_mesh_pipeline_cull(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        cull_mode: vk::CullModeFlags,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, false, layouts, None, false, Some(cull_mode), None, None, vk::PolygonMode::FILL, None)
    }

    /// Variante transparente (mezcla por alfa) con cull elegible.
    pub fn new_mesh_pipeline_transparent_cull(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        cull_mode: vk::CullModeFlags,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, true, false, layouts, None, false, Some(cull_mode), None, None, vk::PolygonMode::FILL, None)
    }

    /// Variante de mezcla personalizada (aditiva, multiplicativa…):
    /// los factores de color los fija el llamante y mandan sobre las
    /// ramas premultiplicada/transparente. Sin escritura de
    /// profundidad (la mezcla siempre ordena y se pinta encima).
    #[allow(clippy::too_many_arguments)]
    pub fn new_mesh_pipeline_mezcla(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        cull_mode: vk::CullModeFlags,
        src_color: vk::BlendFactor,
        dst_color: vk::BlendFactor,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(
            device,
            render_pass,
            vert_spv,
            frag_spv,
            None,
            false,
            false,
            layouts,
            None,
            false,
            Some(cull_mode),
            None,
            Some((src_color, dst_color)),
            vk::PolygonMode::FILL,
            None,
        )

    }

    /// Variante PREMULTIPLICADA (V7, quad del canvas): mezcla
    /// ONE / ONE_MINUS_SRC_ALPHA y sin escritura de profundidad,
    /// con test de profundidad activo. El color que llega ya es
    /// premultiplicado (la RT del canvas lo guarda así, igual que
    /// el pase Overlay); SRC_ALPHA lo oscurecería dos veces.
    /// El test de profundidad (LESS_OR_EQUAL) es lo que hace que
    /// un modelo entre la cámara y el canvas tape al canvas.
    /// P3 (V7): el cull es parámetro — los quads de canvas usan
    /// BACK (una sola cara, D5): la cara +Z de la malla es la
    /// frontal (CCW en local, igual que la cara +Z del cubo
    /// generado) y la −Z se descarta.
    pub fn new_mesh_pipeline_premultiplied(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        cull_mode: vk::CullModeFlags,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, false, layouts, None, true, Some(cull_mode), None, None, vk::PolygonMode::FILL, None)

    }

    /// Pipeline de material con estado de superficie ShaderLab
    /// (mezcla/máscara/profundidad/cull/stencil de Unity).
    pub fn new_mesh_pipeline_surface(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        estado: &glass_core::SurfaceState,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(device, render_pass, vert_spv, frag_spv, None, false, false, layouts, None, false, None, None, None, vk::PolygonMode::FILL, Some(estado.clone()))
    }

    /// Pipeline de un material de GRAFO: idéntico al de mallas (mismo
    /// formato de vértice, mismos push constants, mismo set 0) más el
    /// set 1 con el UBO global de los grafos (`GraphGlobals`), cuyo
    /// layout crea y posee el Renderer y se comparte entre todos los
    /// pipelines de grafo. Los shaders generados lo declaran siempre;
    /// los que no usan el nodo de interacción simplemente no lo leen.
    ///
    /// `state` fija mezcla, escritura de profundidad y culling. Los
    /// grafos legacy llegan con `GraphPipelineState::legacy(transparent)`,
    /// que reproduce bit a bit los dos estados de siempre (opaco, o
    /// mezcla alfa clásica y sin escritura de profundidad: el
    /// comportamiento de una calcomanía, se compone sobre lo ya dibujado
    /// y no ocluye a lo que venga detrás); los Master Stack llegan con el
    /// estado resuelto de su sidecar.
    #[allow(clippy::too_many_arguments)]
    pub fn new_graph_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        globals_set_layout: vk::DescriptorSetLayout,
        state: GraphPipelineState,
        layouts: MeshPipelineLayouts,
        spec: Option<GraphSpecConstants>,
    ) -> Result<Self, PipelineError> {
        Self::new_mesh_pipeline_impl(
            device,
            render_pass,
            vert_spv,
            frag_spv,
            Some(globals_set_layout),
            false,
            false,
            layouts,
            Some(state),
            false,
            None,
            spec,
            None,
            vk::PolygonMode::FILL,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_mesh_pipeline_impl(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        globals_set_layout: Option<vk::DescriptorSetLayout>,
        transparent: bool,
        instanced: bool,
        layouts: MeshPipelineLayouts,
        graph_state: Option<GraphPipelineState>,
        premultiplied: bool,
        cull_override: Option<vk::CullModeFlags>,
        spec: Option<GraphSpecConstants>,
        mezcla_factores: Option<(vk::BlendFactor, vk::BlendFactor)>,
        polygon_mode: vk::PolygonMode,
        superficie: Option<glass_core::SurfaceState>,
    ) -> Result<Self, PipelineError> {
        let MeshPipelineLayouts {
            shadow: shadow_set_layout,
            point_lights: point_lights_set_layout,
            lm: lm_set_layouts,
            ibl: ibl_set_layout,
            scene: scene_set_layout,
            material_maps: material_maps_layout,

        } = layouts;
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;

        let entry_point = c"main";

        // Especialización del fragmento (R2, §2.3): solo los grafos Master
        // con `allow_material_override` la llevan; el resto (spec == None)
        // crea el pipeline exactamente como hoy. Los datos, las entries y el
        // `SpecializationInfo` deben seguir vivos hasta
        // `create_graphics_pipelines`, así que son locales de esta función y
        // `shader_stages` solo les guarda punteros.
        let spec_data: [u32; 3] = match spec {
            Some(s) => [
                s.alpha_clip as u32,
                s.receive_shadows as u32,
                s.alpha_clip_threshold.to_bits(),
            ],
            None => [0u32; 3],
        };
        let spec_entries: [vk::SpecializationMapEntry; 3] = [
            vk::SpecializationMapEntry::default()
                .constant_id(0)
                .offset(0)
                .size(4),
            vk::SpecializationMapEntry::default()
                .constant_id(1)
                .offset(4)
                .size(4),
            vk::SpecializationMapEntry::default()
                .constant_id(2)
                .offset(8)
                .size(4),
        ];
        let spec_info = spec.map(|_| {
            vk::SpecializationInfo::default()
                .map_entries(&spec_entries)
                .data(bytemuck::cast_slice(&spec_data))
        });

        let mut frag_stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag_module)
            .name(entry_point);
        if let Some(info) = spec_info.as_ref() {
            frag_stage = frag_stage.specialization_info(info);
        }
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            frag_stage,
        ];

        let mut binding_descriptions = vec![vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];

        let mut attribute_descriptions = vec![
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(24),
            vk::VertexInputAttributeDescription::default()
                .location(9)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(32),
            // UV2 de lightmap (Vertex.uv2, offset 48).
            vk::VertexInputAttributeDescription::default()
                .location(10)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(48),
        ];

        // Camino instanciado: binding 1 por instancia con `InstanceData`
        // (96 B). Los offsets 0/16/32/48/64/80 están fijados por los
        // asserts const de renderer.rs. Sin `instanced`, el vertex input
        // queda bit a bit el de siempre.
        if instanced {
            binding_descriptions.push(
                vk::VertexInputBindingDescription::default()
                    .binding(1)
                    .stride(std::mem::size_of::<crate::renderer::InstanceData>() as u32)
                    .input_rate(vk::VertexInputRate::INSTANCE),
            );
            // Matriz de modelo: una location por columna (3..6).
            for col in 0..4u32 {
                attribute_descriptions.push(
                    vk::VertexInputAttributeDescription::default()
                        .location(3 + col)
                        .binding(1)
                        .format(vk::Format::R32G32B32A32_SFLOAT)
                        .offset(col * 16),
                );
            }
            // object_color.
            attribute_descriptions.push(
                vk::VertexInputAttributeDescription::default()
                    .location(7)
                    .binding(1)
                    .format(vk::Format::R32G32B32A32_SFLOAT)
                    .offset(64),
            );
            // lm_params.
            attribute_descriptions.push(
                vk::VertexInputAttributeDescription::default()
                    .location(8)
                    .binding(1)
                    .format(vk::Format::R32G32B32A32_SFLOAT)
                    .offset(80),
            );
        }

        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        // R1b-B1: el culling solo lo cambia un sidecar de Master Stack;
        // sin `graph_state` se queda en NONE, como siempre. V7: el
        // llamador puede forzarlo con `cull_override` (los quads del
        // canvas en el mundo usan BACK).
        let cull_mode = match cull_override {
            Some(c) => c,
            None => match (&superficie, graph_state) {
                (Some(e), _) => cull_mode(&e.cull),
                (None, Some(gs)) => gs.cull,
                (None, None) => vk::CullModeFlags::NONE,
            },
        };
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(polygon_mode)
            .line_width(1.0)
            .cull_mode(cull_mode)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        // Un pipeline transparente no escribe profundidad: sus
        // fragmentos semi-transparentes no deben ocluir a la geometría
        // que se dibuje después (si escribiera, las esquinas con alfa
        // 0 de un quad de espuma taparían lo de detrás con un cuadrado
        // invisible). El test de profundidad se queda: lo ya dibujado
        // (el agua, justo antes en el orden de la escena) sí lo ocluye.
        // R1b-B1: con `graph_state` manda el sidecar (`depth_write` ya
        // resuelto); sin él, no escribe si hay mezcla (`transparent` o
        // la variante premultiplicada de V7, por la misma razón, y su
        // test también se queda: es lo que ocluye el canvas contra los
        // modelos de la escena).
        let mezcla = transparent || premultiplied || mezcla_factores.is_some();
        let depth_write_enable = match graph_state {
            Some(gs) => gs.depth_write,
            None => !mezcla,
        };

        let depth_stencil = match &superficie {
            Some(e) => depth_stencil_de_superficie(e),
            None => vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(depth_write_enable)
                .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
                .depth_bounds_test_enable(false)
                .stencil_test_enable(false),
        };

        // Los factores de mezcla solo se fijan si hay mezcla: con
        // blend_enable(false) el estado opaco queda bit a bit el de
        // siempre.
        // R1b-B1: si hay `graph_state`, el attachment sale de él (con
        // los mismos factores para el caso legacy); sin él, la
        // construcción de siempre desde la mezcla. La variante
        // premultiplicada mezcla con factor de origen ONE porque el
        // color ya viene multiplicado por alfa (SRC_ALPHA lo
        // oscurecería dos veces, como en el pase UI).
        let blend_attachment = match (&superficie, graph_state) {
            (Some(e), _) => blend_de_superficie(e),
            (None, Some(gs)) => gs.blend_attachment(),
            (None, None) => {
                let mut legacy_attachment = vk::PipelineColorBlendAttachmentState::default()
                    .color_write_mask(vk::ColorComponentFlags::RGBA)
                    .blend_enable(mezcla);
                if mezcla {
                    // Factores personalizados (aditiva/multiplicativa
                    // de materiales) si el constructor los trae; si
                    // no, los de la variante pedida.
                    let (src, dst) = if let Some((s, d)) = mezcla_factores {
                        (s, d)
                    } else if premultiplied {
                        (vk::BlendFactor::ONE, vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                    } else {
                        (vk::BlendFactor::SRC_ALPHA, vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                    };
                    legacy_attachment = legacy_attachment
                        .src_color_blend_factor(src)
                        .dst_color_blend_factor(dst)
                        .color_blend_op(vk::BlendOp::ADD)
                        .src_alpha_blend_factor(vk::BlendFactor::ONE)
                        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                        .alpha_blend_op(vk::BlendOp::ADD);
                }
                legacy_attachment
            }
        };

        let color_blend_attachment = [blend_attachment];

        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];


        // Set 0: la(s) textura(s) muestreadas por el fragment shader.
        // El PBR y las mallas clásicas solo declaran baseColor (binding 0),
        // un único COMBINED_IMAGE_SAMPLER como siempre. Los pipelines de
        // grafo (globals_set_layout.is_some()) reservan 4 bindings
        // (0..=3) para las hasta 4 texturas que un grafo de shader puede
        // declarar; el grafo que solo use la 0 simplemente no enlaza las
        // demás, pero el layout debe reflejar el máximo posible.
        let sampler_bindings: Vec<vk::DescriptorSetLayoutBinding> = if globals_set_layout.is_some() {
            (0..=3)
                .map(|binding| {
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(binding)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                })
                .collect()
        } else {
            vec![vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)]
        };
        let set_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&sampler_bindings);
        let descriptor_set_layout =
            unsafe { device.create_descriptor_set_layout(&set_layout_info, None)? };
        // Set 0 siempre; el set 1 (globales de grafo) solo cuando el
        // llamante lo pide — el PBR y las mallas conservan su layout de
        // un solo set, byte a byte el comportamiento de siempre.
        let mut set_layouts = vec![descriptor_set_layout];
        if let Some(globals) = globals_set_layout {
            set_layouts.push(globals);
        }
        // Set 2 (sombras): en el PBR es el set real (UBO + sampler de
        // comparación); en los grafos, el UBO vacío de relleno. Los
        // pipelines sin este parámetro conservan su layout de siempre.
        if let Some(shadow) = shadow_set_layout {
            // Un pipeline de grafo ocupa el set 1 con sus globales; el
            // PBR no tiene set 1 pero su layout declara igualmente el
            // set 2 en la posición 2 — para eso el hueco del set 1 se
            // rellena con el MISMO layout de globales si el llamante lo
            // trae, o con un hueco vacío si no. El PBR nunca enlaza el
            // set 1: su shader no lo declara.
            if globals_set_layout.is_none() {
                // Hueco del set 1 para el PBR: se reutiliza el layout de
                // textura (nunca se enlaza ni se muestrea; solo ocupa
                // la posición para que el set 2 caiga en su índice).
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(shadow);
        }
        // Set 3 (luces puntuales): solo PBR. Si un llamante lo pidiera
        // sin set 2, el hueco se rellena como el del set 1 para que el
        // índice no se desplace.
        if let Some(pl) = point_lights_set_layout {
            if shadow_set_layout.is_none() {
                if globals_set_layout.is_none() {
                    set_layouts.push(descriptor_set_layout);
                }
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(pl);
        }
        // Set 4 (texturas de escena): solo los pipelines de grafo cuyo
        // grafo usa SceneColor/SceneDepth lo piden; el hueco se rellena
        // como en los sets anteriores para no desplazarlo.
        if let Some(scene) = scene_set_layout {
            while set_layouts.len() < 4 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(scene);
        }
        // Sets 4 y 5 (lightmap): solo el PBR los pide; los huecos se
        // rellenan como en los sets anteriores para no desplazarlos.
        if let Some((lm_tex, lm_data)) = lm_set_layouts {
            while set_layouts.len() < 4 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(lm_tex);
            set_layouts.push(lm_data);
        }

        // Set 6 (IBL): solo el PBR lo pide; huecos rellenados igual.
        if let Some(ibl) = ibl_set_layout {
            while set_layouts.len() < 6 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(ibl);
        }

        // Set 7 (mapas de superficie): solo la familia PBR lo pide;
        // los huecos se rellenan como en los sets anteriores.
        if let Some(mm) = material_maps_layout {
            while set_layouts.len() < 7 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(mm);
        }

        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: Some(descriptor_set_layout),
            joints_set_layout: None,
            globals_set_layout,
            shadow_set_layout,
            point_lights_set_layout,
            lm_set_layouts,
            ibl_set_layout,
            scene_set_layout,
            material_maps_set_layout: material_maps_layout,

        })
    }

    /// Pipeline de mallas CON piel: vértice `SkinnedVertex` (posición,
    /// normal, uv, articulaciones u16×4 en location 3, pesos f32×4 en
    /// location 4) y DOS sets — el 0 es la textura base con el MISMO
    /// contenido de layout que el del PBR normal (los sets de textura de
    /// la caché se enlazan tal cual) y el 1 es el SSBO de matrices de
    /// articulación, leído en la etapa de vértices. Mismos push constants
    /// y mismo fragment (pbr.frag) que el pipeline normal.
    pub fn new_skinned_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
    ) -> Result<Self, PipelineError> {
        Self::new_skinned_pipeline_impl(device, render_pass, vert_spv, frag_spv, layouts, None)
    }

    /// Piel con estado de superficie ShaderLab (arma con stencil
    /// NotEqual de la mira, transparentes con piel…).
    pub fn new_skinned_pipeline_surface(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        estado: &glass_core::SurfaceState,
    ) -> Result<Self, PipelineError> {
        Self::new_skinned_pipeline_impl(
            device, render_pass, vert_spv, frag_spv, layouts, Some(estado.clone()),
        )
    }

    fn new_skinned_pipeline_impl(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        layouts: MeshPipelineLayouts,
        superficie: Option<glass_core::SurfaceState>,
    ) -> Result<Self, PipelineError> {
        let MeshPipelineLayouts {
            shadow: shadow_set_layout,
            point_lights: point_lights_set_layout,
            lm: lm_set_layouts,
            ibl: ibl_set_layout,
            // La piel es PBR: nunca muestrea las texturas de escena.
            scene: _,
            material_maps: material_maps_layout,

        } = layouts;
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;

        let entry_point = c"main";

        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::SkinnedVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];

        // Los offsets son el contrato de mesh::SkinnedVertex (#[repr(C)]):
        // position 0, normal 12, uv 24, joints 32 (u16×4), weights 40.
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(24),
            vk::VertexInputAttributeDescription::default()
                .location(3)
                .binding(0)
                .format(vk::Format::R16G16B16A16_UINT)
                .offset(32),
            vk::VertexInputAttributeDescription::default()
                .location(4)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(40),
            vk::VertexInputAttributeDescription::default()
                .location(9)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(56),
        ];

        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(superficie.as_ref().map_or(vk::CullModeFlags::NONE, |e| cull_mode(&e.cull)))
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = match &superficie {
            Some(e) => depth_stencil_de_superficie(e),
            None => vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
                .depth_bounds_test_enable(false)
                .stencil_test_enable(false),
        };

        let color_blend_attachment = [match &superficie {
            Some(e) => blend_de_superficie(e),
            None => vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(vk::ColorComponentFlags::RGBA)
                .blend_enable(false),
        }];

        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        // Set 0: textura base, mismo layout que en new_mesh_pipeline.
        let sampler_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
        let set_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&sampler_binding);
        let descriptor_set_layout =
            unsafe { device.create_descriptor_set_layout(&set_layout_info, None)? };

        // Set 1: el SSBO de matrices de articulación (skin::JointBuffer).
        let joints_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX)];
        let joints_layout_info =
            vk::DescriptorSetLayoutCreateInfo::default().bindings(&joints_binding);
        let joints_set_layout =
            unsafe { device.create_descriptor_set_layout(&joints_layout_info, None)? };

        let mut set_layouts = vec![descriptor_set_layout, joints_set_layout];
        if let Some(shadow) = shadow_set_layout {
            set_layouts.push(shadow);
        }
        // Set 3 (luces puntuales): mismo UBO que el PBR; el fragmento es
        // compartido. Sin set 2 no puede haber set 3 (el llamante del
        // renderer siempre pasa ambos juntos).
        if let Some(pl) = point_lights_set_layout {
            set_layouts.push(pl);
        }
        // Sets 4 y 5 (lightmap): el fragmento es el mismo PBR.
        if let Some((lm_tex, lm_data)) = lm_set_layouts {
            while set_layouts.len() < 4 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(lm_tex);
            set_layouts.push(lm_data);
        }

        // Set 6 (IBL): solo el PBR lo pide; huecos rellenados igual.
        if let Some(ibl) = ibl_set_layout {
            while set_layouts.len() < 6 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(ibl);
        }

        // Set 7 (mapas de superficie): solo la familia PBR lo pide;
        // los huecos se rellenan como en los sets anteriores.
        if let Some(mm) = material_maps_layout {
            while set_layouts.len() < 7 {
                set_layouts.push(descriptor_set_layout);
            }
            set_layouts.push(mm);
        }

        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        log::info!("Pipeline CON PIEL creada (SkinnedVertex + SSBO de articulaciones)");

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: Some(descriptor_set_layout),
            joints_set_layout: Some(joints_set_layout),
            globals_set_layout: None,
            shadow_set_layout,
            point_lights_set_layout,
            lm_set_layouts,
            ibl_set_layout,
            scene_set_layout: None,
            material_maps_set_layout: material_maps_layout,

        })
    }


    /// Pipeline de SOLO PROFUNDIDAD para el pase del mapa de sombras:
    /// sin etapa de fragmento y sin attachments de color (el render pass
    /// de sombras no tiene ninguno). Reutiliza el vertex shader PBR — o
    /// el de piel si `skinned` — tal cual: su `gl_Position` sale de los
    /// mismos push constants de 208 B, con la MVP ya compuesta con la
    /// VP de la luz por quien graba el pase. El sesgo por hardware
    /// (constante 1,0 / pendiente 1,5) acompaña al sesgo manual del
    /// fragmento PBR. Sin culling: las caras traseras también escriben
    /// profundidad, como en el pase principal.
    ///
    /// Devuelve (pipeline, layout) CRUDOS: su dueño es
    /// `shadow::ShadowResources`, que los destruye — no caben en la
    /// forma de `GraphicsPipeline` sin inventar dueños compartidos.
    #[allow(clippy::too_many_arguments)]
    pub fn new_depth_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        skinned: bool,
        filler_set_layout: Option<vk::DescriptorSetLayout>,
        joints_set_layout: Option<vk::DescriptorSetLayout>,
    ) -> Result<(vk::Pipeline, vk::PipelineLayout), PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let entry_point = c"main";
        let shader_stages = [vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert_module)
            .name(entry_point)];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(if skinned {
                std::mem::size_of::<crate::mesh::SkinnedVertex>()
            } else {
                std::mem::size_of::<crate::mesh::Vertex>()
            } as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let mut attribute_descriptions = vec![
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(24),
        ];
        attribute_descriptions.push(
            vk::VertexInputAttributeDescription::default().location(9).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(if skinned { 56 } else { 32 }),
        );
        if !skinned {
            attribute_descriptions.push(
                vk::VertexInputAttributeDescription::default().location(10).binding(0).format(vk::Format::R32G32_SFLOAT).offset(48),
            );
        }
        if skinned {
            attribute_descriptions.push(
                vk::VertexInputAttributeDescription::default().location(3).binding(0).format(vk::Format::R16G16B16A16_UINT).offset(32),
            );
            attribute_descriptions.push(
                vk::VertexInputAttributeDescription::default().location(4).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(40),
            );
        }
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(true)
            .depth_bias_constant_factor(1.0)
            .depth_bias_slope_factor(1.5);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        // Sin attachments de color: el array vacío es el contrato con
        // el render pass de sombras (solo profundidad).
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&[]);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let mut set_layouts: Vec<vk::DescriptorSetLayout> = Vec::new();
        if skinned {
            // El vértice de piel lee las articulaciones del set 1; el
            // set 0 no lo declara ningún shader de vértice aquí, pero
            // ocupa su posición en el layout (relleno del llamante).
            if let (Some(filler), Some(joints)) = (filler_set_layout, joints_set_layout) {
                set_layouts.push(filler);
                set_layouts.push(joints);
            }
        }
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        unsafe { device.destroy_shader_module(vert_module, None) };
        Ok((pipelines[0], layout))
    }

    /// Pipeline de profundidad para los pases de sombra de un grafo
    /// (Fase 2S): la etapa de vértices es la del grafo (con sus
    /// GraphGlobals en el set 1) y el set 0 es el de texturas del grafo;
    /// sin fragmento (profundidad pura) o con el fragmento de recorte
    /// alfa de la propiedad `alpha_clip`.
    pub fn new_outline_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(24),
            vk::VertexInputAttributeDescription::default().location(9).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(32),
            vk::VertexInputAttributeDescription::default().location(10).binding(0).format(vk::Format::R32G32_SFLOAT).offset(48),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let viewports = [vk::Viewport::default()];
        let scissors = [vk::Rect2D::default()];
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::FRONT)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let color_blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachments);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts: [vk::DescriptorSetLayout; 0] = [];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }



    /// Pipeline de partículas (Fase 8P): vértices ya expandidos
    /// por la CPU (posición + color + uv), mezcla alfa clásica,
    /// prueba de profundidad SIN escritura y sin culling (los
    /// billboards rotan). Sin descriptor sets: solo el bloque de
    /// push constants de siempre (usa el campo mvp).
    /// Pipeline de líneas del editor (rejilla de la vista de escena):
    /// clon de la de partículas con topología LINE_LIST y vértice
    /// posición+color. Depth test LESS_OR_EQUAL sin escritura y mezcla
    /// alfa: los modelos tapan la rejilla, como en Unity.
    /// Pipeline del contorno de selección de la vista de Escena (casco
    /// invertido de la malla, como Unity): igual que `new_outline_pipeline`
    /// (cull FRONT, depth test LESS_OR_EQUAL, sin descriptor sets) pero SIN
    /// escritura de profundidad, para que el casco no tape nada dibujado
    /// después ni contamine la profundidad de la vista.
    pub fn new_selection_outline_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(24),
            vk::VertexInputAttributeDescription::default().location(9).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(32),
            vk::VertexInputAttributeDescription::default().location(10).binding(0).format(vk::Format::R32G32_SFLOAT).offset(48),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let viewports = [vk::Viewport::default()];
        let scissors = [vk::Rect2D::default()];
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::FRONT)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        // Única diferencia con el contorno toon: prueba SIN escritura.
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let color_blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachments);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts: [vk::DescriptorSetLayout; 0] = [];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    /// Pipeline del contorno de selección CON PIEL (outline_skinned.vert +
    /// outline.frag): vértice `SkinnedVertex`, cull FRONT, depth test
    /// LESS_OR_EQUAL sin escritura. Layout con set 0 (textura, mismas
    /// bindings que `new_skinned_pipeline`, para aceptar el mismo set del
    /// item) y set 1 (SSBO de articulaciones). Sin sombras, luces,
    /// lightmap ni IBL: el shader solo lee push constants y el set 1.
    pub fn new_selection_outline_skinned_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;

        let entry_point = c"main";

        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::SkinnedVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];

        // Los offsets son el contrato de mesh::SkinnedVertex (#[repr(C)]):
        // position 0, normal 12, uv 24, joints 32 (u16×4), weights 40.
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(24),
            vk::VertexInputAttributeDescription::default()
                .location(3)
                .binding(0)
                .format(vk::Format::R16G16B16A16_UINT)
                .offset(32),
            vk::VertexInputAttributeDescription::default()
                .location(4)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(40),
        ];

        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        // Casco invertido: se descartan las caras delanteras del casco
        // expandido y solo queda el borde que asoma tras la silueta.
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::FRONT)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let color_blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(false)];

        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        // Set 0: textura base, mismas bindings que new_skinned_pipeline
        // (el shader no la lee, pero el item trae ese set y se enlaza).
        let sampler_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
        let set_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&sampler_binding);
        let descriptor_set_layout =
            unsafe { device.create_descriptor_set_layout(&set_layout_info, None)? };

        // Set 1: el SSBO de matrices de articulación (skin::JointBuffer).
        let joints_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX)];
        let joints_layout_info =
            vk::DescriptorSetLayoutCreateInfo::default().bindings(&joints_binding);
        let joints_set_layout =
            unsafe { device.create_descriptor_set_layout(&joints_layout_info, None)? };

        let set_layouts = [descriptor_set_layout, joints_set_layout];

        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: Some(descriptor_set_layout),
            joints_set_layout: Some(joints_set_layout),
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    pub fn new_editor_line_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::renderer::EditorLineVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(12),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::LINE_LIST)
            .primitive_restart_enable(false);

        let viewports = [vk::Viewport::default()];
        let scissors = [vk::Rect2D::default()];
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let color_blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachments);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts: [vk::DescriptorSetLayout; 0] = [];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    pub fn new_particle_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::renderer::ParticleVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(28),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let viewports = [vk::Viewport::default()];
        let scissors = [vk::Rect2D::default()];
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let color_blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachments);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts: [vk::DescriptorSetLayout; 0] = [];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    pub fn new_depth_pipeline_graph(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: Option<&[u8]>,
        set0_layout: vk::DescriptorSetLayout,
        globals_layout: vk::DescriptorSetLayout,
        // B1-R8: cull efectivo del material. Legacy llega con NONE (el
        // comportamiento de siempre, bit a bit); un Master llega con su
        // cull efectivo: la silueta que proyecta sombra es la silueta
        // visible.
        cull: vk::CullModeFlags,
    ) -> Result<(vk::Pipeline, vk::PipelineLayout), PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = match frag_spv {
            Some(spv) => Some(Self::create_shader_module(&device, spv)?),
            None => None,
        };
        let entry_point = c"main";
        let mut shader_stages = vec![vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert_module)
            .name(entry_point)];
        if let Some(frag) = frag_module {
            shader_stages.push(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(frag)
                    .name(entry_point),
            );
        }

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = vec![
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(24),
            // Color de vértice: el vértice PBR/de grafo lo declara en
            // location 9 (VUID-Input-07904 si el pipeline no lo declara).
            vk::VertexInputAttributeDescription::default().location(9).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(32),
            vk::VertexInputAttributeDescription::default().location(10).binding(0).format(vk::Format::R32G32_SFLOAT).offset(48),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(cull)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(true)
            .depth_bias_constant_factor(1.0)
            .depth_bias_slope_factor(1.5);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        // Sin attachments de color: el array vacío es el contrato con
        // el render pass de sombras (solo profundidad).
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&[]);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts = [set0_layout, globals_layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        unsafe { device.destroy_shader_module(vert_module, None) };
        if let Some(frag) = frag_module {
            unsafe { device.destroy_shader_module(frag, None) };
        }
        Ok((pipelines[0], layout))
    }

    /// Pipeline de profundidad de la familia PBR con recorte alfa
    /// (vértice PBR + `depth_clip.frag`): la sombra del sol de un
    /// material PBR con `alpha_clip` se proyecta con él. Solo declara
    /// el set 0 (la textura base, de la que el depth_clip muestrea el
    /// alfa); el umbral llega en `material_params.x` del push. Espejo
    /// de `new_depth_pipeline_graph` con un único set y el fragmento
    /// obligatorio.
    pub fn new_depth_pipeline_pbr_clip(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        set0_layout: vk::DescriptorSetLayout,
    ) -> Result<(vk::Pipeline, vk::PipelineLayout), PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<crate::mesh::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default().location(0).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
            vk::VertexInputAttributeDescription::default().location(1).binding(0).format(vk::Format::R32G32B32_SFLOAT).offset(12),
            vk::VertexInputAttributeDescription::default().location(2).binding(0).format(vk::Format::R32G32_SFLOAT).offset(24),
            // Color de vértice: el vértice PBR/de grafo lo declara en
            // location 9 (VUID-Input-07904 si el pipeline no lo declara).
            vk::VertexInputAttributeDescription::default().location(9).binding(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(32),
            vk::VertexInputAttributeDescription::default().location(10).binding(0).format(vk::Format::R32G32_SFLOAT).offset(48),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(true)
            .depth_bias_constant_factor(1.0)
            .depth_bias_slope_factor(1.5);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        // Sin attachments de color: el array vacío es el contrato con
        // el render pass de sombras (solo profundidad).
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&[]);

        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(crate::renderer::MESH_PUSH_CONSTANTS_SIZE)];

        let set_layouts = [set0_layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };

        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];

        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }
        Ok((pipelines[0], layout))
    }



    /// Pipeline de pantalla completa para las pasadas del post
    /// (bright-pass, blur, final): sin entrada de vértices (el triángulo
    /// sale de `gl_VertexIndex`), sin test de profundidad, un set con
    /// dos texturas muestreadas y 32 B de push constants. El layout del
    /// set lo crea y posee `post::PostChain`.
    pub fn new_post_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
        set_layout: vk::DescriptorSetLayout,
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default();
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(false);
        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(false)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::ALWAYS)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);
        let color_blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(false)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);
        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(64)];
        let set_layouts = [set_layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };
        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];
        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }
        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,

        })
    }

    /// Pipeline del skybox procedural: triángulo de pantalla completa
    /// sin buffers ni descriptor sets, parámetros por push constants
    /// (128 B, solo fragmento). Prueba profundidad LESS_OR_EQUAL SIN
    /// escribir (el vértice sale a z = 1, el fondo): se dibuja tras el
    /// clear y antes de las mallas, que lo tapan con su profundidad.
    /// Es el `Cull Off ZWrite Off` del shader de Unity, con test para
    /// no pintar sobre geometría ya dibujada si el orden cambiara.
    pub fn new_skybox_pipeline(
        device: Arc<ash::Device>,
        render_pass: vk::RenderPass,
        vert_spv: &[u8],
        frag_spv: &[u8],
    ) -> Result<Self, PipelineError> {
        let vert_module = Self::create_shader_module(&device, vert_spv)?;
        let frag_module = Self::create_shader_module(&device, frag_spv)?;
        let entry_point = c"main";
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(entry_point),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default();
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(false);
        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);
        let color_blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(false)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color_blend_attachment);
        let push_constant_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(128)];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .push_constant_ranges(&push_constant_ranges);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };
        let pipeline_info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&shader_stages)
            .vertex_input_state(&vertex_input_info)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state_info)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .depth_stencil_state(&depth_stencil)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state_info)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0)];
        let pipelines = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &pipeline_info, None)
                .map_err(|(_, err)| PipelineError::Driver(err))?
        };
        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }
        Ok(Self {
            device,
            layout,
            pipeline: pipelines[0],
            descriptor_set_layout: None,
            joints_set_layout: None,
            globals_set_layout: None,
            shadow_set_layout: None,
            point_lights_set_layout: None,
            lm_set_layouts: None,
            ibl_set_layout: None,
            scene_set_layout: None,
            material_maps_set_layout: None,
        })
    }

    pub(crate) fn create_shader_module(
        device: &ash::Device,
        spv_bytes: &[u8],
    ) -> Result<vk::ShaderModule, PipelineError> {
        if !spv_bytes.len().is_multiple_of(4) {
            return Err(PipelineError::ShaderLoadError);
        }

        let words: Vec<u32> = spv_bytes
            .as_chunks::<4>().0.iter()
            .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect();

        let create_info = vk::ShaderModuleCreateInfo::default().code(&words);
        let module = unsafe { device.create_shader_module(&create_info, None)? };
        Ok(module)
    }
}

impl Drop for GraphicsPipeline {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            if let Some(set_layout) = self.descriptor_set_layout.take() {
                self.device.destroy_descriptor_set_layout(set_layout, None);
            }
            if let Some(joints_layout) = self.joints_set_layout.take() {
                self.device.destroy_descriptor_set_layout(joints_layout, None);
            }
        }
    }
}

#[cfg(test)]
mod tests_graph_pipeline_state {
    use super::*;
    use glass_core::shader_graph::{
        BlendMode, DepthWrite, GraphPipelineSidecar, RenderFace, SurfaceMode,
    };

    fn sidecar(
        surface: SurfaceMode,
        blend: BlendMode,
        depth_write: DepthWrite,
        render_face: RenderFace,
    ) -> GraphPipelineSidecar {
        GraphPipelineSidecar {
            surface,
            blend,
            depth_write,
            render_face,
            sort_priority: 0,
            // Campos R2-B con sus defaults semánticos (§2.2).
            material: glass_core::shader_graph::MaterialMode::Unlit,
            cast_shadows: false,
            receive_shadows: true,
            outline: false,
            alpha_clipping: false,
            alpha_clip_threshold: 0.5,
            allow_material_override: false,
        }
    }

    #[test]
    fn legacy_reproduce_los_dos_estados_de_siempre() {
        // R1b-B1: `legacy` es, literalmente, el `transparent: bool` de
        // antes: opaco escribe profundidad y no mezcla; transparente
        // mezcla alfa y no escribe. Sin culling en ambos.
        let opaco = GraphPipelineState::legacy(false);
        assert_eq!(opaco.blend, GraphBlend::Opaque);
        assert!(opaco.depth_write);
        assert_eq!(opaco.cull, vk::CullModeFlags::NONE);
        assert_eq!(opaco.blend_attachment().blend_enable, vk::FALSE);

        let transp = GraphPipelineState::legacy(true);
        assert_eq!(transp.blend, GraphBlend::Alpha);
        assert!(!transp.depth_write);
        assert_eq!(transp.cull, vk::CullModeFlags::NONE);
        let att = transp.blend_attachment();
        assert_eq!(att.blend_enable, vk::TRUE);
        assert_eq!(att.src_color_blend_factor, vk::BlendFactor::SRC_ALPHA);
        assert_eq!(att.dst_color_blend_factor, vk::BlendFactor::ONE_MINUS_SRC_ALPHA);
        assert_eq!(att.src_alpha_blend_factor, vk::BlendFactor::ONE);
        assert_eq!(att.dst_alpha_blend_factor, vk::BlendFactor::ONE_MINUS_SRC_ALPHA);
    }

    #[test]
    fn from_sidecar_mapea_superficie_mezcla_profundidad_y_caras() {
        // Opaco: el blend declarado se ignora; depth Auto = escribe;
        // caras Front = cull BACK.
        let s = GraphPipelineState::from_sidecar(&sidecar(
            SurfaceMode::Opaque,
            BlendMode::Additive,
            DepthWrite::Auto,
            RenderFace::Front,
        ));
        assert_eq!(s.blend, GraphBlend::Opaque);
        assert!(s.depth_write);
        assert_eq!(s.cull, vk::CullModeFlags::BACK);

        // Transparente con todo forzado: Premultiply, depth On, Back.
        let s = GraphPipelineState::from_sidecar(&sidecar(
            SurfaceMode::Transparent,
            BlendMode::Premultiply,
            DepthWrite::On,
            RenderFace::Back,
        ));
        assert_eq!(s.blend, GraphBlend::Premultiply);
        assert!(s.depth_write);
        assert_eq!(s.cull, vk::CullModeFlags::FRONT);

        // Transparente: depth Auto = NO escribe; Both = sin culling.
        let s = GraphPipelineState::from_sidecar(&sidecar(
            SurfaceMode::Transparent,
            BlendMode::Multiply,
            DepthWrite::Auto,
            RenderFace::Both,
        ));
        assert_eq!(s.blend, GraphBlend::Multiply);
        assert!(!s.depth_write);
        assert_eq!(s.cull, vk::CullModeFlags::NONE);
    }

    #[test]
    fn blend_attachment_factores_de_los_modos_nuevos() {
        let pre = GraphPipelineState {
            blend: GraphBlend::Premultiply,
            depth_write: false,
            cull: vk::CullModeFlags::NONE,
        }
        .blend_attachment();
        assert_eq!(pre.src_color_blend_factor, vk::BlendFactor::ONE);
        assert_eq!(pre.dst_color_blend_factor, vk::BlendFactor::ONE_MINUS_SRC_ALPHA);

        let add = GraphPipelineState {
            blend: GraphBlend::Additive,
            depth_write: false,
            cull: vk::CullModeFlags::NONE,
        }
        .blend_attachment();
        assert_eq!(add.src_color_blend_factor, vk::BlendFactor::SRC_ALPHA);
        assert_eq!(add.dst_color_blend_factor, vk::BlendFactor::ONE);

        let mul = GraphPipelineState {
            blend: GraphBlend::Multiply,
            depth_write: false,
            cull: vk::CullModeFlags::NONE,
        }
        .blend_attachment();
        assert_eq!(mul.src_color_blend_factor, vk::BlendFactor::DST_COLOR);
        assert_eq!(mul.dst_color_blend_factor, vk::BlendFactor::ZERO);
    }
}
