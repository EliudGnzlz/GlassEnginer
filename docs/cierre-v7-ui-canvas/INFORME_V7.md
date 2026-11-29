# INFORME V7 — Modos Camera/World del Canvas (módulo UI/Canvas)

Rama `lu/v7-modos`. Cierre de módulo 2026-11-29.
**V7 NO se declara verde ni se integra hasta la verificación única de Análisis.**

## 1. Alcance

V7 es **los modos Camera (`ScreenSpaceCamera`) y World
(`WorldSpace`) del Canvas**, sobre el Overlay (`ScreenSpaceOverlay`)
histórico: campos nuevos (`camera`, `plane_distance`,
`sorting_order`), render targets por canvas + quads 3D en el pase
3D, fallback a Overlay, picking topmost multi-modo, clic y drag en
Camera/World, y la auditoría de migración/serialización con el
cierre del módulo. No forman parte de V7: las tools MCP de UI
(siguiente frente), los huecos de la UI del editor
(multiselección, overlays, candado de Inspector, vista
ortográfica), la tarea de materiales (en cola tras Canvas) ni la
animación (post-1.0, solo por orden expresa del usuario).

Doc de usuario: `docs/UI.md` (actualizado en P6: tres modos,
fallback, oclusión, interacción, versión/migración, contrato de
validación, prefabs, límites).

## 2. Paquetes

### P0 — Análisis y ADR (Lu directo)
ADR en `hidden_files/v7_analisis/ADR_V7.md`: RT+quad viable
(OffscreenTarget con depth; el canvas debe componerse DENTRO del
pase 3D como quad — la profundidad del pase UI no tiene la escena;
los quads texturados de portales son el precedente). No existe el
tipo `EntityRef` (P2 define el campo cámara como `Option<u64>`).

### P1 — Extracción del pase UI (Lu directo)
El pase UI se extrae como función libre `render_ui_pase` en
main.rs; la GameView pinta la UI (D-V4-4 cerrado al mínimo); el
standalone es byte-idéntico al dorado V5d (sha256 `f56fc882…`).
Suite 1.512/0. CI #570 Success. Buzón CIERRE `1eb1e95`.

### P2 — Campos, RT por canvas y quad (P2a + P2b + P2c)
- **P2a**: `CanvasData` gana `camera: Option<u64>`,
  `plane_distance: Option<f32>`, `sorting_order: i32`; consts
  `MODO_OVERLAY`/`MODO_CAMERA`/`MODO_WORLD`; regla de cámara de
  vista (`SceneState::camara_de_la_vista`); migración paso 1b.
  Commit `a68a89e`, CI run 46140705191 Success, buzón `402fe08`.
- **P2b**: RT por canvas + `render_ui_en_rt` + shaders
  `canvas_quad` + pipeline premultiplicado + malla quad unitaria
  + fallback D1 (warn-on-change). Commit `ca270bd`, CI #590
  Success, buzón `d5c21a0`. Incluye el cherry-pick `d2553f7` del
  fix D3 de main (`f5d6456`, `generate_cube`). Hallazgos: H-P2b-1
  (segfault de malla, ARREGLADO), H-P2b-2 (el standalone del
  binario editor pierde la salida 3D del pase de juego — frente
  de Rayo, deuda D2), H-P2b-3 (fallback roto, ARREGLADO +
  verificado byte-idéntico).
- **P2c**: barrido S1–S23 0 en rojo + peces (Opus ×3 + DeepSeek)
  + 8 arreglos. Commit `95eb4b9`, suite 1.532/0, CI #596 Success,
  buzón CIERRE `dc78809`. H-P2c-1 ANOTADO: en el binario de juego
  puro con `GLASS_POST` sin definir (HDR), el quad Camera NO
  aparece — el `present_game` es `#[cfg(feature="editor")]` y el
  blit presenta `final_offscreen` (frente de Rayo).

### P3 — WorldSpace, un canvas (Lu directo)
Quad guiado por el Transform del canvas (posición = pivote,
Unity), una sola cara (cull BACK), profundidad, RT por canvas
con s=1. Físicos B1–B6. Commit `3543030`, suite 1.538/0, CI #606
Success, buzón CIERRE `8a26781`. Corrección registrada: el físico
World de P2c usó el literal inválido «ScreenSpaceWorld» (la
migración lo corrigió a Overlay) — el selector DS-B1 quedó
validado por test unitario, no por ese físico. Q11 retirado (el
aviso ya no se muestra). H-P3-1 (frente de Rayo): el editor
lanzado con `--scene` NUNCA corre la precarga diferida —
`cargando` solo lo pone una `pending_apertura`; sin precarga
«cube» no entra en la caché, la puerta D3 salta el bloque 3D
entero y la GameView queda negra. Verificado por Análisis
(buzón `41c7e7a`, 2026-11-29 00:04 UTC).

