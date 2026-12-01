# ANÁLISIS DETALLADO DE LA INTERFAZ (UI) DE UNITY: POSICIÓN, FUNCIÓN Y CORROBORACIÓN OFICIAL (UNITY 6)

**Fuente Analizada:** [Interfaz en Unity 3D — Pablo Monteserín](https://pablomonteserin.com/curso/unity-3d/interfaz/)  
**Corroboración:** Documentación oficial de [Unity 6 Editor Interface](https://docs.unity.com/en-us/engine/6000.6/manual/unity-editor/editor-windows-views-reference), [Scene View Navigation](https://docs.unity3d.com/6000.0/Documentation/Manual/SceneViewNavigation.html), [Position GameObjects](https://docs.unity3d.com/6000.1/Documentation/Manual/PositioningGameObjects.html), [Grid and Snap Overlay](https://docs.unity.com/en-us/engine/6000.0/manual/working-with-scenes/scenes-manage-gameobjects/grid-snapping/grid-and-snap-overlay) y foros de Unity.

---

## 1. MAPA VISUAL DE POSICIÓN (LAYOUT `Default` DE UNITY)

La distribución base de los 6 paneles principales y la barra superior se mantiene idéntica desde Unity 2019 hasta Unity 6, con la única diferencia estructural de que las herramientas de transformación y *snapping* pasaron de la barra superior a los **Overlays flotantes dentro del panel `Scene`**:

```
+-----------------------------------------------------------------------------------------------+
| [1] BARRA SUPERIOR (Toolbar):                                                                 |
|     Izquierda: Cuenta / Cloud / Version Control  |  Centro: [Play] [Pause] [Step]             |
|     Derecha:   [Search]  [Layers (Ojo)]  [Layout (Default)]                                   |
+-------------------+-------------------------------------------------------+-------------------+
| [2] JERARQUÍA     | [3] ESCENA (Scene)   |   [4] JUEGO (Game)             | [5] INSPECTOR     |
| (Hierarchy)       |  +-------------------------------------------------+  | (Derecha, altura  |
|                   |  | [Overlays Unity 6: Tools (Q W E R T Y),         |  |  completa)        |
| Lateral izquierdo |  |  Tool Settings (Pivot/Local), Grid & Snap]      |  |                   |
| superior          |  |                                                 |  | [Candado 🔒]      |
|                   |  |            Viewport 3D / 2D                     |  | [⋮ Normal/Debug]  |
|                   |  +-------------------------------------------------+  |                   |
+-------------------+-------------------------------------------------------+                   |
| [6] PROYECTO (Project)   |   [7] CONSOLA (Console)                        |                   |
| Parte inferior (ocupa ancho izquierdo + central)                          |                   |
+---------------------------------------------------------------------------+-------------------+
```

---

## 2. DESGLOSE ELEMENTO POR ELEMENTO: POSICIÓN Y FUNCIÓN

### 2.1 Barra de Herramientas Horizontal Superior (`Toolbar`)
*   **Posición:** Franja horizontal en el borde superior de toda la ventana del Editor.
*   **Elementos y Funciones:**
    1.  **Controles de `Play Mode` (Centro):** Botones de *Play*, *Pause* y *Step* (avanzar 1 frame).
        *   *Regla crítica:* Todo cambio hecho en el Inspector o en la Escena mientras *Play Mode* está activo **se descarta automáticamente al pulsar Stop**.
        *   *Truco visual de seguridad:* `Edit → Preferences → Colors → Playmode tint` permite teñir toda la interfaz (ej. en rojo o naranja) durante *Play Mode* para no olvidar que estás en modo prueba.
    2.  **Icono de la Nube / Cuenta (Izquierda/Derecha según versión):** Acceso a los servicios en la nube de Unity (*Unity Cloud / Services / Version Control*).
    3.  **Desplegable `Layers` (Penúltimo a la derecha):** Controla la visibilidad (icono del ojo) y bloqueo de selección de cada capa en la `Scene View`. Si desactivas el ojo de la capa `Default`, los objetos de esa capa desaparecen visualmente del editor.
    4.  **Desplegable `Layout` (Último a la derecha):** Cambia entre distribuciones guardadas (`Default`, `2 by 3`, `Tall`, `Wide`) o restaura los paneles si los desordenaste.

### 2.2 Herramientas de Transformación y Overlays de la Escena
*   **Posición:** En Unity 2019–2020 (como muestra la guía original) estaban en la **esquina superior izquierda de la Toolbar**; a partir de Unity 2021.2 y **Unity 6**, viven en el **`Tools Overlay`** (lateral izquierdo dentro de la `Scene View`) y el **`Tool Settings Overlay`** (parte superior de la `Scene View`), ocultables/mostrables con **`Ctrl + \``** ([Overlays](https://www.foundations.unity.com/patterns/overlays)).
*   **Herramientas y Atajos:**
    *   **`Q` — `View / Hand Tool` (*Span view*):** Desplaza lateralmente la cámara de la escena haciendo clic y arrastrando.
    *   **`W` — `Move Tool`:** Muestra 3 flechas (X rojo, Y verde, Z azul) para trasladar el objeto por ejes o planos.
    *   **`E` — `Rotate Tool`:** Muestra 3 anillos para rotar el objeto en 3D.
    *   **`R` — `Scale Tool`:** Muestra cubos en los ejes para escalar proporcionalmente (centro) o por eje individual.
    *   **`T` — `Rect Tool`:** Escala un objeto desde una sola cara/borde en una dirección (esencial en 2D y UI).
    *   **`Y` — `Transform Tool` *(añadida en versiones modernas)*:** Combina Mover + Rotar + Escalar en un único gizmo simultáneo.
    *   **Toggles `Pivot / Center` y `Local / Global`:** Cambian si el manejador se dibuja en el origen real (`Pivot`) o en el centro geométrico (`Center`), y si los ejes siguen la rotación del objeto (`Local`) o del mundo (`Global`).

### 2.3 Los 6 Paneles Principales del Editor

| Panel | Posición en `Default` | Función Principal | Controles y Funciones Detalladas |
| :--- | :--- | :--- | :--- |
| **`Hierarchy` (Jerarquía)** | Lateral izquierdo superior | Lista en árbol de todos los `GameObject` activos en la escena abierta. | • Arrastrar un objeto sobre otro crea relaciones **padre-hijo** (el hijo hereda posición, rotación y escala del padre).<br>• Permite agrupar piezas (ej. las patas y tablero de una mesa bajo un padre común) para duplicar o mover el conjunto entero. |
| **`Scene` (Escena)** | Centro (pestaña principal) | Espacio visual interactivo 3D/2D para construir niveles y manipular objetos. | • Permite seleccionar, mover, rotar, escalar y hacer *snapping*.<br>• Incluye el gizmo de orientación de ejes (esquina superior derecha del viewport) para alternar entre perspectiva 3D, ortográfica y modo 2D. |
| **`Game` (Juego)** | Centro (pestaña junto a `Scene`) | Vista exacta que verá el jugador a través de las cámaras activas del juego. | • Por defecto comparte espacio en pestañas con `Scene`.<br>• **Buena práctica recomendada:** Arrastrar la pestaña `Game` a la derecha del panel `Project` (o dividir el centro) para ver `Scene` y `Game` al mismo tiempo. |
| **`Inspector`** | Lateral derecho (altura completa) | Muestra y permite editar todos los componentes y propiedades del objeto o asset seleccionado. | • **Candado (`🔒`, esquina superior derecha):** Bloquea el Inspector en el objeto actual aunque hagas clic en otros objetos (muy útil para arrastrar múltiples referencias a una lista).<br>• **Menú `⋮` → `Reset` en `Transform`:** Devuelve posición a `(0,0,0)`, rotación a `(0,0,0)` y escala a `(1,1,1)`.<br>• **Modo `Normal` vs `Debug` (`⋮` superior):** `Debug` expone variables privadas no serializadas en vivo ([Manage the Inspector](https://docs.unity.com/en-us/engine/6000.5/manual/unity-editor/editor-windows-views-reference/using-the-inspector/inspector-options)). |
| **`Project` (Proyecto)** | Parte inferior (izquierda y centro) | Explorador de archivos y carpetas del proyecto (`Assets/` y `Packages/`). | • Un **Asset** es cualquier archivo individual (audio, imagen, vídeo, modelo 3D, script); un **Package** es un conjunto empaquetado de assets.<br>• Permite marcar **Favoritos**, crear nuevos assets/carpetas con clic derecho y escalar el tamaño de los iconos con **`Ctrl + rueda del ratón`**.<br>• **`Import New Asset`:** Importa 1 solo archivo creando una copia dentro de `Assets/`.<br>• **`Open Containing Folder` / `Show in Explorer`:** Abre la carpeta real en Windows/Linux para pegar archivos masivamente (Unity los detecta e importa automáticamente). |
| **`Console` (Consola)** | Parte inferior (pestaña junto a `Project`) | Registro en tiempo real de mensajes de `Debug.Log`, advertencias (amarillo) y errores de compilación/ejecución (rojo) de los scripts C#. | • Permite filtrar por tipo de mensaje, colapsar mensajes repetidos (`Collapse`), limpiar al iniciar Play (`Clear on Play`) y pausar el juego automáticamente al ocurrir un error (`Error Pause`). |

### 2.4 Reglas Globales de Gestión de Ventanas y Paneles
*   **Redimensionar:** Arrastrar el borde divisor entre dos paneles.
*   **Reubicar / Acoplar (*Docking*):** Arrastrar la pestaña del panel y soltarla en cualquier borde o encima de otro panel.
*   **Maximizar / Minimizar panel bajo el cursor:** **`Shift + Space`** (funciona en casi todos los paneles principales).
*   **Recuperar un panel cerrado:** Menú superior **`Window → General`** (o restaurando el `Layout` desde la barra superior).

---

## 3. NAVEGACIÓN EN LA `SCENE VIEW` Y `SNAPPING`

### 3.1 Controles de Navegación 3D ([`Scene view navigation`](https://docs.unity3d.com/6000.0/Documentation/Manual/SceneViewNavigation.html))
*   **Mirar alrededor / Modo Vuelo (*Flythrough* — solo en Perspectiva 3D):** Mantener **botón derecho del ratón** + mover ratón para girar la vista; combinar con **`W, A, S, D`** (avanzar/retroceder/lateral), **`Q` / `E`** (bajar/subir verticalmente) y **`Shift`** (acelerar velocidad).
*   **Orbitar un punto:** **`Alt + clic izquierdo + arrastrar`** (requiere vista 3D).
*   **Desplazar plano (*Pan*):** Tecla **`Q`** + arrastrar con clic izquierdo, o arrastrar con el **botón central (rueda)** del ratón.
*   **Zoom:** **Rueda del ratón** (o `Alt + clic derecho + arrastrar`).
*   **Enfocar objeto (*Frame Selected*):** Seleccionar objeto y pulsar **`F`** (acerca y centra la cámara en ese objeto; `Shift + F` hace que la cámara siga al objeto si se mueve).
*   **Duplicar objeto:** **`Ctrl + D`** (atajo directo oficial) o `Ctrl + C` seguido de `Ctrl + V`.

### 3.2 Sistema de `Snapping` (Ajuste Preciso)
1.  **Snapping a Rejilla (*World Grid Snapping*):**
    *   Se activa pulsando el **icono del imán** en el `Grid and Snap Overlay` (se ilumina en azul al activarse).
    *   Tamaño de rejilla por defecto: `1` unidad (1 metro). Se configura en la flecha junto al botón de rejilla o en `Edit → Grid and Snap Settings…`, y se puede aumentar/reducir rápidamente con `Ctrl + ]` / `Ctrl + [` ([Grid and snap shortcuts](https://docs.unity3d.com/6000.2/Documentation/Manual/GridShortcuts.html)).
2.  **Snapping a Vértice (*Vertex Snapping*):**
    *   Con el objeto seleccionado y la herramienta `Move (W)`, mantén pulsada la tecla **`V`**, pasa el cursor sobre el vértice de origen del objeto, haz clic y arrastra hasta pegarlo exactamente sobre cualquier vértice de otro objeto de la escena.

### 3.3 Color e Iluminación Plana en Escena (Nota de la Guía)
*   Para colorear un objeto 3D se crea un **Material** (`Create → Material`) y se arrastra sobre el objeto.
*   Para ver colores planos y nítidos sin sombras oscuras ambientales (útil en prototipado o estética estilizada): **`Window → Rendering → Lighting → Environment → Environment Lighting`** → cambiar `Source` a **`Color`** y `Ambient Color` a **blanco puro (`#FFFFFF`)**.

---

## 4. TABLA DE CORROBORACIÓN: GUÍA DE PABLO MONTESERÍN VS. DOCUMENTACIÓN OFICIAL DE UNITY 6

Al contrastar cada afirmación de [la guía original](https://pablomonteserin.com/curso/unity-3d/interfaz/) con la documentación oficial de Unity 6 y los foros técnicos, encontramos estas precisiones clave:

| Punto de la Guía Original | Estado | Corroboración Oficial (Unity 6) y Precisión Técnica |
| :--- | :---: | :--- |
| Posición y función de los 6 paneles (`Hierarchy`, `Scene`, `Game`, `Inspector`, `Project`, `Console`) | **Confirmado** | Siguen exactamente en las mismas posiciones del layout `Default` en Unity 6 ([Editor windows reference](https://docs.unity.com/en-us/engine/6000.6/manual/unity-editor/editor-windows-views-reference)). |
| Herramientas `Q W E R T` y botón de Imán en la barra superior | **Actualizado** | En Unity 2021.2+ y Unity 6 **se trasladaron dentro de la `Scene View`** como *Overlays* (`Tools` y `Grid and Snap`). Además se añadió la tecla **`Y`** (*Transform Tool* combinada). |
| *"Nubecita: solo para cuentas Pro"* | **Impreciso / Obsoleto** | Los servicios de Unity Cloud / Unity Version Control tienen **plan gratuito** para usuarios *Personal*; no son exclusivos de cuentas Pro. |
| *"El manejador está siempre en el centro del objeto y no podemos cambiarlo"* | **Impreciso** | Unity permite alternar entre **`Pivot`** (origen real de la malla, que puede estar en los pies o una esquina) y **`Center`** (centro geométrico) en el `Tool Settings Overlay` ([Position GameObjects](https://docs.unity3d.com/6000.1/Documentation/Manual/PositioningGameObjects.html)). Además, el pivote sí puede reubicarse usando un `GameObject` padre vacío o con ProBuilder (`Set Pivot`). |
| *"Por defecto los objetos se desplazan siempre ajustándose a una rejilla 3D"* | **Impreciso** | Por defecto el *Grid Snapping* automático está **desactivado** (movimiento libre continuo). Solo se ajusta a la rejilla al activar el botón del imán o manteniendo pulsado `Ctrl` al arrastrar ([GridSnap](https://docs.unity3d.com/6000.2/Documentation/Manual/GridSnap.html)). |
| *"Zoom en Scene: `Ctrl + ruedita del ratón`"* | **Confusión menor** | En la `Scene View` el zoom es **solo con la rueda del ratón** (sin `Ctrl`). `Ctrl + rueda` es el atajo para cambiar el tamaño de los iconos dentro del panel **`Project`**. |
| *"Duplicar con `Ctrl+C`, `Ctrl+V`"* | **Confirmado (con mejora)** | Funciona, pero el atajo estándar en producción es **`Ctrl + D`** (duplica en un solo paso en la misma jerarquía). |
| Candado del Inspector, `Shift+Space`, `Play Mode Tint`, `Vertex Snapping (V)` y `Reset` en `Transform` | **Confirmado 100%** | Siguen funcionando exactamente igual en Unity 6 y son prácticas estándar recomendadas por Unity. |
