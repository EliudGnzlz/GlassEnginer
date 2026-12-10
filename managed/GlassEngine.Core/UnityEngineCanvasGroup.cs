// ============================================================
// F9: CanvasGroup — el grupo de UI de Unity que atenúa y
// habilita/deshabilita un subárbol entero de elementos.
//
// alpha tiene comportamiento real: al cambiar, recorre los
// Text/Image del subárbol y reaplica su color con el alfa
// efectivo (el alfa propio del elemento por el producto de los
// alfas de los CanvasGroup desde él hasta la raíz, parando en
// un grupo con ignoreParentGroups). El alfa propio de cada
// elemento se captura la primera vez y se recaptura si cambió
// por fuera desde la última aplicación.
//
// interactable y blocksRaycasts guardan el estado como en
// Unity; el pase nativo de eventos de UI aún no los consulta
// (queda declarado en el inventario del frente).
// ============================================================
using System.Collections.Generic;
using UnityEngine.EventSystems;

namespace UnityEngine
{
    public class CanvasGroup : UIBehaviour
    {
        private float _alpha = 1f;
        private bool _interactable = true;
        private bool _blocksRaycasts = true;
        private bool _ignoreParentGroups = false;

        // Alfa propio capturado por elemento y último alfa
        // efectivo aplicado (para detectar cambios por fuera).
        private static readonly Dictionary<Component, float> s_alfaPropio = new();
        private static readonly Dictionary<Component, float> s_alfaAplicado = new();

        public float alpha
        {
            get => _alpha;
            set
            {
                _alpha = Mathf.Clamp01(value);
                AplicarAlfaAlSubarbol();
            }
        }

        public bool interactable
        {
            get => _interactable;
            set => _interactable = value;
        }

        public bool blocksRaycasts
        {
            get => _blocksRaycasts;
            set => _blocksRaycasts = value;
        }

        public bool ignoreParentGroups
        {
            get => _ignoreParentGroups;
            set
            {
                _ignoreParentGroups = value;
                AplicarAlfaAlSubarbol();
            }
        }

        /// <summary>El alfa que le toca a un elemento: su alfa propio por los grupos del camino.</summary>
        internal static float AlfaEfectivo(Component elemento, float alfaPropio)
        {
            float factor = 1f;
            Transform t = elemento.transform;
            while (t != null)
            {
                var grupo = t.GetComponent<CanvasGroup>();
                if (grupo != null)
                {
                    factor *= grupo._alpha;
                    if (grupo._ignoreParentGroups)
                        break;
                }
                t = t.parent;
            }
            return Mathf.Clamp01(alfaPropio * factor);
        }

        private void AplicarAlfaAlSubarbol()
        {
            if (gameObject == null)
                return;
            // Los de la propia entidad van por GetComponents (directo);
            // los descendientes, por el recorrido de la jerarquía.
            foreach (Text texto in gameObject.GetComponents<Text>())
                AplicarA(texto, texto.color, c => texto.color = c);
            foreach (Image imagen in gameObject.GetComponents<Image>())
                AplicarA(imagen, imagen.color, c => imagen.color = c);
            foreach (Text texto in gameObject.GetComponentsInChildren<Text>(true))
                AplicarA(texto, texto.color, c => texto.color = c);
            foreach (Image imagen in gameObject.GetComponentsInChildren<Image>(true))
                AplicarA(imagen, imagen.color, c => imagen.color = c);
        }

        private static void AplicarA(Component elemento, Color colorActual, System.Action<Color> asignar)
        {
            // Si el alfa actual no es el último que aplicamos, el
            // elemento cambió por fuera: su alfa actual es el nuevo
            // alfa propio. Si es el aplicado, el propio sigue siendo
            // el capturado.
            if (!s_alfaAplicado.TryGetValue(elemento, out float aplicado) ||
                !Mathf.Approximately(colorActual.a, aplicado))
            {
                s_alfaPropio[elemento] = colorActual.a;
            }
            float propio = s_alfaPropio.TryGetValue(elemento, out float p) ? p : colorActual.a;
            float efectivo = AlfaEfectivo(elemento, propio);
            s_alfaAplicado[elemento] = efectivo;
            if (!Mathf.Approximately(colorActual.a, efectivo))
            {
                var c = colorActual;
                c.a = efectivo;
                asignar(c);
            }
        }
    }
}
