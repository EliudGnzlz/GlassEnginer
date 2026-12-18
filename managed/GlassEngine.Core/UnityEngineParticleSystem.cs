using System;
using System.Collections.Generic;

// Fachada F8: ParticleSystem de Unity.
//
// El sistema de partículas: el componente que emite, simula y dibuja
// partículas. En Unity es un Component como otro cualquiera (se pide
// con GetComponent, se referencia en campos serializados y se marca
// con RequireComponent), con sus módulos (main, emission, shape...)
// que son structs con referencia al sistema: leer o escribir un
// campo del módulo toca el estado del sistema. Aquí el sistema es
// real: guarda sus partículas en memoria, emite con Emit, avanza con
// Simulate y las devuelve con GetParticles/SetParticles, que es lo
// que usan los rastros de disparo y los efectos de boca de NeoFPS
// (Play/Stop con hijos, Emit por longitud, reposición de puntos por
// Get/SetParticles). El dibujado en el viewport del motor queda para
// el render: la simulación y la API son las de Unity.

namespace UnityEngine
{
    /// <summary>Espacio en el que se simulan las partículas (valores de Unity).</summary>
    public enum ParticleSystemSimulationSpace
    {
        Local = 0,
        World = 1,
        Custom = 2,
    }

    /// <summary>Qué hace Stop con las partículas vivas (valores de Unity).</summary>
    public enum ParticleSystemStopBehavior
    {
        StopEmitting = 0,
        StopEmittingAndClear = 1,
    }

    /// <summary>Cómo se define una curva de módulo (valores de Unity).</summary>
    public enum ParticleSystemCurveMode
    {
        Constant = 0,
        Curve = 1,
        TwoCurves = 2,
        TwoConstants = 3,
    }

    /// <summary>Forma del emisor (valores de Unity).</summary>
    public enum ParticleSystemShapeType
    {
        Sphere = 0,
        SphereShell = 1,
        Hemisphere = 2,
        HemisphereShell = 3,
        Cone = 4,
        Box = 5,
        Mesh = 6,
        ConeShell = 7,
        ConeVolume = 8,
        ConeVolumeShell = 9,
        Circle = 10,
        CircleEdge = 11,
        SingleSidedEdge = 12,
        MeshRenderer = 13,
        SkinnedMeshRenderer = 14,
        BoxShell = 15,
        BoxEdge = 16,
        Donut = 17,
        Rectangle = 18,
        Sprite = 19,
        SpriteRenderer = 20,
    }

    /// <summary>De dónde toma el emisor su velocidad (valores de Unity).</summary>
    public enum ParticleSystemEmitterVelocityMode
    {
        Transform = 0,
        Rigidbody = 1,
        Custom = 2,
    }

    /// <summary>Componente del sistema de partículas de Unity.</summary>
    public class ParticleSystem : Component
    {
        /// <summary>Una partícula viva: lo que Get/SetParticles mueve.</summary>
        public struct Particle
        {
            public Vector3 position;
            public Vector3 velocity;
            public Vector3 animatedVelocity;
            public Vector3 totalVelocity;
            public float remainingLifetime;
            public float startLifetime;
            public float size;
            public Vector3 size3D;
            public Vector3 rotation;
            public Vector3 rotation3D;
            public Vector3 angularVelocity;
            public Vector3 angularVelocity3D;
            public Color color;
            public Color startColor;
            public uint randomSeed;
        }

        /// <summary>Un valor que puede ser constante, curva o rango (valores de Unity).</summary>
        public struct MinMaxCurve
        {
            public ParticleSystemCurveMode mode;
            public float constant;
            public float constantMin;
            public float constantMax;
            public AnimationCurve curve;
            public AnimationCurve curveMin;
            public AnimationCurve curveMax;
            public float curveMultiplier;

            public MinMaxCurve(float constant)
            {
                mode = ParticleSystemCurveMode.Constant;
                this.constant = constant;
                constantMin = constant;
                constantMax = constant;
                curve = null;
                curveMin = null;
                curveMax = null;
                curveMultiplier = 1f;
            }