### P4 — Multi-canvas + sorting_order (Lu directo)
Orden = (`sorting_order` ASC, profundidad view-Z DESC, índice de
entidad ASC) — `sorting_order` primero, la distancia solo
desempata; los fallback Camera ordenan CON los Overlay puros y
quedan por encima de TODOS los quads 3D (D7-1); el llamador
resuelve el fallback UNA vez por frame (mapa `canvas_fallback`,
único dueño de `avisar_fallback`); pool `MAX_CANVAS_SETS` 8→32
(warn + skip); orden RT/set set-primero; Inspector + panel Canvas
con fila «Orden:» + aviso de pool; round-trip con
`sorting_order` −2. Commit `083b00c`, suite 1.545/0, CI #618
Success, buzón CIERRE `ae7cb6f`. Hallazgo de raíz H-P4-1:
`UiRenderer::record` sobrescribía los vértices de cada segmento
en el offset 0 del mismo buffer (latente desde V2) — fix con
`vertex_offset` + `first_vertex` + `reset_vertex_offset()` por
llamada + test `lote_overlay_dos_documentos_conserva_orden_pintor`.
Físicos C1a–C9 (C8/C9 parciales). El editor AUTO-GUARDA los
cambios de escena al disco (restaurar tras las sesiones).

### P5 — Interacción Camera/World (Lu directo)
Mapeo Camera (px por d y s) + rayo→plano World (det, near/far,
cara trasera) + picking topmost multi-modo por `sorting_order` +
clic con modo memorizado + drag con remapeo cada frame (congela
si falla, cancela si el canvas/entidad muere). La oclusión por
geometría 3D se IGNORA por política documentada. Hover fuera de
alcance. Commit `9b5f265`, suite 1.560/0, CI #621 Success, buzón
CIERRE `95a649a`. Físicos D1–D15 (D9 solo a nivel de código).
P5c: barrido S1–S23 22 VERDE / 0 ROJO / 1 N/A + DeepSeek entero
(Opus bloqueado por MWAPI 429 desde las 05:09) + 7 arreglos
(DS-B1 colocar con fallback, DS-M2 atómicos al cambiar de escena,
DS-M3 revalidar en la suelta, DS-M4 guardas en la lista, DS-m1
d < near y t > far, DS-m2 `ui_drag_canvas` triple, DS-m4 clon en
World) + 3 tests. H-P5-1 (frente de Rayo): el binario puro NO
pinta el pase Overlay (ni Overlay nativo ni fallback) — el pase
UI tiene 2 dependencias de subpase y el framebuffer de
OffscreenTarget se creó con un pase de 1 (VUID-00904) → el dibujo
UI se descarta en llvmpipe. Los quads sí pintan (van en el pase
3D). Consecuencia: los Overlay/fallback son clicables pero
invisibles en puro; el criterio «GameView == standalone» falla
para Overlay hasta que se arregle.

### P6 — Migración/serialización audit + cierre del módulo (Lu directo)
Un commit (este). Ver §3–§7. Suite 1.567/0.

## 3. Checklist de verificación única (8 puntos, ANALISIS_V7 §4)

| # | Punto | Veredicto | Evidencia |
|---|---|---|---|
| 1 | Overlay sin cambios (regresión) | **VERDE** | D11r (clic_a en Overlay) + C1a editor idéntico a P4c + suite `glass_ui` 111/0 |
| 2 | Camera + oclusor 3D entre cámara y canvas | **VERDE** | D10r (clic_a detrás del cubo) + P2c |
| 3 | Camera sin cámara o con cámara borrada → fallback | **VERDE** | D12r/D15 (P5) + a1a/a1d (P6: camera=9999 y camera=Sol-sin-cámara → fallback 1, 0 RTs, WARN ×1) |
| 4 | World rotado + escalado + cámara orbitando | **VERDE** | D5r (yaw 30°, clic_a) + P3 B4 órbita |
| 5 | Dos canvases (Overlay + World) superpuestos → orden | **VERDE** | D7ar/D7br (mismo punto → clic_b / clic_a según `sorting_order`) + C3c (orden gana a distancia) + C5x/y (mixto en ambas direcciones) |
| 6 | Drag en World rotado; clic sobre dos canvases solapados | **VERDE** | D16 (drag +150,+100 en World yaw 30°, con predicción geométrica) + D7a/b (clic) |
| 7 | Round-trip con todos los campos nuevos; migración de escena vieja sin ellos | **VERDE** | `canvas_campos_p6_roundtrip` (World + ref [1280,720] + match 0.0; `sorting_order` i32::MAX/MIN; v1 con camera=9999 + d=−100 preservados) + `puerta_version_v0_corrige_v1_no_toca` + `prefab_con_canvas_invalido_se_corrige` + a1a–a1e |
| 8a | GameView == standalone (Overlay) | **FALLA** | H-P5-1 (frente de Rayo): el puro no pinta el pase Overlay (VUID-00904). Excepción formal: NO bloquea el cierre de módulo de Lu (precedente P2–P5: hallazgos ANOTADOS en el frente de Rayo). Juzga Análisis. |
| 8b | GameView == standalone (quads Camera/World) | **VERDE** | C3c/C5x/C5y en puro idénticos a P4c (C5x byte-idéntico en medidas; C3c/C5y con la predicción de diseño) |

