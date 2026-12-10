// =====================================================================
// UnityEngineGraphics.cs
// ---------------------------------------------------------------------
// Superficie CPU de gráficos para GlassEngine. Implementa RenderTexture,
// Graphics, GL y ScreenCapture con un almacén real de píxeles en CPU,
// suficiente para recetas como la miniatura de guardado de NeoFPS
// (GL.LoadPixelMatrix(0,1,1,0) + Graphics.DrawTexture sobre una captura
// de pantalla) y para el uso general de blits/dibujo fuera de pantalla.
//
// MODELO DE COORDENADAS (obligatorio en todo el archivo)
// ---------------------------------------------------------------------
// - Todos los almacenes de píxeles: fila 0 = ABAJO. Índice = y*ancho+x
//   con y contado desde abajo (igual que el resto de la fachada).
// - La matriz de píxeles de GL mapea cada píxel destino (dx,dy), con dy
//   desde abajo, a coordenadas de dibujo (mx,my):
//     mx = left + (dx+0.5)/W * (right-left)
//     my = bottom + (dy+0.5)/H * (top-bottom)
//   donde W,H son ancho/alto del destino activo en el momento de dibujar.
// - Graphics.DrawTexture interpreta su Rect en espacio GUI: rect.y es el
//   borde SUPERIOR y la coordenada vertical crece hacia abajo:
//     u = (mx - rect.x) / rect.width         // 0 en el borde izquierdo
//     f = (my - rect.y) / rect.height        // 0 en el borde superior
//   Solo se dibuja donde 0<=u<1 y 0<=f<1 (tolerancia cero: fuera de ese
//   rango no se toca el destino). La fuente se muestrea en coordenadas
//   continuas de texel (centros de texel en enteros):
//     sx = u*srcW - 0.5
//     syDesdeArriba = f*srcH - 0.5
//     sy = (srcH-1) - syDesdeArriba        // sy desde abajo para indexar
// - Con GL.LoadPixelMatrix(0,1,1,0) y DrawTexture(Rect(0,0,1,1), captura)
//   la fila superior del destino recibe la fila superior de la fuente:
//   la orientación se conserva (receta de miniatura de NeoFPS).
// - GL.LoadPixelMatrix() sin argumentos equivale a
//   LoadPixelMatrix(0, anchoDestino, altoDestino, 0), evaluado contra el
//   destino activo en el momento de dibujar (igual que Unity). Es también
//   el estado inicial de la matriz.
// - Graphics.Blit NO usa la matriz de píxeles: mapea el destino entero a
//   la fuente entera conservando orientación (dy,sy desde abajo):
//     sx = (dx+0.5)/W*srcW - 0.5
//     sy = (dy+0.5)/H*srcH - 0.5
//
// LÍMITES DECLARADOS
// ---------------------------------------------------------------------
// - El almacén CPU de RenderTexture tiene UN solo nivel: sin mipmaps ni
//   generación automática (autoGenerateMips/useMipMap se guardan pero no
//   producen nada) ni MSAA (antiAliasing se guarda, sin efecto) ni búfer
//   de profundidad (DiscardContents ignora la parte de profundidad).
// - Solo RenderTextureFormat.ARGB32, Default y BGRA32 tienen almacén real
//   (los tres se representan como Color32, sin exponer orden de bytes).
//   Cualquier otro formato: el constructor lo acepta, pero Create() y
//   cualquier dibujo/limpieza/lectura lanzan NotSupportedException con el
//   nombre del formato. No se finge soporte.
// - Graphics.DrawTexture(..., Material) y Graphics.Blit(..., Material)
//   IGNORAN el material: no hay paso de shaders en este camino, solo CPU.
// - No existe backbuffer: dibujar o limpiar sin RenderTexture.active es
//   un error claro (InvalidOperationException). ScreenCapture, sin
//   puente nativo disponible o sin fotograma capturable, devuelve null
//   en vez de lanzar (a diferencia de Unity, que nunca devuelve null).
// - Tras Graphics.Blit(origen, destino[,material]) con destino no nulo,
//   RenderTexture.active queda igual a destino (comportamiento de Unity).
// - DiscardContents() limpia el color a transparente (Unity deja el
//   contenido indefinido; aquí se limpia de forma determinista).
// - Usar un RenderTexture sin Create() previo (SetRenderTarget,
//   DrawTexture, Blit, GL.Clear, ReadPixels) crea su almacén
//   automáticamente: la receta de NeoFPS no llama a Create().
// - ScreenCapture.CaptureScreenshot escribe PNG real a disco con un
//   codificador propio mínimo (zlib de System.IO.Compression);
//   superSize escala la captura con muestreo bilineal.
// - No hay subida a GPU en este camino: lo dibujado vive en CPU y se
//   lee con Texture2D.ReadPixels desde el RenderTexture activo.
// =====================================================================