            public MinMaxCurve(float min, float max)
            {
                mode = ParticleSystemCurveMode.TwoConstants;
                constant = max;
                constantMin = min;
                constantMax = max;
                curve = null;
                curveMin = null;
                curveMax = null;
                curveMultiplier = 1f;
            }

            public MinMaxCurve(float multiplier, AnimationCurve curve)
            {
                mode = ParticleSystemCurveMode.Curve;
                constant = 0f;
                constantMin = 0f;
                constantMax = 0f;
                this.curve = curve;
                curveMin = null;
                curveMax = null;
                curveMultiplier = multiplier;
            }

            public MinMaxCurve(float multiplier, AnimationCurve min, AnimationCurve max)
            {
                mode = ParticleSystemCurveMode.TwoCurves;
                constant = 0f;
                constantMin = 0f;
                constantMax = 0f;
                curve = null;
                curveMin = min;
                curveMax = max;
                curveMultiplier = multiplier;
            }

            public static implicit operator MinMaxCurve(float constant) => new(constant);

            public float Evaluate(float time)
            {
                return mode switch
                {
                    ParticleSystemCurveMode.Constant => constant,
                    ParticleSystemCurveMode.Curve => curve == null ? 0f : curve.Evaluate(time) * curveMultiplier,
                    ParticleSystemCurveMode.TwoConstants => constantMax,
                    ParticleSystemCurveMode.TwoCurves => curveMax == null ? 0f : curveMax.Evaluate(time) * curveMultiplier,
                    _ => constant,
                };
            }

            public float Evaluate(float time, float lerpFactor)
            {
                return mode switch
                {
                    ParticleSystemCurveMode.TwoConstants => Mathf.Lerp(constantMin, constantMax, lerpFactor),
                    ParticleSystemCurveMode.TwoCurves => curveMin == null || curveMax == null
                        ? 0f
                        : Mathf.Lerp(curveMin.Evaluate(time), curveMax.Evaluate(time), lerpFactor) * curveMultiplier,
                    _ => Evaluate(time),
                };
            }
        }

        /// <summary>Un gradiente de color (valores de Unity, mínimo útil).</summary>
        public struct Gradient
        {
            public GradientColorKey[] colorKeys;
            public GradientAlphaKey[] alphaKeys;
            public GradientMode mode;

            public Gradient()
            {
                colorKeys = new[] { new GradientColorKey(Color.white, 0f), new GradientColorKey(Color.white, 1f) };
                alphaKeys = new[] { new GradientAlphaKey(1f, 0f), new GradientAlphaKey(1f, 1f) };
                mode = GradientMode.Blend;
            }

            public Color Evaluate(float time)
            {
                if (colorKeys == null || colorKeys.Length == 0)
                {
                    return Color.white;
                }
                if (colorKeys.Length == 1)
                {
                    return colorKeys[0].color;
                }
                var t = Mathf.Clamp01(time);
                for (var i = 0; i < colorKeys.Length - 1; i++)
                {
                    var a = colorKeys[i];
                    var b = colorKeys[i + 1];
                    if (t >= a.time && t <= b.time)
                    {
                        var f = b.time > a.time ? (t - a.time) / (b.time - a.time) : 0f;
                        return Color.Lerp(a.color, b.color, f);
                    }
                }
                return colorKeys[colorKeys.Length - 1].color;
            }
        }

        /// <summary>Una clave de color de un gradiente (valores de Unity).</summary>
        public struct GradientColorKey
        {
            public Color color;
            public float time;

            public GradientColorKey(Color color, float time)
            {
                this.color = color;
                this.time = time;
            }
        }

        /// <summary>Una clave de alfa de un gradiente (valores de Unity).</summary>
        public struct GradientAlphaKey
        {
            public float alpha;
            public float time;

            public GradientAlphaKey(float alpha, float time)
            {
                this.alpha = alpha;
                this.time = time;
            }
        }

        /// <summary>Cómo se mezclan las claves de un gradiente (valores de Unity).</summary>
        public enum GradientMode
        {
            Blend = 0,
            Fixed = 1,
            Perlin = 2,
        }

