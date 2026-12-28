using System;
using System.Collections.Generic;
using GlassEngine.Core;

namespace UnityEngine;

    /// <summary>
    /// Caja alineada a los ejes en espacio de mundo (la de Unity):
    /// centro y tamaño, con min/max y extents derivados.
    /// </summary>
    public struct Bounds
    {
        private Vector3 _centro;
        private Vector3 _tamano;

        public Bounds(Vector3 center, Vector3 size)
        {
            _centro = center;
            _tamano = new Vector3(Mathf.Abs(size.x), Mathf.Abs(size.y), Mathf.Abs(size.z));
        }

        public Vector3 center { get => _centro; set => _centro = value; }
        public Vector3 size { get => _tamano; set => _tamano = value; }
        public Vector3 extents { get => _tamano * 0.5f; set => _tamano = value * 2f; }
        public Vector3 min { get => _centro - extents; set => SetMinMax(value, max); }
        public Vector3 max { get => _centro + extents; set => SetMinMax(min, value); }

        public void SetMinMax(Vector3 min, Vector3 max)
        {
            _centro = (min + max) * 0.5f;
            _tamano = new Vector3(
                Mathf.Abs(max.x - min.x),
                Mathf.Abs(max.y - min.y),
                Mathf.Abs(max.z - min.z));
        }

        /// <summary>Punto de la caja más cercano al dado, como en Unity.</summary>
        public Vector3 ClosestPoint(Vector3 point) => new(
            Math.Clamp(point.x, min.x, max.x),
            Math.Clamp(point.y, min.y, max.y),
            Math.Clamp(point.z, min.z, max.z));

        /// <summary>Distancia al cuadrado a la caja (0 dentro), como en Unity.</summary>
        public float SqrDistance(Vector3 point)
        {
            Vector3 d = ClosestPoint(point) - point;
            return d.sqrMagnitude;
        }

        public bool Contains(Vector3 point)
            => point.x >= min.x && point.x <= max.x
            && point.y >= min.y && point.y <= max.y
            && point.z >= min.z && point.z <= max.z;

        public bool Intersects(Bounds other)
            => min.x <= other.max.x && max.x >= other.min.x
            && min.y <= other.max.y && max.y >= other.min.y
            && min.z <= other.max.z && max.z >= other.min.z;

        public void Encapsulate(Bounds bounds)
        {
            Encapsulate(bounds.min);
            Encapsulate(bounds.max);
        }

        public void Expand(float amount) => extents += new Vector3(amount, amount, amount) * 0.5f;
        public void Expand(Vector3 amount) => extents += amount * 0.5f;

        public void Encapsulate(Vector3 point)
        {
            Vector3 nuevoMin = new(
                Mathf.Min(min.x, point.x), Mathf.Min(min.y, point.y), Mathf.Min(min.z, point.z));
            Vector3 nuevoMax = new(
                Mathf.Max(max.x, point.x), Mathf.Max(max.y, point.y), Mathf.Max(max.z, point.z));
            SetMinMax(nuevoMin, nuevoMax);
        }

        /// <summary>
        /// Bounds de mundo de una caja LOCAL (centro y tamaño en el
        /// espacio del transform): transforma las 8 esquinas con la
        /// escala de mundo, la rotación y la posición del transform.
        /// </summary>
        internal static Bounds DesdeCajaLocal(Transform t, Vector3 centroLocal, Vector3 tamanoLocal)
        {
            Vector3 escala = t.lossyScale;
            Vector3 mitad = new(
                tamanoLocal.x * escala.x * 0.5f,
                tamanoLocal.y * escala.y * 0.5f,
                tamanoLocal.z * escala.z * 0.5f);
            Vector3 centroMundo = t.position + t.rotation * new Vector3(
                centroLocal.x * escala.x, centroLocal.y * escala.y, centroLocal.z * escala.z);
            Vector3 min = new(float.MaxValue, float.MaxValue, float.MaxValue);
            Vector3 max = new(float.MinValue, float.MinValue, float.MinValue);
            for (int i = 0; i < 8; i++)
            {
                Vector3 esquina = new(
                    (i & 1) == 0 ? -mitad.x : mitad.x,
                    (i & 2) == 0 ? -mitad.y : mitad.y,
                    (i & 4) == 0 ? -mitad.z : mitad.z);
                Vector3 p = centroMundo + t.rotation * esquina;
                min = new Vector3(Mathf.Min(min.x, p.x), Mathf.Min(min.y, p.y), Mathf.Min(min.z, p.z));
                max = new Vector3(Mathf.Max(max.x, p.x), Mathf.Max(max.y, p.y), Mathf.Max(max.z, p.z));
            }
            return new Bounds((min + max) * 0.5f, max - min);
        }

        public override string ToString() => $"Center: {center}, Extents: {extents}";
    }

    /// <summary>
    /// Base de collider de la fachada. Las formas concretas (BoxCollider,
    /// SphereCollider, CapsuleCollider, MeshCollider) derivan de ella, de modo
    /// que GetComponent&lt;Collider&gt;() devuelve la primera forma añadida.
    /// </summary>
    public class Collider : Component
    {
        /// <summary>Si es true, el collider solo detecta solapes (trigger).</summary>
        public bool isTrigger { get; set; }

        private bool _enabledLocal = true;

        /// <summary>
        /// Si el collider participa en la física (Collider.enabled de
        /// Unity): deshabilitado no colisiona, no frena al personaje y
        /// las consultas (raycast/overlap) lo ignoran. Envuelve todos
        /// los colliders nativos de la entidad (la fachada no distingue
        /// colliders individuales de una misma entidad). Sin cuerpo
        /// nativo manda el valor local, como en el resto de la fachada.
        /// </summary>
        public bool enabled
        {
            get => GlassEngine.Core.RuntimeBridge.GetCollidersEnabled(EntityId) ?? _enabledLocal;
            set
            {
                _enabledLocal = value;
                GlassEngine.Core.RuntimeBridge.SetCollidersEnabled(EntityId, value);
            }
        }

        /// <summary>
        /// El Rigidbody al que pertenece este collider: el primero que se
        /// encuentra subiendo la jerarquía (compound colliders incluidos),
        /// o null si ninguno. Como en Unity.
        /// </summary>
        public Rigidbody? attachedRigidbody
        {
            get
            {
                for (Transform? t = transform; t is not null; t = t.parent)
                {
                    var rb = Physics.EnvolverRigidbody(t.gameObject.EntityId);
                    if (rb is not null)
                        return rb;
                }
                return null;
            }
        }

        /// <summary>Distancia de contacto del collider (defecto Unity 0.01; respaldo local v1).</summary>
        public float contactOffset { get; set; } = 0.01f;

        /// <summary>Si genera contactos para Physics.ContactEvent (respaldo local v1).</summary>
        public bool providesContacts { get; set; }

        /// <summary>Si sus contactos son modificables (respaldo local v1).</summary>
        public bool hasModifiableContacts { get; set; }

        private int _layerOverridePriority;
        private int _includeLayers;
        private int _excludeLayers;

        /// <summary>
        /// Prioridad ante decisiones de capas en conflicto entre los
        /// dos colliders del par (Unity): si ambos usan override y
        /// discrepan, manda la prioridad mayor; a igual prioridad no
        /// hay contacto. Conectada al filtro nativo por par (aplica a todos
        /// los colliders nativos de la entidad). Sin cuerpo nativo manda el valor
        /// local.
        /// </summary>
        public int layerOverridePriority
        {
            get
            {
                if (GlassEngine.Core.RuntimeBridge.ColliderGetLayerOverridePriority(
                        EntityId, 0, out int priority))
                    _layerOverridePriority = priority;
                return _layerOverridePriority;
            }
            set
            {
                _layerOverridePriority = value;
                // La fachada es por entidad: aplica a todos sus
                // colliders nativos, no solo al índice 0.
                for (uint i = 0; i < 64; i++)
                    if (!GlassEngine.Core.RuntimeBridge.ColliderSetLayerOverridePriority(
                            EntityId, i, value))
                        break;
            }
        }

        /// <summary>
        /// Capas ADICIONALES a la matriz de colisión que este
        /// collider puede contactar (Unity). Defecto 0 = sin
        /// override, manda la matriz; no es una lista blanca.
        /// Conectada al filtro nativo por par, todos los
        /// colliders de la entidad. Sin cuerpo nativo manda el local.
        /// </summary>
        public LayerMask includeLayers
        {
            get
            {
                long v = GlassEngine.Core.RuntimeBridge.ColliderGetIncludeLayers(EntityId, 0);
                if (v >= 0) _includeLayers = (int)(uint)v;
                return new LayerMask { value = _includeLayers };
            }
            set
            {
                _includeLayers = value.value;
                for (uint i = 0; i < 64; i++)
                    if (!GlassEngine.Core.RuntimeBridge.ColliderSetIncludeLayers(
                            EntityId, i, (uint)value.value))
                        break;
            }
        }

        /// <summary>
        /// Capas que este collider no contacta aunque la matriz o el
        /// include las permitan (excluir manda sobre incluir).
        /// Defecto 0. Conectada al filtro nativo por par, todos los
        /// colliders de la entidad.
        /// </summary>
        public LayerMask excludeLayers
        {
            get
            {
                long v = GlassEngine.Core.RuntimeBridge.ColliderGetExcludeLayers(EntityId, 0);
                if (v >= 0) _excludeLayers = (int)(uint)v;
                return new LayerMask { value = _excludeLayers };
            }
            set
            {
                _excludeLayers = value.value;
                for (uint i = 0; i < 64; i++)
                    if (!GlassEngine.Core.RuntimeBridge.ColliderSetExcludeLayers(
                            EntityId, i, (uint)value.value))
                        break;
            }
        }

        /// <summary>
        /// Material físico compartido. Asignarlo lo aplica de verdad
        /// al collider nativo (índice 0: la fachada no distingue
        /// colliders individuales de una misma entidad); null limpia
        /// al defecto. Leerlo devuelve el material nativo envuelto,
        /// o null si resuelve por defecto.
        /// </summary>
        public PhysicsMaterial? sharedMaterial
        {
            get
            {
                uint id = GlassEngine.Core.RuntimeBridge.ColliderGetSharedMaterial(EntityId, 0);
                return id == 0 ? null : new PhysicsMaterial(id);
            }
            set
            {
                uint id = value?.AsegurarNativo() ?? 0;
                GlassEngine.Core.RuntimeBridge.ColliderSetSharedMaterial(EntityId, 0, id);
            }
        }

        /// <summary>
        /// Material de instancia: la primera lectura clona el
        /// material efectivo en el motor y re-apunta el collider
        /// (después, sharedMaterial devuelve esa instancia);
        /// escribirlo asigna como compartido.
        /// </summary>
        public PhysicsMaterial? material
        {
            get
            {
                uint id = GlassEngine.Core.RuntimeBridge.ColliderGetMaterial(EntityId, 0);
                return id == 0 ? null : new PhysicsMaterial(id);
            }
            set => sharedMaterial = value;
        }

        /// <summary>Punto de la caja envolvente más cercano a la posición.</summary>
        public Vector3 ClosestPointOnBounds(Vector3 position)
        {
            Bounds b = bounds;
            return new Vector3(
                System.Math.Clamp(position.x, b.min.x, b.max.x),
                System.Math.Clamp(position.y, b.min.y, b.max.y),
                System.Math.Clamp(position.z, b.min.z, b.max.z));
        }

        /// <summary>
        /// Punto del collider más cercano a la posición. La base cae
        /// a la caja envolvente; SphereCollider lo calcula exacto.
        /// Si la posición está dentro, se devuelve tal cual.
        /// </summary>
        public virtual Vector3 ClosestPoint(Vector3 position) => ClosestPointOnBounds(position);

        /// <summary>
        /// Lanza un rayo que solo puede impactar este collider.
        /// Reutiliza Physics.RaycastAll y filtra por este collider
        /// (coste de una consulta completa, declarado).
        /// </summary>
        public bool Raycast(Ray ray, out RaycastHit hitInfo, float maxDistance)
        {
            foreach (RaycastHit hit in Physics.RaycastAll(ray.origin, ray.direction, maxDistance))
            {
                if (hit.collider is not null && hit.collider.EntityId == EntityId)
                {
                    hitInfo = hit;
                    return true;
                }
            }
            hitInfo = default;
            return false;
        }

        /// <summary>
        /// La caja de mundo del collider. La base no tiene forma:
        /// tamaño cero en la posición. Cada forma la calcula de su
        /// centro y su tamaño, como Unity.
        /// </summary>
        public virtual Bounds bounds => new(transform.position, Vector3.zero);
    }

    /// <summary>Collider esférico. Defectos de Unity: centro cero, radio 0.5.</summary>
    public class SphereCollider : Collider
    {
        public Vector3 center { get; set; } = Vector3.zero;
        public float radius { get; set; } = 0.5f;

        public override Bounds bounds
        {
            get
            {
                Vector3 escala = transform.lossyScale;
                float r = radius * Mathf.Max(Mathf.Abs(escala.x),
                    Mathf.Max(Mathf.Abs(escala.y), Mathf.Abs(escala.z)));
                Vector3 centroMundo = transform.position + transform.rotation * new Vector3(
                    center.x * escala.x, center.y * escala.y, center.z * escala.z);
                return new Bounds(centroMundo, new Vector3(r * 2f, r * 2f, r * 2f));
            }
        }

        /// <summary>Punto exacto de la esfera más cercano a la posición.</summary>
        public override Vector3 ClosestPoint(Vector3 position)
        {
            Bounds b = bounds;
            Vector3 centro = b.center;
            float r = b.extents.x;
            Vector3 delta = position - centro;
            float distancia = delta.magnitude;
            if (distancia <= r || distancia == 0f)
                return position;
            return centro + delta / distancia * r;
        }
    }

    /// <summary>
    /// Collider de cápsula. Defectos de Unity: centro cero, radio 0.5, altura 1,
    /// dirección 1 (eje Y). direction: 0 = X, 1 = Y, 2 = Z.
    /// </summary>
    public class CapsuleCollider : Collider
    {
        public Vector3 center { get; set; } = Vector3.zero;
        public float radius { get; set; } = 0.5f;
        public float height { get; set; } = 1f;
        public int direction { get; set; } = 1;
    }

    /// <summary>Collider de malla.</summary>
    public class MeshCollider : Collider
    {
        /// <summary>
        /// Malla compartida. La fachada no tiene tipo Mesh en v1, por eso se
        /// declara como object; se tipará cuando exista UnityEngine.Mesh.
        /// </summary>
        public Mesh? sharedMesh { get; set; }

        /// <summary>Si es true, la malla se trata como envolvente convexa.</summary>
        public bool convex { get; set; }
    }

    /// <summary>
    /// Datos de un choque del CharacterController durante Move, entregados a
    /// OnControllerColliderHit. Lo construye el huésped a partir del hit del motor.
    /// </summary>
    public class ControllerColliderHit
    {
        internal ControllerColliderHit(Vector3 point, Vector3 normal, GameObject gameObject,
                                       Vector3 moveDirection, float moveLength)
        {
            this.point = point;
            this.normal = normal;
            this.gameObject = gameObject;
            this.moveDirection = moveDirection;
            this.moveLength = moveLength;
        }

        /// <summary>Punto de impacto en espacio de mundo.</summary>
        public Vector3 point { get; }

        /// <summary>Normal de la superficie en el punto de impacto.</summary>
        public Vector3 normal { get; }

        /// <summary>GameObject golpeado.</summary>
        public GameObject gameObject { get; }

        /// <summary>Transform del GameObject golpeado.</summary>
        public Transform transform => gameObject.transform;

        /// <summary>Dirección del movimiento que produjo el choque.</summary>
        public Vector3 moveDirection { get; }

        /// <summary>Distancia recorrida por el controlador hasta el choque.</summary>
        public float moveLength { get; }

        /// <summary>Collider golpeado (el objeto real de la entidad).</summary>
        public Collider? collider => Physics.EnvolverCollider(gameObject.EntityId);

        /// <summary>Collider propio: la cápsula del CharacterController.</summary>
        public Collider? otherCollider => controller;

        /// <summary>El CharacterController que se movía (lo rellena el
        /// huésped al entregar el impacto; null si no se conoce).</summary>
        public CharacterController? controller { get; internal set; }

        private Rigidbody? _rigidbody;

        /// <summary>El Rigidbody del objeto golpeado si tiene cuerpo
        /// nativo y no es un personaje; null en caso contrario (en
        /// Unity, golpear un CharacterController da rigidbody null).</summary>
        public Rigidbody? rigidbody
        {
            get
            {
                if (_rigidbody == null && gameObject != null
                    && RuntimeBridge.GetBodyHandle(gameObject.EntityId) != 0
                    && !RuntimeBridge.CharacterInfo(gameObject.EntityId, out _, out _, out _))
                    _rigidbody = new Rigidbody { gameObject = gameObject };
                return _rigidbody;
            }
        }
    }

