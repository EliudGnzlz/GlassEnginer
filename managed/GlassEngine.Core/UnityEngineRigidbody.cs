// ============================================================
// Fachada RB/CC: Rigidbody y CharacterController de UnityEngine
// sobre el mundo físico del motor (Rapier, vía RuntimeBridge).
//
// La lista que manda es el análisis completo de Unity 6 que dejó
// D3m3tr10 (27 propiedades y 20 métodos de Rigidbody, 12
// propiedades y Move/SimpleMove de CharacterController, con sus
// enums). El puente ya exponía casi todo (lo construyeron los
// paquetes de paridad del RigidBody interno); esta fachada lo
// presenta con los tipos y VALORES de Unity:
//
// - ForceMode de Unity: Force=0, Acceleration=1, Impulse=2,
//   VelocityChange=3 (el enum interno del motor ordena Impulse y
//   Acceleration al revés; aquí no se reutiliza, se traduce).
// - RigidbodyConstraints de Unity usa los bits 1..6 (2..64); el
//   motor usa los bits 0..5 (1..32): la fachada desplaza al pasar.
// - CollisionFlags de Unity: Sides=1, Above=2, Below=4; el motor
//   entrega Below=1, Sides=2, Above=4: la fachada traduce.
//
// El Rigidbody de la fachada actúa sobre el cuerpo nativo de la
// entidad (el autorado en la escena o el creado por el motor): se
// resuelve con GetBodyHandle en cada acceso. Sin cuerpo, los
// getters devuelven el estado local (los valores por defecto de
// Unity) y los setters solo lo guardan.
//
// Límites declarados (inventario del frente): AddComponent de un
// Rigidbody no crea el cuerpo nativo (los cuerpos nacen del
// autorado de la escena o del motor); isKinematic y
// detectCollisions se guardan en local porque el puente no tiene
// getter; CollisionDetectionMode tiene un solo modo continuo en
// el motor (ContinuousDynamic y ContinuousSpeculative activan el
// mismo CCD); la interpolación distingue None del resto
// (Extrapolate se comporta como Interpolate); GetAccumulatedForce
// devuelve la suma viva desde el último reset, no la del último
// paso fijo (diferencia conocida del motor, igual que en el
// RigidBody interno).
// ============================================================

using System;
using GlassEngine.Core;
using GlassEngine.Core.Interop;
using InteropVector3 = GlassEngine.Core.Interop.Vector3;
using InteropQuaternion = GlassEngine.Core.Interop.Quaternion;

namespace UnityEngine
{
    /// <summary>Cómo se aplica una fuerza (valores de Unity).</summary>
    public enum ForceMode
    {
        Force = 0,
        Acceleration = 1,
        Impulse = 2,
        VelocityChange = 3,
    }

    /// <summary>Modo de detección de colisiones (valores de Unity).</summary>
    public enum CollisionDetectionMode
    {
        Discrete = 0,
        Continuous = 1,
        ContinuousDynamic = 2,
        ContinuousSpeculative = 3,
    }

    /// <summary>Interpolación del cuerpo entre pasos físicos (valores de Unity).</summary>
    public enum RigidbodyInterpolation
    {
        None = 0,
        Interpolate = 1,
        Extrapolate = 2,
    }

    /// <summary>Grados de libertad bloqueados (bits de Unity: 2..64).</summary>
    [Flags]
    public enum RigidbodyConstraints
    {
        None = 0,
        FreezePositionX = 2,
        FreezePositionY = 4,
        FreezePositionZ = 8,
        FreezeRotationX = 16,
        FreezeRotationY = 32,
        FreezeRotationZ = 64,
        FreezePosition = FreezePositionX | FreezePositionY | FreezePositionZ,
        FreezeRotation = FreezeRotationX | FreezeRotationY | FreezeRotationZ,
        FreezeAll = FreezePosition | FreezeRotation,
    }

    /// <summary>Qué parte de la cápsula chocó en el último Move (bits de Unity).</summary>
    [Flags]
    public enum CollisionFlags
    {
        None = 0,
        Sides = 1,
        Above = 2,
        Below = 4,
    }

    /// <summary>
    /// Cuerpo rígido de la fachada: la superficie completa de
    /// UnityEngine.Rigidbody (Unity 6) sobre el cuerpo nativo de la
    /// entidad. Los alias de Unity 6 (linearVelocity, linearDamping,
    /// angularDamping) conviven con los nombres clásicos (velocity,
    /// drag, angularDrag) y apuntan a lo mismo.
    /// </summary>
    public class Rigidbody : Component
    {
        // ---------- estado local (sin cuerpo nativo manda él) ----------
        private float _mass = 1f;
        private float _drag;
        private float _angularDrag = 0.05f;
        private bool _useGravity = true;
        private bool _isKinematic;
        private bool _detectCollisions = true;
        private RigidbodyInterpolation _interpolation = RigidbodyInterpolation.None;
        private RigidbodyConstraints _constraints = RigidbodyConstraints.None;
        private float _sleepThreshold = 0.005f;
        private float _maxLinearVelocity = float.PositiveInfinity;
        private float _maxAngularVelocity = float.PositiveInfinity;
        private int _solverIterations = 6;
        private int _solverVelocityIterations = 4;
        private Vector3 _velocitySinCuerpo = Vector3.zero;
        private Vector3 _angularVelocitySinCuerpo = Vector3.zero;

