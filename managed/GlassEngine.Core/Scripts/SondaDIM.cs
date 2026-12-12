using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Implementador de ICanvasElement SIN IsDestroyed(), como el
    /// código de la época: debe compilar por el DIM.
    /// </summary>
    public class ElementoSinIsDestroyed : Selectable, ICanvasElement
    {
        public void Rebuild(CanvasUpdate executing) { }
        public void LayoutComplete() { }
        public void GraphicUpdateComplete() { }
    }

    /// <summary>
    /// Sonda del DIM de ICanvasElement.IsDestroyed.
    /// Log: [SONDA-DIM].
    /// </summary>
    public class SondaDIM : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-DIM] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            ICanvasElement elemento = gameObject.AddComponent<ElementoSinIsDestroyed>();
            Resultado("ImplementadorSinMiembro",
                elemento.IsDestroyed() == false,
                $"IsDestroyed={elemento.IsDestroyed()}");

            ICanvasElement grafico = gameObject.AddComponent<UnityEngine.UI.Image>();
            Resultado("GraphicValorReal",
                grafico.IsDestroyed() == false,
                $"IsDestroyed={grafico.IsDestroyed()}");

            Debug.Log($"[SONDA-DIM] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