        /// <summary>Un color que puede ser fijo, gradiente o rango (valores de Unity).</summary>
        public struct MinMaxGradient
        {
            public ParticleSystemGradientMode mode;
            public Color color;
            public Color colorMin;
            public Color colorMax;
            public Gradient gradient;
            public Gradient gradientMin;
            public Gradient gradientMax;

            public MinMaxGradient(Color color)
            {
                mode = ParticleSystemGradientMode.Color;
                this.color = color;
                colorMin = color;
                colorMax = color;
                gradient = new Gradient();
                gradientMin = new Gradient();
                gradientMax = new Gradient();
            }

            public MinMaxGradient(Gradient gradient)
            {
                mode = ParticleSystemGradientMode.Gradient;
                color = Color.white;
                colorMin = Color.white;
                colorMax = Color.white;
                this.gradient = gradient;
                gradientMin = new Gradient();
                gradientMax = new Gradient();
            }

            public static implicit operator MinMaxGradient(Color color) => new(color);

            public Color Evaluate(float time)
            {
                return mode switch
                {
                    ParticleSystemGradientMode.Color => color,
                    ParticleSystemGradientMode.Gradient => gradient.Evaluate(time),
                    ParticleSystemGradientMode.TwoColors => colorMax,
                    ParticleSystemGradientMode.TwoGradients => gradientMax.Evaluate(time),
                    ParticleSystemGradientMode.RandomColor => colorMax,
                    _ => color,
                };
            }
        }

        /// <summary>Cómo se define un gradiente de módulo (valores de Unity).</summary>
        public enum ParticleSystemGradientMode
        {
            Color = 0,
            Gradient = 1,
            TwoColors = 2,
            TwoGradients = 3,
            RandomColor = 4,
        }

        /// <summary>Parámetros de una emisión manual (valores de Unity).</summary>
        public struct EmitParams
        {
            public Vector3 position;
            public Vector3 velocity;
            public float startLifetime;
            public float startSize;
            public Vector3 startSize3D;
            public Vector3 rotation;
            public Vector3 rotation3D;
            public Vector3 angularVelocity;
            public Vector3 angularVelocity3D;
            public Color startColor;
            public uint randomSeed;
            public bool applyShapeToPosition;
        }

        /// <summary>Módulo principal: duración, vida, velocidad, espacio (valores de Unity).</summary>
        public struct MainModule
        {
            private readonly ParticleSystem _sistema;

            internal MainModule(ParticleSystem sistema)
            {
                _sistema = sistema;
            }

            public bool enabled
            {
                get => _sistema._mainEnabled;
                set => _sistema._mainEnabled = value;
            }

            public float duration
            {
                get => _sistema._mainDuration;
                set => _sistema._mainDuration = Math.Max(0f, value);
            }

            public bool loop
            {
                get => _sistema._mainLoop;
                set => _sistema._mainLoop = value;
            }

            public bool prewarm
            {
                get => _sistema._mainPrewarm;
                set => _sistema._mainPrewarm = value;
            }

            public bool playOnAwake
            {
                get => _sistema._mainPlayOnAwake;
                set => _sistema._mainPlayOnAwake = value;
            }

            public MinMaxCurve startDelay
            {
                get => _sistema._mainStartDelay;
                set => _sistema._mainStartDelay = value;
            }

            public MinMaxCurve startLifetime
            {
                get => _sistema._mainStartLifetime;
                set => _sistema._mainStartLifetime = value;
            }

            public MinMaxCurve startSpeed
            {
                get => _sistema._mainStartSpeed;
                set => _sistema._mainStartSpeed = value;
            }

            public MinMaxCurve startSize
            {
                get => _sistema._mainStartSize;
                set => _sistema._mainStartSize = value;
            }

            public MinMaxCurve startRotation
            {
                get => _sistema._mainStartRotation;
                set => _sistema._mainStartRotation = value;
            }

            /// <summary>Rotación inicial en X (respaldo; el nativo aún solo lee startRotation).</summary>
            public MinMaxCurve startRotationX
            {
                get => _sistema._mainStartRotationX;
                set => _sistema._mainStartRotationX = value;
            }

