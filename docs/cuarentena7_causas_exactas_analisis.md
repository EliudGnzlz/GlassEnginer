# Cuarentena 7 causas exactas — análisis

Fecha: 2026-12-14. Rama: `lu/cuarentena7-causas-exactas`
sobre main `d68c208`. Censo: 975/969/969, cuarentena 7.

Causas: CS0246 ×18, CS0029 Vector2 ×2, CS0019, CS0103,
CS0117, CS1061, CS1503.

Análisis con DeepSeek flash (paquete entero, thinking sin
capar): lista de tipos/miembros que un MultiInputSlider de la
época usa. Contrastada contra la fachada, faltan
`AnimationTriggers` y miembros de Selectable
(`animationTriggers`, `spriteState`, `image`).

## Techo declarado

Si la raíz depende de esta capa, cuarentena 7 → ~0-2. Techo,
no promesa; remedición de Rayo.

## Consumo

DeepSeek flash: 1 llamada, 301 prompt / 16.085 completion
(12.336 razonamiento).
