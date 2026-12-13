using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de la capa Event/VertexHelper/Vector2.
    /// Log: [SONDA-EP].
    /// </summary>
    public class SondaEventPointer : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-EP] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var evento = new Event { type = EventType.MouseDown };
            Resultado("EventPointer",
                evento.isPointer && evento.pointerType == PointerType.Mouse,
                $"isPointer={evento.isPointer} tipo={evento.pointerType}");

            int vertices;
            using (var vh = new VertexHelper())
            {
                vh.AddVert(new UIVertex { position = Vector3.zero });
                vertices = vh.currentVertCount;
            }
            Resultado("VertexHelperUsing", vertices == 1, $"vertices={vertices}");

            var v = new Vector2(3f);
            Resultado("Vector2UnValor", v.x == 3f && v.y == 3f, $"v=({v.x},{v.y})");

            Debug.Log($"[SONDA-EP] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
