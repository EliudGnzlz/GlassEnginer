use ash::vk;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator};
use gpu_allocator::MemoryLocation;
use std::cell::Cell;
use std::sync::Arc;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum OffscreenError {
    #[error("Vulkan driver error: {0}")]
    Driver(#[from] vk::Result),
    #[error("GPU allocator error: {0}")]
    Allocator(#[from] gpu_allocator::AllocationError),
}

pub struct OffscreenTarget {
    pub device: Arc<ash::Device>,
    pub extent: vk::Extent2D,
    pub color_image: vk::Image,
    pub color_allocation: Option<Allocation>,
    pub color_view: vk::ImageView,
    pub depth_image: vk::Image,
    pub depth_allocation: Option<Allocation>,
    pub depth_view: vk::ImageView,
    pub sampler: vk::Sampler,
    pub render_pass: vk::RenderPass,
    pub framebuffer: vk::Framebuffer,
    /// Segundo render pass: idéntico al principal salvo `load_op = LOAD`
    /// en color y profundidad (el store es el del principal). Reanuda la
    /// pasada de vista tras el corte en la frontera transparente (R2-D).
    pub render_pass_load: vk::RenderPass,
    /// Framebuffer del pass de carga: las MISMAS vistas que `framebuffer`.
    pub framebuffer_load: vk::Framebuffer,
    /// Formato de color con el que se creó el objetivo (lo necesitan las
    /// SceneTextures para copiar con el mismo formato).
    pub color_format: vk::Format,
}

impl OffscreenTarget {
    pub fn new(
        device: Arc<ash::Device>,
        allocator: &mut Allocator,
        width: u32,
        height: u32,
    ) -> Result<Self, OffscreenError> {
        Self::with_format(device, allocator, width, height, vk::Format::R8G8B8A8_UNORM)
    }

    /// Igual que `new` pero con el formato de color elegido por el
    /// llamante. El bloque de gráficos (sombras + post) crea los
    /// objetivos de escena en `R16G16B16A16_SFLOAT` (lineal HDR, para
    /// que el bloom trabaje sobre brillos reales y el ACES viva en la
    /// pasada final) y los objetivos de presentación en el UNORM de
    /// siempre. El pase de profundidad es D32_SFLOAT_S8_UINT (stencil de miras).
    pub fn with_format(
        device: Arc<ash::Device>,
        allocator: &mut Allocator,
        width: u32,
        height: u32,
        color_format: vk::Format,
    ) -> Result<Self, OffscreenError> {
        let extent = vk::Extent2D { width, height };
        let depth_format = vk::Format::D32_SFLOAT_S8_UINT;

        // 1. Textura de Color Offscreen (Muestreable por UI / egui)
        let color_image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(color_format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_SRC,
            )
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);

        let color_image = unsafe { device.create_image(&color_image_info, None)? };
        let color_mem_reqs = unsafe { device.get_image_memory_requirements(color_image) };

        let color_allocation = allocator.allocate(&AllocationCreateDesc {
            name: "glass_offscreen_color",
            requirements: color_mem_reqs,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;

        unsafe {
            device.bind_image_memory(color_image, color_allocation.memory(), color_allocation.offset())?;
        }

        let color_view_info = vk::ImageViewCreateInfo::default()
            .image(color_image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(color_format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .base_mip_level(0)
                    .level_count(1)
                    .base_array_layer(0)
                    .layer_count(1),
            );
        let color_view = unsafe { device.create_image_view(&color_view_info, None)? };

        // 2. Textura de Profundidad Offscreen
        let depth_image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(depth_format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            // SAMPLED para poder muestrear la profundidad de escena desde
            // los nodos de grafo y TRANSFER_SRC para la copia del corte
            // R2-D (la profundidad no puede copiarse sin este usage).
            .usage(
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
                    | vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_SRC,
            )
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);

        let depth_image = unsafe { device.create_image(&depth_image_info, None)? };
        let depth_mem_reqs = unsafe { device.get_image_memory_requirements(depth_image) };

        let depth_allocation = allocator.allocate(&AllocationCreateDesc {
            name: "glass_offscreen_depth",
            requirements: depth_mem_reqs,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;

        unsafe {
            device.bind_image_memory(depth_image, depth_allocation.memory(), depth_allocation.offset())?;
        }

        let depth_view_info = vk::ImageViewCreateInfo::default()
            .image(depth_image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(depth_format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL)
                    .base_mip_level(0)
                    .level_count(1)
                    .base_array_layer(0)
                    .layer_count(1),
            );
        let depth_view = unsafe { device.create_image_view(&depth_view_info, None)? };

        // 3. Sampler para la textura
        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .mipmap_mode(vk::SamplerMipmapMode::LINEAR);
        let sampler = unsafe { device.create_sampler(&sampler_info, None)? };

        // 4. RenderPass desacoplado (salida: SHADER_READ_ONLY_OPTIMAL)
        let attachments = [
            // Color
            vk::AttachmentDescription::default()
                .format(color_format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
            // Depth
            vk::AttachmentDescription::default()
                .format(depth_format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                // STORE, no DONT_CARE: la profundidad se copia en el corte
                // R2-D después de `cmd_end_render_pass`, y con DONT_CARE su
                // contenido queda indefinido al cerrar el pass, de modo que
                // la copia devolvería basura.
                .store_op(vk::AttachmentStoreOp::STORE)
                // Stencil real (miras BIRP): se limpia a 0 con la
                // profundidad y se conserva para el pass de carga.
                .stencil_load_op(vk::AttachmentLoadOp::CLEAR)
                .stencil_store_op(vk::AttachmentStoreOp::STORE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
        ];

        let color_attachment_ref = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];

        let depth_attachment_ref = vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_attachment_ref)
            .depth_stencil_attachment(&depth_attachment_ref)];

        // H-P5-1: las dependencias son IDÉNTICAS a las del pase UI
        // (ui.rs) — la validación compara su contenido (VUID-00904:
        // el primer srcStageMask debe coincidir) y el framebuffer se
        // crea con este pase. La primera es la del pase UI tal cual:
        // vale para el 3D porque sus attachments son CLEAR con
        // initial UNDEFINED (no se carga nada previo: ni el color ni
        // la profundidad necesitan esperar escrituras anteriores).
        let dependencies = [
            vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                ),
            vk::SubpassDependency::default()
                .src_subpass(0)
                .dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ),
        ];

        let render_pass_info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses)
            .dependencies(&dependencies);

        let render_pass = unsafe { device.create_render_pass(&render_pass_info, None)? };
        // 4b. Render pass de CARGA (segunda subpasada del corte R2-D):
        // idéntico al principal salvo load_op = LOAD. Sus initialLayout
        // casan con el layout en el que queda cada imagen tras el corte:
        // color en SHADER_READ_ONLY_OPTIMAL (finalLayout del pass
        // principal) y profundidad en DEPTH_STENCIL_ATTACHMENT_OPTIMAL.
        // El stencil se carga igual que la profundidad: el corte
        // transparente no debe borrar la máscara de las miras.
        let attachments_load = [
            vk::AttachmentDescription::default()
                .format(color_format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
            vk::AttachmentDescription::default()
                .format(depth_format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::LOAD)
                .stencil_store_op(vk::AttachmentStoreOp::STORE)
                .initial_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
        ];

        let subpasses_load = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_attachment_ref)
            .depth_stencil_attachment(&depth_attachment_ref)];

        let dependencies_load = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            )
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            )
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )];

        let render_pass_load_info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments_load)
            .subpasses(&subpasses_load)
            .dependencies(&dependencies_load);

        let render_pass_load = unsafe { device.create_render_pass(&render_pass_load_info, None)? };

        // Framebuffer del pass de carga: mismas vistas que el principal.
        let fb_load_attachments = [color_view, depth_view];
        let fb_load_info = vk::FramebufferCreateInfo::default()
            .render_pass(render_pass_load)
            .attachments(&fb_load_attachments)
            .width(width)
            .height(height)
            .layers(1);
        let framebuffer_load = unsafe { device.create_framebuffer(&fb_load_info, None)? };

        // 5. Framebuffer Offscreen
        let fb_attachments = [color_view, depth_view];
        let fb_info = vk::FramebufferCreateInfo::default()
            .render_pass(render_pass)
            .attachments(&fb_attachments)
            .width(width)
            .height(height)
            .layers(1);
        let framebuffer = unsafe { device.create_framebuffer(&fb_info, None)? };

        log::info!(
            "OffscreenTarget creado: {}x{} | Color: {:?} | Depth: {:?}",
            width,
            height,
            color_format,
            depth_format
        );

        Ok(Self {
            device,
            extent,
            color_image,
            color_allocation: Some(color_allocation),
            color_view,
            depth_image,
            depth_allocation: Some(depth_allocation),
            depth_view,
            sampler,
            render_pass,
            framebuffer,
            render_pass_load,
            framebuffer_load,
            color_format,
        })
    }

    pub fn destroy(&mut self, allocator: &mut Allocator) {
        unsafe {
            self.device.destroy_framebuffer(self.framebuffer, None);
            self.device.destroy_render_pass(self.render_pass, None);
            self.device.destroy_framebuffer(self.framebuffer_load, None);
            self.device.destroy_render_pass(self.render_pass_load, None);
            self.device.destroy_sampler(self.sampler, None);
            self.device.destroy_image_view(self.color_view, None);
            self.device.destroy_image_view(self.depth_view, None);
            self.device.destroy_image(self.color_image, None);
            self.device.destroy_image(self.depth_image, None);
        }

        if let Some(alloc) = self.color_allocation.take() {
            allocator.free(alloc).unwrap_or(());
        }
        if let Some(alloc) = self.depth_allocation.take() {
            allocator.free(alloc).unwrap_or(());
        }
    }
}

