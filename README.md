# GlassEnginer

GlassEnginer está inspirado en la forma de trabajar de Unity — su API en C#, su editor por paneles y su flujo de escenas y componentes — pero no persigue el fotorrealismo: su dirección de arte es la composición estilizada, con PBR de criterio y acabado toon/cartoon, donde la legibilidad y el estilo van por encima del realismo.

Está pensado para flujos procedurales: generar y borrar grandes cantidades de objetos en tiempo real, creando y regenerando mundos repetidamente sin grandes cargas de memoria ni de procesos. Medido con la escalera de spawn/despawn de esferas (informe completo en `INFORME_ESFERAS.md`): **1.000.000 de entidades generadas en ~134 s y borradas en ~141 s, con un pico de ~2,5 GB de RAM y sin fugas entre ciclos**; 100.000 entidades con física dinámica sostenidas en la misma prueba.

Es open source: núcleo en Rust con render Vulkan 1.3, scripting en C# y un MCP nativo como vía principal de trabajo con IA.

Versión actual: **0.10.25.132-beta**.

## Descargar el Launcher

El Launcher es la puerta de entrada al motor: estilo Hub antiguo de Unity (tema claro), con los proyectos en cuadrícula de tarjetas. Funciona **siempre offline**; internet solo se usa para descargar el motor y sus actualizaciones, y para la comunidad.

