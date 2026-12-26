# layout por fases (horizontal/vertical)

Mecanismo Unity (Auto Layout): por eje, entrada bottom-up
(`CalculateLayoutInputHorizontal/Vertical`, hijos antes que el
padre) y colocación top-down (`SetLayoutHorizontal/Vertical`,
padre antes que los hijos). Eje horizontal completo y luego el
vertical completo, porque el alto puede depender del ancho ya
fijado. `LayoutRebuilder` corre ese orden; a igual profundidad el
autocontrolador dimensiona su objeto antes de que el grupo del
mismo objeto coloque a los hijos.

Cada fase escribe solo su eje en Horizontal, Vertical y Grid
(posición y `sizeDelta` de ese eje; el otro queda intacto).
`ContentSizeFitter` ajusta solo el eje de su fase según
`horizontalFit`/`verticalFit`, contra el `ILayoutElement` de
mayor `layoutPriority` que declara el valor. `AspectRatioFitter`
tiene mecanismo real: `HeightControlsWidth` escribe el ancho en
la fase horizontal, `WidthControlsHeight` el alto en la vertical,
y `FitInParent`/`EnvelopeParent` calculan cada eje desde el rect
del padre en su fase; sin padre `RectTransform` esos dos modos no
escriben nada (declarado).

Convención del rect propio: origen en la esquina inferior
izquierda, `anchoredPosition` desde esa esquina (dorado 25/0/85),
con el tamaño del `RectTransform` propio nazca de escena o por
`AddComponent`. Deuda declarada: no es el `anchoredPosition`
centrado en el ancla de Unity, y sin registro driven persistente
(el grupo reescribe posiciones en cada reconstrucción).

Dorado: sonda E2E `layout_dorado_e2e` con asserts exactos —
25/0/85, cola 1/2, ascenso 1, fitter 110/100, aislamiento de
fase con centinelas en los tres grupos, anidado Grid→Horizontal
que solo sale con la fase vertical top-down, fitter vertical
90/60 y aspecto 80x40 / 120x60.
