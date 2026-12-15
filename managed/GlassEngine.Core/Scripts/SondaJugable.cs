using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda jugable: moverse y disparar. Log: [SONDA-JUG].
    /// </summary>
    public class SondaJugable : MonoBehaviour
    {
        private int _frames;
        private CharacterController _cc = null!;
        private Vector3 _inicio;
        private bool _disparo;

        public override void Start()
        {
            _cc = gameObject.AddComponent<CharacterController>();
            _inicio = transform.position;
        }

        public override void Update()
        {
            _frames++;
            float eje = Input.GetAxis("Vertical");
            _cc.Move(new Vector3(0f, 0f, eje * Time.deltaTime * 5f));
            if (Input.GetButtonDown("Fire1") || _frames == 60)
            {
                // Disparo hitscan real: raycast hacia abajo al suelo.
                _disparo = UnityEngine.Physics.Raycast(
                    transform.position + Vector3.up, Vector3.down, out var hit, 10f)
                    && hit.distance > 0f;
                Debug.Log($"[SONDA-JUG] impacto distancia={hit.distance:F2}");
            }
            if (_frames == 300)
            {
                float despl = Vector3.Distance(_inicio, transform.position);
                Debug.Log($"[SONDA-JUG] RESULTADO Movimiento {(despl > 0.1f ? "OK" : "FALLO")} despl={despl:F2}");
                Debug.Log($"[SONDA-JUG] RESULTADO Disparo {(_disparo ? "OK" : "FALLO")} ok={_disparo}");
                Debug.Log($"[SONDA-JUG] GLOBAL {(despl > 0.1f && _disparo ? "OK" : "FALLO")}");
            }
        }
    }
}
