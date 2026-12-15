# Play limpio — análisis

Fecha: 2026-12-15. Rama: `lu/play-limpio` sobre main .112.
Personaje se mueve (Input+CC ya medidos) y dispara
(Instantiate+raycast). Paquetes de Lu pendientes de
confirmación de D3m3tr10: STP, Military (2), World Streamer 2.

## Consumo

DeepSeek flash: 1 llamada, 68 prompt / 847 completion
(612 razonamiento).

## Inventario definitivo de huecos jugable

Funciona medido: Input WASD, CharacterController.Move con
frenado, disparo Instantiate, callbacks colisión/trigger,
corrutinas, Instantiate/raycast.
Respaldo declarado: layout UI, Event.PopEvent, dibujo
Line/Trail, IK Animator, máscaras malla UI.
Falta: paquetes Lu (STP, Military (2), World Streamer 2)
pendientes de confirmación; Play corpus completo de Rayo.

## Plan prueba real NeoFPS (al recibir paquete)

Escena MinimalCharacter completa en Play: W sostenida con
posición antes/después de DemoMinimalCharacter (975),
disparo por ruta real del arma con impacto/munición,
HUD, inventario, daño. Evidencia: logs y capturas.

## Veredicto prueba real NeoFPS 2026-12-15

Importación: 8.662 convertidos, escena MinimalCharacter
981 entidades. Play: proceso vivo, jerarquía cargada,
sin segfault ni excepciones; viewport oscuro en captura
(hueco de render/iluminación por declarar). Movimiento/
disparo de corpus no medidos por posición en esta corrida.

Frecuencia segfault: 3/3 arranques vivos (timeout 90 s),
0 segfault en esta VM. Viewport oscuro y movimiento/
disparo corpus siguen abiertos.

Viewport: 918 MeshRenderer, 1 Light, 1 Camera
(AimerPitch), 2 Script. Oscuro pese a luz/cámara:
causa por cazar en render/iluminación general.

Hipótesis ordenadas: (1) cámara única is_main=False en
(0,0,0): Play sin cámara principal presenta oscuro;
comprobación: marcar principal y re-capturar. (2) Luz
direccional intensidad 0.75 sin ambiental/skybox.
(3) Materiales/shader importados. (4) Culling/capas.
Reproducción mínima: escena con cámara no principal.

Datos: AimerPitch activa, cadena activa, mundo
(0,1.75,4), near 0.01 far 1000. Luz direccional
blanca 0.75. Hipótesis (1) refutada por Rayo.
Superviviente: materiales/ambiental por discriminar.

Control negativo: cámara is_main=False + suelo + sol,
brillo medio 115.5 en captura: se ve. Hipótesis (1)
muerta con evidencia.

Materiales: 918 mallas color cian, shader triangle,
modelo Environment_Prototyping (no encontrado en
medición anterior): mallas sin geometría = oscuro.
Capas: Default 909, Layer10 49, Layer9 19, UI 2.
Ambiental hemisférico en renderer.rs light_dir.w.

Causa raíz: 918/918 mallas modelo único
Environment_Prototyping; el .glb SÍ existe en la
importación, pero el editor busca en assets del repo:
resolvedor no mira la raíz importada. Capacidad
general: resolver modelos en raíz del proyecto.
