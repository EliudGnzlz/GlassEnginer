using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using GlassEngine.Core;

namespace UnityEngine
{
    // Valores idénticos a los de Unity; los alias (Metro*, BlackBerryPlayer) comparten valor.
    public enum RuntimePlatform
    {
        OSXEditor = 0,
        OSXPlayer = 1,
        WindowsPlayer = 2,
        OSXWebPlayer = 3,
        OSXDashboardPlayer = 4,
        WindowsWebPlayer = 5,
        WindowsEditor = 7,
        IPhonePlayer = 8,
        PS3 = 9,
        XBOX360 = 10,
        Android = 11,
        NaCl = 12,
        LinuxPlayer = 13,
        FlashPlayer = 15,
        LinuxEditor = 16,
        WebGLPlayer = 17,
        WSAPlayerX86 = 18,
        MetroPlayerX86 = 18,
        WSAPlayerX64 = 19,
        MetroPlayerX64 = 19,
        WSAPlayerARM = 20,
        MetroPlayerARM = 20,
        WP8Player = 21,
        BB10Player = 22,
        BlackBerryPlayer = 22,
        TizenPlayer = 23,
        PSP2 = 24,
        PS4 = 25,
        PSM = 26,
        XboxOne = 27,
        SamsungTVPlayer = 28,
        WiiU = 30,
        tvOS = 31,
        Switch = 32,
        Lumin = 33,
        Stadia = 34,
        CloudRendering = 35,
        GameCoreXboxSeries = 36,
        GameCoreXboxOne = 37,
        PS5 = 38,
        EmbeddedLinux = 39,
        QNX = 40,
        VisionOS = 41,
    }

    public static class Application
    {
        // Carpeta raíz del motor dentro de persistentDataPath (Linux y otros SO), según especificación.
        private const string EngineFolderName = "GlassEnginer";

        // Respaldo cuando el proyecto no declara compañía o producto.
        private const string DefaultCompanyName = "GlassEngine";
        private const string DefaultProductName = "GlassEngineProject";

        // Caché de la info del proyecto (nombre de producto, compañía, versión,
        // dataPath y lista de escenas). Se carga de forma perezosa desde el puente
        // y se invalida cuando cambia la raíz del proyecto que registra el anfitrión
        // (clave "projectRoot"). Esto ocurre al cambiar de proyecto en el editor sin
        // reiniciar el proceso de scripting. Sin puente, la raíz es siempre "" y la
        // caché se carga una sola vez.
        private static readonly object s_infoLock = new object();
        private static bool s_infoLoaded;
        private static string s_productName = "";
        private static string s_companyName = "";
        private static string s_version = "";
        private static string s_dataPath = "";
        private static List<string> s_scenePaths = new List<string>();
        // Raíz del proyecto de la que salió la caché vigente.
        private static string s_projectRoot = "";

        private static readonly object s_persistentLock = new object();
        private static string? s_persistentDataPath;

        // Valor usado solo si el puente no está conectado. −1 = defecto de la plataforma.
        private static int s_targetFrameRateFallback = -1;

