# Diseño listo-para-implementar: paquete 1 de hubs (tipos ausentes)

Anexo al análisis `fachada_hubs_analisis.md`. Sin implementación
todavía (orden de Rayo: análisis primero). Comportamiento Unity
verificado en documentación oficial (docs.unity.com /
docs.unity3d.com, Scripting API: QualitySettings, LineRenderer,
HumanBodyBones) y patrones verificados en la fachada de main
`a83d3ed` (`managed/GlassEngine.Core/`).

Patrones de la fachada que el paquete sigue:

- Un archivo por familia: `UnityEngine<Tema>.cs`, namespace
  `UnityEngine`, XML-doc en español declarando divergencias v1
  (como `Renderer.cs`: respaldo local cuando el puente no expone
  el mecanismo, declarado en el propio miembro).
- Componentes derivan de `Component`/`Behaviour`/`Renderer` según
  Unity; `AddComponent<T>` ya instancia cualquier `Component`
  por reflexión, no hace falta registro nuevo para tipos puros
  de datos.
- Nada de puente nativo nuevo en este paquete salvo que se
  declare: primera pasada = datos fieles + comportamiento
  observable desde C#; el dibujo/efecto GPU queda anotado.

## 1. QualitySettings (9 ocurrencias)

Unity: clase sellada que hereda de `Object`, interfaz de los
ajustes de calidad; niveles arbitrarios definidos en el proyecto,
cambiables en runtime. Miembros estáticos: `antiAliasing`,
`vSyncCount`, `shadowDistance`, `shadows`, `count`, `names`,
`activeColorSpace`, `anisotropicFiltering`, `pixelLightCount`,
`shadowResolution`, `shadowCascades`, `masterTextureLimit` /
`globalTextureMipmapLimit`, `realtimeReflectionProbes`,
`billboardsFaceCameraPosition`, `softParticles`,
`particleRaycastBudget`, `asyncUploadTimeSlice`,
`asyncUploadBufferSize`, `asyncUploadPersistentBuffer`,
`lodBias`, `maximumLODLevel`, `skinWeights`,
`streamingMipmapsActive`, `resolutionScalingFixedDPIFactor`;
métodos `GetQualityLevel()`, `SetQualityLevel(int[, bool])`,
`IncreaseLevel([bool])`, `DecreaseLevel([bool])`,
`GetQualitySettings()`.

Diseño GlassEnginer:

- Archivo nuevo `UnityEngineQualitySettings.cs`:
  `public sealed class QualitySettings : Object` con estado
  estático en respaldo local (patrón Renderer.enabled): un nivel
  actual (defecto 0), `count = 1`, `names = ["Default"]` en v1
  (un solo nivel: el motor no tiene presets de proyecto todavía;
  declarado). Propiedades estáticas con valores por defecto
  Unity-razonables (vSyncCount 1, antiAliasing 0,
  shadowDistance 150, pixelLightCount 1, lodBias 1…), get/set
  sobre el respaldo.
- `SetQualityLevel` acota al rango [0, count); `Increase/Decrease`
  mueven dentro del rango. Sin efecto GPU en v1, declarado en
  XML-doc por miembro agrupado.
- Enums acompañantes que Unity expone en el mismo espacio:
  `ShadowQuality` (Disable/HardOnly/All), `ShadowResolution`,
  `AnisotropicFiltering`, `ColorSpace`, `SkinWeights`,
  `ShadowmaskMode`, `ShadowProjection`. Sin ellos, el código que
  lee `QualitySettings.shadows` no compila aunque la clase
  exista: entran en el paquete.
- Tests: sonda C# en Play que lee/escribe cada propiedad, cambia
  nivel y comprueba acotado; físico con log de valores.
- Riesgo: bajo. Sin puente, sin modelo de datos.

## 2. LineRenderer (9 ocurrencias)

Unity: componente que dibuja líneas libres en 3D. Propiedades:
`positionCount`, `startWidth`/`endWidth`, `startColor`/
`endColor`, `useWorldSpace`, `loop`, `alignment`
(`LineAlignment`), `widthCurve`, `colorGradient`,
`numCornerVertices`, `numCapVertices`, `textureMode`
(`LineTextureMode`), `shadowBias`, `generateLightingData`;
métodos `SetPosition/GetPosition`, `SetPositions/GetPositions`,
`BakeMesh`. Hereda de `Renderer` (enabled, material, bounds).

Diseño:

- Archivo nuevo `UnityEngineLineRenderer.cs`:
  `public class LineRenderer : Renderer` con respaldo local de
  posiciones (`List<Vector3>`), anchos, colores, useWorldSpace
  (defecto true en Unity), loop. `positionCount` redimensiona
  rellenando con cero; `SetPosition` fuera de rango: Unity lanza
  / ignora según versión — se acota en silencio y se declara
  (patrón de la fachada ante índices inválidos: verificar el
  patrón vigente al implementar).
