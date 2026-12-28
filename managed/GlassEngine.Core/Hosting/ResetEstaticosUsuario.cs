// Domain reload equivalente al entrar/salir de Play (frente 3,
// cierre .127): en Unity el dominio se descarta y los estáticos de
// usuario vuelven a su inicializador; aquí el ensamblado del
// proyecto vive en el AssemblyLoadContext por defecto a propósito
// (PS-7: BinaryFormatter/Type.GetType resuelven por nombre solo
// ahí, y un contexto coleccionable rompería esa resolución), así
// que no hay descarga posible. El mecanismo real equivalente es:
//
//   1. Quitar de los eventos/delegados estáticos de la FACHADA los
//      suscriptores cuyo método o destino pertenece al ensamblado
//      del proyecto (la suscripción de Awake/OnEnable del Play
//      anterior: sin esto el handler se duplica en cada Play,
//      «multiple scene pool handlers» de Lu en 3a50ce7).
//   2. Restaurar todos los campos estáticos de los tipos del
//      proyecto a su valor inicial capturado antes del primer
//      Play (contador sin inicializador -> 0, `static int x = 5`
//      -> 5, lista inicializada -> clon fresco vacío, evento ->
//      null). No se re-ejecuta el .cctor: en .NET Core invocarlo
//      por reflexión con el tipo ya inicializado es un no-op
//      (verificado en CI 51620469495: default + .cctor dejaba la
//      lista a null), así que el mecanismo real es el snapshot.
//   3. Los `static readonly` no se pueden reescribir por
//      reflexión; su valor es el de nacimiento por construcción
//      y, si es una colección mutable, se restaura su contenido.
//   4. Deduplicar entradas exactas (mismo destino+método) en los
//      delegados estáticos del proyecto y de la fachada, por si
//      una suscripción de Awake corrió dos veces en el mismo Play.
//
// Deudas declaradas (sin contrato a medias):
//   - El snapshot se captura en el primer reset (antes del primer
//     Play): un estático mutado en Edit por ExecuteAlways se
//     captura con ese valor, no con su inicializador como en
//     Unity. Capturar al cargar el ensamblado forzaría todos los
//     .cctor en ese momento, peor.
//   - Los efectos laterales del cuerpo de un .cctor explícito
//     (suscribirse a algo) no se re-ejecutan: el runtime lo corre
//     una sola vez por proceso. Los inicializadores de campo sí
//     se restauran desde el snapshot.
//   - Objetos de referencia que no son colección/array/ICloneable
//     se clonan superficialmente (MemberwiseClone): mutar su
//     interior durante Play puede sobrevivir al reset.
//   - Tipos genéricos abiertos: sus instanciaciones cerradas no se
//     enumeran y sus estáticos no se reinician.
//   - Eventos de fachada con add/remove propios (sin campo de
//     respaldo) no se pueden limpiar por reflexión.
//   - Los estáticos de la propia fachada persisten (es el motor,
//     no código de usuario); solo se limpian sus suscriptores del
//     proyecto.
//   - Al salir de Play no se re-ejecutan [InitializeOnLoad] de
//     editor (Unity sí recarga el dominio entero); los ganchos
//     [RuntimeInitializeOnLoadMethod] sí repiten en cada Play por
//     la vía existente.
//   - Un proyecto recargado (DLL recompilado) es un ensamblado
//     nuevo con tipos nuevos: su snapshot se captura en su primer
//     reset; los snapshots del ensamblado viejo quedan en memoria
//     del proceso (sin descarga posible, PS-7).

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;

namespace GlassEngine.Core.Hosting;

internal static class ResetEstaticosUsuario
{
    internal readonly record struct Resultado(
        int Tipos, int Campos, int Snapshots, int Fallos, int SuscriptoresLimpiados);

    private const BindingFlags FlagsEstaticos =
        BindingFlags.Static | BindingFlags.Public
        | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;

