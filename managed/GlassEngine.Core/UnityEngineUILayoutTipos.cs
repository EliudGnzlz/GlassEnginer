namespace UnityEngine.UI
{
    /// <summary>Reconstrucción de layout de Unity (respaldo v1).</summary>
    public static class LayoutRebuilder
    {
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
            for (var p = rect.parent as RectTransform; p != null; p = p.parent as RectTransform)
                if (p.gameObject?.GetComponent<ILayoutController>() != null) raiz = p;
            Cola.Add(raiz);
        }

        internal static void ProcesarCola()
        {
            if (Cola.Count == 0) return;
            var pendientes = new System.Collections.Generic.List<RectTransform>(Cola);
            Cola.Clear();
            foreach (var raiz in pendientes) Reconstruir(raiz);
        }

        private static void Reconstruir(RectTransform raiz)
        {
            foreach (var c in raiz.gameObject.GetComponentsInChildren<ILayoutController>())
                c.SetLayoutHorizontal();
            foreach (var c in raiz.gameObject.GetComponentsInChildren<ILayoutController>())
                c.SetLayoutVertical();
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
