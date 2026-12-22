// ============================================================
// Unity Input System (com.unity.inputsystem) como capacidad
// general del motor: InputActionAsset.FromJson parsea el JSON
// real de un .inputactions (mapas, acciones, bindings y
// esquemas), los bindings <Keyboard>/<Mouse>/<Gamepad> se
// evalúan contra los dispositivos reales del motor (Input
// clásico: máscaras de teclas/botones y ejes) y los callbacks
// started/performed/canceled se disparan por sondeo en Poll
// (host). Sin esto, paquetes que exigen Input System (p. ej.
// extensiones que reemplazan handlers legacy que devuelven
// 0/false) no pueden mover ni disparar. Límites declarados:
// sin interacciones/procesadores compuestos más allá de
// 2DVector, sin rebinding interactivo real y sin gamepad
// físico (current = null hasta que el motor exponga uno).
// ============================================================

using System;
using System.Collections;
using System.Collections.Generic;
using System.Text.Json;
using UnityEngine;

namespace UnityEngine.InputSystem.Utilities
{
    /// <summary>ReadOnlyArray de Unity Input System.</summary>
    public struct ReadOnlyArray<T> : IReadOnlyList<T>, IEnumerable<T>
    {
        private readonly T[]? _items;
        public ReadOnlyArray(T[] items) => _items = items;
        public int Count => _items?.Length ?? 0;
        public T this[int index] => (_items ?? Array.Empty<T>())[index];
        public int IndexOf(T item) =>
            _items == null ? -1 : Array.IndexOf(_items, item);
        public bool Contains(T item) => IndexOf(item) >= 0;
        public int IndexOf(Func<T, bool> predicate)
        {
            if (_items == null) return -1;
            for (int i = 0; i < _items.Length; i++)
                if (predicate(_items[i])) return i;
            return -1;
        }
        public IEnumerator<T> GetEnumerator() =>
            ((IEnumerable<T>)(_items ?? Array.Empty<T>())).GetEnumerator();
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }
}

namespace UnityEngine.InputSystem.Controls
{
    /// <summary>Control base de un dispositivo.</summary>
    public class InputControl
    {
        public string name { get; internal set; } = string.Empty;
        public string displayName => name;
        public string path => name;
    }

    /// <summary>Botón/tecla: estado y flancos sobre Input clásico.</summary>
    public class ButtonControl : InputControl
    {
        private readonly string _clasico;
        public ButtonControl(string nombreClasico)
        {
            _clasico = nombreClasico;
            name = nombreClasico;
        }
        public bool isPressed => Input.GetKey(_clasico);
        public bool wasPressedThisFrame => Input.GetKeyDown(_clasico);
        public bool wasReleasedThisFrame => Input.GetKeyUp(_clasico);
        public float ReadValue() => isPressed ? 1f : 0f;
    }

    /// <summary>Tecla de teclado (alias de ButtonControl).</summary>
    public class KeyControl : ButtonControl
    {
        public KeyControl(string nombreClasico) : base(nombreClasico) { }
        public UnityEngine.InputSystem.Key keyCode =>
            Enum.TryParse<UnityEngine.InputSystem.Key>(name, true, out var k)
                ? k : UnityEngine.InputSystem.Key.None;
    }

    /// <summary>Eje analógico.</summary>
    public class AxisControl : InputControl
    {
        private readonly Func<float> _leer;
        public AxisControl(Func<float> leer) => _leer = leer;
        public float ReadValue() => _leer();
    }

    /// <summary>Control Vector2 (delta/posición/scroll/stick).</summary>
    public class Vector2Control : InputControl
    {
        private readonly Func<Vector2> _leer;
        public Vector2Control(Func<Vector2> leer) => _leer = leer;
        public Vector2 ReadValue() => _leer();
        public AxisControl x => new AxisControl(() => _leer().x);
        public AxisControl y => new AxisControl(() => _leer().y);
    }

    /// <summary>Stick analógico.</summary>
    public class StickControl : Vector2Control
    {
        public StickControl(Func<Vector2> leer) : base(leer) { }
        public ButtonControl up => new ButtonControl("__sin_gamepad__");
        public ButtonControl down => new ButtonControl("__sin_gamepad__");
        public ButtonControl left => new ButtonControl("__sin_gamepad__");
        public ButtonControl right => new ButtonControl("__sin_gamepad__");
    }
}

namespace UnityEngine.InputSystem
{
    using UnityEngine.InputSystem.Controls;
    using UnityEngine.InputSystem.Utilities;

    /// <summary>Entrada estática del Input System (Unity).</summary>
    public static class InputSystem
    {
        // Jerarquía de layouts conocida: hijo -> padres.
        private static readonly System.Collections.Generic.Dictionary<string, string[]> Padres =
            new System.Collections.Generic.Dictionary<string, string[]>
            {
                { "DualSenseGamepadHID", new[] { "Gamepad", "InputDevice" } },
                { "DualShockGamepad", new[] { "Gamepad", "InputDevice" } },
                { "XInputController", new[] { "Gamepad", "InputDevice" } },
                { "Gamepad", new[] { "InputDevice" } },
                { "Keyboard", new[] { "InputDevice" } },
                { "Mouse", new[] { "Pointer", "InputDevice" } },
                { "Pointer", new[] { "InputDevice" } },
                { "Touchscreen", new[] { "Pointer", "InputDevice" } },
                { "Joystick", new[] { "InputDevice" } },
                { "Pen", new[] { "Pointer", "InputDevice" } },
            };

