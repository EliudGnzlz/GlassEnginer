# AUDITORÍA U0b — Interfaz del editor GlassEnginer vs. análisis Unity de Rayo

Documento auditado: `buzon/harness/analisis_interfaz_ui_unity_corroborado.md` (Rayo, 111 líneas; guía de Pablo Monteserín corroborada con la documentación oficial de Unity 6).
Método: cada punto del documento se comprobó contra el código del editor (`crates/glass_editor`, rama `lu/interfaz-editor`, punta `13b2792`). Veredicto por punto: **CONFIRMADO** (existe y se comporta como Unity), **PARCIAL** (existe en parte o con otra forma), **AUSENTE** (no existe), **NO VERIFICADO** (no se pudo comprobar con grep en esta auditoría).

## 1. Mapa visual / layout Default (§1 del análisis)

| Punto Unity | Veredicto | Evidencia GlassEnginer |
|---|---|---|
| 6 paneles + barra superior, mismas posiciones | CONFIRMADO (con 2 diferencias) | Jerarquía izquierda superior, Scene/Game centro, Inspector derecha altura completa, Proyecto inferior, Consola pestaña inferior. Diferencias: (a) Scene y Game comparten UNA pestaña (`ViewportTab`, `active_tab`, viewport.rs:265) — no se ven a la vez, contra la recomendación de Unity de arrastrar Game a un lado; (b) las herramientas viven en una fila de la barra del docking, NO en overlays flotantes dentro de Scene. |
| Herramientas de transformación pasaron a overlays flotantes en Scene (Unity 2021.2+) | AUSENTE | En GlassEnginer siguen en la barra (docking.rs:1470+, `tool_btn` con los 6 modos). No hay sistema de overlays flotantes ni toggle con `Ctrl + \``. |
| Layouts guardados (Default, 2 by 3, Tall, Wide) | CONFIRMADO | `LayoutPreset::{Default, TwoByThree, FourSplit, Wide}` (docking.rs:24) con `apply_preset` y botones en el menú (docking.rs:1380-1381). Nombres propios, no los de Unity. |

## 2. Barra superior y Play Mode (§2.1)

| Punto Unity | Veredicto | Evidencia |
|---|---|---|
| Play, Pause, Step en el centro | PARCIAL | Play (Ctrl+P) y Pause existen en la barra central (docking.rs:1094, :1529-1550, `PlayState::{Edit, Playing, Paused}`). **Step (avanzar 1 frame): AUSENTE** (no hay ningún Step en el crate). |
| Cambios en Play se descartan al pulsar Stop | CONFIRMADO | Play hace snapshot de SceneState (main.rs:6330) y Stop lo restaura (:6420-6421). |
| Playmode tint (teñir la UI en Play) | AUSENTE | Sin ninguna mención en el código. |
| Nube / cuenta | — | No aplicable (sin servicios en la nube). Fuera del frente. |
| Layers (ojo, bloqueo por capa) | AUSENTE | Sin sistema de capas en el editor. Necesita sistema de capas en el motor: fuera de este frente, anotado para decidir con Rayo. |
| Layout (desplegable) | CONFIRMADO | Presets con UI (ver §1). |

## 3. Herramientas y overlays de la Escena (§2.2)