        /// <summary>Handle del cuerpo nativo de la entidad (0 si no tiene).</summary>
        private ulong Handle => gameObject == null ? 0 : RuntimeBridge.GetBodyHandle(EntityId);

        private float MasaActual(ulong handle)
            => handle != 0 ? RuntimeBridge.GetMass(handle) : _mass;

        // ---------- masa, gravedad y amortiguación ----------

        public float mass
        {
            get => MasaActual(Handle);
            set
            {
                _mass = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetMass(h, value);
            }
        }

        public Vector3 velocity
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetLinearVelocity(h, out InteropVector3 vel))
                    return vel;
                return _velocitySinCuerpo;
            }
            set
            {
                _velocitySinCuerpo = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetLinearVelocity(h, value);
            }
        }

        /// <summary>Nombre de Unity 6 para <see cref="velocity"/>.</summary>
        public Vector3 linearVelocity
        {
            get => velocity;
            set => velocity = value;
        }

        public float drag
        {
            get
            {
                ulong h = Handle;
                return h != 0 ? RuntimeBridge.GetLinearDamping(h) : _drag;
            }
            set
            {
                _drag = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetLinearDamping(h, value);
            }
        }

        /// <summary>Nombre de Unity 6 para <see cref="drag"/>.</summary>
        public float linearDamping
        {
            get => drag;
            set => drag = value;
        }

        public float angularDrag
        {
            get
            {
                ulong h = Handle;
                return h != 0 ? RuntimeBridge.GetAngularDamping(h) : _angularDrag;
            }
            set
            {
                _angularDrag = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetAngularDamping(h, value);
            }
        }

        /// <summary>Nombre de Unity 6 para <see cref="angularDrag"/>.</summary>
        public float angularDamping
        {
            get => angularDrag;
            set => angularDrag = value;
        }

        public bool useGravity
        {
            get
            {
                ulong h = Handle;
                return h != 0 ? RuntimeBridge.GetGravityScale(h) != 0f : _useGravity;
            }
            set
            {
                _useGravity = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetGravityScale(h, value ? 1f : 0f);
            }
        }

        // ---------- cinemática, transform y velocidades ----------

        public bool isKinematic
        {
            get => _isKinematic;
            set
            {
                _isKinematic = value;
                ulong h = Handle;
                // 2 = cinemático, 0 = dinámico (contrato del puente).
                if (h != 0) RuntimeBridge.SetBodyType(h, value ? 2 : 0);
            }
        }

        public Vector3 position
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetPhysicsTransform(h, out InteropVector3 pos, out _))
                    return pos;
                return transform.position;
            }
            set
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetPhysicsTransform(h, out _, out InteropQuaternion rot))
                    RuntimeBridge.SetPhysicsTransform(h, value, rot);
                else if (gameObject != null)
                    transform.position = value;
            }
        }

        public Quaternion rotation
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetPhysicsTransform(h, out _, out InteropQuaternion rot))
                    return rot;
                return transform.rotation;
            }
            set
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetPhysicsTransform(h, out InteropVector3 pos, out _))
                    RuntimeBridge.SetPhysicsTransform(h, pos, value);
                else if (gameObject != null)
                    transform.rotation = value;
            }
        }

        public Vector3 angularVelocity
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetAngularVelocity(h, out InteropVector3 vel))
                    return vel;
                return _angularVelocitySinCuerpo;
            }
            set
            {
                _angularVelocitySinCuerpo = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetAngularVelocity(h, value);
            }
        }

        public float maxLinearVelocity
        {
            get => _maxLinearVelocity;
            set
            {
                _maxLinearVelocity = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetVelocityCaps(h, _maxLinearVelocity, _maxAngularVelocity);
            }
        }

        public float maxAngularVelocity
        {
            get => _maxAngularVelocity;
            set
            {
                _maxAngularVelocity = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetVelocityCaps(h, _maxLinearVelocity, _maxAngularVelocity);
            }
        }

        private float _maxDepenetrationVelocity = float.PositiveInfinity;

        public float maxDepenetrationVelocity
        {
            get
            {
                ulong h = Handle;
                if (h == 0) return _maxDepenetrationVelocity;
                float v = RuntimeBridge.GetMaxDepenetrationVelocity(h);
                return v < 0f ? float.PositiveInfinity : v;
            }
            set
            {
                _maxDepenetrationVelocity = value;
                ulong h = Handle;
                if (h != 0)
                    RuntimeBridge.SetMaxDepenetrationVelocity(h, value > 0f ? value : float.PositiveInfinity);
            }
        }

        // ---------- centro de masa e inercia ----------

        public bool automaticCenterOfMass
        {
            get
            {
                ulong h = Handle;
                return h == 0 || RuntimeBridge.GetAutomaticCenterOfMass(h);
            }
            set
            {
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetAutomaticCenterOfMass(h, value);
            }
        }

        public Vector3 centerOfMass
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetCenterOfMass(h, out InteropVector3 centro))
                    return centro;
                return Vector3.zero;
            }
            set
            {
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetCenterOfMass(h, value);
            }
        }

        public Vector3 worldCenterOfMass
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetWorldCenterOfMass(h, out InteropVector3 centro))
                    return centro;
                return transform.position;
            }
        }

        public bool automaticInertiaTensor
        {
            get
            {
                ulong h = Handle;
                return h == 0 || RuntimeBridge.GetAutomaticInertiaTensor(h);
            }
            set
            {
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetAutomaticInertiaTensor(h, value);
            }
        }

        public Vector3 inertiaTensor
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetInertiaTensor(h, out InteropVector3 tensor, out _))
                    return tensor;
                return Vector3.zero;
            }
            set
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetInertiaTensor(h, out _, out InteropQuaternion rot))
                    RuntimeBridge.SetInertiaTensor(h, value, rot);
            }
        }

        public Quaternion inertiaTensorRotation
        {
            get
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetInertiaTensor(h, out _, out InteropQuaternion rot))
                    return rot;
                return Quaternion.identity;
            }
            set
            {
                ulong h = Handle;
                if (h != 0 && RuntimeBridge.GetInertiaTensor(h, out InteropVector3 tensor, out _))
                    RuntimeBridge.SetInertiaTensor(h, tensor, value);
            }
        }

        // ---------- colisiones, restricciones e interpolación ----------

        public bool detectCollisions
        {
            get => _detectCollisions;
            set
            {
                _detectCollisions = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetDetectCollisions(h, value);
            }
        }

        private CollisionDetectionMode _collisionDetectionMode = CollisionDetectionMode.Discrete;

        public CollisionDetectionMode collisionDetectionMode
        {
            get
            {
                ulong h = Handle;
                if (h == 0) return _collisionDetectionMode;
                return RuntimeBridge.GetCcdEnabled(h) == 1
                    ? CollisionDetectionMode.Continuous
                    : CollisionDetectionMode.Discrete;
            }
            set
            {
                _collisionDetectionMode = value;
                ulong h = Handle;
                if (h != 0)
                    RuntimeBridge.SetCcdEnabled(h, value != CollisionDetectionMode.Discrete);
            }
        }

        public RigidbodyInterpolation interpolation
        {
            get => _interpolation;
            set
            {
                _interpolation = value;
                if (gameObject != null)
                    RuntimeBridge.SetInterpolation(EntityId, value != RigidbodyInterpolation.None);
            }
        }

        public RigidbodyConstraints constraints
        {
            get
            {
                ulong h = Handle;
                if (h != 0)
                {
                    int bits = RuntimeBridge.GetLockedAxes(h);
                    if (bits >= 0)
                        return (RigidbodyConstraints)(bits << 1);
                }
                return _constraints;
            }
            set
            {
                _constraints = value;
                ulong h = Handle;
                // Unity numera los ejes desde el bit 1; el motor, desde el bit 0.
                if (h != 0) RuntimeBridge.SetLockedAxes(h, (int)value >> 1);
            }
        }

        public bool freezeRotation
        {
            get => (constraints & RigidbodyConstraints.FreezeRotation) == RigidbodyConstraints.FreezeRotation;
            set => constraints = value
                ? constraints | RigidbodyConstraints.FreezeRotation
                : constraints & ~RigidbodyConstraints.FreezeRotation;
        }

        private int _excludeLayers;
        private int _includeLayers = -1;

        public LayerMask excludeLayers
        {
            get
            {
                ulong h = Handle;
                if (h == 0) return new LayerMask { value = _excludeLayers };
                long v = RuntimeBridge.GetExcludeLayers(h);
                return new LayerMask { value = v < 0 ? 0 : (int)(uint)v };
            }
            set
            {
                _excludeLayers = value.value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetExcludeLayers(h, (uint)value.value);
            }
        }

        public LayerMask includeLayers
        {
            get
            {
                ulong h = Handle;
                if (h == 0) return new LayerMask { value = _includeLayers };
                long v = RuntimeBridge.GetIncludeLayers(h);
                return new LayerMask { value = v < 0 ? -1 : (int)(uint)v };
            }
            set
            {
                _includeLayers = value.value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetIncludeLayers(h, (uint)value.value);
            }
        }

        // ---------- solver y reposo ----------

        public float sleepThreshold
        {
            get => _sleepThreshold;
            set
            {
                _sleepThreshold = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetSleepThreshold(h, value);
            }
        }

        public int solverIterations
        {
            get
            {
                ulong h = Handle;
                if (h != 0)
                {
                    int v = RuntimeBridge.GetSolverIterations(h);
                    if (v >= 0) return v;
                }
                return _solverIterations;
            }
            set
            {
                _solverIterations = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetSolverIterations(h, value);
            }
        }

        public int solverVelocityIterations
        {
            get
            {
                ulong h = Handle;
                if (h != 0)
                {
                    int v = RuntimeBridge.GetSolverVelocityIterations(h);
                    if (v >= 0) return v;
                }
                return _solverVelocityIterations;
            }
            set
            {
                _solverVelocityIterations = value;
                ulong h = Handle;
                if (h != 0) RuntimeBridge.SetSolverVelocityIterations(h, value);
            }
        }

        // ---------- fuerzas y torques ----------

        public void AddForce(Vector3 force) => AddForce(force, ForceMode.Force);

        public void AddForce(Vector3 force, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            switch (mode)
            {
                case ForceMode.Acceleration:
                    RuntimeBridge.ApplyForce(h, force * MasaActual(h));
                    break;
                case ForceMode.Impulse:
                    RuntimeBridge.ApplyImpulse(h, force);
                    break;
                case ForceMode.VelocityChange:
                    if (RuntimeBridge.GetLinearVelocity(h, out InteropVector3 vel))
                        RuntimeBridge.SetLinearVelocity(h, vel + (InteropVector3)force);
                    break;
                default:
                    RuntimeBridge.ApplyForce(h, force);
                    break;
            }
        }

        /// <summary>Extra del motor (no es API de Unity): impulso directo.</summary>
        public void AddImpulse(Vector3 impulse)
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.ApplyImpulse(h, impulse);
        }

        public void AddRelativeForce(Vector3 force) => AddRelativeForce(force, ForceMode.Force);

        public void AddRelativeForce(Vector3 force, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            switch (mode)
            {
                case ForceMode.Acceleration:
                    RuntimeBridge.AddRelativeForce(h, force * MasaActual(h));
                    break;
                case ForceMode.Impulse:
                    RuntimeBridge.ApplyRelativeImpulse(h, force);
                    break;
                case ForceMode.VelocityChange:
                    if (RuntimeBridge.GetPhysicsTransform(h, out _, out InteropQuaternion rot)
                        && RuntimeBridge.GetLinearVelocity(h, out InteropVector3 vel))
                    {
                        Quaternion rotU = rot;
                        Vector3 velU = vel;
                        RuntimeBridge.SetLinearVelocity(h, velU + rotU * force);
                    }
                    break;
                default:
                    RuntimeBridge.AddRelativeForce(h, force);
                    break;
            }
        }

        public void AddForceAtPosition(Vector3 force, Vector3 position)
            => AddForceAtPosition(force, position, ForceMode.Force);

        public void AddForceAtPosition(Vector3 force, Vector3 position, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            switch (mode)
            {
                case ForceMode.Impulse:
                    RuntimeBridge.ApplyImpulseAtPoint(h, force, position);
                    break;
                case ForceMode.Acceleration:
                    RuntimeBridge.AddForceAtPoint(h, force * MasaActual(h), position);
                    break;
                case ForceMode.VelocityChange:
                    RuntimeBridge.ApplyImpulseAtPoint(h, force * MasaActual(h), position);
                    break;
                default:
                    RuntimeBridge.AddForceAtPoint(h, force, position);
                    break;
            }
        }

        public void AddExplosionForce(float explosionForce, Vector3 explosionPosition, float explosionRadius)
            => AddExplosionForce(explosionForce, explosionPosition, explosionRadius, 0f, ForceMode.Force);

        public void AddExplosionForce(float explosionForce, Vector3 explosionPosition, float explosionRadius, float upwardsModifier)
            => AddExplosionForce(explosionForce, explosionPosition, explosionRadius, upwardsModifier, ForceMode.Force);

        public void AddExplosionForce(float explosionForce, Vector3 explosionPosition, float explosionRadius, float upwardsModifier, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            switch (mode)
            {
                case ForceMode.Impulse:
                    RuntimeBridge.ExplosionImpulse(h, explosionPosition, explosionRadius, explosionForce, upwardsModifier);
                    break;
                case ForceMode.Acceleration:
                    RuntimeBridge.ExplosionForce(h, explosionPosition, explosionRadius, explosionForce * MasaActual(h), upwardsModifier);
                    break;
                case ForceMode.VelocityChange:
                    RuntimeBridge.ExplosionImpulse(h, explosionPosition, explosionRadius, explosionForce * MasaActual(h), upwardsModifier);
                    break;
                default:
                    RuntimeBridge.ExplosionForce(h, explosionPosition, explosionRadius, explosionForce, upwardsModifier);
                    break;
            }
        }


        public void AddTorque(Vector3 torque) => AddTorque(torque, ForceMode.Force);

        public void AddTorque(Vector3 torque, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            switch (mode)
            {
                case ForceMode.Impulse:
                    RuntimeBridge.ApplyTorqueImpulse(h, torque);
                    break;
                case ForceMode.Acceleration:
                    RuntimeBridge.AddTorque(h, torque * MasaActual(h));
                    break;
                case ForceMode.VelocityChange:
                    RuntimeBridge.ApplyTorqueImpulse(h, torque * MasaActual(h));
                    break;
                default:
                    RuntimeBridge.AddTorque(h, torque);
                    break;
            }
        }

        public void AddRelativeTorque(Vector3 torque) => AddRelativeTorque(torque, ForceMode.Force);

        public void AddRelativeTorque(float x, float y, float z, ForceMode mode)
            => AddRelativeTorque(new Vector3(x, y, z), mode);

        public void AddTorque(float x, float y, float z, ForceMode mode)
            => AddTorque(new Vector3(x, y, z), mode);

        public void AddRelativeTorque(Vector3 torque, ForceMode mode)
        {
            ulong h = Handle;
            if (h == 0) return;
            if (!RuntimeBridge.GetPhysicsTransform(h, out _, out InteropQuaternion rot))
                return;
            Quaternion rotU = rot;
            AddTorque(rotU * torque, mode);
        }

        // ---------- movimiento cinemático y sincronización ----------

        public void MovePosition(Vector3 position)
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.MovePosition(h, position);
        }

        public void MoveRotation(Quaternion rot)
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.MoveKinematicRotation(h, rot);
        }

        public void Move(Vector3 position, Quaternion rotation)
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.MoveKinematic(h, position, rotation);
        }

        public void PublishTransform()
        {
            ulong h = Handle;
            if (h == 0 || gameObject == null) return;
            if (RuntimeBridge.GetTransform(EntityId, out TransformData data) != 0) return;
            RuntimeBridge.SetPhysicsTransform(h, data.Position, data.Rotation);
        }

        // ---------- consultas y estado ----------

        public bool SweepTest(Vector3 direction, out RaycastHit hitInfo)
            => SweepTest(direction, out hitInfo, Mathf.Infinity, QueryTriggerInteraction.UseGlobal);

        public bool SweepTest(Vector3 direction, out RaycastHit hitInfo, float maxDistance)
            => SweepTest(direction, out hitInfo, maxDistance, QueryTriggerInteraction.UseGlobal);

        public bool SweepTest(Vector3 direction, out RaycastHit hitInfo, float maxDistance, QueryTriggerInteraction queryTriggerInteraction)
        {
            hitInfo = default;
            ulong h = Handle;
            if (h == 0) return false;
            if (!RuntimeBridge.SweepBody(h, direction, maxDistance, out GlassEngine.Core.Physics.RaycastHit hit))
                return false;
            hitInfo = new RaycastHit
            {
                EntityId = hit.EntityId,
                point = hit.Point,
                normal = hit.Normal,
                distance = hit.Distance,
            };
            return true;
        }

        public RaycastHit[] SweepTestAll(Vector3 direction)
            => SweepTestAll(direction, Mathf.Infinity, QueryTriggerInteraction.UseGlobal);

        public RaycastHit[] SweepTestAll(Vector3 direction, float maxDistance)
            => SweepTestAll(direction, maxDistance, QueryTriggerInteraction.UseGlobal);

        public RaycastHit[] SweepTestAll(Vector3 direction, float maxDistance, QueryTriggerInteraction queryTriggerInteraction)
        {
            ulong h = Handle;
            if (h == 0) return Array.Empty<RaycastHit>();
            var buffer = new GlassEngine.Core.Physics.RaycastHit[16];
            uint count = RuntimeBridge.SweepBodyAll(h, direction, maxDistance, buffer);
            var resultado = new RaycastHit[count];
            for (int i = 0; i < count; i++)
            {
                resultado[i] = new RaycastHit
                {
                    EntityId = buffer[i].EntityId,
                    point = buffer[i].Point,
                    normal = buffer[i].Normal,
                    distance = buffer[i].Distance,
                };
            }
            return resultado;
        }

        public Vector3 GetPointVelocity(Vector3 worldPoint)
        {
            ulong h = Handle;
            if (h != 0 && RuntimeBridge.GetPointVelocity(h, worldPoint, out InteropVector3 vel))
                return vel;
            return velocity;
        }

        public Vector3 GetRelativePointVelocity(Vector3 relativePoint)
        {
            ulong h = Handle;
            if (h != 0 && RuntimeBridge.GetRelativePointVelocity(h, relativePoint, out InteropVector3 vel))
                return vel;
            return velocity;
        }

        public Vector3 ClosestPointOnBounds(Vector3 position)
        {
            ulong h = Handle;
            if (h != 0 && RuntimeBridge.ClosestPointOnBounds(h, position, out InteropVector3 cercano))
                return cercano;
            return position;
        }

        public Vector3 GetAccumulatedForce() => GetAccumulatedForce(0f);

        /// <summary>El motor devuelve la suma viva desde el último
        /// reset (no la del paso fijo de Unity); `step` se acepta por
        /// compatibilidad con la firma de Unity 6 y no se usa.</summary>
        public Vector3 GetAccumulatedForce(float step)
        {
            ulong h = Handle;
            if (h != 0 && RuntimeBridge.GetAccumulatedForce(h, out InteropVector3 fuerza))
                return fuerza;
            return Vector3.zero;
        }

        public Vector3 GetAccumulatedTorque() => GetAccumulatedTorque(0f);

        /// <summary>Igual que <see cref="GetAccumulatedForce(float)"/>, para el torque.</summary>
        public Vector3 GetAccumulatedTorque(float step)
        {
            ulong h = Handle;
            if (h != 0 && RuntimeBridge.GetAccumulatedTorque(h, out InteropVector3 torque))
                return torque;
            return Vector3.zero;
        }

        public void ResetCenterOfMass()
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.ResetCenterOfMass(h);
        }

        public void ResetInertiaTensor()
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.ResetInertiaTensor(h);
        }

        public void Sleep()
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.Sleep(h);
        }

        public void WakeUp()
        {
            ulong h = Handle;
            if (h != 0) RuntimeBridge.Wake(h);
        }

        public bool IsSleeping()
        {
            ulong h = Handle;
            return h != 0 && RuntimeBridge.IsSleeping(h);
        }
    }

    /// <summary>
    /// Controlador de personaje de la fachada: la superficie de
    /// UnityEngine.CharacterController (Unity 6) sobre el personaje
    /// kinemático del motor. La cápsula nativa es la de la entidad
    /// (la autorada en la escena); si no existe, se crea al primer
    /// uso con la forma guardada en la fachada (defectos de Unity:
    /// radio 0.5, altura 2, pendiente 45, escalón 0.3, piel 0.08).
    /// Move mueve también el Transform de la entidad (su posición
    /// es el centro de la cápsula menos el desplazamiento `center`),
    /// como en Unity, y entrega los impactos a
    /// OnControllerColliderHit por el mismo camino que el
    /// controlador interno del motor.
    ///
    /// Límites declarados: con padre, la escritura del Transform en
    /// Move usa la posición de mundo como local (los personajes
    /// jugables van sin padre, como en las demos del motor); la
    /// gravedad de SimpleMove es la del mundo por defecto
    /// (0, -9.81, 0), igual que en el controlador interno.
    /// </summary>
    public class CharacterController : Collider
    {
        private float _radius = 0.5f;
        private float _height = 2f;
        private float _skinWidth = 0.08f;
        private float _slopeLimit = 45f;
        private float _stepOffset = 0.3f;
        private float _minMoveDistance = 0.001f;
        private Vector3 _center = Vector3.zero;
        private bool _detectCollisions = true;
        private bool _enableOverlapRecovery = true;
        private bool _enabled = true;

        private bool _creado;
        private bool _sincronizado;
        private Vector3 _posicionCapsula = Vector3.zero;
        private bool _isGrounded;
        private Vector3 _velocity = Vector3.zero;
        private CollisionFlags _collisionFlags = CollisionFlags.None;
        private float _simpleMoveFallSpeed;
        private readonly CharacterHitFfi[] _hitBuffer = new CharacterHitFfi[16];

        private bool ExisteNativo =>
            gameObject != null && RuntimeBridge.CharacterInfo(EntityId, out _, out _, out _);

        /// <summary>Garantiza que el personaje nativo existe y que el
        /// estado local refleja sus valores autorados.</summary>
        private bool EnsureCreated()
        {
            if (gameObject == null) return false;
            if (_creado) return true;
            if (RuntimeBridge.CharacterInfo(EntityId, out InteropVector3 pos, out bool grounded, out _))
            {
                _creado = true;
                _posicionCapsula = pos;
                _isGrounded = grounded;
                SyncFromNative();
                return true;
            }
            Vector3 centro = transform.position + transform.rotation * _center;
            if (!RuntimeBridge.CharacterCreate(EntityId, centro, _radius, _height, _skinWidth, _stepOffset, _slopeLimit, 0.3f))
                return false;
            _creado = true;
            _posicionCapsula = centro;
            if (_center.x != 0f || _center.y != 0f || _center.z != 0f)
                RuntimeBridge.CharacterSetCenter(EntityId, _center);
            if (_minMoveDistance != 0f)
                RuntimeBridge.CharacterSetMinMoveDistance(EntityId, _minMoveDistance);
            if (!_detectCollisions)
                RuntimeBridge.CharacterSetDetectCollisions(EntityId, false);
            if (!_enableOverlapRecovery)
                RuntimeBridge.CharacterSetOverlapRecovery(EntityId, false);
            if (!_enabled)
                RuntimeBridge.CharacterSetEnabled(EntityId, false);
            return true;
        }

        private void SyncFromNative()
        {
            if (_sincronizado || gameObject == null) return;
            _sincronizado = true;
            if (RuntimeBridge.CharacterGetShape(EntityId, out float r, out float h, out float s))
            {
                _radius = r;
                _height = h;
                _skinWidth = s;
            }
            if (RuntimeBridge.CharacterGetCenter(EntityId, out InteropVector3 c)) _center = c;
            if (RuntimeBridge.CharacterGetSlopeLimit(EntityId, out float sl)) _slopeLimit = sl;
            if (RuntimeBridge.CharacterGetStepOffset(EntityId, out float so)) _stepOffset = so;
            if (RuntimeBridge.CharacterGetMinMoveDistance(EntityId, out float mm)) _minMoveDistance = mm;
            if (RuntimeBridge.CharacterGetDetectCollisions(EntityId, out bool dc)) _detectCollisions = dc;
            if (RuntimeBridge.CharacterGetOverlapRecovery(EntityId, out bool orc)) _enableOverlapRecovery = orc;
            if (RuntimeBridge.CharacterGetEnabled(EntityId, out bool en)) _enabled = en;
        }

        private void SyncIfNative()
        {
            if (!_sincronizado && ExisteNativo)
                SyncFromNative();
        }

        // ---------- forma de la cápsula ----------

        public Vector3 center
        {
            get
            {
                SyncIfNative();
                if (gameObject != null && RuntimeBridge.CharacterGetCenter(EntityId, out InteropVector3 c))
                    return c;
                return _center;
            }
            set
            {
                _center = value;
                if (ExisteNativo)
                {
                    RuntimeBridge.CharacterSetCenter(EntityId, value);
                    if (RuntimeBridge.CharacterInfo(EntityId, out InteropVector3 pos, out _, out _))
                        _posicionCapsula = pos;
                }
            }
        }

        public float height
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out _, out float h, out _))
                {
                    _height = h;
                    return h;
                }
                return _height;
            }
            set
            {
                _height = value;
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out float r, out _, out float s))
                    RuntimeBridge.CharacterSetShape(EntityId, r, value, s);
            }
        }

        public float radius
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out float r, out _, out _))
                {
                    _radius = r;
                    return r;
                }
                return _radius;
            }
            set
            {
                _radius = value;
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out _, out float h, out float s))
                    RuntimeBridge.CharacterSetShape(EntityId, value, h, s);
            }
        }

        public float skinWidth
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out _, out _, out float s))
                {
                    _skinWidth = s;
                    return s;
                }
                return _skinWidth;
            }
            set
            {
                _skinWidth = value;
                if (gameObject != null && RuntimeBridge.CharacterGetShape(EntityId, out float r, out float h, out _))
                    RuntimeBridge.CharacterSetShape(EntityId, r, h, value);
            }
        }

        // ---------- ajuste del movimiento ----------

        public float slopeLimit
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetSlopeLimit(EntityId, out float v))
                {
                    _slopeLimit = v;
                    return v;
                }
                return _slopeLimit;
            }
            set
            {
                _slopeLimit = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetSlopeLimit(EntityId, value);
            }
        }

        public float stepOffset
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetStepOffset(EntityId, out float v))
                {
                    _stepOffset = v;
                    return v;
                }
                return _stepOffset;
            }
            set
            {
                _stepOffset = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetStepOffset(EntityId, value);
            }
        }

        public float minMoveDistance
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetMinMoveDistance(EntityId, out float v))
                {
                    _minMoveDistance = v;
                    return v;
                }
                return _minMoveDistance;
            }
            set
            {
                _minMoveDistance = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetMinMoveDistance(EntityId, value);
            }
        }

        public bool detectCollisions
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetDetectCollisions(EntityId, out bool v))
                {
                    _detectCollisions = v;
                    return v;
                }
                return _detectCollisions;
            }
            set
            {
                _detectCollisions = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetDetectCollisions(EntityId, value);
            }
        }

        public bool enableOverlapRecovery
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetOverlapRecovery(EntityId, out bool v))
                {
                    _enableOverlapRecovery = v;
                    return v;
                }
                return _enableOverlapRecovery;
            }
            set
            {
                _enableOverlapRecovery = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetOverlapRecovery(EntityId, value);
            }
        }

        public bool enabled
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetEnabled(EntityId, out bool v))
                {
                    _enabled = v;
                    return v;
                }
                return _enabled;
            }
            set
            {
                _enabled = value;
                if (gameObject != null)
                    RuntimeBridge.CharacterSetEnabled(EntityId, value);
            }
        }

        public LayerMask includeLayers
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetIncludeLayers(EntityId, out uint mask))
                    return new LayerMask { value = (int)mask };
                return new LayerMask { value = -1 };
            }
            set
            {
                if (gameObject != null)
                    RuntimeBridge.CharacterSetIncludeLayers(EntityId, (uint)value.value);
            }
        }

        public LayerMask excludeLayers
        {
            get
            {
                if (gameObject != null && RuntimeBridge.CharacterGetExcludeLayers(EntityId, out uint mask))
                    return new LayerMask { value = (int)mask };
                return new LayerMask { value = 0 };
            }
            set
            {
                if (gameObject != null)
                    RuntimeBridge.CharacterSetExcludeLayers(EntityId, (uint)value.value);
            }
        }

        // ---------- estado del último Move ----------

        public bool isGrounded
        {
            get
            {
                if (!_creado && gameObject != null
                    && RuntimeBridge.CharacterInfo(EntityId, out _, out bool g, out _))
                    return g;
                return _isGrounded;
            }
        }

        public Vector3 velocity => _velocity;

        public CollisionFlags collisionFlags => _collisionFlags;

        public override Bounds bounds
        {
            get
            {
                if (gameObject != null)
                {
                    var min = new float[3];
                    var max = new float[3];
                    if (RuntimeBridge.CharacterBounds(EntityId, min, max))
                    {
                        return new Bounds(
                            new Vector3((min[0] + max[0]) * 0.5f, (min[1] + max[1]) * 0.5f, (min[2] + max[2]) * 0.5f),
                            new Vector3(max[0] - min[0], max[1] - min[1], max[2] - min[2]));
                    }
                }
                Vector3 centro = transform.position + transform.rotation * center;
                float r = radius;
                return new Bounds(centro, new Vector3(r * 2f, height, r * 2f));
            }
        }

        // ---------- movimiento ----------

        public CollisionFlags Move(Vector3 motion)
        {
            if (!EnsureCreated()) return _collisionFlags;
            float dt = Time.deltaTime > 0f ? Time.deltaTime : 1f / 60f;
            if (RuntimeBridge.CharacterMove(EntityId, motion, dt, out _, out bool grounded, out _))
            {
                _isGrounded = grounded;
                if (RuntimeBridge.CharacterInfo(EntityId, out InteropVector3 pos, out bool g2, out _))
                {
                    _posicionCapsula = pos;
                    _isGrounded = g2;
                }
                ReadLastMove();
                transform.position = _posicionCapsula - transform.rotation * _center;
            }
            return _collisionFlags;
        }

        public bool SimpleMove(Vector3 speed)
        {
            if (!EnsureCreated()) return false;
            float dt = Time.deltaTime > 0f ? Time.deltaTime : 1f / 60f;
            if (_isGrounded)
                _simpleMoveFallSpeed = -1f;
            else
                _simpleMoveFallSpeed += -9.81f * dt;

            var motion = new Vector3(speed.x, _simpleMoveFallSpeed, speed.z) * dt;
            CollisionFlags flags = Move(motion);
            if ((flags & CollisionFlags.Above) != 0 && _simpleMoveFallSpeed > 0f)
                _simpleMoveFallSpeed = 0f;
            return _isGrounded;
        }

        private void ReadLastMove()
        {
            if (!RuntimeBridge.CharacterLastMove(EntityId, out uint flags, out InteropVector3 vel, _hitBuffer, out int total))
                return;
            _velocity = vel;
            _collisionFlags = ConvertFlags(flags);
            int count = Math.Min(total, _hitBuffer.Length);
            for (int i = 0; i < count; i++)
            {
                var hit = GlassEngine.Core.Physics.ControllerColliderHit.FromFfi(in _hitBuffer[i]);
                // Paquete 3: el controlador que golpeó el collider es este
                // mismo (el que se movía); como el componente de fachada no
                // es un Physics.CharacterController, se adjunta un
                // envoltorio sobre el personaje nativo ya creado.
                hit.controller = GlassEngine.Core.Physics.CharacterController.ParaExistente(EntityId);
                RuntimeBridge.DispatchControllerHit(EntityId, hit);
            }
        }

        /// <summary>El motor numera Below=1, Sides=2, Above=4; Unity,
        /// Sides=1, Above=2, Below=4. Traduce entre ambos.</summary>
        internal static CollisionFlags ConvertFlags(uint motor)
        {
            CollisionFlags f = CollisionFlags.None;
            if ((motor & 1) != 0) f |= CollisionFlags.Below;
            if ((motor & 2) != 0) f |= CollisionFlags.Sides;
            if ((motor & 4) != 0) f |= CollisionFlags.Above;
            return f;
        }

        // ---------- consultas del Collider ----------

        public Vector3 ClosestPoint(Vector3 position)
        {
            if (gameObject != null && RuntimeBridge.CharacterClosestPoint(EntityId, position, out InteropVector3 r))
                return r;
            return ClosestPointOnBounds(position);
        }

        public Vector3 ClosestPointOnBounds(Vector3 position)
        {
            if (gameObject != null && RuntimeBridge.CharacterClosestPointOnBounds(EntityId, position, out InteropVector3 r))
                return r;
            return position;
        }
    }
}
