using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;
using GlassEngine.Core.Interop;

namespace GlassEngine.Core.Hosting;

/// <summary>Fase del enlace de un huésped con su script de Unity.</summary>
internal enum HostState
{
    /// <summary>Envuelto instanciado, sin GameObject todavía.</summary>
    Created,

    /// <summary>Enlazado al GameObject; el Awake del usuario está pendiente (D3).</summary>
    Bound,

    /// <summary>Awake del usuario ejecutado.</summary>
    Awake,

    /// <summary>Destruido o desenganchado: no reenvía nada más.</summary>
    Destroyed,

    /// <summary>Awake lanzó: sin DeliverEnable/Start/Update con estado parcial.</summary>
    Faulted,
}

/// <summary>
/// Huésped de un script de Unity (D1): es la instancia que vive en
/// <c>_instances</c> y el motor la ticka como cualquier GlassBehaviour;
/// por dentro reenvía el ciclo de vida al MonoBehaviour envuelto. Los
/// métodos del usuario se resuelven por reflexión (D7), así que también
/// recibe los <c>void Update()</c> privados que ocultan los virtuales.
/// Ninguna excepción del usuario sale de aquí (D15).
/// </summary>
internal sealed class MonoBehaviourHost : GlassBehaviour
{
    private const double ErrorSummaryPeriod = 10.0;

    // Cola de Awake diferidos, en orden de creación (D3).
    private static readonly List<MonoBehaviourHost> s_pending = new();
    private static readonly Dictionary<(string Type, string Method, string Exception), ErrorStat> s_errors = new();
    private static readonly HashSet<string> s_warnedOnce = new();
    // Una vez por proceso: ResetAll no lo reinicia a propósito.
    private static float s_frameDeltaTime = 1f / 60f;
    // Último foco despachado a OnApplicationFocus (null = aún ninguno:
    // el primer frame de Play despacha el estado inicial, como Unity
    // al ganar foco la Game View).
    private static bool? s_ultimoFoco;

    private readonly Type _type;
    private readonly MagicMethods _magic;
    private readonly Action? _update;
    private readonly Action? _fixedUpdate;
    private readonly Action? _lateUpdate;
    private bool _userStarted;
    // true entre un OnEnable entregado y su OnDisable.
    private bool _enabledDelivered;
    // El sobre serializado ya se volcó entero una vez. En Unity la
    // deserialización ocurre una sola vez, antes de que el código de
    // usuario observe la instancia; las reaplicaciones de la
    // reconciliación solo rellenan referencias que seguían a null
    // (ver SerializedFields.ApplySoloReferenciasNulas), nunca pisan
    // estado vivo fijado antes del Awake diferido.
    private bool _sobreAplicado;

    // Profundidad de aplicación de sobres en curso (.153): mientras
    // se deserializa un lote, ningún Awake de usuario corre. La
    // activación que trae el propio sobre (raíz de prefab-asset
    // escondida que la reconciliación reactiva, carga jugando,
    // [ExecuteAlways]) despertaba al host a mitad de la primera
    // pasada; la segunda pasada del lote llegaba con estado Awake
    // y se rechazaba con -3, dejando null para siempre la
    // referencia que aún no existía en la primera (HUD .151). En
    // Unity el grafo serializado entero se deserializa antes del
    // primer Awake: aquí el Awake queda diferido a la cola
    // s_pending y corre en el BeginFrame siguiente a la
    // aplicación, con el lote ya completo.
    private static int s_profundidadAplicacion;

    internal MonoBehaviourHost(Type monoBehaviourType)
    {
        _type = monoBehaviourType;
        _magic = MagicMethods.For(monoBehaviourType);
        // Si el constructor del usuario lanza, CreateScriptInstance lo
        // captura y devuelve -1 (D2).
        Wrapped = (UnityEngine.MonoBehaviour)Activator.CreateInstance(monoBehaviourType, nonPublic: true)!;
        Coroutines = new CoroutineScheduler(this);
        _update = BindAction(_magic.Update);
        _fixedUpdate = BindAction(_magic.FixedUpdate);
        _lateUpdate = BindAction(_magic.LateUpdate);
    }

    internal UnityEngine.MonoBehaviour Wrapped { get; }

    internal HostState State { get; private set; } = HostState.Created;

