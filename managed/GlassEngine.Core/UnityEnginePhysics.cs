using System;
using CorePhysics = GlassEngine.Core.Physics.Physics;
using InteropVector3 = GlassEngine.Core.Interop.Vector3;
using InteropQuaternion = GlassEngine.Core.Interop.Quaternion;

namespace UnityEngine
{
    /// <summary>
    /// Resultado de un raycast en la fachada estilo Unity. `EntityId` es el
    /// identificador de la entidad golpeada; `transform`, `collider` y
    /// `rigidbody` resuelven a los objetos reales de esa entidad (null si
    /// el hit es default o, en `rigidbody`, si la entidad es un personaje
    /// o no tiene cuerpo, como en Unity).
    /// </summary>
    public struct RaycastHit
    {
        public ulong EntityId;
        public Vector3 point;
        public Vector3 normal;
        public float distance;

        /// <summary>Transform de la entidad golpeada (null si no hay hit).</summary>
        public Transform? transform => Physics.TransformDe(EntityId);

        /// <summary>Collider de la entidad golpeada (null si no hay hit).</summary>
        public Collider? collider => EntityId == 0 ? null : Physics.EnvolverCollider(EntityId);

        /// <summary>
        /// Rigidbody de la entidad golpeada; null si no tiene cuerpo o es
        /// un CharacterController (en Unity, golpear un personaje da
        /// rigidbody null).
        /// </summary>
        public Rigidbody? rigidbody => Physics.EnvolverRigidbody(EntityId);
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
    /// Fachada estilo Unity sobre GlassEngine.Core.Physics.Physics y los
    /// puentes de consulta del mundo físico. Las consultas excluyen
    /// sensores (triggers) y colliders deshabilitados, como Unity con
    /// QueryTriggerInteraction.Ignore; el parámetro
    /// `queryTriggerInteraction` se acepta por compatibilidad de firma y
    /// de momento no cambia el resultado.
    /// </summary>
    public static class Physics
    {
        /// <summary>Máscara de capas por defecto de los raycasts de Unity (todas menos Ignore Raycast).</summary>
        public const int DefaultRaycastLayers = -5;

        /// <summary>Máscara de todas las capas (defecto de los Overlap* de Unity).</summary>
        public const int AllLayers = -1;

        /// <summary>En Unity sincroniza los Transform con la física; aquí se guarda el ajuste (v1).</summary>
        public static bool autoSyncTransforms { get; set; } = false;

        /// <summary>
        /// Sincroniza los Transform con el mundo físico, como en
        /// Unity. Divergencia v1: el motor ya sincroniza al paso
        /// de física, así que es un no-op declarado.
        /// </summary>
        public static void SyncTransforms() { }

        private static readonly System.Collections.Generic.HashSet<(ulong, ulong)> _paresIgnorados = new();

        /// <summary>
        /// Ignora (o deja de ignorar) la colisión entre dos
        /// colliders concretos, como en Unity. Divergencia v1: el
        /// par se registra en respaldo local; el filtro nativo por
        /// par aún no existe (la matriz por capas sí).
        /// </summary>
        public static void IgnoreCollision(Collider collider1, Collider collider2, bool ignore = true)
        {
            if (collider1 is null || collider2 is null) return;
            var par = collider1.EntityId < collider2.EntityId
                ? (collider1.EntityId, collider2.EntityId)
                : (collider2.EntityId, collider1.EntityId);
            if (ignore) _paresIgnorados.Add(par);
            else _paresIgnorados.Remove(par);
        }

        /// <summary>Si el par está registrado como ignorado.</summary>
        public static bool GetIgnoreCollision(Collider collider1, Collider collider2)
        {
            if (collider1 is null || collider2 is null) return false;
            var par = collider1.EntityId < collider2.EntityId
                ? (collider1.EntityId, collider2.EntityId)
                : (collider2.EntityId, collider1.EntityId);
            return _paresIgnorados.Contains(par);
        }

