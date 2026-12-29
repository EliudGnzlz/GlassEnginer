using System;
using System.Collections.Generic;
using GlassEngine.Core;
using GlassEngine.Core.Interop;

namespace UnityEngine
{
    /// <summary>Evento de un clip de animación (datos).</summary>
    public class AnimationEvent
    {
        public float time { get; set; }
        public string functionName { get; set; } = "";
        public float floatParameter { get; set; }
        public int intParameter { get; set; }
        public string stringParameter { get; set; } = "";
        public Object? objectReferenceParameter { get; set; }
    }

    /// <summary>
    /// Clip de animación como datos. Divergencia v1: el clip no se
    /// reproduce desde este tipo (el Animator reproduce por nombre);
    /// los metadatos son fieles.
    /// </summary>
    public class AnimationClip : Object
    {
        /// <summary>Duración en segundos.</summary>
        public float length { get; set; }

        /// <summary>Fotogramas por segundo.</summary>
        public float frameRate { get; set; } = 60f;

        /// <summary>Modo de repetición.</summary>
        public WrapMode wrapMode { get; set; } = WrapMode.Default;

        /// <summary>Eventos del clip.</summary>
        public AnimationEvent[] events { get; set; } = Array.Empty<AnimationEvent>();

        /// <summary>Si el clip se repite.</summary>
        public bool isLooping => wrapMode == WrapMode.Loop || wrapMode == WrapMode.PingPong;

        /// <summary>Si el clip no tiene curvas.</summary>
        public bool empty => length <= 0f;
    }

    /// <summary>Controlador de animación en runtime (datos v1).</summary>
    public class RuntimeAnimatorController : Object
    {
        /// <summary>Clips del controlador (vacío en v1).</summary>
        public virtual AnimationClip[] animationClips => Array.Empty<AnimationClip>();
    }

    /// <summary>
    /// Controlador que sobrescribe clips de otro, como en Unity:
    /// indexador por clip original o por nombre sobre respaldo local.
    /// </summary>
    public class AnimatorOverrideController : RuntimeAnimatorController
    {
        private readonly Dictionary<string, AnimationClip> _porNombre = new();

        public AnimatorOverrideController()
        {
        }

        public AnimatorOverrideController(RuntimeAnimatorController controller)
        {
            runtimeAnimatorController = controller;
        }

        /// <summary>Controlador base sobrescrito.</summary>
        public RuntimeAnimatorController? runtimeAnimatorController { get; set; }

        /// <summary>Clip que sustituye al indicado por nombre.</summary>
        public AnimationClip? this[string name]
        {
            get => _porNombre.TryGetValue(name, out var clip) ? clip : null;
            set
            {
                if (value is null) _porNombre.Remove(name);
                else _porNombre[name] = value;
            }
        }

        /// <summary>Clip que sustituye al clip original.</summary>
        public AnimationClip? this[AnimationClip clip]
        {
            get => this[clip.name];
            set => this[clip.name] = value;
        }

        /// <summary>Aplica sobrescrituras en bloque, como en Unity.</summary>
        public void ApplyOverrides(
            List<KeyValuePair<AnimationClip, AnimationClip>> overrides)
        {
            foreach (var par in overrides)
                this[par.Key] = par.Value;
        }

        /// <summary>Lee las sobrescrituras en bloque, como en Unity.</summary>
        public void GetOverrides(
            List<KeyValuePair<AnimationClip, AnimationClip>> overrides)
        {
            overrides.Clear();
            foreach (var par in _porNombre)
                overrides.Add(new KeyValuePair<AnimationClip, AnimationClip>(
                    new AnimationClip { name = par.Key }, par.Value));
        }

        public override AnimationClip[] animationClips
        {
            get
            {
                var clips = new AnimationClip[_porNombre.Count];
                _porNombre.Values.CopyTo(clips, 0);
                return clips;
            }
        }
    }

    /// <summary>Objetivo IK de un avatar humanoide (valores oficiales).</summary>
    public enum AvatarIKGoal
    {
        LeftFoot = 0,
        RightFoot = 1,
        LeftHand = 2,
        RightHand = 3,
    }

    /// <summary>Pista IK de un avatar humanoide (valores oficiales).</summary>
    public enum AvatarIKHint
    {
        LeftKnee = 0,
        RightKnee = 1,
        LeftElbow = 2,
        RightElbow = 3,
    }