    // Nodo y secuencia en MonoBehaviourRegistry: quitar un host es
    // O(1) por su nodo (una List.Remove por host dejaba el teardown
    // O(n²)) y la secuencia conserva el orden de alta al recoger
    // candidatos por tipo desde el índice.
    internal System.Collections.Generic.LinkedListNode<MonoBehaviourHost>? NodoRegistro;
    internal long SecuenciaRegistro;

    internal CoroutineScheduler Coroutines { get; }

    private bool IsActiveAndEnabled => Wrapped.enabled && Wrapped.gameObject.activeInHierarchy;

    // ---------------------------------------------------------------
    // Ciclo de vida que llama el motor
    // ---------------------------------------------------------------

    /// <summary>
    /// Solo enlace (D3): GameObject, componentes, registro y cola de
    /// pendientes. El Awake del usuario corre en el siguiente BeginFrame.
    /// </summary>
    public override void Awake()
    {
        if (State != HostState.Created)
            return;

        var go = UnityEngine.GameObject.GetOrCreate(EntityId, "Entity");
        Wrapped.gameObject = go;
        Wrapped.name = _type.Name;
        Wrapped.Host = this;
        go.AddComponentInternal(Wrapped);
        State = HostState.Bound;
        MonoBehaviourRegistry.Add(this);
        s_pending.Add(this);
    }

    public override void Start() => TryStart();

    public override void FixedUpdate()
    {
        if (State != HostState.Awake)
            return;
        TryStart();
        if (_fixedUpdate is null || !_userStarted || State != HostState.Awake || !IsActiveAndEnabled)
            return;
        UnityEngine.Time.deltaTime = UnityEngine.Time.fixedDeltaTime;
        Run(_fixedUpdate, "FixedUpdate");
    }

    public override void Update(float deltaTime)
    {
        if (State != HostState.Awake)
            return;
        UnityEngine.Time.deltaTime = deltaTime;
        TryStart();
        if (_update is null || !_userStarted || State != HostState.Awake || !IsActiveAndEnabled)
            return;
        Run(_update, "Update");
    }

    /// <summary>
    /// Update de [ExecuteAlways] en modo edición. Los scripts
    /// importados son el ensamblado de runtime (el importador retira
    /// las ramas UNITY_EDITOR, donde vive el guard
    /// `if (Application.isPlaying) Awake_()`): despertar Awake/Start
    /// en Edit ejecutaría código de jugador sin sus managers
    /// [RuntimeInitializeOnLoadMethod], que solo corren al entrar en
    /// Play. En Edit solo corre Update; Awake/OnEnable/Start se
    /// difieren al primer BeginFrame de Play, como el resto.
    /// </summary>
    internal void UpdateEnEdicion(float deltaTime)
    {
        if (_update is null || State == HostState.Destroyed || !IsActiveAndEnabled)
            return;
        UnityEngine.Time.deltaTime = deltaTime;
        Run(_update, "Update");
    }

    public override void OnCollisionEnter(Collision collision) => DeliverContact(_magic.CollisionEnter, collision, "OnCollisionEnter");

    public override void OnCollisionStay(Collision collision) => DeliverContact(_magic.CollisionStay, collision, "OnCollisionStay");

    public override void OnCollisionExit(Collision collision) => DeliverContact(_magic.CollisionExit, collision, "OnCollisionExit");

    public override void OnTriggerEnter(Collision collision) => DeliverContact(_magic.TriggerEnter, collision, "OnTriggerEnter");

    public override void OnTriggerStay(Collision collision) => DeliverContact(_magic.TriggerStay, collision, "OnTriggerStay");

    public override void OnTriggerExit(Collision collision) => DeliverContact(_magic.TriggerExit, collision, "OnTriggerExit");

    public override void OnControllerColliderHit(Physics.ControllerColliderHit hit)
    {
        if (_magic.ControllerHit is not { } m)
            return;
        EnsureAwake();
        if (State != HostState.Awake)
            return;
        object?[]? args = m.Param == ContactParam.None ? null : new object?[] { new UnityEngine.ControllerColliderHit(
                hit.point, hit.normal, hit.gameObject, hit.moveDirection, hit.moveLength)
            { controller = Wrapped.gameObject.GetComponent<UnityEngine.CharacterController>() } };
        Call(m.Method, args, "OnControllerColliderHit");
    }

