using System;
using System.Collections.Generic;
using UnityEngine;
using GlassEngine.Core;

namespace UnityEngine;

/// <summary>
/// Componente que expone los materiales de la malla de la entidad.
/// Cada rango (submalla) tiene un material compartido y, opcionalmente, una instancia propia.
/// </summary>
public class MeshRenderer : Renderer
{
    // Numero de rangos (submallas) de la entidad; 0 si no hay malla o el puente no responde.
    private int RangeCount => RuntimeBridge.MaterialRangeCount(EntityId);

    // Construye un Material a partir de un handle; null si el handle es 0 o el material no es valido.
    private Material? MaterialDesdeHandle(uint handle, bool esInstancia, string? baseName)
    {
        if (handle == 0)
        {
            return null;
        }

        string nombre;
        if (esInstancia)
        {
            nombre = baseName is null ? "Material (Instance)" : $"{baseName} (Instance)";
        }
        else
        {
            nombre = baseName ?? "Material";
        }

        var mat = new Material(handle, nombre, baseName, esInstancia);
        mat.Refresh();
        return mat.IsValid ? mat : null;
    }

    // Nombre de activo de un material compartido; null si esta respaldado por instancia (glTF).
    private string? NombreCompartido(uint handle) => RuntimeBridge.MaterialGetSharedName(handle);

    // Crea (u obtiene) la instancia del rango indicado.
    private Material? InstanciaDeRango(uint rango)
    {
        uint handle = RuntimeBridge.MaterialGetInstance(EntityId, rango);
        if (handle == 0)
        {
            return null;
        }

        string? baseName = NombreCompartido(RuntimeBridge.MaterialGetShared(EntityId, rango));
        return MaterialDesdeHandle(handle, true, baseName);
    }

    // Obtiene el material compartido del rango indicado.
    private Material? CompartidoDeRango(uint rango)
    {
        uint handle = RuntimeBridge.MaterialGetShared(EntityId, rango);
        if (handle == 0)
        {
            return null;
        }

        string? nombre = NombreCompartido(handle);
        if (nombre is null)
        {
            // Compartido respaldado por instancia (por ejemplo, materiales importados de glTF).
            return MaterialDesdeHandle(handle, true, null);
        }

        return MaterialDesdeHandle(handle, false, nombre);
    }

    // Libera la instancia del rango indicado si existe, sin tocar el compartido.
    private void LiberarInstanciaDeRango(uint rango)
    {
        uint handle = RuntimeBridge.MaterialGetInstance(EntityId, rango);
        if (handle != 0)
        {
            RuntimeBridge.MaterialReleaseInstance(handle);
        }
    }

    // Copia el JSON de un material sobre la instancia del rango indicado.
    private void AplicarJsonAInstancia(uint rango, Material valor)
    {
        uint handle = RuntimeBridge.MaterialGetInstance(EntityId, rango);
        if (handle == 0)
        {
            RuntimeBridge.Log(1, $"MeshRenderer: no se pudo obtener la instancia del rango {rango} (entidad {EntityId}).");
            return;
        }

        int rc = RuntimeBridge.MaterialSetJson(handle, valor.JsonCompleto());
        if (rc != 0)
        {
            RuntimeBridge.Log(1, $"MeshRenderer: fallo al asignar material en rango {rango} (entidad {EntityId}): {RuntimeBridge.MaterialLastError()}");
        }
    }

    /// <summary>
    /// Material instanciado del rango 0. Al leerlo se crea la instancia si no existia.
    /// </summary>
    public override Material? material
    {
        get
        {
            if (!RuntimeBridge.MaterialBridgeAvailable || RangeCount == 0)
            {
                return null;
            }

            return InstanciaDeRango(0);
        }
        set
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                RuntimeBridge.Log(1, "MeshRenderer.material: puente de materiales no conectado.");
                return;
            }

            if (value is null)
            {
                if (RangeCount > 0)
                {
                    LiberarInstanciaDeRango(0);
                }
                return;
            }

            if (RangeCount == 0)
            {
                RuntimeBridge.Log(1, $"MeshRenderer.material: la entidad {EntityId} no tiene rangos de malla.");
                return;
            }

