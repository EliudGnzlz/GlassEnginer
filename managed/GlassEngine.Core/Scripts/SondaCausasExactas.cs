using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de AnimationTriggers y Selectable.image.
    /// Log: [SONDA-CE].
    /// </summary>
    public class SondaCausasExactas : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-CE] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var slider = gameObject.AddComponent<Slider>();
            slider.animationTriggers.normalTrigger = "Reposo";
            var imagen = gameObject.AddComponent<UnityEngine.UI.Image>();
            slider.targetGraphic = imagen;
            Resultado("AnimationTriggers",
                slider.animationTriggers.normalTrigger == "Reposo" &&
                slider.animationTriggers.pressedTrigger == "Pressed" &&
                slider.image == imagen,
                $"normal={slider.animationTriggers.normalTrigger}");

            Debug.Log($"[SONDA-CE] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
