using System;

namespace UnityEngine;

/// <summary>
/// Componente para mallas deformables (skinning). No gestiona materiales por si
/// mismo: delega la superficie completa en el MeshRenderer hermano de la entidad.
/// </summary>
public sealed class SkinnedMeshRenderer : Component
{
    // Respaldo local de updateWhenOffscreen; el puente aun no expone la propiedad.
    private bool _updateWhenOffscreen;

    // MeshRenderer hermano de la misma entidad; null si no existe.
    private MeshRenderer? Hermano => GetComponent<MeshRenderer>();

    /// <summary>
    /// Si la malla se sigue actualizando aunque quede fuera de la pantalla.
    /// </summary>
    public bool updateWhenOffscreen
    {
        get => _updateWhenOffscreen;
        set => _updateWhenOffscreen = value;
    }

    /// <summary>
    /// Material instanciado del rango 0; delegado en el MeshRenderer hermano.
    /// Sin hermano la lectura devuelve null y la escritura no hace nada.
    /// </summary>
    public Material? material
    {
        get => Hermano?.material;
        set
        {
            MeshRenderer? hermano = Hermano;
            if (hermano is null)
            {
                return;
            }

            hermano.material = value;
        }
    }

    /// <summary>
    /// Materiales instanciados de todos los rangos; delegado en el MeshRenderer hermano.
    /// Sin hermano la lectura devuelve un arreglo vacio y la escritura no hace nada.
    /// </summary>
    public Material[] materials
    {
        get => Hermano?.materials ?? Array.Empty<Material>();
        set
        {
            MeshRenderer? hermano = Hermano;
            if (hermano is null)
            {
                return;
            }

            hermano.materials = value;
        }
    }

    /// <summary>
    /// Material compartido del rango 0; delegado en el MeshRenderer hermano.
    /// Sin hermano la lectura devuelve null y la escritura no hace nada.
    /// </summary>
    public Material? sharedMaterial
    {
        get => Hermano?.sharedMaterial;
        set
        {
            MeshRenderer? hermano = Hermano;
            if (hermano is null)
            {
                return;
            }

            hermano.sharedMaterial = value;
        }
    }

    /// <summary>
    /// Materiales compartidos de todos los rangos; delegado en el MeshRenderer hermano.
    /// Sin hermano la lectura devuelve un arreglo vacio y la escritura no hace nada.
    /// </summary>
    public Material[] sharedMaterials
    {
        get => Hermano?.sharedMaterials ?? Array.Empty<Material>();
        set
        {
            MeshRenderer? hermano = Hermano;
            if (hermano is null)
            {
                return;
            }

            hermano.sharedMaterials = value;
        }
    }
}
