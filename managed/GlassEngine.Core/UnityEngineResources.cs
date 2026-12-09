using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using GlassEngine.Core;
using GlassEngine.Core.Hosting;

namespace UnityEngine
{
    // ==========================================
    // FACHADA PS-1B — Resources
    // ==========================================
    // Resources.Load<T> para activos de datos ScriptableObject convertidos
    // (<dataPath>/<ruta espejo>.asset.json). Resuelve contra cualquier carpeta
    // Resources bajo Application.dataPath y devuelve la instancia compartida.
    public static class Resources
    {
        /// <summary>
        /// Carga el activo en <paramref name="path"/> (relativa a una carpeta Resources,
        /// sin extensión). null con aviso si no existe o no es cargable; null sin aviso
        /// si existe pero no es asignable a <typeparamref name="T"/>.
        /// </summary>
        public static T Load<T>(string path) where T : Object
        {
            try
            {
                return (CargadorRecursos.Cargar(path, typeof(T)) as T)!;
            }
            catch (Exception ex)
            {
                Debug.LogWarning($"Resources.Load: fallo inesperado cargando '{path}': {ex.Message}");
                return null!;
            }
        }
    }

    /// <summary>Índice de carpetas Resources, caché de instancias por GUID y carga de assets de datos.</summary>
    internal static class CargadorRecursos
    {
        private const string ExtensionAsset = ".asset.json";
        private const string CarpetaResources = "Resources";
        private const long FileIdObjetoPrincipal = 11400000;

        // Un único candado para índice, caché y carga (lock de C# es reentrante en el mismo hilo).
        private static readonly object s_candado = new();

        private static string? s_dataPath;
        private static Dictionary<string, string> s_indice = new(StringComparer.Ordinal);
        private static readonly Dictionary<string, ScriptableObject> s_instancias = new(StringComparer.Ordinal);
        private static Dictionary<string, string>? s_registro;

        internal static Object? Cargar(string? path, Type esperado)
        {
            if (string.IsNullOrEmpty(path))
                return null;
            string? clave = Normalizar(path);
            if (clave is null)
                return null;

            lock (s_candado)
            {
                string dataPath = Application.dataPath ?? string.Empty;
                Sincronizar(dataPath);
                if (!s_indice.TryGetValue(clave, out string? archivo))
                {
                    Debug.LogWarning($"Resources.Load: no hay ningún recurso '{path}' (clave '{clave}') en las carpetas Resources de {dataPath}");
                    return null;
                }
                return CargarArchivo(archivo, esperado, new SesionCarga(dataPath), avisarIncompatible: false);
            }
        }

        // Recorta, '\' → '/', quita '/' iniciales y la extensión real del
        // activo (.asset) si el llamante la trae: los nombres con puntos
        // (p. ej. «Goblin.archer») son claves válidas tal cual, así que no
        // se recorta tras cualquier punto (defecto cazado en revisión).
        private static string? Normalizar(string path)
        {
            string ruta = path.Trim().Replace('\\', '/').TrimStart('/');
            const string extension = ".asset";
            if (ruta.EndsWith(extension, StringComparison.OrdinalIgnoreCase))
                ruta = ruta.Substring(0, ruta.Length - extension.Length);
            return ruta.Length == 0 ? null : ruta;
        }

        // Si cambia dataPath: índice nuevo, caché de instancias y registro vacíos.
        private static void Sincronizar(string dataPath)
        {
            if (s_dataPath is not null && string.Equals(s_dataPath, dataPath, StringComparison.Ordinal))
                return;
            s_dataPath = dataPath;
            s_indice = ConstruirIndice(dataPath);
            s_instancias.Clear();
            s_registro = null;
        }

        // ---------- Índice de carpetas Resources ----------

        private static Dictionary<string, string> ConstruirIndice(string dataPath)
        {
            var indice = new Dictionary<string, string>(StringComparer.Ordinal);
            if (dataPath.Length == 0 || !Directory.Exists(dataPath))
                return indice;
            BuscarCarpetasResources(dataPath, indice, new HashSet<string>(StringComparer.Ordinal));
            return indice;
        }

