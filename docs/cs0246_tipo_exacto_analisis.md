# CS0246 tipo exacto — análisis

Fecha: 2026-12-14. Rama: `lu/cs0246-tipo-exacto` sobre main
`da48122`. Censo: 975/969/969, cuarentena 7.

## Hallazgo

`Slider`, `Toggle`, `Scrollbar` y `Dropdown` solo existen en
el namespace `UnityEngine` (respaldo viejo), no en
`UnityEngine.UI`, donde viven en Unity. Código con
`using UnityEngine.UI` que los usa sin calificar — o que los
califica como UI — da CS0246. Un slider múltiple toca Slider
constantemente: candidato directo del ×18.

## Techo declarado

Si la raíz es esta familia, cuarentena 7 → ~0-2. Techo, no
promesa; remedición de Rayo. Si el tipo exacto era otro, el
volcado lo dice y se añade en la misma rama.

## Propuesta

Slider/Toggle/Scrollbar/Dropdown en UnityEngine.UI como
Selectable con respaldo local declarado y eventos Unity.