using System.IO.Compression;
using GlassEngine.Core;

namespace UnityEngine
{
    /// <summary>Formatos de RenderTexture soportados por la fachada (valores iguales a Unity).</summary>
    public enum RenderTextureFormat
    {
        ARGB32 = 0, Depth = 1, ARGBHalf = 2, Shadowmap = 3, RGB565 = 4, ARGB4444 = 5,
        ARGB1555 = 6, Default = 7, ARGB2101010 = 8, DefaultHDR = 9, ARGB64 = 10,
        ARGBFloat = 11, RGFloat = 12, RGHalf = 13, RFloat = 14, RHalf = 15, R8 = 16,
        ARGBInt = 17, RGInt = 18, RInt = 19, BGRA32 = 20, RGB111110Float = 21, RG32 = 22,
        RGBAUShort = 23, RG16 = 24, BGRA10101010_XR = 25, BGR101010_XR = 26, R16 = 27
    }

    /// <summary>Modo de conversión de color al leer/escribir la RenderTexture (solo se guarda, declarado).</summary>
    public enum RenderTextureReadWrite { Default = 0, Linear = 1, sRGB = 2 }

    /// <summary>
    /// Textura destino de dibujo con almacén CPU real. Ver límites de formato en la
    /// cabecera del archivo: solo ARGB32/Default/BGRA32 tienen almacén.
    /// </summary>
    public class RenderTexture : Texture
    {
        private Color32[]? _pixeles;

        public int depth { get; }
        public RenderTextureFormat format { get; }
        public RenderTextureReadWrite readWrite { get; }
        public bool isCreated { get; private set; }

        public bool autoGenerateMips { get; set; } = true;
        public bool useMipMap { get; set; } = false;
        public int antiAliasing { get; set; } = 1;

        /// <summary>RenderTexture activa actualmente como destino de dibujo (equivalente al backbuffer de Unity, que no existe aquí).</summary>
        public static RenderTexture? active
        {
            get => Graphics.RenderTargetActivo;
            set => Graphics.SetRenderTarget(value);
        }

        public RenderTexture(int width, int height, int depth)
            : this(width, height, depth, RenderTextureFormat.Default, RenderTextureReadWrite.Default) { }

        public RenderTexture(int width, int height, int depth, RenderTextureFormat format)
            : this(width, height, depth, format, RenderTextureReadWrite.Default) { }

        public RenderTexture(int width, int height, int depth, RenderTextureFormat format, RenderTextureReadWrite readWrite)
        {
            this.width = Math.Max(1, width);
            this.height = Math.Max(1, height);
            this.depth = depth;
            this.format = format;
            this.readWrite = readWrite;
        }

        /// <summary>Lanza si el formato no tiene almacén CPU real (ver límites de cabecera).</summary>
        private void ExigirFormatoSoportado()
        {
            if (format != RenderTextureFormat.ARGB32 && format != RenderTextureFormat.Default && format != RenderTextureFormat.BGRA32)
                throw new NotSupportedException(
                    $"RenderTexture con formato '{format}' no tiene almacén CPU en esta fachada; solo ARGB32, Default y BGRA32 están soportados.");
        }

        /// <summary>Crea el almacén (relleno transparente) si no existe. Devuelve true si queda creada.</summary>
        public bool Create()
        {
            ExigirFormatoSoportado();
            if (!isCreated)
            {
                _pixeles = new Color32[width * height];
                isCreated = true;
            }
            return true;
        }

        public bool IsCreated() => isCreated;

        /// <summary>Libera el almacén; si esta RenderTexture era la activa, el activo pasa a null.</summary>
        public void Release()
        {
            _pixeles = null;
            isCreated = false;
            if (Graphics.RenderTargetActivo == this)
                Graphics.SetRenderTarget(null);
        }

        public void DiscardContents() => DiscardContents(true, true);

