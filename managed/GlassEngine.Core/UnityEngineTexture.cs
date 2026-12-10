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
//  son reales sobre el almacén en memoria. Los formatos con diseño
//  (Alpha8, ARGB4444, RGB24, RGBA32, ARGB32, RGB565, RGBA4444,
//  BGRA32) guardan y leen sus bytes reales en GetRawTextureData y
//  LoadRawTextureData, con el orden de Unity: fila 0 abajo y niveles
//  concatenados del mayor al menor, sin relleno. La cadena de
//  mipmaps se genera por promedio de caja en el almacén de CPU. Los
//  formatos sin diseño (comprimidos, crunched, coma flotante y demás)
//  lanzan NotSupportedException en el constructor en vez de
//  aceptarse como RGBA32; esto sustituye la reducción v1. Apply
//  regenera los mipmaps en CPU pero sigue sin subir nada a GPU: la
//  subida de texturas creadas por código depende del enlace del
//  renderizador, fuera de esta superficie. Sprite.Create recorta la
//  región pedida sin copiar píxeles, como en Unity.
// ============================================================================

using System;

namespace UnityEngine
{
    public enum TextureWrapMode { Repeat = 0, Clamp = 1, Mirror = 2, MirrorOnce = 3 }
    public enum FilterMode { Point = 0, Bilinear = 1, Trilinear = 2 }

    public enum TextureFormat
    {
        Alpha8 = 1,
        ARGB4444 = 2,
        RGB24 = 3,
        RGBA32 = 4,
        ARGB32 = 5,
        RGB565 = 7,
        R16 = 9,
        DXT1 = 10,
        DXT5 = 12,
        RGBA4444 = 13,
        BGRA32 = 14,
        RHalf = 15,
        RGHalf = 16,
        RGBAHalf = 17,
        RFloat = 18,
        RGFloat = 19,
        RGBAFloat = 20,
        YUY2 = 21,
        RGB9e5Float = 22,
        BC4 = 24,
        BC5 = 25,
        BC6H = 26,
        BC7 = 27,
        DXT1Crunched = 28,
        DXT5Crunched = 29,
        PVRTC_RGB2 = 30,
        PVRTC_RGBA2 = 31,
        PVRTC_RGB4 = 32,
        PVRTC_RGBA4 = 33,
        ETC_RGB4 = 34,
        ATC_RGB4 = 35,
        ATC_RGBA8 = 36,
        EAC_R = 41,
        EAC_R_SIGNED = 42,
        EAC_RG = 43,
        EAC_RG_SIGNED = 44,
        ETC2_RGB = 45,
        ETC2_RGBA1 = 46,
        ETC2_RGBA8 = 47,
        ASTC_4x4 = 48,
        ASTC_5x5 = 49,
        ASTC_6x6 = 50,
        ASTC_8x8 = 51,
        ASTC_10x10 = 52,
        ASTC_12x12 = 53,
        ETC_RGB4Crunched = 60,
        ETC2_RGBA8Crunched = 61,
    }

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
        private Color32[][] _niveles;
        private readonly bool _conMipmaps;
        private bool _mipsSucios;
        public TextureFormat format { get; private set; }

        public int mipmapCount => _niveles.Length;

        public Texture2D(int width, int height) : this(width, height, TextureFormat.RGBA32, false) { }

        public Texture2D(int width, int height, TextureFormat format) : this(width, height, format, false) { }

        public Texture2D(int width, int height, TextureFormat format, bool mipChain)
        {
            BytesPorTexel(format); // lanza NotSupportedException si el formato no tiene diseño
            this.width = Math.Max(1, width);
            this.height = Math.Max(1, height);
            this.format = format;
            _conMipmaps = mipChain;

            int cuenta = 1;
            if (mipChain)
            {
                int mayor = Math.Max(this.width, this.height);
                while (mayor > 1) { mayor >>= 1; cuenta++; }
            }

            _niveles = new Color32[cuenta][];
            for (int l = 0; l < cuenta; l++)
                _niveles[l] = new Color32[AnchoNivel(l) * AltoNivel(l)];
            _mipsSucios = false;
        }

