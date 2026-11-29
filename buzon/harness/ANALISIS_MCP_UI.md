# Análisis — Frente tools MCP de UI

**Fecha:** 2026-11-29 · **Rama base propuesta:** `lu/mcp-ui` sobre la
punta de V7 (`450e3b8`) · **Orden:** Rayo, buzon `03a9a3b`
(«presenta el análisis del frente tools MCP de UI; cuando esté
completo doy la orden de trabajar»).
**Alcance cerrado:** DECISIÓN MCP UI de Rayo (buzon, línea 155,
2026-11-26, palabra del usuario aceptada). Este análisis la
aplica al estado actual verificado en `lu/v7-modos` y corrige
dos datos de su foto de 2026-11-26.

## 1. Alcance cerrado (DECISIÓN Rayo)

Control total: un agente por MCP debe **crear, leer, modificar
(componentes + estilo), verificar lo que puso y guardar, sin
tocar el editor a mano**.

- **NUEVAS (3):** `glass_ui_create` (control con preset
  Panel/Imagen/Texto/Boton/InputField/Canvas, colgado del Canvas
  indicado, con RectTransform inicial; devuelve id),
  `glass_ui_style_set` (estilo dinámico: conjunto cerrado de
  StyleProps + style_extra CSS con validación de parseo como el
  editor de V4a; expone por MCP la superficie `ui_set_*` de V4d)
  y `glass_ui_style_get` (estilo efectivo/resuelto + style_extra
  + qué campos pisa el estilo, como la marca «controlado por
  estilo» de V4a).
- **AMPLIACIONES (sin tool nueva):** `glass_component_get/set`
  añade InputField (al integrar V4) y LayoutGroup (en V5).
- **Absorbidas:** `glass_ui_document` por `glass_ui_tree` +
  `glass_component_get` + `glass_ui_style_get`;
  `glass_ui_element_set` por `glass_ui_create` +
  `glass_component_set`; si al implementar falta el documento
  crudo, se añade entonces.
- **FUERA DE ALCANCE:** interacción en runtime (pulsar botón,
  escribir en InputField, onClick) — es V6. Modos Camera/World
  (V7): con `glass_component_set` sobre Canvas, sin tool nueva
  salvo que V7 demuestre lo contrario.
- **Total UI específicas:** 6 (3 existentes + 3 nuevas).

## 2. Recon — estado actual verificado en `lu/v7-modos`

### 2.1 Correcciones a la foto de 2026-11-26

- **`tools/list` declara 76 tools, no 58.** El canónico «58» del
  inventario es de la auditoría del 2026-11-25; la lista creció
  desde entonces. Contado por extracción de los esquemas en
  `server.rs`: 76 nombres únicos, **incluidas las 7 de malla**
  (puerta por defecto `true`, `AtomicBool::new(true)`) y
  `glass_queue_submit` / `glass_queue_status` (que SÍ se
  declaran). La composición exacta del +18 frente al 58 no se
  puede itemizar (la lista de entonces no está en el repo) y no
  se afirma: lo verificado es el 76 actual. Tras este frente:
  **79** (nada se elimina: `glass_ui_document` /
  `glass_ui_element_set` nunca existieron como tools, fueron
  propuestas de auditoría). Las 3 tools nuevas entran sin
  puerta (precedente: `glass_set_ui_text` entró sin ella; las
  únicas con puerta son las 7 de malla).
- **`glass_editor_selection` y `glass_entity_duplicate` NO
  existen** en el servidor actual (0 ocurrencias en
  `server.rs`). La DECISIÓN los listaba como existentes; no
  están. No forman parte de este frente (fuera del alcance
  cerrado), pero el «control total» no los necesita: la
  selección del editor no es estado de escena y duplicar se
  cubre con `glass_ui_create` + `glass_component_set`.
- **LayoutGroup YA está en `glass_component_get/set`** (V5 lo
  integró: brazos get y set en `componentes.rs:81/123`, y la
  descripción de `glass_component_get` lo lista). La ampliación
  #2 es **verificación, no trabajo**: un test de round-trip por
  MCP.
