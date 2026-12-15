// Eventos de Unity (F1 de la fachada): el namespace UnityEngine.Events
// con la semántica real de Unity en la medida en que el motor la
// sostiene hoy.
//
// - UnityAction: delegados de 0 a 4 argumentos, como en Unity.
// - UnityEvent / UnityEvent<T...>: oyentes de tiempo de ejecución
//   (AddListener / RemoveListener / RemoveAllListeners / Invoke) con
//   la semántica de Unity: Invoke recorre una FOTO de la lista (un
//   oyente añadido durante el Invoke no corre en esa pasada; uno
//   quitado durante el Invoke tampoco corre si aún no le tocó), y
//   los oyentes corren en el orden en que se añadieron.
// - Oyentes persistentes (los que Unity serializa en la escena: par
//   objetivo + nombre de método, con su estado Off / RuntimeOnly /
//   EditorAndRuntime): se guardan como registros y se resuelven por
//   reflexión al invocar, igual que hace Unity al deserializar. El
//   editor del motor aún no pinta el cajón de oyentes persistentes
//   de un UnityEvent (queda declarado): los campos UnityEvent de un
//   script se crean vacíos y se pueblan por código, que es la vía
//   que el convertidor necesita para compilar y correr NeoFPS.

using System;
using System.Collections.Generic;
using System.Reflection;

namespace UnityEngine.Events
{
    public delegate void UnityAction();
    public delegate void UnityAction<T0>(T0 arg0);
    public delegate void UnityAction<T0, T1>(T0 arg0, T1 arg1);
    public delegate void UnityAction<T0, T1, T2>(T0 arg0, T1 arg1, T2 arg2);
    public delegate void UnityAction<T0, T1, T2, T3>(T0 arg0, T1 arg1, T2 arg2, T3 arg3);

    /// <summary>Estado de un oyente persistente, como en Unity.</summary>
    public enum UnityEventCallState
    {
        Off = 0,
        EditorAndRuntime = 1,
        RuntimeOnly = 2,
    }

    /// <summary>
    /// Un oyente persistente: objetivo + método, resuelto por
    /// reflexión al invocar. Es el dato que Unity serializa en
    /// m_PersistentCalls de cada UnityEvent.
    /// </summary>
    internal sealed class LlamadaPersistente
    {
        public object? Objetivo;
        public string Metodo = "";
        public UnityEventCallState Estado = UnityEventCallState.RuntimeOnly;
        private MethodInfo? _resuelto;
        private object? _objetivoResuelto;

        public void Invalidar()
        {
            _resuelto = null;
            _objetivoResuelto = null;
        }

        /// <summary>Invoca el método con los argumentos dados; si el
        /// método no admite exactamente esos argumentos, no hace
        /// nada (Unity ignora las llamadas persistentes cuyo método
        /// no casa con la firma del evento).</summary>
        public void Invocar(object?[] args)
        {
            if (Estado == UnityEventCallState.Off || Objetivo is null)
                return;
            if (_resuelto is null || !ReferenceEquals(_objetivoResuelto, Objetivo))
            {
                _resuelto = UnityEventBase.GetValidMethodInfo(Objetivo, Metodo, TiposDe(args));
                _objetivoResuelto = Objetivo;
                if (_resuelto is null)
                    return;
            }
            _resuelto.Invoke(Objetivo, args);
        }

        private static Type[] TiposDe(object?[] args)
        {
            var tipos = new Type[args.Length];
            for (int i = 0; i < args.Length; i++)
                tipos[i] = args[i]?.GetType() ?? typeof(object);
            return tipos;
        }
    }

    /// <summary>Base común de todos los UnityEvent, como en Unity.</summary>
    [Serializable]
    public abstract class UnityEventBase
    {
        internal readonly List<LlamadaPersistente> Persistentes = new();

        /// <summary>Número de oyentes persistentes registrados.</summary>
        public int GetPersistentEventCount() => Persistentes.Count;

        /// <summary>Objetivo del oyente persistente <paramref name="index"/>.</summary>
        public Object? GetPersistentTarget(int index)
            => index >= 0 && index < Persistentes.Count
                ? Persistentes[index].Objetivo as Object
                : null;

        /// <summary>Nombre del método del oyente persistente <paramref name="index"/>.</summary>
        public string GetPersistentMethodName(int index)
            => index >= 0 && index < Persistentes.Count ? Persistentes[index].Metodo : "";

        /// <summary>Cambia el estado (Off / RuntimeOnly / EditorAndRuntime) de un oyente persistente.</summary>
        public void SetPersistentListenerState(int index, UnityEventCallState state)
        {
            if (index >= 0 && index < Persistentes.Count)
                Persistentes[index].Estado = state;
        }

        /// <summary>
        /// Busca en <paramref name="obj"/> un método público de
        /// instancia llamado <paramref name="functionName"/> cuyos
        /// parámetros casen con <paramref name="argumentTypes"/>;
        /// null si no hay ninguno, como en Unity.
        /// </summary>
        public static MethodInfo? GetValidMethodInfo(object obj, string functionName, Type[] argumentTypes)
        {
            if (obj is null || string.IsNullOrEmpty(functionName) || argumentTypes is null)
                return null;
            foreach (MethodInfo m in obj.GetType().GetMethods(BindingFlags.Instance | BindingFlags.Public))
            {
                if (m.Name != functionName || m.IsGenericMethodDefinition)
                    continue;
                ParameterInfo[] ps = m.GetParameters();
                if (ps.Length != argumentTypes.Length)
                    continue;
                bool casa = true;
                for (int i = 0; i < ps.Length; i++)
                {
                    if (!ps[i].ParameterType.IsAssignableFrom(argumentTypes[i]))
                    {
                        casa = false;
                        break;
                    }
                }
                if (casa)
                    return m;
            }
            return null;
        }

