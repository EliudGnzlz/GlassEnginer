using System;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda real del Stop de una escena grande tipo canvas HUD para el
/// test E2E Rust+CoreCLR+C# (crates/glass_scripting/tests/
/// stop_teardown_e2e.rs). Cada instancia hace en sus callbacks la
/// limpieza típica estilo Unity que dejaba el teardown en O(n²):
/// desuscribirse de un evento estático con miles de suscriptores,
/// buscar un manager ausente con FindObjectOfType y destruir su
/// propio GameObject en OnDestroy. Los contadores los mide el lado
/// C# (StopTeardownProbe), no un `true` escrito: si el teardown se
/// saltara callbacks para ir rápido, el test lo vería.
/// </summary>
public sealed class SondaStopTeardown : MonoBehaviour
{
    public static int AwakeCount;
    public static int OnDisableCount;
    public static int OnDestroyCount;
    public static int BusquedasSinResultado;

    // Referencias serializadas cruzadas, como un HUD real.
    public GameObject? referenciaA;
    public GameObject? referenciaB;

    private static event Action? TickComun;

    private void Awake()
    {
        AwakeCount++;
        TickComun += AlTick;
    }

    private void AlTick()
    {
    }

    private void OnDisable()
    {
        OnDisableCount++;
        TickComun -= AlTick;
        // Manager ausente: la búsqueda no debe barrer todos los
        // hosts por cada OnDisable.
        if (FindObjectOfType<SondaStopAusente>() == null)
            BusquedasSinResultado++;
    }

    private void OnDestroy()
    {
        OnDestroyCount++;
        // Limpieza típica: destruir el propio objeto. En teardown
        // esto no debe barrer el registro de instancias entero.
        Destroy(gameObject);
    }
}

/// <summary>Tipo que nunca se instancia: blanco ausente de la sonda.</summary>
public sealed class SondaStopAusente : MonoBehaviour
{
}
