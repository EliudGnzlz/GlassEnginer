// ====
// Fachada de UI de GlassEnginer.
// Este archivo agrupa los tipos de UnityEngine relacionados con la generación de texto
// y los componentes base de UnityEngine.UI (Graphic, Selectable, InputField, etc.).
// Es una pieza de estado/datos: guarda valores y expone la API de Unity sin puentes nativos.
// ====

using UnityEngine.Events;
using UnityEngine.EventSystems;

namespace UnityEngine
{
    public struct UILineInfo
    {
        public int startCharIdx;
        public int endCharIdx;
        public int height;
        public float topY;
        public float leading;
    }

    public struct UICharInfo
    {
        public Vector2 cursorPos;
        public float charWidth;
        public int index;
    }

    public enum FontStyle
    {
        Normal,
        Bold,
        Italic,
        BoldAndItalic
    }

    public enum TextAnchor
    {
        UpperLeft,
        UpperCenter,
        UpperRight,
        MiddleLeft,
        MiddleCenter,
        MiddleRight,
        LowerLeft,
        LowerCenter,
        LowerRight
    }

    public enum HorizontalWrapMode
    {
        Wrap,
        Overflow
    }

    public enum VerticalWrapMode
    {
        Truncate,
        Overflow
    }

    public class Font : Object
    {
        public Font()
        {
        }

        public Font(string name)
        {
            this.name = name;
        }

        /// <summary>Callback de reconstrucción de textura (respaldo v1).</summary>
        public static System.Action<Font>? textureRebuildCallback;

        /// <summary>Si la fuente es dinámica (respaldo v1).</summary>
        public bool dynamic => true;

        /// <summary>Tamaño de fuente (respaldo local).</summary>
        public int fontSize { get; set; }

        /// <summary>Material de la fuente (respaldo v1).</summary>
        public Material? material { get; set; }

        /// <summary>Si la fuente tiene el carácter, como en Unity.</summary>
        public bool HasCharacter(char c) => true;

        /// <summary>Pide caracteres a la textura (respaldo v1).</summary>
        public void RequestCharactersInTexture(string characters, int size = 0,
            FontStyle style = FontStyle.Normal)
        {
        }

        /// <summary>Info de un carácter (respaldo v1: avance estimado).</summary>
        public bool GetCharacterInfo(char ch, out CharacterInfo info, int size = 0,
            FontStyle style = FontStyle.Normal)
        {
            info = new CharacterInfo { index = ch, advance = (size > 0 ? size : 14) / 2 };
            return true;
        }
    }

    /// <summary>Info de carácter de fuente (respaldo v1).</summary>
    public struct CharacterInfo
    {
        public int index;
        public int advance;
        public int glyphWidth;
        public int glyphHeight;
        public int bearing;
        public int minX;
        public int maxX;
        public int minY;
        public int maxY;
    }

    public struct TextGenerationSettings
    {
        public Font font;
        public Color color;
        public int fontSize;
        public float lineSpacing;
        public bool richText;
        public float scaleFactor;
        public FontStyle fontStyle;
        public TextAnchor textAnchor;
        public bool alignByGeometry;
        public HorizontalWrapMode horizontalOverflow;
        public VerticalWrapMode verticalOverflow;
        public bool generateOutOfBounds;
        public Vector2 generationExtents;
        public TextAnchor pivot;
        public bool updateBounds;
    }

    public class TextGenerator
    {
        private UILineInfo[] _lines = new UILineInfo[0];
        private UICharInfo[] _characters = new UICharInfo[0];
        private int _lineCount;
        private int _characterCount;
        private int _characterCountVisible;
        private int _fontSizeUsedForBestFit;
        private string _text = string.Empty;

        public System.Collections.Generic.IList<UILineInfo> lines => _lines;

        public UICharInfo[] characters => _characters;

        public int lineCount => _lineCount;

        public int characterCount => _characterCount;

        public int characterCountVisible => _characterCountVisible;

        public int fontSizeUsedForBestFit => _fontSizeUsedForBestFit;

