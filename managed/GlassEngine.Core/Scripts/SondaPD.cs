using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>Gráfico personalizado de la sonda P-D.</summary>
    public class GraficoSondaPD : MaskableGraphic
    {
        protected override void OnPopulateMesh(VertexHelper vh)
        {
            vh.Clear();
            vh.AddVert(new Vector3(0f, 0f, 0f), Color.white, Vector2.zero);
            vh.AddVert(new Vector3(10f, 0f, 0f), Color.white, Vector2.right);
            vh.AddVert(new Vector3(10f, 10f, 0f), Color.white, Vector2.one);
            vh.AddVert(new Vector3(0f, 10f, 0f), Color.white, Vector2.up);
            vh.AddTriangle(0, 1, 2);
            vh.AddTriangle(2, 3, 0);
        }
    }

    /// <summary>
    /// Sonda P-D: Graphic personalizado con OnPopulateMesh y
    /// malla medible vía CanvasRenderer. Log: [SONDA-PD].
    /// </summary>
    public class SondaPD : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-PD] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var grafico = gameObject.AddComponent<GraficoSondaPD>();
            grafico.SetAllDirty();
            grafico.Rebuild(CanvasUpdate.PreRender);
            var mesh = grafico.canvasRenderer.GetMesh();
            Resultado("OnPopulateMesh",
                mesh != null && mesh.vertexCount == 4 && mesh.triangles.Length == 6,
                $"verts={mesh?.vertexCount} tris={mesh?.triangles.Length}");

            grafico.CrossFadeAlpha(0.5f, 0.1f, true);
            grafico.canvasRenderer.SetAlpha(0.25f);
            Resultado("GraphicCanvasRenderer",
                grafico.color.a == 0.5f &&
                grafico.canvasRenderer.GetAlpha() == 0.25f,
                $"alfa={grafico.color.a} crAlfa={grafico.canvasRenderer.GetAlpha()}");

            var vh = new VertexHelper();
            var quad = new UIVertex[4];
            for (int i = 0; i < 4; i++)
            {
                quad[i] = UIVertex.simpleVert;
                quad[i].position = new Vector3(i, i, 0f);
            }
            vh.AddUIVertexQuad(quad);
            var mesh2 = new Mesh();
            vh.FillMesh(mesh2);
            Resultado("VertexHelper",
                vh.currentVertCount == 4 && vh.currentIndexCount == 6 &&
                mesh2.vertexCount == 4 && mesh2.triangles.Length == 6,
                $"verts={vh.currentVertCount} indices={vh.currentIndexCount}");

            Debug.Log($"[SONDA-PD] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
