# INFORME MATERIALES — Frente M1–M8 (materiales, contrato v2)

Rama `lu/mcp-ui` (código en `097a1a1`). Cierre del frente 2026-12-01.
**El frente NO se declara verde ni se integra a `main` hasta la verificación única de Análisis.**

M1–M4 ya están integrados a `main` (merge `3e7b598`, release v0.10.25.41-beta, tras el APTO de Análisis a M4, buzón `cab3a7c`). M5–M8 quedan fuera de `main` hasta el APTO de Análisis al cierre de este frente; nada se integra hasta entonces.

## 1. Alcance

Un solo sistema de materiales (contrato v2, `buzon/harness/contrato_materiales_v2.md`; análisis previo en `buzon/harness/analisis_materiales_lu.md`; M0 cerrado en papel 2026-11-27 con las 9 decisiones de Rayo, buzón `6d2c9f6`):

- Formato v2 del activo `.material.json` (`shader`, `variant_of`/`variant_overrides`, mapas de superficie, opciones) con paridad v1.
- GPU: set 7 de mapas, push constants sin crecer de 256 B, variantes de pipeline, `render_queue`, sombra con recorte alfa.
- Editor: Inspector con preview resuelta, renombre seguro con actualización de referencias.
- Variantes: resolución base+diff en memoria con detección de ciclos.
- Fachada C#: `material`/`materials`/`sharedMaterials` sobre el activo resuelto + multimaterial.
- Metadatos `PropertyDef` en las 9 props PBR.
- Tools MCP: crear, leer y escribir el activo con validación.
- Medición M8: decidir con números si el push por draw limita (a) y si hace falta bindless real (b).

No forman parte del frente: `glass_material_list` (D6, decidida por Rayo: NO se implementa; paridad, ningún asset tiene listado; queda anotada para decidirla al cerrar el frente con la verificación de Análisis), bindless real (M8 lo descarta), la interacción MCP en runtime (territorio V6), la vista previa 3D dedicada, GUID de identidad, detail inputs, specular workflow, ni la animación (post-1.0, solo por orden expresa del usuario).

## 2. Módulos

### M0 — Contrato y análisis (Lu directo, en papel)
Contrato v2 (`buzon/harness/contrato_materiales_v2.md`) + análisis (`buzon/harness/analisis_materiales_lu.md`). Reglas que rigieron el frente: orden M0→M8, peces SOLO en M2 y M5, proveedor por módulo (M1 DeepSeek, M2 Opus, M3 DeepSeek, M4 DeepSeek, M5 Opus, M6 DeepSeek, M7 DeepSeek, M8 Rayo/medición), `pbr.frag` solo en la ventana de M2, `MaterialData` en `glass_core::material`.

### M1 — Formato v2 y captura en importadores (DeepSeek flash)
`MaterialData` se muda a `glass_core::material` (re-export en scene) y gana `shader` (`"pbr"` / `"graph:<nombre>"`), `variant_of`/`variant_overrides` (solo formato), `shader_properties`, mapas de superficie y opciones, todo `serde(default)` con paridad. `resolver_shader` define el camino del `MeshData.shader` heredado. `MeshData.materials: Option<Vec<String>>` (multimaterial). `glass_fbx` captura normal/oclusión/emisivo (sin MR combinado: ufbx 0.7.2 no expone uno). `GltfMaterial` captura el material glTF completo.
Commit `49f5ded` (8 archivos, +736/−71). Suite 1.608/0. CI de GitHub #660 (run 46293056787) success. Barrido S1–S23 22/0/1. Físico de paridad por el camino real (standalone puro, MaterialTest, binario pre-M1 vs M1): **0 píxeles distintos de 1.152.000**. Buzón CIERRE `01cfe73`.