    /// <summary>
    /// Evento de animación (D18): llama al método del envuelto con el
    /// nombre del evento. Firmas, en orden: (), (float) si hay valor,
    /// (int) si el valor es entero, (string) si hay texto.
    /// </summary>
    public override void OnAnimationEvent(string name, float? value, string? text)
    {
        if (string.IsNullOrEmpty(name))
            return;
        EnsureAwake();
        if (State != HostState.Awake)
            return;

        MethodInfo? method;
        object?[]? args = null;
        if ((method = _magic.FindByName(name, null)) is not null)
        {
        }
        else if (value.HasValue && (method = _magic.FindByName(name, typeof(float))) is not null)
        {
            args = new object?[] { value.Value };
        }
        else if (value is { } valorEntero && IsInteger(valorEntero) && (method = _magic.FindByName(name, typeof(int))) is not null)
        {
            args = new object?[] { (int)valorEntero };
        }
        else if (text is not null && (method = _magic.FindByName(name, typeof(string))) is not null)
        {
            args = new object?[] { text };
        }
        else
        {
            WarnOnce($"anim|{_type.FullName}|{name}",
                $"El evento de animación '{name}' no tiene receptor en '{_type.Name}' (se admite (), (float), (int) o (string)).");
            return;
        }

        Call(method!, args, name);
    }

    /// <summary>True si el valor no tiene parte fraccionaria (para elegir la firma (int) de un evento).</summary>
    private static bool IsInteger(float v) => float.IsFinite(v) && v == MathF.Truncate(v);

    /// <summary>
    /// Fase 1 del teardown: OnDisable del usuario si su OnEnable
    /// llegó a entregarse (idempotente vía _enabledDelivered; el
    /// OnDestroy posterior no lo repite).
    /// </summary>
    public override void OnDisable()
    {
        if (State == HostState.Awake)
            DeliverDisable();
    }

    /// <summary>
    /// OnDisable y OnDestroy del usuario (solo si llegó a despertar,
    /// como en Unity), StopAll y desregistro.
    /// </summary>
    public override void OnDestroy()
    {
        HostState previous = State;
        if (previous == HostState.Destroyed)
            return;
        State = HostState.Destroyed;
        Destruido = true;
        Coroutines.StopAll();

        if (previous == HostState.Awake)
        {
            DeliverDisable();
            if (_magic.OnDestroy is { } onDestroy)
                Call(onDestroy, null, "OnDestroy");
            // Por si OnDestroy arrancó alguna.
            Coroutines.StopAll();
        }

        Unbind(previous);
    }

    /// <summary>
    /// OnDestroy de teardown/purga en bloque: como
    /// <see cref="OnDestroy"/> pero SIN desregistro por objeto
    /// (MonoBehaviourRegistry.Remove / RemoveComponentInternal son
    /// O(n) por huésped y el teardown de una escena entera quedaba
    /// O(n²)): el llamante limpia los registros en bloque tras la
    /// pasada y marca los wrappers. Aquí solo se corta el enlace
    /// huésped↔envuelto y se marca el envuelto destruido.
    /// </summary>
    internal void DestruirEnBloque()
    {
        HostState previous = State;
        if (previous == HostState.Destroyed)
            return;
        State = HostState.Destroyed;
        Destruido = true;
        Coroutines.StopAll();

        if (previous == HostState.Awake)
        {
            DeliverDisable();
            if (_magic.OnDestroy is { } onDestroy)
                Call(onDestroy, null, "OnDestroy");
            Coroutines.StopAll();
        }

        if (ReferenceEquals(Wrapped.Host, this))
            Wrapped.Host = null;
        Wrapped.MarcarDestruido();
    }

    /// <summary>True si sigue en la cola de Awake diferidos.</summary>
    internal static bool HayPendientes => s_pending.Count > 0;

    /// <summary>Foto de la cola de Awake diferidos (teardown/purga).</summary>
    internal static List<MonoBehaviourHost> FotoPendientes() => new(s_pending);

