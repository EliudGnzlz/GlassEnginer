// Ciclo de vida de MonoBehaviour añadidos por código (AddComponent,
// Instantiate) que no tienen huésped: el huésped despacha los métodos
// mágicos de los scripts de escena, pero un componente creado por código
// quedaba sin Awake/OnEnable/Start/OnDisable/OnDestroy. Semántica Unity
// en Play: AddComponent despacha Awake+OnEnable en el acto si el objeto
// está activo; si está inactivo se difieren a la activación; Start corre
// en el siguiente BeginFrame; SetActive/enabled despachan
// OnEnable/OnDisable; Destroy despacha OnDisable (si estaba entregado) y
// OnDestroy siempre una vez, aunque nunca despertara. Ninguna excepción
// del usuario sale de aquí.
//
// Cada componente despierto tiene su propio CoroutineScheduler y el
// registro de vivos se bombea en las fases del huésped (BeginFrame:
// EndOfFrame; AfterFixedStep: FixedUpdate + corrutinas Fixed;
// AfterUpdates: Update, corrutinas Update y LateUpdate), así que
// corrutinas, Invoke y Update/FixedUpdate/LateUpdate de código corren
// como en Unity. SetActive(false) y Destroy hacen StopAll.

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using UnityEngine;

namespace GlassEngine.Core.Hosting;

internal static class CicloVidaCodigo
{
    // Cola de Start pendientes; _cicloStart marca pertenencia.
    private static readonly List<MonoBehaviour> s_startPendientes = new();

    // Componentes de código despiertos y vivos (tick + corrutinas).
    // Enlazada con nodo en cada componente: Destroy uno a uno en
    // teardown es O(1) por componente, no O(n) de List.Remove.
    private static readonly LinkedList<MonoBehaviour> s_vivos = new();

    private static void RegistrarVivo(MonoBehaviour mb)
    {
        if (mb._nodoVivo is null)
            mb._nodoVivo = s_vivos.AddLast(mb);
    }

    private static void QuitarVivo(MonoBehaviour mb)
    {
        LinkedListNode<MonoBehaviour>? nodo = mb._nodoVivo;
        if (nodo is not null && nodo.List is not null)
            s_vivos.Remove(nodo);
        mb._nodoVivo = null;
    }

    // Añadidos fuera de Play (p. ej. proxies de managers creados por
    // [RuntimeInitializeOnLoadMethod] al cargar la escena en Edit):
    // en Unity esos ganchos corren ya jugando y el componente despierta
    // en el acto; aquí la carga en Edit los dejaba sin Awake/OnEnable
    // para siempre y, p. ej., un InputActionAsset nunca se habilitaba.
    // Se despiertan en el primer BeginFrame de Play si están activos.
    private static readonly List<MonoBehaviour> s_pendientesSinJugar = new();

    // Espejo para Contains/Remove O(1) de la cola anterior (sin él,
    // añadir miles de componentes fuera de Play era O(n²)).
    private static readonly HashSet<MonoBehaviour> s_pendientesSet =
        new(ReferenceEqualityComparer.Instance);

    private static void AgregarPendienteSinJugar(MonoBehaviour mb)
    {
        if (s_pendientesSet.Add(mb))
            s_pendientesSinJugar.Add(mb);
    }

    private static void QuitarPendienteSinJugar(MonoBehaviour mb)
    {
        if (s_pendientesSet.Remove(mb))
            s_pendientesSinJugar.Remove(mb);
    }

    private const int MaxProfundidad = 64;

    /// <summary>
    /// True si el tipo ejecuta en Edit como en Unity
    /// ([ExecuteAlways]/[ExecuteInEditMode]): por defecto los
    /// MonoBehaviour solo ejecutan en Play, y su Awake/OnEnable no
    /// corre en Edit aunque SetActive o la aplicación del sobre de
    /// escena lo pidan (fuga que inicializaba managers en Edit y
    /// dejaba su proxy sin planificador de corrutinas).
    /// </summary>
    internal static bool EjecutaEnEdicion(MonoBehaviour mb)
    {
        Type tipo = mb.GetType();
        return tipo.IsDefined(typeof(ExecuteAlways), inherit: true)
            || tipo.IsDefined(typeof(ExecuteInEditMode), inherit: true);
    }

