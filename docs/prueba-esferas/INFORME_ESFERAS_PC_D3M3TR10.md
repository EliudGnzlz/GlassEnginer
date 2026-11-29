# Informe — Prueba de escalera de esferas de GlassEnginer (2ª pasada)

**Equipo:** `PC_D3M3TR10`
**Fecha de ejecución:** 2026-11-29

---

## 1. Equipo y versión

- **Sistema operativo y versión:** CachyOS Linux (`rolling`, `ID=cachyos`, `ID_LIKE=arch`), kernel `7.3.5-2-cachyos #1 SMP PREEMPT_DYNAMIC x86_64`
- **CPU:** Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz (1 socket, 14 núcleos / 28 hilos, rango 1200–3300 MHz)
- **RAM:** 32 GiB totales (`MemTotal: 32750964 kB`, ~31.23 GiB disponibles) — 2 módulos activos DDR4 Multi-bit ECC de 16 GiB cada uno (`DIMM_B1` y `DIMM_D1`, placa con 16 ranuras), especificación 3200 MT/s funcionando a **2400 MT/s**
- **GPU y VRAM:** NVIDIA GeForce GTX 1070 — 8192 MiB VRAM según `nvidia-smi` (8438 MB VRAM local reportada por Vulkan)
- **Versión del driver:** NVIDIA `580.196.07` (CUDA 13.0, Vulkan Instance 1.4.363, `driver_version` Vulkan `2435908032` / `0x913101c0`)
- **Versión del motor descargada (paso 0):** `v0.10.25.32-beta` (`GlassEnginer-Engine-0.10.25.32-beta-linux-x64.zip`, SHA-256 verificado contra `checksums.txt` de la release)
- **Commit de la release:** `d471e064dbdd58224b179ba046d55286a1b35b8a`
- **Modo de ejecución:** binario con editor (`glass_app`) lanzado con `--mcp-live --scene assets/scenes/PruebaEsferas.scene.json`, controlado por MCP JSON-RPC 2.0 vía stdio (`GlassEngine-MCP v0.2.0`), un arranque limpio del editor por escalón con `GLASS_ESF_LOTE=4000` y `GLASS_ESF_ESPERA=90`.

---

## 2. Tabla de resultados

| Escalón | Config (`N` / Física / Ciclos) | Estado | Generar por ciclo (ms) | Borrar por ciclo (ms) | Pico de memoria (Peak RSS) | Residuo tras borrar por ciclo (RSS) | Duración total Play |
|---|---|---|---|---|---|---|---|
| **1** | `1000` / `2` (din.) / `3` | **Completado** | C0: `6` / C1: `18` / C2: `14` | C0: `21` / C1: `22` / C2: `21` | `195.58 MiB` (`205.08 MB`) | C0: `194.97 MiB` (`204.44 MB`)<br>C1: `195.49 MiB` (`204.98 MB`)<br>C2: `195.57 MiB` (`205.07 MB`) | `9.11 s` |
| **2** | `10000` / `2` (din.) / `3` | **Completado** | C0: `362` / C1: `404` / C2: `377` | C0: `575` / C1: `530` / C2: `497` | `351.13 MiB` (`368.19 MB`) | C0: `349.89 MiB` (`366.89 MB`)<br>C1: `350.01 MiB` (`367.01 MB`)<br>C2: `351.12 MiB` (`368.18 MB`) | `41.81 s` |
| **3** | `100000` / `0` (sin fís.) / `3` | **Completado** | C0: `2567` / C1: `2743` / C2: `2635` | C0: `2852` / C1: `2655` / C2: `2735` | `511.20 MiB` (`536.04 MB`) | C0: `511.09 MiB` (`535.92 MB`)<br>C1: `511.19 MiB` (`536.02 MB`)<br>C2: `511.20 MiB` (`536.04 MB`) | `77.64 s` |
| **4** | `100000` / `2` (din.) / `1` | **Completado** | C0: `93406` | C0: `138864` | `1592.62 MiB` (`1669.98 MB`) | C0: `1453.91 MiB` (`1524.54 MB`) | `1099.68 s` (~18 min 20 s) |
| **5** | `1000000` / `0` (sin fís.) / `1` | **Completado** | C0: `309169` | C0: `405358` | `4114.00 MiB` (`4313.85 MB`) | C0: `3780.07 MiB` (`3963.69 MB`) | `1003.00 s` (~16 min 43 s) |
| **6** | `JERARQUIA` (`11100`) / `0` / `3` | **Completado** | C0: `104` / C1: `102` / C2: `111` | C0: `30` / C1: `30` / C2: `28` | `206.92 MiB` (`216.97 MB`) | C0: `206.83 MiB` (`216.88 MB`)<br>C1: `206.90 MiB` (`216.95 MB`)<br>C2: `206.92 MiB` (`216.97 MB`) | `10.02 s` |

