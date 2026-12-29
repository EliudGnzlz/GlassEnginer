use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CString};
use std::path::Path;
use netcorehost::{
    hostfxr::{HostfxrContext, InitializedForRuntimeConfig},
    nethost,
    pdcstr,
    pdcstring::PdCString,
};
use thiserror::Error;
use crate::bindings::{
    get_child, get_child_count, get_entity_name, get_parent, get_transform, get_world_transform,
    log_message, set_parent, set_transform, set_world_transform,
};

#[derive(Error, Debug)]
pub enum ScriptError {
    #[error("CoreCLR initialization failed: {0}")]
    InitFailed(String),
    #[error("Assembly not found: {0}")]
    AssemblyNotFound(String),
    #[error("Delegate resolution failed: {0}")]
    DelegateResolutionFailed(String),
    #[error("Script instantiation failed: {0}")]
    InstantiationFailed(String),
    #[error("Invalid C-String: {0}")]
    InvalidCString(String),
    #[error("No se encontró el host de .NET (hostfxr): {0}")]
    SinHostfxr(String),
    #[error("Falta el framework Microsoft.NETCore.App 8: {0}")]
    SinFrameworkNet8(String),
}

/// Handshake de tabla de callbacks FFI (deuda de la .112): antes de
/// entregar una tabla a C# se comprueba que ningún campo sea nulo y se
/// deja constancia en el log de cuántos callbacks viajan y cuánto mide
/// la tabla. Un callback nulo no debe descubrirse como SIGSEGV al
/// primer Play: si falta uno, el log dice la tabla y el índice exacto
/// y C# recibe la tabla igual (sus guardas por delegado caen a
/// respaldo declarado), pero el defecto queda nombrado en el arranque.
/// Todas las tablas son structs repr(C) de punteros, así que el conteo
/// es tamaño/8 en 64 bits; el lado C# repite la comprobación al recibir
/// (RuntimeBridge.HandshakeTabla) y ambos conteos deben coincidir.
fn validar_tabla_callbacks<T>(nombre: &str, tabla: T) -> T {
    let bytes = std::mem::size_of::<T>();
    let campos = bytes / std::mem::size_of::<*const c_void>();
    let base = &tabla as *const T as *const *const c_void;
    let mut nulos: Vec<usize> = Vec::new();
    for i in 0..campos {
        // SAFETY: la tabla es repr(C) de punteros y `campos` sale de su
        // tamaño; leer cada campo como puntero es la propia definición
        // de la tabla que se entrega a C#.
        if unsafe { *base.add(i) }.is_null() {
            nulos.push(i);
        }
    }
    if nulos.is_empty() {
        log::info!(
            "Handshake FFI {nombre}: {campos}/{campos} callbacks no nulos, tabla de {bytes} B"
        );
    } else {
        log::error!(
            "Handshake FFI {nombre}: {} de {campos} callbacks NULOS en índices {nulos:?} \
             (tabla de {bytes} B); el managed caerá a respaldo en esos campos, \
             pero es un defecto del puente",
            nulos.len()
        );
    }
    tabla
}

type InitBridgeFn = unsafe extern "system" fn(*const c_void, *const c_void, *const c_void);
// Puente de jerarquía (F-Dungeon): padre/mundo/hijos/nombre
// de las entidades. Viaja como UN puntero a struct (patrón UI /
// materiales de la casa): netcorehost no resuelve como FnPtr una
// fn `extern "system"` de 7 punteros sueltos (medido: E0277 al
// pasar de 6 a 7). Un managed anterior no lo trae y el host sigue
// sin él (la fachada cae a raíz/local).
#[repr(C)]
struct HierarchyBridgeCallbacks {
    get_parent: *const c_void,
    set_parent: *const c_void,
    get_world_transform: *const c_void,
    set_world_transform: *const c_void,
    get_child_count: *const c_void,
    get_child: *const c_void,
    get_entity_name: *const c_void,
}

/// Inicializador managed del puente de jerarquía (`InitHierarchyBridge`).
type InitHierarchyBridgeFn = unsafe extern "system" fn(*const HierarchyBridgeCallbacks);
// El puente de audio viaja como STRUCT de callbacks (como el de
// física): la resolución de delegados de netcorehost tiene un tope
// de aridad que los 7 punteros sueltos superaban (auditoría C6).
type InitAudioBridgeFn = unsafe extern "system" fn(*const AudioBridgeCallbacks);

/// Inicializador managed del puente de aplicación (`InitApplicationBridge`,
/// PS-1): entrega a C# los callbacks de `UnityEngine.Application`
/// (estado Play, anfitrión, info del proyecto, escenas del build, tope
/// de fotogramas y salida). Export NUEVO y separado, como los demás;
/// viaja como struct por la misma razón que el de audio. El orden de
/// campos es el contrato con `ApplicationBridgeCallbacks` de
/// `RuntimeBridge.cs`: no reordenar.
type InitApplicationBridgeFn = unsafe extern "system" fn(*const ApplicationBridgeCallbacks);

/// Init del puente de LightProbes (PS-5): mismo patrón que el de
/// aplicación; los campos son el contrato con
/// `LightProbesBridgeCallbacks` de RuntimeBridge.cs.
type InitLightProbesBridgeFn = unsafe extern "system" fn(*const LightProbesBridgeCallbacks);

#[repr(C)]
struct ApplicationBridgeCallbacks {
    is_playing: *const c_void,
    is_editor: *const c_void,
    get_info: *const c_void,
    scene_count: *const c_void,
    scene_path_at: *const c_void,
    get_target_frame_rate: *const c_void,
    set_target_frame_rate: *const c_void,
    request_quit: *const c_void,
    // Añadido AL FINAL: un ensamblado managed anterior lee solo los
    // 8 punteros originales; este noveno queda fuera de su struct.
    is_focused: *const c_void,
}

#[repr(C)]
struct LightProbesBridgeCallbacks {
    count: *const c_void,
    tetrahedralize: *const c_void,
    tetrahedra_count: *const c_void,
}

/// Init del puente de captura de pantalla (PS-6): mismo patrón que el
/// de LightProbes. Entrega a C# los callbacks que leen el slot de
/// `crate::captura` para `UnityEngine.ScreenCapture`.
type InitCaptureBridgeFn = unsafe extern "system" fn(*const CaptureBridgeCallbacks);

/// Callbacks del puente de captura. El orden de campos es el contrato
/// con `CaptureBridgeCallbacks` de `RuntimeBridge.cs` (Size, Pixels):
/// no reordenar.
#[repr(C)]
struct CaptureBridgeCallbacks {
    size: *const c_void,
    pixels: *const c_void,
}

#[repr(C)]
struct AudioBridgeCallbacks {
    play_2d: *const c_void,
    play_3d: *const c_void,
    set_source_position: *const c_void,
    set_listener_transform: *const c_void,
    stop: *const c_void,
    // Añadidos AL FINAL (auditoría C6): play 2D/3D con bus.
    play_2d_on_bus: *const c_void,
    play_3d_on_bus: *const c_void,
    // Añadidos AL FINAL: pausa y reanudación por fuente.
    pause: *const c_void,
    resume: *const c_void,
    // Añadido AL FINAL (fachada F2): metadatos de un clip cargado.
    clip_info: *const c_void,
    // Añadidos AL FINAL (.150): play con filtros del GameObject y
    // ajuste de filtros en caliente.
    play_2d_on_bus_filtros: *const c_void,
    play_3d_on_bus_filtros: *const c_void,
    set_source_filters: *const c_void,
    set_listener_filters: *const c_void,
}

type InitParticleBridgeFn = unsafe extern "system" fn(
    *const c_void,
    *const c_void,
    *const c_void,
);

#[repr(C)]
struct PhysicsBridgeCallbacks {
    create_body: *const c_void,
    attach_box: *const c_void,
    attach_sphere: *const c_void,
    apply_impulse: *const c_void,
    apply_force: *const c_void,
    get_transform: *const c_void,
    set_transform: *const c_void,
    remove_body: *const c_void,
    get_velocity: *const c_void,
    set_velocity: *const c_void,
    // Añadido AL FINAL (juego Plat3D): un ensamblado managed anterior lee
    // solo los 10 punteros originales; este undécimo queda fuera de su
    // vista y no desplaza ningún offset existente.
    cast_ray: *const c_void,
    // Añadidos AL FINAL (bloque de primitivas y colliders por forma):
    // attach de cápsula y cilindro, duodécimo y decimotercer puntero,
    // con la misma convención: un ensamblado anterior no los lee y el
    // lado C# nuevo los tolera a null si un host viejo no los entrega.
    attach_capsule: *const c_void,
    attach_cylinder: *const c_void,
    // Añadidos AL FINAL (auditoría C5): consultas extendidas para C#.
    cast_sphere: *const c_void,
    overlap_sphere: *const c_void,
    // Añadido AL FINAL (Fase 9): resolver entidad → handle de cuerpo.
    get_body_handle: *const c_void,
    // Añadidos AL FINAL (bloque CharacterController): personaje
    // kinemático de Rapier — crear, mover, teleportar, destruir y
    // consultar, con la misma convención de siempre.
    character_create: *const c_void,
    character_move: *const c_void,
    character_teleport: *const c_void,
    character_destroy: *const c_void,
    character_info: *const c_void,
    set_locked_axes: *const c_void,
    get_locked_axes: *const c_void,
    set_mass: *const c_void,
    get_mass: *const c_void,
    set_linear_damping: *const c_void,
    get_linear_damping: *const c_void,
    set_gravity_scale: *const c_void,
    get_gravity_scale: *const c_void,
    set_ccd_enabled: *const c_void,
    get_ccd_enabled: *const c_void,
    set_body_type: *const c_void,
    move_position: *const c_void,
    character_last_move: *const c_void,
    set_interpolation: *const c_void,
    // Añadidos AL FINAL (paquete C de paridad RB/CC): setters/getters de
    // CharacterController y caja de la cápsula.
    character_set_detect_collisions: *const c_void,
    character_get_detect_collisions: *const c_void,
    character_set_overlap_recovery: *const c_void,
    character_get_overlap_recovery: *const c_void,
    character_set_step_offset: *const c_void,
    character_get_step_offset: *const c_void,
    character_set_slope_limit: *const c_void,
    character_get_slope_limit: *const c_void,
    character_set_enabled: *const c_void,
    character_get_enabled: *const c_void,
    character_set_include_layers: *const c_void,
    character_get_include_layers: *const c_void,
    character_bounds: *const c_void,
    character_set_min_move_distance: *const c_void,
    character_get_min_move_distance: *const c_void,
    character_set_center: *const c_void,
    character_get_center: *const c_void,
    character_set_material: *const c_void,
    character_get_material: *const c_void,
    character_raycast: *const c_void,
    character_closest_point: *const c_void,
    character_closest_point_on_bounds: *const c_void,
    // Añadidos AL FINAL (paquete D de paridad RB/CC): espejo C# de los
    // FFI de los paquetes A (torque, impulsos, sueño, topes de
    // velocidad) y B (centro de masa, tensor de inercia, velocidad en
    // punto, cinemático, sweep de cuerpo).
    get_angular_velocity: *const c_void,
    set_angular_velocity: *const c_void,
    add_torque: *const c_void,
    apply_torque_impulse: *const c_void,
    add_force_at_point: *const c_void,
    apply_impulse_at_point: *const c_void,
    explosion_impulse: *const c_void,
    explosion_force: *const c_void,
    set_velocity_caps: *const c_void,
    sleep: *const c_void,
    wake: *const c_void,
    is_sleeping: *const c_void,
    set_sleep_threshold: *const c_void,
    set_detect_collisions: *const c_void,
    get_center_of_mass: *const c_void,
    get_world_center_of_mass: *const c_void,
    set_center_of_mass: *const c_void,
    reset_center_of_mass: *const c_void,
    get_inertia_tensor: *const c_void,
    set_inertia_tensor: *const c_void,
    reset_inertia_tensor: *const c_void,
    get_point_velocity: *const c_void,
    get_relative_point_velocity: *const c_void,
    move_kinematic: *const c_void,
    move_kinematic_rotation: *const c_void,
    sweep_body: *const c_void,
    sweep_body_all: *const c_void,
    // Añadidos AL FINAL (RB/CC 100% RB-2a): fuerza relativa y fuerzas acumuladas.
    add_relative_force: *const c_void,
    apply_relative_impulse: *const c_void,
    get_accumulated_force: *const c_void,
    get_accumulated_torque: *const c_void,
    // Añadidos AL FINAL (RB/CC 100% RB-2b): velocidad máxima de despenetración.
    set_max_depenetration_velocity: *const c_void,
    get_max_depenetration_velocity: *const c_void,
    set_include_layers: *const c_void,
    get_include_layers: *const c_void,
    set_exclude_layers: *const c_void,
    get_exclude_layers: *const c_void,
    set_solver_velocity_iterations: *const c_void,
    get_solver_velocity_iterations: *const c_void,
    // Añadidos AL FINAL (RB/CC 100% RB-1): damping angular e iteraciones del solver por cuerpo.
    set_angular_damping: *const c_void,
    get_angular_damping: *const c_void,
    set_solver_iterations: *const c_void,
    get_solver_iterations: *const c_void,
    set_automatic_center_of_mass: *const c_void,
    get_automatic_center_of_mass: *const c_void,
    set_automatic_inertia_tensor: *const c_void,
    get_automatic_inertia_tensor: *const c_void,
    closest_point_on_bounds: *const c_void,
    // CCX (excludeLayers del CharacterController), AL FINAL.
    character_set_exclude_layers: *const c_void,
    character_get_exclude_layers: *const c_void,
    material_create: *const c_void,
    material_get: *const c_void,
    material_set: *const c_void,
    collider_get_shared_material: *const c_void,
    collider_set_shared_material: *const c_void,
    collider_get_material: *const c_void,
    // Añadido AL FINAL (fachada F3): raycast con máscara de capas.
    cast_ray_masked: *const c_void,
    // Añadido AL FINAL (fachada F-Dungeon): solape de caja orientada.
    overlap_box: *const c_void,
    // Añadidos AL FINAL (fachada RB/CC): forma de la cápsula del
    // CharacterController (radio/altura/piel, lectura y cambio en
    // caliente).
    character_get_shape: *const c_void,
    character_set_shape: *const c_void,
    // Añadidos AL FINAL (fachada de física): gravedad del mundo, matriz
    // de capas ignoradas, enabled de colliders por entidad y consultas
    // multi-impacto / por forma / solapes con máscara. Misma convención:
    // un ensamblado anterior no los lee y el lado C# nuevo los tolera a
    // null si un host viejo no los entrega.
    get_gravity: *const c_void,
    set_gravity: *const c_void,
    get_ignore_layer_collision: *const c_void,
    set_ignore_layer_collision: *const c_void,
    set_colliders_enabled: *const c_void,
    get_colliders_enabled: *const c_void,
    cast_ray_all: *const c_void,
    cast_shape: *const c_void,
    cast_shape_all: *const c_void,
    overlap_sphere_masked: *const c_void,
    overlap_capsule: *const c_void,
    // Añadido AL FINAL (causa segfault): forma/size/offset del collider.
    get_collider_shape: *const c_void,
    // Añadidos AL FINAL (vehículos): drive e info de WheelCollider.
    set_wheel_drive: *const c_void,
    get_wheel_info: *const c_void,
    // Añadidos AL FINAL (.144): Layer Overrides por collider
    // (include/exclude/priority de Unity) por (entidad, índice).
    collider_set_include_layers: *const c_void,
    collider_get_include_layers: *const c_void,
    collider_set_exclude_layers: *const c_void,
    collider_get_exclude_layers: *const c_void,
    collider_set_layer_override_priority: *const c_void,
    collider_get_layer_override_priority: *const c_void,
}

type InitPhysicsBridgeFn = unsafe extern "system" fn(*const PhysicsBridgeCallbacks);
type InitInputBridgeFn = unsafe extern "system" fn(*const c_void);
type InitScriptParamsBridgeFn = unsafe extern "system" fn(*const c_void);
type InitSceneBridgeFn = unsafe extern "system" fn(
    *const c_void, // scene_load
    *const c_void, // scene_active_name
    *const c_void, // scene_count
    *const c_void, // scene_name_at
);
/// Puente de animación con piel (bloque de skinning): entrega a C# el
/// callback `animator_play` para que `Animator.Play` llegue al motor. Es
/// un export NUEVO y separado a propósito: `InitSceneBridge` ya fijó sus
/// 4 punteros posicionales y tocarlo rompería los ensamblados viejos.
type InitAnimationBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_play
);
/// Puente de la máquina de estados de animación (bloque FSM): entrega a
/// C# los callbacks de parámetros, estado actual y crossfade del
/// Animator (`Animator.SetBool/SetFloat/SetTrigger`,
/// `Animator.GetCurrentState`, `Animator.CrossFade`). Export NUEVO y
/// separado, como los demás.
type InitAnimatorFsmBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_set_param
    *const c_void, // animator_current_state
    *const c_void, // animator_crossfade
);


/// Puente de lectura de parámetros del Animator (PE-2): entrega a C#
/// los lectores de parámetros (`Animator.GetFloat/GetInteger/GetBool/
/// GetParameter/parameterCount/ResetTrigger`). Export NUEVO y separado:
/// `InitAnimatorFsmBridge` ya fijó sus 3 punteros posicionales y los
/// ensamblados viejos dependen de ese orden. Dos exports de 4 y 3 punteros
/// en vez de uno de 7: `netcorehost::FnPtr` no está implementado para
/// funciones `system` de 7 argumentos (E0277) y el máximo probado en este
/// archivo es 4 (`InitSceneBridge`).
type InitAnimatorReadBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_get_param
    *const c_void, // animator_reset_trigger
    *const c_void, // animator_parameter_count
    *const c_void, // animator_parameter_at
);

/// Puente de lectura de estado del Animator (PE-3/PE-4): entrega a C# los
/// lectores de estado y de controlador (`Animator.Get*StateInfo/
/// IsInTransition`, `Animator.layerCount`). Export NUEVO y separado, como
/// el de parámetros.
type InitAnimatorStateBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_state_names
    *const c_void, // animator_state_times
    *const c_void, // animator_has_controller
);

/// Puente de parámetros vector del Animator (`Animator.SetVector/
/// GetVector`, obsoletos en Unity pero vivos en paquetes): export
/// NUEVO y separado, como los demás.
type InitAnimatorVectorBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_set_vector
    *const c_void, // animator_get_vector
);

/// Puente StateMachineBehaviour: entrega a C# el lector de metadatos
/// del controlador (`Animator.GetBehaviour(s)`, capas, estado).
/// Export NUEVO y separado, como los demás.
type InitAnimatorBehaviourBridgeFn = unsafe extern "system" fn(
    *const c_void, // animator_state_machine_json
);

/// Puente de luces (bloque de luces): entrega a C# los callbacks para
/// cambiar el color y la intensidad de la luz de una entidad
/// (`Light.color`, `Light.intensity`). Export NUEVO y separado, como los
/// demás.
type InitLightBridgeFn = unsafe extern "system" fn(
    *const c_void, // light_set_color
    *const c_void, // light_set_intensity
    *const c_void, // light_get_intensity
);

/// Puente de propiedades de luz (integración de iluminación): tipo,
/// rango y ángulos Spot de `Light`. Export NUEVO y separado, como los
/// demás.
type InitLightPropsBridgeFn = unsafe extern "system" fn(
    *const c_void, // light_set_type
    *const c_void, // light_set_range
    *const c_void, // light_set_spot_angles
);

/// Puente del interruptor de sombra de luz: `Light.castShadow` de C#.
/// Export NUEVO y separado, como los demás.
type InitLightShadowBridgeFn = unsafe extern "system" fn(
    *const c_void, // light_set_cast_shadow
    *const c_void, // light_get_cast_shadow
);
/// Puente de UI dinámica (Canvas v2): entrega a C# los callbacks
/// para mutar texto, imagen y rect de las entidades con UI
/// (clases Text, Image y RectTransform). Export NUEVO y separado.
#[repr(C)]
struct UiBridgeCallbacks {
    ui_set_text: *const c_void,
    ui_set_font_size: *const c_void,
    ui_set_text_color: *const c_void,
    ui_set_image_sprite: *const c_void,
    ui_set_image_color: *const c_void,
    ui_set_button_color: *const c_void,
    ui_set_anchored_pos: *const c_void,
    ui_set_size_delta: *const c_void,
    // Añadidos AL FINAL (drag & drop): getters del último gesto.
    ui_get_dragged_id: *const c_void,
    ui_get_drop_target_id: *const c_void,
    ui_set_background_color: *const c_void,
    ui_set_border_radius: *const c_void,
    ui_set_opacity: *const c_void,
    ui_set_overflow: *const c_void,
    ui_set_letter_spacing: *const c_void,
    ui_set_border: *const c_void,
    ui_set_anchor_min: *const c_void,
    ui_set_anchor_max: *const c_void,
    ui_set_pivot: *const c_void,
    // Añadidos AL FINAL (RawImage, paquete 1 de controles): el orden
    // debe ser idéntico en RuntimeBridge.cs o los delegados quedan basura.
    ui_set_raw_image_texture: *const c_void,
    ui_set_raw_image_color: *const c_void,
    ui_set_raw_image_uv_rect: *const c_void,
    // Añadidos AL FINAL (AspectRatioFitter, paquete 2 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_aspect_ratio_fitter_mode: *const c_void,
    ui_set_aspect_ratio_fitter_ratio: *const c_void,
    // Añadidos AL FINAL (Text finos, paquete 3 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_text_bold: *const c_void,
    ui_set_text_italic: *const c_void,
    ui_set_text_auto_size: *const c_void,
    ui_set_text_min_size: *const c_void,
    ui_set_text_max_size: *const c_void,
    // Añadidos AL FINAL (Image finos, paquete 4 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_image_type: *const c_void,
    ui_set_image_border: *const c_void,
    ui_set_image_fill_amount: *const c_void,
    ui_set_image_fill_method: *const c_void,
    ui_set_image_fill_origin: *const c_void,
    // Añadidos AL FINAL (Button finos, paquete 5 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_button_color_normal: *const c_void,
    ui_set_button_color_highlighted: *const c_void,
    ui_set_button_color_pressed: *const c_void,
    ui_set_button_color_selected: *const c_void,
    ui_set_button_color_disabled: *const c_void,
    ui_set_button_color_multiplier: *const c_void,
    ui_set_button_fade_duration: *const c_void,
    ui_set_button_transition: *const c_void,
    // Añadidos AL FINAL (InputField finos, paquete 6 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_input_text: *const c_void,
    ui_set_input_placeholder: *const c_void,
    ui_set_input_font_size: *const c_void,
    ui_set_input_color: *const c_void,
    ui_set_input_content_type: *const c_void,
    ui_set_input_character_limit: *const c_void,
    // Añadidos AL FINAL (Toggle + ToggleGroup, paquete 7 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_toggle_is_on: *const c_void,
    ui_set_toggle_graphic: *const c_void,
    ui_set_toggle_group: *const c_void,
    ui_set_toggle_group_allow_switch_off: *const c_void,
    // Añadidos AL FINAL (Slider, paquete 8 de controles): mismo orden
    // en RuntimeBridge.cs.
    ui_set_slider_min_value: *const c_void,
    ui_set_slider_max_value: *const c_void,
    ui_set_slider_value: *const c_void,
    ui_set_slider_whole_numbers: *const c_void,
    ui_set_slider_direction: *const c_void,
    ui_set_slider_fill_color: *const c_void,
    ui_set_slider_handle_color: *const c_void,
    // Añadidos AL FINAL (Scrollbar, paquete 9 de controles): mismo
    // orden en RuntimeBridge.cs.
    ui_set_scrollbar_value: *const c_void,
    ui_set_scrollbar_size: *const c_void,
    ui_set_scrollbar_number_of_steps: *const c_void,
    ui_set_scrollbar_direction: *const c_void,
    ui_set_scrollbar_handle_color: *const c_void,
    // Añadidos AL FINAL (Dropdown, paquete 10 de controles): mismo
    // orden en RuntimeBridge.cs.
    ui_set_dropdown_options: *const c_void,
    ui_set_dropdown_value: *const c_void,
    // Añadidos AL FINAL (Shadow/Outline, paquete 11 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_shadow_effect_color: *const c_void,
    ui_set_shadow_effect_distance: *const c_void,
    ui_set_outline_effect_color: *const c_void,
    ui_set_outline_effect_distance: *const c_void,
    ui_set_outline_use_graphic_alpha: *const c_void,
    // Añadidos AL FINAL (Mask, paquete 12 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_mask_show_mask_graphic: *const c_void,

