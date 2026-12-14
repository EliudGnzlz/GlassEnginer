// managed/GlassEngine.Core/Interop/InputDelegates.cs
using System;
using System.Runtime.InteropServices;

namespace GlassEngine.Core.Interop;

// Espejo de `InputDataFfi` en Rust (crates/glass_scripting/src/bindings.rs):
// mismo orden y mismos tipos; el layout secuencial debe producir los mismos
// offsets. Layout actualizado (bytes):
//  0   MoveX
//  4   MoveZ
//  8   Jump
//  9   Run
//  10  Camera
//  12  MouseX
//  16  MouseY
//  20  MouseLeftHeld
//  21  MouseLeftDown
//  22  MouseLeftUp
//  24  AxisCount
//  28  Axes (32 floats)
//  156 AxesRaw (32 floats)
//  284 Buttons
//  288 ButtonsDown
//  292 ButtonsUp
//  296 MouseDeltaX (f32, px ventana, +derecha)
//  300 MouseDeltaY (f32, px ventana, +abajo)
//  304 MouseScrollX (f32, líneas, +derecha)
//  308 MouseScrollY (f32, líneas, +arriba/adelante)
//  312 MouseButtons (u32, bit0 izq, bit1 der, bit2 central, held)
//  316 MouseButtonsDown (u32, bordes)
//  320 MouseButtonsUp (u32, bordes)
//  324 relleno
//  328 KeysHeld [u64;2]
//  344 KeysDown [u64;2]
//  360 KeysUp [u64;2]
//  Tamaño total: 376 bytes
[StructLayout(LayoutKind.Sequential, Pack = 8)]
public struct InputData
{
    public float MoveX; // -1.0 (A/Left) .. +1.0 (D/Right)
    public float MoveZ; // -1.0 (S/Down) .. +1.0 (W/Up)
    public byte Jump;   // 1 if Space pressed
    public byte Run;    // 1 if Shift pressed
    public byte Camera; // 1 si V está pulsada (cambio de cámara Plat3D).
    public float MouseX; // Ratón en píxeles del offscreen (espacio del Canvas)
    public float MouseY;
    public byte MouseLeftHeld; // 1 mientras el botón izquierdo está pulsado
    public byte MouseLeftDown; // 1 solo en el frame de la pulsación (borde)
    public byte MouseLeftUp;   // 1 solo en el frame de la liberación (borde)

    // --- Input v2: ejes configurables ---
    public int AxisCount;

    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)]
    public float[] Axes;

    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)]
    public float[] AxesRaw;

    public uint Buttons;
    public uint ButtonsDown;
    public uint ButtonsUp;

    // --- Input v3: ratón y teclado completo ---
    public float MouseDeltaX;
    public float MouseDeltaY;
    public float MouseScrollX;
    public float MouseScrollY;

    public uint MouseButtons;
    public uint MouseButtonsDown;
    public uint MouseButtonsUp;

    // Relleno explícito para mantener KeysHeld en offset 328.
    public uint MouseButtonPadding;

    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 2)]
    public ulong[] KeysHeld;

    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 2)]
    public ulong[] KeysDown;

    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 2)]
    public ulong[] KeysUp;
}

/// <summary>
/// Pregunta al host cuántos ejes configurables hay disponibles.
/// </summary>
public delegate int InputAxisCountDelegate();

/// <summary>
/// Pregunta al host el nombre del eje en el índice dado. Escribe el nombre
/// (UTF-8, sin terminador) en buffer y devuelve los bytes escritos, o -1
/// si el índice no existe.
/// </summary>
public delegate int InputAxisNameDelegate(int index, byte[] buffer, int bufferLength);

/// <summary>
/// Callbacks del host para consultar metadatos de ejes configurables.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public struct InputAxesCallbacks
{
    public IntPtr Count;
    public IntPtr Name;
}

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetInputDelegate(out InputData input);
