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
    public interface ILayoutIgnorer { bool ignoreLayout { get; } }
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
        protected System.Collections.Generic.List<RectTransform> Hijos()
        {
            var lista = new System.Collections.Generic.List<RectTransform>();
            if (transform is null) return lista;
            for (int i = 0; i < transform.childCount; i++)
            {
                var hijo = transform.GetChild(i);
                var rt = hijo?.gameObject?.GetComponent<RectTransform>();
                if (rt != null && rt.gameObject.activeInHierarchy
                    && !IgnoraLayout(rt))
                    lista.Add(rt);
            }
            return lista;
        }

        private static bool IgnoraLayout(RectTransform rt)
        {
            foreach (var c in rt.gameObject.GetComponents<Component>())
                if (c is ILayoutIgnorer ig && ig.ignoreLayout) return true;
            return rt.gameObject.GetComponent<LayoutElement>()?.ignoreLayout ?? false;
        }
        /// <summary>
        /// Rect propio en la convención del dorado layout-ui: origen en
        /// la esquina inferior izquierda y anchoredPosition medido
        /// desde esa esquina (hijo0 x=25 en padre de 200 con hijo de
        /// 50). El tamaño sale del RectTransform propio, nazca como
        /// transform de escena o por AddComponent; antes, en el
        /// segundo caso, el rect era 0x0 y la fase vertical colocaba
        /// desde y=0 con alto 0. Deuda declarada: no es el
        /// anchoredPosition centrado en el ancla de Unity; cambiar la
        /// convención movería el dorado 25/0/85 y va en su propio
        /// bloque con su propio dorado.
        /// </summary>
        protected Rect RectPropio
        {
            get
            {
                var rt = gameObject?.GetComponent<RectTransform>()
                    ?? transform as RectTransform;
                if (rt is null) return new Rect(0, 0, 0, 0);
                Rect rect = rt.rect;
                return new Rect(0, 0, rect.width, rect.height);
            }
        }

        /// <summary>Ancho que el grupo asigna al hijo: el preferred de
        /// su ILayoutElement de mayor prioridad si lo declara, si no
        /// su ancho actual.</summary>
        protected static float AnchoPreferido(RectTransform h)
        {
            ILayoutElement? mejor = null;
            foreach (var c in h.gameObject.GetComponents<Component>())
                if (c is ILayoutElement e && e.preferredWidth > 0f
                    && (mejor is null || e.layoutPriority >= mejor.layoutPriority))
                    mejor = e;
            return mejor?.preferredWidth ?? h.rect.width;
        }

        /// <summary>Alto que el grupo asigna al hijo, espejo de
        /// <see cref="AnchoPreferido"/>.</summary>
        protected static float AltoPreferido(RectTransform h)
        {
            ILayoutElement? mejor = null;
            foreach (var c in h.gameObject.GetComponents<Component>())
                if (c is ILayoutElement e && e.preferredHeight > 0f
                    && (mejor is null || e.layoutPriority >= mejor.layoutPriority))
                    mejor = e;
            return mejor?.preferredHeight ?? h.rect.height;
        }

        /// <summary>Escribe solo el eje X del hijo (posición y, si el
        /// grupo controla el ancho, sizeDelta.x). El eje Y queda
        /// intacto: es de la fase vertical.</summary>
        protected static void EscribirX(RectTransform h, float x, float? ancho)
        {
            if (ancho.HasValue)
                h.sizeDelta = new Vector2(ancho.Value, h.sizeDelta.y);
            h.anchoredPosition = new Vector2(x, h.anchoredPosition.y);
        }

        /// <summary>Escribe solo el eje Y del hijo. El eje X queda
        /// intacto: es de la fase horizontal.</summary>
        protected static void EscribirY(RectTransform h, float y, float? alto)
        {
            if (alto.HasValue)
                h.sizeDelta = new Vector2(h.sizeDelta.x, alto.Value);
            h.anchoredPosition = new Vector2(h.anchoredPosition.x, y);
        }

        public virtual float minWidth => preferredWidth;
        public virtual float preferredWidth => 0f;
        public virtual float flexibleWidth => 0f;
        public virtual float minHeight => preferredHeight;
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

    /// <summary>Grupo horizontal de Unity: coloca los hijos en fila
    /// con padding/spacing reales. Cada fase escribe solo su eje,
    /// como en Unity: SetLayoutHorizontal el X y SetLayoutVertical
    /// el Y.</summary>
    public class HorizontalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
        public override float preferredWidth
        {
            get
            {
                var hijos = Hijos();
                float total = padding?.horizontal ?? 0;
                foreach (var h in hijos) total += AnchoPreferido(h);
                if (hijos.Count > 1) total += spacing * (hijos.Count - 1);
                return total;
            }
        }
        public override float preferredHeight
        {
            get
            {
                float mayor = 0f;
                foreach (var h in Hijos())
                    mayor = System.Math.Max(mayor, AltoPreferido(h));
                return (padding?.vertical ?? 0) + mayor;
            }
        }

        public override void SetLayoutHorizontal()
        {
            Rect rect = RectPropio;
            float x = rect.xMin + (padding?.left ?? 0);
            foreach (var h in Hijos())
            {
                float w = AnchoPreferido(h);
                EscribirX(h, x + w * h.pivot.x,
                    childControlWidth || childForceExpandWidth ? w : null);
                x += w + spacing;
            }
        }

        public override void SetLayoutVertical()
        {
            Rect rect = RectPropio;
            float alto = rect.height - (padding?.vertical ?? 0);
            foreach (var h in Hijos())
            {
                float hh = childControlHeight ? alto : AltoPreferido(h);
                EscribirY(h,
                    rect.yMax - (padding?.top ?? 0) - hh * (1f - h.pivot.y),
                    childControlHeight || childForceExpandHeight ? hh : null);
            }
        }
    }

    /// <summary>Grupo vertical de Unity: coloca los hijos en columna.
    /// Cada fase escribe solo su eje, como en Unity.</summary>
    public class VerticalLayoutGroup : HorizontalOrVerticalLayoutGroup
    {
        public override float preferredWidth
        {
            get
            {
                float mayor = 0f;
                foreach (var h in Hijos())
                    mayor = System.Math.Max(mayor, AnchoPreferido(h));
                return (padding?.horizontal ?? 0) + mayor;
            }
        }
        public override float preferredHeight
        {
            get
            {
                var hijos = Hijos();
                float total = padding?.vertical ?? 0;
                foreach (var h in hijos) total += AltoPreferido(h);
                if (hijos.Count > 1) total += spacing * (hijos.Count - 1);
                return total;
            }
        }

        public override void SetLayoutHorizontal()
        {
            Rect rect = RectPropio;
            float ancho = rect.width - (padding?.horizontal ?? 0);
            foreach (var h in Hijos())
            {
                float w = childControlWidth ? ancho : AnchoPreferido(h);
                EscribirX(h,
                    rect.xMin + (padding?.left ?? 0) + w * h.pivot.x,
                    childControlWidth || childForceExpandWidth ? w : null);
            }
        }

        public override void SetLayoutVertical()
        {
            Rect rect = RectPropio;
            float y = rect.yMax - (padding?.top ?? 0);
            foreach (var h in Hijos())
            {
                float hh = AltoPreferido(h);
                EscribirY(h, y - hh * (1f - h.pivot.y),
                    childControlHeight || childForceExpandHeight ? hh : null);
                y -= hh + spacing;
            }
        }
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

        public override float preferredWidth => (padding?.horizontal ?? 0)
            + System.Math.Max(1, constraintCount) * cellSize.x
            + System.Math.Max(0, constraintCount - 1) * spacing.x;
        public override float preferredHeight => (padding?.vertical ?? 0)
            + System.Math.Max(1, (Hijos().Count + System.Math.Max(1, constraintCount) - 1) / System.Math.Max(1, constraintCount)) * cellSize.y
            + System.Math.Max(0, (Hijos().Count + System.Math.Max(1, constraintCount) - 1) / System.Math.Max(1, constraintCount) - 1) * spacing.y;
        // Cada fase escribe solo su eje; el número de columnas se
        // lee del ancho propio en ambas (lectura, no escritura), así
        // la fila de la fase vertical sale del mismo reparto que la
        // columna de la horizontal aunque el ancho cambiara entre
        // fases por un fitter del propio objeto.
        private int Columnas(Rect rect) =>
            constraint == Constraint.FixedColumnCount
                ? System.Math.Max(1, constraintCount)
                : System.Math.Max(1, (int)((rect.width - (padding?.horizontal ?? 0) + spacing.x)
                    / System.Math.Max(1f, cellSize.x + spacing.x)));

        public override void SetLayoutHorizontal()
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            int columnas = Columnas(rect);
            for (int i = 0; i < hijos.Count; i++)
            {
                int col = i % columnas;
                var h = hijos[i];
                EscribirX(h,
                    rect.xMin + (padding?.left ?? 0) + col * (cellSize.x + spacing.x)
                        + cellSize.x * h.pivot.x,
                    cellSize.x);
            }
        }

        public override void SetLayoutVertical()
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            int columnas = Columnas(rect);
            for (int i = 0; i < hijos.Count; i++)
            {
                int fila = i / columnas;
                var h = hijos[i];
                EscribirY(h,
                    rect.yMax - (padding?.top ?? 0) - fila * (cellSize.y + spacing.y)
                        - cellSize.y * (1f - h.pivot.y),
                    cellSize.y);
            }
        }
    }

    /// <summary>Ajuste de tamaño al contenido de Unity. Cada fase
    /// ajusta solo su eje: SetLayoutHorizontal el ancho según
    /// horizontalFit y SetLayoutVertical el alto según verticalFit,
    /// sin tocar el otro eje ni recalcular su entrada.</summary>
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

        // El ILayoutElement de mayor layoutPriority del objeto que
        // declara el valor pedido (el grupo, un LayoutElement o uno
        // de usuario), como elige LayoutUtility en Unity: un
        // LayoutElement con preferred -1 no tapa al grupo.
        private ILayoutElement? Elemento(bool horizontal, FitMode modo)
        {
            ILayoutElement? mejor = null;
            foreach (var c in gameObject.GetComponents<Component>())
            {
                if (c is not ILayoutElement e) continue;
                float valor = (horizontal, modo) switch
                {
                    (true, FitMode.PreferredSize) => e.preferredWidth,
                    (true, _) => e.minWidth,
                    (false, FitMode.PreferredSize) => e.preferredHeight,
                    (false, _) => e.minHeight,
                };
                if (valor >= 0f
                    && (mejor is null || e.layoutPriority >= mejor.layoutPriority))
                    mejor = e;
            }
            return mejor;
        }

        public void SetLayoutHorizontal()
        {
            if (horizontalFit == FitMode.Unconstrained) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            var elemento = Elemento(true, horizontalFit); if (elemento is null) return;
            elemento.CalculateLayoutInputHorizontal();
            float ancho = horizontalFit == FitMode.PreferredSize
                ? elemento.preferredWidth : elemento.minWidth;
            rt.sizeDelta = new Vector2(
                System.Math.Max(0f, ancho), rt.sizeDelta.y);
        }

        public void SetLayoutVertical()
        {
            if (verticalFit == FitMode.Unconstrained) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            var elemento = Elemento(false, verticalFit); if (elemento is null) return;
            elemento.CalculateLayoutInputVertical();
            float alto = verticalFit == FitMode.PreferredSize
                ? elemento.preferredHeight : elemento.minHeight;
            rt.sizeDelta = new Vector2(
                rt.sizeDelta.x, System.Math.Max(0f, alto));
        }
    }

    /// <summary>Ajuste de proporción de Unity, con mecanismo real
    /// por eje: HeightControlsWidth escribe el ancho en la fase
    /// horizontal y WidthControlsHeight el alto en la vertical;
    /// FitInParent/EnvelopeParent calculan cada eje desde el rect
    /// del padre en su fase, sin leer el eje que la otra fase acaba
    /// de escribir. Sin padre RectTransform, esos dos modos no
    /// escriben nada (declarado: no hay rect contra el que ajustar).
    /// Ojo: existe además UnityEngine.AspectRatioFitter (modo
    /// string, puente al dato nativo que aplica el layout de Rust);
    /// este es el UnityEngine.UI estilo Unity y no deben mezclarse
    /// en el mismo objeto o el ajuste se aplicaría dos veces.
    /// Unificarlos va en su propio bloque.
    /// </summary>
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

        private Rect? RectPadre =>
            transform?.parent?.gameObject?.GetComponent<RectTransform>()?.rect;

        public void SetLayoutHorizontal()
        {
            if (aspectRatio <= 0f) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            float? ancho = aspectMode switch
            {
                AspectMode.HeightControlsWidth => rt.sizeDelta.y * aspectRatio,
                AspectMode.FitInParent when RectPadre is Rect p =>
                    System.Math.Min(p.width, p.height * aspectRatio),
                AspectMode.EnvelopeParent when RectPadre is Rect p =>
                    System.Math.Max(p.width, p.height * aspectRatio),
                _ => null,
            };
            if (ancho.HasValue)
                rt.sizeDelta = new Vector2(ancho.Value, rt.sizeDelta.y);
        }

        public void SetLayoutVertical()
        {
            if (aspectRatio <= 0f) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            float? alto = aspectMode switch
            {
                AspectMode.WidthControlsHeight => rt.sizeDelta.x / aspectRatio,
                AspectMode.FitInParent when RectPadre is Rect p =>
                    System.Math.Min(p.height, p.width / aspectRatio),
                AspectMode.EnvelopeParent when RectPadre is Rect p =>
                    System.Math.Max(p.height, p.width / aspectRatio),
                _ => null,
            };
            if (alto.HasValue)
                rt.sizeDelta = new Vector2(rt.sizeDelta.x, alto.Value);
        }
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

    /// <summary>Raycaster físico de Unity: raycast real desde la
    /// cámara por el punto de pantalla contra colliders.</summary>
    public class PhysicsRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }

        public override void Raycast(PointerEventData eventData,
            System.Collections.Generic.List<RaycastResult> resultAppendList)
        {
            var cam = eventCamera ?? Camera.main;
            if (cam is null || eventData is null) return;
            Ray ray = cam.ScreenPointToRay(new Vector3(eventData.position.x, eventData.position.y, 0f));
            if (Physics.Raycast(ray, out RaycastHit hit, float.PositiveInfinity,
                    (LayerMask)eventMask))
            {
                resultAppendList.Add(new RaycastResult
                {
                    gameObject = hit.transform != null ? hit.transform.gameObject : null,
                    distance = hit.distance,
                    worldPosition = hit.point,
                    worldNormal = hit.normal,
                    screenPosition = eventData.position,
                });
            }
        }
    }

    /// <summary>Raycaster físico 2D de Unity (respaldo v1).</summary>
    public class Physics2DRaycaster : BaseRaycaster
    {
        public int eventMask { get; set; } = -1;
        public int maxRayIntersections { get; set; }
    }
}