        private static void EnsureInfo()
        {
            // Se lee siempre, también con la caché cargada: es una sola llamada FFI
            // por acceso, aceptable porque estos getters no son rutas calientes por
            // fotograma. Sin puente devuelve null, la raíz queda en "" y la caché
            // se carga una vez, como antes.
            string root = RuntimeBridge.AppGetInfo("projectRoot") ?? "";

            // Vía rápida sin candado. Las lecturas volátiles emparejan con las
            // escrituras volátiles del final de la recarga: si se observa la raíz
            // nueva, los campos escritos antes de ella también son visibles.
            if (System.Threading.Volatile.Read(ref s_infoLoaded)
                && root == System.Threading.Volatile.Read(ref s_projectRoot))
            {
                return;
            }

            lock (s_infoLock)
            {
                if (s_infoLoaded && root == s_projectRoot)
                {
                    return;
                }

                s_productName = RuntimeBridge.AppGetInfo("productName") ?? "";
                s_companyName = RuntimeBridge.AppGetInfo("companyName") ?? "";
                s_version = RuntimeBridge.AppGetInfo("version") ?? "";

                string? dataPath = RuntimeBridge.AppGetInfo("dataPath");
                s_dataPath = string.IsNullOrEmpty(dataPath)
                    ? Path.Combine(Environment.CurrentDirectory, "assets")
                    : dataPath;

                int count = RuntimeBridge.AppSceneCount();
                var scenes = new List<string>(count);
                for (int i = 0; i < count; i++)
                {
                    scenes.Add(RuntimeBridge.AppScenePathAt(i) ?? "");
                }
                s_scenePaths = scenes;

                // Invalida persistentDataPath, que se calculó con la compañía y el
                // producto anteriores. No se toma s_persistentLock aquí: su getter
                // lo adquiere y luego llama a EnsureInfo (s_infoLock), y tomarlo
                // dentro de s_infoLock invertiría el orden de candados y podría
                // provocar un interbloqueo. La escritura de una referencia es
                // atómica y el getter vuelve a leer el campo bajo su propio
                // candado; si lo encuentra en null, recalcula llamando a
                // EnsureInfo, que espera a que termine esta recarga. Se escribe
                // antes de publicar la raíz nueva para que ningún lector de la
                // vía rápida vea la raíz nueva junto con la ruta vieja. Queda una
                // ventana residual: un getter que obtuvo compañía y producto viejos
                // justo antes de esta recarga puede guardar la ruta vieja después
                // de este null.
                System.Threading.Volatile.Write(ref s_persistentDataPath, null);

                System.Threading.Volatile.Write(ref s_projectRoot, root);
                System.Threading.Volatile.Write(ref s_infoLoaded, true);
            }
        }

        public static string productName
        {
            get { EnsureInfo(); return s_productName; }
        }

        public static string companyName
        {
            get { EnsureInfo(); return s_companyName; }
        }

        public static string version
        {
            get { EnsureInfo(); return s_version; }
        }

        // Carpeta Assets del proyecto abierto.
        public static string dataPath
        {
            get { EnsureInfo(); return s_dataPath; }
        }

        public static bool isPlaying => RuntimeBridge.AppIsPlaying();

        public static bool isEditor => RuntimeBridge.AppIsEditor();

        // Unity: en el editor, si la Game View tiene foco; en el
        // jugador, si la ventana tiene foco del sistema.
        public static bool isFocused => RuntimeBridge.AppIsFocused();

        public static RuntimePlatform platform
        {
            get
            {
                bool editor = isEditor;
                if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
                {
                    return editor ? RuntimePlatform.WindowsEditor : RuntimePlatform.WindowsPlayer;
                }
                if (RuntimeInformation.IsOSPlatform(OSPlatform.Linux))
                {
                    return editor ? RuntimePlatform.LinuxEditor : RuntimePlatform.LinuxPlayer;
                }
                if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
                {
                    return editor ? RuntimePlatform.OSXEditor : RuntimePlatform.OSXPlayer;
                }
                return RuntimePlatform.LinuxPlayer;
            }
        }