    /// <summary>
    /// Limpieza en bloque de la cola de pendientes conservando solo
    /// los huéspedes que no estén en <paramref name="condenados"/>
    /// (supervivientes de una purga y altas durante los callbacks).
    /// Un solo RemoveAll, sin Remove por objeto.
    /// </summary>
    internal static void LimpiarPendientesEnBloque(HashSet<MonoBehaviourHost> condenados)
        => s_pending.RemoveAll(condenados.Contains);

    // ---------------------------------------------------------------
    // API interna del huésped
    // ---------------------------------------------------------------

    /// <summary>
    /// Aplica el sobre de ApplyScriptData (D16): nombre, tag y estado
    /// activo, y también los "fields" sobre el MonoBehaviour envuelto (C0b).
    /// </summary>
    internal int ApplyScriptData(ReadOnlySpan<byte> jsonUtf8)
    {
        if (State == HostState.Awake)
            return -3;
        if (State != HostState.Bound)
            return -1;

        string? name = null;
        string? tag = null;
        bool? active = null;
        JsonElement? fields = null;
        try
        {
            var reader = new Utf8JsonReader(jsonUtf8);
            using JsonDocument doc = JsonDocument.ParseValue(ref reader);
            JsonElement root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
                return -2;
            if (root.TryGetProperty("v", out JsonElement v)
                && (v.ValueKind != JsonValueKind.Number || !v.TryGetInt32(out int version) || version != 1))
                return -2;
            if (root.TryGetProperty("name", out JsonElement n) && n.ValueKind == JsonValueKind.String)
                name = n.GetString();
            if (root.TryGetProperty("tag", out JsonElement t) && t.ValueKind == JsonValueKind.String)
                tag = t.GetString();
            if (root.TryGetProperty("active", out JsonElement a))
            {
                if (a.ValueKind == JsonValueKind.True)
                    active = true;
                else if (a.ValueKind == JsonValueKind.False)
                    active = false;
            }
            if (root.TryGetProperty("fields", out JsonElement f) && f.ValueKind == JsonValueKind.Object)
                fields = f.Clone();
        }
        catch (JsonException)
        {
            return -2;
        }

        s_profundidadAplicacion++;
        try
        {
        if (!_sobreAplicado)
        {
            _sobreAplicado = true;
            // Campos ANTES de aplicar `active`: ApplyHostInit puede
            // reactivar el objeto (SetActive(true)) y eso despierta el
            // Awake del usuario en el acto (NotifyActiveChanged ->
            // EnsureAwake). En Unity la deserialización completa precede
            // a Awake; despertar antes dejaba los campos serializados
            // en null dentro de Awake/Start y la reaplicación posterior
            // se rechazaba por ya despierto (-3): NRE deterministas de
            // HUD al entrar en Play con instancias frescas (.142).
            if (fields.HasValue)
                SerializedFields.Apply(Wrapped, fields.Value, WarnOnce);
            Wrapped.gameObject.ApplyHostInit(name, tag, active);
        }
        else if (fields.HasValue)
        {
            // Reaplicación de reconciliación: nombre/tag/activo ya
            // son estado vivo y los campos solo rellenan referencias
            // a null. Sin esto, un objeto de pool inactivo cuyo
            // Initialise manual fijó su clave de identidad antes del
            // Awake diferido la veía revertida a la autorada y la
            // siguiente Initialise reentraba en la jerarquía hasta
            // agotar la pila (DemoFacility .142).
            SerializedFields.ApplySoloReferenciasNulas(
                Wrapped, fields.Value, WarnOnce);
        }
        }
        finally
        {
            s_profundidadAplicacion--;
        }
        return 0;
    }

    /// <summary>
    /// Despierta ya al usuario si sigue pendiente y su GameObject está
    /// activo. Lo usan las entradas que llegan antes del BeginFrame
    /// (contacto, clic, evento de animación) y SetActive(true). En
    /// Edit no despierta scripts normales: como en Unity, su
    /// Awake/OnEnable solo corre en Play (salvo
    /// [ExecuteAlways]/[ExecuteInEditMode]); despertarlo al aplicar
    /// el sobre de escena en Edit inicializaba managers fuera de
    /// Play y su proxy de corrutinas nacía sin planificador.
    /// </summary>
    internal void EnsureAwake()
    {
        // Deserializando un sobre/lote: Awake diferido a BeginFrame
        // (ver s_profundidadAplicacion). Sin esto la segunda pasada
        // del lote se rechazaba con -3 y la referencia tardía
        // quedaba null en Awake/Start.
        if (s_profundidadAplicacion > 0)
        {
            // Garantizar el Awake diferido: si el host no esta en
            // la cola de pendientes, entra ahora (peces .153).
            if (State == HostState.Bound && !s_pending.Contains(this))
                s_pending.Add(this);
            return;
        }
        if (State == HostState.Bound
            && Wrapped.gameObject.activeInHierarchy
            && (UnityEngine.Application.isPlaying || CicloVidaCodigo.EjecutaEnEdicion(Wrapped)))
            RunAwake();
    }

