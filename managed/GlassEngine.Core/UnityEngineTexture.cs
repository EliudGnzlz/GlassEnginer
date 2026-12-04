// ============================================================================
//  UnityEngineTexture.cs — Fachada F7: Texture / Texture2D / Sprite.
//
//  NeoFPS declara 58 campos Texture2D y 17 Sprite: sin estos tipos
//  los scripts ni compilan en el convertidor. Son DATOS (como
//  AnimationCurve): la textura guarda sus píxeles en memoria y el
//  sprite es una región de una textura con su pivote, igual que en
//  Unity. El motor de render tiene su propio camino de texturas de
//  escena; esto es la superficie de datos que ven los scripts.
//
//  Declarado: SetPixels/GetPixels y la lectura/escritura por píxel
//  son reales sobre el arreglo en memoria; Apply no sube nada a GPU
//  (no hay GPU detrás de esta superficie v1) y los formatos se
//  reducen a RGBA32/RGB24/A8 — el resto se acepta y se guarda como
//  RGBA32. Sprite.Create recorta la región pedida sin copiar
//  píxeles, como en Unity.
// ============================================================================

using System;

namespace UnityEngine
{
    public enum TextureWrapMode { Repeat = 0, Clamp = 1, Mirror = 2, MirrorOnce = 3 }
    public enum FilterMode { Point = 0, Bilinear = 1, Trilinear = 2 }
    public enum TextureFormat { Alpha8 = 1, RGB24 = 3, RGBA32 = 4, ARGB32 = 5 }

    public class Texture : Object
    {
        public virtual int width { get; protected set; }
        public virtual int height { get; protected set; }
        public TextureWrapMode wrapMode { get; set; } = TextureWrapMode.Repeat;
        public FilterMode filterMode { get; set; } = FilterMode.Bilinear;
        public float anisoLevel { get; set; } = 1f;
        public bool isReadable { get; protected set; } = true;
    }

    public class Texture2D : Texture
    {
        private Color32[] _pixeles = Array.Empty<Color32>();
        public TextureFormat format { get; private set; }

        public Texture2D(int width, int height) : this(width, height, TextureFormat.RGBA32) { }

        public Texture2D(int width, int height, TextureFormat format)
        {
            this.width = Math.Max(1, width);
            this.height = Math.Max(1, height);
            this.format = format;
            _pixeles = new Color32[this.width * this.height];
        }

        private static Texture2D Blanca()
        {
            var t = new Texture2D(1, 1) { name = "White Texture" };
            t.SetPixel(0, 0, Color.white);
            return t;
        }

        private static Texture2D Negra()
        {
            var t = new Texture2D(1, 1) { name = "Black Texture" };
            t.SetPixel(0, 0, Color.black);
            return t;
        }

        public static Texture2D whiteTexture => Blanca();
        public static Texture2D blackTexture => Negra();

        private int Indice(int x, int y)
        {
            if (x < 0 || y < 0 || x >= width || y >= height)
                throw new IndexOutOfRangeException($"píxel ({x}, {y}) fuera de {width}x{height}");
            return y * width + x;
        }

        public void SetPixel(int x, int y, Color color) => _pixeles[Indice(x, y)] = color;
        public Color GetPixel(int x, int y) => _pixeles[Indice(x, y)];

        public Color GetPixelBilinear(float u, float v)
        {
            float x = Mathf.Clamp(u, 0f, 1f) * (width - 1);
            float y = Mathf.Clamp(v, 0f, 1f) * (height - 1);
            int x0 = (int)x, y0 = (int)y;
            int x1 = Math.Min(x0 + 1, width - 1), y1 = Math.Min(y0 + 1, height - 1);
            float fx = x - x0, fy = y - y0;
            Color a = Color.Lerp(GetPixel(x0, y0), GetPixel(x1, y0), fx);
            Color b = Color.Lerp(GetPixel(x0, y1), GetPixel(x1, y1), fx);
            return Color.Lerp(a, b, fy);
        }

        public void SetPixels(Color[] colores)
        {
            if (colores.Length != _pixeles.Length)
                throw new ArgumentException($"se esperaban {_pixeles.Length} píxeles, llegaron {colores.Length}");
            for (int i = 0; i < colores.Length; i++) _pixeles[i] = colores[i];
        }