        internal void InvocarPersistentes(object?[] args)
        {
            if (Persistentes.Count == 0)
                return;
            foreach (LlamadaPersistente llamada in Persistentes.ToArray())
            {
                try { llamada.Invocar(args); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
            }
        }
    }

    /// <summary>Evento sin argumentos, como en Unity.</summary>
    [Serializable]
    public class UnityEvent : UnityEventBase
    {
        private readonly List<UnityAction> _oyentes = new();

        public UnityEvent() { }

        public void AddListener(UnityAction call)
        {
            if (call is not null)
                _oyentes.Add(call);
        }

        public void RemoveListener(UnityAction call)
        {
            if (call is not null)
                _oyentes.Remove(call);
        }

        public void RemoveAllListeners() => _oyentes.Clear();

        public void Invoke()
        {
            Debug.Log("[fachada] UnityEvent.Invoke");
            InvocarPersistentes(Array.Empty<object?>());
            if (_oyentes.Count == 0)
                return;
            foreach (UnityAction oyente in _oyentes.ToArray())
                try { oyente(); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
        }
    }

    /// <summary>Evento de un argumento, como en Unity.</summary>
    [Serializable]
    public class UnityEvent<T0> : UnityEventBase
    {
        private readonly List<UnityAction<T0>> _oyentes = new();

        public UnityEvent() { }

        public void AddListener(UnityAction<T0> call)
        {
            if (call is not null)
                _oyentes.Add(call);
        }

        public void RemoveListener(UnityAction<T0> call)
        {
            if (call is not null)
                _oyentes.Remove(call);
        }

        public void RemoveAllListeners() => _oyentes.Clear();

        public void Invoke(T0 arg0)
        {
            InvocarPersistentes(new object?[] { arg0 });
            if (_oyentes.Count == 0)
                return;
            foreach (UnityAction<T0> oyente in _oyentes.ToArray())
                try { oyente(arg0); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
        }
    }

    /// <summary>Evento de dos argumentos, como en Unity.</summary>
    [Serializable]
    public class UnityEvent<T0, T1> : UnityEventBase
    {
        private readonly List<UnityAction<T0, T1>> _oyentes = new();

        public UnityEvent() { }

        public void AddListener(UnityAction<T0, T1> call)
        {
            if (call is not null)
                _oyentes.Add(call);
        }

        public void RemoveListener(UnityAction<T0, T1> call)
        {
            if (call is not null)
                _oyentes.Remove(call);
        }

        public void RemoveAllListeners() => _oyentes.Clear();

        public void Invoke(T0 arg0, T1 arg1)
        {
            InvocarPersistentes(new object?[] { arg0, arg1 });
            if (_oyentes.Count == 0)
                return;
            foreach (UnityAction<T0, T1> oyente in _oyentes.ToArray())
                try { oyente(arg0, arg1); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
        }
    }

    /// <summary>Evento de tres argumentos, como en Unity.</summary>
    [Serializable]
    public class UnityEvent<T0, T1, T2> : UnityEventBase
    {
        private readonly List<UnityAction<T0, T1, T2>> _oyentes = new();

        public UnityEvent() { }

        public void AddListener(UnityAction<T0, T1, T2> call)
        {
            if (call is not null)
                _oyentes.Add(call);
        }

        public void RemoveListener(UnityAction<T0, T1, T2> call)
        {
            if (call is not null)
                _oyentes.Remove(call);
        }

        public void RemoveAllListeners() => _oyentes.Clear();

        public void Invoke(T0 arg0, T1 arg1, T2 arg2)
        {
            InvocarPersistentes(new object?[] { arg0, arg1, arg2 });
            if (_oyentes.Count == 0)
                return;
            foreach (UnityAction<T0, T1, T2> oyente in _oyentes.ToArray())
                try { oyente(arg0, arg1, arg2); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
        }
    }

    /// <summary>Evento de cuatro argumentos, como en Unity.</summary>
    [Serializable]
    public class UnityEvent<T0, T1, T2, T3> : UnityEventBase
    {
        private readonly List<UnityAction<T0, T1, T2, T3>> _oyentes = new();

        public UnityEvent() { }

        public void AddListener(UnityAction<T0, T1, T2, T3> call)
        {
            if (call is not null)
                _oyentes.Add(call);
        }

        public void RemoveListener(UnityAction<T0, T1, T2, T3> call)
        {
            if (call is not null)
                _oyentes.Remove(call);
        }

        public void RemoveAllListeners() => _oyentes.Clear();

        public void Invoke(T0 arg0, T1 arg1, T2 arg2, T3 arg3)
        {
            InvocarPersistentes(new object?[] { arg0, arg1, arg2, arg3 });
            if (_oyentes.Count == 0)
                return;
            foreach (UnityAction<T0, T1, T2, T3> oyente in _oyentes.ToArray())
                try { oyente(arg0, arg1, arg2, arg3); }
                catch (System.Exception ex) { Debug.LogError($"Error en UnityEvent: {ex.Message}"); }
        }
    }
}