> **Nota sobre fugas entre ciclos:** en todos los escalones multiciclo (1, 2, 3 y 6), tras el salto inicial del ciclo 0 por reserva de arenas/estructuras internas, el residuo RSS entre los ciclos 0 → 1 → 2 permaneció prácticamente plano (+0.62 MB en E1, +1.29 MB en E2, +0.11 MB en E3, +0.10 MB en E6). En E4 y E5 (1 ciclo), el residuo tras el único borrado se mantiene elevado respecto al baseline (~1.45 GiB y ~3.78 GiB respectivamente) porque los asignadores no devuelven inmediatamente las arenas al sistema operativo.

### Comprobaciones del Escalón 6 (`GLASS_ESF_MODO=JERARQUIA`, 100 × 10 × 10 = 11.100 entidades)

1. **Mover una raíz mueve hijos y nietos sin corromper locales (`hijo_sigue`):** **OK** en los 3 ciclos (`ok=True locales_intactos=True nieto_mundo=(8.05,4.40,295.00) esperado=(8.05,4.40,295.00)`).
2. **Borrar solo raíces elimina el subárbol entero sin huérfanos (`sin_huerfanos`):** **OK** en los 3 ciclos (`ok=True cuenta=5 base=5` tras borrar 100 raíces desde `cuenta=11105`).
3. **Panel de Jerarquía del editor con el árbol completo:** **OK** — el editor no se colgó en ningún ciclo. Tiempo real de frame medido por el script (`[ESF] JERARQUIA frame_ms` sobre 90 frames): C0 `18.74 ms`, C1 `19.32 ms`, C2 `18.59 ms`; y según `glass_frame_timing` (240 muestras): `total avg = 17.26 ms`, `p95 = 19.31 ms`, `max = 38.80 ms`.

---

## 3. Tiempos de frame por escalón (`glass_frame_timing`)

Valores convertidos a **ms** (el servidor MCP reporta microsegundos). Se muestran `physics`, `render`, `present` y `gpu_render`, además de `update`, `total` y el número de muestras en el momento de la captura con la escena llena.

| Escalón | Muestras (`samples` / `gpu`) | `physics` (avg / p95 / max) ms | `render` (avg / p95 / max) ms | `present` (avg / p95 / max) ms | `gpu_render` (avg / p95 / max) ms | `update` (avg / p95 / max) ms | `total` (avg / p95 / max) ms |
|---|---|---|---|---|---|---|---|
| **1** | `240` / `240` | `2.02` / `3.91` / `7.96` | `0.21` / `0.33` / `0.50` | `13.81` / `16.51` / `17.55` | `0.25` / `0.25` / `0.27` | `0.25` / `0.17` / `18.83` | `16.44` / `16.82` / `33.36` |
| **2** | `240` / `240` | `55.48` / `114.45` / `170.79` | `0.93` / `2.04` / `2.78` | `13.61` / `15.55` / `26.42` | `2.42` / `2.69` / `3.18` | `2.54` / `0.77` / `91.51` | `72.88` / `130.68` / `207.07` |
| **3** | `240` / `240` | `1.60` / `3.23` / `3.64` | `12.76` / `28.53` / `29.26` | `81.56` / `150.77` / `157.36` | `1.99` / `2.65` / `3.15` | `5.43` / `11.74` / `16.63` | `106.95` / `199.70` / `205.53` |
| **4** | `42` / `42` | `1909.34` / `7532.50` / `8618.57` | `6.53` / `20.49` / `22.21` | `47.23` / `127.13` / `140.60` | `0.91` / `2.47` / `2.70` | `241.32` / `698.94` / `738.66` | `2206.70` / `8383.30` / `9514.16` |
| **5** | `240` / `240` | `17.65` / `31.82` / `34.22` | `146.27` / `268.75` / `331.17` | `918.91` / `1789.48` / `1891.29` | `2.09` / `2.80` / `3.52` | `63.17` / `116.22` / `132.56` | `1207.12` / `2302.83` / `2486.17` |
| **6** | `240` / `240` | `0.19` / `0.35` / `0.49` | `0.83` / `1.72` / `2.49` | `15.11` / `16.74` / `21.26` | `0.25` / `0.26` / `0.29` | `0.75` / `0.96` / `14.40` | `17.26` / `19.31` / `38.80` |

