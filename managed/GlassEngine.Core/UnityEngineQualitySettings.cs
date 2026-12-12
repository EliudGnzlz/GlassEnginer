namespace UnityEngine;

/// <summary>Tipo de sombras en tiempo real (UnityEngine.ShadowQuality).</summary>
public enum ShadowQuality
{
    Disable = 0,
    HardOnly = 1,
    All = 2,
}

/// <summary>Resolución de los mapas de sombra.</summary>
public enum ShadowResolution
{
    Low = 0,
    Medium = 1,
    High = 2,
    VeryHigh = 3,
}

/// <summary>Modo global de filtrado anisotrópico.</summary>
public enum AnisotropicFiltering
{
    Disable = 0,
    Enable = 1,
    ForceEnable = 2,
}

/// <summary>Espacio de color activo.</summary>
public enum ColorSpace
{
    Uninitialized = -1,
    Gamma = 0,
    Linear = 1,
}

/// <summary>Número de huesos que influyen en cada vértice.</summary>
public enum SkinWeights
{
    OneBone = 1,
    TwoBones = 2,
    FourBones = 4,
    Unlimited = 255,
}

/// <summary>Modo de shadowmask.</summary>
public enum ShadowmaskMode
{
    Shadowmask = 0,
    DistanceShadowmask = 1,
}

/// <summary>Proyección de sombras.</summary>
public enum ShadowProjection
{
    CloseFit = 0,
    StableFit = 1,
}

/// <summary>
/// Interfaz de los ajustes de calidad, como en Unity: niveles
/// cambiables en runtime. Divergencia v1: el motor aún no tiene
/// presets de calidad por proyecto, así que hay un solo nivel
/// ("Default") y los valores viven en respaldo local sin efecto
/// GPU todavía; leerlos y escribirlos es fiel, aplicarlos al
/// render queda anotado.
/// </summary>
public sealed class QualitySettings : Object
{
    private static int s_nivel;
    private static int s_vSyncCount = 1;
    private static int s_antiAliasing;
    private static float s_shadowDistance = 150f;
    private static int s_pixelLightCount = 1;
    private static float s_lodBias = 1f;

    /// <summary>Número de niveles de calidad (v1: uno).</summary>
    public static int count => 1;

    /// <summary>Nombres de los niveles (v1: solo "Default").</summary>
    public static string[] names => new[] { "Default" };

    /// <summary>Espacio de color activo (v1: Linear).</summary>
    public static ColorSpace activeColorSpace => ColorSpace.Linear;

    /// <summary>Sincronizaciones verticales entre frames.</summary>
    public static int vSyncCount
    {
        get => s_vSyncCount;
        set => s_vSyncCount = value < 0 ? 0 : value;
    }

    /// <summary>Nivel de MSAA (0, 2, 4 u 8 en Unity).</summary>
    public static int antiAliasing
    {
        get => s_antiAliasing;
        set => s_antiAliasing = value < 0 ? 0 : value;
    }

    /// <summary>Distancia de dibujo de sombras.</summary>
    public static float shadowDistance
    {
        get => s_shadowDistance;
        set => s_shadowDistance = value < 0f ? 0f : value;
    }

    /// <summary>Tipo de sombras en tiempo real.</summary>
    public static ShadowQuality shadows { get; set; } = ShadowQuality.All;

    /// <summary>Resolución de los mapas de sombra.</summary>
    public static ShadowResolution shadowResolution { get; set; } = ShadowResolution.High;

    /// <summary>Número de cascadas de sombra.</summary>
    public static int shadowCascades { get; set; } = 4;

    /// <summary>Modo de shadowmask.</summary>
    public static ShadowmaskMode shadowmaskMode { get; set; } = ShadowmaskMode.DistanceShadowmask;

    /// <summary>Proyección de sombras.</summary>
    public static ShadowProjection shadowProjection { get; set; } = ShadowProjection.StableFit;

    /// <summary>Luces por píxel máximas.</summary>
    public static int pixelLightCount
    {
        get => s_pixelLightCount;
        set => s_pixelLightCount = value < 0 ? 0 : value;
    }

    /// <summary>Filtrado anisotrópico global.</summary>
    public static AnisotropicFiltering anisotropicFiltering { get; set; } =
        AnisotropicFiltering.Enable;

    /// <summary>Sesgo de LOD.</summary>
    public static float lodBias
    {
        get => s_lodBias;
        set => s_lodBias = value;
    }

    /// <summary>Nivel máximo de LOD.</summary>
    public static int maximumLODLevel { get; set; }

    /// <summary>Huesos por vértice.</summary>
    public static SkinWeights skinWeights { get; set; } = SkinWeights.FourBones;

    /// <summary>Reflejos en tiempo real.</summary>
    public static bool realtimeReflectionProbes { get; set; } = true;

    /// <summary>Partículas suaves.</summary>
    public static bool softParticles { get; set; }

    /// <summary>Presupuesto de raycast de partículas.</summary>
    public static int particleRaycastBudget { get; set; } = 4096;

    /// <summary>Factor DPI de escalado de resolución.</summary>
    public static float resolutionScalingFixedDPIFactor { get; set; } = 1f;

    /// <summary>Nivel de calidad actual.</summary>
    public static int GetQualityLevel() => s_nivel;

    /// <summary>Cambia el nivel de calidad (acotado a los niveles existentes).</summary>
    public static void SetQualityLevel(int index, bool applyExpensiveChanges = true)
    {
        s_nivel = index < 0 ? 0 : index >= count ? count - 1 : index;
    }

    /// <summary>Sube un nivel de calidad si se puede.</summary>
    public static void IncreaseLevel(bool applyExpensiveChanges = true) =>
        SetQualityLevel(s_nivel + 1, applyExpensiveChanges);

    /// <summary>Baja un nivel de calidad si se puede.</summary>
    public static void DecreaseLevel(bool applyExpensiveChanges = true) =>
        SetQualityLevel(s_nivel - 1, applyExpensiveChanges);
}