    /// <summary>
    /// Reinicia los estáticos del ensamblado del proyecto y limpia
    /// sus suscriptores en la fachada. Sin proyecto cargado no hay
    /// nada que reiniciar (resultado a cero, no un falso éxito).
    /// </summary>
    public static Resultado Reiniciar(
        Assembly? proyecto, Assembly fachada, Action<int, string> log)
    {
        if (proyecto is null)
            return new Resultado(0, 0, 0, 0, 0);
        int limpiados = LimpiarSuscriptoresFachada(proyecto, fachada, log);
        Resultado r = ReiniciarTipos(TiposDe(proyecto), log);
        DeduplicarDelegadosEstaticos(TiposDe(proyecto), log);
        DeduplicarDelegadosEstaticos(TiposFachadaConDelegados(fachada), log);
        return r with { SuscriptoresLimpiados = limpiados };
    }

    // Snapshot de valores iniciales por campo, capturado en el
    // primer reset de cada tipo (antes del primer Play). Es el
    // mecanismo real de restauración: re-invocar el .cctor en
    // .NET Core con el tipo inicializado no hace nada.
    private static readonly Dictionary<FieldInfo, object?> Iniciales = new();
    private static readonly HashSet<Type> Capturados = new();

    // Cachés de reflexión por ensamblado/tipo: el reset corre en
    // cada Play y cada Stop, y re-enumerar los tipos del
    // ensamblado (con anidados) y los campos estáticos/delegado de
    // cada tipo en cada pasada era trabajo repetido O(tipos) con
    // constante alta dentro del destroy de Stop. Los ensamblados
    // no se descargan en este motor (ver cabecera), así que la
    // caché vive lo que el proceso; un proyecto recompilado es un
    // Assembly nuevo con su entrada propia.
    private static readonly Dictionary<Assembly, List<Type>> TiposCache = new();
    private static readonly Dictionary<Assembly, List<Type>> FachadaDelegadosCache = new();
    private static readonly Dictionary<Type, FieldInfo[]> CamposEstaticosCache = new();
    private static readonly Dictionary<Type, FieldInfo[]> CamposDelegadoCache = new();

    private static FieldInfo[] CamposEstaticosDe(Type tipo)
    {
        if (!CamposEstaticosCache.TryGetValue(tipo, out FieldInfo[]? campos))
        {
            campos = tipo.GetFields(FlagsEstaticos);
            CamposEstaticosCache[tipo] = campos;
        }
        return campos;
    }

    private static int CapturarIniciales(
        IReadOnlyList<Type> tipos, Action<int, string> log)
    {
        int fallos = 0;
        foreach (Type tipo in tipos)
        {
            if (tipo.ContainsGenericParameters || tipo.IsEnum)
                continue;
            if (Capturados.Contains(tipo))
                continue;
            bool completo = true;
            foreach (FieldInfo campo in CamposEstaticosDe(tipo))
            {
                if (campo.IsLiteral || Iniciales.ContainsKey(campo))
                    continue;
                try
                {
                    // GetValue dispara el .cctor si aún no corrió:
                    // el valor leído es el del inicializador.
                    Iniciales[campo] = Clonar(campo.GetValue(null));
                }
                catch (Exception ex)
                {
                    // No se marca capturado: el siguiente reset
                    // reintenta y el fallo cuenta en Resultado.
                    completo = false;
                    fallos++;
                    log(4, $"DomainReload: no se pudo capturar el inicial de '{tipo.FullName}.{campo.Name}': {ex.GetType().Name}: {ex.Message}");
                }
            }
            if (completo)
                Capturados.Add(tipo);
        }
        return fallos;
    }

