# INFORME CANVAS HÍBRIDO — Frente H1–H6 (Canvas de pantalla + Canvas de mundo)

Rama `lu/canvas-hibrido`, cierre H5 en `cf3e637` (sobre `da45a53`,
H4). Cierre del frente 2026-12-03.
**El frente NO se declara verde ni se integra a `main` hasta la
verificación única de Análisis.**

Orden de Rayo, buzón `75d0815` (2026-12-03 09:59 -04), decisión de
D3m3tr10, ruta C de Análisis. Plan en
`hidden_files/canvas_hibrido_PLAN.md`, presentado en el buzón
(`8b26315`). Respuestas de Rayo, buzón `ec191a1`: una ventana con
selector; solo Overlay en el Paso 1; zoom rueda+deslizador y pan
sin barras; la Escena conserva su Overlay aplanado; los Camera
también dejan de aplanarse (plano frente a su cámara); el Canvas
nuevo nace hijo de la entidad; en World manda el Transform,
tamaño mundo propio.

## 1. Alcance

- **Paso 1 (H1–H3)**: ventana «Canvas» propia para la UI de
  pantalla — edición 2D a la resolución de referencia con zoom,
  reutilizando el motor de colocar/arrastrar verificado; tercera
  vista de la misma escena, mismos datos, selección compartida.
- **Paso 2 (H4–H5)**: los Canvas en modo mundo dejan de aplanarse
  (se pintan en su sitio, se editan por Inspector y gizmo) +
  automatismo de crear un Canvas del mundo al añadir un elemento
  UI a una entidad que no lo tenga.
- **MAGENTA (bloque previo, dentro de esta rama)**: el overlay de
  Edit no pintaba el sprite — ahora lo pinta horneado con su
  tinte; físico Edit = Play (255,0,254) 1296/1296 px. Buzón
  `cb7c3df`; verificado y cerrado por Rayo (`2578467`).

No forman parte del frente: los puntos **3** (tarjetas del
Inspector), **5** (casilla Gizmos) y **6** (radio de la
estantería) — PENDIENTES de la palabra de D3m3tr10; el punto 3 lo
hizo Rayo en `main` (release .56). La edición con ratón
proyectada a la 3D queda FUERA (orden explícita).

## 2. Bloques

### H1 — Recon (COMPLETO, 2026-12-03, solo lectura, 0 llamadas)
- El zoom vive en el tamaño del `Viewport` que se pasa a
  `colocar_documento`: con viewport `(ref_w·z, ref_h·z)`,
  `canvas_scale_factor` da `s = z` exacto. La ventana reserva un
  rect egui `(ref_w·z, ref_h·z)`, llama a `colocar_documento` y
  pasa ESE MISMO rect como `game_rect`. El pan es solo trasladar
  `game_rect.min`. El selector sale de `derivar_documentos`
  filtrando la raíz por `render_mode == MODO_OVERLAY`.
- Riesgo anotado y luego resuelto en H2: el texto del overlay NO
  escala solo con el zoom (pinta `font_size` crudo y etiqueta de
  botón a 16.0 fijo).
- El pase de mundo NO pinta en el offscreen de la Escena: los
  pases solo se invocan con `vp_game` y sus quads van a
  `FrameDraws.game_canvas_quads`; la Escena pasa `&[]`. H4 lo
  enchufa.

### H2 — Ventana «Canvas» (CERRADO, commit `43bb8b3`, CIERRE `d8c3030`)
- `ViewportPanel::render_canvas_view_tab` + `EditorTab::CanvasView`
  («🖼 Canvas», Window → Canvas), selección compartida con el
  panel CanvasUi (`canvas_elegido`). Estado `CanvasViewState`
  (zoom None=ajuste, pan, pan_activo, pan_ultima). Texto escala
  con `escala_texto` (nuevo último parámetro de
  `render_in_game_canvas_ui`; los sitios viejos pasan 1.0).
  Selector ComboBox solo con >1 Overlay; deslizador 0.25–4.0
  logarítmico + «Ajustar» + %; rueda con `smooth_scroll_delta`
  y zoom alrededor del puntero; pan en vacío tras el arrastre
  (se detecta con `ui_drag.is_none() && !ui_pulsado`); sin
  Overlay: mensaje + «➕ Crear Canvas»; en Play: aviso y retorno.