        /// <summary>Si el layout primero hereda del segundo (Unity),
        /// p. ej. DualSenseGamepadHID hereda de Gamepad.</summary>
        /// <summary>Aviso de cambios de acciones/maps/assets (Unity).</summary>
        public static event System.Action<object, InputActionChange>? onActionChange;

        internal static void NotificarCambio(object obj, InputActionChange cambio) =>
            onActionChange?.Invoke(obj, cambio);

        public static bool IsFirstLayoutBasedOnSecond(
            string firstLayoutName, string secondLayoutName)
        {
            if (string.IsNullOrEmpty(firstLayoutName) ||
                string.IsNullOrEmpty(secondLayoutName))
                return false;
            if (firstLayoutName == secondLayoutName) return true;
            return Padres.TryGetValue(firstLayoutName, out var padres) &&
                   System.Array.IndexOf(padres, secondLayoutName) >= 0;
        }
    }

    public enum InputActionType { Value = 0, Button = 1, PassThrough = 2 }
    public enum InputActionPhase
    {
        Disabled = 0, Waiting = 1, Started = 2, Performed = 3, Canceled = 4,
    }
    public enum InputActionChange
    {
        BoundControlsAboutToChange = 0, BoundControlsChanged = 1,
        ActionStarted = 2, ActionPerformed = 3, ActionCanceled = 4,
        ActionEnabled = 5, ActionDisabled = 6,
    }

    /// <summary>Contexto de callback de InputAction (Unity).</summary>
    public struct InputActionCallbackContext
    {
        public InputAction? action;
        public bool performed;
        public bool started;
        public bool canceled;
        public InputActionPhase phase =>
            performed ? InputActionPhase.Performed
            : started ? InputActionPhase.Started
            : canceled ? InputActionPhase.Canceled
            : InputActionPhase.Waiting;
        public T ReadValue<T>() where T : struct =>
            action != null ? action.ReadValue<T>() : default;
    }

    /// <summary>Binding de acción (datos de Unity Input System).</summary>
    public struct InputBinding
    {
        public string? name { get; set; }
        public string? path { get; set; }
        public string? overridePath { get; set; }
        public Guid id { get; set; }
        public string? groups { get; set; }
        public string? action { get; set; }
        public string? interactions { get; set; }
        public string? processors { get; set; }
        public bool isComposite { get; set; }
        public bool isPartOfComposite { get; set; }
        public string? expectedControlType { get; set; }
        [Flags]
        public enum DisplayStringOptions
        {
            DontUseShortDisplayNames = 1, DontOmitDevice = 2,
            DontIncludeInteractions = 4, IgnoreBindingOverrides = 8,
        }
        public string ToDisplayString(DisplayStringOptions options = 0) =>
            overridePath ?? path ?? string.Empty;
        public string effectivePath => overridePath ?? path ?? string.Empty;
    }

    /// <summary>Dispositivo de entrada.</summary>
    public class InputDevice
    {
        public string displayName { get; internal set; } = string.Empty;
        public string name { get; internal set; } = string.Empty;
        public bool enabled { get; internal set; } = true;
    }

    /// <summary>Teclado sobre las máscaras de teclas del motor.</summary>
    public class Keyboard : InputDevice
    {
        public static Keyboard current { get; } = new Keyboard
        { displayName = "Keyboard", name = "Keyboard" };
        public ButtonControl this[string key] =>
            new ButtonControl(NombreClasico(key));
        public ButtonControl spaceKey => new ButtonControl("space");
        public ButtonControl enterKey => new ButtonControl("return");
        public ButtonControl escapeKey => new ButtonControl("escape");
        public ButtonControl tabKey => new ButtonControl("tab");
        public ButtonControl leftArrowKey => new ButtonControl("left");
        public ButtonControl rightArrowKey => new ButtonControl("right");
        public ButtonControl upArrowKey => new ButtonControl("up");
        public ButtonControl downArrowKey => new ButtonControl("down");
        public ButtonControl leftShiftKey => new ButtonControl("left shift");
        public ButtonControl rightShiftKey => new ButtonControl("right shift");
        public ButtonControl leftCtrlKey => new ButtonControl("left ctrl");
        public ButtonControl rightCtrlKey => new ButtonControl("right ctrl");
        public ButtonControl leftAltKey => new ButtonControl("left alt");
        public ButtonControl rightAltKey => new ButtonControl("right alt");
        public ButtonControl wKey => new ButtonControl("w");
        public ButtonControl aKey => new ButtonControl("a");
        public ButtonControl sKey => new ButtonControl("s");
        public ButtonControl dKey => new ButtonControl("d");
        public ButtonControl qKey => new ButtonControl("q");
        public ButtonControl eKey => new ButtonControl("e");
        public ButtonControl rKey => new ButtonControl("r");
        public ButtonControl fKey => new ButtonControl("f");
        public ButtonControl gKey => new ButtonControl("g");
        public ButtonControl hKey => new ButtonControl("h");
        public ButtonControl zKey => new ButtonControl("z");
        public ButtonControl xKey => new ButtonControl("x");
        public ButtonControl cKey => new ButtonControl("c");
        public ButtonControl vKey => new ButtonControl("v");
        public ButtonControl bKey => new ButtonControl("b");
        public ButtonControl nKey => new ButtonControl("n");
        public ButtonControl mKey => new ButtonControl("m");
        public ButtonControl digit1Key => new ButtonControl("1");
        public ButtonControl digit2Key => new ButtonControl("2");
        public ButtonControl digit3Key => new ButtonControl("3");
        public ButtonControl digit4Key => new ButtonControl("4");
        public ButtonControl digit5Key => new ButtonControl("5");
        public ButtonControl digit6Key => new ButtonControl("6");
        public ButtonControl digit7Key => new ButtonControl("7");
        public ButtonControl digit8Key => new ButtonControl("8");
        public ButtonControl digit9Key => new ButtonControl("9");
        public ButtonControl digit0Key => new ButtonControl("0");