- Enums `LineAlignment` (View/TransformZ) y `LineTextureMode`
  (Stretch/Tile/DistributePerSegment/RepeatPerSegment).
- `widthCurve`/`colorGradient`: tipos `AnimationCurve` y
  `Gradient` — verificar si `Gradient` existe en la fachada; si
  no, entra como tipo de datos mínimo en el mismo paquete o se
  anota como hueco siguiente (no fingir).
- Dibujo real: NO en este paquete. El renderer Vulkan no tiene
  camino de líneas; primera pasada datos + `bounds` calculado de
  las posiciones (observable y fiel). Dibujo = frente de render
  de Rayo, anotado con su motivo.
- Tests: sonda que crea el componente con AddComponent, fija 3
  posiciones, lee de vuelta, cambia positionCount y comprueba
  bounds; físico en Play con log.
- Riesgo: bajo en datos; el riesgo es prometer dibujo: declarado.

## 3. HumanBodyBones + Animator.GetBoneTransform (8 ocurrencias)

Unity: enum de 55 huesos humanoides (Hips, Spine, Chest,
UpperChest, Neck, Head, hombros/brazos/manos, piernas/pies,
dedos con falanges, ojos, Jaw, terminador `LastBone`).
`Animator.GetBoneTransform(HumanBodyBones)` devuelve el
`Transform` del hueso mapeado o null si el avatar no lo tiene;
`Animator.isHuman`, `avatar`, `humanScale` acompañan.

Diseño:

- Enum completo con los valores numéricos de Unity (el orden
  importa: código que itera `0..LastBone` o serializa el entero
  debe ver los mismos números; verificar la tabla oficial al
  implementar y citarla en el código).
- `Animator.GetBoneTransform`: sin sistema de avatar humanoide
  en el motor, devuelve null siempre en v1, declarado. Es el
  comportamiento Unity fiel para un rig no humanoide. Mejora
  posible sin avatar: buscar hijo por nombre canónico del hueso
  (Hips/Head/LeftHand…) en la jerarquía — mecanismo general,
  no parche NeoFPS; se propone como v1.1 si Rayo lo quiere,
  porque un nombre coincidente no garantiza el hueso.
- `Animator.isHuman => false`, `humanScale => 1` declarados.
- Archivo: junto al Animator existente (`UnityEngine.cs`) o
  `UnityEngineHumanoid.cs` nuevo; se prefiere nuevo para no
  engordar el monolito.
- Tests: sonda que itera el enum hasta LastBone, pide huesos y
  comprueba null sin excepción; físico en Play.
- Riesgo: bajo. El único cuidado es la tabla numérica exacta.

## 4. Mesh tipado (7 ocurrencias)

Unity: `Mesh : Object` con `vertices`, `normals`, `uv`,
`triangles`, `bounds`, `vertexCount`, `subMeshCount`,
`name`, `Clear()`, `RecalculateBounds/Normals`,
`SetVertices/SetTriangles`… y `MeshFilter.sharedMesh/mesh`.

Estado en la fachada: no existe `Mesh` ni `MeshFilter`;
`MeshCollider.sharedMesh` es `object?`.

Diseño:

- Archivo nuevo `UnityEngineMesh.cs`: `public class Mesh :
  Object` como contenedor de datos (arrays de vértices/normales/
  uv/triángulos en respaldo local), `bounds` calculado,
  `vertexCount`, `Clear`, `RecalculateBounds`. Sin subida a GPU
  en v1, declarado: crear una Mesh por código y asignarla no
  cambia lo dibujado todavía (eso exige puente de mallas
  dinámicas, frente aparte).
- `MeshFilter : Component` con `sharedMesh`/`mesh` tipados
  sobre el mismo respaldo; `MeshCollider.sharedMesh` pasa de
  `object?` a `Mesh?` (cambio de firma: verificar que nada en
  el repo asigna otro tipo; el convertidor no toca la fachada).
- Riesgo: medio-bajo. El cambio de tipo de `sharedMesh` es el
  punto a vigilar en la suite; el resto es datos.
- Tests: sonda que construye una Mesh (triángulo), comprueba
  vertexCount/bounds, la asigna a MeshFilter y MeshCollider y
  la lee de vuelta; físico en Play.

## Orden interno propuesto

1. HumanBodyBones + GetBoneTransform (enum + null fiel, lo más
   barato y sin decisiones).
2. QualitySettings + enums (estado estático, sin puente).
3. Mesh + MeshFilter + sharedMesh tipado (toca una firma
   existente: suite completa tras este paso).
4. LineRenderer datos + bounds (dibujo anotado a render).

Cada paso con su sonda física y la suite del bloque al cierre,
como manda el cierre de bloque. Desbloqueo directo medido: 33
ocurrencias; la cascada real se mide con el volcado del censo
cuando Rayo lo pase (método en el análisis).

Consumo del diseño: 0 llamadas.
