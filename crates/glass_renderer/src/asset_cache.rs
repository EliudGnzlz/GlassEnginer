use crate::mesh::{GltfImageData, GltfMaterial, GpuMesh, GpuTexture, ImagenModelo, MeshLoader, PrimitiveRange, Vertex};
use ash::vk;
use gpu_allocator::vulkan::Allocator;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Contexto de subida de una textura: la cola y el pool de comandos
/// que ejecutan la copia y el layout del set donde se enlaza.
/// (Agrupado por el lint too_many_arguments de Clippy.)
pub struct TextureUpload {
    pub queue: vk::Queue,
    pub command_pool: vk::CommandPool,
    pub set_layout: vk::DescriptorSetLayout,
}

/// Parámetros de subida para texturas de datos (UNORM, sin compresión BC).
/// Agrupa la cola y el command pool para evitar firmas con demasiados
/// argumentos en `insert_data_texture` y `ensure_flat_normal_texture`.
/// Clave de la caché de sets de mapas de material (M2): las claves
/// (modelo o ruta, índice de imagen) de los 4 slots del set 7
/// [normal, MR, oclusión, emisivo]; None = respaldo neutro del slot.
pub type MaterialMapsKey = [Option<(String, usize)>; 4];

pub struct DataUpload {
    pub queue: vk::Queue,
    pub command_pool: vk::CommandPool,
}

/// Cotas locales (min, max) de un objeto del modelo, si las tiene.
pub type CotasObjeto = Option<([f32; 3], [f32; 3])>;

pub struct AssetCache {
/// Geometría CPU retenida de cada modelo importado (posiciones e
    /// índices, misma clave que `meshes`): la física la necesita para los
    /// colliders de malla de la Fase 1.5; sin esta copia, el LoadedModel
    /// se descarta tras la subida a GPU y la malla sería irrecuperable.
    pub geometries: HashMap<String, (Vec<[f32; 3]>, Vec<u32>)>,

    /// Vértices CPU completos por clave de modelo: el puente de mallas
    /// dinámicas (Mesh.colors32 de Unity) clona la malla de una entidad
    /// reescribiendo el color por vértice sin tocar la compartida.
    pub cpu_meshes: HashMap<String, (Vec<Vertex>, Vec<u32>)>,

    /// Cotas locales (min, max) de la geometría retenida, para el
    /// frustum culling de la Fase 2.
    pub bounds: HashMap<String, ([f32; 3], [f32; 3])>,
    pub meshes: HashMap<String, GpuMesh>,
    /// Mallas GPU de los modelos CON piel, bajo la misma clave que en
    /// `meshes`: misma geometría pero con el formato `SkinnedVertex`
    /// (articulaciones y pesos entrelazados) para el pipeline con piel.
    /// La entrada de `meshes` se mantiene como respaldo rígido.
    pub skinned_meshes: HashMap<String, GpuMesh>,
    /// La piel importada de cada modelo con piel (grafo de nodos,
    /// articulaciones y matrices inversas de unión), datos CPU.
    pub skins: HashMap<String, crate::skin::SkinData>,
    /// Los clips de animación importados de cada modelo con piel.
    pub animations: HashMap<String, Vec<crate::skin::AnimationClip>>,
    /// Materiales PBR importados de cada modelo, por la misma clave que
    /// `meshes`. Datos CPU: el render los lee para los push constants y la
    /// subida de texturas a GPU.
    pub materials: HashMap<String, Vec<GltfMaterial>>,
    /// Material principal (primera primitiva) de cada modelo, si lo tiene.
    pub primary_materials: HashMap<String, GltfMaterial>,
    /// Imágenes decodificadas (RGBA8) de cada modelo, para subir a GPU.
    pub images: HashMap<String, Vec<ImagenModelo>>,
    /// Rangos de índices por primitiva de cada modelo, por la misma clave
    /// que `meshes`: el bucle de dibujo emite un lote por primitiva, cada
    /// uno con su material y su textura.
    pub primitive_ranges: HashMap<String, Vec<PrimitiveRange>>,
    /// Objetos del documento por modelo (Fase 6): instancias y LOD.
    pub objects: HashMap<String, Vec<crate::mesh::ModelObject>>,
    /// Cotas locales por objeto del modelo (mismo orden que `objects`):
    /// una entidad-nodo se recorta por SU objeto, no por el modelo
    /// entero (sin esto, en una escena importada nada se descartaba).
    pub object_bounds: HashMap<String, Vec<CotasObjeto>>,
    /// Texturas ya subidas a VRAM, por (clave de modelo, índice de imagen
    /// dentro del .glb): cada material puede usar una imagen distinta.
    pub textures: HashMap<(String, usize), GpuTexture>,
    /// Descriptor set (set 0 del pipeline PBR) por (modelo, imagen).
    pub texture_sets: HashMap<(String, usize), vk::DescriptorSet>,
    /// Texturas de DATOS ya subidas a VRAM en formato UNORM (mapas de
    /// normal, metálico-rugosidad y oclusión), por la misma clave que
    /// `textures`. Viven aparte porque la misma imagen no puede tener
    /// dos vistas con formatos distintos sin formato mutable.
    pub data_textures: HashMap<(String, usize), GpuTexture>,
    /// La textura normal plana 1×1 (128,128,255,255) UNORM: el respaldo
    /// del binding 0 del set 7 cuando un material no trae mapa normal.
    flat_normal_texture: Option<GpuTexture>,
    /// Descriptor sets del set 7 (mapas de material) ya compuestos, por
    /// la tupla exacta de claves de los 4 slots.
    material_maps_sets: Mutex<HashMap<MaterialMapsKey, vk::DescriptorSet>>,
    /// Sets retirados de la caché pero NO liberados: un lote ya
    /// construido puede enlazarlos en frames en vuelo; liberarlos
    /// invalida el descriptor (VUID-vkCmdDraw-None-08114). Se
    /// liberan con el pool al destruir la caché.
    sets_retirados: Mutex<Vec<vk::DescriptorSet>>,
    /// Texturas reemplazadas sin destruir (misma razón: vistas
    /// enlazadas por sets/lotes en vuelo).
    texturas_retiradas: Vec<GpuTexture>,
    /// Set de la textura blanca 1×1 por defecto: lo que se enlaza cuando la
    /// entidad no tiene textura, para que el shader siempre tenga un set
    /// válido y el color plano se comporte como antes.
    pub default_set: Option<vk::DescriptorSet>,
    default_texture: Option<GpuTexture>,
    sampler: Option<vk::Sampler>,
    descriptor_pool: Option<vk::DescriptorPool>,
    /// Último instante (ms del reloj de la caché) en que cada modelo
    /// fue dibujado o insertado (para la expulsión de ociosos). Mutex
    /// interior: marcar uso debe ser posible con la caché en lectura
    /// compartida durante el bucle de dibujo.
    last_used: Mutex<HashMap<String, u64>>,
    /// Reloj de la caché en milisegundos REALES acumulados (la app lo
    /// avanza con el delta de tiempo de cada frame, no por frame): la
    /// ociosidad se mide contra tiempo de reloj, no contra frames —
    /// con el bucle sin capar, 600 frames podían ser 1-2 s y la
    /// expulsión devoraba modelos recién cargados (Bug I).
    now_ms: AtomicU64,
}