        /// <summary>Nombre InputSystem -> nombre del Input clásico.</summary>
        internal static string NombreClasico(string control)
        {
            return control switch
            {
                "upArrow" => "up", "downArrow" => "down",
                "leftArrow" => "left", "rightArrow" => "right",
                "leftShift" => "left shift", "rightShift" => "right shift",
                "leftCtrl" => "left ctrl", "rightCtrl" => "right ctrl",
                "leftAlt" => "left alt", "rightAlt" => "right alt",
                "enter" => "return", "numpadEnter" => "enter",
                "leftBracket" => "[", "rightBracket" => "]",
                "slash" => "/", "backslash" => "\\",
                "semicolon" => ";", "quote" => "'",
                "comma" => ",", "period" => ".", "minus" => "-",
                "equals" => "=", "backquote" => "`",
                "numpadPlus" => "keypad +", "numpadMinus" => "keypad -",
                "pageUp" => "page up", "pageDown" => "page down",
                "capsLock" => "caps lock", "numLock" => "numlock",
                "scrollLock" => "scroll lock", "printScreen" => "print",
                _ => control,
            };
        }
    }

    /// <summary>Ratón sobre el Input del motor.</summary>
    public class Mouse : InputDevice
    {
        public static Mouse current { get; } = new Mouse
        { displayName = "Mouse", name = "Mouse" };
        public Vector2Control position =>
            new Vector2Control(() => Input.mousePosition);
        // Input System: delta en píxeles CRUDOS, sin la sensibilidad
        // 0.1 del eje legacy GetAxis("Mouse X/Y") (docs Unity
        // corresponding-old-new-api). Entregar el eje escalado daba
        // 10x menos recorrido y el pitch moría en el borde.
        public Vector2Control delta => new Vector2Control(() =>
            new Vector2(Input.GetAxis("Mouse X") * 10f, Input.GetAxis("Mouse Y") * 10f));
        public Vector2Control scroll => new Vector2Control(() =>
            new Vector2(0f, Input.GetAxis("Mouse ScrollWheel")));
        public ButtonControl leftButton => new ButtonControl("mouse 0");
        public ButtonControl rightButton => new ButtonControl("mouse 1");
        public ButtonControl middleButton => new ButtonControl("mouse 2");
        public ButtonControl backButton => new ButtonControl("mouse 3");
        public ButtonControl forwardButton => new ButtonControl("mouse 4");
    }

    /// <summary>
    /// Gamepad: el motor aún no expone mando físico, así que
    /// current es null (como Unity sin mando conectado); la
    /// superficie existe para que el código compile y compruebe.
    /// </summary>
    public class Gamepad : InputDevice
    {
        public static Gamepad? current => null;
        public StickControl leftStick => new StickControl(() => Vector2.zero);
        public StickControl rightStick => new StickControl(() => Vector2.zero);
        public ButtonControl buttonSouth => new ButtonControl("__sin_gamepad__");
        public ButtonControl buttonNorth => new ButtonControl("__sin_gamepad__");
        public ButtonControl buttonEast => new ButtonControl("__sin_gamepad__");
        public ButtonControl buttonWest => new ButtonControl("__sin_gamepad__");
        public ButtonControl startButton => new ButtonControl("__sin_gamepad__");
        public ButtonControl selectButton => new ButtonControl("__sin_gamepad__");
        public ButtonControl leftShoulder => new ButtonControl("__sin_gamepad__");
        public ButtonControl rightShoulder => new ButtonControl("__sin_gamepad__");
        public ButtonControl leftStickButton => new ButtonControl("__sin_gamepad__");
        public ButtonControl rightStickButton => new ButtonControl("__sin_gamepad__");
        public AxisControl leftTrigger => new AxisControl(() => 0f);
        public AxisControl rightTrigger => new AxisControl(() => 0f);
        public StickControl dpad => new StickControl(() => Vector2.zero);
    }

    /// <summary>Pantalla táctil: sin dispositivo en el motor.</summary>
    public class Touchscreen : InputDevice
    {
        public static Touchscreen? current => null;
    }

    /// <summary>
    /// Acción de entrada: evalúa sus bindings reales
    /// (&lt;Keyboard&gt;/w, &lt;Mouse&gt;/leftButton, delta, scroll,
    /// compuestos 2DVector) contra el Input del motor.
    /// </summary>
    public class InputAction
    {
        /// <summary>Contexto de callback (nombre real de Unity).</summary>
        public struct CallbackContext
        {
            private readonly InputActionCallbackContext _inner;
            internal CallbackContext(InputActionCallbackContext inner) =>
                _inner = inner;
            public InputAction? action => _inner.action;
            public bool performed => _inner.performed;
            public bool started => _inner.started;
            public bool canceled => _inner.canceled;
            public InputActionPhase phase => _inner.phase;
            public T ReadValue<T>() where T : struct =>
                _inner.ReadValue<T>();
            public static implicit operator InputActionCallbackContext(
                CallbackContext ctx) => ctx._inner;
            public static implicit operator CallbackContext(
                InputActionCallbackContext ctx) => new CallbackContext(ctx);
        }

        private readonly List<InputBinding> _bindings = new List<InputBinding>();
        private bool _antes;
        private bool _pressedLatch;
        private bool _releasedLatch;

