using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda causa segfault. Log: [SONDA-SC].
    /// </summary>
    public class SondaSegfaultCausa : MonoBehaviour
    {
        private int _frames;
        private bool _capsula;
        private bool _excepcion;

        public override void Awake()
        {
            _capsula = GetComponent<CapsuleCollider>() != null;
            try
            {
                throw new System.NullReferenceException("sonda");
            }
            catch (System.NullReferenceException)
            {
                _excepcion = true;
            }
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 30)
            {
                Debug.Log($"[SONDA-SC] RESULTADO CapsuleCollider {(_capsula ? "OK" : "FALLO")} ok={_capsula}");
                Debug.Log($"[SONDA-SC] RESULTADO Excepcion {(_excepcion ? "OK" : "FALLO")} ok={_excepcion}");
                Debug.Log($"[SONDA-SC] GLOBAL {(_capsula && _excepcion ? "OK" : "FALLO")}");
            }
        }
    }
}