- **Última versión:** [GlassEnginer v0.10.25.132-beta](https://github.com/EliudGnzlz/GlassEnginer/releases/tag/v0.10.25.132-beta) (beta; Hub 0.3.2), marcada como Latest en GitHub, donde se conservan solo la última release y la anterior ([v0.10.25.131-beta](https://github.com/EliudGnzlz/GlassEnginer/releases/tag/v0.10.25.131-beta)). El Hub tiene además su propia release, [hub-v0.3.2](https://github.com/EliudGnzlz/GlassEnginer/releases/tag/hub-v0.3.2): es el camino por el que un Hub ya instalado recibe las mejoras del propio Hub.
- **Windows x64:** el instalador `.exe` de la release — instala el Hub y siembra el motor incluido.
- **Linux x64:** la AppImage portable del Hub, o el paquete `GlassEnginer-Launcher-0.10.25.132-beta-linux-x64.zip` (ese zip es el que usa la actualización desde el propio Hub).
- **El motor por separado:** los paquetes `GlassEnginer-Engine-0.10.25.132-beta-windows-x64.zip` y `GlassEnginer-Engine-0.10.25.132-beta-linux-x64.zip` son el motor gestionado (el editor `glass_app`, los scripts C# y los assets): los descarga e instala el Hub al actualizar el motor; bajarlos a mano solo hace falta para una instalación manual.
- Junto a los paquetes se publica `checksums.txt` con sus **SHA-256**: el propio Hub comprueba las versiones nuevas contra estos Releases y **solo instala si el hash coincide**.
- Requisitos: un driver con Vulkan 1.3; el runtime de .NET 8 que necesitan los scripts C# lo comprueba el propio Hub y avisa si falta.

## Qué es

Sistemas implementados hoy, verificados en el código:

### Render

- Render PBR con importación de glTF.
- Culling por frustum.
- Texturas BC con compresión en GPU.
- Sombras puntuales en atlas —4 cubos— y sombras de sol con PCF.
- Sombras puntuales sin espejar (0.10.25.83): la sombra de una luz Point/Spot ya no sale del lado de la luz; la fórmula planar de profundidad está ahora en las cuatro variantes del shader PBR y la proyección de los cubos usa el signo correcto.
- Luz Area de verdad (0.10.25.83): ya no es una Point con otro nombre — el emisor es el rectángulo (ancho × alto), solo emite por su cara frontal y su brillo escala con el ángulo sólido que subtiende, así que el charco sale alargado según el rectángulo.
- Rotación X como en Unity (0.10.25.84): un valor positivo en X ya apunta hacia abajo, como en Unity (antes era al revés: −55° apuntaba abajo). Las escenas guardadas se migran solas al cargar (formato v2) y las del repositorio ya vienen migradas, así que nada cambia de aspecto.
- El Inspector ya conoce las primitivas integradas (cube, sphere, capsule, cylinder, plane): una esfera o un plano ya no avisan «ese modelo no está en assets».
- Sombras correctas también en la vista de escena del editor (las cascadas se ajustan a la cámara que mira, sin la cuña que salía al mover la vista), y luces Point/Spot/Area con interruptor de sombras propio: nacen encendidas como en Unity, con casilla en el Inspector y `Light.castShadow` en la API de C#. La luz direccional también obedece su interruptor: con «Proyecta sombra» apagado, el sol deja de proyectar (antes el flag se ignoraba y la sombra salía siempre).
- Niebla.
- Post-procesado HDR con ACES, bloom y viñeta.
- Ciclo día/noche en tiempo real.
- Bake de lightmaps v1.
- Portales en vivo, con cruce e impulso conservado.

### Compatibilidad Unity / NeoFPS

- Lote AppImage sin libfuse del sistema (0.10.25.132): la AppImage de Linux se empaqueta con appimagetool actual y runtime type2 estático con FUSE3 dentro (SHA-256 fijados y comprobación post-pack sin `libfuse.so.2`), así que ya no pide `libfuse.so.2` del sistema en distros modernas; solo necesita `fusermount`/`fusermount3` del equipo. Peces DeepSeek NO APTO por falso negativo de la comprobación (`grep -q` con pipefail), corregido de raíz y reauditoría DeepSeek + Claude APTO; CI main 52153477396 success. Deuda declarada: falta retest físico limpio de la .132 (AppImage arrancando sin libfuse2 y regresión NeoFPS).
- Lote StateMachineBehaviour real (0.10.25.131): callbacks OnStateEnter/Update/Exit y de máquina se invocan de verdad como Unity, `GetBehaviour<T>`/`GetBehaviours<T>` reales con instancias y campos serializados, importador `m_StateMachineBehaviours`; peces DeepSeek + Claude APTO tras reauditoría única, CI main 52140454079 success, 2.671 tests 0 fallos, sonda E2E ejecutada en CI. Deuda declarada: metadatos del Animator sin caché, máquinas sin `full_path` sin callbacks de máquina; falta retest físico limpio de la .130/.131; la AppImage de Linux sigue pidiendo `libfuse.so.2` del sistema (corrección preparada, pendiente de publicar) — si falta, usar el zip o `./GlassEnginer-Launcher-….AppImage --appimage-extract-and-run`.
- Lote abiertos blink, recarga y cursor (0.10.25.130): `[SerializeReference]` polimórfico general como Unity (el importador expande `references.RefIds` y C# desenvuelve el sobre `{rid,type,data}` solo con contexto), con lo que el grafo de movimiento de Animator nace con sus parámetros y el módulo polimórfico de recarga ya no nace vacío; `Animator.SetVector/GetVector` por nombre y hash con almacén nativo. Sonda E2E en CI: vector `blinkTarget (1,2,3)` encontrado y recarga medida 30/60 → 29/60 tras disparo → 30/59 tras recarga, 2.663 tests sin fallos. Log exacto de cursor/grab/winit al cambiar estado, mismos campos que el MCP `glass_input_state`. Deuda declarada: falta retest físico limpio con NeoFPS real de blink sin ERROR y contador en el paquete; la AppImage de Linux sigue pidiendo `libfuse.so.2` del sistema (corrección preparada, pendiente de publicar) — si falta, usar el zip o `./GlassEnginer-Launcher-….AppImage --appimage-extract-and-run`.
- Lote cierre reporte .127, Canvas/DDOL y layout por fases (0.10.25.129): presupuesto de carga por frame contra la congelación de DemoFacility, foco real de ventana para entrada/ADS, reset de estáticos de usuario entre Play y Play, overrides huérfanos y LightingData/PPSv2 convertidos, StringToHash CRC32 como Unity; fase Canvas en Edit y Play con `Canvas.willRenderCanvases` y registro DontDestroyOnLoad consultable; layout UI completo por fases (Horizontal/Vertical/Grid por eje, orden Unity bottom-up/top-down, fitters reales) con sonda E2E de dorados con asserts en CI. Deuda declarada: la AppImage de Linux sigue pidiendo `libfuse.so.2` del sistema (corrección preparada, pendiente de publicar) — si falta, usar el zip o `./GlassEnginer-Launcher-….AppImage --appimage-extract-and-run`; 1 ERROR blink-target de Animator persiste.
- Lote generación de escena y teardown (0.10.25.128): identidad completa de scripts (generación de escena monótona de proceso + ocurrencia, sincronizada Rust↔C#, claves de generación obsoleta rechazadas), pipeline único teardown-antes-de-sustituir para LoadScene, abrir escena, prefab, New Scene, undo/redo y Stop, con supervivientes DontDestroyOnLoad explícitos y la escena saliente viva durante OnDisable/OnDestroy; Play entra con instancias frescas (sin estado de Edit), destroy transaccional que solo olvida lo confirmado muerto, asignador único de identidad para spawn/Instantiate y sonda E2E real Rust+CoreCLR+C# de Play-Stop-Play y escenas con ids solapados. Observabilidad de congelación: log de Play en la primera línea, marcas de fase en frames lentos, fences con timeout y log, y decodificación de lightmaps con LUT sRGB. Deuda declarada: estáticos de usuario sin domain reload entre Play y Play; la AppImage de Linux sigue pidiendo `libfuse.so.2` del sistema (corrección preparada, pendiente de publicar) — si falta, usar el zip o `./GlassEnginer-Launcher-….AppImage --appimage-extract-and-run`.
- Lote lightmaps y entrada (0.10.25.127): atlas de lightmap importados se resuelven también bajo `Assets/` con mayúscula en proyectos tipo Unity y contra la raíz del proyecto, con publicación al cambiar de escena en el editor (MCP/Project/SceneManager) y conversión de atlas EXR de Unity a PNG lineal; retest físico NeoFPS: FiringRange 9 atlas/946 entidades y DemoFacility 57 atlas/661 entidades, 0 ERROR en ambos. Play enfoca la ventana como Unity (Application.isFocused y OnApplicationFocus, reset al perder foco), con observabilidad de foco/grab de cursor en MCP y contadores winit.
- Lote Error Pause, contador y ciclo de vida (0.10.25.126): Error Pause como Unity (solo pausa por errores de script y apagado por defecto; los diagnósticos internos del motor se ven en la Consola sin pausar Play), el texto UI sincroniza de verdad con el pintado nativo (contador de munición refresca al disparar y recargar: 28 → 22 → 30 medido), la máscara UI vuelve al atlas propio al limpiar imágenes (0 errores de validación Vulkan VUID-vkCmdDraw-None-08114 en físico de 90 s), y los scripts normales ya no despiertan en Edit como en Unity (solo Play o ExecuteAlways; 0 «not hosted» y corrutina corriendo en Play). Pitch de MinimalCharacter medido a ambos topes (89°/−79°) con Escape liberando el cursor y clic re-capturando.
- Lote HUD, ciclo de vida y lightmaps (0.10.25.125): texto TMP (TextMeshProUGUI) deriva a UI nativa con valores numéricos, CanvasGroup real con alfa e interacción como Unity y pivot Y de RectTransform estirado correcto (contador de munición en pantalla), el jugador prefab se instancia tras recargar/cambiar de escena y tras Stop → Play, Stop ya no reinstancia todos los scripts, cursor capturado en Play, la Consola muestra los WARN/ERROR reales del log, RuntimeInitialize corre con el ensamblado cargado antes de la secuencia, y lightmaps importados multi-atlas completos (LightingData aplicado a entidades, texture array y SSBO; DemoFacility 661/661 renderers con 57 atlas). MCP nativo con 114 herramientas (glass_lightmap_info). Deuda declarada: UV2 generado por Unity y HDR de lightmap recortado a sRGB8.
- Lote de prueba limpia NeoFPS (0.10.25.124): resolución de scripts en importación fresca (1.571 tipos cargables, fachada C# vigente y DLL de scripts validado), cielo procedural con la rotación importada correcta, prefabs por GUID contra el proyecto abierto, flancos de input de toques cortos como Unity, variantes de prefab con anidados y descendientes de instancias anidadas (ópticas, arma intercambiable y HUD convierten), panel Proyecto/Favoritos con fila completa y Enter con foco de la vista, y base de lightmaps importados (EXR half/PIZ y UV2 de FBX/GLB al shader). El muestreo multi-atlas entró en la .125; queda el UV2 generado por Unity.
- Abrir escenas desde el editor (0.10.25.123): doble clic en Favoritos → Escenas y en el panel Proyecto carga la escena (detección propia con ventana amplia y conteo de pulsaciones por frame, sin depender del doble clic de egui en máquinas lentas), con «Abrir escena» en el menú contextual y Enter sobre la escena seleccionada; la ruta padre de la vista rápida ya no se queda los clics de la fila. Incluye el lote tras la .122: cámara Game por depth como Unity, física que respeta activeInHierarchy y avisos Vulkan del pase HDR corregidos.
- NeoFPS visual como en Unity (0.10.25.122): entorno visible en Game (un Collider sin Renderer ya no se dibuja, como en Unity), skybox procedural importado de RenderSettings, post-proceso PPSv2 real (ColorGrading HDR, Bloom, Vignette), luces baked de Unity sin evaluar en runtime, stencil de miras BIRP con cristal transparente y retícula roja visible dentro del cristal al apuntar (224 píxeles medidos en ADS), orden transparente back-to-front por distancia y grupos instanciados en orden de cola Unity. Importador: m_Materials completo por submesh, texturas SingleChannel con alfa desde gris, mallas builtin de Unity (Cube/Cylinder/Sphere/Capsule/Plane/Quad), Mesh.colors32/colors con clon GPU por instancia y carga perezosa de modelos (apertura medida de 396 s a 85 s). Editor: Camera Preview tipo Unity en Escena, Game solo acoplado y etiquetas de luz solo en la seleccionada.
- NeoFPS limpio sin errores (0.10.25.121): reimportado desde cero, en DemoFacility spawnea, camina, corre, se agacha, salta, mira, dispara con impacto y recarga (cargador 29→30 medido) con cero errores. Capacidades generales: SetActive propaga OnEnable/OnDisable a todo el subárbol como Unity, los componentes de código creados antes de Play despiertan al jugar, el reloj de simulación usa el dt real entre frames capado por maximumDeltaTime, flancos Input System por transición de estado y herramienta MCP glass_input_state (113 herramientas).
- NeoFPS jugable básico medido (0.10.25.120): en DemoFacility el popup previo aparece, el clic en Spawn crea el personaje, se mueve con W, queda apoyado en el suelo y dispara con consumo de munición medido por el camino real. El hito se apoya en capacidades generales del motor: clon de asset activo como Unity, materialización síncrona de campos serializados, UI uGUI derivada para pintado y clics, fachada UnityEngine.InputSystem con acciones y bindings reales, conversor de clases de script por MCP, MeshCollider desde m_Mesh aunque no haya renderer, Instantiate síncrono e Input de ratón completo.
- Excepciones C# ya no tumban el proceso (0.10.25.118): el host instala una altstack de 1 MiB para el handler SIGSEGV de CoreCLR; la heredada (~SIGSTKSZ) desbordaba al despachar la excepción y un NullReferenceException capturable mataba Play. Medido en DemoFacility: las excepciones se capturan y Play sigue.
- Raycast como Unity (0.10.25.118): DefaultRaycastLayers=-5 en las sobrecargas sin máscara, IgnoreRaycastLayer, queriesHitTriggers/queriesHitBackfaces y QueryTriggerInteraction reales, Linecast/LinecastNonAlloc y sobrecargas Ray, origen dentro de un collider no se detecta, barycentricCoordinate/triangleIndex en mallas; pipeline de consultas cacheada (sin reconstruir el BVH por rayo) y buffers reutilizables NonAlloc de verdad.
- Audio/UI funcionales (0.10.25.118): AudioSource aplica mute, volumen/pausa del AudioListener, ganancia del grupo de mixer, atenuación por distancia (min/maxDistance, rolloff), tiempo real y PlayDelayed; CanvasScaler calcula scaleFactor, GraphicRaycaster/PhysicsRaycaster hacen hit-test real y los layout groups/ContentSizeFitter colocan los hijos de verdad.
- Play de NeoFPS sin caída (0.10.25.117): Instantiate clona también los componentes añadidos por código, handshake de la tabla de callbacks FFI y bool de 1 byte en la frontera; sincronización física→escena de cuerpos cinemáticos, referencias serializadas a prefabs y clones remapeadas, RectTransform/CanvasGroup/UnityEvent serializado.
- uGUI integrado completo (0.10.25.117): el importador reconoce los scripts integrados de Unity por guid fijo y, en DLL integrada, por fileID (EventSystem, StandaloneInputModule, Text, Image, Button, ScrollRect, Mask, InputField, RawImage, Slider, LayoutElement, ContentSizeFitter, GraphicRaycaster, CanvasScaler, AspectRatioFitter, layout groups y TextMeshProUGUI), con las jerarquías reales de Unity en la fachada (UIBehaviour/Selectable/MaskableGraphic).
- GetComponents/GetComponentInChildren materializan el componente declarado en escena como GetComponent, y activeInHierarchy recorre la cadena de padres: un hijo de una raíz inactiva ya no despierta antes de la activación. Filtros de audio y Trail/LineRenderer nativos entran como componentes importados.
- Medido en esta VM (lavapipe): MinimalCharacter se mueve en Play (posición y giro medidos) y DemoFacility sobrevive en Play con el personaje y las armas spawneados; el disparo real en DemoFacility queda pendiente de medir en hardware real por el tiempo de frame del render por software.

### Física

- Rigidbody y CharacterController de la API de Unity, completos (0.10.25.85): las 27 propiedades y los métodos de Rigidbody (AddForce con los cuatro ForceMode, AddTorque, MovePosition/MoveRotation, SweepTest, Sleep/WakeUp, centro de masa e inercia, capas include/exclude) y el CharacterController entero (Move/SimpleMove, isGrounded, velocity, collisionFlags y OnControllerColliderHit con el controlador y el rigidbody del impacto). Ambos se obtienen con GetComponent sobre los cuerpos y personajes autorados en la escena. Con esta pieza, la medición de NeoFPS sube de 220 a 458 scripts convertidos de 976.
- Capas, máscaras y triggers.
- Eventos de contacto expuestos a C#.
- Colliders compuestos y de malla.
- Consultas de raycast, sphere, capsule y overlap.

### Audio

- Buses Master, Music y SFX.
- Ducking.
- Oclusión por rayo.

### Animación

- Animator con FSM y blend tree 1D.
- Skinning por GPU.

### UI

- Canvas con anclas.
- Canvas Scaler.
- Grupos de layout.
- Interfaz del editor estilo Unity: Escena y Juego lado a lado con dos viewports, layouts guardados (preset «2 by 3» con divisor arrastrable, maximizar con Mayús+Espacio), panel de herramientas con iconos y tooltips, atajos en el menú Editar, y Canvas que se crea desde GameObject → UI → Canvas con sus pestañas auto-abiertas.
- Tarjetas del Inspector con presentación de Unity: cada componente con su banda de cabecera propia, el icono en su casilla separada del título, tarjetas que nacen abiertas, etiquetas en columna fija (los controles de todas las filas arrancan en la misma x) y botón visible de opciones (⋮) en cada cabecera, además del clic derecho.
- Atributos de script funcionales en el Inspector: la tarjeta de cada script pinta sus campos serializados reales (primitivos, enums, vectores, colores, listas y objetos anidados) y los atributos de Unity dejan de ser decorativos: `[HideInInspector]` (se guarda y se aplica, no se pinta), `[Header]`, `[Tooltip]`, `[Range]` con deslizador, `[Min]`, `[Space]`, `[Multiline]`/`[TextArea]`, `[ColorUsage]` con alfa/HDR, `[RequireComponent]` (añade solo el componente exigido), `[AddComponentMenu]` (rutas propias en Añadir Componente), `[ContextMenu]` (métodos invocables desde el menú de la tarjeta), `[HelpURL]`, `[ExecuteInEditMode]`/`[ExecuteAlways]` (el script corre sin entrar en Play), `[SelectionBase]` y `[RuntimeInitializeOnLoadMethod]`.
- Salir de Play restaura la escena autorada de verdad: la foto de la escena se toma antes del primer tick de los scripts, no al final del primer frame — lo que un script crea al arrancar (un generador que spawnea cientos de piezas) ya no se cuela en la foto ni vuelve al Detener.
- Modo Wireframe por malla que funciona: la casilla del Mesh Renderer dibuja la malla por sus aristas con su color (pipeline de líneas real, POLYGON_MODE_LINE), en el editor y en el juego; la malla sigue proyectando su sombra, y en dispositivos sin el modo de líneas se dibuja rellena como siempre.
- Tras importar un paquete, el editor ya no pasa minutos reprocesando lo que él mismo escribió: los eventos repetidos del vigilante de recursos se deduplican y una recarga cuyo archivo no cambió de contenido se salta entera (sin parsear ni volver a subir el modelo).
- La fachada C# gana los eventos de Unity de verdad (`UnityEngine.Events`: UnityEvent, UnityAction y oyentes persistentes), primera pieza del frente que cierra los huecos que frenaban al convertidor: NeoFPS pasa de 93 a 108 scripts convertidos por el camino real, y los scripts que usan eventos quedan detenidos solo por su siguiente causa pendiente.
- La fachada gana también `AudioClip` de verdad: el clip de un AudioSource es el recurso de Unity (se le sigue pudiendo asignar el nombre, como siempre en este motor) y su duración, muestras, canales y frecuencia son los reales del audio ya decodificado por el motor; llegan `PlayOneShot` y `PlayClipAtPoint` con el clip como recurso.
- La fachada gana `LayerMask` de verdad: la máscara de capas de 32 bits de Unity, con sus nombres integrados (Default, TransparentFX, Ignore Raycast, Water, UI), `GetMask`/`NameToLayer`/`LayerToName` y las sobrecargas de `Physics.Raycast` con máscara — el rayo solo golpea las capas de la máscara, filtrado por el propio mundo de física del motor (comprobado en el editor: con la máscara de una capa, el rayo salta el primer objeto y golpea el de detrás).
- La fachada gana los tipos de valor enteros de Unity: `Vector2Int`, `Vector3Int` y `Color32`, con sus operadores, conversiones con los tipos de coma flotante y su conversión desde los datos serializados de la escena (también en listas y arreglos); `Mathf` gana `FloorToInt`/`CeilToInt`/`RoundToInt`. Son los tipos que declaran las interfaces de guardado de NeoFPS (comprobado en el editor: los campos de los tres tipos llegan a los scripts con el valor exacto de la escena).
- La fachada gana `ScriptableObject` de verdad: la clase de los activos de datos de Unity, con `CreateInstance` en sus dos formas (que dispara `OnEnable`), su ciclo `OnEnable`/`OnDisable`/`OnDestroy` y `hideFlags` en todo `UnityEngine.Object` con el enum `HideFlags` de Unity. Es la base del sistema de grafos de movimiento de NeoFPS: NeoFPS pasa de 110 a 125 scripts convertidos por el camino real (comprobado en el editor: un script creó en Play un ScriptableObject con `CreateInstance` y leyó su nombre, su campo y su `OnEnable` exactos).
- La fachada gana la jerarquía de `Transform` de verdad y las piezas que pedía el generador de mazmorras: la posición pasa a ser la de mundo cuando hay padre (con `localPosition`, `parent`, `SetParent` conservando el mundo, `childCount`, `GetChild`, `Find` por ruta y `GetComponentsInChildren` que encuentra los scripts vivos de los descendientes, todo apoyado en un puente nuevo con el motor que además trae el nombre real de cada entidad), `UnityEngine.Random` con semilla, `Bounds` y `Collider.bounds`, `Physics.OverlapBox` con la caja orientada de verdad (el mundo de física la evalúa girada, no como una caja recta), `Instantiate` con padre y los operadores de `Color`. El censo de control convierte entero: el generador de mazmorras pasa de 4 a 12 de 12 scripts, y NeoFPS de 125 a 135 (comprobado en el editor: un hijo girado por su padre cae en su sitio de mundo exacto, se despadrea sin moverse y vuelve con su local nuevo). De paso, la compilación de scripts deja de usar los usings implícitos que Unity no tiene: lo que convierte aquí convierte con las mismas reglas que en Unity.
- La fachada gana `AnimationCurve` de verdad: las curvas de animación de Unity con sus claves (`Keyframe` con tangentes y pesos), la evaluación Hermite cúbica, los tramos escalonados, los modos de envoltura de cada lado (`ClampForever`, `Loop`, `PingPong`, `Once`) y los factories `EaseInOut`/`Linear`/`Constant`; y las curvas serializadas llegan a los campos de los scripts desde los datos del paquete (la forma `m_Curve` de Unity) y desde la forma corta de autor. Son las curvas del balanceo de cámara y los estados de dash: NeoFPS pasa de 135 a 142 scripts convertidos por el camino real (comprobado en el editor: dos curvas serializadas de las dos formas y una construida por código con Loop evalúan a su valor exacto en Play).
- `Quaternion.Euler` pasa a la convención de Unity: el pitch gira sobre X, el yaw sobre Y y el roll sobre Z (hasta la .71 las componentes salían permutadas y cada ángulo giraba sobre el eje siguiente), y `eulerAngles` es su inversa exacta en la misma convención, con el roll fijado en el bloqueo de gimbal como en Unity. Los dos scripts del ciclo día/noche, que se apoyaban en la composición anterior, quedan migrados al producto de giros por eje que reproduce su rotación de siempre: el recorrido del sol no cambia. Entra además `Quaternion.AngleAxis`, que la fachada no tenía. Comprobado por sonda contra la conducta de Unity: los tres giros cardinales, la composición completa y la ida y vuelta Euler → eulerAngles → Euler, incluido el gimbal a 90°.
- El editor gana el Canvas híbrido (trabajo de Lu, verificado por Análisis con APTO): una ventana «Canvas» propia con zoom y pan para editar la interfaz de pantalla, y los Canvas de mundo que se pintan en su sitio en la Escena y en el Juego, siguiendo a la entidad de la que cuelgan (las barras de vida sobre los enemigos, por ejemplo). Al crear un elemento con una entidad seleccionada nace un Canvas de mundo hijo suyo, y el segundo elemento lo reutiliza. De paso se cierra el sprite que en Play pintaba magenta y en Edit blanco: ahora pinta igual en los dos. Suite 2.256/0 y CI en verde sobre la rama, integrados a main con un solo choque resuelto a mano.
- Las luces puntuales y los focos con sombra vuelven a iluminar: la comparación de sombras de esas luces medía la distancia recta a la luz contra una profundidad que en cada cara del mapa cúbico depende de la distancia sobre su eje dominante, así que casi todo se creía tapado por sí mismo y una luz puntual con la sombra activada (como nacen) no iluminaba el suelo ni los objetos. Corregido en el shader: medido en el editor, la tapa de un cubo bajo una luz puntual pasa de 195 a 220 (su valor sin sombra), el suelo fuera de la sombra del cubo se ilumina y el que está dentro sigue oscuro, como toca; la sombra del Sol no cambia.
- Los colliders siguen la escala del objeto, como en Unity: hasta ahora el tamaño guardado se trataba como tamaño de mundo y un objeto escalado chocaba (y dibujaba su contorno verde) con el tamaño sin escalar. El tamaño guardado pasa a ser local y la resolución lo multiplica por la escala mundial, para la física y para el dibujo (la misma función, así lo dibujado es lo que colisiona); el contenido existente quedó migrado con verificación mecánica sin diferencias (18.574 entidades). Comprobado en el motor: una caja que cae sobre una plataforma escalada a 4×1×4 queda apoyada a y=3,00 exacto; sin el arreglo caía fuera de la plataforma.
- CanvasGroup en la fachada C#: el grupo de UI de Unity que atenúa un subárbol entero — al cambiar su `alpha`, los textos e imágenes de dentro se atenúan de verdad (el alfa propio de cada elemento por el del grupo y los grupos padres, con `ignoreParentGroups` como en Unity), y el convertidor ya no aparta los scripts que lo usan. Medido importando NeoFPS entero por el camino real: los scripts de juego que convierten y compilan suben de 219 a 220, y la causa CanvasGroup desaparece de la lista.
- La vista Juego del editor es ahora solo de visualización (trabajo de Lu, verificado por Análisis con APTO): ya no se puede seleccionar ni arrastrar la UI desde ella, y sin cámara ya no ofrece crear una — la vista muestra «No cameras rendering» y nada más; el autorado sigue intacto en la vista Escena y en la ventana «Canvas». Comprobado en el editor: el arrastre sobre un panel en Juego deja los píxeles idénticos y en Escena el mismo panel se mueve como siempre.
- Los botones de creación de la ventana «Canvas» van ahora en una columna a la izquierda, como la estantería de herramientas (trabajo de Lu, verificado por Análisis con APTO): Texto, Botón, Panel, Imagen y el nuevo InputField, en vertical dentro de la ventana; la barra superior de la ventana conserva solo el selector de Canvas, el zoom y «Ajustar». Comprobado en el editor: el InputField creado desde la columna queda guardado en la escena como hijo del Canvas, el zoom y «Ajustar» responden y las esquinas redondeadas de los botones se conservan.
- La fachada gana `Transform.LookAt`, `Camera.main` y las búsquedas de escena de verdad: un Canvas de mundo ya se puede programar para que mire a la cámara — `Camera.main` devuelve la cámara de la escena (primero la de tag «MainCamera», si no la primera activa), `GameObject.Find`/`FindWithTag`/`FindGameObjectsWithTag` y `FindObjectOfType<Camera>` encuentran las entidades de la escena aunque nadie haya creado aún su envoltura, y `LookAt` gira el objeto hacia el objetivo en las cuatro formas de Unity. De paso se cierra que en un objeto creado por código la posición, la rotación y la escala se escribían a la nada y se leían por defecto: ahora viven en un almacén local hasta que el objeto tenga entidad. Comprobado en el motor en Play: un panel mira a la cámara y su dirección sale 0,00/0,07/1,00, el valor exacto calculado a mano. NeoFPS no mueve su cifra (220 de 976), porque los scripts que usan estas piezas siguen tapados por otros miembros que faltan (Animator, Rigidbody, UI).
- Botones de creación de UI con esquinas redondeadas (trabajo de Lu, verificado por Análisis con APTO): los botones de crear elementos del Canvas — en la estantería de herramientas y dentro de la ventana «Canvas» — llevan ahora un radio de esquina de 8 px, como el resto del editor, en vez de salir cuadrados; el arco se midió por píxeles sobre el botón real en los dos sitios y crear desde la ventana sigue intacto.
- Huecos finos de la fachada C# (el API de Unity que usan los scripts de juego): el enum `KeyCode` completo con los valores numéricos de Unity, `PlayerPrefs` con guardado persistente, `Debug` con formatos y aserciones, `Quaternion` con Slerp/Lerp/FromToRotation/LookRotation, el `Mathf` corriente entero, `Time` con timeScale y tiempos sin escalar, y `Scene`/`SceneManager` sobre el puente nativo de escenas (la escena activa se lee de verdad: nombre y carga desde C#). Medido importando NeoFPS entero por el camino real: los scripts de juego que convierten y compilan suben de 148 a 219.
- Pulido del Canvas (trabajo de Lu, verificado por Análisis con APTO tras corregir dos hallazgos): la tarjeta RectTransform pasa a una rejilla con la etiqueta fija a la izquierda y los campos alineados, y los 4 Preset caben sin cortarse con el panel estrecho; la base del Canvas es un relleno sólido (20,20,26) que en la Escena es translúcido — se ve la escena 3D por debajo — y en la ventana «Canvas» es opaco; y la ventana «Canvas» trae los 4 botones de creación (+ Texto, + Botón, + Panel, + Imagen) con la misma maquinaria de la estantería. De paso se cierra un cuelgue viejo: crear un elemento de UI con varios objetos seleccionados ya no tumba el editor. Suite 2.263/0 y CI en verde sobre la rama, integrados a main sin choques.
- La fachada gana `Texture`, `Texture2D` y `Sprite` de verdad: las texturas guardan sus píxeles en memoria (leer y escribir por píxel, `GetPixelBilinear`, `whiteTexture`/`blackTexture`) y el sprite es una región de una textura con su pivote, sus UV y sus límites, con el factory `Sprite.Create`; y los campos de tipo Sprite y Texture2D llegan a los scripts desde los datos del paquete, por nombre o por su forma de objeto. De paso entran `Color.Lerp` y la igualdad `==` de Vector2/3/4, Quaternion y Color, que la fachada no tenía. NeoFPS pasa de 142 a 147 scripts convertidos por el camino real (comprobado en el editor: un sprite serializado de las dos formas y una textura con sus datos evalúan exactos en Play).
- La fachada gana `ParticleSystem` de verdad: el componente que emite y simula partículas, con sus módulos (`main` con duración, vida, velocidad y espacio de simulación; `emission` con ritmo; `shape` con radio, ángulo y rotación) que se escriben como en Unity, `Play`/`Stop`/`Pause`/`Clear`, `Emit` y el flujo `GetParticles`/`SetParticles` con el que los rastros de disparo reponen los puntos, y las curvas (`MinMaxCurve`) y gradientes (`Gradient`/`MinMaxGradient`) de los módulos. Los 23 errores de «tipo no encontrado» de partículas desaparecen; NeoFPS pasa de 147 a 148 scripts convertidos por el camino real (comprobado en el editor: duración y radio escritos por módulo, 5 partículas emitidas, una repuesta a mano y envejecida 1 s por la simulación). Los otros 4 scripts de partículas siguen bloqueados por otros tapones (la cascada de serialización interna de NeoFPS y miembros que faltan), no por las partículas.
- La familia de consultas de componentes ya acepta interfaces (0.10.25.87): `GetComponent<T>` y toda su familia (en hijos, en padres, por listas y por `Type`) ya no exigen que `T` sea una clase de componente, como en Unity, así que los scripts que piden una interfaz dejan de fallar por esa causa — es la raíz de la pila del personaje de NeoFPS (su personaje, su controlador de movimiento y su grafo). Entran además `SkinnedMeshRenderer` y `Material`/`MeshRenderer` en su espacio de nombres de Unity, y la base de atributos `PropertyAttribute` con `DelayedAttribute`. Al medir de nuevo, la cifra de NeoFPS baja de 458 a 197 scripts convertidos: no es un retroceso — la medición anterior contaba como convertidos scripts con errores que el compilador no muestra mientras en el mismo lote haya otros errores de declaración; quitada la causa del personaje, esos errores salen a la luz (miembros de `Vector3` y de `Animator`, sobre todo) y la cifra de 197 es la primera que cuenta solo scripts que compilan de verdad.
- El aviso de actualización del Hub ya no sale como error: buscar actualizaciones y no tener release del Hub más nueva es el estado normal «estás al día», en tono ligero y en verde, nunca una línea roja. Y el Hub estrena su release propia (hub-v0.3.0): los cambios del Hub que antes solo salían dentro de las releases del motor ahora le llegan también al Hub ya instalado, que los ofrece — descargar e instalar sigue siendo solo con tu clic, nunca automático.
- La pestaña Instalaciones del Hub queda ligera: fuera el bloque fijo de arriba (la descripción y la sección de Dependencias). El estado de .NET 8 ahora vive en una notificación al pie de la ventana, visible en cualquier pestaña: una línea con el estado, su acción si falta y una ✕ para cerrarla. Y solo aparece cuando hay un problema: si .NET está instalado y verificado, la comprobación es silenciosa y no sale nada.
- Jerarquía reordenable: arrastrar para reordenar y reparentar entre entidades.
- Herramientas de escena: imán con valor exacto (Ctrl invierte), snap a vértice, umbral de arrastre de 10 px y multiselección por ancla que no pierde la selección.

### Partículas y núcleo

- Partículas en CPU con pool SoA.
- TransformStore SoA.
- Generación y borrado de grandes cantidades de objetos en tiempo real para crear y regenerar mundos repetidamente sin grandes cargas de memoria ni de procesos.
- Instrumentación de frame y GPU.
- Scripting C# embebido con .NET 8 y API estilo Unity.

### Shaders

- Grafo de shaders rehecho por completo (reescritura R0–R9 cerrada), con propiedades y UBO por instancia.
- Edición en vivo en el editor: cambiar un grafo se ve en la escena sin reiniciar; si el grafo cambió por fuera, se recompila una sola vez al abrir (sello de huella junto al grafo).
- Errores de compilación visibles en el panel, sin bucles de reintento de la vista previa.
- Librería de grafos incluida: 37 grafos y 3 subgrafos listos para usar (agua, toon por bandas, disolución, holograma, matcap y más), cada uno con su fichero de ajustes.
- Módulo de materiales integrado con el grafo: las propiedades del material se editan desde el Inspector.
- Pases Shadow y Outline.
- Presets toon.
- Fallback magenta.

### MCP e IA

- MCP nativo con 114 herramientas.
- Cola de comandos determinista.
- Refactor del servidor MCP en curso (P0): registro estático de herramientas con canario, despachador con fallback al camino legacy y red de caracterización de las 107 herramientas, sin cambio de comportamiento.

### Assets y editor

- Editor visual con Launcher estilo Hub antiguo de Unity, siempre offline.
- Ejemplos del Hub que cargan de verdad: el Escaparate, la Demo FPS y los ejemplos de código abren su escena real, con las rutas resueltas contra la carpeta del motor instalado y no contra la carpeta desde la que se abre el Hub. Si una escena no está, el Hub lo avisa en una banda visible y no lanza el motor; si la escena pedida no se puede cargar, el editor muestra un aviso y sigue con la escena por defecto.
- Puente con Blender, con recarga en caliente y LOD automático por sufijo.
- Panel Project completo: carpetas, creación, renombrado y movimiento de archivos, papelera y prefabs desde C#.
- Multiselección en la Jerarquía (clic, Ctrl+clic y Mayús+clic por rango) con Inspector múltiple: valores comunes y mixtos de varias entidades a la vez, arrastre de gizmo conjunto y borrado/deshacer en un paso.
- Inspector con candado (fijar una entidad) y modo Debug (vista en crudo de los datos).
- Inspector ordenado en rejilla (0.10.25.86): las 23 tarjetas del Inspector comparten la misma rejilla (etiqueta de 156 px y valor estirado, con los ejes X/Y/Z en una sola celda), el menú Gizmos vive en la barra de la vista Escena con «Botones de herramientas» como primera opción, la ventana Canvas llena su hoja y su zoom dice el ajuste real, y la vista Juego ya no duplica la interfaz en modo edición.
- Pivot/Global en su sitio y gizmos recortados (0.10.25.88): los botones Pivot/Global viven solo en la barra superior del editor, en una única copia — ya no salen clonados en la vista Escena ni en la de Juego — y el cambio Pivot/Center se mide en el editor (el asa salta del objeto al punto medio de la selección). Además, todo el dibujo 3D de la vista Escena (el marco del collider, el contorno de selección y las líneas de ayuda) queda recortado a su propio rectángulo: con un collider desbordado, cero píxeles fuera de la vista, sin pintar sobre las pestañas ni los paneles vecinos.
- Vista ortográfica con gizmo de orientación por ejes y atajo de conmutación.
- **Importador de paquetes de Unity (`.unitypackage`)** desde el panel Project: carpetas, texturas, materiales URP/Standard convertidos a PBR, modelos FBX a GLB (con skin y animación conservados, y las matrices de skinning corregidas: los modelos con esqueleto importan a su tamaño y pose reales), prefabs y escenas, con informe por asset de lo convertido y de lo que queda fuera.
- Informe de importación en ventana propia al terminar: resumen de la importación y las escenas convertidas con botón para abrirlas ahí mismo; en el panel Project las escenas se listan con su nombre limpio, sin la extensión interna.
- La fachada gana las piezas del sistema de armas e inventario de NeoFPS (0.10.25.89): el `Animator` ya acepta parámetros por hash como en Unity (`StringToHash` y los fijadores por entero, además de `SetInteger` por nombre y el modo de descarte `cullingMode` con su enum) y pasa a ser un `Behaviour`, que gana `isActiveAndEnabled`; entran `Screen` con `Resolution`, el espacio `UnityEngine.Audio` con `AudioMixer` y `AudioMixerGroup` y la salida de mezclador del `AudioSource`, y todo `UnityEngine.Object` ya se puede usar en una condición, como en Unity. Medido importando NeoFPS entero por el camino real: los scripts que convierten y compilan suben de 197 a 239. Las interfaces de daño y de inventario ya compilan; el arma modular y la base del inventario quedan detenidos solo por la capa siguiente (las capas del Animator —`layerCount` y `SetLayerWeight`— y el sistema de serialización propio de NeoFPS), frentes ya medidos y en cola.
- La fachada completa la superficie del `Animator` que pedía NeoFPS (0.10.25.90): ya se pueden leer parámetros (`GetFloat`/`GetInteger`/`GetBool` por nombre y por hash, `GetParameter` y `parameterCount`, `ResetTrigger`), la información de estado y de transición (`GetCurrentAnimatorStateInfo`, `GetNextAnimatorStateInfo`, `GetAnimatorTransitionInfo`, `IsInTransition`), las capas (`layerCount`, `SetLayerWeight`/`GetLayerWeight`) con el Play/CrossFade por hash, y `rootPosition`/`rootRotation`; entran además la matemática de `Vector3`/`Vector2` que faltaba (`ProjectOnPlane`, `Angle`, `SignedAngle`, `SmoothDamp`, `ClampMagnitude`, `Project`, `Slerp`, `RotateTowards`, `Reflect`, `LerpUnclamped`, `Scale`, `Normalize`, `MoveTowards`, `Dot`, `Lerp`), la clase `Renderer` con `enabled` y el rebase de `AudioSource` a `Behaviour` (con `enabled` e `isActiveAndEnabled`). Medido importando NeoFPS entero por el camino real: los scripts que convierten y compilan suben de 239 a 284. La interfaz del arma modular ya compila; el arma modular y la base del inventario quedan detenidos solo por el sistema de serialización propio de NeoFPS (`NeoSerializedGameObject`), el frente siguiente.
- El sistema de serialización propio de NeoFPS ya corre en el motor (frente P-S (0.10.25.91)): los contenedores y los serializadores binario y seguro de `NeoSaveGames` compilan enteros contra la fachada, declaraciones y cuerpos — el censo completo de la carpeta deja solo 7 errores, todos en las miniaturas de `GetScreenshot()` (captura de pantalla y texturas de render: frente de gráficos PS-6, en cola) — y con ellos convierten el arma modular y la base del inventario. Entran `Application` y `RuntimePlatform` reales (plataforma, rutas de datos del proyecto, `targetFrameRate` honrado por el bucle del motor y `Quit` por el puente nativo), `Resources.Load<T>` de verdad contra cualquier carpeta `Resources` (el importador convierte los `.asset` de Unity y la carga puebla los ScriptableObject por GUID, con una instancia compartida por activo y los ciclos de referencias resueltos), `GetInstanceID()` con un asignador único de proceso que nunca reutiliza un número e `Instantiate` real (la entidad se clona con su subárbol, sus cuerpos físicos y sus scripts; los ScriptableObject se clonan por datos, con las referencias a otros activos compartidas), `Texture2D` real (ocho formatos con su disposición de bytes exacta, cadena de mipmaps generada por promedio de caja y datos crudos con validación de tamaño; los formatos comprimidos lanzan «no soportado» en vez de fingir) y `LightProbes` honesto (registro real de sondas con su `count` consultable y `Tetrahedralize()` sobre el registro: hoy vacío porque el motor aún no crea sondas, declarado en el código). Medido importando NeoFPS entero por el camino real: los scripts que convierten suben de 284 a 465. La aceptación funcional de guardado/carga en Play (referencias cruzadas, contenedores anidados, prefab por factory y doble round-trip con ambos serializadores) queda construida y verificada en compilación, diferida hasta que exista PS-6.
- La interfaz de Unity responde al ratón de verdad (frente F10 (0.10.25.91)): el motor trae el despachador de eventos de `UnityEngine.EventSystems` — un núcleo de puntero nativo que sigue el ratón frame a frame en Play y en el juego y entrega Enter/Exit/Down/Up/Click y la familia de arrastre (BeginDrag/Drag/EndDrag/Drop, con su umbral de 10 px) a los scripts, con delta medido entre frames y conteo de clics — y la fachada completa el camino: `ExecuteEvents` con las 15 funciones de evento estándar, `RaycastResult`, selección real con OnSelect/OnDeselect e `IsPointerOverGameObject()` con estado de verdad. Entran los controles `UnityEngine.UI` reales (Graphic, Selectable, Text, Image con su `sprite`, RawImage, InputField, ScrollRect) y el `Button` cuyo `onClick` se dispara con el clic real sobre el botón en Play. El convertidor desambigua los nombres que chocan entre los tipos planos y los de UI (`Text`/`Image`/`Button`) con alias de `using`, para que cada script convertido enlace al tipo que usaba en Unity. Dos herramientas MCP nuevas exponen el sistema: `glass_eventsystem_info` (estado y últimos eventos) y `glass_pointer_event` (inyectar un evento de puntero). Medido importando NeoFPS entero por el camino real: los scripts que convierten suben de 465 a 563. Límites declarados: la alimentación del despachador cubre hoy el botón izquierdo; el scroll y la navegación por teclado/gamepad de esta ruta quedan en cola.
- `Object.DestroyImmediate` de verdad (paquete P-A (0.10.25.91)): la destrucción inmediata de Unity como mecanismo general del motor — un GameObject sale de la escena y de la física con todo su subárbol en la misma llamada, un Component se retira en el acto (el Transform queda protegido con el error de Unity) y un ScriptableObject sale del registro compartido con su `OnDisable`/`OnDestroy`, con el activo compartido protegido salvo que se pida destruir activos; las instancias de script reciben su `OnDestroy` síncrono dentro de la llamada, y `Destroy` queda completado también para Component y ScriptableObject. Una herramienta MCP de sonda (`glass_destroy_immediate_probe`) expone el mecanismo. Medido importando NeoFPS entero por el camino real: los scripts que convierten suben de 563 a 657, al caer la cascada que colgaba de esta única pieza ausente.
- La jerarquía de UI de Unity completa su eslabón central (paquete P-B (0.10.25.91)): `UnityEngine.EventSystems.UIBehaviour` de verdad, con su ciclo de vida virtual (`Awake`/`OnEnable`/`Start`/`OnDisable`/`OnDestroy`, callbacks de UI e `IsActive()` con estado real), y `Graphic`, `Selectable`, `ScrollRect` y `CanvasGroup` cuelgan de él como en Unity — de ahí caen el `enabled`, el `StartCoroutine` y el `Start` virtual que los menús y widgets convertidos necesitan para enlazar. `ExecuteEvents` salta los behaviours deshabilitados o inactivos, como Unity: un botón con `enabled=false` deja de recibir el clic y de disparar su `onClick` en Play, y al rehabilitarlo vuelve a responder. Entran también `RectTransform.offsetMin`/`offsetMax` con la semántica de Unity (distancias a las anclas, esquina opuesta fija al escribir) y `RectTransformUtility` (punto de pantalla dentro del rectángulo, conversiones pantalla↔local↔mundo y ajuste a píxel). Límites declarados: `Selectable.IsInteractable()` no consulta los CanvasGroup padres, la conversión de pantalla es Overlay 1:1 y deshabilitar un control aún no cambia su dibujado nativo.
- Miniaturas de guardado de verdad (frente PS-6 (0.10.25.91)): el motor publica el frame de juego real (readback del offscreen final en Play y en el juego) y la fachada gana la superficie gráfica que la receta de guardado de NeoFPS usa — `ScreenCapture.CaptureScreenshotAsTexture` y `CaptureScreenshot` a PNG real, `RenderTexture` como destino de render, `Graphics.SetRenderTarget`/`DrawTexture`/`Blit`, `GL.LoadPixelMatrix`/`Clear`/`PushMatrix`/`PopMatrix`/`Viewport`, y `Texture2D.ReadPixels`/`Compress` con DXT1/DXT5 real y `EncodeToPNG` —; `glass_capture_viewport` sirve ese frame real (con el respaldo sintético siempre declarado) y una sonda MCP nueva (`glass_screenshot_probe`) ejercita la receta entera en vivo. Las plantillas de proyecto habilitan `BinaryFormatter` como hace Unity, que era lo que dejaba sin compilar la cadena de serialización entera en el verificador: medido importando NeoFPS entero por el camino real, el conjunto cerrado que compila él solo sube de 203 a 378. La aceptación funcional de guardado/carga se corrió entonces y aún no pasaba — referencias cruzadas sin escena serializada registrada, parseo binario y clonado de prefab —, declarado sin maquillar; el frente PS-7 la cierra (siguiente punto). Límites: readback síncrono por frame en Play, `RenderTexture` en CPU sin mips/MSAA/profundidad y material ignorado en `DrawTexture`/`Blit`.
- La aceptación de serialización pasa entera (frente PS-7 (0.10.25.91)): referencias cruzadas, contenedores anidados, prefab por factory y doble round-trip con ambos serializadores dan **8/8 en consola y 8/8 en el editor en Play**, sin tumbar el editor. Lo que la destrabó son mecanismos generales del motor: el ciclo de vida de los MonoBehaviour añadidos por código (`AddComponent` despierta en el acto con `Awake`/`OnEnable` como en Unity, objeto inactivo difiere a la activación, `enabled` y `SetActive` recorren el subárbol, `Start` corre en el frame y `OnDestroy` del subárbol se despacha antes de destruir la entidad nativa, todo con contención para que un script no tumbe el editor), `Instantiate` completo también sin entidad nativa (clon profundo con referencias internas remapeadas y externas compartidas, y los MonoBehaviour de código clonados sobre el clon nativo), los ganchos `[RuntimeInitializeOnLoadMethod]` recogidos también en anfitrión standalone y los scripts del proyecto cargados en el contexto por defecto como en Unity, que es lo que el guardado binario necesita para resolver los tipos del proyecto. Una sonda MCP nueva (`glass_lifecycle_probe`, registro 109) ejercita el ciclo de vida en vivo. La cifra del convertidor no se mueve (926/642/378): PS-7 es comportamiento en runtime, no declaraciones nuevas. Límites declarados: sin huésped nativo, los componentes de código aún no reciben `Update`/`FixedUpdate`/`LateUpdate` ni corrutinas (frente propio), y en la vía nativa no se clonan componentes de código que no sean MonoBehaviour.
- Los prefabs instanciados por código traen sus scripts vivos (0.10.25.91): `Instantiate` de un prefab materializa los MonoBehaviour de todo el subárbol con su ciclo de vida, igual que clonar una entidad, y los datos serializados del prefab (nombre, tag, activo y campos) se aplican también a prefabs y clones creados por código, que antes nacían con valores por defecto. Probado por el camino real con un generador procedural de mazmorras importado sin Unity: los prefabs de sus pools instancian con sus conectores vivos y la generación completa colocó 9 piezas con 16 conectores conectados y 0 pasajes sin tapar. La cifra del convertidor no se mueve (926/642/378): es comportamiento en runtime, no declaraciones nuevas.
- La ventana ya se llama como el motor (0.10.25.91): el título por defecto es «GlassEnginer», con un proyecto abierto pasa a «<nombre del proyecto> - GlassEnginer» y al soltarlo vuelve; el icono oficial va en la ventana del editor, el Hub y la sonda. Medido en la ventana viva: título correcto con y sin proyecto e icono 256×256 presente.
- Frente núcleo de la fachada C# (0.10.25.91): matemática completa (`Plane`, `Rect`, `Mathf.SmoothDamp`, `Quaternion.Euler(Vector3)`), jerarquía real (hermanos que se reordenan, `Transform.root`, `GameObject.layer` por puente nativo, `TryGetComponent`, `CompareTag`), `Camera` como `Behaviour` con proyecciones reales, Input táctil e IME con flancos, `Touch`, `Cursor`, tipos IMGUI, `TextAsset` e `Invoke` sobre corrutinas, con sonda MCP nueva (`glass_nucleo_probe`, registro 110). Medido importando NeoFPS entero por el camino real: el conjunto cerrado que compila él solo sube de 378 a **424** (ronda 0: 939, ronda 8: 762) y la cuarentena baja de 598 a 552.
- Fachada de física completa (0.10.25.91): `RaycastHit.transform`/`rigidbody`/`collider` resolviendo a los objetos reales, `Collider.enabled` con sincronía nativa, `Physics.gravity`, `IgnoreLayerCollision`/`GetIgnoreLayerCollision`, `RaycastAll` y variantes NonAlloc, `SphereCast`/`CapsuleCast`/`BoxCast` con sus All/NonAlloc, `OverlapSphere`/`OverlapCapsule` y `CheckBox`/`CheckCapsule`/`CheckSphere`, todo contra la física real del motor. Verificado en Play con sonda independiente: consultas 17/17 y gravedad/capas 7/7 con valores medidos.
- Inspector limpio (0.10.25.91): títulos de componentes en un solo idioma con iconos monocromos, etiquetas sin «:», prosa interna de desarrollo fuera de la interfaz, Material con la etiqueta antes del control, cabecera de nombre que crece con el ancho y 59 separadores fuera entre tarjetas. Solo presentación, sin tocar fachada ni modelo de datos.
- Ventana visual de anclas (0.10.25.91): botón con el diagrama del anclado actual y popup Anchor Presets 4×4 estilo Unity — esquinas, bordes, centro y estirados — con Shift fijando también el pivote y Alt también la posición. Además: la UI muestra solo la tarjeta RectTransform, Add Component centrado con categorías, CSS colapsable, Reset/Move Up/Down en el menú de cada componente y valores mixtos con «—» en selección múltiple.
- Correcciones de la interfaz del editor (0.10.25.91): scrollbar fino del tema en vez del mango grueso flotante, barra superior al modelo Unity — herramientas de escena a la izquierda junto a Pivot/Global y Play centrado —, fuera el texto de ayuda WASD de la vista de Juego y botón «Gizmos» partido estilo Unity en la barra de la vista de Escena: clic alterna la visibilidad de los gizmos y la flecha abre el menú por tipo.
- Fachada de hubs completa (0.10.25.91): QualitySettings con sus enums, LineRenderer y TrailRenderer, HumanBodyBones con la tabla oficial y GetBoneTransform, Mesh/MeshFilter tipados, Collider completo con PhysicsMaterial de efecto real en vivo, ClosestPoint y Raycast, y las familias restantes de tipos ausentes (animación, MaterialPropertyBlock, UI canvas, audio, constraints/joints) más los miembros de las 11 raíces, CompareTag en Component incluido. El censo de NeoFPS pasa de 939/750/448 a **975/938/938** y la cuarentena de 528 a **38** scripts.
- Cola de hubs cerrada (0.10.25.91): miembros de LineRenderer con BakeMesh, Animator con Avatar, AudioReverbFilter completo con los valores por defecto de Unity y Shader como tipo con instancia (Find, PropertyToID estable, maximumLOD). El censo de NeoFPS pasa a **975/943/943** y la cuarentena baja a **33** scripts.
- Cola final de fachada y render de malla UI personalizada (0.10.25.91): miembros de Animator/Renderer/MeshRenderer/TrailRenderer/LineRenderer y el gráfico UI con malla propia estilo Unity — OnPopulateMesh con VertexHelper, reconstrucción automática de gráficos sucios al final del tick y pintado con color por vértice en el pase UI. Censo de NeoFPS 975/943/943, cuarentena 33.
- Miembros de Animator y raíces del volcado (0.10.25.91): IK y huesos de Animator, AnimatorOverrideController, Mesh.colors32, TrailRenderer con posiciones reales, InputField con eventos y foco, ScrollRect con content tipado y RawImage.texture. El censo de NeoFPS pasa a **975/943/963** y la cuarentena baja a **13** scripts.
- Implementación por defecto en ICanvasElement (0.10.25.91): IsDestroyed() con valor por defecto en la interfaz, para que el código de la época que no lo define compile y los que lo definen conserven su valor real. Censo de NeoFPS 970/963/963, cuarentena 13.
- Miembros internos de UI (0.10.25.91): GUIUtility con FocusType, LayoutElement con los valores por defecto de Unity, Font/CharacterInfo, TextGenerator y el layout de Text. Censo de NeoFPS 970/963/963, cuarentena 13.
- El foco Spot alumbra de verdad (0.10.25.91): la luz principal es solo la direccional, el cono usa el semiángulo como en Unity y la luz de Spot/Point/Area ya no se anula en escenas sin sol. Esta release trae además todo lo acumulado desde la .90: serialización completa, refactor del MCP, hubs de fachada, render de malla UI y la cuarentena de NeoFPS en 13.
- Causas restantes del slider (sin publicar): MaterialPropertyBlock por id con alias nombre e id como en Unity, registro estático de CanvasUpdateRegistry y Event.GetTypeForControl. Censo NeoFPS 975/969/969, cuarentena 13 → 7.
- Raíz de la cuarentena 7 (sin publicar): Font.textureRebuildCallback, TextGenerator GetCharactersArray/GetLinesArray/GetVerticesArray y Text FontTextureChanged con callbacks dirty. Censo NeoFPS 975/969/969, cuarentena 7 (la raíz cae por la siguiente capa: Event.isPointer/pointerType).
- El Spot llega y sin arcoíris (0.10.25.92): la atenuación de Spot/Point cae solo por rango como en Unity clásico (intensidad 1 y rango 20 alumbran a 8,7 m) y el material por defecto es mate tipo Unity, sin la mancha iridiscente en la Escena.
- Barra estilo Unity (0.10.25.93): sin escrito verde en la barra superior (las notificaciones van a la Consola), Play/Pause/Step como iconos centrados, herramientas en una sola mini ventana flotante en Escena y Juego sin duplicar, y la barra de la vista Escena organizada como Unity (izquierda Pivot/Global/rejilla, derecha vista/Gizmos).
- Pulido visual de la barra (0.10.25.94): mini ventana de herramientas con marco estilo Unity e iconos centrados y uniformes, y barra superior en gris neutro del tema.
- Escena sin scroll bars (0.10.25.95): las vistas Escena, Juego y Canvas ya no muestran barras de desplazamiento.
- Capa Event de la fachada (0.10.25.96): Event.isPointer/pointerType, VertexHelper IDisposable y Vector2(float), de Lu.
- Importador tolerante a CP1252 (0.10.25.97): un script no-UTF8 ya no tumba la compilación de todos los scripts en Play.
- Raíz CS0246 de la fachada (0.10.25.98): RenderMode de nivel superior, CanvasScaler, GraphicRaycaster y módulos de entrada, de Lu.
- Multi-script por entidad (0.10.25.99): una entidad lleva N scripts como Unity; NeoFPS recupera 915 instancias en 537 entidades.
- Entrada completa (0.10.25.100): ejes Mouse X/Y/ScrollWheel, delta, rueda, botones 0-1-2 y 80 teclas con GetKey/Down/Up.
- Componentes importados (0.10.25.101): AudioSource, ParticleSystem, CanvasRenderer y Canvas ya importan; omitidos de NeoFPS 2.939 → 247.
- Conversor .controller (0.10.25.102): AnimatorController de Unity a máquina de estados del motor; 13/13 de NeoFPS convertidos y cambiando de estado en Play.
- Fachada (0.10.25.103): operadores ==/!= cruzados Vector2↔Vector3 con tolerancia Unity.
- Recorte de clips FBX (0.10.25.104): clipAnimations del .meta genera clips con nombre y duración; 108 clips de NeoFPS.
- Controles UI (0.10.25.105): Slider/Toggle/ToggleGroup/Scrollbar/Dropdown solo en UnityEngine.UI, como Unity.
- Fachada (0.10.25.106): AnimationTriggers y Selectable.animationTriggers/image.
- Fachada UI (0.10.25.107): LayoutRebuilder, LayoutUtility, ClipperRegistry, RectMask2D y Toggle.ToggleTransition.
- Fachada UI (0.10.25.108): LayoutGroup H/V/Grid, ContentSizeFitter, AspectRatioFitter, EventTrigger y PhysicsRaycaster.
- Fachada (0.10.25.109): UnityEngine.Pool (ObjectPool, ListPool, PooledObject) funcional.
- Fachada (0.10.25.110): RenderMode de nivel superior, Vector2 a Vector4, GetTextAnchorPivot y Material.SetTexture/GetTexture.
- NeoFPS compila entero (0.10.25.111): 976/976 scripts, cuarentena 0. CanvasRenderer.SetMaterial(Material, Texture) y TextGenerator.lines como IList.
- Importador binario Unity y vehículos (0.10.25.116): cualquier `.unitypackage` con assets en serialización binaria Unity (v9-v22, no solo YAML) se convierte de verdad —escenas, prefabs y materiales genéricos con alias URP—, `WheelCollider` y `ConfigurableJoint` entran como física real (raycast de rueda y joint 6DOF en Rapier) y los namespaces `TMPro`/`AI`/`InputSystem`/`URP`/`Terrain` existen en la fachada C#.
- Modelos contra la raíz del proyecto e iconos tipo Unity (0.10.25.115): los modelos de cualquier paquete importado se resuelven contra el proyecto abierto (marcador `project.glass`/`project.json`, proyecto primero en colisiones, error declarado si la escena no tiene proyecto), y el panel Project usa iconos por familia de asset como Unity (escena, prefab, material, shader, textura, modelo, audio, animación, script).
- Cámara principal coherente (0.10.25.114): la cámara de la vista y `Camera.main` siguen la regla de Unity (tag `MainCamera` manda, luego la marca del editor, luego la primera cámara activa); el tag y la marca se sincronizan al importar escenas y prefabs de cualquier paquete, y una cámara nueva ya no nace como principal.
- Build Linux compatible con Ubuntu noble (0.10.25.113): la release se compila en ubuntu-24.04 (glibc 2.39) con gate que rechaza binarios que exijan glibc mayor; la .112 exigía GLIBC_2.43 y no arrancaba en noble.
- NeoFPS en Play sin segfault (0.10.25.112): las referencias locales de escena (Transform/GameObject/componente) se resuelven a la entidad convertida, el grafo de movimiento ScriptableObject resuelve sus sub-objetos internos y las excepciones de ciclo de vida se capturan sin tumbar el proceso. Escena MinimalCharacter sobrevive en Play.
- Frame de Play viable en escenas grandes importadas (DemoFacility de NeoFPS): el collider de malla de cada entidad-nodo usa la geometría de SU objeto, no la del modelo entero (antes cada prop colisionaba como todo el nivel: 4.940 pares de contacto y el paso de física no volvía); el SpringJoint respeta `autoConfigureConnectedAnchor` de Unity y los drives/spring son fuerza (N/m), no aceleración (antes un target salía a 1.117 m/s). Render: solo se dibuja la vista cuya pestaña está activa (como Unity), culling de sombras por cascada/cara, cotas por objeto, fuera el O(n²) de materiales por frame y la captura de pantalla solo bajo demanda. Medido en lavapipe/debug: frame Play de DemoFacility de >144 s a ~1,1 s, pipeline de física 806→48 ms; personaje y armas spawnean y Play sobrevive W y clic de disparo (movimiento/disparo reales aún por medir en la entidad spawneada).
- Convertidor de scripts C# con garantía real: la comprobación compila por rondas hasta que el conjunto convertido compila él solo dentro del motor, y lo que queda fuera lo explica en claro — qué sistema de Unity aún no tiene el motor, o qué scripts convertidos le faltan. Medido sobre NeoFPS completo (1.453 scripts, 477 de editor): **378 convertidos como conjunto cerrado** (punto fijo de la cascada de dependencias, 20 rondas: el conjunto que compila él solo dentro del motor), 926 que enlazan sin error propio (ronda 0) y 642 a ronda 8, la cifra histórica comparable con las mediciones anteriores. La cifra titular cambió porque la cascada cortaba a 8 rondas y la foto oscilaba entre paquetes aunque la fachada solo mejorara; ahora el instrumento itera hasta converger y el punto fijo es la cifra que manda.
- Carga de escenas rápida: los modelos que la escena necesita entran en bloque y se parsean en paralelo (ya no de uno en uno por frame), la caché queda caliente tras importar un paquete, y al cambiar de escena con cambios sin guardar el editor pregunta antes de perderlos. Si a una entidad le falta su modelo, el cubo de respaldo se pinta **magenta** y la consola avisa con el nombre del modelo y de la entidad.
- Hub más ligero: fuera la descarga de Blender portable y las actualizaciones al mínimo, con una banda de avisos descartables (por sesión o para siempre). Nada se descarga ni se instala sin un clic del usuario.
- Generación de paquete standalone.

## Demos y escenas de prueba

- **Escena escaparate**: demo del motor — avenida PBR y toon, clima (lluvia y tormenta de arena) y portal en vivo.
- **Demo FPS**: demo del motor que ejercita la física, las consultas, las partículas y la prueba integral en una misma escena.
- **Cúmulos de cubos**: escenas de estrés de spawn y física (1.000 / 5.000 / 10.000 cuerpos).
- **Escalera de esferas**: estrés procedural de spawn/despawn (1.000 / 10.000 / 100.000 / 1.000.000 de entidades, con y sin física).

El acabado visual de las demos está en pulido; su función hoy es ejercitar y medir los sistemas del motor.

## En fase de pruebas

- Cierre de la **Fase 10**: prueba integral del motor.
- Sesión del editor: importación de assets arrastrando desde el sistema operativo.
- Integración de iluminación: Spot emisiva, asignación de luces por objeto con perfiles e IBL básica de skybox.

## Inspiración y dirección de arte

GlassEnginer está inspirado en la forma de trabajar de Unity — su API en C#, su editor por paneles y su flujo de escenas y componentes — pero no persigue el fotorrealismo: su dirección de arte es la composición estilizada, con PBR de criterio y acabado toon/cartoon, poniendo la legibilidad y el estilo por encima del realismo.

## Requisitos

- **Rust 1.80 o superior** (edition 2021).
- **Driver Vulkan 1.3**. En Linux sin GPU sirve el render por software (lavapipe: paquete `mesa-vulkan-drivers` y `libxkbcommon-x11-0`).
- **Runtime de .NET 8** para ejecutar los scripts C# de las escenas.
- **SDK de .NET 8**, solo para compilar el proyecto C# (`managed/GlassEngine.Core`). El repo fija `8.0.132` en `global.json`.
- **glslangValidator**, solo para recompilar shaders.
- **Blender** instalado, solo para el puente con Blender.

## Compilar y ejecutar

Compilar todo (con el editor):

```bash
cargo build
```

Añade `--release` para la build optimizada.

### Editor y Launcher

```bash
cargo run --release -p glass_app
```

O, con el binario ya compilado:

```bash
./glass_engine.sh
```

Ambos abren el Launcher y el editor.

### Servidor MCP

**Headless** (sin ventana, JSON-RPC por stdio):

```bash
./target/release/glass_app --mcp
```

También vale `--mcp-stdio`. Requiere la build con editor (la de por defecto).

**Sobre la escena viva**: al lanzar el editor con stdin conectado por pipe, el servidor MCP sirve la escena del editor. Se puede forzar con `--mcp-live`:

```bash
./target/release/glass_app --mcp-live
```

### Juego standalone

Juego standalone puro (sin código de editor):

```bash
cargo build -p glass_app --no-default-features
./target/debug/glass_app --standalone --scene assets/scenes/SampleScene.scene.json
```

### Tests

```bash
cargo test --workspace
```

### Parte C# (opcional)

El motor funciona sin recompilar la parte gestionada, pero si modificas el
proyecto C# necesitas el SDK de .NET 8:

```bash
dotnet build managed/GlassEngine.Core/GlassEngine.Core.csproj
```

## Recompilar shaders

Ejemplo con un shader del repo:

```bash
glslangValidator -V assets/shaders/pbr.frag -o assets/shaders/pbr.frag.spv
```

Los `.spv` de `assets/shaders/` se incrustan en el binario al compilar, así que hay que recompilar el motor después de regenerarlos.

## Estado del proyecto

GlassEnginer **0.10.25.130-beta** es una beta en desarrollo activo. El repositorio está publicado y la CI corre sobre cada commit de `main`.

## Créditos

GlassEnginer se construye con la colaboración de estas IAs:

- **Rayo (Muse Spark)** — agente principal: orquestación, integración y verificación del motor.
- **Claude (Opus/Sonnet)** — razonamiento, diagnóstico y revisión.
- **DeepSeek (DeepSeek-V4.1-Flash)** — generación de código en paquetes.
- **Kimi (k3.1-pro)** — generación y revisión de código.

## Licencia

Licencia dual **MIT OR Apache-2.0**. Consulta el fichero `LICENSE` en la raíz del repositorio.