        public string name { get; }
        public Guid id { get; internal set; }
        public InputActionType type { get; internal set; }
        public string expectedControlType { get; internal set; } = string.Empty;
        public InputActionMap? actionMap { get; internal set; }
        public bool enabled { get; private set; }
        public string binding { get; set; } = string.Empty;
        public ReadOnlyArray<InputBinding> bindings =>
            new ReadOnlyArray<InputBinding>(_bindings.ToArray());
        public ReadOnlyArray<InputControl> controls =>
            new ReadOnlyArray<InputControl>(Array.Empty<InputControl>());
        public InputControl? activeControl => null;
        public InputActionPhase phase =>
            !enabled ? InputActionPhase.Disabled
            : IsPressed() ? InputActionPhase.Performed
            : InputActionPhase.Waiting;

        public event Action<object, InputActionChange>? onActionChange;
        public event Action<CallbackContext>? performed;
        public event Action<CallbackContext>? started;
        public event Action<CallbackContext>? canceled;

        public InputAction(string name = "", string binding = "",
            InputActionType type = InputActionType.Value)
        {
            this.name = name;
            this.binding = binding;
            this.type = type;
            id = Guid.NewGuid();
        }

        internal void AddBinding(InputBinding b) => _bindings.Add(b);

        internal void AplicarOverride(string bindingId, string path)
        {
            for (int i = 0; i < _bindings.Count; i++)
                if (_bindings[i].id.ToString() == bindingId)
                {
                    var b = _bindings[i];
                    b.overridePath = string.IsNullOrEmpty(path) ? null : path;
                    _bindings[i] = b;
                    InputSystem.NotificarCambio(
                        this, InputActionChange.BoundControlsChanged);
                }
        }

        internal void QuitarOverrides()
        {
            for (int i = 0; i < _bindings.Count; i++)
            {
                var b = _bindings[i];
                b.overridePath = null;
                _bindings[i] = b;
            }
        }
        public void Enable()
        {
            if (enabled) return;
            enabled = true;
            // Unity: habilitar con el control ya pulsado no dispara
            // performed (initialStateCheck=false por defecto).
            _antes = BotonBinding(0);
            _pressedLatch = false;
            _releasedLatch = false;
            RegistroAcciones.Registrar(this);
            onActionChange?.Invoke(this, InputActionChange.ActionEnabled);
        }
        public void Disable()
        {
            if (!enabled) return;
            enabled = false;
            _antes = false;
            _pressedLatch = false;
            _releasedLatch = false;
            onActionChange?.Invoke(this, InputActionChange.ActionDisabled);
        }

        // --- Evaluación de bindings ---
        private static bool BotonPath(string path, int flanco)
        {
            // flanco: 0 held, 1 down, 2 up
            if (string.IsNullOrEmpty(path)) return false;
            if (path.StartsWith("<Keyboard>/", StringComparison.Ordinal))
            {
                string tecla = Keyboard.NombreClasico(path.Substring(11));
                return flanco == 1 ? Input.GetKeyDown(tecla)
                    : flanco == 2 ? Input.GetKeyUp(tecla)
                    : Input.GetKey(tecla);
            }
            if (path.StartsWith("<Mouse>/", StringComparison.Ordinal))
            {
                string boton = path.Substring(8) switch
                {
                    "leftButton" => "mouse 0", "rightButton" => "mouse 1",
                    "middleButton" => "mouse 2", "backButton" => "mouse 3",
                    "forwardButton" => "mouse 4", _ => "",
                };
                if (boton.Length == 0) return false;
                return flanco == 1 ? Input.GetKeyDown(boton)
                    : flanco == 2 ? Input.GetKeyUp(boton)
                    : Input.GetKey(boton);
            }
            return false;
        }

        private static float EjePath(string path)
        {
            if (BotonPath(path, 0)) return 1f;
            if (path == "<Mouse>/scroll/y")
                return Input.GetAxis("Mouse ScrollWheel");
            if (path == "<Mouse>/delta/x") return Input.GetAxis("Mouse X") * 10f;
            if (path == "<Mouse>/delta/y") return Input.GetAxis("Mouse Y") * 10f;
            return 0f;
        }

        private static Vector2 VectorPath(string path)
        {
            return path switch
            {
                "<Mouse>/delta" => new Vector2(
                    Input.GetAxis("Mouse X") * 10f, Input.GetAxis("Mouse Y") * 10f),
                "<Mouse>/position" => Input.mousePosition,
                "<Mouse>/scroll" => new Vector2(
                    0f, Input.GetAxis("Mouse ScrollWheel")),
                _ => Vector2.zero,
            };
        }

        private bool BotonBinding(int flanco)
        {
            foreach (var b in _bindings)
            {
                if (b.isComposite || b.isPartOfComposite) continue;
                if (BotonPath(b.effectivePath, flanco)) return true;
            }
            if (_bindings.Count == 0 && binding.Length > 0)
            {
                return flanco == 1 ? Input.GetKeyDown(binding)
                    : flanco == 2 ? Input.GetKeyUp(binding)
                    : Input.GetKey(binding);
            }
            return false;
        }

        public float ReadValueFloat()
        {
            if (!enabled) return 0f;
            float v = 0f;
            foreach (var b in _bindings)
            {
                if (b.isComposite || b.isPartOfComposite) continue;
                v += EjePath(b.effectivePath);
            }
            if (_bindings.Count == 0)
            {
                if (binding.Length > 0)
                {
                    float eje = Input.GetAxis(binding);
                    return eje != 0f ? eje
                        : Input.GetKey(binding) ? 1f : 0f;
                }
                return Input.GetAxis(name);
            }
            return v;
        }

