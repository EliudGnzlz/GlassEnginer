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
//  formatos sin diseño salvo DXT1/DXT5 (comprimidos entre ellos,
//  crunched, coma flotante y demás) lanzan NotSupportedException en
//  el constructor en vez de aceptarse como RGBA32; esto sustituye la
//  reducción v1.
//
//  DXT1/DXT5 son reales: Compress(bool) codifica de verdad los
//  bloques 4x4 (elige DXT1 si el nivel 0 no tiene alfa variable y
//  DXT5 si lo tiene), GetRawTextureData/LoadRawTextureData
//  guardan/leen esos bloques tal cual (igual orden que Unity: nivel
//  0 primero), y al cargar se decodifican a un almacén de CPU legible
//  para que GetPixel/GetPixels/GetPixels32 funcionen. Por eso el
//  round-trip de la miniatura de guardado de NeoFPS (Reinitialize +
//  ReadPixels + Apply + Compress + GetRawTextureData, y al cargar
//  new Texture2D(w,h,format,false) + LoadRawTextureData + Apply)
//  funciona de verdad, incluida la compresión.
//
//  Límite declarado: sobre una textura comprimida (DXT1/DXT5),
//  SetPixel/SetPixels/SetPixels32 y ReadPixels lanzan
//  InvalidOperationException, igual que en Unity (no se puede
//  escribir directamente sobre los bloques comprimidos). Los demás
//  formatos sin diseño siguen lanzando NotSupportedException.
//
//  Reinitialize/Resize cambian las dimensiones (y opcionalmente
//  formato y cadena de mipmaps) conservando la textura legible.
//  ReadPixels lee del RenderTexture activo (RenderTexture.active) en
//  el mismo sistema de coordenadas que el resto de la fachada: fila 0
//  abajo. EncodeToPNG delega en CodificadorPng sobre el nivel 0 ya
//  decodificado (funciona también si la textura está comprimida).
//
//  Apply regenera los mipmaps en CPU pero sigue sin subir nada a
//  GPU: la subida de texturas creadas por código depende del enlace
//  del renderizador, fuera de esta superficie. Sprite.Create recorta
//  la región pedida sin copiar píxeles, como en Unity.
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

        // Píxeles del nivel 0, fila 0 abajo, referencia directa de
        // solo lectura; null si no hay almacén de CPU legible.
        internal virtual Color32[]? ObtenerPixeles32() => null;
    }

    public class Texture2D : Texture
    {
        private Color32[][] _niveles;
        private bool _conMipmaps;
        private bool _mipsSucios;
        // Bloques DXT de todos los niveles concatenados; solo no
        // nulo si format es DXT1/DXT5 y ya se codificó (por
        // LoadRawTextureData o por Compress/Apply).
        private byte[]? _bloquesComprimidos;
        public TextureFormat format { get; private set; }

        public int mipmapCount => _niveles.Length;

        internal override Color32[]? ObtenerPixeles32() => _niveles[0];

        public Texture2D(int width, int height) : this(width, height, TextureFormat.RGBA32, false) { }

        public Texture2D(int width, int height, TextureFormat format) : this(width, height, format, false) { }

        public Texture2D(int width, int height, TextureFormat format, bool mipChain)
        {
            if (!EsComprimido(format))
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
            _bloquesComprimidos = null;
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

        private static bool EsComprimido(TextureFormat f) => f == TextureFormat.DXT1 || f == TextureFormat.DXT5;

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

        private int TamañoNivel(int nivel)
        {
            if (EsComprimido(format))
            {
                int bloquesX = (AnchoNivel(nivel) + 3) / 4;
                int bloquesY = (AltoNivel(nivel) + 3) / 4;
                int bytesPorBloque = format == TextureFormat.DXT1 ? 8 : 16;
                return bloquesX * bloquesY * bytesPorBloque;
            }
            return AnchoNivel(nivel) * AltoNivel(nivel) * BytesPorTexel(format);
        }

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
            if (EsComprimido(format))
                throw new InvalidOperationException(
                    $"no se puede escribir un píxel directamente sobre una textura comprimida ({format})");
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
            if (EsComprimido(format))
                throw new InvalidOperationException(
                    $"no se pueden escribir píxeles directamente sobre una textura comprimida ({format})");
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
            if (EsComprimido(format))
                throw new InvalidOperationException(
                    $"no se pueden escribir píxeles directamente sobre una textura comprimida ({format})");
            Color32[] nivel0 = _niveles[0];
            if (colores.Length != nivel0.Length)
                throw new ArgumentException($"se esperaban {nivel0.Length} píxeles, llegaron {colores.Length}");
            Array.Copy(colores, nivel0, colores.Length);
            _mipsSucios = true;
        }

        public Color32[] GetPixels32() => (Color32[])_niveles[0].Clone();

        public byte[] GetRawTextureData()
        {
            if (EsComprimido(format))
            {
                if (_bloquesComprimidos == null)
                    _bloquesComprimidos = CodecDxt.Codificar(_niveles, width, height, format, true);
                var copia = new byte[_bloquesComprimidos.Length];
                Array.Copy(_bloquesComprimidos, copia, copia.Length);
                return copia;
            }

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

            if (EsComprimido(format))
            {
                var copia = new byte[datos.Length];
                Array.Copy(datos, copia, datos.Length);
                _bloquesComprimidos = copia;
                CodecDxt.Decodificar(copia, _niveles, width, height, format);
                _mipsSucios = false;
                return;
            }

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
        // regeneración de Unity); no sube nada a GPU. Sobre una
        // textura comprimida con más de un nivel, también
        // re-codifica los bloques desde el nivel 0 ya decodificado.
        public void Apply() => Apply(true);

        public void Apply(bool updateMipmaps)
        {
            if (updateMipmaps)
            {
                RegenerarMipmaps();
                if (EsComprimido(format) && mipmapCount > 1)
                    _bloquesComprimidos = CodecDxt.Codificar(_niveles, width, height, format, true);
            }
        }

        public void Apply(bool updateMipmaps, bool makeNoLongerReadable)
        {
            Apply(updateMipmaps);
            if (makeNoLongerReadable) isReadable = false;
        }

        // Reinicializa conservando format y la cadena de mipmaps
        // actual, como Unity.
        public void Reinitialize(int width, int height) => Reinitialize(width, height, format, _conMipmaps);

        public void Reinitialize(int width, int height, TextureFormat format, bool hasMipMap)
        {
            if (!EsComprimido(format))
                BytesPorTexel(format); // lanza NotSupportedException si el formato no tiene diseño

            this.width = Math.Max(1, width);
            this.height = Math.Max(1, height);
            this.format = format;
            _conMipmaps = hasMipMap;

            int cuenta = 1;
            if (hasMipMap)
            {
                int mayor = Math.Max(this.width, this.height);
                while (mayor > 1) { mayor >>= 1; cuenta++; }
            }

            _niveles = new Color32[cuenta][];
            for (int l = 0; l < cuenta; l++)
                _niveles[l] = new Color32[AnchoNivel(l) * AltoNivel(l)];
            _bloquesComprimidos = null;
            _mipsSucios = false;
            isReadable = true;
        }

        [Obsolete("Usa Reinitialize")]
        public void Resize(int width, int height) => Reinitialize(width, height);

        // Lee del RenderTexture activo. source está en píxeles del
        // destino activo, con y desde ABAJO (igual convención que el
        // resto de esta fachada): el píxel destino (destX+i, destY+j)
        // recibe el del activo (floor(source.x)+i, floor(source.y)+j),
        // recortado a los límites de ambas texturas sin lanzar por
        // salirse, como en Unity.
        public void ReadPixels(Rect source, int destX, int destY) => ReadPixels(source, destX, destY, false);

        public void ReadPixels(Rect source, int destX, int destY, bool recalculateMipMaps)
        {
            RenderTexture? activa = RenderTexture.active;
            if (activa == null)
                throw new InvalidOperationException(
                    "ReadPixels necesita un RenderTexture activo (RenderTexture.active); no hay ninguno");
            if (EsComprimido(format))
                throw new InvalidOperationException(
                    $"no se puede hacer ReadPixels directamente sobre una textura comprimida ({format})");

            Color32[] pixelesOrigen = activa.AsegurarPixeles();
            int anchoOrigen = activa.width, altoOrigen = activa.height;
            Color32[] destino = _niveles[0];

            int sx0 = (int)Math.Floor(source.x);
            int sy0 = (int)Math.Floor(source.y);
            int ancho = (int)Math.Round(source.width, MidpointRounding.AwayFromZero);
            int alto = (int)Math.Round(source.height, MidpointRounding.AwayFromZero);

            for (int j = 0; j < alto; j++)
            {
                int oy = sy0 + j;
                int dy = destY + j;
                if (oy < 0 || oy >= altoOrigen || dy < 0 || dy >= height) continue;
                for (int i = 0; i < ancho; i++)
                {
                    int ox = sx0 + i;
                    int dx = destX + i;
                    if (ox < 0 || ox >= anchoOrigen || dx < 0 || dx >= width) continue;
                    destino[dy * width + dx] = pixelesOrigen[oy * anchoOrigen + ox];
                }
            }

            _mipsSucios = true;
            if (recalculateMipMaps) Apply(true);
        }

        // Comprime el nivel 0 (y regenera/comprime los demás niveles
        // si ya los hay) a DXT1 si no hay alfa variable, o DXT5 si la
        // hay. No hace nada si la textura ya está comprimida.
        public void Compress(bool highQuality)
        {
            if (EsComprimido(format)) return;

            RegenerarSiHaceFalta();

            bool hayAlfaVariable = false;
            Color32[] nivel0 = _niveles[0];
            for (int i = 0; i < nivel0.Length; i++)
            {
                if (nivel0[i].a != 255) { hayAlfaVariable = true; break; }
            }

            TextureFormat nuevoFormato = hayAlfaVariable ? TextureFormat.DXT5 : TextureFormat.DXT1;
            _bloquesComprimidos = CodecDxt.Codificar(_niveles, width, height, nuevoFormato, highQuality);
            format = nuevoFormato;
        }

        // Codifica el nivel 0 (ya decodificado, también si la
        // textura está comprimida) como PNG.
        public byte[] EncodeToPNG() => CodificadorPng.Codificar(_niveles[0], width, height);
    }

    // Codificador/decodificador DXT1/DXT5 real sobre bloques 4x4.
    //
    // Orden declarado: los bloques se recorren por filas de abajo a
    // arriba (fila de bloques 0 = filas inferiores de la textura,
    // coherente con la convención de esta fachada de fila 0 abajo);
    // dentro de cada bloque la primera fila de índices codificada/
    // decodificada es la fila INFERIOR del bloque de 4x4 texels. En
    // los bordes, al codificar los texels fuera de la textura se
    // replican del borde (clamp); al decodificar solo se escriben
    // los texels que caen dentro de la textura.
    internal static class CodecDxt
    {
        internal static byte[] Codificar(Color32[][] niveles, int ancho, int alto, TextureFormat formato, bool altaCalidad)
        {
            bool esDxt1 = formato == TextureFormat.DXT1;
            int bytesPorBloque = esDxt1 ? 8 : 16;

            int tamañoTotal = 0;
            for (int l = 0; l < niveles.Length; l++)
            {
                int a = Math.Max(1, ancho >> l), h = Math.Max(1, alto >> l);
                int bx = (a + 3) / 4, by = (h + 3) / 4;
                tamañoTotal += bx * by * bytesPorBloque;
            }

            var salida = new byte[tamañoTotal];
            int offset = 0;
            for (int l = 0; l < niveles.Length; l++)
            {
                int a = Math.Max(1, ancho >> l), h = Math.Max(1, alto >> l);
                offset = CodificarNivel(niveles[l], a, h, esDxt1, altaCalidad, salida, offset);
            }
            return salida;
        }

        internal static void Decodificar(byte[] bloques, Color32[][] niveles, int ancho, int alto, TextureFormat formato)
        {
            bool esDxt1 = formato == TextureFormat.DXT1;
            int bytesPorBloque = esDxt1 ? 8 : 16;

            int offset = 0;
            for (int l = 0; l < niveles.Length; l++)
            {
                int a = Math.Max(1, ancho >> l), h = Math.Max(1, alto >> l);
                offset = DecodificarNivel(bloques, offset, niveles[l], a, h, esDxt1, bytesPorBloque);
            }
        }

        private static int CodificarNivel(Color32[] nivel, int ancho, int alto, bool esDxt1, bool altaCalidad, byte[] salida, int offset)
        {
            int bloquesX = (ancho + 3) / 4;
            int bloquesY = (alto + 3) / 4;

            var texelsBloque = new Color32[16];

            for (int by = 0; by < bloquesY; by++)
            {
                for (int bx = 0; bx < bloquesX; bx++)
                {
                    LeerBloque(nivel, ancho, alto, bx, by, texelsBloque);

                    if (!esDxt1)
                    {
                        CodificarBloqueAlfa(texelsBloque, salida, offset);
                        offset += 8;
                    }

                    CodificarBloqueColor(texelsBloque, altaCalidad, salida, offset);
                    offset += 8;
                }
            }
            return offset;
        }

        private static int DecodificarNivel(byte[] bloques, int offset, Color32[] nivel, int ancho, int alto, bool esDxt1, int bytesPorBloque)
        {
            int bloquesX = (ancho + 3) / 4;
            int bloquesY = (alto + 3) / 4;

            var texelsBloque = new Color32[16];

            for (int by = 0; by < bloquesY; by++)
            {
                for (int bx = 0; bx < bloquesX; bx++)
                {
                    byte[]? alfasDecodificadas = null;
                    int offsetColor = offset;

                    if (!esDxt1)
                    {
                        alfasDecodificadas = DecodificarBloqueAlfa(bloques, offset);
                        offsetColor = offset + 8;
                    }

                    DecodificarBloqueColor(bloques, offsetColor, texelsBloque);

                    if (alfasDecodificadas != null)
                    {
                        for (int i = 0; i < 16; i++)
                            texelsBloque[i] = new Color32(texelsBloque[i].r, texelsBloque[i].g, texelsBloque[i].b, alfasDecodificadas[i]);
                    }

                    EscribirBloque(nivel, ancho, alto, bx, by, texelsBloque);
                    offset += bytesPorBloque;
                }
            }
            return offset;
        }

        // Fila 0 del arreglo texelsBloque = fila INFERIOR del bloque
        // (coherente con fila 0 abajo en toda la textura). Los
        // texels fuera de rango se replican del borde (clamp).
        private static void LeerBloque(Color32[] nivel, int ancho, int alto, int bx, int by, Color32[] texelsBloque)
        {
            int x0 = bx * 4, y0 = by * 4;
            for (int fila = 0; fila < 4; fila++)
            {
                int y = y0 + fila;
                int yc = y < alto ? y : alto - 1;
                for (int col = 0; col < 4; col++)
                {
                    int x = x0 + col;
                    int xc = x < ancho ? x : ancho - 1;
                    texelsBloque[fila * 4 + col] = nivel[yc * ancho + xc];
                }
            }
        }

        private static void EscribirBloque(Color32[] nivel, int ancho, int alto, int bx, int by, Color32[] texelsBloque)
        {
            int x0 = bx * 4, y0 = by * 4;
            for (int fila = 0; fila < 4; fila++)
            {
                int y = y0 + fila;
                if (y >= alto) continue;
                for (int col = 0; col < 4; col++)
                {
                    int x = x0 + col;
                    if (x >= ancho) continue;
                    nivel[y * ancho + x] = texelsBloque[fila * 4 + col];
                }
            }
        }

        // -------- color (DXT1 / parte de color de DXT5) --------

        private static void CodificarBloqueColor(Color32[] texelsBloque, bool altaCalidad, byte[] salida, int offset)
        {
            ElegirExtremos(texelsBloque, altaCalidad, out int r0, out int g0, out int b0, out int r1, out int g1, out int b1);

            int c0 = EmpaquetarRgb565(r0, g0, b0);
            int c1 = EmpaquetarRgb565(r1, g1, b1);

            // Forzamos siempre el modo de 4 colores: c0 debe ser > c1
            // como valores de 16 bits. Si c0 < c1 se intercambian los
            // extremos (la paleta es la misma); si son iguales se
            // separa un paso el que se pueda.
            if (c0 < c1) { int tmp = c0; c0 = c1; c1 = tmp; }
            else if (c0 == c1)
            {
                if (c0 < 0xFFFF) c0 = c0 + 1;
                else if (c1 > 0) c1 = c1 - 1;
            }

            Color32 p0 = ExpandirRgb565(c0);
            Color32 p1 = ExpandirRgb565(c1);
            Color32 p2 = InterpolarTercios(p0, p1, 2, 1);
            Color32 p3 = InterpolarTercios(p0, p1, 1, 2);

            salida[offset] = (byte)(c0 & 0xFF);
            salida[offset + 1] = (byte)((c0 >> 8) & 0xFF);
            salida[offset + 2] = (byte)(c1 & 0xFF);
            salida[offset + 3] = (byte)((c1 >> 8) & 0xFF);

            uint indices = 0;
            for (int i = 0; i < 16; i++)
            {
                int indice = IndiceMasCercano(texelsBloque[i], p0, p1, p2, p3);
                indices |= (uint)(indice << (i * 2));
            }
            salida[offset + 4] = (byte)(indices & 0xFF);
            salida[offset + 5] = (byte)((indices >> 8) & 0xFF);
            salida[offset + 6] = (byte)((indices >> 16) & 0xFF);
            salida[offset + 7] = (byte)((indices >> 24) & 0xFF);
        }

        private static void DecodificarBloqueColor(byte[] bloques, int offset, Color32[] texelsBloque)
        {
            int c0 = bloques[offset] | (bloques[offset + 1] << 8);
            int c1 = bloques[offset + 2] | (bloques[offset + 3] << 8);
            uint indices = (uint)bloques[offset + 4]
                         | ((uint)bloques[offset + 5] << 8)
                         | ((uint)bloques[offset + 6] << 16)
                         | ((uint)bloques[offset + 7] << 24);

            Color32 p0 = ExpandirRgb565(c0);
            Color32 p1 = ExpandirRgb565(c1);
            Color32 p2 = InterpolarTercios(p0, p1, 2, 1);
            Color32 p3 = InterpolarTercios(p0, p1, 1, 2);

            for (int i = 0; i < 16; i++)
            {
                int indice = (int)((indices >> (i * 2)) & 0x3);
                Color32 color = indice == 0 ? p0 : indice == 1 ? p1 : indice == 2 ? p2 : p3;
                texelsBloque[i] = new Color32(color.r, color.g, color.b, 255);
            }
        }

        private static int IndiceMasCercano(Color32 c, Color32 p0, Color32 p1, Color32 p2, Color32 p3)
        {
            int mejor = 0;
            long mejorDist = DistanciaCuadrada(c, p0);
            long d = DistanciaCuadrada(c, p1);
            if (d < mejorDist) { mejorDist = d; mejor = 1; }
            d = DistanciaCuadrada(c, p2);
            if (d < mejorDist) { mejorDist = d; mejor = 2; }
            d = DistanciaCuadrada(c, p3);
            if (d < mejorDist) { mejorDist = d; mejor = 3; }
            return mejor;
        }

        private static long DistanciaCuadrada(Color32 a, Color32 b)
        {
            long dr = a.r - b.r, dg = a.g - b.g, db = a.b - b.b;
            return dr * dr + dg * dg + db * db;
        }

        private static Color32 InterpolarTercios(Color32 p0, Color32 p1, int pesoP0, int pesoP1)
        {
            return new Color32(
                (byte)((pesoP0 * p0.r + pesoP1 * p1.r) / 3),
                (byte)((pesoP0 * p0.g + pesoP1 * p1.g) / 3),
                (byte)((pesoP0 * p0.b + pesoP1 * p1.b) / 3),
                255);
        }

        private static int EmpaquetarRgb565(int r, int g, int b)
        {
            r = Mathf.Clamp(r, 0, 255);
            g = Mathf.Clamp(g, 0, 255);
            b = Mathf.Clamp(b, 0, 255);
            return ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
        }

        private static Color32 ExpandirRgb565(int c)
        {
            int r5 = (c >> 11) & 31, g6 = (c >> 5) & 63, b5 = c & 31;
            return new Color32(
                (byte)((r5 << 3) | (r5 >> 2)),
                (byte)((g6 << 2) | (g6 >> 4)),
                (byte)((b5 << 3) | (b5 >> 2)),
                255);
        }

        // Elige los extremos (r0,g0,b0) y (r1,g1,b1) del bloque.
        // highQuality=false: min/max por canal insetado 1/16 hacia
        // el centro. highQuality=true: prueba varios candidatos
        // (min/max, insetados 1/16 y 1/8, y extremos por el eje
        // principal aproximado por PCA simple) y se queda con el de
        // menor error cuadrático total tras cuantizar a 565 y asignar
        // índices.
        private static void ElegirExtremos(Color32[] texelsBloque, bool altaCalidad,
            out int r0, out int g0, out int b0, out int r1, out int g1, out int b1)
        {
            int minR = 255, minG = 255, minB = 255, maxR = 0, maxG = 0, maxB = 0;
            long sumaR = 0, sumaG = 0, sumaB = 0;
            for (int i = 0; i < 16; i++)
            {
                Color32 c = texelsBloque[i];
                if (c.r < minR) minR = c.r; if (c.r > maxR) maxR = c.r;
                if (c.g < minG) minG = c.g; if (c.g > maxG) maxG = c.g;
                if (c.b < minB) minB = c.b; if (c.b > maxB) maxB = c.b;
                sumaR += c.r; sumaG += c.g; sumaB += c.b;
            }

            // Candidato base: min/max insetado 1/16.
            int insetR = (maxR - minR) / 16, insetG = (maxG - minG) / 16, insetB = (maxB - minB) / 16;
            int candR0 = Math.Min(255, maxR - insetR), candG0 = Math.Min(255, maxG - insetG), candB0 = Math.Min(255, maxB - insetB);
            int candR1 = Math.Max(0, minR + insetR), candG1 = Math.Max(0, minG + insetG), candB1 = Math.Max(0, minB + insetB);

            // Locales: la función local de candidatos no puede capturar
            // los parámetros out (CS1628); se asignan al final.
            int mejorR0 = candR0, mejorG0 = candG0, mejorB0 = candB0;
            int mejorR1 = candR1, mejorG1 = candG1, mejorB1 = candB1;

            if (!altaCalidad)
            {
                r0 = mejorR0; g0 = mejorG0; b0 = mejorB0;
                r1 = mejorR1; g1 = mejorG1; b1 = mejorB1;
                return;
            }

            long mejorError = ErrorTotal(texelsBloque, mejorR0, mejorG0, mejorB0, mejorR1, mejorG1, mejorB1);

            void ProbarCandidato(int cr0, int cg0, int cb0, int cr1, int cg1, int cb1)
            {
                long error = ErrorTotal(texelsBloque, cr0, cg0, cb0, cr1, cg1, cb1);
                if (error < mejorError)
                {
                    mejorError = error;
                    mejorR0 = cr0; mejorG0 = cg0; mejorB0 = cb0;
                    mejorR1 = cr1; mejorG1 = cg1; mejorB1 = cb1;
                }
            }

            // Min/max a secas.
            ProbarCandidato(maxR, maxG, maxB, minR, minG, minB);

            // Insetado 1/8.
            int inset8R = (maxR - minR) / 8, inset8G = (maxG - minG) / 8, inset8B = (maxB - minB) / 8;
            ProbarCandidato(
                Math.Min(255, maxR - inset8R), Math.Min(255, maxG - inset8G), Math.Min(255, maxB - inset8B),
                Math.Max(0, minR + inset8R), Math.Max(0, minG + inset8G), Math.Max(0, minB + inset8B));

            // Eje principal aproximado: dirección desde el centroide
            // hacia el texel más lejano (pseudo-PCA de un solo eje),
            // proyectando todos los texels sobre esa dirección para
            // hallar los extremos reales del bloque sobre el eje.
            double cR = sumaR / 16.0, cG = sumaG / 16.0, cB = sumaB / 16.0;
            double dirR = 0, dirG = 0, dirB = 0, mejorDistCentroide = -1;
            for (int i = 0; i < 16; i++)
            {
                Color32 c = texelsBloque[i];
                double dr = c.r - cR, dg = c.g - cG, db = c.b - cB;
                double dist = dr * dr + dg * dg + db * db;
                if (dist > mejorDistCentroide) { mejorDistCentroide = dist; dirR = dr; dirG = dg; dirB = db; }
            }
            double longitud = Math.Sqrt(dirR * dirR + dirG * dirG + dirB * dirB);
            if (longitud > 1e-6)
            {
                dirR /= longitud; dirG /= longitud; dirB /= longitud;
                double projMin = double.MaxValue, projMax = double.MinValue;
                for (int i = 0; i < 16; i++)
                {
                    Color32 c = texelsBloque[i];
                    double proj = (c.r - cR) * dirR + (c.g - cG) * dirG + (c.b - cB) * dirB;
                    if (proj < projMin) projMin = proj;
                    if (proj > projMax) projMax = proj;
                }
                int pcaR0 = Mathf.Clamp((int)Math.Round(cR + projMax * dirR), 0, 255);
                int pcaG0 = Mathf.Clamp((int)Math.Round(cG + projMax * dirG), 0, 255);
                int pcaB0 = Mathf.Clamp((int)Math.Round(cB + projMax * dirB), 0, 255);
                int pcaR1 = Mathf.Clamp((int)Math.Round(cR + projMin * dirR), 0, 255);
                int pcaG1 = Mathf.Clamp((int)Math.Round(cG + projMin * dirG), 0, 255);
                int pcaB1 = Mathf.Clamp((int)Math.Round(cB + projMin * dirB), 0, 255);
                ProbarCandidato(pcaR0, pcaG0, pcaB0, pcaR1, pcaG1, pcaB1);
            }

            r0 = mejorR0; g0 = mejorG0; b0 = mejorB0;
            r1 = mejorR1; g1 = mejorG1; b1 = mejorB1;
        }

        private static long ErrorTotal(Color32[] texelsBloque, int r0, int g0, int b0, int r1, int g1, int b1)
        {
            int c0 = EmpaquetarRgb565(r0, g0, b0);
            int c1 = EmpaquetarRgb565(r1, g1, b1);
            if (c0 < c1) { int tmp = c0; c0 = c1; c1 = tmp; }
            else if (c0 == c1)
            {
                if (c0 < 0xFFFF) c0 = c0 + 1;
                else if (c1 > 0) c1 = c1 - 1;
            }

            Color32 p0 = ExpandirRgb565(c0);
            Color32 p1 = ExpandirRgb565(c1);
            Color32 p2 = InterpolarTercios(p0, p1, 2, 1);
            Color32 p3 = InterpolarTercios(p0, p1, 1, 2);

            long total = 0;
            for (int i = 0; i < 16; i++)
            {
                Color32 c = texelsBloque[i];
                long d0 = DistanciaCuadrada(c, p0);
                long d1 = DistanciaCuadrada(c, p1);
                long d2 = DistanciaCuadrada(c, p2);
                long d3 = DistanciaCuadrada(c, p3);
                long menor = d0;
                if (d1 < menor) menor = d1;
                if (d2 < menor) menor = d2;
                if (d3 < menor) menor = d3;
                total += menor;
            }
            return total;
        }

        // -------- alfa (DXT5) --------

        private static void CodificarBloqueAlfa(Color32[] texelsBloque, byte[] salida, int offset)
        {
            byte a0 = 0, a1 = 255;
            for (int i = 0; i < 16; i++)
            {
                byte a = texelsBloque[i].a;
                if (a > a0) a0 = a;
                if (a < a1) a1 = a;
            }

            salida[offset] = a0;
            salida[offset + 1] = a1;

            ulong indices = 0;
            if (a0 > a1)
            {
                var paleta = new int[8];
                paleta[0] = a0; paleta[1] = a1;
                for (int i = 1; i <= 6; i++)
                    paleta[1 + i] = ((7 - i) * a0 + i * a1) / 7;

                for (int i = 0; i < 16; i++)
                {
                    int a = texelsBloque[i].a;
                    int mejor = 0;
                    int mejorDist = Math.Abs(a - paleta[0]);
                    for (int k = 1; k < 8; k++)
                    {
                        int dist = Math.Abs(a - paleta[k]);
                        if (dist < mejorDist) { mejorDist = dist; mejor = k; }
                    }
                    indices |= (ulong)mejor << (i * 3);
                }
            }
            // si a0==a1 (alfa constante), los índices quedan a 0.

            for (int b = 0; b < 6; b++)
                salida[offset + 2 + b] = (byte)((indices >> (b * 8)) & 0xFF);
        }

        private static byte[] DecodificarBloqueAlfa(byte[] bloques, int offset)
        {
            byte a0 = bloques[offset];
            byte a1 = bloques[offset + 1];

            ulong indices = 0;
            for (int b = 0; b < 6; b++)
                indices |= (ulong)bloques[offset + 2 + b] << (b * 8);

            var paleta = new int[8];
            paleta[0] = a0;
            paleta[1] = a1;
            if (a0 > a1)
            {
                for (int i = 1; i <= 6; i++)
                    paleta[1 + i] = ((7 - i) * a0 + i * a1) / 7;
            }
            else
            {
                for (int i = 1; i <= 4; i++)
                    paleta[1 + i] = ((5 - i) * a0 + i * a1) / 5;
                paleta[6] = 0;
                paleta[7] = 255;
            }

            var resultado = new byte[16];
            for (int i = 0; i < 16; i++)
            {
                int indice = (int)((indices >> (i * 3)) & 0x7);
                resultado[i] = (byte)paleta[indice];
            }
            return resultado;
        }
    }

    public sealed class Sprite : Object
    {
        /// <summary>El Image plano de la fachada guarda el sprite por
        /// nombre; esta conversión deja asignarle un Sprite real.</summary>
        public static implicit operator string(Sprite sprite) => sprite?.name ?? string.Empty;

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