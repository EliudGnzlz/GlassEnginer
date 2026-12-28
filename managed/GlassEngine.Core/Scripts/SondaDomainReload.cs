using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;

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

    /// <summary>Objeto de usuario anidado (.149): mutar su interior
    /// en Play no debe sobrevivir al reset ni contaminar el
    /// snapshot. Con clon superficial sobrevivía.</summary>
    public sealed class NodoSonda
    {
        public int Valor;
        public List<int> Hijos = new();
        public NodoSonda? Siguiente;
    }

    public static NodoSonda Nodo = new() { Valor = 3, Hijos = { 1 } };
    public static List<NodoSonda> Nodos = new() { new() { Valor = 4 } };
    public static Dictionary<string, NodoSonda> Mapa =
        new() { ["a"] = new() { Valor = 5 } };
    public static NodoSonda[] Arreglo = { new() { Valor = 6 } };
    public static readonly List<NodoSonda> SoloLecturaNodos =
        new() { new() { Valor = 7 } };
    public static readonly NodoSonda SoloLecturaNodo =
        new() { Valor = 8, Hijos = { 2 } };
    public static NodoSonda CompartidoA = new() { Valor = 9 };
    /// <summary>Misma instancia que CompartidoA al nacer: tras el
    /// reset deben seguir compartiendo instancia (como en un
    /// dominio fresco, donde el inicializador corre otra vez).</summary>
    public static NodoSonda CompartidoB = CompartidoA;
    public static NodoSonda Ciclico = CrearCiclico();

    private static NodoSonda CrearCiclico()
    {
        var n = new NodoSonda { Valor = 10 };
        n.Siguiente = n;
        return n;
    }

    // Formas borde de peces .149: struct con struct anidado con
    // referencias, readonly struct, readonly cíclico, compartido
    // readonly<->mutable, LinkedList, array multidimensional y
    // struct dentro de object (caja).
    public struct InteriorSonda
    {
        public List<int> Valores;
    }

    public struct ExteriorSonda
    {
        public int Valor;
        public InteriorSonda Interior;
    }

    public static ExteriorSonda Exterior = new()
    {
        Valor = 11,
        Interior = new InteriorSonda { Valores = new List<int> { 1 } },
    };
    public static readonly ExteriorSonda SoloLecturaExterior = new()
    {
        Valor = 12,
        Interior = new InteriorSonda { Valores = new List<int> { 2 } },
    };
    public static readonly NodoSonda SoloLecturaCiclico = CrearCiclicoReadonly();
    public static readonly NodoSonda SoloLecturaCompartido =
        new() { Valor = 14 };
    public static NodoSonda CompartidoConReadonly = SoloLecturaCompartido;
    public static LinkedList<NodoSonda> Enlazada =
        new(new[] { new NodoSonda { Valor = 15 } });
    public static readonly LinkedList<int> SoloLecturaEnlazada =
        new(new[] { 16 });
    public static NodoSonda[,] Matriz = { { new NodoSonda { Valor = 17 } } };
    public static object CajaStruct = new ExteriorSonda
    {
        Valor = 18,
        Interior = new InteriorSonda { Valores = new List<int> { 3 } },
    };

    private static NodoSonda CrearCiclicoReadonly()
    {
        var n = new NodoSonda { Valor = 13 };
        n.Siguiente = n;
        return n;
    }

    public static readonly Tuple<NodoSonda> SoloLecturaTupla =
        Tuple.Create(new NodoSonda { Valor = 19 });
    public static readonly ReadOnlyCollection<NodoSonda>
        SoloLecturaColeccion = new(
            new List<NodoSonda> { new() { Valor = 20 } });

    public sealed class ClonableSonda : ICloneable
    {
        public int Valor;
        public object Clone() => MemberwiseClone();
    }

    public static ClonableSonda Clonable = new() { Valor = 21 };

    public sealed class ComparadorSonda : IEqualityComparer<string>
    {
        public int Usos;
        public bool Equals(string? x, string? y) =>
            string.Equals(x, y, StringComparison.OrdinalIgnoreCase);
        public int GetHashCode(string obj) =>
            StringComparer.OrdinalIgnoreCase.GetHashCode(obj);
    }

    public static ComparadorSonda Comparador = new();
    public static Dictionary<string, NodoSonda> MapaComparador =
        new(Comparador) { ["Clave"] = new NodoSonda { Valor = 22 } };

    private static NodoSonda? ParBTemporal;
    public static readonly NodoSonda SoloLecturaParA = CrearParA();
    public static readonly NodoSonda SoloLecturaParB = ParBTemporal!;

    private static NodoSonda CrearParA()
    {
        var a = new NodoSonda { Valor = 23 };
        var b = new NodoSonda { Valor = 24 };
        a.Siguiente = b;
        b.Siguiente = a;
        ParBTemporal = b;
        return a;
    }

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
        Nodo.Valor = 99;
        Nodo.Hijos.Add(99);
        Nodos[0].Valor = 99;
        Mapa["a"].Valor = 99;
        Arreglo[0].Valor = 99;
        SoloLecturaNodos[0].Valor = 99;
        SoloLecturaNodo.Valor = 99;
        SoloLecturaNodo.Hijos.Add(99);
        CompartidoA.Valor = 99;
        Ciclico.Valor = 99;
        Exterior.Valor = 99;
        Exterior.Interior.Valores.Add(99);
        SoloLecturaExterior.Interior.Valores.Add(99);
        SoloLecturaCiclico.Valor = 99;
        SoloLecturaCompartido.Valor = 99;
        Enlazada.First!.Value.Valor = 99;
        Enlazada.AddLast(new NodoSonda { Valor = 99 });
        SoloLecturaEnlazada.AddLast(99);
        Matriz[0, 0].Valor = 99;
        ((ExteriorSonda)CajaStruct).Interior.Valores.Add(99);
        SoloLecturaTupla.Item1.Valor = 99;
        SoloLecturaColeccion[0].Valor = 99;
        Clonable.Valor = 99;
        Comparador.Usos = 99;
        MapaComparador["CLAVE"].Valor = 99;
        SoloLecturaParA.Valor = 99;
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