- **InputField NO está en `glass_component_get/set`**
  (0 ocurrencias en `componentes.rs`; la descripción de
  `glass_component_get` no lo lista). La ampliación #1 es
  trabajo real: una línea en `COMPONENTES` + dos brazos
  (get_opt / set_opt). `UIInputFieldData` existe
  (`text`, `placeholder`, `font_size`, `color`) y se
  materializa con «InputField» en la lista de componentes
  (`scene.rs:2446`).

### 2.2 Lo que ya existe y se reutiliza

- **Lectura:** `glass_ui_tree` (rects del documento colocado V2
  para la resolución dada + factor del Canvas Scaler),
  `glass_ui_stats` (conteos + profundidad + factor),
  `glass_get_scene_hierarchy`, `glass_capture_viewport` (snapshot
  real o sintético marcado `synthetic: true`, nunca una captura
  falsa).
- **Escritura genérica:** `glass_create_entity` (nombre +
  lista de componentes; sin padre), `glass_component_get/set`
  (JSON parcial que fusiona; si falta el componente lo crea con
  defaults + los dados — `set_opt`, `componentes.rs:231`),
  `glass_destroy_entity`, `glass_set_ui_text` (crea el
  componente Text si falta).
- **Guardar:** `glass_scene_save` es APP_EXEC (la ejecuta la
  app; requiere el editor en marcha con `--mcp-live`). El paso
  «guardar» del control total solo funciona en ese modo.
- **Mutantes:** `is_mutating_tool` + `call_tool`
  (`server.rs:1243`): con el bucle bombeando se ENCOLA y espera
  hasta 15 s; sin bombeo se ejecuta directa y queda registrada.
  Las dos tools nuevas mutantes entran en esa lista;
  `glass_ui_style_get` es consulta y NO entra.
- **Escena compartida:** en `--mcp-live` el servidor recibe el
  mismo `Arc<Mutex<SceneState>>` de la app (`main.rs:3523`):
  las tools mutan la escena viva del editor.
- **Cascada de estilo** (`glass_ui/src/parser.rs`,
  `resolver_estilos`): defecto del tipo → capa del componente
  (texto: color/font_size; botón: target_graphic_color; imagen:
  color — la imagen gana al botón) → `style_extra` base →
  pseudo-estado. `parsear_estilo_extra` devuelve `EstilosExtra`
  { base, hover, active, disabled, focus, selected, avisos }:
  los avisos (propiedad desconocida, declaración sin `:`,
  pseudo-clase no soportada, valor inválido) son el mecanismo
  de validación.
- **El parser cubre los 28 campos de StyleProps con nombre CSS**
  (display, flex-direction, gap, padding, justify-content,
  align-items, width/height/min/max, aspect-ratio,
  background-color, background [gradiente], border-radius,
  border, box-shadow, opacity, overflow, color, font-size,
  letter-spacing, grid-template-columns, sort-order,
  override-sorting, text-overflow). Ningún campo queda fuera
  del CSS.
- **`ui_set_*` (17 fns, `main.rs:775-1070`) escriben en
  `style_extra`** vía `establecer_declaracion` (las de estilo)
  o en campos de componente (texto, fuente, sprite, anclas,
  tamaño). Viven en `App`, NO en el servidor MCP: las tools
  nuevas deben operar sobre `SceneState` directamente, como
  `glass_set_ui_text` (que muta `scene.entities`).
- **`style_extra_mut()`** (`scene.rs:2311`) devuelve el
  style_extra de la primera componente presente en orden
  Imagen > Texto > Botón — el mismo orden que la derivación y
  que el Inspector. El dueño del estilo efectivo es esa
  componente.
- **«Controlado por estilo»** (`inspector.rs:3082`): el
  Inspector calcula `estilos_efectivos =
  parsear_estilo_extra(css).base` y desactiva los campos de
  componente que el estilo pisa. `glass_ui_style_get` reproduce
  esa misma comparación campo a campo.
