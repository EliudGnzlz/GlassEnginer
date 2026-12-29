use std::ffi::{c_char, CStr};

pub use glass_core::TransformFfi;
use glass_core::globals::{
    GlobalRegistry, GraphGlobalsBlock, GLOBAL_STATUS_INVALID_NAME, GLOBAL_STATUS_OK,
};
use glass_core::shader_graph::INTERACTION_GLOBALS_INACTIVE;

// Compile-time sanity check for memory alignment and size
const _: () = {
    assert!(std::mem::size_of::<TransformFfi>() == 40);
    assert!(std::mem::align_of::<TransformFfi>() == 4);
};

pub const BRIDGE_OK: i32 = 0;
pub const BRIDGE_ERR_NOT_FOUND: i32 = -1;
pub const BRIDGE_ERR_NULL_PTR: i32 = -2;
pub const BRIDGE_ERR_BUFFER_TOO_SMALL: i32 = -3;
pub const BRIDGE_ERR_BRIDGE: i32 = -4;

/// Lee una string de entrada (ptr, len) como UTF-8 validado.
///
/// # Safety
/// `ptr` debe ser no nulo y apuntar a `len` bytes legibles.
unsafe fn leer_str_entrada(ptr: *const c_char, len: usize) -> Result<String, String> {
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len) };
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("cadena de entrada no es UTF-8 valido: {e}"))
}

/// Handle empaquetado del material compartido efectivo del rango, o 0.
#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn material_get_shared(entity_id: u64, range: u32) -> i32 {
    std::panic::catch_unwind(|| crate::bridge::material_shared_handle(entity_id, range).unwrap_or(0) as i32)
        .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Handle empaquetado de la instancia del rango (creandola si hace falta), o 0.
#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn material_get_instance(entity_id: u64, range: u32) -> i32 {
    std::panic::catch_unwind(|| crate::bridge::material_instance_handle(entity_id, range).unwrap_or(0) as i32)
        .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Nombre del material compartido del handle (negociacion en dos pasos).