### M2 — GPU de materiales (Opus + peces)
Set 7 "material maps" (normal/MR/oclusión/emisivo) en PBR y piel; push sin crecer de 256 B (`light_color.w` = banderas, `camera_pos.w` = corte, `lm_params.z/w` = escalas); variantes de pipeline por mezcla y cull con creación perezosa; `render_queue` en la ordenación; sombra del sol con el mismo recorte alfa que el pase PBR. Canales MR según la spec glTF (G = rugosidad, B = metálico) — la DUDA la resolvió Rayo (buzón `4bd3b9a`): M2 estaba bien, él corrigió el contrato. Tres arreglos de raíz encontrados por los rigs: normal plana que nunca se creaba, emisivo glTF que no llegaba al push, normal plana inclinada ~0,3° moviendo los brillos GGX.
Commit `75bbbe9` (10 archivos, +1.698/−172). Suite 1.608/0 (sin tests nuevos: verificación por rigs). CI run 46308505146 success. Barrido 22/0/1. Físicos (puro, HDR, llvmpipe): rig A paridad opaca exacta (el cristal difiere por diseño, probado con controles); rig B mapas 7/7 puertas; rig C modelo real Polygon 0 px distintos. Peces: Opus APTO CON CAMBIOS (10 hallazgos), DeepSeek NO APTO (13, 3 Bloqueantes); resoluciones en `hidden_files/m2_PECES_RESOLUCION.md`. Buzón CIERRE `3117e6b`.

### M3 — UI del editor (DeepSeek flash)
Editor de material en el Inspector (espejo del de physmat: esfera de preview por rasterizador software, todos los campos v2 editables, `shader_properties` y `variant_overrides` de solo lectura, guardado en `control_consolidado`, "Referenciado por" desde la escena abierta). Renombre seguro en Project (`actualizar_referencias_material` reescribe `material`/`materials`/`variant_of` en escenas/prefabs/materiales; refresco en vivo).
Commit `eaf9c55` (5 archivos, +1.083/−15). Suite 1.613/0 (+5). CI de GitHub success (check-runs). Barrido 22/0/1. Físico en el editor real (Xvfb, escena TestM3): Inspector con valores de disco, edición de textura escrita a disco, renombre TestM3→TestM3b con 1 archivo de referencias actualizado y cubo dorado intacto. Incidente: intento 1 de DeepSeek murió `finish=length` (64.000 razonamiento / 0 contenido); reintento del paquete ENTERO a 128.000 según la norma cerrada. Buzón CIERRE `65b2818`.

### M4 — Resolución de variantes (DeepSeek flash)
`resolver_variante_material` puro en `glass_core::material` (base+diff en memoria, ciclo → error duro, clave desconocida y tipo incompatible → error duro, `shader_properties` fusiona por clave; el resuelto conserva `variant_of` y limpia `overrides`) + `aplicar_overrides_material`; el cargador y el Inspector resuelven antes de subir texturas; preview del Inspector con el material RESUELTO + editor de overrides (26 campos) + aviso "Variante sin resolver".
Commit `c49f239` (3 archivos, +535/−32). Suite 1.621/0 (+8). CI de GitHub success. Barrido 22/0/1. Físicos: F1 variante HijaM4→BaseM4 cubo azul puro (15.302 px, media (25,25,206)); F2 ciclo → warn exacto + cubo gris (198,198,198); F3 editor esfera azul resuelta (0,0,221), roughness 0.8→0.1 guardado con `variant_of` intacto; F4 CicloA → aviso naranja + esfera blanca, sin crash. Incidentes: intentos 1 y 2 de DeepSeek muertos con razonamiento y 0 contenido; intento 3 a 256.000 llegó entero; el resolutor genérico chocó con el límite de recursión y se arregló de raíz con un helper recursivo de tipo fijo (`&dyn Fn`). **APTO de Análisis (buzón `cab3a7c`) e INTEGRADO a `main` con M1–M3 (merge `3e7b598`, release v0.10.25.41-beta).** Buzón CIERRE `93889fd`.

