using System;
using System.Collections.Generic;

namespace UnityEngine;

/// <summary>Cómo se orienta la línea respecto a la cámara.</summary>
public enum LineAlignment
{
    View = 0,
    TransformZ = 1,
}

/// <summary>Cómo se reparte la textura a lo largo de la línea.</summary>
public enum LineTextureMode
{
    Stretch = 0,
    Tile = 1,
    DistributePerSegment = 2,
    RepeatPerSegment = 3,
}

/// <summary>Clave de color de un <see cref="Gradient"/>.</summary>
public struct GradientColorKey
{
    public Color color;
    public float time;

    public GradientColorKey(Color color, float time)
    {
        this.color = color;
        this.time = time;
    }
}

/// <summary>Clave de alfa de un <see cref="Gradient"/>.</summary>
public struct GradientAlphaKey
{
    public float alpha;
    public float time;

    public GradientAlphaKey(float alpha, float time)
    {
        this.alpha = alpha;
        this.time = time;
    }
}

/// <summary>Modo de interpolación del gradiente.</summary>
public enum GradientMode
{
    Blend = 0,
    Fixed = 1,
    PerceptualBlend = 2,
}

/// <summary>
/// Gradiente de color como en Unity: claves de color y alfa con
/// evaluación interpolada.
/// </summary>
public class Gradient
{
    /// <summary>Claves de color.</summary>
    public GradientColorKey[] colorKeys { get; set; } =
    {
        new GradientColorKey(Color.white, 0f),
        new GradientColorKey(Color.white, 1f),
    };

    /// <summary>Claves de alfa.</summary>
    public GradientAlphaKey[] alphaKeys { get; set; } =
    {
        new GradientAlphaKey(1f, 0f),
        new GradientAlphaKey(1f, 1f),
    };

    /// <summary>Modo de interpolación.</summary>
    public GradientMode mode { get; set; } = GradientMode.Blend;

    /// <summary>Fija las claves de color y alfa.</summary>
    public void SetKeys(GradientColorKey[] colorKeys, GradientAlphaKey[] alphaKeys)
    {
        this.colorKeys = colorKeys ?? Array.Empty<GradientColorKey>();
        this.alphaKeys = alphaKeys ?? Array.Empty<GradientAlphaKey>();
    }

    /// <summary>Color del gradiente en el tiempo dado (0..1).</summary>
    public Color Evaluate(float time)
    {
        time = time < 0f ? 0f : time > 1f ? 1f : time;
        var color = Color.white;
        if (colorKeys.Length > 0)
        {
            color = colorKeys[colorKeys.Length - 1].color;
            for (int i = 0; i < colorKeys.Length; i++)
            {
                if (time <= colorKeys[i].time)
                {
                    if (i == 0)
                    {
                        color = colorKeys[0].color;
                    }
                    else
                    {
                        float t0 = colorKeys[i - 1].time, t1 = colorKeys[i].time;
                        float f = t1 > t0 ? (time - t0) / (t1 - t0) : 0f;
                        color = Color.Lerp(colorKeys[i - 1].color, colorKeys[i].color, f);
                    }
                    break;
                }
            }
        }
        if (alphaKeys.Length > 0)
        {
            float alfa = alphaKeys[alphaKeys.Length - 1].alpha;
            for (int i = 0; i < alphaKeys.Length; i++)
            {
                if (time <= alphaKeys[i].time)
                {
                    if (i == 0)
                    {
                        alfa = alphaKeys[0].alpha;
                    }
                    else
                    {
                        float t0 = alphaKeys[i - 1].time, t1 = alphaKeys[i].time;
                        float f = t1 > t0 ? (time - t0) / (t1 - t0) : 0f;
                        alfa = alphaKeys[i - 1].alpha +
                               (alphaKeys[i].alpha - alphaKeys[i - 1].alpha) * f;
                    }
                    break;
                }
            }
            color.a = alfa;
        }
        return color;
    }
}

/// <summary>
/// Dibuja líneas libres en 3D, como en Unity. Divergencia v1: los
/// datos (posiciones, anchos, colores) y los bounds son fieles y
/// viven en respaldo local, pero el renderer todavía no dibuja la
/// línea (frente de render, anotado).
/// </summary>
public class LineRenderer : Renderer
{
    private readonly List<Vector3> _posiciones = new();