            /// <summary>Rotación inicial en Y (respaldo; el nativo aún solo lee startRotation).</summary>
            public MinMaxCurve startRotationY
            {
                get => _sistema._mainStartRotationY;
                set => _sistema._mainStartRotationY = value;
            }

            /// <summary>Rotación inicial en Z (respaldo; el nativo aún solo lee startRotation).</summary>
            public MinMaxCurve startRotationZ
            {
                get => _sistema._mainStartRotationZ;
                set => _sistema._mainStartRotationZ = value;
            }

            public MinMaxGradient startColor
            {
                get => _sistema._mainStartColor;
                set => _sistema._mainStartColor = value;
            }

            public float gravityModifier
            {
                get => _sistema._mainGravityModifier;
                set => _sistema._mainGravityModifier = value;
            }

            public ParticleSystemSimulationSpace simulationSpace
            {
                get => _sistema._mainSimulationSpace;
                set => _sistema._mainSimulationSpace = value;
            }

            public Transform customSimulationSpace
            {
                get => _sistema._mainCustomSimulationSpace;
                set => _sistema._mainCustomSimulationSpace = value;
            }

            public int maxParticles
            {
                get => _sistema._mainMaxParticles;
                set => _sistema._mainMaxParticles = Math.Max(0, value);
            }

            public ParticleSystemEmitterVelocityMode emitterVelocityMode
            {
                get => _sistema._mainEmitterVelocityMode;
                set => _sistema._mainEmitterVelocityMode = value;
            }
        }

        /// <summary>Módulo de emisión: ritmo y ráfagas (valores de Unity).</summary>
        public struct EmissionModule
        {
            private readonly ParticleSystem _sistema;

            internal EmissionModule(ParticleSystem sistema)
            {
                _sistema = sistema;
            }

            public bool enabled
            {
                get => _sistema._emissionEnabled;
                set => _sistema._emissionEnabled = value;
            }

            public float rateOverTimeMultiplier
            {
                get => _sistema._emissionRateOverTime.constant;
                set => _sistema._emissionRateOverTime =
                    new MinMaxCurve(value);
            }

            public float rateOverDistanceMultiplier
            {
                get => _sistema._emissionRateOverDistance.constant;
                set => _sistema._emissionRateOverDistance =
                    new MinMaxCurve(value);
            }

            public MinMaxCurve rateOverTime
            {
                get => _sistema._emissionRateOverTime;
                set => _sistema._emissionRateOverTime = value;
            }

            public MinMaxCurve rateOverDistance
            {
                get => _sistema._emissionRateOverDistance;
                set => _sistema._emissionRateOverDistance = value;
            }

            public int burstCount => _sistema._emissionBursts.Count;

            public void SetBursts(Burst[] bursts)
            {
                _sistema._emissionBursts.Clear();
                if (bursts != null)
                {
                    _sistema._emissionBursts.AddRange(bursts);
                }
            }

            public Burst[] GetBursts()
            {
                return _sistema._emissionBursts.ToArray();
            }
        }

        /// <summary>Una ráfaga de emisión (valores de Unity).</summary>
        public struct Burst
        {
            public float time;
            public MinMaxCurve count;
            public short minCount;
            public short maxCount;
            public int cycleCount;
            public float repeatInterval;

            public Burst(float time, MinMaxCurve count)
            {
                this.time = time;
                this.count = count;
                minCount = 0;
                maxCount = 0;
                cycleCount = 1;
                repeatInterval = 0f;
            }

            public Burst(float time, short minCount, short maxCount)
            {
                this.time = time;
                count = new MinMaxCurve(minCount, maxCount);
                this.minCount = minCount;
                this.maxCount = maxCount;
                cycleCount = 1;
                repeatInterval = 0f;
            }
        }

        /// <summary>Módulo de forma: de dónde salen las partículas (valores de Unity).</summary>
        public struct ShapeModule
        {
            private readonly ParticleSystem _sistema;

            internal ShapeModule(ParticleSystem sistema)
            {
                _sistema = sistema;
            }

