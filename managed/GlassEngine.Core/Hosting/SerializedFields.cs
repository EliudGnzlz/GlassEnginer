// Aplicador de campos serializados (C0b): vuelca el objeto "fields" del sobre
// ApplyScriptData sobre el MonoBehaviour envuelto, por reflexión, antes de su
// Awake diferido. Elegibilidad y conversión v1 al estilo de Unity.

using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Serialization;
using System.Text.Json;
using UnityEngine;
using UnityEngine.Events;
using UnityEngine.Serialization;

namespace GlassEngine.Core.Hosting;

internal static class SerializedFields
{
    private const BindingFlags Instancia =
        BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

    // Tipos de Unity que son referencias a objetos de escena o asset: no convertibles en v1.
    private static readonly HashSet<string> s_referenciasUnity = new(StringComparer.Ordinal)
    {
        "UnityEngine.Object",
        "UnityEngine.GameObject",
        "UnityEngine.Component",
        "UnityEngine.Transform",
        "UnityEngine.MonoBehaviour",
        "UnityEngine.ScriptableObject",
    };

    private static readonly ConditionalWeakTable<object, CamposDesconocidos> s_desconocidos = new();
    private static readonly object s_regBloqueo = new();
    private static Dictionary<string, AssetInfo>? s_registro;
    private static string? s_registroFuente;

    private sealed class CamposDesconocidos
    {
        public readonly Dictionary<string, JsonElement> Valores = new(StringComparer.Ordinal);
    }

    private sealed class AssetInfo
    {
        public string Path = string.Empty;
        public string? Tipo;
        public bool Carpeta;
    }

    /// <summary>
    /// Aplica cada propiedad de <paramref name="fields"/> al campo homónimo (o
    /// con alias [FormerlySerializedAs]) de <paramref name="target"/>. Los fallos
    /// se avisan por <paramref name="warnOnce"/> (clave, mensaje) y no detienen el resto.
    /// </summary>
    public static void Apply(object target, JsonElement fields, Action<string, string> warnOnce)
        => Apply(target, fields, warnOnce, resolverReferencias: null);

    /// <summary>
    /// Variante con resolución opcional de referencias a activos ({"$ref": …}):
    /// <paramref name="resolverReferencias"/> recibe (valor JSON, tipo del campo) y
    /// devuelve la instancia o null. Sin resolver se comporta exactamente como la v1.
    /// </summary>
    public static void Apply(object target, JsonElement fields, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias)
        => ApplyNucleo(target, fields, warnOnce, resolverReferencias,
            soloReferenciasNulas: false);

    /// <summary>
    /// Reaplicación del sobre ya aplicado una vez (reconciliación):
    /// en Unity los datos serializados se deserializan UNA vez, antes
    /// de que ningún código de usuario observe la instancia, y nunca
    /// se vuelven a volcar sobre una instancia viva. Aquí la segunda
    /// pasada existe solo para resolver referencias que en la primera
    /// aún no existían (componentes de un prefab materializado en la
    /// reconciliación): rellena únicamente miembros de referencia que
    /// siguen a null (y fusiona los oyentes persistentes de un
    /// UnityEvent, como ya hacía la primera pasada). Jamás pisa un
    /// valor ya presente: un objeto inactivo de un pool puede haber
    /// corrido su Initialise manual antes de su Awake diferido y
    /// haber fijado su identidad/clave de runtime; reaplicar el sobre
    /// entero la devolvía a la autorada y la siguiente Initialise
    /// intentaba cambiarla otra vez («Cannot change an objects
    /// serialization key once it has been set») reentrando en la
    /// jerarquía hasta agotar la pila (DemoFacility .142).
    /// </summary>
    public static void ApplySoloReferenciasNulas(object target, JsonElement fields,
        Action<string, string> warnOnce)
        => ApplyNucleo(target, fields, warnOnce, resolverReferencias: null,
            soloReferenciasNulas: true);

    private static void ApplyNucleo(object target, JsonElement fields, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias, bool soloReferenciasNulas)
    {
        ArgumentNullException.ThrowIfNull(target);
        ArgumentNullException.ThrowIfNull(warnOnce);
        if (fields.ValueKind != JsonValueKind.Object)
            return;
        // Identidad [SerializeReference]: los rid son por objeto
        // serializado (este Apply). La pila permite Apply anidados
        // (un resolver que carga otro asset) sin mezclar rid de
        // objetos distintos que reutilicen el mismo número.
        var pila = s_pilaReferenciados ??= new Stack<Dictionary<long, object>>();
        pila.Push(new Dictionary<long, object>());
        try
        {
            AplicarMiembros(target, fields, warnOnce, resolverReferencias,
                soloReferenciasNulas);
        }
        finally
        {
            pila.Pop();
        }
    }

    /// <summary>
    /// True si el miembro puede rellenarse por dentro en la
    /// reaplicación solo-referencias-nulas: clase serializable
    /// anidada (no Object de Unity, no colección, no string) con
    /// objeto JSON. Se recursa sobre la instancia viva sin
    /// sustituirla, rellenando solo sus referencias a null.
    /// </summary>
    private static bool EsAnidadaRellenable(Type tipo, JsonElement valor)
        => valor.ValueKind == JsonValueKind.Object
           && !valor.TryGetProperty("$ref", out _)
           && !valor.TryGetProperty("rid", out _)
           && !tipo.IsValueType
           && tipo != typeof(string)
           && !typeof(UnityEngine.Object).IsAssignableFrom(tipo)
           && !typeof(System.Collections.IEnumerable).IsAssignableFrom(tipo)
           && !typeof(Delegate).IsAssignableFrom(tipo);


    /// <summary>
    /// Reaplicación solo-referencias-nulas sobre una colección ya
    /// existente (array o List&lt;&gt;): la colección viva es estado
    /// (identidad y elementos ya presentes no se pisan jamás), pero
    /// sus elementos a null sí se rellenan desde el sobre —una
    /// referencia dentro de un array/lista que en la primera pasada
    /// aún no existía quedaba null para siempre porque
    /// <see cref="EsAnidadaRellenable"/> excluye IEnumerable—.
    /// Elemento anidado presente: se rellena por dentro, como la
    /// clase anidada suelta (incluido el `data` de un sobre
    /// [SerializeReference] ya instanciado). Colección dentro de
    /// colección: recursión con las mismas reglas. Solo hasta la
    /// longitud viva: no se resucitan elementos que el código
    /// quitó ni se alarga la colección.
    /// </summary>
    private static void RellenarColeccionExistente(object actual, Type tipo,
        JsonElement valor, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias)
    {
        if (valor.ValueKind != JsonValueKind.Array || actual is not IList lista)
            return;
        Type? elemento = tipo.IsArray
            ? tipo.GetElementType()
            : EsLista(tipo, out Type elementoLista) ? elementoLista : null;
        if (elemento is null)
            return;
        int n = Math.Min(lista.Count, valor.GetArrayLength());
        for (int i = 0; i < n; i++)
        {
            JsonElement item = valor[i];
            object? elem = lista[i];
            if (elem is null)
            {
                if (item.ValueKind == JsonValueKind.Null)
                    continue;
                try
                {
                    Type destino = Nullable.GetUnderlyingType(elemento) ?? elemento;
                    object? convertido = Convertir(item, destino, warnOnce,
                        resolverReferencias);
                    if (convertido is not null)
                        lista[i] = convertido;
                }
                catch (Exception ex)
                {
                    warnOnce($"fields|coleccion|{elemento.FullName}|{i}",
                        $"campos serializados: elemento {i} de {tipo.Name} ({elemento.Name}) no admite el valor JSON {item.ValueKind}: {ex.Message}; se deja en null");
                }
                continue;
            }
            if (elem is UnityEventBase eventoExistente
                && item.ValueKind == JsonValueKind.Object)
            {
                // Como el campo UnityEvent suelto: fusionar los
                // persistentes sin sustituir la instancia viva.
                try
                {
                    if (Convertir(item, elemento, warnOnce, resolverReferencias)
                            is UnityEventBase nuevo
                        && !ReferenceEquals(nuevo, eventoExistente))
                    {
                        eventoExistente.Persistentes.Clear();
                        eventoExistente.Persistentes.AddRange(nuevo.Persistentes);
                    }
                }
                catch (Exception ex)
                {
                    warnOnce($"fields|coleccion|{elemento.FullName}|{i}",
                        $"campos serializados: elemento {i} de {tipo.Name} ({elemento.Name}) no admite el valor JSON {item.ValueKind}: {ex.Message}; se ignora");
                }
            }
            else if (EsSobreReferenciado(item, out _, out _, out _, out _,
                         out JsonElement datos)
                     && datos.ValueKind == JsonValueKind.Object)
            {
                AplicarMiembros(elem, datos, warnOnce, resolverReferencias,
                    soloReferenciasNulas: true);
            }
            else if (EsAnidadaRellenable(elemento, item))
            {
                AplicarMiembros(elem, item, warnOnce, resolverReferencias,
                    soloReferenciasNulas: true);
            }
            else if (elemento.IsArray || EsLista(elemento, out _))
            {
                RellenarColeccionExistente(elem, elemento, item, warnOnce,
                    resolverReferencias);
            }
        }
    }

    [ThreadStatic]
    private static Stack<Dictionary<long, object>>? s_pilaReferenciados;

    private static Dictionary<long, object>? CacheReferenciadosActual =>
        s_pilaReferenciados is { Count: > 0 } pila ? pila.Peek() : null;

    /// <summary>
    /// Sobre `[SerializeReference]` tal como lo emite el ripper
    /// (YAML expandido y binario, misma forma):
    /// `{rid, type: {class, ns, asm}, data: {...}}`. Exige las tres
    /// claves y `type` objeto con `class` texto para no desenvolver
    /// un diccionario del usuario que casualmente tenga esos nombres
    /// con otra forma.
    /// </summary>
    private static bool EsSobreReferenciado(JsonElement valor,
        out long rid, out string clase, out string ns, out string asm,
        out JsonElement datos)
    {
        rid = 0;
        clase = string.Empty;
        ns = string.Empty;
        asm = string.Empty;
        datos = default;
        if (valor.ValueKind != JsonValueKind.Object
            || !valor.TryGetProperty("rid", out JsonElement ridJson)
            || !ridJson.TryGetInt64(out rid)
            || !valor.TryGetProperty("type", out JsonElement tipoJson)
            || !valor.TryGetProperty("data", out datos))
            return false;
        if (tipoJson.ValueKind == JsonValueKind.Null)
            return true; // referencia nula: rid<0 o sin entrada
        if (tipoJson.ValueKind != JsonValueKind.Object
            || !tipoJson.TryGetProperty("class", out JsonElement claseJson)
            || claseJson.ValueKind != JsonValueKind.String)
            return false;
        clase = claseJson.GetString() ?? string.Empty;
        if (tipoJson.TryGetProperty("ns", out JsonElement nsJson)
            && nsJson.ValueKind == JsonValueKind.String)
            ns = nsJson.GetString() ?? string.Empty;
        if (tipoJson.TryGetProperty("asm", out JsonElement asmJson)
            && asmJson.ValueKind == JsonValueKind.String)
            asm = asmJson.GetString() ?? string.Empty;
        return true;
    }

