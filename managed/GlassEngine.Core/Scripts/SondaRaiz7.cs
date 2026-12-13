using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de la raíz de la cuarentena 7 (Font, TextGenerator,
    /// Text, Texture2D). Log: [SONDA-R7].
    /// </summary>
    public class SondaRaiz7 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-R7] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var generador = new TextGenerator();
            generador.Populate("Hola", new TextGenerationSettings { fontSize = 20 });
            Resultado("TextGenerator",
                generador.GetCharactersArray().Length == 4 &&
                generador.GetLinesArray().Length == 1,
                $"caracteres={generador.GetCharactersArray().Length}");

            var textura = new Texture2D(4, 4);
            textura.SetPixel(1, 1, Color.red);
            textura.Apply();
            Resultado("Texture2D",
                textura.GetPixel(1, 1).r > 0.9f,
                $"pixel={textura.GetPixel(1, 1)}");

            var texto = gameObject.AddComponent<UnityEngine.UI.Text>();
            texto.FontTextureChanged();
            texto.RegisterDirtyVerticesCallback(() => { });
            Font.textureRebuildCallback = f => { };
            Resultado("TextFont", true, "callbacks sin excepción");

            Debug.Log($"[SONDA-R7] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
