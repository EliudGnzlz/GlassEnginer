using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de operadores cruzados Vector2/Vector3 (CS0019).
    /// Log: [SONDA-19].
    /// </summary>
    public class SondaCS0019 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-19] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var v2 = new Vector2(1f, 2f);
            var v3 = new Vector3(1f, 2f, 9f);
            Resultado("IgualdadCruzada",
                v2 == v3 && v3 == v2 && !(v2 != v3),
                $"v2==v3={v2 == v3}");

            var otro = new Vector3(5f, 2f, 0f);
            Resultado("DesigualdadCruzada",
                v2 != otro && otro != v2,
                $"v2!=otro={v2 != otro}");

            Debug.Log($"[SONDA-19] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