## 4. Hallazgos de raíz del módulo

- **H-V5-1 (heredado de V5)**: el clip no recortaba nada desde V2
  (mezcla premultiplicada). Arreglado en V5.
- **H-P4-1**: `UiRenderer::record` sobrescribía los vértices de
  cada segmento en el offset 0 del buffer mapeado (latente desde
  V2). Arreglado en P4 con `vertex_offset` + `first_vertex`.
- **H-P5-1** (frente de Rayo, abierto): el puro no pinta el pase
  Overlay — 2 dependencias de subpase en `ui.rs` vs 1 en el
  framebuffer de `offscreen.rs` (VUID-00904). Dirección del fix:
  igualar las dependencias.
- **D16 (P6)**: la Y del drag estaba invertida — `follow` sumaba
  el delta del puntero (y-abajo) a `anchored_position`, pero
  `resolve_ui_rect_in` resta `anchored_position[1]` (la Y del
  anclado crece hacia arriba, Unity). Preexistente desde V4; ningún
  físico anterior lo vio (D8 solo arrastraba en X; D14 sin evidencia
  visual). Arreglado en P6 con una línea + test actualizado.
- **A1 (P6)**: la migración 1b solo corre para versión < 1, así
  que una escena v1 con `plane_distance` inválida nunca se
  corregía y el pase usaba la d tal cual (quad detrás de la
  cámara). Arreglado en P6 con la MISMA regla en los cuatro
  sitios que consumen `plane_distance` (pase, mapeador, lista de
  quads, migración 1b): inválido → derivada. El físico a1b_fix
  descubrió el tercer sitio (la lista) tras arreglar los dos
  primeros.
- **A2 (P6)**: un `render_mode` inválido en una escena v1 NO se
  toleraba como Overlay: se caía silenciosamente en tres sitios
  (filtro Overlay, mapeador, colocación). Arreglado en P6: inválido
  → Overlay en los tres.

## 5. Pipeline (exacto del CI, en local)

