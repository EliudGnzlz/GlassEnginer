namespace UnityEngine
{
    /// <summary>Desplazamientos de rectángulo de Unity.</summary>
    [System.Serializable]
    public class RectOffset
    {
        public int left { get; set; }
        public int right { get; set; }
        public int top { get; set; }
        public int bottom { get; set; }
        public int horizontal => left + right;
        public int vertical => top + bottom;

        public RectOffset() { }

        public RectOffset(int left, int right, int top, int bottom)
        {
            this.left = left;
            this.right = right;
            this.top = top;
            this.bottom = bottom;
        }
    }
}

namespace UnityEngine.UI
{
    /// <summary>Elemento de layout de Unity.</summary>
    public interface ILayoutIgnorer { bool ignoreLayout { get; } }
    public interface ILayoutElement
    {
        void CalculateLayoutInputHorizontal();
        void CalculateLayoutInputVertical();
        float minWidth { get; }
        float preferredWidth { get; }
        float flexibleWidth { get; }
        float minHeight { get; }
        float preferredHeight { get; }
        float flexibleHeight { get; }
        int layoutPriority { get; }
    }

    /// <summary>Controlador de layout de Unity.</summary>
    public interface ILayoutController
    {
        void SetLayoutHorizontal();
        void SetLayoutVertical();
    }

    /// <summary>Grupo de layout de Unity.</summary>
    public interface ILayoutGroup : ILayoutController
    {
    }

    /// <summary>Autocontrolador de layout de Unity.</summary>
    public interface ILayoutSelfController : ILayoutController
    {
    }

    /// <summary>Grupo de layout de Unity (respaldo v1).</summary>
    public abstract class LayoutGroup : EventSystems.UIBehaviour,
        ILayoutGroup, ILayoutElement
    {
        public RectOffset? padding { get; set; }
        public TextAnchor childAlignment { get; set; } = TextAnchor.UpperLeft;

        public virtual void CalculateLayoutInputHorizontal() { }
        public virtual void CalculateLayoutInputVertical() { }
        public virtual void SetLayoutHorizontal() { }
        public virtual void SetLayoutVertical() { }
        protected System.Collections.Generic.List<RectTransform> Hijos()
        {
            var lista = new System.Collections.Generic.List<RectTransform>();
            if (transform is null) return lista;
            for (int i = 0; i < transform.childCount; i++)
            {
                var hijo = transform.GetChild(i);
                var rt = hijo?.gameObject?.GetComponent<RectTransform>();
                if (rt != null && rt.gameObject.activeInHierarchy
                    && !IgnoraLayout(rt))
                    lista.Add(rt);
            }
            return lista;
        }

        private static bool IgnoraLayout(RectTransform rt)
        {
            foreach (var c in rt.gameObject.GetComponents<Component>())
                if (c is ILayoutIgnorer ig && ig.ignoreLayout) return true;
            return rt.gameObject.GetComponent<LayoutElement>()?.ignoreLayout ?? false;
        }
        protected Rect RectPropio => transform is RectTransform rt ? rt.rect : new Rect(0, 0, 0, 0);

        public virtual float minWidth => preferredWidth;
        public virtual float preferredWidth => 0f;
        public virtual float flexibleWidth => 0f;
        public virtual float minHeight => preferredHeight;
        public virtual float preferredHeight => 0f;
        public virtual float flexibleHeight => 0f;
        public virtual int layoutPriority => 0;
    }

    /// <summary>Grupo horizontal/vertical de Unity (respaldo v1).</summary>
    public abstract class HorizontalOrVerticalLayoutGroup : LayoutGroup
    {
        public float spacing { get; set; }
        public bool childForceExpandWidth { get; set; } = true;
        public bool childForceExpandHeight { get; set; } = true;
        public bool childControlWidth { get; set; } = true;
        public bool childControlHeight { get; set; } = true;
        public bool childScaleWidth { get; set; }
        public bool childScaleHeight { get; set; }
        public bool reverseArrangement { get; set; }
    }

    /// <summary>Grupo horizontal de Unity: coloca los hijos en fila
    /// con padding/spacing reales sobre anchoredPosition/sizeDelta.</summary>
    public class HorizontalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
        public override float preferredWidth
        {
            get
            {
                var hijos = Hijos();
                float total = padding?.horizontal ?? 0;
                foreach (var h in hijos) total += h.sizeDelta.x;
                if (hijos.Count > 1) total += spacing * (hijos.Count - 1);
                return total;
            }
        }
        public override void SetLayoutHorizontal() => Colocar(true);
        public override void SetLayoutVertical() => Colocar(true);

