using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de Slider/Toggle/Scrollbar/Dropdown en UnityEngine.UI.
    /// Log: [SONDA-TE].
    /// </summary>
    public class SondaTipoExacto : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-TE] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var slider = gameObject.AddComponent<UnityEngine.UI.Slider>();
            float recibido = -1f;
            slider.onValueChanged.AddListener(v => recibido = v);
            slider.minValue = 0f;
            slider.maxValue = 10f;
            slider.value = 7.5f;
            Resultado("SliderUI",
                slider.value == 7.5f && recibido == 7.5f &&
                slider.normalizedValue == 0.75f,
                $"valor={slider.value} normalizado={slider.normalizedValue}");

            var toggle = gameObject.AddComponent<UnityEngine.UI.Toggle>();
            toggle.isOn = true;
            var barra = gameObject.AddComponent<UnityEngine.UI.Scrollbar>();
            barra.value = 0.4f;
            var desplegable = gameObject.AddComponent<UnityEngine.UI.Dropdown>();
            desplegable.AddOptions(new System.Collections.Generic.List<string>
                { "Uno", "Dos" });
            desplegable.value = 1;
            Resultado("ToggleScrollbarDropdown",
                toggle.isOn && barra.value == 0.4f &&
                desplegable.options.Count == 2 && desplegable.value == 1,
                $"opciones={desplegable.options.Count}");

            Debug.Log($"[SONDA-TE] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
