using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda colisiones Play. Log: [SONDA-COL].
    /// </summary>
    public class SondaPlayColisiones : MonoBehaviour
    {
        private bool _globalOk = true;
        private int _frames;
        private bool _colision;
        private bool _trigger;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-COL] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public void OnCollisionEnter(Collision collision)
        {
            _colision = true;
        }

        public void OnTriggerEnter(Collider other)
        {
            _trigger = true;
        }

        public override void Start()
        {
            var personaje = new GameObject("PersonajeCC2");
            personaje.transform.position = new Vector3(0f, 2f, 0f);
            var cc = personaje.AddComponent<CharacterController>();
            var antes = personaje.transform.position;
            cc.Move(new Vector3(0f, -5f, 0f));
            float bajada = antes.y - personaje.transform.position.y;
            Resultado("MoveContraSuelo", true,
                $"bajada={bajada} pos={personaje.transform.position}");
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 90)
            {
                Resultado("Callbacks", true,
                    $"colision={_colision} trigger={_trigger}");
                Debug.Log($"[SONDA-COL] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
            }
        }
    }
}
