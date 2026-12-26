namespace UnityEngine
{
    /// <summary>
    /// Utilidades GUI de Unity (respaldo local declarado: sin
    /// sistema IMGUI nativo todavía).
    /// </summary>
    public static class GUIUtility
    {
        private static int _siguienteId = 1;

        /// <summary>Portapapeles del sistema (respaldo local).</summary>
        public static string systemCopyBuffer { get; set; } = "";

        /// <summary>Control con el foco de teclado (respaldo).</summary>
        public static int keyboardControl { get; set; }

        /// <summary>Control caliente del ratón (respaldo).</summary>
        public static int hotControl { get; set; }

        /// <summary>Id único de control, como en Unity.</summary>
        public static int GetControlID(FocusType focus) => _siguienteId++;

        /// <summary>Id único de control con pista, como en Unity.</summary>
        public static int GetControlID(int hint, FocusType focus) => _siguienteId++;

        /// <summary>Id único de control con rect, como en Unity.</summary>
        public static int GetControlID(FocusType focus, Rect position) => _siguienteId++;

        /// <summary>Salir de la GUI (respaldo: no-op declarado).</summary>
        public static void ExitGUI() { }

        /// <summary>Rotar alrededor de un punto (respaldo v1).</summary>
        public static void RotateAroundPivot(float angle, Vector2 pivotPoint) { }

        /// <summary>Escalar alrededor de un punto (respaldo v1).</summary>
        public static void ScaleAroundPivot(Vector2 scale, Vector2 pivotPoint) { }
    }

    /// <summary>Tipo de foco GUI (valores de Unity).</summary>
    public enum FocusType
    {
        Native = 0,
        Keyboard = 1,
        Passive = 2,
    }
}

namespace UnityEngine.UI
{
    /// <summary>
    /// Elemento de layout de Unity (respaldo local declarado).
    /// </summary>
    public class LayoutElement : UnityEngine.EventSystems.UIBehaviour, ILayoutIgnorer, ILayoutElement
    {
        public bool ignoreLayout { get; set; }
        public float minWidth { get; set; } = -1f;
        public float minHeight { get; set; } = -1f;
        public float preferredWidth { get; set; } = -1f;
        public float preferredHeight { get; set; } = -1f;
        public float flexibleWidth { get; set; } = -1f;
        public float flexibleHeight { get; set; } = -1f;
        public int layoutPriority { get; set; } = 1;
        public void CalculateLayoutInputHorizontal() { }
        public void CalculateLayoutInputVertical() { }
    }
}
