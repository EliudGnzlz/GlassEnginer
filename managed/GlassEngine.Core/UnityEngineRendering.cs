namespace UnityEngine.Rendering
{
    /// <summary>Modo de proyección de sombras (valores de Unity).</summary>
    public enum ShadowCastingMode
    {
        Off = 0,
        On = 1,
        TwoSided = 2,
        ShadowsOnly = 3,
    }

    /// <summary>Uso de sondas de luz (valores de Unity).</summary>
    public enum LightProbeUsage
    {
        Off = 0,
        BlendProbes = 1,
        UseProxyVolume = 2,
        CustomProvided = 3,
    }

    /// <summary>Uso de sondas de reflexión (valores de Unity).</summary>
    public enum ReflectionProbeUsage
    {
        Off = 0,
        BlendProbes = 1,
        BlendProbesAndSkybox = 2,
        Simple = 3,
    }

    /// <summary>Interacción con máscaras de sprite (valores de Unity).</summary>
    public enum SpriteMaskInteraction
    {
        None = 0,
        VisibleInsideMask = 1,
        VisibleOutsideMask = 2,
    }
}