        public T ReadValue<T>() where T : struct
        {
            if (typeof(T) == typeof(float))
                return (T)(object)ReadValueFloat();
            if (typeof(T) == typeof(bool))
                return (T)(object)(enabled && BotonBinding(0));
            if (typeof(T) == typeof(Vector2))
            {
                if (!enabled) return (T)(object)Vector2.zero;
                Vector2 v = Vector2.zero;
                for (int i = 0; i < _bindings.Count; i++)
                {
                    var b = _bindings[i];
                    if (b.isComposite && b.effectivePath == "2DVector")
                    {
                        // Partes siguientes: up/down/left/right.
                        for (int j = i + 1; j < _bindings.Count
                             && _bindings[j].isPartOfComposite; j++)
                        {
                            var parte = _bindings[j];
                            if (!BotonPath(parte.effectivePath, 0)) continue;
                            v += parte.name switch
                            {
                                "up" => Vector2.up, "down" => Vector2.down,
                                "left" => Vector2.left,
                                "right" => Vector2.right,
                                _ => Vector2.zero,
                            };
                        }
                    }
                    else if (!b.isPartOfComposite)
                        v += VectorPath(b.effectivePath);
                }
                if (_bindings.Count == 0)
                    v = new Vector2(Input.GetAxis("Horizontal"),
                        Input.GetAxis("Vertical"));
                return (T)(object)v;
            }
            return default;
        }

        public bool IsPressed() => enabled && BotonBinding(0);
        public bool WasPressedThisFrame() => enabled && (_pressedLatch || BotonBinding(1));
        public bool WasReleasedThisFrame() => enabled && (_releasedLatch || BotonBinding(2));

        internal void Poll()
        {
            if (!enabled) return;
            // El flanco se deriva de la transición de estado de la
            // acción (como Unity), no solo de la máscara down del
            // snapshot: si el down se publicó en un frame cuyo
            // UpdateInput no corrió, la transición held lo recupera.
            _pressedLatch = false;
            _releasedLatch = false;
            bool ahora = IsPressed();
            if (ahora && !_antes)
            {
                _pressedLatch = true;
                started?.Invoke(new CallbackContext(new InputActionCallbackContext
                    { action = this, started = true }));
                performed?.Invoke(new CallbackContext(new InputActionCallbackContext
                    { action = this, performed = true }));
            }
            if (!ahora && _antes)
            {
                _releasedLatch = true;
                canceled?.Invoke(new CallbackContext(new InputActionCallbackContext
                    { action = this, canceled = true }));
            }
            _antes = ahora;
        }

        public override string ToString() => name;
    }

    /// <summary>Registro de acciones habilitadas para sondeo.</summary>
    internal static class RegistroAcciones
    {
        private static readonly List<WeakReference<InputAction>> _acciones =
            new List<WeakReference<InputAction>>();
        public static void Registrar(InputAction accion)
        {
            foreach (var r in _acciones)
                if (r.TryGetTarget(out var a) && a == accion) return;
            _acciones.Add(new WeakReference<InputAction>(accion));
        }
        public static void PollTodas()
        {
            for (int i = _acciones.Count - 1; i >= 0; i--)
            {
                if (_acciones[i].TryGetTarget(out var a)) a.Poll();
                else _acciones.RemoveAt(i);
            }
        }
    }

    /// <summary>Mapa de acciones.</summary>
    public class InputActionMap : IEnumerable<InputAction>
    {
        private readonly List<InputAction> _acciones = new List<InputAction>();
        public string name { get; }
        public Guid id { get; internal set; }
        public bool enabled { get; private set; }
        internal InputActionAsset? _asset;
        /// <summary>Asset dueño del mapa, si lo hay (Unity).</summary>
        public InputActionAsset? asset => _asset;
        public IReadOnlyList<InputAction> actions => _acciones;
        public IEnumerable<InputBinding> bindings
        {
            get
            {
                foreach (var a in _acciones)
                    foreach (var b in a.bindings) yield return b;
            }
        }
        public InputActionMap(string name = "")
        {
            this.name = name;
            id = Guid.NewGuid();
        }
        internal void AddAction(InputAction accion)
        {
            accion.actionMap = this;
            _acciones.Add(accion);
        }

        internal void AplicarOverride(string bindingId, string path)
        {
            foreach (var a in _acciones) a.AplicarOverride(bindingId, path);
        }

        internal void QuitarOverrides()
        {
            foreach (var a in _acciones) a.QuitarOverrides();
        }
        public InputAction? FindAction(string nameOrId,
            bool throwIfNotFound = false)
        {
            foreach (var a in _acciones)
                if (a.name == nameOrId || a.id.ToString() == nameOrId)
                    return a;
            if (throwIfNotFound)
                throw new KeyNotFoundException(
                    $"Acción '{nameOrId}' no encontrada en mapa '{name}'");
            return null;
        }
        public InputAction this[string nameOrId] =>
            FindAction(nameOrId, true)!;
        public void Enable()
        {
            enabled = true;
            foreach (var a in _acciones) a.Enable();
        }
        public void Disable()
        {
            enabled = false;
            foreach (var a in _acciones) a.Disable();
        }
        public IEnumerator<InputAction> GetEnumerator() =>
            _acciones.GetEnumerator();
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
    }

    /// <summary>Esquema de control (KeyboardAndMouse/Gamepad).</summary>
    public struct InputControlScheme
    {
        public string name { get; internal set; }
        public string bindingGroup { get; internal set; }
        public InputControlScheme(string name, string bindingGroup = "")
        {
            this.name = name;
            this.bindingGroup = bindingGroup;
        }
    }