    /// <summary>Número de vértices de la línea.</summary>
    public int positionCount
    {
        get => _posiciones.Count;
        set
        {
            if (value < 0) value = 0;
            while (_posiciones.Count < value) _posiciones.Add(Vector3.zero);
            while (_posiciones.Count > value) _posiciones.RemoveAt(_posiciones.Count - 1);
        }
    }

    /// <summary>Ancho al inicio de la línea.</summary>
    public float startWidth { get; set; } = 1f;

    /// <summary>Ancho al final de la línea.</summary>
    public float endWidth { get; set; } = 1f;

    /// <summary>Color al inicio de la línea.</summary>
    public Color startColor { get; set; } = Color.white;

    /// <summary>Color al final de la línea.</summary>
    public Color endColor { get; set; } = Color.white;

    /// <summary>Si las posiciones son de mundo (defecto Unity) o locales.</summary>
    public bool useWorldSpace { get; set; } = true;

    /// <summary>Conecta el último vértice con el primero.</summary>
    public bool loop { get; set; }

    /// <summary>Orientación de la línea.</summary>
    public LineAlignment alignment { get; set; } = LineAlignment.View;

    /// <summary>Reparto de la textura.</summary>
    public LineTextureMode textureMode { get; set; } = LineTextureMode.Stretch;

    /// <summary>Vértices extra en las esquinas.</summary>
    public int numCornerVertices { get; set; }

    /// <summary>Vértices extra en los extremos.</summary>
    public int numCapVertices { get; set; }

    /// <summary>Curva de ancho a lo largo de la línea.</summary>
    public AnimationCurve widthCurve { get; set; } = AnimationCurve.Linear(0f, 1f, 1f, 1f);

    /// <summary>Gradiente de color a lo largo de la línea.</summary>
    public Gradient colorGradient { get; set; } = new Gradient();

    /// <summary>Multiplicador global del ancho.</summary>
    public float widthMultiplier { get; set; } = 1f;

    /// <summary>Generar datos de iluminación (respaldo v1).</summary>
    public bool generateLightingData { get; set; }

    /// <summary>Sesgo de sombra (respaldo v1).</summary>
    public float shadowBias { get; set; }

    /// <summary>Hornea la línea en una malla (v1: vértices de la línea).</summary>
    public void BakeMesh(Mesh mesh, bool useTransform = false)
    {
        if (mesh is null) return;
        mesh.vertices = _posiciones.ToArray();
    }

    /// <summary>Simplifica la línea (v1: no-op declarado).</summary>
    public void Simplify(float tolerance) { }

    /// <summary>Escala de textura (respaldo v1).</summary>
    public Vector2 textureScale { get; set; } = Vector2.one;

    /// <summary>Interacción con máscara (respaldo v1).</summary>
    public Rendering.SpriteMaskInteraction maskInteraction { get; set; }

    /// <summary>Fija la posición de un vértice (fuera de rango se ignora).</summary>
    public void SetPosition(int index, Vector3 position)
    {
        if (index < 0 || index >= _posiciones.Count) return;
        _posiciones[index] = position;
    }

    /// <summary>Posición de un vértice (fuera de rango: cero).</summary>
    public Vector3 GetPosition(int index) =>
        index < 0 || index >= _posiciones.Count ? Vector3.zero : _posiciones[index];

    /// <summary>Fija todas las posiciones.</summary>
    public void SetPositions(Vector3[] positions)
    {
        _posiciones.Clear();
        if (positions != null) _posiciones.AddRange(positions);
    }

    /// <summary>Copia las posiciones al array dado y devuelve cuántas.</summary>
    public int GetPositions(Vector3[] positions)
    {
        int n = Math.Min(positions.Length, _posiciones.Count);
        for (int i = 0; i < n; i++) positions[i] = _posiciones[i];
        return n;
    }

    /// <summary>Caja envolvente de las posiciones.</summary>
    public Bounds bounds
    {
        get
        {
            if (_posiciones.Count == 0)
                return new Bounds(transform.position, Vector3.zero);
            var min = _posiciones[0];
            var max = _posiciones[0];
            foreach (var p in _posiciones)
            {
                min = new Vector3(
                    Math.Min(min.x, p.x), Math.Min(min.y, p.y), Math.Min(min.z, p.z));
                max = new Vector3(
                    Math.Max(max.x, p.x), Math.Max(max.y, p.y), Math.Max(max.z, p.z));
            }
            return new Bounds((min + max) * 0.5f, max - min);
        }
    }
}
