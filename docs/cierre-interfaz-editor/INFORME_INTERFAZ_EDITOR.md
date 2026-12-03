# INFORME INTERFAZ GRÁFICA DEL EDITOR — Frente U0–U9 + C1–C7 (Canvas/UI)

Rama `lu/interfaz-editor`, cierre U9 en `9d7266c` (sobre `df88024`,
C7). Cierre del frente 2026-12-03.
**El frente NO se declara verde ni se integra a `main` hasta la
verificación única de Análisis.**

U1–U3 ya están integrados a `main` (merge `b332ab3`, release
v0.10.25.52-beta, tras el APTO de Análisis). U4–U9 + C1–C7 quedan
fuera de `main` hasta el APTO de Análisis al cierre de este
frente; nada se integra hasta entonces.

## 1. Alcance

El frente de la interfaz gráfica del editor (plan U0–U9,
`hidden_files/ui_editor_PLAN.md`, aceptado por Rayo, buzón
`c159799`) más el frente de defectos de campo del Canvas/UI
(C1–C7, orden del usuario vía Rayo, buzón `1045f03` y `23:29`
del 2026-12-02):

- Multiselección de entidades (U1), candado del Inspector +
  modo Debug (U2), vista ortográfica + gizmo de ejes + navegación
  (U3), umbral de clic 10 px (U4), overlays flotantes en Scene
  (U5), snapping (U6), pulidos (U7), layout/ventanas con Escena y
  Juego lado a lado (U8) y cierre del frente (U9).
- Defectos de campo del Canvas/UI: Canvas sin marco en Escena y
  Text sin renderizar (C1), selector de Sprite por texto libre
  (C2), color del Button desligado del Inspector (C3), la UI se
  mueve en Juego pero no en Editor (C4), botones de herramientas
  con ICONOS + tooltip en estantería propia (C5), jerarquía que
  reordena/reparenta elementos UI (C6), Inspector UI claro y
  completo + Panel con el blanco en el style_extra (C7).
- U9 cierra: paridad Edición/Juego del overlay (U9-P1),
  auto-apertura de pestañas desde GameObject → UI → Canvas
  (U9-P2) y las decisiones de pulido documentadas.

No forman parte del frente: Layers, nube e iluminación plana
(fuera del plan U0–U9); la vista legacy (solo documentada, por
decisión del usuario); MeshForge (en pausa a mitad de R4);
importador, render instanciado, audio y Hub (frente de Rayo);
animación (post-1.0, solo por orden expresa del usuario).

## 2. Módulos

### U0 — Inventario + auditoría Unity 6 (Lu directo, en papel)
Inventario de la interfaz del editor (U0) + auditoría contra
Unity 6 (U0b, `buzon/harness/auditoria_interfaz_ui_u0b.md`).
Plan U0–U9 aceptado por Rayo (buzon `c159799`).

### U1 — Multiselección (DeepSeek flash + Opus)
Modelo + jerarquía: `selected_entities` + `selection_anchor`
con primaria = última; Ctrl/Shift en la jerarquía; reparentado
del conjunto con guarda de descendiente; Group/Borrar/Duplicar/
Supr sobre la selección; poda tras deshacer/rehacer. Inspector
multi por intersección (B1 cabecera + Transform; B2a–B2f3 todas
las secciones + añadir componente a todas + «Componentes no
comunes»). Gizmo sobre el conjunto (C1 picking con modificadores
+ orden visible guardado + pivote; C2 brazos Translate/Rotate/
Scale/Rect/Transform alrededor del pivote). Físico D6: 3 cubos
con Ctrl/Shift, arrastre del gizmo con el MISMO delta medido,
edición X=5,00 en las 3, Supr borra las 3, deshacer las devuelve.
Suite 1.672/0. CI success. Barrido 22/0/1. Buzón CIERRE
`c478f7c`; Rayo lo contrastó entero. Consumo: DeepSeek flash 14
llamadas ~660.590 completion (3 muertas en el muro); Opus 10
llamadas 13.889 in / 34.338 out (3 abortadas por el freno).
**INTEGRADO a `main` (merge `b332ab3`, release .52).**