        private void Colocar(bool _)
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            float x = rect.xMin + (padding?.left ?? 0);
            float alto = rect.height - (padding?.vertical ?? 0);
            foreach (var h in hijos)
            {
                float w = h.rect.width;
                float hh = childControlHeight ? alto : h.rect.height;
                if (childControlWidth || childForceExpandWidth)
                    h.sizeDelta = new Vector2(w, hh);
                h.anchoredPosition = new Vector2(
                    x + w * h.pivot.x, rect.yMax - (padding?.top ?? 0) - hh * (1f - h.pivot.y));
                x += w + spacing;
            }
        }
    }

    /// <summary>Grupo vertical de Unity: coloca los hijos en columna.</summary>
    public class VerticalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
        public override float preferredHeight
        {
            get
            {
                var hijos = Hijos();
                float total = padding?.vertical ?? 0;
                foreach (var h in hijos) total += h.sizeDelta.y;
                if (hijos.Count > 1) total += spacing * (hijos.Count - 1);
                return total;
            }
        }
        public override void SetLayoutHorizontal() => Colocar();
        public override void SetLayoutVertical() => Colocar();

        private void Colocar()
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            float y = rect.yMax - (padding?.top ?? 0);
            float ancho = rect.width - (padding?.horizontal ?? 0);
            foreach (var h in hijos)
            {
                float hh = h.rect.height;
                float w = childControlWidth ? ancho : h.rect.width;
                if (childControlHeight || childForceExpandHeight)
                    h.sizeDelta = new Vector2(w, hh);
                h.anchoredPosition = new Vector2(
                    rect.xMin + (padding?.left ?? 0) + w * h.pivot.x,
                    y - hh * (1f - h.pivot.y));
                y -= hh + spacing;
            }
        }
    }

    /// <summary>Grupo en rejilla de Unity (respaldo v1).</summary>
    public class GridLayoutGroup : LayoutGroup
    {
        public enum Corner
        {
            UpperLeft = 0,
            UpperRight = 1,
            LowerLeft = 2,
            LowerRight = 3,
        }

        public enum Axis
        {
            Horizontal = 0,
            Vertical = 1,
        }

        public enum Constraint
        {
            Flexible = 0,
            FixedColumnCount = 1,
            FixedRowCount = 2,
        }

        public Vector2 cellSize { get; set; } = new Vector2(100f, 100f);
        public Vector2 spacing { get; set; }
        public Corner startCorner { get; set; } = Corner.UpperLeft;
        public Axis startAxis { get; set; } = Axis.Horizontal;
        public Constraint constraint { get; set; } = Constraint.Flexible;
        public int constraintCount { get; set; } = 2;

        public override float preferredWidth => (padding?.horizontal ?? 0)
            + System.Math.Max(1, constraintCount) * cellSize.x
            + System.Math.Max(0, constraintCount - 1) * spacing.x;
        public override float preferredHeight => (padding?.vertical ?? 0)
            + System.Math.Max(1, (Hijos().Count + System.Math.Max(1, constraintCount) - 1) / System.Math.Max(1, constraintCount)) * cellSize.y
            + System.Math.Max(0, (Hijos().Count + System.Math.Max(1, constraintCount) - 1) / System.Math.Max(1, constraintCount) - 1) * spacing.y;
        public override void SetLayoutHorizontal() => Colocar();
        public override void SetLayoutVertical() => Colocar();

        private void Colocar()
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            int columnas = constraint == Constraint.FixedColumnCount
                ? System.Math.Max(1, constraintCount)
                : System.Math.Max(1, (int)((rect.width - (padding?.horizontal ?? 0) + spacing.x)
                    / System.Math.Max(1f, cellSize.x + spacing.x)));
            for (int i = 0; i < hijos.Count; i++)
            {
                int col = i % columnas, fila = i / columnas;
                var h = hijos[i];
                h.sizeDelta = cellSize;
                h.anchoredPosition = new Vector2(
                    rect.xMin + (padding?.left ?? 0) + col * (cellSize.x + spacing.x)
                        + cellSize.x * h.pivot.x,
                    rect.yMax - (padding?.top ?? 0) - fila * (cellSize.y + spacing.y)
                        - cellSize.y * (1f - h.pivot.y));
            }
        }
    }

    /// <summary>Ajuste de tamaño al contenido de Unity.</summary>
    public class ContentSizeFitter : EventSystems.UIBehaviour,
        ILayoutSelfController
    {
        public enum FitMode
        {
            Unconstrained = 0,
            MinSize = 1,
            PreferredSize = 2,
        }

        public FitMode horizontalFit { get; set; }
        public FitMode verticalFit { get; set; }

        public void SetLayoutHorizontal() => Ajustar();
        public void SetLayoutVertical() => Ajustar();

        private void Ajustar()
        {
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            var elemento = GetComponent<LayoutGroup>() as ILayoutElement ?? GetComponent<LayoutElement>() as ILayoutElement;
            if (elemento is null) return;
            elemento.CalculateLayoutInputHorizontal();
            elemento.CalculateLayoutInputVertical();
            Vector2 size = rt.sizeDelta;
            if (horizontalFit == FitMode.PreferredSize) size.x = elemento.preferredWidth;
            else if (horizontalFit == FitMode.MinSize) size.x = elemento.minWidth;
            if (verticalFit == FitMode.PreferredSize) size.y = elemento.preferredHeight;
            else if (verticalFit == FitMode.MinSize) size.y = elemento.minHeight;
            rt.sizeDelta = size;
        }
    }

    /// <summary>Ajuste de proporción de Unity.</summary>
    public class AspectRatioFitter : EventSystems.UIBehaviour,
        ILayoutSelfController
    {
        public enum AspectMode
        {
            None = 0,
            WidthControlsHeight = 1,
            HeightControlsWidth = 2,
            FitInParent = 3,
            EnvelopeParent = 4,
        }

        public AspectMode aspectMode { get; set; }
        public float aspectRatio { get; set; } = 1f;

        public void SetLayoutHorizontal() { }
        public void SetLayoutVertical() { }
    }
}

