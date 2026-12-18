using System;
using GlassEngine.Core;
using UnityEngine.EventSystems;

namespace UnityEngine.UI
{
    // Controles UI con respaldo nativo real (antes duplicados planos
    // en UnityEngine, paquete 3 de hubs): en Unity estos tipos solo
    // existen en UnityEngine.UI. La implementación es la que ya
    // hablaba con el puente nativo de controles.

    /// <summary>Imagen cruda del Canvas (RawImage, paquete 1 de controles):
    /// muestra una textura de assets/ con tinte multiplicativo, recortada
    /// por un rect UV normalizado (x, y, w, h). Sin preserveAspect.</summary>
    public class RawImage : MaskableGraphic
    {
        private Texture? _texture;
        private Color _color = Color.white;
        private Rect _uvRect = new(0f, 0f, 1f, 1f);
    
        public RawImage() { }
    
        public Texture? texture
        {
            get => _texture;
            set
            {
                _texture = value;
                RuntimeBridge.UiSetRawImageTexture(EntityId, value?.name ?? "");
            }
        }
    
        public new Color color
        {
            get => _color;
            set
            {
                _color = value;
                RuntimeBridge.UiSetRawImageColor(EntityId, value.r, value.g, value.b, value.a);
            }
        }
    
        /// <summary>Rect UV normalizado, como en Unity (Rect).</summary>
        public Rect uvRect
        {
            get => _uvRect;
            set
            {
                _uvRect = value;
                RuntimeBridge.UiSetRawImageUvRect(
                    EntityId, value.x, value.y, value.width, value.height);
            }
        }
    }

    /// <summary>
    /// Campo de entrada de texto (InputField finos, paquete 6): tipo de
    /// contenido y límite de caracteres. Sin V6 el tipo y el límite se
    /// aplican al fijar el valor; el tecleo en vivo llega en V6.
    /// </summary>
    public class InputField : Selectable
    {
        private string _text = "";
        private Graphic? _placeholder;
        private float _fontSize = 18f;
        private Color _color = Color.white;
        private ContentType _contentType = ContentType.Standard;
        private int _characterLimit = 0;
    
        public InputField() { }
    
        public string text
        {
            get => _text;
            set
            {
                _text = value;
                RuntimeBridge.UiSetInputText(EntityId, value);
            }
        }
    
        public Graphic? placeholder
        {
            get => _placeholder;
            set
            {
                _placeholder = value;
                RuntimeBridge.UiSetInputPlaceholder(EntityId,
                    (value as Text)?.text ?? "");
            }
        }
    
        public float fontSize
        {
            get => _fontSize;
            set
            {
                _fontSize = value;
                RuntimeBridge.UiSetInputFontSize(EntityId, value);
            }
        }
    
        public Color color
        {
            get => _color;
            set
            {
                _color = value;
                RuntimeBridge.UiSetInputColor(EntityId, value.r, value.g, value.b, value.a);
            }
        }
    
        public enum ContentType
        {
            Standard, Autocorrected, IntegerNumber, DecimalNumber,
            Alphanumeric, Name, EmailAddress, Password, Pin, Custom
        }

        public ContentType contentType
        {
            get => _contentType;
            set
            {
                _contentType = value;
                RuntimeBridge.UiSetInputContentType(EntityId, value.ToString());
            }
        }
    
        public int characterLimit
        {
            get => _characterLimit;
            set
            {
                _characterLimit = value;
                RuntimeBridge.UiSetInputCharacterLimit(EntityId, value);
            }
        }

        // Superficie serializada de Unity (m_TextComponent, m_Placeholder,
        // m_CaretColor...): sin estas propiedades el aplicador de campos
        // ignoraba 27 valores reales por InputField importado.
        public enum LineType { SingleLine, MultiLineSubmit, MultiLineNewline }
        public enum InputType { Standard, AutoCorrect, Password, Pin }
        public enum CharacterValidation { None, Integer, Decimal, Alphanumeric, Name, EmailAddress }
        public Text? textComponent { get; set; }
        public Color caretColor { get; set; } = Color.white;
        public bool customCaretColor { get; set; }
        public Color selectionColor { get; set; } = new Color(0.65882355f, 0.80784315f, 1f, 0.7529412f);
        public float caretBlinkRate { get; set; } = 0.85f;
        public int caretWidth { get; set; } = 1;
        public bool readOnly { get; set; }
        public bool shouldActivateOnSelect { get; set; } = true;
        public bool hideMobileInput { get; set; }
        public char asteriskChar { get; set; } = '*';
        public LineType lineType { get; set; }
        public InputType inputType { get; set; }
        public CharacterValidation characterValidation { get; set; }
        public TouchScreenKeyboardType keyboardType { get; set; }