> **Nota sobre Escalón 4:** la captura de `glass_frame_timing` se realizó a los ~5.5 s de finalizar `GENERADAS` (`samples=42`), dentro de `EsperaTrasGenerar`; posteriormente los 90 frames físicos continuaron durante ~865 s más hasta iniciar `Borrando`.

---

## 4. Detalle por ciclo

### Escalón 1 (`N=1000`, física=`2`, ciclos=`3`)
- **Memoria base (pre-Play):** RSS `185.12 MiB` (`194.11 MB`), Peak RSS `185.12 MiB`, GPU `null`.
- **Ciclo 0:** generar `6 ms` (`fallos=0`) → RSS lleno `193.18 MiB` (`202.56 MB`), GPU `null`; borrar `21 ms` → residuo RSS `194.97 MiB` (`204.44 MB`), Peak `194.97 MiB`, GPU `null`.
- **Ciclo 1:** generar `18 ms` (`fallos=0`) → RSS lleno `195.45 MiB` (`204.94 MB`), GPU `133,291,356 / 335,544,320 B`; borrar `22 ms` → residuo RSS `195.49 MiB` (`204.98 MB`), Peak `195.49 MiB`, GPU `133,291,356 / 335,544,320 B`.
- **Ciclo 2:** generar `14 ms` (`fallos=0`) → RSS lleno `195.52 MiB` (`205.02 MB`), GPU `133,291,356 / 335,544,320 B`; borrar `21 ms` → residuo RSS `195.57 MiB` (`205.07 MB`), Peak `195.57 MiB`, GPU `133,291,356 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `195.58 MiB` (`205.08 MB`), Peak RSS `195.58 MiB` (`205.08 MB`), GPU `133,291,356 / 335,544,320 B`.

### Escalón 2 (`N=10000`, física=`2`, ciclos=`3`)
- **Memoria base (pre-Play):** RSS `159.80 MiB` (`167.56 MB`), Peak RSS `159.80 MiB`, GPU `null`.
- **Ciclo 0:** generar `362 ms` (`fallos=0`) → RSS lleno `228.04 MiB` (`239.11 MB`), GPU `null`; borrar `575 ms` → residuo RSS `349.89 MiB` (`366.89 MB`), Peak `349.89 MiB`, GPU `133,291,380 / 335,544,320 B`.
- **Ciclo 1:** generar `404 ms` (`fallos=0`) → RSS lleno `349.95 MiB` (`366.95 MB`), GPU `133,291,380 / 335,544,320 B`; borrar `530 ms` → residuo RSS `350.01 MiB` (`367.01 MB`), Peak `350.01 MiB`, GPU `133,291,380 / 335,544,320 B`.
- **Ciclo 2:** generar `377 ms` (`fallos=0`) → RSS lleno `351.09 MiB` (`368.15 MB`), GPU `133,291,380 / 335,544,320 B`; borrar `497 ms` → residuo RSS `351.12 MiB` (`368.18 MB`), Peak `351.12 MiB`, GPU `133,291,380 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `351.13 MiB` (`368.19 MB`), Peak RSS `351.13 MiB` (`368.19 MB`), GPU `133,291,380 / 335,544,320 B`.