        /// <summary>
        /// Penetración entre dos colliders, como en Unity.
        /// Divergencia v1: se calcula sobre los bounds de ambos
        /// (sin forma exacta nativa todavía).
        /// </summary>
        public static bool ComputePenetration(
            Collider colliderA, Vector3 positionA, Quaternion rotationA,
            Collider colliderB, Vector3 positionB, Quaternion rotationB,
            out Vector3 direction, out float distance)
        {
            direction = Vector3.zero;
            distance = 0f;
            if (colliderA is null || colliderB is null) return false;
            var a = colliderA.bounds;
            var b = colliderB.bounds;
            float solapeX = System.Math.Min(a.max.x, b.max.x) - System.Math.Max(a.min.x, b.min.x);
            float solapeY = System.Math.Min(a.max.y, b.max.y) - System.Math.Max(a.min.y, b.min.y);
            float solapeZ = System.Math.Min(a.max.z, b.max.z) - System.Math.Max(a.min.z, b.min.z);
            if (solapeX <= 0f || solapeY <= 0f || solapeZ <= 0f) return false;
            if (solapeX <= solapeY && solapeX <= solapeZ)
            {
                distance = solapeX;
                direction = a.center.x < b.center.x ? Vector3.right : Vector3.left;
            }
            else if (solapeY <= solapeZ)
            {
                distance = solapeY;
                direction = a.center.y < b.center.y ? Vector3.up : Vector3.down;
            }
            else
            {
                distance = solapeZ;
                direction = a.center.z < b.center.z ? Vector3.forward : Vector3.back;
            }
            return true;
        }

        // El nativo exige distancia finita; el Infinity de Unity se
        // traduce a un alcance enorme pero finito.
        private static float DistanciaFinita(float maxDistance)
            => float.IsFinite(maxDistance) ? maxDistance : 100000f;

        /// <summary>Transform real de una entidad (null si id 0).</summary>
        internal static Transform? TransformDe(ulong entityId)
            => entityId == 0 ? null : GameObject.GetOrCreateConNombreReal(entityId).transform;

        /// <summary>
        /// Envuelve el id de una entidad en su Collider de fachada: el
        /// componente real si existe (incluido el CharacterController
        /// materializado) o una envoltura mínima sobre su GameObject.
        /// </summary>
        internal static Collider EnvolverCollider(ulong entityId)
        {
            var go = GameObject.GetOrCreateConNombreReal(entityId);
            return go.GetComponent<Collider>() ?? new Collider { gameObject = go };
        }

        /// <summary>
        /// Rigidbody real de una entidad: null si no tiene cuerpo o es un
        /// personaje. GetComponent materializa y cachea el componente,
        /// así que la identidad se conserva entre accesos.
        /// </summary>
        internal static Rigidbody? EnvolverRigidbody(ulong entityId)
        {
            if (entityId == 0)
                return null;
            if (GlassEngine.Core.RuntimeBridge.CharacterInfo(entityId, out _, out _, out _))
                return null;
            return GameObject.GetOrCreateConNombreReal(entityId).GetComponent<Rigidbody>();
        }

        private static RaycastHit Convertir(GlassEngine.Core.Interop.PhysicsHitFfi h) => new()
        {
            EntityId = h.EntityId,
            point = new Vector3(h.PointX, h.PointY, h.PointZ),
            normal = new Vector3(h.NormalX, h.NormalY, h.NormalZ),
            distance = h.Distance,
        };

        private static RaycastHit[] ConvertirTodos(GlassEngine.Core.Interop.PhysicsHitFfi[] hits)
        {
            var resultado = new RaycastHit[hits.Length];
            for (int i = 0; i < hits.Length; i++)
                resultado[i] = Convertir(hits[i]);
            return resultado;
        }

        private static int EscribirNonAlloc(GlassEngine.Core.Interop.PhysicsHitFfi[] hits, RaycastHit[] results)
        {
            int n = Math.Min(hits.Length, results.Length);
            for (int i = 0; i < n; i++)
                results[i] = Convertir(hits[i]);
            return n;
        }

        private static Collider[] EnvolverTodos(ulong[] ids)
        {
            var resultado = new Collider[ids.Length];
            for (int i = 0; i < ids.Length; i++)
                resultado[i] = EnvolverCollider(ids[i]);
            return resultado;
        }

        private static int EscribirNonAlloc(ulong[] ids, Collider[] results)
        {
            int n = Math.Min(ids.Length, results.Length);
            for (int i = 0; i < n; i++)
                results[i] = EnvolverCollider(ids[i]);
            return n;
        }

        // --- Gravedad y matriz de capas ---

        /// <summary>
        /// Gravedad del mundo físico (Physics.gravity de Unity). Leerla
        /// devuelve el valor real del mundo; escribirla lo cambia para
        /// todos los cuerpos (cada Rigidbody conserva su useGravity y su
        /// gravityScale).
        /// </summary>
        public static Vector3 gravity
        {
            get => GlassEngine.Core.RuntimeBridge.GetGravity(out InteropVector3 g)
                ? new Vector3(g.X, g.Y, g.Z)
                : new Vector3(0f, -9.81f, 0f);
            set => GlassEngine.Core.RuntimeBridge.SetGravity(
                new InteropVector3(value.x, value.y, value.z));
        }

