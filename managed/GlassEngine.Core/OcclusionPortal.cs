namespace UnityEngine;

/// <summary>
/// Portal de oclusión de Unity: volumen que, abierto, deja ver a
/// través de él en el culling de oclusión horneado; cerrado,
/// oculta lo que hay detrás (puertas). El motor no hornea
/// oclusión todavía: el componente guarda su estado como Unity
/// (open/center/size) para que los scripts que lo sincronizan
/// (p. ej. puertas) corran igual; el efecto visual de oclusión
/// queda declarado como hueco.
/// </summary>
public class OcclusionPortal : Component
{
    /// <summary>Si el portal está abierto (deja ver a través).</summary>
    public bool open { get; set; } = true;

    /// <summary>Centro del volumen en espacio local.</summary>
    public Vector3 center { get; set; } = Vector3.zero;

    /// <summary>Tamaño del volumen en espacio local.</summary>
    public Vector3 size { get; set; } = Vector3.one;
}