### M5 — Fachada C# (Opus + peces; diff revisado por Rayo antes del cierre, contrato 6.3)
`material`/`materials`/`sharedMaterials` sobre el activo resuelto + consumo de `MeshData.materials` (multimaterial). Reglas de diseño: la fachada NUNCA escribe `SceneState` (mapas de runtime en la app); prioridad instancia → override → `materials[i]` → `material` → rango glTF → default; handles generacionales u32 (slot monótono + generación, slot 0 inválido); `sharedMaterial` nunca nulo con malla; ediciones compartidas solo en caché, nunca a disco; rangos validados en Rust.
Commit `6aa0da0` (12 archivos). Suite 1.636/0 (+15). CI de GitHub success. Barrido 22/0/1. Físico (`M5FisicoTest.cs`, editor `--standalone`): F1–F6 todos PASS (F4 separación lum 49,6; F5 escena byte-idéntica; F6A mismo handle en F1 y F6A, roughness 0.1 tras Release). Dos arreglos de raíz del físico: la poda del batch builder borraba la instancia del rango 0 en primitivas (`unwrap_or(0)` → `unwrap_or(1)`) y `apply_pending_scene_load` limpiaba los mapas de runtime en CADA frame (los clears estaban antes del `has_pending()`; ahora solo en cambio de escena real). Peces: Opus NO APTO + DeepSeek NO APTO, convergentes; resoluciones en `hidden_files/m5_PECES_RESOLUCION.md`, sin re-auditoría. Incidente: la llamada P-B 1 de Opus se truncó a los 85 s (no es el muro de 271 s); recuperada con pb2/pb3. Incidente ABI: `FnPtr` de netcorehost no implementa fns `extern "system"` de 9 args — el puente de materiales usa el patrón struct-pointer en ambos lados. Buzón CIERRE `53ea1ed`; Rayo aprobó el diff (`ff03e37`) y recibió el cierre (`c0a7261`).

### M6 — PropertyDef en las 9 props PBR (DeepSeek flash + Opus solo para A1, con autorización de Rayo)
A1 metadatos `PropertyDef` (`label`/`min`/`max`/`hdr`/`tooltip`) + `PropertyKind::Bool` + `PropertyValue::Bool` + `defs_propiedades_pbr()` con las 9 defs (`5c3307f`); A2 el Inspector lee etiquetas y rangos desde las defs (`9d53516`); A3 `validar_rangos_material` lee min/max de las defs para metallic/roughness (`8e94414`; alpha_cutoff, occlusion_strength y normal_scale conservan sus reglas, sin def entre las 9). Arreglo de raíz de Lu: las etiquetas D5 iban sin acento en A1 (Metalico/Repeticion) — corregidas a Metálico/Repetición.
Suite 1.640/0 (+4: 3 A1 + 1 A3). CI de GitHub success en los tres commits. Barrido 22/0/1. Físico: runtime (M6Fisico) BASE metallic=1 roughness=0.28, RECHAZO rc=-1 con el error exacto de rango en 'metallic': 1.5, ESPEJO y SETTER metallic=1; GUI (editor real, oro) las 9 filas con etiquetas D5 y valores de disco, Transparente como checkbox. Sin peces (contrato: solo M2/M5). Incidente del muro ~271 s: el paquete A entero murió 3 veces en DeepSeek con razonamiento y 0 contenido, y A1 también; Rayo resolvió partir por tarea (buzón `50c3b6b`) y mover solo A1 a Opus con el freno local de razonamiento (buzón `5770d42`): A1 completó en Opus en 33 s; A2 y A3 volvieron a DeepSeek flash y llegaron limpios. Buzón CIERRE `8f7de91`.

