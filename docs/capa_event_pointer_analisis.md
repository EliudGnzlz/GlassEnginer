# Capa Event.isPointer/pointerType — análisis

Fecha: 2026-12-13. Rama: `lu/capa-event-pointer` sobre main
`358eae4`. Censo: 975/969/969, cuarentena 7.

## Lo que pide la remedición

Event.isPointer/pointerType y los miembros que quedan: CS0117
Event/Text, CS1061 Event/Font/Text/TextGenerator, CS1503
Texture2D, CS1674 VertexHelper, CS0029 Vector2.

Lectura general (sin adaptar a ningún paquete):

- **CS1674 VertexHelper**: el código lo usa en un `using`; en
  Unity VertexHelper es `IDisposable`. Añadir la interfaz con
  Dispose que limpia.
- **Event**: `isPointer`, `pointerType` + enum `PointerType`
  (Mouse/Touch/Pen), `isPointerDown/Up` derivados del tipo.
- **Text**: `GetGenerationSettings` ya existe;
  `RegisterDirtyMaterialCallback` y `pixelsPerUnit` ya están;
  se añade `cachedTextGeneratorForLayout` ya existente y
  `OnRebuildRequested` como respaldo.
- **Texture2D CS1503**: `LoadImage(byte[], bool)` y
  `LoadRawTextureData(byte[])` con firma Unity.
- **Vector2 CS0029**: conversión implícita Vector3→Vector2 ya
  existe; se añade `Vector2(float)` constructor de un valor.

## Techo declarado

Si la raíz depende de esta capa, cuarentena 7 → ~0-2. Techo, no
promesa; remedición de Rayo.

## Propuesta

Implementar la capa completa como capacidad general Unity,
respaldo declarado, nada adaptado a NeoFPS.
