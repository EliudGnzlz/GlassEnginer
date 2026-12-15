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
        public virtual float minWidth => 0f;
        public virtual float preferredWidth => 0f;
        public virtual float flexibleWidth => 0f;
        public virtual float minHeight => 0f;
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

    /// <summary>Grupo horizontal de Unity.</summary>
    public class HorizontalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
    }

    /// <summary>Grupo vertical de Unity.</summary>
    public class VerticalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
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

        public void SetLayoutHorizontal() { }
        public void SetLayoutVertical() { }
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

    /// <summary>Raycaster físico de Unity (respaldo v1).</summary>
    public class PhysicsRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }
    }

    /// <summary>Raycaster físico 2D de Unity (respaldo v1).</summary>
    public class Physics2DRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }
    }
}