    /// <summary>Tras AddComponent: despierta en el acto si se juega y el objeto está activo.</summary>
    internal static void AlAnadir(MonoBehaviour mb)
    {
        if (mb.Host is not null || mb._cicloAwake || mb._cicloDestruido)
            return;
        if (!Application.isPlaying)
        {
            AgregarPendienteSinJugar(mb);
            return;
        }
        if (ActivoEnJerarquia(mb.gameObject))
            Despertar(mb);
    }

    /// <summary>
    /// Primer BeginFrame jugando: despierta los componentes de código
    /// añadidos fuera de Play que estén activos (Awake+OnEnable, Start
    /// diferido como cualquier AddComponent). Los inactivos quedan en
    /// cola hasta activarse; los destruidos o con huésped salen.
    /// </summary>
    internal static void FlushPendientesSinJugar()
    {
        if (s_pendientesSinJugar.Count == 0 || !Application.isPlaying)
            return;
        var foto = new List<MonoBehaviour>(s_pendientesSinJugar);
        s_pendientesSinJugar.Clear();
        s_pendientesSet.Clear();
        foreach (MonoBehaviour mb in foto)
        {
            if (mb.Destruido || mb._cicloDestruido || mb._cicloAwake || mb.Host is not null)
                continue;
            if (ActivoEnJerarquia(mb.gameObject))
                Despertar(mb);
            else
                AgregarPendienteSinJugar(mb);
        }
    }

    /// <summary>
    /// Tras Instantiate, con la raíz ya parentada/colocada: despierta
    /// TODO MonoBehaviour del clon en pre-orden, como Unity (Awake y
    /// OnEnable síncronos antes de devolver el clon). Los scripts de
    /// escena se materializan ya con su sobre y su huésped despierta
    /// en el acto; diferirlos al BeginFrame dejaba p. ej. el
    /// ModularFirearmAmmoPickup de un drop sin Awake (m_Collider null)
    /// cuando Drop() lo tocaba en la misma llamada.
    /// </summary>
    internal static void AlInstanciar(GameObject raiz)
    {
        if (!Application.isPlaying)
            return;
        var nodos = RecogerPreOrden(raiz);
        // Materializar TODA la jerarquía antes de despertar: el Awake
        // del padre puede buscar scripts de los hijos.
        foreach (GameObject go in nodos)
        {
            if (ActivoEnJerarquia(go) && go.EntityId != 0)
                RuntimeBridge.MaterializarScripts(go.EntityId, typeof(MonoBehaviour));
        }
        foreach (GameObject go in nodos)
        {
            if (!ActivoEnJerarquia(go))
                continue;
            foreach (Component comp in CopiarComponentes(go))
            {
                if (comp is not MonoBehaviour mb || mb._cicloDestruido)
                    continue;
                if (mb.Host is not null)
                    mb.Host.EnsureAwake();
                else
                    Despertar(mb);
            }
        }
    }

    /// <summary>
    /// StartCoroutine sobre un componente de código aún sin despertar
    /// (añadido fuera de Play y pedido antes del Flush del primer
    /// BeginFrame): en Unity AddComponent despierta en el acto si el
    /// objeto está activo, así que aquí se despierta en el acto y la
    /// corrutina tiene planificador. Sin jugar o inactivo no hace
    /// nada (Unity tampoco arranca la corrutina).
    /// </summary>
    internal static void AsegurarDespierto(MonoBehaviour mb)
    {
        if (mb.Host is not null || mb._cicloAwake || mb._cicloDestruido)
            return;
        if (!Application.isPlaying || !ActivoEnJerarquia(mb.gameObject))
            return;
        QuitarPendienteSinJugar(mb);
        Despertar(mb);
    }

    /// <summary>SetActive cambió: despertar/OnEnable al activar, OnDisable al desactivar.</summary>
    internal static void AlCambiarActivo(GameObject go, bool activo)
    {
        if (!Application.isPlaying)
            return;

        if (activo)
        {
            foreach (GameObject nodo in RecogerPreOrden(go))
            {
                if (!ActivoEnJerarquia(nodo))
                    continue;
                foreach (Component comp in CopiarComponentes(nodo))
                {
                    if (comp is not MonoBehaviour mb || mb.Host is not null || mb._cicloDestruido)
                        continue;
                    if (!mb._cicloAwake)
                        Despertar(mb);
                    else if (mb.enabled)
                        EntregarOnEnable(mb);
                }
            }
        }
        else
        {
            foreach (GameObject nodo in RecogerPostOrden(go))
            {
                foreach (Component comp in CopiarComponentes(nodo))
                {
                    if (comp is MonoBehaviour mb && mb.Host is null)
                    {
                        mb._corrutinasCodigo?.StopAll();
                        EntregarOnDisable(mb);
                    }
                }
            }
        }
    }

