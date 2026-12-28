using System;
using System.Runtime.InteropServices;

namespace GlassEngine.Core.Interop;

// ---------------------------------------------------------------------------
// Materiales: mismo patron reverse-P/Invoke que las demas fronteras.
// Orden identico a la struct MaterialBridgeCallbacks de Rust.
// Codigos comunes: 0 = ok, -1 = no encontrado, -2 = puntero nulo,
// -3 = buffer corto, -4 = puente no conectado.
// Los handles son u32 (24 bits indice, 8 bits generacion); 0 nunca es valido.
// ---------------------------------------------------------------------------

/// <summary>
/// Devuelve el handle (u32 reinterpretado como i32) del material compartido del
/// rango indicado de la entidad, o 0 si no existe. El valor NO es un codigo de error.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialGetSharedDelegate(ulong entityId, uint range);

/// <summary>
/// Devuelve el handle (u32 reinterpretado como i32) de la instancia del rango
/// indicado, creandola si no existia; 0 si no se pudo. El valor NO es un codigo de error.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialGetInstanceDelegate(ulong entityId, uint range);

/// <summary>
/// Escribe en el buffer el nombre del activo del material compartido. Con capacidad 0
/// devuelve el tamano necesario en bytes. Codigos: -1 no encontrado o sin nombre,
/// -2 puntero nulo, -3 buffer corto, -4 puente no conectado.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialGetSharedNameDelegate(uint handle, IntPtr buffer, UIntPtr capacity);

/// <summary>
/// Escribe en el buffer el JSON completo del material. Con capacidad 0 devuelve el
/// tamano necesario. Codigos: -1 handle obsoleto o no encontrado, -2 puntero nulo,
/// -3 buffer corto, -4 puente no conectado.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialGetJsonDelegate(uint handle, IntPtr buffer, UIntPtr capacity);

/// <summary>
/// Asigna por nombre de activo el material compartido del rango. Devuelve 0 si ok,
/// -1 si la entidad, el rango o el activo no existen, -2 puntero nulo, -4 puente no conectado.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialSetSharedDelegate(ulong entityId, uint range, IntPtr nameUtf8, UIntPtr nameLen);

/// <summary>
/// Fusiona un JSON parcial sobre el material del handle. Devuelve 0 si ok, -1 si el
/// handle es obsoleto o el JSON se rechazo, -2 puntero nulo, -4 puente no conectado.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialSetJsonDelegate(uint handle, IntPtr jsonUtf8, UIntPtr jsonLen);

/// <summary>
/// Libera una instancia. Devuelve 1 si se libero, 0 si el handle no era una instancia,
/// -1 si no se encontro.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialReleaseInstanceDelegate(uint handle);

/// <summary>
/// Devuelve el numero de rangos de material de la entidad, o un valor negativo
/// (-1 no encontrado, -4 puente no conectado).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialRangeCountDelegate(ulong entityId);

/// <summary>
/// Escribe el ultimo mensaje de error del puente de materiales. Con capacidad 0
/// devuelve el tamano necesario. Codigos: -2 puntero nulo, -3 buffer corto,
/// -4 puente no conectado.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialLastErrorDelegate(IntPtr buffer, UIntPtr capacity);

/// <summary>Handle del material compartido por nombre de activo, o 0.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialGetByNameDelegate(IntPtr nameUtf8, UIntPtr nameLen);

/// <summary>Color MaterialPropertyBlock por indice (-1 = todo el
/// renderer); has=0 limpia. Anadido al final de la tabla (.147).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MaterialSetPropertyColorDelegate(
    ulong entityId, int range, int has, float r, float g, float b, float a);

/// <summary>Colores por vértice (Mesh.colors32): count colores RGBA f32.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MeshSetVertexColorsDelegate(ulong entityId, int shared, IntPtr rgba, UIntPtr count);

/// <summary>Vértices de la malla de la entidad (0 si no hay).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int MeshVertexCountDelegate(ulong entityId);
