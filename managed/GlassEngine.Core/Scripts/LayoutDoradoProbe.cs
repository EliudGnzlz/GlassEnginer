using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>Dorado layout-ui: rect numéricos ignoreLayout on/off y cola por raíz.</summary>
    public static class LayoutDoradoProbe
    {
        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
        public static void Correr()
        {
            if (System.Environment.GetEnvironmentVariable("GLASS_LAYOUT_DORADO") != "1") return;
            try { CorrerInterno(); } catch (System.Exception e) { Debug.Log("[LayoutDorado] STACK " + e); }
        }
        private static void CorrerInterno()
        {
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
            Debug.Log($"[LayoutDorado] grupo transform={(grupo.transform==null?"null":"ok")} hijos={padre.transform.childCount} rect={rt.rect}");
            LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.ForceRebuildLayoutImmediate(rt);
            for (int i = 0; i < 3; i++)
            {
                var h = padre.transform.GetChild(i).gameObject.GetComponent<RectTransform>();
                Debug.Log($"[LayoutDorado] hijo{i} x={h.anchoredPosition.x} y={h.anchoredPosition.y}");
            }
            var antes = LayoutRebuilder.Reconstrucciones;
            LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt);
            LayoutRebuilder.ProcesarCola();
            Debug.Log($"[LayoutDorado] cola misma raiz delta={LayoutRebuilder.Reconstrucciones-antes}");
            var padre2 = new GameObject("LayoutDoradoPadre2"); var rt2 = padre2.AddComponent<RectTransform>(); padre2.AddComponent<HorizontalLayoutGroup>();
            var antes2 = LayoutRebuilder.Reconstrucciones;
            LayoutRebuilder.MarkLayoutForRebuild(rt); LayoutRebuilder.MarkLayoutForRebuild(rt2);
            LayoutRebuilder.ProcesarCola();
            Debug.Log($"[LayoutDorado] cola raices distintas delta={LayoutRebuilder.Reconstrucciones-antes2}");
            // ascenso desde hijo
            var antes3 = LayoutRebuilder.Reconstrucciones;
            var hijo0 = padre.transform.GetChild(0).gameObject.GetComponent<RectTransform>();
            LayoutRebuilder.MarkLayoutForRebuild(hijo0); LayoutRebuilder.ProcesarCola();
            Debug.Log($"[LayoutDorado] ascenso hijo delta={LayoutRebuilder.Reconstrucciones-antes3} x={hijo0.anchoredPosition.x}");
            var fitter = padre.AddComponent<ContentSizeFitter>();
            fitter.horizontalFit = ContentSizeFitter.FitMode.PreferredSize;
            LayoutRebuilder.ForceRebuildLayoutImmediate(rt);
            Debug.Log($"[LayoutDorado] fitter grupo sizeDelta x={rt.sizeDelta.x} y={rt.sizeDelta.y}");
            Debug.Log("[LayoutDorado] FIN");
        }
    }
}