    public interface IInputActionCollection : IEnumerable<InputAction>
    {
        InputBinding? bindingMask { get; set; }
        ReadOnlyArray<InputDevice>? devices { get; set; }
        ReadOnlyArray<InputControlScheme> controlSchemes { get; }
        bool Contains(InputAction action);
        void Enable();
        void Disable();
    }
    public interface IInputActionCollection2 : IInputActionCollection
    {
        IEnumerable<InputBinding> bindings { get; }
        InputAction FindAction(string actionNameOrId,
            bool throwIfNotFound = false);
        int FindBinding(InputBinding bindingMask, out InputAction action);
    }

    /// <summary>Referencia a una acción (asset de InputActions).</summary>
    public class InputActionReference : ScriptableObject
    {
        public InputAction action { get; set; } = new InputAction();
        public void Set(InputAction accion) => action = accion;
        public static implicit operator InputAction(
            InputActionReference referencia) => referencia.action;
    }

    /// <summary>
    /// Asset de acciones: FromJson parsea el JSON real de
    /// .inputactions (mapas/acciones/bindings/esquemas).
    /// </summary>
    public class InputActionAsset : ScriptableObject,
        IInputActionCollection2
    {
        private readonly List<InputActionMap> _mapas =
            new List<InputActionMap>();
        private readonly List<InputControlScheme> _esquemas =
            new List<InputControlScheme>();

        public IReadOnlyList<InputActionMap> actionMaps => _mapas;
        public InputBinding? bindingMask { get; set; }

        /// <summary>Overrides de binding como JSON (formato Unity:
        /// {"bindings":[{"id":..,"path":..}]}), para guardarlos en
        /// PlayerPrefs y restaurarlos.</summary>
        public string SaveBindingOverridesAsJson()
        {
            var partes = new List<string>();
            foreach (var b in bindings)
                if (!string.IsNullOrEmpty(b.overridePath))
                    partes.Add("{\"id\":\"" + b.id + "\",\"path\":\"" +
                               b.overridePath + "\"}");
            return "{\"bindings\":[" + string.Join(",", partes) + "]}";
        }

        public void LoadBindingOverridesFromJson(string json)
        {
            if (string.IsNullOrEmpty(json)) return;
            foreach (System.Text.RegularExpressions.Match m in
                System.Text.RegularExpressions.Regex.Matches(json,
                    "\"id\"\\s*:\\s*\"([^\"]+)\"\\s*,\\s*\"path\"\\s*:\\s*\"([^\"]*)\""))
            {
                string id = m.Groups[1].Value;
                string path = m.Groups[2].Value;
                foreach (var mapa in _mapas)
                    mapa.AplicarOverride(id, path);
            }
        }

        public void RemoveAllBindingOverrides()
        {
            foreach (var mapa in _mapas)
                mapa.QuitarOverrides();
        }
        public ReadOnlyArray<InputDevice>? devices { get; set; }
        public ReadOnlyArray<InputControlScheme> controlSchemes =>
            new ReadOnlyArray<InputControlScheme>(_esquemas.ToArray());
        public IEnumerable<InputBinding> bindings
        {
            get
            {
                foreach (var m in _mapas)
                    foreach (var b in m.bindings) yield return b;
            }
        }

        public InputAction this[string name] => FindAction(name, true);
        public InputActionMap? FindActionMap(string nameOrId,
            bool throwIfNotFound = false)
        {
            foreach (var m in _mapas)
                if (m.name == nameOrId || m.id.ToString() == nameOrId)
                    return m;
            if (throwIfNotFound)
                throw new KeyNotFoundException(
                    $"Mapa '{nameOrId}' no encontrado");
            return null;
        }
        public InputAction FindAction(string actionNameOrId,
            bool throwIfNotFound = false)
        {
            // Formato "Mapa/Acción" de Unity.
            string? mapa = null;
            string accion = actionNameOrId;
            int barra = actionNameOrId.IndexOf('/');
            if (barra > 0)
            {
                mapa = actionNameOrId.Substring(0, barra);
                accion = actionNameOrId.Substring(barra + 1);
            }
            foreach (var m in _mapas)
            {
                if (mapa != null && m.name != mapa) continue;
                var encontrada = m.FindAction(accion);
                if (encontrada != null) return encontrada;
            }
            if (throwIfNotFound)
                throw new KeyNotFoundException(
                    $"Acción '{actionNameOrId}' no encontrada");
            return null!;
        }
        public int FindControlSchemeIndex(string name)
        {
            for (int i = 0; i < _esquemas.Count; i++)
                if (_esquemas[i].name == name) return i;
            return -1;
        }
        public bool Contains(InputAction action)
        {
            foreach (var m in _mapas)
                foreach (var a in m.actions)
                    if (a == action) return true;
            return false;
        }
        public int FindBinding(InputBinding bindingMask,
            out InputAction action)
        {
            int indice = 0;
            foreach (var m in _mapas)
                foreach (var a in m.actions)
                    foreach (var b in a.bindings)
                    {
                        if (b.id == bindingMask.id
                            && bindingMask.id != Guid.Empty)
                        {
                            action = a;
                            return indice;
                        }
                        indice++;
                    }
            action = null!;
            return -1;
        }
        public void Enable() { foreach (var m in _mapas) m.Enable(); }
        public void Disable() { foreach (var m in _mapas) m.Disable(); }
        public IEnumerator<InputAction> GetEnumerator()
        {
            foreach (var m in _mapas)
                foreach (var a in m.actions) yield return a;
        }
        IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();

        public string ToJson() => "{}";
        public void LoadFromJson(string json)
        {
            _mapas.Clear();
            _esquemas.Clear();
            using var doc = JsonDocument.Parse(json);
            var raiz = doc.RootElement;
            if (raiz.TryGetProperty("name", out var nombre))
                name = nombre.GetString() ?? name;
            if (raiz.TryGetProperty("maps", out var mapas))
                foreach (var mapaJson in mapas.EnumerateArray())
                {
                    var mapa = new InputActionMap(
                        Texto(mapaJson, "name"));
                    if (Guid.TryParse(Texto(mapaJson, "id"), out var mid))
                        mapa.id = mid;
                    var porNombre = new Dictionary<string, InputAction>();
                    if (mapaJson.TryGetProperty("actions", out var acciones))
                        foreach (var accionJson in acciones.EnumerateArray())
                        {
                            var accion = new InputAction(
                                Texto(accionJson, "name"));
                            if (Guid.TryParse(Texto(accionJson, "id"),
                                    out var aid))
                                accion.id = aid;
                            accion.type = Texto(accionJson, "type") switch
                            {
                                "Button" => InputActionType.Button,
                                "PassThrough" => InputActionType.PassThrough,
                                _ => InputActionType.Value,
                            };
                            accion.expectedControlType =
                                Texto(accionJson, "expectedControlType");
                            mapa.AddAction(accion);
                            porNombre[accion.name] = accion;
                        }
                    if (mapaJson.TryGetProperty("bindings", out var bindings))
                        foreach (var b in bindings.EnumerateArray())
                        {
                            string destino = Texto(b, "action");
                            if (!porNombre.TryGetValue(destino, out var accion))
                                continue;
                            var binding = new InputBinding
                            {
                                name = Texto(b, "name"),
                                path = Texto(b, "path"),
                                groups = Texto(b, "groups"),
                                action = destino,
                                interactions = Texto(b, "interactions"),
                                processors = Texto(b, "processors"),
                                isComposite = Bool(b, "isComposite"),
                                isPartOfComposite =
                                    Bool(b, "isPartOfComposite"),
                            };
                            if (Guid.TryParse(Texto(b, "id"), out var bid))
                                binding.id = bid;
                            accion.AddBinding(binding);
                        }
                    mapa._asset = this;
                    _mapas.Add(mapa);
                }
            if (raiz.TryGetProperty("controlSchemes", out var esquemas))
                foreach (var e in esquemas.EnumerateArray())
                    _esquemas.Add(new InputControlScheme(
                        Texto(e, "name"), Texto(e, "bindingGroup")));
        }
        public static InputActionAsset FromJson(string json)
        {
            var asset = new InputActionAsset();
            asset.LoadFromJson(json);
            return asset;
        }
        private static string Texto(JsonElement e, string prop) =>
            e.TryGetProperty(prop, out var v)
            && v.ValueKind == JsonValueKind.String
                ? v.GetString() ?? string.Empty : string.Empty;
        private static bool Bool(JsonElement e, string prop) =>
            e.TryGetProperty(prop, out var v)
            && v.ValueKind == JsonValueKind.True;
    }