    /// <summary>
    /// Comportamiento de estado del Animator, como en Unity. El motor invoca
    /// de verdad los callbacks de estado y de máquina: <see cref="OnStateEnter"/>
    /// en el primer frame del estado, <see cref="OnStateUpdate"/> en cada frame
    /// salvo el primero y el último, <see cref="OnStateExit"/> en el último
    /// frame, y <see cref="OnStateMachineEnter"/> / <see cref="OnStateMachineExit"/>
    /// al entrar y salir de la máquina.
    /// <para>
    /// Deuda v1: <see cref="OnStateMove"/> y <see cref="OnStateIK"/> están
    /// declarados pero el motor no los invoca todavía; no hay fase de root
    /// motion ni de IK que los sostenga.
    /// </para>
    /// </summary>
    public class StateMachineBehaviour : ScriptableObject
    {
        /// <summary>Primer frame del estado (el motor lo invoca).</summary>
        public virtual void OnStateEnter(Animator animator, AnimatorStateInfo stateInfo, int layerIndex) { }
        /// <summary>Cada frame del estado salvo el primero y el último (el motor lo invoca).</summary>
        public virtual void OnStateUpdate(Animator animator, AnimatorStateInfo stateInfo, int layerIndex) { }
        /// <summary>Último frame del estado (el motor lo invoca).</summary>
        public virtual void OnStateExit(Animator animator, AnimatorStateInfo stateInfo, int layerIndex) { }
        /// <summary>Deuda v1: declarado sin invocar; el motor no tiene fase de root motion.</summary>
        public virtual void OnStateMove(Animator animator, AnimatorStateInfo stateInfo, int layerIndex) { }
        /// <summary>Deuda v1: declarado sin invocar; el motor no tiene fase de IK.</summary>
        public virtual void OnStateIK(Animator animator, AnimatorStateInfo stateInfo, int layerIndex) { }
        /// <summary>Al entrar en la máquina de estados (el motor lo invoca).</summary>
        public virtual void OnStateMachineEnter(Animator animator, int stateMachinePathHash) { }
        /// <summary>Al salir de la máquina de estados (el motor lo invoca).</summary>
        public virtual void OnStateMachineExit(Animator animator, int stateMachinePathHash) { }
    }

    /// <summary>
    /// Bloque de propiedades de material por renderer, como en
    /// Unity. Divergencia v1: los valores viven en respaldo local
    /// sin efecto GPU todavía.
    /// </summary>
    public class MaterialPropertyBlock
    {
        private readonly Dictionary<string, float> _floats = new();
        private readonly Dictionary<string, int> _ints = new();
        private readonly Dictionary<string, Color> _colores = new();
        private readonly Dictionary<string, Vector4> _vectores = new();
        private readonly Dictionary<string, Texture> _texturas = new();

        /// <summary>Si el bloque no tiene propiedades.</summary>
        public bool isEmpty =>
            _floats.Count == 0 && _ints.Count == 0 && _colores.Count == 0 &&
            _vectores.Count == 0 && _texturas.Count == 0;

        public void Clear()
        {
            _floats.Clear(); _ints.Clear(); _colores.Clear();
            _vectores.Clear(); _texturas.Clear();
        }

        public void SetFloat(string name, float value) => _floats[Clave(name)] = value;
        public void SetFloat(int nameID, float value) => _floats[nameID.ToString()] = value;
        public float GetFloat(int nameID) => _floats.TryGetValue(nameID.ToString(), out var v) ? v : 0f;
        public void SetInt(int nameID, int value) => _ints[nameID.ToString()] = value;
        public int GetInt(int nameID) => _ints.TryGetValue(nameID.ToString(), out var v) ? v : 0;
        public void SetColor(int nameID, Color value) => _colores[nameID.ToString()] = value;
        public Color GetColor(int nameID) =>
            _colores.TryGetValue(nameID.ToString(), out var v) ? v : Color.clear;
        public void SetVector(int nameID, Vector4 value) => _vectores[nameID.ToString()] = value;
        public Vector4 GetVector(int nameID) =>
            _vectores.TryGetValue(nameID.ToString(), out var v) ? v : Vector4.zero;
        public void SetTexture(int nameID, Texture value) => _texturas[nameID.ToString()] = value;
        public Texture? GetTexture(int nameID) =>
            _texturas.TryGetValue(nameID.ToString(), out var v) ? v : null;
        public float GetFloat(string name) => _floats.TryGetValue(Clave(name), out var v) ? v : 0f;
        public void SetInt(string name, int value) => _ints[Clave(name)] = value;
        public int GetInt(string name) => _ints.TryGetValue(Clave(name), out var v) ? v : 0;
        public void SetColor(string name, Color value) => _colores[Clave(name)] = value;
        public Color GetColor(string name) =>
            _colores.TryGetValue(Clave(name), out var v) ? v : Color.clear;
        public void SetVector(string name, Vector4 value) => _vectores[Clave(name)] = value;
        public Vector4 GetVector(string name) =>
            _vectores.TryGetValue(Clave(name), out var v) ? v : Vector4.zero;
        public void SetTexture(string name, Texture value) => _texturas[Clave(name)] = value;
        public Texture? GetTexture(string name) =>
            _texturas.TryGetValue(Clave(name), out var v) ? v : null;
        /// Color que llega a GPU (.147): _BaseColor manda sobre _Color,
        /// igual que Material.SetColor; tambien acepta SetVector.
        internal bool IntentarColorGpu(out Color color)
        {
            foreach (string nombre in new[] { "_BaseColor", "_Color" })
            {
                string clave = Clave(nombre);
                if (_colores.TryGetValue(clave, out color)) return true;
                if (_vectores.TryGetValue(clave, out var v))
                {
                    color = new Color(v.x, v.y, v.z, v.w);
                    return true;
                }
            }
            color = Color.clear;
            return false;
        }

