# Análisis: paso de render pendiente (malla VertexHelper → Mesh en CanvasRenderer)

Solo análisis, sin implementar hasta la orden de Rayo.

## Estado tras el P-D

`Graphic.OnPopulateMesh(VertexHelper)` es gancho virtual real;
`Graphic.Rebuild(PreRender)` lo invoca, `VertexHelper.FillMesh`
vuelca vértices/UV/índices a un `Mesh` y `CanvasRenderer.SetMesh`
lo guarda recuperable (`GetMesh`). Lo que falta es que el render
UI nativo pinte esa malla. Hoy el dibujo UI va por controles
nativos (Text/Button/Image… con su puente), no por mallas de
gráficos personalizados.

## Qué falta, por capa

1. **Puente C# → nativo**: no hay capacidad para subir una malla
   UI arbitraria por entidad. Haría falta una capacidad nueva al
   final de los callbacks UI (patrón ya usado en física): subir
   vértices (posición, color, UV), índices y textura/material
   del elemento, con un id de malla UI por entidad y liberación
   al destruir. Sin esto, la malla vive solo en C#.
2. **Render nativo**: el pase UI dibuja controles conocidos;
   haría falta un camino de dibujo de malla UI genérica en el
   espacio del Canvas (posición en píxeles del RectTransform,
   orden por jerarquía/profundidad, recorte por máscara si
   aplica), reutilizando el pipeline de sprites/UI existente
   si lo hay, o un pipeline simple posición+color+UV.
3. **Ciclo de reconstrucción**: hoy `Rebuild` solo corre si el
   script lo llama. Unity lo dispara el CanvasUpdateRegistry
   cuando algo está sucio (SetVerticesDirty etc., hoy no-ops).
   Haría falta que el motor marque sucio al cambiar el
   RectTransform y reconstruya antes de dibujar, o al menos
   reconstruir en el primer frame de Play y ante SetAllDirty.
4. **Datos que FillMesh aún no vuelca**: color por vértice y
   normales/tangentes se pierden (Mesh guarda posición, UV e
   índices). Para pintar fiel hace falta color por vértice en
   el formato de subida.

## Orden sugerido si Rayo lo ordena

Primero la capacidad de puente + dibujo de malla UI genérica
con color por vértice (lo mínimo para que un MultiInputSlider
se vea), después el ciclo de reconstrucción por suciedad.
Cada paso con sonda en Play y captura medida, como el resto.

## Riesgos

- Orden de dibujo y recorte: sin ellos, la malla puede pintar
  sobre controles que deberían taparla.
- Rendimiento: subir malla cada frame si el script reconstruye
  sin parar; el ciclo por suciedad lo acota.
- Máscaras (Mask/RectMask2D): fuera de alcance inicial,
  declarado.

Consumo del análisis: 0 llamadas.