- **Presets del editor** (`hierarchy.rs:816`,
  `instantiate_preset`): Canvas (Transform+RectTransform+
  Canvas), Texto (Transform+RectTransform+Text), Botón (+Button
  +Text, texto «Button»), Panel (Imagen 200×200 +
  `background-color: #ffffff;`), Imagen (200×200 + blanco),
  InputField (Imagen+InputField 200×40 + blanco + texto
  [0.1,0.1,0.1,1]), Grupo Fila/Columna (Imagen+LayoutGroup,
  spacing 8), Rejilla (Imagen+GridLayoutGroup). **NO reutilizable
  directamente:** vive en `glass_editor` y `glass_editor`
  depende de `glass_mcp` — el sentido inverso sería un ciclo
  (`glass_mcp/Cargo.toml` no depende de `glass_editor`).
- **`create_entity` + `reparent`** (`scene.rs:2724/2791`):
  crean con `next_entity_id` y emparentan con protección de
  ciclos. `glass_create_entity` no expone padre: el hueco (d)
  de la DECISIÓN sigue abierto y lo cierra `glass_ui_create`.

### 2.3 Huecos que cierra el frente (verificados)

| # | Hueco | Estado |
|---|---|---|
| (a) | Superficie de estilo V4d sin tool MCP | Abierto: `ui_set_*` solo en App/C# |
| (b) | InputField fuera de `componentes.rs` | Abierto (una línea + dos brazos) |
| (c) | LayoutGroup fuera de `componentes.rs` | **Cerrado ya (V5)** — solo falta el test MCP |
| (d) | Sin creación UI con presets ni colgado al Canvas | Abierto: `glass_create_entity` no tiene padre |

### 2.4 Detalle: la verruga «UIText»

`glass_set_ui_text` (`server.rs:4711`) añade `"UIText"` a
`ent.components` cuando crea el componente; la materialización
(`scene.rs`) y el resto del motor usan `"Text"`. Es la ÚNICA
ocurrencia de `"UIText"` en `glass_core`, `glass_mcp` y
`glass_app`. Nada la lee hoy (el Inspector y
`componente_json` miran los `Option`, no la cadena), pero la
lista de componentes queda inconsistente según por dónde se
creó el texto. Propuesta: arreglarla en este frente (pasar a
`"Text"` + test), porque la lista de componentes es superficie
de este frente.

## 3. Diseño

### 3.1 `glass_ui_create`

- **Parámetros:** `preset` (requerido; enum: `Panel`,
  `Imagen`, `Texto`, `Boton`, `InputField`, `Canvas`),
  `canvas_id` (requerido salvo `preset == Canvas`; debe
  existir y tener componente Canvas, si no error -32004),
  `parent_id` (opcional; si viene, debe existir y tener
  RectTransform — Canvas o cualquier control UI — y su cadena
  de ancestros debe contener un Canvas; es la vía para colgar
  hijos bajo un Panel con LayoutGroup), `name` (opcional; por
  defecto el del preset), `rect` (opcional; JSON parcial de
  RectTransform: `anchored_position`, `size_delta`,
  `anchor_min/max`, `pivot` — se aplica con
  `aplicar_componente`, que rechaza números no finitos),
  `style` (opcional; objeto CSS como en `glass_ui_style_set`
  §3.2, aplicado al style_extra del control).
- **Comportamiento:** se valida TODO antes de crear
  (canvas/padre, finitud del `rect`, parseo del `style`): si
  algo falla no se crea ninguna entidad (atómica). Se crea con
  `SceneState::create_entity` (mismos componentes que el preset
  del editor), se aplica `rect` y `style` si vienen, y se hace
  `reparent(nuevo, parent_id o canvas_id)`. El `reparent` solo
  toca los punteros padre/hijos: los campos del RectTransform
  son valores relativos al padre y se guardan tal cual, así que
  el orden rect→reparent es irrelevante. Para `preset ==
  Canvas` no se cuelga (es raíz; `canvas_id: null` explícito
  también vale como raíz — un segundo Canvas se crea como
  raíz). Si vienen `canvas_id` y `parent_id` a la vez, manda
  `parent_id` (debe ser descendiente de ese Canvas; si no lo
  es, error). Preset Canvas + `style` → error (un Canvas no
  tiene dueño de estilo). Crear bajo un Canvas en fallback es legal (el
  fallback es estado de render por frame, no propiedad de la
  entidad: el control pinta como Overlay por fallback).