    // Añadidos AL FINAL (ScrollRect, paquete 13 de controles):
    // mismo orden en RuntimeBridge.cs.
    ui_set_scroll_rect_horizontal: *const c_void,
    ui_set_scroll_rect_vertical: *const c_void,
    ui_set_scroll_rect_movement_type: *const c_void,
    ui_set_scroll_rect_elasticity: *const c_void,
    ui_set_scroll_rect_inertia: *const c_void,
    ui_set_scroll_rect_deceleration_rate: *const c_void,
    ui_set_scroll_rect_scroll_sensitivity: *const c_void,
    ui_set_scroll_rect_content: *const c_void,
    ui_set_scroll_rect_horizontal_scrollbar: *const c_void,
    ui_set_scroll_rect_vertical_scrollbar: *const c_void,
    ui_set_scroll_rect_normalized_position: *const c_void,
    // AL FINAL, tras los paquetes de controles (F10, despachador):
    // info del botón nativo
    // de una entidad, para materializar su Button en la fachada.
    ui_get_button_info: *const c_void,
    // AL FINAL (render de malla UI personalizada): mismo orden
    // en RuntimeBridge.cs.
    ui_set_custom_mesh: *const c_void,
    ui_clear_custom_mesh: *const c_void,
}

type InitUiBridgeFn = unsafe extern "system" fn(*const UiBridgeCallbacks);

/// Puente de materiales (M5): entrega a C# los callbacks de
/// `Material`/`MeshRenderer` (handles generacionales, JSON parcial y
/// ultimo error). Export NUEVO y separado, como los demas. Un solo
/// puntero a struct (patron UI): el trait `FnPtr` de netcorehost no
/// implementa fns `extern "system"` de 9 argumentos, asi que los 9
/// callbacks viajan dentro de la struct, en el orden exacto que
/// declara `MaterialBridgeCallbacks` en C#.
/// CORRECCION LU 2026-11-30: la primera version del lado C# esperaba 9
/// IntPtr separados mientras Rust pasaba un puntero a struct; el
/// desalineamiento dejaba los delegados con punteros basura y el
/// coreclr_test moria con SIGSEGV al inicializar. El lado C# ahora
/// recibe la struct (ver `RuntimeBridge.InitMaterialBridge`).
#[repr(C)]
struct MaterialBridgeCallbacks {
    material_get_shared: *const c_void,
    material_get_instance: *const c_void,
    material_get_shared_name: *const c_void,
    material_get_json: *const c_void,
    material_set_shared: *const c_void,
    material_set_json: *const c_void,
    material_release_instance: *const c_void,
    material_range_count: *const c_void,
    material_last_error: *const c_void,
    material_get_by_name: *const c_void,
    // Anadido AL FINAL (.147 MaterialPropertyBlock): mismo orden en C#.
    material_set_property_color: *const c_void,
}

/// Inicializador managed del puente de materiales (`InitMaterialBridge`).
type InitMaterialBridgeFn = unsafe extern "system" fn(*const MaterialBridgeCallbacks);

/// Puente de mallas dinámicas (`Mesh.colors32`): dos callbacks en
/// struct, mismo patrón que materiales. Export nuevo y separado.
#[repr(C)]
struct MeshBridgeCallbacks {
    mesh_set_vertex_colors: *const c_void,
    mesh_vertex_count: *const c_void,
}

type InitMeshBridgeFn = unsafe extern "system" fn(*const MeshBridgeCallbacks);


/// Puente de consulta de ejes de entrada (Input v2): entrega al
/// managed los callbacks para contar los ejes configurados y
/// leer su nombre por índice (su caché nombre → índice). Export
/// NUEVO y separado, como los demás.
#[repr(C)]
pub struct InputAxesCallbacks {
    /// `crate::bindings::input_axis_count`
    input_axis_count: *const c_void,
    /// `crate::bindings::input_axis_name`
    input_axis_name: *const c_void,
}

type InitInputAxesBridgeFn = unsafe extern "system" fn(*const InputAxesCallbacks);
/// Puente del punto de interacción de los grafos (bloque homónimo):
/// entrega a C# los callbacks para publicar y limpiar el vec4 global que
/// leen los shaders de grafo (`Shader.SetInteractionPoint`). Export NUEVO
/// y separado, como el de animación.
type InitInteractionBridgeFn = unsafe extern "system" fn(
    *const c_void, // graph_set_interaction_point
    *const c_void, // graph_clear_interaction_point
);
/// Puente de la huella de caja del canal de interacción (bloque
/// «huella con forma»): entrega a C# el callback para publicar la
/// interacción con forma de caja (`Shader.SetInteractionBox`). Export
/// NUEVO y separado, como los demás: `InitInteractionBridge` ya fijó
/// sus 2 punteros posicionales y tocarlo rompería los ensamblados que
/// lo importan.
type InitInteractionBoxBridgeFn = unsafe extern "system" fn(
    *const c_void, // graph_set_interaction_box
);
/// Puente de los globales con nombre (R6-A, `Shader.SetGlobal*`):
/// entrega a C# los callbacks para publicar y limpiar globales de
/// usuario (float, Vector3, Color). Export NUEVO y separado, como los
/// demás: tocar uno existente rompería los ensamblados que ya lo
/// importan con sus punteros posicionales.
type InitGlobalValuesBridgeFn = unsafe extern "system" fn(
    *const c_void, // graph_set_global_float
    *const c_void, // graph_set_global_vector
    *const c_void, // graph_set_global_color
    *const c_void, // graph_clear_global
);
/// Puente de texturas globales (R6-A2, `Shader.SetGlobalTexture`). Export
/// NUEVO y separado: `InitGlobalValuesBridgeFn` conserva sus 4 punteros.
/// `ClearGlobal` ya libera la textura (lo hace `GlobalRegistry::clear`).
type InitGlobalTexturesBridgeFn = unsafe extern "system" fn(
    *const c_void, // graph_set_global_texture
);
/// Puente de instanciación real de entidades (bloque homónimo):
/// entrega a C# los callbacks para crear, destruir, activar/desactivar
/// entidades de la escena viva y consultar sus conteos
/// (`GameObject.Spawn`, `Object.Destroy`, `EntityPool`). Export NUEVO y
/// separado, como los demás: tocar uno existente rompería los
/// ensamblados que ya lo importan con sus punteros posicionales.
type InitSpawnBridgeFn = unsafe extern "system" fn(
    *const c_void, // entity_spawn
    *const c_void, // entity_destroy
    *const c_void, // entity_set_active
    *const c_void, // entity_count
    *const c_void, // entity_physics_counts
);
/// Puente de instanciación de Prefabs desde C# (bloque homónimo):
/// export nuevo y separado, como los demás; entrega un único callback
/// (`entity_instantiate_prefab`) al ensamblado managed.
type InitPrefabBridgeFn = unsafe extern "system" fn(
    *const c_void, // entity_instantiate_prefab
);
/// Puente de clonación de entidades (PS-3, `Object.Instantiate`):
/// export nuevo y separado, como los demás; entrega un único callback
/// (`entity_clone`) al ensamblado managed.
type InitCloneBridgeFn = unsafe extern "system" fn(
    *const c_void, // entity_clone
);
/// Puente de niebla en vivo (afinado visual de la Fase 9): entrega a
/// C# el callback para fijar la niebla de la escena desde un script
/// (`RuntimeBridge.SetFog`, sistemas de clima). Export NUEVO y
/// separado, como los demás.
type InitFogBridgeFn = unsafe extern "system" fn(
    *const c_void, // scene_set_fog
);
/// Puente de DontDestroyOnLoad (Unity): entrega a C# el callback para
/// marcar una entidad que sobrevive al cambio de escena
/// (`Object.DontDestroyOnLoad`). Export NUEVO y separado, como los
/// demás.
type InitDontDestroyOnLoadBridgeFn = unsafe extern "system" fn(
    *const c_void, // entity_dont_destroy_on_load
);
/// Puente de CONSULTA DontDestroyOnLoad (puente Canvas/DDOL):
/// entrega a C# el callback para saber si una entidad es
/// superviviente (`Object.IsDontDestroyOnLoad`, raíz o subárbol de
/// raíz marcada). Export NUEVO y separado del de marcado: tocar
/// `InitDontDestroyOnLoadBridge` rompería los ensamblados que ya
/// importan su único puntero posicional.
type InitDontDestroyOnLoadQueryBridgeFn = unsafe extern "system" fn(
    *const c_void, // entity_is_dont_destroy_on_load
);
/// Puente de entidad vacía (paquete 4): entrega a C# el callback para
/// crear una entidad vacía en la escena viva
/// (`RuntimeBridge.CreateEmptyEntity`, el `new GameObject()` de
/// Unity). Export NUEVO y separado, como los demás.
type InitCreateEmptyEntityBridgeFn = unsafe extern "system" fn(
    *const c_void, // create_empty_entity
);
/// Puente de ScriptableObject (paquete 2): entrega a C# el callback
/// para leer el `.so.json` de un asset por su guid
/// (`RuntimeBridge.ScriptableObjectJson`). Export NUEVO y separado,
/// como los demás.
type InitScriptableObjectBridgeFn = unsafe extern "system" fn(
    *const c_void, // scriptable_object_json
);
/// Puente de FOV de la cámara principal (Fase 10): entrega a C# el
/// callback para fijar el FOV desde un script
/// (`RuntimeBridge.SetCameraFov`, miras con zoom). Export NUEVO y
/// separado, como los demás.
type InitCameraFovBridgeFn = unsafe extern "system" fn(
    *const c_void, // scene_set_camera_fov
);
/// Puente de consultas de escena (paquete LookAt/Camera.main):
/// entrega a C# UN puntero a la tabla `SceneQueryCallbacks` de
/// bindings (nombre, tag, cámaras), como manda la regla de la casa
/// para puentes con varios callbacks.
type InitSceneQueryBridgeFn = unsafe extern "system" fn(
    *const c_void, // &SCENE_QUERY_CALLBACKS
);
type CreateScriptInstanceFn = unsafe extern "system" fn(u64, *const c_char) -> i32;
/// CreateScriptInstanceEx(entidad, claseUtf8, ocurrencia, generación)
/// -> handle: como el clásico, pero la fachada conoce la identidad
/// completa de la instancia (qué ocurrencia de la clase en la
/// entidad y de qué generación de escena nació). Export opcional:
/// sin él se cae al clásico y la identidad completa vive solo aquí.
type CreateScriptInstanceExFn =
    unsafe extern "system" fn(u64, *const c_char, u32, u64) -> i32;
type UpdateScriptInstanceFn = unsafe extern "system" fn(i32, f32);
type DestroyScriptInstanceFn = unsafe extern "system" fn(i32);
/// DestroyAllScriptInstances() -> i32: destruye TODAS las instancias
/// managed en una llamada (0 = éxito). Export opcional: sin él se
/// destruye handle a handle con el clásico.
type DestroyAllScriptInstancesFn = unsafe extern "system" fn() -> i32;
/// PurgeSceneGeneration(generación, supervivientesCsvUtf8) -> i32:
/// la fachada destruye lo de generaciones viejas no superviviente,
/// re-sella supervivientes y purga _entityMap/cachés. Opcional.
type PurgeSceneGenerationFn = unsafe extern "system" fn(u64, *const c_char) -> i32;
/// SyncSceneGeneration(generación) -> u64: fija en C# la generación
/// vigente del proceso (nunca retrocede) y devuelve la que quedó.
/// Opcional: sin él, la generación viaja solo en create/purge.
type SyncSceneGenerationFn = unsafe extern "system" fn(u64) -> u64;
/// ScriptInstanceAlive(handle) -> i32: 1 si el handle sigue vivo en
/// C#, 0 si no. Confirmación transaccional del destroy en bloque:
/// el registro Rust solo olvida lo confirmado muerto. Opcional.
type ScriptInstanceAliveFn = unsafe extern "system" fn(i32) -> i32;
/// SceneGenerationProbe(búfer, capacidad) -> i32: JSON con los
/// conteos reales de la sonda de generación (Awake/OnDisable/
/// OnDestroy/Update y vivas por generación). Opcional.
type SceneGenerationProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// Entrega el clic de un botón del Canvas al runtime C#: entidad pulsada y
/// nombre de la acción (`UIButtonData.on_click_action`). Devuelve 0 si el
/// método nombrado se invocó; códigos negativos según el motivo (ver
/// `RuntimeBridge.InvokeButtonClick` en el lado C#).
type InvokeButtonClickFn = unsafe extern "system" fn(u64, *const c_char) -> i32;
/// Entrega un evento de puntero del despachador de UI (F10) al
/// runtime C#. Los campos viajan en una struct por puntero: la
/// firma con 9 argumentos sueltos supera la aridad que netcorehost
/// resuelve como FnPtr (misma corrección que el FFI de contacto).
/// Devuelve 0 si se despachó; códigos negativos según el motivo
/// (ver `RuntimeBridge.DispatchPointerEvent` en el lado C#).
type DispatchPointerEventFn = unsafe extern "system" fn(*const PointerEventFfi) -> i32;

/// Evento de puntero en la frontera (espejo de `PointerEventNative`
/// en RuntimeBridge.cs, mismo orden y tipos): entidad objetivo,
/// código de evento (ver `glass_ui::eventos::EventoPuntero::codigo`),
/// posición y posición de pulsación en píxeles del Canvas, botón
/// (0 izq, 1 der, 2 medio), si el gesto arrastra y la entidad
/// arrastrada (para Drop).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PointerEventFfi {
    pub entity_id: u64,
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub button: i32,
    pub press_x: f32,
    pub press_y: f32,
    pub dragging: i32,
    pub dragged_id: u64,
}
/// Tick gestionado por lotes (bloque «FFI por lotes»): una sola
/// llamada por frame para todos los scripts; el gestionado itera
/// sus instancias y trabaja sobre la caché de transforms del frame.
type TickAllScriptsFn = unsafe extern "system" fn(f32);
/// CanvasUpdatePhase(en_juego) -> i32: fase Canvas general del
/// motor (puente Canvas/DDOL), espejo de `Canvas.willRenderCanvases` +
/// `CanvasUpdateRegistry` de Unity. La app la llama UNA vez por
/// frame pintado, tras Update/LateUpdate y antes de construir los
/// lotes UI/render, también en Edit (sin tick de scripts de
/// usuario) y en pausa. `en_juego` = 1 en Play/standalone, 0 en
/// Edit: solo informa a los contadores/sonda, la fase corre igual.
/// Devuelve cuántos elementos sucios reconstruyó o -1 ante error
/// interno ya logueado. Export opcional: una fachada anterior no
/// lo exporta y el flush sigue donde estaba (dentro del tick Play
/// de esa fachada), declarado al inicializar.
type CanvasUpdatePhaseFn = unsafe extern "system" fn(i32) -> i32;
/// CanvasDdolProbe(acción, raíz, hijo, suelta, búfer, capacidad)
/// -> i32: JSON de la sonda E2E del puente Canvas/DDOL (fase en
/// Edit sin Play, drenaje medido, consulta DDOL por
/// raíz/subárbol). Acciones idempotentes (el protocolo de búfer
/// invoca dos veces): 0 preparar, 1 leer, 2 marcar raíz y leer,
/// 3 limpiar y leer, 4 motor anterior sin anuncio + tick de fallback. Solo responde con GLASS_CANVAS_DDOL_PROBE=1
/// en el entorno; sin él devuelve error. Opcional.
type CanvasDdolProbeFn = unsafe extern "system" fn(i32, u64, u64, u64, *mut u8, i32) -> i32;
/// LayoutDoradoProbeRun(búfer, capacidad) -> i32: JSON de la sonda
/// E2E layout-ui (escenario dorado: grupo horizontal, ignoreLayout,
/// cola por raíz, ascenso desde hijo, ContentSizeFitter). La
/// medición reconstruye el escenario limpio en cada llamada, así
/// que es idempotente ante la doble invocación del protocolo de
/// búfer. Solo responde con GLASS_LAYOUT_DORADO=1 en el entorno;
/// sin él devuelve error. Opcional.
type LayoutDoradoProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// AbiertosProbeRun(búfer, capacidad) -> i32: JSON de la sonda E2E
/// del bloque abiertos (grafo/arma SerializeReference, vector
/// Animator, cursor). Solo responde con GLASS_ABIERTOS=1. Opcional.
type AbiertosProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// StopTeardownProbe(búfer, capacidad) -> i32: JSON de la sonda E2E
/// de Stop/teardown (contadores Awake/OnDisable/OnDestroy de
/// SondaStopTeardown). Solo responde con GLASS_STOP_PROBE=1.
/// Opcional.
type StopTeardownProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// SmbProbeRun(búfer, capacidad) -> i32: JSON de la sonda E2E de
/// StateMachineBehaviour. Solo responde con GLASS_SMB=1. Opcional.
type SmbProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// InitCanvasPhaseBridge(): anuncio de handshake al inicializar —
/// este motor llama a CanvasUpdatePhase cada frame pintado, así
/// que el tick Play de la fachada deja de drenar (sin doble
/// flush). Sin anuncio (motor anterior + DLL nueva) el tick
/// conserva el drenaje como fallback. Opcional.
type InitCanvasPhaseBridgeFn = unsafe extern "system" fn();
/// Copia C del impacto para el export managed (punto, normal, impulso,
/// velocidad relativa). Se pasa por puntero: la firma con 10 floats
/// sueltos supera la aridad que netcorehost resuelve como FnPtr.
/// Punto individual del FFI de contacto (32 bytes): espejo de
/// `glass_physics::ContactPointInfo`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ContactPointFfi {
    point: [f32; 3],
    normal: [f32; 3],
    separation: f32,
    impulse: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ContactInfoFfi {
    point: [f32; 3],
    normal: [f32; 3],
    impulse: f32,
    relative_velocity: [f32; 3],
    // Extensión D5: puntos individuales tras el prefijo histórico
    // (que no se reordena); contrato con la fachada: 8 puntos y el
    // conteo al final. Tamaño total 300 bytes.
    points: [ContactPointFfi; glass_physics::MAX_PUNTOS_CONTACTO],
    point_count: u32,
}

const _: () = assert!(std::mem::size_of::<ContactPointFfi>() == 32);
const _: () = assert!(std::mem::size_of::<ContactInfoFfi>() == 300);

/// Export managed de la Fase 1: (entidad, otra entidad, kind, es_trigger,
/// nombre, puntero al impacto o nulo).
type DispatchContactEventFn = unsafe extern "system" fn(
    u64,
    u64,
    i32,
    i32,
    *const std::ffi::c_char,
    *const ContactInfoFfi,
);

/// Evento de animación hacia un script C#: (entidad, nombre del evento,
/// valor numérico, hay_valor, texto opcional).
type DispatchAnimEventFn = unsafe extern "system" fn(u64, *const std::ffi::c_char, f32, i32, *const std::ffi::c_char);
/// Cambio de estado de la FSM: (entidad, nombre del estado, entró 1/0).
type DispatchStateEventFn = unsafe extern "system" fn(u64, *const std::ffi::c_char, i32);
/// Callback StateMachineBehaviour: (entidad, JSON del evento).
type DispatchStateMachineBehaviourFn =
    unsafe extern "system" fn(u64, *const std::ffi::c_char);
/// LoadScriptAssembly(pathUtf8) -> i32; 0 = éxito.
type LoadScriptAssemblyFn = unsafe extern "system" fn(*const c_char) -> i32;

/// Lee un texto UTF-8 de un export con la convención de búfer de la
/// fachada: la primera llamada (sin búfer) devuelve los bytes que
/// necesita el texto; la segunda lo escribe. `None` ante cualquier
/// código negativo o UTF-8 inválido.
fn leer_json_bufer(consultar: impl Fn(*mut u8, i32) -> i32) -> Option<String> {
    let necesario = consultar(std::ptr::null_mut(), 0);
    if necesario <= 0 {
        return None;
    }
    let mut bufer = vec![0u8; necesario as usize];
    let escrito = consultar(bufer.as_mut_ptr(), necesario);
    if escrito < 0 {
        return None;
    }
    bufer.truncate((escrito.min(necesario)) as usize);
    String::from_utf8(bufer).ok()
}
/// ApplyScriptData(handle, jsonUtf8) -> i32 (C0, huésped MonoBehaviour):
/// 0 = aplicado, 1 = no aplica (no es huésped); negativos = error.
type ApplyScriptDataFn = unsafe extern "system" fn(i32, *const c_char) -> i32;
/// DescribeScriptClass(nombreUtf8, búfer, capacidad) -> i32: bytes del
/// JSON de descriptores (escritos si el búfer cabía); -1 = clase no
/// encontrada, -2 = no es MonoBehaviour, -3 = error interno.
type DescribeScriptClassFn = unsafe extern "system" fn(*const c_char, *mut u8, i32) -> i32;
/// ResourcesLoad(rutaUtf8, búfer, capacidad) -> i32 (PS-1B): bytes del
/// JSON del snapshot del activo cargado por Resources.Load (escritos si
/// el búfer cabía); -1 = no encontrado, -3 = error interno.
type ResourcesLoadFn = unsafe extern "system" fn(*const c_char, *mut u8, i32) -> i32;
/// GetInstanceIdForEntity(entityId) -> i32 (PS-3): el GetInstanceID()
/// real de la fachada para la entidad dada; i32::MIN = error interno.
type GetInstanceIdForEntityFn = unsafe extern "system" fn(u64) -> i32;
/// InstantiateEntity(entityId, parentId, useParent) -> u64 (PS-3):
/// clona la entidad por el Object.Instantiate real de la fachada;
/// devuelve el EntityId de la raíz copia, 0 si el clon falló.
type InstantiateEntityFn = unsafe extern "system" fn(u64, u64, i32) -> u64;
/// ScriptInspect(entityId, queryUtf8, búfer, capacidad) -> i32:
/// inspección genérica por reflexión de los scripts vivos de la
/// entidad (campos/propiedades y vigilancia de eventos C#) para la
/// herramienta MCP glass_script_inspect; misma convención de búfer.
type ScriptInspectFn = unsafe extern "system" fn(u64, *const c_char, *mut u8, i32) -> i32;
/// Texture2DProbe(argsUtf8, búfer, capacidad) -> i32 (PS-4): recibe
/// el JSON de argumentos de la sonda de texturas y escribe el JSON de
/// hechos medidos sobre la Texture2D creada por la fachada;
/// -3 = error interno.
type Texture2DProbeFn = unsafe extern "system" fn(*const c_char, *mut u8, i32) -> i32;
/// LightProbesInfo(búfer, capacidad) -> i32 (PS-5): escribe el JSON
/// con el estado del registro de LightProbes medido por la fachada;
/// negativos = error, misma convención que ListScriptClasses.
type LightProbesInfoFn = unsafe extern "system" fn(*mut u8, i32) -> i32;