#[no_mangle]
/// # Safety
/// `out` debe ser null (consulta de tamano) o apuntar a `cap` bytes escribibles.
pub unsafe extern "C" fn material_get_shared_name(handle: u32, out: *mut c_char, cap: usize) -> i32 {
    let out_addr = out as usize;
    std::panic::catch_unwind(move || {
        if handle == 0 {
            return BRIDGE_ERR_NOT_FOUND;
        }
        match crate::bridge::material_shared_name(handle) {
            Some(n) => unsafe { copy_str_to_buf(&n, out_addr as *mut c_char, cap) },
            None => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// JSON completo del material del handle (negociacion en dos pasos).
#[no_mangle]
/// # Safety
/// `out` debe ser null (consulta de tamano) o apuntar a `cap` bytes escribibles.
pub unsafe extern "C" fn material_get_json(handle: u32, out: *mut c_char, cap: usize) -> i32 {
    let out_addr = out as usize;
    std::panic::catch_unwind(move || {
        if handle == 0 {
            return BRIDGE_ERR_NOT_FOUND;
        }
        match crate::bridge::material_get_json(handle) {
            Some(j) => unsafe { copy_str_to_buf(&j, out_addr as *mut c_char, cap) },
            None => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Asigna por nombre el material compartido del rango.
#[no_mangle]
/// # Safety
/// `ptr` debe ser null o apuntar a `len` bytes legibles durante la llamada.
pub unsafe extern "C" fn material_set_shared(entity_id: u64, range: u32, ptr: *const c_char, len: usize) -> i32 {
    let addr = ptr as usize;
    std::panic::catch_unwind(move || {
        if addr == 0 {
            return BRIDGE_ERR_NULL_PTR;
        }
        let nombre = match unsafe { leer_str_entrada(addr as *const c_char, len) } {
            Ok(s) => s,
            Err(e) => {
                crate::bridge::material_set_ffi_error(e);
                return BRIDGE_ERR_NOT_FOUND;
            }
        };
        match crate::bridge::material_set_shared(entity_id, range, &nombre) {
            Ok(()) => BRIDGE_OK,
            Err(_) => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Fusiona un JSON parcial sobre el material del handle.
#[no_mangle]
/// # Safety
/// `ptr` debe ser null o apuntar a `len` bytes legibles durante la llamada.
pub unsafe extern "C" fn material_set_json(handle: u32, ptr: *const c_char, len: usize) -> i32 {
    let addr = ptr as usize;
    std::panic::catch_unwind(move || {
        if addr == 0 {
            return BRIDGE_ERR_NULL_PTR;
        }
        let json = match unsafe { leer_str_entrada(addr as *const c_char, len) } {
            Ok(s) => s,
            Err(e) => {
                crate::bridge::material_set_ffi_error(e);
                return BRIDGE_ERR_NOT_FOUND;
            }
        };
        if handle == 0 {
            crate::bridge::material_set_ffi_error("handle de material invalido (0)".to_string());
            return BRIDGE_ERR_NOT_FOUND;
        }
        match crate::bridge::material_set_json(handle, &json) {
            Ok(()) => BRIDGE_OK,
            Err(_) => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Libera la instancia de material del handle.
#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn material_release_instance(handle: u32) -> i32 {
    std::panic::catch_unwind(|| {
        if handle != 0 && crate::bridge::material_release_instance(handle) {
            BRIDGE_OK
        } else {
            BRIDGE_ERR_NOT_FOUND
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Numero de rangos de material de la entidad (0 sin mesh).
#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn material_range_count(entity_id: u64) -> i32 {
    std::panic::catch_unwind(|| crate::bridge::material_range_count(entity_id).min(i32::MAX as u32) as i32)
        .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Ultimo error del puente de materiales ("" si no hay).
#[no_mangle]
/// # Safety
/// `out` debe ser null (consulta de tamano) o apuntar a `cap` bytes escribibles.
pub unsafe extern "C" fn material_last_error(out: *mut c_char, cap: usize) -> i32 {
    let out_addr = out as usize;
    std::panic::catch_unwind(move || {
        let e = crate::bridge::material_last_error();
        unsafe { copy_str_to_buf(&e, out_addr as *mut c_char, cap) }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Handle del material compartido por nombre de activo, o 0.
#[no_mangle]
/// # Safety
/// `ptr` debe ser null o apuntar a `len` bytes legibles durante la llamada.
pub unsafe extern "C" fn material_get_by_name(ptr: *const c_char, len: usize) -> i32 {
    let addr = ptr as usize;
    std::panic::catch_unwind(move || {
        if addr == 0 {
            return 0;
        }
        let nombre = match unsafe { leer_str_entrada(addr as *const c_char, len) } {
            Ok(s) => s,
            Err(e) => {
                crate::bridge::material_set_ffi_error(e);
                return 0;
            }
        };
        crate::bridge::material_by_name_handle(&nombre).unwrap_or(0) as i32
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}


/// Colores por vértice de la malla de una entidad (`Mesh.colors32`):
/// `count` colores RGBA f32 seguidos en `ptr`; `shared` != 0 = malla
/// compartida (tiñe el modelo), 0 = instancia (solo esta entidad).
#[no_mangle]
/// # Safety
/// `ptr` debe apuntar a `count * 4` f32 legibles durante la llamada.
pub unsafe extern "C" fn mesh_set_vertex_colors(
    entity_id: u64,
    shared: i32,
    ptr: *const f32,
    count: usize,
) -> i32 {
    let addr = ptr as usize;
    std::panic::catch_unwind(move || {
        if addr == 0 && count > 0 {
            return BRIDGE_ERR_NULL_PTR;
        }
        if count > 16_000_000 {
            return BRIDGE_ERR_NOT_FOUND;
        }
        let floats: &[f32] = if count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(addr as *const f32, count * 4) }
        };
        let colors: Vec<[f32; 4]> = floats
            .as_chunks::<4>().0.iter()
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        match crate::bridge::mesh_set_vertex_colors(entity_id, shared != 0, &colors) {
            Ok(()) => BRIDGE_OK,
            Err(_) => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Vértices de la malla que dibuja la entidad (0 si no hay o no cargó).
#[no_mangle]
/// # Safety
/// No dereferencia punteros.
pub unsafe extern "C" fn mesh_vertex_count(entity_id: u64) -> i32 {
    std::panic::catch_unwind(|| crate::bridge::mesh_vertex_count(entity_id) as i32)
        .unwrap_or(BRIDGE_ERR_BRIDGE)
}

/// Color de MaterialPropertyBlock: `has = 0` limpia el bloque de ese
/// indice (-1 = todo el renderer); con `has != 0` fija RGBA.
#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn material_set_property_color(
    entity_id: u64,
    range: i32,
    has: i32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    std::panic::catch_unwind(|| {
        let color = (has != 0).then_some([r, g, b, a]);
        match crate::bridge::material_set_property_color(entity_id, range, color) {
            Ok(()) => BRIDGE_OK,
            Err(_) => BRIDGE_ERR_NOT_FOUND,
        }
    })
    .unwrap_or(BRIDGE_ERR_BRIDGE)
}

#[cfg(test)]
mod material_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard};

    static MATERIAL_FFI_LOCK: Mutex<()> = Mutex::new(());

    type ColoresRecibidos =
        std::sync::Arc<Mutex<Vec<(u64, i32, Option<[f32; 4]>)>>>;

    struct FakeMaterialBridge {
        jsons: Mutex<HashMap<u32, String>>,
        last_error: Mutex<String>,
        handle: u32,
        property_colors: ColoresRecibidos,
    }

    impl crate::bridge::MaterialBridge for FakeMaterialBridge {
        fn material_shared_handle(&self, entity_id: u64, range: u32) -> Option<u32> {
            (entity_id == 1 && range == 0).then_some(self.handle)
        }
        fn material_get_json(&self, handle: u32) -> Option<String> {
            self.jsons.lock().ok()?.get(&handle).cloned()
        }
        fn material_set_json(&self, handle: u32, json: &str) -> Result<(), String> {
            let r = if handle != self.handle {
                Err("handle obsoleto".to_string())
            } else if !json.trim_start().starts_with('{') {
                Err("json invalido".to_string())
            } else {
                self.jsons.lock().map_err(|e| e.to_string())?.insert(handle, json.to_string());
                Ok(())
            };
            if let (Err(e), Ok(mut le)) = (&r, self.last_error.lock()) {
                *le = e.clone();
            }
            r
        }
        fn material_last_error(&self) -> String {
            self.last_error.lock().map(|e| e.clone()).unwrap_or_default()
        }
        fn material_set_property_color(
            &self,
            entity_id: u64,
            range: i32,
            color: Option<[f32; 4]>,
        ) -> Result<(), String> {
            self.property_colors
                .lock()
                .map_err(|e| e.to_string())?
                .push((entity_id, range, color));
            Ok(())
        }
    }

    fn handle_fijo() -> u32 {
        crate::bridge::empaquetar_handle(1, 1)
    }

    fn install_fake_material() -> MutexGuard<'static, ()> {
        let guard = MATERIAL_FFI_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut m = HashMap::new();
        m.insert(handle_fijo(), "{\"albedo\":[1,1,1,1]}".to_string());
        crate::bridge::register_material_bridge(Box::new(FakeMaterialBridge {
            jsons: Mutex::new(m),
            last_error: Mutex::new(String::new()),
            handle: handle_fijo(),
            property_colors: std::sync::Arc::new(Mutex::new(Vec::new())),
        }));
        guard
    }

    #[test]
    fn mesh_colors32_llega_al_puente_con_instancia_y_compartida() {
        let _g = MATERIAL_FFI_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        // El fake comparte el Arc para leer lo recibido tras registrar.
        let ultimo = std::sync::Arc::new(Mutex::new(None));
        type UltimoMeshColors = std::sync::Arc<Mutex<Option<(u64, bool, Vec<[f32; 4]>)>>>;
        struct FakeArc(UltimoMeshColors);
        impl crate::bridge::MeshBridge for FakeArc {
            fn mesh_set_vertex_colors(
                &self,
                entity_id: u64,
                shared: bool,
                colors: &[[f32; 4]],
            ) -> Result<(), String> {
                *self.0.lock().map_err(|e| e.to_string())? =
                    Some((entity_id, shared, colors.to_vec()));
                Ok(())
            }
            fn mesh_vertex_count(&self, _entity_id: u64) -> u32 {
                4
            }
        }
        crate::bridge::register_mesh_bridge(Box::new(FakeArc(ultimo.clone())));
        let rojo = [1.0f32, 0.0, 0.0, 0.925];
        let rgba: Vec<f32> = rojo.repeat(4);
        let r = unsafe { mesh_set_vertex_colors(77, 0, rgba.as_ptr(), 4) };
        assert_eq!(r, BRIDGE_OK);
        assert_eq!(unsafe { mesh_vertex_count(77) }, 4);
        let recibido = ultimo.lock().unwrap().clone().unwrap();
        assert_eq!(recibido.0, 77);
        assert!(!recibido.1);
        assert_eq!(recibido.2, vec![rojo; 4]);
        // Puntero nulo con colores: error, no crash.
        let r = unsafe { mesh_set_vertex_colors(77, 1, std::ptr::null(), 4) };
        assert_eq!(r, BRIDGE_ERR_NULL_PTR);
        crate::bridge::register_mesh_bridge(Box::new(crate::bridge::NullMeshBridge));
    }

    #[test]
    fn property_block_color_llega_al_puente_y_limpia() {
        let _g = MATERIAL_FFI_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let recibidos = std::sync::Arc::new(Mutex::new(Vec::new()));
        crate::bridge::register_material_bridge(Box::new(FakeMaterialBridge {
            jsons: Mutex::new(HashMap::new()),
            last_error: Mutex::new(String::new()),
            handle: handle_fijo(),
            property_colors: recibidos.clone(),
        }));
        assert_eq!(
            unsafe { material_set_property_color(7, -1, 1, 1.0, 0.0, 0.0, 1.0) },
            BRIDGE_OK
        );
        assert_eq!(
            unsafe { material_set_property_color(7, 2, 1, 0.0, 1.0, 0.0, 0.5) },
            BRIDGE_OK
        );
        assert_eq!(
            unsafe { material_set_property_color(7, -1, 0, 0.0, 0.0, 0.0, 0.0) },
            BRIDGE_OK
        );
        assert_eq!(
            *recibidos.lock().unwrap(),
            vec![
                (7, -1, Some([1.0, 0.0, 0.0, 1.0])),
                (7, 2, Some([0.0, 1.0, 0.0, 0.5])),
                (7, -1, None),
            ]
        );
        restore_material();
    }

    fn restore_material() {
        crate::bridge::register_material_bridge(Box::new(crate::bridge::NullMaterialBridge));
    }

    #[test]
    fn material_get_json_negocia_el_tamano_del_buffer() {
        let _g = install_fake_material();
        let h = handle_fijo();
        let esperado = "{\"albedo\":[1,1,1,1]}";
        let n = unsafe { material_get_json(h, std::ptr::null_mut(), 0) };
        assert_eq!(n, esperado.len() as i32);
        let mut chico = vec![0 as c_char; 4];
        let r = unsafe { material_get_json(h, chico.as_mut_ptr(), chico.len()) };
        assert_eq!(r, BRIDGE_ERR_BUFFER_TOO_SMALL);
        let mut exacto = vec![0 as c_char; esperado.len() + 1];
        let r = unsafe { material_get_json(h, exacto.as_mut_ptr(), exacto.len()) };
        assert_eq!(r, esperado.len() as i32);
        let s = unsafe { CStr::from_ptr(exacto.as_ptr()) }.to_str().unwrap();
        assert_eq!(s, esperado);
        restore_material();
    }

    #[test]
    fn material_set_json_con_utf8_invalido_falla_y_deja_error() {
        let _g = install_fake_material();
        let bytes: [u8; 3] = [0xff, 0xfe, 0xfd];
        let r = unsafe { material_set_json(handle_fijo(), bytes.as_ptr() as *const c_char, bytes.len()) };
        assert_eq!(r, BRIDGE_ERR_NOT_FOUND);
        let n = unsafe { material_last_error(std::ptr::null_mut(), 0) };
        assert!(n > 0);
        restore_material();
    }

    #[test]
    fn material_get_json_con_handle_cero_no_encuentra() {
        let _g = install_fake_material();
        let h = unsafe { material_get_shared(99, 0) };
        assert_eq!(h, 0);
        let r = unsafe { material_get_json(h as u32, std::ptr::null_mut(), 0) };
        assert_eq!(r, BRIDGE_ERR_NOT_FOUND);
        restore_material();
    }
}


/// Copia `text` en el buffer C de `cap` bytes **incluyendo el terminador NUL**.
///
/// Devuelve la longitud escrita sin el NUL, o un código de error negativo. El
/// caso `cap == 0` no es un error: significa "sólo dime cuánto necesito", lo que
/// permite a C# dimensionar el buffer sin adivinar. Por eso `cap == 0` se
/// comprueba **antes** que el puntero nulo: en modo consulta el llamante pasa
/// legítimamente `NULL`, y responderle `BRIDGE_ERR_NULL_PTR` le dejaría sin
/// forma de calcular el tamaño.
unsafe fn copy_str_to_buf(text: &str, out: *mut c_char, cap: usize) -> i32 {
    let bytes = text.as_bytes();
    if cap == 0 {
        return bytes.len() as i32;
    }
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let needed = bytes.len() + 1; // + NUL
    if cap < needed {
        return BRIDGE_ERR_BUFFER_TOO_SMALL;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    bytes.len() as i32
}

/// Native callback invoked by C# to query an entity's transform.
/// # Safety
/// `out` debe ser null o apuntar a memoria válida y escribible
/// para un `TransformFfi` durante la llamada (la función comprueba el null).
pub unsafe extern "C" fn get_transform(entity_id: u64, out: *mut TransformFfi) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    match crate::bridge::read_entity_transform(entity_id) {
        Some(t) => {
            unsafe { *out = t };
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Native callback invoked by C# to mutate an entity's transform.
/// # Safety
/// `input` debe ser null o apuntar a un `TransformFfi` válido y
/// legible durante la llamada (la función comprueba el null).
pub unsafe extern "C" fn set_transform(entity_id: u64, input: *const TransformFfi) -> i32 {
    if input.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let transform = unsafe { *input };
    if crate::bridge::write_entity_transform(entity_id, transform) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Padre de la entidad (F-Dungeon): 0 = raíz o entidad inexistente
/// (los ids de entidad nunca son 0).
pub extern "C" fn get_parent(entity_id: u64) -> u64 {
    crate::bridge::read_entity_parent(entity_id).unwrap_or(0)
}

/// Número de hijos directos de la entidad (F-Dungeon).
pub extern "C" fn get_child_count(entity_id: u64) -> i32 {
    crate::bridge::read_entity_child_count(entity_id) as i32
}

/// Id del hijo `index` de la entidad (F-Dungeon); 0 si no existe.
pub extern "C" fn get_child(entity_id: u64, index: u32) -> u64 {
    crate::bridge::read_entity_child(entity_id, index as usize).unwrap_or(0)
}

/// Nombre real de la entidad (F-Dungeon), con el patrón de búfer
/// de la casa (consulta de tamaño con cap 0 o puntero nulo).
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para `cap` bytes.
pub unsafe extern "C" fn get_entity_name(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    match crate::bridge::read_entity_name(entity_id) {
        Some(name) => unsafe { copy_str_to_buf(&name, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Reparenta la entidad (F-Dungeon): `parent_id` 0 = raíz.
/// # Safety
/// Sin punteros: solo ids.
pub extern "C" fn set_parent(entity_id: u64, parent_id: u64) -> i32 {
    let parent = if parent_id == 0 { None } else { Some(parent_id) };
    if crate::bridge::write_entity_parent(entity_id, parent) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Transform de MUNDO de la entidad (F-Dungeon).
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para un
/// `TransformFfi` (la función comprueba el null).
pub unsafe extern "C" fn get_world_transform(entity_id: u64, out: *mut TransformFfi) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    match crate::bridge::read_entity_world_transform(entity_id) {
        Some(t) => {
            unsafe { *out = t };
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Escribe posición y rotación en espacio de MUNDO (F-Dungeon); la
/// escala local no se toca (la escena convierte a local).
/// # Safety
/// `input` debe ser null o apuntar a un `TransformFfi` válido (la
/// función comprueba el null); solo se leen position y rotation.
pub unsafe extern "C" fn set_world_transform(entity_id: u64, input: *const TransformFfi) -> i32 {
    if input.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let transform = unsafe { *input };
    if crate::bridge::write_entity_world_transform(
        entity_id,
        transform.position,
        transform.rotation,
    ) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Exporta el lote COMPLETO de transforms en un solo cruce FFI.
///
/// `ids` y `data` son arrays paralelos cuyo tamaño en elementos es
/// `cap`. Se sigue el patrón de consulta de la casa (igual que
/// `copy_str_to_buf`):
///   * Si `cap == 0` o cualquiera de los dos punteros es nulo → modo
///     consulta: se devuelve N (total de entidades con transform)
///     SIN tocar los buffers. Un puntero nulo en consulta NUNCA es
///     error.
///   * Si no → se copian `min(cap, N)` pares y se devuelve N, para
///     que C# pueda comparar N con su capacidad y reintentar con un
///     buffer mayor.
/// # Safety
/// `ids` y `data` deben ser null (modo consulta de tamaño) o
/// apuntar a memoria válida y escribible para al menos `cap`
/// elementos cada uno durante la llamada.
pub unsafe extern "C" fn get_transforms_batch(
    ids: *mut u64,
    data: *mut TransformFfi,
    cap: usize,
) -> i32 {
    let lote = crate::bridge::read_all_transforms();
    let total = lote.len();

    // Modo consulta: sólo se informa del tamaño necesario.
    if ids.is_null() || data.is_null() || cap == 0 {
        return total as i32;
    }

    // Copia parcial acotada por la capacidad del llamante.
    let a_copiar = total.min(cap);
    for (i, (id, transform)) in lote.iter().take(a_copiar).enumerate() {
        unsafe {
            *ids.add(i) = *id;
            *data.add(i) = *transform;
        }
    }

    total as i32
}

/// Aplica un lote de transforms venido de C# en un solo cruce FFI.
///
/// `ids` y `data` son arrays paralelos de `count` elementos.
/// `count == 0` es una llamada vacía legítima (devuelve 0); un
/// puntero nulo con `count > 0` es fallo de contrato y devuelve
/// `BRIDGE_ERR_NULL_PTR`. Devuelve cuántos pares se aplicaron: un
/// id desconocido o muerto no aborta el resto del lote.
/// # Safety
/// `ids` y `data` son arrays paralelos: con `count > 0` deben
/// apuntar a memoria válida y legible para `count` elementos cada
/// uno durante la llamada; con `count == 0` pueden ser null.
pub unsafe extern "C" fn set_transforms_batch(
    ids: *const u64,
    data: *const TransformFfi,
    count: usize,
) -> i32 {
    if count == 0 {
        return 0;
    }
    if ids.is_null() || data.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }

    let mut aplicados: i32 = 0;
    for i in 0..count {
        let (id, transform) = unsafe { (*ids.add(i), *data.add(i)) };
        if crate::bridge::write_entity_transform(id, transform) {
            aplicados += 1;
        }
    }

    aplicados
}

/// Native callback invoked by C# to pipe logs directly into Rust log subsystem.
/// # Safety
/// `msg` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn log_message(level: i32, msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    let s = unsafe { CStr::from_ptr(msg) };
    let text = s.to_string_lossy();
    match level {
        0 => log::trace!("[C#] {}", text),
        1 => log::debug!("[C#] {}", text),
        2 => log::info!("[C#] {}", text),
        3 => log::warn!("[C#] {}", text),
        // Nivel 5: error de script (Debug.LogError/excepción). Target
        // propio para que la Consola lo distinga del ERROR interno
        // del motor: solo este origen pausa con Error Pause (Unity).
        5 => log::error!(target: "glass_scripting::script", "[C#] {}", text),
        _ => log::error!("[C#] {}", text),
    }
}

use std::sync::Mutex;

/// Estado de input que la app publica cada frame y C# consulta con
/// `get_input`. El layout `#[repr(C)]` es un contrato con la estructura
/// espejo `InputData` de `managed/GlassEngine.Core/Interop/InputDelegates.cs`
/// (mismo orden y mismos tipos; el test `input_data_ffi_layout_es_el_contrato`
/// fija offsets y tamaño para que un cambio accidental rompa el test y no
/// el puente).
///
/// Los campos de ratón viajan en píxeles del *offscreen* de render (el
/// espacio del Canvas, origen arriba a la izquierda): la app convierte la
/// posición de ventana antes de publicar, así un script ve el ratón en el
/// mismo sistema en el que se resuelven los rectángulos de UI.
/// `mouse_left_down` / `mouse_left_up` son bordes: valen 1 solo en el
/// frame de la pulsación / liberación; `mouse_left_held` vale 1 mientras
/// el botón izquierdo permanece pulsado.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct InputDataFfi {
    pub move_x: f32, // -1.0 (A) .. +1.0 (D)
    pub move_z: f32, // -1.0 (S) .. +1.0 (W)
    pub jump: u8,
    pub run: u8,
    // Tecla V (cambio de cámara en Plat3D). Ocupa el byte de RELLENO de
    // alineación que ya existía entre `run` y `mouse_x`: el tamaño del
    // struct (24) y todos los offsets previos quedan intactos, y el
    // prefijo heredado de 12 bytes lo incluye sin desbordar nada (en un
    // managed viejo ese byte es su propio relleno y lo ignora).
    pub camera: u8,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_left_held: u8,
    pub mouse_left_down: u8,
    pub mouse_left_up: u8,
    // Input v2 (ejes configurables): campos AÑADIDOS al final; el
    // prefijo de 24 bytes queda intacto y un managed viejo sigue
    // leyendo su parte (el mecanismo LEGACY_INPUT_DATA_LEN manda).
    /// Nº de ejes válidos en los arrays (0..=32).
    pub axis_count: u32,
    /// Valor suavizado por índice de eje.
    pub axes: [f32; 32],
    /// Valor crudo (sin suavizar) por índice de eje.
    pub axes_raw: [f32; 32],
    /// Bit i = el botón del eje i está pulsado.
    pub buttons: u32,
    /// Bit i = el botón del eje i se pulsó ESTE frame.
    pub buttons_down: u32,
    /// Bit i = el botón del eje i se soltó ESTE frame.
    pub buttons_up: u32,
    // Input v3 (append-only tras buttons_up): delta de ratón/rueda,
    // botones con bordes y máscaras de teclas. Offsets fijados por
    // contrato (ver test de layout).
    pub mouse_delta_x: f32,
    pub mouse_delta_y: f32,
    pub mouse_scroll_x: f32,
    pub mouse_scroll_y: f32,
    pub mouse_buttons: u32,
    pub mouse_buttons_down: u32,
    pub mouse_buttons_up: u32,
    // 4 bytes de relleno implícito hasta keys_held (offset 328)
    pub keys_held: [u64; 2],
    pub keys_down: [u64; 2],
    pub keys_up: [u64; 2],
}

static GLOBAL_INPUT: Mutex<InputDataFfi> = Mutex::new(InputDataFfi {
    move_x: 0.0,
    move_z: 0.0,
    jump: 0,
    run: 0,
    camera: 0,
    mouse_x: 0.0,
    mouse_y: 0.0,
    mouse_left_held: 0,
    mouse_left_down: 0,
    mouse_left_up: 0,
    axis_count: 0,
    axes: [0.0; 32],
    axes_raw: [0.0; 32],
    buttons: 0,
    buttons_down: 0,
    buttons_up: 0,
    mouse_delta_x: 0.0,
    mouse_delta_y: 0.0,
    mouse_scroll_x: 0.0,
    mouse_scroll_y: 0.0,
    mouse_buttons: 0,
    mouse_buttons_down: 0,
    mouse_buttons_up: 0,
    keys_held: [0; 2],
    keys_down: [0; 2],
    keys_up: [0; 2],
});

pub fn set_input_state(input: InputDataFfi) {
    if let Ok(mut g) = GLOBAL_INPUT.lock() {
        *g = input;
    }
}

pub fn get_input_state() -> InputDataFfi {
    GLOBAL_INPUT.lock().map(|g| *g).unwrap_or_default()
}

/// Tamaño del `InputData` de C# anterior al bloque de input de ratón:
/// `move_x`, `move_z`, `jump`, `run` y el relleno de alineación. Es un
/// prefijo EXACTO del layout actual (mismos offsets 0/4/8/9), así que un
/// ensamblado managed viejo puede seguir leyendo ejes y botones si solo
/// se le escriben estos bytes.
pub const LEGACY_INPUT_DATA_LEN: usize = 12;

/// El host lo activa cuando el ensamblado managed cargado es anterior al
/// contrato de input con ratón (marcador: no exporta `InvokeButtonClick`,
/// que entró en el mismo bloque que los campos de ratón de `InputData`).
/// Escribir los 24 bytes actuales en el buffer de 12 que reserva un C#
/// viejo desborda su pila y corrompe el frame gestionado: el binario de
/// juego puro lanzado sin argumentos moría así, con un segfault dentro
/// del código JIT al desreferenciar un puntero pisado por los propios
/// bytes del ratón (ver REGISTRO_FIX_SIN_ARGS.md).
static LEGACY_INPUT_LAYOUT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn set_legacy_input_layout(legacy: bool) {
    LEGACY_INPUT_LAYOUT.store(legacy, std::sync::atomic::Ordering::Relaxed);
}

/// Tamaño del `InputData` de C# anterior a ESTE bloque (input v2):
/// incluye ratón/ejes, pero no delta de ratón, rueda ni máscaras de teclas.
pub const V2_INPUT_DATA_LEN: usize = 296;

/// Activo cuando el managed exporta `InputV3Marker` (mismo bloque que los
/// campos nuevos). Por defecto es `false`: se escribe solo el prefijo v2
/// de 296 bytes, que es lo que reserva un managed sin el marcador.
static INPUT_V3_LAYOUT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn set_input_v3_layout(v3: bool) {
    INPUT_V3_LAYOUT.store(v3, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_legacy_input_layout() -> bool {
    LEGACY_INPUT_LAYOUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Cuántos bytes escribe `get_input` según la generación del managed.
fn input_write_len() -> usize {
    if LEGACY_INPUT_LAYOUT.load(std::sync::atomic::Ordering::Relaxed) {
        LEGACY_INPUT_DATA_LEN
    } else if !INPUT_V3_LAYOUT.load(std::sync::atomic::Ordering::Relaxed) {
        V2_INPUT_DATA_LEN
    } else {
        std::mem::size_of::<InputDataFfi>()
    }
}

/// # Safety
/// `out` debe ser null o apuntar a memoria válida y escribible
/// para un `InputDataFfi` durante la llamada (la función comprueba el null).
pub unsafe extern "C" fn get_input(out: *mut InputDataFfi) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let state = get_input_state();
    // No escribir nunca más bytes de los que el lado C# reserva para su
    // generación del struct: ver `LEGACY_INPUT_DATA_LEN`.
    unsafe {
        std::ptr::copy_nonoverlapping(
            &state as *const InputDataFfi as *const u8,
            out as *mut u8,
            input_write_len(),
        );
    }
    BRIDGE_OK
}

/// Nº de ejes de entrada configurados (Input v2). Lo consulta el
/// managed para construir su caché nombre → índice.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn input_axis_count() -> u32 {
    crate::input_axes::axis_defs().len() as u32
}

/// Escribe el nombre UTF-8 del eje `index` en `buf` (sin
/// terminador) y devuelve los bytes escritos; -1 si el índice
/// no existe o el buffer es nulo o no cabe.
#[no_mangle]
/// # Safety
/// `buf` debe ser null (consulta de tamaño) o apuntar a memoria
/// válida y escribible para `buf_len` bytes durante la llamada.
pub unsafe extern "C" fn input_axis_name(index: u32, buf: *mut u8, buf_len: i32) -> i32 {
    if buf.is_null() || buf_len <= 0 {
        return -1;
    }
    let defs = crate::input_axes::axis_defs();
    let Some(def) = defs.get(index as usize) else {
        return -1;
    };
    let bytes = def.name.as_bytes();
    if bytes.len() > buf_len as usize {
        return -1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    }
    bytes.len() as i32
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ScriptParamsFfi {
    pub move_speed: f32,
    pub jump_velocity: f32,
    pub auto_demo: u8,
}

static GLOBAL_SCRIPT_PARAMS: Mutex<ScriptParamsFfi> = Mutex::new(ScriptParamsFfi {
    move_speed: 3.8,
    jump_velocity: 7.2,
    auto_demo: 0,
});

pub fn set_script_params(params: ScriptParamsFfi) {
    if let Ok(mut g) = GLOBAL_SCRIPT_PARAMS.lock() {
        *g = params;
    }
}

pub fn get_script_params() -> ScriptParamsFfi {
    GLOBAL_SCRIPT_PARAMS.lock().map(|g| *g).unwrap_or(ScriptParamsFfi {
        move_speed: 3.8,
        jump_velocity: 7.2,
        auto_demo: 0,
    })
}

/// # Safety
/// `out` debe ser null o apuntar a memoria válida y escribible
/// para un `ScriptParamsFfi` durante la llamada (la función comprueba el null).
pub unsafe extern "C" fn get_script_params_ffi(out: *mut ScriptParamsFfi) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    unsafe { *out = get_script_params() };
    BRIDGE_OK
}

// ---------------------------------------------------------------------------
// Carga de escenas (SceneManager.LoadScene desde C#)
// ---------------------------------------------------------------------------

/// Encola la carga de una escena para el final del frame.
///
/// Devuelve `BRIDGE_OK` (0) si la petición quedó encolada, `BRIDGE_ERR_NOT_FOUND`
/// (-1) si la escena no existe o la ruta se sale de la raíz del proyecto, y
/// `BRIDGE_ERR_BRIDGE` (-4) si el motor rechazó la petición por otro motivo.
///
/// Igual que en Unity, el éxito **no** significa que la escena ya esté cargada:
/// sólo que se cargará cuando el frame termine. Para observar el resultado real,
/// consultar [`scene_active_name`] en frames posteriores.
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn scene_load(name: *const c_char) -> i32 {
    if name.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let requested = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE, // no es UTF-8 válido
    };
    match crate::bridge::request_scene_load(requested) {
        Ok(()) => BRIDGE_OK,
        Err(rejection) => {
            // El motivo se registra en el log del motor para que el editor lo
            // muestre; el código de retorno basta para que C# decida.
            log::warn!("[C#] SceneManager.LoadScene('{requested}') rechazado: {rejection}");
            match rejection {
                crate::bridge::SceneLoadRejection::NotFound(_) => BRIDGE_ERR_NOT_FOUND,
                crate::bridge::SceneLoadRejection::Invalid(_) => BRIDGE_ERR_BRIDGE,
                crate::bridge::SceneLoadRejection::Unavailable(_) => BRIDGE_ERR_BRIDGE,
            }
        }
    }
}

/// Escribe en `out` el nombre de la escena activa. Con `cap == 0` sólo informa
/// del tamaño necesario. Devuelve la longitud escrita, o un código negativo.
/// # Safety
/// `out` debe ser null (consulta de tamaño) o apuntar a memoria
/// válida y escribible para `cap` bytes durante la llamada.
pub unsafe extern "C" fn scene_active_name(out: *mut c_char, cap: usize) -> i32 {
    match crate::bridge::read_active_scene_name() {
        Some(name) => unsafe { copy_str_to_buf(&name, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Número de escenas descubiertas en el proyecto. `-1` si no hay puente.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn scene_count() -> i32 {
    let scenes = crate::bridge::read_available_scenes();
    if scenes.is_empty() {
        BRIDGE_ERR_NOT_FOUND
    } else {
        scenes.len() as i32
    }
}

// ---------------------------------------------------------------------------
// Aplicación (UnityEngine.Application desde C#, PS-1)
// ---------------------------------------------------------------------------
//
// La información del proyecto la registra el anfitrión en
// `crate::app_info` al abrir el proyecto; estas exportaciones la
// sirven a la fachada. Sin proyecto registrado devuelven
// `BRIDGE_ERR_NOT_FOUND` y la fachada cae a sus respaldos declarados.

/// Estado Play en vivo del motor: 1 si la simulación está en Play
/// (`Application.isPlaying`), 0 si no.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_is_playing() -> i32 {
    i32::from(crate::app_info::is_playing())
}

/// 1 si el anfitrión es el editor (`Application.isEditor` y la mitad
/// «Editor» de `Application.platform`), 0 si es el jugador.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_is_editor() -> i32 {
    i32::from(crate::app_info::is_editor_host())
}

/// 1 si el jugador tiene foco (`Application.isFocused`): ventana OS
/// enfocada y, en el editor, Game View al frente.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_is_focused() -> i32 {
    i32::from(crate::app_info::is_focused())
}

/// Escribe en `out` un campo de texto de la información del proyecto.
/// Claves: `productName`, `companyName`, `version`, `dataPath`,
/// `projectRoot`. Con `cap == 0` sólo informa del tamaño necesario.
/// Devuelve la longitud escrita, o un código negativo
/// (`BRIDGE_ERR_NOT_FOUND` si no hay proyecto o la clave no existe).
/// # Safety
/// `key` debe apuntar a una cadena C válida (terminada en nulo, en
/// UTF-8); `out` debe ser null (consulta de tamaño) o apuntar a
/// memoria válida y escribible para `cap` bytes durante la llamada.
pub unsafe extern "C" fn application_get_info(
    key: *const c_char,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    if key.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let key = match unsafe { CStr::from_ptr(key) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    let Some(info) = crate::app_info::application_info() else {
        return BRIDGE_ERR_NOT_FOUND;
    };
    let value = match key {
        "productName" => info.product_name.as_str(),
        "companyName" => info.company_name.as_str(),
        "version" => info.version.as_str(),
        "dataPath" => info.data_path.as_str(),
        "projectRoot" => info.project_root.as_str(),
        _ => return BRIDGE_ERR_NOT_FOUND,
    };
    unsafe { copy_str_to_buf(value, out, cap) }
}

/// Número de escenas en `scenes_in_build` del proyecto abierto: el
/// rango válido de `Application.CanStreamedLevelBeLoaded(int)`.
/// `BRIDGE_ERR_NOT_FOUND` si no hay proyecto registrado.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_scene_count() -> i32 {
    match crate::app_info::application_info() {
        Some(info) => info.scenes_in_build.len() as i32,
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Escribe en `out` la ruta (relativa a la raíz del proyecto) de la
/// escena en la posición `index` de `scenes_in_build`. Con `cap == 0`
/// sólo informa del tamaño necesario.
/// # Safety
/// `out` debe ser null (consulta de tamaño) o apuntar a memoria
/// válida y escribible para `cap` bytes durante la llamada.
pub unsafe extern "C" fn application_scene_path_at(
    index: i32,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    if index < 0 {
        return BRIDGE_ERR_NOT_FOUND;
    }
    let Some(info) = crate::app_info::application_info() else {
        return BRIDGE_ERR_NOT_FOUND;
    };
    match info.scenes_in_build.get(index as usize) {
        Some(path) => unsafe { copy_str_to_buf(path, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Tope de fotogramas vigente pedido por los scripts
/// (`Application.targetFrameRate`): −1 = el valor por defecto de la
/// plataforma (el `target_fps`/`vsync` del proyecto).
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_get_target_frame_rate() -> i32 {
    crate::app_info::target_frame_rate()
}

/// Fija el tope de fotogramas que el bucle principal honra durmiendo
/// el resto del fotograma. La fachada no duerme: escribe aquí y el
/// dueño del fotograma es el bucle de glass_app.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_set_target_frame_rate(value: i32) {
    crate::app_info::set_target_frame_rate(value);
}

/// Levanta la petición de salida (`Application.Quit`): el bucle del
/// anfitrión la consume — en el jugador cierra la aplicación; en el
/// editor detiene Play.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn application_request_quit() {
    crate::app_info::request_quit();
}

// ---------------------------------------------------------------------------
// LightProbes (PS-5)
// ---------------------------------------------------------------------------

/// Número de registros de LightProbes: consulta el registro real de
/// `glass_core`, vacío por construcción si la escena no aporta probes.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_probes_count() -> i32 {
    glass_core::probes::probe_count() as i32
}

/// Reconstruye la estructura derivada desde el registro real y devuelve el
/// número de tetraedros resultante (`LightProbes.Tetrahedralize`).
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_probes_tetrahedralize() -> i32 {
    glass_core::probes::tetrahedralize() as i32
}

/// Número de tetraedros de la última reconstrucción.
/// # Safety
/// No dereferencia punteros; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_probes_tetrahedra_count() -> i32 {
    glass_core::probes::tetrahedra_count() as i32
}


// ---------------------------------------------------------------------------
// Captura de pantalla (PS-6)
// ---------------------------------------------------------------------------

/// Tamaño y secuencia del último frame de juego publicado en el slot de
/// captura (`ScreenCapture` de la fachada). Devuelve 0 y escribe ancho,
/// alto y secuencia si hay frame; si no lo hay escribe 0, 0, 0 y devuelve
/// -1. Devuelve -1 sin escribir nada si algún puntero es nulo, y -1 si
/// la lectura del slot entra en pánico.
/// # Safety
/// Cada puntero debe ser nulo o válido para escribir un `i32` (ancho y
/// alto) o un `i64` (secuencia) durante la llamada; la función comprueba
/// los nulos antes de escribir.
pub unsafe extern "C" fn capture_screen_size(
    width: *mut i32,
    height: *mut i32,
    secuencia: *mut i64,
) -> i32 {
    if width.is_null() || height.is_null() || secuencia.is_null() {
        return -1;
    }
    crate::captura::solicitar_captura();
    let resultado = std::panic::catch_unwind(|| {
        crate::captura::con_frame_actual(|f| (f.width, f.height, f.secuencia))
    });
    let medido = match resultado {
        Ok(Some((w, h, s))) => match (i32::try_from(w), i32::try_from(h), i64::try_from(s)) {
            (Ok(w), Ok(h), Ok(s)) => Some((w, h, s)),
            _ => None,
        },
        _ => None,
    };
    let (w, h, s, codigo) = match medido {
        Some((w, h, s)) => (w, h, s, 0),
        None => (0, 0, 0, -1),
    };
    unsafe {
        *width = w;
        *height = h;
        *secuencia = s;
    }
    codigo
}

/// Copia los píxeles RGBA32 del último frame publicado (fila 0 abajo,
/// convención Texture2D) al búfer y devuelve los bytes escritos.
/// Devuelve -1 sin escribir nada si el búfer es nulo, `capacity <= 0`,
/// no hay frame, la capacidad no alcanza para el frame completo, el
/// tamaño no cabe en `i32` o la lectura entra en pánico. Nunca hay
/// escritura parcial.
/// # Safety
/// `buffer` debe ser nulo o válido para escribir `capacity` bytes durante
/// la llamada; la función comprueba el nulo y la capacidad antes de
/// escribir.
pub unsafe extern "C" fn capture_screen_pixels(buffer: *mut u8, capacity: i32) -> i32 {
    if buffer.is_null() || capacity <= 0 {
        return -1;
    }
    crate::captura::solicitar_captura();
    let capacidad = capacity as usize;
    let resultado = std::panic::catch_unwind(|| {
        crate::captura::con_frame_actual(|f| {
            let n = f.rgba.len();
            if n > capacidad {
                return -1;
            }
            let Ok(n_i32) = i32::try_from(n) else {
                return -1;
            };
            unsafe {
                std::ptr::copy_nonoverlapping(f.rgba.as_ptr(), buffer, n);
            }
            n_i32
        })
    });
    match resultado {
        Ok(Some(escritos)) => escritos,
        _ => -1,
    }
}
// ---------------------------------------------------------------------------
// Animación con piel (Animator.Play desde C#)
// ---------------------------------------------------------------------------

/// Pide al motor que la entidad reproduzca el clip indicado (bloque de
/// skinning): crea o actualiza su componente `Animator` con ese clip en
/// reproducción. El cambio se ve en el frame siguiente, cuando el bucle de
/// dibujo muestrea el clip.
///
/// Devuelve `BRIDGE_OK` (0) si la entidad existe, `BRIDGE_ERR_NOT_FOUND`
/// (-1) si no existe (o si el puente del motor no atiende animaciones) y
/// `BRIDGE_ERR_NULL_PTR` (-2) si el nombre del clip es nulo.
/// # Safety
/// `clip` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn animator_play(entity_id: u64, clip: *const c_char) -> i32 {
    if clip.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let clip_name = match unsafe { CStr::from_ptr(clip) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE, // no es UTF-8 válido
    };
    if crate::bridge::animator_play(entity_id, clip_name) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

// ---------------------------------------------------------------------------
// Máquina de estados de animación (Animator.SetBool/SetFloat/SetTrigger,
// Animator.CrossFade y Animator.GetCurrentState desde C#)
// ---------------------------------------------------------------------------

/// Fija un parámetro del controlador de la entidad. `kind`: 0 = bool,
/// 1 = float, 2 = trigger. Devuelve `BRIDGE_OK` si la entidad existe y
/// tiene componente Animator, `BRIDGE_ERR_NOT_FOUND` si no, y
/// `BRIDGE_ERR_NULL_PTR` si el nombre es nulo.
#[no_mangle]
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn animator_set_param(
    entity_id: u64,
    name: *const c_char,
    kind: i32,
    value: f32,
) -> i32 {
    if name.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let param = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::animator_set_param(entity_id, param, kind, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Escribe el estado actual de la máquina en `out` con el protocolo de
/// dos llamadas de `copy_str_to_buf` (con `cap = 0` devuelve los bytes
/// que hacen falta). Sin controlador, el estado es el clip en curso.
#[no_mangle]
/// # Safety
/// `out` debe ser null (consulta de tamaño) o apuntar a memoria
/// válida y escribible para `cap` bytes durante la llamada.
pub unsafe extern "C" fn animator_current_state(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    let s = crate::bridge::animator_current_state(entity_id);
    unsafe { copy_str_to_buf(&s, out, cap) }
}

/// Salto con fundido: a un estado si la entidad tiene controlador, o
/// crossfade libre entre clips si no lo tiene. Devuelve `BRIDGE_OK` si
/// la entidad existe y `BRIDGE_ERR_NOT_FOUND` si no.
#[no_mangle]
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn animator_crossfade(
    entity_id: u64,
    name: *const c_char,
    fade: f32,
) -> i32 {
    if name.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let state = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::animator_crossfade(entity_id, state, fade) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Lectura del Animator (PE-2 parámetros, PE-3 estado, PE-4 capas)
// ---------------------------------------------------------------------------

/// Relojes de la máquina de estados para `Animator.Get*StateInfo` (PE-3).
/// `#[repr(C)]` con el orden fijado en la tabla ABI; C# lo lee por
/// desplazamientos de 4 bytes (28 bytes en total). Tiempos y duraciones en
/// segundos; `in_transition` es 1 durante un fundido con duración > 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StateTimes {
    pub state_time: f32,
    pub state_duration: f32,
    pub fade_from_time: f32,
    pub fade_from_duration: f32,
    pub in_transition: i32,
    pub fade_duration: f32,
    pub fade_elapsed: f32,
}

/// Lee un parámetro del controlador y lo escribe en `out_value`. Si el
/// parámetro no está fijado pero el controlador lo declara, devuelve su
/// valor por defecto. Devuelve `BRIDGE_OK`, `BRIDGE_ERR_NOT_FOUND` si la
/// entidad no existe, no tiene Animator o el parámetro no existe, y
/// `BRIDGE_ERR_NULL_PTR` si `name` o `out_value` son nulos.
#[no_mangle]
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida (terminada en
/// nulo, en UTF-8) y legible durante la llamada. `out_value` debe ser null
/// o apuntar a un `f32` válido, alineado y escribible. La función
/// comprueba ambos null.
pub unsafe extern "C" fn animator_get_param(
    entity_id: u64,
    name: *const c_char,
    out_value: *mut f32,
) -> i32 {
    if name.is_null() || out_value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let param = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    match crate::bridge::animator_get_param(entity_id, param) {
        Some(v) => {
            unsafe { *out_value = v };
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Fija un parámetro vector (`Animator.SetVector`): almacén propio
/// por entidad. `BRIDGE_OK` si la entidad tiene Animator,
/// `BRIDGE_ERR_NOT_FOUND` si no, `BRIDGE_ERR_NULL_PTR` si el nombre
/// es nulo.
#[no_mangle]
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn animator_set_vector(
    entity_id: u64,
    name: *const c_char,
    x: f32,
    y: f32,
    z: f32,
) -> i32 {
    if name.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let param = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::animator_set_vector(entity_id, param, [x, y, z]) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Lee un parámetro vector (`Animator.GetVector`) en `out_xyz`
/// (3 f32). `BRIDGE_ERR_NOT_FOUND` si la entidad no tiene Animator
/// o el parámetro nunca se fijó; `BRIDGE_ERR_NULL_PTR` si algún
/// puntero es nulo.
#[no_mangle]
/// # Safety
/// `name` debe ser null o cadena C válida legible durante la
/// llamada. `out_xyz` debe ser null o apuntar a 3 `f32` válidos,
/// alineados y escribibles. La función comprueba ambos null.
pub unsafe extern "C" fn animator_get_vector(
    entity_id: u64,
    name: *const c_char,
    out_xyz: *mut f32,
) -> i32 {
    if name.is_null() || out_xyz.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let param = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    match crate::bridge::animator_get_vector(entity_id, param) {
        Some(v) => {
            unsafe {
                *out_xyz = v[0];
                *out_xyz.add(1) = v[1];
                *out_xyz.add(2) = v[2];
            }
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Pone a 0.0 un parámetro del controlador (`Animator.ResetTrigger`). No
/// pasa por `animator_set_param`, porque allí kind 2 siempre guarda 1.0.
/// Devuelve `BRIDGE_OK` si el parámetro estaba fijado o está declarado, y
/// `BRIDGE_ERR_NOT_FOUND` si no existe (sin insertar nada) o si la entidad
/// no existe o no tiene Animator.
#[no_mangle]
/// # Safety
/// `name` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn animator_reset_trigger(entity_id: u64, name: *const c_char) -> i32 {
    if name.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let param = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::animator_reset_trigger(entity_id, param) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Número de parámetros declarados por el controlador de la entidad (0 sin
/// controlador). Devuelve `BRIDGE_ERR_NOT_FOUND` (-1) si la entidad no
/// existe o no tiene Animator; el conteo nunca es negativo.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn animator_parameter_count(entity_id: u64) -> i32 {
    match crate::bridge::animator_parameter_count(entity_id) {
        Some(n) => n,
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// i-ésimo parámetro declarado por el controlador, en orden. Escribe el
/// nombre en `name_buf` con el protocolo de dos llamadas de
/// `copy_str_to_buf` (con `name_cap = 0` devuelve los bytes que hacen
/// falta) y el tipo en `out_kind` con los valores del enum de la fachada
/// (`AnimatorControllerParameterType`: Float=1, Int=3, Bool=4, Trigger=9),
/// no con la numeración de `animator_set_param`. Devuelve
/// `BRIDGE_ERR_NOT_FOUND` si el índice está fuera de rango o la entidad
/// no existe o no tiene Animator.
// `copy_str_to_buf` devuelve bytes (>= 0) en el éxito, como
// `animator_current_state`. Manda el protocolo existente: >= 0 = éxito,
// negativo = código de error.
#[no_mangle]
/// # Safety
/// `name_buf` debe ser null (consulta de tamaño, con `name_cap = 0`) o
/// apuntar a memoria válida y escribible para `name_cap` bytes. `out_kind`
/// debe ser null o apuntar a un `i32` válido, alineado y escribible. La
/// función comprueba los null.
pub unsafe extern "C" fn animator_parameter_at(
    entity_id: u64,
    index: i32,
    name_buf: *mut c_char,
    name_cap: usize,
    out_kind: *mut i32,
) -> i32 {
    if out_kind.is_null() || (name_buf.is_null() && name_cap > 0) {
        return BRIDGE_ERR_NULL_PTR;
    }
    let Some((name, kind)) = crate::bridge::animator_parameter_at(entity_id, index) else {
        return BRIDGE_ERR_NOT_FOUND;
    };
    unsafe { *out_kind = kind };
    unsafe { copy_str_to_buf(&name, name_buf, name_cap) }
}

/// Nombres de estado de la máquina: `cur` = estado actual (el DESTINO
/// durante un fundido) y `from` = origen del fundido o cadena vacía. Cada
/// nombre se copia con `copy_str_to_buf`; con ambas capacidades a 0
/// devuelve el mayor de los dos tamaños necesarios, de modo que el host
/// reserva dos búferes de ese tamaño y repite la llamada.
// (>= 0) según el protocolo de dos fases existente, no `BRIDGE_OK`.
#[no_mangle]
/// # Safety
/// `cur_buf` y `from_buf` deben ser null (consulta de tamaño, con su
/// capacidad a 0) o apuntar a memoria válida y escribible para
/// `cur_cap` / `from_cap` bytes durante la llamada; la función comprueba
/// los null con capacidad distinta de 0.
pub unsafe extern "C" fn animator_state_names(
    entity_id: u64,
    cur_buf: *mut c_char,
    cur_cap: usize,
    from_buf: *mut c_char,
    from_cap: usize,
) -> i32 {
    if (cur_buf.is_null() && cur_cap > 0) || (from_buf.is_null() && from_cap > 0) {
        return BRIDGE_ERR_NULL_PTR;
    }
    let Some((cur, from)) = crate::bridge::animator_state_names(entity_id) else {
        return BRIDGE_ERR_NOT_FOUND;
    };
    let rc_cur = unsafe { copy_str_to_buf(&cur, cur_buf, cur_cap) };
    if rc_cur < 0 {
        return rc_cur;
    }
    let rc_from = unsafe { copy_str_to_buf(&from, from_buf, from_cap) };
    if rc_from < 0 {
        return rc_from;
    }
    rc_cur.max(rc_from)
}

/// Relojes de la máquina de estados de la entidad (ver `StateTimes`).
/// Devuelve `BRIDGE_OK`, `BRIDGE_ERR_NOT_FOUND` si la entidad no existe o
/// no tiene Animator, y `BRIDGE_ERR_NULL_PTR` si `out` es nulo.
#[no_mangle]
/// # Safety
/// `out` debe ser null o apuntar a un `StateTimes` válido, alineado y
/// escribible durante la llamada; la función comprueba el null.
pub unsafe extern "C" fn animator_state_times(entity_id: u64, out: *mut StateTimes) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    match crate::bridge::animator_state_times(entity_id) {
        Some((
            state_time,
            state_duration,
            fade_from_time,
            fade_from_duration,
            in_transition,
            fade_duration,
            fade_elapsed,
        )) => {
            unsafe {
                *out = StateTimes {
                    state_time,
                    state_duration,
                    fade_from_time,
                    fade_from_duration,
                    in_transition: i32::from(in_transition),
                    fade_duration,
                    fade_elapsed,
                };
            }
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Metadatos StateMachineBehaviour del controlador como JSON UTF-8,
/// con el protocolo de dos llamadas de `copy_str_to_buf` (capacidad 0
/// devuelve los bytes necesarios). Devuelve
/// `BRIDGE_ERR_NOT_FOUND` si no hay entidad, Animator o controlador.
///
/// # Safety
/// `buf` debe ser null (consulta de tamaño, con `cap = 0`) o apuntar a
/// memoria válida y escribible para `cap` bytes. La función comprueba
/// el null con capacidad distinta de 0.
#[no_mangle]
pub unsafe extern "C" fn animator_state_machine_json(
    entity_id: u64,
    buf: *mut c_char,
    cap: usize,
) -> i32 {
    if buf.is_null() && cap > 0 {
        return BRIDGE_ERR_NULL_PTR;
    }
    let Some(json) = crate::bridge::animator_state_machine_json(entity_id) else {
        return BRIDGE_ERR_NOT_FOUND;
    };
    unsafe { copy_str_to_buf(&json, buf, cap) }
}

/// 1 si la entidad tiene un controlador que carga, 0 si no lo tiene o no
/// tiene Animator (indistinguible por diseño).
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn animator_has_controller(entity_id: u64) -> i32 {
    if crate::bridge::animator_has_controller(entity_id) {
        1
    } else {
        0
    }
}

// Luces (Light.color / Light.intensity desde C#)
// ---------------------------------------------------------------------------

/// Fija el color de la luz de la entidad. Devuelve `BRIDGE_OK` si la
/// entidad existe y tiene componente Light, y `BRIDGE_ERR_NOT_FOUND` si
/// no.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_color(entity_id: u64, r: f32, g: f32, b: f32) -> i32 {
    if crate::bridge::light_set_color(entity_id, r, g, b) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Fija la intensidad de la luz de la entidad (acotada a >= 0.0 en el
/// motor). Mismos códigos que `light_set_color`.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_intensity(entity_id: u64, intensity: f32) -> i32 {
    if crate::bridge::light_set_intensity(entity_id, intensity) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Lee la intensidad de la luz de la entidad y la escribe en `out`.
/// Mismos códigos que `light_set_intensity`: si `out` es nulo o el puente
/// no tiene valor, devuelve `BRIDGE_ERR_NOT_FOUND` sin escribir.
#[no_mangle]
/// # Safety
/// Sí desreferencia `out`: solo cuando no es nulo y el puente devolvió
/// valor, por lo que `out` debe apuntar a un `f32` válido y alineado donde
/// se pueda escribir. La invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_get_intensity(entity_id: u64, out: *mut f32) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NOT_FOUND;
    }
    match crate::bridge::light_get_intensity(entity_id) {
        Some(intensity) => {
            unsafe { *out = intensity };
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Fija el tipo de la luz de la entidad. Mismos códigos que
/// `light_set_color`.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_type(entity_id: u64, tipo: i32) -> i32 {
    if crate::bridge::light_set_type(entity_id, tipo) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Fija el rango de la luz de la entidad (acotado a >= 0.0 en el
/// motor). Mismos códigos que `light_set_color`.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_range(entity_id: u64, range: f32) -> i32 {
    if crate::bridge::light_set_range(entity_id, range) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Fija los ángulos del cono Spot de la luz de la entidad. Mismos
/// códigos que `light_set_color`.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_spot_angles(
    entity_id: u64,
    outer_deg: f32,
    inner_deg: f32,
) -> i32 {
    if crate::bridge::light_set_spot_angles(entity_id, outer_deg, inner_deg) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Fija el interruptor de sombra de la luz de la entidad (`value` != 0
/// es encendido). Mismos códigos que `light_set_color`.
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn light_set_cast_shadow(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::light_set_cast_shadow(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Lee el interruptor de sombra de la luz de la entidad y lo escribe en
/// `out` (0 = apagado, 1 = encendido). Mismos códigos que
/// `light_get_intensity`: si `out` es nulo o el puente no tiene valor,
/// devuelve `BRIDGE_ERR_NOT_FOUND` sin escribir.
#[no_mangle]
/// # Safety
/// Sí desreferencia `out`: solo cuando no es nulo y el puente devolvió
/// valor, por lo que `out` debe apuntar a un `i32` válido y alineado
/// donde se pueda escribir. La invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn light_get_cast_shadow(entity_id: u64, out: *mut i32) -> i32 {
    if out.is_null() {
        return BRIDGE_ERR_NOT_FOUND;
    }
    match crate::bridge::light_get_cast_shadow(entity_id) {
        Some(value) => {
            unsafe { *out = value as i32 };
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

#[no_mangle]
/// # Safety
/// `text` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn ui_set_text(entity_id: u64, text: *const c_char) -> i32 {
    if text.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let text = match CStr::from_ptr(text).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_text(entity_id, text) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_font_size(entity_id: u64, size: f32) -> i32 {
    if crate::bridge::ui_set_font_size(entity_id, size) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_text_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_text_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// `sprite` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn ui_set_image_sprite(entity_id: u64, sprite: *const c_char) -> i32 {
    if sprite.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let sprite = match CStr::from_ptr(sprite).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_image_sprite(entity_id, sprite) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_image_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_raw_image_texture(entity_id: u64, texture: *const c_char) -> i32 {
    if texture.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let texture = match CStr::from_ptr(texture).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_raw_image_texture(entity_id, texture) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_raw_image_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_raw_image_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_raw_image_uv_rect(entity_id: u64, x: f32, y: f32, w: f32, h: f32) -> i32 {
    if crate::bridge::ui_set_raw_image_uv_rect(entity_id, x, y, w, h) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del modo (validada
/// antes de usarla); la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_aspect_ratio_fitter_mode(entity_id: u64, mode: *const c_char) -> i32 {
    if mode.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let mode = match CStr::from_ptr(mode).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_aspect_ratio_fitter_mode(entity_id, mode) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_aspect_ratio_fitter_ratio(entity_id: u64, ratio: f32) -> i32 {
    if crate::bridge::ui_set_aspect_ratio_fitter_ratio(entity_id, ratio) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
/// `value` es 0/1 (convención LightSetCastShadow, no bool C).
pub unsafe extern "C" fn ui_set_text_bold(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_text_bold(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
/// `value` es 0/1 (convención LightSetCastShadow, no bool C).
pub unsafe extern "C" fn ui_set_text_italic(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_text_italic(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
/// `value` es 0/1 (convención LightSetCastShadow, no bool C).
pub unsafe extern "C" fn ui_set_text_auto_size(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_text_auto_size(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_text_min_size(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_text_min_size(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_text_max_size(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_text_max_size(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del tipo (validada
/// antes de usarla); la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_type(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_image_type(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_border(entity_id: u64, l: f32, b: f32, r: f32, t: f32) -> i32 {
    if crate::bridge::ui_set_image_border(entity_id, l, b, r, t) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_fill_amount(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_image_fill_amount(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del método (validada
/// antes de usarla); la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_fill_method(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_image_fill_method(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_image_fill_origin(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_image_fill_origin(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_normal(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color_normal(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_highlighted(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color_highlighted(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_pressed(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color_pressed(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_selected(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color_selected(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_disabled(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color_disabled(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color_multiplier(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_button_color_multiplier(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_fade_duration(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_button_fade_duration(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 de la transición
/// (validada antes de usarla); la invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn ui_set_button_transition(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_button_transition(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del valor
/// (validada antes de usarla); la invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn ui_set_input_text(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_input_text(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del placeholder
/// (validada antes de usarla); la invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn ui_set_input_placeholder(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_input_placeholder(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_input_font_size(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_input_font_size(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_input_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_input_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del tipo
/// (validada antes de usarla); la invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn ui_set_input_content_type(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_input_content_type(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_input_character_limit(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_input_character_limit(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_toggle_is_on(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_toggle_is_on(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros salvo la cadena UTF-8 del valor
/// (validada antes de usarla); la invoca el host C# con el puente
/// inicializado.
pub unsafe extern "C" fn ui_set_toggle_graphic(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_toggle_graphic(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_toggle_group(entity_id: u64, value: u64) -> i32 {
    if crate::bridge::ui_set_toggle_group(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_toggle_group_allow_switch_off(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_toggle_group_allow_switch_off(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_min_value(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_slider_min_value(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_max_value(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_slider_max_value(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_value(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_slider_value(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_whole_numbers(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_slider_whole_numbers(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// Recibe un puntero C a una cadena terminada en NUL (el host C# pasa
/// un string UTF-8); la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_direction(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_slider_direction(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_fill_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_slider_fill_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_slider_handle_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_slider_handle_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scrollbar_value(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_scrollbar_value(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scrollbar_size(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_scrollbar_size(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scrollbar_number_of_steps(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_scrollbar_number_of_steps(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// Recibe un puntero C a una cadena terminada en NUL (el host C# pasa
/// un string UTF-8); la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scrollbar_direction(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_scrollbar_direction(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scrollbar_handle_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_scrollbar_handle_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// Recibe un puntero C a una cadena terminada en NUL (el host C# pasa
/// un string UTF-8 con las opciones separadas por `\n`); la invoca
/// el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_dropdown_options(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_dropdown_options(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_dropdown_value(entity_id: u64, value: i32) -> i32 {
    if crate::bridge::ui_set_dropdown_value(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_shadow_effect_color(
    entity_id: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    if crate::bridge::ui_set_shadow_effect_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_shadow_effect_distance(
    entity_id: u64,
    x: f32,
    y: f32,
) -> i32 {
    if crate::bridge::ui_set_shadow_effect_distance(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_outline_effect_color(
    entity_id: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    if crate::bridge::ui_set_outline_effect_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_outline_effect_distance(
    entity_id: u64,
    x: f32,
    y: f32,
) -> i32 {
    if crate::bridge::ui_set_outline_effect_distance(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_outline_use_graphic_alpha(
    entity_id: u64,
    value: i32,
) -> i32 {
    if crate::bridge::ui_set_outline_use_graphic_alpha(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_mask_show_mask_graphic(
    entity_id: u64,
    value: i32,
) -> i32 {
    if crate::bridge::ui_set_mask_show_mask_graphic(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_horizontal(
    entity_id: u64,
    value: i32,
) -> i32 {
    if crate::bridge::ui_set_scroll_rect_horizontal(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_vertical(
    entity_id: u64,
    value: i32,
) -> i32 {
    if crate::bridge::ui_set_scroll_rect_vertical(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// Recibe una cadena UTF-8 terminada en NUL desde C#; la valida
/// antes de usarla y no la retiene.
pub unsafe extern "C" fn ui_set_scroll_rect_movement_type(entity_id: u64, value: *const c_char) -> i32 {
    if value.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let value = match CStr::from_ptr(value).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_scroll_rect_movement_type(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_elasticity(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_scroll_rect_elasticity(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_inertia(
    entity_id: u64,
    value: i32,
) -> i32 {
    if crate::bridge::ui_set_scroll_rect_inertia(entity_id, value != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_deceleration_rate(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_scroll_rect_deceleration_rate(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_scroll_sensitivity(entity_id: u64, value: f32) -> i32 {
    if crate::bridge::ui_set_scroll_rect_scroll_sensitivity(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_content(entity_id: u64, value: u64) -> i32 {
    if crate::bridge::ui_set_scroll_rect_content(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_horizontal_scrollbar(entity_id: u64, value: u64) -> i32 {
    if crate::bridge::ui_set_scroll_rect_horizontal_scrollbar(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_vertical_scrollbar(entity_id: u64, value: u64) -> i32 {
    if crate::bridge::ui_set_scroll_rect_vertical_scrollbar(entity_id, value) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_scroll_rect_normalized_position(
    entity_id: u64,
    x: f32,
    y: f32,
) -> i32 {
    if crate::bridge::ui_set_scroll_rect_normalized_position(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_button_color(entity_id: u64, r: f32, g: f32, b: f32, a: f32) -> i32 {
    if crate::bridge::ui_set_button_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_anchored_pos(entity_id: u64, x: f32, y: f32) -> i32 {
    if crate::bridge::ui_set_anchored_pos(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_size_delta(entity_id: u64, w: f32, h: f32) -> i32 {
    if crate::bridge::ui_set_size_delta(entity_id, w, h) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_background_color(
    entity_id: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    if crate::bridge::ui_set_background_color(entity_id, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_border_radius(
    entity_id: u64,
    tl: f32,
    tr: f32,
    br: f32,
    bl: f32,
) -> i32 {
    if crate::bridge::ui_set_border_radius(entity_id, tl, tr, br, bl) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_opacity(entity_id: u64, opacity: f32) -> i32 {
    if crate::bridge::ui_set_opacity(entity_id, opacity) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// `overflow` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn ui_set_overflow(
    entity_id: u64,
    overflow: *const c_char,
) -> i32 {
    if overflow.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let overflow = match CStr::from_ptr(overflow).to_str() {
        Ok(s) => s,
        Err(_) => return BRIDGE_ERR_BRIDGE,
    };
    if crate::bridge::ui_set_overflow(entity_id, overflow) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_letter_spacing(entity_id: u64, px: f32) -> i32 {
    if crate::bridge::ui_set_letter_spacing(entity_id, px) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_border(
    entity_id: u64,
    width: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    if crate::bridge::ui_set_border(entity_id, width, r, g, b, a) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_anchor_min(entity_id: u64, x: f32, y: f32) -> i32 {
    if crate::bridge::ui_set_anchor_min(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_anchor_max(entity_id: u64, x: f32, y: f32) -> i32 {
    if crate::bridge::ui_set_anchor_max(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_set_pivot(entity_id: u64, x: f32, y: f32) -> i32 {
    if crate::bridge::ui_set_pivot(entity_id, x, y) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Entidad del último arrastre del Canvas (drag & drop, UI v2).
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_get_dragged_id() -> u64 {
    crate::bridge::ui_dragged_id()
}

/// Casilla que recibió la última suelta (0 = en vacío).
#[no_mangle]
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn ui_get_drop_target_id() -> u64 {
    crate::bridge::ui_drop_target_id()
}

/// Info del botón nativo de la entidad (F10, despachador): escribe
/// en `interactable_out` 1/0 y devuelve 1 si la entidad tiene
/// componente `ui_button` en la escena, 0 si no tiene.
#[no_mangle]
/// # Safety
/// `interactable_out` debe ser un puntero válido y escribible, o
/// nulo (en ese caso devuelve 0 sin escribir).
pub unsafe extern "C" fn ui_get_button_info(entity_id: u64, interactable_out: *mut i32) -> i32 {
    if interactable_out.is_null() {
        return 0;
    }
    match crate::bridge::ui_button_info(entity_id) {
        Some(interactable) => {
            *interactable_out = interactable as i32;
            1
        }
        None => 0,
    }
}

// ---------------------------------------------------------------------------
// Instanciación real de entidades (GameObject.Spawn / EntityPool desde C#)
// ---------------------------------------------------------------------------

/// Especificación FFI de un spawn de entidad: el espejo `#[repr(C)]` de
/// `SpawnSpecData` en `managed/GlassEngine.Core/Interop/Structs.cs`
/// (mismo orden y mismos tipos; el test
/// `spawn_spec_ffi_layout_es_el_contrato` fija offsets y tamaño).
///
/// Los campos se ordenan de mayor a menor alineación (punteros, u64,
/// arrays de f32, i32, u8) para que el padding sea el explícito del
/// final y no una sorpresa entre plataformas. Las cadenas son UTF-8 con
/// terminador NUL y pueden ser NULL (= ausente); su longitud máxima
/// aceptada es [`MAX_SPAWN_STR_LEN`] bytes, la misma cota que el MCP
/// aplica a los nombres.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SpawnSpecFfi {
    pub name: *const c_char,
    pub model: *const c_char,
    pub script: *const c_char,
    pub parent_id: u64,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub color: [f32; 3],
    /// 0 = sin física, 1 = estático, 2 = dinámico, 3 = cinemático
    /// (constantes `SPAWN_PHYSICS_*` de `bridge`).
    pub physics: i32,
    /// 1 si `color` debe aplicarse; 0 deja el color por defecto de la
    /// malla, como una entidad autorada sin tocar.
    pub has_color: u8,
}

/// Cota de longitud (bytes, sin el NUL) para nombre/modelo/script de un
/// spawn: la misma que el servidor MCP impone a los nombres de entidad.
pub const MAX_SPAWN_STR_LEN: usize = 256;

/// Lee una cadena FFI acotada: NULL -> `None` (ausente); sin NUL dentro
/// de la cota o con UTF-8 inválido -> `Err(())` (spec rechazado entero:
/// aceptar un nombre truncado en silencio crearía entidades imposibles
/// de encontrar después por su nombre real).
unsafe fn read_spawn_str(ptr: *const c_char) -> Result<Option<String>, ()> {
    if ptr.is_null() {
        return Ok(None);
    }
    let mut len = 0usize;
    loop {
        if len > MAX_SPAWN_STR_LEN {
            return Err(());
        }
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len) };
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok(Some(s.to_string())),
        Err(_) => Err(()),
    }
}

/// Convierte el spec FFI en el `SpawnSpec` del puente, saneando como el
/// resto de la casa: cualquier float no finito (o una escala con un eje
/// a cero, que produciría un collider degenerado) rechaza el spawn
/// entero, y un cuaternión degenerado se sustituye por la identidad en
/// vez de propagar NaN a la escena.
fn sanitize_spawn_spec(ffi: &SpawnSpecFfi) -> Option<crate::bridge::SpawnSpec> {
    let finite = ffi.position.iter().chain(&ffi.rotation).chain(&ffi.scale).chain(&ffi.color).all(|v| v.is_finite());
    if !finite {
        return None;
    }
    if ffi.scale.contains(&0.0) {
        return None;
    }
    if !(crate::bridge::SPAWN_PHYSICS_NONE..=crate::bridge::SPAWN_PHYSICS_KINEMATIC).contains(&ffi.physics) {
        return None;
    }
    let rotation = {
        let q = ffi.rotation;
        let len2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
        if len2 < 1e-6 {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            q
        }
    };
    Some(crate::bridge::SpawnSpec {
        name: unsafe { read_spawn_str(ffi.name) }.ok()?.unwrap_or_default(),
        model: unsafe { read_spawn_str(ffi.model) }.ok()?.unwrap_or_default(),
        script: unsafe { read_spawn_str(ffi.script) }.ok()?.unwrap_or_default(),
        parent_id: ffi.parent_id,
        position: ffi.position,
        rotation,
        scale: ffi.scale,
        color: ffi.color,
        has_color: ffi.has_color != 0,
        physics: ffi.physics,
    })
}

/// Callback invocado por C# (`GameObject.Spawn`, `EntityPool`) para
/// crear una entidad en la escena viva. Devuelve el id asignado, o 0 si
/// el spec es nulo/inválido o el motor no pudo crearla (el motivo va al
/// log). El id 0 nunca es una entidad válida en este motor (la escena
/// por defecto empieza en 1), así que sirve de centinela sin ambigüedad.
/// # Safety
/// `spec` debe ser null o apuntar a un `SpawnSpecFfi` válido y
/// legible durante la llamada, y los punteros de cadena que
/// contiene siguen el mismo contrato (null o cadena C válida).
pub unsafe extern "C" fn entity_spawn(spec: *const SpawnSpecFfi) -> u64 {
    if spec.is_null() {
        return 0;
    }
    let Some(spec) = sanitize_spawn_spec(unsafe { &*spec }) else {
        log::warn!("[C#] Spawn rechazado: spec inválido (no finito, escala a cero, física fuera de rango o cadena ilegible).");
        return 0;
    };
    match crate::bridge::spawn_entity(&spec) {
        Some(id) => id,
        None => {
            log::warn!("[C#] Spawn rechazado por el motor (sin puente o padre inexistente).");
            0
        }
    }
}

/// Callback invocado por C# (`Object.Destroy`, `EntityPool.DestroyAll`)
/// para destruir una entidad: sale de la escena y su cuerpo y colliders
/// salen del mundo físico. Devuelve `BRIDGE_OK` si existía y
/// `BRIDGE_ERR_NOT_FOUND` si no (o si no hay puente).
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_destroy(entity_id: u64) -> i32 {
    if crate::bridge::destroy_entity(entity_id) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Callback invocado por C# (`Object.DontDestroyOnLoad`) para marcar una
/// entidad: el cambio de escena no la destruye a ella ni a sus
/// descendientes. Devuelve `BRIDGE_OK` si existía y
/// `BRIDGE_ERR_NOT_FOUND` si no (o si no hay puente).
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_dont_destroy_on_load(entity_id: u64) -> i32 {
    if crate::bridge::dont_destroy_on_load(entity_id) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Callback invocado por C# (`Object.IsDontDestroyOnLoad`) para
/// consultar si una entidad sobrevive al cambio de escena: ella o
/// un ancestro marcado con DontDestroyOnLoad (el subárbol de la
/// raíz marcada sobrevive entero, como en Unity). Devuelve 1 si es
/// superviviente, 0 si existe sin marca en su cadena y
/// `BRIDGE_ERR_NOT_FOUND` si no existe (o si no hay puente): el
/// «no existe» no se confunde con el «no marcado» en el FFI,
/// aunque la fachada responda false a ambos.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_is_dont_destroy_on_load(entity_id: u64) -> i32 {
    match crate::bridge::is_dont_destroy_on_load(entity_id) {
        Some(true) => 1,
        Some(false) => 0,
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Callback invocado por C# (`RuntimeBridge.CloneEntity`, base de
/// `Object.Instantiate`) para duplicar una entidad viva con todo su
/// subárbol: cuerpos físicos de las copias y scripts encolados para
/// la próxima reconciliación. Devuelve el id de la raíz copia, o 0 si
/// la entidad no existe o el motor no soporta la clonación.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_clone(entity_id: u64) -> u64 {
    std::panic::catch_unwind(|| crate::bridge::clone_entity(entity_id).unwrap_or(0)).unwrap_or(0)
}

/// Callback invocado por C# (`RuntimeBridge.CreateEmptyEntity`) para
/// crear una entidad vacía en la escena viva (paquete 4): como el
/// `new GameObject()` de Unity — solo Transform, sin malla, sin física
/// y sin script. `name` es UTF-8 sin NUL, con su longitud (como el
/// resto de cadenas de entrada de este puente). Devuelve el id de la
/// entidad creada, o 0 si no hay puente, el nombre es nulo o no es
/// UTF-8 válido, o el motor la rechazó.
/// # Safety
/// Lee `name_len` bytes de `name_ptr` (que debe apuntar a memoria
/// válida); no escribe en ningún puntero.
pub unsafe extern "C" fn create_empty_entity(name_ptr: *const c_char, name_len: usize) -> u64 {
    if name_ptr.is_null() {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(name_ptr as *const u8, name_len) };
    let name = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    crate::bridge::create_empty_entity(name).unwrap_or(0)
}

/// Callback invocado por C# (`RuntimeBridge.ScriptableObjectJson`) para
/// leer el `.so.json` del ScriptableObject con este guid (paquete 2).
///
/// `guid` es UTF-8 sin NUL, con su longitud (como el resto de cadenas de
/// entrada de este puente). `out`/`cap` siguen el protocolo de
/// `copy_str_to_buf`: con `cap == 0` devuelve la longitud del JSON sin
/// escribir (la sonda de `ReadNativeString`); con buffer, copia el JSON
/// con NUL final y devuelve su longitud. Devuelve
/// `BRIDGE_ERR_NOT_FOUND` si el guid no está en el índice o el archivo
/// no se puede leer, y `BRIDGE_ERR_NULL_PTR` si `guid` es nulo.
/// # Safety
/// `guid` debe apuntar a `guid_len` bytes válidos (o ser nulo con
/// longitud 0); `out` debe apuntar a `cap` bytes escribibles (o ser
/// nulo con `cap == 0`).
#[no_mangle]
pub unsafe extern "C" fn scriptable_object_json(
    guid_ptr: *const c_char,
    guid_len: usize,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    if guid_ptr.is_null() {
        return BRIDGE_ERR_NULL_PTR;
    }
    let guid = match unsafe { leer_str_entrada(guid_ptr, guid_len) } {
        Ok(g) => g,
        Err(_) => return BRIDGE_ERR_NULL_PTR,
    };
    match crate::bridge::scriptable_object_json(&guid) {
        Some(json) => unsafe { copy_str_to_buf(&json, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Callback invocado por C# (`GameObject.InstantiatePrefab`) para crear
/// una instancia de un Prefab (`.prefab.json`) en la escena viva.
///
/// `path` es UTF-8 con NUL final, acotado como el resto de cadenas de
/// este puente (ver [`read_spawn_str`]): NULL, vacía o no UTF-8 se
/// rechaza aquí mismo con 0, sin llegar al motor. x/y/z deben ser
/// finitos (una posición con NaN/inf produciría una entidad imposible
/// de localizar después). La resolución de "nombre" vs "ruta" y la
/// carga del `.prefab.json` las hace el lado Rust del motor
/// (`crate::bridge::instantiate_prefab`), igual que `entity_spawn`
/// delega en `crate::bridge::spawn_entity`. Devuelve el id de la
/// entidad raíz creada, o 0 si el puente no está, la ruta no se pudo
/// leer o el motor rechazó la instanciación (el motivo va al log).
/// # Safety
/// `path` debe ser null o apuntar a una cadena C válida
/// (terminada en nulo, en UTF-8) y legible durante la llamada;
/// la función comprueba el null.
pub unsafe extern "C" fn entity_instantiate_prefab(path: *const c_char, x: f32, y: f32, z: f32) -> u64 {
    let path = match unsafe { read_spawn_str(path) } {
        Ok(Some(p)) if !p.is_empty() => p,
        Ok(Some(_)) => {
            log::warn!("[C#] InstantiatePrefab rechazado: ruta/nombre vacío.");
            return 0;
        }
        Ok(None) => {
            log::warn!("[C#] InstantiatePrefab rechazado: puntero de ruta nulo.");
            return 0;
        }
        Err(()) => {
            log::warn!("[C#] InstantiatePrefab rechazado: ruta ilegible (no UTF-8 o demasiado larga).");
            return 0;
        }
    };
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        log::warn!("[C#] InstantiatePrefab rechazado: posición no finita.");
        return 0;
    }
    match crate::bridge::instantiate_prefab(&path, [x, y, z]) {
        Some(id) => id,
        None => {
            log::warn!("[C#] InstantiatePrefab rechazado por el motor (prefab inexistente o JSON inválido).");
            0
        }
    }
}

// REGISTRO-PREFAB: `entity_instantiate_prefab` se registra en la tabla
// de callbacks del host junto a `entity_spawn` (el excerpt de este
// archivo no incluye el punto donde se construye esa tabla de punteros
// de función que viaja a `InitSpawnBridge`/`InitPrefabBridge`; debe
// añadirse ahí un puntero nuevo a esta función, expuesto a C# con el
// export `InitPrefabBridge` descrito en `managed/GlassEngine.Core/RuntimeBridge.cs`).


/// Callback invocado por C# (`EntityPool.Get/Release`) para activar o
/// desactivar una entidad: la inactiva no se dibuja y no tiene cuerpo;
/// al reactivarla el cuerpo se recrea desde su `PhysicsData`. Devuelve
/// `BRIDGE_OK` / `BRIDGE_ERR_NOT_FOUND` como `entity_destroy`.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_set_active(entity_id: u64, active: u8) -> i32 {
    if crate::bridge::set_entity_active(entity_id, active != 0) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Callback invocado por C# (`RuntimeBridge.SetFog`) para fijar la
/// niebla de la escena en vivo desde un script (sistemas de clima).
/// Devuelve `BRIDGE_OK` / `BRIDGE_ERR_NOT_FOUND`.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn scene_set_fog(r: f32, g: f32, b: f32, near: f32, far: f32) -> i32 {
    if !r.is_finite() || !g.is_finite() || !b.is_finite() || !near.is_finite() || !far.is_finite()
    {
        return BRIDGE_ERR_NOT_FOUND;
    }
    if crate::bridge::set_fog([r, g, b], near, far) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Callback invocado por C# (`RuntimeBridge.SetCameraFov`) para fijar
/// el FOV de la cámara principal desde un script (miras con zoom).
/// Devuelve `BRIDGE_OK` / `BRIDGE_ERR_NOT_FOUND`.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn scene_set_camera_fov(fov: f32) -> i32 {
    if !fov.is_finite() {
        return BRIDGE_ERR_NOT_FOUND;
    }
    if crate::bridge::set_camera_fov(fov) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Consulta de escena por nombre (paquete LookAt/Camera.main): id de
/// la primera entidad ACTIVA con ese nombre exacto, en orden de
/// escena; 0 si no hay ninguna. Es la caída nativa de
/// `GameObject.Find`, que solo veía los wrappers ya creados.
/// # Safety
/// `ptr` debe ser null o apuntar a `len` bytes legibles.
pub unsafe extern "C" fn scene_find_entity_by_name(ptr: *const c_char, len: usize) -> u64 {
    if ptr.is_null() {
        return 0;
    }
    let name = match unsafe { leer_str_entrada(ptr, len) } {
        Ok(s) => s,
        Err(_) => return 0,
    };
    crate::bridge::find_entity_by_name(&name).unwrap_or(0)
}

/// Consulta de escena por tag: escribe hasta `cap` ids en `out` y
/// devuelve el TOTAL de entidades activas con ese tag exacto.
/// # Safety
/// `ptr` debe ser null o apuntar a `len` bytes legibles; `out` debe
/// ser null o apuntar a `cap` u64 escribibles.
pub unsafe extern "C" fn scene_find_entities_by_tag(
    ptr: *const c_char,
    len: usize,
    out: *mut u64,
    cap: usize,
) -> usize {
    if ptr.is_null() {
        return 0;
    }
    let tag = match unsafe { leer_str_entrada(ptr, len) } {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let ids = crate::bridge::find_entities_by_tag(&tag);
    if !out.is_null() && cap > 0 {
        let n = ids.len().min(cap);
        unsafe { std::ptr::copy_nonoverlapping(ids.as_ptr(), out, n) };
    }
    ids.len()
}

/// La entidad de cámara activa número `index` en orden de escena;
/// 0 si no hay tantas.
/// # Safety
/// No dereferencia punteros.
pub extern "C" fn scene_find_camera_entity(index: u32) -> u64 {
    crate::bridge::find_camera_entity(index as usize).unwrap_or(0)
}

/// Tag de una entidad, con el patrón de búfer de la casa (consulta
/// de tamaño con cap 0 o puntero nulo).
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para `cap` bytes.
pub unsafe extern "C" fn scene_get_entity_tag(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    match crate::bridge::get_entity_tag(entity_id) {
        Some(tag) => unsafe { copy_str_to_buf(&tag, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// activeSelf autorado: 1 activo, 0 inactivo, error si no existe.
pub extern "C" fn scene_get_entity_active(entity_id: u64) -> i32 {
    match crate::bridge::get_entity_active(entity_id) {
        Some(true) => 1,
        Some(false) => 0,
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Nombre de capa de una entidad, con el patrón de búfer de la
/// casa (frente núcleo: GameObject.layer; la escena guarda la capa
/// como nombre y el índice lo resuelve la fachada).
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para `cap` bytes.
pub unsafe extern "C" fn scene_get_entity_layer(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    match crate::bridge::get_entity_layer(entity_id) {
        Some(layer) => unsafe { copy_str_to_buf(&layer, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Escribe el nombre de capa de una entidad. 0 = OK.
/// # Safety
/// `layer` debe ser null o apuntar a una cadena C UTF-8 válida.
pub unsafe extern "C" fn scene_set_entity_layer(
    entity_id: u64,
    layer: *const c_char,
) -> i32 {
    if layer.is_null() {
        return BRIDGE_ERR_NOT_FOUND;
    }
    let nombre = match unsafe { CStr::from_ptr(layer) }.to_str() {
        Ok(n) => n,
        Err(_) => return BRIDGE_ERR_NOT_FOUND,
    };
    if crate::bridge::set_entity_layer(entity_id, nombre) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// Reordena la entidad entre sus hermanos (índice acotado por el
/// nativo). 0 = OK (frente núcleo: SetSiblingIndex).
/// # Safety
/// No dereferencia punteros.
pub extern "C" fn scene_set_sibling_index(entity_id: u64, index: i32) -> i32 {
    let index = index.max(0) as usize;
    if crate::bridge::set_sibling_index(entity_id, index) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

/// 1 si la entidad tiene RectTransform (UI), 0 si no.
pub extern "C" fn scene_has_rect_transform(entity_id: u64) -> i32 {
    i32::from(crate::bridge::has_rect_transform(entity_id))
}

/// 1 si la entidad declara el componente nativo `nombre`, 0 si no.
/// # Safety
/// `nombre` debe ser null o una cadena C UTF-8 válida.
pub unsafe extern "C" fn scene_has_component(entity_id: u64, nombre: *const c_char) -> i32 {
    if nombre.is_null() {
        return 0;
    }
    let Ok(nombre) = (unsafe { CStr::from_ptr(nombre) }).to_str() else {
        return 0;
    };
    i32::from(crate::bridge::has_component(entity_id, nombre))
}

/// Clases de script de la entidad como JSON (array de nombres), con
/// el patrón de búfer de la casa.
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para `cap` bytes.
pub unsafe extern "C" fn scene_entity_script_classes(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    let clases = crate::bridge::entity_script_classes(entity_id);
    let mut json = String::from("[");
    for (i, clase) in clases.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push('"');
        for c in clase.chars() {
            if c == '"' || c == '\\' {
                json.push('\\');
            }
            json.push(c);
        }
        json.push('"');
    }
    json.push(']');
    unsafe { copy_str_to_buf(&json, out, cap) }
}

/// Sobre JSON de datos serializados de un script de la entidad,
/// con el patrón de búfer de la casa; vacío si no hay sobre.
/// # Safety
/// `clase` debe ser null o una cadena C UTF-8 válida; `out` null o
/// memoria válida para `cap` bytes.
pub unsafe extern "C" fn scene_entity_script_data(
    entity_id: u64,
    clase: *const c_char,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    if clase.is_null() {
        return unsafe { copy_str_to_buf("", out, cap) };
    }
    let Ok(clase) = (unsafe { CStr::from_ptr(clase) }).to_str() else {
        return unsafe { copy_str_to_buf("", out, cap) };
    };
    let json = crate::bridge::entity_script_data(entity_id, clase).unwrap_or_default();
    unsafe { copy_str_to_buf(&json, out, cap) }
}

/// Tabla de callbacks de consulta de escena que `host.rs` entrega a
/// C# de una sola vez (un puntero a struct, como manda la regla de
/// la casa para puentes con varios callbacks). Los campos son
/// punteros a función: el diseño en C# de la tabla es el de
/// `RuntimeBridge.SceneQueryCallbacks` (4 IntPtr en el mismo orden).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SceneQueryCallbacks {
    pub find_entity_by_name: unsafe extern "C" fn(*const c_char, usize) -> u64,
    pub find_entities_by_tag:
        unsafe extern "C" fn(*const c_char, usize, *mut u64, usize) -> usize,
    pub find_camera_entity: extern "C" fn(u32) -> u64,
    pub get_entity_tag: unsafe extern "C" fn(u64, *mut c_char, usize) -> i32,
    pub get_entity_layer: unsafe extern "C" fn(u64, *mut c_char, usize) -> i32,
    pub set_entity_layer: unsafe extern "C" fn(u64, *const c_char) -> i32,
    pub set_sibling_index: extern "C" fn(u64, i32) -> i32,
    pub has_rect_transform: extern "C" fn(u64) -> i32,
    pub has_component: unsafe extern "C" fn(u64, *const c_char) -> i32,
    pub entity_script_classes: unsafe extern "C" fn(u64, *mut c_char, usize) -> i32,
    pub entity_script_data: unsafe extern "C" fn(u64, *const c_char, *mut c_char, usize) -> i32,
    // CanvasGroup (al final de la tabla, mismo orden que en C#):
    // get devuelve 1 y escribe alpha+banderas si hay grupo; set
    // escribe el dato nativo que compone el pintor.
    pub canvas_group_get: unsafe extern "C" fn(u64, *mut f32, *mut i32) -> i32,
    pub canvas_group_set: extern "C" fn(u64, f32, i32) -> i32,
    pub cursor_set: extern "C" fn(i32, i32),
    // Filtros de audio serializados (.151, al final de la tabla,
    // mismo orden que en C#): JSON de AudioFiltersData con el
    // patrón de búfer de la casa; vacío si la entidad no trae.
    pub audio_filters_json: unsafe extern "C" fn(u64, *mut c_char, usize) -> i32,
    // activeSelf autorado (.153, al final, mismo orden que C#).
    pub get_entity_active: extern "C" fn(u64) -> i32,
}

/// La tabla vive en estático: su dirección es válida todo el proceso.
pub static SCENE_QUERY_CALLBACKS: SceneQueryCallbacks = SceneQueryCallbacks {
    find_entity_by_name: scene_find_entity_by_name,
    find_entities_by_tag: scene_find_entities_by_tag,
    find_camera_entity: scene_find_camera_entity,
    get_entity_tag: scene_get_entity_tag,
    get_entity_layer: scene_get_entity_layer,
    set_entity_layer: scene_set_entity_layer,
    set_sibling_index: scene_set_sibling_index,
    has_rect_transform: scene_has_rect_transform,
    has_component: scene_has_component,
    entity_script_classes: scene_entity_script_classes,
    entity_script_data: scene_entity_script_data,
    canvas_group_get: scene_canvas_group_get,
    canvas_group_set: scene_canvas_group_set,
    cursor_set: scene_cursor_set,
    audio_filters_json: scene_audio_filters_json,
    get_entity_active: scene_get_entity_active,
};

/// CanvasGroup serializado de la entidad para la fachada.
/// # Safety
/// `out_alpha`/`out_banderas` null o memoria válida escribible.
pub unsafe extern "C" fn scene_canvas_group_get(
    entity_id: u64,
    out_alpha: *mut f32,
    out_banderas: *mut i32,
) -> i32 {
    match crate::bridge::canvas_group(entity_id) {
        Some((alpha, banderas)) => {
            unsafe {
                if !out_alpha.is_null() {
                    *out_alpha = alpha;
                }
                if !out_banderas.is_null() {
                    *out_banderas = banderas;
                }
            }
            1
        }
        None => 0,
    }
}

/// Escribe el CanvasGroup nativo desde la fachada (setter de alpha y
/// banderas); el pintor compone desde este dato, una sola vez.
pub extern "C" fn scene_canvas_group_set(entity_id: u64, alpha: f32, banderas: i32) -> i32 {
    i32::from(crate::bridge::set_canvas_group(entity_id, alpha, banderas))
}

/// Cursor.lockState/visible de la fachada: la app lo aplica a la
/// ventana (grab + visibilidad) como Unity.
pub extern "C" fn scene_cursor_set(modo: i32, visible: i32) {
    crate::bridge::set_cursor(modo, visible != 0);
}

/// JSON de filtros de audio serializados de la entidad (.151), con
/// el patrón de búfer de la casa; vacío sin filtros.
/// # Safety
/// `out` debe ser null o apuntar a memoria válida para `cap` bytes.
pub unsafe extern "C" fn scene_audio_filters_json(
    entity_id: u64,
    out: *mut c_char,
    cap: usize,
) -> i32 {
    let json = crate::bridge::audio_filters_json(entity_id).unwrap_or_default();
    unsafe { copy_str_to_buf(&json, out, cap) }
}

/// Número de entidades de la escena viva; `BRIDGE_ERR_NOT_FOUND` si el
/// puente no está disponible (p. ej. antes de cargar el proyecto).
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn entity_count() -> i32 {
    match crate::bridge::entity_count() {
        Some(n) => n as i32,
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

/// Escribe los conteos (cuerpos, colliders) del mundo físico vivo en
/// las salidas (cualquiera puede ser NULL si no interesa). Devuelve
/// `BRIDGE_OK` o `BRIDGE_ERR_NOT_FOUND` si no hay puente.
/// # Safety
/// `out_bodies` y `out_colliders` deben ser null o apuntar a
/// memoria válida y escribible para un `i32` cada uno durante la
/// llamada.
pub unsafe extern "C" fn entity_physics_counts(out_bodies: *mut i32, out_colliders: *mut i32) -> i32 {
    match crate::bridge::physics_counts() {
        Some((bodies, colliders)) => {
            unsafe {
                if !out_bodies.is_null() {
                    *out_bodies = bodies as i32;
                }
                if !out_colliders.is_null() {
                    *out_colliders = colliders as i32;
                }
            }
            BRIDGE_OK
        }
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

// ---------------------------------------------------------------------------
// Punto de interacción de los grafos (Shader.SetInteractionPoint desde C#)
// ---------------------------------------------------------------------------

/// Registro de globales del motor (R6-A). Escrito desde FFI, copiado una vez por frame.
/// Sustituye a `GLOBAL_INTERACTION_POINT`: el punto de interacción es ahora
/// el canal reservado del registro (dos primeros vec4 del bloque).
static GRAPH_GLOBALS: Mutex<GlobalRegistry> = Mutex::new(GlobalRegistry::new());

fn with_registry<R>(f: impl FnOnce(&mut GlobalRegistry) -> R) -> Option<R> {
    GRAPH_GLOBALS.lock().ok().map(|mut g| f(&mut g))
}

/// Fija el canal desde Rust (la app lo usa al cambiar de escena, cuando
/// el script que publicaba desaparece con la anterior).
pub fn set_interaction_point_state(point: [f32; 8]) {
    with_registry(|g| g.set_interaction(point));
}

/// El canal vigente, para que la app lo entregue al Renderer por frame.
pub fn get_interaction_point_state() -> [f32; 8] {
    with_registry(|g| g.interaction()).unwrap_or(INTERACTION_GLOBALS_INACTIVE)
}

/// Vuelve el canal a su valor inactivo (nadie interactúa).
pub fn clear_interaction_point_state() {
    set_interaction_point_state(INTERACTION_GLOBALS_INACTIVE);
}

/// Tiempo del motor (segundos desde el arranque); la app lo publica cada frame.
pub fn set_engine_time_state(seconds: f32) {
    with_registry(|g| g.set_time(seconds));
}

/// Copia por frame del UBO completo para el Renderer.
pub fn get_graph_globals_state() -> GraphGlobalsBlock {
    with_registry(|g| g.snapshot())
        .unwrap_or_else(glass_core::globals::initial_graph_globals_block)
}

/// Callback invocado por C# (`Shader.SetInteractionPoint`) para publicar
/// el punto de interacción del frame: posición de mundo del intruso y su
/// radio. La publicación fija también la forma a ESFÉRICA (el segundo
/// vec4 a cero): la huella es el disco del radio. Los valores no finitos
/// se descartan enteros (un NaN en el UBO envenenaría todas las
/// máscaras de distancia sin error visible) y el radio negativo se
/// clampa a cero; con radio cero el punto sigue siendo válido pero su
/// disco de influencia es un punto.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn graph_set_interaction_point(x: f32, y: f32, z: f32, radius: f32) {
    if !(x.is_finite() && y.is_finite() && z.is_finite() && radius.is_finite()) {
        return;
    }
    set_interaction_point_state([x, y, z, radius.max(0.0), 0.0, 0.0, 0.0, 0.0]);
}

/// Callback invocado por C# (`Shader.SetInteractionBox`) para publicar
/// la interacción del frame con huella de CAJA en planta: centro de
/// mundo, semiejes de la caja en su marco local (`half_x` a lo largo de
/// su eje X, `half_z` a lo largo de su eje Z — los de su collider en
/// planta) y su rotación Y en radianes. El `w` del punto (el radio) no
/// se usa con esta forma y queda a cero. Misma higiene que la esférica:
/// no finitos descartados enteros y semiejes negativos clampados a cero.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn graph_set_interaction_box(
    x: f32,
    y: f32,
    z: f32,
    half_x: f32,
    half_z: f32,
    yaw: f32,
) {
    if !(x.is_finite()
        && y.is_finite()
        && z.is_finite()
        && half_x.is_finite()
        && half_z.is_finite()
        && yaw.is_finite())
    {
        return;
    }
    set_interaction_point_state([
        x,
        y,
        z,
        0.0,
        half_x.max(0.0),
        half_z.max(0.0),
        yaw,
        1.0,
    ]);
}

/// Callback invocado por C# (`Shader.ClearInteractionPoint`): el canal
/// vuelve a su valor inactivo y los grafos dejan de reaccionar.
/// # Safety
/// No dereferencia punteros: recibe solo valores y opera sobre el
/// estado del puente; la invoca el host C# con el puente inicializado.
pub unsafe extern "C" fn graph_clear_interaction_point() {
    clear_interaction_point_state();
}

/// Nombre UTF-8 terminado en NUL desde C#; None si es nulo o no es UTF-8.
unsafe fn global_name<'a>(name: *const c_char) -> Option<&'a str> {
    if name.is_null() {
        return None;
    }
    CStr::from_ptr(name).to_str().ok()
}

fn status_of(r: Option<Result<(), glass_core::globals::GlobalError>>) -> i32 {
    match r {
        Some(Ok(())) => GLOBAL_STATUS_OK,
        Some(Err(e)) => e.status_code(),
        None => GLOBAL_STATUS_OK, // mutex envenenado: se ignora, como el patrón previo
    }
}

/// Callback invocado por C# (`Shader.SetGlobalFloat`): publica un global
/// float. Devuelve el código de estado del registro (0 = ok).
/// # Safety
/// `name` debe ser un C-string UTF-8 válido o nulo; lo invoca el host C#.
pub unsafe extern "C" fn graph_set_global_float(name: *const c_char, value: f32) -> i32 {
    let Some(n) = global_name(name) else { return GLOBAL_STATUS_INVALID_NAME };
    status_of(with_registry(|g| g.set_float(n, value)))
}

/// Callback invocado por C# (`Shader.SetGlobalVector`): publica un global
/// Vector3. Devuelve el código de estado del registro (0 = ok).
/// # Safety
/// `name` debe ser un C-string UTF-8 válido o nulo; lo invoca el host C#.
pub unsafe extern "C" fn graph_set_global_vector(name: *const c_char, x: f32, y: f32, z: f32) -> i32 {
    let Some(n) = global_name(name) else { return GLOBAL_STATUS_INVALID_NAME };
    status_of(with_registry(|g| g.set_vec3(n, [x, y, z])))
}

/// Callback invocado por C# (`Shader.SetGlobalColor`): publica un global
/// Color RGBA. Devuelve el código de estado del registro (0 = ok).
/// # Safety
/// `name` debe ser un C-string UTF-8 válido o nulo; lo invoca el host C#.
pub unsafe extern "C" fn graph_set_global_color(name: *const c_char, r: f32, gr: f32, b: f32, a: f32) -> i32 {
    let Some(n) = global_name(name) else { return GLOBAL_STATUS_INVALID_NAME };
    status_of(with_registry(|g| g.set_color(n, [r, gr, b, a])))
}

/// Callback invocado por C# (`Shader.ClearGlobal`): el global vuelve a cero
/// y libera su ranura. Devuelve el código de estado (0 = ok).
/// # Safety
/// `name` debe ser un C-string UTF-8 válido o nulo; lo invoca el host C#.
pub unsafe extern "C" fn graph_clear_global(name: *const c_char) -> i32 {
    let Some(n) = global_name(name) else { return GLOBAL_STATUS_INVALID_NAME };
    status_of(with_registry(|g| g.clear(n)))
}

/// Callback invocado por C# (`Shader.SetGlobalTexture`): publica una textura
/// global por (modelo GLB, índice de imagen). Modelo nulo o índice negativo
/// → TEXTURE_NOT_BOUND (5). Devuelve el código de estado (0 = ok).
/// # Safety
/// `name` y `model` deben ser C-strings UTF-8 válidos o nulos; lo invoca el host C#.
pub unsafe extern "C" fn graph_set_global_texture(name: *const c_char, model: *const c_char, image: i32) -> i32 {
    let Some(n) = global_name(name) else { return GLOBAL_STATUS_INVALID_NAME };
    let Some(m) = global_name(model) else { return glass_core::globals::GLOBAL_STATUS_TEXTURE_NOT_BOUND };
    if image < 0 {
        return glass_core::globals::GLOBAL_STATUS_TEXTURE_NOT_BOUND;
    }
    status_of(with_registry(|g| g.set_texture(n, m, image as usize)))
}

/// Ranuras de textura vigentes, para que la app las resuelva y las entregue
/// al Renderer por frame (junto a `get_graph_globals_state`).
pub fn get_graph_global_textures_state() -> glass_core::globals::GlobalTexturesSnapshot {
    with_registry(|g| g.texture_snapshot()).unwrap_or_else(|| std::array::from_fn(|_| None))
}

/// Escribe en `out` el nombre de la escena en la posición `index`.
/// # Safety
/// `out` debe ser null (consulta de tamaño) o apuntar a memoria
/// válida y escribible para `cap` bytes durante la llamada.
pub unsafe extern "C" fn scene_name_at(index: i32, out: *mut c_char, cap: usize) -> i32 {
    if index < 0 {
        return BRIDGE_ERR_NOT_FOUND;
    }
    let scenes = crate::bridge::read_available_scenes();
    match scenes.get(index as usize) {
        Some(name) => unsafe { copy_str_to_buf(name, out, cap) },
        None => BRIDGE_ERR_NOT_FOUND,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::SceneLoadRejection;
    use std::sync::{Mutex, MutexGuard};

    /// El puente es un `OnceLock` global del proceso, así que estos tests se
    /// serializan entre sí y restituyen `NullBridge` al terminar. Sin esto, un
    /// test dejaría su puente falso instalado para el resto del binario.
    static FFI_LOCK: Mutex<()> = Mutex::new(());

    /// Puente de prueba que **almacena de verdad** la transformada recibida, en
    /// lugar de devolver una constante. Un puente que sólo ecoa una constante no
    /// probaría la ida y vuelta, que es precisamente lo que hay que verificar:
    /// que los 40 bytes que C# escribe en el struct llegan intactos a Rust y
    /// vuelven intactos a C#.
    struct FakeBridge {
        /// Nombre de escena que acepta la carga; cualquier otro es NotFound.
        acepta: &'static str,
        almacen: Mutex<Option<TransformFfi>>,
        /// Peticiones `Animator.Play` recibidas: (entidad, clip).
        animaciones: Mutex<Vec<(u64, String)>>,
        /// Entidades creadas por spawn: id -> spec recibido.
        spawns: Mutex<std::collections::HashMap<u64, crate::bridge::SpawnSpec>>,
        /// Siguiente id de spawn (empieza lejos de los ids de escena).
        next_spawn_id: Mutex<u64>,
        /// Entidades desactivadas por set_active.
        inactivas: Mutex<std::collections::HashSet<u64>>,
        /// Entidades marcadas con DontDestroyOnLoad.
        marcadas: Mutex<std::collections::HashSet<u64>>,
        /// `.so.json` por guid (paquete 2): el falso conoce un asset.
        so_json: Mutex<std::collections::HashMap<String, String>>,
    }

    impl crate::bridge::SceneBridge for FakeBridge {
        fn get_transform(&self, entity_id: u64) -> Option<TransformFfi> {
            if entity_id != 7 {
                return None;
            }
            *self.almacen.lock().unwrap_or_else(|e| e.into_inner())
        }

        fn set_transform(&self, entity_id: u64, transform: TransformFfi) -> bool {
            if entity_id != 7 {
                return false;
            }
            *self.almacen.lock().unwrap_or_else(|e| e.into_inner()) = Some(transform);
            true
        }

        /// El lote del puente falso: la única entidad que conoce (la
        /// 7) y solo si ya tiene transformada guardada.
        fn all_transforms(&self) -> Vec<(u64, TransformFfi)> {
            match *self.almacen.lock().unwrap_or_else(|e| e.into_inner()) {
                Some(t) => vec![(7, t)],
                None => Vec::new(),
            }
        }

        fn request_scene_load(&self, name: &str) -> Result<(), SceneLoadRejection> {
            if name == self.acepta {
                Ok(())
            } else {
                Err(SceneLoadRejection::NotFound(format!(
                    "escena no encontrada: '{name}'"
                )))
            }
        }

        fn active_scene_name(&self) -> Option<String> {
            Some(self.acepta.to_string())
        }

        fn available_scenes(&self) -> Vec<String> {
            vec!["Nivel1".to_string(), "Nivel2".to_string()]
        }

        fn animator_play(&self, entity_id: u64, clip: &str) -> bool {
            if entity_id != 7 {
                return false;
            }
            self.animaciones
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((entity_id, clip.to_string()));
            true
        }

        fn spawn_entity(&self, spec: &crate::bridge::SpawnSpec) -> Option<u64> {
            // Padre válido: raíz (0), la entidad 7 del mundo de
            // juguete o una entidad ya spawneada (jerarquía real
            // para la consulta DDOL por subárbol).
            if spec.parent_id != 0
                && spec.parent_id != 7
                && !self
                    .spawns
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains_key(&spec.parent_id)
            {
                return None; // padre inexistente en este mundo de juguete
            }
            let mut next = self.next_spawn_id.lock().unwrap_or_else(|e| e.into_inner());
            let id = *next;
            *next += 1;
            self.spawns
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, spec.clone());
            Some(id)
        }

        fn destroy_entity(&self, entity_id: u64) -> bool {
            self.spawns
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&entity_id)
                .is_some()
        }

        fn dont_destroy_on_load(&self, entity_id: u64) -> bool {
            if !self.spawns.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&entity_id) {
                return false;
            }
            self.marcadas
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(entity_id);
            true
        }

        fn is_dont_destroy_on_load(&self, entity_id: u64) -> Option<bool> {
            // Sube por `parent_id` del spec de spawn, como el motor
            // sube por `parent`: marcada ella o un ancestro.
            let spawns = self.spawns.lock().unwrap_or_else(|e| e.into_inner());
            if !spawns.contains_key(&entity_id) {
                return None;
            }
            let marcadas = self.marcadas.lock().unwrap_or_else(|e| e.into_inner());
            let mut actual = entity_id;
            let mut visitados = std::collections::HashSet::new();
            loop {
                if marcadas.contains(&actual) {
                    return Some(true);
                }
                if !visitados.insert(actual) {
                    return Some(false);
                }
                match spawns.get(&actual).map(|s| s.parent_id) {
                    Some(padre) if padre != 0 && spawns.contains_key(&padre) => {
                        actual = padre;
                    }
                    _ => return Some(false),
                }
            }
        }

        fn create_empty_entity(&self, name: &str) -> Option<u64> {
            let mut next = self.next_spawn_id.lock().unwrap_or_else(|e| e.into_inner());
            let id = *next;
            *next += 1;
            // Entidad vacía (paquete 4): sin modelo ni script, para que
            // `destroy_entity` y `dont_destroy_on_load` la traten como
            // una entidad viva más del falso.
            let spec = crate::bridge::SpawnSpec {
                name: if name.is_empty() { "Entity".to_string() } else { name.to_string() },
                model: String::new(),
                script: String::new(),
                parent_id: 0,
                position: [0.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                color: [0.0, 0.0, 0.0],
                has_color: false,
                physics: crate::bridge::SPAWN_PHYSICS_NONE,
            };
            self.spawns
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, spec);
            Some(id)
        }

        fn scriptable_object_json(&self, guid: &str) -> Option<String> {
            self.so_json
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(guid)
                .cloned()
        }

        fn set_entity_active(&self, entity_id: u64, active: bool) -> bool {
            if !self.spawns.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&entity_id) {
                return false;
            }
            let mut inactivas = self.inactivas.lock().unwrap_or_else(|e| e.into_inner());
            if active {
                inactivas.remove(&entity_id);
            } else {
                inactivas.insert(entity_id);
            }
            true
        }

        fn entity_count(&self) -> Option<usize> {
            Some(self.spawns.lock().unwrap_or_else(|e| e.into_inner()).len())
        }

        fn physics_counts(&self) -> Option<(usize, usize)> {
            let n = self.spawns.lock().unwrap_or_else(|e| e.into_inner()).len();
            Some((n, n))
        }
    }

    fn install_fake() -> MutexGuard<'static, ()> {
        let guard = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut so = std::collections::HashMap::new();
        so.insert(
            "11112222333344445555666677778888".to_string(),
            "{\"guid\":\"11112222333344445555666677778888\",\"objects\":[{\"fileID\":123,\"class\":\"DatosPrueba\",\"fields\":{\"puntos\":42}}]}".to_string(),
        );
        crate::bridge::register_scene_bridge(Box::new(FakeBridge {
            acepta: "Nivel1",
            almacen: Mutex::new(None),
            animaciones: Mutex::new(Vec::new()),
            spawns: Mutex::new(std::collections::HashMap::new()),
            next_spawn_id: Mutex::new(100),
            inactivas: Mutex::new(std::collections::HashSet::new()),
            marcadas: Mutex::new(std::collections::HashSet::new()),
            so_json: Mutex::new(so),
        }));
        guard
    }

    fn restore() {
        crate::bridge::register_scene_bridge(Box::new(crate::bridge::NullBridge));
    }

    /// Ida y vuelta completa del contrato FFI: un puntero a `TransformFfi`
    /// escrito por Rust debe leerse de vuelta idéntico desde el lado C#.
    #[test]
    fn get_y_set_transform_round_trip_por_ffi() {
        let _g = install_fake();

        let original = TransformFfi {
            position: [4.0, 5.0, 6.0],
            rotation: [0.1, 0.2, 0.3, 0.9],
            scale: [2.0, 2.0, 2.0],
        };
        let rc = unsafe { set_transform(7, &original as *const TransformFfi) };
        assert_eq!(rc, BRIDGE_OK);

        let mut leido = TransformFfi {
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [0.0; 3],
        };
        let rc = unsafe { get_transform(7, &mut leido as *mut TransformFfi) };
        assert_eq!(rc, BRIDGE_OK);
        // Comparación byte a byte: cualquier hueco de padding introducido por
        // un `#[repr(C)]` mal puesto rompería esta igualdad.
        assert_eq!(
            unsafe { std::slice::from_raw_parts(&original as *const _ as *const u8, 40) },
            unsafe { std::slice::from_raw_parts(&leido as *const _ as *const u8, 40) }
        );

        // Entidad inexistente: error tipado, no basura en el buffer.
        let mut no_tocada = TransformFfi {
            position: [9.0; 3],
            rotation: [0.0; 4],
            scale: [1.0; 3],
        };
        let rc = unsafe { get_transform(999, &mut no_tocada as *mut TransformFfi) };
        assert_eq!(rc, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(no_tocada.position, [9.0; 3], "el buffer no debe modificarse");

        restore();
    }

    /// El lote completo por FFI: consulta de tamaño, lectura del
    /// lote, devolución modificada y lectura por la vía individual.
    #[test]
    fn lote_transforms_round_trip_por_ffi() {
        let _g = install_fake();

        let original = TransformFfi {
            position: [4.0, 5.0, 6.0],
            rotation: [0.1, 0.2, 0.3, 0.9],
            scale: [2.0, 2.0, 2.0],
        };
        assert_eq!(
            unsafe { set_transform(7, &original as *const TransformFfi) },
            BRIDGE_OK
        );

        // 1) Consulta: cap == 0 devuelve el total sin tocar punteros.
        let total = unsafe {
            get_transforms_batch(std::ptr::null_mut(), std::ptr::null_mut(), 0)
        };
        assert_eq!(total, 1, "el puente falso solo conoce la entidad 7");

        // 2) Lectura real del lote.
        let mut ids: [u64; 4] = [0; 4];
        let mut data: [TransformFfi; 4] = [TransformFfi {
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [0.0; 3],
        }; 4];
        let total = unsafe {
            get_transforms_batch(ids.as_mut_ptr(), data.as_mut_ptr(), ids.len())
        };
        assert_eq!(total, 1);
        assert_eq!(ids[0], 7);
        assert_eq!(data[0], original);

        // 3) Devolución del lote con la posición movida.
        data[0].position = [40.0, 50.0, 60.0];
        let aplicados = unsafe { set_transforms_batch(ids.as_ptr(), data.as_ptr(), 1) };
        assert_eq!(aplicados, 1);

        // 4) Lo escrito se ve por la vía de una sola entidad.
        let mut leido = TransformFfi {
            position: [0.0; 3],
            rotation: [0.0; 4],
            scale: [0.0; 3],
        };
        assert_eq!(
            unsafe { get_transform(7, &mut leido as *mut TransformFfi) },
            BRIDGE_OK
        );
        assert_eq!(leido, data[0]);

        // 5) Contrato: puntero nulo con count > 0 es error; count
        //    == 0 es llamada vacía legítima.
        assert_eq!(
            unsafe { set_transforms_batch(std::ptr::null(), data.as_ptr(), 1) },
            BRIDGE_ERR_NULL_PTR
        );
        assert_eq!(
            unsafe { set_transforms_batch(ids.as_ptr(), data.as_ptr(), 0) },
            0
        );

        restore();
    }

    #[test]
    fn punteros_nulos_no_provocan_segfault() {
        let _g = install_fake();
        assert_eq!(unsafe { get_transform(7, std::ptr::null_mut()) }, BRIDGE_ERR_NULL_PTR);
        assert_eq!(unsafe { set_transform(7, std::ptr::null()) }, BRIDGE_ERR_NULL_PTR);
        assert_eq!(unsafe { scene_load(std::ptr::null()) }, BRIDGE_ERR_NULL_PTR);
        assert_eq!(unsafe { scene_active_name(std::ptr::null_mut(), 64) }, BRIDGE_ERR_NULL_PTR);
        assert_eq!(unsafe { scene_name_at(0, std::ptr::null_mut(), 64) }, BRIDGE_ERR_NULL_PTR);
        assert_eq!(unsafe { animator_play(7, std::ptr::null()) }, BRIDGE_ERR_NULL_PTR);
        restore();
    }

    #[test]
    fn animator_play_llega_al_puente_con_entidad_y_clip() {
        let _g = install_fake();

        let clip = std::ffi::CString::new("Saludar").unwrap();
        assert_eq!(unsafe { animator_play(7, clip.as_ptr()) }, BRIDGE_OK);
        // Entidad desconocida para el puente: NOT_FOUND, sin registrar nada.
        assert_eq!(unsafe { animator_play(999, clip.as_ptr()) }, BRIDGE_ERR_NOT_FOUND);

        restore();
    }

    /// El layout de `SpawnSpecFfi` es el contrato con `SpawnSpecData` en
    /// C# (`LayoutKind.Sequential`): punteros primero, u64 después, los
    /// arrays de f32, el i32 y el u8 al final; si alguien reordena un
    /// campo, este test rompe antes de que C# lea basura en silencio.
    #[test]
    fn spawn_spec_ffi_layout_es_el_contrato() {
        use std::mem::{offset_of, size_of};
        assert_eq!(offset_of!(SpawnSpecFfi, name), 0);
        assert_eq!(offset_of!(SpawnSpecFfi, model), 8);
        assert_eq!(offset_of!(SpawnSpecFfi, script), 16);
        assert_eq!(offset_of!(SpawnSpecFfi, parent_id), 24);
        assert_eq!(offset_of!(SpawnSpecFfi, position), 32);
        assert_eq!(offset_of!(SpawnSpecFfi, rotation), 44);
        assert_eq!(offset_of!(SpawnSpecFfi, scale), 60);
        assert_eq!(offset_of!(SpawnSpecFfi, color), 72);
        assert_eq!(offset_of!(SpawnSpecFfi, physics), 84);
        assert_eq!(offset_of!(SpawnSpecFfi, has_color), 88);
        assert_eq!(size_of::<SpawnSpecFfi>(), 96);
    }

    fn spec_valido() -> SpawnSpecFfi {
        SpawnSpecFfi {
            name: std::ptr::null(),
            model: std::ptr::null(),
            script: std::ptr::null(),
            parent_id: 0,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            color: [0.0; 3],
            physics: crate::bridge::SPAWN_PHYSICS_DYNAMIC,
            has_color: 0,
        }
    }

    /// El saneamiento del spec: lo no finito y la escala a cero se
    /// rechazan enteros; el cuaternión degenerado se sustituye por la
    /// identidad; las cadenas ilegibles o sin NUL en la cota rechazan.
    #[test]
    fn spawn_sanea_el_spec_antes_del_puente() {
        let ok = sanitize_spawn_spec(&spec_valido()).expect("spec válido");
        assert_eq!(ok.position, [1.0, 2.0, 3.0]);
        assert_eq!(ok.name, "");
        assert_eq!(ok.physics, crate::bridge::SPAWN_PHYSICS_DYNAMIC);

        let mut nan = spec_valido();
        nan.position[1] = f32::NAN;
        assert!(sanitize_spawn_spec(&nan).is_none());

        let mut escala_cero = spec_valido();
        escala_cero.scale[0] = 0.0;
        assert!(sanitize_spawn_spec(&escala_cero).is_none());

        let mut fisica_rara = spec_valido();
        fisica_rara.physics = 9;
        assert!(sanitize_spawn_spec(&fisica_rara).is_none());

        let mut quat_roto = spec_valido();
        quat_roto.rotation = [0.0; 4];
        let saneado = sanitize_spawn_spec(&quat_roto).expect("quat degenerado se sustituye");
        assert_eq!(saneado.rotation, [0.0, 0.0, 0.0, 1.0]);

        // Cadena sin NUL dentro de la cota: ilegible, no truncable.
        let larga = vec![b'a'; MAX_SPAWN_STR_LEN + 10];
        assert!(unsafe { read_spawn_str(larga.as_ptr() as *const c_char) }.is_err());
        // NULL = ausente, no error.
        assert_eq!(unsafe { read_spawn_str(std::ptr::null()) }, Ok(None));
        let nombre = std::ffi::CString::new("Muro").unwrap();
        assert_eq!(
            unsafe { read_spawn_str(nombre.as_ptr()) },
            Ok(Some("Muro".to_string()))
        );
    }

    /// Ida y vuelta del spawn por el FFI: crea, cuenta, desactiva,
    /// reactiva y destruye contra el puente falso, con los códigos de la
    /// casa en cada paso y en cada ausencia.
    #[test]
    fn entity_spawn_ciclo_completo_por_ffi() {
        let _g = install_fake();

        assert_eq!(unsafe { entity_spawn(std::ptr::null()) }, 0);
        let mut invalido = spec_valido();
        invalido.scale = [0.0, 1.0, 1.0];
        assert_eq!(unsafe { entity_spawn(&invalido) }, 0);

        let nombre = std::ffi::CString::new("Muro_3").unwrap();
        let modelo = std::ffi::CString::new("sphere").unwrap();
        let mut spec = spec_valido();
        spec.name = nombre.as_ptr();
        spec.model = modelo.as_ptr();
        let id = unsafe { entity_spawn(&spec) };
        assert_eq!(id, 100, "el puente falso asigna desde 100");
        assert_eq!(unsafe { entity_count() }, 1);

        let (mut bodies, mut colliders) = (-1, -1);
        assert_eq!(
            unsafe { entity_physics_counts(&mut bodies, &mut colliders) },
            BRIDGE_OK
        );
        assert_eq!((bodies, colliders), (1, 1));
        // Salidas NULL toleradas: solo se escribe la que se pasa.
        assert_eq!(
            unsafe { entity_physics_counts(std::ptr::null_mut(), &mut colliders) },
            BRIDGE_OK
        );

        assert_eq!(unsafe { entity_set_active(id, 0) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_set_active(id, 1) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_set_active(999, 1) }, BRIDGE_ERR_NOT_FOUND);

        assert_eq!(unsafe { entity_destroy(id) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_destroy(id) }, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(unsafe { entity_count() }, 0);

        // Padre inexistente: el puente lo rechaza y el FFI devuelve 0.
        let mut huerfano = spec_valido();
        huerfano.parent_id = 4242;
        assert_eq!(unsafe { entity_spawn(&huerfano) }, 0);

        restore();
    }

    /// DontDestroyOnLoad por el FFI: marca una entidad viva (idempotente)
    /// y rechaza la inexistente con el código de la casa. La consulta
    /// responde 1 en la raíz marcada y en su hijo sin flag propio
    /// (subárbol superviviente), 0 en la no marcada y NOT_FOUND en
    /// la inexistente.
    #[test]
    fn entity_dont_destroy_on_load_marca_y_rechaza() {
        let _g = install_fake();

        let id = unsafe { entity_spawn(&spec_valido()) };
        assert_ne!(id, 0, "el spawn debe crear la entidad");
        let mut spec_hijo = spec_valido();
        spec_hijo.parent_id = id;
        let hijo = unsafe { entity_spawn(&spec_hijo) };
        assert_ne!(hijo, 0, "el hijo debe nacer bajo la raíz");
        let suelta = unsafe { entity_spawn(&spec_valido()) };
        assert_ne!(suelta, 0);

        assert_eq!(unsafe { entity_is_dont_destroy_on_load(id) }, 0, "sin marcar aún");
        assert_eq!(unsafe { entity_dont_destroy_on_load(id) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_dont_destroy_on_load(id) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_dont_destroy_on_load(999) }, BRIDGE_ERR_NOT_FOUND);

        assert_eq!(unsafe { entity_is_dont_destroy_on_load(id) }, 1, "raíz marcada");
        assert_eq!(unsafe { entity_is_dont_destroy_on_load(hijo) }, 1, "hijo de raíz marcada");
        assert_eq!(unsafe { entity_is_dont_destroy_on_load(suelta) }, 0, "no marcada");
        assert_eq!(
            unsafe { entity_is_dont_destroy_on_load(999) },
            BRIDGE_ERR_NOT_FOUND,
            "inexistente no es «no marcada»"
        );

        restore();
    }

    /// Entidad vacía por el FFI (paquete 4): el nombre crea una
    /// entidad viva (destruible y marcable), el puntero nulo y el
    /// UTF-8 inválido se rechazan con 0.
    #[test]
    fn create_empty_entity_crea_y_rechaza() {
        let _g = install_fake();

        let nombre = "HijoDeCodigo";
        let id = unsafe {
            create_empty_entity(nombre.as_ptr() as *const c_char, nombre.len())
        };
        assert_ne!(id, 0, "la entidad vacía debe crearse con id");
        assert_eq!(unsafe { entity_dont_destroy_on_load(id) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_destroy(id) }, BRIDGE_OK);
        assert_eq!(unsafe { entity_destroy(id) }, BRIDGE_ERR_NOT_FOUND);

        assert_eq!(unsafe { create_empty_entity(std::ptr::null(), 0) }, 0);
        let invalido: [u8; 2] = [0xC3, 0x28];
        assert_eq!(
            unsafe { create_empty_entity(invalido.as_ptr() as *const c_char, invalido.len()) },
            0
        );

        restore();
    }

    /// ScriptableObject por el FFI (paquete 2): el guid conocido devuelve
    /// su `.so.json` con el protocolo de sonda de tamaño, y el
    /// desconocido se rechaza con el código de la casa.
    #[test]
    fn scriptable_object_json_devuelve_y_rechaza() {
        let _g = install_fake();

        let guid = "11112222333344445555666677778888";
        let esperado = "{\"guid\":\"11112222333344445555666677778888\",\"objects\":[{\"fileID\":123,\"class\":\"DatosPrueba\",\"fields\":{\"puntos\":42}}]}";
        let n = unsafe {
            scriptable_object_json(
                guid.as_ptr() as *const c_char,
                guid.len(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(n, esperado.len() as i32);
        let mut exacto = vec![0 as c_char; esperado.len() + 1];
        let r = unsafe {
            scriptable_object_json(
                guid.as_ptr() as *const c_char,
                guid.len(),
                exacto.as_mut_ptr(),
                exacto.len(),
            )
        };
        assert_eq!(r, esperado.len() as i32);
        let s = unsafe { CStr::from_ptr(exacto.as_ptr()) }.to_str().unwrap();
        assert_eq!(s, esperado);

        let otro = "00000000000000000000000000000000";
        let r = unsafe {
            scriptable_object_json(
                otro.as_ptr() as *const c_char,
                otro.len(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(r, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(
            unsafe { scriptable_object_json(std::ptr::null(), 0, std::ptr::null_mut(), 0) },
            BRIDGE_ERR_NULL_PTR
        );

        restore();
    }

    #[test]
    fn scene_load_acepta_y_rechaza_con_codigos_distintos() {
        let _g = install_fake();

        let ok = std::ffi::CString::new("Nivel1").unwrap();
        assert_eq!(unsafe { scene_load(ok.as_ptr()) }, BRIDGE_OK);

        let falta = std::ffi::CString::new("NoExiste").unwrap();
        assert_eq!(unsafe { scene_load(falta.as_ptr()) }, BRIDGE_ERR_NOT_FOUND);

        restore();
    }

    /// El bucle real que usará C#: preguntar tamaño con `cap = 0`, reservar y
    /// volver a pedir. Comprueba que el tamaño anunciado es suficiente.
    #[test]
    fn scene_active_name_negocia_el_tamano_del_buffer() {
        let _g = install_fake();

        let needed = unsafe { scene_active_name(std::ptr::null_mut(), 0) };
        assert_eq!(needed, "Nivel1".len() as i32);

        let mut chico = [0i8; 3];
        assert_eq!(
            unsafe { scene_active_name(chico.as_mut_ptr(), chico.len()) },
            BRIDGE_ERR_BUFFER_TOO_SMALL
        );

        let mut buf = vec![0i8; needed as usize + 1];
        let written = unsafe { scene_active_name(buf.as_mut_ptr(), buf.len()) };
        assert_eq!(written, needed);
        let texto = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
        assert_eq!(texto, "Nivel1", "el buffer debe quedar terminado en NUL");

        restore();
    }

    #[test]
    fn scene_count_y_scene_name_at_enumeran_el_proyecto() {
        let _g = install_fake();

        assert_eq!(unsafe { scene_count() }, 2);

        let mut buf = vec![0i8; 64];
        let written = unsafe { scene_name_at(1, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(written, "Nivel2".len() as i32);
        let texto = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
        assert_eq!(texto, "Nivel2");

        assert_eq!(
            unsafe { scene_name_at(9, buf.as_mut_ptr(), buf.len()) },
            BRIDGE_ERR_NOT_FOUND
        );
        assert_eq!(
            unsafe { scene_name_at(-1, buf.as_mut_ptr(), buf.len()) },
            BRIDGE_ERR_NOT_FOUND
        );

        restore();
    }

    /// El layout de `InputDataFfi` es el contrato con `InputData` en C#
    /// (`LayoutKind.Sequential`): si alguien reordena o cambia un tipo, este
    /// test rompe antes de que el puente lea basura en silencio.
    #[test]
    fn input_data_ffi_layout_es_el_contrato() {
        use std::mem::{offset_of, size_of};
        assert_eq!(offset_of!(InputDataFfi, move_x), 0);
        assert_eq!(offset_of!(InputDataFfi, move_z), 4);
        assert_eq!(offset_of!(InputDataFfi, jump), 8);
        assert_eq!(offset_of!(InputDataFfi, run), 9);
        // `camera` vive en el relleno histórico: no desplaza a nadie.
        assert_eq!(offset_of!(InputDataFfi, camera), 10);
        assert_eq!(offset_of!(InputDataFfi, mouse_x), 12);
        assert_eq!(offset_of!(InputDataFfi, mouse_y), 16);
        assert_eq!(offset_of!(InputDataFfi, mouse_left_held), 20);
        assert_eq!(offset_of!(InputDataFfi, mouse_left_down), 21);
        assert_eq!(offset_of!(InputDataFfi, mouse_left_up), 22);
        assert_eq!(offset_of!(InputDataFfi, buttons_up), 292);
        assert_eq!(offset_of!(InputDataFfi, mouse_delta_x), 296);
        assert_eq!(offset_of!(InputDataFfi, mouse_delta_y), 300);
        assert_eq!(offset_of!(InputDataFfi, mouse_scroll_x), 304);
        assert_eq!(offset_of!(InputDataFfi, mouse_scroll_y), 308);
        assert_eq!(offset_of!(InputDataFfi, mouse_buttons), 312);
        assert_eq!(offset_of!(InputDataFfi, mouse_buttons_down), 316);
        assert_eq!(offset_of!(InputDataFfi, mouse_buttons_up), 320);
        assert_eq!(offset_of!(InputDataFfi, keys_held), 328);
        assert_eq!(offset_of!(InputDataFfi, keys_down), 344);
        assert_eq!(offset_of!(InputDataFfi, keys_up), 360);
        assert_eq!(size_of::<InputDataFfi>(), 376);
    }

    /// Con el layout heredado activo, `get_input` escribe SOLO el prefijo
    /// de 12 bytes: el resto del buffer (que en un C# viejo es pila
    /// gestionada ajena al struct) queda intacto. Es la regresión del
    /// segfault del binario puro sin argumentos: el `InputData` viejo de
    /// la DLL recibía los 24 bytes actuales y el frame de `Update` quedaba
    /// corrupto.
    #[test]
    fn get_input_heredado_no_desborda_el_buffer() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previo = get_input_state();
        set_input_state(InputDataFfi {
            move_x: 1.0,
            move_z: -1.0,
            jump: 1,
            run: 0,
            camera: 0,
            mouse_x: 800.0,
            mouse_y: 500.0,
            mouse_left_held: 1,
            mouse_left_down: 1,
            mouse_left_up: 0,
            ..Default::default()
        });
        set_legacy_input_layout(true);
        // Canario 0xAA en todo el destino: solo deben cambiar los 12
        // primeros bytes, y con los valores del prefijo heredado.
        let mut buf = [0xAAu8; 24];
        let rc = unsafe { get_input(buf.as_mut_ptr() as *mut InputDataFfi) };
        set_legacy_input_layout(false);
        set_input_state(previo);
        assert_eq!(rc, BRIDGE_OK);
        assert_eq!(&buf[0..4], &1.0f32.to_ne_bytes());
        assert_eq!(&buf[4..8], &(-1.0f32).to_ne_bytes());
        assert_eq!(buf[8], 1);
        assert_eq!(buf[9], 0);
        assert!(
            buf[LEGACY_INPUT_DATA_LEN..].iter().all(|&b| b == 0xAA),
            "get_input heredado escribió más allá del prefijo de {LEGACY_INPUT_DATA_LEN} bytes"
        );
    }

    /// Sin el modo heredado, `get_input` escribe el struct completo de
    /// 24 bytes, ratón incluido.
    #[test]
    fn get_input_actual_escribe_el_struct_completo() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previo = get_input_state();
        set_input_state(InputDataFfi {
            move_x: 0.0,
            move_z: 0.0,
            jump: 0,
            run: 0,
            camera: 0,
            mouse_x: 800.0,
            mouse_y: 500.0,
            mouse_left_held: 1,
            mouse_left_down: 0,
            mouse_left_up: 1,
            ..Default::default()
        });
        set_legacy_input_layout(false);
        set_input_v3_layout(true);
        let mut buf = [0u8; std::mem::size_of::<InputDataFfi>()];
        let rc = unsafe { get_input(buf.as_mut_ptr() as *mut InputDataFfi) };
        set_input_v3_layout(false);
        set_input_state(previo);
        assert_eq!(rc, BRIDGE_OK);
        let written = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const InputDataFfi) };
        assert_eq!(written.mouse_x, 800.0);
        assert_eq!(written.mouse_y, 500.0);
        assert_eq!(written.mouse_left_held, 1);
        assert_eq!(written.mouse_left_up, 1);
    }

    /// Sin marcador v3, `get_input` escribe SOLO el prefijo v2 de 296 bytes:
    /// un managed de la generación anterior reserva exactamente ese tamaño.
    #[test]
    fn get_input_v2_escribe_solo_el_prefijo_de_296() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previo = get_input_state();
        set_input_state(InputDataFfi {
            move_x: 0.0,
            move_z: 0.0,
            jump: 0,
            run: 0,
            camera: 0,
            mouse_x: 800.0,
            mouse_y: 500.0,
            mouse_left_held: 1,
            mouse_left_down: 0,
            mouse_left_up: 1,
            ..Default::default()
        });
        set_legacy_input_layout(false);
        set_input_v3_layout(false);
        let mut buf = [0xAAu8; std::mem::size_of::<InputDataFfi>()];
        let rc = unsafe { get_input(buf.as_mut_ptr() as *mut InputDataFfi) };
        set_input_state(previo);
        assert_eq!(rc, BRIDGE_OK);
        assert!(
            buf[V2_INPUT_DATA_LEN..].iter().all(|&b| b == 0xAA),
            "sin marcador v3 get_input escribió más allá de los {V2_INPUT_DATA_LEN} bytes"
        );
        let written = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const InputDataFfi) };
        assert_eq!(written.mouse_x, 800.0);
        assert_eq!(written.mouse_y, 500.0);
        assert_eq!(written.mouse_left_held, 1);
        assert_eq!(written.mouse_left_up, 1);
    }

    /// Con `InputV3Marker` presente, `get_input` escribe el struct completo
    /// de 376 bytes con los campos nuevos.
    #[test]
    fn get_input_v3_escribe_el_struct_completo() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previo = get_input_state();
        set_input_state(InputDataFfi {
            mouse_delta_x: 12.5,
            mouse_delta_y: -7.25,
            mouse_scroll_x: 1.0,
            mouse_scroll_y: -2.0,
            mouse_buttons: 5,
            mouse_buttons_down: 1,
            mouse_buttons_up: 4,
            keys_held: [0x1122_3344_5566_7788, 0x99AA],
            keys_down: [0x1, 0x2],
            keys_up: [0x3, 0x4],
            ..Default::default()
        });
        set_legacy_input_layout(false);
        set_input_v3_layout(true);
        let mut buf = [0u8; std::mem::size_of::<InputDataFfi>()];
        let rc = unsafe { get_input(buf.as_mut_ptr() as *mut InputDataFfi) };
        set_input_v3_layout(false);
        set_input_state(previo);
        assert_eq!(rc, BRIDGE_OK);
        let written = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const InputDataFfi) };
        assert_eq!(written.mouse_delta_x, 12.5);
        assert_eq!(written.mouse_delta_y, -7.25);
        assert_eq!(written.mouse_scroll_x, 1.0);
        assert_eq!(written.mouse_scroll_y, -2.0);
        assert_eq!(written.mouse_buttons, 5);
        assert_eq!(written.mouse_buttons_down, 1);
        assert_eq!(written.mouse_buttons_up, 4);
        assert_eq!(written.keys_held, [0x1122_3344_5566_7788, 0x99AA]);
        assert_eq!(written.keys_down, [0x1, 0x2]);
        assert_eq!(written.keys_up, [0x3, 0x4]);
    }

    /// El FFI del punto de interacción publica y limpia el global que la
    /// app entrega al Renderer: ida y vuelta exacta de los dos vec4,
    /// radio negativo clampado y no finitos descartados sin tocar el
    /// valor anterior. La publicación esférica deja la forma a cero
    /// (discriminador 0); la de caja la rellena con el discriminador 1.
    #[test]
    fn interaccion_publica_limpia_y_sanea() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previo = get_interaction_point_state();

        unsafe { graph_set_interaction_point(37.5, 0.3, -1.25, 1.9) };
        assert_eq!(
            get_interaction_point_state(),
            [37.5, 0.3, -1.25, 1.9, 0.0, 0.0, 0.0, 0.0]
        );

        // Radio negativo: se clampa a cero, la posición sí se acepta.
        unsafe { graph_set_interaction_point(1.0, 2.0, 3.0, -2.0) };
        assert_eq!(
            get_interaction_point_state(),
            [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );

        // Un NaN no debe envenenar el global: se descarta la llamada.
        unsafe { graph_set_interaction_point(f32::NAN, 0.0, 0.0, 1.0) };
        assert_eq!(
            get_interaction_point_state(),
            [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );

        // Caja: el punto lleva el centro (radio a cero) y la forma los
        // semiejes, el yaw y el discriminador 1.
        unsafe { graph_set_interaction_box(37.5, 0.3, -1.25, 2.1, 1.6, 0.5) };
        assert_eq!(
            get_interaction_point_state(),
            [37.5, 0.3, -1.25, 0.0, 2.1, 1.6, 0.5, 1.0]
        );

        // Semieje negativo clampado; NaN en el yaw descarta la llamada.
        unsafe { graph_set_interaction_box(1.0, 2.0, 3.0, -2.0, 1.0, 0.0) };
        assert_eq!(
            get_interaction_point_state(),
            [1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0, 1.0]
        );
        unsafe { graph_set_interaction_box(9.0, 9.0, 9.0, 1.0, 1.0, f32::NAN) };
        assert_eq!(
            get_interaction_point_state(),
            [1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0, 1.0]
        );

        // Y publicar la esfera después de la caja apaga la caja: el
        // último publicador define la forma, sin residuos.
        unsafe { graph_set_interaction_point(5.0, 0.0, 5.0, 1.0) };
        assert_eq!(
            get_interaction_point_state(),
            [5.0, 0.0, 5.0, 1.0, 0.0, 0.0, 0.0, 0.0]
        );

        unsafe { graph_clear_interaction_point() };
        assert_eq!(
            get_interaction_point_state(),
            glass_core::shader_graph::INTERACTION_GLOBALS_INACTIVE
        );

        set_interaction_point_state(previo);
    }

    /// Sin puente instalado, `NullBridge` debe degradar a "no disponible" y no
    /// a un pánico que tumbe el proceso entero desde código C#.
    #[test]
    fn null_bridge_degrada_sin_panico() {
        let _g = FFI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        restore();

        let nombre = std::ffi::CString::new("Nivel1").unwrap();
        assert_eq!(unsafe { scene_load(nombre.as_ptr()) }, BRIDGE_ERR_BRIDGE);
        assert_eq!(unsafe { scene_active_name(std::ptr::null_mut(), 0) }, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(unsafe { scene_count() }, BRIDGE_ERR_NOT_FOUND);

        // Instanciación sin puente: degrada a 0 / NOT_FOUND, sin pánico.
        assert_eq!(unsafe { entity_spawn(&spec_valido()) }, 0);
        assert_eq!(unsafe { entity_destroy(7) }, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(unsafe { entity_set_active(7, 1) }, BRIDGE_ERR_NOT_FOUND);
        assert_eq!(unsafe { entity_count() }, BRIDGE_ERR_NOT_FOUND);
        let (mut b, mut c) = (-7, -7);
        assert_eq!(
            unsafe { entity_physics_counts(&mut b, &mut c) },
            BRIDGE_ERR_NOT_FOUND
        );
        assert_eq!((b, c), (-7, -7), "sin puente no se tocan las salidas");
    }
}

/// Vértice de malla UI en el puente (repr C, 36 bytes con pad).
#[repr(C)]
pub struct UiMeshVertexFfi {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub u: f32,
    pub v: f32,
    pub _pad: f32,
}

#[no_mangle]
/// # Safety
/// `vertices`/`indices` deben apuntar a `vertex_count`/
/// `index_count` elementos válidos (o ser nulos con conteo 0);
/// `texture_name` debe ser una cadena C válida o nula.
pub unsafe extern "C" fn ui_set_custom_mesh(
    entity_id: u64,
    vertices: *const UiMeshVertexFfi,
    vertex_count: u32,
    indices: *const u32,
    index_count: u32,
    texture_name: *const std::ffi::c_char,
) -> i32 {
    let verts: Vec<glass_core::ui_mesh::UiMeshVertex> =
        if vertices.is_null() || vertex_count == 0 {
            Vec::new()
        } else {
            // SAFETY: el contrato del puente garantiza el rango.
            let slice = unsafe { std::slice::from_raw_parts(vertices, vertex_count as usize) };
            slice
                .iter()
                .map(|v| glass_core::ui_mesh::UiMeshVertex {
                    x: v.x,
                    y: v.y,
                    r: v.r,
                    g: v.g,
                    b: v.b,
                    a: v.a,
                    u: v.u,
                    v: v.v,
                })
                .collect()
        };
    let idx: Vec<u32> = if indices.is_null() || index_count == 0 {
        Vec::new()
    } else {
        // SAFETY: el contrato del puente garantiza el rango.
        unsafe { std::slice::from_raw_parts(indices, index_count as usize) }.to_vec()
    };
    let textura = if texture_name.is_null() {
        String::new()
    } else {
        // SAFETY: cadena C válida según el contrato.
        unsafe { std::ffi::CStr::from_ptr(texture_name) }
            .to_string_lossy()
            .into_owned()
    };
    if crate::bridge::ui_set_custom_mesh(entity_id, verts, idx, textura) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}

#[no_mangle]
/// # Safety
/// No dereferencia punteros; la invoca el host C# inicializado.
pub unsafe extern "C" fn ui_clear_custom_mesh(entity_id: u64) -> i32 {
    if crate::bridge::ui_clear_custom_mesh(entity_id) {
        BRIDGE_OK
    } else {
        BRIDGE_ERR_NOT_FOUND
    }
}