/// <summary>Punto de contacto tal como lo ve un script de Unity.</summary>
public struct ContactPoint
{
    /// <summary>Punto de contacto en mundo.</summary>
    public Vector3 point;

    /// <summary>Normal del contacto en mundo.</summary>
    public Vector3 normal;

    /// <summary>Distancia entre los colliders (negativa si penetran).</summary>
    public float separation;

    /// <summary>Impulso del solver en este punto (normal × impulso escalar).</summary>
    public Vector3 impulse;

    /// <summary>Collider propio (el de la entidad que recibe el mensaje).</summary>
    public Collider? thisCollider;

    /// <summary>Collider de la otra entidad.</summary>
    public Collider? otherCollider;
}

/// <summary>
/// Contacto entregado a OnCollision*(Collision). Como en Unity,
/// <see cref="gameObject"/> es la otra entidad del par.
/// </summary>
public class Collision
{
    internal Collision(GameObject gameObject, ContactPoint[] contacts, Vector3 impulse, Vector3 relativeVelocity)
    {
        this.gameObject = gameObject;
        this.contacts = contacts;
        this.impulse = impulse;
        this.relativeVelocity = relativeVelocity;
    }

    /// <summary>Entidad que recibe el mensaje (la rellena el huésped).</summary>
    internal ulong OwnEntityId;