    /// <summary>Start del usuario si está despierto, activo y habilitado (D4); si no, se reintenta.</summary>
    internal void TryStart()
    {
        if (_userStarted || State != HostState.Awake || !IsActiveAndEnabled)
            return;
        _userStarted = true;
        if (_magic.Start is not { } start)
            return;
        object? result = Call(start, null, "Start");
        if (result is IEnumerator routine && State == HostState.Awake)
            Coroutines.Start(routine, null);
    }

    internal void RunLateUpdate()
    {
        if (State != HostState.Awake)
            return;
        TryStart();
        if (_lateUpdate is null || !_userStarted || State != HostState.Awake || !IsActiveAndEnabled)
            return;
        Run(_lateUpdate, "LateUpdate");
    }

    /// <summary>SetActive del GameObject (D13): OnEnable/OnDisable y StopAll al desactivar.</summary>
    internal void NotifyActiveChanged(bool active)
    {
        if (State == HostState.Destroyed)
            return;

        if (active)
        {
            if (State == HostState.Bound)
            {
                // Awake y OnEnable síncronos, como al activar en Unity.
                EnsureAwake();
                return;
            }
            if (State == HostState.Awake && Wrapped.enabled)
                DeliverEnable();
        }
        else
        {
            Coroutines.StopAll();
            if (State == HostState.Awake)
                DeliverDisable();
        }
    }

    /// <summary>Behaviour.enabled (D13): las corrutinas siguen vivas.</summary>
    internal void NotifyEnabledChanged(bool enabled)
    {
        if (State != HostState.Awake || !Wrapped.gameObject.activeInHierarchy)
            return;
        if (enabled)
            DeliverEnable();
        else
            DeliverDisable();
    }

    // ---------------------------------------------------------------
    // Ganchos de TickAllScripts (D5, §3)
    // ---------------------------------------------------------------