            public bool enabled
            {
                get => _sistema._shapeEnabled;
                set => _sistema._shapeEnabled = value;
            }

            public ParticleSystemShapeType shapeType
            {
                get => _sistema._shapeType;
                set => _sistema._shapeType = value;
            }

            public float radius
            {
                get => _sistema._shapeRadius;
                set => _sistema._shapeRadius = Math.Max(0f, value);
            }

            public float angle
            {
                get => _sistema._shapeAngle;
                set => _sistema._shapeAngle = value;
            }

            public float length
            {
                get => _sistema._shapeLength;
                set => _sistema._shapeLength = Math.Max(0f, value);
            }

            public Vector3 box
            {
                get => _sistema._shapeBox;
                set => _sistema._shapeBox = value;
            }

            public Vector3 position
            {
                get => _sistema._shapePosition;
                set => _sistema._shapePosition = value;
            }

            public Vector3 rotation
            {
                get => _sistema._shapeRotation;
                set => _sistema._shapeRotation = value;
            }

            public Vector3 scale
            {
                get => _sistema._shapeScale;
                set => _sistema._shapeScale = value;
            }

            public float arc
            {
                get => _sistema._shapeArc;
                set => _sistema._shapeArc = value;
            }
        }

        // Estado de los módulos (lo que los structs leen y escriben).
        private bool _mainEnabled = true;
        private float _mainDuration = 5f;
        private bool _mainLoop = true;
        private bool _mainPrewarm;
        private bool _mainPlayOnAwake = true;
        private MinMaxCurve _mainStartDelay = new(0f);
        private MinMaxCurve _mainStartLifetime = new(5f);
        private MinMaxCurve _mainStartSpeed = new(5f);
        private MinMaxCurve _mainStartSize = new(1f);
        private MinMaxCurve _mainStartRotation = new(0f);
        // Rotación inicial por eje (frente núcleo): respaldo en el
        // dueño como el resto del MainModule; el nativo aún solo
        // lee _mainStartRotation (divergencia declarada).
        private MinMaxCurve _mainStartRotationX = new(0f);
        private MinMaxCurve _mainStartRotationY = new(0f);
        private MinMaxCurve _mainStartRotationZ = new(0f);
        private MinMaxGradient _mainStartColor = new(Color.white);
        private float _mainGravityModifier;
        private ParticleSystemSimulationSpace _mainSimulationSpace = ParticleSystemSimulationSpace.Local;
        private Transform _mainCustomSimulationSpace;
        private int _mainMaxParticles = 1000;
        private ParticleSystemEmitterVelocityMode _mainEmitterVelocityMode = ParticleSystemEmitterVelocityMode.Transform;
        private bool _emissionEnabled = true;
        private MinMaxCurve _emissionRateOverTime = new(10f);
        private MinMaxCurve _emissionRateOverDistance = new(0f);
        private readonly List<Burst> _emissionBursts = new();
        private bool _shapeEnabled = true;
        private ParticleSystemShapeType _shapeType = ParticleSystemShapeType.Cone;
        private float _shapeRadius = 1f;
        private float _shapeAngle = 25f;
        private float _shapeLength = 5f;
        private Vector3 _shapeBox = Vector3.one;
        private Vector3 _shapePosition = Vector3.zero;
        private Vector3 _shapeRotation = Vector3.zero;
        private Vector3 _shapeScale = Vector3.one;
        private float _shapeArc = 360f;

        // Estado de la simulación.
        private readonly List<Particle> _particulas = new();
        private bool _estaSonando;
        private bool _estaPausado;
        private float _tiempo;
        private uint _semillaAleatoria = 1;

        /// <summary>Módulo principal del sistema.</summary>
        public MainModule main => new(this);

        /// <summary>Módulo de emisión del sistema.</summary>
        public EmissionModule emission => new(this);

        /// <summary>Módulo de forma del sistema.</summary>
        public ShapeModule shape => new(this);

        /// <summary>¿Está sonando (emitiendo o con partículas vivas)?</summary>
        public bool isPlaying => _estaSonando;