        public Color[] GetPixels()
        {
            var salida = new Color[_pixeles.Length];
            for (int i = 0; i < salida.Length; i++) salida[i] = _pixeles[i];
            return salida;
        }

        public void SetPixels32(Color32[] colores)
        {
            if (colores.Length != _pixeles.Length)
                throw new ArgumentException($"se esperaban {_pixeles.Length} píxeles, llegaron {colores.Length}");
            Array.Copy(colores, _pixeles, colores.Length);
        }

        public Color32[] GetPixels32() => (Color32[])_pixeles.Clone();

        // v1: los datos ya viven en memoria; no hay subida a GPU.
        public void Apply() { }
        public void Apply(bool updateMipmaps) { }
        public void Apply(bool updateMipmaps, bool makeNoLongerReadable) { if (makeNoLongerReadable) isReadable = false; }
    }

    public sealed class Sprite : Object
    {
        public Texture2D texture { get; private set; }
        public Rect rect { get; private set; }
        public Vector2 pivot { get; private set; }
        public float pixelsPerUnit { get; private set; }
        public Vector4 border { get; private set; }

        private Sprite(Texture2D textura, Rect region, Vector2 pivote, float pixelesPorUnidad, Vector4 borde)
        {
            texture = textura;
            rect = region;
            pivot = pivote;
            pixelsPerUnit = pixelesPorUnidad > 0f ? pixelesPorUnidad : 100f;
            border = borde;
            name = textura != null ? textura.name : string.Empty;
        }

        public Bounds bounds
        {
            get
            {
                Vector3 tam = new Vector3(rect.width / pixelsPerUnit, rect.height / pixelsPerUnit, 0f);
                Vector3 centro = new Vector3(
                    (rect.width * 0.5f - pivot.x) / pixelsPerUnit,
                    (rect.height * 0.5f - pivot.y) / pixelsPerUnit, 0f);
                return new Bounds(centro, tam);
            }
        }

        // UVs de la región dentro de la textura (esquina inferior
        // izquierda primero, como los entrega Unity).
        public Vector2[] uv
        {
            get
            {
                if (texture == null || texture.width == 0 || texture.height == 0)
                    return Array.Empty<Vector2>();
                float x0 = rect.x / texture.width, x1 = (rect.x + rect.width) / texture.width;
                float y0 = rect.y / texture.height, y1 = (rect.y + rect.height) / texture.height;
                return new[]
                {
                    new Vector2(x0, y0), new Vector2(x1, y0),
                    new Vector2(x1, y1), new Vector2(x0, y1),
                };
            }
        }

        public static Sprite Create(Texture2D texture, Rect rect, Vector2 pivot)
            => Create(texture, rect, pivot, 100f, 0u, SpriteMeshType.FullRect, Vector4.zero, false);

        public static Sprite Create(Texture2D texture, Rect rect, Vector2 pivot, float pixelsPerUnit)
            => Create(texture, rect, pivot, pixelsPerUnit, 0u, SpriteMeshType.FullRect, Vector4.zero, false);

        public static Sprite Create(Texture2D texture, Rect rect, Vector2 pivot, float pixelsPerUnit,
            uint extrude, SpriteMeshType meshType, Vector4 border)
            => Create(texture, rect, pivot, pixelsPerUnit, extrude, meshType, border, false);

        public static Sprite Create(Texture2D texture, Rect rect, Vector2 pivot, float pixelsPerUnit,
            uint extrude, SpriteMeshType meshType, Vector4 border, bool generateFallbackPhysicsShape)
        {
            // En Create el pivote llega NORMALIZADO (0..1 sobre la
            // región); la propiedad pivot lo guarda en píxeles
            // desde la esquina inferior izquierda, como en Unity.
            Vector2 enPixeles = new Vector2(pivot.x * rect.width, pivot.y * rect.height);
            return new Sprite(texture, rect, enPixeles, pixelsPerUnit, border);
        }
    }

    public enum SpriteMeshType { FullRect = 0, Tight = 1 }
}
