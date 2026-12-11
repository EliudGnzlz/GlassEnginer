using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del paquete 1 de hubs: QualitySettings, LineRenderer,
    /// HumanBodyBones + Animator.GetBoneTransform y Mesh/MeshFilter
    /// tipados, ejercitados en Play con valores reales.
    /// Log: líneas [SONDA-P1] RESULTADO ... y GLOBAL.
    /// </summary>
    public class SondaTiposAusentes : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-P1] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            // QualitySettings: leer/escribir y acotado de nivel.
            QualitySettings.vSyncCount = 2;
            QualitySettings.antiAliasing = 4;
            QualitySettings.shadowDistance = 80f;
            QualitySettings.shadows = ShadowQuality.HardOnly;
            QualitySettings.SetQualityLevel(99);
            Resultado("QualitySettings",
                QualitySettings.vSyncCount == 2 &&
                QualitySettings.antiAliasing == 4 &&
                QualitySettings.shadowDistance == 80f &&
                QualitySettings.shadows == ShadowQuality.HardOnly &&
                QualitySettings.count == 1 &&
                QualitySettings.names[0] == "Default" &&
                QualitySettings.GetQualityLevel() == 0 &&
                QualitySettings.activeColorSpace == ColorSpace.Linear,
                $"vSync={QualitySettings.vSyncCount} aa={QualitySettings.antiAliasing} " +
                $"nivel={QualitySettings.GetQualityLevel()}/{QualitySettings.count}");

            // HumanBodyBones + GetBoneTransform: enum oficial, null fiel.
            var anim = gameObject.AddComponent<Animator>();
            int huesos = 0;
            for (int i = 0; i < (int)HumanBodyBones.LastBone; i++)
                if (anim.GetBoneTransform((HumanBodyBones)i) == null) huesos++;
            Resultado("HumanBodyBones",
                (int)HumanBodyBones.Hips == 0 &&
                (int)HumanBodyBones.Head == 10 &&
                (int)HumanBodyBones.LeftHand == 17 &&
                (int)HumanBodyBones.UpperChest == 54 &&
                huesos == 55 && !anim.isHuman && anim.humanScale == 1f,
                $"huesosSinTransform={huesos} isHuman={anim.isHuman}");

            // Mesh + MeshFilter + MeshCollider.sharedMesh tipado.
            var mesh = new Mesh { name = "TrianguloSonda" };
            mesh.vertices = new[]
            {
                new Vector3(0f, 0f, 0f),
                new Vector3(2f, 0f, 0f),
                new Vector3(0f, 3f, 0f),
            };
            mesh.triangles = new[] { 0, 1, 2 };
            mesh.RecalculateNormals();
            var filtro = gameObject.AddComponent<MeshFilter>();
            filtro.sharedMesh = mesh;
            var col = gameObject.AddComponent<MeshCollider>();
            col.sharedMesh = mesh;
            Resultado("Mesh",
                mesh.vertexCount == 3 && mesh.subMeshCount == 1 &&
                mesh.bounds.center.x == 1f && mesh.bounds.center.y == 1.5f &&
                mesh.normals.Length == 3 && mesh.normals[0].z > 0.99f &&
                filtro.sharedMesh == mesh && col.sharedMesh == mesh,
                $"verts={mesh.vertexCount} centro={mesh.bounds.center} normal0={mesh.normals[0]}");

            // LineRenderer: datos, posiciones y bounds.
            var linea = gameObject.AddComponent<LineRenderer>();
            linea.positionCount = 3;
            linea.SetPosition(0, new Vector3(0f, 0f, 0f));
            linea.SetPosition(1, new Vector3(1f, 1f, 0f));
            linea.SetPosition(2, new Vector3(2f, 0f, 0f));
            linea.startWidth = 0.2f;
            linea.endWidth = 0.1f;
            linea.startColor = Color.red;
            linea.endColor = Color.green;
            var copia = new Vector3[3];
            int n = linea.GetPositions(copia);
            var grad = new Gradient();
            grad.SetKeys(
                new[]
                {
                    new GradientColorKey(Color.black, 0f),
                    new GradientColorKey(Color.white, 1f),
                },
                new[] { new GradientAlphaKey(1f, 0f), new GradientAlphaKey(0f, 1f) });
            var medio = grad.Evaluate(0.5f);
            Resultado("LineRenderer",
                linea.positionCount == 3 && n == 3 &&
                linea.GetPosition(1).y == 1f && copia[2].x == 2f &&
                linea.bounds.size.x == 2f && linea.useWorldSpace &&
                linea.startWidth == 0.2f &&
                medio.r > 0.49f && medio.r < 0.51f && medio.a == 0.5f,
                $"pos={linea.positionCount} boundsSize={linea.bounds.size} medio={medio}");

            Debug.Log($"[SONDA-P1] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
