# Raíz CS0246 de la cuarentena 7 — análisis

Fecha: 2026-12-14. Rama: `lu/raiz-cs0246` sobre main actual.
Censo: 975/969/969, cuarentena 7.

## Lo que pide la remedición

MultiInputSlider CS0246 ×18 (tipo no encontrado) y cascada
CS0029 Vector2, CS0019, QuickOptionsPopup, RenderMode,
Event/Text/Font/TextGenerator, Texture2D.

Hallazgo general: `RenderMode` solo existe anidado en `Canvas`,
pero en Unity es `UnityEngine.RenderMode` de nivel superior —
código que lo usa sin calificar da CS0246. Faltan también tipos
UI corrientes: `CanvasScaler`, `GraphicRaycaster`,
`StandaloneInputModule`.

## Techo declarado

Si la raíz depende de estos tipos, cuarentena 7 → ~0-2. Techo,
no promesa; remedición de Rayo.

## Propuesta

Añadir RenderMode de nivel superior (Canvas.renderMode pasa a
usarlo), CanvasScaler, GraphicRaycaster y StandaloneInputModule
como capacidad general Unity con respaldo declarado.