impl Default for AssetCache {
    fn default() -> Self {
        Self {
            geometries: HashMap::new(),
            cpu_meshes: HashMap::new(),
            bounds: HashMap::new(),
            meshes: HashMap::new(),
            skinned_meshes: HashMap::new(),
            skins: HashMap::new(),
            animations: HashMap::new(),
            materials: HashMap::new(),
            primary_materials: HashMap::new(),
            images: HashMap::new(),
            primitive_ranges: HashMap::new(),
            objects: HashMap::new(),
            object_bounds: HashMap::new(),
            textures: HashMap::new(),
            texture_sets: HashMap::new(),
            data_textures: HashMap::new(),
            flat_normal_texture: None,
            material_maps_sets: Mutex::new(HashMap::new()),
            sets_retirados: Mutex::new(Vec::new()),
            texturas_retiradas: Vec::new(),
            default_set: None,
            default_texture: None,
            sampler: None,
            descriptor_pool: None,
            last_used: Mutex::new(HashMap::new()),
            now_ms: AtomicU64::new(0),
        }
    }
}

impl AssetCache {
    pub fn new() -> Arc<RwLock<Self>> {
        Arc::new(RwLock::new(Self::default()))
    }

/// Retiene la geometría CPU de un modelo importado (la llama la app
    /// justo tras cargarlo, con la misma clave/stem que insert_mesh).
    pub fn insert_geometry(&mut self, name: impl Into<String>, model: &crate::mesh::LoadedModel) {
        let positions: Vec<[f32; 3]> = model.vertices.iter().map(|v| v.position).collect();
        let name = name.into();
        if let Some(first) = positions.first() {
            let mut min = *first;
            let mut max = *first;
            for p in &positions[1..] {
                min[0] = min[0].min(p[0]);
                min[1] = min[1].min(p[1]);
                min[2] = min[2].min(p[2]);
                max[0] = max[0].max(p[0]);
                max[1] = max[1].max(p[1]);
                max[2] = max[2].max(p[2]);
            }
            self.bounds.insert(name.clone(), (min, max));
        }
        self.geometries.insert(name.clone(), (positions, model.indices.clone()));
        self.cpu_meshes
            .insert(name.clone(), (model.vertices.clone(), model.indices.clone()));
        self.recalcular_object_bounds(&name);
        // (no tocar touch(): la geometría sigue el ciclo de vida del modelo;
        // si la entrada GPU se expulsa por inactividad, la geometría debe
        // expulsarse en el mismo sitio: ver evict_idle.)
    }

    /// Retiene los vértices CPU de una primitiva generada (quad, cubo…):
    /// misma clave que su malla GPU, para el clon dinámico de colors32.
    pub fn insert_cpu_mesh(
        &mut self,
        name: impl Into<String>,
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
    ) {
        self.cpu_meshes.insert(name.into(), (vertices, indices));
    }

    /// Recalcula las cotas por objeto si geometría, rangos y objetos
    /// ya están registrados (se llama al insertar cualquiera de ellos).
    fn recalcular_object_bounds(&mut self, key: &str) {
        let (Some((posiciones, indices)), Some(rangos), Some(objetos)) = (
            self.geometries.get(key),
            self.primitive_ranges.get(key),
            self.objects.get(key),
        ) else { return };
        let cotas: Vec<Option<([f32; 3], [f32; 3])>> = objetos.iter().map(|obj| {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            let mut hay = false;
            for &r in &obj.ranges {
                let Some(rango) = rangos.get(r) else { continue };
                let ini = rango.first_index as usize;
                let fin = ini.saturating_add(rango.index_count as usize).min(indices.len());
                for &idx in &indices[ini..fin] {
                    if let Some(p) = posiciones.get(idx as usize) {
                        hay = true;
                        for a in 0..3 { min[a] = min[a].min(p[a]); max[a] = max[a].max(p[a]); }
                    }
                }
            }
            hay.then_some((min, max))
        }).collect();
        self.object_bounds.insert(key.to_string(), cotas);
    }

