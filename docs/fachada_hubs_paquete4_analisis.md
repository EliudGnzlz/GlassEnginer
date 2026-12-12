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

## Ampliación (misma simulación, raíces ronda 2 completas)

Repaso del volcado: las raíces de ronda 2 que quedan tras los
paquetes 1+2+3 son 11 archivos, no 7. A los 7 de arriba se
suman, con el mismo carácter de miembro general de Unity:

- `BodyLeanBase.cs` y `BodyTilt.cs`: `Physics.Raycast` de 6
  argumentos (ya propuesto en el punto 6; desbloquean con él).
- `BoxShakeZone2D.cs`: `Vector3(x, y)` de 2 argumentos (punto 7).
- `RigidbodyCarrySystem.cs` además: tipos `SpringJoint` y
  `FixedJoint` ausentes (el paquete 3 creó `Joint`/`HingeJoint`;
  faltan estas dos subclases, datos como HingeJoint).
- `UiStyledButton.cs`: `ColorBlock` ambiguo CS0104, mismo patrón
  que los duplicados del paquete 3: existe plano en
  `UnityEngine.cs:6482` (clase, del Button plano) y real en
  `UnityEngine.UI` (`UnityEngineUI.cs:273`, struct). Arreglo:
  retirar/mover el plano verificando usos, como en el paquete 3.
- `SpawnZoneSelectionTab.cs`: operador `Vector2 * Vector2`
  componente a componente ausente (hoy solo `Vector2 * float` y
  `Vector2.Scale`).

Corrección al punto 9: `Collision.rigidbody` sí falta en la
fachada actual. El miembro de `UnityEnginePhysics.cs:33` es
`RaycastHit.rigidbody`; la clase `Collision`
(`UnityEngineCollision.cs:388`) expone gameObject, transform,
collider, otherCollider, contacts, impulse y relativeVelocity,
sin `rigidbody`. No hay dos tipos Collision: hay que añadirlo
delegando en la entidad del contacto, como RaycastHit.

Y `Component.CompareTag` (punto 8) también es la raíz real de
los 9 archivos `Collider` CS1061 del paquete 2
(CharacterTriggerZone y familia): el error del volcado es
`'Collider' does not contain 'CompareTag'`, y el paquete 2 no
añadió CompareTag a Component (solo existe en GameObject). Sin
ese miembro, esa cadena no desbloquea en la remedición aunque
el techo 373 la cuente como cubierta por el símbolo Collider.

Techo recalculado con las 11 raíces completas (simulación
mecánica, mismo método que reproduce 330/373): **488/528
(+115 sobre 373)**, dejando 40. De esos 40, la mayoría no son
raíz de fachada: tipos NeoFPS definidos en otro archivo
(`FirearmDelayType` 7 archivos, `IQuickSlotItem` 4 —su definidor
es `IQuickslotItem.cs`, que cae por `IWieldable`—, `SprintState`
4, `InventoryAddResult` 1) y artefactos de cascada CS0115/CS0535
(override/interfaz cuyo definidor base cayó; p. ej. los
CS0535 de FpsInventory*Item son miembros de `IQuickSlotItem`
heredados de `FpsInventoryItemBase`). Esos se resuelven cuando
su definidor desbloquee, no con fachada nueva; la remedición
tras el paquete 4 dirá cuántos quedan de verdad.