        internal void CopiarA(MaterialPropertyBlock destino)
        {
            destino.Clear();
            foreach (var kv in _floats) destino._floats[kv.Key] = kv.Value;
            foreach (var kv in _ints) destino._ints[kv.Key] = kv.Value;
            foreach (var kv in _colores) destino._colores[kv.Key] = kv.Value;
            foreach (var kv in _vectores) destino._vectores[kv.Key] = kv.Value;
            foreach (var kv in _texturas) destino._texturas[kv.Key] = kv.Value;
        }

        // Nombre e id son la misma propiedad, como en Unity:
        // la clave interna es siempre el id.
        private static string Clave(string name) =>
            Shader.PropertyToID(name).ToString();

        public bool HasProperty(string name) => HasProperty(Shader.PropertyToID(name));

        public bool HasProperty(int nameID)
        {
            string clave = nameID.ToString();
            return _floats.ContainsKey(clave) || _ints.ContainsKey(clave) ||
                _colores.ContainsKey(clave) || _vectores.ContainsKey(clave) ||
                _texturas.ContainsKey(clave);
        }
    }

    /// <summary>
    /// Estela tras un objeto en movimiento, como en Unity.
    /// Divergencia v1: datos fieles en respaldo local, sin dibujo.
    /// </summary>
    /// <summary>Renderer de un sistema de partículas, como en Unity:
    /// tipo propio para que los scripts lo distingan de otros
    /// renderers (is/as/GetComponent).</summary>
    public class ParticleSystemRenderer : Renderer
    {
        public ParticleSystemRenderMode renderMode { get; set; } = ParticleSystemRenderMode.Billboard;
        public float lengthScale { get; set; } = 2f;
        public float velocityScale { get; set; }
        public float cameraVelocityScale { get; set; }
        public float normalDirection { get; set; } = 1f;
        public float minParticleSize { get; set; }
        public float maxParticleSize { get; set; } = 0.5f;
        public ParticleSystemRenderSpace alignment { get; set; } = ParticleSystemRenderSpace.View;
        public Vector3 pivot { get; set; }
        public bool enableGPUInstancing { get; set; }
        public bool allowRoll { get; set; } = true;
        public bool freeformStretching { get; set; }
        public bool rotateWithStretchDirection { get; set; } = true;
        public Mesh mesh { get; set; }
        public Material trailMaterial { get; set; }
    }

    public enum ParticleSystemRenderMode
    {
        Billboard, Stretch, HorizontalBillboard, VerticalBillboard, Mesh, None
    }

    public enum ParticleSystemRenderSpace
    {
        View, World, Local, Facing, Velocity
    }

    public class TrailRenderer : Renderer
    {
        /// <summary>Segundos que vive la estela.</summary>
        public float time { get; set; } = 5f;

        /// <summary>Ancho al inicio.</summary>
        public float startWidth { get; set; } = 1f;

        /// <summary>Ancho al final.</summary>
        public float endWidth { get; set; } = 1f;

        /// <summary>Color al inicio.</summary>
        public Color startColor { get; set; } = Color.white;

        /// <summary>Color al final.</summary>
        public Color endColor { get; set; } = Color.white;

        /// <summary>Distancia mínima entre vértices.</summary>
        public float minVertexDistance { get; set; } = 0.1f;

        /// <summary>Si emite estela.</summary>
        public bool emitting { get; set; } = true;

        public float widthMultiplier { get; set; } = 1f;
        public AnimationCurve widthCurve { get; set; } = AnimationCurve.Linear(0f, 1f, 1f, 1f);
        public Gradient colorGradient { get; set; } = new Gradient();
        public LineTextureMode textureMode { get; set; } = LineTextureMode.Stretch;
        public LineAlignment alignment { get; set; } = LineAlignment.View;
        public int numCornerVertices { get; set; }
        public int numCapVertices { get; set; }
        public bool generateLightingData { get; set; }
        public float shadowBias { get; set; }
        public bool autodestruct { get; set; }

        private readonly List<Vector3> _posiciones = new();

        /// <summary>Número de posiciones de la estela.</summary>
        public int positionCount
        {
            get => _posiciones.Count;
            set
            {
                while (_posiciones.Count < value) _posiciones.Add(Vector3.zero);
                while (_posiciones.Count > value) _posiciones.RemoveAt(_posiciones.Count - 1);
            }
        }

