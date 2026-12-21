//! glass_scripting: C# CoreCLR scripting host and FFI bindings.

pub mod app_info;
pub mod bindings;
pub mod bridge;
pub mod captura;
pub mod input_axes;
pub mod host;

pub use bindings::{get_input_state, get_script_params, set_input_state, set_script_params, InputDataFfi, ScriptParamsFfi, TransformFfi};
pub use bridge::{
    desempaquetar_handle, empaquetar_handle, register_material_bridge, register_mesh_bridge, register_scene_bridge,
    MaterialBridge, MeshBridge, SceneBridge, SceneLoadRejection, SpawnSpec, SPAWN_PHYSICS_DYNAMIC,
    SPAWN_PHYSICS_KINEMATIC, SPAWN_PHYSICS_NONE, SPAWN_PHYSICS_STATIC,
};
pub use host::{ScriptError, ScriptHost};