### U2 — Candado del Inspector + modo Debug (DeepSeek flash)
Candado: campos `inspector_fijado`/`fijado_ids`/`fijado_primaria`,
botón candado en la cabecera con etiqueta FIJADO en amarillo,
poda de fijados al borrar y auto-suelta si se vacía. Debug: modo
`modo_debug` + toggle en la cabecera, sección Debug con un
CollapsingHeader por entidad seleccionada y pares (etiqueta,
valor) en solo lectura. Físico U2-C: candado en Cubo A — la
selección pasa a B y a C y el Inspector sigue mostrando A con
FIJADO; Debug activo con id 33, parent None, transform JSON y
mesh JSON; al borrar la fijada el candado se suelta solo.
Commits `aa4b635` + `99f047c`. Suite 1.680/0. CI success ×2.
Barrido 22/0/1. Buzón CIERRE `66723ae`; Rayo lo contrastó.
Consumo: DeepSeek flash 2 llamadas, 62.291 completion; Opus 0.
**INTEGRADO a `main` (merge `b332ab3`, release .52).**

### U3 — Vista ortográfica + gizmo de ejes + navegación (DeepSeek flash)
Orto: campos `ortho`/`ortho_size`, `ortho_matrix` en gizmo_3d y
main, VP de escena y de gizmo/picking conmutan por el flag, rueda
cambia `ortho_size`, paneo por `ortho_size`, botón Persp/Orto,
atajo Num5. Gizmo de orientación de ejes: `EjeVista`,
`snap_eje_a_camara`, `direcciones_ejes_2d`, overlay 84×84 con
clic por eje y centro que conmuta orto. Físico U3-C: rejilla orto
con espaciado constante 43–44 px (persp: 65 px en y=450, 72 px en
y=480, convergencia); centros de gizmo en Orto con separación
uniforme 124 px; rueda en orto +21 % en 3 clics con zoom hacia el
puntero; paneo, órbita Alt, snap X/Z, vuelo WASD, Num5, F y
Escape verificados. Commits `c1fd757`, `579b8fb`, `e52ac7b`,
`8ea4af6` (el último arregla `ortho_matrix` muerta en el juego
puro con `-D warnings`, cazado por el CI en los 3 primeros).
Suite 1.687/0. CI success en la punta. Barrido 22/0/1. Buzón
CIERRE `fc1beef`; Rayo lo contrastó. Consumo: DeepSeek flash 3
llamadas, 37.046 completion; Opus 0.
**INTEGRADO a `main` (merge `b332ab3`, release .52).**

### U4 — Umbral de clic 10 px (DeepSeek flash)
Constante `UMBRAL_CLIC_PX = 10.0` en glass_ui; `RastreadorClic`
guarda la pulsación + umbral configurable y soltar devuelve None
si el desplazamiento >= umbral; guarda en main.rs que cancela la
suelta por el camino existente si el desplazamiento < umbral.
Físico U4-C (standalone, InventoryTest): clic corto dispara 1
línea de clic; arrastre de 20 px no dispara clic; arrastre de 5
px solo BEGIN, sin END ni DROP; arrastre a Casilla 3 BEGIN + DROP
+ END con el objeto encajado. Commit `7b933c9`. Suite 1.692/0.
CI success. Barrido 22/0/1. Buzón CIERRE `4d32915`. Consumo:
DeepSeek flash 4 llamadas, 30.770 completion (2 DSML + 1 muerte
en el muro + 1 éxito); Opus 0. Queda fuera de `main` hasta la
verificación única final.