        /// <summary>Fija una posición.</summary>
        public void SetPosition(int index, Vector3 position) => _posiciones[index] = position;

        /// <summary>Lee una posición.</summary>
        public Vector3 GetPosition(int index) => _posiciones[index];

        /// <summary>Fija todas las posiciones, como en Unity.</summary>
        public void SetPositions(Vector3[] positions)
        {
            _posiciones.Clear();
            _posiciones.AddRange(positions);
        }

        /// <summary>Lee todas las posiciones, como en Unity.</summary>
        public int GetPositions(Vector3[] positions)
        {
            int n = System.Math.Min(positions.Length, _posiciones.Count);
            for (int i = 0; i < n; i++) positions[i] = _posiciones[i];
            return n;
        }

        /// <summary>Vacía la estela (v1: sin dibujo, no-op declarado).</summary>
        public void Clear() => _posiciones.Clear();
    }

    /// <summary>Recibe callbacks de serialización, como en Unity.</summary>
    public interface ISerializationCallbackReceiver
    {
        void OnBeforeSerialize();
        void OnAfterDeserialize();
    }

    /// <summary>Oyente de audio de la escena, como en Unity. El
    /// activo se registra al habilitarse y su posición alimenta la
    /// atenuación espacial de las fuentes; volume/pause se aplican
    /// de verdad al volumen efectivo de cada AudioSource.</summary>
    public class AudioListener : Behaviour
    {
        private static AudioListener? _activo;

        /// <summary>Volumen global aplicado a todas las fuentes.</summary>
        public static float volume { get; set; } = 1f;

        /// <summary>Pausa global: las fuentes suenan a volumen 0.</summary>
        public static bool pause { get; set; }

        internal static Vector3 PosicionActual =>
            _activo != null ? _activo.transform.position : Vector3.zero;

        protected virtual void OnEnable()
        {
            _activo = this;
            // Los filtros de su GameObject procesan todo lo que
            // llega al oyente, como en Unity (.150). Límite
            // declarado del DSP: el delay del eco del listener
            // queda en 500 ms (la pista principal no se recrea y
            // kira fija el delay al crear el efecto); en la
            // fuente el delay sí es exacto.
            RuntimeBridge.SetListenerFilters(FiltrosAudio.Recoger(gameObject));
        }

        protected virtual void OnDisable()
        {
            if (_activo == this)
            {
                _activo = null;
                // Sin listener activo la cadena principal vuelve a
                // neutro: ningún filtro queda colgado (peces .150).
                RuntimeBridge.SetListenerFilters(new FiltrosFuenteFfi());
            }
        }
    }

    /// <summary>
    /// Recoge los filtros de audio del GameObject de una fuente y
    /// los empuja al motor (.150). Mecanismo de Unity: los filtros
    /// viven en el mismo GameObject que el AudioSource y procesan
    /// su señal; un filtro desactivado no procesa. El cambio de
    /// propiedad o de <c>enabled</c> durante Play se aplica en
    /// caliente a la fuente viva.
    /// </summary>
    internal static class FiltrosAudio
    {
        internal static FiltrosFuenteFfi Recoger(GameObject? go)
        {
            var f = new FiltrosFuenteFfi();
            if (go == null) return f;
            var low = go.GetComponent<AudioLowPassFilter>();
            if (low != null && low.enabled)
            {
                f.Flags |= 1;
                f.LowCutoff = low.cutoffFrequency;
                f.LowQ = low.lowpassResonanceQ;
            }
            var high = go.GetComponent<AudioHighPassFilter>();
            if (high != null && high.enabled)
            {
                f.Flags |= 2;
                f.HighCutoff = high.cutoffFrequency;
                f.HighQ = high.highpassResonanceQ;
            }
            var dist = go.GetComponent<AudioDistortionFilter>();
            if (dist != null && dist.enabled)
            {
                f.Flags |= 4;
                f.DistortionLevel = dist.distortionLevel;
            }
            var reverb = go.GetComponent<AudioReverbFilter>();
            if (reverb != null && reverb.enabled
                && reverb.reverbPreset != AudioReverbPreset.Off)
            {
                f.Flags |= 8;
                f.ReverbDecayTime = reverb.decayTime;
                f.ReverbRoom = reverb.room;
                f.ReverbLevel = reverb.reverbLevel;
                f.ReverbDecayHfRatio = reverb.decayHFRatio;
            }
            var echo = go.GetComponent<AudioEchoFilter>();
            if (echo != null && echo.enabled)
            {
                f.Flags |= 16;
                f.EchoDelayMs = echo.delay;
                f.EchoDecayRatio = echo.decayRatio;
                f.EchoDryMix = echo.dryMix;
                f.EchoWetMix = echo.wetMix;
            }
            return f;
        }

