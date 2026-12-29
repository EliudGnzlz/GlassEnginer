using System;
using System.Collections.Generic;
using System.Text.Json;

namespace UnityEngine
{
    // ==========================================
    // FACHADA F5 — ScriptableObject
    // ==========================================
    // La clase de los activos de datos de Unity: no vive en una
    // entidad, guarda datos con campos serializados y se crea con
    // CreateInstance. En NeoFPS es la base del sistema de grafos de
    // movimiento (MotionGraphBehaviour y su clúster, ~260 scripts
    // colgando de esta cadena) y de los datos de configuración.
    //
    // Alcance v1 (declarado): la clase, CreateInstance y el ciclo
    // OnEnable/OnDisable/OnDestroy funcionan de verdad en C# puro.
    // Paquete 2: un campo cuyo tipo es un ScriptableObject se resuelve
    // al activo compartido por fileID/guid (ver ResolverReferencia):
    // SerializedFields transporta la referencia como etiqueta `$ref`,
    // el puente nativo devuelve el `.so.json` del asset y aquí se
    // instancia UNA vez por (guid, fileID), con sus campos aplicados
    // antes de su OnEnable — como en Unity al cargar. Convergencia:
    // el registro (guid, fileID) es ÚNICO y lo comparte Resources.Load
    // (ver ResolverDesdeJson).

    public class ScriptableObject : Object
    {
        // Activos compartidos (paquete 2; convergencia: registro ÚNICO,
        // también usado por Resources.Load): un (guid, fileID) resuelve
        // siempre a LA MISMA instancia, como en Unity. La instancia se
        // mete en la caché ANTES de aplicar sus campos, para que una
        // referencia cíclica (un nodo que apunta a su padre) encuentre la
        // instancia a medio construir en vez de recursar.
        private static readonly Dictionary<(string Guid, long FileId), ScriptableObject> s_compartidos = new();
        private static readonly object s_bloqueoCompartidos = new();

        // .146 (blink primer Play): OnEnable diferido hasta que la
        // resolución raíz completa. Antes cada sub-objeto llamaba
        // OnEnable al terminar SU Apply, con el contenedor padre a
        // medio aplicar (en caché por ciclos, pero sin todos sus
        // campos: p. ej. la lista SerializeReference de parámetros
        // del grafo si el campo del nodo iba antes en el JSON). Un
        // OnEnable que lee el contenedor veía el grafo incompleto
        // solo en la primera resolución en frío; la caché caliente
        // explicaba el 0 en Plays posteriores. Unity deserializa
        // todo el asset y luego llama OnEnable: aquí se encola en
        // orden de fin de Apply (hojas → contenedor) y se vuelca al
        // cerrar la raíz. Un OnEnable que resuelve otro SO encola
        // el suyo al final de la misma cola, sin volcado anidado.
        // Todo este estado se toca solo bajo s_bloqueoCompartidos
        // (ResolverDesdeJson/Volcar/Limpiar): sin lock propio.
        private static int s_profundidadResolucion;
        private static bool s_volcandoOnEnable;
        private static readonly Queue<(string Guid, long FileId, ScriptableObject Instancia)> s_onEnablePendientes = new();

        // Pendientes cuyo OnEnable nunca corrió no quedan en
        // caché: un cache-hit posterior los serviría sin inicializar.
        private static void RetirarPendientesDeCache()
        {
            while (s_onEnablePendientes.Count > 0)
            {
                var (g, f, pendiente) = s_onEnablePendientes.Dequeue();
                var k = (g, f);
                if (s_compartidos.TryGetValue(k, out ScriptableObject? otra)
                    && ReferenceEquals(otra, pendiente))
                    s_compartidos.Remove(k);
            }
        }