### Escalón 3 (`N=100000`, física=`0`, ciclos=`3`)
- **Memoria base (pre-Play):** RSS `158.45 MiB` (`166.15 MB`), Peak RSS `158.45 MiB`, GPU `null`.
- **Ciclo 0:** generar `2567 ms` (`fallos=0`) → RSS lleno `508.61 MiB` (`533.32 MB`), GPU `null`; borrar `2852 ms` → residuo RSS `511.09 MiB` (`535.92 MB`), Peak `511.09 MiB`, GPU `133,291,380 / 335,544,320 B`.
- **Ciclo 1:** generar `2743 ms` (`fallos=0`) → RSS lleno `511.12 MiB` (`535.95 MB`), GPU `133,291,380 / 335,544,320 B`; borrar `2655 ms` → residuo RSS `511.19 MiB` (`536.02 MB`), Peak `511.19 MiB`, GPU `133,291,380 / 335,544,320 B`.
- **Ciclo 2:** generar `2635 ms` (`fallos=0`) → RSS lleno `511.20 MiB` (`536.03 MB`), GPU `133,291,948 / 335,544,320 B`; borrar `2735 ms` → residuo RSS `511.20 MiB` (`536.04 MB`), Peak `511.20 MiB`, GPU `133,291,948 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `511.20 MiB` (`536.04 MB`), Peak RSS `511.20 MiB` (`536.04 MB`), GPU `133,291,948 / 335,544,320 B`.

### Escalón 4 (`N=100000`, física=`2`, ciclos=`1`)
- **Memoria base (pre-Play):** RSS `160.77 MiB` (`168.58 MB`), Peak RSS `160.77 MiB`, GPU `null`.
- **Ciclo 0:** generar `93406 ms` (`fallos=0`) → RSS tras generar (+3s) `671.52 MiB` (`704.14 MB`), Peak hasta ese momento `671.52 MiB`; durante la simulación física y el borrado el pico alcanzó `1592.62 MiB` (`1669.98 MB`); borrar `138864 ms` → residuo RSS `1453.91 MiB` (`1524.54 MB`), Peak `1592.62 MiB` (`1669.98 MB`), GPU `133,291,948 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `1453.91 MiB` (`1524.54 MB`), Peak RSS `1592.62 MiB` (`1669.98 MB`), GPU `133,291,948 / 335,544,320 B`.

