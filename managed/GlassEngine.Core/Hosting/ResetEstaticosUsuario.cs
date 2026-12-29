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
//   - (.149) El snapshot y la restauración clonan en profundidad
//     el grafo inicial de objetos de usuario (campos de instancia,
//     elementos/claves/valores de colecciones, arrays y structs
//     con referencias), con mapa de identidad por pasada: una
//     instancia compartida entre dos estáticos sigue compartida y
//     un grafo cíclico se clona sin recursión infinita. Mutar el
//     interior en Play no sobrevive ni contamina el snapshot.
//     Quedan superficiales, declarados: objetos de framework
//     (System.*/Microsoft.* que no son colección/diccionario/
//     array, p. ej. StringBuilder o Random: su interior es estado
//     del runtime, no del inicializador de usuario), referencias
//     UnityEngine.Object (identidad de escena), delegados, y el
//     interior a más de 128 niveles (ahí se entrega copia
//     superficial aislada, nunca la instancia del snapshot).
//     Un campo no reescribible o una colección de solo lectura
//     cuenta como fallo medido en Resultado, no pasa en silencio.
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
    private static readonly Dictionary<Type, FieldInfo[]> CamposInstanciaCache = new();
    private static readonly Dictionary<Type, bool> TieneReferenciasCache = new();

    // Fallos de clon/restauración en sitio de la pasada en curso
    // (campo no reescribible, colección de solo lectura...): se
    // suman a Resultado.Fallos, nunca quedan en silencio.
    private static int FallosClon;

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
        // Un solo mapa de identidad para toda la captura: si dos
        // estáticos comparten instancia al nacer, el snapshot
        // también la comparte (como el inicializador en un dominio
        // fresco).
        var mapa = new Dictionary<object, object>(
            ReferenceEqualityComparer.Instance);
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
                    Iniciales[campo] = ClonarProfundo(campo.GetValue(null), mapa, 0);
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
        int fallosClonAntes = FallosClon;
        int fallos = CapturarIniciales(tipos, log);
        int campos = 0, tocados = 0, snapshots = 0;
        // Mapa de identidad de la restauración: compartidos y
        // ciclos del snapshot se reproducen en el grafo nuevo, y
        // ningún clon comparte interior con el snapshot.
        var mapa = new Dictionary<object, object>(
            ReferenceEqualityComparer.Instance);
        var restaurados = new Dictionary<object, object>(
            ReferenceEqualityComparer.Instance);
        // Pre-registro de identidad readonly de TODOS los tipos:
        // un readonly A que referencia a otro readonly B (o ciclo
        // de dos nodos) debe resolver a la instancia viva de B,
        // no a un clon creado antes de visitar B.
        foreach (Type tipo in tipos)
        {
            if (tipo.ContainsGenericParameters || tipo.IsEnum)
                continue;
            foreach (FieldInfo campo in CamposEstaticosDe(tipo))
            {
                if (!campo.IsInitOnly || campo.IsLiteral)
                    continue;
                if (!Iniciales.TryGetValue(campo, out object? inicialRo)
                    || inicialRo is null
                    || inicialRo.GetType().IsValueType)
                    continue;
                object? actualRo = campo.GetValue(null);
                if (actualRo is not null
                    && !ReferenceEquals(actualRo, inicialRo)
                    && !mapa.ContainsKey(inicialRo))
                    mapa[inicialRo] = actualRo;
            }
        }
        foreach (Type tipo in tipos)
        {
            if (tipo.ContainsGenericParameters || tipo.IsEnum)
                continue;
            tocados++;
            bool snapshotAplicado = false;
            // Readonly primero: su identidad viva queda registrada
            // en el mapa y un estático mutable que compartía
            // instancia al nacer resuelve a esa misma instancia.
            var camposOrdenados = new List<FieldInfo>(CamposEstaticosDe(tipo));
            camposOrdenados.Sort((x, y) =>
                y.IsInitOnly.CompareTo(x.IsInitOnly));
            foreach (FieldInfo campo in camposOrdenados)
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
                        // es el de nacimiento. Se restaura su
                        // interior en sitio (colección, array u
                        // objeto de usuario) desde el snapshot, con
                        // elementos clonados en profundidad.
                        object? actualReadonly = campo.GetValue(null);
                        if (actualReadonly is not null
                            && actualReadonly.GetType().IsValueType
                            && inicial is not null)
                        {
                            // static readonly struct: el campo no se
                            // puede reescribir ni la caja devuelta
                            // por GetValue es el campo, pero los
                            // objetos que el struct referencia sí
                            // son los vivos: se restaura su interior.
                            RestaurarInteriorStruct(
                                actualReadonly, inicial, mapa, restaurados, 0);
                        }
                        else
                        {
                            RestaurarEnSitio(
                                actualReadonly, inicial, mapa, restaurados, 0);
                        }
                    }
                    else
                    {
                        // Clon profundo fresco en cada reset: el Play
                        // nuevo no comparte interior con el snapshot
                        // ni con el Play anterior.
                        campo.SetValue(null, ClonarProfundo(inicial, mapa, 0));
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
        fallos += FallosClon - fallosClonAntes;
        return new Resultado(tocados, campos, snapshots, fallos, 0);
    }

    private const int ProfundidadMaximaClon = 128;

    private static bool EsFramework(Type tipo)
    {
        string ns = tipo.Namespace ?? string.Empty;
        return ns == "System" || ns.StartsWith("System.", StringComparison.Ordinal)
            || ns == "Microsoft" || ns.StartsWith("Microsoft.", StringComparison.Ordinal);
    }

    private static FieldInfo[] CamposInstancia(Type tipo)
    {
        if (CamposInstanciaCache.TryGetValue(tipo, out FieldInfo[]? cacheados))
            return cacheados;
        var lista = new List<FieldInfo>();
        for (Type? t = tipo; t is not null && t != typeof(object); t = t.BaseType)
        {
            lista.AddRange(t.GetFields(
                BindingFlags.Instance | BindingFlags.Public
                | BindingFlags.NonPublic | BindingFlags.DeclaredOnly));
        }
        FieldInfo[] resultado = lista.ToArray();
        CamposInstanciaCache[tipo] = resultado;
        return resultado;
    }

    // ¿El tipo (struct) contiene referencias, también a través de
    // structs anidados y Nullable<T>? Mirar solo el campo directo
    // dejaba compartido el interior de Outer{Inner{List}}.
    private static bool TieneReferencias(Type tipo)
    {
        if (!tipo.IsValueType)
            return true;
        if (TieneReferenciasCache.TryGetValue(tipo, out bool cacheado))
            return cacheado;
        // Marca previa contra structs recursivos vía genéricos.
        TieneReferenciasCache[tipo] = false;
        bool resultado = false;
        foreach (FieldInfo campo in CamposInstancia(tipo))
        {
            if (TieneReferencias(campo.FieldType))
            {
                resultado = true;
                break;
            }
        }
        TieneReferenciasCache[tipo] = resultado;
        return resultado;
    }

    /// <summary>
    /// Clon profundo del grafo inicial (.149): objetos de usuario
    /// por sus campos de instancia, colecciones/diccionarios/arrays
    /// por sus elementos (claves y valores), structs con referencias
    /// por sus campos. El mapa de identidad de la pasada conserva
    /// instancias compartidas y corta ciclos. Superficial declarado:
    /// framework no colección, UnityEngine.Object, delegados y más
    /// de 128 niveles.
    /// </summary>
    private static object? ClonarProfundo(
        object? valor, Dictionary<object, object> mapa, int profundidad)
    {
        if (valor is null)
            return null;
        Type tipo = valor.GetType();
        if (valor is string or Delegate or Type)
            return valor;
        // Referencias a objetos del motor/escena: identidad de
        // escena, no estado de usuario.
        if (valor is UnityEngine.Object)
            return valor;
        if (tipo.IsValueType)
        {
            // Struct con referencias dentro: la copia por valor
            // compartiría la lista/objeto interior con el snapshot.
            if (!TieneReferencias(tipo))
                return valor;
            // Caja compartida/cíclica: misma caja, mismo clon.
            if (mapa.TryGetValue(valor, out object? cajaYaClonada))
                return cajaYaClonada;
            if (profundidad >= ProfundidadMaximaClon)
            {
                FallosClon++;
                object cajaSuperficial = CopiaSuperficial(valor);
                mapa[valor] = cajaSuperficial;
                return cajaSuperficial;
            }
            // Caja NUEVA: `object caja = valor` aliasa la caja ya
            // existente si el estático/elemento es object/interfaz,
            // y SetValue mutaría el snapshot en sitio.
            object caja = CopiaSuperficial(valor);
            mapa[valor] = caja;
            foreach (FieldInfo campo in CamposInstancia(tipo))
            {
                if (campo.IsLiteral)
                    continue;
                try
                {
                    campo.SetValue(caja,
                        ClonarProfundo(campo.GetValue(caja), mapa, profundidad + 1));
                }
                catch { FallosClon++; /* no reescribible: contado */ }
            }
            return caja;
        }
        if (mapa.TryGetValue(valor, out object? yaClonado))
            return yaClonado;
        if (profundidad >= ProfundidadMaximaClon)
        {
            // Nunca la instancia del snapshot: copia superficial
            // aislada y fallo contado (interior >128 declarado).
            FallosClon++;
            object superficial = CopiaSuperficial(valor);
            mapa[valor] = superficial;
            return superficial;
        }
        if (valor is Array array)
        {
            var longitudes = new int[array.Rank];
            var limites = new int[array.Rank];
            for (int d = 0; d < array.Rank; d++)
            {
                longitudes[d] = array.GetLength(d);
                limites[d] = array.GetLowerBound(d);
            }
            Array copiaArray = Array.CreateInstance(
                tipo.GetElementType()!, longitudes, limites);
            mapa[valor] = copiaArray;
            var indices = new int[array.Rank];
            void CopiarDimension(int dimension)
            {
                if (dimension == array.Rank)
                {
                    copiaArray.SetValue(
                        ClonarProfundo(array.GetValue(indices), mapa, profundidad + 1),
                        indices);
                    return;
                }
                for (int i = 0; i < longitudes[dimension]; i++)
                {
                    indices[dimension] = limites[dimension] + i;
                    CopiarDimension(dimension + 1);
                }
            }
            CopiarDimension(0);
            return copiaArray;
        }
        if (valor is IDictionary diccionario)
        {
            IDictionary? copiaDict = null;
            try
            {
                // Conservar el IEqualityComparer original (p. ej.
                // StringComparer.OrdinalIgnoreCase): recrear con el
                // comparador por defecto cambia la semántica.
                object? comparador = ClonarComparador(
                    tipo.GetProperty("Comparer")?.GetValue(valor),
                    mapa, profundidad);
                copiaDict = comparador is not null
                    ? Activator.CreateInstance(tipo, comparador) as IDictionary
                    : Activator.CreateInstance(tipo) as IDictionary;
            }
            catch { /* sin ctor usable: cae a campos/Memberwise */ }
            if (copiaDict is not null)
            {
                mapa[valor] = copiaDict;
                foreach (DictionaryEntry entrada in diccionario)
                {
                    object? clave = ClonarProfundo(entrada.Key, mapa, profundidad + 1);
                    if (clave is not null)
                        copiaDict[clave] =
                            ClonarProfundo(entrada.Value, mapa, profundidad + 1);
                }
                return copiaDict;
            }
        }
        if (valor is IEnumerable enumerable)
        {
            object? copia = null;
            try
            {
                object? comparador = ClonarComparador(
                    tipo.GetProperty("Comparer")?.GetValue(valor),
                    mapa, profundidad);
                copia = comparador is not null
                    ? Activator.CreateInstance(tipo, comparador)
                    : Activator.CreateInstance(tipo);
            }
            catch { /* sin ctor usable: cae a campos/Memberwise */ }
            if (copia is not null)
            {
                MethodInfo? agregar = MetodoAgregar(tipo);
                if (agregar is not null)
                {
                    mapa[valor] = copia;
                    var items = new List<object?>();
                    foreach (object? item in enumerable)
                        items.Add(item);
                    // Stack enumera LIFO: reinsertar al revés para
                    // que el clon conserve el orden original.
                    if (agregar.Name == "Push")
                        items.Reverse();
                    foreach (object? item in items)
                        agregar.Invoke(copia, new[]
                        {
                            ClonarProfundo(item, mapa, profundidad + 1),
                        });
                    return copia;
                }
            }
        }
        if (EsFramework(tipo))
        {
            // Contenedores de framework con elementos de usuario:
            // se reconstruyen con elementos clonados, no se comparte
            // la instancia (Tuple, ReadOnlyCollection sobre lista).
            object? reconstruido = ReconstruirContenedorFramework(
                valor, tipo, mapa, profundidad);
            if (reconstruido is not null)
            {
                mapa[valor] = reconstruido;
                return reconstruido;
            }
            // Interior del runtime (StringBuilder, Random...): no es
            // el inicializador de usuario; clon superficial como
            // antes, declarado en la cabecera.
            if (valor is ICloneable clonableFramework)
            {
                try
                {
                    object clonFramework = clonableFramework.Clone();
                    if (!ReferenceEquals(clonFramework, valor))
                    {
                        mapa[valor] = clonFramework;
                        return clonFramework;
                    }
                }
                catch { FallosClon++; }
            }
            // Nunca la instancia original compartida con el
            // snapshot: copia superficial aislada (interior de
            // runtime declarado en la cabecera).
            object superficialFramework = CopiaSuperficial(valor);
            mapa[valor] = superficialFramework;
            return superficialFramework;
        }
        // Objeto de usuario: MemberwiseClone como base y cada campo
        // de instancia sustituido por su clon profundo.
        object? copiaObjeto;
        try
        {
            // ICloneable de usuario como base (invariantes propios,
            // comportamiento previo a .149) y encima clon profundo
            // campo a campo; si no, MemberwiseClone.
            copiaObjeto = valor is ICloneable clonableUsuario
                ? clonableUsuario.Clone()
                : CopiaSuperficial(valor);
            if (copiaObjeto is null || copiaObjeto.GetType() != tipo
                || ReferenceEquals(copiaObjeto, valor))
                copiaObjeto = CopiaSuperficial(valor);
        }
        catch
        {
            FallosClon++;
            copiaObjeto = CopiaSuperficial(valor);
        }
        if (copiaObjeto is null || ReferenceEquals(copiaObjeto, valor))
        {
            FallosClon++;
            copiaObjeto = CopiaSuperficial(valor);
            if (ReferenceEquals(copiaObjeto, valor))
                return valor;
        }
        mapa[valor] = copiaObjeto;
        foreach (FieldInfo campo in CamposInstancia(tipo))
        {
            if (campo.IsLiteral)
                continue;
            try
            {
                campo.SetValue(copiaObjeto,
                    ClonarProfundo(campo.GetValue(valor), mapa, profundidad + 1));
            }
            catch
            {
                // Campo no reescribible: si su interior es objeto se
                // restaura en sitio desde el original; si ni eso,
                // fallo contado, nunca silencio.
                object? interiorOriginal = campo.GetValue(valor);
                object? interiorCopia = campo.GetValue(copiaObjeto);
                if (interiorOriginal is not null
                    && interiorCopia is not null
                    && !ReferenceEquals(interiorOriginal, interiorCopia))
                {
                    RestaurarEnSitio(interiorCopia, interiorOriginal,
                        mapa, new Dictionary<object, object>(
                            ReferenceEqualityComparer.Instance),
                        profundidad + 1);
                }
                else if (interiorOriginal is not null
                    && !interiorOriginal.GetType().IsValueType
                    && interiorOriginal is not string)
                {
                    FallosClon++;
                }
            }
        }
        return copiaObjeto;
    }

    // Comparador de Dictionary/HashSet: singleton de framework se
    // comparte; comparador de usuario se clona en profundidad para
    // no compartir estado mutable con el snapshot.
    private static object? ClonarComparador(
        object? comparador, Dictionary<object, object> mapa,
        int profundidad)
    {
        if (comparador is null || EsFramework(comparador.GetType()))
            return comparador;
        return ClonarProfundo(comparador, mapa, profundidad + 1);
    }

    // Copia superficial aislada (MemberwiseClone): para la caja
    // nueva de un struct y para el límite de profundidad.
    private static object CopiaSuperficial(object valor)
    {
        if (valor is Array array)
            return array.Clone();
        MethodInfo? memberwise = typeof(object).GetMethod(
            "MemberwiseClone",
            BindingFlags.Instance | BindingFlags.NonPublic);
        return memberwise?.Invoke(valor, null) ?? valor;
    }

    // Método de inserción de una colección. LinkedList<T> tiene
    // AddLast(T) y AddLast(LinkedListNode<T>): hay que elegir el
    // del elemento, no el primero que devuelva reflexión.
    private static MethodInfo? MetodoAgregar(Type tipo)
    {
        Type? elemento = tipo.IsGenericType
            && tipo.GetGenericArguments().Length >= 1
            ? tipo.GetGenericArguments()[0]
            : null;
        MethodInfo? respaldo = null;
        foreach (string nombre in new[] { "Add", "AddLast", "Enqueue", "Push" })
        {
            foreach (MethodInfo metodo in tipo.GetMethods(
                         BindingFlags.Instance | BindingFlags.Public))
            {
                if (metodo.Name != nombre
                    || metodo.GetParameters().Length != 1
                    || metodo.ContainsGenericParameters)
                    continue;
                Type param = metodo.GetParameters()[0].ParameterType;
                if (elemento is not null && param == elemento)
                    return metodo;
                // AddLast(LinkedListNode<T>) no sirve para elementos.
                if (param.IsGenericType
                    && param.GetGenericTypeDefinition().Name
                        .StartsWith("LinkedListNode", StringComparison.Ordinal))
                    continue;
                respaldo ??= metodo;
            }
            if (respaldo is not null)
                return respaldo;
        }
        return null;
    }

    // Tuple<...>/ReadOnlyCollection<T>: contenedores de framework
    // sin Add ni ctor vacío; se reconstruyen con elementos clonados.
    private static object? ReconstruirContenedorFramework(
        object valor, Type tipo, Dictionary<object, object> mapa,
        int profundidad)
    {
        try
        {
            if (tipo.IsGenericType
                && tipo.GetGenericTypeDefinition().FullName is { } def
                && def.StartsWith("System.Tuple`", StringComparison.Ordinal))
            {
                var items = new List<object?>();
                int aridad = tipo.GetGenericArguments().Length;
                for (int i = 1; i <= Math.Min(aridad, 7); i++)
                {
                    PropertyInfo? prop = tipo.GetProperty($"Item{i}");
                    items.Add(ClonarProfundo(
                        prop?.GetValue(valor), mapa, profundidad + 1));
                }
                if (aridad == 8)
                {
                    // Tuple de 8: el octavo viaja en Rest (Tuple).
                    PropertyInfo? rest = tipo.GetProperty("Rest");
                    items.Add(ClonarProfundo(
                        rest?.GetValue(valor), mapa, profundidad + 1));
                }
                object? tupla = Activator.CreateInstance(
                    tipo, items.ToArray());
                if (tupla is not null)
                    mapa[valor] = tupla;
                return tupla;
            }
            if (valor is IDictionary diccionarioRo
                && tipo.IsGenericType
                && tipo.GetGenericArguments().Length == 2)
            {
                // ReadOnlyDictionary<K,V>: ctor(IDictionary<K,V>)
                // sobre diccionario nuevo registrado antes de llenar.
                Type dictTipo = typeof(Dictionary<,>).MakeGenericType(
                    tipo.GetGenericArguments());
                var dict = (IDictionary)Activator.CreateInstance(dictTipo)!;
                foreach (ConstructorInfo ctor in tipo.GetConstructors())
                {
                    ParameterInfo[] ps = ctor.GetParameters();
                    if (ps.Length == 1
                        && ps[0].ParameterType.IsAssignableFrom(dictTipo))
                    {
                        object envoltorio =
                            ctor.Invoke(new object[] { dict });
                        mapa[valor] = envoltorio;
                        foreach (DictionaryEntry entrada in diccionarioRo)
                        {
                            object? clave = ClonarProfundo(
                                entrada.Key, mapa, profundidad + 1);
                            if (clave is not null)
                                dict[clave] = ClonarProfundo(
                                    entrada.Value, mapa, profundidad + 1);
                        }
                        return envoltorio;
                    }
                }
            }
            if (valor is IEnumerable enumerable
                && tipo.IsGenericType
                && tipo.GetGenericArguments().Length == 1)
            {
                // ReadOnlyCollection<T> y similares: ctor(IList<T>)
                // sobre una lista nueva con elementos clonados.
                Type elemento = tipo.GetGenericArguments()[0];
                Type listaTipo = typeof(List<>).MakeGenericType(elemento);
                var lista = (IList)Activator.CreateInstance(listaTipo)!;
                foreach (ConstructorInfo ctor in tipo.GetConstructors())
                {
                    ParameterInfo[] ps = ctor.GetParameters();
                    if (ps.Length == 1
                        && ps[0].ParameterType.IsAssignableFrom(listaTipo))
                    {
                        // Registrar en el mapa ANTES de rellenar:
                        // un elemento que referencia la colección
                        // resuelve a este clon, no recursa a 128.
                        object envoltorio =
                            ctor.Invoke(new object[] { lista });
                        mapa[valor] = envoltorio;
                        foreach (object? item in enumerable)
                            lista.Add(ClonarProfundo(
                                item, mapa, profundidad + 1));
                        return envoltorio;
                    }
                }
            }
        }
        catch
        {
            FallosClon++;
        }
        return null;
    }

    // Interior de un struct readonly (estático o de instancia): el
    // struct no se reescribe, pero los objetos que referencia son
    // los vivos y se restauran en sitio desde el snapshot.
    private static void RestaurarInteriorStruct(
        object actual, object inicial,
        Dictionary<object, object> mapa,
        Dictionary<object, object> restaurados, int profundidad)
    {
        foreach (FieldInfo campo in CamposInstancia(actual.GetType()))
        {
            if (campo.IsLiteral)
                continue;
            object? valorActual = campo.GetValue(actual);
            object? valorInicial = campo.GetValue(inicial);
            if (valorActual is null || valorInicial is null)
                continue;
            if (valorActual.GetType().IsValueType)
            {
                if (TieneReferencias(valorActual.GetType()))
                    RestaurarInteriorStruct(valorActual, valorInicial,
                        mapa, restaurados, profundidad + 1);
                continue;
            }
            RestaurarEnSitio(valorActual, valorInicial,
                mapa, restaurados, profundidad + 1);
        }
    }

    // Interior de contenedor framework readonly (Tuple,
    // ReadOnlyCollection/Dictionary): campos objeto en sitio.
    private static bool RestaurarInteriorFramework(
        object actual, object inicial,
        Dictionary<object, object> mapa,
        Dictionary<object, object> restaurados, int profundidad)
    {
        string nombreTipo = actual.GetType().Name;
        if (!nombreTipo.StartsWith("Tuple`", StringComparison.Ordinal)
            && !nombreTipo.StartsWith("ReadOnly", StringComparison.Ordinal))
            return false;
        foreach (FieldInfo campo in CamposInstancia(actual.GetType()))
        {
            if (campo.IsLiteral)
                continue;
            object? valorActual = campo.GetValue(actual);
            object? valorInicial = campo.GetValue(inicial);
            if (valorActual is null || valorInicial is null
                || valorActual.GetType().IsValueType)
                continue;
            RestaurarEnSitio(valorActual, valorInicial,
                mapa, restaurados, profundidad + 1);
        }
        return true;
    }

    /// <summary>
    /// Restaura en sitio el interior de un static readonly desde el
    /// snapshot: array elemento a elemento, diccionario/lista/set
    /// limpiando y reinsertando clones profundos, objeto de usuario
    /// campo a campo. Nunca muta el snapshot: todo lo insertado es
    /// clon. `restaurados` corta ciclos y evita restaurar dos veces
    /// la misma instancia compartida.
    /// </summary>
    private static void RestaurarEnSitio(
        object? actual, object? inicial,
        Dictionary<object, object> mapa,
        Dictionary<object, object> restaurados, int profundidad)
    {
        if (actual is null || inicial is null)
            return;
        if (ReferenceEquals(actual, inicial))
            return; // nunca vaciar el propio snapshot
        if (actual.GetType().IsValueType || actual is string or Delegate)
            return;
        if (restaurados.ContainsKey(actual))
            return;
        restaurados[actual] = inicial;
        // Identidad readonly: todo clon que apunte al inicial debe
        // resolver a esta instancia viva (ciclo autorreferente y
        // compartido readonly<->mutable conservan identidad).
        if (!mapa.ContainsKey(inicial))
            mapa[inicial] = actual;
        if (profundidad >= ProfundidadMaximaClon)
        {
            FallosClon++;
            return;
        }
        if (actual is Array arrayActual && inicial is Array arrayInicial)
        {
            // readonly T[]: no Clear (IList fijo lanza); copiar
            // elemento a elemento sobre el mismo array, clonando,
            // respetando el límite inferior de cada uno.
            if (arrayActual.Rank != arrayInicial.Rank)
            {
                FallosClon++;
                return;
            }
            var indicesActual = new int[arrayActual.Rank];
            var indicesInicial = new int[arrayInicial.Rank];
            void CopiarDimension(int dimension)
            {
                if (dimension == arrayActual.Rank)
                {
                    arrayActual.SetValue(
                        ClonarProfundo(
                            arrayInicial.GetValue(indicesInicial),
                            mapa, profundidad + 1),
                        indicesActual);
                    return;
                }
                int n = Math.Min(
                    arrayActual.GetLength(dimension),
                    arrayInicial.GetLength(dimension));
                for (int i = 0; i < n; i++)
                {
                    indicesActual[dimension] =
                        arrayActual.GetLowerBound(dimension) + i;
                    indicesInicial[dimension] =
                        arrayInicial.GetLowerBound(dimension) + i;
                    CopiarDimension(dimension + 1);
                }
            }
            CopiarDimension(0);
            return;
        }
        if (actual is IDictionary dictActual && inicial is IDictionary dictInicial)
        {
            if (dictActual.IsReadOnly)
            {
                if (!RestaurarInteriorFramework(
                        actual, inicial, mapa, restaurados, profundidad))
                    FallosClon++;
                return;
            }
            dictActual.Clear();
            foreach (DictionaryEntry entrada in dictInicial)
            {
                object? clave = ClonarProfundo(entrada.Key, mapa, profundidad + 1);
                if (clave is not null)
                    dictActual[clave] =
                        ClonarProfundo(entrada.Value, mapa, profundidad + 1);
            }
            return;
        }
        if (actual is IList listaActual && inicial is IEnumerable enumerableLista)
        {
            if (listaActual.IsReadOnly || listaActual.IsFixedSize)
            {
                if (!RestaurarInteriorFramework(
                        actual, inicial, mapa, restaurados, profundidad))
                    FallosClon++;
                return;
            }
            listaActual.Clear();
            foreach (object? item in enumerableLista)
                listaActual.Add(ClonarProfundo(item, mapa, profundidad + 1));
            return;
        }
        if (actual is IEnumerable && inicial is IEnumerable enumerable)
        {
            // HashSet/Queue/Stack/LinkedList readonly: Clear +
            // reinserción por el método propio, con clones.
            Type tipo = actual.GetType();
            MethodInfo? limpiar = tipo.GetMethod(
                "Clear", BindingFlags.Instance | BindingFlags.Public,
                null, Type.EmptyTypes, null);
            MethodInfo? agregar = MetodoAgregar(tipo);
            // ICollection no genérica no expone IsReadOnly:
            // ICollection<T>.IsReadOnly por reflexión.
            if (tipo.GetProperty("IsReadOnly")?.GetValue(actual) is true)
            {
                FallosClon++;
                return;
            }
            if (limpiar is null || agregar is null)
            {
                FallosClon++;
                return;
            }
            var items = new List<object?>();
            foreach (object? item in enumerable)
                items.Add(item);
            if (agregar.Name == "Push")
                items.Reverse();
            limpiar.Invoke(actual, null);
            foreach (object? item in items)
                agregar.Invoke(actual, new[]
                {
                    ClonarProfundo(item, mapa, profundidad + 1),
                });
            return;
        }
        if (actual is UnityEngine.Object)
            return;
        if (EsFramework(actual.GetType()))
        {
            // Tuple/ReadOnlyCollection/ReadOnlyDictionary readonly:
            // el contenedor no se reescribe, pero sus elementos
            // objeto sí se restauran en sitio. Otros framework:
            // interior de runtime declarado, sin tocar.
            RestaurarInteriorFramework(
                actual, inicial, mapa, restaurados, profundidad);
            return;
        }
        // Objeto de usuario readonly: campo a campo desde el
        // snapshot. Un campo readonly de instancia con objeto
        // dentro se restaura en sitio recursivamente.
        foreach (FieldInfo campo in CamposInstancia(actual.GetType()))
        {
            if (campo.IsLiteral)
                continue;
            object? valorInicial = campo.GetValue(inicial);
            if (campo.IsInitOnly
                && valorInicial is not null
                && campo.GetValue(actual) is { } valorActual
                && !ReferenceEquals(valorActual, valorInicial))
            {
                if (valorActual.GetType().IsValueType)
                {
                    if (TieneReferencias(valorActual.GetType()))
                        RestaurarInteriorStruct(
                            valorActual, valorInicial,
                            mapa, restaurados, profundidad + 1);
                }
                else
                {
                    RestaurarEnSitio(
                        valorActual, valorInicial,
                        mapa, restaurados, profundidad + 1);
                }
                continue;
            }
            try
            {
                campo.SetValue(actual,
                    ClonarProfundo(valorInicial, mapa, profundidad + 1));
            }
            catch { FallosClon++; /* no reescribible: contado */ }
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
