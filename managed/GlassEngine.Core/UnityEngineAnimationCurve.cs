using System;
using System.Collections.Generic;

// Fachada F6: AnimationCurve y Keyframe de Unity.
//
// La curva de animación de propósito general: claves con tangentes
// y evaluación Hermite cúbica, con los modos de envoltura de Unity
// (ClampForever, Loop, PingPong, Once). En Unity la clase NO es un
// Object: es un dato serializable plano, y así vive aquí. Los
// scripts de NeoFPS la usan para el balanceo de cámara, los pulsos
// de FoV y los estados de dash (Evaluate, keys, pre/postWrapMode y
// el factory EaseInOut es todo su superficie medida).

namespace UnityEngine
{
    /// <summary>Modo de envoltura de una curva/animación (valores de Unity).</summary>
    public enum WrapMode
    {
        Default = 0,
        Once = 1,
        Loop = 2,
        PingPong = 4,
        ClampForever = 8,
        Clamp = 16,
    }

    /// <summary>Qué tangentes de una clave están ponderadas (valores de Unity).</summary>
    public enum WeightedMode
    {
        None = 0,
        In = 1,
        Out = 2,
        Both = 3,
    }

    /// <summary>
    /// Una clave de una AnimationCurve: tiempo, valor y las
    /// tangentes de entrada/salida (pendientes). Una tangente
    /// infinita marca el tramo como escalonado, como en Unity.
    /// </summary>
    public struct Keyframe
    {
        public float time;
        public float value;
        public float inTangent;
        public float outTangent;
        public float inWeight;
        public float outWeight;
        public int tangentMode;
        public WeightedMode weightedMode;

        public Keyframe(float time, float value)
        {
            this.time = time;
            this.value = value;
            inTangent = 0f;
            outTangent = 0f;
            inWeight = 1f / 3f;
            outWeight = 1f / 3f;
            tangentMode = 0;
            weightedMode = WeightedMode.None;
        }

        public Keyframe(float time, float value, float inTangent, float outTangent)
        {
            this.time = time;
            this.value = value;
            this.inTangent = inTangent;
            this.outTangent = outTangent;
            inWeight = 1f / 3f;
            outWeight = 1f / 3f;
            tangentMode = 0;
            weightedMode = WeightedMode.None;
        }

        public Keyframe(float time, float value, float inTangent, float outTangent,
            float inWeight, float outWeight)
        {
            this.time = time;
            this.value = value;
            this.inTangent = inTangent;
            this.outTangent = outTangent;
            this.inWeight = inWeight;
            this.outWeight = outWeight;
            tangentMode = 0;
            weightedMode = WeightedMode.Both;
        }
    }

    /// <summary>
    /// Curva de animación: claves ordenadas por tiempo y evaluación
    /// Hermite con las tangentes guardadas. Los modos de envoltura
    /// se aplican fuera del rango de claves, cada lado con el suyo.
    /// </summary>
    public class AnimationCurve
    {
        private readonly List<Keyframe> _keys = new();

        public AnimationCurve()
        {
        }

        public AnimationCurve(params Keyframe[] keys)
        {
            if (keys != null)
            {
                _keys.AddRange(keys);
                Ordenar();
            }
        }

        /// <summary>Copia de las claves, ordenadas por tiempo.</summary>
        public Keyframe[] keys
        {
            get => _keys.ToArray();
            set
            {
                _keys.Clear();
                if (value != null) _keys.AddRange(value);
                Ordenar();
            }
        }

        /// <summary>Número de claves.</summary>
        public int length => _keys.Count;

        /// <summary>La clave `index` (Unity: this[int]).</summary>
        public Keyframe this[int index] => _keys[index];

        public WrapMode preWrapMode { get; set; } = WrapMode.ClampForever;
        public WrapMode postWrapMode { get; set; } = WrapMode.ClampForever;

        private void Ordenar() => _keys.Sort((a, b) => a.time.CompareTo(b.time));

        /// <summary>
        /// Añade una clave y devuelve su índice tras ordenar. Si ya
        /// había una clave en ese tiempo, la sustituye (Unity
        /// devuelve -1 en ese caso; sustituir es lo que los scripts
        /// esperan al construir curvas por código).
        /// </summary>
        public int AddKey(float time, float value) => AddKey(new Keyframe(time, value));

        public int AddKey(Keyframe key)
        {
            int i = _keys.FindIndex(k => Math.Abs(k.time - key.time) < 1e-6f);
            if (i >= 0)
            {
                _keys[i] = key;
                return i;
            }
            _keys.Add(key);
            Ordenar();
            return _keys.FindIndex(k => k.time == key.time);
        }

        /// <summary>Sustituye la clave `index` y devuelve su índice nuevo.</summary>
        public int MoveKey(int index, Keyframe key)
        {
            if (index < 0 || index >= _keys.Count) return -1;
            _keys[index] = key;
            Ordenar();
            return _keys.FindIndex(k => k.time == key.time);
        }

        public void RemoveKey(int index)
        {
            if (index >= 0 && index < _keys.Count) _keys.RemoveAt(index);
        }

