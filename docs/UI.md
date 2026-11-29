# Sistema de UI de GlassEngineR

## Resumen

La UI de juego es un **Canvas** al estilo Unity, con tres modos de
render (V7). Se dibuja mediante un pase 2D propio sobre la escena
3D; no utiliza egui, que está reservado al editor.

Los elementos de UI son entidades de la escena. Sus datos se
almacenan como componentes y se resuelven con la misma lógica para
pintado, hit-test de botones y drag & drop.

## Modos de render del Canvas (V7)

El campo `render_mode` del Canvas admite tres valores (como en
Unity):

| Modo | Valor | Comportamiento |
|---|---|---|
| Overlay | `ScreenSpaceOverlay` | Pinta por encima de todo, a pantalla completa. Es el modo histórico (V1–V5) y el valor por defecto. |
| Camera | `ScreenSpaceCamera` | El canvas se pinta en un quad 3D colocado delante de una cámara, a `plane_distance` de ella (o a la distancia derivada del fov si no se fija). |
| World | `WorldSpace` | El canvas se pinta en un quad 3D guiado por el Transform de su entidad (la posición es el pivote, como en Unity), con una sola cara visible. |

Campos nuevos del Canvas (V7):

- `camera`: id de la entidad cámara que usa el modo Camera (opcional; si no se indica, manda la cámara de la vista).
- `plane_distance`: distancia fija del quad Camera a la cámara (opcional; si no se indica, se deriva del fov: `d = (alto_viewport / 2) / tan(fov / 2)`).
- `sorting_order`: orden de pintado entre canvases (entero, por defecto 0; mayor = más arriba). En caso de empate decide la profundidad desde la cámara de la vista, y después el índice de entidad.

El Inspector ofrece los tres modos en un desplegable, con los
campos de Camera (cámara, distancia) y World y una fila «Orden:»
para `sorting_order`.

### Cómo se pintan los quads

- **Camera**: cada canvas tiene su propio render target (RT) con
  extent `redondear(viewport × s)` (mínimo 1 px), donde `s` es el
  factor del Canvas Scaler. El quad mide el viewport (no la RT) y
  se dibuja en el pase 3D, con test de profundidad activado.
- **World**: la RT tiene extent `redondear(size_delta)` limitado a
  `[1, 4096]` por eje. El quad lo guía el Transform (posición =
  pivote) y se dibuja en el pase 3D, con una sola cara (cull BACK).
- **Overlay**: se pinta en su propio pase, DESPUÉS del pase 3D:
  todo Overlay queda por encima de cualquier quad Camera/World,
  sea cual sea el `sorting_order`.

Hay un pool de 32 sets de descriptores de canvas; si se supera, el
canvas sobrante no se pinta y se avisa una vez por frame.

### Fallback (Camera sin cámara válida)

Si un canvas Camera no tiene cámara válida (el campo `camera`
apunta a una entidad inexistente o sin componente cámara, o no hay
cámara de vista), el canvas **se pinta como Overlay** (fallback D1)
y se avisa una sola vez al cambiar a ese estado (no hay spam por
frame). El fallback participa en el orden de pintor junto con los
Overlay puros. La interacción (clic y drag) sigue el mismo camino:
un canvas en fallback se clica como Overlay.

### Oclusión

La geometría 3D **no ocluye** los clics de UI: un clic sobre un
canvas registra aunque un cubo 3D tape visualmente ese punto
(política documentada de V7; el raycast de UI no tiene en cuenta la
oclusión por geometría). El quad sí respeta la profundidad al
pintarse (un oclusor 3D puede tapar visualmente el quad).

### Interacción (clic y drag)

- El picking recorre los canvases de arriba a abajo (inverso del
  orden de pintor): primero Overlay/fallback, luego los quads
  Camera/World en orden inverso de dibujo.
- El clic guarda el canvas y el modo al pulsar; en la suelta
  comprueba que el modo no haya cambiado (si cambió, se cancela).
- El drag remapea el puntero a px de canvas **cada frame** con el
  estado actual del canvas (si el canvas se mueve o la cámara
  orbita, el elemento sigue al puntero). Si el remapeo falla un
  frame (quad de canto, cara trasera, sin cámara), el drag se
  congela en el último px válido; si el canvas o la entidad
  arrastrada desaparece, se cancela (el elemento vuelve a su
  sitio, sin `on_drag_end`).
- Al soltar sin destino, el elemento vuelve a su posición inicial
  (por diseño; la evidencia de un drag está a mitad de gesto).
- La Y de `anchored_position` crece hacia arriba (Unity): el drag
  la tiene en cuenta (el arrastre hacia abajo baja el elemento).

## Componentes

- **Canvas**: define el espacio raíz de la UI y la configuración del escalado.
- **RectTransform**: describe posición, tamaño, anclas y pivote.
- **Text**: texto con fuente TTF de `assets/fonts`, además de fuente y alineación seleccionables por entidad.
- **Button**: botón con color de gráfico y etiqueta.
- **Image**: sprite y tinte, con preservación de proporción opcional mediante `preserve aspect`.
- **LayoutGroup**: organiza automáticamente los hijos UI directos.