        private static void BuscarCarpetasResources(string directorio, Dictionary<string, string> indice, HashSet<string> avisados)
        {
            foreach (string sub in Listar(directorio, archivos: false))
            {
                if (string.Equals(Path.GetFileName(sub), CarpetaResources, StringComparison.OrdinalIgnoreCase))
                    RegistrarArchivos(sub, sub, indice, avisados);
                BuscarCarpetasResources(sub, indice, avisados);
            }
        }

        private static void RegistrarArchivos(string raiz, string directorio, Dictionary<string, string> indice, HashSet<string> avisados)
        {
            foreach (string archivo in Listar(directorio, archivos: true))
            {
                if (!archivo.EndsWith(ExtensionAsset, StringComparison.OrdinalIgnoreCase))
                    continue;
                string relativa = Path.GetRelativePath(raiz, archivo).Replace('\\', '/');
                string clave = relativa.Substring(0, relativa.Length - ExtensionAsset.Length);
                if (indice.TryAdd(clave, archivo))
                    continue;
                if (avisados.Add(clave))
                    Debug.LogWarning($"Resources: la clave '{clave}' aparece en varias carpetas Resources; se usa {indice[clave]} y se ignora {archivo}");
            }
            foreach (string sub in Listar(directorio, archivos: false))
                RegistrarArchivos(raiz, sub, indice, avisados);
        }

        // Enumeración determinista: nombres ordenados (Ordinal).
        private static string[] Listar(string directorio, bool archivos)
        {
            try
            {
                string[] entradas = archivos ? Directory.GetFiles(directorio) : Directory.GetDirectories(directorio);
                Array.Sort(entradas, StringComparer.Ordinal);
                return entradas;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                Debug.LogWarning($"Resources: no se pudo recorrer {directorio}: {ex.Message}");
                return Array.Empty<string>();
            }
        }

        // ---------- Carga de un asset ----------