        /// <summary>
        /// Empuja el estado actual a la fuente viva del mismo
        /// GameObject, si suena; y si el GameObject lleva el
        /// AudioListener, a la cadena del oyente (procesa todo).
        /// </summary>
        // Contador de supresión (.151): al aplicar valores
        // serializados los setters no empujan estado a medias ni
        // un filtro apagado encendido por defecto; se empuja una
        // vez al final con el estado completo.
        private static int _suprimirEmpuje;

        internal static void Empujar(Component filtro)
        {
            if (_suprimirEmpuje > 0) return;
            var go = filtro.gameObject;
            if (go == null) return;
            go.GetComponent<AudioSource>()?.AplicarFiltrosEnCaliente();
            var listener = go.GetComponent<AudioListener>();
            if (listener != null && listener.enabled)
                RuntimeBridge.SetListenerFilters(Recoger(go));
        }

        internal static float Acotar(float v, float min, float max, float defecto)
            => float.IsFinite(v) ? Math.Clamp(v, min, max) : defecto;

        /// <summary>
        /// Aplica los valores serializados importados (.151) al
        /// filtro recién materializado desde la escena: en Unity el
        /// componente ya viene con sus valores autorados. Los
        /// setters acotan; el empuje a la fuente/listener vivos se
        /// suprime durante la aplicación y se hace una vez al final
        /// con el estado completo (un filtro apagado nunca procesa
        /// encendido por defecto). Sin JSON (sin
        /// puente o entidad sin filtros) quedan los defectos.
        /// </summary>
        internal static void AplicarSerializado(Component filtro, ulong entityId)
        {
            string? json = RuntimeBridge.AudioFiltersJson(entityId);
            if (string.IsNullOrEmpty(json)) return;
            _suprimirEmpuje++;
            try
            {
                using var doc = System.Text.Json.JsonDocument.Parse(json);
                var raiz = doc.RootElement;
                switch (filtro)
                {
                    case AudioLowPassFilter low when raiz.TryGetProperty("low_pass", out var lp):
                        low.cutoffFrequency = Num(lp, "cutoff_frequency", low.cutoffFrequency);
                        low.lowpassResonanceQ = Num(lp, "resonance_q", low.lowpassResonanceQ);
                        low.enabled = Bool(lp, "enabled", low.enabled);
                        break;
                    case AudioHighPassFilter high when raiz.TryGetProperty("high_pass", out var hp):
                        high.cutoffFrequency = Num(hp, "cutoff_frequency", high.cutoffFrequency);
                        high.highpassResonanceQ = Num(hp, "resonance_q", high.highpassResonanceQ);
                        high.enabled = Bool(hp, "enabled", high.enabled);
                        break;
                    case AudioDistortionFilter dist when raiz.TryGetProperty("distortion", out var di):
                        dist.distortionLevel = Num(di, "distortion_level", dist.distortionLevel);
                        dist.enabled = Bool(di, "enabled", dist.enabled);
                        break;
                    case AudioEchoFilter echo when raiz.TryGetProperty("echo", out var ec):
                        echo.delay = Num(ec, "delay", echo.delay);
                        echo.decayRatio = Num(ec, "decay_ratio", echo.decayRatio);
                        echo.dryMix = Num(ec, "dry_mix", echo.dryMix);
                        echo.wetMix = Num(ec, "wet_mix", echo.wetMix);
                        echo.enabled = Bool(ec, "enabled", echo.enabled);
                        break;
                    case AudioReverbFilter reverb when raiz.TryGetProperty("reverb", out var rv):
                        // Preset primero (peces .151): si el setter
                        // cargara el bundle del preset como Unity,
                        // los valores serializados de abajo mandan,
                        // igual que al deserializar en Unity.
                        if (rv.TryGetProperty("reverb_preset", out var preset)
                            && preset.TryGetInt32(out int presetValor)
                            && presetValor >= 0 && presetValor <= 27)
                            reverb.reverbPreset = (AudioReverbPreset)presetValor;
                        reverb.dryLevel = Num(rv, "dry_level", reverb.dryLevel);
                        reverb.room = Num(rv, "room", reverb.room);
                        reverb.roomHF = Num(rv, "room_hf", reverb.roomHF);
                        reverb.roomLF = Num(rv, "room_lf", reverb.roomLF);
                        reverb.decayTime = Num(rv, "decay_time", reverb.decayTime);
                        reverb.decayHFRatio = Num(rv, "decay_hf_ratio", reverb.decayHFRatio);
                        reverb.reflectionsLevel = Num(rv, "reflections_level", reverb.reflectionsLevel);
                        reverb.reflectionsDelay = Num(rv, "reflections_delay", reverb.reflectionsDelay);
                        reverb.reverbLevel = Num(rv, "reverb_level", reverb.reverbLevel);
                        reverb.reverbDelay = Num(rv, "reverb_delay", reverb.reverbDelay);
                        reverb.hfReference = Num(rv, "hf_reference", reverb.hfReference);
                        reverb.lfReference = Num(rv, "lf_reference", reverb.lfReference);
                        reverb.density = Num(rv, "density", reverb.density);
                        reverb.diffusion = Num(rv, "diffusion", reverb.diffusion);
                        reverb.enabled = Bool(rv, "enabled", reverb.enabled);
                        break;
                }
            }
            catch (System.Text.Json.JsonException)
            {
                // JSON ilegible del puente: quedan los defectos de
                // Unity, nunca un filtro a medias.
            }
            finally
            {
                _suprimirEmpuje--;
            }
            Empujar(filtro);
        }

