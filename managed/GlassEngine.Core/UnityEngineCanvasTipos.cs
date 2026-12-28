namespace UnityEngine
{
    /// <summary>Modo de render del Canvas (valores de Unity).</summary>
    public enum RenderMode
    {
        ScreenSpaceOverlay = 0,
        ScreenSpaceCamera = 1,
        WorldSpace = 2,
    }
}

namespace UnityEngine.UI
{
    /// <summary>
    /// Escalador de Canvas de Unity (respaldo local declarado).
    /// </summary>
    public class CanvasScaler : EventSystems.UIBehaviour
    {
        public enum ScaleMode
        {
            ConstantPixelSize = 0,
            ScaleWithScreenSize = 1,
            ConstantPhysicalSize = 2,
        }

        public enum ScreenMatchMode
        {
            MatchWidthOrHeight = 0,
            Expand = 1,
            Shrink = 2,
        }

        public ScaleMode uiScaleMode { get; set; } = ScaleMode.ConstantPixelSize;
        public Vector2 referenceResolution { get; set; } = new Vector2(800f, 600f);
        public ScreenMatchMode screenMatchMode { get; set; } = ScreenMatchMode.MatchWidthOrHeight;
        public float matchWidthOrHeight { get; set; }

        private float _scaleFactor = 1f;

        /// <summary>Factor de escala real según el modo: en
        /// ScaleWithScreenSize se calcula de la pantalla y la
        /// referencia (MatchWidthOrHeight/Expand/Shrink como Unity);
        /// en ConstantPixelSize es el valor asignado.</summary>
        public float scaleFactor
        {
            get
            {
                if (uiScaleMode != ScaleMode.ScaleWithScreenSize)
                    return _scaleFactor;
                float sx = referenceResolution.x > 0f
                    ? Screen.width / referenceResolution.x : 1f;
                float sy = referenceResolution.y > 0f
                    ? Screen.height / referenceResolution.y : 1f;
                return screenMatchMode switch
                {
                    ScreenMatchMode.Expand => System.Math.Min(sx, sy),
                    ScreenMatchMode.Shrink => System.Math.Max(sx, sy),
                    _ => (float)System.Math.Pow(sx, 1f - matchWidthOrHeight)
                         * (float)System.Math.Pow(sy, matchWidthOrHeight),
                };
            }
            set => _scaleFactor = value;
        }
        public float referencePixelsPerUnit { get; set; } = 100f;
        public float dynamicPixelsPerUnit { get; set; } = 1f;
        public float fallbackScreenDPI { get; set; } = 96f;
        public float defaultSpriteDPI { get; set; } = 96f;

        /// <summary>Unidad física de Unity para ConstantPhysicalSize.</summary>
        public enum Unit { Centimeters = 0, Millimeters = 1, Inches = 2, Points = 3, Picas = 4 }
        public Unit physicalUnit { get; set; } = Unit.Points;
    }

    /// <summary>
    /// Raycaster gráfico de Unity (respaldo local declarado).
    /// </summary>
    public class GraphicRaycaster : EventSystems.BaseRaycaster
    {
        public bool ignoreReversedGraphics { get; set; } = true;
        public int blockingMask { get; set; } = -1;

        /// <summary>Objetos que bloquean el raycast, como en Unity.</summary>
        public enum BlockingObjects { None, TwoD, ThreeD, All }
        public BlockingObjects blockingObjects { get; set; } = BlockingObjects.None;

        /// <summary>
        /// Hit-test real contra los Graphic vivos con raycastTarget:
        /// el punto de pantalla debe caer en el rect del elemento
        /// (anchoredPosition respecto al centro de pantalla en
        /// overlay). Orden: el último registrado (más al frente)
        /// primero, como el orden de dibujo de Unity.
        /// </summary>
        public override void Raycast(EventSystems.PointerEventData eventData,
            System.Collections.Generic.List<EventSystems.RaycastResult> resultAppendList)
        {
            if (eventData is null || resultAppendList is null) return;
            Vector2 punto = eventData.position;
            Vector2 centro = new Vector2(Screen.width * 0.5f, Screen.height * 0.5f);
            int i = Graphic.Registro.Count;
            for (var nodo = Graphic.Registro.Last; nodo is not null; nodo = nodo.Previous)
            {
                i--;
                var g = nodo.Value;
                if (g is null || !g.raycastTarget || g.gameObject is null
                    || !g.gameObject.activeInHierarchy)
                    continue;
                var rt = g.rectTransform;
                if (rt is null) continue;
                Rect rect = rt.rect;
                Vector2 pos = centro + rt.anchoredPosition;
                float minX = pos.x + rect.xMin, maxX = pos.x + rect.xMax;
                float minY = pos.y + rect.yMin, maxY = pos.y + rect.yMax;
                if (punto.x < minX || punto.x > maxX || punto.y < minY || punto.y > maxY)
                    continue;
                // RectMask2D/Mask en ancestros recortan el hit-test.
                if (!DentroDeMascaras(g, punto, centro)) continue;
                resultAppendList.Add(new EventSystems.RaycastResult
                {
                    gameObject = g.gameObject,
                    distance = 0f,
                    depth = i,
                    screenPosition = punto,
                    worldPosition = new Vector3(punto.x, punto.y, 0f),
                    worldNormal = Vector3.back,
                });
            }
        }

        private static bool DentroDeMascaras(Graphic g, Vector2 punto, Vector2 centro)
        {
            Transform? t = g.transform != null ? g.transform.parent : null;
            while (t != null)
            {
                if (t.GetComponent<RectMask2D>() != null && t is RectTransform rt)
                {
                    Rect rect = rt.rect;
                    Vector2 pos = centro + rt.anchoredPosition;
                    if (punto.x < pos.x + rect.xMin || punto.x > pos.x + rect.xMax
                        || punto.y < pos.y + rect.yMin || punto.y > pos.y + rect.yMax)
                        return false;
                }
                t = t.parent;
            }
            return true;
        }
    }
}

namespace UnityEngine.EventSystems
{
    /// <summary>Base de raycasters (respaldo local declarado).</summary>
    public abstract class BaseRaycaster : UIBehaviour
    {
        public virtual Camera? eventCamera => null;
        public virtual int sortOrderPriority => 0;
        public virtual int renderOrderPriority => 0;
        public virtual void Raycast(PointerEventData eventData,
            System.Collections.Generic.List<RaycastResult> resultAppendList)
        {
        }
    }

    /// <summary>Base de módulos de entrada (respaldo declarado).</summary>
    public abstract class BaseInputModule : UIBehaviour
    {
        public virtual void Process() { }
        public virtual bool IsPointerOverGameObject(int pointerId) => false;
    }

    /// <summary>
    /// Módulo de entrada standalone (respaldo local declarado).
    /// </summary>
    public class StandaloneInputModule : BaseInputModule
    {
        public string horizontalAxis { get; set; } = "Horizontal";
        public string verticalAxis { get; set; } = "Vertical";
        public string submitButton { get; set; } = "Submit";
        public string cancelButton { get; set; } = "Cancel";
        public float inputActionsPerSecond { get; set; } = 10f;
        public float repeatDelay { get; set; } = 0.5f;
        public bool forceModuleActive { get; set; }
    }
}