        /// <summary>
        /// Suaviza las tangentes de la clave `index` con la
        /// pendiente entre sus vecinas (diferencia finita; `weight`
        /// mezcla entre la tangente actual y la suavizada, como en
        /// Unity).
        /// </summary>
        public void SmoothTangents(int index, float weight)
        {
            if (index < 0 || index >= _keys.Count || _keys.Count < 2) return;
            Keyframe k = _keys[index];
            float pendiente;
            if (index == 0)
            {
                Keyframe n = _keys[1];
                pendiente = Pendiente(k, n);
            }
            else if (index == _keys.Count - 1)
            {
                Keyframe p = _keys[index - 1];
                pendiente = Pendiente(p, k);
            }
            else
            {
                Keyframe p = _keys[index - 1];
                Keyframe n = _keys[index + 1];
                float dt = n.time - p.time;
                pendiente = dt > 1e-8f ? (n.value - p.value) / dt : 0f;
            }
            float w = Mathf.Clamp01(weight);
            k.inTangent = Mathf.Lerp(k.inTangent, pendiente, w);
            k.outTangent = Mathf.Lerp(k.outTangent, pendiente, w);
            _keys[index] = k;
        }

        private static float Pendiente(Keyframe a, Keyframe b)
        {
            float dt = b.time - a.time;
            return dt > 1e-8f ? (b.value - a.value) / dt : 0f;
        }

        public void CopyFrom(AnimationCurve other)
        {
            _keys.Clear();
            if (other != null)
            {
                _keys.AddRange(other._keys);
                preWrapMode = other.preWrapMode;
                postWrapMode = other.postWrapMode;
            }
        }

        /// <summary>Evalúa la curva en `time`, con la envoltura de cada lado.</summary>
        public float Evaluate(float time)
        {
            if (_keys.Count == 0) return 0f;
            if (_keys.Count == 1) return _keys[0].value;

            Keyframe primera = _keys[0];
            Keyframe ultima = _keys[_keys.Count - 1];
            float t = time;
            if (t < primera.time)
            {
                if (EsClamp(preWrapMode)) return primera.value;
                t = Envolver(t, primera.time, ultima.time, preWrapMode);
            }
            else if (t > ultima.time)
            {
                if (EsClamp(postWrapMode)) return ultima.value;
                t = Envolver(t, primera.time, ultima.time, postWrapMode);
            }
            if (t <= primera.time) return primera.value;
            if (t >= ultima.time) return ultima.value;

            // Tramo entre dos claves: Hermite cúbica con tangentes.
            int i = 0;
            while (i < _keys.Count - 2 && _keys[i + 1].time < t) i++;
            Keyframe a = _keys[i];
            Keyframe b = _keys[i + 1];
            float dt = b.time - a.time;
            if (dt <= 1e-8f) return b.value;
            // Tramo escalonado: cualquier tangente infinita lo marca.
            if (float.IsInfinity(a.outTangent) || float.IsInfinity(b.inTangent))
                return a.value;
            float u = (t - a.time) / dt;
            float u2 = u * u;
            float u3 = u2 * u;
            float h00 = 2f * u3 - 3f * u2 + 1f;
            float h10 = u3 - 2f * u2 + u;
            float h01 = -2f * u3 + 3f * u2;
            float h11 = u3 - u2;
            float m0 = a.outTangent * dt;
            float m1 = b.inTangent * dt;
            return h00 * a.value + h10 * m0 + h01 * b.value + h11 * m1;
        }

        private static bool EsClamp(WrapMode modo) =>
            modo == WrapMode.ClampForever || modo == WrapMode.Once
            || modo == WrapMode.Default || modo == WrapMode.Clamp;

        private static float Envolver(float t, float min, float max, WrapMode modo)
        {
            float duracion = max - min;
            if (duracion <= 1e-8f) return min;
            float local = t - min;
            switch (modo)
            {
                case WrapMode.Loop:
                {
                    float r = local % duracion;
                    if (r < 0f) r += duracion;
                    return min + r;
                }
                case WrapMode.PingPong:
                {
                    float r = local % (2f * duracion);
                    if (r < 0f) r += 2f * duracion;
                    if (r > duracion) r = 2f * duracion - r;
                    return min + r;
                }
                default:
                    return t;
            }
        }

        /// <summary>Curva con suavizado en los dos extremos (tangentes a cero).</summary>
        public static AnimationCurve EaseInOut(float timeStart, float valueStart, float timeEnd, float valueEnd)
        {
            return new AnimationCurve(
                new Keyframe(timeStart, valueStart, 0f, 0f),
                new Keyframe(timeEnd, valueEnd, 0f, 0f));
        }

        /// <summary>Curva recta entre dos claves (tangente = pendiente).</summary>
        public static AnimationCurve Linear(float timeStart, float valueStart, float timeEnd, float valueEnd)
        {
            float dt = timeEnd - timeStart;
            float pendiente = dt > 1e-8f ? (valueEnd - valueStart) / dt : 0f;
            return new AnimationCurve(
                new Keyframe(timeStart, valueStart, pendiente, pendiente),
                new Keyframe(timeEnd, valueEnd, pendiente, pendiente));
        }

        /// <summary>Curva escalón: vale `value` hasta `timeEnd`.</summary>
        public static AnimationCurve Constant(float timeStart, float value, float timeEnd)
        {
            return new AnimationCurve(
                new Keyframe(timeStart, value, 0f, float.PositiveInfinity),
                new Keyframe(timeEnd, value, 0f, 0f));
        }
    }
}
