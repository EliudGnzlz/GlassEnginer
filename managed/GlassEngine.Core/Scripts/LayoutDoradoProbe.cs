using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Dorado layout-ui: rect numéricos ignoreLayout on/off, cola por
    /// raíz y fases por eje. Escenarios fijos medidos de verdad
    /// (ningún valor escrito): padre 200x100 con HorizontalLayoutGroup
    /// spacing 10, 3 hijos 50x20 y el hijo1 con
    /// LayoutElement.ignoreLayout; aislamiento de fase en Vertical,
    /// Horizontal y Grid con centinelas en el eje que la fase no debe
    /// tocar; Grid padre que asigna el alto a un HorizontalLayoutGroup
    /// hijo en la fase vertical (solo sale bien si esa fase corre
    /// top-down); ContentSizeFitter vertical y AspectRatioFitter en
    /// sus dos modos de control. <see cref="Medir"/> devuelve los
    /// valores medidos para que el export LayoutDoradoProbeRun los
    /// entregue como JSON a la sonda E2E de Rust, que aserta los
    /// dorados; <see cref="Correr"/> sigue logueando lo mismo gated
    /// por entorno.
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
            // Fases por eje: centinelas en el eje no tocado.
            public float VertXTrasH, VertYTrasH, VertSizeYTrasH;
            public float VertXTrasV, VertYTrasV, VertHijo1YTrasV;
            public float HorizXTrasV, HorizYTrasV, HorizSizeXTrasV;
            public float HorizXTrasH, HorizYTrasH;
            public float GridXTrasH, GridYTrasH, GridSizeYTrasH;
            public float GridXTrasV, GridHijo2YTrasV;
            // Anidado top-down en fase vertical.
            public float AnidadoInnerSizeY, AnidadoInnerY;
            public float AnidadoNietoX, AnidadoNietoY, AnidadoNietoSizeY;
            // Fitters por eje.
            public float FitterVerticalSizeX, FitterVerticalSizeY;
            public float AspectoAnchoX, AspectoAnchoY;
            public float AspectoAltoX, AspectoAltoY;
            public float AnidadoHNietoX, AnidadoHNietoSizeX, AnidadoHNietoY;
            public float FitterVerticalHijo0Y, FitterVerticalHijo1Y;
            public float AspectoGrupoSizeX, AspectoGrupoSizeY;
            public float PrefCeroHijo0X, PrefCeroHijo1X;
            public float AspectoGrupoVSizeY, AspectoGrupoVHermanoY;
            public float FitterEmpateSizeX;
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
                Debug.Log($"[LayoutDorado] vertical trasH x={r.VertXTrasH} y={r.VertYTrasH} sizeY={r.VertSizeYTrasH} trasV x={r.VertXTrasV} y={r.VertYTrasV} hijo1y={r.VertHijo1YTrasV}");
                Debug.Log($"[LayoutDorado] horizontal trasV x={r.HorizXTrasV} y={r.HorizYTrasV} sizeX={r.HorizSizeXTrasV} trasH x={r.HorizXTrasH} y={r.HorizYTrasH}");
                Debug.Log($"[LayoutDorado] grid trasH x={r.GridXTrasH} y={r.GridYTrasH} sizeY={r.GridSizeYTrasH} trasV x={r.GridXTrasV} hijo2y={r.GridHijo2YTrasV}");
                Debug.Log($"[LayoutDorado] anidado inner sizeY={r.AnidadoInnerSizeY} y={r.AnidadoInnerY} nieto x={r.AnidadoNietoX} y={r.AnidadoNietoY} sizeY={r.AnidadoNietoSizeY}");
                Debug.Log($"[LayoutDorado] fitter vertical sizeDelta x={r.FitterVerticalSizeX} y={r.FitterVerticalSizeY}");
                Debug.Log($"[LayoutDorado] aspecto ancho-controla x={r.AspectoAnchoX} y={r.AspectoAnchoY} alto-controla x={r.AspectoAltoX} y={r.AspectoAltoY}");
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
            MedirFases(r);
            return r;
        }

        private static RectTransform Crear(string nombre, GameObject? padre,
            float ancho, float alto, float x = 0f, float y = 0f)
        {
            var go = new GameObject(nombre);
            if (padre != null) go.transform.SetParent(padre.transform);
            var rt = go.GetComponent<RectTransform>() ?? go.AddComponent<RectTransform>();
            rt.sizeDelta = new Vector2(ancho, alto);
            rt.anchoredPosition = new Vector2(x, y);
            return rt;
        }

        /// <summary>
        /// Fases por eje con centinelas: cada grupo corre una sola
        /// fase y el eje contrario tiene que quedar en su centinela;
        /// después corre la otra fase y el primer eje no se mueve.
        /// El anidado Grid→Horizontal solo da el alto del nieto si la
        /// fase vertical corre top-down: el Grid asigna sizeDelta.y=80
        /// al grupo hijo y este, después, reparte ese alto a su hijo;
        /// bottom-up repartiría el alto viejo (10).
        /// </summary>
        private static void MedirFases(Resultado r)
        {
            // Vertical 200x200 spacing 10, hijos 50x20 y 50x30 con
            // centinelas y=9/13: la fase horizontal coloca x=100
            // (ancho controlado 200) sin tocar y ni sizeDelta.y.
            var padreV = Crear("FaseVerticalPadre", null, 200f, 200f);
            var grupoV = padreV.gameObject.AddComponent<VerticalLayoutGroup>();
            grupoV.spacing = 10f;
            var v0 = Crear("V0", padreV.gameObject, 50f, 20f, 7f, 9f);
            var v1 = Crear("V1", padreV.gameObject, 50f, 30f, 11f, 13f);
            grupoV.SetLayoutHorizontal();
            r.VertXTrasH = v0.anchoredPosition.x;
            r.VertYTrasH = v0.anchoredPosition.y;
            r.VertSizeYTrasH = v0.sizeDelta.y;
            grupoV.SetLayoutVertical();
            r.VertXTrasV = v0.anchoredPosition.x;
            r.VertYTrasV = v0.anchoredPosition.y;
            r.VertHijo1YTrasV = v1.anchoredPosition.y;

            // Horizontal 200x100, hijo 50x20 centinela x=7: la fase
            // vertical reparte el alto 100 (y=50) sin tocar x ni
            // sizeDelta.x; la horizontal coloca x=25 sin mover y.
            var padreH = Crear("FaseHorizontalPadre", null, 200f, 100f);
            var grupoH = padreH.gameObject.AddComponent<HorizontalLayoutGroup>();
            var h0 = Crear("FH0", padreH.gameObject, 50f, 20f, 7f, 9f);
            grupoH.SetLayoutVertical();
            r.HorizXTrasV = h0.anchoredPosition.x;
            r.HorizYTrasV = h0.anchoredPosition.y;
            r.HorizSizeXTrasV = h0.sizeDelta.x;
            grupoH.SetLayoutHorizontal();
            r.HorizXTrasH = h0.anchoredPosition.x;
            r.HorizYTrasH = h0.anchoredPosition.y;

            // Grid 200x200, celda 40x30, spacing 10/5, 2 columnas,
            // 3 hijos 10x10 centinela y=9: la fase horizontal coloca
            // x=20/70/20 sin tocar y ni sizeDelta.y; la vertical
            // coloca y=185/185/150 sin mover x.
            var padreG = Crear("FaseGridPadre", null, 200f, 200f);
            var grupoG = padreG.gameObject.AddComponent<GridLayoutGroup>();
            grupoG.cellSize = new Vector2(40f, 30f);
            grupoG.spacing = new Vector2(10f, 5f);
            grupoG.constraint = GridLayoutGroup.Constraint.FixedColumnCount;
            grupoG.constraintCount = 2;
            var g0 = Crear("G0", padreG.gameObject, 10f, 10f, 7f, 9f);
            var g1 = Crear("G1", padreG.gameObject, 10f, 10f, 7f, 9f);
            var g2 = Crear("G2", padreG.gameObject, 10f, 10f, 7f, 9f);
            grupoG.SetLayoutHorizontal();
            r.GridXTrasH = g1.anchoredPosition.x;
            r.GridYTrasH = g1.anchoredPosition.y;
            r.GridSizeYTrasH = g1.sizeDelta.y;
            grupoG.SetLayoutVertical();
            r.GridXTrasV = g1.anchoredPosition.x;
            r.GridHijo2YTrasV = g2.anchoredPosition.y;
            _ = g0;

            // Anidado top-down: Grid 200x200 celda 100x80 1 columna,
            // grupo horizontal hijo de alto viejo 10 con un hijo
            // 50x20. Reconstrucción completa: el nieto queda con el
            // alto nuevo 80 centrado (y=40), no con el viejo.
            var raiz = Crear("AnidadoRaiz", null, 200f, 200f);
            var grid = raiz.gameObject.AddComponent<GridLayoutGroup>();
            grid.cellSize = new Vector2(100f, 80f);
            grid.constraint = GridLayoutGroup.Constraint.FixedColumnCount;
            grid.constraintCount = 1;
            var inner = Crear("AnidadoInner", raiz.gameObject, 100f, 10f);
            inner.gameObject.AddComponent<HorizontalLayoutGroup>();
            var nieto = Crear("AnidadoNieto", inner.gameObject, 50f, 20f);
            LayoutRebuilder.ForceRebuildLayoutImmediate(raiz);
            r.AnidadoInnerSizeY = inner.sizeDelta.y;
            r.AnidadoInnerY = inner.anchoredPosition.y;
            r.AnidadoNietoX = nieto.anchoredPosition.x;
            r.AnidadoNietoY = nieto.anchoredPosition.y;
            r.AnidadoNietoSizeY = nieto.sizeDelta.y;

            // ContentSizeFitter solo vertical sobre grupo vertical
            // 90x10 spacing 10 con hijos 50x20 y 50x30: el alto pasa
            // a 60 y el ancho queda en 90.
            var padreF = Crear("FitterVerticalPadre", null, 90f, 10f);
            var grupoF = padreF.gameObject.AddComponent<VerticalLayoutGroup>();
            grupoF.spacing = 10f;
            var fv0 = Crear("FV0", padreF.gameObject, 50f, 20f);
            var fv1 = Crear("FV1", padreF.gameObject, 50f, 30f);
            var fitterV = padreF.gameObject.AddComponent<ContentSizeFitter>();
            fitterV.verticalFit = ContentSizeFitter.FitMode.PreferredSize;
            LayoutRebuilder.ForceRebuildLayoutImmediate(padreF);
            r.FitterVerticalSizeX = padreF.sizeDelta.x;
            r.FitterVerticalSizeY = padreF.sizeDelta.y;
            r.FitterVerticalHijo0Y = fv0.anchoredPosition.y;
            r.FitterVerticalHijo1Y = fv1.anchoredPosition.y;

            // AspectRatioFitter: ancho controla alto (80x10, ratio 2
            // -> 80x40) y alto controla ancho (10x60 -> 120x60).
            var aspectoA = Crear("AspectoAncho", null, 80f, 10f);
            var fitterA = aspectoA.gameObject.AddComponent<UnityEngine.UI.AspectRatioFitter>();
            fitterA.aspectMode = UnityEngine.UI.AspectRatioFitter.AspectMode.WidthControlsHeight;
            fitterA.aspectRatio = 2f;
            LayoutRebuilder.ForceRebuildLayoutImmediate(aspectoA);
            r.AspectoAnchoX = aspectoA.sizeDelta.x;
            r.AspectoAnchoY = aspectoA.sizeDelta.y;
            var aspectoB = Crear("AspectoAlto", null, 10f, 60f);
            var fitterB = aspectoB.gameObject.AddComponent<UnityEngine.UI.AspectRatioFitter>();
            fitterB.aspectMode = UnityEngine.UI.AspectRatioFitter.AspectMode.HeightControlsWidth;
            fitterB.aspectRatio = 2f;
            LayoutRebuilder.ForceRebuildLayoutImmediate(aspectoB);
            r.AspectoAltoX = aspectoB.sizeDelta.x;
            r.AspectoAltoY = aspectoB.sizeDelta.y;

            // Anidado top-down horizontal: Grid asigna ancho 100 al
            // grupo vertical hijo (ancho viejo 10) y este reparte
            // despues ese ancho a su hijo; bottom-up daria 10/x=5.
            var raizH = Crear("AnidadoHRaiz", null, 200f, 200f);
            var gridH = raizH.gameObject.AddComponent<GridLayoutGroup>();
            gridH.cellSize = new Vector2(100f, 80f);
            gridH.constraint = GridLayoutGroup.Constraint.FixedColumnCount;
            gridH.constraintCount = 1;
            var innerH = Crear("AnidadoHInner", raizH.gameObject, 10f, 80f);
            innerH.gameObject.AddComponent<VerticalLayoutGroup>();
            var nietoH = Crear("AnidadoHNieto", innerH.gameObject, 50f, 20f);
            LayoutRebuilder.ForceRebuildLayoutImmediate(raizH);
            r.AnidadoHNietoX = nietoH.anchoredPosition.x;
            r.AnidadoHNietoSizeX = nietoH.sizeDelta.x;
            r.AnidadoHNietoY = nietoH.anchoredPosition.y;

            // Aspecto dentro de grupo: HeightControlsWidth ratio 2,
            // hijo 10x20 en Horizontal 200x100. La fase vertical del
            // grupo estira el alto a 100 y el aspecto recalcula el
            // ancho a 200 en esa misma fase.
            var padreA = Crear("AspectoGrupoPadre", null, 200f, 100f);
            padreA.gameObject.AddComponent<HorizontalLayoutGroup>();
            var hijoA = Crear("AspectoGrupoHijo", padreA.gameObject, 10f, 20f);
            var fitterG = hijoA.gameObject.AddComponent<UnityEngine.UI.AspectRatioFitter>();
            fitterG.aspectMode = UnityEngine.UI.AspectRatioFitter.AspectMode.HeightControlsWidth;
            fitterG.aspectRatio = 2f;
            LayoutRebuilder.ForceRebuildLayoutImmediate(padreA);
            r.AspectoGrupoSizeX = hijoA.sizeDelta.x;
            r.AspectoGrupoSizeY = hijoA.sizeDelta.y;

            // Preferred 0 declarado: hijo con LayoutElement
            // preferredWidth=0 ocupa 0 y el siguiente va a x=25.
            var padreP = Crear("PrefCeroPadre", null, 200f, 100f);
            var grupoP = padreP.gameObject.AddComponent<HorizontalLayoutGroup>();
            var p0 = Crear("P0", padreP.gameObject, 50f, 20f);
            p0.gameObject.AddComponent<LayoutElement>().preferredWidth = 0f;
            var p1 = Crear("P1", padreP.gameObject, 50f, 20f);
            grupoP.SetLayoutHorizontal();
            r.PrefCeroHijo0X = p0.anchoredPosition.x;
            r.PrefCeroHijo1X = p1.anchoredPosition.x;

            // Aspecto WidthControlsHeight en grupo vertical
            // 100x200: la fase horizontal ensancha el hijo a 100 y
            // recalcula su alto a 50 antes de que la fase vertical
            // coloque al hermano debajo (y=140, no 180).
            var padreAV = Crear("AspectoGrupoVPadre", null, 100f, 200f);
            padreAV.gameObject.AddComponent<VerticalLayoutGroup>();
            var hijoAV = Crear("AspectoGrupoVHijo", padreAV.gameObject, 10f, 10f);
            var fitterAV = hijoAV.gameObject.AddComponent<UnityEngine.UI.AspectRatioFitter>();
            fitterAV.aspectMode = UnityEngine.UI.AspectRatioFitter.AspectMode.WidthControlsHeight;
            fitterAV.aspectRatio = 2f;
            var hermanoAV = Crear("AspectoGrupoVHermano", padreAV.gameObject, 50f, 20f);
            LayoutRebuilder.ForceRebuildLayoutImmediate(padreAV);
            r.AspectoGrupoVSizeY = hijoAV.sizeDelta.y;
            r.AspectoGrupoVHermanoY = hermanoAV.anchoredPosition.y;

            // Empate de fitter: dos LayoutElement de igual prioridad
            // con preferredWidth 0 y 50; manda el maximo (50).
            var padreE = Crear("FitterEmpatePadre", null, 10f, 10f);
            padreE.gameObject.AddComponent<LayoutElement>().preferredWidth = 0f;
            padreE.gameObject.AddComponent<LayoutElement>().preferredWidth = 50f;
            var fitterE = padreE.gameObject.AddComponent<ContentSizeFitter>();
            fitterE.horizontalFit = ContentSizeFitter.FitMode.PreferredSize;
            LayoutRebuilder.ForceRebuildLayoutImmediate(padreE);
            r.FitterEmpateSizeX = padreE.sizeDelta.x;
        }
    }
}
