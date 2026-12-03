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
}