/// DestroyImmediateProbe(búfer, capacidad) -> i32 (paquete P-A):
/// ejercita Object.DestroyImmediate real (GameObject, Component,
/// ScriptableObject, Transform protegido, doble destrucción) y
/// escribe el JSON de hechos medidos; -3 = error interno.
type DestroyImmediateProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// ScreenshotProbe(búfer, capacidad) -> i32 (PS-6): ejercita la receta
/// completa de miniatura sobre la captura de la fachada y escribe el
/// JSON de hechos medidos; -3 = error interno. Sin frame publicado
/// escribe un JSON con `ok:false`, que no es un error.
type ScreenshotProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// LifecycleProbe(búfer, capacidad) -> i32 (PS-7): ejercita el ciclo
/// de vida de MonoBehaviour añadidos por código y el clonado de
/// Instantiate, y escribe el JSON de hechos medidos; -3 = error interno.
type LifecycleProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// NucleoProbe(búfer, capacidad) -> i32 (frente núcleo): ejercita
/// los huecos de fachada núcleo y escribe el JSON de hechos
/// medidos; -3 = error interno.
type NucleoProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// ListScriptClasses(búfer, capacidad) -> i32: misma convención de
/// búfer; JSON con las clases de script alojables.
type ListScriptClassesFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// InvokeScriptMethod(entidad, métodoUtf8) -> i32 (vía de
/// [ContextMenu]): 0 = invocado; negativos = error.
type InvokeScriptMethodFn = unsafe extern "system" fn(u64, *const c_char) -> i32;
/// RunRuntimeInitHooks(momento) -> i32: ganchos
/// [RuntimeInitializeOnLoadMethod] corridos; negativos = error.
type RunRuntimeInitHooksFn = unsafe extern "system" fn(i32) -> i32;
/// ResetUserStatics() -> i32: domain reload equivalente (frente 3):
/// campos estáticos del proyecto reiniciados a su inicializador;
/// 0 = sin proyecto cargado; -1 = error interno ya logueado.
type ResetUserStaticsFn = unsafe extern "system" fn() -> i32;
/// DomainReloadProbe(búfer, capacidad) -> i32: JSON de la sonda
/// E2E de domain reload (contador/handlers medidos Play->reset->Play).
type DomainReloadProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// SerializedObjectProbe(búfer, capacidad) -> i32: JSON de la sonda
/// E2E de objeto serializado (sobre reaplicado sin pisar la clave de
/// instancia fijada por Initialise; jerarquía recursiva sin ciclo).
type SerializedObjectProbeFn = unsafe extern "system" fn(*mut u8, i32) -> i32;
/// Init dedicado del lote de transforms (patrón de la casa: Init
/// nuevo y separado; nunca se toca un Init existente). Recibe los
/// dos punteros que C# usará para pedir y devolver el lote completo
/// de transforms en un solo cruce.
type InitTransformBatchBridgeFn = unsafe extern "system" fn(*const c_void, *const c_void);

/// Identidad completa de una instancia de script viva.
///
/// Entidad+clase no basta: una entidad puede llevar dos veces la
/// misma clase (ocurrencia) y una escena recargada reutiliza ids
/// (generación, ver `SceneState::generation` en glass_core). Dos
/// instancias con la misma clave son la misma instancia lógica; al
/// cambiar de escena, las claves de la generación vieja son
/// obsoletas salvo supervivientes DontDestroyOnLoad, que se
/// re-sellan a la generación nueva (`destroy_stale`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceKey {
    pub generation: u64,
    pub entity_id: u64,
    pub class: String,
    pub occurrence: u32,
}

impl InstanceKey {
    pub fn new(
        generation: u64,
        entity_id: u64,
        class: impl Into<String>,
        occurrence: u32,
    ) -> Self {
        Self {
            generation,
            entity_id,
            class: class.into(),
            occurrence,
        }
    }
}

pub struct ScriptHost {
    pub is_initialized: bool,
    _context: Option<HostfxrContext<InitializedForRuntimeConfig>>,
    create_instance_fn: Option<CreateScriptInstanceFn>,
    /// Opcional: identidad completa al crear (ocurrencia+generación).
    create_instance_ex_fn: Option<CreateScriptInstanceExFn>,
    update_instance_fn: Option<UpdateScriptInstanceFn>,
    destroy_instance_fn: Option<DestroyScriptInstanceFn>,
    /// Opcional: destrucción de todas las instancias en una llamada.
    destroy_all_instances_fn: Option<DestroyAllScriptInstancesFn>,
    purge_generation_fn: Option<PurgeSceneGenerationFn>,
    sync_generation_fn: Option<SyncSceneGenerationFn>,
    instance_alive_fn: Option<ScriptInstanceAliveFn>,
    scene_generation_probe_fn: Option<SceneGenerationProbeFn>,
    /// Generación de escena vigente según Rust (contador monótono
    /// del proceso en glass_core): única fuente para sellar spawns
    /// y se sincroniza a C# en cada transición. Nunca retrocede.
    generacion_vigente: u64,
    invoke_click_fn: Option<InvokeButtonClickFn>,
    /// Opcional (F10): las fachadas sin despachador de EventSystems
    /// no lo exportan; sin él los eventos de puntero no llegan a C#.
    dispatch_pointer_event_fn: Option<DispatchPointerEventFn>,
    /// Si existe, `update_all` hace UNA llamada gestionada por
    /// frame en lugar de una por instancia activa.
    tick_all_fn: Option<TickAllScriptsFn>,
    /// Opcional (puente Canvas/DDOL): fase Canvas pre-render que
    /// corre también en Edit. Sin export, no hay fase separada y
    /// el flush de la fachada vieja sigue en su tick Play.
    canvas_update_phase_fn: Option<CanvasUpdatePhaseFn>,
    /// Opcional (puente Canvas/DDOL): sonda E2E gated por entorno.
    canvas_ddol_probe_fn: Option<CanvasDdolProbeFn>,
    /// Opcional (layout-ui): sonda E2E dorada gated por entorno.
    layout_dorado_probe_fn: Option<LayoutDoradoProbeFn>,
    /// Opcional (bloque abiertos): sonda E2E gated por entorno.
    abiertos_probe_fn: Option<AbiertosProbeFn>,
    /// Opcional (Stop/teardown): sonda E2E gated por entorno.
    stop_teardown_probe_fn: Option<StopTeardownProbeFn>,
    /// Opcional (StateMachineBehaviour): sonda E2E gated por entorno.
    smb_probe_fn: Option<SmbProbeFn>,
    /// Opcional: fachadas anteriores no exportan el despacho SMB.
    state_machine_behaviour_fn: Option<DispatchStateMachineBehaviourFn>,
    contact_event_fn: Option<DispatchContactEventFn>,
    anim_event_fn: Option<DispatchAnimEventFn>,
    state_event_fn: Option<DispatchStateEventFn>,
    /// Opcional: las fachadas antiguas no lo exportan.
    load_script_assembly_fn: Option<LoadScriptAssemblyFn>,
    /// Opcional (C0): las fachadas sin huésped MonoBehaviour no lo exportan.
    apply_script_data_fn: Option<ApplyScriptDataFn>,
    /// Opcional: descriptores de clase para el Inspector (atributos).
    describe_script_class_fn: Option<DescribeScriptClassFn>,
    resources_load_fn: Option<ResourcesLoadFn>,
    /// Opcional (PS-3): las fachadas sin PS-3 no los exportan.
    get_instance_id_fn: Option<GetInstanceIdForEntityFn>,
    instantiate_entity_fn: Option<InstantiateEntityFn>,
    /// Opcional: inspección de scripts vivos para glass_script_inspect.
    script_inspect_fn: Option<ScriptInspectFn>,
    /// Opcional (PS-4): las fachadas sin PS-4 no lo exportan.
    texture2d_probe_fn: Option<Texture2DProbeFn>,
    /// Opcional (PS-5): las fachadas sin PS-5 no lo exportan.
    lightprobes_info_fn: Option<LightProbesInfoFn>,
    /// Opcional (paquete P-A): las fachadas sin este paquete no lo exportan.
    destroy_immediate_probe_fn: Option<DestroyImmediateProbeFn>,
    /// Opcional (PS-6): las fachadas sin PS-6 no lo exportan.
    screenshot_probe_fn: Option<ScreenshotProbeFn>,
    /// Opcional (PS-7): las fachadas sin PS-7 no lo exportan.
    lifecycle_probe_fn: Option<LifecycleProbeFn>,
    nucleo_probe_fn: Option<NucleoProbeFn>,
    /// Opcional: lista de clases de script para «Añadir Componente».
    list_script_classes_fn: Option<ListScriptClassesFn>,
    /// Opcional: invocación de métodos [ContextMenu].
    invoke_script_method_fn: Option<InvokeScriptMethodFn>,
    /// Opcional: ganchos [RuntimeInitializeOnLoadMethod].
    run_runtime_init_hooks_fn: Option<RunRuntimeInitHooksFn>,
    /// Opcional (frente 3): domain reload equivalente al entrar/
    /// salir de Play. Sin export, los estáticos sobreviven y se
    /// declara en el log al inicializar.
    reset_user_statics_fn: Option<ResetUserStaticsFn>,
    /// Opcional (frente 3): sonda E2E de domain reload.
    domain_reload_probe_fn: Option<DomainReloadProbeFn>,
    /// Opcional (frente DemoFacility .142): sonda de objeto serializado.
    serialized_object_probe_fn: Option<SerializedObjectProbeFn>,
    active_instances: HashMap<i32, InstanceKey>, // handle -> identidad completa
}

impl Default for ScriptHost {
    fn default() -> Self {
        Self::new()
    }
}


/// Pila alternativa amplia para el manejador SIGSEGV de CoreCLR.
///
/// Causa raíz medida (NeoFPS DemoFacility, gdb 2026-12-17): el JIT
/// usa null-checks implícitos (fault SIGSEGV con si_addr=nil que el
/// handler de CoreCLR convierte en NullReferenceException). En este
/// host el segundo fault ocurría DENTRO del handler de libcoreclr
/// escribiendo bajo rsp en la altstack: la pila alternativa heredada
/// (la que instala el runtime de Rust para su guard de stack
/// overflow, ~SIGSTKSZ) es demasiado pequeña para el dispatch de
/// excepciones de CoreCLR, y una excepción C# capturable tumbaba el
/// proceso con exit -11 en vez de llegar al try/catch. Con una
/// altstack de 1 MiB instalada antes de inicializar CoreCLR, el
/// mismo Play sobrevive y las excepciones se reportan capturadas.
/// Capacidad general del host, no del paquete: cualquier script
/// que lance NRE queda capturado como en Unity.
#[cfg(unix)]
fn instalar_altstack_amplia() {
    #[repr(C)]
    struct StackT {
        ss_sp: *mut std::ffi::c_void,
        ss_flags: i32,
        ss_size: usize,
    }
    extern "C" {
        fn sigaltstack(ss: *const StackT, old_ss: *mut StackT) -> i32;
    }
    const TAM: usize = 1024 * 1024;
    unsafe {
        let mut actual: StackT = std::mem::zeroed();
        if sigaltstack(std::ptr::null(), &mut actual) == 0
            && actual.ss_flags & 2 == 0 // SS_DISABLE
            && actual.ss_size >= TAM
        {
            return;
        }
        // Fuga deliberada: la altstack debe vivir todo el proceso.
        let mem = Box::leak(vec![0u8; TAM].into_boxed_slice());
        let ss = StackT {
            ss_sp: mem.as_mut_ptr() as *mut std::ffi::c_void,
            ss_flags: 0,
            ss_size: TAM,
        };
        if sigaltstack(&ss, std::ptr::null_mut()) == 0 {
            log::info!("Altstack de {TAM} B instalada para el handler SIGSEGV de CoreCLR");
        } else {
            log::warn!("No se pudo instalar la altstack amplia; las excepciones C# podrían tumbar el proceso");
        }
    }
}

#[cfg(not(unix))]
fn instalar_altstack_amplia() {}


impl ScriptHost {
    pub fn new() -> Self {
        Self {
            is_initialized: false,
            _context: None,
            create_instance_fn: None,
            create_instance_ex_fn: None,
            update_instance_fn: None,
            destroy_instance_fn: None,
            destroy_all_instances_fn: None,
            purge_generation_fn: None,
            sync_generation_fn: None,
            instance_alive_fn: None,
            scene_generation_probe_fn: None,
            generacion_vigente: 0,
            invoke_click_fn: None,
            dispatch_pointer_event_fn: None,
            tick_all_fn: None,
            canvas_update_phase_fn: None,
            canvas_ddol_probe_fn: None,
            layout_dorado_probe_fn: None,
            abiertos_probe_fn: None,
            stop_teardown_probe_fn: None,
            smb_probe_fn: None,
            state_machine_behaviour_fn: None,
            contact_event_fn: None,
            anim_event_fn: None,
            state_event_fn: None,
            load_script_assembly_fn: None,
            apply_script_data_fn: None,
            describe_script_class_fn: None,
            resources_load_fn: None,
            script_inspect_fn: None,
            get_instance_id_fn: None,
            instantiate_entity_fn: None,
            texture2d_probe_fn: None,
            lightprobes_info_fn: None,
            destroy_immediate_probe_fn: None,
            screenshot_probe_fn: None,
            lifecycle_probe_fn: None,
            nucleo_probe_fn: None,
            list_script_classes_fn: None,
            invoke_script_method_fn: None,
            run_runtime_init_hooks_fn: None,
            reset_user_statics_fn: None,
            domain_reload_probe_fn: None,
            serialized_object_probe_fn: None,
            active_instances: HashMap::new(),
        }
    }

