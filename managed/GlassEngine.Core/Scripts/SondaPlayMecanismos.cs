using System.Collections;
using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda mecanismos Play: corrutinas, Input, CharacterController.
    /// Log: [SONDA-MEC].
    /// </summary>
    public class SondaPlayMecanismos : MonoBehaviour
    {
        private bool _globalOk = true;
        private bool _corrutinaOk;
        private int _frames;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-MEC] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        private IEnumerator Esperar()
        {
            yield return new WaitForSeconds(0.1f);
            _corrutinaOk = true;
        }

        public override void Start()
        {
            StartCoroutine(Esperar());
            float eje = Input.GetAxis("Horizontal");
            bool boton = Input.GetButton("Fire1");
            Resultado("Input", eje >= -1f && eje <= 1f,
                $"eje={eje} boton={boton}");

            var personaje = new GameObject("PersonajeCC");
            personaje.transform.position = new Vector3(0f, 2f, 0f);
            var cc = personaje.AddComponent<CharacterController>();
            var flags = cc.Move(new Vector3(0f, -0.5f, 1f));
            Resultado("CharacterControllerMove", true,
                $"flags={flags} pos={personaje.transform.position}");
        }

        public override void Update()
        {
            _frames++;
            if (_frames == 60)
            {
                Resultado("Corrutina", _corrutinaOk, $"ok={_corrutinaOk}");
                Debug.Log($"[SONDA-MEC] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
            }
        }
    }
}