        /// <summary>¿Está emitiendo ahora mismo?</summary>
        public bool isEmitting => _estaSonando && !_estaPausado && _emissionEnabled;

        /// <summary>¿Está parado (sin partículas vivas)?</summary>
        public bool isStopped => !_estaSonando && _particulas.Count == 0;

        /// <summary>¿Está en pausa?</summary>
        public bool isPaused => _estaPausado;

        /// <summary>Número de partículas vivas.</summary>
        public int particleCount => _particulas.Count;

        /// <summary>Tiempo simulado del sistema.</summary>
        public float time => _tiempo;

        /// <summary>Semilla del azar del sistema.</summary>
        public uint randomSeed
        {
            get => _semillaAleatoria;
            set => _semillaAleatoria = value;
        }

        /// <summary>Empieza a emitir (con hijos si se pide, como en Unity).</summary>
        public void Play()
        {
            Play(false);
        }

        /// <summary>Empieza a emitir; con hijos, arranca los sistemas hijos.</summary>
        public void Play(bool withChildren)
        {
            _estaSonando = true;
            _estaPausado = false;
            if (withChildren && gameObject != null)
            {
                foreach (var hijo in GetComponentsInChildren<ParticleSystem>())
                {
                    if (!ReferenceEquals(hijo, this))
                    {
                        hijo.Play(true);
                    }
                }
            }
        }

        /// <summary>Para de emitir; las vivas siguen hasta morir.</summary>
        public void Stop()
        {
            Stop(false, ParticleSystemStopBehavior.StopEmitting);
        }

        /// <summary>Para de emitir; con hijos, para los sistemas hijos.</summary>
        public void Stop(bool withChildren)
        {
            Stop(withChildren, ParticleSystemStopBehavior.StopEmitting);
        }

        /// <summary>Para de emitir; StopEmittingAndClear borra además las vivas.</summary>
        public void Stop(bool withChildren, ParticleSystemStopBehavior stopBehavior)
        {
            _estaSonando = false;
            _estaPausado = false;
            if (stopBehavior == ParticleSystemStopBehavior.StopEmittingAndClear)
            {
                _particulas.Clear();
            }
            if (withChildren && gameObject != null)
            {
                foreach (var hijo in GetComponentsInChildren<ParticleSystem>())
                {
                    if (!ReferenceEquals(hijo, this))
                    {
                        hijo.Stop(true, stopBehavior);
                    }
                }
            }
        }

        /// <summary>Pausa la simulación (las partículas se quedan).</summary>
        public void Pause()
        {
            Pause(false);
        }

        /// <summary>Pausa la simulación; con hijos, pausa los sistemas hijos.</summary>
        public void Pause(bool withChildren)
        {
            _estaPausado = true;
            if (withChildren && gameObject != null)
            {
                foreach (var hijo in GetComponentsInChildren<ParticleSystem>())
                {
                    if (!ReferenceEquals(hijo, this))
                    {
                        hijo.Pause(true);
                    }
                }
            }
        }

        /// <summary>Borra todas las partículas vivas (no toca el estado de emisión).</summary>
        public void Clear()
        {
            Clear(false);
        }

        /// <summary>Borra todas las partículas vivas; con hijos, las de los hijos.</summary>
        public void Clear(bool withChildren)
        {
            _particulas.Clear();
            if (withChildren && gameObject != null)
            {
                foreach (var hijo in GetComponentsInChildren<ParticleSystem>())
                {
                    if (!ReferenceEquals(hijo, this))
                    {
                        hijo.Clear(true);
                    }
                }
            }
        }

        /// <summary>Emite partículas con los valores del módulo principal.</summary>
        public void Emit(int count)
        {
            for (var i = 0; i < count; i++)
            {
                EmitirUna(new EmitParams());
            }
        }

        /// <summary>Emite partículas con los parámetros dados.</summary>
        public void Emit(EmitParams emitParams, int count)
        {
            for (var i = 0; i < count; i++)
            {
                EmitirUna(emitParams);
            }
        }

