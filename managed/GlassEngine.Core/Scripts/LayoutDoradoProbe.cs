using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Dorado layout-ui: rect numéricos ignoreLayout on/off y cola por raíz.
    /// Escenario fijo medido de verdad (ningún valor escrito): padre
    /// 200x100 con HorizontalLayoutGroup spacing 10, 3 hijos 50x20 y el
    /// hijo1 con LayoutElement.ignoreLayout. <see cref="Medir"/> devuelve
    /// los valores medidos para que el export LayoutDoradoProbeRun los
    /// entregue como JSON a la sonda E2E de Rust, que aserta los dorados;
    /// <see cref="Correr"/> sigue logueando lo mismo gated por entorno.
    /// </summary>
    public static class LayoutDoradoProbe
    {
        /// <summary>Valores medidos del escenario dorado, tal cual salen del layout.</summary>
        public sealed class Resultado
        {
            public float Hijo0X, Hijo0Y, Hijo1X, Hijo1Y, Hijo2X, Hijo2Y;
            public int ColaMismaRaizDelta;
            public int ColaRaicesDistintasDelta;
            public int AscensoDelta;
            public float AscensoHijo0X;
            public float FitterSizeDeltaX, FitterSizeDeltaY;
        }

        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
        public static void Correr()
        {
            if (System.Environment.GetEnvironmentVariable("GLASS_LAYOUT_DORADO") != "1") return;
            try
            {
                var r = Medir();
                Debug.Log($"[LayoutDorado] hijo0 x={r.Hijo0X} y={r.Hijo0Y}");
                Debug.Log($"[LayoutDorado] hijo1 x={r.Hijo1X} y={r.Hijo1Y}");
                Debug.Log($"[LayoutDorado] hijo2 x={r.Hijo2X} y={r.Hijo2Y}");
                Debug.Log($"[LayoutDorado] cola misma raiz delta={r.ColaMismaRaizDelta}");
                Debug.Log($"[LayoutDorado] cola raices distintas delta={r.ColaRaicesDistintasDelta}");
                Debug.Log($"[LayoutDorado] ascenso hijo delta={r.AscensoDelta} x={r.AscensoHijo0X}");
                Debug.Log($"[LayoutDorado] fitter grupo sizeDelta x={r.FitterSizeDeltaX} y={r.FitterSizeDeltaY}");
                Debug.Log("[LayoutDorado] FIN");
            }
            catch (System.Exception e) { Debug.Log("[LayoutDorado] STACK " + e); }
        }

        /// <summary>
        /// Construye el escenario dorado desde cero y mide. Idempotente
        /// ante la doble invocación del protocolo de búfer: cada llamada
        /// drena primero la cola global (restos de una medición anterior)
        /// y trabaja con GameObjects nuevos, y los deltas se miden contra
        /// el contador global de reconstrucciones, así que repetir la
        /// medición devuelve los mismos valores.
        /// </summary>
        public static Resultado Medir()
        {
            LayoutRebuilder.ProcesarCola();
            var r = new Resultado();
            var padre = new GameObject("LayoutDoradoPadre");
            var rt = padre.GetComponent<RectTransform>() ?? padre.AddComponent<RectTransform>();
            rt.sizeDelta = new Vector2(200f, 100f);
            var grupo = padre.AddComponent<HorizontalLayoutGroup>();
            grupo.spacing = 10f;
            for (int i = 0; i < 3; i++)
            {
                var h = new GameObject("H" + i);
                h.transform.SetParent(padre.transform);
                var hrt = h.GetComponent<RectTransform>() ?? h.AddComponent<RectTransform>();
                hrt.sizeDelta = new Vector2(50f, 20f);
                if (i == 1) h.AddComponent<LayoutElement>().ignoreLayout = true;
            }
            LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.ForceRebuildLayoutImmediate(rt);
            var hijo0 = padre.transform.GetChild(0).gameObject.GetComponent<RectTransform>();
            var hijo1 = padre.transform.GetChild(1).gameObject.GetComponent<RectTransform>();
            var hijo2 = padre.transform.GetChild(2).gameObject.GetComponent<RectTransform>();
            r.Hijo0X = hijo0.anchoredPosition.x; r.Hijo0Y = hijo0.anchoredPosition.y;
            r.Hijo1X = hijo1.anchoredPosition.x; r.Hijo1Y = hijo1.anchoredPosition.y;
            r.Hijo2X = hijo2.anchoredPosition.x; r.Hijo2Y = hijo2.anchoredPosition.y;
            var antes = LayoutRebuilder.Reconstrucciones;
            LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.ProcesarCola();
            r.ColaMismaRaizDelta = LayoutRebuilder.Reconstrucciones - antes;
            var padre2 = new GameObject("LayoutDoradoPadre2"); var rt2 = padre2.AddComponent<RectTransform>(); padre2.AddComponent<HorizontalLayoutGroup>();
            var antes2 = LayoutRebuilder.Reconstrucciones;
            LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt2);
            LayoutRebuilder.ProcesarCola();
            r.ColaRaicesDistintasDelta = LayoutRebuilder.Reconstrucciones - antes2;
            // ascenso desde hijo
            var antes3 = LayoutRebuilder.Reconstrucciones;
            LayoutRebuilder.MarkLayoutForRebuild(hijo0); LayoutRebuilder.ProcesarCola();
            r.AscensoDelta = LayoutRebuilder.Reconstrucciones - antes3;
            r.AscensoHijo0X = hijo0.anchoredPosition.x;
            var fitter = padre.AddComponent<ContentSizeFitter>();
            fitter.horizontalFit = ContentSizeFitter.FitMode.PreferredSize;
            LayoutRebuilder.ForceRebuildLayoutImmediate(rt);
            r.FitterSizeDeltaX = rt.sizeDelta.x;
            r.FitterSizeDeltaY = rt.sizeDelta.y;
            return r;
        }
    }
}