    /// <summary>
    /// Núcleo medible por la sonda: restaurar el snapshot inicial
    /// sobre una lista explícita de tipos (el ensamblado del
    /// proyecto en producción, el tipo sonda en DomainReloadProbe).
    /// </summary>
    public static Resultado ReiniciarTipos(
        IReadOnlyList<Type> tipos, Action<int, string> log)
    {
        int fallos = CapturarIniciales(tipos, log);
        int campos = 0, tocados = 0, snapshots = 0;
        foreach (Type tipo in tipos)
        {
            if (tipo.ContainsGenericParameters || tipo.IsEnum)
                continue;
            tocados++;
            bool snapshotAplicado = false;
            foreach (FieldInfo campo in CamposEstaticosDe(tipo))
            {
                if (campo.IsLiteral)
                    continue; // const: no hay estado que reiniciar
                try
                {
                    if (!Iniciales.TryGetValue(campo, out object? inicial))
                    {
                        // Sin snapshot (captura fallida) no se pisa
                        // el campo con un default inventado.
                        fallos++;
                        continue;
                    }
                    if (campo.IsInitOnly)
                    {
                        // static readonly: no reescribible; su valor
                        // es el de nacimiento. Si es colección
                        // mutable, se restaura el contenido.
                        RestaurarContenido(campo.GetValue(null), inicial);
                    }
                    else
                    {
                        // Clon fresco en cada reset: el Play nuevo
                        // no comparte la lista/objeto del snapshot
                        // ni el del Play anterior.
                        campo.SetValue(null, Clonar(inicial));
                    }
                    campos++;
                    snapshotAplicado = true;
                }
                catch (Exception ex)
                {
                    fallos++;
                    log(4, $"DomainReload: no se pudo restaurar '{tipo.FullName}.{campo.Name}': {ex.GetType().Name}: {ex.Message}");
                }
            }
            if (snapshotAplicado)
                snapshots++;
        }
        // Snapshots aplicados: tipos con al menos un campo
        // restaurado desde su inicial capturado en este reset
        // (el .cctor no se re-invoca: en .NET Core sería no-op).
        return new Resultado(tocados, campos, snapshots, fallos, 0);
    }

    private static object? Clonar(object? valor)
    {
        if (valor is null)
            return null;
        Type tipo = valor.GetType();
        if (tipo.IsValueType || valor is string or Delegate or Type)
            return valor;
        // Referencias a objetos del motor/escena: se restauran tal
        // cual (en Unity serían fake-null tras el reload; aquí la
        // identidad la gobierna la generación de escena).
        if (valor is UnityEngine.Object)
            return valor;
        if (valor is Array array)
            return array.Clone();
        if (valor is IDictionary diccionario)
        {
            IDictionary? copiaDict = null;
            try { copiaDict = Activator.CreateInstance(tipo) as IDictionary; }
            catch { /* sin ctor sin parámetros: cae a MemberwiseClone */ }
            if (copiaDict is not null)
            {
                foreach (DictionaryEntry entrada in diccionario)
                    copiaDict[entrada.Key] = entrada.Value;
                return copiaDict;
            }
        }
        if (valor is IEnumerable enumerable)
        {
            object? copia = null;
            try { copia = Activator.CreateInstance(tipo); }
            catch { /* sin ctor sin parámetros: cae a MemberwiseClone */ }
            if (copia is not null)
            {
                MethodInfo? agregar = MetodoUnParametro(tipo, "Add")
                    ?? MetodoUnParametro(tipo, "AddLast")
                    ?? MetodoUnParametro(tipo, "Enqueue")
                    ?? MetodoUnParametro(tipo, "Push");
                if (agregar is not null)
                {
                    var items = new List<object?>();
                    foreach (object? item in enumerable)
                        items.Add(item);
                    // Stack enumera LIFO: reinsertar al revés para
                    // que el clon conserve el orden original.
                    if (agregar.Name == "Push")
                        items.Reverse();
                    foreach (object? item in items)
                        agregar.Invoke(copia, new[] { item });
                    return copia;
                }
            }
        }
        if (valor is ICloneable clonable)
            return clonable.Clone();
        try
        {
            MethodInfo? memberwise = typeof(object).GetMethod(
                "MemberwiseClone",
                BindingFlags.Instance | BindingFlags.NonPublic);
            return memberwise?.Invoke(valor, null) ?? valor;
        }
        catch
        {
            return valor;
        }
    }

    private static MethodInfo? MetodoUnParametro(Type tipo, string nombre)
    {
        foreach (MethodInfo metodo in tipo.GetMethods(
                     BindingFlags.Instance | BindingFlags.Public))
        {
            if (metodo.Name == nombre
                && metodo.GetParameters().Length == 1
                && !metodo.ContainsGenericParameters)
                return metodo;
        }
        return null;
    }

