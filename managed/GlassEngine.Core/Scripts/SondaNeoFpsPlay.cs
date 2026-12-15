using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de fundamentos Play: Instantiate, movimiento y
    /// disparo por raycast. Log: [SONDA-PLAY].
    /// </summary>
    public class SondaNeoFpsPlay : MonoBehaviour
    {
        private bool _globalOk = true;
        private int _frames;
        private GameObject _personaje;
        private Vector3 _inicio;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-PLAY] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var plantilla = new GameObject("Plantilla");
            var instancia = UnityEngine.Object.Instantiate(plantilla);
            Resultado("Instantiate", instancia != null,
                $"instancia={(instancia != null)}");

            _personaje = new GameObject("Personaje");
            _personaje.transform.position = new Vector3(0f, 2f, 0f);
            _inicio = _personaje.transform.position;

            bool impacto = UnityEngine.Physics.Raycast(
                new Vector3(0f, 5f, 0f), Vector3.down, out var hit, 20f);
            Resultado("DisparoRaycast", true,
                $"impacto={impacto} distancia={(impacto ? hit.distance : -1f)}");
        }

        public override void Update()
        {
            _frames++;
            if (_personaje != null)
                _personaje.transform.position +=
                    new Vector3(0f, 0f, Time.deltaTime * 2f);
            if (_frames == 30)
            {
                float avance = _personaje.transform.position.z - _inicio.z;
                Resultado("Movimiento", avance > 0f, $"avance={avance}");
                Debug.Log($"[SONDA-PLAY] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
            }
        }
    }
}
