# Análisis: siguiente frente de hubs y propuesta de paquete 4

Sin implementar hasta la orden de Rayo tras integrar los
paquetes 1+2+3 y remediar contra el techo 373/528.

## Dónde queda la cuarentena tras los paquetes 1+2+3

Simulación sobre el volcado (techo, no promesa): 373
desbloqueados, **restan 155**. Ya no quedan tipos ausentes de
fachada en ronda 0: lo que bloquea son **miembros ausentes**
de tipos que existen, en unos pocos archivos raíz de NeoFPS, y
la cascada hace el resto (CS0246 157, CS0103 121, CS0535 104
sobre los 155 restantes; los CS0535 son interfaces propias de
NeoFPS cuyo definidor cayó en cascada).

## Las raíces (verificadas en el volcado, mensaje completo)

| Archivo raíz | Error | Miembro de fachada que falta |
|---|---|---|
| `OriginShift.cs` (ronda 2) | CS0117 | `Physics.SyncTransforms()` |
| `PoolManager.cs` (ronda 2) | CS1501 | `Object.Destroy(obj, delay)` |
| `NeoFpsTimeScale.cs` (ronda 2) | CS0200 | setter público de `Time.fixedDeltaTime` (hoy `internal set`) |
| `NeoCharacterController.cs` (ronda 2) | CS0117/CS1501/CS7036/CS1061 | `Physics.ComputePenetration`, `Physics.Raycast` de 6 argumentos, `Vector3(x, y)` de 2 argumentos, `Collision.rigidbody` |
| `RigidbodyCarrySystem.cs` | CS0117/CS1501 | `Physics.IgnoreCollision(a, b, ignore)`, `Rigidbody.AddRelativeTorque` de 4 argumentos |
| `ContactDamageSend.cs`, `CharacterTriggerZonePersistant.cs` | CS1061 | `Component.CompareTag` (hoy solo en GameObject) |

Cascadas que cuelgan de ellas: OriginShift 41 ocurrencias,
PoolManager 38 (+PooledObject 13), NeoFpsTimeScale 22, y vía
BaseCharacter (cae por OriginShift) toda la familia personaje
(ICharacter, FpsSoloCharacter, IModularFirearm) e inventario
(los CS0535 de swappable/instant/quick-use y WieldableTool).

**Simulación: desbloquear esos 7 archivos raíz sube el techo
de 373 a 480 (+107)**, dejando 48 en cuarentena. Es la mayor
palanca restante con diferencia, y son miembros generales de
la API de Unity, no parches para NeoFPS.

## Propuesta de paquete 4 (miembros de fachada)

1. `Physics.SyncTransforms()` — sincronizar transforms al mundo
   físico; verificar si el puente ya lo hace al reconstruir
   (si es no-op fiel porque el motor sincroniza cada paso,
   declararlo).
2. `Object.Destroy(Object, float delay)` — destrucción diferida;
   verificar mecanismo (cola con tiempo) o respaldo declarado.
3. `Time.fixedDeltaTime` setter público — el paso fijo nativo
   es 1/60; declarar si el setter solo guarda el valor.
4. `Physics.IgnoreCollision(Collider, Collider, bool)` — la
   matriz por capas ya existe; esto es por par de colliders:
   verificar si glass_physics admite exclusión por par o
   respaldo declarado.
5. `Physics.ComputePenetration(...)` — penetración entre dos
   colliders; probablemente respaldo declarado con bounds si
   no hay consulta nativa.
6. `Physics.Raycast` sobrecarga de 6 argumentos (origin,
   direction, out hit, maxDistance, layerMask,
   QueryTriggerInteraction) reutilizando RaycastAll.
7. `Vector3(float, float)` constructor de 2 argumentos (z=0).
8. `Component.CompareTag(string)` delegando en gameObject.
9. `Collision.rigidbody` — verificar: existe en
   UnityEnginePhysics.cs:33 pero el censo lo marca ausente;
   puede haber dos tipos Collision o el miembro no estaba en
   la base del censo (fbc6511). Confirmar contra la fachada
   actual antes de tocar.
10. `Rigidbody.AddRelativeTorque(x, y, z, ForceMode)` y
    hermanas de 4 argumentos si faltan.

Sonda `SondaMiembrosFachada` en Play por miembro con valores
medidos. Riesgos: IgnoreCollision y ComputePenetration pueden
pedir puente nuevo (si se complica, declararlo como en el
paquete 2 en vez de fingirlo); Destroy con delay necesita
reloj de juego.

## Lo que quedaría después (48)

Familias propias de NeoFPS sin raíz de fachada clara en el
volcado (FpsSettings vía FpsGraphicsSettings ya cubierta por
QualitySettings en el paquete 1 — su caída en el volcado es
anterior a los paquetes; la remedición dirá). Tras el paquete
4 y la remedición, el siguiente análisis sale del volcado
nuevo.

Consumo del análisis: 0 llamadas.