    /// Geometría CPU de UN objeto del modelo (para el collider de
    /// malla de su entidad-nodo): el objeto explícito de la malla o,
    /// si no, el que se llama como la entidad (con sufijo « (n)» de
    /// duplicado recortado). Sin objeto resoluble en un modelo de
    /// varios objetos devuelve None: usar el modelo entero le daba a
    /// cada prop el collider de todo el nivel (AABB de 116 m,
    /// 4.940 pares de contacto y el step de física sin volver).
    ///
    /// Los vértices salen en espacio LOCAL del objeto, como el
    /// `Mesh` de un MeshCollider de Unity: la fusión del cargador
    /// hornea la transformación global del nodo en las posiciones
    /// retenidas, así que aquí se deshace con su inversa afín y es
    /// el Transform de la entidad quien coloca el collider. Sin
    /// deshacerla, el collider quedaba desplazado por el layout del
    /// documento (medido en NeoFPS: el detail del blanco, +40 m en
    /// x, invisible para las balas aunque el rough sí se movía).
    pub fn object_geometry(
        &self,
        model: &str,
        object: Option<&str>,
        entity_name: &str,
    ) -> Option<(Vec<[f32; 3]>, Vec<u32>)> {
        let (posiciones, indices) = self.geometries.get(model)?;
        let objetos = self.objects.get(model);
        let Some(objetos) = objetos.filter(|o| o.len() > 1) else {
            // Un solo objeto (o ninguno registrado): geometría entera,
            // también a espacio local si su nodo traía transform.
            let inversa = objetos
                .and_then(|o| o.first())
                .and_then(|o| glass_core::math::mat4_inverse_affine(o.transform));
            let explicito = object.is_some_and(|o| !o.is_empty());
            let verts = match inversa {
                Some(inv) => posiciones
                    .iter()
                    .map(|p| {
                        let local = glass_core::math::mat4_transform_point(inv, *p);
                        // Objeto explícito de importación Unity: el
                        // local GLB (FBX) es Ry180 respecto al local
                        // Unity convertido; mismo giro que el dibujo.
                        if explicito {
                            [-local[0], local[1], -local[2]]
                        } else {
                            local
                        }
                    })
                    .collect(),
                None => posiciones.clone(),
            };
            return Some((verts, indices.clone()));
        };
        let base = entity_name
            .rsplit_once(" (")
            .filter(|(_, sufijo)| sufijo.trim_end_matches(')').chars().all(|c| c.is_ascii_digit()))
            .map(|(b, _)| b)
            .unwrap_or(entity_name);
        let obj = object
            .and_then(|nombre| objetos.iter().find(|o| o.name == nombre || o.mesh_name == nombre))
            .or_else(|| objetos.iter().find(|o| o.name == entity_name || o.mesh_name == entity_name))
            .or_else(|| objetos.iter().find(|o| o.name == base || o.mesh_name == base))?;
        let rangos = self.primitive_ranges.get(model)?;
        let inversa = glass_core::math::mat4_inverse_affine(obj.transform);
        let mut verts: Vec<[f32; 3]> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for &r in &obj.ranges {
            let Some(rango) = rangos.get(r) else { continue };
            let ini = rango.first_index as usize;
            let fin = ini.saturating_add(rango.index_count as usize).min(indices.len());
            for &i in &indices[ini..fin] {
                let nuevo = *remap.entry(i).or_insert_with(|| {
                    let p = *posiciones.get(i as usize).unwrap_or(&[0.0; 3]);
                    verts.push(match inversa {
                        Some(inv) => {
                            let local = glass_core::math::mat4_transform_point(inv, p);
                            if object.is_some_and(|o| !o.is_empty()) {
                                [-local[0], local[1], -local[2]]
                            } else {
                                local
                            }
                        }
                        None => p,
                    });
                    (verts.len() - 1) as u32
                });
                idx.push(nuevo);
            }
        }
        (!idx.is_empty()).then_some((verts, idx))
    }

    /// Cotas locales del objeto `idx` del modelo, si se calcularon.
    pub fn object_bounds(&self, name: &str, idx: usize) -> Option<([f32; 3], [f32; 3])> {
        self.object_bounds.get(name)?.get(idx).copied().flatten()
    }

    /// Registra cotas locales (min, max) sin exigir la geometría CPU
    /// completa (primitivas integradas: generadas en memoria, nunca
    /// cargadas vía insert_geometry). No toca `geometries`.
    pub fn insert_bounds(&mut self, name: impl Into<String>, min: [f32; 3], max: [f32; 3]) {
        self.bounds.insert(name.into(), (min, max));
    }

    /// Geometría retenida de un modelo, si la hay.
    pub fn geometry(&self, name: &str) -> Option<&(Vec<[f32; 3]>, Vec<u32>)> {
        self.geometries.get(name)
    }

    /// Cotas locales (min, max) de la geometría retenida de un modelo.
    pub fn bounds(&self, name: &str) -> Option<([f32; 3], [f32; 3])> {
        self.bounds.get(name).copied()
    }

    /// Copia de todas las cotas locales registradas (clave → (min, max)).
    /// La consume el editor para picking y caja de selección: es un mapa
    /// pequeño (una entrada por malla distinta) y se refresca por frame.
    pub fn bounds_snapshot(&self) -> std::collections::HashMap<String, ([f32; 3], [f32; 3])> {
        self.bounds.clone()
    }

    pub fn insert_mesh(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        name: impl Into<String>,
        mesh: GpuMesh,
    ) {
        let key = name.into();
        // Si ya existía una malla con ese nombre, liberar los recursos VRAM anteriores limpiamente
        if let Some(mut old_mesh) = self.meshes.insert(key.clone(), mesh) {
            log::info!("Reemplazando malla '{}' en VRAM (Recarga en caliente)", key);
            old_mesh.destroy(device, allocator);
        } else {
            log::info!("Malla '{}' registrada en AssetCache", key);
        }
        self.touch(&key);
    }

    /// Registra la malla CON PIEL de un modelo (formato `SkinnedVertex`),
    /// con la misma semántica de reemplazo que `insert_mesh`: la anterior
    /// se destruye (recarga en caliente de un rig editado en Blender).
    pub fn insert_skinned_mesh(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        name: impl Into<String>,
        mesh: GpuMesh,
    ) {
        let key = name.into();
        if let Some(mut old_mesh) = self.skinned_meshes.insert(key.clone(), mesh) {
            log::info!("Reemplazando malla con piel '{}' en VRAM (Recarga en caliente)", key);
            old_mesh.destroy(device, allocator);
        }
        self.touch(&key);
    }

    /// Registra la piel y los clips de un modelo importado, bajo la misma
    /// clave que sus mallas.
    pub fn insert_skin_data(
        &mut self,
        name: impl Into<String>,
        skin: crate::skin::SkinData,
        animations: Vec<crate::skin::AnimationClip>,
    ) {
        let key = name.into();
        self.skins.insert(key.clone(), skin);
        self.animations.insert(key, animations);
    }

    /// Retira la piel de un modelo: destruye su malla con piel y olvida
    /// la piel y los clips. La usa la recarga en caliente cuando el
    /// modelo nuevo ya no trae piel: sin esto, los datos viejos
    /// sobrevivían en caché y la entidad se seguía dibujando por la
    /// vía con piel con la malla y las articulaciones del modelo
    /// anterior (en pantalla no se veía nada).
    pub fn remove_skin(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        name: &str,
    ) {
        if let Some(mut mesh) = self.skinned_meshes.remove(name) {
            mesh.destroy(device, allocator);
        }
        self.skins.remove(name);
        self.animations.remove(name);
    }