        /// <summary>
        /// Hace que las capas `layer1` y `layer2` dejen de colisionar
        /// entre sí (o vuelvan a hacerlo con `ignore: false`), como en
        /// Unity. Afecta a las colisiones entre cuerpos; las consultas
        /// (raycast/overlap) siguen usando su propia máscara.
        /// </summary>
        public static void IgnoreLayerCollision(int layer1, int layer2, bool ignore = true)
            => GlassEngine.Core.RuntimeBridge.SetIgnoreLayerCollision(layer1, layer2, ignore);

        /// <summary>¿Están las capas `layer1` y `layer2` ignorándose entre sí?</summary>
        public static bool GetIgnoreLayerCollision(int layer1, int layer2)
            => GlassEngine.Core.RuntimeBridge.GetIgnoreLayerCollision(layer1, layer2);

        // --- Raycast (un impacto) ---

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance)
        {
            return Raycast(origin, direction, out hit, maxDistance, (ulong)0);
        }

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance, ulong excludeEntityId)
        {
            hit = default;
            var o = new InteropVector3(origin.x, origin.y, origin.z);
            var d = new InteropVector3(direction.x, direction.y, direction.z);
            if (!CorePhysics.Raycast(o, d, out var coreHit, DistanciaFinita(maxDistance), excludeEntityId))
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
            if (!CorePhysics.RaycastMasked(o, d, out var coreHit, DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0))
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

        /// <summary>
        /// Raycast de 6 argumentos de Unity. El
        /// QueryTriggerInteraction se acepta por firma y de
        /// momento no cambia el resultado (declarado, FF-2).
        /// </summary>
        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit,
            float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction)
            => Raycast(origin, direction, out hit, maxDistance, layerMask);

        // --- RaycastAll / RaycastNonAlloc ---

