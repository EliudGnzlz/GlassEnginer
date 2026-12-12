using System;
using GlassEngine.Core;

namespace UnityEngine.UI
{
    // Controles UI con respaldo nativo real (antes duplicados planos
    // en UnityEngine, paquete 3 de hubs): en Unity estos tipos solo
    // existen en UnityEngine.UI. La implementación es la que ya
    // hablaba con el puente nativo de controles.

    /// <summary>Imagen cruda del Canvas (RawImage, paquete 1 de controles):
    /// muestra una textura de assets/ con tinte multiplicativo, recortada
    /// por un rect UV normalizado (x, y, w, h). Sin preserveAspect.</summary>
    public class RawImage : Component
    {
        private Texture? _texture;
        private Color _color = Color.white;
        private Vector4 _uvRect = new(0f, 0f, 1f, 1f);
    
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
    
        public Color color
        {
            get => _color;
            set
            {
                _color = value;
                RuntimeBridge.UiSetRawImageColor(EntityId, value.r, value.g, value.b, value.a);
            }
        }
    
        public Vector4 uvRect
        {
            get => _uvRect;
            set
            {
                _uvRect = value;
                RuntimeBridge.UiSetRawImageUvRect(EntityId, value.x, value.y, value.z, value.w);
            }
        }
    }

    /// <summary>
    /// Campo de entrada de texto (InputField finos, paquete 6): tipo de
    /// contenido y límite de caracteres. Sin V6 el tipo y el límite se
    /// aplican al fijar el valor; el tecleo en vivo llega en V6.
    /// </summary>
    public class InputField : Component
    {
        private string _text = "";
        private string _placeholder = "Escribe aquí...";
        private float _fontSize = 18f;
        private Color _color = Color.white;
        private string _contentType = "Standard";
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
    
        public string placeholder
        {
            get => _placeholder;
            set
            {
                _placeholder = value;
                RuntimeBridge.UiSetInputPlaceholder(EntityId, value);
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
    
        public string contentType
        {
            get => _contentType;
            set
            {
                _contentType = value;
                RuntimeBridge.UiSetInputContentType(EntityId, value);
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
    public class ScrollRect : Component
    {
        private bool _horizontal = true;
        private bool _vertical = true;
        private string _movementType = "Elastic";
        private float _elasticity = 0.1f;
        private bool _inertia = true;
        private float _decelerationRate = 0.135f;
        private float _scrollSensitivity = 1.0f;
        private ulong _content = 0;
        private ulong _horizontalScrollbar = 0;
        private ulong _verticalScrollbar = 0;
        private Vector2 _normalizedPosition = new(0f, 1f);
    
        public ScrollRect() { }
    
        public bool horizontal
        {
            get => _horizontal;
            set
            {
                _horizontal = value;
                RuntimeBridge.UiSetScrollRectHorizontal(EntityId, value);
            }
        }
    
        public bool vertical
        {
            get => _vertical;
            set
            {
                _vertical = value;
                RuntimeBridge.UiSetScrollRectVertical(EntityId, value);
            }
        }
    
        public string movement_type
        {
            get => _movementType;
            set
            {
                _movementType = value;
                RuntimeBridge.UiSetScrollRectMovementType(EntityId, value);
            }
        }
    
        public float elasticity
        {
            get => _elasticity;
            set
            {
                _elasticity = value;
                RuntimeBridge.UiSetScrollRectElasticity(EntityId, value);
            }
        }
    
        public bool inertia
        {
            get => _inertia;
            set
            {
                _inertia = value;
                RuntimeBridge.UiSetScrollRectInertia(EntityId, value);
            }
        }
    
        public float deceleration_rate
        {
            get => _decelerationRate;
            set
            {
                _decelerationRate = value;
                RuntimeBridge.UiSetScrollRectDecelerationRate(EntityId, value);
            }
        }
    
        public float scroll_sensitivity
        {
            get => _scrollSensitivity;
            set
            {
                _scrollSensitivity = value;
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
            get => _horizontalScrollbar;
            set
            {
                _horizontalScrollbar = value;
                RuntimeBridge.UiSetScrollRectHorizontalScrollbar(EntityId, value);
            }
        }
    
        public ulong vertical_scrollbar
        {
            get => _verticalScrollbar;
            set
            {
                _verticalScrollbar = value;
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
            get => _contentRect;
            set
            {
                _contentRect = value;
                content_id = value?.gameObject?.EntityId ?? 0;
            }
        }

        private RectTransform? _contentRect;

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
}
