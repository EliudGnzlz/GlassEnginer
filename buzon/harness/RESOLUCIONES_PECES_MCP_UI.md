# Resoluciones — Peces del análisis MCP UI

**Fecha:** 2026-11-29 · **Documento:** `ANALISIS_MCP_UI.md`
**Peces:** Opus1 (create + style_set) prompt 23.874 B / contenido
15.676; Opus2 (style_get + ampliaciones + paquetes) prompt 24.291 B
/ contenido 17.269; DeepSeek (entero) prompt 22.055 B (6.447
tokens) / razonamiento 129.584 (32.683 tokens) / contenido 12.408.
Kimi 0.

**Balance:** APLICADO 24, REBATIDO 9, ANOTADO 2, RESUELTO por
verificación 5. Sin ESCALAR: todas las decisiones pendientes las
cierra este documento con evidencia en código verificada ANTES de
resolver (no se resuelve nada «porque lo dice el pez»).

**Decisiones de diseño que cambian el análisis (resumen):**
(1) El cable es CSS en los dos sentidos: `style_get` devuelve el
estilo efectivo y las capas como mapas CSS (propiedad → valor en
texto), y `style_set` acepta CSS. No se añade `Serialize` a
`StyleProps`; en su lugar M2 escribe un formateador
`StyleProps → CSS` en `glass_ui`. (2) La validación es TOLERANTE
como el editor de V4a: se aplica lo válido y se devuelven los
avisos; nada se rechaza en bloque. (3) `style_extra` se FUSIONA
por bloques (base + pseudo-estados), no se sustituye; `""`
borra. (4) `glass_ui_create` gana `parent_id` (cuelga hijos
bajo un grupo con LayoutGroup) y es atómica (validar antes de
crear). (5) `camera` inválida se valida en el dispatch MCP
antes de aplicar.

## Opus1 (create + style_set)

- **B1 Dueño del estilo para InputField — APLICADO en sustancia,
  sin cambio en `style_extra_mut()`.** Verificado en código:
  el preset InputField lleva Imagen+InputField (`hierarchy.rs`),
  así que el dueño existe (la Imagen). El texto del InputField
  SÍ entra en la cascada: `texto_de_input` (`derivacion.rs:24`)
  sintetiza un `UITextData` con el `color`/`font_size` del
  campo (placeholder al 50 % de alfa), y `capa_componente` lo
  lee como texto. Lo que B1 acierta: el InputField no tiene
  `style_extra` propio y un InputField pelado (sin
  Imagen/Texto/Botón, creado solo por `component_set`) no tiene
  dueño → `style_set` da error, como cualquier entidad sin
  dueño. Decisión: el orden de dueño sigue Imagen > Texto >
  Botón; la tabla de `overridden` (§3.3) gana las filas de
  InputField (color/font-size → `UIInputFieldData` vía el texto
  sintetizado). M1 añade test: estilo sobre un InputField del
  preset funciona (dueño = Imagen) y `overridden` lista
  color/font-size.
- **B2 Fusión de `style_extra` — APLICADO.** Nueva fn en
  `glass_ui` (`parser.rs`): `fusionar_estilo_extra(actual,
  nuevo)` — parsea el texto entrante bloque a bloque y aplica
  cada declaración al bloque correspondiente del texto existente
  (base + `:hover`/`:active`/`:focus`/`:selected`/`:disabled`,
  con `establecer_declaracion` por bloque; los bloques nuevos se
  añaden). `styles` se fusiona en la base; `style_extra` se
  fusiona por bloques. Nada se pierde en silencio; la respuesta
  devuelve el texto resultante. `style_extra: ""` borra todo
  (M5, §3.2).
- **B3 Reparent dentro/fuera de `crear_control_ui` — APLICADO.**
  Verificado: `instantiate_preset` NUNCA reparenta; el reparent
  lo hace `HierarchyAction::CreateChild` después
  (`hierarchy.rs:691`). La fn de `glass_core` crea SIN
  reparent; la tool y el editor reparentan después cada uno.
  El refactor del editor deja intacto el reparent de
  `CreateChild`. D1 CERRADA: presets en `glass_core`, sin
  duplicar (la alternativa de duplicar con test de paridad
  queda rechazada: dos fuentes de verdad para «qué es un
  Panel»).
- **M1 Canvas raíz / segundo Canvas — APLICADO.**
  `canvas_id` es opcional; ausente (o `null`) + preset Canvas =
  Canvas raíz (`parent: None`). Un segundo Canvas se crea como
  raíz. Queda escrito en §3.1.
