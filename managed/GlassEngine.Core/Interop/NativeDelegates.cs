using System;
using System.Runtime.InteropServices;

namespace GlassEngine.Core.Interop;

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetTransformDelegate(ulong entityId, out TransformData transform);

// Puente de jerarquía (F-Dungeon): padre y transform de mundo.
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong GetParentDelegate(ulong entityId);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetParentDelegate(ulong entityId, ulong parentId);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetWorldTransformDelegate(ulong entityId, out TransformData transform);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetWorldTransformDelegate(ulong entityId, ref TransformData transform);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetChildCountDelegate(ulong entityId);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong GetChildDelegate(ulong entityId, uint index);
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetEntityNameDelegate(ulong entityId, IntPtr buffer, int capacity);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetTransformDelegate(ulong entityId, ref TransformData transform);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int GetTransformsBatchDelegate(IntPtr ids, IntPtr data, int cap);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetTransformsBatchDelegate(IntPtr ids, IntPtr data, int count);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void LogMessageDelegate(int level, IntPtr utf8Message);

// ---------------------------------------------------------------------------
// Carga de escenas: mismo patron reverse-P/Invoke que las demas fronteras.
// ---------------------------------------------------------------------------

/// <summary>Encola la carga de una escena. Devuelve 0 si quedo encolada.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneLoadDelegate(IntPtr sceneNameUtf8);

/// <summary>Escribe el nombre de la escena activa; con cap=0 solo informa el tamano.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneActiveNameDelegate(IntPtr buffer, UIntPtr capacity);

/// <summary>Numero de escenas del proyecto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneCountDelegate();

/// <summary>Escribe el nombre de la escena en la posicion indicada.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneNameAtDelegate(int index, IntPtr buffer, UIntPtr capacity);

// ---------------------------------------------------------------------------
// Aplicación (UnityEngine.Application, PS-1): estado del anfitrión e
// información del proyecto abierto.
// ---------------------------------------------------------------------------

/// <summary>1 si el motor está en Play (Application.isPlaying).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationIsPlayingDelegate();

/// <summary>1 si el anfitrión es el editor (Application.isEditor).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationIsEditorDelegate();

/// <summary>Escribe un campo de texto del proyecto por clave; con cap=0 solo informa el tamano.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationGetInfoDelegate(IntPtr keyUtf8, IntPtr buffer, UIntPtr capacity);

/// <summary>Numero de escenas en scenes_in_build del proyecto abierto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationSceneCountDelegate();

/// <summary>Escribe la ruta de la escena del build en la posicion indicada.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationScenePathAtDelegate(int index, IntPtr buffer, UIntPtr capacity);

/// <summary>Tope de fotogramas pedido por los scripts (-1 = defecto de la plataforma).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ApplicationGetTargetFrameRateDelegate();

/// <summary>Fija el tope de fotogramas que el bucle principal honra.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void ApplicationSetTargetFrameRateDelegate(int value);

/// <summary>Levanta la petición de salida (Application.Quit).</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void ApplicationRequestQuitDelegate();

// ---------------------------------------------------------------------------
// Puente de metadatos SMB (InitAnimatorBehaviourBridge).
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorStateMachineJsonDelegate(ulong entityId, IntPtr buf, nuint cap);

// LightProbes (UnityEngine.LightProbes, PS-5): registro real de probes del
// motor. El registro está vacío por construcción: el motor no tiene tipo de
// probe ni datos de probe en su formato de escena.
// ---------------------------------------------------------------------------

/// <summary>Número de registros del registro real de probes.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightProbesCountDelegate();

/// <summary>Reconstruye la estructura de interpolación y devuelve el número de tetraedros.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightProbesTetrahedralizeDelegate();

/// <summary>Tetraedros resultantes de la última reconstrucción.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightProbesTetrahedraCountDelegate();


// ---------------------------------------------------------------------------
// Captura de pantalla (UnityEngine.ScreenCapture, PS-6): el anfitrión publica
// el último frame de juego (RGBA32, fila 0 abajo) y la fachada lo lee por
// estos dos callbacks.
// ---------------------------------------------------------------------------

/// <summary>Tamaño y secuencia del frame publicado; 0 si hay frame, -1 si no.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int CaptureScreenSizeDelegate(out int width, out int height, out long secuencia);

