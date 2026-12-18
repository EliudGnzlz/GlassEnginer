using System;
using System.Collections.Generic;

namespace UnityEngine;

/// <summary>
/// Malla como contenedor de datos, como en Unity. Divergencia v1:
/// los arrays viven en respaldo local; crear una Mesh por código y
/// asignarla a un MeshFilter/MeshCollider todavía no cambia lo
/// dibujado ni lo colisionado (eso exige puente de mallas
/// dinámicas, frente aparte). Los datos y los bounds sí son fieles.
/// </summary>
public class Mesh : Object
{
    private Vector3[] _vertices = Array.Empty<Vector3>();
    private Vector3[] _normals = Array.Empty<Vector3>();
    private Vector2[] _uv = Array.Empty<Vector2>();
    private int[] _triangles = Array.Empty<int>();
    private Color32[] _colors32 = Array.Empty<Color32>();
    private Color[] _colors = Array.Empty<Color>();
    private Vector4[] _tangents = Array.Empty<Vector4>();
    private Bounds _bounds;

    /// <summary>Colores por vértice (32 bits), como en Unity.</summary>
    public Color32[] colors32
    {
        get => _colors32;
        set => _colors32 = value ?? Array.Empty<Color32>();
    }

    /// <summary>Colores por vértice, como en Unity.</summary>
    public Color[] colors
    {
        get => _colors;
        set => _colors = value ?? Array.Empty<Color>();
    }

    /// <summary>Tangentes por vértice, como en Unity.</summary>
    public Vector4[] tangents
    {
        get => _tangents;
        set => _tangents = value ?? Array.Empty<Vector4>();
    }

    /// <summary>Posiciones de los vértices.</summary>
    public Vector3[] vertices
    {
        get => _vertices;
        set
        {
            _vertices = value ?? Array.Empty<Vector3>();
            RecalculateBounds();
        }
    }

    /// <summary>Normales de los vértices.</summary>
    public Vector3[] normals
    {
        get => _normals;
        set => _normals = value ?? Array.Empty<Vector3>();
    }

    /// <summary>Coordenadas UV principales.</summary>
    public Vector2[] uv
    {
        get => _uv;
        set => _uv = value ?? Array.Empty<Vector2>();
    }

    /// <summary>Índices de triángulos.</summary>
    public int[] triangles
    {
        get => _triangles;
        set => _triangles = value ?? Array.Empty<int>();
    }

    /// <summary>Número de vértices.</summary>
    public int vertexCount => _vertices.Length;

    /// <summary>Número de submallas (v1: una si hay triángulos).</summary>
    public int subMeshCount => _triangles.Length > 0 ? 1 : 0;

    /// <summary>Caja envolvente en espacio local.</summary>
    public Bounds bounds
    {
        get => _bounds;
        set => _bounds = value;
    }

    /// <summary>Vacía la malla.</summary>
    public void Clear()
    {
        _vertices = Array.Empty<Vector3>();
        _normals = Array.Empty<Vector3>();
        _uv = Array.Empty<Vector2>();
        _triangles = Array.Empty<int>();
        _bounds = new Bounds(Vector3.zero, Vector3.zero);
    }

    /// <summary>Recalcula los bounds desde los vértices.</summary>
    public void RecalculateBounds()
    {
        if (_vertices.Length == 0)
        {
            _bounds = new Bounds(Vector3.zero, Vector3.zero);
            return;
        }
        var min = _vertices[0];
        var max = _vertices[0];
        foreach (var v in _vertices)
        {
            min = new Vector3(
                Math.Min(min.x, v.x), Math.Min(min.y, v.y), Math.Min(min.z, v.z));
            max = new Vector3(
                Math.Max(max.x, v.x), Math.Max(max.y, v.y), Math.Max(max.z, v.z));
        }
        _bounds = new Bounds((min + max) * 0.5f, max - min);
    }

    /// <summary>
    /// Recalcula normales por cara promediadas en cada vértice.
    /// </summary>
    public void RecalculateNormals()
    {
        var normales = new Vector3[_vertices.Length];
        for (int i = 0; i + 2 < _triangles.Length; i += 3)
        {
            int a = _triangles[i], b = _triangles[i + 1], c = _triangles[i + 2];
            if (a < 0 || b < 0 || c < 0 ||
                a >= _vertices.Length || b >= _vertices.Length || c >= _vertices.Length)
                continue;
            var n = Vector3.Cross(_vertices[b] - _vertices[a], _vertices[c] - _vertices[a]);
            normales[a] += n;
            normales[b] += n;
            normales[c] += n;
        }
        for (int i = 0; i < normales.Length; i++)
            normales[i] = normales[i].normalized;
        _normals = normales;
    }

    /// <summary>Fija los vértices desde una lista.</summary>
    public void SetVertices(List<Vector3> inVertices) => vertices = inVertices.ToArray();
    public void SetVertices(Vector3[] inVertices) => vertices = inVertices;
    public void SetNormals(List<Vector3> inNormals) => normals = inNormals.ToArray();
    public void SetNormals(Vector3[] inNormals) => normals = inNormals;
    public void SetTangents(List<Vector4> inTangents) => tangents = inTangents.ToArray();
    public void SetTangents(Vector4[] inTangents) => tangents = inTangents;
    public void SetColors(List<Color> inColors) => colors = inColors.ToArray();
    public void SetColors(Color[] inColors) => colors = inColors;
    public void SetColors(List<Color32> inColors) => colors32 = inColors.ToArray();
    public void SetColors(Color32[] inColors) => colors32 = inColors;
    public void SetUVs(int channel, List<Vector2> uvs) { if (channel == 0) uv = uvs.ToArray(); }
    public void SetUVs(int channel, Vector2[] uvs) { if (channel == 0) uv = uvs; }
    public void SetTriangles(int[] inTriangles, int submesh) => triangles = inTriangles;

    private bool _dinamica;
    /// <summary>Marca la malla como dinámica (Unity): dato fiel.</summary>
    public void MarkDynamic() => _dinamica = true;
    public bool isReadable => true;
    public bool canAccess => true;

    /// <summary>Fija los triángulos de la submalla indicada (v1: solo la 0).</summary>
    public void SetTriangles(List<int> inTriangles, int submesh) => triangles = inTriangles.ToArray();
}

/// <summary>
/// Filtro de malla: qué Mesh lleva el objeto. Divergencia v1: el
/// dato vive en respaldo local y aún no alimenta el dibujo.
/// </summary>
public class MeshFilter : Component
{
    private Mesh? _sharedMesh;

    /// <summary>Malla compartida.</summary>
    public Mesh? sharedMesh
    {
        get => _sharedMesh;
        set => _sharedMesh = value;
    }

    /// <summary>
    /// Malla de instancia. Como en Unity, leerla devuelve la
    /// compartida en v1 (sin copia al escribir todavía).
    /// </summary>
    public Mesh? mesh
    {
        get => _sharedMesh;
        set => _sharedMesh = value;
    }
}
