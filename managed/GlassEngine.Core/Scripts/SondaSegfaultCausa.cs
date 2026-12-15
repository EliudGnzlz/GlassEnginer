using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda causa segfault v2. Log: [SONDA-SC].
    /// </summary>
    public class SondaSegfaultCausa : MonoBehaviour
    {
        private int _frames;
        private bool _box;
        private bool _capsulaNull;
        private bool _excepcion;

        public override void Awake()
        {
            var caja = GetComponent<BoxCollider>();
            _box = caja != null && Mathf.Abs(caja.size.x - 1f) < 0.01f;
            _capsulaNull = GetComponent<CapsuleCollider>() == null;
            try
            {
                throw new System.NullReferenceException("sonda");
            }
            catch (System.NullReferenceException)
            {
                _excepcion = true;
            }
            Debug.Log($"[SONDA-SC] size={(caja != null ? caja.size.ToString() : "null")}");
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 30)
            {
                Debug.Log($"[SONDA-SC] RESULTADO BoxConValores {(_box ? "OK" : "FALLO")} ok={_box}");
                Debug.Log($"[SONDA-SC] RESULTADO CapsuleNull {(_capsulaNull ? "OK" : "FALLO")} ok={_capsulaNull}");
                Debug.Log($"[SONDA-SC] RESULTADO Excepcion {(_excepcion ? "OK" : "FALLO")} ok={_excepcion}");
                Debug.Log($"[SONDA-SC] GLOBAL {(_box && _capsulaNull && _excepcion ? "OK" : "FALLO")}");
            }
        }
    }
}