/// <summary>Copia los píxeles RGBA32 (fila 0 abajo) al búfer; bytes escritos o -1.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int CaptureScreenPixelsDelegate(IntPtr buffer, int capacity);
// ---------------------------------------------------------------------------
// Animacion con piel (Animator.Play, bloque de skinning).
// ---------------------------------------------------------------------------

/// <summary>
/// Pide que la entidad reproduzca el clip indicado. Devuelve 0 si el motor
/// acepto la peticion, -1 si la entidad no existe.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorPlayDelegate(ulong entityId, IntPtr clipNameUtf8);

/// <summary>
/// Fija un parámetro del controlador de animación (bloque FSM):
/// kind 0 = bool, 1 = float, 2 = trigger. Devuelve 0 si el motor aceptó.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorSetParamDelegate(ulong entityId, IntPtr nameUtf8, int kind, float value);

/// <summary>
/// Escribe el estado actual de la máquina en el búfer (protocolo de dos
/// llamadas: con búfer nulo devuelve los bytes necesarios). Sin
/// controlador, el estado es el clip en curso.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorCurrentStateDelegate(ulong entityId, IntPtr buffer, UIntPtr capacity);

/// <summary>
/// Salto con fundido (bloque FSM): a un estado con controlador, o
/// crossfade libre entre clips sin él. Devuelve 0 si el motor aceptó.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorCrossFadeDelegate(ulong entityId, IntPtr nameUtf8, float fade);


// Puente de lectura del Animator (InitAnimatorReadBridge, PE-2/PE-3/PE-4).
// Mismo orden que la tabla ABI.
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorGetParamDelegate(ulong entityId, IntPtr name, out float value);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorResetTriggerDelegate(ulong entityId, IntPtr name);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorParameterCountDelegate(ulong entityId);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorParameterAtDelegate(ulong entityId, int index, IntPtr nameBuf, nuint nameCap, out int kind);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorStateNamesDelegate(ulong entityId, IntPtr curBuf, nuint curCap, IntPtr fromBuf, nuint fromCap);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorStateTimesDelegate(ulong entityId, IntPtr outTimes);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorHasControllerDelegate(ulong entityId);

// Puente de parámetros vector (InitAnimatorVectorBridge).
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorSetVectorDelegate(ulong entityId, IntPtr name, float x, float y, float z);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int AnimatorGetVectorDelegate(ulong entityId, IntPtr name, IntPtr outXyz);

// ---------------------------------------------------------------------------
// Punto de interacción de los grafos (Shader.SetInteractionPoint).
// ---------------------------------------------------------------------------

/// <summary>
/// Publica el punto de interacción de los grafos: posición de mundo del
/// intruso y su radio de influencia (el vec4 global GraphGlobals).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetInteractionPointDelegate(float x, float y, float z, float radius);

/// <summary>
/// Limpia el punto de interacción: vuelve a su valor inactivo y los
/// grafos dejan de reaccionar.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void ClearInteractionPointDelegate();

/// <summary>
/// Publica la interacción con huella de caja en planta: centro de mundo,
/// semiejes de la caja en su marco local (halfX a lo largo de su eje X,
/// halfZ a lo largo de su eje Z) y su rotación Y en radianes. Viaja por
/// su propio puente (<c>InitInteractionBoxBridge</c>), separado del del
/// punto esférico.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void SetInteractionBoxDelegate(float x, float y, float z, float halfX, float halfZ, float yaw);

// ---------------------------------------------------------------------------
// Globales con nombre (R6-A, Shader.SetGlobal*).
// ---------------------------------------------------------------------------

/// <summary>
/// Publica un global float con nombre. El nombre llega como UTF-8.
/// Devuelve el código de estado del registro Rust (0 = ok).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetGlobalFloatDelegate(IntPtr nameUtf8, float value);

/// <summary>
/// Publica un global Vector3 con nombre. El nombre llega como UTF-8.
/// Devuelve el código de estado del registro Rust (0 = ok).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetGlobalVectorDelegate(IntPtr nameUtf8, float x, float y, float z);

/// <summary>
/// Publica un global Color RGBA con nombre. El nombre llega como UTF-8.
/// Devuelve el código de estado del registro Rust (0 = ok).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetGlobalColorDelegate(IntPtr nameUtf8, float r, float g, float b, float a);

