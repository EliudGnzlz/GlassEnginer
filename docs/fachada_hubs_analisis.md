# Análisis de hubs de fachada (censo 939/750/448, cuarentena 528)

Orden de Rayo 2026-12-11 15:31 -04: análisis primero, sin
implementación. Rama `lu/fachada-hubs` (desde main vigente
`a83d3ed`; la orden citaba `bcb6e91`, encima solo entraron
correcciones de editor de Rayo, la fachada no cambió).

## Método y límite declarado

Lo medido por el censo son **ocurrencias en cuarentena**, no
raíces ni archivos. El corpus NeoFPS (`.unitypackage` / árbol
importado) y el volcado por archivo del censo **no están en esta
VM** (verificado: sin `.unitypackage` ni árbol NeoFPS en el clon
ni en el workspace), así que el archivo definidor exacto de cada
hub y sus errores propios por archivo no se pueden verificar
desde aquí sin inventarlos. Este análisis entrega:

1. el mapa por familia con las ocurrencias medidas,
2. los huecos de fachada **verificados por grep en main** que
   corresponden a los símbolos de error nombrados por el censo,
3. el método de simulación para estimar desbloqueo en cuanto
   exista el volcado por archivo,
4. la propuesta de paquetes ordenada por desbloqueo/esfuerzo.

Para cerrar el punto de definidores/raíces por archivo hace falta
una de dos cosas de Rayo: el volcado del censo por archivo
(archivo → errores CS con símbolo) o el corpus para correr
`medir_lote`/`analisis_cuarentena` aquí. Con eso, la simulación
es mecánica: un archivo se desbloquea si todos sus errores son
de cascada de un hub cuyo definidor ya compila; el desbloqueo de
un paquete es el conteo de archivos cuyo conjunto de errores
raíz queda cubierto por el paquete. Sin ese volcado, cualquier
cifra de desbloqueo sería inventada: las ocurrencias son solo el
techo (un archivo con 5 ocurrencias de ICharacter cuenta 5 en el
censo y 1 en desbloqueo).

## Mapa por familia (ocurrencias en cuarentena)

### Personaje
- `ICharacter` 136 + `FpsSoloCharacter` 8.
- `IDamageSource` 49 cruzando personaje/armas: es el puente entre
  familias; si su definidor cae, arrastra a las dos.
- Techo de cascada: ~193 ocurrencias. Es la familia mayor con
  diferencia; su definidor es el primer objetivo del volcado.

### Armas
- `IModularFirearm` 36 + `ModularFirearm` 17 +
  `ModularFirearmAttachmentSystem` 8 + `FirearmDelayType` 9 +
  `WieldableTool` 16 / `IWieldableTool` 11.
- Techo: ~97 ocurrencias (+ parte de IDamageSource).

### Inventario
- `IInventoryItem` 36 + `FpsInventoryItemBase` 31 +
  `FpsInventoryInstantUseSwappableItem` 30 +
  `FpsInventoryQuickUseSwappableItem` 30 +
  `FpsInventoryInstantUseItem` 14 + `FpsInventoryQuickUseItem` 14 +
  `FpsInventoryBase` 12 + `IQuickSlotItem` 11.
- Techo: ~178 ocurrencias. Cadena de herencia larga: la raíz
  probable es la base (`FpsInventoryItemBase`/`IInventoryItem`);
  las derivadas caen en cascada aunque su código propio compile.

### Detrás de la capa
- `FpsSettings` 69, `PoolManager` 38, `OriginShift` 36,
  `NeoFpsTimeScale` 22 (CS0103), `BaseMenu`/`MultiInputSlider`
  18/18, `Collider` CS1061 17, tipos ausentes `QualitySettings` 9
  / `LineRenderer` 9 / `HumanBodyBones` 8 / `Mesh` 7.
- Solo entran en el mapa si son raíz de un hub; con los datos
  actuales no se puede afirmar cuáles lo son. `FpsSettings` (69)
  es candidato a raíz transversal (los hubs de personaje/armas
  suelen leer ajustes), pero afirmarlo sin el volcado sería
  inventar la dependencia.