    /// <summary>
    /// Rebinding interactivo: superficie de Unity; sin captura
    /// nativa de teclas, la operación no completa sola (declarado).
    /// </summary>
    public static class InputActionRebindingExtensions
    {
        public class RebindingOperation : IDisposable
        {
            public InputAction? action { get; internal set; }
            public int bindingIndex { get; internal set; } = -1;
            /// <summary>Tipo de control esperado según el binding (Unity).</summary>
            public string expectedControlType =>
                action != null && bindingIndex >= 0 &&
                bindingIndex < action.bindings.Count
                    ? action.bindings[bindingIndex].expectedControlType ?? string.Empty
                    : string.Empty;
            public bool completed { get; private set; }
            public bool canceled { get; private set; }
            public RebindingOperation OnComplete(
                Action<RebindingOperation> callback) => this;
            public RebindingOperation OnCancel(
                Action<RebindingOperation> callback) => this;
            public RebindingOperation WithControlsExcluding(
                string path) => this;
            public RebindingOperation WithCancelingThrough(
                string path) => this;
            public RebindingOperation WithBindingGroup(string group) => this;
            public ReadOnlyArray<InputControl> candidates =>
                new ReadOnlyArray<InputControl>(Array.Empty<InputControl>());
            public RebindingOperation OnPotentialMatch(
                Action<RebindingOperation> callback) => this;
            public RebindingOperation Start() => this;
            public void Cancel() => canceled = true;
            public void Complete() => completed = true;
            public void Dispose() { }
        }
        public static RebindingOperation PerformInteractiveRebinding(
            this InputAction action, int bindingIndex = -1) =>
            new RebindingOperation { action = action, bindingIndex = bindingIndex };
        public static string GetBindingDisplayString(
            this InputAction action, int bindingIndex = 0) =>
            bindingIndex >= 0 && bindingIndex < action.bindings.Count
                ? action.bindings[bindingIndex].ToDisplayString()
                : string.Empty;
        public static string GetBindingDisplayString(
            this InputAction action, int bindingIndex,
            out string deviceLayoutName, out string controlPath,
            InputBinding.DisplayStringOptions options = 0)
        {
            deviceLayoutName = string.Empty;
            controlPath = string.Empty;
            if (bindingIndex < 0 || bindingIndex >= action.bindings.Count)
                return string.Empty;
            var b = action.bindings[bindingIndex];
            string path = b.effectivePath;
            int barra = path.IndexOf('/');
            if (path.StartsWith("<") && barra > 0)
            {
                deviceLayoutName = path.Substring(1, barra - 2);
                controlPath = path.Substring(barra + 1);
            }
            else controlPath = path;
            return b.ToDisplayString(options);
        }
        public static void ApplyBindingOverride(this InputAction action,
            int bindingIndex, string path) { }
        public static void RemoveBindingOverride(this InputAction action,
            int bindingIndex) { }
        public static void RemoveAllBindingOverrides(
            this InputAction action) { }
        public static void RemoveAllBindingOverrides(
            this IInputActionCollection collection) { }
    }
}

