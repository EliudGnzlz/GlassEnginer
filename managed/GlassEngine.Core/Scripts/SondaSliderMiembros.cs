using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de miembros internos del slider (Text, GUIUtility,
    /// LayoutElement, Font, TextGenerator). Log: [SONDA-SM].
    /// </summary>
    public class SondaSliderMiembros : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-SM] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var texto = gameObject.AddComponent<UnityEngine.UI.Text>();
            texto.text = "Hola";
            texto.fontSize = 20;
            Resultado("Text",
                texto.preferredWidth > 0f && texto.pixelsPerUnit == 1f &&
                texto.minWidth == texto.preferredWidth,
                $"ancho={texto.preferredWidth}");

            GUIUtility.systemCopyBuffer = "copiado";
            int id1 = GUIUtility.GetControlID(FocusType.Keyboard);
            int id2 = GUIUtility.GetControlID(FocusType.Keyboard);
            Resultado("GUIUtility",
                GUIUtility.systemCopyBuffer == "copiado" && id2 > id1,
                $"ids={id1},{id2}");

            var layout = gameObject.AddComponent<LayoutElement>();
            layout.preferredWidth = 120f;
            var fuente = new Font("Arial") { fontSize = 16 };
            bool infoOk = fuente.GetCharacterInfo('A', out var info, 16);
            var generador = new TextGenerator();
            float ancho = generador.GetPreferredWidth("Hola",
                new TextGenerationSettings { fontSize = 20 });
            Resultado("LayoutFontGenerador",
                layout.preferredWidth == 120f && infoOk && info.advance == 8 &&
                ancho == 40f,
                $"layout={layout.preferredWidth} avance={info.advance} ancho={ancho}");

            Debug.Log($"[SONDA-SM] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