        /// <summary>
        /// Todos los impactos del rayo, ordenados por distancia
        /// (RaycastAll de Unity). Un impacto por collider.
        /// </summary>
        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            var hits = GlassEngine.Core.RuntimeBridge.CastRayAll(
                new InteropVector3(origin.x, origin.y, origin.z),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0);
            return ConvertirTodos(hits);
        }

        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction, float maxDistance)
            => RaycastAll(origin, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction)
            => RaycastAll(origin, direction, Mathf.Infinity, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] RaycastAll(Ray ray, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => RaycastAll(ray.origin, ray.direction, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>
        /// Como RaycastAll pero escribiendo en el búfer del llamante;
        /// devuelve cuántos impactos se escribieron (los más cercanos).
        /// </summary>
        public static int RaycastNonAlloc(Vector3 origin, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0) return 0;
            var hits = GlassEngine.Core.RuntimeBridge.CastRayAll(
                new InteropVector3(origin.x, origin.y, origin.z),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0);
            return EscribirNonAlloc(hits, results);
        }

        public static int RaycastNonAlloc(Vector3 origin, Vector3 direction, RaycastHit[] results, float maxDistance)
            => RaycastNonAlloc(origin, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static int RaycastNonAlloc(Ray ray, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => RaycastNonAlloc(ray.origin, ray.direction, results, maxDistance, layerMask, queryTriggerInteraction);

        // --- Barridos de forma: SphereCast / CapsuleCast / BoxCast ---

        private static bool CastForma(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, out RaycastHit hit, float maxDistance, LayerMask layerMask)
        {
            hit = default;
            if (!GlassEngine.Core.RuntimeBridge.CastShape(kind,
                    new InteropVector3(a.x, a.y, a.z),
                    new InteropVector3(b.x, b.y, b.z),
                    radius,
                    new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                    new InteropVector3(direction.x, direction.y, direction.z),
                    DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0,
                    out ulong entityId, out InteropVector3 point, out InteropVector3 normal, out float distance))
                return false;
            hit = new RaycastHit
            {
                EntityId = entityId,
                point = new Vector3(point.X, point.Y, point.Z),
                normal = new Vector3(normal.X, normal.Y, normal.Z),
                distance = distance,
            };
            return true;
        }

        private static RaycastHit[] CastFormaTodas(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, float maxDistance, LayerMask layerMask)
        {
            var hits = GlassEngine.Core.RuntimeBridge.CastShapeAll(kind,
                new InteropVector3(a.x, a.y, a.z),
                new InteropVector3(b.x, b.y, b.z),
                radius,
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0);
            return ConvertirTodos(hits);
        }

        private static int CastFormaNonAlloc(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask)
        {
            if (results is null || results.Length == 0) return 0;
            var hits = GlassEngine.Core.RuntimeBridge.CastShapeAll(kind,
                new InteropVector3(a.x, a.y, a.z),
                new InteropVector3(b.x, b.y, b.z),
                radius,
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0);
            return EscribirNonAlloc(hits, results);
        }

        /// <summary>Barrido de esfera: como un raycast con grosor (SphereCast de Unity).</summary>
        public static bool SphereCast(Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(0, origin, Vector3.zero, radius, Quaternion.identity, direction, out hitInfo, maxDistance, layerMask);

        public static bool SphereCast(Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance)
            => SphereCast(origin, radius, direction, out hitInfo, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static bool SphereCast(Ray ray, float radius, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCast(ray.origin, radius, ray.direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Todos los impactos del barrido de esfera, por distancia.</summary>
        public static RaycastHit[] SphereCastAll(Vector3 origin, float radius, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(0, origin, Vector3.zero, radius, Quaternion.identity, direction, maxDistance, layerMask);

        public static RaycastHit[] SphereCastAll(Vector3 origin, float radius, Vector3 direction, float maxDistance)
            => SphereCastAll(origin, radius, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] SphereCastAll(Ray ray, float radius, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCastAll(ray.origin, radius, ray.direction, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Como SphereCastAll escribiendo en el búfer del llamante.</summary>
        public static int SphereCastNonAlloc(Vector3 origin, float radius, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(0, origin, Vector3.zero, radius, Quaternion.identity, direction, results, maxDistance, layerMask);

        public static int SphereCastNonAlloc(Vector3 origin, float radius, Vector3 direction, RaycastHit[] results, float maxDistance)
            => SphereCastNonAlloc(origin, radius, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static int SphereCastNonAlloc(Ray ray, float radius, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCastNonAlloc(ray.origin, radius, ray.direction, results, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Barrido de cápsula entre dos puntos (CapsuleCast de Unity).</summary>
        public static bool CapsuleCast(Vector3 point1, Vector3 point2, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(1, point1, point2, radius, Quaternion.identity, direction, out hitInfo, maxDistance, layerMask);

        public static bool CapsuleCast(Vector3 point1, Vector3 point2, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance)
            => CapsuleCast(point1, point2, radius, direction, out hitInfo, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Todos los impactos del barrido de cápsula, por distancia.</summary>
        public static RaycastHit[] CapsuleCastAll(Vector3 point1, Vector3 point2, float radius, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(1, point1, point2, radius, Quaternion.identity, direction, maxDistance, layerMask);

        public static RaycastHit[] CapsuleCastAll(Vector3 point1, Vector3 point2, float radius, Vector3 direction, float maxDistance)
            => CapsuleCastAll(point1, point2, radius, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Como CapsuleCastAll escribiendo en el búfer del llamante.</summary>
        public static int CapsuleCastNonAlloc(Vector3 point1, Vector3 point2, float radius, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(1, point1, point2, radius, Quaternion.identity, direction, results, maxDistance, layerMask);

        public static int CapsuleCastNonAlloc(Vector3 point1, Vector3 point2, float radius, Vector3 direction, RaycastHit[] results, float maxDistance)
            => CapsuleCastNonAlloc(point1, point2, radius, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Barrido de caja orientada (BoxCast de Unity).</summary>
        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(2, center, halfExtents, 0f, orientation, direction, out hitInfo, maxDistance, layerMask);

        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo, Quaternion orientation, float maxDistance)
            => BoxCast(center, halfExtents, direction, out hitInfo, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo)
            => BoxCast(center, halfExtents, direction, out hitInfo, Quaternion.identity, Mathf.Infinity, (LayerMask)DefaultRaycastLayers);

        /// <summary>Todos los impactos del barrido de caja, por distancia.</summary>
        public static RaycastHit[] BoxCastAll(Vector3 center, Vector3 halfExtents, Vector3 direction, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(2, center, halfExtents, 0f, orientation, direction, maxDistance, layerMask);

        public static RaycastHit[] BoxCastAll(Vector3 center, Vector3 halfExtents, Vector3 direction, Quaternion orientation, float maxDistance)
            => BoxCastAll(center, halfExtents, direction, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Como BoxCastAll escribiendo en el búfer del llamante.</summary>
        public static int BoxCastNonAlloc(Vector3 center, Vector3 halfExtents, Vector3 direction, RaycastHit[] results, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(2, center, halfExtents, 0f, orientation, direction, results, maxDistance, layerMask);

        public static int BoxCastNonAlloc(Vector3 center, Vector3 halfExtents, Vector3 direction, RaycastHit[] results, Quaternion orientation, float maxDistance)
            => BoxCastNonAlloc(center, halfExtents, direction, results, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        // --- Solapes: OverlapSphere / OverlapCapsule / OverlapBox ---

        /// <summary>Colliders que intersectan la esfera (OverlapSphere de Unity).</summary>
        public static Collider[] OverlapSphere(Vector3 position, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                new InteropVector3(position.x, position.y, position.z),
                radius, unchecked((uint)layerMask.value), 0);
            return EnvolverTodos(ids);
        }

        public static Collider[] OverlapSphere(Vector3 position, float radius)
            => OverlapSphere(position, radius, (LayerMask)AllLayers);

        /// <summary>Como OverlapSphere escribiendo en el búfer del llamante.</summary>
        public static int OverlapSphereNonAlloc(Vector3 position, float radius, Collider[] results, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                new InteropVector3(position.x, position.y, position.z),
                radius, unchecked((uint)layerMask.value), 0);
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapSphereNonAlloc(Vector3 position, float radius, Collider[] results)
            => OverlapSphereNonAlloc(position, radius, results, (LayerMask)AllLayers);

        /// <summary>Colliders que intersectan la cápsula entre dos puntos (OverlapCapsule de Unity).</summary>
        public static Collider[] OverlapCapsule(Vector3 point0, Vector3 point1, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                new InteropVector3(point0.x, point0.y, point0.z),
                new InteropVector3(point1.x, point1.y, point1.z),
                radius, unchecked((uint)layerMask.value), 0);
            return EnvolverTodos(ids);
        }

        public static Collider[] OverlapCapsule(Vector3 point0, Vector3 point1, float radius)
            => OverlapCapsule(point0, point1, radius, (LayerMask)AllLayers);

        /// <summary>Como OverlapCapsule escribiendo en el búfer del llamante.</summary>
        public static int OverlapCapsuleNonAlloc(Vector3 point0, Vector3 point1, float radius, Collider[] results, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                new InteropVector3(point0.x, point0.y, point0.z),
                new InteropVector3(point1.x, point1.y, point1.z),
                radius, unchecked((uint)layerMask.value), 0);
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapCapsuleNonAlloc(Vector3 point0, Vector3 point1, float radius, Collider[] results)
            => OverlapCapsuleNonAlloc(point0, point1, radius, results, (LayerMask)AllLayers);

        public static Collider[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0);
            return EnvolverTodos(ids);
        }

        public static Collider[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation)
            => OverlapBox(center, halfExtents, rotation, (LayerMask)AllLayers);

        /// <summary>
        /// Como OverlapBox pero escribiendo en el búfer del llamante;
        /// devuelve cuántos colliders se escribieron.
        /// </summary>
        public static int OverlapBoxNonAlloc(Vector3 center, Vector3 halfExtents, Collider[] results, Quaternion rotation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0);
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapBoxNonAlloc(Vector3 center, Vector3 halfExtents, Collider[] results, Quaternion rotation)
            => OverlapBoxNonAlloc(center, halfExtents, results, rotation, (LayerMask)AllLayers);

        // --- Comprobaciones booleanas: CheckSphere / CheckBox / CheckCapsule ---

        /// <summary>¿Hay algún collider dentro de la esfera? (CheckSphere de Unity).</summary>
        public static bool CheckSphere(Vector3 position, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                new InteropVector3(position.x, position.y, position.z),
                radius, unchecked((uint)layerMask.value), 0).Length > 0;

        public static bool CheckSphere(Vector3 position, float radius)
            => CheckSphere(position, radius, (LayerMask)AllLayers);

        /// <summary>¿Hay algún collider dentro de la caja orientada? (CheckBox de Unity).</summary>
        public static bool CheckBox(Vector3 center, Vector3 halfExtents, Quaternion orientation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(orientation.x, orientation.y, orientation.z, orientation.w),
                unchecked((uint)layerMask.value), 0).Length > 0;

        public static bool CheckBox(Vector3 center, Vector3 halfExtents, Quaternion orientation)
            => CheckBox(center, halfExtents, orientation, (LayerMask)AllLayers);

        public static bool CheckBox(Vector3 center, Vector3 halfExtents)
            => CheckBox(center, halfExtents, Quaternion.identity, (LayerMask)AllLayers);

        /// <summary>¿Hay algún collider dentro de la cápsula entre dos puntos? (CheckCapsule de Unity).</summary>
        public static bool CheckCapsule(Vector3 start, Vector3 end, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                new InteropVector3(start.x, start.y, start.z),
                new InteropVector3(end.x, end.y, end.z),
                radius, unchecked((uint)layerMask.value), 0).Length > 0;

        public static bool CheckCapsule(Vector3 start, Vector3 end, float radius)
            => CheckCapsule(start, end, radius, (LayerMask)AllLayers);
    }
}
