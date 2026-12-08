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
}