    private static void RestaurarContenido(object? actual, object? inicial)
    {
        if (actual is null || inicial is null)
            return;
        if (ReferenceEquals(actual, inicial))
            return; // nunca vaciar el propio snapshot
        if (actual is Array arrayActual && inicial is Array arrayInicial)
        {
            // readonly T[]: no Clear (IList fijo lanza); copiar
            // elemento a elemento sobre el mismo array.
            int n = Math.Min(arrayActual.Length, arrayInicial.Length);
            Array.Copy(arrayInicial, arrayActual, n);
            return;
        }
        if (actual is IDictionary dictActual && inicial is IDictionary dictInicial)
        {
            if (dictActual.IsReadOnly)
                return;
            dictActual.Clear();
            foreach (DictionaryEntry entrada in dictInicial)
                dictActual[entrada.Key] = entrada.Value;
            return;
        }
        if (actual is IList listaActual && inicial is IEnumerable enumerableLista)
        {
            if (listaActual.IsReadOnly || listaActual.IsFixedSize)
                return;
            listaActual.Clear();
            foreach (object? item in enumerableLista)
                listaActual.Add(item);
            return;
        }
        if (actual is IEnumerable && inicial is IEnumerable enumerable)
        {
            // HashSet/Queue/Stack/LinkedList readonly: Clear +
            // reinserción por el método propio de la colección.
            Type tipo = actual.GetType();
            MethodInfo? limpiar = tipo.GetMethod(
                "Clear", BindingFlags.Instance | BindingFlags.Public,
                null, Type.EmptyTypes, null);
            MethodInfo? agregar = MetodoUnParametro(tipo, "Add")
                ?? MetodoUnParametro(tipo, "AddLast")
                ?? MetodoUnParametro(tipo, "Enqueue")
                ?? MetodoUnParametro(tipo, "Push");
            if (limpiar is null || agregar is null)
                return;
            var items = new List<object?>();
            foreach (object? item in enumerable)
                items.Add(item);
            if (agregar.Name == "Push")
                items.Reverse();
            limpiar.Invoke(actual, null);
            foreach (object? item in items)
                agregar.Invoke(actual, new[] { item });
        }
    }

    /// <summary>Tipos de un ensamblado incluidos anidados; los no
    /// cargables se saltan sin tumbar el reset entero.</summary>
    public static List<Type> TiposDe(Assembly assembly)
    {
        if (TiposCache.TryGetValue(assembly, out List<Type>? cacheados))
            return cacheados;
        Type[] raices;
        try
        {
            raices = assembly.GetTypes();
        }
        catch (ReflectionTypeLoadException ex)
        {
            var parcial = new List<Type>();
            foreach (Type? t in ex.Types)
            {
                if (t is not null)
                    parcial.Add(t);
            }
            raices = parcial.ToArray();
        }
        var todos = new List<Type>();
        var pila = new Stack<Type>(raices);
        while (pila.Count > 0)
        {
            Type tipo = pila.Pop();
            todos.Add(tipo);
            foreach (Type anidado in tipo.GetNestedTypes(
                         BindingFlags.Public | BindingFlags.NonPublic))
                pila.Push(anidado);
        }
        TiposCache[assembly] = todos;
        return todos;
    }

    // Tipos de la fachada cuya superficie estática puede recibir
    // suscriptores de usuario: la API UnityEngine* (eventos y
    // campos delegado). RuntimeBridge/Hosting son el motor: sus
    // delegados son callbacks nativos y no se tocan.
    private static List<Type> TiposFachadaConDelegados(Assembly fachada)
    {
        if (FachadaDelegadosCache.TryGetValue(fachada, out List<Type>? cacheados))
            return cacheados;
        var lista = new List<Type>();
        foreach (Type tipo in TiposDe(fachada))
        {
            string ns = tipo.Namespace ?? string.Empty;
            if (ns == "UnityEngine" || ns.StartsWith("UnityEngine.", StringComparison.Ordinal))
                lista.Add(tipo);
        }
        FachadaDelegadosCache[fachada] = lista;
        return lista;
    }

