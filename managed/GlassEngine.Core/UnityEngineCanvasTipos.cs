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
        public float scaleFactor { get; set; } = 1f;
        public float referencePixelsPerUnit { get; set; } = 100f;
        public float dynamicPixelsPerUnit { get; set; } = 1f;
        public float fallbackScreenDPI { get; set; } = 96f;
        public float defaultSpriteDPI { get; set; } = 96f;
    }

    /// <summary>
    /// Raycaster gráfico de Unity (respaldo local declarado).
    /// </summary>
    public class GraphicRaycaster : EventSystems.BaseRaycaster
    {
        public bool ignoreReversedGraphics { get; set; } = true;
        public int blockingMask { get; set; } = -1;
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