## Huecos de fachada verificados por grep en main

Verificado en `managed/GlassEngine.Core/` sobre `a83d3ed`:

- **`QualitySettings`: ausente** (sin clase). Tipo Unity general:
  ajustes de calidad (vSyncCount, antiAliasing, shadowDistance,
  pixelLightCount, GetQualityLevel/SetQualityLevel…).
- **`LineRenderer`: ausente** (sin clase; existe `Renderer` base).
  Componente Unity general.
- **`HumanBodyBones`: ausente** (sin enum; existe `Animator` sin
  `GetBoneTransform`). Mecanismo general de huesos humanoides.
- **`Mesh`: ausente** como tipo (hay `MeshRenderer`,
  `MeshCollider.sharedMesh` tipado `object?`). Tipo Unity
  general; su ausencia degrada también `sharedMesh`.
- **`Collider` CS1061 (17)**: la clase expone solo `isTrigger`,
  `enabled`, `attachedRigidbody`, `bounds`. Faltan miembros Unity
  generales: `material`/`sharedMaterial` (no existe
  `PhysicMaterial` en la fachada), `contactOffset`,
  `ClosestPoint`, `Raycast`, `providesContacts`,
  `includeLayers`/`excludeLayers`. Cuál de ellos es el CS1061
  medido no se puede saber sin el volcado; el paquete debe
  cubrir el conjunto general, no el símbolo concreto.
- **`NeoFpsTimeScale` CS0103 (22)**: CS0103 es nombre no
  declarado en el propio código convertido, no tipo ausente de
  fachada: apunta a un definidor que cayó (cascada) o a un
  símbolo del convertidor. `Time.timeScale` sí existe en la
  fachada (`UnityEngine.cs:971`). No es paquete de fachada hasta
  ver el error literal.

## Propuesta de paquetes (desbloqueo/esfuerzo)

Ordenados por esfuerzo bajo y mecanismo general primero; el
desbloqueo real se mide con la simulación sobre el volcado
antes de implementar cada uno.

1. **Tipos ausentes generales**: `QualitySettings`,
   `LineRenderer`, `HumanBodyBones` (+ `Animator.GetBoneTransform`
   devolviendo null/transform según hueso si el mecanismo lo
   permite), `Mesh` como tipo con `sharedMesh` tipado.
   Esfuerzo: bajo-medio, todo fachada C# sin puente nuevo salvo
   LineRenderer si se quiere dibujo real (primera pasada: datos
   + posiciones, dibujo anotado). Techo directo: 33 ocurrencias,
   más la cascada de definidores que los usen.
2. **Collider completo**: `PhysicMaterial` + `material`/
   `sharedMaterial`, `contactOffset`, `ClosestPoint` (con el
   puente de física existente), `Raycast` sobre el collider,
   `providesContacts`, `includeLayers`/`excludeLayers`.
   Esfuerzo: medio. Techo directo: 17 CS1061 + cascada.
3. **Raíz de personaje** (tras volcado): los símbolos generales
   que tumben el definidor de `ICharacter`/`IDamageSource`.
   Techo de cascada: ~193 ocurrencias, la mayor palanca.
4. **Raíz de inventario** (tras volcado): símbolos que tumben
   `IInventoryItem`/`FpsInventoryItemBase`. Techo: ~178.
5. **Raíz de armas** (tras volcado): símbolos que tumben
   `IModularFirearm`/`IWieldableTool`. Techo: ~97.

Los paquetes 3–5 no se pueden concretar sin el volcado por
archivo: concretarlos ahora sería adivinar símbolos. En cuanto
Rayo pase el volcado o el corpus, la simulación da el orden
real por desbloqueo y el primer paquete se trabaja en el acto,
como quedó ordenado.

## Consumo

0 llamadas. Sin implementación, como se ordenó.