    /// <summary>
    /// Gancho 1: EndOfFrame del frame anterior, avance de Time, Awake
    /// diferidos en orden de creación y Start de los hosts de la foto.
    /// </summary>
    internal static void BeginFrame(IReadOnlyList<GlassBehaviour> snapshot, float dt)
    {
        CoroutineScheduler.AdvancePhase(Phase.EndOfFrame);
        for (int i = 0; i < snapshot.Count; i++)
        {
            if (snapshot[i] is MonoBehaviourHost h && h.State != HostState.Destroyed)
                h.SafePump(Phase.EndOfFrame);
        }
        CicloVidaCodigo.BombearFinFrame();

        UnityEngine.Time.BeginFrame(dt);
        s_frameDeltaTime = dt;

        // OnApplicationFocus(bool) de Unity: al ganar/perder foco el
        // jugador (en el editor, la Game View). Sin esto un script
        // que pausa o captura el cursor según foco nunca se enteraba.
        bool foco = UnityEngine.Application.isFocused;
        if (s_ultimoFoco != foco)
        {
            s_ultimoFoco = foco;
            for (int i = 0; i < snapshot.Count; i++)
            {
                if (snapshot[i] is MonoBehaviourHost h
                    && h.State == HostState.Awake
                    && h._magic.OnApplicationFocus is { } metodo)
                    h.Call(metodo, new object?[] { foco }, "OnApplicationFocus");
            }
        }
        // Callbacks started/performed/canceled del Input System.
        UnityEngine.InputSystem.RegistroAcciones.PollTodas();

        // Por índice: un Awake puede crear hosts nuevos, que se despiertan
        // en esta misma pasada (como un Instantiate en Unity).
        for (int i = 0; i < s_pending.Count; i++)
        {
            MonoBehaviourHost h = s_pending[i];
            if (h.State != HostState.Bound || !h.Wrapped.gameObject.activeInHierarchy)
                continue;
            try
            {
                h.RunAwake();
            }
            catch (Exception ex)
            {
                LogError($"Error interno despertando '{h._type.Name}': {ex.GetType().Name}: {ex.Message}");
            }
        }
        s_pending.RemoveAll(static h => h.State != HostState.Bound);

        // [RuntimeInitializeOnLoadMethod] AfterSceneLoad: tras los
        // Awake/OnEnable de la escena y antes del primer Start, como
        // en Unity. Al final del frame ya sería tarde para los Start.
        try
        {
            RuntimeInitHooks.EjecutarAfterSceneLoadSiPendiente((nivel, mensaje) => RuntimeBridge.Log(nivel, mensaje));
        }
        catch (Exception ex)
        {
            LogError($"Error interno en AfterSceneLoad: {ex.GetType().Name}: {ex.Message}");
        }

        for (int i = 0; i < snapshot.Count; i++)
        {
            if (snapshot[i] is not MonoBehaviourHost h || h.State == HostState.Destroyed)
                continue;
            try
            {
                h.StartIfNeeded();
            }
            catch (Exception ex)
            {
                LogError($"Error interno en Start de '{h._type.Name}': {ex.GetType().Name}: {ex.Message}");
            }
        }

        // Componentes de código añadidos fuera de Play (proxies de
        // managers de [RuntimeInitializeOnLoadMethod] cargados en
        // Edit): despiertan antes del primer Update jugando.
        try
        {
            CicloVidaCodigo.FlushPendientesSinJugar();
        }
        catch (Exception ex)
        {
            LogError($"Error interno despertando pendientes sin jugar: {ex.GetType().Name}: {ex.Message}");
        }

        // Start diferido de MonoBehaviour añadidos por código (PS-7).
        try
        {
            CicloVidaCodigo.FlushStart();
        }
        catch (Exception ex)
        {
            LogError($"Error interno en FlushStart de ciclo de vida: {ex.GetType().Name}: {ex.Message}");
        }
    }

    /// <summary>Gancho 2, tras cada paso fijo: bomba Fixed con deltaTime = fixedDeltaTime.</summary>
    internal static void AfterFixedStep(IReadOnlyList<GlassBehaviour> snapshot)
    {
        UnityEngine.Time.deltaTime = UnityEngine.Time.fixedDeltaTime;
        CoroutineScheduler.AdvancePhase(Phase.Fixed);
        for (int i = 0; i < snapshot.Count; i++)
        {
            if (snapshot[i] is MonoBehaviourHost h && h.State != HostState.Destroyed)
                h.SafePump(Phase.Fixed);
        }
        CicloVidaCodigo.BombearFijo();
        UnityEngine.Time.deltaTime = s_frameDeltaTime;
    }

    /// <summary>Gancho 3, tras todos los Update: bomba Update y luego LateUpdate de todos.</summary>
    internal static void AfterUpdates(IReadOnlyList<GlassBehaviour> snapshot)
    {
        CicloVidaCodigo.DespacharUpdateCodigo();
        CoroutineScheduler.AdvancePhase(Phase.Update);
        for (int i = 0; i < snapshot.Count; i++)
        {
            if (snapshot[i] is MonoBehaviourHost h && h.State != HostState.Destroyed)
                h.SafePump(Phase.Update);
        }

        for (int i = 0; i < snapshot.Count; i++)
        {
            if (snapshot[i] is not MonoBehaviourHost h || h.State == HostState.Destroyed)
                continue;
            try
            {
                h.RunLateUpdate();
            }
            catch (Exception ex)
            {
                LogError($"Error interno en LateUpdate de '{h._type.Name}': {ex.GetType().Name}: {ex.Message}");
            }
        }
        CicloVidaCodigo.BombearUpdateYLate();
    }