        private static float Num(System.Text.Json.JsonElement obj, string clave, float defecto)
            => obj.TryGetProperty(clave, out var v) && v.TryGetSingle(out float f) && float.IsFinite(f)
                ? f : defecto;

        private static bool Bool(System.Text.Json.JsonElement obj, string clave, bool defecto)
            => obj.TryGetProperty(clave, out var v)
                && (v.ValueKind == System.Text.Json.JsonValueKind.True
                    || v.ValueKind == System.Text.Json.JsonValueKind.False)
                ? v.GetBoolean() : defecto;
    }

    /// <summary>
    /// Filtro paso-alto de audio: pasa los agudos de la fuente de su
    /// GameObject y corta por debajo del cutoff, como en Unity.
    /// Cutoff 10..22000 Hz (defecto 5000), Q 1..10 (defecto 1);
    /// fuera de rango se acota, como hace Unity.
    /// </summary>
    public class AudioHighPassFilter : Behaviour
    {
        private float _cutoffFrequency = 5000f;
        private float _highpassResonanceQ = 1f;

        public float cutoffFrequency
        {
            get => _cutoffFrequency;
            set { _cutoffFrequency = FiltrosAudio.Acotar(value, 10f, 22000f, 5000f); FiltrosAudio.Empujar(this); }
        }

        public float highpassResonanceQ
        {
            get => _highpassResonanceQ;
            set { _highpassResonanceQ = FiltrosAudio.Acotar(value, 1f, 10f, 1f); FiltrosAudio.Empujar(this); }
        }

        internal override void OnEnabledChanged(bool value) => FiltrosAudio.Empujar(this);
    }

    /// <summary>
    /// Filtro paso-bajo de audio: pasa los graves de la fuente de su
    /// GameObject y atenúa por encima del cutoff, como en Unity.
    /// Cutoff 10..22000 Hz (defecto 5000), Q 1..10 (defecto 1).
    /// </summary>
    public class AudioLowPassFilter : Behaviour
    {
        private float _cutoffFrequency = 5000f;
        private float _lowpassResonanceQ = 1f;

        public float cutoffFrequency
        {
            get => _cutoffFrequency;
            set { _cutoffFrequency = FiltrosAudio.Acotar(value, 10f, 22000f, 5000f); FiltrosAudio.Empujar(this); }
        }

        public float lowpassResonanceQ
        {
            get => _lowpassResonanceQ;
            set { _lowpassResonanceQ = FiltrosAudio.Acotar(value, 1f, 10f, 1f); FiltrosAudio.Empujar(this); }
        }

        internal override void OnEnabledChanged(bool value) => FiltrosAudio.Empujar(this);
    }

    /// <summary>
    /// Filtro de distorsión de audio de la fuente de su GameObject.
    /// distortionLevel 0..1 (defecto 0.5), como en Unity.
    /// </summary>
    public class AudioDistortionFilter : Behaviour
    {
        private float _distortionLevel = 0.5f;

        public float distortionLevel
        {
            get => _distortionLevel;
            set { _distortionLevel = FiltrosAudio.Acotar(value, 0f, 1f, 0.5f); FiltrosAudio.Empujar(this); }
        }

        internal override void OnEnabledChanged(bool value) => FiltrosAudio.Empujar(this);
    }

    /// <summary>
    /// Filtro de eco de audio de la fuente de su GameObject: repite
    /// el sonido tras <c>delay</c> ms atenuando según
    /// <c>decayRatio</c>, como en Unity. Delay 10..5000 ms (defecto
    /// 500), decayRatio 0..1 (defecto 0.5). El delay se fija al
    /// nacer la voz: cambiarlo en caliente surte efecto en la
    /// siguiente reproducción (límite declarado del DSP).
    /// </summary>
    public class AudioEchoFilter : Behaviour
    {
        private float _delay = 500f;
        private float _decayRatio = 0.5f;

        public float delay
        {
            get => _delay;
            set { _delay = FiltrosAudio.Acotar(value, 10f, 5000f, 500f); FiltrosAudio.Empujar(this); }
        }