    /// <summary>
    /// Tipo concreto de un sobre SerializeReference: primero el
    /// ensamblado que nombra el sobre (`asm`, p. ej. Assembly-CSharp
    /// o el asmdef del paquete), después cualquier ensamblado
    /// cargado con ese nombre completo. Cubre anidados
    /// (`Externa/Interna` y `Externa+Interna` de Unity). Null si no
    /// existe o es ambiguo entre ensamblados sin asm que lo fije.
    /// </summary>
    private static Type? ResolverTipoReferenciado(string clase, string ns, string asm)
    {
        if (string.IsNullOrEmpty(clase))
            return null;
        string nombre = string.IsNullOrEmpty(ns) ? clase : ns + "." + clase;
        string[] candidatos = nombre.Contains('/')
            ? new[] { nombre.Replace('/', '+'), nombre }
            : new[] { nombre };
        var ensamblados = AppDomain.CurrentDomain.GetAssemblies();
        // 1) El ensamblado del sobre manda.
        if (!string.IsNullOrEmpty(asm))
        {
            foreach (var ensamblado in ensamblados)
            {
                if (!string.Equals(ensamblado.GetName().Name, asm,
                        StringComparison.OrdinalIgnoreCase))
                    continue;
                foreach (string candidato in candidatos)
                {
                    Type? t = ensamblado.GetType(candidato, throwOnError: false);
                    if (t is not null)
                        return t;
                }
            }
        }
        // 2) Nombre completo único entre los cargados.
        Type? unico = null;
        foreach (var ensamblado in ensamblados)
        {
            foreach (string candidato in candidatos)
            {
                Type? t;
                try { t = ensamblado.GetType(candidato, throwOnError: false); }
                catch { t = null; }
                if (t is null)
                    continue;
                if (unico is not null && unico != t)
                    return null; // ambiguo sin asm que lo fije
                unico = t;
            }
        }
        return unico;
    }

    /// <summary>
    /// Un sobre solo se desenvuelve si el destino puede ser un
    /// [SerializeReference]: nunca diccionarios, object, JsonElement
    /// ni tipos valor (un diccionario del usuario con claves
    /// rid/type/data conserva su conversión normal). Con tipo
    /// concreto resuelto exige asignabilidad; sin resolver solo
    /// aplica a destinos abstractos/interfaz (aviso y null).
    /// </summary>
    private static bool SobreAplicable(Type tipo, string clase, string ns, string asm,
        JsonElement datos, long rid)
    {
        if (tipo.IsValueType || tipo == typeof(object) || tipo == typeof(string)
            || tipo == typeof(JsonElement)
            || (tipo.IsGenericType
                && tipo.GetGenericTypeDefinition() == typeof(Dictionary<,>))
            || typeof(System.Collections.IDictionary).IsAssignableFrom(tipo))
            return false;
        if (rid < 0 || datos.ValueKind == JsonValueKind.Null
            || string.IsNullOrEmpty(clase))
            return true;
        Type? concreto = ResolverTipoReferenciado(clase, ns, asm);
        if (concreto is null)
            return tipo.IsAbstract || tipo.IsInterface;
        return tipo.IsAssignableFrom(concreto);
    }

    /// <summary>Campos desconocidos preservados lateralmente para el objeto.</summary>
    internal static IReadOnlyDictionary<string, JsonElement>? Desconocidos(object target)
        => s_desconocidos.TryGetValue(target, out CamposDesconocidos? tabla) ? tabla.Valores : null;

    private static void GuardarDesconocido(object destino, string nombre, JsonElement valor)
    {
        CamposDesconocidos tabla = s_desconocidos.GetValue(destino, _ => new CamposDesconocidos());
        lock (tabla.Valores)
            tabla.Valores[nombre] = valor.Clone();
    }

    private static bool EsEditorOnly(string nombre)
    {
        string n = nombre;
        if (n.StartsWith("m_", StringComparison.Ordinal) && n.Length > 2)
            n = n[2..];
        return n.Equals("expanded", StringComparison.OrdinalIgnoreCase)
            || n.Equals("uiPosition", StringComparison.OrdinalIgnoreCase)
            || n.Equals("defaultName", StringComparison.OrdinalIgnoreCase)
            || n.Equals("collapsed", StringComparison.OrdinalIgnoreCase)
            || n.StartsWith("expand", StringComparison.OrdinalIgnoreCase)
            || n.Contains("UiPosition", StringComparison.OrdinalIgnoreCase)
            || n.Equals("editOffsets", StringComparison.OrdinalIgnoreCase);
    }

    private static void AplicarMiembros(object destino, JsonElement miembros, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias = null,
        bool soloReferenciasNulas = false)
    {
        Type tipo = destino.GetType();
        string nombreTipo = tipo.FullName ?? tipo.Name;

        foreach (JsonProperty propiedad in miembros.EnumerateObject())
        {
            string nombre = propiedad.Name;
            // Internos de Unity que el ripper transporta en campos:
            // no son datos del script (prefab/GameObject/enabled ya
            // viven en la entidad convertida). Ignorar en silencio.
            // Solo en Component/ScriptableObject son internos de Unity;
            // en una clase [Serializable] anidada, m_GameObject (etc.)
            // es un campo real del usuario y debe aplicarse.
            if ((destino is Component || destino is ScriptableObject)
                && nombre is "m_PrefabInternal" or "m_PrefabParentObject"
                    or "m_GameObject" or "m_Enabled" or "m_Script" or "m_Name"
                    or "m_ObjectHideFlags" or "m_PrefabInstance" or "m_PrefabAsset"
                    or "m_EditorHideFlags" or "m_EditorClassIdentifier"
                    or "m_CorrespondingSourceObject")
                continue;
            if (nombre is "m_PrefabInternal" or "m_PrefabParentObject"
                    or "m_ObjectHideFlags" or "m_PrefabInstance" or "m_PrefabAsset"
                    or "m_EditorHideFlags" or "m_EditorClassIdentifier"
                    or "m_CorrespondingSourceObject")
                continue;
            FieldInfo? campo = BuscarCampo(tipo, nombre) ?? BuscarCampoConvencion(tipo, nombre);
            if (campo is null)
            {
                // Fachada uGUI/TMP: Unity serializa m_Foo y la
                // fachada expone la propiedad foo (o el campo
                // público foo en structs como ColorBlock). Sin
                // este puente, 330 campos reales de NeoFPS se
                // ignoraban y el control nacía con defaults.
                if (AplicarPorPropiedad(destino, tipo, nombre, propiedad.Value,
                        warnOnce, resolverReferencias, soloReferenciasNulas))
                    continue;

                // Campos desconocidos: tabla lateral para no perder el dato
                // en reaplicaciones; solo los editor-only callan el aviso.
                GuardarDesconocido(destino, nombre, propiedad.Value);
                if (!EsEditorOnly(nombre))
                    warnOnce($"fields|{nombreTipo}|{nombre}|sin-campo",
                        $"campos serializados: {nombreTipo} no tiene un campo serializable '{nombre}'; se ignora");
                continue;
            }

            string? razon = RazonNoConvertible(campo.FieldType, propiedad.Value, resolverReferencias is not null);
            if (razon is not null)
            {
                warnOnce($"fields|{nombreTipo}|{nombre}|no-convertible",
                    $"campos serializados: {nombreTipo}.{campo.Name} ({campo.FieldType.Name}) no convertible: {razon}; se ignora");
                continue;
            }

            // Reaplicación solo-referencias-nulas: un miembro ya
            // presente es estado vivo (posiblemente fijado por código
            // de usuario antes del Awake diferido, p. ej. la clave de
            // identidad de un objeto de pool) y no se pisa jamás. La
            // clase anidada se rellena por dentro; el UnityEvent se
            // fusiona abajo; el resto se salta sin convertir (convertir
            // un $ref materializaría prefabs para nada).
            object? actual = soloReferenciasNulas ? campo.GetValue(destino) : null;
            if (soloReferenciasNulas && actual is not null
                && actual is not UnityEventBase)
            {
                if (EsAnidadaRellenable(campo.FieldType, propiedad.Value))
                    AplicarMiembros(actual, propiedad.Value, warnOnce,
                        resolverReferencias, soloReferenciasNulas: true);
                else
                    RellenarColeccionExistente(actual, campo.FieldType,
                        propiedad.Value, warnOnce, resolverReferencias);
                continue;
            }

            try
            {
                object? convertido = Convertir(propiedad.Value, campo.FieldType, warnOnce, resolverReferencias);
                if (soloReferenciasNulas && convertido is null)
                    continue;
                // UnityEvent: en Unity el campo serializado ES la
                // instancia viva; reaplicar el sobre (reconciliación
                // tras materializar en el acto) no puede sustituirla
                // o se pierden los oyentes que el código ya añadió
                // con AddListener (p. ej. el Spawn del popup
                // PreSpawn de NeoFPS, suscrito en Initialise antes
                // de la reconciliación del frame). Se fusionan los
                // persistentes sobre la instancia existente.
                if (convertido is UnityEventBase nuevo
                    && campo.GetValue(destino) is UnityEventBase existente
                    && !ReferenceEquals(nuevo, existente))
                {
                    existente.Persistentes.Clear();
                    existente.Persistentes.AddRange(nuevo.Persistentes);
                }
                else
                {
                    campo.SetValue(destino, convertido);
                }
            }
            catch (Exception ex)
            {
                warnOnce($"fields|{nombreTipo}|{nombre}|conversion",
                    $"campos serializados: {nombreTipo}.{campo.Name} ({campo.FieldType.Name}) no admite el valor JSON {propiedad.Value.ValueKind}: {ex.Message}; se ignora");
            }
        }
    }