### M7 — Tools MCP de materiales (DeepSeek flash)
P1 `glass_material_create` (`c9fd8d3`): crea assets `.material.json` con validación (nombre, shader, grafo, parcial por `aplicar_overrides_material` + rangos por defs), nunca sobrescribe, refresco de caché. P2 `glass_material_get` (`a029273`): solo lectura, JSON crudo en disco sin resolver variantes, con/sin sufijo, -32004 si no existe. P3 `glass_material_set` (`faae3d1`): escribe propiedades con fusión en dos grupos (`variant_of`/`variant_overrides` de nivel superior + resto por `aplicar_overrides_material`), validación de rangos, escritura y refresco de caché. Las tres son APP_EXEC + Command Queue (APP_EXEC_TOOLS 4→5; crate 79→82 tools, 75 en vivo medido en tools/list). ANOTADO: en vivo los errores del brazo app llegan como -32006 (código genérico de la cola) con el mensaje intacto; -32602 solo en la vía directa sin bombeo.
Suite 1.657/0 (+17: 6 P1 + 4 P2 + 7 P3). CI de GitHub success en los tres commits. Barrido 22/0/1. Físico MCP-live (editor real, MaterialTest): **18/18 PASS** — crear ok, get con/sin sufijo, get inexistente -32004, set metallic 1.5 rechazado con disco intacto (SHA), set roughness 0.5 + `variant_of` oro ok (disco y get lo confirman), set `variant_overrides` ok, set sobre inexistente rechazado; Inspector verificado en captura (prueba_m7, Albedo rojo, Rugosidad 0.50, preview dorada resuelta; los campos crudos en las filas según la nota (2) del APTO de M4). Sin peces. Incidente: los errores de DeepSeek en P1/P2/P3 (archivo inexistente, `queue.submit` como Result, bloque de schema roto, módulo de tests entre brazos de match) se reescribieron a mano antes de aplicar, verificando cada bloque contra el repo. Buzón CIERRE `97dadc6`; Rayo recibió M7 (`1f962ae`) y decidió D6.

### M8 — Medición y decisión bindless (Rayo; 0 llamadas a API)
Pregunta del análisis (INFORME_ANALISIS_MATERIALES.md:234): medir si el push por draw limita cuando el render instanciado de `main` se integre en esta línea. Dos decisiones separadas: (a) `StorageBuffer<GpuMaterialData>` — solo si la medición lo exige; (b) bindless real (descriptor indexing) — fuera salvo necesidad demostrada. Premisa verificada contra código: el render instanciado NO está en `lu/mcp-ui` (línea A = punta `faae3d1`, N draws + N pushes por frame; línea B = `main` en worktree de solo lectura `GlassEnginer-main-med`, detached en `ebb0411`, G grupos por frame).
Instrumento: script C# `M8MedicionTest.cs` (commits `5febc5c` + `097a1a1`, 200 frames medidos entre INICIO y FIN; FPS = 200/Δt, precisión ±~2% por la resolución de 1 s del log) + escenas generadas (misma/mixta × 0/100/500/1000; N=2000 generado, no medido: la pendiente 0→1000 ya respondía). Matriz de 11 celdas, 31 reps, reanudable desde el CSV; el vigilante la mantuvo viva entre reemplazos de VM (guardian `m8_vigilante`, retirado al completarse).
**Matriz COMPLETA 31/31.** Medianas FPS (llvmpipe):

| Celda | lu | main |
|---|---|---|
| misma-0 (HDR, base) | 10,00 | — |
| misma-100 (HDR) | 4,26 | 4,00 |
| misma-500 (HDR) | 2,82 | 2,74 |
| misma-1000 (HDR) | 2,41 | 2,08 |
| mixta-500 (HDR) | 3,13 | 2,82 |
| misma-1000 (legacy) | 3,40 | 2,74 |