        // linear se ignora: el espacio de color es asunto del
        // renderizador, fuera de esta superficie.
        public Texture2D(int width, int height, TextureFormat format, bool mipChain, bool linear)
            : this(width, height, format, mipChain) { }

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

        private static int BytesPorTexel(TextureFormat f)
        {
            switch (f)
            {
                case TextureFormat.Alpha8: return 1;
                case TextureFormat.RGB565:
                case TextureFormat.RGBA4444:
                case TextureFormat.ARGB4444: return 2;
                case TextureFormat.RGB24: return 3;
                case TextureFormat.RGBA32:
                case TextureFormat.ARGB32:
                case TextureFormat.BGRA32: return 4;
                default:
                    throw new NotSupportedException(
                        $"TextureFormat.{f} no tiene diseño de bytes en esta fachada; no se acepta como otro formato");
            }
        }

        private int AnchoNivel(int nivel) => Math.Max(1, width >> nivel);
        private int AltoNivel(int nivel) => Math.Max(1, height >> nivel);

        private int TamañoNivel(int nivel) => AnchoNivel(nivel) * AltoNivel(nivel) * BytesPorTexel(format);

        private int TamañoTotal()
        {
            int total = 0;
            for (int l = 0; l < _niveles.Length; l++) total += TamañoNivel(l);
            return total;
        }

        private int Indice(int x, int y)
        {
            if (x < 0 || y < 0 || x >= width || y >= height)
                throw new IndexOutOfRangeException($"píxel ({x}, {y}) fuera de {width}x{height}");
            return y * width + x;
        }

        private int IndiceNivel(int nivel, int x, int y)
        {
            int an = AnchoNivel(nivel), al = AltoNivel(nivel);
            if (x < 0 || y < 0 || x >= an || y >= al)
                throw new IndexOutOfRangeException($"píxel ({x}, {y}) fuera de {an}x{al} (nivel {nivel})");
            return y * an + x;
        }

        private void ValidarNivel(int mipLevel)
        {
            if (mipLevel < 0 || mipLevel >= mipmapCount)
                throw new ArgumentOutOfRangeException(nameof(mipLevel), mipLevel,
                    $"nivel de mipmap fuera de [0, {mipmapCount})");
        }

        private void RegenerarSiHaceFalta()
        {
            if (_mipsSucios && mipmapCount > 1) RegenerarMipmaps();
        }

        private void RegenerarMipmaps()
        {
            if (!_conMipmaps) { _mipsSucios = false; return; }

            for (int l = 1; l < _niveles.Length; l++)
            {
                Color32[] fuente = _niveles[l - 1];
                Color32[] destino = _niveles[l];
                int fa = AnchoNivel(l - 1), fh = AltoNivel(l - 1);
                int da = AnchoNivel(l), dh = AltoNivel(l);

                for (int y = 0; y < dh; y++)
                {
                    int y0 = 2 * y, y1 = Math.Min(2 * y + 1, fh - 1);
                    for (int x = 0; x < da; x++)
                    {
                        int x0 = 2 * x, x1 = Math.Min(2 * x + 1, fa - 1);
                        int sr = 0, sg = 0, sb = 0, sa = 0, cuenta = 0;
                        for (int sy = y0; sy <= y1; sy++)
                        {
                            for (int sx = x0; sx <= x1; sx++)
                            {
                                Color32 c = fuente[sy * fa + sx];
                                sr += c.r; sg += c.g; sb += c.b; sa += c.a;
                                cuenta++;
                            }
                        }
                        destino[y * da + x] = new Color32(
                            (byte)((sr + cuenta / 2) / cuenta),
                            (byte)((sg + cuenta / 2) / cuenta),
                            (byte)((sb + cuenta / 2) / cuenta),
                            (byte)((sa + cuenta / 2) / cuenta));
                    }
                }
            }
            _mipsSucios = false;
        }