namespace UnityEngine.EventSystems
{
    /// <summary>Tipo de disparador de evento de Unity.</summary>
    public enum EventTriggerType
    {
        PointerEnter = 0,
        PointerExit = 1,
        PointerDown = 2,
        PointerUp = 3,
        PointerClick = 4,
        Drag = 5,
        Drop = 6,
        Scroll = 7,
        UpdateSelected = 8,
        Select = 9,
        Deselect = 10,
        Move = 11,
        InitializePotentialDrag = 12,
        BeginDrag = 13,
        EndDrag = 14,
        Submit = 15,
        Cancel = 16,
    }

    /// <summary>Disparador de eventos de Unity (respaldo v1).</summary>
    public class EventTrigger : UIBehaviour
    {
        [System.Serializable]
        public class Entry
        {
            public EventTriggerType eventID;
            public TriggerEvent callback = new TriggerEvent();
        }

        [System.Serializable]
        public class TriggerEvent : UnityEngine.Events.UnityEvent<BaseEventData>
        {
        }

        public System.Collections.Generic.List<Entry> triggers { get; } =
            new System.Collections.Generic.List<Entry>();
    }

    /// <summary>Raycaster físico de Unity: raycast real desde la
    /// cámara por el punto de pantalla contra colliders.</summary>
    public class PhysicsRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }

        public override void Raycast(PointerEventData eventData,
            System.Collections.Generic.List<RaycastResult> resultAppendList)
        {
            var cam = eventCamera ?? Camera.main;
            if (cam is null || eventData is null) return;
            Ray ray = cam.ScreenPointToRay(new Vector3(eventData.position.x, eventData.position.y, 0f));
            if (Physics.Raycast(ray, out RaycastHit hit, float.PositiveInfinity,
                    (LayerMask)eventMask))
            {
                resultAppendList.Add(new RaycastResult
                {
                    gameObject = hit.transform != null ? hit.transform.gameObject : null,
                    distance = hit.distance,
                    worldPosition = hit.point,
                    worldNormal = hit.normal,
                    screenPosition = eventData.position,
                });
            }
        }
    }

    /// <summary>Raycaster físico 2D de Unity (respaldo v1).</summary>
    public class Physics2DRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }
    }
}