        private static void VolcarOnEnablePendientes()
        {
            if (s_volcandoOnEnable)
                return;
            s_volcandoOnEnable = true;
            try
            {
                while (s_onEnablePendientes.Count > 0)
                {
                    var (guid, fileId, instancia) = s_onEnablePendientes.Dequeue();
                    try
                    {
                        instancia.OnEnable();
                    }
                    catch
                    {
                        // Como antes: un fallo no deja instancias en
                        // caché ni la cola a medias. También salen
                        // las pendientes: su OnEnable nunca corrió y
                        // un cache-hit posterior las serviría sin
                        // inicializar (pez .146).
                        var clave = (guid, fileId);
                        if (s_compartidos.TryGetValue(clave, out ScriptableObject? cacheada)
                            && ReferenceEquals(cacheada, instancia))
                            s_compartidos.Remove(clave);
                        RetirarPendientesDeCache();
                        throw;
                    }
                }
            }
            finally
            {
                s_volcandoOnEnable = false;
            }
        }

        /// <summary>
        /// Resuelve una referencia `{fileID, guid}` de un `.so.json` al
        /// activo compartido (paquete 2). Null si la referencia es nula,
        /// el guid no está en el índice, el fileID no existe en el asset
        /// o la clase no se puede cargar. Los fallos se avisan por
        /// <paramref name="warnOnce"/> (clave, mensaje) y no detienen el
        /// resto de campos.
        /// </summary>
        internal static ScriptableObject? ResolverReferencia(JsonElement referencia, Action<string, string> warnOnce)
        {
            long fileId = referencia.TryGetProperty("fileID", out JsonElement f) && f.TryGetInt64(out long v) ? v : 0;
            if (fileId == 0)
                return null;
            string? guid = referencia.TryGetProperty("guid", out JsonElement g) && g.ValueKind == JsonValueKind.String
                ? g.GetString()
                : null;
            if (string.IsNullOrEmpty(guid))
            {
                warnOnce($"so|{fileId}|sin-guid",
                    "referencia a ScriptableObject sin guid (local a la escena): se deja en null");
                return null;
            }
            string? json = GlassEngine.Core.RuntimeBridge.ScriptableObjectJson(guid);
            if (json is null)
            {
                warnOnce($"so|{guid}|sin-asset",
                    $"ScriptableObject con guid {guid} no está en el índice de assets (.glass/guids.json) o su .so.json no se puede leer: se deja en null");
                return null;
            }
            // Un .inputactions es un InputActionAsset (ScriptableObject en
            // Unity): su JSON trae maps/actions, no objects. Se materializa
            // con FromJson y se comparte por (guid, fileID) como el resto.
            if (json.Contains("\"maps\""))
            {
                lock (s_bloqueoCompartidos)
                {
                    if (s_compartidos.TryGetValue((guid, fileId), out ScriptableObject? ya))
                        return ya;
                    var asset = UnityEngine.InputSystem.InputActionAsset.FromJson(json);
                    s_compartidos[(guid, fileId)] = asset;
                    return asset;
                }
            }
            try
            {
                using JsonDocument doc = JsonDocument.Parse(json);
                return ResolverDesdeJson(guid, fileId, doc.RootElement, resolverReferencias: null, warnOnce);
            }
            catch (JsonException ex)
            {
                warnOnce($"so|{guid}|json",
                    $"el .so.json del asset {guid} no parsea: {ex.Message}; se deja en null");
                return null;
            }
        }