    // m_Foo -> propiedad/campo público foo. Devuelve true si el
    // miembro existe (aunque la conversión avise y se ignore).
    private static bool AplicarPorPropiedad(object destino, Type tipo, string nombre,
        JsonElement valor, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias,
        bool soloReferenciasNulas = false)
    {
        if (!nombre.StartsWith("m_", StringComparison.Ordinal) || nombre.Length <= 2)
        {
            // Propiedad exacta (AnimationTriggers.normalTrigger,
            // RectOffset.left): tipos serializables de la fachada
            // exponen propiedades, no campos.
            return AplicarPropiedadExacta(destino, tipo, nombre, valor, warnOnce, resolverReferencias, soloReferenciasNulas);
        }
        string resto = nombre[2..];
        // m_UVRect -> uvRect (sigla inicial en minúsculas salvo la
        // capital que abre la siguiente palabra); resto: m_Foo -> foo.
        int sigla = 0;
        while (sigla < resto.Length && char.IsUpper(resto[sigla])) sigla++;
        string candidato = sigla >= 2 && sigla < resto.Length
            ? resto[..(sigla - 1)].ToLowerInvariant() + resto[(sigla - 1)..]
            : char.ToLowerInvariant(resto[0]) + resto[1..];
        PropertyInfo? propiedad = null;
        for (Type? nivel = tipo; nivel is not null && propiedad is null; nivel = nivel.BaseType)
        {
            propiedad = nivel.GetProperty(candidato,
                BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly);
        }
        FieldInfo? campoPublico = propiedad is null
            ? tipo.GetField(candidato, BindingFlags.Instance | BindingFlags.Public)
            : null;
        Type? tipoMiembro = propiedad?.PropertyType ?? campoPublico?.FieldType;
        if (tipoMiembro is null)
            return false;
        string nombreTipo = tipo.FullName ?? tipo.Name;
        string? razon = RazonNoConvertible(tipoMiembro, valor, resolverReferencias is not null);
        if (razon is not null)
        {
            warnOnce($"fields|{nombreTipo}|{nombre}|no-convertible",
                $"campos serializados: {nombreTipo}.{candidato} ({tipoMiembro.Name}) no convertible: {razon}; se ignora");
            return true;
        }
        try
        {
            object? existente = propiedad is not null
                ? propiedad.GetValue(destino)
                : campoPublico!.GetValue(destino);
            // Solo-referencias-nulas: miembro presente = estado vivo.
            if (soloReferenciasNulas && existente is not null
                && existente is not UnityEventBase)
            {
                if (EsAnidadaRellenable(tipoMiembro, valor))
                    AplicarMiembros(existente, valor, warnOnce,
                        resolverReferencias, soloReferenciasNulas: true);
                else
                    RellenarColeccionExistente(existente, tipoMiembro,
                        valor, warnOnce, resolverReferencias);
                return true;
            }
            object? convertido = Convertir(valor, tipoMiembro, warnOnce, resolverReferencias);
            if (soloReferenciasNulas && convertido is null)
                return true;
            if (convertido is UnityEventBase nuevo
                && existente is UnityEventBase eventoExistente
                && !ReferenceEquals(nuevo, eventoExistente))
            {
                eventoExistente.Persistentes.Clear();
                eventoExistente.Persistentes.AddRange(nuevo.Persistentes);
            }
            else if (propiedad is not null)
            {
                if (propiedad.SetMethod is null)
                    return false;
                propiedad.SetValue(destino, convertido);
            }
            else
            {
                campoPublico!.SetValue(destino, convertido);
            }
        }
        catch (Exception ex)
        {
            warnOnce($"fields|{nombreTipo}|{nombre}|conversion",
                $"campos serializados: {nombreTipo}.{candidato} ({tipoMiembro.Name}) no admite el valor JSON {valor.ValueKind}: {ex.Message}; se ignora");
        }
        return true;
    }


    private static bool AplicarPropiedadExacta(object destino, Type tipo, string nombre,
        JsonElement valor, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias,
        bool soloReferenciasNulas = false)
    {
        PropertyInfo? propiedad = null;
        for (Type? nivel = tipo; nivel is not null && propiedad is null; nivel = nivel.BaseType)
            propiedad = nivel.GetProperty(nombre,
                BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly);
        if (propiedad is null || propiedad.SetMethod is null)
            return false;
        string nombreTipo = tipo.FullName ?? tipo.Name;
        string? razon = RazonNoConvertible(propiedad.PropertyType, valor, resolverReferencias is not null);
        if (razon is not null)
        {
            warnOnce($"fields|{nombreTipo}|{nombre}|no-convertible",
                $"campos serializados: {nombreTipo}.{nombre} ({propiedad.PropertyType.Name}) no convertible: {razon}; se ignora");
            return true;
        }
        try
        {
            object? existente = soloReferenciasNulas
                ? propiedad.GetValue(destino)
                : null;
            if (soloReferenciasNulas && existente is not null)
            {
                if (EsAnidadaRellenable(propiedad.PropertyType, valor))
                    AplicarMiembros(existente, valor, warnOnce,
                        resolverReferencias, soloReferenciasNulas: true);
                else
                    RellenarColeccionExistente(existente, propiedad.PropertyType,
                        valor, warnOnce, resolverReferencias);
                return true;
            }
            object? convertido = Convertir(valor, propiedad.PropertyType, warnOnce, resolverReferencias);
            if (soloReferenciasNulas && convertido is null)
                return true;
            propiedad.SetValue(destino, convertido);
        }
        catch (Exception ex)
        {
            warnOnce($"fields|{nombreTipo}|{nombre}|conversion",
                $"campos serializados: {nombreTipo}.{nombre} ({propiedad.PropertyType.Name}) no admite el valor JSON {valor.ValueKind}: {ex.Message}; se ignora");
        }
        return true;
    }

    // Nombre exacto en toda la jerarquía primero; después, alias [FormerlySerializedAs].
    private static FieldInfo? BuscarCampo(Type tipo, string nombre)
    {
        foreach (FieldInfo campo in CamposSerializables(tipo))
        {
            if (campo.Name == nombre)
                return campo;
        }
        foreach (FieldInfo campo in CamposSerializables(tipo))
        {
            foreach (FormerlySerializedAsAttribute alias in campo.GetCustomAttributes<FormerlySerializedAsAttribute>(inherit: false))
            {
                if (alias.OldName == nombre)
                    return campo;
            }
        }
        return null;
    }

    // Convenciones de nombre de Unity cuando el exacto y el alias
    // fallan: el dato serializado `m_Foo` puede vivir en el campo
    // de respaldo de la auto-propiedad `foo`
    // (`<foo>k__BackingField`, lo que Unity serializa con
    // [field: SerializeField]) o en un campo `m_foo`/`_foo`/`foo`
    // sin [SerializeField] visible para la elegibilidad (p. ej.
    // declarado en una base de otro ensamblado). Si el dato está
    // en el activo, Unity lo serializó desde algún campo: se
    // busca ese campo antes de declarar el dato desconocido.
    private static FieldInfo? BuscarCampoConvencion(Type tipo, string nombre)
    {
        if (!nombre.StartsWith("m_", StringComparison.Ordinal) || nombre.Length <= 2)
            return null;
        string resto = nombre[2..];
        string camel = char.ToLowerInvariant(resto[0]) + resto[1..];
        string[] candidatos =
        {
            nombre,
            $"<{camel}>k__BackingField",
            $"m_{camel}",
            $"_{camel}",
            camel,
            resto,
        };
        foreach (string candidato in candidatos)
        {
            for (Type? nivel = tipo;
                 nivel is not null && nivel != typeof(MonoBehaviour)
                     && nivel != typeof(object) && nivel != typeof(ValueType);
                 nivel = nivel.BaseType)
            {
                FieldInfo? campo = nivel.GetField(candidato,
                    Instancia | BindingFlags.DeclaredOnly);
                if (campo is not null && !campo.IsInitOnly
                    && !campo.IsDefined(typeof(NonSerializedAttribute), inherit: false))
                    return campo;
            }
        }
        return null;
    }

    // Del tipo concreto hacia arriba, sin llegar a MonoBehaviour (ni a object/ValueType
    // en los tipos anidados). Públicos, o no públicos con [SerializeField]; sin
    // readonly ni [NonSerialized]. Los estáticos quedan fuera por BindingFlags.Instance.
    // `internal` para que ScriptDescriptors pinte exactamente los mismos
    // campos que este aplicador acepta (una sola lista de elegibilidad).
    internal static IEnumerable<FieldInfo> CamposSerializables(Type tipo)
    {
        for (Type? nivel = tipo;
             nivel is not null && nivel != typeof(MonoBehaviour) && nivel != typeof(object) && nivel != typeof(ValueType);
             nivel = nivel.BaseType)
        {
            foreach (FieldInfo campo in nivel.GetFields(Instancia | BindingFlags.DeclaredOnly))
            {
                if (campo.IsInitOnly || campo.IsDefined(typeof(NonSerializedAttribute), inherit: false))
                    continue;
                // [SerializeField] por identidad O por nombre: un
                // campo privado heredado de una base precompilada
                // (DLL de asmdef/paquete) trae el atributo de la
                // copia de UnityEngine de ESA asamblea; exigir la
                // identidad de la fachada lo declaraba desconocido
                // (m_Contents de un contador HUD, .142) y el campo
                // nacía null aunque Unity lo serializó.
                if (campo.IsPublic || TieneSerializeField(campo))
                    yield return campo;
            }
        }
    }

    private static bool TieneSerializeField(FieldInfo campo)
    {
        if (campo.IsDefined(typeof(SerializeField), inherit: false))
            return true;
        foreach (CustomAttributeData atributo in campo.CustomAttributes)
        {
            string nombre = atributo.AttributeType.Name;
            if (nombre is "SerializeField" or "SerializeFieldAttribute")
                return true;
        }
        return false;
    }