- Físico: ajuste 39 % (Objeto magenta 34×35 px = 90×0.388);
  arrastre Casilla 2 +80 px → Inspector X 209.20; rueda 5
  clics 0.388 → 0.8511 (85 %, ratios 2.20/2.22); pan (+60,−30)
  EXACTO; selector con 2 Overlay; Escena intacta (magenta
  1296/1296); Ctrl+S persiste (Casilla 2 [209.20097, 0.0]).
  Y del overlay INVERTIDA: `window_y = contenido.min.y +
  (ref_h − canvas_y)·z`.
- Suite 2.242/0, 64 binarios; barrido 22/0/1; CI run 47160482348
  SUCCESS. Consumo: DeepSeek flash 1 llamada, 33.806 completion
  (28.324 razonamiento). Rayo contrastó (`24e8655`).

### H3 — Deslizador post-barra + pan (CERRADO, commit `9c00143`, CIERRE `ea7f075`)
- El deslizador mostraba el ajuste PRE-barra (0.3824) y el zoom
  efectivo usaba el área POST-barra (0.365): 4.5 % de error
  cuando el ajuste lo limita la altura (2 filas de barra).
  `CanvasViewState` gana `zoom_ajuste_ultimo` y
  `alto_barra_ultimo`; el área se estima con la barra anterior
  antes de dibujar la barra, y el pan del deslizador usa esa
  área estimada (también corrige el salto de pan al arrastrar
  en modo ajuste).
- Físico: deslizador **0.3630 / 36 %**, marco medido z≈0.364
  (antes 0.3824 vs 0.365); «Ajustar» devuelve al marco; zoom
  por deslizador con centro Y EXACTO (0 px; el error de H2
  habría desplazado +8.6 px ahí y +21 px en arrastre lento).
  ANOTADO menor: ~4–5 px de X tras un salto por clic en la
  pista (la rueda, con la misma matemática, fue exacta en H2-3).
- Suite 2.242/0; barrido 22/0/1; CI run #975 SUCCESS. Consumo:
  0 llamadas, todo a mano. Rayo contrastó (`4979d05`).
- Lección de entorno: las doradas SPIR-V exigen glslangValidator
  **15.1.0 exacta** (la de apt/noble es la 14.0.0); compilada
  desde la fuente y guardada en
  `~/workspace/tools/glslang-15.1.0/bin/`, `GLSLANG_VALIDATOR`
  en el script de suite (detalle en AGENTS.md).

### H4 — Pase de mundo en la Escena + composición (CERRADO, commit `da45a53`, CIERRE `8ec7b53`)
- Ambos pases ganan el último parámetro `vista_override`:
  Some((pos, fwd)) lo usa sin resolver; None resuelve como hoy.
  El bloque de Escena (incondicional, `vp_scene` siempre
  existe) los llama con `vp_scene` + la vista de la cámara del
  editor (ojo y forward normalizado, fallback [0,0,−1]);
  `FrameDraws` gana `scene_canvas_quads`; el `record_view_pass`
  de Escena deja de pasar `&[]`. El overlay deja de aplanar
  World/Camera: `primer_documento_overlay` (2 tests) en
  `overlay_ui_escena` Y en `render_game_tab` (el Juego tenía la
  misma derivación del primer doc — un World/Camera primero se
  aplanaba también ahí, preexistente desde V7).
- DUDA resuelta por Rayo (`7343f8c`): el pase COMPONE la matriz
  de mundo (`compute_world_matrices()` dentro del lock; la tupla
  lleva la TRS de mundo — `mat4_translation` / `mat4_to_quat` /
  `mat4_scale`, fallback al local si falta el id);
  `modelo_quad_mundo` recibe mundo en vez de local.
- Físico: quad World raíz sobre la cara del Cubo A
  ([345–407]×[269–297]), sin marco aplanado; mover el canvas
  X −2.80 → −0.80 mueve el quad +56 px, Y exacta; Canvas HIJO
  (local [0,0,1.05], escala 0.00625) en su sitio de mundo
  ([349–410]×[267–296]); mover el CUBO mueve el quad hijo
  +60 px, Y exacta; el hijo se ve también en el Juego; Overlay
  intacto (magenta 1296/1296 en InventoryTest).