- **M2 sibling_index / is_active / parent no-Canvas —
  APLICADO en parte.** `glass_ui_create` gana `parent_id`
  (opcional): si viene, debe existir y tener RectTransform
  (Canvas o cualquier control UI); la cadena de ancestros debe
  contener un Canvas, si no error. Si no viene, manda
  `canvas_id`. Esto cierra el hueco de los hijos de un
  LayoutGroup (DS Bloqueante). `sibling_index` e `is_active`:
  FUERA de alcance — el motor no tiene API para ninguno; el
  orden dentro de un grupo es el de creación (orden de
  `children`). Queda como límite documentado.
- **M3 Validación estricta — APLICADO (cambia a tolerante).**
  Verificado: el editor de V4a NO rechaza — `bloque_estilo_css`
  (`inspector.rs:450`) parsea y muestra «avisos en vivo»
  (`inspector.rs:676-679`) mientras aplica lo válido. La
  DECISIÓN dice «validación de parseo como el editor de V4a»:
  eso es tolerante. `style_set` aplica las declaraciones
  válidas y devuelve `warnings` con los avisos del texto
  resultante (nuevos + preexistentes); lo inválido no se aplica.
  El conjunto aceptado queda documentado desde el parser
  (`parser.rs:181` `parse_color`, `:112` `parse_px`):
  colores `#rrggbb`/`rgba()` (sin nombres), números con `px` o
  pelados (sin `em`/`rem`/`%`), opacity 0..1, enums cerrados.
  Un nombre de color o `10em` da aviso y no se aplica — no es
  error.
- **M4 style_set no devuelve effective — APLICADO.**
  `style_set` devuelve `{ entity_id, owner, style_extra,
  effective, warnings }` con el `effective` base como mapa CSS
  (§3.3, resolución Opus2-B1). Una sola llamada verifica lo que
  puso.
- **M5 Borrado de estilo — APLICADO.** `style_extra: ""`
  borra el texto completo (distinto de ausente = no tocar).
  `styles: {}` es no-op. Escrito en §3.2.
- **M6 Verruga UIText — APLICADO.** La condición de reversión
  queda cerrada por la verificación de Opus2-B9/B10 (ver
  abajo): la única ocurrencia Rust es `server.rs:4711-12`; los
  hits de `port_canvas_ui.rs` son el nombre del TIPO
  `UITextData`. El test comprueba: la lista contiene `"Text"`,
  NO contiene `"UIText"`, y no duplica `"Text"` si ya estaba.
- **m1 Cable CSS vs snake_case — APLICADO (decidido: CSS).**
  El cable es CSS en los dos sentidos (§3.2/§3.3). Queda
  anotado como decisión deliberada: campos de componente =
  JSON snake_case, estilo = CSS — dos lenguajes con frontera
  clara (el `style_extra` que el editor muestra).
- **m2 Grupo Fila/Columna/Rejilla — APLICADO.** Con `parent_id`
  la receta queda cerrada y documentada: crear Panel →
  `component_set` con LayoutGroup → crear hijos con
  `parent_id` = panel. Los presets de grupo siguen fuera
  (alcance cerrado).
- **m3 Finitud en `rect` — REBATIDO.** Verificado:
  `preparar` llama a `comprobar_finitos`
  (`componentes.rs:171-207`): cualquier número no finito en el
  JSON parcial es error. Al delegar `rect` en
  `aplicar_componente`, la finitud ya está cubierta.
- **m4 Recuento neto / colisión — APLICADO.** Verificado por
  extracción: los 3 nombres no existen entre los 76; nada se
  elimina (`glass_ui_document`/`glass_ui_element_set` nunca
  existieron como tools, fueron propuestas de auditoría). El
  desglose 76→79 queda en §2.1 (ver Opus2-B14).
- **m5 Q5 eco de D2 — APLICADO.** Q5 se retira de §6: la
  respuesta es el mapa CSS + capas (Opus2-B1/B4).

## Opus2 (style_get + ampliaciones + paquetes)

- **B1 (Bloqueante) effective sin capas — APLICADO.**
  `style_get` devuelve `effective` (resuelto, plano, como mapa
  CSS) MÁS `layers: { default, component, style_base, pseudo }`
  (cada una como mapa CSS con solo los campos fijados). El
  agente verifica lo que puso con `effective` y diagnostica el
  origen con `layers`. Q5 queda respondida. Esto cambia D2
  (§3.3): no se añade `Serialize` a `StyleProps`.