/// Texturas de ESCENA de una vista (R2-D): copia del color y de la
/// profundidad del offscreen en la frontera transparente, más su
/// descriptor set del set 4. Vive en offscreen.rs para reutilizar
/// `OffscreenError` y el mismo patrón de asignación que OffscreenTarget.
pub struct SceneTextures {
    pub device: Arc<ash::Device>,
    pub extent: vk::Extent2D,
    pub color_format: vk::Format,
    pub color_image: vk::Image,
    pub color_allocation: Option<Allocation>,
    pub color_view: vk::ImageView,
    pub depth_image: vk::Image,
    pub depth_allocation: Option<Allocation>,
    pub depth_view: vk::ImageView,
    /// Sampler del color de escena (filtrado lineal).
    pub color_sampler: vk::Sampler,
    /// Sampler de la profundidad (NEAREST: filtrar D32 con LINEAR no
    /// aporta nada y ensucia la lectura de profundidad).
    pub depth_sampler: vk::Sampler,
    /// Pool dedicado de esta vista (1 set). Se destruye con el struct, así
    /// que recrear la vista no filtra descriptores ni pisa el set de la
    /// otra vista.
    pub descriptor_pool: vk::DescriptorPool,
    pub descriptor_set: vk::DescriptorSet,
    /// true solo si en esta pasada de vista se hizo el corte y la copia.
    /// Cell porque `record_view_pass` recibe &self.
    pub valid_this_frame: Cell<bool>,
}