        public int vertexCount => _characters.Length * 4;

        public float cachedPixelsPerUnit => 1f;

        public bool Populate(string str, TextGenerationSettings settings)
        {
            if (str == null)
            {
                str = string.Empty;
            }

            _text = str;

            float charWidth = settings.fontSize * 0.5f;
            _characters = new UICharInfo[str.Length];

            float x = 0f;
            for (int i = 0; i < str.Length; i++)
            {
                _characters[i].index = i;
                _characters[i].charWidth = charWidth;
                _characters[i].cursorPos = new Vector2(x, 0f);
                x += charWidth;
            }

            _lines = new UILineInfo[1];
            _lines[0].startCharIdx = 0;
            _lines[0].endCharIdx = str.Length;
            _lines[0].height = settings.fontSize;
            _lines[0].topY = 0f;
            _lines[0].leading = 0f;

            _lineCount = 1;
            _characterCount = str.Length;
            _characterCountVisible = str.Length;
            _fontSizeUsedForBestFit = settings.fontSize;

            return true;
        }

        /// <summary>Ancho preferido estimado, como en Unity.</summary>
        /// <summary>Extents del rectángulo generado, como en Unity.</summary>
        public Rect rectExtents { get; set; }

        public float GetPreferredWidth(string str, TextGenerationSettings settings) =>
            (str?.Length ?? 0) * settings.fontSize * 0.5f;

        /// <summary>Alto preferido estimado, como en Unity.</summary>
        public float GetPreferredHeight(string str, TextGenerationSettings settings) =>
            settings.fontSize;

        /// <summary>Caracteres como array, como en Unity.</summary>
        public UICharInfo[] GetCharactersArray() => _characters;

        /// <summary>Líneas como array, como en Unity.</summary>
        public UILineInfo[] GetLinesArray() => _lines;

        /// <summary>Vértices como array (respaldo v1: vacío).</summary>
        public UnityEngine.UI.UIVertex[] GetVerticesArray() =>
            new UnityEngine.UI.UIVertex[0];

        /// <summary>Vértices generados (respaldo v1: vacío).</summary>
        public System.Collections.Generic.List<UnityEngine.UI.UIVertex> verts =>
            new System.Collections.Generic.List<UnityEngine.UI.UIVertex>();

        public void Invalidate()
        {
            _text = string.Empty;
            _lines = new UILineInfo[0];
            _characters = new UICharInfo[0];
            _lineCount = 0;
            _characterCount = 0;
            _characterCountVisible = 0;
            _fontSizeUsedForBestFit = 0;
        }
    }
}

namespace UnityEngine.UI
{
    public enum CanvasUpdate
    {
        Prelayout = 0,
        Layout = 1,
        PostLayout = 2,
        PreRender = 3,
        LatePreRender = 4,
        MaxUpdateValue = 5
    }

    public abstract class Graphic : UIBehaviour, ICanvasElement
    {
        // Registro vivo de gráficos para GraphicRaycaster (hit-test
        // real). Enlazada con nodo por gráfico: OnEnable/OnDisable
        // de miles de elementos de canvas son O(1), no el O(n) de
        // List.Contains/Remove que dejaba Play/Stop en O(n²).
        internal static readonly System.Collections.Generic.LinkedList<Graphic> Registro =
            new System.Collections.Generic.LinkedList<Graphic>();

        private System.Collections.Generic.LinkedListNode<Graphic>? _nodoRegistro;

        protected override void OnEnable()
        {
            if (_nodoRegistro is null)
                _nodoRegistro = Registro.AddLast(this);
        }

        protected override void OnDisable()
        {
            if (_nodoRegistro is not null && _nodoRegistro.List is not null)
                Registro.Remove(_nodoRegistro);
            _nodoRegistro = null;
        }

        // El material gráfico por defecto lo proporciona el motor.
        public static Material defaultGraphicMaterial => null;

        protected Material m_Material;

        public virtual Material material
        {
            get => m_Material;
            set => m_Material = value;
        }

