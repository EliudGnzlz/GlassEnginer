using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using System.Reflection.Emit;
using System.Text.Json;

namespace GlassEngine.Core.Hosting;

/// <summary>
/// Inspección genérica de scripts vivos para la herramienta MCP
/// glass_script_inspect: lee campos/propiedades por reflexión de los
/// MonoBehaviour alojados en una entidad y puede vigilar eventos C#
/// (conteo de invocaciones) sin tocar el código del juego. Es una
/// capacidad general del motor (equivalente a mirar el Inspector en
/// Play), no un parche para ningún paquete.
/// </summary>
internal static class ScriptInspect
{
    private sealed class Watch
    {
        public int Count;
        public string? LastArgs;
        public Delegate? Handler;
        public object? Target;
        public EventInfo? Event;
    }

    private static readonly Dictionary<string, Watch> s_watches = new();
    // Último conteo al limpiar: el puente de búfer llama dos veces
    // (medir y escribir) y clear debe ser idempotente.
    private static readonly Dictionary<string, int> s_cleared = new();

    /// <summary>
    /// Purga de watches por entidad (teardown/purga por generación):
    /// la clave es «entityId|tipo|evento»; fuera los de entidades
    /// condenadas y, con conjunto de supervivientes, los de
    /// cualquier entidad que no sobreviva (desenganchando el
    /// handler). Reconstrucción en bloque.
    /// </summary>
    internal static void PurgarEntidades(
        HashSet<ulong> entidadesCondenadas, HashSet<ulong> supervivientes)
    {
        bool Condenada(string clave)
        {
            int corte = clave.IndexOf('|');
            if (corte <= 0 || !ulong.TryParse(clave.AsSpan(0, corte), out ulong id))
                return true;
            return entidadesCondenadas.Contains(id) || !supervivientes.Contains(id);
        }

        var watchesQuedan = new List<KeyValuePair<string, Watch>>();
        foreach (KeyValuePair<string, Watch> par in s_watches)
        {
            if (Condenada(par.Key))
            {
                try { par.Value.Event?.RemoveEventHandler(par.Value.Target, par.Value.Handler); }
                catch { /* handler ya desenganchado */ }
            }
            else
            {
                watchesQuedan.Add(par);
            }
        }
        s_watches.Clear();
        foreach (KeyValuePair<string, Watch> par in watchesQuedan)
            s_watches[par.Key] = par.Value;

        var clearedQuedan = new List<KeyValuePair<string, int>>();
        foreach (KeyValuePair<string, int> par in s_cleared)
        {
            if (!Condenada(par.Key))
                clearedQuedan.Add(par);
        }
        s_cleared.Clear();
        foreach (KeyValuePair<string, int> par in clearedQuedan)
            s_cleared[par.Key] = par.Value;
    }

