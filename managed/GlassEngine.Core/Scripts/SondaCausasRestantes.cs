using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de causas restantes del slider (MaterialPropertyBlock
    /// por id, CanvasUpdateRegistry estático, Event).
    /// Log: [SONDA-CR].
    /// </summary>
    public class SondaCausasRestantes : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-CR] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var bloque = new MaterialPropertyBlock();
            int id = Shader.PropertyToID("_Brillo");
            bloque.SetFloat(id, 2.5f);
            bloque.SetInt(id + 1, 7);
            Resultado("PropertyBlockPorId",
                bloque.GetFloat(id) == 2.5f && bloque.GetInt(id + 1) == 7,
                $"brillo={bloque.GetFloat(id)} entero={bloque.GetInt(id + 1)}");

            var alias = new MaterialPropertyBlock();
            alias.SetFloat("_Brillo", 9.5f);
            float porId = alias.GetFloat(Shader.PropertyToID("_Brillo"));
            alias.SetFloat(Shader.PropertyToID("_Brillo"), 3.75f);
            float porNombre = alias.GetFloat("_Brillo");
            Resultado("AliasNombreId",
                porId == 9.5f && porNombre == 3.75f &&
                alias.HasProperty("_Brillo") &&
                alias.HasProperty(Shader.PropertyToID("_Brillo")),
                $"porId={porId} porNombre={porNombre}");

            var elemento = gameObject.AddComponent<UnityEngine.UI.Image>();
            CanvasUpdateRegistry.RegisterCanvasElementForLayoutRebuild(elemento);
            CanvasUpdateRegistry.UnRegisterCanvasElementForRebuild(elemento);
            Resultado("RegistroEstatico", true, "registro estático sin excepción");

            var evento = new Event { type = EventType.MouseDown, button = 0 };
            Resultado("Event",
                evento.GetTypeForControl(1) == EventType.MouseDown && evento.isMouse,
                $"tipo={evento.GetTypeForControl(1)}");

            Debug.Log($"[SONDA-CR] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