        private Color _color = Color.white;

        public virtual Color color
        {
            get => _color;
            set => _color = value;
        }

        public bool raycastTarget { get; set; } = true;

        /// <summary>Evento de culling del Graphic, como en Unity (m_OnCullStateChanged).</summary>
        public UnityEngine.Events.UnityEvent<bool> onCullStateChanged { get; } =
            new UnityEngine.Events.UnityEvent<bool>();

        /// <summary>Ajusta un punto a píxel, como en Unity.</summary>
        public virtual Vector2 PixelAdjustPoint(Vector2 point) => point;

        public Vector4 raycastPadding { get; set; }

        public virtual int depth => -1;

        public RectTransform rectTransform => transform as RectTransform;

        // El Canvas se resuelve mediante el despachador de eventos en una pieza posterior.
        public Canvas canvas => null;

        public virtual Texture mainTexture => null;

        private UnityAction m_OnDirtyLayoutCallback;
        private UnityAction m_OnDirtyVerticesCallback;
        private UnityAction m_OnDirtyMaterialCallback;

        public void SetVerticesDirty()
        {
            CanvasUpdateRegistry.instance.RegistrarSucio(this);
        }

        /// <summary>Sube la malla al pase UI nativo para pintarla.</summary>
        private void SubirMallaNativa(VertexHelper vh)
        {
            ulong entityId = gameObject != null ? gameObject.EntityId : 0;
            if (entityId == 0) return;
            var verts = new GlassEngine.Core.Interop.UiMeshVertexFfi[vh.VerticesCompletos.Count];
            for (int i = 0; i < verts.Length; i++)
            {
                var v = vh.VerticesCompletos[i];
                verts[i] = new GlassEngine.Core.Interop.UiMeshVertexFfi
                {
                    X = v.position.x, Y = v.position.y,
                    R = v.color.r, G = v.color.g, B = v.color.b, A = v.color.a,
                    U = v.uv0.x, V = v.uv0.y,
                };
            }
            var idx = new uint[vh.IndicesCompletos.Count];
            for (int i = 0; i < idx.Length; i++) idx[i] = (uint)vh.IndicesCompletos[i];
            GlassEngine.Core.RuntimeBridge.UiSetCustomMesh(entityId, verts, idx, "");
        }

        public void SetMaterialDirty()
        {
        }

        public void SetLayoutDirty()
        {
        }

        public void SetRaycastDirty()
        {
        }

        public void RegisterDirtyLayoutCallback(UnityAction action)
        {
            m_OnDirtyLayoutCallback += action;
        }

        public void RegisterDirtyVerticesCallback(UnityAction action)
        {
            m_OnDirtyVerticesCallback += action;
        }

        public void RegisterDirtyMaterialCallback(UnityAction action)
        {
            m_OnDirtyMaterialCallback += action;
        }

        public void UnregisterDirtyLayoutCallback(UnityAction action)
        {
            m_OnDirtyLayoutCallback -= action;
        }

        public void UnregisterDirtyVerticesCallback(UnityAction action)
        {
            m_OnDirtyVerticesCallback -= action;
        }

        public void UnregisterDirtyMaterialCallback(UnityAction action)
        {
            m_OnDirtyMaterialCallback -= action;
        }

        public virtual void Rebuild(CanvasUpdate update)
        {
            if (update == CanvasUpdate.PreRender)
            {
                var vh = new VertexHelper();
                OnPopulateMesh(vh);
                var mesh = new Mesh();
                vh.FillMesh(mesh);
                canvasRenderer.SetMesh(mesh);
                SubirMallaNativa(vh);
            }
        }

        public virtual void SetNativeSize()
        {
        }

        private CanvasRenderer? _canvasRenderer;

        /// <summary>Renderer del Canvas de este elemento.</summary>
        public CanvasRenderer canvasRenderer =>
            _canvasRenderer ??= GetComponent<CanvasRenderer>() ?? gameObject.AddComponent<CanvasRenderer>();