        /// <summary>Evento al terminar la edición, como en Unity.</summary>
        public UnityEngine.Events.UnityEvent<string> onEndEdit { get; } = new();

        /// <summary>Evento al cambiar el valor, como en Unity.</summary>
        public UnityEngine.Events.UnityEvent<string> onValueChanged { get; } = new();

        /// <summary>Si el campo está enfocado (respaldo local).</summary>
        public bool isFocused { get; private set; }

        /// <summary>Activa el campo para teclear, como en Unity.</summary>
        public void ActivateInputField() => isFocused = true;

        /// <summary>Desactiva el campo, como en Unity.</summary>
        public void DeactivateInputField()
        {
            if (isFocused) onEndEdit.Invoke(_text);
            isFocused = false;
        }
    }

    /// <summary>
    /// Vista con desplazamiento de Unity (Controles UI 13, deuda M6):
    /// desplaza un contenido mayor que su viewport (rueda, arrastre,
    /// inercia y muelle), con Scrollbars enlazadas opcionales. Como
    /// Shadow/Outline/Mask, es un componente que se añade desde el
    /// Inspector, no un preset. El viewport no recorta solo: necesita
    /// un RectMask2D.
    /// </summary>
    public class ScrollRect : Selectable
    {
        [SerializeField] private bool m_Horizontal = true;
        [SerializeField] private bool m_Vertical = true;
        [SerializeField] private MovementType m_MovementType = MovementType.Elastic;
        [SerializeField] private float m_Elasticity = 0.1f;
        [SerializeField] private bool m_Inertia = true;
        [SerializeField] private float m_DecelerationRate = 0.135f;
        [SerializeField] private float m_ScrollSensitivity = 1.0f;
        [SerializeField] private RectTransform? m_Viewport;
        [SerializeField] private Scrollbar? m_HorizontalScrollbar;
        [SerializeField] private Scrollbar? m_VerticalScrollbar;

        /// <summary>Tipo de movimiento, como en Unity.</summary>
        public enum MovementType { Unrestricted, Elastic, Clamped }

        /// <summary>Viewport del ScrollRect, como en Unity.</summary>
        public RectTransform? viewport { get => m_Viewport; set => m_Viewport = value; }
        /// <summary>Scrollbar horizontal, como en Unity.</summary>
        public Scrollbar? horizontalScrollbar { get => m_HorizontalScrollbar; set => m_HorizontalScrollbar = value; }
        /// <summary>Scrollbar vertical, como en Unity.</summary>
        public Scrollbar? verticalScrollbar { get => m_VerticalScrollbar; set => m_VerticalScrollbar = value; }
        private ulong _content = 0;
        private ulong _horizontalScrollbarId = 0;
        private ulong _verticalScrollbarId = 0;
        private Vector2 _normalizedPosition = new(0f, 1f);
    
        /// <summary>Visibilidad de scrollbars, como en Unity.</summary>
        public enum ScrollbarVisibility { Permanent, AutoHide, AutoHideAndExpandViewport }
        public ScrollbarVisibility horizontalScrollbarVisibility { get; set; }
        public ScrollbarVisibility verticalScrollbarVisibility { get; set; }
        public float horizontalScrollbarSpacing { get; set; }
        public float verticalScrollbarSpacing { get; set; }
        public UnityEngine.Events.UnityEvent<Vector2> onValueChanged { get; } = new();

        public ScrollRect() { }
    
        public bool horizontal
        {
            get => m_Horizontal;
            set
            {
                m_Horizontal = value;
                RuntimeBridge.UiSetScrollRectHorizontal(EntityId, value);
            }
        }
    
        public bool vertical
        {
            get => m_Vertical;
            set
            {
                m_Vertical = value;
                RuntimeBridge.UiSetScrollRectVertical(EntityId, value);
            }
        }
    