    /// Registra los datos CPU de un modelo importado (materiales e imágenes)
    /// bajo la misma clave que su malla GPU.
    pub fn insert_model_data(
        &mut self,
        name: impl Into<String>,
        materials: Vec<GltfMaterial>,
        primary_material: Option<GltfMaterial>,
        images: Vec<ImagenModelo>,
        primitive_ranges: Vec<PrimitiveRange>,
        objects: Vec<crate::mesh::ModelObject>,
    ) {
        let key = name.into();
        if let Some(mat) = primary_material {
            self.primary_materials.insert(key.clone(), mat);
        } else {
            self.primary_materials.remove(&key);
        }
        self.materials.insert(key.clone(), materials);
        self.images.insert(key.clone(), images);
        self.primitive_ranges.insert(key.clone(), primitive_ranges);
        self.objects.insert(key.clone(), objects);
        self.recalcular_object_bounds(&key);
        self.touch(&key);
    }

    /// Crea (una sola vez) el sampler y el pool de descriptores compartidos.
    fn ensure_descriptor_infra(&mut self, device: &ash::Device) {
        if self.sampler.is_none() {
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                // Mip-maps activos: las texturas suben con su cadena
                // completa (ver MeshLoader::upload_texture_to_gpu) y el
                // sampler compartido la recorre con filtrado trilineal.
                // El LOD máximo alto es seguro: cada vista limita los
                // niveles a los que su imagen realmente tiene.
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .max_lod(16.0)
                // REPEAT y no CLAMP: el tiling de los materiales
                // (Materiales v1) multiplica la UV más allá de 1 y
                // con clamp estiraría el téxel del borde en vez de
                // repetir. Es además el modo por defecto de glTF
                // cuando el archivo no declara sampler.
                .address_mode_u(vk::SamplerAddressMode::REPEAT)
                .address_mode_v(vk::SamplerAddressMode::REPEAT)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
            self.sampler = unsafe { device.create_sampler(&sampler_info, None).ok() };
        }
        if self.descriptor_pool.is_none() {
            // 4096 descriptores / 2048 sets: con 256, un mundo procedural
            // con muchos modelos texturizados agotaba el pool y las texturas
            // caían en silencio a la blanca por defecto (solo quedaba el log
            // de error). Los sets de mapas de material (set 7) y los de
            // grafos consumen 4 descriptores cada uno, duplicando la demanda
            // respecto a la caché de texturas base.
            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(4096)];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                .pool_sizes(&pool_sizes)
                .max_sets(2048);
            self.descriptor_pool = unsafe { device.create_descriptor_pool(&pool_info, None).ok() };
        }
    }
    /// Reserva un descriptor set nuevo para `layout` y lo apunta a la vista
    /// dada con el sampler compartido. Devuelve None si no hay pool.
    fn allocate_and_write_set(
        &mut self,
        device: &ash::Device,
        layout: vk::DescriptorSetLayout,
        image_view: vk::ImageView,
    ) -> Option<vk::DescriptorSet> {
        let pool = self.descriptor_pool?;
        let sampler = self.sampler?;
        let layouts = [layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info).ok()?.into_iter().next()? };
        let image_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(image_view)
            .sampler(sampler)];
        let write = [vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(&image_info)];
        unsafe { device.update_descriptor_sets(&write, &[]) };
        Some(set)
    }

    /// Reapunta un set YA reservado a otra vista (recarga en caliente).
    fn rewrite_set(&self, device: &ash::Device, set: vk::DescriptorSet, image_view: vk::ImageView) {
        if let Some(sampler) = self.sampler {
            let image_info = [vk::DescriptorImageInfo::default()
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .image_view(image_view)
                .sampler(sampler)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&image_info)];
            unsafe { device.update_descriptor_sets(&write, &[]) };
        }
    }

    /// Crea la textura blanca 1×1 y su set por defecto (idempotente).
    pub fn ensure_default_texture(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        set_layout: vk::DescriptorSetLayout,
    ) {
        if self.default_set.is_some() {
            return;
        }
        self.ensure_descriptor_infra(device);
        let white = ImagenModelo::Rgba(GltfImageData { width: 1, height: 1, rgba: vec![255, 255, 255, 255] });
        match MeshLoader::upload_texture_to_gpu(device, allocator, &white, queue, command_pool) {
            Ok(tex) => {
                let view = tex.image_view;
                self.default_texture = Some(tex);
                self.default_set = self.allocate_and_write_set(device, set_layout, view);
                if self.default_set.is_none() {
                    log::error!("AssetCache: sin descriptor para la textura por defecto");
                }
            }
            Err(e) => log::error!("AssetCache: fallo subiendo la textura por defecto: {}", e),
        }
    }

    /// Sube una imagen de un modelo (la que referencia un material como
    /// textura base) y la enlaza en su descriptor set, identificado por
    /// (modelo, índice de imagen). Si esa imagen ya tenía textura (recarga
    /// en caliente), libera la anterior y reapunta el MISMO set.
    pub fn insert_texture(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        upload: TextureUpload,
        name: impl Into<String>,
        image_index: usize,
        img: &ImagenModelo,
    ) {
        let TextureUpload { queue, command_pool, set_layout } = upload;
        self.ensure_flat_normal_texture(
            device,
            allocator,
            DataUpload { queue, command_pool },
        );
        let key = name.into();
        let tex_key = (key.clone(), image_index);
        self.ensure_descriptor_infra(device);
        match MeshLoader::upload_texture_to_gpu(device, allocator, img, queue, command_pool) {
            Ok(tex) => {
                let view = tex.image_view;
                if let Some(old) = self.textures.insert(tex_key.clone(), tex) {
                    self.texturas_retiradas.push(old);
                }
                // Los sets de mapas de material que usan esta imagen como
                // emisivo (slot 3) quedan obsoletos al recargarla.
                self.purgar_sets_mapas_de(device, &tex_key);
                if let Some(&set) = self.texture_sets.get(&tex_key) {
                    self.rewrite_set(device, set, view);
                } else if let Some(set) = self.allocate_and_write_set(device, set_layout, view) {
                    self.texture_sets.insert(tex_key, set);
                } else {
                    log::error!(
                        "AssetCache: sin descriptor para la textura {} de '{}' (pool agotado: {} sets vivos)",
                        image_index,
                        key,
                        self.texture_sets.len()
                    );
                }
                self.touch(&key);
                log::info!("Textura {} de '{}' registrada en AssetCache", image_index, key);
            }
            Err(e) => log::error!("AssetCache: fallo subiendo textura {} de '{}': {}", image_index, key, e),
        }
    }

    /// Sube una imagen de un modelo como textura de DATOS (formato UNORM,
    /// sin compresión BC) y la guarda en `data_textures`. Los sets de mapas
    /// de material cacheados que la usaban se purgan automáticamente.
    pub fn insert_data_texture(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        upload: DataUpload,
        name: impl Into<String>,
        image_index: usize,
        img: &GltfImageData,
    ) {
        let DataUpload { queue, command_pool } = upload;
        self.ensure_flat_normal_texture(
            device,
            allocator,
            DataUpload { queue, command_pool },
        );
        let key = name.into();
        let tex_key = (key.clone(), image_index);
        match MeshLoader::upload_texture_to_gpu_con_formato(
            device,
            allocator,
            img,
            queue,
            command_pool,
            vk::Format::R8G8B8A8_UNORM,
        ) {
            Ok(tex) => {
                if let Some(old) = self.data_textures.insert(tex_key.clone(), tex) {
                    self.texturas_retiradas.push(old);
                }
                self.purgar_sets_mapas_de(device, &tex_key);
                self.touch(&key);
                log::info!("Textura de datos {} de '{}' registrada en AssetCache", image_index, key);
            }
            Err(e) => log::error!(
                "AssetCache: fallo subiendo textura de datos {} de '{}': {}",
                image_index,
                key,
                e,
            ),
        }
    }

    /// Devuelve la vista de una textura de datos (UNORM) previamente subida.
    /// Sin respaldo: `None` si no existe (el respaldo lo decide
    /// `material_maps_set` según el slot).
    pub fn view_for_data_image(
        &self,
        model: Option<&str>,
        image: Option<usize>,
    ) -> Option<vk::ImageView> {
        let key = (model?.to_owned(), image?);
        self.data_textures.get(&key).map(|t| t.image_view)
    }

    /// Crea (si aún no existe) la textura normal plana 1×1 (128,128,255,255)
    /// en formato UNORM, respaldo del binding 0 del set 7 cuando un material
    /// no trae mapa normal. Idempotente.
    pub fn ensure_flat_normal_texture(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        upload: DataUpload,
    ) {
        if self.flat_normal_texture.is_some() {
            return;
        }
        let DataUpload { queue, command_pool } = upload;
        let img = GltfImageData {
            rgba: vec![128, 128, 255, 255],
            width: 1,
            height: 1,
        };
        match MeshLoader::upload_texture_to_gpu_con_formato(
            device,
            allocator,
            &img,
            queue,
            command_pool,
            vk::Format::R8G8B8A8_UNORM,
        ) {
            Ok(tex) => {
                self.flat_normal_texture = Some(tex);
            }
            Err(e) => log::error!("AssetCache: fallo creando textura normal plana: {}", e),
        }
    }

    /// Vista de la textura normal plana 1×1 UNORM, si ya se creó.
    pub fn flat_normal_view(&self) -> Option<vk::ImageView> {
        self.flat_normal_texture.as_ref().map(|t| t.image_view)
    }

    /// Retira de `material_maps_sets` toda entrada cuya tupla contenga
    /// `Some(clave)` en cualquier slot y libera sus descriptor sets.
    /// Con &self y Mutex interior (como `last_used`): componer y purgar
    /// sets debe ser posible con la caché en lectura compartida, que
    /// es como la tiene el bucle de dibujo al resolver materiales.
    pub fn purgar_sets_mapas_de(
        &self,
        device: &ash::Device,
        clave: &(String, usize),
    ) {
        let mut sets = match self.material_maps_sets.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let obsoletos: Vec<MaterialMapsKey> = sets
            .keys()
            .filter(|slots| slots.iter().any(|s| s.as_ref() == Some(clave)))
            .cloned()
            .collect();
        // Retirar sin liberar: el set puede estar enlazado por lotes
        // ya construidos o frames en vuelo (Highway hw25).
        let _ = device;
        if let Ok(mut retirados) = self.sets_retirados.lock() {
            for key in &obsoletos {
                if let Some(set) = sets.remove(key) {
                    retirados.push(set);
                }
            }
        }
    }

    /// Devuelve (o aloja y escribe) un descriptor set del set 7 con los
    /// 4 bindings COMBINED_IMAGE_SAMPLER de mapas de material:
    ///   binding 0 = normal (data), 1 = metálico-rugosidad (data),
    ///   2 = oclusión (data), 3 = emisivo (color SRGB).
    /// Las vistas se resuelven con respaldos por slot: slot 0 → normal
    /// plana, slots 1-2 → textura blanca por defecto, slot 3 → blanca por
    /// de descriptores.
    pub fn material_maps_set(
        &self,
        device: &ash::Device,
        layout: vk::DescriptorSetLayout,
        claves: MaterialMapsKey,
    ) -> Option<vk::DescriptorSet> {
        if let Ok(sets) = self.material_maps_sets.lock() {
            if let Some(&set) = sets.get(&claves) {
                return Some(set);
            }
        }
        // Sin ensure previo: si la infraestructura de descriptores aún
        // no existe (arranque), se devuelve None y el lote cae al set
        // neutro del renderer; la caché la crea la subida de texturas.
        let pool = self.descriptor_pool?;
        let sampler = self.sampler?;

        // Resolver vistas por slot con sus respaldos.
        let default_view = self.view_for_image(None, None);
        let flat_view = self.flat_normal_view();

        let views: [vk::ImageView; 4] = [
            // Slot 0: normal (data). Respaldo: normal plana.
            self.view_for_data_image(
                claves[0].as_ref().map(|(s, _)| s.as_str()),
                claves[0].as_ref().map(|(_, i)| *i),
            )
            .or(flat_view)?,
            // Slot 1: metálico-rugosidad (data). Respaldo: blanca por defecto.
            self.view_for_data_image(
                claves[1].as_ref().map(|(s, _)| s.as_str()),
                claves[1].as_ref().map(|(_, i)| *i),
            )
            .or(default_view)?,
            // Slot 2: oclusión (data). Respaldo: blanca por defecto.
            self.view_for_data_image(
                claves[2].as_ref().map(|(s, _)| s.as_str()),
                claves[2].as_ref().map(|(_, i)| *i),
            )
            .or(default_view)?,
            // Slot 3: emisivo (color SRGB). Respaldo: blanca por defecto.
            self.view_for_image(
                claves[3].as_ref().map(|(s, _)| s.as_str()),
                claves[3].as_ref().map(|(_, i)| *i),
            )
            .or(default_view)?,
        ];

        let layouts = [layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info) }
            .ok()?
            .into_iter()
            .next()?;

        let image_infos: [vk::DescriptorImageInfo; 4] = core::array::from_fn(|i| {
            vk::DescriptorImageInfo::default()
                .sampler(sampler)
                .image_view(views[i])
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        });
        let writes: Vec<vk::WriteDescriptorSet> = (0..4)
            .map(|binding| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(binding as u32)
                    .dst_array_element(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(std::slice::from_ref(&image_infos[binding]))
            })
            .collect();
        unsafe { device.update_descriptor_sets(&writes, &[]) };

        if let Ok(mut sets) = self.material_maps_sets.lock() {
            sets.insert(claves, set);
        }
        Some(set)
    }
    /// El set a enlazar para dibujar con la imagen `image` de un modelo:
    /// el suyo si esa imagen está subida; si no, el de la textura blanca
    /// por defecto (el shader siempre muestrea, así que hace falta un set
    /// válido en todos los casos).
    pub fn set_for_image(&self, model: Option<&str>, image: Option<usize>) -> Option<vk::DescriptorSet> {
        if let (Some(m), Some(i)) = (model, image) {
            if let Some(set) = self.texture_sets.get(&(m.to_string(), i)) {
                return Some(*set);
            }
        }
        self.default_set
    }

    /// La vista de imagen de la textura (modelo, índice); si no existe,
    /// la de la textura blanca por defecto (`default_texture`). Pensada
    /// para componer sets de grafo (`graph_texture_set`) sin depender de
    /// que cada combinación tenga ya su propio set de 1 binding.
    pub fn view_for_image(&self, model: Option<&str>, image: Option<usize>) -> Option<vk::ImageView> {
        if let (Some(m), Some(i)) = (model, image) {
            if let Some(tex) = self.textures.get(&(m.to_string(), i)) {
                return Some(tex.image_view);
            }
        }
        self.default_texture.as_ref().map(|tex| tex.image_view)
    }

    /// R6-A2: vistas del binding 2 del set 1. Ranura vacía o textura aún no
    /// cargada → textura por defecto (blanca), vía `view_for_image`. Se llama
    /// cada frame: un modelo que carga tarde entra solo, sin republicar.
    /// Sin textura por defecto todavía (arranque), la vista es null y el
    /// renderer salta la escritura hasta que exista.
    pub fn global_texture_views(
        &self,
        refs: &glass_core::globals::GlobalTexturesSnapshot,
    ) -> [vk::ImageView; glass_core::globals::GLOBAL_TEXTURE_SLOTS] {
        std::array::from_fn(|i| match &refs[i] {
            Some(r) => self
                .view_for_image(Some(r.model.as_str()), Some(r.image))
                .unwrap_or(vk::ImageView::null()),
            None => self.view_for_image(None, None).unwrap_or(vk::ImageView::null()),
        })
    }

    /// Aloja (del `descriptor_pool` propio) y escribe un descriptor set con
    /// 4 bindings COMBINED_IMAGE_SAMPLER (0..=3), uno por textura de grafo.
    /// Las entradas `None` de `views` se rellenan con la vista por defecto
    /// (`view_for_image(None, None)`) porque el shader siempre muestrea los
    /// 4 bindings aunque el grafo solo use alguno. `None` si falta el pool
    /// o el sampler compartido (infraestructura aún no inicializada).
    pub fn graph_texture_set(
        &mut self,
        device: &ash::Device,
        layout: vk::DescriptorSetLayout,
        views: [Option<vk::ImageView>; 4],
    ) -> Option<vk::DescriptorSet> {
        let pool = self.descriptor_pool?;
        let sampler = self.sampler?;
        let default_view = self.view_for_image(None, None);

        let layouts = [layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info) }
            .ok()?
            .into_iter()
            .next()?;

        let mut image_infos = [vk::DescriptorImageInfo::default(); 4];
        let mut present = [false; 4];
        for (binding, view_opt) in views.into_iter().enumerate() {
            let view = match view_opt.or(default_view) {
                Some(v) => v,
                None => continue,
            };
            image_infos[binding] = vk::DescriptorImageInfo::default()
                .sampler(sampler)
                .image_view(view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            present[binding] = true;
        }
        let mut writes = Vec::with_capacity(4);
        for binding in 0..4 {
            if !present[binding] {
                continue;
            }
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(binding as u32)
                    .dst_array_element(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(std::slice::from_ref(&image_infos[binding])),
            );
        }
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        Some(set)
    }

    /// Marca un modelo como usado en el instante actual del reloj.
    pub fn touch(&self, name: &str) {
        let now = self.now_ms.load(Ordering::Relaxed);
        if let Ok(mut map) = self.last_used.lock() {
            map.insert(name.to_string(), now);
        }
    }

    /// Avanza el reloj de la caché en `delta_ms` milisegundos reales
    /// (la app lo llama una vez por frame con el delta medido) y
    /// devuelve el nuevo instante acumulado.
    pub fn advance_time_ms(&self, delta_ms: u64) -> u64 {
        self.now_ms.fetch_add(delta_ms, Ordering::Relaxed) + delta_ms
    }

    /// Decisión pura de expulsión: modelos con malla en VRAM que llevan
    /// más de `max_idle_ms` milisegundos reales sin dibujarse ni
    /// insertarse, que no estén en `protected`. Las primitivas
    /// integradas nunca se expulsan: el cubo
    /// es el respaldo de todas las entidades sin modelo, y el plano, la
    /// esfera, la cápsula, el cilindro y las primitivas builtin de
    /// Unity (quad/unity_cube/unity_plane) son las otras mallas que el
    /// motor registra por código, no desde un archivo. Sin exención,
    /// quad/unity_* se expulsaban tras 10 s ociosos y la recarga bajo
    /// demanda buscaba un .glb inexistente: cubo magenta permanente
    /// (retícula y barreras en la prueba .127).
    pub fn select_evictions(&self, max_idle_ms: u64, protected: &HashSet<String>) -> Vec<String> {
        let now = self.now_ms.load(Ordering::Relaxed);
        let used = self.last_used.lock().map(|m| m.clone()).unwrap_or_default();
        // Claves de AMBOS mapas de mallas (rígidas y con piel), sin repetir.
        let mut keys: Vec<&String> = self.meshes.keys().collect();
        for k in self.skinned_meshes.keys() {
            if !self.meshes.contains_key(k) {
                keys.push(k);
            }
        }
        keys.into_iter()
            .filter(|k| {
                !matches!(
                    k.as_str(),
                    "cube" | "plane" | "sphere" | "capsule" | "cylinder" | "quad"
                    | "unity_cube" | "unity_plane"
                )
            })
            .filter(|k| !protected.contains(*k))
            .filter(|k| {
                let last = used.get(*k).copied().unwrap_or(0);
                now.saturating_sub(last) > max_idle_ms
            })
            .cloned()
            .collect()
    }

    /// Expulsa los modelos ociosos: libera malla y textura de VRAM, su
    /// descriptor set y sus datos CPU. Pensado para el enfoque procedural
    /// (crear y descartar mundos sin que la caché crezca sin límite).
    /// Devuelve las claves expulsadas.
    pub fn evict_idle(
        &mut self,
        device: &ash::Device,
        allocator: &mut Allocator,
        max_idle_ms: u64,
        protected: &HashSet<String>,
    ) -> Vec<String> {
        let keys = self.select_evictions(max_idle_ms, protected);
        for key in &keys {
            self.geometries.remove(key);
            self.cpu_meshes.remove(key);
            self.bounds.remove(key);
            if let Some(mut mesh) = self.meshes.remove(key) {
                mesh.destroy(device, allocator);
            }
            if let Some(mut mesh) = self.skinned_meshes.remove(key) {
                mesh.destroy(device, allocator);
            }
            self.skins.remove(key);
            self.animations.remove(key);
            // Todas las texturas y sets del modelo (una entrada por imagen).
            let tex_keys: Vec<(String, usize)> = self
                .textures
                .keys()
                .filter(|(m, _)| m == key)
                .cloned()
                .collect();
            for tex_key in tex_keys {
                if let Some(mut tex) = self.textures.remove(&tex_key) {
                    tex.destroy(device, allocator);
                }
                if let Some(set) = self.texture_sets.remove(&tex_key) {
                    if let Some(pool) = self.descriptor_pool {
                        unsafe {
                            let _ = device.free_descriptor_sets(pool, &[set]);
                        }
                    }
                }
            }
            // Texturas de datos y sets de mapas de material del modelo.
            // Una sola pasada: retira y libera todos los sets cuya tupla
            // mencione el modelo (cualquier slot cuya clave.0 == key).
            let map_keys: Vec<MaterialMapsKey> =
                match self.material_maps_sets.lock() {
                    Ok(sets) => sets
                        .keys()
                        .filter(|slots| {
                            slots
                                .iter()
                                .any(|s| s.as_ref().is_some_and(|(m, _)| m == key))
                        })
                        .cloned()
                        .collect(),
                    Err(_) => Vec::new(),
                };
            if let Ok(mut sets) = self.material_maps_sets.lock() {
                for map_key in map_keys {
                    if let Some(set) = sets.remove(&map_key) {
                        if let Some(pool) = self.descriptor_pool {
                            unsafe {
                                let _ = device.free_descriptor_sets(pool, &[set]);
                            }
                        }
                    }
                }
            }
            let data_keys: Vec<(String, usize)> = self
                .data_textures
                .keys()
                .filter(|(m, _)| m == key)
                .cloned()
                .collect();
            for data_key in data_keys {
                if let Some(mut tex) = self.data_textures.remove(&data_key) {
                    tex.destroy(device, allocator);
                }
            }
            self.materials.remove(key);
            self.primary_materials.remove(key);
            self.images.remove(key);
            self.primitive_ranges.remove(key);
            self.object_bounds.remove(key);
            self.objects.remove(key);
            if let Ok(mut map) = self.last_used.lock() {
                map.remove(key);
            }
            log::info!("AssetCache: modelo ocioso '{}' expulsado de VRAM", key);
        }
        keys
    }

    pub fn destroy(&mut self, device: &ash::Device, allocator: &mut Allocator) {
        for (name, mut mesh) in self.meshes.drain() {
            log::debug!("Liberando malla '{}' de VRAM", name);
            mesh.destroy(device, allocator);
        }
        for (name, mut mesh) in self.skinned_meshes.drain() {
            log::debug!("Liberando malla con piel '{}' de VRAM", name);
            mesh.destroy(device, allocator);
        }
        self.skins.clear();
        self.animations.clear();
        for ((name, image_index), mut tex) in self.textures.drain() {
            log::debug!("Liberando textura {} de '{}' de VRAM", image_index, name);
            tex.destroy(device, allocator);
        }
        if let Some(mut tex) = self.default_texture.take() {
            tex.destroy(device, allocator);
        }
        for ((name, image_index), mut tex) in self.data_textures.drain() {
            log::debug!("Liberando textura de datos {} de '{}' de VRAM", image_index, name);
            tex.destroy(device, allocator);
        }
        if let Some(mut tex) = self.flat_normal_texture.take() {
            tex.destroy(device, allocator);
        }
        // Los sets de material_maps_sets se liberan implícitamente al
        // destruir el pool de descriptores justo después.
        if let Ok(mut sets) = self.material_maps_sets.lock() {
            sets.clear();
        }
        // El pool libera todos los descriptor sets de golpe.
        if let Some(pool) = self.descriptor_pool.take() {
            unsafe { device.destroy_descriptor_pool(pool, None) };
        }
        self.texture_sets.clear();
        self.default_set = None;
        if let Some(sampler) = self.sampler.take() {
            unsafe { device.destroy_sampler(sampler, None) };
        }
    }
}