- **Devuelve:** `{ entity_id, preset, parent, name,
  rect_transform, reference_resolution }` (el RectTransform
  tal cual se guarda — campos relativos al padre — y la
  resolución de referencia del Canvas; el rect colocado en px
  lo da `glass_ui_tree`).
- **Errores:** canvas inexistente / sin Canvas (-32004);
  `parent_id` inexistente / sin RectTransform / sin Canvas
  ancestro (-32004); preset desconocido (invalid_params, lista
  los válidos); rect inválido (el error de
  `aplicar_componente`, finitud incluida); style inválido (los
  avisos del parser, §3.2).
- **Dónde viven los presets (D1):** en `glass_core`, junto a
  `create_entity` (nueva fn `crear_control_ui` o módulo
  `presets_ui` en `scene.rs`), con los MISMOS valores que
  `instantiate_preset` del editor; el editor se refactoriza
  para llamarla (sin cambiar su comportamiento; sus tests de
  presets siguen pasando; el reparent de
  `HierarchyAction::CreateChild` no se toca: la fn de
  presets crea SIN reparent, como `instantiate_preset`).
  Alternativas rechazadas: duplicar los presets en
  `glass_mcp` (deriva: dos fuentes de verdad para «qué es un
  Panel») y mover `instantiate_preset` a `glass_ui` (el preset
  crea entidades, no documentos; su sitio natural es junto a
  `create_entity`). Los presets de grupo (Fila/Columna/
  Rejilla) NO entran como presets de esta tool: se crean
  como Panel + `glass_component_set` con LayoutGroup y los
  hijos con `parent_id` = panel (el alcance cerrado lista 6
  presets).

### 3.2 `glass_ui_style_set`

- **Parámetros:** `entity_id` (requerido),
  `styles` (objeto: nombre CSS → valor en texto, p. ej.
  `{ "background-color": "#ff0000", "opacity": "0.5" }`),
  `style_extra` (opcional; texto CSS completo, incluidos
  bloques `:hover`/`:active`/`:focus`/`:selected`/
  `:disabled`).
- **Comportamiento:** el dueño del estilo es la primera
  componente presente (Imagen > Texto > Botón, mismo orden
  que `style_extra_mut()`). El InputField no tiene
  `style_extra` propio: su texto entra en la cascada vía el
  texto sintetizado (`texto_de_input`, con su color/font_size)
  y su estilo se cuelga de la Imagen del preset. Si la entidad
  no tiene ninguna de las tres → error (no hay dónde colgar el
  estilo; una entidad Canvas tampoco tiene dueño).
  `styles` se fusiona declaración a declaración en el bloque
  base con `establecer_declaracion` (como `ui_set_*`);
  `style_extra`, si viene, se FUSIONA por bloques con la nueva
  `fusionar_estilo_extra` (base + cada pseudo-bloque; los
  bloques nuevos se añaden; nada se pierde). Orden dentro de
  la llamada: primero `style_extra`, después `styles` (los
  `styles` ganan en conflicto: son los valores explícitos de
  la llamada). `style_extra: ""` borra el texto completo
  (distinto de ausente = no tocar); `styles: {}` es no-op.
  **Validación (tolerante, como el editor de V4a):** se
  parsea el resultado con `parsear_estilo_extra`; las
  declaraciones válidas se aplican y los avisos se devuelven
  en `warnings` (no es error). El editor muestra los avisos
  en vivo y aplica lo válido (`inspector.rs:676-679`); la
  tool hace lo mismo. El conjunto aceptado es el del parser:
  colores `#rrggbb`/`rgba()` (sin nombres), números con `px`
  o pelados (sin `em`/`rem`/`%`), opacity 0..1, enums
  cerrados. `glass_mcp` ya depende de `glass_ui`, así que
  `establecer_declaracion` se llama directamente desde el
  servidor (no se mueve nada); es genérica y escribe los 28
  campos del parser (los 17 `ui_set_*` son solo llamadores).
