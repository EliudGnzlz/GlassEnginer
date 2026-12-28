using System;
using System.Collections.Generic;

namespace GlassEngine.Core.Hosting;

/// <summary>
/// Hosts vivos, en orden de alta, con índice por entidad y por tipo
/// concreto del envuelto. Las lecturas devuelven fotos (arrays):
/// ResetAll recorre <see cref="All"/> mientras cada Unbind llama a
/// <see cref="Remove"/>, y los OnEnable/OnDisable de
/// <see cref="NotifyActiveChanged"/> pueden crear o destruir hosts.
///
/// La lista principal es enlazada y cada host guarda su nodo:
/// quitar uno a uno durante un teardown (Destroy por callback) es
/// O(1) por host, no el O(n) de List.Remove que dejaba el Stop de
/// una escena grande en O(n²). El índice por tipo evita que
/// FindObjectOfType de un tipo ausente o tardío barra todos los
/// hosts en cada OnDisable que lo busca.
/// </summary>
internal static class MonoBehaviourRegistry
{
    private static readonly LinkedList<MonoBehaviourHost> s_hosts = new();
    private static readonly Dictionary<ulong, List<MonoBehaviourHost>> s_byEntity = new();
    private static readonly Dictionary<Type, List<MonoBehaviourHost>> s_byType = new();
    private static long s_secuencia;

    // Foto de s_hosts; se invalida en cada alta o baja.
    private static MonoBehaviourHost[]? s_snapshot;

    /// <summary>Foto de los hosts vivos; se puede recorrer aunque el registro cambie.</summary>
    internal static IReadOnlyList<MonoBehaviourHost> All
    {
        get
        {
            if (s_snapshot is null)
            {
                var foto = new MonoBehaviourHost[s_hosts.Count];
                s_hosts.CopyTo(foto, 0);
                s_snapshot = foto;
            }
            return s_snapshot;
        }
    }

    internal static void Add(MonoBehaviourHost host)
    {
        if (host.NodoRegistro is not null)
            return;

        ulong entityId = host.EntityId;
        if (!s_byEntity.TryGetValue(entityId, out List<MonoBehaviourHost>? list))
        {
            list = new List<MonoBehaviourHost>();
            s_byEntity.Add(entityId, list);
        }
        list.Add(host);

        Type tipo = host.Wrapped.GetType();
        if (!s_byType.TryGetValue(tipo, out List<MonoBehaviourHost>? porTipo))
        {
            porTipo = new List<MonoBehaviourHost>();
            s_byType.Add(tipo, porTipo);
        }
        porTipo.Add(host);

        host.SecuenciaRegistro = ++s_secuencia;
        host.NodoRegistro = s_hosts.AddLast(host);
        s_snapshot = null;
    }

    internal static void Remove(MonoBehaviourHost host)
    {
        LinkedListNode<MonoBehaviourHost>? nodo = host.NodoRegistro;
        if (nodo is null || nodo.List is null)
            return;
        s_hosts.Remove(nodo);
        host.NodoRegistro = null;
        s_snapshot = null;

        ulong entityId = host.EntityId;
        if (s_byEntity.TryGetValue(entityId, out List<MonoBehaviourHost>? list))
        {
            list.Remove(host);
            if (list.Count == 0)
                s_byEntity.Remove(entityId);
        }

        Type tipo = host.Wrapped.GetType();
        if (s_byType.TryGetValue(tipo, out List<MonoBehaviourHost>? porTipo))
        {
            porTipo.Remove(host);
            if (porTipo.Count == 0)
                s_byType.Remove(tipo);
        }
    }

    /// <summary>
    /// Hosts cuyo envuelto es asignable a <paramref name="type"/>,
    /// en orden de alta. Solo se recorren los tipos concretos
    /// compatibles del índice (pocos), no todos los hosts: buscar
    /// un tipo ausente es O(tipos), no O(hosts).
    /// </summary>
    internal static List<MonoBehaviourHost> CandidatosPorTipo(Type type)
    {
        List<MonoBehaviourHost>? unico = null;
        List<MonoBehaviourHost>? varios = null;
        foreach (KeyValuePair<Type, List<MonoBehaviourHost>> par in s_byType)
        {
            if (!type.IsAssignableFrom(par.Key))
                continue;
            if (unico is null && varios is null)
            {
                unico = par.Value;
            }
            else
            {
                varios ??= new List<MonoBehaviourHost>(unico!);
                unico = null;
                varios.AddRange(par.Value);
            }
        }
        if (varios is not null)
        {
            // Varios tipos concretos: restaurar el orden de alta.
            varios.Sort(static (a, b) =>
                a.SecuenciaRegistro.CompareTo(b.SecuenciaRegistro));
            return varios;
        }
        return unico is null
            ? new List<MonoBehaviourHost>()
            : new List<MonoBehaviourHost>(unico);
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
        foreach (MonoBehaviourHost host in s_hosts)
            host.NodoRegistro = null;
        s_hosts.Clear();
        s_byEntity.Clear();
        s_byType.Clear();
        s_snapshot = null;
    }

    /// <summary>True si queda algún huésped registrado.</summary>
    internal static bool HayHosts => s_hosts.Count > 0;

    /// <summary>
    /// Limpieza en bloque del teardown/purga: retira los
    /// <paramref name="condenados"/> por su nodo (O(1) cada uno) y
    /// reconstruye los índices desde los que quedan
    /// (supervivientes y altas durante los callbacks), sin barrer
    /// la lista principal por objeto.
    /// </summary>
    internal static void LimpiarEnBloque(HashSet<MonoBehaviourHost> condenados)
    {
        if (condenados.Count == 0)
            return;
        foreach (MonoBehaviourHost host in condenados)
        {
            LinkedListNode<MonoBehaviourHost>? nodo = host.NodoRegistro;
            if (nodo is not null && nodo.List is not null)
                s_hosts.Remove(nodo);
            host.NodoRegistro = null;
        }
        s_byEntity.Clear();
        s_byType.Clear();
        foreach (MonoBehaviourHost host in s_hosts)
        {
            if (!s_byEntity.TryGetValue(host.EntityId, out List<MonoBehaviourHost>? list))
            {
                list = new List<MonoBehaviourHost>();
                s_byEntity.Add(host.EntityId, list);
            }
            list.Add(host);

            Type tipo = host.Wrapped.GetType();
            if (!s_byType.TryGetValue(tipo, out List<MonoBehaviourHost>? porTipo))
            {
                porTipo = new List<MonoBehaviourHost>();
                s_byType.Add(tipo, porTipo);
            }
            porTipo.Add(host);
        }
        s_snapshot = null;
    }
}
