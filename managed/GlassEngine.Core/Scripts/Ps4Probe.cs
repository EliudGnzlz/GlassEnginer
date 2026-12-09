using System;
using System.Collections.Generic;
using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de verificación de la pieza PS-4: Texture2D real de la fachada UnityEngine.
    /// Ejecuta todas las comprobaciones de forma síncrona en Start().
    /// </summary>
    public class Ps4Probe : GlassBehaviour
    {
        private int _ok;
        private int _total;

        // Colores del patrón S1: orden de índice y*width+x.
        private static readonly Color32 S1C00 = new Color32(10, 20, 30, 40);
        private static readonly Color32 S1C10 = new Color32(50, 60, 70, 80);
        private static readonly Color32 S1C01 = new Color32(90, 100, 110, 120);
        private static readonly Color32 S1C11 = new Color32(130, 140, 150, 160);

        // Bytes esperados por formato en S1.
        private static readonly Dictionary<TextureFormat, byte[]> S1Esperados =
            new Dictionary<TextureFormat, byte[]>
            {
                {
                    TextureFormat.RGBA32,
                    new byte[]
                    {
                        10, 20, 30, 40,
                        50, 60, 70, 80,
                        90, 100, 110, 120,
                        130, 140, 150, 160
                    }
                },
                {
                    TextureFormat.ARGB32,
                    new byte[]
                    {
                        40, 10, 20, 30,
                        80, 50, 60, 70,
                        120, 90, 100, 110,
                        160, 130, 140, 150
                    }
                },
                {
                    TextureFormat.BGRA32,
                    new byte[]
                    {
                        30, 20, 10, 40,
                        70, 60, 50, 80,
                        110, 100, 90, 120,
                        150, 140, 130, 160
                    }
                },
                {
                    TextureFormat.RGB24,
                    new byte[]
                    {
                        10, 20, 30,
                        50, 60, 70,
                        90, 100, 110,
                        130, 140, 150
                    }
                },
                {
                    TextureFormat.Alpha8,
                    new byte[] { 40, 80, 120, 160 }
                },
                {
                    TextureFormat.RGB565,
                    new byte[] { 0xA3, 0x08, 0xE8, 0x31, 0x2D, 0x5B, 0x72, 0x84 }
                },
                {
                    TextureFormat.RGBA4444,
                    new byte[] { 0x12, 0x01, 0x45, 0x33, 0x67, 0x56, 0x9A, 0x88 }
                },
                {
                    TextureFormat.ARGB4444,
                    new byte[] { 0x11, 0x20, 0x34, 0x53, 0x66, 0x75, 0x89, 0xA8 }
                }
            };

        // Colores esperados tras cargar los bytes crudos en S1.
        private static readonly Dictionary<TextureFormat, Color32[]> S1Decodificados =
            new Dictionary<TextureFormat, Color32[]>
            {
                {
                    TextureFormat.RGBA32,
                    new Color32[]
                    {
                        new Color32(10, 20, 30, 40),
                        new Color32(50, 60, 70, 80),
                        new Color32(90, 100, 110, 120),
                        new Color32(130, 140, 150, 160)
                    }
                },
                {
                    TextureFormat.ARGB32,
                    new Color32[]
                    {
                        new Color32(10, 20, 30, 40),
                        new Color32(50, 60, 70, 80),
                        new Color32(90, 100, 110, 120),
                        new Color32(130, 140, 150, 160)
                    }
                },
                {
                    TextureFormat.BGRA32,
                    new Color32[]
                    {
                        new Color32(10, 20, 30, 40),
                        new Color32(50, 60, 70, 80),
                        new Color32(90, 100, 110, 120),
                        new Color32(130, 140, 150, 160)
                    }
                },
                {
                    TextureFormat.RGB24,
                    new Color32[]
                    {
                        new Color32(10, 20, 30, 255),
                        new Color32(50, 60, 70, 255),
                        new Color32(90, 100, 110, 255),
                        new Color32(130, 140, 150, 255)
                    }
                },
                {
                    TextureFormat.Alpha8,
                    new Color32[]
                    {
                        new Color32(255, 255, 255, 40),
                        new Color32(255, 255, 255, 80),
                        new Color32(255, 255, 255, 120),
                        new Color32(255, 255, 255, 160)
                    }
                },
                {
                    TextureFormat.RGB565,
                    new Color32[]
                    {
                        new Color32(8, 20, 24, 255),
                        new Color32(49, 60, 66, 255),
                        new Color32(90, 101, 107, 255),
                        new Color32(132, 142, 148, 255)
                    }
                },
                {
                    TextureFormat.RGBA4444,
                    new Color32[]
                    {
                        new Color32(0, 17, 17, 34),
                        new Color32(51, 51, 68, 85),
                        new Color32(85, 102, 102, 119),
                        new Color32(136, 136, 153, 170)
                    }
                },
                {
                    TextureFormat.ARGB4444,
                    new Color32[]
                    {
                        new Color32(0, 17, 17, 34),
                        new Color32(51, 51, 68, 85),
                        new Color32(85, 102, 102, 119),
                        new Color32(136, 136, 153, 170)
                    }
                }
            };

        // Seis colores distintos para el flujo tipo SaveFileMetaData de S6.
        private static readonly Color32 S6C0 = new Color32(1, 2, 3, 4);
        private static readonly Color32 S6C1 = new Color32(5, 6, 7, 8);
        private static readonly Color32 S6C2 = new Color32(9, 10, 11, 12);
        private static readonly Color32 S6C3 = new Color32(13, 14, 15, 16);
        private static readonly Color32 S6C4 = new Color32(17, 18, 19, 20);
        private static readonly Color32 S6C5 = new Color32(21, 22, 23, 24);

        public override void Start()
        {
            _ok = 0;
            _total = 0;

            // S1: ida y vuelta de bytes crudos por formato.
            TextureFormat[] formatosS1 =
            {
                TextureFormat.RGBA32,
                TextureFormat.ARGB32,
                TextureFormat.BGRA32,
                TextureFormat.RGB24,
                TextureFormat.Alpha8,
                TextureFormat.RGB565,
                TextureFormat.RGBA4444,
                TextureFormat.ARGB4444
            };

            Color32[] coloresS1 = { S1C00, S1C10, S1C01, S1C11 };

            foreach (TextureFormat formato in formatosS1)
            {
                Texture2D t = new Texture2D(2, 2, formato, false);
                t.SetPixels32(new Color32[] { coloresS1[0], coloresS1[1], coloresS1[2], coloresS1[3] });

                byte[] crudos = t.GetRawTextureData();
                byte[] esperados = S1Esperados[formato];
                Check($"S1 {formato} bytes", BytesIguales(crudos, esperados), DetalleBytes(crudos, esperados));

                Texture2D t2 = new Texture2D(2, 2, formato, false);
                t2.LoadRawTextureData(esperados);

                Color32[] leidos =
                {
                    (Color32)t2.GetPixel(0, 0),
                    (Color32)t2.GetPixel(1, 0),
                    (Color32)t2.GetPixel(0, 1),
                    (Color32)t2.GetPixel(1, 1)
                };

                Color32[] decodificados = S1Decodificados[formato];
                Check($"S1 {formato} inversa", Color32ArreglosIguales(leidos, decodificados),
                    DetalleColor32(leidos, decodificados));
            }

            // S3: 4x4 RGBA32 con cadena de mipmaps.
            Texture2D t3 = new Texture2D(4, 4, TextureFormat.RGBA32, true);
            LlenarPatronS3(t3);

            Check("S3 niveles", t3.mipmapCount == 3, $"niveles={t3.mipmapCount}");

            byte[] crudos3 = t3.GetRawTextureData();
            Check("S3 tamaño crudo", crudos3.Length == 84, $"len={crudos3.Length}");

            Color32 s3L1A = (Color32)t3.GetPixel(0, 0, 1);
            Check("S3 L1(0,0)", s3L1A == new Color32(20, 20, 20, 255),
                $"real=({s3L1A.r},{s3L1A.g},{s3L1A.b},{s3L1A.a})");

            Color32 s3L1B = (Color32)t3.GetPixel(1, 1, 1);
            Check("S3 L1(1,1)", s3L1B == new Color32(100, 100, 100, 255),
                $"real=({s3L1B.r},{s3L1B.g},{s3L1B.b},{s3L1B.a})");

            Color32 s3L2 = (Color32)t3.GetPixel(0, 0, 2);
            Check("S3 L2(1x1)", s3L2 == new Color32(60, 60, 60, 255),
                $"real=({s3L2.r},{s3L2.g},{s3L2.b},{s3L2.a})");

            bool offsets3 =
                crudos3.Length >= 84 &&
                crudos3[64] == 20 && crudos3[65] == 20 && crudos3[66] == 20 && crudos3[67] == 255 &&
                crudos3[80] == 60 && crudos3[81] == 60 && crudos3[82] == 60 && crudos3[83] == 255;
            Check("S3 offsets crudos", offsets3, DetalleS3Offsets(crudos3));

            Texture2D t3Apply = new Texture2D(4, 4, TextureFormat.RGBA32, true);
            LlenarPatronS3(t3Apply);
            t3Apply.Apply();
            Color32 s3ApplyL2 = (Color32)t3Apply.GetPixel(0, 0, 2);
            Check("S3 Apply regenera", s3ApplyL2 == new Color32(60, 60, 60, 255),
                $"real=({s3ApplyL2.r},{s3ApplyL2.g},{s3ApplyL2.b},{s3ApplyL2.a})");

            Texture2D t3SinMips = new Texture2D(4, 4, TextureFormat.RGBA32, false);
            byte[] crudos3SinMips = t3SinMips.GetRawTextureData();
            Check("S3 sin mipmaps", t3SinMips.mipmapCount == 1 && crudos3SinMips.Length == 64,
                $"niveles={t3SinMips.mipmapCount} len={crudos3SinMips.Length}");

            // S4: LoadRawTextureData valida tamaños.
            Texture2D t4 = new Texture2D(2, 2, TextureFormat.RGBA32, false);

            try
            {
                t4.LoadRawTextureData(new byte[15]);
                Check("S4 tamaño menor", false, "no lanzó");
            }
            catch (ArgumentException)
            {
                Check("S4 tamaño menor", true);
            }
            catch (Exception ex)
            {
                Check("S4 tamaño menor", false, ex.GetType().Name);
            }

            try
            {
                t4.LoadRawTextureData(new byte[17]);
                Check("S4 tamaño mayor", false, "no lanzó");
            }
            catch (ArgumentException)
            {
                Check("S4 tamaño mayor", true);
            }
            catch (Exception ex)
            {
                Check("S4 tamaño mayor", false, ex.GetType().Name);
            }

            try
            {
                t4.LoadRawTextureData((byte[])null);
                Check("S4 null", false, "no lanzó");
            }
            catch (ArgumentNullException)
            {
                Check("S4 null", true);
            }
            catch (Exception ex)
            {
                Check("S4 null", false, ex.GetType().Name);
            }

            Texture2D t4ConMips = new Texture2D(4, 4, TextureFormat.RGBA32, true);
            try
            {
                t4ConMips.LoadRawTextureData(new byte[64]);
                Check("S4 sin niveles", false, "no lanzó");
            }
            catch (ArgumentException)
            {
                Check("S4 sin niveles", true);
            }
            catch (Exception ex)
            {
                Check("S4 sin niveles", false, ex.GetType().Name);
            }

            // S5: formatos sin diseño de bytes lanzan NotSupportedException en el constructor.
            TextureFormat[] formatosSinDiseno =
            {
                TextureFormat.DXT1,
                TextureFormat.BC7,
                TextureFormat.ASTC_4x4,
                TextureFormat.ETC2_RGBA8,
                TextureFormat.RHalf
            };

            foreach (TextureFormat formato in formatosSinDiseno)
            {
                try
                {
                    var noUsado = new Texture2D(2, 2, formato, false);
                    Check($"S5 {formato}", false, "no lanzó");
                }
                catch (NotSupportedException)
                {
                    Check($"S5 {formato}", true);
                }
                catch (Exception ex)
                {
                    Check($"S5 {formato}", false, ex.GetType().Name);
                }
            }

            // S6: flujo tipo SaveFileMetaData con ARGB32 sin mipmaps.
            Color32[] seis = { S6C0, S6C1, S6C2, S6C3, S6C4, S6C5 };

            Texture2D t6 = new Texture2D(3, 2, TextureFormat.ARGB32, false);
            t6.SetPixels32(seis);
            byte[] crudos6 = t6.GetRawTextureData();
            Check("S6 flujo meta tamaño", crudos6.Length == 24, $"len={crudos6.Length}");

            Texture2D t6Cargada = new Texture2D(3, 2, (TextureFormat)(int)t6.format, false);
            t6Cargada.LoadRawTextureData(crudos6);
            Color32[] leidos6 = t6Cargada.GetPixels32();
            Check("S6 flujo meta píxeles", Color32ArreglosIguales(leidos6, seis),
                DetalleColor32(leidos6, seis));

            Check("S6 flujo meta formato", t6Cargada.format == TextureFormat.ARGB32,
                $"formato={t6Cargada.format}");

            // S7: tamaño impar con cadena de mipmaps.
            Texture2D t7 = new Texture2D(5, 3, TextureFormat.RGBA32, true);
            byte[] crudos7 = t7.GetRawTextureData();
            Check("S7 impar niveles", t7.mipmapCount == 3, $"niveles={t7.mipmapCount}");
            Check("S7 impar tamaño", crudos7.Length == 72, $"len={crudos7.Length}");

            // S8: nivel de mip fuera de rango.
            try
            {
                var color = (Color32)new Texture2D(2, 2, TextureFormat.RGBA32, false).GetPixel(0, 0, 5);
                Check("S8 nivel fuera de rango", false, "no lanzó");
            }
            catch (ArgumentOutOfRangeException)
            {
                Check("S8 nivel fuera de rango", true);
            }
            catch (Exception ex)
            {
                Check("S8 nivel fuera de rango", false, ex.GetType().Name);
            }

            Debug.Log($"[PS4] FIN {_ok}/{_total} OK");
        }

        /// <summary>
        /// Registra el resultado de una comprobación.
        /// </summary>
        private void Check(string nombre, bool ok, string detalle = "")
        {
            _total++;
            if (ok)
            {
                _ok++;
            }

            Debug.Log($"[PS4] {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        /// <summary>
        /// Rellena el patrón 4x4 de S3.
        /// </summary>
        private static void LlenarPatronS3(Texture2D t)
        {
            for (int y = 0; y < 4; y++)
            {
                for (int x = 0; x < 4; x++)
                {
                    t.SetPixel(x, y,
                        new Color32((byte)(x * 40), (byte)(y * 40), (byte)((x + y) * 20), 255));
                }
            }
        }

        /// <summary>
        /// Compara dos arreglos de bytes.
        /// </summary>
        private static bool BytesIguales(byte[] a, byte[] b)
        {
            if (ReferenceEquals(a, b))
            {
                return true;
            }

            if (a == null || b == null || a.Length != b.Length)
            {
                return false;
            }

            for (int i = 0; i < a.Length; i++)
            {
                if (a[i] != b[i])
                {
                    return false;
                }
            }

            return true;
        }

        /// <summary>
        /// Compara dos colores Color32.
        /// </summary>
        private static bool Color32Igual(Color32 a, Color32 b)
        {
            return a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a;
        }

        /// <summary>
        /// Compara dos arreglos de Color32 elemento a elemento.
        /// </summary>
        private static bool Color32ArreglosIguales(Color32[] a, Color32[] b)
        {
            if (ReferenceEquals(a, b))
            {
                return true;
            }

            if (a == null || b == null || a.Length != b.Length)
            {
                return false;
            }

            for (int i = 0; i < a.Length; i++)
            {
                if (!Color32Igual(a[i], b[i]))
                {
                    return false;
                }
            }

            return true;
        }

        /// <summary>
        /// Detalle de la primera diferencia entre dos arreglos de bytes.
        /// </summary>
        private static string DetalleBytes(byte[] real, byte[] esperado)
        {
            if (real == null)
            {
                return "real=null";
            }

            if (esperado == null)
            {
                return "esperado=null";
            }

            int n = Math.Min(real.Length, esperado.Length);
            for (int i = 0; i < n; i++)
            {
                if (real[i] != esperado[i])
                {
                    return $"len={real.Length} diff[{i}]={real[i]} esperado={esperado[i]}";
                }
            }

            return $"len={real.Length} esperadoLen={esperado.Length}";
        }

        /// <summary>
        /// Detalle de la primera diferencia entre dos arreglos de Color32.
        /// </summary>
        private static string DetalleColor32(Color32[] real, Color32[] esperado)
        {
            if (real == null)
            {
                return "real=null";
            }

            if (esperado == null)
            {
                return "esperado=null";
            }

            int n = Math.Min(real.Length, esperado.Length);
            for (int i = 0; i < n; i++)
            {
                if (!Color32Igual(real[i], esperado[i]))
                {
                    return $"diff[{i}] real=({real[i].r},{real[i].g},{real[i].b},{real[i].a}) " +
                           $"esp=({esperado[i].r},{esperado[i].g},{esperado[i].b},{esperado[i].a})";
                }
            }

            return $"len={real.Length} esperadoLen={esperado.Length}";
        }

        /// <summary>
        /// Detalle de los offsets crudos de S3.
        /// </summary>
        private static string DetalleS3Offsets(byte[] crudos)
        {
            if (crudos == null)
            {
                return "raw=null";
            }

            if (crudos.Length < 84)
            {
                return $"len={crudos.Length}";
            }

            return $"L1[0]=({crudos[64]},{crudos[65]},{crudos[66]},{crudos[67]}) " +
                   $"L2[0]=({crudos[80]},{crudos[81]},{crudos[82]},{crudos[83]})";
        }
    }
}
