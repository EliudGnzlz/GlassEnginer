// Ganchos [RuntimeInitializeOnLoadMethod]: métodos estáticos sin
// parámetros marcados con el atributo, recogidos de los ensamblados
// de scripts (el del proyecto al cargarlo y el de la fachada) y
// ejecutados cuando el motor cruza el momento pedido
// (BeforeSceneLoad / AfterSceneLoad / ...). Cada gancho va con su
// try/catch: un gancho roto se registra y no detiene a los demás ni
// al motor, como manda la frontera [UnmanagedCallersOnly].

using System;
using System.Collections.Generic;
using System.Reflection;
using UnityEngine;

namespace GlassEngine.Core.Hosting;

internal static class RuntimeInitHooks
{
    private static readonly List<(RuntimeInitializeLoadType Tipo, MethodInfo Metodo)> s_ganchos = new();
    private static readonly HashSet<MethodInfo> s_vistos = new();

    // AfterSceneLoad pendiente de esta sesión de Play: en Unity corre
    // tras el Awake/OnEnable de la escena y antes del primer Start.
    // Dispararlo al final del primer frame (tras el tick) dejaba los
    // Start sin lo que esos ganchos cargan (p. ej. settings).
    private static bool s_afterSceneLoadPendiente = false;

    /// <summary>Recoge los ganchos de un ensamblado (idempotente).</summary>
    public static void Recolectar(Assembly assembly)
    {
        Type[] tipos;
        try
        {
            tipos = assembly.GetTypes();
        }
        catch (ReflectionTypeLoadException ex)
        {
            var parcial = new List<Type>();
            foreach (Type? t in ex.Types)
            {
                if (t is not null)
                    parcial.Add(t);
            }
            tipos = parcial.ToArray();
        }

        const BindingFlags flags = BindingFlags.Static | BindingFlags.Public
            | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        foreach (Type tipo in tipos)
        {
            foreach (MethodInfo metodo in tipo.GetMethods(flags))
            {
                RuntimeInitializeOnLoadMethodAttribute? attr =
                    metodo.GetCustomAttribute<RuntimeInitializeOnLoadMethodAttribute>(inherit: false);
                if (attr is null || metodo.GetParameters().Length != 0 || metodo.ContainsGenericParameters)
                    continue;
                if (s_vistos.Add(metodo))
                    s_ganchos.Add((attr.loadType, metodo));
            }
        }
    }

    /// <summary>
    /// Ejecuta los ganchos del momento pedido y devuelve cuántos
    /// corrieron (con o sin excepción; las excepciones se registran
    /// por <paramref name="log"/> con nivel 4).
    /// </summary>
    public static int Ejecutar(RuntimeInitializeLoadType tipo, Action<int, string> log)
    {
        // Anfitrión standalone/consola (PS-7): nadie recogió los ganchos
        // al cargar el proyecto desde el motor nativo. Si aún no hay
        // ninguno, se recogen de los ensamblados ya cargados (s_vistos
        // mantiene la idempotencia).
        if (s_ganchos.Count == 0)
        {
            foreach (Assembly asm in AppDomain.CurrentDomain.GetAssemblies())
            {
                string nombre = asm.GetName().Name ?? string.Empty;
                if (nombre.StartsWith("System", StringComparison.Ordinal) ||
                    nombre.StartsWith("Microsoft", StringComparison.Ordinal) ||
                    nombre.StartsWith("netstandard", StringComparison.Ordinal) ||
                    nombre.StartsWith("mscorlib", StringComparison.Ordinal) ||
                    nombre.StartsWith("WindowsBase", StringComparison.Ordinal) ||
                    nombre.StartsWith("PresentationCore", StringComparison.Ordinal))
                    continue;
                try
                {
                    Recolectar(asm);
                }
                catch (Exception ex)
                {
                    log(4, $"[RuntimeInitializeOnLoadMethod] error recolectando '{nombre}': {ex.Message}");
                }
            }
        }

        if (tipo == RuntimeInitializeLoadType.BeforeSceneLoad)
            s_afterSceneLoadPendiente = true;
        else if (tipo == RuntimeInitializeLoadType.AfterSceneLoad)
            s_afterSceneLoadPendiente = false;

        int corridos = 0;
        foreach ((RuntimeInitializeLoadType t, MethodInfo metodo) in s_ganchos)
        {
            if (t != tipo)
                continue;
            corridos++;
            try
            {
                metodo.Invoke(null, null);
            }
            catch (Exception ex)
            {
                Exception inner = ex is TargetInvocationException && ex.InnerException is not null
                    ? ex.InnerException
                    : ex;
                log(4, $"[RuntimeInitializeOnLoadMethod] {metodo.DeclaringType?.Name}.{metodo.Name} ({tipo}) lanzó: {inner.Message}");
            }
        }
        return corridos;
    }

    /// <summary>
    /// BeginFrame: tras los Awake diferidos y antes de los Start,
    /// dispara AfterSceneLoad si esta sesión de Play lo tiene
    /// pendiente (orden de Unity al cargar la primera escena).
    /// </summary>
    public static void EjecutarAfterSceneLoadSiPendiente(Action<int, string> log)
    {
        if (!s_afterSceneLoadPendiente)
            return;
        s_afterSceneLoadPendiente = false;
        Ejecutar(RuntimeInitializeLoadType.AfterSceneLoad, log);
    }
}