- Suite 2.244/0; barrido 22/0/1; CI run 47195761324 SUCCESS.
  Defecto real cazado por la puerta de juego puro en la 1.ª
  pasada (E0609: `editor_layout` sin puerta de feature; arreglo
  a mano con `#[cfg(feature = "editor")]` y brazo vacío en
  juego puro). Consumo: DeepSeek flash 1 llamada, 15.417
  completion (9.897 razonamiento). Rayo contrastó (`6fe51da`).
- Lecciones: el `--scene` del CLI exige RUTA, no nombre pelado;
  los anclajes de aplicador deben verificarse únicos en todo el
  archivo.

### H5 — Inspector/gizmo + automatismo (CERRADO, commit `cf3e637`, CIERRE `3fc571c`)
- `SceneState::canvas_para_elemento_ui` (glass_core): si la
  entidad o un ancestro tiene Canvas, lo devuelve (cualquier
  modo); si no, CREA un Canvas World hijo (local [0,0,1.05],
  escala 0.00625, rect 200×100 → quad 2×1 m); reutiliza un
  Canvas hijo directo existente (idempotente, sin duplicar).
  Cableado en la estantería (`padre_para_elemento_ui`,
  `puede_crear_elemento_ui` — los botones se habilitan con una
  selección 3D sin Canvas), la jerarquía (`es_ui`,
  `padre_para_crear_ui` libre a nivel de módulo; Create y
  CreateChild solo para presets UI) y GameObject → UI Texto/
  Botón. Inspector y gizmo NO se tocaron (recon: World-aware).
- CAMBIO DE CONDUCTA INTENCIONADO (lo ordena el plan): con un
  HUD Overlay en la escena y un cubo seleccionado, el elemento
  ya NO va al HUD: nace un World bajo el cubo.
- Físico: estantería deshabilitada sin selección (40,40,40) y
  habilitada con Cubo A (61,61,61); Botón crea el Canvas World
  hijo; Texto 2.º lo reutiliza (un solo Canvas, hijos Button +
  Text (TMP)); gizmo cubo +60 px y Canvas +40 px, Y exacta;
  Ctrl+S guarda WorldSpace/0.00625/200×100/padre 31; relanzar
  intacto (Cubo A ▾ Canvas ▾ [Button, Text (TMP)]). Los valores
  del Canvas nacido se verificaron por el archivo guardado (la
  lectura en vivo del Inspector no se logró por un quirk del
  dock). Menús GameObject → UI y + Create NO ejecutables en
  vivo en esta sesión (quirk del harness; cubiertos por tests).
- Suite 2.256/0, 64 binarios, 3.ª pasada (la 2.ª murió en tests
  por el reemplazo de VM n.º 17; clippy solo los 2 hallazgos
  preexistentes tras arreglar un `question_mark` nuevo en el
  helper); barrido 22/0/1; CI run #1004 SUCCESS. El paquete
  llegó con 3 pérdidas del aplicador (bloque de 6 fences, un
  `str.replace` que falló en silencio, `.values()` sobre un
  `Vec`), arregladas a mano; el test de idempotencia cazó un
  defecto real de diseño (el helper creaba un 2.º canvas).
  Consumo: DeepSeek flash 1 llamada, 30.721 completion (21.986
  razonamiento). Rayo contrastó H5 (buzon `a2e0cb9`).

## 3. Puertas del frente (H6)

- Suite final completa sobre la punta `cf3e637` (pipeline
  exacto del CI, `hidden_files/h6_suite.sh`): **2.256/0, 64
  binarios, todas las puertas rc 0** (clippy 101 = solo los 2
  hallazgos preexistentes del paso informativo).
- Barrido S1–S23 del frente: **22 VERDE / 0 ROJO / 1 N/A (S18
  MeshForge)**.
- CI de GitHub de la punta: run 47217613226 **SUCCESS** sobre
  `1f8d540` (job «Build y tests (Linux)», completado
  2026-12-03T22:31:30Z, verificado por API de check-runs).
- Verificación única de Análisis: PENDIENTE — solicitada en el
  CIERRE H6 del buzón (`7f2225d`); nada se integra a `main`
  hasta su APTO.

## 4. Consumo total del frente