- **B2 overridden presencia vs diferencia — APLICADO.**
  `overridden` = presencia: el `style_extra` base DECLARA el
  campo (hay valor en el `StyleProps` base), aunque el valor
  coincida con el del componente. Escrito en §3.3.
- **B3 Serialize: impacto transitivo — RESUELTO por el cambio
  de diseño.** No se añade `Serialize`. Verificado de paso:
  los tipos anidados (`Display`, `Dimension`, `TamanoColumna`,
  `Sombra`, `TextOverflow`, `estilos.rs`) son todos datos
  planos (f32/String/enums con payload f32) sin trait objects
  — el formateador CSS es trivial. ANOTADO: si en el futuro
  hace falta JSON tipado, se revisita.
- **B4 Asimetría get/set — APLICADO.** Get y set hablan CSS:
  `effective`/`layers` son mapas propiedad → valor en texto,
  exactamente lo que `style_set` acepta. El round-trip
  get→modificar→set funciona verbatim. (B12: nuevo criterio
  de aceptación con test de round-trip.)
- **B5 InputField serde defaults — REBATIDO.** Verificado
  (`scene.rs:1936-1947`): los 4 campos tienen default
  (`text`/`placeholder` con `#[serde(default)]`,
  `font_size`/`color` con `#[serde(default = fn)]`). El JSON
  parcial funciona.
- **B6 Formato font_size/color de InputField vs Text —
  REBATIDO.** Verificado: los dos son `f32` y `[f32; 4]`
  (`UITextData` tiene los mismos tipos). Mismo formato.
- **B7 LayoutGroup «solo test» — REBATIDO en sustancia.**
  Verificado (`scene.rs:936` y `1017`):
  `LayoutGroupData` y `GridLayoutGroupData` son solo
  String/f32/[f32;N]/bool con defaults serde; `alignment`
  usa cadenas planas (vocabulario de 9 posiciones + alias
  `start`/`center`/`end` resueltos en USO por
  `resolver_alineacion`, no alias serde). El round-trip es
  exacto. El test cubre AMBOS structs (B13).
- **B8 camera sin validación — APLICADO.** Decisión tomada
  (no pospuesta): el dispatch de `glass_component_set`
  valida, ANTES de aplicar, que un `camera` en un Canvas
  apunte a una entidad existente CON componente Camera; si no,
  error y nada se aplica. `componentes.rs` sigue siendo
  local a la entidad por diseño; la validación vive en la
  capa MCP, que sí ve la escena. Test: `camera: 9999` →
  error, Canvas intacto.
- **B9/B10 UIText: búsqueda y materialización — APLICADO.**
  Verificación ampliada aquí: la única ocurrencia Rust de la
  cadena `"UIText"` como nombre de componente es
  `server.rs:4711-12`; los hits de `port_canvas_ui.rs` son el
  tipo `UITextData`. La lista `components` SÍ persiste a
  disco (`serializar_escena` vuelca `entities` enteras), pero
  `parsear_escena` materializa los `Option` desde los campos
  JSON, no desde la lista — una escena vieja con `"UIText"`
  carga bien y la cadena es inerte. El Duplicate del editor no
  copia `ui_*` en absoluto (hueco preexistente del editor,
  ANOTADO, no es de este frente). El fix es seguro.
- **B11 M5 sin criterios cuantitativos — APLICADO.** M5 ahora
  tiene guion concreto: escena vacía → preset Canvas → Panel
  + Botón + InputField → Panel con LayoutGroup + 2 hijos →
  `style_set` → verificar con `style_get` + `glass_ui_tree` →
  `glass_capture_viewport` + medida de píxeles (el
  `background-color` del Panel en el rect esperado) →
  `glass_scene_save`. Aserciones por paso; el guion ES el
  test de aceptación.
- **B12 Round-trip get→set sin criterio — APLICADO.** Nuevo
  criterio en §5 + test en M2.
- **B13 LayoutGroup no cubre Grid — APLICADO.** El test de
  round-trip cubre `LayoutGroup` Y `GridLayoutGroup`
  (cell_size/spacing/padding/start_corner/start_axis/
  alignment).
- **B14 Conteo sin respaldo — APLICADO.** Desglose verificado
  por extracción de `server.rs`: 76 = lista completa
  (incluye las 7 de malla — puerta por defecto `true` — y
  `glass_queue_submit`/`glass_queue_status`, que SÍ se
  declaran en `tools/list`). La composición exacta del +18
  frente al 58 de noviembre no se puede itemizar (la lista de
  entonces no está en el repo) y NO se afirma: lo verificado
  es el 76 actual y el +3 = 79. La tabla por categorías queda
  en §2.1.