        public float decayRatio
        {
            get => _decayRatio;
            set { _decayRatio = FiltrosAudio.Acotar(value, 0f, 1f, 0.5f); FiltrosAudio.Empujar(this); }
        }

        private float _dryMix = 1f;
        private float _wetMix = 1f;

        /// <summary>Volumen de la señal original (0..1, defecto 1).</summary>
        public float dryMix
        {
            get => _dryMix;
            set { _dryMix = FiltrosAudio.Acotar(value, 0f, 1f, 1f); FiltrosAudio.Empujar(this); }
        }

        /// <summary>Volumen de la señal con eco (0..1, defecto 1).</summary>
        public float wetMix
        {
            get => _wetMix;
            set { _wetMix = FiltrosAudio.Acotar(value, 0f, 1f, 1f); FiltrosAudio.Empujar(this); }
        }

        internal override void OnEnabledChanged(bool value) => FiltrosAudio.Empujar(this);
    }

    /// <summary>Preajustes de reverberación de Unity.</summary>
    public enum AudioReverbPreset
    {
        Off = 0, Generic = 1, PaddedCell = 2, Room = 3, Bathroom = 4,
        LivingRoom = 5, Stoneroom = 6, Auditorium = 7, Concerthall = 8,
        Cave = 9, Arena = 10, Hangar = 11, CarpetedHallway = 12,
        Hallway = 13, StoneCorridor = 14, Alley = 15, Forest = 16,
        City = 17, Mountains = 18, Quarry = 19, Plain = 20,
        ParkingLot = 21, SewerPipe = 22, Underwater = 23, Drugged = 24,
        Dizzy = 25, Psychotic = 26, User = 27,
    }

    /// <summary>
    /// Filtro de reverberación de la fuente de su GameObject. Los
    /// mandos con equivalente en el DSP (decayTime, room,
    /// reverbLevel, decayHFRatio) procesan de verdad; el resto se
    /// guarda con sus defectos de Unity. Con preset Off no procesa,
    /// como en Unity. Límite declarado: un preset distinto de
    /// User/Off no carga el bundle EAX de Unity (sin tabla oficial
    /// publicada); procesa con los parámetros guardados.
    /// </summary>
    public class AudioReverbFilter : Behaviour
    {
        private AudioReverbPreset _reverbPreset = AudioReverbPreset.Generic;
        private float _decayTime = 1.49f;
        private float _room = -1000f;
        private float _reverbLevel = 200f;
        private float _decayHFRatio = 0.83f;

        public AudioReverbPreset reverbPreset
        {
            get => _reverbPreset;
            set { _reverbPreset = value; FiltrosAudio.Empujar(this); }
        }

        public float dryLevel { get; set; }
        public float room
        {
            get => _room;
            set { _room = FiltrosAudio.Acotar(value, -10000f, 0f, -1000f); FiltrosAudio.Empujar(this); }
        }
        public float roomHF { get; set; } = -100f;
        public float roomLF { get; set; }
        public float decayTime
        {
            get => _decayTime;
            set { _decayTime = FiltrosAudio.Acotar(value, 0.1f, 20f, 1.49f); FiltrosAudio.Empujar(this); }
        }
        public float decayHFRatio
        {
            get => _decayHFRatio;
            set { _decayHFRatio = FiltrosAudio.Acotar(value, 0.1f, 2f, 0.83f); FiltrosAudio.Empujar(this); }
        }
        public float reflectionsLevel { get; set; } = -2602f;
        public float reflectionsDelay { get; set; } = 0.007f;
        public float reverbLevel
        {
            get => _reverbLevel;
            set { _reverbLevel = FiltrosAudio.Acotar(value, -10000f, 2000f, 200f); FiltrosAudio.Empujar(this); }
        }
        public float reverbDelay { get; set; } = 0.011f;
        public float hfReference { get; set; } = 5000f;
        public float lfReference { get; set; } = 250f;
        public float density { get; set; } = 100f;
        public float diffusion { get; set; } = 100f;

        internal override void OnEnabledChanged(bool value) => FiltrosAudio.Empujar(this);
    }

    /// <summary>Motor de una articulación con bisagra.</summary>
    public struct JointMotor
    {
        public float targetVelocity;
        public float force;
        public bool freeSpin;
    }

    /// <summary>Límites de una articulación.</summary>
    public struct JointLimits
    {
        public float min;
        public float max;
        public float bounciness;
        public float bounceMinVelocity;
        public float contactDistance;
    }

    /// <summary>Base de articulaciones físicas (datos v1).</summary>
    public class Joint : Component
    {
        /// <summary>Cuerpo conectado (respaldo local v1).</summary>
        public Rigidbody? connectedBody { get; set; }

        /// <summary>Ancla local.</summary>
        public Vector3 anchor { get; set; }

        /// <summary>Eje principal local (Unity Joint.axis).</summary>
        public Vector3 axis { get; set; } = Vector3.right;