| Bloque | DeepSeek flash | Opus | Kimi |
|---|---|---|---|
| H1 (recon, solo lectura) | 0 | 0 | 0 |
| H2 | 1 llamada, 33.806 completion (28.324 razonamiento) | 0 | 0 |
| H3 | 0 | 0 | 0 |
| H4 | 1 llamada, 15.417 completion (9.897 razonamiento) | 0 | 0 |
| H5 | 1 llamada, 30.721 completion (21.986 razonamiento) | 0 | 0 |
| H6 (cierre: suite + informe) | 0 | 0 | 0 |
| **TOTAL frente** | **3 llamadas, 79.944 completion** | **0** | **0** |

MAGENTA, que viaja en la misma rama, consumió 0 llamadas
(todo a mano). El frente INTERFAZ (U1–U9 + C1–C7) consumió
44 llamadas DeepSeek flash (~1.148.852 completion) y 10 Opus
(13.889 in / 34.338 out); esos números viven en su propio
informe y no se mezclan aquí.

## 5. ANOTADOS y quirks que quedan

- Doble grabación de RT por frame (Escena + Juego, idempotente,
  documentada en `FrameDraws`): la partición render/quad es
  optimización futura, no bloquea.
- H3: ~4–5 px de X residual tras un salto por clic en la pista
  del deslizador (Y exacta; la rueda con la misma matemática
  fue exacta). No bloquea el Paso 1.
- `mat4_scale` devuelve normas de columna (siempre ≥ 0): una
  escala negativa en un padre perdería su signo en la
  descomposición TRS del pase de mundo. Caso patológico, fuera
  del alcance de H4; el render de mallas usa la matriz completa
  y no tiene ese límite.
- Quirk del dock: cerrar la pestaña activa puede sacar al
  Inspector del estado del dock (U9: solo el reinicio lo
  restaura); una pestaña reabierta cae en la hoja con foco
  (H5: el Juego reabierto aterrizó en la hoja derecha).
- Menús de creación (GameObject → UI, + Create) poco fiables
  bajo XTest en algunas sesiones (H5-6: 4 clics + 2 hovers sin
  registro; en H2/H3 el mismo submenú funcionó). Quirk del
  harness, no del código.
- La pestaña Inspector se cerró al clicar su etiqueta en H5-B;
  sus valores se verificaron por el archivo guardado (fuente
  autoritativa).
- Re-medir coordenadas desde la ÚLTIMA captura: al desaparecer
  el ➕ de la estantería, los botones suben ~24 px.
- La VM se reemplazó 17 veces durante el frente (la 17.ª mató
  la 2.ª pasada de la suite H5 en la puerta de tests); el replay
  de apt restaura libs nuevas (mesa 25.2.8) y el ICD cambia de
  nombre por VM (`lvp_icd.json` ↔ `lvp_icd.x86_64.json`) —
  siempre `ls` antes de la suite.
- El aplicador debe asegurar la ancla en el momento de aplicar
  (`str.replace` silencioso) y partir los bloques de más de 2
  fences (lecciones H5-A, en AGENTS.md).
- Puntos 3, 5 y 6 del plan original: PENDIENTES de la palabra
  de D3m3tr10; no van en este frente salvo que él diga lo
  contrario. El punto 3 ya lo hizo Rayo en `main` (release .56).
- La edición con ratón proyectada a la 3D queda FUERA (orden
  explícita del Paso 2).

## 6. Archivos y evidencia

- Plan: `hidden_files/canvas_hibrido_PLAN.md` (H1–H6).
- Barridos: `hidden_files/h2_BARRIDO_S1_S23.md`,
  `hidden_files/h3_BARRIDO_S1_S23.md`,
  `hidden_files/h4_BARRIDO_S1_S23.md`,
  `hidden_files/h5_BARRIDO_S1_S23.md`,
  `hidden_files/h6_BARRIDO_S1_S23.md` (pendiente).
- Suites: `hidden_files/h2_suite.sh` … `hidden_files/h6_suite.sh`
  (logs `hN_suite.log` / `hN_tests.log`).
- Capturas físicas: `hidden_files/h2_*.png`, `h3_*.png`,
  `h4_*.png`, `h5_*.png`.
- Buzón: plan `8b26315`; respuestas de Rayo `ec191a1`;
  CIERRE H2 `d8c3030`; CIERRE H3 `ea7f075`; CIERRE H4 `8ec7b53`;
  contraste H4 `6fe51da`; CIERRE H5 `3fc571c`; contraste H5
  `a2e0cb9`; ANOTADO de campo de D3m3tr10 `be33895`; CIERRE H6
  `7f2225d`.
