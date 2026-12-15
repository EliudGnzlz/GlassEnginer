using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda callbacks colisión con criterio real. Log: [SONDA-CB].
    /// Va en la entidad que cae.
    /// </summary>
    public class SondaPlayCallbacks : MonoBehaviour
    {
        private int _frames;
        private bool _colision;
        private bool _trigger;

        public void OnCollisionEnter(UnityEngine.Collision collision)
        {
            _colision = true;
            Debug.Log($"[SONDA-CB] OnCollisionEnter con {collision.gameObject.name}");
        }

        public void OnTriggerEnter(Collider other)
        {
            _trigger = true;
            Debug.Log($"[SONDA-CB] OnTriggerEnter con {other.gameObject.name}");
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 300)
            {
                Debug.Log($"[SONDA-CB] pos={transform.position}");
                Debug.Log($"[SONDA-CB] RESULTADO Colision {(_colision ? "OK" : "FALLO")} colision={_colision}");
                Debug.Log($"[SONDA-CB] RESULTADO Trigger {(_trigger ? "OK" : "FALLO")} trigger={_trigger}");
                Debug.Log($"[SONDA-CB] GLOBAL {(_colision ? "OK" : "FALLO")}");
            }
        }
    }
}
