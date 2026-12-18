using System;

namespace UnityEngine
{
    public struct Matrix4x4
    {
        public float m00, m01, m02, m03;
        public float m10, m11, m12, m13;
        public float m20, m21, m22, m23;
        public float m30, m31, m32, m33;

        public Matrix4x4(Vector4 column0, Vector4 column1, Vector4 column2, Vector4 column3)
        {
            m00 = column0.x;
            m10 = column0.y;
            m20 = column0.z;
            m30 = column0.w;

            m01 = column1.x;
            m11 = column1.y;
            m21 = column1.z;
            m31 = column1.w;

            m02 = column2.x;
            m12 = column2.y;
            m22 = column2.z;
            m32 = column2.w;

            m03 = column3.x;
            m13 = column3.y;
            m23 = column3.z;
            m33 = column3.w;
        }

        public float this[int row, int column]
        {
            get
            {
                switch (row)
                {
                    case 0:
                        switch (column)
                        {
                            case 0: return m00;
                            case 1: return m01;
                            case 2: return m02;
                            case 3: return m03;
                        }
                        break;
                    case 1:
                        switch (column)
                        {
                            case 0: return m10;
                            case 1: return m11;
                            case 2: return m12;
                            case 3: return m13;
                        }
                        break;
                    case 2:
                        switch (column)
                        {
                            case 0: return m20;
                            case 1: return m21;
                            case 2: return m22;
                            case 3: return m23;
                        }
                        break;
                    case 3:
                        switch (column)
                        {
                            case 0: return m30;
                            case 1: return m31;
                            case 2: return m32;
                            case 3: return m33;
                        }
                        break;
                }
                throw new IndexOutOfRangeException();
            }
            set
            {
                switch (row)
                {
                    case 0:
                        switch (column)
                        {
                            case 0: m00 = value; return;
                            case 1: m01 = value; return;
                            case 2: m02 = value; return;
                            case 3: m03 = value; return;
                        }
                        break;
                    case 1:
                        switch (column)
                        {
                            case 0: m10 = value; return;
                            case 1: m11 = value; return;
                            case 2: m12 = value; return;
                            case 3: m13 = value; return;
                        }
                        break;
                    case 2:
                        switch (column)
                        {
                            case 0: m20 = value; return;
                            case 1: m21 = value; return;
                            case 2: m22 = value; return;
                            case 3: m23 = value; return;
                        }
                        break;
                    case 3:
                        switch (column)
                        {
                            case 0: m30 = value; return;
                            case 1: m31 = value; return;
                            case 2: m32 = value; return;
                            case 3: m33 = value; return;
                        }
                        break;
                }
                throw new IndexOutOfRangeException();
            }
        }

        public float this[int index]
        {
            get
            {
                if (index < 0 || index >= 16)
                    throw new IndexOutOfRangeException();
                return this[index % 4, index / 4];
            }
            set
            {
                if (index < 0 || index >= 16)
                    throw new IndexOutOfRangeException();
                this[index % 4, index / 4] = value;
            }
        }

        public static Matrix4x4 zero
        {
            get { return new Matrix4x4(); }
        }

        public static Matrix4x4 identity
        {
            get
            {
                Matrix4x4 m = zero;
                m.m00 = 1f;
                m.m11 = 1f;
                m.m22 = 1f;
                m.m33 = 1f;
                return m;
            }
        }

        public static Matrix4x4 TRS(Vector3 pos, Quaternion q, Vector3 s)
        {
            float x = q.x;
            float y = q.y;
            float z = q.z;
            float w = q.w;

            float mag = (float)Math.Sqrt(x * x + y * y + z * z + w * w);
            if (mag > 1e-8f)
            {
                float inv = 1f / mag;
                x *= inv;
                y *= inv;
                z *= inv;
                w *= inv;
            }

            float r00 = 1f - 2f * (y * y + z * z);
            float r01 = 2f * (x * y - z * w);
            float r02 = 2f * (x * z + y * w);
            float r10 = 2f * (x * y + z * w);
            float r11 = 1f - 2f * (x * x + z * z);
            float r12 = 2f * (y * z - x * w);
            float r20 = 2f * (x * z - y * w);
            float r21 = 2f * (y * z + x * w);
            float r22 = 1f - 2f * (x * x + y * y);

            Matrix4x4 m = zero;
            m.m00 = r00 * s.x;
            m.m10 = r10 * s.x;
            m.m20 = r20 * s.x;

            m.m01 = r01 * s.y;
            m.m11 = r11 * s.y;
            m.m21 = r21 * s.y;

            m.m02 = r02 * s.z;
            m.m12 = r12 * s.z;
            m.m22 = r22 * s.z;

            m.m03 = pos.x;
            m.m13 = pos.y;
            m.m23 = pos.z;
            m.m33 = 1f;
            return m;
        }

