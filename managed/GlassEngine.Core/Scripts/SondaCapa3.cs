using UnityEngine;
using UnityEngine.Pool;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de UnityEngine.Pool. Log: [SONDA-C3].
    /// </summary>
    public class SondaCapa3 : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-C3] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var pool = new ObjectPool<System.Text.StringBuilder>(
                () => new System.Text.StringBuilder());
            var a = pool.Get();
            a.Append("hola");
            pool.Release(a);
            var b = pool.Get();
            var lista = ListPool<int>.Get();
            lista.Add(7);
            ListPool<int>.Release(lista);
            Resultado("Pool",
                object.ReferenceEquals(a, b) && pool.CountAll == 1,
                $"countAll={pool.CountAll}");

            var x = pool.Get();
            pool.Release(x);
            bool dobleDetectado = false;
            try { pool.Release(x); }
            catch (System.InvalidOperationException) { dobleDetectado = true; }
            int antesClear = pool.CountAll;
            pool.Clear();
            Resultado("ClearYCollectionCheck",
                dobleDetectado && antesClear == 2 && pool.CountAll == 1,
                $"doble={dobleDetectado} antes={antesClear} despues={pool.CountAll}");

            Debug.Log($"[SONDA-C3] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
