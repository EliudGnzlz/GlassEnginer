# Análisis de prueba limpia — GlassEnginer v0.10.25.127-beta + NeoFPS v1.1.33

> Todas las horas de reloj de este informe están en **America/Caracas (VET, UTC-4)**. Las líneas de log llevan marca UTC (`...Z`) y se citan **literales**, sin convertir; su hora VET es la UTC menos 4 h.
> Orden: buzón de Rayo, 2026-12-29 11:03 VET (commit `40b370d`), desbloqueada a las 11:14 VET (commit `7607f92`, que pasó a borrador las releases .128–.153 para que el Hub ofreciera la .127). Pasada limpia de **v0.10.25.127-beta**, commit `b3f4a76`, entorno limpio, proyecto nuevo, NeoFPS reimportado desde cero, **sin vídeos**.
> Fuentes: `00_entorno.txt`, `00_release.json`, `notas_paso1.txt`, `notas_paso2.txt`, `notas_paso3.txt`, `log_paso1_*.txt`, `log_paso1b_*.txt`, `log_paso2_play1.txt`, `log_paso2_play2.txt`, `log_paso3_*.txt`, `intento_previo/`, el log vivo `home_limpio/GlassEnginer/glass.log` (8,968 líneas al cierre de la pasada), `proyecto_neofps/PruebaNeoFPS_127/project.glass`, `proyecto_neofps/PruebaNeoFPS_127/Assets/.glass/informe_importacion.txt` y las capturas PNG de `evidencias/`. Los números de línea de los logs citados corresponden al archivo nombrado en cada caso.
> Correspondencia de líneas con el log vivo: `log_paso1b_editor_glass.txt` = líneas 1–2319; `log_paso2_play1.txt` = 2320–3183; `log_paso2_play2.txt` = 3184–3980; `log_paso3_cambio_escena.txt` = 3981–8826; `log_paso3_firingrange_vuelta.txt` = 8827–8864; `log_paso3_demofacility.txt` = 8865–8968 (`notas_paso2.txt` l. 37, `notas_paso3.txt` l. 82).
> Informe **solo texto**: no incluye assets, imágenes ni capturas de NeoFPS. No se modificó ningún archivo del motor, de NeoFPS ni del proyecto importado. No se ejecutó `ffmpeg`. No se instaló `libfuse2`.
> No existía un informe parcial previo en `evidencias/`; este archivo se redacta completo a partir de las evidencias.

## Entorno

- Sistema operativo: Debian GNU/Linux 13 (trixie), `DEBIAN_VERSION_FULL=13.8`; kernel `Linux grok-bot-vm-593295172 6.12.115+ #1 SMP PREEMPT_DYNAMIC Thu Dec  3 10:58:39 UTC 2026 x86_64` (`00_entorno.txt` l. 8–23).
- CPU / RAM: Intel(R) Xeon(R) Processor, 8 CPU / 15 GiB sin swap (`00_entorno.txt` l. 25–33).
- GPU: **sin GPU física**. Render por software con `llvmpipe (LLVM 19.1.7, 256 bits)`, `deviceType = PHYSICAL_DEVICE_TYPE_CPU`, Mesa 25.0.7-2+deb13u1, Vulkan 1.4.309 (`00_entorno.txt` l. 40–96). El motor registra `GPU seleccionada: 'llvmpipe (LLVM 19.1.7, 256 bits)' | Tipo: CPU` (`log_paso1b_hub_stdout.txt` l. 10).
- **Nota honesta sobre rendimiento:** todos los tiempos de dibujado, los valores en ms de la pestaña Escena y la lentitud de la interfaz se midieron con renderizado por software (llvmpipe). No representan el rendimiento en una GPU real.
- Dependencias: .NET SDK 8.0.428 (runtime 8.0.34), zenity 4.1.90, `fusermount3` 3.14.0, `/dev/fuse`, `libfuse3.so.3`; `libfuse.so.2` **no** instalado (`00_entorno.txt` l. 98–154 y l. 261–267).
- Release: **v0.10.25.127-beta**, `target_commitish` y tag `b3f4a76b0c5e0c40bec41864c58139a16a9dab62`, publicada 2026-12-23 18:42:05 VET (`00_release.json`; `00_entorno.txt` l. 156–212).
- SHA-256 verificados contra `checksums.txt`: AppImage `f2182d650ab8bca7b2fe625749644d9a7beace625539ce38905578cb6c27fcf9` (OK); lanzador zip `c2ef8c8a128501e3f37c3a88eb621ed79bc1fb96d975501073accb8f45bc248f`; motor zip `2667f632b5c31470df2e54d9a681ff1c3ecca5d82fa01800359687c22abe8169`; NeoFPS `NeoFPS_v1.1.33_real.unitypackage` 397,247,653 bytes, `664670c3e5379abd1d5fec79c12a5834d195cfb2733133e69ead5a0d1d6a8157` (OK) (`00_entorno.txt` l. 214–231; `sha256sum` de `downloads/`).
- Carpeta limpia: `/workspace/glassenginer-qa-127/` con `home_limpio/` y `proyecto_neofps/` vacíos al inicio y ningún proceso GlassEnginer en ejecución (`00_entorno.txt` l. 233–259).
- Fecha y hora: martes 29 dic 2026, de 11:08:32 VET (entorno) a 11:34:34 VET (fin del paso 3).

## Resumen (5 líneas máximo)

