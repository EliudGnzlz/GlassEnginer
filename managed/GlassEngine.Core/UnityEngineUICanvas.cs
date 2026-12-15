using System;
using System.Collections.Generic;

namespace UnityEngine.UI
{
    /// <summary>Elemento que participa en la reconstrucción del Canvas.</summary>
    public interface ICanvasElement
    {
        void Rebuild(CanvasUpdate executing);
        void LayoutComplete();
        void GraphicUpdateComplete();
        // Implementación por defecto (DIM): el ugui de la época de
        // algunos paquetes no tenía este miembro y sus
        // implementadores no lo definen. Divergencia declarada
        // frente a Unity, donde es obligatorio: quien no lo define
        // se trata como vivo; Graphic conserva su valor real.
        bool IsDestroyed() => false;
    }

    /// <summary>
    /// Renderizador del Canvas (datos v1: el dibujo UI va por el
    /// camino nativo de controles).
    /// </summary>
    public class CanvasRenderer : Component
    {
        private readonly List<Material?> _materiales = new();

        /// <summary>Número de materiales.</summary>
        public int materialCount => _materiales.Count;

        /// <summary>Si está descartado del dibujo.</summary>
        public bool cull { get; set; }

        /// <summary>Transparencia relativa.</summary>
        public float relativeDepth { get; set; }

        public void SetMaterial(Material? material, int index)
        {
            while (_materiales.Count <= index) _materiales.Add(null);
            _materiales[index] = material;
        }

        /// <summary>Material y textura, como en Unity.</summary>
        public void SetMaterial(Material material, Texture texture)
        {
            SetMaterial(material, 0);
            _texture = texture;
        }

        public Material? GetMaterial(int index) =>
            index >= 0 && index < _materiales.Count ? _materiales[index] : null;

        private Mesh? _mesh;
        private Texture? _texture;
        private Color _color = Color.white;

        /// <summary>Guarda la malla del elemento (recuperable).</summary>
        public void SetMesh(Mesh mesh) => _mesh = mesh;

        /// <summary>La malla guardada, si hay.</summary>
        public Mesh? GetMesh() => _mesh;

        /// <summary>Textura del elemento (respaldo local).</summary>
        public void SetTexture(Texture texture) => _texture = texture;

        /// <summary>Color del elemento (respaldo local).</summary>
        public void SetColor(Color color) => _color = color;

        /// <summary>Color guardado.</summary>
        public Color GetColor() => _color;

        /// <summary>Alfa del elemento (respaldo local).</summary>
        public void SetAlpha(float alpha)
        {
            var c = _color;
            c.a = alpha;
            _color = c;
        }

        /// <summary>Alfa guardado.</summary>
        public float GetAlpha() => _color.a;

        /// <summary>Materiales emergentes (respaldo v1: 0).</summary>
        public int popMaterialCount => 0;

        /// <summary>Si se movió desde el último frame (respaldo v1).</summary>
        public bool hasMoved => false;

        /// <summary>Si tiene instrucción emergente (respaldo v1).</summary>
        public bool hasPopInstruction => false;

        /// <summary>Profundidad absoluta (respaldo v1).</summary>
        public int absoluteDepth => 0;

        /// <summary>Vacía la malla del elemento.</summary>
        public void Clear() => _mesh = null;
    }

    /// <summary>Vértice de UI, con los campos de Unity.</summary>
    public struct UIVertex
    {
        public Vector3 position;
        public Vector3 normal;
        public Color32 color;
        public Vector4 uv0;
        public Vector4 uv1;
        public Vector4 uv2;
        public Vector4 uv3;
        public Vector4 tangent;

        /// <summary>Vértice simple por defecto.</summary>
        public static UIVertex simpleVert => new UIVertex
        {
            normal = Vector3.back,
            color = Color.white,
            tangent = new Vector4(1f, 0f, 0f, -1f),
        };
    }

    /// <summary>
    /// Ayudante para construir mallas de UI: vértices y triángulos
    /// en listas locales, como en Unity.
    /// </summary>
    public class VertexHelper : System.IDisposable
    {
        private readonly List<UIVertex> _vertices = new();
        private readonly List<int> _indices = new();

        public int currentVertCount => _vertices.Count;

        /// <summary>Libera los vértices (using, como en Unity).</summary>
        public void Dispose() => Clear();
        public int currentIndexCount => _indices.Count;

        public void Clear()
        {
            _vertices.Clear();
            _indices.Clear();
        }

        public void AddVert(UIVertex vertex) => _vertices.Add(vertex);

        public void AddVert(Vector3 position, Color32 color, Vector2 uv0)
        {
            var v = UIVertex.simpleVert;
            v.position = position;
            v.color = color;
            v.uv0 = new Vector4(uv0.x, uv0.y, 0f, 0f);
            _vertices.Add(v);
        }

        public void AddTriangle(int idx0, int idx1, int idx2)
        {
            _indices.Add(idx0);
            _indices.Add(idx1);
            _indices.Add(idx2);
        }

        public void PopulateUIVertex(ref UIVertex vertex, int index) =>
            vertex = _vertices[index];

        /// <summary>Vértices completos (posición, color, UV).</summary>
        internal System.Collections.Generic.List<UIVertex> VerticesCompletos => _vertices;

        /// <summary>Índices completos.</summary>
        internal System.Collections.Generic.List<int> IndicesCompletos => _indices;

        /// <summary>Vuelca vértices e índices a un Mesh de verdad.</summary>
        public void FillMesh(Mesh mesh)
        {
            if (mesh is null) return;
            var verts = new Vector3[_vertices.Count];
            var uvs = new Vector2[_vertices.Count];
            for (int i = 0; i < _vertices.Count; i++)
            {
                verts[i] = _vertices[i].position;
                uvs[i] = new Vector2(_vertices[i].uv0.x, _vertices[i].uv0.y);
            }
            mesh.vertices = verts;
            mesh.uv = uvs;
            mesh.triangles = _indices.ToArray();
        }

        /// <summary>Añade un quad de 4 vértices (2 triángulos).</summary>
        public void AddUIVertexQuad(UIVertex[] verts)
        {
            int start = _vertices.Count;
            foreach (var v in verts) _vertices.Add(v);
            AddTriangle(start, start + 1, start + 2);
            AddTriangle(start + 2, start + 3, start);
        }

        /// <summary>Añade vértices e índices desde streams.</summary>
        public void AddUIVertexStream(
            System.Collections.Generic.List<UIVertex> verts,
            System.Collections.Generic.List<int> indices)
        {
            int start = _vertices.Count;
            _vertices.AddRange(verts);
            foreach (var i in indices) _indices.Add(start + i);
        }

        /// <summary>Lee vértices e índices a streams.</summary>
        public void GetUIVertexStream(
            System.Collections.Generic.List<UIVertex> stream)
        {
            stream.Clear();
            foreach (var i in _indices) stream.Add(_vertices[i]);
        }

        public void SetUIVertex(UIVertex vertex, int index) => _vertices[index] = vertex;
    }
}
