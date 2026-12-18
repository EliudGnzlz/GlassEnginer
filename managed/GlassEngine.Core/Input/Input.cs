// managed/GlassEngine.Core/Input/Input.cs
using System;
using System.Collections.Generic;
using System.Globalization;
using GlassEngine.Core.Interop;

namespace GlassEngine.Core;

public static class Input
{
    private const int KeyBitCount = 80;
    private const int KeyWordCount = 2;
    private const float MouseAxisSensitivity = 0.1f;

    private static GetInputDelegate? _getInput;
    private static Dictionary<string, int>? _axisIndex;

    // Respaldo de flancos por frame para hosts legacy sin máscaras nativas.
    private static readonly Dictionary<string, bool> _fallbackNombreEstado =
        new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<string, int> _fallbackNombreFrame =
        new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<string, bool> _fallbackNombreDown =
        new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<string, bool> _fallbackNombreUp =
        new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);

    private static readonly Dictionary<UnityEngine.KeyCode, bool> _fallbackKeyEstado =
        new Dictionary<UnityEngine.KeyCode, bool>();
    private static readonly Dictionary<UnityEngine.KeyCode, int> _fallbackKeyFrame =
        new Dictionary<UnityEngine.KeyCode, int>();
    private static readonly Dictionary<UnityEngine.KeyCode, bool> _fallbackKeyDown =
        new Dictionary<UnityEngine.KeyCode, bool>();
    private static readonly Dictionary<UnityEngine.KeyCode, bool> _fallbackKeyUp =
        new Dictionary<UnityEngine.KeyCode, bool>();

    private static bool _fallbackAnyEstado;
    private static int _fallbackAnyFrame = -1;
    private static bool _fallbackAnyDown;

    /// <summary>
    /// Inicializa el puente de entrada con el delegado provisto por el host.
    /// Invalida la caché de índices de ejes configurables y el estado de respaldo.
    /// </summary>
    public static void Initialize(GetInputDelegate del)
    {
        _getInput = del;
        _axisIndex = null;

        _fallbackNombreEstado.Clear();
        _fallbackNombreFrame.Clear();
        _fallbackNombreDown.Clear();
        _fallbackNombreUp.Clear();

        _fallbackKeyEstado.Clear();
        _fallbackKeyFrame.Clear();
        _fallbackKeyDown.Clear();
        _fallbackKeyUp.Clear();

        _fallbackAnyEstado = false;
        _fallbackAnyFrame = -1;
        _fallbackAnyDown = false;
    }

    /// <summary>Input.ResetInputAxes de Unity: ejes y flancos a cero.</summary>
    public static void ResetInputAxes()
    {
        _fallbackNombreEstado.Clear();
        _fallbackNombreDown.Clear();
        _fallbackNombreUp.Clear();
        _fallbackKeyEstado.Clear();
        _fallbackKeyDown.Clear();
        _fallbackKeyUp.Clear();
        _fallbackAnyEstado = false;
        _fallbackAnyDown = false;
    }

    private static bool TryRead(out InputData input)
    {
        if (_getInput == null)
        {
            input = default;
            return false;
        }

        return _getInput(out input) == 0;
    }

    /// <summary>
    /// Construye (o reutiliza) la caché de nombre de eje a índice,
    /// consultando al host mediante RuntimeBridge.
    /// </summary>
    private static Dictionary<string, int> AxisIndex()
    {
        if (_axisIndex != null) return _axisIndex;

        var d = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        int n = RuntimeBridge.AxisCount();
        for (int i = 0; i < n; i++)
        {
            var name = RuntimeBridge.AxisName(i);
            if (!string.IsNullOrEmpty(name))
                d[name] = i;
        }

        _axisIndex = d;
        return _axisIndex;
    }

    /// <summary>
    /// Devuelve el valor suavizado del eje configurable con el nombre dado.
    /// Si no existe un eje configurable con ese nombre, aplica los ejes de ratón
    /// por defecto o cae en el comportamiento heredado (Horizontal/Vertical) o 0.
    /// </summary>
    public static float GetAxis(string axisName)
    {
        if (string.IsNullOrEmpty(axisName))
            return 0f;

        if (!TryRead(out var data))
            return 0f;

        if (AxisIndex().TryGetValue(axisName, out int idx)
            && data.Axes != null
            && idx >= 0 && idx < data.Axes.Length
            && idx < data.AxisCount)
        {
            return data.Axes[idx];
        }

        if (TryGetMouseAxisFallback(axisName, data, out float mouseValue))
            return mouseValue;

        if (string.Equals(axisName, "Horizontal", StringComparison.OrdinalIgnoreCase))
            return data.MoveX;
        if (string.Equals(axisName, "Vertical", StringComparison.OrdinalIgnoreCase))
            return data.MoveZ;

        return 0f;
    }

    /// <summary>
    /// Devuelve el valor crudo (sin suavizar) del eje configurable con el
    /// nombre dado. Para los ejes de ratón el crudo coincide con el valor.
    /// </summary>
    public static float GetAxisRaw(string axisName)
    {
        if (string.IsNullOrEmpty(axisName))
            return 0f;

        if (!TryRead(out var data))
            return 0f;

        if (AxisIndex().TryGetValue(axisName, out int idx)
            && data.AxesRaw != null
            && idx >= 0 && idx < data.AxesRaw.Length
            && idx < data.AxisCount)
        {
            return data.AxesRaw[idx];
        }

        if (TryGetMouseAxisFallback(axisName, data, out float mouseValue))
            return mouseValue;

        if (string.Equals(axisName, "Horizontal", StringComparison.OrdinalIgnoreCase))
            return data.MoveX;
        if (string.Equals(axisName, "Vertical", StringComparison.OrdinalIgnoreCase))
            return data.MoveZ;

        return 0f;
    }

    /// <summary>
    /// Devuelve el eje horizontal heredado (MoveX).
    /// </summary>
    public static float GetAxisHorizontal() => GetAxis("Horizontal");

    /// <summary>
    /// Devuelve el eje vertical heredado (MoveZ).
    /// </summary>
    public static float GetAxisVertical() => GetAxis("Vertical");

    /// <summary>
    /// Devuelve el estado del botón con el nombre dado. Si existe un eje
    /// configurable con ese nombre, consulta la máscara de bits Buttons;
    /// si no, cae en el switch heredado (jump/space/run/shift/camera).
    /// </summary>
    public static bool GetButton(string name)
    {
        if (string.IsNullOrEmpty(name))
            return false;

        if (AxisIndex().TryGetValue(name, out int idx))
        {
            return TryRead(out var data)
                && idx < 32
                && (data.Buttons & (1u << idx)) != 0;
        }

        if (!TryRead(out var legacy))
            return false;

        return name.ToLowerInvariant() switch
        {
            "jump" or "space" => legacy.Jump != 0,
            "run" or "shift" => legacy.Run != 0,
            "camera" => legacy.Camera != 0,
            _ => false,
        };
    }

    /// <summary>
    /// Devuelve true en el frame en que el botón del eje configurable con
    /// el nombre dado pasó a presionarse. Sin eje configurable, false.
    /// </summary>
    public static bool GetButtonDown(string name)
    {
        if (string.IsNullOrEmpty(name))
            return false;

        if (AxisIndex().TryGetValue(name, out int idx) && TryRead(out var data))
            return idx < 32 && (data.ButtonsDown & (1u << idx)) != 0;

        return false;
    }

    /// <summary>
    /// Devuelve true en el frame en que el botón del eje configurable con
    /// el nombre dado pasó a soltarse. Sin eje configurable, false.
    /// </summary>
    public static bool GetButtonUp(string name)
    {
        if (string.IsNullOrEmpty(name))
            return false;

        if (AxisIndex().TryGetValue(name, out int idx) && TryRead(out var data))
            return idx < 32 && (data.ButtonsUp & (1u << idx)) != 0;

        return false;
    }

    public static bool GetKey(string keyName)
    {
        // Unity acepta "mouse 0".."mouse 6" como nombre de tecla.
        if (TryMouseName(keyName, out int botonMouse))
            return GetMouseButton(botonMouse);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyName(keyName, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysHeld, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysHeld, i1));

        return GetLegacyKey(data, i0, i1);
    }

    public static bool GetKey(UnityEngine.KeyCode key)
    {
        if (key >= UnityEngine.KeyCode.Mouse0 && key <= UnityEngine.KeyCode.Mouse6)
            return GetMouseButton((int)key - (int)UnityEngine.KeyCode.Mouse0);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyCode(key, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysHeld, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysHeld, i1));

        return GetLegacyKey(data, i0, i1);
    }

    public static bool GetKeyDown(string keyName)
    {
        if (TryMouseName(keyName, out int botonMouse))
            return GetMouseButtonDown(botonMouse);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyName(keyName, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysDown, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysDown, i1));

        return FallbackNombreEdge(keyName, true);
    }

    public static bool GetKeyUp(string keyName)
    {
        if (TryMouseName(keyName, out int botonMouse))
            return GetMouseButtonUp(botonMouse);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyName(keyName, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysUp, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysUp, i1));

        return FallbackNombreEdge(keyName, false);
    }

    public static bool GetKeyDown(UnityEngine.KeyCode key)
    {
        if (key >= UnityEngine.KeyCode.Mouse0 && key <= UnityEngine.KeyCode.Mouse6)
            return GetMouseButtonDown((int)key - (int)UnityEngine.KeyCode.Mouse0);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyCode(key, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysDown, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysDown, i1));

        return FallbackKeyEdgeCode(key, true);
    }

    public static bool GetKeyUp(UnityEngine.KeyCode key)
    {
        if (key >= UnityEngine.KeyCode.Mouse0 && key <= UnityEngine.KeyCode.Mouse6)
            return GetMouseButtonUp((int)key - (int)UnityEngine.KeyCode.Mouse0);

        if (!TryRead(out var data))
            return false;

        if (!TryResolveKeyCode(key, out int i0, out int i1))
            return false;

        if (HasNativeKeyData(data))
            return GetMaskBit(data.KeysUp, i0)
                || (i1 >= 0 && GetMaskBit(data.KeysUp, i1));

        return FallbackKeyEdgeCode(key, false);
    }

    public static UnityEngine.Vector2 mousePosition
    {
        get
        {
            if (!TryRead(out var data))
                return default;
            return new UnityEngine.Vector2(data.MouseX, data.MouseY);
        }
    }

    public static UnityEngine.Vector2 mouseScrollDelta
    {
        get
        {
            if (!TryRead(out var data))
                return default;
            return new UnityEngine.Vector2(data.MouseScrollX, data.MouseScrollY);
        }
    }

    public static bool GetMouseButton(int button)
    {
        if (button < 0 || button > 2 || !TryRead(out var data))
            return false;

        if (HasNativeMouseData(data))
            return (data.MouseButtons & (1u << button)) != 0;

        return button == 0 && data.MouseLeftHeld != 0;
    }

    public static bool GetMouseButtonDown(int button)
    {
        if (button < 0 || button > 2 || !TryRead(out var data))
            return false;

        if (HasNativeMouseData(data))
            return (data.MouseButtonsDown & (1u << button)) != 0;

        return button == 0 && data.MouseLeftDown != 0;
    }

    public static bool GetMouseButtonUp(int button)
    {
        if (button < 0 || button > 2 || !TryRead(out var data))
            return false;

        if (HasNativeMouseData(data))
            return (data.MouseButtonsUp & (1u << button)) != 0;

        return button == 0 && data.MouseLeftUp != 0;
    }

    public static bool anyKey
    {
        get
        {
            if (!TryRead(out var data))
                return false;

            bool keys = HasNativeKeyData(data)
                ? MaskAny(data.KeysHeld)
                : LegacyAnyKey(data);

            bool mouse = HasNativeMouseData(data)
                ? (data.MouseButtons & 0x7u) != 0
                : data.MouseLeftHeld != 0;

            return keys || mouse;
        }
    }

    public static bool anyKeyDown
    {
        get
        {
            if (!TryRead(out var data))
                return false;

            if (HasNativeKeyData(data) || HasNativeMouseData(data))
            {
                return MaskAny(data.KeysDown)
                    || (data.MouseButtonsDown & 0x7u) != 0;
            }

            return FallbackAnyKeyDown(data);
        }
    }

    // --- Helpers de datos nativos ---

    private static bool HasNativeKeyData(in InputData data)
    {
        return MaskAny(data.KeysHeld)
            || MaskAny(data.KeysDown)
            || MaskAny(data.KeysUp);
    }

    private static bool HasNativeMouseData(in InputData data)
    {
        return data.MouseButtons != 0
            || data.MouseButtonsDown != 0
            || data.MouseButtonsUp != 0;
    }

    private static bool MaskAny(ulong[]? mask)
    {
        if (mask == null)
            return false;

        for (int i = 0; i < mask.Length && i < KeyWordCount; i++)
        {
            if (mask[i] != 0)
                return true;
        }
        return false;
    }

    private static bool GetMaskBit(ulong[]? mask, int index)
    {
        if (mask == null || index < 0 || index >= KeyBitCount)
            return false;

        int word = index >> 6;
        int bit = index & 63;
        if (word >= mask.Length)
            return false;

        return (mask[word] & (1UL << bit)) != 0;
    }

    private static bool TryGetMouseAxisFallback(string axisName, in InputData data, out float value)
    {
        if (string.Equals(axisName, "Mouse X", StringComparison.OrdinalIgnoreCase))
        {
            value = data.MouseDeltaX * MouseAxisSensitivity;
            return true;
        }

        if (string.Equals(axisName, "Mouse Y", StringComparison.OrdinalIgnoreCase))
        {
            value = -data.MouseDeltaY * MouseAxisSensitivity;
            return true;
        }

        if (string.Equals(axisName, "Mouse ScrollWheel", StringComparison.OrdinalIgnoreCase))
        {
            value = data.MouseScrollY * MouseAxisSensitivity;
            return true;
        }

        value = 0f;
        return false;
    }

    // --- Respaldo legacy para hosts sin máscaras nativas ---

    private static bool GetLegacyKey(in InputData data, int i0, int i1)
    {
        return LegacyKeyIndex(data, i0)
            || (i1 >= 0 && LegacyKeyIndex(data, i1));
    }

    private static bool LegacyKeyIndex(in InputData data, int index)
    {
        return index switch
        {
            0 => data.MoveX < -0.1f,   // A
            3 => data.MoveX > 0.1f,    // D
            18 => data.MoveZ < -0.1f,  // S
            22 => data.MoveZ > 0.1f,   // W
            21 => data.Camera != 0,    // V
            36 => data.Jump != 0,      // Space
            47 => data.MoveZ > 0.1f,   // Up
            48 => data.MoveZ < -0.1f,  // Down
            49 => data.MoveX < -0.1f,  // Left
            50 => data.MoveX > 0.1f,   // Right
            51 or 52 => data.Run != 0, // Shift
            _ => false,
        };
    }

    private static bool LegacyAnyKey(in InputData data)
    {
        return data.MoveX > 0.1f || data.MoveX < -0.1f
            || data.MoveZ > 0.1f || data.MoveZ < -0.1f
            || data.Jump != 0 || data.Run != 0 || data.Camera != 0;
    }

    private static bool FallbackNombreEdge(string keyName, bool down)
    {
        string cacheKey = NormalizeKeyName(keyName);
        int frame = UnityEngine.Time.frameCount;
        bool actual = GetKey(keyName);

        if (!_fallbackNombreFrame.TryGetValue(cacheKey, out int frameGuardado)
            || frameGuardado != frame)
        {
            bool anterior = _fallbackNombreEstado.TryGetValue(cacheKey, out bool prev) && prev;
            _fallbackNombreEstado[cacheKey] = actual;
            _fallbackNombreFrame[cacheKey] = frame;
            _fallbackNombreDown[cacheKey] = actual && !anterior;
            _fallbackNombreUp[cacheKey] = !actual && anterior;
        }

        _fallbackNombreDown.TryGetValue(cacheKey, out bool d);
        _fallbackNombreUp.TryGetValue(cacheKey, out bool u);
        return down ? d : u;
    }

    private static bool FallbackKeyEdgeCode(UnityEngine.KeyCode key, bool down)
    {
        int frame = UnityEngine.Time.frameCount;
        bool actual = GetKey(key);

        if (!_fallbackKeyFrame.TryGetValue(key, out int frameGuardado)
            || frameGuardado != frame)
        {
            bool anterior = _fallbackKeyEstado.TryGetValue(key, out bool prev) && prev;
            _fallbackKeyEstado[key] = actual;
            _fallbackKeyFrame[key] = frame;
            _fallbackKeyDown[key] = actual && !anterior;
            _fallbackKeyUp[key] = !actual && anterior;
        }

        _fallbackKeyDown.TryGetValue(key, out bool d);
        _fallbackKeyUp.TryGetValue(key, out bool u);
        return down ? d : u;
    }

    private static bool FallbackAnyKeyDown(in InputData data)
    {
        bool actual = LegacyAnyKey(data) || data.MouseLeftHeld != 0;
        int frame = UnityEngine.Time.frameCount;

        if (_fallbackAnyFrame != frame)
        {
            _fallbackAnyDown = actual && !_fallbackAnyEstado;
            _fallbackAnyEstado = actual;
            _fallbackAnyFrame = frame;
        }

        return _fallbackAnyDown;
    }

    // --- Resolución de nombres y KeyCode a índice de bit del contrato ---

    private static string NormalizeKeyName(string name)
    {
        var sb = new System.Text.StringBuilder(name.Length);
        for (int i = 0; i < name.Length; i++)
        {
            char c = name[i];
            if (c == ' ' || c == '_' || c == '-' || c == '\t')
                continue;
            sb.Append(char.ToLowerInvariant(c));
        }
        return sb.ToString();
    }

    private static bool TryMouseName(string name, out int button)
    {
        button = -1;
        if (string.IsNullOrEmpty(name))
            return false;
        string n = NormalizeKeyName(name);
        if (n.Length == 6 && n.StartsWith("mouse", System.StringComparison.Ordinal)
            && n[5] >= '0' && n[5] <= '6')
        {
            button = n[5] - '0';
            return true;
        }
        return false;
    }

    private static bool TryResolveKeyName(string name, out int first, out int second)
    {
        first = -1;
        second = -1;

        if (string.IsNullOrEmpty(name))
            return false;

        string n = NormalizeKeyName(name);
        if (n.Length == 0)
            return false;

        if (n.Length == 1)
        {
            char c = n[0];
            if (c >= 'a' && c <= 'z')
            {
                first = c - 'a';
                return true;
            }
            if (c >= '0' && c <= '9')
            {
                first = 26 + (c - '0');
                return true;
            }

            switch (c)
            {
                case ',': first = 69; return true;
                case '.': first = 70; return true;
                case '-': first = 71; return true;
                case '=': first = 72; return true;
                case ';': first = 73; return true;
                case '\'': first = 74; return true;
                case '[': first = 75; return true;
                case ']': first = 76; return true;
                case '\\': first = 77; return true;
                case '/': first = 78; return true;
                case '`': first = 79; return true;
            }
        }

        switch (n)
        {
            case "space": first = 36; return true;
            case "return":
            case "enter":
            case "keypadenter": first = 37; return true;
            case "escape":
            case "esc": first = 38; return true;
            case "tab": first = 39; return true;
            case "backspace": first = 40; return true;
            case "delete":
            case "del": first = 41; return true;
            case "insert":
            case "ins": first = 42; return true;
            case "home": first = 43; return true;
            case "end": first = 44; return true;
            case "pageup": first = 45; return true;
            case "pagedown": first = 46; return true;
            case "up":
            case "uparrow": first = 47; return true;
            case "down":
            case "downarrow": first = 48; return true;
            case "left":
            case "leftarrow": first = 49; return true;
            case "right":
            case "rightarrow": first = 50; return true;

            case "shiftleft":
            case "leftshift": first = 51; return true;
            case "shiftright":
            case "rightshift": first = 52; return true;
            case "ctrlleft":
            case "leftctrl":
            case "controlleft":
            case "leftcontrol": first = 53; return true;
            case "ctrlright":
            case "rightctrl":
            case "controlright":
            case "rightcontrol": first = 54; return true;
            case "altleft":
            case "leftalt": first = 55; return true;
            case "altright":
            case "rightalt": first = 56; return true;

            case "shift": first = 51; second = 52; return true;
            case "ctrl":
            case "control": first = 53; second = 54; return true;
            case "alt": first = 55; second = 56; return true;

            case "comma": first = 69; return true;
            case "period":
            case "dot": first = 70; return true;
            case "minus":
            case "hyphen": first = 71; return true;
            case "equals":
            case "equal": first = 72; return true;
            case "semicolon": first = 73; return true;
            case "apostrophe":
            case "quote":
            case "singlequote": first = 74; return true;
            case "lbracket":
            case "leftbracket": first = 75; return true;
            case "rbracket":
            case "rightbracket": first = 76; return true;
            case "backslash": first = 77; return true;
            case "slash":
            case "forwardslash": first = 78; return true;
            case "grave":
            case "backquote":
            case "backtick": first = 79; return true;
        }

        if (n.Length >= 2 && n[0] == 'f')
        {
            if (int.TryParse(n.Substring(1), NumberStyles.None,
                    CultureInfo.InvariantCulture, out int fn)
                && fn >= 1 && fn <= 12)
            {
                first = 57 + (fn - 1);
                return true;
            }
        }

        if (n.StartsWith("alpha", StringComparison.Ordinal) && n.Length == 6)
        {
            char d = n[5];
            if (d >= '0' && d <= '9')
            {
                first = 26 + (d - '0');
                return true;
            }
        }

        return false;
    }

    private static bool TryResolveKeyCode(UnityEngine.KeyCode key, out int first, out int second)
    {
        first = -1;
        second = -1;

        if (key >= UnityEngine.KeyCode.A && key <= UnityEngine.KeyCode.Z)
        {
            first = (int)key - (int)UnityEngine.KeyCode.A;
            return true;
        }

        if (key >= UnityEngine.KeyCode.Alpha0 && key <= UnityEngine.KeyCode.Alpha9)
        {
            first = 26 + ((int)key - (int)UnityEngine.KeyCode.Alpha0);
            return true;
        }

        if (key >= UnityEngine.KeyCode.F1 && key <= UnityEngine.KeyCode.F12)
        {
            first = 57 + ((int)key - (int)UnityEngine.KeyCode.F1);
            return true;
        }

        switch (key)
        {
            case UnityEngine.KeyCode.Space: first = 36; return true;
            case UnityEngine.KeyCode.Return:
            case UnityEngine.KeyCode.KeypadEnter: first = 37; return true;
            case UnityEngine.KeyCode.Escape: first = 38; return true;
            case UnityEngine.KeyCode.Tab: first = 39; return true;
            case UnityEngine.KeyCode.Backspace: first = 40; return true;
            case UnityEngine.KeyCode.Delete: first = 41; return true;
            case UnityEngine.KeyCode.Insert: first = 42; return true;
            case UnityEngine.KeyCode.Home: first = 43; return true;
            case UnityEngine.KeyCode.End: first = 44; return true;
            case UnityEngine.KeyCode.PageUp: first = 45; return true;
            case UnityEngine.KeyCode.PageDown: first = 46; return true;
            case UnityEngine.KeyCode.UpArrow: first = 47; return true;
            case UnityEngine.KeyCode.DownArrow: first = 48; return true;
            case UnityEngine.KeyCode.LeftArrow: first = 49; return true;
            case UnityEngine.KeyCode.RightArrow: first = 50; return true;
            case UnityEngine.KeyCode.LeftShift: first = 51; return true;
            case UnityEngine.KeyCode.RightShift: first = 52; return true;
            case UnityEngine.KeyCode.LeftControl: first = 53; return true;
            case UnityEngine.KeyCode.RightControl: first = 54; return true;
            case UnityEngine.KeyCode.LeftAlt: first = 55; return true;
            case UnityEngine.KeyCode.RightAlt: first = 56; return true;
            case UnityEngine.KeyCode.Comma: first = 69; return true;
            case UnityEngine.KeyCode.Period: first = 70; return true;
            case UnityEngine.KeyCode.Minus: first = 71; return true;
            case UnityEngine.KeyCode.Equals: first = 72; return true;
            case UnityEngine.KeyCode.Semicolon: first = 73; return true;
            case UnityEngine.KeyCode.Quote: first = 74; return true;
            case UnityEngine.KeyCode.LeftBracket: first = 75; return true;
            case UnityEngine.KeyCode.RightBracket: first = 76; return true;
            case UnityEngine.KeyCode.Backslash: first = 77; return true;
            case UnityEngine.KeyCode.Slash: first = 78; return true;
            case UnityEngine.KeyCode.BackQuote: first = 79; return true;
            default: return false;
        }
    }
}
