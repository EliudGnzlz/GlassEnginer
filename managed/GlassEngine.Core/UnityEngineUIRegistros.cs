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

        // Espejo de pertenencia: registrar/desregistrar miles de
        // gráficos de canvas es O(1); la baja es perezosa (sale de
        // la lista al leerla) para no pagar List.Remove O(n) por
        // gráfico en teardown.
        private static readonly HashSet<Graphic> _registrados =
            new(ReferenceEqualityComparer.Instance);
        // Espejo de presencia física en la lista: sin él,
        // Register→Unregister→Register antes de leer añadía una
        // segunda copia y el RemoveAll de la baja perezosa ya no
        // la eliminaba (el conjunto volvía a contener el gráfico),
        // rompiendo la idempotencia. Re-registrar con la copia aún
        // en lista solo restaura la pertenencia, sin duplicar.
        private static readonly HashSet<Graphic> _enLista =
            new(ReferenceEqualityComparer.Instance);
        private static bool _listaSucia;

        public static void RegisterGraphicForCanvas(Canvas canvas, Graphic graphic)
        {
            if (graphic != null && _registrados.Add(graphic)
                && _enLista.Add(graphic))
                _graficos.Add(graphic);
        }

        public static void UnregisterGraphicForCanvas(Canvas canvas, Graphic graphic)
        {
            if (graphic != null && _registrados.Remove(graphic))
                _listaSucia = true;
        }

        public static IList<Graphic> GetGraphicsForCanvas(Canvas canvas)
        {
            if (_listaSucia)
            {
                _graficos.RemoveAll(g => !_registrados.Contains(g));
                // Resincronizar presencia física: lo retirado de la
                // lista puede volver a registrarse y debe re-entrar.
                _enLista.Clear();
                foreach (var g in _graficos)
                    _enLista.Add(g);
                _listaSucia = false;
            }
            return _graficos;
        }
    }

    /// <summary>
    /// Registro de reconstrucción del Canvas y fase Canvas general
    /// del motor (puente Canvas/DDOL), espejo del mecanismo Unity:
    /// <c>Canvas.willRenderCanvases</c> + <c>CanvasUpdateRegistry</c>
    /// con <c>CanvasUpdate.Layout</c>/<c>PreRender</c>, que en Unity
    /// corre también en Edit porque la vista se sigue pintando.
    ///
    /// Mecanismo: el motor (Rust, <c>render_frame</c>) llama UNA vez
    /// por frame pintado a la fase pre-render
    /// (<c>RuntimeBridge.CanvasUpdatePhase</c> →
    /// <see cref="EjecutarFaseCanvas"/>), tras el tick de scripts
    /// (Update/LateUpdate), la física y la animación del frame, y
    /// antes de construir los lotes UI y renderizar. Orden del
    /// frame: scripts → física/animación → fase Canvas → render.
    /// En Edit no hay tick de scripts de usuario (solo
    /// [ExecuteAlways], que ticka tras presentar: lo que ensucie
    /// se drena en la fase del frame siguiente, antes de pintar),
    /// pero la fase Canvas sí corre antes de pintar la vista; en
    /// pausa también, porque se sigue renderizando. El tick Play
    /// ya NO hace flush: esta fase es el único drenaje, así que no
    /// hay doble reconstrucción en Play.
    ///
    /// Dentro de la fase, en orden: <c>Canvas.preWillRenderCanvases</c>,
    /// <c>Canvas.willRenderCanvases</c> (aquí puede suscribirse
    /// cualquier sistema general —p. ej. una cola de layout— para
    /// drenar lo suyo antes de pintar, en Edit y en Play), drenaje
    /// de elementos de layout registrados
    /// (<c>Rebuild(CanvasUpdate.Layout)</c> + <c>LayoutComplete</c>)
    /// y drenaje gráfico (<c>Rebuild(CanvasUpdate.PreRender)</c> +
    /// <c>GraphicUpdateComplete</c>, incluidos los <see cref="Graphic"/>
    /// marcados con <c>SetVerticesDirty</c>). Lo que se ensucie
    /// DURANTE el drenaje se procesa en la misma fase en pasadas
    /// siguientes, con tope: si un elemento se re-ensucia sin fin,
    /// la fase corta al llegar al tope y lo pendiente queda para
    /// el frame siguiente (declarado, nunca un bucle infinito
    /// dentro del render). Una excepción de un elemento o
    /// suscriptor no aborta la fase ni pierde el resto de la cola:
    /// se cuenta, se loguea por el llamador vía
    /// <see cref="UltimosFallosFase"/> y se sigue con el siguiente.
    /// Los elementos destruidos (<c>IsDestroyed()</c>) se saltan y
    /// salen de la cola sin reconstruir.
    ///
    /// Límites declarados frente a Unity: no hay fases
    /// Prelayout/PostLayout/LatePreRender separadas (el drenaje es
    /// Layout → PreRender en una pasada por cola); el orden dentro
    /// de cada cola es el de registro, sin ordenar por profundidad
    /// de jerarquía (eso es del sistema de layout que se registre,
    /// no de esta fase); y <c>Canvas.ForceUpdateCanvases</c> ejecuta
    /// esta misma fase de inmediato, como en Unity.
    /// </summary>
    public class CanvasUpdateRegistry
    {
        private static readonly CanvasUpdateRegistry _instancia = new();

        // Colas separadas como en Unity: layout y gráfico no se
        // mezclan (antes el registro gráfico caía en la lista de
        // layout y nadie la drenaba).
        private readonly List<ICanvasElement> _layout = new();
        private readonly List<ICanvasElement> _graficosElementos = new();
        private readonly List<Graphic> _sucios = new();

        // Espejos de pertenencia de las tres colas: registrar es
        // O(1) (sin Contains O(n) por elemento) y desregistrar solo
        // quita del espejo; el drenaje salta lo desregistrado. Sin
        // esto, ensuciar/desregistrar un canvas de miles de
        // elementos quedaba O(n²).
        private readonly HashSet<ICanvasElement> _layoutSet =
            new(ReferenceEqualityComparer.Instance);
        private readonly HashSet<ICanvasElement> _graficosSet =
            new(ReferenceEqualityComparer.Instance);
        private readonly HashSet<Graphic> _suciosSet =
            new(ReferenceEqualityComparer.Instance);

        // Espejos de presencia física en cada lista, como en
        // GraphicRegistry: Register→UnRegister→Register antes del
        // drenaje no añade una segunda copia (que el drenaje
        // reconstruiría dos veces, porque el espejo de pertenencia
        // vuelve a contener el elemento). Se limpian al drenar,
        // cuando la lista se vacía: re-registrar durante el propio
        // Rebuild entra como registro nuevo para la pasada
        // siguiente, igual que antes.
        private readonly HashSet<ICanvasElement> _layoutEnLista =
            new(ReferenceEqualityComparer.Instance);
        private readonly HashSet<ICanvasElement> _graficosEnLista =
            new(ReferenceEqualityComparer.Instance);
        private readonly HashSet<Graphic> _suciosEnLista =
            new(ReferenceEqualityComparer.Instance);

        // Reentrancia: ForceUpdateCanvases o un suscriptor que
        // dispare la fase dentro de la fase no la re-ejecuta; la
        // pasada en curso ya drena lo que se ensucie.
        private bool _enFase;
        private bool _reconstruyendoLayout;
        private bool _reconstruyendoGraficos;

        public static CanvasUpdateRegistry instance => _instancia;

        // Contadores medidos de la fase (sonda E2E y diagnóstico):
        // fases ejecutadas en Edit y en juego, elementos
        // reconstruidos por cola y fallos de la última fase.
        internal static long FasesEnEdit;
        internal static long FasesEnJuego;
        internal static long ReconstruidosLayout;
        internal static long ReconstruidosGraficos;
        internal static int UltimosFallosFase;

        // Estáticos como en el ugui de la época; la instancia
        // sigue existiendo para el ciclo de suciedad.
        public static void RegisterCanvasElementForLayoutRebuild(ICanvasElement element)
        {
            if (element != null && _instancia._layoutSet.Add(element)
                && _instancia._layoutEnLista.Add(element))
                _instancia._layout.Add(element);
        }

        public static void RegisterCanvasElementForGraphicRebuild(ICanvasElement element)
        {
            if (element != null && _instancia._graficosSet.Add(element)
                && _instancia._graficosEnLista.Add(element))
                _instancia._graficosElementos.Add(element);
        }

        public static void UnRegisterCanvasElementForRebuild(ICanvasElement element)
        {
            // Baja perezosa: fuera de los espejos; las listas se
            // filtran al drenar (sin List.Remove O(n) por elemento).
            _instancia._layoutSet.Remove(element);
            _instancia._graficosSet.Remove(element);
            if (element is Graphic grafico)
                _instancia._suciosSet.Remove(grafico);
        }

        /// <summary>Como en Unity: true mientras la fase drena layout.</summary>
        public bool IsRebuildingLayout() => _reconstruyendoLayout;

        /// <summary>Como en Unity: true mientras la fase drena gráficos.</summary>
        public bool IsRebuildingGraphics() => _reconstruyendoGraficos;

        /// <summary>Marca un gráfico para reconstrucción.</summary>
        internal void RegistrarSucio(Graphic grafico)
        {
            if (grafico != null && _suciosSet.Add(grafico)
                && _suciosEnLista.Add(grafico))
                _sucios.Add(grafico);
        }

        // Tope de pasadas por fase: lo re-ensuciado durante el
        // drenaje entra en la misma fase, pero un elemento que se
        // ensucia a sí mismo sin fin no cuelga el render.
        private const int MaxPasadasFase = 8;

        /// <summary>
        /// Ejecuta la fase Canvas general (ver el resumen de la
        /// clase): eventos pre-render de <see cref="Canvas"/> y
        /// drenaje de las colas layout y gráfica. La llama el motor
        /// una vez por frame pintado, también en Edit;
        /// <paramref name="enJuego"/> solo alimenta los contadores
        /// (la fase corre igual). Devuelve cuántos elementos
        /// reconstruyó en total. Reentrante-segura: si ya hay una
        /// fase en curso, devuelve 0 sin re-ejecutar.
        /// </summary>
        internal int EjecutarFaseCanvas(bool enJuego)
        {
            if (_enFase) return 0;
            _enFase = true;
            int fallos = 0;
            int reconstruidos = 0;
            try
            {
                if (enJuego) FasesEnJuego++;
                else FasesEnEdit++;

                fallos += Canvas.DispararPreWillRenderCanvases();
                fallos += Canvas.DispararWillRenderCanvases();

                for (int pasada = 0; pasada < MaxPasadasFase; pasada++)
                {
                    if (_layoutSet.Count == 0 && _graficosSet.Count == 0
                        && _suciosSet.Count == 0)
                        break;
                    reconstruidos += DrenarLayout(ref fallos);
                    reconstruidos += DrenarGraficos(ref fallos);
                }
                return reconstruidos;
            }
            finally
            {
                UltimosFallosFase = fallos;
                _enFase = false;
            }
        }

        private int DrenarLayout(ref int fallos)
        {
            if (_layout.Count == 0) return 0;
            var copia = _layout.ToArray();
            _layout.Clear();
            _layoutEnLista.Clear();
            var vigentes = new HashSet<ICanvasElement>(_layoutSet, ReferenceEqualityComparer.Instance);
            _layoutSet.Clear();
            int hechos = 0;
            _reconstruyendoLayout = true;
            try
            {
                foreach (var elemento in copia)
                {
                    if (elemento == null || !vigentes.Contains(elemento))
                        continue;
                    try
                    {
                        if (elemento.IsDestroyed())
                            continue;
                        elemento.Rebuild(CanvasUpdate.Layout);
                        elemento.LayoutComplete();
                        hechos++;
                        ReconstruidosLayout++;
                    }
                    catch (System.Exception ex)
                    {
                        fallos++;
                        UnityEngine.Debug.LogError(
                            $"[CanvasUpdate] Rebuild(Layout) falló en {elemento.GetType().Name}: {ex.Message}");
                    }
                }
            }
            finally
            {
                _reconstruyendoLayout = false;
            }
            return hechos;
        }

        private int DrenarGraficos(ref int fallos)
        {
            if (_graficosElementos.Count == 0 && _sucios.Count == 0) return 0;
            var elementos = _graficosElementos.ToArray();
            _graficosElementos.Clear();
            _graficosEnLista.Clear();
            var vigentes = new HashSet<ICanvasElement>(_graficosSet, ReferenceEqualityComparer.Instance);
            _graficosSet.Clear();
            var sucios = _sucios.ToArray();
            _sucios.Clear();
            _suciosEnLista.Clear();
            var suciosVigentes = new HashSet<Graphic>(_suciosSet, ReferenceEqualityComparer.Instance);
            _suciosSet.Clear();
            int hechos = 0;
            _reconstruyendoGraficos = true;
            try
            {
                foreach (var elemento in elementos)
                {
                    if (elemento == null || !vigentes.Contains(elemento))
                        continue;
                    try
                    {
                        if (elemento.IsDestroyed())
                            continue;
                        elemento.Rebuild(CanvasUpdate.PreRender);
                        elemento.GraphicUpdateComplete();
                        hechos++;
                        ReconstruidosGraficos++;
                    }
                    catch (System.Exception ex)
                    {
                        fallos++;
                        UnityEngine.Debug.LogError(
                            $"[CanvasUpdate] Rebuild(PreRender) falló en {elemento.GetType().Name}: {ex.Message}");
                    }
                }
                foreach (var grafico in sucios)
                {
                    if (grafico == null || !suciosVigentes.Contains(grafico))
                        continue;
                    try
                    {
                        if (grafico.IsDestroyed())
                            continue;
                        grafico.Rebuild(CanvasUpdate.PreRender);
                        grafico.GraphicUpdateComplete();
                        hechos++;
                        ReconstruidosGraficos++;
                    }
                    catch (System.Exception ex)
                    {
                        fallos++;
                        UnityEngine.Debug.LogError(
                            $"[CanvasUpdate] Rebuild(PreRender) falló en {grafico.GetType().Name}: {ex.Message}");
                    }
                }
            }
            finally
            {
                _reconstruyendoGraficos = false;
            }
            return hechos;
        }

        /// <summary>
        /// Reconstruye solo los gráficos sucios (ciclo de
        /// suciedad): OnPopulateMesh + subida al pase UI. Se
        /// conserva como drenaje gráfico suelto para quien lo
        /// llamaba; el camino del motor es la fase completa
        /// (<see cref="EjecutarFaseCanvas"/>), que incluye este
        /// drenaje sin duplicarlo.
        /// </summary>
        public void ReconstruirSucios()
        {
            // Reentrancia rechazada como en la fase: llamarlo desde
            // un suscriptor willRenderCanvases o desde el Rebuild de
            // un elemento no drena gráficos antes que layout ni
            // entra recursivamente en el drenaje en curso (la fase
            // en curso ya procesa lo ensuciado en sus pasadas).
            if (_enFase || _reconstruyendoGraficos || _reconstruyendoLayout)
                return;
            int fallos = 0;
            DrenarGraficos(ref fallos);
            UltimosFallosFase = fallos;
        }
    }
}
