using System.Collections.Generic;
using System.Text;
using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Estado compartido de la demo de inventario (drag &amp; drop
    /// estilo MMO) de la escena InventarioDemo. Las casillas y los
    /// objetos son scripts finos que reenvían los eventos del
    /// componente DragDrop (on_begin_drag / on_drop / on_drag_end) a
    /// esta clase estática, que lleva el mapa de casillas y decide:
    /// mover a casilla vacía, intercambiar (swap) en la rejilla,
    /// equipar si el tipo coincide y rechazar (volver al origen) si
    /// no. Sin acumulables: una casilla guarda como mucho un objeto.
    ///
    /// El motor ya hace su parte: al soltar sobre una casilla que
    /// acepta, encaja el objeto en su anchored; al soltar en vacío,
    /// lo devuelve a su sitio. Lo que el motor NO decide (y hace
    /// esta clase) es el swap y el rechazo por tipo: el ocupante
    /// desplazado y el objeto rechazado se mueven por C#
    /// (RectTransform.anchoredPosition escribe en el motor).
    ///
    /// Tablas fijas de la escena InventarioDemo.scene.json:
    /// rejilla 4x3 ids 20..31 (R1C1..R3C4, aceptan todo), equipo
    /// 40=Cabeza, 41=Pecho, 42=Piernas, 43=Mano (cada una solo su
    /// tipo), objetos 60=Casco(cabeza), 61=Pechera(pecho),
    /// 62=Pocion(ninguno), 63=Espada(mano).
    /// </summary>
    public static class InventarioDemoEstado
    {
        private static bool _listo;
        private static readonly Dictionary<ulong, string> NombreCasilla = new();
        private static readonly Dictionary<ulong, Vector2> AncladoCasilla = new();
        private static readonly Dictionary<ulong, string> TipoAceptado = new();
        private static readonly Dictionary<ulong, string> NombreItem = new();
        private static readonly Dictionary<ulong, string> TipoItem = new();
        private static readonly Dictionary<ulong, ulong> Ocupante = new();
        private static readonly Dictionary<ulong, ulong> CasillaDeItem = new();
        private static ulong _arrastrado;
        private static ulong _origen;

        public static void AsegurarInit()
        {
            if (_listo) return;
            _listo = true;
            // Rejilla: columnas x = 200, 336, 472, 608; filas y = 260, 396, 532.
            string[] cols = { "C1", "C2", "C3", "C4" };
            float[] xs = { 200f, 336f, 472f, 608f };
            float[] ys = { 260f, 396f, 532f };
            for (int r = 0; r < 3; r++)
            {
                for (int c = 0; c < 4; c++)
                {
                    ulong id = (ulong)(20 + r * 4 + c);
                    NombreCasilla[id] = $"R{r + 1}{cols[c]}";
                    AncladoCasilla[id] = new Vector2(xs[c], -ys[r]);
                    Ocupante[id] = 0;
                }
            }
            // Equipo: x = 1340; y = 260, 396, 532, 668.
            (ulong id, string nombre, string tipo, float y)[] equipo =
            {
                (40, "Cabeza", "cabeza", 260f),
                (41, "Pecho", "pecho", 396f),
                (42, "Piernas", "piernas", 532f),
                (43, "Mano", "mano", 668f),
            };
            foreach (var (id, nombre, tipo, y) in equipo)
            {
                NombreCasilla[id] = nombre;
                AncladoCasilla[id] = new Vector2(1340f, -y);
                TipoAceptado[id] = tipo;
                Ocupante[id] = 0;
            }
            (ulong id, string nombre, string tipo, ulong casilla)[] items =
            {
                (60, "Casco", "cabeza", 20),
                (61, "Pechera", "pecho", 21),
                (62, "Pocion", "ninguno", 22),
                (63, "Espada", "mano", 23),
            };
            foreach (var (id, nombre, tipo, casilla) in items)
            {
                NombreItem[id] = nombre;
                TipoItem[id] = tipo;
                Ocupante[casilla] = id;
                CasillaDeItem[id] = casilla;
            }
            Debug.Log("[InventarioDemo] ESTADO INICIAL " + TextoEstado());
        }

        private static string TextoEstado()
        {
            var sb = new StringBuilder();
            for (int r = 0; r < 3; r++)
            {
                for (int c = 0; c < 4; c++)
                {
                    ulong id = (ulong)(20 + r * 4 + c);
                    sb.Append($"{NombreCasilla[id]}={NombreDe(Ocupante[id])} ");
                }
            }
            sb.Append("| ");
            foreach (ulong id in new ulong[] { 40, 41, 42, 43 })
            {
                sb.Append($"{NombreCasilla[id]}={NombreDe(Ocupante[id])} ");
            }
            return sb.ToString().TrimEnd();
        }

        private static string NombreDe(ulong item)
        {
            return item == 0 ? "-" : NombreItem[item];
        }

        private static void Mover(ulong item, Vector2 anclado)
        {
            var go = GameObject.GetOrCreate(item, NombreItem[item]);
            var rt = go.GetComponent<RectTransform>() ?? go.AddComponent<RectTransform>();
            rt.anchoredPosition = anclado;
        }

        public static void AlEmpezar(ulong item)
        {
            AsegurarInit();
            _arrastrado = item;
            _origen = CasillaDeItem[item];
            Debug.Log($"[InventarioDemo] BEGIN objeto={NombreItem[item]} casilla_origen={NombreCasilla[_origen]}");
        }

        public static void AlSoltarEn(ulong casilla)
        {
            AsegurarInit();
            ulong item = DragDrop.DraggedEntityId;
            if (item == 0 || item != _arrastrado)
            {
                Debug.Log($"[InventarioDemo] AVISO suelta sin arrastre coherente: casilla={NombreCasilla[casilla]} arrastrado_motor={item} registrado={_arrastrado}");
                return;
            }
            ulong origen = _origen;
            if (casilla == origen)
            {
                Debug.Log($"[InventarioDemo] SIN CAMBIO objeto={NombreItem[item]} soltado en su misma casilla {NombreCasilla[casilla]}");
                LogEstado();
                return;
            }
            if (TipoAceptado.TryGetValue(casilla, out string aceptado) && TipoItem[item] != aceptado)
            {
                // Rechazo por tipo: el motor ya encajó el objeto en la
                // casilla; se devuelve a mano a su casilla de origen.
                Mover(item, AncladoCasilla[origen]);
                Debug.Log($"[InventarioDemo] RECHAZADO objeto={NombreItem[item]} (tipo {TipoItem[item]}) en {NombreCasilla[casilla]} (acepta {aceptado}): vuelve a {NombreCasilla[origen]}");
                LogEstado();
                return;
            }
            ulong ocupante = Ocupante[casilla];
            if (ocupante == 0)
            {
                Ocupante[origen] = 0;
                Ocupante[casilla] = item;
                CasillaDeItem[item] = casilla;
                Debug.Log($"[InventarioDemo] MOVER objeto={NombreItem[item]} de {NombreCasilla[origen]} a {NombreCasilla[casilla]}");
            }
            else
            {
                Mover(ocupante, AncladoCasilla[origen]);
                Ocupante[origen] = ocupante;
                CasillaDeItem[ocupante] = origen;
                Ocupante[casilla] = item;
                CasillaDeItem[item] = casilla;
                Debug.Log($"[InventarioDemo] INTERCAMBIO objeto={NombreItem[item]} <-> {NombreItem[ocupante]}: {NombreItem[item]} a {NombreCasilla[casilla]}, {NombreItem[ocupante]} a {NombreCasilla[origen]}");
            }
            LogEstado();
        }

        public static void AlTerminar(ulong item)
        {
            AsegurarInit();
            if (DragDrop.DropTargetEntityId == 0)
            {
                Debug.Log($"[InventarioDemo] FIN SIN DESTINO objeto={NombreItem[item]}: soltado en vacio, el motor lo devuelve a {NombreCasilla[CasillaDeItem[item]]}; estado sin cambios");
                LogEstado();
            }
            _arrastrado = 0;
        }

        private static void LogEstado()
        {
            Debug.Log("[InventarioDemo] ESTADO " + TextoEstado());
        }
    }

    /// <summary>Guión de cada objeto arrastrable de la demo.</summary>
    public class InventarioDemoItem : GlassBehaviour
    {
        public override void Start()
        {
            InventarioDemoEstado.AsegurarInit();
        }

        public void AlEmpezarArrastre()
        {
            InventarioDemoEstado.AlEmpezar(EntityId);
        }

        public void AlTerminarArrastre()
        {
            InventarioDemoEstado.AlTerminar(EntityId);
        }
    }

    /// <summary>Guión de cada casilla (rejilla y equipo) de la demo.</summary>
    public class InventarioDemoCasilla : GlassBehaviour
    {
        public void AlSoltar()
        {
            InventarioDemoEstado.AlSoltarEn(EntityId);
        }
    }
}
