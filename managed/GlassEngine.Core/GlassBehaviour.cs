using System;
using GlassEngine.Core.Interop;

namespace GlassEngine.Core;

public abstract class GlassBehaviour
{
    public ulong EntityId { get; set; }

    /// <summary>
    /// Generación de escena con la que nació la instancia (la sella
    /// <c>RuntimeBridge.CrearInstanciaScript</c>; la purga por
    /// generación re-sella a los supervivientes). 0 = sin sellar
    /// (instancia creada fuera del puente o anterior a este campo).
    /// </summary>
    public ulong Generation { get; internal set; }

    /// <summary>
    /// Ocurrencia de la clase en la entidad: la segunda instancia de
    /// la misma clase en la misma entidad lleva 1, la tercera 2, etc.
    /// Junto a EntityId, <see cref="ClassName"/> y
    /// <see cref="Generation"/> forma la identidad exacta de la
    /// instancia (clave de dedupe del puente).
    /// </summary>
    public uint Occurrence { get; internal set; }

    /// <summary>
    /// Nombre completo canónico de la clase de script (el del tipo
    /// resuelto, no el texto que pidió el llamante: «Foo» y
    /// «Ns.Foo» sellan la misma identidad).
    /// </summary>
    public string ClassName { get; internal set; } = string.Empty;

    /// <summary>True tras su OnDestroy por el puente (teardown/purga/destroy).</summary>
    internal bool Destruido { get; set; }

    private bool _started;

    public virtual void Awake() { }

    public virtual void Start() { }

    public virtual void Update(float deltaTime) { }

    /// Paso fijo (1/60 s, con acumulador): lo despacha
    /// <c>RuntimeBridge.TickAllScripts</c> antes de Update desde el
    /// bloque «FFI por lotes». Antes de ese bloque la jerarquía que
    /// el motor ticka no tenía este gancho (solo existía en la
    /// fachada <c>MonoBehaviour</c>, que no es la que se ticka).
    public virtual void FixedUpdate() { }

    /// <summary>
    /// Un evento de animación declarado en el controlador (estado o hijo
    /// de blend tree) acaba de dispararse en esta entidad. `value` y
    /// `text` son los datos opcionales del evento (null si no trae).
    /// </summary>
    public virtual void OnAnimationEvent(string name, float? value, string? text) { }

    /// <summary>
    /// La máquina de estados del Animator de esta entidad acaba de
    /// entrar en el estado `state` (al arrancar el fundido si lo hay,
    /// y también para el estado inicial al primer frame).
    /// </summary>
    public virtual void OnStateEnter(string state) { }

    /// <summary>
    /// La máquina de estados del Animator de esta entidad acaba de
    /// salir del estado `state` porque entra otro.
    /// </summary>
    public virtual void OnStateExit(string state) { }

    /// <summary>Un collider no-trigger de esta entidad empieza a tocar otro.</summary>
    public virtual void OnCollisionEnter(Collision collision) { }

    public virtual void OnControllerColliderHit(Physics.ControllerColliderHit hit) { }

    /// <summary>Cada frame mientras dos colliders no-trigger siguen en contacto.</summary>
    public virtual void OnCollisionStay(Collision collision) { }

    /// <summary>Dos colliders no-trigger dejan de tocarse.</summary>
    public virtual void OnCollisionExit(Collision collision) { }

    /// <summary>Otro collider empieza a solapar el trigger de esta entidad.</summary>
    public virtual void OnTriggerEnter(Collision collision) { }

    /// <summary>Cada frame mientras otro collider sigue dentro del trigger.</summary>
    public virtual void OnTriggerStay(Collision collision) { }

    /// <summary>Otro collider deja de solapar el trigger de esta entidad.</summary>
    public virtual void OnTriggerExit(Collision collision) { }

    /// <summary>
    /// Desactivación: en el huésped reenvía el OnDisable del
    /// MonoBehaviour envuelto si su OnEnable llegó a entregarse; en
    /// un GlassBehaviour directo lo puede sobrescribir el script.
    /// El teardown lo despacha a TODOS antes que ningún OnDestroy.
    /// </summary>
    public virtual void OnDisable() { }

    public virtual void OnDestroy() { }

    internal void StartIfNeeded()
    {
        if (!_started)
        {
            _started = true;
            Start();
        }
    }

    public Vector3 Position
    {
        get
        {
            RuntimeBridge.GetTransform(EntityId, out TransformData transform);
            return transform.Position;
        }
        set
        {
            if (RuntimeBridge.GetTransform(EntityId, out TransformData transform) == 0)
            {
                transform.Position = value;
                RuntimeBridge.SetTransform(EntityId, ref transform);
            }
        }
    }

    public Quaternion Rotation
    {
        get
        {
            RuntimeBridge.GetTransform(EntityId, out TransformData transform);
            return transform.Rotation;
        }
        set
        {
            if (RuntimeBridge.GetTransform(EntityId, out TransformData transform) == 0)
            {
                transform.Rotation = value;
                RuntimeBridge.SetTransform(EntityId, ref transform);
            }
        }
    }

    public Vector3 Scale
    {
        get
        {
            RuntimeBridge.GetTransform(EntityId, out TransformData transform);
            return transform.Scale;
        }
        set
        {
            if (RuntimeBridge.GetTransform(EntityId, out TransformData transform) == 0)
            {
                transform.Scale = value;
                RuntimeBridge.SetTransform(EntityId, ref transform);
            }
        }
    }

    protected void Log(string message)
    {
        RuntimeBridge.Log(2, $"[{GetType().Name}] {message}");
    }
}