/// <summary>
/// Publica una textura global: nombre del global, modelo GLB e índice de imagen.
/// Devuelve el código de estado del registro Rust (0 = ok).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SetGlobalTextureDelegate(IntPtr nameUtf8, IntPtr modelUtf8, int image);

/// <summary>
/// Devuelve el global con nombre a cero y libera su ranura.
/// Devuelve el código de estado del registro Rust (0 = ok).
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ClearGlobalDelegate(IntPtr nameUtf8);

// ---------------------------------------------------------------------------
// Instanciación real de entidades (GameObject.Spawn / EntityPool).
// ---------------------------------------------------------------------------

/// <summary>
/// Crea una entidad en la escena viva desde la especificación. Devuelve
/// el id asignado, o 0 si el motor rechazó el spawn.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong EntitySpawnDelegate(ref SpawnSpecData spec);

/// <summary>
/// Destruye una entidad: sale de la escena y su cuerpo y colliders salen
/// del mundo físico. Devuelve 0 si existía, -1 si no.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntityDestroyDelegate(ulong entityId);

/// <summary>
/// Marca una entidad con DontDestroyOnLoad: el cambio de escena no la
/// destruye a ella ni a sus descendientes. Devuelve 0 si existía, -1 si no.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntityDontDestroyOnLoadDelegate(ulong entityId);

/// <summary>
/// Consulta si una entidad es superviviente DontDestroyOnLoad
/// (ella o un ancestro marcado; el subárbol de la raíz marcada
/// sobrevive entero). Devuelve 1 si es superviviente, 0 si existe
/// sin marca y -1 si no existe.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntityIsDontDestroyOnLoadDelegate(ulong entityId);

/// <summary>
/// Clona una entidad viva con todo su subárbol (PS-3, base de
/// Object.Instantiate): devuelve el id de la entidad raíz copia,
/// o 0 si la entidad no existe o el motor no soporta la clonación.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong EntityCloneDelegate(ulong entityId);

/// Crea una entidad VACÍA en la escena viva (paquete 4): como el
/// `new GameObject()` de Unity — solo Transform, sin malla, sin física
/// y sin script. Recibe el nombre en UTF-8 sin NUL con su longitud.
/// Devuelve el id de la entidad creada, o 0 si el motor la rechazó.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong CreateEmptyEntityDelegate(IntPtr nameUtf8, UIntPtr nameLen);

/// <summary>
/// Lee el `.so.json` del ScriptableObject con este guid (paquete 2).
/// Protocolo de cadena de la casa: con `cap == 0` devuelve la longitud del
/// JSON sin escribir (la sonda de `ReadNativeString`); si no, copia el JSON
/// con NUL final y devuelve su longitud; negativo si el guid no resuelve.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int ScriptableObjectJsonDelegate(IntPtr guidUtf8, UIntPtr guidLen, IntPtr outBuffer, UIntPtr capacity);

/// <summary>
/// Activa (1) o desactiva (0) una entidad: la inactiva no se dibuja y no
/// tiene cuerpo; al reactivarla el cuerpo se recrea. Devuelve 0 si la
/// entidad existe, -1 si no.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntitySetActiveDelegate(ulong entityId, byte active);

/// <summary>
/// Fija la niebla de la escena en vivo (color RGB lineal, cerca y
/// lejos en metros). Devuelve 0 si la escena tenía niebla que fijar.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneSetFogDelegate(float r, float g, float b, float near, float far);

/// <summary>
/// Fija el FOV (grados) de la cámara principal en vivo. Devuelve 0
/// si la escena tenía cámara principal que ajustar.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int SceneSetCameraFovDelegate(float fov);

/// <summary>Número de entidades de la escena viva, o -1 sin puente.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntityCountDelegate();

/// <summary>
/// Escribe los conteos (cuerpos, colliders) del mundo físico vivo.
/// Devuelve 0 si el puente respondió, -1 si no.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int EntityPhysicsCountsDelegate(out int bodies, out int colliders);

/// <summary>
/// Instancia un Prefab (.prefab.json) por nombre o ruta UTF-8 y
/// posición de mundo; devuelve el id de la raíz creada o 0 si el
/// motor lo rechazó. Puente <c>InitPrefabBridge</c>.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate ulong InstantiatePrefabNative(IntPtr path, float x, float y, float z);// ---------------------------------------------------------------------------
// Luces: mismo patron reverse-P/Invoke que las demas fronteras.
// ---------------------------------------------------------------------------