        /// <summary>Material con el que se dibuja (respaldo: el material).</summary>
        public virtual Material materialForRendering => material;

        /// <summary>
        /// Gancho de malla personalizada, como en Unity: rellena el
        /// VertexHelper y Rebuild lo vuelca a un Mesh que guarda el
        /// CanvasRenderer. Divergencia declarada: el render UI
        /// nativo aún no pinta esa malla (paso de render pendiente).
        /// </summary>
        protected virtual void OnPopulateMesh(VertexHelper vh)
        {
        }

        /// <summary>Marca todo sucio: vértices, material y layout.</summary>
        public virtual void SetAllDirty()
        {
            SetVerticesDirty();
            SetMaterialDirty();
            SetLayoutDirty();
        }

        /// <summary>Fundido de color (respaldo v1: aplica el destino).</summary>
        public virtual void CrossFadeColor(Color targetColor, float duration,
            bool ignoreTimeScale, bool useAlpha)
        {
            color = useAlpha ? targetColor
                : new Color(targetColor.r, targetColor.g, targetColor.b, color.a);
        }

        /// <summary>Fundido de alfa (respaldo v1: aplica el destino).</summary>
        public virtual void CrossFadeAlpha(float alpha, float duration, bool ignoreTimeScale)
        {
            var c = color;
            c.a = alpha;
            color = c;
        }

        /// <summary>ICanvasElement: layout completado.</summary>
        public virtual void LayoutComplete()
        {
        }

        /// <summary>ICanvasElement: actualización gráfica completada.</summary>
        public virtual void GraphicUpdateComplete()
        {
        }

        /// <summary>ICanvasElement: si el elemento está destruido.</summary>
        public virtual bool IsDestroyed() => this == null;

        /// <summary>La jerarquía del Canvas cambió (gancho).</summary>
        protected virtual void OnCanvasHierarchyChanged()
        {
        }
    }

    public abstract class MaskableGraphic : Graphic
    {
        public bool maskable { get; set; } = true;
    }

    public struct ColorBlock
    {
        public Color normalColor;
        public Color highlightedColor;
        public Color pressedColor;
        public Color selectedColor;
        public Color disabledColor;
        public float colorMultiplier;
        public float fadeDuration;

        public static ColorBlock defaultColorBlock => new ColorBlock
        {
            normalColor = Color.white,
            highlightedColor = new Color(245f / 255f, 245f / 255f, 245f / 255f, 1f),
            pressedColor = new Color(200f / 255f, 200f / 255f, 200f / 255f, 1f),
            selectedColor = new Color(245f / 255f, 245f / 255f, 245f / 255f, 1f),
            disabledColor = new Color(200f / 255f, 200f / 255f, 200f / 255f, 128f / 255f),
            colorMultiplier = 1f,
            fadeDuration = 0.1f
        };
    }

    public struct SpriteState
    {
        public Sprite highlightedSprite;
        public Sprite pressedSprite;
        public Sprite selectedSprite;
        public Sprite disabledSprite;
    }

    /// <summary>Disparadores de animación de Selectable (Unity).</summary>
    [System.Serializable]
    public class AnimationTriggers
    {
        public string normalTrigger { get; set; } = "Normal";
        public string highlightedTrigger { get; set; } = "Highlighted";
        public string pressedTrigger { get; set; } = "Pressed";
        public string selectedTrigger { get; set; } = "Selected";
        public string disabledTrigger { get; set; } = "Disabled";
    }

    public struct Navigation
    {
        public enum Mode
        {
            None,
            Horizontal,
            Vertical,
            Automatic,
            Explicit
        }

        public Mode mode;
        public bool wrapAround;
        public Selectable selectOnUp;
        public Selectable selectOnDown;
        public Selectable selectOnLeft;
        public Selectable selectOnRight;

        public static Navigation defaultNavigation => new Navigation
        {
            mode = Mode.Automatic
        };
    }

