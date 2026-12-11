// Tipo matemático Plane estilo Unity (frente núcleo, 2026-12-11):
// el plano infinito normal·p + distance = 0 con la API de Unity.
// Lo usan los scripts que proyectan puntos y rayos sobre planos
// (p. ej. el arrastre y la puntería de NeoFPS).

namespace UnityEngine
{
    public struct Plane
    {
        /// <summary>Normal del plano. En la convención de Unity debe estar normalizada para que la distancia sea una distancia real.</summary>
        public Vector3 normal;

        /// <summary>Distancia al origen en la ecuación normal·p + distance = 0.</summary>
        public float distance;

        /// <summary>Crea un plano a partir de una normal y un punto contenido en el plano.</summary>
        public Plane(Vector3 inNormal, Vector3 inPoint)
        {
            normal = Vector3.Normalize(inNormal);
            distance = -Vector3.Dot(normal, inPoint);
        }

        /// <summary>Crea un plano a partir de una normal y su distancia al origen.</summary>
        public Plane(Vector3 inNormal, float d)
        {
            normal = Vector3.Normalize(inNormal);
            distance = d;
        }

        /// <summary>Crea un plano a partir de tres puntos en sentido horario vistos desde el lado de la normal, como documenta Unity.</summary>
        public Plane(Vector3 a, Vector3 b, Vector3 c)
        {
            normal = Vector3.Normalize(Vector3.Cross(b - a, c - a));
            distance = -Vector3.Dot(normal, a);
        }

        /// <summary>Configura el plano con una normal y un punto contenido en él.</summary>
        public void SetNormalAndPosition(Vector3 inNormal, Vector3 inPoint)
        {
            normal = Vector3.Normalize(inNormal);
            distance = -Vector3.Dot(normal, inPoint);
        }

        /// <summary>Configura el plano con tres puntos en sentido horario vistos desde el lado de la normal, como documenta Unity.</summary>
        public void Set3Points(Vector3 a, Vector3 b, Vector3 c)
        {
            normal = Vector3.Normalize(Vector3.Cross(b - a, c - a));
            distance = -Vector3.Dot(normal, a);
        }

        /// <summary>Invierte la orientación del plano manteniendo los mismos puntos.</summary>
        public void Flip()
        {
            normal = -normal;
            distance = -distance;
        }

        /// <summary>Devuelve una copia del plano desplazada por el vector indicado.</summary>
        public Plane Translate(Vector3 translation)
        {
            return new Plane(normal, distance - Vector3.Dot(normal, translation));
        }

        /// <summary>Devuelve una copia del plano desplazada por el vector indicado.</summary>
        public static Plane Translate(Plane plane, Vector3 translation)
        {
            return plane.Translate(translation);
        }

        /// <summary>Devuelve el punto del plano más cercano al punto indicado.</summary>
        public Vector3 ClosestPointOnPlane(Vector3 point)
        {
            float dist = Vector3.Dot(normal, point) + distance;
            return point - normal * dist;
        }

        /// <summary>Distancia con signo desde el plano al punto. Positiva en el lado de la normal.</summary>
        public float GetDistanceToPoint(Vector3 point)
        {
            return Vector3.Dot(normal, point) + distance;
        }

        /// <summary>Indica si el punto está en el lado positivo de la normal del plano.</summary>
        public bool GetSide(Vector3 point)
        {
            return Vector3.Dot(normal, point) + distance > 0f;
        }

        /// <summary>Indica si dos puntos están en el mismo lado del plano.</summary>
        public bool SameSide(Vector3 inPt0, Vector3 inPt1)
        {
            float d0 = GetDistanceToPoint(inPt0);
            float d1 = GetDistanceToPoint(inPt1);
            return (d0 > 0f && d1 > 0f) || (d0 <= 0f && d1 <= 0f);
        }

        /// <summary>
        /// Lanza un rayo contra el plano. Devuelve true si impacta por delante del origen del rayo.
        /// Si el rayo es paralelo o apunta alejándose, enter queda a cero como en Unity.
        /// </summary>
        public bool Raycast(Ray ray, out float enter)
        {
            float vdot = Vector3.Dot(ray.direction, normal);
            float ndot = -Vector3.Dot(ray.origin, normal) - distance;

            // Si la dirección es casi paralela a la normal no hay intersección estable.
            if (Mathf.Approximately(vdot, 0f))
            {
                enter = 0f;
                return false;
            }

            enter = ndot / vdot;

            // Un cruce detrás del origen no cuenta como impacto.
            if (enter <= 0f)
            {
                enter = 0f;
                return false;
            }

            return true;
        }
    }
}