- Instalación: el AppImage no arranca (`libfuse.so.2`); antes del cambio de Rayo el Hub del lanzador zip solo ofrecía v0.10.25.153-beta. Tras el desbloqueo, el Hub instaló la .127 en ≤ 4.5 s y creó `PruebaNeoFPS_127`, cuyo `project.glass` declara `"engine": "0.10.18.1-beta"`.
- Importación de NeoFPS completa en ~3 min 19 s: 1537 convertidos, 576 no convertidos, 0 rechazados; FiringRange con 9 atlas de lightmaps y sombras.
- Primer Play de FiringRange: `NullReferenceException` en `FpsSoloCharacter`/`BaseCharacter.SetFirstPerson`, vista Juego en "No cameras rendering", sin HUD, sin arma y sin respuesta a teclado ni ratón.
- Stop vuelve a Edit en los cuatro casos (15.321 s, 13.445 s, 18.989 s, 9.766 s); el cambio de escena y la vuelta funcionan sin congelarse; `blink target` = 0 en todos los Play.
- DemoFacility carga y entra en Play sin crash, pero desde una cámara elevada, sin HUD FPS, sin arma y sin respuesta al input. **Puerta: 5/12 (41.7 %) — FALLA.**

## Paso a paso

### 1. Instalación y arranque

**Intento previo (11:09–11:17 VET), antes del desbloqueo de Rayo:**

- 11:09:17 VET: AppImage lanzado directamente. Salida literal (`log_paso1_stdout.txt` l. 1):
  ```
  dlopen(): error loading libfuse.so.2
  ```
  No arrancó; `01_launcher_no_inicia.png` muestra solo el escritorio (`notas_paso1.txt` l. 1–9). No se instaló `libfuse2`.
- 11:10:02 VET: lanzado `glass_hub` del lanzador zip oficial de Linux con home limpio; el Hub arrancó a las 11:10:07 VET (`notas_paso1.txt` l. 10–11; `02_hub_iniciado.png`).
- Versión del Hub: `notas_paso1.txt` l. 11 y l. 13 anotan "Hub v5.3.2", pero la propia nota de las 11:11:25 VET corrige: "Hub currently displays GlassEnginer Hub v0.3.2 (previous note recorded v5.3.2)" (`notas_paso1.txt` l. 14). Las capturas `03_hub_ofrece_otra_version.png`, `04_hub_instalaciones.png`, `10_hub_iniciado.png` y `12_motor_instalado.png` muestran en pantalla **`Hub v0.3.2`**. Se toma como versión visible `Hub v0.3.2`; la anotación "v5.3.2" no coincide con las capturas.
- El Hub solo ofrecía otra versión: `Hay una versión nueva del motor: v0.10.25.153-beta (aún no hay motor instalado).` y el botón `Descargar e instalar v0.10.25.153-beta` (`03_hub_ofrece_otra_version.png`, `04_hub_instalaciones.png`; `notas_paso1.txt` l. 12–13). No se encontró opción para añadir un motor local o instalar desde archivo/zip (`notas_paso1.txt` l. 15). No se instaló la .153.
- Motor .127 del zip oficial extraído sin cambios en `motor_127/` y lanzado directamente: `glass_app --help` devolvió `Este ejecutable es el motor de GlassEnginer: necesita un proyecto (--project <ruta>), una escena (--scene <ruta>) o un ejemplo (--sample <clave>). Para gestionar proyectos abre el Hub (GlassHub).` (`log_paso1_help.txt` l. 2). Con `--project`: `--project: la carpeta /workspace/glassenginer-qa-127/proyecto_neofps/PruebaNeoFPS_127 no contiene project.glass; no es un proyecto de GlassEnginer.` (`log_paso1_editor_stdout.txt` l. 2). Abierto con `--scene`, el menú File no tiene opción para crear proyecto (`05_editor_directo_sin_crear_proyecto.png`; `notas_paso1.txt` l. 20).
- 11:12:37 VET: Help > About GlassEngine Beta, sin diálogo visible (`notas_paso1.txt` l. 21).
- 11:17:52 VET: logs del intento copiados a `intento_previo/`, procesos cerrados, home anterior renombrado a `home_intento_previo` y `home_limpio` nuevo (`notas_paso1.txt` l. 30).

**Pasada limpia (desde 11:18 VET), después del desbloqueo:**

- 11:18:00 VET: Hub `v0.3.2`, "Sin motor instalado", "Modo local (sin conexión)" (`10_hub_iniciado.png`).
- 11:18:08 VET: el Hub ofrece `Hay una versión nueva del motor: v0.10.25.127-beta (aún no hay motor instalado).` (`11_hub_ofrece_127.png`; `notas_paso1.txt` l. 32).
- Instalación por el Hub: clic antes de 11:18:09.230 VET; archivos del motor extraídos entre 11:18:10.552 y 11:18:10.884 VET; estado instalado observado a las 11:18:13.744 VET → **≤ 4.5 s**. Pantalla: `Motor v0.10.25.127-beta instalado y en uso.` (`12_motor_instalado.png`; `notas_paso1.txt` l. 33). `engines.json`: `"en_uso": "0.10.25.127-beta"`.
- Proyecto `PruebaNeoFPS_127` creado con la plantilla por defecto Plataformas 3D; el editor se abrió solo. Log del Hub: `Plantilla Platformer3D pendiente de portar al Hub: se crea la escena vacía` (`log_paso1b_hub_stdout.txt` l. 19) y `Proyecto 'PruebaNeoFPS_127' creado en disco: "/workspace/glassenginer-qa-127/proyecto_neofps/PruebaNeoFPS_127"` (l. 20).
- La lista de proyectos del Hub siguió mostrando `Todavía no hay proyectos en este equipo.` (`13_proyecto_creado.png`; `notas_paso1.txt` l. 34), aunque `launcher.json` del home limpio contiene `"name": "PruebaNeoFPS_127"`.
- `project.glass` (166 bytes, escrito 11:18:31 VET):
  ```
  {
    "name": "PruebaNeoFPS_127",
    "version": "1.0.0",
    "engine": "0.10.18.1-beta",
    "template": "Platformer3D",
    "scene": "Assets/Scenes/SampleScene.scene.json"
  }
  ```
  Declara `0.10.18.1-beta`; el motor instalado y en uso es `0.10.25.127-beta` (`engines.json`; log `Lock de sesion del motor gestionado v0.10.25.127-beta tomado.`, `glass.log` l. 602).
