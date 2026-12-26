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

        // Preferred declarado del hijo: el de su ILayoutElement de
        // mayor layoutPriority que lo declara (>= 0; en el contrato
        // de Unity < 0 es "no declarado" y 0 es un valor valido),
        // con desempate por maximo a igual prioridad como
        // LayoutUtility. Sin declaracion, el tamano actual.
        private static float Preferido(RectTransform h, bool horizontal)
        {
            float? mejor = null;
            int mejorPrioridad = int.MinValue;
            foreach (var c in h.gameObject.GetComponents<Component>())
            {
                if (c is not ILayoutElement e) continue;
                if (c is Behaviour b && !b.enabled) continue;
                float valor = horizontal ? e.preferredWidth : e.preferredHeight;
                if (valor < 0f) continue;
                float minimo = horizontal ? e.minWidth : e.minHeight;
                if (minimo >= 0f) valor = System.Math.Max(valor, minimo);
                if (mejor is null || e.layoutPriority > mejorPrioridad)
                {
                    mejor = valor;
                    mejorPrioridad = e.layoutPriority;
                }
                else if (e.layoutPriority == mejorPrioridad)
                    mejor = System.Math.Max(mejor.Value, valor);
            }
            return mejor ?? (horizontal ? h.rect.width : h.rect.height);
        }

        protected static float AnchoPreferido(RectTransform h) =>
            Preferido(h, true);

        protected static float AltoPreferido(RectTransform h) =>
            Preferido(h, false);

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
                bool controla = childControlWidth || childForceExpandWidth;
                float w = controla ? AnchoPreferido(h) : h.rect.width;
                EscribirX(h, x + w * h.pivot.x, controla ? w : null);
                x += w + spacing;
            }
        }

        public override void SetLayoutVertical()
        {
            Rect rect = RectPropio;
            float alto = rect.height - (padding?.vertical ?? 0);
            foreach (var h in Hijos())
            {
                float hh = childControlHeight ? alto : h.rect.height;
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
                float w = childControlWidth ? ancho : h.rect.width;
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
                bool controla = childControlHeight || childForceExpandHeight;
                float hh = controla ? AltoPreferido(h) : h.rect.height;
                EscribirY(h, y - hh * (1f - h.pivot.y), controla ? hh : null);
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

        // Columnas del reparto preferred: fijas, derivadas de las
        // filas fijas, o constraintCount en Flexible (declarado: sin
        // ancho asignado no hay reparto flexible que medir).
        private int ColumnasPreferidas(int hijos) => constraint switch
        {
            Constraint.FixedColumnCount => System.Math.Max(1, constraintCount),
            Constraint.FixedRowCount => System.Math.Max(1,
                (hijos + System.Math.Max(1, constraintCount) - 1)
                    / System.Math.Max(1, constraintCount)),
            _ => System.Math.Max(1, constraintCount),
        };

        private int FilasPreferidas(int hijos)
        {
            int columnas = ColumnasPreferidas(hijos);
            return System.Math.Max(1, (hijos + columnas - 1) / columnas);
        }

        public override float preferredWidth
        {
            get
            {
                int columnas = ColumnasPreferidas(Hijos().Count);
                return (padding?.horizontal ?? 0)
                    + columnas * cellSize.x
                    + System.Math.Max(0, columnas - 1) * spacing.x;
            }
        }
        public override float preferredHeight
        {
            get
            {
                int filas = FilasPreferidas(Hijos().Count);
                return (padding?.vertical ?? 0)
                    + filas * cellSize.y
                    + System.Math.Max(0, filas - 1) * spacing.y;
            }
        }
        // Cada fase escribe solo su eje; el número de columnas se
        // lee del ancho propio en ambas (lectura, no escritura), así
        // la fila de la fase vertical sale del mismo reparto que la
        // columna de la horizontal aunque el ancho cambiara entre
        // fases por un fitter del propio objeto.
        private int Columnas(Rect rect, int hijos) => constraint switch
        {
            Constraint.FixedColumnCount => System.Math.Max(1, constraintCount),
            Constraint.FixedRowCount => ColumnasPreferidas(hijos),
            _ => System.Math.Max(1, (int)((rect.width - (padding?.horizontal ?? 0) + spacing.x)
                / System.Math.Max(1f, cellSize.x + spacing.x))),
        };

        public override void SetLayoutHorizontal()
        {
            var hijos = Hijos();
            Rect rect = RectPropio;
            int columnas = Columnas(rect, hijos.Count);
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
            int columnas = Columnas(rect, hijos.Count);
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

        // Valor que manda en el objeto: el del ILayoutElement de
        // mayor layoutPriority que lo declara, con desempate por
        // maximo a igual prioridad como LayoutUtility en Unity (y
        // como Preferido en los grupos). Un LayoutElement con
        // preferred -1 no tapa al grupo, uno deshabilitado no
        // cuenta, y el min declarado es cota inferior del
        // preferred. Cada candidato calcula su entrada del eje
        // antes de leerse, para que la llamada directa a la fase
        // (fuera del LayoutRebuilder) mida valores frescos.
        private float? Valor(bool horizontal, FitMode modo)
        {
            float? mejor = null;
            int mejorPrioridad = int.MinValue;
            foreach (var c in gameObject.GetComponents<Component>())
            {
                if (c is not ILayoutElement e) continue;
                if (c is Behaviour b && !b.enabled) continue;
                if (horizontal) e.CalculateLayoutInputHorizontal();
                else e.CalculateLayoutInputVertical();
                float valor = (horizontal, modo) switch
                {
                    (true, FitMode.PreferredSize) => e.preferredWidth,
                    (true, _) => e.minWidth,
                    (false, FitMode.PreferredSize) => e.preferredHeight,
                    (false, _) => e.minHeight,
                };
                if (valor < 0f) continue;
                if (modo == FitMode.PreferredSize)
                {
                    float minimo = horizontal ? e.minWidth : e.minHeight;
                    if (minimo >= 0f) valor = System.Math.Max(valor, minimo);
                }
                if (mejor is null || e.layoutPriority > mejorPrioridad
                    || (e.layoutPriority == mejorPrioridad && valor > mejor.Value))
                {
                    mejor = valor;
                    mejorPrioridad = e.layoutPriority;
                }
            }
            return mejor;
        }

        public void SetLayoutHorizontal()
        {
            if (horizontalFit == FitMode.Unconstrained) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            float? ancho = Valor(true, horizontalFit); if (ancho is null) return;
            rt.sizeDelta = new Vector2(
                System.Math.Max(0f, ancho.Value), rt.sizeDelta.y);
        }

        public void SetLayoutVertical()
        {
            if (verticalFit == FitMode.Unconstrained) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            float? alto = Valor(false, verticalFit); if (alto is null) return;
            rt.sizeDelta = new Vector2(
                rt.sizeDelta.x, System.Math.Max(0f, alto.Value));
        }
    }

    /// <summary>Ajuste de proporción de Unity, con mecanismo real.
    /// Es el autocontrolador que en Unity recalcula en las dos
    /// fases (UpdateRect): el eje controlado depende del otro eje,
    /// que el grupo padre puede cambiar en la fase contraria, así
    /// que WidthControlsHeight reescribe el alto y
    /// HeightControlsWidth el ancho en ambas fases, y
    /// FitInParent/EnvelopeParent reescriben los dos desde el rect
    /// del padre. Sin padre RectTransform, esos dos modos no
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

        public void SetLayoutHorizontal() => Actualizar();
        public void SetLayoutVertical() => Actualizar();

        private void Actualizar()
        {
            if (aspectRatio <= 0f) return;
            var rt = gameObject?.GetComponent<RectTransform>(); if (rt is null) return;
            Vector2 size = rt.sizeDelta;
            switch (aspectMode)
            {
                case AspectMode.WidthControlsHeight:
                    size.y = size.x / aspectRatio;
                    break;
                case AspectMode.HeightControlsWidth:
                    size.x = size.y * aspectRatio;
                    break;
                case AspectMode.FitInParent when RectPadre is Rect p:
                    size.x = System.Math.Min(p.width, p.height * aspectRatio);
                    size.y = size.x / aspectRatio;
                    break;
                case AspectMode.EnvelopeParent when RectPadre is Rect p:
                    size.x = System.Math.Max(p.width, p.height * aspectRatio);
                    size.y = size.x / aspectRatio;
                    break;
                default:
                    return;
            }
            rt.sizeDelta = size;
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
