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
    // (<dataPath>/<ruta espejo>.so.json). Resuelve contra cualquier carpeta
    // Resources bajo Application.dataPath y devuelve la instancia compartida
    // del registro único (guid, fileID) de ScriptableObject.
    public static class Resources
    {
        /// <summary>
        /// Carga el activo en <paramref name="path"/> (relativa a una carpeta Resources,
        /// sin extensión). null con aviso si no existe o no es cargable; null sin aviso
        /// si existe pero no es asignable a <typeparamref name="T"/>.
        /// </summary>
        /// <summary>Forma no genérica de Unity: devuelve Object.</summary>
        public static Object Load(string path) => Load<Object>(path);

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

    /// <summary>Índice de carpetas Resources y carga de assets de datos por el registro único de ScriptableObject.</summary>
    internal static class CargadorRecursos
    {
        private const string ExtensionAsset = ".so.json";
        private const string CarpetaResources = "Resources";

        // Un único candado para índice y carga (lock de C# es reentrante en el mismo hilo).
        private static readonly object s_candado = new();

        private static string? s_dataPath;
        private static Dictionary<string, string> s_indice = new(StringComparer.Ordinal);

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

        // Si cambia dataPath: índice nuevo y registro único vacío (las
        // instancias del proyecto anterior no sirven). La PRIMERA
        // sincronización (sin dataPath previo) NO limpia: el registro
        // puede traer ya instancias creadas por campos de la escena
        // cargada, del mismo proyecto (convergencia: el primer Load
        // borraba el registro y creaba una segunda instancia).
        private static void Sincronizar(string dataPath)
        {
            if (s_dataPath is not null && string.Equals(s_dataPath, dataPath, StringComparison.Ordinal))
                return;
            bool cambioProyecto = s_dataPath is not null;
            s_dataPath = dataPath;
            s_indice = ConstruirIndice(dataPath);
            if (cambioProyecto)
                ScriptableObject.LimpiarCompartidos();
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

        // Convergencia: un `.asset` convierte a UN solo `.so.json`
        // (multi-objeto); Load lee ese archivo y crea o devuelve la
        // instancia del registro ÚNICO (guid, fileID) de ScriptableObject.
        // El objeto principal es objects[0]; su tipo se comprueba ANTES
        // de crear la instancia (un T incompatible no crea nada).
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
                string? guid = LeerCadena(raiz, "guid");
                if (string.IsNullOrWhiteSpace(guid))
                {
                    Debug.LogWarning($"Resources: el asset {archivo} no declara 'guid'; se ignora");
                    return null;
                }
                guid = guid.Trim();
                if (!raiz.TryGetProperty("objects", out JsonElement objetos)
                    || objetos.ValueKind != JsonValueKind.Array
                    || objetos.GetArrayLength() == 0)
                {
                    Debug.LogWarning($"Resources: el asset {archivo} no trae objetos; se ignora");
                    return null;
                }
                JsonElement principal = objetos[0];
                long fileIdPrincipal = principal.TryGetProperty("fileID", out JsonElement f) && f.TryGetInt64(out long v) ? v : 0;
                if (fileIdPrincipal == 0)
                {
                    Debug.LogWarning($"Resources: el objeto principal de {archivo} no trae fileID; se ignora");
                    return null;
                }
                string? clase = LeerCadena(principal, "class");
                if (string.IsNullOrWhiteSpace(clase))
                {
                    Debug.LogWarning($"Resources: el asset {archivo} no declara 'class'; se ignora");
                    return null;
                }
                Type? tipo = RuntimeBridge.ResolveTypeForAsset(clase);
                if (tipo is null || !typeof(ScriptableObject).IsAssignableFrom(tipo))
                {
                    Debug.LogWarning($"Resources: el tipo '{clase}' de {archivo} no se puede cargar como ScriptableObject");
                    return null;
                }
                if (!esperado.IsAssignableFrom(tipo))
                {
                    if (avisarIncompatible)
                        AvisarIncompatible(tipo, esperado, archivo, sesion);
                    return null;
                }
                try
                {
                    Func<JsonElement, Type, object?> resolverLocal =
                        CrearResolverLocal(guid, raiz, archivo, sesion);
                    ScriptableObject? instancia = ScriptableObject.ResolverDesdeJson(
                        guid, fileIdPrincipal, raiz, resolverLocal, sesion.Avisar);
                    if (instancia is null)
                        return null;
                    return Compatible(instancia, esperado, archivo, sesion, avisarIncompatible);
                }
                catch (Exception ex)
                {
                    Exception causa = ex is TargetInvocationException { InnerException: { } interna } ? interna : ex;
                    Debug.LogWarning($"Resources: fallo cargando {archivo}: {causa.Message}");
                    return null;
                }
            }
        }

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

        // Resolver con el contexto del asset que se está cargando: una
        // $ref sin guid (o con el guid de este asset) es un objeto del
        // MISMO asset (el principal es la instancia que se está
        // poblando, ya registrada; un sub-objeto se crea desde el mismo
        // JSON); una $ref con otro guid va al registro compartido.
        private static Func<JsonElement, Type, object?> CrearResolverLocal(string guidActual, JsonElement raizActual, string archivo, SesionCarga sesion)
        {
            Func<JsonElement, Type, object?>? resolver = null;
            resolver = (valor, tipoCampo) =>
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
                if (fileId == 0)
                    return null;

                object? resuelto;
                if (string.IsNullOrWhiteSpace(guid)
                    || string.Equals(guid.Trim(), guidActual, StringComparison.OrdinalIgnoreCase))
                {
                    resuelto = ScriptableObject.ResolverDesdeJson(
                        guidActual, fileId, raizActual, resolver, sesion.Avisar);
                }
                else if (typeof(ScriptableObject).IsAssignableFrom(tipoCampo))
                {
                    resuelto = ScriptableObject.ResolverReferencia(referencia, sesion.Avisar);
                }
                else
                {
                    // AudioClip/Texture/Material/etc dentro de un SO:
                    // activo por guid, no ScriptableObject.
                    resuelto = GlassEngine.Core.Hosting.SerializedFields.ResolverReferenciaActivo(
                        referencia, tipoCampo, sesion.Avisar);
                }
                if (resuelto is null)
                    return null;
                return resuelto is ScriptableObject so
                    ? Compatible(so, tipoCampo, archivo, sesion, avisar: true)
                    : tipoCampo.IsInstanceOfType(resuelto) ? resuelto : null;
            };
            return resolver;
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

            public void Avisar(string clave, string mensaje)
            {
                if (_avisos.Add(clave))
                    Debug.LogWarning(mensaje);
            }
        }
    }
}
