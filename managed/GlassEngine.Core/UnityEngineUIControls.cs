// ====
// F10 (pieza 2b): controles de UnityEngine.UI — Text, Image y Button.
//
// Son los tipos reales de Unity (UnityEngine.UI.Text, etc.), distintos
// de los planos UnityEngine.Text/Image/Button, que viven en otro archivo.
// La desambiguación en los scripts convertidos la hace el conversor.
//
// Es una pieza de estado/datos: guarda valores y expone la API de Unity.
// El dibujado y el layout reales dependen del puente nativo de UI, que
// todavía no existe para estos tipos; donde aplica, se indica en el código.
// ====

using UnityEngine.Events;
using UnityEngine.EventSystems;

namespace UnityEngine.UI
{
    /// <summary>Datos de fuente serializados de Text, como en Unity
    /// (m_FontData): campos m_* tal cual los transporta el ripper.</summary>
    [System.Serializable]
    public class FontData
    {
        public Font m_Font;
        public int m_FontSize = 14;
        public FontStyle m_FontStyle = FontStyle.Normal;
        public TextAnchor m_Alignment = TextAnchor.UpperLeft;
        public bool m_RichText = true;
        public float m_LineSpacing = 1f;
        public HorizontalWrapMode m_HorizontalOverflow = HorizontalWrapMode.Wrap;
        public VerticalWrapMode m_VerticalOverflow = VerticalWrapMode.Truncate;
        public bool m_AlignByGeometry;
        public bool m_BestFit;
        public int m_MinSize = 10;
        public int m_MaxSize = 40;
    }

    public class Text : MaskableGraphic
    {
        /// <summary>Pivote según ancla de texto, como en Unity.</summary>
        public static Vector2 GetTextAnchorPivot(TextAnchor anchor)
        {
            switch (anchor)
            {
                case TextAnchor.UpperLeft: return new Vector2(0f, 1f);
                case TextAnchor.UpperCenter: return new Vector2(0.5f, 1f);
                case TextAnchor.UpperRight: return new Vector2(1f, 1f);
                case TextAnchor.MiddleLeft: return new Vector2(0f, 0.5f);
                case TextAnchor.MiddleCenter: return new Vector2(0.5f, 0.5f);
                case TextAnchor.MiddleRight: return new Vector2(1f, 0.5f);
                case TextAnchor.LowerLeft: return new Vector2(0f, 0f);
                case TextAnchor.LowerCenter: return new Vector2(0.5f, 0f);
                case TextAnchor.LowerRight: return new Vector2(1f, 0f);
                default: return new Vector2(0.5f, 0.5f);
            }
        }

        private string m_Text = string.Empty;
        private Font m_Font;
        private int m_FontSize = 14;
        private FontStyle m_FontStyle = FontStyle.Normal;
        private TextAnchor m_Alignment = TextAnchor.UpperLeft;
        private bool m_RichText = true;
        private float m_LineSpacing = 1f;
        private HorizontalWrapMode m_HorizontalOverflow = HorizontalWrapMode.Wrap;
        private VerticalWrapMode m_VerticalOverflow = VerticalWrapMode.Truncate;
        private bool m_AlignByGeometry;
        private bool m_BestFit;
        private int m_MinSize = 10;
        private int m_MaxSize = 40;

        /// <summary>FontData serializado (m_FontData): al aplicarlo
        /// sincroniza los campos sueltos que lee el resto de la API.</summary>
        public FontData fontData
        {
            get => new FontData
            {
                m_Font = m_Font, m_FontSize = m_FontSize,
                m_FontStyle = m_FontStyle, m_Alignment = m_Alignment,
                m_RichText = m_RichText, m_LineSpacing = m_LineSpacing,
                m_HorizontalOverflow = m_HorizontalOverflow,
                m_VerticalOverflow = m_VerticalOverflow,
                m_AlignByGeometry = m_AlignByGeometry, m_BestFit = m_BestFit,
                m_MinSize = m_MinSize, m_MaxSize = m_MaxSize,
            };
            set
            {
                if (value is null) return;
                m_Font = value.m_Font; m_FontSize = value.m_FontSize;
                m_FontStyle = value.m_FontStyle; m_Alignment = value.m_Alignment;
                m_RichText = value.m_RichText; m_LineSpacing = value.m_LineSpacing;
                m_HorizontalOverflow = value.m_HorizontalOverflow;
                m_VerticalOverflow = value.m_VerticalOverflow;
                m_AlignByGeometry = value.m_AlignByGeometry;
                m_BestFit = value.m_BestFit;
                m_MinSize = value.m_MinSize; m_MaxSize = value.m_MaxSize;
                SetVerticesDirty(); SetLayoutDirty(); SetMaterialDirty();
            }
        }