    internal static string Inspect(ulong entityId, string queryJson)
    {
        string? script = null, path = null, evento = null, action = "inspect";
        try
        {
            using JsonDocument doc = JsonDocument.Parse(
                string.IsNullOrWhiteSpace(queryJson) ? "{}" : queryJson);
            JsonElement r = doc.RootElement;
            if (r.TryGetProperty("script", out JsonElement s) && s.ValueKind == JsonValueKind.String)
                script = s.GetString();
            if (r.TryGetProperty("path", out JsonElement p) && p.ValueKind == JsonValueKind.String)
                path = p.GetString();
            if (r.TryGetProperty("event", out JsonElement e) && e.ValueKind == JsonValueKind.String)
                evento = e.GetString();
            if (r.TryGetProperty("action", out JsonElement a) && a.ValueKind == JsonValueKind.String)
                action = a.GetString() ?? "inspect";
        }
        catch (Exception ex)
        {
            return Json(new Dictionary<string, object?> { ["error"] = $"query inválida: {ex.Message}" });
        }

        var hosts = new List<MonoBehaviourHost>();
        foreach (MonoBehaviourHost h in MonoBehaviourRegistry.ForEntity(entityId))
        {
            Type t = h.Wrapped.GetType();
            if (script is null || t.Name == script || t.FullName == script)
                hosts.Add(h);
        }
        if (hosts.Count == 0)
        {
            // La entidad puede ser un hijo/padre del script: buscar en
            // todo el registro por nombre de script si se pidió uno.
            if (script is not null)
            {
                foreach (MonoBehaviourHost h in MonoBehaviourRegistry.All)
                {
                    Type t = h.Wrapped.GetType();
                    if (t.Name == script || t.FullName == script)
                        hosts.Add(h);
                }
            }
        }

        var salida = new Dictionary<string, object?>
        {
            ["entity_id"] = entityId,
            ["action"] = action,
        };

        if (action is "watch" or "count" or "clear")
        {
            if (string.IsNullOrEmpty(evento))
            {
                salida["error"] = "action watch/count/clear necesita 'event'";
                return Json(salida);
            }
            var resultados = new List<object?>();
            foreach (MonoBehaviourHost h in hosts)
            {
                object target = ResolvePath(h.Wrapped, path, out string? err);
                if (err is null && target is null)
                    err = $"path '{path}' es null";
                if (err is not null)
                {
                    resultados.Add(new Dictionary<string, object?>
                    {
                        ["script"] = h.Wrapped.GetType().FullName,
                        ["error"] = err,
                    });
                    continue;
                }
                resultados.Add(WatchAction(entityId, h, target, evento!, action));
            }
            salida["watches"] = resultados;
            return Json(salida);
        }

        var scripts = new List<object?>();
        foreach (MonoBehaviourHost h in hosts)
        {
            object wrapped = h.Wrapped;
            var d = new Dictionary<string, object?>
            {
                ["type"] = wrapped.GetType().FullName,
                ["entity_id"] = h.EntityId,
                ["enabled"] = h.Wrapped.enabled,
                ["active_in_hierarchy"] = Safe(() => h.Wrapped.gameObject.activeInHierarchy),
            };
            if (!string.IsNullOrEmpty(path))
            {
                object valor = ResolvePath(wrapped, path, out string? err);
                d["path"] = path;
                d["value"] = err is not null ? null : Serialize(valor, 2);
                if (err is not null) d["error"] = err;
            }
            else
            {
                d["fields"] = Members(wrapped, fields: true);
                d["properties"] = Members(wrapped, fields: false);
                d["events"] = EventNames(wrapped.GetType());
            }
            scripts.Add(d);
        }
        salida["scripts"] = scripts;
        salida["count"] = scripts.Count;
        return Json(salida);
    }

    private static object? Safe(Func<object?> f)
    {
        try { return f(); } catch { return null; }
    }

    private static string Json(object? o) =>
        JsonSerializer.Serialize(o, new JsonSerializerOptions { WriteIndented = true });

    private static IEnumerable<Type> Chain(Type t)
    {
        for (Type? c = t; c is not null && c != typeof(object)
             && c != typeof(UnityEngine.MonoBehaviour)
             && c != typeof(UnityEngine.Behaviour)
             && c != typeof(UnityEngine.Component)
             && c != typeof(UnityEngine.Object); c = c.BaseType)
            yield return c;
    }

    private static Dictionary<string, object?> Members(object target, bool fields)
    {
        var d = new Dictionary<string, object?>();
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public
            | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        foreach (Type c in Chain(target.GetType()))
        {
            if (fields)
            {
                foreach (FieldInfo f in c.GetFields(flags))
                {
                    if (d.ContainsKey(f.Name)) continue;
                    try { d[f.Name] = Serialize(f.GetValue(target), 1); }
                    catch (Exception ex) { d[f.Name] = $"<error: {ex.GetType().Name}>"; }
                }
            }
            else
            {
                foreach (PropertyInfo p in c.GetProperties(flags))
                {
                    if (!p.CanRead || p.GetIndexParameters().Length > 0) continue;
                    if (d.ContainsKey(p.Name)) continue;
                    try { d[p.Name] = Serialize(p.GetValue(target), 1); }
                    catch (Exception ex) { d[p.Name] = $"<error: {ex.GetType().Name}>"; }
                }
            }
        }
        return d;
    }

    private static List<string> EventNames(Type t)
    {
        var names = new List<string>();
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public
            | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        foreach (Type c in Chain(t))
            foreach (EventInfo e in c.GetEvents(flags))
                if (!names.Contains(e.Name)) names.Add(e.Name);
        return names;
    }

