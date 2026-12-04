using System;
using CorePhysics = GlassEngine.Core.Physics.Physics;
using InteropVector3 = GlassEngine.Core.Interop.Vector3;

namespace UnityEngine
{
    /// <summary>
    /// Resultado de un raycast en la fachada estilo Unity. `EntityId` es el
    /// identificador de la entidad golpeada (la fachada no tiene un tipo
    /// Collider propio que devolver).
    /// </summary>
    public struct RaycastHit
    {
        public ulong EntityId;
        public Vector3 point;
        public Vector3 normal;
        public float distance;
    }

    /// <summary>
    /// Rayo geométrico (origen + dirección), como el `Ray` de Unity:
    /// lo que devuelven las cámaras y lo que aceptan los raycasts.
    /// </summary>
    public struct Ray
    {
        public Vector3 origin;
        public Vector3 direction;

        public Ray(Vector3 origin, Vector3 direction)
        {
            this.origin = origin;
            this.direction = direction;
        }

        public Vector3 GetPoint(float distance) => origin + direction * distance;

        public override string ToString() => $"Origin: {origin}, Dir: {direction}";
    }

    /// <summary>
    /// Fachada estilo Unity sobre GlassEngine.Core.Physics.Physics.
    /// </summary>
    public static class Physics
    {
        /// <summary>Máscara de capas por defecto de los raycasts de Unity (todas menos Ignore Raycast).</summary>
        public const int DefaultRaycastLayers = -5;

        /// <summary>En Unity sincroniza los Transform con la física; aquí se guarda el ajuste (v1).</summary>
        public static bool autoSyncTransforms { get; set; } = false;

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance)
        {
            return Raycast(origin, direction, out hit, maxDistance, (ulong)0);
        }

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance, ulong excludeEntityId)
        {
            hit = default;
            var o = new InteropVector3(origin.x, origin.y, origin.z);
            var d = new InteropVector3(direction.x, direction.y, direction.z);
            if (!CorePhysics.Raycast(o, d, out var coreHit, maxDistance, excludeEntityId))
            {
                return false;
            }
            hit = new RaycastHit
            {
                EntityId = coreHit.EntityId,
                point = new Vector3(coreHit.Point.X, coreHit.Point.Y, coreHit.Point.Z),
                normal = new Vector3(coreHit.Normal.X, coreHit.Normal.Y, coreHit.Normal.Z),
                distance = coreHit.Distance,
            };
            return true;
        }

        // --- Sobrecargas con LayerMask (fachada F3, las formas de Unity) ---

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance, LayerMask layerMask)
        {
            hit = default;
            var o = new InteropVector3(origin.x, origin.y, origin.z);
            var d = new InteropVector3(direction.x, direction.y, direction.z);
            if (!CorePhysics.RaycastMasked(o, d, out var coreHit, maxDistance, unchecked((uint)layerMask.value), 0))
            {
                return false;
            }
            hit = new RaycastHit
            {
                EntityId = coreHit.EntityId,
                point = new Vector3(coreHit.Point.X, coreHit.Point.Y, coreHit.Point.Z),
                normal = new Vector3(coreHit.Normal.X, coreHit.Normal.Y, coreHit.Normal.Z),
                distance = coreHit.Distance,
            };
            return true;
        }

        public static bool Raycast(Ray ray, out RaycastHit hit, float maxDistance, LayerMask layerMask)
        {
            return Raycast(ray.origin, ray.direction, out hit, maxDistance, layerMask);
        }

        public static bool Raycast(Vector3 origin, Vector3 direction, float maxDistance, LayerMask layerMask)
        {
            return Raycast(origin, direction, out _, maxDistance, layerMask);
        }

        public static bool Raycast(Ray ray, float maxDistance, LayerMask layerMask)
        {
            return Raycast(ray.origin, ray.direction, out _, maxDistance, layerMask);
        }

        // --- Solapes de caja (fachada F-Dungeon) ---

        /// <summary>Envuelve el id de una entidad golpeada en su Collider de fachada.</summary>
        private static Collider EnvolverCollider(ulong entityId)
        {
            var go = GameObject.GetOrCreate(entityId);
            return go.GetComponent<Collider>() ?? new Collider { gameObject = go };
        }

        public static Collider[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new GlassEngine.Core.Interop.Quaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0);
            var resultado = new Collider[ids.Length];
            for (int i = 0; i < ids.Length; i++)
                resultado[i] = EnvolverCollider(ids[i]);
            return resultado;
        }

        public static Collider[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation)
            => OverlapBox(center, halfExtents, rotation, (LayerMask)(-1));

        /// <summary>
        /// Como OverlapBox pero escribiendo en el búfer del llamante;
        /// devuelve cuántos colliders se escribieron (la forma que
        /// usa el Dungeon: OverlapBoxNonAlloc).
        /// </summary>
        public static int OverlapBoxNonAlloc(Vector3 center, Vector3 halfExtents, Collider[] results, Quaternion rotation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new GlassEngine.Core.Interop.Quaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0);
            int n = Math.Min(ids.Length, results.Length);
            for (int i = 0; i < n; i++)
                results[i] = EnvolverCollider(ids[i]);
            return n;
        }

        public static int OverlapBoxNonAlloc(Vector3 center, Vector3 halfExtents, Collider[] results, Quaternion rotation)
            => OverlapBoxNonAlloc(center, halfExtents, results, rotation, (LayerMask)(-1));
    }
}