- 11:18:48 VET: título del editor `PruebaNeoFPS_127 - GlassEnginer`; Help > About GlassEngine Beta **sin diálogo visible** (`14_editor_about_sin_dialogo.png`; `notas_paso1.txt` l. 35).

### 2. Importación de NeoFPS

- Diálogo de archivos: el portal XDG falló y se usó el diálogo nativo. Error literal (`log_paso1b_editor_glass.txt` l. 907; también `log_paso1b_hub_stdout.txt` l. 350):
  ```
  [2026-12-29T15:19:01.731Z ERROR rfd::backend::xdg_desktop_portal] Failed to pick file: ZBus Error: Failed to connect to address `unix:path=/workspace/glassenginer-qa-127/home_limpio/runtime/bus`: No such file or directory (os error 2)
  ```
  Es el único `ERROR` del paso 1b (`notas_paso1.txt` l. 41–42; `20_consola_final.png`).
- Paquete seleccionado a las 11:20:04 VET (`15_seleccion_neofps.png`). La carpeta `Assets/NeoFPS` se creó a las **11:20:15.799 VET** (hora de nacimiento del directorio, `stat`) y su última modificación es de las 11:23:34.758 VET.
- Durante la importación la interfaz del editor no se redibujaba mientras se seguían escribiendo archivos (`16_importacion_en_curso.png`, 11:21:26 VET; `notas_paso1.txt` l. 37).
- Fin registrado a las 11:23:35.028 VET (`glass.log` l. 1071):
  ```
  [2026-12-29T15:23:35.028Z INFO glass_editor::panels::project] Proyecto: Paquete importado: 1537 convertidos · 637 copiados · 7603 con avisos · 576 no convertidos · 0 rechazados · 2 omitidos por colisión
  ```
- **Tiempo de importación:** de 11:20:15.799 VET (creación de `Assets/NeoFPS`) a 11:23:35.028 VET (línea de fin) = **199.229 s ≈ 3 min 19 s**.
- `Assets/.glass/informe_importacion.txt`: 1537 `[CONVERTIDO]`, 637 `[COPIADO]`, 7603 `[CONVERTIDO CON AVISOS]`, 576 `[NO CONVERTIDO]`, 2 `[OMITIDO POR COLISIÓN]`; 25 escenas `.unity` convertidas con avisos. El diálogo muestra `Escenas convertidas (25)` (`17_informe_importacion.png`).
- Scripts: `Scripts del proyecto compilados: 1003 archivos .cs en 8.8 s` (`glass.log` l. 2227); `1571 tipos cargables (referencia GlassEngine.Core v0.10.25.127; fachada cargada v0.10.25.127 ...` (`glass.log` l. 2228).
- Sin diálogo de error ni Error Pause (`notas_paso1.txt` l. 38). Paso 1b: 0 líneas `NullReferenceException`, 0 `blink target`, 1 `ERROR` (`notas_paso1.txt` l. 42).

### 3. Apertura de escenas

- Primero se abrió por error `FeatureDemo_FloatingOrigin` (1 atlas, 1 entidad; `glass.log` l. 2196 y l. 2236) (`notas_paso1.txt` l. 39).
- `FeatureDemo_FiringRange` activa a las 11:24:09.679 VET, 1879 entidades (`glass.log` l. 2257). `Lightmaps importados: 9 atlas (1024x1024), 946 entidades` (`glass.log` l. 2297). Sombras: sí (`18_firingrange_edit.png`; `notas_paso1.txt` l. 39).
- Vista Juego en Edit: `New Text` visible sobre la mira central; solapes en el HUD inferior izquierdo (menú, salud, notificaciones); HUD inferior recortado; valores visibles 100, 100/100, 300, 3000, `Full Auto`, `Heat`, `Overheated!` (`19_firingrange_hud_edit.png`; `notas_paso1.txt` l. 40).
- Aviso de modelo: `Modelo no encontrado: 'unity_cube' (entidad 'Barrier (4)'): se dibuja el cubo de respaldo en magenta.` (`glass.log` l. 2300).

### 4. Play — FiringRange, primer Play tras importar (Play 1)

- Play a las 11:25:11.179 VET (`glass.log` l. 2320). Justo después de pulsar Play, la imagen anterior de Edit siguió en pantalla varios segundos (`21_play1_inicial.png`, 11:25:15 VET, muestra todavía el HUD de Edit) (`notas_paso2.txt` l. 45).
- Primer `NullReferenceException`, literal (`log_paso2_play1.txt` l. 687–691):
  ```
  [2026-12-29T15:25:14.051Z ERROR glass_scripting::script] [C#] [NeoFPS.SinglePlayer.FpsSoloCharacter] excepción en Awake: NullReferenceException: Object reference not set to an instance of an object.
     at NeoFPS.BaseCharacter.SetFirstPerson(Boolean firstPerson)
     at NeoFPS.BaseCharacter.Awake()
     at System.RuntimeMethodHandle.InvokeMethod(Object target, Void** arguments, Signature sig, Boolean isConstructor)
     at System.Reflection.MethodBaseInvoker.InvokeWithNoArgs(Object obj, BindingFlags invokeAttr)
  ```
- Siguiente, literal (`log_paso2_play1.txt` l. 692–696):
  ```
  [2026-12-29T15:25:14.052Z ERROR glass_scripting::script] [C#] [NeoCC.NeoCharacterController] excepción en Awake: NullReferenceException: Object reference not set to an instance of an object.
     at NeoCC.NeoCharacterController.Initialise()
     at NeoCC.NeoCharacterController.Awake()
  ```
