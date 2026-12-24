using System;
using System.Collections.Generic;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda real de domain reload para el test E2E Rust+CoreCLR+C#
/// (crates/glass_scripting/tests/domain_reload_e2e.rs): un tipo con
/// la forma de un script de usuario (contador sin inicializador,
/// campo con inicializador, lista inicializada, readonly, evento
/// estático propio y handler suscrito a SceneManager.sceneLoaded,
/// el patrón «scene pool handlers» que se duplicaba entre Play y
/// Play). DomainReloadProbe lo muta como un primer Play, corre el
/// mismo núcleo de reset que producción
/// (ResetEstaticosUsuario.ReiniciarTipos + limpieza de suscriptores
/// de fachada) y mide los valores resultantes; ningún conteo es un
/// `true` escrito. Vive en la fachada porque el test no compila un
/// ensamblado de proyecto; en producción el reset se aplica al
/// ensamblado del proyecto cargado.
/// </summary>
public static class SondaDomainReload
{
    /// <summary>Sin inicializador: tras el reset debe volver a 0.</summary>
    public static int Contador;

    /// <summary>Con inicializador: tras el reset debe volver a 5,
    /// no a 0 (eso distingue domain reload de un simple default).</summary>
    public static int ConInicializador = 5;

    /// <summary>Lista inicializada: tras el reset, fresca y vacía.</summary>
    public static List<int> Lista = new();

    /// <summary>Readonly con inicializador: su valor de nacimiento.</summary>
    public static readonly int SoloLectura = 42;

    /// <summary>Readonly array: mutar un elemento en Play no debe
    /// sobrevivir al reset (IList fijo: Clear lanzaría).</summary>
    public static readonly int[] SoloLecturaArray = { 1, 2 };

    /// <summary>Readonly HashSet: lo añadido en Play no debe
    /// sobrevivir al reset (no es IList ni IDictionary).</summary>
    public static readonly HashSet<int> SoloLecturaSet = new() { 7 };

    /// <summary>Evento estático propio: las suscripciones del Play
    /// anterior no sobreviven al reset.</summary>
    public static event Action? AlAlgo;

    public static int LlamadasHandlerPropio;
    public static int LlamadasHandlerEscena;

    private static void HandlerPropio() => LlamadasHandlerPropio++;

    private static void HandlerEscena(
        UnityEngine.SceneManagement.Scene escena,
        UnityEngine.SceneManagement.LoadSceneMode modo)
        => LlamadasHandlerEscena++;

    /// <summary>Simula el primer Play: muta estáticos y se suscribe
    /// como haría un Awake (evento propio + SceneManager).</summary>
    public static void SimularPlay()
    {
        Contador += 7;
        ConInicializador = 99;
        Lista.Add(1);
        Lista.Add(2);
        SoloLecturaArray[0] = 99;
        SoloLecturaSet.Add(8);
        AlAlgo += HandlerPropio;
        UnityEngine.SceneManagement.SceneManager.sceneLoaded += HandlerEscena;
    }

    /// <summary>Dispara el evento propio y devuelve cuántas veces
    /// corrió el handler en total (medido, no afirmado).</summary>
    public static int DispararPropio()
    {
        AlAlgo?.Invoke();
        return LlamadasHandlerPropio;
    }

    public static bool EventoPropioVacio => AlAlgo is null;
}