    /// <summary>Cambio de Behaviour.enabled en un MonoBehaviour sin huésped.</summary>
    internal static void AlCambiarEnabled(MonoBehaviour mb, bool enabled)
    {
        if (mb.Host is not null || !Application.isPlaying)
            return;
        if (!mb._cicloAwake || mb._cicloDestruido)
            return;
        if (enabled)
        {
            if (ActivoEnJerarquia(mb.gameObject))
                EntregarOnEnable(mb);
        }
        else
        {
            EntregarOnDisable(mb);
        }
    }

    /// <summary>
    /// Destrucción de un componente de código: OnDisable si estaba
    /// entregado y OnDestroy mágico siempre una vez (también fuera de
    /// Play, como hacía la llamada virtual anterior).
    /// </summary>
    internal static void AlDestruirComponente(MonoBehaviour mb)
    {
        if (mb.Host is not null || mb._cicloDestruido)
            return;

        // Marcar antes de llamar: OnDisable/OnDestroy pueden reentrar en Destroy.
        mb._cicloDestruido = true;
        mb._cicloStart = false;
        mb._corrutinasCodigo?.StopAll();
        QuitarVivo(mb);

        if (mb._cicloEnableEntregado)
            EntregarOnDisable(mb);
        InvocarSeguro(mb, MagicMethods.For(mb.GetType()).OnDestroy, "OnDestroy");
    }

    /// <summary>
    /// Antes de destruir una raíz: despacha OnDisable/OnDestroy de código
    /// a todo el subárbol en post-orden y devuelve sus GameObjects para
    /// que el núcleo marque también los locales sin entidad.
    /// </summary>
    internal static List<GameObject> AlDestruirSubarbol(GameObject raiz)
    {
        List<GameObject> nodos = RecogerPostOrden(raiz);
        foreach (GameObject go in nodos)
        {
            foreach (Component comp in CopiarComponentes(go))
            {
                if (comp is MonoBehaviour mb && mb.Host is null)
                    AlDestruirComponente(mb);
            }
        }
        return nodos;
    }

    /// <summary>
    /// Start diferido de componentes de código (BeginFrame): los que aún
    /// no pueden correr quedan en cola; los destruidos salen.
    /// </summary>
    internal static void FlushStart()
    {
        if (s_startPendientes.Count == 0)
            return;

        // Foto: un Start puede añadir/destruir componentes sin romper la pasada.
        var foto = new List<MonoBehaviour>(s_startPendientes);
        s_startPendientes.Clear();
        var quedan = new List<MonoBehaviour>();

        foreach (MonoBehaviour mb in foto)
        {
            if (mb.Destruido || mb._cicloDestruido || !mb._cicloAwake)
            {
                mb._cicloStart = false;
                continue;
            }
            if (!mb.enabled || !ActivoEnJerarquia(mb.gameObject))
            {
                quedan.Add(mb);
                continue;
            }
            mb._cicloStart = false;
            DespacharStart(mb);
        }

        // Los Start encolados durante el despacho ya están en la cola;
        // se reinsertan solo los que siguen esperando.
        foreach (MonoBehaviour mb in quedan)
        {
            if (!mb.Destruido && mb._cicloStart)
                s_startPendientes.Add(mb);
        }
    }

    /// <summary>Bomba EndOfFrame de corrutinas de código (BeginFrame).</summary>
    internal static void BombearFinFrame() => Bombear(Phase.EndOfFrame, null);

    /// <summary>FixedUpdate de código + corrutinas Fixed (AfterFixedStep).</summary>
    internal static void BombearFijo() => Bombear(Phase.Fixed, m => m.FixedUpdate);

    /// <summary>Update de código, antes de la bomba Update (AfterUpdates).</summary>
    internal static void DespacharUpdateCodigo() => Despachar(m => m.Update);

    /// <summary>Corrutinas Update y LateUpdate de código (AfterUpdates).</summary>
    internal static void BombearUpdateYLate()
    {
        Bombear(Phase.Update, null);
        Despachar(m => m.LateUpdate);
    }

    private static void Bombear(Phase fase, Func<MagicMethods, MethodInfo?>? metodo)
    {
        if (metodo is not null)
            Despachar(metodo);
        foreach (MonoBehaviour mb in new List<MonoBehaviour>(s_vivos))
        {
            if (mb._cicloDestruido)
                continue;
            try { mb._corrutinasCodigo?.Pump(fase); }
            catch (Exception ex) { Debug.LogError($"Error en corrutinas de '{mb.GetType().Name}': {ex.Message}"); }
        }
    }