    // null si el tipo es convertible; si no, la razón.
    // `internal`: ScriptDescriptors enseña la misma razón en el Inspector.
    internal static string? RazonNoConvertible(Type tipo)
    {
        if (tipo.IsEnum || EsEscalar(tipo) || EsMatematicaUnity(tipo))
            return null;
        // Fachada F2: un campo AudioClip se convierte desde el nombre
        // del recurso (cadena JSON), que es como el motor referencia
        // los clips en los datos serializados.
        if (tipo == typeof(AudioClip))
            return null;
        // Fachada F3: LayerMask se convierte desde sus bits (número
        // JSON u objeto con m_Bits, la forma de Unity).
        if (tipo == typeof(LayerMask))
            return null;
        // Fachada F6: AnimationCurve es un dato plano (no un
        // Object): se convierte desde su forma serializada
        // (m_Curve/keys), como los tipos de matemática.
        if (tipo == typeof(AnimationCurve))
            return null;
        // UnityEvent: dato serializable (m_PersistentCalls), no una
        // referencia. Dejarlo sin convertir ponía el campo a null y
        // el primer AddListener del script tumbaba el proceso; en
        // Unity el campo siempre es una instancia.
        if (typeof(UnityEventBase).IsAssignableFrom(tipo) && !tipo.IsAbstract)
            return null;
        // Fachada F7: Sprite y Texture2D son activos con nombre:
        // un campo se convierte desde el nombre del activo (cadena)
        // o desde su forma de objeto (textura/rect/pivote), como
        // AudioClip. La resolución al activo real del proyecto es
        // el mismo hueco declarado de ScriptableObject.
        if (tipo == typeof(Sprite) || tipo == typeof(Texture2D) || tipo == typeof(Texture))
            return null;
        // Tipos serializables de UnityEngine/TMPro (structs uGUI/TMP):
        // ColorBlock/Navigation/SpriteState/AnimationTriggers/RectOffset/FontData.
        if (EsTipoSerializableUnity(tipo))
            return null;
        // Activos por guid: Material/Mesh/AudioMixerGroup/Font.
        if (EsActivoUnityPorGuid(tipo))
            return null;
        if (tipo.IsArray)
        {
            if (tipo.GetArrayRank() != 1)
                return "arreglo multidimensional";
            return RazonElemento(tipo.GetElementType()!);
        }
        if (EsLista(tipo, out Type? elemento))
            return RazonElemento(elemento);
        if (tipo.IsPointer || tipo.IsByRef)
            return "puntero o referencia";
        // Paquete 2: un campo ScriptableObject (o arreglo/lista de ellos)
        // se resuelve al activo compartido por fileID/guid; el resto de
        // referencias a objetos de Unity sigue rechazado.
        if (typeof(ScriptableObject).IsAssignableFrom(tipo))
            return null;
        // Referencia a objeto de la escena (Transform, GameObject,
        // componente o script): el ripper anota la entidad convertida
        // en el $ref ("entity") y Convertir la materializa.
        if (tipo == typeof(GameObject) || typeof(Component).IsAssignableFrom(tipo)
            || tipo == typeof(UnityEngine.Object))
            return null;
        if (EsReferenciaUnity(tipo))
            return "referencia a objeto de Unity (no soportada en v1)";
        if (EsDeSystemOUnity(tipo))
            return "tipo de System/UnityEngine no soportado en v1";
        if ((tipo.IsInterface || tipo.IsAbstract) && SubclaseConcretaUnica(tipo) is null)
            return "interfaz o tipo abstracto";
        if (tipo.ContainsGenericParameters)
            return "tipo genérico abierto";
        // Clases sin constructor sin parámetros: se instancian con
        // FormatterServices.GetUninitializedObject en Convertir.
        return null;
    }

    private static string? RazonElemento(Type elemento)
    {
        string? razon = RazonNoConvertible(elemento);
        return razon is null ? null : $"elemento {elemento.Name}: {razon}";
    }

    // Variante con resolver (PS-1B): sin resolver devuelve exactamente lo de la v1; con
    // resolver, los tipos UnityEngine.Object sin conversión propia son convertibles si el
    // valor es null o {"$ref": …}, y en arrays/List<> lo son por elemento.
    private static string? RazonNoConvertible(Type tipo, JsonElement valor, bool conResolver)
    {
        // Campo interfaz (p. ej. IAimController) con referencia de
        // escena: se resuelve por la entidad anotada igual que un
        // componente; sin $ref sigue la regla general.
        if (tipo.IsInterface && TieneRef(valor))
            return null;
        // [SerializeReference]: el sobre trae el tipo concreto, así
        // que un campo abstracto/interfaz (o lista/array de ellos)
        // es convertible aunque haya varias subclases. Sin esto el
        // grafo polimórfico nacía sin parámetros ni módulos.
        if (EsSobreReferenciado(valor, out long ridE, out string claseE,
                out string nsE, out string asmE, out JsonElement datosE)
            && SobreAplicable(tipo, claseE, nsE, asmE, datosE, ridE))
            return null;
        if ((tipo.IsArray || EsLista(tipo, out _))
            && valor.ValueKind == JsonValueKind.Array)
        {
            Type elemento = tipo.IsArray
                ? tipo.GetElementType()!
                : tipo.GetGenericArguments()[0];
            foreach (JsonElement item in valor.EnumerateArray())
            {
                if (item.ValueKind == JsonValueKind.Null
                    || (EsSobreReferenciado(item, out long ridI, out string claseI,
                            out string nsI, out string asmI, out JsonElement datosI)
                        && SobreAplicable(elemento, claseI, nsI, asmI, datosI, ridI)))
                    continue;
                string? razonItem = RazonNoConvertible(elemento, item, conResolver);
                if (razonItem is not null)
                    return $"elemento {elemento.Name}: {razonItem}";
            }
            return null;
        }
        if (!conResolver)
            return RazonNoConvertible(tipo);
        if (EsReferenciaPorGuid(tipo))
        {
            bool permitido = valor.ValueKind == JsonValueKind.Null
                || TieneRef(valor)
                || (EsActivoUnityPorGuid(tipo) && valor.ValueKind == JsonValueKind.String);
            return permitido ? null : "referencia sin forma $ref";
        }
        return RazonTipoConResolver(tipo);
    }

    // Como RazonNoConvertible(Type), pero admite referencias por GUID (también en elementos).
    private static string? RazonTipoConResolver(Type tipo)
    {
        if (EsReferenciaPorGuid(tipo))
            return null;
        if (tipo.IsArray)
        {
            if (tipo.GetArrayRank() != 1)
                return "arreglo multidimensional";
            return RazonElementoConResolver(tipo.GetElementType()!);
        }
        if (EsLista(tipo, out Type? elemento))
            return RazonElementoConResolver(elemento);
        return RazonNoConvertible(tipo);
    }

    private static string? RazonElementoConResolver(Type elemento)
    {
        string? razon = RazonTipoConResolver(elemento);
        return razon is null ? null : $"elemento {elemento.Name}: {razon}";
    }

    // Deriva de UnityEngine.Object (subiendo la jerarquía) y no tiene conversión propia
    // previa en Convertir (activos por nombre: AudioClip, Sprite, Texture/Texture2D).
    private static bool EsReferenciaPorGuid(Type tipo)
    {
        if (tipo == typeof(AudioClip) || tipo == typeof(LayerMask) || tipo == typeof(AnimationCurve)
            || tipo == typeof(Sprite) || tipo == typeof(Texture2D) || tipo == typeof(Texture))
            return false;
        for (Type? t = tipo; t is not null; t = t.BaseType)
        {
            if (t == typeof(UnityEngine.Object))
                return true;
        }
        return false;
    }

    private static bool TieneRef(JsonElement valor) =>
        valor.ValueKind == JsonValueKind.Object && valor.TryGetProperty("$ref", out _);

    private static bool EsTipoSerializableUnity(Type tipo)
    {
        string? ns = tipo.Namespace;
        if (ns is null)
            return false;
        bool esUnity = ns == "UnityEngine" || ns.StartsWith("UnityEngine.", StringComparison.Ordinal)
            || ns == "TMPro" || ns.StartsWith("TMPro.", StringComparison.Ordinal);
        if (!esUnity)
            return false;
        return tipo.Name is "ColorBlock" or "Navigation" or "SpriteState"
            or "AnimationTriggers" or "RectOffset" or "FontData";
    }

    private static bool EsActivoUnityPorGuid(Type tipo)
    {
        string? ns = tipo.Namespace;
        if (ns is null || !(ns == "UnityEngine" || ns.StartsWith("UnityEngine.", StringComparison.Ordinal)))
            return false;
        return tipo.Name is "Material" or "Mesh" or "AudioMixerGroup" or "Font";
    }

    private static bool EsEntero(Type tipo) =>
        Type.GetTypeCode(tipo) is TypeCode.SByte or TypeCode.Byte or TypeCode.Int16 or TypeCode.UInt16
            or TypeCode.Int32 or TypeCode.UInt32 or TypeCode.Int64 or TypeCode.UInt64;

    private static object CrearInstancia(Type tipo)
    {
        if (tipo.IsValueType)
            return Activator.CreateInstance(tipo)!;
        if (tipo.GetConstructor(Instancia, null, Type.EmptyTypes, null) is not null)
            return Activator.CreateInstance(tipo, nonPublic: true)!;
#pragma warning disable SYSLIB0050
        return FormatterServices.GetUninitializedObject(tipo);
#pragma warning restore SYSLIB0050
    }

    // Raíces de prefab materializadas como asset, por guid: una sola
    // instancia inactiva por prefab, compartida por todas las
    // referencias serializadas que apunten a él (como el asset único
    // de Unity). Instantiate sobre ella clona el subárbol.
    private static readonly Dictionary<string, GameObject?> s_prefabsAsset = new();

    // activeSelf original del root del asset antes de esconderlo: en
    // Unity el asset no está en escena (activeInHierarchy=false) pero
    // conserva su m_IsActive, y el clon de Instantiate nace con él.
    // Aquí la raíz se materializa en escena y se desactiva para que no
    // viva; sin este registro el clon heredaba inactivo y nunca
    // despertaba (popup pre-spawn de NeoFPS, 2026-12-17).
    internal static readonly Dictionary<ulong, bool> s_activoAsset = new();

    // GUID del asset por raíz materializada: Instantiate sobre una
    // raíz-asset instancia FRESCO desde el asset en la escena viva
    // (semántica Unity: el prefab no vive en ninguna escena), no
    // clona la entidad escondida, que muere al recargar/cambiar de
    // escena o al Stop y dejaba el clon en null (NeoFpsSoloPlayer
    // en prueba limpia .124, 2026-12-22).
    internal static readonly Dictionary<ulong, string> s_guidPorRaizAsset = new();

