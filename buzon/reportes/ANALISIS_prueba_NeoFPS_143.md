# Análisis de prueba limpia — GlassEnginer v0.10.25.143-beta + NeoFPS v1.1.33

> Todas las horas de reloj de este informe están en **America/Caracas (VET, UTC-4)**. Las líneas de log llevan marca UTC (`...Z`) y se citan **literales**, sin convertir; su hora VET es la UTC menos 4 h.
> Fuentes: `00_entorno.txt`, `01a_appimage.log`, `downloads/checksums.txt`, los logs archivados `14a_glass_log_firingrange.log`, `14b_glass_log_cambio_escena_y_stop.log` y `14c_glass_log_minimal_and_demofacility.log`, `glass_crash.log`, `13c_demofacility_crash_stdout_stderr.log`, `15_watchdog_clean_exit.txt`, `video_02_eventos.txt`, `video_03_eventos.txt`, `video_04_eventos.txt`, `proyecto_neofps/PruebaNeoFPS_143/Assets/.glass/informe_importacion.txt`, `proyecto_neofps/PruebaNeoFPS_143/project.glass` y las capturas PNG de `evidencias/`. El log más completo archivado es `14c_glass_log_minimal_and_demofacility.log` (5,893 líneas, desde las 09:07:09 VET hasta el crash de DemoFacility a las 09:26:33 VET); `14a_` (5,016 líneas) y `14b_` (5,689 líneas) son prefijos byte a byte de `14c_`. La traza `Stack overflow.` del crash está en `13c_demofacility_crash_stdout_stderr.log`, no en `glass.log`. El cierre limpio final quedó en `home_limpio/GlassEnginer/glass.log` (8,030 líneas; última línea a las 09:26:54 VET).
> **Vídeos:** para este informe no se ejecutó `ffmpeg` ni se modificó ningún `.mp4`; solo se usaron `ffprobe` (lectura), `ls -la`/`stat` y `sha256sum`. Duraciones y tamaños: `video_01_arranque_e_importacion.mp4` **358.133333 s / 9,214,332 bytes**; `video_02_firingrange_play.mp4` **225.066667 s / 12,026,123 bytes**; `video_03_minimalcharacter_play.mp4` **111.800000 s / 7,090,303 bytes**; `video_04_cambio_escena_y_stop.mp4` **285.133333 s / 13,853,291 bytes**. Los cuatro son H.264 1920x1200 a 15 fps y se leen sin error.
> Inicio de cada grabación (`/tmp/rec143_{1,2,3,4}.start`): `video_01` 09:06:44 VET, `video_02` 09:13:45.541 VET, `video_04` 09:18:33.302 VET, `video_03` 09:24:09.629 VET. Los segundos de vídeo citados salen de los archivos `video_0*_eventos.txt` o de restar esa hora a la marca del log. No hay `video_01_eventos.txt` en `evidencias/`.
> No se modificó ningún archivo del motor, de NeoFPS ni del proyecto importado. Escritura de este paso: este informe.
> La guía adjunta de la pasada no pudo abrirse desde este paso (archivo privado del usuario). La estructura sigue la del informe de `.142`, que ya cubría las 30 comprobaciones del §2 y el orden del §9.

## Entorno