- **Devuelve:** `{ entity_id, owner, style_extra, effective,
  warnings }` (el texto resultante, el estilo efectivo base
  como mapa CSS — §3.3 — y los avisos del texto resultante,
  que pueden no estar vacíos en éxito).
- **Mutante:** entra en `is_mutating_tool` (cola como las
  demás escrituras).
- **Nota:** `styles` acepta SOLO nombres CSS del conjunto
  cerrado (los 28 del parser). Un nombre fuera del conjunto
  es aviso del parser → no se aplica, se devuelve en
  `warnings`. No se acepta snake_case: el cable es CSS, como
  el `style_extra` que el editor muestra. El CSS es
  declarativo y node-agnóstico: se aceptan los 28 campos sea
  cual sea el dueño y el pintor decide qué aplica por tipo de
  nodo; `style_get` muestra lo que resuelve.

### 3.3 `glass_ui_style_get`

- **Parámetros:** `entity_id` (requerido),
  `state` (opcional; `base` | `hover` | `active` |
  `disabled` | `focus` | `selected`; por defecto `base`).
- **Devuelve:** `{ entity_id, owner, style_extra,
  effective, layers, overridden, warnings }`.
  `effective` es `resolver_estilos(nodo, estado)` con el
  pseudo-estado pedido (la cascada completa: defecto del
  tipo + componente + style_extra + pseudo-capa), como MAPA
  CSS (propiedad → valor en texto, solo los campos fijados).
  `layers` separa el origen: `{ default, component,
  style_base, pseudo }`, cada una como mapa CSS. `overridden`
  es la lista de nombres CSS que la base declara y que mapean
  a un campo de componente (presencia, no diferencia de
  valor: declara el campo aunque el valor coincida con el del
  componente) — ver tabla. `overridden` describe siempre la
  capa BASE (como el Inspector); `effective` es por el estado
  pedido. `warnings` son los avisos del `style_extra` actual.
  Sin dueño de estilo: `owner: null`, `style_extra: ""`,
  `effective` = defecto+componente, `overridden: []`.
- **Consulta:** NO entra en `is_mutating_tool`.
- **Serialización:** el cable es CSS en los dos sentidos
  (get y set hablan el mismo idioma: el round-trip
  get→modificar→set funciona verbatim). NO se añade
  `Serialize` a `StyleProps`: M2 escribe un formateador
  `StyleProps → mapa CSS` en `glass_ui` (`parser.rs`,
  junto a `color_a_css`). Los tipos anidados son todos datos
  planos (f32/String/enums con payload f32), así que el
  formateador es trivial.

**Tabla `overridden`:** el estilo base declara el campo CSS →
pisa el campo de componente:

| CSS | Campo de componente que pisa |
|---|---|
| `background-color` | `Image.color` / `Button.target_graphic_color` (gana Image) |
| `color`, `font-size` | `Text.color` / `Text.font_size`; `UIInputFieldData.color` / `font_size` (vía texto sintetizado) |
| `gap`, `padding`, `justify-content`, `align-items` | `LayoutGroup.spacing` / `padding` / `alignment` (eje principal / cruzado) |
| `grid-template-columns` | `GridLayoutGroup` (plantilla de columnas) |
| `background` (gradiente), `border-radius`, `border`, `box-shadow`, `opacity`, `letter-spacing`, `overflow`, `text-overflow` | Sin campo de componente: solo estilo (el pintor los lee de `StyleProps`) |
| `display`, `flex-direction`, `width`, `height`, `min/max-*`, `aspect-ratio`, `sort-order`, `override-sorting` | Sin campo de componente: solo estilo |

### 3.4 Ampliación InputField