    /// <summary>
    /// Purga de cachés por entidad (teardown/purga por generación):
    /// fuera las entradas de entidades condenadas y, si hay conjunto
    /// de supervivientes, también las de cualquier entidad que no
    /// sobreviva. Las raíces de prefab condenadas/destruidas salen
    /// de s_prefabsAsset para rematerializar frescas en la escena
    /// nueva. Reconstrucción en bloque, sin Remove por objeto.
    /// </summary>
    internal static void PurgarCacheEntidades(
        HashSet<ulong> entidadesCondenadas, HashSet<ulong>? supervivientes)
    {
        bool Condenada(ulong id)
            => entidadesCondenadas.Contains(id)
               || (supervivientes is not null && !supervivientes.Contains(id));

        var activoQuedan = new List<KeyValuePair<ulong, bool>>();
        foreach (KeyValuePair<ulong, bool> par in s_activoAsset)
        {
            if (!Condenada(par.Key))
                activoQuedan.Add(par);
        }
        s_activoAsset.Clear();
        foreach (KeyValuePair<ulong, bool> par in activoQuedan)
            s_activoAsset[par.Key] = par.Value;

        var guidQuedan = new List<KeyValuePair<ulong, string>>();
        foreach (KeyValuePair<ulong, string> par in s_guidPorRaizAsset)
        {
            if (!Condenada(par.Key))
                guidQuedan.Add(par);
        }
        s_guidPorRaizAsset.Clear();
        foreach (KeyValuePair<ulong, string> par in guidQuedan)
            s_guidPorRaizAsset[par.Key] = par.Value;

        lock (s_prefabsAsset)
        {
            var prefabsQuedan = new List<KeyValuePair<string, GameObject?>>();
            foreach (KeyValuePair<string, GameObject?> par in s_prefabsAsset)
            {
                GameObject? raiz = par.Value;
                bool condenada = raiz is null
                    || raiz.Destruido
                    || (raiz.EntityId != 0 && Condenada(raiz.EntityId));
                if (!condenada)
                    prefabsQuedan.Add(par);
            }
            s_prefabsAsset.Clear();
            foreach (KeyValuePair<string, GameObject?> par in prefabsQuedan)
                s_prefabsAsset[par.Key] = par.Value;
        }
    }

    private static GameObject? RaizPrefabAsset(string guid)
    {
        lock (s_prefabsAsset)
        {
            if (s_prefabsAsset.TryGetValue(guid, out GameObject? cacheada))
            {
                // La raíz escondida vive en la escena: si una recarga
                // la destruyó, la caché apunta a una entidad muerta
                // (o a un id reutilizado). Rematerializar.
                if (cacheada is not null
                    && RuntimeBridge.GetEntityName(cacheada.EntityId) == cacheada.name)
                    return cacheada;
                s_prefabsAsset.Remove(guid);
            }
            GameObject? raiz = null;
            ulong id = RuntimeBridge.InstantiatePrefab(guid, GlassEngine.Core.Interop.Vector3.Zero);
            if (id != 0)
            {
                raiz = GameObject.MaterializarDeEscena(id);
                s_activoAsset[id] = raiz.activeSelf;
                s_guidPorRaizAsset[id] = guid;
                raiz.SetActive(false);
            }
            // Solo se cachea el acierto: un fallo (prefab aún no
            // importado, registro de otro proyecto, raíz sin anclar)
            // no debe dejar la referencia en null toda la sesión;
            // la próxima materialización reintenta, como Unity
            // resuelve la referencia al asset vigente.
            if (raiz is not null)
                s_prefabsAsset[guid] = raiz;
            return raiz;
        }
    }

    // ==== Resolución de activos por guid (.glass/guids.json) ====
    internal static object? ResolverReferenciaActivo(JsonElement referencia, Type tipo,
        Action<string, string> warnOnce)
    {
        if (referencia.ValueKind != JsonValueKind.Object)
            return null;
        string? guid = referencia.TryGetProperty("guid", out JsonElement g) && g.ValueKind == JsonValueKind.String
            ? g.GetString()
            : null;
        if (string.IsNullOrEmpty(guid))
        {
            warnOnce($"asset|{tipo.FullName}|sin-guid",
                $"referencia a activo sin guid para {tipo.Name}; se deja en null");
            return null;
        }
        if (typeof(ScriptableObject).IsAssignableFrom(tipo))
            return ScriptableObject.ResolverReferencia(referencia, warnOnce);
        return ResolverActivoPorGuid(guid, tipo, warnOnce);
    }

    private static object? ResolverActivoPorGuid(string guid, Type tipo, Action<string, string> warnOnce)
    {
        // Activos integrados de Unity (material/fuente por defecto):
        // guid 0000000000000000e000.../f000... no viven en el proyecto.
        if (guid.StartsWith("0000000000000000", StringComparison.Ordinal))
        {
            if (tipo == typeof(Material))
                return CrearActivoGenerico(tipo, "Default-Material");
            if (tipo.Name == "Font" || tipo == typeof(UnityEngine.Object))
                return PlaceholderObject(tipo, "Default");
            return null;
        }
        AssetInfo? info = Registro().TryGetValue(guid, out AssetInfo? i) ? i : null;
        string? ruta = info?.Path;
        if (string.IsNullOrEmpty(ruta))
        {
            warnOnce($"asset|{guid}|sin-registro",
                $"asset guid {guid} no está en .glass/guids.json: se deja en null");
            return null;
        }

        bool carpeta = info!.Carpeta
            || ruta.EndsWith("/", StringComparison.Ordinal)
            || ruta.EndsWith("\\", StringComparison.Ordinal)
            || string.Equals(info.Tipo, "folder", StringComparison.OrdinalIgnoreCase);

        if (carpeta)
        {
            if (tipo == typeof(UnityEngine.Object))
                return PlaceholderObject(tipo, NombreActivo(ruta, guid));
            warnOnce($"asset|{guid}|carpeta",
                $"asset guid {guid} es una carpeta; {tipo.Name} queda en null");
            return null;
        }

        string nombre = NombreActivo(ruta, guid);

        if (tipo == typeof(UnityEngine.Object))
        {
            if (ruta.EndsWith(".prefab", StringComparison.OrdinalIgnoreCase))
                return RaizPrefabAsset(guid);
            return PlaceholderObject(tipo, guid);
        }

        if (tipo == typeof(GameObject) || typeof(Component).IsAssignableFrom(tipo) || tipo.IsInterface)
        {
            if (!ruta.EndsWith(".prefab", StringComparison.OrdinalIgnoreCase))
            {
                warnOnce($"asset|{guid}|no-prefab",
                    $"asset guid {guid} ({ruta}) no es .prefab; {tipo.Name} queda en null");
                return null;
            }
            GameObject? raiz = RaizPrefabAsset(guid);
            if (raiz is null)
                return null;
            if (tipo == typeof(GameObject) || tipo == typeof(UnityEngine.Object))
                return raiz;
            return raiz.GetComponentInChildren(tipo, true);
        }

        if (tipo == typeof(AudioClip))
            return new AudioClip(nombre);

        if (tipo == typeof(Texture2D) || tipo == typeof(Texture))
            return new Texture2D(1, 1) { name = nombre };

        if (tipo == typeof(Sprite))
            return Sprite.Create(new Texture2D(1, 1) { name = nombre },
                new Rect(0, 0, 1, 1), new Vector2(0.5f, 0.5f));

        if (EsActivoUnityPorGuid(tipo))
            return CrearActivoGenerico(tipo, nombre);

        object? generico = CrearActivoGenerico(tipo, nombre);
        if (generico is null)
        {
            warnOnce($"asset|{guid}|sin-instancia",
                $"asset guid {guid} ({ruta}) no se pudo materializar como {tipo.Name}");
        }
        return generico;
    }

    private static string NombreActivo(string ruta, string guid)
    {
        string nombre = Path.GetFileNameWithoutExtension(ruta);
        return string.IsNullOrEmpty(nombre) ? guid : nombre;
    }

    private static object? PlaceholderObject(Type tipo, string guid)
    {
        if (tipo.IsAbstract || tipo.IsInterface)
            return null;
        try
        {
            object obj = CrearInstancia(tipo);
            AsignarNombre(obj, guid);
            return obj;
        }
        catch
        {
            return null;
        }
    }

    private static object? CrearActivoGenerico(Type tipo, string nombre)
    {
        if (tipo.Name == "Material")
        {
            uint handle = RuntimeBridge.MaterialGetByName(nombre);
            if (handle != 0)
                return new Material(handle, nombre, nombre, false);
            // Sin handle nativo (material no precargado): espejo con
            // nombre, handle 0; Refresh lo marca no válido sin perder
            // la identidad del activo referenciado.
            return new Material(0, nombre, nombre, false);
        }
        if (tipo.IsAbstract || tipo.IsInterface)
            return null;
        object? instancia = null;
        try { instancia = Activator.CreateInstance(tipo, nonPublic: true); }
        catch { /* sin ctor público: se intenta sin inicializar */ }
        if (instancia is null)
        {
            try { instancia = CrearInstancia(tipo); }
            catch { return null; }
        }
        AsignarNombre(instancia, nombre);
        return instancia;
    }

