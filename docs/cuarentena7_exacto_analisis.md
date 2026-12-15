# Cuarentena 7 exacto — análisis

Fecha: 2026-12-15. Rama: `lu/cuarentena7-exacto` sobre main
`c2a3643`. Volcado exacto 2026-12-15: raíz única
MultiInputSlider; los otros 6 caen por dependencia.

Mapeo causa → arreglo general:
- CS0019 RenderMode: Canvas.renderMode usa el RenderMode de
  nivel superior, como Unity; fuera el anidado.
- Font.HasCharacter(char), Event.PopEvent(Event),
  Event.rawType, TextGenerator.rectExtents,
  Text.GetTextAnchorPivot, Graphic.PixelAdjustPoint.
- CS0029: conversión implícita Vector2 → Vector4.
- CS1503 Texture2D: Material.SetTexture(string/int, Texture).
- Method group: propiedad de TextGenerator/Text que en la
  fachada era método; se revisa al implementar.

## Techo declarado

Cuarentena 7 → 0-2 si la raíz compila. Techo, no promesa;
remedición de Rayo.

## Consumo

DeepSeek flash: 1 llamada, 162 prompt / 2.875 completion
(2.584 razonamiento).