/// <summary>Fija el color de la luz de la entidad. Devuelve 0 si el motor acepto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetColorDelegate(ulong entityId, float r, float g, float b);

/// <summary>Fija la intensidad de la luz de la entidad. Devuelve 0 si el motor acepto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetIntensityDelegate(ulong entityId, float intensity);
public delegate int LightGetIntensityDelegate(ulong entityId, out float intensity);

/// <summary>
/// Delegado para establecer el tipo de una luz (Directional/Point/Spot) desde Rust.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetTypeDelegate(ulong entityId, int type);

/// <summary>
/// Delegado para establecer el rango (radio de influencia) de una luz desde Rust.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetRangeDelegate(ulong entityId, float range);

/// <summary>
/// Delegado para establecer los ángulos del cono de una luz tipo Spot (exterior e interior) desde Rust.
/// </summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetSpotAnglesDelegate(ulong entityId, float outerDeg, float innerDeg);

/// <summary>Establece el interruptor de sombra de la luz (0 = no proyecta, 1 = proyecta). Devuelve 0 si el motor acepto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightSetCastShadowDelegate(ulong entityId, int value);

/// <summary>Lee el interruptor de sombra de la luz de la entidad. Devuelve 0 si el motor acepto.</summary>
[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int LightGetCastShadowDelegate(ulong entityId, out int value);

public delegate int UiSetTextDelegate(ulong entityId, IntPtr textUtf8);
public delegate int UiSetFontSizeDelegate(ulong entityId, float fontSize);
public delegate int UiSetTextColorDelegate(ulong entityId, float r, float g, float b, float a);
public delegate int UiSetImageSpriteDelegate(ulong entityId, IntPtr spriteUtf8);
public delegate int UiSetImageColorDelegate(ulong entityId, float r, float g, float b, float a);
public delegate int UiSetButtonColorDelegate(ulong entityId, float r, float g, float b, float a);
public delegate int UiSetAnchoredPosDelegate(ulong entityId, float x, float y);
public delegate int UiSetSizeDeltaDelegate(ulong entityId, float x, float y);
    public delegate int UiSetBackgroundColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetBorderRadiusDelegate(ulong entityId, float tl, float tr, float br, float bl);
    public delegate int UiSetOpacityDelegate(ulong entityId, float opacity);
    public delegate int UiSetOverflowDelegate(ulong entityId, IntPtr overflowUtf8);
    public delegate int UiSetLetterSpacingDelegate(ulong entityId, float px);
    public delegate int UiSetBorderDelegate(ulong entityId, float width, float r, float g, float b, float a);
    public delegate int UiSetAnchorMinDelegate(ulong entityId, float x, float y);
    public delegate int UiSetAnchorMaxDelegate(ulong entityId, float x, float y);
    public delegate int UiSetPivotDelegate(ulong entityId, float x, float y);
    public delegate int UiSetRawImageTextureDelegate(ulong entityId, IntPtr textureUtf8);
    public delegate int UiSetRawImageColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetRawImageUvRectDelegate(ulong entityId, float x, float y, float w, float h);
    public delegate int UiSetAspectRatioFitterModeDelegate(ulong entityId, IntPtr modeUtf8);
    public delegate int UiSetAspectRatioFitterRatioDelegate(ulong entityId, float ratio);
    public delegate int UiSetTextBoldDelegate(ulong entityId, int value);
    public delegate int UiSetTextItalicDelegate(ulong entityId, int value);
    public delegate int UiSetTextAutoSizeDelegate(ulong entityId, int value);
    public delegate int UiSetTextMinSizeDelegate(ulong entityId, float value);
    public delegate int UiSetTextMaxSizeDelegate(ulong entityId, float value);
    public delegate int UiSetImageTypeDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetImageBorderDelegate(ulong entityId, float l, float b, float r, float t);
    public delegate int UiSetImageFillAmountDelegate(ulong entityId, float value);
    public delegate int UiSetImageFillMethodDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetImageFillOriginDelegate(ulong entityId, int value);
    public delegate int UiSetButtonColorNormalDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetButtonColorHighlightedDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetButtonColorPressedDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetButtonColorSelectedDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetButtonColorDisabledDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetButtonColorMultiplierDelegate(ulong entityId, float value);
    public delegate int UiSetButtonFadeDurationDelegate(ulong entityId, float value);
    public delegate int UiSetButtonTransitionDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetInputTextDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetInputPlaceholderDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetInputFontSizeDelegate(ulong entityId, float value);
    public delegate int UiSetInputColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetInputContentTypeDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetInputCharacterLimitDelegate(ulong entityId, int value);
    public delegate int UiSetToggleIsOnDelegate(ulong entityId, int value);
    public delegate int UiSetToggleGraphicDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetToggleGroupDelegate(ulong entityId, ulong value);
    public delegate int UiSetToggleGroupAllowSwitchOffDelegate(ulong entityId, int value);
    public delegate int UiSetSliderMinValueDelegate(ulong entityId, float value);
    public delegate int UiSetSliderMaxValueDelegate(ulong entityId, float value);
    public delegate int UiSetSliderValueDelegate(ulong entityId, float value);
    public delegate int UiSetSliderWholeNumbersDelegate(ulong entityId, int value);
    public delegate int UiSetSliderDirectionDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetSliderFillColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetSliderHandleColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetScrollbarValueDelegate(ulong entityId, float value);
    public delegate int UiSetScrollbarSizeDelegate(ulong entityId, float value);
    public delegate int UiSetScrollbarNumberOfStepsDelegate(ulong entityId, int value);
    public delegate int UiSetScrollbarDirectionDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetScrollbarHandleColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetDropdownOptionsDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetDropdownValueDelegate(ulong entityId, int value);
    public delegate int UiSetShadowEffectColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetShadowEffectDistanceDelegate(ulong entityId, float x, float y);
    public delegate int UiSetOutlineEffectColorDelegate(ulong entityId, float r, float g, float b, float a);
    public delegate int UiSetOutlineEffectDistanceDelegate(ulong entityId, float x, float y);
    public delegate int UiSetOutlineUseGraphicAlphaDelegate(ulong entityId, int value);
    public delegate int UiSetMaskShowMaskGraphicDelegate(ulong entityId, int value);
    public delegate int UiSetScrollRectHorizontalDelegate(ulong entityId, int value);
    public delegate int UiSetScrollRectVerticalDelegate(ulong entityId, int value);
    public delegate int UiSetScrollRectMovementTypeDelegate(ulong entityId, IntPtr valueUtf8);
    public delegate int UiSetScrollRectElasticityDelegate(ulong entityId, float value);
    public delegate int UiSetScrollRectInertiaDelegate(ulong entityId, int value);
    public delegate int UiSetScrollRectDecelerationRateDelegate(ulong entityId, float value);
    public delegate int UiSetScrollRectScrollSensitivityDelegate(ulong entityId, float value);
    public delegate int UiSetScrollRectContentDelegate(ulong entityId, ulong value);
    public delegate int UiSetScrollRectHorizontalScrollbarDelegate(ulong entityId, ulong value);
    public delegate int UiSetScrollRectVerticalScrollbarDelegate(ulong entityId, ulong value);
    public delegate int UiSetScrollRectNormalizedPositionDelegate(ulong entityId, float x, float y);

/// <summary>Entidad del último arrastre del Canvas (drag &amp; drop).</summary>
public delegate ulong UiGetDraggedIdDelegate();

/// <summary>Casilla que recibió la última suelta del Canvas (0 = en vacío).</summary>
public delegate ulong UiGetDropTargetIdDelegate();

/// <summary>Info del botón nativo de una entidad (F10): devuelve 1 y
/// escribe 1/0 en <paramref name="interactable"/> si la entidad tiene
/// componente ui_button en la escena; 0 si no tiene.</summary>
public delegate int UiGetButtonInfoDelegate(ulong entityId, out int interactable);

/// <summary>Vértice de malla UI en el puente (36 bytes con pad).</summary>
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct UiMeshVertexFfi
{
    public float X, Y, R, G, B, A, U, V, Pad;
}

public delegate int UiSetCustomMeshDelegate(ulong entityId,
    UiMeshVertexFfi[] vertices, uint vertexCount,
    uint[] indices, uint indexCount, string textureName);
public delegate int UiClearCustomMeshDelegate(ulong entityId);