Build `RUSTFLAGS="-D warnings"` rc=0; clippy rc=0 (0 errores);
pure build rc=0; dotnet rc=0; **suite 1.567/0 con el código P6
final** (1.560 de P5 + 7 nuevos de P6: 4 en `ui_v2`, 1 round-trip
en `scene`, 2 en `migracion`). Logs:
`hidden_files/p6_final_{build,clippy,pure,dotnet}.log` +
`p6_final_suite4.log` + `p6_final_suite5.log` (291/0
ripper/scripting/ui) + re-corrida de `ui_dorada` 6/0 tras volver
el driver + `p6_suite.log` (1.567/0 antes de los dos últimos
fixes). Notas: la primera corrida de la suite final murió por un
reemplazo de VM (#14) a los 174 s; tras el reemplazo, la suite
necesita `DOTNET_ROOT=$HOME/.dotnet` exportado (si no,
`coreclr_test` falla con `CoreHostLibMissingFailure` — el
descubrimiento de hostfxr no encuentra `~/.dotnet` sin esa
variable); y los 5 dorados `ui_dorada` fallaron una vez con
`ERROR_INCOMPATIBLE_DRIVER` mientras el replay de apt no
reinstalaba mesa-vulkan-drivers (en esta VM el replay se quedó
atascado ~30 min en `apt-get update`; tras terminar, 6/0).

CI real del commit P6: pendiente (se verifica por la API pública
antes de declarar el cierre).

## 6. Barrido anti-regresión S1–S23

Documento: `hidden_files/v7_p6_BARRIDO_S1_S23.md`.
**22 VERDE / 0 ROJO / 1 N/A (S18, MeshForge en pausa).**
Re-verificados con evidencia S1, S10, S14, S21, S23; el resto
declarado no tocado con motivo (el diff P6 no toca esos módulos).

## 7. Peces

- **Peces del plan P6** (Opus1 A1, Opus2 A2–A8, DeepSeek entero):
  Opus1 prompt 9.038 B / contenido 13.081; Opus2 prompt 8.823 B /
  contenido 14.888; DeepSeek prompt 7.340 B / razonamiento 46.431 /
  contenido 8.864. Resoluciones en
  `hidden_files/v7_p6_RESOLUCIONES.md` (decisión de diseño: guarda
  en el pase con la misma regla que la migración; revalidar 1b en
  carga rechazada; validar en `serializar_escena` anotada).
- **Peces del paquete P5** (plan): Opus1 (Camera) prompt 17.295 B
  / razonamiento 15.205 / contenido 9.360; DeepSeek (entero)
  prompt 16.653 B / razonamiento 118.265 / contenido 7.290;
  Opus2/Opus3 no corrieron (MWAPI 429). Resoluciones en
  `hidden_files/v7_analisis/RESOLUCIONES_PECES_P5.md`.
- **Peces del paquete P5c** (DeepSeek entero; Opus 429): prompt
  17.669 tokens / razonamiento 171.853 caracteres / contenido
  6.435 (reintento a 128.000 tras morir la primera llamada con
  razonamiento y sin contenido, norma DeepSeek cerrada).
  Resoluciones en `hidden_files/v7_p5c_RESOLUCIONES.md`.
- **Re-auditoría Opus de P5** (P6, única permitida): Opus1 14.926
  caracteres, Opus2 16.349 caracteres. 1 APLICADO (M2: reset de
  `DROP_TARGET_CURRENT` en las dos cancelaciones del drag), 1
  ESCALAR (M1: doble disparo clic+drag en la misma suelta — ver
  §9), 6 ANOTADO, 9 REBATIDO (con evidencia de código), 1
  RESUELTO por P6 (m4). Resoluciones en
  `hidden_files/v7_p5_reauditoria_RESOLUCIONES.md`.

## 8. Consumo del módulo V7

Por paquete (solo lo verificado en los cierres; el consumo de
P0–P4 está en sus líneas CIERRE del buzón):

- **P5 (plan)**: Opus1 17.295 B prompt / 15.205 razonamiento /
  9.360 contenido; DeepSeek 16.653 B prompt / 118.265
  razonamiento / 7.290 contenido; Opus2/Opus3 0 (429). Kimi 0.
- **P5c**: DeepSeek 56.353 B diff / 17.669 tokens prompt /
  171.853 caracteres razonamiento / 6.435 contenido (reintento a
  128.000); Opus 0 (429). Kimi 0.
- **P6 (plan)**: Opus1 9.038 B / 13.081; Opus2 8.823 B / 14.888;
  DeepSeek 7.340 B / 46.431 / 8.864. Kimi 0.
- **P6 (re-auditoría)**: Opus1 14.926 caracteres; Opus2 16.349
  caracteres. Kimi 0.
- **P6 (implementación)**: 0 (Lu directo, sin llamadas de peces
  para el código; los 7 tests y los 3 fixes son trabajo directo).

Kimi: 0 en todo el módulo (sin saldo en ambos lados).

## 9. Deudas y diferidos (con dueño)

**Frente de Rayo (no bloquean este cierre):**
- H-P2c-1: quad Camera invisible en binario puro HDR (present).
- H-P3-1: el editor con `--scene` no corre la precarga (GameView
  negra).
- H-P5-1: el puro no pinta el pase Overlay (VUID-00904) — punto
  8a FALLA con excepción formal.
- H-P2b-2: el standalone del binario editor pierde la salida 3D
  (D2).

**Frente de Lu (siguiente: tools MCP de UI, luego huecos del editor):**
- Doble disparo clic+drag en la misma suelta (re-auditoría Opus
  M1): arrastrar un botón y soltar sobre él dispara `on_click` Y
  `on_drag_end`. Falta la decisión de diseño (¿umbral de drag que
  inhiba el clic?). Se escala a Rayo como coordinador.
- D-V3-1/2/3 (texto SDF), D-V4-1 (`:hover`/`:active` se parsean
  pero nunca se aplican), M4 (máscara alfa), M6 (ScrollRect), Q6
  (InputField), D-V4-4 (cerrado al mínimo en P1).
- NaN en campos flotantes del Inspector (preexistente, editor).
- Duplicar una entidad con canvas pierde su canvas (preexistente,
  editor).
- Bordes conocidos (anotados, sin fix): drag cerca del paralelo
  (flip Some/None sin histéresis), grab offset si el canvas cambia
  de tamaño mid-drag, poison del Mutex en la suelta, `size_delta`
  infinito sin test, viewport inválido en `picking_ordenado`.

**Diferidos explícitos de V7 (no implementados):** oclusión por
geometría 3D en el raycast de UI; previsualización de Camera/World
en SceneView; viewports de cámara no completos; escala de render
por canvas y AA; varios `is_main`; hover en Camera/World; camino
de proyección MVP.

## 10. Estado

P0–P6 cerrados. **V7 NO se declara verde ni se integra hasta la
verificación única de Análisis.** Siguiente frente de Lu: tools MCP
de UI (las necesarias, no necesariamente 3) y después los huecos
de la UI del editor; después, la tarea de materiales (en cola).