Decisión (a) **NO**: a N=1000 misma, main es 13,5% MÁS LENTA que lu (2,08 vs 2,41), no 2x más rápida; diferencia <20%; el coste crece con N en las dos líneas (lu 10,0 → 2,41, 4,15x), B no es plana ni 5x mejor. Decisión (b) **NO**: en main, mixta-500 2,82 vs misma-500 2,74, la mixta es 2,8% MÁS RÁPIDA, lejos de 2x más lenta. Legacy confirma la conclusión (misma-1000: main 19,4% más lenta). **Rayo CONFIRMÓ (a) NO y (b) NO (buzón `1894d1f`, verificando la aritmética: 13,7% por redondeo, 2,9% en (b), 19,4% en legacy exacto). M8 CERRADO con la medición y la decisión, sin diseñar nada.** D6 CONFIRMADA: sin `glass_material_list`.
Datos para Análisis en `buzon/harness/m8/` (`m8_resultados.csv` 31/31 + `m8_matriz.log` + `m8_build_main.log` + 28 logs `m8_medir_*.log`; buzón `72d4a4d`). Caveats honestos: la captura falló en la mayoría de reps (import/PIL ausentes tras los reemplazos de VM; el FPS está intacto, INICIO/FIN en log y cierre limpio); en legacy las capturas salieron negras (0 dorados), sin confirmación visual en legacy; en HDR la rejilla sí se ve (266 dorados en lu mixta-500 rep2). Consumo M8: 0 llamadas.

## 3. Checklist de verificación única (para Análisis)