    private static object ResolvePath(object root, string? path, out string? error)
    {
        error = null;
        object current = root;
        if (string.IsNullOrEmpty(path)) return current;
        foreach (string seg in path.Split('.', StringSplitOptions.RemoveEmptyEntries))
        {
            if (current is null) { error = $"null antes de '{seg}'"; return null!; }
            Type t = current.GetType();
            const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
            // GetField/GetProperty sin DeclaredOnly no ven miembros
            // privados de clases base (m_WieldableRoot de
            // FpsInventoryBase): recorrer la cadena y, al final, el
            // tipo completo para propiedades Unity (transform...).
            PropertyInfo? p = null;
            FieldInfo? f = null;
            foreach (Type c in Chain(t))
            {
                p ??= c.GetProperty(seg, flags | BindingFlags.DeclaredOnly);
                f ??= c.GetField(seg, flags | BindingFlags.DeclaredOnly);
            }
            p ??= t.GetProperty(seg, flags);
            f ??= t.GetField(seg, flags);
            if (p is not null && p.CanRead && p.GetIndexParameters().Length == 0)
            {
                try { current = p.GetValue(current)!; continue; }
                catch (Exception ex) { error = $"'{seg}' lanzó {ex.GetType().Name}: {ex.Message}"; return null!; }
            }
            if (f is not null)
            {
                try { current = f.GetValue(current)!; continue; }
                catch (Exception ex) { error = $"'{seg}' lanzó {ex.GetType().Name}: {ex.Message}"; return null!; }
            }
            error = $"'{seg}' no existe en {t.FullName}";
            return null!;
        }
        return current;
    }

    private static object? Serialize(object? valor, int depth)
    {
        if (valor is null) return null;
        Type t = valor.GetType();
        if (valor is string s) return s;
        if (valor is bool or byte or sbyte or short or ushort or int or uint
            or long or ulong or float or double or decimal)
            return valor;
        if (t.IsEnum) return valor.ToString();
        if (valor is UnityEngine.Object uo)
        {
            var d = new Dictionary<string, object?>
            {
                ["$type"] = t.FullName,
                ["name"] = Safe(() => uo.name),
                ["instance_id"] = Safe(() => uo.GetInstanceID()),
            };
            if (valor is UnityEngine.GameObject go) d["entity_id"] = go.EntityId;
            else if (valor is UnityEngine.Component comp)
                d["entity_id"] = Safe(() => comp.gameObject.EntityId);
            return d;
        }
        if (valor is Delegate del)
            return new Dictionary<string, object?>
            {
                ["$type"] = t.FullName,
                ["subscribers"] = del.GetInvocationList().Length,
            };
        if (valor is IEnumerable en)
        {
            var items = new List<object?>();
            int total = 0;
            foreach (object? item in en)
            {
                total++;
                if (items.Count < 8) items.Add(Serialize(item, 0));
                if (total > 10000) break;
            }
            return new Dictionary<string, object?>
            {
                ["$type"] = t.FullName, ["count"] = total, ["items"] = items,
            };
        }
        if (depth <= 0)
            return new Dictionary<string, object?> { ["$type"] = t.FullName, ["text"] = Safe(() => valor.ToString()) };
        var miembros = new Dictionary<string, object?> { ["$type"] = t.FullName };
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        foreach (FieldInfo f in t.GetFields(flags))
        {
            if (miembros.Count > 60) break;
            try { miembros[f.Name] = Serialize(f.GetValue(valor), depth - 1); }
            catch { /* miembro que lanza: se omite */ }
        }
        foreach (PropertyInfo p in t.GetProperties(flags))
        {
            if (miembros.Count > 60) break;
            if (!p.CanRead || p.GetIndexParameters().Length > 0) continue;
            if (miembros.ContainsKey(p.Name)) continue;
            try { miembros[p.Name] = Serialize(p.GetValue(valor), depth - 1); }
            catch { /* idem */ }
        }
        return miembros;
    }

