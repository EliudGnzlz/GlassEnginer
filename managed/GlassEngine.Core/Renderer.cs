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
}