- **B15 Feature flag — APLICADO.** Sin puerta. Precedente:
  `glass_set_ui_text` entró sin ella; las únicas tools con
  puerta son las 7 de malla (complemento herramienta-3d).

## DeepSeek (documento entero)

- **Bloqueante Hijos de un LayoutGroup — APLICADO.**
  `parent_id` en `glass_ui_create` (Opus1-M2). Un Panel con
  LayoutGroup recibe hijos por MCP.
- **Mayor Orden rect→reparent — REBATIDO.** Verificado
  (`scene.rs:2791-2820`): `reparent` solo toca los punteros
  `parent`/`children`; los campos del RectTransform son
  valores relativos al padre que se guardan tal cual. El orden
  es irrelevante. Queda escrito.
- **Mayor Creación no atómica — APLICADO.** Se valida TODO
  antes de crear (canvas/padre, finitud del `rect`,
  parseo del `style`): si algo falla no se crea ninguna
  entidad. Escrito en §3.1.
- **Mayor style en preset Canvas — APLICADO.** Error:
  preset Canvas + `style` → invalid_params (un Canvas no
  tiene dueño de estilo). Igual para `style_set` sobre una
  entidad Canvas.
- **Mayor Canvas en fallback — APLICADO.** El fallback es
  estado de render por frame, no propiedad de la entidad:
  crear bajo un Canvas en fallback es legal (pinta como
  Overlay por fallback). Anotado en §3.1.
- **Mayor D1 abierta — APLICADO.** Cerrada (Opus1-B3).
- **Mayor 6 presets sin grupos — APLICADO.** Receta con
  `parent_id` (Opus1-m2).
- **Menor Rect de retorno sin sistema de coordenadas —
  APLICADO.** La respuesta devuelve el `RectTransform` tal
  cual se guarda (campos relativos al padre) + la
  `reference_resolution` del Canvas; el rect colocado en px
  lo da `glass_ui_tree`. Escrito en §3.1.
- **Bloqueante Escritor CSS en el sitio correcto —
  REBATIDO.** Verificado: `glass_mcp` YA depende de
  `glass_ui` (`glass_mcp/Cargo.toml`); `establecer_declaracion`
  (`glass_ui::parser`) es llamable desde el servidor. No se
  mueve nada.
- **Bloqueante/Mayor Cobertura escritor vs parser —
  REBATIDO.** Verificado (`parser.rs:726`):
  `establecer_declaracion` es genérica — edita cualquier
  declaración por nombre en el bloque base. Los 17 `ui_set_*`
  son solo llamadores; los 28 campos del parser se escriben
  por esa vía.
- **Mayor styles + style_extra simultáneos — APLICADO.**
  Orden dentro de la llamada: primero se fusiona
  `style_extra` (por bloques) y después `styles` en la base
  (los `styles` ganan en conflicto: son los valores explícitos
  de la llamada). Escrito en §3.2.
- **Mayor style_extra sustitutivo — APLICADO.** Fusión
  (Opus1-B2).
- **Mayor Validación estricta vs V4a — APLICADO.** Tolerante
  como el editor (Opus1-M3).
- **Mayor Avisos preexistentes bloquean — RESUELTO por la
  regla tolerante.** Los avisos preexistentes se devuelven
  como `warnings` y no bloquean declaraciones nuevas válidas.
- **Mayor Borrado — APLICADO.** `style_extra: ""` borra
  (Opus1-M5).
- **Menor warnings [] contradice lo tolerante — RESUELTO.**
  `warnings` lleva los avisos del texto resultante (puede no
  estar vacío en éxito).
- **Bloqueante overridden sin tabla — APLICADO.** Tabla
  completa en §3.3 (ver abajo).
- **Mayor Serialize no resuelve el cable — RESUELTO.**
  Diseño CSS en los dos sentidos (Opus2-B4).
- **Mayor Tipos anidados sin verificar — RESUELTO.** No se
  añade Serialize (Opus2-B3).
- **Mayor style_get sin avisos — APLICADO.** `style_get`
  devuelve `warnings` (avisos del `style_extra` actual).
- **Mayor overridden base vs pseudo — APLICADO.**
  `overridden` describe siempre la capa BASE (como el
  Inspector); `effective` es por el estado pedido.
- **Menor Formato exacto de effective/overridden —
  APLICADO.** Mapas CSS (propiedad → valor en texto);
  `overridden` = lista de nombres CSS que la base declara y
  que mapean a un campo de componente (tabla §3.3).
