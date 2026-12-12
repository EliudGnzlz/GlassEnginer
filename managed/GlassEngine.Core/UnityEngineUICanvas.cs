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
        bool IsDestroyed();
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

        public Material? GetMaterial(int index) =>
            index >= 0 && index < _materiales.Count ? _materiales[index] : null;

        /// <summary>Vacía la malla del elemento (v1: no-op declarado).</summary>
        public void Clear() { }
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
    public class VertexHelper
    {
        private readonly List<UIVertex> _vertices = new();
        private readonly List<int> _indices = new();

        public int currentVertCount => _vertices.Count;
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

        public void SetUIVertex(UIVertex vertex, int index) => _vertices[index] = vertex;
    }
}
