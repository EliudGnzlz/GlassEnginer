using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>Gráfico que pinta de verdad vía OnPopulateMesh.</summary>
    public class GraficoPintado : MaskableGraphic
    {
        public Color ColorActual = Color.red;

        protected override void OnPopulateMesh(VertexHelper vh)
        {
            vh.Clear();
            // Triángulo grande en el rect local (0,0)-(200,200).
            vh.AddVert(new Vector3(0f, 0f, 0f), ColorActual, Vector2.zero);
            vh.AddVert(new Vector3(200f, 0f, 0f), ColorActual, Vector2.right);
            vh.AddVert(new Vector3(0f, 200f, 0f), ColorActual, Vector2.up);
            vh.AddTriangle(0, 1, 2);
            // Quad verde semitransparente a la derecha.
            var verde = new Color(0f, 1f, 0f, 0.5f);
            vh.AddVert(new Vector3(220f, 0f, 0f), verde, Vector2.zero);
            vh.AddVert(new Vector3(320f, 0f, 0f), verde, Vector2.right);
            vh.AddVert(new Vector3(320f, 100f, 0f), verde, Vector2.one);
            vh.AddVert(new Vector3(220f, 100f, 0f), verde, Vector2.up);
            vh.AddTriangle(3, 4, 5);
            vh.AddTriangle(5, 6, 3);
        }
    }

    /// <summary>
    /// Sonda del render de malla UI: pinta en Play y tras unos
    /// segundos cambia el triángulo a azul vía SetVerticesDirty.
    /// Log: [SONDA-RM].
    /// </summary>
    public class SondaRenderMalla : MonoBehaviour
    {
        private GraficoPintado? _grafico;
        private float _tiempo;
        private bool _cambiado;

        public override void Start()
        {
            _grafico = gameObject.AddComponent<GraficoPintado>();
            _grafico.SetVerticesDirty();
            CanvasUpdateRegistry.instance.ReconstruirSucios();
            Debug.Log("[SONDA-RM] RESULTADO Subida OK triángulo rojo + quad verde");
        }

        public override void Update()
        {
            _tiempo += Time.deltaTime;
            if (!_cambiado && _tiempo > 4f && _grafico != null)
            {
                _cambiado = true;
                _grafico.ColorActual = Color.blue;
                _grafico.SetVerticesDirty();
                CanvasUpdateRegistry.instance.ReconstruirSucios();
                Debug.Log("[SONDA-RM] RESULTADO Reconstruccion OK triángulo azul");
                Debug.Log("[SONDA-RM] GLOBAL OK");
            }
        }
    }
}