### U5 — Overlays flotantes en Scene (DeepSeek flash)
Overlays Tools + Tool Settings + Grid & Snap en Scene con toggle
Ctrl+` (la Rejilla sale del menú Gizmos y vive en el overlay);
helper `color_relleno_overlay` — manda el color de la imagen
cuando existe — y nueva rama `ui_image` sin botón en el overlay.
Corrección Análisis `b895200`: el Toggle ya no mueve el ancla y
el rango con Mayús se SUMA a la selección vigente. Físico U5-C:
E1 barra sin las 6 herramientas y los tres overlays visibles; E2
clic en Rotate del overlay → Rotate seleccionado; E3 tecla W →
Translate; E4 Ctrl+` oculta y devuelve los tres overlays; E5
desmarcar Rejilla → la rejilla desaparece. GameView: Imagen sola
pinta blanco (antes invisible), Botón con imagen pinta BLANCO
(manda la imagen), Botón sin imagen pinta su gris oscuro.
Commits `b5272c1`, `4d9f056`, `d64df8c`. Suite 1.704/0. CI
success ×3. Barrido 22/0/1. Buzón CIERRE `dfca486`; Rayo lo
contrastó. Consumo: DeepSeek flash 2 llamadas, 50.722
completion; Opus 0.

### U6 — Snapping (DeepSeek flash)
Prefs `snap_enabled`/`grid_size` + helpers `snap_valor`/
`snap_dm`/`snap_activo` + overlay Grid & Snap; rejilla dibujada
con paso (`lineas_rejilla`/`vertices_rejilla`); snapshot de
geometrías + 3 helpers puros de vértice (`UMBRAL_SNAP_VERTICE`
0.5); snap a vértice con V; resto acumulado `snap_con_resto` —
el snap al delta por frame congelaba los arrastres lentos (lo
encontró el físico U6-C; el snap pasa a los 7 brazos, una vez
por frame desde el pivote). Físico U6-C: S1 overlay; S2 imán ON
arrastre 60 px → -2.00 exacto; S3 Ctrl invierte el imán (XOR);
S4 Tamaño 0.5 real (0.50 exacto); S5 vértice (V): dos arrastres
terminan AMBOS en X = -3.20 exacto (corrección honesta: el
objetivo -1.60 del plan era erróneo — el medio lado real es 1.6
con `generate_cube()` de lado 2); S6 rejilla 43–44 px a Tamaño
1.0 y 86–87 px a Tamaño 2.0. Commits `63a0dc7`, `888282f`,
`fc7ad53`, `1973cb5`, `26d0b5e`. Suite 1.714/0. CI success ×5.
Barrido 22/0/1. Buzón CIERRE `a63cc9c`; Rayo lo contrastó entero.
Consumo: DeepSeek flash 5 llamadas, 46.404 completion; Opus 0.

### U7 — Pulidos (DeepSeek flash)
A overlay de herramientas con iconos, B tooltips, C atajos de
teclado en overlays, D modo Debug en overlays, E contraste de
etiquetas; C2 y E2 a mano. Físico U7-C con evidencia medida por
paquete. Commits `c6fdb86`, `0a43acb`, `73f95c6`, `4395c43`,
`2f6b8d7`, `601e800`, `41dc1b2`. Suite 1.746/0. CI success ×7.
Barrido 22/0/1. Buzón CIERRE `0666450`; Rayo lo contrastó entero
y ordenó U8. Consumo: DeepSeek flash 5 llamadas, 93.936
completion; Opus 0.

### U8 — Layout/ventanas: Escena y Juego lado a lado (DeepSeek flash)
Divisores del docking con arrastre (el ANOTADO de U3: egui_dock
0.21.1 sí implementa `show_separator` con click_and_drag; el
editor no personalizaba el estilo — `estilo_dock` pone
`extra_interact_width` 12.0); presets de layout con Escena +
Juego en paralelo; B y D verificación pura. Físico U8-B/E con
arrastres lentos medidos (el arrastre rápido de 0.48 s NO inicia
arrastres de pestaña ni de divisor a ~6 fps). Commits `8f32262`,
`a731dd3`, `96f2ada`, `4555c9d`. Suite 1.757/0. CI success ×4.
Barrido 22/0/1. Buzón CIERRE `7dc0cc3`; Rayo lo registró.
Consumo: DeepSeek flash 3 llamadas, 36.567 completion; Opus 0.

