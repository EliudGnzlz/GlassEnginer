# Diseño listo-para-implementar: render de malla UI personalizada

Sin implementar hasta la orden de Rayo tras verificar la cola
final. Base: análisis `docs/render_malla_ui_analisis.md` y el
estado tras el P-D (OnPopulateMesh real, FillMesh, CanvasRenderer
guardando la malla).

## API exacta del puente (capacidad nueva, al final)

Patrón de la casa: campos nuevos AL FINAL de la estructura de
callbacks UI, orden idéntico Rust/C#, delegados Cdecl, bool como
i32. En `crates/glass_scripting/src/host.rs` (trait que
implementa `crates/glass_app/src/main.rs`, familia
`ui_set_button_color_*`) y espejo en
`managed/GlassEngine.Core/RuntimeBridge.cs` + delegados en
Interop.

```rust
// Sube (o sustituye) la malla UI de una entidad. Devuelve false
// si la entidad no existe o los conteos son inválidos.
ui_set_custom_mesh(
    entity_id: u64,
    vertices: *const UiMeshVertex, vertex_count: u32,
    indices: *const u32, index_count: u32,
    texture_name: *const c_char, // "" = sin textura (color)
) -> bool
// Libera la malla UI de la entidad (al destruir el Graphic).
ui_clear_custom_mesh(entity_id: u64) -> bool
```

Formato de vértice (repr C, 9 f32 = 36 bytes):

```rust
#[repr(C)]
pub struct UiMeshVertex {
    pub x: f32, pub y: f32,          // píxeles, espacio local del RectTransform
    pub r: f32, pub g: f32, pub b: f32, pub a: f32, // color por vértice
    pub u: f32, pub v: f32,          // UV
    pub _pad: f32,
}
```

Límites declarados: máximo 65.536 vértices y 196.608 índices
por entidad (error con log si se supera, sin truncar en
silencio); índices fuera de rango rechazan la subida entera.

Lado C#: `RuntimeBridge.UiSetCustomMesh(entityId, UiMeshVertex[],
uint[], string)` con pinning de arrays; `Graphic.Rebuild` tras
FillMesh sube la malla con color por vértice (FillMesh se
amplía para no perder el color: nuevo método interno que
devuelve vértices completos, sin romper el FillMesh público).

## Ciclo de suciedad y reconstrucción

- `Graphic.SetVerticesDirty()` deja de ser no-op: marca el
  gráfico sucio en un registro C# (`CanvasUpdateRegistry`
  ya existe como respaldo; pasa a guardar la lista de sucios).
- Antes de dibujar el frame (gancho del huésped al final del
  tick de scripts), se reconstruyen los sucios:
  `Rebuild(CanvasUpdate.PreRender)` → OnPopulateMesh →
  FillMesh → subida por el puente. Un gráfico sin cambios no
  se reconstruye ni se resube.
- Cambios de RectTransform marcan sucio el gráfico de la
  entidad (OnRectTransformDimensionsChange ya existe en
  UIBehaviour; se conecta al registro).
- Al destruirse el Graphic/entidad: `ui_clear_custom_mesh`.

## Orden y recorte en el pase UI

- La malla se dibuja en el pase UI existente, en el orden de
  jerarquía del Canvas (profundidad DFS, como los controles
  nativos), transformada por el RectTransform de la entidad
  (posición/tamaño en píxeles del Canvas, pivote incluido).
- Recorte: rect del Canvas; máscaras (Mask/RectMask2D) fuera
  de alcance inicial, declarado.
- Textura: por nombre de asset como el resto de controles UI;
  sin textura, color por vértice con alfa (blend normal).
- Si la entidad también tiene control nativo (Text/Button…),
  la malla personalizada se dibuja en su posición de jerarquía
  igualmente; no sustituye al control.

## Riesgos

- Orden frente a controles nativos del mismo Canvas: se prueba
  en el físico con un control encima y debajo.
- Subidas por frame si el script marca sucio sin parar: acotado
  por el ciclo de suciedad y medible en el log de la sonda.
- Color/gamma: el pase UI del editor ya demostró desvíos gamma
  en colores oscuros (lección P1-2); medir con rojo puro
  (invariante) y con un color medio calibrado.
- VM/entorno: el físico exige Xvfb+Vulkan reparados, como
  siempre.

## Plan de test físico

Escena desechable con Canvas y un Graphic personalizado
(`GraficoSondaPD` ampliado) que dibuje un triángulo rojo y un
quad verde semitransparente vía OnPopulateMesh. Evidencia
medible: captura en Play + análisis de píxeles (conteo de
píxeles rojos dentro del rect esperado, verde con alfa
mezclado), orden frente a un Button nativo solapado, y
reconstrucción tras SetVerticesDirty cambiando el color
(segunda captura). GLOBAL OK con valores medidos, suite
completa y CI en verde, como el resto de bloques.

Consumo del diseño: 0 llamadas.
