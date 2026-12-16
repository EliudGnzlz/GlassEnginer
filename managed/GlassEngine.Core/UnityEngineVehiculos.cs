// ============================================================
// Fachada de vehículos y articulaciones de Unity: WheelCollider,
// ConfigurableJoint y familia, sobre el mundo físico del motor
// (Rapier vía RuntimeBridge: suspensión por raycast y GenericJoint
// en glass_physics). Los valores por defecto son los de Unity.
//
// Límites declarados: la curva de fricción se resume en su valor
// extremo × rigidez (tope de fuerza); GetGroundHit devuelve el
// impacto del rayo de suspensión; los drives angulares de
// ConfigurableJoint van a motores de posición de Rapier.
// ============================================================

using System;

namespace UnityEngine
{
    /// <summary>Muelle de suspensión de una rueda (Unity JointSpring).</summary>
    [Serializable]
    public struct JointSpring
    {
        public float spring;
        public float damper;
        public float targetPosition;
    }

    /// <summary>Curva de fricción de rueda de Unity.</summary>
    [Serializable]
    public struct WheelFrictionCurve
    {
        public float extremumSlip;
        public float extremumValue;
        public float asymptoteSlip;
        public float asymptoteValue;
        public float stiffness;
    }

    /// <summary>Impacto de rueda contra el suelo (Unity WheelHit).</summary>
    public struct WheelHit
    {
        public Collider? collider;
        public Vector3 point;
        public Vector3 normal;
        public Vector3 forwardDir;
        public Vector3 sidewaysDir;
        public float force;
        public float forwardSlip;
        public float sidewaysSlip;
    }

    /// <summary>
    /// Rueda de vehículo de Unity. La suspensión/tracción la simula
    /// glass_physics (raycast + fuerzas sobre el Rigidbody padre);
    /// motorTorque/brakeTorque/steerAngle se escriben en el mundo
    /// nativo vía RuntimeBridge cuando la rueda está registrada.
    /// </summary>
    public class WheelCollider : Collider
    {
        private float _motorTorque;
        private float _brakeTorque;
        private float _steerAngle;

        public Vector3 center { get; set; }
        public float radius { get; set; } = 0.5f;
        public float suspensionDistance { get; set; } = 0.3f;
        public JointSpring suspensionSpring { get; set; } =
            new JointSpring { spring = 35000f, damper = 4500f, targetPosition = 0.5f };
        public float forceAppPointDistance { get; set; }
        public float mass { get; set; } = 20f;
        public float wheelDampingRate { get; set; } = 0.25f;
        public WheelFrictionCurve forwardFriction { get; set; } = new WheelFrictionCurve
        {
            extremumSlip = 0.4f, extremumValue = 1f, asymptoteSlip = 0.8f,
            asymptoteValue = 0.5f, stiffness = 1f,
        };
        public WheelFrictionCurve sidewaysFriction { get; set; } = new WheelFrictionCurve
        {
            extremumSlip = 0.2f, extremumValue = 1f, asymptoteSlip = 0.5f,
            asymptoteValue = 0.75f, stiffness = 1f,
        };

        private void EmpujarDrive()
        {
            GlassEngine.Core.RuntimeBridge.SetWheelDrive(
                EntityId, _motorTorque, _brakeTorque, _steerAngle);
        }

        public float motorTorque
        {
            get => _motorTorque;
            set { _motorTorque = value; EmpujarDrive(); }
        }

        public float brakeTorque
        {
            get => _brakeTorque;
            set { _brakeTorque = value; EmpujarDrive(); }
        }

        public float steerAngle
        {
            get => _steerAngle;
            set { _steerAngle = value; EmpujarDrive(); }
        }

        /// <summary>Si la rueda toca el suelo (rayo de suspensión).</summary>
        public bool isGrounded => GetGroundHit(out _);

        /// <summary>Revoluciones por minuto desde la velocidad del cuerpo.</summary>
        public float rpm
        {
            get
            {
                if (GlassEngine.Core.RuntimeBridge.GetWheelInfo(EntityId, out _, out float rpmNativo))
                    return rpmNativo;
                var rb = attachedRigidbody;
                if (rb == null || radius <= 0f) return 0f;
                float adelante = Vector3.Dot(rb.velocity, transform.forward);
                return adelante / radius * 60f / (2f * Mathf.PI);
            }
        }

        /// <summary>Pose mundial del centro de la rueda con su giro.</summary>
        public void GetWorldPose(out Vector3 position, out Quaternion rotation)
        {
            position = transform.TransformPoint(center);
            rotation = transform.rotation
                * Quaternion.Euler(0f, _steerAngle, 0f);
        }