| Punto Unity | Veredicto | Evidencia |
|---|---|---|
| Q View, W Move, E Rotate, R Scale, T Rect, Y Transform | CONFIRMADO | `GizmoMode::{View, Translate, Rotate, Scale, Rect, Transform}` (viewport.rs:147-155) con las mismas teclas y tooltips en la barra (docking.rs:1487+). |
| Toggles Pivot/Center y Local/Global | CONFIRMADO | `PivotMode::{Pivot, Center}`, `CoordSpace::{Global, Local}` con botones en la barra (docking.rs:1496+). |
| Tools Overlay + Tool Settings Overlay (ocultables con Ctrl+`) | AUSENTE | Ver §1. Es el cambio estructural mayor que pide el documento frente al estado actual. |

## 4. Los 6 paneles (§2.3)

**Hierarchy — CONFIRMADO (salvo multiselección).** Árbol, arrastrar un objeto sobre otro crea padre-hijo, botón Group para agrupar y mover/duplicar el conjunto. Multiselección: **AUSENTE** (`selected_entity: Option<u64>`, hierarchy.rs:56) — ya estaba en el inventario U0.

**Scene — PARCIAL.** Seleccionar/mover/rotar/escalar: CONFIRMADO (gizmos 3D con anillos de rotación reales, viewport.rs + gizmo_3d.rs). Snapping: **AUSENTE** (ni rejilla con imán ni vértice con V; ver §6). Gizmo de orientación de ejes (esquina superior derecha): **AUSENTE**. Perspectiva/ortográfica/2D: **AUSENTE** (siempre perspectiva; el Rect [T] cubre edición 2D/UI pero no hay modo 2D ni vista ortográfica).

**Game — PARCIAL.** Comparte pestaña con Scene; no se pueden ver a la vez (ver §1).

**Inspector — PARCIAL.** Candado 🔒: **AUSENTE** (ya estaba en el inventario U0). Reset en Transform: **CONFIRMADO** y exacto — «⟲ Reset» pone posición (0,0,0), rotación (0,0,0) y escala (1,1,1) (inspector.rs:2787-2802). Modo Normal/Debug (⋮ superior): **AUSENTE**.

**Project — PARCIAL.** Favoritos: **CONFIRMADO** (búsquedas por tipo en todo el árbol). Crear assets/carpetas con clic derecho: **CONFIRMADO** (`crear_carpeta`, `crear_escena_en`, `crear_physics_material_en`, `crear_prefab_en`, `TipoCreacion::{Script, Grafo, Material}`). Tamaño de iconos: **PARCIAL** — existe como slider (`tamano_iconos` 0..1, project.rs:2524), NO con `Ctrl + rueda`. Import New Asset: **CONFIRMADO** (`importar_archivo`, + importar paquetes Unity). Open Containing Folder / Show in Explorer: **AUSENTE**.

**Console — PARCIAL.** Filtrar por tipo: **CONFIRMADO** (`filter_info/warn/err`, console.rs:12-14). Collapse: **AUSENTE**. Clear on Play: **AUSENTE**. Error Pause: **AUSENTE**.

## 5. Gestión de ventanas (§2.4)

| Punto Unity | Veredicto |
|---|---|
| Redimensionar arrastrando el borde divisor | NO VERIFICADO (el layout es por presets con áreas fijas; la redimensión por arrastre no se comprobó en esta auditoría). |
| Reubicar / acoplar arrastrando la pestaña | AUSENTE (layout por presets `LayoutPreset` + visibilidad por pestaña `tab_visible`; no hay drag-to-dock). |
| Shift + Space maximizar el panel bajo el cursor | AUSENTE. |
| Recuperar un panel cerrado (Window → General) | PARCIAL (la visibilidad por pestaña existe; no hay menú Window → General). |

## 6. Navegación y snapping (§3)

**Navegación 3D — PARCIAL/CONFIRMADO.**
- Flythrough (botón derecho + WASD + Q/E vertical + Shift acelerar + rueda ajusta velocidad): **CONFIRMADO** — el botón secundario activa el vuelo (viewport.rs:1070), W/S avanza/retrocede, A/D lateral, E/Q sube/baja, Shift ×3 velocidad, la rueda ajusta `fly_speed` (viewport.rs:1622-1650).
- Orbitar un punto (Alt + clic izquierdo): **NO VERIFICADO** (no se encontró el enlace en esta auditoría).
- Pan (Q + arrastrar / botón central): **PARCIAL** — la herramienta Mano [Q] existe para desplazar la vista; el pan con botón central no se verificó.
- Zoom (rueda; Alt + clic derecho): **CONFIRMADO** (rueda acerca al pivote, Alt+rueda desplaza el centro por el rayo, viewport.rs:1042-1051).
- Enfocar objeto (F): **CONFIRMADO** (viewport.rs:1661, «Tecla F: enfocar la entidad seleccionada (estilo Unity)»).
- Duplicar (Ctrl+D): **PARCIAL** — el menú «📋 Duplicate\tCtrl+D» existe y duplica con offset +1.0 en X y nombre « (Clone)» (docking.rs:1105); **el atajo de teclado Ctrl+D no se encontró cableado en el código**.

**Snapping — AUSENTE.** Rejilla con imán (tamaño 1 por defecto, configurable, Ctrl+]/[): **AUSENTE** (ningún snap de rejilla en viewport/gizmo_3d). Vértice (V): **AUSENTE**. Tampoco existe `Ctrl + arrastrar` para snap temporal.

**Color e iluminación plana (§3.3)** — fuera del frente de UI: crear un Material y arrastrarlo existe; los ajustes de Environment Lighting son del motor, no del editor. Anotado, no auditado.

## 7. Tabla de corroboración (§4 del análisis)

Las precisiones de Rayo sobre la guía (herramientas trasladadas a overlays, Y añadida, Pivot/Center, snap desactivado por defecto, zoom con rueda sola, Ctrl+D) son el mapa de este frente: el punto con más peso es el primero — **GlassEnginer aún tiene las herramientas en la barra superior, como Unity 2019, y Unity 6 las tiene en overlays dentro de Scene**. El resto de las correcciones ya están reflejadas en el estado actual (Pivot/Center existe; duplicar por menú existe; el zoom de rueda existe).

## 8. Ajuste del plan U0–U7

El plan (hidden_files/ui_editor_PLAN.md) se ajusta así (los paquetes de implementación esperan la orden de trabajo de Rayo; la auditoría no):

- **U1 multiselección** — sin cambio, sigue primera (base estructural).
- **U2 candado del Inspector** — se le suma el **modo Debug del Inspector** (pequeño, mismo panel).
- **U3 vista ortográfica** — se le suma el **gizmo de orientación de ejes** y completar la **navegación** (órbita Alt+clic, pan con botón central).
- **U4 umbral clic/arrastre 10 px** — sin cambio.
- **U5 overlays** — CRECE: sistema de **overlays flotantes en Scene (Tools + Tool Settings + Grid & Snap) con toggle Ctrl+`**, moviendo las herramientas de la barra al overlay (patrón Unity 6); incluye la corrección del overlay de la GameView.
- **U6 snapping** — NUEVO paquete: rejilla con imán y tamaño configurable + snap a vértice (V) + Ctrl+arrastre temporal.
- **U7 pulidos** — CRECE: Step (1 frame) + Playmode tint, consola (Collapse, Clear on Play, Error Pause), Enter del renombre en línea, warn de variante sin resolver por frame, Inspector de variantes (crudo/resuelto).
- **U8 layout y ventanas** — NUEVO paquete: desplegable Layout en la barra superior (los presets ya existen), arrastre de pestañas para reacoplar, Shift+Space maximizar, Scene y Game lado a lado (arquitectura: dos viewports; decisión de Rayo antes de implementarlo).
- **U9 cierre del frente** — barrido S1–S23 + informe + línea CIERRE.

Fuera del frente (anotado): Layers (necesita sistema de capas en el motor), nube/cuentas, iluminación plana (§3.3).