        public static Matrix4x4 Translate(Vector3 vector)
        {
            Matrix4x4 m = identity;
            m.m03 = vector.x;
            m.m13 = vector.y;
            m.m23 = vector.z;
            return m;
        }

        public static Matrix4x4 Scale(Vector3 vector)
        {
            Matrix4x4 m = identity;
            m.m00 = vector.x;
            m.m11 = vector.y;
            m.m22 = vector.z;
            return m;
        }

        public static Matrix4x4 Rotate(Quaternion q)
        {
            return TRS(Vector3.zero, q, Vector3.one);
        }

        public Vector3 MultiplyPoint(Vector3 v)
        {
            float x = m00 * v.x + m01 * v.y + m02 * v.z + m03;
            float y = m10 * v.x + m11 * v.y + m12 * v.z + m13;
            float z = m20 * v.x + m21 * v.y + m22 * v.z + m23;
            float w = m30 * v.x + m31 * v.y + m32 * v.z + m33;
            return MakeVector3(x / w, y / w, z / w);
        }

        public Vector3 MultiplyPoint3x4(Vector3 v)
        {
            float x = m00 * v.x + m01 * v.y + m02 * v.z + m03;
            float y = m10 * v.x + m11 * v.y + m12 * v.z + m13;
            float z = m20 * v.x + m21 * v.y + m22 * v.z + m23;
            return MakeVector3(x, y, z);
        }

        public Vector3 MultiplyVector(Vector3 v)
        {
            float x = m00 * v.x + m01 * v.y + m02 * v.z;
            float y = m10 * v.x + m11 * v.y + m12 * v.z;
            float z = m20 * v.x + m21 * v.y + m22 * v.z;
            return MakeVector3(x, y, z);
        }

        public Vector4 GetColumn(int index)
        {
            switch (index)
            {
                case 0: return MakeVector4(m00, m10, m20, m30);
                case 1: return MakeVector4(m01, m11, m21, m31);
                case 2: return MakeVector4(m02, m12, m22, m32);
                case 3: return MakeVector4(m03, m13, m23, m33);
            }
            throw new IndexOutOfRangeException();
        }

        public void SetColumn(int index, Vector4 column)
        {
            switch (index)
            {
                case 0:
                    m00 = column.x;
                    m10 = column.y;
                    m20 = column.z;
                    m30 = column.w;
                    return;
                case 1:
                    m01 = column.x;
                    m11 = column.y;
                    m21 = column.z;
                    m31 = column.w;
                    return;
                case 2:
                    m02 = column.x;
                    m12 = column.y;
                    m22 = column.z;
                    m32 = column.w;
                    return;
                case 3:
                    m03 = column.x;
                    m13 = column.y;
                    m23 = column.z;
                    m33 = column.w;
                    return;
            }
            throw new IndexOutOfRangeException();
        }

        public Vector4 GetRow(int index)
        {
            switch (index)
            {
                case 0: return MakeVector4(m00, m01, m02, m03);
                case 1: return MakeVector4(m10, m11, m12, m13);
                case 2: return MakeVector4(m20, m21, m22, m23);
                case 3: return MakeVector4(m30, m31, m32, m33);
            }
            throw new IndexOutOfRangeException();
        }