        /// <summary>
        /// Núcleo compartido (convergencia): crea o devuelve la instancia
        /// del objeto <paramref name="fileId"/> del `.so.json` ya parseado
        /// (<paramref name="raiz"/>), con sus campos aplicados antes de
        /// su `OnEnable` y registrada en el registro único antes de
        /// poblar. <paramref name="resolverReferencias"/> resuelve las
        /// `$ref` anidadas de los campos (null: el registro compartido por
        /// guid; con valor: el contexto del cargador, p. ej. Load). Null
        /// con aviso si el objeto no existe, la clase no se carga o la
        /// creación falla; un fallo no deja la instancia en caché.
        /// </summary>
        internal static ScriptableObject? ResolverDesdeJson(string guid, long fileId, JsonElement raiz,
            Func<JsonElement, Type, object?>? resolverReferencias, Action<string, string> warnOnce)
        {
            // Sin resolver del llamante, las $ref del propio asset se
            // resuelven aquí: en Unity un .asset trae sub-objetos que se
            // referencian entre sí con fileID local y sin guid (el grafo
            // de movimiento de NeoFPS: contenedor → nodo raíz → estados,
            // conexiones y condiciones, todos en el mismo asset). Sin
            // esto cada referencia intra-asset quedaba null y el grafo
            // nacía vacío. Una $ref con otro guid va al registro
            // compartido, igual que en Resources.Load.
            if (resolverReferencias is null)
            {
                Func<JsonElement, Type, object?>? local = null;
                local = (valor, tipoCampo) =>
                {
                    if (valor.ValueKind != JsonValueKind.Object
                        || !valor.TryGetProperty("$ref", out JsonElement referencia)
                        || referencia.ValueKind != JsonValueKind.Object)
                        return null;
                    long refFileId = referencia.TryGetProperty("fileID", out JsonElement rf)
                        && rf.TryGetInt64(out long rv) ? rv : 0;
                    if (refFileId == 0)
                        return null;
                    string? refGuid = referencia.TryGetProperty("guid", out JsonElement rg)
                        && rg.ValueKind == JsonValueKind.String ? rg.GetString() : null;
                    bool mismoAsset = string.IsNullOrWhiteSpace(refGuid)
                        || string.Equals(refGuid.Trim(), guid, StringComparison.OrdinalIgnoreCase);
                    object? resuelto = mismoAsset
                        ? ResolverDesdeJson(guid, refFileId, raiz, local, warnOnce)
                        : typeof(ScriptableObject).IsAssignableFrom(tipoCampo)
                            ? ResolverReferencia(referencia, warnOnce)
                            : GlassEngine.Core.Hosting.SerializedFields.ResolverReferenciaActivo(
                                referencia, tipoCampo, warnOnce);
                    return resuelto is not null && tipoCampo.IsInstanceOfType(resuelto)
                        ? resuelto
                        : null;
                };
                resolverReferencias = local;
            }
            lock (s_bloqueoCompartidos)
            {
                var clave = (guid, fileId);
                if (s_compartidos.TryGetValue(clave, out ScriptableObject? compartido))
                    return compartido;
                bool esRaiz = s_profundidadResolucion == 0 && !s_volcandoOnEnable;
                s_profundidadResolucion++;
                try
                {
                return ResolverDesdeJsonInterno(guid, fileId, raiz, resolverReferencias, warnOnce, esRaiz);
                }
                finally
                {
                    s_profundidadResolucion--;
                }
            }
        }

        private static ScriptableObject? ResolverDesdeJsonInterno(string guid, long fileId, JsonElement raiz,
            Func<JsonElement, Type, object?>? resolverReferencias, Action<string, string> warnOnce, bool esRaiz)
        {
            {
                var clave = (guid, fileId);

                JsonElement? objeto = null;
                if (raiz.TryGetProperty("objects", out JsonElement objetos) && objetos.ValueKind == JsonValueKind.Array)
                {
                    foreach (JsonElement o in objetos.EnumerateArray())
                    {
                        if (o.TryGetProperty("fileID", out JsonElement of) && of.TryGetInt64(out long ofv) && ofv == fileId)
                        {
                            objeto = o;
                            break;
                        }
                    }
                }
                if (objeto is null)
                {
                    warnOnce($"so|{guid}|{fileId}|sin-objeto",
                        $"el asset {guid} no trae ningún objeto con fileID {fileId}: se deja en null");
                    return null;
                }
                string? clase = objeto.Value.TryGetProperty("class", out JsonElement c) && c.ValueKind == JsonValueKind.String
                    ? c.GetString()
                    : null;
                Type? tipo = string.IsNullOrEmpty(clase)
                    ? null
                    : GlassEngine.Core.RuntimeBridge.ResolveTypeForAsset(clase);
                if (tipo is null || !typeof(ScriptableObject).IsAssignableFrom(tipo))
                {
                    warnOnce($"so|{guid}|{fileId}|sin-clase",
                        $"la clase '{clase}' del ScriptableObject {guid}:{fileId} no se puede cargar: se deja en null");
                    return null;
                }
                // Sin OnEnable todavía: primero los campos, como en
                // Unity al cargar (deserializar → OnEnable).
                var instancia = (ScriptableObject)Activator.CreateInstance(tipo, nonPublic: true)!;
                s_compartidos[clave] = instancia;
                try
                {
                    if (objeto.Value.TryGetProperty("name", out JsonElement nombre) && nombre.ValueKind == JsonValueKind.String
                        && !string.IsNullOrEmpty(nombre.GetString()))
                        instancia.name = nombre.GetString()!;
                    if (objeto.Value.TryGetProperty("fields", out JsonElement campos) && campos.ValueKind == JsonValueKind.Object)
                        GlassEngine.Core.Hosting.SerializedFields.Apply(instancia, campos, warnOnce, resolverReferencias);
                    // OnEnable diferido (ver s_onEnablePendientes):
                    // solo la raíz vuelca, con todo el asset aplicado.
                    s_onEnablePendientes.Enqueue((guid, fileId, instancia));
                    if (esRaiz)
                        VolcarOnEnablePendientes();
                }
                catch (Exception)
                {
                    if (esRaiz)
                        RetirarPendientesDeCache();
                    // No se cachea un fracaso (regla de Load): la
                    // instancia a medio construir no debe quedar viva.
                    if (s_compartidos.TryGetValue(clave, out ScriptableObject? cacheada)
                        && ReferenceEquals(cacheada, instancia))
                        s_compartidos.Remove(clave);
                    throw;
                }
                return instancia;
            }
        }

