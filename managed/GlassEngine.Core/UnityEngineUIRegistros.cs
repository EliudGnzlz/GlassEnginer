using System.Collections.Generic;

namespace UnityEngine.UI
{
    /// <summary>
    /// Registro de gráficos por Canvas (respaldo local v1: guarda
    /// los gráficos registrados, sin agrupar por canvas todavía).
    /// </summary>
    public static class GraphicRegistry
    {
        private static readonly List<Graphic> _graficos = new();

        public static void RegisterGraphicForCanvas(Canvas canvas, Graphic graphic)
        {
            if (graphic != null && !_graficos.Contains(graphic))
                _graficos.Add(graphic);
        }

        public static void UnregisterGraphicForCanvas(Canvas canvas, Graphic graphic) =>
            _graficos.Remove(graphic);

        public static IList<Graphic> GetGraphicsForCanvas(Canvas canvas) => _graficos;
    }

    /// <summary>
    /// Registro de reconstrucción del Canvas (respaldo local v1:
    /// guarda elementos, sin ciclo de reconstrucción todavía).
    /// </summary>
    public class CanvasUpdateRegistry
    {
        private static readonly CanvasUpdateRegistry _instancia = new();
        private readonly List<ICanvasElement> _elementos = new();

        public static CanvasUpdateRegistry instance => _instancia;


        // Estáticos como en el ugui de la época; la instancia
        // sigue existiendo para el ciclo de suciedad.
        public static void RegisterCanvasElementForLayoutRebuild(ICanvasElement element)
        {
            if (element != null && !_instancia._elementos.Contains(element))
                _instancia._elementos.Add(element);
        }

        public static void RegisterCanvasElementForGraphicRebuild(ICanvasElement element) =>
            RegisterCanvasElementForLayoutRebuild(element);

        public static void UnRegisterCanvasElementForRebuild(ICanvasElement element) =>
            _instancia._elementos.Remove(element);

        public bool IsRebuildingLayout() => false;
        public bool IsRebuildingGraphics() => false;

        private readonly System.Collections.Generic.List<Graphic> _sucios = new();

        /// <summary>Marca un gráfico para reconstrucción.</summary>
        internal void RegistrarSucio(Graphic grafico)
        {
            if (grafico != null && !_sucios.Contains(grafico))
                _sucios.Add(grafico);
        }

        /// <summary>
        /// Reconstruye solo los gráficos sucios (ciclo de
        /// suciedad): OnPopulateMesh + subida al pase UI.
        /// </summary>
        public void ReconstruirSucios()
        {
            if (_sucios.Count == 0) return;
            var copia = _sucios.ToArray();
            _sucios.Clear();
            foreach (var g in copia)
                g.Rebuild(CanvasUpdate.PreRender);
        }
    }
}
