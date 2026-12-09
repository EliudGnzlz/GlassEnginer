using UnityEngine;
using UnityEngine.SceneManagement;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Guardián de la prueba de DontDestroyOnLoad (DdlEscenaA): en Start
    /// se marca con <see cref="Object.DontDestroyOnLoad"/> y en Update
    /// cuenta segundos y bobina en Y. La prueba es el log: tras el cambio
    /// a DdlEscenaB el contador debe SEGUIR (4, 5, 6...) y no reiniciarse
    /// en 1 (eso delataría que la instancia se destruyó y se recreó), y
    /// el objeto debe seguir bobinando en la escena nueva.
    /// </summary>
    public class DontDestroyTest : GlassBehaviour
    {
        private float _elapsed;
        private int _ultimoSegundo;
        private Vector3 _base;

        public override void Start()
        {
            _base = Position;
            UnityEngine.Object.DontDestroyOnLoad(GameObject.GetOrCreateConNombreReal(EntityId));
            Debug.Log($"[DontDestroyTest] Start: '{GameObject.GetOrCreateConNombreReal(EntityId).name}' marcado (entidad {EntityId}).");
        }

        public override void Update(float deltaTime)
        {
            _elapsed += deltaTime;
            int segundo = (int)_elapsed;
            if (segundo != _ultimoSegundo)
            {
                _ultimoSegundo = segundo;
                Debug.Log($"[DontDestroyTest] vivo {segundo}s (entidad {EntityId}).");
            }
            Position = new Vector3(_base.x, _base.y + MathF.Sin(_elapsed) * 0.3f, _base.z);
        }
    }
}