        public void SetPixel(int x, int y, Color color)
        {
            _niveles[0][Indice(x, y)] = color;
            _mipsSucios = true;
        }

        public Color GetPixel(int x, int y) => _niveles[0][Indice(x, y)];

        public Color GetPixel(int x, int y, int mipLevel)
        {
            ValidarNivel(mipLevel);
            RegenerarSiHaceFalta();
            return _niveles[mipLevel][IndiceNivel(mipLevel, x, y)];
        }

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
            Color32[] nivel0 = _niveles[0];
            if (colores.Length != nivel0.Length)
                throw new ArgumentException($"se esperaban {nivel0.Length} píxeles, llegaron {colores.Length}");
            for (int i = 0; i < colores.Length; i++) nivel0[i] = colores[i];
            _mipsSucios = true;
        }

        public Color[] GetPixels()
        {
            Color32[] nivel0 = _niveles[0];
            var salida = new Color[nivel0.Length];
            for (int i = 0; i < salida.Length; i++) salida[i] = nivel0[i];
            return salida;
        }

        public Color[] GetPixels(int mipLevel)
        {
            ValidarNivel(mipLevel);
            RegenerarSiHaceFalta();
            Color32[] nivel = _niveles[mipLevel];
            var salida = new Color[nivel.Length];
            for (int i = 0; i < salida.Length; i++) salida[i] = nivel[i];
            return salida;
        }

        public void SetPixels32(Color32[] colores)
        {
            Color32[] nivel0 = _niveles[0];
            if (colores.Length != nivel0.Length)
                throw new ArgumentException($"se esperaban {nivel0.Length} píxeles, llegaron {colores.Length}");
            Array.Copy(colores, nivel0, colores.Length);
            _mipsSucios = true;
        }

        public Color32[] GetPixels32() => (Color32[])_niveles[0].Clone();

        public byte[] GetRawTextureData()
        {
            RegenerarSiHaceFalta();
            int bpp = BytesPorTexel(format);
            var datos = new byte[TamañoTotal()];
            int offset = 0;
            for (int l = 0; l < _niveles.Length; l++)
            {
                Color32[] nivel = _niveles[l];
                for (int i = 0; i < nivel.Length; i++)
                {
                    EscribirTexel(datos, offset, nivel[i]);
                    offset += bpp;
                }
            }
            return datos;
        }

        public void LoadRawTextureData(byte[] datos)
        {
            if (datos == null) throw new ArgumentNullException(nameof(datos));
            int esperado = TamañoTotal();
            if (datos.Length != esperado)
                throw new ArgumentException(
                    $"tamaño de datos crudos incorrecto: se esperaban {esperado} bytes, llegaron {datos.Length}",
                    nameof(datos));

            int bpp = BytesPorTexel(format);
            int offset = 0;
            for (int l = 0; l < _niveles.Length; l++)
            {
                Color32[] nivel = _niveles[l];
                for (int i = 0; i < nivel.Length; i++)
                {
                    nivel[i] = LeerTexel(datos, offset);
                    offset += bpp;
                }
            }
            _mipsSucios = false;
        }

        private void EscribirTexel(byte[] destino, int offset, Color32 c)
        {
            int v;
            switch (format)
            {
                case TextureFormat.RGBA32:
                    destino[offset] = c.r; destino[offset + 1] = c.g;
                    destino[offset + 2] = c.b; destino[offset + 3] = c.a;
                    break;
                case TextureFormat.ARGB32:
                    destino[offset] = c.a; destino[offset + 1] = c.r;
                    destino[offset + 2] = c.g; destino[offset + 3] = c.b;
                    break;
                case TextureFormat.BGRA32:
                    destino[offset] = c.b; destino[offset + 1] = c.g;
                    destino[offset + 2] = c.r; destino[offset + 3] = c.a;
                    break;
                case TextureFormat.RGB24:
                    destino[offset] = c.r; destino[offset + 1] = c.g; destino[offset + 2] = c.b;
                    break;
                case TextureFormat.Alpha8:
                    destino[offset] = c.a;
                    break;
                case TextureFormat.RGB565:
                    v = ((c.r >> 3) << 11) | ((c.g >> 2) << 5) | (c.b >> 3);
                    destino[offset] = (byte)(v & 0xFF); destino[offset + 1] = (byte)((v >> 8) & 0xFF);
                    break;
                case TextureFormat.RGBA4444:
                    v = ((c.r >> 4) << 12) | ((c.g >> 4) << 8) | ((c.b >> 4) << 4) | (c.a >> 4);
                    destino[offset] = (byte)(v & 0xFF); destino[offset + 1] = (byte)((v >> 8) & 0xFF);
                    break;
                case TextureFormat.ARGB4444:
                    v = ((c.a >> 4) << 12) | ((c.r >> 4) << 8) | ((c.g >> 4) << 4) | (c.b >> 4);
                    destino[offset] = (byte)(v & 0xFF); destino[offset + 1] = (byte)((v >> 8) & 0xFF);
                    break;
                default:
                    throw new NotSupportedException($"TextureFormat.{format} no tiene diseño de bytes en esta fachada");
            }
        }

        private Color32 LeerTexel(byte[] origen, int offset)
        {
            int v;
            switch (format)
            {
                case TextureFormat.RGBA32:
                    return new Color32(origen[offset], origen[offset + 1], origen[offset + 2], origen[offset + 3]);
                case TextureFormat.ARGB32:
                    return new Color32(origen[offset + 1], origen[offset + 2], origen[offset + 3], origen[offset]);
                case TextureFormat.BGRA32:
                    return new Color32(origen[offset + 2], origen[offset + 1], origen[offset], origen[offset + 3]);
                case TextureFormat.RGB24:
                    return new Color32(origen[offset], origen[offset + 1], origen[offset + 2], 255);
                case TextureFormat.Alpha8:
                    return new Color32(255, 255, 255, origen[offset]);
                case TextureFormat.RGB565:
                    v = origen[offset] | (origen[offset + 1] << 8);
                    return new Color32(
                        Expandir5((v >> 11) & 31),
                        Expandir6((v >> 5) & 63),
                        Expandir5(v & 31),
                        255);
                case TextureFormat.RGBA4444:
                    v = origen[offset] | (origen[offset + 1] << 8);
                    return new Color32(
                        Expandir4((v >> 12) & 15),
                        Expandir4((v >> 8) & 15),
                        Expandir4((v >> 4) & 15),
                        Expandir4(v & 15));
                case TextureFormat.ARGB4444:
                    v = origen[offset] | (origen[offset + 1] << 8);
                    return new Color32(
                        Expandir4((v >> 8) & 15),
                        Expandir4((v >> 4) & 15),
                        Expandir4(v & 15),
                        Expandir4((v >> 12) & 15));
                default:
                    throw new NotSupportedException($"TextureFormat.{format} no tiene diseño de bytes en esta fachada");
            }
        }

        private static byte Expandir5(int n) => (byte)((n << 3) | (n >> 2));
        private static byte Expandir6(int n) => (byte)((n << 2) | (n >> 4));
        private static byte Expandir4(int n) => (byte)((n << 4) | n);

        // Apply regenera la cadena de mipmaps en CPU (punto de
        // regeneración de Unity); no sube nada a GPU.
        public void Apply() => Apply(true);

        public void Apply(bool updateMipmaps)
        {
            if (updateMipmaps) RegenerarMipmaps();
        }

        public void Apply(bool updateMipmaps, bool makeNoLongerReadable)
        {
            if (updateMipmaps) RegenerarMipmaps();
            if (makeNoLongerReadable) isReadable = false;
        }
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