        /// <summary>Si los cuerpos conectados colisionan entre sí.</summary>
        public bool enableCollision { get; set; }

        /// <summary>Fuerza de rotura.</summary>
        public float breakForce { get; set; } = float.PositiveInfinity;

        /// <summary>Par de rotura.</summary>
        public float breakTorque { get; set; } = float.PositiveInfinity;
    }

    /// <summary>Articulación de muelle (datos v1).</summary>
    public class SpringJoint : Joint
    {
        public float spring { get; set; }
        public float damper { get; set; }
        public float minDistance { get; set; }
        public float maxDistance { get; set; }
        public float tolerance { get; set; } = 0.025f;
    }

    /// <summary>Articulación fija (datos v1).</summary>
    public class FixedJoint : Joint
    {
    }

    /// <summary>
    /// Articulación con bisagra; la simula glass_physics con un
    /// GenericJoint de Rapier desde el autorado de la escena.
    /// </summary>
    public class HingeJoint : Joint
    {
        public bool useMotor { get; set; }
        public JointMotor motor { get; set; }
        public bool useLimits { get; set; }
        public JointLimits limits { get; set; }
        public float angle { get; set; }
        public float velocity { get; set; }
    }
}

namespace UnityEngine.Animations
{
    /// <summary>Fuente de una restricción de animación.</summary>
    public struct ConstraintSource
    {
        public Transform sourceTransform;
        public float weight;
    }

    /// <summary>Interfaz común de constraints, como en Unity.</summary>
    public interface IConstraint
    {
        bool constraintActive { get; set; }
        float weight { get; set; }
        int sourceCount { get; }
        int AddSource(ConstraintSource source);
        ConstraintSource GetSource(int index);
        void SetSource(int index, ConstraintSource source);
        void RemoveSource(int index);
    }

    /// <summary>
    /// Base de constraints. Divergencia v1: datos en respaldo
    /// local, sin aplicar al transform todavía.
    /// </summary>
    public abstract class ConstraintBase : Behaviour, IConstraint
    {
        private readonly List<ConstraintSource> _fuentes = new();

        /// <summary>Si la restricción está activa.</summary>
        public bool constraintActive { get; set; }

        /// <summary>Peso de la restricción.</summary>
        public float weight { get; set; } = 1f;

        /// <summary>Número de fuentes.</summary>
        public int sourceCount => _fuentes.Count;

        /// <summary>Añade una fuente y devuelve su índice.</summary>
        public int AddSource(ConstraintSource source)
        {
            _fuentes.Add(source);
            return _fuentes.Count - 1;
        }

        /// <summary>Fuente por índice.</summary>
        public ConstraintSource GetSource(int index) => _fuentes[index];

        /// <summary>Fija la fuente por índice.</summary>
        public void SetSource(int index, ConstraintSource source) => _fuentes[index] = source;

        /// <summary>Quita la fuente por índice, como en Unity.</summary>
        public void RemoveSource(int index) => _fuentes.RemoveAt(index);
    }

    /// <summary>Restricción de padre, como en Unity.</summary>
    public class ParentConstraint : ConstraintBase { }

    /// <summary>Restricción de posición, como en Unity.</summary>
    public class PositionConstraint : ConstraintBase
    {
        public Vector3 translationOffset { get; set; }
        public Axis translationAxis { get; set; } = Axis.X | Axis.Y | Axis.Z;
    }

    /// <summary>Restricción de rotación, como en Unity.</summary>
    public class RotationConstraint : ConstraintBase
    {
        public Vector3 rotationOffset { get; set; }
        public Axis rotationAxis { get; set; } = Axis.X | Axis.Y | Axis.Z;
    }

    /// <summary>Restricción de escala, como en Unity.</summary>
    public class ScaleConstraint : ConstraintBase
    {
        public Vector3 scaleOffset { get; set; } = Vector3.one;
        public Axis scalingAxis { get; set; } = Axis.X | Axis.Y | Axis.Z;
    }

    /// <summary>Restricción de apuntado, como en Unity.</summary>
    public class AimConstraint : ConstraintBase
    {
        public Vector3 aimVector { get; set; } = Vector3.forward;
        public Vector3 upVector { get; set; } = Vector3.up;
        public Vector3 worldUpVector { get; set; } = Vector3.up;
        public Transform? worldUpObject { get; set; }
        public Axis rotationAxis { get; set; } = Axis.X | Axis.Y | Axis.Z;
    }

    /// <summary>Restricción de mirada, como en Unity.</summary>
    public class LookAtConstraint : ConstraintBase
    {
        public float roll { get; set; }
        public bool useUpObject { get; set; }
        public Transform? worldUpObject { get; set; }
    }

    /// <summary>Ejes de constraint, como en Unity.</summary>
    [System.Flags]
    public enum Axis { None = 0, X = 1, Y = 2, Z = 4 }
}