        private static ScriptableObject? CargarArchivo(string archivo, Type esperado, SesionCarga sesion, bool avisarIncompatible)
        {
            JsonDocument documento;
            try
            {
                documento = JsonDocument.Parse(File.ReadAllText(archivo));
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
            {
                Debug.LogWarning($"Resources: asset ilegible {archivo}: {ex.Message}");
                return null;
            }

            using (documento)
            {
                JsonElement raiz = documento.RootElement;
                string? script = LeerCadena(raiz, "script");
                if (string.IsNullOrWhiteSpace(script))
                {
                    Debug.LogWarning($"Resources: el asset {archivo} no declara 'script'; se ignora");
                    return null;
                }
                string? guid = LeerCadena(raiz, "guid");
                string claveCache = ClaveCache(guid, archivo);

                if (s_instancias.TryGetValue(claveCache, out ScriptableObject? existente))
                    return Compatible(existente, esperado, archivo, sesion, avisarIncompatible);

                ScriptableObject? instancia = null;
                try
                {
                    Type? tipo = RuntimeBridge.ResolveScriptType(script);
                    if (tipo is null)
                    {
                        Debug.LogWarning($"Resources: no se encuentra el tipo de script '{script}' ({archivo})");
                        return null;
                    }
                    if (!typeof(ScriptableObject).IsAssignableFrom(tipo))
                    {
                        Debug.LogWarning($"Resources: el tipo {tipo.FullName} de {archivo} no deriva de ScriptableObject");
                        return null;
                    }
                    if (!esperado.IsAssignableFrom(tipo))
                    {
                        if (avisarIncompatible)
                            AvisarIncompatible(tipo, esperado, archivo, sesion);
                        return null;
                    }

                    // Sin OnEnable todavía; se registra antes de poblar (referencias mutuas y autorreferencias).
                    instancia = (ScriptableObject)Activator.CreateInstance(tipo, nonPublic: true)!;
                    s_instancias[claveCache] = instancia;
                    string? nombre = LeerCadena(raiz, "name");
                    if (nombre is not null)
                        instancia.name = nombre;

                    if (raiz.TryGetProperty("fields", out JsonElement campos))
                        SerializedFields.Apply(instancia, campos, sesion.Avisar, CrearResolver(guid, instancia, archivo, sesion));

                    instancia.OnEnable();
                    return instancia;
                }
                catch (Exception ex)
                {
                    // No se cachea un fracaso.
                    if (instancia is not null
                        && s_instancias.TryGetValue(claveCache, out ScriptableObject? cacheada)
                        && ReferenceEquals(cacheada, instancia))
                        s_instancias.Remove(claveCache);
                    Exception causa = ex is TargetInvocationException { InnerException: { } interna } ? interna : ex;
                    Debug.LogWarning($"Resources: fallo cargando {archivo}: {causa.Message}");
                    return null;
                }
            }
        }

        private static string ClaveCache(string? guid, string archivo) =>
            string.IsNullOrWhiteSpace(guid)
                ? "ruta:" + Path.GetFullPath(archivo)
                : "guid:" + guid.Trim().ToLowerInvariant();

        private static ScriptableObject? Compatible(ScriptableObject instancia, Type esperado, string archivo, SesionCarga sesion, bool avisar)
        {
            if (esperado.IsInstanceOfType(instancia))
                return instancia;
            if (avisar)
                AvisarIncompatible(instancia.GetType(), esperado, archivo, sesion);
            return null;
        }

        private static void AvisarIncompatible(Type tipo, Type esperado, string archivo, SesionCarga sesion) =>
            sesion.Avisar($"resources|incompatible|{archivo}|{esperado.FullName}",
                $"Resources: {archivo} ({tipo.FullName}) no es asignable a {esperado.FullName}; la referencia queda null");

        // ---------- Resolución de referencias {"$ref": …} ----------

        private static Func<JsonElement, Type, object?> CrearResolver(string? guidActual, ScriptableObject actual, string archivo, SesionCarga sesion)
        {
            return (valor, tipoCampo) =>
            {
                if (valor.ValueKind != JsonValueKind.Object
                    || !valor.TryGetProperty("$ref", out JsonElement referencia)
                    || referencia.ValueKind != JsonValueKind.Object)
                {
                    sesion.Avisar($"resources|ref|forma|{archivo}|{tipoCampo.FullName}",
                        $"Resources: {archivo}: valor {valor.ValueKind} sin forma $ref para {tipoCampo.Name}; queda null");
                    return null;
                }

                long fileId = LeerEntero(referencia, "fileID");
                string? guid = LeerCadena(referencia, "guid");
                // $ref.type no se usa en esta versión.

                if (string.IsNullOrWhiteSpace(guid))
                {
                    if (fileId == 0)
                        return null;
                    if (fileId == FileIdObjetoPrincipal)
                        return Compatible(actual, tipoCampo, archivo, sesion, avisar: true);
                    sesion.Avisar($"resources|ref|local|{archivo}|{fileId}",
                        $"Resources: {archivo}: referencia local a subobjeto (fileID {fileId}) no soportada; queda null");
                    return null;
                }

                string guidRef = guid.Trim();
                if (guidActual is not null && string.Equals(guidRef, guidActual.Trim(), StringComparison.OrdinalIgnoreCase))
                    return Compatible(actual, tipoCampo, archivo, sesion, avisar: true);

                return ResolverPorGuid(guidRef, tipoCampo, archivo, sesion);
            };
        }

        private static object? ResolverPorGuid(string guid, Type tipoCampo, string origen, SesionCarga sesion)
        {
            if (s_instancias.TryGetValue("guid:" + guid.ToLowerInvariant(), out ScriptableObject? ya))
                return Compatible(ya, tipoCampo, origen, sesion, avisar: true);

            Dictionary<string, string>? registro = ObtenerRegistro(sesion);
            if (registro is null)
                return null;
            if (!registro.TryGetValue(guid, out string? rutaUnity))
            {
                sesion.Avisar($"resources|ref|guid|{guid}",
                    $"Resources: {origen}: el GUID {guid} no está en el registro de activos; queda null");
                return null;
            }

            string? candidato = Candidato(sesion.DataPath, rutaUnity);
            if (candidato is null || !File.Exists(candidato))
            {
                sesion.Avisar($"resources|ref|no-resoluble|{guid}",
                    $"Resources: referencia a activo no resoluble por GUID en esta versión (ruta del registro: {rutaUnity})");
                return null;
            }
            return CargarArchivo(candidato, tipoCampo, sesion, avisarIncompatible: true);
        }

        // "Assets/x/y.asset" → <dataPath>/x/y.asset.json (null si sale de dataPath).
        private static string? Candidato(string dataPath, string rutaUnity)
        {
            string espejo = rutaUnity.Trim().Replace('\\', '/');
            if (espejo.StartsWith("Assets/", StringComparison.OrdinalIgnoreCase))
                espejo = espejo.Substring("Assets/".Length);
            else if (espejo.StartsWith("Packages/", StringComparison.OrdinalIgnoreCase))
                espejo = espejo.Substring("Packages/".Length);
            int barra = espejo.LastIndexOf('/');
            int punto = espejo.LastIndexOf('.');
            if (punto > barra)
                espejo = espejo.Substring(0, punto);
            if (espejo.Length == 0 || dataPath.Length == 0)
                return null;

            string raiz = Path.GetFullPath(dataPath);
            string candidato = Path.GetFullPath(Path.Combine(raiz, espejo + ExtensionAsset));
            string prefijo = Path.EndsInDirectorySeparator(raiz) ? raiz : raiz + Path.DirectorySeparatorChar;
            return candidato.StartsWith(prefijo, StringComparison.OrdinalIgnoreCase) ? candidato : null;
        }

        // <dataPath>/.glass/guids.json, perezoso; el éxito se cachea por dataPath.
        private static Dictionary<string, string>? ObtenerRegistro(SesionCarga sesion)
        {
            if (s_registro is not null)
                return s_registro;
            if (sesion.RegistroFallido)
                return null;

            string archivo = Path.Combine(sesion.DataPath, ".glass", "guids.json");
            try
            {
                using JsonDocument documento = JsonDocument.Parse(File.ReadAllText(archivo));
                JsonElement raiz = documento.RootElement;
                if (raiz.ValueKind != JsonValueKind.Object
                    || !raiz.TryGetProperty("entradas", out JsonElement entradas)
                    || entradas.ValueKind != JsonValueKind.Object)
                    throw new JsonException("falta el objeto 'entradas'");

                var registro = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                foreach (JsonProperty entrada in entradas.EnumerateObject())
                {
                    string? ruta = LeerCadena(entrada.Value, "ruta");
                    if (!string.IsNullOrWhiteSpace(ruta))
                        registro.TryAdd(entrada.Name, ruta);
                }
                s_registro = registro;
                return registro;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
            {
                sesion.RegistroFallido = true;
                sesion.Avisar("resources|registro",
                    $"Resources: registro de activos {archivo} ausente o ilegible ({ex.Message}); las referencias por GUID quedan null");
                return null;
            }
        }

        // ---------- Ayudantes ----------

        private static string? LeerCadena(JsonElement objeto, string propiedad) =>
            objeto.ValueKind == JsonValueKind.Object
            && objeto.TryGetProperty(propiedad, out JsonElement valor)
            && valor.ValueKind == JsonValueKind.String
                ? valor.GetString()
                : null;

        private static long LeerEntero(JsonElement objeto, string propiedad)
        {
            if (!objeto.TryGetProperty(propiedad, out JsonElement valor))
                return 0;
            if (valor.ValueKind == JsonValueKind.Number && valor.TryGetInt64(out long numero))
                return numero;
            if (valor.ValueKind == JsonValueKind.String && long.TryParse(valor.GetString(), out long desdeTexto))
                return desdeTexto;
            return 0;
        }

        // Una llamada de nivel superior a Load<T> (incluye sus cargas recursivas).
        private sealed class SesionCarga
        {
            private readonly HashSet<string> _avisos = new(StringComparer.Ordinal);

            public SesionCarga(string dataPath) => DataPath = dataPath;

            public string DataPath { get; }
            public bool RegistroFallido { get; set; }

            public void Avisar(string clave, string mensaje)
            {
                if (_avisos.Add(clave))
                    Debug.LogWarning(mensaje);
            }
        }
    }
}