- Conteo Play 1 (incluye su Stop): **51 líneas** con `NullReferenceException` = 22 líneas directas + 29 resúmenes de repetición que suman 867 repeticiones → **889** en total; además 1 `Error en UnityEvent: Object reference not set to an instance of an object.` (l. 774) sin el literal `NullReferenceException`; 62 `ERROR` (`notas_paso2.txt` l. 38; recuento repetido sobre `log_paso2_play1.txt`).
- Otros errores del Play 1: `Player character HUD items require a component that implements IPlayerCharacterWatcher in the parent heirarchy` (4 líneas, l. 734–737); `Multiple SceneSaveInfo objects detected. ...` (l. 738); `Attempting to set multiple scene pool handlers. Only one scene pool handler should exist in the main scene` (l. 740); `Guided projectile does not have a drive system component attached.` (l. 697).
- Vista Juego: `No cameras rendering` / `There are no cameras rendering to this display` (`23_play1_no_cameras.png`). Salud: no; munición: no; arma con manos: no; mira: no (`notas_paso2.txt` l. 45).
- Input sin clic: `W` no (`22_play1_w_sin_click.png`, `24_play1_w_sin_click_reintento.png`); ratón no (`23_play1_no_cameras.png`). Tras hacer clic en la vista Juego: `W` y ratón siguen sin efecto (`25_play1_despues_click.png`, `26_play1_w.png`, `34_play1_mouse_despues_click.png`).
- Movimiento: `W` no, `A` no, `S` no, `D` no, ratón no, `Space` (salto) no, `Shift+W` (correr) no, `Ctrl` (agacharse) no, `C` (agacharse) no; sin cambio visible (`26`–`34`; `notas_paso2.txt` l. 47). Un movimiento oculto no pudo verificarse porque no se renderizaba ninguna cámara.
- ADS (botón derecho mantenido y soltado): sin cambio (`35_play1_ads_held.png`, `36_play1_ads_released.png`).
- Disparo (botón izquierdo) y `R`: sin contador de munición visible; bajada de munición y recarga no observables (`37_play1_fire.png`, `38_play1_after_fire.png`, `39_play1_reload.png`).
- Cursor: no capturado; siguió visible y pudo salir de la vista Juego. `Esc`: sin cambio visible, el cursor ya estaba libre (`34`, `41_play1_escape.png`).
- `blink target`: **0** líneas.
- Rendimiento: no hay contador de FPS en la vista Juego ni lecturas de FPS en los logs. La pestaña Escena mostró **481.69 ms** y **490.74 ms** (tiempos de la pestaña Escena, no FPS) (`40_play1_escena_tiempo.png`; `notas_paso2.txt` l. 50).
- Stop 1 pulsado a las 11:26:24.386 VET; vista Edit restaurada tras **15.321 s**. Log (`log_paso2_play1.txt` l. 861): `Stop: escena restaurada a su estado previo a Play (1903 entidades) en 11574.0 ms (destroy 10898.4 ms, física 8.6 ms).`
- Tras Stop 1, pestaña Juego (`42_play1_despues_stop.png`): `New Text` sí; solapes sí; HUD inferior recortado; salud 100, munición **300/3000**, `Autoaim`, `Object Name`, `Overheated!`; falta la mira central (`notas_paso2.txt` l. 53).
- Autoguardado del editor tras el primer Stop: `Autoguardado de la escena en .../FeatureDemo_FiringRange.scene.json` (`glass.log` l. 3183).

### 5. Play — FiringRange, segundo Play (Play 2)

- Play a las 11:26:50.900 VET (`log_paso2_play2.txt` l. 1). La escena se renderiza; arma con manos y brazo visibles, **sobredimensionada** y con tono amarillento; fogonazo amarillo visible durante todo el Play; `New Text` visible; `Full Auto` abajo a la derecha se solapa con el arma; salud no, munición no, mira no (`43_play2_inicial.png`–`47_play2_mouse_despues_click.png`; `notas_paso2.txt` l. 54).
- `W` y ratón antes y después de hacer clic: sin movimiento ni giro visible de cámara; la mano/brazo se desplazó ligeramente al inicio. Cursor no capturado (`notas_paso2.txt` l. 54).
- `NullReferenceException`: 2 líneas (`log_paso2_play2.txt` l. 69 `[NeoFPS.AI.HudHitDamageCounters] excepción en Start` y l. 778–779, corrutina `NeoFPS.SoloPlayerCharacterEventWatcher+<Start>d__3`); además `Error en UnityEvent` (l. 67) y `Attempting to set multiple scene pool handlers...` (l. 65). 761 `WARN`, en su mayoría `Entidad N referencia a un padre inexistente; se trata como raíz.` (757 líneas).
- `blink target`: 0.
- Aviso: `Modelo no encontrado: 'quad' (entidad 'Reticule'): se dibuja el cubo de respaldo en magenta.` (`log_paso2_play2.txt` l. 787).
- Stop 2 a las 11:27:21.905 VET; Edit restaurado tras **13.445 s**. Log (`log_paso2_play2.txt` l. 795): `Stop: escena restaurada a su estado previo a Play (1903 entidades) en 11102.1 ms (destroy 10582.1 ms, física 8.0 ms).` (`notas_paso2.txt` l. 55 anota "física 8.6 ms"; el log dice `física 8.0 ms`; se toma el log).
- Tras Stop 2 (`48_play2_despues_stop.png`, `49_final_edit.png`): falta la mayor parte del HUD; `New Text` no; mira central no; salud y munición no; el texto restante del menú inferior izquierdo sigue solapado.

### 6. Cambio de escena y vuelta

