// ============================================================
// F10 (pieza 1): UnityEngine.EventSystems — los datos y las
// interfaces del sistema de eventos de UI de Unity.
//
// Alcance de esta pieza: los tipos de datos (BaseEventData,
// PointerEventData, AxisEventData), las interfaces de handler
// que los scripts implementan, y el singleton EventSystem con
// su selección actual. Es la demanda medida del pool F10
// (auditoría 2026-12-05): EventSystem.current.SetSelectedGameObject
// ×20 usos, PointerEventData en 13 archivos, interfaces en 20.
//
// El despacho real de eventos (quién recibe OnPointerClick y
// cuándo) cuelga del hit-test nativo del motor y del host de
// métodos mágicos; eso es la pieza siguiente de F10. Aquí los
// datos ya existen con la forma exacta de Unity para que los
// scripts del pool compilen y guarden estado.
// ============================================================
using System.Collections.Generic;

namespace UnityEngine.EventSystems
{
    public enum MoveDirection
    {
        Left,
        Up,
        Right,
        Down,
        None
    }

    public abstract class AbstractEventData
    {
        private bool m_Used;

        public bool used => m_Used;

        public virtual void Reset()
        {
            m_Used = false;
        }

        public virtual void Use()
        {
            m_Used = true;
        }
    }

    public class BaseEventData : AbstractEventData
    {
        private GameObject m_SelectedObject;

        public GameObject currentSelectedGameObject
        {
            get => m_SelectedObject;
            set => m_SelectedObject = value;
        }

        public GameObject selectedObject
        {
            get => m_SelectedObject;
            set => m_SelectedObject = value;
        }
    }

    public class PointerEventData : BaseEventData
    {
        public enum InputButton
        {
            Left = 0,
            Right = 1,
            Middle = 2
        }

        public PointerEventData(EventSystem eventSystem)
        {
            m_EventSystem = eventSystem;
        }

        private readonly EventSystem m_EventSystem;

        public EventSystem eventSystem => m_EventSystem;

        public Vector2 position { get; set; }
        public Vector2 pressPosition { get; set; }
        public Vector2 delta { get; set; }
        public InputButton button { get; set; } = InputButton.Left;
        public float pressure { get; set; }
        public float tangentialPressure { get; set; }
        public int clickCount { get; set; }
        public float clickTime { get; set; }
        public Vector2 scrollDelta { get; set; }
        public bool dragging { get; set; }
        public bool useDragThreshold { get; set; } = true;
        public bool eligibleForClick { get; set; }
        public GameObject pointerEnter { get; set; }
        public GameObject pointerPress { get; set; }
        public GameObject pointerDrag { get; set; }
        public GameObject rawPointerPress { get; set; }
        public Camera pressEventCamera { get; set; }
        public Camera enterEventCamera { get; set; }
        public List<GameObject> hovered { get; } = new List<GameObject>();

        public override string ToString()
        {
            return $"PointerEventData: pos={position} press={pressPosition} button={button} dragging={dragging}";
        }
    }

    public class AxisEventData : BaseEventData
    {
        public AxisEventData(EventSystem eventSystem)
        {
            m_EventSystem = eventSystem;
        }

        private readonly EventSystem m_EventSystem;

        public EventSystem eventSystem => m_EventSystem;

        public Vector2 moveVector { get; set; }
        public MoveDirection moveDir { get; set; } = MoveDirection.None;
    }

    // ---- Interfaces de handler (un método cada una, como Unity) ----

    public interface IEventSystemHandler
    {
    }

    public interface IPointerEnterHandler : IEventSystemHandler
    {
        void OnPointerEnter(PointerEventData eventData);
    }

    public interface IPointerExitHandler : IEventSystemHandler
    {
        void OnPointerExit(PointerEventData eventData);
    }

    public interface IPointerDownHandler : IEventSystemHandler
    {
        void OnPointerDown(PointerEventData eventData);
    }

    public interface IPointerUpHandler : IEventSystemHandler
    {
        void OnPointerUp(PointerEventData eventData);
    }

    public interface IPointerClickHandler : IEventSystemHandler
    {
        void OnPointerClick(PointerEventData eventData);
    }

    public interface IInitializePotentialDragHandler : IEventSystemHandler
    {
        void OnInitializePotentialDrag(PointerEventData eventData);
    }

    public interface IBeginDragHandler : IEventSystemHandler
    {
        void OnBeginDrag(PointerEventData eventData);
    }

    public interface IDragHandler : IEventSystemHandler
    {
        void OnDrag(PointerEventData eventData);
    }

    public interface IEndDragHandler : IEventSystemHandler
    {
        void OnEndDrag(PointerEventData eventData);
    }

    public interface IDropHandler : IEventSystemHandler
    {
        void OnDrop(PointerEventData eventData);
    }

    public interface IScrollHandler : IEventSystemHandler
    {
        void OnScroll(PointerEventData eventData);
    }

    public interface IUpdateSelectedHandler : IEventSystemHandler
    {
        void OnUpdateSelected(BaseEventData eventData);
    }

    public interface ISelectHandler : IEventSystemHandler
    {
        void OnSelect(BaseEventData eventData);
    }

    public interface IDeselectHandler : IEventSystemHandler
    {
        void OnDeselect(BaseEventData eventData);
    }

    public interface IMoveHandler : IEventSystemHandler
    {
        void OnMove(AxisEventData eventData);
    }

    public interface ISubmitHandler : IEventSystemHandler
    {
        void OnSubmit(BaseEventData eventData);
    }

    public interface ICancelHandler : IEventSystemHandler
    {
        void OnCancel(BaseEventData eventData);
    }

    // ---- El sistema de eventos: singleton y selección actual ----

    public class EventSystem : MonoBehaviour
    {
        private static EventSystem s_Current;

        public static EventSystem current
        {
            get => s_Current;
            set => s_Current = value;
        }

        private GameObject m_CurrentSelected;
        private bool m_AlreadySelecting;

        public GameObject firstSelectedGameObject { get; set; }
        public bool sendNavigationEvents { get; set; } = true;
        public int pixelDragThreshold { get; set; } = 10;

        public GameObject currentSelectedGameObject => m_CurrentSelected;

        public bool alreadySelecting => m_AlreadySelecting;

        public bool IsPointerOverGameObject()
        {
            return IsPointerOverGameObject(-1);
        }

        // El hit-test de puntero vive en el motor (raycast_target de
        // los elementos UI); hasta que el despachador de F10 lo
        // conecte, esto devuelve el estado sin puntero.
        public bool IsPointerOverGameObject(int pointerId)
        {
            return false;
        }

        public void SetSelectedGameObject(GameObject selected)
        {
            SetSelectedGameObject(selected, null);
        }

        public void SetSelectedGameObject(GameObject selected, BaseEventData pointer)
        {
            if (m_AlreadySelecting)
                return;
            m_AlreadySelecting = true;
            try
            {
                if (m_CurrentSelected == selected)
                    return;
                m_CurrentSelected = selected;
                if (pointer != null)
                    pointer.selectedObject = selected;
                // Los avisos OnSelect/OnDeselect a los handlers los
                // despacha la pieza siguiente de F10 por los métodos
                // mágicos del host; aquí se guarda el estado, que es
                // lo que el pool consulta (currentSelectedGameObject).
            }
            finally
            {
                m_AlreadySelecting = false;
            }
        }
    }
}
