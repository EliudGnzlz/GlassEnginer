using System;

namespace UnityEngine
{
    // ==========================================
    // PAQUETE F-DUNGEON — piezas chicas de la fachada
    // ==========================================
    // Las piezas que el censo del Dungeon Procedural midió como
    // tapón de sus 12 scripts: Random de Unity, Gizmos, el enum de
    // interacción con triggers y el espacio de nombres de Visual
    // Scripting. (La jerarquía de Transform vive en UnityEngine.cs
    // con su puente nativo; los Mathf de enteros, en UnityEngine.cs.)

    /// <summary>Espacio de referencia de Rotate/Translate, como Unity.</summary>
    public enum Space
    {
        World = 0,
        Self = 1,
    }

    /// <summary>Qué hace una consulta de física con los triggers.</summary>
    public enum QueryTriggerInteraction
    {
        UseGlobal = 0,
        Ignore = 1,
        Collide = 2,
    }

    /// <summary>
    /// El generador aleatorio de Unity. Estado propio con semilla
    /// (InitState), como Unity: Range de enteros devuelve
    /// [min, max) — el max es EXCLUSIVO — y el de flotantes
    /// [min, max]. Por defecto se siembra con el reloj.
    /// </summary>
    public static class Random
    {
        private static System.Random s_rng = new(unchecked((int)DateTime.UtcNow.Ticks));

        public static void InitState(int seed) => s_rng = new System.Random(seed);

        /// <summary>Flotante en [0, 1).</summary>
        public static float value => (float)s_rng.NextDouble();

        public static int Range(int minInclusive, int maxExclusive)
        {
            if (minInclusive > maxExclusive)
                (minInclusive, maxExclusive) = (maxExclusive, minInclusive);
            if (minInclusive == maxExclusive)
                return minInclusive;
            return s_rng.Next(minInclusive, maxExclusive);
        }

        public static float Range(float minInclusive, float maxInclusive)
        {
            if (minInclusive > maxInclusive)
                (minInclusive, maxInclusive) = (maxInclusive, minInclusive);
            return (float)(minInclusive + s_rng.NextDouble() * (maxInclusive - minInclusive));
        }

        /// <summary>Punto aleatorio dentro de la esfera unidad (volumen uniforme).</summary>
        public static Vector3 insideUnitSphere
        {
            get
            {
                // Rechazo: uniforme de verdad dentro de la esfera.
                while (true)
                {
                    var p = new Vector3(Range(-1f, 1f), Range(-1f, 1f), Range(-1f, 1f));
                    if (p.sqrMagnitude <= 1f)
                        return p;
                }
            }
        }

        /// <summary>Punto aleatorio sobre la superficie de la esfera unidad.</summary>
        public static Vector3 onUnitSphere
        {
            get
            {
                var p = insideUnitSphere;
                return p.sqrMagnitude > 0.0001f ? p.normalized : Vector3.forward;
            }
        }

        /// <summary>Punto aleatorio dentro del círculo unidad.</summary>
        public static Vector2 insideUnitCircle
        {
            get
            {
                while (true)
                {
                    var p = new Vector2(Range(-1f, 1f), Range(-1f, 1f));
                    if (p.sqrMagnitude <= 1f)
                        return p;
                }
            }
        }

        /// <summary>Rotación aleatoria uniforme (alias de Unity).</summary>
        public static Quaternion rotation => rotationUniform;

        /// <summary>Rotación aleatoria uniforme.</summary>
        public static Quaternion rotationUniform
        {
            get
            {
                // Método de Shoemake: uniforme sobre SO(3).
                double u1 = s_rng.NextDouble(), u2 = s_rng.NextDouble(), u3 = s_rng.NextDouble();
                double r1 = Math.Sqrt(1 - u1), r2 = Math.Sqrt(u1);
                double t1 = 2 * Math.PI * u2, t2 = 2 * Math.PI * u3;
                return new Quaternion(
                    (float)(r1 * Math.Sin(t1)), (float)(r1 * Math.Cos(t1)),
                    (float)(r2 * Math.Sin(t2)), (float)(r2 * Math.Cos(t2)));
            }
        }
    }

    /// <summary>
    /// Gizmos de depuración de Unity: en el editor de Unity dibujan
    /// ayudas visuales en la vista de escena. Aquí guardan el color
    /// y aceptan las llamadas sin dibujar nada todavía (el motor no
    /// tiene aún una capa de dibujo de gizmos en tiempo de juego);
    /// los scripts que los usan —casi siempre dentro de
    /// OnDrawGizmos, que el motor ni siquiera invoca— compilan y
    /// corren igual.
    /// </summary>
    public static class Gizmos
    {
        public static Color color { get; set; } = Color.white;
        public static Matrix4x4 matrix { get; set; } = Matrix4x4.identity;

        public static void DrawLine(Vector3 from, Vector3 to) { }
        public static void DrawRay(Vector3 from, Vector3 direction) { }
        public static void DrawRay(Ray ray) { }
        public static void DrawSphere(Vector3 center, float radius) { }
        public static void DrawWireSphere(Vector3 center, float radius) { }
        public static void DrawCube(Vector3 center, Vector3 size) { }
        public static void DrawWireCube(Vector3 center, Vector3 size) { }
        public static void DrawFrustum(Vector3 center, float fov, float maxRange, float minRange, float aspect) { }
    }
}

namespace Unity.VisualScripting
{
    // Espacio de nombres de compatibilidad: paquetes de Unity (como
    // el Dungeon Procedural) traen `using Unity.VisualScripting;`
    // aunque no usen ninguna API suya. Sin el espacio de nombres el
    // script ni compila. El marcador existe porque un espacio de
    // nombres vacío no deja rastro en los metadatos del ensamblado
    // y el `using` seguiría sin resolver desde otro proyecto; no es
    // una API: si un script usa tipos reales de Visual Scripting,
    // seguirá sin compilar y se medirá.
    /// <summary>Marcador del espacio de nombres de compatibilidad.</summary>
    public static class GlassVisualScriptingCompat
    {
    }
}