- Dos primeros intentos de abrir `FeatureDemo_MinimalCharacter` (11:29 y 11:29:45 VET) no abrieron la escena; en uno se usaron coordenadas sin escalar. No se cuentan como tiempo de cambio (`notas_paso3.txt` l. 4–11).
- Apareció el diálogo `Cambios sin guardar` (`53_dialogo_cambios_sin_guardar.png`); se eligió `No guardar` (`notas_paso3.txt` l. 12–15).
- Ida a `FeatureDemo_MinimalCharacter`: escena activa **1.404 s** tras el clic (`glass.log` l. 3983: `SceneManager: escena 'FeatureDemo_MinimalCharacter' activa (982 entidades, ...)`); cambio visible a los **2.146 s** (`54_minimalcharacter_cargado.png`; `notas_paso3.txt` l. 16–17). Lightmaps: 8 atlas, 918 entidades (`glass.log` l. 3986).
- Vuelta a `FeatureDemo_FiringRange`: escena activa **1.250 s** tras el clic (`glass.log` l. 8803: `SceneManager: escena 'FeatureDemo_FiringRange' activa (1903 entidades, ...)`); cambio visible a los **4.746 s** (`57_firingrange_vuelta.png`; `notas_paso3.txt` l. 25–26). Sin congelación.
- La vuelta generó **4803** líneas `WARN` de override huérfano, por ejemplo (`glass.log` l. 3999): `[Prefabs] #4 (Assets/NeoFPS/Samples/SinglePlayer/Scenes/FeatureDemos/FiringRange/FiringRange_HudAndMenuCanvas.prefab.json): override huérfano en local 5 (name): no aplicado`. `log_paso3_cambio_escena.txt`: 4807 `WARN`, 0 `ERROR`, 0 `NullReferenceException`.
- Tras la vuelta, en Edit, la vista Juego no muestra HUD (`58_firingrange_vuelta_edit.png`).

### 7. Play — FiringRange tras la vuelta (Play 3)

- Play a las 11:31:11.799 VET (`log_paso3_firingrange_vuelta.txt` l. 1). Al inicio la vista Juego muestra la escena sin arma ni HUD (`59_firingrange_play_inicial.png`, `60_firingrange_play.png`); después aparece el arma sobredimensionada con la mano (`63_firingrange_despues_click.png`, `65_firingrange_mouse_despues_click.png`). Salud no, munición no (`notas_paso3.txt` l. 47).
- `W` y ratón antes y después de hacer clic: sin movimiento visible de cámara (`61`, `62`, `64`, `65`).
- Errores literales: `Coroutine couldn't be started because the game object 'NeoFpsManagers' is inactive!` (l. 8); `Player character HUD items require a component that implements IPlayerCharacterWatcher in the parent heirarchy` (l. 13); `Attempting to set multiple scene pool handlers. ...` (l. 15); `[NeoFPS.MinimalDemoCharacter] excepción en Update: NullReferenceException: ...` (l. 18); `[NeoFPS.InputGame] excepción en Update: NullReferenceException: ...` (l. 23). `NullReferenceException`: 10 líneas (2 directas + 8 resúmenes con 43 repeticiones = 45). `blink target`: 0.
- Stop a las 11:31:48.609 VET; barra de Edit restaurada tras **18.989 s**. Log (l. 38): `Stop: escena restaurada a su estado previo a Play (6706 entidades) en 15699.6 ms (destroy 15210.2 ms, física 12.1 ms).` La escena se abrió con 1903 entidades y el Stop restauró 6706. Tras Stop, sin HUD (`66_firingrange_despues_stop.png`).

### 8. DemoFacility

- Apertura: `DemoFacility_Scene` activa **2.336 s** tras el clic (`glass.log` l. 8874, 2566 entidades); cambio visible a los **11.406 s** (`68_demofacility_abierto.png`; `notas_paso3.txt` l. 51–52). `Lightmaps importados: 57 atlas (1024x1024), 661 entidades` (`glass.log` l. 8912).
- Edit, pestaña Juego (`69_demofacility_hud_edit.png`): vista elevada del interior; `New Text` no; solapes sí (menú inferior izquierdo, salud, notificaciones); HUD inferior recortado; salud 100, 100/100; munición 300, 3000 (`notas_paso3.txt` l. 56).
- Play a las 11:32:44.217 VET (`glass.log` l. 8940). El arranque de Play fue lento (`70_demofacility_play_inicial.png`, `71_demofacility_play_espera.png`). Entró en Play sin cuelgue permanente y sin crash.
- En Play la vista Juego muestra la misma vista elevada de la escena; HUD en primera persona no; arma y manos no; `W` y ratón antes y después de hacer clic sin cambio visible (`72`–`77`; `notas_paso3.txt` l. 81).
- Errores literales (`log_paso3_demofacility.txt`):
  ```
  l. 84 [2026-12-29T15:32:49.792Z ERROR glass_scripting::script] [C#] Coroutine couldn't be started because the game object 'NeoFpsManagers' is inactive!
  l. 86 [2026-12-29T15:32:59.514Z ERROR glass_scripting::script] [C#] Multiple SceneSaveInfo objects detected. This isn't allowed. If you want to use multiple scenes together you should use one SceneSaveInfo and multiple AdditiveSceneSaveInfo.
  l. 89 [2026-12-29T15:33:01.542Z ERROR glass_scripting::script] [C#] Attempting to set multiple scene pool handlers. Only one scene pool handler should exist in the main scene
  l. 93 [2026-12-29T15:33:10.643Z ERROR glass_scripting::script] [C#] [NeoFPS.InputGame] System.NullReferenceException en Update repetida 4 veces en los últimos 84.6 s
  ```
  `NullReferenceException`: 9 líneas, todas resúmenes de repetición, 70 repeticiones; 12 `ERROR`. No aparece en este tramo el literal `IPlayerCharacterWatcher`. `blink target`: 0.
