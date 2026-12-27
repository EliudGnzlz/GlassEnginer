using System.Collections.Generic;
using System.Text.Json;
using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda E2E del bloque abiertos (blink/recarga/cursor): tipos
    /// sintéticos propios con la forma general de Unity que fallaba
    /// —listas polimórficas `[SerializeReference]` en un grafo y en
    /// un arma— alimentados con el sobre exacto que emite el ripper
    /// (`{rid, type:{class,ns,asm}, data}`), más el parámetro vector
    /// del Animator y el estado del Cursor de la fachada. Antes del
    /// arreglo el grafo nacía sin parámetros (la búsqueda por clave
    /// del parámetro vector fallaba: el ERROR blink-target) y el
    /// módulo de recarga nacía null (contador 30/60 → 30/60 → 30/60).
    /// <see cref="Medir"/> devuelve valores medidos; el test Rust
    /// aserta los dorados. Gated por GLASS_ABIERTOS=1 en el export.
    /// </summary>
    public static class AbiertosProbe
    {
        // ---- Grafo de movimiento sintético (forma general) ----
        public abstract class ParametroGrafo
        {
            public string m_Nombre = "";
        }

        public sealed class ParametroVector : ParametroGrafo
        {
            public Vector3 m_Valor;
        }

        public sealed class ParametroTrigger : ParametroGrafo
        {
        }

        public sealed class GrafoMovimiento
        {
            [SerializeReference]
            public List<ParametroGrafo> m_Parametros = new();

            [SerializeReference]
            public ParametroGrafo? m_Compartido;

            [SerializeReference]
            public ParametroGrafo? m_Nulo;

            /// <summary>Búsqueda por clave, como la herramienta blink.</summary>
            public bool TryGetVector(string clave, out Vector3 valor)
            {
                foreach (ParametroGrafo p in m_Parametros)
                {
                    if (p is ParametroVector v && v.m_Nombre == clave)
                    {
                        valor = v.m_Valor;
                        return true;
                    }
                }
                valor = Vector3.zero;
                return false;
            }
        }

        // ---- Arma sintética con módulos polimórficos ----
        public abstract class ModuloArma
        {
        }

        public sealed class ModuloRecarga : ModuloArma
        {
            public int m_Cargador;
            public int m_Reserva;
            public int m_Capacidad;

            public void Disparar()
            {
                if (m_Cargador > 0)
                    m_Cargador--;
            }

            public void Recargar()
            {
                int faltan = m_Capacidad - m_Cargador;
                int pasan = System.Math.Min(faltan, m_Reserva);
                m_Cargador += pasan;
                m_Reserva -= pasan;
            }
        }

        public sealed class Arma
        {
            [SerializeReference]
            public List<ModuloArma> m_Modulos = new();

            public ModuloRecarga? Recarga
            {
                get
                {
                    foreach (ModuloArma m in m_Modulos)
                        if (m is ModuloRecarga r)
                            return r;
                    return null;
                }
            }
        }

        /// <summary>Valores medidos del escenario, tal cual salen.</summary>
        public sealed class Resultado
        {
            public int Parametros;
            public int BlinkEncontrado;
            public float BlinkX, BlinkY, BlinkZ;
            public int CompartidoMismaInstancia;
            public int NuloEsNull;
            public int AntesCargador, AntesReserva;
            public int TrasDisparoCargador, TrasDisparoReserva;
            public int TrasRecargaCargador, TrasRecargaReserva;
            public float VectorNombreX, VectorNombreY, VectorNombreZ;
            public float VectorHashX, VectorHashY, VectorHashZ;
            public int CursorModo;
            public int CursorVisible;
        }

        private const string Ns = "GlassEngine.Core.Scripts";
        private const string Asm = "GlassEngine.Core";

        private static string Sobre(long rid, string clase, string datos) =>
            $"{{\"rid\":{rid},\"type\":{{\"class\":\"{clase}\",\"ns\":\"{Ns}\",\"asm\":\"{Asm}\"}},\"data\":{datos}}}";

        public static Resultado Medir()
        {
            var r = new Resultado();
            var avisos = new List<string>();
            void Warn(string clave, string mensaje) => avisos.Add(clave + ": " + mensaje);

            // Grafo: vector blinkTarget (1,2,3) + trigger, compartido
            // por rid y nulo rid -2, en el sobre del ripper.
            string grafoJson = "{\"m_Parametros\":["
                + Sobre(11, "AbiertosProbe/ParametroVector",
                    "{\"m_Nombre\":\"blinkTarget\",\"m_Valor\":{\"x\":1,\"y\":2,\"z\":3}}")
                + ","
                + Sobre(12, "AbiertosProbe/ParametroTrigger",
                    "{\"m_Nombre\":\"blink\"}")
                + "],\"m_Compartido\":"
                + Sobre(11, "AbiertosProbe/ParametroVector",
                    "{\"m_Nombre\":\"blinkTarget\",\"m_Valor\":{\"x\":1,\"y\":2,\"z\":3}}")
                + ",\"m_Nulo\":{\"rid\":-2,\"type\":null,\"data\":null}}";
            var grafo = new GrafoMovimiento();
            using (JsonDocument doc = JsonDocument.Parse(grafoJson))
                Hosting.SerializedFields.Apply(grafo, doc.RootElement, Warn);

            r.Parametros = grafo.m_Parametros.Count;
            bool encontrado = grafo.TryGetVector("blinkTarget", out Vector3 blink);
            r.BlinkEncontrado = encontrado ? 1 : 0;
            r.BlinkX = blink.x;
            r.BlinkY = blink.y;
            r.BlinkZ = blink.z;
            r.CompartidoMismaInstancia =
                grafo.m_Parametros.Count > 0
                && ReferenceEquals(grafo.m_Parametros[0], grafo.m_Compartido) ? 1 : 0;
            r.NuloEsNull = grafo.m_Nulo is null ? 1 : 0;

            // Arma: módulo de recarga 30/60 capacidad 30.
            string armaJson = "{\"m_Modulos\":["
                + Sobre(21, "AbiertosProbe/ModuloRecarga",
                    "{\"m_Cargador\":30,\"m_Reserva\":60,\"m_Capacidad\":30}")
                + "]}";
            var arma = new Arma();
            using (JsonDocument doc = JsonDocument.Parse(armaJson))
                Hosting.SerializedFields.Apply(arma, doc.RootElement, Warn);

            ModuloRecarga? recarga = arma.Recarga;
            r.AntesCargador = recarga?.m_Cargador ?? -1;
            r.AntesReserva = recarga?.m_Reserva ?? -1;
            recarga?.Disparar();
            r.TrasDisparoCargador = recarga?.m_Cargador ?? -1;
            r.TrasDisparoReserva = recarga?.m_Reserva ?? -1;
            recarga?.Recargar();
            r.TrasRecargaCargador = recarga?.m_Cargador ?? -1;
            r.TrasRecargaReserva = recarga?.m_Reserva ?? -1;

            // Animator vector por nombre y por hash, ida y vuelta
            // contra el almacén nativo de la entidad.
            var go = new GameObject("AbiertosProbeAnimator");
            Animator animator = go.AddComponent<Animator>();
            animator.SetVector("blinkTarget", new Vector3(4f, 5f, 6f));
            Vector3 porNombre = animator.GetVector("blinkTarget");
            r.VectorNombreX = porNombre.x;
            r.VectorNombreY = porNombre.y;
            r.VectorNombreZ = porNombre.z;
            int hash = Animator.StringToHash("blinkTarget");
            animator.SetVector(hash, new Vector3(7f, 8f, 9f));
            Vector3 porHash = animator.GetVector(hash);
            r.VectorHashX = porHash.x;
            r.VectorHashY = porHash.y;
            r.VectorHashZ = porHash.z;
            UnityEngine.Object.Destroy(go);

            // Cursor de la fachada: lockState/visible ida y vuelta.
            Cursor.lockState = CursorLockMode.Locked;
            Cursor.visible = false;
            r.CursorModo = (int)Cursor.lockState;
            r.CursorVisible = Cursor.visible ? 1 : 0;
            Cursor.lockState = CursorLockMode.None;
            Cursor.visible = true;

            return r;
        }
    }
}
