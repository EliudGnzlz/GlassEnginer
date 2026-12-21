using System;
using System.Collections.Generic;

namespace UnityEngine;

/// <summary>
/// Malla como contenedor de datos, como en Unity. Los colores por
/// vértice (`colors32`/`colors`) de una malla enlazada a una entidad
/// (vía MeshFilter) llegan al render por el puente de mallas
/// dinámicas: la instancia tiñe solo su entidad y la compartida el
/// modelo. Geometría creada por código aún no cambia lo dibujado.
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

    // Enlace con la entidad que dibuja esta malla (0 = sin enlazar).
    // Compartida: el tinte va al modelo; instancia: solo a la entidad,
    // como el clon que crea MeshFilter.mesh en Unity.
    internal ulong EntidadEnlazada;
    internal bool EsCompartida;

    internal void Enlazar(ulong entidad, bool compartida)
    {
        EntidadEnlazada = entidad;
        EsCompartida = compartida;
    }

    private void EmpujarColores(float[] rgba)
    {
        if (EntidadEnlazada != 0)
            GlassEngine.Core.RuntimeBridge.MeshSetVertexColors(
                EntidadEnlazada, EsCompartida, rgba);
    }

    /// <summary>Colores por vértice (32 bits), como en Unity.</summary>
    public Color32[] colors32
    {
        get => _colors32;
        set
        {
            _colors32 = value ?? Array.Empty<Color32>();
            var rgba = new float[_colors32.Length * 4];
            for (int i = 0; i < _colors32.Length; i++)
            {
                rgba[i * 4] = _colors32[i].r / 255f;
                rgba[i * 4 + 1] = _colors32[i].g / 255f;
                rgba[i * 4 + 2] = _colors32[i].b / 255f;
                rgba[i * 4 + 3] = _colors32[i].a / 255f;
            }
            EmpujarColores(rgba);
        }
    }

    /// <summary>Colores por vértice, como en Unity.</summary>
    public Color[] colors
    {
        get => _colors;
        set
        {
            _colors = value ?? Array.Empty<Color>();
            var rgba = new float[_colors.Length * 4];
            for (int i = 0; i < _colors.Length; i++)
            {
                rgba[i * 4] = _colors[i].r;
                rgba[i * 4 + 1] = _colors[i].g;
                rgba[i * 4 + 2] = _colors[i].b;
                rgba[i * 4 + 3] = _colors[i].a;
            }
            EmpujarColores(rgba);
        }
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

    /// <summary>Número de vértices (del modelo enlazado si no hay locales).</summary>
    public int vertexCount => _vertices.Length > 0
        ? _vertices.Length
        : EntidadEnlazada != 0
            ? GlassEngine.Core.RuntimeBridge.MeshVertexCount(EntidadEnlazada)
            : 0;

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
/// Filtro de malla: qué Mesh lleva el objeto. `mesh` crea la
/// instancia (clon) como en Unity; `sharedMesh` es la compartida.
/// </summary>
public class MeshFilter : Component
{
    private Mesh? _sharedMesh;
    private Mesh? _instancia;

    /// <summary>Malla compartida.</summary>
    public Mesh? sharedMesh
    {
        get
        {
            if (_sharedMesh is null && gameObject is not null && gameObject.EntityId != 0)
            {
                _sharedMesh = new Mesh { name = name };
                _sharedMesh.Enlazar(gameObject.EntityId, compartida: true);
            }
            return _sharedMesh;
        }
        set
        {
            _sharedMesh = value;
            _sharedMesh?.Enlazar(gameObject?.EntityId ?? 0, compartida: true);
        }
    }

    /// <summary>
    /// Malla de instancia: como en Unity, la primera lectura clona la
    /// compartida y las siguientes devuelven el mismo clon; escribir
    /// en ella (colors32) solo afecta a este objeto.
    /// </summary>
    public Mesh? mesh
    {
        get
        {
            if (_instancia is null)
            {
                _instancia = new Mesh { name = name + " Instance" };
                _instancia.Enlazar(gameObject?.EntityId ?? 0, compartida: false);
            }
            return _instancia;
        }
        set
        {
            _instancia = value;
            _instancia?.Enlazar(gameObject?.EntityId ?? 0, compartida: false);
        }
    }
}
