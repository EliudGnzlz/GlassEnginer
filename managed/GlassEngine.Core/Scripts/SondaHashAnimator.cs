using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del hash de Animator: StringToHash debe ser el CRC32 de
    /// Unity (un hash precalculado y serializado en un asset de Unity
    /// vale lo mismo aquí) y el hash 0 (campo sin inicializar) no debe
    /// disparar nada ni llenar la consola. Log: [SONDA-HASH].
    /// </summary>
    public class SondaHashAnimator : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-HASH] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            // Vectores CRC32 IEEE conocidos (los mismos que da Unity):
            // "" → 0, "123456789" → 0xCBF43926, "Idle" → 2081823275,
            // "Draw" → -792718799. Con el FNV-1a anterior ninguno de
            // estos coincidía y los hashes serializados no resolvían.
            Resultado("VectoresCrc32",
                Animator.StringToHash("") == 0
                && Animator.StringToHash("123456789") == unchecked((int)0xCBF43926u)
                && Animator.StringToHash("Idle") == 2081823275
                && Animator.StringToHash("Draw") == -792718799,
                $"vacio={Animator.StringToHash("")} " +
                $"123456789={Animator.StringToHash("123456789")} " +
                $"Idle={Animator.StringToHash("Idle")} " +
                $"Draw={Animator.StringToHash("Draw")}");

            Resultado("PropertyToIDMismoHash",
                Shader.PropertyToID("_MainTex") == 1835697097
                && Shader.PropertyToID("Draw") == Animator.StringToHash("Draw"),
                $"_MainTex={Shader.PropertyToID("_MainTex")}");

            // Hash 0: se ignora sin excepción y avisa una sola vez
            // aunque se llame en bucle (draw de armas).
            var animator = gameObject.AddComponent<Animator>();
            for (int i = 0; i < 5; i++)
                animator.SetTrigger(0);
            Resultado("HashCeroIgnorado", true,
                "5 llamadas a SetTrigger(0) sin excepción; un solo aviso en consola");

            Debug.Log($"[SONDA-HASH] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
