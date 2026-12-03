using System;

namespace UnityEngine
{
    // ==========================================
    // FACHADA F4 — VECTORES ENTEROS Y COLOR32
    // ==========================================
    // Los tres tipos de valor que las interfaces de serialización de
    // NeoFPS (INeoSerializer/INeoDeserializer) declaran: sin ellos no
    // compilan y arrastran a la cuarentena a cientos de scripts.
    // Son tipos de datos puros (como en Unity): viven en la fachada
    // sin tocar el motor, con sus conversiones a los tipos de coma
    // flotante y la conversión de campos serializados en
    // SerializedFields (objeto {x, y[, z]} / {r, g, b, a}).

    public struct Vector2Int : IEquatable<Vector2Int>
    {
        public int x;
        public int y;

        public Vector2Int(int x, int y) { this.x = x; this.y = y; }

        public static Vector2Int zero => new(0, 0);
        public static Vector2Int one => new(1, 1);
        public static Vector2Int up => new(0, 1);
        public static Vector2Int down => new(0, -1);
        public static Vector2Int left => new(-1, 0);
        public static Vector2Int right => new(1, 0);

        public float magnitude => MathF.Sqrt((float)x * x + (float)y * y);
        public int sqrMagnitude => x * x + y * y;

        public void Set(int x, int y) { this.x = x; this.y = y; }

        public static Vector2Int operator +(Vector2Int a, Vector2Int b) => new(a.x + b.x, a.y + b.y);
        public static Vector2Int operator -(Vector2Int a, Vector2Int b) => new(a.x - b.x, a.y - b.y);
        public static Vector2Int operator -(Vector2Int a) => new(-a.x, -a.y);
        public static Vector2Int operator *(Vector2Int a, int d) => new(a.x * d, a.y * d);
        public static Vector2Int operator *(int d, Vector2Int a) => new(a.x * d, a.y * d);
        public static Vector2Int operator /(Vector2Int a, int d) => new(a.x / d, a.y / d);
        public static bool operator ==(Vector2Int a, Vector2Int b) => a.x == b.x && a.y == b.y;
        public static bool operator !=(Vector2Int a, Vector2Int b) => !(a == b);

        public bool Equals(Vector2Int other) => this == other;
        public override bool Equals(object? obj) => obj is Vector2Int other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(x, y);

        public static implicit operator Vector2(Vector2Int v) => new(v.x, v.y);
        public static explicit operator Vector2Int(Vector2 v) => new((int)v.x, (int)v.y);

        public static Vector2Int FloorToInt(Vector2 v) => new(Mathf.FloorToInt(v.x), Mathf.FloorToInt(v.y));
        public static Vector2Int CeilToInt(Vector2 v) => new(Mathf.CeilToInt(v.x), Mathf.CeilToInt(v.y));
        public static Vector2Int RoundToInt(Vector2 v) => new(Mathf.RoundToInt(v.x), Mathf.RoundToInt(v.y));

        public static Vector2Int Min(Vector2Int a, Vector2Int b) =>
            new(Math.Min(a.x, b.x), Math.Min(a.y, b.y));
        public static Vector2Int Max(Vector2Int a, Vector2Int b) =>
            new(Math.Max(a.x, b.x), Math.Max(a.y, b.y));
        public static Vector2Int Clamp(Vector2Int v, Vector2Int min, Vector2Int max) =>
            new(Math.Clamp(v.x, min.x, max.x), Math.Clamp(v.y, min.y, max.y));

        public override string ToString() => $"({x}, {y})";
    }

    public struct Vector3Int : IEquatable<Vector3Int>
    {
        public int x;
        public int y;
        public int z;

        public Vector3Int(int x, int y, int z) { this.x = x; this.y = y; this.z = z; }

        public static Vector3Int zero => new(0, 0, 0);
        public static Vector3Int one => new(1, 1, 1);
        public static Vector3Int forward => new(0, 0, 1);
        public static Vector3Int back => new(0, 0, -1);
        public static Vector3Int up => new(0, 1, 0);
        public static Vector3Int down => new(0, -1, 0);
        public static Vector3Int left => new(-1, 0, 0);
        public static Vector3Int right => new(1, 0, 0);

        public float magnitude => MathF.Sqrt((float)x * x + (float)y * y + (float)z * z);
        public int sqrMagnitude => x * x + y * y + z * z;

        public void Set(int x, int y, int z) { this.x = x; this.y = y; this.z = z; }
        public void Scale(Vector3Int other) { x *= other.x; y *= other.y; z *= other.z; }
        public static Vector3Int Scale(Vector3Int a, Vector3Int b) => new(a.x * b.x, a.y * b.y, a.z * b.z);

