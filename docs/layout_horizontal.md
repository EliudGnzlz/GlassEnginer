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
tiene mecanismo real y, como en Unity, recalcula en las dos
fases: el eje controlado depende del otro, que el grupo padre
puede cambiar en la fase contraria. Sin padre `RectTransform`,
`FitInParent`/`EnvelopeParent` no escriben nada (declarado), y
la duplicidad con `UnityEngine.AspectRatioFitter` (string,
puente nativo) queda declarada para unificar en su bloque.

Reparto de los grupos: eje principal según preferred del hijo y
eje cruzado a tamaño completo disponible con `childControl*`
(divergencia declarada frente a Unity, donde sin forceExpand el
hijo cruzado recibe su preferred).

Convención del rect propio: origen en la esquina inferior
izquierda, `anchoredPosition` desde esa esquina (dorado 25/0/85),
con el tamaño del `RectTransform` propio nazca de escena o por
`AddComponent`. Deuda declarada: no es el `anchoredPosition`
centrado en el ancla de Unity, y sin registro driven persistente
(el grupo reescribe posiciones en cada reconstrucción).

Dorado: sonda E2E `layout_dorado_e2e` con asserts exactos —
25/0/85, cola 1/2, ascenso 1, fitter 110/100, aislamiento de
fase con centinelas en los tres grupos, anidados Grid→Horizontal
y Grid→Vertical que solo salen con colocación top-down en su
eje, fitter vertical 90/60 con hijos y=50/15, aspecto 80x40 /
120x60, aspecto en grupo estirado 200x100 y en grupo vertical
con hermano y=140, preferredWidth=0 con x=0/25 y empate de
fitter a igual prioridad ganando el máximo 50.