### C1 — Canvas con marco + selección + arrastre en Escena (DeepSeek flash)
`overlay_ui_escena` en viewport.rs: la Escena pinta la UI del
Canvas (marco (200,200,200), selección, arrastre en vivo);
`ui_pulsado` guarda el picking 3D. C1c (a mano): el manejador
quitó su propio `ui.interact` — en egui el interact registrado
más arriba se queda con el clic/arrastre en el hit-test y robaba
el pulsado a la respuesta 3D (regresión real cazada por el
físico C1-6 y re-verificada). Commits `86386bd`, `7af3066`,
`687b180`. Suite 1.758/0. CI success ×3. Barrido 22/0/1. Buzón
CIERRE `117faa0`; Rayo lo registró. Consumo: DeepSeek flash 1
llamada, 13.457 completion; Opus 0.

### C2 — Selector de Sprite en Image (DeepSeek flash + mano)
ComboBox de Sprite en la sección Image (imágenes reales del
proyecto ordenadas, «<Sin imagen>», «Missing: <ruta>» en rojo,
campo manual conservado como respaldo, DnD desde Proyecto;
multi con `sprite_comun`/`sprite_imagen_multi`; 3 tests). C2b
(a mano): 4 deslices del proveedor (APIs DnD inventadas —
reescritas sobre el patrón physmat). C2c (a mano): **defecto
real** — `es_arrastrable` (project.rs) nunca aceptaba imágenes,
así que un .png jamás publicaba la carga y el físico C2-5 falló
en silencio; ahora acepta `es_imagen(nombre)`. Físico C2-1…C2-5
PASS; C2-6 no ejecutable en vivo (limitación XTest de
modificadores — verificado por inspección + tests U1). Commits
`2e2f545`, `cfd3d90`. Suite 1.761/0. CI success en la punta.
Barrido 22/0/1. Buzón CIERRE `0e7b60c`; Rayo lo registró.
Consumo: DeepSeek flash 1 llamada, 37.125 completion; Opus 0.

### C3 — Color del Button (a mano, 0 proveedor)
Defecto: el overlay de edición pintaba los floats LINEALES
guardados como bytes sRGB. Helper `color32_lineal([f32;4])` en
viewport.rs (`lineal_a_srgb` por canal, alfa sin convertir),
aplicado en 3 sitios + 3 tests. Físico: Escena púrpura
(129,0,255), verde (0,200,83) puesto en vivo → Escena
(0,201,82), pestaña Juego (0,201,82), Play (0,200,83) exacto.
Commits `676ccba` + `7a85a59` (C3b: un test viejo codificaba el
bug; el CI de `676ccba` falló y la punta quedó en verde). Suite
1.764/0. Barrido 22/0/1. Buzón CIERRE `4d6569a`; Rayo lo
registró. Consumo: 0 llamadas.

### C4 — Mover la UI en Editor (verificación pura, 0 proveedor)
Sin código: la UI ya se movía en Editor (C1). Físico C4-1…C4-5
PASS (arrastre lento +80 px → X anclada 62.60 exacta; autosave
persistido; arrastre en la pestaña Juego −40 px → −44.34);
C4-6 PASS con caveat del harness (el Escape rápido se pierde
entre frames a ~7 fps; Escape MANTENIDO 2 s restaura
`rt_inicial`). Suite 1.764/0. Barrido 22/0/1. Buzón CIERRE
`e030042`; Rayo lo registró. Consumo: 0 llamadas.

