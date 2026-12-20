//! Cadena de post-procesado (bloque de gráficos: sombras + post):
//! bright-pass con bajada a 1/4 → copia a 1/4 (identidad; el blur vive en
//! el prefiltro y en la subida B-spline) → pasada final única (uber) con
//! subida B-spline del bloom, ACES, viñeta y grano.
//!
//! La escena 3D se dibuja LINEAL en un objetivo HDR
//! (`R16G16B16A16_SFLOAT`); esta cadena produce el objetivo LDR
//! (`R8G8B8A8_UNORM`) de siempre, que es lo que consumen la UI 2D, el
//! blit del standalone y egui — aguas abajo de aquí nada cambia. El
//! ACES (Narkowicz, exposición 1,5) vive SOLO en la pasada final; el
//! PBR sin post (flag desactivado) usa el gemelo `pbr_legacy.frag` con
//! el ACES dentro, como antes de este bloque.
//!
//! Ajuste en caliente por entorno (leído una vez al crear el renderer):
//! `GLASS_POST=0` apaga la cadena entera, `GLASS_SHADOWS=0` las
//! sombras, `GLASS_BLOOM=<f>` la intensidad del bloom,
//! `GLASS_VIGNETTE=<f>` la de la viñeta y `GLASS_GRAIN=<f>` la del
//! grano (0..1, 0 = sin grano).

use ash::vk;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator};
use gpu_allocator::MemoryLocation;
use std::sync::Arc;

use crate::offscreen::{OffscreenError, OffscreenTarget};
use crate::pipeline::{GraphicsPipeline, PipelineError};

const POST_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/post.vert.spv");
const POST_BRIGHT_SPV: &[u8] = include_bytes!("../../../assets/shaders/post_bright.frag.spv");
const POST_COPY_QUARTER_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/post_copy_quarter.frag.spv");
const POST_FINAL_SPV: &[u8] = include_bytes!("../../../assets/shaders/post_final.frag.spv");

/// Periodo de la semilla del grano animado (cabe exacto en un f32).
const GRAIN_SEED_PERIOD: u32 = 4096;

/// Parámetros de la cadena. Los valores por defecto son conservadores:
/// el bloom se nota en los brillos (fuego, especulares) sin lavar la
/// escena, y la viñeta solo se percibe en las esquinas.
#[derive(Clone, Copy, Debug)]
pub struct PostSettings {
    /// Umbral de luminancia lineal HDR para el bright-pass.
    pub threshold: f32,
    /// Rodilla suave del umbral.
    pub knee: f32,
    /// Intensidad con la que el bloom se suma a la escena.
    pub intensity: f32,
    /// Intensidad de la viñeta (0 = sin viñeta).
    pub vignette: f32,
    /// Exposición previa al ACES (la histórica del PBR: 1,5).
    pub exposure: f32,
    /// Intensidad del grano (0 = sin grano, 1 = máximo). No viene de la
    /// escena: solo del valor por defecto y de `GLASS_GRAIN`.
    pub grain: f32,
    /// Tonemapper PPSv2: 0 None, 1 Neutral, 2 ACES (heredado).
    pub tonemapper: i32,
    /// Color hacia el que mezcla la viñeta (negro = oscurecer, lo de
    /// siempre).
    pub vignette_color: [f32; 3],
    /// Saturación de color grading (-100..=100, 0 = neutro).
    pub saturation: f32,
    /// Contraste de color grading (-100..=100, 0 = neutro).
    pub contrast: f32,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            threshold: 1.0,
            knee: 0.5,
            intensity: 0.3,
            vignette: 0.22,
            exposure: 1.5,
            grain: 0.0,
            tonemapper: 2,
            vignette_color: [0.0, 0.0, 0.0],
            saturation: 0.0,
            contrast: 0.0,
        }
    }
}

impl PostSettings {
    /// Construye el post a partir de los valores resueltos de escena
    /// (G2: exposición/intensidad/viñeta; el resto, heredado). Tras
    /// aplicar los valores de escena, los overrides de entorno
    /// GLASS_* siguen mandando (misma semántica que antes).
    pub fn from_scene_values(exposure: f32, intensity: f32, vignette: f32) -> Self {
        let mut s = Self {
            intensity,
            vignette,
            exposure,
            ..Self::default()
        };
        Self::apply_env_overrides(&mut s);
        s
    }

