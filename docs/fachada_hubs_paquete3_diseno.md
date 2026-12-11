# Diseño listo-para-implementar: paquete 3 de hubs (tipos ausentes restantes)

Solo diseño, sin implementar hasta la orden de Rayo tras su
verificación de los paquetes 1+2 y la remedición del censo.

## Medición sobre el volcado

Simulación mecánica sobre `censo-por-archivo-2026-12-11.jsonl`
(mismo método y misma cautela: techo, no promesa):

- Paquetes 1+2: techo **330** de 528 en cuarentena.
- Incremento por familia restante: Animación **+8**, UI
  ambiguos +7, UI canvas +7, varios +7, MaterialPropertyBlock
  +6, Audio +4, TrailRenderer +2, constraints/joints +1.
- Todas las familias restantes juntas: techo **373** (+43).

Quedan 27 archivos en ronda 0 tras los paquetes 1+2, todos por
tipos ausentes o ambiguos de fachada. Propuesta: un paquete 3
con todas las familias (son tipos de datos/componentes sin
puente nuevo, como el paquete 1), en el orden de abajo. Si Rayo
prefiere partirlo, el corte natural es Animación+MaterialPropertyBlock
primero (+14) y el resto después.

## Familias y diseño

### 1. Animación (+8)

Ausentes: `AnimationClip`, `RuntimeAnimatorController`,
`AnimatorOverrideController`, `StateMachineBehaviour`,
`AvatarIKGoal`, `AvatarIKHint`.

- `AnimationClip : Object` datos: `length`, `frameRate`,
  `wrapMode` (enum `WrapMode` si no existe), `events`
  (`AnimationEvent[]` mínimo), `isLooping`, `empty`.
- `RuntimeAnimatorController : Object` con
  `animationClips` (array vacío v1 declarado).
- `AnimatorOverrideController : RuntimeAnimatorController` con
  indexador por clip/nombre sobre diccionario local y
  `runtimeAnimatorController`.
- `StateMachineBehaviour : ScriptableObject` con los callbacks
  virtuales de Unity (OnStateEnter/Update/Exit, OnStateMachineEnter/Exit)
  sin invocar en v1, declarado; necesita `AnimatorStateInfo`
  mínimo (struct con shortNameHash/fullPathHash/normalizedTime/length).
- `AvatarIKGoal`/`AvatarIKHint` enums con valores oficiales
  (LeftFoot=0, RightFoot=1, LeftHand=2, RightHand=3;
  LeftKnee=0, RightKnee=1, LeftElbow=2, RightElbow=3) y
  `Animator.SetIKPositionWeight/GetIKPosition/...` como respaldo
  declarado sin IK nativo, si el censo los pide al compilar.

### 2. MaterialPropertyBlock (+6)

- Clase de datos con `SetFloat/SetInt/SetColor/SetVector/SetTexture`,
  `GetFloat/...`, `Clear`, `isEmpty`, sobre diccionarios locales.
- `Renderer.SetPropertyBlock/GetPropertyBlock` respaldo local
  declarado (sin efecto GPU v1, como LineRenderer).

### 3. UI ambiguos (+7): RawImage, InputField, ScrollRect

Causa raíz verificada en la fachada: existen duplicados planos
en `UnityEngine` (`UnityEngine.cs`: RawImage, InputField,
ScrollRect como Component) y los reales en `UnityEngine.UI`
(`UnityEngineUI.cs`). El código con ambos `using` da CS0104.
Arreglo: retirar los duplicados planos (verificar usos internos
antes; si algo los usa, migrarlo al de UI) — en Unity esos tipos
solo existen en UnityEngine.UI.

### 4. UI canvas (+7)

Ausentes: `CanvasRenderer`, `ICanvasElement`, `UIVertex`,
`VertexHelper`, `SelectionState` (de Selectable).

- `CanvasRenderer : Component` datos (materialCount, cull,
  SetMaterial/GetMaterial respaldo).
- `ICanvasElement` interfaz (Rebuild, LayoutComplete,
  GraphicUpdateComplete, IsDestroyed) en UnityEngine.UI;
  `CanvasUpdate` enum acompañante.
- `UIVertex` struct con campos Unity (position, normal, color,
  uv0..uv3, tangent) y `simpleVert`.
- `VertexHelper` con listas locales y AddVert/AddTriangle/Clear.
- `SelectionState` enum dentro de Selectable si no existe.

### 5. Varios (+7)

- `ISerializationCallbackReceiver` interfaz
  (OnBeforeSerialize/OnAfterDeserialize).
- `RequireComponent` atributo con constructores Unity
  (Type, Type+Type, Type+Type+Type); verificar por qué el
  censo da CS1729 si ya existe alguna forma.
- `Animations` CS0234: es `UnityEngine.Animations` (namespace
  de constraints); lo cubre la familia 7.

### 6. Audio (+4)

Ausentes como componentes: `AudioListener` (existe una clase
estática interna en `Audio/AudioListener.cs`, no el componente
UnityEngine), `AudioHighPassFilter`, `AudioLowPassFilter`,
`AudioDistortionFilter`, `AudioReverbFilter`.

- Componentes `Behaviour` con sus propiedades Unity
  (cutoffFrequency, highpassResonanceQ, distortionLevel,
  reverbPreset + `AudioReverbPreset` enum) en respaldo local
  declarado; el motor de audio no aplica filtros todavía.
- `AudioListener` componente con `volume`/`pause` estáticos
  delegando si el audio nativo los expone; si no, respaldo
  declarado.

### 7. TrailRenderer (+2) y constraints/joints (+1)

- `TrailRenderer : Renderer` datos como LineRenderer (time,
  startWidth/endWidth, startColor/endColor, minVertexDistance,
  emitting, Clear) sin dibujo v1 declarado.
- `ParentConstraint : Behaviour` en `UnityEngine.Animations`
  con fuentes (`ConstraintSource` struct) respaldo; 
  `HingeJoint : Joint` y `JointMotor` struct: verificar qué
  existe de Joint en la fachada antes de diseñar el resto.

## Sonda y riesgos

Sonda `SondaTiposRestantes` en Play por familia con valores
medidos, como los paquetes 1 y 2. Riesgos: bajo en tipos de
datos; el punto delicado es retirar los duplicados UI planos
(verificar usos internos y suite completa) y `StateMachineBehaviour`
necesita el struct AnimatorStateInfo para compilar los callbacks.
Desbloqueo real: la remedición tras este paquete.

Consumo del diseño: 0 llamadas.
