// ============================================================
// Namespaces de paquetes Unity que los proyectos importados usan
// y la fachada no tenía: TMPro (TextMeshPro), UnityEngine.AI
// (NavMesh), UnityEngine.InputSystem y
// UnityEngine.Rendering.Universal (URP). Capacidad general: los
// tipos existen con la superficie habitual de Unity y se apoyan
// en los sistemas del motor (UI Text, Input clásico, movimiento
// directo hacia el destino). Límites declarados en cada tipo:
// sin atlas SDF de TMP, sin bakeo Recast de NavMesh y sin
// pipeline SRP programable.
// ============================================================

using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.Events;

namespace TMPro
{
    /// <summary>Alineación de texto TMP (valores habituales).</summary>
    public enum TextAlignmentOptions
    {
        TopLeft = 257, Top = 258, TopRight = 260,
        Left = 513, Center = 514, Right = 516,
        BottomLeft = 1025, Bottom = 1026, BottomRight = 1028,
        Justified = 8, Flush = 16,
    }

    /// <summary>Estilo de fuente TMP (bits de Unity).</summary>
    [Flags]
    public enum FontStyles
    {
        Normal = 0, Bold = 1, Italic = 2, Underline = 4,
        LowerCase = 8, UpperCase = 16, SmallCaps = 32, Strikethrough = 64,
    }

    /// <summary>Asset de fuente TMP (datos; el motor dibuja con su UI).</summary>
    public class TMP_FontAsset : ScriptableObject
    {
        public string fontName { get; set; } = string.Empty;
    }

    /// <summary>
    /// Texto TextMeshPro: se apoya en el Text de UI del motor
    /// (mismo texto/color/tamaño visibles). Sin atlas SDF ni
    /// rich-text avanzado de TMP (declarado).
    /// </summary>
    public abstract class TMP_Text : UnityEngine.UI.Text
    {
        public new TextAlignmentOptions alignment { get; set; } = TextAlignmentOptions.TopLeft;
        public new FontStyles fontStyle { get; set; } = FontStyles.Normal;
        public new TMP_FontAsset? font { get; set; }
        public new float fontSize
        {
            get => base.fontSize;
            set => base.fontSize = Mathf.RoundToInt(value);
        }
        public bool enableAutoSizing { get; set; }
        public float fontSizeMin { get; set; }
        public float fontSizeMax { get; set; }
        public bool richText { get; set; } = true;
        public float lineSpacing { get; set; }
        public float characterSpacing { get; set; }
        public float wordSpacing { get; set; }
        public Color outlineColor { get; set; } = Color.black;
        public float outlineWidth { get; set; }

        /// <summary>Texto plano sin etiquetas rich-text.</summary>
        public string GetParsedText()
        {
            string t = text ?? string.Empty;
            var sb = new System.Text.StringBuilder(t.Length);
            bool enEtiqueta = false;
            foreach (char c in t)
            {
                if (c == '<') enEtiqueta = true;
                else if (c == '>') enEtiqueta = false;
                else if (!enEtiqueta) sb.Append(c);
            }
            return sb.ToString();
        }

        public void SetText(string value) => text = value;
        public void SetText(string format, object arg0) =>
            text = string.Format(format, arg0);
    }

    /// <summary>TextMeshPro de UI (Canvas).</summary>
    public class TextMeshProUGUI : TMP_Text
    {
    }

    /// <summary>TextMeshPro de mundo (sin Canvas).</summary>
    public class TextMeshPro : TMP_Text
    {
    }

    /// <summary>Campo de entrada TMP sobre el InputField de UI.</summary>
    public class TMP_InputField : UnityEngine.UI.InputField
    {
        public TMP_Text? textComponent { get; set; }
        public TMP_Text? placeholderTMP { get; set; }
    }

    /// <summary>Desplegable TMP sobre el Dropdown de UI.</summary>
    public class TMP_Dropdown : UnityEngine.UI.Dropdown
    {
        public TMP_Text? captionTextTMP { get; set; }
        public TMP_Text? itemTextTMP { get; set; }
    }
}

namespace UnityEngine.AI
{
    /// <summary>Camino de NavMesh (puntos calculados).</summary>
    public enum NavMeshPathStatus
    {
        PathComplete,
        PathPartial,
        PathInvalid
    }

    public class NavMeshPath
    {
        public Vector3[] corners { get; internal set; } = Array.Empty<Vector3>();
        public NavMeshPathStatus status { get; internal set; } = NavMeshPathStatus.PathInvalid;
        public void ClearCorners()
        {
            corners = Array.Empty<Vector3>();
            status = NavMeshPathStatus.PathInvalid;
        }
    }