- Rendimiento: sin contador de FPS. Pestaña Escena durante Play: **691.27 ms** y **696.94 ms** (tiempos de la pestaña Escena, no FPS) (`78_demofacility_escena_ms.png`, `79_demofacility_escena_ms2.png`).
- Stop a las 11:34:11.883 VET; barra de Edit restaurada tras **9.766 s**. Log (l. 103): `Stop: escena restaurada a su estado previo a Play (9609 entidades) en 7512.2 ms (destroy 4242.4 ms, física 107.5 ms).`
- Tras Stop, pestaña Juego (`81_demofacility_despues_stop.png`, `82_demofacility_hud_despues_stop.png`): HUD restaurado; `New Text` no; solapes sí; parte inferior recortada.
- Aviso: `Modelo no encontrado: 'unity_plane' (entidad 'Plane'): se dibuja el cubo de respaldo en magenta.` (`glass.log` l. 8916).

## Comprobaciones pedidas (sí/no con evidencia)

| Área | Comprobación | Resultado | Evidencia |
|---|---|---|---|
| Movimiento | WASD | **No** | Play 1: sin cambio visible con W/A/S/D (`26`–`29`); Play 2 y Play 3: sin movimiento visible (`44`–`46`, `61`, `64`) |
| Movimiento | Ratón (mirar) | **No** | `23`, `34`, `45`, `47`, `62`, `65` |
| Movimiento | Salto (Space) | **No** | `30_play1_space.png` |
| Movimiento | Correr (Shift+W) | **No** | `31_play1_shift_w.png` |
| Movimiento | Agacharse (Ctrl / C) | **No** | `32_play1_ctrl.png`, `33_play1_c.png` |
| Rendimiento | FPS FiringRange | **No medible**: sin contador de FPS | Pestaña Escena 481.69 ms y 490.74 ms (`40`), no son FPS |
| Rendimiento | FPS DemoFacility | **No medible**: sin contador de FPS | Pestaña Escena 691.27 ms y 696.94 ms (`78`, `79`), no son FPS |
| Rendimiento | Tiempo de importación | 199.229 s (~3 min 19 s) | `Assets/NeoFPS` creado 11:20:15.799 VET; `glass.log` l. 1071 |
| Rendimiento | Stop cronometrado | 15.321 s / 13.445 s / 18.989 s (FiringRange); 9.766 s (DemoFacility) | `notas_paso2.txt` l. 24, 33; `notas_paso3.txt` l. 45, 75 |
| Rendimiento | Cambio de escena e ida y vuelta | Ida 2.146 s visible (1.404 s activa); vuelta 4.746 s visible (1.250 s activa) | `notas_paso3.txt` l. 16–17, 25–26 |
| Gráficos | HUD salud/munición en Play | **No** en ningún Play de FiringRange | `23`, `43`, `60`, `63` |
| Gráficos | Arma con manos | **No** en el primer Play; sí (sobredimensionada) en Play 2 y Play 3 | `23`; `43`; `63`, `65` |
| Gráficos | Lightmaps | FiringRange 9 atlas (1024x1024), 946 entidades; DemoFacility 57 atlas, 661 entidades; MinimalCharacter 8 atlas, 918 entidades | `glass.log` l. 2297, 8912, 3986 |
| Gráficos | Sombras | **Sí** en FiringRange Edit | `18_firingrange_edit.png`; `notas_paso1.txt` l. 39–40 |
| Gráficos | HUD en Edit (FiringRange) | `New Text` sí, solapes sí, recorte inferior | `19_firingrange_hud_edit.png` |
| Gráficos | HUD en Play (FiringRange, primer Play) | Sin HUD; "No cameras rendering" | `23_play1_no_cameras.png` |
| Gráficos | HUD tras Stop (pestaña Juego) | Tras Stop 1: `New Text`, solapes, 300/3000; tras Stop 2 y Stop 3: HUD ausente | `42`, `48`, `49`, `66` |
| Mecánicas | Input sin clic | **No** | `22`, `23`, `24` |
| Mecánicas | ADS | **No** | `35`, `36` |
| Mecánicas | Disparo baja contador | **No observable**: sin contador | `37`, `38` |
| Mecánicas | R recarga | **No observable**: sin contador | `39_play1_reload.png` |
| Mecánicas | blink en el primer Play | **0** líneas `blink target` | `log_paso2_play1.txt` |
| Mecánicas | NRE | **889** en el primer Play (51 líneas) | `log_paso2_play1.txt` l. 687 |
| Escenas | FiringRange | Abre en Edit; Play sin HUD ni control | secciones 3–7 |
| Escenas | DemoFacility | Carga y entra en Play sin crash; no jugable como FPS | sección 8 |

## Puerta fija de 12 puntos

Reglas aplicadas: cada punto se juzga en **FiringRange** como escena de la puerta y, cuando corresponde a Play, en el **primer Play tras importar**. "El silencio nunca es un sí": lo no verificado, lo parcial o lo que solo se cumple en un Play posterior cuenta como **NO**. Porcentaje = puntos sí / 12, con un decimal. Veredicto: PASA solo con 12/12; FALLA si falla algún punto central de FPS (3–8); en otro caso PARCIAL.

