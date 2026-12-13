# Raíz de la cuarentena 7 — análisis

Fecha: 2026-12-12. Rama: `lu/raiz-cuarentena-7` sobre main
`c8803b8`. Censo de partida: 975/969/969, cuarentena 7.

## Lo que queda

Según la remedición de Rayo, la raíz restante es
MultiInputSlider con cascada QuickOptionsPopup/FirearmOverheat,
por miembros de Event, Text, Font, TextGenerator, VertexHelper,
Texture2D y Vector2 que el código de la época usa y la fachada
aún no expone.

Sin el volcado exacto de errores, el análisis cubre la familia
general de cada tipo que un slider de esa época toca de verdad:

- **Texture2D**: `SetPixel`/`GetPixel`/`SetPixels`/`GetPixels`/
  `Apply`/`Resize`/`EncodeToPNG` (respaldo en memoria).
- **Vector2**: `sqrMagnitude`, `normalized`, `Normalize`,
  `Distance`, `Lerp`, `Dot`, `Scale`, operadores.
- **VertexHelper**: `AddTriangle`, `PopulateUIVertex`,
  `GetUIVertex`.
- **Text**: `cachedTextGenerator` ya existe; `FontTextureChanged`
  y `RegisterDirtyVerticesCallback` como respaldo.
- **Font**: `textureRebuildCallback` estático.
- **TextGenerator**: `GetVerticesArray`, `GetCharactersArray`,
  `GetLinesArray`.
- **Event**: `isPointer`, `pointerType` como respaldo.

## Techo declarado

Si la raíz entera depende de esta familia, cuarentena 7 → ~0-2.
Techo, no promesa: la remedición es de Rayo y puede revelar la
siguiente capa interna, como pasó con el DIM y los miembros
internos.

## Propuesta

Implementar la familia completa como capacidad general de la API
de Unity, respaldo local declarado donde no haya efecto nativo,
nada adaptado a NeoFPS. Si algún error concreto no cae en esta
familia, el volcado nuevo lo dice y se añade en la misma rama.
