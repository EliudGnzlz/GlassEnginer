// ============================================================
// Huecos finos: Scene, LoadSceneMode y AsyncOperation.
//
// El puente nativo identifica las escenas por NOMBRE (las
// descubiertas en assets/scenes del proyecto) y el motor ejecuta
// una sola a la vez. Scene refleja eso: name es el identificador,
// path devuelve el nombre (coherente en ambos lados de una
// comparación, que es como lo usa el código de juego) y
// buildIndex es la posición en la lista del proyecto.
// ============================================================
using System;
using System.Collections.Generic;

namespace UnityEngine
{
    /// <summary>Operación asíncrona de Unity (carga/descarga de escenas, recursos).</summary>
    public class AsyncOperation : YieldInstruction
    {
        public bool isDone { get; protected set; }
        public float progress { get; protected set; }
        public bool allowSceneActivation { get; set; } = true;
        public int priority { get; set; }

        public event Action<AsyncOperation> completed;

        internal static AsyncOperation Completada()
        {
            var op = new AsyncOperation { isDone = true, progress = 1f };
            op.completed?.Invoke(op);
            return op;
        }
    }
}

namespace UnityEngine.SceneManagement
{
    public enum LoadSceneMode
    {
        Single = 0,
        Additive = 1,
    }

    /// <summary>Una escena del proyecto, identificada por su nombre.</summary>
    public struct Scene : IEquatable<Scene>
    {
        private readonly string m_nombre;
        private readonly int m_buildIndex;
        private readonly bool m_cargada;

        internal Scene(string nombre, int buildIndex, bool cargada)
        {
            m_nombre = nombre ?? string.Empty;
            m_buildIndex = buildIndex;
            m_cargada = cargada;
        }

        // Ojo: default(Scene) deja m_nombre a null (el ctor no corre).
        public int handle => !string.IsNullOrEmpty(m_nombre) ? (m_nombre.GetHashCode() & 0x7fffffff) | 1 : 0;
        public string path => name;
        public string name => m_nombre ?? string.Empty;
        public bool isLoaded => m_cargada;
        public int buildIndex => m_buildIndex;

        /// <summary>El motor no expone el conteo de raíces por el puente: 0 en v1.</summary>
        public int rootCount => 0;

        public bool IsValid() => handle != 0;

        /// <summary>Las raíces de la escena activa: los GameObject sin padre.</summary>
        public List<GameObject> GetRootGameObjects()
        {
            var raices = new List<GameObject>();
            if (!m_cargada)
                return raices;
            foreach (GameObject go in Object.FindObjectsOfType<GameObject>())
            {
                if (go != null && go.transform.parent == null)
                    raices.Add(go);
            }
            return raices;
        }

        public void GetRootGameObjects(List<GameObject> salida)
        {
            salida.Clear();
            salida.AddRange(GetRootGameObjects());
        }

        public bool Equals(Scene otra) => handle == otra.handle;
        public override bool Equals(object obj) => obj is Scene otra && Equals(otra);
        public override int GetHashCode() => handle;
        public static bool operator ==(Scene a, Scene b) => a.handle == b.handle;
        public static bool operator !=(Scene a, Scene b) => a.handle != b.handle;
    }
}
