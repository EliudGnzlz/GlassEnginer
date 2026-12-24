using System;
using System.Collections.Generic;

namespace GlassEngine.Core.Hosting;

/// <summary>
/// Hosts vivos, en orden de alta, con índice por entidad. Las lecturas
/// devuelven fotos (arrays): ResetAll recorre <see cref="All"/> mientras
/// cada Unbind llama a <see cref="Remove"/>, y los OnEnable/OnDisable de
/// <see cref="NotifyActiveChanged"/> pueden crear o destruir hosts.
/// </summary>
internal static class MonoBehaviourRegistry
{
    private static readonly List<MonoBehaviourHost> s_hosts = new();
    private static readonly Dictionary<ulong, List<MonoBehaviourHost>> s_byEntity = new();

    // Foto de s_hosts; se invalida en cada alta o baja.
    private static MonoBehaviourHost[]? s_snapshot;

    /// <summary>Foto de los hosts vivos; se puede recorrer aunque el registro cambie.</summary>
    internal static IReadOnlyList<MonoBehaviourHost> All => s_snapshot ??= s_hosts.ToArray();

    internal static void Add(MonoBehaviourHost host)
    {
        ulong entityId = host.EntityId;
        if (!s_byEntity.TryGetValue(entityId, out List<MonoBehaviourHost>? list))
        {
            list = new List<MonoBehaviourHost>();
            s_byEntity.Add(entityId, list);
        }
        else if (list.Contains(host))
        {
            return;
        }

        list.Add(host);
        s_hosts.Add(host);
        s_snapshot = null;
    }

    internal static void Remove(MonoBehaviourHost host)
    {
        if (!s_hosts.Remove(host))
            return;
        s_snapshot = null;

        ulong entityId = host.EntityId;
        if (s_byEntity.TryGetValue(entityId, out List<MonoBehaviourHost>? list))
        {
            list.Remove(host);
            if (list.Count == 0)
                s_byEntity.Remove(entityId);
        }
    }

    /// <summary>Foto de los hosts de la entidad, en orden de alta (vacía si no hay).</summary>
    internal static IReadOnlyList<MonoBehaviourHost> ForEntity(ulong entityId)
        => s_byEntity.TryGetValue(entityId, out List<MonoBehaviourHost>? list)
            ? list.ToArray()
            : Array.Empty<MonoBehaviourHost>();

    /// <summary>SetActive de la entidad (D13): reenvía a cada host suyo.</summary>
    internal static void NotifyActiveChanged(ulong entityId, bool active)
    {
        IReadOnlyList<MonoBehaviourHost> hosts = ForEntity(entityId);
        for (int i = 0; i < hosts.Count; i++)
            hosts[i].NotifyActiveChanged(active);
    }

    /// <summary>
    /// SetActive de una raíz cuyo estado efectivo cambió: como en
    /// Unity, OnEnable/OnDisable llega también a los hosts de escena
    /// de los descendientes cuyo activeInHierarchy cambió. Un hijo
    /// con activeSelf=false corta su subárbol (no estaba efectivo y
    /// sigue sin estarlo). Activación en pre-orden, desactivación en
    /// post-orden, igual que CicloVidaCodigo para código sin huésped.
    /// Sin esto, un menú/popup ocultado desactivando su padre dejaba
    /// contextos de input empujados para siempre (OnDisable del hijo
    /// nunca corría) y el personaje quedaba sin entrada.
    /// </summary>
    internal static void NotifyActiveChangedSubtree(UnityEngine.GameObject root, bool active)
    {
        var nodes = new List<UnityEngine.GameObject>();
        Collect(root, nodes, new HashSet<UnityEngine.GameObject>(ReferenceEqualityComparer.Instance), 0, postOrder: !active);
        for (int i = 0; i < nodes.Count; i++)
        {
            if (nodes[i].EntityId != 0)
                NotifyActiveChanged(nodes[i].EntityId, active);
        }
    }

    private static void Collect(
        UnityEngine.GameObject go, List<UnityEngine.GameObject> nodes,
        HashSet<UnityEngine.GameObject> visited, int depth, bool postOrder)
    {
        if (depth > 64 || !visited.Add(go))
            return;
        if (!postOrder)
            nodes.Add(go);
        UnityEngine.Transform t = go.transform;
        for (int i = 0; i < t.childCount; i++)
        {
            UnityEngine.Transform? child = t.GetChild(i);
            // Hijo inactivo por sí mismo: su subárbol no cambió de
            // estado efectivo con este SetActive.
            if (child is not null && child.gameObject.activeSelf)
                Collect(child.gameObject, nodes, visited, depth + 1, postOrder);
        }
        if (postOrder)
            nodes.Add(go);
    }

    internal static void Clear()
    {
        s_hosts.Clear();
        s_byEntity.Clear();
        s_snapshot = null;
    }

    /// <summary>True si queda algún huésped registrado.</summary>
    internal static bool HayHosts => s_hosts.Count > 0;

    /// <summary>
    /// Limpieza en bloque del teardown/purga: retira los
    /// <paramref name="condenados"/> con un solo RemoveAll y
    /// reconstruye el índice por entidad desde los que quedan
    /// (supervivientes y altas durante los callbacks), sin
    /// <see cref="Remove"/> por objeto.
    /// </summary>
    internal static void LimpiarEnBloque(HashSet<MonoBehaviourHost> condenados)
    {
        if (condenados.Count == 0)
            return;
        s_hosts.RemoveAll(condenados.Contains);
        s_byEntity.Clear();
        foreach (MonoBehaviourHost host in s_hosts)
        {
            if (!s_byEntity.TryGetValue(host.EntityId, out List<MonoBehaviourHost>? list))
            {
                list = new List<MonoBehaviourHost>();
                s_byEntity.Add(host.EntityId, list);
            }
            list.Add(host);
        }
        s_snapshot = null;
    }
}