    /// Construye el post desde el `ResolvedPost` completo de la escena
    /// (PPSv2: tonemapper, umbral de bloom, color de viñeta y
    /// saturación/contraste además de exposición/intensidad/viñeta).
    /// La rodilla del bloom sigue siendo constante del motor y los
    /// overrides GLASS_* siguen mandando tras la escena.
    pub fn from_resolved(p: &glass_core::scene::ResolvedPost) -> Self {
        let mut s = Self {
            threshold: p.bloom_threshold,
            intensity: p.intensity,
            vignette: p.vignette,
            exposure: p.exposure,
            tonemapper: p.tonemapper,
            vignette_color: p.vignette_color,
            saturation: p.saturation,
            contrast: p.contrast,
            ..Self::default()
        };
        Self::apply_env_overrides(&mut s);
        s
    }

    /// Sin escena (compatibilidad): valores heredados + overrides de
    /// entorno. Equivalente a `from_scene_values` con los LEGACY_POST_*.
    pub fn from_env() -> Self {
        let mut s = Self::default();
        Self::apply_env_overrides(&mut s);
        s
    }

    fn apply_env_overrides(s: &mut Self) {
        if let Ok(v) = std::env::var("GLASS_BLOOM") {
            if let Ok(f) = v.parse::<f32>() { s.intensity = f.max(0.0); }
        }
        if let Ok(v) = std::env::var("GLASS_BLOOM_THRESHOLD") {
            if let Ok(f) = v.parse::<f32>() { s.threshold = f.max(0.0); }
        }
        if let Ok(v) = std::env::var("GLASS_VIGNETTE") {
            if let Ok(f) = v.parse::<f32>() { s.vignette = f.clamp(0.0, 1.0); }
        }
        if let Ok(v) = std::env::var("GLASS_GRAIN") {
            if let Ok(f) = v.parse::<f32>() {
                if f.is_finite() { s.grain = f.clamp(0.0, 1.0); }
            }
        }
    }

    /// Mapa de los 16 floats (64 B):
    /// `params0 = [threshold, knee, intensity, vignette]`,
    /// `params1 = [grain_seed, 0 (reservado), exposure, grain]`,
    /// `params2 = [tonemapper, saturation, contrast, 0]`,
    /// `params3 = [vignette_color.rgb, 0]`.
    fn push_bytes(&self, grain_seed: f32) -> [u8; 64] {
        let params: [f32; 16] = [
            self.threshold,
            self.knee,
            self.intensity,
            self.vignette,
            grain_seed,
            0.0,
            self.exposure,
            self.grain,
            self.tonemapper as f32,
            self.saturation,
            self.contrast,
            0.0,
            self.vignette_color[0],
            self.vignette_color[1],
            self.vignette_color[2],
            0.0,
        ];
        bytemuck::bytes_of(&params).try_into().unwrap()
    }
}

/// Resolución de trabajo del bloom: un cuarto por eje de la de escena.
fn quarter_extent(scene_width: u32, scene_height: u32) -> (u32, u32) {
    ((scene_width / 4).max(1), (scene_height / 4).max(1))
}

/// Un objetivo intermedio de la cadena (color SFLOAT muestreable, sin
/// profundidad): bright-pass a 1/4 y bloom desenfocado a 1/4.
struct PostTarget {
    image: vk::Image,
    allocation: Option<Allocation>,
    view: vk::ImageView,
    sampler: vk::Sampler,
    framebuffer: vk::Framebuffer,
    extent: vk::Extent2D,
}

