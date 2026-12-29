using System;
using System.Collections.Generic;
using GlassEngine.Core;
using GlassEngine.Core.Hosting;
using GlassEngine.Core.Interop;
using InteropVector3 = GlassEngine.Core.Interop.Vector3;
using InteropQuaternion = GlassEngine.Core.Interop.Quaternion;

namespace UnityEngine
{
    // ==========================================
    // TIPOS MATEMÁTICOS BÁSICOS
    // ==========================================

    public struct Vector2
    {
        public float x;
        public float y;

        public Vector2(float x, float y) { this.x = x; this.y = y; }
        public Vector2(float value) : this(value, value) { }

        public static Vector2 zero => new(0f, 0f);
        public static Vector2 one => new(1f, 1f);
        public static Vector2 up => new(0f, 1f);
        public static Vector2 down => new(0f, -1f);
        public static Vector2 left => new(-1f, 0f);
        public static Vector2 right => new(1f, 0f);

        public float magnitude => MathF.Sqrt(x * x + y * y);
        public float sqrMagnitude => x * x + y * y;
        public Vector2 normalized => magnitude > 1e-5f ? this / magnitude : zero;

        public static Vector2 operator +(Vector2 a, Vector2 b) => new(a.x + b.x, a.y + b.y);
        public static Vector2 operator -(Vector2 a, Vector2 b) => new(a.x - b.x, a.y - b.y);
        public static Vector2 operator *(Vector2 a, float d) => new(a.x * d, a.y * d);
        /// <summary>Producto componente a componente (como en Unity).</summary>
        public static Vector2 operator *(Vector2 a, Vector2 b) => new(a.x * b.x, a.y * b.y);
        public static Vector2 operator /(Vector2 a, float d) => new(a.x / d, a.y / d);

        /// <summary>Devuelve el vector opuesto.</summary>
        public static Vector2 operator -(Vector2 a)
        {
            return new Vector2(-a.x, -a.y);
        }

        /// <summary>Permite multiplicar un escalar por un Vector2 en cualquier orden.</summary>
        public static Vector2 operator *(float d, Vector2 a)
        {
            return new Vector2(a.x * d, a.y * d);
        }

        /// <summary>Multiplica componente a componente dos vectores, igual que Vector2.Scale de Unity.</summary>
        public static Vector2 Scale(Vector2 a, Vector2 b)
        {
            return new Vector2(a.x * b.x, a.y * b.y);
        }

        /// <summary>Convierte un Vector2 en Vector3 con z = 0.</summary>
        public static implicit operator Vector3(Vector2 v)
        {
            return new Vector3(v.x, v.y, 0f);
        }

        /// <summary>Convierte un Vector2 en Vector4 con z = w = 0.</summary>
        public static implicit operator Vector4(Vector2 v)
        {
            return new Vector4(v.x, v.y, 0f, 0f);
        }

        // Igualdad aproximada como en Unity (F7).
        public static bool operator ==(Vector2 a, Vector2 b) => (a - b).sqrMagnitude < 9.99999944E-11f;
        public static bool operator ==(Vector2 a, Vector3 b) => a == (Vector2)b;
        public static bool operator !=(Vector2 a, Vector3 b) => !(a == b);
        public static bool operator ==(Vector3 a, Vector2 b) => (Vector2)a == b;
        public static bool operator !=(Vector3 a, Vector2 b) => !(a == b);
        public static bool operator !=(Vector2 a, Vector2 b) => !(a == b);
        public override bool Equals(object obj) => obj is Vector2 v && x == v.x && y == v.y;
        public override int GetHashCode() => x.GetHashCode() ^ (y.GetHashCode() << 2);

        public static Vector2 MoveTowards(Vector2 current, Vector2 target, float maxDistanceDelta)
        {
            Vector2 diff = target - current;
            if (diff.sqrMagnitude <= maxDistanceDelta * maxDistanceDelta)
                return target;
            return current + diff.normalized * maxDistanceDelta;
        }

        public static Vector2 SmoothDamp(Vector2 current, Vector2 target, ref Vector2 currentVelocity, float smoothTime) => SmoothDamp(current, target, ref currentVelocity, smoothTime, float.PositiveInfinity, Time.deltaTime);

        public static Vector2 SmoothDamp(Vector2 current, Vector2 target, ref Vector2 currentVelocity, float smoothTime, float maxSpeed) => SmoothDamp(current, target, ref currentVelocity, smoothTime, maxSpeed, Time.deltaTime);

        public static Vector2 SmoothDamp(Vector2 current, Vector2 target, ref Vector2 currentVelocity, float smoothTime, float maxSpeed, float deltaTime)
        {
            smoothTime = MathF.Max(0.0001f, smoothTime);
            float omega = 2f / smoothTime;
            float x = omega * deltaTime;
            float exp = 1f / (1f + x + 0.48f * x * x + 0.235f * x * x * x);
            Vector2 change = current - target;
            Vector2 originalTo = target;
            float maxChange = maxSpeed * smoothTime;
            change = ClampMagnitude(change, maxChange);
            target = current - change;
            Vector2 temp = (currentVelocity + change * omega) * deltaTime;
            currentVelocity = (currentVelocity - temp * omega) * exp;
            Vector2 output = target + (change + temp) * exp;
            if (Dot(originalTo - current, output - originalTo) > 0f)
            {
                output = originalTo;
                currentVelocity = (output - originalTo) / deltaTime;
            }
            return output;
        }

        public void Normalize()
        {
            float m = magnitude;
            if (m > 1e-5f) this /= m;
            else this = zero;
        }

        public static Vector2 Normalize(Vector2 value) => value.normalized;

        public static Vector2 LerpUnclamped(Vector2 a, Vector2 b, float t) => new(
            a.x + (b.x - a.x) * t,
            a.y + (b.y - a.y) * t
        );

        public static float Dot(Vector2 lhs, Vector2 rhs) => lhs.x * rhs.x + lhs.y * rhs.y;
        public static float Distance(Vector2 a, Vector2 b) => (a - b).magnitude;

        /// <summary>Ángulo en grados entre dos vectores, como en Unity.</summary>
        public static float Angle(Vector2 from, Vector2 to)
        {
            float denom = (float)Math.Sqrt(from.sqrMagnitude * to.sqrMagnitude);
            if (denom < 1e-15f) return 0f;
            float cos = Math.Clamp(Dot(from, to) / denom, -1f, 1f);
            return (float)(Math.Acos(cos) * (180.0 / Math.PI));
        }

        public static float SignedAngle(Vector2 from, Vector2 to)
        {
            float angulo = Angle(from, to);
            float cruz = from.x * to.y - from.y * to.x;
            return cruz < 0f ? -angulo : angulo;
        }

        public static Vector2 Lerp(Vector2 a, Vector2 b, float t)
        {
            t = Math.Clamp(t, 0f, 1f);
            return new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        }

        public static Vector2 ClampMagnitude(Vector2 vector, float maxLength)
        {
            if (vector.sqrMagnitude > maxLength * maxLength)
                return vector.normalized * maxLength;
            return vector;
        }

        public override string ToString() => $"({x:F2}, {y:F2})";
    }

    public struct Vector3
    {
        public float x;
        public float y;
        public float z;

        public Vector3(float x, float y, float z) { this.x = x; this.y = y; this.z = z; }
        /// <summary>Vector con z = 0, como en Unity.</summary>
        public Vector3(float x, float y) { this.x = x; this.y = y; this.z = 0f; }

        public static Vector3 zero => new(0f, 0f, 0f);
        public static Vector3 positiveInfinity => new(
            float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity);
        public static Vector3 negativeInfinity => new(
            float.NegativeInfinity, float.NegativeInfinity, float.NegativeInfinity);
        public static Vector3 one => new(1f, 1f, 1f);
        public static Vector3 forward => new(0f, 0f, 1f);
        public static Vector3 back => new(0f, 0f, -1f);
        public static Vector3 up => new(0f, 1f, 0f);
        public static Vector3 down => new(0f, -1f, 0f);
        public static Vector3 left => new(-1f, 0f, 0f);
        public static Vector3 right => new(1f, 0f, 0f);

        public float magnitude => MathF.Sqrt(x * x + y * y + z * z);
        public float sqrMagnitude => x * x + y * y + z * z;
        public Vector3 normalized => magnitude > 1e-5f ? this / magnitude : zero;

        public static Vector3 operator +(Vector3 a, Vector3 b) => new(a.x + b.x, a.y + b.y, a.z + b.z);
        public static Vector3 operator -(Vector3 a, Vector3 b) => new(a.x - b.x, a.y - b.y, a.z - b.z);
        public static Vector3 operator -(Vector3 a) => new(-a.x, -a.y, -a.z);
        public static Vector3 operator *(Vector3 a, float d) => new(a.x * d, a.y * d, a.z * d);
        public static Vector3 operator *(float d, Vector3 a) => new(a.x * d, a.y * d, a.z * d);
        public static Vector3 operator /(Vector3 a, float d) => new(a.x / d, a.y / d, a.z / d);

        public static float Dot(Vector3 a, Vector3 b) => a.x * b.x + a.y * b.y + a.z * b.z;
        public static Vector3 Cross(Vector3 a, Vector3 b) => new(
            a.y * b.z - a.z * b.y,
            a.z * b.x - a.x * b.z,
            a.x * b.y - a.y * b.x
        );

        public static float Distance(Vector3 a, Vector3 b) => (a - b).magnitude;
        public static Vector3 Lerp(Vector3 a, Vector3 b, float t)
        {
            t = Math.Clamp(t, 0f, 1f);
            return new Vector3(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t);
        }

        public static implicit operator InteropVector3(Vector3 v) => new(v.x, v.y, v.z);
        public static implicit operator Vector3(InteropVector3 v) => new(v.X, v.Y, v.Z);

        /// <summary>Convierte un Vector3 en Vector2 descartando la componente z. No interfiere con las conversiones de interop existentes.</summary>
        public static implicit operator Vector2(Vector3 v)
        {
            return new Vector2(v.x, v.y);
        }

        // Igualdad aproximada como en Unity (F7).
        public static bool operator ==(Vector3 a, Vector3 b) => (a - b).sqrMagnitude < 9.99999944E-11f;
        public static bool operator !=(Vector3 a, Vector3 b) => !(a == b);
        public override bool Equals(object obj) => obj is Vector3 v && x == v.x && y == v.y && z == v.z;
        public override int GetHashCode() => x.GetHashCode() ^ (y.GetHashCode() << 2) ^ (z.GetHashCode() >> 2);

        public static Vector3 ProjectOnPlane(Vector3 vector, Vector3 planeNormal) => vector - Project(vector, planeNormal);

        public static float Angle(Vector3 from, Vector3 to)
        {
            if (from.sqrMagnitude < 1e-15f || to.sqrMagnitude < 1e-15f) return 0f;
            float dot = Dot(from.normalized, to.normalized);
            dot = Math.Clamp(dot, -1f, 1f);
            return MathF.Acos(dot) * 57.29578f;
        }

        public static float SignedAngle(Vector3 from, Vector3 to, Vector3 axis) => Angle(from, to) * MathF.Sign(Dot(axis, Cross(from, to)));

        public static Vector3 SmoothDamp(Vector3 current, Vector3 target, ref Vector3 currentVelocity, float smoothTime) => SmoothDamp(current, target, ref currentVelocity, smoothTime, float.PositiveInfinity, Time.deltaTime);

        public static Vector3 SmoothDamp(Vector3 current, Vector3 target, ref Vector3 currentVelocity, float smoothTime, float maxSpeed) => SmoothDamp(current, target, ref currentVelocity, smoothTime, maxSpeed, Time.deltaTime);

        public static Vector3 SmoothDamp(Vector3 current, Vector3 target, ref Vector3 currentVelocity, float smoothTime, float maxSpeed, float deltaTime)
        {
            smoothTime = MathF.Max(0.0001f, smoothTime);
            float omega = 2f / smoothTime;
            float x = omega * deltaTime;
            float exp = 1f / (1f + x + 0.48f * x * x + 0.235f * x * x * x);
            Vector3 change = current - target;
            Vector3 originalTo = target;
            float maxChange = maxSpeed * smoothTime;
            change = ClampMagnitude(change, maxChange);
            target = current - change;
            Vector3 temp = (currentVelocity + omega * change) * deltaTime;
            currentVelocity = (currentVelocity - omega * temp) * exp;
            Vector3 output = target + (change + temp) * exp;
            if (Dot(originalTo - current, output - originalTo) > 0f)
            {
                output = originalTo;
                currentVelocity = (output - originalTo) / deltaTime;
            }
            return output;
        }

        public static Vector3 ClampMagnitude(Vector3 vector, float maxLength)
        {
            if (vector.sqrMagnitude > maxLength * maxLength)
                return vector.normalized * maxLength;
            return vector;
        }

        public static Vector3 Project(Vector3 vector, Vector3 onNormal)
        {
            float denom = Dot(onNormal, onNormal);
            if (denom < 1e-10f) return zero;
            return onNormal * Dot(vector, onNormal) / denom;
        }

        public static Vector3 Slerp(Vector3 a, Vector3 b, float t)
        {
            t = Math.Clamp(t, 0f, 1f);
            float dot = Math.Clamp(Dot(a.normalized, b.normalized), -1f, 1f);
            if (dot > 0.99999f || dot < -0.99999f)
                return Lerp(a, b, t);
            float theta = MathF.Acos(dot);
            return (a * MathF.Sin((1f - t) * theta) + b * MathF.Sin(t * theta)) / MathF.Sin(theta);
        }

        public static Vector3 RotateTowards(Vector3 current, Vector3 target, float maxRadiansDelta, float maxMagnitudeDelta)
        {
            float newMagnitude = MoveTowards(current.magnitude, target.magnitude, maxMagnitudeDelta);
            float angle = Angle(current, target) * (MathF.PI / 180f);
            if (angle == 0f)
            {
                if (target.sqrMagnitude < 1e-15f) return zero;
                return target.normalized * newMagnitude;
            }
            if (current.sqrMagnitude < 1e-15f)
                return target.normalized * newMagnitude;
            float tt = MathF.Min(1f, maxRadiansDelta / angle);
            return Slerp(current, target, tt).normalized * newMagnitude;
        }

        private static float MoveTowards(float current, float target, float maxDelta)
        {
            if (MathF.Abs(target - current) <= maxDelta)
                return target;
            return current + MathF.Sign(target - current) * maxDelta;
        }

        public static Vector3 Reflect(Vector3 inDirection, Vector3 inNormal) => inDirection - 2f * Dot(inDirection, inNormal) * inNormal;

        public static Vector3 LerpUnclamped(Vector3 a, Vector3 b, float t) => new(
            a.x + (b.x - a.x) * t,
            a.y + (b.y - a.y) * t,
            a.z + (b.z - a.z) * t
        );

        public static Vector3 Scale(Vector3 a, Vector3 b) => new(a.x * b.x, a.y * b.y, a.z * b.z);

        public void Normalize()
        {
            float m = magnitude;
            if (m > 1e-5f) this /= m;
            else this = zero;
        }

        public static Vector3 Normalize(Vector3 value) => value.normalized;

        public static float Magnitude(Vector3 value) => value.magnitude;

        public static float SqrMagnitude(Vector3 value) => value.sqrMagnitude;

        public override string ToString() => $"({x:F2}, {y:F2}, {z:F2})";
    }
    public struct Vector4
    {
        public float x;
        public float y;
        public float z;
        public float w;

        public Vector4(float x, float y, float z, float w) { this.x = x; this.y = y; this.z = z; this.w = w; }

        public static Vector4 zero => new(0f, 0f, 0f, 0f);
        public static Vector4 one => new(1f, 1f, 1f, 1f);

        // Igualdad aproximada como en Unity (F7).
        public static bool operator ==(Vector4 a, Vector4 b)
        {
            float dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z, dw = a.w - b.w;
            return dx * dx + dy * dy + dz * dz + dw * dw < 9.99999944E-11f;
        }
        public static bool operator !=(Vector4 a, Vector4 b) => !(a == b);
        public override bool Equals(object obj) => obj is Vector4 v && x == v.x && y == v.y && z == v.z && w == v.w;
        public override int GetHashCode() => x.GetHashCode() ^ (y.GetHashCode() << 2) ^ (z.GetHashCode() >> 2) ^ (w.GetHashCode() >> 1);

        public override string ToString() => $"({x:F2}, {y:F2}, {z:F2}, {w:F2})";
    }

    public struct Quaternion
    {
        public float x;
        public float y;
        public float z;
        public float w;

        public Quaternion(float x, float y, float z, float w)
        {
            this.x = x; this.y = y; this.z = z; this.w = w;
        }

        public static Quaternion identity => new(0f, 0f, 0f, 1f);

        // Igualdad como en Unity: mismo giro si |dot| ≈ 1 (F7).
        public static bool operator ==(Quaternion a, Quaternion b)
        {
            float d = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
            return MathF.Abs(d) > 1f - 1e-6f;
        }
        public static bool operator !=(Quaternion a, Quaternion b) => !(a == b);
        public override bool Equals(object obj) => obj is Quaternion q && x == q.x && y == q.y && z == q.z && w == q.w;
        public override int GetHashCode() => x.GetHashCode() ^ (y.GetHashCode() << 2) ^ (z.GetHashCode() >> 2) ^ (w.GetHashCode() >> 1);

        /// <summary>La inversa: conjugada entre la norma al cuadrado.</summary>
        public static Quaternion Inverse(Quaternion q)
        {
            float n2 = q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w;
            if (n2 < 1e-12f) return identity;
            return new Quaternion(-q.x / n2, -q.y / n2, -q.z / n2, q.w / n2);
        }

        /// <summary>
        /// Los ángulos de Euler (grados, 0–360) de esta rotación en
        /// la convención de Unity: la inversa exacta de
        /// <see cref="Euler"/> (orden YXZ: yaw, pitch, roll), para
        /// que un script lea de vuelta el mismo triplete que
        /// escribió. La descomposición sale de la matriz con
        /// pitch = asin(−m12), yaw = atan2(m02, m22) y
        /// roll = atan2(m10, m11); en el bloqueo de gimbal
        /// (|m12| ≈ 1) el roll se fija a 0 y el yaw absorbe el
        /// resto, como en Unity. (Hasta la .71 esta propiedad era
        /// la inversa de un Euler con los ejes permutados; el
        /// bloque Euler de la .72 corrigió las dos caras a la vez.)
        /// </summary>
        public Vector3 eulerAngles
        {
            get
            {
                float len = MathF.Sqrt(x * x + y * y + z * z + w * w);
                if (len < 1e-8f) return Vector3.zero;
                float qx = x / len, qy = y / len, qz = z / len, qw = w / len;

                float m02 = 2f * (qx * qz + qy * qw);
                float m10 = 2f * (qx * qy + qz * qw);
                float m11 = 1f - 2f * (qx * qx + qz * qz);
                float m12 = 2f * (qy * qz - qx * qw);
                float m22 = 1f - 2f * (qx * qx + qy * qy);
                float m00 = 1f - 2f * (qy * qy + qz * qz);
                float m20 = 2f * (qx * qz - qy * qw);

                float pitch = MathF.Asin(Math.Clamp(-m12, -1f, 1f));
                float yaw, roll;
                if (MathF.Abs(m12) < 0.999999f)
                {
                    yaw = MathF.Atan2(m02, m22);
                    roll = MathF.Atan2(m10, m11);
                }
                else
                {
                    yaw = MathF.Atan2(-m20, m00);
                    roll = 0f;
                }

                static float A360(float rad)
                {
                    float g = rad * (180f / MathF.PI) % 360f;
                    return g < 0f ? g + 360f : g;
                }
                return new Vector3(A360(pitch), A360(yaw), A360(roll));
            }
            set => this = Euler(value.x, value.y, value.z);
        }

        /// <summary>
        /// Euler en la convención de Unity (bloque Euler, .72):
        /// compone q = Qy(yaw) · Qx(pitch) · Qz(roll) — el pitch
        /// gira sobre X, el yaw sobre Y y el roll sobre Z, como en
        /// Unity. Hasta la .71 la fórmula devolvía las componentes
        /// de este mismo cuaternión permutadas en ciclo (z, x, y),
        /// así que cada eje giraba sobre el siguiente.
        /// </summary>
        // Los parámetros se llaman x, y, z como en Unity: el
        // código que llama con argumentos por nombre (Euler(x: ..,
        // y: .., z: ..)) depende de esos nombres exactos.
        public static Quaternion Euler(float x, float y, float z)
        {
            float p = x * 0.5f * (MathF.PI / 180f);
            float yy = y * 0.5f * (MathF.PI / 180f);
            float r = z * 0.5f * (MathF.PI / 180f);

            float sinP = MathF.Sin(p);
            float cosP = MathF.Cos(p);
            float sinY = MathF.Sin(yy);
            float cosY = MathF.Cos(yy);
            float sinR = MathF.Sin(r);
            float cosR = MathF.Cos(r);

            return new Quaternion(
                sinP * cosY * cosR + cosP * sinY * sinR,
                cosP * sinY * cosR - sinP * cosY * sinR,
                cosP * cosY * sinR - sinP * sinY * cosR,
                cosP * cosY * cosR + sinP * sinY * sinR
            );
        }

        /// <summary>
        /// Rotación de `angle` grados alrededor de `axis` (que no
        /// tiene por qué venir normalizado), como en Unity. La
        /// fachada no lo tenía (bloque Euler, .72).
        /// </summary>
        public static Quaternion AngleAxis(float angle, Vector3 axis)
        {
            float mag = axis.magnitude;
            if (mag < 1e-8f) return identity;
            float mitad = angle * 0.5f * (MathF.PI / 180f);
            float s = MathF.Sin(mitad) / mag;
            return new Quaternion(axis.x * s, axis.y * s, axis.z * s, MathF.Cos(mitad));
        }

        // Interpolaciones y rotaciones entre direcciones (huecos
        // finos): las fórmulas son las de Unity.
        public static float Dot(Quaternion a, Quaternion b) =>
            a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;

        private static Quaternion Normalizar(Quaternion q)
        {
            float mag = MathF.Sqrt(Dot(q, q));
            return mag > 1e-8f
                ? new Quaternion(q.x / mag, q.y / mag, q.z / mag, q.w / mag)
                : identity;
        }

        /// <summary>El ángulo en grados entre dos rotaciones.</summary>
        public static float Angle(Quaternion a, Quaternion b)
        {
            float dot = MathF.Min(MathF.Abs(Dot(Normalizar(a), Normalizar(b))), 1f);
            return 2f * MathF.Acos(dot) * (180f / MathF.PI);
        }

        public static Quaternion Lerp(Quaternion a, Quaternion b, float t) =>
            LerpUnclamped(a, b, Mathf.Clamp01(t));

        public static Quaternion LerpUnclamped(Quaternion a, Quaternion b, float t)
        {
            float signo = Dot(a, b) < 0f ? -1f : 1f;
            return Normalizar(new Quaternion(
                a.x + (b.x * signo - a.x) * t,
                a.y + (b.y * signo - a.y) * t,
                a.z + (b.z * signo - a.z) * t,
                a.w + (b.w * signo - a.w) * t));
        }

        public static Quaternion Slerp(Quaternion a, Quaternion b, float t) =>
            SlerpUnclamped(a, b, Mathf.Clamp01(t));

        public static Quaternion SlerpUnclamped(Quaternion a, Quaternion b, float t)
        {
            a = Normalizar(a);
            b = Normalizar(b);
            float dot = Dot(a, b);
            float signo = 1f;
            if (dot < 0f)
            {
                dot = -dot;
                signo = -1f;
            }
            if (dot > 0.9995f)
                return LerpUnclamped(a, b, t);
            float theta = MathF.Acos(MathF.Min(dot, 1f));
            float sinTheta = MathF.Sin(theta);
            float wa = MathF.Sin((1f - t) * theta) / sinTheta;
            float wb = MathF.Sin(t * theta) / sinTheta * signo;
            return new Quaternion(
                a.x * wa + b.x * wb,
                a.y * wa + b.y * wb,
                a.z * wa + b.z * wb,
                a.w * wa + b.w * wb);
        }

        /// <summary>La rotación que lleva una dirección a otra (arco más corto).</summary>
        public static Quaternion FromToRotation(Vector3 desde, Vector3 hasta)
        {
            Vector3 a = desde.normalized;
            Vector3 b = hasta.normalized;
            float dot = Vector3.Dot(a, b);
            if (dot >= 0.999999f)
                return identity;
            if (dot <= -0.999999f)
            {
                // Direcciones opuestas: cualquier eje perpendicular.
                Vector3 eje = Vector3.Cross(new Vector3(1f, 0f, 0f), a);
                if (eje.sqrMagnitude < 1e-8f)
                    eje = Vector3.Cross(new Vector3(0f, 1f, 0f), a);
                return AngleAxis(180f, eje);
            }
            Vector3 cruz = Vector3.Cross(a, b);
            return Normalizar(new Quaternion(cruz.x, cruz.y, cruz.z, 1f + dot));
        }

        public static Quaternion LookRotation(Vector3 adelante) => LookRotation(adelante, Vector3.up);

        /// <summary>Rotación que mira en la dirección dada, con el «arriba» indicado.</summary>
        public static Quaternion LookRotation(Vector3 adelante, Vector3 arriba)
        {
            Vector3 z = adelante.normalized;
            if (z.sqrMagnitude < 1e-8f)
                return identity;
            Vector3 x = Vector3.Cross(arriba, z);
            if (x.sqrMagnitude < 1e-8f)
            {
                // Adelante paralelo al arriba: se desplaza el arriba.
                Vector3 alt = MathF.Abs(z.y) < 0.999f ? Vector3.up : Vector3.right;
                x = Vector3.Cross(alt, z);
            }
            x = x.normalized;
            Vector3 y = Vector3.Cross(z, x);
            // Matriz de rotación (columnas x, y, z) → cuaternión.
            float m00 = x.x, m01 = y.x, m02 = z.x;
            float m10 = x.y, m11 = y.y, m12 = z.y;
            float m20 = x.z, m21 = y.z, m22 = z.z;
            float traza = m00 + m11 + m22;
            Quaternion q;
            if (traza > 0f)
            {
                float s = MathF.Sqrt(traza + 1f) * 2f;
                q = new Quaternion((m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25f * s);
            }
            else if (m00 > m11 && m00 > m22)
            {
                float s = MathF.Sqrt(1f + m00 - m11 - m22) * 2f;
                q = new Quaternion(0.25f * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s);
            }
            else if (m11 > m22)
            {
                float s = MathF.Sqrt(1f + m11 - m00 - m22) * 2f;
                q = new Quaternion((m01 + m10) / s, 0.25f * s, (m12 + m21) / s, (m02 - m20) / s);
            }
            else
            {
                float s = MathF.Sqrt(1f + m22 - m00 - m11) * 2f;
                q = new Quaternion((m02 + m20) / s, (m12 + m21) / s, 0.25f * s, (m10 - m01) / s);
            }
            return Normalizar(q);
        }

        public static Quaternion operator *(Quaternion a, Quaternion b) => new(
            a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z
        );

        public static Vector3 operator *(Quaternion rotation, Vector3 point)
        {
            float num1 = rotation.x * 2f;
            float num2 = rotation.y * 2f;
            float num3 = rotation.z * 2f;
            float num4 = rotation.x * num1;
            float num5 = rotation.y * num2;
            float num6 = rotation.z * num3;
            float num7 = rotation.x * num2;
            float num8 = rotation.x * num3;
            float num9 = rotation.y * num3;
            float num10 = rotation.w * num1;
            float num11 = rotation.w * num2;
            float num12 = rotation.w * num3;

            return new Vector3(
                (1f - (num5 + num6)) * point.x + (num7 - num12) * point.y + (num8 + num11) * point.z,
                (num7 + num12) * point.x + (1f - (num4 + num6)) * point.y + (num9 - num10) * point.z,
                (num8 - num11) * point.x + (num9 + num10) * point.y + (1f - (num4 + num5)) * point.z
            );
        }

        public static implicit operator InteropQuaternion(Quaternion q) => new(q.x, q.y, q.z, q.w);
        public static implicit operator Quaternion(InteropQuaternion q) => new(q.X, q.Y, q.Z, q.W);

        /// <summary>Sobrecarga que permite llamar a Euler con un Vector3, igual que en Unity.</summary>
        public static Quaternion Euler(Vector3 euler)
        {
            return Euler(euler.x, euler.y, euler.z);
        }

        /// <summary>Devuelve el cuaternión normalizado. Si su magnitud es prácticamente cero, devuelve identidad.</summary>
        public Quaternion normalized
        {
            get
            {
                float mag = Mathf.Sqrt(Dot(this, this));
                if (mag < Mathf.Epsilon)
                {
                    return identity;
                }

                return new Quaternion(x / mag, y / mag, z / mag, w / mag);
            }
        }

        /// <summary>Normaliza este cuaternión in-place.</summary>
        public void Normalize()
        {
            this = Normalize(this);
        }

        /// <summary>Devuelve el cuaternión normalizado. Si su magnitud es prácticamente cero, devuelve identidad.</summary>
        public static Quaternion Normalize(Quaternion q)
        {
            float mag = Mathf.Sqrt(Dot(q, q));
            if (mag < Mathf.Epsilon)
            {
                return identity;
            }

            return new Quaternion(q.x / mag, q.y / mag, q.z / mag, q.w / mag);
        }

        /// <summary>Convierte la rotación a ángulo en grados (0-360) y eje normalizado.</summary>
        public void ToAngleAxis(out float angle, out Vector3 axis)
        {
            angle = 2f * Mathf.Acos(Mathf.Clamp(w, -1f, 1f)) * Mathf.Rad2Deg;

            // Para rotaciones prácticamente nulas Unity fija un eje canónico.
            if (Mathf.Abs(angle) < 0.0001f)
            {
                angle = 0f;
                axis = new Vector3(1f, 0f, 0f);
                return;
            }

            float s = Mathf.Sqrt(1f - w * w);
            if (s < 0.0001f)
            {
                axis = new Vector3(x, y, z);
                float axisMagnitude = Mathf.Sqrt(axis.x * axis.x + axis.y * axis.y + axis.z * axis.z);
                if (axisMagnitude < Mathf.Epsilon)
                {
                    axis = new Vector3(1f, 0f, 0f);
                }
                else
                {
                    axis = new Vector3(axis.x / axisMagnitude, axis.y / axisMagnitude, axis.z / axisMagnitude);
                }

                return;
            }

            axis = new Vector3(x / s, y / s, z / s);

            // Normaliza por seguridad numérica, igual que la fachada espera de un eje de rotación.
            float magnitude = Mathf.Sqrt(axis.x * axis.x + axis.y * axis.y + axis.z * axis.z);
            if (magnitude > 0f)
            {
                axis = new Vector3(axis.x / magnitude, axis.y / magnitude, axis.z / magnitude);
            }
        }

        /// <summary>Rota from hacia to como máximo maxDegreesDelta grados. Si ya coinciden devuelve to.</summary>
        public static Quaternion RotateTowards(Quaternion from, Quaternion to, float maxDegreesDelta)
        {
            float angle = Angle(from, to);
            if (angle == 0f)
            {
                return to;
            }

            return SlerpUnclamped(from, to, Mathf.Min(1f, maxDegreesDelta / angle));
        }

        public override string ToString() => $"({x:F2}, {y:F2}, {z:F2}, {w:F2})";
    }

    public struct Color
    {
        public float r;
        public float g;
        public float b;
        public float a;

        public Color(float r, float g, float b, float a = 1.0f)
        {
            this.r = r; this.g = g; this.b = b; this.a = a;
        }

        public static Color red => new(1f, 0f, 0f, 1f);
        public static Color green => new(0f, 1f, 0f, 1f);
        public static Color blue => new(0f, 0f, 1f, 1f);
        public static Color white => new(1f, 1f, 1f, 1f);
        public static Color black => new(0f, 0f, 0f, 1f);

        // F7: Lerp de color (la fachada no lo tenía; lo pide
        // Texture2D.GetPixelBilinear y lo usan los scripts).
        public static Color Lerp(Color a, Color b, float t)
        {
            t = Mathf.Clamp01(t);
            return new Color(
                a.r + (b.r - a.r) * t,
                a.g + (b.g - a.g) * t,
                a.b + (b.b - a.b) * t,
                a.a + (b.a - a.a) * t);
        }

        // PS-6: conversión sRGB <-> lineal por componente (alfa intacto),
        // como Unity: `linear` interpreta el color como sRGB y lo pasa a
        // lineal; `gamma` hace lo inverso. Curva sRGB exacta por tramos
        // (la misma que Mathf.GammaToLinearSpace en Unity).
        [System.Text.Json.Serialization.JsonIgnore]
        public Color linear => new(
            SrgbALineal(r), SrgbALineal(g), SrgbALineal(b), a);

        [System.Text.Json.Serialization.JsonIgnore]
        public Color gamma => new(
            LinealASrgb(r), LinealASrgb(g), LinealASrgb(b), a);

        private static float SrgbALineal(float c) =>
            c <= 0.04045f ? c / 12.92f : MathF.Pow((c + 0.055f) / 1.055f, 2.4f);

        private static float LinealASrgb(float c) =>
            c <= 0.0031308f ? c * 12.92f : 1.055f * MathF.Pow(c, 1f / 2.4f) - 0.055f;

        public static Color LerpUnclamped(Color a, Color b, float t) => new(
            a.r + (b.r - a.r) * t,
            a.g + (b.g - a.g) * t,
            a.b + (b.b - a.b) * t,
            a.a + (b.a - a.a) * t);

        // Igualdad exacta por componentes, como en Unity (F7).
        public static bool operator ==(Color a, Color b) => a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a;
        public static bool operator !=(Color a, Color b) => !(a == b);
        public override bool Equals(object obj) => obj is Color c && this == c;
        public override int GetHashCode() => r.GetHashCode() ^ (g.GetHashCode() << 2) ^ (b.GetHashCode() >> 2) ^ (a.GetHashCode() >> 1);
        public static Color yellow => new(1f, 0.92f, 0.016f, 1f);
        public static Color cyan => new(0f, 1f, 1f, 1f);
        public static Color magenta => new(1f, 0f, 1f, 1f);
        public static Color grey => new(0.5f, 0.5f, 0.5f, 1f);
        public static Color gray => grey;
        public static Color clear => new(0f, 0f, 0f, 0f);

        // Aritmética por escalar, como Unity (la usa p. ej.
        // Gizmos.color *= 0.5f en el Dungeon).
        public static Color operator *(Color c, float f) => new(c.r * f, c.g * f, c.b * f, c.a * f);
        public static Color operator *(float f, Color c) => c * f;
        public static Color operator /(Color c, float f) => new(c.r / f, c.g / f, c.b / f, c.a / f);
        public static Color operator +(Color a, Color b) => new(a.r + b.r, a.g + b.g, a.b + b.b, a.a + b.a);
        public static Color operator -(Color a, Color b) => new(a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a);
    }

    public static class Mathf
    {
        public const float PI = MathF.PI;
        public const float Deg2Rad = PI / 180f;
        public const float Rad2Deg = 180f / PI;

        public static float Sin(float f) => MathF.Sin(f);
        public static float Cos(float f) => MathF.Cos(f);
        public static float Sqrt(float f) => MathF.Sqrt(f);
        public static float Clamp(float value, float min, float max) => Math.Clamp(value, min, max);
        public static float Clamp01(float value) => Math.Clamp(value, 0f, 1f);
        public static float Lerp(float a, float b, float t) => a + (b - a) * Clamp01(t);
        public static float Abs(float f) => MathF.Abs(f);
        public static float Max(float a, float b) => MathF.Max(a, b);
        public static float Max(params float[] values)
        {
            if (values.Length == 0) return 0f;
            float m = float.NegativeInfinity;
            foreach (float v in values) m = MathF.Max(m, v);
            return m;
        }
        public static int Max(params int[] values)
        {
            if (values.Length == 0) return 0;
            int m = int.MinValue;
            foreach (int v in values) m = Math.Max(m, v);
            return m;
        }
        public static float Min(float a, float b) => MathF.Min(a, b);
        public static float Min(params float[] values)
        {
            if (values.Length == 0) return 0f;
            float m = float.PositiveInfinity;
            foreach (float v in values) m = MathF.Min(m, v);
            return m;
        }
        public static int Min(params int[] values)
        {
            if (values.Length == 0) return 0;
            int m = int.MaxValue;
            foreach (int v in values) m = Math.Min(m, v);
            return m;
        }

        // Sobrecargas de enteros (F-Dungeon): sin ellas, Max(1, n)
        // ligaba con la de flotantes y el resultado no cabía en un
        // int (CS0266 medido en BranchManager del Dungeon).
        public static int Abs(int value) => Math.Abs(value);
        public static int Max(int a, int b) => Math.Max(a, b);
        public static int Min(int a, int b) => Math.Min(a, b);
        public static int Clamp(int value, int min, int max) => Math.Clamp(value, min, max);
        public static int Sign(int value) => Math.Sign(value);

        // Conversiones a entero (las usa el código de juego de NeoFPS,
        // p. ej. ShieldManager; RoundToInt redondea al par, como Unity).
        public static int FloorToInt(float f) => (int)MathF.Floor(f);
        public static int CeilToInt(float f) => (int)MathF.Ceiling(f);
        public static int RoundToInt(float f) => (int)MathF.Round(f, MidpointRounding.ToEven);

        // El resto del Mathf corriente de Unity (huecos finos).
        public static float Tan(float f) => MathF.Tan(f);
        public static float Asin(float f) => MathF.Asin(Clamp(f, -1f, 1f));
        public static float Acos(float f) => MathF.Acos(Clamp(f, -1f, 1f));
        public static float Atan(float f) => MathF.Atan(f);
        public static float Atan2(float y, float x) => MathF.Atan2(y, x);
        public static float Exp(float power) => MathF.Exp(power);
        public static float Log(float f) => MathF.Log(f);
        public static float Log(float f, float p) => MathF.Log(f, p);
        public static float Log10(float f) => MathF.Log10(f);
        public static float Pow(float f, float p) => MathF.Pow(f, p);
        public static float Floor(float f) => MathF.Floor(f);
        public static float Ceil(float f) => MathF.Ceiling(f);
        public static float Round(float f) => MathF.Round(f, MidpointRounding.ToEven);
        public static float Sign(float f) => f >= 0f ? 1f : -1f;
        public const float Infinity = float.PositiveInfinity;
        public const float NegativeInfinity = float.NegativeInfinity;
        public const float Epsilon = 1.401298E-45f;

        /// <summary>Igualdad aproximada con la tolerancia de Unity.</summary>
        public static bool Approximately(float a, float b) =>
            Abs(b - a) < Max(1e-6f * Max(Abs(a), Abs(b)), Epsilon * 8f);

        public static float LerpUnclamped(float a, float b, float t) => a + (b - a) * t;

        public static float InverseLerp(float a, float b, float value) =>
            a != b ? Clamp01((value - a) / (b - a)) : 0f;

        public static float MoveTowards(float actual, float destino, float deltaMax)
        {
            float delta = destino - actual;
            return Abs(delta) <= deltaMax ? destino : actual + Sign(delta) * deltaMax;
        }

        /// <summary>t envuelto entre 0 y longitud (exclusivo), como Unity.</summary>
        public static float Repeat(float t, float longitud) =>
            Clamp(t - Floor(t / longitud) * longitud, 0f, longitud);

        /// <summary>Va y viene entre 0 y longitud, como Unity.</summary>
        public static float PingPong(float t, float longitud)
        {
            t = Repeat(t, longitud * 2f);
            return longitud - Abs(t - longitud);
        }

        /// <summary>La diferencia angular más corta entre dos ángulos en grados.</summary>
        public static float DeltaAngle(float actual, float destino)
        {
            float delta = Repeat(destino - actual, 360f);
            return delta > 180f ? delta - 360f : delta;
        }

        public static float LerpAngle(float a, float b, float t) =>
            a + DeltaAngle(a, b) * Clamp01(t);

        public static float SmoothStep(float desde, float hasta, float t)
        {
            t = Clamp01(t);
            t = t * t * (3f - 2f * t);
            return hasta * t + desde * (1f - t);
        }

        public static bool IsPowerOfTwo(int value) => value > 0 && (value & (value - 1)) == 0;

        public static int NextPowerOfTwo(int value)
        {
            if (value < 1) return 1;
            int p = 1;
            while (p < value) p <<= 1;
            return p;
        }

        public static int ClosestPowerOfTwo(int value)
        {
            int siguiente = NextPowerOfTwo(value);
            int anterior = siguiente >> 1;
            return value - anterior < siguiente - value ? anterior : siguiente;
        }

        /// <summary>Suaviza un valor hacia el objetivo con velocidad de amortiguación, usando Time.deltaTime.</summary>
        public static float SmoothDamp(float current, float target, ref float currentVelocity, float smoothTime)
        {
            return SmoothDamp(current, target, ref currentVelocity, smoothTime, Mathf.Infinity, Time.deltaTime);
        }

        /// <summary>Suaviza un valor hacia el objetivo con velocidad de amortiguación y velocidad máxima, usando Time.deltaTime.</summary>
        public static float SmoothDamp(float current, float target, ref float currentVelocity, float smoothTime, float maxSpeed)
        {
            return SmoothDamp(current, target, ref currentVelocity, smoothTime, maxSpeed, Time.deltaTime);
        }

        /// <summary>Suaviza un valor hacia el objetivo con la misma fórmula que Mathf.SmoothDamp de Unity.</summary>
        public static float SmoothDamp(float current, float target, ref float currentVelocity, float smoothTime, float maxSpeed, float deltaTime)
        {
            // El tiempo de suavizado nunca es cero para evitar divisiones por cero.
            smoothTime = Mathf.Max(0.0001f, smoothTime);
            float omega = 2f / smoothTime;

            float x = omega * deltaTime;
            float exp = 1f / (1f + x + 0.48f * x * x + 0.235f * x * x * x);

            float change = current - target;
            float originalTo = target;

            // Limita el cambio por frame según la velocidad máxima permitida.
            float maxChange = maxSpeed * smoothTime;
            change = Mathf.Clamp(change, -maxChange, maxChange);
            target = current - change;

            float temp = (currentVelocity + omega * change) * deltaTime;
            currentVelocity = (currentVelocity - omega * temp) * exp;
            float output = target + (change + temp) * exp;

            // Evita que el resultado sobrepase el objetivo original.
            if ((originalTo - current > 0f) == (output > originalTo))
            {
                output = originalTo;
                currentVelocity = (output - originalTo) / deltaTime;
            }

            return output;
        }

        /// <summary>Suaviza un ángulo hacia el objetivo, usando el camino más corto, con Time.deltaTime.</summary>
        public static float SmoothDampAngle(float current, float target, ref float currentVelocity, float smoothTime)
        {
            return SmoothDampAngle(current, target, ref currentVelocity, smoothTime, Mathf.Infinity, Time.deltaTime);
        }

        /// <summary>Suaviza un ángulo hacia el objetivo, usando el camino más corto y velocidad máxima, con Time.deltaTime.</summary>
        public static float SmoothDampAngle(float current, float target, ref float currentVelocity, float smoothTime, float maxSpeed)
        {
            return SmoothDampAngle(current, target, ref currentVelocity, smoothTime, maxSpeed, Time.deltaTime);
        }

        /// <summary>Suaviza un ángulo hacia el objetivo, usando el camino más corto, con la misma fórmula que Unity.</summary>
        public static float SmoothDampAngle(float current, float target, ref float currentVelocity, float smoothTime, float maxSpeed, float deltaTime)
        {
            target = current + Mathf.DeltaAngle(current, target);
            return SmoothDamp(current, target, ref currentVelocity, smoothTime, maxSpeed, deltaTime);
        }
    }

    // ==========================================
    // SISTEMA DE TIEMPO E INPUT
    // ==========================================

    public static class Time
    {
        public static float deltaTime { get; internal set; } = 0.01667f;
        public static float time { get; internal set; } = 0.0f;
        public static int frameCount { get; internal set; } = 0;

        /// <summary>Paso de FixedUpdate (el mismo FixedStep de RuntimeBridge).</summary>
        /// <summary>Paso fijo de física. El setter guarda el valor
        /// (respaldo declarado: el paso nativo sigue siendo 1/60).</summary>
        public static float fixedDeltaTime { get; set; } = 1f / 60f;

        // --- Completado (huecos finos) ---
        // timeScale escala lo que los scripts leen de Time (el
        // ritmo nativo de la simulación no se entera en v1).
        private static float s_timeScale = 1f;
        public static float timeScale
        {
            get => s_timeScale;
            set => s_timeScale = value < 0f ? 0f : value;
        }

        /// <summary>Delta SIN escalar por timeScale (el dt crudo del huésped).</summary>
        public static float unscaledDeltaTime { get; private set; } = 0.01667f;

        /// <summary>Tiempo acumulado sin escalar.</summary>
        public static float unscaledTime { get; private set; } = 0.0f;

        private static float s_desdeCargaNivel = 0.0f;

        /// <summary>Segundos desde que se cargó la escena actual.</summary>
        public static float timeSinceLevelLoad => s_desdeCargaNivel;

        /// <summary>Lo llama SceneManager al cargar una escena.</summary>
        internal static void ReiniciarRelojDeNivel() => s_desdeCargaNivel = 0.0f;

        public static float fixedTime { get; private set; } = 0.0f;

        /// <summary>
        /// Delta de tiempo fijo sin escalar. En este motor el paso fijo no se escala con timeScale,
        /// por lo que coincide con fixedDeltaTime.
        /// </summary>
        public static float fixedUnscaledDeltaTime => fixedDeltaTime;

        /// <summary>
        /// Tiempo fijo sin escalar derivado de fixedTime. Divergencia consciente: como no se puede tocar
        /// BeginFrame, se deshace el escalado acumulado con timeScale cuando es positivo.
        /// </summary>
        public static float fixedUnscaledTime => timeScale > 0f ? fixedTime / timeScale : fixedTime;
        public static float smoothDeltaTime => deltaTime;
        // Defecto de Unity: 1/3 s (docs.unity.com, Handling
        // variation in time). La fisica y FixedUpdate se acotan
        // aparte por pasos/frame, no bajando este reloj: con 1/30
        // un WaitForSeconds(4) exige 120 frames lentos.
        public static float maximumDeltaTime { get; set; } = 1f / 3f;
        public static int captureDeltaTime { get; set; } = 0;
        public static bool inFixedTimeStep => false;
        public static double timeAsDouble => time;
        public static double timeSinceLevelLoadAsDouble => s_desdeCargaNivel;
        public static double unscaledTimeAsDouble => unscaledTime;
        public static double realtimeSinceStartupAsDouble => realtimeSinceStartup;

        // Reloj de pared: arranca en el primer uso y Reset lo reinicia.
        private static System.Diagnostics.Stopwatch? s_clock;

        /// <summary>Segundos reales desde el primer uso (o desde el último Reset).</summary>
        public static float realtimeSinceStartup
        {
            get
            {
                s_clock ??= System.Diagnostics.Stopwatch.StartNew();
                return (float)s_clock.Elapsed.TotalSeconds;
            }
        }

        /// <summary>Avance de frame que hace el huésped al inicio de cada tick.</summary>
        internal static void BeginFrame(float dt)
        {
            frameCount++;
            unscaledDeltaTime = dt;
            unscaledTime += dt;
            s_desdeCargaNivel += dt * s_timeScale;
            // Como Unity: deltaTime se capa a maximumDeltaTime
            // aunque el frame real tarde más;
            // unscaledDeltaTime conserva el dt real.
            float capado = System.Math.Min(dt, maximumDeltaTime);
            float escalado = capado * s_timeScale;
            time += escalado;
            deltaTime = escalado;
            fixedTime += fixedDeltaTime * s_timeScale;
        }

        /// <summary>Vuelta al estado inicial al sustituir el ensamblado del proyecto.</summary>
        internal static void Reset()
        {
            time = 0f;
            frameCount = 0;
            deltaTime = 1f / 60f;
            if (s_clock is null)
                s_clock = System.Diagnostics.Stopwatch.StartNew();
            else
                s_clock.Restart();
        }
    }

    // El enum COMPLETO de Unity, con los valores numéricos de Unity
    // (los datos serializados de un paquete guardan el entero de
    // Unity; con otros valores un KeyCode leído sería otra tecla).
    public enum KeyCode
    {
        None = 0,
        Backspace = 8,
        Tab = 9,
        Clear = 12,
        Return = 13,
        Pause = 19,
        Escape = 27,
        Space = 32,
        Exclaim = 33,
        DoubleQuote = 34,
        Hash = 35,
        Dollar = 36,
        Percent = 37,
        Ampersand = 38,
        Quote = 39,
        LeftParen = 40,
        RightParen = 41,
        Asterisk = 42,
        Plus = 43,
        Comma = 44,
        Minus = 45,
        Period = 46,
        Slash = 47,
        Alpha0 = 48,
        Alpha1 = 49,
        Alpha2 = 50,
        Alpha3 = 51,
        Alpha4 = 52,
        Alpha5 = 53,
        Alpha6 = 54,
        Alpha7 = 55,
        Alpha8 = 56,
        Alpha9 = 57,
        Colon = 58,
        Semicolon = 59,
        Less = 60,
        Equals = 61,
        Greater = 62,
        Question = 63,
        At = 64,
        LeftBracket = 91,
        Backslash = 92,
        RightBracket = 93,
        Caret = 94,
        Underscore = 95,
        BackQuote = 96,
        A = 97,
        B = 98,
        C = 99,
        D = 100,
        E = 101,
        F = 102,
        G = 103,
        H = 104,
        I = 105,
        J = 106,
        K = 107,
        L = 108,
        M = 109,
        N = 110,
        O = 111,
        P = 112,
        Q = 113,
        R = 114,
        S = 115,
        T = 116,
        U = 117,
        V = 118,
        W = 119,
        X = 120,
        Y = 121,
        Z = 122,
        LeftCurlyBracket = 123,
        Pipe = 124,
        RightCurlyBracket = 125,
        Tilde = 126,
        Delete = 127,
        Keypad0 = 256,
        Keypad1 = 257,
        Keypad2 = 258,
        Keypad3 = 259,
        Keypad4 = 260,
        Keypad5 = 261,
        Keypad6 = 262,
        Keypad7 = 263,
        Keypad8 = 264,
        Keypad9 = 265,
        KeypadPeriod = 266,
        KeypadDivide = 267,
        KeypadMultiply = 268,
        KeypadMinus = 269,
        KeypadPlus = 270,
        KeypadEnter = 271,
        KeypadEquals = 272,
        UpArrow = 273,
        DownArrow = 274,
        RightArrow = 275,
        LeftArrow = 276,
        Insert = 277,
        Home = 278,
        End = 279,
        PageUp = 280,
        PageDown = 281,
        F1 = 282,
        F2 = 283,
        F3 = 284,
        F4 = 285,
        F5 = 286,
        F6 = 287,
        F7 = 288,
        F8 = 289,
        F9 = 290,
        F10 = 291,
        F11 = 292,
        F12 = 293,
        F13 = 294,
        F14 = 295,
        F15 = 296,
        Numlock = 300,
        CapsLock = 301,
        ScrollLock = 302,
        RightShift = 303,
        LeftShift = 304,
        RightControl = 305,
        LeftControl = 306,
        RightAlt = 307,
        LeftAlt = 308,
        RightCommand = 309,
        RightApple = 309,
        LeftCommand = 310,
        LeftApple = 310,
        LeftWindows = 311,
        RightWindows = 312,
        AltGr = 313,
        Help = 315,
        Print = 316,
        SysReq = 317,
        Break = 318,
        Menu = 319,
        Mouse0 = 323,
        Mouse1 = 324,
        Mouse2 = 325,
        Mouse3 = 326,
        Mouse4 = 327,
        Mouse5 = 328,
        Mouse6 = 329,
        JoystickButton0 = 350,
        JoystickButton1 = 351,
        JoystickButton2 = 352,
        JoystickButton3 = 353,
        JoystickButton4 = 354,
        JoystickButton5 = 355,
        JoystickButton6 = 356,
        JoystickButton7 = 357,
        JoystickButton8 = 358,
        JoystickButton9 = 359,
        JoystickButton10 = 360,
        JoystickButton11 = 361,
        JoystickButton12 = 362,
        JoystickButton13 = 363,
        JoystickButton14 = 364,
        JoystickButton15 = 365,
        JoystickButton16 = 366,
        JoystickButton17 = 367,
        JoystickButton18 = 368,
        JoystickButton19 = 369,
        Joystick1Button0 = 370,
        Joystick1Button1 = 371,
        Joystick1Button2 = 372,
        Joystick1Button3 = 373,
        Joystick1Button4 = 374,
        Joystick1Button5 = 375,
        Joystick1Button6 = 376,
        Joystick1Button7 = 377,
        Joystick1Button8 = 378,
        Joystick1Button9 = 379,
        Joystick1Button10 = 380,
        Joystick1Button11 = 381,
        Joystick1Button12 = 382,
        Joystick1Button13 = 383,
        Joystick1Button14 = 384,
        Joystick1Button15 = 385,
        Joystick1Button16 = 386,
        Joystick1Button17 = 387,
        Joystick1Button18 = 388,
        Joystick1Button19 = 389,
        Joystick2Button0 = 390,
        Joystick2Button1 = 391,
        Joystick2Button2 = 392,
        Joystick2Button3 = 393,
        Joystick2Button4 = 394,
        Joystick2Button5 = 395,
        Joystick2Button6 = 396,
        Joystick2Button7 = 397,
        Joystick2Button8 = 398,
        Joystick2Button9 = 399,
        Joystick2Button10 = 400,
        Joystick2Button11 = 401,
        Joystick2Button12 = 402,
        Joystick2Button13 = 403,
        Joystick2Button14 = 404,
        Joystick2Button15 = 405,
        Joystick2Button16 = 406,
        Joystick2Button17 = 407,
        Joystick2Button18 = 408,
        Joystick2Button19 = 409,
        Joystick3Button0 = 410,
        Joystick3Button1 = 411,
        Joystick3Button2 = 412,
        Joystick3Button3 = 413,
        Joystick3Button4 = 414,
        Joystick3Button5 = 415,
        Joystick3Button6 = 416,
        Joystick3Button7 = 417,
        Joystick3Button8 = 418,
        Joystick3Button9 = 419,
        Joystick3Button10 = 420,
        Joystick3Button11 = 421,
        Joystick3Button12 = 422,
        Joystick3Button13 = 423,
        Joystick3Button14 = 424,
        Joystick3Button15 = 425,
        Joystick3Button16 = 426,
        Joystick3Button17 = 427,
        Joystick3Button18 = 428,
        Joystick3Button19 = 429,
        Joystick4Button0 = 430,
        Joystick4Button1 = 431,
        Joystick4Button2 = 432,
        Joystick4Button3 = 433,
        Joystick4Button4 = 434,
        Joystick4Button5 = 435,
        Joystick4Button6 = 436,
        Joystick4Button7 = 437,
        Joystick4Button8 = 438,
        Joystick4Button9 = 439,
        Joystick4Button10 = 440,
        Joystick4Button11 = 441,
        Joystick4Button12 = 442,
        Joystick4Button13 = 443,
        Joystick4Button14 = 444,
        Joystick4Button15 = 445,
        Joystick4Button16 = 446,
        Joystick4Button17 = 447,
        Joystick4Button18 = 448,
        Joystick4Button19 = 449,
        Joystick5Button0 = 450,
        Joystick5Button1 = 451,
        Joystick5Button2 = 452,
        Joystick5Button3 = 453,
        Joystick5Button4 = 454,
        Joystick5Button5 = 455,
        Joystick5Button6 = 456,
        Joystick5Button7 = 457,
        Joystick5Button8 = 458,
        Joystick5Button9 = 459,
        Joystick5Button10 = 460,
        Joystick5Button11 = 461,
        Joystick5Button12 = 462,
        Joystick5Button13 = 463,
        Joystick5Button14 = 464,
        Joystick5Button15 = 465,
        Joystick5Button16 = 466,
        Joystick5Button17 = 467,
        Joystick5Button18 = 468,
        Joystick5Button19 = 469,
        Joystick6Button0 = 470,
        Joystick6Button1 = 471,
        Joystick6Button2 = 472,
        Joystick6Button3 = 473,
        Joystick6Button4 = 474,
        Joystick6Button5 = 475,
        Joystick6Button6 = 476,
        Joystick6Button7 = 477,
        Joystick6Button8 = 478,
        Joystick6Button9 = 479,
        Joystick6Button10 = 480,
        Joystick6Button11 = 481,
        Joystick6Button12 = 482,
        Joystick6Button13 = 483,
        Joystick6Button14 = 484,
        Joystick6Button15 = 485,
        Joystick6Button16 = 486,
        Joystick6Button17 = 487,
        Joystick6Button18 = 488,
        Joystick6Button19 = 489,
        Joystick7Button0 = 490,
        Joystick7Button1 = 491,
        Joystick7Button2 = 492,
        Joystick7Button3 = 493,
        Joystick7Button4 = 494,
        Joystick7Button5 = 495,
        Joystick7Button6 = 496,
        Joystick7Button7 = 497,
        Joystick7Button8 = 498,
        Joystick7Button9 = 499,
        Joystick7Button10 = 500,
        Joystick7Button11 = 501,
        Joystick7Button12 = 502,
        Joystick7Button13 = 503,
        Joystick7Button14 = 504,
        Joystick7Button15 = 505,
        Joystick7Button16 = 506,
        Joystick7Button17 = 507,
        Joystick7Button18 = 508,
        Joystick7Button19 = 509,
        Joystick8Button0 = 510,
        Joystick8Button1 = 511,
        Joystick8Button2 = 512,
        Joystick8Button3 = 513,
        Joystick8Button4 = 514,
        Joystick8Button5 = 515,
        Joystick8Button6 = 516,
        Joystick8Button7 = 517,
        Joystick8Button8 = 518,
        Joystick8Button9 = 519,
        Joystick8Button10 = 520,
        Joystick8Button11 = 521,
        Joystick8Button12 = 522,
        Joystick8Button13 = 523,
        Joystick8Button14 = 524,
        Joystick8Button15 = 525,
        Joystick8Button16 = 526,
        Joystick8Button17 = 527,
        Joystick8Button18 = 528,
        Joystick8Button19 = 529,
    }

    public static class Input
    {
        public static bool GetKey(string keyName) => GlassEngine.Core.Input.GetKey(keyName);

        public static bool GetKey(KeyCode key)
        {
            if (key >= KeyCode.Mouse0 && key <= KeyCode.Mouse6)
                return GlassEngine.Core.Input.GetMouseButton((int)key - (int)KeyCode.Mouse0);
            return GlassEngine.Core.Input.GetKey(key);
        }

        public static float GetAxis(string axisName) => GlassEngine.Core.Input.GetAxis(axisName);

        public static bool GetButton(string buttonName) => GlassEngine.Core.Input.GetButton(buttonName);

        /// <summary>Sin joysticks en esta plataforma: lista vacía, como Unity sin mandos.</summary>
        public static string[] GetJoystickNames() => System.Array.Empty<string>();

        /// <summary>Reinicia los ejes virtuales a cero (semántica Unity).</summary>
        public static void ResetInputAxes() => GlassEngine.Core.Input.ResetInputAxes();

        public static Vector2 mousePosition => GlassEngine.Core.Input.mousePosition;

        /// <summary>Acelerómetro: sin sensor en esta plataforma, cero
        /// como en un equipo sin acelerómetro.</summary>
        public static Vector3 acceleration => Vector3.zero;

        public static Vector2 mouseScrollDelta => GlassEngine.Core.Input.mouseScrollDelta;

        public static bool GetMouseButton(int button) => GlassEngine.Core.Input.GetMouseButton(button);

        public static bool GetMouseButtonDown(int button) => GlassEngine.Core.Input.GetMouseButtonDown(button);

        public static bool GetMouseButtonUp(int button) => GlassEngine.Core.Input.GetMouseButtonUp(button);

        public static float GetAxisRaw(string axisName) => GlassEngine.Core.Input.GetAxisRaw(axisName);

        public static bool GetButtonDown(string buttonName) => GlassEngine.Core.Input.GetButtonDown(buttonName);

        public static bool GetButtonUp(string buttonName) => GlassEngine.Core.Input.GetButtonUp(buttonName);

    public static bool GetKeyDown(string name) => GlassEngine.Core.Input.GetKeyDown(name);

    public static bool GetKeyUp(string name) => GlassEngine.Core.Input.GetKeyUp(name);

    public static bool GetKeyDown(KeyCode key)
    {
        if (key >= KeyCode.Mouse0 && key <= KeyCode.Mouse6)
            return GlassEngine.Core.Input.GetMouseButtonDown((int)key - (int)KeyCode.Mouse0);
        return GlassEngine.Core.Input.GetKeyDown(key);
    }

    public static bool GetKeyUp(KeyCode key)
    {
        if (key >= KeyCode.Mouse0 && key <= KeyCode.Mouse6)
            return GlassEngine.Core.Input.GetMouseButtonUp((int)key - (int)KeyCode.Mouse0);
        return GlassEngine.Core.Input.GetKeyUp(key);
    }

    /// <summary>
    /// Cadena de composición IME. En v1 no hay IME: cadena vacía, como Unity sin composición.
    /// </summary>
    public static string compositionString => "";

    /// <summary>
    /// Modo de composición IME. Respaldo local; el motor aún no aplica IME en v1.
    /// </summary>
    public static IMECompositionMode imeCompositionMode { get; set; } = IMECompositionMode.Auto;

    /// <summary>
    /// Posición del cursor de composición. Respaldo local; el motor aún no la usa en v1.
    /// </summary>
    public static Vector2 compositionCursorPos { get; set; }

    /// <summary>
    /// Indica si hay ratón. En escritorio hay ratón; aproximación honesta.
    /// </summary>
    public static bool mousePresent => true;

    /// <summary>
    /// Sin pantalla táctil en v1.
    /// </summary>
    public static bool touchSupported => false;

    /// <summary>
    /// Número de toques activos. Sin pantalla táctil en v1: siempre 0.
    /// </summary>
    public static int touchCount => 0;

    /// <summary>
    /// Devuelve un toque. Sin pantalla táctil en v1. Unity lanzaría fuera de rango;
    /// aquí devolvemos default, divergencia declarada.
    /// </summary>
    public static Touch GetTouch(int index) => default;

    /// <summary>
    /// Respaldo local; sin toques en v1 no tiene efecto.
    /// </summary>
    public static bool simulateMouseWithTouches { get; set; } = true;

    public static bool anyKey => GlassEngine.Core.Input.anyKey;

    public static bool anyKeyDown => GlassEngine.Core.Input.anyKeyDown;
    }

    public static class Debug
    {
        public static void Log(object message) => RuntimeBridge.Log(2, message?.ToString() ?? "null");
        public static void Log(object message, Object context) => Log(message);
        public static void LogWarning(object message) => RuntimeBridge.Log(3, message?.ToString() ?? "null");
        public static void LogWarning(object message, Object context) => LogWarning(message);
        public static void LogError(object message) => RuntimeBridge.LogScriptError(message?.ToString() ?? "null");
        public static void LogError(object message, Object context) => LogError(message);

        private static string Formatear(string formato, object[] args)
        {
            if (args == null || args.Length == 0)
                return formato ?? "null";
            try
            {
                return string.Format(System.Globalization.CultureInfo.InvariantCulture, formato, args);
            }
            catch (System.FormatException)
            {
                return formato;
            }
        }

        public static void LogFormat(string formato, params object[] args) => Log(Formatear(formato, args));
        public static void LogFormat(Object context, string formato, params object[] args) => Log(Formatear(formato, args));
        public static void LogWarningFormat(string formato, params object[] args) => LogWarning(Formatear(formato, args));
        public static void LogWarningFormat(Object context, string formato, params object[] args) => LogWarning(Formatear(formato, args));
        public static void LogErrorFormat(string formato, params object[] args) => LogError(Formatear(formato, args));
        public static void LogErrorFormat(Object context, string formato, params object[] args) => LogError(Formatear(formato, args));

        public static void LogException(System.Exception excepcion) =>
            LogError(excepcion?.ToString() ?? "null");
        public static void LogException(System.Exception excepcion, Object context) => LogException(excepcion);

        /// <summary>Como en Unity: si la condición es falsa, error en consola.</summary>
        public static void Assert(bool condicion)
        {
            if (!condicion)
                LogError("Assertion failed");
        }

        public static void Assert(bool condicion, object mensaje)
        {
            if (!condicion)
                LogError("Assertion failed: " + (mensaje?.ToString() ?? ""));
        }

        public static void Assert(bool condicion, string formato, params object[] args)
        {
            if (!condicion)
                LogError("Assertion failed: " + Formatear(formato, args));
        }

        // DrawLine/DrawRay en Unity pintan en la vista Escena con los
        // gizmos; el motor aún no tiene ese pase de líneas de depura-
        // ción, así que son no-op (el código de juego los llama sin
        // efecto, como en un build de Unity sin gizmos visibles).
        public static void DrawLine(Vector3 inicio, Vector3 fin) { }
        public static void DrawLine(Vector3 inicio, Vector3 fin, Color color) { }
        public static void DrawLine(Vector3 inicio, Vector3 fin, Color color, float duracion) { }
        public static void DrawLine(Vector3 inicio, Vector3 fin, Color color, float duracion, bool pruebaProfundidad) { }
        public static void DrawRay(Vector3 inicio, Vector3 direccion) { }
        public static void DrawRay(Vector3 inicio, Vector3 direccion, Color color) { }
        public static void DrawRay(Vector3 inicio, Vector3 direccion, Color color, float duracion) { }
        public static void DrawRay(Vector3 inicio, Vector3 direccion, Color color, float duracion, bool pruebaProfundidad) { }
    }

    // ==========================================
    // JERARQUÍA DE OBJETOS ESTILO UNITY
    // ==========================================

    [Flags]
    public enum HideFlags
    {
        None = 0,
        HideInHierarchy = 1,
        HideInInspector = 2,
        DontSaveInEditor = 4,
        NotEditable = 8,
        DontSaveInBuild = 16,
        DontUnloadUnusedAsset = 32,
        DontSave = DontSaveInEditor | DontSaveInBuild | DontUnloadUnusedAsset,
        HideAndDontSave = HideInHierarchy | NotEditable | DontSave,
    }

    public class Object
    {
        public string name { get; set; } = "GameObject";

        /// <summary>Atajo de Unity a Debug.Log, heredado por todo
        /// MonoBehaviour.</summary>
        public static void print(object message) => Debug.Log(message);

        /// <summary>Marcas de ocultación/guardado estilo Unity (solo el dato en v1).</summary>
        public HideFlags hideFlags { get; set; } = HideFlags.None;

        /// <summary>Marca interna de destrucción: true tras Destroy/DestroyImmediate.</summary>
        internal bool Destruido { get; private set; }

        /// <summary>Marca este Object como destruido (núcleo de destrucción).</summary>
        internal void MarcarDestruido() => Destruido = true;

        /// <summary>
        /// Un Object cuenta como verdadero si su referencia no es nula Y no
        /// ha sido destruido (fake-null de Unity: tras Destroy/DestroyImmediate,
        /// `if (obj)` pasa a dar false aunque la referencia .NET siga viva).
        /// </summary>
        public static implicit operator bool(Object obj) => obj is not null && !obj.Destruido;

        // ── Asignador de InstanceID (diseño P-S/PS-3) ────────────────────────
        // Un único contador de proceso para todos los objetos. Es de 64 bits para
        // detectar el desbordamiento de int sin dar la vuelta. Nunca se decrementa
        // ni se reinicia, así que ningún número se reutiliza.
        private static long _contadorInstanceId;

        // Cerrojo único para el mapa de entidades y las asignaciones perezosas.
        private static readonly object _cerrojoInstanceId = new();

        // Logs de ciclo de vida (Destroy/DestroyImmediate) solo con
        // GLASS_LOG_LIFECYCLE=1, mismo patrón que MonoBehaviourHost:
        // incondicionales inundaban el registro al destruir una
        // escena entera.
        private static readonly bool s_logLifecycle =
            Environment.GetEnvironmentVariable("GLASS_LOG_LIFECYCLE") == "1";

        // EntityId → instanceID de los objetos con entidad. La entrada se retira
        // en GameObject.UnregisterEntity.
        private static readonly Dictionary<ulong, int> _instanceIdPorEntidad = new();

        // ID perezoso de los objetos solo-gestionados (0 = sin asignar).
        private int _instanceIdGestionado;

        /// <summary>
        /// Pide un número nuevo al asignador de proceso. Lanza si superaría int.MaxValue.
        /// </summary>
        private static int EmitirInstanceId()
        {
            long valor = System.Threading.Interlocked.Increment(ref _contadorInstanceId);
            if (valor > int.MaxValue)
                throw new InvalidOperationException(
                    $"Asignador de InstanceID agotado: el siguiente valor ({valor}) supera int.MaxValue. " +
                    "Los IDs no se reutilizan.");
            return (int)valor;
        }

        /// <summary>
        /// Devuelve el EntityId por el que este objeto entra en el mapa
        /// de entidades, o 0 si va por el campo perezoso. SOLO el
        /// GameObject entra en el mapa: la entidad es suya y el mapa
        /// ancla su ID a la vida de la entidad (el wrapper puede
        /// recrearse y el ID no cambia). Un Component tiene su PROPIO
        /// ID perezoso, distinto del de su GameObject, como en Unity
        /// (cada Object tiene el suyo); enrutarlos al mapa haría que
        /// el GameObject y todos sus componentes compartieran número,
        /// rompiendo la unicidad por instancia.
        /// </summary>
        private ulong ResolverEntidadParaInstanceId() => this switch
        {
            GameObject go => go.EntityId,
            _ => 0UL,
        };

        /// <summary>
        /// ID entero único y estable de esta instancia durante la sesión. Los valores son positivos y empiezan en 1.
        /// </summary>
        public int GetInstanceID()
        {
            ulong entidad = ResolverEntidadParaInstanceId();

            if (entidad != 0)
            {
                lock (_cerrojoInstanceId)
                {
                    // Re-resolver DENTRO del cerrojo: si un Destroy
                    // concurrente ya desregistró la entidad, este
                    // objeto ya es solo-gestionado y su número vive en
                    // el campo perezoso (UnregisterEntity lo transfirió
                    // ahí); sin esta segunda lectura, la ventana entre
                    // la retirada del mapa y EntityId = 0 emitiría un
                    // número nuevo y reinsertaría una entrada huérfana.
                    entidad = ResolverEntidadParaInstanceId();
                    if (entidad != 0)
                    {
                        if (_instanceIdPorEntidad.TryGetValue(entidad, out int existente))
                            return existente;

                        // Solo se pide número al asignador cuando se crea la entrada.
                        int nuevo = EmitirInstanceId();
                        _instanceIdPorEntidad.Add(entidad, nuevo);
                        return nuevo;
                    }
                }
            }

            // Camino rápido sin cerrojo cuando el ID ya está asignado.
            int actual = System.Threading.Volatile.Read(ref _instanceIdGestionado);
            if (actual != 0)
                return actual;

            lock (_cerrojoInstanceId)
            {
                if (_instanceIdGestionado == 0)
                    System.Threading.Volatile.Write(ref _instanceIdGestionado, EmitirInstanceId());
                return _instanceIdGestionado;
            }
        }

        /// <summary>
        /// Retira la entrada del mapa EntityId → instanceID. No toca el contador.
        /// Si hay un heredero (el wrapper que se está desregistrando),
        /// el número pasa a su campo perezoso: un GameObject destruido
        /// sigue devolviendo SU instanceID (como en Unity) sin ocupar
        /// la entrada del mapa ni emitir un número nuevo.
        /// </summary>
        internal static void RetirarInstanceIdDeEntidad(ulong entityId, Object? heredero = null)
        {
            lock (_cerrojoInstanceId)
            {
                if (_instanceIdPorEntidad.Remove(entityId, out int emitido) && heredero is not null)
                    heredero.FijarIdPerezoso(emitido);
            }
        }

        /// <summary>
        /// Purga en bloque del mapa EntityId → instanceID
        /// (teardown/purga por generación): el número de cada
        /// wrapper condenado pasa a su campo perezoso (sigue
        /// devolviendo SU instanceID ya destruido) y el mapa se
        /// reconstruye con los supervivientes, o se vacía entero si
        /// <paramref name="todo"/>. Sin Remove por objeto.
        /// </summary>
        internal static void PurgarInstanceIdsEnBloque(
            System.Collections.Generic.IReadOnlyDictionary<ulong, GameObject> wrappersCondenados,
            bool todo)
        {
            lock (_cerrojoInstanceId)
            {
                foreach (var par in wrappersCondenados)
                {
                    if (_instanceIdPorEntidad.TryGetValue(par.Key, out int emitido)
                        && par.Value is not null
                        && System.Threading.Volatile.Read(ref par.Value._instanceIdGestionado) == 0)
                    {
                        System.Threading.Volatile.Write(
                            ref par.Value._instanceIdGestionado, emitido);
                    }
                }
                if (todo)
                {
                    _instanceIdPorEntidad.Clear();
                    return;
                }
                var quedan = new System.Collections.Generic.List<
                    System.Collections.Generic.KeyValuePair<ulong, int>>();
                foreach (var par in _instanceIdPorEntidad)
                {
                    if (!wrappersCondenados.ContainsKey(par.Key))
                        quedan.Add(par);
                }
                _instanceIdPorEntidad.Clear();
                foreach (var par in quedan)
                    _instanceIdPorEntidad[par.Key] = par.Value;
            }
        }

        /// <summary>Fija el ID perezoso si aún no tiene uno (herencia al destruir la entidad).</summary>
        internal void FijarIdPerezoso(int id)
        {
            lock (_cerrojoInstanceId)
            {
                if (_instanceIdGestionado == 0)
                    System.Threading.Volatile.Write(ref _instanceIdGestionado, id);
            }
        }

        /// <summary>
        /// Pone el ID perezoso a 0 para que un clon no herede el ID del original.
        /// </summary>
        internal void ReiniciarIdParaClon()
        {
            lock (_cerrojoInstanceId)
            {
                System.Threading.Volatile.Write(ref _instanceIdGestionado, 0);
            }
        }

        /// <summary>
        /// Instanciación real de Unity: sobre un GameObject/Component con
        /// entidad duplica la entidad nativa y su subárbol; sobre un
        /// ScriptableObject u otro Object de datos clona sus datos
        /// serializados. Forma no genérica.
        /// </summary>
        public static Object Instantiate(Object original)
        {
            var clon = InstanciarNucleo(original, out var clonRaiz);
            DespertarClon(clonRaiz);
            return clon!;
        }

        /// <summary>
        /// Awake/OnEnable de los MonoBehaviour de código del clon, antes
        /// de devolverlo y ya parentado/colocado, como en Unity (PS-7).
        /// Los scripts de escena del clon despiertan por su huésped.
        /// </summary>
        private static void DespertarClon(GameObject? clonRaiz)
        {
            if (clonRaiz is not null)
                GlassEngine.Core.Hosting.CicloVidaCodigo.AlInstanciar(clonRaiz);
        }

        /// <summary>
        /// Como <see cref="Instantiate(Object)"/>, dejando el clon hijo
        /// del padre dado conservando el transform LOCAL del original
        /// respecto al padre nuevo (semántica oficial de Unity para
        /// Instantiate(Object, Transform), verificada en el paso 0 de
        /// PS-3: la posición y rotación existentes del original se usan
        /// como locales del clon).
        /// </summary>
        public static Object Instantiate(Object original, Transform parent)
        {
            var clon = InstanciarNucleo(original, out var clonRaiz);
            AplicarPadreConservandoLocal(clonRaiz, original, parent);
            DespertarClon(clonRaiz);
            return clon!;
        }

        /// <summary>Instancia como hijo del padre; con
        /// worldPositionStays conserva el transform de mundo del
        /// original, sin él usa su local (Unity).</summary>
        public static Object Instantiate(Object original, Transform parent, bool worldPositionStays)
        {
            var clon = InstanciarNucleo(original, out var clonRaiz);
            if (worldPositionStays && clonRaiz is not null)
                clonRaiz.transform.SetParent(parent, true);
            else
                AplicarPadreConservandoLocal(clonRaiz, original, parent);
            DespertarClon(clonRaiz);
            return clon!;
        }

        public static T Instantiate<T>(T original, Transform parent, bool worldPositionStays) where T : Object
        {
            return (T)Instantiate((Object)original!, parent, worldPositionStays);
        }

        /// <summary>Forma genérica de <see cref="Instantiate(Object)"/>.</summary>
        public static T Instantiate<T>(T original) where T : Object
        {
            return (T)Instantiate((Object)original!);
        }

        /// <summary>Forma genérica de <see cref="Instantiate(Object, Transform)"/>.</summary>
        public static T Instantiate<T>(T original, Transform parent) where T : Object
        {
            return (T)Instantiate((Object)original!, parent);
        }

        /// <summary>
        /// Instancia el original y coloca el clon en la posición y
        /// rotación de MUNDO dadas (forma no genérica).
        /// </summary>
        public static Object Instantiate(Object original, Vector3 position, Quaternion rotation)
        {
            var clon = InstanciarNucleo(original, out var clonRaiz);
            AplicarPosicionRotacionMundo(clonRaiz, position, rotation);
            DespertarClon(clonRaiz);
            return clon!;
        }

        /// <summary>
        /// Como la de posición y rotación, dejando la copia hija del
        /// padre dado conservando su transform de mundo (la forma de
        /// Unity que usa el Dungeon para poblar contenedores).
        /// </summary>
        public static Object Instantiate(Object original, Vector3 position, Quaternion rotation, Transform parent)
        {
            var clon = InstanciarNucleo(original, out var clonRaiz);
            // Unity: esta sobrecarga fija posición/rotación de MUNDO y
            // parenta, pero NO conserva la escala de mundo: el clon
            // conserva el localScale del prefab y hereda la escala del
            // padre (un attachment bajo un socket a escala 0,5 nace a
            // 0,5). SetParent(worldPositionStays) sí conservaría la
            // escala de mundo escribiendo localScale=2, y el Awake del
            // clon mediría sus hijos al doble (medido en NeoFPS: la
            // pose ADS salía desplazada exactamente el offset del Aim).
            Vector3 escalaLocal = clonRaiz?.transform.localScale ?? Vector3.one;
            AplicarPosicionRotacionMundo(clonRaiz, position, rotation);
            if (clonRaiz is not null)
            {
                clonRaiz.transform.SetParent(parent, true);
                clonRaiz.transform.localScale = escalaLocal;
            }
            DespertarClon(clonRaiz);
            return clon!;
        }

        /// <summary>
        /// Forma genérica de <see cref="Instantiate(Object, Vector3, Quaternion)"/>.
        /// </summary>
        public static T Instantiate<T>(T original, Vector3 position, Quaternion rotation) where T : Object
        {
            return (T)Instantiate((Object)original!, position, rotation);
        }

        /// <summary>
        /// Forma genérica de <see cref="Instantiate(Object, Vector3, Quaternion, Transform)"/>.
        /// </summary>
        public static T Instantiate<T>(T original, Vector3 position, Quaternion rotation, Transform parent) where T : Object
        {
            return (T)Instantiate((Object)original!, position, rotation, parent);
        }

        /// <summary>
        /// Núcleo de la instanciación: según el tipo real del original,
        /// clona datos serializados (ScriptableObject y demás assets) o
        /// duplica la entidad nativa (GameObject y Component con
        /// entidad). <paramref name="clonRaiz"/> es el GameObject raíz
        /// del clon cuando lo hay (aunque el componente devuelto aún no
        /// exista porque su huésped nace en la reconciliación): las
        /// sobrecargas con padre o posición lo usan para colocar la
        /// raíz aunque el valor devuelto sea null.
        /// </summary>
        private static Object? InstanciarNucleo(Object original, out GameObject? clonRaiz)
        {
            clonRaiz = null;
            if (original is null)
                throw new ArgumentNullException(nameof(original));

            if (original is ScriptableObject)
            {
                var clon = ClonadorDatos.ClonarDatosSerializados(original);
                ((ScriptableObject)clon).OnEnable();
                return clon;
            }

            if (original is GameObject go)
            {
                if (go.EntityId != 0)
                {
                    clonRaiz = ClonarGameObject(go);
                    // El clon nativo trae lo de escena; los MonoBehaviour
                    // añadidos por código se clonan encima (PS-7).
                    if (clonRaiz is not null)
                        ClonadorDatos.ClonarComponentesDeCodigo(go, clonRaiz);
                    return clonRaiz;
                }

                // Sin entidad nativa (consola sin puente): clon profundo
                // de la jerarquía gestionada, con componentes e hijos y
                // referencias internas remapeadas (PS-7). Antes era un
                // clon desnudo sin componentes.
                clonRaiz = ClonadorDatos.ClonarJerarquiaLocal(go);
                return clonRaiz;
            }

            if (original is Component comp)
            {
                if (comp.gameObject is null)
                {
                    Debug.LogError($"[Instantiate] El Component '{comp.GetType().Name}' no tiene GameObject.");
                    return null;
                }

                if (comp.gameObject.EntityId == 0)
                {
                    // Como Unity: se clona la jerarquía entera y se
                    // devuelve el componente correspondiente del clon.
                    clonRaiz = ClonadorDatos.ClonarJerarquiaLocal(comp.gameObject, out var mapaLocal);
                    if (mapaLocal.TryGetValue(comp, out Component? clonLocal))
                        return clonLocal;
                    if (original is Transform)
                        return clonRaiz.transform;
                    return clonRaiz.GetComponent(comp.GetType());
                }

                clonRaiz = ClonarGameObject(comp.gameObject);
                if (clonRaiz is null)
                    return null;

                var mapaCodigo = ClonadorDatos.ClonarComponentesDeCodigo(comp.gameObject, clonRaiz);

                if (original is Transform)
                    return clonRaiz.transform;

                // Un componente de código (MonoBehaviour sin huésped o
                // cualquier Behaviour añadido con AddComponent, p. ej.
                // AudioSource) se devuelve recién clonado; uno de escena
                // puede ser null hasta que la reconciliación cree su
                // huésped, el mismo contrato que GameObject.Spawn.
                if (mapaCodigo.TryGetValue(comp, out Component? clonCodigo))
                    return clonCodigo;
                return clonRaiz.GetComponent(comp.GetType());
            }

            // Cualquier otro Object de datos (Material, Texture, Mesh…):
            // Unity también clona estos assets copiando sus datos.
            return ClonadorDatos.ClonarDatosSerializados(original);
        }

        /// <summary>
        /// Duplica la entidad nativa de <paramref name="original"/> y su
        /// subárbol a través del puente del motor, devolviendo el
        /// wrapper del GameObject clonado (con el sufijo «(Clone)» de
        /// Unity en su nombre).
        /// </summary>
        private static GameObject? ClonarGameObject(GameObject original)
        {
            // Raíz-asset de prefab: en Unity el asset no vive en
            // ninguna escena e Instantiate lo instancia fresco en la
            // actual; aquí la raíz escondida muere al recargar la
            // escena o al Stop. Instanciar desde el asset por GUID,
            // que sobrevive a todo eso.
            if (GlassEngine.Core.Hosting.SerializedFields.s_guidPorRaizAsset
                    .TryGetValue(original.EntityId, out string? guidAsset))
            {
                ulong idFresco = RuntimeBridge.InstantiatePrefab(
                    guidAsset, GlassEngine.Core.Interop.Vector3.Zero);
                if (idFresco != 0)
                {
                    var fresco = GameObject.GetOrCreate(idFresco, original.name);
                    fresco.name = original.name + " (Clone)";
                    if (GlassEngine.Core.Hosting.SerializedFields.s_activoAsset
                            .TryGetValue(original.EntityId, out bool activoFresco))
                        fresco.SetActive(activoFresco);
                    return fresco;
                }
                // Sin asset resoluble se cae al clon de entidad.
            }

            ulong nuevoId = RuntimeBridge.CloneEntity(original.EntityId);
            if (nuevoId == 0)
            {
                Debug.LogError($"[Instantiate] El motor no pudo clonar '{original.name}' (EntityId: {original.EntityId}).");
                return null;
            }

            var clon = GameObject.GetOrCreate(nuevoId, original.name);
            clon.name = original.name + " (Clone)";
            // Si el original es la raíz materializada de un asset
            // prefab (escondida inactiva en escena), el clon recupera
            // el activeSelf del asset, como en Unity.
            if (GlassEngine.Core.Hosting.SerializedFields.s_activoAsset
                    .TryGetValue(original.EntityId, out bool activoAsset))
                clon.SetActive(activoAsset);
            return clon;
        }

        /// <summary>
        /// Reparenta la raíz del clon bajo <paramref name="parent"/>
        /// con worldPositionStays: false y reafirma el transform local
        /// del original: el clon conserva el LOCAL respecto al padre
        /// nuevo. Sin raíz (asset de datos) no hace nada, como en Unity.
        /// </summary>
        private static void AplicarPadreConservandoLocal(GameObject? clonRaiz, Object original, Transform? parent)
        {
            if (clonRaiz is null)
                return;
            Transform? tOrig = original switch
            {
                GameObject g => g.transform,
                Component c => c.gameObject?.transform,
                _ => null
            };
            if (tOrig is null)
                return;

            var tClon = clonRaiz.transform;
            tClon.SetParent(parent, false);
            tClon.localPosition = tOrig.localPosition;
            tClon.localRotation = tOrig.localRotation;
            tClon.localScale = tOrig.localScale;
        }

        /// <summary>
        /// Coloca la raíz del clon en la posición y rotación de MUNDO
        /// indicadas; sin raíz (asset de datos) no hace nada.
        /// </summary>
        private static void AplicarPosicionRotacionMundo(GameObject? clonRaiz, Vector3 position, Quaternion rotation)
        {
            if (clonRaiz is null)
                return;
            clonRaiz.transform.position = position;
            clonRaiz.transform.rotation = rotation;
        }

        // --- Búsqueda de objetos en escena (C2) ---
        // v1: solo se indexan las instancias ENVUELTAS, es decir, los scripts
        // MonoBehaviour vivos de MonoBehaviourRegistry. Los componentes nativos
        // (Transform, etc.) no están indexados: para esos tipos el resultado es
        // null o un array vacío.
        // Por defecto se excluyen las instancias cuyo gameObject no está activo
        // (activeInHierarchy); includeInactive=true las incluye.
        // La búsqueda lee el registro tal cual. No despierta a nadie ni toca el
        // ciclo de vida. Nunca lanza: un tipo nulo o una entrada incompleta dan
        // null o vacío. Los arrays devueltos son siempre copias nuevas, nunca null.

        /// <summary>
        /// Núcleo común: recorre el registro en orden de creación y filtra por tipo
        /// y actividad. Si soloPrimero es true, corta en la primera coincidencia.
        /// </summary>
        private static System.Collections.Generic.List<Object> RecogerEnvueltos(
            System.Type? type, bool includeInactive, bool soloPrimero)
        {
            var resultado = new System.Collections.Generic.List<Object>();
            if (type is null) return resultado;

            // Por el índice de tipos del registro: buscar un tipo
            // ausente o tardío no barre todos los hosts (en teardown,
            // cada OnDisable que busca un manager ya destruido
            // pagaba O(hosts) y el Stop quedaba O(n²)).
            foreach (var host in MonoBehaviourRegistry.CandidatosPorTipo(type))
            {
                var w = host?.Wrapped;
                if (w is null || w.Destruido) continue;

                if (!includeInactive)
                {
                    var go = w.gameObject;
                    if (go is null || !go.activeInHierarchy) continue;
                }

                resultado.Add(w);
                if (soloPrimero) break;
            }

            // Caída a la escena viva para Camera (paquete
            // LookAt/Camera.main): una cámara de la escena no es un
            // script y nunca entra en el registro; sin esta caída,
            // FindObjectOfType<Camera> devolvía null con la cámara
            // presente y activa (validación P2 de Análisis).
            // En teardown no se materializa nada: solo envueltos
            // existentes no destruidos (misma guarda que Find).
            if (!RuntimeBridge.EnTeardown && typeof(Camera).IsAssignableFrom(type))
            {
                foreach (var cam in Camera.CamarasDeEscena(includeInactive))
                {
                    if (!resultado.Contains(cam))
                        resultado.Add(cam);
                    if (soloPrimero) break;
                }
            }
            return resultado;
        }

        private static Object? PrimeroEnvuelto(System.Type? type, bool includeInactive)
        {
            var lista = RecogerEnvueltos(type, includeInactive, soloPrimero: true);
            return lista.Count > 0 ? lista[0] : null;
        }

        /// <summary>Copia tipada de la lista (array nuevo, nunca null).</summary>
        private static T[] CopiaTipada<T>(System.Collections.Generic.List<Object> lista) where T : Object
        {
            var arr = new T[lista.Count];
            for (int i = 0; i < lista.Count; i++) arr[i] = (T)lista[i];
            return arr;
        }

        /// <summary>
        /// Ordena por EntityId del GameObject. Los empates (varios scripts en el
        /// mismo GameObject) conservan el orden de creación. Las instancias sin
        /// gameObject van al final.
        /// </summary>
        private static void OrdenarPorEntityId(System.Collections.Generic.List<Object> lista)
        {
            var claves = new (ulong id, int orden, Object obj)[lista.Count];
            for (int i = 0; i < lista.Count; i++)
            {
                ulong id = ulong.MaxValue;
                if (lista[i] is MonoBehaviour mb && mb.gameObject is not null)
                    id = mb.gameObject.EntityId;
                claves[i] = (id, i, lista[i]);
            }

            System.Array.Sort(claves, (a, b) =>
            {
                int c = a.id.CompareTo(b.id);
                return c != 0 ? c : a.orden.CompareTo(b.orden);
            });

            for (int i = 0; i < claves.Length; i++) lista[i] = claves[i].obj;
        }

        // FindObjectOfType: primera instancia en orden de creación, o null.

        public static T FindObjectOfType<T>() where T : Object
        {
            return (T)PrimeroEnvuelto(typeof(T), false)!;
        }

        public static T FindObjectOfType<T>(bool includeInactive) where T : Object
            => (T)PrimeroEnvuelto(typeof(T), includeInactive)!;

        public static Object? FindObjectOfType(System.Type type)
            => PrimeroEnvuelto(type, false);

        public static Object? FindObjectOfType(System.Type type, bool includeInactive)
            => PrimeroEnvuelto(type, includeInactive);

        // FindObjectsOfType: todas en orden de creación (array vacío si no hay).

        public static T[] FindObjectsOfType<T>() where T : Object
            => CopiaTipada<T>(RecogerEnvueltos(typeof(T), false, soloPrimero: false));

        public static T[] FindObjectsOfType<T>(bool includeInactive) where T : Object
            => CopiaTipada<T>(RecogerEnvueltos(typeof(T), includeInactive, soloPrimero: false));

        public static Object[] FindObjectsOfType(System.Type type)
            => RecogerEnvueltos(type, false, soloPrimero: false).ToArray();

        public static Object[] FindObjectsOfType(System.Type type, bool includeInactive)
            => RecogerEnvueltos(type, includeInactive, soloPrimero: false).ToArray();

        // FindFirstObjectByType / FindAnyObjectByType: en v1 equivalen a FindObjectOfType.

        public static T FindFirstObjectByType<T>() where T : Object
            => FindObjectOfType<T>(false);

        public static T FindFirstObjectByType<T>(FindObjectsInactive inactive) where T : Object
            => FindFirstObjectByType<T>(inactive == FindObjectsInactive.Include);
        public static T FindAnyObjectByType<T>(FindObjectsInactive inactive) where T : Object
            => FindFirstObjectByType<T>(inactive == FindObjectsInactive.Include);
        public static T FindFirstObjectByType<T>(bool includeInactive) where T : Object
            => FindObjectOfType<T>(includeInactive);

        public static Object? FindFirstObjectByType(System.Type type)
            => FindObjectOfType(type, false);

        public static Object? FindFirstObjectByType(System.Type type, bool includeInactive)
            => FindObjectOfType(type, includeInactive);

        public static T FindAnyObjectByType<T>() where T : Object
            => FindObjectOfType<T>(false);

        public static T FindAnyObjectByType<T>(bool includeInactive) where T : Object
            => FindObjectOfType<T>(includeInactive);

        public static Object? FindAnyObjectByType(System.Type type)
            => FindObjectOfType(type, false);

        public static Object? FindAnyObjectByType(System.Type type, bool includeInactive)
            => FindObjectOfType(type, includeInactive);

        // FindObjectsByType: None = orden de creación; InstanceID = por EntityId.
        // Un valor de sortMode desconocido se trata como None.

        public static T[] FindObjectsByType<T>(FindObjectsSortMode sortMode) where T : Object
            => FindObjectsByType<T>(false, sortMode);

        public static T[] FindObjectsByType<T>(FindObjectsInactive inactive, FindObjectsSortMode sortMode) where T : Object
            => FindObjectsByType<T>(inactive == FindObjectsInactive.Include, sortMode);

        public static T[] FindObjectsByType<T>(bool includeInactive, FindObjectsSortMode sortMode) where T : Object
        {
            var lista = RecogerEnvueltos(typeof(T), includeInactive, soloPrimero: false);
            if (sortMode == FindObjectsSortMode.InstanceID) OrdenarPorEntityId(lista);
            return CopiaTipada<T>(lista);
        }

        /// <summary>
        /// Destruye el objeto AL FINAL DEL FRAME en Unity; en este motor no
        /// hay cola de fin de frame todavía (fuera de alcance de este
        /// paquete) y Destroy actúa en la misma llamada, igual que
        /// DestroyImmediate salvo por el permiso de borrar activos: Destroy
        /// SÍ puede destruir un ScriptableObject compartido (en tiempo de
        /// juego no hay editor que proteja datos de activos).
        /// </summary>
        public static void Destroy(Object obj) => DestruirNucleo(obj, allowDestroyingAssets: true, inmediato: false);

        /// <summary>
        /// Destruye tras <paramref name="delay"/> segundos de juego.
        /// Divergencia v1: sin cola de destrucción diferida todavía,
        /// actúa en la misma llamada como Destroy (declarado).
        /// </summary>
        public static void Destroy(Object obj, float delay) => Destroy(obj);

        /// <summary>
        /// Destruye el objeto EN EL ACTO (como Object.DestroyImmediate de
        /// Unity): a diferencia de Destroy, con un ScriptableObject
        /// compartido exige allowDestroyingAssets=true o lo rechaza, para no
        /// perder datos de un activo por una llamada hecha sin querer.
        /// </summary>
        public static void DestroyImmediate(Object obj) => DestruirNucleo(obj, allowDestroyingAssets: false, inmediato: true);

        /// <summary>Sobrecarga explícita: permite o no destruir activos compartidos.</summary>
        public static void DestroyImmediate(Object obj, bool allowDestroyingAssets) => DestruirNucleo(obj, allowDestroyingAssets, inmediato: true);

        /// <summary>
        /// Núcleo compartido de Destroy/DestroyImmediate (paquete P-A): antes
        /// solo GameObject se destruía de verdad; Component y ScriptableObject
        /// caían en silencio. Aquí se cubren los tres casos con el mismo
        /// contrato de fake-null (Destruido) y de log.
        /// </summary>
        private static void DestruirNucleo(Object? obj, bool allowDestroyingAssets, bool inmediato)
        {
            if (obj is null || obj.Destruido) return;

            string prefijo = inmediato ? "[DestroyImmediate]" : "[Destroy]";

            if (obj is GameObject go)
            {
                // Recoge el subárbol en post-orden (hijos antes que el padre),
                // con guarda de visitados y profundidad máxima: una jerarquía
                // corrupta (ciclo) no debe colgar la destrucción.
                var ids = new System.Collections.Generic.List<ulong>();
                if (go.EntityId != 0)
                {
                    RecogerSubarbolPostOrden(go.EntityId, ids, new System.Collections.Generic.HashSet<ulong>(), 0);
                }

                // OnDisable/OnDestroy de los MonoBehaviour de código del
                // subárbol (PS-7), ANTES de destruir la entidad nativa:
                // el código del usuario aún puede leer su transform. Los
                // huéspedes se finalizan abajo como hasta ahora.
                var subarbol = GlassEngine.Core.Hosting.CicloVidaCodigo.AlDestruirSubarbol(go);

                bool existia = go.EntityId != 0 && RuntimeBridge.DestroyEntity(go.EntityId);

                // Finaliza síncronamente las instancias de script del subárbol:
                // a diferencia del camino viejo (diferido a la reconciliación
                // del frame), aquí OnDestroy del usuario ya ha corrido cuando
                // esta llamada retorna.
                if (ids.Count > 0)
                {
                    RuntimeBridge.DestroyInstancesForEntities(ids);
                }

                ulong entidadOriginal = go.EntityId;
                lock (_cerrojoInstanceId)
                {
                    foreach (ulong id in ids)
                    {
                        // El wrapper se recoge ANTES de desregistrar: una vez
                        // desregistrado, WrapperDeEntidad(id) ya no lo encuentra.
                        var wrapper = GameObject.WrapperDeEntidad(id);
                        GameObject.UnregisterEntity(id);
                        wrapper?.MarcarDestruidoDeEscena();
                    }
                }
                // El propio 'go' puede no estar en 'ids' si su EntityId era 0
                // (objeto solo-gestionado): márcalo de todos modos. Y los
                // descendientes solo locales del subárbol, que tampoco
                // están en 'ids' (PS-7).
                foreach (var nodo in subarbol)
                {
                    if (!nodo.Destruido)
                        nodo.MarcarDestruidoDeEscena();
                }
                if (!go.Destruido)
                    go.MarcarDestruidoDeEscena();

                if (s_logLifecycle)
                {
                    if (existia)
                        Debug.Log($"{prefijo} Entidad destruida: '{go.name}' (EntityId: {entidadOriginal})");
                    else
                        Debug.Log($"{prefijo} Destruyendo objeto '{go.name}' (EntityId: {entidadOriginal})");
                }
                return;
            }

            if (obj is Component comp)
            {
                // Como en Unity: el Transform no se destruye nunca por sí
                // solo (su ciclo de vida es el del GameObject).
                if (comp is Transform)
                {
                    Debug.LogError($"Can't destroy Transform component of '{comp.gameObject?.name}'. If you want to destroy the gameObject, please call 'Destroy' on the gameObject instead. Destroying the transform component is not allowed.");
                    return;
                }

                if (comp is MonoBehaviour mb && mb.Host is not null)
                {
                    // El huésped entrega OnDisable+OnDestroy del usuario y se
                    // desvincula solo (incluido RemoveComponentInternal).
                    RuntimeBridge.DestroyInstance(mb.Host);
                }
                else
                {
                    if (comp is MonoBehaviour mbSinHost)
                    {
                        // OnDisable/OnDestroy mágicos una sola vez, con
                        // contención (PS-7): antes solo corría el virtual.
                        GlassEngine.Core.Hosting.CicloVidaCodigo.AlDestruirComponente(mbSinHost);
                    }
                    comp.gameObject?.RemoveComponentInternal(comp);
                }

                // Límite v1: esto retira el wrapper gestionado. El cuerpo
                // nativo de un componente materializado (Rigidbody/Collider)
                // es otro mecanismo y no entra en este paquete.
                comp.MarcarDestruido();
                if (s_logLifecycle)
                    Debug.Log($"{prefijo} Componente destruido: '{comp.GetType().Name}' de '{comp.gameObject?.name}'");
                return;
            }

            if (obj is ScriptableObject so)
            {
                bool destruido = ScriptableObject.IntentarDestruir(so, allowDestroyingAssets, inmediato);
                if (!destruido)
                {
                    Debug.LogError("Destroying assets is not permitted to avoid data loss. If you really want to remove an asset use DestroyImmediate (theObject, true);");
                    return;
                }
                so.MarcarDestruido();
                if (s_logLifecycle)
                    Debug.Log($"{prefijo} Activo destruido: '{so.name}'");
                return;
            }

            // Cualquier otro Object (sin recurso nativo que liberar en v1):
            // solo se marca destruido para que el fake-null funcione.
            obj.MarcarDestruido();
        }

        /// <summary>
        /// Recoge, en post-orden, los EntityId del subárbol de 'entityId'
        /// (él incluido al final). Guarda de visitados contra ciclos y
        /// límite de profundidad: una jerarquía corrupta no debe recursar
        /// sin fin.
        /// </summary>
        private static void RecogerSubarbolPostOrden(ulong entityId, System.Collections.Generic.List<ulong> salida, System.Collections.Generic.HashSet<ulong> visitados, int profundidad)
        {
            if (entityId == 0 || profundidad > 64 || !visitados.Add(entityId)) return;

            int hijos = RuntimeBridge.GetChildCount(entityId);
            for (int i = 0; i < hijos; i++)
            {
                ulong hijo = RuntimeBridge.GetChild(entityId, i);
                if (hijo != 0)
                    RecogerSubarbolPostOrden(hijo, salida, visitados, profundidad + 1);
            }
            salida.Add(entityId);
        }

        /// <summary>
        /// DontDestroyOnLoad de Unity: marca el objeto para que el cambio
        /// de escena NO lo destruya ni lo descargue —sigue vivo y
        /// funcionando en la escena nueva, con su subárbol (hijos y
        /// descendientes) y su instancia de script intacta (su estado no
        /// se reinicia)—. Acepta un GameObject o un Component (en cuyo
        /// caso se marca su GameObject, como en Unity); solo tiene efecto
        /// sobre una entidad del motor (EntityId != 0); para un objeto
        /// solo-gestionado no hay nada nativo que marcar. Destroy sigue
        /// pudiendo destruirlo.
        /// </summary>
        public static void DontDestroyOnLoad(Object obj)
        {
            GameObject? go = obj switch
            {
                GameObject g => g,
                Component c => c.gameObject,
                _ => null,
            };
            if (go != null)
            {
                if (go.EntityId != 0 && RuntimeBridge.DontDestroyOnLoad(go.EntityId))
                {
                    Debug.Log($"[DontDestroyOnLoad] '{go.name}' (EntityId: {go.EntityId}) sobrevive al cambio de escena.");
                }
                else
                {
                    Debug.Log($"[DontDestroyOnLoad] '{go.name}' no se pudo marcar (EntityId: {go.EntityId}).");
                }
            }
        }

        /// <summary>
        /// Consulta DontDestroyOnLoad: true si el objeto sobrevive
        /// al cambio de escena, es decir, si su GameObject o
        /// cualquier ancestro de su jerarquía lleva la marca de
        /// <see cref="DontDestroyOnLoad"/> (en Unity el DDOL aplica
        /// a la raíz y preserva todo su subárbol: un hijo de una
        /// raíz marcada es superviviente aunque nadie lo marcara a
        /// él). Acepta un GameObject o un Component, como
        /// <see cref="DontDestroyOnLoad"/>. False para objetos sin
        /// entidad del motor, destruidos o inexistentes, y también
        /// si el puente de consulta no está conectado (motor o DLL
        /// anteriores a este puente: fallback declarado, no se
        /// inventa supervivencia). Tras el cambio de escena el
        /// superviviente sigue respondiendo true y el no
        /// superviviente ya no existe (false); tras Stop la escena
        /// autorada restaurada responde sin la marca de Play. Es la
        /// consulta general para purgar colas por cambio de
        /// escena/Stop conservando supervivientes.
        /// </summary>
        public static bool IsDontDestroyOnLoad(Object? obj)
        {
            GameObject? go = obj switch
            {
                GameObject g => g,
                Component c => c.gameObject,
                _ => null,
            };
            if (go == null || go.EntityId == 0) return false;
            return RuntimeBridge.IsDontDestroyOnLoad(go.EntityId);
        }
    }

    /// <summary>
    /// Orden de los resultados de FindObjectsByType.
    /// None = orden de creación; InstanceID = orden por EntityId del GameObject.
    /// </summary>
    public enum FindObjectsSortMode
    {
        None,
        InstanceID
    }

    /// <summary>Si FindObjectsByType incluye objetos inactivos (Unity).</summary>
    public enum FindObjectsInactive
    {
        Exclude,
        Include
    }

    /// <summary>
    /// Primitivas integradas del motor: cada valor nombra el modelo del
    /// AssetCache con esa forma y su collider inferido (la esfera choca
    /// como esfera, el cilindro como cilindro...).
    /// </summary>
    public enum PrimitiveType
    {
        Cube,
        Sphere,
        Capsule,
        Cylinder,
        Plane,
    }

    public class Component : Object
    {
        public GameObject gameObject { get; internal set; } = null!;
        public void SendMessage(string methodName) => gameObject.SendMessage(methodName);
        public void SendMessage(string methodName, object value) =>
            gameObject.SendMessage(methodName, value);
        public void SendMessage(string methodName, SendMessageOptions options) =>
            gameObject.SendMessage(methodName, options);
        public void SendMessage(string methodName, object value, SendMessageOptions options) =>
            gameObject.SendMessage(methodName, value, options);
        public void BroadcastMessage(string methodName) => gameObject.BroadcastMessage(methodName);
        public void BroadcastMessage(string methodName, object value) =>
            gameObject.BroadcastMessage(methodName, value);
        public void BroadcastMessage(string methodName, SendMessageOptions options) =>
            gameObject.BroadcastMessage(methodName, options);
        public void BroadcastMessage(string methodName, object value, SendMessageOptions options) =>
            gameObject.BroadcastMessage(methodName, value, options);
        public void SendMessageUpwards(string methodName) =>
            gameObject.SendMessageUpwards(methodName);
        public void SendMessageUpwards(string methodName, object value) =>
            gameObject.SendMessageUpwards(methodName, value);
        public void SendMessageUpwards(string methodName, SendMessageOptions options) =>
            gameObject.SendMessageUpwards(methodName, options);
        public void SendMessageUpwards(string methodName, object value, SendMessageOptions options) =>
            gameObject.SendMessageUpwards(methodName, value, options);

        /// <summary>
        /// True si el componente nació por código (AddComponent) y no de
        /// la escena ni de la materialización de un componente nativo.
        /// Instantiate lo usa para clonarlo sobre la entidad duplicada:
        /// el clon nativo solo trae lo de escena, así que un AudioSource
        /// (o cualquier Behaviour no-MonoBehaviour) añadido por código
        /// debe copiarse encima igual que un MonoBehaviour de código, o
        /// Instantiate(componente) devolvería null y el script que lo
        /// usa (p. ej. el pool de audio de un manager) moriría al
        /// primer duplicate.transform.
        /// </summary>
        internal bool AnadidoPorCodigo { get; set; }
        public Transform transform => gameObject.transform;

        /// <summary>Si la entidad tiene la etiqueta indicada, como en Unity.</summary>
        public bool CompareTag(string tag) => gameObject != null && gameObject.CompareTag(tag);
        public ulong EntityId => gameObject.EntityId;

        /// <summary>La escena del componente: la de su GameObject.</summary>
        public SceneManagement.Scene scene =>
            gameObject != null ? gameObject.scene : default;

        public T? GetComponent<T>() => gameObject.GetComponent<T>();

        /// <summary>El primer componente asignable a <paramref name="type"/> (clase o interfaz) de esta entidad.</summary>
        public Component? GetComponent(System.Type type) => gameObject.GetComponent(type);

        public T[] GetComponents<T>() => gameObject.GetComponents<T>();

        /// <summary>Limpia <paramref name="results"/> y la rellena con los T de esta entidad.</summary>
        public void GetComponents<T>(System.Collections.Generic.List<T> results)
            => gameObject.GetComponents<T>(results);

        public Component[] GetComponents(System.Type type) => gameObject.GetComponents(type);

        /// <summary>Limpia <paramref name="results"/> y la rellena con los asignables a <paramref name="type"/> de esta entidad.</summary>
        public void GetComponents(System.Type type, System.Collections.Generic.List<Component> results)
            => gameObject.GetComponents(type, results);

        /// <summary>El primer T de esta entidad o de un descendiente activo (recorrido en profundidad).</summary>
        public T? GetComponentInChildren<T>() => GetComponentInChildren<T>(false);

        /// <summary>El primer T de esta entidad o de un descendiente (recorrido en profundidad).</summary>
        public T? GetComponentInChildren<T>(bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnDescendientes(EntityId, includeInactive, typeof(T), lista);
            return PrimeroDeTipo<T>(lista);
        }

        public Component? GetComponentInChildren(System.Type type) => GetComponentInChildren(type, false);

        public Component? GetComponentInChildren(System.Type type, bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnDescendientes(EntityId, includeInactive, type, lista);
            return lista.Count > 0 ? lista[0] : null;
        }

        public T[] GetComponentsInChildren<T>() => GetComponentsInChildren<T>(false);

        /// <summary>
        /// Todos los T de esta entidad y sus descendientes (por el
        /// puente de jerarquía), en profundidad y orden de escena.
        /// </summary>
        public T[] GetComponentsInChildren<T>(bool includeInactive)
        {
            var resultado = new System.Collections.Generic.List<T>();
            GetComponentsInChildren<T>(includeInactive, resultado);
            return resultado.ToArray();
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena.</summary>
        public void GetComponentsInChildren<T>(bool includeInactive, System.Collections.Generic.List<T> results)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnDescendientes(EntityId, includeInactive, typeof(T), lista);
            FiltrarDeTipo(lista, results);
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena (solo activos).</summary>
        public void GetComponentsInChildren<T>(System.Collections.Generic.List<T> results)
            => GetComponentsInChildren<T>(false, results);

        public Component[] GetComponentsInChildren(System.Type type) => GetComponentsInChildren(type, false);

        public Component[] GetComponentsInChildren(System.Type type, bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnDescendientes(EntityId, includeInactive, type, lista);
            return lista.ToArray();
        }

        /// <summary>El primer T de esta entidad o de un ancestro activo (subiendo por transform.parent).</summary>
        public T? GetComponentInParent<T>() => GetComponentInParent<T>(false);

        /// <summary>El primer T de esta entidad o de un ancestro (subiendo por transform.parent).</summary>
        public T? GetComponentInParent<T>(bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnAncestros(includeInactive, typeof(T), lista);
            return PrimeroDeTipo<T>(lista);
        }

        public Component? GetComponentInParent(System.Type type) => GetComponentInParent(type, false);

        public Component? GetComponentInParent(System.Type type, bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnAncestros(includeInactive, type, lista);
            return lista.Count > 0 ? lista[0] : null;
        }

        public T[] GetComponentsInParent<T>() => GetComponentsInParent<T>(false);

        /// <summary>Todos los T de esta entidad y sus ancestros, desde la propia entidad hacia la raíz.</summary>
        public T[] GetComponentsInParent<T>(bool includeInactive)
        {
            var resultado = new System.Collections.Generic.List<T>();
            GetComponentsInParent<T>(includeInactive, resultado);
            return resultado.ToArray();
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena.</summary>
        public void GetComponentsInParent<T>(bool includeInactive, System.Collections.Generic.List<T> results)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnAncestros(includeInactive, typeof(T), lista);
            FiltrarDeTipo(lista, results);
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena (solo activos).</summary>
        public void GetComponentsInParent<T>(System.Collections.Generic.List<T> results)
            => GetComponentsInParent<T>(false, results);

        public Component[] GetComponentsInParent(System.Type type) => GetComponentsInParent(type, false);

        public Component[] GetComponentsInParent(System.Type type, bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerEnAncestros(includeInactive, type, lista);
            return lista.ToArray();
        }

        /// <summary>El primer elemento de la lista que es T, o default si no hay.</summary>
        private static T? PrimeroDeTipo<T>(System.Collections.Generic.List<Component> origen)
        {
            foreach (var c in origen)
            {
                if (c is T match) return match;
            }
            return default;
        }

        /// <summary>Limpia el destino y copia en él los elementos del origen que son T, en orden.</summary>
        private static void FiltrarDeTipo<T>(
            System.Collections.Generic.List<Component> origen, System.Collections.Generic.List<T> destino)
        {
            destino.Clear();
            foreach (var c in origen)
            {
                if (c is T match) destino.Add(match);
            }
        }

        /// <summary>
        /// Recoge los componentes asignables a <paramref name="type"/> de esta
        /// entidad y de cada ancestro, subiendo por transform.parent.
        /// </summary>
        private void RecogerEnAncestros(
            bool includeInactive, System.Type type, System.Collections.Generic.List<Component> lista)
        {
            Transform? actual = transform;
            // Guarda anti-ciclo: una jerarquía con un ciclo de padres
            // (reparentado inválido) no debe colgar el frame.
            var visitados =
                new System.Collections.Generic.HashSet<Transform>();
            while (actual != null && visitados.Add(actual))
            {
                var go = actual.gameObject;
                if (includeInactive || go.activeInHierarchy)
                    lista.AddRange(go.GetComponents(type));
                actual = actual.parent;
            }
        }

        private static void RecogerEnDescendientes(
            ulong entityId, bool includeInactive, System.Type type,
            System.Collections.Generic.List<Component> lista,
            System.Collections.Generic.HashSet<ulong>? visitados = null)
        {
            visitados ??= new System.Collections.Generic.HashSet<ulong>();
            if (!visitados.Add(entityId))
                return;
            var go = GameObject.GetOrCreateConNombreReal(entityId);
            // Como Unity (GetComponentInChildren): el objeto sobre
            // el que se llama siempre se busca, aunque este
            // inactivo; en los hijos manda activeSelf en la cadena
            // desde la raiz buscada, no activeInHierarchy global
            // (un padre que se desactiva en Awake sigue viendo a
            // sus hijos activos).
            bool esRaiz = visitados.Count == 1;
            if (includeInactive || esRaiz || go.activeSelf)
                lista.AddRange(go.GetComponents(type));
            if (!includeInactive && !esRaiz && !go.activeSelf)
                return;
            int n = RuntimeBridge.GetChildCount(entityId);
            for (int i = 0; i < n; i++)
            {
                ulong hijo = RuntimeBridge.GetChild(entityId, i);
                if (hijo != 0)
                    RecogerEnDescendientes(hijo, includeInactive, type, lista, visitados);
            }
        }
/// <summary>Intenta obtener un componente del GameObject de este componente; false si no existe.</summary>
    public bool TryGetComponent<T>(out T component)
    {
        // Un componente suelto (sin GameObject asociado) no puede resolver búsquedas.
        GameObject? go = gameObject;
        if (go is null)
        {
            component = default!;
            return false;
        }

        return go.TryGetComponent(out component);
    }

    /// <summary>Intenta obtener un componente por Type en el GameObject de este componente.</summary>
    public bool TryGetComponent(System.Type type, out Component component)
    {
        GameObject? go = gameObject;
        if (go is null)
        {
            component = null!;
            return false;
        }

        return go.TryGetComponent(type, out component);
    }
    }

    public class Behaviour : Component
    {
        private bool _enabled = true;

        public bool enabled
        {
            get => _enabled;
            set
            {
                if (_enabled == value)
                    return;
                _enabled = value;
                OnEnabledChanged(value);
            }
        }

        /// <summary>
        /// True si el componente está habilitado y su <see cref="GameObject"/> está
        /// activo en la jerarquía, con la misma semántica que en Unity.
        /// </summary>
        public bool isActiveAndEnabled => enabled && gameObject != null && gameObject.activeInHierarchy;

        /// <summary>Aviso de cambio efectivo de <see cref="enabled"/> (MonoBehaviour lo reenvía a su huésped, D13).</summary>
        internal virtual void OnEnabledChanged(bool value) { }
    }

    public class Transform : Component, System.Collections.IEnumerable
    {
        /// <summary>Enumerar un Transform recorre sus hijos directos,
        /// como en Unity (foreach (Transform hijo in transform)).</summary>
        public System.Collections.IEnumerator GetEnumerator()
        {
            int n = childCount;
            for (int i = 0; i < n; i++)
                yield return GetChild(i);
        }

        // Durante el tick (bloque «FFI por lotes») estas tres
        // propiedades trabajan sobre la caché del frame: leer y
        // escribir no cruza la frontera. Fuera del tick, o si la
        // entidad no está en la caché (p. ej. creada a mitad de
        // frame), se usa la ruta FFI clásica por entidad, con los
        // mismos valores de reserva de siempre.
        //
        // Espacios (F-Dungeon): la escena guarda el transform LOCAL
        // y compone el de mundo por la cadena de padres. `position` y
        // `rotation` son de MUNDO, como en Unity: sin padre coinciden
        // con el local (la ruta de siempre, con caché); con padre se
        // resuelven por el puente de jerarquía. `localPosition`,
        // `localRotation` y `localScale` son siempre el local.
        private bool TienePadre => RuntimeBridge.GetParent(EntityId) != 0;

        // Almacén local de los objetos SIN entidad nativa (EntityId
        // 0: creados por código con `new GameObject`). Sin él, toda
        // escritura de position/rotation/scale se perdía en silencio
        // y toda lectura devolvía el valor por defecto — lo cazó el
        // físico de LookAt: el giro no se aplicaba nunca.
        private TransformData _localSinEntidad = TransformData.Default;
        private bool SinEntidad => EntityId == 0;

        // Jerarquía local de los objetos sin entidad nativa (PS-6):
        // sin ella, SetParent era un no-op silencioso y `parent`
        // devolvía null, así que cualquier sistema que registra hijos
        // por jerarquía (p. ej. el contenedor de guardado de NeoFPS)
        // rechazaba sus propios hijos. Con entidad manda el puente;
        // sin entidad, esta cadena local es la jerarquía de verdad.
        private Transform? _padreLocal;
        private readonly List<Transform> _hijosLocales = new List<Transform>();

        public Vector3 position
        {
            get
            {
                if (SinEntidad) return _localSinEntidad.Position;
                if (TienePadre)
                {
                    if (RuntimeBridge.GetWorldTransform(EntityId, out TransformData w) == 0)
                        return w.Position;
                    return Vector3.zero;
                }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                    return tc.Position;
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                    return t.Position;
                return Vector3.zero;
            }
            set
            {
                if (SinEntidad) { _localSinEntidad.Position = value; return; }
                if (TienePadre)
                {
                    if (RuntimeBridge.GetWorldTransform(EntityId, out TransformData w) == 0)
                    {
                        w.Position = value;
                        RuntimeBridge.SetWorldTransform(EntityId, ref w);
                    }
                    return;
                }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                {
                    tc.Position = value;
                    TransformCache.Write(EntityId, tc);
                    return;
                }
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                {
                    t.Position = value;
                    RuntimeBridge.SetTransform(EntityId, ref t);
                }
            }
        }

        public Quaternion rotation
        {
            get
            {
                if (SinEntidad) return _localSinEntidad.Rotation;
                if (TienePadre)
                {
                    if (RuntimeBridge.GetWorldTransform(EntityId, out TransformData w) == 0)
                        return w.Rotation;
                    return Quaternion.identity;
                }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                    return tc.Rotation;
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                    return t.Rotation;
                return Quaternion.identity;
            }
            set
            {
                if (SinEntidad) { _localSinEntidad.Rotation = value; return; }
                if (TienePadre)
                {
                    if (RuntimeBridge.GetWorldTransform(EntityId, out TransformData w) == 0)
                    {
                        w.Rotation = value;
                        RuntimeBridge.SetWorldTransform(EntityId, ref w);
                    }
                    return;
                }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                {
                    tc.Rotation = value;
                    TransformCache.Write(EntityId, tc);
                    return;
                }
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                {
                    t.Rotation = value;
                    RuntimeBridge.SetTransform(EntityId, ref t);
                }
            }
        }

        public Vector3 localPosition
        {
            get
            {
                if (SinEntidad) return _localSinEntidad.Position;
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                    return tc.Position;
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                    return t.Position;
                return Vector3.zero;
            }
            set
            {
                if (SinEntidad) { _localSinEntidad.Position = value; return; }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                {
                    tc.Position = value;
                    TransformCache.Write(EntityId, tc);
                    return;
                }
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                {
                    t.Position = value;
                    RuntimeBridge.SetTransform(EntityId, ref t);
                }
            }
        }

        public Quaternion localRotation
        {
            get
            {
                if (SinEntidad) return _localSinEntidad.Rotation;
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                    return tc.Rotation;
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                    return t.Rotation;
                return Quaternion.identity;
            }
            set
            {
                if (SinEntidad) { _localSinEntidad.Rotation = value; return; }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                {
                    tc.Rotation = value;
                    TransformCache.Write(EntityId, tc);
                    return;
                }
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                {
                    t.Rotation = value;
                    RuntimeBridge.SetTransform(EntityId, ref t);
                }
            }
        }

        public Vector3 localScale
        {
            get
            {
                if (SinEntidad) return _localSinEntidad.Scale;
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                    return tc.Scale;
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                    return t.Scale;
                return Vector3.one;
            }
            set
            {
                if (SinEntidad) { _localSinEntidad.Scale = value; return; }
                if (TransformCache.TryRead(EntityId, out TransformData tc))
                {
                    tc.Scale = value;
                    TransformCache.Write(EntityId, tc);
                    return;
                }
                if (RuntimeBridge.GetTransform(EntityId, out TransformData t) == 0)
                {
                    t.Scale = value;
                    RuntimeBridge.SetTransform(EntityId, ref t);
                }
            }
        }

        public Vector3 forward => rotation * Vector3.forward;
        public Vector3 up => rotation * Vector3.up;
        public Vector3 right => rotation * Vector3.right;

        /// <summary>Escala compuesta en mundo (la del padre incluida).</summary>
        public Vector3 lossyScale
        {
            get
            {
                if (TienePadre && RuntimeBridge.GetWorldTransform(EntityId, out TransformData w) == 0)
                    return w.Scale;
                return localScale;
            }
        }

        public Vector3 eulerAngles
        {
            get => rotation.eulerAngles;
            set => rotation = Quaternion.Euler(value.x, value.y, value.z);
        }

        /// <summary>Matriz local→mundo (posición, rotación y escala
        /// compuestas), como en Unity.</summary>
        public Matrix4x4 localToWorldMatrix => Matrix4x4.TRS(position, rotation, lossyScale);

        /// <summary>Matriz mundo→local, inversa de la anterior.</summary>
        public Matrix4x4 worldToLocalMatrix => localToWorldMatrix.inverse;

        /// <summary>Fija posición y rotación de mundo de una vez.</summary>
        public void SetPositionAndRotation(Vector3 newPosition, Quaternion newRotation)
        {
            position = newPosition;
            rotation = newRotation;
        }

        /// <summary>Fija posición y rotación locales de una vez.</summary>
        /// <summary>Gira alrededor de un punto y eje, como en Unity.</summary>
        public void RotateAround(Vector3 point, Vector3 axis, float angle)
        {
            Quaternion q = Quaternion.AngleAxis(angle, axis);
            position = point + q * (position - point);
            rotation = q * rotation;
        }

        public void SetLocalPositionAndRotation(Vector3 newLocalPosition, Quaternion newLocalRotation)
        {
            localPosition = newLocalPosition;
            localRotation = newLocalRotation;
        }

        public Vector3 localEulerAngles
        {
            get => localRotation.eulerAngles;
            set => localRotation = Quaternion.Euler(value.x, value.y, value.z);
        }

        // --- Jerarquía (F-Dungeon) ---

        public Transform? parent
        {
            get
            {
                // Un emparentado local (padre sin entidad) manda
                // aunque el hijo sí tenga entidad: antes el getter
                // leía solo el puente nativo y el hijo aparecía en
                // los hijos del contenedor pero su `parent` era otro
                // (o null), así que un Initialise recursivo que baja
                // por hijos y sube por padres no encontraba a su
                // contenedor y reentraba.
                if (_padreLocal is not null) return _padreLocal;
                if (SinEntidad) return null;
                ulong pid = RuntimeBridge.GetParent(EntityId);
                return pid == 0 ? null : GameObject.GetOrCreateConNombreReal(pid).transform;
            }
            set => SetParent(value, true);
        }

        public void SetParent(Transform? newParent) => SetParent(newParent, true);

        public void SetParent(Transform? newParent, bool worldPositionStays)
        {
            // Unity rechaza emparentar a uno mismo o a un
            // descendiente: crearía un ciclo y todo recorrido
            // recursivo de jerarquía (hijos/padres) no terminaría.
            // La vía nativa ya lo rechazaba en Rust (reparent); la
            // cadena local no comprobaba nada.
            if (newParent is not null && newParent.IsChildOf(this))
            {
                Debug.LogError(
                    $"[SetParent] '{gameObject.name}' no puede ser hijo de " +
                    $"'{newParent.gameObject.name}': es él mismo o un descendiente (ciclo).");
                return;
            }
            if (SinEntidad || (newParent is not null && newParent.SinEntidad))
            {
                // Cadena local: desenganchar del padre anterior y
                // enganchar al nuevo. Con worldPositionStays se
                // conserva la posición de mundo aproximada (sin
                // rotación/escala del padre: el almacén local no
                // compone mundo; declarado).
                Vector3 mundoAntes = position;
                // Hijo con entidad bajo padre local: soltar el padre
                // nativo para que una sola jerarquía lo reclame.
                if (!SinEntidad && RuntimeBridge.GetParent(EntityId) != 0)
                    RuntimeBridge.SetParent(EntityId, 0);
                _padreLocal?._hijosLocales.Remove(this);
                _padreLocal = newParent;
                if (newParent is not null && !newParent._hijosLocales.Contains(this))
                    newParent._hijosLocales.Add(this);
                if (worldPositionStays && newParent is not null)
                    localPosition = mundoAntes - newParent.position;
                return;
            }
            ulong pid = newParent?.EntityId ?? 0;
            if (!worldPositionStays)
            {
                RuntimeBridge.SetParent(EntityId, pid);
                // La jerarquía nativa manda ahora: fuera el enlace
                // local anterior o `parent` seguiría devolviéndolo.
                _padreLocal?._hijosLocales.Remove(this);
                _padreLocal = null;
                return;
            }
            // Conservar el mundo: capturar el mundo por el puente,
            // reparentar y escribir el LOCAL equivalente por la
            // caché (el camino de escritura de la casa: lo nativo
            // directo quedaría pisado por el flush de fin de frame
            // y el mundo leído en el mismo frame saldría mezclado —
            // medido en el físico de F-Dungeon).
            Vector3 wPos = position;
            Quaternion wRot = rotation;
            Vector3 wScale = lossyScale;
            if (RuntimeBridge.SetParent(EntityId, pid) != 0)
                return;
            _padreLocal?._hijosLocales.Remove(this);
            _padreLocal = null;
            if (newParent is null)
            {
                localPosition = wPos;
                localRotation = wRot;
                localScale = wScale;
                return;
            }
            if (RuntimeBridge.GetWorldTransform(newParent.EntityId, out TransformData pw) != 0)
            {
                localPosition = wPos;
                localRotation = wRot;
                localScale = wScale;
                return;
            }
            Quaternion inv = Quaternion.Inverse(pw.Rotation);
            Vector3 resta = wPos - pw.Position;
            Vector3 girada = inv * resta;
            // Ojo: TransformData es el struct de Interop y su
            // Vector3 es System.Numerics (X/Y/Z en mayúscula).
            localPosition = new Vector3(
                pw.Scale.X != 0f ? girada.x / pw.Scale.X : girada.x,
                pw.Scale.Y != 0f ? girada.y / pw.Scale.Y : girada.y,
                pw.Scale.Z != 0f ? girada.z / pw.Scale.Z : girada.z);
            localRotation = inv * wRot;
            localScale = new Vector3(
                pw.Scale.X != 0f ? wScale.x / pw.Scale.X : wScale.x,
                pw.Scale.Y != 0f ? wScale.y / pw.Scale.Y : wScale.y,
                pw.Scale.Z != 0f ? wScale.z / pw.Scale.Z : wScale.z);
        }

        public void Translate(Vector3 translation)
        {
            position += translation;
        }

        public void Rotate(Vector3 eulers)
        {
            // Rotación en espacio propio sobre el transform LOCAL
            // (para una raíz coincide con lo de siempre).
            localRotation = localRotation * Quaternion.Euler(eulers.x, eulers.y, eulers.z);
        }

        public void Rotate(float xAngle, float yAngle, float zAngle)
            => Rotate(new Vector3(xAngle, yAngle, zAngle));

        public void Rotate(Vector3 eulers, Space relativeTo)
        {
            if (relativeTo == Space.Self)
            {
                Rotate(eulers);
                return;
            }
            // En mundo: la rotación de mundo se premultiplica y el
            // local se recompone a través del rotation setter.
            rotation = Quaternion.Euler(eulers.x, eulers.y, eulers.z) * rotation;
        }

        public void Rotate(float xAngle, float yAngle, float zAngle, Space relativeTo)
            => Rotate(new Vector3(xAngle, yAngle, zAngle), relativeTo);

        // --- LookAt (paquete LookAt/Camera.main): no existía y un
        // script estilo Unity que lo llamaba ni compilaba. Semántica
        // de Unity: el eje +Z del objeto apunta al objetivo, con el
        // «arriba» del mundo indicado; si el objetivo coincide con la
        // posición, la rotación no se toca.

        public void LookAt(Transform? target)
        {
            if (target is null) return;
            LookAt(target.position, Vector3.up);
        }

        public void LookAt(Transform? target, Vector3 worldUp)
        {
            if (target is null) return;
            LookAt(target.position, worldUp);
        }

        public void LookAt(Vector3 worldPoint)
            => LookAt(worldPoint, Vector3.up);

        public void LookAt(Vector3 worldPoint, Vector3 worldUp)
        {
            Vector3 direccion = worldPoint - position;
            if (direccion.sqrMagnitude < 1e-10f)
                return;
            rotation = Quaternion.LookRotation(direccion, worldUp);
        }

        // --- Hijos (F-Dungeon): lectura por el puente de jerarquía ---

        // Hijos nativos + hijos locales (sin entidad) sin duplicar:
        // un contenedor con entidad puede recibir hijos locales y
        // viceversa; childCount/GetChild deben contar la misma
        // jerarquía que `parent` devuelve, o un recorrido recursivo
        // ve hijos que no lo reconocen como padre (y al revés).
        private System.Collections.Generic.List<Transform> HijosFusionados()
        {
            var hijos = new System.Collections.Generic.List<Transform>();
            if (!SinEntidad)
            {
                int n = RuntimeBridge.GetChildCount(EntityId);
                for (int i = 0; i < n; i++)
                {
                    ulong id = RuntimeBridge.GetChild(EntityId, i);
                    if (id != 0)
                        hijos.Add(GameObject.GetOrCreateConNombreReal(id).transform);
                }
            }
            foreach (Transform local in _hijosLocales)
            {
                bool yaEsta = false;
                foreach (Transform hijo in hijos)
                {
                    if (ReferenceEquals(hijo, local)
                        || (local.EntityId != 0 && hijo.EntityId == local.EntityId))
                    {
                        yaEsta = true;
                        break;
                    }
                }
                if (!yaEsta)
                    hijos.Add(local);
            }
            return hijos;
        }

        public int childCount => _hijosLocales.Count == 0 && !SinEntidad
            ? RuntimeBridge.GetChildCount(EntityId)
            : HijosFusionados().Count;

        public Transform? GetChild(int index)
        {
            if (_hijosLocales.Count == 0 && !SinEntidad)
            {
                ulong id = RuntimeBridge.GetChild(EntityId, index);
                return id == 0 ? null : GameObject.GetOrCreateConNombreReal(id).transform;
            }
            var hijos = HijosFusionados();
            return index >= 0 && index < hijos.Count ? hijos[index] : null;
        }

        /// <summary>
        /// Busca un descendiente por nombre; admite rutas con '/'
        /// ("a/b") como Unity. Null si no está.
        /// </summary>
        public Transform? Find(string path)
        {
            if (string.IsNullOrEmpty(path)) return null;
            Transform actual = this;
            foreach (string tramo in path.Split('/'))
            {
                if (tramo.Length == 0) continue;
                Transform? siguiente = null;
                int n = actual.childCount;
                for (int i = 0; i < n; i++)
                {
                    Transform? hijo = actual.GetChild(i);
                    // El nombre vive en el GameObject: el `name` del
                    // propio Transform es el del componente y no
                    // coincide (medido en el físico de F-Dungeon).
                    if (hijo is not null && hijo.gameObject.name == tramo)
                    {
                        siguiente = hijo;
                        break;
                    }
                }
                if (siguiente is null) return null;
                actual = siguiente;
            }
            return actual;
        }

        /// <summary>Transforma un punto de local a mundo.</summary>
        public Vector3 TransformPoint(Vector3 point)
        {
            Vector3 escala = lossyScale;
            return position + rotation * new Vector3(
                point.x * escala.x, point.y * escala.y, point.z * escala.z);
        }

        /// <summary>Transforma un punto de mundo a local.</summary>
        public Vector3 InverseTransformPoint(Vector3 point)
        {
            Vector3 escala = lossyScale;
            Vector3 sinRotar = Quaternion.Inverse(rotation) * (point - position);
            return new Vector3(
                escala.x != 0f ? sinRotar.x / escala.x : 0f,
                escala.y != 0f ? sinRotar.y / escala.y : 0f,
                escala.z != 0f ? sinRotar.z / escala.z : 0f);
        }

/// <summary>Ancestro raíz de este transform; si no tiene padre, devuelve este mismo transform.</summary>
    public Transform root
    {
        get
        {
            // Guarda anti-ciclo: una jerarquía corrupta no cuelga.
            Transform actual = this;
            var visitados = new System.Collections.Generic.HashSet<Transform>();
            Transform? p = actual.parent;
            while (p != null && visitados.Add(p))
            {
                actual = p;
                p = p.parent;
            }
            return actual;
        }
    }

    /// <summary>True si <paramref name="parent"/> es ancestro de este transform (o el propio transform).</summary>
    public bool IsChildOf(Transform? parent)
    {
        if (parent is null) return false;

        Transform? actual = this;
        var visitados = new System.Collections.Generic.HashSet<Transform>();
        while (actual != null && visitados.Add(actual))
        {
            if (ReferenceEquals(actual, parent)) return true;
            // Los wrappers pueden ser instancias distintas para la misma entidad nativa.
            if (actual.EntityId != 0 && actual.EntityId == parent.EntityId) return true;
            actual = actual.parent;
        }
        return false;
    }

    /// <summary>
    /// Índice entre hermanos. Sin padre devuelve 0 (divergencia declarada: Unity devolvería el índice
    /// entre los objetos raíz de la escena, aquí no hay lista de raíces que consultar).
    /// </summary>
    public int GetSiblingIndex()
    {
        if (SinEntidad)
        {
            // Cadena local: se busca directamente en la lista privada del padre.
            Transform? padreLocal = _padreLocal;
            if (padreLocal is null) return 0;

            List<Transform> hermanos = padreLocal._hijosLocales;
            for (int i = 0; i < hermanos.Count; i++)
            {
                if (ReferenceEquals(hermanos[i], this)) return i;
            }
            return 0;
        }

        // Con entidad manda el puente: se recorre la jerarquía nativa vía parent.GetChild.
        Transform? padre = parent;
        if (padre is null) return 0;

        int cuenta = padre.childCount;
        for (int i = 0; i < cuenta; i++)
        {
            Transform? hermano = padre.GetChild(i);
            if (hermano is null) continue;
            if (ReferenceEquals(hermano, this)) return i;
            if (hermano.EntityId != 0 && hermano.EntityId == EntityId) return i;
        }
        return 0;
    }

    /// <summary>Reordena este transform entre sus hermanos.</summary>
    public void SetSiblingIndex(int index)
    {
        if (!SinEntidad)
        {
            // El nativo acota el índice al rango válido.
            RuntimeBridge.SetSiblingIndex(EntityId, index);
            return;
        }

        // Sin entidad solo existe la lista local; sin padre no hay nada que reordenar.
        Transform? padreLocal = _padreLocal;
        if (padreLocal is null) return;

        List<Transform> hermanos = padreLocal._hijosLocales;
        int actual = hermanos.IndexOf(this);
        if (actual < 0) return;

        int destino = System.Math.Clamp(index, 0, hermanos.Count - 1);
        if (destino == actual) return;

        hermanos.RemoveAt(actual);
        hermanos.Insert(destino, this);
    }

    /// <summary>Mueve este transform a la primera posición entre sus hermanos.</summary>
    public void SetAsFirstSibling()
    {
        SetSiblingIndex(0);
    }

    /// <summary>Mueve este transform a la última posición entre sus hermanos.</summary>
    public void SetAsLastSibling()
    {
        Transform? padre = parent;
        // Sin padre se usa int.MaxValue; el puente nativo o la lista local lo acotan.
        SetSiblingIndex(padre is null ? int.MaxValue : padre.childCount - 1);
    }

    /// <summary>Transforma una dirección al espacio de mundo aplicando solo la rotación (sin escala).</summary>
    public Vector3 TransformDirection(Vector3 direction)
    {
        return rotation * direction;
    }

    /// <summary>Transforma una dirección al espacio local aplicando solo la rotación inversa.</summary>
    public Vector3 InverseTransformDirection(Vector3 direction)
    {
        return Quaternion.Inverse(rotation) * direction;
    }

    /// <summary>Transforma un vector al espacio local deshaciendo rotación y escala (protege escalas nulas).</summary>
    public Vector3 InverseTransformVector(Vector3 vector)
    {
        Vector3 v = Quaternion.Inverse(rotation) * vector;
        Vector3 s = lossyScale;

        // Mismo criterio de protección que InverseTransformPoint: componente de escala nula -> 0.
        v.x = System.Math.Abs(s.x) > 1e-6f ? v.x / s.x : 0f;
        v.y = System.Math.Abs(s.y) > 1e-6f ? v.y / s.y : 0f;
        v.z = System.Math.Abs(s.z) > 1e-6f ? v.z / s.z : 0f;
        return v;
    }

    /// <summary>Transforma un vector al espacio de mundo aplicando escala y rotación, sin traslación.</summary>
    public Vector3 TransformVector(Vector3 vector)
    {
        Vector3 s = lossyScale;
        Vector3 escalado = new Vector3(vector.x * s.x, vector.y * s.y, vector.z * s.z);
        return rotation * escalado;
    }
    }

    public enum SendMessageOptions
    {
        RequireReceiver,
        DontRequireReceiver
    }

    public class GameObject : Object
    {
        public ulong EntityId { get; internal set; }
        /// <summary>El propio objeto, como en Unity.</summary>
        public GameObject gameObject => this;
        /// <summary>Marca estática (dato; el horneado la consume).</summary>
        public bool isStatic { get; set; }

        public void SendMessage(string methodName) =>
            EnviarMensaje(methodName, null, SendMessageOptions.RequireReceiver, 0);
        public void SendMessage(string methodName, object value) =>
            EnviarMensaje(methodName, value, SendMessageOptions.RequireReceiver, 0);
        public void SendMessage(string methodName, SendMessageOptions options) =>
            EnviarMensaje(methodName, null, options, 0);
        public void SendMessage(string methodName, object value, SendMessageOptions options) =>
            EnviarMensaje(methodName, value, options, 0);
        public void BroadcastMessage(string methodName) =>
            EnviarMensaje(methodName, null, SendMessageOptions.RequireReceiver, 1);
        public void BroadcastMessage(string methodName, object value) =>
            EnviarMensaje(methodName, value, SendMessageOptions.RequireReceiver, 1);
        public void BroadcastMessage(string methodName, SendMessageOptions options) =>
            EnviarMensaje(methodName, null, options, 1);
        public void BroadcastMessage(string methodName, object value, SendMessageOptions options) =>
            EnviarMensaje(methodName, value, options, 1);
        public void SendMessageUpwards(string methodName) =>
            EnviarMensaje(methodName, null, SendMessageOptions.RequireReceiver, 2);
        public void SendMessageUpwards(string methodName, object value) =>
            EnviarMensaje(methodName, value, SendMessageOptions.RequireReceiver, 2);
        public void SendMessageUpwards(string methodName, SendMessageOptions options) =>
            EnviarMensaje(methodName, null, options, 2);
        public void SendMessageUpwards(string methodName, object value, SendMessageOptions options) =>
            EnviarMensaje(methodName, value, options, 2);

        // alcance: 0 propio, 1 propio+hijos, 2 propio+padres (Unity).
        private void EnviarMensaje(string methodName, object? value,
            SendMessageOptions options, int alcance)
        {
            var destinos = new System.Collections.Generic.List<GameObject>();
            if (alcance == 2)
            {
                for (GameObject? actual = this; actual is not null;
                     actual = actual.transform.parent?.gameObject)
                    destinos.Add(actual);
            }
            else
            {
                RecogerDestino(this, alcance == 1, destinos);
            }
            int recibidos = 0;
            foreach (var go in destinos)
            {
                foreach (var comp in new System.Collections.Generic.List<Component>(go._components))
                {
                    if (comp is not MonoBehaviour)
                        continue;
                    var tipo = comp.GetType();
                    System.Reflection.MethodInfo? metodo = null;
                    foreach (var m in tipo.GetMethods(
                        System.Reflection.BindingFlags.Instance |
                        System.Reflection.BindingFlags.Public |
                        System.Reflection.BindingFlags.NonPublic))
                    {
                        if (m.Name != methodName)
                            continue;
                        var pars = m.GetParameters();
                        if (value is null && pars.Length == 0)
                        { metodo = m; break; }
                        if (value is not null && pars.Length == 1 &&
                            pars[0].ParameterType.IsInstanceOfType(value))
                        { metodo = m; break; }
                        if (value is not null && pars.Length == 0 && metodo is null)
                            metodo = m;
                    }
                    if (metodo is null)
                        continue;
                    recibidos++;
                    try
                    {
                        metodo.Invoke(comp,
                            metodo.GetParameters().Length == 0
                                ? null : new object?[] { value });
                    }
                    catch (System.Exception ex)
                    {
                        var real = ex is System.Reflection.TargetInvocationException
                            { InnerException: { } inner } ? inner : ex;
                        Debug.LogError(
                            $"Error en {methodName} de '{tipo.Name}': {real.Message}");
                    }
                }
            }
            if (recibidos == 0 && options == SendMessageOptions.RequireReceiver)
                Debug.LogError(
                    $"SendMessage {methodName} has no receiver!");
        }

        private static void RecogerDestino(GameObject go, bool conHijos,
            System.Collections.Generic.List<GameObject> destino)
        {
            destino.Add(go);
            if (!conHijos)
                return;
            for (int i = 0; i < go.transform.childCount; i++)
            {
                var hijo = go.transform.GetChild(i);
                if (hijo is not null)
                    RecogerDestino(hijo.gameObject, true, destino);
            }
        }
        public Transform transform { get; }
        public string tag { get; set; } = "Untagged";

private int _layer;

    /// <summary>
    /// Capa del GameObject (0-31). La escena guarda la capa como
    /// nombre ("Default", "UI", ...); el índice se resuelve con la
    /// tabla de LayerMask y un índice sin nombre viaja como su
    /// número en texto para que el round-trip lo preserve. Con
    /// entidad, el valor del puente manda y refresca el respaldo.
    /// Unity lanza excepción fuera de rango; aquí se acota a 0-31.
    /// </summary>
    public int layer
    {
        get
        {
            if (EntityId != 0)
            {
                string? nombre = RuntimeBridge.GetEntityLayer(EntityId);
                if (nombre is not null)
                {
                    _layer = IndiceDeNombreCapa(nombre);
                    return _layer;
                }
            }
            return _layer;
        }
        set
        {
            int acotada = value < 0 ? 0 : (value > 31 ? 31 : value);
            _layer = acotada;
            if (EntityId != 0)
            {
                string nombre = LayerMask.LayerToName(acotada);
                RuntimeBridge.SetEntityLayer(
                    EntityId,
                    nombre.Length > 0 ? nombre : acotada.ToString());
            }
        }
    }

    private static int IndiceDeNombreCapa(string nombre)
    {
        if (int.TryParse(nombre, out int numerica) && numerica >= 0 && numerica <= 31)
        {
            return numerica;
        }
        // El importador puede guardar "Layer 11" cuando el proyecto
        // no nombra la capa: el indice viaja en el propio nombre.
        if (nombre.StartsWith("Layer ", System.StringComparison.Ordinal)
            && int.TryParse(nombre.Substring(6), out int conPrefijo)
            && conPrefijo >= 0 && conPrefijo <= 31)
            return conPrefijo;
        int indice = LayerMask.NameToLayer(nombre);
        return indice >= 0 ? indice : 0;
    }

    /// <summary>Refresca el respaldo local de la capa leyéndola de la escena nativa.</summary>
    internal void SincronizarLayerDesdeEscena()
    {
        if (EntityId == 0) return;

        string? nombre = RuntimeBridge.GetEntityLayer(EntityId);
        if (nombre is not null)
        {
            _layer = IndiceDeNombreCapa(nombre);
        }
    }

    /// <summary>Compara la etiqueta del GameObject de forma ordinal. Null devuelve false.</summary>
    public bool CompareTag(string tag)
    {
        if (tag is null) return false;
        return string.Equals(this.tag, tag, System.StringComparison.Ordinal);
    }

    /// <summary>Intenta obtener un componente del tipo indicado; si no existe, devuelve false y null.</summary>
    public bool TryGetComponent<T>(out T component)
    {
        Component? encontrado = GetComponent(typeof(T));
        if (encontrado is T resultado)
        {
            component = resultado;
            return true;
        }

        component = default!;
        return false;
    }

    /// <summary>Intenta obtener un componente por Type; si no existe, devuelve false y null.</summary>
    public bool TryGetComponent(System.Type type, out Component component)
    {
        if (type is null)
        {
            component = null!;
            return false;
        }

        Component? encontrado = GetComponent(type);
        if (encontrado != null)
        {
            component = encontrado;
            return true;
        }

        component = null!;
        return false;
    }
        public bool activeSelf { get; private set; } = true;

        /// <summary>
        /// Sincroniza activeSelf desde el dato autorado sin notificar
        /// (.153): un ancestro inactivo sin script nunca recibía
        /// sobre, su wrapper nacía activo y los hijos despertaban
        /// en el primer BeginFrame bajo una raíz oculta.
        /// </summary>
        internal void SincronizarActivoDesdeEscena(bool activo) => activeSelf = activo;

        /// <summary>La escena del objeto: la activa (el motor ejecuta una).</summary>
        public SceneManagement.Scene scene => SceneManagement.SceneManager.GetActiveScene();

        /// <summary>
        /// Como Unity: activo solo si el objeto y todos sus ancestros
        /// están activos. Sin esto, un hijo de una raíz inactiva
        /// despertaba (Awake) antes de la activación y sus
        /// GetComponentInParent no encontraban los componentes de la
        /// raíz, que para la búsqueda seguía inactiva.
        /// </summary>
        public bool activeInHierarchy
        {
            get
            {
                GameObject? actual = this;
                for (int i = 0; actual is not null && i < 256; i++)
                {
                    if (!actual.activeSelf)
                        return false;
                    actual = actual.transform.parent?.gameObject;
                }
                return true;
            }
        }

        private readonly List<Component> _components = new();

        /// <summary>
        /// Lista viva de componentes (incluye el Transform) para el
        /// despacho de ciclo de vida y el clonado; quien la recorra
        /// llamando a código de usuario debe sacar foto antes.
        /// </summary>
        internal System.Collections.Generic.IReadOnlyList<Component> ComponentesInternos => _components;
        private static readonly Dictionary<ulong, GameObject> _entityMap = new();

        // --- Búsqueda de GameObjects (C2) ---
        // Solo se consideran wrappers ACTIVOS (activeInHierarchy), como en Unity.
        // Comparación de name y tag exacta (ordinal). Find no interpreta rutas con '/'.
        // Para que el resultado sea determinista ante un Dictionary sin orden
        // garantizado, se elige o se ordena por EntityId ascendente.
        // Nunca lanza: name o tag nulos dan null o un array vacío.

        // Activo para búsqueda sin materializar ancestros: en
        // teardown, activeInHierarchy crearía wrappers de padres
        // (transform.parent -> GetOrCreateConNombreReal) en mitad
        // de la destrucción. La cadena se recorre solo por wrappers
        // existentes; un ancestro sin wrapper corta la cadena y se
        // trata como activo (declarado: en teardown no se crea nada
        // para comprobarlo).
        private static bool ActivoParaBusqueda(GameObject go)
        {
            if (go.Destruido || !go.activeSelf) return false;
            if (!RuntimeBridge.EnTeardown) return go.activeInHierarchy;
            ulong pid = go.EntityId == 0 ? 0 : RuntimeBridge.GetParent(go.EntityId);
            for (int profundidad = 0; pid != 0 && profundidad < 256; profundidad++)
            {
                GameObject? padre = WrapperDeEntidad(pid);
                if (padre is null) return true;
                if (padre.Destruido || !padre.activeSelf) return false;
                pid = padre.EntityId == 0 ? 0 : RuntimeBridge.GetParent(padre.EntityId);
            }
            return true;
        }

        private static GameObject? PrimeroActivo(System.Func<GameObject, bool> criterio)
        {
            // Sin copiar _entityMap entero: se recorre directo
            // recogiendo solo candidatos por campos planos
            // (name/tag/activeSelf, que no mutan el mapa) y la
            // comprobación activeInHierarchy —que sí puede
            // materializar ancestros y registrarlos— se hace
            // después, sobre los candidatos en orden de EntityId.
            var candidatos = new System.Collections.Generic.List<(ulong id, GameObject go)>();
            foreach (var par in _entityMap)
            {
                var go = par.Value;
                if (go is null || go.Destruido || !go.activeSelf) continue;
                if (!criterio(go)) continue;
                candidatos.Add((par.Key, go));
            }
            candidatos.Sort((a, b) => a.id.CompareTo(b.id));
            foreach (var candidato in candidatos)
            {
                if (ActivoParaBusqueda(candidato.go))
                    return candidato.go;
            }
            return null;
        }

        public static GameObject? Find(string name)
        {
            if (name is null) return null;
            var envuelto = PrimeroActivo(go => string.Equals(go.name, name, System.StringComparison.Ordinal));
            if (envuelto is not null) return envuelto;
            // En teardown no se materializa de escena: solo
            // wrappers existentes no destruidos.
            if (RuntimeBridge.EnTeardown) return null;
            // Caída a la escena viva (paquete LookAt/Camera.main): la
            // entidad puede existir sin que nadie haya creado aún su
            // wrapper — el físico de escala cazó Find devolviendo null
            // con la entidad presente y activa. El puente solo
            // devuelve activas, como Unity.
            ulong id = RuntimeBridge.FindEntityByName(name);
            if (id == 0) return null;
            return MaterializarDeEscena(id);
        }

        public static GameObject? FindWithTag(string tag)
        {
            if (tag is null) return null;
            var envuelto = PrimeroActivo(go => string.Equals(go.tag, tag, System.StringComparison.Ordinal));
            if (envuelto is not null) return envuelto;
            if (RuntimeBridge.EnTeardown) return null;
            var ids = RuntimeBridge.FindEntitiesByTag(tag);
            if (ids.Length == 0) return null;
            return MaterializarDeEscena(ids[0]);
        }

        public static GameObject[] FindGameObjectsWithTag(string tag)
        {
            if (tag is null) return System.Array.Empty<GameObject>();

            // Recorrido directo sin copiar el mapa (ver PrimeroActivo).
            var candidatos = new System.Collections.Generic.List<(ulong id, GameObject go)>();
            foreach (var par in _entityMap)
            {
                var go = par.Value;
                if (go is null || go.Destruido || !go.activeSelf) continue;
                if (!string.Equals(go.tag, tag, System.StringComparison.Ordinal)) continue;
                candidatos.Add((par.Key, go));
            }

            var encontrados = new System.Collections.Generic.List<(ulong id, GameObject go)>();
            var idsVistos = new System.Collections.Generic.HashSet<ulong>();
            foreach (var candidato in candidatos)
            {
                if (ActivoParaBusqueda(candidato.go) && idsVistos.Add(candidato.id))
                    encontrados.Add(candidato);
            }

            if (!RuntimeBridge.EnTeardown)
            {
                // Caída a la escena viva, como en Find: entidades con el
                // tag que aún no tienen wrapper entran materializadas.
                foreach (ulong id in RuntimeBridge.FindEntitiesByTag(tag))
                {
                    if (idsVistos.Add(id))
                        encontrados.Add((id, MaterializarDeEscena(id)));
                }
            }

            encontrados.Sort((a, b) => a.id.CompareTo(b.id));

            var arr = new GameObject[encontrados.Count];
            for (int i = 0; i < arr.Length; i++) arr[i] = encontrados[i].go;
            return arr;
        }

        /// <summary>
        /// Trae el wrapper de una entidad de la escena viva (con su
        /// nombre y su tag reales por el puente) y lo registra en el
        /// mapa, para que las búsquedas siguientes lo vean envuelto.
        /// </summary>
        internal static GameObject MaterializarDeEscena(ulong entityId)
        {
            // Solo al nacer el wrapper: re-sincronizar uno vivo
            // pisaria el estado runtime con el autorado sin pasar
            // por SetActive/OnEnable/OnDisable (peces .153).
            bool nuevo = !_entityMap.ContainsKey(entityId);
            var go = GetOrCreateConNombreReal(entityId);
            string? tagReal = RuntimeBridge.GetEntityTag(entityId);
            if (tagReal is not null) go.tag = tagReal;
            if (nuevo)
            {
                bool? activoReal = RuntimeBridge.GetEntityActive(entityId);
                if (activoReal.HasValue) go.SincronizarActivoDesdeEscena(activoReal.Value);
            }
            go.SincronizarLayerDesdeEscena();
            return go;
        }

        /// <summary>
        /// Crea un GameObject. Con entidad dada (el camino de escena:
        /// GetOrCreate, MaterializarDeEscena, el huésped) la envuelve.
        /// Sin entidad (el `new GameObject()` de Unity, paquete 4),
        /// crea una entidad VACÍA real en la escena viva por el puente
        /// (solo Transform, sin malla, sin física y sin script) y se
        /// registra en el mapa, así que aparece en la jerarquía, la
        /// encuentran Find/FindWithTag y su transform, SetActive,
        /// Destroy y DontDestroyOnLoad actúan sobre el motor. Si el
        /// puente no está (motor anterior o pruebas sin nativo), queda
        /// sin entidad (EntityId 0, el comportamiento anterior: solo
        /// el almacén local del transform) y avisa en el log.
        /// </summary>
        public GameObject(string name = "GameObject", ulong entityId = 0)
        {
            this.name = name;
            this.EntityId = entityId;
            // En Unity el transform de un objeto de UI ES un
            // RectTransform: el código hace `transform as RectTransform`
            // sin comprobar null. Si la entidad tiene rect_transform,
            // el wrapper nace con esa clase.
            transform = entityId != 0 && RuntimeBridge.HasRectTransform(entityId)
                ? new RectTransform { gameObject = this, name = "RectTransform" }
                : new Transform { gameObject = this, name = "Transform" };
            _components.Add(transform);
            if (entityId != 0)
            {
                _entityMap[entityId] = this;
            }
            else
            {
                // Paquete 4: el GameObject creado por código nace con
                // entidad nativa real, como en Unity.
                ulong creada = RuntimeBridge.CreateEmptyEntity(name);
                if (creada != 0)
                {
                    this.EntityId = creada;
                    _entityMap[creada] = this;
                }
                else
                {
                    Debug.Log($"[GameObject] '{name}' creado sin entidad nativa (puente de entidad vacía no disponible): EntityId 0, solo local.");
                }
            }
        }

        public static GameObject GetOrCreate(ulong entityId, string name = "Entity")
        {
            if (_entityMap.TryGetValue(entityId, out var existing))
                return existing;
            var go = new GameObject(name, entityId);
            return go;
        }

        /// <summary>
        /// Como GetOrCreate, pero el wrapper nace con el nombre REAL
        /// de la entidad en la escena (por el puente de jerarquía):
        /// sin esto, Find("Hijo") comparaba contra «Entity».
        /// </summary>
        internal static GameObject GetOrCreateConNombreReal(ulong entityId)
        {
            if (_entityMap.TryGetValue(entityId, out var existing))
                return existing;
            string nombre = RuntimeBridge.GetEntityName(entityId) ?? "Entity";
            return GetOrCreate(entityId, nombre);
        }

        /// <summary>Foto del mapa id -> wrapper (teardown/purga).</summary>
        internal static System.Collections.Generic.List<
            System.Collections.Generic.KeyValuePair<ulong, GameObject>> FotoEntityMap()
            => new(_entityMap);

        /// <summary>
        /// Limpieza en bloque del mapa tras una pasada de
        /// teardown/purga: fuera los condenados, quedan
        /// supervivientes y wrappers creados durante los callbacks.
        /// Reconstrucción, sin Remove por objeto.
        /// </summary>
        internal static void LimpiarEntityMapEnBloque(
            System.Collections.Generic.HashSet<ulong> entidadesCondenadas)
        {
            var quedan = new System.Collections.Generic.List<
                System.Collections.Generic.KeyValuePair<ulong, GameObject>>();
            foreach (var par in _entityMap)
            {
                if (!entidadesCondenadas.Contains(par.Key))
                    quedan.Add(par);
            }
            _entityMap.Clear();
            foreach (var par in quedan)
                _entityMap[par.Key] = par.Value;
        }

        /// <summary>
        /// Vacía el mapa id -> wrapper (MonoBehaviourHost.ResetAll, al
        /// sustituir el ensamblado del proyecto), marcando los
        /// wrappers destruidos y vaciando instanceIDs y caché de
        /// cámara en bloque.
        /// </summary>
        internal static void ClearEntityMap()
        {
            var foto = FotoEntityMap();
            _entityMap.Clear();
            var condenados = new System.Collections.Generic.Dictionary<ulong, GameObject>();
            foreach (var par in foto)
                condenados[par.Key] = par.Value;
            Object.PurgarInstanceIdsEnBloque(condenados, todo: true);
            foreach (var par in foto)
                par.Value?.MarcarDestruidoDeEscena();
            Camera.ReiniciarCache();
            Camera.PurgarCacheDestruidas();
        }

        /// <summary>
        /// Quita a la entidad del mapa id -> wrapper (al destruirla):
        /// sin esto, el mapa retendría un wrapper por cada entidad
        /// creada en la sesión y un EntityId reutilizado resucitaría el
        /// wrapper viejo.
        /// </summary>
        internal static void UnregisterEntity(ulong entityId)
        {
            _entityMap.TryGetValue(entityId, out var go);
            _entityMap.Remove(entityId);
            Object.RetirarInstanceIdDeEntidad(entityId, go);
        }

        /// <summary>Busca el wrapper de una entidad sin desregistrarla (núcleo de destrucción).</summary>
        internal static GameObject? WrapperDeEntidad(ulong entityId)
            => _entityMap.TryGetValue(entityId, out var go) ? go : null;

        /// <summary>
        /// Marca este GameObject como destruido de escena (núcleo de
        /// Destroy/DestroyImmediate, paquete P-A): EntityId = 0, marca
        /// de destruido y la misma marca en todos sus componentes
        /// (en Unity los componentes de un GameObject destruido quedan
        /// destruidos con él). Idempotente.
        /// </summary>
        internal void MarcarDestruidoDeEscena()
        {
            EntityId = 0;
            MarcarDestruido();
            foreach (var comp in _components)
                comp.MarcarDestruido();
        }

        /// <summary>
        /// Nombre de modelo integrado de cada primitiva (la clave del
        /// AssetCache y la que decide el collider inferido).
        /// </summary>
        internal static string ModelNameFor(PrimitiveType type) => type switch
        {
            PrimitiveType.Sphere => "sphere",
            PrimitiveType.Capsule => "capsule",
            PrimitiveType.Cylinder => "cylinder",
            PrimitiveType.Plane => "plane",
            _ => "cube",
        };

        /// <summary>
        /// Crea una entidad REAL en la escena viva (bloque de
        /// instanciación), la vía que le faltaba a
        /// <see cref="Object.Instantiate{T}"/>: aquel sigue clonando
        /// solo el wrapper gestionado (comportamiento histórico), pero
        /// Spawn llega al motor — malla, cuerpo físico con la forma
        /// inferida de la malla, y script si se pide (su instancia nace
        /// antes del siguiente Update). La transformada es la LOCAL de
        /// la entidad (relativa a <paramref name="parentId"/>; 0 =
        /// raíz). Devuelve null si el motor rechazó el spawn (ver el
        /// log). Una rotación toda a cero se lee como identidad y una
        /// escala toda a cero como uno, para que los valores por
        /// defecto de C# sean utilizables tal cual.
        /// </summary>
        public static GameObject? Spawn(
            string model,
            Vector3 position,
            Quaternion rotation,
            Vector3 scale,
            SpawnPhysicsKind physics = SpawnPhysicsKind.None,
            string name = "Entity",
            Color? color = null,
            string? scriptClass = null,
            ulong parentId = 0)
        {
            if (rotation.x == 0f && rotation.y == 0f && rotation.z == 0f && rotation.w == 0f)
                rotation = Quaternion.identity;
            if (scale.x == 0f && scale.y == 0f && scale.z == 0f)
                scale = Vector3.one;
            InteropVector3? nativeColor = color.HasValue
                ? new InteropVector3(color.Value.r, color.Value.g, color.Value.b)
                : null;
            ulong id = RuntimeBridge.SpawnEntity(
                name, model, scriptClass, parentId,
                position, rotation, scale, physics, nativeColor);
            if (id == 0)
            {
                Debug.LogError($"[Spawn] El motor rechazó crear '{name}' (modelo '{model}').");
                return null;
            }
            // D10: si un huésped ya enlazó esta entidad, se reutiliza su wrapper.
            return GetOrCreate(id, name);
        }

        /// <summary>
        /// Instancia un Prefab (<c>.prefab.json</c>) en la escena viva,
        /// por nombre ("Gold_Coin") o por ruta explícita. Devuelve null
        /// si el motor rechazó la instanciación (ver el log), igual que
        /// <see cref="Spawn"/>.
        /// </summary>
        public static GameObject? InstantiatePrefab(string name, Vector3 position = default)
        {
            ulong id = RuntimeBridge.InstantiatePrefab(name, position);
            if (id == 0)
            {
                Debug.LogError($"[InstantiatePrefab] El motor rechazó instanciar '{name}'.");
                return null;
            }
            // D10: si un huésped ya enlazó esta entidad, se reutiliza su wrapper.
            return GetOrCreate(id, name);
        }


        /// <summary>
        /// Como el CreatePrimitive de Unity: crea la primitiva en la
        /// escena, con su collider — aquí un cuerpo ESTÁTICO con la
        /// forma inferida (el suelo y los muros de un generador son el
        /// caso típico). Para piezas dinámicas o sin física, usa
        /// <see cref="Spawn"/> con el nombre de modelo de la primitiva
        /// ("sphere", "capsule", "cylinder", "plane", "cube").
        /// </summary>
        public static GameObject? CreatePrimitive(
            PrimitiveType type,
            Vector3 position = default,
            Quaternion rotation = default,
            Vector3 scale = default)
        {
            return Spawn(
                ModelNameFor(type), position, rotation, scale,
                SpawnPhysicsKind.Static, type.ToString());
        }

        /// <summary>
        /// Activa o desactiva la entidad en el motor: la inactiva no se
        /// dibuja y su cuerpo sale del mundo físico; al reactivarla el
        /// cuerpo se recrea desde su PhysicsData. Es la operación de
        /// préstamo de los pools. Sin entidad (EntityId == 0) solo se
        /// actualiza la bandera local, como antes.
        /// </summary>
        public void SetActive(bool active)
        {
            bool changed = activeSelf != active;
            bool wasEffective = activeInHierarchy;
            activeSelf = active;
            if (EntityId != 0)
            {
                RuntimeBridge.SetEntityActive(EntityId, active);
                // D13: OnEnable/OnDisable de los huéspedes de todo el
                // subárbol cuyo estado efectivo cambió, como en Unity
                // (desactivar un padre deshabilita a los hijos activos).
                // Si un ancestro sigue inactivo, nada cambió de verdad.
                if (changed && wasEffective != activeInHierarchy)
                    GlassEngine.Core.Hosting.MonoBehaviourRegistry.NotifyActiveChangedSubtree(this, active);
            }
            // Los MonoBehaviour de código sin huésped no pasan por el
            // registro de entidades: su ciclo lo despacha CicloVidaCodigo
            // también en objetos solo locales (PS-7).
            if (changed)
                GlassEngine.Core.Hosting.CicloVidaCodigo.AlCambiarActivo(this, active);
        }

        // Sin constraint new(): Unity no la impone, y un script con un
        // componente sin ctor público sin parámetros debe compilar; el
        // fallo, si lo hay, es en runtime y con mensaje claro (PS6-B).
        public T AddComponent<T>() where T : Component
        {
            T comp;
            try
            {
                comp = Activator.CreateInstance<T>();
            }
            catch (Exception ex)
            {
                throw new InvalidOperationException(
                    $"AddComponent<{typeof(T).Name}>: {typeof(T).FullName} no se puede instanciar " +
                    "(abstracta o sin constructor sin parámetros accesible)", ex);
            }
            comp.gameObject = this;
            comp.name = typeof(T).Name;
            comp.AnadidoPorCodigo = true;
            _components.Add(comp);
            // Un filtro de audio añadido en caliente empuja su
            // estado a la fuente/listener vivos (.150, peces).
            if (comp is AudioLowPassFilter or AudioHighPassFilter
                or AudioDistortionFilter or AudioReverbFilter or AudioEchoFilter)
                FiltrosAudio.Empujar(comp);
            // Un MonoBehaviour añadido por código recibe Awake/OnEnable
            // en el acto si se juega y el objeto está activo (PS-7).
            if (comp is MonoBehaviour mb)
                GlassEngine.Core.Hosting.CicloVidaCodigo.AlAnadir(mb);
            return comp;
        }

        /// <summary>Enlaza un componente ya instanciado (el MonoBehaviour de un huésped).</summary>
        internal void AddComponentInternal(Component c)
        {
            if (!_components.Contains(c))
                _components.Add(c);
            c.gameObject = this;
        }

        internal void RemoveComponentInternal(Component c)
        {
            _components.Remove(c);
        }

        /// <summary>
        /// Sobre de ApplyScriptData (D12): name y tag solo se escriben si
        /// el wrapper conserva su valor por defecto; active se aplica con
        /// SetActive si difiere del actual.
        /// </summary>
        internal void ApplyHostInit(string? name, string? tag, bool? active)
        {
            if (!string.IsNullOrEmpty(name)
                && (string.IsNullOrEmpty(this.name) || this.name == "GameObject" || this.name == "Entity"))
            {
                this.name = name;
            }

            if (!string.IsNullOrEmpty(tag)
                && (string.IsNullOrEmpty(this.tag) || this.tag == "Untagged"))
            {
                this.tag = tag;
            }

            if (active.HasValue && active.Value != activeSelf)
                SetActive(active.Value);
        }

        public T? GetComponent<T>()
        {
            // La búsqueda vive en BuscarComponente, compartida con la
            // variante por Type para que ambas tengan la misma
            // precedencia (y materialicen RB/CC igual).
            return BuscarComponente(typeof(T)) is T match ? match : default;
        }

        /// <summary>El primer componente asignable a <paramref name="type"/> (clase o interfaz).</summary>
        public Component? GetComponent(System.Type type) => BuscarComponente(type);

        private Component? BuscarComponente(System.Type type)
        {
            foreach (var c in _components)
            {
                if (c is Component comp && !comp.Destruido && type.IsAssignableFrom(comp.GetType())) return comp;
            }
            // Los scripts vivos de la entidad no siempre pasan por
            // AddComponent: el huésped los registra al crearlos. Sin
            // esta caída, GetComponent<OtroScript> devolvía null
            // aunque el script estuviera tickando en la misma
            // entidad (Unity lo devuelve).
            foreach (var host in GlassEngine.Core.Hosting.MonoBehaviourRegistry.ForEntity(EntityId))
            {
                // Se pasa por object para no depender del tipo estático de Wrapped.
                if ((object?)host.Wrapped is Component script && !script.Destruido
                    && host.State != GlassEngine.Core.Hosting.HostState.Destroyed
                    && type.IsAssignableFrom(script.GetType()))
                    return script;
            }
            // En teardown solo existen los ya creados no destruidos:
            // nada de materializar nativos ni scripts en mitad de la
            // destrucción.
            if (RuntimeBridge.EnTeardown) return null;
            // Componentes nativos de física (fachada RB/CC): si la
            // entidad tiene cuerpo o personaje en el mundo físico, el
            // componente existe como en Unity aunque ningún script lo
            // haya añadido con AddComponent. Se materializa una vez y
            // queda en la lista: las lecturas siguientes devuelven la
            // misma instancia.
            // WheelCollider nativo: si la entidad tiene rueda
            // registrada en el mundo físico, existe como en Unity.
            if (type == typeof(WheelCollider)
                && RuntimeBridge.GetWheelInfo(EntityId, out _, out _))
            {
                var rueda = new WheelCollider { gameObject = this, name = type.Name };
                AddComponentInternal(rueda);
                return rueda;
            }
            if (type == typeof(Rigidbody) && RuntimeBridge.GetBodyHandle(EntityId) != 0)
            {
                var rb = new Rigidbody { gameObject = this, name = type.Name };
                AddComponentInternal(rb);
                return rb;
            }
            // Botón nativo de UI (F10): si la entidad tiene ui_button
            // en la escena, su Button de UnityEngine.UI existe como en
            // Unity aunque ningún script lo haya añadido; se
            // materializa una vez (ver Button.MaterializarSiNativo).
            if (type == typeof(UI.Button))
            {
                var boton = UI.Button.MaterializarSiNativo(this);
                if (boton is not null) return boton;
            }
            // Script de la entidad aún sin instancia (clon recién
            // creado): se materializa en el acto como en Unity. El
            // tipo pedido puede ser concreto, una base abstracta o
            // una interfaz: la clase declarada en la entidad es la
            // concreta que se instancia.
            if (typeof(MonoBehaviour).IsAssignableFrom(type) || type.IsInterface)
            {
                Component? script = RuntimeBridge.MaterializarScript(EntityId, type);
                if (script is not null) return script;
            }
            // Base nativa pedida (Renderer, Collider...): la
            // entidad declara la forma concreta (MeshRenderer,
            // SkinnedMeshRenderer) y en Unity la base la devuelve.
            if (type == typeof(Renderer))
            {
                foreach (string forma in new[] { "MeshRenderer", "SkinnedMeshRenderer" })
                {
                    if (!RuntimeBridge.HasComponent(EntityId, forma)) continue;
                    System.Type? concreta = forma == "MeshRenderer"
                        ? typeof(MeshRenderer) : typeof(SkinnedMeshRenderer);
                    var rend = (Component)System.Activator.CreateInstance(concreta)!;
                    rend.gameObject = this; rend.name = forma;
                    AddComponentInternal(rend);
                    return rend;
                }
            }
            if (type == typeof(MeshFilter) && RuntimeBridge.HasComponent(EntityId, "MeshFilter"))
            {
                var mf = new MeshFilter { gameObject = this, name = "MeshFilter" };
                // La entidad declara malla: sharedMesh existe como
                // en Unity (vertices reales pendientes del puente
                // de geometria; vacio, no null).
                mf.sharedMesh = new Mesh { name = name };
                AddComponentInternal(mf);
                return mf;
            }
            // Componente nativo de la escena (Camera, CanvasGroup,
            // AudioListener, Light...): el importador lo declara en la
            // lista de componentes de la entidad y existe como en
            // Unity aunque ningún script lo haya añadido. Se
            // materializa una vez y queda en la lista.
            if (typeof(Component).IsAssignableFrom(type)
                && type != typeof(Transform) && type != typeof(RectTransform)
                && type.Namespace is not null
                && type.Namespace.StartsWith("UnityEngine", System.StringComparison.Ordinal)
                && type.GetConstructor(System.Type.EmptyTypes) is not null
                && (RuntimeBridge.HasComponent(EntityId, type.Name)
                    // El importador nombra ParticleSystem como
                    // ParticleEmitter en la lista de componentes.
                    || (type == typeof(ParticleSystem)
                        && RuntimeBridge.HasComponent(EntityId, "ParticleEmitter"))))
            {
                var nativo = (Component)System.Activator.CreateInstance(type)!;
                nativo.gameObject = this;
                nativo.name = type.Name;
                AddComponentInternal(nativo);
                // Filtro de audio importado (.151): nace con los
                // valores serializados de la escena, como Unity
                // entrega el componente; sin esto nacía con los
                // defectos y el valor autorado se perdía.
                if (nativo is AudioLowPassFilter or AudioHighPassFilter
                    or AudioDistortionFilter or AudioReverbFilter or AudioEchoFilter)
                    FiltrosAudio.AplicarSerializado(nativo, EntityId);
                return nativo;
            }
            if ((type == typeof(CharacterController) || type == typeof(Collider))
                && RuntimeBridge.CharacterInfo(EntityId, out _, out _, out _))
            {
                var cc = new CharacterController { gameObject = this, name = typeof(CharacterController).Name };
                AddComponentInternal(cc);
                return cc;
            }
            // Collider nativo de la escena: si la entidad tiene
            // colliders en el mundo físico, el componente existe como
            // en Unity aunque ningún script lo haya añadido. La forma
            // exacta de la escena aún no se expone por el puente, así
            // que se materializa como BoxCollider (declarado); el
            // material, enabled y las consultas sí van contra el
            // collider nativo real de la entidad.
            if (typeof(Collider).IsAssignableFrom(type)
                && RuntimeBridge.GetColliderShape(EntityId, out int codigo, out float[] tam, out float[] off))
            {
                System.Type? forma = codigo switch
                {
                    0 => typeof(BoxCollider),
                    1 => typeof(SphereCollider),
                    2 => typeof(CapsuleCollider),
                    3 => typeof(MeshCollider),
                    _ => null,
                };
                if (forma is not null && (type == typeof(Collider) || type == forma))
                {
                    var bc = (Collider)System.Activator.CreateInstance(forma)!;
                    bc.gameObject = this;
                    bc.name = forma.Name;
                    var centro = new Vector3(off[0], off[1], off[2]);
                    switch (bc)
                    {
                        case BoxCollider caja:
                            caja.center = centro;
                            caja.size = new Vector3(tam[0] * 2f, tam[1] * 2f, tam[2] * 2f);
                            break;
                        case SphereCollider esfera:
                            esfera.center = centro;
                            esfera.radius = tam[0];
                            break;
                        case CapsuleCollider capsula:
                            capsula.center = centro;
                            capsula.radius = tam[1];
                            capsula.height = tam[0] * 2f + tam[1] * 2f;
                            break;
                    }
                    AddComponentInternal(bc);
                    return bc;
                }
                return null;
            }
            return null;
        }

        /// <summary>Todos los componentes T de la entidad (añadidos y scripts vivos).</summary>
        public T[] GetComponents<T>()
        {
            var resultado = new System.Collections.Generic.List<T>();
            GetComponents<T>(resultado);
            return resultado.ToArray();
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena con los T de la entidad.</summary>
        public void GetComponents<T>(System.Collections.Generic.List<T> results)
        {
            results.Clear();
            var propios = new System.Collections.Generic.List<Component>();
            RecogerComponentes(typeof(T), propios);
            foreach (var c in propios)
            {
                if (c is T match) results.Add(match);
            }
        }

        /// <summary>Todos los componentes asignables a <paramref name="type"/> (añadidos y scripts vivos).</summary>
        public Component[] GetComponents(System.Type type)
        {
            var lista = new System.Collections.Generic.List<Component>();
            RecogerComponentes(type, lista);
            return lista.ToArray();
        }

        /// <summary>Como Unity: limpia <paramref name="results"/> y la rellena con los asignables a <paramref name="type"/>.</summary>
        public void GetComponents(System.Type type, System.Collections.Generic.List<Component> results)
        {
            results.Clear();
            RecogerComponentes(type, results);
        }

        // Guarda de reentrada: materializar puede disparar Awake y
        // ese Awake puede volver a pedir componentes de la misma
        // entidad/tipo; sin guarda era recursion infinita.
        [System.ThreadStatic]
        private static System.Collections.Generic.HashSet<(ulong, System.Type)>? _materializandoSet;
        private static System.Collections.Generic.HashSet<(ulong, System.Type)> _materializando
            => _materializandoSet ??= new System.Collections.Generic.HashSet<(ulong, System.Type)>();

        /// <summary>Lista propia primero y después scripts vivos del huésped, sin duplicados.</summary>
        private void RecogerComponentes(System.Type type, System.Collections.Generic.List<Component> destino)
        {
            foreach (var c in _components)
            {
                if (c is Component comp && !comp.Destruido && type.IsAssignableFrom(comp.GetType())) destino.Add(comp);
            }
            foreach (var host in GlassEngine.Core.Hosting.MonoBehaviourRegistry.ForEntity(EntityId))
            {
                if ((object?)host.Wrapped is Component script
                    && !script.Destruido
                    && host.State != GlassEngine.Core.Hosting.HostState.Destroyed
                    && type.IsAssignableFrom(script.GetType())
                    && !destino.Contains(script))
                    destino.Add(script);
            }
            // En teardown solo los existentes no destruidos, sin
            // materializar (misma guarda que BuscarComponente).
            if (RuntimeBridge.EnTeardown) return;
            // Como GetComponent: un componente declarado en la escena
            // (script o nativo) existe aunque aun no se haya
            // materializado; sin esto GetComponents/InChildren
            // devolvia vacio y el script que lo buscaba recibia null
            // donde Unity devuelve el componente.
            if (destino.Count == 0 && _materializando.Add((EntityId, type)))
            {
                try
                {
                    // Scripts declarados aún sin huésped (clon recién
                    // instanciado): todos los asignables, también por
                    // base abstracta o interfaz, como en Unity.
                    if (typeof(MonoBehaviour).IsAssignableFrom(type) || type.IsInterface)
                    {
                        foreach (Component script in RuntimeBridge.MaterializarScripts(EntityId, type))
                        {
                            if (!destino.Contains(script))
                                destino.Add(script);
                        }
                    }
                    if (destino.Count == 0
                        && BuscarComponente(type) is Component materializado)
                        destino.Add(materializado);
                }
                finally { _materializando.Remove((EntityId, type)); }
            }
        }

        public T[] GetComponentsInChildren<T>()
            => transform.GetComponentsInChildren<T>();

        public T[] GetComponentsInChildren<T>(bool includeInactive)
            => transform.GetComponentsInChildren<T>(includeInactive);

        public void GetComponentsInChildren<T>(bool includeInactive, System.Collections.Generic.List<T> results)
            => transform.GetComponentsInChildren<T>(includeInactive, results);

        public void GetComponentsInChildren<T>(System.Collections.Generic.List<T> results)
            => transform.GetComponentsInChildren<T>(results);

        public Component[] GetComponentsInChildren(System.Type type)
            => transform.GetComponentsInChildren(type);

        public Component[] GetComponentsInChildren(System.Type type, bool includeInactive)
            => transform.GetComponentsInChildren(type, includeInactive);

        public T? GetComponentInChildren<T>()
            => transform.GetComponentInChildren<T>();

        public T? GetComponentInChildren<T>(bool includeInactive)
            => transform.GetComponentInChildren<T>(includeInactive);

        public Component? GetComponentInChildren(System.Type type)
            => transform.GetComponentInChildren(type);

        public Component? GetComponentInChildren(System.Type type, bool includeInactive)
            => transform.GetComponentInChildren(type, includeInactive);

        public T[] GetComponentsInParent<T>()
            => transform.GetComponentsInParent<T>();

        public T[] GetComponentsInParent<T>(bool includeInactive)
            => transform.GetComponentsInParent<T>(includeInactive);

        public void GetComponentsInParent<T>(bool includeInactive, System.Collections.Generic.List<T> results)
            => transform.GetComponentsInParent<T>(includeInactive, results);

        public void GetComponentsInParent<T>(System.Collections.Generic.List<T> results)
            => transform.GetComponentsInParent<T>(results);

        public Component[] GetComponentsInParent(System.Type type)
            => transform.GetComponentsInParent(type);

        public Component[] GetComponentsInParent(System.Type type, bool includeInactive)
            => transform.GetComponentsInParent(type, includeInactive);

        public T? GetComponentInParent<T>()
            => transform.GetComponentInParent<T>();

        public T? GetComponentInParent<T>(bool includeInactive)
            => transform.GetComponentInParent<T>(includeInactive);

        public Component? GetComponentInParent(System.Type type)
            => transform.GetComponentInParent(type);

        public Component? GetComponentInParent(System.Type type, bool includeInactive)
            => transform.GetComponentInParent(type, includeInactive);
    }

    public class MonoBehaviour : Behaviour
        {
            public virtual void Awake() { }
            public virtual void Start() { }
            public virtual void Update() { }
            public virtual void FixedUpdate() { }
            public virtual void LateUpdate() { }
            public virtual void OnDestroy() { }

            /// <summary>Huésped que ticka a este script (null si no está alojado).</summary>
            internal GlassEngine.Core.Hosting.MonoBehaviourHost? Host { get; set; }

            // Estado del ciclo de vida de un MonoBehaviour añadido por
            // código y sin huésped (CicloVidaCodigo); el huésped lleva el
            // suyo propio y no toca estos campos.
            internal bool _cicloAwake;
            internal bool _cicloEnableEntregado;
            internal bool _cicloStart;
            internal bool _cicloDestruido;

            // Nodo en la lista de vivos de CicloVidaCodigo: quitarlo
            // al destruir es O(1), no el O(n) de List.Remove que
            // dejaba un teardown de miles de componentes en O(n²).
            internal System.Collections.Generic.LinkedListNode<MonoBehaviour>? _nodoVivo;

            // Planificador propio de corrutinas para componentes de
            // código sin huésped (CicloVidaCodigo lo bombea por fases).
            internal GlassEngine.Core.Hosting.CoroutineScheduler? _corrutinasCodigo;

            internal override void OnEnabledChanged(bool value)
            {
                if (Host is not null)
                    Host.NotifyEnabledChanged(value);
                else
                    GlassEngine.Core.Hosting.CicloVidaCodigo.AlCambiarEnabled(this, value);
            }

            // ------------------------------------------
            // Corrutinas (§4). enabled = false no las detiene, como en Unity;
            // OnDestroy y SetActive(false) hacen StopAll desde el huésped.
            // Los StartCoroutine devuelven null si no se puede arrancar, pero se
            // anotan no anulables como en Unity.
            // ------------------------------------------

            public Coroutine StartCoroutine(System.Collections.IEnumerator routine)
            {
                if (routine is null)
                {
                    Debug.LogError("StartCoroutine: routine is null");
                    return null!;
                }

                var host = HostParaCorrutinas();
                if (host is null)
                    return null!;

                return host.Start(routine, null)!;
            }

            public Coroutine StartCoroutine(string methodName) => StartCoroutine(methodName, null);

            public Coroutine StartCoroutine(string methodName, object? value)
            {
                if (string.IsNullOrEmpty(methodName))
                {
                    Debug.LogError("StartCoroutine: methodName is null or empty");
                    return null!;
                }

                // Se comprueba antes de invocar: con el objeto inactivo no corre nada.
                var host = HostParaCorrutinas();
                if (host is null)
                    return null!;

                var metodo = BuscarCorrutinaPorNombre(methodName, value);
                if (metodo is null)
                {
                    Debug.LogError($"Coroutine '{methodName}' couldn't be started");
                    return null!;
                }

                System.Collections.IEnumerator? rutina;
                try
                {
                    object?[]? args = metodo.GetParameters().Length == 0 ? null : new[] { value };
                    rutina = metodo.Invoke(this, args) as System.Collections.IEnumerator;
                }
                catch (System.Exception ex)
                {
                    // Ninguna excepción cruza la FFI: un método no iterador puede lanzar al invocarse.
                    var real = (ex as System.Reflection.TargetInvocationException)?.InnerException ?? ex;
                    Debug.LogError($"Coroutine '{methodName}' couldn't be started:\n{real}");
                    return null!;
                }

                if (rutina is null)
                {
                    Debug.LogError($"Coroutine '{methodName}' couldn't be started");
                    return null!;
                }

                return host.Start(rutina, methodName)!;
            }

            /// <summary>Para la rutina cuyo Root es este enumerador (solo las de este script).</summary>
            public void StopCoroutine(System.Collections.IEnumerator routine)
            {
                if (routine is null)
                    return;
                Planificador()?.StopByRoot(routine);
            }

            /// <summary>Para la rutina de este handle si pertenece a este script.</summary>
            public void StopCoroutine(Coroutine routine)
            {
                if (routine is null)
                    return;
                Planificador()?.Stop(routine);
            }

            /// <summary>Para solo las rutinas arrancadas con StartCoroutine(string), como en Unity.</summary>
            public void StopCoroutine(string methodName)
            {
                if (methodName is null)
                    return;
                Planificador()?.StopByName(methodName);
            }

            public void StopAllCoroutines() => Planificador()?.StopAll();

            internal GlassEngine.Core.Hosting.CoroutineScheduler? Planificador()
                => Host?.Coroutines ?? _corrutinasCodigo;

        // Registro interno de invocaciones vivas: nombre -> lista de invocaciones programadas.
            private readonly System.Collections.Generic.Dictionary<string, System.Collections.Generic.List<_InvocacionProgramada>> _invocaciones =
                new System.Collections.Generic.Dictionary<string, System.Collections.Generic.List<_InvocacionProgramada>>();

            // Entrada del registro de una invocación.
            private sealed class _InvocacionProgramada
            {
                public string nombre;
                public Coroutine corrutina;
            }

            // Busca un método de instancia sin parámetros, en la clase o en sus bases, con cualquier visibilidad.
            private System.Reflection.MethodInfo _BuscarMetodoSinParametros(string methodName)
            {
                if (string.IsNullOrEmpty(methodName))
                    return null;

                System.Type tipo = GetType();
                while (tipo != null)
                {
                    System.Reflection.MethodInfo m = tipo.GetMethod(
                        methodName,
                        System.Reflection.BindingFlags.Instance |
                        System.Reflection.BindingFlags.Public |
                        System.Reflection.BindingFlags.NonPublic |
                        System.Reflection.BindingFlags.DeclaredOnly,
                        null,
                        System.Type.EmptyTypes,
                        null);
                    if (m != null)
                        return m;
                    tipo = tipo.BaseType;
                }
                return null;
            }

            // Llama al método por reflexión; las excepciones se loguean y no cruzan.
            private void _LlamarMetodo(string methodName)
            {
                System.Reflection.MethodInfo metodo = _BuscarMetodoSinParametros(methodName);
                if (metodo == null)
                {
                    Debug.LogError("Trying to Invoke method: " + methodName + " couldn't be called.");
                    return;
                }

                try
                {
                    metodo.Invoke(this, null);
                }
                catch (System.Exception ex)
                {
                    Debug.LogError("Excepción al invocar " + methodName + ": " + ex.Message);
                }
            }

            private void _Registrar(string nombre, _InvocacionProgramada inv)
            {
                if (!_invocaciones.TryGetValue(nombre, out System.Collections.Generic.List<_InvocacionProgramada> lista))
                {
                    lista = new System.Collections.Generic.List<_InvocacionProgramada>();
                    _invocaciones[nombre] = lista;
                }
                lista.Add(inv);
            }

            private void _QuitarInvocacion(_InvocacionProgramada inv)
            {
                if (_invocaciones.TryGetValue(inv.nombre, out System.Collections.Generic.List<_InvocacionProgramada> lista))
                {
                    lista.Remove(inv);
                    if (lista.Count == 0)
                        _invocaciones.Remove(inv.nombre);
                }
            }

            // Corrutina de un Invoke de una sola llamada. Se limpia del registro al terminar.
            private System.Collections.IEnumerator _RutinaInvoke(_InvocacionProgramada inv, float retraso)
            {
                // WaitForSeconds(0) cede un frame en este motor: time <= 0 se llama al siguiente frame.
                yield return new WaitForSeconds(retraso <= 0f ? 0f : retraso);
                _LlamarMetodo(inv.nombre);
                _QuitarInvocacion(inv);
            }

            // Corrutina de un InvokeRepeating: primera llamada y luego cada intervalo (mínimo un frame).
            private System.Collections.IEnumerator _RutinaInvokeRepeating(_InvocacionProgramada inv, float retraso, float intervalo)
            {
                yield return new WaitForSeconds(retraso <= 0f ? 0f : retraso);
                _LlamarMetodo(inv.nombre);

                for (;;)
                {
                    // Intervalo mínimo un frame si <= 0, como Unity lo acota.
                    yield return new WaitForSeconds(intervalo <= 0f ? 0f : intervalo);
                    _LlamarMetodo(inv.nombre);
                }
            }

            /// <summary>
            /// Programa la llamada a un método sin parámetros tras <paramref name="time"/> segundos
            /// (escalado, como Unity). Si time <= 0 se llama en el siguiente frame.
            /// Si el método no existe, se loguea error y no se programa nada.
            /// </summary>
            public void Invoke(string methodName, float time)
            {
                if (_BuscarMetodoSinParametros(methodName) == null)
                {
                    Debug.LogError("Trying to Invoke method: " + methodName + " couldn't be called.");
                    return;
                }

                _InvocacionProgramada inv = new _InvocacionProgramada { nombre = methodName };
                _Registrar(methodName, inv);
                inv.corrutina = PlanificadorParaInvoke()?.Start(_RutinaInvoke(inv, time), null)!;
            }

            /// <summary>
            /// Programa la llamada a un método sin parámetros tras <paramref name="time"/> segundos
            /// y luego cada <paramref name="repeatRate"/> segundos (mínimo un frame si <= 0, como Unity).
            /// </summary>
            public void InvokeRepeating(string methodName, float time, float repeatRate)
            {
                if (_BuscarMetodoSinParametros(methodName) == null)
                {
                    Debug.LogError("Trying to Invoke method: " + methodName + " couldn't be called.");
                    return;
                }

                _InvocacionProgramada inv = new _InvocacionProgramada { nombre = methodName };
                _Registrar(methodName, inv);
                inv.corrutina = PlanificadorParaInvoke()?.Start(_RutinaInvokeRepeating(inv, time, repeatRate), null)!;
            }

            /// <summary>
            /// Cancela todas las invocaciones programadas.
            /// </summary>
            public void CancelInvoke()
            {
                foreach (System.Collections.Generic.KeyValuePair<string, System.Collections.Generic.List<_InvocacionProgramada>> kv in _invocaciones)
                {
                    foreach (_InvocacionProgramada inv in kv.Value)
                    {
                        if (inv.corrutina != null)
                            StopCoroutine(inv.corrutina);
                    }
                }
                _invocaciones.Clear();
            }

            /// <summary>
            /// Cancela las invocaciones programadas con ese nombre.
            /// </summary>
            public void CancelInvoke(string methodName)
            {
                if (_invocaciones.TryGetValue(methodName, out System.Collections.Generic.List<_InvocacionProgramada> lista))
                {
                    foreach (_InvocacionProgramada inv in lista)
                    {
                        if (inv.corrutina != null)
                            StopCoroutine(inv.corrutina);
                    }
                    _invocaciones.Remove(methodName);
                }
            }

            /// <summary>
            /// Verdadero si hay alguna invocación programada.
            /// </summary>
            public bool IsInvoking()
            {
                return _invocaciones.Count > 0;
            }

            /// <summary>
            /// Verdadero si hay alguna invocación programada con ese nombre.
            /// </summary>
            public bool IsInvoking(string methodName)
            {
                return _invocaciones.TryGetValue(methodName, out System.Collections.Generic.List<_InvocacionProgramada> lista) && lista.Count > 0;
            }

            /// <summary>Host válido para arrancar corrutinas; loguea y devuelve null si no lo hay.</summary>
            private GlassEngine.Core.Hosting.CoroutineScheduler? HostParaCorrutinas()
            {
                // Inactivo primero, como Unity: su error es el de objeto
                // inactivo, no el de falta de host (comprobar el host
                // antes enmascaraba la causa real).
                if (!gameObject.activeInHierarchy)
                {
                    Debug.LogError(
                        $"Coroutine couldn't be started because the game object '{gameObject.name}' is inactive!");
                    return null;
                }

                var host = Planificador();
                if (host is not null)
                    return host;

                // Sin planificador y sin jugar: el componente aún no
                // despertó (proxy de manager creado en Edit); en Unity
                // las corrutinas no corren en Edit y al entrar en Play
                // su OnEnable/Start la pide de nuevo ya despierto. No
                // es un error del script: se devuelve null en silencio.
                if (!Application.isPlaying)
                    return null;

                // Jugando y activo pero aún sin despertar (añadido por
                // código antes del primer BeginFrame): Unity lo habría
                // despertado en AddComponent.
                if (Host is not null)
                    Host.EnsureAwake();
                else
                    GlassEngine.Core.Hosting.CicloVidaCodigo.AsegurarDespierto(this);
                host = Planificador();
                if (host is null)
                {
                    Debug.LogError(
                        $"Coroutine couldn't be started because the script '{GetType().Name}' is not hosted by the engine");
                    return null;
                }

                return host;
            }

            /// <summary>
            /// Planificador para Invoke/InvokeRepeating: como el de
            /// corrutinas, despierta al componente si se juega y está
            /// activo (antes se perdía en silencio si aún no había
            /// planificador); en Edit o inactivo devuelve el que haya
            /// o null, sin loguear.
            /// </summary>
            private GlassEngine.Core.Hosting.CoroutineScheduler? PlanificadorParaInvoke()
            {
                var host = Planificador();
                if (host is not null || !Application.isPlaying || !gameObject.activeInHierarchy)
                    return host;
                if (Host is not null)
                    Host.EnsureAwake();
                else
                    GlassEngine.Core.Hosting.CicloVidaCodigo.AsegurarDespierto(this);
                return Planificador();
            }

            /// <summary>
            /// Método de instancia (de cualquier visibilidad, en la clase o sus
            /// bases) que devuelve IEnumerator y tiene 0 parámetros, o 1 si el
            /// valor no es nulo y su tipo es asignable. Con valor se prefiere el
            /// de 1 parámetro.
            /// </summary>
            private System.Reflection.MethodInfo? BuscarCorrutinaPorNombre(string nombre, object? valor)
            {
                const System.Reflection.BindingFlags flags =
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic |
                    System.Reflection.BindingFlags.DeclaredOnly;

                System.Reflection.MethodInfo? sinParametros = null;
                for (var tipo = GetType(); tipo is not null && tipo != typeof(MonoBehaviour); tipo = tipo.BaseType)
                {
                    foreach (var m in tipo.GetMethods(flags))
                    {
                        if (m.Name != nombre ||
                            m.IsGenericMethodDefinition ||
                            m.ReturnType != typeof(System.Collections.IEnumerator))
                            continue;

                        var ps = m.GetParameters();
                        if (ps.Length == 0)
                            sinParametros ??= m;
                        else if (ps.Length == 1 && valor is not null && ps[0].ParameterType.IsInstanceOfType(valor))
                            return m;
                    }
                }

                return sinParametros;
            }
        }

    // COMPONENTES DE FÍSICA Y AUDIO COMPATIBLES
    // ==========================================

    // Rigidbody vive en UnityEngineRigidbody.cs (fachada RB/CC: la
    // superficie completa de Unity 6 sobre el cuerpo nativo de la
    // entidad, resolviendo su handle con GetBodyHandle; la versión
    // anterior pasaba el EntityId donde el puente espera el handle).

    /// <summary>Collider de caja. Defectos de Unity: centro cero, tamaño uno.</summary>
    public class BoxCollider : Collider
    {
        public Vector3 center { get; set; } = Vector3.zero;
        public Vector3 size { get; set; } = Vector3.one;

        public override Bounds bounds => Bounds.DesdeCajaLocal(transform, center, size);
    }

    /// <summary>
    /// Clip de audio (fachada F2). En este motor un clip ES su nombre:
    /// el motor carga los recursos de audio del proyecto por nombre al
    /// abrirlo y los decodifica en su hilo de audio. La clase envuelve
    /// ese nombre con la superficie de Unity: `length`, `samples`,
    /// `channels` y `frequency` leen los metadatos reales del clip ya
    /// decodificado (0 si el clip aún no se ha cargado o no existe).
    /// La conversión implícita desde string conserva el idioma por
    /// nombre del motor: `fuente.clip = "beep_440"` sigue compilando.
    /// </summary>
    public class AudioClip : Object
    {
        private bool _infoCargada;
        private float _length;
        private int _samples;
        private int _channels;
        private int _frequency;
        private float[]? _pcm;

        public AudioClip() { name = ""; }

        public AudioClip(string nombre) { name = nombre ?? ""; }

        public static implicit operator AudioClip(string nombre) => new(nombre);

        private void CargarInfo()
        {
            if (_infoCargada)
                return;
            _infoCargada = true;
            if (RuntimeBridge.AudioClipInfo(name, out float dur, out ulong muestras, out uint canales, out uint frec))
            {
                _length = dur;
                _samples = muestras > int.MaxValue ? int.MaxValue : (int)muestras;
                _channels = (int)canales;
                _frequency = (int)frec;
            }
        }

        /// <summary>Duración del clip en segundos (la real del recurso decodificado).</summary>
        public float length { get { CargarInfo(); return _length; } }

        /// <summary>Muestras por canal del clip decodificado.</summary>
        public int samples { get { CargarInfo(); return _samples; } }

        /// <summary>Canales del clip decodificado (el motor mezcla en estéreo: 2).</summary>
        public int channels { get { CargarInfo(); return _channels; } }

        /// <summary>Frecuencia de muestreo en Hz del clip decodificado.</summary>
        public int frequency { get { CargarInfo(); return _frequency; } }

        /// <summary>
        /// Crea un clip al estilo de Unity. Con SetData guarda PCM
        /// local accesible por GetData; la reproducción nativa sigue
        /// por nombre de recurso (divergencia declarada).
        /// </summary>
        public static AudioClip Create(string name, int lengthSamples, int channels, int frequency, bool stream)
        {
            var clip = new AudioClip(name)
            {
                _samples = Math.Max(0, lengthSamples),
                _channels = channels,
                _frequency = frequency,
                _infoCargada = true,
            };
            clip._length = frequency > 0 ? (float)lengthSamples / frequency : 0f;
            return clip;
        }

        /// <summary>Escribe PCM entrelazado desde offsetSamples, como Unity.</summary>
        public bool SetData(float[] data, int offsetSamples)
        {
            if (data is null || offsetSamples < 0) return false;
            int canales = Math.Max(1, _channels);
            int total = Math.Max(0, _samples) * canales;
            if (total == 0) total = offsetSamples + data.Length;
            _pcm ??= new float[total];
            if (_pcm.Length < total) Array.Resize(ref _pcm, total);
            int n = Math.Min(data.Length, Math.Max(0, _pcm.Length - offsetSamples));
            if (n <= 0) return false;
            Array.Copy(data, 0, _pcm, offsetSamples, n);
            return true;
        }

        /// <summary>Lee PCM entrelazado desde offsetSamples, como Unity.</summary>
        public bool GetData(float[] data, int offsetSamples)
        {
            if (data is null || offsetSamples < 0 || _pcm is null) return false;
            int n = Math.Min(data.Length, Math.Max(0, _pcm.Length - offsetSamples));
            if (n <= 0) return false;
            Array.Copy(_pcm, offsetSamples, data, 0, n);
            return true;
        }
    }

    /// <summary>Curva de atenuación por distancia (Unity).</summary>
    public enum AudioRolloffMode
    {
        Logarithmic = 0,
        Linear = 1,
        Custom = 2,
    }

    internal class AudioDelayedRunner : MonoBehaviour
    {
        public void Programar(float delay, System.Action accion)
            => StartCoroutine(Rutina(delay, accion));

        private System.Collections.IEnumerator Rutina(float delay, System.Action accion)
        {
            yield return new WaitForSeconds(delay);
            accion();
        }
    }

    public class AudioSource : Behaviour
    {
        private AudioClip _clip;

        /// <summary>El clip de la fuente (fachada F2: tipo AudioClip,
        /// como en Unity; se sigue pudiendo asignar un string con el
        /// nombre del recurso, por la conversión implícita).</summary>
        public AudioClip clip
        {
            get => _clip;
            set => _clip = value;
        }

        public float volume { get; set; } = 1.0f;
        public float pitch { get; set; } = 1.0f;
        public bool loop { get; set; } = false;

        private Audio.AudioMixerGroup? _outputAudioMixerGroup;

        /// <summary>Grupo del mezclador por el que sale la fuente (fachada
        /// F2: tipo Audio.AudioMixerGroup, como en Unity; acepta null). En v1
        /// es solo el dato: el motor todavía no aplica el enrutado real del
        /// audio al mezclador.</summary>
        public Audio.AudioMixerGroup? outputAudioMixerGroup
        {
            get => _outputAudioMixerGroup;
            set => _outputAudioMixerGroup = value;
        }

        private ulong _handle;
        private bool _paused;

        private float _inicioReloj;
        private float _tiempoBase;

        public bool isPlaying
        {
            get
            {
                if (_handle == 0 || _paused) return false;
                if (loop) return true;
                float len = _clip != null ? _clip.length : 0f;
                return len <= 0f || time < len;
            }
        }

        /// <summary>Modo de atenuación con la distancia (Unity).</summary>
        public AudioRolloffMode rolloffMode { get; set; } = AudioRolloffMode.Logarithmic;

        /// <summary>
        /// Volumen que realmente suena: mute, volumen de la fuente,
        /// AudioListener.volume/pause, grupo del mezclador y atenuación
        /// espacial (spatialBlend/minDistance/maxDistance/rolloff)
        /// aplicados de verdad al reproducir, no respaldo local.
        /// </summary>
        internal float VolumenEfectivo(float escala = 1f)
        {
            if (mute || (AudioListener.pause && !ignoreListenerPause)) return 0f;
            float v = volume * escala * (ignoreListenerVolume ? 1f : AudioListener.volume);
            if (_outputAudioMixerGroup != null)
                v *= _outputAudioMixerGroup.GananciaLineal;
            float blend = Math.Clamp(spatialBlend, 0f, 1f);
            if (blend > 0f)
            {
                Vector3 oyente = AudioListener.PosicionActual;
                float dist = Vector3.Distance(transform.position, oyente);
                float atenuacion = rolloffMode switch
                {
                    AudioRolloffMode.Linear => dist <= minDistance ? 1f
                        : dist >= maxDistance ? 0f
                        : 1f - (dist - minDistance) / Math.Max(0.0001f, maxDistance - minDistance),
                    AudioRolloffMode.Custom => dist <= minDistance ? 1f
                        : dist >= maxDistance ? 0f
                        : minDistance / Math.Max(minDistance, dist),
                    _ => dist <= minDistance ? 1f
                        : Math.Clamp(minDistance / Math.Max(minDistance, dist), 0f, 1f),
                };
                v *= (1f - blend) + blend * atenuacion;
            }
            return Math.Clamp(v, 0f, 1f);
        }

        private ulong Reproducir(string nombre, float escala, bool bucle)
        {
            float v = VolumenEfectivo(escala);
            // Filtros del GameObject (.150): si hay alguno activo, la
            // voz nace con su cadena montada, como en Unity.
            var filtros = FiltrosAudio.Recoger(gameObject);
            if (filtros.Flags != 0)
            {
                string bus = _outputAudioMixerGroup != null
                    && !string.IsNullOrEmpty(_outputAudioMixerGroup.name)
                    ? _outputAudioMixerGroup.name
                    : "Sfx";
                return RuntimeBridge.PlayAudio3DOnBusFiltros(nombre, bus,
                    transform.position, v, pitch, bucle, filtros);
            }
            if (_outputAudioMixerGroup != null && !string.IsNullOrEmpty(_outputAudioMixerGroup.name))
                return RuntimeBridge.PlayAudio3DOnBus(nombre, _outputAudioMixerGroup.name,
                    transform.position, v, pitch, bucle);
            return RuntimeBridge.PlayAudio3D(nombre, transform.position, v, pitch, bucle);
        }

        /// <summary>
        /// Aplica en caliente los filtros actuales del GameObject a
        /// la voz viva (cambio de propiedad o de enabled en Play).
        /// </summary>
        internal void AplicarFiltrosEnCaliente()
        {
            if (_handle != 0)
                RuntimeBridge.SetSourceFilters(_handle, FiltrosAudio.Recoger(gameObject));
        }

        public void Play()
        {
            // En esta v1 del motor no hay reanudación desde el punto de reinicio:
            // volver a llamar a Play() sobre una fuente ya activa la detiene y
            // la arranca de nuevo desde el principio, como Unity al re-disparar Play.
            if (_handle != 0)
            {
                Stop();
            }

            if (_clip != null && !string.IsNullOrEmpty(_clip.name))
            {
                _handle = Reproducir(_clip.name, 1f, loop);
                _paused = false;
                _tiempoBase = _timeRespaldo;
                _inicioReloj = Time.realtimeSinceStartup;
            }
        }

        /// <summary>
        /// Reproduce un clip una vez por esta fuente sin tocar su
        /// `clip` asignado, como en Unity. En el motor cada
        /// reproducción es una voz independiente en la posición de la
        /// fuente, que es el efecto neto del PlayOneShot de Unity.
        /// </summary>
        public void PlayOneShot(AudioClip clip) => PlayOneShot(clip, 1.0f);

        public void PlayOneShot(AudioClip clip, float volumeScale)
        {
            if (clip != null && !string.IsNullOrEmpty(clip.name))
            {
                Reproducir(clip.name, volumeScale, false);
            }
        }

        public void Pause()
        {
            if (_handle != 0 && !_paused)
            {
                _tiempoBase = time;
                RuntimeBridge.PauseAudio(_handle);
                _paused = true;
            }
        }

        /// <summary>Reproduce tras un retardo en segundos (Unity).</summary>
        public void PlayDelayed(float delay)
        {
            if (delay <= 0f) { Play(); return; }
            var runner = gameObject != null
                ? gameObject.GetComponent<AudioDelayedRunner>()
                  ?? gameObject.AddComponent<AudioDelayedRunner>()
                : null;
            if (runner != null) runner.Programar(delay, Play);
            else Play();
        }

        public void UnPause()
        {
            if (_handle != 0 && _paused)
            {
                RuntimeBridge.ResumeAudio(_handle);
                _paused = false;
                _inicioReloj = Time.realtimeSinceStartup;
            }
        }

        public void Stop()
        {
            if (_handle != 0)
            {
                RuntimeBridge.StopAudio(_handle);
                _handle = 0;
                _paused = false;
                _tiempoBase = 0f;
                _timeRespaldo = 0f;
            }
        }

        public static void PlayClipAtPoint(string clipName, Vector3 position, float volume = 1.0f)
        {
            RuntimeBridge.PlayAudio3D(clipName, position, volume, 1.0f, false);
        }

        /// <summary>La sobrecarga de Unity con el clip como recurso (fachada F2).</summary>
        public static void PlayClipAtPoint(AudioClip clip, Vector3 position, float volume = 1.0f)
        {
            if (clip != null && !string.IsNullOrEmpty(clip.name))
            {
                RuntimeBridge.PlayAudio3D(clip.name, position, volume, 1.0f, false);
            }
        }

// Respaldo de posición de reproducción (segundos); sin posición real del mezclador en v1.
    private float _timeRespaldo;

    /// <summary>
    /// Si debe reproducirse al despertar. Defecto Unity: true.
    /// </summary>
    public bool playOnAwake { get; set; } = true;

    /// <summary>
    /// Evita los efectos del mezclador. Respaldo local; el mezclador aún no lo aplica en v1.
    /// </summary>
    public bool bypassEffects { get; set; }

    /// <summary>
    /// Evita los efectos del oyente. Respaldo local; el mezclador aún no lo aplica en v1.
    /// </summary>
    public bool bypassListenerEffects { get; set; }

    /// <summary>
    /// Evita las zonas de reverberación. Respaldo local; el mezclador aún no lo aplica en v1.
    /// </summary>
    public bool bypassReverbZones { get; set; }

    /// <summary>
    /// Mezcla espacial: 0 = 2D. Defecto Unity. Respaldo local; el mezclador aún no lo aplica en v1.
    /// </summary>
    public float spatialBlend { get; set; }

    /// <summary>
    /// Posición de reproducción en segundos. En v1 no hay posición real del mezclador:
    /// el get devuelve el respaldo local. El set lo acota a >= 0.
    /// </summary>
    public float time
    {
        get
        {
            if (_handle == 0 || _paused) return _tiempoBase;
            float t = _tiempoBase + (Time.realtimeSinceStartup - _inicioReloj) * Math.Abs(pitch);
            float len = _clip != null ? _clip.length : 0f;
            if (len > 0f)
                t = loop ? t % len : Math.Min(t, len);
            return t;
        }
        set
        {
            _timeRespaldo = value < 0f ? 0f : value;
            _tiempoBase = _timeRespaldo;
            _inicioReloj = Time.realtimeSinceStartup;
        }
    }

    /// <summary>
    /// Posición de reproducción en muestras. Respaldo local; sin posición real en v1.
    /// </summary>
    public int timeSamples { get; set; }

    /// <summary>
    /// Silencia la fuente. Respaldo local; el mezclador aún no lo aplica en v1.
    /// </summary>
    public bool mute { get; set; }

    /// <summary>Si true, la pausa global del oyente no silencia esta
    /// fuente (Unity). Se aplica en VolumenEfectivo.</summary>
    public bool ignoreListenerPause { get; set; }

    /// <summary>Si true, el volumen global del oyente no afecta a
    /// esta fuente (Unity). Se aplica en VolumenEfectivo.</summary>
    public bool ignoreListenerVolume { get; set; }

    /// <summary>
    /// Distancia mínima de atenuación. Defecto Unity: 1. Respaldo local.
    /// </summary>
    public float minDistance { get; set; } = 1f;

    /// <summary>
    /// Distancia máxima de atenuación. Defecto Unity: 500. Respaldo local.
    /// </summary>
    public float maxDistance { get; set; } = 500f;

    /// <summary>
    /// Nivel de efecto Doppler. Defecto Unity: 1. Respaldo local.
    /// </summary>
    public float dopplerLevel { get; set; } = 1f;

    /// <summary>
    /// Ángulo de dispersión. Respaldo local.
    /// </summary>
    public float spread { get; set; }

    /// <summary>
    /// Prioridad de la fuente. Defecto Unity: 128. Respaldo local.
    /// </summary>
    public int priority { get; set; } = 128;

    /// <summary>
    /// Balance estéreo. Respaldo local.
    /// </summary>
    public float panStereo { get; set; }
    }
    /// <summary>
    /// Modo de descarte del <see cref="Animator"/>, espejo de <c>AnimatorCullingMode</c> de Unity.
    /// </summary>
    public enum AnimatorCullingMode
    {
        /// <summary>Anima siempre, aunque la entidad no sea visible.</summary>
        AlwaysAnimate = 0,

        /// <summary>Fuera de cámara no actualiza transformadas; la máquina de estados sigue avanzando.</summary>
        CullUpdateTransforms = 1,

        /// <summary>Fuera de cámara detiene la animación por completo.</summary>
        CullCompletely = 2,
    }

    /// <summary>
    /// Reproductor de animaciones con piel (bloque de skinning), espejo
    /// mínimo del <c>Animator</c> de Unity. La pose la evalúa el motor en
    /// Rust cada frame (muestreo del clip, matrices de articulación,
    /// deformación en GPU); desde C# solo se pide el clip por nombre,
    /// igual que en Unity. Sin llamadas, la entidad con componente
    /// Animator en la escena ya reproduce su clip por defecto sola.
    /// </summary>
    /// <summary>Avatar humanoide (datos v1).</summary>
    public class Avatar : Object
    {
        public bool isValid => false;
        public bool isHuman => false;
    }

    /// <summary>Objetivo IK de avatar (valores de Unity).</summary>
    public enum AvatarTarget
    {
        Root = 0,
        Body = 1,
        LeftFoot = 2,
        RightFoot = 3,
        LeftHand = 4,
        RightHand = 5,
    }

    /// <summary>Modo de actualización del Animator (valores de Unity).</summary>
    public enum AnimatorUpdateMode
    {
        Normal = 0,
        AnimatePhysics = 1,
        UnscaledTime = 2,
    }

    public class Animator : Behaviour
    {
        /// <summary>Clip aceptado por el último <see cref="Play"/> ("" = ninguno).</summary>
        public string CurrentClip { get; private set; } = "";

        /// <summary>True si el último <see cref="Play"/> quedó aceptado por el motor.</summary>
        public bool IsPlaying { get; private set; }

        /// <summary>
        /// Posición del root del Animator. v1: el motor todavía no extrae root motion de los clips,
        /// así que devuelve la posición del transform del componente (root motion sin extraer aún).
        /// </summary>
        public Vector3 rootPosition => gameObject != null ? transform.position : Vector3.zero;

        /// <summary>
        /// Rotación del root del Animator. v1: el motor todavía no extrae root motion de los clips,
        /// así que devuelve la rotación del transform del componente (root motion sin extraer aún).
        /// </summary>
        public Quaternion rootRotation => gameObject != null ? transform.rotation : Quaternion.identity;

        /// <summary>
        /// Modo de descarte del animador. Limitación v1: el valor se guarda y se
        /// lee, pero el animador nativo aún no aplica modos de descarte; la
        /// entidad se anima siempre como con <see cref="AnimatorCullingMode.AlwaysAnimate"/>.
        /// </summary>
        public AnimatorCullingMode cullingMode { get; set; } = AnimatorCullingMode.AlwaysAnimate;

        /// <summary>Controlador asignado (respaldo local v1).</summary>
        public RuntimeAnimatorController? runtimeAnimatorController { get; set; }

        /// <summary>Avatar asignado (respaldo local v1).</summary>
        public Avatar? avatar { get; set; }

        /// <summary>Aplicar root motion (respaldo v1: sin extracción todavía).</summary>
        public bool applyRootMotion { get; set; }

        /// <summary>Modo de actualización (respaldo local v1).</summary>
        public AnimatorUpdateMode updateMode { get; set; } = AnimatorUpdateMode.Normal;

        /// <summary>Velocidad de reproducción (respaldo local v1).</summary>
        public float speed { get; set; } = 1f;

        /// <summary>Estabilizar pies (respaldo v1).</summary>
        public bool stabilizeFeet { get; set; }

        /// <summary>Registrar avisos (respaldo v1).</summary>
        public bool logWarnings { get; set; } = true;

        /// <summary>Disparar eventos de animación (respaldo v1).</summary>
        public bool fireEvents { get; set; } = true;

        /// <summary>Conservar estado al desactivar (respaldo v1).</summary>
        public bool keepAnimatorStateOnDisable { get; set; }

        /// <summary>Escribir valores por defecto al desactivar (respaldo v1).</summary>
        public bool writeDefaultValuesOnDisable { get; set; }

        /// <summary>Velocidad del root (v1: cero, sin root motion).</summary>
        public Vector3 velocity => Vector3.zero;

        /// <summary>Velocidad angular del root (v1: cero).</summary>
        public Vector3 angularVelocity => Vector3.zero;

        /// <summary>Delta de posición del root (v1: cero).</summary>
        public Vector3 deltaPosition => Vector3.zero;

        /// <summary>Delta de rotación del root (v1: identidad).</summary>
        public Quaternion deltaRotation => Quaternion.identity;

        private readonly System.Collections.Generic.Dictionary<int, float> _pesosCapa = new();

        /// <summary>
        /// Índice de la capa con ese nombre según los metadatos del controlador,
        /// o -1 si no existe. Sin metadato se conserva el respaldo v1: 0 para
        /// "Base Layer" y -1 para el resto.
        /// </summary>
        public int GetLayerIndex(string layerName)
        {
            var meta = RuntimeBridge.AnimatorMetadata(EntityId);
            if (meta is null || meta.Layers.Count == 0)
                return layerName == "Base Layer" ? 0 : -1;
            for (int i = 0; i < meta.Layers.Count; i++)
                if (meta.Layers[i].Name == layerName)
                    return meta.Layers[i].Index;
            return -1;
        }

        /// <summary>Si existe el estado (v1: respaldo, false).</summary>
        public bool HasState(int layerIndex, int stateID) => false;

        /// <summary>Revincula el Animator (v1: no-op declarado).</summary>
        public void Rebind() { }

        /// <summary>Avanza el Animator a mano (v1: no-op declarado).</summary>
        public void Update(float deltaTime) { }

        /// <summary>Posición objetivo IK (respaldo v1).</summary>
        public Vector3 targetPosition { get; private set; }

        /// <summary>Rotación objetivo IK (respaldo v1).</summary>
        public Quaternion targetRotation { get; private set; } = Quaternion.identity;

        /// <summary>Fija el objetivo IK (respaldo v1).</summary>
        public void SetTarget(AvatarTarget target, float targetNormalizedTime) { }

        /// <summary>
        /// Todos los comportamientos de estado de la entidad que sean
        /// <typeparamref name="T"/>. Devuelve null si no hay ninguno, como Unity.
        /// </summary>
        public T[]? GetBehaviours<T>() where T : StateMachineBehaviour =>
            FiltrarBehaviours<T>(RuntimeBridge.StateMachineBehavioursDe(EntityId, null, null));

        /// <summary>
        /// Comportamientos de estado registrados para el estado indicado (hash
        /// de ruta completa y capa) que sean <typeparamref name="T"/>. Devuelve
        /// null si no hay ninguno, como Unity.
        /// </summary>
        public T[]? GetBehaviours<T>(int fullPathHash, int layerIndex) where T : StateMachineBehaviour =>
            FiltrarBehaviours<T>(RuntimeBridge.StateMachineBehavioursDe(EntityId, fullPathHash, layerIndex));

        /// <summary>
        /// Primer comportamiento de estado de la entidad que sea
        /// <typeparamref name="T"/> (o derive de ella), o null si no hay ninguno.
        /// </summary>
        public T? GetBehaviour<T>() where T : StateMachineBehaviour
        {
            var lista = RuntimeBridge.StateMachineBehavioursDe(EntityId, null, null);
            for (int i = 0; i < lista.Count; i++)
                if (lista[i] is T t)
                    return t;
            return null;
        }

        /// <summary>
        /// Filtra los comportamientos a las instancias de <typeparamref name="T"/>.
        /// Devuelve null si no queda ninguna, como Unity.
        /// </summary>
        private static T[]? FiltrarBehaviours<T>(System.Collections.Generic.List<StateMachineBehaviour> lista)
            where T : StateMachineBehaviour
        {
            if (lista is null || lista.Count == 0)
                return null;
            int n = 0;
            for (int i = 0; i < lista.Count; i++)
                if (lista[i] is T)
                    n++;
            if (n == 0)
                return null;
            var res = new T[n];
            int j = 0;
            for (int i = 0; i < lista.Count; i++)
                if (lista[i] is T t)
                    res[j++] = t;
            return res;
        }

        /// <summary>Pivote de pies activo (respaldo v1).</summary>
        public float feetPivotActive { get; set; }

        /// <summary>Posición del pivote (respaldo v1).</summary>
        public Vector3 pivotPosition => transform != null ? transform.position : Vector3.zero;

        /// <summary>Peso del pivote (respaldo v1).</summary>
        public float pivotWeight { get; set; }

        /// <summary>Posición del cuerpo (respaldo v1).</summary>
        public Vector3 bodyPosition
        {
            get => transform != null ? transform.position : Vector3.zero;
            set { }
        }

        /// <summary>Rotación del cuerpo (respaldo v1).</summary>
        public Quaternion bodyRotation
        {
            get => transform != null ? transform.rotation : Quaternion.identity;
            set { }
        }

        /// <summary>Si hay estado siguiente (respaldo v1).</summary>
        public bool HasState(int layerIndex, string stateName) => false;

        /// <summary>Nombre de capa (v1: Base Layer en 0).</summary>
        public string GetLayerName(int layerIndex)
        {
            var meta = RuntimeBridge.AnimatorMetadata(EntityId);
            if (meta is null || meta.Layers.Count == 0)
                return layerIndex == 0 ? "Base Layer" : "";
            for (int i = 0; i < meta.Layers.Count; i++)
                if (meta.Layers[i].Index == layerIndex)
                    return meta.Layers[i].Name;
            return "";
        }

        private readonly System.Collections.Generic.Dictionary<AvatarIKGoal, Quaternion> _ikRotaciones = new();
        private readonly System.Collections.Generic.Dictionary<AvatarIKGoal, float> _ikPesosRotacion = new();
        private readonly System.Collections.Generic.Dictionary<HumanBodyBones, Quaternion> _rotacionesHueso = new();

        /// <summary>Rotación IK del objetivo (respaldo local).</summary>
        public void SetIKRotation(AvatarIKGoal goal, Quaternion rotation) =>
            _ikRotaciones[goal] = rotation;

        /// <summary>Rotación IK guardada.</summary>
        public Quaternion GetIKRotation(AvatarIKGoal goal) =>
            _ikRotaciones.TryGetValue(goal, out var q) ? q : Quaternion.identity;

        /// <summary>Peso de rotación IK (respaldo local).</summary>
        public void SetIKRotationWeight(AvatarIKGoal goal, float value) =>
            _ikPesosRotacion[goal] = value;

        /// <summary>Rotación local de un hueso (respaldo local).</summary>
        public void SetBoneLocalRotation(HumanBodyBones humanBoneId, Quaternion rotation) =>
            _rotacionesHueso[humanBoneId] = rotation;

        /// <summary>Rotación local guardada de un hueso.</summary>
        public Quaternion GetBoneLocalRotation(HumanBodyBones humanBoneId) =>
            _rotacionesHueso.TryGetValue(humanBoneId, out var q) ? q : Quaternion.identity;

        /// <summary>
        /// Parámetros declarados por el controlador, en su orden. Cada
        /// nombre se registra en el mapa hash → nombre (ver
        /// <see cref="StringToHash"/>), así los fijadores por hash
        /// resuelven también hashes precalculados fuera del proceso
        /// (serializados en un prefab de Unity) sin que el script haya
        /// llamado antes a <see cref="StringToHash"/> con ese nombre.
        /// </summary>
        public AnimatorControllerParameter[] parameters
        {
            get
            {
                int n = RuntimeBridge.AnimatorParameterCount(EntityId);
                if (n <= 0)
                    return System.Array.Empty<AnimatorControllerParameter>();
                var lista = new System.Collections.Generic.List<AnimatorControllerParameter>(n);
                for (int i = 0; i < n; i++)
                {
                    if (RuntimeBridge.AnimatorParameterAt(EntityId, i, out string nombre, out int kind) != 0)
                        continue;
                    StringToHash(nombre);
                    lista.Add(new AnimatorControllerParameter
                    {
                        name = nombre,
                        type = (AnimatorControllerParameterType)kind,
                    });
                }
                return lista.ToArray();
            }
        }

        /// <summary>
        /// True si el rig es humanoide. v1: el motor no tiene sistema
        /// de avatar humanoide, así que siempre false.
        /// </summary>
        public bool isHuman => false;

        /// <summary>Escala humana del avatar (v1: 1).</summary>
        public float humanScale => 1f;

        /// <summary>
        /// Transform del hueso humanoide indicado, o null si el rig
        /// no lo tiene. v1: sin avatar humanoide en el motor,
        /// devuelve null siempre, como Unity con un rig genérico.
        /// </summary>
        public Transform? GetBoneTransform(HumanBodyBones humanBoneId) => null;

        // IK humanoide: respaldo local declarado, sin IK nativo
        // todavía (los pesos/posiciones se guardan y se leen).
        private readonly System.Collections.Generic.Dictionary<AvatarIKGoal, float> _ikPesos = new();
        private readonly System.Collections.Generic.Dictionary<AvatarIKGoal, Vector3> _ikPosiciones = new();

        /// <summary>Peso IK del objetivo (respaldo local v1).</summary>
        public void SetIKPositionWeight(AvatarIKGoal goal, float value) => _ikPesos[goal] = value;

        /// <summary>Peso IK del objetivo (respaldo local v1).</summary>
        public float GetIKPositionWeight(AvatarIKGoal goal) =>
            _ikPesos.TryGetValue(goal, out var v) ? v : 0f;

        /// <summary>Posición IK del objetivo (respaldo local v1).</summary>
        public void SetIKPosition(AvatarIKGoal goal, Vector3 goalPosition) =>
            _ikPosiciones[goal] = goalPosition;

        /// <summary>Posición IK del objetivo (respaldo local v1).</summary>
        public Vector3 GetIKPosition(AvatarIKGoal goal) =>
            _ikPosiciones.TryGetValue(goal, out var v) ? v : Vector3.zero;

        /// <summary>
        /// Reproduce el clip indicado en bucle desde el principio. Si el
        /// modelo no tiene un clip con ese nombre, el motor usa el primer
        /// clip del modelo.
        /// </summary>
        public void Play(string stateName)
        {
            int rc = RuntimeBridge.AnimatorPlay(EntityId, stateName);
            if (rc == 0)
            {
                CurrentClip = stateName;
                IsPlaying = true;
            }
            else
            {
                Debug.LogError($"[Animator] Play('{stateName}') devolvió {rc} en la entidad {EntityId}.");
            }
        }
        /// <summary>Fija un parámetro bool del controlador (true → 1, false → 0).</summary>
        public void SetBool(string name, bool value)
        {
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, name, 0, value ? 1f : 0f);
            if (rc != 0)
                Debug.LogError($"[Animator] SetBool('{name}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>Fija un parámetro float del controlador.</summary>
        public void SetFloat(string name, float value)
        {
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, name, 1, value);
            if (rc != 0)
                Debug.LogError($"[Animator] SetFloat('{name}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>Dispara un trigger del controlador (se consume al dispararse).</summary>
        public void SetTrigger(string name)
        {
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, name, 2, 1f);
            if (rc != 0)
                Debug.LogError($"[Animator] SetTrigger('{name}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Fija un parámetro entero del controlador. El motor guarda todos los
        /// parámetros como f32, así que el valor se envía convertido a float.
        /// </summary>
        public void SetInteger(string name, int value)
        {
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, name, 1, (float)value);
            if (rc != 0)
                Debug.LogError($"[Animator] SetInteger('{name}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Fija un parámetro bool por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y no hace nada.
        /// </summary>
        public void SetBool(int id, bool value)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(SetBool), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, nombre, 0, value ? 1f : 0f);
            if (rc != 0)
                Debug.LogError($"[Animator] SetBool({id} '{nombre}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Fija un parámetro float por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y no hace nada.
        /// </summary>
        public void SetFloat(int id, float value)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(SetFloat), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, nombre, 1, value);
            if (rc != 0)
                Debug.LogError($"[Animator] SetFloat({id} '{nombre}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Fija un parámetro entero por hash (ver <see cref="StringToHash"/>).
        /// El motor guarda todos los parámetros como f32, así que el valor se
        /// envía convertido a float. Si el hash no tiene nombre registrado o
        /// colisionó, avisa y no hace nada.
        /// </summary>
        /// <summary>Alias Unity de SetInteger por nombre.</summary>
        public void SetInt(string name, int value) => SetInteger(name, value);

        /// <summary>Alias Unity de SetInteger por id.</summary>
        public void SetInt(int id, int value) => SetInteger(id, value);

        public void SetInteger(int id, int value)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(SetInteger), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, nombre, 1, (float)value);
            if (rc != 0)
                Debug.LogError($"[Animator] SetInteger({id} '{nombre}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Dispara un trigger por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y no hace nada.
        /// </summary>
        public void SetTrigger(int id)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(SetTrigger), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorSetParam(EntityId, nombre, 2, 1f);
            if (rc != 0)
                Debug.LogError($"[Animator] SetTrigger({id} '{nombre}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Salta al estado/clip indicado con un fundido de <paramref name="fadeSeconds"/>.
        /// Con controlador lo resuelve la FSM; sin controlador es un crossfade libre.
        /// </summary>
        public void CrossFade(string stateName, float fadeSeconds)
        {
            int rc = RuntimeBridge.AnimatorCrossFade(EntityId, stateName, fadeSeconds);
            if (rc == 0)
            {
                CurrentClip = stateName;
                IsPlaying = true;
            }
            else
            {
                Debug.LogError($"[Animator] CrossFade('{stateName}') devolvió {rc} en la entidad {EntityId}.");
            }
        }

        /// <summary>
        /// Estado actual de la FSM. Sin controlador devuelve el clip en curso;
        /// si el puente no conoce nada, el clip aceptado por el último Play.
        /// </summary>
        public string GetCurrentState()
        {
            string state = RuntimeBridge.AnimatorCurrentState(EntityId);
            if (!string.IsNullOrEmpty(state))
                return state;
            return CurrentClip;
        }

        // Registro hash → nombre para resolver los fijadores por id.
        private static readonly Dictionary<int, string> _nombresPorHash = new();
        private static readonly HashSet<int> _hashesColisionados = new();
        private static readonly HashSet<string> _avisosHashEmitidos = new();
        private static readonly object _cerrojoRegistro = new();

        // Tabla CRC32 (IEEE 802.3, polinomio reflejado 0xEDB88320): el
        // mismo hash que usa Unity en Animator.StringToHash y
        // Shader.PropertyToID. Generada una vez; no es una constante
        // escrita a mano que pueda desincronizarse del algoritmo.
        private static readonly uint[] _tablaCrc32 = GenerarTablaCrc32();

        private static uint[] GenerarTablaCrc32()
        {
            var tabla = new uint[256];
            for (uint i = 0; i < 256; i++)
            {
                uint c = i;
                for (int k = 0; k < 8; k++)
                    c = (c & 1) != 0 ? 0xEDB88320u ^ (c >> 1) : c >> 1;
                tabla[i] = c;
            }
            return tabla;
        }

        /// <summary>
        /// Convierte un nombre de parámetro en su id entero con el CRC32
        /// de Unity (IEEE, bytes UTF-8, init/xorout 0xFFFFFFFF): un hash
        /// precalculado y serializado en un asset de Unity (p. ej. el
        /// campo de un script que guarda <c>Animator.StringToHash("Draw")</c>
        /// desde el editor) vale lo mismo aquí. Antes era FNV-1a y esos
        /// hashes nunca resolvían. Registra el par hash → nombre para los
        /// fijadores por id; si dos nombres distintos dan el mismo hash,
        /// se conserva el primero, el hash queda marcado como
        /// colisionado y se avisa una vez. Con nombre nulo o vacío
        /// devuelve 0 y no registra nada, como Unity (0 es el hash de
        /// «sin nombre», no un parámetro válido).
        /// Vectores conocidos: "" → 0, "123456789" → 0xCBF43926,
        /// "Idle" → 2081823275, "Draw" → -792718799.
        /// </summary>
        public static int StringToHash(string name)
        {
            if (string.IsNullOrEmpty(name))
                return 0;

            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
            uint crc = 0xFFFFFFFFu;
            foreach (byte b in bytes)
                crc = _tablaCrc32[(crc ^ b) & 0xFF] ^ (crc >> 8);
            int id = unchecked((int)(crc ^ 0xFFFFFFFFu));

            string? previo = null;
            lock (_cerrojoRegistro)
            {
                if (_nombresPorHash.TryGetValue(id, out string? registrado))
                {
                    if (!string.Equals(registrado, name, StringComparison.Ordinal))
                    {
                        // El aviso salta solo la primera vez que se detecta
                        // la colisión: el corpus recalcula sus hashes en cada
                        // carga y repetirlo en cada llamada sería ruido.
                        if (_hashesColisionados.Add(id))
                            previo = registrado;
                    }
                }
                else
                {
                    _nombresPorHash.Add(id, name);
                }
            }

            if (previo != null)
                Debug.LogWarning($"[Animator] StringToHash: colisión de hash {id} entre '{previo}' y '{name}'; los fijadores por id ignorarán este hash.");

            return id;
        }

        /// <summary>
        /// Resuelve el nombre registrado para un hash de <see cref="StringToHash"/>.
        /// Devuelve false (y <paramref name="nombre"/> = null) si el hash no está
        /// registrado o colisionó.
        /// </summary>
        internal static bool TryResolverNombreParametro(int hash, out string? nombre)
        {
            lock (_cerrojoRegistro)
            {
                if (!_hashesColisionados.Contains(hash) && _nombresPorHash.TryGetValue(hash, out string? registrado))
                {
                    nombre = registrado;
                    return true;
                }
            }
            nombre = null;
            return false;
        }

        // Conteo de parámetros con el que se sembró el registro por
        // última vez en este Animator (-1 = nunca). Si el controlador
        // cambia de conteo se vuelve a sembrar.
        private int _conteoSemillaHash = -1;

        /// <summary>
        /// Resuelve un hash a nombre para los fijadores por id de ESTE
        /// Animator. Si el registro global no lo conoce (hash
        /// precalculado serializado que nadie pasó por
        /// <see cref="StringToHash"/> en este proceso), siembra el
        /// registro con los nombres de parámetro que declara el
        /// controlador de esta entidad y reintenta: el mecanismo es el
        /// de Unity, donde el hash identifica el parámetro del
        /// controlador sin necesidad de registrar el nombre antes.
        /// El hash 0 (campo serializado sin inicializar, hash de
        /// nombre vacío) no resuelve nunca: no es un parámetro.
        /// </summary>
        private bool ResolverNombreHash(int id, out string? nombre)
        {
            if (id != 0 && TryResolverNombreParametro(id, out nombre))
                return true;
            nombre = null;
            if (id == 0)
                return false;

            int n = RuntimeBridge.AnimatorParameterCount(EntityId);
            if (n > 0 && n != _conteoSemillaHash)
            {
                _conteoSemillaHash = n;
                for (int i = 0; i < n; i++)
                {
                    if (RuntimeBridge.AnimatorParameterAt(EntityId, i, out string parametro, out _) == 0)
                        StringToHash(parametro);
                }
                return TryResolverNombreParametro(id, out nombre);
            }
            return false;
        }

        /// <summary>
        /// Avisa UNA vez por (método, hash) de un hash que no resuelve a
        /// ningún parámetro y se ignora. Antes cada llamada avisaba: un
        /// trigger de draw con el hash sin resolver llenaba la consola
        /// en cada desenfunde. El 0 se nombra como lo que es: un campo
        /// serializado sin inicializar (hash del nombre vacío), que en
        /// Unity tampoco dispara ningún parámetro.
        /// </summary>
        private void AvisarHashSinNombre(string metodo, int id)
        {
            lock (_cerrojoRegistro)
            {
                if (!_avisosHashEmitidos.Add(metodo + ":" + id))
                    return;
            }
            if (id == 0)
                Debug.LogWarning($"[Animator] {metodo}(0): hash 0 (campo sin inicializar o nombre vacío) en la entidad {EntityId}; se ignora. Este aviso sale una sola vez.");
            else
                Debug.LogWarning($"[Animator] {metodo}({id}): hash sin nombre registrado ni parámetro del controlador con ese hash, o con colisión, en la entidad {EntityId}; se ignora. Este aviso sale una sola vez.");
        }


        // ---------------------------------------------------------------
        // Lectores de parámetros (PE-2)
        // ---------------------------------------------------------------

        /// <summary>
        /// Lee un parámetro float del controlador. Si el parámetro no existe
        /// o el puente no está conectado, avisa y devuelve 0.
        /// </summary>
        public float GetFloat(string name) => LeerParametro(nameof(GetFloat), name);

        /// <summary>
        /// Lee un parámetro float por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y devuelve 0.
        /// </summary>
        public float GetFloat(int id) => LeerParametro(nameof(GetFloat), id);

        /// <summary>
        /// Lee un parámetro entero del controlador. El motor guarda todos los
        /// parámetros como f32; el valor se trunca a int (exacto hasta 2^24).
        /// Si el parámetro no existe, avisa y devuelve 0.
        /// </summary>
        public int GetInteger(string name) => (int)LeerParametro(nameof(GetInteger), name);

        /// <summary>
        /// Lee un parámetro entero por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y devuelve 0.
        /// </summary>
        public int GetInteger(int id) => (int)LeerParametro(nameof(GetInteger), id);

        /// <summary>
        /// Lee un parámetro bool del controlador (true si el valor guardado no
        /// es 0). Si el parámetro no existe, avisa y devuelve false.
        /// </summary>
        public bool GetBool(string name) => LeerParametro(nameof(GetBool), name) != 0f;

        /// <summary>
        /// Lee un parámetro bool por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y devuelve false.
        /// </summary>
        public bool GetBool(int id) => LeerParametro(nameof(GetBool), id) != 0f;

        /// <summary>
        /// Fija un parámetro vector (API obsoleta en Unity, viva en
        /// paquetes importados). El controlador no declara vectores
        /// (el enum de tipos no tiene vector), así que el valor vive
        /// en el almacén vector nativo de la entidad, como los
        /// escalares viven en el suyo. Registra el nombre para que
        /// la forma por hash resuelva.
        /// </summary>
        public void SetVector(string name, Vector3 value)
        {
            StringToHash(name);
            int rc = RuntimeBridge.AnimatorSetVector(EntityId, name, value.x, value.y, value.z);
            if (rc != 0)
                Debug.LogError($"[Animator] SetVector('{name}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>Fija un parámetro vector por hash (ver <see cref="StringToHash"/>).</summary>
        public void SetVector(int id, Vector3 value)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(SetVector), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorSetVector(EntityId, nombre, value.x, value.y, value.z);
            if (rc != 0)
                Debug.LogError($"[Animator] SetVector({id} '{nombre}') devolvió {rc} en la entidad {EntityId}.");
        }

        /// <summary>
        /// Lee un parámetro vector; si nunca se fijó, avisa y
        /// devuelve <see cref="Vector3.zero"/>, como Unity con un
        /// parámetro inexistente.
        /// </summary>
        public Vector3 GetVector(string name)
        {
            StringToHash(name);
            int rc = RuntimeBridge.AnimatorGetVector(EntityId, name,
                out float x, out float y, out float z);
            if (rc == 0)
                return new Vector3(x, y, z);
            Debug.LogWarning($"[Animator] GetVector('{name}') devolvió {rc} en la entidad {EntityId}; se devuelve Vector3.zero.");
            return Vector3.zero;
        }

        /// <summary>Lee un parámetro vector por hash (ver <see cref="StringToHash"/>).</summary>
        public Vector3 GetVector(int id)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(GetVector), id);
                return Vector3.zero;
            }
            int rc = RuntimeBridge.AnimatorGetVector(EntityId, nombre,
                out float x, out float y, out float z);
            if (rc == 0)
                return new Vector3(x, y, z);
            Debug.LogWarning($"[Animator] GetVector({id} '{nombre}') devolvió {rc} en la entidad {EntityId}; se devuelve Vector3.zero.");
            return Vector3.zero;
        }

        /// <summary>
        /// Número de parámetros declarados por el controlador (0 sin
        /// controlador o si el puente no está conectado).
        /// </summary>
        public int parameterCount
        {
            get
            {
                int n = RuntimeBridge.AnimatorParameterCount(EntityId);
                if (n < 0)
                {
                    Debug.LogWarning($"[Animator] parameterCount devolvió {n} en la entidad {EntityId}; se usa 0.");
                    return 0;
                }
                return n;
            }
        }

        /// <summary>
        /// Parámetro declarado en la posición <paramref name="index"/>, en el
        /// orden del controlador. Lanza <see cref="ArgumentOutOfRangeException"/>
        /// si el índice está fuera de rango.
        /// </summary>
        public AnimatorControllerParameter GetParameter(int index)
        {
            int rc = RuntimeBridge.AnimatorParameterAt(EntityId, index, out string nombre, out int kind);
            if (rc != 0)
            {
                if (rc != -1)
                    Debug.LogWarning($"[Animator] GetParameter({index}) devolvió {rc} en la entidad {EntityId}.");
                throw new ArgumentOutOfRangeException(nameof(index), index,
                    $"[Animator] GetParameter({index}): índice fuera de rango en la entidad {EntityId}.");
            }
            return new AnimatorControllerParameter
            {
                name = nombre,
                type = (AnimatorControllerParameterType)kind,
            };
        }

        /// <summary>
        /// Pone a 0 un trigger del controlador. Si el parámetro no existe,
        /// avisa y no hace nada (no se inserta).
        /// </summary>
        public void ResetTrigger(string name)
        {
            int rc = RuntimeBridge.AnimatorResetTrigger(EntityId, name);
            if (rc != 0)
                Debug.LogWarning($"[Animator] ResetTrigger('{name}') devolvió {rc} en la entidad {EntityId}; se ignora.");
        }

        /// <summary>
        /// Pone a 0 un trigger por hash (ver <see cref="StringToHash"/>).
        /// Si el hash no tiene nombre registrado o colisionó, avisa y no hace nada.
        /// </summary>
        public void ResetTrigger(int id)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(ResetTrigger), id);
                return;
            }
            int rc = RuntimeBridge.AnimatorResetTrigger(EntityId, nombre);
            if (rc != 0)
                Debug.LogWarning($"[Animator] ResetTrigger({id} '{nombre}') devolvió {rc} en la entidad {EntityId}; se ignora.");
        }

        // Lee el f32 del almacén nativo; con error avisa y devuelve 0.
        private float LeerParametro(string metodo, string name)
        {
            int rc = RuntimeBridge.AnimatorGetParam(EntityId, name, out float valor);
            if (rc == 0)
                return valor;
            Debug.LogWarning($"[Animator] {metodo}('{name}') devolvió {rc} en la entidad {EntityId}; se devuelve el valor por defecto.");
            return 0f;
        }

        // Igual que LeerParametro(string, string), resolviendo antes el hash.
        private float LeerParametro(string metodo, int id)
        {
            if (!ResolverNombreHash(id, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(metodo, id);
                return 0f;
            }
            int rc = RuntimeBridge.AnimatorGetParam(EntityId, nombre, out float valor);
            if (rc == 0)
                return valor;
            Debug.LogWarning($"[Animator] {metodo}({id} '{nombre}') devolvió {rc} en la entidad {EntityId}; se devuelve el valor por defecto.");
            return 0f;
        }

        // ---------------------------------------------------------------
        // Información de estado (PE-3). La capa se ignora en v1.
        // ---------------------------------------------------------------

        /// <summary>
        /// Información del estado actual. Durante una transición es el estado
        /// de ORIGEN; sin transición, el estado en curso. Si el puente no
        /// responde, avisa y devuelve el valor vacío.
        /// <para>
        /// Deuda v1: las capas del controlador se aplanan en una sola máquina,
        /// así que <paramref name="layerIndex"/> no selecciona otra máquina. El
        /// layerIndex real de cada estado viaja en los callbacks y en
        /// <see cref="GetBehaviours{T}(int, int)"/>.
        /// </para>
        /// </summary>
        public AnimatorStateInfo GetCurrentAnimatorStateInfo(int layerIndex)
        {
            if (!LeerNombresEstado(nameof(GetCurrentAnimatorStateInfo), out string actual, out string origen)
                || !LeerRelojes(nameof(GetCurrentAnimatorStateInfo), out var t))
                return default;

            if (EnTransicion(t.InTransition, t.FadeDuration) && origen.Length > 0)
                return ConstruirEstado(origen, Normalizar(t.FadeFromTime, t.FadeFromDuration));
            return ConstruirEstado(actual, Normalizar(t.StateTime, t.StateDuration));
        }

        /// <summary>
        /// Información del estado siguiente. Durante una transición es el
        /// estado de DESTINO; sin transición coincide con el estado actual.
        /// <para>
        /// Deuda v1: las capas del controlador se aplanan en una sola máquina,
        /// así que <paramref name="layerIndex"/> no selecciona otra máquina. El
        /// layerIndex real de cada estado viaja en los callbacks y en
        /// <see cref="GetBehaviours{T}(int, int)"/>.
        /// </para>
        /// </summary>
        public AnimatorStateInfo GetNextAnimatorStateInfo(int layerIndex)
        {
            if (!LeerNombresEstado(nameof(GetNextAnimatorStateInfo), out string actual, out _)
                || !LeerRelojes(nameof(GetNextAnimatorStateInfo), out var t))
                return default;

            return ConstruirEstado(actual, Normalizar(t.StateTime, t.StateDuration));
        }

        /// <summary>
        /// Construye la información del estado indicado combinando el tiempo
        /// normalizado con los metadatos del controlador (si los hay y el
        /// estado aparece en ellos). Sin metadato se conserva el respaldo v1.
        /// </summary>
        private AnimatorStateInfo ConstruirEstado(string nombre, float normalizedTime)
        {
            var meta = RuntimeBridge.AnimatorMetadata(EntityId);
            if (meta is not null)
            {
                for (int i = 0; i < meta.States.Count; i++)
                {
                    var estado = meta.States[i];
                    if (estado.Name == nombre)
                        return new AnimatorStateInfo(
                            estado.FullPathHash,
                            estado.ShortNameHash,
                            estado.TagHash,
                            normalizedTime,
                            estado.Length,
                            estado.Speed);
                }
            }
            return new AnimatorStateInfo(StringToHash(nombre), normalizedTime);
        }

        /// <summary>
        /// Información de la transición en curso (duración en segundos y
        /// avance normalizado). Sin transición devuelve el valor vacío. La
        /// capa se ignora en v1.
        /// </summary>
        public AnimatorTransitionInfo GetAnimatorTransitionInfo(int layerIndex)
        {
            if (!LeerRelojes(nameof(GetAnimatorTransitionInfo), out var t))
                return default;
            if (!EnTransicion(t.InTransition, t.FadeDuration))
                return default;
            return new AnimatorTransitionInfo(t.FadeDuration, Normalizar(t.FadeElapsed, t.FadeDuration));
        }

        /// <summary>
        /// True si hay un fundido en curso. Un fundido instantáneo no cuenta
        /// como transición. La capa se ignora en v1.
        /// </summary>
        public bool IsInTransition(int layerIndex)
        {
            return LeerRelojes(nameof(IsInTransition), out var t)
                && EnTransicion(t.InTransition, t.FadeDuration);
        }

        private bool LeerNombresEstado(string metodo, out string actual, out string origen)
        {
            int rc = RuntimeBridge.AnimatorStateNames(EntityId, out actual, out origen);
            if (rc == 0)
            {
                // Sembrar el registro con los estados conocidos: un
                // Play(hashDelEstadoActual) serializado resuelve sin
                // que el script haya llamado a StringToHash antes.
                if (actual.Length > 0) StringToHash(actual);
                if (origen.Length > 0) StringToHash(origen);
                return true;
            }
            Debug.LogWarning($"[Animator] {metodo}: el puente devolvió {rc} en la entidad {EntityId}; se devuelve el valor vacío.");
            return false;
        }

        private bool LeerRelojes(
            string metodo,
            out (float StateTime, float StateDuration, float FadeFromTime, float FadeFromDuration, bool InTransition, float FadeDuration, float FadeElapsed) relojes)
        {
            int rc = RuntimeBridge.AnimatorStateTimes(EntityId, out relojes);
            if (rc == 0)
                return true;
            Debug.LogWarning($"[Animator] {metodo}: el puente devolvió {rc} en la entidad {EntityId}; se devuelve el valor vacío.");
            return false;
        }

        private static bool EnTransicion(bool enFundido, float duracionFundido) => enFundido && duracionFundido > 0f;

        // Regla duración-0: toda normalización con duración 0 devuelve 0.
        private static float Normalizar(float tiempo, float duracion) => duracion > 0f ? tiempo / duracion : 0f;

        // ---------------------------------------------------------------
        // Capas (PE-4, modelo local v1: una sola capa)
        // ---------------------------------------------------------------

        // Peso de la capa base. Limitación v1: el motor no tiene capas, así
        // que este valor no llega al animador nativo.
        private float _pesoCapaBase = 1f;

        /// <summary>
        /// Número de capas: 1 si la entidad tiene controlador y 0 si no. El
        /// animador nativo no tiene capas; la base es la única.
        /// </summary>
        public int layerCount
        {
            get
            {
                var meta = RuntimeBridge.AnimatorMetadata(EntityId);
                if (meta is not null)
                    return meta.Layers.Count > 0 ? meta.Layers.Count : 1;
                int rc = RuntimeBridge.AnimatorHasController(EntityId);
                if (rc < 0)
                {
                    Debug.LogWarning($"[Animator] layerCount devolvió {rc} en la entidad {EntityId}; se usa 0.");
                    return 0;
                }
                return rc == 1 ? 1 : 0;
            }
        }

        /// <summary>
        /// Peso de la capa indicada. La capa 0 devuelve el peso guardado
        /// (1 por defecto); cualquier otra avisa y devuelve 0.
        /// </summary>
        public float GetLayerWeight(int layerIndex)
        {
            if (layerIndex == 0)
                return _pesoCapaBase;
            Debug.LogWarning($"[Animator] GetLayerWeight({layerIndex}): capa inexistente en la entidad {EntityId}; se devuelve 0.");
            return 0f;
        }

        /// <summary>
        /// Fija el peso de la capa indicada. Solo la capa 0 guarda el valor;
        /// cualquier otra avisa y no hace nada. Limitación v1: el peso no
        /// llega al motor, que no tiene capas.
        /// </summary>
        public void SetLayerWeight(int layerIndex, float weight)
        {
            if (layerIndex != 0)
            {
                Debug.LogWarning($"[Animator] SetLayerWeight({layerIndex}): capa inexistente en la entidad {EntityId}; se ignora.");
                return;
            }
            _pesoCapaBase = weight;
        }

        /// <summary>
        /// Reproduce el estado indicado por hash (ver <see cref="StringToHash"/>)
        /// con el Play por nombre. Limitación v1: la capa y el tiempo de inicio
        /// se ignoran. Si el hash no tiene nombre registrado o colisionó, avisa
        /// y no hace nada.
        /// </summary>
        public void Play(int stateNameHash) => Play(stateNameHash, -1, 0f);
        public void Play(int stateNameHash, int layer) => Play(stateNameHash, layer, 0f);
        public void Play(string stateName, int layer) => Play(stateName);
        public void Play(string stateName, int layer, float normalizedTime) => Play(stateName);

        public void Play(int stateNameHash, int layer, float normalizedTime)
        {
            if (normalizedTime != 0f)
                Debug.LogWarning($"[Animator] Play({stateNameHash}, {layer}, {normalizedTime}): el tiempo de inicio se ignora en v1 (el motor no lo soporta aún).");
            if (!ResolverNombreHash(stateNameHash, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(Play), stateNameHash);
                return;
            }
            Play(nombre);
        }

        /// <summary>
        /// Salta con fundido al estado indicado por hash (ver
        /// <see cref="StringToHash"/>) con el CrossFade por nombre. Limitación
        /// v1: la capa y el desfase de tiempo se ignoran, y la duración se
        /// trata en segundos como en <see cref="CrossFade(string, float)"/>.
        /// Si el hash no tiene nombre registrado o colisionó, avisa y no hace nada.
        /// </summary>
        public void CrossFade(int stateHashName, float normalizedTransitionDuration, int layer, float normalizedTimeOffset)
        {
            if (normalizedTimeOffset != 0f)
                Debug.LogWarning($"[Animator] CrossFade({stateHashName}, {normalizedTransitionDuration}, {layer}, {normalizedTimeOffset}): el desfase de tiempo se ignora en v1 (el motor no lo soporta aún).");
            if (!ResolverNombreHash(stateHashName, out string? nombre) || nombre is null)
            {
                AvisarHashSinNombre(nameof(CrossFade), stateHashName);
                return;
            }
            CrossFade(nombre, normalizedTransitionDuration);
        }
    }


    /// <summary>
    /// Parámetro declarado por el controlador de un <see cref="Animator"/>
    /// (ver <see cref="Animator.GetParameter"/>). <see cref="nameHash"/> se
    /// calcula de <see cref="name"/> con <see cref="Animator.StringToHash"/>,
    /// que además registra el nombre para los fijadores por hash.
    /// </summary>
    public class AnimatorControllerParameter
    {
        /// <summary>Nombre del parámetro.</summary>
        public string name { get; set; } = "";

        /// <summary>Hash del nombre (<see cref="Animator.StringToHash"/>).</summary>
        public int nameHash => Animator.StringToHash(name);

        /// <summary>Tipo del parámetro según la declaración del controlador.</summary>
        public AnimatorControllerParameterType type { get; set; }
    }

    /// <summary>
    /// Información de un estado de la máquina de animación. <see cref="fullPathHash"/>
    /// es el hash de la ruta completa (capa.sub.estado), como en Unity, y
    /// <see cref="shortNameHash"/> el del nombre corto del estado. El valor por
    /// defecto (todo a cero) indica que no hay información.
    /// </summary>
    public struct AnimatorStateInfo
    {
        internal AnimatorStateInfo(int fullPathHash, float normalizedTime)
            : this(fullPathHash, fullPathHash, 0, normalizedTime, 0f, 1f)
        {
        }

        internal AnimatorStateInfo(int fullPathHash, int shortNameHash, int tagHash, float normalizedTime, float length, float speed)
        {
            this.fullPathHash = fullPathHash;
            this.shortNameHash = shortNameHash;
            this.tagHash = tagHash;
            this.normalizedTime = normalizedTime;
            this.length = length;
            this.speed = speed;
        }

        /// <summary>Hash de la ruta completa del estado (capa.sub.estado).</summary>
        public int fullPathHash { get; }

        /// <summary>Hash del nombre corto del estado (sin capa ni sub-máquinas).</summary>
        public int shortNameHash { get; }

        /// <summary>Hash de la etiqueta del estado (0 si no tiene).</summary>
        public int tagHash { get; }

        /// <summary>
        /// Tiempo del estado dividido por la duración de su clip (la parte
        /// entera cuenta los bucles). Con duración 0 o desconocida vale 0.
        /// </summary>
        public float normalizedTime { get; }

        /// <summary>Duración del clip del estado, en segundos (0 si se desconoce).</summary>
        public float length { get; }

        /// <summary>Velocidad del estado (1 por defecto).</summary>
        public float speed { get; }

        /// <summary>
        /// Si el estado corresponde al nombre indicado. Como en Unity se acepta
        /// tanto el nombre corto como la ruta completa.
        /// </summary>
        public bool IsName(string name)
        {
            int hash = Animator.StringToHash(name);
            return hash == shortNameHash || hash == fullPathHash;
        }

        /// <summary>
        /// Si el estado lleva la etiqueta indicada. Como en Unity, la etiqueta
        /// vacía casa con un estado sin etiqueta (tagHash 0).
        /// </summary>
        public bool IsTag(string tag) => Animator.StringToHash(tag) == tagHash;
    }

    /// <summary>
    /// Información de la transición (fundido) en curso. El valor por defecto
    /// (todo a cero) indica que no hay transición.
    /// </summary>
    public struct AnimatorTransitionInfo
    {
        internal AnimatorTransitionInfo(float duration, float normalizedTime)
        {
            this.duration = duration;
            this.normalizedTime = normalizedTime;
        }

        /// <summary>Duración total del fundido, en segundos.</summary>
        public float duration { get; }

        /// <summary>Avance del fundido entre 0 y 1 (0 si la duración es 0).</summary>
        public float normalizedTime { get; }
    }

    /// <summary>
    /// Publicación de valores globales para los shaders de grafo. Los
    /// grafos leen valores globales con nombre (nodo «Global») compartidos
    /// por todos los materiales de grafo. Canales del motor (reservados,
    /// no se pueden escribir con SetGlobal*): <c>Time</c> (segundos desde
    /// el arranque, lo alimenta el motor cada frame),
    /// <c>InteractionPoint</c>/<c>InteractionShape</c> (el punto de
    /// interacción que leen los grafos con el nodo «Punto de interacción»
    /// — la posición de un intruso (una barca, el jugador) y la FORMA de
    /// su huella: un disco de radio dado con
    /// <see cref="SetInteractionPoint"/> o la caja de su collider en
    /// planta con <see cref="SetInteractionBox"/> — para que materiales
    /// como el agua reaccionen a su paso abrazando su forma real, no un
    /// círculo genérico). Globales de usuario: float, Vector3 y Color,
    /// hasta 64 a la vez. Un global que nadie ha publicado lee cero. Los
    /// valores persisten hasta que se sobrescriben o se llama a
    /// <see cref="ClearGlobal"/>: basta publicarlos una vez si no
    /// cambian, o cada frame si animan. Los errores (nombre reservado o
    /// inválido, valor no finito, colisión de ranura) se reportan con
    /// Debug.LogError y la escritura se descarta. Las texturas globales
    /// (<see cref="SetGlobalTexture"/>) se identifican por modelo GLB e
    /// índice de imagen; sin publicar o tras ClearGlobal se leen blancas.
    /// </summary>
    public class Shader : Object
    {
        /// <summary>Busca un shader por nombre (v1: envoltorio con el nombre).</summary>
        public static Shader? Find(string name) =>
            string.IsNullOrEmpty(name) ? null : new Shader { name = name };

        /// <summary>Id de una propiedad por nombre (hash estable).</summary>
        public static int PropertyToID(string name) => Animator.StringToHash(name);

        /// <summary>Si el shader está soportado (v1: true).</summary>
        public bool isSupported => true;

        /// <summary>LOD máximo del shader (respaldo v1).</summary>
        public int maximumLOD { get; set; }

        /// <summary>LOD máximo global (respaldo v1).</summary>
        public static int globalMaximumLOD { get; set; }

        /// <summary>Activa una keyword global (respaldo v1).</summary>
        public static void EnableKeyword(string keyword) { }

        /// <summary>Desactiva una keyword global (respaldo v1).</summary>
        public static void DisableKeyword(string keyword) { }

        /// <summary>Publica un global entero (respaldo: como float).</summary>
        public static void SetGlobalInt(string name, int value) => SetGlobalFloat(name, value);

        /// <summary>
        /// Publica el punto de interacción de este frame con huella
        /// ESFÉRICA: un disco del radio dado alrededor de la posición.
        /// Hay que llamarlo cada frame mientras el objeto interactúa
        /// (normalmente desde su Update): al cambiar de escena el motor
        /// lo limpia solo; si el publicador desaparece sin limpiar, el
        /// último valor publicado queda fijado. Si el objeto tiene forma
        /// de caja, publica su huella con
        /// <see cref="SetInteractionBox"/> en su lugar: el último que
        /// publica define la forma activa.
        /// </summary>
        public static void SetInteractionPoint(Vector3 position, float radius)
        {
            RuntimeBridge.SetInteractionPoint(position.x, position.y, position.z, radius);
        }

        /// <summary>
        /// Publica la interacción de este frame con huella de CAJA en
        /// planta (XZ): la del collider del objeto proyectado al suelo.
        /// <paramref name="halfX"/> y <paramref name="halfZ"/> son los
        /// semiejes de la caja en su marco local (halfX a lo largo de su
        /// eje X, halfZ a lo largo de su eje Z) y
        /// <paramref name="yawRadians"/> su rotación Y en radianes. La
        /// misma disciplina que la esférica: cada frame desde el Update,
        /// el motor lo limpia al cambiar de escena y el último que
        /// publica define la forma activa.
        /// </summary>
        public static void SetInteractionBox(Vector3 center, float halfX, float halfZ, float yawRadians)
        {
            RuntimeBridge.SetInteractionBox(center.x, center.y, center.z, halfX, halfZ, yawRadians);
        }

        /// <summary>
        /// Deja de publicar: el punto vuelve a su valor inactivo y los
        /// grafos que lo leen se comportan como si nadie interactuara.
        /// </summary>
        public static void ClearInteractionPoint()
        {
            RuntimeBridge.ClearInteractionPoint();
        }

        /// <summary>Publica un global float (el grafo lo lee como Float).</summary>
        public static void SetGlobalFloat(string name, float value)
        {
            Report("SetGlobalFloat", name, RuntimeBridge.SetGlobalFloat(name, value));
        }

        /// <summary>Publica un global Vector3 (el grafo lo lee como Vec3).</summary>
        public static void SetGlobalVector(string name, Vector3 value)
        {
            Report("SetGlobalVector", name, RuntimeBridge.SetGlobalVector(name, value.x, value.y, value.z));
        }

        /// <summary>Publica un global Color RGBA sin conversión de espacio (el grafo lo lee como Vec4).</summary>
        public static void SetGlobalColor(string name, Color value)
        {
            Report("SetGlobalColor", name, RuntimeBridge.SetGlobalColor(name, value.r, value.g, value.b, value.a));
        }

        /// <summary>
        /// Publica una textura global por nombre: <paramref name="model"/> es el
        /// nombre del modelo GLB cargado e <paramref name="image"/> el índice de
        /// imagen dentro de él (como las texturas de propiedad). El grafo la
        /// muestrea con su nodo Global (entrada UV → vec4). Si el modelo aún no
        /// está cargado se lee blanca hasta que cargue.
        /// </summary>
        public static void SetGlobalTexture(string name, string model, int image = 0)
        {
            Report("SetGlobalTexture", name, RuntimeBridge.SetGlobalTexture(name, model, image));
        }

        /// <summary>Devuelve el global a cero (o la textura a la de defecto) y libera su ranura. Limpiar uno no publicado no hace nada.</summary>
        public static void ClearGlobal(string name)
        {
            Report("ClearGlobal", name, RuntimeBridge.ClearGlobal(name));
        }

        // Traduce los códigos del registro Rust (la validación vive solo allí).
        private static void Report(string method, string name, int status)
        {
            switch (status)
            {
                case 0: return;
                case 1: Debug.LogError($"Shader.{method}: '{name}' es un global reservado del motor."); return;
                case 2: Debug.LogError($"Shader.{method}: nombre de global inválido '{name}'."); return;
                case 3: Debug.LogError($"Shader.{method}: valor no finito para '{name}'; descartado."); return;
                case 4: Debug.LogError($"Shader.{method}: '{name}' colisiona con otro global en su ranura; renómbralo."); return;
                case 5: Debug.LogError($"Shader.{method}: '{name}' no referencia ninguna textura (modelo nulo o vacío, o índice de imagen negativo)."); return;
                case -2: Debug.LogError($"Shader.{method}: nombre nulo."); return;
                case -4: Debug.LogError($"Shader.{method}: el puente de globales no está conectado (motor desactualizado)."); return;
                default: Debug.LogError($"Shader.{method}: error {status} en '{name}'."); return;
            }
        }
    }

    public struct Rect
    {
        public float x;
        public float y;
        public float width;
        public float height;

        public Rect(float x, float y, float width, float height)
        {
            this.x = x;
            this.y = y;
            this.width = width;
            this.height = height;
        }

        public Rect(Vector2 position, Vector2 size)
        {
            x = position.x;
            y = position.y;
            width = size.x;
            height = size.y;
        }

        public Rect(Rect source)
        {
            x = source.x;
            y = source.y;
            width = source.width;
            height = source.height;
        }

        public static Rect zero => new(0f, 0f, 0f, 0f);
        public static Rect one => new(0f, 0f, 1f, 1f);

        /// <summary>Coordenada mínima en X. Al asignarla se conserva xMax y se ajusta width.</summary>
        public float xMin
        {
            get { return x; }
            set
            {
                float oldxmax = xMax;
                x = value;
                width = oldxmax - x;
            }
        }

        /// <summary>Coordenada máxima en X. Al asignarla se conserva x y se ajusta width.</summary>
        public float xMax
        {
            get { return x + width; }
            set { width = value - x; }
        }

        /// <summary>Coordenada mínima en Y. Al asignarla se conserva yMax y se ajusta height.</summary>
        public float yMin
        {
            get { return y; }
            set
            {
                float oldymax = yMax;
                y = value;
                height = oldymax - y;
            }
        }

        /// <summary>Coordenada máxima en Y. Al asignarla se conserva y y se ajusta height.</summary>
        public float yMax
        {
            get { return y + height; }
            set { height = value - y; }
        }

        /// <summary>Centro del rectángulo. Al asignarlo se conserva el tamaño.</summary>
        public Vector2 center
        {
            get { return new Vector2(x + width * 0.5f, y + height * 0.5f); }
            set
            {
                x = value.x - width * 0.5f;
                y = value.y - height * 0.5f;
            }
        }

        /// <summary>Tamaño del rectángulo como (width, height).</summary>
        public Vector2 size
        {
            get { return new Vector2(width, height); }
            set
            {
                width = value.x;
                height = value.y;
            }
        }

        /// <summary>Posición de la esquina mínima. Al asignarla se conserva el tamaño.</summary>
        public Vector2 position
        {
            get { return new Vector2(x, y); }
            set
            {
                x = value.x;
                y = value.y;
            }
        }

        /// <summary>Esquina mínima del rectángulo. Al asignarla se conservan las esquinas máximas.</summary>
        public Vector2 min
        {
            get { return new Vector2(xMin, yMin); }
            set
            {
                xMin = value.x;
                yMin = value.y;
            }
        }

        /// <summary>Esquina máxima del rectángulo. Al asignarla se conservan las esquinas mínimas.</summary>
        public Vector2 max
        {
            get { return new Vector2(xMax, yMax); }
            set
            {
                xMax = value.x;
                yMax = value.y;
            }
        }

        /// <summary>Configura posición y tamaño del rectángulo.</summary>
        public void Set(float x, float y, float width, float height)
        {
            this.x = x;
            this.y = y;
            this.width = width;
            this.height = height;
        }

        /// <summary>Indica si el punto 2D está dentro del rectángulo. Incluye el borde mínimo y excluye el máximo.</summary>
        public bool Contains(Vector2 point)
        {
            return point.x >= xMin && point.x < xMax && point.y >= yMin && point.y < yMax;
        }

        /// <summary>Indica si el punto 3D está dentro del rectángulo, ignorando z.</summary>
        public bool Contains(Vector3 point)
        {
            return Contains(new Vector2(point.x, point.y));
        }

        /// <summary>Indica si este rectángulo se solapa con otro.</summary>
        public bool Overlaps(Rect other)
        {
            return other.xMax > xMin &&
                   other.xMin < xMax &&
                   other.yMax > yMin &&
                   other.yMin < yMax;
        }

        /// <summary>Indica si hay solapamiento, ordenando primero los rectángulos si allowInverse es true.</summary>
        public bool Overlaps(Rect other, bool allowInverse)
        {
            if (allowInverse)
            {
                return OrderMinMax(this).Overlaps(OrderMinMax(other));
            }

            return Overlaps(other);
        }

        // Normaliza rectángulos con width/height negativos para que min y max queden ordenados.
        private static Rect OrderMinMax(Rect rect)
        {
            if (rect.xMin > rect.xMax)
            {
                float min = rect.xMax;
                float max = rect.xMin;
                rect.xMin = min;
                rect.xMax = max;
            }

            if (rect.yMin > rect.yMax)
            {
                float min = rect.yMax;
                float max = rect.yMin;
                rect.yMin = min;
                rect.yMax = max;
            }

            return rect;
        }
    }

/// <summary>
/// Modo de limpieza (clear) que la cámara aplica al búfer antes de dibujar.
/// Los valores numéricos coinciden con Unity; <c>Color</c> y <c>SolidColor</c> son
/// el mismo valor (Unity conserva ambos nombres por compatibilidad histórica).
/// </summary>
public enum CameraClearFlags
{
    /// <summary>Limpia con el skybox de la escena (o con el color sólido si no hay skybox).</summary>
    Skybox = 1,

    /// <summary>Limpia con un color sólido (<c>Camera.backgroundColor</c>). Alias histórico de <c>SolidColor</c>.</summary>
    Color = 2,

    /// <summary>Limpia con un color sólido (<c>Camera.backgroundColor</c>).</summary>
    SolidColor = 2,

    /// <summary>No limpia el color; solo la profundidad. El color previo del búfer se conserva.</summary>
    Depth = 3,

    /// <summary>No limpia ni color ni profundidad.</summary>
    Nothing = 4
}

    // Camera deriva de Behaviour como en Unity (frente núcleo):
    // de ahí enabled/isActiveAndEnabled.
    public class Camera : Behaviour
    {
        private float _fieldOfView = 60.0f;

        public float fieldOfView
        {
            get => _fieldOfView;
            set
            {
                _fieldOfView = value;
                // Si esta es la principal resuelta, el FOV llega a la
                // cámara real del motor (el puente de Fase 10 escribe
                // sobre la cámara principal viva).
                if (is_main)
                    RuntimeBridge.SetCameraFov(value);
            }
        }

        public float nearClipPlane { get; set; } = 0.1f;
        public float farClipPlane { get; set; } = 1000.0f;
        public float depth { get; set; } = 0.0f;
        public Rect rect { get; set; } = Rect.one;
        public bool is_main { get; set; } = false;

// Respaldo local: el render a textura de la cámara todavía no se ejecuta en v1,
    // así que el motor no consulta este valor. Se guarda igualmente porque los scripts
    // lo leen/escriben y PS-6 ya dispone de RenderTexture en CPU.
    private RenderTexture? _targetTexture;

    /// <summary>
    /// Textura de destino del render de esta cámara. <c>null</c> significa "a pantalla".
    /// Divergencia v1: el valor se almacena pero el render aún no lo usa como destino real.
    /// </summary>
    public RenderTexture? targetTexture
    {
        get => _targetTexture;
        set => _targetTexture = value;
    }

    // Respaldo local: las capas ya existen (GameObject.layer con
    // puente), pero el render aún no filtra por cullingMask en v1.
    private int _cullingMask = -1;

    /// <summary>
    /// Máscara de capas que esta cámara ve (por bits). Por defecto todo (<c>-1</c>).
    /// Divergencia v1: el dato se guarda pero el render aún no filtra por capa.
    /// </summary>
    public int cullingMask
    {
        get => _cullingMask;
        set => _cullingMask = value;
    }

    /// <summary>
    /// Si es <c>true</c>, la cámara usa proyección ortográfica en lugar de perspectiva.
    /// Divergencia v1: afecta a los cálculos de esta fachada (proyecciones y rayos),
    /// pero el render de la cámara aún no consulta este valor.
    /// </summary>
    public bool orthographic { get; set; }

    /// <summary>
    /// Media altura de la vista en unidades de mundo cuando la cámara es ortográfica.
    /// Solo tiene efecto con <see cref="orthographic"/> activo.
    /// </summary>
    public float orthographicSize { get; set; } = 5f;

    /// <summary>
    /// Qué limpia la cámara antes de dibujar.
    /// Divergencia v1: el render aún no consulta este valor (se guarda el dato).
    /// </summary>
    public CameraClearFlags clearFlags { get; set; } = CameraClearFlags.Skybox;

    /// <summary>
    /// Color usado cuando <see cref="clearFlags"/> es <c>SolidColor</c>/<c>Color</c>
    /// (azul grisáceo por defecto de Unity).
    /// Divergencia v1: el render aún no consulta este valor (se guarda el dato).
    /// </summary>
    public Color backgroundColor { get; set; } = new Color(0.19215687f, 0.3019608f, 0.4745098f, 0f);

    /// <summary>
    /// Si es <c>true</c>, el render de esta cámara admitiría alto rango dinámico.
    /// Divergencia v1: el dato se guarda pero el pipeline aún no lo consulta.
    /// </summary>
    public bool allowHDR { get; set; } = true;

    /// <summary>
    /// Si es <c>true</c>, el render de esta cámara admitiría antialiasing por MSAA.
    /// Divergencia v1: el dato se guarda pero el pipeline aún no lo consulta.
    /// </summary>
    public bool allowMSAA { get; set; } = true;

    // Aspecto fijado manualmente. 0 (o negativo) = automático (pixelWidth / pixelHeight).
    private float _aspectFijo = 0f;

    /// <summary>
    /// Relación de aspecto usada por la cámara. Por defecto se deduce de la superficie
    /// de destino (targetTexture o pantalla). Asignar un valor &gt; 0 lo deja fijo;
    /// asignar 0 o un valor negativo vuelve al cálculo automático, como en Unity.
    /// </summary>
    public float aspect
    {
        get
        {
            if (_aspectFijo > 0f)
            {
                return _aspectFijo;
            }

            // Automático: relación de la superficie de destino, con protección ante altura 0.
            float ancho = pixelWidth;
            float alto = pixelHeight;
            return alto > 0f ? ancho / alto : 1f;
        }
        set
        {
            _aspectFijo = value > 0f ? value : 0f;
        }
    }

    /// <summary>
    /// Ancho en píxeles de la superficie donde renderiza la cámara:
    /// la targetTexture si está puesta; si no, la pantalla.
    /// </summary>
    /// <summary>
    /// Rect de la cámara en píxeles sobre su superficie (targetTexture
    /// o pantalla): rect normalizado escalado, como en Unity.
    /// </summary>
    public Rect pixelRect
    {
        get
        {
            float anchoSuperficie = _targetTexture != null ? _targetTexture.width : Screen.width;
            float altoSuperficie = _targetTexture != null ? _targetTexture.height : Screen.height;
            return new Rect(
                rect.x * anchoSuperficie,
                rect.y * altoSuperficie,
                rect.width * anchoSuperficie,
                rect.height * altoSuperficie);
        }
        set
        {
            float anchoSuperficie = _targetTexture != null ? _targetTexture.width : Screen.width;
            float altoSuperficie = _targetTexture != null ? _targetTexture.height : Screen.height;
            rect = new Rect(
                anchoSuperficie != 0f ? value.x / anchoSuperficie : 0f,
                altoSuperficie != 0f ? value.y / altoSuperficie : 0f,
                anchoSuperficie != 0f ? value.width / anchoSuperficie : 1f,
                altoSuperficie != 0f ? value.height / altoSuperficie : 1f);
        }
    }

    public float pixelWidth
    {
        get
        {
            return pixelRect.width;
        }
    }

    /// <summary>
    /// Alto en píxeles de la superficie donde renderiza la cámara:
    /// la targetTexture si está puesta; si no, la pantalla.
    /// </summary>
    public float pixelHeight
    {
        get
        {
            return pixelRect.height;
        }
    }

    /// <summary>
    /// Pasa un punto de mundo a coordenadas de viewport (0..1 dentro del frustum,
    /// sin aplicar el rect de la cámara, como en Unity: el rect solo entra en las
    /// conversiones con pantalla).
    /// La componente z devuelta es la distancia del punto a lo largo del forward de la cámara
    /// (espacio local +Z), igual que en Unity.
    /// </summary>
    public Vector3 WorldToViewportPoint(Vector3 position)
    {
        // A espacio local de cámara: la cámara mira a +Z local (convención de Unity).
        Vector3 local = Quaternion.Inverse(transform.rotation) * (position - transform.position);

        // Protección: un punto sobre el plano de la cámara (local.z ~ 0) haría dividir por cero.
        const float epsilon = 1e-6f;
        float z = local.z;
        if (z > -epsilon && z < epsilon)
        {
            // Conservar el signo: un punto detrás no se proyecta como delante.
            z = z < 0f ? -epsilon : epsilon;
        }

        float vx;
        float vy;

        if (orthographic)
        {
            float alturaMedia = orthographicSize > 0f ? orthographicSize : 1f;
            vx = 0.5f + local.x / (2f * alturaMedia * aspect);
            vy = 0.5f + local.y / (2f * alturaMedia);
        }
        else
        {
            float tanMitad = Mathf.Tan(fieldOfView * Mathf.Deg2Rad * 0.5f);
            float divisorX = 2f * tanMitad * aspect;
            float divisorY = 2f * tanMitad;
            vx = 0.5f + (local.x / z) / divisorX;
            vy = 0.5f + (local.y / z) / divisorY;
        }

        return new Vector3(vx, vy, local.z);
    }

    /// <summary>
    /// Inversa exacta de <see cref="WorldToViewportPoint"/>: convierte un punto de viewport
    /// (0..1 dentro del frustum, sin rect) a mundo. La componente z de entrada se interpreta como
    /// distancia a lo largo del forward de la cámara.
    /// </summary>
    public Vector3 ViewportToWorldPoint(Vector3 position)
    {
        float vx = position.x;
        float vy = position.y;

        float z = position.z;
        float xLocal;
        float yLocal;

        if (orthographic)
        {
            float alturaMedia = orthographicSize > 0f ? orthographicSize : 1f;
            xLocal = (vx - 0.5f) * 2f * alturaMedia * aspect;
            yLocal = (vy - 0.5f) * 2f * alturaMedia;
        }
        else
        {
            float tanMitad = Mathf.Tan(fieldOfView * Mathf.Deg2Rad * 0.5f);
            xLocal = (vx - 0.5f) * 2f * tanMitad * aspect * z;
            yLocal = (vy - 0.5f) * 2f * tanMitad * z;
        }

        Vector3 local = new Vector3(xLocal, yLocal, z);
        return transform.position + transform.rotation * local;
    }

    /// <summary>
    /// Pasa un punto de mundo a coordenadas de pantalla en píxeles (origen abajo-izquierda,
    /// como Unity). La componente z es la distancia a lo largo del forward de la cámara.
    /// </summary>
    public Vector3 WorldToScreenPoint(Vector3 position)
    {
        Vector3 viewport = WorldToViewportPoint(position);
        Rect pr = pixelRect;
        return new Vector3(pr.x + viewport.x * pr.width, pr.y + viewport.y * pr.height, viewport.z);
    }

    /// <summary>
    /// Inversa de <see cref="WorldToScreenPoint"/>: convierte un punto de pantalla en píxeles
    /// a mundo. La componente z se interpreta como distancia a lo largo del forward.
    /// </summary>
    public Vector3 ScreenToWorldPoint(Vector3 position)
    {
        return ViewportToWorldPoint(ScreenToViewportPoint(position));
    }

    /// <summary>
    /// Pasa un punto de pantalla en píxeles a coordenadas de viewport (0..1).
    /// La componente z se conserva sin cambios.
    /// </summary>
    public Vector3 ScreenToViewportPoint(Vector3 position)
    {
        Rect pr = pixelRect;
        float ancho = pr.width != 0f ? pr.width : 1f;
        float alto = pr.height != 0f ? pr.height : 1f;
        return new Vector3((position.x - pr.x) / ancho, (position.y - pr.y) / alto, position.z);
    }

    /// <summary>
    /// Pasa un punto de viewport (0..1) a coordenadas de pantalla en píxeles.
    /// La componente z se conserva sin cambios.
    /// </summary>
    public Vector3 ViewportToScreenPoint(Vector3 position)
    {
        Rect pr = pixelRect;
        return new Vector3(pr.x + position.x * pr.width, pr.y + position.y * pr.height, position.z);
    }

    /// <summary>
    /// Rayo que parte de la cámara y pasa por un punto de pantalla (en píxeles).
    /// La dirección devuelta está normalizada.
    /// </summary>
    public Ray ScreenPointToRay(Vector3 pos)
    {
        return ViewportPointToRay(ScreenToViewportPoint(pos));
    }

    /// <summary>
    /// Rayo que parte de la cámara y pasa por un punto de viewport (0..1 dentro del frustum).
    /// La dirección devuelta está normalizada.
    /// </summary>
    public Ray ViewportPointToRay(Vector3 pos)
    {
        float vx = pos.x;
        float vy = pos.y;

        if (orthographic)
        {
            // En ortográfica la dirección es siempre el forward; el origen se desplaza
            // lateralmente y se coloca sobre el plano cercano, como hace Unity.
            float alturaMedia = orthographicSize > 0f ? orthographicSize : 1f;
            float xLocal = (vx - 0.5f) * 2f * alturaMedia * aspect;
            float yLocal = (vy - 0.5f) * 2f * alturaMedia;
            Vector3 origen = transform.position + transform.rotation * new Vector3(xLocal, yLocal, nearClipPlane);
            return new Ray(origen, transform.forward);
        }
        else
        {
            float tanMitad = Mathf.Tan(fieldOfView * Mathf.Deg2Rad * 0.5f);
            Vector3 dirLocal = new Vector3(
                (vx - 0.5f) * 2f * tanMitad * aspect,
                (vy - 0.5f) * 2f * tanMitad,
                1f);

            Vector3 dirMundo = transform.rotation * dirLocal;

            // Normalizar la dirección (Ray de Unity espera un vector unitario).
            float longitud = (float)System.Math.Sqrt(Vector3.Dot(dirMundo, dirMundo));
            if (longitud > 0f)
            {
                dirMundo = dirMundo / longitud;
            }

            return new Ray(transform.position, dirMundo);
        }
    }

    /// <summary>
    /// Convierte un campo de visión vertical (grados) al horizontal equivalente para el aspecto dado.
    /// </summary>
    public static float VerticalToHorizontalFieldOfView(float verticalFov, float aspect)
    {
        float medioVerticalRad = (verticalFov * Mathf.Deg2Rad) * 0.5f;
        return Mathf.Atan(Mathf.Tan(medioVerticalRad) * aspect) * 2f * Mathf.Rad2Deg;
    }

    /// <summary>
    /// Convierte un campo de visión horizontal (grados) al vertical equivalente para el aspecto dado.
    /// </summary>
    public static float HorizontalToVerticalFieldOfView(float horizontalFov, float aspect)
    {
        float medioHorizontalRad = (horizontalFov * Mathf.Deg2Rad) * 0.5f;
        return Mathf.Atan(Mathf.Tan(medioHorizontalRad) / aspect) * 2f * Mathf.Rad2Deg;
    }

    /// <summary>
    /// Fuerza un render de esta cámara.
    /// Divergencia v1: el motor ya dibuja la cámara principal cada frame; este método
    /// todavía no ejecuta un pase de render extra para cámaras sueltas (no-op declarado,
    /// no silencioso: se deja constancia aquí para no confundirlo con comportamiento real).
    /// </summary>
    public void Render()
    {
        // v1: no-op. El render de cámaras sueltas bajo demanda aún no está implementado.
    }

    // Nota de divergencia de tipo: Unity usa Camera.CameraCallback (un delegado propio);
    // aquí se usa System.Action<Camera> por simplicidad de la fachada.
    /// <summary>Se invoca antes del culling de esta cámara (mismo punto que Unity).</summary>
    public static event System.Action<Camera>? onPreCull;

    /// <summary>Se invoca justo antes de que esta cámara empiece a renderizar.</summary>
    public static event System.Action<Camera>? onPreRender;

    /// <summary>Se invoca justo después de que esta cámara termine de renderizar.</summary>
    public static event System.Action<Camera>? onPostRender;

    /// <summary>
    /// Dispara <see cref="onPreCull"/> para la cámara indicada. Uso interno del motor.
    /// </summary>
    internal static void DispararOnPreCull(Camera cam)
    {
        // Un único try/catch global: si un suscriptor lanza, se corta la cadena para no
        // romper el frame. Divergencia menor frente a Unity, que aísla cada suscriptor.
        try
        {
            onPreCull?.Invoke(cam);
        }
        catch (System.Exception)
        {
            // Contenido a propósito: la excepción de un script no debe tumbar el render.
        }
    }

    /// <summary>
    /// Dispara <see cref="onPreRender"/> para la cámara indicada. Uso interno del motor.
    /// </summary>
    internal static void DispararOnPreRender(Camera cam)
    {
        // Try/catch global (ver comentario en DispararOnPreCull).
        try
        {
            onPreRender?.Invoke(cam);
        }
        catch (System.Exception)
        {
            // Contenido a propósito.
        }
    }

    /// <summary>
    /// Dispara <see cref="onPostRender"/> para la cámara indicada. Uso interno del motor.
    /// </summary>
    internal static void DispararOnPostRender(Camera cam)
    {
        // Try/catch global (ver comentario en DispararOnPreCull).
        try
        {
            onPostRender?.Invoke(cam);
        }
        catch (System.Exception)
        {
            // Contenido a propósito.
        }
    }
        public static readonly List<Camera> allCameras = new();

        public Camera()
        {
            allCameras.Add(this);
        }

        // --- La cámara principal (paquete LookAt/Camera.main) ---
        // Hasta este paquete, `main` era un campo que solo se fijaba
        // si alguien construía una Camera por código: en Play daba
        // null siempre (validación P2 de Análisis). Ahora se resuelve
        // contra la escena viva por el puente de consultas: la
        // primera cámara activa con tag «MainCamera» (la regla de
        // Unity); si ninguna lo lleva, la primera cámara activa (la
        // regla de la cámara activa del motor).

        private static Camera? _mainCache;

        public static Camera? main
        {
            get
            {
                if (_mainCache is not null
                    && _mainCache.gameObject is not null
                    && _mainCache.gameObject.activeInHierarchy)
                    return _mainCache;
                _mainCache = ResolverPrincipal();
                return _mainCache;
            }
        }

        /// <summary>Olvida la principal cacheada (al limpiar el mapa de entidades).</summary>
        internal static void ReiniciarCache()
        {
            _mainCache = null;
        }

        /// <summary>
        /// Purga de caché de cámara (teardown/purga por generación):
        /// fuera de allCameras las destruidas (o con GameObject
        /// destruido) en un solo RemoveAll, y principal olvidada si
        /// era una de ellas. Las supervivientes quedan.
        /// </summary>
        /// <summary>Vacía toda la caché de cámara (DestroyAllScriptInstances).</summary>
        internal static void VaciarCache()
        {
            _mainCache = null;
            allCameras.Clear();
        }

        internal static void PurgarCacheDestruidas()
        {
            if (_mainCache is not null
                && (_mainCache.Destruido
                    || (_mainCache.gameObject is not null && _mainCache.gameObject.Destruido)))
                _mainCache = null;
            allCameras.RemoveAll(cam => cam is null || cam.Destruido
                || (cam.gameObject is not null && cam.gameObject.Destruido));
        }

        private static Camera? ResolverPrincipal()
        {
            Camera? primera = null;
            foreach (var cam in CamarasDeEscena(false))
            {
                primera ??= cam;
                if (string.Equals(cam.gameObject.tag, "MainCamera", System.StringComparison.Ordinal))
                {
                    MarcarPrincipal(cam);
                    return cam;
                }
            }
            if (primera is not null)
                MarcarPrincipal(primera);
            return primera;
        }

        private static void MarcarPrincipal(Camera elegida)
        {
            foreach (var cam in allCameras)
                cam.is_main = ReferenceEquals(cam, elegida);
        }

        /// <summary>
        /// Las cámaras de la escena viva, materializadas como
        /// componentes sobre su entidad (en orden de escena). El
        /// puente solo enumera cámaras ACTIVAS: con
        /// `includeInactive` tampoco aparecen las inactivas en v1.
        /// </summary>
        internal static System.Collections.Generic.List<Camera> CamarasDeEscena(bool includeInactive)
        {
            var lista = new System.Collections.Generic.List<Camera>();
            for (uint i = 0; ; i++)
            {
                ulong id = RuntimeBridge.FindCameraEntity(i);
                if (id == 0) break;
                var go = GameObject.MaterializarDeEscena(id);
                if (!includeInactive && !go.activeInHierarchy) continue;
                var cam = go.GetComponent<Camera>() ?? go.AddComponent<Camera>();
                if (cam is not null && !lista.Contains(cam))
                    lista.Add(cam);
            }
            return lista;
        }
    }

public enum LightType
    {
        Directional = 0,
        Point = 1,
        Spot = 2,
        Area = 3
    }

    public class Light : Component
    {
        private Color _color = Color.white;
        private float _intensity = 1.0f;
        private LightType _type = LightType.Directional;
        private float _range = 10.0f;
        private float _spotAngle = 45.0f;
        private float _innerSpotAngle = 35.0f;
        private bool _castShadow = true;

        // El constructor NO llama al puente: la instancia C# puede
        // crearse antes de que la entidad esté viva en la escena (o con
        // el puente aún sin enlazar). Los valores locales son la verdad
        // hasta el primer setter.
        public Light() { }

        private bool _enabled = true;
        /// <summary>Encendida/apagada, como en Unity (Behaviour.enabled).</summary>
        public bool enabled
        {
            get => _enabled;
            set
            {
                _enabled = value;
                RuntimeBridge.LightSetIntensity(EntityId, value ? _intensity : 0f);
            }
        }

        /// <summary>Modo de render de la luz (dato, como en Unity).</summary>
        public LightRenderMode renderMode { get; set; } = LightRenderMode.Auto;

        public Color color
        {
            get => _color;
            set
            {
                _color = value;
                RuntimeBridge.LightSetColor(EntityId, value.r, value.g, value.b);
            }
        }

        public float intensity
        {
            get => _intensity;
            set
            {
                _intensity = value;
                RuntimeBridge.LightSetIntensity(EntityId, value);
            }
        }

        /// <summary>
        /// Lee la intensidad del componente de luz REAL de la escena a través
        /// del puente. El getter <see cref="intensity"/> devuelve el campo
        /// local, que es la verdad hasta el primer setter; este método existe
        /// para que los scripts lean el valor autorado al arrancar, antes de
        /// escribir nada. Si el puente no responde, deja el valor local en
        /// <paramref name="value"/> y devuelve false.
        /// </summary>
        public bool TryGetEngineIntensity(out float value)
        {
            if (RuntimeBridge.LightGetIntensity(EntityId, out float delMotor) == 0)
            {
                value = delMotor;
                return true;
            }
            value = _intensity;
            return false;
        }

        public LightType type
        {
            get => _type;
            set
            {
                _type = value;
                RuntimeBridge.LightSetType(EntityId, (int)value);
            }
        }

        public float range
        {
            get => _range;
            set
            {
                _range = value;
                RuntimeBridge.LightSetRange(EntityId, value);
            }
        }

        public float spotAngle
        {
            get => _spotAngle;
            set
            {
                _spotAngle = value;
                RuntimeBridge.LightSetSpotAngles(EntityId, _spotAngle, _innerSpotAngle);
            }
        }

        public float innerSpotAngle
        {
            get => _innerSpotAngle;
            set
            {
                _innerSpotAngle = value;
                RuntimeBridge.LightSetSpotAngles(EntityId, _spotAngle, _innerSpotAngle);
            }
        }

        /// <summary>
        /// Interruptor de sombra de la luz: encendido, la luz proyecta
        /// sombra (las Point/Spot/Area comparten 4 cubos del atlas, las 4
        /// más cercanas a la cámara). Las luces nuevas nacen encendidas,
        /// como en Unity.
        /// </summary>
        public bool castShadow
        {
            get => _castShadow;
            set
            {
                _castShadow = value;
                RuntimeBridge.LightSetCastShadow(EntityId, value);
            }
        }

        /// <summary>
        /// Lee el interruptor de sombra del componente de luz REAL de la
        /// escena a través del puente. El getter <see cref="castShadow"/>
        /// devuelve el campo local, que es la verdad hasta el primer
        /// setter; este método existe para que los scripts lean el valor
        /// autorado al arrancar, antes de escribir nada. Si el puente no
        /// responde, deja el valor local en <paramref name="value"/> y
        /// devuelve false.
        /// </summary>
        public bool TryGetEngineCastShadow(out bool value)
        {
            if (RuntimeBridge.LightGetCastShadow(EntityId, out bool delMotor) == 0)
            {
                value = delMotor;
                return true;
            }
            value = _castShadow;
            return false;
        }
    }
public class Text : Component
{
    private string _text = "";
    private float _fontSize = 18f;
    private Color _color = Color.white;

    public Text() { }

    public string text
    {
        get => _text;
        set
        {
            _text = value;
            RuntimeBridge.UiSetText(EntityId, value);
        }
    }

    public float fontSize
    {
        get => _fontSize;
        set
        {
            _fontSize = value;
            RuntimeBridge.UiSetFontSize(EntityId, value);
        }
    }

    public Color color
    {
        get => _color;
        set
        {
            _color = value;
            RuntimeBridge.UiSetTextColor(EntityId, value.r, value.g, value.b, value.a);
        }
    }

        // --- Propiedades de estilo V4d ---
        private float _opacity = 1f;
        public float opacity
        {
            get => _opacity;
            set
            {
                _opacity = value;
                RuntimeBridge.UiSetOpacity(EntityId, value);
            }
        }

        private string _overflow = "visible";
        public string overflow
        {
            get => _overflow;
            set
            {
                _overflow = value;
                RuntimeBridge.UiSetOverflow(EntityId, value);
            }
        }

        private float _letterSpacing;
        public float letterSpacing
        {
            get => _letterSpacing;
            set
            {
                _letterSpacing = value;
                RuntimeBridge.UiSetLetterSpacing(EntityId, value);
            }
        }

        // --- Text finos (paquete 3 de controles): negrita/cursiva sintéticas + auto-size ---
        private bool _bold;
        public bool bold
        {
            get => _bold;
            set
            {
                _bold = value;
                RuntimeBridge.UiSetTextBold(EntityId, value);
            }
        }

        private bool _italic;
        public bool italic
        {
            get => _italic;
            set
            {
                _italic = value;
                RuntimeBridge.UiSetTextItalic(EntityId, value);
            }
        }

        private bool _autoSize;
        public bool autoSize
        {
            get => _autoSize;
            set
            {
                _autoSize = value;
                RuntimeBridge.UiSetTextAutoSize(EntityId, value);
            }
        }

        private float _minSize = 10f;
        public float minSize
        {
            get => _minSize;
            set
            {
                _minSize = value;
                RuntimeBridge.UiSetTextMinSize(EntityId, value);
            }
        }

        private float _maxSize;
        public float maxSize
        {
            get => _maxSize;
            set
            {
                _maxSize = value;
                RuntimeBridge.UiSetTextMaxSize(EntityId, value);
            }
        }
}

public class Image : Component
{
    private string _sprite = "";
    private Color _color = Color.white;

    public Image() { }

    public string sprite
    {
        get => _sprite;
        set
        {
            _sprite = value;
            RuntimeBridge.UiSetImageSprite(EntityId, value);
        }
    }

    public Color color
    {
        get => _color;
        set
        {
            _color = value;
            RuntimeBridge.UiSetImageColor(EntityId, value.r, value.g, value.b, value.a);
        }
    }

        // --- Propiedades de estilo V4d ---
        private Color _backgroundColor = Color.white;
        public Color backgroundColor
        {
            get => _backgroundColor;
            set
            {
                _backgroundColor = value;
                RuntimeBridge.UiSetBackgroundColor(EntityId, value.r, value.g, value.b, value.a);
            }
        }

        private float _borderRadiusTopLeft;
        public float borderRadiusTopLeft
        {
            get => _borderRadiusTopLeft;
            set
            {
                _borderRadiusTopLeft = value;
                RuntimeBridge.UiSetBorderRadius(EntityId, _borderRadiusTopLeft, _borderRadiusTopRight, _borderRadiusBottomRight, _borderRadiusBottomLeft);
            }
        }

        private float _borderRadiusTopRight;
        public float borderRadiusTopRight
        {
            get => _borderRadiusTopRight;
            set
            {
                _borderRadiusTopRight = value;
                RuntimeBridge.UiSetBorderRadius(EntityId, _borderRadiusTopLeft, _borderRadiusTopRight, _borderRadiusBottomRight, _borderRadiusBottomLeft);
            }
        }

        private float _borderRadiusBottomRight;
        public float borderRadiusBottomRight
        {
            get => _borderRadiusBottomRight;
            set
            {
                _borderRadiusBottomRight = value;
                RuntimeBridge.UiSetBorderRadius(EntityId, _borderRadiusTopLeft, _borderRadiusTopRight, _borderRadiusBottomRight, _borderRadiusBottomLeft);
            }
        }

        private float _borderRadiusBottomLeft;
        public float borderRadiusBottomLeft
        {
            get => _borderRadiusBottomLeft;
            set
            {
                _borderRadiusBottomLeft = value;
                RuntimeBridge.UiSetBorderRadius(EntityId, _borderRadiusTopLeft, _borderRadiusTopRight, _borderRadiusBottomRight, _borderRadiusBottomLeft);
            }
        }

        private float _borderWidth;
        public float borderWidth
        {
            get => _borderWidth;
            set
            {
                _borderWidth = value;
                RuntimeBridge.UiSetBorder(EntityId, _borderWidth, _borderColor.r, _borderColor.g, _borderColor.b, _borderColor.a);
            }
        }

        private Color _borderColor = Color.white;
        public Color borderColor
        {
            get => _borderColor;
            set
            {
                _borderColor = value;
                RuntimeBridge.UiSetBorder(EntityId, _borderWidth, _borderColor.r, _borderColor.g, _borderColor.b, _borderColor.a);
            }
        }

        private float _opacity = 1f;
        public float opacity
        {
            get => _opacity;
            set
            {
                _opacity = value;
                RuntimeBridge.UiSetOpacity(EntityId, value);
            }
        }

        // --- Image finos (paquete 4 de controles) ---
        private string _imageType = "Simple";
        public string type
        {
            get => _imageType;
            set
            {
                _imageType = value;
                RuntimeBridge.UiSetImageType(EntityId, value);
            }
        }

        private Vector4 _border = new(0f, 0f, 0f, 0f);
        public Vector4 border
        {
            get => _border;
            set
            {
                _border = value;
                RuntimeBridge.UiSetImageBorder(EntityId, value.x, value.y, value.z, value.w);
            }
        }

        private float _fillAmount = 1f;
        public float fillAmount
        {
            get => _fillAmount;
            set
            {
                _fillAmount = value;
                RuntimeBridge.UiSetImageFillAmount(EntityId, value);
            }
        }

        private string _fillMethod = "Horizontal";
        public string fillMethod
        {
            get => _fillMethod;
            set
            {
                _fillMethod = value;
                RuntimeBridge.UiSetImageFillMethod(EntityId, value);
            }
        }

        private int _fillOrigin = 0;
        public int fillOrigin
        {
            get => _fillOrigin;
            set
            {
                _fillOrigin = value;
                RuntimeBridge.UiSetImageFillOrigin(EntityId, value);
            }
        }
}


/// <summary>Ajuste de proporción del RectTransform (AspectRatioFitter,
/// paquete 2 de controles, estilo Unity): el tamaño se adapta para que
/// ancho/alto sea aspectRatio, sin tocar la posición. Modos: none,
/// width_controls_height, height_controls_width, fit_in_parent,
/// envelope_parent.</summary>
public class AspectRatioFitter : Component
{
    private string _aspectMode = "none";
    private float _aspectRatio = 1f;

    public AspectRatioFitter() { }

    public string aspectMode
    {
        get => _aspectMode;
        set
        {
            _aspectMode = value;
            RuntimeBridge.UiSetAspectRatioFitterMode(EntityId, value);
        }
    }

    public float aspectRatio
    {
        get => _aspectRatio;
        set
        {
            _aspectRatio = value;
            RuntimeBridge.UiSetAspectRatioFitterRatio(EntityId, value);
        }
    }
}


/// <summary>Colores por estado de un Button (Button finos, paquete 5 de
public class Button : Component
{
    private Color _color = new Color(0.25f, 0.55f, 0.85f, 1f);

    public Button() { }

    public Color color
    {
        get => _color;
        set
        {
            _color = value;
            RuntimeBridge.UiSetButtonColor(EntityId, value.r, value.g, value.b, value.a);
        }
    }

        // --- Propiedades de estilo V4d ---
        private float _opacity = 1f;
        public float opacity
        {
            get => _opacity;
            set
            {
                _opacity = value;
                RuntimeBridge.UiSetOpacity(EntityId, value);
            }
        }

        // --- Button finos (paquete 5 de controles) ---
        private UI.ColorBlock _colors = new UI.ColorBlock
        {
            normalColor = new Color(0.25f, 0.55f, 0.85f, 1f),
            highlightedColor = new Color(0.35f, 0.65f, 0.95f, 1f),
            pressedColor = new Color(0.15f, 0.45f, 0.75f, 1f),
            selectedColor = new Color(0.35f, 0.65f, 0.95f, 1f),
            disabledColor = new Color(0.5f, 0.5f, 0.5f, 0.5f),
            colorMultiplier = 1f,
            fadeDuration = 0.1f,
        };
        public UI.ColorBlock colors
        {
            get => _colors;
            set
            {
                _colors = value;
                RuntimeBridge.UiSetButtonColorNormal(EntityId, value.normalColor.r, value.normalColor.g, value.normalColor.b, value.normalColor.a);
                RuntimeBridge.UiSetButtonColorHighlighted(EntityId, value.highlightedColor.r, value.highlightedColor.g, value.highlightedColor.b, value.highlightedColor.a);
                RuntimeBridge.UiSetButtonColorPressed(EntityId, value.pressedColor.r, value.pressedColor.g, value.pressedColor.b, value.pressedColor.a);
                RuntimeBridge.UiSetButtonColorSelected(EntityId, value.selectedColor.r, value.selectedColor.g, value.selectedColor.b, value.selectedColor.a);
                RuntimeBridge.UiSetButtonColorDisabled(EntityId, value.disabledColor.r, value.disabledColor.g, value.disabledColor.b, value.disabledColor.a);
                RuntimeBridge.UiSetButtonColorMultiplier(EntityId, value.colorMultiplier);
                RuntimeBridge.UiSetButtonFadeDuration(EntityId, value.fadeDuration);
            }
        }

        private string _transition = "None";
        public string transition
        {
            get => _transition;
            set
            {
                _transition = value;
                RuntimeBridge.UiSetButtonTransition(EntityId, value);
            }
        }
}



/// <summary>
/// Sombra de Unity (Controles UI 11): una copia desplazada del gráfico
/// detrás de él. La distancia va en convención Unity (Y hacia arriba:
/// (1,-1) = derecha 1, abajo 1).
/// </summary>
public class Shadow : Component
{
    private Color _effectColor = new Color(0f, 0f, 0f, 0.5f);
    private Vector2 _effectDistance = new Vector2(1f, -1f);

    public Shadow() { }

    public Color effectColor
    {
        get => _effectColor;
        set
        {
            _effectColor = value;
            RuntimeBridge.UiSetShadowEffectColor(EntityId, value.r, value.g, value.b, value.a);
        }
    }

    public Vector2 effectDistance
    {
        get => _effectDistance;
        set
        {
            _effectDistance = value;
            RuntimeBridge.UiSetShadowEffectDistance(EntityId, value.x, value.y);
        }
    }
}

/// <summary>
/// Contorno de Unity (Controles UI 11): como el Shadow, pero con cuatro
/// copias en las diagonales. En Unity hereda de Shadow; aquí es una
/// clase propia porque el puente guarda ui_shadow y ui_outline por
/// separado (heredar los setters de Shadow escribiría en el componente
/// equivocado). El Outline SDF de verdad (contorno suave por glifo)
/// necesita el SDF de texto (deudas D-V3) y no es esto.
/// </summary>
public class Outline : Component
{
    private Color _effectColor = new Color(0f, 0f, 0f, 0.5f);
    private Vector2 _effectDistance = new Vector2(1f, -1f);
    private bool _useGraphicAlpha = true;

    public Outline() { }

    public Color effectColor
    {
        get => _effectColor;
        set
        {
            _effectColor = value;
            RuntimeBridge.UiSetOutlineEffectColor(EntityId, value.r, value.g, value.b, value.a);
        }
    }

    public Vector2 effectDistance
    {
        get => _effectDistance;
        set
        {
            _effectDistance = value;
            RuntimeBridge.UiSetOutlineEffectDistance(EntityId, value.x, value.y);
        }
    }

    public bool useGraphicAlpha
    {
        get => _useGraphicAlpha;
        set
        {
            _useGraphicAlpha = value;
            RuntimeBridge.UiSetOutlineUseGraphicAlpha(EntityId, value);
        }
    }
}

/// <summary>
/// Máscara de formas de Unity (Controles UI 12, deuda M4): recorta a
/// sus hijos con el alfa de su sprite (sin sprite, por rect). Sin
/// stencil en v1 (ANOTADO): el recorte es por muestreo de alfa en el
/// shader de UI, con el mismo resultado visible. Como Shadow/Outline,
/// es un componente que se añade desde el Inspector, no un preset.
/// </summary>
public class Mask : Component
{
    private bool _showMaskGraphic = true;

    public Mask() { }

    public bool showMaskGraphic
    {
        get => _showMaskGraphic;
        set
        {
            _showMaskGraphic = value;
            RuntimeBridge.UiSetMaskShowMaskGraphic(EntityId, value);
        }
    }
}


/// <summary>
/// Contexto del último gesto de drag &amp; drop del Canvas: qué
/// entidad se arrastró y sobre qué casilla se soltó (0 = en
/// vacío). Los métodos on_drop/on_drag_end de los scripts lo
/// consultan para saber la pareja del gesto.
/// </summary>
public static class DragDrop
{
    public static ulong DraggedEntityId => RuntimeBridge.UiGetDraggedId();
    public static ulong DropTargetEntityId => RuntimeBridge.UiGetDropTargetId();
}

    // ==========================================
    // COMPONENTES DE UI ESTILO UNITY (CANVAS, RECTTRANSFORM)
    // ==========================================

    public class RectTransform : Transform
    {
        private Vector2 _anchoredPosition = Vector2.zero;
        private Vector2 _sizeDelta = new Vector2(100f, 100f);

        // anchoredPosition y sizeDelta escriben en el motor por el
        // puente de UI dinámica: el lote del Canvas se reconstruye
        // cada frame y el cambio se ve al frame siguiente. Anclas y
        // pivote: desde V4d también escriben en el motor por el puente.
        public Vector2 anchoredPosition
        {
            get => _anchoredPosition;
            set
            {
                _anchoredPosition = value;
                RuntimeBridge.UiSetAnchoredPos(EntityId, value.x, value.y);
            }
        }
        public Vector2 sizeDelta
        {
            get => _sizeDelta;
            set
            {
                _sizeDelta = value;
                RuntimeBridge.UiSetSizeDelta(EntityId, value.x, value.y);
            }
        }
        private Vector2 _anchorMin = new Vector2(0.5f, 0.5f);
        public Vector2 anchorMin
        {
            get => _anchorMin;
            set
            {
                _anchorMin = value;
                RuntimeBridge.UiSetAnchorMin(EntityId, value.x, value.y);
            }
        }

        private Vector2 _anchorMax = new Vector2(0.5f, 0.5f);
        public Vector2 anchorMax
        {
            get => _anchorMax;
            set
            {
                _anchorMax = value;
                RuntimeBridge.UiSetAnchorMax(EntityId, value.x, value.y);
            }
        }

        private Vector2 _pivot = new Vector2(0.5f, 0.5f);
        public Vector2 pivot
        {
            get => _pivot;
            set
            {
                _pivot = value;
                RuntimeBridge.UiSetPivot(EntityId, value.x, value.y);
            }
        }

        /// <summary>
        /// Esquina inferior izquierda del rect como desplazamiento
        /// respecto al ancla inferior izquierda (anchorMin), como en
        /// Unity. La fórmula es exacta para cualquier ancla: sizeDelta
        /// ya es el tamaño menos el tramo de anclas, así que el tamaño
        /// del padre se cancela y no hace falta conocerlo. Al asignar,
        /// la esquina opuesta (offsetMax) queda fija y se recalculan
        /// sizeDelta y anchoredPosition, escribiendo al motor por el
        /// puente a través de esas propiedades.
        /// </summary>
        public Vector2 offsetMin
        {
            get => new Vector2(
                anchoredPosition.x - pivot.x * sizeDelta.x,
                anchoredPosition.y - pivot.y * sizeDelta.y);
            set
            {
                Vector2 esquinaFija = offsetMax;
                var nuevoSizeDelta = new Vector2(
                    esquinaFija.x - value.x,
                    esquinaFija.y - value.y);
                sizeDelta = nuevoSizeDelta;
                anchoredPosition = new Vector2(
                    value.x + pivot.x * nuevoSizeDelta.x,
                    value.y + pivot.y * nuevoSizeDelta.y);
            }
        }

        /// <summary>
        /// Esquina superior derecha del rect como desplazamiento
        /// respecto al ancla superior derecha (anchorMax), como en
        /// Unity. Al asignar, offsetMin queda fijo (ver offsetMin).
        /// </summary>
        public Vector2 offsetMax
        {
            get => new Vector2(
                anchoredPosition.x + (1f - pivot.x) * sizeDelta.x,
                anchoredPosition.y + (1f - pivot.y) * sizeDelta.y);
            set
            {
                Vector2 esquinaFija = offsetMin;
                var nuevoSizeDelta = new Vector2(
                    value.x - esquinaFija.x,
                    value.y - esquinaFija.y);
                sizeDelta = nuevoSizeDelta;
                anchoredPosition = new Vector2(
                    esquinaFija.x + pivot.x * nuevoSizeDelta.x,
                    esquinaFija.y + pivot.y * nuevoSizeDelta.y);
            }
        }
/// <summary>
    /// Rect en espacio local, igual que Unity: origen en el pivot.
    /// Divergencia declarada: si no hay padre RectTransform no se conoce el tamaño del padre,
    /// así que el tramo aportado por las anclas se calcula con tamaño de padre 0.
    /// </summary>
    public Rect rect
    {
        get
        {
            float anchoPadre = 0f;
            float altoPadre = 0f;

            if (parent is RectTransform padreRect)
            {
                // Recursivo: el padre resuelve su propio rect con la misma fórmula.
                Rect rectPadre = padreRect.rect;
                anchoPadre = rectPadre.width;
                altoPadre = rectPadre.height;
            }

            float ancho = sizeDelta.x + (anchorMax.x - anchorMin.x) * anchoPadre;
            float alto = sizeDelta.y + (anchorMax.y - anchorMin.y) * altoPadre;

            return new Rect(-pivot.x * ancho, -pivot.y * alto, ancho, alto);
        }
    }

    /// <summary>
    /// Esquinas en espacio de mundo: inferior-izquierda, superior-izquierda, superior-derecha, inferior-derecha.
    /// Unity lanza si el array es inválido; aquí se protege y no se hace nada.
    /// </summary>
    public void GetWorldCorners(Vector3[] fourCornersArray)
    {
        if (fourCornersArray is null || fourCornersArray.Length < 4) return;

        Rect r = rect;
        fourCornersArray[0] = TransformPoint(new Vector3(r.xMin, r.yMin, 0f));
        fourCornersArray[1] = TransformPoint(new Vector3(r.xMin, r.yMax, 0f));
        fourCornersArray[2] = TransformPoint(new Vector3(r.xMax, r.yMax, 0f));
        fourCornersArray[3] = TransformPoint(new Vector3(r.xMax, r.yMin, 0f));
    }

    /// <summary>
    /// Esquinas en espacio local: inferior-izquierda, superior-izquierda, superior-derecha, inferior-derecha.
    /// Unity lanza si el array es inválido; aquí se protege y no se hace nada.
    /// </summary>
    public void GetLocalCorners(Vector3[] fourCornersArray)
    {
        if (fourCornersArray is null || fourCornersArray.Length < 4) return;

        Rect r = rect;
        fourCornersArray[0] = new Vector3(r.xMin, r.yMin, 0f);
        fourCornersArray[1] = new Vector3(r.xMin, r.yMax, 0f);
        fourCornersArray[2] = new Vector3(r.xMax, r.yMax, 0f);
        fourCornersArray[3] = new Vector3(r.xMax, r.yMin, 0f);
    }
    }

    public class Canvas : Component
    {
        public RenderMode renderMode { get; set; } = RenderMode.ScreenSpaceOverlay;

        /// <summary>
        /// Evento de Unity: se dispara justo antes de renderizar
        /// los Canvas, en la fase Canvas general del motor (tras
        /// Update/LateUpdate, antes de pintar; también en Edit y
        /// en pausa, porque la vista se sigue pintando). Es el
        /// gancho general para drenar trabajo de UI/layout antes
        /// del render sin depender del tick de scripts: lo que un
        /// suscriptor ensucie o registre aquí se reconstruye en la
        /// misma fase, justo después de este evento. Una excepción
        /// de un suscriptor no impide los demás ni la fase.
        /// </summary>
        public static event Action? willRenderCanvases;

        /// <summary>
        /// Evento de Unity: como <see cref="willRenderCanvases"/>,
        /// inmediatamente antes que él en la misma fase.
        /// </summary>
        public static event Action? preWillRenderCanvases;

        /// <summary>
        /// Fuerza la actualización de los Canvas ahora, como en
        /// Unity: ejecuta la fase Canvas completa (eventos
        /// pre-render + drenaje layout/gráfico) de inmediato, sin
        /// esperar al siguiente frame pintado. Si ya hay una fase
        /// en curso no re-entra (la pasada en curso drena lo
        /// ensuciado).
        /// </summary>
        public static void ForceUpdateCanvases() =>
            UI.CanvasUpdateRegistry.instance.EjecutarFaseCanvas(Application.isPlaying);

        // Disparo con aislamiento por suscriptor: devuelve cuántos
        // fallaron. Lo usa la fase Canvas del registro.
        internal static int DispararWillRenderCanvases() =>
            Disparar(willRenderCanvases, nameof(willRenderCanvases));

        internal static int DispararPreWillRenderCanvases() =>
            Disparar(preWillRenderCanvases, nameof(preWillRenderCanvases));

        private static int Disparar(Action? evento, string nombre)
        {
            if (evento == null) return 0;
            int fallos = 0;
            foreach (Delegate suscriptor in evento.GetInvocationList())
            {
                try
                {
                    ((Action)suscriptor)();
                }
                catch (Exception ex)
                {
                    fallos++;
                    Debug.LogError($"[Canvas.{nombre}] suscriptor falló: {ex.Message}");
                }
            }
            return fallos;
        }

private Camera? _worldCamera;

    /// <summary>
    /// Cámara de render para ScreenSpaceCamera/WorldSpace. Honestidad v1: el render de UI todavía no la
    /// consulta; se guarda el dato porque es el mecanismo que los scripts leen y escriben.
    /// </summary>
    public Camera? worldCamera
    {
        get => _worldCamera;
        set => _worldCamera = value;
    }

    /// <summary>Factor de escala del canvas. Respaldo local; el render de UI de v1 no lo aplica.</summary>
    public float scaleFactor { get; set; } = 1f;

    /// <summary>Orden de dibujado entre canvas.</summary>
    public int sortingOrder { get; set; }

    /// <summary>True si no existe ningún otro Canvas ancestro (este canvas es la raíz).</summary>
    public bool isRootCanvas
    {
        get
        {
            Transform? t = transform;
            if (t is null) return true;

            Transform? padre = t.parent;
            if (padre is null) return true;

            return padre.GetComponentInParent<Canvas>() is null;
        }
    }
    }
}


namespace UnityEngine.SceneManagement
{
    /// <summary>
    /// API de escenas compatible con Unity sobre el SceneManager nativo del motor.
    /// La carga es diferida: <see cref="LoadScene"/> retorna de inmediato y la
    /// escena cambia al final del frame, nunca a mitad de el.
    /// </summary>
    public static class SceneManager
    {
        /// <summary>Codigos devueltos por el motor (espejo de bindings.rs).</summary>
        private const int Ok = 0;
        private const int NotFound = -1;
        private const int NullPtr = -2;
        private const int BridgeUnavailable = -4;

        /// <summary>
        /// Encola la carga de <paramref name="sceneName"/>.
        /// </summary>
        /// <returns>
        /// <c>true</c> si la peticion quedo encolada. <c>false</c> si la escena no
        /// existe o el puente nativo no esta conectado; en ese caso el log del
        /// motor indica el motivo exacto y la escena actual no se toca.
        /// </returns>
        public static bool LoadScene(string sceneName)
        {
            int rc = RuntimeBridge.SceneLoad(sceneName);
            switch (rc)
            {
                case Ok:
                    Debug.Log($"[SceneManager] Carga de escena '{sceneName}' encolada para el final del frame.");
                    return true;
                case NotFound:
                    Debug.LogError($"[SceneManager] La escena '{sceneName}' no existe en el proyecto.");
                    return false;
                case NullPtr:
                    Debug.LogError("[SceneManager] LoadScene recibio un nombre nulo.");
                    return false;
                case BridgeUnavailable:
                    Debug.LogError("[SceneManager] El puente nativo de escenas no esta conectado (recompilar GlassEngine.Core).");
                    return false;
                default:
                    Debug.LogError($"[SceneManager] Fallo al cargar '{sceneName}' (codigo {rc}).");
                    return false;
            }
        }

        /// <summary>Nombre corto de la escena activa, o cadena vacia si no hay ninguna.</summary>
        public static string GetActiveSceneName() => RuntimeBridge.GetActiveSceneName() ?? string.Empty;

        /// <summary>Numero de escenas descubiertas en <c>assets/scenes</c>.</summary>
        public static int GetSceneCount() => RuntimeBridge.GetSceneCount();

        /// <summary>Nombre corto de la escena en la posicion indicada, o cadena vacia.</summary>
        public static string GetSceneNameAt(int index) => RuntimeBridge.GetSceneNameAt(index) ?? string.Empty;

        // --- Superficie completa de Unity (huecos finos) ---
        // El motor ejecuta UNA escena a la vez: la lista de
        // «escenas del proyecto» del puente hace de build settings
        // y la activa es la única cargada. Lo aditivo no existe en
        // el motor: se avisa y no se destruye la escena actual.

        /// <summary>Evento de Unity: se dispara tras encolar una carga Single con éxito.</summary>
        public static event UnityEngine.Events.UnityAction<Scene, LoadSceneMode> sceneLoaded;
        /// <summary>Evento de Unity: el motor no descarga escenas (una sola activa).</summary>
        public static event UnityEngine.Events.UnityAction<Scene> sceneUnloaded;
        /// <summary>Evento de Unity: se dispara cuando cambia la escena activa.</summary>
        public static event UnityEngine.Events.UnityAction<Scene, Scene> activeSceneChanged;

        /// <summary>Número de escenas CARGADAS (Unity): 1 si hay activa.</summary>
        public static int sceneCount => GetActiveSceneName().Length > 0 ? 1 : 0;

        /// <summary>Número de escenas en build settings: las del proyecto.</summary>
        public static int sceneCountInBuildSettings => GetSceneCount();

        internal static int IndiceDe(string nombre)
        {
            for (int i = 0; i < GetSceneCount(); i++)
                if (GetSceneNameAt(i) == nombre)
                    return i;
            return -1;
        }

        /// <summary>La escena activa como struct de Unity.</summary>
        public static Scene GetActiveScene()
        {
            string nombre = GetActiveSceneName();
            return new Scene(nombre, IndiceDe(nombre), nombre.Length > 0);
        }

        /// <summary>La escena cargada en la posición (solo la 0: la activa).</summary>
        public static Scene GetSceneAt(int indice) =>
            indice == 0 ? GetActiveScene() : default;

        public static Scene GetSceneByName(string nombre)
        {
            int indice = IndiceDe(nombre ?? string.Empty);
            return indice >= 0
                ? new Scene(nombre, indice, nombre == GetActiveSceneName())
                : default;
        }

        public static Scene GetSceneByBuildIndex(int buildIndex)
        {
            string nombre = buildIndex >= 0 ? GetSceneNameAt(buildIndex) : string.Empty;
            return nombre.Length > 0
                ? new Scene(nombre, buildIndex, nombre == GetActiveSceneName())
                : default;
        }

        /// <summary>El puente identifica las escenas por nombre; la «ruta» es el nombre.</summary>
        public static Scene GetSceneByPath(string ruta)
        {
            string nombre = System.IO.Path.GetFileNameWithoutExtension(ruta ?? string.Empty);
            return GetSceneByName(nombre);
        }

        public static void LoadScene(string nombreEscena, LoadSceneMode modo)
        {
            if (modo == LoadSceneMode.Additive)
            {
                Debug.LogWarning("[SceneManager] La carga aditiva no existe en el motor (una sola escena activa); no se carga nada.");
                return;
            }
            Scene anterior = GetActiveScene();
            if (LoadScene(nombreEscena))
            {
                Time.ReiniciarRelojDeNivel();
                Scene nueva = GetSceneByName(nombreEscena);
                sceneLoaded?.Invoke(nueva, modo);
                activeSceneChanged?.Invoke(anterior, nueva);
            }
        }

        public static void LoadScene(int buildIndex) =>
            LoadScene(GetSceneNameAt(buildIndex), LoadSceneMode.Single);

        public static void LoadScene(int buildIndex, LoadSceneMode modo) =>
            LoadScene(GetSceneNameAt(buildIndex), modo);

        public static AsyncOperation LoadSceneAsync(string nombreEscena) =>
            LoadSceneAsync(nombreEscena, LoadSceneMode.Single);

        public static AsyncOperation LoadSceneAsync(string nombreEscena, LoadSceneMode modo)
        {
            // La carga nativa cae al final del frame; la operación se
            // entrega ya completada (aproximación v1 documentada).
            LoadScene(nombreEscena, modo);
            return AsyncOperation.Completada();
        }

        public static AsyncOperation LoadSceneAsync(int buildIndex) =>
            LoadSceneAsync(GetSceneNameAt(buildIndex), LoadSceneMode.Single);

        public static AsyncOperation LoadSceneAsync(int buildIndex, LoadSceneMode modo) =>
            LoadSceneAsync(GetSceneNameAt(buildIndex), modo);

        public static AsyncOperation UnloadSceneAsync(Scene escena)
        {
            if (escena.IsValid() && escena.name == GetActiveSceneName())
                Debug.LogWarning("[SceneManager] No se puede descargar la única escena activa del motor.");
            else
                sceneUnloaded?.Invoke(escena);
            return AsyncOperation.Completada();
        }

        public static AsyncOperation UnloadSceneAsync(string nombreEscena) =>
            UnloadSceneAsync(GetSceneByName(nombreEscena));

        public static AsyncOperation UnloadSceneAsync(int buildIndex) =>
            UnloadSceneAsync(GetSceneByBuildIndex(buildIndex));

        public static bool SetActiveScene(Scene escena) =>
            escena.IsValid() && escena.name == GetActiveSceneName();

        /// <summary>Con una sola escena, mover a la activa es no-op; a otra, aviso.</summary>
        public static void MoveGameObjectToScene(GameObject objeto, Scene escena)
        {
            if (objeto == null)
                return;
            if (!escena.IsValid() || escena.name != GetActiveSceneName())
                Debug.LogWarning("[SceneManager] MoveGameObjectToScene: el motor solo tiene la escena activa; el objeto se queda donde está.");
        }
    }
}
