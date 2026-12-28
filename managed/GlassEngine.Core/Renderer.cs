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

// Espejo local por indice de material (-1 = todo el renderer), como
// Unity: SetPropertyBlock COPIA el bloque al fijarlo y null lo limpia.
// El color (_BaseColor/_Color) viaja al motor y reemplaza el albedo
// de ese renderer/indice en el dibujo (.147); el resto del bloque
// sigue en respaldo local (divergencia declarada).
private readonly System.Collections.Generic.Dictionary<int, MaterialPropertyBlock>
    _propertyBlocks = new();

public virtual void SetPropertyBlock(MaterialPropertyBlock? properties) =>
    FijarPropertyBlock(properties, -1);

/// <summary>Lee el bloque de propiedades en el destino dado.</summary>
public virtual void GetPropertyBlock(MaterialPropertyBlock destination) =>
    LeerPropertyBlock(destination, -1);

/// <summary>Bloque de propiedades por índice de material.</summary>
public virtual void SetPropertyBlock(MaterialPropertyBlock? properties, int materialIndex)
{
    if (materialIndex < 0) return;
    FijarPropertyBlock(properties, materialIndex);
}

/// <summary>Lee el bloque por índice de material.</summary>
public virtual void GetPropertyBlock(MaterialPropertyBlock destination, int materialIndex) =>
    LeerPropertyBlock(destination, materialIndex);

private void FijarPropertyBlock(MaterialPropertyBlock? properties, int indice)
{
    // Indice invalido: ni espejo local ni GPU, para que GetPropertyBlock
    // nunca devuelva un bloque que el motor no acepto.
    if (indice < -1) return;
    if (properties is null)
    {
        _propertyBlocks.Remove(indice);
        EmpujarColorGpu(indice, null);
        return;
    }
    var copia = new MaterialPropertyBlock();
    properties.CopiarA(copia);
    _propertyBlocks[indice] = copia;
    EmpujarColorGpu(indice, copia);
}

private void LeerPropertyBlock(MaterialPropertyBlock destination, int indice)
{
    if (_propertyBlocks.TryGetValue(indice, out var bloque))
        bloque.CopiarA(destination);
    else
        destination.Clear();
}

private void EmpujarColorGpu(int indice, MaterialPropertyBlock? bloque)
{
    // Renderer aun sin entidad (creado suelto, no se dibuja): el espejo
    // local queda y el empuje ocurre al fijar de nuevo ya en escena.
    ulong entidad = EntityId != 0 ? EntityId : (gameObject?.EntityId ?? 0);
    if (entidad == 0) return;
    if (bloque is not null && bloque.IntentarColorGpu(out var color))
        GlassEngine.Core.RuntimeBridge.MaterialSetPropertyColor(
            entidad, indice, true, color.r, color.g, color.b, color.a);
    else
        GlassEngine.Core.RuntimeBridge.MaterialSetPropertyColor(
            entidad, indice, false, 0f, 0f, 0f, 0f);
}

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