    private static void AsignarNombre(object obj, string nombre)
    {
        Type t = obj.GetType();
        PropertyInfo? p = t.GetProperty("name",
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
        if (p?.CanWrite == true && p.PropertyType == typeof(string))
        {
            p.SetValue(obj, nombre);
            return;
        }
        FieldInfo? f = t.GetField("name",
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
        if (f is not null && f.FieldType == typeof(string))
            f.SetValue(obj, nombre);
    }

    private static object? InvocarPuente(string metodo, string argumento)
    {
        try
        {
            MethodInfo? m = typeof(RuntimeBridge).GetMethod(metodo,
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static,
                null, new[] { typeof(string) }, null);
            return m?.Invoke(null, new object?[] { argumento });
        }
        catch
        {
            return null;
        }
    }

    private static Dictionary<string, AssetInfo> Registro()
    {
        string fuente = Application.dataPath ?? string.Empty;
        lock (s_regBloqueo)
        {
            // Un registro vacío puede ser de antes de importar el
            // paquete o de una raíz aún sin anclar: se reintenta en
            // vez de dejar todos los GUID sin resolver la sesión.
            if (s_registro is not null && s_registro.Count > 0 && s_registroFuente == fuente)
                return s_registro;
            s_registro = CargarRegistro();
            s_registroFuente = fuente;
            return s_registro;
        }
    }

    private static string? BuscarRegistro()
    {
        string? data = Application.dataPath;
        if (string.IsNullOrEmpty(data))
            return null;
        string[] candidatos =
        {
            Path.Combine(data, ".glass", "guids.json"),
            Path.Combine(data, "..", ".glass", "guids.json"),
            Path.Combine(data, "assets", ".glass", "guids.json"),
            Path.Combine(data, "..", "assets", ".glass", "guids.json"),
        };
        foreach (string candidato in candidatos)
        {
            if (File.Exists(candidato))
                return Path.GetFullPath(candidato);
        }
        return null;
    }

    private static Dictionary<string, AssetInfo> CargarRegistro()
    {
        var resultado = new Dictionary<string, AssetInfo>(StringComparer.OrdinalIgnoreCase);
        string? ruta = BuscarRegistro();
        if (ruta is null)
            return resultado;
        try
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(ruta));
            JsonElement raiz = doc.RootElement;
            if (raiz.ValueKind == JsonValueKind.Object)
            {
                if (raiz.TryGetProperty("entradas", out JsonElement entradas) && entradas.ValueKind == JsonValueKind.Object)
                    raiz = entradas;
                else if (raiz.TryGetProperty("assets", out JsonElement a) && a.ValueKind == JsonValueKind.Object)
                    raiz = a;
                else if (raiz.TryGetProperty("guids", out JsonElement g) && g.ValueKind == JsonValueKind.Object)
                    raiz = g;
            }
            if (raiz.ValueKind == JsonValueKind.Object)
            {
                foreach (JsonProperty p in raiz.EnumerateObject())
                {
                    AssetInfo? info = LeerInfo(p.Value);
                    if (info is not null)
                        resultado[p.Name] = info;
                }
            }
            else if (raiz.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement item in raiz.EnumerateArray())
                {
                    if (item.ValueKind != JsonValueKind.Object)
                        continue;
                    string? guid = item.TryGetProperty("guid", out JsonElement g)
                        && g.ValueKind == JsonValueKind.String ? g.GetString() : null;
                    if (string.IsNullOrEmpty(guid))
                        continue;
                    AssetInfo? info = LeerInfo(item);
                    if (info is not null)
                        resultado[guid] = info;
                }
            }
        }
        catch
        {
            // Registro ilegible: se comporta como vacío; el resolver avisa por guid.
        }
        return resultado;
    }

    private static AssetInfo? LeerInfo(JsonElement valor)
    {
        if (valor.ValueKind == JsonValueKind.String)
        {
            string? ruta = valor.GetString();
            if (string.IsNullOrEmpty(ruta))
                return null;
            return new AssetInfo
            {
                Path = ruta,
                Carpeta = ruta.EndsWith("/", StringComparison.Ordinal)
                    || ruta.EndsWith("\\", StringComparison.Ordinal),
            };
        }
        if (valor.ValueKind != JsonValueKind.Object)
            return null;

        string? rutaObj = null;
        foreach (string clave in new[] { "path", "assetPath", "file", "ruta", "relativePath", "asset" })
        {
            if (valor.TryGetProperty(clave, out JsonElement p) && p.ValueKind == JsonValueKind.String)
            {
                rutaObj = p.GetString();
                break;
            }
        }
        if (string.IsNullOrEmpty(rutaObj)
            && valor.TryGetProperty("name", out JsonElement n) && n.ValueKind == JsonValueKind.String)
            rutaObj = n.GetString();
        if (string.IsNullOrEmpty(rutaObj))
            return null;

        string? tipo = null;
        foreach (string clave in new[] { "type", "class", "tipo", "kind", "importer" })
        {
            if (valor.TryGetProperty(clave, out JsonElement t) && t.ValueKind == JsonValueKind.String)
            {
                tipo = t.GetString();
                break;
            }
        }
        bool carpeta = (tipo is not null && (tipo.Equals("folder", StringComparison.OrdinalIgnoreCase)
                || (tipo.Equals("DefaultImporter", StringComparison.OrdinalIgnoreCase)
                    && !Path.HasExtension(rutaObj))))
            || (valor.TryGetProperty("isFolder", out JsonElement f) && f.ValueKind == JsonValueKind.True)
            || (valor.TryGetProperty("folder", out JsonElement f2) && f2.ValueKind == JsonValueKind.True)
            || rutaObj.EndsWith("/", StringComparison.Ordinal)
            || rutaObj.EndsWith("\\", StringComparison.Ordinal);
        return new AssetInfo { Path = rutaObj, Tipo = tipo, Carpeta = carpeta };
    }

    private static object? Convertir(JsonElement valor, Type tipo, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias = null)
    {
        if (valor.ValueKind == JsonValueKind.Null && !tipo.IsValueType)
            return null;

        // [SerializeReference]: sobre {rid, type:{class,ns,asm}, data}.
        // El tipo concreto manda sobre el declarado (abstracto,
        // interfaz o concreto): se instancia ese, se registra por
        // rid ANTES de aplicar data (identidad compartida y ciclos
        // del mismo objeto serializado) y data se aplica con las
        // mismas reglas que cualquier clase serializable, incluidos
        // $ref a escena dentro. rid<0, data null o clase vacía es
        // referencia nula. Tipo no resuelto o no asignable: null
        // con aviso, nunca instancia vacía del tipo declarado.
        if (EsSobreReferenciado(valor, out long rid, out string claseRef,
                out string nsRef, out string asmRef, out JsonElement datosRef)
            && SobreAplicable(tipo, claseRef, nsRef, asmRef, datosRef, rid))
        {
            if (rid < 0 || datosRef.ValueKind == JsonValueKind.Null
                || string.IsNullOrEmpty(claseRef))
                return null;
            var cache = CacheReferenciadosActual;
            if (cache is not null && cache.TryGetValue(rid, out object? compartido))
                return tipo.IsInstanceOfType(compartido) ? compartido : null;
            Type? concreto = ResolverTipoReferenciado(claseRef, nsRef, asmRef);
            if (concreto is null || concreto.IsAbstract || concreto.IsInterface
                || !tipo.IsAssignableFrom(concreto))
            {
                warnOnce($"fields|referenciado|{nsRef}.{claseRef}|{asmRef}",
                    $"[SerializeReference] tipo '{nsRef}.{claseRef}' ({asmRef}) no resuelto o no asignable a {tipo.Name}; se deja en null");
                return null;
            }
            object instanciaRef = CrearInstancia(concreto);
            cache?.Add(rid, instanciaRef);
            if (datosRef.ValueKind == JsonValueKind.Object)
                AplicarMiembros(instanciaRef, datosRef, warnOnce, resolverReferencias);
            RellenarColeccionesNulas(instanciaRef, concreto);
            return instanciaRef;
        }

        // {rid: N} pelado: ciclo cortado por el ripper o escena
        // anterior a la expansión. Solo resuelve contra la caché
        // del Apply en curso; si no está, null con aviso.
        if (valor.ValueKind == JsonValueKind.Object
            && valor.TryGetProperty("rid", out JsonElement ridPelado)
            && ridPelado.TryGetInt64(out long ridSolo)
            && !valor.TryGetProperty("type", out _)
            && !valor.TryGetProperty("data", out _))
        {
            if (ridSolo < 0)
                return tipo.IsValueType ? Activator.CreateInstance(tipo) : null;
            if (CacheReferenciadosActual is { } cacheSolo
                && cacheSolo.TryGetValue(ridSolo, out object? yaCreado)
                && tipo.IsInstanceOfType(yaCreado))
                return yaCreado;
            if (!tipo.IsAbstract && !tipo.IsInterface)
            {
                // Struct ajeno {rid}: conversión normal de sus campos.
            }
            else
            {
                warnOnce($"fields|referenciado|rid-solo|{tipo.FullName}",
                    $"[SerializeReference] rid {ridSolo} sin datos para {tipo.Name}; se deja en null");
                return null;
            }
        }

        // Convergencia: una referencia `{fileID, guid}` (etiqueta `$ref`,
        // antes `$unityRef`) se resuelve por el resolver propio si lo hay
        // (Resources.Load, con contexto del asset que se carga); si no,
        // solo para campos ScriptableObject, por el registro compartido
        // (`ScriptableObject.ResolverReferencia`). Para cualquier otro
        // tipo sin resolver es un error de conversión (el campo se ignora
        // con aviso, como antes de que las referencias viajaran en
        // script_data).
        if (valor.ValueKind == JsonValueKind.Object
            && valor.TryGetProperty("$ref", out JsonElement referencia))
        {
            if (resolverReferencias is not null)
            {
                object? resuelto = resolverReferencias(valor, tipo);
                return resuelto is not null && tipo.IsInstanceOfType(resuelto) ? resuelto : null;
            }
            if (typeof(ScriptableObject).IsAssignableFrom(tipo))
                return ScriptableObject.ResolverReferencia(referencia, warnOnce);
            // Referencia local de escena: el ripper anotó la entidad
            // convertida ("entity"). Sin anotación (escena vieja o
            // referencia irresoluble marcada null) el campo queda
            // null con aviso, como una referencia rota en Unity.
            if (referencia.TryGetProperty("entity", out JsonElement entidadJson)
                && entidadJson.ValueKind == JsonValueKind.Number
                && entidadJson.TryGetUInt64(out ulong entidad) && entidad != 0)
            {
                GameObject go = GameObject.MaterializarDeEscena(entidad);
                if (tipo == typeof(GameObject) || tipo == typeof(UnityEngine.Object))
                    return go;
                if (typeof(Component).IsAssignableFrom(tipo) || tipo.IsInterface)
                    return go.GetComponent(tipo);
            }
            // Referencia a activo por guid fuera de ScriptableObject:
            // AudioClip/Texture/Sprite/Material/Mesh/AudioMixerGroup/Font,
            // GameObject/Component solo si la ruta es .prefab; carpeta -> placeholder Object.
            if (referencia.TryGetProperty("guid", out JsonElement guidJson)
                && guidJson.ValueKind == JsonValueKind.String)
            {
                object? activo = ResolverReferenciaActivo(referencia, tipo, warnOnce);
                if (activo is not null && tipo.IsInstanceOfType(activo))
                    return activo;
            }
            warnOnce($"fields|ref-escena|{tipo.FullName}",
                $"referencia de escena sin entidad resuelta para {tipo.Name}; se deja en null");
            return null;
        }

        if (tipo.IsEnum)
        {
            if (valor.ValueKind == JsonValueKind.String)
                return Enum.Parse(tipo, valor.GetString()!, ignoreCase: false);
            return Enum.ToObject(tipo, Convertir(valor, Enum.GetUnderlyingType(tipo), warnOnce)!);
        }

        // Fachada F2: AudioClip desde el nombre del recurso.
        if (tipo == typeof(AudioClip))
        {
            return valor.ValueKind == JsonValueKind.String
                ? new AudioClip(valor.GetString()!)
                : null;
        }

        // Fachada F3: LayerMask desde sus bits (número u objeto m_Bits).
        if (tipo == typeof(LayerMask))
        {
            if (valor.ValueKind == JsonValueKind.Number)
                return new LayerMask { value = valor.GetInt32() };
            if (valor.ValueKind == JsonValueKind.Object
                && valor.TryGetProperty("m_Bits", out JsonElement bits))
                return new LayerMask { value = bits.GetInt32() };
            return new LayerMask { value = 0 };
        }

        // {m_Bits: n} -> entero (forma serializada de Unity para máscaras).
        if (valor.ValueKind == JsonValueKind.Object
            && valor.TryGetProperty("m_Bits", out JsonElement bitsEnteros)
            && EsEntero(tipo))
        {
            // Máscara Unity: bits sin signo que pueden pasar de int.MaxValue.
            if (tipo == typeof(int) && bitsEnteros.TryGetInt64(out long bitsLargos))
                return unchecked((int)bitsLargos);
            return Convertir(bitsEnteros, tipo, warnOnce, resolverReferencias);
        }

        switch (Type.GetTypeCode(tipo))
        {
            case TypeCode.Boolean: return Booleano(valor);
            case TypeCode.String:
                return valor.ValueKind == JsonValueKind.Number
                    ? valor.GetRawText()
                    : valor.GetString();
            case TypeCode.Char: return Caracter(valor);
            case TypeCode.SByte: return (sbyte)Entero(valor, sbyte.MinValue, sbyte.MaxValue);
            case TypeCode.Byte: return (byte)Entero(valor, byte.MinValue, byte.MaxValue);
            case TypeCode.Int16: return (short)Entero(valor, short.MinValue, short.MaxValue);
            case TypeCode.UInt16: return (ushort)Entero(valor, ushort.MinValue, ushort.MaxValue);
            case TypeCode.Int32: return (int)Entero(valor, int.MinValue, int.MaxValue);
            case TypeCode.UInt32: return (uint)Entero(valor, uint.MinValue, uint.MaxValue);
            case TypeCode.Int64: return Entero(valor, long.MinValue, long.MaxValue);
            case TypeCode.UInt64:
                return valor.TryGetUInt64(out ulong sinSigno)
                    ? sinSigno
                    : throw new OverflowException("se esperaba un entero sin signo de 64 bits");
            case TypeCode.Single: return valor.GetSingle();
            case TypeCode.Double: return valor.GetDouble();
            case TypeCode.Decimal: return valor.GetDecimal();
        }

        if (tipo == typeof(Vector2))
            return new Vector2(Componente(valor, "x"), Componente(valor, "y"));
        if (tipo == typeof(Vector3))
            return new Vector3(Componente(valor, "x"), Componente(valor, "y"), Componente(valor, "z"));
        if (tipo == typeof(Vector4))
            return new Vector4(Componente(valor, "x"), Componente(valor, "y"), Componente(valor, "z"), Componente(valor, "w"));
        if (tipo == typeof(Quaternion))
            return new Quaternion(Componente(valor, "x"), Componente(valor, "y"), Componente(valor, "z"), Componente(valor, "w"));
        if (tipo == typeof(Color))
            return new Color(Componente(valor, "r"), Componente(valor, "g"), Componente(valor, "b"), Componente(valor, "a"));
        // Fachada F4: vectores enteros desde {x, y[, z]} y Color32
        // desde {r, g, b, a} en bytes (la forma de Unity).
        if (tipo == typeof(Vector2Int))
            return new Vector2Int(ComponenteEntero(valor, "x"), ComponenteEntero(valor, "y"));
        if (tipo == typeof(Vector3Int))
            return new Vector3Int(ComponenteEntero(valor, "x"), ComponenteEntero(valor, "y"), ComponenteEntero(valor, "z"));
        if (tipo == typeof(Color32))
            return new Color32(
                (byte)EnteroComponente(valor, "r"), (byte)EnteroComponente(valor, "g"),
                (byte)EnteroComponente(valor, "b"), (byte)EnteroComponente(valor, "a"));

        // UnityEvent desde su forma serializada: instancia nueva con
        // los oyentes persistentes (objetivo $ref + método + estado).
        if (typeof(UnityEventBase).IsAssignableFrom(tipo))
        {
            var evento = (UnityEventBase)Activator.CreateInstance(tipo)!;
            if (valor.ValueKind == JsonValueKind.Object
                && valor.TryGetProperty("m_PersistentCalls", out JsonElement persistentes)
                && persistentes.ValueKind == JsonValueKind.Object
                && persistentes.TryGetProperty("m_Calls", out JsonElement llamadas)
                && llamadas.ValueKind == JsonValueKind.Array)
            {
                foreach (JsonElement llamada in llamadas.EnumerateArray())
                {
                    if (llamada.ValueKind != JsonValueKind.Object)
                        continue;
                    object? objetivo = llamada.TryGetProperty("m_Target", out JsonElement destino)
                        ? Convertir(destino, typeof(UnityEngine.Object), warnOnce, resolverReferencias)
                        : null;
                    string metodo = llamada.TryGetProperty("m_MethodName", out JsonElement nombre)
                        && nombre.ValueKind == JsonValueKind.String
                        ? nombre.GetString()!
                        : "";
                    var estado = UnityEventCallState.RuntimeOnly;
                    if (llamada.TryGetProperty("m_CallState", out JsonElement estadoJson)
                        && estadoJson.TryGetInt32(out int codigo)
                        && Enum.IsDefined(typeof(UnityEventCallState), codigo))
                    {
                        estado = (UnityEventCallState)codigo;
                    }
                    evento.Persistentes.Add(new LlamadaPersistente
                    {
                        Objetivo = objetivo,
                        Metodo = metodo,
                        Estado = estado,
                    });
                }
            }
            return evento;
        }

        // Fachada F6: AnimationCurve desde su forma serializada.
        if (tipo == typeof(AnimationCurve))
        {
            ExigirObjeto(valor);
            var claves = new List<Keyframe>();
            JsonElement arregloClaves = default;
            bool hayClaves =
                (valor.TryGetProperty("m_Curve", out arregloClaves) && arregloClaves.ValueKind == JsonValueKind.Array)
                || (valor.TryGetProperty("keys", out arregloClaves) && arregloClaves.ValueKind == JsonValueKind.Array);
            if (hayClaves)
            {
                foreach (JsonElement k in arregloClaves.EnumerateArray())
                {
                    float tiempo = Componente(k, "time");
                    float v = Componente(k, "value");
                    float tanIn = k.TryGetProperty("inSlope", out _) ? Componente(k, "inSlope") : Componente(k, "inTangent");
                    float tanOut = k.TryGetProperty("outSlope", out _) ? Componente(k, "outSlope") : Componente(k, "outTangent");
                    var clave = new Keyframe(tiempo, v, tanIn, tanOut);
                    if (k.TryGetProperty("inWeight", out JsonElement iw) && iw.TryGetSingle(out float iwf))
                        clave.inWeight = iwf;
                    if (k.TryGetProperty("outWeight", out JsonElement ow) && ow.TryGetSingle(out float owf))
                        clave.outWeight = owf;
                    claves.Add(clave);
                }
            }
            var curva = new AnimationCurve(claves.ToArray());
            if (valor.TryGetProperty("m_PreInfinity", out JsonElement pre) && pre.TryGetInt32(out int preCod))
                curva.preWrapMode = WrapDesdeInfinito(preCod);
            if (valor.TryGetProperty("m_PostInfinity", out JsonElement post) && post.TryGetInt32(out int postCod))
                curva.postWrapMode = WrapDesdeInfinito(postCod);
            if (valor.TryGetProperty("preWrapMode", out JsonElement preW) && preW.TryGetInt32(out int preWi))
                curva.preWrapMode = (WrapMode)preWi;
            if (valor.TryGetProperty("postWrapMode", out JsonElement postW) && postW.TryGetInt32(out int postWi))
                curva.postWrapMode = (WrapMode)postWi;
            return curva;
        }

        // Fachada F7: Texture2D desde su nombre o desde un objeto con datos.
        if (tipo == typeof(Texture2D) || tipo == typeof(Texture))
        {
            if (valor.ValueKind == JsonValueKind.String)
                return new Texture2D(1, 1) { name = valor.GetString() ?? string.Empty };
            ExigirObjeto(valor);
            int ancho = valor.TryGetProperty("width", out JsonElement an) ? (int)Entero(an, 1, 16384) : 1;
            int alto = valor.TryGetProperty("height", out JsonElement al) ? (int)Entero(al, 1, 16384) : 1;
            var tex = new Texture2D(ancho, alto);
            if (valor.TryGetProperty("name", out JsonElement tn) && tn.ValueKind == JsonValueKind.String)
                tex.name = tn.GetString() ?? string.Empty;
            return tex;
        }

        // Fachada F7: Sprite desde su nombre o desde forma serializada.
        if (tipo == typeof(Sprite))
        {
            if (valor.ValueKind == JsonValueKind.String)
                return Sprite.Create(new Texture2D(1, 1) { name = valor.GetString() ?? string.Empty },
                    new Rect(0, 0, 1, 1), new Vector2(0.5f, 0.5f));
            ExigirObjeto(valor);
            Texture2D texS = new Texture2D(1, 1);
            if (valor.TryGetProperty("texture", out JsonElement tj))
                texS = (Texture2D)Convertir(tj, typeof(Texture2D), warnOnce)!;
            Rect region = new Rect(0, 0, texS.width, texS.height);
            if (valor.TryGetProperty("rect", out JsonElement rj))
                region = (Rect)Convertir(rj, typeof(Rect), warnOnce)!;
            Vector2 pivotePx = new Vector2(region.width * 0.5f, region.height * 0.5f);
            if (valor.TryGetProperty("pivot", out JsonElement pj))
                pivotePx = (Vector2)Convertir(pj, typeof(Vector2), warnOnce)!;
            float ppu = 100f;
            if (valor.TryGetProperty("pixelsPerUnit", out JsonElement pu) && pu.TryGetSingle(out float puf))
                ppu = puf;
            Vector4 borde = Vector4.zero;
            if (valor.TryGetProperty("border", out JsonElement bj))
                borde = (Vector4)Convertir(bj, typeof(Vector4), warnOnce)!;
            Vector2 pivoteNorm = new Vector2(
                region.width > 0f ? pivotePx.x / region.width : 0.5f,
                region.height > 0f ? pivotePx.y / region.height : 0.5f);
            Sprite sprite = Sprite.Create(texS, region, pivoteNorm, ppu, 0u, SpriteMeshType.FullRect, borde, false);
            if (valor.TryGetProperty("name", out JsonElement sn) && sn.ValueKind == JsonValueKind.String)
                sprite.name = sn.GetString() ?? sprite.name;
            return sprite;
        }

        // Activos por guid en forma de nombre/string (Material/Mesh/AudioMixerGroup/Font).
        if (EsActivoUnityPorGuid(tipo) && valor.ValueKind == JsonValueKind.String)
            return CrearActivoGenerico(tipo, valor.GetString() ?? string.Empty);

        // Referencia a otro activo (PS-1B): tipos UnityEngine.Object sin conversión propia
        // previa (ScriptableObject, GameObject, Component, Material…). Sin resolver no se
        // alcanza (RazonNoConvertible lo filtra antes); se mantiene la razón de siempre.
        if (EsReferenciaPorGuid(tipo))
        {
            if (valor.ValueKind == JsonValueKind.Null)
                return null;
            if (resolverReferencias is null)
                throw new FormatException(RazonNoConvertible(tipo) ?? "referencia a objeto de Unity (no soportada en v1)");
            object? resuelto = resolverReferencias(valor, tipo);
            return resuelto is not null && tipo.IsInstanceOfType(resuelto) ? resuelto : null;
        }

        if (tipo.IsArray)
        {
            Type elemento = tipo.GetElementType()!;
            if (valor.ValueKind == JsonValueKind.String && elemento == typeof(bool))
            {
                string texto = valor.GetString() ?? "";
                var booleanos = new bool[texto.Length];
                for (int j = 0; j < texto.Length; j++)
                    booleanos[j] = texto[j] != '0';
                return booleanos;
            }
            if (valor.ValueKind == JsonValueKind.String && elemento == typeof(byte))
            {
                string texto = valor.GetString() ?? "";
                try { return Convert.FromHexString(texto); }
                catch (FormatException) { return Array.Empty<byte>(); }
            }
            if (valor.ValueKind == JsonValueKind.String
                && ArregloDesdeHex(valor.GetString() ?? "", elemento) is Array empaquetado)
            {
                return empaquetado;
            }
            if (valor.ValueKind == JsonValueKind.Object
                && valor.TryGetProperty("Array", out JsonElement envuelto)
                && envuelto.ValueKind == JsonValueKind.Array)
                valor = envuelto;
            if (valor.ValueKind != JsonValueKind.Array)
                return Array.CreateInstance(elemento, 0);
            Array arreglo = Array.CreateInstance(elemento, valor.GetArrayLength());
            int i = 0;
            foreach (JsonElement item in valor.EnumerateArray())
                arreglo.SetValue(Convertir(item, elemento, warnOnce, resolverReferencias), i++);
            return arreglo;
        }

        if (EsLista(tipo, out Type? elementoLista))
        {
            var lista = (IList)Activator.CreateInstance(tipo)!;
            if (valor.ValueKind == JsonValueKind.String
                && ArregloDesdeHex(valor.GetString() ?? "", elementoLista) is Array empaquetada)
            {
                foreach (object? item in empaquetada)
                    lista.Add(item);
                return lista;
            }
            if (valor.ValueKind == JsonValueKind.Object
                && valor.TryGetProperty("Array", out JsonElement envuelta)
                && envuelta.ValueKind == JsonValueKind.Array)
                valor = envuelta;
            if (valor.ValueKind != JsonValueKind.Array)
                return lista;
            foreach (JsonElement item in valor.EnumerateArray())
                lista.Add(Convertir(item, elementoLista, warnOnce, resolverReferencias));
            return lista;
        }

        // Tipo propio (clase o struct): instancia nueva (sin ctor -> FormatterServices)
        // y mismas reglas de campo. Cubre ColorBlock/Navigation/SpriteState/
        // AnimationTriggers/RectOffset/FontData por reflexión.
        ExigirObjeto(valor);
        Type tipoConcreto = (tipo.IsInterface || tipo.IsAbstract)
            ? SubclaseConcretaUnica(tipo) ?? tipo
            : tipo;
        object instancia = CrearInstancia(tipoConcreto);
        AplicarMiembros(instancia, valor, warnOnce, resolverReferencias);
        RellenarColeccionesNulas(instancia, tipoConcreto);
        return instancia;
    }

    // Sin constructor (GetUninitializedObject) los inicializadores
    // no corren: una colección serializada ausente en el JSON
    // quedaría null y el código del usuario (que en Unity la
    // recibe inicializada por el serializador) lanzaría NRE.
    // Colección null -> vacía, como Unity.
    private static void RellenarColeccionesNulas(object instancia, Type tipoConcreto)
    {
        foreach (FieldInfo campo in CamposSerializables(tipoConcreto))
        {
            if (campo.GetValue(instancia) is not null)
                continue;
            Type ft = campo.FieldType;
            if (ft.IsArray)
                campo.SetValue(instancia, Array.CreateInstance(ft.GetElementType()!, 0));
            else if (EsLista(ft, out _) || (ft.IsGenericType
                && ft.GetGenericTypeDefinition() == typeof(Dictionary<,>)))
                campo.SetValue(instancia, Activator.CreateInstance(ft));
        }
    }

    // Array primitivo empaquetado en hex little-endian (binario Unity); null si no cuadra.
    private static Array? ArregloDesdeHex(string texto, Type elemento)
    {
        int tam = elemento == typeof(sbyte) || elemento == typeof(byte) ? 1
            : elemento == typeof(short) || elemento == typeof(ushort)
                || elemento == typeof(char) ? 2
            : elemento == typeof(int) || elemento == typeof(uint)
                || elemento == typeof(float) ? 4
            : elemento == typeof(long) || elemento == typeof(ulong)
                || elemento == typeof(double) ? 8
            : 0;
        if (tam == 0 || texto.Length % (tam * 2) != 0)
            return null;
        byte[] bytes;
        try { bytes = Convert.FromHexString(texto); }
        catch (FormatException) { return null; }
        var arreglo = Array.CreateInstance(elemento, bytes.Length / tam);
        for (int i = 0; i < arreglo.Length; i++)
        {
            int o = i * tam;
            object v = elemento == typeof(sbyte) ? (object)(sbyte)bytes[o]
                : elemento == typeof(byte) ? (object)bytes[o]
                : elemento == typeof(short) ? (object)BitConverter.ToInt16(bytes, o)
                : elemento == typeof(ushort) ? (object)BitConverter.ToUInt16(bytes, o)
                : elemento == typeof(char) ? (object)(char)BitConverter.ToUInt16(bytes, o)
                : elemento == typeof(int) ? (object)BitConverter.ToInt32(bytes, o)
                : elemento == typeof(uint) ? (object)BitConverter.ToUInt32(bytes, o)
                : elemento == typeof(float) ? (object)BitConverter.ToSingle(bytes, o)
                : elemento == typeof(long) ? (object)BitConverter.ToInt64(bytes, o)
                : elemento == typeof(ulong) ? (object)BitConverter.ToUInt64(bytes, o)
                : (object)BitConverter.ToDouble(bytes, o);
            arreglo.SetValue(v, i);
        }
        return arreglo;
    }

    private static bool Booleano(JsonElement valor)
    {
        if (valor.ValueKind == JsonValueKind.True)
            return true;
        if (valor.ValueKind == JsonValueKind.False)
            return false;
        if (valor.ValueKind == JsonValueKind.Number && valor.TryGetInt64(out long n))
            return n != 0;
        throw new FormatException("se esperaba un booleano (true/false o 0/1)");
    }

    private static long Entero(JsonElement valor, long min, long max)
    {
        if (!valor.TryGetInt64(out long n) || n < min || n > max)
            throw new OverflowException($"se esperaba un entero en [{min}, {max}]");
        return n;
    }

    private static char Caracter(JsonElement valor)
    {
        if (valor.ValueKind == JsonValueKind.String)
        {
            string s = valor.GetString()!;
            if (s.Length != 1)
                throw new FormatException("se esperaba una cadena de un carácter");
            return s[0];
        }
        return (char)Entero(valor, char.MinValue, char.MaxValue);
    }

    /// Fachada F6: código de «infinito» de Unity → WrapMode.
    private static WrapMode WrapDesdeInfinito(int codigo) => codigo switch
    {
        1 or 3 => WrapMode.Loop,
        4 => WrapMode.PingPong,
        _ => WrapMode.ClampForever,
    };

    private static float Componente(JsonElement valor, string miembro)
    {
        ExigirObjeto(valor);
        return valor.TryGetProperty(miembro, out JsonElement c) ? c.GetSingle() : 0f;
    }

    private static int ComponenteEntero(JsonElement valor, string miembro)
    {
        ExigirObjeto(valor);
        return valor.TryGetProperty(miembro, out JsonElement c) ? (int)Entero(c, int.MinValue, int.MaxValue) : 0;
    }

    private static long EnteroComponente(JsonElement valor, string miembro)
    {
        ExigirObjeto(valor);
        return valor.TryGetProperty(miembro, out JsonElement c) ? Entero(c, byte.MinValue, byte.MaxValue) : 0;
    }

    private static void ExigirObjeto(JsonElement valor)
    {
        if (valor.ValueKind != JsonValueKind.Object)
            throw new FormatException("se esperaba un objeto JSON");
    }


    // [SerializeReference] sin tipo en el JSON: si el ensamblado trae
    // exactamente una subclase concreta, esa es la instancia Unity.
    private static Type? SubclaseConcretaUnica(Type tipo)
    {
        try
        {
            Type? unica = null;
            foreach (Type candidato in tipo.Assembly.GetTypes())
            {
                if (candidato.IsAbstract || candidato.IsInterface
                    || !tipo.IsAssignableFrom(candidato) || candidato == tipo)
                    continue;
                if (unica is not null)
                    return null;
                unica = candidato;
            }
            return unica;
        }
        catch { return null; }
    }

    private static bool EsEscalar(Type tipo) =>
        Type.GetTypeCode(tipo) is TypeCode.Boolean or TypeCode.Char or TypeCode.String
            or TypeCode.SByte or TypeCode.Byte or TypeCode.Int16 or TypeCode.UInt16
            or TypeCode.Int32 or TypeCode.UInt32 or TypeCode.Int64 or TypeCode.UInt64
            or TypeCode.Single or TypeCode.Double or TypeCode.Decimal;

    private static bool EsMatematicaUnity(Type tipo) =>
        tipo == typeof(Vector2) || tipo == typeof(Vector3) || tipo == typeof(Vector4)
        || tipo == typeof(Quaternion) || tipo == typeof(Color)
        || tipo == typeof(Vector2Int) || tipo == typeof(Vector3Int) || tipo == typeof(Color32);

    private static bool EsLista(Type tipo, out Type elemento)
    {
        if (tipo.IsGenericType && tipo.GetGenericTypeDefinition() == typeof(List<>))
        {
            elemento = tipo.GetGenericArguments()[0];
            return true;
        }
        elemento = null!;
        return false;
    }

    private static bool EsReferenciaUnity(Type tipo)
    {
        for (Type? t = tipo; t is not null; t = t.BaseType)
        {
            if (t.FullName is string nombre && s_referenciasUnity.Contains(nombre))
                return true;
        }
        return false;
    }

    private static bool EsDeSystemOUnity(Type tipo)
    {
        string? ns = tipo.Namespace;
        return ns is not null
            && (ns == "System" || ns.StartsWith("System.", StringComparison.Ordinal)
                || ns == "UnityEngine" || ns.StartsWith("UnityEngine.", StringComparison.Ordinal));
    }
}