impl PostTarget {
    fn new(
        device: &ash::Device,
        allocator: &mut Allocator,
        render_pass: vk::RenderPass,
        width: u32,
        height: u32,
        name: &str,
    ) -> Result<Self, OffscreenError> {
        unsafe {
            let image_info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(vk::Format::R16G16B16A16_SFLOAT)
                .extent(vk::Extent3D { width, height, depth: 1 })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED)
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED);
            let image = device.create_image(&image_info, None)?;
            let mem_reqs = device.get_image_memory_requirements(image);
            let allocation = allocator.allocate(&AllocationCreateDesc {
                name,
                requirements: mem_reqs,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })?;
            device.bind_image_memory(image, allocation.memory(), allocation.offset())?;
            let view_info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk::Format::R16G16B16A16_SFLOAT)
                .subresource_range(
                    vk::ImageSubresourceRange::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .base_mip_level(0)
                        .level_count(1)
                        .base_array_layer(0)
                        .layer_count(1),
                );
            let view = device.create_image_view(&view_info, None)?;
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR);
            let sampler = device.create_sampler(&sampler_info, None)?;
            let attachments = [view];
            let fb_info = vk::FramebufferCreateInfo::default()
                .render_pass(render_pass)
                .attachments(&attachments)
                .width(width)
                .height(height)
                .layers(1);
            let framebuffer = device.create_framebuffer(&fb_info, None)?;
            Ok(Self {
                image,
                allocation: Some(allocation),
                view,
                sampler,
                framebuffer,
                extent: vk::Extent2D { width, height },
            })
        }
    }

    fn destroy(&mut self, device: &ash::Device, allocator: &mut Allocator) {
        unsafe {
            device.destroy_framebuffer(self.framebuffer, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            if let Some(a) = self.allocation.take() {
                allocator.free(a).ok();
            }
        }
    }
}

fn pipe_err(e: PipelineError) -> OffscreenError {
    match e {
        PipelineError::Driver(r) => OffscreenError::Driver(r),
        PipelineError::ShaderLoadError => {
            OffscreenError::Driver(vk::Result::ERROR_INITIALIZATION_FAILED)
        }
    }
}

/// La cadena completa. Posee sus tres pipelines, el render pass de los
/// objetivos intermedios y una pequeña caché de sets (las combinaciones
/// (fuente, auxiliar) son dos en la práctica: vista de escena y de
/// juego).
pub struct PostChain {
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    render_pass_small: vk::RenderPass,
    /// 0 = bright-pass a 1/4, 1 = bloom desenfocado a 1/4 (lo que lee
    /// la pasada final).
    targets: [PostTarget; 2],
    bright_pipeline: GraphicsPipeline,
    copy_pipeline: GraphicsPipeline,
    final_pipeline: GraphicsPipeline,
    sets: Vec<(vk::ImageView, vk::ImageView, vk::DescriptorSet)>,
    /// Contador de grabaciones; alimenta la semilla del grano animado.
    frame: u32,
}

impl PostChain {
    /// `scene_width/height`: la resolución de los objetivos de escena;
    /// los intermedios trabajan a un cuarto. `final_render_pass`: el del
    /// objetivo LDR de presentación, contra el que se crea el pipeline
    /// de la pasada final.
    pub fn new(
        device: Arc<ash::Device>,
        allocator: &mut Allocator,
        scene_width: u32,
        scene_height: u32,
        final_render_pass: vk::RenderPass,
    ) -> Result<Self, OffscreenError> {
        let (quarter_w, quarter_h) = quarter_extent(scene_width, scene_height);
        unsafe {
            // Set 0 del post: dos texturas muestreadas (escena y aux).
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
            let set_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
            let set_layout = device.create_descriptor_set_layout(&set_layout_info, None)?;
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(32)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(16);
            let pool = device.create_descriptor_pool(&pool_info, None)?;

            // Render pass de los objetivos intermedios: color SFLOAT,
            // sin profundidad, salida muestreable. Las dependencias
            // ordenan escritura→lectura entre pasadas de la cadena.
            let attachment = [vk::AttachmentDescription::default()
                .format(vk::Format::R16G16B16A16_SFLOAT)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let color_ref = [vk::AttachmentReference::default()
                .attachment(0)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
            let subpass = [vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&color_ref)];
            let dependencies = [
                vk::SubpassDependency::default()
                    .src_subpass(vk::SUBPASS_EXTERNAL)
                    .dst_subpass(0)
                    .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                    .src_access_mask(vk::AccessFlags::SHADER_READ)
                    .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                    .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
                vk::SubpassDependency::default()
                    .src_subpass(0)
                    .dst_subpass(vk::SUBPASS_EXTERNAL)
                    .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                    .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ),
            ];
            let pass_info = vk::RenderPassCreateInfo::default()
                .attachments(&attachment)
                .subpasses(&subpass)
                .dependencies(&dependencies);
            let render_pass_small = device.create_render_pass(&pass_info, None)?;

            let targets = [
                PostTarget::new(
                    &device,
                    allocator,
                    render_pass_small,
                    quarter_w,
                    quarter_h,
                    "post_bright_quarter",
                )?,
                PostTarget::new(
                    &device,
                    allocator,
                    render_pass_small,
                    quarter_w,
                    quarter_h,
                    "post_bloom_quarter",
                )?,
            ];

            let bright_pipeline = GraphicsPipeline::new_post_pipeline(
                device.clone(),
                render_pass_small,
                POST_VERT_SPV,
                POST_BRIGHT_SPV,
                set_layout,
            )
            .map_err(pipe_err)?;
            let copy_pipeline = GraphicsPipeline::new_post_pipeline(
                device.clone(),
                render_pass_small,
                POST_VERT_SPV,
                POST_COPY_QUARTER_SPV,
                set_layout,
            )
            .map_err(pipe_err)?;
            let final_pipeline = GraphicsPipeline::new_post_pipeline(
                device.clone(),
                final_render_pass,
                POST_VERT_SPV,
                POST_FINAL_SPV,
                set_layout,
            )
            .map_err(pipe_err)?;

            Ok(Self {
                set_layout,
                pool,
                render_pass_small,
                targets,
                bright_pipeline,
                copy_pipeline,
                final_pipeline,
                sets: Vec::new(),
                frame: 0,
            })
        }
    }

