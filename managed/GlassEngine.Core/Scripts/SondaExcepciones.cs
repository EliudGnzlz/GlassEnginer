using UnityEngine;
using UnityEngine.Events;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda excepciones ciclo de vida. Log: [SONDA-EX].
    /// </summary>
    public class SondaExcepciones : MonoBehaviour
    {
        private int _frames;

        public override void Awake()
        {
            var ev = new UnityEvent();
            ev.AddListener(() => throw new System.InvalidOperationException("sonda-evento"));
            ev.Invoke();
            throw new System.NullReferenceException("sonda-awake");
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 30)
                Debug.Log("[SONDA-EX] RESULTADO Vivo OK vivo=True");
            if (_frames < 30)
                throw new System.InvalidOperationException("sonda-update");
            if (_frames == 30)
                Debug.Log("[SONDA-EX] GLOBAL OK");
        }
    }
}
