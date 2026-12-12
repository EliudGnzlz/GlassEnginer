using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del paquete 4 de hubs: miembros de fachada de las 11
    /// raíces, en Play con valores medidos. Log: [SONDA-P4].
    /// </summary>
    public class SondaMiembrosFachada : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-P4] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var caja = GameObject.Find("CajaSonda");
            var col = caja.GetComponent<BoxCollider>();

            UnityEngine.Physics.SyncTransforms();
            Time.fixedDeltaTime = 0.02f;
            Resultado("SyncYFixed",
                Time.fixedDeltaTime == 0.02f,
                $"fixed={Time.fixedDeltaTime}");

            UnityEngine.Physics.IgnoreCollision(col, col, true);
            bool ignorado = UnityEngine.Physics.GetIgnoreCollision(col, col);
            UnityEngine.Physics.IgnoreCollision(col, col, false);
            Resultado("IgnoreCollision",
                ignorado && !UnityEngine.Physics.GetIgnoreCollision(col, col),
                $"ignorado={ignorado}");

            bool penetra = UnityEngine.Physics.ComputePenetration(
                col, caja.transform.position, Quaternion.identity,
                col, caja.transform.position, Quaternion.identity,
                out Vector3 dir, out float dist);
            Resultado("ComputePenetration",
                penetra && dist > 0f,
                $"penetra={penetra} dist={dist} dir={dir}");

            bool hit = UnityEngine.Physics.Raycast(
                new Vector3(0f, 0.5f, -5f), Vector3.forward, out RaycastHit rh,
                10f, -1, QueryTriggerInteraction.Ignore);
            Resultado("Raycast6",
                hit && rh.distance > 3f && rh.distance < 5f,
                $"hit={hit} dist={rh.distance}");

            var v3 = new Vector3(1f, 2f);
            var v2 = new Vector2(2f, 3f) * new Vector2(4f, 5f);
            Resultado("Vectores",
                v3.z == 0f && v2.x == 8f && v2.y == 15f,
                $"v3={v3} v2={v2}");

            Resultado("CompareTag",
                col.CompareTag(caja.tag) && !col.CompareTag("EtiquetaQueNoExiste"),
                $"tag={caja.tag}");

            var spring = gameObject.AddComponent<SpringJoint>();
            spring.spring = 10f;
            var fixedJoint = gameObject.AddComponent<FixedJoint>();
            var bloque = new ColorBlock { normalColor = Color.red };
            Resultado("JointsYColorBlock",
                spring.spring == 10f && fixedJoint != null &&
                bloque.normalColor.r == 1f &&
                bloque.GetType().Namespace == "UnityEngine.UI",
                $"spring={spring.spring} colorBlock={bloque.GetType().FullName}");

            var victima = new GameObject("VictimaSonda");
            UnityEngine.Object.Destroy(victima, 5f);
            Resultado("DestroyDelay",
                !victima,
                $"destruida={!victima}");

            Debug.Log($"[SONDA-P4] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