- Sistema operativo: Debian GNU/Linux 13 (trixie); kernel `Linux grok-bot-vm-593295172 6.12.115+ #1 SMP PREEMPT_DYNAMIC Thu Dec  3 10:58:39 UTC 2026 x86_64`.
- CPU / RAM / GPU: Intel(R) Xeon(R) Processor, 8 CPU(s), 1 hilo por núcleo / 15 GiB sin swap / sin GPU física; render por software lavapipe (`llvmpipe (LLVM 19.1.7, 256 bits)`), Vulkan 1.4.309. Pantalla `DISPLAY=:2`, 1920x1200.
- Dependencias presentes: .NET SDK 8.0.428 (runtime 8.0.34), zenity 4.1.90, `fusermount3` 3.14.0, `/dev/fuse`, solo `libfuse3.so.3`; `libfuse.so.2` **no** instalado (`00_entorno.txt`, Check #12).
- Release del motor: **v0.10.25.143-beta**. `GlassEnginer-Launcher-0.10.25.143-beta-linux-x64.AppImage` 10,463,736 bytes, SHA-256 `a8f6d1d02f10c4eb2827ea8e18ef09718c031bbe01906fb86a47965a824816dc` (coincide con `checksums.txt`, OK). En `downloads/` de esta pasada solo está ese AppImage; los zip de Linux y los artefactos de Windows figuran en `checksums.txt` pero no están descargados aquí.
- Tamaño del paquete NeoFPS recibido: `NeoFPS_v1.1.33_real.unitypackage` **397,247,653 bytes**, SHA-256 `664670c3e5379abd1d5fec79c12a5834d195cfb2733133e69ead5a0d1d6a8157` (idéntico al esperado y al original de `.142`).
- Fecha y hora de la prueba: lunes 28 dic 2026, de 09:05:52 VET (entorno) a 09:26:58 VET (cierre limpio del vigilante).
- Antes de empezar, a las 09:05 VET, seguían activos el Hub y el AppImage de `.142`; se les envió SIGTERM y terminaron en ~1 s (`00_entorno.txt`).
- Proyecto: `/workspace/glassenginer-qa-143/proyecto_neofps/PruebaNeoFPS_143`, creado a las 09:07:09 VET: `[2026-12-28T13:07:09Z INFO  glass_hub] Proyecto 'PruebaNeoFPS_143' creado en disco: "/workspace/glassenginer-qa-143/proyecto_neofps/PruebaNeoFPS_143"` (`01a_appimage.log` línea 20). `project.glass` guarda `"engine": "0.10.18.1-beta"`, no `0.10.25.143-beta`.

## Resumen (5 líneas máximo)

**Parcial.** La AppImage `.143` abre el Hub con solo FUSE3 y sin errores de libfuse; NeoFPS se importa en 217.5 s (`1537 convertidos · 637 copiados · 7649 con avisos · 553 no convertidos · 0 rechazados · 2 omitidos por colisión`) y los lightmaps cargan (FiringRange 9 atlas/946 entidades; DemoFacility 57 atlas/661 entidades; 0 ERROR de atlas).
Frente a `.142`: el cambio de escena ya no congela el editor (FiringRange → MinimalCharacter 106 ms; vuelta a FiringRange 357 ms; MinimalCharacter → DemoFacility 553 ms); los tres Stop de FiringRange de `video_04` terminan solos en **24435.7 ms**, **20971.3 ms** y **26612.2 ms** (el primero, el de `video_02`, en **54370.3 ms**); el Stop de MinimalCharacter baja a **92.0 ms**; al volver a FiringRange el Play muestra arma, manos y retícula.
Siguen bloqueando: el primer Play de FiringRange (`video_02`) no muestra HUD ni arma estable y, desde la captura de ADS hasta la de recarga, la vista de Juego no cambia (0 px distintos); DemoFacility muere en el primer Play a los **2.990 s** con `SIGABRT`.
Fallos gráficos que siguen: borde de bruma amarilla/cálida en FiringRange (Edit, Play y después de Stop) y en MinimalCharacter; manchas blancas sobreexpuestas en las dianas; HUD roto y solapado en la pestaña Juego tras el Stop de FiringRange y en la vista de DemoFacility.

## Paso a paso

### 1. Instalación y arranque

- Arranque: el log del Hub empieza a las 09:06:38 VET (`[2026-12-28T13:06:38Z INFO  glass_hub] Forzando backend X11/XWayland en Winit…`, `01a_appimage.log` línea 1). `01_primera_pantalla.png` (09:06:41 VET) muestra el Hub v0.3.2 con la lista de proyectos vacía. No hay en los archivos archivados una línea `startup_ms`, así que este informe no cita un tiempo de arranque en milisegundos.
- ¿Pidió dependencias?: no hay error de FUSE/libfuse en `01a_appimage.log` (0 coincidencias de `libfuse`). `libfuse.so.2` no estaba instalado.
- Motor y proyecto: el motor se lanza a las 09:07:09 VET: `[2026-12-28T13:07:09Z INFO  glass_hub] Motor lanzado (/workspace/glassenginer-qa-143/home_limpio/GlassEnginer/engines/0.10.25.143-beta/glass_app, pid 92284) con ["--project", "/workspace/glassenginer-qa-143/proyecto_neofps/PruebaNeoFPS_143"]` (`01a_appimage.log`). `02_editor_abierto.png` (09:07:17 VET): escena vacía `SampleScene`, sin borde amarillo.
- Evidencia: `video_01`, `01_primera_pantalla.png`, `02_editor_abierto.png`.

### 2. Importación de NeoFPS

- Tiempo de importación: `/tmp/monitor143.log` registra `start 1798463285.0576618` (09:08:05 VET), `captured 1798463293.2493615` (09:08:13 VET) y `end 1798463502.5742824 elapsed 217.51662063598633` (09:11:42 VET), es decir **217.5 s**. El aviso de frame asociado es `[2026-12-28T13:11:42.616Z WARN glass_app] Frame: fase 'tras-render-views' -> 'inicio-frame' tardó 246930.4 ms (>1 s).` (línea 1112 de `14c_`); ese intervalo es más largo que los 217.5 s del monitor.
- Resultado: `[2026-12-28T13:11:42.569Z INFO glass_editor::panels::project] Proyecto: Paquete importado: 1537 convertidos · 637 copiados · 7649 con avisos · 553 no convertidos · 0 rechazados · 2 omitidos por colisión` (`14c_` línea 1110). `04_importacion_resumen.png` (09:12:33 VET) muestra el mismo resumen.
- Durante la importación (`03_importacion_en_curso.png`, 09:08:13 VET) no se ve barra de progreso, y el menú contextual `+ Crear` / `Importar asset…` / `Importar paquete Unity…` / `Refrescar` sigue abierto sobre el panel de Assets.
- En `04_importacion_resumen.png` la ventana `Camera Preview: Main Camera` queda encima del modal `Informe de importación` y tapa parte de la lista.
- Error exacto de consola:
  ```
  [2026-12-28T13:07:35.731Z ERROR rfd::backend::xdg_desktop_portal] Failed to pick file: Portal request failed: org.freedesktop.zbus.Error: The name org.freedesktop.portal.Desktop was not provided by any .service files
  ```
  (`14c_` línea 939, 09:07:35 VET).
- §5 prefabs vigilados: `InstantiatePrefab` **0** y `os error 2` **0** en `14c_`. `Optics_ScopeSniperRedDot_RenderTexture`, `Optics_ScopeSniperRedDot_Stencil`, `Firearm_Prototype_Swappable` y `Legacy_SwimmingHudAndMenuCanvas`: 0 apariciones en el log. `FiringRange_HudAndMenuCanvas`: 2 avisos, uno por cada carga de FiringRange: `[2026-12-28T13:14:02.576Z WARN glass_app::prefabs_vivos] [Prefabs] #4 (Assets/NeoFPS/Samples/SinglePlayer/Scenes/FeatureDemos/FiringRange/FiringRange_HudAndMenuCanvas.prefab.json): instancia modificada: no actualizada` (línea 2297) y la misma advertencia a las 09:19:27 VET (línea 5149). En el informe de importación los prefabs vigilados figuran `[CONVERTIDO CON AVISOS]`, p. ej. línea 8609 `FiringRange_HudAndMenuCanvas.prefab — prefab: 732 entidades` y línea 8615 `Legacy_SwimmingHudAndMenuCanvas.prefab — prefab: 732 entidades`.
- `05_consola_post_importacion.png` y `05b_viewport_edit_inicial.png` (09:12:40–09:12:41 VET): la escena vacía sigue sin borde amarillo. `05b_` es idéntica a `02_` en la vista (0 px distintos en el recorte de la vista).
- Evidencia: `video_01`, `03_`, `04_`, `05_`, `05b_`.

### 3. Apertura de escenas

- File > Open Scene: `video_02_eventos.txt` 6.12 s, `Abrir File > Open Scene > FeatureDemo_FiringRange`. `video_04_eventos.txt` 26.24 s y 52.53 s, la misma vía para MinimalCharacter y la vuelta a FiringRange.
- Primera carga de FiringRange: carga diferida `[2026-12-28T13:13:51.844Z INFO glass_app] SceneManager: aplicando carga diferida de 'Assets/NeoFPS/Samples/SinglePlayer/Scenes/FeatureDemos/FiringRange/FeatureDemo_FiringRange.scene.json' al final del frame...` (línea 2292) y `[2026-12-28T13:14:02.576Z INFO glass_app] SceneManager: escena 'FeatureDemo_FiringRange' activa (1879 entidades, clave Assets/NeoFPS/Samples/SinglePlayer/Scenes/FeatureDemos/FiringRange/FeatureDemo_FiringRange.scene.json).` (línea 2298). Entre ambas está la compilación de C#.
- Compilación de C#: `[2026-12-28T13:14:02.266Z INFO glass_app::project_scripts] Scripts del proyecto compilados: 1003 archivos .cs en 10.3 s -> …` (línea 2293); `1571 tipos cargables (referencia GlassEngine.Core v0.10.25.143; …` (línea 2295). 0 `CreateScriptInstance falló`.
- Lightmaps de esa carga: `[2026-12-28T13:14:03.626Z INFO glass_app::bake] Lightmaps importados: 9 atlas (1024x1024), 946 entidades (decode+conversión en 151.5 ms)` (línea 2354).
- Cambio de escena en `video_04`: MinimalCharacter `[2026-12-28T13:19:02.493Z INFO glass_app] SceneManager: aplicando carga diferida de '…/FeatureDemo_MinimalCharacter.scene.json' al final del frame...` → activa a las `13:19:02.599Z` (**106 ms**, 982 entidades); lightmaps `8 atlas (1024x1024), 918 entidades`. Vuelta a FiringRange: diferida `13:19:26.821Z`, activa `13:19:27.178Z` (**357 ms**, 1879 entidades); lightmaps a las `13:19:27.631Z`, `9 atlas (1024x1024), 946 entidades`. Ninguna de las dos cargas se congeló.
- MinimalCharacter otra vez, antes de `video_03`: diferida `13:24:29.615Z`, activa `13:24:29.721Z` (**106 ms**).
- DemoFacility: diferida `[2026-12-28T13:26:12.977Z INFO glass_app] SceneManager: aplicando carga diferida de 'Assets/NeoFPS/Samples/SinglePlayer/Scenes/DemoFacility/DemoFacility_Scene.scene.json' al final del frame...` (línea 5815), activa `[2026-12-28T13:26:13.530Z INFO glass_app] SceneManager: escena 'DemoFacility_Scene' activa (2566 entidades, clave Assets/NeoFPS/Samples/SinglePlayer/Scenes/DemoFacility/DemoFacility_Scene.scene.json).` (línea 5823), **553 ms**. Lightmaps `[2026-12-28T13:26:14.755Z INFO glass_app::bake] Lightmaps importados: 57 atlas (1024x1024), 661 entidades (decode+conversión en 367.1 ms)` (línea 5860).
- Informe de importación: `FeatureDemo_FiringRange.unity — lightmaps LightingData: 946 renderers aplicados de 946 (9 atlas), 0 sin entidad, 0 sin atlas en el paquete`; `DemoFacility_Scene.unity — lightmaps LightingData: 661 renderers aplicados de 661 (57 atlas), 0 sin entidad, 0 sin atlas en el paquete`; `FeatureDemo_MinimalCharacter.unity — lightmaps LightingData: 918 renderers aplicados de 918 (8 atlas), 0 sin entidad, 0 sin atlas en el paquete`. ERROR de atlas en el log: **0**.
- Visual en Edit: `06_firingrange_edit.png` (09:14:12 VET) muestra el puesto desde fuera, geometría plana azul/gris/verde, manchas blancas brillantes sobre las dianas y en el suelo, borde cálido en los lados y abajo, y la vista previa `Camera Preview: SceneCamera` con arma y `300`. `12_minimalcharacter_edit.png`: rampas ocres, banda blanca en el horizonte, borde cálido abajo. `13_demofacility_edit.png`: interior con vigas amarillas planas, tinte verdoso grisáceo, HUD de escena solapado abajo a la izquierda; el borde cálido no destaca. `Modelo no encontrado`: 0. `magenta`: 0.
- Evidencia: `06_`, `06b_`, `12_`, `13_`.

### 4. Play — FiringRange

Play a las 09:14:26 VET (`video_02` 41.33 s): `[2026-12-28T13:14:26.030Z INFO glass_app] Play: foco X11 directo concedido a la ventana 54525954` (línea 2405).

| # | Acción | Resultado | Qué se vio | Evidencia |
|---|---|---|---|---|
| 1 | Nada (inicio de Play) | **No funciona** como se espera | Primera persona dentro del puesto, **sin arma y sin HUD**; mancha blanca ovalada a la izquierda; borde cálido | `07_firingrange_play_inicial.png` (09:14:36 VET, `video_02` ≈47–51 s) |
| 2 | `W`/`A`/`S`/`D`, `Espacio` y ratón antes del clic | **Sin respuesta demostrada** | `video_02` 56.12–72.87 s. `07b_firingrange_antes_clic.png` (09:15:05 VET) sigue en la misma vista del puesto; en el centro aparece un grupo gris con forma de arma y manos, visto desde atrás | `07b_`, `video_02_eventos.txt` |
| 3 | Clic en el viewport y repetir teclas y ratón | **Sin cambio posterior** | Clic a los 83.76 s. Desde `08_firingrange_ads.png` (09:15:47 VET) hasta `09c_despues_recarga.png` (09:15:53 VET) la vista es la misma | `08_`, `09a_`, `09b_`, `09c_` |
| 4 | Clic derecho (ADS), primer intento | **No funciona** | `08_` ya no tiene el grupo gris central; no hay arma, mira ni contador. `08_` vs `09a_`: **0 px** distintos | `08_` (118.86–121.68 s) |
| 5 | Clic izquierdo (disparo) | **No funciona** | `09a_` vs `09b_`: **0 px** distintos; no hay contador | `09a_`, `09b_` (123.39–124.61 s) |
| 6 | `R` (recarga) | **No funciona** | `09b_` vs `09c_`: **0 px** distintos; no hay contador | `09c_` |
| 7 | `G`, `1`, `2`, `3`, `V`, `F` | **Sin evidencia de cambio** | Pulsadas entre 129.88 s y 143.51 s; no hay captura posterior dentro de ese Play antes de `Esc` | `video_02_eventos.txt` |
| — | `Esc` | **Funciona** (cursor) | El log marca `released_by_escape=true` a las 09:16:15 VET (`video_02` 151.62 s) | líneas 4990–4991 |
| — | Stop | **Lento, pero termina solo** | Clic a los 153.92 s; el Stop queda registrado a los 209.78 s. `54370.3 ms` | línea 4998 |

- Grupo gris central: visible en `07b_` (forma gris de arma y manos, centrada). Ya no está en `08_`, `09a_`, `09b_` ni `09c_`.
- Munición antes/después de disparar y recargar: **no observable**; no hay contador en `07_`–`09c_`.
- Después de Stop: `10a_firingrange_post_stop_transicion.png` (09:17:19 VET) sigue en la pestaña **Juego (Game)** y muestra el HUD roto descrito abajo. `video_02_eventos.txt` 224.81 s: `Editor responde tras Stop; cambio manual a pestaña Escena (Scene); bruma amarilla persiste`. `10_firingrange_post_stop_consola.png` (09:17:30 VET) es la vista de escena exterior, con las manchas blancas y el borde cálido.
- Errores exactos del primer Play de FiringRange:
  ```
  [2026-12-28T13:14:29.912Z ERROR glass_scripting::script] [C#] [NeoFPS.HudDamageMarkers] excepción en Awake: NullReferenceException: Object reference not set to an instance of an object.
  [2026-12-28T13:14:30.037Z ERROR glass_scripting::script] [C#] [NeoFPS.Samples.InGameMenu] excepción en Start: NullReferenceException: Object reference not set to an instance of an object.
  [2026-12-28T13:14:30.040Z ERROR glass_scripting::script] [C#] Inventory HUD has no slot prototype set up.
  [2026-12-28T13:14:30.290Z ERROR glass_scripting::script] [C#] Failed to get blink target vector parameter from the wielder's motion graph.
  [2026-12-28T13:14:32.721Z ERROR glass_scripting::script] [C#] [Corrutinas] Excepción en la corrutina NeoFPS.FpsGameMode+<Start>d__14; se detiene solo esta rutina (las repeticiones idénticas no se vuelven a loguear):
  NullReferenceException: Object reference not set to an instance of an object.
     at NeoFPS.HudHealthCounter.OnHealthChanged(Single from, Single to, Boolean critical, IDamageSource source)
     at NeoFPS.HudHealthCounter.OnPlayerCharacterChanged(ICharacter character)
  ```
  (líneas 4751–4864). La línea de blink es la **única** de todo `14c_`.
- Stop: `[2026-12-28T13:17:15.421Z INFO glass_app] Stop: escena restaurada a su estado previo a Play (1903 entidades) en 54370.3 ms (destroy 54166.1 ms, física 14.3 ms).` (línea 4998).

### 5. Play — MinimalCharacter

- Carga a las 09:24:29 VET (106 ms). Play a las 09:24:34 VET: `[2026-12-28T13:24:34.792Z INFO glass_app] Play: foco X11 directo concedido a la ventana 54525954` (línea 5791). `video_03_eventos.txt` 31.54 s: `MinimalCharacter cargada en 106 ms (13:24:29.615Z -> 13:24:29.721Z); Play iniciado`.
- `12_minimalcharacter_edit.png` (09:24:33 VET): rampas ocres, banda blanca en el horizonte, borde cálido en el borde inferior.
- `12b_minimalcharacter_play.png` (09:25:20 VET, recaptura 09:25:48 según eventos 98.80 s): vista en primera persona de las rampas, banda blanca ancha en el horizonte, borde cálido abajo. La consola está vacía en esa captura.
- Cursor: capturado y oculto en el mismo instante del Play, `[2026-12-28T13:24:34.837Z INFO glass_scripting::bridge] Cursor: requested_mode=locked requested_visible=false effective_mode=locked commanded_visible=false grab_actual=confined grab_error=Locked no disponible (the requested operation is not supported by Winit); Confined mismatch=true released_by_escape=false window_focused=true focus_changes=0 grab_changes=10 winit_keyboard_events=309 winit_mouse_button_events=66 winit_mouse_motion_events=105 last_reason=aplicado` (línea 5803). `Esc` lo liberó a las 09:25:49 VET (`released_by_escape=true … last_reason=escape`, línea 5804).
- Entrada: las hojas auxiliares `/tmp/s143_antes.png`, `/tmp/s143_despues.png` y `/tmp/s143_retry.png` (no archivadas en `evidencias/`) muestran la rampa en posiciones distintas entre la secuencia anterior al clic, la posterior y el reintento, incluido un giro de la vista. `video_03_eventos.txt` lista las teclas y el mouse look, sin anotar por sí mismo si la vista cambió.
- En el Play de MinimalCharacter no hay `NullReferenceException` ni línea de blink.
- Stop: `[2026-12-28T13:25:56.527Z INFO glass_app] Stop: escena restaurada a su estado previo a Play (985 entidades) en 92.0 ms (destroy 7.9 ms, física 9.2 ms).` (línea 5812).
- Después, DemoFacility se abrió en 553 ms (ver paso 3) y su Play mató el proceso (ver comprobaciones).

### 6. Comprobaciones .130 (obligatorias, sí/no con evidencia)

- **Vuelta a FiringRange tras cambio de escena:** **Sí, la escena vuelve; el Play no queda completo.** FiringRange → MinimalCharacter 106 ms; MinimalCharacter → FiringRange 357 ms, con lightmaps. Play del ciclo 1 a las 09:19:40 VET. `11_vuelta_firingrange_play.png` (09:19:49 VET): primera persona, **arma y manos visibles**, retícula blanca en cruz, **sin** salud ni munición, mancha blanca a la izquierda, borde cálido. `11b_firingrange_segundo_play_domain_reload.png` (09:22:00 VET): arma y retícula siguen; las manos quedan en el borde inferior. `video_04_eventos.txt` 244.17 s, ciclo 3: `Play muestra una vista en primera persona, un arma, solo retícula como HUD, sin duplicados visibles, bruma amarilla sí`. En esos Play se repiten las `NullReferenceException` de `HudDamageMarkers` e `InGameMenu` como `repetida` y `Inventory HUD has no slot prototype set up.`; la corrutina de `HudHealthCounter` no se vuelve a escribir. `IPlayerCharacterWatcher`: **0**. `multiple scene pool handlers`: **0**. Blink: **0** después del primer Play.
- **Stop cronometrado ×3 en FiringRange:** **Sí terminan solos; siguen lentos.** Ciclo 1: `[2026-12-28T13:20:16.255Z INFO glass_app] Stop: escena restaurada a su estado previo a Play (1903 entidades) en 24435.7 ms (destroy 24262.4 ms, física 15.9 ms).` (línea 5331). Ciclo 2: `… en 20971.3 ms (destroy 20819.0 ms, física 17.2 ms).` (línea 5526). Ciclo 3: `… en 26612.2 ms (destroy 26481.0 ms, física 12.8 ms).` (línea 5674). `video_04_eventos.txt` 195.20 s: `Ciclo 1: Editor en modo edición; vista permanece en Juego (Game).`.
- **DemoFacility:** la escena abre en 553 ms desde MinimalCharacter, sin congelación de cambio de escena. Play a las 09:26:31 VET: `[2026-12-28T13:26:31.624Z INFO glass_app] Play: foco X11 directo concedido a la ventana 54525954` (línea 5879). `/tmp/demo143.monitor`: `0.000s Play clicked` / `2.990s glass_app 92285 exited` / `3.182s monitor ended`. No hubo frame jugable. Última línea de `14c_`: `[2026-12-28T13:26:33.752Z ERROR glass_scripting::script] [C#] Cannot change an objects serialization key once it has been set. GameObject: DemoFacility_PickupGrenadeLauncher, Old: 435799268, New: -647948743`. `13b_demofacility_play.png` (09:26:34 VET) sigue mostrando la vista de escena de DemoFacility con el mismo HUD solapado que `13_`; no es una vista de Play en primera persona. No fue una congelación, así que no hubo espera de 5 minutos.
- **Entrada sin clic previo:** en el primer Play de FiringRange, **no demostrada**. Cursor capturado/oculto **sí**, a las 09:14:38 VET. Tras el clic, ADS, disparo y recarga dejan 0 px distintos entre `08_`, `09a_`, `09b_` y `09c_`.
- **ADS primer intento:** entra **no**; sale **no**. Avisos de clip AimUp/AimDown no encontrado: **0** (los clips aparecen como `cargado`).
- **Recarga `R`:** **no demostrada**; 0 px distintos y sin contador.
- **Lightmaps:** FiringRange `9 atlas (1024x1024), 946 entidades`; DemoFacility `57 atlas (1024x1024), 661 entidades`; MinimalCharacter `8 atlas (1024x1024), 918 entidades`. ERROR de atlas: **0**.
- **AppImage:** el Hub abre; sin error de FUSE en `01a_appimage.log`; sin `libfuse.so.2`.
- **Layout UI:** el HUD del primer Play no aparece, así que no se puede juzgar su colocación ahí. Tras Stop, `10a_` muestra el HUD desordenado. Redimensionar en Edit: `06b_firingrange_edit_resize.png` (09:14:20 VET), ventana reducida con los paneles colocados. ERROR de layout/`willRenderCanvases`: **0**.
- **Blink .130:** `Failed to get blink target vector parameter from the wielder's motion graph.` **1** vez, solo en el primer Play de FiringRange. Esperado 0.
- **Recarga por contador .130:** secuencia **no capturada**.
- **Log de cursor .130:** ver Check #18.

## Comprobaciones específicas de v0.10.25.143-beta (§2, 30 puntos)

| # | Comprobación | Resultado | Valor medido y evidencia exacta |
|---|---|---|---|
| 1 | Vuelta a FiringRange tras cambio de escena | **Parcial** | La vuelta ya no congela: MinimalCharacter 106 ms, FiringRange 357 ms. Play posterior (`11_`, `11b_`): arma, manos y retícula; sin salud ni munición. `NullReferenceException` repetidas de `HudDamageMarkers` e `InGameMenu`; `IPlayerCharacterWatcher` 0; `multiple scene pool handlers` 0. |
| 2 | Stop cronometrado ×3 | **Parcial** | Los tres Stop de `video_04` terminan solos: **24435.7 ms**, **20971.3 ms**, **26612.2 ms**. El Stop anterior de `video_02` tardó **54370.3 ms**. Ninguno se mató. |
| 3 | DemoFacility sin congelación | **No** | El cambio de escena sí termina (553 ms; 2566 entidades; 57 atlas/661 entidades). El Play mata el proceso a los **2.990 s** con `SIGABRT`; sin frame jugable. |
| 4 | Entrada sin clic previo | **No** (salvo cursor) | En el primer Play de FiringRange no hay cambio de vista demostrable. Cursor capturado/oculto: sí, según log. ADS, disparo y recarga: 0 px distintos entre `08_` y `09c_`. |
| 5 | ADS primer intento | **No** | `08_` vs `09a_`: 0 px. Sin contador. AimUp/AimDown no encontrados: 0. |
| 6 | Recarga con evidencia visual | **No** | `09b_` vs `09c_`: 0 px. Sin contador. |
| 7 | Lightmaps (regresión) | **Sí** | FiringRange 9 atlas/946 entidades; DemoFacility 57 atlas/661 entidades; MinimalCharacter 8 atlas/918 entidades; 0 ERROR de atlas. |
| 8 | Error Pause apagado, HUD/MinimalCharacter/Consola y cielo sin bandas | **Parcial** | `Error Pause` sin marcar en las capturas de consola. HUD ausente en el Play de `video_02`; al volver a FiringRange solo hay retícula; tras Stop el HUD aparece roto (`10a_`). Banda blanca en el horizonte de MinimalCharacter (`12_`, `12b_`). `Modelo no encontrado`: 0. |
| 9 | Play → Stop → Play (domain reload) | **Parcial** | Los ciclos de `video_04` sí se completan y cada Play hace `Play: domain reload, 996 campos estáticos de usuario reiniciados.` El Play posterior muestra arma y retícula, sin salud ni munición. `multiple scene pool handlers`: 0. Blink no reaparece después del primer Play. |
| 10 | Granada | **No demostrado** | `G` se pulsó a los 129.88 s de `video_02`; no hay captura que muestre una granada. |
| 11 | Borde amarillo/cálido | **Observado** | Ausente en `SampleScene` (`02_`, `05b_`). Presente en FiringRange desde Edit (`06_`) y en Play (`07_`–`09c_`, `11_`, `11b_`) y tras Stop (`10_`, `10a_`). Presente en MinimalCharacter Edit y Play (`12_`, `12b_`). No destaca en DemoFacility (`13_`). |
| 12 | AppImage Linux sin libfuse2 | **Sí** | Hub visible en `01_primera_pantalla.png` (09:06:41 VET). `libfuse.so.2` no instalado; `fusermount3` 3.14.0; 0 errores de FUSE en `01a_appimage.log`. No hay línea `startup_ms` archivada. |
| 13 | Layout UI | **Parcial** | `06b_`: ventana redimensionada en Edit con paneles colocados. HUD de `10a_` y de `13_` solapado. Sin evidencia de mover un elemento en Edit. |
| 14 | Play → Stop → Play sin duplicados | **Sí** en lo visible | `video_04_eventos.txt` 244.17 s: `sin duplicados visibles`. `11_` y `11b_` muestran un arma y una retícula. |
| 15 | Consola limpia de layout | **Sí** | 0 `layout`, 0 `Layout`, 0 `willRenderCanvases`. |
| 16 | Blink sin ERROR | **No** | 1 × `[C#] Failed to get blink target vector parameter from the wielder's motion graph.` (línea 4860, 09:14:30 VET). |
| 17 | Recarga por contador | **No** | Sin contador en `video_02`. |
| 18 | Log de cursor | **Sí** (con aviso de grab) | Ver detalle debajo de la tabla. |
| 19 | StateMachineBehaviour | **Parcial** | `StateMachineBehaviour`: 0. En el primer Play de FiringRange no hay arma estable ni respuesta visible. En la vuelta a FiringRange el arma sí se ve. Aviso `[Animator] SetTrigger(0)` de nivel WARN. DemoFacility no llegó a jugarse. |
| 20 | Play → Stop → Play con Animator | **Parcial** | Los ciclos de FiringRange se completaron. `StateMachineBehaviour`: 0. No hay comprobación visual de animación de arma en el primer Play. |
| 21 | Regresión .130 (16, 17, 18) | **No** | Blink con ERROR (1); recarga no demostrada; cursor sí registrado. |
| 22 | Animator metadata cache / full_path | **Parcial** | `full_path` 0, `metadata` 0, `metadatos` 0, `StateMachineBehaviour` 0. La vuelta tras cambio de escena ya no está bloqueada. |
| 23 | Regresión clippy a cero | **No comparable** | No hay evidencia de clippy en esta pasada. Frente a `.142`, el primer Play de FiringRange sigue sin HUD, sin arma estable y sin cambio visible de ADS/disparo/recarga. |
| 24 | Segfault intermitente / crash observable (10× + 10×) | **No completado** | DemoFacility muere en el Play n.º 1 a los 2.990 s con `SIGABRT`. En FiringRange el Stop sigue tardando 21–54 s, y el primer Play pierde HUD, arma estable y respuesta visible. No hubo 10 + 10 ciclos. `glass_crash.log` guardado (1760 bytes). |
| 25 | Crash nativo en Windows / minidump | **N/A en Linux** | `find` de `*crash*` y `*.dmp`: `glass_crash.log` original, la copia en `evidencias/` y `13c_demofacility_crash_stdout_stderr.log`. Ningún `.dmp`. |
| 26 | Crash post-CoreCLR | **Sí** (Linux) | Crash con proyecto C# cargado y en Play. `glass_crash.log`: `CRASH NATIVO: SIGABRT si_code=-6 si_addr=0x3e80001687d pid=92285 tid=92285` y `Backtrace nativo:`. |
| 27 | Stack overflow observable | **Sí** (Linux) | `13c_demofacility_crash_stdout_stderr.log` registra `Stack overflow.` y 73,986 líneas `at NeoSaveGames.Serialization.NeoSerializedGameObject.Initialise()`. |
| 28 | Crash en hilos secundarios | **No aplica al caso** | `pid=92285 tid=92285`: mismo pid y tid, hilo principal. |
| 29 | Vigilante de crash fuera de proceso | **Sí** (cierre limpio) | Cierre normal a las 09:26:54–09:26:58 VET: `GlassEngineApp limpiado exitosamente.`, `glass_app count: 0`, `grep -c "CRASH VIGILANTE"` = 0, `glass_crash.log` sin cambios (SHA-256 `b8d667f46cf963bcaaa21b39e56472f1c50bf8a6bd27015cc145c6623a59f6aa` antes y después). |
| 30 | Job Windows sin ventana / sin huérfanos | **N/A en Linux** | Tras el cierre limpio: 0 procesos `glass_app`. |

**Detalle Check #18 (líneas exactas, primer Play de FiringRange):**
- Al entrar en Play:
  ```
  [2026-12-28T13:14:26.030Z INFO glass_app] Play: foco X11 directo concedido a la ventana 54525954
  [2026-12-28T13:14:26.030Z INFO glass_app] Play: foco de ventana solicitado (ventana_enfocada=Some(true))
  [2026-12-28T13:14:28.915Z INFO glass_scripting::bridge] Cursor: requested_mode=none requested_visible=true effective_mode=none commanded_visible=true grab_actual=none grab_error=- mismatch=false released_by_escape=false window_focused=true focus_changes=0 grab_changes=1 winit_keyboard_events=2 winit_mouse_button_events=24 winit_mouse_motion_events=16 last_reason=aplicado
  [2026-12-28T13:14:38.697Z INFO glass_scripting::bridge] Cursor: requested_mode=locked requested_visible=false effective_mode=locked commanded_visible=false grab_actual=confined grab_error=Locked no disponible (the requested operation is not supported by Winit); Confined mismatch=true released_by_escape=false window_focused=true focus_changes=0 grab_changes=2 winit_keyboard_events=2 winit_mouse_button_events=24 winit_mouse_motion_events=16 last_reason=aplicado
  ```
- Al clicar el viewport (`video_02` 83.76 s, ≈09:15:09 VET): no hay línea `Cursor:` nueva entre 09:14:38 y 09:16:15 VET.
- Al pulsar `Esc` (`video_02` 151.62 s):
  ```
  [2026-12-28T13:16:15.662Z INFO glass_scripting::bridge] Cursor: requested_mode=locked requested_visible=false effective_mode=none commanded_visible=true grab_actual=none grab_error=- mismatch=false released_by_escape=true window_focused=true focus_changes=0 grab_changes=3 winit_keyboard_events=309 winit_mouse_button_events=30 winit_mouse_motion_events=80 last_reason=escape
  [2026-12-28T13:16:16.955Z INFO glass_scripting::bridge] Cursor: requested_mode=none requested_visible=true effective_mode=none commanded_visible=true grab_actual=none grab_error=- mismatch=false released_by_escape=true window_focused=true focus_changes=0 grab_changes=3 winit_keyboard_events=309 winit_mouse_button_events=30 winit_mouse_motion_events=80 last_reason=escape
  ```
- Al pulsar Stop (`video_02` 153.92 s) y al terminar el Stop:
  ```
  [2026-12-28T13:16:19.505Z INFO glass_scripting::bridge] Cursor: requested_mode=none requested_visible=true effective_mode=none commanded_visible=true grab_actual=none grab_error=- mismatch=false released_by_escape=false window_focused=true focus_changes=0 grab_changes=3 winit_keyboard_events=309 winit_mouse_button_events=32 winit_mouse_motion_events=81 last_reason=escape
  [2026-12-28T13:17:15.584Z INFO glass_scripting::bridge] Cursor: requested_mode=none requested_visible=true effective_mode=none commanded_visible=true grab_actual=none grab_error=- mismatch=false released_by_escape=false window_focused=true focus_changes=0 grab_changes=3 winit_keyboard_events=309 winit_mouse_button_events=32 winit_mouse_motion_events=81 last_reason=fuera_de_play
  ```
- Resumen: cursor capturado **sí** (pedido `locked`, real `confined`, con `mismatch=true`); oculto **sí** (`commanded_visible=false`); liberado con `Esc` **sí**; liberado al salir de Play **sí** (`last_reason=fuera_de_play`). En los Play posteriores de FiringRange el cursor vuelve a `locked`/`confined` al entrar y a `fuera_de_play` al salir del Stop (líneas 5308, 5333, 5399, 5528, 5544, 5676). En MinimalCharacter se captura al entrar en Play (línea 5803) y `Esc` lo libera (línea 5804). En el Play de DemoFacility la última línea de cursor sigue en `requested_mode=none` (línea 5892, 09:26:33 VET) antes del crash.

**Auditoría de `glass_crash.log`** (copiado a `evidencias/glass_crash.log`; idéntico al original en `home_limpio/GlassEnginer/glass_crash.log`; 1760 bytes, 30 líneas, SHA-256 `b8d667f46cf963bcaaa21b39e56472f1c50bf8a6bd27015cc145c6623a59f6aa`; mtime 09:26:34 VET):
```
CRASH NATIVO: SIGABRT si_code=-6 si_addr=0x3e80001687d pid=92285 tid=92285
Backtrace nativo:
0x7fbc3d7b051c
…
/workspace/glassenginer-qa-143/home_limpio/GlassEnginer/engines/0.10.25.143-beta/glass_app(+0x108d202) [0x56332fa9b202]
/lib/x86_64-linux-gnu/libc.so.6(gsignal+0x12) [0x7fbc3d75bc42]
/lib/x86_64-linux-gnu/libc.so.6(abort+0x22) [0x7fbc3d7444ac]
/usr/share/dotnet/shared/Microsoft.NETCore.App/8.0.34/libcoreclr.so(+0x612fa9) [0x7fbbaa612fa9]
…
```
- Marca de tiempo: **no** hay ninguna dentro del archivo; la hora solo se conoce por el mtime (09:26:34 VET) y por la última línea de `14c_` (09:26:33.752 VET).
- Versión: no hay campo de versión; solo aparece en la ruta `engines/0.10.25.143-beta/glass_app`.
- Fase: no hay campo de fase.
- Señal: `SIGABRT si_code=-6`, `pid` = `tid` (hilo principal).
- Backtrace: direcciones sin símbolos, con nombres de biblioteca (`libc.so.6`, `libcoreclr.so`, `glass_app`). Cabeceras en español (`CRASH NATIVO`, `Backtrace nativo`).
- En `13c_` la misma cabecera está en la línea 74007, y el cierre del Hub es `[2026-12-28T13:26:34Z INFO  glass_hub] Motor (pid 92284) terminado: signal: 6 (SIGABRT)` (línea 74036).

## Fallos encontrados

### Crítico

1. **El Play de DemoFacility mata el editor con `SIGABRT`.** Qué se hizo: abrir `DemoFacility_Scene` desde MinimalCharacter (553 ms) y pulsar Play (09:26:31 VET). Qué se esperaba: primer frame jugable. Qué pasó: `/tmp/demo143.monitor` anota `2.990s glass_app 92285 exited`. `glass_crash.log` tiene mtime 09:26:34 VET. `13b_demofacility_play.png` (09:26:34 VET) sigue en la vista de escena. Texto literal (última línea de `14c_`, línea 5893):
   ```
   [2026-12-28T13:26:33.752Z ERROR glass_scripting::script] [C#] Cannot change an objects serialization key once it has been set. GameObject: DemoFacility_PickupGrenadeLauncher, Old: 435799268, New: -647948743
   ```
   En `13c_demofacility_crash_stdout_stderr.log` sigue `Stack overflow.` y la recursión `at NeoSaveGames.Serialization.NeoSerializedGameObject.Initialise()` (73,986 veces), y después `CRASH NATIVO: SIGABRT si_code=-6 si_addr=0x3e80001687d pid=92285 tid=92285`. Evidencia: `glass_crash.log`, `13c_demofacility_crash_stdout_stderr.log`, `13_`, `13b_`.
2. **Primer Play de FiringRange sin HUD, sin arma estable y sin cambio visible al apuntar, disparar o recargar.** Qué se hizo: Play en FiringRange y la secuencia de `video_02`. Qué se esperaba: primera persona con arma y HUD, movimiento, ADS, disparo y recarga. Qué pasó: `07_` no tiene arma ni HUD. `07b_` muestra un grupo gris central con forma de arma y manos. Ese grupo ya no está en `08_`. Entre `08_`, `09a_`, `09b_` y `09c_` hay **0 px** distintos en la vista de Juego. Hubo 3 `NullReferenceException` en ese Play (incluida la de `HudHealthCounter`), `Inventory HUD has no slot prototype set up.` y 1 error de blink. Evidencia: `07_`–`09c_`, `video_02` ≈41–144 s.
3. **Bucle de estrés 10× FiringRange + 10× DemoFacility no realizado.** DemoFacility muere en el Play n.º 1 a los 2.990 s. En FiringRange el Stop sigue tardando entre 20971.3 ms y 54370.3 ms, y el primer Play no muestra HUD ni respuesta visible.

### Alto

4. **Stop de FiringRange lento, aunque termina solo.** Primer Stop (`video_02`): `[2026-12-28T13:17:15.421Z INFO glass_app] Stop: escena restaurada a su estado previo a Play (1903 entidades) en 54370.3 ms (destroy 54166.1 ms, física 14.3 ms).` Los tres de `video_04`: 24435.7 ms, 20971.3 ms y 26612.2 ms. Tras el Stop del ciclo 1 la vista permanece en Juego (`video_04_eventos.txt` 195.20 s).
5. **`NullReferenceException` en los Play de FiringRange.** Primer Play, líneas completas citadas arriba. En los tres Play posteriores:
   ```
   [2026-12-28T13:19:42.030Z ERROR glass_scripting::script] [C#] [NeoFPS.HudDamageMarkers] System.NullReferenceException en Awake repetida 1 veces en los últimos 312.1 s
   [2026-12-28T13:19:42.088Z ERROR glass_scripting::script] [C#] [NeoFPS.Samples.InGameMenu] System.NullReferenceException en Start repetida 1 veces en los últimos 312.1 s
   ```
   y las mismas dos formas a las 09:21:55 y 09:22:30 VET. `Inventory HUD has no slot prototype set up.`: 4 veces (una por Play de FiringRange).
6. **ERROR de blink.** 1 vez `[2026-12-28T13:14:30.290Z ERROR glass_scripting::script] [C#] Failed to get blink target vector parameter from the wielder's motion graph.` (esperado 0).
7. **HUD incompleto al volver a FiringRange.** `11_` y `11b_`: arma, manos y retícula visibles; no se ven salud ni munición.

### Medio

8. **Borde de bruma amarilla / cálida.** Ver el desglose gráfico siguiente.
9. **Manchas blancas sobreexpuestas** en y junto a las dianas de FiringRange, en Edit, Play y después de Stop.
10. **HUD roto y solapado** en `10a_` y en `13_`.
11. **Aviso de grab del cursor.** En cada captura del cursor: `grab_actual=confined grab_error=Locked no disponible (the requested operation is not supported by Winit); Confined mismatch=true`.
12. **Escala degenerada.** 392 `No se pudo convertir a local la entidad N: su padre tiene escala degenerada.`: 98 en cada uno de los 4 Play de FiringRange (76 + 22 en el primero).
13. **Frames lentos.** 263 `Frame: fase 'tras-render-views' -> 'inicio-frame' tardó … ms (>1 s).`, 7 `tras-spawn`, 1 `tras-fence-inicial`, y 190 `render_post: fence sin señalizar tras 1 s`.
14. **Fugas de GPU.** 33 `leak detected:` en `14c_`, todas a las 09:07:10 VET. En `glass.log`, tras el cierre limpio, hay 46: esas 33 y 13 más a las 09:26:54 VET. `15_watchdog_clean_exit.txt` dice `GPU allocator leak warnings during shutdown: 46`.
15. **Campos serializados ignorados**, 48 líneas, p. ej. `[C#] campos serializados: NeoFPS.HudHealthCounter no tiene un campo serializable 'm_Contents'; se ignora`.
16. **Avisos de Animator (WARN):** `[C#] referencia de escena sin entidad resuelta para Animator; se deja en null` (1) y `[C#] [Animator] SetTrigger(0): hash 0 (campo sin inicializar o nombre vacío) en la entidad 7249; se ignora. Este aviso sale una sola vez.` (1). `SetLayerWeight`: 0.
17. **Audio:** `[2026-12-28T13:15:26.793Z WARN glass_audio::ffi] Audio: bus desconocido 'NeoFpsAudioMixer' desde C#; se usa Sfx.` (1).
18. **Portal de escritorio:** el ERROR de `xdg_desktop_portal` citado en el paso 2.

### Bajo

19. **`glass_crash.log` sin hora, versión ni fase.**
20. **`project.glass` guarda `"engine": "0.10.18.1-beta"`** en un proyecto creado con el motor 0.10.25.143-beta.
21. **Banda blanca en el horizonte de MinimalCharacter** (`12_`, `12b_`).
22. **`13b_demofacility_play.png` no muestra un Play en primera persona**; la vista coincide con la de escena de `13_`.
23. **UI del editor durante la importación:** sin barra de progreso en `03_`; menú contextual abierto en `03_`; `Camera Preview` encima del informe en `04_`.

**Conteo de logs:** `14c_`: **16** líneas ` ERROR ` (15 sin contar el portal) y **957** ` WARN `. `14a_`: 6 ` ERROR `, 330 ` WARN `. `14b_`: 15 ` ERROR `, 860 ` WARN `.

## Fallos gráficos y de interfaz

Desglose de lo observado en las capturas de `.143`. No se extrajeron fotogramas de los vídeos en este paso.

### Borde de bruma amarilla

| Escena / momento | ¿Se ve el borde? | Evidencia |
|---|---|---|
| `SampleScene` vacía, Edit | **No** | `02_editor_abierto.png` (09:07:17 VET), `05b_viewport_edit_inicial.png` (09:12:41 VET) |
| FiringRange, Edit, primer frame guardado | **Sí**, lados y franja inferior, tono oliva/cálido | `06_firingrange_edit.png` (09:14:12 VET, `video_02` ≈22–27 s) |
| FiringRange, Play | **Sí**, y la franja inferior se ve más oscura y más parda que en `06_` | `07_` (≈47 s), `07b_`, `08_`, `09a_`, `09b_`, `09c_` (hasta ≈128 s) |
| FiringRange, después de Stop, pestaña Juego | **Sí** | `10a_firingrange_post_stop_transicion.png` (09:17:19 VET) |
| FiringRange, después de Stop, pestaña Escena | **Sí**, parecido a `06_` | `10_firingrange_post_stop_consola.png` (09:17:30 VET); evento 224.81 s: `bruma amarilla persiste` |
| FiringRange, Play tras volver de MinimalCharacter | **Sí** | `11_` (09:19:49 VET), `11b_` (09:22:00 VET); `video_04` 34.50 s: `bruma amarilla visible en Edit: sí`; 244.17 s: `bruma amarilla sí` |
| MinimalCharacter, Edit y Play | **Sí**, sobre todo en la franja inferior | `12_minimalcharacter_edit.png` (09:24:33 VET), `12b_minimalcharacter_play.png` (09:25:20 VET) |
| DemoFacility, Edit | **No destaca** | `13_demofacility_edit.png` (09:26:20 VET), `13b_` (09:26:34 VET) |

### Manchas blancas sobreexpuestas

- En Edit de FiringRange (`06_`, `10_`) hay manchas blancas brillantes sobre las dianas y una en el suelo delantero.
- En Play (`07_`–`09c_`, `11_`, `11b_`) queda una mancha blanca ovalada grande a la izquierda del puesto, y otra más pequeña en la diana central.
- Siguen después de Stop (`10_`, `10a_`).

### HUD roto o solapado

- `10a_firingrange_post_stop_transicion.png`, pestaña Juego tras el Stop: texto cian `New Text` encima de una cruz blanca grande; abajo a la izquierda se solapan `Main Menu`, `+100`, `Adrenaline`, `Object Name` y `Cannot Save At This Time`; abajo a la derecha `300` y `3000`, `Full Auto`, `9mm`, `Heat`, `Overheated`; arriba a la izquierda de la vista hay un rectángulo blanco y gris recortado.
- `13_demofacility_edit.png`: el mismo tipo de HUD de escena está dibujado sobre el interior, con los textos de abajo a la izquierda solapados (`Main Menu`, `+100`, `Object Name`, `Cannot Save At This Time`) y `300` / `3000` a la derecha. `13b_` muestra lo mismo.

### Geometría, materiales y texturas

- FiringRange en Edit (`06_`): bloques planos azules, grises y verdes; las dianas se leen como paneles con manchas blancas, no como el acabado de la referencia.
- En el primer Play, `07b_` muestra un grupo gris centrado, con forma de arma y manos vistas desde atrás. Ya no está en `08_` ni en las capturas siguientes de ese Play.
- DemoFacility (`13_`): interior con tinte verdoso grisáceo y vigas amarillas planas en el techo.
- MinimalCharacter (`12_`, `12b_`): rampas ocres y banda blanca ancha en el horizonte.

### UI del editor

- `03_importacion_en_curso.png`: no hay barra de progreso durante la importación de 217.5 s; el menú contextual de Assets sigue abierto.
- `04_importacion_resumen.png`: `Camera Preview: Main Camera` tapa parte del modal `Informe de importación`.
- `12_minimalcharacter_edit.png`: `+ Create` está en la cabecera de la jerarquía, pegado al inicio de la barra del viewport; en esa captura no se ve un solape.
- Tras Stop, el editor se queda en la pestaña Juego: `10a_`, y `video_04_eventos.txt` 195.20 s `vista permanece en Juego (Game)`. En `video_02` el cambio a Escena fue manual (224.81 s).
- `project.glass`: `"engine": "0.10.18.1-beta"`.

## Lo que funcionó

- Descargas verificadas (SHA-256 OK) y NeoFPS con el hash esperado.
- AppImage con solo FUSE3: el Hub abre y no hay errores de libfuse.
- Proyecto nuevo creado; importación completa con `553 no convertidos`; §5 sin `InstantiatePrefab` ni `os error 2`.
- C# compila: 1003 archivos en 10.3 s, 1571 tipos.
- Lightmaps cargados en FiringRange (9/946), MinimalCharacter (8/918) y DemoFacility (57/661), sin ERROR de atlas.
- Cursor capturado y oculto al entrar en Play, liberado con `Esc` y al salir de Play.
- `Error Pause` apagado.
- Cambio de escena sin congelación: 106 ms, 357 ms y 553 ms.
- Los cuatro Stop de FiringRange terminan solos (54370.3 ms; 24435.7 ms; 20971.3 ms; 26612.2 ms).
- Vuelta a FiringRange: Play con arma, manos y retícula, sin duplicados visibles y sin nuevo error de blink.
- MinimalCharacter: Play, cursor capturado, `Esc`, Stop en 92.0 ms.
- Sin `IPlayerCharacterWatcher`, sin `multiple scene pool handlers`, sin `StateMachineBehaviour`, sin `Modelo no encontrado`, sin `full_path`.
- Crash de DemoFacility registrado en `glass_crash.log` (`CRASH NATIVO: SIGABRT`, backtrace) y `Stack overflow.` en `13c_`.
- Cierre limpio: `GlassEngineApp limpiado exitosamente.`, 0 `glass_app`, `glass_crash.log` sin cambios.
- Los cuatro vídeos íntegros.

## Veredicto

- ¿Jugable en limpio? **Parcial.** Se instala, importa y abre las tres escenas; el cambio de escena ya no congela; MinimalCharacter entra y sale de Play en 92.0 ms; al volver a FiringRange aparecen arma y retícula. El primer Play de FiringRange sigue sin HUD, sin arma estable y sin cambio visible en ADS, disparo y recarga, y DemoFacility mata el proceso al entrar en Play.
- Bloqueos que impiden jugar: primer Play de FiringRange sin HUD ni respuesta visible; crash `SIGABRT` en el Play de DemoFacility a los 2.990 s; bucle de estrés no completado.
- Molestias que no bloquean: Stop de FiringRange de 21–54 s; HUD solo con retícula al volver a FiringRange; borde de bruma amarilla; manchas blancas; HUD solapado tras Stop y en DemoFacility; aviso de grab `Locked no disponible`; escala degenerada; frames lentos; fugas de GPU; campos serializados ignorados; avisos de Animator; portal de escritorio; `glass_crash.log` sin hora/versión/fase; `project.glass` con `0.10.18.1-beta`.

## Comparativa v0.10.25.143-beta vs v0.10.25.142-beta vs v0.10.25.127-beta

| Aspecto | .127 | .142 | .143 | Delta .143 frente a .142 |
|---|---|---|---|---|
| AppImage / FUSE | Falla por `libfuse.so.2` | Directa, 91 ms, solo FUSE3 | Hub abierto, solo FUSE3, sin error de FUSE; sin `startup_ms` archivado | Se mantiene el arranque con FUSE3 |
| Importación | `1537 · 637 · 7603 con avisos · 576 no convertidos · 0 · 2` | `1537 · 637 · 7649 con avisos · 553 no convertidos · 0 · 2` | Igual que .142: `1537 · 637 · 7649 con avisos · 553 no convertidos · 0 · 2`; 217.5 s | Se mantiene |
| §5 prefabs | Superada | `InstantiatePrefab` 0, `os error 2` 0 | Igual: 0 y 0 | Se mantiene |
| Compilación C# | 1003 archivos en 11.0 s | 1003 archivos en 8.5 s | 1003 archivos en 10.3 s | Un poco más lenta que .142 |
| Lightmaps | FiringRange 9/946; DemoFacility 57/661 | Igual; 0 ERROR | Igual; 0 ERROR | Se mantiene |
| HUD en el primer Play de FiringRange | Visible (`+100`, `30`/`60`) | Ausente | Ausente | Sigue ausente |
| Arma en el primer Play de FiringRange | Visible con manos | Forma central temporal que desaparece | Grupo gris central en `07b_`, ausente desde `08_` | Sigue sin arma estable |
| Entrada en el primer Play de FiringRange | `W`, flecha, ADS, disparo responden | Ninguna acción cambia la vista | ADS, disparo y recarga: 0 px distintos | Sigue sin respuesta visible |
| Cursor | Cursor visible; ratón sin clic no demostrado | Capturado/oculto solo; `Esc` libera | Igual, con `mismatch=true` | Se mantiene |
| Stop FiringRange | 89791.1 ms y 14949.2 ms | 129072.1 ms; >95 s y >97 s sin terminar | 54370.3 ms el primero; 24435.7, 20971.3 y 26612.2 ms los tres siguientes; todos terminan solos | **Mejora** |
| Stop MinimalCharacter | 571.7 ms | 157.2 ms | 92.0 ms | **Mejora** |
| Vuelta a FiringRange | Play sin arma ni HUD; `IPlayerCharacterWatcher` | Editor congelado (152.8 s y 94.2 s) | Sin congelación (357 ms). Play con arma, manos y retícula; sin salud ni munición; 0 `blink target` en esos Play | **Mejora**; HUD incompleto |
| Cambio a DemoFacility | — | Congelado dos veces (90 s) | Abre en 553 ms | **Mejora** |
| DemoFacility Play | Congelado; SIGKILL | `SIGABRT` ≈3.8 s | `SIGABRT` a los 2.990 s | Sigue el crash |
| Borde cálido / bruma amarilla | Borde cálido | Borde cálido | Sigue en FiringRange y MinimalCharacter; no en `SampleScene`; no destaca en DemoFacility | Sin cambio observado |
| Manchas blancas | Focos quemados en referencias previas | Presentes | Presentes | Sin cambio observado |
| `glass_crash.log` | Sin archivo | `CRASH NATIVO: SIGABRT`, sin hora/versión/fase | Igual, 1760 bytes | Se mantiene |

## Anexo: Comparativa visual vs referencias oficiales de NeoFPS

Referencias: `/workspace/glassenginer-qa/evidencias/referencias_neofps/` y `comparativa_visual_notas.md`. FiringRange oficial: primera persona con rifle de asalto y brazos con guantes, HUD con icono «i» y panel «Hits / Waves», portátiles, cielo degradado azul. MinimalCharacter oficial: rampas naranjas y suelo de rejilla oscuro.

### FiringRange

| Elemento | Referencia oficial | .143 Editor (`06_`) | .143 Play `video_02` (`07_`–`09c_`) | .143 Play tras volver (`11_`, `11b_`) | .143 tras Stop en Juego (`10a_`) |
|---|---|---|---|---|---|
| Cámara | Primera persona dentro del puesto | Vista exterior; vista previa con arma y `300` | Primera persona dentro del puesto | Primera persona dentro del puesto | Primera persona dentro del puesto |
| Arma y brazos | Rifle con manos y guantes | En la vista previa | Grupo gris central en `07b_`; ausente desde `08_` | Arma y manos visibles | No hay arma; cruz blanca grande |
| HUD | Icono «i», Hits/Waves, contadores | En la vista previa, `300` | **Ausente** | Solo retícula; sin salud ni munición | Roto: `New Text`, `300`/`3000`, textos solapados |
| Retícula | Retícula o mira | — | No se ve | Cruz blanca | Cruz blanca grande bajo `New Text` |
| Iluminación horneada | Interior con sombras | Sombras visibles; manchas blancas | Sombras visibles; mancha blanca ovalada a la izquierda | Igual | Igual |
| Borde | Perfil PPSv2 de Unity | Borde cálido | Borde cálido, más oscuro abajo | Borde cálido | Borde cálido |
| Props | Barreras con modelo propio | Geometría plana; sin cubos magenta | Sin cubos magenta | Sin cubos magenta | Sin cubos magenta |

### MinimalCharacter

`12_minimalcharacter_edit.png`: rampas ocres (la referencia muestra rampas naranjas), banda blanca en el horizonte, suelo de rejilla, borde cálido inferior. `12b_minimalcharacter_play.png`: primera persona hacia las rampas, banda blanca ancha, borde cálido inferior.

### DemoFacility

`13_demofacility_edit.png`: interior con vigas amarillas planas, tinte verdoso grisáceo, HUD de escena solapado abajo a la izquierda, sin borde cálido destacado. `13b_demofacility_play.png` repite esa vista de escena. No hay un frame jugable de DemoFacility: el proceso murió a los 2.990 s de pulsar Play.

### Resumen del anexo

Frente a la referencia oficial, en el primer Play de FiringRange de `.143` faltan el arma estable y el HUD. Al volver a FiringRange el arma, las manos y la retícula sí están, pero no la salud ni la munición. Se mantienen la iluminación horneada y la ausencia de cubos magenta. Siguen las manchas blancas, el borde cálido y la banda blanca del horizonte de MinimalCharacter.