        private TextGenerator m_TextCache;
        private TextGenerator m_TextCacheForLayout;

        // Lo que se dibuja es el ui_text nativo de la entidad; el
        // setter de Unity (UI.Text.text, «The string value this Text
        // displays») tiene que empujarlo por el puente, como ya hacía
        // el Text plano de la fachada. Sin esto, un HUD que actualiza
        // text cada disparo (p. ej. un contador de munición) dejaba
        // en pantalla el texto serializado del prefab para siempre.
        // Las banderas marcan qué se asignó por código: si al asignar
        // aún no hay GameObject/entidad (campos serializados), el
        // valor se re-sincroniza en OnEnable; lo no asignado no se
        // empuja, para no pisar el ui_text serializado con defaults.
        private bool m_TextoAsignado;
        private bool m_TamanoAsignado;
        private bool m_ColorAsignado;

        private void SincronizarTextoNativo()
        {
            if (gameObject != null && gameObject.EntityId != 0)
                GlassEngine.Core.RuntimeBridge.UiSetText(
                    gameObject.EntityId, m_Text ?? string.Empty);
        }

        private void SincronizarTamanoNativo()
        {
            if (gameObject != null && gameObject.EntityId != 0)
                GlassEngine.Core.RuntimeBridge.UiSetFontSize(
                    gameObject.EntityId, m_FontSize);
        }

        private void SincronizarColorNativo()
        {
            if (gameObject != null && gameObject.EntityId != 0)
                GlassEngine.Core.RuntimeBridge.UiSetTextColor(
                    gameObject.EntityId, color.r, color.g, color.b, color.a);
        }

        protected override void OnEnable()
        {
            base.OnEnable();
            if (m_TextoAsignado)
                SincronizarTextoNativo();
            if (m_TamanoAsignado)
                SincronizarTamanoNativo();
            if (m_ColorAsignado)
                SincronizarColorNativo();
        }

