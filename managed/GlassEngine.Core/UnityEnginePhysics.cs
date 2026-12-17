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
        /// <summary>Baricéntricas del triángulo golpeado (solo MeshCollider; cero si no).</summary>
        public Vector3 barycentricCoordinate;
        /// <summary>Índice del triángulo golpeado (solo MeshCollider; -1 si no).</summary>
        public int triangleIndex;
        /// <summary>UV0 en el punto de impacto. La forma física no retiene UVs,
        /// así que vale (0,0) como en Unity sin UV/readable; declarado.</summary>
        public Vector2 textureCoord;
        /// <summary>UV1 en el punto de impacto; (0,0) sin UV1, como Unity.</summary>
        public Vector2 textureCoord2;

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
    /// Fachada estilo Unity sobre los puentes de consulta del mundo
    /// físico. Semántica Unity: máscara por defecto
    /// DefaultRaycastLayers en raycasts, triggers según
    /// queriesHitTriggers/QueryTriggerInteraction, backfaces según
    /// queriesHitBackfaces, origen dentro de un collider no lo detecta.
    /// </summary>
    public static class Physics
    {
        /// <summary>Máscara de capas por defecto de los raycasts de Unity (todas menos Ignore Raycast).</summary>
        public const int DefaultRaycastLayers = -5;

        /// <summary>Máscara de todas las capas (defecto de los Overlap* de Unity).</summary>
        public const int AllLayers = -1;

        /// <summary>Capa Ignore Raycast de Unity (índice, no máscara).</summary>
        public const int IgnoreRaycastLayer = 2;

        /// <summary>Si las consultas golpean triggers por defecto (Unity: true).</summary>
        public static bool queriesHitTriggers { get; set; } = true;

        /// <summary>Si los raycasts golpean backfaces de malla (Unity: false).</summary>
        public static bool queriesHitBackfaces { get; set; } = false;

        // Flags FFI: bit0 = golpear triggers, bit1 = golpear backfaces.
        private static int Flags(QueryTriggerInteraction qti)
        {
            bool triggers = qti switch
            {
                QueryTriggerInteraction.Ignore => false,
                QueryTriggerInteraction.Collide => true,
                _ => queriesHitTriggers,
            };
            return (triggers ? 1 : 0) | (queriesHitBackfaces ? 2 : 0);
        }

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
            => float.IsPositiveInfinity(maxDistance) ? 100000f : maxDistance;

        private static bool EsFinito(Vector3 v)
            => float.IsFinite(v.x) && float.IsFinite(v.y) && float.IsFinite(v.z);

        private static bool EsFinito(Quaternion q)
            => float.IsFinite(q.x) && float.IsFinite(q.y) && float.IsFinite(q.z) && float.IsFinite(q.w);

        // Dirección normalizada sin desbordar con componentes enormes
        // ni perder direcciones diminutas pero válidas (Unity normaliza).
        private static Vector3 DireccionSegura(Vector3 direction)
        {
            float m = Math.Max(Math.Abs(direction.x),
                Math.Max(Math.Abs(direction.y), Math.Abs(direction.z)));
            return m > 0f ? (direction / m).normalized : Vector3.zero;
        }

        // Rotación unitaria; el cuaternión cero/default vale identidad,
        // como en la fachada Quaternion.normalized.
        private static Quaternion RotacionSegura(Quaternion q)
        {
            float m = Math.Max(Math.Max(Math.Abs(q.x), Math.Abs(q.y)),
                Math.Max(Math.Abs(q.z), Math.Abs(q.w)));
            return m > 0f
                ? new Quaternion(q.x / m, q.y / m, q.z / m, q.w / m).normalized
                : Quaternion.identity;
        }

        // Unity no lanza por una consulta degenerada (origen/dirección
        // NaN de un cálculo de gameplay, dirección cero o distancia
        // negativa): simplemente no hay impacto. Lanzar aquí rompía
        // el FixedUpdate entero del personaje (NeoFPS, 2026-12-17).
        private static bool ConsultaRayoValida(Vector3 origin, Vector3 direction, float maxDistance)
            => EsFinito(origin) && EsFinito(direction)
               && (direction.x != 0f || direction.y != 0f || direction.z != 0f)
               && !float.IsNaN(maxDistance) && maxDistance >= 0f;

        private static bool ConsultaFormaValida(int kind, Vector3 a, Vector3 b, float radius,
            Quaternion rotation, Vector3 direction, float maxDistance)
            => ConsultaRayoValida(a, direction, maxDistance)
               && EsFinito(b) && EsFinito(rotation)
               && float.IsFinite(radius) && radius >= 0f
               && (kind != 2 || (b.x >= 0f && b.y >= 0f && b.z >= 0f));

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
            barycentricCoordinate = new Vector3(h.BaryX, h.BaryY, h.BaryZ),
            triangleIndex = h.TriangleIndex,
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

        private static bool RaycastInterno(Vector3 origin, Vector3 direction, out RaycastHit hit,
            float maxDistance, LayerMask layerMask, QueryTriggerInteraction qti, ulong excludeEntityId)
        {
            hit = default;
            hit.triangleIndex = -1;
            if (!ConsultaRayoValida(origin, direction, maxDistance)) return false;
            direction = DireccionSegura(direction);
            if (!GlassEngine.Core.RuntimeBridge.CastRayMasked(
                    new InteropVector3(origin.x, origin.y, origin.z),
                    new InteropVector3(direction.x, direction.y, direction.z),
                    DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), excludeEntityId,
                    out ulong entityId, out var point, out var normal, out float distance,
                    out var bary, out int triangleIndex, Flags(qti)))
                return false;
            hit = new RaycastHit
            {
                EntityId = entityId,
                point = new Vector3(point.X, point.Y, point.Z),
                normal = new Vector3(normal.X, normal.Y, normal.Z),
                distance = distance,
                barycentricCoordinate = new Vector3(bary.X, bary.Y, bary.Z),
                triangleIndex = triangleIndex,
            };
            return true;
        }

        /// <summary>Raycast sin máscara: DefaultRaycastLayers, como Unity
        /// (no golpea la capa Ignore Raycast).</summary>
        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance)
            => RaycastInterno(origin, direction, out hit, maxDistance,
                (LayerMask)DefaultRaycastLayers, QueryTriggerInteraction.UseGlobal, 0);

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance, ulong excludeEntityId)
            => RaycastInterno(origin, direction, out hit, maxDistance,
                (LayerMask)DefaultRaycastLayers, QueryTriggerInteraction.UseGlobal, excludeEntityId);

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit)
            => Raycast(origin, direction, out hit, Mathf.Infinity);

        public static bool Raycast(Ray ray, out RaycastHit hit, float maxDistance)
            => Raycast(ray.origin, ray.direction, out hit, maxDistance);

        public static bool Raycast(Ray ray, out RaycastHit hit)
            => Raycast(ray.origin, ray.direction, out hit, Mathf.Infinity);

        public static bool Raycast(Vector3 origin, Vector3 direction, float maxDistance, LayerMask layerMask)
            => Raycast(origin, direction, out _, maxDistance, layerMask);

        public static bool Raycast(Vector3 origin, Vector3 direction)
            => Raycast(origin, direction, out _, Mathf.Infinity);

        public static bool Raycast(Ray ray, float maxDistance, LayerMask layerMask)
            => Raycast(ray.origin, ray.direction, out _, maxDistance, layerMask);

        public static bool Raycast(Ray ray)
            => Raycast(ray.origin, ray.direction, out _, Mathf.Infinity);

        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit, float maxDistance, LayerMask layerMask)
            => RaycastInterno(origin, direction, out hit, maxDistance, layerMask,
                QueryTriggerInteraction.UseGlobal, 0);

        public static bool Raycast(Ray ray, out RaycastHit hit, float maxDistance, LayerMask layerMask)
            => Raycast(ray.origin, ray.direction, out hit, maxDistance, layerMask);

        /// <summary>Raycast de 6 argumentos de Unity, con
        /// QueryTriggerInteraction real (UseGlobal/Ignore/Collide).</summary>
        public static bool Raycast(Vector3 origin, Vector3 direction, out RaycastHit hit,
            float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction)
            => RaycastInterno(origin, direction, out hit, maxDistance, layerMask,
                queryTriggerInteraction, 0);

        public static bool Raycast(Ray ray, out RaycastHit hit, float maxDistance,
            LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction)
            => Raycast(ray.origin, ray.direction, out hit, maxDistance, layerMask, queryTriggerInteraction);

        // --- Linecast ---

        /// <summary>Segmento start→end como raycast acotado (Linecast de Unity).</summary>
        public static bool Linecast(Vector3 start, Vector3 end, out RaycastHit hit,
            LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            Vector3 delta = end - start;
            float dist = delta.magnitude;
            if (!EsFinito(start) || !EsFinito(end) || !(dist > 0f)) { hit = default; hit.triangleIndex = -1; return false; }
            return RaycastInterno(start, delta / dist, out hit, dist, layerMask, queryTriggerInteraction, 0);
        }

        public static bool Linecast(Vector3 start, Vector3 end, out RaycastHit hit)
            => Linecast(start, end, out hit, (LayerMask)DefaultRaycastLayers);

        public static bool Linecast(Vector3 start, Vector3 end, LayerMask layerMask)
            => Linecast(start, end, out _, layerMask);

        public static bool Linecast(Vector3 start, Vector3 end)
            => Linecast(start, end, out _, (LayerMask)DefaultRaycastLayers);

        /// <summary>Todos los impactos del segmento, en el búfer del llamante.</summary>
        public static int LinecastNonAlloc(Vector3 start, Vector3 end, RaycastHit[] results,
            LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            Vector3 delta = end - start;
            float dist = delta.magnitude;
            if (!EsFinito(start) || !EsFinito(end) || !(dist > 0f) || results is null || results.Length == 0) return 0;
            return RaycastNonAlloc(start, delta / dist, results, dist, layerMask, queryTriggerInteraction);
        }

        public static int LinecastNonAlloc(Vector3 start, Vector3 end, RaycastHit[] results)
            => LinecastNonAlloc(start, end, results, (LayerMask)DefaultRaycastLayers);

        // --- RaycastAll / RaycastNonAlloc ---

        [ThreadStatic] private static GlassEngine.Core.Interop.PhysicsHitFfi[]? _hitsNonAlloc;

        private static GlassEngine.Core.Interop.PhysicsHitFfi[] BufferNonAlloc(int n)
        {
            if (_hitsNonAlloc is null || _hitsNonAlloc.Length < n)
                _hitsNonAlloc = new GlassEngine.Core.Interop.PhysicsHitFfi[n];
            return _hitsNonAlloc;
        }

        /// <summary>Todos los impactos del rayo, ordenados por distancia.</summary>
        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (!ConsultaRayoValida(origin, direction, maxDistance))
                return Array.Empty<RaycastHit>();
            direction = DireccionSegura(direction);
            var hits = GlassEngine.Core.RuntimeBridge.CastRayAll(
                new InteropVector3(origin.x, origin.y, origin.z),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0,
                Flags(queryTriggerInteraction));
            return ConvertirTodos(hits);
        }

        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction, float maxDistance)
            => RaycastAll(origin, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] RaycastAll(Vector3 origin, Vector3 direction)
            => RaycastAll(origin, direction, Mathf.Infinity, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] RaycastAll(Ray ray, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => RaycastAll(ray.origin, ray.direction, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>RaycastAll escribiendo en el búfer del llamante sin
        /// asignar tras el primer uso (NonAlloc real).</summary>
        public static int RaycastNonAlloc(Vector3 origin, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null) throw new ArgumentNullException(nameof(results));
            if (results.Length == 0 || !ConsultaRayoValida(origin, direction, maxDistance)) return 0;
            direction = DireccionSegura(direction);
            var buffer = BufferNonAlloc(results.Length);
            int n = GlassEngine.Core.RuntimeBridge.CastRayAllInto(
                new InteropVector3(origin.x, origin.y, origin.z),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0,
                buffer, Flags(queryTriggerInteraction));
            n = Math.Min(n, results.Length);
            for (int i = 0; i < n; i++)
                results[i] = Convertir(buffer[i]);
            return n;
        }

        public static int RaycastNonAlloc(Vector3 origin, Vector3 direction, RaycastHit[] results, float maxDistance)
            => RaycastNonAlloc(origin, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static int RaycastNonAlloc(Ray ray, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => RaycastNonAlloc(ray.origin, ray.direction, results, maxDistance, layerMask, queryTriggerInteraction);

        // --- Barridos de forma: SphereCast / CapsuleCast / BoxCast ---

        private static bool CastForma(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, out RaycastHit hit, float maxDistance, LayerMask layerMask,
            QueryTriggerInteraction qti = QueryTriggerInteraction.UseGlobal)
        {
            hit = default;
            hit.triangleIndex = -1;
            if (!ConsultaFormaValida(kind, a, b, radius, rotation, direction, maxDistance)) return false;
            direction = DireccionSegura(direction);
            rotation = RotacionSegura(rotation);
            if (!GlassEngine.Core.RuntimeBridge.CastShape(kind,
                    new InteropVector3(a.x, a.y, a.z),
                    new InteropVector3(b.x, b.y, b.z),
                    radius,
                    new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                    new InteropVector3(direction.x, direction.y, direction.z),
                    DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0,
                    out ulong entityId, out InteropVector3 point, out InteropVector3 normal, out float distance,
                    out InteropVector3 bary, out int triangleIndex, Flags(qti)))
                return false;
            hit = new RaycastHit
            {
                EntityId = entityId,
                point = new Vector3(point.X, point.Y, point.Z),
                normal = new Vector3(normal.X, normal.Y, normal.Z),
                distance = distance,
                barycentricCoordinate = new Vector3(bary.X, bary.Y, bary.Z),
                triangleIndex = triangleIndex,
            };
            return true;
        }

        private static RaycastHit[] CastFormaTodas(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, float maxDistance, LayerMask layerMask,
            QueryTriggerInteraction qti = QueryTriggerInteraction.UseGlobal)
        {
            if (!ConsultaFormaValida(kind, a, b, radius, rotation, direction, maxDistance))
                return Array.Empty<RaycastHit>();
            direction = DireccionSegura(direction);
            rotation = RotacionSegura(rotation);
            var hits = GlassEngine.Core.RuntimeBridge.CastShapeAll(kind,
                new InteropVector3(a.x, a.y, a.z),
                new InteropVector3(b.x, b.y, b.z),
                radius,
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0, Flags(qti));
            return ConvertirTodos(hits);
        }

        private static int CastFormaNonAlloc(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
            Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask,
            QueryTriggerInteraction qti = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null) throw new ArgumentNullException(nameof(results));
            if (results.Length == 0 || !ConsultaFormaValida(kind, a, b, radius, rotation, direction, maxDistance)) return 0;
            direction = DireccionSegura(direction);
            rotation = RotacionSegura(rotation);
            var buffer = BufferNonAlloc(results.Length);
            int n = GlassEngine.Core.RuntimeBridge.CastShapeAllInto(kind,
                new InteropVector3(a.x, a.y, a.z),
                new InteropVector3(b.x, b.y, b.z),
                radius,
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                new InteropVector3(direction.x, direction.y, direction.z),
                DistanciaFinita(maxDistance), unchecked((uint)layerMask.value), 0,
                buffer, Flags(qti));
            n = Math.Min(n, results.Length);
            for (int i = 0; i < n; i++)
                results[i] = Convertir(buffer[i]);
            return n;
        }

        /// <summary>Barrido de esfera: como un raycast con grosor (SphereCast de Unity).</summary>
        public static bool SphereCast(Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(0, origin, Vector3.zero, radius, Quaternion.identity, direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        public static bool SphereCast(Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance)
            => SphereCast(origin, radius, direction, out hitInfo, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static bool SphereCast(Ray ray, float radius, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCast(ray.origin, radius, ray.direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Todos los impactos del barrido de esfera, por distancia.</summary>
        public static RaycastHit[] SphereCastAll(Vector3 origin, float radius, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(0, origin, Vector3.zero, radius, Quaternion.identity, direction, maxDistance, layerMask, queryTriggerInteraction);

        public static RaycastHit[] SphereCastAll(Vector3 origin, float radius, Vector3 direction, float maxDistance)
            => SphereCastAll(origin, radius, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static RaycastHit[] SphereCastAll(Ray ray, float radius, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCastAll(ray.origin, radius, ray.direction, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Como SphereCastAll escribiendo en el búfer del llamante.</summary>
        public static int SphereCastNonAlloc(Vector3 origin, float radius, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(0, origin, Vector3.zero, radius, Quaternion.identity, direction, results, maxDistance, layerMask, queryTriggerInteraction);

        public static int SphereCastNonAlloc(Vector3 origin, float radius, Vector3 direction, RaycastHit[] results, float maxDistance)
            => SphereCastNonAlloc(origin, radius, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static int SphereCastNonAlloc(Ray ray, float radius, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => SphereCastNonAlloc(ray.origin, radius, ray.direction, results, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Barrido de cápsula entre dos puntos (CapsuleCast de Unity).</summary>
        public static bool CapsuleCast(Vector3 point1, Vector3 point2, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(1, point1, point2, radius, Quaternion.identity, direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        public static bool CapsuleCast(Vector3 point1, Vector3 point2, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance)
            => CapsuleCast(point1, point2, radius, direction, out hitInfo, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Todos los impactos del barrido de cápsula, por distancia.</summary>
        public static RaycastHit[] CapsuleCastAll(Vector3 point1, Vector3 point2, float radius, Vector3 direction, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(1, point1, point2, radius, Quaternion.identity, direction, maxDistance, layerMask, queryTriggerInteraction);

        public static RaycastHit[] CapsuleCastAll(Vector3 point1, Vector3 point2, float radius, Vector3 direction, float maxDistance)
            => CapsuleCastAll(point1, point2, radius, direction, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Como CapsuleCastAll escribiendo en el búfer del llamante.</summary>
        public static int CapsuleCastNonAlloc(Vector3 point1, Vector3 point2, float radius, Vector3 direction, RaycastHit[] results, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(1, point1, point2, radius, Quaternion.identity, direction, results, maxDistance, layerMask, queryTriggerInteraction);

        public static int CapsuleCastNonAlloc(Vector3 point1, Vector3 point2, float radius, Vector3 direction, RaycastHit[] results, float maxDistance)
            => CapsuleCastNonAlloc(point1, point2, radius, direction, results, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Barrido de caja orientada (BoxCast de Unity).</summary>
        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastForma(2, center, halfExtents, 0f, orientation, direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo, Quaternion orientation, float maxDistance)
            => BoxCast(center, halfExtents, direction, out hitInfo, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        public static bool BoxCast(Vector3 center, Vector3 halfExtents, Vector3 direction, out RaycastHit hitInfo)
            => BoxCast(center, halfExtents, direction, out hitInfo, Quaternion.identity, Mathf.Infinity, (LayerMask)DefaultRaycastLayers);

        /// <summary>Todos los impactos del barrido de caja, por distancia.</summary>
        public static RaycastHit[] BoxCastAll(Vector3 center, Vector3 halfExtents, Vector3 direction, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaTodas(2, center, halfExtents, 0f, orientation, direction, maxDistance, layerMask, queryTriggerInteraction);

        public static RaycastHit[] BoxCastAll(Vector3 center, Vector3 halfExtents, Vector3 direction, Quaternion orientation, float maxDistance)
            => BoxCastAll(center, halfExtents, direction, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        /// <summary>Como BoxCastAll escribiendo en el búfer del llamante.</summary>
        public static int BoxCastNonAlloc(Vector3 center, Vector3 halfExtents, Vector3 direction, RaycastHit[] results, Quaternion orientation, float maxDistance, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => CastFormaNonAlloc(2, center, halfExtents, 0f, orientation, direction, results, maxDistance, layerMask, queryTriggerInteraction);

        public static int BoxCastNonAlloc(Vector3 center, Vector3 halfExtents, Vector3 direction, RaycastHit[] results, Quaternion orientation, float maxDistance)
            => BoxCastNonAlloc(center, halfExtents, direction, results, orientation, maxDistance, (LayerMask)DefaultRaycastLayers);

        // --- Solapes: OverlapSphere / OverlapCapsule / OverlapBox ---

        /// <summary>Colliders que intersectan la esfera (OverlapSphere de Unity).</summary>
        public static Collider[] OverlapSphere(Vector3 position, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (!EsFinito(position) || !float.IsFinite(radius) || radius < 0f)
                return Array.Empty<Collider>();
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                new InteropVector3(position.x, position.y, position.z),
                radius, unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
            return EnvolverTodos(ids);
        }

        public static Collider[] OverlapSphere(Vector3 position, float radius)
            => OverlapSphere(position, radius, (LayerMask)AllLayers);

        /// <summary>Como OverlapSphere escribiendo en el búfer del llamante.</summary>
        public static int OverlapSphereNonAlloc(Vector3 position, float radius, Collider[] results, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0 || !EsFinito(position) || !float.IsFinite(radius) || radius < 0f) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                new InteropVector3(position.x, position.y, position.z),
                radius, unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapSphereNonAlloc(Vector3 position, float radius, Collider[] results)
            => OverlapSphereNonAlloc(position, radius, results, (LayerMask)AllLayers);

        /// <summary>Colliders que intersectan la cápsula entre dos puntos (OverlapCapsule de Unity).</summary>
        public static Collider[] OverlapCapsule(Vector3 point0, Vector3 point1, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (!EsFinito(point0) || !EsFinito(point1) || !float.IsFinite(radius) || radius < 0f)
                return Array.Empty<Collider>();
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                new InteropVector3(point0.x, point0.y, point0.z),
                new InteropVector3(point1.x, point1.y, point1.z),
                radius, unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
            return EnvolverTodos(ids);
        }

        public static Collider[] OverlapCapsule(Vector3 point0, Vector3 point1, float radius)
            => OverlapCapsule(point0, point1, radius, (LayerMask)AllLayers);

        /// <summary>Como OverlapCapsule escribiendo en el búfer del llamante.</summary>
        public static int OverlapCapsuleNonAlloc(Vector3 point0, Vector3 point1, float radius, Collider[] results, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (results is null || results.Length == 0 || !EsFinito(point0) || !EsFinito(point1) || !float.IsFinite(radius) || radius < 0f) return 0;
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                new InteropVector3(point0.x, point0.y, point0.z),
                new InteropVector3(point1.x, point1.y, point1.z),
                radius, unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapCapsuleNonAlloc(Vector3 point0, Vector3 point1, float radius, Collider[] results)
            => OverlapCapsuleNonAlloc(point0, point1, radius, results, (LayerMask)AllLayers);

        public static Collider[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (!EsFinito(center) || !EsFinito(halfExtents) || !EsFinito(rotation)
                || halfExtents.x < 0f || halfExtents.y < 0f || halfExtents.z < 0f)
                return Array.Empty<Collider>();
            rotation = RotacionSegura(rotation);
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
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
            if (results is null || results.Length == 0 || !EsFinito(center) || !EsFinito(halfExtents) || !EsFinito(rotation)
                || halfExtents.x < 0f || halfExtents.y < 0f || halfExtents.z < 0f) return 0;
            rotation = RotacionSegura(rotation);
            ulong[] ids = GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(rotation.x, rotation.y, rotation.z, rotation.w),
                unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction));
            return EscribirNonAlloc(ids, results);
        }

        public static int OverlapBoxNonAlloc(Vector3 center, Vector3 halfExtents, Collider[] results, Quaternion rotation)
            => OverlapBoxNonAlloc(center, halfExtents, results, rotation, (LayerMask)AllLayers);

        // --- Comprobaciones booleanas: CheckSphere / CheckBox / CheckCapsule ---

        /// <summary>¿Hay algún collider dentro de la esfera? (CheckSphere de Unity).</summary>
        public static bool CheckSphere(Vector3 position, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => EsFinito(position) && float.IsFinite(radius) && radius >= 0f
               && GlassEngine.Core.RuntimeBridge.OverlapSphereMasked(
                   new InteropVector3(position.x, position.y, position.z),
                   radius, unchecked((uint)layerMask.value), 0,
                   Flags(queryTriggerInteraction)).Length > 0;

        public static bool CheckSphere(Vector3 position, float radius)
            => CheckSphere(position, radius, (LayerMask)AllLayers);

        /// <summary>¿Hay algún collider dentro de la caja orientada? (CheckBox de Unity).</summary>
        public static bool CheckBox(Vector3 center, Vector3 halfExtents, Quaternion orientation, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
        {
            if (!EsFinito(center) || !EsFinito(halfExtents) || !EsFinito(orientation)
                || halfExtents.x < 0f || halfExtents.y < 0f || halfExtents.z < 0f)
                return false;
            orientation = RotacionSegura(orientation);
            return GlassEngine.Core.RuntimeBridge.OverlapBox(
                new InteropVector3(center.x, center.y, center.z),
                new InteropVector3(halfExtents.x, halfExtents.y, halfExtents.z),
                new InteropQuaternion(orientation.x, orientation.y, orientation.z, orientation.w),
                unchecked((uint)layerMask.value), 0, Flags(queryTriggerInteraction)).Length > 0;
        }

        public static bool CheckBox(Vector3 center, Vector3 halfExtents, Quaternion orientation)
            => CheckBox(center, halfExtents, orientation, (LayerMask)AllLayers);

        public static bool CheckBox(Vector3 center, Vector3 halfExtents)
            => CheckBox(center, halfExtents, Quaternion.identity, (LayerMask)AllLayers);

        /// <summary>¿Hay algún collider dentro de la cápsula entre dos puntos? (CheckCapsule de Unity).</summary>
        public static bool CheckCapsule(Vector3 start, Vector3 end, float radius, LayerMask layerMask, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal)
            => EsFinito(start) && EsFinito(end) && float.IsFinite(radius) && radius >= 0f
               && GlassEngine.Core.RuntimeBridge.OverlapCapsule(
                   new InteropVector3(start.x, start.y, start.z),
                   new InteropVector3(end.x, end.y, end.z),
                   radius, unchecked((uint)layerMask.value), 0,
                   Flags(queryTriggerInteraction)).Length > 0;

        public static bool CheckCapsule(Vector3 start, Vector3 end, float radius)
            => CheckCapsule(start, end, radius, (LayerMask)AllLayers);
    }
}