        private void EmitirUna(EmitParams parametros)
        {
            if (_particulas.Count >= _mainMaxParticles)
            {
                return;
            }

            var vida = parametros.startLifetime > 0f
                ? parametros.startLifetime
                : _mainStartLifetime.constant;
            var tamano = parametros.startSize > 0f
                ? parametros.startSize
                : _mainStartSize.constant;
            var color = parametros.startColor;
            if (color.a == 0f && color.r == 0f && color.g == 0f && color.b == 0f)
            {
                color = _mainStartColor.Evaluate(0f);
            }
            var velocidad = parametros.velocity;
            if (velocidad == Vector3.zero)
            {
                velocidad = _mainStartSpeed.constant * Vector3.up;
            }

            _particulas.Add(new Particle
            {
                position = gameObject == null ? parametros.position : transform.TransformPoint(parametros.position),
                velocity = velocidad,
                animatedVelocity = Vector3.zero,
                totalVelocity = velocidad,
                remainingLifetime = vida,
                startLifetime = vida,
                size = tamano,
                size3D = new Vector3(tamano, tamano, tamano),
                rotation = parametros.rotation,
                rotation3D = parametros.rotation3D,
                angularVelocity = parametros.angularVelocity,
                angularVelocity3D = parametros.angularVelocity3D,
                color = color,
                startColor = color,
                randomSeed = parametros.randomSeed != 0 ? parametros.randomSeed : _semillaAleatoria++,
            });
        }

        /// <summary>Avanza la simulación (mueve y envejece las partículas).</summary>
        public void Simulate(float t)
        {
            Simulate(t, false, false);
        }

        /// <summary>Avanza la simulación; con hijos, simula los sistemas hijos.</summary>
        public void Simulate(float t, bool withChildren)
        {
            Simulate(t, withChildren, false);
        }

        /// <summary>Avanza la simulación; restart vuelve a empezar desde cero.</summary>
        public void Simulate(float t, bool withChildren, bool restart)
        {
            if (restart)
            {
                _particulas.Clear();
                _tiempo = 0f;
            }

            if (!_estaPausado)
            {
                _tiempo += t;
                for (var i = _particulas.Count - 1; i >= 0; i--)
                {
                    var p = _particulas[i];
                    p.remainingLifetime -= t;
                    if (p.remainingLifetime <= 0f)
                    {
                        _particulas.RemoveAt(i);
                        continue;
                    }
                    p.position += p.velocity * t;
                    p.velocity += new Vector3(0f, -9.81f * _mainGravityModifier, 0f) * t;
                    p.totalVelocity = p.velocity;
                    _particulas[i] = p;
                }
            }

            if (withChildren && gameObject != null)
            {
                foreach (var hijo in GetComponentsInChildren<ParticleSystem>())
                {
                    if (!ReferenceEquals(hijo, this))
                    {
                        hijo.Simulate(t, true, restart);
                    }
                }
            }
        }

        /// <summary>Copia las partículas vivas al arreglo (devuelve cuántas).</summary>
        public int GetParticles(Particle[] particles)
        {
            return GetParticles(particles, _particulas.Count);
        }

        /// <summary>Copia hasta size partículas vivas al arreglo (devuelve cuántas).</summary>
        public int GetParticles(Particle[] particles, int size)
        {
            if (particles == null)
            {
                return 0;
            }
            var n = Math.Min(size, Math.Min(_particulas.Count, particles.Length));
            for (var i = 0; i < n; i++)
            {
                particles[i] = _particulas[i];
            }
            return n;
        }

        /// <summary>Escribe las partículas del arreglo en el sistema.</summary>
        public void SetParticles(Particle[] particles, int count)
        {
            SetParticles(particles, count, 0);
        }

        /// <summary>Escribe count partículas desde offset en el sistema.</summary>
        public void SetParticles(Particle[] particles, int count, int offset)
        {
            if (particles == null)
            {
                return;
            }
            var n = Math.Min(count, Math.Min(particles.Length - offset, _mainMaxParticles));
            if (n <= 0)
            {
                return;
            }
            _particulas.Clear();
            for (var i = 0; i < n; i++)
            {
                _particulas.Add(particles[offset + i]);
            }
        }
    }
}