    /// <summary>Impacto de NavMesh.</summary>
    public struct NavMeshHit
    {
        public Vector3 position;
        public Vector3 normal;
        public float distance;
        public bool hit;
        public int mask;
    }

    /// <summary>
    /// Consultas NavMesh sin bakeo Recast (declarado): SamplePosition
    /// acepta el punto tal cual y CalculatePath da el segmento
    /// directo; el agente se mueve en línea recta esquivando nada.
    /// </summary>
    public static class NavMesh
    {
        public const int AllAreas = -1;
        public static bool SamplePosition(Vector3 sourcePosition, out NavMeshHit hit, float maxDistance, int areaMask)
        {
            hit = new NavMeshHit { position = sourcePosition, normal = Vector3.up, distance = 0f, hit = true, mask = areaMask };
            return true;
        }

        public static bool CalculatePath(Vector3 sourcePosition, Vector3 targetPosition, int areaMask, NavMeshPath path)
        {
            path.corners = new[] { sourcePosition, targetPosition };
            path.status = 0;
            return true;
        }

        public static int GetAreaFromName(string areaName) => 0;
    }

    /// <summary>
    /// Agente de navegación: se mueve hacia el destino a `speed`
    /// en cada FixedUpdate del host (sin evitación Recast).
    /// </summary>
    public class NavMeshAgent : Behaviour
    {
        public float radius { get; set; } = 0.5f;
        public float height { get; set; } = 2f;
        public float speed { get; set; } = 3.5f;
        public float angularSpeed { get; set; } = 120f;
        public float acceleration { get; set; } = 8f;
        public float stoppingDistance { get; set; }
        public int avoidancePriority { get; set; } = 50;
        public bool autoBraking { get; set; } = true;
        public bool updatePosition { get; set; } = true;
        public bool updateRotation { get; set; } = true;
        public bool isStopped { get; set; }
        public Vector3 destination { get; private set; }
        public NavMeshPath path { get; } = new NavMeshPath();
        public bool hasPath { get; private set; }
        public bool pathPending => false;
        public bool isOnNavMesh => true;
        public float remainingDistance =>
            hasPath ? Vector3.Distance(transform.position, destination) : 0f;
        public Vector3 desiredVelocity { get; private set; }
        public Vector3 velocity { get; private set; }

        public bool SetDestination(Vector3 target)
        {
            destination = target;
            hasPath = NavMesh.CalculatePath(transform.position, target, NavMesh.AllAreas, path);
            return hasPath;
        }

        public bool SetPath(NavMeshPath newPath)
        {
            if (newPath.corners.Length == 0) return false;
            destination = newPath.corners[newPath.corners.Length - 1];
            hasPath = true;
            return true;
        }

        public void ResetPath()
        {
            hasPath = false;
            desiredVelocity = Vector3.zero;
            velocity = Vector3.zero;
        }

        public bool Warp(Vector3 newPosition)
        {
            transform.position = newPosition;
            return true;
        }

        // Movimiento directo: lo llama el ciclo de vida del host si
        // el componente recibe FixedUpdate como Behaviour.
        private void FixedUpdate()
        {
            if (!hasPath || isStopped || !enabled) return;
            Vector3 hacia = destination - transform.position;
            hacia.y = 0f;
            float dist = hacia.magnitude;
            if (dist <= Mathf.Max(stoppingDistance, 0.05f))
            {
                desiredVelocity = Vector3.zero;
                velocity = Vector3.zero;
                return;
            }
            Vector3 dir = hacia / dist;
            desiredVelocity = dir * speed;
            velocity = desiredVelocity;
            if (updatePosition)
                transform.position += velocity * Time.fixedDeltaTime;
            if (updateRotation && dir.sqrMagnitude > 1e-6f)
                transform.rotation = Quaternion.LookRotation(dir, Vector3.up);
        }
    }

    /// <summary>Obstáculo NavMesh (datos; sin tallado Recast).</summary>
    public class NavMeshObstacle : Behaviour
    {
        public Vector3 size { get; set; } = Vector3.one;
        public Vector3 center { get; set; }
        public bool carving { get; set; }
    }
}

namespace UnityEngine.Rendering.Universal
{
    /// <summary>Datos URP de cámara (sin SRP programable, declarado).</summary>
    public class UniversalAdditionalCameraData : MonoBehaviour
    {
        public bool renderShadows { get; set; } = true;
        public bool requiresColorTexture { get; set; }
        public bool requiresDepthTexture { get; set; }
        public int rendererIndex { get; set; }
        public List<Camera> cameraStack { get; } = new List<Camera>();
    }