        /// <summary>La profundidad no tiene almacén (declarado); solo discardColor tiene efecto real.</summary>
        public void DiscardContents(bool discardColor, bool discardDepth)
        {
            if (!discardColor || !isCreated || _pixeles == null) return;
            var transparente = new Color32(0, 0, 0, 0);
            for (int i = 0; i < _pixeles.Length; i++) _pixeles[i] = transparente;
        }

        /// <summary>Asegura el almacén (creándolo si hace falta) y devuelve la referencia directa.</summary>
        internal Color32[] AsegurarPixeles()
        {
            Create();
            return _pixeles!;
        }

        internal override Color32[]? ObtenerPixeles32() => AsegurarPixeles();
    }

    /// <summary>Estado de matriz de píxeles / viewport de GL para un destino concreto.</summary>
    internal struct EstadoGL
    {
        public float left, right, bottom, top;
        public bool matrizPorDefecto; // true = GL.LoadPixelMatrix() sin argumentos (se recalcula contra el destino activo)
        public Rect viewport;
        public bool viewportPorDefecto; // true = destino entero
    }

    /// <summary>
    /// Operaciones de dibujo sobre RenderTexture: DrawTexture (con mezcla alfa y matriz
    /// de píxeles de GL) y Blit (sin mezcla, destino entero, ignora matriz/viewport).
    /// </summary>
    public static class Graphics
    {
        private static RenderTexture? _activo;
        internal static RenderTexture? RenderTargetActivo => _activo;

        // Estado de GL vigente (matriz de píxeles + viewport); la pila de
        // PushMatrix/PopMatrix vive en GL.
        internal static EstadoGL EstadoActual = EstadoGLPorDefecto();

        internal static EstadoGL EstadoGLPorDefecto() => new EstadoGL
        {
            matrizPorDefecto = true,
            viewportPorDefecto = true,
            viewport = new Rect(0, 0, 0, 0)
        };

        public static void SetRenderTarget(RenderTexture? rt)
        {
            if (rt != null) rt.AsegurarPixeles(); // puede lanzar NotSupportedException si el formato no está soportado
            _activo = rt;
            // Al cambiar de destino, el viewport vuelve a ser el destino
            // entero (como Unity); la matriz de píxeles se conserva, y si
            // es la de por defecto se recalcula contra el nuevo destino.
            var e = EstadoActual;
            e.viewportPorDefecto = true;
            e.viewport = new Rect(0, 0, 0, 0);
            EstadoActual = e;
        }

        public static void SetRenderTarget(RenderTexture? rt, int mipLevel)
        {
            if (mipLevel != 0)
                throw new ArgumentOutOfRangeException(nameof(mipLevel), "El almacén CPU de RenderTexture tiene un solo nivel (mip 0).");
            SetRenderTarget(rt);
        }

        public static void DrawTexture(Rect rect, Texture source) => DrawTexture(rect, source, null);

        /// <summary>El material se ignora: no hay paso de shaders en el camino CPU (declarado en cabecera).</summary>
        public static void DrawTexture(Rect rect, Texture source, Material? material)
        {
            if (source == null) throw new ArgumentNullException(nameof(source));
            var destino = _activo ?? throw new InvalidOperationException(
                "Graphics.DrawTexture requiere una RenderTexture activa (RenderTexture.active); no existe backbuffer en esta fachada.");
            if (rect.width <= 0 || rect.height <= 0) return;

            var pixelesDestino = destino.AsegurarPixeles();
            var pixelesFuente = ObtenerPixelesFuente(source, destino);

            int W = destino.width, H = destino.height;
            var (left, right, bottom, top) = ResolverMatriz(W, H);
            var vp = ResolverViewport(W, H);

            int srcW = source.width, srcH = source.height;

            for (int dy = 0; dy < H; dy++)
            {
                if (dy < vp.y0 || dy >= vp.y1) continue;
                double my = bottom + (dy + 0.5) / H * (top - bottom);
                for (int dx = 0; dx < W; dx++)
                {
                    if (dx < vp.x0 || dx >= vp.x1) continue;
                    double mx = left + (dx + 0.5) / W * (right - left);

                    double u = (mx - rect.x) / rect.width;
                    double f = (my - rect.y) / rect.height;
                    if (u < 0 || u >= 1 || f < 0 || f >= 1) continue;

                    double sx = u * srcW - 0.5;
                    double syDesdeArriba = f * srcH - 0.5;
                    double sy = (srcH - 1) - syDesdeArriba;

                    var colorSrc = Muestrear(pixelesFuente, srcW, srcH, sx, sy, source.filterMode);
                    int idxDst = dy * W + dx;
                    pixelesDestino[idxDst] = Mezclar(colorSrc, pixelesDestino[idxDst]);
                }
            }
        }