- [ ] Cada módulo en su commit de cierre, en la punta de `lu/mcp-ui` (`097a1a1`): M1 `49f5ded`, M2 `75bbbe9`, M3 `eaf9c55`, M4 `c49f239`, M5 `6aa0da0`, M6 `5c3307f`/`9d53516`/`8e94414`, M7 `c9fd8d3`/`a029273`/`faae3d1`, M8 `5febc5c`/`097a1a1`.
- [ ] CI de GitHub en verde para cada commit de cierre (M1 #660, M2 run 46308505146, M3–M7 success por check-runs, M8 `097a1a1` success verificado).
- [ ] Suite local con el pipeline exacto del CI: 1.657 passed / 0 failed en la punta (M8 no añade tests Rust).
- [ ] Barrido anti-regresión S1–S23 por módulo: 22 VERDE / 0 ROJO / 1 N/A (S18) en los 7 módulos con código; M8 no tiene barrido (no toca código).
- [ ] Físicos por el camino real con evidencia medible: paridad M1 0 px, rigs M2 A/B/C, editor real M3, F1–F4 M4, F1–F6 M5, runtime+GUI M6, MCP-live 18/18 + Inspector M7, matriz 31/31 M8.
- [ ] Peces solo en M2 y M5, con resoluciones aplicadas o rebatidas con evidencia.
- [ ] Consumo total por proveedor (§8) igual a la suma de los CIERRE de módulo en el buzón.
- [ ] Datos M8 a mano en `buzon/harness/m8/`; el resto de la evidencia (barridos, logs de suite, drivers físicos) vive en el local de Lu (`~/workspace/goals/glassenginer-second-agent-work/hidden_files/`), no en ninguna rama — igual que en el frente MCP UI.

## 4. Hallazgos de raíz del frente

- M2: la normal plana de la caché nunca se creaba; el emisivo glTF no llegaba al push; la normal plana inclinada ~0,3° movía los brillos GGX (los tres, arreglos de raíz dentro del paquete).
- M4: el resolutor genérico chocó con el límite de recursión del compilador; arreglo de raíz con un helper recursivo de tipo fijo (`&dyn Fn`).
- M5: la poda del batch builder borraba la instancia del rango 0 en primitivas; `apply_pending_scene_load` limpiaba los mapas de runtime en CADA frame (los clears estaban antes del `has_pending()`).
- M5 (ABI): `FnPtr` de netcorehost no implementa fns `extern "system"` de 9 args — el puente de materiales usa el patrón struct-pointer en ambos lados.
- M6: el muro ~271 s de la pasarela (DeepSeek y Opus mueren con razonamiento y 0 contenido) — remedio autorizado por Rayo: partir por tarea, luego Opus con freno local.
- M7: en vivo los errores del brazo app llegan como -32006 (código genérico de la cola) con el mensaje intacto.
- M8: a N=1000 el instanciado de `main` es más lento que el camino por ítem de `lu` en llvmpipe, en HDR y en legacy — el push por draw no limita a escala realista.

## 5. Pipeline (exacto del CI, en local)

Suite final en la punta `097a1a1`: **1.657 passed / 0 failed** (M1 1.608 → M2 1.608 → M3 1.613 → M4 1.621 → M5 1.636 → M6 1.640 → M7 1.657; M8 añade 0 tests Rust). CI de GitHub en verde para `097a1a1` (Build y tests (Linux), verificado por check-runs). El pipeline local es el exacto del CI (build con `RUSTFLAGS="-D warnings"`, clippy, build puro, dotnet, `xvfb-run cargo test --workspace --locked`); los incidentes de entorno (ICD Vulkan ausente tras reemplazos de VM, `ui_dorada` con `ERROR_INCOMPATIBLE_DRIVER`, apt ocupado por el replay) se resolvieron como entorno y se re-verificaron en verde, nunca como código.

## 6. Barrido anti-regresión S1–S23

Cada módulo con código cerró su barrido en **22 VERDE / 0 ROJO / 1 N/A (S18, MeshForge en pausa)**: M1 `m1_BARRIDO_S1_S23.md`, M2 `m2_BARRIDO_S1_S23.md`, M3 `m3_BARRIDO_S1_S23.md`, M4 `m4_BARRIDO_S1_S23.md`, M5 `m5mat_BARRIDO_S1_S23.md`, M6 `m6_BARRIDO_S1_S23.md`, M7 `m7_BARRIDO_S1_S23.md` (en `hidden_files/`, local de Lu). M8 no tiene barrido: no toca código, solo mide. Ningún módulo dejó un S23 en rojo; el conteo de tools quedó en 82 en el crate / 75 en vivo (M7).

## 7. Peces

Solo M2 y M5, según el contrato. M2: Opus APTO CON CAMBIOS (10 hallazgos), DeepSeek NO APTO (13, 3 Bloqueantes); resoluciones en `hidden_files/m2_PECES_RESOLUCION.md` (la DUDA de canales MR la resolvió Rayo, buzón `4bd3b9a`). M5: Opus NO APTO + DeepSeek NO APTO, convergentes; resoluciones en `hidden_files/m5_PECES_RESOLUCION.md`, sin re-auditoría. M1, M3, M4, M6, M7 y M8 sin peces. Kimi sin saldo durante todo el frente (tercera familia no disponible).

## 8. Consumo del frente (total por proveedor, suma de los CIERRE de módulo)

**Opus (MWAPI): 91.133 tokens de salida contados** (+ 3.099 de entrada, solo M6 A1). Desglose: M2 34.253 (peces 3.523 + M2-A 15.489 + M2-B1 8.801 + M2-B2 6.440); M5 53.041 (peces 7.885 + P-A1 13.220 + P-A2a 10.504 + P-A2b 15.025 + P-B pb2 2.857 + pb3 3.550); M6 3.839 (A1). M1, M3, M4, M7 y M8: 0. Nota: la llamada P-B 1 de M5 llegó truncada (25.267 caracteres de contenido, sin conteo registrado) y NO entra en la suma.

**DeepSeek flash: 17 llamadas** (10 con contenido, 7 muertas con razonamiento y 0 contenido, todas reintentadas según la norma cerrada). Razonamiento 203.249 tokens donde se declaró en tokens (M1 24.916 + peces M2 28.712 + M3 intento 2 44.068 + M4 intento 3 38.703 + peces M5 34.244 + M6 A2 25.597 + A3 7.009); 1.182.411 caracteres de razonamiento donde se declaró en caracteres (M3 intento 1 64.000 + M4 intentos 1–2 51.489 + 247.631 + M6 paquete A 11.248 + 215.150 + 109.427 + A1 94.570 + M7 P1 182.754 + P2 76.444 + P3 129.698); contenido 174.265 caracteres en las 10 llamadas con contenido. Las unidades no se mezclan: lo declarado en tokens suma en tokens y lo declarado en caracteres suma en caracteres.

**Convención de conteo único (aclaración H-2 de la verificación):** cada llamada se suma UNA sola vez, en la unidad en que se declaró su razonamiento. M6 A2 y A3 se declararon en tokens y en caracteres y se suman solo en tokens; las 64.000 de M3 intento 1 se suman solo en caracteres. Un lector que sume todo lo que diga «caracteres» obtendría otra cifra; la aritmética de arriba es exacta bajo esta convención.

**Kimi: 0** (sin saldo durante todo el frente; no se usó).

**M8: 0 llamadas** (medición, sin peces).

El frente consumió sobre todo en los dos módulos con peces (M2 y M5) y en la saga del muro de M6 (4 llamadas muertas antes de los dos éxitos). El resto de los paquetes llegó en 1–3 llamadas.

## 9. Deudas y diferidos (con dueño)

- `glass_material_list` no existe (D6 confirmada por Rayo): decidirla al cerrar el frente con la verificación de Análisis. Dueño: Rayo.
- H-M5-1: `glass_capture_viewport` siempre sintética (`update_viewport_snapshot` sin llamadas). Dueño: frente de faltas de la UI del editor (Lu) o Rayo, según decida Análisis.
- En vivo, errores del brazo app como -32006 con el mensaje intacto (-32602 solo en la vía directa). ANOTADO, comportamiento conocido.
- DS13 (M2): sombra de piel + clip sin rig; sombras de luces puntuales no recortan; un solo juego de UV para todos los mapas; cull sin aplicar al pipeline con piel. ANOTADO.
- Descriptor budget: llvmpipe `maxBoundDescriptorSets` = 8, los 8 en uso tras M2 — un futuro bindless debe reutilizar un set existente. ANOTADO (M8 lo deja sin diseñar).
- El warn de variante sin resolver se repite por frame mientras la variante cíclica está seleccionada (ruido de log). ANOTADO (también nota (1) del APTO de M4).
- El Inspector de una variante muestra los valores crudos del archivo en las filas y los resueltos solo en la preview (nota (2) del APTO de M4). ANOTADO, pulido de presentación.
- Enter del renombre inline solo confirma si el campo pierde el foco en el mismo frame (preexistente, no de M3). Frente de faltas de la UI del editor.
- M8: la copia de `M8MedicionTest.cs` en el worktree `GlassEnginer-main-med` fue retirada el 2026-12-01 durante el cierre (worktree verificado pristino, en `ebb0411`, sin cambios). Cerrada.

## 10. Estado

Frente de MATERIALES CERRADO 2026-12-01: M1–M8 con sus CIERRE en el buzón (`01cfe73`, `3117e6b`, `65b2818`, `93889fd`, `53ea1ed`, `8f7de91`, `97dadc6`, DUDA M8 `204cf71` + DECISIÓN de Rayo `1894d1f`), suite final 1.657/0, CI en verde en la punta `097a1a1`, barridos 22/0/1 por módulo, consumo total en §8. M1–M4 integrados a `main`; M5–M8 fuera de `main` hasta el APTO de Análisis. Verificación del frente (§11): **APTO** por ambos brazos; queda la confirmación de Rayo. **Nada se integra a `main` hasta su APTO.** Frente siguiente: INTERFAZ GRÁFICA DEL EDITOR (orden de D3m3tr10 del 2026-11-30); Rayo pasa el análisis de la interfaz de Unity antes de que empiece la auditoría.

## 11. Verificación del frente (agente de Análisis independiente, orden de D3m3tr10 del 2026-12-01)

**Veredicto global: APTO** — sin hallazgos bloqueantes ni mayores. Dos brazos independientes, familias distintas de cada implementador.

**Brazo Claude (contexto fresco, solo lectura; veredicto en `hidden_files/verificacion_materiales/VEREDICTO.md`):** verificó ejecutando, no de declaraciones: cadena de padres continua `f229c03 → … → 13b2792`; los stats de los 14 commits coinciden al archivo y a la línea con lo declarado en los CIERRE del buzón y en este informe; CI de GitHub en verde en los 13 commits de módulo salvo H-1, y dos runs en verde en `13b2792`; suite re-medida por él en un worktree scratch sobre `13b2792` con el pipeline exacto del CI (`RUSTFLAGS="-D warnings"`): build, clippy, build puro y dotnet en verde, tests **1.657 pasados / 0 fallos** (61 binarios), exacto al declarado; los 7 barridos existen, cubren S1–S23 y declaran 22 VERDE / 0 ROJO / 1 N/A (S18); medianas de M8 recalculadas desde el CSV (31 filas, las 11 celdas coinciden; la decisión (a) NO y (b) NO es la correcta con esos números); consumo re-sumado desde las líneas CIERRE del buzón, exacto al de la §8; este informe en la punta es byte-idéntico a su copia en `buzon/harness/`.

Hallazgos del brazo Claude (menores, documentales):
- **H-1:** `5febc5c` (primer commit del script M8) no tiene check-run propio; el verde de M8 lo sostiene el run en verde de su hijo `097a1a1`. Nadie afirmó un run independiente para él, así que no hay afirmación falsa.
- **H-2:** la §8 no explicitaba su convención de conteo único (M6 A2/A3, declarado en tokens y caracteres, se suma solo en tokens; las 64.000 de M3 intento 1 van a caracteres). Aclarada arriba, en la §8, con esta frase.

**Brazo DeepSeek (paquetes implementados por Opus: M2, M5, M6-A1; diff contra las afirmaciones de sus CIERRE):**
- **M2: APTO** — las 10 afirmaciones OK (set 7 con 4 bindings en PBR + piel, push sin crecer, canales MR G=rugosidad/B=metálico, `ensure_flat_normal_texture` conectado, emisivo glTF en el push, salto de perturbación ≤0,0004, variantes perezosas por cull + `render_queue` en la clave de orden, pipeline de recorte de profundidad para sombras de sol, sets 1/2/3 y `ShadowUbo` intactos, 10 archivos). Menor: la fuente interna de `depth_clip.frag` no viaja en el diff; solo se verifica el pipeline, su uso y el push del umbral.
- **M5: APTO** — las 9 afirmaciones OK (12 archivos, la fachada nunca escribe `SceneState`, prioridad instancia → override → `materials[i]` → `material` → glTF → defecto, `unwrap_or(1)`, clears dentro del brazo de carga real de escena, handles generacionales, 9 funciones FFI con `catch_unwind` e `InitMaterialBridge` por puntero a struct, el setter de compartido libera primero la instancia y escribe solo en caché, validación de rangos en Rust). Menor: el CIERRE dice «clears solo en cambio de escena real», pero el diff también añade clears al salir de Play; el «solo» es impreciso y no afecta al arreglo. La suite, el CI, el barrido, los físicos F1–F6 y los consumos no son comprobables con el diff y quedan cubiertos por el brazo Claude.
- **M6-A1: APTO** — las 7 afirmaciones OK (5 campos nuevos con `#[serde(default)]`, `Bool` en kind y valor con hueco UBO, `defs_propiedades_pbr()` con exactamente 9 defs y defaults de paridad, etiquetas y rangos, 35 literales completados, archivo de test nuevo con 3 tests, 3 archivos). Menor: la corrección de etiquetas a «Metálico»/«Repetición» NO está en el diff A1 (ahí siguen sin acento); llegó en el commit A3 `8e94414`, como declara el CIERRE de M6.

Consumo del brazo DeepSeek: 3 llamadas, las tres finish=stop (M2 119 s, M5 92 s, M6-A1 66 s); razonamiento 40.290 tokens (150.339 caracteres); contenido 5.704 caracteres; completion 42.119 tokens.

Límites declarados por la verificación: los físicos históricos de M1–M7 no se re-ejecutaron (se verificó su consistencia documental, no los píxeles); la revisión de código en profundidad de M2/M5/M6-A1 queda en manos de DeepSeek, por la regla de familias; de esos módulos el brazo Claude verificó commit, stats y CI, que cuadran.

**La integración de M5–M8 a `main` queda en manos de Rayo, con este veredicto APTO como base; su APTO es la confirmación.**