        /// <summary>Impacto del rayo de suspensión, como Unity.</summary>
        public bool GetGroundHit(out WheelHit hit)
        {
            hit = default;
            Vector3 origen = transform.TransformPoint(center);
            Vector3 abajo = -transform.up;
            float alcance = suspensionDistance + radius;
            if (!Physics.Raycast(origen, abajo, out RaycastHit rayo, alcance, EntityId))
                return false;
            float compresion = Mathf.Clamp(
                (alcance - rayo.distance) / Mathf.Max(suspensionDistance, 1e-4f), 0f, 1f);
            hit.collider = rayo.collider;
            hit.point = rayo.point;
            hit.normal = rayo.normal;
            hit.forwardDir = Quaternion.Euler(0f, _steerAngle, 0f) * transform.forward;
            hit.sidewaysDir = Quaternion.Euler(0f, _steerAngle, 0f) * transform.right;
            hit.force = suspensionSpring.spring * compresion * suspensionDistance;
            var rb = attachedRigidbody;
            if (rb != null)
            {
                hit.forwardSlip = Vector3.Dot(rb.velocity, hit.forwardDir);
                hit.sidewaysSlip = Vector3.Dot(rb.velocity, hit.sidewaysDir);
            }
            return true;
        }

        /// <summary>Substeps del vehículo (Unity): se acepta y se guarda.</summary>
        public static void ConfigureVehicleSubsteps(float speedThreshold, int stepsBelowThreshold, int stepsAboveThreshold)
        {
            VehicleSubsteps = (speedThreshold, stepsBelowThreshold, stepsAboveThreshold);
        }

        internal static (float, int, int) VehicleSubsteps { get; private set; } = (5f, 5, 1);
    }

    /// <summary>Movimiento por eje de ConfigurableJoint (valores de Unity).</summary>
    public enum ConfigurableJointMotion
    {
        Locked = 0,
        Limited = 1,
        Free = 2,
    }

    /// <summary>Límite blando de joint de Unity.</summary>
    [Serializable]
    public struct SoftJointLimit
    {
        public float limit;
        public float bounciness;
        public float contactDistance;
    }

    /// <summary>Muelle de límite de joint de Unity.</summary>
    [Serializable]
    public struct SoftJointLimitSpring
    {
        public float spring;
        public float damper;
    }

    /// <summary>Drive de joint de Unity.</summary>
    [Serializable]
    public struct JointDrive
    {
        public float positionSpring;
        public float positionDamper;
        public float maximumForce;
        public bool useAcceleration;
    }

    /// <summary>Modo de proyección de ConfigurableJoint (Unity).</summary>
    public enum JointProjectionMode
    {
        None = 0,
        PositionAndRotation = 1,
    }

    /// <summary>
    /// Articulación configurable de Unity: 6 grados de libertad con
    /// límites y drives. La simulación la hace glass_physics con un
    /// GenericJoint de Rapier creado desde el autorado de la escena;
    /// esta fachada guarda el estado completo con los tipos de Unity.
    /// </summary>
    public class ConfigurableJoint : Joint
    {
        public Vector3 secondaryAxis { get; set; } = Vector3.up;
        public bool autoConfigureConnectedAnchor { get; set; } = true;
        public Vector3 connectedAnchor { get; set; }
        public ConfigurableJointMotion xMotion { get; set; }
        public ConfigurableJointMotion yMotion { get; set; }
        public ConfigurableJointMotion zMotion { get; set; }
        public ConfigurableJointMotion angularXMotion { get; set; }
        public ConfigurableJointMotion angularYMotion { get; set; }
        public ConfigurableJointMotion angularZMotion { get; set; }
        public SoftJointLimit linearLimit { get; set; }
        public SoftJointLimit lowAngularXLimit { get; set; }
        public SoftJointLimit highAngularXLimit { get; set; }
        public SoftJointLimit angularYLimit { get; set; }
        public SoftJointLimit angularZLimit { get; set; }
        public SoftJointLimitSpring linearLimitSpring { get; set; }
        public SoftJointLimitSpring angularXLimitSpring { get; set; }
        public SoftJointLimitSpring angularYZLimitSpring { get; set; }
        public Vector3 targetPosition { get; set; }
        public Vector3 targetVelocity { get; set; }
        public JointDrive xDrive { get; set; }
        public JointDrive yDrive { get; set; }
        public JointDrive zDrive { get; set; }
        public Quaternion targetRotation { get; set; } = Quaternion.identity;
        public Vector3 targetAngularVelocity { get; set; }
        public JointDrive angularXDrive { get; set; }
        public JointDrive angularYZDrive { get; set; }
        public JointDrive slerpDrive { get; set; }
        public JointProjectionMode projectionMode { get; set; }
        public float projectionDistance { get; set; } = 0.1f;
        public float projectionAngle { get; set; } = 180f;
        public bool configuredInWorldSpace { get; set; }
        public bool swapBodies { get; set; }
        public float massScale { get; set; } = 1f;
        public float connectedMassScale { get; set; } = 1f;
        public bool enablePreprocessing { get; set; } = true;
    }

    /// <summary>Articulación de personaje de Unity (límites twist/swing).</summary>
    public class CharacterJoint : Joint
    {
        public Vector3 swingAxis { get; set; } = Vector3.right;
        public SoftJointLimit lowTwistLimit { get; set; }
        public SoftJointLimit highTwistLimit { get; set; }
        public SoftJointLimit swing1Limit { get; set; }
        public SoftJointLimit swing2Limit { get; set; }
        public SoftJointLimitSpring twistLimitSpring { get; set; }
        public SoftJointLimitSpring swingLimitSpring { get; set; }
        public bool enableProjection { get; set; }
        public float projectionDistance { get; set; } = 0.1f;
        public float projectionAngle { get; set; } = 180f;
    }
}
