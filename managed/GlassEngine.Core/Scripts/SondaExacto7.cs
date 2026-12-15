using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de causas exactas cuarentena 7. Log: [SONDA-EX].
    /// </summary>
    public class SondaExacto7 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-EX] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var canvas = gameObject.AddComponent<Canvas>();
            bool modo = canvas.renderMode == RenderMode.ScreenSpaceOverlay;
            var fuente = new Font();
            var evento = new Event { type = EventType.MouseDown };
            Vector4 v4 = new Vector2(1f, 2f);
            var texto = gameObject.AddComponent<UnityEngine.UI.Text>();
            Resultado("Exacto",
                modo && fuente.HasCharacter('a') &&
                evento.rawType == EventType.MouseDown &&
                !Event.PopEvent(evento) && v4.x == 1f &&
                UnityEngine.UI.Text.GetTextAnchorPivot(TextAnchor.MiddleCenter).x == 0.5f &&
                texto.PixelAdjustPoint(new Vector2(3f, 4f)).x == 3f,
                $"modo={canvas.renderMode}");

            Debug.Log($"[SONDA-EX] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
