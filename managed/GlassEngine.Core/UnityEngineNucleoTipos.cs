// Tipos núcleo estilo Unity (frente núcleo, 2026-12-11): entrada
// táctil/IME/cursor, eventos IMGUI y TextAsset. Son datos reales con
// la API de Unity; lo que el motor aún no despacha (IMGUI, táctil,
// IME, cursor del SO) queda declarado en cada tipo, no en silencio.

namespace UnityEngine
{
    /// <summary>
    /// Modo de composición IME.
    /// </summary>
    public enum IMECompositionMode
    {
        Auto = 0,
        On = 1,
        Off = 2
    }

    /// <summary>
    /// Fase de un toque táctil.
    /// </summary>
    public enum TouchPhase
    {
        Began = 0,
        Moved = 1,
        Stationary = 2,
        Ended = 3,
        Canceled = 4
    }

    /// <summary>
    /// Tipo de fuente de un toque.
    /// </summary>
    public enum TouchType
    {
        Direct = 0,
        Indirect = 1,
        Stylus = 2
    }

    /// <summary>
    /// Estructura de un toque, con los campos de Unity.
    /// </summary>
    public struct Touch
    {
        public int fingerId;
        public Vector2 position;
        public Vector2 rawPosition;
        public Vector2 deltaPosition;
        public float deltaTime;
        public int tapCount;
        public TouchPhase phase;
        public float pressure;
        public float maximumPossiblePressure;
        public TouchType type;
        public float altitudeAngle;
        public float azimuthAngle;
        public float radius;
        public float radiusVariance;
    }

    /// <summary>
    /// Modo de bloqueo del cursor.
    /// </summary>
    public enum CursorLockMode
    {
        None = 0,
        Locked = 1,
        Confined = 2
    }

    /// <summary>
    /// Cursor del SO: lockState/visible se aplican a la ventana del
    /// motor (grab + visibilidad) como en Unity. Con Locked el
    /// cursor queda centrado e inmóvil y el delta sigue llegando
    /// indefinidamente (sin esto el pitch se agotaba en el borde).
    /// </summary>
    public static class Cursor
    {
        private static bool _visible = true;
        private static CursorLockMode _lockState;

        public static bool visible
        {
            get => _visible;
            set { _visible = value; Aplicar(); }
        }

        public static CursorLockMode lockState
        {
            get => _lockState;
            set { _lockState = value; Aplicar(); }
        }

        private static void Aplicar()
            => GlassEngine.Core.RuntimeBridge.CursorSet((int)_lockState, _visible);
    }

    // Tipos IMGUI de Unity para que el código que los nombra compile y funcione como dato.
    // El motor aún no despacha eventos IMGUI (OnGUI no se llama en v1).

    /// <summary>
    /// Tipo de evento IMGUI.
    /// </summary>
    public enum EventType
    {
        MouseDown = 0,
        MouseUp = 1,
        MouseMove = 2,
        MouseDrag = 3,
        KeyDown = 4,
        KeyUp = 5,
        ScrollWheel = 6,
        Repaint = 7,
        Layout = 8,
        DragUpdated = 9,
        DragPerform = 10,
        DragExited = 11,
        Ignore = 12,
        Used = 13,
        ValidateCommand = 14,
        ExecuteCommand = 15,
        ContextClick = 16,
        MouseEnterWindow = 20,
        MouseLeaveWindow = 21,
        TouchDown = 30,
        TouchUp = 31,
        TouchMove = 32,
        TouchEnter = 33,
        TouchLeave = 34,
        TouchStationary = 35
    }

    /// <summary>
    /// Modificadores de teclado de un evento IMGUI.
    /// </summary>
    [System.Flags]
    public enum EventModifiers
    {
        None = 0,
        Shift = 1,
        Control = 2,
        Alt = 4,
        Command = 8,
        Numeric = 16,
        CapsLock = 32,
        FunctionKey = 64
    }

    /// <summary>
    /// Evento IMGUI. En Unity lo fija el sistema IMGUI; aquí es un dato que algo debe fijar.
    /// </summary>
    /// <summary>Tipo de puntero de Event (valores de Unity).</summary>
    public enum PointerType
    {
        Mouse = 0,
        Touch = 1,
        Pen = 2,
    }

    public sealed class Event
    {
        /// <summary>
        /// Evento actual. Respaldo estático; en Unity lo fija el sistema IMGUI,
        /// aquí null hasta que algo lo fije.
        /// </summary>
        public static Event current { get; set; }

        public EventType type { get; set; }
        public EventModifiers modifiers { get; set; }
        public Vector2 mousePosition { get; set; }
        public Vector2 delta { get; set; }
        public int button { get; set; }
        public int clickCount { get; set; }
        public KeyCode keyCode { get; set; }
        public char character { get; set; }
        public string commandName { get; set; }
        public float pressure { get; set; }
        public int displayIndex { get; set; }

