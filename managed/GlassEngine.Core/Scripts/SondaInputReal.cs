using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda Input real: eje mueve CC. Log: [SONDA-IN].
    /// </summary>
    public class SondaInputReal : MonoBehaviour
    {
        private int _frames;
        private CharacterController _cc = null!;
        private float _ejeMax;
        private Vector3 _inicio;

        public override void Start()
        {
            _cc = gameObject.AddComponent<CharacterController>();
            _inicio = transform.position;
        }

        public override void Update()
        {
            _frames++;
            float eje = Input.GetAxis("Vertical");
            if (Mathf.Abs(eje) > Mathf.Abs(_ejeMax))
                _ejeMax = eje;
            _cc.Move(new Vector3(0f, 0f, eje * Time.deltaTime * 5f));
            if (_frames == 300)
            {
                float despl = Vector3.Distance(_inicio, transform.position);
                bool ok = Mathf.Abs(_ejeMax) > 0.1f && despl > 0.1f;
                Debug.Log($"[SONDA-IN] RESULTADO Input {(_ejeMax != 0f ? "OK" : "FALLO")} ejeMax={_ejeMax:F2}");
                Debug.Log($"[SONDA-IN] RESULTADO Desplazamiento {(despl > 0.1f ? "OK" : "FALLO")} despl={despl:F2}");
                Debug.Log($"[SONDA-IN] GLOBAL {(ok ? "OK" : "FALLO")}");
            }
        }
    }
}