        public static void Blit(Texture source, RenderTexture? dest) => Blit(source, dest, null);

        /// <summary>El material se ignora (declarado en cabecera).</summary>
        public static void Blit(Texture source, RenderTexture? dest, Material? material)
        {
            if (source == null) throw new ArgumentNullException(nameof(source));
            var destino = dest ?? _activo ?? throw new InvalidOperationException(
                "Graphics.Blit requiere una RenderTexture destino o un RenderTexture.active; no existe backbuffer en esta fachada.");

            var pixelesDestino = destino.AsegurarPixeles();
            var pixelesFuente = ObtenerPixelesFuente(source, destino);

            int W = destino.width, H = destino.height;
            int srcW = source.width, srcH = source.height;

            for (int dy = 0; dy < H; dy++)
            {
                double sy = (dy + 0.5) / H * srcH - 0.5;
                for (int dx = 0; dx < W; dx++)
                {
                    double sx = (dx + 0.5) / W * srcW - 0.5;
                    var colorSrc = Muestrear(pixelesFuente, srcW, srcH, sx, sy, source.filterMode);
                    pixelesDestino[dy * W + dx] = colorSrc;
                }
            }

            // Tras un Blit con destino explícito, la RenderTexture.active pasa a ser ese destino (comportamiento de Unity).
            if (dest != null) SetRenderTarget(dest);
        }

        /// <summary>Dibuja en el RenderTexture.active (error claro si no hay ninguno activo).</summary>
        public static void Blit(Texture source, Material? material)
        {
            var activo = _activo ?? throw new InvalidOperationException(
                "Graphics.Blit(source, material) requiere una RenderTexture.active; no existe backbuffer en esta fachada.");
            Blit(source, activo, material);
        }

        /// <summary>
        /// Obtiene el almacén de la fuente; si la fuente es el mismo RenderTexture que el destino,
        /// devuelve una copia (snapshot) para no realimentar la lectura con la escritura en curso.
        /// </summary>
        private static Color32[] ObtenerPixelesFuente(Texture source, RenderTexture destino)
        {
            var pix = source.ObtenerPixeles32() ?? throw new InvalidOperationException(
                $"La textura fuente '{source.name}' no tiene almacén CPU legible.");
            if (ReferenceEquals(source, destino))
            {
                var copia = new Color32[pix.Length];
                Array.Copy(pix, copia, pix.Length);
                return copia;
            }
            return pix;
        }

        private static (float left, float right, float bottom, float top) ResolverMatriz(int W, int H)
        {
            var e = EstadoActual;
            if (e.matrizPorDefecto) return (0, W, H, 0);
            return (e.left, e.right, e.bottom, e.top);
        }

        private static (int x0, int x1, int y0, int y1) ResolverViewport(int W, int H)
        {
            var e = EstadoActual;
            if (e.viewportPorDefecto) return (0, W, 0, H);
            int x0 = (int)MathF.Round(e.viewport.x);
            int y0 = (int)MathF.Round(e.viewport.y);
            int x1 = x0 + (int)MathF.Round(e.viewport.width);
            int y1 = y0 + (int)MathF.Round(e.viewport.height);
            return (x0, x1, y0, y1);
        }

