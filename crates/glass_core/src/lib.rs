//! glass_core: Window management, OS event abstractions and lifecycle contracts.

pub mod animator;
pub mod animator_stats;
pub mod profiling;
pub mod render_stats;
pub mod lighting_stats;
pub mod lightmap;
pub mod events;
pub mod math;
pub mod material;
pub mod prefab;
pub mod componentes;
pub mod primitives;
pub mod project;
pub mod scenes;
pub mod portal;
pub mod probes;
pub mod proceso;
/// Garantía de pila del manejador de crash por hilo (ver
/// glass_hilo_crash): reexportada para que los crates que ya
/// dependen de glass_core no necesiten otra dependencia.
pub use glass_hilo_crash as hilo_crash;
pub mod scene;
pub mod ui_mesh;
pub mod particle_stats;
pub mod physics_material;
pub mod transform_stats;
pub mod transforms;
pub mod shader_graph;
pub mod globals;
pub mod types;
pub mod vfs;
pub mod window;

pub use events::EngineEvent;
pub use math::{
    directional_shadow_vp, euler_deg_to_quat, mat4_from_trs_euler, mat4_from_trs_quat, mat4_identity, mat4_inverse_affine, mat4_mul,
    mat4_scale, mat4_sin_escala, mat4_to_quat, mat4_transform_point, mat4_translation, quat_mul,
    quat_normalize,
    quat_rotate_vec3, quat_to_euler_deg, quat_to_mat3,
};
pub use prefab::Prefab;
pub use physics_material::PhysicsMaterial;
pub use project::ProjectSettings;
pub use scene::{
    canvas_scale_factor, layout_group_rects, resolve_ui_rect,
    resolve_ui_rect_in, spec_por_defecto, AnimatorData, AudioDistortionFilterData, AudioEchoFilterData, AudioFiltersData,
    AudioPassFilterData, AudioReverbFilterData, AudioSourceData, CameraData, CanvasData, CharacterData,
    ColliderSpec, EntityData, JointData, WheelData,
    LayoutGroupData, LayoutElementData, ContentSizeFitterData, GridLayoutGroupData, RectMask2DData, LightData, LightProfileData, MaterialData, SurfaceState, MeshColliderMode, MeshData,
    ParticleEmitterData, PhysicsData,
    RectTransformData, SceneState, ScriptComponentData, TransformData, UIButtonData, UITextData,
    UIImageData, UIInputFieldData, UIRawImageData, UIDragData, UIAspectRatioFitterData, UiPreset,
    UIToggleData, UIToggleGroupData, UISliderData, UIScrollbarData, UIDropdownData,
    UIShadowData, UIOutlineData, UIMaskData, UIScrollRectData,
    UIColorBlockData,
};
pub use scene::{generacion_proceso_vigente, reservar_generacion_proceso};
pub use scenes::{preparar_carga_con_vfs, CargaPreparada, SceneError, SceneManager, SceneLoaded};
pub use types::TransformFfi;
pub use vfs::{AssetVfs, VfsError, normalize_asset_path};
pub use window::{titulo_editor, GlassWindow, WindowConfig};

/// Trait representing an engine subsystem lifecycle.
pub trait Subsystem {
    fn initialize(&mut self) -> Result<(), Box<dyn std::error::Error>>;
    fn update(&mut self, delta_time: f32) -> Result<(), Box<dyn std::error::Error>>;
    fn shutdown(&mut self) -> Result<(), Box<dyn std::error::Error>>;
}

/// Construye el pool global de rayon con la garantía de pila del
/// manejador de crash puesta en cada hilo del pool al nacer
/// (`start_handler`). El pool global lo usan los `par_iter` de
/// transforms y partículas: sin esto sus hilos nacían con la
/// altstack pequeña de std (8192 bytes) y un stack overflow en
/// ellos podía perder el informe de crash. Debe llamarse antes
/// del primer `par_iter` (glass_app lo hace en `logfile::iniciar`,
/// lo primero de `main`); si el pool ya existía, rayon rechaza la
/// construcción y se declara con warn, no se tapa.
pub fn preparar_pool_global_rayon() {
    // Idempotente: una segunda llamada tras construirlo nosotros
    // no debe avisar "sin garantía" (peces .140).
    static PREPARADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if PREPARADO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    match rayon::ThreadPoolBuilder::new()
        .start_handler(|_| {
            hilo_crash::preparar_hilo_actual();
        })
        .build_global()
    {
        Ok(()) => log::info!(
            "Pool global de rayon construido con garantía de pila de crash por hilo"
        ),
        Err(e) => log::warn!(
            "Pool global de rayon ya existía ({e}); sus hilos quedan sin garantía de pila de crash"
        ),
    }
}