        public static Vector3Int operator +(Vector3Int a, Vector3Int b) => new(a.x + b.x, a.y + b.y, a.z + b.z);
        public static Vector3Int operator -(Vector3Int a, Vector3Int b) => new(a.x - b.x, a.y - b.y, a.z - b.z);
        public static Vector3Int operator -(Vector3Int a) => new(-a.x, -a.y, -a.z);
        public static Vector3Int operator *(Vector3Int a, int d) => new(a.x * d, a.y * d, a.z * d);
        public static Vector3Int operator *(int d, Vector3Int a) => new(a.x * d, a.y * d, a.z * d);
        public static Vector3Int operator /(Vector3Int a, int d) => new(a.x / d, a.y / d, a.z / d);
        public static bool operator ==(Vector3Int a, Vector3Int b) => a.x == b.x && a.y == b.y && a.z == b.z;
        public static bool operator !=(Vector3Int a, Vector3Int b) => !(a == b);

        public bool Equals(Vector3Int other) => this == other;
        public override bool Equals(object? obj) => obj is Vector3Int other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(x, y, z);

        public static implicit operator Vector3(Vector3Int v) => new(v.x, v.y, v.z);
        public static explicit operator Vector3Int(Vector3 v) => new((int)v.x, (int)v.y, (int)v.z);

        public static Vector3Int FloorToInt(Vector3 v) =>
            new(Mathf.FloorToInt(v.x), Mathf.FloorToInt(v.y), Mathf.FloorToInt(v.z));
        public static Vector3Int CeilToInt(Vector3 v) =>
            new(Mathf.CeilToInt(v.x), Mathf.CeilToInt(v.y), Mathf.CeilToInt(v.z));
        public static Vector3Int RoundToInt(Vector3 v) =>
            new(Mathf.RoundToInt(v.x), Mathf.RoundToInt(v.y), Mathf.RoundToInt(v.z));

        public static Vector3Int Min(Vector3Int a, Vector3Int b) =>
            new(Math.Min(a.x, b.x), Math.Min(a.y, b.y), Math.Min(a.z, b.z));
        public static Vector3Int Max(Vector3Int a, Vector3Int b) =>
            new(Math.Max(a.x, b.x), Math.Max(a.y, b.y), Math.Max(a.z, b.z));
        public static Vector3Int Clamp(Vector3Int v, Vector3Int min, Vector3Int max) =>
            new(Math.Clamp(v.x, min.x, max.x), Math.Clamp(v.y, min.y, max.y), Math.Clamp(v.z, min.z, max.z));

        public override string ToString() => $"({x}, {y}, {z})";
    }

    public struct Color32 : IEquatable<Color32>
    {
        public byte r;
        public byte g;
        public byte b;
        public byte a;

        public Color32(byte r, byte g, byte b, byte a)
        {
            this.r = r; this.g = g; this.b = b; this.a = a;
        }

        public static implicit operator Color(Color32 c) =>
            new(c.r / 255f, c.g / 255f, c.b / 255f, c.a / 255f);

        // La conversión desde Color redondea (como la de Unity: un
        // gris 0,5 pasa a 128, no a 127 por truncado).
        public static implicit operator Color32(Color c) => new(
            (byte)Math.Clamp(Mathf.RoundToInt(c.r * 255f), 0, 255),
            (byte)Math.Clamp(Mathf.RoundToInt(c.g * 255f), 0, 255),
            (byte)Math.Clamp(Mathf.RoundToInt(c.b * 255f), 0, 255),
            (byte)Math.Clamp(Mathf.RoundToInt(c.a * 255f), 0, 255));

        public static Color32 Lerp(Color32 a, Color32 b, float t)
        {
            t = Mathf.Clamp01(t);
            return new Color32(
                (byte)(a.r + (b.r - a.r) * t),
                (byte)(a.g + (b.g - a.g) * t),
                (byte)(a.b + (b.b - a.b) * t),
                (byte)(a.a + (b.a - a.a) * t));
        }

        public static bool operator ==(Color32 a, Color32 b) =>
            a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a;
        public static bool operator !=(Color32 a, Color32 b) => !(a == b);

        public bool Equals(Color32 other) => this == other;
        public override bool Equals(object? obj) => obj is Color32 other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(r, g, b, a);

        public override string ToString() => $"RGBA({r}, {g}, {b}, {a})";
    }
}