        public virtual string text
        {
            get => m_Text;
            set
            {
                m_TextoAsignado = true;
                if (string.IsNullOrEmpty(value))
                {
                    if (string.IsNullOrEmpty(m_Text))
                    {
                        SincronizarTextoNativo();
                        return;
                    }
                    m_Text = string.Empty;
                }
                else
                {
                    if (m_Text == value)
                    {
                        // Idempotente: el nativo puede traer el texto
                        // serializado aunque el campo ya valga esto.
                        SincronizarTextoNativo();
                        return;
                    }
                    m_Text = value;
                }
                SincronizarTextoNativo();
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public override Color color
        {
            get => base.color;
            set
            {
                base.color = value;
                m_ColorAsignado = true;
                SincronizarColorNativo();
                SetVerticesDirty();
            }
        }

        public Font font
        {
            get => m_Font;
            set
            {
                if (object.ReferenceEquals(m_Font, value))
                    return;
                m_Font = value;
                SetVerticesDirty();
                SetLayoutDirty();
                SetMaterialDirty();
            }
        }

        public int fontSize
        {
            get => m_FontSize;
            set
            {
                m_TamanoAsignado = true;
                if (m_FontSize == value)
                {
                    SincronizarTamanoNativo();
                    return;
                }
                m_FontSize = value;
                SincronizarTamanoNativo();
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public FontStyle fontStyle
        {
            get => m_FontStyle;
            set
            {
                if (m_FontStyle == value)
                    return;
                m_FontStyle = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public TextAnchor alignment
        {
            get => m_Alignment;
            set
            {
                if (m_Alignment == value)
                    return;
                m_Alignment = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public bool supportRichText
        {
            get => m_RichText;
            set
            {
                if (m_RichText == value)
                    return;
                m_RichText = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public float lineSpacing
        {
            get => m_LineSpacing;
            set
            {
                if (m_LineSpacing == value)
                    return;
                m_LineSpacing = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public HorizontalWrapMode horizontalOverflow
        {
            get => m_HorizontalOverflow;
            set
            {
                if (m_HorizontalOverflow == value)
                    return;
                m_HorizontalOverflow = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public VerticalWrapMode verticalOverflow
        {
            get => m_VerticalOverflow;
            set
            {
                if (m_VerticalOverflow == value)
                    return;
                m_VerticalOverflow = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public bool alignByGeometry
        {
            get => m_AlignByGeometry;
            set
            {
                if (m_AlignByGeometry == value)
                    return;
                m_AlignByGeometry = value;
                SetVerticesDirty();
            }
        }

        public bool resizeTextForBestFit
        {
            get => m_BestFit;
            set
            {
                if (m_BestFit == value)
                    return;
                m_BestFit = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public int resizeTextMinSize
        {
            get => m_MinSize;
            set
            {
                if (m_MinSize == value)
                    return;
                m_MinSize = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public int resizeTextMaxSize
        {
            get => m_MaxSize;
            set
            {
                if (m_MaxSize == value)
                    return;
                m_MaxSize = value;
                SetVerticesDirty();
                SetLayoutDirty();
            }
        }

        public TextGenerator cachedTextGenerator =>
            m_TextCache ?? (m_TextCache = new TextGenerator());

        public TextGenerator cachedTextGeneratorForLayout =>
            m_TextCacheForLayout ?? (m_TextCacheForLayout = new TextGenerator());

        // La Font de la fachada no expone material ni textura de atlas,
        // así que no hay textura que devolver hasta que exista el puente
        // nativo de fuentes.
        public override Texture mainTexture => null;

        public TextGenerationSettings GetGenerationSettings(Vector2 extents)
        {
            // TextGenerationSettings de la fachada no tiene los campos de
            // best fit; se usa fontSize tal cual y resizeTextForBestFit
            // no altera el tamaño generado.
            return new TextGenerationSettings
            {
                font = m_Font,
                color = color,
                fontSize = m_FontSize,
                lineSpacing = m_LineSpacing,
                richText = m_RichText,
                scaleFactor = 1f,
                fontStyle = m_FontStyle,
                textAnchor = m_Alignment,
                alignByGeometry = m_AlignByGeometry,
                horizontalOverflow = m_HorizontalOverflow,
                verticalOverflow = m_VerticalOverflow,
                generateOutOfBounds = true,
                generationExtents = extents,
                updateBounds = false
            };
        }

        // Aproximación: el TextGenerator de la fachada no mide glifos reales
        // (usa un ancho fijo de fontSize * 0.5 por carácter). El ancho
        // preferido es el de la línea más ancha según ese modelo.
        /// <summary>La textura de la fuente cambió (respaldo v1).</summary>
        public void FontTextureChanged() => SetVerticesDirty();

        /// <summary>Callback de vértices sucios (respaldo v1).</summary>
        public void RegisterDirtyVerticesCallback(System.Action action) { }

        /// <summary>Quita el callback (respaldo v1).</summary>
        public void UnregisterDirtyVerticesCallback(System.Action action) { }

        /// <summary>Callback de layout sucio (respaldo v1).</summary>
        public void RegisterDirtyLayoutCallback(System.Action action) { }

        /// <summary>Quita el callback (respaldo v1).</summary>
        public void UnregisterDirtyLayoutCallback(System.Action action) { }

        /// <summary>Píxeles por unidad (respaldo v1).</summary>
        public float pixelsPerUnit => 1f;

        /// <summary>Ancho mínimo estimado.</summary>
        public virtual float minWidth => preferredWidth;

        /// <summary>Alto mínimo estimado.</summary>
        public virtual float minHeight => preferredHeight;

        /// <summary>Ancho flexible (respaldo v1).</summary>
        public virtual float flexibleWidth => -1f;

        /// <summary>Alto flexible (respaldo v1).</summary>
        public virtual float flexibleHeight => -1f;

        /// <summary>Prioridad de layout (respaldo v1).</summary>
        public virtual int layoutPriority => 0;

        public virtual float preferredWidth
        {
            get
            {
                TextGenerator generador = cachedTextGeneratorForLayout;
                generador.Populate(m_Text, GetGenerationSettings(new Vector2(0f, 0f)));

                var lineas = generador.lines;
                UICharInfo[] caracteres = generador.characters;
                float maximo = 0f;
                for (int i = 0; i < lineas.Count; i++)
                {
                    float ancho = 0f;
                    int fin = lineas[i].endCharIdx < caracteres.Length ? lineas[i].endCharIdx : caracteres.Length;
                    for (int c = lineas[i].startCharIdx; c < fin; c++)
                        ancho += caracteres[c].charWidth;
                    if (ancho > maximo)
                        maximo = ancho;
                }
                return maximo;
            }
        }

        // Aproximación: suma la altura de las líneas que devuelve el
        // generador, aplicando lineSpacing a partir de la segunda línea.
        // No hay métricas reales de fuente (ascent/descent) en la fachada.
        public virtual float preferredHeight
        {
            get
            {
                TextGenerator generador = cachedTextGeneratorForLayout;
                generador.Populate(m_Text, GetGenerationSettings(new Vector2(0f, 0f)));

                var lineas = generador.lines;
                float alto = 0f;
                for (int i = 0; i < lineas.Count; i++)
                    alto += lineas[i].height * (i == 0 ? 1f : m_LineSpacing);
                return alto;
            }
        }
    }

    public class Image : MaskableGraphic
    {
        public enum Type
        {
            Simple,
            Sliced,
            Tiled,
            Filled
        }

        public enum FillMethod
        {
            Horizontal,
            Vertical,
            Radial90,
            Radial180,
            Radial360
        }

        private Sprite m_Sprite;
        private Sprite m_OverrideSprite;
        private Type m_Type = Type.Simple;
        private FillMethod m_FillMethod = FillMethod.Radial360;
        private int m_FillOrigin;
        private float m_FillAmount = 1f;
        private bool m_FillClockwise = true;
        private bool m_FillCenter = true;
        private bool m_PreserveAspect;
        private bool m_UseSpriteMesh;
        private float m_PixelsPerUnitMultiplier = 1f;

        public Sprite sprite
        {
            get => m_Sprite;
            set
            {
                if (object.ReferenceEquals(m_Sprite, value))
                    return;
                m_Sprite = value;
                SetVerticesDirty();
                SetLayoutDirty();
                SetMaterialDirty();
            }
        }

        public Sprite overrideSprite
        {
            get => activeSprite;
            set
            {
                if (object.ReferenceEquals(m_OverrideSprite, value))
                    return;
                m_OverrideSprite = value;
                SetVerticesDirty();
                SetLayoutDirty();
                SetMaterialDirty();
            }
        }

        public Sprite activeSprite => m_OverrideSprite != null ? m_OverrideSprite : m_Sprite;

        public Type type
        {
            get => m_Type;
            set
            {
                if (m_Type == value)
                    return;
                m_Type = value;
                SetVerticesDirty();
            }
        }

        public FillMethod fillMethod
        {
            get => m_FillMethod;
            set
            {
                if (m_FillMethod == value)
                    return;
                m_FillMethod = value;
                // Como en Unity: al cambiar el método, el origen vuelve a 0.
                m_FillOrigin = 0;
                SetVerticesDirty();
            }
        }

        public int fillOrigin
        {
            get => m_FillOrigin;
            set
            {
                if (m_FillOrigin == value)
                    return;
                m_FillOrigin = value;
                SetVerticesDirty();
            }
        }

        public float fillAmount
        {
            get => m_FillAmount;
            set
            {
                float limitado = value < 0f ? 0f : (value > 1f ? 1f : value);
                if (m_FillAmount == limitado)
                    return;
                m_FillAmount = limitado;
                SetVerticesDirty();
            }
        }

        public bool fillClockwise
        {
            get => m_FillClockwise;
            set
            {
                if (m_FillClockwise == value)
                    return;
                m_FillClockwise = value;
                SetVerticesDirty();
            }
        }

        /// <summary>Como en Unity: el relleno radial incluye el centro.</summary>
        public bool fillCenter
        {
            get => m_FillCenter;
            set { m_FillCenter = value; SetVerticesDirty(); }
        }

        public bool preserveAspect
        {
            get => m_PreserveAspect;
            set
            {
                if (m_PreserveAspect == value)
                    return;
                m_PreserveAspect = value;
                SetVerticesDirty();
            }
        }

        // Unity divide los píxeles por unidad del sprite entre el
        // referencePixelsPerUnit del Canvas. Graphic.canvas aún no se
        // resuelve en la fachada, así que se devuelve el valor del sprite.
        public float pixelsPerUnit
        {
            get
            {
                Sprite activo = activeSprite;
                return activo != null ? activo.pixelsPerUnit : 1f;
            }
        }

        public bool useSpriteMesh
        {
            get => m_UseSpriteMesh;
            set { if (m_UseSpriteMesh != value) { m_UseSpriteMesh = value; SetVerticesDirty(); } }
        }

        public float pixelsPerUnitMultiplier
        {
            get => m_PixelsPerUnitMultiplier;
            set { if (m_PixelsPerUnitMultiplier != value) { m_PixelsPerUnitMultiplier = value; SetVerticesDirty(); } }
        }

        public override Texture mainTexture => activeSprite?.texture;

        // Ajustar el RectTransform al tamaño del sprite requiere el layout
        // nativo de UI, que todavía no existe; de momento no hace nada.
        public override void SetNativeSize()
        {
        }
    }

    public class Button : Selectable
    {
        public UnityEvent onClick { get; } = new UnityEvent();

        /// <summary>
        /// Materializa el Button de fachada de un GameObject cuya
        /// entidad tiene botón NATIVO en la escena (ui_button), si
        /// aún no tiene uno: mismo patrón que Rigidbody con el cuerpo
        /// físico. Lo llaman el despachador de EventSystems antes de
        /// repartir un evento y GetComponent&lt;Button&gt;, para que
        /// exista UNA sola instancia por entidad y los listeners de
        /// onClick registrados por los scripts sean los que reciban
        /// el clic real. Devuelve el Button o null si la entidad no
        /// tiene botón nativo.
        /// </summary>
        internal static Button MaterializarSiNativo(GameObject go)
        {
            if (go == null)
                return null;
            // GetComponents (no GetComponent): aquel materializa y
            // volvería a entrar aquí en bucle.
            var existentes = go.GetComponents<Button>();
            if (existentes.Length > 0)
                return existentes[0];
            if (!GlassEngine.Core.RuntimeBridge.UiGetButtonInfo(go.EntityId, out bool interactable))
                return null;
            var boton = go.AddComponent<Button>();
            boton.interactable = interactable;
            return boton;
        }

        private void Press()
        {
            if (!IsInteractable())
                return;
            onClick.Invoke();
        }

        public override void OnPointerClick(PointerEventData eventData)
        {
            base.OnPointerClick(eventData);
            if (eventData.button != PointerEventData.InputButton.Left)
                return;
            Press();
        }

        // En Unity, OnSubmit también lanza la transición visual de pulsado;
        // las transiciones de Selectable aún no se dibujan en la fachada.
        public override void OnSubmit(BaseEventData eventData)
        {
            base.OnSubmit(eventData);
            Press();
        }
    }
}