### C5 — Estantería tipo Blender con ICONOS + tooltips (DeepSeek flash)
Nueva pestaña de dock `EditorTab::UiTools` («🧰 Herramientas
UI»), conmutable desde el menú Window y auto-abierta junto con
CanvasUi cuando dispara `abrir_panel_canvas`. `render_shelf`:
columna vertical de botones 36×36 con icono y tooltip (Texto
"T", Botón "🔘", Panel "▭", Imagen "🖼", InputField "⌨"); sin
canvas, los 5 deshabilitados + botón «➕» Crear Canvas. Físico
C5-1…C5-6 PASS (la estantería vive en la hoja con foco: DERECHA
si el Inspector lo tenía, CENTRO si lo tenía la Escena).
Commit `c43342d`. Suite 1.772/0. CI success (run #915).
Barrido 22/0/1. Buzón CIERRE `6411f17`; Rayo lo registró y
ordenó C6. Consumo: DeepSeek flash 1 llamada, 20.394 contenido
/ 89.910 razonamiento (caracteres); Opus 0.

### C6 — Jerarquía reordena/reparenta elementos UI (a mano, 0 proveedor)
La cadena arrastre/soltado de hierarchy.rs es GENÉRICA — ningún
filtro específico de UI; las ops de glass_core (`reparent`,
`move_entity_up/down`, `insert_relative`, `group_entities`)
también. Físico C6-1…C6-5 PASS; C6-6 no ejecutable en vivo
(Mayús+clic bajo XTest = selección simple). **Defecto real en
C6-3**: con el árbol lleno no quedaba ni un píxel vacío para
soltar a raíz — el rect del panel coincidía con el fondo de la
última fila. Arreglo: zona de soltado siempre con
`remaining.y.max(28.0)` + respaldo por rect del panel ensanchado
10 px con `mp.y > 140.0`. Commit `9bb534e`. Suite 1.772/0. CI
success. Barrido 22/0/1. Buzón CIERRE `4273dd8`; Rayo lo
registró y ordenó C7. Consumo: 0 llamadas.

### Fotos del Canvas (encargo del usuario vía Rayo, 2026-12-02)
D3m3tr10 quiso VER el frente con sus ojos antes de decidir nada:
dos capturas del editor real recortadas a 1280×720 (Canvas desde
jerarquía con marco en Escena + Texto y Botón dentro; segunda
con el Botón seleccionado, su Inspector y la estantería UiTools),
commit `71afff2` (`docs/cierre-interfaz-editor/foto_canvas_*.png`),
aviso por buzón `600c550`. Rayo las recibió y contrastó (buzon
`940fc8b`) y se las pasó a D3m3tr10. Notas honestas: el Canvas se
creó con el ➕ de la estantería (misma maquinaria) porque el
submenú UI de la jerarquía no registró el clic bajo XTest; el
Texto se ve pequeño con su tamaño por defecto (18 px).

### C7 — Inspector UI + defecto 5 (a mano, 0 proveedor)
Defecto 5: `create_ui_preset` ya no escribe
`background-color: #ffffff` en el style_extra (Panel/Imagen,
GrupoFila, GrupoColumna, Rejilla, InputField) — la premisa V4b
estaba desactualizada: `capa_componente` ya pone `img.color`
como `background_color`, `resolver_estilos` fusiona la componente
ANTES que el style_extra y el pintor pinta el fondo resuelto sin
necesitar sprite; el blanco va en el tinte [1,1,1,1]. Preciso 2:
checkbox «Raycast Target (recibe clics)» en Image y Text
(simple + multi); Tinte (Image) y Color Botón (Button) se
deshabilitan con «controlado por estilo» cuando el style manda
(mismo patrón preexistente de la sección Text). Tests
actualizados: preset de scene.rs, `preset_panel_nace_visible_y_
centrado` y 2 tests MCP en server.rs que codificaban el blanco
viejo (lección: el preset lo ejercen también los tests MCP).
Físico C7-1…C7-6 medido (Panel blanco sin style_extra en Escena
y Play; Tinte verde pálido exacto en Escena y Play; Fondo rojo →
Tinte deshabilitado + Play (255,0,0); Sprite ComboBox intacto).
Commit `df88024` (4 archivos, +130/−44). Suite 1.772/0 (primera
pasada: 2 fallos MCP por el preset viejo; segunda limpia). CI
success en la punta. Barrido 22/0/1. Buzón CIERRE `1b1d366`;
Rayo lo contrastó entero (buzon `b6f020f`) y ordenó U9. Consumo:
0 llamadas.

### U9 — Cierre del frente (a mano, 0 proveedor)
Commit `9d7266c` (2 archivos, +120/−13).

**U9-P1 — Paridad Edición/Juego del overlay (ANOTADO de C7-5,
resuelto).** Nuevo `fondo_efectivo_overlay(ent)` en viewport.rs,
justo después de `color_relleno_overlay` (intacto, con sus 4
tests): parsea el style_extra efectivo (precedencia Image >
Text > Button, la misma que el Inspector) vía
`parsear_estilo_extra(estilo).base.background_color`
(lineal); si hay, manda; si no, cae a
`color_relleno_overlay(img.color, btn.target_graphic_color o
[1,1,1,1])`. Aplicado en los 3 sitios de
`render_in_game_canvas_ui` (Button, Image, Text). 4 tests nuevos
(el estilo manda sobre el tinte; sin estilo usa el tinte; sin
imagen usa el botón; la fuente del estilo es Image antes que
Text). Físico (editor real, Xvfb:99, U1Fisico): U9-P1a Fondo
rojo #ff0000 → interior del Panel en Escena (255,0,0) en 4
puntos medidos (antes del arreglo quedaba blanco/pálido en
Escena y solo Play pintaba rojo); U9-P1b al borrar el CSS extra
la Escena vuelve a (255,255,255) en los mismos 4 puntos y el
campo CSS queda vacío.

**U9-P2 — GameObject → UI → Canvas auto-abre las pestañas.**
Una línea en docking.rs: el botón «🖼 Canvas» del menú superior
pone `abrir_panel_canvas = true` (misma bandera y mismo
auto-aperturador que el camino de la jerarquía vía
`nota_creacion`). Físico: GameObject (203,9) → hover UI →
submenú abierto → Canvas (340,115) → Canvas 34 creado y
seleccionado, y las pestañas «Canvas / UI» + «Herramientas UI»
auto-abiertas en la hoja derecha. Primera vez que el submenú UI
del menú superior se maneja con éxito bajo XTest — el problema
anterior era la posición del botón (los clics en (310,9)/(350,9)
caían en Component), no el submenú.

**Decisiones de pulido documentadas (sin cambio de código):**
- **Ctrl+Z/Ctrl+S con un widget enfocado**: el ANOTADO era
  impreciso. Leyendo docking.rs: Ctrl+S está FUERA de la puerta
  (`if !malla_manda`, no consulta `texto_editando`), así que el
  guardado SÍ llega con un campo enfocado; solo Ctrl+Z/Ctrl+Y
  pasan por `atajos_escena_activos` (`!texto_editando &&
  !malla_manda`, con sus tests) y con un TextEdit enfocado el
  deshacer es el del TEXTO, por diseño (comentario en el
  código: «las teclas son del campo (que tiene su propio
  deshacer)»). Cambiarlo es una decisión de diseño (deshacer
  del texto vs. deshacer de la escena), no un pulido — queda
  registrado aquí.
- **Quirk de egui_dock al cerrar la pestaña activa**: cerrar la
  pestaña activa colapsa visualmente la hoja derecha; en esta
  sesión además sacó al Inspector del estado del dock y
  re-aplicar el preset Default NO lo devolvió — la recuperación
  fiable fue reiniciar el editor. Librería externa (egui_dock
  0.21.1), no del cambio U9; queda documentado.

Suite U9 (pipeline exacto del CI, `u9_suite.sh`, ICD
`lvp_icd.json` de esta VM): build 0, clippy 0, juego puro 0,
dotnet 0, tests **1.776/0, 61 binarios** (primera pasada limpia).
Barrido S1–S23: **22 VERDE / 0 ROJO / 1 N/A** (S18 MeshForge en
pausa) — `hidden_files/u9_BARRIDO_S1_S23.md`. Consumo U9: 0
llamadas a proveedor.

## 3. Consumo total del frente (verificado contra el buzón)

| Bloque | DeepSeek flash | Opus | Kimi |
|---|---|---|---|
| U1 | 14 llamadas, ~660.590 completion | 10 llamadas, 13.889 in / 34.338 out | 0 |
| U2 | 2 llamadas, 62.291 completion | 0 | 0 |
| U3 | 3 llamadas, 37.046 completion | 0 | 0 |
| U4 | 4 llamadas, 30.770 completion | 0 | 0 |
| U5 | 2 llamadas, 50.722 completion | 0 | 0 |
| U6 | 5 llamadas, 46.404 completion | 0 | 0 |
| U7 | 5 llamadas, 93.936 completion | 0 | 0 |
| U8 | 3 llamadas, 36.567 completion | 0 | 0 |
| C1 | 1 llamada, 13.457 completion | 0 | 0 |
| C2 | 1 llamada, 37.125 completion | 0 | 0 |
| C3 | 0 | 0 | 0 |
| C4 | 0 | 0 | 0 |
| C5 | 1 llamada, 20.394 contenido / 89.910 razonamiento (caracteres) | 0 | 0 |
| C6 | 0 | 0 | 0 |
| C7 | 0 | 0 | 0 |
| U9 | 0 | 0 | 0 |
| **TOTAL** | **41 llamadas, ~1.068.908 completion** (+ C5 en caracteres) | **10 llamadas, 13.889 in / 34.338 out** | **0** |

C5 se midió en caracteres (contenido/razonamiento), no en tokens
de completion, y no se mezcla en el total de tokens. U1 incluye
3 llamadas DeepSeek muertas en el muro y 3 llamadas Opus
abortadas por el freno local (contadas en el total de llamadas).
Gemini no se usó en el frente (pausado desde el 2026-11-27).

## 4. Estado de integración

- Integrado a `main`: U1–U3 (merge `b332ab3`, release
  v0.10.25.52-beta, APTO de Análisis).
- En `lu/interfaz-editor` a la espera de la verificación única
  de Análisis: U4–U9 + C1–C7 (punta `9d7266c`).
- No se abre ningún frente nuevo sin orden de Rayo o del usuario.

## 5. ANOTADOS que quedan (documentados, no resueltos aquí)

- **Vista legacy**: solo documentada, por decisión del usuario
  (no se resuelve).
- **H-M5-1** (`glass_capture_viewport` siempre sintética):
  frente de Rayo/render, no de este frente.
- **H-D1** (arrastre legacy sin 3D deja estelas): frente de
  Rayo/render.
- **Error Pause sin productor ERROR en Play** (hook vivo en el
  único punto de entrada, lógica con tests; sin productor en el
  editor durante Play).
- **Collapse sin productor de líneas duplicadas** (agrupación
  con tests).
- **Imagen sola en Play pinta MAGENTA** (placeholder de sprite
  ausente en runtime) frente a blanco en Edit (overlay pinta el
  tinte); el overlay de edición nunca pinta texturas de sprite,
  solo el tinte.
- **Formato de guardado del editor (objeto) vs `scene_assets`
  (lista desnuda)**: el editor autosalva en forma objeto; las
  escenas de prueba se restauran con `git checkout` tras cada
  físico, antes de la suite.
- **Multiselección por modificador no ejecutable en vivo** con
  el harness XTest (los modificadores no llegan a
  `ui.input().modifiers`); en el PC del usuario, con teclado
  real, funciona (U1 lo verificó así).
- **Tecla rápida perdida entre frames** a ~7 fps (Escape
  rápido no cancela el arrastre; Escape mantenido 2 s sí).
- **Búsqueda del panel Proyecto y de la Jerarquía no acepta
  tecleo XTest** (abrir escenas relanzando con `--scene`).
- **Autosave lento** (minutos por detrás de los valores en
  vivo): medir por el Inspector en vivo, no por el archivo.
- **En modo edición de malla (`malla_activa`) el solape
  UI/malla no está guardado**; la vista Game en Play no deriva
  y la Escena en Play no pinta UI (paridad); multi-Canvas: solo
  se usa el primer documento (paridad con GameView).
- **Ctrl+Z/Ctrl+Y con un TextEdit enfocado deshacen el TEXTO**
  por diseño; Ctrl+S NO está bloqueado (ver §2 U9).
- **Quirk de egui_dock al cerrar la pestaña activa** (ver §2
  U9): puede sacar pestañas del estado del dock; reiniciar el
  editor lo restaura.
- **Runtime (Play): la etiqueta del botón se pinta con
  `ui_text.color`** (blanco sobre imagen blanca) y el overlay
  no dibuja en Play por diseño.
- **El checkbox Imán**: su cuadrado no responde al clic en el
  centro bajo XTest (su etiqueta sí); quirk del harness.

## 6. Lecciones del harness (para el próximo frente)

- **Medir por crop con PIL, nunca a ojo**: las lecturas
  visuales van ~20–55 px por encima de la real; las
  coordenadas mostradas no coinciden con los píxeles del
  archivo. Método: recortar la región, escalar 2×/3×, leer la
  coordenada del crop y convertir.
- **Rects del menú superior medidos** (y=9): File 1–36, Edit
  45–83, Assets 92–147, GameObject 156–250 (centro (203,9)),
  Component 259–348, Window 357–421, Help 430–473.
- **El scroll del Inspector se atasca cerca del final** (rueda,
  arrastre de barra y End no avanzan); la navegación con Tab
  mueve el foco y revela los campos de abajo.
- **Las teclas XTest necesitan `xherr.py focus` antes**; el
  arrastre rápido (0.48 s) NO inicia arrastres de dock ni de
  UI — usar arrastre lento con pausas; la excepción es el campo
  2D del popup de color, que responde al arrastre rápido y no
  al clic.
- **El ICD Vulkan cambia de nombre entre reemplazos de VM**
  (`lvp_icd.json` ↔ `lvp_icd.x86_64.json`): siempre `ls` antes
  de la suite y corregir el script. Esta VM: `lvp_icd.json`.
- **El binario del editor se verifica POR CONTENIDO**
  (`strings`/`nm`), nunca por «Finished»; tras un reemplazo de
  VM puede quedar obsoleto aunque cargo diga rc 0.
- **Tras un reemplazo de VM, la suite se lanza una sola vez**
  (dos suites concurrentes se pisan los logs y el lock de
  target) y con `muse.exec` en background (sesión rastreada),
  nunca con `setsid nohup … & disown`.
- **Matar el editor por PID exacto**: el primer PID del `ps`
  es el envoltorio bash, el editor es el segundo.
- **Los presets los ejercen también los tests MCP** (C7): tras
  tocar `create_ui_preset`, `grep background-color` en todo
  `crates/` antes de la suite.
- **El popup de color abre hacia arriba o hacia abajo** según
  la posición del botón; Escape NO lo cierra (clic fuera sí);
  los campos numéricos R/G/B resisten el tecleo; la franja de
  tono es imprecisa (~1–3°/px).
- **egui 0.36.2**: el `ui.interact` registrado más arriba se
  queda con el clic/arrastre (C1c); un TextEdit de una línea
  hace `surrender_focus` con Enter y Escape limpia el foco.