    private static void Despachar(Func<MagicMethods, MethodInfo?> metodo)
    {
        foreach (MonoBehaviour mb in new List<MonoBehaviour>(s_vivos))
        {
            if (mb._cicloDestruido || !mb.enabled || !ActivoEnJerarquia(mb.gameObject))
                continue;
            InvocarSeguro(mb, metodo(MagicMethods.For(mb.GetType())), "Update");
        }
    }

    /// <summary>True si queda algún componente de código registrado.</summary>
    internal static bool HayRegistros
        => s_vivos.Count > 0 || s_startPendientes.Count > 0 || s_pendientesSinJugar.Count > 0;

    /// <summary>
    /// Foto sin duplicados de todo componente de código registrado
    /// (vivos, Start pendientes y pendientes sin jugar).
    /// </summary>
    internal static List<MonoBehaviour> FotoRegistrados()
    {
        var vistos = new HashSet<MonoBehaviour>(ReferenceEqualityComparer.Instance);
        var foto = new List<MonoBehaviour>();
        foreach (MonoBehaviour mb in s_vivos)
        {
            if (vistos.Add(mb))
                foto.Add(mb);
        }
        foreach (List<MonoBehaviour> lista in new[] { s_startPendientes, s_pendientesSinJugar })
        {
            foreach (MonoBehaviour mb in lista)
            {
                if (vistos.Add(mb))
                    foto.Add(mb);
            }
        }
        return foto;
    }

    /// <summary>
    /// Fase 1 del teardown/purga para código: OnDisable solo si el
    /// OnEnable llegó a entregarse (idempotente).
    /// </summary>
    internal static void EntregarOnDisableEnBloque(MonoBehaviour mb)
    {
        if (mb.Host is null && !mb._cicloDestruido)
            EntregarOnDisable(mb);
    }

    /// <summary>
    /// Fase 2 del teardown/purga para código: como
    /// <see cref="AlDestruirComponente"/> pero SIN quitarlo de s_vivos
    /// por objeto; el llamante limpia las listas en bloque tras la
    /// pasada. OnDestroy mágico siempre una vez, aunque nunca
    /// despertara (mismo criterio que AlDestruirComponente).
    /// </summary>
    internal static void DestruirEnBloque(MonoBehaviour mb)
    {
        if (mb.Host is not null || mb._cicloDestruido)
            return;
        mb._cicloDestruido = true;
        mb._cicloStart = false;
        mb._corrutinasCodigo?.StopAll();
        if (mb._cicloEnableEntregado)
            EntregarOnDisable(mb);
        InvocarSeguro(mb, MagicMethods.For(mb.GetType()).OnDestroy, "OnDestroy");
        mb.MarcarDestruido();
    }

    /// <summary>
    /// Limpieza en bloque tras una pasada de teardown/purga. Si es
    /// teardown total y no entró nada nuevo durante los callbacks,
    /// <see cref="Reset"/> deja las tres listas vacías de una vez;
    /// si hay supervivientes o altas nuevas, un RemoveAll por lista
    /// retira solo los condenados.
    /// </summary>
    internal static void LimpiarEnBloque(HashSet<MonoBehaviour> condenados, bool todo)
    {
        if (todo)
        {
            bool hayNuevos = false;
            foreach (MonoBehaviour mb in FotoRegistrados())
            {
                if (!condenados.Contains(mb))
                {
                    hayNuevos = true;
                    break;
                }
            }
            if (!hayNuevos)
            {
                Reset();
                return;
            }
        }
        foreach (MonoBehaviour mb in condenados)
            QuitarVivo(mb);
        s_startPendientes.RemoveAll(condenados.Contains);
        s_pendientesSinJugar.RemoveAll(condenados.Contains);
        s_pendientesSet.RemoveWhere(condenados.Contains);
    }

    /// <summary>Reset entre sesiones de Play: sin vivos ni Start pendientes.</summary>
    internal static void Reset()
    {
        foreach (MonoBehaviour mb in s_vivos)
        {
            mb._corrutinasCodigo?.StopAll();
            mb._nodoVivo = null;
        }
        s_vivos.Clear();
        s_startPendientes.Clear();
        s_pendientesSinJugar.Clear();
        s_pendientesSet.Clear();
    }