    /// <summary>
    /// Reinicia el estado estático del huésped (al sustituir el
    /// ensamblado del proyecto). Los hosts que sigan vivos se desenganchan
    /// sin callbacks de usuario: sus tipos pertenecen al ensamblado viejo.
    /// </summary>
    internal static void ResetAll()
    {
        int detached = 0;
        foreach (MonoBehaviourHost h in MonoBehaviourRegistry.All)
        {
            if (h.State == HostState.Destroyed)
                continue;
            HostState previous = h.State;
            h.State = HostState.Destroyed;
            h.Destruido = true;
            h.Coroutines.StopAll();
            h.Unbind(previous);
            detached++;
        }
        if (detached > 0)
            LogWarn($"ResetAll: {detached} huéspedes seguían vivos y se han desenganchado sin OnDestroy.");

        // _instances y su índice de identidad también se vacían en
        // bloque: sin esto, handles del ensamblado viejo seguían
        // tickando/deduplicando contra tipos ya sustituidos.
        RuntimeBridge.VaciarRegistroInstancias();
        s_pending.Clear();
        CicloVidaCodigo.Reset();
        MonoBehaviourRegistry.Clear();
        s_errors.Clear();
        s_warnedOnce.Clear();
        s_frameDeltaTime = 1f / 60f;
        FacadeContact.Reset();
        CoroutineScheduler.ResetGlobal();
        UnityEngine.GameObject.ClearEntityMap();
    }

    // ---------------------------------------------------------------
    // Internos
    // ---------------------------------------------------------------

    private void RunAwake()
    {
        // El estado cambia antes de llamar: un EnsureAwake reentrante no repite.
        State = HostState.Awake;
        if (_magic.Awake is { } awake)
            Call(awake, null, "Awake");
        if (State == HostState.Awake && IsActiveAndEnabled)
            DeliverEnable();
    }

    private void DeliverEnable()
    {
        if (_enabledDelivered)
            return;
        _enabledDelivered = true;
        if (_magic.OnEnable is { } onEnable)
            Call(onEnable, null, "OnEnable");
    }

    private void DeliverDisable()
    {
        if (!_enabledDelivered)
            return;
        _enabledDelivered = false;
        if (_magic.OnDisable is { } onDisable)
            Call(onDisable, null, "OnDisable");
    }

    private void DeliverContact(ContactMethod? contact, Collision collision, string message)
    {
        if (contact is not { } m)
            return;
        EnsureAwake();
        if (State != HostState.Awake)
            return;

        object?[]? args;
        switch (m.Param)
        {
            case ContactParam.Collision:
                args = new object?[] { FacadeContact.ToFacade(collision, Wrapped.gameObject.EntityId) };
                break;
            case ContactParam.Collider:
            {
                UnityEngine.GameObject? other = collision.gameObject;
                args = new object?[] { FacadeContact.ColliderOf(other?.EntityId ?? 0, other?.name) };
                break;
            }
            default:
                args = null;
                break;
        }

        object? result = Call(m.Method, args, message);
        if (result is IEnumerator routine && State == HostState.Awake)
            Coroutines.Start(routine, null);
    }

    private void Unbind(HostState previous)
    {
        MonoBehaviourRegistry.Remove(this);
        if (ReferenceEquals(Wrapped.Host, this))
            Wrapped.Host = null;
        if (previous != HostState.Created)
            Wrapped.gameObject.RemoveComponentInternal(Wrapped);
        // El wrapper queda desregistrado y marcado destruido
        // (fake-null) también por la vía DestroyScriptInstance.
        Wrapped.MarcarDestruido();
    }

    private void SafePump(Phase phase)
    {
        try
        {
            Coroutines.Pump(phase);
        }
        catch (Exception ex)
        {
            ReportException($"corrutinas ({phase})", ex);
        }
    }

    private Action? BindAction(MethodInfo? method)
    {
        if (method is null)
            return null;
        if (method.ReturnType == typeof(void))
        {
            try
            {
                return (Action)Delegate.CreateDelegate(typeof(Action), Wrapped, method);
            }
            catch (Exception ex) when (ex is ArgumentException or MethodAccessException)
            {
                // Se cae a Invoke.
            }
        }
        UnityEngine.MonoBehaviour target = Wrapped;
        return () => method.Invoke(target, null);
    }

    private static readonly bool s_logLifecycle =
        Environment.GetEnvironmentVariable("GLASS_LOG_LIFECYCLE") == "1";