        // .152 (blink primer Play): ciclo de domain reload de los
        // SO compartidos. Unity, al entrar/salir de Play con domain
        // reload, llama OnDisable en todos los ScriptableObject
        // cargados, recarga el dominio y vuelve a llamar OnEnable
        // tras deserializar (docs ScriptableObject.OnEnable: también
        // en domain reload para todos los cargados en memoria).
        // Aquí el registro único sobrevive al domain reload simulado
        // (ResetUserStatics), así que sin este ciclo un SO resuelto
        // al cargar la escena en Edit recibía su único OnEnable en
        // Edit y nunca el de Play: un grafo que registra sus
        // parámetros runtime en OnEnable nacía sin registrar en el
        // primer Play y solo quedaba caliente tras el primer acceso
        // que lo inicializaba a mano (ERROR blink-target 1 vez en el
        // primer Play, 0 después; .130/.146 no lo cerraron porque
        // ninguno reproducía este ciclo). Mecanismo general de la
        // fachada para todo SO del registro (guid, fileID), sin
        // filtrar por tipo: OnDisable de todos antes de reiniciar
        // los estáticos de usuario, OnEnable de todos después,
        // antes de los ganchos de arranque y de instanciar la
        // escena. Foto bajo cerrojo y llamadas fuera: un OnEnable
        // que resuelve otro SO lo encola/vuelca por la vía normal y
        // no entra en la foto (ya recibió su OnEnable al resolver).
        // Excepción de un SO no aborta el barrido: se cuenta y se
        // sigue, como el teardown de instancias. Los clones de
        // Instantiate(SO) y los CreateInstance no están en el
        // registro y quedan fuera, igual que un SO runtime de Unity
        // no cargado como asset.
        // Conjunto cerrado del ciclo (pez .152): la foto se toma
        // una vez al deshabilitar y es la misma que se habilita.
        // Un SO que un OnDisable resuelve/registra entra en el
        // conjunto, recibe su OnDisable antes del reset y un solo
        // OnEnable después (el resolutor ya le llamó OnEnable al
        // crearlo: sin cerrar el conjunto recibía otro sin
        // OnDisable intermedio). Un SO resuelto durante la fase
        // OnEnable no entra en la foto: ya recibió su OnEnable al
        // resolver y no se le llama dos veces.
        internal static (List<ScriptableObject> Foto, int Fallos)
            DeshabilitarCompartidosDomainReload(Action<string> log)
        {
            var foto = new List<ScriptableObject>();
            var enFoto = new HashSet<ScriptableObject>(
                ReferenceEqualityComparer.Instance);
            int fallos = 0;
            while (true)
            {
                List<ScriptableObject> nuevos;
                lock (s_bloqueoCompartidos)
                {
                    nuevos = new List<ScriptableObject>();
                    foreach (ScriptableObject instancia in s_compartidos.Values)
                    {
                        if (enFoto.Add(instancia))
                            nuevos.Add(instancia);
                    }
                }
                if (nuevos.Count == 0)
                    break;
                foto.AddRange(nuevos);
                foreach (ScriptableObject instancia in nuevos)
                    fallos += LlamarCiclo(instancia, habilitar: false, log);
            }
            return (foto, fallos);
        }