        /// <summary>Muestrea la fuente según el modo de filtro, con saturación (clamp) a los bordes.</summary>
        internal static Color32 Muestrear(Color32[] pixeles, int ancho, int alto, double sx, double sy, FilterMode filtro)
        {
            if (filtro == FilterMode.Point)
            {
                int ix = ClampIndice((int)Math.Floor(sx + 0.5), ancho);
                int iy = ClampIndice((int)Math.Floor(sy + 0.5), alto);
                return pixeles[iy * ancho + ix];
            }

            int x0 = (int)Math.Floor(sx);
            int y0 = (int)Math.Floor(sy);
            double tx = sx - x0;
            double ty = sy - y0;
            int x0c = ClampIndice(x0, ancho);
            int x1c = ClampIndice(x0 + 1, ancho);
            int y0c = ClampIndice(y0, alto);
            int y1c = ClampIndice(y0 + 1, alto);

            var c00 = pixeles[y0c * ancho + x0c];
            var c10 = pixeles[y0c * ancho + x1c];
            var c01 = pixeles[y1c * ancho + x0c];
            var c11 = pixeles[y1c * ancho + x1c];

            double r = Bilerp(c00.r, c10.r, c01.r, c11.r, tx, ty);
            double g = Bilerp(c00.g, c10.g, c01.g, c11.g, tx, ty);
            double b = Bilerp(c00.b, c10.b, c01.b, c11.b, tx, ty);
            double a = Bilerp(c00.a, c10.a, c01.a, c11.a, tx, ty);

            return new Color32(
                (byte)Math.Clamp((int)Math.Round(r), 0, 255),
                (byte)Math.Clamp((int)Math.Round(g), 0, 255),
                (byte)Math.Clamp((int)Math.Round(b), 0, 255),
                (byte)Math.Clamp((int)Math.Round(a), 0, 255));
        }

        private static double Bilerp(double c00, double c10, double c01, double c11, double tx, double ty)
        {
            double sup = c00 + (c10 - c00) * tx;
            double inf = c01 + (c11 - c01) * tx;
            return sup + (inf - sup) * ty;
        }

        private static int ClampIndice(int i, int tamanio) => Math.Clamp(i, 0, tamanio - 1);

        /// <summary>Mezcla alfa estándar (straight alpha) del color fuente sobre el destino.</summary>
        internal static Color32 Mezclar(Color32 src, Color32 dst)
        {
            float sa = src.a / 255f;
            float da = dst.a / 255f;
            float outA = sa + da * (1 - sa);
            float r = src.r / 255f * sa + dst.r / 255f * (1 - sa);
            float g = src.g / 255f * sa + dst.g / 255f * (1 - sa);
            float b = src.b / 255f * sa + dst.b / 255f * (1 - sa);

            return new Color32(
                (byte)Math.Clamp((int)Math.Round(r * 255f), 0, 255),
                (byte)Math.Clamp((int)Math.Round(g * 255f), 0, 255),
                (byte)Math.Clamp((int)Math.Round(b * 255f), 0, 255),
                (byte)Math.Clamp((int)Math.Round(outA * 255f), 0, 255));
        }
    }

    /// <summary>
    /// Estado de bajo nivel: matriz de píxeles y viewport para el dibujo CPU, y limpieza
    /// de la RenderTexture activa. Ver límites: sin profundidad, sin MSAA.
    /// </summary>
    public static class GL
    {
        public static void LoadPixelMatrix()
        {
            var e = Graphics.EstadoActual;
            e.matrizPorDefecto = true;
            Graphics.EstadoActual = e;
        }

        public static void LoadPixelMatrix(float left, float right, float bottom, float top)
        {
            var e = Graphics.EstadoActual;
            e.matrizPorDefecto = false;
            e.left = left; e.right = right; e.bottom = bottom; e.top = top;
            Graphics.EstadoActual = e;
        }

        /// <summary>Recorta el dibujo de DrawTexture a este rectángulo de píxeles del destino (y desde abajo, como glViewport).</summary>
        public static void Viewport(Rect pixelRect)
        {
            var e = Graphics.EstadoActual;
            e.viewportPorDefecto = false;
            e.viewport = pixelRect;
            Graphics.EstadoActual = e;
        }

        public static void Clear(bool clearDepth, bool clearColor, Color backgroundColor) =>
            Clear(clearDepth, clearColor, backgroundColor, 1f);

        /// <summary>
        /// Limpia el color del destino activo a backgroundColor (si clearColor). La profundidad
        /// no tiene almacén en esta fachada: clearDepth/depth se ignoran (declarado en cabecera).
        /// El viewport NO recorta el Clear: siempre rellena el destino entero.
        /// </summary>
        public static void Clear(bool clearDepth, bool clearColor, Color backgroundColor, float depth)
        {
            var destino = RenderTexture.active ?? throw new InvalidOperationException(
                "GL.Clear requiere una RenderTexture activa (RenderTexture.active); no existe backbuffer en esta fachada.");
            if (!clearColor) return;

            var pixeles = destino.AsegurarPixeles();
            Color32 c = backgroundColor;
            for (int i = 0; i < pixeles.Length; i++) pixeles[i] = c;
        }

