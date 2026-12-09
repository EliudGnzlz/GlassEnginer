using UnityEngine;
using UnityEngine.SceneManagement;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Cambiador de la prueba de DontDestroyOnLoad (DdlEscenaA): a los 3 s
    /// de juego pide el cambio a DdlEscenaB por el camino real
    /// (<see cref="SceneManager.LoadScene"/>). Una sola vez.
    /// </summary>
    public class CambiaEscenaTest : GlassBehaviour
    {
        private float _elapsed;
        private bool _pedido;

        public override void Update(float deltaTime)
        {
            if (_pedido) return;
            _elapsed += deltaTime;
            if (_elapsed >= 3.0f)
            {
                _pedido = true;
                Debug.Log("[CambiaEscenaTest] pidiendo DdlEscenaB.");
                SceneManager.LoadScene("DdlEscenaB");
            }
        }
    }
}
