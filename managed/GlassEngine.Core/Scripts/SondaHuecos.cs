using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda huecos corpus con criterio real. Log: [SONDA-HUE].
    /// </summary>
    public class SondaHuecos : MonoBehaviour
    {
        private int _frames;
        private bool _meshOk;
        private bool _soOk;

        public override void Start()
        {
            var go = new GameObject("SinGeometria");
            var mc = go.AddComponent<MeshCollider>();
            _meshOk = mc != null && mc.sharedMesh == null;

            var so = ScriptableObject.CreateInstance<ScriptableObject>();
            _soOk = so != null;
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 30)
            {
                Debug.Log($"[SONDA-HUE] RESULTADO MeshColliderSinMalla {(_meshOk ? "OK" : "FALLO")} ok={_meshOk}");
                Debug.Log($"[SONDA-HUE] RESULTADO ScriptableObject {(_soOk ? "OK" : "FALLO")} ok={_soOk}");
                Debug.Log($"[SONDA-HUE] GLOBAL {(_meshOk && _soOk ? "OK" : "FALLO")}");
            }
        }
    }
}
