using System;
using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de verificación de la pieza PS-5: LightProbes real sobre el
    /// registro vacío por construcción del motor.
    /// Ejecuta todas las comprobaciones de forma síncrona en Start().
    /// </summary>
    public class Ps5Probe : GlassBehaviour
    {
        private int _ok;
        private int _total;

        public override void Start()
        {
            Debug.Log("[PS5] ARRANQUE de la sonda (antes de tocar LightProbes)");
            // S1: el registro debe venir vacío de la carga de la escena.
            Check("S1 count tras carga", LightProbes.count == 0, $"count={LightProbes.count}");

            // S2: Tetrahedralize no lanza (el patrón de NeoFPS tras
            // cargar escena: esta sonda corre ya post-carga).
            string detalleS2 = "";
            bool okS2 = true;
            try
            {
                LightProbes.Tetrahedralize();
            }
            catch (Exception ex)
            {
                okS2 = false;
                detalleS2 = ex.Message;
            }
            Check("S2 Tetrahedralize no lanza", okS2, detalleS2);

            // S3: count tras Tetrahedralize.
            Check("S3 count tras Tetrahedralize", LightProbes.count == 0, $"count={LightProbes.count}");

            // S4: segunda Tetrahedralize no lanza.
            string detalleS4 = "";
            bool okS4 = true;
            try
            {
                LightProbes.Tetrahedralize();
            }
            catch (Exception ex)
            {
                okS4 = false;
                detalleS4 = ex.Message;
            }
            Check("S4 segunda Tetrahedralize no lanza", okS4, detalleS4);

            // S5: estado estable tras las dos llamadas.
            Check("S5 estado estable", LightProbes.count == 0, $"count={LightProbes.count}");

            Debug.Log($"[PS5] FIN {_ok}/{_total} OK");
        }

        private void Check(string nombre, bool ok, string detalle)
        {
            _total++;
            if (ok)
            {
                _ok++;
            }
            Debug.Log($"[PS5] {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }
    }
}