    private object? Call(MethodInfo method, object?[]? args, string what)
    {
        if (s_logLifecycle)
            LogError($"[LIFECYCLE] {_type.FullName}.{what} entidad={EntityId}");
        try
        {
            return method.Invoke(Wrapped, args);
        }
        catch (Exception ex)
        {
            ReportException(what, ex);
            if (what == "Awake")
                State = HostState.Faulted;
            return null;
        }
    }

    private static readonly bool s_logFrame =
        Environment.GetEnvironmentVariable("GLASS_FRAME_LOG") is not null;

    private void Run(Action action, string what)
    {
        if (s_logLifecycle)
            LogError($"[LIFECYCLE] {_type.FullName}.{what} entidad={EntityId}");
        long t0 = s_logFrame ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        try
        {
            action();
        }
        catch (Exception ex)
        {
            ReportException(what, ex);
        }
        if (s_logFrame)
        {
            double ms = (System.Diagnostics.Stopwatch.GetTimestamp() - t0)
                * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
            if (ms > 100.0)
                LogWarn($"[frame-lento] {_type.FullName}.{what} entidad={EntityId} {ms:F0}ms");
        }
    }

    /// <summary>
    /// D15: la primera aparición de (tipo, método, excepción) sale
    /// completa; las repeticiones se resumen como mucho cada <see cref="ErrorSummaryPeriod"/> segundos de reloj real,
    /// con un único resumen por clave que acumula las repeticiones.
    /// </summary>
    private void ReportException(string what, Exception ex)
    {
        // Las excepciones de método invocado por reflexión llegan envueltas.
        if (ex is System.Reflection.TargetInvocationException { InnerException: { } inner })
            ex = inner;

        string typeName = _type.FullName ?? _type.Name;
        Type exType = ex.GetType();
        var key = (Type: typeName, Method: what, Exception: exType.FullName ?? exType.Name);
        long now = System.Diagnostics.Stopwatch.GetTimestamp();

        string message = string.Empty;
        lock (s_errors)
        {
            if (!s_errors.TryGetValue(key, out ErrorStat? stat))
            {
                // Primera aparición: se emite completa y se abre la ventana de resumen.
                s_errors[key] = new ErrorStat { Count = 0, LastSummaryTimestamp = now };
                // Stack acotado como Unity: sin él un NRE de inventario
                // es indiagnosticable. Solo primeras líneas.
                string stack = ex.StackTrace ?? string.Empty;
                string[] lineas = stack.Split('\n');
                if (lineas.Length > 8) stack = string.Join("\n", lineas[..8]);
                message = $"[{typeName}] excepción en {what}: {ex.GetType().Name}: {ex.Message}\n{stack}";
            }
            else
            {
                stat.Count++;
                double elapsed = (now - stat.LastSummaryTimestamp)
                    / (double)System.Diagnostics.Stopwatch.Frequency;
                if (elapsed >= ErrorSummaryPeriod)
                {
                    message = $"[{typeName}] {key.Exception} en {what} repetida "
                        + $"{stat.Count} veces en los últimos {elapsed:F1} s";
                    stat.Count = 0;
                    stat.LastSummaryTimestamp = now;
                }
            }
        }

        // Se emite fuera del lock para no retener s_errors durante el log.
        // Excepción de script: origen script (pausa con Error Pause).
        if (message.Length > 0)
            RuntimeBridge.LogScriptError(message);
    }

    /// <summary>
    /// Emite <paramref name="mensaje"/> como aviso solo la primera vez que
    /// aparece <paramref name="clave"/> en todo el proceso.
    /// </summary>
    private static void WarnOnce(string clave, string mensaje)
    {
        bool nueva;
        lock (s_warnedOnce)
        {
            nueva = s_warnedOnce.Add(clave);
        }

        if (nueva)
            RuntimeBridge.Log(3, mensaje);
    }

    private static void LogError(string mensaje)
    {
        RuntimeBridge.Log(4, mensaje);
    }

    private static void LogWarn(string mensaje)
    {
        RuntimeBridge.Log(3, mensaje);
    }

    /// <summary>
    /// Estado de deduplicación de una clave (tipo, método, excepción):
    /// repeticiones desde el último resumen y marca de tiempo de ese resumen
    /// (en ticks de <see cref="System.Diagnostics.Stopwatch"/>).
    /// </summary>
    private sealed class ErrorStat
    {
        public int Count;
        public long LastSummaryTimestamp;
    }
}
