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

        // ---- Cableado HUD sintético (frente .142) ----
        // Atributo con el nombre de Unity pero de OTRA copia: simula
        // el [SerializeField] de una base precompilada (DLL de
        // paquete), cuya identidad no es la de la fachada.
        public sealed class SerializeFieldAttribute : System.Attribute
        {
        }

        public abstract class ContadorBase : MonoBehaviour
        {
            [UnityEngine.SerializeField]
            private GameObject? m_Contents;

            public GameObject? Contents => m_Contents;
        }

        public sealed class ContadorHud : ContadorBase
        {
            // Sufijo explícito: [SerializeField] a secas es ambiguo
            // entre UnityEngine.SerializeField (using) y el atributo
            // foráneo anidado de arriba (CS1614); el foráneo es el
            // que esta sonda quiere medir.
            [SerializeFieldAttribute]
            private GameObject? m_Foraneo;

            public GameObject? Foraneo => m_Foraneo;
        }

        [ExecuteAlways]
        public sealed class ContadorAwake : MonoBehaviour
        {
            [UnityEngine.SerializeField]
            private GameObject? m_Contents;

            public static int AwakeVioContents = -1;

            private void Awake()
            {
                AwakeVioContents = m_Contents is not null ? 1 : 0;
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
            public int HudContents;
            public int HudForaneo;
            public int AwakeVioContents;
            // .153 lote: Awake no corre durante la primera pasada;
            // la segunda rellena la referencia y Awake la ve.
            public int LoteAwakeTrasPrimera;
            public int LoteSegundaCodigo;
            public int LoteAwakeVioContents;
            public int SoParametrosVistos;
            public int SoOnEnableHijo;
            public int SoOnEnableContenedor;
            public int SoSegundaMismaInstancia;
            // .152 ciclo SO domain reload (deltas, idempotente).
            public int SoRegistroTrasDisable;
            public int SoRegistroTrasEnable;
            public int SoBlinkTrasEnable;
            public int SoDeltaOnDisableCiclo1;
            public int SoDeltaOnEnableCiclo1;
            public int SoDeltaOnEnableCiclo2;
            public int SoRegistroTrasCiclo2;
            public int SoReentranteDeltaOnDisable;
            public int SoReentranteDeltaOnEnable;
            public int SoSecuenciaCiclo;
        }

        // Pasadas .152 ya corridas en este proceso (2 ciclos SO
        // por pasada); ver descuento en la sección SO de Medir.
        private static int s_ciclosSonda152;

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

            // Cableado HUD: campo privado heredado m_Contents y
            // campo privado con [SerializeField] de otra copia,
            // ambos referencias de escena ($ref entity) como las
            // emite el ripper. Antes: m_Foraneo se ignoraba
            // ("no tiene un campo serializable") y nacía null.
            var contenido = new GameObject("SondaHudContenido");
            string hudJson = "{\"m_Contents\":{\"$ref\":{\"entity\":"
                + contenido.EntityId
                + "}},\"m_Foraneo\":{\"$ref\":{\"entity\":"
                + contenido.EntityId + "}}}";
            var contador = new ContadorHud();
            using (JsonDocument doc = JsonDocument.Parse(hudJson))
                Hosting.SerializedFields.Apply(contador, doc.RootElement, Warn);
            r.HudContents = contador.Contents is not null ? 1 : 0;
            r.HudForaneo = contador.Foraneo is not null ? 1 : 0;

            // Orden sobre/Awake: reactivar al aplicar el sobre no
            // puede despertar Awake antes de los campos (Unity
            // deserializa primero). Antes Awake veía m_Contents
            // null (NRE en el HUD real) y la reaplicación llegaba
            // rechazada por ya despierto.
            ContadorAwake.AwakeVioContents = -1;
            var goContador = new GameObject("SondaHudAwake");
            var host = new Hosting.MonoBehaviourHost(typeof(ContadorAwake))
            {
                EntityId = goContador.EntityId,
            };
            host.Awake();
            goContador.SetActive(false);
            string sobre = "{\"v\":1,\"name\":\"SondaHudAwake\",\"active\":true,"
                + "\"fields\":{\"m_Contents\":{\"$ref\":{\"entity\":"
                + contenido.EntityId + "}}}}";
            host.ApplyScriptData(System.Text.Encoding.UTF8.GetBytes(sobre));
            // .153: Awake ya no corre dentro de la aplicación del
            // sobre; corre diferido (BeginFrame). Aquí se entrega
            // la activación ya fuera de la aplicación.
            host.NotifyActiveChanged(true);
            r.AwakeVioContents = ContadorAwake.AwakeVioContents;

            // .153 lote real: primera pasada activa el objeto con
            // la referencia aún sin resolver (hermano/prefab que
            // nace después en el lote); la segunda pasada del lote
            // la rellena. Si la activación despierta Awake en la
            // primera pasada, la segunda se rechaza con -3 y el
            // campo queda null en Awake (HUD .151). Unity
            // deserializa el lote entero antes del primer Awake.
            ContadorAwake.AwakeVioContents = -1;
            var goLote = new GameObject("SondaLoteAwake");
            var hostLote = new Hosting.MonoBehaviourHost(typeof(ContadorAwake))
            {
                EntityId = goLote.EntityId,
            };
            hostLote.Awake();
            goLote.SetActive(false);
            string sobreLote1 = "{\"v\":1,\"name\":\"SondaLoteAwake\",\"active\":true,"
                + "\"fields\":{}}";
            hostLote.ApplyScriptData(System.Text.Encoding.UTF8.GetBytes(sobreLote1));
            r.LoteAwakeTrasPrimera = ContadorAwake.AwakeVioContents == -1 ? 0 : 1;
            string sobreLote2 = "{\"v\":1,\"name\":\"SondaLoteAwake\",\"active\":true,"
                + "\"fields\":{\"m_Contents\":{\"$ref\":{\"entity\":"
                + contenido.EntityId + "}}}}";
            r.LoteSegundaCodigo = hostLote.ApplyScriptData(
                System.Text.Encoding.UTF8.GetBytes(sobreLote2));
            hostLote.NotifyActiveChanged(true);
            r.LoteAwakeVioContents = ContadorAwake.AwakeVioContents;
            UnityEngine.Object.Destroy(goLote);
            UnityEngine.Object.Destroy(contenido);
            UnityEngine.Object.Destroy(goContador);

            // .146 blink primer Play: contenedor SO con sub-objeto
            // cuyo OnEnable lee la lista SerializeReference de
            // parámetros del contenedor. El campo del hijo va ANTES
            // que el de parámetros en el JSON: antes del arreglo el
            // OnEnable del hijo corría con el contenedor a medio
            // aplicar y veía 0 parámetros (grafo incompleto en frío);
            // con OnEnable diferido a fin de resolución ve 2.
            string soJson = "{\"objects\":["
                + "{\"fileID\":100,\"class\":\"GlassEngine.Core.Scripts.SondaSoContenedor\","
                + "\"name\":\"SondaSo\",\"fields\":{"
                + "\"m_Hijo\":{\"$ref\":{\"fileID\":200}},"
                + "\"m_Parametros\":["
                + Sobre(31, "AbiertosProbe/ParametroVector",
                    "{\"m_Nombre\":\"blinkTarget\",\"m_Valor\":{\"x\":1,\"y\":2,\"z\":3}}")
                + ","
                + Sobre(32, "AbiertosProbe/ParametroTrigger",
                    "{\"m_Nombre\":\"blink\"}")
                + "]}},"
                + "{\"fileID\":200,\"class\":\"GlassEngine.Core.Scripts.SondaSoHijo\","
                + "\"name\":\"SondaSoHijo\",\"fields\":{"
                + "\"m_Contenedor\":{\"$ref\":{\"fileID\":100}}}}"
                + "]}";
            using (JsonDocument doc = JsonDocument.Parse(soJson))
            {
                var contenedor = ScriptableObject.ResolverDesdeJson(
                    "sonda146", 100, doc.RootElement, null, Warn)
                    as SondaSoContenedor;
                var otra = ScriptableObject.ResolverDesdeJson(
                    "sonda146", 100, doc.RootElement, null, Warn);
                r.SoParametrosVistos = contenedor?.m_Hijo?.ParametrosVistos ?? -1;
                // .152: descontar los ciclos de domain reload que
                // esta misma sonda ya corrió en pasadas anteriores
                // del proceso (el lector Rust la llama dos veces):
                // lo medido .146 es el OnEnable de la resolución
                // en frío, exactamente 1.
                r.SoOnEnableHijo = contenedor?.m_Hijo is { } hijoSonda
                    ? hijoSonda.OnEnableVeces - 2 * s_ciclosSonda152
                    : -1;
                r.SoOnEnableContenedor = contenedor is not null
                    ? contenedor.OnEnableVeces - 2 * s_ciclosSonda152
                    : -1;
                r.SoSegundaMismaInstancia =
                    ReferenceEquals(contenedor, otra) ? 1 : 0;

                // .152 blink primer Play: ciclo SO de domain
                // reload. El contenedor registra sus parámetros
                // runtime en OnEnable y los borra en OnDisable,
                // como un grafo de movimiento. Antes del arreglo
                // no había ciclo: el OnEnable de Edit era el único
                // y el primer Play consultaba sin registrar (delta
                // 0). Deltas para que la sonda sea idempotente si
                // el lector Rust la llama dos veces en el proceso.
                if (contenedor is not null)
                {
                    // Pez .152: por el recorrido real de producción
                    // (export ResetUserStatics), no llamando al
                    // ciclo a mano: si las llamadas en RuntimeBridge
                    // faltan o se invierten, los deltas caen a 0.
                    int onEnableBase = contenedor.OnEnableVeces;
                    int onDisableBase = contenedor.OnDisableVeces;
                    int secuenciaBase = SondaSoContenedor.Secuencia.Count;
                    RuntimeBridge.ResetUserStaticsNucleo();
                    r.SoRegistroTrasDisable = contenedor.RegistroAlDeshabilitar;
                    r.SoDeltaOnDisableCiclo1 =
                        contenedor.OnDisableVeces - onDisableBase;
                    r.SoRegistroTrasEnable = contenedor.RegistroRuntime.Count;
                    r.SoDeltaOnEnableCiclo1 =
                        contenedor.OnEnableVeces - onEnableBase;
                    r.SoBlinkTrasEnable =
                        contenedor.RegistroRuntime.TryGetValue(
                            "blinkTarget", out Vector3 blinkSo)
                        && blinkSo.x == 1f && blinkSo.y == 2f && blinkSo.z == 3f
                            ? 1 : 0;
                    // Reentrancia (pez .152): el OnDisable del
                    // contenedor resuelve otro SO compartido; el
                    // conjunto cerrado le da un OnDisable y un solo
                    // OnEnable por ciclo, sin doble OnEnable.
                    SondaSoReentrante? reentrante = SondaSoContenedor.Reentrante;
                    int reOnBase = reentrante?.OnEnableVeces ?? -1;
                    int reOffBase = reentrante?.OnDisableVeces ?? -1;
                    // Segundo ciclo (Stop → Play): exactamente un
                    // OnEnable más y registro sin duplicar.
                    RuntimeBridge.ResetUserStaticsNucleo();
                    r.SoDeltaOnEnableCiclo2 =
                        contenedor.OnEnableVeces - onEnableBase;
                    r.SoRegistroTrasCiclo2 = contenedor.RegistroRuntime.Count;
                    r.SoReentranteDeltaOnDisable = reentrante is not null
                        ? reentrante.OnDisableVeces - reOffBase : -1;
                    r.SoReentranteDeltaOnEnable = reentrante is not null
                        ? reentrante.OnEnableVeces - reOnBase : -1;
                    var sec = SondaSoContenedor.Secuencia;
                    r.SoSecuenciaCiclo =
                        sec.Count - secuenciaBase == 4
                        && sec[secuenciaBase] == "off"
                        && sec[secuenciaBase + 1] == "on"
                        && sec[secuenciaBase + 2] == "off"
                        && sec[secuenciaBase + 3] == "on" ? 1 : 0;
                    s_ciclosSonda152++;
                }
            }

            return r;
        }
    }

    /// <summary>Contenedor SO sintético .146 (ver AbiertosProbe).</summary>
    public sealed class SondaSoContenedor : ScriptableObject
    {
        public SondaSoHijo? m_Hijo;

        [SerializeReference]
        public List<AbiertosProbe.ParametroGrafo> m_Parametros = new();

        public int OnEnableVeces;
        public int OnDisableVeces;

        // Registro runtime de parámetros (.152): se construye en
        // OnEnable desde la lista serializada y se borra en
        // OnDisable, como el grafo que consulta la herramienta
        // blink. Sin ciclo de domain reload quedaba el de Edit.
        public readonly Dictionary<string, Vector3> RegistroRuntime = new();

        // Orden medido del ciclo y SO resuelto desde OnDisable
        // (reentrancia, pez .152).
        public static readonly List<string> Secuencia = new();
        public static SondaSoReentrante? Reentrante;
        public int RegistroAlDeshabilitar = -1;

        public override void OnEnable()
        {
            OnEnableVeces++;
            Secuencia.Add("on");
            RegistroRuntime.Clear();
            foreach (AbiertosProbe.ParametroGrafo p in m_Parametros)
            {
                if (p is AbiertosProbe.ParametroVector v)
                    RegistroRuntime[v.m_Nombre] = v.m_Valor;
                else
                    RegistroRuntime[p.m_Nombre] = Vector3.zero;
            }
        }

        public override void OnDisable()
        {
            OnDisableVeces++;
            Secuencia.Add("off");
            RegistroRuntime.Clear();
            RegistroAlDeshabilitar = RegistroRuntime.Count;
            // Reentrancia: resolver otro SO compartido desde
            // OnDisable. El conjunto cerrado del ciclo debe
            // deshabilitarlo antes del reset y habilitarlo una
            // sola vez después.
            string json = "{\"objects\":[{\"fileID\":300,"
                + "\"class\":\"GlassEngine.Core.Scripts.SondaSoReentrante\","
                + "\"name\":\"SondaSoReentrante\",\"fields\":{}}]}";
            using JsonDocument doc = JsonDocument.Parse(json);
            Reentrante = ScriptableObject.ResolverDesdeJson(
                "sonda152-reentrante", 300, doc.RootElement, null,
                (_, _) => { }) as SondaSoReentrante;
        }
    }

    /// <summary>SO sintético .152 resuelto desde un OnDisable.</summary>
    public sealed class SondaSoReentrante : ScriptableObject
    {
        public int OnEnableVeces;
        public int OnDisableVeces;

        public override void OnEnable() => OnEnableVeces++;
        public override void OnDisable() => OnDisableVeces++;
    }

    /// <summary>Sub-objeto SO sintético .146: su OnEnable lee los
    /// parámetros del contenedor, como un nodo del grafo.</summary>
    public sealed class SondaSoHijo : ScriptableObject
    {
        public SondaSoContenedor? m_Contenedor;
        public int ParametrosVistos = -1;
        public int OnEnableVeces;


        public override void OnEnable()
        {
            OnEnableVeces++;
            ParametrosVistos = m_Contenedor?.m_Parametros.Count ?? -1;
        }
    }
}