namespace UnityEngine.InputSystem.EnhancedTouch
{
    /// <summary>Toque mejorado: sin pantalla táctil en el motor.</summary>
    public struct Touch
    {
        public int touchId;
        public Vector2 screenPosition;
        public Vector2 delta;
        public UnityEngine.InputSystem.TouchPhase phase;
        public bool isInProgress => false;
        public bool valid => false;
        public static UnityEngine.InputSystem.Utilities.ReadOnlyArray<Touch>
            activeTouches =>
            new UnityEngine.InputSystem.Utilities.ReadOnlyArray<Touch>(
                Array.Empty<Touch>());
    }
    public static class EnhancedTouchSupport
    {
        public static bool enabled { get; private set; }
        public static void Enable() => enabled = true;
        public static void Disable() => enabled = false;
    }
    public static class TouchSimulation
    {
        public static bool enabled { get; private set; }
        public static void Enable() => enabled = true;
        public static void Disable() => enabled = false;
    }
}

namespace UnityEngine.InputSystem
{
    /// <summary>Teclas del Input System (subconjunto habitual).</summary>
    public enum Key
    {
        None = 0, Space, Enter, Tab, Backquote, Quote, Semicolon,
        Comma, Period, Slash, Backslash, LeftBracket, RightBracket,
        Minus, Equals, A, B, C, D, E, F, G, H, I, J, K, L, M, N, O,
        P, Q, R, S, T, U, V, W, X, Y, Z,
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7,
        Digit8, Digit9, Digit0,
        LeftShift, RightShift, LeftAlt, RightAlt, LeftCtrl, RightCtrl,
        LeftMeta, RightMeta, LeftArrow, RightArrow, UpArrow, DownArrow,
        Backspace, PageDown, PageUp, Home, End, Insert, Delete,
        CapsLock, NumLock, PrintScreen, ScrollLock, Pause,
        NumpadEnter, NumpadDivide, NumpadMultiply, NumpadPlus,
        NumpadMinus, NumpadPeriod, NumpadEquals,
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5,
        Numpad6, Numpad7, Numpad8, Numpad9,
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
        Escape,
    }

    public enum TouchPhase
    {
        None = 0, Began = 1, Moved = 2, Ended = 3, Canceled = 4,
        Stationary = 5,
    }
}

namespace UnityEngine.InputSystem.UI
{
    /// <summary>
    /// Módulo UI del Input System: referencias de acciones como
    /// en Unity; la navegación UI del motor sigue por su
    /// EventSystem propio (declarado).
    /// </summary>
    public class InputSystemUIInputModule : MonoBehaviour
    {
        public InputActionAsset? actionsAsset { get; set; }
        public InputActionReference? point { get; set; }
        public InputActionReference? leftClick { get; set; }
        public InputActionReference? middleClick { get; set; }
        public InputActionReference? rightClick { get; set; }
        public InputActionReference? scrollWheel { get; set; }
        public InputActionReference? move { get; set; }
        public InputActionReference? submit { get; set; }
        public InputActionReference? cancel { get; set; }
        public InputActionReference? trackedDevicePosition { get; set; }
        public InputActionReference? trackedDeviceOrientation { get; set; }
        public bool deselectOnBackgroundClick { get; set; } = true;
        public float pointerBehavior { get; set; }
        public float moveRepeatDelay { get; set; } = 0.5f;
        public float moveRepeatRate { get; set; } = 0.1f;
    }
}

namespace UnityEngine
{
    /// <summary>
    /// JsonUtility de Unity: serializa campos públicos/[SerializeField]
    /// a JSON y de vuelta (System.Text.Json con IncludeFields).
    /// </summary>
    public static class JsonUtility
    {
        private static readonly System.Text.Json.JsonSerializerOptions Opciones =
            new System.Text.Json.JsonSerializerOptions
            {
                IncludeFields = true,
            };
        public static string ToJson(object obj, bool prettyPrint = false)
        {
            var opciones = prettyPrint
                ? new System.Text.Json.JsonSerializerOptions(Opciones)
                    { WriteIndented = true }
                : Opciones;
            return System.Text.Json.JsonSerializer.Serialize(
                obj, obj.GetType(), opciones);
        }
        public static T FromJson<T>(string json)
        {
            return System.Text.Json.JsonSerializer.Deserialize<T>(
                json, Opciones)!;
        }
        public static object FromJson(string json, Type type)
        {
            return System.Text.Json.JsonSerializer.Deserialize(
                json, type, Opciones)!;
        }
        public static void FromJsonOverwrite(string json, object objectToOverwrite)
        {
            var nuevo = FromJson(json, objectToOverwrite.GetType());
            foreach (var campo in objectToOverwrite.GetType().GetFields(
                System.Reflection.BindingFlags.Public
                | System.Reflection.BindingFlags.NonPublic
                | System.Reflection.BindingFlags.Instance))
            {
                campo.SetValue(objectToOverwrite, campo.GetValue(nuevo));
            }
        }
    }
}
