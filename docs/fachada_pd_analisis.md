# Análisis P-D: MultiInputSlider (18 en cuarentena)

Solo análisis, sin implementar hasta la orden de Rayo tras
verificar la cola de hubs.

## Qué era y qué ya se resolvió

En el volcado del 2026-12-11, `MultiInputSlider.cs` caía en
ronda 0 por seis tipos ausentes: `CanvasRenderer`,
`ICanvasElement`, `Mesh`, `SelectionState`, `UIVertex` y
`VertexHelper`. Todos existen ya: Mesh en el paquete 1 y los
cinco de UI canvas en el paquete 3. Aun así la remedición de
Rayo lo deja en cuarentena con 18 ocurrencias, así que lo que
falta ahora son **miembros** de esos tipos o de sus bases, no
tipos. Sin el volcado nuevo no puedo ver el mensaje exacto de
cada error; este análisis es contra la fachada real y el patrón
conocido de un control UI personalizado de Unity (un Slider
propio que dibuja su malla: hereda de Selectable o MaskableGraphic,
implementa ICanvasElement y rellena un VertexHelper).

## Huecos verificados en la fachada actual

En `Graphic` (`UnityEngineUI.cs:175`) faltan los miembros que
un gráfico personalizado sobrescribe o llama:

- `protected virtual void OnPopulateMesh(VertexHelper vh)` —
  el gancho central: sin él, un `override` da CS0115.
- `public virtual void SetAllDirty()` — solo existen los
  Set*Dirty parciales.
- `public virtual Material materialForRendering`.
- `public CanvasRenderer canvasRenderer` — acceso al renderer
  del propio elemento.
- `CrossFadeColor(...)` / `CrossFadeAlpha(...)` de Graphic.
- `protected virtual void OnCanvasHierarchyChanged()`.

En `Selectable` faltan probablemente:

- `protected SelectionState currentSelectionState` (el enum ya
  existe desde el paquete 3, la propiedad no).
- `protected virtual void DoStateTransition(SelectionState, bool)`.
- `public virtual void Select()` verificar si existe.
- `InstantClearState()`.

En `VertexHelper` (paquete 3) puede faltar:

- `FillMesh(Mesh mesh)` — volcar vértices/índices a un Mesh.
- `AddUIVertexStream` / `GetUIVertexStream`.
- `AddUIVertexQuad(UIVertex[])`.

En `CanvasRenderer` (paquete 3) puede faltar:

- `SetMesh(Mesh)`, `SetTexture(Texture)`, `SetAlpha(float)`,
  `SetColor(Color)`, `GetColor()`, `GetAlpha()`,
  `materialCount` ya existe, `popMaterialCount`,
  `hasMoved`, `hasPopInstruction`, `absoluteDepth`,
  `SetMaterial(Material, int)` ya existe.

## Mecanismo general que lo sostiene

Es el mismo patrón de los paquetes anteriores: miembros
generales de la API de Unity en la fachada, respaldo local
declarado donde el dibujo UI nativo no consume todavía la
malla del VertexHelper. El punto delicado no es compilar,
es la semántica: en Unity, `OnPopulateMesh` se invoca en la
reconstrucción del Canvas y la malla resultante se dibuja.
Aquí el dibujo UI va por controles nativos; un gráfico
personalizado compilaría y sus callbacks existirían, pero su
malla no se pintaría hasta que el frente de render UI consuma
VertexHelper → Mesh. Eso hay que declararlo en el cierre, no
fingirlo: compila y el estado vive, el dibujo personalizado
queda como paso de render.

## Techo esperado

18 ocurrencias cuelgan de MultiInputSlider; si el definidor
desbloquea, la cuarentena bajaría de 38 a ~20 (antes de contar
lo que la cola de hubs ya desbloquee en la remedición de
Rayo). Techo, no promesa: la cifra real es la remedición.

## Para cerrar el análisis haría falta

El volcado nuevo por archivo tras la cola (o los mensajes de
error de MultiInputSlider.cs) para no implementar miembros a
ciegas: con eso, el paquete P-D es una pasada quirúrgica como
la cola.

Consumo del análisis: 0 llamadas.