    private static Dictionary<string, object?> WatchAction(
        ulong entityId, MonoBehaviourHost host, object target, string evento, string action)
    {
        string key = $"{host.EntityId}|{target.GetType().FullName}|{evento}";
        var d = new Dictionary<string, object?>
        {
            ["script"] = host.Wrapped.GetType().FullName,
            ["entity_id"] = host.EntityId,
            ["target_type"] = target.GetType().FullName,
            ["event"] = evento,
        };
        if (action == "clear")
        {
            if (s_watches.TryGetValue(key, out Watch? w))
            {
                try { w.Event?.RemoveEventHandler(w.Target, w.Handler); } catch { }
                s_watches.Remove(key);
                s_cleared[key] = w.Count;
                d["count"] = w.Count;
            }
            else d["count"] = s_cleared.TryGetValue(key, out int prev) ? prev : 0;
            d["cleared"] = true;
            return d;
        }
        if (action == "count")
        {
            d["count"] = s_watches.TryGetValue(key, out Watch? w) ? w.Count : 0;
            d["last_args"] = s_watches.TryGetValue(key, out Watch? w2) ? w2.LastArgs : null;
            d["watching"] = s_watches.ContainsKey(key);
            return d;
        }
        // watch
        if (s_watches.TryGetValue(key, out Watch? existing))
        {
            d["count"] = existing.Count;
            d["watching"] = true;
            d["already"] = true;
            return d;
        }
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        EventInfo? ev = target.GetType().GetEvent(evento, flags);
        if (ev is null)
        {
            d["error"] = $"evento '{evento}' no existe en {target.GetType().FullName}";
            d["events"] = EventNames(target.GetType());
            return d;
        }
        var watch = new Watch { Target = target, Event = ev };
        MethodInfo invoke = ev.EventHandlerType!.GetMethod("Invoke")!;
        ParameterInfo[] pars = invoke.GetParameters();
        var paramTypes = new Type[pars.Length + 1];
        paramTypes[0] = typeof(Watch);
        for (int i = 0; i < pars.Length; i++) paramTypes[i + 1] = pars[i].ParameterType;
        var dm = new DynamicMethod("GlassScriptInspectWatch", typeof(void), paramTypes,
            typeof(ScriptInspect), skipVisibility: true);
        ILGenerator il = dm.GetILGenerator();
        // watch.Count++
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Dup);
        il.Emit(OpCodes.Ldfld, typeof(Watch).GetField(nameof(Watch.Count))!);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Add);
        il.Emit(OpCodes.Stfld, typeof(Watch).GetField(nameof(Watch.Count))!);
        // watch.LastArgs = Describe(args...) vía helper con object[]
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldc_I4, pars.Length);
        il.Emit(OpCodes.Newarr, typeof(object));
        for (int i = 0; i < pars.Length; i++)
        {
            il.Emit(OpCodes.Dup);
            il.Emit(OpCodes.Ldc_I4, i);
            il.Emit(OpCodes.Ldarg, i + 1);
            if (pars[i].ParameterType.IsValueType)
                il.Emit(OpCodes.Box, pars[i].ParameterType);
            il.Emit(OpCodes.Stelem_Ref);
        }
        il.Emit(OpCodes.Call, typeof(ScriptInspect).GetMethod(
            nameof(DescribeArgs), BindingFlags.Static | BindingFlags.NonPublic)!);
        il.Emit(OpCodes.Stfld, typeof(Watch).GetField(nameof(Watch.LastArgs))!);
        il.Emit(OpCodes.Ret);
        Delegate handler = dm.CreateDelegate(ev.EventHandlerType, watch);
        watch.Handler = handler;
        ev.AddEventHandler(target, handler);
        s_cleared.Remove(key);
        s_watches[key] = watch;
        d["count"] = 0;
        d["watching"] = true;
        return d;
    }

    private static string DescribeArgs(object?[] args)
    {
        var partes = new List<string>();
        foreach (object? a in args)
        {
            if (a is null) partes.Add("null");
            else if (a is UnityEngine.Object uo)
                partes.Add($"{a.GetType().Name}('{Safe(() => uo.name)}')");
            else partes.Add($"{a.GetType().Name}({a})");
        }
        return string.Join(", ", partes);
    }
}
