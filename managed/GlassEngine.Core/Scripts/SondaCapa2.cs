using UnityEngine;
using UnityEngine.UI;
using UnityEngine.EventSystems;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de grupos de layout y EventTrigger. Log: [SONDA-C2].
    /// </summary>
    public class SondaCapa2 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-C2] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var grupo = gameObject.AddComponent<HorizontalLayoutGroup>();
            grupo.spacing = 8f;
            grupo.padding = new RectOffset(4, 4, 4, 4);
            var fitter = gameObject.AddComponent<ContentSizeFitter>();
            fitter.horizontalFit = ContentSizeFitter.FitMode.PreferredSize;
            var trigger = gameObject.AddComponent<EventTrigger>();
            trigger.triggers.Add(new EventTrigger.Entry
            {
                eventID = EventTriggerType.PointerClick,
            });
            Resultado("LayoutTrigger",
                grupo.spacing == 8f && grupo.padding.horizontal == 8 &&
                trigger.triggers.Count == 1,
                $"spacing={grupo.spacing}");

            Debug.Log($"[SONDA-C2] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
