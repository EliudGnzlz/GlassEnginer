using UnityEngine;
using UnityEngine.EventSystems;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del despachador de EventSystems (F10): se adjunta a la
    /// entidad del botón de la escena F10EventTest. En Start busca
    /// su Button (que la fachada materializa desde el ui_button
    /// nativo) y registra un listener en onClick; además implementa
    /// handlers de puntero. Cada recepción queda en el log con la
    /// marca [F10-PROBE] para verificar el físico: Enter al pasar el
    /// ratón, Down al pulsar, Click y onClick al soltar sobre el
    /// botón.
    /// </summary>
    public class EventSystemsProbe : MonoBehaviour, IPointerEnterHandler, IPointerDownHandler, IPointerClickHandler
    {
        private void Start()
        {
            var boton = GetComponent<UnityEngine.UI.Button>();
            Debug.Log($"[F10-PROBE] Start: GetComponent<Button>() = {(boton == null ? "NULL" : "OK")}");
            if (boton != null)
            {
                boton.onClick.AddListener(() => Debug.Log("[F10-PROBE] onClick DISPARADO"));
            }
        }

        public void OnPointerEnter(PointerEventData eventData)
        {
            Debug.Log($"[F10-PROBE] OnPointerEnter pos={eventData.position} delta={eventData.delta}");
        }

        public void OnPointerDown(PointerEventData eventData)
        {
            Debug.Log($"[F10-PROBE] OnPointerDown pos={eventData.position} button={eventData.button} clickCount={eventData.clickCount} delta={eventData.delta}");
        }

        public void OnPointerClick(PointerEventData eventData)
        {
            Debug.Log($"[F10-PROBE] OnPointerClick pos={eventData.position}");
        }
    }
}