impl SceneTextures {
    pub fn new(
        device: Arc<ash::Device>,
        allocator: &mut Allocator,
        set4_layout: vk::DescriptorSetLayout,
        width: u32,
        height: u32,
        color_format: vk::Format,
    ) -> Result<Self, OffscreenError> {
        let extent = vk::Extent2D { width, height };
        let depth_format = vk::Format::D32_SFLOAT_S8_UINT;

        // 1. Color de escena (destino de la copia y fuente del set 4).
        let color_image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(color_format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);

        let color_image = unsafe { device.create_image(&color_image_info, None)? };
        let color_mem_reqs = unsafe { device.get_image_memory_requirements(color_image) };
        let color_allocation = allocator.allocate(&AllocationCreateDesc {
            name: "glass_scene_color",
            requirements: color_mem_reqs,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        unsafe {
            device.bind_image_memory(
                color_image,
                color_allocation.memory(),
                color_allocation.offset(),
            )?;
        }

        let color_view = unsafe {
            device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(color_image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(color_format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .base_mip_level(0)
                            .level_count(1)
                            .base_array_layer(0)
                            .layer_count(1),
                    ),
                None,
            )?
        };

        // 2. Profundidad de escena.
        let depth_image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(depth_format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);

        let depth_image = unsafe { device.create_image(&depth_image_info, None)? };
        let depth_mem_reqs = unsafe { device.get_image_memory_requirements(depth_image) };
        let depth_allocation = allocator.allocate(&AllocationCreateDesc {
            name: "glass_scene_depth",
            requirements: depth_mem_reqs,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        unsafe {
            device.bind_image_memory(
                depth_image,
                depth_allocation.memory(),
                depth_allocation.offset(),
            )?;
        }

        let depth_view = unsafe {
            device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(depth_image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(depth_format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::DEPTH)
                            .base_mip_level(0)
                            .level_count(1)
                            .base_array_layer(0)
                            .layer_count(1),
                    ),
                None,
            )?
        };

        // 3. Samplers.
        let color_sampler = unsafe {
            device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .mipmap_mode(vk::SamplerMipmapMode::NEAREST),
                None,
            )?
        };
        let depth_sampler = unsafe {
            device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::NEAREST)
                    .min_filter(vk::Filter::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .mipmap_mode(vk::SamplerMipmapMode::NEAREST),
                None,
            )?
        };

        // 4. Pool dedicado + descriptor set del set 4.
        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(2)];
        let descriptor_pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                    .max_sets(1)
                    .pool_sizes(&pool_sizes),
                None,
            )?
        };

        let set_layouts = [set4_layout];
        let descriptor_set = unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&set_layouts),
            )?[0]
        };

        let color_desc = vk::DescriptorImageInfo::default()
            .sampler(color_sampler)
            .image_view(color_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let depth_desc = vk::DescriptorImageInfo::default()
            .sampler(depth_sampler)
            .image_view(depth_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);

        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(descriptor_set)
                .dst_binding(0)
                .dst_array_element(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .image_info(std::slice::from_ref(&color_desc)),
            vk::WriteDescriptorSet::default()
                .dst_set(descriptor_set)
                .dst_binding(1)
                .dst_array_element(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .image_info(std::slice::from_ref(&depth_desc)),
        ];
        unsafe { device.update_descriptor_sets(&writes, &[]) };

        log::info!(
            "SceneTextures creadas: {}x{} | Color: {:?} | Depth: {:?}",
            width,
            height,
            color_format,
            depth_format
        );

        Ok(Self {
            device,
            extent,
            color_format,
            color_image,
            color_allocation: Some(color_allocation),
            color_view,
            depth_image,
            depth_allocation: Some(depth_allocation),
            depth_view,
            color_sampler,
            depth_sampler,
            descriptor_pool,
            descriptor_set,
            valid_this_frame: Cell::new(false),
        })
    }

    pub fn destroy(&mut self, allocator: &mut Allocator) {
        unsafe {
            self.device.destroy_descriptor_pool(self.descriptor_pool, None);
            self.device.destroy_sampler(self.color_sampler, None);
            self.device.destroy_sampler(self.depth_sampler, None);
            self.device.destroy_image_view(self.color_view, None);
            self.device.destroy_image_view(self.depth_view, None);
            self.device.destroy_image(self.color_image, None);
            self.device.destroy_image(self.depth_image, None);
        }

        if let Some(alloc) = self.color_allocation.take() {
            allocator.free(alloc).unwrap_or(());
        }
        if let Some(alloc) = self.depth_allocation.take() {
            allocator.free(alloc).unwrap_or(());
        }
    }
}