Texto, imágenes, botones y rectángulos también son accionables desde scripts C# mediante las clases `Text`, `Image`, `Button` y `RectTransform`.

El sistema incluye drag & drop con casillas receptoras, pensado para interfaces como inventarios.

## RectTransform y anclas

`RectTransformData` contiene:

- `anchored_position`
- `size_delta`
- `anchor_min`
- `anchor_max`
- `pivot`

Se sigue la convención de Unity:

- Las anclas usan coordenadas normalizadas `0..1` relativas al rectángulo padre.
- `(0,0)` corresponde a la esquina inferior izquierda.
- El pivote es el punto del rectángulo que se coloca en la posición anclada.
- **`anchored_position[1]` crece hacia arriba** (la Y del anclado es
  Y-arriba, mientras que la Y del rectángulo pintado crece hacia
  abajo).

Cuando `anchor_min == anchor_max`, el elemento usa su posición anclada y `size_delta` como tamaño.

Cuando `anchor_min != anchor_max`, el rectángulo se **estira con el padre**. Su tamaño es el espacio comprendido entre ambas anclas más `size_delta`. Por ejemplo, unas anclas `(0,1)-(1,1)` producen una banda superior que se estira horizontalmente.

La resolución vive en `glass_core`:

- `resolve_ui_rect_in` resuelve un elemento contra un rectángulo padre.
- `resolve_ui_rect` lo resuelve contra la pantalla.

Por compatibilidad histórica, el tamaño pintado se limita a un mínimo de **10 px**, pero la posición se calcula usando el tamaño original sin aplicar ese mínimo.

## Jerarquía

Cada elemento se resuelve contra el rectángulo de su **ancestro UI más cercano**, es decir, su padre en la jerarquía de entidades, no directamente contra la pantalla.

La entidad `Canvas` actúa como espacio raíz: su rectángulo representa la pantalla en unidades de referencia. Esto permite anidar elementos y mantener posiciones y estiramientos relativos a contenedores intermedios.

## Canvas Scaler

El `Canvas` declara:

- `reference_resolution`: resolución de referencia; por defecto, **1920×1080**.
- `match_width_or_height`: `0` prioriza el ancho, `1` prioriza el alto y `0,5` mezcla ambos.

El factor por ancho es el ancho de pantalla dividido entre el ancho de referencia; el factor por alto se calcula de forma equivalente. El factor final interpola **logarítmicamente** ambos factores según `match_width_or_height`, como «Scale With Screen Size» de Unity.

Equivalentemente, el factor final es el factor de ancho elevado a `1 - match`, multiplicado por el factor de alto elevado a `match`.

Todo el layout se calcula primero en unidades de referencia y se multiplica por el factor final al terminar. Así, la misma escena conserva sus proporciones a distintas resoluciones.

## Layout groups

Una entidad con `LayoutGroup` recoloca a sus hijos UI directos dentro de su rectángulo, respetando el orden de escena.

Parámetros:

- `direction`: horizontal o vertical.
- `spacing`: separación entre hijos.
- `padding`: márgenes `[izquierda, arriba, derecha, abajo]`.
- `alignment`: `start`, `center` o `end`.

Los hijos se disponen en fila o columna y **conservan su tamaño**. Esta versión no incluye Control Size.

Un ejemplo completo está en `assets/scenes/Fase5Layout.scene.json`: contiene una banda superior con anclas estiradas `(0,1)-(1,1)`, un título hijo de esa banda y un panel inferior estirado con un `LayoutGroup` horizontal centrado de tres botones.

## Versión de escena y migración (V7)

Las escenas llevan `ui_schema_version` (actual: **1**). Al cargar
una escena con versión anterior, la migración corrige los campos
de UI en memoria (idempotente, sin tocar el archivo salvo que el
editor guarde):

- `render_mode` inválido → `ScreenSpaceOverlay` (con aviso).
- `camera` que no existe o no tiene componente cámara → `None`
  (con aviso).
- `plane_distance` no finito o ≤ 0 → `None`, es decir, distancia
  derivada (con aviso: «se usa la distancia derivada»).
- `reference_resolution` degenerada (algún componente ≤ 0) o
  `match_width_or_height` fuera de `[0,1]` → factor de escala 1
  (clamp silencioso; el valor se conserva en disco).

Contrato de validación en runtime (para escenas v1 que nunca pasan
por la migración): una `plane_distance` inválida se trata como
`None` (derivada) en el pase, en el mapeo del puntero y en la lista
de picking — los cuatro sitios coinciden, así que un canvas con
`plane_distance` inválida pinta Y se clica en la derivada. Un
`render_mode` inválido se trata como Overlay en el pase, en el
mapeo y en la colocación. No hay `world_units_per_px`: el tamaño
de un canvas World lo da la escala de su Transform.

Al cargar una escena, el editor guarda una copia de seguridad
`<escena>.scene.json.pre-ui.bak` (una sola vez); esa copia es el
estado previo a la migración.

Los prefabs con canvas se revalidan siempre al instanciarse (sin
puerta de versión).

## Prefabs

