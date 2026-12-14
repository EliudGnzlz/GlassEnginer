using UnityEngine;
using UnityEngine.UI;
using UnityEngine.EventSystems;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de tipos CS0246 (RenderMode, CanvasScaler,
    /// GraphicRaycaster, StandaloneInputModule). Log: [SONDA-CS].
    /// </summary>
    public class SondaCS0246 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-CS] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            RenderMode modo = RenderMode.WorldSpace;
            var escalador = gameObject.AddComponent<CanvasScaler>();
            escalador.uiScaleMode = CanvasScaler.ScaleMode.ScaleWithScreenSize;
            escalador.referenceResolution = new Vector2(1920f, 1080f);
            Resultado("RenderModeScaler",
                modo == RenderMode.WorldSpace &&
                escalador.referenceResolution.x == 1920f,
                $"modo={modo} ref={escalador.referenceResolution.x}");

            var raycaster = gameObject.AddComponent<GraphicRaycaster>();
            var modulo = gameObject.AddComponent<StandaloneInputModule>();
            Resultado("RaycasterModulo",
                raycaster.ignoreReversedGraphics &&
                modulo.horizontalAxis == "Horizontal",
                $"eje={modulo.horizontalAxis}");

            Debug.Log($"[SONDA-CS] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
