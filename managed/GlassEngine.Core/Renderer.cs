namespace UnityEngine;

/// <summary>
/// Base comun de los componentes de dibujado (MeshRenderer, SkinnedMeshRenderer).
/// Como en Unity, deriva de Component (no de Behaviour) y lleva su propio
/// <see cref="enabled"/>, independiente del estado activo del GameObject.
/// </summary>
public class Renderer : Component
{
    // Respaldo local de enabled; el puente aun no expone la visibilidad del dibujado.
    private bool _enabled = true;

    /// <summary>
    /// Si el renderer esta habilitado. Por defecto true.
    /// Divergencia v1: el valor solo se guarda en un respaldo local. Ponerlo a false
    /// NO oculta la malla, porque el motor aun no consulta <see cref="enabled"/> para dibujar.
    /// </summary>
    public bool enabled
    {
        get => _enabled;
        set => _enabled = value;
    }

    /// <summary>Índice de lightmap horneado (-1 sin lightmap), como en Unity.</summary>
    public int lightmapIndex { get; set; } = -1;
    public int realtimeLightmapIndex { get; set; } = -1;
    public Vector4 lightmapScaleOffset { get; set; } = new Vector4(1f, 1f, 0f, 0f);
    public Vector4 realtimeLightmapScaleOffset { get; set; } = new Vector4(1f, 1f, 0f, 0f);

private Material? _material;
private Material? _sharedMaterial;

/// <summary>Material de instancia del renderer (respaldo local en v1).</summary>
public virtual Material? material
{
    get => _material;
    set => _material = value;
}

/// <summary>Material compartido del renderer (respaldo local en v1).</summary>
public virtual Material? sharedMaterial
{
    get => _sharedMaterial;
    set => _sharedMaterial = value;
}

/// <summary>Array de materiales de instancia; en v1 expone como máximo un elemento.</summary>
public virtual Material[] materials
{
    get => _material is null ? System.Array.Empty<Material>() : new Material[] { _material };
    set => _material = (value is { Length: > 0 }) ? value[0] : null;
}

/// <summary>Array de materiales compartidos; en v1 expone como máximo un elemento.</summary>
public virtual Material[] sharedMaterials
{
    get => _sharedMaterial is null ? System.Array.Empty<Material>() : new Material[] { _sharedMaterial };
    set => _sharedMaterial = (value is { Length: > 0 }) ? value[0] : null;
}

private MaterialPropertyBlock? _propertyBlock;

/// <summary>
/// Bloque de propiedades del renderer (respaldo local v1, sin
/// efecto GPU todavía).
/// </summary>
public virtual void SetPropertyBlock(MaterialPropertyBlock? properties) =>
    _propertyBlock = properties;

/// <summary>Lee el bloque de propiedades en el destino dado.</summary>
public virtual void GetPropertyBlock(MaterialPropertyBlock destination) =>
    _propertyBlock?.CopiarA(destination);

/// <summary>Bloque de propiedades por índice de material (respaldo v1).</summary>
public virtual void SetPropertyBlock(MaterialPropertyBlock? properties, int materialIndex) =>
    _propertyBlock = properties;

/// <summary>Lee el bloque por índice de material (respaldo v1).</summary>
public virtual void GetPropertyBlock(MaterialPropertyBlock destination, int materialIndex) =>
    _propertyBlock?.CopiarA(destination);

/// <summary>Si el renderer está visible (respaldo v1).</summary>
public virtual bool isVisible => enabled;

/// <summary>Modo de sombras (respaldo v1).</summary>
public UnityEngine.Rendering.ShadowCastingMode shadowCastingMode { get; set; }

/// <summary>Recibir sombras (respaldo v1).</summary>
public bool receiveShadows { get; set; } = true;

/// <summary>Orden de dibujo (respaldo v1).</summary>
public int sortingOrder { get; set; }

/// <summary>Capa de ordenación (respaldo v1).</summary>
public string sortingLayerName { get; set; } = "Default";

/// <summary>Id de capa de ordenación (respaldo v1).</summary>
public int sortingLayerID { get; set; }

/// <summary>Prioridad de render (respaldo v1).</summary>
public int rendererPriority { get; set; }

/// <summary>Sonda de luz (respaldo v1).</summary>
public UnityEngine.Rendering.LightProbeUsage lightProbeUsage { get; set; }

/// <summary>Sonda de reflexión (respaldo v1).</summary>
public UnityEngine.Rendering.ReflectionProbeUsage reflectionProbeUsage { get; set; }

/// <summary>Ancla de sondas (respaldo v1).</summary>
public Transform? probeAnchor { get; set; }

/// <summary>Bounds del renderer (respaldo: transform).</summary>
public virtual Bounds bounds =>
    new Bounds(gameObject != null ? transform.position : Vector3.zero, Vector3.one);

/// <summary>Bounds locales (respaldo v1).</summary>
public virtual Bounds localBounds => new Bounds(Vector3.zero, Vector3.one);

/// <summary>Recalcula los bounds locales desde la malla, como Unity
/// (MeshRenderer.ResetLocalBounds). El motor no cachea bounds
/// locales propios: localBounds se deriva al leer, así que
/// restablecer es no-op funcional.</summary>
public virtual void ResetLocalBounds() { }

/// <summary>Recalcula los bounds mundiales, como Unity.</summary>
public virtual void ResetBounds() { }

/// <summary>Oclusión dinámica permitida (respaldo v1).</summary>
public bool allowOcclusionWhenDynamic { get; set; } = true;
}