    public abstract class Selectable : UIBehaviour,
        ISelectHandler,
        IDeselectHandler,
        IMoveHandler,
        IPointerEnterHandler,
        IPointerExitHandler,
        IPointerDownHandler,
        IPointerUpHandler,
        IPointerClickHandler,
        ISubmitHandler,
        ICancelHandler
    {
        public enum Transition
        {
            None,
            ColorTint,
            SpriteSwap,
            Animation
        }

        /// <summary>Estado de selección del control (valores de Unity).</summary>
        public enum SelectionState
        {
            Normal = 0,
            Highlighted = 1,
            Pressed = 2,
            Selected = 3,
            Disabled = 4,
        }

        private Navigation _navigation = Navigation.defaultNavigation;
        private Transition _transition = Transition.ColorTint;
        private ColorBlock _colors = ColorBlock.defaultColorBlock;
        private SpriteState _spriteState;
        private bool _interactable = true;
        private Graphic _targetGraphic;

        public Navigation navigation
        {
            get => _navigation;
            set => _navigation = value;
        }

        public Transition transition
        {
            get => _transition;
            set => _transition = value;
        }

        public ColorBlock colors
        {
            get => _colors;
            set => _colors = value;
        }

        public SpriteState spriteState
        {
            get => _spriteState;
            set => _spriteState = value;
        }

        public bool interactable
        {
            get => _interactable;
            set => _interactable = value;
        }

        public Graphic targetGraphic
        {
            get => _targetGraphic;
            set => _targetGraphic = value;
        }

        private AnimationTriggers _animationTriggers = new AnimationTriggers();

        /// <summary>Disparadores de animación, como en Unity.</summary>
        public AnimationTriggers animationTriggers
        {
            get => _animationTriggers;
            set => _animationTriggers = value;
        }

        /// <summary>Imagen objetivo si es Image, como en Unity.</summary>
        public Image? image => _targetGraphic as Image;

        // Semántica Unity: solo es interactuable si además está activo
        // y habilitado (IsActive de UIBehaviour). Los CanvasGroup padres
        // aún no se consultan; queda declarado.
        public bool IsInteractable() => IsActive() && _interactable;

        public Selectable FindSelectableOnUp() => _navigation.selectOnUp;

        public Selectable FindSelectableOnDown() => _navigation.selectOnDown;

        public Selectable FindSelectableOnLeft() => _navigation.selectOnLeft;

        public Selectable FindSelectableOnRight() => _navigation.selectOnRight;

        public virtual void OnSelect(BaseEventData eventData)
        {
        }

        public virtual void OnDeselect(BaseEventData eventData)
        {
        }

        public virtual void OnMove(AxisEventData eventData)
        {
        }

        public virtual void OnPointerEnter(PointerEventData eventData)
        {
        }

        public virtual void OnPointerExit(PointerEventData eventData)
        {
        }

        public virtual void OnPointerDown(PointerEventData eventData)
        {
        }

        public virtual void OnPointerUp(PointerEventData eventData)
        {
        }

        public virtual void OnPointerClick(PointerEventData eventData)
        {
        }

        public virtual void OnSubmit(BaseEventData eventData)
        {
        }

        public virtual void OnCancel(BaseEventData eventData)
        {
        }

        protected override void OnEnable()
        {
        }

        protected override void OnDisable()
        {
        }
        private SelectionState _estadoSeleccion = SelectionState.Normal;

        /// <summary>Estado de selección actual.</summary>
        protected SelectionState currentSelectionState => _estadoSeleccion;

        /// <summary>Transición de estado visual (respaldo: guarda el estado).</summary>
        protected virtual void DoStateTransition(SelectionState state, bool instant)
        {
            _estadoSeleccion = state;
        }

        /// <summary>Limpia el estado al instante, como en Unity.</summary>
        public void InstantClearState()
        {
            _estadoSeleccion = SelectionState.Normal;
        }

        /// <summary>Selecciona el control, como en Unity.</summary>
        public virtual void Select()
        {
            _estadoSeleccion = SelectionState.Selected;
        }

    }



}