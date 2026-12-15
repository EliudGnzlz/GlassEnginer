using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda SetMaterial/lines. Log: [SONDA-EX2].
    /// </summary>
    public class SondaExacto2 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-EX2] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var renderer = gameObject.AddComponent<CanvasRenderer>();
            renderer.SetMaterial(null, new Texture2D(2, 2));
            var generador = new TextGenerator();
            Resultado("SetMaterialLines",
                generador.lines.Count == 0 && renderer.materialCount == 1,
                $"lineas={generador.lines.Count}");

            Debug.Log($"[SONDA-EX2] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