    /// Initializes .NET CoreCLR host from the managed assembly output directory.
    pub fn initialize(&mut self, assembly_dir: &Path) -> Result<(), ScriptError> {
        let dll_path = assembly_dir.join("GlassEngine.Core.dll");
        let config_path = assembly_dir.join("GlassEngine.Core.runtimeconfig.json");

        if !dll_path.exists() {
            return Err(ScriptError::AssemblyNotFound(dll_path.display().to_string()));
        }
        if !config_path.exists() {
            return Err(ScriptError::AssemblyNotFound(config_path.display().to_string()));
        }

        instalar_altstack_amplia();
        log::info!("Cargando hostfxr para .NET CoreCLR...");
        // Si el runtime nativo de .NET no está, hostfxr devuelve CoreHostLibMissingFailure.
        let hostfxr = nethost::load_hostfxr().map_err(|e| {
            let dbg = format!("{e:?}");
            if dbg.contains("CoreHostLibMissingFailure") {
                ScriptError::SinHostfxr(dbg)
            } else {
                ScriptError::InitFailed(format!("Error cargando libhostfxr: {dbg}"))
            }
        })?;

        let config_pdc = PdCString::from_os_str(config_path.as_os_str())
            .map_err(|e| ScriptError::InitFailed(format!("Error en config path: {e:?}")))?;
        let dll_pdc = PdCString::from_os_str(dll_path.as_os_str())
            .map_err(|e| ScriptError::InitFailed(format!("Error en dll path: {e:?}")))?;

        log::info!("Inicializando runtime CoreCLR desde: {}", config_path.display());
        // Hay .NET pero no la versión 8.0.x → FrameworkMissingFailure.
        let context = hostfxr
            .initialize_for_runtime_config(&config_pdc)
            .map_err(|e| {
                let dbg = format!("{e:?}");
                if dbg.contains("FrameworkMissingFailure") {
                    ScriptError::SinFrameworkNet8(dbg)
                } else {
                    ScriptError::InitFailed(format!("Error inicializando config: {dbg}"))
                }
            })?;

        let loader = context.get_delegate_loader_for_assembly(dll_pdc)
            .map_err(|e| ScriptError::InitFailed(format!("Error obteniendo loader: {e:?}")))?;

        log::info!("Resolviendo delegados [UnmanagedCallersOnly] en GlassEngine.Core...");
        let bridge_type = pdcstr!("GlassEngine.Core.RuntimeBridge, GlassEngine.Core");

        let init_fn = loader.get_function_with_unmanaged_callers_only::<InitBridgeFn>(
            bridge_type,
            pdcstr!("InitBridge"),
        ).map_err(|e| ScriptError::DelegateResolutionFailed(format!("InitBridge: {e:?}")))?;

        let create_fn = loader.get_function_with_unmanaged_callers_only::<CreateScriptInstanceFn>(
            bridge_type,
            pdcstr!("CreateScriptInstance"),
        ).map_err(|e| ScriptError::DelegateResolutionFailed(format!("CreateScriptInstance: {e:?}")))?;

        let update_fn = loader.get_function_with_unmanaged_callers_only::<UpdateScriptInstanceFn>(
            bridge_type,
            pdcstr!("UpdateScriptInstance"),
        ).map_err(|e| ScriptError::DelegateResolutionFailed(format!("UpdateScriptInstance: {e:?}")))?;

        let destroy_fn = loader.get_function_with_unmanaged_callers_only::<DestroyScriptInstanceFn>(
            bridge_type,
            pdcstr!("DestroyScriptInstance"),
        ).map_err(|e| ScriptError::DelegateResolutionFailed(format!("DestroyScriptInstance: {e:?}")))?;

        // Connect Rust callbacks to C# RuntimeBridge
        log::info!("Vinculando callbacks Rust <-> C# FFI...");
        unsafe {
            init_fn(
                get_transform as *const c_void,
                set_transform as *const c_void,
                log_message as *const c_void,
            );
        }

        if let Ok(init_hierarchy_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitHierarchyBridgeFn>(
                bridge_type,
                pdcstr!("InitHierarchyBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Hierarchy FFI...");
            unsafe {
                init_hierarchy_fn(&validar_tabla_callbacks("Hierarchy", HierarchyBridgeCallbacks {
                    get_parent: get_parent as *const c_void,
                    set_parent: set_parent as *const c_void,
                    get_world_transform: get_world_transform as *const c_void,
                    set_world_transform: set_world_transform as *const c_void,
                    get_child_count: get_child_count as *const c_void,
                    get_child: get_child as *const c_void,
                    get_entity_name: get_entity_name as *const c_void,
                }));
            }
        }

        if let Ok(init_audio_fn) = loader.get_function_with_unmanaged_callers_only::<InitAudioBridgeFn>(
            bridge_type,
            pdcstr!("InitAudioBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Audio FFI...");
            let audio_callbacks = AudioBridgeCallbacks {
                play_2d: glass_audio::glass_audio_play_2d as *const c_void,
                play_3d: glass_audio::glass_audio_play_3d as *const c_void,
                set_source_position: glass_audio::glass_audio_set_source_position as *const c_void,
                set_listener_transform: glass_audio::glass_audio_set_listener_transform as *const c_void,
                stop: glass_audio::glass_audio_stop as *const c_void,
                play_2d_on_bus: glass_audio::glass_audio_play_2d_on_bus as *const c_void,
                play_3d_on_bus: glass_audio::glass_audio_play_3d_on_bus as *const c_void,
                pause: glass_audio::glass_audio_pause as *const c_void,
                resume: glass_audio::glass_audio_resume as *const c_void,
                clip_info: glass_audio::glass_audio_clip_info as *const c_void,
                play_2d_on_bus_filtros: glass_audio::glass_audio_play_2d_on_bus_filtros as *const c_void,
                play_3d_on_bus_filtros: glass_audio::glass_audio_play_3d_on_bus_filtros as *const c_void,
                set_source_filters: glass_audio::glass_audio_set_source_filters as *const c_void,
                set_listener_filters: glass_audio::glass_audio_set_listener_filters as *const c_void,
            };
            let audio_callbacks = validar_tabla_callbacks("Audio", audio_callbacks);
            unsafe {
                init_audio_fn(&audio_callbacks as *const AudioBridgeCallbacks);
            }
        }

        if let Ok(init_particles_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitParticleBridgeFn>(
                bridge_type,
                pdcstr!("InitParticleBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Particles FFI...");
            unsafe {
                init_particles_fn(
                    glass_particles::glass_particles_play as *const c_void,
                    glass_particles::glass_particles_stop as *const c_void,
                    glass_particles::glass_particles_burst as *const c_void,
                );
            }
        }

        if let Ok(init_physics_fn) = loader.get_function_with_unmanaged_callers_only::<InitPhysicsBridgeFn>(
            bridge_type,
            pdcstr!("InitPhysicsBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Physics FFI...");
            let callbacks = PhysicsBridgeCallbacks {
                create_body: glass_physics::glass_physics_create_body as *const c_void,
                attach_box: glass_physics::glass_physics_attach_box_collider as *const c_void,
                attach_sphere: glass_physics::glass_physics_attach_sphere_collider as *const c_void,
                apply_impulse: glass_physics::glass_physics_apply_impulse as *const c_void,
                apply_force: glass_physics::glass_physics_apply_force as *const c_void,
                get_transform: glass_physics::glass_physics_get_transform as *const c_void,
                set_transform: glass_physics::glass_physics_set_transform as *const c_void,
                remove_body: glass_physics::glass_physics_remove_body as *const c_void,
                get_velocity: glass_physics::glass_physics_get_linear_velocity as *const c_void,
                set_velocity: glass_physics::glass_physics_set_linear_velocity as *const c_void,
                cast_ray: glass_physics::glass_physics_cast_ray as *const c_void,
                attach_capsule: glass_physics::glass_physics_attach_capsule_collider as *const c_void,
                attach_cylinder: glass_physics::glass_physics_attach_cylinder_collider as *const c_void,
                cast_sphere: glass_physics::glass_physics_cast_sphere as *const c_void,
                overlap_sphere: glass_physics::glass_physics_overlap_sphere as *const c_void,
                get_body_handle: glass_physics::glass_physics_body_handle as *const c_void,
                character_create: glass_physics::glass_character_create as *const c_void,
                character_move: glass_physics::glass_character_move as *const c_void,
                character_teleport: glass_physics::glass_character_teleport as *const c_void,
                character_destroy: glass_physics::glass_character_destroy as *const c_void,
                character_info: glass_physics::glass_character_info as *const c_void,
        character_last_move: glass_physics::glass_character_last_move as *const c_void,
        set_interpolation: glass_physics::glass_physics_set_interpolation as *const c_void,
                set_locked_axes: glass_physics::glass_physics_set_locked_axes as *const c_void,
                get_locked_axes: glass_physics::glass_physics_get_locked_axes as *const c_void,
                set_mass: glass_physics::glass_physics_set_mass as *const c_void,
                get_mass: glass_physics::glass_physics_get_mass as *const c_void,
                set_linear_damping: glass_physics::glass_physics_set_linear_damping as *const c_void,
                get_linear_damping: glass_physics::glass_physics_get_linear_damping as *const c_void,
                set_gravity_scale: glass_physics::glass_physics_set_gravity_scale as *const c_void,
                character_set_detect_collisions: glass_physics::glass_character_set_detect_collisions as *const c_void,
                character_get_detect_collisions: glass_physics::glass_character_get_detect_collisions as *const c_void,
                character_set_overlap_recovery: glass_physics::glass_character_set_overlap_recovery as *const c_void,
                character_get_overlap_recovery: glass_physics::glass_character_get_overlap_recovery as *const c_void,
                character_set_step_offset: glass_physics::glass_character_set_step_offset as *const c_void,
                character_get_step_offset: glass_physics::glass_character_get_step_offset as *const c_void,
                character_set_slope_limit: glass_physics::glass_character_set_slope_limit as *const c_void,
                character_get_slope_limit: glass_physics::glass_character_get_slope_limit as *const c_void,
                character_set_enabled: glass_physics::glass_character_set_enabled as *const c_void,
                character_get_enabled: glass_physics::glass_character_get_enabled as *const c_void,
                character_set_include_layers: glass_physics::glass_character_set_include_layers as *const c_void,
                character_get_include_layers: glass_physics::glass_character_get_include_layers as *const c_void,
                character_bounds: glass_physics::glass_character_bounds as *const c_void,
                character_set_min_move_distance: glass_physics::glass_character_set_min_move_distance as *const c_void,
                character_get_min_move_distance: glass_physics::glass_character_get_min_move_distance as *const c_void,
                character_set_center: glass_physics::glass_character_set_center as *const c_void,
                character_get_center: glass_physics::glass_character_get_center as *const c_void,
                character_set_material: glass_physics::glass_character_set_material as *const c_void,
                character_get_material: glass_physics::glass_character_get_material as *const c_void,
                character_raycast: glass_physics::glass_character_raycast as *const c_void,
                character_closest_point: glass_physics::glass_character_closest_point as *const c_void,
                character_closest_point_on_bounds: glass_physics::glass_character_closest_point_on_bounds as *const c_void,
                get_gravity_scale: glass_physics::glass_physics_get_gravity_scale as *const c_void,
                set_ccd_enabled: glass_physics::glass_physics_set_ccd_enabled as *const c_void,
                get_ccd_enabled: glass_physics::glass_physics_get_ccd_enabled as *const c_void,
                set_body_type: glass_physics::glass_physics_set_body_type as *const c_void,
                move_position: glass_physics::glass_physics_move_position as *const c_void,
                get_angular_velocity: glass_physics::glass_physics_get_angular_velocity as *const c_void,
                set_angular_velocity: glass_physics::glass_physics_set_angular_velocity as *const c_void,
                add_torque: glass_physics::glass_physics_add_torque as *const c_void,
                apply_torque_impulse: glass_physics::glass_physics_apply_torque_impulse as *const c_void,
                add_force_at_point: glass_physics::glass_physics_add_force_at_point as *const c_void,
                apply_impulse_at_point: glass_physics::glass_physics_apply_impulse_at_point as *const c_void,
                explosion_impulse: glass_physics::glass_physics_explosion_impulse as *const c_void,
                explosion_force: glass_physics::glass_physics_explosion_force as *const c_void,
                set_velocity_caps: glass_physics::glass_physics_set_velocity_caps as *const c_void,
                sleep: glass_physics::glass_physics_sleep as *const c_void,
                wake: glass_physics::glass_physics_wake as *const c_void,
                is_sleeping: glass_physics::glass_physics_is_sleeping as *const c_void,
                set_sleep_threshold: glass_physics::glass_physics_set_sleep_threshold as *const c_void,
                set_detect_collisions: glass_physics::glass_physics_set_detect_collisions as *const c_void,
                get_center_of_mass: glass_physics::glass_physics_get_center_of_mass as *const c_void,
                get_world_center_of_mass: glass_physics::glass_physics_get_world_center_of_mass as *const c_void,
                set_center_of_mass: glass_physics::glass_physics_set_center_of_mass as *const c_void,
                reset_center_of_mass: glass_physics::glass_physics_reset_center_of_mass as *const c_void,
                get_inertia_tensor: glass_physics::glass_physics_get_inertia_tensor as *const c_void,
                set_inertia_tensor: glass_physics::glass_physics_set_inertia_tensor as *const c_void,
                reset_inertia_tensor: glass_physics::glass_physics_reset_inertia_tensor as *const c_void,
                get_point_velocity: glass_physics::glass_physics_get_point_velocity as *const c_void,
                get_relative_point_velocity: glass_physics::glass_physics_get_relative_point_velocity as *const c_void,
                move_kinematic: glass_physics::glass_physics_move_kinematic as *const c_void,
                move_kinematic_rotation: glass_physics::glass_physics_move_kinematic_rotation as *const c_void,
                sweep_body: glass_physics::glass_physics_sweep_body as *const c_void,
                sweep_body_all: glass_physics::glass_physics_sweep_body_all as *const c_void,
    // Añadidos AL FINAL (RB/CC 100% RB-2a): fuerza relativa y fuerzas acumuladas.
    add_relative_force: glass_physics::glass_physics_add_relative_force as *const c_void,
    apply_relative_impulse: glass_physics::glass_physics_apply_relative_impulse as *const c_void,
    get_accumulated_force: glass_physics::glass_physics_get_accumulated_force as *const c_void,
    get_accumulated_torque: glass_physics::glass_physics_get_accumulated_torque as *const c_void,
    set_max_depenetration_velocity: glass_physics::glass_physics_set_max_depenetration_velocity as *const c_void,
    get_max_depenetration_velocity: glass_physics::glass_physics_get_max_depenetration_velocity as *const c_void,
        set_include_layers: glass_physics::glass_physics_set_include_layers as *const c_void,
        get_include_layers: glass_physics::glass_physics_get_include_layers as *const c_void,
        set_exclude_layers: glass_physics::glass_physics_set_exclude_layers as *const c_void,
        get_exclude_layers: glass_physics::glass_physics_get_exclude_layers as *const c_void,
        set_solver_velocity_iterations: glass_physics::glass_physics_set_solver_velocity_iterations as *const c_void,
        get_solver_velocity_iterations: glass_physics::glass_physics_get_solver_velocity_iterations as *const c_void,
                // Añadidos AL FINAL (RB/CC 100% RB-1): damping angular e iteraciones del solver por cuerpo.
                set_angular_damping: glass_physics::glass_physics_set_angular_damping as *const c_void,
                get_angular_damping: glass_physics::glass_physics_get_angular_damping as *const c_void,
                set_solver_iterations: glass_physics::glass_physics_set_solver_iterations as *const c_void,
                get_solver_iterations: glass_physics::glass_physics_get_solver_iterations as *const c_void,
    set_automatic_center_of_mass: glass_physics::glass_physics_set_automatic_center_of_mass as *const c_void,
    get_automatic_center_of_mass: glass_physics::glass_physics_get_automatic_center_of_mass as *const c_void,
    set_automatic_inertia_tensor: glass_physics::glass_physics_set_automatic_inertia_tensor as *const c_void,
    get_automatic_inertia_tensor: glass_physics::glass_physics_get_automatic_inertia_tensor as *const c_void,
    closest_point_on_bounds: glass_physics::glass_physics_closest_point_on_bounds as *const c_void,
    character_set_exclude_layers: glass_physics::glass_character_set_exclude_layers as *const c_void,
    character_get_exclude_layers: glass_physics::glass_character_get_exclude_layers as *const c_void,
    material_create: glass_physics::glass_physics_material_create as *const c_void,
    material_get: glass_physics::glass_physics_material_get as *const c_void,
    material_set: glass_physics::glass_physics_material_set as *const c_void,
    collider_get_shared_material: glass_physics::glass_collider_get_shared_material as *const c_void,
    collider_set_shared_material: glass_physics::glass_collider_set_shared_material as *const c_void,
    collider_get_material: glass_physics::glass_collider_get_material as *const c_void,
    cast_ray_masked: glass_physics::glass_physics_cast_ray_masked as *const c_void,
    overlap_box: glass_physics::glass_physics_overlap_box as *const c_void,
    character_get_shape: glass_physics::glass_character_get_shape as *const c_void,
    character_set_shape: glass_physics::glass_character_set_shape as *const c_void,
    get_gravity: glass_physics::glass_physics_get_gravity as *const c_void,
    set_gravity: glass_physics::glass_physics_set_gravity as *const c_void,
    get_ignore_layer_collision: glass_physics::glass_physics_get_ignore_layer_collision as *const c_void,
    set_ignore_layer_collision: glass_physics::glass_physics_set_ignore_layer_collision as *const c_void,
    set_colliders_enabled: glass_physics::glass_physics_set_colliders_enabled as *const c_void,
    get_colliders_enabled: glass_physics::glass_physics_get_colliders_enabled as *const c_void,
    cast_ray_all: glass_physics::glass_physics_cast_ray_all as *const c_void,
    cast_shape: glass_physics::glass_physics_cast_shape as *const c_void,
    cast_shape_all: glass_physics::glass_physics_cast_shape_all as *const c_void,
    overlap_sphere_masked: glass_physics::glass_physics_overlap_sphere_masked as *const c_void,
    overlap_capsule: glass_physics::glass_physics_overlap_capsule as *const c_void,
    get_collider_shape: glass_physics::glass_physics_get_collider_shape as *const c_void,
    set_wheel_drive: glass_physics::glass_physics_set_wheel_drive as *const c_void,
    get_wheel_info: glass_physics::glass_physics_get_wheel_info as *const c_void,
    collider_set_include_layers: glass_physics::glass_collider_set_include_layers as *const c_void,
    collider_get_include_layers: glass_physics::glass_collider_get_include_layers as *const c_void,
    collider_set_exclude_layers: glass_physics::glass_collider_set_exclude_layers as *const c_void,
    collider_get_exclude_layers: glass_physics::glass_collider_get_exclude_layers as *const c_void,
    collider_set_layer_override_priority: glass_physics::glass_collider_set_layer_override_priority as *const c_void,
    collider_get_layer_override_priority: glass_physics::glass_collider_get_layer_override_priority as *const c_void,
            };
            let callbacks = validar_tabla_callbacks("Physics", callbacks);
            unsafe {
                init_physics_fn(&callbacks as *const PhysicsBridgeCallbacks);
            }
        }

        if let Ok(init_input_fn) = loader.get_function_with_unmanaged_callers_only::<InitInputBridgeFn>(
            bridge_type,
            pdcstr!("InitInputBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Input FFI...");
            unsafe {
                init_input_fn(crate::bindings::get_input as *const c_void);
            }
        }
        // Consulta de ejes (Input v2): opcional como los demás;
        // sin ella el managed no resuelve nombres y GetAxis cae a
        // los ejes heredados.
        if let Ok(init_axes_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitInputAxesBridgeFn>(
                bridge_type,
                pdcstr!("InitInputAxesBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# InputAxes FFI...");
            unsafe {
                init_axes_fn(&validar_tabla_callbacks("InputAxes", InputAxesCallbacks {
                    input_axis_count: crate::bindings::input_axis_count as *const c_void,
                    input_axis_name: crate::bindings::input_axis_name as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "InputAxes no estará disponible: el ensamblado managed \
                 no exporta InitInputAxesBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        if let Ok(init_params_fn) = loader.get_function_with_unmanaged_callers_only::<InitScriptParamsBridgeFn>(
            bridge_type,
            pdcstr!("InitScriptParamsBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# ScriptParams FFI...");
            unsafe {
                init_params_fn(crate::bindings::get_script_params_ffi as *const c_void);
            }
        }

        // Puente de escenas: permite que `SceneManager.LoadScene` de C# pida una
        // carga real. Es opcional a propósito: si el ensamblado managed es viejo
        // y no exporta `InitSceneBridge`, el motor arranca igual y C# recibe
        // -4 (puente no disponible) en lugar de tumbar el proceso.
        if let Ok(init_scene_fn) = loader.get_function_with_unmanaged_callers_only::<InitSceneBridgeFn>(
            bridge_type,
            pdcstr!("InitSceneBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Scene FFI...");
            unsafe {
                init_scene_fn(
                    crate::bindings::scene_load as *const c_void,
                    crate::bindings::scene_active_name as *const c_void,
                    crate::bindings::scene_count as *const c_void,
                    crate::bindings::scene_name_at as *const c_void,
                );
            }
        } else {
            log::warn!(
                "SceneManager.LoadScene no estara disponible: el ensamblado managed \
                 no exporta InitSceneBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de aplicación (PS-1): opcional como los demás. Sin el
        // export, `UnityEngine.Application` de C# cae a sus respaldos
        // declarados en lugar de tumbar el proceso.
        if let Ok(init_app_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitApplicationBridgeFn>(
                bridge_type,
                pdcstr!("InitApplicationBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Application FFI...");
            unsafe {
                init_app_fn(&validar_tabla_callbacks("Application", ApplicationBridgeCallbacks {
                    is_playing: crate::bindings::application_is_playing as *const c_void,
                    is_editor: crate::bindings::application_is_editor as *const c_void,
                    get_info: crate::bindings::application_get_info as *const c_void,
                    scene_count: crate::bindings::application_scene_count as *const c_void,
                    scene_path_at: crate::bindings::application_scene_path_at as *const c_void,
                    get_target_frame_rate: crate::bindings::application_get_target_frame_rate
                        as *const c_void,
                    set_target_frame_rate: crate::bindings::application_set_target_frame_rate
                        as *const c_void,
                    request_quit: crate::bindings::application_request_quit as *const c_void,
                    is_focused: crate::bindings::application_is_focused as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "UnityEngine.Application no estara disponible: el ensamblado managed \
                 no exporta InitApplicationBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de LightProbes (PS-5): opcional como los demás. Sin el
        // export, `UnityEngine.LightProbes` de C# cae a sus respaldos
        // declarados en lugar de tumbar el proceso.
        if let Ok(init_lightprobes_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitLightProbesBridgeFn>(
                bridge_type,
                pdcstr!("InitLightProbesBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# LightProbes FFI...");
            unsafe {
                init_lightprobes_fn(&validar_tabla_callbacks("LightProbes", LightProbesBridgeCallbacks {
                    count: crate::bindings::light_probes_count as *const c_void,
                    tetrahedralize: crate::bindings::light_probes_tetrahedralize as *const c_void,
                    tetrahedra_count: crate::bindings::light_probes_tetrahedra_count
                        as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "UnityEngine.LightProbes no estara disponible: el ensamblado managed \
                 no exporta InitLightProbesBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de captura de pantalla (PS-6): opcional como los demás.
        // Sin el export, `UnityEngine.ScreenCapture` de C# responde «sin
        // frame» en lugar de tumbar el proceso.
        if let Ok(init_capture_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitCaptureBridgeFn>(
                bridge_type,
                pdcstr!("InitCaptureBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Capture FFI...");
            unsafe {
                init_capture_fn(&validar_tabla_callbacks("Capture", CaptureBridgeCallbacks {
                    size: crate::bindings::capture_screen_size as *const c_void,
                    pixels: crate::bindings::capture_screen_pixels as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "UnityEngine.ScreenCapture no estara disponible: el ensamblado managed \
                 no exporta InitCaptureBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de animación: opcional como los demás. Un ensamblado
        // anterior al bloque de skinning no exporta `InitAnimationBridge`;
        // el motor arranca igual y `Animator.Play` de C# responderá -4
        // (puente no conectado) hasta recompilar el managed.
        if let Ok(init_anim_fn) = loader.get_function_with_unmanaged_callers_only::<InitAnimationBridgeFn>(
            bridge_type,
            pdcstr!("InitAnimationBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Animation FFI...");
            unsafe {
                init_anim_fn(crate::bindings::animator_play as *const c_void);
            }
        } else {
            log::warn!(
                "Animator.Play no estara disponible: el ensamblado managed \
                 no exporta InitAnimationBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de la máquina de estados de animación: opcional como
        // los demás. Un ensamblado anterior a este bloque no exporta
        // `InitAnimatorFsmBridge`; el motor arranca igual y los métodos
        // FSM del Animator responderán -4 (puente no conectado) hasta
        // recompilar el managed. `Animator.Play` no se ve afectado:
        // viaja por el puente de animación de siempre.
        if let Ok(init_fsm_fn) = loader.get_function_with_unmanaged_callers_only::<InitAnimatorFsmBridgeFn>(
            bridge_type,
            pdcstr!("InitAnimatorFsmBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Animator FSM FFI...");
            unsafe {
                init_fsm_fn(
                    crate::bindings::animator_set_param as *const c_void,
                    crate::bindings::animator_current_state as *const c_void,
                    crate::bindings::animator_crossfade as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Animator FSM no estara disponible: el ensamblado managed \
                 no exporta InitAnimatorFsmBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }


        // Puente de lectura de parámetros del Animator: opcional como los
        // demás. Un ensamblado anterior a este bloque no exporta
        // `InitAnimatorReadBridge`; el motor arranca igual y los lectores
        // de parámetros devolverán sus valores por defecto (puente no
        // conectado) hasta recompilar el managed. El puente FSM no se ve
        // afectado.
        if let Ok(init_read_fn) = loader.get_function_with_unmanaged_callers_only::<InitAnimatorReadBridgeFn>(
            bridge_type,
            pdcstr!("InitAnimatorReadBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Animator Read FFI...");
            unsafe {
                init_read_fn(
                    crate::bindings::animator_get_param as *const c_void,
                    crate::bindings::animator_reset_trigger as *const c_void,
                    crate::bindings::animator_parameter_count as *const c_void,
                    crate::bindings::animator_parameter_at as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Los lectores de parámetros del Animator no estaran disponibles: el ensamblado managed \
                 no exporta InitAnimatorReadBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de lectura de estado del Animator: opcional como los demás.
        // Un ensamblado anterior a este bloque no exporta
        // `InitAnimatorStateBridge`; el motor arranca igual y los lectores
        // de estado devolverán sus valores por defecto hasta recompilar el
        // managed.
        if let Ok(init_state_fn) = loader.get_function_with_unmanaged_callers_only::<InitAnimatorStateBridgeFn>(
            bridge_type,
            pdcstr!("InitAnimatorStateBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# Animator State FFI...");
            unsafe {
                init_state_fn(
                    crate::bindings::animator_state_names as *const c_void,
                    crate::bindings::animator_state_times as *const c_void,
                    crate::bindings::animator_has_controller as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Los lectores de estado del Animator no estaran disponibles: el ensamblado managed \
                 no exporta InitAnimatorStateBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de parámetros vector del Animator: opcional como
        // los demás; sin export, SetVector/GetVector devuelven -4.
        if let Ok(init_vector_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitAnimatorVectorBridgeFn>(
                bridge_type,
                pdcstr!("InitAnimatorVectorBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Animator Vector FFI...");
            unsafe {
                init_vector_fn(
                    crate::bindings::animator_set_vector as *const c_void,
                    crate::bindings::animator_get_vector as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Animator.SetVector/GetVector no estaran disponibles: el ensamblado managed \
                 no exporta InitAnimatorVectorBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente StateMachineBehaviour: opcional como los demás; sin
        // export, GetBehaviour(s) devuelve null en la fachada.
        if let Ok(init_behaviour_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitAnimatorBehaviourBridgeFn>(
                bridge_type,
                pdcstr!("InitAnimatorBehaviourBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Animator Behaviour FFI...");
            unsafe {
                init_behaviour_fn(
                    crate::bindings::animator_state_machine_json as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Animator.GetBehaviour(s) no estara disponible: el ensamblado managed \
                 no exporta InitAnimatorBehaviourBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de luces: opcional como los demás. Un ensamblado
        // anterior a este bloque no exporta `InitLightBridge`; el motor
        // arranca igual y los setters de `Light` devolverán -4 (puente
        // no conectado) hasta recompilar el managed.
        if let Ok(init_light_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitLightBridgeFn>(
                bridge_type,
                pdcstr!("InitLightBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Light FFI...");
            unsafe {
                init_light_fn(
                    crate::bindings::light_set_color as *const c_void,
                    crate::bindings::light_set_intensity as *const c_void,
                    crate::bindings::light_get_intensity as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Luces no estará disponible: el ensamblado managed \
                 no exporta InitLightBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de materiales (M5): opcional, un managed anterior no lo exporta.
        if let Ok(init_material_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitMaterialBridgeFn>(
                bridge_type,
                pdcstr!("InitMaterialBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Material FFI...");
            unsafe {
                init_material_fn(&validar_tabla_callbacks("Material", MaterialBridgeCallbacks {
                    material_get_shared: crate::bindings::material_get_shared as *const c_void,
                    material_get_instance: crate::bindings::material_get_instance as *const c_void,
                    material_get_shared_name: crate::bindings::material_get_shared_name as *const c_void,
                    material_get_json: crate::bindings::material_get_json as *const c_void,
                    material_set_shared: crate::bindings::material_set_shared as *const c_void,
                    material_set_json: crate::bindings::material_set_json as *const c_void,
                    material_release_instance: crate::bindings::material_release_instance as *const c_void,
                    material_range_count: crate::bindings::material_range_count as *const c_void,
                    material_last_error: crate::bindings::material_last_error as *const c_void,
                    material_get_by_name: crate::bindings::material_get_by_name as *const c_void,
                    material_set_property_color: crate::bindings::material_set_property_color as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "Materiales no estarán disponibles: el ensamblado managed \
                 no exporta InitMaterialBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de mallas dinámicas (Mesh.colors32): opcional.
        if let Ok(init_mesh_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitMeshBridgeFn>(
                bridge_type,
                pdcstr!("InitMeshBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Mesh FFI...");
            unsafe {
                init_mesh_fn(&validar_tabla_callbacks("Mesh", MeshBridgeCallbacks {
                    mesh_set_vertex_colors: crate::bindings::mesh_set_vertex_colors as *const c_void,
                    mesh_vertex_count: crate::bindings::mesh_vertex_count as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "Mallas dinámicas no estarán disponibles: el ensamblado managed \
                 no exporta InitMeshBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        if let Ok(init_light_props_fn) = loader.get_function_with_unmanaged_callers_only::<InitLightPropsBridgeFn>(
            bridge_type,
            pdcstr!("InitLightPropsBridge"),
        ) {
            log::info!("Vinculando callbacks Rust <-> C# LightProps FFI...");

            unsafe {
                init_light_props_fn(
                    crate::bindings::light_set_type as *const c_void,
                    crate::bindings::light_set_range as *const c_void,
                    crate::bindings::light_set_spot_angles as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Propiedades de luz no estarán disponibles: el ensamblado managed \
                 no exporta InitLightPropsBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }
        // Puente del interruptor de sombra de luz: opcional como los
        // demás; los setters devolverán -4 hasta recompilar el managed.
        if let Ok(init_light_shadow_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitLightShadowBridgeFn>(
                bridge_type,
                pdcstr!("InitLightShadowBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# LightShadow FFI...");

            unsafe {
                init_light_shadow_fn(
                    crate::bindings::light_set_cast_shadow as *const c_void,
                    crate::bindings::light_get_cast_shadow as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Interruptor de sombra de luz no estará disponible: el ensamblado managed \
                 no exporta InitLightShadowBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }
        // Puente de UI dinámica: opcional como los demás; los
        // setters devolverán -4 hasta recompilar el managed.
        if let Ok(init_ui_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitUiBridgeFn>(
                bridge_type,
                pdcstr!("InitUiBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# UI dinámica FFI...");
            unsafe {
                init_ui_fn(&validar_tabla_callbacks("Ui", UiBridgeCallbacks {
                    ui_set_text: crate::bindings::ui_set_text as *const c_void,
                    ui_set_font_size: crate::bindings::ui_set_font_size as *const c_void,
                    ui_set_text_color: crate::bindings::ui_set_text_color as *const c_void,
                    ui_set_image_sprite: crate::bindings::ui_set_image_sprite as *const c_void,
                    ui_set_image_color: crate::bindings::ui_set_image_color as *const c_void,
                    ui_set_button_color: crate::bindings::ui_set_button_color as *const c_void,
                    ui_set_anchored_pos: crate::bindings::ui_set_anchored_pos as *const c_void,
                    ui_set_size_delta: crate::bindings::ui_set_size_delta as *const c_void,
                    ui_get_dragged_id: crate::bindings::ui_get_dragged_id as *const c_void,
                    ui_get_drop_target_id: crate::bindings::ui_get_drop_target_id
                        as *const c_void,
                    ui_set_background_color: crate::bindings::ui_set_background_color as *const c_void,
                    ui_set_border_radius: crate::bindings::ui_set_border_radius as *const c_void,
                    ui_set_opacity: crate::bindings::ui_set_opacity as *const c_void,
                    ui_set_overflow: crate::bindings::ui_set_overflow as *const c_void,
                    ui_set_letter_spacing: crate::bindings::ui_set_letter_spacing as *const c_void,
                    ui_set_border: crate::bindings::ui_set_border as *const c_void,
                    ui_set_anchor_min: crate::bindings::ui_set_anchor_min as *const c_void,
                    ui_set_anchor_max: crate::bindings::ui_set_anchor_max as *const c_void,
                    ui_set_pivot: crate::bindings::ui_set_pivot as *const c_void,
                    ui_set_raw_image_texture: crate::bindings::ui_set_raw_image_texture
                        as *const c_void,
                    ui_set_raw_image_color: crate::bindings::ui_set_raw_image_color
                        as *const c_void,
                    ui_set_raw_image_uv_rect: crate::bindings::ui_set_raw_image_uv_rect
                        as *const c_void,
                    ui_set_aspect_ratio_fitter_mode: crate::bindings::ui_set_aspect_ratio_fitter_mode
                        as *const c_void,
                    ui_set_aspect_ratio_fitter_ratio: crate::bindings::ui_set_aspect_ratio_fitter_ratio
                        as *const c_void,
                    ui_set_text_bold: crate::bindings::ui_set_text_bold as *const c_void,
                    ui_set_text_italic: crate::bindings::ui_set_text_italic as *const c_void,
                    ui_set_text_auto_size: crate::bindings::ui_set_text_auto_size as *const c_void,
                    ui_set_text_min_size: crate::bindings::ui_set_text_min_size as *const c_void,
                    ui_set_text_max_size: crate::bindings::ui_set_text_max_size as *const c_void,
                    ui_set_image_type: crate::bindings::ui_set_image_type as *const c_void,
                    ui_set_image_border: crate::bindings::ui_set_image_border as *const c_void,
                    ui_set_image_fill_amount: crate::bindings::ui_set_image_fill_amount
                        as *const c_void,
                    ui_set_image_fill_method: crate::bindings::ui_set_image_fill_method
                        as *const c_void,
                    ui_set_image_fill_origin: crate::bindings::ui_set_image_fill_origin
                        as *const c_void,
                    ui_set_button_color_normal: crate::bindings::ui_set_button_color_normal
                        as *const c_void,
                    ui_set_button_color_highlighted:
                        crate::bindings::ui_set_button_color_highlighted as *const c_void,
                    ui_set_button_color_pressed: crate::bindings::ui_set_button_color_pressed
                        as *const c_void,
                    ui_set_button_color_selected: crate::bindings::ui_set_button_color_selected
                        as *const c_void,
                    ui_set_button_color_disabled: crate::bindings::ui_set_button_color_disabled
                        as *const c_void,
                    ui_set_button_color_multiplier:
                        crate::bindings::ui_set_button_color_multiplier as *const c_void,
                    ui_set_button_fade_duration: crate::bindings::ui_set_button_fade_duration
                        as *const c_void,
                    ui_set_button_transition: crate::bindings::ui_set_button_transition
                        as *const c_void,
                    ui_set_input_text: crate::bindings::ui_set_input_text as *const c_void,
                    ui_set_input_placeholder: crate::bindings::ui_set_input_placeholder
                        as *const c_void,
                    ui_set_input_font_size: crate::bindings::ui_set_input_font_size
                        as *const c_void,
                    ui_set_input_color: crate::bindings::ui_set_input_color as *const c_void,
                    ui_set_input_content_type: crate::bindings::ui_set_input_content_type
                        as *const c_void,
                    ui_set_input_character_limit:
                        crate::bindings::ui_set_input_character_limit as *const c_void,
                    ui_set_toggle_is_on: crate::bindings::ui_set_toggle_is_on
                        as *const c_void,
                    ui_set_toggle_graphic: crate::bindings::ui_set_toggle_graphic
                        as *const c_void,
                    ui_set_toggle_group: crate::bindings::ui_set_toggle_group
                        as *const c_void,
                    ui_set_toggle_group_allow_switch_off:
                        crate::bindings::ui_set_toggle_group_allow_switch_off
                            as *const c_void,
                    ui_set_slider_min_value: crate::bindings::ui_set_slider_min_value
                        as *const c_void,
                    ui_set_slider_max_value: crate::bindings::ui_set_slider_max_value
                        as *const c_void,
                    ui_set_slider_value: crate::bindings::ui_set_slider_value
                        as *const c_void,
                    ui_set_slider_whole_numbers:
                        crate::bindings::ui_set_slider_whole_numbers as *const c_void,
                    ui_set_slider_direction: crate::bindings::ui_set_slider_direction
                        as *const c_void,
                    ui_set_slider_fill_color: crate::bindings::ui_set_slider_fill_color
                        as *const c_void,
                    ui_set_slider_handle_color:
                        crate::bindings::ui_set_slider_handle_color as *const c_void,
                    ui_set_scrollbar_value: crate::bindings::ui_set_scrollbar_value
                        as *const c_void,
                    ui_set_scrollbar_size: crate::bindings::ui_set_scrollbar_size
                        as *const c_void,
                    ui_set_scrollbar_number_of_steps:
                        crate::bindings::ui_set_scrollbar_number_of_steps
                            as *const c_void,
                    ui_set_scrollbar_direction:
                        crate::bindings::ui_set_scrollbar_direction as *const c_void,
                    ui_set_scrollbar_handle_color:
                        crate::bindings::ui_set_scrollbar_handle_color as *const c_void,
                    ui_set_dropdown_options:
                        crate::bindings::ui_set_dropdown_options as *const c_void,
                    ui_set_dropdown_value: crate::bindings::ui_set_dropdown_value
                        as *const c_void,
                    ui_set_shadow_effect_color:
                        crate::bindings::ui_set_shadow_effect_color as *const c_void,
                    ui_set_shadow_effect_distance:
                        crate::bindings::ui_set_shadow_effect_distance as *const c_void,
                    ui_set_outline_effect_color:
                        crate::bindings::ui_set_outline_effect_color as *const c_void,
                    ui_set_outline_effect_distance:
                        crate::bindings::ui_set_outline_effect_distance as *const c_void,
                    ui_set_outline_use_graphic_alpha:
                        crate::bindings::ui_set_outline_use_graphic_alpha as *const c_void,
                    ui_set_mask_show_mask_graphic:
                        crate::bindings::ui_set_mask_show_mask_graphic as *const c_void,
                    ui_set_scroll_rect_horizontal:
                        crate::bindings::ui_set_scroll_rect_horizontal as *const c_void,
                    ui_set_scroll_rect_vertical:
                        crate::bindings::ui_set_scroll_rect_vertical as *const c_void,
                    ui_set_scroll_rect_movement_type:
                        crate::bindings::ui_set_scroll_rect_movement_type as *const c_void,
                    ui_set_scroll_rect_elasticity:
                        crate::bindings::ui_set_scroll_rect_elasticity as *const c_void,
                    ui_set_scroll_rect_inertia:
                        crate::bindings::ui_set_scroll_rect_inertia as *const c_void,
                    ui_set_scroll_rect_deceleration_rate:
                        crate::bindings::ui_set_scroll_rect_deceleration_rate as *const c_void,
                    ui_set_scroll_rect_scroll_sensitivity:
                        crate::bindings::ui_set_scroll_rect_scroll_sensitivity as *const c_void,
                    ui_set_scroll_rect_content:
                        crate::bindings::ui_set_scroll_rect_content as *const c_void,
                    ui_set_scroll_rect_horizontal_scrollbar:
                        crate::bindings::ui_set_scroll_rect_horizontal_scrollbar as *const c_void,
                    ui_set_scroll_rect_vertical_scrollbar:
                        crate::bindings::ui_set_scroll_rect_vertical_scrollbar as *const c_void,
                    ui_set_scroll_rect_normalized_position:
                        crate::bindings::ui_set_scroll_rect_normalized_position as *const c_void,
                    ui_get_button_info: crate::bindings::ui_get_button_info as *const c_void,
                    ui_set_custom_mesh: crate::bindings::ui_set_custom_mesh as *const c_void,
                    ui_clear_custom_mesh: crate::bindings::ui_clear_custom_mesh as *const c_void,
                }));
            }
        } else {
            log::warn!(
                "UI dinámica no estará disponible: el ensamblado managed \
                 no exporta InitUiBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }
        // Puente del punto de interacción: opcional como los demás. Un
        // ensamblado anterior a este bloque no exporta
        // `InitInteractionBridge`; el motor arranca igual y
        // `Shader.SetInteractionPoint` de C# será un no-op silencioso
        // hasta recompilar el managed.
        if let Ok(init_interaction_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitInteractionBridgeFn>(
                bridge_type,
                pdcstr!("InitInteractionBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Interaction FFI...");
            unsafe {
                init_interaction_fn(
                    crate::bindings::graph_set_interaction_point as *const c_void,
                    crate::bindings::graph_clear_interaction_point as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Shader.SetInteractionPoint no estara disponible: el ensamblado managed \
                 no exporta InitInteractionBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de la huella de caja: opcional e independiente del
        // anterior. Un ensamblado anterior a este bloque no exporta
        // `InitInteractionBoxBridge`; el motor arranca igual y
        // `Shader.SetInteractionBox` de C# será un no-op silencioso
        // hasta recompilar el managed (la publicación esférica, que
        // viaja por el puente anterior, no se ve afectada).
        if let Ok(init_interaction_box_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitInteractionBoxBridgeFn>(
                bridge_type,
                pdcstr!("InitInteractionBoxBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# InteractionBox FFI...");
            unsafe {
                init_interaction_box_fn(
                    crate::bindings::graph_set_interaction_box as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Shader.SetInteractionBox no estara disponible: el ensamblado managed \
                 no exporta InitInteractionBoxBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de los globales con nombre (R6-A): opcional e
        // independiente del anterior. Un ensamblado anterior a este bloque
        // no exporta `InitGlobalValuesBridge`; el motor arranca igual y
        // `Shader.SetGlobal*` de C# responderá error controlado hasta
        // recompilar el managed (la publicación del punto de interacción,
        // que viaja por los puentes anteriores, no se ve afectada).
        if let Ok(init_global_values_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitGlobalValuesBridgeFn>(
                bridge_type,
                pdcstr!("InitGlobalValuesBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# GlobalValues FFI...");
            unsafe {
                init_global_values_fn(
                    crate::bindings::graph_set_global_float as *const c_void,
                    crate::bindings::graph_set_global_vector as *const c_void,
                    crate::bindings::graph_set_global_color as *const c_void,
                    crate::bindings::graph_clear_global as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Shader.SetGlobal* no estara disponible: el ensamblado managed \
                 no exporta InitGlobalValuesBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de texturas globales (R6-A2): opcional e independiente. Un
        // ensamblado anterior no exporta `InitGlobalTexturesBridge`; el motor
        // arranca igual, los grafos leen la textura por defecto y
        // `Shader.SetGlobalTexture` responde -4 hasta recompilar el managed.
        if let Ok(init_global_textures_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitGlobalTexturesBridgeFn>(
                bridge_type,
                pdcstr!("InitGlobalTexturesBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# GlobalTextures FFI...");
            unsafe {
                init_global_textures_fn(crate::bindings::graph_set_global_texture as *const c_void);
            }
        } else {
            log::warn!(
                "Shader.SetGlobalTexture no estara disponible: el ensamblado managed \
                 no exporta InitGlobalTexturesBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de instanciación real: opcional e independiente, como
        // los demás. Un ensamblado anterior a este bloque no exporta
        // `InitSpawnBridge`; el motor arranca igual y
        // `GameObject.Spawn`/`Object.Destroy`/`EntityPool` de C#
        // responderán error controlado hasta recompilar el managed.
        if let Ok(init_spawn_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitSpawnBridgeFn>(
                bridge_type,
                pdcstr!("InitSpawnBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Spawn FFI...");
            unsafe {
                init_spawn_fn(
                    crate::bindings::entity_spawn as *const c_void,
                    crate::bindings::entity_destroy as *const c_void,
                    crate::bindings::entity_set_active as *const c_void,
                    crate::bindings::entity_count as *const c_void,
                    crate::bindings::entity_physics_counts as *const c_void,
                );
            }
        } else {
            log::warn!(
                "GameObject.Spawn/Destroy no estaran disponibles: el ensamblado managed \
                 no exporta InitSpawnBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de prefabs: opcional e independiente, como los demás.
        // Un ensamblado anterior a este bloque no exporta
        // `InitPrefabBridge`; el motor arranca igual y
        // `GameObject.InstantiatePrefab` responderá error controlado
        // hasta recompilar el managed.
        if let Ok(init_prefab_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitPrefabBridgeFn>(
                bridge_type,
                pdcstr!("InitPrefabBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Prefab FFI...");
            unsafe {
                init_prefab_fn(
                    crate::bindings::entity_instantiate_prefab as *const c_void,
                );
            }
        } else {
            log::warn!(
                "GameObject.InstantiatePrefab no estara disponible: el ensamblado managed \
                 no exporta InitPrefabBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de clonación de entidades (PS-3): opcional e
        // independiente, como los demás. Un ensamblado anterior a
        // PS-3 no exporta `InitCloneBridge`; el motor arranca igual y
        // `Object.Instantiate` sobre entidades responderá error
        // controlado hasta recompilar el managed.
        if let Ok(init_clone_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitCloneBridgeFn>(
                bridge_type,
                pdcstr!("InitCloneBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Clone FFI...");
            unsafe {
                init_clone_fn(crate::bindings::entity_clone as *const c_void);
            }
        } else {
            log::warn!(
                "Object.Instantiate no estara disponible: el ensamblado managed \
                 no exporta InitCloneBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de niebla en vivo: opcional e independiente, como los
        // demás. Un ensamblado anterior no exporta `InitFogBridge`; el
        // motor arranca igual y `RuntimeBridge.SetFog` devolverá false.
        if let Ok(init_fog_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitFogBridgeFn>(
                bridge_type,
                pdcstr!("InitFogBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# Fog FFI...");
            unsafe {
                init_fog_fn(
                    crate::bindings::scene_set_fog as *const c_void,
                );
            }
        } else {
            log::warn!(
                "RuntimeBridge.SetFog no estara disponible: el ensamblado managed \
                 no exporta InitFogBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de DontDestroyOnLoad: opcional e independiente, como
        // los demás. Un ensamblado anterior no exporta
        // `InitDontDestroyOnLoadBridge`; el motor arranca igual y
        // `Object.DontDestroyOnLoad` devolverá false.
        if let Ok(init_ddl_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitDontDestroyOnLoadBridgeFn>(
                bridge_type,
                pdcstr!("InitDontDestroyOnLoadBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# DontDestroyOnLoad FFI...");
            unsafe {
                init_ddl_fn(
                    crate::bindings::entity_dont_destroy_on_load as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Object.DontDestroyOnLoad no estara disponible: el ensamblado managed \
                 no exporta InitDontDestroyOnLoadBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de consulta DontDestroyOnLoad: opcional e
        // independiente del de marcado, como los demás. Un
        // ensamblado anterior no exporta
        // `InitDontDestroyOnLoadQueryBridge`; el motor arranca
        // igual y `Object.IsDontDestroyOnLoad` devolverá false
        // (fallback declarado: sin consulta no se inventa
        // supervivencia; quien purga colas debe tratar ese false
        // como «desconocido» si necesita conservar supervivientes
        // con una DLL vieja).
        if let Ok(init_ddl_query_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitDontDestroyOnLoadQueryBridgeFn>(
                bridge_type,
                pdcstr!("InitDontDestroyOnLoadQueryBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# DontDestroyOnLoadQuery FFI...");
            unsafe {
                init_ddl_query_fn(
                    crate::bindings::entity_is_dont_destroy_on_load as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Object.IsDontDestroyOnLoad no estara disponible: el ensamblado managed \
                 no exporta InitDontDestroyOnLoadQueryBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de entidad vacía (paquete 4): opcional e
        // independiente, como los demás. Un ensamblado anterior no
        // exporta `InitCreateEmptyEntityBridge`; el motor arranca
        // igual y `new GameObject()` quedará sin entidad nativa
        // (EntityId 0, el comportamiento anterior).
        if let Ok(init_vacia_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitCreateEmptyEntityBridgeFn>(
                bridge_type,
                pdcstr!("InitCreateEmptyEntityBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# CreateEmptyEntity FFI...");
            unsafe {
                init_vacia_fn(crate::bindings::create_empty_entity as *const c_void);
            }
        } else {
            log::warn!(
                "new GameObject() no creara entidad nativa: el ensamblado managed \
                 no exporta InitCreateEmptyEntityBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de ScriptableObject: opcional e independiente, como los
        // demás. Un ensamblado anterior no exporta
        // `InitScriptableObjectBridge`; el motor arranca igual y los
        // campos ScriptableObject quedarán en null.
        if let Ok(init_so_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitScriptableObjectBridgeFn>(
                bridge_type,
                pdcstr!("InitScriptableObjectBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# ScriptableObject FFI...");
            unsafe {
                init_so_fn(crate::bindings::scriptable_object_json as *const c_void);
            }
        } else {
            log::warn!(
                "La resolucion de ScriptableObject no estara disponible: el ensamblado managed \
                 no exporta InitScriptableObjectBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de FOV de cámara: opcional e independiente, como los
        // demás. Un ensamblado anterior no exporta
        // `InitCameraFovBridge`; el motor arranca igual y
        // `RuntimeBridge.SetCameraFov` devolverá false.
        if let Ok(init_fov_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitCameraFovBridgeFn>(
                bridge_type,
                pdcstr!("InitCameraFovBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# CameraFov FFI...");
            unsafe {
                init_fov_fn(
                    crate::bindings::scene_set_camera_fov as *const c_void,
                );
            }
        } else {
            log::warn!(
                "RuntimeBridge.SetCameraFov no estara disponible: el ensamblado managed \
                 no exporta InitCameraFovBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Puente de consultas de escena (paquete LookAt/Camera.main):
        // opcional e independiente, como los demás. Sin el export, las
        // búsquedas de la fachada se quedan con los wrappers creados.
        if let Ok(init_query_fn) = loader
            .get_function_with_unmanaged_callers_only::<InitSceneQueryBridgeFn>(
                bridge_type,
                pdcstr!("InitSceneQueryBridge"),
            )
        {
            log::info!("Vinculando callbacks Rust <-> C# SceneQuery FFI...");
            let _ = validar_tabla_callbacks(
                "SceneQuery",
                crate::bindings::SCENE_QUERY_CALLBACKS,
            );
            unsafe {
                init_query_fn(
                    &crate::bindings::SCENE_QUERY_CALLBACKS as *const crate::bindings::SceneQueryCallbacks
                        as *const c_void,
                );
            }
        } else {
            log::warn!(
                "Las consultas de escena no estaran disponibles: el ensamblado managed \
                 no exporta InitSceneQueryBridge (¿GlassEngine.Core.dll desactualizado?)."
            );
        }

        // Delegado opcional, como el puente de escenas: un ensamblado managed
        // anterior a este bloque no exporta `InvokeButtonClick`, y en ese caso
        // el motor debe arrancar igual — los clics de botón se registran en el
        // log desde Rust pero no llegan a C# hasta recompilar el managed.
        let invoke_click_fn = loader
            .get_function_with_unmanaged_callers_only::<InvokeButtonClickFn>(
                bridge_type,
                pdcstr!("InvokeButtonClick"),
            )
            .ok();
        if invoke_click_fn.is_none() {
            log::warn!(
                "Los onClick de los botones del Canvas no llegaran a C#: el ensamblado \
                 managed no exporta InvokeButtonClick (¿GlassEngine.Core.dll desactualizado?)."
            );
            // Ese mismo ensamblado trae el `InputData` anterior al bloque
            // de ratón (12 bytes, sin campos de ratón): si `get_input`
            // escribiera ahí los 24 bytes actuales desbordaría el buffer
            // que C# reserva en su pila y corrompería el frame gestionado
            // (segfault real cazado en el binario puro sin argumentos).
            // Con el marcador ausente se sirve solo el prefijo heredado,
            // byte a byte idéntico al layout viejo.
            crate::bindings::set_legacy_input_layout(true);
            log::warn!(
                "Puente de input en modo heredado: el ensamblado managed es anterior \
                 al contrato de input con ratón; se serviran solo los primeros {} bytes \
                 de InputDataFfi (ejes y botones, sin ratón) hasta recompilar GlassEngine.Core.",
                crate::bindings::LEGACY_INPUT_DATA_LEN
            );
        }

        // Marcador de Input v3: un managed anterior a este bloque no exporta
        // `InputV3Marker` y su `InputData` reserva solo 296 bytes. Se reutiliza
        // el alias del puntero porque solo interesa la presencia del símbolo
        // (no se invoca).
        let input_v3_marker = loader
            .get_function_with_unmanaged_callers_only::<InvokeButtonClickFn>(
                bridge_type,
                pdcstr!("InputV3Marker"),
            )
            .ok();
        if input_v3_marker.is_some() {
            crate::bindings::set_input_v3_layout(true);
        } else {
            crate::bindings::set_input_v3_layout(false);
            if !crate::bindings::is_legacy_input_layout() {
                log::warn!(
                    "Puente de input en modo v2: el ensamblado managed no exporta \
                     InputV3Marker; se serviran solo los primeros {} bytes de \
                     InputDataFfi (sin delta de raton, rueda ni mascaras de teclas) \
                     hasta recompilar GlassEngine.Core.",
                    crate::bindings::V2_INPUT_DATA_LEN
                );
            }
        }

        // Tick por lotes e Init del lote de transforms (bloque «FFI
        // por lotes»): resolución tolerante como el resto de
        // opcionales. Un ensamblado anterior a este bloque no los
        // exporta y el motor arranca igual con el bucle por
        // instancia y el FFI de transform por entidad.
        let tick_all_fn = loader
            .get_function_with_unmanaged_callers_only::<TickAllScriptsFn>(
                bridge_type,
                pdcstr!("TickAllScripts"),
            )
            .ok();
        if tick_all_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta TickAllScripts: se mantiene \
                 el tick por instancia (¿GlassEngine.Core.dll desactualizado?)."
            );
        }
        let init_transform_batch_fn = loader
            .get_function_with_unmanaged_callers_only::<InitTransformBatchBridgeFn>(
                bridge_type,
                pdcstr!("InitTransformBatchBridge"),
            )
            .ok();
        match init_transform_batch_fn {
            Some(init_fn) => unsafe {
                init_fn(
                    crate::bindings::get_transforms_batch as *const c_void,
                    crate::bindings::set_transforms_batch as *const c_void,
                );
            },
            None => {
                log::warn!(
                    "El ensamblado managed no exporta InitTransformBatchBridge: \
                     el lote de transforms queda inactivo."
                );
            }
        }

        // Eventos de contacto (Fase 1): resolución tolerante — un
        // ensamblado anterior no exporta DispatchContactEvent y el motor
        // arranca igual, simplemente sin callbacks de contacto.
        let contact_event_fn = loader
            .get_function_with_unmanaged_callers_only::<DispatchContactEventFn>(
                bridge_type,
                pdcstr!("DispatchContactEvent"),
            )
            .ok();
        if contact_event_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DispatchContactEvent: los \
                 callbacks OnCollision*/OnTrigger* quedan inactivos."
            );
        }
        self.contact_event_fn = contact_event_fn.map(|f| *f);

        // Eventos de animación: misma resolución tolerante — si el
        // ensamblado no los exporta, el motor arranca igual y los
        // eventos simplemente no llegan a los scripts.
        let anim_event_fn = loader
            .get_function_with_unmanaged_callers_only::<DispatchAnimEventFn>(
                bridge_type,
                pdcstr!("DispatchAnimEvent"),
            )
            .ok();
        if anim_event_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DispatchAnimEvent: los eventos de animación no llegarán a los scripts."
            );
        }
        self.anim_event_fn = anim_event_fn.map(|f| *f);

        // Cambios de estado de la FSM: misma resolución tolerante — si el
        // ensamblado no los exporta, el motor arranca igual y los
        // cambios simplemente no llegan a los scripts.
        let state_event_fn = loader
            .get_function_with_unmanaged_callers_only::<DispatchStateEventFn>(
                bridge_type,
                pdcstr!("DispatchStateEvent"),
            )
            .ok();
        if state_event_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DispatchStateEvent: los cambios de estado no llegarán a los scripts."
            );
        }
        self.state_event_fn = state_event_fn.map(|f| *f);

        // Callbacks StateMachineBehaviour: misma resolución tolerante.
        let smb_fn = loader
            .get_function_with_unmanaged_callers_only::<DispatchStateMachineBehaviourFn>(
                bridge_type,
                pdcstr!("DispatchStateMachineBehaviour"),
            )
            .ok();
        if smb_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DispatchStateMachineBehaviour: los callbacks de estado no llegarán a los StateMachineBehaviours."
            );
        }
        self.state_machine_behaviour_fn = smb_fn.map(|f| *f);

        // Ensamblado de scripts del proyecto: misma resolución
        // tolerante — una fachada antigua sin el export no impide
        // arrancar; solo se pierden los scripts del proyecto.
        let load_script_assembly_fn = loader
            .get_function_with_unmanaged_callers_only::<LoadScriptAssemblyFn>(
                bridge_type,
                pdcstr!("LoadScriptAssembly"),
            )
            .ok();
        if load_script_assembly_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta LoadScriptAssembly: los scripts del proyecto no se cargarán."
            );
        }
        self.load_script_assembly_fn = load_script_assembly_fn.map(|f| *f);
        // Sobre de datos del script (C0): misma resolución tolerante —
        // una fachada sin el export no impide arrancar; los huéspedes
        // simplemente nacen con el nombre y el estado por defecto.
        let apply_script_data_fn = loader
            .get_function_with_unmanaged_callers_only::<ApplyScriptDataFn>(
                bridge_type,
                pdcstr!("ApplyScriptData"),
            )
            .ok();
        if apply_script_data_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ApplyScriptData: los scripts MonoBehaviour nacerán sin su sobre (nombre/tag/activo)."
            );
        }
        self.apply_script_data_fn = apply_script_data_fn.map(|f| *f);
        // Descriptores de clase para el Inspector (atributos de Unity):
        // misma resolución tolerante — sin el export, la tarjeta del
        // script se queda con la vista clásica y nada más se rompe.
        let describe_script_class_fn = loader
            .get_function_with_unmanaged_callers_only::<DescribeScriptClassFn>(
                bridge_type,
                pdcstr!("DescribeScriptClass"),
            )
            .ok();
        if describe_script_class_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DescribeScriptClass: el Inspector no pintará los campos de los scripts."
            );
        }
        self.describe_script_class_fn = describe_script_class_fn.map(|f| *f);
        // ResourcesLoad (PS-1B): misma resolución tolerante — sin el
        // export, la herramienta MCP glass_resources_load devuelve
        // error y nada más se rompe.
        let resources_load_fn = loader
            .get_function_with_unmanaged_callers_only::<ResourcesLoadFn>(
                bridge_type,
                pdcstr!("ResourcesLoad"),
            )
            .ok();
        if resources_load_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ResourcesLoad: la herramienta MCP glass_resources_load no podrá cargar recursos."
            );
        }
        self.resources_load_fn = resources_load_fn.map(|f| *f);
        // GetInstanceIdForEntity e InstantiateEntity (PS-3): misma
        // resolución tolerante — sin los exports, las herramientas
        // MCP glass_instance_id y glass_instantiate devuelven error.
        let get_instance_id_fn = loader
            .get_function_with_unmanaged_callers_only::<GetInstanceIdForEntityFn>(
                bridge_type,
                pdcstr!("GetInstanceIdForEntity"),
            )
            .ok();
        if get_instance_id_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta GetInstanceIdForEntity: la herramienta MCP glass_instance_id no podrá consultar el instance ID."
            );
        }
        self.get_instance_id_fn = get_instance_id_fn.map(|f| *f);
        let instantiate_entity_fn = loader
            .get_function_with_unmanaged_callers_only::<InstantiateEntityFn>(
                bridge_type,
                pdcstr!("InstantiateEntity"),
            )
            .ok();
        if instantiate_entity_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta InstantiateEntity: la herramienta MCP glass_instantiate no podrá clonar entidades."
            );
        }
        self.instantiate_entity_fn = instantiate_entity_fn.map(|f| *f);
        // ScriptInspect: misma resolución tolerante — sin el export,
        // la herramienta MCP glass_script_inspect devuelve error.
        let script_inspect_fn = loader
            .get_function_with_unmanaged_callers_only::<ScriptInspectFn>(
                bridge_type,
                pdcstr!("ScriptInspect"),
            )
            .ok();
        if script_inspect_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ScriptInspect: la herramienta MCP glass_script_inspect no podrá inspeccionar scripts vivos."
            );
        }
        self.script_inspect_fn = script_inspect_fn.map(|f| *f);
        // Texture2DProbe (PS-4): misma resolución tolerante — sin el
        // export, la herramienta MCP glass_texture2d_probe devuelve
        // error y nada más se rompe.
        let texture2d_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<Texture2DProbeFn>(
                bridge_type,
                pdcstr!("Texture2DProbe"),
            )
            .ok();
        if texture2d_probe_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta Texture2DProbe: la herramienta MCP glass_texture2d_probe no podrá crear texturas."
            );
        }
        self.texture2d_probe_fn = texture2d_probe_fn.map(|f| *f);
        // LightProbesInfo (PS-5): misma resolución tolerante — sin el
        // export, la herramienta MCP glass_lightprobes_info devuelve
        // error y nada más se rompe.
        let lightprobes_info_fn = loader
            .get_function_with_unmanaged_callers_only::<LightProbesInfoFn>(
                bridge_type,
                pdcstr!("LightProbesInfo"),
            )
            .ok();
        if lightprobes_info_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta LightProbesInfo: la herramienta MCP glass_lightprobes_info no podrá consultar el registro."
            );
        }
        self.lightprobes_info_fn = lightprobes_info_fn.map(|f| *f);
        // DestroyImmediateProbe (paquete P-A): misma resolución tolerante —
        // sin el export, la herramienta MCP glass_destroy_immediate_probe
        // devuelve error y nada más se rompe.
        let destroy_immediate_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<DestroyImmediateProbeFn>(
                bridge_type,
                pdcstr!("DestroyImmediateProbe"),
            )
            .ok();
        if destroy_immediate_probe_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DestroyImmediateProbe: la herramienta MCP glass_destroy_immediate_probe no podrá ejercitar DestroyImmediate."
            );
        }
        self.destroy_immediate_probe_fn = destroy_immediate_probe_fn.map(|f| *f);
        // Sonda de captura PS-6: opcional; sin el export, la herramienta
        // MCP glass_screenshot_probe devuelve error y nada más se rompe.
        let screenshot_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<ScreenshotProbeFn>(
                bridge_type,
                pdcstr!("ScreenshotProbe"),
            )
            .ok();
        if screenshot_probe_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ScreenshotProbe: la herramienta MCP glass_screenshot_probe no podrá ejercitar la captura de pantalla."
            );
        }
        self.screenshot_probe_fn = screenshot_probe_fn.map(|f| *f);
        // Sonda de ciclo de vida PS-7: opcional; sin el export, la
        // herramienta MCP glass_lifecycle_probe devuelve error y nada
        // más se rompe.
        let lifecycle_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<LifecycleProbeFn>(
                bridge_type,
                pdcstr!("LifecycleProbe"),
            )
            .ok();
        if lifecycle_probe_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta LifecycleProbe: la herramienta MCP glass_lifecycle_probe no podrá ejercitar el ciclo de vida."
            );
        }
        self.lifecycle_probe_fn = lifecycle_probe_fn.map(|f| *f);
        // Sonda del frente núcleo: opcional; sin el export, la
        // herramienta MCP glass_nucleo_probe devuelve error y nada
        // más se rompe.
        let nucleo_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<NucleoProbeFn>(
                bridge_type,
                pdcstr!("NucleoProbe"),
            )
            .ok();
        if nucleo_probe_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta NucleoProbe: la herramienta MCP glass_nucleo_probe no podrá ejercitar el núcleo de fachada."
            );
        }
        self.nucleo_probe_fn = nucleo_probe_fn.map(|f| *f);
        let list_script_classes_fn = loader
            .get_function_with_unmanaged_callers_only::<ListScriptClassesFn>(
                bridge_type,
                pdcstr!("ListScriptClasses"),
            )
            .ok();
        self.list_script_classes_fn = list_script_classes_fn.map(|f| *f);
        let invoke_script_method_fn = loader
            .get_function_with_unmanaged_callers_only::<InvokeScriptMethodFn>(
                bridge_type,
                pdcstr!("InvokeScriptMethod"),
            )
            .ok();
        self.invoke_script_method_fn = invoke_script_method_fn.map(|f| *f);
        let run_runtime_init_hooks_fn = loader
            .get_function_with_unmanaged_callers_only::<RunRuntimeInitHooksFn>(
                bridge_type,
                pdcstr!("RunRuntimeInitHooks"),
            )
            .ok();
        self.run_runtime_init_hooks_fn = run_runtime_init_hooks_fn.map(|f| *f);
        self.tick_all_fn = tick_all_fn.map(|f| *f);
        self.invoke_click_fn = invoke_click_fn.map(|f| *f);
        // Despachador de EventSystems (F10): resolución tolerante,
        // como InvokeButtonClick — un ensamblado anterior no lo
        // exporta y el motor arranca igual, sin eventos de puntero.
        let dispatch_pointer_event_fn = loader
            .get_function_with_unmanaged_callers_only::<DispatchPointerEventFn>(
                bridge_type,
                pdcstr!("DispatchPointerEvent"),
            )
            .ok();
        if dispatch_pointer_event_fn.is_none() {
            log::warn!(
                "Los eventos de puntero de EventSystems no llegaran a C#: el ensamblado \
                 managed no exporta DispatchPointerEvent (¿GlassEngine.Core.dll desactualizado?)."
            );
        }
        self.dispatch_pointer_event_fn = dispatch_pointer_event_fn.map(|f| *f);
        // Identidad completa de instancia y destrucción en bloque:
        // resolución tolerante — una fachada anterior no los exporta
        // y se cae al create/destroy clásicos, con la identidad
        // completa registrada solo en este lado.
        let create_instance_ex_fn = loader
            .get_function_with_unmanaged_callers_only::<CreateScriptInstanceExFn>(
                bridge_type,
                pdcstr!("CreateScriptInstanceEx"),
            )
            .ok();
        if create_instance_ex_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta CreateScriptInstanceEx: se crea con el clásico y la ocurrencia/generación viven solo en el host."
            );
        }
        self.create_instance_ex_fn = create_instance_ex_fn.map(|f| *f);
        let destroy_all_instances_fn = loader
            .get_function_with_unmanaged_callers_only::<DestroyAllScriptInstancesFn>(
                bridge_type,
                pdcstr!("DestroyAllScriptInstances"),
            )
            .ok();
        if destroy_all_instances_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta DestroyAllScriptInstances: la destrucción total irá handle a handle."
            );
        }
        self.destroy_all_instances_fn = destroy_all_instances_fn.map(|f| *f);
        let purge_generation_fn = loader
            .get_function_with_unmanaged_callers_only::<PurgeSceneGenerationFn>(
                bridge_type,
                pdcstr!("PurgeSceneGeneration"),
            )
            .ok();
        if purge_generation_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta PurgeSceneGeneration: la purga de generación irá handle a handle."
            );
        }
        self.purge_generation_fn = purge_generation_fn.map(|f| *f);
        let sync_generation_fn = loader
            .get_function_with_unmanaged_callers_only::<SyncSceneGenerationFn>(
                bridge_type,
                pdcstr!("SyncSceneGeneration"),
            )
            .ok();
        if sync_generation_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta SyncSceneGeneration: la generación vigente viajará solo en create/purge (fallback declarado)."
            );
        }
        self.sync_generation_fn = sync_generation_fn.map(|f| *f);
        let instance_alive_fn = loader
            .get_function_with_unmanaged_callers_only::<ScriptInstanceAliveFn>(
                bridge_type,
                pdcstr!("ScriptInstanceAlive"),
            )
            .ok();
        if instance_alive_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ScriptInstanceAlive: el destroy en bloque confiará en su código de retorno (fallback declarado)."
            );
        }
        self.instance_alive_fn = instance_alive_fn.map(|f| *f);
        self.scene_generation_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<SceneGenerationProbeFn>(
                bridge_type,
                pdcstr!("SceneGenerationProbe"),
            )
            .ok()
            .map(|f| *f);
        // Fase Canvas pre-render (puente Canvas/DDOL): resolución
        // tolerante. Una fachada anterior no exporta
        // CanvasUpdatePhase y el flush de gráficos sucios sigue
        // dentro de su tick Play (sin fase en Edit), declarado
        // aquí; con la fachada nueva el tick ya no hace flush y
        // esta fase es el único drenaje, en Edit y en Play.
        let canvas_update_phase_fn = loader
            .get_function_with_unmanaged_callers_only::<CanvasUpdatePhaseFn>(
                bridge_type,
                pdcstr!("CanvasUpdatePhase"),
            )
            .ok();
        if canvas_update_phase_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta CanvasUpdatePhase: sin fase Canvas en Edit; el flush UI sigue en el tick Play de la fachada (fallback declarado)."
            );
        }
        self.canvas_update_phase_fn = canvas_update_phase_fn.map(|f| *f);
        // Handshake de la fase: anunciar a la fachada que este
        // motor la llama cada frame pintado, para que su tick Play
        // no drene también (doble flush) — y, en la dirección
        // contraria, una DLL nueva con un motor anterior nunca
        // recibe el anuncio y su tick conserva el drenaje como
        // fallback. Solo se anuncia si la fachada exporta la fase.
        if self.canvas_update_phase_fn.is_some() {
            if let Ok(init_canvas_phase_fn) = loader
                .get_function_with_unmanaged_callers_only::<InitCanvasPhaseBridgeFn>(
                    bridge_type,
                    pdcstr!("InitCanvasPhaseBridge"),
                )
            {
                unsafe {
                    init_canvas_phase_fn();
                }
            } else {
                log::warn!(
                    "El ensamblado managed exporta CanvasUpdatePhase pero no InitCanvasPhaseBridge: el anuncio llegará con la primera fase y el tick Play podría drenar una vez de más el primer frame (fallback declarado)."
                );
            }
        }
        self.canvas_ddol_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<CanvasDdolProbeFn>(
                bridge_type,
                pdcstr!("CanvasDdolProbe"),
            )
            .ok()
            .map(|f| *f);
        self.layout_dorado_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<LayoutDoradoProbeFn>(
                bridge_type,
                pdcstr!("LayoutDoradoProbeRun"),
            )
            .ok()
            .map(|f| *f);
        self.abiertos_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<AbiertosProbeFn>(
                bridge_type,
                pdcstr!("AbiertosProbeRun"),
            )
            .ok()
            .map(|f| *f);
        self.stop_teardown_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<StopTeardownProbeFn>(
                bridge_type,
                pdcstr!("StopTeardownProbe"),
            )
            .ok()
            .map(|f| *f);
        self.smb_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<SmbProbeFn>(
                bridge_type,
                pdcstr!("SmbProbeRun"),
            )
            .ok()
            .map(|f| *f);
        // Domain reload equivalente (frente 3): resolución tolerante
        // — una fachada anterior no lo exporta y los estáticos de
        // usuario sobreviven entre Play y Play, declarado aquí.
        let reset_user_statics_fn = loader
            .get_function_with_unmanaged_callers_only::<ResetUserStaticsFn>(
                bridge_type,
                pdcstr!("ResetUserStatics"),
            )
            .ok();
        if reset_user_statics_fn.is_none() {
            log::warn!(
                "El ensamblado managed no exporta ResetUserStatics: sin domain reload, los estáticos de usuario sobreviven entre Play y Play (fallback declarado)."
            );
        }
        self.reset_user_statics_fn = reset_user_statics_fn.map(|f| *f);
        self.domain_reload_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<DomainReloadProbeFn>(
                bridge_type,
                pdcstr!("DomainReloadProbe"),
            )
            .ok()
            .map(|f| *f);
        self.serialized_object_probe_fn = loader
            .get_function_with_unmanaged_callers_only::<SerializedObjectProbeFn>(
                bridge_type,
                pdcstr!("SerializedObjectProbe"),
            )
            .ok()
            .map(|f| *f);
        self.create_instance_fn = Some(*create_fn);
        self.update_instance_fn = Some(*update_fn);
        self.destroy_instance_fn = Some(*destroy_fn);
        self._context = Some(context);
        self.is_initialized = true;

        log::info!("Host de Scripting .NET CoreCLR inicializado exitosamente.");
        Ok(())
    }

    /// Carga (o sustituye) el ensamblado de scripts del proyecto abierto.
    pub fn load_script_assembly(&mut self, dll_path: &std::path::Path) -> Result<(), ScriptError> {
        if !self.is_initialized {
            return Err(ScriptError::InitFailed("Host no inicializado".to_string()));
        }
        let load_fn = self.load_script_assembly_fn.ok_or_else(|| {
            ScriptError::InitFailed(
                "El ensamblado managed no exporta LoadScriptAssembly".to_string(),
            )
        })?;
        // El lado managed espera UTF-8: una ruta no UTF-8 se rechaza en vez de corromperla.
        let ruta = dll_path.to_str().ok_or_else(|| {
            ScriptError::InvalidCString(format!("Ruta no UTF-8: {}", dll_path.display()))
        })?;
        let c_ruta = CString::new(ruta)
            .map_err(|e| ScriptError::InvalidCString(e.to_string()))?;
        let resultado = unsafe { load_fn(c_ruta.as_ptr()) };
        if resultado != 0 {
            return Err(ScriptError::InitFailed(format!(
                "LoadScriptAssembly devolvió {resultado} al cargar {}",
                dll_path.display()
            )));
        }
        // El ensamblado nuevo sustituye al anterior: ningún handle
        // registrado apunta ya a una instancia válida del lado
        // managed. Se vacía el registro en bloque (sin destruir
        // handle a handle contra un ensamblado que ya no es el
        // suyo); solo tras el éxito, para no perder el registro si
        // la carga falla y el ensamblado viejo sigue vivo.
        self.active_instances.clear();
        // La generación del proceso no se reinicia con el ensamblado:
        // se re-sincroniza para que materializar en C# selle igual.
        let vigente = self.generacion_vigente;
        self.sync_generation(vigente);
        Ok(())
    }

    /// Entrega a un huésped MonoBehaviour su sobre de datos (C0):
    /// `{"v":1,"name":…,"tag":…,"active":…}` y, desde C0b, los campos
    /// serializados. Devuelve el código de la fachada (0 = aplicado,
    /// 1 = no aplica) o `None` si la fachada no exporta el símbolo:
    /// en ese caso el llamador sigue sin ruido, como con
    /// LoadScriptAssembly en fachadas antiguas.
    pub fn apply_script_data(&mut self, handle: i32, json: &str) -> Option<i32> {
        let apply_fn = self.apply_script_data_fn?;
        let c_json = CString::new(json).ok()?;
        Some(unsafe { apply_fn(handle, c_json.as_ptr()) })
    }

    /// Describe una clase de script (campos + atributos) como JSON,
    /// para pintar su tarjeta en el Inspector. `None` si la fachada no
    /// exporta el símbolo o la clase no se encontró.
    pub fn describe_script_class(&mut self, class_name: &str) -> Option<String> {
        let f = self.describe_script_class_fn?;
        let c_name = CString::new(class_name).ok()?;
        leer_json_bufer(|buf, cap| unsafe { f(c_name.as_ptr(), buf, cap) })
    }

    /// Carga un recurso con Resources.Load (PS-1B) y devuelve el
    /// snapshot JSON de la instancia. `None` si la fachada no exporta
    /// ResourcesLoad o si la carga no encontró el activo.
    pub fn resources_load(&mut self, path: &str) -> Option<String> {
        let f = self.resources_load_fn?;
        let c_path = CString::new(path).ok()?;
        leer_json_bufer(|buf, cap| unsafe { f(c_path.as_ptr(), buf, cap) })
    }

    /// El GetInstanceID() real de la fachada para la entidad (PS-3).
    /// `None` si la fachada no exporta GetInstanceIdForEntity o si
    /// el export devolvió su código de error (i32::MIN).
    pub fn get_instance_id_for_entity(&self, entity_id: u64) -> Option<i32> {
        let f = self.get_instance_id_fn?;
        let id = unsafe { f(entity_id) };
        if id == i32::MIN {
            None
        } else {
            Some(id)
        }
    }

    /// Clona la entidad por el Object.Instantiate real de la fachada
    /// (PS-3): `use_parent` distingue «bajo parent_id» de «hermana»;
    /// con `use_parent` y parent_id 0 la copia nace en la raíz.
    /// `None` si no hay export o el clon falló (EntityId 0).
    pub fn instantiate_entity(&self, entity_id: u64, parent_id: u64, use_parent: bool) -> Option<u64> {
        let f = self.instantiate_entity_fn?;
        let id = unsafe { f(entity_id, parent_id, use_parent as i32) };
        if id == 0 {
            None
        } else {
            Some(id)
        }
    }

    /// Inspección genérica de los scripts vivos de una entidad
    /// (glass_script_inspect): la consulta JSON lleva
    /// {script,path,event,action}; devuelve el JSON medido por
    /// reflexión en el host C#. `None` si no hay export.
    pub fn script_inspect(&mut self, entity_id: u64, query_json: &str) -> Option<String> {
        let f = self.script_inspect_fn?;
        let c_query = CString::new(query_json).ok()?;
        leer_json_bufer(|buf, cap| unsafe { f(entity_id, c_query.as_ptr(), buf, cap) })
    }

    /// Ejecuta la sonda de Texture2D de la fachada (PS-4): crea la
    /// textura con el patrón determinista y devuelve el JSON de
    /// hechos medidos. `None` si la fachada no exporta Texture2DProbe
    /// o si el export devolvió su código de error.
    pub fn texture2d_probe(&mut self, args_json: &str) -> Option<String> {
        let f = self.texture2d_probe_fn?;
        let c_args = CString::new(args_json).ok()?;
        leer_json_bufer(|buf, cap| unsafe { f(c_args.as_ptr(), buf, cap) })
    }

    /// Estado del registro de LightProbes medido por la fachada
    /// (PS-5): JSON `{count, tetrahedra}` tras Tetrahedralize().
    /// `None` si la fachada no exporta LightProbesInfo o si el
    /// export devolvió su código de error.
    pub fn lightprobes_info(&mut self) -> Option<String> {
        let f = self.lightprobes_info_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Ejecuta la sonda de DestroyImmediate de la fachada (paquete
    /// P-A): destruye en el acto un GameObject, un Component y un
    /// ScriptableObject reales, y devuelve el JSON de hechos medidos.
    /// `None` si la fachada no exporta DestroyImmediateProbe o si el
    /// export devolvió su código de error.
    pub fn destroy_immediate_probe(&mut self) -> Option<String> {
        let f = self.destroy_immediate_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Ejecuta la sonda de captura de la fachada (PS-6): captura el
    /// último frame publicado con `ScreenCapture.CaptureScreenshotAsTexture`,
    /// aplica la receta completa de miniatura 256x256 y devuelve el JSON
    /// de hechos medidos. `None` si la fachada no exporta ScreenshotProbe
    /// o si el export devolvió su código de error.
    ///
    /// `leer_json_bufer` invoca el export dos veces (medir y escribir).
    /// La sonda es idempotente: no altera el slot de captura. Si el
    /// anfitrión publica entre ambas llamadas, la secuencia del JSON es
    /// la de la segunda.
    pub fn screenshot_probe(&mut self) -> Option<String> {
        let f = self.screenshot_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Ejecuta la sonda de ciclo de vida de la fachada (PS-7): añade
    /// MonoBehaviour por código, alterna enabled/SetActive, clona con
    /// Instantiate y destruye el subárbol, devolviendo el JSON de
    /// hechos medidos. `None` si la fachada no exporta LifecycleProbe
    /// o si el export devolvió su código de error.
    pub fn lifecycle_probe(&mut self) -> Option<String> {
        let f = self.lifecycle_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// JSON de la sonda de generación de escena (conteos reales de
    /// Awake/OnDisable/OnDestroy/Update de SondaGeneracionEscena y
    /// vivas en el registro C#). `None` sin export (fachada antigua).
    pub fn scene_generation_probe(&mut self) -> Option<String> {
        let f = self.scene_generation_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Ejecuta la sonda del frente núcleo: capa por puente, orden
    /// entre hermanos, Plane, SmoothDamp, Euler(Vector3),
    /// proyecciones de Camera, RectTransform, TryGetComponent,
    /// TextAsset, flanco de Input y registro de Invoke, devolviendo
    /// el JSON de hechos medidos. `None` si la fachada no exporta
    /// NucleoProbe o si el export devolvió su código de error.
    pub fn nucleo_probe(&mut self) -> Option<String> {
        let f = self.nucleo_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Lista las clases de script alojables como JSON (para el menú
    /// «Añadir Componente»). `None` si la fachada no lo exporta.
    pub fn list_script_classes(&mut self) -> Option<String> {
        let f = self.list_script_classes_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Invoca un método sin parámetros de la instancia de la entidad
    /// (vía de [ContextMenu]). Devuelve el código de la fachada
    /// (0 = invocado) o `None` si no hay export.
    pub fn invoke_script_method(&self, entity_id: u64, method: &str) -> Option<i32> {
        let f = self.invoke_script_method_fn?;
        let c_method = CString::new(method).ok()?;
        Some(unsafe { f(entity_id, c_method.as_ptr()) })
    }

    /// Dispara los ganchos [RuntimeInitializeOnLoadMethod] del momento
    /// pedido (0 = AfterSceneLoad, 1 = BeforeSceneLoad, 2 =
    /// AfterAssembliesLoaded, 3 = BeforeSplashScreen, 4 =
    /// SubsystemRegistration) y devuelve cuántos corrieron.
    pub fn run_runtime_init_hooks(&self, load_type: i32) -> Option<i32> {
        let f = self.run_runtime_init_hooks_fn?;
        Some(unsafe { f(load_type) })
    }

    /// Domain reload equivalente (frente 3): reinicia los estáticos
    /// del ensamblado del proyecto a su inicializador y quita sus
    /// suscriptores de los eventos estáticos de la fachada, como
    /// Unity al entrar/salir de Play. Debe llamarse tras el teardown
    /// de instancias y antes de los ganchos
    /// [RuntimeInitializeOnLoadMethod]. Devuelve campos
    /// reiniciados (0 = sin proyecto), o `None` si la fachada no
    /// exporta el símbolo (fallback declarado al inicializar).
    pub fn reset_user_statics(&self) -> Option<i32> {
        let f = self.reset_user_statics_fn?;
        Some(unsafe { f() })
    }

    /// JSON de la sonda E2E de domain reload (contador, inicializador
    /// y handlers medidos en Play -> reset -> Play). `None` sin
    /// export (fachada antigua).
    pub fn domain_reload_probe(&mut self) -> Option<String> {
        let f = self.domain_reload_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// JSON de la sonda E2E de objeto serializado (clave de
    /// instancia estable tras reaplicar el sobre, Initialise
    /// recursiva sin errores, ciclo de jerarquía rechazado).
    /// `None` sin export (fachada antigua).
    pub fn serialized_object_probe(&mut self) -> Option<String> {
        let f = self.serialized_object_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Generación vigente que este host sella en los spawns.
    pub fn generacion_vigente(&self) -> u64 {
        self.generacion_vigente
    }

    /// Sincroniza la generación vigente Rust↔C#: adopta el máximo
    /// (nunca retrocede) y lo empuja a la fachada, que devuelve la
    /// suya; si C# fuera por delante (no debe con el contador del
    /// proceso), Rust adopta ese valor para sellar igual que
    /// materializa `GetComponent`. Devuelve la vigente resultante.
    pub fn sync_generation(&mut self, generation: u64) -> u64 {
        if generation > self.generacion_vigente {
            self.generacion_vigente = generation;
        }
        if let Some(sync_fn) = self.sync_generation_fn {
            let en_cs = unsafe { sync_fn(self.generacion_vigente) };
            if en_cs > self.generacion_vigente {
                log::warn!(
                    "SyncSceneGeneration: C# iba en generación {en_cs} y Rust en {}; se adopta la de C#.",
                    self.generacion_vigente
                );
                self.generacion_vigente = en_cs;
            }
        }
        self.generacion_vigente
    }

    /// Asignador único de identidad de spawn/Instantiate: dada la
    /// entidad, la clase y las ocurrencias DECLARADAS de esa clase
    /// en la entidad (orden de `script_refs`), devuelve la clave
    /// (generación vigente, entidad, clase, ocurrencia) de la
    /// primera ocurrencia declarada aún no registrada en Rust.
    /// `None` si todas ya nacieron (cola duplicada: no se inventa
    /// una ocurrencia no declarada). C# materializa con la misma
    /// regla —generación sincronizada y ocurrencia por orden
    /// declarado—, así que ambas vías convergen en la misma clave
    /// y el dedupe devuelve la misma instancia.
    pub fn asignar_clave_spawn(
        &self,
        entity_id: u64,
        class: &str,
        ocurrencias_declaradas: &[u32],
    ) -> Option<InstanceKey> {
        let corto = class.rsplit('.').next().unwrap_or(class);
        let ocupadas: HashSet<u32> = self
            .active_instances
            .values()
            .filter(|k| {
                k.generation == self.generacion_vigente
                    && k.entity_id == entity_id
                    && (k.class == class
                        || k.class.rsplit('.').next() == Some(corto))
            })
            .map(|k| k.occurrence)
            .collect();
        ocurrencias_declaradas
            .iter()
            .find(|o| !ocupadas.contains(o))
            .map(|o| {
                InstanceKey::new(self.generacion_vigente, entity_id, class, *o)
            })
    }

    /// Instantiates a C# script (e.g. "GlassEngine.Core.Scripts.Rotator") attached to an entity.
    ///
    /// Vía clásica: el asignador sella generación vigente y la
    /// siguiente ocurrencia libre de esa clase en la entidad (antes
    /// generación 0/ocurrencia 0: un clon con la misma clase dos
    /// veces deduplicaba en C# contra la generación vigente y la
    /// segunda instancia nunca nacía).
    pub fn create_instance(&mut self, entity_id: u64, script_name: &str) -> Result<i32, ScriptError> {
        let corto = script_name.rsplit('.').next().unwrap_or(script_name);
        let siguiente = self
            .active_instances
            .values()
            .filter(|k| {
                k.generation == self.generacion_vigente
                    && k.entity_id == entity_id
                    && (k.class == script_name
                        || k.class.rsplit('.').next() == Some(corto))
            })
            .map(|k| k.occurrence + 1)
            .max()
            .unwrap_or(0);
        let generacion = self.generacion_vigente;
        self.create_instance_ex(InstanceKey::new(
            generacion,
            entity_id,
            script_name,
            siguiente,
        ))
    }

    /// Crea una instancia con identidad completa (generación,
    /// entidad, clase, ocurrencia) y la registra bajo esa clave.
    ///
    /// Si el ensamblado exporta `CreateScriptInstanceEx` se usa él
    /// (la fachada conoce ocurrencia y generación); si no, fallback
    /// declarado al create clásico y la identidad completa queda
    /// registrada solo en este host.
    pub fn create_instance_ex(&mut self, key: InstanceKey) -> Result<i32, ScriptError> {
        // Una clave de generación anterior a la vigente es de una
        // escena muerta: crearla resucitaría un zombi que la purga
        // siguiente mataría (o duplicaría vía GetComponent).
        if key.generation < self.generacion_vigente {
            return Err(ScriptError::InstantiationFailed(format!(
                "Clave obsoleta: '{}' entidad {} generación {} < vigente {}",
                key.class, key.entity_id, key.generation, self.generacion_vigente
            )));
        }
        self.sync_generation(key.generation);
        let c_script_name = CString::new(key.class.as_str())
            .map_err(|e| ScriptError::InvalidCString(e.to_string()))?;

        let handle = if let Some(create_ex_fn) = self.create_instance_ex_fn {
            unsafe {
                create_ex_fn(
                    key.entity_id,
                    c_script_name.as_ptr(),
                    key.occurrence,
                    key.generation,
                )
            }
        } else {
            let create_fn = self.create_instance_fn.ok_or_else(|| {
                ScriptError::InitFailed("Host no inicializado".to_string())
            })?;
            unsafe { create_fn(key.entity_id, c_script_name.as_ptr()) }
        };
        if handle < 0 {
            return Err(ScriptError::InstantiationFailed(format!(
                "Fallo instanciando script '{}' (ocurrencia {}) para entidad {} en generación {}",
                key.class, key.occurrence, key.entity_id, key.generation
            )));
        }

        self.active_instances.insert(handle, key);
        Ok(handle)
    }

    /// Dispatches an Update tick for a specific script instance.
    pub fn update_instance(&self, handle: i32, delta_time: f32) {
        if let Some(update_fn) = self.update_instance_fn {
            unsafe {
                update_fn(handle, delta_time);
            }
        }
    }

    /// Dispatches an Update tick for all registered active script instances.
    ///
    /// Camino nuevo (bloque «FFI por lotes»): si el gestionado
    /// exporta `TickAllScripts`, UNA sola llamada por frame y C#
    /// itera sus instancias trabajando sobre la caché de transforms
    /// del frame. Si no, el bucle clásico por instancia.
    pub fn update_all(&self, delta_time: f32) {
        if let Some(tick_all_fn) = self.tick_all_fn {
            unsafe {
                tick_all_fn(delta_time);
            }
            return;
        }
        if let Some(update_fn) = self.update_instance_fn {
            for &handle in self.active_instances.keys() {
                unsafe {
                    update_fn(handle, delta_time);
                }
            }
        }
    }

    /// Fase Canvas general pre-render (puente Canvas/DDOL),
    /// espejo de `Canvas.willRenderCanvases` +
    /// `CanvasUpdateRegistry` de Unity: la app la llama UNA vez
    /// por frame pintado, tras Update/LateUpdate (y física/
    /// animación del frame) y antes de construir los lotes UI y
    /// renderizar. Corre también en Edit —sin tick de scripts de
    /// usuario— y en pausa, porque la vista se sigue pintando;
    /// `en_juego` solo distingue Play/standalone de Edit para los
    /// contadores de la fachada. Devuelve cuántos elementos
    /// sucios reconstruyó la fachada, o `None` si no exporta la
    /// fase (fachada anterior: su flush sigue en el tick Play,
    /// fallback declarado al inicializar) o si devolvió error.
    pub fn canvas_update_phase(&self, en_juego: bool) -> Option<i32> {
        let f = self.canvas_update_phase_fn?;
        let reconstruidos = unsafe { f(i32::from(en_juego)) };
        if reconstruidos < 0 {
            None
        } else {
            Some(reconstruidos)
        }
    }

    /// JSON de la sonda E2E del puente Canvas/DDOL (conteos
    /// medidos en C#: fase en Edit, drenaje, consulta DDOL).
    /// `accion`: 0 preparar, 1 leer, 2 marcar raíz y leer,
    /// 3 limpiar y leer, 4 motor anterior sin anuncio + tick de fallback (idempotentes: el protocolo de búfer
    /// invoca el export dos veces). `None` sin export o sin
    /// GLASS_CANVAS_DDOL_PROBE=1 (la sonda está gated y no
    /// responde en uso normal).
    pub fn canvas_ddol_probe(
        &mut self,
        accion: i32,
        raiz: u64,
        hijo: u64,
        suelta: u64,
    ) -> Option<String> {
        let f = self.canvas_ddol_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(accion, raiz, hijo, suelta, buf, cap) })
    }

    /// JSON de la sonda E2E layout-ui (valores medidos en C# del
    /// escenario dorado: x/y de los 3 hijos, deltas de cola de la
    /// misma raíz y de raíces distintas, delta y x del ascenso
    /// desde un hijo, sizeDelta tras ContentSizeFitter). Cada
    /// llamada reconstruye el escenario limpio, así que es
    /// idempotente ante la doble invocación del protocolo de
    /// búfer. `None` sin export o sin GLASS_LAYOUT_DORADO=1 (la
    /// sonda está gated y no responde en uso normal).
    pub fn layout_dorado_probe(&mut self) -> Option<String> {
        let f = self.layout_dorado_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// JSON de la sonda E2E del bloque abiertos (valores medidos
    /// en C#). `None` sin export o sin GLASS_ABIERTOS=1.
    pub fn abiertos_probe(&mut self) -> Option<String> {
        let f = self.abiertos_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// JSON de la sonda E2E de Stop/teardown (contadores medidos
    /// en C#). `None` sin export o sin GLASS_STOP_PROBE=1.
    pub fn stop_teardown_probe(&mut self) -> Option<String> {
        let f = self.stop_teardown_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Entrega un evento de contacto a los scripts de UNA entidad (la
    /// otra va como «other», con su nombre de escena para que el
    /// `Collision.gameObject` gestionado nazca con el nombre real).
    /// kind: 0 = Enter, 1 = Stay, 2 = Exit.
    /// Devuelve false si el ensamblado no exporta DispatchContactEvent.
    pub fn dispatch_contact_event(
        &self,
        entity_id: u64,
        other_entity_id: u64,
        kind: i32,
        is_trigger: bool,
        other_name: &str,
        contact: Option<glass_physics::ContactInfo>,
    ) -> bool {
        match self.contact_event_fn {
            Some(f) => {
                let name_c = std::ffi::CString::new(other_name).unwrap_or_default();
                let ffi = contact.map(|c| {
                    let mut points = [ContactPointFfi::default();
                        glass_physics::MAX_PUNTOS_CONTACTO];
                    let n = (c.point_count as usize)
                        .min(glass_physics::MAX_PUNTOS_CONTACTO);
                    for (dst, src) in points.iter_mut().zip(&c.points[..n]) {
                        *dst = ContactPointFfi {
                            point: src.point,
                            normal: src.normal,
                            separation: src.separation,
                            impulse: src.impulse,
                        };
                    }
                    ContactInfoFfi {
                        point: c.point,
                        normal: c.normal,
                        impulse: c.impulse,
                        relative_velocity: c.relative_velocity,
                        points,
                        point_count: n as u32,
                    }
                });
                let ptr = ffi
                    .as_ref()
                    .map(|c| c as *const ContactInfoFfi)
                    .unwrap_or(std::ptr::null());
                unsafe {
                    f(entity_id, other_entity_id, kind, is_trigger as i32, name_c.as_ptr(), ptr)
                };
                true
            }
            None => false,
        }
    }

    /// Entrega un cambio de estado de la FSM a los scripts de UNA
    /// entidad (StateMachineBehaviours: OnStateEnter/OnStateExit).
    /// Devuelve false si el ensamblado no exporta DispatchStateEvent.
    pub fn dispatch_state_event(&self, entity_id: u64, state: &str, entered: bool) -> bool {
        match self.state_event_fn {
            Some(f) => {
                let state_c = std::ffi::CString::new(state).unwrap_or_default();
                unsafe { f(entity_id, state_c.as_ptr(), entered as i32) };
                true
            }
            None => false,
        }
    }

    /// Entrega un callback StateMachineBehaviour (Enter/Update/Exit o
    /// de máquina) a la fachada C#, que lo reparte a las instancias
    /// adjuntas al estado/máquina. `controller` valida la caché de
    /// instancias del registro C#. Devuelve false si el ensamblado no
    /// exporta DispatchStateMachineBehaviour.
    pub fn dispatch_state_machine_behaviour(
        &self,
        entity_id: u64,
        controller: &str,
        evento: &glass_core::animator::StateCallbackEvent,
    ) -> bool {
        let Some(f) = self.state_machine_behaviour_fn else {
            return false;
        };
        let mut valor = match serde_json::to_value(evento) {
            Ok(v) => v,
            Err(e) => {
                log::error!("StateMachineBehaviour: evento no serializable: {e}");
                return false;
            }
        };
        if let Some(obj) = valor.as_object_mut() {
            obj.insert(
                "controller".to_string(),
                serde_json::Value::String(controller.to_string()),
            );
        }
        let json = valor.to_string();
        let json_c = std::ffi::CString::new(json).unwrap_or_default();
        unsafe { f(entity_id, json_c.as_ptr()) };
        true
    }

    /// JSON de la sonda E2E StateMachineBehaviour (valores medidos
    /// en C#). `None` sin export o sin GLASS_SMB=1.
    pub fn smb_probe(&mut self) -> Option<String> {
        let f = self.smb_probe_fn?;
        leer_json_bufer(|buf, cap| unsafe { f(buf, cap) })
    }

    /// Entrega un evento de animación a los scripts de UNA entidad.
    /// Devuelve false si el ensamblado no exporta DispatchAnimEvent.
    pub fn dispatch_anim_event(
        &self,
        entity_id: u64,
        name: &str,
        value: Option<f32>,
        text: Option<&str>,
    ) -> bool {
        match self.anim_event_fn {
            Some(f) => {
                let name_c = std::ffi::CString::new(name).unwrap_or_default();
                let text_c = text.map(|t| std::ffi::CString::new(t).unwrap_or_default());
                let (v, has) = match value {
                    Some(v) => (v, 1),
                    None => (0.0, 0),
                };
                unsafe {
                    f(
                        entity_id,
                        name_c.as_ptr(),
                        v,
                        has,
                        text_c
                            .as_ref()
                            .map(|c| c.as_ptr())
                            .unwrap_or(std::ptr::null()),
                    )
                };
                true
            }
            None => false,
        }
    }

    /// ¿Sigue vivo el handle en C#? `None` sin export de
    /// confirmación (fachada antigua, fallback declarado).
    fn instancia_viva_en_cs(&self, handle: i32) -> Option<bool> {
        self.instance_alive_fn
            .map(|f| unsafe { f(handle) } != 0)
    }

    /// Destroys a script instance in the managed runtime.
    /// Transaccional: si C# confirma que sigue viva, el registro la
    /// conserva y se reporta; no se olvida una instancia viva.
    pub fn destroy_instance(&mut self, handle: i32) {
        if let Some(destroy_fn) = self.destroy_instance_fn {
            unsafe {
                destroy_fn(handle);
            }
        }
        if self.instancia_viva_en_cs(handle) == Some(true) {
            log::error!(
                "DestroyScriptInstance({handle}): C# confirma que sigue viva; queda registrada."
            );
            return;
        }
        self.active_instances.remove(&handle);
    }

    /// Destruye todas las instancias activas.
    ///
    /// Lo usa el cambio de escena: al sustituir el conjunto de entidades, los
    /// ids viejos dejan de existir, así que cualquier `GlassBehaviour` que
    /// sobreviva queda con un `entityId` colgando y sus `GetTransform` fallan en
    /// silencio. Se destruyen antes de instanciar los scripts de la escena nueva.
    pub fn destroy_all_instances(&mut self) {
        // Camino en bloque: si el ensamblado exporta
        // DestroyAllScriptInstances, UNA llamada destruye todo lo
        // managed. Transaccional: el registro solo olvida lo que C#
        // confirma muerto (ScriptInstanceAlive); si la llamada
        // devuelve error y no hay confirmación, no se vacía nada.
        // Sin el export, el bucle clásico handle a handle (cada uno
        // con su confirmación en destroy_instance).
        if let Some(destroy_all_fn) = self.destroy_all_instances_fn {
            let resultado = unsafe { destroy_all_fn() };
            if resultado != 0 {
                log::warn!(
                    "DestroyAllScriptInstances devolvió {resultado}: se conserva lo que C# no confirme muerto."
                );
            }
            let handles: Vec<i32> = self.active_instances.keys().copied().collect();
            let mut quedan = 0usize;
            for handle in handles {
                match self.instancia_viva_en_cs(handle) {
                    Some(true) => quedan += 1,
                    Some(false) => {
                        self.active_instances.remove(&handle);
                    }
                    None => {
                        // Fallback declarado sin confirmación: solo
                        // se olvida si la llamada dijo éxito.
                        if resultado == 0 {
                            self.active_instances.remove(&handle);
                        } else {
                            quedan += 1;
                        }
                    }
                }
            }
            if quedan > 0 {
                log::error!(
                    "DestroyAll: {quedan} instancia(s) siguen vivas en C# y quedan registradas."
                );
            }
            return;
        }
        let handles: Vec<i32> = self.active_instances.keys().copied().collect();
        for handle in handles {
            self.destroy_instance(handle);
        }
    }

    /// Relevo de escena por generación: destruye las instancias
    /// selladas con una generación distinta de `generation` cuya
    /// entidad no sobrevive, y re-sella las supervivientes
    /// (DontDestroyOnLoad) a la generación nueva para que sigan
    /// vivas sin reinstanciarse. Las ya selladas con `generation`
    /// no se tocan. Devuelve cuántas destruyó.
    ///
    /// La lista de obsoletas se calcula ANTES de destruir ninguna,
    /// como en `destroy_instances_not_in`: un `OnDestroy` que
    /// destruya otras entidades se recoge en el relevo siguiente,
    /// no en cascada dentro de este.
    pub fn destroy_stale(&mut self, generation: u64, survivors: &HashSet<u64>) -> usize {
        // La generación nueva pasa a ser la vigente en ambos lados
        // antes de purgar: materializar durante los callbacks de
        // teardown está bloqueado en C#, y al salir ya sella la nueva.
        let generation = self.sync_generation(generation);
        let obsoletas: Vec<i32> = self
            .active_instances
            .iter()
            .filter(|(_, key)| {
                key.generation != generation && !survivors.contains(&key.entity_id)
            })
            .map(|(handle, _)| *handle)
            .collect();
        let mut destruidas = 0usize;
        if let Some(purge_fn) = self.purge_generation_fn {
            // Purga managed en bloque (dos fases + cachés).
            // Transaccional: solo salen del registro las que C#
            // confirma muertas; un rc de error sin confirmación no
            // olvida ninguna, y lo no destruido queda registrado y
            // reportado para el relevo siguiente.
            let csv = survivors
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let rc = match CString::new(csv) {
                Ok(csv_c) => unsafe { purge_fn(generation, csv_c.as_ptr()) },
                Err(e) => {
                    log::error!("PurgeSceneGeneration: CSV de supervivientes inválido: {e}");
                    -1
                }
            };
            if rc != 0 {
                log::warn!(
                    "PurgeSceneGeneration devolvió {rc}: se conserva lo que C# no confirme muerto."
                );
            }
            for handle in obsoletas {
                match self.instancia_viva_en_cs(handle) {
                    Some(true) => log::error!(
                        "PurgeSceneGeneration: handle {handle} sigue vivo en C#; queda registrado."
                    ),
                    Some(false) => {
                        self.active_instances.remove(&handle);
                        destruidas += 1;
                    }
                    None => {
                        if rc == 0 {
                            self.active_instances.remove(&handle);
                            destruidas += 1;
                        }
                    }
                }
            }
        } else {
            for handle in obsoletas {
                self.destroy_instance(handle);
                if !self.active_instances.contains_key(&handle) {
                    destruidas += 1;
                }
            }
        }
        // Re-sello: lo que queda de generaciones anteriores es, por
        // construcción, superviviente (o no confirmado muerto, que
        // NO se re-sella: sigue obsoleto y el próximo relevo lo
        // reintenta); pasa a la generación nueva solo el superviviente.
        for key in self.active_instances.values_mut() {
            if key.generation != generation && survivors.contains(&key.entity_id) {
                key.generation = generation;
            }
        }
        destruidas
    }

    /// Entrega al runtime C# el clic de un botón del Canvas: la entidad del
    /// botón y el nombre de acción de su `UIButtonData.on_click_action`.
    /// El lado C# busca la instancia de script de ESA entidad e invoca el
    /// método sin parámetros con ese nombre.
    ///
    /// Devuelve `true` si el delegado managed existe y la llamada se hizo
    /// (el código de retorno de C# se registra aquí si no es 0: -1 sin
    /// instancia en la entidad, -2 método no encontrado, -3 acción vacía,
    /// -4 excepción en el método). Devuelve `false` si el ensamblado no
    /// exporta el delegado o la acción no es una cadena C válida: el
    /// llamante ya registra el clic en el log, así que nada se pierde en
    /// silencio.
    pub fn invoke_button_click(&self, entity_id: u64, action: &str) -> bool {
        let Some(invoke_fn) = self.invoke_click_fn else {
            return false;
        };
        let Ok(c_action) = CString::new(action) else {
            log::warn!(
                "[Canvas UI] on_click_action de la entidad {entity_id} no es una cadena C válida: {action:?}"
            );
            return false;
        };
        let rc = unsafe { invoke_fn(entity_id, c_action.as_ptr()) };
        if rc != 0 {
            log::warn!(
                "[Canvas UI] InvokeButtonClick(entidad {entity_id}, acción '{action}') devolvió {rc}."
            );
        }
        true
    }

    /// Entrega un evento de puntero del despachador de UI (F10) al
    /// runtime C#, que lo reparte con `ExecuteEvents` sobre los
    /// handlers de la entidad y su jerarquía (y sobre el `Button`
    /// materializado, cuyo `onClick` se dispara en el Click).
    /// Devuelve false si el ensamblado no exporta el despachador
    /// (fachada anterior a F10) o si C# devolvió error (rc != 0; el
    /// aviso con el rc ya quedó en el log) — el motor sigue sin eventos.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_pointer_event(
        &self,
        entity_id: u64,
        kind: i32,
        x: f32,
        y: f32,
        button: i32,
        press_x: f32,
        press_y: f32,
        dragging: bool,
        dragged_id: u64,
    ) -> bool {
        let Some(dispatch_fn) = self.dispatch_pointer_event_fn else {
            return false;
        };
        let ev = PointerEventFfi {
            entity_id,
            kind,
            x,
            y,
            button,
            press_x,
            press_y,
            dragging: dragging as i32,
            dragged_id,
        };
        let rc = unsafe { dispatch_fn(&ev) };
        if rc != 0 {
            log::warn!(
                "[EventSystems] DispatchPointerEvent(entidad {entity_id}, tipo {kind}) devolvió {rc}."
            );
        }
        rc == 0
    }

    /// Destruye las instancias cuya entidad ya no está en `alive`
    /// (reconciliación del bloque de instanciación): una entidad
    /// destruida desde C# —o borrada en el editor— deja su
    /// `GlassBehaviour` huérfano si nadie lo dispone, y su `OnDestroy`
    /// nunca correría. La app llama a esto cada frame antes de
    /// `update_all`, con el conjunto de ids de la escena viva.
    ///
    /// La lista de huérfanos se calcula ANTES de destruir ninguna:
    /// `OnDestroy` puede a su vez destruir otras entidades, y esas se
    /// recogen en la reconciliación del frame siguiente, no en una
    /// cascada recursiva dentro de esta. Devuelve cuántas destruyó.
    pub fn destroy_instances_not_in(&mut self, alive: &std::collections::HashSet<u64>) -> usize {
        let orphans: Vec<i32> = self
            .active_instances
            .iter()
            .filter(|(_, key)| !alive.contains(&key.entity_id))
            .map(|(handle, _)| *handle)
            .collect();
        let n = orphans.len();
        for handle in orphans {
            self.destroy_instance(handle);
        }
        n
    }

    /// Id de entidad asociado a una instancia, si sigue viva.
    pub fn entity_of_instance(&self, handle: i32) -> Option<u64> {
        self.active_instances.get(&handle).map(|key| key.entity_id)
    }

    /// (handle, entidad, clase) de cada instancia viva: lo usa el
    /// modo edición para tickar solo los scripts [ExecuteAlways] /
    /// [ExecuteInEditMode] sin tocar a los demás.
    pub fn instance_entities(&self) -> Vec<(i32, u64, String)> {
        self.active_instances
            .iter()
            .map(|(h, key)| (*h, key.entity_id, key.class.clone()))
            .collect()
    }

    /// (handle, clave completa) de cada instancia viva: identidad
    /// con generación y ocurrencia, para reconciliar el relevo de
    /// escena sin reinstanciar lo que ya vive bajo la misma clave.
    pub fn instance_keys(&self) -> Vec<(i32, InstanceKey)> {
        self.active_instances
            .iter()
            .map(|(h, key)| (*h, key.clone()))
            .collect()
    }

    pub fn active_instance_count(&self) -> usize {
        self.active_instances.len()
    }
}

/// Fallos de .NET que la UI sabe cómo remediar (instalar el runtime).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalloDotnet {
    SinHostfxr,
    SinFrameworkNet8,
}

impl ScriptError {
    /// Devuelve `Some(..)` sólo si el error se debe a una dependencia .NET ausente
    /// y accionable por el usuario. El resto de errores no se clasifican.
    pub fn fallo_dotnet(&self) -> Option<FalloDotnet> {
        match self {
            ScriptError::SinHostfxr(_) => Some(FalloDotnet::SinHostfxr),
            ScriptError::SinFrameworkNet8(_) => Some(FalloDotnet::SinFrameworkNet8),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests_fallo_dotnet {
    use super::*;

    #[test]
    fn sin_hostfxr_se_clasifica() {
        let e = ScriptError::SinHostfxr("CoreHostLibMissingFailure".into());
        assert_eq!(e.fallo_dotnet(), Some(FalloDotnet::SinHostfxr));
    }

    #[test]
    fn sin_framework_se_clasifica() {
        let e = ScriptError::SinFrameworkNet8("FrameworkMissingFailure".into());
        assert_eq!(e.fallo_dotnet(), Some(FalloDotnet::SinFrameworkNet8));
    }

    #[test]
    fn init_failed_no_se_clasifica() {
        let e = ScriptError::InitFailed("otra cosa".into());
        assert_eq!(e.fallo_dotnet(), None);
    }
}

#[cfg(test)]
mod tests_contacto_ffi {
    use super::*;

    #[test]
    fn layouts_del_contrato_de_contactos() {
        assert_eq!(std::mem::size_of::<ContactPointFfi>(), 32);
        assert_eq!(std::mem::size_of::<ContactInfoFfi>(), 300);
        assert_eq!(std::mem::offset_of!(ContactInfoFfi, points), 40);
        assert_eq!(std::mem::offset_of!(ContactInfoFfi, point_count), 296);
        assert_eq!(std::mem::offset_of!(ContactPointFfi, separation), 24);
        assert_eq!(std::mem::offset_of!(ContactPointFfi, impulse), 28);
    }
}

#[cfg(test)]
mod tests_generacion_instancias {
    use super::*;
    use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

    fn host_con(instancias: &[(i32, InstanceKey)]) -> ScriptHost {
        let mut host = ScriptHost::new();
        for (handle, key) in instancias {
            host.active_instances.insert(*handle, key.clone());
        }
        host
    }

    #[test]
    fn clave_distingue_generacion_y_ocurrencia() {
        let base = InstanceKey::new(1, 7, "Rotator", 0);
        assert_eq!(base, InstanceKey::new(1, 7, "Rotator", 0));
        assert_ne!(base, InstanceKey::new(2, 7, "Rotator", 0), "otra generación, otra instancia");
        assert_ne!(base, InstanceKey::new(1, 7, "Rotator", 1), "otra ocurrencia, otra instancia");
        assert_ne!(base, InstanceKey::new(1, 8, "Rotator", 0));
        assert_ne!(base, InstanceKey::new(1, 7, "Mover", 0));
        let conjunto: HashSet<InstanceKey> = [
            base.clone(),
            InstanceKey::new(1, 7, "Rotator", 0),
            InstanceKey::new(1, 7, "Rotator", 1),
        ]
        .into_iter()
        .collect();
        assert_eq!(conjunto.len(), 2, "Hash+Eq deduplican la misma clave");
    }

    #[test]
    fn destroy_stale_destruye_viejas_y_resella_supervivientes() {
        // Generación 1: entidad 7 (muere), entidad 9 superviviente
        // con dos ocurrencias de la misma clase. Generación 2 ya
        // creada: entidad 7 reutilizada por la escena nueva.
        let mut host = host_con(&[
            (10, InstanceKey::new(1, 7, "Rotator", 0)),
            (11, InstanceKey::new(1, 9, "Guardian", 0)),
            (12, InstanceKey::new(1, 9, "Guardian", 1)),
            (13, InstanceKey::new(2, 7, "Rotator", 0)),
        ]);
        let supervivientes: HashSet<u64> = [9].into_iter().collect();

        let destruidas = host.destroy_stale(2, &supervivientes);

        assert_eq!(destruidas, 1, "solo la de la entidad no superviviente");
        let mut claves = host.instance_keys();
        claves.sort_by_key(|(h, _)| *h);
        assert_eq!(
            claves,
            vec![
                (11, InstanceKey::new(2, 9, "Guardian", 0)),
                (12, InstanceKey::new(2, 9, "Guardian", 1)),
                (13, InstanceKey::new(2, 7, "Rotator", 0)),
            ],
            "supervivientes re-selladas a la generación 2, la nueva intacta"
        );
        // instance_entities sigue devolviendo (handle, entidad, clase).
        let mut entidades = host.instance_entities();
        entidades.sort();
        assert_eq!(
            entidades,
            vec![
                (11, 9, "Guardian".to_string()),
                (12, 9, "Guardian".to_string()),
                (13, 7, "Rotator".to_string()),
            ]
        );
        assert_eq!(host.entity_of_instance(11), Some(9));
        assert_eq!(host.entity_of_instance(10), None);
        // Segundo relevo a la misma generación: nada obsoleto.
        assert_eq!(host.destroy_stale(2, &supervivientes), 0);
        assert_eq!(host.active_instance_count(), 3);
    }

    #[test]
    fn destroy_all_sin_export_cae_al_bucle_y_vacia() {
        let mut host = host_con(&[
            (1, InstanceKey::new(1, 7, "Rotator", 0)),
            (2, InstanceKey::new(1, 8, "Mover", 0)),
        ]);
        assert!(host.destroy_all_instances_fn.is_none());
        host.destroy_all_instances();
        assert_eq!(host.active_instance_count(), 0);
    }

    static EX_ENTIDAD: AtomicU64 = AtomicU64::new(0);
    static EX_OCURRENCIA: AtomicU32 = AtomicU32::new(0);
    static EX_GENERACION: AtomicU64 = AtomicU64::new(0);
    static CLASICO_LLAMADAS: AtomicI32 = AtomicI32::new(0);
    static DESTROY_ALL_LLAMADAS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "system" fn fake_create_ex(
        entidad: u64,
        _clase: *const c_char,
        ocurrencia: u32,
        generacion: u64,
    ) -> i32 {
        EX_ENTIDAD.store(entidad, Ordering::SeqCst);
        EX_OCURRENCIA.store(ocurrencia, Ordering::SeqCst);
        EX_GENERACION.store(generacion, Ordering::SeqCst);
        42
    }

    unsafe extern "system" fn fake_create_clasico(_entidad: u64, _clase: *const c_char) -> i32 {
        CLASICO_LLAMADAS.fetch_add(1, Ordering::SeqCst);
        43
    }

    static CLASICO_FALLBACK_LLAMADAS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "system" fn fake_create_clasico_fallback(
        _entidad: u64,
        _clase: *const c_char,
    ) -> i32 {
        CLASICO_FALLBACK_LLAMADAS.fetch_add(1, Ordering::SeqCst);
        43
    }

    unsafe extern "system" fn fake_destroy_all() -> i32 {
        DESTROY_ALL_LLAMADAS.fetch_add(1, Ordering::SeqCst);
        0
    }

    #[test]
    fn create_ex_usa_el_export_y_destroy_all_la_llamada_en_bloque() {
        let mut host = ScriptHost::new();
        host.create_instance_ex_fn = Some(fake_create_ex);
        host.create_instance_fn = Some(fake_create_clasico);
        host.destroy_all_instances_fn = Some(fake_destroy_all);

        let handle = host
            .create_instance_ex(InstanceKey::new(5, 7, "Rotator", 2))
            .expect("el export Ex crea");
        assert_eq!(handle, 42);
        assert_eq!(EX_ENTIDAD.load(Ordering::SeqCst), 7);
        assert_eq!(EX_OCURRENCIA.load(Ordering::SeqCst), 2);
        assert_eq!(EX_GENERACION.load(Ordering::SeqCst), 5);
        assert_eq!(CLASICO_LLAMADAS.load(Ordering::SeqCst), 0, "con Ex no se toca el clásico");
        assert_eq!(
            host.instance_keys(),
            vec![(42, InstanceKey::new(5, 7, "Rotator", 2))]
        );

        host.destroy_all_instances();
        assert_eq!(DESTROY_ALL_LLAMADAS.load(Ordering::SeqCst), 1, "una sola llamada en bloque");
        assert_eq!(host.active_instance_count(), 0, "registro vaciado en bloque");
    }

    #[test]
    fn create_sin_export_ex_cae_al_clasico_y_registra_la_clave() {
        let mut host = ScriptHost::new();
        host.create_instance_fn = Some(fake_create_clasico_fallback);
        let antes = CLASICO_FALLBACK_LLAMADAS.load(Ordering::SeqCst);

        let handle = host
            .create_instance_ex(InstanceKey::new(3, 9, "Mover", 1))
            .expect("fallback clásico");
        assert_eq!(handle, 43);
        assert_eq!(CLASICO_FALLBACK_LLAMADAS.load(Ordering::SeqCst), antes + 1);
        assert_eq!(
            host.instance_keys(),
            vec![(43, InstanceKey::new(3, 9, "Mover", 1))],
            "la identidad completa vive en el host aunque cree el clásico"
        );

        // La vía clásica sella la generación vigente (3, sincronizada
        // por el create_ex anterior) y la siguiente ocurrencia libre.
        let handle = host.create_instance(9, "Mover").expect("vía clásica");
        assert_eq!(
            host.instance_keys()
                .into_iter()
                .find(|(h, _)| *h == handle)
                .map(|(_, k)| k),
            Some(InstanceKey::new(3, 9, "Mover", 2))
        );
    }

    #[test]
    fn asignador_spawn_ocurrencias_declaradas_y_generacion_vigente() {
        // Clon con la misma clase dos veces: la primera asignación
        // da ocurrencia 0, registrada esa, la segunda da la 1; sin
        // ocurrencias declaradas libres no se inventa ninguna.
        let mut host = ScriptHost::new();
        host.sync_generation(5);
        let clave0 = host
            .asignar_clave_spawn(7, "Rotator", &[0, 1])
            .expect("primera ocurrencia declarada");
        assert_eq!(clave0, InstanceKey::new(5, 7, "Rotator", 0));
        host.active_instances.insert(1, clave0);
        // Nombre completo y corto son la misma clase a estos efectos.
        let clave1 = host
            .asignar_clave_spawn(7, "Ns.Rotator", &[0, 1])
            .expect("segunda ocurrencia declarada");
        assert_eq!(clave1, InstanceKey::new(5, 7, "Ns.Rotator", 1));
        host.active_instances.insert(2, clave1);
        assert_eq!(
            host.asignar_clave_spawn(7, "Rotator", &[0, 1]),
            None,
            "cola duplicada: ninguna ocurrencia declarada libre"
        );
        // Otra entidad sí tiene su ocurrencia 0 libre.
        assert_eq!(
            host.asignar_clave_spawn(8, "Rotator", &[0]),
            Some(InstanceKey::new(5, 8, "Rotator", 0))
        );
        // La generación nunca retrocede al sincronizar.
        assert_eq!(host.sync_generation(2), 5);
    }

    static PURGE_RC: AtomicI32 = AtomicI32::new(0);
    static ALIVE: AtomicI32 = AtomicI32::new(0);

    unsafe extern "system" fn fake_purge(_gen: u64, _csv: *const c_char) -> i32 {
        PURGE_RC.load(Ordering::SeqCst)
    }

    unsafe extern "system" fn fake_alive(_handle: i32) -> i32 {
        ALIVE.load(Ordering::SeqCst)
    }

    unsafe extern "system" fn fake_destroy_all_falla() -> i32 {
        -1
    }

    #[test]
    fn destroy_transaccional_no_olvida_lo_no_confirmado() {
        // Purga que falla y C# confirma vivas: el registro conserva.
        let mut host = host_con(&[
            (10, InstanceKey::new(1, 7, "Rotator", 0)),
            (11, InstanceKey::new(1, 9, "Guardian", 0)),
        ]);
        host.purge_generation_fn = Some(fake_purge);
        host.instance_alive_fn = Some(fake_alive);
        PURGE_RC.store(-1, Ordering::SeqCst);
        ALIVE.store(1, Ordering::SeqCst);
        let supervivientes: HashSet<u64> = [9].into_iter().collect();
        assert_eq!(host.destroy_stale(2, &supervivientes), 0, "nada confirmado muerto");
        assert_eq!(host.active_instance_count(), 2, "lo vivo no se olvida");
        // La obsoleta no se re-sella (sigue para el próximo relevo);
        // la superviviente sí.
        let mut claves = host.instance_keys();
        claves.sort_by_key(|(h, _)| *h);
        assert_eq!(
            claves,
            vec![
                (10, InstanceKey::new(1, 7, "Rotator", 0)),
                (11, InstanceKey::new(2, 9, "Guardian", 0)),
            ]
        );
        // C# confirma muerta aunque el rc sea de error: se olvida.
        ALIVE.store(0, Ordering::SeqCst);
        assert_eq!(host.destroy_stale(2, &supervivientes), 1);
        assert_eq!(host.active_instance_count(), 1);

        // DestroyAll con error y sin export de confirmación: conserva.
        let mut host = host_con(&[(1, InstanceKey::new(1, 7, "Rotator", 0))]);
        host.destroy_all_instances_fn = Some(fake_destroy_all_falla);
        host.destroy_all_instances();
        assert_eq!(host.active_instance_count(), 1, "sin confirmación ni éxito, no se vacía");
        // Con confirmación de muerte, sí.
        host.instance_alive_fn = Some(fake_alive);
        ALIVE.store(0, Ordering::SeqCst);
        host.destroy_all_instances();
        assert_eq!(host.active_instance_count(), 0);
    }

    static RESET_ESTATICOS_LLAMADAS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "system" fn fake_reset_user_statics() -> i32 {
        RESET_ESTATICOS_LLAMADAS.fetch_add(1, Ordering::SeqCst);
        17
    }

    #[test]
    fn reset_user_statics_usa_el_export_y_sin_export_es_none() {
        // Sin export (fachada antigua): None declarado, no un falso 0.
        let mut host = ScriptHost::new();
        assert_eq!(host.reset_user_statics(), None);
        assert_eq!(host.domain_reload_probe(), None);
        assert_eq!(host.serialized_object_probe(), None);
        // Con export: una llamada y el conteo de campos de la fachada.
        host.reset_user_statics_fn = Some(fake_reset_user_statics);
        let antes = RESET_ESTATICOS_LLAMADAS.load(Ordering::SeqCst);
        assert_eq!(host.reset_user_statics(), Some(17));
        assert_eq!(RESET_ESTATICOS_LLAMADAS.load(Ordering::SeqCst), antes + 1);
    }

    #[test]
    fn create_sin_host_inicializado_falla_sin_registrar() {
        let mut host = ScriptHost::new();
        assert!(host
            .create_instance_ex(InstanceKey::new(1, 7, "Rotator", 0))
            .is_err());
        assert_eq!(host.active_instance_count(), 0);
    }
}