    /// <summary>La otra entidad del contacto.</summary>
    public GameObject gameObject { get; }

    public Transform transform => gameObject.transform;

    /// <summary>El collider golpeado (el de la otra entidad).</summary>
    public Collider? collider => Physics.EnvolverCollider(gameObject.EntityId);

    /// <summary>El rigidbody de la otra entidad, si tiene cuerpo.</summary>
    public Rigidbody? rigidbody => Physics.EnvolverRigidbody(gameObject.EntityId);

    /// <summary>El collider propio (el de la entidad que recibe el mensaje).</summary>
    public Collider? otherCollider => OwnEntityId == 0 ? null : Physics.EnvolverCollider(OwnEntityId);

    /// <summary>Puntos de contacto (nunca null).</summary>
    public ContactPoint[] contacts { get; }

    public int contactCount => contacts.Length;

    /// <summary>Impulso total del contacto.</summary>
    public Vector3 impulse { get; }

    public Vector3 relativeVelocity { get; }

    /// <summary>El punto en <paramref name="index"/> (fuera de rango lanza, como en Unity).</summary>
    public ContactPoint GetContact(int index) => contacts[index];

    /// <summary>Sustituye el contenido de <paramref name="contacts"/> y devuelve cuántos hay.</summary>
    public int GetContacts(ContactPoint[] contacts)
    {
        if (contacts is null)
            throw new ArgumentNullException(nameof(contacts));
        int n = Math.Min(contacts.Length, this.contacts.Length);
        Array.Copy(this.contacts, contacts, n);
        return n;
    }

    public int GetContacts(List<ContactPoint> contacts)
    {
        if (contacts is null)
            throw new ArgumentNullException(nameof(contacts));
        contacts.Clear();
        contacts.AddRange(this.contacts);
        return this.contacts.Length;
    }
}
