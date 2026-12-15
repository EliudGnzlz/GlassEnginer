using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de LayoutRebuilder/RectMask2D/ToggleTransition.
    /// Log: [SONDA-RM7].
    /// </summary>
    public class SondaRemedicion7 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-RM7] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var mascara = gameObject.AddComponent<RectMask2D>();
            mascara.PerformClipping();
            var toggle = gameObject.AddComponent<Toggle>();
            LayoutRebuilder.ForceRebuildLayoutImmediate(
                gameObject.AddComponent<RectTransform>());
            Resultado("LayoutMascara",
                toggle.toggleTransition == Toggle.ToggleTransition.Fade &&
                LayoutUtility.GetPreferredWidth(null) == 0f,
                $"transicion={toggle.toggleTransition}");

            Debug.Log($"[SONDA-RM7] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
