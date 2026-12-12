# Diseño listo-para-implementar: paquete 2 de hubs (Collider completo)

Anexo al análisis `fachada_hubs_analisis.md` (paquete 2 propuesto:
«Collider completo»). Solo diseño, sin implementar hasta que Rayo
asigne el paquete tras su remedición del censo. Comportamiento
Unity verificado en la documentación oficial (docs.unity.com,
Scripting API: Collider) y patrones verificados en la fachada
actual (`managed/GlassEngine.Core/UnityEngineCollision.cs`).

Dato del volcado: `Collider` CS1061 aparece 17 veces en los
errores del censo (el símbolo es el tipo, no el miembro: el
volcado no dice qué miembro falta en cada sitio). El paquete
cubre por tanto el conjunto general de miembros de Unity, no un
miembro suelto.

## Estado actual

`Collider : Component` expone `isTrigger`, `enabled` (sync
nativo real), `attachedRigidbody` y `bounds` virtual. Formas:
`SphereCollider`/`CapsuleCollider`/`MeshCollider` en
`UnityEngineCollision.cs`, `BoxCollider` en `UnityEngine.cs`,
`CharacterController : Collider`. No existe `PhysicMaterial`
(Unity 2022+ lo renombró `PhysicsMaterial` con alias; el nombre
clásico `PhysicMaterial` sigue compilando en Unity).

## Miembros a añadir (API Unity verificada)

Propiedades: `material`, `sharedMaterial`, `contactOffset`,
`providesContacts`, `hasModifiableContacts`, `includeLayers`,
`excludeLayers`, `layerOverridePriority`. Métodos:
`ClosestPoint(Vector3)`, `ClosestPointOnBounds(Vector3)`,
`Raycast(Ray, out RaycastHit, float maxDistance)`.

## Diseño por pieza

### 1. PhysicsMaterial (+ alias PhysicMaterial)

- Archivo nuevo `UnityEnginePhysicsMaterial.cs`:
  `public class PhysicsMaterial : Object` con `dynamicFriction`
  (0.6), `staticFriction` (0.6), `bounciness` (0),
  `frictionCombine`/`bounceCombine` (`PhysicsMaterialCombine`:
  Average/Multiply/Minimum/Maximum, defecto Average) y
  constructores `()` y `(string name)`. Alias
  `public class PhysicMaterial : PhysicsMaterial` para el nombre
  clásico (Unity lo mantiene como obsoleto pero compilable).
- El puente ya transporta fricción/restitución al adjuntar
  colliders (`AttachBoxCollider(..., restitution, friction)` en
  RuntimeBridge): el material v1 es dato fiel en respaldo local;
  aplicar cambios de material a un collider nativo ya creado
  exige capacidad nueva de puente (set friction/restitution por
  entidad) — se propone como capacidad al final de
  `PhysicsBridgeCallbacks` si Rayo quiere efecto real en el
  mismo paquete; si no, anotado con su motivo, como el resto de
  respaldos locales declarados.

### 2. Collider.material / sharedMaterial

- Respaldo local en la base: `sharedMaterial` guarda la
  referencia; `material` devuelve la misma en v1 (sin copia de
  instancia al leer, divergencia declarada, mismo patrón que
  `MeshFilter.mesh` del paquete 1). Defecto null como Unity sin
  material asignado.

### 3. contactOffset, providesContacts, hasModifiableContacts, layerOverridePriority

- Datos con defectos Unity: `contactOffset = 0.01`,
  `providesContacts = false`, `hasModifiableContacts = false`,
  `layerOverridePriority = 0`. Respaldo local declarado (el
  motor no consume ninguno todavía; `providesContacts` sin
  Physics.ContactEvent no tiene efecto observable).

### 4. includeLayers / excludeLayers

- Tipo `LayerMask` (ya existe con conversión implícita int).
  Defecto 0 (sin capas extra). Respaldo local declarado: el
  filtro de contacto nativo hoy es capa de entidad + matriz
  IgnoreLayerCollision; conectar include/exclude por collider
  exige ampliar el filtro en `glass_physics` — anotado como
  paso nativo aparte si Rayo lo ordena, no fingido en C#.

### 5. ClosestPoint / ClosestPointOnBounds

- `ClosestPointOnBounds`: clamp del punto a `bounds` (exacto y
  fiel con los bounds actuales de cada forma).
- `ClosestPoint`: en la base, cae a `ClosestPointOnBounds`
  (declarado); override exacto en `SphereCollider` (centro +
  dirección × radio escalado) y aproximación por bounds en
  caja/cápsula/malla en v1, declarada por forma. Si el punto
  está dentro, Unity devuelve el propio punto: se respeta.

### 6. Collider.Raycast

- Firma Unity: `bool Raycast(Ray ray, out RaycastHit hitInfo,
  float maxDistance)`. Implementación v1 sin puente nuevo:
  reutilizar `Physics.RaycastAll` y quedarse con el hit cuyo
  `collider` sea este (la fachada de física ya devuelve
  collider real en los hits); si ninguno, false con hit por
  defecto. Coste: una consulta completa por llamada, declarado.
  Alternativa nativa (ray contra una entidad) solo si Rayo la
  pide.

## Sonda física exigida

`SondaColliderCompleto` en Play: material asignado y leído por
shared/material, fricción/rebote y combines, contactOffset y
capas ida/vuelta, ClosestPoint de esfera con valor exacto
medido, ClosestPointOnBounds con clamp medido, Raycast contra
una caja real de la escena (hit con distancia) y contra el
vacío (false). GLOBAL OK con valores impresos.

## Riesgos

- Bajo: todo es fachada C# sobre patrones existentes; el único
  punto con semántica es `material` sin copia (declarado) y
  `ClosestPoint` aproximado fuera de la esfera (declarado).
- El alias `PhysicMaterial` como subclase hace que
  `is PhysicsMaterial` sea true para ambos nombres, como en
  Unity con el alias obsoleto.
- Desbloqueo: techo directo 17 ocurrencias CS1061 de Collider
  más la cascada que cuelgue de esos archivos; la cifra real
  sale de la remedición tras el paquete 1.

Consumo del diseño: 0 llamadas.