- Añadir `"InputField"` a `COMPONENTES` +
  `"InputField" => get_opt(&ent.ui_input_field, n)` +
  `"InputField" => set_opt(&mut ent.ui_input_field, &mut
  ent.components, n, parcial)`.
- Actualizar la descripción de `glass_component_get/set`
  (añadir InputField a la lista).
- Test de round-trip por MCP (get tras set, con los 4
  campos) + test de creación (set sobre entidad sin el
  componente lo crea con defaults + dados, como
  `component_set` documenta; los 4 campos tienen default
  serde, así que el parcial funciona). Test de estilo sobre
  el preset InputField: el dueño es la Imagen y `overridden`
  lista `color`/`font-size` (vía el texto sintetizado).

### 3.5 Ampliación LayoutGroup (verificación)

- Sin cambio de código: brazos ya existen. Test de
  round-trip por MCP (direction/spacing/padding/alignment +
  child_control_*/child_force_expand_*) + test de creación
  + round-trip de `GridLayoutGroup`
  (cell_size/spacing/padding/start_corner/start_axis/
  alignment). Los dos structs son solo String/f32/[f32;N]/
  bool con defaults serde; `alignment` usa cadenas planas
  (los alias se resuelven en uso, no en serde). Si el test
  revela algo, se arregla dentro de este paquete y se anota.

### 3.6 Camera/World por `glass_component_set`

- Sin tool nueva: el brazo `Canvas` de `componentes.rs`
  serializa `CanvasData` completo (`render_mode`,
  `camera`, `plane_distance`, `sorting_order`,
  `reference_resolution`, `match_width_or_height`).
- **Validación de `camera`:** el dispatch de
  `glass_component_set` valida, ANTES de aplicar, que un
  `camera` en un Canvas apunte a una entidad existente CON
  componente Camera; si no, error y nada se aplica.
  `componentes.rs` sigue siendo local a la entidad por
  diseño; la validación vive en la capa MCP, que sí ve la
  escena. Las demás validaciones dependientes de modo son de
  la migración al cargar escena.
- Test por MCP: set de `render_mode: ScreenSpaceCamera`
  + `plane_distance` + `sorting_order` sobre un Canvas y
  get que lo devuelve idéntico (round-trip); modo World;
  `camera: 9999` → error, Canvas intacto; cambio de modo con
  hijos; creación bajo un Canvas en fallback.

### 3.7 La verruga «UIText»

- `glass_set_ui_text`: `"UIText"` → `"Text"` al añadir a
  `ent.components` + test que crea texto por MCP y comprueba
  que la lista contiene `"Text"`, NO contiene `"UIText"` y no
  duplica `"Text"` si ya estaba. Verificado: la única
  ocurrencia Rust de la cadena como nombre de componente es
  `server.rs:4711-12` (los hits de `port_canvas_ui.rs` son el
  nombre del tipo `UITextData`); la lista SÍ persiste a disco
  pero `parsear_escena` materializa los `Option` desde los
  campos JSON, no desde la lista — una escena vieja con
  `"UIText"` carga bien y la cadena es inerte. (El Duplicate
  del editor no copia `ui_*` en absoluto: hueco preexistente
  del editor, no de este frente.)

## 4. Paquetes (orden de implementación)

1. **M1 — Ampliaciones + verruga:** InputField en
   `componentes.rs` + descripciones + tests de round-trip
   (InputField, LayoutGroup, GridLayoutGroup) + fix «UIText»
   + test. Sin tools nuevas. (Base para todo lo demás.)
2. **M2 — `glass_ui_style_get`:** formateador `StyleProps →
   mapa CSS` en `glass_ui` + schema + dispatch (consulta) +
   tests (efectivo con y sin style_extra, capas, pseudo-
   estado, overridden con la tabla, sin dueño, warnings del
   texto actual, round-trip get→modificar→set).
3. **M3 — `glass_ui_style_set`:** `fusionar_estilo_extra`
   en `glass_ui` + schema + dispatch (mutante) + validación
   tolerante (aplicar lo válido + `warnings`) + tests (base,
   pseudo vía style_extra, fusión sin perder la base,
   borrado con `""`, entidad sin dueño, Canvas con style,
   `styles`+`style_extra` a la vez, aviso sin aplicar).
