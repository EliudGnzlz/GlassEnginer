using System;

namespace UnityEngine
{
    // ==========================================
    // FACHADA F5 — ScriptableObject
    // ==========================================
    // La clase de los activos de datos de Unity: no vive en una
    // entidad, guarda datos con campos serializados y se crea con
    // CreateInstance. En NeoFPS es la base del sistema de grafos de
    // movimiento (MotionGraphBehaviour y su clúster, ~260 scripts
    // colgando de esta cadena) y de los datos de configuración.
    //
    // Alcance v1 (declarado): la clase, CreateInstance y el ciclo
    // OnEnable/OnDisable/OnDestroy funcionan de verdad en C# puro.
    // Lo que aún no hace el motor: resolver un campo cuyo tipo es
    // un ScriptableObject a un activo compartido — SerializedFields
    // lo sigue rechazando como «referencia a objeto de Unity»,
    // porque las escenas de Unity lo guardan como referencia
    // (fileID/guid) y el motor aún no tiene ese índice de activos.

    public class ScriptableObject : Object
    {
        public ScriptableObject()
        {
            name = GetType().Name;
        }

        /// <summary>Crea una instancia del tipo y le da su OnEnable, como Unity.</summary>
        public static T CreateInstance<T>() where T : ScriptableObject
        {
            var instancia = (T)Activator.CreateInstance(typeof(T), nonPublic: true)!;
            instancia.OnEnable();
            return instancia;
        }

        /// <summary>Igual que el genérico, con el tipo en tiempo de ejecución.</summary>
        public static ScriptableObject CreateInstance(Type type)
        {
            if (!typeof(ScriptableObject).IsAssignableFrom(type))
                throw new ArgumentException($"El tipo {type.Name} no hereda de ScriptableObject", nameof(type));
            var instancia = (ScriptableObject)Activator.CreateInstance(type, nonPublic: true)!;
            instancia.OnEnable();
            return instancia;
        }

        public virtual void OnEnable() { }
        public virtual void OnDisable() { }
        public virtual void OnDestroy() { }
    }
}
