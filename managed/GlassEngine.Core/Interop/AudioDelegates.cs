using System;
using System.Runtime.InteropServices;

namespace GlassEngine.Core.Interop;

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio2DDelegate(IntPtr clipNameUtf8, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio3DDelegate(IntPtr clipNameUtf8, float posX, float posY, float posZ, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping);

// Con bus (auditoría C6): espejo de glass_audio_play_2d_on_bus / _3d_on_bus.
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio2DOnBusDelegate(IntPtr clipNameUtf8, IntPtr busNameUtf8, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio3DOnBusDelegate(IntPtr clipNameUtf8, IntPtr busNameUtf8, float posX, float posY, float posZ, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetAudioSourcePositionDelegate(ulong handle, float posX, float posY, float posZ);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetListenerTransformDelegate(float posX, float posY, float posZ, float rotX, float rotY, float rotZ, float rotW);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate void StopAudioDelegate(ulong handle);
    public delegate void PauseAudioDelegate(ulong handle);
    public delegate void ResumeAudioDelegate(ulong handle);

// Fachada F2: espejo de glass_audio_clip_info (metadatos del clip).
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
[return: MarshalAs(UnmanagedType.U1)] public delegate bool AudioClipInfoDelegate(IntPtr clipNameUtf8, out float durationSecs, out ulong samples, out uint channels, out uint frequency);

/// <summary>
/// Filtros de una fuente tal como cruzan el puente (.150). Espejo
/// exacto de <c>FiltrosFuenteFfi</c> en Rust: flags 1 low-pass,
/// 2 high-pass, 4 distorsión, 8 reverb, 16 eco.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public struct FiltrosFuenteFfi
{
    public uint Flags;
    public float LowCutoff;
    public float LowQ;
    public float HighCutoff;
    public float HighQ;
    public float DistortionLevel;
    public float ReverbDecayTime;
    public float ReverbRoom;
    public float ReverbLevel;
    public float ReverbDecayHfRatio;
    public float EchoDelayMs;
    public float EchoDecayRatio;
    public float EchoDryMix;
    public float EchoWetMix;
}

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio2DOnBusFiltrosDelegate(IntPtr clipNameUtf8, IntPtr busNameUtf8, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping, in FiltrosFuenteFfi filtros);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong PlayAudio3DOnBusFiltrosDelegate(IntPtr clipNameUtf8, IntPtr busNameUtf8, float posX, float posY, float posZ, float volume, float pitch, [MarshalAs(UnmanagedType.U1)] bool looping, in FiltrosFuenteFfi filtros);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetSourceFiltersDelegate(ulong handle, in FiltrosFuenteFfi filtros);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetListenerFiltersDelegate(in FiltrosFuenteFfi filtros);
