using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda sintética del frente DemoFacility .142: un objeto
/// serializado estilo save-system genérico (sin nombres de ningún
/// paquete) cuya clave de identidad autorada se sustituye UNA vez
/// por su clave de instancia al inicializarse, y cuya Initialise
/// recursa por padres e hijos buscando objetos serializados de la
/// jerarquía. Si el motor reaplica el sobre serializado sobre la
/// instancia viva, la clave vuelve a la autorada y la siguiente
/// Initialise intenta cambiarla otra vez: error de clave y
/// reentrada recursiva padre↔hijo hasta agotar la pila. Sin
/// guarda de profundidad: el arreglo es la identidad inmutable,
/// no un tope; si regresa, la sonda aborta como el caso real.
/// La ejercita SerializedObjectProbe.
/// </summary>
public sealed class SondaObjetoSerializado : MonoBehaviour
{
    /// <summary>Datos anidados serializados: la reaplicación solo
    /// debe rellenar la referencia que seguía a null.</summary>
    [System.Serializable]
    public sealed class DatosAnidados
    {
        public int valor;
        public string? texto;
    }

    /// <summary>Clave autorada en el sobre; Initialise la sustituye
    /// por la clave de instancia (negativa, como un objeto creado
    /// en runtime) una sola vez.</summary>
    public int claveSerializacion;

    /// <summary>Contador que el runtime muta tras inicializar: la
    /// reaplicación del sobre no debe devolverlo al autorado.</summary>
    public int contadorRuntime;

    public DatosAnidados datos = new();

    private bool _inicializado;

    public static int LlamadasInitialise;
    public static int ErroresClave;
    public static int ProfundidadMaxima;
    private static int s_profundidad;

    public static void ReiniciarContadores()
    {
        LlamadasInitialise = 0;
        ErroresClave = 0;
        ProfundidadMaxima = 0;
        s_profundidad = 0;
    }

    /// <summary>Clave de instancia estable de este objeto.</summary>
    public int ClaveInstancia => -GetInstanceID();

    public void Initialise()
    {
        LlamadasInitialise++;
        s_profundidad++;
        if (s_profundidad > ProfundidadMaxima)
            ProfundidadMaxima = s_profundidad;
        try
        {
            if (!_inicializado)
            {
                _inicializado = true;
                claveSerializacion = ClaveInstancia;
                contadorRuntime = 123;
                datos.valor = 99;
                RecursarJerarquia();
            }
            else if (claveSerializacion != ClaveInstancia)
            {
                // La clave ya fijada volvió a la autorada (sobre
                // reaplicado): intentar cambiarla otra vez es el
                // error observado y reentra en la jerarquía.
                ErroresClave++;
                RecursarJerarquia();
            }
            // Inicializado y clave estable: no-op, sin recursión.
        }
        finally
        {
            s_profundidad--;
        }
    }

    private void RecursarJerarquia()
    {
        // Padre primero, luego hijos: la forma recursiva típica de
        // un sistema de guardado que registra la jerarquía entera.
        Transform? padre = transform.parent;
        padre?.gameObject.GetComponent<SondaObjetoSerializado>()?.Initialise();
        int hijos = transform.childCount;
        for (int i = 0; i < hijos; i++)
        {
            transform.GetChild(i)?.gameObject
                .GetComponent<SondaObjetoSerializado>()?.Initialise();
        }
    }
}