    private static void Despertar(MonoBehaviour mb)
    {
        if (mb._cicloAwake || mb._cicloDestruido || mb.Host is not null)
            return;

        // Marcar antes de Awake: puede AddComponent/SetActive/Destroy.
        mb._cicloAwake = true;
        mb._corrutinasCodigo ??= new CoroutineScheduler(mb);
        RegistrarVivo(mb);
        MagicMethods magia = MagicMethods.For(mb.GetType());
        InvocarSeguro(mb, magia.Awake, "Awake");
        if (mb._cicloDestruido)
            return;

        if (magia.Start is not null && !mb._cicloStart)
        {
            mb._cicloStart = true;
            s_startPendientes.Add(mb);
        }
        if (mb.enabled && ActivoEnJerarquia(mb.gameObject))
            EntregarOnEnable(mb, magia);
    }

    private static void EntregarOnEnable(MonoBehaviour mb, MagicMethods? magia = null)
    {
        if (mb._cicloDestruido || mb._cicloEnableEntregado)
            return;
        if (!mb.enabled || !ActivoEnJerarquia(mb.gameObject))
            return;

        // Antes de llamar: OnEnable puede deshabilitar/desactivar/destruir.
        mb._cicloEnableEntregado = true;
        InvocarSeguro(mb, (magia ?? MagicMethods.For(mb.GetType())).OnEnable, "OnEnable");
    }

    private static void EntregarOnDisable(MonoBehaviour mb)
    {
        if (!mb._cicloEnableEntregado)
            return;

        mb._cicloEnableEntregado = false;
        InvocarSeguro(mb, MagicMethods.For(mb.GetType()).OnDisable, "OnDisable");
    }

    private static void DespacharStart(MonoBehaviour mb)
    {
        MethodInfo? metodo = MagicMethods.For(mb.GetType()).Start;
        if (metodo is null)
            return;

        if (typeof(IEnumerator).IsAssignableFrom(metodo.ReturnType))
        {
            try
            {
                if (metodo.Invoke(mb, null) is IEnumerator rutina)
                    mb.StartCoroutine(rutina);
            }
            catch (Exception ex)
            {
                Exception real = ex is TargetInvocationException { InnerException: { } inner } ? inner : ex;
                Debug.LogError($"Error en Start de '{mb.GetType().Name}': {real.Message}");
            }
            return;
        }

        InvocarSeguro(mb, metodo, "Start");
    }

    private static void InvocarSeguro(MonoBehaviour mb, MethodInfo? metodo, string nombre)
    {
        if (metodo is null)
            return;
        try
        {
            metodo.Invoke(mb, null);
        }
        catch (Exception ex)
        {
            Exception real = ex is TargetInvocationException { InnerException: { } inner } ? inner : ex;
            Debug.LogError($"Error en {nombre} de '{mb.GetType().Name}': {real.Message}");
        }
    }

    private static List<Component> CopiarComponentes(GameObject go)
        => new(go.ComponentesInternos);

    private static List<GameObject> RecogerPreOrden(GameObject raiz)
    {
        var destino = new List<GameObject>();
        Recoger(raiz, destino, new HashSet<GameObject>(ReferenceEqualityComparer.Instance), 0, postOrden: false);
        return destino;
    }

    private static List<GameObject> RecogerPostOrden(GameObject raiz)
    {
        var destino = new List<GameObject>();
        Recoger(raiz, destino, new HashSet<GameObject>(ReferenceEqualityComparer.Instance), 0, postOrden: true);
        return destino;
    }

    private static void Recoger(
        GameObject go, List<GameObject> destino, HashSet<GameObject> visitados, int profundidad, bool postOrden)
    {
        if (profundidad > MaxProfundidad || !visitados.Add(go))
            return;
        if (!postOrden)
            destino.Add(go);
        Transform t = go.transform;
        int n = t.childCount;
        for (int i = 0; i < n; i++)
        {
            Transform? hijo = t.GetChild(i);
            if (hijo is not null)
                Recoger(hijo.gameObject, destino, visitados, profundidad + 1, postOrden);
        }
        if (postOrden)
            destino.Add(go);
    }

    // activeInHierarchy v1 no propaga padres; se comprueba la cadena de
    // Transform para no despertar hijos de un padre inactivo.
    private static bool ActivoEnJerarquia(GameObject go)
    {
        Transform? t = go.transform;
        int profundidad = 0;
        while (t is not null && profundidad++ < MaxProfundidad)
        {
            if (!t.gameObject.activeSelf)
                return false;
            t = t.parent;
        }
        return t is null;
    }
}
