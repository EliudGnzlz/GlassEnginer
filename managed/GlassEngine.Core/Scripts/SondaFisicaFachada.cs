using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    using Physics = UnityEngine.Physics;
    using Collision = UnityEngine.Collision;
    using ContactPoint = UnityEngine.ContactPoint;
    using Collider = UnityEngine.Collider;
    /// <summary>
    /// Sonda del paquete «fachada de física»: ejercita en Play, con
    /// valores reales, RaycastHit.transform/rigidbody/collider,
    /// RaycastAll/NonAlloc, Sphere/Capsule/BoxCast (+All/NonAlloc),
    /// OverlapSphere/Capsule (+NonAlloc), Physics.gravity,
    /// IgnoreLayerCollision/GetIgnoreLayerCollision, Collider.enabled
    /// y Collider.attachedRigidbody. Escena: SondaFisicaFachada
    /// (desechable). Log: líneas [SONDA-FF] RESULTADO ... y GLOBAL.
    /// </summary>
    public class SondaFisicaFachada : MonoBehaviour
    {
        private bool _globalOk = true;
        private int _frame;
        private int _fase;
        private GameObject _caja = null!;
        private GameObject _cajaCapas = null!;
        private float _cajaY0;
        private float _cajaCapasY0;

        private static string F(float v) =>
            v.ToString("F2", System.Globalization.CultureInfo.InvariantCulture);

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-FF] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            _caja = GameObject.Find("CajaDinamica");
            _cajaCapas = GameObject.Find("CajaCapas");
            _cajaY0 = _caja.transform.position.y;
            _cajaCapasY0 = _cajaCapas.transform.position.y;

            // Gravedad inicial y apagado para la fase A.
            Vector3 g0 = Physics.gravity;
            Resultado("gravedad_inicial",
                Mathf.Abs(g0.x) < 0.01f && Mathf.Abs(g0.y + 9.81f) < 0.01f && Mathf.Abs(g0.z) < 0.01f,
                $"g=({F(g0.x)},{F(g0.y)},{F(g0.z)})");
            Physics.gravity = Vector3.zero;
            Vector3 g1 = Physics.gravity;
            Resultado("gravedad_cero_leida", g1 == Vector3.zero, $"g=({F(g1.x)},{F(g1.y)},{F(g1.z)})");

            // Matriz de capas: la caja de capa 1 atraviesa la plataforma
            // de capa 2 cuando la gravedad vuelva.
            Physics.IgnoreLayerCollision(1, 2, true);
            Resultado("ignore_layer_get",
                Physics.GetIgnoreLayerCollision(1, 2) && Physics.GetIgnoreLayerCollision(2, 1)
                && !Physics.GetIgnoreLayerCollision(1, 3),
                $"1-2={Physics.GetIgnoreLayerCollision(1, 2)} 2-1={Physics.GetIgnoreLayerCollision(2, 1)} 1-3={Physics.GetIgnoreLayerCollision(1, 3)}");
        }

        public override void Update()
        {
            _frame++;
            if (_fase == 0 && _frame >= 30)
            {
                _fase = 1;
                Consultas();
            }
            else if (_fase == 1 && _frame >= 120)
            {
                _fase = 2;
                // Fase A: sin gravedad nada cayó.
                float y = _caja.transform.position.y;
                Resultado("sin_gravedad_no_cae", Mathf.Abs(y - _cajaY0) < 0.05f,
                    $"y0={F(_cajaY0)} y={F(y)}");
                Physics.gravity = new Vector3(0f, -9.81f, 0f);
                Vector3 g = Physics.gravity;
                Resultado("gravedad_restaurada", Mathf.Abs(g.y + 9.81f) < 0.01f, $"gy={F(g.y)}");
                // Como en Unity, cambiar la gravedad no despierta cuerpos
                // dormidos (tras 2 s sin gravedad lo están): WakeUp.
                Rigidbody rbCaja = _caja.GetComponent<Rigidbody>();
                Rigidbody rbCapas = _cajaCapas.GetComponent<Rigidbody>();
                Debug.Log($"[SONDA-FF] dormidas caja={rbCaja.IsSleeping()} capas={rbCapas.IsSleeping()}");
                rbCaja.WakeUp();
                rbCapas.WakeUp();
            }
            else if (_fase == 2 && _frame >= 420)
            {
                _fase = 3;
                float y = _caja.transform.position.y;
                Resultado("con_gravedad_descansa", Mathf.Abs(y - 0.5f) < 0.15f,
                    $"y={F(y)} (suelo, centro a 0.5)");
                float yc = _cajaCapas.transform.position.y;
                Resultado("ignore_layer_atraviesa", yc < 1.0f,
                    $"y={F(yc)} (atravesó la plataforma de capa 2; sin ignorar descansaría a 1.5)");
                Physics.IgnoreLayerCollision(1, 2, false);
                Resultado("ignore_layer_deshecho", !Physics.GetIgnoreLayerCollision(1, 2),
                    $"1-2={Physics.GetIgnoreLayerCollision(1, 2)}");
                Debug.Log($"[SONDA-FF] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
            }
        }

        private void Consultas()
        {
            var origen = new Vector3(0f, 1f, 0f);
            var dir = new Vector3(0f, 0f, 1f);

            // Raycast simple: objetos reales en el hit.
            bool hay = Physics.Raycast(origen, dir, out RaycastHit hit, 100f, (LayerMask)(-1));
            Resultado("raycast_hit_real",
                hay && hit.transform != null && hit.transform.gameObject.name == "DianaA"
                && hit.collider != null && hit.collider.gameObject.name == "DianaA"
                && hit.rigidbody != null && hit.rigidbody.gameObject.name == "DianaA",
                $"hay={hay} transform={hit.transform?.gameObject.name} collider={hit.collider?.gameObject.name} rigidbody={hit.rigidbody?.gameObject.name} dist={F(hit.distance)}");

            // RaycastAll ordenado: DianaA (z=5) y DianaB (z=10).
            RaycastHit[] todos = Physics.RaycastAll(origen, dir, 100f, (LayerMask)(-1));
            Resultado("raycast_all",
                todos.Length == 2
                && todos[0].transform?.gameObject.name == "DianaA"
                && todos[1].transform?.gameObject.name == "DianaB"
                && todos[0].distance < todos[1].distance,
                $"n={todos.Length} d0={F(todos.Length > 0 ? todos[0].distance : -1f)} d1={F(todos.Length > 1 ? todos[1].distance : -1f)}");

            // RaycastNonAlloc con búfer de 1: escribe el más cercano.
            var bufer = new RaycastHit[1];
            int n = Physics.RaycastNonAlloc(origen, dir, bufer, 100f, (LayerMask)(-1));
            Resultado("raycast_nonalloc",
                n == 1 && bufer[0].transform?.gameObject.name == "DianaA",
                $"n={n} primero={bufer[0].transform?.gameObject.name}");

            // Máscara solo capa 0: DianaB (capa 1) desaparece.
            RaycastHit[] capa0 = Physics.RaycastAll(origen, dir, 100f, (LayerMask)1);
            Resultado("raycast_mascara",
                capa0.Length == 1 && capa0[0].transform?.gameObject.name == "DianaA",
                $"n={capa0.Length}");

            // Defaults Unity: DefaultRaycastLayers=-5, IgnoreRaycastLayer=2,
            // queriesHitTriggers=true, queriesHitBackfaces=false.
            Resultado("raycast_defaults_unity",
                Physics.DefaultRaycastLayers == -5 && Physics.AllLayers == -1
                && Physics.IgnoreRaycastLayer == 2
                && Physics.queriesHitTriggers && !Physics.queriesHitBackfaces,
                $"default={Physics.DefaultRaycastLayers} ignore={Physics.IgnoreRaycastLayer} triggers={Physics.queriesHitTriggers} backfaces={Physics.queriesHitBackfaces}");

            // Sobrecargas Ray / sin máscara / Linecast / LinecastNonAlloc.
            bool hayRay = Physics.Raycast(new Ray(origen, dir), out RaycastHit hitRay);
            bool hayBool = Physics.Raycast(origen, dir);
            bool hayLine = Physics.Linecast(origen, new Vector3(0f, 1f, 20f), out RaycastHit hitLine);
            var buferLine = new RaycastHit[4];
            int nLine = Physics.LinecastNonAlloc(origen, new Vector3(0f, 1f, 20f), buferLine);
            Resultado("raycast_ray_linecast",
                hayRay && hitRay.transform?.gameObject.name == "DianaA"
                && hayBool && hayLine && hitLine.transform?.gameObject.name == "DianaA"
                && nLine >= 1 && buferLine[0].transform?.gameObject.name == "DianaA",
                $"ray={hayRay} bool={hayBool} line={hayLine} nLine={nLine}");

            // Origen dentro de DianaA (z=5): Unity no la detecta a ella.
            bool dentro = Physics.Raycast(new Vector3(0f, 1f, 5f), dir,
                out RaycastHit hitDentro, 100f, (LayerMask)(-1));
            Resultado("raycast_origen_dentro",
                !dentro || hitDentro.transform?.gameObject.name != "DianaA",
                $"dentro={dentro} golpea={hitDentro.transform?.gameObject.name}");

            // Barridos de forma.
            bool es = Physics.SphereCast(origen, 0.5f, dir, out RaycastHit hitEs, 100f, (LayerMask)(-1));
            Resultado("spherecast",
                es && hitEs.transform?.gameObject.name == "DianaA" && Mathf.Abs(hitEs.distance - 4.0f) < 0.1f,
                $"hay={es} dist={F(hitEs.distance)} (esperado ~4.0)");
            RaycastHit[] esTodos = Physics.SphereCastAll(origen, 0.5f, dir, 100f, (LayerMask)(-1));
            Resultado("spherecast_all", esTodos.Length == 2, $"n={esTodos.Length}");
            var buferEs = new RaycastHit[4];
            int nEs = Physics.SphereCastNonAlloc(origen, 0.5f, dir, buferEs, 100f, (LayerMask)(-1));
            Resultado("spherecast_nonalloc", nEs == 2, $"n={nEs}");

            bool cap = Physics.CapsuleCast(
                new Vector3(0f, 0.5f, 0f), new Vector3(0f, 1.5f, 0f), 0.4f, dir,
                out RaycastHit hitCap, 100f, (LayerMask)(-1));
            Resultado("capsulecast",
                cap && hitCap.transform?.gameObject.name == "DianaA" && Mathf.Abs(hitCap.distance - 4.1f) < 0.1f,
                $"hay={cap} dist={F(hitCap.distance)} (esperado ~4.1)");
            RaycastHit[] capTodos = Physics.CapsuleCastAll(
                new Vector3(0f, 0.5f, 0f), new Vector3(0f, 1.5f, 0f), 0.4f, dir, 100f, (LayerMask)(-1));
            Resultado("capsulecast_all", capTodos.Length == 2, $"n={capTodos.Length}");

            bool caja = Physics.BoxCast(origen, new Vector3(0.25f, 0.25f, 0.25f), dir,
                out RaycastHit hitCaja, Quaternion.identity, 100f, (LayerMask)(-1));
            Resultado("boxcast",
                caja && hitCaja.transform?.gameObject.name == "DianaA" && Mathf.Abs(hitCaja.distance - 4.25f) < 0.1f,
                $"hay={caja} dist={F(hitCaja.distance)} (esperado ~4.25)");
            var buferCaja = new RaycastHit[4];
            int nCaja = Physics.BoxCastNonAlloc(origen, new Vector3(0.25f, 0.25f, 0.25f), dir,
                buferCaja, Quaternion.identity, 100f, (LayerMask)(-1));
            Resultado("boxcast_nonalloc", nCaja == 2, $"n={nCaja}");

            // Solapes.
            Collider[] solape = Physics.OverlapSphere(new Vector3(0f, 1f, 5f), 1f, (LayerMask)(-1));
            bool hayDianaA = false;
            foreach (Collider c in solape)
                if (c.gameObject.name == "DianaA") hayDianaA = true;
            Resultado("overlap_sphere", hayDianaA, $"n={solape.Length}");
            var buferSolape = new Collider[8];
            int nSolape = Physics.OverlapSphereNonAlloc(new Vector3(0f, 1f, 5f), 1f, buferSolape, (LayerMask)(-1));
            Resultado("overlap_sphere_nonalloc", nSolape == solape.Length, $"n={nSolape}");

            Collider[] solapeCap = Physics.OverlapCapsule(
                new Vector3(0f, 1f, 4f), new Vector3(0f, 1f, 11f), 0.6f, (LayerMask)(-1));
            bool hayA = false, hayB = false;
            foreach (Collider c in solapeCap)
            {
                if (c.gameObject.name == "DianaA") hayA = true;
                if (c.gameObject.name == "DianaB") hayB = true;
            }
            Resultado("overlap_capsule", hayA && hayB, $"n={solapeCap.Length} A={hayA} B={hayB}");
            var buferCap = new Collider[8];
            int nCap = Physics.OverlapCapsuleNonAlloc(
                new Vector3(0f, 1f, 4f), new Vector3(0f, 1f, 11f), 0.6f, buferCap, (LayerMask)(-1));
            Resultado("overlap_capsule_nonalloc", nCap == solapeCap.Length, $"n={nCap}");

            // Check* booleanos (cascadas SpawnPoint de Rayo).
            bool checkEs = Physics.CheckSphere(new Vector3(0f, 1f, 5f), 0.6f, (LayerMask)(-1));
            bool checkEsVacio = Physics.CheckSphere(new Vector3(0f, 8f, 5f), 0.6f, (LayerMask)(-1));
            Resultado("check_sphere", checkEs && !checkEsVacio,
                $"enDiana={checkEs} enVacio={checkEsVacio}");
            bool checkCaja = Physics.CheckBox(new Vector3(0f, 1f, 10f),
                new Vector3(0.6f, 0.6f, 0.6f), Quaternion.identity, (LayerMask)(-1));
            bool checkCajaVacio = Physics.CheckBox(new Vector3(0f, 8f, 10f),
                new Vector3(0.6f, 0.6f, 0.6f), Quaternion.identity, (LayerMask)(-1));
            Resultado("check_box", checkCaja && !checkCajaVacio,
                $"enDianaB={checkCaja} enVacio={checkCajaVacio}");
            bool checkCap = Physics.CheckCapsule(new Vector3(0f, 1f, 4f),
                new Vector3(0f, 1f, 6f), 0.6f, (LayerMask)(-1));
            bool checkCapVacio = Physics.CheckCapsule(new Vector3(0f, 8f, 4f),
                new Vector3(0f, 8f, 6f), 0.6f, (LayerMask)(-1));
            Resultado("check_capsule", checkCap && !checkCapVacio,
                $"enDiana={checkCap} enVacio={checkCapVacio}");

            // Collider.enabled: DianaB deja de verse y vuelve.
            Collider colB = todos[1].collider!;
            colB.enabled = false;
            RaycastHit[] sinB = Physics.RaycastAll(origen, dir, 100f, (LayerMask)(-1));
            Resultado("collider_enabled_off",
                sinB.Length == 1 && !colB.enabled,
                $"n={sinB.Length} enabled={colB.enabled}");
            colB.enabled = true;
            RaycastHit[] conB = Physics.RaycastAll(origen, dir, 100f, (LayerMask)(-1));
            Resultado("collider_enabled_on",
                conB.Length == 2 && colB.enabled,
                $"n={conB.Length} enabled={colB.enabled}");

            // attachedRigidbody: hijo por código bajo la caja dinámica.
            var hijo = new GameObject("HijoSonda");
            hijo.transform.parent = _caja.transform;
            BoxCollider colHijo = hijo.AddComponent<BoxCollider>();
            Rigidbody? adjunto = colHijo.attachedRigidbody;
            Resultado("attached_rigidbody",
                adjunto != null && adjunto.gameObject.name == "CajaDinamica",
                $"attached={adjunto?.gameObject.name}");
            Collider colCaja = _caja.GetComponent<Collider>() ?? new Collider { gameObject = _caja };
            Resultado("attached_rigidbody_propio",
                colCaja.attachedRigidbody != null
                && colCaja.attachedRigidbody.gameObject.name == "CajaDinamica",
                $"attached={colCaja.attachedRigidbody?.gameObject.name}");
        }
    }

    /// <summary>
    /// Registra el primer OnCollisionEnter de la caja dinámica para
    /// demostrar Collision.collider/otherCollider y
    /// ContactPoint.thisCollider/otherCollider reales.
    /// </summary>
    public class SondaColisionFachada : MonoBehaviour
    {
        private bool _visto;

        public void OnCollisionEnter(Collision collision)
        {
            if (_visto) return;
            _visto = true;
            ContactPoint cp = collision.contactCount > 0 ? collision.GetContact(0) : default;
            Debug.Log($"[SONDA-FF] COLISION collider={collision.collider?.gameObject.name} "
                + $"otherCollider={collision.otherCollider?.gameObject.name} "
                + $"thisCollider={cp.thisCollider?.gameObject.name} "
                + $"cpOther={cp.otherCollider?.gameObject.name} contactos={collision.contactCount}");
        }
    }
}