        public string movement_type
        {
            get => m_MovementType.ToString();
            set
            {
                if (System.Enum.TryParse(value, out MovementType tipo)) m_MovementType = tipo;
                RuntimeBridge.UiSetScrollRectMovementType(EntityId, value);
            }
        }

        /// <summary>Tipo de movimiento, como en Unity.</summary>
        public MovementType movementType
        {
            get => m_MovementType;
            set { m_MovementType = value; RuntimeBridge.UiSetScrollRectMovementType(EntityId, value.ToString()); }
        }
    
        public float elasticity
        {
            get => m_Elasticity;
            set
            {
                m_Elasticity = value;
                RuntimeBridge.UiSetScrollRectElasticity(EntityId, value);
            }
        }
    
        public bool inertia
        {
            get => m_Inertia;
            set
            {
                m_Inertia = value;
                RuntimeBridge.UiSetScrollRectInertia(EntityId, value);
            }
        }
    
        public float deceleration_rate
        {
            get => m_DecelerationRate;
            set
            {
                m_DecelerationRate = value;
                RuntimeBridge.UiSetScrollRectDecelerationRate(EntityId, value);
            }
        }
    
        public float scroll_sensitivity
        {
            get => m_ScrollSensitivity;
            set
            {
                m_ScrollSensitivity = value;
                RuntimeBridge.UiSetScrollRectScrollSensitivity(EntityId, value);
            }
        }
    
        public ulong content_id
        {
            get => _content;
            set
            {
                _content = value;
                RuntimeBridge.UiSetScrollRectContent(EntityId, value);
            }
        }
    
        public ulong horizontal_scrollbar
        {
            get => _horizontalScrollbarId;
            set
            {
                _horizontalScrollbarId = value;
                RuntimeBridge.UiSetScrollRectHorizontalScrollbar(EntityId, value);
            }
        }
    
        public ulong vertical_scrollbar
        {
            get => _verticalScrollbarId;
            set
            {
                _verticalScrollbarId = value;
                RuntimeBridge.UiSetScrollRectVerticalScrollbar(EntityId, value);
            }
        }
    
        public Vector2 normalized_position
        {
            get => _normalizedPosition;
            set
            {
                _normalizedPosition = value;
                RuntimeBridge.UiSetScrollRectNormalizedPosition(EntityId, value.x, value.y);
            }
        }

        /// <summary>Contenido desplazable, como en Unity.</summary>
        public RectTransform? content
        {
            get => m_Content;
            set
            {
                m_Content = value;
                content_id = value?.gameObject?.EntityId ?? 0;
            }
        }

        [SerializeField] private RectTransform? m_Content;

        /// <summary>Posición normalizada, como en Unity.</summary>
        public Vector2 normalizedPosition
        {
            get => normalized_position;
            set => normalized_position = value;
        }

        /// <summary>Posición horizontal normalizada (0-1).</summary>
        public float horizontalNormalizedPosition
        {
            get => _normalizedPosition.x;
            set => normalized_position = new Vector2(value, _normalizedPosition.y);
        }

        /// <summary>Posición vertical normalizada (0-1).</summary>
        public float verticalNormalizedPosition
        {
            get => _normalizedPosition.y;
            set => normalized_position = new Vector2(_normalizedPosition.x, value);
        }
    }

    /// <summary>Máscara uGUI de Unity: recorta hijos con el alfa de su
    /// Graphic. En Unity es UnityEngine.UI.Mask : UIBehaviour.</summary>
    public class Mask : UIBehaviour
    {
        [SerializeField] private bool m_ShowMaskGraphic = true;
        public bool showMaskGraphic
        {
            get => m_ShowMaskGraphic;
            set { m_ShowMaskGraphic = value; RuntimeBridge.UiSetMaskShowMaskGraphic(EntityId, value); }
        }
    }
}

namespace UnityEngine
{
    /// <summary>Tipo de teclado táctil, como en Unity.</summary>
    public enum TouchScreenKeyboardType
    {
        Default, ASCIICapable, NumbersAndPunctuation, URL,
        NumberPad, PhonePad, NamePhonePad, EmailAddress,
        NintendoNetworkAccount, Social, Search, DecimalPad, OneTimeCode
    }
}