    fn set_for(
        &mut self,
        device: &ash::Device,
        src: (vk::ImageView, vk::Sampler),
        aux: (vk::ImageView, vk::Sampler),
    ) -> Result<vk::DescriptorSet, OffscreenError> {
        if let Some((_, _, set)) = self
            .sets
            .iter()
            .find(|(s, a, _)| *s == src.0 && *a == aux.0)
        {
            return Ok(*set);
        }
        let layouts = [self.set_layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.pool)
            .set_layouts(&layouts);
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info)? }
            .into_iter()
            .next()
            .ok_or(OffscreenError::Driver(vk::Result::ERROR_INITIALIZATION_FAILED))?;
        let infos = [
            [vk::DescriptorImageInfo::default()
                .sampler(src.1)
                .image_view(src.0)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)],
            [vk::DescriptorImageInfo::default()
                .sampler(aux.1)
                .image_view(aux.0)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)],
        ];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&infos[0]),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&infos[1]),
        ];
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        self.sets.push((src.0, aux.0, set));
        Ok(set)
    }

    /// Graba la cadena entera en `cmd` (ya comenzado): bright-pass con
    /// bajada a 1/4 y blur a 1/4 sobre los intermedios, y la pasada
    /// final (uber) sobre `dst`. `src` debe estar en
    /// SHADER_READ_ONLY_OPTIMAL (el layout final del pase 3D) y `dst`
    /// es un objetivo LDR cuyo render pass deja el mismo layout al
    /// salir.
    pub fn record(
        &mut self,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
        src: &OffscreenTarget,
        dst: &OffscreenTarget,
        settings: &PostSettings,
    ) -> Result<(), OffscreenError> {
        let src_pair = (src.color_view, src.sampler);
        let bright = (self.targets[0].view, self.targets[0].sampler);
        let bloom = (self.targets[1].view, self.targets[1].sampler);
        let set_bright = self.set_for(device, src_pair, src_pair)?;
        let set_copy = self.set_for(device, bright, bright)?;
        let set_final = self.set_for(device, src_pair, bloom)?;

        self.frame = self.frame.wrapping_add(1);
        let chain_push = settings.push_bytes(0.0);
        let final_push = settings.push_bytes((self.frame % GRAIN_SEED_PERIOD) as f32);

        unsafe {
            // 1) Bright-pass + bajada: escena HDR → intermedio 0 (1/4).
            self.pass(
                device,
                cmd,
                self.render_pass_small,
                self.targets[0].framebuffer,
                self.targets[0].extent,
                &self.bright_pipeline,
                set_bright,
                &chain_push,
            );
            // 2) Copia (identidad): intermedio 0 → intermedio 1 (1/4).
            //    El desenfoque vive en el prefiltro del pase 1 y en la
            //    subida B-spline del pase 3; este pase solo traslada.
            self.pass(
                device,
                cmd,
                self.render_pass_small,
                self.targets[1].framebuffer,
                self.targets[1].extent,
                &self.copy_pipeline,
                set_copy,
                &chain_push,
            );
            // 3) Uber: escena + bloom (subida B-spline) → ACES + viñeta
            //    + grano → objetivo LDR.
            self.pass(
                device,
                cmd,
                dst.render_pass,
                dst.framebuffer,
                dst.extent,
                &self.final_pipeline,
                set_final,
                &final_push,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn pass(
        &self,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
        render_pass: vk::RenderPass,
        framebuffer: vk::Framebuffer,
        extent: vk::Extent2D,
        pipeline: &GraphicsPipeline,
        set: vk::DescriptorSet,
        push: &[u8; 64],
    ) {
        // Dos valores: el destino final es el offscreen (color 0 +
        // profundidad 1, ambos CLEAR); con uno solo la validación
        // rechaza el begin (clearValueCount, NeoFPS med33). En los
        // intermedios de un solo attachment el segundo se ignora.
        let clear = [
            vk::ClearValue {
                color: vk::ClearColorValue { float32: [0.0, 0.0, 0.0, 1.0] },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
            },
        ];
        let begin_info = vk::RenderPassBeginInfo::default()
            .render_pass(render_pass)
            .framebuffer(framebuffer)
            .render_area(vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent,
            })
            .clear_values(&clear);
        device.cmd_begin_render_pass(cmd, &begin_info, vk::SubpassContents::INLINE);
        let viewport = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: extent.width as f32,
            height: extent.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        device.cmd_set_viewport(cmd, 0, &viewport);
        let scissor = [vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent,
        }];
        device.cmd_set_scissor(cmd, 0, &scissor);
        device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline.pipeline);
        device.cmd_bind_descriptor_sets(
            cmd,
            vk::PipelineBindPoint::GRAPHICS,
            pipeline.layout,
            0,
            &[set],
            &[],
        );
        device.cmd_push_constants(
            cmd,
            pipeline.layout,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
            0,
            push,
        );
        device.cmd_draw(cmd, 3, 1, 0, 0);
        device.cmd_end_render_pass(cmd);
    }

    pub fn destroy(&mut self, device: &ash::Device, allocator: &mut Allocator) {
        for t in self.targets.iter_mut() {
            t.destroy(device, allocator);
        }
        unsafe {
            device.destroy_render_pass(self.render_pass_small, None);
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

#[cfg(test)]
mod r7_tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializa los tests que tocan variables GLASS_* del proceso.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    const VARS: [&str; 4] = [
        "GLASS_BLOOM",
        "GLASS_BLOOM_THRESHOLD",
        "GLASS_VIGNETTE",
        "GLASS_GRAIN",
    ];

    fn clear_env() {
        for v in VARS {
            std::env::remove_var(v);
        }
    }

    #[test]
    fn glass_renderer_r7_defaults_match_history_and_grain_zero() {
        let s = PostSettings::default();
        assert_eq!(s.threshold, 1.0);
        assert_eq!(s.knee, 0.5);
        assert_eq!(s.intensity, 0.3);
        assert_eq!(s.vignette, 0.22);
        assert_eq!(s.exposure, 1.5);
        assert_eq!(s.grain, 0.0);
    }

    #[test]
    fn glass_renderer_r7_from_scene_values_without_env_has_no_grain() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let s = PostSettings::from_scene_values(2.0, 0.7, 0.1);
        assert_eq!(s.threshold, 1.0);
        assert_eq!(s.knee, 0.5);
        assert_eq!(s.exposure, 2.0);
        assert_eq!(s.intensity, 0.7);
        assert_eq!(s.vignette, 0.1);
        assert_eq!(s.grain, 0.0);
    }

    #[test]
    fn glass_renderer_r7_from_scene_values_keeps_env_grain() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        std::env::set_var("GLASS_GRAIN", "0.4");
        let s = PostSettings::from_scene_values(2.0, 0.7, 0.1);
        clear_env();
        assert_eq!(s.grain, 0.4);
        assert_eq!(s.exposure, 2.0);
        assert_eq!(s.intensity, 0.7);
        assert_eq!(s.vignette, 0.1);
    }

    #[test]
    fn glass_renderer_r7_env_grain_is_clamped() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        std::env::set_var("GLASS_GRAIN", "5");
        let high = PostSettings::from_env();
        std::env::set_var("GLASS_GRAIN", "-2");
        let low = PostSettings::from_env();
        clear_env();
        assert_eq!(high.grain, 1.0);
        assert_eq!(low.grain, 0.0);
    }

    #[test]
    fn glass_renderer_r7_invalid_grain_is_ignored() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        std::env::set_var("GLASS_BLOOM", "0.6");
        std::env::set_var("GLASS_GRAIN", "abc");
        let garbage = PostSettings::from_env();
        std::env::set_var("GLASS_GRAIN", "NaN");
        let nan = PostSettings::from_scene_values(1.5, 0.3, 0.22);
        clear_env();
        assert_eq!(garbage.grain, 0.0);
        assert_eq!(garbage.intensity, 0.6);
        assert_eq!(garbage.vignette, 0.22);
        assert_eq!(garbage.exposure, 1.5);
        assert_eq!(nan.grain, 0.0);
        assert_eq!(nan.intensity, 0.6);
    }

    #[test]
    fn glass_renderer_r7_push_bytes_layout() {
        let s = PostSettings {
            threshold: 1.25,
            knee: 0.4,
            intensity: 0.6,
            vignette: 0.3,
            exposure: 1.7,
            grain: 0.35,
            tonemapper: 1,
            vignette_color: [0.1, 0.2, 0.3],
            saturation: -20.0,
            contrast: 15.0,
        };
        let f: [f32; 16] = bytemuck::cast(s.push_bytes(7.0));
        assert_eq!(f[0], 1.25); // params0.x = threshold
        assert_eq!(f[1], 0.4); // params0.y = knee
        assert_eq!(f[2], 0.6); // params0.z = intensity
        assert_eq!(f[3], 0.3); // params0.w = vignette
        assert_eq!(f[4], 7.0); // params1.x = semilla de grano
        assert_eq!(f[5], 0.0); // params1.y = reservado
        assert_eq!(f[6], 1.7); // params1.z = exposure
        assert_eq!(f[7], 0.35); // params1.w = grain
        assert_eq!(f[8], 1.0); // params2.x = tonemapper
        assert_eq!(f[9], -20.0); // params2.y = saturation
        assert_eq!(f[10], 15.0); // params2.z = contrast
        assert_eq!(f[12], 0.1); // params3.rgb = vignette_color
        assert_eq!(f[13], 0.2);
        assert_eq!(f[14], 0.3);
    }

    #[test]
    fn post_from_resolved_carries_ppsv2_fields() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let mut e = glass_core::EntityData::new(1, "E".into(), vec!["Transform".into()]);
        e.post = Some(glass_core::scene::PostComponent {
            exposure: 0.5,
            intensity: 1.2,
            vignette: 0.4,
            tonemapper: 0,
            bloom_threshold: 0.8,
            vignette_color: [0.1, 0.0, 0.2],
            saturation: -20.0,
            contrast: 15.0,
        });
        let s = PostSettings::from_resolved(&glass_core::scene::resolve_post(&[e]));
        assert_eq!(s.exposure, 0.5);
        assert_eq!(s.intensity, 1.2);
        assert_eq!(s.threshold, 0.8);
        assert_eq!(s.tonemapper, 0);
        assert_eq!(s.vignette_color, [0.1, 0.0, 0.2]);
        assert_eq!(s.saturation, -20.0);
        assert_eq!(s.contrast, 15.0);
        // Legacy sin portador: ACES y umbral histórico.
        let s = PostSettings::from_resolved(&glass_core::scene::resolve_post(&[]));
        assert_eq!(s.tonemapper, 2);
        assert_eq!(s.threshold, 1.0);
        assert_eq!(s.exposure, 1.5);
    }

    #[test]
    fn glass_renderer_r7_quarter_extent() {
        assert_eq!(quarter_extent(1280, 720), (320, 180));
        assert_eq!(quarter_extent(1281, 719), (320, 179));
        assert_eq!(quarter_extent(3, 2), (1, 1));
    }
}
