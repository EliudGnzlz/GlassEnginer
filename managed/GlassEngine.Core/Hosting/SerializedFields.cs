// Aplicador de campos serializados (C0b): vuelca el objeto "fields" del sobre
// ApplyScriptData sobre el MonoBehaviour envuelto, por reflexión, antes de su
// Awake diferido. Elegibilidad y conversión v1 al estilo de Unity.

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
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
    {
        ArgumentNullException.ThrowIfNull(target);
        ArgumentNullException.ThrowIfNull(warnOnce);
        if (fields.ValueKind != JsonValueKind.Object)
            return;
        AplicarMiembros(target, fields, warnOnce, resolverReferencias);
    }

    private static void AplicarMiembros(object destino, JsonElement miembros, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias = null)
    {
        Type tipo = destino.GetType();
        string nombreTipo = tipo.FullName ?? tipo.Name;

        foreach (JsonProperty propiedad in miembros.EnumerateObject())
        {
            string nombre = propiedad.Name;
            // Internos de Unity que el ripper transporta en campos:
            // no son datos del script (prefab/GameObject/enabled ya
            // viven en la entidad convertida). Ignorar en silencio.
            bool esFachadaUnity = tipo.Namespace is not null
                && (tipo.Namespace.StartsWith("UnityEngine", StringComparison.Ordinal)
                    || tipo.Namespace.StartsWith("TMPro", StringComparison.Ordinal));
            if (esFachadaUnity
                && nombre is "m_PrefabInternal" or "m_PrefabParentObject"
                    or "m_GameObject" or "m_Enabled" or "m_Script" or "m_Name"
                    or "m_ObjectHideFlags" or "m_PrefabInstance" or "m_PrefabAsset"
                    or "m_EditorHideFlags" or "m_EditorClassIdentifier"
                    or "m_CorrespondingSourceObject")
                continue;
            FieldInfo? campo = BuscarCampo(tipo, nombre);
            if (campo is null)
            {
                // Fachada uGUI/TMP: Unity serializa m_Foo y la
                // fachada expone la propiedad foo (o el campo
                // público foo en structs como ColorBlock). Sin
                // este puente, 330 campos reales de NeoFPS se
                // ignoraban y el control nacía con defaults.
                if (AplicarPorPropiedad(destino, tipo, nombre, propiedad.Value,
                        warnOnce, resolverReferencias))
                    continue;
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

            try
            {
                object? convertido = Convertir(propiedad.Value, campo.FieldType, warnOnce, resolverReferencias);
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
        Func<JsonElement, Type, object?>? resolverReferencias)
    {
        if (!nombre.StartsWith("m_", StringComparison.Ordinal) || nombre.Length <= 2)
            return false;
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
            object? convertido = Convertir(valor, tipoMiembro, warnOnce, resolverReferencias);
            object? existente = propiedad is not null
                ? propiedad.GetValue(destino)
                : campoPublico!.GetValue(destino);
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
                if (campo.IsPublic || campo.IsDefined(typeof(SerializeField), inherit: false))
                    yield return campo;
            }
        }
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
        if (tipo.IsInterface || tipo.IsAbstract)
            return "interfaz o tipo abstracto";
        if (tipo.ContainsGenericParameters)
            return "tipo genérico abierto";
        if (!tipo.IsValueType && tipo.GetConstructor(Instancia, null, Type.EmptyTypes, null) is null)
            return "sin constructor sin parámetros";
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
        if (!conResolver)
            return RazonNoConvertible(tipo);
        if (EsReferenciaPorGuid(tipo))
            return valor.ValueKind == JsonValueKind.Null || TieneRef(valor) ? null : "referencia sin forma $ref";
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

    private static GameObject? RaizPrefabAsset(string guid)
    {
        lock (s_prefabsAsset)
        {
            if (s_prefabsAsset.TryGetValue(guid, out GameObject? cacheada))
                return cacheada;
            GameObject? raiz = null;
            ulong id = RuntimeBridge.InstantiatePrefab(guid, GlassEngine.Core.Interop.Vector3.Zero);
            if (id != 0)
            {
                raiz = GameObject.MaterializarDeEscena(id);
                s_activoAsset[id] = raiz.activeSelf;
                raiz.SetActive(false);
            }
            s_prefabsAsset[guid] = raiz;
            return raiz;
        }
    }

    private static object? Convertir(JsonElement valor, Type tipo, Action<string, string> warnOnce,
        Func<JsonElement, Type, object?>? resolverReferencias = null)
    {
        if (valor.ValueKind == JsonValueKind.Null && !tipo.IsValueType)
            return null;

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
                && entidadJson.TryGetUInt64(out ulong entidad) && entidad != 0)
            {
                GameObject go = GameObject.MaterializarDeEscena(entidad);
                if (tipo == typeof(GameObject) || tipo == typeof(UnityEngine.Object))
                    return go;
                if (typeof(Component).IsAssignableFrom(tipo) || tipo.IsInterface)
                    return go.GetComponent(tipo);
            }
            // Referencia a un componente/GameObject de un asset prefab
            // (guid sin entidad de escena): en Unity el campo apunta al
            // objeto del prefab, fuera de la escena, y el script lo
            // instancia al usarlo. Aquí se materializa el prefab una
            // sola vez por guid (raíz inactiva, como un asset) y se
            // devuelve su componente del tipo pedido; dejarlo en null
            // tumbaba el OnEnable de cualquier script que lo tocara.
            if (referencia.TryGetProperty("guid", out JsonElement guidJson)
                && guidJson.ValueKind == JsonValueKind.String
                && (tipo == typeof(GameObject) || tipo == typeof(UnityEngine.Object)
                    || typeof(Component).IsAssignableFrom(tipo) || tipo.IsInterface))
            {
                string guid = guidJson.GetString()!;
                GameObject? raiz = RaizPrefabAsset(guid);
                if (raiz is not null)
                {
                    if (tipo == typeof(GameObject) || tipo == typeof(UnityEngine.Object))
                        return raiz;
                    Component? componente = raiz.GetComponentInChildren(tipo, true);
                    if (componente is not null)
                        return componente;
                }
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

        switch (Type.GetTypeCode(tipo))
        {
            case TypeCode.Boolean: return Booleano(valor);
            case TypeCode.String: return valor.GetString();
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
        // Dos formas: la de paquete de Unity ({m_Curve: [{time,
        // value, inSlope, outSlope, ...}], m_PreInfinity,
        // m_PostInfinity}) y la corta de autor ({keys: [...],
        // preWrapMode, postWrapMode}). Los códigos de «infinito»
        // de Unity se mapean: 1/3 → Loop (Cycle/CycleWithOffset),
        // 4 → PingPong (Oscillate) y el resto → ClampForever; el
        // 2 es el valor por defecto ubicuo en los datos reales y
        // se comporta como sujeción (los scripts que necesitan
        // Loop lo fijan por código, como hace NeoFPS).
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

        // Fachada F7: Texture2D desde su nombre (cadena: activo
        // por nombre, textura 1x1 con ese nombre — la resolución
        // al activo real es el hueco declarado) o desde un objeto
        // {name, width, height} con datos de verdad.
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

        // Fachada F7: Sprite desde su nombre (cadena) o desde
        // {texture, rect, pivot, pixelsPerUnit, border} — el
        // pivote del objeto serializado va en PÍXELES (la forma
        // de la propiedad), no normalizado como en Create.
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
            // Create normaliza el pivote: se le pasa en 0..1.
            Vector2 pivoteNorm = new Vector2(
                region.width > 0f ? pivotePx.x / region.width : 0.5f,
                region.height > 0f ? pivotePx.y / region.height : 0.5f);
            Sprite sprite = Sprite.Create(texS, region, pivoteNorm, ppu, 0u, SpriteMeshType.FullRect, borde, false);
            if (valor.TryGetProperty("name", out JsonElement sn) && sn.ValueKind == JsonValueKind.String)
                sprite.name = sn.GetString() ?? sprite.name;
            return sprite;
        }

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
            // Unity empaqueta bool[]/byte[] serializados como cadena
            // ("0101..." / hex): sin esto el campo quedaba null y el
            // primer acceso del script tumbaba el proceso.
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
            // Arrays primitivos en binario Unity (escenas/prefabs
            // binarios): el convertidor los transporta como hex de
            // los bytes little-endian (p. ej. int[] m_GroupSizes de
            // NeoFPS = "020000000100000001000000"). Sin esto el
            // campo quedaba sin aplicar y el Start del inventario
            // tumbaba con NRE.
            if (valor.ValueKind == JsonValueKind.String
                && ArregloDesdeHex(valor.GetString() ?? "", elemento) is Array empaquetado)
            {
                return empaquetado;
            }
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
            foreach (JsonElement item in valor.EnumerateArray())
                lista.Add(Convertir(item, elementoLista, warnOnce, resolverReferencias));
            return lista;
        }

        // Tipo propio (clase o struct): instancia nueva y mismas reglas de campo.
        ExigirObjeto(valor);
        object instancia = Activator.CreateInstance(tipo, nonPublic: true)!;
        AplicarMiembros(instancia, valor, warnOnce, resolverReferencias);
        return instancia;
    }

    // Array primitivo empaquetado en hex little-endian (binario
    // Unity); null si el elemento no es primitivo numérico o el hex
    // no cuadra con su tamaño.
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
            // Cada rama va casteada a object: sin eso el ternario
            // promueve todos los numéricos a double y SetValue sobre
            // p. ej. int[] lanza «Cannot widen...» (el hex se
            // descartaba y m_GroupSizes quedaba vacío).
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

    // Unity serializa los booleanos como 0/1 en su YAML: el JSON
    // resultante trae un número, no un true/false. Se aceptan ambas
    // formas (la de autor, true/false, y la de Unity, 0/1); sin esto,
    // todo campo bool de un asset o escena real se descartaba con aviso.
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

    private static bool EsEscalar(Type tipo) =>
        Type.GetTypeCode(tipo) is TypeCode.Boolean or TypeCode.Char or TypeCode.String
            or TypeCode.SByte or TypeCode.Byte or TypeCode.Int16 or TypeCode.UInt16
            or TypeCode.Int32 or TypeCode.UInt32 or TypeCode.Int64 or TypeCode.UInt64
            or TypeCode.Single or TypeCode.Double or TypeCode.Decimal;

    private static bool EsMatematicaUnity(Type tipo) =>
        tipo == typeof(Vector2) || tipo == typeof(Vector3) || tipo == typeof(Vector4)
        || tipo == typeof(Quaternion) || tipo == typeof(Color)
        // Fachada F4: vectores enteros y Color32.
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