| # | Punto | Criterio aplicado | Sí/No | Evidencia |
|---|---|---|---|---|
| 1 | Importación | Motor .127 instalado, proyecto nuevo creado y NeoFPS importado desde cero sin rechazo del paquete | **Sí** | Hub instaló .127 en ≤ 4.5 s (`12`); `Paquete importado: 1537 convertidos · 637 copiados · 7603 con avisos · 576 no convertidos · 0 rechazados · 2 omitidos por colisión` (`glass.log` l. 1071). Observaciones que no anulan el punto: AppImage no arranca; `project.glass` declara `0.10.18.1-beta` |
| 2 | Lightmaps | FiringRange con lightmaps importados y sombras visibles | **Sí** | `Lightmaps importados: 9 atlas (1024x1024), 946 entidades` (`glass.log` l. 2297); sombras sí (`18`) |
| 3 | HUD | Salud y munición visibles en el primer Play de FiringRange | **No** | Primer Play: "No cameras rendering", sin HUD (`23`) |
| 4 | Arma/manos | Arma con manos visible en el primer Play de FiringRange | **No** | Primer Play sin arma (`23`). El arma aparece sobredimensionada solo en Play 2 (`43`) y Play 3 (`63`), que no cuentan |
| 5 | Input sin clic | `W` y ratón responden sin clic previo en el primer Play | **No** | `22`, `23`, `24`; tampoco tras clic (`25`, `26`, `34`) |
| 6 | ADS | Botón derecho apunta con la mira en el primer Play | **No** | Sin cambio (`35`, `36`) |
| 7 | Disparo + R | Disparar baja el contador de munición y `R` recarga, en el primer Play | **No** | Sin contador visible; no observable (`37`, `38`, `39`) |
| 8 | 0 NRE | Cero `NullReferenceException` en el primer Play de FiringRange | **No** | 51 líneas / 889 NRE; primero en `FpsSoloCharacter` → `BaseCharacter.SetFirstPerson` (`log_paso2_play1.txt` l. 687) |
| 9 | 0 blink | Cero `blink target` en el primer Play tras importar | **Sí** | 0 líneas `blink target` en `log_paso2_play1.txt` (y en todos los demás tramos) |
| 10 | Stop | Stop vuelve a Edit sin cuelgue; tiempos medidos | **Sí** | 15.321 s (motor 11574.0 ms), 13.445 s (11102.1 ms), 18.989 s (15699.6 ms, 6706 entidades restauradas frente a 1903 al abrir); DemoFacility 9.766 s (7512.2 ms). Lento, pero siempre volvió |
| 11 | DemoFacility | Carga y se juega como FPS sin crash ni cuelgue | **No** | Carga (57 atlas) y entra en Play sin crash ni cuelgue, pero desde cámara elevada, sin HUD FPS, sin arma y sin respuesta a `W`/ratón (`72`–`77`). Parcial → NO |
| 12 | Cambio de escena | Cambiar de escena y volver sin congelarse | **Sí** | FiringRange → MinimalCharacter 2.146 s visible; vuelta 4.746 s visible (`54`, `57`); 4803 WARN de override huérfano |

**Resultado: 5/12 = 41.7 %.** Puntos sí: 1, 2, 9, 10, 12. Puntos no: 3, 4, 5, 6, 7, 8, 11.

**Veredicto: FALLA**, porque fallan los puntos centrales de FPS 3, 4, 5, 6, 7 y 8.

## Fallos encontrados

### Crítico

- Primer Play de FiringRange: `[NeoFPS.SinglePlayer.FpsSoloCharacter] excepción en Awake: NullReferenceException: Object reference not set to an instance of an object.` / `at NeoFPS.BaseCharacter.SetFirstPerson(Boolean firstPerson)` (`log_paso2_play1.txt` l. 687–688). La vista Juego muestra `No cameras rendering` (`23`).
- Primer Play de FiringRange: 51 líneas con `NullReferenceException` (22 directas + 29 resúmenes con 867 repeticiones = 889) y 62 `ERROR` (`log_paso2_play1.txt`).
- Primer Play de FiringRange: sin HUD de salud ni munición, sin arma, sin respuesta a `W`, `A`, `S`, `D`, ratón, `Space`, `Shift+W`, `Ctrl`, `C`, botón derecho, botón izquierdo ni `R` (`22`–`39`).
- DemoFacility en Play: vista elevada, sin HUD en primera persona, sin arma ni manos, sin cambio visible con `W` ni ratón (`72`–`77`).

### Alto

- AppImage de la .127: `dlopen(): error loading libfuse.so.2` (`log_paso1_stdout.txt` l. 1; `01_launcher_no_inicia.png`).
- Antes del desbloqueo, el Hub del lanzador zip (`Hub v0.3.2` en pantalla) solo ofrecía `v0.10.25.153-beta` y no mostraba opción de motor local (`03`, `04`; `notas_paso1.txt` l. 12–15).
- `glass_app --project` directo no crea proyectos: `--project: la carpeta ... no contiene project.glass; no es un proyecto de GlassEnginer.` (`log_paso1_editor_stdout.txt` l. 2).
- `project.glass` declara `"engine": "0.10.18.1-beta"` frente al motor instalado `0.10.25.127-beta`.
- Cursor no capturado en Play; `Esc` sin cambio visible (`34`, `41`).
- Play 3 de FiringRange: `[NeoFPS.InputGame] excepción en Update: NullReferenceException` (`log_paso3_firingrange_vuelta.txt` l. 23) y `[NeoFPS.MinimalDemoCharacter] excepción en Update: NullReferenceException` (l. 18); 45 NRE contando repeticiones.
- DemoFacility en Play: `InputGame` NRE repetido (l. 93–99 de `log_paso3_demofacility.txt`), 70 repeticiones de NRE en total.
- Stop de FiringRange: 15.321 s, 13.445 s y 18.989 s hasta recuperar Edit. En el tercero el log restaura `6706 entidades` cuando la escena se abrió con `1903 entidades` (`glass.log` l. 8864). En DemoFacility el Stop restaura `9609 entidades` con la escena abierta con `2566 entidades` (`glass.log` l. 8874, l. 8967).

### Medio