Los prefabs (`.prefab.json`) admiten `variant_of` y
`variant_overrides` (variantes base+diffs en cadena, con detección
de ciclos) e instancias anidadas con vínculo vivo. Un prefab con
un canvas inválido se corrige al instanciarse, igual que una
escena al cargarse.

## Inspección por MCP

- `glass_ui_tree`: devuelve el factor de escala y el rectángulo en píxeles de cada elemento para una resolución dada.
- `glass_ui_stats`: devuelve conteos y profundidad de la jerarquía de UI.

## Control por MCP (frente MCP UI)

Un agente puede crear, leer, modificar y guardar UI sin tocar el
editor, con estas 6 tools (76 → 79 en `tools/list`; en vivo el
editor sirve 72 porque la puerta del complemento MeshForge, en
pausa, oculta sus 7 tools):

- `glass_ui_create` (mutante): crea un control de un preset con los
  mismos valores que el editor — Panel, Imagen, Texto, Boton,
  InputField o Canvas. Parámetros: `preset` (obligatorio),
  `canvas_id` (obligatorio salvo para Canvas; la entidad nace bajo
  ese Canvas), `parent_id` (opcional: cuelga la entidad bajo otro
  control con RectTransform que descienda de un Canvas; si también
  se da `canvas_id`, el padre debe descender de ese Canvas),
  `name` (opcional; vacío = nombre del preset), `rect` (parcial de
  RectTransform), `style` (objeto CSS, se fusiona sobre el estilo
  del preset). Un Canvas es siempre raíz: no admite `canvas_id`,
  `parent_id` ni `style`. La creación es atómica: si algún
  parámetro es inválido no se crea nada. No hay `sibling_index` ni
  `is_active`: el orden entre hermanos es el orden de creación.
  Los presets de grupo (fila, columna, rejilla) no son presets de
  la tool: se hacen creando un Panel, poniéndole LayoutGroup con
  `glass_component_set` y creando los hijos con `parent_id`.
- `glass_ui_style_get` (consulta): estilo efectivo de un control
  como mapas CSS — `style_extra`, `effective` (cascada resuelta
  para el estado pedido: base, hover, active, disabled, focus,
  selected), `layers` (defecto del tipo, componente, base del
  style_extra, pseudo-estado), `overridden` (campos de componente
  que el estilo pisa) y `warnings` (avisos de parseo del
  style_extra actual).
- `glass_ui_style_set` (mutante): fusiona `style_extra` (texto
  CSS, `""` lo borra todo) y después `styles` (objeto CSS
  propiedad → valor; gana en conflicto) sobre el bloque base del
  style_extra. Validación tolerante como el editor: lo válido se
  aplica y lo inválido se devuelve en `warnings` sin aplicarse.
  Pero los errores de tipo son duros y atómicos: `styles` no
  objeto, valor no escalar, valor o clave con `;`, `{` o `}`
  (inyectaría declaraciones) devuelven -32602 sin mutar nada.
  Devuelve `owner`, `style_extra`, `effective` y `warnings`.
- `glass_component_get` / `glass_component_set`: además de los 24
  componentes, cubren `InputField` y `LayoutGroup` (round-trip
  exacto; el alineado usa las cadenas de siempre).
- `glass_set_ui_text`: escribe el texto de un control (antes
  registraba el componente como «UIText»; ahora «Text»).

Reglas comunes: el dueño del estilo es Image > Text > Button (en
un Boton el estilo va al texto); sin dueño — incluido un Canvas —
`glass_ui_style_set` da -32602. Entidad inexistente: -32004 (las
tools de estilo y creación; `glass_component_set` usa -32001).
`style_extra` se fusiona por bloques (base + pseudo-estados) y los
avisos del texto actual y del nuevo se unen, no se pierden. El
documento crudo no se expone por MCP (no existe
`glass_ui_document`): la verificación se hace con `style_get` +
`glass_ui_tree` y con la captura del viewport. La interacción en
runtime (clics, drags) no es parte de este frente (V6, fuera).

## Límites conocidos

- La previsualización del editor no compone la jerarquía ni aplica el Canvas Scaler. El runtime sí lo hace.
- Los `LayoutGroup` se configuran manualmente en JSON; todavía no tienen Inspector ni API C#.
- El pase Overlay no pinta en el binario de juego puro (sin
  editor): los canvas Overlay y en fallback son clicables pero
  invisibles en ese binario (hallazgo H-P5-1, frente del
  presentador standalone). En el editor (GameView) sí se ven.
- Duplicar una entidad con canvas en el editor no copia su canvas
  (hueco preexistente del editor, fuera de V7).
- Escribir «NaN» en un campo flotante del Inspector lo acepta y el
  guardado puede fallar (preexistente, todos los campos flotantes
  del editor).
- Diferidos de V7 (no implementados): oclusión por geometría 3D en
  el raycast de UI; previsualización de Camera/World en la
  SceneView; viewports de cámara no completos; escala de render
  por canvas y antialiasing; varios `is_main`; hover en
  Camera/World; camino de proyección MVP; deudas de texto
  (D-V3-1/2/3) y de `:hover`/`:active` (D-V4-1).