static GLOBAL_ASSET_CACHE: std::sync::OnceLock<
    std::sync::Arc<std::sync::RwLock<AssetCache>>,
> = std::sync::OnceLock::new();

/// Registra la caché de assets global (la llama la app al arrancar,
/// junto al mundo físico global): la leen las tools MCP de inspección.
pub fn register_global_asset_cache(
    cache: std::sync::Arc<std::sync::RwLock<AssetCache>>,
) {
    let _ = GLOBAL_ASSET_CACHE.set(cache);
}

/// La caché global registrada, si la app ya arrancó.
pub fn global_asset_cache() -> Option<std::sync::Arc<std::sync::RwLock<AssetCache>>> {
    GLOBAL_ASSET_CACHE.get().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_mesh() -> GpuMesh {
        GpuMesh {
            vertex_buffer: vk::Buffer::null(),
            vertex_allocation: None,
            index_buffer: vk::Buffer::null(),
            index_allocation: None,
            index_count: 0,
            vertex_count: 0,
        }
    }

    #[test]
    fn expulsion_respeta_recientes_protegidos_y_al_cubo() {
        let mut cache = AssetCache::default();
        cache.meshes.insert("cube".into(), fake_mesh());
        // Las demás primitivas integradas tampoco se expulsan nunca,
        // aunque lleven 16 s sin usarse y no estén en
        // `protected`.
        cache.meshes.insert("plane".into(), fake_mesh());
        cache.meshes.insert("sphere".into(), fake_mesh());
        cache.meshes.insert("capsule".into(), fake_mesh());
        cache.meshes.insert("cylinder".into(), fake_mesh());
        cache.meshes.insert("quad".into(), fake_mesh());
        cache.meshes.insert("unity_cube".into(), fake_mesh());
        cache.meshes.insert("unity_plane".into(), fake_mesh());
        cache.meshes.insert("viejo".into(), fake_mesh());
        cache.meshes.insert("reciente".into(), fake_mesh());
        cache.meshes.insert("protegido".into(), fake_mesh());
        // Instante 0: se "usa" todo menos "viejo" y "protegido".
        cache.touch("cube");
        cache.touch("reciente");
        cache.touch("protegido");
        // El tiempo pasa: 16 s reales sin usar nada (1.000 avances de
        // 16 ms, el delta típico de un frame a 60 fps).
        for _ in 0..1000 {
            cache.advance_time_ms(16);
        }
        // "reciente" se vuelve a dibujar en el presente.
        cache.touch("reciente");

        let protected: HashSet<String> = ["protegido".to_string()].into_iter().collect();
        let evictions = cache.select_evictions(10_000, &protected);
        assert_eq!(evictions, vec!["viejo".to_string()]);
    }

    #[test]
    fn sin_ociosidad_no_se_expulsa_nada() {
        let mut cache = AssetCache::default();
        cache.meshes.insert("mundo_1".into(), fake_mesh());
        cache.touch("mundo_1");
        for _ in 0..10 {
            cache.advance_time_ms(16);
        }
        let evictions = cache.select_evictions(10_000, &HashSet::new());
        assert!(evictions.is_empty());
    }
    #[test]
    fn cotas_por_objeto_no_del_modelo_entero() {
        let mut cache = AssetCache::default();
        cache.geometries.insert("m".into(), (vec![[0.0,0.0,0.0],[1.0,1.0,1.0],[10.0,0.0,0.0],[11.0,1.0,1.0]], vec![0,1,2,3]));
        cache.primitive_ranges.insert("m".into(), vec![
            crate::mesh::PrimitiveRange { first_index: 0, index_count: 2, material: None },
            crate::mesh::PrimitiveRange { first_index: 2, index_count: 2, material: None },
        ]);
        cache.objects.insert("m".into(), vec![
            crate::mesh::ModelObject { name: "a".into(), mesh_name: "m".into(), transform: [0.0;16], ranges: vec![0] },
            crate::mesh::ModelObject { name: "b".into(), mesh_name: "m".into(), transform: [0.0;16], ranges: vec![1] },
        ]);
        cache.recalcular_object_bounds("m");
        assert_eq!(cache.object_bounds("m", 0), Some(([0.0,0.0,0.0],[1.0,1.0,1.0])));
        assert_eq!(cache.object_bounds("m", 1), Some(([10.0,0.0,0.0],[11.0,1.0,1.0])));
    }

    #[test]
    fn geometria_de_objeto_sale_en_espacio_local() {
        // La fusión hornea el transform global del nodo: el objeto
        // «blanco» vive en (40, 0, 3) dentro del documento y sus
        // vértices retenidos ya llevan ese desplazamiento. El
        // collider de malla debe recibirlos locales (como el Mesh
        // de Unity), o queda 40 m lejos de su entidad.
        let mut cache = AssetCache::default();
        cache.geometries.insert(
            "m".into(),
            (
                vec![
                    [40.0, 0.0, 3.0],
                    [41.0, 1.0, 3.0],
                    [40.0, 1.0, 3.0],
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                ],
                vec![0, 1, 2, 3, 4, 5],
            ),
        );
        cache.primitive_ranges.insert(
            "m".into(),
            vec![
                crate::mesh::PrimitiveRange { first_index: 0, index_count: 3, material: None },
                crate::mesh::PrimitiveRange { first_index: 3, index_count: 3, material: None },
            ],
        );
        let mut transform = glass_core::math::mat4_identity();
        transform[12] = 40.0;
        transform[14] = 3.0;
        cache.objects.insert(
            "m".into(),
            vec![
                crate::mesh::ModelObject {
                    name: "blanco".into(),
                    mesh_name: "blanco".into(),
                    transform,
                    ranges: vec![0],
                },
                crate::mesh::ModelObject {
                    name: "otro".into(),
                    mesh_name: "otro".into(),
                    transform: glass_core::math::mat4_identity(),
                    ranges: vec![1],
                },
            ],
        );
        let (verts, idx) = cache.object_geometry("m", Some("blanco"), "PhysicsDetail").unwrap();
        assert_eq!(idx, vec![0, 1, 2]);
        // Local Unity convertido = Ry180 del local GLB/FBX.
        assert_eq!(verts, vec![[0.0, 0.0, 0.0], [-1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]);
    }
}