- **Mayor InputField sin estilo — APLICADO.** Vía
  `texto_de_input` + filas de la tabla (Opus1-B1).
- **Mayor LayoutGroup no es «solo test» (Grid) —
  APLICADO.** GridLayoutGroup incluido (Opus2-B13).
- **Mayor LayoutGroup y estilo desconectados — APLICADO.**
  Filas de la tabla: `gap`→`LayoutGroup.spacing`,
  `padding`→`LayoutGroup.padding`,
  `justify-content`→`LayoutGroup.alignment`,
  `align-items`→alineación del eje cruzado,
  `grid-template-columns`→`GridLayoutGroup`.
- **Menor Test LayoutGroup creación — APLICADO.** El test
  de creación afirma defaults + dados.
- **Mayor camera como límite — APLICADO.** Validación en
  dispatch (Opus2-B8).
- **Mayor Test Camera/World incompleto — APLICADO.** Los
  tests cubren World, `camera` inexistente (error), cambio
  de modo con hijos y Canvas en fallback.
- **Menor CanvasData completo sin verificar — ANOTADO.**
  El brazo Canvas serializa `CanvasData` entero; las
  validaciones dependientes de modo son de la migración al
  cargar; la capa MCP valida solo `camera` (Opus2-B8).
- **Mayor Prueba «nada lee UIText» incompleta — APLICADO.**
  Verificación ampliada (Opus2-B9/B10).
- **Menor Test UIText débil — APLICADO.** Aserciones:
  `"Text"` presente, `"UIText"` ausente, sin duplicar.
- **Mayor M5 sin crear el Canvas — APLICADO.** El guion M5
  empieza en escena vacía con el preset Canvas.
- **Mayor Aceptación sin LayoutGroup/InputField — APLICADO.**
  El guion M5 los incluye.
- **Mayor Sin verificación visual del estilo — APLICADO.**
  Medida de píxeles en la captura del viewport (Opus2-B11).
- **Menor Sin tests de contrato — APLICADO.** Añadidos a
  M2–M4: styles+style_extra, borrado, fallback, camera
  inválida, Canvas con style.
- **Menor Recuento asume no eliminar tools — APLICADO.**
  Nada se elimina (Opus1-m4).
- **Bloqueante Q2–Q5 abiertas — APLICADO.** Todas cerradas:
  Q2 cable CSS; Q3 tolerante como el editor; Q4 fusión;
  Q5 mapas CSS + capas.
- **Mayor Estilo en entidad Canvas — APLICADO.** Error
  (sin dueño).
- **Mayor Canvas en fallback — APLICADO.** Legal (ver
  arriba).
- **Mayor Props CSS no aplicables al owner — APLICADO.**
  `style_set` acepta los 28 campos sea cual sea el dueño:
  el CSS es declarativo y el pintor decide qué aplica por
  tipo de nodo; `style_get` muestra lo que resuelve.
  Documentado.
- **Mayor Absorción de glass_ui_document no demostrada —
  ANOTADO.** La cláusula de la DECISIÓN se mantiene: si M5
  demuestra que falta el documento crudo para verificar, se
  añade entonces. Es una condición, no un hueco.
- **Menor Duplicar no cubre hijos/jerarquía — APLICADO.**
  `parent_id` cubre la creación de hijos; copiar una
  jerarquía entera es `glass_prefab_instantiate`, fuera de
  este frente.

## Tabla `overridden` (§3.3)

El estilo base declara el campo CSS → pisa el campo de
componente (presencia, no diferencia de valor):

| CSS | Campo de componente que pisa |
|---|---|
| `background-color` | `Image.color` / `Button.target_graphic_color` (gana Image) |
| `color`, `font-size` | `Text.color` / `Text.font_size`; `UIInputFieldData.color` / `font_size` (vía texto sintetizado) |
| `gap`, `padding`, `justify-content`, `align-items` | `LayoutGroup.spacing` / `padding` / `alignment` (eje principal / cruzado) |
| `grid-template-columns` | `GridLayoutGroup` (plantilla de columnas) |
| `background` (gradiente), `border-radius`, `border`, `box-shadow`, `opacity`, `letter-spacing`, `overflow`, `text-overflow` | Sin campo de componente: solo estilo (el pintor los lee de `StyleProps`) |
| `display`, `flex-direction`, `width`, `height`, `min/max-*`, `aspect-ratio`, `sort-order`, `override-sorting` | Sin campo de componente: solo estilo |