4. **M4 — `glass_ui_create`:** presets en `glass_core` +
   refactor del editor a la misma fn (sus tests de presets
   intactos; el reparent de `CreateChild` no se toca) +
   schema + dispatch (mutante) + tests (6 presets, colgado
   al Canvas, `parent_id` bajo un grupo con LayoutGroup,
   rect/style opcionales, atomicidad — error sin crear nada
   —, Canvas raíz/segundo Canvas, errores de canvas/preset/
   padre).
5. **M5 — Cierre:** guion completo de agente (escena vacía
   → preset Canvas → Panel + Botón + InputField → Panel con
   LayoutGroup + 2 hijos → `style_set` → verificar con
   `style_get` + `glass_ui_tree` → `glass_capture_viewport`
   + medida de píxeles del `background-color` en el rect
   esperado → `glass_scene_save` en `--mcp-live`), con
   aserciones por paso; barrido S1–S23 (toca
   S10/S14/S21/S23; el resto no tocado con motivo);
   actualizar el inventario (76 → 79) y `docs/UI.md`
   (sección MCP: las 6 tools UI); consumo. Si el guion
   demuestra que falta el documento crudo para verificar, se
   añade `glass_ui_document` entonces (cláusula de la
   DECISIÓN).

## 5. Criterios de aceptación

- Un agente que solo habla MCP puede: crear un Canvas en
  escena vacía; crear un Panel, un Botón con texto y un
  InputField colgados de él; crear un Panel con LayoutGroup
  con 2 hijos; ponerles estilo (fondo, radio, opacidad,
  borde, letter-spacing); leer el estilo efectivo, sus capas
  y qué campos pisa; hacer round-trip get→modificar→set de
  un valor de estilo; verificar los rects con
  `glass_ui_tree`; capturar el viewport y medir el
  `background-color` en el rect esperado; guardar la escena.
  Todo sin tocar el editor.
- `tools/list` declara 79 tools; `is_mutating_tool` cubre
  las 2 nuevas mutantes y NO la de consulta.
- Suite en verde (pipeline exacto del CI); el refactor del
  editor no cambia ningún preset (sus tests pasan sin tocar)
  ni el flujo de `CreateChild` (el reparent sigue donde
  estaba).
- La validación CSS es tolerante como el editor: aplica lo
  válido y devuelve los avisos; lo inválido no se aplica.
  La fusión de `style_extra` no pierde la base ni los
  pseudo-bloques. `glass_ui_create` es atómica: un error no
  deja entidades a medias.
- Camera/World se ponen y se leen por `glass_component_set`
  sin tool nueva; `camera` inválida se rechaza antes de
  aplicar.

## 6. Preguntas para los peces — todas resueltas

Las 6 preguntas del borrador quedaron cerradas por las
resoluciones (`RESOLUCIONES_PECES_MCP_UI.md`): Q1 presets en
`glass_core` sin reparent (refactor, no duplicar); Q2 cable
CSS en los dos sentidos; Q3 tolerante como el editor; Q4
fusión por bloques; Q5 mapas CSS + capas; Q6 `parent_id`
para mover/colgar (crear bajo otro padre) y `style_extra:
""` como borrado. No queda ninguna pregunta abierta para
Rayo en este análisis: el trabajo puede ordenarse tal cual.

## 7. Consumo

- Plan: Opus1 prompt 23.874 B / contenido 15.676 (razonamiento
  no reportado por la pasarela); Opus2 prompt 24.291 B /
  contenido 17.269; DeepSeek (entero) prompt 22.055 B (6.447
  tokens) / razonamiento 129.584 (32.683 tokens) / contenido
  12.408; Kimi 0.
- Resoluciones: `RESOLUCIONES_PECES_MCP_UI.md` (24 APLICADO,
  9 REBATIDO, 5 RESUELTO por verificación, 2 ANOTADO).