        internal static (int Llamados, int Fallos) HabilitarCompartidosDomainReload(
            List<ScriptableObject> foto, Action<string> log)
        {
            int fallos = 0;
            foreach (ScriptableObject instancia in foto)
                fallos += LlamarCiclo(instancia, habilitar: true, log);
            return (foto.Count, fallos);
        }

        private static int LlamarCiclo(
            ScriptableObject instancia, bool habilitar, Action<string> log)
        {
            try
            {
                if (habilitar)
                    instancia.OnEnable();
                else
                    instancia.OnDisable();
                return 0;
            }
            catch (Exception ex)
            {
                log($"DomainReload SO: {(habilitar ? "OnEnable" : "OnDisable")} de "
                    + $"'{instancia.GetType().Name}' falló: {ex.GetType().Name}: {ex.Message}");
                return 1;
            }
        }

        /// <summary>
        /// Vacía el registro único (convergencia): al cambiar el proyecto
        /// (`dataPath`), las instancias del proyecto anterior no sirven.
        /// </summary>
        internal static void LimpiarCompartidos()
        {
            lock (s_bloqueoCompartidos)
            {
                s_compartidos.Clear();
                s_onEnablePendientes.Clear();
            }
        }

        /// <summary>
        /// Intenta destruir la instancia (núcleo de Destroy/DestroyImmediate,
        /// paquete P-A). Si es un activo compartido y es DestroyImmediate sin
        /// allowDestroyingAssets, Unity lo rechaza para no perder datos:
        /// devuelve false sin tocar nada (ni registro ni ciclo de vida). En
        /// cualquier otro caso, la retira del registro (si estaba) y le da
        /// OnDisable + OnDestroy; devuelve true.
        /// </summary>
        internal static bool IntentarDestruir(ScriptableObject instancia, bool allowDestroyingAssets, bool inmediato)
        {
            lock (s_bloqueoCompartidos)
            {
                (string Guid, long FileId)? claveEncontrada = null;
                foreach (var par in s_compartidos)
                {
                    if (ReferenceEquals(par.Value, instancia))
                    {
                        claveEncontrada = par.Key;
                        break;
                    }
                }

                if (claveEncontrada is { } clave)
                {
                    if (inmediato && !allowDestroyingAssets)
                        return false;
                    s_compartidos.Remove(clave);
                }
            }

            // Ciclo de vida fuera del cerrojo: OnDisable/OnDestroy son código
            // de usuario y no deben correr con el cerrojo de compartidos tomado.
            try
            {
                instancia.OnDisable();
            }
            catch (Exception ex)
            {
                Debug.LogError($"Error en OnDisable de '{instancia.GetType().Name}': {ex.Message}");
            }
            try
            {
                instancia.OnDestroy();
            }
            catch (Exception ex)
            {
                Debug.LogError($"Error en OnDestroy de '{instancia.GetType().Name}': {ex.Message}");
            }
            return true;
        }

        public ScriptableObject()
        {
            name = GetType().Name;
        }

        /// <summary>Crea una instancia del tipo y le da su OnEnable, como Unity.</summary>
        public static T CreateInstance<T>() where T : ScriptableObject
        {
            var instancia = (T)Activator.CreateInstance(typeof(T), nonPublic: true)!;
            instancia.OnEnable();
            return instancia;
        }

        /// <summary>Igual que el genérico, con el tipo en tiempo de ejecución.</summary>
        public static ScriptableObject CreateInstance(Type type)
        {
            if (!typeof(ScriptableObject).IsAssignableFrom(type))
                throw new ArgumentException($"El tipo {type.Name} no hereda de ScriptableObject", nameof(type));
            var instancia = (ScriptableObject)Activator.CreateInstance(type, nonPublic: true)!;
            instancia.OnEnable();
            return instancia;
        }

        public virtual void OnEnable() { }
        public virtual void OnDisable() { }
        public virtual void OnDestroy() { }
    }
}
