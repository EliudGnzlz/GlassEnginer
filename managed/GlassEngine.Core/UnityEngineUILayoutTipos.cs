namespace UnityEngine.UI
{
    /// <summary>Reconstrucción de layout de Unity (respaldo v1).</summary>
    public static class LayoutRebuilder
    {
        internal static int Reconstrucciones { get; private set; }
        static LayoutRebuilder() { Canvas.willRenderCanvases += ProcesarCola; }
        private static readonly System.Collections.Generic.HashSet<RectTransform> Cola =
            new System.Collections.Generic.HashSet<RectTransform>();

        public static void ForceRebuildLayoutImmediate(RectTransform layoutRoot)
        {
            if (layoutRoot is null) return;
            Cola.Remove(layoutRoot);
            Reconstruir(layoutRoot);
        }

        public static void MarkLayoutForRebuild(RectTransform rect)
        {
            if (rect is null) return;
            // Cola por raíz: sube al ancestro con ILayoutController más alto.
            RectTransform raiz = rect;
            for (var t = rect.parent; t != null; t = t.parent)
            {
                var p = t.gameObject?.GetComponent<RectTransform>();
                if (p != null)
                    foreach (var c in p.gameObject.GetComponents<Component>())
                        if (c is ILayoutController) { raiz = p; break; }
            }
            Cola.Add(raiz);
        }

        internal static void LimpiarCola() { Cola.RemoveWhere(r => !Object.IsDontDestroyOnLoad(r)); }

        internal static void ProcesarCola()
        {
            if (Cola.Count == 0) return;
            var pendientes = new System.Collections.Generic.List<RectTransform>(Cola);
            Cola.Clear();
            System.Exception? ultimo=null; foreach (var raiz in pendientes) { try { if (raiz!=null && raiz.gameObject!=null) Reconstruir(raiz); } catch (System.Exception e) { Cola.Add(raiz); ultimo=e; } } if (ultimo!=null) throw ultimo;
        }

        private static int Profundidad(Component? c)
        {
            int d = 0;
            for (var t = c?.transform; t != null; t = t.parent) d++;
            return d;
        }

        // A igual profundidad, el autocontrolador (fitter) dimensiona
        // su objeto antes de que el grupo del mismo objeto coloque a
        // los hijos dentro de ese tamaño; el controlador de usuario
        // va después de ambos. El índice de recogida desempata el
        // resto: List.Sort no es estable y el orden de fases no puede
        // depender de él.
        private static int Prioridad(ILayoutController c) =>
            c is ILayoutSelfController ? 0 : c is ILayoutGroup ? 1 : 2;

        private static void Reconstruir(RectTransform raiz)
        {
            Reconstrucciones++;
            var controladores = new System.Collections.Generic.List<ILayoutController>();
            controladores.AddRange(raiz.gameObject.GetComponentsInChildren<LayoutGroup>());
            controladores.AddRange(raiz.gameObject.GetComponentsInChildren<ContentSizeFitter>());
            controladores.AddRange(raiz.gameObject.GetComponentsInChildren<AspectRatioFitter>());
            foreach (var c in raiz.gameObject.GetComponentsInChildren<Component>()) if (c is ILayoutController u && !controladores.Contains(u)) controladores.Add(u);
            var ordenados = new System.Collections.Generic.List<(ILayoutController c, int i)>();
            for (int i = 0; i < controladores.Count; i++) ordenados.Add((controladores[i], i));
            ordenados.Sort((a, b) =>
            {
                int d = Profundidad(a.c as Component).CompareTo(Profundidad(b.c as Component));
                if (d != 0) return d;
                int p = Prioridad(a.c).CompareTo(Prioridad(b.c));
                return p != 0 ? p : a.i.CompareTo(b.i);
            });
            var elementos = new System.Collections.Generic.List<(ILayoutElement e, int i)>();
            int indice = 0;
            foreach (var c in raiz.gameObject.GetComponentsInChildren<Component>())
                if (c is ILayoutElement e) elementos.Add((e, indice++));
            // Unity (Auto Layout): por eje, primero la entrada
            // bottom-up (los hijos antes que el padre, para que el
            // padre use sus preferred) y después la colocación
            // top-down (el padre antes que los hijos, para que el
            // hijo coloque dentro del tamaño ya asignado). Eje
            // horizontal completo y luego el vertical completo: el
            // alto puede depender del ancho ya fijado.
            elementos.Sort((a, b) =>
            {
                int d = Profundidad(b.e as Component).CompareTo(Profundidad(a.e as Component));
                return d != 0 ? d : a.i.CompareTo(b.i);
            });
            foreach (var (e, _) in elementos) e.CalculateLayoutInputHorizontal();
            foreach (var (c, _) in ordenados) c.SetLayoutHorizontal();
            foreach (var (e, _) in elementos) e.CalculateLayoutInputVertical();
            foreach (var (c, _) in ordenados) c.SetLayoutVertical();
        }
    }

    /// <summary>Utilidades de layout de Unity (respaldo v1).</summary>
    public static class LayoutUtility
    {
        public static float GetMinWidth(RectTransform rect) => 0f;
        public static float GetMinHeight(RectTransform rect) => 0f;
        public static float GetPreferredWidth(RectTransform rect) => 0f;
        public static float GetPreferredHeight(RectTransform rect) => 0f;
        public static float GetFlexibleWidth(RectTransform rect) => 0f;
        public static float GetFlexibleHeight(RectTransform rect) => 0f;
    }

    /// <summary>Elemento recortable de Unity.</summary>
    public interface IClippable
    {
        void RecalculateClipping();
        void Cull(Rect clipRect, bool validRect);
        void SetClipRect(Rect value, bool validRect);
        void SetClipSoftness(Vector2 clipSoftness);
    }

    /// <summary>Elemento enmascarable de Unity.</summary>
    public interface IMaskable
    {
        void RecalculateMasking();
    }

    /// <summary>Modificador de material de Unity.</summary>
    public interface IMaterialModifier
    {
        Material GetModifiedMaterial(Material baseMaterial);
    }

    /// <summary>Registro de recortes de Unity (respaldo v1).</summary>
    public class ClipperRegistry
    {
        private static readonly ClipperRegistry _instancia = new ClipperRegistry();

        public static ClipperRegistry instance => _instancia;

        public void Register(IClippable c) { }
        public void Unregister(IClippable c) { }
        public void Cull() { }
    }

    /// <summary>Máscara rectangular 2D de Unity (respaldo v1).</summary>
    public class RectMask2D : EventSystems.UIBehaviour, IClippable
    {
        public Vector4 padding { get; set; }
        public Vector2Int softness { get; set; }

        public void RecalculateClipping() { }
        public void Cull(Rect clipRect, bool validRect) { }
        public void SetClipRect(Rect value, bool validRect) { }
        public void SetClipSoftness(Vector2 clipSoftness) { }
        public void PerformClipping() { }
    }
}