- HUD en Edit de FiringRange: `New Text` sobre la mira, solapes y recorte inferior (`19`).
- HUD tras Stop 1: `New Text`, solapes, `300/3000`, `Autoaim`, `Object Name`, `Overheated!`, sin mira central (`42`).
- HUD tras Stop 2 y Stop 3: la mayor parte del HUD ausente (`48`, `49`, `66`).
- Play 2: arma sobredimensionada con tono amarillento, fogonazo amarillo fijo, `New Text` y `Full Auto` solapado con el arma (`43`).
- `Modelo no encontrado: 'quad' (entidad 'Reticule'): se dibuja el cubo de respaldo en magenta.` (`glass.log` l. 3970, l. 8855).
- `Coroutine couldn't be started because the game object 'NeoFpsManagers' is inactive!` (Play 3 y DemoFacility).
- `Attempting to set multiple scene pool handlers. Only one scene pool handler should exist in the main scene` (Play 1 l. 740, Play 2 l. 65, Play 3 l. 15, DemoFacility l. 89).
- `Multiple SceneSaveInfo objects detected. ...` (Play 1 l. 738; DemoFacility l. 86).
- `Player character HUD items require a component that implements IPlayerCharacterWatcher in the parent heirarchy` (Play 1 l. 734–737; Play 3 l. 13).
- 4803 `WARN` `override huérfano ... no aplicado` al volver a FiringRange (`glass.log` l. 3999 en adelante).
- 757 `WARN` `Entidad N referencia a un padre inexistente; se trata como raíz.` en Play 2 (`log_paso2_play2.txt`).
- La lista de proyectos del Hub mostró `Todavía no hay proyectos en este equipo.` tras crear el proyecto (`13`).
- `Plantilla Platformer3D pendiente de portar al Hub: se crea la escena vacía` (`log_paso1b_hub_stdout.txt` l. 19).

### Bajo

- Help > About GlassEngine Beta: sin diálogo visible (11:12:37 y 11:18:48 VET; `14`).
- Portal XDG: `Failed to pick file: ZBus Error: Failed to connect to address ...: No such file or directory (os error 2)` (`log_paso1b_editor_glass.txt` l. 907).
- `no se pudo abrir ".../Assets/NeoFpsBackground": No such file or directory (os error 2)` (`glass.log` l. 2250 y l. 2302; `log_paso1b_import_monitor.txt` l. 3 y 5).
- `Modelo no encontrado: 'unity_cube' (entidad 'Barrier (4)')...` (`glass.log` l. 2300) y `Modelo no encontrado: 'unity_plane' (entidad 'Plane')...` (`glass.log` l. 8916).
- 33 `WARN` `leak detected` de `gpu_allocator` en el log vivo.
- Editor sin redibujar durante la importación (`16`).
- Diálogo `Cambios sin guardar` al cambiar de escena tras el autoguardado (`53`).

## Fallos gráficos y de interfaz

### Borde de bruma amarilla
- Franja amarillenta visible en los bordes izquierdo, derecho e inferior de la vista Juego, en Edit y tras Stop de FiringRange (`19`, `42`, `58`, `60`, `66`; `notas_paso2.txt` l. 57) y en la pestaña Escena durante Play 1 (`40_play1_escena_tiempo.png`).

### Manchas blancas sobreexpuestas
- Manchas blancas brillantes sobre objetos del primer plano en la vista Escena de FiringRange (`18_firingrange_edit.png`, `40_play1_escena_tiempo.png`; `notas_paso1.txt` l. 39).

### HUD roto o solapado
- Edit FiringRange: `New Text` cian sobre la mira; textos del menú inferior izquierdo, salud y notificaciones solapados; borde inferior recortado (`19`).
- Tras Stop 1: mismo patrón, con `300/3000` (`42`). Tras Stop 2 y 3: HUD casi ausente (`48`, `49`, `66`).
- DemoFacility Edit y tras Stop: solapes y recorte inferior; sin `New Text` (`69`, `82`).

### Geometría, materiales y texturas
- Arma sobredimensionada y amarillenta en Play 2 y Play 3 (`43`, `63`, `65`).
- Fogonazo amarillo visible de forma continua en Play 2 (`43`–`47`).
- Retícula `Reticule` con modelo `quad` no encontrado; el log indica cubo de respaldo magenta (`glass.log` l. 3970).
- Z-fighting no identificado con claridad (`notas_paso2.txt` l. 57).

### UI del editor
- About sin diálogo visible (`14`).
- Editor sin redibujar durante la importación (`16`).
- Lista de proyectos del Hub vacía tras crear el proyecto (`13`).
- Sin contador de FPS; la pestaña Escena solo muestra ms (`40`, `78`, `79`).

## Lo que funcionó

- Tras el desbloqueo, el Hub ofreció e instaló `v0.10.25.127-beta` en ≤ 4.5 s (`11`, `12`).
- Proyecto nuevo `PruebaNeoFPS_127` creado desde el Hub (`13`).
- Importación de NeoFPS completa: 0 rechazados, 25 escenas, 1003 archivos .cs compilados (`17`; `glass.log` l. 1071, l. 2227).
- FiringRange y DemoFacility abren en Edit con lightmaps (9 y 57 atlas) y sombras (`18`, `68`).
- `blink target` = 0 en todos los Play.
- Los cuatro Stop volvieron a Edit sin cuelgue.
- Cambio de escena y vuelta sin congelación.
- DemoFacility entra y sale de Play sin crash.
- Play 2 y Play 3 de FiringRange renderizan la escena y muestran arma con manos (sobredimensionada).

## Veredicto

- Puerta fija: **5/12 (41.7 %)**.
- **FALLA**: fallan los puntos centrales 3 (HUD), 4 (arma/manos), 5 (input sin clic), 6 (ADS), 7 (disparo + R) y 8 (0 NRE), todos en el primer Play de FiringRange.
- ¿Jugable en limpio? **No.** El primer Play de FiringRange no muestra cámara, HUD ni arma y no responde al input; DemoFacility no se juega como FPS.
- consumo: N/A (Grok Bot / sin medidor de tokens por pasada)