        public static void PushMatrix() => _pila.Push(Graphics.EstadoActual);

        public static void PopMatrix()
        {
            if (_pila.Count == 0)
                throw new InvalidOperationException("GL.PopMatrix llamado sin un PushMatrix correspondiente.");
            Graphics.EstadoActual = _pila.Pop();
        }

        private static readonly Stack<EstadoGL> _pila = new();
    }

    /// <summary>
    /// Captura de pantalla. Sin puente nativo disponible o sin fotograma capturable, los
    /// métodos de captura devuelven null (a diferencia de Unity, que nunca devuelve null).
    /// </summary>
    public static class ScreenCapture
    {
        public static Texture2D? CaptureScreenshotAsTexture()
        {
            if (!RuntimeBridge.CaptureBridgeAvailable) return null;

            // Tamaño y píxeles se leen en dos llamadas al puente: entre
            // ambas puede publicarse otro frame. Se verifica la
            // secuencia tras copiar y se reintenta si cambió, para no
            // mezclar dimensiones de un frame con píxeles de otro
            // (revisión cruzada PS-6).
            int ancho = 0, alto = 0;
            byte[]? buffer = null;
            for (int intento = 0; intento < 3; intento++)
            {
                if (!RuntimeBridge.CaptureScreenSizeNative(out ancho, out alto, out long secuencia))
                    return null;
                if (ancho <= 0 || alto <= 0) return null;

                buffer = new byte[ancho * alto * 4];
                int escritos = RuntimeBridge.CaptureScreenPixelsNative(buffer);
                if (escritos < buffer.Length) { buffer = null; continue; }

                if (RuntimeBridge.CaptureScreenSizeNative(out int ancho2, out int alto2, out long secuencia2)
                    && secuencia2 == secuencia && ancho2 == ancho && alto2 == alto)
                    break;
                buffer = null;
            }
            if (buffer == null) return null;

            var textura = new Texture2D(ancho, alto, TextureFormat.RGBA32, false);
            textura.LoadRawTextureData(buffer);
            return textura;
        }

        public static Texture2D? CaptureScreenshotAsTexture(int superSize)
        {
            if (superSize < 1)
                throw new ArgumentOutOfRangeException(nameof(superSize), "superSize debe ser >= 1.");

            var captura = CaptureScreenshotAsTexture();
            if (captura == null) return null;
            if (superSize == 1) return captura;

            int srcW = captura.width, srcH = captura.height;
            int W = srcW * superSize, H = srcH * superSize;

            var pixelesFuente = captura.GetPixels32();
            var pixelesDestino = new Color32[W * H];

            for (int dy = 0; dy < H; dy++)
            {
                double sy = (dy + 0.5) / superSize - 0.5;
                for (int dx = 0; dx < W; dx++)
                {
                    double sx = (dx + 0.5) / superSize - 0.5;
                    pixelesDestino[dy * W + dx] = Graphics.Muestrear(pixelesFuente, srcW, srcH, sx, sy, FilterMode.Bilinear);
                }
            }

            var escalada = new Texture2D(W, H);
            escalada.SetPixels32(pixelesDestino);
            return escalada;
        }

        public static void CaptureScreenshot(string filename) => EscribirCaptura(filename, 1);

        public static void CaptureScreenshot(string filename, int superSize) => EscribirCaptura(filename, superSize);

        private static void EscribirCaptura(string filename, int superSize)
        {
            if (string.IsNullOrEmpty(filename))
                throw new ArgumentException("filename no puede ser nulo ni vacío.", nameof(filename));

            var textura = superSize == 1 ? CaptureScreenshotAsTexture() : CaptureScreenshotAsTexture(superSize);
            if (textura == null)
                throw new InvalidOperationException(
                    "No se pudo capturar la pantalla: no hay puente de captura disponible o no hay fotograma capturable.");

            var png = CodificadorPng.Codificar(textura.GetPixels32(), textura.width, textura.height);
            File.WriteAllBytes(filename, png);
        }
    }

    /// <summary>Codificador PNG mínimo sin dependencias externas: IHDR RGBA de 8 bits, un IDAT (zlib), IEND.</summary>
    internal static class CodificadorPng
    {
        private static readonly byte[] Firma = { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A };
        private static readonly uint[] TablaCrc32 = ConstruirTablaCrc32();