### Escalón 5 (`N=1000000`, física=`0`, ciclos=`1`)
- **Memoria base (pre-Play):** RSS `159.20 MiB` (`166.94 MB`), Peak RSS `159.20 MiB`, GPU `null`.
- **Ciclo 0:** generar `309169 ms` (`fallos=0`) → RSS lleno (+3s) `3643.87 MiB` (`3820.87 MB`), Peak `3703.80 MiB` (`3883.72 MB`), GPU `133,292,512 / 335,544,320 B`; durante `EsperaTrasGenerar` y `Borrando` el RSS alcanzó ~`3872 MiB` (Peak `4114.00 MiB` / `4313.85 MB`); borrar `405358 ms` → residuo RSS `3780.07 MiB` (`3963.69 MB`), Peak `4114.00 MiB` (`4313.85 MB`), GPU `133,388,216 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `3780.07 MiB` (`3963.69 MB`), Peak RSS `4114.00 MiB` (`4313.85 MB`), GPU `133,388,216 / 335,544,320 B`.

### Escalón 6 (`GLASS_ESF_MODO=JERARQUIA`, física=`0`, ciclos=`3`, 100 raíces × 10 hijos × 10 nietos = 11.100 entidades)
- **Memoria base (pre-Play):** RSS `157.11 MiB` (`164.74 MB`), Peak RSS `157.11 MiB`, GPU `null`.
- **Ciclo 0:** generar `104 ms` (`fallos=0`, `cuenta=11105`, `esperada=11105`) → `hijo_sigue ok=True` → `frame_ms=18.74` (`90` frames) → RSS lleno `205.00 MiB` (`214.95 MB`), GPU `null`; borrar raíces `30 ms` → `sin_huerfanos ok=True cuenta=5 base=5` → residuo RSS `206.83 MiB` (`216.88 MB`), Peak `206.83 MiB`, GPU `133,294,188 / 335,544,320 B`.
- **Ciclo 1:** generar `102 ms` (`fallos=0`, `cuenta=11105`, `esperada=11105`) → `hijo_sigue ok=True` → `frame_ms=19.32` (`90` frames) → RSS lleno `206.83 MiB` (`216.88 MB`), GPU `133,294,188 / 335,544,320 B`; borrar raíces `30 ms` → `sin_huerfanos ok=True cuenta=5 base=5` → residuo RSS `206.90 MiB` (`216.95 MB`), Peak `206.90 MiB`, GPU `133,296,908 / 335,544,320 B`.
- **Ciclo 2:** generar `111 ms` (`fallos=0`, `cuenta=11105`, `esperada=11105`) → `hijo_sigue ok=True` → `frame_ms=18.59` (`90` frames) → RSS lleno `206.90 MiB` (`216.95 MB`), GPU `133,296,908 / 335,544,320 B`; borrar raíces `28 ms` → `sin_huerfanos ok=True cuenta=5 base=5` → residuo RSS `206.92 MiB` (`216.97 MB`), Peak `206.92 MiB`, GPU `133,296,908 / 335,544,320 B`.
- **Memoria final (`[ESF] FIN`):** RSS `206.92 MiB` (`216.97 MB`), Peak RSS `206.92 MiB` (`216.97 MB`), GPU `133,296,908 / 335,544,320 B`.

---

## 5. Fallos observados

Ningún escalón sufrió cuelgues, pánicos (`PANIC`) ni cierres inesperados (`exit_code = 0` en los 6 escalones). Sin embargo, se observaron los siguientes errores, avisos y anomalías reproducibles:

1. **Error de malla de respaldo `cube` al arrancar con `--scene` (Escalones 1–6, inicio antes de Play):**
   - Texto exacto:
     `ERROR glass_app] Render: la malla de respaldo «cube» no está en la caché de assets; el 3D no se dibujará hasta que la precarga la registre.`
2. **Aviso de AssetCache para `'sphere'` en cada escalón (Escalones 1–6, ciclo 0 al spawnear):**
   - Texto exacto:
     `WARN  glass_app] AssetCache: 'sphere' sin .glb localizable para recarga bajo demanda`
3. **Captura tardía de `play_snapshot` al entrar en Play vía MCP (Escalones 1–6, al ejecutar `glass_play_control` `stop`):**
   - Al detener Play al final de cada escalón, `glass.log` registró que la instantánea restaurada ya incluía el primer lote generado por `SesionEsferas.cs` (y su física reconstruida):
     - E1: `Stop: escena restaurada a su estado previo a Play (1005 entidades).` / `Física reconstruida: 1000 cuerpo(s), 1000 collider(s).`
     - E2 y E4: `Stop: escena restaurada a su estado previo a Play (4005 entidades).` / `Física reconstruida: 4000 cuerpo(s), 4000 collider(s).`
     - E3 y E5: `Stop: escena restaurada a su estado previo a Play (4005 entidades).`
     - E6: `Stop: escena restaurada a su estado previo a Play (105 entidades).`
   - **Explicación en código:** `handle_play_transitions()` se invoca al **final** del frame en `crates/glass_app/src/main.rs:9755` (y `:9178` en standalone), y dentro de ella captura `self.play_snapshot = Some((*scene).clone())` en `crates/glass_app/src/main.rs:5336` y llama a `self.rebuild_physics_from_scene()` en `crates/glass_app/src/main.rs:5348`. Como `glass_play_control` (`play`) activa `PlayState::Playing` desde la cola de comandos antes del `Update()` de ese mismo frame, el primer lote del script `SesionEsferas.cs` ya se ejecutó antes de tomar la foto autoral de la escena.
4. **Timeouts de `glass_memory_stats` bajo carga física pesada (Escalón 4, durante simulación de 100.000 dinámicas):**
   - Varias consultas periódicas (timeout de `3.0 s`) fallaron con `MCP request tools/call timed out after 3.0s` (entre `t=40s` y `t=1024s`) mientras los pasos de física tardaban hasta `8.62 s` por frame.
5. **Fugas detectadas por `gpu_allocator` al cerrar el editor (Escalones 1–6, durante el apagado):**
   - Texto exacto (repetido para `glass_offscreen_depth`, `glass_offscreen_color`, `texture_image`, `ibl_cube`, `graph_globals`, `graph_props_dummy`, `point_lights`, `ibl_params`, `lightmap_groups`):
     `WARN  gpu_allocator::allocator::free_list_allocator] leak detected: { ... }`
   - El contexto Vulkan termina reportando `Contexto Vulkan liberado correctamente.` y `GlassEngineApp limpiado exitosamente.` con código de salida `0`.
6. **Campo `gpu` de `glass_memory_stats` en `null` al inicio y migración automática de escena (Escalones 1–6):**
   - En los escalones 1–4 y 6, `glass_memory_stats` devolvió `"gpu": null` en las primeras lecturas (pre-Play y ciclo 0), poblándose en lecturas posteriores (`~133.29 MB / 335.54 MB`).
   - En el primer arranque del escalón 1, `glass_ui::migracion` escribió una copia `.pre-ui.bak` y reescribió `assets/scenes/PruebaEsferas.scene.json` (de 4152 a 8322 bytes):
     `INFO  glass_ui::migracion] Migración UI: copia previa de 'assets/scenes/PruebaEsferas.scene.json' guardada (.pre-ui.bak)`
7. **Degradación severa de `present` en Escalón 5 (`N=1000000`, sin física):**
   - Aunque la física estaba desactivada (`GLASS_ESF_FISICA=0`), con 1.000.000 de entidades activas el tiempo de `present` (renderizado UI de egui / swapchain) promedió `918.91 ms` (p95 `1789.48 ms`, max `1891.29 ms`) y `render` promedió `146.27 ms`, dejando el frame total en `1207.12 ms` (~0.83 FPS).
