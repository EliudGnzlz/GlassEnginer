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
//   2. Poner a default todos los campos estáticos de los tipos del
//      proyecto (contador sin inicializador -> 0, evento -> null,
//      lista -> null).
//   3. Re-ejecutar el constructor estático (.cctor) de cada tipo
//      del proyecto: restaura los inicializadores tal cual Unity
//      (`static int x = 5` -> 5, `static List<T> l = new()` ->
//      lista fresca, `static readonly` -> su valor de nacimiento).
//   4. Deduplicar entradas exactas (mismo destino+método) en los
//      delegados estáticos del proyecto y de la fachada: un tipo
//      nunca tocado dispara su .cctor al poner el primer campo a
//      default y otra vez en el paso 3, y si ese .cctor se suscribe
//      a un evento de la fachada quedaría duplicado sin este paso.
//
// Deudas declaradas (sin contrato a medias):
//   - Los .cctor de tipos del proyecto corren ansiosos al entrar en
//     Play, no al primer acceso como en Unity; uno que lance en ese
//     momento se registra por tipo y no detiene a los demás, pero
//     el runtime marca el tipo como inicialización fallida.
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
//   - El orden de re-ejecución de .cctor entre tipos es el de
//     enumeración del ensamblado: un .cctor que lea el estático de
//     otro tipo aún no re-ejecutado ve su default, no su
//     inicializador (en Unity el acceso dispararía ese .cctor).

using System;
using System.Collections.Generic;
using System.Reflection;

namespace GlassEngine.Core.Hosting;

internal static class ResetEstaticosUsuario
{
    internal readonly record struct Resultado(
        int Tipos, int Campos, int Cctors, int Fallos, int SuscriptoresLimpiados);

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

    /// <summary>
    /// Núcleo medible por la sonda: default + .cctor sobre una
    /// lista explícita de tipos (el ensamblado del proyecto en
    /// producción, el tipo sonda en DomainReloadProbe).
    /// </summary>
    public static Resultado ReiniciarTipos(
        IReadOnlyList<Type> tipos, Action<int, string> log)
    {
        int campos = 0, cctors = 0, fallos = 0, tocados = 0;
        var conCctor = new List<Type>();
        foreach (Type tipo in tipos)
        {
            if (tipo.ContainsGenericParameters || tipo.IsEnum)
                continue;
            tocados++;
            foreach (FieldInfo campo in tipo.GetFields(FlagsEstaticos))
            {
                if (campo.IsLiteral)
                    continue; // const: no hay estado que reiniciar
                if (campo.IsInitOnly)
                {
                    // static readonly: .NET Core rechaza escribirlo
                    // por reflexión; lo restaura el .cctor del paso 3
                    // (su único valor legal es el de nacimiento).
                    campos++;
                    continue;
                }
                try
                {
                    object? defecto = campo.FieldType.IsValueType
                        ? Activator.CreateInstance(campo.FieldType)
                        : null;
                    campo.SetValue(null, defecto);
                    campos++;
                }
                catch (Exception ex)
                {
                    // Un .cctor que lanza al dispararse aquí también
                    // cae en este catch y se nombra el tipo.
                    fallos++;
                    log(4, $"DomainReload: no se pudo poner a default '{tipo.FullName}.{campo.Name}': {ex.GetType().Name}: {ex.Message}");
                }
            }
            if (tipo.TypeInitializer is not null)
                conCctor.Add(tipo);
        }
        foreach (Type tipo in conCctor)
        {
            try
            {
                tipo.TypeInitializer!.Invoke(null, null);
                cctors++;
            }
            catch (Exception ex)
            {
                Exception inner = ex is TargetInvocationException && ex.InnerException is not null
                    ? ex.InnerException
                    : ex;
                fallos++;
                log(4, $"DomainReload: el constructor estático de '{tipo.FullName}' lanzó al reiniciar: {inner.GetType().Name}: {inner.Message}");
            }
        }
        return new Resultado(tocados, campos, cctors, fallos, 0);
    }

    /// <summary>Tipos de un ensamblado incluidos anidados; los no
    /// cargables se saltan sin tumbar el reset entero.</summary>
    public static List<Type> TiposDe(Assembly assembly)
    {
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
        return todos;
    }

    // Tipos de la fachada cuya superficie estática puede recibir
    // suscriptores de usuario: la API UnityEngine* (eventos y
    // campos delegado). RuntimeBridge/Hosting son el motor: sus
    // delegados son callbacks nativos y no se tocan.
    private static List<Type> TiposFachadaConDelegados(Assembly fachada)
    {
        var lista = new List<Type>();
        foreach (Type tipo in TiposDe(fachada))
        {
            string ns = tipo.Namespace ?? string.Empty;
            if (ns == "UnityEngine" || ns.StartsWith("UnityEngine.", StringComparison.Ordinal))
                lista.Add(tipo);
        }
        return lista;
    }

    private static IEnumerable<FieldInfo> CamposDelegadoEstaticos(Type tipo)
    {
        if (tipo.ContainsGenericParameters)
            yield break;
        foreach (FieldInfo campo in tipo.GetFields(FlagsEstaticos))
        {
            if (typeof(Delegate).IsAssignableFrom(campo.FieldType))
                yield return campo;
        }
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
                    foreach (Delegate entrada in actual.GetInvocationList())
                    {
                        if (EsDelProyecto(entrada, proyecto))
                        {
                            quitados++;
                            continue;
                        }
                        filtrado = filtrado is null
                            ? entrada
                            : Delegate.Combine(filtrado, entrada);
                    }
                    if (!ReferenceEquals(filtrado, actual))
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
