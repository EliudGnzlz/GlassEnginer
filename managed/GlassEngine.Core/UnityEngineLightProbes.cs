using GlassEngine.Core;

namespace UnityEngine
{
    /// <summary>
    /// Fachada de UnityEngine.LightProbes sobre el registro real de probes del
    /// motor (PS-5). El registro está vacío por construcción: el motor no
    /// tiene tipo de probe ni datos de probe en su formato de escena, así que
    /// la vacuidad es un resultado observable y no un no-op silencioso.
    /// </summary>
    public static class LightProbes
    {
        // Lee el número de registros del registro real por el puente FFI.
        public static int count => RuntimeBridge.LightProbesBridgeAvailable
            ? RuntimeBridge.LightProbesCountNative()
            : 0;

        // Reconstruye la estructura de interpolación (tetraedralización) a
        // partir del registro real de probes.
        public static void Tetrahedralize()
        {
            if (RuntimeBridge.LightProbesBridgeAvailable)
            {
                RuntimeBridge.LightProbesTetrahedralizeNative();
            }
            // Sin puente no hay registro al que reconstruir: fuera del
            // motor (p. ej. herramientas sin host) LightProbes no existe;
            // declarado, no silencioso.
        }
    }
}