    /// <summary>Asset de pipeline URP (datos).</summary>
    public class UniversalRenderPipelineAsset : ScriptableObject
    {
        public bool supportsHDR { get; set; } = true;
        public float renderScale { get; set; } = 1f;
        public int msaaSampleCount { get; set; } = 1;
        public float shadowDistance { get; set; } = 50f;
    }

    /// <summary>Feature de renderer URP (datos; sin pase SRP).</summary>
    public abstract class ScriptableRendererFeature : ScriptableObject
    {
        public bool isActive { get; set; } = true;
        public virtual void Create() { }
        public void SetActive(bool active) => isActive = active;
    }

    /// <summary>Calcomanía URP (datos del proyector).</summary>
    public enum DecalScaleMode
    {
        ScaleInvariant,
        InheritFromHierarchy
    }

    public class DecalProjector : MonoBehaviour
    {
        public Material? material { get; set; }
        public Vector3 size { get; set; } = Vector3.one;
        public Vector3 pivot { get; set; }
        public float drawDistance { get; set; } = 1000f;
        public float fadeScale { get; set; } = 1f;
        public DecalScaleMode scaleMode { get; set; } = DecalScaleMode.ScaleInvariant;
        public float startFadeDistance { get; set; }
        public float endFadeDistance { get; set; }
        public float angleFade { get; set; } = 180f;
        public uint renderingLayerMask { get; set; } = 1;
        public Vector2 uvScale { get; set; } = Vector2.one;
        public Vector2 uvBias { get; set; }
    }
}

namespace UnityEngine
{
    /// <summary>Orden de ejecución de script (atributo de Unity).</summary>
    [AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = true)]
    public class DefaultExecutionOrderAttribute : Attribute
    {
        public int order { get; }
        public DefaultExecutionOrderAttribute(int order) => this.order = order;
    }

    /// <summary>Datos de terreno (altura muestreable; sin heightmap nativo).</summary>
    public class TerrainData : ScriptableObject
    {
        public Vector3 size { get; set; } = new Vector3(500f, 100f, 500f);
        public int heightmapResolution { get; set; } = 513;
        public float[,] GetHeights(int xBase, int yBase, int width, int height) =>
            new float[height, width];
        public float GetHeight(int x, int y) => 0f;
        public float GetInterpolatedHeight(float x, float y) => 0f;
        public int alphamapWidth { get; set; } = 512;
        public int alphamapHeight { get; set; } = 512;
        public int alphamapLayers { get; set; } = 1;
        public int alphamapResolution { get; set; } = 512;
        public float[,,] GetAlphamaps(int x, int y, int width, int height) =>
            new float[height, width, alphamapLayers];
        public void SetAlphamaps(int x, int y, float[,,] map) { }
    }

    /// <summary>
    /// Terreno de Unity: componente con su TerrainData y muestreo de
    /// altura (plano a la altura del transform sin heightmap nativo,
    /// declarado).
    /// </summary>
    /// <summary>Collider del terreno, como en Unity.</summary>
    public class TerrainCollider : Collider
    {
        public TerrainData? terrainData { get; set; }
    }

    public class Terrain : Behaviour
    {
        private static readonly List<Terrain> _activos = new List<Terrain>();
        public TerrainData? terrainData { get; set; }
        public static Terrain? activeTerrain =>
            _activos.Count > 0 ? _activos[0] : null;
        public static Terrain[] activeTerrains => _activos.ToArray();
        public float SampleHeight(Vector3 worldPosition) => transform.position.y;
        private void OnEnable() { if (!_activos.Contains(this)) _activos.Add(this); }
        private void OnDisable() => _activos.Remove(this);
    }
}

namespace UnityEngine
{
    /// <summary>Modo de render de luz (valores de Unity).</summary>
    public enum LightRenderMode
    {
        Auto = 0,
        ForcePixel = 1,
        ForceVertex = 2,
    }
}

namespace UnityEngine.Rendering
{
    /// <summary>Datos de destello de lente SRP (datos).</summary>
    public class LensFlareDataSRP : ScriptableObject
    {
        public float intensity { get; set; } = 1f;
    }

    /// <summary>Componente de destello de lente SRP (datos).</summary>
    public class LensFlareComponentSRP : MonoBehaviour
    {
        public LensFlareDataSRP? lensFlareData { get; set; }
        public float intensity { get; set; } = 1f;
        public bool attenuationByLightShape { get; set; } = true;
        public bool useOcclusion { get; set; } = true;
    }
}