        public void SetRow(int index, Vector4 row)
        {
            switch (index)
            {
                case 0:
                    m00 = row.x;
                    m01 = row.y;
                    m02 = row.z;
                    m03 = row.w;
                    return;
                case 1:
                    m10 = row.x;
                    m11 = row.y;
                    m12 = row.z;
                    m13 = row.w;
                    return;
                case 2:
                    m20 = row.x;
                    m21 = row.y;
                    m22 = row.z;
                    m23 = row.w;
                    return;
                case 3:
                    m30 = row.x;
                    m31 = row.y;
                    m32 = row.z;
                    m33 = row.w;
                    return;
            }
            throw new IndexOutOfRangeException();
        }

        public Matrix4x4 transpose
        {
            get
            {
                Matrix4x4 r = zero;
                for (int i = 0; i < 4; i++)
                {
                    for (int j = 0; j < 4; j++)
                    {
                        r[i, j] = this[j, i];
                    }
                }
                return r;
            }
        }

        public Matrix4x4 inverse
        {
            get
            {
                double[,] a = new double[4, 4];
                double[,] inv = new double[4, 4];

                for (int r = 0; r < 4; r++)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        a[r, c] = this[r, c];
                        inv[r, c] = (r == c) ? 1.0 : 0.0;
                    }
                }

                for (int col = 0; col < 4; col++)
                {
                    int pivot = col;
                    double max = Math.Abs(a[col, col]);

                    for (int r = col + 1; r < 4; r++)
                    {
                        double value = Math.Abs(a[r, col]);
                        if (value > max)
                        {
                            max = value;
                            pivot = r;
                        }
                    }

                    if (max < 1e-12)
                        return zero;

                    if (pivot != col)
                    {
                        for (int c = 0; c < 4; c++)
                        {
                            double t = a[col, c];
                            a[col, c] = a[pivot, c];
                            a[pivot, c] = t;

                            t = inv[col, c];
                            inv[col, c] = inv[pivot, c];
                            inv[pivot, c] = t;
                        }
                    }

                    double p = a[col, col];
                    for (int c = 0; c < 4; c++)
                    {
                        a[col, c] /= p;
                        inv[col, c] /= p;
                    }

                    for (int r = 0; r < 4; r++)
                    {
                        if (r == col)
                            continue;

                        double factor = a[r, col];
                        if (factor == 0.0)
                            continue;

                        for (int c = 0; c < 4; c++)
                        {
                            a[r, c] -= factor * a[col, c];
                            inv[r, c] -= factor * inv[col, c];
                        }
                    }
                }