        /// <summary>Codifica píxeles (fila 0 = abajo) a PNG, volteando a orden de escaneo de arriba a abajo.</summary>
        internal static byte[] Codificar(Color32[] pixelesFila0Abajo, int ancho, int alto)
        {
            using var salida = new MemoryStream();
            salida.Write(Firma, 0, Firma.Length);

            EscribirChunk(salida, "IHDR", ConstruirIHDR(ancho, alto));
            EscribirChunk(salida, "IDAT", ComprimirDatosImagen(pixelesFila0Abajo, ancho, alto));
            EscribirChunk(salida, "IEND", Array.Empty<byte>());

            return salida.ToArray();
        }

        private static byte[] ConstruirIHDR(int ancho, int alto)
        {
            var datos = new byte[13];
            EscribirUInt32BigEndian(datos, 0, (uint)ancho);
            EscribirUInt32BigEndian(datos, 4, (uint)alto);
            datos[8] = 8;  // profundidad de bit
            datos[9] = 6;  // tipo de color: RGBA
            datos[10] = 0; // compresión
            datos[11] = 0; // filtro
            datos[12] = 0; // sin entrelazado
            return datos;
        }

        private static byte[] ComprimirDatosImagen(Color32[] pixelesFila0Abajo, int ancho, int alto)
        {
            var crudo = new byte[alto * (1 + ancho * 4)];
            int destino = 0;
            // PNG escribe de arriba a abajo; el almacén tiene fila 0 = abajo, así que se voltea.
            for (int filaPng = 0; filaPng < alto; filaPng++)
            {
                int filaAlmacen = alto - 1 - filaPng;
                crudo[destino++] = 0; // filtro 0 (ninguno) para toda la fila
                int baseFila = filaAlmacen * ancho;
                for (int x = 0; x < ancho; x++)
                {
                    var c = pixelesFila0Abajo[baseFila + x];
                    crudo[destino++] = c.r;
                    crudo[destino++] = c.g;
                    crudo[destino++] = c.b;
                    crudo[destino++] = c.a;
                }
            }

            using var comprimido = new MemoryStream();
            // ZLibStream escribe el flujo zlib completo (cabecera +
            // deflate + Adler32), que es lo que pide el IDAT de PNG.
            using (var zlib = new ZLibStream(comprimido, CompressionLevel.Optimal, leaveOpen: true))
            {
                zlib.Write(crudo, 0, crudo.Length);
            }

            return comprimido.ToArray();
        }

        private static void EscribirChunk(Stream destino, string tipo, byte[] datos)
        {
            var longitud = new byte[4];
            EscribirUInt32BigEndian(longitud, 0, (uint)datos.Length);
            destino.Write(longitud, 0, 4);

            var tipoBytes = new byte[4];
            tipoBytes[0] = (byte)tipo[0];
            tipoBytes[1] = (byte)tipo[1];
            tipoBytes[2] = (byte)tipo[2];
            tipoBytes[3] = (byte)tipo[3];
            destino.Write(tipoBytes, 0, 4);
            destino.Write(datos, 0, datos.Length);

            uint crc = CalcularCrc32(tipoBytes, datos);
            var crcBytes = new byte[4];
            EscribirUInt32BigEndian(crcBytes, 0, crc);
            destino.Write(crcBytes, 0, 4);
        }

        private static void EscribirUInt32BigEndian(byte[] destino, int offset, uint valor)
        {
            destino[offset] = (byte)(valor >> 24);
            destino[offset + 1] = (byte)(valor >> 16);
            destino[offset + 2] = (byte)(valor >> 8);
            destino[offset + 3] = (byte)valor;
        }

        private static uint[] ConstruirTablaCrc32()
        {
            var tabla = new uint[256];
            for (uint i = 0; i < 256; i++)
            {
                uint c = i;
                for (int k = 0; k < 8; k++)
                    c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
                tabla[i] = c;
            }
            return tabla;
        }

        private static uint CalcularCrc32(byte[] tipoBytes, byte[] datos)
        {
            uint crc = 0xFFFFFFFF;
            foreach (var b in tipoBytes) crc = TablaCrc32[(crc ^ b) & 0xFF] ^ (crc >> 8);
            foreach (var b in datos) crc = TablaCrc32[(crc ^ b) & 0xFF] ^ (crc >> 8);
            return crc ^ 0xFFFFFFFF;
        }

    }
}