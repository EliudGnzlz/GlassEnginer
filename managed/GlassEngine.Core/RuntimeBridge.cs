using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using GlassEngine.Core.Interop;

namespace GlassEngine.Core;

/// <summary>
/// Tipo de física con el que nace una entidad spawneada. Los valores son
/// el contrato con el FFI (campo <c>Physics</c> de
/// <see cref="SpawnSpecData"/>): no reordenar ni renumerar.
/// </summary>
public enum SpawnPhysicsKind
{
    /// <summary>Solo visual: sin cuerpo ni collider.</summary>
    None = 0,
    /// <summary>Cuerpo fijo de Rapier: suelos, muros, piezas de una sala.</summary>
    Static = 1,
    /// <summary>Cuerpo dinámico: cae, choca y la física escribe su transform.</summary>
    Dynamic = 2,
    /// <summary>Cuerpo cinemático: lo mueve el script y empuja a los dinámicos.</summary>
    Kinematic = 3,
}

public static class RuntimeBridge
{
    private static GetTransformDelegate? _getTransform;
    private static SetTransformDelegate? _setTransform;
    private static LogMessageDelegate? _logMessage;

    // Puente de jerarquía (F-Dungeon): un host anterior no lo vincula
    // y las envolturas caen a raíz/local, como un managed anterior.
    private static GetParentDelegate? _getParent;
    private static SetParentDelegate? _setParent;
    private static GetWorldTransformDelegate? _getWorldTransform;
    private static SetWorldTransformDelegate? _setWorldTransform;
    private static GetChildCountDelegate? _getChildCount;
    private static GetChildDelegate? _getChild;
    private static GetEntityNameDelegate? _getEntityName;

    private static PlayAudio2DDelegate? _playAudio2D;
    private static PlayAudio3DDelegate? _playAudio3D;
    private static SetAudioSourcePositionDelegate? _setAudioSourcePos;
    private static SetListenerTransformDelegate? _setListenerTransform;
    private static StopAudioDelegate? _stopAudio;
    private static PauseAudioDelegate? _pauseAudio;
    private static ResumeAudioDelegate? _resumeAudio;
    private static PlayAudio2DOnBusDelegate? _playAudio2DOnBus;
    private static PlayAudio3DOnBusDelegate? _playAudio3DOnBus;
    private static AudioClipInfoDelegate? _audioClipInfo;
    private static PlayAudio2DOnBusFiltrosDelegate? _playAudio2DOnBusFiltros;
    private static PlayAudio3DOnBusFiltrosDelegate? _playAudio3DOnBusFiltros;
    private static SetSourceFiltersDelegate? _setSourceFilters;
    private static SetListenerFiltersDelegate? _setListenerFilters;

    private static PlayParticlesDelegate? _playParticles;
    private static StopParticlesDelegate? _stopParticles;
    private static BurstParticlesDelegate? _burstParticles;

    private static CreateRigidBodyDelegate? _createRigidBody;
    private static AttachBoxColliderDelegate? _attachBoxCollider;
    private static AttachSphereColliderDelegate? _attachSphereCollider;
    private static ApplyImpulseDelegate? _applyImpulse;
    private static ApplyForceDelegate? _applyForce;
    private static GetPhysicsTransformDelegate? _getPhysicsTransform;
    private static SetPhysicsTransformDelegate? _setPhysicsTransform;
    private static RemoveRigidBodyDelegate? _removeRigidBody;
    private static GetLinearVelocityDelegate? _getLinearVelocity;
    private static SetLinearVelocityDelegate? _setLinearVelocity;
    private static CastRayDelegate? _castRay;
    private static CastSphereDelegate? _castSphere;
    private static OverlapSphereDelegate? _overlapSphere;
    private static GetBodyHandleDelegate? _getBodyHandle;
    private static CharacterCreateDelegate? _characterCreate;
    private static CharacterMoveDelegate? _characterMove;
    private static CharacterTeleportDelegate? _characterTeleport;
    private static CharacterDestroyDelegate? _characterDestroy;
    private delegate int SetLockedAxesDelegate(ulong handle, int bits);
    private delegate int GetLockedAxesDelegate(ulong handle);

    private static CharacterInfoDelegate? _characterInfo;
    private static CharacterLastMoveDelegate? _characterLastMove;
    private static SetInterpolationDelegate? _setInterpolation;
    private static SetLockedAxesDelegate? _setLockedAxes;
    private static GetLockedAxesDelegate? _getLockedAxes;

    // Paquete C de paridad RB/CC: setters/getters de CharacterController.
    private static CharacterSetDetectCollisionsDelegate? _characterSetDetectCollisions;
    private static CharacterGetDetectCollisionsDelegate? _characterGetDetectCollisions;
    private static CharacterSetOverlapRecoveryDelegate? _characterSetOverlapRecovery;
    private static CharacterGetOverlapRecoveryDelegate? _characterGetOverlapRecovery;
    private static CharacterSetStepOffsetDelegate? _characterSetStepOffset;
    private static CharacterGetStepOffsetDelegate? _characterGetStepOffset;
    private static CharacterSetMinMoveDistanceDelegate? _characterSetMinMoveDistance;
    private static CharacterGetMinMoveDistanceDelegate? _characterGetMinMoveDistance;
    private static CharacterSetCenterDelegate? _characterSetCenter;
    private static CharacterGetCenterDelegate? _characterGetCenter;
    private static CharacterSetMaterialDelegate? _characterSetMaterial;
    private static CharacterGetMaterialDelegate? _characterGetMaterial;
    private static MaterialCreateDelegate? _materialCreate;
    private static MaterialGetDelegate? _materialGet;
    private static MaterialSetDelegate? _materialSet;
    private static ColliderGetSharedMaterialDelegate? _colliderGetSharedMaterial;
    private static ColliderSetSharedMaterialDelegate? _colliderSetSharedMaterial;
    private static ColliderGetMaterialDelegate? _colliderGetMaterial;
    private static CastRayMaskedDelegate? _castRayMasked;
    private static OverlapBoxDelegate? _overlapBox;
    private static CharacterRaycastDelegate? _characterRaycast;
    private static CharacterClosestPointDelegate? _characterClosestPoint;
    private static CharacterClosestPointOnBoundsDelegate? _characterClosestPointOnBounds;
    private static CharacterSetSlopeLimitDelegate? _characterSetSlopeLimit;
    private static CharacterGetSlopeLimitDelegate? _characterGetSlopeLimit;
    private static CharacterSetEnabledDelegate? _characterSetEnabled;
    private static CharacterGetEnabledDelegate? _characterGetEnabled;
    private static CharacterSetIncludeLayersDelegate? _characterSetIncludeLayers;
    private static CharacterGetIncludeLayersDelegate? _characterGetIncludeLayers;
    private static CharacterSetExcludeLayersDelegate? _characterSetExcludeLayers;
    private static CharacterGetExcludeLayersDelegate? _characterGetExcludeLayers;
    private static CharacterBoundsDelegate? _characterBounds;
    private static CharacterGetShapeDelegate? _characterGetShape;
    private static CharacterSetShapeDelegate? _characterSetShape;
    // Fachada de física: gravedad, matriz de capas, enabled, NonAlloc.
    private static GetGravityDelegate? _getGravity;
    private static SetGravityDelegate? _setGravity;
    private static GetIgnoreLayerCollisionDelegate? _getIgnoreLayerCollision;
    private static SetIgnoreLayerCollisionDelegate? _setIgnoreLayerCollision;
    private static SetCollidersEnabledDelegate? _setCollidersEnabled;
    private static GetCollidersEnabledDelegate? _getCollidersEnabled;
    private static CastRayAllDelegate? _castRayAll;
    private static CastShapeDelegate? _castShape;
    private static CastShapeAllDelegate? _castShapeAll;
    private static OverlapSphereMaskedDelegate? _overlapSphereMasked;
    private static OverlapCapsuleDelegate? _overlapCapsule;
    private static GetColliderShapeDelegate? _getColliderShape;
    private static SetWheelDriveDelegate? _setWheelDrive;
    private static GetWheelInfoDelegate? _getWheelInfo;
    // .144: Layer Overrides por collider.
    private static ColliderSetIncludeLayersDelegate? _colliderSetIncludeLayers;
    private static ColliderGetIncludeLayersDelegate? _colliderGetIncludeLayers;
    private static ColliderSetExcludeLayersDelegate? _colliderSetExcludeLayers;
    private static ColliderGetExcludeLayersDelegate? _colliderGetExcludeLayers;
    private static ColliderSetLayerOverridePriorityDelegate? _colliderSetLayerOverridePriority;
    private static ColliderGetLayerOverridePriorityDelegate? _colliderGetLayerOverridePriority;
    private static AttachCapsuleColliderDelegate? _attachCapsuleCollider;
    private static AttachCylinderColliderDelegate? _attachCylinderCollider;
    private static SetMassDelegate? _setMass;
    private static GetMassDelegate? _getMass;
    private static SetLinearDampingDelegate? _setLinearDamping;
    private static GetLinearDampingDelegate? _getLinearDamping;
    private static SetAngularDampingDelegate? _setAngularDamping;
    private static GetAngularDampingDelegate? _getAngularDamping;
    private static SetSolverIterationsDelegate? _setSolverIterations;
    private static GetSolverIterationsDelegate? _getSolverIterations;
    private static SetGravityScaleDelegate? _setGravityScale;
    private static GetAngularVelocityDelegate? _getAngularVelocity;
    private static AddRelativeForceDelegate? _addRelativeForce;
    private static ApplyRelativeImpulseDelegate? _applyRelativeImpulse;
    private static GetAccumulatedForceDelegate? _getAccumulatedForce;
    private static GetAccumulatedTorqueDelegate? _getAccumulatedTorque;
    private static SetMaxDepenetrationVelocityDelegate? _setMaxDepenetrationVelocity;
    private static GetMaxDepenetrationVelocityDelegate? _getMaxDepenetrationVelocity;
    private static SetIncludeLayersDelegate? _setIncludeLayers;
    private static GetIncludeLayersDelegate? _getIncludeLayers;
    private static SetExcludeLayersDelegate? _setExcludeLayers;
    private static GetExcludeLayersDelegate? _getExcludeLayers;
    private static SetSolverVelocityIterationsDelegate? _setSolverVelocityIterations;
    private static GetSolverVelocityIterationsDelegate? _getSolverVelocityIterations;
    private static SetAutomaticCenterOfMassDelegate? _setAutomaticCenterOfMass;
    private static GetAutomaticCenterOfMassDelegate? _getAutomaticCenterOfMass;
    private static SetAutomaticInertiaTensorDelegate? _setAutomaticInertiaTensor;
    private static GetAutomaticInertiaTensorDelegate? _getAutomaticInertiaTensor;
    private static ClosestPointOnBoundsDelegate? _closestPointOnBounds;
    private static SetAngularVelocityDelegate? _setAngularVelocity;
    private static AddTorqueDelegate? _addTorque;
    private static ApplyTorqueImpulseDelegate? _applyTorqueImpulse;
    private static AddForceAtPointDelegate? _addForceAtPoint;
    private static ApplyImpulseAtPointDelegate? _applyImpulseAtPoint;
    private static ExplosionImpulseDelegate? _explosionImpulse;
    private static ExplosionForceDelegate? _explosionForce;
    private static SetVelocityCapsDelegate? _setVelocityCaps;
    private static SleepDelegate? _sleep;
    private static WakeDelegate? _wake;
    private static IsSleepingDelegate? _isSleeping;
    private static SetSleepThresholdDelegate? _setSleepThreshold;
    private static SetDetectCollisionsDelegate? _setDetectCollisions;
    private static GetCenterOfMassDelegate? _getCenterOfMass;
    private static GetWorldCenterOfMassDelegate? _getWorldCenterOfMass;
    private static SetCenterOfMassDelegate? _setCenterOfMass;
    private static ResetCenterOfMassDelegate? _resetCenterOfMass;
    private static GetInertiaTensorDelegate? _getInertiaTensor;
    private static SetInertiaTensorDelegate? _setInertiaTensor;
    private static ResetInertiaTensorDelegate? _resetInertiaTensor;
    private static GetPointVelocityDelegate? _getPointVelocity;
    private static GetRelativePointVelocityDelegate? _getRelativePointVelocity;
    private static MoveKinematicDelegate? _moveKinematic;
    private static MoveKinematicRotationDelegate? _moveKinematicRotation;
    private static SweepBodyDelegate? _sweepBody;
    private static SweepBodyAllDelegate? _sweepBodyAll;
    private static GetGravityScaleDelegate? _getGravityScale;
    private static SetCcdEnabledDelegate? _setCcdEnabled;
    private static GetCcdEnabledDelegate? _getCcdEnabled;
    private static SetBodyTypeDelegate? _setBodyType;
    private static MovePositionDelegate? _movePosition;

    private static readonly Dictionary<int, GlassBehaviour> _instances = new();
    private static int _nextHandle = 1;

    // Índice de identidad exacta (entidad, clase canónica,
    // ocurrencia, generación) -> handle: el dedupe de
    // CrearInstanciaScript es O(1), no un barrido O(I) de
    // _instances por creación (una escena grande materializando
    // scripts quedaba O(I²)). Se mantiene en cada alta/baja y se
    // reconstruye en bloque tras teardown/purga.
    private static readonly Dictionary<(ulong EntityId, string Clase, uint Occurrence, ulong Generation), int>
        _indiceInstancias = new();

    // Índice entidad -> handles vivos: Destroy(gameObject) finaliza
    // las instancias del subárbol y Destroy(componente) la suya; sin
    // índice cada Destroy barría _instances entero, y un teardown
    // donde cada OnDestroy destruye su objeto (limpieza típica
    // estilo Unity) quedaba O(I²). Se mantiene en cada alta/baja y
    // se reconstruye en bloque con el de identidad; si el conteo no
    // cuadra con _instances (alta por una vía no indexada), el
    // primer uso lo reconstruye antes de leerlo.
    private static readonly Dictionary<ulong, HashSet<int>> _handlesPorEntidad = new();
    private static int _handlesIndexados;

    // Generación de escena vigente: la fija CreateScriptInstanceEx
    // (nunca retrocede) y PurgarGeneracion; el export clásico crea
    // con ocurrencia 0 y esta generación.
    private static ulong _generacionActual;

    // Guarda de teardown: >0 mientras DestroyAllScriptInstances o
    // PurgarGeneracion destruyen (contador para reentradas: un
    // OnDestroy puede pedir otra purga y el finally interior no
    // debe levantar la guarda exterior). Con la guarda puesta no
    // se crea ni se materializa nada: CrearInstanciaScript
    // devuelve -1, MaterializarScripts vacío y las búsquedas de la
    // fachada solo ven existentes no destruidos.
    private static int _profundidadTeardown;

    /// <summary>True mientras un teardown/purga está destruyendo.</summary>
    internal static bool EnTeardown => _profundidadTeardown > 0;

    /// <summary>Generación de escena vigente (ver _generacionActual).</summary>
    internal static ulong GeneracionActual => _generacionActual;

    private static void EntrarTeardown() { _profundidadTeardown++; UnityEngine.UI.LayoutRebuilder.LimpiarCola(); }

    private static void SalirTeardown()
    {
        if (_profundidadTeardown > 0)
            _profundidadTeardown--;
    }

    // Lote de transforms (bloque «FFI por lotes»): los dos exports
    // que Rust entrega con InitTransformBatchBridge. Con ellos, el
    // tick trabaja sobre TransformCache (una lectura y una
    // escritura por frame) en vez de cruzar la frontera por acceso.
    private static GetTransformsBatchDelegate? _getTransformsBatch;
    private static SetTransformsBatchDelegate? _setTransformsBatch;

    public static bool TransformBatchAvailable =>
        _getTransformsBatch != null && _setTransformsBatch != null;

    [UnmanagedCallersOnly(EntryPoint = "InitTransformBatchBridge")]
    public static void InitTransformBatchBridge(IntPtr getFn, IntPtr setFn)
    {
        _getTransformsBatch = Marshal.GetDelegateForFunctionPointer<GetTransformsBatchDelegate>(getFn);
        _setTransformsBatch = Marshal.GetDelegateForFunctionPointer<SetTransformsBatchDelegate>(setFn);
    }

    public static int GetTransformsBatch(IntPtr ids, IntPtr data, int cap)
    {
        return _getTransformsBatch?.Invoke(ids, data, cap) ?? -1;
    }

    public static int SetTransformsBatch(IntPtr ids, IntPtr data, int count)
    {
        return _setTransformsBatch?.Invoke(ids, data, count) ?? -1;
    }
    private static readonly object _sync = new();

    // Caché de resolución de tipos, con negativos memorizados: sin ella, cada
    // creación de instancia recorría todos los ensamblados del dominio.
    private static readonly Dictionary<string, Type?> _typeCache = new();

    // Ensamblado de scripts del PROYECTO abierto. Vive en el contexto
    // por defecto, como los scripts en Unity: la resolución por nombre
    // (BinaryFormatter, Type.GetType, Assembly.Load) solo busca ahí, y
    // devolver un ensamblado de otro contexto desde un manejador de
    // resolución se rechaza (verificado en PS-7 con el guardado
    // binario de NeoFPS, que deserializa enums del proyecto). Cada
    // compilación lleva un nombre único (GlassProjectScripts_<único>),
    // así cambiar de proyecto o recompilar carga el ensamblado nuevo
    // sin chocar con la identidad del anterior; el anterior queda
    // cargado en el contexto por defecto (sin descarga posible: es el
    // precio de la identidad única, declarado).
    private static Assembly? _projectAssembly;
    private static bool _resolucionPorNombreRegistrada;

    /// <summary>
    /// Resolución de ensamblados por nombre (PS-7), registrada una
    /// sola vez antes de cargar el proyecto:
    /// - La fachada vive en su contexto de componente (hostfxr, no
    ///   coleccionable): el proyecto, cargado en el contexto por
    ///   defecto, la resuelve por este respaldo devolviendo la MISMA
    ///   instancia ya cargada. Una segunda copia duplicaría
    ///   MonoBehaviour y los tipos del proyecto dejarían de ser
    ///   asignables a él.
    /// - Cualquier nombre GlassProjectScripts* (guardados de
    ///   compilaciones anteriores, con su sufijo único o sin él) se
    ///   resuelve al ensamblado del proyecto vigente.
    /// </summary>
    private static void RegistrarResolucionPorNombre()
    {
        if (_resolucionPorNombreRegistrada)
            return;
        _resolucionPorNombreRegistrada = true;

        Assembly? Resolver(string? nombreSimple)
        {
            if (string.IsNullOrEmpty(nombreSimple))
                return null;
            if (_projectAssembly is not null &&
                (nombreSimple == "GlassProjectScripts" ||
                 nombreSimple.StartsWith("GlassProjectScripts_", StringComparison.Ordinal)))
                return _projectAssembly;
            var hogar = AssemblyLoadContext.GetLoadContext(typeof(RuntimeBridge).Assembly);
            if (hogar is not null)
            {
                foreach (var cargado in hogar.Assemblies)
                {
                    if (cargado.GetName().Name == nombreSimple)
                        return cargado;
                }
            }
            return null;
        }

        AssemblyLoadContext.Default.Resolving += (_, nombre) => Resolver(nombre.Name);
        AppDomain.CurrentDomain.AssemblyResolve += (_, args) =>
            Resolver(new AssemblyName(args.Name).Name);
    }

    // Clases ya reportadas como no resueltas: el error se emite una
    // sola vez por clase y proceso (una escena importada puede tener
    // cientos de entidades con la misma clase y el registro quedaba
    // inundado de errores idénticos).
    private static readonly HashSet<string> _unresolvedReported = new(StringComparer.Ordinal);

    [StructLayout(LayoutKind.Sequential)]
    public struct AudioBridgeCallbacks
    {
        public IntPtr Play2D;
        public IntPtr Play3D;
        public IntPtr SetSourcePosition;
        public IntPtr SetListenerTransform;
        public IntPtr Stop;
        // Añadidos AL FINAL (auditoría C6): play con bus.
        public IntPtr Play2DOnBus;
        public IntPtr Play3DOnBus;
        // Añadidos AL FINAL: pausa y reanudación por fuente.
        public IntPtr Pause;
        public IntPtr Resume;
        // Añadido AL FINAL (fachada F2): metadatos de un clip cargado.
        public IntPtr ClipInfo;
        // Añadidos AL FINAL (.150): play con filtros y ajuste en caliente.
        public IntPtr Play2DOnBusFiltros;
        public IntPtr Play3DOnBusFiltros;
        public IntPtr SetSourceFilters;
        public IntPtr SetListenerFilters;
    }

    [UnmanagedCallersOnly(EntryPoint = "InitAudioBridge")]
    public static unsafe void InitAudioBridge(AudioBridgeCallbacks* callbacks)
    {
        if (callbacks == null) return;
        HandshakeTabla<AudioBridgeCallbacks>("Audio", (IntPtr)callbacks);
        if (callbacks->Play2D != IntPtr.Zero)
            _playAudio2D = Marshal.GetDelegateForFunctionPointer<PlayAudio2DDelegate>(callbacks->Play2D);
        if (callbacks->Play3D != IntPtr.Zero)
            _playAudio3D = Marshal.GetDelegateForFunctionPointer<PlayAudio3DDelegate>(callbacks->Play3D);
        if (callbacks->SetSourcePosition != IntPtr.Zero)
            _setAudioSourcePos = Marshal.GetDelegateForFunctionPointer<SetAudioSourcePositionDelegate>(callbacks->SetSourcePosition);
        if (callbacks->SetListenerTransform != IntPtr.Zero)
            _setListenerTransform = Marshal.GetDelegateForFunctionPointer<SetListenerTransformDelegate>(callbacks->SetListenerTransform);
        if (callbacks->Stop != IntPtr.Zero)
            _stopAudio = Marshal.GetDelegateForFunctionPointer<StopAudioDelegate>(callbacks->Stop);
        if (callbacks->Play2DOnBus != IntPtr.Zero)
            _playAudio2DOnBus = Marshal.GetDelegateForFunctionPointer<PlayAudio2DOnBusDelegate>(callbacks->Play2DOnBus);
        if (callbacks->Play3DOnBus != IntPtr.Zero)
            _playAudio3DOnBus = Marshal.GetDelegateForFunctionPointer<PlayAudio3DOnBusDelegate>(callbacks->Play3DOnBus);

        if (callbacks->Pause != IntPtr.Zero)
            _pauseAudio = Marshal.GetDelegateForFunctionPointer<PauseAudioDelegate>(callbacks->Pause);

        if (callbacks->Resume != IntPtr.Zero)
            _resumeAudio = Marshal.GetDelegateForFunctionPointer<ResumeAudioDelegate>(callbacks->Resume);

        if (callbacks->ClipInfo != IntPtr.Zero)
            _audioClipInfo = Marshal.GetDelegateForFunctionPointer<AudioClipInfoDelegate>(callbacks->ClipInfo);

        if (callbacks->Play2DOnBusFiltros != IntPtr.Zero)
            _playAudio2DOnBusFiltros = Marshal.GetDelegateForFunctionPointer<PlayAudio2DOnBusFiltrosDelegate>(callbacks->Play2DOnBusFiltros);
        if (callbacks->Play3DOnBusFiltros != IntPtr.Zero)
            _playAudio3DOnBusFiltros = Marshal.GetDelegateForFunctionPointer<PlayAudio3DOnBusFiltrosDelegate>(callbacks->Play3DOnBusFiltros);
        if (callbacks->SetSourceFilters != IntPtr.Zero)
            _setSourceFilters = Marshal.GetDelegateForFunctionPointer<SetSourceFiltersDelegate>(callbacks->SetSourceFilters);
        if (callbacks->SetListenerFilters != IntPtr.Zero)
            _setListenerFilters = Marshal.GetDelegateForFunctionPointer<SetListenerFiltersDelegate>(callbacks->SetListenerFilters);

        Log(2, "GlassEngine.Core AudioBridge inicializado exitosamente desde Rust.");
    }

    public static ulong PlayAudio2DOnBus(string clipName, string busName, float volume, float pitch, bool looping)
    {
        if (_playAudio2DOnBus is null) return PlayAudio2D(clipName, volume, pitch, looping);
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        IntPtr busUtf8 = Marshal.StringToCoTaskMemUTF8(busName);
        try
        {
            return _playAudio2DOnBus(utf8, busUtf8, volume, pitch, looping);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
            Marshal.FreeCoTaskMem(busUtf8);
        }
    }

    public static ulong PlayAudio3DOnBus(string clipName, string busName, Vector3 position, float volume, float pitch, bool looping)
    {
        if (_playAudio3DOnBus is null) return PlayAudio3D(clipName, position, volume, pitch, looping);
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        IntPtr busUtf8 = Marshal.StringToCoTaskMemUTF8(busName);
        try
        {
            return _playAudio3DOnBus(utf8, busUtf8, position.X, position.Y, position.Z, volume, pitch, looping);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
            Marshal.FreeCoTaskMem(busUtf8);
        }
    }

    public static ulong PlayAudio2D(string clipName, float volume, float pitch, bool looping)
    {
        if (_playAudio2D is null) return 0;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        try
        {
            return _playAudio2D(utf8, volume, pitch, looping);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    public static ulong PlayAudio3D(string clipName, Vector3 position, float volume, float pitch, bool looping)
    {
        if (_playAudio3D is null) return 0;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        try
        {
            return _playAudio3D(utf8, position.X, position.Y, position.Z, volume, pitch, looping);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    public static void SetAudioSourcePosition(ulong handle, Vector3 position)
    {
        _setAudioSourcePos?.Invoke(handle, position.X, position.Y, position.Z);
    }

    public static void SetListenerTransform(Vector3 position, Quaternion rotation)
    {
        _setListenerTransform?.Invoke(position.X, position.Y, position.Z, rotation.X, rotation.Y, rotation.Z, rotation.W);
    }

    public static void StopAudio(ulong handle)
    {
        _stopAudio?.Invoke(handle);
    }

    public static void PauseAudio(ulong handle)
    {
        _pauseAudio?.Invoke(handle);
    }

    public static void ResumeAudio(ulong handle)
    {
        _resumeAudio?.Invoke(handle);
    }

    /// <summary>
    /// Metadatos de un clip ya cargado por el motor (fachada F2, para
    /// `AudioClip`): false si el clip aún no se ha cargado o no
    /// existe, o si el puente no está vinculado.
    /// </summary>
    public static bool AudioClipInfo(string clipName, out float durationSecs, out ulong samples, out uint channels, out uint frequency)
    {
        durationSecs = 0f;
        samples = 0;
        channels = 0;
        frequency = 0;
        if (_audioClipInfo is null || string.IsNullOrEmpty(clipName))
            return false;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        try
        {
            return _audioClipInfo(utf8, out durationSecs, out samples, out channels, out frequency);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Reproduce en 3D con la cadena de filtros del GameObject ya
    /// montada (.150). Sin puente de filtros (host anterior) cae a
    /// la reproducción con bus de siempre: suena, sin filtrar.
    /// </summary>
    public static ulong PlayAudio3DOnBusFiltros(string clipName, string busName, Vector3 position, float volume, float pitch, bool looping, FiltrosFuenteFfi filtros)
    {
        if (_playAudio3DOnBusFiltros is null)
            return PlayAudio3DOnBus(clipName, busName, position, volume, pitch, looping);
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        IntPtr busUtf8 = Marshal.StringToCoTaskMemUTF8(busName);
        try
        {
            return _playAudio3DOnBusFiltros(utf8, busUtf8, position.X, position.Y, position.Z, volume, pitch, looping, in filtros);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
            Marshal.FreeCoTaskMem(busUtf8);
        }
    }

    /// <summary>Aplica en caliente los filtros a una fuente viva.</summary>
    public static void SetSourceFilters(ulong handle, FiltrosFuenteFfi filtros)
    {
        _setSourceFilters?.Invoke(handle, in filtros);
    }

    /// <summary>Filtros del AudioListener: procesan todo lo que llega.</summary>
    public static void SetListenerFilters(FiltrosFuenteFfi filtros)
    {
        _setListenerFilters?.Invoke(in filtros);
    }

    [UnmanagedCallersOnly(EntryPoint = "InitParticleBridge")]
    public static void InitParticleBridge(
        IntPtr playFn,
        IntPtr stopFn,
        IntPtr burstFn)
    {
        if (playFn != IntPtr.Zero)
            _playParticles = Marshal.GetDelegateForFunctionPointer<PlayParticlesDelegate>(playFn);
        if (stopFn != IntPtr.Zero)
            _stopParticles = Marshal.GetDelegateForFunctionPointer<StopParticlesDelegate>(stopFn);
        if (burstFn != IntPtr.Zero)
            _burstParticles = Marshal.GetDelegateForFunctionPointer<BurstParticlesDelegate>(burstFn);

        Log(2, "GlassEngine.Core ParticleBridge inicializado exitosamente desde Rust.");
    }

    public static void PlayParticles(ulong entityId)
    {
        _playParticles?.Invoke(entityId);
    }

    public static void StopParticles(ulong entityId)
    {
        _stopParticles?.Invoke(entityId);
    }

    public static void BurstParticles(ulong entityId, uint count)
    {
        _burstParticles?.Invoke(entityId, count);
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct PhysicsBridgeCallbacks
    {
        public IntPtr CreateBody;
        public IntPtr AttachBox;
        public IntPtr AttachSphere;
        public IntPtr ApplyImpulse;
        public IntPtr ApplyForce;
        public IntPtr GetTransform;
        public IntPtr SetTransform;
        public IntPtr RemoveBody;
        public IntPtr GetVelocity;
        public IntPtr SetVelocity;
        // Undécimo puntero, AL FINAL (juego Plat3D): un host anterior no lo
        // escribe y un managed anterior no lo lee; ningún offset se mueve.
        public IntPtr CastRay;
        // Duodécimo y decimotercero, AL FINAL (bloque de primitivas y
        // colliders por forma): attach de cápsula y cilindro, con la
        // misma convención que CastRay.
        public IntPtr AttachCapsule;
        public IntPtr AttachCylinder;
        // Decimocuarto y decimoquinto, AL FINAL (auditoría C5):
        // barrido y solape de esfera para los scripts.
        public IntPtr CastSphere;
        public IntPtr OverlapSphere;
        // Decimosexto, AL FINAL (Fase 9): entidad → handle de cuerpo.
        public IntPtr GetBodyHandle;

        // Decimoséptimo a vigesimoprimero, AL FINAL (bloque
        // CharacterController): personaje kinemático de Rapier.
        public IntPtr CharacterCreate;
        public IntPtr CharacterMove;
        public IntPtr CharacterTeleport;
        public IntPtr CharacterDestroy;
        public IntPtr CharacterInfo;
        public IntPtr SetLockedAxes;
        public IntPtr GetLockedAxes;

        // Superficie de Rigidbody (bloque de huecos beta): masa,
        // damping, gravedad, CCD, tipo mutable y MovePosition.
        public IntPtr SetMass;
        public IntPtr GetMass;
        public IntPtr SetLinearDamping;
        public IntPtr GetLinearDamping;
        public IntPtr SetGravityScale;
        public IntPtr GetGravityScale;
        public IntPtr SetCcdEnabled;
        public IntPtr GetCcdEnabled;
        public IntPtr SetBodyType;
        public IntPtr MovePosition;
        public IntPtr CharacterLastMove;
        public IntPtr SetInterpolation;

        // Paquete C de paridad RB/CC: setters/getters de CharacterController
        // y caja de la cápsula, AL FINAL, mismo orden que en host.rs.
        public IntPtr CharacterSetDetectCollisions;
        public IntPtr CharacterGetDetectCollisions;
        public IntPtr CharacterSetOverlapRecovery;
        public IntPtr CharacterGetOverlapRecovery;
        public IntPtr CharacterSetStepOffset;
        public IntPtr CharacterGetStepOffset;
        public IntPtr CharacterSetSlopeLimit;
        public IntPtr CharacterGetSlopeLimit;
        public IntPtr CharacterSetEnabled;
        public IntPtr CharacterGetEnabled;
        public IntPtr CharacterSetIncludeLayers;
        public IntPtr CharacterGetIncludeLayers;
        public IntPtr CharacterBounds;
        public IntPtr CharacterSetMinMoveDistance;
        public IntPtr CharacterGetMinMoveDistance;
        public IntPtr CharacterSetCenter;
        public IntPtr CharacterGetCenter;
        public IntPtr CharacterSetMaterial;
        public IntPtr CharacterGetMaterial;
        public IntPtr CharacterRaycast;
        public IntPtr CharacterClosestPoint;
        public IntPtr CharacterClosestPointOnBounds;
        public IntPtr GetAngularVelocity;
        public IntPtr SetAngularVelocity;
        public IntPtr AddTorque;
        public IntPtr ApplyTorqueImpulse;
        public IntPtr AddForceAtPoint;
        public IntPtr ApplyImpulseAtPoint;
        public IntPtr ExplosionImpulse;
        public IntPtr ExplosionForce;
        public IntPtr SetVelocityCaps;
        public IntPtr Sleep;
        public IntPtr Wake;
        public IntPtr IsSleeping;
        public IntPtr SetSleepThreshold;
        public IntPtr SetDetectCollisions;
        public IntPtr GetCenterOfMass;
        public IntPtr GetWorldCenterOfMass;
        public IntPtr SetCenterOfMass;
        public IntPtr ResetCenterOfMass;
        public IntPtr GetInertiaTensor;
        public IntPtr SetInertiaTensor;
        public IntPtr ResetInertiaTensor;
        public IntPtr GetPointVelocity;
        public IntPtr GetRelativePointVelocity;
        public IntPtr MoveKinematic;
        public IntPtr MoveKinematicRotation;
        public IntPtr SweepBody;
        public IntPtr SweepBodyAll;
        // Añadidos AL FINAL (RB/CC 100% RB-2a): fuerza relativa y fuerzas acumuladas.
        public IntPtr AddRelativeForce;
        public IntPtr ApplyRelativeImpulse;
        public IntPtr GetAccumulatedForce;
        public IntPtr GetAccumulatedTorque;
        // Añadidos AL FINAL (RB/CC 100% RB-2b): velocidad máxima de despenetración.
        public IntPtr SetMaxDepenetrationVelocity;
        public IntPtr GetMaxDepenetrationVelocity;
    public IntPtr SetIncludeLayers;
    public IntPtr GetIncludeLayers;
    public IntPtr SetExcludeLayers;
    public IntPtr GetExcludeLayers;
    public IntPtr SetSolverVelocityIterations;
    public IntPtr GetSolverVelocityIterations;

        // Añadidos AL FINAL (RB/CC 100% RB-1): damping angular e
        // iteraciones del solver por cuerpo.
        public IntPtr SetAngularDamping;
        public IntPtr GetAngularDamping;
        public IntPtr SetSolverIterations;
        public IntPtr GetSolverIterations;
        public IntPtr SetAutomaticCenterOfMass;
        public IntPtr GetAutomaticCenterOfMass;
        public IntPtr SetAutomaticInertiaTensor;
        public IntPtr GetAutomaticInertiaTensor;
        public IntPtr ClosestPointOnBounds;
        // CCX: excludeLayers del CharacterController, AL FINAL.
        public IntPtr CharacterSetExcludeLayers;
        public IntPtr CharacterGetExcludeLayers;

        public IntPtr MaterialCreate;
        public IntPtr MaterialGet;
        public IntPtr MaterialSet;
        public IntPtr ColliderGetSharedMaterial;
        public IntPtr ColliderSetSharedMaterial;
        public IntPtr ColliderGetMaterial;
        // Añadido AL FINAL (fachada F3): raycast con máscara de capas.
        public IntPtr CastRayMasked;
        // Añadido AL FINAL (fachada F-Dungeon): solape de caja orientada.
        public IntPtr OverlapBox;
        // Añadidos AL FINAL (fachada RB/CC): forma de la cápsula del
        // CharacterController (radio/altura/piel).
        public IntPtr CharacterGetShape;
        public IntPtr CharacterSetShape;
        // AL FINAL (fachada de física): gravedad del mundo, matriz de
        // capas ignoradas, enabled de colliders y consultas
        // multi-impacto / por forma / solapes con máscara. Un host
        // anterior no los escribe; se toleran a null al inicializar.
        public IntPtr GetGravity;
        public IntPtr SetGravity;
        public IntPtr GetIgnoreLayerCollision;
        public IntPtr SetIgnoreLayerCollision;
        public IntPtr SetCollidersEnabled;
        public IntPtr GetCollidersEnabled;
        public IntPtr CastRayAll;
        public IntPtr CastShape;
        public IntPtr CastShapeAll;
        public IntPtr OverlapSphereMasked;
        public IntPtr OverlapCapsule;
        public IntPtr GetColliderShape;
        // AL FINAL (vehículos): drive/info de WheelCollider.
        public IntPtr SetWheelDrive;
        public IntPtr GetWheelInfo;
        // AL FINAL (.144): Layer Overrides por collider.
        public IntPtr ColliderSetIncludeLayers;
        public IntPtr ColliderGetIncludeLayers;
        public IntPtr ColliderSetExcludeLayers;
        public IntPtr ColliderGetExcludeLayers;
        public IntPtr ColliderSetLayerOverridePriority;
        public IntPtr ColliderGetLayerOverridePriority;
    }

    [UnmanagedCallersOnly(EntryPoint = "InitPhysicsBridge")]
    public static unsafe void InitPhysicsBridge(PhysicsBridgeCallbacks* callbacks)
    {
        if (callbacks == null) return;
        HandshakeTabla<PhysicsBridgeCallbacks>("Physics", (IntPtr)callbacks);
        if (callbacks->CreateBody != IntPtr.Zero)
            _createRigidBody = Marshal.GetDelegateForFunctionPointer<CreateRigidBodyDelegate>(callbacks->CreateBody);
        if (callbacks->AttachBox != IntPtr.Zero)
            _attachBoxCollider = Marshal.GetDelegateForFunctionPointer<AttachBoxColliderDelegate>(callbacks->AttachBox);
        if (callbacks->AttachSphere != IntPtr.Zero)
            _attachSphereCollider = Marshal.GetDelegateForFunctionPointer<AttachSphereColliderDelegate>(callbacks->AttachSphere);
        if (callbacks->ApplyImpulse != IntPtr.Zero)
            _applyImpulse = Marshal.GetDelegateForFunctionPointer<ApplyImpulseDelegate>(callbacks->ApplyImpulse);
        if (callbacks->ApplyForce != IntPtr.Zero)
            _applyForce = Marshal.GetDelegateForFunctionPointer<ApplyForceDelegate>(callbacks->ApplyForce);
        if (callbacks->GetTransform != IntPtr.Zero)
            _getPhysicsTransform = Marshal.GetDelegateForFunctionPointer<GetPhysicsTransformDelegate>(callbacks->GetTransform);
        if (callbacks->SetTransform != IntPtr.Zero)
            _setPhysicsTransform = Marshal.GetDelegateForFunctionPointer<SetPhysicsTransformDelegate>(callbacks->SetTransform);
        if (callbacks->RemoveBody != IntPtr.Zero)
            _removeRigidBody = Marshal.GetDelegateForFunctionPointer<RemoveRigidBodyDelegate>(callbacks->RemoveBody);
        if (callbacks->GetVelocity != IntPtr.Zero)
            _getLinearVelocity = Marshal.GetDelegateForFunctionPointer<GetLinearVelocityDelegate>(callbacks->GetVelocity);
        if (callbacks->SetVelocity != IntPtr.Zero)
            _setLinearVelocity = Marshal.GetDelegateForFunctionPointer<SetLinearVelocityDelegate>(callbacks->SetVelocity);
        if (callbacks->CastRay != IntPtr.Zero)
            _castRay = Marshal.GetDelegateForFunctionPointer<CastRayDelegate>(callbacks->CastRay);
        if (callbacks->AttachCapsule != IntPtr.Zero)
            _attachCapsuleCollider = Marshal.GetDelegateForFunctionPointer<AttachCapsuleColliderDelegate>(callbacks->AttachCapsule);
        if (callbacks->AttachCylinder != IntPtr.Zero)
            _attachCylinderCollider = Marshal.GetDelegateForFunctionPointer<AttachCylinderColliderDelegate>(callbacks->AttachCylinder);
        if (callbacks->CastSphere != IntPtr.Zero)
            _castSphere = Marshal.GetDelegateForFunctionPointer<CastSphereDelegate>(callbacks->CastSphere);
        if (callbacks->OverlapSphere != IntPtr.Zero)
            _overlapSphere = Marshal.GetDelegateForFunctionPointer<OverlapSphereDelegate>(callbacks->OverlapSphere);
        if (callbacks->GetBodyHandle != IntPtr.Zero)
            _getBodyHandle = Marshal.GetDelegateForFunctionPointer<GetBodyHandleDelegate>(callbacks->GetBodyHandle);

        if (callbacks->CharacterCreate != IntPtr.Zero)
            _characterCreate = Marshal.GetDelegateForFunctionPointer<CharacterCreateDelegate>(callbacks->CharacterCreate);

        if (callbacks->CharacterMove != IntPtr.Zero)
            _characterMove = Marshal.GetDelegateForFunctionPointer<CharacterMoveDelegate>(callbacks->CharacterMove);

        if (callbacks->CharacterTeleport != IntPtr.Zero)
            _characterTeleport = Marshal.GetDelegateForFunctionPointer<CharacterTeleportDelegate>(callbacks->CharacterTeleport);

        if (callbacks->CharacterDestroy != IntPtr.Zero)
            _characterDestroy = Marshal.GetDelegateForFunctionPointer<CharacterDestroyDelegate>(callbacks->CharacterDestroy);

        if (callbacks->CharacterInfo != IntPtr.Zero)
            _characterInfo = Marshal.GetDelegateForFunctionPointer<CharacterInfoDelegate>(callbacks->CharacterInfo);

        if (callbacks->CharacterLastMove != IntPtr.Zero)
            _characterLastMove = Marshal.GetDelegateForFunctionPointer<CharacterLastMoveDelegate>(callbacks->CharacterLastMove);

        if (callbacks->SetInterpolation != IntPtr.Zero)
            _setInterpolation = Marshal.GetDelegateForFunctionPointer<SetInterpolationDelegate>(callbacks->SetInterpolation);

        if (callbacks->CharacterSetDetectCollisions != IntPtr.Zero)
            _characterSetDetectCollisions = Marshal.GetDelegateForFunctionPointer<CharacterSetDetectCollisionsDelegate>(callbacks->CharacterSetDetectCollisions);
        if (callbacks->CharacterGetDetectCollisions != IntPtr.Zero)
            _characterGetDetectCollisions = Marshal.GetDelegateForFunctionPointer<CharacterGetDetectCollisionsDelegate>(callbacks->CharacterGetDetectCollisions);
        if (callbacks->CharacterSetOverlapRecovery != IntPtr.Zero)
            _characterSetOverlapRecovery = Marshal.GetDelegateForFunctionPointer<CharacterSetOverlapRecoveryDelegate>(callbacks->CharacterSetOverlapRecovery);
        if (callbacks->CharacterGetOverlapRecovery != IntPtr.Zero)
            _characterGetOverlapRecovery = Marshal.GetDelegateForFunctionPointer<CharacterGetOverlapRecoveryDelegate>(callbacks->CharacterGetOverlapRecovery);
        if (callbacks->CharacterSetStepOffset != IntPtr.Zero)
            _characterSetStepOffset = Marshal.GetDelegateForFunctionPointer<CharacterSetStepOffsetDelegate>(callbacks->CharacterSetStepOffset);
        if (callbacks->CharacterGetStepOffset != IntPtr.Zero)
            _characterGetStepOffset = Marshal.GetDelegateForFunctionPointer<CharacterGetStepOffsetDelegate>(callbacks->CharacterGetStepOffset);
        if (callbacks->CharacterSetSlopeLimit != IntPtr.Zero)
            _characterSetSlopeLimit = Marshal.GetDelegateForFunctionPointer<CharacterSetSlopeLimitDelegate>(callbacks->CharacterSetSlopeLimit);
        if (callbacks->CharacterGetSlopeLimit != IntPtr.Zero)
            _characterGetSlopeLimit = Marshal.GetDelegateForFunctionPointer<CharacterGetSlopeLimitDelegate>(callbacks->CharacterGetSlopeLimit);
        if (callbacks->CharacterSetEnabled != IntPtr.Zero)
            _characterSetEnabled = Marshal.GetDelegateForFunctionPointer<CharacterSetEnabledDelegate>(callbacks->CharacterSetEnabled);
        if (callbacks->CharacterGetEnabled != IntPtr.Zero)
            _characterGetEnabled = Marshal.GetDelegateForFunctionPointer<CharacterGetEnabledDelegate>(callbacks->CharacterGetEnabled);
        if (callbacks->CharacterSetIncludeLayers != IntPtr.Zero)
            _characterSetIncludeLayers = Marshal.GetDelegateForFunctionPointer<CharacterSetIncludeLayersDelegate>(callbacks->CharacterSetIncludeLayers);
        if (callbacks->CharacterGetIncludeLayers != IntPtr.Zero)
            _characterGetIncludeLayers = Marshal.GetDelegateForFunctionPointer<CharacterGetIncludeLayersDelegate>(callbacks->CharacterGetIncludeLayers);
        if (callbacks->CharacterSetExcludeLayers != IntPtr.Zero)
            _characterSetExcludeLayers = Marshal.GetDelegateForFunctionPointer<CharacterSetExcludeLayersDelegate>(callbacks->CharacterSetExcludeLayers);
        if (callbacks->CharacterGetExcludeLayers != IntPtr.Zero)
            _characterGetExcludeLayers = Marshal.GetDelegateForFunctionPointer<CharacterGetExcludeLayersDelegate>(callbacks->CharacterGetExcludeLayers);
        if (callbacks->CharacterBounds != IntPtr.Zero)
            _characterBounds = Marshal.GetDelegateForFunctionPointer<CharacterBoundsDelegate>(callbacks->CharacterBounds);
        if (callbacks->CharacterGetShape != IntPtr.Zero)
            _characterGetShape = Marshal.GetDelegateForFunctionPointer<CharacterGetShapeDelegate>(callbacks->CharacterGetShape);
        if (callbacks->CharacterSetShape != IntPtr.Zero)
            _characterSetShape = Marshal.GetDelegateForFunctionPointer<CharacterSetShapeDelegate>(callbacks->CharacterSetShape);
        if (callbacks->GetGravity != IntPtr.Zero)
            _getGravity = Marshal.GetDelegateForFunctionPointer<GetGravityDelegate>(callbacks->GetGravity);
        if (callbacks->SetGravity != IntPtr.Zero)
            _setGravity = Marshal.GetDelegateForFunctionPointer<SetGravityDelegate>(callbacks->SetGravity);
        if (callbacks->GetIgnoreLayerCollision != IntPtr.Zero)
            _getIgnoreLayerCollision = Marshal.GetDelegateForFunctionPointer<GetIgnoreLayerCollisionDelegate>(callbacks->GetIgnoreLayerCollision);
        if (callbacks->SetIgnoreLayerCollision != IntPtr.Zero)
            _setIgnoreLayerCollision = Marshal.GetDelegateForFunctionPointer<SetIgnoreLayerCollisionDelegate>(callbacks->SetIgnoreLayerCollision);
        if (callbacks->SetCollidersEnabled != IntPtr.Zero)
            _setCollidersEnabled = Marshal.GetDelegateForFunctionPointer<SetCollidersEnabledDelegate>(callbacks->SetCollidersEnabled);
        if (callbacks->GetCollidersEnabled != IntPtr.Zero)
            _getCollidersEnabled = Marshal.GetDelegateForFunctionPointer<GetCollidersEnabledDelegate>(callbacks->GetCollidersEnabled);
        if (callbacks->CastRayAll != IntPtr.Zero)
            _castRayAll = Marshal.GetDelegateForFunctionPointer<CastRayAllDelegate>(callbacks->CastRayAll);
        if (callbacks->CastShape != IntPtr.Zero)
            _castShape = Marshal.GetDelegateForFunctionPointer<CastShapeDelegate>(callbacks->CastShape);
        if (callbacks->CastShapeAll != IntPtr.Zero)
            _castShapeAll = Marshal.GetDelegateForFunctionPointer<CastShapeAllDelegate>(callbacks->CastShapeAll);
        if (callbacks->OverlapSphereMasked != IntPtr.Zero)
            _overlapSphereMasked = Marshal.GetDelegateForFunctionPointer<OverlapSphereMaskedDelegate>(callbacks->OverlapSphereMasked);
        if (callbacks->OverlapCapsule != IntPtr.Zero)
            _overlapCapsule = Marshal.GetDelegateForFunctionPointer<OverlapCapsuleDelegate>(callbacks->OverlapCapsule);
        if (callbacks->GetColliderShape != IntPtr.Zero)
            _getColliderShape = Marshal.GetDelegateForFunctionPointer<GetColliderShapeDelegate>(callbacks->GetColliderShape);
        if (callbacks->SetWheelDrive != IntPtr.Zero)
            _setWheelDrive = Marshal.GetDelegateForFunctionPointer<SetWheelDriveDelegate>(callbacks->SetWheelDrive);
        if (callbacks->GetWheelInfo != IntPtr.Zero)
            _getWheelInfo = Marshal.GetDelegateForFunctionPointer<GetWheelInfoDelegate>(callbacks->GetWheelInfo);
        if (callbacks->ColliderSetIncludeLayers != IntPtr.Zero)
            _colliderSetIncludeLayers = Marshal.GetDelegateForFunctionPointer<ColliderSetIncludeLayersDelegate>(callbacks->ColliderSetIncludeLayers);
        if (callbacks->ColliderGetIncludeLayers != IntPtr.Zero)
            _colliderGetIncludeLayers = Marshal.GetDelegateForFunctionPointer<ColliderGetIncludeLayersDelegate>(callbacks->ColliderGetIncludeLayers);
        if (callbacks->ColliderSetExcludeLayers != IntPtr.Zero)
            _colliderSetExcludeLayers = Marshal.GetDelegateForFunctionPointer<ColliderSetExcludeLayersDelegate>(callbacks->ColliderSetExcludeLayers);
        if (callbacks->ColliderGetExcludeLayers != IntPtr.Zero)
            _colliderGetExcludeLayers = Marshal.GetDelegateForFunctionPointer<ColliderGetExcludeLayersDelegate>(callbacks->ColliderGetExcludeLayers);
        if (callbacks->ColliderSetLayerOverridePriority != IntPtr.Zero)
            _colliderSetLayerOverridePriority = Marshal.GetDelegateForFunctionPointer<ColliderSetLayerOverridePriorityDelegate>(callbacks->ColliderSetLayerOverridePriority);
        if (callbacks->ColliderGetLayerOverridePriority != IntPtr.Zero)
            _colliderGetLayerOverridePriority = Marshal.GetDelegateForFunctionPointer<ColliderGetLayerOverridePriorityDelegate>(callbacks->ColliderGetLayerOverridePriority);
        if (callbacks->CharacterSetMinMoveDistance != IntPtr.Zero)
            _characterSetMinMoveDistance = Marshal.GetDelegateForFunctionPointer<CharacterSetMinMoveDistanceDelegate>(callbacks->CharacterSetMinMoveDistance);
        if (callbacks->CharacterGetMinMoveDistance != IntPtr.Zero)
            _characterGetMinMoveDistance = Marshal.GetDelegateForFunctionPointer<CharacterGetMinMoveDistanceDelegate>(callbacks->CharacterGetMinMoveDistance);
        if (callbacks->CharacterSetCenter != IntPtr.Zero)
            _characterSetCenter = Marshal.GetDelegateForFunctionPointer<CharacterSetCenterDelegate>(callbacks->CharacterSetCenter);
        if (callbacks->CharacterGetCenter != IntPtr.Zero)
            _characterGetCenter = Marshal.GetDelegateForFunctionPointer<CharacterGetCenterDelegate>(callbacks->CharacterGetCenter);
        if (callbacks->CharacterSetMaterial != IntPtr.Zero)
            _characterSetMaterial = Marshal.GetDelegateForFunctionPointer<CharacterSetMaterialDelegate>(callbacks->CharacterSetMaterial);
        if (callbacks->CharacterGetMaterial != IntPtr.Zero)
            _characterGetMaterial = Marshal.GetDelegateForFunctionPointer<CharacterGetMaterialDelegate>(callbacks->CharacterGetMaterial);

        if (callbacks->MaterialCreate != IntPtr.Zero)
            _materialCreate = Marshal.GetDelegateForFunctionPointer<MaterialCreateDelegate>(callbacks->MaterialCreate);
        if (callbacks->MaterialGet != IntPtr.Zero)
            _materialGet = Marshal.GetDelegateForFunctionPointer<MaterialGetDelegate>(callbacks->MaterialGet);
        if (callbacks->MaterialSet != IntPtr.Zero)
            _materialSet = Marshal.GetDelegateForFunctionPointer<MaterialSetDelegate>(callbacks->MaterialSet);
        if (callbacks->ColliderGetSharedMaterial != IntPtr.Zero)
            _colliderGetSharedMaterial = Marshal.GetDelegateForFunctionPointer<ColliderGetSharedMaterialDelegate>(callbacks->ColliderGetSharedMaterial);
        if (callbacks->ColliderSetSharedMaterial != IntPtr.Zero)
            _colliderSetSharedMaterial = Marshal.GetDelegateForFunctionPointer<ColliderSetSharedMaterialDelegate>(callbacks->ColliderSetSharedMaterial);
        if (callbacks->ColliderGetMaterial != IntPtr.Zero)
            _colliderGetMaterial = Marshal.GetDelegateForFunctionPointer<ColliderGetMaterialDelegate>(callbacks->ColliderGetMaterial);
        if (callbacks->CastRayMasked != IntPtr.Zero)
            _castRayMasked = Marshal.GetDelegateForFunctionPointer<CastRayMaskedDelegate>(callbacks->CastRayMasked);
        if (callbacks->OverlapBox != IntPtr.Zero)
            _overlapBox = Marshal.GetDelegateForFunctionPointer<OverlapBoxDelegate>(callbacks->OverlapBox);
        if (callbacks->CharacterRaycast != IntPtr.Zero)
            _characterRaycast = Marshal.GetDelegateForFunctionPointer<CharacterRaycastDelegate>(callbacks->CharacterRaycast);
        if (callbacks->CharacterClosestPoint != IntPtr.Zero)
            _characterClosestPoint = Marshal.GetDelegateForFunctionPointer<CharacterClosestPointDelegate>(callbacks->CharacterClosestPoint);
        if (callbacks->CharacterClosestPointOnBounds != IntPtr.Zero)
            _characterClosestPointOnBounds = Marshal.GetDelegateForFunctionPointer<CharacterClosestPointOnBoundsDelegate>(callbacks->CharacterClosestPointOnBounds);
        if (callbacks->GetAngularVelocity != IntPtr.Zero)
            _getAngularVelocity = Marshal.GetDelegateForFunctionPointer<GetAngularVelocityDelegate>(callbacks->GetAngularVelocity);
        if (callbacks->SetAngularVelocity != IntPtr.Zero)
            _setAngularVelocity = Marshal.GetDelegateForFunctionPointer<SetAngularVelocityDelegate>(callbacks->SetAngularVelocity);
        if (callbacks->AddTorque != IntPtr.Zero)
            _addTorque = Marshal.GetDelegateForFunctionPointer<AddTorqueDelegate>(callbacks->AddTorque);
        if (callbacks->ApplyTorqueImpulse != IntPtr.Zero)
            _applyTorqueImpulse = Marshal.GetDelegateForFunctionPointer<ApplyTorqueImpulseDelegate>(callbacks->ApplyTorqueImpulse);
        if (callbacks->AddForceAtPoint != IntPtr.Zero)
            _addForceAtPoint = Marshal.GetDelegateForFunctionPointer<AddForceAtPointDelegate>(callbacks->AddForceAtPoint);
        if (callbacks->ApplyImpulseAtPoint != IntPtr.Zero)
            _applyImpulseAtPoint = Marshal.GetDelegateForFunctionPointer<ApplyImpulseAtPointDelegate>(callbacks->ApplyImpulseAtPoint);
        if (callbacks->ExplosionImpulse != IntPtr.Zero)
            _explosionImpulse = Marshal.GetDelegateForFunctionPointer<ExplosionImpulseDelegate>(callbacks->ExplosionImpulse);
        if (callbacks->ExplosionForce != IntPtr.Zero)
            _explosionForce = Marshal.GetDelegateForFunctionPointer<ExplosionForceDelegate>(callbacks->ExplosionForce);
        if (callbacks->SetVelocityCaps != IntPtr.Zero)
            _setVelocityCaps = Marshal.GetDelegateForFunctionPointer<SetVelocityCapsDelegate>(callbacks->SetVelocityCaps);
        if (callbacks->Sleep != IntPtr.Zero)
            _sleep = Marshal.GetDelegateForFunctionPointer<SleepDelegate>(callbacks->Sleep);
        if (callbacks->Wake != IntPtr.Zero)
            _wake = Marshal.GetDelegateForFunctionPointer<WakeDelegate>(callbacks->Wake);
        if (callbacks->IsSleeping != IntPtr.Zero)
            _isSleeping = Marshal.GetDelegateForFunctionPointer<IsSleepingDelegate>(callbacks->IsSleeping);
        if (callbacks->SetSleepThreshold != IntPtr.Zero)
            _setSleepThreshold = Marshal.GetDelegateForFunctionPointer<SetSleepThresholdDelegate>(callbacks->SetSleepThreshold);
        if (callbacks->SetDetectCollisions != IntPtr.Zero)
            _setDetectCollisions = Marshal.GetDelegateForFunctionPointer<SetDetectCollisionsDelegate>(callbacks->SetDetectCollisions);
        if (callbacks->GetCenterOfMass != IntPtr.Zero)
            _getCenterOfMass = Marshal.GetDelegateForFunctionPointer<GetCenterOfMassDelegate>(callbacks->GetCenterOfMass);
        if (callbacks->GetWorldCenterOfMass != IntPtr.Zero)
            _getWorldCenterOfMass = Marshal.GetDelegateForFunctionPointer<GetWorldCenterOfMassDelegate>(callbacks->GetWorldCenterOfMass);
        if (callbacks->SetCenterOfMass != IntPtr.Zero)
            _setCenterOfMass = Marshal.GetDelegateForFunctionPointer<SetCenterOfMassDelegate>(callbacks->SetCenterOfMass);
        if (callbacks->ResetCenterOfMass != IntPtr.Zero)
            _resetCenterOfMass = Marshal.GetDelegateForFunctionPointer<ResetCenterOfMassDelegate>(callbacks->ResetCenterOfMass);
        if (callbacks->GetInertiaTensor != IntPtr.Zero)
            _getInertiaTensor = Marshal.GetDelegateForFunctionPointer<GetInertiaTensorDelegate>(callbacks->GetInertiaTensor);
        if (callbacks->SetInertiaTensor != IntPtr.Zero)
            _setInertiaTensor = Marshal.GetDelegateForFunctionPointer<SetInertiaTensorDelegate>(callbacks->SetInertiaTensor);
        if (callbacks->ResetInertiaTensor != IntPtr.Zero)
            _resetInertiaTensor = Marshal.GetDelegateForFunctionPointer<ResetInertiaTensorDelegate>(callbacks->ResetInertiaTensor);
        if (callbacks->GetPointVelocity != IntPtr.Zero)
            _getPointVelocity = Marshal.GetDelegateForFunctionPointer<GetPointVelocityDelegate>(callbacks->GetPointVelocity);
        if (callbacks->GetRelativePointVelocity != IntPtr.Zero)
            _getRelativePointVelocity = Marshal.GetDelegateForFunctionPointer<GetRelativePointVelocityDelegate>(callbacks->GetRelativePointVelocity);
        if (callbacks->MoveKinematic != IntPtr.Zero)
            _moveKinematic = Marshal.GetDelegateForFunctionPointer<MoveKinematicDelegate>(callbacks->MoveKinematic);
        if (callbacks->MoveKinematicRotation != IntPtr.Zero)
            _moveKinematicRotation = Marshal.GetDelegateForFunctionPointer<MoveKinematicRotationDelegate>(callbacks->MoveKinematicRotation);
        if (callbacks->SweepBody != IntPtr.Zero)
            _sweepBody = Marshal.GetDelegateForFunctionPointer<SweepBodyDelegate>(callbacks->SweepBody);
        if (callbacks->SweepBodyAll != IntPtr.Zero)
            _sweepBodyAll = Marshal.GetDelegateForFunctionPointer<SweepBodyAllDelegate>(callbacks->SweepBodyAll);
        if (callbacks->AddRelativeForce != IntPtr.Zero)
            _addRelativeForce = Marshal.GetDelegateForFunctionPointer<AddRelativeForceDelegate>(callbacks->AddRelativeForce);
        if (callbacks->ApplyRelativeImpulse != IntPtr.Zero)
            _applyRelativeImpulse = Marshal.GetDelegateForFunctionPointer<ApplyRelativeImpulseDelegate>(callbacks->ApplyRelativeImpulse);
        if (callbacks->GetAccumulatedForce != IntPtr.Zero)
            _getAccumulatedForce = Marshal.GetDelegateForFunctionPointer<GetAccumulatedForceDelegate>(callbacks->GetAccumulatedForce);
        if (callbacks->SetMaxDepenetrationVelocity != IntPtr.Zero)
            _setMaxDepenetrationVelocity = Marshal.GetDelegateForFunctionPointer<SetMaxDepenetrationVelocityDelegate>(callbacks->SetMaxDepenetrationVelocity);
        if (callbacks->SetIncludeLayers != IntPtr.Zero)
            _setIncludeLayers = Marshal.GetDelegateForFunctionPointer<SetIncludeLayersDelegate>(callbacks->SetIncludeLayers);
        if (callbacks->GetIncludeLayers != IntPtr.Zero)
            _getIncludeLayers = Marshal.GetDelegateForFunctionPointer<GetIncludeLayersDelegate>(callbacks->GetIncludeLayers);
        if (callbacks->SetExcludeLayers != IntPtr.Zero)
            _setExcludeLayers = Marshal.GetDelegateForFunctionPointer<SetExcludeLayersDelegate>(callbacks->SetExcludeLayers);
        if (callbacks->GetExcludeLayers != IntPtr.Zero)
            _getExcludeLayers = Marshal.GetDelegateForFunctionPointer<GetExcludeLayersDelegate>(callbacks->GetExcludeLayers);
        if (callbacks->SetSolverVelocityIterations != IntPtr.Zero)
            _setSolverVelocityIterations = Marshal.GetDelegateForFunctionPointer<SetSolverVelocityIterationsDelegate>(callbacks->SetSolverVelocityIterations);
        if (callbacks->GetSolverVelocityIterations != IntPtr.Zero)
            _getSolverVelocityIterations = Marshal.GetDelegateForFunctionPointer<GetSolverVelocityIterationsDelegate>(callbacks->GetSolverVelocityIterations);
        if (callbacks->SetAutomaticCenterOfMass != IntPtr.Zero)
            _setAutomaticCenterOfMass = Marshal.GetDelegateForFunctionPointer<SetAutomaticCenterOfMassDelegate>(callbacks->SetAutomaticCenterOfMass);
        if (callbacks->GetAutomaticCenterOfMass != IntPtr.Zero)
            _getAutomaticCenterOfMass = Marshal.GetDelegateForFunctionPointer<GetAutomaticCenterOfMassDelegate>(callbacks->GetAutomaticCenterOfMass);
        if (callbacks->SetAutomaticInertiaTensor != IntPtr.Zero)
            _setAutomaticInertiaTensor = Marshal.GetDelegateForFunctionPointer<SetAutomaticInertiaTensorDelegate>(callbacks->SetAutomaticInertiaTensor);
        if (callbacks->GetAutomaticInertiaTensor != IntPtr.Zero)
            _getAutomaticInertiaTensor = Marshal.GetDelegateForFunctionPointer<GetAutomaticInertiaTensorDelegate>(callbacks->GetAutomaticInertiaTensor);
        if (callbacks->ClosestPointOnBounds != IntPtr.Zero)
            _closestPointOnBounds = Marshal.GetDelegateForFunctionPointer<ClosestPointOnBoundsDelegate>(callbacks->ClosestPointOnBounds);
        if (callbacks->GetMaxDepenetrationVelocity != IntPtr.Zero)
            _getMaxDepenetrationVelocity = Marshal.GetDelegateForFunctionPointer<GetMaxDepenetrationVelocityDelegate>(callbacks->GetMaxDepenetrationVelocity);
        if (callbacks->GetAccumulatedTorque != IntPtr.Zero)
            _getAccumulatedTorque = Marshal.GetDelegateForFunctionPointer<GetAccumulatedTorqueDelegate>(callbacks->GetAccumulatedTorque);

            if (callbacks->SetLockedAxes != IntPtr.Zero)
            {
                _setLockedAxes = Marshal.GetDelegateForFunctionPointer<SetLockedAxesDelegate>(callbacks->SetLockedAxes);
            }
            if (callbacks->GetLockedAxes != IntPtr.Zero)
            {
                _getLockedAxes = Marshal.GetDelegateForFunctionPointer<GetLockedAxesDelegate>(callbacks->GetLockedAxes);
            }
        if (callbacks->SetMass != IntPtr.Zero)
            _setMass = Marshal.GetDelegateForFunctionPointer<SetMassDelegate>(callbacks->SetMass);
        if (callbacks->GetMass != IntPtr.Zero)
            _getMass = Marshal.GetDelegateForFunctionPointer<GetMassDelegate>(callbacks->GetMass);
        if (callbacks->SetLinearDamping != IntPtr.Zero)
            _setLinearDamping = Marshal.GetDelegateForFunctionPointer<SetLinearDampingDelegate>(callbacks->SetLinearDamping);
        if (callbacks->GetLinearDamping != IntPtr.Zero)
            _getLinearDamping = Marshal.GetDelegateForFunctionPointer<GetLinearDampingDelegate>(callbacks->GetLinearDamping);
        if (callbacks->SetAngularDamping != IntPtr.Zero)
            _setAngularDamping = Marshal.GetDelegateForFunctionPointer<SetAngularDampingDelegate>(callbacks->SetAngularDamping);
        if (callbacks->GetAngularDamping != IntPtr.Zero)
            _getAngularDamping = Marshal.GetDelegateForFunctionPointer<GetAngularDampingDelegate>(callbacks->GetAngularDamping);
        if (callbacks->SetSolverIterations != IntPtr.Zero)
            _setSolverIterations = Marshal.GetDelegateForFunctionPointer<SetSolverIterationsDelegate>(callbacks->SetSolverIterations);
        if (callbacks->GetSolverIterations != IntPtr.Zero)
            _getSolverIterations = Marshal.GetDelegateForFunctionPointer<GetSolverIterationsDelegate>(callbacks->GetSolverIterations);
        if (callbacks->SetGravityScale != IntPtr.Zero)
            _setGravityScale = Marshal.GetDelegateForFunctionPointer<SetGravityScaleDelegate>(callbacks->SetGravityScale);
        if (callbacks->GetGravityScale != IntPtr.Zero)
            _getGravityScale = Marshal.GetDelegateForFunctionPointer<GetGravityScaleDelegate>(callbacks->GetGravityScale);
        if (callbacks->SetCcdEnabled != IntPtr.Zero)
            _setCcdEnabled = Marshal.GetDelegateForFunctionPointer<SetCcdEnabledDelegate>(callbacks->SetCcdEnabled);
        if (callbacks->GetCcdEnabled != IntPtr.Zero)
            _getCcdEnabled = Marshal.GetDelegateForFunctionPointer<GetCcdEnabledDelegate>(callbacks->GetCcdEnabled);
        if (callbacks->SetBodyType != IntPtr.Zero)
            _setBodyType = Marshal.GetDelegateForFunctionPointer<SetBodyTypeDelegate>(callbacks->SetBodyType);
        if (callbacks->MovePosition != IntPtr.Zero)
            _movePosition = Marshal.GetDelegateForFunctionPointer<MovePositionDelegate>(callbacks->MovePosition);

        Log(2, "GlassEngine.Core PhysicsBridge inicializado exitosamente desde Rust.");
    }

    // Marcador de generación FFI de entrada (Input v3): su presencia le
    // dice al host que InputData reserva 376 bytes y puede escribirlos.
    [UnmanagedCallersOnly(EntryPoint = "InputV3Marker")]
    public static int InputV3Marker() => 3;

    [UnmanagedCallersOnly(EntryPoint = "InitInputBridge")]
    public static void InitInputBridge(IntPtr getInputFn)
    {
        if (getInputFn != IntPtr.Zero)
        {
            var del = Marshal.GetDelegateForFunctionPointer<GetInputDelegate>(getInputFn);
            Input.Initialize(del);
        }
        Log(2, "GlassEngine.Core InputBridge inicializado exitosamente desde Rust.");
    }

private static InputAxisCountDelegate? _inputAxisCount;
    private static InputAxisNameDelegate? _inputAxisName;

    /// <summary>
    /// Inicializa el puente de metadatos de ejes configurables (Input v2)
    /// desde Rust.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "InitInputAxesBridge")]
    public static unsafe void InitInputAxesBridge(InputAxesCallbacks* callbacks)
    {
        if (callbacks == null) return;
        HandshakeTabla<InputAxesCallbacks>("InputAxes", (IntPtr)callbacks);

        if (callbacks->Count != IntPtr.Zero)
            _inputAxisCount = Marshal.GetDelegateForFunctionPointer<InputAxisCountDelegate>(callbacks->Count);

        if (callbacks->Name != IntPtr.Zero)
            _inputAxisName = Marshal.GetDelegateForFunctionPointer<InputAxisNameDelegate>(callbacks->Name);

        Log(2, "GlassEngine.Core InputAxesBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Devuelve el número de ejes configurables publicados por el host.
    /// </summary>
    public static int AxisCount()
    {
        try
        {
            return _inputAxisCount?.Invoke() ?? 0;
        }
        catch
        {
            return 0;
        }
    }

    /// <summary>
    /// Devuelve el nombre del eje configurable en el índice dado, o null
    /// si no existe o el host no lo soporta.
    /// </summary>
    public static string? AxisName(int index)
    {
        if (_inputAxisName == null) return null;

        var buffer = new byte[128];
        int n;
        try
        {
            n = _inputAxisName(index, buffer, buffer.Length);
        }
        catch
        {
            return null;
        }

        if (n <= 0) return null;

        return System.Text.Encoding.UTF8.GetString(buffer, 0, Math.Min(n, buffer.Length));
    }

    public static unsafe GetScriptParamsDelegate? GetScriptParamsNative;

    [UnmanagedCallersOnly(EntryPoint = "InitScriptParamsBridge")]
    public static unsafe void InitScriptParamsBridge(IntPtr getParamsFn)
    {
        if (getParamsFn != IntPtr.Zero)
        {
            GetScriptParamsNative = Marshal.GetDelegateForFunctionPointer<GetScriptParamsDelegate>(getParamsFn);
        }
        Log(2, "GlassEngine.Core ScriptParamsBridge inicializado exitosamente desde Rust.");
    }

    // -----------------------------------------------------------------------
    // Puente de escenas (SceneManager.LoadScene)
    // -----------------------------------------------------------------------

    private static SceneLoadDelegate? _sceneLoad;
    private static SceneActiveNameDelegate? _sceneActiveName;
    private static SceneCountDelegate? _sceneCount;
    private static SceneNameAtDelegate? _sceneNameAt;

    /// <summary>True cuando Rust conecto el puente de escenas.</summary>
    public static bool ScenesAvailable => _sceneLoad is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitSceneBridge")]
    public static void InitSceneBridge(
        IntPtr sceneLoadFn,
        IntPtr activeNameFn,
        IntPtr countFn,
        IntPtr nameAtFn)
    {
        if (sceneLoadFn != IntPtr.Zero)
            _sceneLoad = Marshal.GetDelegateForFunctionPointer<SceneLoadDelegate>(sceneLoadFn);
        if (activeNameFn != IntPtr.Zero)
            _sceneActiveName = Marshal.GetDelegateForFunctionPointer<SceneActiveNameDelegate>(activeNameFn);
        if (countFn != IntPtr.Zero)
            _sceneCount = Marshal.GetDelegateForFunctionPointer<SceneCountDelegate>(countFn);
        if (nameAtFn != IntPtr.Zero)
            _sceneNameAt = Marshal.GetDelegateForFunctionPointer<SceneNameAtDelegate>(nameAtFn);

        Log(2, "GlassEngine.Core SceneBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Pide la carga de una escena. Devuelve 0 si quedo encolada, -1 si no
    /// existe, -4 si el puente no esta conectado. No bloquea: la escena cambia
    /// al final del frame, igual que en Unity.
    /// </summary>
    public static int SceneLoad(string sceneName)
    {
        if (_sceneLoad is null) return -4;
        if (sceneName is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(sceneName);
        try
        {
            return _sceneLoad(utf8);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Pide a Rust un string con el patron de dos pasos (cap=0 informa tamano),
    /// para no adivinar el largo ni arriesgar un buffer corto.
    /// </summary>
    private static string? ReadNativeString(Func<IntPtr, UIntPtr, int> fetch)
    {
        int needed = fetch(IntPtr.Zero, UIntPtr.Zero);
        if (needed < 0) return null;

        var buffer = new byte[needed + 1];
        unsafe
        {
            fixed (byte* ptr = buffer)
            {
                int written = fetch((IntPtr)ptr, (UIntPtr)buffer.Length);
                if (written < 0) return null;
            }
        }
        return System.Text.Encoding.UTF8.GetString(buffer, 0, needed);
    }

    public static string? GetActiveSceneName()
    {
        if (_sceneActiveName is null) return null;
        return ReadNativeString((buf, cap) => _sceneActiveName(buf, cap));
    }

    public static int GetSceneCount()
    {
        if (_sceneCount is null) return 0;
        int count = _sceneCount();
        return count < 0 ? 0 : count;
    }

    public static string? GetSceneNameAt(int index)
    {
        if (_sceneNameAt is null) return null;
        return ReadNativeString((buf, cap) => _sceneNameAt(index, buf, cap));
    }

    // ---------------------------------------------------------------------
    // Puente de aplicación (UnityEngine.Application, PS-1)
    // ---------------------------------------------------------------------

    // Tabla de punteros que Rust rellena y entrega a InitApplicationBridge.
    // El orden de los campos debe coincidir exactamente con la struct del lado Rust.
    [StructLayout(LayoutKind.Sequential)]
    public struct ApplicationBridgeCallbacks
    {
        public IntPtr IsPlaying;
        public IntPtr IsEditor;
        public IntPtr GetInfo;
        public IntPtr SceneCount;
        public IntPtr ScenePathAt;
        public IntPtr GetTargetFrameRate;
        public IntPtr SetTargetFrameRate;
        public IntPtr RequestQuit;
        // Añadido AL FINAL (Application.isFocused): un motor anterior
        // entrega solo los 8 punteros originales y este queda a cero.
        public IntPtr IsFocused;
    }

    private static Interop.ApplicationIsPlayingDelegate? _applicationIsPlaying;
    private static Interop.ApplicationIsEditorDelegate? _applicationIsEditor;
    private static Interop.ApplicationGetInfoDelegate? _applicationGetInfo;
    private static Interop.ApplicationSceneCountDelegate? _applicationSceneCount;
    private static Interop.ApplicationScenePathAtDelegate? _applicationScenePathAt;
    private static Interop.ApplicationGetTargetFrameRateDelegate? _applicationGetTargetFrameRate;
    private static Interop.ApplicationSetTargetFrameRateDelegate? _applicationSetTargetFrameRate;
    private static Interop.ApplicationRequestQuitDelegate? _applicationRequestQuit;
    private static Interop.ApplicationIsPlayingDelegate? _applicationIsFocused;

    // Se considera disponible el puente si al menos IsPlaying está vinculado.
    public static bool ApplicationBridgeAvailable => _applicationIsPlaying != null;

    [UnmanagedCallersOnly(EntryPoint = "InitApplicationBridge")]
    public static unsafe void InitApplicationBridge(ApplicationBridgeCallbacks* callbacks)
    {
        if (callbacks == null)
        {
            return;
        }
        HandshakeTabla<ApplicationBridgeCallbacks>("Application", (IntPtr)callbacks);

        if (callbacks->IsPlaying != IntPtr.Zero)
        {
            _applicationIsPlaying = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationIsPlayingDelegate>(callbacks->IsPlaying);
        }
        if (callbacks->IsEditor != IntPtr.Zero)
        {
            _applicationIsEditor = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationIsEditorDelegate>(callbacks->IsEditor);
        }
        if (callbacks->GetInfo != IntPtr.Zero)
        {
            _applicationGetInfo = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationGetInfoDelegate>(callbacks->GetInfo);
        }
        if (callbacks->SceneCount != IntPtr.Zero)
        {
            _applicationSceneCount = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationSceneCountDelegate>(callbacks->SceneCount);
        }
        if (callbacks->ScenePathAt != IntPtr.Zero)
        {
            _applicationScenePathAt = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationScenePathAtDelegate>(callbacks->ScenePathAt);
        }
        if (callbacks->GetTargetFrameRate != IntPtr.Zero)
        {
            _applicationGetTargetFrameRate = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationGetTargetFrameRateDelegate>(callbacks->GetTargetFrameRate);
        }
        if (callbacks->SetTargetFrameRate != IntPtr.Zero)
        {
            _applicationSetTargetFrameRate = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationSetTargetFrameRateDelegate>(callbacks->SetTargetFrameRate);
        }
        if (callbacks->RequestQuit != IntPtr.Zero)
        {
            _applicationRequestQuit = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationRequestQuitDelegate>(callbacks->RequestQuit);
        }
        if (callbacks->IsFocused != IntPtr.Zero)
        {
            _applicationIsFocused = Marshal.GetDelegateForFunctionPointer<Interop.ApplicationIsPlayingDelegate>(callbacks->IsFocused);
        }

        Log(2, "GlassEngine.Core ApplicationBridge inicializado exitosamente desde Rust.");
    }

    // Tabla de punteros que Rust rellena y entrega a InitLightProbesBridge.
    // El orden de los campos debe coincidir exactamente con la struct del lado Rust.
    [StructLayout(LayoutKind.Sequential)]
    public struct LightProbesBridgeCallbacks
    {
        public IntPtr Count;
        public IntPtr Tetrahedralize;
        public IntPtr TetrahedraCount;
    }

    private static Interop.LightProbesCountDelegate? _lightProbesCount;
    private static Interop.LightProbesTetrahedralizeDelegate? _lightProbesTetrahedralize;
    private static Interop.LightProbesTetrahedraCountDelegate? _lightProbesTetrahedraCount;

    // Se considera disponible el puente si al menos Count está vinculado.
    public static bool LightProbesBridgeAvailable => _lightProbesCount != null;

    [UnmanagedCallersOnly(EntryPoint = "InitLightProbesBridge")]
    public static unsafe void InitLightProbesBridge(LightProbesBridgeCallbacks* callbacks)
    {
        if (callbacks == null)
        {
            return;
        }
        HandshakeTabla<LightProbesBridgeCallbacks>("LightProbes", (IntPtr)callbacks);

        if (callbacks->Count != IntPtr.Zero)
        {
            _lightProbesCount = Marshal.GetDelegateForFunctionPointer<Interop.LightProbesCountDelegate>(callbacks->Count);
        }

        if (callbacks->Tetrahedralize != IntPtr.Zero)
        {
            _lightProbesTetrahedralize = Marshal.GetDelegateForFunctionPointer<Interop.LightProbesTetrahedralizeDelegate>(callbacks->Tetrahedralize);
        }

        if (callbacks->TetrahedraCount != IntPtr.Zero)
        {
            _lightProbesTetrahedraCount = Marshal.GetDelegateForFunctionPointer<Interop.LightProbesTetrahedraCountDelegate>(callbacks->TetrahedraCount);
        }

        Log(2, "GlassEngine.Core LightProbesBridge inicializado exitosamente desde Rust.");
    }

    // Devuelve 0 si el puente no está conectado (los exports nativos de
    // LightProbes devuelven siempre el conteo real, nunca negativos; el
    // clamp es defensivo como en AppSceneCount).
    public static int LightProbesCountNative()
    {
        var fn = _lightProbesCount;
        if (fn == null)
        {
            return 0;
        }
        int count = fn();
        return count < 0 ? 0 : count;
    }

    // Reconstruye la estructura derivada del registro y devuelve los
    // tetraedros resultantes; 0 si el puente no está conectado.
    public static int LightProbesTetrahedralizeNative()
    {
        var fn = _lightProbesTetrahedralize;
        if (fn == null)
        {
            return 0;
        }
        int tetrahedra = fn();
        return tetrahedra < 0 ? 0 : tetrahedra;
    }

    // Tetraedros de la última reconstrucción; 0 si el puente no está
    // conectado.
    public static int LightProbesTetrahedraCountNative()
    {
        var fn = _lightProbesTetrahedraCount;
        if (fn == null)
        {
            return 0;
        }
        int tetrahedra = fn();
        return tetrahedra < 0 ? 0 : tetrahedra;
    }

    // Tabla de punteros que Rust rellena y entrega a InitCaptureBridge (PS-6).
    // El orden de los campos debe coincidir exactamente con la struct del lado Rust.
    [StructLayout(LayoutKind.Sequential)]
    public struct CaptureBridgeCallbacks
    {
        public IntPtr Size;
        public IntPtr Pixels;
    }

    private static Interop.CaptureScreenSizeDelegate? _captureScreenSize;
    private static Interop.CaptureScreenPixelsDelegate? _captureScreenPixels;

    // El puente solo se considera disponible con los dos callbacks: el
    // tamaño sin los píxeles no permite capturar nada.
    public static bool CaptureBridgeAvailable => _captureScreenSize != null && _captureScreenPixels != null;

    [UnmanagedCallersOnly(EntryPoint = "InitCaptureBridge")]
    public static unsafe void InitCaptureBridge(CaptureBridgeCallbacks* callbacks)
    {
        if (callbacks == null)
        {
            return;
        }
        HandshakeTabla<CaptureBridgeCallbacks>("Capture", (IntPtr)callbacks);

        if (callbacks->Size != IntPtr.Zero)
        {
            _captureScreenSize = Marshal.GetDelegateForFunctionPointer<Interop.CaptureScreenSizeDelegate>(callbacks->Size);
        }

        if (callbacks->Pixels != IntPtr.Zero)
        {
            _captureScreenPixels = Marshal.GetDelegateForFunctionPointer<Interop.CaptureScreenPixelsDelegate>(callbacks->Pixels);
        }

        Log(2, "GlassEngine.Core CaptureBridge inicializado exitosamente desde Rust.");
    }

    // Tamaño y secuencia del último frame de juego publicado por el
    // anfitrión. Devuelve false (y 0, 0, 0) si el puente no está
    // conectado o no hay frame publicado.
    public static bool CaptureScreenSizeNative(out int width, out int height, out long secuencia)
    {
        var fn = _captureScreenSize;
        if (fn == null)
        {
            width = 0;
            height = 0;
            secuencia = 0;
            return false;
        }
        return fn(out width, out height, out secuencia) == 0;
    }

    // Copia los píxeles RGBA32 del último frame publicado (fila 0 abajo,
    // convención Texture2D) al búfer y devuelve los bytes escritos.
    // -1 = puente no conectado, búfer vacío, sin frame o capacidad
    // insuficiente; en ese caso el nativo no escribe nada (sin escritura
    // parcial).
    public static unsafe int CaptureScreenPixelsNative(byte[] buffer)
    {
        var fn = _captureScreenPixels;
        if (fn == null || buffer == null || buffer.Length == 0)
        {
            return -1;
        }
        fixed (byte* p = buffer)
        {
            return fn((IntPtr)p, buffer.Length);
        }
    }

    public static bool AppIsPlaying()
    {
        var fn = _applicationIsPlaying;
        // Sin puente nativo (anfitrión standalone/consola) no hay motor
        // que contradiga al anfitrión: los scripts corren como en un
        // jugador (PS-7). Con puente manda el motor: el editor en
        // edición devuelve false.
        return fn == null || fn() != 0;
    }

    public static bool AppIsEditor()
    {
        var fn = _applicationIsEditor;
        return fn != null && fn() != 0;
    }

    public static bool AppIsFocused()
    {
        var fn = _applicationIsFocused;
        // Sin puente (consola/standalone sin motor) el jugador es el
        // proceso en primer plano: enfocado, como AppIsPlaying.
        return fn == null || fn() != 0;
    }

    // Claves admitidas por el anfitrión: productName, companyName, version, dataPath, projectRoot.
    public static string? AppGetInfo(string key)
    {
        var fn = _applicationGetInfo;
        if (fn == null || key == null)
        {
            return null;
        }
        return ReadNativeStringWithKey(key, (keyPtr, buffer, capacity) => fn(keyPtr, buffer, capacity));
    }

    // Devuelve 0 si el puente no está conectado o no hay proyecto abierto (−1 nativo).
    public static int AppSceneCount()
    {
        var fn = _applicationSceneCount;
        if (fn == null)
        {
            return 0;
        }
        int count = fn();
        return count < 0 ? 0 : count;
    }

    public static string? AppScenePathAt(int index)
    {
        var fn = _applicationScenePathAt;
        if (fn == null)
        {
            return null;
        }
        return ReadNativeString((buffer, capacity) => fn(index, buffer, capacity));
    }

    // −1 si el puente no está conectado (equivale a «defecto de la plataforma»).
    public static int AppGetTargetFrameRate()
    {
        var fn = _applicationGetTargetFrameRate;
        return fn != null ? fn() : -1;
    }

    public static void AppSetTargetFrameRate(int value)
    {
        _applicationSetTargetFrameRate?.Invoke(value);
    }

    public static void AppRequestQuit()
    {
        _applicationRequestQuit?.Invoke();
    }

    // Variante de ReadNativeString para funciones que reciben además una clave UTF-8.
    // La clave se reserva en memoria nativa durante las dos llamadas y se libera siempre.
    private static string? ReadNativeStringWithKey(string key, Func<IntPtr, IntPtr, UIntPtr, int> fetch)
    {
        IntPtr keyPtr = Marshal.StringToCoTaskMemUTF8(key);
        try
        {
            return ReadNativeString((buffer, capacity) => fetch(keyPtr, buffer, capacity));
        }
        finally
        {
            Marshal.FreeCoTaskMem(keyPtr);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de animación (Animator.Play, bloque de skinning)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado a propósito, como InvokeButtonClick en su
    // día: InitSceneBridge ya fijó sus punteros posicionales y los
    // ensamblados viejos deben seguir arrancando. Si el motor no encuentra
    // InitAnimationBridge, este delegado queda nulo y AnimatorPlay
    // devuelve -4 en vez de tumbar el proceso.

    private static AnimatorPlayDelegate? _animatorPlay;

    /// <summary>True cuando Rust conectó el puente de animación.</summary>
    public static bool AnimationAvailable => _animatorPlay is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitAnimationBridge")]
    public static void InitAnimationBridge(IntPtr animatorPlayFn)
    {
        if (animatorPlayFn != IntPtr.Zero)
            _animatorPlay = Marshal.GetDelegateForFunctionPointer<AnimatorPlayDelegate>(animatorPlayFn);

        Log(2, "GlassEngine.Core AnimationBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Pide que la entidad reproduzca un clip de animación con piel.
    /// Devuelve 0 si el motor aceptó (la entidad existe y su componente
    /// Animator quedó con ese clip en reproducción), -1 si la entidad no
    /// existe, -2 si el nombre es nulo y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorPlay(ulong entityId, string clipName)
    {
        if (_animatorPlay is null) return -4;
        if (clipName is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clipName);
        try
        {
            return _animatorPlay(entityId, utf8);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de la máquina de estados de animación (bloque FSM)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, con el mismo patrón que el de animación:
    // si el motor no encuentra InitAnimatorFsmBridge (un binario anterior
    // a este bloque), los delegados quedan nulos y los métodos FSM
    // devuelven -4 en vez de tumbar el proceso. Animator.Play no pasa
    // por aquí: viaja por el puente de animación de siempre.

    private static AnimatorSetParamDelegate? _animatorSetParam;
    private static AnimatorCurrentStateDelegate? _animatorCurrentState;
    private static AnimatorCrossFadeDelegate? _animatorCrossFade;

    /// <summary>True cuando Rust conectó el puente FSM del Animator.</summary>
    public static bool AnimatorFsmAvailable => _animatorSetParam is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitAnimatorFsmBridge")]
    public static void InitAnimatorFsmBridge(IntPtr setParamFn, IntPtr currentStateFn, IntPtr crossFadeFn)
    {
        if (setParamFn != IntPtr.Zero)
            _animatorSetParam = Marshal.GetDelegateForFunctionPointer<AnimatorSetParamDelegate>(setParamFn);
        if (currentStateFn != IntPtr.Zero)
            _animatorCurrentState = Marshal.GetDelegateForFunctionPointer<AnimatorCurrentStateDelegate>(currentStateFn);
        if (crossFadeFn != IntPtr.Zero)
            _animatorCrossFade = Marshal.GetDelegateForFunctionPointer<AnimatorCrossFadeDelegate>(crossFadeFn);

        Log(2, "GlassEngine.Core AnimatorFsmBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Fija un parámetro del controlador: kind 0 = bool, 1 = float,
    /// 2 = trigger. Devuelve 0 si el motor aceptó, -1 si la entidad no
    /// existe o no tiene Animator, -2 si el nombre es nulo y -4 si el
    /// puente no está conectado.
    /// </summary>
    public static int AnimatorSetParam(ulong entityId, string name, int kind, float value)
    {
        if (_animatorSetParam is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _animatorSetParam(entityId, utf8, kind, value);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Salto con fundido: a un estado si la entidad tiene controlador, o
    /// crossfade libre entre clips si no lo tiene. Mismos códigos que
    /// <see cref="AnimatorSetParam"/>.
    /// </summary>
    public static int AnimatorCrossFade(ulong entityId, string name, float fade)
    {
        if (_animatorCrossFade is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _animatorCrossFade(entityId, utf8, fade);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    // -----------------------------------------------------------------------

    // -----------------------------------------------------------------------
    // Puente de lectura del Animator (PE-2 parámetros, PE-3 estado, PE-4 capas)
    // -----------------------------------------------------------------------
    //
    // Exports NUEVOS y separados: InitAnimatorFsmBridge ya fijó sus 3 punteros
    // posicionales y los ensamblados viejos dependen de ese orden. Dos exports
    // de 4 y 3 punteros en vez de uno de 7: el host Rust (netcorehost) no
    // implementa FnPtr para funciones `system` de 7 argumentos. Si el motor
    // no encuentra uno, sus delegados quedan nulos y sus lectores devuelven
    // -4 con sus salidas en el valor por defecto, en vez de tumbar el proceso.

    private static AnimatorGetParamDelegate? _animatorGetParam;
    private static AnimatorResetTriggerDelegate? _animatorResetTrigger;
    private static AnimatorParameterCountDelegate? _animatorParameterCount;
    private static AnimatorParameterAtDelegate? _animatorParameterAt;
    private static AnimatorStateNamesDelegate? _animatorStateNames;
    private static AnimatorStateTimesDelegate? _animatorStateTimes;
    private static AnimatorHasControllerDelegate? _animatorHasController;

    private static AnimatorStateMachineJsonDelegate? _animatorStateMachineJson;

    // Tamaño del StateTimes #[repr(C)] de Rust: 6 f32 + 1 i32.
    private const int AnimatorStateTimesBytes = 28;

    /// <summary>True cuando Rust conectó el puente de lectura del Animator.</summary>
    public static bool AnimatorReadAvailable => _animatorGetParam is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitAnimatorReadBridge")]
    public static void InitAnimatorReadBridge(
        IntPtr getParamFn,
        IntPtr resetTriggerFn,
        IntPtr parameterCountFn,
        IntPtr parameterAtFn)
    {
        if (getParamFn != IntPtr.Zero)
            _animatorGetParam = Marshal.GetDelegateForFunctionPointer<AnimatorGetParamDelegate>(getParamFn);
        if (resetTriggerFn != IntPtr.Zero)
            _animatorResetTrigger = Marshal.GetDelegateForFunctionPointer<AnimatorResetTriggerDelegate>(resetTriggerFn);
        if (parameterCountFn != IntPtr.Zero)
            _animatorParameterCount = Marshal.GetDelegateForFunctionPointer<AnimatorParameterCountDelegate>(parameterCountFn);
        if (parameterAtFn != IntPtr.Zero)
            _animatorParameterAt = Marshal.GetDelegateForFunctionPointer<AnimatorParameterAtDelegate>(parameterAtFn);

        Log(2, "GlassEngine.Core AnimatorReadBridge inicializado exitosamente desde Rust.");
    }

    [UnmanagedCallersOnly(EntryPoint = "InitAnimatorStateBridge")]
    public static void InitAnimatorStateBridge(
        IntPtr stateNamesFn,
        IntPtr stateTimesFn,
        IntPtr hasControllerFn)
    {
        if (stateNamesFn != IntPtr.Zero)
            _animatorStateNames = Marshal.GetDelegateForFunctionPointer<AnimatorStateNamesDelegate>(stateNamesFn);
        if (stateTimesFn != IntPtr.Zero)
            _animatorStateTimes = Marshal.GetDelegateForFunctionPointer<AnimatorStateTimesDelegate>(stateTimesFn);
        if (hasControllerFn != IntPtr.Zero)
            _animatorHasController = Marshal.GetDelegateForFunctionPointer<AnimatorHasControllerDelegate>(hasControllerFn);

        Log(2, "GlassEngine.Core AnimatorStateBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Conecta el puente de metadatos/despacho de StateMachineBehaviour.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "InitAnimatorBehaviourBridge")]
    public static void InitAnimatorBehaviourBridge(IntPtr stateMachineJsonFn)
    {
        if (stateMachineJsonFn != IntPtr.Zero)
            _animatorStateMachineJson = Marshal.GetDelegateForFunctionPointer<AnimatorStateMachineJsonDelegate>(stateMachineJsonFn);

        Log(2, "GlassEngine.Core AnimatorBehaviourBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Lee el JSON de metadatos del controlador para una entidad. Devuelve 0
    /// con el JSON, -4 si el puente no está conectado o el código negativo
    /// nativo tal cual. Con error, <paramref name="json"/> queda vacío.
    /// </summary>
    public static int AnimatorStateMachineJson(ulong entityId, out string json)
    {
        json = string.Empty;
        if (_animatorStateMachineJson is null) return -4;

        int necesario = _animatorStateMachineJson(entityId, IntPtr.Zero, 0);
        if (necesario < 0) return necesario;
        if (necesario == 0) return 0;

        // copy_str_to_buf de Rust exige capacidad = bytes + 1 (terminador).
        IntPtr buf = Marshal.AllocCoTaskMem(necesario + 1);
        try
        {
            int escrito = _animatorStateMachineJson(entityId, buf, (nuint)(necesario + 1));
            if (escrito < 0) return escrito;
            if (escrito > necesario) escrito = necesario;
            if (escrito == 0) return 0;

            byte[] bytes = new byte[escrito];
            Marshal.Copy(buf, bytes, 0, escrito);
            json = System.Text.Encoding.UTF8.GetString(bytes);
            return 0;
        }
        finally
        {
            Marshal.FreeCoTaskMem(buf);
        }
    }

    // ---------------------------------------------------------------------
    // Registro internal de StateMachineBehaviour (pieza A): metadatos del
    // controlador, instancias por entidad y construcción desde el JSON nativo.
    // ---------------------------------------------------------------------

    /// <summary>Metadato de una capa del controlador.</summary>
    internal sealed class SmbLayerMeta
    {
        public string Name { get; set; } = string.Empty;
        public int Index { get; set; }
    }

    /// <summary>Metadato de un estado del controlador.</summary>
    internal sealed class SmbStateMeta
    {
        public string Name { get; set; } = string.Empty;
        public string FullPath { get; set; } = string.Empty;
        /// <summary>Animator.StringToHash(FullPath), calculado en el motor.</summary>
        public int FullPathHash { get; set; }
        public string ShortName { get; set; } = string.Empty;
        public int ShortNameHash { get; set; }
        public string Tag { get; set; } = string.Empty;
        public int TagHash { get; set; }
        public int LayerIndex { get; set; }
        public float Speed { get; set; }
        public float Length { get; set; }
    }

    /// <summary>Metadato del controlador de un Animator.</summary>
    internal sealed class SmbMetadata
    {
        public string Controller { get; set; } = string.Empty;
        public List<SmbLayerMeta> Layers { get; set; } = new();
        public List<SmbStateMeta> States { get; set; } = new();
    }

    /// <summary>Adjunto registrado de una instancia de StateMachineBehaviour.</summary>
    private sealed class SmbAdjunto
    {
        public UnityEngine.StateMachineBehaviour Instancia = null!;
        public int FullPathHash;
        public int LayerIndex;
        public bool EsDeMaquina;
    }

    /// <summary>Registro cacheado de una entidad para una generación de escena.</summary>
    private sealed class SmbRegistroEntidad
    {
        public ulong Generacion;
        public string Controller = string.Empty;
        /// <summary>
        /// Huella del JSON de metadatos vigente: si el controlador
        /// cambia de contenido (capas, estados, clips, behaviours)
        /// aunque conserve el nombre, la huella cambia y el registro
        /// se reconstruye; nunca se sirven datos viejos.
        /// </summary>
        public ulong Huella;
        public SmbMetadata? Meta;
        public List<SmbAdjunto> Adjuntos = new();
    }

    private static readonly Dictionary<ulong, SmbRegistroEntidad> _smbRegistros = new();
    private static readonly HashSet<string> _smbClasesInvalidas = new();
    private static readonly HashSet<string> _smbAvisosCampos = new();

    /// <summary>True cuando Rust conectó el puente de metadatos SMB.</summary>
    public static bool AnimatorStateMachineAvailable => _animatorStateMachineJson is not null;

    private static string LeerStringSmb(JsonElement obj, string nombre)
    {
        if (obj.ValueKind == JsonValueKind.Object &&
            obj.TryGetProperty(nombre, out JsonElement v) &&
            v.ValueKind == JsonValueKind.String)
            return v.GetString() ?? string.Empty;
        return string.Empty;
    }

    private static int LeerIntSmb(JsonElement obj, string nombre, int porDefecto = 0)
    {
        if (obj.ValueKind == JsonValueKind.Object &&
            obj.TryGetProperty(nombre, out JsonElement v) &&
            v.ValueKind == JsonValueKind.Number &&
            v.TryGetInt32(out int n))
            return n;
        return porDefecto;
    }

    /// <summary>Entero opcional: null si el campo no viene o no es número.</summary>
    private static int? LeerIntSmbOpt(JsonElement obj, string nombre)
    {
        if (obj.ValueKind == JsonValueKind.Object &&
            obj.TryGetProperty(nombre, out JsonElement v) &&
            v.ValueKind == JsonValueKind.Number &&
            v.TryGetInt32(out int n))
            return n;
        return null;
    }

    /// <summary>Huella FNV-1a del JSON de metadatos (clave de caché).</summary>
    private static ulong HuellaMetadataSmb(string json)
    {
        ulong h = 14695981039346656037ul;
        foreach (char c in json)
        {
            h ^= (byte)c;
            h *= 1099511628211ul;
            h ^= (ulong)(c >> 8);
            h *= 1099511628211ul;
        }
        h ^= (ulong)json.Length;
        h *= 1099511628211ul;
        return h;
    }

    private static float LeerFloatSmb(JsonElement obj, string nombre)
    {
        if (obj.ValueKind == JsonValueKind.Object &&
            obj.TryGetProperty(nombre, out JsonElement v) &&
            v.ValueKind == JsonValueKind.Number &&
            v.TryGetDouble(out double d))
            return (float)d;
        return 0f;
    }

    private static SmbMetadata? ParsearMetadataSmb(JsonElement root)
    {
        if (root.ValueKind != JsonValueKind.Object) return null;
        if (!root.TryGetProperty("controller", out JsonElement ctrl) ||
            ctrl.ValueKind != JsonValueKind.String)
            return null;

        var meta = new SmbMetadata { Controller = ctrl.GetString() ?? string.Empty };

        if (root.TryGetProperty("layers", out JsonElement layers) &&
            layers.ValueKind == JsonValueKind.Array)
        {
            foreach (JsonElement l in layers.EnumerateArray())
            {
                meta.Layers.Add(new SmbLayerMeta
                {
                    Name = LeerStringSmb(l, "name"),
                    Index = LeerIntSmb(l, "index"),
                });
            }
        }

        if (root.TryGetProperty("states", out JsonElement states) &&
            states.ValueKind == JsonValueKind.Array)
        {
            foreach (JsonElement s in states.EnumerateArray())
            {
                string fullPath = LeerStringSmb(s, "fullPath");
                string shortName = LeerStringSmb(s, "shortName");
                string tag = LeerStringSmb(s, "tag");
                meta.States.Add(new SmbStateMeta
                {
                    Name = LeerStringSmb(s, "name"),
                    FullPath = fullPath,
                    FullPathHash = LeerIntSmbOpt(s, "fullPathHash")
                        ?? UnityEngine.Animator.StringToHash(fullPath),
                    ShortName = shortName,
                    ShortNameHash = LeerIntSmbOpt(s, "shortNameHash")
                        ?? UnityEngine.Animator.StringToHash(shortName),
                    Tag = tag,
                    TagHash = LeerIntSmbOpt(s, "tagHash")
                        ?? UnityEngine.Animator.StringToHash(tag),
                    LayerIndex = LeerIntSmb(s, "layerIndex", -1),
                    Speed = LeerFloatSmb(s, "speed"),
                    Length = LeerFloatSmb(s, "length"),
                });
            }
        }

        return meta;
    }

    private static UnityEngine.StateMachineBehaviour? CrearBehaviourSmb(JsonElement beh, ulong entityId)
    {
        string clase = LeerStringSmb(beh, "class");
        if (string.IsNullOrEmpty(clase))
        {
            if (_smbClasesInvalidas.Add("<vacía>"))
                Log(4, "[SMB] Adjunto sin clase; se omite.");
            return null;
        }

        Type? tipo = ResolveTypeForAsset(clase);
        if (tipo is null || tipo.IsAbstract ||
            !typeof(UnityEngine.StateMachineBehaviour).IsAssignableFrom(tipo))
        {
            if (_smbClasesInvalidas.Add(clase))
                Log(4, $"[SMB] La clase '{clase}' no es un StateMachineBehaviour concreto; se omite.");
            return null;
        }

        object? creado;
        try
        {
            creado = Activator.CreateInstance(tipo);
        }
        catch (Exception ex)
        {
            if (_smbClasesInvalidas.Add(clase))
                Log(4, $"[SMB] No se pudo crear '{clase}': {ex.Message}");
            return null;
        }

        if (creado is not UnityEngine.StateMachineBehaviour instancia)
        {
            if (_smbClasesInvalidas.Add(clase))
                Log(4, $"[SMB] '{clase}' no produjo un StateMachineBehaviour; se omite.");
            return null;
        }

        if (beh.ValueKind == JsonValueKind.Object &&
            beh.TryGetProperty("fields", out JsonElement fields) &&
            fields.ValueKind == JsonValueKind.Object)
        {
            Action<string, string> warnOnce = (clave, mensaje) =>
            {
                string k = $"{entityId}|{clase}|{clave}";
                if (_smbAvisosCampos.Add(k))
                    Log(4, $"[SMB] {clase}: {clave}: {mensaje}");
            };
            try
            {
                GlassEngine.Core.Hosting.SerializedFields.Apply(instancia, fields, warnOnce);
            }
            catch (Exception ex)
            {
                string k = $"{entityId}|{clase}|<apply>";
                if (_smbAvisosCampos.Add(k))
                    Log(4, $"[SMB] Error aplicando fields a '{clase}': {ex.Message}");
            }
        }

        return instancia;
    }

    private static void ReconstruirRegistroSmb(ulong entityId, JsonElement root, SmbMetadata meta, ulong huella)
    {
        var adjuntos = new List<SmbAdjunto>();

        if (root.TryGetProperty("states", out JsonElement states) &&
            states.ValueKind == JsonValueKind.Array)
        {
            foreach (JsonElement st in states.EnumerateArray())
            {
                string fullPath = LeerStringSmb(st, "fullPath");
                string name = LeerStringSmb(st, "name");
                string ruta = string.IsNullOrEmpty(fullPath) ? name : fullPath;
                int hash = LeerIntSmbOpt(st, "fullPathHash")
                    ?? UnityEngine.Animator.StringToHash(ruta);
                int layerIndex = LeerIntSmb(st, "layerIndex", -1);

                if (!st.TryGetProperty("behaviours", out JsonElement behs) ||
                    behs.ValueKind != JsonValueKind.Array)
                    continue;

                foreach (JsonElement beh in behs.EnumerateArray())
                {
                    UnityEngine.StateMachineBehaviour? inst = CrearBehaviourSmb(beh, entityId);
                    if (inst is null) continue;
                    adjuntos.Add(new SmbAdjunto
                    {
                        Instancia = inst,
                        FullPathHash = hash,
                        LayerIndex = layerIndex,
                        EsDeMaquina = false,
                    });
                }
            }
        }

        if (root.TryGetProperty("stateMachines", out JsonElement sms) &&
            sms.ValueKind == JsonValueKind.Array)
        {
            foreach (JsonElement sm in sms.EnumerateArray())
            {
                string path = LeerStringSmb(sm, "fullPath");
                if (string.IsNullOrEmpty(path)) path = LeerStringSmb(sm, "path");
                int hash = LeerIntSmbOpt(sm, "fullPathHash")
                    ?? UnityEngine.Animator.StringToHash(path);
                int layerIndex = LeerIntSmb(sm, "layerIndex", -1);

                if (!sm.TryGetProperty("behaviours", out JsonElement behs) ||
                    behs.ValueKind != JsonValueKind.Array)
                    continue;

                foreach (JsonElement beh in behs.EnumerateArray())
                {
                    UnityEngine.StateMachineBehaviour? inst = CrearBehaviourSmb(beh, entityId);
                    if (inst is null) continue;
                    adjuntos.Add(new SmbAdjunto
                    {
                        Instancia = inst,
                        FullPathHash = hash,
                        LayerIndex = layerIndex,
                        EsDeMaquina = true,
                    });
                }
            }
        }

        _smbRegistros[entityId] = new SmbRegistroEntidad
        {
            Generacion = _generacionActual,
            Controller = meta.Controller,
            Huella = huella,
            Meta = meta,
            Adjuntos = adjuntos,
        };
    }

    /// <summary>
    /// Devuelve los metadatos del controlador de la entidad, asegurando antes
    /// el registro de instancias de StateMachineBehaviour. El JSON nativo
    /// sale de la caché del motor y aquí se cachea parseado por huella de
    /// contenido: sin cambio de huella no se reparsea ni se reconstruye el
    /// registro; si el controlador, sus capas, clips o behaviours cambian
    /// (aunque el nombre sea el mismo), se reconstruye con datos nuevos.
    /// </summary>
    internal static SmbMetadata? AnimatorMetadata(ulong entityId)
    {
        int rc = AnimatorStateMachineJson(entityId, out string json);
        if (rc != 0 || string.IsNullOrWhiteSpace(json)) return null;
        ulong huella = HuellaMetadataSmb(json);
        if (_smbRegistros.TryGetValue(entityId, out SmbRegistroEntidad vigente) &&
            vigente.Generacion == _generacionActual &&
            vigente.Huella == huella &&
            vigente.Meta is not null)
            return vigente.Meta;
        try
        {
            using JsonDocument doc = JsonDocument.Parse(json);
            SmbMetadata? meta = ParsearMetadataSmb(doc.RootElement);
            if (meta is null) return null;
            ReconstruirRegistroSmb(entityId, doc.RootElement, meta, huella);
            return meta;
        }
        catch (JsonException ex)
        {
            Log(4, $"[SMB] JSON de metadatos inválido para entidad {entityId}: {ex.Message}");
            return null;
        }
    }

    /// <summary>
    /// Instancias registradas que coinciden con los filtros; null equivale a
    /// sin filtro. El orden es el de registro.
    /// </summary>
    internal static List<UnityEngine.StateMachineBehaviour> StateMachineBehavioursDe(
        ulong entityId, int? fullPathHash, int? layerIndex)
    {
        var resultado = new List<UnityEngine.StateMachineBehaviour>();
        if (AnimatorMetadata(entityId) is null) return resultado;
        if (!_smbRegistros.TryGetValue(entityId, out SmbRegistroEntidad reg))
            return resultado;

        foreach (SmbAdjunto a in reg.Adjuntos)
        {
            if (fullPathHash.HasValue && a.FullPathHash != fullPathHash.Value) continue;
            if (layerIndex.HasValue && a.LayerIndex != layerIndex.Value) continue;
            resultado.Add(a.Instancia);
        }
        return resultado;
    }

    // ---------------------------------------------------------------------
    // Despacho nativo de eventos StateMachineBehaviour (pieza A).
    // ---------------------------------------------------------------------

    private static bool AsegurarRegistroDespachoSmb(ulong entityId, string controller)
    {
        // Validación por huella de contenido (AnimatorMetadata cachea
        // por huella: sin cambio no reparsea). Así un controlador que
        // cambió conservando el nombre no despacha sobre instancias
        // viejas.
        if (AnimatorMetadata(entityId) is not null) return true;
        // Respaldo declarado: sin metadatos legibles se conserva el
        // registro previo si es de esta generación y controlador.
        if (_smbRegistros.TryGetValue(entityId, out SmbRegistroEntidad reg))
            return reg.Generacion == _generacionActual && reg.Controller == controller;
        return false;
    }

    /// <summary>
    /// Recibe un evento SMB serializado en JSON desde Rust y lo despacha a los
    /// adjuntos registrados. Ninguna excepción cruza la frontera nativa.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DispatchStateMachineBehaviour")]
    public static void DispatchStateMachineBehaviour(ulong entityId, IntPtr jsonPtr)
    {
        try
        {
            if (jsonPtr == IntPtr.Zero)
            {
                Log(4, "[SMB] DispatchStateMachineBehaviour recibió puntero nulo.");
                return;
            }

            string jsonEvento = Marshal.PtrToStringUTF8(jsonPtr) ?? string.Empty;
            if (string.IsNullOrWhiteSpace(jsonEvento))
            {
                Log(4, "[SMB] Evento SMB vacío.");
                return;
            }

            JsonDocument doc;
            try
            {
                doc = JsonDocument.Parse(jsonEvento);
            }
            catch (JsonException ex)
            {
                Log(4, $"[SMB] Evento SMB con JSON inválido: {ex.Message}");
                return;
            }

            using (doc)
            {
                JsonElement ev = doc.RootElement;
                if (ev.ValueKind != JsonValueKind.Object)
                {
                    Log(4, "[SMB] Evento SMB no es un objeto JSON.");
                    return;
                }

                string kind = LeerStringSmb(ev, "kind");
                string controller = LeerStringSmb(ev, "controller");

                bool esEstado = kind == "enter" || kind == "update" || kind == "exit";
                bool esMaquina = kind == "machine_enter" || kind == "machine_exit";
                if (!esEstado && !esMaquina)
                {
                    Log(4, $"[SMB] kind desconocido: '{kind}'.");
                    return;
                }

                if (!AsegurarRegistroDespachoSmb(entityId, controller))
                {
                    Log(4, $"[SMB] No se pudo asegurar el registro SMB de la entidad {entityId}.");
                    return;
                }

                if (!_smbRegistros.TryGetValue(entityId, out SmbRegistroEntidad reg))
                    return;

                UnityEngine.GameObject go = UnityEngine.GameObject.GetOrCreateConNombreReal(entityId);
                UnityEngine.Animator animator = go.GetComponent<UnityEngine.Animator>()
                    ?? new UnityEngine.Animator { gameObject = go };

                int layerIndex = LeerIntSmb(ev, "layer_index", -1);

                if (esEstado)
                {
                    string state = LeerStringSmb(ev, "state");
                    string fullPath = LeerStringSmb(ev, "full_path");
                    if (string.IsNullOrEmpty(fullPath)) fullPath = state;
                    string shortName = LeerStringSmb(ev, "short_name");
                    if (string.IsNullOrEmpty(shortName)) shortName = state;
                    string tag = LeerStringSmb(ev, "tag");

                    int fullPathHash = LeerIntSmbOpt(ev, "full_path_hash")
                        ?? UnityEngine.Animator.StringToHash(fullPath);
                    int shortNameHash = LeerIntSmbOpt(ev, "short_name_hash")
                        ?? UnityEngine.Animator.StringToHash(shortName);
                    int tagHash = LeerIntSmbOpt(ev, "tag_hash")
                        ?? UnityEngine.Animator.StringToHash(tag);
                    float normalizedTime = LeerFloatSmb(ev, "normalized_time");
                    float length = LeerFloatSmb(ev, "length");
                    float speed = LeerFloatSmb(ev, "speed");

                    var stateInfo = new UnityEngine.AnimatorStateInfo(
                        fullPathHash, shortNameHash, tagHash, normalizedTime, length, speed);

                    foreach (SmbAdjunto adj in reg.Adjuntos)
                    {
                        if (adj.EsDeMaquina) continue;
                        if (adj.FullPathHash != fullPathHash) continue;
                        if (adj.LayerIndex != layerIndex) continue;

                        try
                        {
                            if (kind == "enter")
                                adj.Instancia.OnStateEnter(animator, stateInfo, layerIndex);
                            else if (kind == "update")
                                adj.Instancia.OnStateUpdate(animator, stateInfo, layerIndex);
                            else
                                adj.Instancia.OnStateExit(animator, stateInfo, layerIndex);
                        }
                        catch (Exception ex)
                        {
                            Log(4, $"[SMB] {adj.Instancia.GetType().Name} en '{kind}' lanzó: {ex}");
                        }
                    }
                }
                else
                {
                    // full_path del evento de máquina es la ruta
                    // completa de la máquina (stateMachinePathHash);
                    // machine_path queda como respaldo de eventos
                    // antiguos.
                    string machinePath = LeerStringSmb(ev, "full_path");
                    if (string.IsNullOrEmpty(machinePath))
                        machinePath = LeerStringSmb(ev, "machine_path");
                    int machineHash = LeerIntSmbOpt(ev, "full_path_hash")
                        ?? LeerIntSmbOpt(ev, "machine_path_hash")
                        ?? UnityEngine.Animator.StringToHash(machinePath);

                    foreach (SmbAdjunto adj in reg.Adjuntos)
                    {
                        if (!adj.EsDeMaquina) continue;
                        if (adj.FullPathHash != machineHash) continue;
                        if (adj.LayerIndex != layerIndex) continue;

                        try
                        {
                            if (kind == "machine_enter")
                                adj.Instancia.OnStateMachineEnter(animator, machineHash);
                            else
                                adj.Instancia.OnStateMachineExit(animator, machineHash);
                        }
                        catch (Exception ex)
                        {
                            Log(4, $"[SMB] {adj.Instancia.GetType().Name} en '{kind}' lanzó: {ex}");
                        }
                    }
                }
            }
        }
        catch (Exception ex)
        {
            Log(4, $"[SMB] DispatchStateMachineBehaviour falló: {ex}");
        }
    }

    /// <summary>
    /// Export opcional de sonda SMB: ejecuta la sonda sobre la entidad indicada
    /// por GLASS_SMB_ENTITY y devuelve su JSON; sin GLASS_SMB=1 devuelve -3.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "SmbProbeRun")]
    public static int SmbProbeRun(IntPtr bufer, int capacidad)
    {
        try
        {
            if (Environment.GetEnvironmentVariable("GLASS_SMB") != "1")
                return -3;

            ulong entityId = 0;
            string? textoEntidad = Environment.GetEnvironmentVariable("GLASS_SMB_ENTITY");
            if (!string.IsNullOrWhiteSpace(textoEntidad))
            {
                string limpio = textoEntidad.Trim();
                if (limpio.StartsWith("0x", StringComparison.OrdinalIgnoreCase))
                    ulong.TryParse(limpio.Substring(2), System.Globalization.NumberStyles.HexNumber, null, out entityId);
                else
                    ulong.TryParse(limpio, out entityId);
            }

            string json = Scripts.SondaSmbProbe.Ejecutar(entityId);
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"SmbProbeRun falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Lee un parámetro del controlador (valor f32 del almacén nativo, o su
    /// default declarado si no está fijado). Devuelve 0 si existe, -1 si la
    /// entidad no existe, no tiene Animator o el parámetro no existe, -2 si
    /// el nombre es nulo y -4 si el puente no está conectado. Con error,
    /// <paramref name="value"/> queda en 0.
    /// </summary>
    public static int AnimatorGetParam(ulong entityId, string name, out float value)
    {
        value = 0f;
        if (_animatorGetParam is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            int rc = _animatorGetParam(entityId, utf8, out float leido);
            if (rc == 0)
                value = leido;
            return rc;
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Pone a 0 un parámetro del controlador sin pasar por
    /// <see cref="AnimatorSetParam"/> (allí el trigger siempre guarda 1).
    /// Devuelve 0 si el parámetro existe, -1 si no existe (no se inserta
    /// nada) o no hay Animator, -2 si el nombre es nulo y -4 si el puente no
    /// está conectado.
    /// </summary>
    public static int AnimatorResetTrigger(ulong entityId, string name)
    {
        if (_animatorResetTrigger is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _animatorResetTrigger(entityId, utf8);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Número de parámetros declarados por el controlador (0 sin
    /// controlador). Devuelve -1 si la entidad no existe o no tiene
    /// Animator y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorParameterCount(ulong entityId)
    {
        if (_animatorParameterCount is null) return -4;
        return _animatorParameterCount(entityId);
    }

    /// <summary>
    /// i-ésimo parámetro declarado por el controlador. <paramref name="kind"/>
    /// usa los valores de <c>AnimatorControllerParameterType</c> (Float=1,
    /// Int=3, Bool=4, Trigger=9). Devuelve 0 si existe, -1 si el índice está
    /// fuera de rango o no hay Animator y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorParameterAt(ulong entityId, int index, out string name, out int kind)
    {
        name = "";
        kind = 0;
        if (_animatorParameterAt is null) return -4;
        int needed = _animatorParameterAt(entityId, index, IntPtr.Zero, 0, out _);
        if (needed < 0) return needed;

        byte[] buf = new byte[needed + 1];
        GCHandle handle = GCHandle.Alloc(buf, GCHandleType.Pinned);
        try
        {
            int rc = _animatorParameterAt(entityId, index, handle.AddrOfPinnedObject(), (nuint)buf.Length, out int leido);
            if (rc < 0) return rc;
            name = DecodificarUtf8Terminado(buf);
            kind = leido;
            return 0;
        }
        finally
        {
            handle.Free();
        }
    }

    // Puente de parámetros vector (Animator.SetVector/GetVector):
    // export nuevo y separado, como los demás puentes del Animator.
    private static AnimatorSetVectorDelegate? _animatorSetVector;
    private static AnimatorGetVectorDelegate? _animatorGetVector;

    /// <summary>True cuando Rust conectó el puente vector del Animator.</summary>
    public static bool AnimatorVectorAvailable => _animatorSetVector is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitAnimatorVectorBridge")]
    public static void InitAnimatorVectorBridge(IntPtr setVectorFn, IntPtr getVectorFn)
    {
        if (setVectorFn != IntPtr.Zero)
            _animatorSetVector = Marshal.GetDelegateForFunctionPointer<AnimatorSetVectorDelegate>(setVectorFn);
        if (getVectorFn != IntPtr.Zero)
            _animatorGetVector = Marshal.GetDelegateForFunctionPointer<AnimatorGetVectorDelegate>(getVectorFn);

        Log(2, "GlassEngine.Core AnimatorVectorBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Fija un parámetro vector de la entidad. Devuelve 0 si el
    /// motor aceptó, -1 si no hay entidad/Animator, -2 si el nombre
    /// es nulo y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorSetVector(ulong entityId, string name, float x, float y, float z)
    {
        if (_animatorSetVector is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _animatorSetVector(entityId, utf8, x, y, z);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Lee un parámetro vector. Devuelve 0 si existe; con error las
    /// salidas quedan en 0 (mismos códigos que
    /// <see cref="AnimatorSetVector"/>).
    /// </summary>
    public static int AnimatorGetVector(ulong entityId, string name,
        out float x, out float y, out float z)
    {
        x = 0f;
        y = 0f;
        z = 0f;
        if (_animatorGetVector is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        float[] buf = new float[3];
        GCHandle handle = GCHandle.Alloc(buf, GCHandleType.Pinned);
        try
        {
            int rc = _animatorGetVector(entityId, utf8, handle.AddrOfPinnedObject());
            if (rc == 0)
            {
                x = buf[0];
                y = buf[1];
                z = buf[2];
            }
            return rc;
        }
        finally
        {
            handle.Free();
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Nombres de estado de la máquina: <paramref name="current"/> es el
    /// estado actual (el destino durante un fundido) y <paramref name="from"/>
    /// el origen del fundido o "". Devuelve 0 si la entidad tiene Animator,
    /// -1 si no y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorStateNames(ulong entityId, out string current, out string from)
    {
        current = "";
        from = "";
        if (_animatorStateNames is null) return -4;
        int needed = _animatorStateNames(entityId, IntPtr.Zero, 0, IntPtr.Zero, 0);
        if (needed < 0) return needed;

        byte[] bufActual = new byte[needed + 1];
        byte[] bufOrigen = new byte[needed + 1];
        GCHandle hActual = GCHandle.Alloc(bufActual, GCHandleType.Pinned);
        GCHandle hOrigen = default;
        try
        {
            hOrigen = GCHandle.Alloc(bufOrigen, GCHandleType.Pinned);
            int rc = _animatorStateNames(
                entityId,
                hActual.AddrOfPinnedObject(), (nuint)bufActual.Length,
                hOrigen.AddrOfPinnedObject(), (nuint)bufOrigen.Length);
            if (rc < 0) return rc;
            current = DecodificarUtf8Terminado(bufActual);
            from = DecodificarUtf8Terminado(bufOrigen);
            return 0;
        }
        finally
        {
            if (hOrigen.IsAllocated)
                hOrigen.Free();
            hActual.Free();
        }
    }

    /// <summary>
    /// Relojes de la máquina de estados, en segundos. Devuelve 0 si la
    /// entidad tiene Animator, -1 si no y -4 si el puente no está conectado;
    /// con error, <paramref name="times"/> queda a cero.
    /// </summary>
    public static int AnimatorStateTimes(
        ulong entityId,
        out (float StateTime, float StateDuration, float FadeFromTime, float FadeFromDuration, bool InTransition, float FadeDuration, float FadeElapsed) times)
    {
        times = default;
        if (_animatorStateTimes is null) return -4;
        IntPtr buf = Marshal.AllocHGlobal(AnimatorStateTimesBytes);
        try
        {
            int rc = _animatorStateTimes(entityId, buf);
            if (rc != 0) return rc;
            times = (
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 0)),
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 4)),
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 8)),
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 12)),
                Marshal.ReadInt32(buf, 16) != 0,
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 20)),
                BitConverter.Int32BitsToSingle(Marshal.ReadInt32(buf, 24)));
            return 0;
        }
        finally
        {
            Marshal.FreeHGlobal(buf);
        }
    }

    /// <summary>
    /// 1 si la entidad tiene un controlador que carga, 0 si no lo tiene o no
    /// tiene Animator, y -4 si el puente no está conectado.
    /// </summary>
    public static int AnimatorHasController(ulong entityId)
    {
        if (_animatorHasController is null) return -4;
        return _animatorHasController(entityId);
    }

    // Decodifica UTF-8 hasta el primer byte nulo (o el final del búfer).
    private static string DecodificarUtf8Terminado(byte[] buf)
    {
        int len = Array.IndexOf(buf, (byte)0);
        if (len < 0)
            len = buf.Length;
        return System.Text.Encoding.UTF8.GetString(buf, 0, len);
    }

    // Puente de luces (Light.color / Light.intensity)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, con el mismo patrón que el FSM: si el
    // motor no encuentra InitLightBridge (un binario anterior a este
    // bloque), los delegados quedan nulos y los setters devuelven -4 en
    // vez de tumbar el proceso.

    private static LightSetColorDelegate? _lightSetColor;
    private static LightSetIntensityDelegate? _lightSetIntensity;
    private static LightGetIntensityDelegate? _lightGetIntensity;

    /// <summary>True cuando Rust conectó el puente de luces.</summary>
    public static bool LightBridgeAvailable => _lightSetColor is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitLightBridge")]
    public static void InitLightBridge(IntPtr setColorFn, IntPtr setIntensityFn, IntPtr getIntensityFn)
    {
        if (setColorFn != IntPtr.Zero)
            _lightSetColor = Marshal.GetDelegateForFunctionPointer<LightSetColorDelegate>(setColorFn);
        if (setIntensityFn != IntPtr.Zero)
            _lightSetIntensity = Marshal.GetDelegateForFunctionPointer<LightSetIntensityDelegate>(setIntensityFn);
        if (getIntensityFn != IntPtr.Zero)
            _lightGetIntensity = Marshal.GetDelegateForFunctionPointer<LightGetIntensityDelegate>(getIntensityFn);

        Log(2, "GlassEngine.Core LightBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Fija el color de la luz de la entidad. Devuelve 0 si el motor
    /// aceptó, -1 si la entidad no existe o no tiene luz y -4 si el
    /// puente no está conectado.
    /// </summary>
    public static int LightSetColor(ulong entityId, float r, float g, float b)
    {
        if (_lightSetColor is null) return -4;
        return _lightSetColor(entityId, r, g, b);
    }

    /// <summary>
    /// Fija la intensidad de la luz de la entidad (el motor la acota a
    /// >= 0.0). Mismos códigos que <see cref="LightSetColor"/>.
    /// </summary>
    public static int LightSetIntensity(ulong entityId, float intensity)
    {
        if (_lightSetIntensity is null) return -4;
        return _lightSetIntensity(entityId, intensity);
    }

    /// <summary>
    /// Lee la intensidad REAL del componente de luz en la escena. Devuelve
    /// el código del motor: 0 si escribió <paramref name="intensity"/>, -4
    /// si el puente de luces aún no está enlazado (deja 0f).
    /// </summary>
    public static int LightGetIntensity(ulong entityId, out float intensity)
    {
        if (_lightGetIntensity is null)
        {
            intensity = 0f;
            return -4;
        }
        return _lightGetIntensity(entityId, out intensity);
    }

// Export NUEVO y separado del puente de luces original (InitLightBridge).
    // Rust lo registra de forma independiente mediante InitLightPropsBridge; si el
    // motor no encuentra InitLightPropsBridge, los delegados quedan nulos y los
    // setters devuelven -4.
    private static LightSetTypeDelegate? _lightSetType;
    private static LightSetRangeDelegate? _lightSetRange;
    private static LightSetSpotAnglesDelegate? _lightSetSpotAngles;

    /// <summary>
    /// Indica si el puente de propiedades extendidas de luz (tipo, rango, ángulos) está conectado.
    /// </summary>
    public static bool LightPropsBridgeAvailable => _lightSetType is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitLightPropsBridge")]
    public static void InitLightPropsBridge(IntPtr setTypeFn, IntPtr setRangeFn, IntPtr setSpotAnglesFn)
    {
        if (setTypeFn != IntPtr.Zero)
        {
            _lightSetType = Marshal.GetDelegateForFunctionPointer<LightSetTypeDelegate>(setTypeFn);
        }

        if (setRangeFn != IntPtr.Zero)
        {
            _lightSetRange = Marshal.GetDelegateForFunctionPointer<LightSetRangeDelegate>(setRangeFn);
        }

        if (setSpotAnglesFn != IntPtr.Zero)
        {
            _lightSetSpotAngles = Marshal.GetDelegateForFunctionPointer<LightSetSpotAnglesDelegate>(setSpotAnglesFn);
        }

        Log(2, "GlassEngine.Core LightPropsBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Establece el tipo de una luz. Devuelve 0 si tuvo éxito, -1 si la entidad no existe
    /// o no tiene componente de luz, -4 si el puente no está conectado.
    /// </summary>
    public static int LightSetType(ulong entityId, int type)
    {
        return _lightSetType is null ? -4 : _lightSetType(entityId, type);
    }

    /// <summary>
    /// Establece el rango de una luz. Devuelve 0 si tuvo éxito, -1 si la entidad no existe
    /// o no tiene componente de luz, -4 si el puente no está conectado.
    /// </summary>
    public static int LightSetRange(ulong entityId, float range)
    {
        return _lightSetRange is null ? -4 : _lightSetRange(entityId, range);
    }

    /// <summary>
    /// Establece los ángulos del cono (exterior e interior) de una luz tipo Spot. Devuelve 0
    /// si tuvo éxito, -1 si la entidad no existe o no tiene componente de luz, -4 si el
    /// puente no está conectado.
    /// </summary>
    public static int LightSetSpotAngles(ulong entityId, float outerDeg, float innerDeg)
    {
        return _lightSetSpotAngles is null ? -4 : _lightSetSpotAngles(entityId, outerDeg, innerDeg);
    }

    // Export NUEVO y separado del puente de luces: el interruptor de
    // sombra (Light.castShadow). Si el motor no encuentra
    // InitLightShadowBridge, los delegados quedan nulos y los wrappers
    // devuelven -4.
    private static LightSetCastShadowDelegate? _lightSetCastShadow;
    private static LightGetCastShadowDelegate? _lightGetCastShadow;

    /// <summary>True cuando Rust conectó el puente del interruptor de sombra de luz.</summary>
    public static bool LightShadowBridgeAvailable => _lightSetCastShadow is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitLightShadowBridge")]
    public static void InitLightShadowBridge(IntPtr setCastShadowFn, IntPtr getCastShadowFn)
    {
        if (setCastShadowFn != IntPtr.Zero)
            _lightSetCastShadow = Marshal.GetDelegateForFunctionPointer<LightSetCastShadowDelegate>(setCastShadowFn);
        if (getCastShadowFn != IntPtr.Zero)
            _lightGetCastShadow = Marshal.GetDelegateForFunctionPointer<LightGetCastShadowDelegate>(getCastShadowFn);

        Log(2, "GlassEngine.Core LightShadowBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Enciende o apaga la proyección de sombra de la luz de la entidad.
    /// Devuelve 0 si el motor aceptó, -1 si la entidad no existe o no
    /// tiene luz y -4 si el puente no está conectado.
    /// </summary>
    public static int LightSetCastShadow(ulong entityId, bool value)
    {
        return _lightSetCastShadow is null ? -4 : _lightSetCastShadow(entityId, value ? 1 : 0);
    }

    /// <summary>
    /// Lee el interruptor de sombra REAL del componente de luz en la
    /// escena. Devuelve el código del motor: 0 si escribió
    /// <paramref name="value"/>, -4 si el puente aún no está enlazado
    /// (deja false).
    /// </summary>
    public static int LightGetCastShadow(ulong entityId, out bool value)
    {
        if (_lightGetCastShadow is null)
        {
            value = false;
            return -4;
        }
        int rc = _lightGetCastShadow(entityId, out int raw);
        value = raw != 0;
        return rc;
    }

    // -----------------------------------------------------------------------
    // Puente de materiales (Material / MeshRenderer)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado: si el motor no encuentra InitMaterialBridge,
    // los delegados quedan nulos y los wrappers devuelven 0/null/-4.
    // Los handles son uint: NUNCA se interpretan como int ni como error.

    private static MaterialGetSharedDelegate? _materialGetShared;
    private static MaterialGetInstanceDelegate? _materialGetInstance;
    private static MaterialGetSharedNameDelegate? _materialGetSharedName;
    private static MaterialGetJsonDelegate? _materialGetJson;
    private static MaterialSetSharedDelegate? _materialSetShared;
    private static MaterialSetJsonDelegate? _materialSetJson;
    private static MaterialReleaseInstanceDelegate? _materialReleaseInstance;
    private static MaterialRangeCountDelegate? _materialRangeCount;
    private static MaterialLastErrorDelegate? _materialLastError;
    private static MaterialGetByNameDelegate? _materialGetByName;
    private static MaterialSetPropertyColorDelegate? _materialSetPropertyColor;

    /// <summary>True cuando Rust conecto el puente de materiales.</summary>
    public static bool MaterialBridgeAvailable => _materialGetShared is not null;

    // Rust pasa UN puntero a la struct MaterialBridgeCallbacks (patron UI):
    // el trait FnPtr de netcorehost no implementa fns extern "system" de
    // 9 argumentos, asi que los 9 callbacks viajan dentro de la struct.
    // CORRECCION LU 2026-11-30: la primera version esperaba 9 IntPtr
    // separados mientras Rust pasaba un puntero a struct; el desalineamiento
    // dejaba los delegados con punteros basura y el coreclr_test moria con
    // SIGSEGV al inicializar.
    [UnmanagedCallersOnly(EntryPoint = "InitMaterialBridge")]
    public static void InitMaterialBridge(IntPtr callbacksPtr)
    {
        if (callbacksPtr == IntPtr.Zero) return;
        HandshakeTabla<MaterialBridgeCallbacks>("Material", callbacksPtr);
        var cb = Marshal.PtrToStructure<MaterialBridgeCallbacks>(callbacksPtr);
        if (cb.MaterialGetShared != IntPtr.Zero)
            _materialGetShared = Marshal.GetDelegateForFunctionPointer<MaterialGetSharedDelegate>(cb.MaterialGetShared);
        if (cb.MaterialGetInstance != IntPtr.Zero)
            _materialGetInstance = Marshal.GetDelegateForFunctionPointer<MaterialGetInstanceDelegate>(cb.MaterialGetInstance);
        if (cb.MaterialGetSharedName != IntPtr.Zero)
            _materialGetSharedName = Marshal.GetDelegateForFunctionPointer<MaterialGetSharedNameDelegate>(cb.MaterialGetSharedName);
        if (cb.MaterialGetJson != IntPtr.Zero)
            _materialGetJson = Marshal.GetDelegateForFunctionPointer<MaterialGetJsonDelegate>(cb.MaterialGetJson);
        if (cb.MaterialSetShared != IntPtr.Zero)
            _materialSetShared = Marshal.GetDelegateForFunctionPointer<MaterialSetSharedDelegate>(cb.MaterialSetShared);
        if (cb.MaterialSetJson != IntPtr.Zero)
            _materialSetJson = Marshal.GetDelegateForFunctionPointer<MaterialSetJsonDelegate>(cb.MaterialSetJson);
        if (cb.MaterialReleaseInstance != IntPtr.Zero)
            _materialReleaseInstance = Marshal.GetDelegateForFunctionPointer<MaterialReleaseInstanceDelegate>(cb.MaterialReleaseInstance);
        if (cb.MaterialRangeCount != IntPtr.Zero)
            _materialRangeCount = Marshal.GetDelegateForFunctionPointer<MaterialRangeCountDelegate>(cb.MaterialRangeCount);
        if (cb.MaterialLastError != IntPtr.Zero)
            _materialLastError = Marshal.GetDelegateForFunctionPointer<MaterialLastErrorDelegate>(cb.MaterialLastError);
        if (cb.MaterialGetByName != IntPtr.Zero)
            _materialGetByName = Marshal.GetDelegateForFunctionPointer<MaterialGetByNameDelegate>(cb.MaterialGetByName);
        if (cb.MaterialSetPropertyColor != IntPtr.Zero)
            _materialSetPropertyColor = Marshal.GetDelegateForFunctionPointer<MaterialSetPropertyColorDelegate>(cb.MaterialSetPropertyColor);

        Log(2, "GlassEngine.Core MaterialBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>Handle del material compartido del rango, o 0 si no existe.</summary>
    public static uint MaterialGetShared(ulong entityId, uint range)
    {
        if (_materialGetShared is null) return 0;
        return unchecked((uint)_materialGetShared(entityId, range));
    }

    /// <summary>Handle de la instancia del rango (se crea si no existia), o 0.</summary>
    public static uint MaterialGetInstance(ulong entityId, uint range)
    {
        if (_materialGetInstance is null) return 0;
        return unchecked((uint)_materialGetInstance(entityId, range));
    }

    /// <summary>Nombre de activo del compartido, o null si no tiene o el handle es obsoleto.</summary>
    public static string? MaterialGetSharedName(uint handle)
    {
        if (_materialGetSharedName is null) return null;
        return ReadNativeString((buf, cap) => _materialGetSharedName(handle, buf, cap));
    }

    /// <summary>JSON completo del material, o null si el handle es obsoleto.</summary>
    public static string? MaterialGetJson(uint handle)
    {
        if (_materialGetJson is null) return null;
        return ReadNativeString((buf, cap) => _materialGetJson(handle, buf, cap));
    }

    /// <summary>
    /// Asigna por nombre el compartido del rango. 0 ok, -1 no encontrado,
    /// -2 nombre nulo, -4 puente no conectado.
    /// </summary>
    public static int MaterialSetShared(ulong entityId, uint range, string nombre)
    {
        if (_materialSetShared is null) return -4;
        if (nombre is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(nombre);
        try
        {
            return _materialSetShared(
                entityId,
                range,
                (IntPtr)utf8,
                (UIntPtr)System.Text.Encoding.UTF8.GetByteCount(nombre));
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Fusiona un JSON parcial sobre el material. 0 ok, -1 rechazado u obsoleto,
    /// -2 json nulo, -4 puente no conectado.
    /// </summary>
    public static int MaterialSetJson(uint handle, string json)
    {
        if (_materialSetJson is null) return -4;
        if (json is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(json);
        try
        {
            return _materialSetJson(
                handle,
                (IntPtr)utf8,
                (UIntPtr)System.Text.Encoding.UTF8.GetByteCount(json));
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>True solo si Rust libero la instancia (codigo 1).</summary>
    public static bool MaterialReleaseInstance(uint handle)
    {
        if (_materialReleaseInstance is null) return false;
        return _materialReleaseInstance(handle) == 1;
    }

    /// <summary>Numero de rangos de material de la entidad (0 si no hay o hay error).</summary>
    public static int MaterialRangeCount(ulong entityId)
    {
        if (_materialRangeCount is null) return 0;
        return Math.Max(0, _materialRangeCount(entityId));
    }

    /// <summary>Ultimo error del puente de materiales, o null.</summary>
    public static string? MaterialLastError()
    {
        if (_materialLastError is null) return null;
        return ReadNativeString((buf, cap) => _materialLastError(buf, cap));

    }

    // Puente de mallas dinámicas (Mesh.colors32).
    private static MeshSetVertexColorsDelegate? _meshSetVertexColors;
    private static MeshVertexCountDelegate? _meshVertexCount;

    [UnmanagedCallersOnly(EntryPoint = "InitMeshBridge")]
    public static void InitMeshBridge(IntPtr callbacksPtr)
    {
        if (callbacksPtr == IntPtr.Zero) return;
        HandshakeTabla<MeshBridgeCallbacks>("Mesh", callbacksPtr);
        var cb = Marshal.PtrToStructure<MeshBridgeCallbacks>(callbacksPtr);
        if (cb.MeshSetVertexColors != IntPtr.Zero)
            _meshSetVertexColors = Marshal.GetDelegateForFunctionPointer<MeshSetVertexColorsDelegate>(cb.MeshSetVertexColors);
        if (cb.MeshVertexCount != IntPtr.Zero)
            _meshVertexCount = Marshal.GetDelegateForFunctionPointer<MeshVertexCountDelegate>(cb.MeshVertexCount);
        Log(2, "GlassEngine.Core MeshBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>Empuja colores por vértice RGBA a la malla de la entidad.</summary>
    public static int MeshSetVertexColors(ulong entityId, bool shared, float[] rgba)
    {
        if (_meshSetVertexColors is null) return -4;
        if (rgba.Length == 0) return _meshSetVertexColors(entityId, shared ? 1 : 0, IntPtr.Zero, UIntPtr.Zero);
        var handle = GCHandle.Alloc(rgba, GCHandleType.Pinned);
        try
        {
            return _meshSetVertexColors(
                entityId, shared ? 1 : 0, handle.AddrOfPinnedObject(),
                (UIntPtr)(rgba.Length / 4));
        }
        finally { handle.Free(); }
    }

    public static int MeshVertexCount(ulong entityId)
        => _meshVertexCount is null ? 0 : Math.Max(0, _meshVertexCount(entityId));

    /// <summary>Color de MaterialPropertyBlock al motor; has=false limpia.</summary>
    public static int MaterialSetPropertyColor(
        ulong entityId, int range, bool has, float r, float g, float b, float a)
    {
        if (_materialSetPropertyColor is null) return -4;
        return _materialSetPropertyColor(entityId, range, has ? 1 : 0, r, g, b, a);
    }

    /// <summary>Handle del material compartido por nombre de activo, o 0.</summary>
    public static uint MaterialGetByName(string nombre)
    {
        if (_materialGetByName is null || string.IsNullOrEmpty(nombre)) return 0;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(nombre);
        try
        {
            return unchecked((uint)_materialGetByName(
                utf8, (UIntPtr)System.Text.Encoding.UTF8.GetByteCount(nombre)));
        }
        finally { Marshal.FreeCoTaskMem(utf8); }
    }

[StructLayout(LayoutKind.Sequential)]
public struct HierarchyBridgeCallbacks
{
    // Orden idéntico a la struct HierarchyBridgeCallbacks de Rust (host.rs).
    public IntPtr GetParent;
    public IntPtr SetParent;
    public IntPtr GetWorldTransform;
    public IntPtr SetWorldTransform;
    public IntPtr GetChildCount;
    public IntPtr GetChild;
    public IntPtr GetEntityName;
}

[StructLayout(LayoutKind.Sequential)]
public struct MaterialBridgeCallbacks
{
    // Orden identico a la struct MaterialBridgeCallbacks de Rust (host.rs).
    public IntPtr MaterialGetShared;
    public IntPtr MaterialGetInstance;
    public IntPtr MaterialGetSharedName;
    public IntPtr MaterialGetJson;
    public IntPtr MaterialSetShared;
    public IntPtr MaterialSetJson;
    public IntPtr MaterialReleaseInstance;
    public IntPtr MaterialRangeCount;
    public IntPtr MaterialLastError;
    public IntPtr MaterialGetByName;
    // Anadido AL FINAL (.147 MaterialPropertyBlock): mismo orden en Rust.
    public IntPtr MaterialSetPropertyColor;
}

[StructLayout(LayoutKind.Sequential)]
public struct MeshBridgeCallbacks
{
    // Orden identico a la struct MeshBridgeCallbacks de Rust (host.rs).
    public IntPtr MeshSetVertexColors;
    public IntPtr MeshVertexCount;
}

[StructLayout(LayoutKind.Sequential)]
public struct UiBridgeCallbacks
{
    public IntPtr SetText;
    public IntPtr SetFontSize;
    public IntPtr SetTextColor;
    public IntPtr SetImageSprite;
    public IntPtr SetImageColor;
    public IntPtr SetButtonColor;
    public IntPtr SetAnchoredPos;
    public IntPtr SetSizeDelta;
        // Añadidos AL FINAL (drag & drop): getters del último gesto.
        public IntPtr GetDraggedId;
        public IntPtr GetDropTargetId;
        public IntPtr SetBackgroundColor;
        public IntPtr SetBorderRadius;
        public IntPtr SetOpacity;
        public IntPtr SetOverflow;
        public IntPtr SetLetterSpacing;
        public IntPtr SetBorder;
        public IntPtr SetAnchorMin;
        public IntPtr SetAnchorMax;
        public IntPtr SetPivot;
        // Añadidos AL FINAL (RawImage, paquete 1 de controles): el orden
        // debe ser idéntico al struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetRawImageTexture;
        public IntPtr SetRawImageColor;
        public IntPtr SetRawImageUvRect;
        // Añadidos AL FINAL (AspectRatioFitter, paquete 2 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetAspectRatioFitterMode;
        public IntPtr SetAspectRatioFitterRatio;
        // Añadidos AL FINAL (Text finos, paquete 3 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetTextBold;
        public IntPtr SetTextItalic;
        public IntPtr SetTextAutoSize;
        public IntPtr SetTextMinSize;
        public IntPtr SetTextMaxSize;
        // Añadidos AL FINAL (Image finos, paquete 4 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetImageType;
        public IntPtr SetImageBorder;
        public IntPtr SetImageFillAmount;
        public IntPtr SetImageFillMethod;
        public IntPtr SetImageFillOrigin;
        // Añadidos AL FINAL (Button finos, paquete 5 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetButtonColorNormal;
        public IntPtr SetButtonColorHighlighted;
        public IntPtr SetButtonColorPressed;
        public IntPtr SetButtonColorSelected;
        public IntPtr SetButtonColorDisabled;
        public IntPtr SetButtonColorMultiplier;
        public IntPtr SetButtonFadeDuration;
        public IntPtr SetButtonTransition;
        // Añadidos AL FINAL (InputField finos, paquete 6 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetInputText;
        public IntPtr SetInputPlaceholder;
        public IntPtr SetInputFontSize;
        public IntPtr SetInputColor;
        public IntPtr SetInputContentType;
        public IntPtr SetInputCharacterLimit;
        // Añadidos AL FINAL (Toggle + ToggleGroup, paquete 7 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetToggleIsOn;
        public IntPtr SetToggleGraphic;
        public IntPtr SetToggleGroup;
        public IntPtr SetToggleGroupAllowSwitchOff;
        // Añadidos AL FINAL (Slider, paquete 8 de controles): mismo
        // orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetSliderMinValue;
        public IntPtr SetSliderMaxValue;
        public IntPtr SetSliderValue;
        public IntPtr SetSliderWholeNumbers;
        public IntPtr SetSliderDirection;
        public IntPtr SetSliderFillColor;
        public IntPtr SetSliderHandleColor;
        // Añadidos AL FINAL (Scrollbar, paquete 9 de controles): mismo
        // orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetScrollbarValue;
        public IntPtr SetScrollbarSize;
        public IntPtr SetScrollbarNumberOfSteps;
        public IntPtr SetScrollbarDirection;
        public IntPtr SetScrollbarHandleColor;
        // Añadidos AL FINAL (Dropdown, paquete 10 de controles): mismo
        // orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetDropdownOptions;
        public IntPtr SetDropdownValue;
        // Añadidos AL FINAL (Shadow/Outline, paquete 11 de controles):
        // mismo orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetShadowEffectColor;
        public IntPtr SetShadowEffectDistance;
        public IntPtr SetOutlineEffectColor;
        public IntPtr SetOutlineEffectDistance;
        public IntPtr SetOutlineUseGraphicAlpha;
        // Añadidos AL FINAL (Mask, paquete 12 de controles): mismo
        // orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetMaskShowMaskGraphic;

        // Añadidos AL FINAL (ScrollRect, paquete 13 de controles): mismo
        // orden que el struct UiBridgeCallbacks de Rust (host.rs).
        public IntPtr SetScrollRectHorizontal;
        public IntPtr SetScrollRectVertical;
        public IntPtr SetScrollRectMovementType;
        public IntPtr SetScrollRectElasticity;
        public IntPtr SetScrollRectInertia;
        public IntPtr SetScrollRectDecelerationRate;
        public IntPtr SetScrollRectScrollSensitivity;
        public IntPtr SetScrollRectContent;
        public IntPtr SetScrollRectHorizontalScrollbar;
        public IntPtr SetScrollRectVerticalScrollbar;
        public IntPtr SetScrollRectNormalizedPosition;
        // AL FINAL, tras los paquetes de controles (F10,
        // despachador): info del botón
        // nativo de una entidad. Un host anterior no lo escribe y un
        // managed anterior no lo lee; ningún offset se mueve.
        public IntPtr GetButtonInfo;
        // AL FINAL (render de malla UI personalizada): mismo
        // orden que UiBridgeCallbacks en Rust.
        public IntPtr SetCustomMesh;
        public IntPtr ClearCustomMesh;
}

private static UiSetTextDelegate? _uiSetText;
private static UiSetFontSizeDelegate? _uiSetFontSize;
private static UiSetTextColorDelegate? _uiSetTextColor;
private static UiSetImageSpriteDelegate? _uiSetImageSprite;
private static UiSetImageColorDelegate? _uiSetImageColor;
private static UiSetButtonColorDelegate? _uiSetButtonColor;
private static UiSetAnchoredPosDelegate? _uiSetAnchoredPos;
private static UiSetSizeDeltaDelegate? _uiSetSizeDelta;
private static UiSetBackgroundColorDelegate? _uiSetBackgroundColor;
private static UiSetBorderRadiusDelegate? _uiSetBorderRadius;
private static UiSetOpacityDelegate? _uiSetOpacity;
private static UiSetOverflowDelegate? _uiSetOverflow;
private static UiSetLetterSpacingDelegate? _uiSetLetterSpacing;
private static UiSetBorderDelegate? _uiSetBorder;
private static UiSetAnchorMinDelegate? _uiSetAnchorMin;
private static UiSetAnchorMaxDelegate? _uiSetAnchorMax;
private static UiSetPivotDelegate? _uiSetPivot;
private static UiSetRawImageTextureDelegate? _uiSetRawImageTexture;
private static UiSetRawImageColorDelegate? _uiSetRawImageColor;
private static UiSetRawImageUvRectDelegate? _uiSetRawImageUvRect;
private static UiSetAspectRatioFitterModeDelegate? _uiSetAspectRatioFitterMode;
private static UiSetAspectRatioFitterRatioDelegate? _uiSetAspectRatioFitterRatio;
private static UiSetTextBoldDelegate? _uiSetTextBold;
private static UiSetTextItalicDelegate? _uiSetTextItalic;
private static UiSetTextAutoSizeDelegate? _uiSetTextAutoSize;
private static UiSetTextMinSizeDelegate? _uiSetTextMinSize;
private static UiSetTextMaxSizeDelegate? _uiSetTextMaxSize;
private static UiSetImageTypeDelegate? _uiSetImageType;
private static UiSetImageBorderDelegate? _uiSetImageBorder;
private static UiSetImageFillAmountDelegate? _uiSetImageFillAmount;
private static UiSetImageFillMethodDelegate? _uiSetImageFillMethod;
private static UiSetImageFillOriginDelegate? _uiSetImageFillOrigin;
private static UiSetButtonColorNormalDelegate? _uiSetButtonColorNormal;
private static UiSetButtonColorHighlightedDelegate? _uiSetButtonColorHighlighted;
private static UiSetButtonColorPressedDelegate? _uiSetButtonColorPressed;
private static UiSetButtonColorSelectedDelegate? _uiSetButtonColorSelected;
private static UiSetButtonColorDisabledDelegate? _uiSetButtonColorDisabled;
private static UiSetButtonColorMultiplierDelegate? _uiSetButtonColorMultiplier;
private static UiSetButtonFadeDurationDelegate? _uiSetButtonFadeDuration;
private static UiSetButtonTransitionDelegate? _uiSetButtonTransition;
private static UiSetInputTextDelegate? _uiSetInputText;
private static UiSetInputPlaceholderDelegate? _uiSetInputPlaceholder;
private static UiSetInputFontSizeDelegate? _uiSetInputFontSize;
private static UiSetInputColorDelegate? _uiSetInputColor;
private static UiSetInputContentTypeDelegate? _uiSetInputContentType;
private static UiSetInputCharacterLimitDelegate? _uiSetInputCharacterLimit;
private static UiSetToggleIsOnDelegate? _uiSetToggleIsOn;
private static UiSetToggleGraphicDelegate? _uiSetToggleGraphic;
private static UiSetToggleGroupDelegate? _uiSetToggleGroup;
private static UiSetToggleGroupAllowSwitchOffDelegate? _uiSetToggleGroupAllowSwitchOff;
private static UiSetSliderMinValueDelegate? _uiSetSliderMinValue;
private static UiSetSliderMaxValueDelegate? _uiSetSliderMaxValue;
private static UiSetSliderValueDelegate? _uiSetSliderValue;
private static UiSetSliderWholeNumbersDelegate? _uiSetSliderWholeNumbers;
private static UiSetSliderDirectionDelegate? _uiSetSliderDirection;
private static UiSetSliderFillColorDelegate? _uiSetSliderFillColor;
private static UiSetSliderHandleColorDelegate? _uiSetSliderHandleColor;
private static UiSetScrollbarValueDelegate? _uiSetScrollbarValue;
private static UiSetScrollbarSizeDelegate? _uiSetScrollbarSize;
private static UiSetScrollbarNumberOfStepsDelegate? _uiSetScrollbarNumberOfSteps;
private static UiSetScrollbarDirectionDelegate? _uiSetScrollbarDirection;
private static UiSetScrollbarHandleColorDelegate? _uiSetScrollbarHandleColor;
private static UiSetDropdownOptionsDelegate? _uiSetDropdownOptions;
private static UiSetDropdownValueDelegate? _uiSetDropdownValue;
private static UiSetShadowEffectColorDelegate? _uiSetShadowEffectColor;
private static UiSetShadowEffectDistanceDelegate? _uiSetShadowEffectDistance;
private static UiSetOutlineEffectColorDelegate? _uiSetOutlineEffectColor;
private static UiSetOutlineEffectDistanceDelegate? _uiSetOutlineEffectDistance;
private static UiSetOutlineUseGraphicAlphaDelegate? _uiSetOutlineUseGraphicAlpha;
private static UiSetMaskShowMaskGraphicDelegate? _uiSetMaskShowMaskGraphic;
private static UiSetScrollRectHorizontalDelegate? _uiSetScrollRectHorizontal;
private static UiSetScrollRectVerticalDelegate? _uiSetScrollRectVertical;
private static UiSetScrollRectMovementTypeDelegate? _uiSetScrollRectMovementType;
private static UiSetScrollRectElasticityDelegate? _uiSetScrollRectElasticity;
private static UiSetScrollRectInertiaDelegate? _uiSetScrollRectInertia;
private static UiSetScrollRectDecelerationRateDelegate? _uiSetScrollRectDecelerationRate;
private static UiSetScrollRectScrollSensitivityDelegate? _uiSetScrollRectScrollSensitivity;
private static UiSetScrollRectContentDelegate? _uiSetScrollRectContent;
private static UiSetScrollRectHorizontalScrollbarDelegate? _uiSetScrollRectHorizontalScrollbar;
private static UiSetScrollRectVerticalScrollbarDelegate? _uiSetScrollRectVerticalScrollbar;
private static UiSetScrollRectNormalizedPositionDelegate? _uiSetScrollRectNormalizedPosition;
    private static UiGetDraggedIdDelegate? _uiGetDraggedId;
    private static UiGetDropTargetIdDelegate? _uiGetDropTargetId;
    private static UiGetButtonInfoDelegate? _uiGetButtonInfo;
private static UiSetCustomMeshDelegate? _uiSetCustomMesh;
private static UiClearCustomMeshDelegate? _uiClearCustomMesh;

public static bool UiBridgeAvailable => _uiSetText != null;

[UnmanagedCallersOnly(EntryPoint = "InitUiBridge")]
public static unsafe void InitUiBridge(UiBridgeCallbacks* callbacks)
{
    if (callbacks == null) return;
    HandshakeTabla<UiBridgeCallbacks>("Ui", (IntPtr)callbacks);

    if (callbacks->SetText != IntPtr.Zero)
        _uiSetText = Marshal.GetDelegateForFunctionPointer<UiSetTextDelegate>(callbacks->SetText);
    if (callbacks->SetFontSize != IntPtr.Zero)
        _uiSetFontSize = Marshal.GetDelegateForFunctionPointer<UiSetFontSizeDelegate>(callbacks->SetFontSize);
    if (callbacks->SetTextColor != IntPtr.Zero)
        _uiSetTextColor = Marshal.GetDelegateForFunctionPointer<UiSetTextColorDelegate>(callbacks->SetTextColor);
    if (callbacks->SetImageSprite != IntPtr.Zero)
        _uiSetImageSprite = Marshal.GetDelegateForFunctionPointer<UiSetImageSpriteDelegate>(callbacks->SetImageSprite);
    if (callbacks->SetImageColor != IntPtr.Zero)
        _uiSetImageColor = Marshal.GetDelegateForFunctionPointer<UiSetImageColorDelegate>(callbacks->SetImageColor);
    if (callbacks->SetButtonColor != IntPtr.Zero)
        _uiSetButtonColor = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorDelegate>(callbacks->SetButtonColor);
    if (callbacks->SetAnchoredPos != IntPtr.Zero)
        _uiSetAnchoredPos = Marshal.GetDelegateForFunctionPointer<UiSetAnchoredPosDelegate>(callbacks->SetAnchoredPos);
    if (callbacks->SetSizeDelta != IntPtr.Zero)
        _uiSetSizeDelta = Marshal.GetDelegateForFunctionPointer<UiSetSizeDeltaDelegate>(callbacks->SetSizeDelta);
    if (callbacks->SetBackgroundColor != IntPtr.Zero)
        _uiSetBackgroundColor = Marshal.GetDelegateForFunctionPointer<UiSetBackgroundColorDelegate>(callbacks->SetBackgroundColor);
    if (callbacks->SetBorderRadius != IntPtr.Zero)
        _uiSetBorderRadius = Marshal.GetDelegateForFunctionPointer<UiSetBorderRadiusDelegate>(callbacks->SetBorderRadius);
    if (callbacks->SetOpacity != IntPtr.Zero)
        _uiSetOpacity = Marshal.GetDelegateForFunctionPointer<UiSetOpacityDelegate>(callbacks->SetOpacity);
    if (callbacks->SetOverflow != IntPtr.Zero)
        _uiSetOverflow = Marshal.GetDelegateForFunctionPointer<UiSetOverflowDelegate>(callbacks->SetOverflow);
    if (callbacks->SetLetterSpacing != IntPtr.Zero)
        _uiSetLetterSpacing = Marshal.GetDelegateForFunctionPointer<UiSetLetterSpacingDelegate>(callbacks->SetLetterSpacing);
    if (callbacks->SetBorder != IntPtr.Zero)
        _uiSetBorder = Marshal.GetDelegateForFunctionPointer<UiSetBorderDelegate>(callbacks->SetBorder);
    if (callbacks->SetAnchorMin != IntPtr.Zero)
        _uiSetAnchorMin = Marshal.GetDelegateForFunctionPointer<UiSetAnchorMinDelegate>(callbacks->SetAnchorMin);
    if (callbacks->SetAnchorMax != IntPtr.Zero)
        _uiSetAnchorMax = Marshal.GetDelegateForFunctionPointer<UiSetAnchorMaxDelegate>(callbacks->SetAnchorMax);
    if (callbacks->SetPivot != IntPtr.Zero)
        _uiSetPivot = Marshal.GetDelegateForFunctionPointer<UiSetPivotDelegate>(callbacks->SetPivot);
    if (callbacks->SetRawImageTexture != IntPtr.Zero)
        _uiSetRawImageTexture = Marshal.GetDelegateForFunctionPointer<UiSetRawImageTextureDelegate>(callbacks->SetRawImageTexture);
    if (callbacks->SetRawImageColor != IntPtr.Zero)
        _uiSetRawImageColor = Marshal.GetDelegateForFunctionPointer<UiSetRawImageColorDelegate>(callbacks->SetRawImageColor);
    if (callbacks->SetRawImageUvRect != IntPtr.Zero)
        _uiSetRawImageUvRect = Marshal.GetDelegateForFunctionPointer<UiSetRawImageUvRectDelegate>(callbacks->SetRawImageUvRect);
    if (callbacks->SetAspectRatioFitterMode != IntPtr.Zero)
        _uiSetAspectRatioFitterMode = Marshal.GetDelegateForFunctionPointer<UiSetAspectRatioFitterModeDelegate>(callbacks->SetAspectRatioFitterMode);
    if (callbacks->SetAspectRatioFitterRatio != IntPtr.Zero)
        _uiSetAspectRatioFitterRatio = Marshal.GetDelegateForFunctionPointer<UiSetAspectRatioFitterRatioDelegate>(callbacks->SetAspectRatioFitterRatio);
    if (callbacks->SetTextBold != IntPtr.Zero)
        _uiSetTextBold = Marshal.GetDelegateForFunctionPointer<UiSetTextBoldDelegate>(callbacks->SetTextBold);
    if (callbacks->SetTextItalic != IntPtr.Zero)
        _uiSetTextItalic = Marshal.GetDelegateForFunctionPointer<UiSetTextItalicDelegate>(callbacks->SetTextItalic);
    if (callbacks->SetTextAutoSize != IntPtr.Zero)
        _uiSetTextAutoSize = Marshal.GetDelegateForFunctionPointer<UiSetTextAutoSizeDelegate>(callbacks->SetTextAutoSize);
    if (callbacks->SetTextMinSize != IntPtr.Zero)
        _uiSetTextMinSize = Marshal.GetDelegateForFunctionPointer<UiSetTextMinSizeDelegate>(callbacks->SetTextMinSize);
    if (callbacks->SetTextMaxSize != IntPtr.Zero)
        _uiSetTextMaxSize = Marshal.GetDelegateForFunctionPointer<UiSetTextMaxSizeDelegate>(callbacks->SetTextMaxSize);
    if (callbacks->SetImageType != IntPtr.Zero)
        _uiSetImageType = Marshal.GetDelegateForFunctionPointer<UiSetImageTypeDelegate>(callbacks->SetImageType);
    if (callbacks->SetImageBorder != IntPtr.Zero)
        _uiSetImageBorder = Marshal.GetDelegateForFunctionPointer<UiSetImageBorderDelegate>(callbacks->SetImageBorder);
    if (callbacks->SetImageFillAmount != IntPtr.Zero)
        _uiSetImageFillAmount = Marshal.GetDelegateForFunctionPointer<UiSetImageFillAmountDelegate>(callbacks->SetImageFillAmount);
    if (callbacks->SetImageFillMethod != IntPtr.Zero)
        _uiSetImageFillMethod = Marshal.GetDelegateForFunctionPointer<UiSetImageFillMethodDelegate>(callbacks->SetImageFillMethod);
    if (callbacks->SetImageFillOrigin != IntPtr.Zero)
        _uiSetImageFillOrigin = Marshal.GetDelegateForFunctionPointer<UiSetImageFillOriginDelegate>(callbacks->SetImageFillOrigin);
    if (callbacks->SetButtonColorNormal != IntPtr.Zero)
        _uiSetButtonColorNormal = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorNormalDelegate>(callbacks->SetButtonColorNormal);
    if (callbacks->SetButtonColorHighlighted != IntPtr.Zero)
        _uiSetButtonColorHighlighted = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorHighlightedDelegate>(callbacks->SetButtonColorHighlighted);
    if (callbacks->SetButtonColorPressed != IntPtr.Zero)
        _uiSetButtonColorPressed = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorPressedDelegate>(callbacks->SetButtonColorPressed);
    if (callbacks->SetButtonColorSelected != IntPtr.Zero)
        _uiSetButtonColorSelected = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorSelectedDelegate>(callbacks->SetButtonColorSelected);
    if (callbacks->SetButtonColorDisabled != IntPtr.Zero)
        _uiSetButtonColorDisabled = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorDisabledDelegate>(callbacks->SetButtonColorDisabled);
    if (callbacks->SetButtonColorMultiplier != IntPtr.Zero)
        _uiSetButtonColorMultiplier = Marshal.GetDelegateForFunctionPointer<UiSetButtonColorMultiplierDelegate>(callbacks->SetButtonColorMultiplier);
    if (callbacks->SetButtonFadeDuration != IntPtr.Zero)
        _uiSetButtonFadeDuration = Marshal.GetDelegateForFunctionPointer<UiSetButtonFadeDurationDelegate>(callbacks->SetButtonFadeDuration);
    if (callbacks->SetButtonTransition != IntPtr.Zero)
        _uiSetButtonTransition = Marshal.GetDelegateForFunctionPointer<UiSetButtonTransitionDelegate>(callbacks->SetButtonTransition);
    if (callbacks->SetInputText != IntPtr.Zero)
        _uiSetInputText = Marshal.GetDelegateForFunctionPointer<UiSetInputTextDelegate>(callbacks->SetInputText);
    if (callbacks->SetInputPlaceholder != IntPtr.Zero)
        _uiSetInputPlaceholder = Marshal.GetDelegateForFunctionPointer<UiSetInputPlaceholderDelegate>(callbacks->SetInputPlaceholder);
    if (callbacks->SetInputFontSize != IntPtr.Zero)
        _uiSetInputFontSize = Marshal.GetDelegateForFunctionPointer<UiSetInputFontSizeDelegate>(callbacks->SetInputFontSize);
    if (callbacks->SetInputColor != IntPtr.Zero)
        _uiSetInputColor = Marshal.GetDelegateForFunctionPointer<UiSetInputColorDelegate>(callbacks->SetInputColor);
    if (callbacks->SetInputContentType != IntPtr.Zero)
        _uiSetInputContentType = Marshal.GetDelegateForFunctionPointer<UiSetInputContentTypeDelegate>(callbacks->SetInputContentType);
    if (callbacks->SetInputCharacterLimit != IntPtr.Zero)
        _uiSetInputCharacterLimit = Marshal.GetDelegateForFunctionPointer<UiSetInputCharacterLimitDelegate>(callbacks->SetInputCharacterLimit);
    if (callbacks->SetToggleIsOn != IntPtr.Zero)
        _uiSetToggleIsOn = Marshal.GetDelegateForFunctionPointer<UiSetToggleIsOnDelegate>(callbacks->SetToggleIsOn);
    if (callbacks->SetToggleGraphic != IntPtr.Zero)
        _uiSetToggleGraphic = Marshal.GetDelegateForFunctionPointer<UiSetToggleGraphicDelegate>(callbacks->SetToggleGraphic);
    if (callbacks->SetToggleGroup != IntPtr.Zero)
        _uiSetToggleGroup = Marshal.GetDelegateForFunctionPointer<UiSetToggleGroupDelegate>(callbacks->SetToggleGroup);
    if (callbacks->SetToggleGroupAllowSwitchOff != IntPtr.Zero)
        _uiSetToggleGroupAllowSwitchOff = Marshal.GetDelegateForFunctionPointer<UiSetToggleGroupAllowSwitchOffDelegate>(callbacks->SetToggleGroupAllowSwitchOff);
    if (callbacks->SetSliderMinValue != IntPtr.Zero)
        _uiSetSliderMinValue = Marshal.GetDelegateForFunctionPointer<UiSetSliderMinValueDelegate>(callbacks->SetSliderMinValue);
    if (callbacks->SetSliderMaxValue != IntPtr.Zero)
        _uiSetSliderMaxValue = Marshal.GetDelegateForFunctionPointer<UiSetSliderMaxValueDelegate>(callbacks->SetSliderMaxValue);
    if (callbacks->SetSliderValue != IntPtr.Zero)
        _uiSetSliderValue = Marshal.GetDelegateForFunctionPointer<UiSetSliderValueDelegate>(callbacks->SetSliderValue);
    if (callbacks->SetSliderWholeNumbers != IntPtr.Zero)
        _uiSetSliderWholeNumbers = Marshal.GetDelegateForFunctionPointer<UiSetSliderWholeNumbersDelegate>(callbacks->SetSliderWholeNumbers);
    if (callbacks->SetSliderDirection != IntPtr.Zero)
        _uiSetSliderDirection = Marshal.GetDelegateForFunctionPointer<UiSetSliderDirectionDelegate>(callbacks->SetSliderDirection);
    if (callbacks->SetSliderFillColor != IntPtr.Zero)
        _uiSetSliderFillColor = Marshal.GetDelegateForFunctionPointer<UiSetSliderFillColorDelegate>(callbacks->SetSliderFillColor);
    if (callbacks->SetSliderHandleColor != IntPtr.Zero)
        _uiSetSliderHandleColor = Marshal.GetDelegateForFunctionPointer<UiSetSliderHandleColorDelegate>(callbacks->SetSliderHandleColor);
    if (callbacks->SetScrollbarValue != IntPtr.Zero)
        _uiSetScrollbarValue = Marshal.GetDelegateForFunctionPointer<UiSetScrollbarValueDelegate>(callbacks->SetScrollbarValue);
    if (callbacks->SetScrollbarSize != IntPtr.Zero)
        _uiSetScrollbarSize = Marshal.GetDelegateForFunctionPointer<UiSetScrollbarSizeDelegate>(callbacks->SetScrollbarSize);
    if (callbacks->SetScrollbarNumberOfSteps != IntPtr.Zero)
        _uiSetScrollbarNumberOfSteps = Marshal.GetDelegateForFunctionPointer<UiSetScrollbarNumberOfStepsDelegate>(callbacks->SetScrollbarNumberOfSteps);
    if (callbacks->SetScrollbarDirection != IntPtr.Zero)
        _uiSetScrollbarDirection = Marshal.GetDelegateForFunctionPointer<UiSetScrollbarDirectionDelegate>(callbacks->SetScrollbarDirection);
    if (callbacks->SetScrollbarHandleColor != IntPtr.Zero)
        _uiSetScrollbarHandleColor = Marshal.GetDelegateForFunctionPointer<UiSetScrollbarHandleColorDelegate>(callbacks->SetScrollbarHandleColor);
        if (callbacks->SetDropdownOptions != IntPtr.Zero)
            _uiSetDropdownOptions = Marshal.GetDelegateForFunctionPointer<UiSetDropdownOptionsDelegate>(callbacks->SetDropdownOptions);
        if (callbacks->SetDropdownValue != IntPtr.Zero)
            _uiSetDropdownValue = Marshal.GetDelegateForFunctionPointer<UiSetDropdownValueDelegate>(callbacks->SetDropdownValue);
        if (callbacks->SetShadowEffectColor != IntPtr.Zero)
            _uiSetShadowEffectColor = Marshal.GetDelegateForFunctionPointer<UiSetShadowEffectColorDelegate>(callbacks->SetShadowEffectColor);
        if (callbacks->SetShadowEffectDistance != IntPtr.Zero)
            _uiSetShadowEffectDistance = Marshal.GetDelegateForFunctionPointer<UiSetShadowEffectDistanceDelegate>(callbacks->SetShadowEffectDistance);
        if (callbacks->SetOutlineEffectColor != IntPtr.Zero)
            _uiSetOutlineEffectColor = Marshal.GetDelegateForFunctionPointer<UiSetOutlineEffectColorDelegate>(callbacks->SetOutlineEffectColor);
        if (callbacks->SetOutlineEffectDistance != IntPtr.Zero)
            _uiSetOutlineEffectDistance = Marshal.GetDelegateForFunctionPointer<UiSetOutlineEffectDistanceDelegate>(callbacks->SetOutlineEffectDistance);
        if (callbacks->SetOutlineUseGraphicAlpha != IntPtr.Zero)
            _uiSetOutlineUseGraphicAlpha = Marshal.GetDelegateForFunctionPointer<UiSetOutlineUseGraphicAlphaDelegate>(callbacks->SetOutlineUseGraphicAlpha);
        if (callbacks->SetMaskShowMaskGraphic != IntPtr.Zero)
            _uiSetMaskShowMaskGraphic = Marshal.GetDelegateForFunctionPointer<UiSetMaskShowMaskGraphicDelegate>(callbacks->SetMaskShowMaskGraphic);
        if (callbacks->SetScrollRectHorizontal != IntPtr.Zero)
            _uiSetScrollRectHorizontal = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectHorizontalDelegate>(callbacks->SetScrollRectHorizontal);
        if (callbacks->SetScrollRectVertical != IntPtr.Zero)
            _uiSetScrollRectVertical = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectVerticalDelegate>(callbacks->SetScrollRectVertical);
        if (callbacks->SetScrollRectMovementType != IntPtr.Zero)
            _uiSetScrollRectMovementType = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectMovementTypeDelegate>(callbacks->SetScrollRectMovementType);
        if (callbacks->SetScrollRectElasticity != IntPtr.Zero)
            _uiSetScrollRectElasticity = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectElasticityDelegate>(callbacks->SetScrollRectElasticity);
        if (callbacks->SetScrollRectInertia != IntPtr.Zero)
            _uiSetScrollRectInertia = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectInertiaDelegate>(callbacks->SetScrollRectInertia);
        if (callbacks->SetScrollRectDecelerationRate != IntPtr.Zero)
            _uiSetScrollRectDecelerationRate = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectDecelerationRateDelegate>(callbacks->SetScrollRectDecelerationRate);
        if (callbacks->SetScrollRectScrollSensitivity != IntPtr.Zero)
            _uiSetScrollRectScrollSensitivity = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectScrollSensitivityDelegate>(callbacks->SetScrollRectScrollSensitivity);
        if (callbacks->SetScrollRectContent != IntPtr.Zero)
            _uiSetScrollRectContent = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectContentDelegate>(callbacks->SetScrollRectContent);
        if (callbacks->SetScrollRectHorizontalScrollbar != IntPtr.Zero)
            _uiSetScrollRectHorizontalScrollbar = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectHorizontalScrollbarDelegate>(callbacks->SetScrollRectHorizontalScrollbar);
        if (callbacks->SetScrollRectVerticalScrollbar != IntPtr.Zero)
            _uiSetScrollRectVerticalScrollbar = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectVerticalScrollbarDelegate>(callbacks->SetScrollRectVerticalScrollbar);
        if (callbacks->SetScrollRectNormalizedPosition != IntPtr.Zero)
            _uiSetScrollRectNormalizedPosition = Marshal.GetDelegateForFunctionPointer<UiSetScrollRectNormalizedPositionDelegate>(callbacks->SetScrollRectNormalizedPosition);
        if (callbacks->GetDraggedId != IntPtr.Zero)
            _uiGetDraggedId = Marshal.GetDelegateForFunctionPointer<UiGetDraggedIdDelegate>(callbacks->GetDraggedId);
        if (callbacks->GetDropTargetId != IntPtr.Zero)
            _uiGetDropTargetId = Marshal.GetDelegateForFunctionPointer<UiGetDropTargetIdDelegate>(callbacks->GetDropTargetId);
        if (callbacks->GetButtonInfo != IntPtr.Zero)
            _uiGetButtonInfo = Marshal.GetDelegateForFunctionPointer<UiGetButtonInfoDelegate>(callbacks->GetButtonInfo);
        if (callbacks->SetCustomMesh != IntPtr.Zero)
            _uiSetCustomMesh = Marshal.GetDelegateForFunctionPointer<UiSetCustomMeshDelegate>(callbacks->SetCustomMesh);
        if (callbacks->ClearCustomMesh != IntPtr.Zero)
            _uiClearCustomMesh = Marshal.GetDelegateForFunctionPointer<UiClearCustomMeshDelegate>(callbacks->ClearCustomMesh);

    Log(2, "GlassEngine.Core UiBridge inicializado exitosamente desde Rust.");
}

public static int UiSetText(ulong entityId, string text)
{
    if (_uiSetText is null) return -4;
    IntPtr textUtf8 = Marshal.StringToCoTaskMemUTF8(text);
    try
    {
        return _uiSetText(entityId, textUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(textUtf8);
    }
}

public static int UiSetFontSize(ulong entityId, float fontSize)
{
    if (_uiSetFontSize is null) return -4;
    return _uiSetFontSize(entityId, fontSize);
}

public static int UiSetTextColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetTextColor is null) return -4;
    return _uiSetTextColor(entityId, r, g, b, a);
}

public static int UiSetImageSprite(ulong entityId, string sprite)
{
    if (_uiSetImageSprite is null) return -4;
    IntPtr spriteUtf8 = Marshal.StringToCoTaskMemUTF8(sprite);
    try
    {
        return _uiSetImageSprite(entityId, spriteUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(spriteUtf8);
    }
}

public static int UiSetImageColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetImageColor is null) return -4;
    return _uiSetImageColor(entityId, r, g, b, a);
}

public static int UiSetRawImageTexture(ulong entityId, string texture)
{
    if (_uiSetRawImageTexture is null) return -4;
    IntPtr textureUtf8 = Marshal.StringToCoTaskMemUTF8(texture);
    try
    {
        return _uiSetRawImageTexture(entityId, textureUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(textureUtf8);
    }
}

public static int UiSetRawImageColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetRawImageColor is null) return -4;
    return _uiSetRawImageColor(entityId, r, g, b, a);
}

public static int UiSetRawImageUvRect(ulong entityId, float x, float y, float w, float h)
{
    if (_uiSetRawImageUvRect is null) return -4;
    return _uiSetRawImageUvRect(entityId, x, y, w, h);
}

public static int UiSetAspectRatioFitterMode(ulong entityId, string mode)
{
    if (_uiSetAspectRatioFitterMode is null) return -4;
    IntPtr modeUtf8 = Marshal.StringToCoTaskMemUTF8(mode);
    try
    {
        return _uiSetAspectRatioFitterMode(entityId, modeUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(modeUtf8);
    }
}

public static int UiSetAspectRatioFitterRatio(ulong entityId, float ratio)
{
    if (_uiSetAspectRatioFitterRatio is null) return -4;
    return _uiSetAspectRatioFitterRatio(entityId, ratio);
}

public static int UiSetTextBold(ulong entityId, bool value)
{
    if (_uiSetTextBold is null) return -4;
    return _uiSetTextBold(entityId, value ? 1 : 0);
}

public static int UiSetTextItalic(ulong entityId, bool value)
{
    if (_uiSetTextItalic is null) return -4;
    return _uiSetTextItalic(entityId, value ? 1 : 0);
}

public static int UiSetTextAutoSize(ulong entityId, bool value)
{
    if (_uiSetTextAutoSize is null) return -4;
    return _uiSetTextAutoSize(entityId, value ? 1 : 0);
}

public static int UiSetTextMinSize(ulong entityId, float value)
{
    if (_uiSetTextMinSize is null) return -4;
    return _uiSetTextMinSize(entityId, value);
}

public static int UiSetTextMaxSize(ulong entityId, float value)
{
    if (_uiSetTextMaxSize is null) return -4;
    return _uiSetTextMaxSize(entityId, value);
}

public static int UiSetImageType(ulong entityId, string value)
{
    if (_uiSetImageType is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetImageType(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetImageBorder(ulong entityId, float l, float b, float r, float t)
{
    if (_uiSetImageBorder is null) return -4;
    return _uiSetImageBorder(entityId, l, b, r, t);
}

public static int UiSetImageFillAmount(ulong entityId, float value)
{
    if (_uiSetImageFillAmount is null) return -4;
    return _uiSetImageFillAmount(entityId, value);
}

public static int UiSetImageFillMethod(ulong entityId, string value)
{
    if (_uiSetImageFillMethod is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetImageFillMethod(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetImageFillOrigin(ulong entityId, int value)
{
    if (_uiSetImageFillOrigin is null) return -4;
    return _uiSetImageFillOrigin(entityId, value);
}

public static int UiSetButtonColorNormal(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColorNormal is null) return -4;
    return _uiSetButtonColorNormal(entityId, r, g, b, a);
}

public static int UiSetButtonColorHighlighted(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColorHighlighted is null) return -4;
    return _uiSetButtonColorHighlighted(entityId, r, g, b, a);
}

public static int UiSetButtonColorPressed(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColorPressed is null) return -4;
    return _uiSetButtonColorPressed(entityId, r, g, b, a);
}

public static int UiSetButtonColorSelected(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColorSelected is null) return -4;
    return _uiSetButtonColorSelected(entityId, r, g, b, a);
}

public static int UiSetButtonColorDisabled(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColorDisabled is null) return -4;
    return _uiSetButtonColorDisabled(entityId, r, g, b, a);
}

public static int UiSetButtonColorMultiplier(ulong entityId, float value)
{
    if (_uiSetButtonColorMultiplier is null) return -4;
    return _uiSetButtonColorMultiplier(entityId, value);
}

public static int UiSetButtonFadeDuration(ulong entityId, float value)
{
    if (_uiSetButtonFadeDuration is null) return -4;
    return _uiSetButtonFadeDuration(entityId, value);
}

public static int UiSetButtonTransition(ulong entityId, string value)
{
    if (_uiSetButtonTransition is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetButtonTransition(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetInputText(ulong entityId, string value)
{
    if (_uiSetInputText is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetInputText(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetInputPlaceholder(ulong entityId, string value)
{
    if (_uiSetInputPlaceholder is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetInputPlaceholder(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetInputFontSize(ulong entityId, float value)
{
    if (_uiSetInputFontSize is null) return -4;
    return _uiSetInputFontSize(entityId, value);
}

public static int UiSetInputColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetInputColor is null) return -4;
    return _uiSetInputColor(entityId, r, g, b, a);
}

public static int UiSetInputContentType(ulong entityId, string value)
{
    if (_uiSetInputContentType is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetInputContentType(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetInputCharacterLimit(ulong entityId, int value)
{
    if (_uiSetInputCharacterLimit is null) return -4;
    return _uiSetInputCharacterLimit(entityId, value);
}

public static int UiSetToggleIsOn(ulong entityId, bool value)
{
    if (_uiSetToggleIsOn is null) return -4;
    return _uiSetToggleIsOn(entityId, value ? 1 : 0);
}

public static int UiSetToggleGraphic(ulong entityId, string value)
{
    if (_uiSetToggleGraphic is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetToggleGraphic(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetToggleGroup(ulong entityId, ulong value)
{
    if (_uiSetToggleGroup is null) return -4;
    return _uiSetToggleGroup(entityId, value);
}

public static int UiSetToggleGroupAllowSwitchOff(ulong entityId, bool value)
{
    if (_uiSetToggleGroupAllowSwitchOff is null) return -4;
    return _uiSetToggleGroupAllowSwitchOff(entityId, value ? 1 : 0);
}

public static int UiSetSliderMinValue(ulong entityId, float value)
{
    if (_uiSetSliderMinValue is null) return -4;
    return _uiSetSliderMinValue(entityId, value);
}

public static int UiSetSliderMaxValue(ulong entityId, float value)
{
    if (_uiSetSliderMaxValue is null) return -4;
    return _uiSetSliderMaxValue(entityId, value);
}

public static int UiSetSliderValue(ulong entityId, float value)
{
    if (_uiSetSliderValue is null) return -4;
    return _uiSetSliderValue(entityId, value);
}

public static int UiSetSliderWholeNumbers(ulong entityId, bool value)
{
    if (_uiSetSliderWholeNumbers is null) return -4;
    return _uiSetSliderWholeNumbers(entityId, value ? 1 : 0);
}

public static int UiSetSliderDirection(ulong entityId, string value)
{
    if (_uiSetSliderDirection is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetSliderDirection(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetSliderFillColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetSliderFillColor is null) return -4;
    return _uiSetSliderFillColor(entityId, r, g, b, a);
}

public static int UiSetSliderHandleColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetSliderHandleColor is null) return -4;
    return _uiSetSliderHandleColor(entityId, r, g, b, a);
}

public static int UiSetScrollbarValue(ulong entityId, float value)
{
    if (_uiSetScrollbarValue is null) return -4;
    return _uiSetScrollbarValue(entityId, value);
}

public static int UiSetScrollbarSize(ulong entityId, float value)
{
    if (_uiSetScrollbarSize is null) return -4;
    return _uiSetScrollbarSize(entityId, value);
}

public static int UiSetScrollbarNumberOfSteps(ulong entityId, int value)
{
    if (_uiSetScrollbarNumberOfSteps is null) return -4;
    return _uiSetScrollbarNumberOfSteps(entityId, value);
}

public static int UiSetScrollbarDirection(ulong entityId, string value)
{
    if (_uiSetScrollbarDirection is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetScrollbarDirection(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetScrollbarHandleColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetScrollbarHandleColor is null) return -4;
    return _uiSetScrollbarHandleColor(entityId, r, g, b, a);
}

public static int UiSetDropdownOptions(ulong entityId, string value)
{
    if (_uiSetDropdownOptions is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetDropdownOptions(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}

public static int UiSetDropdownValue(ulong entityId, int value)
{
    if (_uiSetDropdownValue is null) return -4;
    return _uiSetDropdownValue(entityId, value);
}

public static int UiSetShadowEffectColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetShadowEffectColor is null) return -4;
    return _uiSetShadowEffectColor(entityId, r, g, b, a);
}

public static int UiSetShadowEffectDistance(ulong entityId, float x, float y)
{
    if (_uiSetShadowEffectDistance is null) return -4;
    return _uiSetShadowEffectDistance(entityId, x, y);
}

public static int UiSetOutlineEffectColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetOutlineEffectColor is null) return -4;
    return _uiSetOutlineEffectColor(entityId, r, g, b, a);
}

public static int UiSetOutlineEffectDistance(ulong entityId, float x, float y)
{
    if (_uiSetOutlineEffectDistance is null) return -4;
    return _uiSetOutlineEffectDistance(entityId, x, y);
}

public static int UiSetOutlineUseGraphicAlpha(ulong entityId, bool value)
{
    if (_uiSetOutlineUseGraphicAlpha is null) return -4;
    return _uiSetOutlineUseGraphicAlpha(entityId, value ? 1 : 0);
}
public static int UiSetMaskShowMaskGraphic(ulong entityId, bool value)
{
    if (_uiSetMaskShowMaskGraphic is null) return -4;
    return _uiSetMaskShowMaskGraphic(entityId, value ? 1 : 0);
}
public static int UiSetScrollRectHorizontal(ulong entityId, bool value)
{
    if (_uiSetScrollRectHorizontal is null) return -4;
    return _uiSetScrollRectHorizontal(entityId, value ? 1 : 0);
}
public static int UiSetScrollRectVertical(ulong entityId, bool value)
{
    if (_uiSetScrollRectVertical is null) return -4;
    return _uiSetScrollRectVertical(entityId, value ? 1 : 0);
}
public static int UiSetScrollRectMovementType(ulong entityId, string value)
{
    if (_uiSetScrollRectMovementType is null) return -4;
    IntPtr valueUtf8 = Marshal.StringToCoTaskMemUTF8(value);
    try
    {
        return _uiSetScrollRectMovementType(entityId, valueUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(valueUtf8);
    }
}
public static int UiSetScrollRectElasticity(ulong entityId, float value)
{
    if (_uiSetScrollRectElasticity is null) return -4;
    return _uiSetScrollRectElasticity(entityId, value);
}
public static int UiSetScrollRectInertia(ulong entityId, bool value)
{
    if (_uiSetScrollRectInertia is null) return -4;
    return _uiSetScrollRectInertia(entityId, value ? 1 : 0);
}
public static int UiSetScrollRectDecelerationRate(ulong entityId, float value)
{
    if (_uiSetScrollRectDecelerationRate is null) return -4;
    return _uiSetScrollRectDecelerationRate(entityId, value);
}
public static int UiSetScrollRectScrollSensitivity(ulong entityId, float value)
{
    if (_uiSetScrollRectScrollSensitivity is null) return -4;
    return _uiSetScrollRectScrollSensitivity(entityId, value);
}
public static int UiSetScrollRectContent(ulong entityId, ulong value)
{
    if (_uiSetScrollRectContent is null) return -4;
    return _uiSetScrollRectContent(entityId, value);
}
public static int UiSetScrollRectHorizontalScrollbar(ulong entityId, ulong value)
{
    if (_uiSetScrollRectHorizontalScrollbar is null) return -4;
    return _uiSetScrollRectHorizontalScrollbar(entityId, value);
}
public static int UiSetScrollRectVerticalScrollbar(ulong entityId, ulong value)
{
    if (_uiSetScrollRectVerticalScrollbar is null) return -4;
    return _uiSetScrollRectVerticalScrollbar(entityId, value);
}
public static int UiSetScrollRectNormalizedPosition(ulong entityId, float x, float y)
{
    if (_uiSetScrollRectNormalizedPosition is null) return -4;
    return _uiSetScrollRectNormalizedPosition(entityId, x, y);
}

public static int UiSetButtonColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetButtonColor is null) return -4;
    return _uiSetButtonColor(entityId, r, g, b, a);
}

public static int UiSetAnchoredPos(ulong entityId, float x, float y)
{
    if (_uiSetAnchoredPos is null) return -4;
    return _uiSetAnchoredPos(entityId, x, y);
}

public static int UiSetSizeDelta(ulong entityId, float x, float y)
{
    if (_uiSetSizeDelta is null) return -4;
    return _uiSetSizeDelta(entityId, x, y);
}

public static int UiSetBackgroundColor(ulong entityId, float r, float g, float b, float a)
{
    if (_uiSetBackgroundColor is null) return -4;
    return _uiSetBackgroundColor(entityId, r, g, b, a);
}

public static int UiSetBorderRadius(ulong entityId, float tl, float tr, float br, float bl)
{
    if (_uiSetBorderRadius is null) return -4;
    return _uiSetBorderRadius(entityId, tl, tr, br, bl);
}

public static int UiSetOpacity(ulong entityId, float opacity)
{
    if (_uiSetOpacity is null) return -4;
    return _uiSetOpacity(entityId, opacity);
}

public static int UiSetOverflow(ulong entityId, string overflow)
{
    if (_uiSetOverflow is null) return -4;
    IntPtr overflowUtf8 = Marshal.StringToCoTaskMemUTF8(overflow);
    try
    {
        return _uiSetOverflow(entityId, overflowUtf8);
    }
    finally
    {
        Marshal.FreeCoTaskMem(overflowUtf8);
    }
}

public static int UiSetLetterSpacing(ulong entityId, float px)
{
    if (_uiSetLetterSpacing is null) return -4;
    return _uiSetLetterSpacing(entityId, px);
}

public static int UiSetBorder(ulong entityId, float width, float r, float g, float b, float a)
{
    if (_uiSetBorder is null) return -4;
    return _uiSetBorder(entityId, width, r, g, b, a);
}

public static int UiSetAnchorMin(ulong entityId, float x, float y)
{
    if (_uiSetAnchorMin is null) return -4;
    return _uiSetAnchorMin(entityId, x, y);
}

public static int UiSetAnchorMax(ulong entityId, float x, float y)
{
    if (_uiSetAnchorMax is null) return -4;
    return _uiSetAnchorMax(entityId, x, y);
}

public static int UiSetPivot(ulong entityId, float x, float y)
{
    if (_uiSetPivot is null) return -4;
    return _uiSetPivot(entityId, x, y);
}

    /// <summary>Entidad del último arrastre del Canvas (0 si aún no hubo ninguno).</summary>
    public static ulong UiGetDraggedId()
    {
        if (_uiGetDraggedId is null) return 0;
        return _uiGetDraggedId();
    }

    /// <summary>Casilla que recibió la última suelta (0 si se soltó en vacío o no hubo suelta).</summary>
    public static ulong UiGetDropTargetId()
    {
        if (_uiGetDropTargetId is null) return 0;
        return _uiGetDropTargetId();
    }

    /// <summary>Botón nativo de la entidad (F10): true si la entidad
    /// tiene componente ui_button en la escena; en ese caso
    /// <paramref name="interactable"/> trae su estado. Sin puente o
    /// sin botón devuelve false.</summary>
    public static bool UiGetButtonInfo(ulong entityId, out bool interactable)
    {
        interactable = false;
        if (_uiGetButtonInfo is null) return false;
        int raw = 0;
        int found = _uiGetButtonInfo(entityId, out raw);
        if (found == 0) return false;
        interactable = raw != 0;
        return true;
    }

    /// <summary>Sube la malla UI personalizada de una entidad
    /// (Graphic.OnPopulateMesh) para que el pase UI la pinte.</summary>
    public static bool UiSetCustomMesh(ulong entityId,
        UiMeshVertexFfi[] vertices, uint[] indices, string textureName)
    {
        if (_uiSetCustomMesh is null) return false;
        return _uiSetCustomMesh(entityId, vertices, (uint)vertices.Length,
            indices, (uint)indices.Length, textureName ?? "") == 0;
    }

    /// <summary>Libera la malla UI personalizada de una entidad.</summary>
    public static bool UiClearCustomMesh(ulong entityId)
    {
        if (_uiClearCustomMesh is null) return false;
        return _uiClearCustomMesh(entityId) == 0;
    }

    // Punto de entrada del despachador de eventos de puntero (F10):
    // Rust (glass_ui::eventos vía glass_scripting) lo resuelve de
    // forma tolerante — un ensamblado sin este método arranca igual y
    // los eventos solo quedan en el log de Rust. La semántica de cada
    // tipo y la burbuja por la jerarquía viven en
    // EventSystem.DispatchNativePointerEvent (UnityEngineEventSystems).
    // kind: 0 Enter, 1 Exit, 2 Down, 3 Up, 4 Click, 5 BeginDrag,
    // 6 Drag, 7 EndDrag, 8 Drop (contrato de EventoPuntero::codigo).
    // Códigos: 0 = despachado; -1 = tipo desconocido; -3 = la
    // excepción de un handler ya se logueó (nunca cruza la frontera).
    // Los campos viajan en struct por puntero (espejo de
    // PointerEventFfi en host.rs): la firma con 9 argumentos sueltos
    // supera la aridad que netcorehost resuelve como FnPtr.
    [StructLayout(LayoutKind.Sequential)]
    public struct PointerEventNative
    {
        public ulong EntityId;
        public int Kind;
        public float X;
        public float Y;
        public int Button;
        public float PressX;
        public float PressY;
        public int Dragging;
        public ulong DraggedId;
    }

    [UnmanagedCallersOnly(EntryPoint = "DispatchPointerEvent")]
    public static unsafe int DispatchPointerEvent(PointerEventNative* ev)
    {
        if (ev is null)
        {
            return -3;
        }
        try
        {
            return UnityEngine.EventSystems.EventSystem.DispatchNativePointerEvent(
                ev->EntityId, ev->Kind, ev->X, ev->Y, ev->Button,
                ev->PressX, ev->PressY, ev->Dragging != 0, ev->DraggedId);
        }
        catch (Exception ex)
        {
            Log(4, $"[EventSystems] Error despachando el evento {ev->Kind} en la entidad {ev->EntityId}: {ex.Message}");
            return -3;
        }
    }
    /// <summary>
    /// Estado actual de la máquina: con controlador, el nombre del
    /// estado; sin controlador, el clip en curso. Cadena vacía si el
    /// puente no está conectado o la entidad no tiene Animator.
    /// </summary>
    public static string AnimatorCurrentState(ulong entityId)
    {
        if (_animatorCurrentState is null) return "";
        return ReadNativeString((buf, cap) => _animatorCurrentState(entityId, buf, cap)) ?? "";
    }

    // -----------------------------------------------------------------------
    // Puente del punto de interacción (Shader.SetInteractionPoint)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, con el mismo patrón que el de animación:
    // si el motor no encuentra InitInteractionBridge (un binario anterior
    // a este bloque), los delegados quedan nulos y la publicación es un
    // no-op silencioso en vez de tumbar el proceso.

    private static SetInteractionPointDelegate? _setInteractionPoint;
    private static ClearInteractionPointDelegate? _clearInteractionPoint;

    /// <summary>True cuando Rust conectó el puente de interacción.</summary>
    public static bool InteractionAvailable => _setInteractionPoint is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitInteractionBridge")]
    public static void InitInteractionBridge(IntPtr setFn, IntPtr clearFn)
    {
        if (setFn != IntPtr.Zero)
            _setInteractionPoint = Marshal.GetDelegateForFunctionPointer<SetInteractionPointDelegate>(setFn);
        if (clearFn != IntPtr.Zero)
            _clearInteractionPoint = Marshal.GetDelegateForFunctionPointer<ClearInteractionPointDelegate>(clearFn);

        Log(2, "GlassEngine.Core InteractionBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Publica el punto de interacción que leerán los grafos este frame
    /// (posición de mundo del intruso + radio en el vec4 global).
    /// Sin puente conectado no hace nada.
    /// </summary>
    public static void SetInteractionPoint(float x, float y, float z, float radius)
    {
        _setInteractionPoint?.Invoke(x, y, z, radius);
    }

    /// <summary>
    /// Limpia el punto de interacción (vuelve a su valor inactivo).
    /// Sin puente conectado no hace nada.
    /// </summary>
    public static void ClearInteractionPoint()
    {
        _clearInteractionPoint?.Invoke();
    }

    // -----------------------------------------------------------------------
    // Puente de la huella de caja (Shader.SetInteractionBox)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, como el de animación: InitInteractionBridge
    // ya fijó sus punteros posicionales y no se toca. Si el motor no
    // encuentra InitInteractionBoxBridge (un binario anterior a este
    // bloque), el delegado queda nulo y publicar la caja es un no-op
    // silencioso; la publicación esférica sigue funcionando por su
    // propio puente.

    private static SetInteractionBoxDelegate? _setInteractionBox;

    /// <summary>True cuando Rust conectó el puente de la huella de caja.</summary>
    public static bool InteractionBoxAvailable => _setInteractionBox is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitInteractionBoxBridge")]
    public static void InitInteractionBoxBridge(IntPtr boxFn)
    {
        if (boxFn != IntPtr.Zero)
            _setInteractionBox = Marshal.GetDelegateForFunctionPointer<SetInteractionBoxDelegate>(boxFn);

        Log(2, "GlassEngine.Core InteractionBoxBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Publica la interacción con huella de caja que leerán los grafos
    /// este frame (centro + forma en el canal global GraphGlobals).
    /// Sin puente conectado no hace nada.
    /// </summary>
    public static void SetInteractionBox(float x, float y, float z, float halfX, float halfZ, float yaw)
    {
        _setInteractionBox?.Invoke(x, y, z, halfX, halfZ, yaw);
    }

    // -----------------------------------------------------------------------
    // Puente de los globales con nombre (R6-A, Shader.SetGlobal*)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, como el de animación: los Init anteriores
    // ya fijaron sus punteros posicionales y no se tocan. Si el motor no
    // encuentra InitGlobalValuesBridge (un binario anterior a este
    // bloque), los delegados quedan nulos y todas las operaciones de este
    // puente devuelven el error controlado de la casa (-4).

    private static SetGlobalFloatDelegate? _setGlobalFloat;
    private static SetGlobalVectorDelegate? _setGlobalVector;
    private static SetGlobalColorDelegate? _setGlobalColor;
    private static ClearGlobalDelegate? _clearGlobal;

    /// <summary>True cuando Rust conectó el puente de globales.</summary>
    public static bool GlobalValuesAvailable => _setGlobalFloat is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitGlobalValuesBridge")]
    public static void InitGlobalValuesBridge(IntPtr setFloatFn, IntPtr setVectorFn, IntPtr setColorFn, IntPtr clearFn)
    {
        if (setFloatFn != IntPtr.Zero)
            _setGlobalFloat = Marshal.GetDelegateForFunctionPointer<SetGlobalFloatDelegate>(setFloatFn);
        if (setVectorFn != IntPtr.Zero)
            _setGlobalVector = Marshal.GetDelegateForFunctionPointer<SetGlobalVectorDelegate>(setVectorFn);
        if (setColorFn != IntPtr.Zero)
            _setGlobalColor = Marshal.GetDelegateForFunctionPointer<SetGlobalColorDelegate>(setColorFn);
        if (clearFn != IntPtr.Zero)
            _clearGlobal = Marshal.GetDelegateForFunctionPointer<ClearGlobalDelegate>(clearFn);

        Log(2, "GlassEngine.Core GlobalValuesBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Publica un global float con nombre. Códigos: 0 = ok, -2 = nombre
    /// nulo, -4 = puente no conectado; 1..5 = error del registro Rust
    /// (reservado, nombre inválido, no finito, colisión de ranura,
    /// referencia de textura inválida).
    /// </summary>
    public static int SetGlobalFloat(string name, float value)
    {
        if (_setGlobalFloat is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _setGlobalFloat(utf8, value);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Publica un global Vector3 con nombre. Mismos códigos que
    /// <see cref="SetGlobalFloat"/>.
    /// </summary>
    public static int SetGlobalVector(string name, float x, float y, float z)
    {
        if (_setGlobalVector is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _setGlobalVector(utf8, x, y, z);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Publica un global Color RGBA con nombre. Mismos códigos que
    /// <see cref="SetGlobalFloat"/>.
    /// </summary>
    public static int SetGlobalColor(string name, float r, float g, float b, float a)
    {
        if (_setGlobalColor is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _setGlobalColor(utf8, r, g, b, a);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Devuelve el global con nombre a cero y libera su ranura. Mismos
    /// códigos que <see cref="SetGlobalFloat"/>.
    /// </summary>
    public static int ClearGlobal(string name)
    {
        if (_clearGlobal is null) return -4;
        if (name is null) return -2;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _clearGlobal(utf8);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de texturas globales (R6-A2, Shader.SetGlobalTexture)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado: InitGlobalValuesBridge conserva sus 4 punteros.
    // ClearGlobal (puente anterior) ya libera la textura en el registro Rust.

    private static SetGlobalTextureDelegate? _setGlobalTexture;

    /// <summary>True cuando Rust conectó el puente de texturas globales.</summary>
    public static bool GlobalTexturesAvailable => _setGlobalTexture is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitGlobalTexturesBridge")]
    public static void InitGlobalTexturesBridge(IntPtr setTextureFn)
    {
        if (setTextureFn != IntPtr.Zero)
            _setGlobalTexture = Marshal.GetDelegateForFunctionPointer<SetGlobalTextureDelegate>(setTextureFn);

        Log(2, "GlassEngine.Core GlobalTexturesBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Publica una textura global: <paramref name="model"/> es el nombre del
    /// modelo GLB y <paramref name="image"/> el índice de imagen. Mismos
    /// códigos que <see cref="SetGlobalFloat"/>; modelo nulo o índice
    /// negativo los valida Rust (5).
    /// </summary>
    public static int SetGlobalTexture(string name, string model, int image)
    {
        if (_setGlobalTexture is null) return -4;
        if (name is null) return -2;
        IntPtr utf8Name = Marshal.StringToCoTaskMemUTF8(name);
        IntPtr utf8Model = IntPtr.Zero;
        try
        {
            if (model is not null) utf8Model = Marshal.StringToCoTaskMemUTF8(model);
            return _setGlobalTexture(utf8Name, utf8Model, image);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8Model); // IntPtr.Zero es no-op
            Marshal.FreeCoTaskMem(utf8Name);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de instanciación real (GameObject.Spawn / EntityPool)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO y separado, como el de animación: los Init anteriores
    // ya fijaron sus punteros posicionales y no se tocan. Si el motor no
    // encuentra InitSpawnBridge (un binario anterior a este bloque), los
    // delegados quedan nulos y todas las operaciones de este puente
    // devuelven el error controlado de la casa (0 / false / -1).

    private static EntitySpawnDelegate? _entitySpawn;
    private static EntityDestroyDelegate? _entityDestroy;
    private static EntitySetActiveDelegate? _entitySetActive;
    private static EntityCountDelegate? _entityCount;
    private static EntityPhysicsCountsDelegate? _entityPhysicsCounts;

    /// <summary>
    /// True cuando Rust conectó el puente de instanciación COMPLETO:
    /// los cinco delegados, no solo el de spawn (una conexión parcial
    /// dejaría Spawn funcionando y Destroy mintiendo en silencio).
    /// </summary>
    public static bool SpawnAvailable =>
        _entitySpawn is not null && _entityDestroy is not null && _entitySetActive is not null
        && _entityCount is not null && _entityPhysicsCounts is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitSpawnBridge")]
    public static void InitSpawnBridge(
        IntPtr spawnFn, IntPtr destroyFn, IntPtr setActiveFn, IntPtr countFn, IntPtr physicsCountsFn)
    {
        if (spawnFn != IntPtr.Zero)
            _entitySpawn = Marshal.GetDelegateForFunctionPointer<EntitySpawnDelegate>(spawnFn);
        if (destroyFn != IntPtr.Zero)
            _entityDestroy = Marshal.GetDelegateForFunctionPointer<EntityDestroyDelegate>(destroyFn);
        if (setActiveFn != IntPtr.Zero)
            _entitySetActive = Marshal.GetDelegateForFunctionPointer<EntitySetActiveDelegate>(setActiveFn);
        if (countFn != IntPtr.Zero)
            _entityCount = Marshal.GetDelegateForFunctionPointer<EntityCountDelegate>(countFn);
        if (physicsCountsFn != IntPtr.Zero)
            _entityPhysicsCounts = Marshal.GetDelegateForFunctionPointer<EntityPhysicsCountsDelegate>(physicsCountsFn);

        Log(2, "GlassEngine.Core SpawnBridge inicializado exitosamente desde Rust.");
    }

    // -----------------------------------------------------------------------
    // Puente de instanciación de Prefabs (GameObject.InstantiatePrefab)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO e independiente del de Spawn: si Rust es un binario
    // anterior a este bloque y no expone InitPrefabBridge, el delegado
    // queda nulo y InstantiatePrefab devuelve 0 con log, como el resto
    // del puente de instanciación ante un motor viejo.

    private static InstantiatePrefabNative? _instantiatePrefab;

    /// <summary>
    /// True cuando Rust conectó el puente de instanciación de prefabs.
    /// </summary>
    public static bool PrefabBridgeAvailable => _instantiatePrefab is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitPrefabBridge")]
    public static void InitPrefabBridge(IntPtr instantiatePrefabFn)
    {
        if (instantiatePrefabFn != IntPtr.Zero)
            _instantiatePrefab = Marshal.GetDelegateForFunctionPointer<InstantiatePrefabNative>(instantiatePrefabFn);

        Log(2, "GlassEngine.Core PrefabBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Instancia un Prefab (`.prefab.json`) en la escena viva, por
    /// nombre ("Gold_Coin" -> assets/prefabs/Gold_Coin.prefab.json) o
    /// por ruta explícita (contiene '/' o termina en .prefab.json; se
    /// usa tal cual). Devuelve el id de la entidad raíz creada, o 0 si
    /// el puente no está disponible o el motor rechazó la
    /// instanciación (ver el log).
    /// </summary>
    public static ulong InstantiatePrefab(string nameOrPath, Vector3 position)
    {
        if (_instantiatePrefab is null)
        {
            Log(4, "[InstantiatePrefab] Puente de prefabs no inicializado (falta InitPrefabBridge).");
            return 0;
        }
        IntPtr pathPtr = Marshal.StringToCoTaskMemUTF8(nameOrPath);
        try
        {
            return _instantiatePrefab(pathPtr, position.X, position.Y, position.Z);
        }
        finally
        {
            Marshal.FreeCoTaskMem(pathPtr);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de clonación de entidades (Object.Instantiate, PS-3)
    // -----------------------------------------------------------------------
    //
    // Export NUEVO e independiente, como el de Prefabs: si Rust es un
    // binario anterior a PS-3 y no expone InitCloneBridge, el delegado
    // queda nulo y CloneEntity devuelve 0 con log.

    private static EntityCloneDelegate? _entityClone;

    /// <summary>True cuando Rust conectó el puente de clonación de entidades.</summary>
    public static bool CloneBridgeAvailable => _entityClone is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitCloneBridge")]
    public static void InitCloneBridge(IntPtr cloneFn)
    {
        if (cloneFn != IntPtr.Zero)
            _entityClone = Marshal.GetDelegateForFunctionPointer<EntityCloneDelegate>(cloneFn);

        Log(2, "GlassEngine.Core CloneBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Duplica una entidad viva con todo su subárbol (la raíz copia
    /// nace como hermana de la original, con sus cuerpos físicos
    /// creados y los scripts de las copias encolados para la
    /// reconciliación del frame). Devuelve el id de la entidad raíz
    /// copia, o 0 si el puente no está o la entidad no existe.
    /// </summary>
    public static ulong CloneEntity(ulong entityId)
    {
        if (_entityClone is null)
        {
            Log(4, "[CloneEntity] Puente de clonación no inicializado (falta InitCloneBridge).");
            return 0;
        }
        return _entityClone(entityId);
    }


    /// <summary>
    /// Crea una entidad REAL en la escena viva: malla por nombre
    /// ("cube", "sphere", "capsule", "cylinder", "plane" o un modelo
    /// importado), transformada local (relativa a
    /// <paramref name="parentId"/>; 0 = raíz), física cuya forma se
    /// infiere de la malla como en las escenas autoradas, y clase de
    /// script opcional (su instancia nace antes del siguiente Update).
    /// Devuelve el id de la entidad, o 0 si el puente no está o el
    /// motor rechazó el spawn (ver el log). La transformada es la LOCAL
    /// de la entidad, como el Transform de Unity.
    /// </summary>
    public static ulong SpawnEntity(
        string? name, string? model, string? scriptClass, ulong parentId,
        Vector3 position, Quaternion rotation, Vector3 scale,
        SpawnPhysicsKind physics, Vector3? color)
    {
        if (_entitySpawn is null) return 0;
        IntPtr namePtr = name is null ? IntPtr.Zero : Marshal.StringToCoTaskMemUTF8(name);
        IntPtr modelPtr = model is null ? IntPtr.Zero : Marshal.StringToCoTaskMemUTF8(model);
        IntPtr scriptPtr = scriptClass is null ? IntPtr.Zero : Marshal.StringToCoTaskMemUTF8(scriptClass);
        try
        {
            var spec = new SpawnSpecData
            {
                Name = namePtr,
                Model = modelPtr,
                Script = scriptPtr,
                ParentId = parentId,
                Position = position,
                Rotation = rotation,
                Scale = scale,
                Color = color ?? Vector3.Zero,
                Physics = (int)physics,
                HasColor = (byte)(color.HasValue ? 1 : 0),
            };
            return _entitySpawn(ref spec);
        }
        finally
        {
            if (namePtr != IntPtr.Zero) Marshal.FreeCoTaskMem(namePtr);
            if (modelPtr != IntPtr.Zero) Marshal.FreeCoTaskMem(modelPtr);
            if (scriptPtr != IntPtr.Zero) Marshal.FreeCoTaskMem(scriptPtr);
        }
    }

    /// <summary>
    /// Destruye una entidad Y TODO SU SUBÁRBOL (hijos y descendientes,
    /// como el Destroy de Unity en tiempo de juego): salen de la escena
    /// y sus cuerpos y colliders salen del mundo físico en la misma
    /// llamada; las instancias de
    /// script que tuviera reciben su OnDestroy en este frame (en la
    /// reconciliación del motor, nunca dentro de esta llamada).
    /// Devuelve true si la entidad existía.
    /// </summary>
    public static bool DestroyEntity(ulong entityId)
    {
        if (_entityDestroy is null) return false;
        return _entityDestroy(entityId) == 0;
    }

    /// <summary>
    /// Activa o desactiva una entidad. La inactiva no se dibuja y su
    /// cuerpo sale del mundo físico; al reactivarla, el cuerpo se
    /// recrea desde su PhysicsData y la forma inferida de su malla.
    /// Es la operación de préstamo de los pools. Devuelve true si la
    /// entidad existe.
    /// </summary>
    public static bool SetEntityActive(ulong entityId, bool active)
    {
        if (_entitySetActive is null) return false;
        return _entitySetActive(entityId, (byte)(active ? 1 : 0)) == 0;
    }

    // -----------------------------------------------------------------------
    // Puente de niebla en vivo (RuntimeBridge.SetFog)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitFogBridge): si el motor es un
    // binario anterior a este bloque, el delegado queda nulo y SetFog
    // devuelve false, como el resto de puentes ante un motor viejo.

    private static SceneSetFogDelegate? _sceneSetFog;

    /// <summary>True cuando Rust conectó el puente de niebla.</summary>
    public static bool FogBridgeAvailable => _sceneSetFog is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitFogBridge")]
    public static void InitFogBridge(IntPtr fogFn)
    {
        if (fogFn != IntPtr.Zero)
            _sceneSetFog = Marshal.GetDelegateForFunctionPointer<SceneSetFogDelegate>(fogFn);

        Log(2, "GlassEngine.Core FogBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Fija la niebla de la escena en vivo: color RGB lineal y
    /// distancias de inicio (near) y niebla total (far), en metros.
    /// Pensado para sistemas de clima. Devuelve true si la escena
    /// tenía una entidad con niebla que actualizar.
    /// </summary>
    public static bool SetFog(float r, float g, float b, float near, float far)
    {
        if (_sceneSetFog is null) return false;
        return _sceneSetFog(r, g, b, near, far) == 0;
    }

    // -----------------------------------------------------------------------
    // Puente de DontDestroyOnLoad (Object.DontDestroyOnLoad)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitDontDestroyOnLoadBridge): si el
    // motor es un binario anterior a este bloque, el delegado queda nulo
    // y DontDestroyOnLoad devuelve false, como el resto de puentes ante
    // un motor viejo.

    private static EntityDontDestroyOnLoadDelegate? _entityDontDestroyOnLoad;

    /// <summary>True cuando Rust conectó el puente de DontDestroyOnLoad.</summary>
    public static bool DontDestroyOnLoadBridgeAvailable => _entityDontDestroyOnLoad is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitDontDestroyOnLoadBridge")]
    public static void InitDontDestroyOnLoadBridge(IntPtr dontDestroyFn)
    {
        if (dontDestroyFn != IntPtr.Zero)
            _entityDontDestroyOnLoad = Marshal.GetDelegateForFunctionPointer<EntityDontDestroyOnLoadDelegate>(dontDestroyFn);

        Log(2, "GlassEngine.Core DontDestroyOnLoadBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Marca una entidad con DontDestroyOnLoad de Unity: el cambio de
    /// escena no la destruye a ella ni a sus descendientes (siguen vivos
    /// y funcionando en la escena nueva, con sus ids intactos).
    /// Devuelve true si la entidad existe.
    /// </summary>
    public static bool DontDestroyOnLoad(ulong entityId)
    {
        if (_entityDontDestroyOnLoad is null) return false;
        return _entityDontDestroyOnLoad(entityId) == 0;
    }

    // -----------------------------------------------------------------------
    // Puente de CONSULTA DontDestroyOnLoad (Object.IsDontDestroyOnLoad)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitDontDestroyOnLoadQueryBridge),
    // separado del de marcado como manda la regla de la casa: si el
    // motor es un binario anterior a este bloque, el delegado queda
    // nulo e IsDontDestroyOnLoad devuelve false (fallback declarado:
    // sin consulta no se inventa supervivencia).

    private static EntityIsDontDestroyOnLoadDelegate? _entityIsDontDestroyOnLoad;

    /// <summary>True cuando Rust conectó el puente de consulta DDOL.</summary>
    public static bool DontDestroyOnLoadQueryBridgeAvailable =>
        _entityIsDontDestroyOnLoad is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitDontDestroyOnLoadQueryBridge")]
    public static void InitDontDestroyOnLoadQueryBridge(IntPtr isDontDestroyFn)
    {
        _entityIsDontDestroyOnLoad = isDontDestroyFn != IntPtr.Zero
            ? Marshal.GetDelegateForFunctionPointer<EntityIsDontDestroyOnLoadDelegate>(isDontDestroyFn)
            : null;

        Log(2, "GlassEngine.Core DontDestroyOnLoadQueryBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Consulta DontDestroyOnLoad de una entidad: true si ella o un
    /// ancestro lleva la marca (el subárbol de la raíz marcada
    /// sobrevive entero al cambio de escena, como en Unity). False
    /// si existe sin marca, si no existe o si el puente de consulta
    /// no está conectado (fallback declarado).
    /// </summary>
    public static bool IsDontDestroyOnLoad(ulong entityId)
    {
        if (_entityIsDontDestroyOnLoad is null) return false;
        return _entityIsDontDestroyOnLoad(entityId) == 1;
    }

    // -----------------------------------------------------------------------
    // Puente de entidad vacía (paquete 4: new GameObject())
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitCreateEmptyEntityBridge): si el
    // motor es un binario anterior a este bloque, el delegado queda nulo
    // y `new GameObject()` queda sin entidad nativa (EntityId 0, el
    // comportamiento anterior), como el resto de puentes ante un motor
    // viejo.

    private static CreateEmptyEntityDelegate? _createEmptyEntity;

    /// <summary>True cuando Rust conectó el puente de entidad vacía.</summary>
    public static bool CreateEmptyEntityBridgeAvailable => _createEmptyEntity is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitCreateEmptyEntityBridge")]
    public static void InitCreateEmptyEntityBridge(IntPtr createEmptyFn)
    {
        if (createEmptyFn != IntPtr.Zero)
            _createEmptyEntity = Marshal.GetDelegateForFunctionPointer<CreateEmptyEntityDelegate>(createEmptyFn);

        Log(2, "GlassEngine.Core CreateEmptyEntityBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Crea una entidad VACÍA en la escena viva (paquete 4): como el
    /// `new GameObject()` de Unity — solo Transform, sin malla, sin
    /// física y sin script. Devuelve el id de la entidad creada, o 0
    /// si el puente no está o el motor la rechazó (ver el log).
    /// </summary>
    public static ulong CreateEmptyEntity(string name)
    {
        if (_createEmptyEntity is null) return 0;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name ?? string.Empty);
        try
        {
            int byteCount = System.Text.Encoding.UTF8.GetByteCount(name ?? string.Empty);
            return _createEmptyEntity(utf8, (UIntPtr)byteCount);
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de ScriptableObject (paquete 2)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitScriptableObjectBridge): si el
    // motor es un binario anterior a este bloque, el delegado queda nulo
    // y los campos ScriptableObject quedan en null.
    private static ScriptableObjectJsonDelegate? _scriptableObjectJson;

    /// <summary>True cuando Rust conectó el puente de ScriptableObject.</summary>
    public static bool ScriptableObjectBridgeAvailable => _scriptableObjectJson is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitScriptableObjectBridge")]
    public static void InitScriptableObjectBridge(IntPtr scriptableObjectJsonFn)
    {
        if (scriptableObjectJsonFn != IntPtr.Zero)
            _scriptableObjectJson = Marshal.GetDelegateForFunctionPointer<ScriptableObjectJsonDelegate>(scriptableObjectJsonFn);
        Log(2, "GlassEngine.Core ScriptableObjectBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// JSON del `.so.json` del ScriptableObject con este guid, o null si el
    /// guid no está en el índice (`assets/.glass/guids.json`) o el archivo
    /// no se puede leer.
    /// </summary>
    public static string? ScriptableObjectJson(string guid)
    {
        if (_scriptableObjectJson is null) return null;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(guid);
        try
        {
            int byteCount = System.Text.Encoding.UTF8.GetByteCount(guid);
            return ReadNativeString((buf, cap) => _scriptableObjectJson(utf8, (UIntPtr)byteCount, buf, cap));
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    // -----------------------------------------------------------------------
    // Puente de FOV de cámara (RuntimeBridge.SetCameraFov, Fase 10)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitCameraFovBridge): si el motor
    // es un binario anterior a este bloque, el delegado queda nulo y
    // SetCameraFov devuelve false.

    private static SceneSetCameraFovDelegate? _sceneSetCameraFov;

    /// <summary>True cuando Rust conectó el puente de FOV.</summary>
    public static bool CameraFovBridgeAvailable => _sceneSetCameraFov is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitCameraFovBridge")]
    public static void InitCameraFovBridge(IntPtr fovFn)
    {
        if (fovFn != IntPtr.Zero)
            _sceneSetCameraFov = Marshal.GetDelegateForFunctionPointer<SceneSetCameraFovDelegate>(fovFn);

        Log(2, "GlassEngine.Core CameraFovBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Fija el FOV (grados) de la cámara principal en vivo. Pensado
    /// para miras con zoom. Devuelve true si había cámara principal.
    /// </summary>
    public static bool SetCameraFov(float fov)
    {
        if (_sceneSetCameraFov is null) return false;
        return _sceneSetCameraFov(fov) == 0;
    }

    // -----------------------------------------------------------------------
    // Puente de consultas de escena (paquete LookAt/Camera.main)
    // -----------------------------------------------------------------------
    // Export NUEVO e independiente (InitSceneQueryBridge): Rust entrega
    // UN puntero a su tabla SceneQueryCallbacks (4 punteros a función en
    // el mismo orden que aquí). Sin el puente (binario anterior), las
    // consultas devuelven 0/vacío y las búsquedas de la fachada se
    // quedan con los wrappers ya creados.

    [StructLayout(LayoutKind.Sequential)]
    private struct SceneQueryCallbacks
    {
        public IntPtr FindEntityByName;
        public IntPtr FindEntitiesByTag;
        public IntPtr FindCameraEntity;
        public IntPtr GetEntityTag;
        // Frente núcleo: capa y orden entre hermanos (al final de
        // la tabla, mismo orden que en Rust).
        public IntPtr GetEntityLayer;
        public IntPtr SetEntityLayer;
        public IntPtr SetSiblingIndex;
        public IntPtr HasRectTransform;
        public IntPtr HasComponent;
        public IntPtr EntityScriptClasses;
        public IntPtr EntityScriptData;
        // CanvasGroup (al final, mismo orden que en Rust).
        public IntPtr CanvasGroupGet;
        public IntPtr CanvasGroupSet;
        public IntPtr CursorSet;
        // Filtros de audio serializados (.151, al final, mismo
        // orden que en Rust).
        public IntPtr AudioFiltersJson;
        // activeSelf autorado (.153, al final, mismo orden que Rust).
        public IntPtr GetEntityActive;
    }

    private delegate ulong SceneFindEntityByNameDelegate(IntPtr ptr, UIntPtr len);
    private delegate UIntPtr SceneFindEntitiesByTagDelegate(IntPtr ptr, UIntPtr len, ulong[]? ids, UIntPtr cap);
    private delegate ulong SceneFindCameraEntityDelegate(uint index);
    private delegate int SceneGetEntityTagDelegate(ulong entityId, IntPtr buffer, UIntPtr cap);
    private delegate int SceneGetEntityLayerDelegate(ulong entityId, IntPtr buffer, UIntPtr cap);
    private delegate int SceneSetEntityLayerDelegate(ulong entityId, IntPtr layerUtf8);
    private delegate int SceneSetSiblingIndexDelegate(ulong entityId, int index);
    private delegate int SceneHasRectTransformDelegate(ulong entityId);
    private delegate int SceneHasComponentDelegate(ulong entityId, IntPtr nombreUtf8);
    private delegate int SceneEntityScriptClassesDelegate(ulong entityId, IntPtr buffer, UIntPtr cap);
    private delegate int SceneEntityScriptDataDelegate(ulong entityId, IntPtr claseUtf8, IntPtr buffer, UIntPtr cap);
    private delegate int SceneCanvasGroupGetDelegate(ulong entityId, out float alpha, out int banderas);
    private delegate int SceneCanvasGroupSetDelegate(ulong entityId, float alpha, int banderas);
    private delegate void SceneCursorSetDelegate(int modo, int visible);
    private delegate int SceneAudioFiltersJsonDelegate(ulong entityId, IntPtr buffer, UIntPtr cap);
    private delegate int SceneGetEntityActiveDelegate(ulong entityId);

    private static SceneFindEntityByNameDelegate? _sceneFindEntityByName;
    private static SceneFindEntitiesByTagDelegate? _sceneFindEntitiesByTag;
    private static SceneFindCameraEntityDelegate? _sceneFindCameraEntity;
    private static SceneGetEntityTagDelegate? _sceneGetEntityTag;
    private static SceneGetEntityLayerDelegate? _sceneGetEntityLayer;
    private static SceneSetEntityLayerDelegate? _sceneSetEntityLayer;
    private static SceneSetSiblingIndexDelegate? _sceneSetSiblingIndex;
    private static SceneHasRectTransformDelegate? _sceneHasRectTransform;
    private static SceneHasComponentDelegate? _sceneHasComponent;
    private static SceneEntityScriptClassesDelegate? _sceneEntityScriptClasses;
    private static SceneEntityScriptDataDelegate? _sceneEntityScriptData;
    private static SceneCanvasGroupGetDelegate? _sceneCanvasGroupGet;
    private static SceneCanvasGroupSetDelegate? _sceneCanvasGroupSet;
    private static SceneCursorSetDelegate? _sceneCursorSet;
    private static SceneAudioFiltersJsonDelegate? _sceneAudioFiltersJson;
    private static SceneGetEntityActiveDelegate? _sceneGetEntityActive;

    /// <summary>True cuando Rust conectó el puente de consultas.</summary>
    public static bool SceneQueryBridgeAvailable => _sceneFindEntityByName is not null;

    [UnmanagedCallersOnly(EntryPoint = "InitSceneQueryBridge")]
    public static unsafe void InitSceneQueryBridge(IntPtr callbacksPtr)
    {
        if (callbacksPtr == IntPtr.Zero)
            return;
        HandshakeTabla<SceneQueryCallbacks>("SceneQuery", callbacksPtr);
        var cb = *(SceneQueryCallbacks*)callbacksPtr;
        if (cb.FindEntityByName != IntPtr.Zero)
            _sceneFindEntityByName = Marshal.GetDelegateForFunctionPointer<SceneFindEntityByNameDelegate>(cb.FindEntityByName);
        if (cb.FindEntitiesByTag != IntPtr.Zero)
            _sceneFindEntitiesByTag = Marshal.GetDelegateForFunctionPointer<SceneFindEntitiesByTagDelegate>(cb.FindEntitiesByTag);
        if (cb.FindCameraEntity != IntPtr.Zero)
            _sceneFindCameraEntity = Marshal.GetDelegateForFunctionPointer<SceneFindCameraEntityDelegate>(cb.FindCameraEntity);
        if (cb.GetEntityTag != IntPtr.Zero)
            _sceneGetEntityTag = Marshal.GetDelegateForFunctionPointer<SceneGetEntityTagDelegate>(cb.GetEntityTag);
        if (cb.GetEntityLayer != IntPtr.Zero)
            _sceneGetEntityLayer = Marshal.GetDelegateForFunctionPointer<SceneGetEntityLayerDelegate>(cb.GetEntityLayer);
        if (cb.SetEntityLayer != IntPtr.Zero)
            _sceneSetEntityLayer = Marshal.GetDelegateForFunctionPointer<SceneSetEntityLayerDelegate>(cb.SetEntityLayer);
        if (cb.SetSiblingIndex != IntPtr.Zero)
            _sceneSetSiblingIndex = Marshal.GetDelegateForFunctionPointer<SceneSetSiblingIndexDelegate>(cb.SetSiblingIndex);
        if (cb.HasRectTransform != IntPtr.Zero)
            _sceneHasRectTransform = Marshal.GetDelegateForFunctionPointer<SceneHasRectTransformDelegate>(cb.HasRectTransform);
        if (cb.HasComponent != IntPtr.Zero)
            _sceneHasComponent = Marshal.GetDelegateForFunctionPointer<SceneHasComponentDelegate>(cb.HasComponent);
        if (cb.EntityScriptClasses != IntPtr.Zero)
            _sceneEntityScriptClasses = Marshal.GetDelegateForFunctionPointer<SceneEntityScriptClassesDelegate>(cb.EntityScriptClasses);
        if (cb.EntityScriptData != IntPtr.Zero)
            _sceneEntityScriptData = Marshal.GetDelegateForFunctionPointer<SceneEntityScriptDataDelegate>(cb.EntityScriptData);
        if (cb.CanvasGroupGet != IntPtr.Zero)
            _sceneCanvasGroupGet = Marshal.GetDelegateForFunctionPointer<SceneCanvasGroupGetDelegate>(cb.CanvasGroupGet);
        if (cb.CanvasGroupSet != IntPtr.Zero)
            _sceneCanvasGroupSet = Marshal.GetDelegateForFunctionPointer<SceneCanvasGroupSetDelegate>(cb.CanvasGroupSet);
        if (cb.CursorSet != IntPtr.Zero)
            _sceneCursorSet = Marshal.GetDelegateForFunctionPointer<SceneCursorSetDelegate>(cb.CursorSet);
        if (cb.AudioFiltersJson != IntPtr.Zero)
            _sceneAudioFiltersJson = Marshal.GetDelegateForFunctionPointer<SceneAudioFiltersJsonDelegate>(cb.AudioFiltersJson);
        if (cb.GetEntityActive != IntPtr.Zero)
            _sceneGetEntityActive = Marshal.GetDelegateForFunctionPointer<SceneGetEntityActiveDelegate>(cb.GetEntityActive);

        Log(2, "GlassEngine.Core SceneQueryBridge inicializado exitosamente desde Rust.");
    }

    /// <summary>
    /// Id de la primera entidad ACTIVA con ese nombre exacto (orden de
    /// escena); 0 si no hay ninguna o no hay puente.
    /// </summary>
    public static ulong FindEntityByName(string name)
    {
        if (_sceneFindEntityByName is null || name is null) return 0;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(name);
        try
        {
            return _sceneFindEntityByName(utf8, (UIntPtr)System.Text.Encoding.UTF8.GetByteCount(name));
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Ids de TODAS las entidades activas con ese tag exacto, en orden
    /// de escena; array vacío si no hay ninguna o no hay puente.
    /// </summary>
    public static ulong[] FindEntitiesByTag(string tag)
    {
        if (_sceneFindEntitiesByTag is null || tag is null) return System.Array.Empty<ulong>();
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(tag);
        try
        {
            var len = (UIntPtr)System.Text.Encoding.UTF8.GetByteCount(tag);
            UIntPtr total = _sceneFindEntitiesByTag(utf8, len, null, UIntPtr.Zero);
            if (total == UIntPtr.Zero) return System.Array.Empty<ulong>();
            var ids = new ulong[(int)total];
            _sceneFindEntitiesByTag(utf8, len, ids, (UIntPtr)ids.Length);
            return ids;
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>
    /// Id de la entidad de cámara activa número `index` en orden de
    /// escena; 0 si no hay tantas o no hay puente.
    /// </summary>
    public static ulong FindCameraEntity(uint index)
    {
        if (_sceneFindCameraEntity is null) return 0;
        return _sceneFindCameraEntity(index);
    }

    /// <summary>El tag de una entidad; null si no existe o no hay puente.</summary>
    public static string? GetEntityTag(ulong entityId)
    {
        if (_sceneGetEntityTag is null) return null;
        return ReadNativeString((buf, cap) => _sceneGetEntityTag(entityId, buf, cap));
    }

    /// <summary>activeSelf autorado; null si no existe o no hay puente.</summary>
    public static bool? GetEntityActive(ulong entityId)
    {
        if (_sceneGetEntityActive is null) return null;
        int r = _sceneGetEntityActive(entityId);
        return r < 0 ? null : r != 0;
    }

    /// <summary>True si la entidad tiene RectTransform (objeto de UI).</summary>
    public static bool HasRectTransform(ulong entityId)
        => _sceneHasRectTransform is not null && _sceneHasRectTransform(entityId) != 0;

    /// <summary>True si la entidad declara el componente nativo indicado.</summary>
    public static bool HasComponent(ulong entityId, string nombre)
    {
        if (_sceneHasComponent is null || nombre is null) return false;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(nombre);
        try { return _sceneHasComponent(entityId, utf8) != 0; }
        finally { Marshal.FreeCoTaskMem(utf8); }
    }

    /// <summary>CanvasGroup serializado: alpha y banderas (bit0 interactable, bit1 blocksRaycasts, bit2 ignoreParentGroups). False sin grupo o sin puente.</summary>
    public static bool CanvasGroupGet(ulong entityId, out float alpha, out int banderas)
    {
        alpha = 1f; banderas = 3;
        return _sceneCanvasGroupGet is not null
            && _sceneCanvasGroupGet(entityId, out alpha, out banderas) != 0;
    }

    /// <summary>Escribe el CanvasGroup nativo; el pintor compone el alfa desde ese dato.</summary>
    public static bool CanvasGroupSet(ulong entityId, float alpha, int banderas)
        => _sceneCanvasGroupSet is not null && _sceneCanvasGroupSet(entityId, alpha, banderas) != 0;

    /// <summary>Cursor.lockState/visible: la app aplica grab y visibilidad a la ventana.</summary>
    public static void CursorSet(int modo, bool visible)
        => _sceneCursorSet?.Invoke(modo, visible ? 1 : 0);

    /// <summary>JSON de filtros de audio serializados de la entidad (.151); null sin filtros o sin puente.</summary>
    public static string? AudioFiltersJson(ulong entityId)
    {
        if (_sceneAudioFiltersJson is null) return null;
        string? json = ReadNativeString((buf, cap) => _sceneAudioFiltersJson(entityId, buf, cap));
        return string.IsNullOrEmpty(json) ? null : json;
    }

    /// <summary>Clases de script declaradas por la entidad (JSON del puente).</summary>
    public static string[] EntityScriptClasses(ulong entityId)
    {
        if (_sceneEntityScriptClasses is null) return Array.Empty<string>();
        string? json = ReadNativeString((buf, cap) => _sceneEntityScriptClasses(entityId, buf, cap));
        if (string.IsNullOrEmpty(json)) return Array.Empty<string>();
        try
        {
            return System.Text.Json.JsonSerializer.Deserialize<string[]>(json)
                ?? Array.Empty<string>();
        }
        catch { return Array.Empty<string>(); }
    }

    /// <summary>Sobre JSON de datos serializados de un script de la entidad; null sin puente o sin sobre.</summary>
    public static string? EntityScriptData(ulong entityId, string clase)
    {
        if (_sceneEntityScriptData is null || clase is null) return null;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(clase);
        try
        {
            string? json = ReadNativeString((buf, cap) => _sceneEntityScriptData(entityId, utf8, buf, cap));
            return string.IsNullOrEmpty(json) ? null : json;
        }
        finally { Marshal.FreeCoTaskMem(utf8); }
    }

    /// <summary>
    /// Materializa ya la instancia de script de la entidad asignable a
    /// <paramref name="tipo"/> (clon recién creado cuya reconciliación
    /// aún no corrió): Unity devuelve el componente en el acto. La
    /// reconciliación posterior reutiliza la instancia (dedupe en
    /// CreateScriptInstance) y le aplica su sobre.
    /// </summary>
    internal static UnityEngine.Component? MaterializarScript(ulong entityId, Type tipo)
    {
        var todos = MaterializarScripts(entityId, tipo);
        return todos.Count > 0 ? todos[0] : null;
    }

    /// <summary>
    /// Como <see cref="MaterializarScript"/> pero todas las clases
    /// declaradas asignables a <paramref name="tipo"/>: el tipo pedido
    /// puede ser una base abstracta o una interfaz (p. ej.
    /// GetComponentsInChildren&lt;PreSpawnPopupTab&gt; sobre un clon
    /// recién instanciado, cuyas tabs aún no tienen huésped); Unity
    /// devuelve los componentes concretos en el acto.
    /// </summary>
    internal static System.Collections.Generic.List<UnityEngine.Component> MaterializarScripts(
        ulong entityId, Type tipo)
    {
        var resultado = new System.Collections.Generic.List<UnityEngine.Component>();
        // Guarda de teardown: en mitad de una destrucción no se
        // materializa nada (resucitaría scripts de la escena que
        // muere desde un OnDestroy ajeno).
        if (EnTeardown)
            return resultado;
        // Ocurrencias por clase en el orden declarado: si la
        // entidad declara la misma clase dos veces, son dos
        // instancias distintas (ocurrencia 0 y 1), como en Unity.
        // Declarado: esto depende de que EntityScriptClasses
        // preserve los duplicados; si el puente los deduplica,
        // aquí solo se ve la ocurrencia 0 y las demás nacen por
        // CreateScriptInstanceEx desde Rust.
        var ocurrencias = new System.Collections.Generic.Dictionary<string, uint>(
            System.StringComparer.Ordinal);
        foreach (string clase in EntityScriptClasses(entityId))
        {
            Type? resuelto = ResolveType(clase);
            // Contar por clase canónica: «Foo» y «Ns.Foo» en la
            // lista son la misma clase a efectos de ocurrencia.
            string claveOcurrencia = resuelto?.FullName ?? clase;
            ocurrencias.TryGetValue(claveOcurrencia, out uint ocurrencia);
            ocurrencias[claveOcurrencia] = ocurrencia + 1;
            if (resuelto is null || !tipo.IsAssignableFrom(resuelto))
                continue;
            int handle = CrearInstanciaScript(entityId, clase, ocurrencia, _generacionActual);
            if (handle < 0)
                continue;
            GlassEngine.Core.Hosting.MonoBehaviourHost? host;
            lock (_sync)
            {
                host = _instances.TryGetValue(handle, out GlassBehaviour? instancia)
                    ? instancia as GlassEngine.Core.Hosting.MonoBehaviourHost
                    : null;
            }
            if (host is null)
                continue;
            // Campos serializados ya puestos, como en Unity: sin el
            // sobre, el componente materializado nace con campos por
            // defecto y el código que lo recibe en el acto (p. ej.
            // Initialise de un popup recién instanciado) lo ve vacío.
            // Si el huésped ya despertó, ApplyScriptData devuelve -3
            // y no toca nada (la reconciliación ya lo aplicó).
            // Declarado: el puente EntityScriptData(entityId, clase)
            // no lleva ocurrencia, solo da el sobre de la ocurrencia
            // 0; aplicar ese mismo sobre a la 1+ le pondría campos
            // ajenos, así que solo la 0 lo pide aquí y las demás
            // reciben el suyo por ApplyScriptData(handle) de Rust
            // antes de su Awake diferido.
            if (ocurrencia == 0)
            {
                string? sobre = EntityScriptData(entityId, clase);
                if (sobre is not null)
                    host.ApplyScriptData(System.Text.Encoding.UTF8.GetBytes(sobre));
            }
            if (!resultado.Contains(host.Wrapped))
                resultado.Add(host.Wrapped);
        }
        return resultado;
    }

    /// <summary>
    /// El nombre de capa de una entidad (la escena guarda la capa
    /// como nombre); null si no existe o no hay puente.
    /// </summary>
    public static string? GetEntityLayer(ulong entityId)
    {
        if (_sceneGetEntityLayer is null) return null;
        return ReadNativeString((buf, cap) => _sceneGetEntityLayer(entityId, buf, cap));
    }

    /// <summary>Escribe el nombre de capa de una entidad; false sin puente o si no existe.</summary>
    public static bool SetEntityLayer(ulong entityId, string layer)
    {
        if (_sceneSetEntityLayer is null) return false;
        IntPtr utf8 = Marshal.StringToCoTaskMemUTF8(layer);
        try
        {
            return _sceneSetEntityLayer(entityId, utf8) == 0;
        }
        finally
        {
            Marshal.FreeCoTaskMem(utf8);
        }
    }

    /// <summary>Reordena la entidad entre sus hermanos; false sin puente o si no existe.</summary>
    public static bool SetSiblingIndex(ulong entityId, int index)
    {
        if (_sceneSetSiblingIndex is null) return false;
        return _sceneSetSiblingIndex(entityId, index) == 0;
    }

    /// <summary>Número de entidades de la escena viva, o -1 sin puente.</summary>
    public static int GetEntityCount()
    {
        if (_entityCount is null) return -1;
        return _entityCount();
    }

    /// <summary>
    /// Conteos (cuerpos, colliders) del mundo físico vivo, contados por
    /// el propio Rapier: la cifra con la que un generador verifica que
    /// tras borrar una sala todo volvió a la base. Devuelve false sin
    /// puente (las salidas quedan a 0).
    /// </summary>
    public static bool GetPhysicsCounts(out int bodies, out int colliders)
    {
        bodies = 0;
        colliders = 0;
        if (_entityPhysicsCounts is null) return false;
        return _entityPhysicsCounts(out bodies, out colliders) == 0;
    }

    public static ulong CreateRigidBody(ulong entityId, int bodyType, Vector3 position, Quaternion rotation)
    {
        if (_createRigidBody is null) return 0;
        return _createRigidBody(entityId, bodyType, position.X, position.Y, position.Z, rotation.X, rotation.Y, rotation.Z, rotation.W);
    }

    public static ulong AttachBoxCollider(ulong bodyHandle, Vector3 halfExtents, float restitution, float friction)
    {
        if (_attachBoxCollider is null) return 0;
        return _attachBoxCollider(bodyHandle, halfExtents.X, halfExtents.Y, halfExtents.Z, restitution, friction);
    }

    public static ulong AttachSphereCollider(ulong bodyHandle, float radius, float restitution, float friction)
    {
        if (_attachSphereCollider is null) return 0;
        return _attachSphereCollider(bodyHandle, radius, restitution, friction);
    }

    public static ulong AttachCapsuleCollider(ulong bodyHandle, float halfHeight, float radius, float restitution, float friction)
    {
        if (_attachCapsuleCollider is null) return 0;
        return _attachCapsuleCollider(bodyHandle, halfHeight, radius, restitution, friction);
    }

    public static ulong AttachCylinderCollider(ulong bodyHandle, float halfHeight, float radius, float restitution, float friction)
    {
        if (_attachCylinderCollider is null) return 0;
        return _attachCylinderCollider(bodyHandle, halfHeight, radius, restitution, friction);
    }

    public static bool ApplyImpulse(ulong bodyHandle, Vector3 impulse)
    {
        if (_applyImpulse is null) return false;
        return _applyImpulse(bodyHandle, impulse.X, impulse.Y, impulse.Z);
    }

    public static bool ApplyForce(ulong bodyHandle, Vector3 force)
    {
        if (_applyForce is null) return false;
        return _applyForce(bodyHandle, force.X, force.Y, force.Z);
    }

    public static bool GetPhysicsTransform(ulong bodyHandle, out Vector3 position, out Quaternion rotation)
    {
        if (_getPhysicsTransform is null)
        {
            position = Vector3.Zero;
            rotation = Quaternion.Identity;
            return false;
        }
        return _getPhysicsTransform(bodyHandle, out position, out rotation);
    }

    public static bool SetPhysicsTransform(ulong bodyHandle, Vector3 position, Quaternion rotation)
    {
        if (_setPhysicsTransform is null) return false;
        return _setPhysicsTransform(bodyHandle, position.X, position.Y, position.Z, rotation.X, rotation.Y, rotation.Z, rotation.W) != 0;
    }

    public static bool RemoveRigidBody(ulong bodyHandle)
    {
        if (_removeRigidBody is null) return false;
        return _removeRigidBody(bodyHandle);
    }

    public static bool GetLinearVelocity(ulong bodyHandle, out Vector3 velocity)
    {
        if (_getLinearVelocity is null)
        {
            velocity = Vector3.Zero;
            return false;
        }
        return _getLinearVelocity(bodyHandle, out velocity);
    }

    public static bool SetLinearVelocity(ulong bodyHandle, Vector3 velocity)
    {
        if (_setLinearVelocity is null) return false;
        return _setLinearVelocity(bodyHandle, velocity.X, velocity.Y, velocity.Z);
    }

    /// <summary>
    /// Raycast contra los colliders del mundo físico. Devuelve false sin
    /// impacto o si el host no enlazó el callback (degradación segura).
    /// </summary>
    public static bool CastRay(Vector3 origin, Vector3 direction, float maxDistance, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance)
    {
        hitEntityId = 0;
        hitPoint = Vector3.Zero;
        hitNormal = Vector3.Zero;
        hitDistance = 0f;
        if (_castRay is null) return false;
        bool ok = _castRay(
            origin.X, origin.Y, origin.Z,
            direction.X, direction.Y, direction.Z,
            maxDistance, excludeEntityId,
            out hitEntityId,
            out float px, out float py, out float pz,
            out float nx, out float ny, out float nz,
            out hitDistance);
        if (ok)
        {
            hitPoint = new Vector3(px, py, pz);
            hitNormal = new Vector3(nx, ny, nz);
        }
        return ok;
    }

    /// <summary>
    /// Raycast con máscara de capas (fachada F3, el `layerMask` de
    /// Unity): solo golpea colliders cuya capa esté en la máscara.
    /// Devuelve false sin impacto o sin callback enlazado (una
    /// fachada anterior a F3 no lo trae: en ese caso no hay filtro
    /// posible y se devuelve false, nunca un impacto sin filtrar).
    /// </summary>
    public static bool CastRayMasked(Vector3 origin, Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance, int flags = 0)
        => CastRayMasked(origin, direction, maxDistance, mask, excludeEntityId,
            out hitEntityId, out hitPoint, out hitNormal, out hitDistance, out _, out _, flags);

    public static bool CastRayMasked(Vector3 origin, Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance,
        out Vector3 barycentric, out int triangleIndex, int flags = 0)
    {
        hitEntityId = 0;
        hitPoint = Vector3.Zero;
        hitNormal = Vector3.Zero;
        hitDistance = 0f;
        barycentric = Vector3.Zero;
        triangleIndex = -1;
        if (_castRayMasked is null) return false;
        _baryReutilizable ??= new float[3];
        bool ok = _castRayMasked(
            origin.X, origin.Y, origin.Z,
            direction.X, direction.Y, direction.Z,
            maxDistance, mask, excludeEntityId,
            out hitEntityId,
            out float px, out float py, out float pz,
            out float nx, out float ny, out float nz,
            out hitDistance, _baryReutilizable, out triangleIndex, flags);
        if (ok)
        {
            hitPoint = new Vector3(px, py, pz);
            hitNormal = new Vector3(nx, ny, nz);
            barycentric = new Vector3(_baryReutilizable[0], _baryReutilizable[1], _baryReutilizable[2]);
        }
        return ok;
    }

    /// <summary>
    /// Barrido de esfera contra los colliders del mundo (auditoría
    /// C5). Devuelve false sin impacto o sin callback enlazado.
    /// </summary>
    public static bool CastSphere(Vector3 origin, float radius, Vector3 direction, float maxDistance, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance)
    {
        hitEntityId = 0;
        hitPoint = Vector3.Zero;
        hitNormal = Vector3.Zero;
        hitDistance = 0f;
        if (_castSphere is null) return false;
        bool ok = _castSphere(
            origin.X, origin.Y, origin.Z, radius,
            direction.X, direction.Y, direction.Z,
            maxDistance, excludeEntityId,
            out hitEntityId,
            out float px, out float py, out float pz,
            out float nx, out float ny, out float nz,
            out hitDistance);
        if (ok)
        {
            hitPoint = new Vector3(px, py, pz);
            hitNormal = new Vector3(nx, ny, nz);
        }
        return ok;
    }

    /// <summary>
    /// Handle del cuerpo físico de una entidad de la escena (Fase
    /// 9). Las operaciones de velocidad/impulso van por handle; sin
    /// esto un script no podía mover un cuerpo creado por la escena.
    /// 0 si la entidad no tiene cuerpo o el host no lo enlazó.
    /// </summary>
    public static ulong GetBodyHandle(ulong entityId)
    {
        if (_getBodyHandle is null) return 0;
        return _getBodyHandle(entityId);
    }

    public static bool CharacterCreate(ulong entityId, Vector3 position, float radius, float height, float skin, float stepOffset, float slopeLimitDeg, float snap)
    {
        if (_characterCreate is null) return false;
        return _characterCreate(entityId, position.X, position.Y, position.Z, radius, height, skin, stepOffset, slopeLimitDeg, snap);
    }

    public static bool SetMass(ulong handle, float value)
    {
        if (_setMass is null) return false;
        return _setMass(handle, value) != 0;
    }

    public static float GetMass(ulong handle)
    {
        if (_getMass is null) return -1f;
        return _getMass(handle);
    }

    public static bool SetLinearDamping(ulong handle, float value)
    {
        if (_setLinearDamping is null) return false;
        return _setLinearDamping(handle, value) != 0;
    }

    public static float GetLinearDamping(ulong handle)
    {
        if (_getLinearDamping is null) return -1f;
        return _getLinearDamping(handle);
    }

    public static bool SetAngularDamping(ulong handle, float value)
    {
        if (_setAngularDamping is null) return false;
        return _setAngularDamping(handle, value) != 0;
    }

    public static float GetAngularDamping(ulong handle)
    {
        if (_getAngularDamping is null) return -1f;
        return _getAngularDamping(handle);
    }

    public static bool SetSolverIterations(ulong handle, int value)
    {
        if (_setSolverIterations is null) return false;
        return _setSolverIterations(handle, value) != 0;
    }

    public static int GetSolverIterations(ulong handle)
    {
        if (_getSolverIterations is null) return -1;
        return _getSolverIterations(handle);
    }

    public static bool SetGravityScale(ulong handle, float value)
    {
        if (_setGravityScale is null) return false;
        return _setGravityScale(handle, value) != 0;
    }

    public static float GetGravityScale(ulong handle)
    {
        if (_getGravityScale is null) return -1f;
        return _getGravityScale(handle);
    }

    public static bool SetCcdEnabled(ulong handle, bool enabled)
    {
        if (_setCcdEnabled is null) return false;
        return _setCcdEnabled(handle, enabled ? 1 : 0) != 0;
    }

    public static int GetCcdEnabled(ulong handle)
    {
        if (_getCcdEnabled is null) return -1;
        return _getCcdEnabled(handle);
    }

    public static bool SetBodyType(ulong handle, int bodyType)
    {
        if (_setBodyType is null) return false;
        return _setBodyType(handle, bodyType) != 0;
    }

    public static bool MovePosition(ulong handle, Vector3 position)
    {
        if (_movePosition is null) return false;
        return _movePosition(handle, position.X, position.Y, position.Z) != 0;
    }

    public static bool CharacterMove(ulong entityId, Vector3 motion, float dt, out Vector3 applied, out bool grounded, out bool sliding)
    {
        if (_characterMove is null)
        {
            applied = Vector3.Zero;
            grounded = false;
            sliding = false;
            return false;
        }

        bool ok = _characterMove(entityId, motion.X, motion.Y, motion.Z, dt,
            out float appliedX, out float appliedY, out float appliedZ,
            out int groundedI32, out int slidingI32);

        applied = new Vector3(appliedX, appliedY, appliedZ);
        grounded = groundedI32 != 0;
        sliding = slidingI32 != 0;
        return ok;
    }

    public static bool CharacterTeleport(ulong entityId, Vector3 position)
    {
        if (_characterTeleport is null) return false;
        return _characterTeleport(entityId, position.X, position.Y, position.Z);
    }

    public static bool CharacterDestroy(ulong entityId)
    {
        if (_characterDestroy is null) return false;
        return _characterDestroy(entityId);
    }

    public static bool CharacterInfo(ulong entityId, out Vector3 position, out bool grounded, out bool sliding)
    {
        if (_characterInfo is null)
        {
            position = Vector3.Zero;
            grounded = false;
            sliding = false;
            return false;
        }

        bool ok = _characterInfo(entityId,
            out float posX, out float posY, out float posZ,
            out int groundedI32, out int slidingI32);

        position = new Vector3(posX, posY, posZ);
        grounded = groundedI32 != 0;
        sliding = slidingI32 != 0;
        return ok;
    }

    // Paquete C de paridad RB/CC: setters/getters de CharacterController.

    public static bool CharacterSetDetectCollisions(ulong entityId, bool enabled)
    {
        if (_characterSetDetectCollisions is null) return false;
        return _characterSetDetectCollisions(entityId, enabled ? 1 : 0) != 0;
    }

    public static bool CharacterGetDetectCollisions(ulong entityId, out bool enabled)
    {
        enabled = false;
        if (_characterGetDetectCollisions is null) return false;
        bool ok = _characterGetDetectCollisions(entityId, out int value) != 0;
        enabled = value != 0;
        return ok;
    }

    public static bool CharacterSetOverlapRecovery(ulong entityId, bool enabled)
    {
        if (_characterSetOverlapRecovery is null) return false;
        return _characterSetOverlapRecovery(entityId, enabled ? 1 : 0) != 0;
    }

    public static bool CharacterGetOverlapRecovery(ulong entityId, out bool enabled)
    {
        enabled = false;
        if (_characterGetOverlapRecovery is null) return false;
        bool ok = _characterGetOverlapRecovery(entityId, out int value) != 0;
        enabled = value != 0;
        return ok;
    }

    public static bool CharacterSetStepOffset(ulong entityId, float value)
    {
        if (_characterSetStepOffset is null) return false;
        return _characterSetStepOffset(entityId, value) != 0;
    }

    public static bool CharacterGetStepOffset(ulong entityId, out float value)
    {
        value = 0f;
        if (_characterGetStepOffset is null) return false;
        return _characterGetStepOffset(entityId, out value) != 0;
    }

    public static bool CharacterSetMinMoveDistance(ulong entityId, float value)
        => _characterSetMinMoveDistance != null && _characterSetMinMoveDistance(entityId, value) != 0;

    public static bool CharacterGetMinMoveDistance(ulong entityId, out float value)
    {
        value = 0f;
        return _characterGetMinMoveDistance != null && _characterGetMinMoveDistance(entityId, out value) != 0;
    }

    public static bool CharacterSetCenter(ulong entityId, Vector3 center)
        => _characterSetCenter != null && _characterSetCenter(entityId, center.X, center.Y, center.Z) != 0;

    public static bool CharacterGetCenter(ulong entityId, out Vector3 center)
    {
        center = Vector3.Zero;
        if (_characterGetCenter == null)
            return false;
        if (_characterGetCenter(entityId, out float x, out float y, out float z) == 0)
            return false;
        center = new Vector3(x, y, z);
        return true;
    }


        public static uint MaterialCreate(
            float dynamicFriction,
            float staticFriction,
            float bounciness,
            int frictionCombine,
            int bounceCombine)
        {
            if (_materialCreate == null) return 0;
            return _materialCreate(
                dynamicFriction,
                staticFriction,
                bounciness,
                frictionCombine,
                bounceCombine);
        }

        public static bool MaterialGet(
            uint id,
            out float dynamicFriction,
            out float staticFriction,
            out float bounciness,
            out int frictionCombine,
            out int bounceCombine)
        {
            dynamicFriction = 0.0f;
            staticFriction = 0.0f;
            bounciness = 0.0f;
            frictionCombine = 0;
            bounceCombine = 0;

            if (_materialGet == null) return false;
            return _materialGet(
                id,
                out dynamicFriction,
                out staticFriction,
                out bounciness,
                out frictionCombine,
                out bounceCombine) != 0;
        }

        public static bool MaterialSet(
            uint id,
            float dynamicFriction,
            float staticFriction,
            float bounciness,
            int frictionCombine,
            int bounceCombine)
        {
            if (_materialSet == null) return false;
            return _materialSet(
                id,
                dynamicFriction,
                staticFriction,
                bounciness,
                frictionCombine,
                bounceCombine) != 0;
        }

        public static uint ColliderGetSharedMaterial(ulong entityId, uint index)
        {
            if (_colliderGetSharedMaterial == null) return 0;
            return _colliderGetSharedMaterial(entityId, index);
        }

        public static bool ColliderSetSharedMaterial(ulong entityId, uint index, uint materialId)
        {
            if (_colliderSetSharedMaterial == null) return false;
            return _colliderSetSharedMaterial(entityId, index, materialId) != 0;
        }

        public static uint ColliderGetMaterial(ulong entityId, uint index)
        {
            if (_colliderGetMaterial == null) return 0;
            return _colliderGetMaterial(entityId, index);
        }

        // Layer Overrides por collider (.144). Máscaras en long con
        // -1 = sin puente o slot inexistente, como las del Rigidbody.
        public static bool ColliderSetIncludeLayers(ulong entityId, uint index, uint mask)
        {
            if (_colliderSetIncludeLayers == null) return false;
            return _colliderSetIncludeLayers(entityId, index, mask) != 0;
        }

        public static long ColliderGetIncludeLayers(ulong entityId, uint index)
        {
            if (_colliderGetIncludeLayers == null) return -1;
            return _colliderGetIncludeLayers(entityId, index);
        }

        public static bool ColliderSetExcludeLayers(ulong entityId, uint index, uint mask)
        {
            if (_colliderSetExcludeLayers == null) return false;
            return _colliderSetExcludeLayers(entityId, index, mask) != 0;
        }

        public static long ColliderGetExcludeLayers(ulong entityId, uint index)
        {
            if (_colliderGetExcludeLayers == null) return -1;
            return _colliderGetExcludeLayers(entityId, index);
        }

        public static bool ColliderSetLayerOverridePriority(ulong entityId, uint index, int priority)
        {
            if (_colliderSetLayerOverridePriority == null) return false;
            return _colliderSetLayerOverridePriority(entityId, index, priority) != 0;
        }

        public static bool ColliderGetLayerOverridePriority(ulong entityId, uint index, out int priority)
        {
            priority = 0;
            if (_colliderGetLayerOverridePriority == null) return false;
            return _colliderGetLayerOverridePriority(entityId, index, out priority) != 0;
        }

        public static bool CharacterSetMaterial(ulong entityId, float friction, float restitution)
        {
            if (_characterSetMaterial == null) return false;
            return _characterSetMaterial(entityId, friction, restitution) != 0;
        }

        public static bool CharacterGetMaterial(ulong entityId, out float friction, out float restitution)
        {
            friction = 0f;
            restitution = 0f;
            if (_characterGetMaterial == null) return false;
            return _characterGetMaterial(entityId, out friction, out restitution) != 0;
        }

        public static bool CharacterRaycast(ulong entityId, Vector3 origin, Vector3 direction, float maxDistance, out float distance, out Vector3 point, out Vector3 normal)
        {
            distance = 0f;
            point = Vector3.Zero;
            normal = Vector3.Zero;
            if (_characterRaycast == null) return false;
            var p = new float[3];
            var n = new float[3];
            if (_characterRaycast(entityId, origin.X, origin.Y, origin.Z, direction.X, direction.Y, direction.Z, maxDistance, out distance, p, n) == 0)
            {
                distance = 0f;
                return false;
            }
            point = new Vector3(p[0], p[1], p[2]);
            normal = new Vector3(n[0], n[1], n[2]);
            return true;
        }

        public static bool CharacterClosestPoint(ulong entityId, Vector3 position, out Vector3 result)
        {
            result = Vector3.Zero;
            if (_characterClosestPoint == null) return false;
            var r = new float[3];
            if (_characterClosestPoint(entityId, position.X, position.Y, position.Z, r) == 0) return false;
            result = new Vector3(r[0], r[1], r[2]);
            return true;
        }

        public static bool CharacterClosestPointOnBounds(ulong entityId, Vector3 position, out Vector3 result)
        {
            result = Vector3.Zero;
            if (_characterClosestPointOnBounds == null) return false;
            var r = new float[3];
            if (_characterClosestPointOnBounds(entityId, position.X, position.Y, position.Z, r) == 0) return false;
            result = new Vector3(r[0], r[1], r[2]);
            return true;
        }

    public static bool CharacterSetSlopeLimit(ulong entityId, float degrees)
    {
        if (_characterSetSlopeLimit is null) return false;
        return _characterSetSlopeLimit(entityId, degrees) != 0;
    }

    public static bool CharacterGetSlopeLimit(ulong entityId, out float degrees)
    {
        degrees = 0f;
        if (_characterGetSlopeLimit is null) return false;
        return _characterGetSlopeLimit(entityId, out degrees) != 0;
    }

    public static bool CharacterSetEnabled(ulong entityId, bool enabled)
    {
        if (_characterSetEnabled is null) return false;
        return _characterSetEnabled(entityId, enabled ? 1 : 0) != 0;
    }

    public static bool CharacterGetEnabled(ulong entityId, out bool enabled)
    {
        enabled = false;
        if (_characterGetEnabled is null) return false;
        bool ok = _characterGetEnabled(entityId, out int value) != 0;
        enabled = value != 0;
        return ok;
    }

    public static bool CharacterSetIncludeLayers(ulong entityId, uint mask)
    {
        if (_characterSetIncludeLayers is null) return false;
        return _characterSetIncludeLayers(entityId, mask) != 0;
    }

    public static bool CharacterGetIncludeLayers(ulong entityId, out uint mask)
    {
        mask = 0;
        if (_characterGetIncludeLayers is null) return false;
        return _characterGetIncludeLayers(entityId, out mask) != 0;
    }

    public static bool CharacterSetExcludeLayers(ulong entityId, uint mask)
    {
        if (_characterSetExcludeLayers is null) return false;
        return _characterSetExcludeLayers(entityId, mask) != 0;
    }

    public static bool CharacterGetExcludeLayers(ulong entityId, out uint mask)
    {
        mask = 0;
        if (_characterGetExcludeLayers is null) return false;
        return _characterGetExcludeLayers(entityId, out mask) != 0;
    }

    public static bool CharacterBounds(ulong entityId, float[] min, float[] max)
    {
        if (_characterBounds is null) return false;
        return _characterBounds(entityId, min, max) != 0;
    }

    /// <summary>Forma de la cápsula del personaje: radio, altura total
    /// y piel (fachada RB/CC). False si el personaje no existe o el
    /// host no trae el callback.</summary>
    public static bool CharacterGetShape(ulong entityId, out float radius, out float height, out float skin)
    {
        radius = 0f;
        height = 0f;
        skin = 0f;
        if (_characterGetShape is null) return false;
        return _characterGetShape(entityId, out radius, out height, out skin) != 0;
    }

    /// <summary>Cambia la forma de la cápsula del personaje en
    /// caliente (fachada RB/CC). False si el personaje no existe, los
    /// valores no son válidos o el host no trae el callback.</summary>
    public static bool CharacterSetShape(ulong entityId, float radius, float height, float skin)
    {
        if (_characterSetShape is null) return false;
        return _characterSetShape(entityId, radius, height, skin) != 0;
    }

    public static bool GetAngularVelocity(ulong bodyHandle, out Vector3 velocity)
    {
        velocity = Vector3.Zero;
        if (_getAngularVelocity is null) return false;
        float[] buffer = new float[3];
        if (_getAngularVelocity(bodyHandle, buffer) == 0) return false;
        velocity = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool AddRelativeForce(ulong bodyHandle, Vector3 force)
    {
        if (_addRelativeForce is null) return false;
        return _addRelativeForce(bodyHandle, force.X, force.Y, force.Z);
    }

    public static bool ApplyRelativeImpulse(ulong bodyHandle, Vector3 impulse)
    {
        if (_applyRelativeImpulse is null) return false;
        return _applyRelativeImpulse(bodyHandle, impulse.X, impulse.Y, impulse.Z);
    }

    public static bool GetAccumulatedForce(ulong bodyHandle, out Vector3 force)
    {
        force = Vector3.Zero;
        if (_getAccumulatedForce is null) return false;
        float[] buffer = new float[3];
        if (_getAccumulatedForce(bodyHandle, buffer) == 0) return false;
        force = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool GetAccumulatedTorque(ulong bodyHandle, out Vector3 torque)
    {
        torque = Vector3.Zero;
        if (_getAccumulatedTorque is null) return false;
        float[] buffer = new float[3];
        if (_getAccumulatedTorque(bodyHandle, buffer) == 0) return false;
        torque = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    /// <summary>Fija la velocidad máxima de despenetración. False si no hay puente o el cuerpo no existe.</summary>
    public static bool SetMaxDepenetrationVelocity(ulong bodyHandle, float max)
    {
        if (_setMaxDepenetrationVelocity is null) return false;
        return _setMaxDepenetrationVelocity(bodyHandle, max) != 0;
    }

    public static bool SetIncludeLayers(ulong bodyHandle, uint mask)
    {
        if (_setIncludeLayers is null) return false;
        return _setIncludeLayers(bodyHandle, mask) != 0;
    }

    /// <summary>Máscara includeLayers (0..uint.MaxValue). -1 si no hay puente o el cuerpo no existe.</summary>
    public static long GetIncludeLayers(ulong bodyHandle)
    {
        if (_getIncludeLayers is null) return -1;
        return _getIncludeLayers(bodyHandle);
    }

    public static bool SetExcludeLayers(ulong bodyHandle, uint mask)
    {
        if (_setExcludeLayers is null) return false;
        return _setExcludeLayers(bodyHandle, mask) != 0;
    }

    /// <summary>Máscara excludeLayers (0..uint.MaxValue). -1 si no hay puente o el cuerpo no existe.</summary>
    public static long GetExcludeLayers(ulong bodyHandle)
    {
        if (_getExcludeLayers is null) return -1;
        return _getExcludeLayers(bodyHandle);
    }

    public static bool SetSolverVelocityIterations(ulong bodyHandle, int iterations)
    {
        if (_setSolverVelocityIterations is null) return false;
        return _setSolverVelocityIterations(bodyHandle, iterations) != 0;
    }

    /// <summary>Valor guardado de solverVelocityIterations. -1 si no hay puente o el cuerpo no existe.</summary>
    public static int GetSolverVelocityIterations(ulong bodyHandle)
    {
        if (_getSolverVelocityIterations is null) return -1;
        return _getSolverVelocityIterations(bodyHandle);
    }

    public static bool SetAutomaticCenterOfMass(ulong bodyHandle, bool value)
    {
        if (_setAutomaticCenterOfMass is null) return false;
        return _setAutomaticCenterOfMass(bodyHandle, value ? 1 : 0) != 0;
    }

    /// <summary>Sin puente o cuerpo inexistente (-1) devuelve true, el defecto.</summary>
    public static bool GetAutomaticCenterOfMass(ulong bodyHandle)
    {
        if (_getAutomaticCenterOfMass is null) return true;
        return _getAutomaticCenterOfMass(bodyHandle) != 0;
    }

    public static bool SetAutomaticInertiaTensor(ulong bodyHandle, bool value)
    {
        if (_setAutomaticInertiaTensor is null) return false;
        return _setAutomaticInertiaTensor(bodyHandle, value ? 1 : 0) != 0;
    }

    /// <summary>Sin puente o cuerpo inexistente (-1) devuelve true, el defecto.</summary>
    public static bool GetAutomaticInertiaTensor(ulong bodyHandle)
    {
        if (_getAutomaticInertiaTensor is null) return true;
        return _getAutomaticInertiaTensor(bodyHandle) != 0;
    }

    public static bool ClosestPointOnBounds(ulong bodyHandle, Vector3 position, out Vector3 closest)
    {
        closest = Vector3.Zero;
        if (_closestPointOnBounds is null) return false;
        var buffer = new float[3];
        if (_closestPointOnBounds(bodyHandle, position.X, position.Y, position.Z, buffer) == 0) return false;
        closest = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    /// <summary>Velocidad máxima de despenetración (infinito = sin límite); -1 si no hay puente o el cuerpo no existe.</summary>
    public static float GetMaxDepenetrationVelocity(ulong bodyHandle)
    {
        if (_getMaxDepenetrationVelocity is null) return -1.0f;
        return _getMaxDepenetrationVelocity(bodyHandle);
    }

    public static bool SetAngularVelocity(ulong bodyHandle, Vector3 velocity)
    {
        if (_setAngularVelocity is null) return false;
        return _setAngularVelocity(bodyHandle, velocity.X, velocity.Y, velocity.Z) != 0;
    }

    public static bool AddTorque(ulong bodyHandle, Vector3 torque)
    {
        if (_addTorque is null) return false;
        return _addTorque(bodyHandle, torque.X, torque.Y, torque.Z) != 0;
    }

    public static bool ApplyTorqueImpulse(ulong bodyHandle, Vector3 torque)
    {
        if (_applyTorqueImpulse is null) return false;
        return _applyTorqueImpulse(bodyHandle, torque.X, torque.Y, torque.Z) != 0;
    }

    public static bool AddForceAtPoint(ulong bodyHandle, Vector3 force, Vector3 point)
    {
        if (_addForceAtPoint is null) return false;
        return _addForceAtPoint(bodyHandle, force.X, force.Y, force.Z, point.X, point.Y, point.Z) != 0;
    }

    public static bool ApplyImpulseAtPoint(ulong bodyHandle, Vector3 impulse, Vector3 point)
    {
        if (_applyImpulseAtPoint is null) return false;
        return _applyImpulseAtPoint(bodyHandle, impulse.X, impulse.Y, impulse.Z, point.X, point.Y, point.Z) != 0;
    }

    public static bool ExplosionImpulse(ulong bodyHandle, Vector3 center, float radius, float force, float upwards)
    {
        if (_explosionImpulse is null) return false;
        return _explosionImpulse(bodyHandle, center.X, center.Y, center.Z, radius, force, upwards) != 0;
    }

    public static bool ExplosionForce(ulong bodyHandle, Vector3 center, float radius, float force, float upwards)
    {
        if (_explosionForce is null) return false;
        return _explosionForce(bodyHandle, center.X, center.Y, center.Z, radius, force, upwards) != 0;
    }

    public static bool SetVelocityCaps(ulong bodyHandle, float maxLinear, float maxAngular)
    {
        if (_setVelocityCaps is null) return false;
        return _setVelocityCaps(bodyHandle, maxLinear, maxAngular) != 0;
    }

    public static bool Sleep(ulong bodyHandle)
    {
        if (_sleep is null) return false;
        return _sleep(bodyHandle) != 0;
    }

    public static bool Wake(ulong bodyHandle)
    {
        if (_wake is null) return false;
        return _wake(bodyHandle) != 0;
    }

    public static bool IsSleeping(ulong bodyHandle)
    {
        if (_isSleeping is null) return false;
        return _isSleeping(bodyHandle) != 0;
    }

    public static bool SetSleepThreshold(ulong bodyHandle, float value)
    {
        if (_setSleepThreshold is null) return false;
        return _setSleepThreshold(bodyHandle, value) != 0;
    }

    public static bool SetDetectCollisions(ulong bodyHandle, bool enabled)
    {
        if (_setDetectCollisions is null) return false;
        return _setDetectCollisions(bodyHandle, enabled ? 1 : 0) != 0;
    }

    public static bool GetCenterOfMass(ulong bodyHandle, out Vector3 center)
    {
        center = Vector3.Zero;
        if (_getCenterOfMass is null) return false;
        float[] buffer = new float[3];
        if (_getCenterOfMass(bodyHandle, buffer) == 0) return false;
        center = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool GetWorldCenterOfMass(ulong bodyHandle, out Vector3 center)
    {
        center = Vector3.Zero;
        if (_getWorldCenterOfMass is null) return false;
        float[] buffer = new float[3];
        if (_getWorldCenterOfMass(bodyHandle, buffer) == 0) return false;
        center = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool SetCenterOfMass(ulong bodyHandle, Vector3 center)
    {
        if (_setCenterOfMass is null) return false;
        return _setCenterOfMass(bodyHandle, center.X, center.Y, center.Z) != 0;
    }

    public static bool ResetCenterOfMass(ulong bodyHandle)
    {
        if (_resetCenterOfMass is null) return false;
        return _resetCenterOfMass(bodyHandle) != 0;
    }

    public static bool GetInertiaTensor(ulong bodyHandle, out Vector3 tensor, out Quaternion rotation)
    {
        tensor = Vector3.Zero;
        rotation = Quaternion.Identity;
        if (_getInertiaTensor is null) return false;
        float[] tensorBuffer = new float[3];
        float[] rotationBuffer = new float[4];
        if (_getInertiaTensor(bodyHandle, tensorBuffer, rotationBuffer) == 0) return false;
        tensor = new Vector3(tensorBuffer[0], tensorBuffer[1], tensorBuffer[2]);
        rotation = new Quaternion(rotationBuffer[0], rotationBuffer[1], rotationBuffer[2], rotationBuffer[3]);
        return true;
    }

    public static bool SetInertiaTensor(ulong bodyHandle, Vector3 tensor, Quaternion rotation)
    {
        if (_setInertiaTensor is null) return false;
        return _setInertiaTensor(bodyHandle, tensor.X, tensor.Y, tensor.Z, rotation.X, rotation.Y, rotation.Z, rotation.W) != 0;
    }

    public static bool ResetInertiaTensor(ulong bodyHandle)
    {
        if (_resetInertiaTensor is null) return false;
        return _resetInertiaTensor(bodyHandle) != 0;
    }

    public static bool GetPointVelocity(ulong bodyHandle, Vector3 point, out Vector3 velocity)
    {
        velocity = Vector3.Zero;
        if (_getPointVelocity is null) return false;
        float[] buffer = new float[3];
        if (_getPointVelocity(bodyHandle, point.X, point.Y, point.Z, buffer) == 0) return false;
        velocity = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool GetRelativePointVelocity(ulong bodyHandle, Vector3 point, out Vector3 velocity)
    {
        velocity = Vector3.Zero;
        if (_getRelativePointVelocity is null) return false;
        float[] buffer = new float[3];
        if (_getRelativePointVelocity(bodyHandle, point.X, point.Y, point.Z, buffer) == 0) return false;
        velocity = new Vector3(buffer[0], buffer[1], buffer[2]);
        return true;
    }

    public static bool MoveKinematic(ulong bodyHandle, Vector3 position, Quaternion rotation)
    {
        if (_moveKinematic is null) return false;
        return _moveKinematic(bodyHandle, position.X, position.Y, position.Z, rotation.X, rotation.Y, rotation.Z, rotation.W) != 0;
    }

    public static bool MoveKinematicRotation(ulong bodyHandle, Quaternion rotation)
    {
        if (_moveKinematicRotation is null) return false;
        return _moveKinematicRotation(bodyHandle, rotation.X, rotation.Y, rotation.Z, rotation.W) != 0;
    }

    public static bool SweepBody(ulong bodyHandle, Vector3 direction, float maxDistance, out Physics.RaycastHit hit)
    {
        hit = default;
        if (_sweepBody is null) return false;
        float[] pointBuffer = new float[3];
        float[] normalBuffer = new float[3];
        if (_sweepBody(bodyHandle, direction.X, direction.Y, direction.Z, maxDistance,
                out ulong entityId, pointBuffer, normalBuffer, out float distance) == 0)
        {
            return false;
        }
        hit = new Physics.RaycastHit
        {
            EntityId = entityId,
            Point = new Vector3(pointBuffer[0], pointBuffer[1], pointBuffer[2]),
            Normal = new Vector3(normalBuffer[0], normalBuffer[1], normalBuffer[2]),
            Distance = distance,
        };
        return true;
    }

    /// <summary>Sweep de cuerpo contra todos los impactos en el trayecto.
    /// El FFI solo transporta entidad y distancia por impacto; Point y
    /// Normal quedan en Vector3.Zero porque `glass_physics_sweep_body_all`
    /// no los calcula (a diferencia de SweepBody/CastRay).</summary>
    public static uint SweepBodyAll(ulong bodyHandle, Vector3 direction, float maxDistance, Physics.RaycastHit[] hits)
    {
        if (_sweepBodyAll is null || hits.Length == 0) return 0;
        ulong[] entities = new ulong[hits.Length];
        float[] dists = new float[hits.Length];
        uint count = _sweepBodyAll(bodyHandle, direction.X, direction.Y, direction.Z, maxDistance, entities, dists, (uint)hits.Length);
        for (int i = 0; i < count && i < hits.Length; i++)
        {
            hits[i] = new Physics.RaycastHit
            {
                EntityId = entities[i],
                Point = Vector3.Zero,
                Normal = Vector3.Zero,
                Distance = dists[i],
            };
        }
        return count;
    }

    /// <summary>Lee los ojos del último Move del personaje: flags
    /// estilo Unity, velocidad aplicada e impactos. False si el host
    /// no trae el callback (host viejo).</summary>
    public static bool CharacterLastMove(ulong entityId, out uint flags, out Vector3 velocity, CharacterHitFfi[] buffer, out int totalHits)
    {
        flags = 0;
        velocity = Vector3.Zero;
        totalHits = 0;
        if (_characterLastMove is null) return false;
        var vel = new float[3];
        uint total = _characterLastMove(entityId, out flags, vel, buffer, (uint)buffer.Length);
        velocity = new Vector3(vel[0], vel[1], vel[2]);
        totalHits = (int)total;
        return true;
    }

    /// <summary>Activa o desactiva la interpolación de render de
    /// los cuerpos de una entidad. False si el host no trae el
    /// callback (host viejo).</summary>
    public static bool SetInterpolation(ulong entityId, bool enabled)
    {
        if (_setInterpolation is null) return false;
        return _setInterpolation(entityId, enabled ? 1 : 0) != 0;
    }

    /// <summary>Entrega un impacto del CharacterController al
    /// GlassBehaviour de la entidad (OnControllerColliderHit).</summary>
    public static void DispatchControllerHit(ulong entityId, Physics.ControllerColliderHit hit)
    {
        GlassBehaviour? instance = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    instance = inst;
                    break;
                }
            }
        }
        if (instance is null) return;
        try
        {
            instance.OnControllerColliderHit(hit);
        }
        catch (Exception ex)
        {
            Log(4, $"[{instance.GetType().Name}] Excepción en OnControllerColliderHit: {ex.GetType().Name}: {ex.Message}");
        }
    }

    /// <summary>Aplica las restricciones por ejes (bits estilo Unity)
    /// a un cuerpo. False si el host no trae el callback (host viejo)
    /// o el cuerpo no existe.</summary>
    public static bool SetLockedAxes(ulong handle, int bits)
    {
        if (_setLockedAxes is null) return false;
        return _setLockedAxes(handle, bits) != 0;
    }

    /// <summary>Lee las restricciones por ejes de un cuerpo; -1 si el
    /// host no trae el callback o el cuerpo no existe.</summary>
    public static int GetLockedAxes(ulong handle)
    {
        if (_getLockedAxes is null) return -1;
        return _getLockedAxes(handle);
    }

    /// <summary>
    /// Entidades cuyos colliders intersectan la esfera (auditoría
    /// C5). El buffer crece ×4 mientras la consulta lo llene (tope
    /// 65536): antes era fijo de 64 y truncaba en silencio — la
    /// explosión del RPG de la Fase 10 solo afectaba a 64 cuerpos
    /// de una pila de 1.000. Array vacío si no hay callback.
    /// </summary>
    public static ulong[] OverlapSphere(Vector3 center, float radius, ulong excludeEntityId)
    {
        if (_overlapSphere is null) return Array.Empty<ulong>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferIds(256);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _overlapSphere(center.X, center.Y, center.Z, radius, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length);
                if (total < 0) ErrorConsulta(nameof(OverlapSphere));
                if (total <= buffer.Length)
                {
                    var result = new ulong[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferIds(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<ulong>();
    }

    public static ulong[] OverlapBox(Vector3 center, Vector3 halfExtents, Quaternion rotation, uint mask, ulong excludeEntityId, int flags = 0)
    {
        if (_overlapBox is null) return Array.Empty<ulong>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferIds(256);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _overlapBox(center.X, center.Y, center.Z,
                    halfExtents.X, halfExtents.Y, halfExtents.Z,
                    rotation.X, rotation.Y, rotation.Z, rotation.W,
                    mask, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length, flags);
                if (total < 0) ErrorConsulta(nameof(OverlapBox));
                if (total <= buffer.Length)
                {
                    var result = new ulong[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferIds(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<ulong>();
    }

    // ── Fachada de física: gravedad, capas, enabled, NonAlloc ──

    /// <summary>Gravedad del mundo físico; false si el host no la entrega.</summary>
    public static bool GetGravity(out Vector3 gravity)
    {
        gravity = new Vector3(0f, -9.81f, 0f);
        if (_getGravity is null) return false;
        if (_getGravity(out float x, out float y, out float z) == 0) return false;
        gravity = new Vector3(x, y, z);
        return true;
    }

    public static bool SetGravity(Vector3 gravity)
        => _setGravity is not null && _setGravity(gravity.X, gravity.Y, gravity.Z) != 0;

    public static bool GetIgnoreLayerCollision(int layer1, int layer2)
        => _getIgnoreLayerCollision is not null
           && layer1 >= 0 && layer2 >= 0
           && _getIgnoreLayerCollision((uint)layer1, (uint)layer2) != 0;

    public static bool SetIgnoreLayerCollision(int layer1, int layer2, bool ignore)
        => _setIgnoreLayerCollision is not null
           && layer1 >= 0 && layer2 >= 0
           && _setIgnoreLayerCollision((uint)layer1, (uint)layer2, ignore ? 1 : 0) != 0;

    /// <summary>Activa/desactiva todos los colliders nativos de la entidad.</summary>
    public static bool SetCollidersEnabled(ulong entityId, bool enabled)
        => _setCollidersEnabled is not null
           && _setCollidersEnabled(entityId, enabled ? 1 : 0) != 0;

    /// <summary>
    /// Estado enabled de los colliders de la entidad: null si no tiene
    /// cuerpo/colliders o el host no lo entrega; true solo si todos
    /// están habilitados.
    /// </summary>
    public static bool? GetCollidersEnabled(ulong entityId)
    {
        if (_getCollidersEnabled is null) return null;
        return _getCollidersEnabled(entityId) switch
        {
            1 => true,
            0 => false,
            _ => null,
        };
    }

    /// <summary>Forma del primer collider: codigo 0 Box, 1 Sphere, 2 Capsule, 3 Mesh.</summary>
    public static bool GetColliderShape(ulong entityId, out int code, out float[] size, out float[] offset)
    {
        code = -1; size = new float[3]; offset = new float[3];
        if (_getColliderShape is null) return false;
        unsafe
        {
            fixed (int* pc = &code)
            fixed (float* ps = size)
            fixed (float* po = offset)
            {
                return _getColliderShape(entityId, (IntPtr)pc, (IntPtr)ps, (IntPtr)po) != 0;
            }
        }
    }

    /// <summary>Motor/freno/dirección de una rueda registrada.</summary>
    public static bool SetWheelDrive(ulong entityId, float motorTorque, float brakeTorque, float steerAngle)
    {
        if (_setWheelDrive is null) return false;
        return _setWheelDrive(entityId, motorTorque, brakeTorque, steerAngle) != 0;
    }

    /// <summary>(grounded, rpm) de una rueda registrada.</summary>
    public static bool GetWheelInfo(ulong entityId, out bool grounded, out float rpm)
    {
        grounded = false; rpm = 0f;
        if (_getWheelInfo is null) return false;
        unsafe
        {
            int g = 0; float r = 0f;
            bool ok = _getWheelInfo(entityId, (IntPtr)(&g), (IntPtr)(&r)) != 0;
            grounded = g != 0; rpm = r;
            return ok;
        }
    }

    // Búferes reutilizables de consultas: crecen solo cuando el total
    // real (devuelto por el nativo) supera la capacidad, y se quedan
    // para las siguientes llamadas. Antes cada consulta asignaba un
    // búfer pinned nuevo y re-lanzaba el rayo x4 hasta 65536.
    [ThreadStatic] private static PhysicsHitFfi[]? _hitsReutilizable;
    [ThreadStatic] private static ulong[]? _idsReutilizable;
    [ThreadStatic] private static float[]? _baryReutilizable;

    private static PhysicsHitFfi[] BufferHits(int minimo)
    {
        if (_hitsReutilizable is null || _hitsReutilizable.Length < minimo)
            _hitsReutilizable = new PhysicsHitFfi[Math.Max(64, minimo)];
        return _hitsReutilizable;
    }

    private static ulong[] BufferIds(int minimo)
    {
        if (_idsReutilizable is null || _idsReutilizable.Length < minimo)
            _idsReutilizable = new ulong[Math.Max(256, minimo)];
        return _idsReutilizable;
    }

    private static void ErrorConsulta(string nombre)
        => throw new ArgumentException(
            $"{nombre}: argumentos no válidos para la consulta física (n=-1 del nativo); no es un resultado vacío.");

    /// <summary>
    /// Todos los impactos de un rayo con máscara, ordenados por
    /// distancia. El nativo devuelve el TOTAL; si supera el búfer
    /// reutilizable, este crece al total exacto y se repite una sola
    /// vez informada (no reintentos ciegos x4).
    /// </summary>
    public static PhysicsHitFfi[] CastRayAll(Vector3 origin, Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId, int flags = 0)
    {
        if (_castRayAll is null) return Array.Empty<PhysicsHitFfi>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferHits(64);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _castRayAll(origin.X, origin.Y, origin.Z,
                    direction.X, direction.Y, direction.Z,
                    maxDistance, mask, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length, flags);
                if (total < 0) ErrorConsulta(nameof(CastRayAll));
                if (total <= buffer.Length)
                {
                    var result = new PhysicsHitFfi[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferHits(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<PhysicsHitFfi>();
    }

    /// <summary>
    /// Como CastRayAll pero escribiendo en el búfer del llamante sin
    /// asignar (NonAlloc real): devuelve cuántos se escribieron.
    /// </summary>
    public static int CastRayAllInto(Vector3 origin, Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId, PhysicsHitFfi[] destino, int flags = 0)
    {
        if (_castRayAll is null || destino.Length == 0) return 0;
        var handle = GCHandle.Alloc(destino, GCHandleType.Pinned);
        try
        {
            int total = _castRayAll(origin.X, origin.Y, origin.Z,
                direction.X, direction.Y, direction.Z,
                maxDistance, mask, excludeEntityId,
                handle.AddrOfPinnedObject(), (uint)destino.Length, flags);
            if (total < 0) ErrorConsulta(nameof(CastRayAllInto));
            return Math.Min(total, destino.Length);
        }
        finally { handle.Free(); }
    }

    /// <summary>
    /// Barrido de forma con máscara (kind: 0 esfera, 1 cápsula, 2 caja).
    /// </summary>
    public static bool CastShape(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
        Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance,
        int flags = 0)
        => CastShape(kind, a, b, radius, rotation, direction, maxDistance, mask, excludeEntityId,
            out hitEntityId, out hitPoint, out hitNormal, out hitDistance,
            out _, out _, flags);

    public static bool CastShape(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
        Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId,
        out ulong hitEntityId, out Vector3 hitPoint, out Vector3 hitNormal, out float hitDistance,
        out Vector3 barycentric, out int triangleIndex, int flags = 0)
    {
        hitEntityId = 0;
        hitPoint = default;
        hitNormal = default;
        hitDistance = 0f;
        barycentric = default;
        triangleIndex = -1;
        if (_castShape is null) return false;
        _baryReutilizable ??= new float[3];
        if (!_castShape(kind,
                a.X, a.Y, a.Z, b.X, b.Y, b.Z, radius,
                rotation.X, rotation.Y, rotation.Z, rotation.W,
                direction.X, direction.Y, direction.Z,
                maxDistance, mask, excludeEntityId,
                out hitEntityId,
                out float px, out float py, out float pz,
                out float nx, out float ny, out float nz,
                out hitDistance, _baryReutilizable, out triangleIndex, flags))
            return false;
        hitPoint = new Vector3(px, py, pz);
        hitNormal = new Vector3(nx, ny, nz);
        barycentric = new Vector3(_baryReutilizable[0], _baryReutilizable[1], _baryReutilizable[2]);
        return true;
    }

    /// <summary>Como CastShape, pero todos los impactos ordenados por distancia.</summary>
    public static PhysicsHitFfi[] CastShapeAll(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
        Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId, int flags = 0)
    {
        if (_castShapeAll is null) return Array.Empty<PhysicsHitFfi>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferHits(64);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _castShapeAll(kind,
                    a.X, a.Y, a.Z, b.X, b.Y, b.Z, radius,
                    rotation.X, rotation.Y, rotation.Z, rotation.W,
                    direction.X, direction.Y, direction.Z,
                    maxDistance, mask, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length, flags);
                if (total < 0) ErrorConsulta(nameof(CastShapeAll));
                if (total <= buffer.Length)
                {
                    var result = new PhysicsHitFfi[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferHits(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<PhysicsHitFfi>();
    }

    /// <summary>CastShapeAll escribiendo en el búfer del llamante (NonAlloc real).</summary>
    public static int CastShapeAllInto(int kind, Vector3 a, Vector3 b, float radius, Quaternion rotation,
        Vector3 direction, float maxDistance, uint mask, ulong excludeEntityId, PhysicsHitFfi[] destino, int flags = 0)
    {
        if (_castShapeAll is null || destino.Length == 0) return 0;
        var handle = GCHandle.Alloc(destino, GCHandleType.Pinned);
        try
        {
            int total = _castShapeAll(kind,
                a.X, a.Y, a.Z, b.X, b.Y, b.Z, radius,
                rotation.X, rotation.Y, rotation.Z, rotation.W,
                direction.X, direction.Y, direction.Z,
                maxDistance, mask, excludeEntityId,
                handle.AddrOfPinnedObject(), (uint)destino.Length, flags);
            if (total < 0) ErrorConsulta(nameof(CastShapeAllInto));
            return Math.Min(total, destino.Length);
        }
        finally { handle.Free(); }
    }

    /// <summary>Solape de esfera con máscara de capas (la forma de Unity).</summary>
    public static ulong[] OverlapSphereMasked(Vector3 center, float radius, uint mask, ulong excludeEntityId, int flags = 0)
    {
        if (_overlapSphereMasked is null) return Array.Empty<ulong>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferIds(256);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _overlapSphereMasked(center.X, center.Y, center.Z, radius,
                    mask, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length, flags);
                if (total < 0) ErrorConsulta(nameof(OverlapSphereMasked));
                if (total <= buffer.Length)
                {
                    var result = new ulong[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferIds(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<ulong>();
    }

    /// <summary>Solape de cápsula entre dos puntos con máscara (OverlapCapsule).</summary>
    public static ulong[] OverlapCapsule(Vector3 p0, Vector3 p1, float radius, uint mask, ulong excludeEntityId, int flags = 0)
    {
        if (_overlapCapsule is null) return Array.Empty<ulong>();
        for (int intento = 0; intento < 2; intento++)
        {
            var buffer = BufferIds(256);
            var handle = GCHandle.Alloc(buffer, GCHandleType.Pinned);
            try
            {
                int total = _overlapCapsule(p0.X, p0.Y, p0.Z, p1.X, p1.Y, p1.Z, radius,
                    mask, excludeEntityId,
                    handle.AddrOfPinnedObject(), (uint)buffer.Length, flags);
                if (total < 0) ErrorConsulta(nameof(OverlapCapsule));
                if (total <= buffer.Length)
                {
                    var result = new ulong[total];
                    Array.Copy(buffer, result, total);
                    return result;
                }
                BufferIds(total);
            }
            finally { handle.Free(); }
        }
        return Array.Empty<ulong>();
    }

    [UnmanagedCallersOnly(EntryPoint = "InitBridge")]
    public static void InitBridge(IntPtr getTransformFn, IntPtr setTransformFn, IntPtr logFn)
    {
        if (getTransformFn != IntPtr.Zero)
            _getTransform = Marshal.GetDelegateForFunctionPointer<GetTransformDelegate>(getTransformFn);
        if (setTransformFn != IntPtr.Zero)
            _setTransform = Marshal.GetDelegateForFunctionPointer<SetTransformDelegate>(setTransformFn);
        if (logFn != IntPtr.Zero)
            _logMessage = Marshal.GetDelegateForFunctionPointer<LogMessageDelegate>(logFn);

        Log(2, "GlassEngine.Core RuntimeBridge inicializado exitosamente desde Rust.");
    }

    public static int GetTransform(ulong entityId, out TransformData transform)
    {
        if (_getTransform is null)
        {
            transform = TransformData.Default;
            return -1;
        }

        return _getTransform(entityId, out transform);
    }

    public static int SetTransform(ulong entityId, ref TransformData transform)
    {
        if (_setTransform is null)
        {
            return -1;
        }

        return _setTransform(entityId, ref transform);
    }

    // Rust pasa UN puntero a la struct HierarchyBridgeCallbacks
    // (patrón UI/materiales): netcorehost no resuelve una fn de 7
    // punteros sueltos. El orden de la struct es el de host.rs.
    [UnmanagedCallersOnly(EntryPoint = "InitHierarchyBridge")]
    public static void InitHierarchyBridge(IntPtr callbacksPtr)
    {
        if (callbacksPtr == IntPtr.Zero) return;
        HandshakeTabla<HierarchyBridgeCallbacks>("Hierarchy", callbacksPtr);
        var cb = Marshal.PtrToStructure<HierarchyBridgeCallbacks>(callbacksPtr);
        if (cb.GetParent != IntPtr.Zero)
            _getParent = Marshal.GetDelegateForFunctionPointer<GetParentDelegate>(cb.GetParent);
        if (cb.SetParent != IntPtr.Zero)
            _setParent = Marshal.GetDelegateForFunctionPointer<SetParentDelegate>(cb.SetParent);
        if (cb.GetWorldTransform != IntPtr.Zero)
            _getWorldTransform = Marshal.GetDelegateForFunctionPointer<GetWorldTransformDelegate>(cb.GetWorldTransform);
        if (cb.SetWorldTransform != IntPtr.Zero)
            _setWorldTransform = Marshal.GetDelegateForFunctionPointer<SetWorldTransformDelegate>(cb.SetWorldTransform);
        if (cb.GetChildCount != IntPtr.Zero)
            _getChildCount = Marshal.GetDelegateForFunctionPointer<GetChildCountDelegate>(cb.GetChildCount);
        if (cb.GetChild != IntPtr.Zero)
            _getChild = Marshal.GetDelegateForFunctionPointer<GetChildDelegate>(cb.GetChild);
        if (cb.GetEntityName != IntPtr.Zero)
            _getEntityName = Marshal.GetDelegateForFunctionPointer<GetEntityNameDelegate>(cb.GetEntityName);
    }

    /// <summary>Nombre real de la entidad en la escena; null si no hay puente o no existe.</summary>
    public static string? GetEntityName(ulong entityId)
    {
        if (_getEntityName is null) return null;
        return ReadNativeString((buf, cap) => _getEntityName(entityId, buf, (int)cap));
    }

    /// <summary>Número de hijos directos de la entidad.</summary>
    public static int GetChildCount(ulong entityId)
        => _getChildCount?.Invoke(entityId) ?? 0;

    /// <summary>Id del hijo `index` de la entidad; 0 si no existe.</summary>
    public static ulong GetChild(ulong entityId, int index)
        => index < 0 ? 0 : (_getChild?.Invoke(entityId, (uint)index) ?? 0);

    /// <summary>Padre de la entidad; 0 = raíz, sin puente o inexistente.</summary>
    public static ulong GetParent(ulong entityId)
        => _getParent?.Invoke(entityId) ?? 0;

    /// <summary>Reparenta la entidad; parentId 0 = raíz. 0 = éxito.</summary>
    public static int SetParent(ulong entityId, ulong parentId)
        => _setParent?.Invoke(entityId, parentId) ?? -1;

    /// <summary>Transform compuesto en espacio de mundo.</summary>
    public static int GetWorldTransform(ulong entityId, out TransformData transform)
    {
        if (_getWorldTransform is null)
            return GetTransform(entityId, out transform);
        return _getWorldTransform(entityId, out transform);
    }

    /// <summary>Escribe posición y rotación en espacio de mundo (la
    /// escala del TransformData no se usa: la escena la conserva).</summary>
    public static int SetWorldTransform(ulong entityId, ref TransformData transform)
    {
        if (_setWorldTransform is null)
            return SetTransform(entityId, ref transform);
        return _setWorldTransform(entityId, ref transform);
    }


    /// <summary>
    /// Handshake de tabla de callbacks FFI (deuda de la .112), lado
    /// managed: al recibir una tabla se cuentan los campos no nulos y
    /// se deja constancia en el log. El lado Rust hace la misma
    /// comprobación antes de entregar (validar_tabla_callbacks); si
    /// los conteos difieren entre ambos logs, las structs están
    /// desalineadas y el defecto se ve en el arranque, no como
    /// SIGSEGV al primer Play. Un campo nulo se nombra por índice.
    /// </summary>
    internal static void HandshakeTabla<T>(string nombre, IntPtr tabla) where T : struct
    {
        int campos = Marshal.SizeOf<T>() / IntPtr.Size;
        if (tabla == IntPtr.Zero)
        {
            Log(4, $"Handshake FFI {nombre}: tabla NULA (se esperaban {campos} callbacks)");
            return;
        }
        var nulos = new System.Collections.Generic.List<int>();
        for (int i = 0; i < campos; i++)
        {
            if (Marshal.ReadIntPtr(tabla, i * IntPtr.Size) == IntPtr.Zero)
                nulos.Add(i);
        }
        if (nulos.Count == 0)
            Log(2, $"Handshake FFI {nombre}: {campos}/{campos} callbacks no nulos recibidos");
        else
            Log(4, $"Handshake FFI {nombre}: {nulos.Count} de {campos} callbacks NULOS en índices [{string.Join(",", nulos)}]");
    }

    /// <summary>
    /// Error de script (Debug.LogError/LogException o excepción de un
    /// MonoBehaviour): nivel 5, distinto del 4 de diagnóstico interno
    /// de la fachada. Solo este origen pausa Play con Error Pause,
    /// como en Unity; los ERROR del motor/renderer se ven en la
    /// Consola pero no pausan.
    /// </summary>
    public static void LogScriptError(string message) => Log(5, message);

    public static void Log(int level, string message)
    {
        if (_logMessage is null)
        {
            return;
        }

        IntPtr ptr = Marshal.StringToCoTaskMemUTF8(message);
        try
        {
            _logMessage(level, ptr);
        }
        finally
        {
            Marshal.FreeCoTaskMem(ptr);
        }
    }

    /// <summary>
    /// Carga (o sustituye) el ensamblado de scripts del proyecto
    /// abierto, compilado por el motor contra esta fachada. Devuelve
    /// 0 si cargó; -1 y el motivo en el registro si no.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "LoadScriptAssembly")]
    public static int LoadScriptAssembly(IntPtr pathUtf8)
    {
        try
        {
            string? path = Marshal.PtrToStringUTF8(pathUtf8);
            if (string.IsNullOrEmpty(path))
            {
                Log(4, "LoadScriptAssembly falló: la ruta del ensamblado es nula o vacía.");
                return -1;
            }

            lock (_sync)
            {
                // La caché puede contener tipos (o fallos) del proyecto anterior.
                _typeCache.Clear();
                _unresolvedReported.Clear();

                // Los huéspedes y el reloj de Unity del proyecto anterior no sobreviven al cambio.
                // ResetAll ya vacía _instances y su índice; se repite
                // explícito para que LoadScriptAssembly no dependa de
                // ese detalle interno si ResetAll cambia.
                GlassEngine.Core.Hosting.MonoBehaviourHost.ResetAll();
                VaciarRegistroInstancias();
                UnityEngine.Time.Reset();

                // Antes de cargar: la dependencia de la fachada se
                // resuelve por el respaldo registrado.
                RegistrarResolucionPorNombre();
                try
                {
                    // Contexto por defecto, desde bytes: identidad
                    // única para la resolución por nombre (PS-7) y sin
                    // mapear el archivo (recompilar lo sobrescribe).
                    byte[] bytes = System.IO.File.ReadAllBytes(
                        System.IO.Path.GetFullPath(path));
                    Assembly assembly = AssemblyLoadContext.Default.LoadFromStream(
                        new System.IO.MemoryStream(bytes));
                    _projectAssembly = assembly;
                    Type[] cargables = TiposCargables(assembly);
                    Assembly fachada = typeof(RuntimeBridge).Assembly;
                    string refFachada = assembly.GetReferencedAssemblies()
                        .FirstOrDefault(a => a.Name == "GlassEngine.Core")?.Version?.ToString() ?? "sin referencia";
                    Log(2, $"Ensamblado de scripts '{assembly.GetName().Name}': {cargables.Length} tipos cargables (referencia GlassEngine.Core v{refFachada}; fachada cargada v{fachada.GetName().Version} MVID {fachada.ManifestModule.ModuleVersionId} desde {fachada.Location}).");
                    if (cargables.Length == 0)
                        Log(4, $"Ensamblado de scripts '{assembly.GetName().Name}' SIN tipos cargables: ninguna clase del proyecto resolverá. Si no salió 'Tipos no cargables' con motivos, el DLL compilado está vacío (sin Compile efectivos); si salió, la referencia de fachada no coincide con la cargada.");
                    // Ganchos [RuntimeInitializeOnLoadMethod] del proyecto
                    // y de la fachada: se recogen al cargar y el motor los
                    // dispara con RunRuntimeInitHooks en cada momento.
                    GlassEngine.Core.Hosting.RuntimeInitHooks.Recolectar(assembly);
                    GlassEngine.Core.Hosting.RuntimeInitHooks.Recolectar(typeof(RuntimeBridge).Assembly);
                    return 0;
                }
                catch
                {
                    throw;
                }
            }
        }
        catch (Exception ex)
        {
            Log(4, $"LoadScriptAssembly falló: {ex.Message}");
            return -1;
        }
    }

    // Interruptor del huésped de MonoBehaviour: GLASS_MONOBEHAVIOUR_HOST=0
    // lo apaga y los scripts de Unity vuelven a no resolverse.
    private static readonly bool s_monoBehaviourHostEnabled =
        Environment.GetEnvironmentVariable("GLASS_MONOBEHAVIOUR_HOST") != "0";

    private static bool IsHostableMonoBehaviour(Type type) =>
        s_monoBehaviourHostEnabled
        && typeof(UnityEngine.MonoBehaviour).IsAssignableFrom(type)
        && !type.IsAbstract
        && !type.ContainsGenericParameters;

    [UnmanagedCallersOnly(EntryPoint = "CreateScriptInstance")]
    public static int CreateScriptInstance(ulong entityId, IntPtr typeNameUtf8)
    {
        string? typeName = Marshal.PtrToStringUTF8(typeNameUtf8);
        if (string.IsNullOrWhiteSpace(typeName))
        {
            Log(4, "CreateScriptInstance falló: typeName vacío.");
            return -1;
        }
        // Export clásico: ocurrencia 0 y generación vigente.
        return CrearInstanciaScript(entityId, typeName, occurrence: 0, _generacionActual);
    }

    /// <summary>
    /// Export opcional nuevo (generación de escena): como
    /// CreateScriptInstance pero con ocurrencia y generación
    /// exactas. Devuelve el handle (&gt;= 1) o -1 si no se creó
    /// (clase no resuelta, teardown en curso o error ya logueado).
    /// Un binario Rust anterior no lo llama y el clásico sigue
    /// valiendo; uno nuevo lo resuelve de forma tolerante.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "CreateScriptInstanceEx")]
    public static int CreateScriptInstanceEx(
        ulong entityId, IntPtr typeNameUtf8, uint occurrence, ulong generation)
    {
        string? typeName = Marshal.PtrToStringUTF8(typeNameUtf8);
        if (string.IsNullOrWhiteSpace(typeName))
        {
            Log(4, "CreateScriptInstanceEx falló: typeName vacío.");
            return -1;
        }
        return CrearInstanciaScript(entityId, typeName, occurrence, generation);
    }

    internal static int CrearInstanciaScript(
        ulong entityId, string typeName, uint occurrence, ulong generation)
    {
        // Guarda de teardown: en mitad de una destrucción no nace
        // ninguna instancia (un OnDestroy que pide scripts de la
        // escena que muere recibe -1, no una resurrección).
        if (EnTeardown)
            return -1;

        // Clave de una generación ya superada: es de una escena
        // muerta. Crearla duplicaría la instancia que GetComponent
        // materializa bajo la generación vigente.
        if (generation < _generacionActual)
        {
            Log(4, $"CreateScriptInstance rechazado: '{typeName}' entidad {entityId} generación {generation} < vigente {_generacionActual}.");
            return -1;
        }

        Type? type = ResolveType(typeName);
        bool esGlass = type is not null
            && typeof(GlassBehaviour).IsAssignableFrom(type) && !type.IsAbstract;
        bool esHuesped = type is not null && IsHostableMonoBehaviour(type);
        if (type is null || (!esGlass && !esHuesped))
        {
            // El error se emite una sola vez por clase: una escena
            // puede tener cientos de entidades con la misma clase no
            // resuelta y el registro quedaba inundado (defecto D4).
            bool shouldLog;
            lock (_sync)
            {
                shouldLog = _unresolvedReported.Add(typeName);
            }
            if (shouldLog)
            {
                // Distinguir «no existe» de «existe pero no alojable»:
                // lo segundo apunta a fachada duplicada/vieja (la base
                // MonoBehaviour sería de otra copia) o a clase abstracta.
                string detalle = type is null
                    ? "no se encontró el tipo en ningún ensamblado cargado"
                    : $"tipo encontrado ({type.FullName}, ensamblado {type.Assembly.GetName().Name}, base {type.BaseType?.FullName ?? "?"}, abstracta={type.IsAbstract}, huésped={(s_monoBehaviourHostEnabled ? "activo" : "apagado")}) pero no es GlassBehaviour ni MonoBehaviour alojable";
                Log(4, $"CreateScriptInstance falló: No se pudo resolver la clase GlassBehaviour ni MonoBehaviour '{typeName}': {detalle}.");
            }
            return -1;
        }

        // Identidad exacta con la clase canónica del tipo resuelto:
        // «Foo» y «Ns.Foo» son la misma instancia; otra ocurrencia
        // u otra generación, otra instancia.
        string claseCanonica = type.FullName ?? typeName;
        var clave = (entityId, claseCanonica, occurrence, generation);

        // Dedupe O(1) por índice: la fachada puede haber
        // materializado ya la instancia (GetComponent sobre un clon
        // antes de la reconciliación); la reconciliación reutiliza
        // el handle y le aplica su sobre.
        lock (_sync)
        {
            if (_indiceInstancias.TryGetValue(clave, out int existente)
                && _instances.ContainsKey(existente))
                return existente;
        }

        GlassBehaviour instance;
        if (esGlass)
        {
            try
            {
                instance = (GlassBehaviour)Activator.CreateInstance(type)!;
            }
            catch (Exception ex)
            {
                Log(4, $"CreateScriptInstance falló al instanciar '{typeName}': {ex.Message}");
                return -1;
            }
        }
        else
        {
            try
            {
                // D1: el huésped instancia el MonoBehaviour del usuario y es
                // lo que vive en _instances.
                instance = new GlassEngine.Core.Hosting.MonoBehaviourHost(type);
            }
            catch (Exception ex)
            {
                // D2: el constructor del usuario llega envuelto en TargetInvocationException.
                var inner = ex is TargetInvocationException && ex.InnerException is not null ? ex.InnerException : ex;
                Log(4, $"CreateScriptInstance falló al instanciar '{typeName}': {inner.Message}");
                return -1;
            }
        }

        instance.EntityId = entityId;
        instance.ClassName = claseCanonica;
        instance.Occurrence = occurrence;
        instance.Generation = generation;

        int handle;
        lock (_sync)
        {
            // Re-comprobar bajo cerrojo: otra creación simultánea de
            // la misma clave pudo ganar mientras se instanciaba; la
            // perdedora no se registra ni despierta.
            if (_indiceInstancias.TryGetValue(clave, out int ganador)
                && _instances.ContainsKey(ganador))
                return ganador;
            handle = _nextHandle++;
            _instances[handle] = instance;
            _indiceInstancias[clave] = handle;
            RegistrarHandleEntidad(handle, entityId);
            if (generation > _generacionActual)
                _generacionActual = generation;
        }

        try
        {
            // Registrada ANTES de Awake: un Awake que reentra
            // pidiendo su propio componente (GetComponent ->
            // MaterializarScripts) encuentra esta misma instancia
            // por el índice en vez de crear una segunda. En un
            // huésped, Awake solo enlaza (D3): el del usuario corre
            // en el siguiente BeginFrame.
            instance.Awake();
        }
        catch (Exception ex)
        {
            // Una excepción en Awake() no puede cruzar [UnmanagedCallersOnly]:
            // CoreCLR la trataría como fail-fast y mataría el proceso. Como en
            // Update y OnDestroy: se loguea y la instancia se
            // desregistra en bloque (handle e índice).
            Log(4, $"CreateScriptInstance falló en Awake de '{typeName}': {ex.Message}");
            lock (_sync)
            {
                _instances.Remove(handle);
                QuitarHandleEntidad(handle, entityId);
                if (_indiceInstancias.TryGetValue(clave, out int registrado)
                    && registrado == handle)
                    _indiceInstancias.Remove(clave);
            }
            instance.Destruido = true;
            if (instance is GlassEngine.Core.Hosting.MonoBehaviourHost huespedFallido)
            {
                // Desenganchar el enlace parcial sin callbacks de
                // usuario (su Awake ni llegó a correr).
                try { huespedFallido.DestruirEnBloque(); }
                catch { /* ya logueado el fallo de Awake */ }
                var setFallido = new System.Collections.Generic.HashSet<
                    GlassEngine.Core.Hosting.MonoBehaviourHost> { huespedFallido };
                GlassEngine.Core.Hosting.MonoBehaviourRegistry.LimpiarEnBloque(setFallido);
                GlassEngine.Core.Hosting.MonoBehaviourHost.LimpiarPendientesEnBloque(setFallido);
            }
            return -1;
        }

        // Sin log por instancia: miles de líneas con flush por
        // escritura congelaban Play/Stop en escenas grandes.
        return handle;
    }

    /// <summary>Clave de identidad exacta de una instancia registrada.</summary>
    private static (ulong EntityId, string Clase, uint Occurrence, ulong Generation)
        ClaveDe(GlassBehaviour instancia)
        => (instancia.EntityId, instancia.ClassName, instancia.Occurrence, instancia.Generation);

    /// <summary>
    /// Reconstruye el índice de identidad desde _instances en
    /// bloque (tras purga/teardown/re-sellado). Llamar con _sync o
    /// en un punto sin creaciones concurrentes.
    /// </summary>
    private static void ReconstruirIndiceInstancias()
    {
        _indiceInstancias.Clear();
        _handlesPorEntidad.Clear();
        _handlesIndexados = 0;
        foreach (KeyValuePair<int, GlassBehaviour> par in _instances)
        {
            if (par.Value.ClassName.Length > 0)
                _indiceInstancias[ClaveDe(par.Value)] = par.Key;
            RegistrarHandleEntidad(par.Key, par.Value.EntityId);
        }
    }

    /// <summary>Alta en el índice por entidad. Llamar con _sync.</summary>
    private static void RegistrarHandleEntidad(int handle, ulong entityId)
    {
        if (!_handlesPorEntidad.TryGetValue(entityId, out HashSet<int>? handles))
        {
            handles = new HashSet<int>();
            _handlesPorEntidad[entityId] = handles;
        }
        if (handles.Add(handle))
            _handlesIndexados++;
    }

    /// <summary>Baja del índice por entidad. Llamar con _sync.</summary>
    private static void QuitarHandleEntidad(int handle, ulong entityId)
    {
        if (_handlesPorEntidad.TryGetValue(entityId, out HashSet<int>? handles)
            && handles.Remove(handle))
        {
            _handlesIndexados--;
            if (handles.Count == 0)
                _handlesPorEntidad.Remove(entityId);
        }
    }

    /// <summary>
    /// Índice por entidad listo para leer: si el conteo no cuadra
    /// con _instances se reconstruye en bloque una vez. Llamar con
    /// _sync.
    /// </summary>
    private static void AsegurarIndiceEntidad()
    {
        if (_handlesIndexados != _instances.Count)
            ReconstruirIndiceInstancias();
    }

    /// <summary>
    /// Vacía _instances y su índice en bloque marcando las
    /// instancias destruidas (ResetAll/LoadScriptAssembly: los
    /// tipos pertenecen al ensamblado viejo y no reciben callbacks).
    /// </summary>
    internal static void VaciarRegistroInstancias()
    {
        lock (_sync)
        {
            foreach (GlassBehaviour instancia in _instances.Values)
                instancia.Destruido = true;
            _instances.Clear();
            _indiceInstancias.Clear();
            _handlesPorEntidad.Clear();
            _handlesIndexados = 0;
            // Las instancias StateMachineBehaviour pertenecen al mismo
            // ensamblado/generación: se reconstruyen al siguiente uso.
            _smbRegistros.Clear();
            _smbClasesInvalidas.Clear();
            _smbAvisosCampos.Clear();
        }
    }

    /// <summary>
    /// Aplica el sobre JSON (UTF-8, terminado en nulo) de un script de
    /// Unity alojado (D16). Códigos: 0 = aplicado; 1 = la instancia no es
    /// un huésped (nada que aplicar); -1 = handle desconocido o huésped
    /// sin enlazar; -2 = JSON inválido o error interno (ya logueado);
    /// -3 = el Awake del usuario ya corrió.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ApplyScriptData")]
    public static int ApplyScriptData(int handle, IntPtr jsonUtf8)
    {
        try
        {
            GlassBehaviour? instance;
            lock (_sync)
            {
                if (!_instances.TryGetValue(handle, out instance))
                {
                    return -1;
                }
            }

            if (instance is not GlassEngine.Core.Hosting.MonoBehaviourHost host)
            {
                return 1;
            }

            // Puntero nulo = entrada vacía: el host la rechaza como JSON inválido.
            string? json = Marshal.PtrToStringUTF8(jsonUtf8);
            byte[] bytes = json is null ? Array.Empty<byte>() : System.Text.Encoding.UTF8.GetBytes(json);
            return host.ApplyScriptData(bytes);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"ApplyScriptData falló en el handle {handle}: {ex.Message}");
            return -2;
        }
    }

    // Convención de búfer para los exports que devuelven texto:
    // devuelven los bytes UTF-8 que necesita el JSON; si el búfer del
    // llamante no cabe, no escriben nada y el llamante repite la
    // llamada con el tamaño devuelto.
    private static int EscribirUtf8EnBufer(string texto, IntPtr bufer, int capacidad)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(texto);
        if (bufer != IntPtr.Zero && capacidad >= bytes.Length)
        {
            Marshal.Copy(bytes, 0, bufer, bytes.Length);
        }
        return bytes.Length;
    }

    /// <summary>
    /// Describe una clase de script (campos serializables + atributos
    /// de Unity) como JSON, para que el Inspector la pinte. Códigos:
    /// &gt;0 = bytes del JSON (escritos si el búfer cabía); -1 = clase
    /// no encontrada; -2 = no es un MonoBehaviour; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DescribeScriptClass")]
    public static int DescribeScriptClass(IntPtr classNameUtf8, IntPtr bufer, int capacidad)
    {
        try
        {
            string? nombre = Marshal.PtrToStringUTF8(classNameUtf8);
            if (string.IsNullOrWhiteSpace(nombre))
            {
                return -1;
            }
            Type? tipo = ResolveType(nombre);
            if (tipo is null)
            {
                return -1;
            }
            if (!typeof(UnityEngine.MonoBehaviour).IsAssignableFrom(tipo))
            {
                return -2;
            }
            string json = GlassEngine.Core.Hosting.ScriptDescriptors.DescribirClase(tipo);
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"DescribeScriptClass falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Carga un activo por Resources.Load (PS-1B) para la herramienta
    /// MCP glass_resources_load y devuelve un snapshot JSON de la
    /// instancia. Códigos como DescribeScriptClass: >0 = bytes del
    /// JSON (escritos si el búfer cabía); -1 = no encontrado;
    /// -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ResourcesLoad")]
    public static int ResourcesLoad(IntPtr pathUtf8, IntPtr bufer, int capacidad)
    {
        try
        {
            string? ruta = Marshal.PtrToStringUTF8(pathUtf8);
            if (string.IsNullOrWhiteSpace(ruta))
            {
                return -3;
            }
            UnityEngine.Object? activo = UnityEngine.CargadorRecursos.Cargar(ruta, typeof(UnityEngine.ScriptableObject));
            if (activo is null)
            {
                return -1;
            }
            return EscribirUtf8EnBufer(SnapshotRecurso(activo), bufer, capacidad);
        }
        catch
        {
            return -3;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_instance_id (PS-3): el
    /// GetInstanceID() real de la fachada para la entidad dada (lo
    /// asigna en esta primera consulta si aún no tenía). La app
    /// valida antes que la entidad exista en la escena.
    /// int.MinValue = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "GetInstanceIdForEntity")]
    public static int GetInstanceIdForEntity(ulong entityId)
    {
        try
        {
            return UnityEngine.GameObject.GetOrCreateConNombreReal(entityId).GetInstanceID();
        }
        catch
        {
            return int.MinValue;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_instantiate (PS-3):
    /// clona la entidad por el Object.Instantiate real de la fachada
    /// (con padre si useParent != 0; parentId 0 con useParent =
    /// raíz). Devuelve el EntityId de la raíz copia, o 0 si el clon
    /// falló o lanzó.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "InstantiateEntity")]
    public static ulong InstantiateEntity(ulong entityId, ulong parentId, int useParent)
    {
        try
        {
            UnityEngine.GameObject go = UnityEngine.GameObject.GetOrCreateConNombreReal(entityId);
            UnityEngine.Object clon;
            if (useParent != 0)
            {
                UnityEngine.Transform? padre = parentId == 0
                    ? null
                    : UnityEngine.GameObject.GetOrCreateConNombreReal(parentId).transform;
                clon = UnityEngine.Object.Instantiate(go, padre);
            }
            else
            {
                clon = UnityEngine.Object.Instantiate(go);
            }
            return (clon as UnityEngine.GameObject)?.EntityId ?? 0;
        }
        catch
        {
            return 0;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_script_inspect: inspección
    /// genérica por reflexión de los scripts vivos de una entidad
    /// (campos/propiedades y vigilancia de eventos C#), como mirar el
    /// Inspector en Play. La consulta viaja en JSON
    /// ({script,path,event,action}); misma convención de búfer que
    /// DescribeScriptClass; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ScriptInspect")]
    public static int ScriptInspect(ulong entityId, IntPtr queryUtf8, IntPtr bufer, int capacidad)
    {
        try
        {
            string query = Marshal.PtrToStringUTF8(queryUtf8) ?? "{}";
            string json = GlassEngine.Core.Hosting.ScriptInspect.Inspect(entityId, query);
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"ScriptInspect falló: {ex}");
            return -3;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_lightprobes_info (PS-5):
    /// reconstruye la estructura por la fachada real
    /// (LightProbes.Tetrahedralize) y devuelve el estado medido del
    /// registro en JSON ({count, tetrahedra}). Códigos como los
    /// vecinos: &gt;0 = bytes del JSON; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "LightProbesInfo")]
    public static int LightProbesInfo(IntPtr bufer, int capacidad)
    {
        try
        {
            // Reconstruye por la fachada real antes de medir el estado.
            UnityEngine.LightProbes.Tetrahedralize();

            string json = System.Text.Json.JsonSerializer.Serialize(new System.Collections.Generic.Dictionary<string, object?>
            {
                ["count"] = UnityEngine.LightProbes.count,
                ["tetrahedra"] = LightProbesTetrahedraCountNative()
            });

            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"LightProbesInfo falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_screenshot_probe (PS-6):
    /// ejercita por la fachada real la receta completa de miniatura de
    /// NeoFPS GetScreenshot (CaptureScreenshotAsTexture, escalado a 256x256
    /// con RenderTexture, ReadPixels y Compress) y devuelve en JSON los
    /// hechos medidos de la captura y de la miniatura. Códigos como los
    /// vecinos: &gt;0 = bytes del JSON; -3 = error interno. Sin frame
    /// publicado devuelve {"ok":false,"motivo":"sin frame publicado"} sin
    /// lanzar. El host lo invoca dos veces por la convención de búfer
    /// (medir y escribir): la sonda es idempotente, no altera el slot de
    /// captura, y la secuencia devuelta es la de la segunda llamada.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ScreenshotProbe")]
    public static int ScreenshotProbe(IntPtr bufer, int capacidad)
    {
        UnityEngine.Texture2D? captura = null;
        UnityEngine.RenderTexture? rt = null;
        bool objetivoRestaurado = true;
        try
        {
            // El tamaño autoritativo es el de la textura capturada: del
            // puente solo se usa la secuencia, así que ancho y alto se
            // descartan aquí.
            if (!CaptureScreenSizeNative(out _, out _, out long secuencia))
            {
                return EscribirUtf8EnBufer(
                    "{\"ok\":false,\"motivo\":\"sin frame publicado\"}", bufer, capacidad);
            }

            captura = UnityEngine.ScreenCapture.CaptureScreenshotAsTexture();
            if (captura == null)
            {
                return EscribirUtf8EnBufer(
                    "{\"ok\":false,\"motivo\":\"sin frame publicado\"}", bufer, capacidad);
            }

            // 1. Medir la captura antes de escalar (Reinitialize la
            // reutiliza después como miniatura).
            int captureWidth = captura.width;
            int captureHeight = captura.height;

            UnityEngine.Color32[] pixeles = captura.GetPixels32();
            long sumaR = 0, sumaG = 0, sumaB = 0, sumaA = 0;
            foreach (var p in pixeles)
            {
                sumaR += p.r;
                sumaG += p.g;
                sumaB += p.b;
                sumaA += p.a;
            }
            long n = pixeles.Length;
            int[] media = n > 0
                ? new[] { (int)(sumaR / n), (int)(sumaG / n), (int)(sumaB / n), (int)(sumaA / n) }
                : new int[4];

            // Fila 0 = abajo (convención Texture2D).
            int[] abajoIzquierda = Muestra255(captura.GetPixel(0, 0));
            int[] abajoDerecha = Muestra255(captura.GetPixel(captureWidth - 1, 0));
            int[] arribaIzquierda = Muestra255(captura.GetPixel(0, captureHeight - 1));
            int[] arribaDerecha = Muestra255(captura.GetPixel(captureWidth - 1, captureHeight - 1));
            int[] centro = Muestra255(captura.GetPixel(captureWidth / 2, captureHeight / 2));

            // 2. Receta exacta de NeoFPS GetScreenshot: dibujar la captura
            // escalada en un RenderTexture de 256x256 y releerla sobre la
            // misma textura, que Reinitialize convierte en la miniatura.
            rt = new UnityEngine.RenderTexture(256, 256, 0);
            objetivoRestaurado = false;
            UnityEngine.Graphics.SetRenderTarget(rt);
            UnityEngine.GL.LoadPixelMatrix(0, 1, 1, 0);
            UnityEngine.GL.Clear(true, true, UnityEngine.Color.clear);
            UnityEngine.Graphics.DrawTexture(new UnityEngine.Rect(0, 0, 1, 1), captura);
            captura.Reinitialize(256, 256);
            captura.ReadPixels(new UnityEngine.Rect(0, 0, 256, 256), 0, 0);
            captura.Compress(false);
            UnityEngine.Graphics.SetRenderTarget((UnityEngine.RenderTexture)null);
            objetivoRestaurado = true;

            // 3. Medir la miniatura.
            byte[] crudos = captura.GetRawTextureData();
            ulong hash = 14695981039346656037UL;
            unchecked
            {
                foreach (byte b in crudos)
                {
                    hash ^= b;
                    hash *= 1099511628211UL;
                }
            }

            // 4. JSON de hechos medidos.
            string json = System.Text.Json.JsonSerializer.Serialize(new System.Collections.Generic.Dictionary<string, object?>
            {
                ["ok"] = true,
                ["capture_width"] = captureWidth,
                ["capture_height"] = captureHeight,
                ["secuencia"] = secuencia,
                ["media"] = media,
                ["esquina_abajo_izquierda"] = abajoIzquierda,
                ["esquina_abajo_derecha"] = abajoDerecha,
                ["esquina_arriba_izquierda"] = arribaIzquierda,
                ["esquina_arriba_derecha"] = arribaDerecha,
                ["centro"] = centro,
                ["thumbnail_width"] = captura.width,
                ["thumbnail_height"] = captura.height,
                ["thumbnail_format"] = captura.format.ToString(),
                ["thumbnail_raw_bytes"] = crudos.Length,
                ["thumbnail_hash_fnv1a64"] = hash.ToString("x16")
            });

            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"ScreenshotProbe falló: {ex.Message}");
            return -3;
        }
        finally
        {
            // 5. Limpieza, también si la receta lanzó a mitad. Un fallo
            // aquí se registra y no tapa el resultado ya calculado.
            try
            {
                if (!objetivoRestaurado)
                {
                    UnityEngine.Graphics.SetRenderTarget((UnityEngine.RenderTexture)null);
                }
                if (rt != null)
                {
                    UnityEngine.Object.DestroyImmediate(rt);
                }
                if (captura != null)
                {
                    UnityEngine.Object.DestroyImmediate(captura);
                }
            }
            catch (Exception ex)
            {
                Log(3, $"ScreenshotProbe: la limpieza de texturas falló: {ex.Message}");
            }
        }
    }

    /// <summary>
    /// Convierte un Color de canales float a [r,g,b,a] enteros 0-255
    /// (redondeo al más cercano, recortado al rango) para el JSON de
    /// ScreenshotProbe.
    /// </summary>
    private static int[] Muestra255(UnityEngine.Color c)
    {
        static int Canal(float v) => Math.Clamp((int)Math.Round(v * 255f), 0, 255);
        return new[] { Canal(c.r), Canal(c.g), Canal(c.b), Canal(c.a) };
    }

    /// <summary>Componente sonda privado de DestroyImmediateProbe: cuenta sus OnDestroy.</summary>
    private sealed class SondaDestroyImmediateComponente : UnityEngine.MonoBehaviour
    {
        public SondaDestroyImmediateComponente() { }
        public static int OnDestroyCount;
        public override void OnDestroy() => OnDestroyCount++;
    }

    /// <summary>ScriptableObject sonda privado de DestroyImmediateProbe: cuenta sus OnDestroy.</summary>
    private sealed class SondaDestroyImmediateDatos : UnityEngine.ScriptableObject
    {
        public SondaDestroyImmediateDatos() { }
        public static int OnDestroyCount;
        public override void OnDestroy() => OnDestroyCount++;
    }

    /// <summary>
    /// Export para la herramienta MCP glass_destroy_immediate_probe
    /// (paquete P-A): ejercita el mecanismo real de
    /// Object.DestroyImmediate (GameObject, Component, ScriptableObject,
    /// Transform protegido, doble destrucción) y devuelve los hechos
    /// medidos en JSON. Sin argumentos. Códigos como los vecinos:
    /// &gt;0 = bytes del JSON; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DestroyImmediateProbe")]
    public static int DestroyImmediateProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            SondaDestroyImmediateComponente.OnDestroyCount = 0;
            SondaDestroyImmediateDatos.OnDestroyCount = 0;

            var go = new UnityEngine.GameObject("DestroyImmediateProbe");
            ulong entityId = go.EntityId;
            bool findBefore = UnityEngine.GameObject.Find("DestroyImmediateProbe") is not null;

            var comp = go.AddComponent<SondaDestroyImmediateComponente>();
            var datos = UnityEngine.ScriptableObject.CreateInstance<SondaDestroyImmediateDatos>();

            UnityEngine.Object.DestroyImmediate(comp);
            bool compOnDestroy = SondaDestroyImmediateComponente.OnDestroyCount > 0;
            bool compGetComponentAfter = go.GetComponent<SondaDestroyImmediateComponente>() is not null;
            bool compBoolAfter = (bool)comp;

            UnityEngine.Object.DestroyImmediate(datos);
            bool soOnDestroy = SondaDestroyImmediateDatos.OnDestroyCount > 0;
            bool soBoolAfter = (bool)datos;

            UnityEngine.Object.DestroyImmediate(go);
            bool findAfter = UnityEngine.GameObject.Find("DestroyImmediateProbe") is not null;
            ulong entityIdAfter = go.EntityId;
            bool goBoolAfter = (bool)go;

            // Doble destrucción: no debe lanzar ni volver a subir contadores.
            UnityEngine.Object.DestroyImmediate(go);
            UnityEngine.Object.DestroyImmediate(datos);
            bool doubleDestroyNoop =
                SondaDestroyImmediateComponente.OnDestroyCount == 1 &&
                SondaDestroyImmediateDatos.OnDestroyCount == 1;

            // Transform protegido: Unity no permite destruirlo directamente.
            var go2 = new UnityEngine.GameObject("DestroyImmediateProbeTransform");
            UnityEngine.Object.DestroyImmediate(go2.transform);
            bool transformSurvives = go2.transform is not null && (bool)go2.transform;
            UnityEngine.Object.DestroyImmediate(go2);

            string json = System.Text.Json.JsonSerializer.Serialize(new System.Collections.Generic.Dictionary<string, object?>
            {
                ["ok"] = true,
                ["entity_id"] = entityId,
                ["find_before"] = findBefore,
                ["comp_ondestroy"] = compOnDestroy,
                ["comp_getcomponent_after"] = compGetComponentAfter,
                ["comp_bool_after"] = compBoolAfter,
                ["so_ondestroy"] = soOnDestroy,
                ["so_bool_after"] = soBoolAfter,
                ["find_after"] = findAfter,
                ["entity_id_after"] = entityIdAfter,
                ["go_bool_after"] = goBoolAfter,
                ["double_destroy_noop"] = doubleDestroyNoop,
                ["transform_survives"] = transformSurvives,
            });

            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"DestroyImmediateProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>Componente sonda privado de LifecycleProbe: cuenta el ciclo mágico.</summary>
    private sealed class SondaCicloVidaComponente : UnityEngine.MonoBehaviour
    {
        public SondaCicloVidaComponente() { }
        public static int AwakeCount;
        public static int OnEnableCount;
        public static int OnDisableCount;
        public static int OnDestroyCount;
        public int valor;
        public int pasosCorrutina;
        public SondaCicloVidaComponente? referenciaInterna;
        public UnityEngine.GameObject? referenciaExterna;

        public System.Collections.IEnumerator RutinaSonda()
        {
            pasosCorrutina++;
            yield return null;
            pasosCorrutina++;
        }

        // Métodos mágicos privados estilo Unity (ocultan los virtuales):
        // el despacho debe encontrar la declaración más derivada.
        private void Awake() => AwakeCount++;
        private void OnEnable() => OnEnableCount++;
        private void OnDisable() => OnDisableCount++;
        private new void OnDestroy() => OnDestroyCount++;
    }

    /// <summary>
    /// Export para la herramienta MCP glass_lifecycle_probe (PS-7):
    /// ejercita el ciclo de vida de MonoBehaviour añadidos por código
    /// (Awake/OnEnable síncronos en AddComponent, diferidos en objeto
    /// inactivo, enabled/SetActive, OnDestroy del subárbol) y el
    /// clonado de Instantiate con remapeo de referencias internas.
    /// Devuelve los hechos medidos en JSON, incluido isPlaying: fuera
    /// de Play los contadores quedan a cero, como en Unity. Códigos
    /// como los vecinos: &gt;0 = bytes del JSON; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "LifecycleProbe")]
    public static int LifecycleProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            SondaCicloVidaComponente.AwakeCount = 0;
            SondaCicloVidaComponente.OnEnableCount = 0;
            SondaCicloVidaComponente.OnDisableCount = 0;
            SondaCicloVidaComponente.OnDestroyCount = 0;

            bool isPlaying = UnityEngine.Application.isPlaying;

            // AddComponent en objeto activo: Awake + OnEnable en el acto.
            var go = new UnityEngine.GameObject("LifecycleProbe");
            var comp = go.AddComponent<SondaCicloVidaComponente>();
            int awakeTrasAdd = SondaCicloVidaComponente.AwakeCount;
            int onEnableTrasAdd = SondaCicloVidaComponente.OnEnableCount;

            comp.enabled = false;
            int onDisableTrasEnabled = SondaCicloVidaComponente.OnDisableCount;
            comp.enabled = true;
            go.SetActive(false);
            int onDisableTrasSetActive = SondaCicloVidaComponente.OnDisableCount;
            go.SetActive(true);
            int onEnableTrasReactivar = SondaCicloVidaComponente.OnEnableCount;

            // Objeto inactivo: Awake diferido hasta activarlo.
            var goInactivo = new UnityEngine.GameObject("LifecycleProbeInactivo");
            goInactivo.SetActive(false);
            int awakeAntesInactivo = SondaCicloVidaComponente.AwakeCount;
            goInactivo.AddComponent<SondaCicloVidaComponente>();
            int awakeEnInactivo = SondaCicloVidaComponente.AwakeCount - awakeAntesInactivo;
            goInactivo.SetActive(true);
            int awakeAlActivar = SondaCicloVidaComponente.AwakeCount - awakeAntesInactivo;

            // Instantiate: clon con componentes de código, campos
            // copiados, referencia interna remapeada al clon y externa
            // compartida; Awake del clon antes de devolver.
            var hijo = new UnityEngine.GameObject("LifecycleProbeHijo");
            hijo.transform.SetParent(go.transform, false);
            var compHijo = hijo.AddComponent<SondaCicloVidaComponente>();
            comp.valor = 42;
            comp.referenciaInterna = compHijo;
            comp.referenciaExterna = goInactivo;
            int awakeAntesClon = SondaCicloVidaComponente.AwakeCount;
            var clon = (UnityEngine.GameObject)UnityEngine.Object.Instantiate(go);
            int awakeDelClon = SondaCicloVidaComponente.AwakeCount - awakeAntesClon;
            var compClon = clon.GetComponent<SondaCicloVidaComponente>();
            var compHijoClon = clon.transform.childCount > 0
                ? clon.transform.GetChild(0)?.gameObject.GetComponent<SondaCicloVidaComponente>()
                : null;
            bool clonTieneComponente = compClon is not null;
            bool clonValorCopiado = compClon is not null && compClon.valor == 42;
            bool clonReferenciaInternaRemapeada =
                compClon is not null && compHijoClon is not null &&
                ReferenceEquals(compClon.referenciaInterna, compHijoClon);
            bool clonReferenciaExternaCompartida =
                compClon is not null && ReferenceEquals(compClon.referenciaExterna, goInactivo);
            bool clonNombre = clon.name == "LifecycleProbe (Clone)";

            int onDestroyAntes = SondaCicloVidaComponente.OnDestroyCount;
            UnityEngine.Object.Destroy(clon);
            int onDestroyDelClon = SondaCicloVidaComponente.OnDestroyCount - onDestroyAntes;

            UnityEngine.Object.Destroy(go);
            UnityEngine.Object.Destroy(goInactivo);

            // Host de escena normal + SetActive (la vía del sobre de
            // escena): en Edit su Awake NO debe correr (solo Play o
            // [ExecuteAlways]); despertarlo en Edit inicializaba
            // managers fuera de Play y su proxy nacía sin host de
            // corrutinas (ERROR RuntimeBehaviour en Play limpio).
            var goHost = new UnityEngine.GameObject("LifecycleProbeHost");
            var hostSonda = new GlassEngine.Core.Hosting.MonoBehaviourHost(
                typeof(SondaCicloVidaComponente));
            hostSonda.EntityId = goHost.EntityId;
            hostSonda.Awake();
            int awakeAntesHost = SondaCicloVidaComponente.AwakeCount;
            hostSonda.NotifyActiveChanged(true);
            int awakeHostTrasSetActive =
                SondaCicloVidaComponente.AwakeCount - awakeAntesHost;
            hostSonda.OnDestroy();
            UnityEngine.Object.Destroy(goHost);

            // Proxy de manager añadido por código que pide corrutina
            // en el acto: en Edit devuelve null sin ERROR (despierta
            // al entrar en Play y su OnEnable/Start la pide de nuevo);
            // en Play arranca y da el primer paso síncrono.
            var goProxy = new UnityEngine.GameObject("LifecycleProbeProxy");
            var proxy = goProxy.AddComponent<SondaCicloVidaComponente>();
            var corrutinaProxy = proxy.StartCoroutine(proxy.RutinaSonda());
            bool corrutinaProxyHandleNull = corrutinaProxy is null;
            int corrutinaProxyPasos = proxy.pasosCorrutina;
            UnityEngine.Object.Destroy(goProxy);

            var contextoFachada = System.Runtime.Loader.AssemblyLoadContext.GetLoadContext(
                typeof(RuntimeBridge).Assembly);
            string json = System.Text.Json.JsonSerializer.Serialize(new System.Collections.Generic.Dictionary<string, object?>
            {
                ["ok"] = true,
                ["contexto_fachada"] = contextoFachada?.Name,
                ["contexto_fachada_coleccionable"] = contextoFachada?.IsCollectible,
                ["ensamblado_proyecto"] = _projectAssembly?.GetName().Name,
                ["contexto_proyecto"] = _projectAssembly is null
                    ? null
                    : System.Runtime.Loader.AssemblyLoadContext.GetLoadContext(_projectAssembly)?.Name,
                ["is_playing"] = isPlaying,
                ["awake_tras_add"] = awakeTrasAdd,
                ["onenable_tras_add"] = onEnableTrasAdd,
                ["ondisable_tras_enabled_false"] = onDisableTrasEnabled,
                ["ondisable_tras_setactive_false"] = onDisableTrasSetActive,
                ["onenable_tras_reactivar"] = onEnableTrasReactivar,
                ["awake_en_inactivo"] = awakeEnInactivo,
                ["awake_al_activar"] = awakeAlActivar,
                ["awake_del_clon"] = awakeDelClon,
                ["clon_tiene_componente"] = clonTieneComponente,
                ["clon_valor_copiado"] = clonValorCopiado,
                ["clon_referencia_interna_remapeada"] = clonReferenciaInternaRemapeada,
                ["clon_referencia_externa_compartida"] = clonReferenciaExternaCompartida,
                ["clon_nombre"] = clonNombre,
                ["ondestroy_del_clon"] = onDestroyDelClon,
                ["awake_host_tras_setactive"] = awakeHostTrasSetActive,
                ["corrutina_proxy_handle_null"] = corrutinaProxyHandleNull,
                ["corrutina_proxy_pasos"] = corrutinaProxyPasos,
            });

            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"LifecycleProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>Componente sonda privado de NucleoProbe: destino de Invoke.</summary>
    private sealed class SondaNucleoComponente : UnityEngine.MonoBehaviour
    {
        public SondaNucleoComponente() { }
        public int invocaciones;
        private void MetodoInvocado() => invocaciones++;
    }

    /// <summary>
    /// Export para la herramienta MCP glass_nucleo_probe (frente
    /// núcleo): ejercita los huecos de fachada núcleo a través de la
    /// fachada en vivo — GameObject.layer por el puente nativo,
    /// orden entre hermanos, root/IsChildOf, Plane, Mathf.SmoothDamp,
    /// Quaternion.Euler(Vector3), proyecciones de Camera con
    /// round-trip, RectTransform.rect/GetWorldCorners,
    /// TryGetComponent/CompareTag, TextAsset, flanco de Input y
    /// registro de Invoke — y devuelve los hechos medidos en JSON.
    /// Códigos como los vecinos: &gt;0 = bytes del JSON; -3 = error.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "NucleoProbe")]
    public static int NucleoProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            // Jerarquía y capa por el camino real.
            var padre = new UnityEngine.GameObject("NucleoProbePadre");
            var hijoA = new UnityEngine.GameObject("NucleoProbeA");
            var hijoB = new UnityEngine.GameObject("NucleoProbeB");
            var hijoC = new UnityEngine.GameObject("NucleoProbeC");
            hijoA.transform.SetParent(padre.transform, false);
            hijoB.transform.SetParent(padre.transform, false);
            hijoC.transform.SetParent(padre.transform, false);
            int indiceInicialB = hijoB.transform.GetSiblingIndex();
            hijoA.transform.SetAsLastSibling();
            int indiceAtras = hijoA.transform.GetSiblingIndex();
            int indiceBtras = hijoB.transform.GetSiblingIndex();
            hijoA.transform.SetAsFirstSibling();
            int indiceArestaurado = hijoA.transform.GetSiblingIndex();
            bool rootEsPadre = ReferenceEquals(hijoC.transform.root, padre.transform)
                || hijoC.transform.root.EntityId == padre.EntityId;
            bool isChildOf = hijoC.transform.IsChildOf(padre.transform)
                && hijoC.transform.IsChildOf(hijoC.transform)
                && !padre.transform.IsChildOf(hijoC.transform);

            hijoB.layer = 7;
            int layerLeida = hijoB.layer;
            string? layerPuente = GetEntityLayer(hijoB.EntityId);
            hijoB.layer = 99;
            int layerAcotada = hijoB.layer;
            hijoB.tag = "NucleoProbeTag";
            bool compareTag = hijoB.CompareTag("NucleoProbeTag") && !hijoB.CompareTag("Otra");
            bool tryGet = hijoB.TryGetComponent<UnityEngine.Transform>(out var tr) && tr is not null;
            bool tryGetFalso = !hijoB.TryGetComponent<UnityEngine.Camera>(out var camFalsa) && camFalsa is null;

            // Matemática.
            var plano = new UnityEngine.Plane(new UnityEngine.Vector3(0f, 1f, 0f), new UnityEngine.Vector3(0f, 2f, 0f));
            float distanciaPlano = plano.GetDistanceToPoint(new UnityEngine.Vector3(0f, 5f, 0f));
            var cercano = plano.ClosestPointOnPlane(new UnityEngine.Vector3(1f, 5f, 1f));
            bool raycastPlano = plano.Raycast(
                new UnityEngine.Ray(new UnityEngine.Vector3(0f, 5f, 0f), new UnityEngine.Vector3(0f, -1f, 0f)),
                out float enterPlano);
            float vel = 0f;
            float suavizado = UnityEngine.Mathf.SmoothDamp(0f, 10f, ref vel, 0.3f, float.PositiveInfinity, 0.016f);
            var eulerVec = UnityEngine.Quaternion.Euler(new UnityEngine.Vector3(10f, 20f, 30f));
            var eulerEsc = UnityEngine.Quaternion.Euler(10f, 20f, 30f);
            float eulerDiff = UnityEngine.Quaternion.Angle(eulerVec, eulerEsc);
            var v2 = new UnityEngine.Vector2(3f, 4f);
            UnityEngine.Vector3 v3 = v2;
            UnityEngine.Vector2 v2b = v3;

            // Camera: proyecciones con round-trip.
            var camGo = new UnityEngine.GameObject("NucleoProbeCam");
            var cam = camGo.AddComponent<UnityEngine.Camera>();
            camGo.transform.position = new UnityEngine.Vector3(0f, 0f, -10f);
            camGo.transform.rotation = UnityEngine.Quaternion.identity;
            cam.fieldOfView = 60f;
            cam.aspect = 16f / 9f;
            var centro = cam.WorldToViewportPoint(new UnityEngine.Vector3(0f, 0f, 0f));
            var vuelta = cam.ViewportToWorldPoint(centro);
            float roundTripError = (vuelta - new UnityEngine.Vector3(0f, 0f, 0f)).magnitude;
            var rayoCentro = cam.ViewportPointToRay(new UnityEngine.Vector3(0.5f, 0.5f, 0f));
            bool camaraEsBehaviour = cam is UnityEngine.Behaviour && cam.enabled && cam.isActiveAndEnabled;

            // RectTransform.
            var rtGo = new UnityEngine.GameObject("NucleoProbeRect");
            var rt = rtGo.AddComponent<UnityEngine.RectTransform>();
            rt.sizeDelta = new UnityEngine.Vector2(200f, 100f);
            rt.pivot = new UnityEngine.Vector2(0.5f, 0.5f);
            var rect = rt.rect;
            var esquinas = new UnityEngine.Vector3[4];
            rt.GetLocalCorners(esquinas);

            // TextAsset, Input, AudioSource, Invoke.
            var texto = new UnityEngine.TextAsset("hola núcleo");
            bool textAssetOk = texto.text == "hola núcleo" && texto.bytes.Length > 0;
            bool flancoConsistente = UnityEngine.Input.GetKeyDown(UnityEngine.KeyCode.Space)
                == UnityEngine.Input.GetKeyDown(UnityEngine.KeyCode.Space);
            var audio = hijoC.AddComponent<UnityEngine.AudioSource>();
            bool audioDefaults = audio.playOnAwake && audio.spatialBlend == 0f && audio.priority == 128;
            var sonda = hijoC.AddComponent<SondaNucleoComponente>();
            sonda.Invoke("MetodoInvocado", 60f);
            bool isInvoking = sonda.IsInvoking("MetodoInvocado") && sonda.IsInvoking();
            sonda.CancelInvoke("MetodoInvocado");
            bool cancelado = !sonda.IsInvoking();

            UnityEngine.Object.Destroy(padre);
            UnityEngine.Object.Destroy(camGo);
            UnityEngine.Object.Destroy(rtGo);

            string json = System.Text.Json.JsonSerializer.Serialize(new System.Collections.Generic.Dictionary<string, object?>
            {
                ["ok"] = true,
                ["is_playing"] = UnityEngine.Application.isPlaying,
                ["indice_inicial_b"] = indiceInicialB,
                ["indice_a_tras_last"] = indiceAtras,
                ["indice_b_tras_last_de_a"] = indiceBtras,
                ["indice_a_restaurado"] = indiceArestaurado,
                ["root_es_padre"] = rootEsPadre,
                ["is_child_of"] = isChildOf,
                ["layer_leida"] = layerLeida,
                ["layer_puente"] = layerPuente,
                ["layer_acotada"] = layerAcotada,
                ["compare_tag"] = compareTag,
                ["try_get"] = tryGet,
                ["try_get_falso"] = tryGetFalso,
                ["distancia_plano"] = distanciaPlano,
                ["cercano_plano"] = new[] { cercano.x, cercano.y, cercano.z },
                ["raycast_plano"] = raycastPlano,
                ["enter_plano"] = enterPlano,
                ["smoothdamp"] = suavizado,
                ["euler_diff_grados"] = eulerDiff,
                ["v2_a_v3"] = new[] { v3.x, v3.y, v3.z },
                ["v3_a_v2"] = new[] { v2b.x, v2b.y },
                ["centro_viewport"] = new[] { centro.x, centro.y, centro.z },
                ["roundtrip_error"] = roundTripError,
                ["rayo_centro_dir"] = new[] { rayoCentro.direction.x, rayoCentro.direction.y, rayoCentro.direction.z },
                ["camara_es_behaviour"] = camaraEsBehaviour,
                ["rect"] = new[] { rect.x, rect.y, rect.width, rect.height },
                ["esquina0"] = new[] { esquinas[0].x, esquinas[0].y },
                ["esquina2"] = new[] { esquinas[2].x, esquinas[2].y },
                ["textasset_ok"] = textAssetOk,
                ["flanco_consistente"] = flancoConsistente,
                ["audio_defaults"] = audioDefaults,
                ["is_invoking"] = isInvoking,
                ["invoke_cancelado"] = cancelado,
            });

            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"NucleoProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export para la herramienta MCP glass_texture2d_probe (PS-4):
    /// crea una Texture2D por la fachada real con un patrón
    /// determinista y devuelve los hechos medidos en JSON (formato,
    /// mipmap_count, tamaño y hash de los datos crudos, primer píxel
    /// del nivel 1 y si el round-trip LoadRaw/GetRaw cierra). Un
    /// formato sin diseño devuelve ok=false con su
    /// NotSupportedException declarada: es un resultado válido de la
    /// sonda, no un fallo de transporte. Códigos como los vecinos:
    /// &gt;0 = bytes del JSON; -3 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "Texture2DProbe")]
    public static int Texture2DProbe(IntPtr argsUtf8, IntPtr bufer, int capacidad)
    {
        try
        {
            string? argsTexto = Marshal.PtrToStringUTF8(argsUtf8);
            int ancho = 4;
            int alto = 4;
            string nombreFormato = "RGBA32";
            bool conMipmaps = true;

            try
            {
                using System.Text.Json.JsonDocument doc = System.Text.Json.JsonDocument.Parse(argsTexto ?? "{}");
                System.Text.Json.JsonElement raiz = doc.RootElement;
                if (raiz.TryGetProperty("width", out System.Text.Json.JsonElement elWidth))
                {
                    ancho = elWidth.GetInt32();
                }
                if (raiz.TryGetProperty("height", out System.Text.Json.JsonElement elHeight))
                {
                    alto = elHeight.GetInt32();
                }
                if (raiz.TryGetProperty("format", out System.Text.Json.JsonElement elFormat))
                {
                    nombreFormato = elFormat.GetString() ?? nombreFormato;
                }
                if (raiz.TryGetProperty("mip_chain", out System.Text.Json.JsonElement elMip))
                {
                    conMipmaps = elMip.GetBoolean();
                }
            }
            catch (Exception exParseo)
            {
                return EscribirUtf8EnBufer(
                    System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object?>
                    {
                        ["ok"] = false,
                        ["error"] = $"argumentos inválidos: {exParseo.Message}",
                    }),
                    bufer,
                    capacidad);
            }

            if (ancho < 1 || ancho > 64 || alto < 1 || alto > 64)
            {
                return EscribirUtf8EnBufer(
                    System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object?>
                    {
                        ["ok"] = false,
                        ["error"] = $"argumentos inválidos: width/height fuera de rango (1..=64), recibido width={ancho} height={alto}",
                    }),
                    bufer,
                    capacidad);
            }

            if (!Enum.TryParse<UnityEngine.TextureFormat>(nombreFormato, ignoreCase: true, out UnityEngine.TextureFormat formato))
            {
                return EscribirUtf8EnBufer(
                    System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object?>
                    {
                        ["ok"] = false,
                        ["error"] = $"formato desconocido: {nombreFormato}",
                    }),
                    bufer,
                    capacidad);
            }

            UnityEngine.Texture2D tex;
            try
            {
                tex = new UnityEngine.Texture2D(ancho, alto, formato, conMipmaps);
            }
            catch (NotSupportedException exNoSoportado)
            {
                return EscribirUtf8EnBufer(
                    System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object?>
                    {
                        ["ok"] = false,
                        ["error"] = $"NotSupportedException: {exNoSoportado.Message}",
                    }),
                    bufer,
                    capacidad);
            }

            // Rellenamos el nivel 0 con el patrón determinista de la sonda.
            UnityEngine.Color32[] texeles = new UnityEngine.Color32[ancho * alto];
            for (int y = 0; y < alto; y++)
            {
                for (int x = 0; x < ancho; x++)
                {
                    byte r = (byte)((x * 37 + y * 11) % 256);
                    byte g = (byte)((x * 13 + y * 53) % 256);
                    byte b = (byte)((x * 71 + y * 7) % 256);
                    byte a = (byte)(255 - ((x * 3 + y * 5) % 100));
                    texeles[y * ancho + x] = new UnityEngine.Color32(r, g, b, a);
                }
            }
            tex.SetPixels32(texeles);

            byte[] crudos = tex.GetRawTextureData();

            // Round-trip: reconstruimos otra textura idéntica desde los
            // bytes crudos y comparamos dato a dato y píxel a píxel.
            UnityEngine.Texture2D texReconstruida = new UnityEngine.Texture2D(ancho, alto, formato, conMipmaps);
            texReconstruida.LoadRawTextureData(crudos);
            byte[] crudosReconstruidos = texReconstruida.GetRawTextureData();

            bool datosIguales = crudos.Length == crudosReconstruidos.Length;
            if (datosIguales)
            {
                for (int i = 0; i < crudos.Length; i++)
                {
                    if (crudos[i] != crudosReconstruidos[i])
                    {
                        datosIguales = false;
                        break;
                    }
                }
            }

            // El round-trip se juzga sobre los BYTES: en los formatos
            // con pérdida (RGB565, RGBA4444, ARGB4444 y los sin alfa)
            // el píxel leído tras cargar es el valor cuantizado por el
            // propio formato, como en Unity, así que comparar píxeles
            // contra el patrón previo a la cuantización no es un
            // criterio válido. La decodificación por píxel de cada
            // formato la afirma la sonda Ps4Probe (S1 inversa).
            bool roundtrip = datosIguales;

            int[]? mip1PrimerPixel = null;
            if (tex.mipmapCount > 1)
            {
                UnityEngine.Color32 mip1 = tex.GetPixel(0, 0, 1);
                mip1PrimerPixel = new int[] { mip1.r, mip1.g, mip1.b, mip1.a };
            }

            byte[] hashCrudos = System.Security.Cryptography.SHA256.HashData(crudos);
            string hashHex = Convert.ToHexString(hashCrudos).ToLowerInvariant();

            int bytesPrefijo = Math.Min(32, crudos.Length);
            string prefijoHex = Convert.ToHexString(crudos, 0, bytesPrefijo).ToLowerInvariant();

            var resultado = new Dictionary<string, object?>
            {
                ["ok"] = true,
                ["width"] = ancho,
                ["height"] = alto,
                ["format"] = formato.ToString(),
                ["mipmap_count"] = tex.mipmapCount,
                ["raw_length"] = crudos.Length,
                ["raw_sha256"] = hashHex,
                ["raw_first32_hex"] = prefijoHex,
                ["mip1_first_pixel"] = mip1PrimerPixel,
                ["roundtrip"] = roundtrip,
            };

            return EscribirUtf8EnBufer(System.Text.Json.JsonSerializer.Serialize(resultado), bufer, capacidad);
        }
        catch
        {
            return -3;
        }
    }

    private static string SnapshotRecurso(UnityEngine.Object activo)
    {
        var campos = new System.Collections.Generic.Dictionary<string, object?>();
        foreach (System.Reflection.FieldInfo campo in activo.GetType().GetFields(
            System.Reflection.BindingFlags.Instance |
            System.Reflection.BindingFlags.Public |
            System.Reflection.BindingFlags.NonPublic))
        {
            if (campo.IsNotSerialized ||
                campo.Name.StartsWith("<", System.StringComparison.Ordinal))
            {
                continue;
            }
            object? valor;
            try
            {
                valor = campo.GetValue(activo);
            }
            catch
            {
                valor = null;
            }
            campos[campo.Name] = ValorSnapshot(valor, 0);
        }
        var raiz = new System.Collections.Generic.Dictionary<string, object?>
        {
            ["tipo"] = activo.GetType().FullName,
            ["nombre"] = activo.name,
            ["campos"] = campos,
        };
        return System.Text.Json.JsonSerializer.Serialize(raiz);
    }

    private static object? ValorSnapshot(object? valor, int profundidad)
    {
        if (valor is null)
        {
            return null;
        }
        System.Type tipo = valor.GetType();
        if (valor is string || valor is bool)
        {
            return valor;
        }
        if (valor is char caracter)
        {
            return caracter.ToString();
        }
        if (tipo.IsPrimitive)
        {
            return valor;
        }
        if (tipo.IsEnum)
        {
            return valor.ToString();
        }
        // Solo los valores con estructura se truncan por profundidad:
        // las hojas (arriba) siempre salen con su valor.
        if (profundidad > 3)
        {
            return "<" + tipo.Name + ">";
        }
        if (valor is UnityEngine.ScriptableObject)
        {
            return new System.Collections.Generic.Dictionary<string, object?>
            {
                ["$scriptable"] = tipo.FullName,
            };
        }
        if (tipo == typeof(UnityEngine.Vector2) || tipo == typeof(UnityEngine.Vector3) ||
            tipo == typeof(UnityEngine.Vector4) || tipo == typeof(UnityEngine.Quaternion))
        {
            return ComponentesSnapshot(valor, tipo, new[] { "x", "y", "z", "w" });
        }
        if (tipo == typeof(UnityEngine.Color))
        {
            return ComponentesSnapshot(valor, tipo, new[] { "r", "g", "b", "a" });
        }
        if (valor is System.Array arreglo)
        {
            var lista = new System.Collections.Generic.List<object?>();
            int n = System.Math.Min(arreglo.Length, 32);
            for (int i = 0; i < n; i++)
            {
                lista.Add(ValorSnapshot(arreglo.GetValue(i), profundidad + 1));
            }
            return lista;
        }
        if (valor is System.Collections.IList listaOrigen)
        {
            var lista = new System.Collections.Generic.List<object?>();
            int n = System.Math.Min(listaOrigen.Count, 32);
            for (int i = 0; i < n; i++)
            {
                lista.Add(ValorSnapshot(listaOrigen[i], profundidad + 1));
            }
            return lista;
        }
        return "<" + tipo.Name + ">";
    }

    private static System.Collections.Generic.Dictionary<string, object?> ComponentesSnapshot(
        object valor, System.Type tipo, string[] nombres)
    {
        var resultado = new System.Collections.Generic.Dictionary<string, object?>();
        foreach (string nombre in nombres)
        {
            System.Reflection.FieldInfo? campo = tipo.GetField(
                nombre,
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.Public);
            if (campo is not null)
            {
                resultado[nombre] = campo.GetValue(valor);
            }
        }
        return resultado;
    }

    /// <summary>
    /// Lista las clases de script alojables (proyecto + fachada) como
    /// JSON, para el menú «Añadir Componente» ([AddComponentMenu]).
    /// Misma convención de búfer que DescribeScriptClass.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ListScriptClasses")]
    public static int ListScriptClasses(IntPtr bufer, int capacidad)
    {
        try
        {
            var tipos = new List<Type>();
            var vistos = new HashSet<string>();
            void Agregar(Assembly? asm)
            {
                if (asm is null)
                    return;
                Type[] candidatos = TiposCargables(asm);
                foreach (Type t in candidatos)
                {
                    if (IsHostableMonoBehaviour(t) && vistos.Add(t.FullName ?? t.Name))
                        tipos.Add(t);
                }
            }
            Agregar(_projectAssembly);
            Agregar(typeof(RuntimeBridge).Assembly);
            string json = GlassEngine.Core.Hosting.ScriptDescriptors.ListarClases(tipos);
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"ListScriptClasses falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Invoca un método sin parámetros (público o privado) de la
    /// instancia de script de la entidad: es la vía de [ContextMenu].
    /// Códigos como InvokeButtonClick: 0 = invocado; -1 = la entidad
    /// no tiene script; -2 = método no encontrado; -3 = nombre vacío;
    /// -4 = el método lanzó (logueado).
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "InvokeScriptMethod")]
    public static int InvokeScriptMethod(ulong entityId, IntPtr methodNameUtf8)
    {
        string? nombre = Marshal.PtrToStringUTF8(methodNameUtf8);
        if (string.IsNullOrWhiteSpace(nombre))
        {
            return -3;
        }

        GlassBehaviour? target = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    target = inst;
                    break;
                }
            }
        }

        if (target is null)
        {
            Log(3, $"[ContextMenu] La entidad {entityId} no tiene script; nada que invocar ('{nombre}').");
            return -1;
        }

        var (scriptObject, scriptType) = ScriptTarget(target);
        var method = scriptType.GetMethod(
            nombre,
            BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance,
            binder: null,
            types: Type.EmptyTypes,
            modifiers: null);
        if (method is null)
        {
            Log(3, $"[ContextMenu] El script '{scriptType.Name}' no tiene un método sin parámetros llamado '{nombre}'.");
            return -2;
        }

        try
        {
            method.Invoke(scriptObject, null);
            Log(2, $"[ContextMenu] Método '{nombre}' invocado en '{scriptType.Name}' (entidad {entityId}).");
            return 0;
        }
        catch (Exception ex)
        {
            var inner = ex is TargetInvocationException && ex.InnerException is not null ? ex.InnerException : ex;
            Log(4, $"[ContextMenu] Error invocando '{nombre}' en la entidad {entityId}: {inner.Message}");
            return -4;
        }
    }

    /// <summary>
    /// Dispara los ganchos [RuntimeInitializeOnLoadMethod] del momento
    /// pedido (valor de RuntimeInitializeLoadType) y devuelve cuántos
    /// corrieron; -1 = momento inválido; -2 = error interno.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "RunRuntimeInitHooks")]
    public static int RunRuntimeInitHooks(int loadType)
    {
        try
        {
            if (!Enum.IsDefined(typeof(UnityEngine.RuntimeInitializeLoadType), loadType))
            {
                return -1;
            }
            return GlassEngine.Core.Hosting.RuntimeInitHooks.Ejecutar(
                (UnityEngine.RuntimeInitializeLoadType)loadType, Log);
        }
        catch (Exception ex)
        {
            Log(4, $"RunRuntimeInitHooks falló: {ex.Message}");
            return -2;
        }
    }

    /// <summary>
    /// Domain reload equivalente (frente 3, cierre .127): reinicia
    /// los estáticos del ensamblado del proyecto a su inicializador
    /// y quita sus suscriptores de los eventos estáticos de la
    /// fachada, como Unity al entrar/salir de Play. El motor lo
    /// llama tras el teardown de instancias y ANTES de los ganchos
    /// [RuntimeInitializeOnLoadMethod] (que pueden poblar estáticos
    /// de la sesión nueva). Devuelve campos reiniciados; 0 = sin
    /// proyecto cargado; -1 = error interno ya logueado. Mecanismo
    /// y deudas en Hosting/ResetEstaticosUsuario.cs.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ResetUserStatics")]
    public static int ResetUserStatics() => ResetUserStaticsNucleo();

    // Nucleo llamable desde C# (la sonda .152 corre este mismo
    // recorrido de produccion; el export UnmanagedCallersOnly no
    // se puede llamar directo, CS8901).
    internal static int ResetUserStaticsNucleo()
    {
        try
        {
            // .152: ciclo SO del domain reload, como Unity al
            // entrar/salir de Play: OnDisable de todos los SO
            // compartidos antes de reiniciar estáticos y OnEnable
            // después (antes de ganchos y de instanciar la escena,
            // que es cuando el motor llama a este export). Sin esto
            // un SO resuelto en Edit nunca recibía el OnEnable de
            // Play (blink solo en el primer Play).
            var soOff = UnityEngine.ScriptableObject.DeshabilitarCompartidosDomainReload(
                m => Log(4, m));
            GlassEngine.Core.Hosting.ResetEstaticosUsuario.Resultado r;
            (int Llamados, int Fallos) soOn;
            try
            {
                r = GlassEngine.Core.Hosting.ResetEstaticosUsuario.Reiniciar(
                    _projectAssembly, typeof(RuntimeBridge).Assembly, Log);
            }
            finally
            {
                // Pez .152: si el reset lanza, los SO no quedan
                // deshabilitados; la foto cerrada se habilita una
                // sola vez igualmente.
                soOn = UnityEngine.ScriptableObject.HabilitarCompartidosDomainReload(
                    soOff.Foto, m => Log(4, m));
            }
            Log(2, $"DomainReload: {_projectAssembly?.GetName().Name ?? "sin proyecto"}: {r.Tipos} tipos, {r.Campos} campos a inicializador, {r.Snapshots} snapshots de iniciales, {r.SuscriptoresLimpiados} suscriptores de fachada quitados, {r.Fallos} fallos; SO compartidos OnDisable {soOff.Foto.Count} ({soOff.Fallos} fallos), OnEnable {soOn.Llamados} ({soOn.Fallos} fallos).");
            return r.Campos;
        }
        catch (Exception ex)
        {
            Log(4, $"ResetUserStatics falló: {ex.Message}");
            return -1;
        }
    }

    /// <summary>
    /// Sonda E2E de domain reload: muta SondaDomainReload como un
    /// primer Play, corre el mismo núcleo de reset de producción y
    /// mide contador/inicializador/lista/handlers antes y después,
    /// incluido un segundo Play simulado (el handler no debe
    /// duplicar). Idempotente: empieza limpiando su propio estado
    /// porque el lector de búfer Rust la llama dos veces.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DomainReloadProbe")]
    public static int DomainReloadProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            Assembly fachada = typeof(RuntimeBridge).Assembly;
            Type sondaTipo = typeof(GlassEngine.Core.Scripts.SondaDomainReload);
            int HandlersEscena()
            {
                FieldInfo? campo = typeof(UnityEngine.SceneManagement.SceneManager)
                    .GetField("sceneLoaded", BindingFlags.Static
                        | BindingFlags.Public | BindingFlags.NonPublic);
                return campo?.GetValue(null) is Delegate d
                    ? d.GetInvocationList().Length
                    : 0;
            }

            // Estado conocido de partida (idempotencia entre llamadas).
            GlassEngine.Core.Hosting.ResetEstaticosUsuario
                .LimpiarSuscriptoresFachada(fachada, fachada, Log);
            GlassEngine.Core.Hosting.ResetEstaticosUsuario
                .ReiniciarTipos(new[] { sondaTipo }, Log);
            int baseEscena = HandlersEscena();

            // Play 1: mutación + suscripciones tipo Awake.
            GlassEngine.Core.Scripts.SondaDomainReload.SimularPlay();
            int llamadasPlay1 =
                GlassEngine.Core.Scripts.SondaDomainReload.DispararPropio();
            int contadorAntes = GlassEngine.Core.Scripts.SondaDomainReload.Contador;
            int inicializadorAntes =
                GlassEngine.Core.Scripts.SondaDomainReload.ConInicializador;
            int listaAntes =
                GlassEngine.Core.Scripts.SondaDomainReload.Lista?.Count ?? -1;
            int handlersPlay1 = HandlersEscena() - baseEscena;
            // Control positivo .149: la mutación anidada ocurrió
            // de verdad antes del reset (sin esto, un después
            // correcto podría ser un Play que nunca mutó).
            int nodoValorAntes =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Valor;
            int nodoHijosAntes =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Hijos.Count;
            int exteriorValoresAntes = GlassEngine.Core.Scripts
                .SondaDomainReload.Exterior.Interior.Valores.Count;

            // Stop -> Play: el reset de producción (la sonda vive en
            // la fachada, así que la limpieza de suscriptores la
            // busca en ese ensamblado; en producción busca en el del
            // proyecto).
            int limpiados = GlassEngine.Core.Hosting.ResetEstaticosUsuario
                .LimpiarSuscriptoresFachada(fachada, fachada, Log);
            var r = GlassEngine.Core.Hosting.ResetEstaticosUsuario
                .ReiniciarTipos(new[] { sondaTipo }, Log);
            int contadorDespues = GlassEngine.Core.Scripts.SondaDomainReload.Contador;
            int inicializadorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.ConInicializador;
            int listaDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Lista?.Count ?? -1;
            int soloLecturaDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLectura;
            int soloLecturaArrayDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaArray[0];
            int soloLecturaSetDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaSet.Count;
            int eventoVacioDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.EventoPropioVacio ? 1 : 0;
            int handlersTrasReset = HandlersEscena() - baseEscena;
            // .149: interiores anidados tras el reset, medidos antes
            // de que Play 2 vuelva a mutarlos.
            int nodoValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Valor;
            int nodoHijosDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Hijos.Count;
            int nodosValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodos[0].Valor;
            int mapaValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Mapa["a"].Valor;
            int arregloValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Arreglo[0].Valor;
            int readonlyNodosValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaNodos[0].Valor;
            int readonlyNodoValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaNodo.Valor;
            int readonlyNodoHijosDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaNodo.Hijos.Count;
            int compartidoValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.CompartidoA.Valor;
            int compartidosMismaInstancia = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload.CompartidoA,
                GlassEngine.Core.Scripts.SondaDomainReload.CompartidoB) ? 1 : 0;
            int ciclicoValorDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Ciclico.Valor;
            int ciclicoAutorreferencia = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload.Ciclico,
                GlassEngine.Core.Scripts.SondaDomainReload.Ciclico.Siguiente) ? 1 : 0;
            int nodoHijoPrimeroDespues =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Hijos[0];
            int readonlyNodoHijoPrimeroDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaNodo.Hijos[0];
            var sonda = GlassEngine.Core.Scripts.SondaDomainReload.Exterior;
            int exteriorValorDespues = sonda.Valor;
            int exteriorValoresDespues = sonda.Interior.Valores.Count;
            int exteriorValorPrimeroDespues = sonda.Interior.Valores[0];
            int readonlyExteriorValoresDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaExterior.Interior.Valores.Count;
            int readonlyCiclicoValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaCiclico.Valor;
            int readonlyCiclicoAutorreferencia = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload.SoloLecturaCiclico,
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaCiclico.Siguiente) ? 1 : 0;
            int compartidoReadonlyMismaInstancia = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaCompartido,
                GlassEngine.Core.Scripts.SondaDomainReload
                    .CompartidoConReadonly) ? 1 : 0;
            int compartidoReadonlyValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaCompartido.Valor;
            int enlazadaCountDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.Enlazada.Count;
            int enlazadaValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.Enlazada.First!.Value.Valor;
            int readonlyEnlazadaCountDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaEnlazada.Count;
            int readonlyEnlazadaPrimeroDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaEnlazada.First!.Value;
            int matrizValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.Matriz[0, 0].Valor;
            var caja = (GlassEngine.Core.Scripts.SondaDomainReload
                .ExteriorSonda)GlassEngine.Core.Scripts
                .SondaDomainReload.CajaStruct;
            int cajaValoresDespues = caja.Interior.Valores.Count;
            int cajaValorPrimeroDespues = caja.Interior.Valores[0];
            int readonlyTuplaValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaTupla.Item1.Valor;
            int readonlyColeccionValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaColeccion[0].Valor;
            int clonableValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.Clonable.Valor;
            int comparadorUsosDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.Comparador.Usos;
            int comparadorMismaInstancia = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload.Comparador,
                GlassEngine.Core.Scripts.SondaDomainReload
                    .MapaComparador.Comparer) ? 1 : 0;
            int mapaComparadorValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.MapaComparador["CLAVE"].Valor;
            int readonlyParAValorDespues = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaParA.Valor;
            int readonlyParIdentidad = ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaParA.Siguiente,
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaParB) && ReferenceEquals(
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaParB.Siguiente,
                GlassEngine.Core.Scripts.SondaDomainReload
                    .SoloLecturaParA) ? 1 : 0;

            // Play 2: mismo Awake; el handler debe existir una vez.
            GlassEngine.Core.Scripts.SondaDomainReload.SimularPlay();
            int llamadasPlay2 =
                GlassEngine.Core.Scripts.SondaDomainReload.DispararPropio();
            int handlersPlay2 = HandlersEscena() - baseEscena;

            // Segundo reset tras Play 2: si el grafo restaurado
            // compartiera interior con el snapshot, Play 2 lo
            // habría contaminado y este reset no volvería al
            // inicial.
            var r2 = GlassEngine.Core.Hosting.ResetEstaticosUsuario
                .ReiniciarTipos(new[] { sondaTipo }, Log);
            int nodoValorTrasPlay2 =
                GlassEngine.Core.Scripts.SondaDomainReload.Nodo.Valor;
            int exteriorValoresTrasPlay2 = GlassEngine.Core.Scripts
                .SondaDomainReload.Exterior.Interior.Valores.Count;
            int readonlyCiclicoTrasPlay2 = GlassEngine.Core.Scripts
                .SondaDomainReload.SoloLecturaCiclico.Valor;
            int fallosSegundoReset = r2.Fallos;

            string json = System.Text.Json.JsonSerializer.Serialize(
                new System.Collections.Generic.Dictionary<string, object?>
                {
                    ["contador_antes"] = contadorAntes,
                    ["contador_despues"] = contadorDespues,
                    ["inicializador_antes"] = inicializadorAntes,
                    ["inicializador_despues"] = inicializadorDespues,
                    ["lista_antes"] = listaAntes,
                    ["lista_despues"] = listaDespues,
                    ["solo_lectura_despues"] = soloLecturaDespues,
                    ["solo_lectura_array_despues"] = soloLecturaArrayDespues,
                    ["solo_lectura_set_despues"] = soloLecturaSetDespues,
                    ["evento_propio_vacio_despues"] = eventoVacioDespues,
                    ["llamadas_handler_play1"] = llamadasPlay1,
                    ["llamadas_handler_play2"] = llamadasPlay2,
                    ["handlers_escena_play1"] = handlersPlay1,
                    ["handlers_escena_tras_reset"] = handlersTrasReset,
                    ["handlers_escena_play2"] = handlersPlay2,
                    ["suscriptores_limpiados"] = limpiados,
                    ["nodo_valor_despues"] = nodoValorDespues,
                    ["nodo_hijos_despues"] = nodoHijosDespues,
                    ["nodos_valor_despues"] = nodosValorDespues,
                    ["mapa_valor_despues"] = mapaValorDespues,
                    ["arreglo_valor_despues"] = arregloValorDespues,
                    ["readonly_nodos_valor_despues"] = readonlyNodosValorDespues,
                    ["readonly_nodo_valor_despues"] = readonlyNodoValorDespues,
                    ["readonly_nodo_hijos_despues"] = readonlyNodoHijosDespues,
                    ["compartido_valor_despues"] = compartidoValorDespues,
                    ["compartidos_misma_instancia_despues"] = compartidosMismaInstancia,
                    ["ciclico_valor_despues"] = ciclicoValorDespues,
                    ["ciclico_autorreferencia_despues"] = ciclicoAutorreferencia,
                    ["nodo_valor_antes"] = nodoValorAntes,
                    ["nodo_hijos_antes"] = nodoHijosAntes,
                    ["exterior_valores_antes"] = exteriorValoresAntes,
                    ["nodo_hijo_primero_despues"] = nodoHijoPrimeroDespues,
                    ["readonly_nodo_hijo_primero_despues"] = readonlyNodoHijoPrimeroDespues,
                    ["exterior_valor_despues"] = exteriorValorDespues,
                    ["exterior_valores_despues"] = exteriorValoresDespues,
                    ["exterior_valor_primero_despues"] = exteriorValorPrimeroDespues,
                    ["readonly_exterior_valores_despues"] = readonlyExteriorValoresDespues,
                    ["readonly_ciclico_valor_despues"] = readonlyCiclicoValorDespues,
                    ["readonly_ciclico_autorreferencia_despues"] = readonlyCiclicoAutorreferencia,
                    ["compartido_readonly_misma_instancia_despues"] = compartidoReadonlyMismaInstancia,
                    ["compartido_readonly_valor_despues"] = compartidoReadonlyValorDespues,
                    ["enlazada_count_despues"] = enlazadaCountDespues,
                    ["enlazada_valor_despues"] = enlazadaValorDespues,
                    ["readonly_enlazada_count_despues"] = readonlyEnlazadaCountDespues,
                    ["readonly_enlazada_primero_despues"] = readonlyEnlazadaPrimeroDespues,
                    ["matriz_valor_despues"] = matrizValorDespues,
                    ["caja_valores_despues"] = cajaValoresDespues,
                    ["caja_valor_primero_despues"] = cajaValorPrimeroDespues,
                    ["readonly_tupla_valor_despues"] = readonlyTuplaValorDespues,
                    ["readonly_coleccion_valor_despues"] = readonlyColeccionValorDespues,
                    ["clonable_valor_despues"] = clonableValorDespues,
                    ["comparador_usos_despues"] = comparadorUsosDespues,
                    ["comparador_misma_instancia_despues"] = comparadorMismaInstancia,
                    ["mapa_comparador_valor_despues"] = mapaComparadorValorDespues,
                    ["readonly_par_a_valor_despues"] = readonlyParAValorDespues,
                    ["readonly_par_identidad_despues"] = readonlyParIdentidad,
                    ["nodo_valor_tras_play2_reset"] = nodoValorTrasPlay2,
                    ["exterior_valores_tras_play2_reset"] = exteriorValoresTrasPlay2,
                    ["readonly_ciclico_tras_play2_reset"] = readonlyCiclicoTrasPlay2,
                    ["fallos_segundo_reset"] = fallosSegundoReset,
                    ["campos"] = r.Campos,
                    ["snapshots"] = r.Snapshots,
                    ["fallos"] = r.Fallos,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"DomainReloadProbe falló: {ex.Message}");
            return -3;
        }
    }

    // Ids falsos únicos por llamada de SerializedObjectProbe: el
    // lector de búfer Rust llama dos veces y cada pasada debe nacer
    // con wrappers nuevos, sin chocar con la anterior.
    private static ulong s_sondaSerializadoSeq;

    /// <summary>
    /// Sonda E2E del frente DemoFacility .142 (objeto serializado
    /// spawneado en Play): un huésped inactivo recibe su sobre
    /// autorado, corre Initialise manual antes del Awake diferido
    /// (fija su clave de instancia), la reconciliación reaplica el
    /// sobre y Initialise corre otra vez. La clave debe seguir
    /// siendo la de instancia, sin errores ni recursión, y el
    /// estado runtime no debe revertirse; solo la referencia
    /// anidada que seguía a null se rellena. Segunda parte:
    /// jerarquía padre/hijo con Initialise recursiva y rechazo de
    /// ciclo en SetParent. Todo medido, ningún true escrito.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "SerializedObjectProbe")]
    public static int SerializedObjectProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            const int claveAutorada = 435799268;
            // Primer sobre: la referencia anidada aún no resuelve
            // (texto null); la reaplicación la trae resuelta.
            string sobre1 =
                "{\"v\":1,\"name\":\"SondaSerializado\",\"tag\":\"Untagged\",\"active\":false," +
                "\"fields\":{\"claveSerializacion\":" + claveAutorada +
                ",\"contadorRuntime\":7,\"datos\":{\"valor\":3,\"texto\":null}}}";
            string sobre2 =
                "{\"v\":1,\"name\":\"SondaSerializado\",\"tag\":\"Untagged\",\"active\":false," +
                "\"fields\":{\"claveSerializacion\":" + claveAutorada +
                ",\"contadorRuntime\":7,\"datos\":{\"valor\":3,\"texto\":\"relleno\"}}}";
            byte[] sobreBytes = System.Text.Encoding.UTF8.GetBytes(sobre1);
            byte[] sobre2Bytes = System.Text.Encoding.UTF8.GetBytes(sobre2);

            // Parte A: sobre -> Initialise -> reaplicación -> Initialise.
            GlassEngine.Core.Scripts.SondaObjetoSerializado.ReiniciarContadores();
            ulong entidadSonda = 910000 + (++s_sondaSerializadoSeq);
            var host = new GlassEngine.Core.Hosting.MonoBehaviourHost(
                typeof(GlassEngine.Core.Scripts.SondaObjetoSerializado));
            host.EntityId = entidadSonda;
            host.Awake();
            var sonda = (GlassEngine.Core.Scripts.SondaObjetoSerializado)host.Wrapped;
            int aplicar1 = host.ApplyScriptData(sobreBytes);
            int claveTrasSobre = sonda.claveSerializacion;
            sonda.Initialise();
            int claveTrasInitialise = sonda.claveSerializacion;
            int aplicar2 = host.ApplyScriptData(sobre2Bytes);
            int claveTrasReaplicar = sonda.claveSerializacion;
            sonda.Initialise();
            int claveFinal = sonda.claveSerializacion;
            int erroresA = GlassEngine.Core.Scripts.SondaObjetoSerializado.ErroresClave;
            int llamadasA = GlassEngine.Core.Scripts.SondaObjetoSerializado.LlamadasInitialise;
            int profundidadA = GlassEngine.Core.Scripts.SondaObjetoSerializado.ProfundidadMaxima;
            int contadorFinal = sonda.contadorRuntime;
            int datosValor = sonda.datos.valor;
            string? datosTexto = sonda.datos.texto;
            host.OnDestroy();
            UnityEngine.Object.Destroy(sonda.gameObject);

            // Parte B: jerarquía recursiva + ciclo rechazado.
            GlassEngine.Core.Scripts.SondaObjetoSerializado.ReiniciarContadores();
            var raiz = new UnityEngine.GameObject("SondaSerializadoRaiz");
            var hijo = new UnityEngine.GameObject("SondaSerializadoHijo");
            hijo.transform.SetParent(raiz.transform, false);
            var compRaiz = raiz.AddComponent<GlassEngine.Core.Scripts.SondaObjetoSerializado>();
            var compHijo = hijo.AddComponent<GlassEngine.Core.Scripts.SondaObjetoSerializado>();
            compRaiz.claveSerializacion = claveAutorada;
            compHijo.claveSerializacion = claveAutorada + 1;
            compRaiz.Initialise();
            compRaiz.Initialise();
            compHijo.Initialise();
            int erroresB = GlassEngine.Core.Scripts.SondaObjetoSerializado.ErroresClave;
            int llamadasB = GlassEngine.Core.Scripts.SondaObjetoSerializado.LlamadasInitialise;
            int profundidadB = GlassEngine.Core.Scripts.SondaObjetoSerializado.ProfundidadMaxima;
            bool clavesEstablesB =
                compRaiz.claveSerializacion == compRaiz.ClaveInstancia
                && compHijo.claveSerializacion == compHijo.ClaveInstancia
                && compRaiz.claveSerializacion != compHijo.claveSerializacion;
            bool padreCoherente =
                ReferenceEquals(hijo.transform.parent, raiz.transform)
                || (hijo.transform.parent is not null
                    && hijo.transform.parent.EntityId != 0
                    && hijo.transform.parent.EntityId == raiz.EntityId);
            int hijosRaiz = raiz.transform.childCount;
            // Ciclo: la raíz no puede ser hija de su propio hijo.
            raiz.transform.SetParent(hijo.transform, false);
            bool cicloRechazado = raiz.transform.parent is null;
            UnityEngine.Object.Destroy(raiz);
            UnityEngine.Object.Destroy(hijo);

            string json = System.Text.Json.JsonSerializer.Serialize(
                new System.Collections.Generic.Dictionary<string, object?>
                {
                    ["aplicar1"] = aplicar1,
                    ["aplicar2"] = aplicar2,
                    ["clave_tras_sobre"] = claveTrasSobre,
                    ["clave_tras_initialise"] = claveTrasInitialise,
                    ["clave_tras_reaplicar"] = claveTrasReaplicar,
                    ["clave_final"] = claveFinal,
                    ["clave_autorada"] = claveAutorada,
                    ["errores_clave_sobre"] = erroresA,
                    ["llamadas_initialise_sobre"] = llamadasA,
                    ["profundidad_sobre"] = profundidadA,
                    ["contador_final"] = contadorFinal,
                    ["datos_valor"] = datosValor,
                    ["datos_texto"] = datosTexto,
                    ["errores_clave_jerarquia"] = erroresB,
                    ["llamadas_initialise_jerarquia"] = llamadasB,
                    ["profundidad_jerarquia"] = profundidadB,
                    ["claves_estables_jerarquia"] = clavesEstablesB ? 1 : 0,
                    ["padre_coherente"] = padreCoherente ? 1 : 0,
                    ["hijos_raiz"] = hijosRaiz,
                    ["ciclo_rechazado"] = cicloRechazado ? 1 : 0,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"SerializedObjectProbe falló: {ex.Message}");
            return -3;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "UpdateScriptInstance")]
    public static void UpdateScriptInstance(int handle, float deltaTime)
    {
        GlassBehaviour? instance;
        lock (_sync)
        {
            if (!_instances.TryGetValue(handle, out instance))
            {
                return;
            }
        }

        // Un huésped MonoBehaviour nace Bound y despierta en el
        // BeginFrame del tick por lotes; una actualización suelta
        // (p. ej. un [ExecuteAlways] tickado en modo edición) llega
        // sin ese BeginFrame, así que lo despierta ella, como hacen
        // las entradas de contacto y de clic.
        try
        {
            if (instance is GlassEngine.Core.Hosting.MonoBehaviourHost host
                && !UnityEngine.Application.isPlaying)
            {
                // [ExecuteAlways] en Edit: solo Update, sin despertar
                // Awake/Start de runtime (ver UpdateEnEdicion).
                host.UpdateEnEdicion(deltaTime);
                return;
            }
            if (instance is GlassEngine.Core.Hosting.MonoBehaviourHost hostJugando)
            {
                hostJugando.EnsureAwake();
            }
            instance.StartIfNeeded();
            instance.Update(deltaTime);
        }
        catch (Exception ex)
        {
            Log(4, $"Error ejecutando Update en script handle {handle}: {ex.Message}");
        }
    }

    private const float FixedStep = 1f / 60f;
    private static float _fixedAccumulator;

    /// Tick completo de scripts en UNA llamada por frame (bloque
    /// «FFI por lotes»): Rust llama aquí en lugar de llamar
    /// UpdateScriptInstance por instancia. Se abre la caché de
    /// transforms del frame, se despachan los pasos fijos
    /// (FixedUpdate, que hasta este bloque nadie llamaba) y los
    /// Update sobre una foto de las instancias, y al salir se
    /// vuelcan los transforms sucios de vuelta a Rust en un solo
    /// cruce. Las instancias creadas a mitad de tick entran en el
    /// siguiente frame.
    [UnmanagedCallersOnly(EntryPoint = "TickAllScripts")]
    public static void TickAllScripts(float deltaTime) =>
        TickAllScriptsInterno(deltaTime);

    // Cuerpo del tick, llamable desde managed (la sonda del puente
    // Canvas/DDOL simula el tick de fallback de un motor anterior;
    // un método [UnmanagedCallersOnly] no se puede llamar directo).
    internal static void TickAllScriptsInterno(float deltaTime)
    {
        try
        {
            TransformCache.BeginFrame();
            KeyValuePair<int, GlassBehaviour>[] instances;
            // Los mismos valores de la foto, para los ganchos del huésped (§3).
            List<GlassBehaviour> snapshot;
            lock (_sync)
            {
                instances = new KeyValuePair<int, GlassBehaviour>[_instances.Count];
                snapshot = new List<GlassBehaviour>(_instances.Count);
                int i = 0;
                foreach (KeyValuePair<int, GlassBehaviour> instance in _instances)
                {
                    instances[i++] = instance;
                    snapshot.Add(instance.Value);
                }
            }

            // Gancho 1: EndOfFrame anterior, Time, Awake diferidos y Start.
            try
            {
                GlassEngine.Core.Hosting.MonoBehaviourHost.BeginFrame(snapshot, deltaTime);
            }
            catch (Exception ex)
            {
                Log(4, $"Error en MonoBehaviourHost.BeginFrame: {ex.Message}");
            }

            // El acumulador fijo recibe el dt capado a
            // maximumDeltaTime; los pasos por frame se limitan a 3
            // para no entrar en espiral en máquinas lentas (el
            // exceso se descarta, como maximumDeltaTime en Unity).
            // Update sí recibe el dt capado completo.
            _fixedAccumulator += System.Math.Min(deltaTime, UnityEngine.Time.maximumDeltaTime);
            int pasos = 0;
            while (_fixedAccumulator >= FixedStep && pasos < 3)
            {
                foreach (KeyValuePair<int, GlassBehaviour> instance in instances)
                {
                    try
                    {
                        instance.Value.FixedUpdate();
                    }
                    catch (Exception ex)
                    {
                        Log(4, $"Error ejecutando FixedUpdate en script handle {instance.Key}: {ex.Message}");
                    }
                }

                // Gancho 2: corrutinas de WaitForFixedUpdate.
                try
                {
                    GlassEngine.Core.Hosting.MonoBehaviourHost.AfterFixedStep(snapshot);
                }
                catch (Exception ex)
                {
                    Log(4, $"Error en MonoBehaviourHost.AfterFixedStep: {ex.Message}");
                }

                _fixedAccumulator -= FixedStep;
                pasos++;
            }

            if (pasos == 3 && _fixedAccumulator >= FixedStep)
            {
                _fixedAccumulator %= FixedStep;
            }

            foreach (KeyValuePair<int, GlassBehaviour> instance in instances)
            {
                try
                {
                    instance.Value.StartIfNeeded();
                    instance.Value.Update(deltaTime);
                }
                catch (Exception ex)
                {
                    Log(4, $"Error ejecutando Update en script handle {instance.Key}: {ex.Message}");
                }
            }

            // Gancho 3: corrutinas de Update y LateUpdate de los huéspedes.
            try
            {
                GlassEngine.Core.Hosting.MonoBehaviourHost.AfterUpdates(snapshot);
            }
            catch (Exception ex)
            {
                Log(4, $"Error en MonoBehaviourHost.AfterUpdates: {ex.Message}");
            }

            // Flush Canvas (puente Canvas/DDOL): con un motor que
            // anuncia la fase (InitCanvasPhaseBridge al inicializar,
            // o la primera llamada a CanvasUpdatePhase), el drenaje
            // vive en la fase pre-render del motor —una vez por
            // frame pintado, también en Edit— y aquí NO se drena:
            // sin doble flush en Play. Con un motor ANTERIOR a la
            // fase (DLL nueva + binario viejo: nadie anuncia ni
            // llama CanvasUpdatePhase), este tick es el único
            // drenaje posible y ejecuta la fase completa como
            // fallback declarado, para no dejar la UI sin
            // reconstruir en Play; en Edit ese motor viejo sigue
            // sin fase, como antes de este puente.
            if (!_motorAnunciaFaseCanvas)
            {
                try
                {
                    UnityEngine.UI.CanvasUpdateRegistry.instance
                        .EjecutarFaseCanvas(true);
                }
                catch (Exception ex)
                {
                    Log(4, $"Error en la fase Canvas de fallback del tick: {ex.Message}");
                }
            }
        }
        finally
        {
            TransformCache.Flush();
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "DestroyScriptInstance")]
    public static void DestroyScriptInstance(int handle)
    {
        // OnDestroy es código de usuario: fuera del cerrojo, como en
        // DestroyInstancesForEntities. Dentro, un OnDestroy que
        // espera a otro hilo que necesita _sync congela el editor
        // (Stop destruye todas las instancias por esta vía).
        GlassBehaviour? inst;
        lock (_sync)
        {
            _instances.Remove(handle, out inst);
            if (inst is not null)
                QuitarHandleEntidad(handle, inst.EntityId);
            if (inst is not null
                && _indiceInstancias.TryGetValue(ClaveDe(inst), out int registrado)
                && registrado == handle)
                _indiceInstancias.Remove(ClaveDe(inst));
        }
        if (inst is not null)
        {
            // Marcada destruida antes del callback; si es huésped,
            // su OnDestroy desregistra el wrapper (registro,
            // componente y marca fake-null en Unbind).
            inst.Destruido = true;
            try
            {
                inst.OnDestroy();
            }
            catch (Exception ex)
            {
                Log(4, $"Error en OnDestroy para handle {handle}: {ex.Message}");
            }
        }
    }

    /// <summary>
    /// Finaliza síncronamente las instancias de script de un conjunto de
    /// entidades (núcleo de DestroyImmediate/Destroy, paquete P-A):
    /// como DestroyScriptInstance, aquí se recogen primero los handles bajo el cerrojo y se
    /// llama a OnDestroy FUERA de él, porque el código de usuario puede
    /// destruir más objetos (reentrancia) y retener el cerrojo durante
    /// ese código se arriesgaría a un deadlock si otro hilo necesita
    /// _sync mientras tanto. Devuelve cuántas instancias finalizó.
    /// </summary>
    internal static int DestroyInstancesForEntities(System.Collections.Generic.IReadOnlyCollection<ulong> entityIds)
    {
        var conjunto = new System.Collections.Generic.HashSet<ulong>(entityIds);
        var ordenEntidad = new System.Collections.Generic.Dictionary<ulong, int>();
        int posicion = 0;
        foreach (ulong id in entityIds)
            ordenEntidad[id] = posicion++;
        var recogidos = new System.Collections.Generic.List<(int Handle, GlassBehaviour Instancia)>();

        lock (_sync)
        {
            // Por el índice entidad -> handles: recoger solo las
            // instancias del subárbol, sin barrer _instances entero
            // en cada Destroy (O(I) por llamada, O(I²) en teardown).
            AsegurarIndiceEntidad();
            foreach (ulong id in conjunto)
            {
                if (!_handlesPorEntidad.TryGetValue(id, out HashSet<int>? handles))
                    continue;
                foreach (int handle in handles)
                {
                    if (_instances.TryGetValue(handle, out GlassBehaviour? instancia))
                        recogidos.Add((handle, instancia));
                }
            }
            // Orden determinista: post-orden de entidades del llamador
            // (hijos antes que el padre) y handle ascendente dentro de
            // cada entidad.
            recogidos.Sort((a, b) =>
            {
                int c = ordenEntidad[a.Instancia.EntityId].CompareTo(ordenEntidad[b.Instancia.EntityId]);
                return c != 0 ? c : a.Handle.CompareTo(b.Handle);
            });
            foreach (var (handle, instanciaRecogida) in recogidos)
            {
                _instances.Remove(handle);
                QuitarHandleEntidad(handle, instanciaRecogida.EntityId);
                if (_indiceInstancias.TryGetValue(ClaveDe(instanciaRecogida), out int registrado)
                    && registrado == handle)
                    _indiceInstancias.Remove(ClaveDe(instanciaRecogida));
            }
        }

        foreach (var (handle, instancia) in recogidos)
        {
            instancia.Destruido = true;
            try
            {
                instancia.OnDestroy();
            }
            catch (Exception ex)
            {
                Log(4, $"Error en OnDestroy para handle {handle}: {ex.Message}");
            }
        }
        return recogidos.Count;
    }

    /// <summary>
    /// Finaliza síncronamente una instancia de huésped por referencia
    /// (núcleo de DestroyImmediate/Destroy para Component con Host,
    /// paquete P-A). True si la instancia existía en el registro.
    /// </summary>
    internal static bool DestroyInstance(GlassBehaviour instancia)
    {
        int? handleEncontrado = null;
        lock (_sync)
        {
            // Solo los handles de su entidad, no _instances entero.
            AsegurarIndiceEntidad();
            if (_handlesPorEntidad.TryGetValue(instancia.EntityId, out HashSet<int>? handles))
            {
                foreach (int handle in handles)
                {
                    if (_instances.TryGetValue(handle, out GlassBehaviour? candidata)
                        && ReferenceEquals(candidata, instancia))
                    {
                        handleEncontrado = handle;
                        break;
                    }
                }
            }
            if (handleEncontrado is { } h)
            {
                _instances.Remove(h);
                QuitarHandleEntidad(h, instancia.EntityId);
                if (_indiceInstancias.TryGetValue(ClaveDe(instancia), out int registrado)
                    && registrado == h)
                    _indiceInstancias.Remove(ClaveDe(instancia));
            }
        }

        if (handleEncontrado is null) return false;

        instancia.Destruido = true;
        try
        {
            instancia.OnDestroy();
        }
        catch (Exception ex)
        {
            Log(4, $"Error en OnDestroy para handle {handleEncontrado}: {ex.Message}");
        }
        return true;
    }

    /// <summary>
    /// Export opcional (generación de escena): sincroniza la
    /// generación vigente del proceso Rust→C#. Nunca retrocede:
    /// devuelve la que quedó vigente para que Rust adopte el máximo.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "SyncSceneGeneration")]
    public static ulong SyncSceneGeneration(ulong generation)
    {
        if (generation > _generacionActual)
            _generacionActual = generation;
        return _generacionActual;
    }

    /// <summary>
    /// Export opcional (destroy transaccional): 1 si el handle sigue
    /// vivo en el registro C#, 0 si no. Rust solo olvida del suyo lo
    /// confirmado muerto aquí.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "ScriptInstanceAlive")]
    public static int ScriptInstanceAlive(int handle)
    {
        lock (_sync)
        {
            return _instances.ContainsKey(handle) ? 1 : 0;
        }
    }

    /// <summary>
    /// Export opcional (sonda E2E de generación): JSON con los
    /// conteos reales de SondaGeneracionEscena, la generación
    /// vigente y cuántas instancias quedan vivas en el registro.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "SceneGenerationProbe")]
    public static int SceneGenerationProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            int vivas;
            int vivasSonda = 0;
            lock (_sync)
            {
                vivas = _instances.Count;
                foreach (GlassBehaviour instancia in _instances.Values)
                {
                    if (instancia is GlassEngine.Core.Scripts.SondaGeneracionEscena)
                        vivasSonda++;
                }
            }
            string json = System.Text.Json.JsonSerializer.Serialize(
                new System.Collections.Generic.Dictionary<string, object?>
                {
                    ["awake"] = GlassEngine.Core.Scripts.SondaGeneracionEscena.AwakeCount,
                    ["on_disable"] = GlassEngine.Core.Scripts.SondaGeneracionEscena.OnDisableCount,
                    ["on_destroy"] = GlassEngine.Core.Scripts.SondaGeneracionEscena.OnDestroyCount,
                    ["update"] = GlassEngine.Core.Scripts.SondaGeneracionEscena.UpdateCount,
                    ["generaciones_actualizadas"] =
                        GlassEngine.Core.Scripts.SondaGeneracionEscena.GeneracionesActualizadas,
                    ["generacion_vigente"] = _generacionActual,
                    ["vivas"] = vivas,
                    ["vivas_sonda"] = vivasSonda,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"SceneGenerationProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export opcional nuevo (puente Canvas/DDOL): fase Canvas
    /// general pre-render. El motor la llama UNA vez por frame
    /// pintado, tras el tick de scripts (Update/LateUpdate), la
    /// física y la animación, y antes de construir los lotes UI
    /// y renderizar — también en Edit, sin tick de scripts de
    /// usuario, y en pausa. <paramref name="enJuego"/> (1 =
    /// Play/standalone, 0 = Edit) solo alimenta los contadores de
    /// la fachada; la fase corre igual. Dispara
    /// Canvas.preWillRenderCanvases/willRenderCanvases y drena las
    /// colas layout/gráfica del CanvasUpdateRegistry: es el único
    /// flush UI del frame (el tick Play ya no reconstruye, sin
    /// doble drenaje). Devuelve cuántos elementos reconstruyó o
    /// -1 ante error interno ya logueado. Un binario Rust anterior
    /// no lo llama ni anuncia la fase (InitCanvasPhaseBridge): el
    /// tick Play de esta fachada ejecuta la fase como fallback
    /// declarado, para que DLL nueva + motor viejo no deje la UI
    /// sin reconstruir.
    /// </summary>
    // Handshake de la fase Canvas: true cuando el motor anuncia
    // que llama a CanvasUpdatePhase cada frame pintado
    // (InitCanvasPhaseBridge al inicializar el host, o la primera
    // llamada a la propia fase). Mientras sea false, el tick Play
    // ejecuta la fase como fallback (motor anterior + DLL nueva).
    private static bool _motorAnunciaFaseCanvas;

    /// <summary>
    /// Export opcional nuevo (puente Canvas/DDOL): el motor lo
    /// llama al inicializar el host para anunciar que ejecutará
    /// la fase Canvas pre-render cada frame pintado. Con el
    /// anuncio, el tick Play deja de drenar (sin doble flush);
    /// sin él (motor anterior), el tick conserva el drenaje como
    /// fallback declarado.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "InitCanvasPhaseBridge")]
    public static void InitCanvasPhaseBridge()
    {
        _motorAnunciaFaseCanvas = true;
        Log(2, "GlassEngine.Core CanvasPhaseBridge inicializado exitosamente desde Rust.");
    }

    [UnmanagedCallersOnly(EntryPoint = "CanvasUpdatePhase")]
    public static int CanvasUpdatePhase(int enJuego)
    {
        try
        {
            // La llamada misma prueba el soporte aunque el anuncio
            // de inicialización se hubiera perdido: desde aquí el
            // tick ya no drena.
            _motorAnunciaFaseCanvas = true;
            return UnityEngine.UI.CanvasUpdateRegistry.instance
                .EjecutarFaseCanvas(enJuego != 0);
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly]. Los
            // fallos por elemento/suscriptor ya se aislaron dentro
            // de la fase; esto es un fallo de la fase misma.
            Log(4, $"CanvasUpdatePhase falló: {ex.Message}");
            return -1;
        }
    }

    // Sonda E2E del puente Canvas/DDOL (test Rust
    // canvas_ddol_e2e): elemento ICanvasElement contador real y
    // suscriptor willRenderCanvases, registrados por la acción
    // «preparar». Gated por GLASS_CANVAS_DDOL_PROBE=1: sin la
    // variable el export no hace nada y devuelve error, para que
    // la sonda no responda en uso normal de la DLL distribuida.
    private sealed class ElementoSondaCanvas : UnityEngine.UI.ICanvasElement
    {
        public int RebuildLayout;
        public int RebuildPreRender;
        public int LayoutCompletado;
        public int GraficoCompletado;

        public void Rebuild(UnityEngine.UI.CanvasUpdate executing)
        {
            if (executing == UnityEngine.UI.CanvasUpdate.Layout) RebuildLayout++;
            else if (executing == UnityEngine.UI.CanvasUpdate.PreRender) RebuildPreRender++;
        }

        public void LayoutComplete() => LayoutCompletado++;
        public void GraphicUpdateComplete() => GraficoCompletado++;
        public bool IsDestroyed() => false;
    }

    private static readonly ElementoSondaCanvas _sondaElementoLayout = new();
    private static readonly ElementoSondaCanvas _sondaElementoGrafico = new();
    private static int _sondaCallbackWillRender;
    private static bool _sondaPreparada;
    private static bool _sondaLegacyHecha;

    private static void SondaWillRender() => _sondaCallbackWillRender++;


    // Sonda idempotencia de registros + reaplicación de colecciones
    // (.142 peces): Register→Unregister→Register antes de leer/
    // drenar no duplica (GraphicRegistry ni las tres colas de
    // CanvasUpdateRegistry) y ApplySoloReferenciasNulas rellena
    // los elementos null de arrays/listas vivos sin pisar los
    // presentes ni su identidad. Acción 5, idempotente por flag;
    // los conteos son medidos sobre los objetos sonda.
    private sealed class GraficoSondaCanvas : UnityEngine.UI.Graphic
    {
        public int Reconstrucciones;

        public override void Rebuild(UnityEngine.UI.CanvasUpdate executing)
            => Reconstrucciones++;
    }

    private sealed class AnidadaSondaColecciones
    {
        public UnityEngine.GameObject? dentro;
        public int valor;
    }

    private sealed class ObjetivoSondaColecciones
    {
        public UnityEngine.GameObject?[] refs = Array.Empty<UnityEngine.GameObject?>();
        public List<UnityEngine.GameObject?> lista = new();
        public AnidadaSondaColecciones?[] anidadas =
            Array.Empty<AnidadaSondaColecciones?>();
        public string identidad = "";
    }

    private static bool _sondaIdempotenciaHecha;
    private static readonly Dictionary<string, object?> _sondaIdempotencia = new();

    private static void EjecutarSondaIdempotencia(ulong raiz, ulong hijo, ulong suelta)
    {
        var r = _sondaIdempotencia;
        r.Clear();

        // GraphicRegistry: alta→baja→alta antes de leer = una copia;
        // baja→lectura = cero; alta tras la limpieza = una otra vez.
        var grafico = new GraficoSondaCanvas();
        int ContarGrafico()
        {
            int n = 0;
            foreach (var g in UnityEngine.UI.GraphicRegistry
                         .GetGraphicsForCanvas(null!))
                if (ReferenceEquals(g, grafico))
                    n++;
            return n;
        }
        UnityEngine.UI.GraphicRegistry.RegisterGraphicForCanvas(null!, grafico);
        UnityEngine.UI.GraphicRegistry.UnregisterGraphicForCanvas(null!, grafico);
        UnityEngine.UI.GraphicRegistry.RegisterGraphicForCanvas(null!, grafico);
        r["registro_grafico_tras_realta"] = ContarGrafico();
        UnityEngine.UI.GraphicRegistry.UnregisterGraphicForCanvas(null!, grafico);
        r["registro_grafico_tras_baja"] = ContarGrafico();
        UnityEngine.UI.GraphicRegistry.RegisterGraphicForCanvas(null!, grafico);
        r["registro_grafico_realta_tras_limpieza"] = ContarGrafico();
        UnityEngine.UI.GraphicRegistry.UnregisterGraphicForCanvas(null!, grafico);
        _ = ContarGrafico();

        // CanvasUpdateRegistry: misma secuencia en las tres colas;
        // la fase debe reconstruir cada elemento una sola vez.
        var elementoLayout = new ElementoSondaCanvas();
        var elementoGrafico = new ElementoSondaCanvas();
        var graficoSucio = new GraficoSondaCanvas();
        UnityEngine.UI.CanvasUpdateRegistry
            .RegisterCanvasElementForLayoutRebuild(elementoLayout);
        UnityEngine.UI.CanvasUpdateRegistry
            .UnRegisterCanvasElementForRebuild(elementoLayout);
        UnityEngine.UI.CanvasUpdateRegistry
            .RegisterCanvasElementForLayoutRebuild(elementoLayout);
        UnityEngine.UI.CanvasUpdateRegistry
            .RegisterCanvasElementForGraphicRebuild(elementoGrafico);
        UnityEngine.UI.CanvasUpdateRegistry
            .UnRegisterCanvasElementForRebuild(elementoGrafico);
        UnityEngine.UI.CanvasUpdateRegistry
            .RegisterCanvasElementForGraphicRebuild(elementoGrafico);
        graficoSucio.SetVerticesDirty();
        UnityEngine.UI.CanvasUpdateRegistry
            .UnRegisterCanvasElementForRebuild(graficoSucio);
        graficoSucio.SetVerticesDirty();
        UnityEngine.UI.CanvasUpdateRegistry.instance.EjecutarFaseCanvas(false);
        r["rebuild_layout_tras_realta"] = elementoLayout.RebuildLayout;
        r["rebuild_grafico_tras_realta"] = elementoGrafico.RebuildPreRender;
        r["rebuild_sucio_tras_realta"] = graficoSucio.Reconstrucciones;

        // Colecciones vivas: null se rellena, presente no se pisa.
        var existente = UnityEngine.GameObject.GetOrCreate(suelta, "SondaSueltaDdol");
        var anidadaViva = new AnidadaSondaColecciones { dentro = null, valor = 7 };
        var objetivo = new ObjetivoSondaColecciones
        {
            refs = new UnityEngine.GameObject?[] { existente, null, null },
            lista = new List<UnityEngine.GameObject?> { null, existente },
            anidadas = new AnidadaSondaColecciones?[] { anidadaViva, null },
            identidad = "viva",
        };
        string sobre = "{\"identidad\":\"autorada\","
            + "\"refs\":[{\"$ref\":{\"entity\":" + hijo + "}},"
            + "{\"$ref\":{\"entity\":" + raiz + "}},null],"
            + "\"lista\":[{\"$ref\":{\"entity\":" + raiz + "}},"
            + "{\"$ref\":{\"entity\":" + hijo + "}}],"
            + "\"anidadas\":[{\"dentro\":{\"$ref\":{\"entity\":" + hijo
            + "}},\"valor\":99},"
            + "{\"dentro\":{\"$ref\":{\"entity\":" + raiz
            + "}},\"valor\":5}]}";
        using var doc = JsonDocument.Parse(sobre);
        Hosting.SerializedFields.ApplySoloReferenciasNulas(
            objetivo, doc.RootElement, (_, _) => { });
        r["refs0_misma_identidad"] = ReferenceEquals(objetivo.refs[0], existente);
        r["refs1_entidad"] = (long)(objetivo.refs[1]?.EntityId ?? 0);
        r["refs2_sigue_nula"] = objetivo.refs[2] is null;
        r["lista0_entidad"] = (long)(objetivo.lista[0]?.EntityId ?? 0);
        r["lista1_misma_identidad"] = ReferenceEquals(objetivo.lista[1], existente);
        r["anidada0_misma_identidad"] =
            ReferenceEquals(objetivo.anidadas[0], anidadaViva);
        r["anidada0_dentro_entidad"] =
            (long)(objetivo.anidadas[0]?.dentro?.EntityId ?? 0);
        r["anidada0_valor_vivo"] = objetivo.anidadas[0]?.valor ?? -1;
        r["anidada1_valor"] = objetivo.anidadas[1]?.valor ?? -1;
        r["anidada1_dentro_entidad"] =
            (long)(objetivo.anidadas[1]?.dentro?.EntityId ?? 0);
        r["identidad_viva"] = objetivo.identidad;
    }

    /// <summary>
    /// Export opcional (sonda E2E Canvas/DDOL): acciones
    /// idempotentes (el protocolo de búfer invoca dos veces):
    /// 0 preparar (suscribe willRenderCanvases y registra un
    /// elemento layout y uno gráfico sucios), 1 leer, 2 marcar la
    /// raíz DontDestroyOnLoad por la API pública y leer, 3 limpiar
    /// (desuscribe/desregistra) y leer, 4 simular motor anterior
    /// sin anuncio de fase y tick Play de fallback. El JSON trae conteos
    /// medidos: fases en Edit/juego, callbacks, rebuilds por cola
    /// y la consulta IsDontDestroyOnLoad de raíz/hijo (también vía
    /// Component)/suelta. Sin GLASS_CANVAS_DDOL_PROBE=1 devuelve
    /// -3 sin tocar nada.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "CanvasDdolProbe")]
    public static int CanvasDdolProbe(int accion, ulong raiz, ulong hijo, ulong suelta,
        IntPtr bufer, int capacidad)
    {
        try
        {
            if (Environment.GetEnvironmentVariable("GLASS_CANVAS_DDOL_PROBE") != "1")
                return -3;

            switch (accion)
            {
                case 0 when !_sondaPreparada:
                    UnityEngine.Canvas.willRenderCanvases += SondaWillRender;
                    UnityEngine.UI.CanvasUpdateRegistry
                        .RegisterCanvasElementForLayoutRebuild(_sondaElementoLayout);
                    UnityEngine.UI.CanvasUpdateRegistry
                        .RegisterCanvasElementForGraphicRebuild(_sondaElementoGrafico);
                    _sondaPreparada = true;
                    break;
                case 2:
                    UnityEngine.Object.DontDestroyOnLoad(
                        UnityEngine.GameObject.GetOrCreate(raiz, "SondaRaizDdol"));
                    break;
                case 3 when _sondaPreparada:
                    UnityEngine.Canvas.willRenderCanvases -= SondaWillRender;
                    UnityEngine.UI.CanvasUpdateRegistry
                        .UnRegisterCanvasElementForRebuild(_sondaElementoLayout);
                    UnityEngine.UI.CanvasUpdateRegistry
                        .UnRegisterCanvasElementForRebuild(_sondaElementoGrafico);
                    _sondaPreparada = false;
                    _sondaLegacyHecha = false;
                    _sondaIdempotenciaHecha = false;
                    break;
                case 5 when !_sondaIdempotenciaHecha:
                    _sondaIdempotenciaHecha = true;
                    EjecutarSondaIdempotencia(raiz, hijo, suelta);
                    break;
                case 4 when !_sondaLegacyHecha:
                    // Simula DLL nueva + motor anterior: nadie anunció
                    // la fase, así que el tick Play debe drenar como
                    // fallback. Idempotente entre las dos llamadas del
                    // protocolo de búfer.
                    _sondaLegacyHecha = true;
                    _motorAnunciaFaseCanvas = false;
                    TickAllScriptsInterno(0.016f);
                    break;
            }

            var goRaiz = UnityEngine.GameObject.GetOrCreate(raiz, "SondaRaizDdol");
            var goHijo = UnityEngine.GameObject.GetOrCreate(hijo, "SondaHijoDdol");
            var goSuelta = UnityEngine.GameObject.GetOrCreate(suelta, "SondaSueltaDdol");
            string json = System.Text.Json.JsonSerializer.Serialize(
                new Dictionary<string, object?>
                {
                    ["accion"] = accion,
                    ["is_playing"] = UnityEngine.Application.isPlaying,
                    ["preparada"] = _sondaPreparada,
                    ["consulta_disponible"] = DontDestroyOnLoadQueryBridgeAvailable,
                    ["fase_anunciada"] = _motorAnunciaFaseCanvas,
                    ["fases_edit"] = UnityEngine.UI.CanvasUpdateRegistry.FasesEnEdit,
                    ["fases_juego"] = UnityEngine.UI.CanvasUpdateRegistry.FasesEnJuego,
                    ["callback_will_render"] = _sondaCallbackWillRender,
                    ["rebuild_layout"] = _sondaElementoLayout.RebuildLayout,
                    ["layout_completado"] = _sondaElementoLayout.LayoutCompletado,
                    ["rebuild_grafico"] = _sondaElementoGrafico.RebuildPreRender,
                    ["grafico_completado"] = _sondaElementoGrafico.GraficoCompletado,
                    ["fallos_ultima_fase"] =
                        UnityEngine.UI.CanvasUpdateRegistry.UltimosFallosFase,
                    ["idempotencia"] = _sondaIdempotencia,
                    ["ddol_raiz"] = UnityEngine.Object.IsDontDestroyOnLoad(goRaiz),
                    ["ddol_hijo"] = UnityEngine.Object.IsDontDestroyOnLoad(goHijo),
                    ["ddol_hijo_componente"] =
                        UnityEngine.Object.IsDontDestroyOnLoad(goHijo.transform),
                    ["ddol_suelta"] = UnityEngine.Object.IsDontDestroyOnLoad(goSuelta),
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"CanvasDdolProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export opcional (sonda E2E Stop/teardown): JSON con los
    /// contadores reales de SondaStopTeardown (Awake/OnDisable/
    /// OnDestroy entregados y búsquedas sin resultado) e instancias
    /// vivas en el registro. Solo lee: idempotente ante la doble
    /// invocación del protocolo de búfer. Sin GLASS_STOP_PROBE=1
    /// devuelve -3 sin tocar nada.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "StopTeardownProbe")]
    public static int StopTeardownProbe(IntPtr bufer, int capacidad)
    {
        try
        {
            if (Environment.GetEnvironmentVariable("GLASS_STOP_PROBE") != "1")
                return -3;
            int vivas;
            lock (_sync)
            {
                vivas = _instances.Count;
            }
            string json = System.Text.Json.JsonSerializer.Serialize(
                new Dictionary<string, object?>
                {
                    ["awake"] = Scripts.SondaStopTeardown.AwakeCount,
                    ["on_disable"] = Scripts.SondaStopTeardown.OnDisableCount,
                    ["on_destroy"] = Scripts.SondaStopTeardown.OnDestroyCount,
                    ["busquedas_sin_resultado"] =
                        Scripts.SondaStopTeardown.BusquedasSinResultado,
                    ["vivas"] = vivas,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"StopTeardownProbe falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export opcional (sonda E2E layout-ui): ejecuta el escenario
    /// dorado de LayoutDoradoProbe (padre 200x100 HorizontalLayoutGroup
    /// spacing 10, 3 hijos 50x20, hijo1 ignoreLayout) y devuelve como
    /// JSON los valores medidos: x/y de los 3 hijos, delta de cola de
    /// la misma raíz marcada varias veces, delta de dos raíces
    /// distintas, delta y x del ascenso desde un hijo, y sizeDelta del
    /// padre tras ContentSizeFitter PreferredSize horizontal. La
    /// medición reconstruye el escenario limpio en cada llamada, así
    /// que es idempotente ante la doble invocación del protocolo de
    /// búfer. Sin GLASS_LAYOUT_DORADO=1 devuelve -3 sin tocar nada.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "LayoutDoradoProbeRun")]
    public static int LayoutDoradoProbeRun(IntPtr bufer, int capacidad)
    {
        try
        {
            if (Environment.GetEnvironmentVariable("GLASS_LAYOUT_DORADO") != "1")
                return -3;

            var r = Scripts.LayoutDoradoProbe.Medir();
            string json = System.Text.Json.JsonSerializer.Serialize(
                new Dictionary<string, object?>
                {
                    ["hijo0_x"] = r.Hijo0X,
                    ["hijo0_y"] = r.Hijo0Y,
                    ["hijo1_x"] = r.Hijo1X,
                    ["hijo1_y"] = r.Hijo1Y,
                    ["hijo2_x"] = r.Hijo2X,
                    ["hijo2_y"] = r.Hijo2Y,
                    ["cola_misma_raiz_delta"] = r.ColaMismaRaizDelta,
                    ["cola_raices_distintas_delta"] = r.ColaRaicesDistintasDelta,
                    ["ascenso_delta"] = r.AscensoDelta,
                    ["ascenso_hijo0_x"] = r.AscensoHijo0X,
                    ["fitter_size_delta_x"] = r.FitterSizeDeltaX,
                    ["fitter_size_delta_y"] = r.FitterSizeDeltaY,
                    ["vert_x_tras_h"] = r.VertXTrasH,
                    ["vert_y_tras_h"] = r.VertYTrasH,
                    ["vert_size_y_tras_h"] = r.VertSizeYTrasH,
                    ["vert_x_tras_v"] = r.VertXTrasV,
                    ["vert_y_tras_v"] = r.VertYTrasV,
                    ["vert_hijo1_y_tras_v"] = r.VertHijo1YTrasV,
                    ["horiz_x_tras_v"] = r.HorizXTrasV,
                    ["horiz_y_tras_v"] = r.HorizYTrasV,
                    ["horiz_size_x_tras_v"] = r.HorizSizeXTrasV,
                    ["horiz_x_tras_h"] = r.HorizXTrasH,
                    ["horiz_y_tras_h"] = r.HorizYTrasH,
                    ["grid_x_tras_h"] = r.GridXTrasH,
                    ["grid_y_tras_h"] = r.GridYTrasH,
                    ["grid_size_y_tras_h"] = r.GridSizeYTrasH,
                    ["grid_x_tras_v"] = r.GridXTrasV,
                    ["grid_hijo2_y_tras_v"] = r.GridHijo2YTrasV,
                    ["anidado_inner_size_y"] = r.AnidadoInnerSizeY,
                    ["anidado_inner_y"] = r.AnidadoInnerY,
                    ["anidado_nieto_x"] = r.AnidadoNietoX,
                    ["anidado_nieto_y"] = r.AnidadoNietoY,
                    ["anidado_nieto_size_y"] = r.AnidadoNietoSizeY,
                    ["fitter_vertical_size_x"] = r.FitterVerticalSizeX,
                    ["fitter_vertical_size_y"] = r.FitterVerticalSizeY,
                    ["aspecto_ancho_x"] = r.AspectoAnchoX,
                    ["aspecto_ancho_y"] = r.AspectoAnchoY,
                    ["aspecto_alto_x"] = r.AspectoAltoX,
                    ["aspecto_alto_y"] = r.AspectoAltoY,
                    ["anidado_h_nieto_x"] = r.AnidadoHNietoX,
                    ["anidado_h_nieto_size_x"] = r.AnidadoHNietoSizeX,
                    ["anidado_h_nieto_y"] = r.AnidadoHNietoY,
                    ["fitter_vertical_hijo0_y"] = r.FitterVerticalHijo0Y,
                    ["fitter_vertical_hijo1_y"] = r.FitterVerticalHijo1Y,
                    ["aspecto_grupo_size_x"] = r.AspectoGrupoSizeX,
                    ["aspecto_grupo_size_y"] = r.AspectoGrupoSizeY,
                    ["pref_cero_hijo0_x"] = r.PrefCeroHijo0X,
                    ["pref_cero_hijo1_x"] = r.PrefCeroHijo1X,
                    ["aspecto_grupo_v_size_y"] = r.AspectoGrupoVSizeY,
                    ["aspecto_grupo_v_hermano_y"] = r.AspectoGrupoVHermanoY,
                    ["fitter_empate_size_x"] = r.FitterEmpateSizeX,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"LayoutDoradoProbeRun falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export opcional (sonda E2E bloque abiertos): grafo y arma
    /// sintéticos con listas polimórficas [SerializeReference] en
    /// el sobre del ripper, parámetro vector del Animator y Cursor
    /// de la fachada. Devuelve JSON con los valores medidos; sin
    /// GLASS_ABIERTOS=1 devuelve -3 sin tocar nada.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "AbiertosProbeRun")]
    public static int AbiertosProbeRun(IntPtr bufer, int capacidad)
    {
        try
        {
            if (Environment.GetEnvironmentVariable("GLASS_ABIERTOS") != "1")
                return -3;

            var r = Scripts.AbiertosProbe.Medir();
            string json = System.Text.Json.JsonSerializer.Serialize(
                new Dictionary<string, object?>
                {
                    ["parametros"] = r.Parametros,
                    ["blink_encontrado"] = r.BlinkEncontrado,
                    ["blink_x"] = r.BlinkX,
                    ["blink_y"] = r.BlinkY,
                    ["blink_z"] = r.BlinkZ,
                    ["compartido_misma_instancia"] = r.CompartidoMismaInstancia,
                    ["nulo_es_null"] = r.NuloEsNull,
                    ["antes_cargador"] = r.AntesCargador,
                    ["antes_reserva"] = r.AntesReserva,
                    ["tras_disparo_cargador"] = r.TrasDisparoCargador,
                    ["tras_disparo_reserva"] = r.TrasDisparoReserva,
                    ["tras_recarga_cargador"] = r.TrasRecargaCargador,
                    ["tras_recarga_reserva"] = r.TrasRecargaReserva,
                    ["vector_nombre_x"] = r.VectorNombreX,
                    ["vector_nombre_y"] = r.VectorNombreY,
                    ["vector_nombre_z"] = r.VectorNombreZ,
                    ["vector_hash_x"] = r.VectorHashX,
                    ["vector_hash_y"] = r.VectorHashY,
                    ["vector_hash_z"] = r.VectorHashZ,
                    ["cursor_modo"] = r.CursorModo,
                    ["cursor_visible"] = r.CursorVisible,
                    ["hud_contents"] = r.HudContents,
                    ["hud_foraneo"] = r.HudForaneo,
                    ["awake_vio_contents"] = r.AwakeVioContents,
                    ["lote_awake_tras_primera"] = r.LoteAwakeTrasPrimera,
                    ["lote_segunda_codigo"] = r.LoteSegundaCodigo,
                    ["lote_awake_vio_contents"] = r.LoteAwakeVioContents,
                    ["so_parametros_vistos"] = r.SoParametrosVistos,
                    ["so_onenable_hijo"] = r.SoOnEnableHijo,
                    ["so_onenable_contenedor"] = r.SoOnEnableContenedor,
                    ["so_segunda_misma_instancia"] = r.SoSegundaMismaInstancia,
                    ["so_registro_tras_disable"] = r.SoRegistroTrasDisable,
                    ["so_registro_tras_enable"] = r.SoRegistroTrasEnable,
                    ["so_blink_tras_enable"] = r.SoBlinkTrasEnable,
                    ["so_delta_ondisable_ciclo1"] = r.SoDeltaOnDisableCiclo1,
                    ["so_delta_onenable_ciclo1"] = r.SoDeltaOnEnableCiclo1,
                    ["so_delta_onenable_ciclo2"] = r.SoDeltaOnEnableCiclo2,
                    ["so_registro_tras_ciclo2"] = r.SoRegistroTrasCiclo2,
                    ["so_reentrante_delta_ondisable"] = r.SoReentranteDeltaOnDisable,
                    ["so_reentrante_delta_onenable"] = r.SoReentranteDeltaOnEnable,
                    ["so_secuencia_ciclo"] = r.SoSecuenciaCiclo,
                });
            return EscribirUtf8EnBufer(json, bufer, capacidad);
        }
        catch (Exception ex)
        {
            Log(4, $"AbiertosProbeRun falló: {ex.Message}");
            return -3;
        }
    }

    /// <summary>
    /// Export opcional nuevo (generación de escena): destruye TODAS
    /// las instancias de script en dos fases (OnDisable de todos
    /// los huéspedes y código, luego OnDestroy de todos), con
    /// pasadas repetidas con tope para lo que nazca durante los
    /// callbacks, y limpieza en bloque de registros, wrappers y
    /// cachés. Devuelve 0 si destruyó todo o -1 ante un error
    /// interno ya logueado (contrato con Rust: 0 = éxito). Un
    /// binario Rust anterior no lo llama (Stop seguía por
    /// DestroyScriptInstance uno a uno).
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DestroyAllScriptInstances")]
    public static int DestroyAllScriptInstances()
    {
        try
        {
            var (_, fallidos) = DestruirEnBloque(supervivientes: null, nuevaGeneracion: null);
            return fallidos > 0 ? -1 : 0;
        }
        catch (Exception ex)
        {
            // Ninguna excepción cruza [UnmanagedCallersOnly].
            Log(4, $"DestroyAllScriptInstances falló: {ex.Message}");
            return -1;
        }
    }

    /// <summary>
    /// Export opcional nuevo (generación de escena): purga la
    /// generación anterior conservando las entidades supervivientes
    /// (CSV UTF-8 de EntityId, p. ej. DontDestroyOnLoad; vacío =
    /// ninguna). Devuelve 0 si purgó o -1 si el CSV trae un token
    /// inválido (no se purga nada: un superviviente mal escrito no
    /// debe morir por un typo) o error interno. El conteo de
    /// destruidas lo da <see cref="PurgarGeneracion"/> en managed.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "PurgeSceneGeneration")]
    public static int PurgeSceneGeneration(ulong generation, IntPtr supervivientesCsvUtf8)
    {
        try
        {
            var supervivientes = new HashSet<ulong>();
            string? csv = Marshal.PtrToStringUTF8(supervivientesCsvUtf8);
            if (!string.IsNullOrWhiteSpace(csv))
            {
                foreach (string token in csv.Split(','))
                {
                    string limpio = token.Trim();
                    if (limpio.Length == 0)
                        continue;
                    if (!ulong.TryParse(limpio, out ulong entityId))
                    {
                        Log(4, $"PurgeSceneGeneration falló: superviviente inválido '{limpio}'; no se purga nada.");
                        return -1;
                    }
                    supervivientes.Add(entityId);
                }
            }
            var (_, fallidos) = DestruirEnBloque(supervivientes, generation);
            return fallidos > 0 ? -1 : 0;
        }
        catch (Exception ex)
        {
            Log(4, $"PurgeSceneGeneration falló: {ex.Message}");
            return -1;
        }
    }

    /// <summary>
    /// Purga por generación: destruye las instancias de generación
    /// vieja cuya entidad no sobrevive, re-sella los supervivientes
    /// a <paramref name="generacion"/> (también pasa a ser la
    /// generación vigente) y limpia wrappers, instanceIDs y cachés
    /// (Camera, SerializedFields, ScriptInspect) de los no
    /// supervivientes. Las instancias ya selladas con
    /// <paramref name="generacion"/> sobreviven y su entidad cuenta
    /// como superviviente para wrapper y código. Dos fases
    /// (OnDisable de todos los condenados, luego OnDestroy) bajo la
    /// guarda de teardown, con pasadas repetidas con tope.
    /// Devuelve cuántas instancias de script destruyó.
    /// </summary>
    public static int PurgarGeneracion(ulong generacion, HashSet<ulong> supervivientes)
    {
        // Null se lee como «ningún superviviente» (declarado).
        supervivientes ??= new HashSet<ulong>();
        return DestruirEnBloque(supervivientes, generacion).Destruidos;
    }

    // Tope de pasadas de teardown/purga: cada pasada destruye lo
    // condenado y lo que haya nacido durante los callbacks de la
    // anterior (código añadido en un OnDestroy); si un callback
    // crea sin fin, el tope corta y lo no destruido queda
    // registrado y reportado como fallido (sin limpieza forzada).
    // Aislamiento por componente: una excepción en un OnDisable/
    // OnDestroy se loguea y no impide destruir el resto; como en
    // Unity, esa instancia queda destruida igualmente.
    private const int MaxPasadasTeardown = 8;

    /// ¿Queda alguna instancia condenada por la purga sin destruir?
    private static bool HayCondenadosRestantes(
        HashSet<ulong> supervivientes, ulong? nuevaGeneracion)
    {
        lock (_sync)
        {
            foreach (GlassBehaviour instancia in _instances.Values)
            {
                if (instancia.Generation != nuevaGeneracion
                    && !supervivientes.Contains(instancia.EntityId))
                    return true;
            }
        }
        return false;
    }

    private static (int Destruidos, int Fallidos) DestruirEnBloque(
        HashSet<ulong>? supervivientes, ulong? nuevaGeneracion)
    {
        // Reentrancia: un OnDestroy que pide otro teardown/purga no
        // re-entra (destruiría dos veces la misma foto de condenados);
        // las pasadas del teardown exterior recogen lo que quede.
        if (EnTeardown)
        {
            Log(3, "Teardown/purga reentrante ignorado: el exterior recoge lo que quede.");
            return (0, 0);
        }
        bool todo = supervivientes is null;
        int totalDestruidos = 0;
        int fallidos = 0;
        // Perfil por fase del teardown (Stop/cambio de escena corre
        // síncrono en el hilo principal): sin esto, un Stop de
        // minutos en campo no dice si el tiempo va en recoger
        // condenados, en los OnDisable/OnDestroy del usuario o en
        // la limpieza de registros. Se acumula entre pasadas y se
        // loguea al final con los conteos.
        var relojTeardown = System.Diagnostics.Stopwatch.StartNew();
        double msFoto = 0, msOnDisable = 0, msOnDestroy = 0, msLimpieza = 0;
        int pasadasTeardown = 0;
        EntrarTeardown();
        try
        {
            // La generación nunca retrocede: una purga con generación
            // menor que la vigente se ejecuta contra la vigente.
            if (nuevaGeneracion is { } generacionPedida)
            {
                if (generacionPedida > _generacionActual)
                    _generacionActual = generacionPedida;
                nuevaGeneracion = _generacionActual;
            }

            for (int pasada = 0; pasada < MaxPasadasTeardown; pasada++)
            {
                pasadasTeardown++;
                long tFoto = System.Diagnostics.Stopwatch.GetTimestamp();
                // Supervivientes efectivos: los pedidos más las
                // entidades ya selladas con la generación nueva.
                HashSet<ulong>? efectivos = null;
                if (!todo)
                {
                    efectivos = new HashSet<ulong>(supervivientes!);
                    lock (_sync)
                    {
                        foreach (GlassBehaviour instancia in _instances.Values)
                        {
                            if (instancia.Generation == nuevaGeneracion)
                                efectivos.Add(instancia.EntityId);
                        }
                        // Re-sellar supervivientes de generación vieja
                        // y reconstruir el índice con la clave nueva.
                        foreach (GlassBehaviour instancia in _instances.Values)
                        {
                            if (instancia.Generation != nuevaGeneracion
                                && efectivos.Contains(instancia.EntityId))
                                instancia.Generation = nuevaGeneracion!.Value;
                        }
                        ReconstruirIndiceInstancias();
                    }
                }

                bool EsSuperviviente(ulong entityId)
                    => !todo && efectivos!.Contains(entityId);

                // --- Foto de condenados de esta pasada ---
                var instanciasCondenadas = new List<GlassBehaviour>();
                var setInstancias = new HashSet<GlassBehaviour>(
                    ReferenceEqualityComparer.Instance);
                lock (_sync)
                {
                    foreach (GlassBehaviour instancia in _instances.Values)
                    {
                        bool condenada = todo
                            || (instancia.Generation != nuevaGeneracion
                                && !efectivos!.Contains(instancia.EntityId));
                        if (condenada && setInstancias.Add(instancia))
                            instanciasCondenadas.Add(instancia);
                    }
                }

                var hostsCondenados = new List<GlassEngine.Core.Hosting.MonoBehaviourHost>();
                var setHosts = new HashSet<GlassEngine.Core.Hosting.MonoBehaviourHost>(
                    ReferenceEqualityComparer.Instance);
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host
                    in GlassEngine.Core.Hosting.MonoBehaviourRegistry.All)
                {
                    if (!todo && host.Generation != nuevaGeneracion
                        && EsSuperviviente(host.EntityId))
                        host.Generation = nuevaGeneracion!.Value;
                    if ((todo || !EsSuperviviente(host.EntityId)
                            || setInstancias.Contains(host))
                        && setHosts.Add(host))
                        hostsCondenados.Add(host);
                }
                foreach (GlassBehaviour instancia in instanciasCondenadas)
                {
                    if (instancia is GlassEngine.Core.Hosting.MonoBehaviourHost host
                        && setHosts.Add(host))
                        hostsCondenados.Add(host);
                }
                // Huéspedes solo en la cola de pendientes (destruidos
                // antes de su BeginFrame ya no están en el registro):
                // entran en el conjunto de limpieza para que la cola
                // quede vacía; a la lista de destrucción solo si
                // siguen vivos y condenados.
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host
                    in GlassEngine.Core.Hosting.MonoBehaviourHost.FotoPendientes())
                {
                    bool condenado = todo || !EsSuperviviente(host.EntityId)
                        || host.State == GlassEngine.Core.Hosting.HostState.Destroyed;
                    if (condenado && setHosts.Add(host)
                        && host.State != GlassEngine.Core.Hosting.HostState.Destroyed)
                        hostsCondenados.Add(host);
                }

                var fotoWrappers = UnityEngine.GameObject.FotoEntityMap();
                var wrappersCondenados = new Dictionary<ulong, UnityEngine.GameObject>();
                foreach (KeyValuePair<ulong, UnityEngine.GameObject> par in fotoWrappers)
                {
                    if (todo || !EsSuperviviente(par.Key))
                        wrappersCondenados[par.Key] = par.Value;
                }

                // Código sin huésped: registrado o colgando de un
                // wrapper condenado (un AddComponent inactivo puede
                // no estar en ninguna lista de CicloVidaCodigo).
                var codigoCondenado = new List<UnityEngine.MonoBehaviour>();
                var setCodigo = new HashSet<UnityEngine.MonoBehaviour>(
                    ReferenceEqualityComparer.Instance);
                void ConsiderarCodigo(UnityEngine.MonoBehaviour mb)
                {
                    if (mb.Host is not null)
                        return;
                    ulong entityId = mb.gameObject?.EntityId ?? 0;
                    if (!todo && efectivos!.Contains(entityId))
                        return;
                    // Ya destruido pero aún en alguna lista (Start
                    // pendientes): entra en el conjunto de limpieza
                    // en bloque, no en la lista de destrucción.
                    if (setCodigo.Add(mb) && !mb._cicloDestruido)
                        codigoCondenado.Add(mb);
                }
                foreach (UnityEngine.MonoBehaviour mb
                    in GlassEngine.Core.Hosting.CicloVidaCodigo.FotoRegistrados())
                    ConsiderarCodigo(mb);
                foreach (KeyValuePair<ulong, UnityEngine.GameObject> par in fotoWrappers)
                {
                    if (!todo && !wrappersCondenados.ContainsKey(par.Key))
                        continue;
                    if (par.Value is null)
                        continue;
                    foreach (UnityEngine.Component comp in par.Value.ComponentesInternos)
                    {
                        if (comp is UnityEngine.MonoBehaviour mb)
                            ConsiderarCodigo(mb);
                    }
                }
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host in hostsCondenados)
                {
                    // El wrapper del huésped ya se escaneó arriba si
                    // estaba en el mapa de entidades condenado; solo
                    // falta el huésped cuyo wrapper no está en el mapa.
                    if (wrappersCondenados.ContainsKey(host.EntityId))
                        continue;
                    UnityEngine.GameObject? goHost = host.Wrapped.gameObject;
                    if (goHost is null)
                        continue;
                    foreach (UnityEngine.Component comp in goHost.ComponentesInternos)
                    {
                        if (comp is UnityEngine.MonoBehaviour mb)
                            ConsiderarCodigo(mb);
                    }
                }

                bool hayCondenados = instanciasCondenadas.Count > 0
                    || hostsCondenados.Count > 0
                    || codigoCondenado.Count > 0
                    || wrappersCondenados.Count > 0;

                int destruidosPasada = 0;
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host in hostsCondenados)
                {
                    if (host.State != GlassEngine.Core.Hosting.HostState.Destroyed)
                        destruidosPasada++;
                }
                foreach (GlassBehaviour instancia in instanciasCondenadas)
                {
                    if (instancia is not GlassEngine.Core.Hosting.MonoBehaviourHost
                        && !instancia.Destruido)
                        destruidosPasada++;
                }
                destruidosPasada += codigoCondenado.Count;

                msFoto += MsDesde(tFoto);
                long tOnDisable = System.Diagnostics.Stopwatch.GetTimestamp();
                // --- Fase 1: OnDisable de todos los condenados ---
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host in hostsCondenados)
                {
                    try { host.OnDisable(); }
                    catch (Exception ex)
                    {
                        Log(4, $"Error en OnDisable de '{host.ClassName}' (entidad {host.EntityId}): {ex.Message}");
                    }
                }
                foreach (GlassBehaviour instancia in instanciasCondenadas)
                {
                    if (instancia is GlassEngine.Core.Hosting.MonoBehaviourHost
                        || instancia.Destruido)
                        continue;
                    try { instancia.OnDisable(); }
                    catch (Exception ex)
                    {
                        Log(4, $"Error en OnDisable de '{instancia.ClassName}' (entidad {instancia.EntityId}): {ex.Message}");
                    }
                }
                foreach (UnityEngine.MonoBehaviour mb in codigoCondenado)
                    GlassEngine.Core.Hosting.CicloVidaCodigo.EntregarOnDisableEnBloque(mb);

                msOnDisable += MsDesde(tOnDisable);
                long tOnDestroy = System.Diagnostics.Stopwatch.GetTimestamp();
                // --- Fase 2: OnDestroy de todos los condenados ---
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host in hostsCondenados)
                {
                    try { host.DestruirEnBloque(); }
                    catch (Exception ex)
                    {
                        Log(4, $"Error en OnDestroy de '{host.ClassName}' (entidad {host.EntityId}): {ex.Message}");
                    }
                }
                foreach (GlassBehaviour instancia in instanciasCondenadas)
                {
                    if (instancia is GlassEngine.Core.Hosting.MonoBehaviourHost
                        || instancia.Destruido)
                        continue;
                    instancia.Destruido = true;
                    try { instancia.OnDestroy(); }
                    catch (Exception ex)
                    {
                        Log(4, $"Error en OnDestroy de '{instancia.ClassName}' (entidad {instancia.EntityId}): {ex.Message}");
                    }
                }
                foreach (UnityEngine.MonoBehaviour mb in codigoCondenado)
                    GlassEngine.Core.Hosting.CicloVidaCodigo.DestruirEnBloque(mb);

                msOnDestroy += MsDesde(tOnDestroy);
                long tLimpieza = System.Diagnostics.Stopwatch.GetTimestamp();
                totalDestruidos += destruidosPasada;

                // --- Limpieza en bloque (sin Remove por objeto) ---
                lock (_sync)
                {
                    var quedan = new List<KeyValuePair<int, GlassBehaviour>>();
                    foreach (KeyValuePair<int, GlassBehaviour> par in _instances)
                    {
                        if (!setInstancias.Contains(par.Value))
                            quedan.Add(par);
                    }
                    _instances.Clear();
                    foreach (KeyValuePair<int, GlassBehaviour> par in quedan)
                        _instances[par.Key] = par.Value;
                    ReconstruirIndiceInstancias();
                }
                GlassEngine.Core.Hosting.MonoBehaviourRegistry.LimpiarEnBloque(setHosts);
                GlassEngine.Core.Hosting.MonoBehaviourHost.LimpiarPendientesEnBloque(setHosts);
                GlassEngine.Core.Hosting.CicloVidaCodigo.LimpiarEnBloque(setCodigo, todo);

                var entidadesCondenadas = new HashSet<ulong>(wrappersCondenados.Keys);
                foreach (GlassBehaviour instancia in instanciasCondenadas)
                    entidadesCondenadas.Add(instancia.EntityId);
                foreach (GlassEngine.Core.Hosting.MonoBehaviourHost host in hostsCondenados)
                    entidadesCondenadas.Add(host.EntityId);
                foreach (UnityEngine.MonoBehaviour mb in codigoCondenado)
                    entidadesCondenadas.Add(mb.gameObject?.EntityId ?? 0);

                foreach (KeyValuePair<ulong, UnityEngine.GameObject> par in wrappersCondenados)
                    par.Value?.MarcarDestruidoDeEscena();
                UnityEngine.GameObject.LimpiarEntityMapEnBloque(
                    new HashSet<ulong>(wrappersCondenados.Keys));
                UnityEngine.Object.PurgarInstanceIdsEnBloque(wrappersCondenados, todo);
                if (todo)
                    UnityEngine.Camera.VaciarCache();
                else
                    UnityEngine.Camera.PurgarCacheDestruidas();
                HashSet<ulong> supervivientesCache = todo
                    ? new HashSet<ulong>()
                    : efectivos!;
                GlassEngine.Core.Hosting.SerializedFields.PurgarCacheEntidades(
                    entidadesCondenadas, supervivientesCache);
                GlassEngine.Core.Hosting.ScriptInspect.PurgarEntidades(
                    entidadesCondenadas, supervivientesCache);

                msLimpieza += MsDesde(tLimpieza);
                if (todo)
                {
                    bool registrosVacios;
                    lock (_sync)
                    {
                        registrosVacios = _instances.Count == 0;
                    }
                    registrosVacios = registrosVacios
                        && !GlassEngine.Core.Hosting.MonoBehaviourRegistry.HayHosts
                        && !GlassEngine.Core.Hosting.MonoBehaviourHost.HayPendientes
                        && !GlassEngine.Core.Hosting.CicloVidaCodigo.HayRegistros
                        && UnityEngine.GameObject.FotoEntityMap().Count == 0;
                    if (registrosVacios)
                        break;
                }
                else if (!hayCondenados)
                {
                    break;
                }
            }

            // Tope de pasadas alcanzado con registros aún vivos
            // (callbacks creando sin fin): NO se vacía a la fuerza.
            // Lo no destruido queda registrado y se reporta como
            // fallido; Rust lo conserva y el próximo relevo reintenta.
            {
                int quedanInstancias;
                lock (_sync)
                {
                    quedanInstancias = _instances.Count;
                }
                bool quedanRegistros = todo
                    ? quedanInstancias > 0
                        || GlassEngine.Core.Hosting.MonoBehaviourRegistry.HayHosts
                        || GlassEngine.Core.Hosting.MonoBehaviourHost.HayPendientes
                        || GlassEngine.Core.Hosting.CicloVidaCodigo.HayRegistros
                        || UnityEngine.GameObject.FotoEntityMap().Count > 0
                    : quedanInstancias > 0 && HayCondenadosRestantes(supervivientes!, nuevaGeneracion);
                if (quedanRegistros)
                {
                    fallidos = Math.Max(fallidos, 1);
                    Log(4, $"Teardown/purga: tope de {MaxPasadasTeardown} pasadas con registros vivos; quedan registrados sin destruir (instancias vivas: {quedanInstancias}).");
                }
            }

            Log(2, $"Teardown/purga: {totalDestruidos} destruidos en {relojTeardown.Elapsed.TotalMilliseconds:F1} ms (foto {msFoto:F1} ms, OnDisable {msOnDisable:F1} ms, OnDestroy {msOnDestroy:F1} ms, limpieza {msLimpieza:F1} ms, {pasadasTeardown} pasada(s), todo={(todo ? "sí" : "no")}).");
            return (totalDestruidos, fallidos);
        }
        finally
        {
            SalirTeardown();
        }
    }

    private static double MsDesde(long t0)
        => (System.Diagnostics.Stopwatch.GetTimestamp() - t0)
            * 1000.0 / System.Diagnostics.Stopwatch.Frequency;

    // Punto de entrada del clic de botón del Canvas: Rust (glass_scripting)
    // lo resuelve de forma tolerante — un ensamblado sin este método arranca
    // igual y los clics solo quedan en el log de Rust.
    // Semántica: `action` es el nombre (campo «On Click Event» del Button)
    // de un método público sin parámetros del script adjunto a la entidad
    // del PROPIO botón, al estilo del UnityEvent de un Button de Unity.
    // Códigos de retorno: 0 = invocado; -1 = la entidad no tiene instancia
    // de script; -2 = el script no tiene ese método sin parámetros;
    // -3 = acción vacía; -4 = el método lanzó una excepción (ya logueada).
    [UnmanagedCallersOnly(EntryPoint = "InvokeButtonClick")]
    public static int InvokeButtonClick(ulong entityId, IntPtr actionUtf8)
    {
        string? action = Marshal.PtrToStringUTF8(actionUtf8);
        if (string.IsNullOrWhiteSpace(action))
        {
            return -3;
        }

        GlassBehaviour? target = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    target = inst;
                    break;
                }
            }
        }

        if (target is null)
        {
            Log(3, $"[Canvas UI] Clic en la entidad {entityId} (acción '{action}'): la entidad no tiene script; nada que invocar.");
            return -1;
        }

        var (scriptObject, scriptType) = ScriptTarget(target);

        var method = scriptType.GetMethod(
            action,
            BindingFlags.Public | BindingFlags.Instance,
            binder: null,
            types: Type.EmptyTypes,
            modifiers: null);
        if (method is null)
        {
            Log(3, $"[Canvas UI] Clic en la entidad {entityId}: el script '{scriptType.Name}' no tiene un método público sin parámetros llamado '{action}'.");
            return -2;
        }

        try
        {
            method.Invoke(scriptObject, null);
            Log(2, $"[Canvas UI] Botón de la entidad {entityId}: método '{action}' invocado en '{scriptType.Name}'.");
            return 0;
        }
        catch (Exception ex)
        {
            // Como en Update: una excepción de script jamás cruza la frontera
            // [UnmanagedCallersOnly]; se loguea y se devuelve código de error.
            var inner = ex is TargetInvocationException && ex.InnerException is not null ? ex.InnerException : ex;
            Log(4, $"[Canvas UI] Error invocando '{action}' en la entidad {entityId}: {inner.Message}");
            return -4;
        }
    }

    /// <summary>
    /// Objeto y tipo sobre los que se busca un método del script: en un
    /// huésped es el MonoBehaviour envuelto, despertado antes si su Awake
    /// seguía pendiente.
    /// </summary>
    private static (object Target, Type Type) ScriptTarget(GlassBehaviour instance)
    {
        if (instance is GlassEngine.Core.Hosting.MonoBehaviourHost host)
        {
            try { host.EnsureAwake(); }
            catch (Exception ex) { Log(4, $"Error en Awake (ScriptTarget): {ex.Message}"); }
            return (host.Wrapped, host.Wrapped.GetType());
        }
        return (instance, instance.GetType());
    }

    /// <summary>
    /// Entrega un evento de contacto a la instancia de script de entityId
    /// (Fase 1). kind: 0 = Enter, 1 = Stay, 2 = Exit; isTrigger: 0/1.
    /// Sin instancia en la entidad no hace nada (no es un error). Las
    /// excepciones del callback se capturan y se registran: un script roto
    /// no debe tumbar el motor.
    /// </summary>
    /// <summary>
    /// Punto de entrada nativo de los eventos de animación: el motor lo
    /// llama cuando el Animator de una entidad cruza un evento declarado
    /// en su controlador. Busca el behaviour de la entidad y le invoca
    /// OnAnimationEvent. Sin instancia no hace nada. Las excepciones se
    /// capturan y se registran: un script roto no debe tumbar el motor.
    /// </summary>
    /// <summary>
    /// Punto de entrada nativo de los cambios de estado de la FSM: el
    /// motor lo llama cuando el Animator de una entidad entra o sale
    /// de un estado. Busca el behaviour de la entidad y le invoca
    /// OnStateEnter u OnStateExit. Sin instancia no hace nada. Las
    /// excepciones se capturan y se registran.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "DispatchStateEvent")]
    public static void DispatchStateEvent(ulong entityId, IntPtr statePtr, int entered)
    {
        GlassBehaviour? instance = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    instance = inst;
                    break;
                }
            }
        }
        if (instance is null)
        {
            return;
        }
        string state = statePtr == IntPtr.Zero ? string.Empty : Marshal.PtrToStringUTF8(statePtr) ?? string.Empty;
        try
        {
            if (entered != 0) instance.OnStateEnter(state);
            else instance.OnStateExit(state);
        }
        catch (Exception ex)
        {
            Log(4, $"[{instance.GetType().Name}] Excepción en OnStateEnter/OnStateExit: {ex.GetType().Name}: {ex.Message}");
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "DispatchAnimEvent")]
    public static void DispatchAnimEvent(ulong entityId, IntPtr namePtr, float value, int hasValue, IntPtr textPtr)
    {
        GlassBehaviour? instance = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    instance = inst;
                    break;
                }
            }
        }
        if (instance is null)
        {
            return;
        }
        string name = namePtr == IntPtr.Zero ? string.Empty : Marshal.PtrToStringUTF8(namePtr) ?? string.Empty;
        string? text = textPtr == IntPtr.Zero ? null : Marshal.PtrToStringUTF8(textPtr);
        try
        {
            instance.OnAnimationEvent(name, hasValue != 0 ? value : null, text);
        }
        catch (Exception ex)
        {
            Log(4, $"[{instance.GetType().Name}] Excepción en OnAnimationEvent: {ex.GetType().Name}: {ex.Message}");
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private unsafe struct ContactInfoFfi
    {
        public float PointX, PointY, PointZ;
        public float NormalX, NormalY, NormalZ;
        public float Impulse;
        public float RelVelX, RelVelY, RelVelZ;

        // Extensión D5: 8 puntos en línea tras el prefijo histórico,
        // 8 floats por punto (Point xyz, Normal xyz, Separation,
        // Impulse): offset 40, 256 bytes. PointCount en offset 296;
        // tamaño total 300, espejo del ContactInfoFfi de Rust.
        public fixed float Points[64];
        public int PointCount;
    }

    [UnmanagedCallersOnly(EntryPoint = "DispatchContactEvent")]
    public static unsafe void DispatchContactEvent(ulong entityId, ulong otherEntityId, int kind, int isTrigger, IntPtr otherNamePtr,
        IntPtr contactPtrRaw)
    {
        ContactInfoFfi* contactPtr = (ContactInfoFfi*)(void*)contactPtrRaw;
        GlassBehaviour? instance = null;
        lock (_sync)
        {
            foreach (var inst in _instances.Values)
            {
                if (inst.EntityId == entityId)
                {
                    instance = inst;
                    break;
                }
            }
        }
        if (instance is null)
        {
            return;
        }
        bool trigger = isTrigger != 0;
        string otherName = otherNamePtr == IntPtr.Zero ? null : Marshal.PtrToStringUTF8(otherNamePtr);
        var punto = UnityEngine.Vector3.zero;
        var normal = UnityEngine.Vector3.zero;
        var relVel = UnityEngine.Vector3.zero;
        float impulso = 0f;
        ContactPoint[]? puntos = null;
        if (contactPtr != null)
        {
            punto = new UnityEngine.Vector3(contactPtr->PointX, contactPtr->PointY, contactPtr->PointZ);
            normal = new UnityEngine.Vector3(contactPtr->NormalX, contactPtr->NormalY, contactPtr->NormalZ);
            relVel = new UnityEngine.Vector3(contactPtr->RelVelX, contactPtr->RelVelY, contactPtr->RelVelZ);
            impulso = contactPtr->Impulse;
            // Puntos individuales (D5): los colliders quedan a null
            // (ver la nota en ContactPoint).
            int n = contactPtr->PointCount;
            if (n > 8) n = 8;
            if (n > 0)
            {
                puntos = new ContactPoint[n];
                for (int i = 0; i < n; i++)
                {
                    int b = i * 8;
                    puntos[i] = new ContactPoint
                    {
                        point = new UnityEngine.Vector3(
                            contactPtr->Points[b], contactPtr->Points[b + 1], contactPtr->Points[b + 2]),
                        normal = new UnityEngine.Vector3(
                            contactPtr->Points[b + 3], contactPtr->Points[b + 4], contactPtr->Points[b + 5]),
                        separation = contactPtr->Points[b + 6],
                        impulse = contactPtr->Points[b + 7],
                    };
                }
            }
        }
        // Unity entrega el manifiesto del contacto: un Enter/Stay sin
        // puntos individuales pero con punto/normal medios sintetiza un
        // ContactPoint, para que GetContact(0) no explote en scripts que
        // lo asumen (RCCP_Audio). Exit conserva vacío, como Unity.
        if (puntos is null && kind != 2 && !trigger)
            puntos = new[] { new ContactPoint { point = punto, normal = normal, separation = 0f, impulse = impulso } };
        var collision = new Collision(otherEntityId, trigger, otherName, punto, normal, impulso, relVel, puntos);
        try
        {
            switch (kind)
            {
                case 0:
                    if (trigger) instance.OnTriggerEnter(collision);
                    else instance.OnCollisionEnter(collision);
                    break;
                case 1:
                    if (trigger) instance.OnTriggerStay(collision);
                    else instance.OnCollisionStay(collision);
                    break;
                case 2:
                    if (trigger) instance.OnTriggerExit(collision);
                    else instance.OnCollisionExit(collision);
                    break;
                default:
                    Log(3, $"[RuntimeBridge] DispatchContactEvent: kind fuera de rango ({kind})");
                    break;
            }
        }
        catch (Exception ex)
        {
            Log(4, $"[{instance.GetType().Name}] Excepción en callback de contacto: {ex.GetType().Name}: {ex.Message}");
        }
    }

    // Ensamblados cuyos fallos de carga de tipos ya se registraron:
    // un ReflectionTypeLoadException descartaba tipos en silencio y
    // la clase parecía simplemente «no resuelta» (retest Lu af959bd).
    private static readonly HashSet<string> _loaderExceptionsReported = new(StringComparer.Ordinal);

    /// <summary>
    /// Tipos cargables de un ensamblado. Si algunos no cargan (base,
    /// interfaz o atributo ausente en la fachada cargada), se registra
    /// el motivo una vez por ensamblado en vez de descartarlos en
    /// silencio.
    /// </summary>
    private static Type[] TiposCargables(Assembly assembly)
    {
        try
        {
            return assembly.GetTypes();
        }
        catch (ReflectionTypeLoadException ex)
        {
            Type[] cargados = ex.Types.Where(t => t is not null).Cast<Type>().ToArray();
            string nombre = assembly.GetName().Name ?? assembly.FullName ?? "?";
            bool registrar;
            lock (_sync)
            {
                registrar = _loaderExceptionsReported.Add(nombre);
            }
            if (registrar)
            {
                string motivos = string.Join(" | ", ex.LoaderExceptions
                    .Where(e => e is not null)
                    .Select(e => e!.Message)
                    .Distinct()
                    .Take(5));
                Log(4, $"Tipos no cargables en el ensamblado '{nombre}': {cargados.Length}/{ex.Types.Length} tipos cargaron. Motivos: {motivos}");
            }
            return cargados;
        }
    }

    private static Type? ResolveType(string typeName)
    {
        lock (_sync)
        {
            if (_typeCache.TryGetValue(typeName, out Type? cached))
            {
                return cached;
            }
        }

        Type? resolved = ResolveTypeUncached(typeName);

        // Un fallo NO se cachea: la clase puede resolverse después de
        // cargar el ensamblado del proyecto (p. ej. el Inspector pide
        // el descriptor antes de que la compilación termine, o la
        // escena se abre antes de importar). Cachear el null dejaba
        // la clase irresoluble toda la sesión aunque el ensamblado
        // cargara luego (retest Lu .123: MinimalDemoCharacter).
        if (resolved is not null)
        {
            lock (_sync)
            {
                _typeCache[typeName] = resolved;
            }
        }
        return resolved;
    }

    /// <summary>
    /// Resuelve un nombre de clase a su Type (proyecto antes que fachada),
    /// para uso interno del motor (p. ej. la resolución de ScriptableObject
    /// por fileID/guid, paquete 2).
    /// </summary>
    internal static Type? ResolveTypeForAsset(string typeName) => ResolveType(typeName);

    private static Type? ResolveTypeUncached(string typeName)
    {
        Type? type = Type.GetType(typeName);
        if (type is not null)
        {
            return type;
        }

        // El ensamblado del proyecto vive en un ALC coleccionable y
        // no aparece en el AppDomain: se consulta aparte, ANTES que
        // la fachada, para que un script del proyecto pueda usar el
        // mismo nombre simple que una clase de la fachada.
        Assembly? projectAssembly = _projectAssembly;
        if (projectAssembly is not null)
        {
            type = projectAssembly.GetType(typeName);
            if (type is not null)
            {
                return type;
            }

            Type[] projectTypes = TiposCargables(projectAssembly);

            foreach (var candidate in projectTypes)
            {
                if (candidate.FullName == typeName || candidate.Name == typeName)
                {
                    return candidate;
                }
            }
        }

        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            type = assembly.GetType(typeName);
            if (type is not null)
            {
                return type;
            }
        }

        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            Type[] types = TiposCargables(assembly);

            foreach (var candidate in types)
            {
                if (candidate.FullName == typeName || candidate.Name == typeName)
                {
                    return candidate;
                }
            }
        }

        return null;
    }
}