                Matrix4x4 result = zero;
                for (int r = 0; r < 4; r++)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        result[r, c] = (float)inv[r, c];
                    }
                }
                return result;
            }
        }

        public float determinant
        {
            get
            {
                double[,] a = new double[4, 4];
                for (int r = 0; r < 4; r++)
                {
                    for (int c = 0; c < 4; c++)
                    {
                        a[r, c] = this[r, c];
                    }
                }

                double det = 1.0;

                for (int i = 0; i < 4; i++)
                {
                    int pivot = i;
                    double max = Math.Abs(a[i, i]);

                    for (int r = i + 1; r < 4; r++)
                    {
                        double value = Math.Abs(a[r, i]);
                        if (value > max)
                        {
                            max = value;
                            pivot = r;
                        }
                    }

                    if (max < 1e-12)
                        return 0f;

                    if (pivot != i)
                    {
                        for (int c = 0; c < 4; c++)
                        {
                            double t = a[i, c];
                            a[i, c] = a[pivot, c];
                            a[pivot, c] = t;
                        }
                        det = -det;
                    }

                    double p = a[i, i];
                    det *= p;

                    for (int r = i + 1; r < 4; r++)
                    {
                        double factor = a[r, i] / p;
                        for (int c = i; c < 4; c++)
                        {
                            a[r, c] -= factor * a[i, c];
                        }
                    }
                }

                return (float)det;
            }
        }

        public Quaternion rotation
        {
            get
            {
                float sx = (float)Math.Sqrt(m00 * m00 + m10 * m10 + m20 * m20);
                float sy = (float)Math.Sqrt(m01 * m01 + m11 * m11 + m21 * m21);
                float sz = (float)Math.Sqrt(m02 * m02 + m12 * m12 + m22 * m22);

                if (sx < 1e-8f || sy < 1e-8f || sz < 1e-8f)
                    return Quaternion.identity;

                float r00 = m00 / sx;
                float r10 = m10 / sx;
                float r20 = m20 / sx;

                float r01 = m01 / sy;
                float r11 = m11 / sy;
                float r21 = m21 / sy;

                float r02 = m02 / sz;
                float r12 = m12 / sz;
                float r22 = m22 / sz;

                float trace = r00 + r11 + r22;
                float x;
                float y;
                float z;
                float w;

                if (trace > 0f)
                {
                    float s = (float)Math.Sqrt(trace + 1f) * 2f;
                    w = 0.25f * s;
                    x = (r21 - r12) / s;
                    y = (r02 - r20) / s;
                    z = (r10 - r01) / s;
                }
                else if (r00 > r11 && r00 > r22)
                {
                    float s = (float)Math.Sqrt(1f + r00 - r11 - r22) * 2f;
                    x = 0.25f * s;
                    w = (r21 - r12) / s;
                    y = (r01 + r10) / s;
                    z = (r02 + r20) / s;
                }
                else if (r11 > r22)
                {
                    float s = (float)Math.Sqrt(1f + r11 - r00 - r22) * 2f;
                    y = 0.25f * s;
                    w = (r02 - r20) / s;
                    x = (r01 + r10) / s;
                    z = (r12 + r21) / s;
                }
                else
                {
                    float s = (float)Math.Sqrt(1f + r22 - r00 - r11) * 2f;
                    z = 0.25f * s;
                    w = (r10 - r01) / s;
                    x = (r02 + r20) / s;
                    y = (r12 + r21) / s;
                }

                return MakeQuaternion(x, y, z, w).normalized;
            }
        }

        public Vector3 lossyScale
        {
            get
            {
                float sx = (float)Math.Sqrt(m00 * m00 + m10 * m10 + m20 * m20);
                float sy = (float)Math.Sqrt(m01 * m01 + m11 * m11 + m21 * m21);
                float sz = (float)Math.Sqrt(m02 * m02 + m12 * m12 + m22 * m22);

                if (determinant < 0f)
                    sz = -sz;

                return MakeVector3(sx, sy, sz);
            }
        }

        public bool validTRS
        {
            get
            {
                const float eps = 1e-4f;

                if (Math.Abs(m30) > eps || Math.Abs(m31) > eps || Math.Abs(m32) > eps || Math.Abs(m33 - 1f) > eps)
                    return false;

                float c0x = m00;
                float c0y = m10;
                float c0z = m20;
                float c1x = m01;
                float c1y = m11;
                float c1z = m21;
                float c2x = m02;
                float c2y = m12;
                float c2z = m22;

                float l0sq = c0x * c0x + c0y * c0y + c0z * c0z;
                float l1sq = c1x * c1x + c1y * c1y + c1z * c1z;
                float l2sq = c2x * c2x + c2y * c2y + c2z * c2z;

                float d01 = c0x * c1x + c0y * c1y + c0z * c1z;
                float d02 = c0x * c2x + c0y * c2y + c0z * c2z;
                float d12 = c1x * c2x + c1y * c2y + c1z * c2z;

                if (l0sq > eps * eps && l1sq > eps * eps)
                {
                    float limit = eps * (float)Math.Sqrt((double)l0sq * l1sq);
                    if (Math.Abs(d01) > limit)
                        return false;
                }

                if (l0sq > eps * eps && l2sq > eps * eps)
                {
                    float limit = eps * (float)Math.Sqrt((double)l0sq * l2sq);
                    if (Math.Abs(d02) > limit)
                        return false;
                }

                if (l1sq > eps * eps && l2sq > eps * eps)
                {
                    float limit = eps * (float)Math.Sqrt((double)l1sq * l2sq);
                    if (Math.Abs(d12) > limit)
                        return false;
                }

                return true;
            }
        }

        public Vector3 GetPosition()
        {
            return MakeVector3(m03, m13, m23);
        }

        public void SetTRS(Vector3 pos, Quaternion q, Vector3 s)
        {
            this = TRS(pos, q, s);
        }

        public static Matrix4x4 operator *(Matrix4x4 a, Matrix4x4 b)
        {
            Matrix4x4 r = zero;
            for (int i = 0; i < 4; i++)
            {
                for (int j = 0; j < 4; j++)
                {
                    float sum = 0f;
                    for (int k = 0; k < 4; k++)
                    {
                        sum += a[i, k] * b[k, j];
                    }
                    r[i, j] = sum;
                }
            }
            return r;
        }

        public static Vector4 operator *(Matrix4x4 m, Vector4 v)
        {
            return MakeVector4(
                m.m00 * v.x + m.m01 * v.y + m.m02 * v.z + m.m03 * v.w,
                m.m10 * v.x + m.m11 * v.y + m.m12 * v.z + m.m13 * v.w,
                m.m20 * v.x + m.m21 * v.y + m.m22 * v.z + m.m23 * v.w,
                m.m30 * v.x + m.m31 * v.y + m.m32 * v.z + m.m33 * v.w);
        }

        public static bool operator ==(Matrix4x4 a, Matrix4x4 b)
        {
            return a.Equals(b);
        }

        public static bool operator !=(Matrix4x4 a, Matrix4x4 b)
        {
            return !a.Equals(b);
        }

        public override bool Equals(object obj)
        {
            if (!(obj is Matrix4x4))
                return false;
            return Equals((Matrix4x4)obj);
        }

        public bool Equals(Matrix4x4 other)
        {
            return m00 == other.m00 && m01 == other.m01 && m02 == other.m02 && m03 == other.m03
                && m10 == other.m10 && m11 == other.m11 && m12 == other.m12 && m13 == other.m13
                && m20 == other.m20 && m21 == other.m21 && m22 == other.m22 && m23 == other.m23
                && m30 == other.m30 && m31 == other.m31 && m32 == other.m32 && m33 == other.m33;
        }

        public override int GetHashCode()
        {
            unchecked
            {
                int h = 17;
                h = h * 31 + m00.GetHashCode();
                h = h * 31 + m01.GetHashCode();
                h = h * 31 + m02.GetHashCode();
                h = h * 31 + m03.GetHashCode();
                h = h * 31 + m10.GetHashCode();
                h = h * 31 + m11.GetHashCode();
                h = h * 31 + m12.GetHashCode();
                h = h * 31 + m13.GetHashCode();
                h = h * 31 + m20.GetHashCode();
                h = h * 31 + m21.GetHashCode();
                h = h * 31 + m22.GetHashCode();
                h = h * 31 + m23.GetHashCode();
                h = h * 31 + m30.GetHashCode();
                h = h * 31 + m31.GetHashCode();
                h = h * 31 + m32.GetHashCode();
                h = h * 31 + m33.GetHashCode();
                return h;
            }
        }

        public override string ToString()
        {
            return string.Format(
                "Matrix4x4(\n{0:F5}\t{1:F5}\t{2:F5}\t{3:F5}\n{4:F5}\t{5:F5}\t{6:F5}\t{7:F5}\n{8:F5}\t{9:F5}\t{10:F5}\t{11:F5}\n{12:F5}\t{13:F5}\t{14:F5}\t{15:F5})",
                m00, m01, m02, m03,
                m10, m11, m12, m13,
                m20, m21, m22, m23,
                m30, m31, m32, m33);
        }

        private static Vector3 MakeVector3(float x, float y, float z)
        {
            Vector3 v = default(Vector3);
            v.x = x;
            v.y = y;
            v.z = z;
            return v;
        }

        private static Vector4 MakeVector4(float x, float y, float z, float w)
        {
            Vector4 v = default(Vector4);
            v.x = x;
            v.y = y;
            v.z = z;
            v.w = w;
            return v;
        }

        private static Quaternion MakeQuaternion(float x, float y, float z, float w)
        {
            Quaternion q = default(Quaternion);
            q.x = x;
            q.y = y;
            q.z = z;
            q.w = w;
            return q;
        }
    }
}