        // Se calcula una sola vez; la carpeta se crea en el primer acceso.
        public static string persistentDataPath
        {
            get
            {
                if (s_persistentDataPath != null)
                {
                    return s_persistentDataPath;
                }

                lock (s_persistentLock)
                {
                    if (s_persistentDataPath != null)
                    {
                        return s_persistentDataPath;
                    }

                    string company = companyName;
                    string product = productName;
                    if (string.IsNullOrEmpty(company))
                    {
                        company = DefaultCompanyName;
                    }
                    if (string.IsNullOrEmpty(product))
                    {
                        product = DefaultProductName;
                    }

                    string path;
                    if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
                    {
                        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                        path = Path.Combine(home, "AppData", "LocalLow", company, product);
                    }
                    else if (RuntimeInformation.IsOSPlatform(OSPlatform.Linux))
                    {
                        string? xdg = Environment.GetEnvironmentVariable("XDG_CONFIG_HOME");
                        string configBase = string.IsNullOrEmpty(xdg)
                            ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".config")
                            : xdg;
                        path = Path.Combine(configBase, EngineFolderName, company, product);
                    }
                    else if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
                    {
                        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                        path = Path.Combine(home, "Library", "Application Support", company, product);
                    }
                    else
                    {
                        string localData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
                        path = Path.Combine(localData, EngineFolderName, company, product);
                    }

                    Directory.CreateDirectory(path);
                    s_persistentDataPath = path;
                    return path;
                }
            }
        }

        public static bool CanStreamedLevelBeLoaded(string levelName)
        {
            if (string.IsNullOrEmpty(levelName))
            {
                return false;
            }

            EnsureInfo();
            string wanted = ToSceneName(levelName);
            foreach (string scenePath in s_scenePaths)
            {
                if (scenePath.Length == 0)
                {
                    continue;
                }
                if (string.Equals(ToSceneName(scenePath), wanted, StringComparison.Ordinal))
                {
                    return true;
                }
            }
            return false;
        }

        public static bool CanStreamedLevelBeLoaded(int levelIndex)
        {
            EnsureInfo();
            return levelIndex >= 0 && levelIndex < s_scenePaths.Count;
        }

        // −1 = defecto de la plataforma. El bucle Rust honra el valor durmiendo el resto
        // del fotograma; el lado C# solo transmite el valor y nunca duerme.
        public static int targetFrameRate
        {
            get
            {
                return RuntimeBridge.ApplicationBridgeAvailable
                    ? RuntimeBridge.AppGetTargetFrameRate()
                    : s_targetFrameRateFallback;
            }
            set
            {
                if (RuntimeBridge.ApplicationBridgeAvailable)
                {
                    RuntimeBridge.AppSetTargetFrameRate(value);
                }
                else
                {
                    s_targetFrameRateFallback = value;
                }
            }
        }

        // En el jugador cierra la aplicación; en el editor detiene el modo Play.
        // La petición la ejecuta el bucle del anfitrión, por lo que no es inmediata.
        /// <summary>Abre la URL en el navegador del sistema, como en Unity.</summary>
        public static void OpenURL(string url)
        {
            if (string.IsNullOrWhiteSpace(url))
                return;
            try
            {
                System.Diagnostics.Process.Start(
                    new System.Diagnostics.ProcessStartInfo(url)
                    { UseShellExecute = true });
            }
            catch (System.Exception ex)
            {
                Debug.LogWarning($"Application.OpenURL: no se pudo abrir '{url}': {ex.Message}");
            }
        }

        public static void Quit()
        {
            if (RuntimeBridge.ApplicationBridgeAvailable)
            {
                RuntimeBridge.AppRequestQuit();
            }
            else
            {
                Debug.LogWarning("Application.Quit: puente de aplicación no conectado; la salida no se ejecutará.");
            }
        }

        // Reduce una ruta o nombre a nombre de escena: nombre de archivo sin ".scene.json"
        // o, en su defecto, sin la última extensión.
        private static string ToSceneName(string value)
        {
            const string sceneSuffix = ".scene.json";

            int separator = value.LastIndexOfAny(new[] { '/', '\\' });
            string name = separator >= 0 ? value.Substring(separator + 1) : value;

            if (name.EndsWith(sceneSuffix, StringComparison.OrdinalIgnoreCase))
            {
                return name.Substring(0, name.Length - sceneSuffix.Length);
            }

            int dot = name.LastIndexOf('.');
            return dot >= 0 ? name.Substring(0, dot) : name;
        }
    }
}
