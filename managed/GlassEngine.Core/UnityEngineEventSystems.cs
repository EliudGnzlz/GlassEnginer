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

    /// <summary>
    /// Eslabón que faltaba entre MonoBehaviour y los controles de UI
    /// (Graphic, Selectable, ScrollRect, CanvasGroup): en Unity vive en
    /// este namespace y de él caen <c>enabled</c> (vía Behaviour),
    /// <c>StartCoroutine</c> (vía MonoBehaviour) e <see cref="IsActive"/>.
    /// Los métodos de ciclo de vida son protected, como en Unity, porque
    /// los scripts de usuario hacen «protected override» sobre ellos.
    /// Awake/Start/OnDestroy llevan <c>new</c>: MonoBehaviour los declara
    /// públicos en esta fachada y aquí nace la ranura protegida que los
    /// controles y los scripts sobrescriben; el host de scripts despacha
    /// por reflexión al método más derivado, así que el override del
    /// usuario es el que corre.
    /// </summary>
    public abstract class UIBehaviour : MonoBehaviour
    {
        protected new virtual void Awake() { }

        protected virtual void OnEnable() { }

        protected new virtual void Start() { }

        protected virtual void OnDisable() { }

        protected new virtual void OnDestroy() { }

        protected virtual void OnRectTransformDimensionsChange() { }

        protected virtual void OnBeforeTransformParentChanged() { }

        protected virtual void OnTransformParentChanged() { }

        protected virtual void OnDidApplyAnimationProperties() { }

        protected virtual void OnCanvasGroupChanged() { }

        /// <summary>
        /// Semántica Unity: activo si está habilitado y su GameObject
        /// está activo en la jerarquía (isActiveAndEnabled).
        /// </summary>
        public virtual bool IsActive() => isActiveAndEnabled;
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

    // ---- Resultado de un raycast de UI (forma de Unity) ----

    public struct RaycastResult
    {
        public GameObject gameObject;
        public float distance;
        public float index;
        public int depth;
        public int sortingLayer;
        public int sortingOrder;
        public Vector3 worldPosition;
        public Vector3 worldNormal;
        public Vector2 screenPosition;

        public bool isValid => gameObject != null;

        public override string ToString()
        {
            return gameObject != null
                ? $"RaycastResult: {gameObject.name} dist={distance} depth={depth}"
                : "RaycastResult: (none)";
        }
    }

    // ---- ExecuteEvents: el reparto de Unity sobre la jerarquía ----
    //
    // Réplica funcional del ExecuteEvents de Unity: Execute corre el
    // handler sobre TODOS los componentes del GameObject que
    // implementan la interfaz (y se detiene si el dato se marca
    // usado); ExecuteHierarchy sube por los padres hasta el primer
    // GameObject que atiende el evento y devuelve ese GameObject;
    // GetEventHandler devuelve el primer GameObject de la cadena
    // (empezando por el propio) que tiene un handler del tipo.

    public static class ExecuteEvents
    {
        public delegate void EventFunction<T>(T handler, BaseEventData eventData)
            where T : IEventSystemHandler;

        public static bool Execute<T>(GameObject target, BaseEventData eventData, EventFunction<T> functor)
            where T : IEventSystemHandler
        {
            if (target == null || functor == null)
                return false;
            bool ejecutado = false;
            // GetComponents<T> de la fachada exige T : Component; los
            // handlers son interfaces, así que se enumeran los
            // componentes y se filtran por la interfaz, como hace el
            // ExecuteEvents real con su lista interna.
            foreach (var componente in target.GetComponents<Component>())
            {
                // Semántica Unity: un Behaviour deshabilitado (o en un
                // GameObject inactivo) no recibe eventos.
                if (componente is Behaviour behaviour && !behaviour.isActiveAndEnabled)
                    continue;
                if (componente is T handler)
                {
                    functor(handler, eventData);
                    ejecutado = true;
                    if (eventData != null && eventData.used)
                        break;
                }
            }
            return ejecutado;
        }

        public static GameObject ExecuteHierarchy<T>(
            GameObject root, BaseEventData eventData, EventFunction<T> functor)
            where T : IEventSystemHandler
        {
            GameObject actual = root;
            while (actual != null)
            {
                if (Execute(actual, eventData, functor))
                    return actual;
                var padre = actual.transform != null ? actual.transform.parent : null;
                actual = padre != null ? padre.gameObject : null;
            }
            return null;
        }

        public static GameObject GetEventHandler<T>(GameObject root)
            where T : IEventSystemHandler
        {
            GameObject actual = root;
            while (actual != null)
            {
                foreach (var componente in actual.GetComponents<Component>())
                {
                    // Mismo filtro que en Execute: un Behaviour
                    // deshabilitado no cuenta como handler.
                    if (componente is Behaviour behaviour && !behaviour.isActiveAndEnabled)
                        continue;
                    if (componente is T)
                        return actual;
                }
                var padre = actual.transform != null ? actual.transform.parent : null;
                actual = padre != null ? padre.gameObject : null;
            }
            return null;
        }

        public static T ValidateEventData<T>(BaseEventData data) where T : class
        {
            if (data is T valido)
                return valido;
            throw new System.ArgumentException(
                $"Invalid type passed to event: {data?.GetType().Name}, expected: {typeof(T).Name}");
        }

        // Funciones de evento estándar, como las de Unity.
        public static readonly EventFunction<IPointerEnterHandler> pointerEnterHandler =
            (handler, data) => handler.OnPointerEnter(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IPointerExitHandler> pointerExitHandler =
            (handler, data) => handler.OnPointerExit(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IPointerDownHandler> pointerDownHandler =
            (handler, data) => handler.OnPointerDown(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IPointerUpHandler> pointerUpHandler =
            (handler, data) => handler.OnPointerUp(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IPointerClickHandler> pointerClickHandler =
            (handler, data) => handler.OnPointerClick(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IInitializePotentialDragHandler> initializePotentialDrag =
            (handler, data) => handler.OnInitializePotentialDrag(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IBeginDragHandler> beginDragHandler =
            (handler, data) => handler.OnBeginDrag(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IDragHandler> dragHandler =
            (handler, data) => handler.OnDrag(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IEndDragHandler> endDragHandler =
            (handler, data) => handler.OnEndDrag(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IDropHandler> dropHandler =
            (handler, data) => handler.OnDrop(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<IScrollHandler> scrollHandler =
            (handler, data) => handler.OnScroll(ValidateEventData<PointerEventData>(data));
        public static readonly EventFunction<ISelectHandler> selectHandler =
            (handler, data) => handler.OnSelect(data);
        public static readonly EventFunction<IDeselectHandler> deselectHandler =
            (handler, data) => handler.OnDeselect(data);
        public static readonly EventFunction<ISubmitHandler> submitHandler =
            (handler, data) => handler.OnSubmit(data);
        public static readonly EventFunction<ICancelHandler> cancelHandler =
            (handler, data) => handler.OnCancel(data);
    }

    // ---- El sistema de eventos: singleton, selección y despacho ----

    public class EventSystem : UIBehaviour
    {
        private static EventSystem s_Current;

        public static EventSystem current
        {
            get => s_Current;
            set => s_Current = value;
        }

        // La selección y el estado del puntero son del SISTEMA (uno
        // por proceso de Play), no de la instancia: el despachador
        // nativo puede entregar eventos sin que exista un componente
        // EventSystem en la escena, y currentSelectedGameObject debe
        // reflejar lo seleccionado igualmente.
        private static GameObject s_CurrentSelected;
        private static bool s_PointerOverUi;
        // Guardia de reentrada a nivel de sistema: la selección es estática
        // y puede aplicarse sin instancia de EventSystem.
        private static bool s_AlreadySelecting;

        // Como en Unity, el EventSystem de la escena se registra
        // como current al despertar/habilitarse.
        protected override void Awake() => s_Current = this;
        protected override void OnEnable() => s_Current = this;
        protected override void OnDisable()
        {
            if (s_Current == this)
                s_Current = null;
        }

        public GameObject firstSelectedGameObject { get; set; }
        public bool sendNavigationEvents { get; set; } = true;
        public int pixelDragThreshold { get; set; } = 10;

        /// <summary>Alias serializado m_DragThreshold / m_FirstSelected.</summary>
        public int dragThreshold
        {
            get => pixelDragThreshold;
            set => pixelDragThreshold = value;
        }
        public GameObject firstSelected
        {
            get => firstSelectedGameObject;
            set => firstSelectedGameObject = value;
        }

        public GameObject currentSelectedGameObject => s_CurrentSelected;

        public bool alreadySelecting => s_AlreadySelecting;

        public bool IsPointerOverGameObject()
        {
            return IsPointerOverGameObject(-1);
        }

        // El hit-test de puntero vive en el motor (raycast_target de
        // los elementos UI): el despachador nativo (glass_ui) marca
        // este estado con cada Enter/Exit que entrega.
        public bool IsPointerOverGameObject(int pointerId)
        {
            return s_PointerOverUi;
        }

        public void SetSelectedGameObject(GameObject selected)
        {
            SetSelectedGameObject(selected, null);
        }

        public void SetSelectedGameObject(GameObject selected, BaseEventData pointer)
        {
            AplicarSeleccion(selected, pointer);
        }

        // Aplica la selección del sistema sin requerir instancia: la usa
        // el despachador nativo cuando no hay EventSystem en la escena.
        internal static void AplicarSeleccion(GameObject selected, BaseEventData pointer)
        {
            if (s_AlreadySelecting)
                return;
            s_AlreadySelecting = true;
            try
            {
                if (s_CurrentSelected == selected)
                    return;
                var anterior = s_CurrentSelected;
                s_CurrentSelected = selected;
                if (pointer != null)
                    pointer.selectedObject = selected;
                // Avisos a los handlers (pieza del despachador): la
                // selección nueva recibe OnSelect y la anterior
                // OnDeselect, por ExecuteEvents como en Unity.
                var datos = pointer ?? new BaseEventData();
                datos.selectedObject = selected;
                if (anterior != null)
                    ExecuteEvents.Execute(anterior, datos, ExecuteEvents.deselectHandler);
                if (selected != null)
                    ExecuteEvents.Execute(selected, datos, ExecuteEvents.selectHandler);
            }
            finally
            {
                s_AlreadySelecting = false;
            }
        }

        // ---- Despacho de los eventos que entrega el motor ----
        //
        // El despachador nativo (glass_ui::eventos::DespachadorPuntero)
        // ya resolvió la máquina de estados del gesto (hover, clic,
        // arrastre) contra el hit-test de los Graphic; aquí cada
        // evento se convierte en un PointerEventData y se reparte con
        // ExecuteEvents siguiendo la semántica de Unity:
        // - Enter/Exit: directos sobre el objetivo.
        // - Down: burbuja hasta el primer IPointerDownHandler; ese
        //   GameObject queda como pointerPress y pasa a seleccionado.
        // - Up: lo recibe pointerPress (burbuja desde él).
        // - Click: lo recibe pointerPress (burbuja desde él); en un
        //   Button materializado, su OnPointerClick dispara onClick.
        // - BeginDrag/Drag/EndDrag: sobre el handler de arrastre de
        //   la cadena de pointerPress (pointerDrag).
        // - Drop: burbuja desde el objetivo de la suelta, con
        //   pointerDrag = lo arrastrado.
        // kinds: 0 Enter, 1 Exit, 2 Down, 3 Up, 4 Click, 5 BeginDrag,
        // 6 Drag, 7 EndDrag, 8 Drop (EventoPuntero::codigo en Rust).
        private static PointerEventData s_PointerData;
        private static GameObject s_PointerPress;
        private static GameObject s_PointerDrag;

        // Última posición entregada, para el delta frame a frame.
        private static Vector2 s_UltimaPosicion;
        private static bool s_HayUltimaPosicion;

        // Estado del último Down, para la ventana de doble clic.
        private static GameObject s_UltimoObjetivoClick;
        private static float s_UltimoTiempoClick;
        private static int s_UltimoConteoClick;
        private const float VentanaDobleClicSeg = 0.3f;

        internal static int DispatchNativePointerEvent(
            ulong entityId, int kind, float x, float y, int button,
            float pressX, float pressY, bool dragging, ulong draggedId)
        {
            var sistema = current;
            if (s_PointerData == null)
                s_PointerData = new PointerEventData(sistema);
            var datos = s_PointerData;
            datos.Reset();
            datos.position = new Vector2(x, y);
            datos.pressPosition = new Vector2(pressX, pressY);
            // delta = movimiento desde el último evento entregado (como en
            // Unity), cero en el primero. Se actualiza con cada evento.
            datos.delta = s_HayUltimaPosicion
                ? datos.position - s_UltimaPosicion
                : Vector2.zero;
            s_UltimaPosicion = datos.position;
            s_HayUltimaPosicion = true;
            datos.button = (PointerEventData.InputButton)button;
            datos.dragging = dragging;
            datos.selectedObject = s_CurrentSelected;

            var objetivo = GameObject.GetOrCreateConNombreReal(entityId);
            // Un objetivo con botón nativo en la escena tiene su
            // Button de fachada materializado ANTES de repartir: su
            // OnPointerClick (vía IPointerClickHandler) es quien
            // dispara onClick, igual que en Unity.
            UI.Button.MaterializarSiNativo(objetivo);

            switch (kind)
            {
                case 0: // Enter
                    s_PointerOverUi = true;
                    datos.pointerEnter = objetivo;
                    datos.hovered.Add(objetivo);
                    ExecuteEvents.Execute(objetivo, datos, ExecuteEvents.pointerEnterHandler);
                    break;
                case 1: // Exit
                    s_PointerOverUi = false;
                    datos.pointerEnter = null;
                    datos.hovered.Remove(objetivo);
                    ExecuteEvents.Execute(objetivo, datos, ExecuteEvents.pointerExitHandler);
                    break;
                case 2: // Down
                    datos.rawPointerPress = objetivo;
                    datos.pointerPress = null;
                    datos.eligibleForClick = true;
                    // Doble clic: un Down sobre el mismo objetivo dentro de
                    // VentanaDobleClicSeg incrementa el conteo; si no, 1.
                    float ahora = Time.realtimeSinceStartup;
                    int conteo = (objetivo == s_UltimoObjetivoClick
                                  && ahora - s_UltimoTiempoClick <= VentanaDobleClicSeg)
                        ? s_UltimoConteoClick + 1
                        : 1;
                    datos.clickCount = conteo;
                    datos.clickTime = ahora;
                    s_UltimoObjetivoClick = objetivo;
                    s_UltimoTiempoClick = ahora;
                    s_UltimoConteoClick = conteo;
                    var atendido = ExecuteEvents.ExecuteHierarchy(
                        objetivo, datos, ExecuteEvents.pointerDownHandler);
                    s_PointerPress = atendido ?? objetivo;
                    datos.pointerPress = s_PointerPress;
                    ExecuteEvents.ExecuteHierarchy(
                        objetivo, datos, ExecuteEvents.initializePotentialDrag);
                    AplicarSeleccion(s_PointerPress, datos);
                    break;
                case 3: // Up
                    if (s_PointerPress != null)
                    {
                        datos.pointerPress = s_PointerPress;
                        ExecuteEvents.ExecuteHierarchy(
                            s_PointerPress, datos, ExecuteEvents.pointerUpHandler);
                    }
                    break;
                case 4: // Click
                    if (s_PointerPress != null)
                    {
                        datos.pointerPress = s_PointerPress;
                        ExecuteEvents.ExecuteHierarchy(
                            s_PointerPress, datos, ExecuteEvents.pointerClickHandler);
                    }
                    s_PointerPress = null;
                    break;
                case 5: // BeginDrag
                    if (s_PointerPress != null)
                    {
                        var inicio = ExecuteEvents.ExecuteHierarchy(
                            s_PointerPress, datos, ExecuteEvents.beginDragHandler);
                        s_PointerDrag = inicio ?? s_PointerPress;
                        datos.pointerDrag = s_PointerDrag;
                    }
                    break;
                case 6: // Drag
                    if (s_PointerDrag != null)
                    {
                        datos.pointerDrag = s_PointerDrag;
                        ExecuteEvents.ExecuteHierarchy(
                            s_PointerDrag, datos, ExecuteEvents.dragHandler);
                    }
                    break;
                case 7: // EndDrag
                    if (s_PointerDrag != null)
                    {
                        datos.pointerDrag = s_PointerDrag;
                        ExecuteEvents.ExecuteHierarchy(
                            s_PointerDrag, datos, ExecuteEvents.endDragHandler);
                    }
                    s_PointerDrag = null;
                    s_PointerPress = null;
                    break;
                case 8: // Drop
                    datos.pointerDrag = draggedId != 0
                        ? GameObject.GetOrCreateConNombreReal(draggedId)
                        : s_PointerDrag;
                    ExecuteEvents.ExecuteHierarchy(
                        objetivo, datos, ExecuteEvents.dropHandler);
                    break;
                default:
                    return -1;
            }
            return 0;
        }
    }
}