        /// <summary>
        /// Constructor por defecto.
        /// </summary>
        public Event()
        {
        }

        /// <summary>
        /// Constructor copia.
        /// </summary>
        public Event(Event other)
        {
            if (other == null)
                return;

            type = other.type;
            modifiers = other.modifiers;
            mousePosition = other.mousePosition;
            delta = other.delta;
            button = other.button;
            clickCount = other.clickCount;
            keyCode = other.keyCode;
            character = other.character;
            commandName = other.commandName;
            pressure = other.pressure;
            displayIndex = other.displayIndex;
        }

        /// <summary>
        /// Marca el evento como usado (type = Used), como Unity.
        /// </summary>
        public void Use()
        {
            type = EventType.Used;
        }

        /// <summary>
        /// Verdadero si el evento es KeyDown o KeyUp.
        /// </summary>
        public bool isKey => type == EventType.KeyDown || type == EventType.KeyUp;

        /// <summary>
        /// Verdadero si el evento es de ratón.
        /// </summary>
        public bool isMouse =>
            type == EventType.MouseDown || type == EventType.MouseUp ||
            type == EventType.MouseMove || type == EventType.MouseDrag;

        /// <summary>
        /// Verdadero si el evento es la rueda de scroll.
        /// </summary>
        public bool isScrollWheel => type == EventType.ScrollWheel;

        /// <summary>Si es evento de puntero, como en Unity.</summary>
        public bool isPointer => isMouse;

        /// <summary>Tipo de puntero (respaldo v1: Mouse).</summary>
        public PointerType pointerType { get; set; } = PointerType.Mouse;

        /// <summary>Tipo de evento para un control, como en Unity.</summary>
        public EventType GetTypeForControl(int controlID) => type;

        /// <summary>Tipo crudo del evento, como en Unity.</summary>
        public EventType rawType => type;

        /// <summary>
        /// Saca el siguiente evento IMGUI, como en Unity. Respaldo v1:
        /// sin cola IMGUI devuelve false.
        /// </summary>
        public static bool PopEvent(Event outEvent) => false;

        /// <summary>Derivado de modifiers: Alt.</summary>
        public bool alt
        {
            get => (modifiers & EventModifiers.Alt) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.Alt) : (modifiers & ~EventModifiers.Alt);
        }

        /// <summary>Derivado de modifiers: Shift.</summary>
        public bool shift
        {
            get => (modifiers & EventModifiers.Shift) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.Shift) : (modifiers & ~EventModifiers.Shift);
        }

        /// <summary>Derivado de modifiers: Control.</summary>
        public bool control
        {
            get => (modifiers & EventModifiers.Control) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.Control) : (modifiers & ~EventModifiers.Control);
        }

        /// <summary>Derivado de modifiers: Command.</summary>
        public bool command
        {
            get => (modifiers & EventModifiers.Command) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.Command) : (modifiers & ~EventModifiers.Command);
        }

        /// <summary>Derivado de modifiers: FunctionKey.</summary>
        public bool functionKey
        {
            get => (modifiers & EventModifiers.FunctionKey) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.FunctionKey) : (modifiers & ~EventModifiers.FunctionKey);
        }

        /// <summary>Derivado de modifiers: CapsLock.</summary>
        public bool capsLock
        {
            get => (modifiers & EventModifiers.CapsLock) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.CapsLock) : (modifiers & ~EventModifiers.CapsLock);
        }

        /// <summary>Derivado de modifiers: Numeric.</summary>
        public bool numeric
        {
            get => (modifiers & EventModifiers.Numeric) != 0;
            set => modifiers = value ? (modifiers | EventModifiers.Numeric) : (modifiers & ~EventModifiers.Numeric);
        }
    }

    /// <summary>
    /// Activo de texto. El importador aún no materializa .txt como TextAsset (divergencia
    /// declarada), pero el tipo y su dato son reales.
    /// </summary>
    public class TextAsset : Object
    {
        private readonly string _text;

        /// <summary>
        /// Constructor por defecto (texto vacío).
        /// </summary>
        public TextAsset()
        {
            _text = string.Empty;
        }

        /// <summary>
        /// Constructor con el texto del activo.
        /// </summary>
        public TextAsset(string text)
        {
            _text = text ?? string.Empty;
        }

        /// <summary>
        /// Texto del activo.
        /// </summary>
        public string text => _text;

        /// <summary>
        /// Bytes UTF-8 del texto, calculados.
        /// </summary>
        public byte[] bytes => System.Text.Encoding.UTF8.GetBytes(_text);

        /// <summary>
        /// Devuelve el texto, como Unity.
        /// </summary>
        public override string ToString() => _text;
    }
}