    private static FieldInfo[] CamposDelegadoEstaticos(Type tipo)
    {
        if (CamposDelegadoCache.TryGetValue(tipo, out FieldInfo[]? cacheados))
            return cacheados;
        var lista = new List<FieldInfo>();
        if (!tipo.ContainsGenericParameters)
        {
            foreach (FieldInfo campo in CamposEstaticosDe(tipo))
            {
                // Un delegado static readonly (ExecuteEvents.*Handler)
                // no puede recibir suscriptores: += sobre readonly es
                // ilegal fuera del .cctor. Y reescribirlo por reflexión
                // lanza FieldAccessException en .NET Core.
                if (campo.IsInitOnly || campo.IsLiteral)
                    continue;
                if (typeof(Delegate).IsAssignableFrom(campo.FieldType))
                    lista.Add(campo);
            }
        }
        FieldInfo[] resultado = lista.ToArray();
        CamposDelegadoCache[tipo] = resultado;
        return resultado;
    }

    private static bool EsDelProyecto(Delegate entrada, Assembly proyecto)
    {
        if (entrada.Method.DeclaringType?.Assembly == proyecto)
            return true;
        return entrada.Target is not null
            && entrada.Target.GetType().Assembly == proyecto;
    }

    /// <summary>
    /// Quita de los delegados estáticos de la fachada (UnityEngine*)
    /// las entradas suscritas desde el proyecto. Devuelve cuántas
    /// entradas se quitaron.
    /// </summary>
    public static int LimpiarSuscriptoresFachada(
        Assembly proyecto, Assembly fachada, Action<int, string> log)
    {
        int quitados = 0;
        foreach (Type tipo in TiposFachadaConDelegados(fachada))
        {
            foreach (FieldInfo campo in CamposDelegadoEstaticos(tipo))
            {
                try
                {
                    if (campo.GetValue(null) is not Delegate actual)
                        continue;
                    Delegate? filtrado = null;
                    int quitadosEnCampo = 0;
                    foreach (Delegate entrada in actual.GetInvocationList())
                    {
                        if (EsDelProyecto(entrada, proyecto))
                        {
                            quitados++;
                            quitadosEnCampo++;
                            continue;
                        }
                        filtrado = filtrado is null
                            ? entrada
                            : Delegate.Combine(filtrado, entrada);
                    }
                    // Solo reescribir si de verdad se quitó algo: la
                    // lista reconstruida nunca es ReferenceEquals
                    // aunque sea idéntica en contenido.
                    if (quitadosEnCampo > 0)
                        campo.SetValue(null, filtrado);
                }
                catch (Exception ex)
                {
                    log(4, $"DomainReload: no se pudo limpiar suscriptores de '{tipo.FullName}.{campo.Name}': {ex.GetType().Name}: {ex.Message}");
                }
            }
        }
        return quitados;
    }

    private static void DeduplicarDelegadosEstaticos(
        IReadOnlyList<Type> tipos, Action<int, string> log)
    {
        foreach (Type tipo in tipos)
        {
            foreach (FieldInfo campo in CamposDelegadoEstaticos(tipo))
            {
                try
                {
                    if (campo.GetValue(null) is not Delegate actual)
                        continue;
                    Delegate? limpio = null;
                    var vistos = new HashSet<(object?, MethodInfo)>();
                    bool cambio = false;
                    foreach (Delegate entrada in actual.GetInvocationList())
                    {
                        if (!vistos.Add((entrada.Target, entrada.Method)))
                        {
                            cambio = true;
                            continue;
                        }
                        limpio = limpio is null
                            ? entrada
                            : Delegate.Combine(limpio, entrada);
                    }
                    if (cambio)
                        campo.SetValue(null, limpio);
                }
                catch (Exception ex)
                {
                    log(4, $"DomainReload: no se pudo deduplicar '{tipo.FullName}.{campo.Name}': {ex.GetType().Name}: {ex.Message}");
                }
            }
        }
    }
}