            AplicarJsonAInstancia(0, value);
        }
    }

    /// <summary>
    /// Materiales instanciados de todos los rangos. Devuelve una copia.
    /// </summary>
    public override Material[] materials
    {
        get
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                return Array.Empty<Material>();
            }

            int count = RangeCount;
            if (count <= 0)
            {
                return Array.Empty<Material>();
            }

            var lista = new List<Material>(count);
            for (int i = 0; i < count; i++)
            {
                Material? mat = InstanciaDeRango((uint)i);
                if (mat is not null)
                {
                    lista.Add(mat);
                }
            }
            return lista.ToArray();
        }
        set
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                RuntimeBridge.Log(1, "MeshRenderer.materials: puente de materiales no conectado.");
                return;
            }

            int count = RangeCount;

            if (value is null)
            {
                for (int i = 0; i < count; i++)
                {
                    LiberarInstanciaDeRango((uint)i);
                }
                return;
            }

            int limite = Math.Min(value.Length, count);
            for (int i = 0; i < limite; i++)
            {
                Material? mat = value[i];
                if (mat is null)
                {
                    RuntimeBridge.Log(1, $"MeshRenderer.materials: elemento {i} es null; se ignora.");
                    continue;
                }

                AplicarJsonAInstancia((uint)i, mat);
            }
        }
    }

    /// <summary>
    /// Material compartido del rango 0.
    /// </summary>
    public override Material? sharedMaterial
    {
        get
        {
            if (!RuntimeBridge.MaterialBridgeAvailable || RangeCount == 0)
            {
                return null;
            }

            return CompartidoDeRango(0);
        }
        set
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                RuntimeBridge.Log(1, "MeshRenderer.sharedMaterial: puente de materiales no conectado.");
                return;
            }

            if (value is null)
            {
                RuntimeBridge.Log(1, "MeshRenderer.sharedMaterial: asignar null no esta soportado.");
                return;
            }

            if (value.BaseName is null)
            {
                RuntimeBridge.Log(1, "MeshRenderer.sharedMaterial: el material no tiene nombre de activo; no se puede asignar como compartido.");
                return;
            }

            int rc = RuntimeBridge.MaterialSetShared(EntityId, 0, value.BaseName);
            if (rc != 0)
            {
                RuntimeBridge.Log(1, $"MeshRenderer.sharedMaterial: fallo al asignar '{value.BaseName}' (entidad {EntityId}): {RuntimeBridge.MaterialLastError()}");
            }
        }
    }

    /// <summary>
    /// Materiales compartidos de todos los rangos. Devuelve una copia.
    /// </summary>
    public override Material[] sharedMaterials
    {
        get
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                return Array.Empty<Material>();
            }

            int count = RangeCount;
            if (count <= 0)
            {
                return Array.Empty<Material>();
            }

            var lista = new List<Material>(count);
            for (int i = 0; i < count; i++)
            {
                Material? mat = CompartidoDeRango((uint)i);
                if (mat is not null)
                {
                    lista.Add(mat);
                }
            }
            return lista.ToArray();
        }
        set
        {
            if (!RuntimeBridge.MaterialBridgeAvailable)
            {
                RuntimeBridge.Log(1, "MeshRenderer.sharedMaterials: puente de materiales no conectado.");
                return;
            }

            if (value is null)
            {
                RuntimeBridge.Log(1, "MeshRenderer.sharedMaterials: asignar null no esta soportado.");
                return;
            }

            int limite = Math.Min(value.Length, RangeCount);
            for (int i = 0; i < limite; i++)
            {
                Material? mat = value[i];
                string? baseName = mat?.BaseName;
                if (mat is null || baseName is null)
                {
                    RuntimeBridge.Log(1, $"MeshRenderer.sharedMaterials: elemento {i} es null o no tiene nombre de activo; se ignora.");
                    continue;
                }

                int rc = RuntimeBridge.MaterialSetShared(EntityId, (uint)i, baseName);
                if (rc != 0)
                {
                    RuntimeBridge.Log(1, $"MeshRenderer.sharedMaterials: fallo al asignar '{baseName}' en rango {i} (entidad {EntityId}): {RuntimeBridge.MaterialLastError()}");
                }
            }
        }
    }

    /// <summary>Streams de vértices adicionales (respaldo v1).</summary>
    public Mesh? additionalVertexStreams { get; set; }

    /// <summary>Escala en el lightmap (respaldo v1).</summary>
    public float scaleInLightmap { get; set; } = 1f;

    /// <summary>Recibir GI (respaldo v1).</summary>
    public ReceiveGI receiveGI { get; set; }

    /// <summary>Índice de lightmap (respaldo v1).</summary>
    public int lightmapIndex { get; set; } = -1;

    /// <summary>Escala/desplazamiento del lightmap (respaldo v1).</summary>
    public Vector4 lightmapScaleOffset { get; set; } = new Vector4(1f, 1f, 0f, 0f);
}

/// <summary>Recepción de iluminación global (valores de Unity).</summary>
public enum ReceiveGI
{
    Lightmaps = 1,
    LightProbes = 2,
}
