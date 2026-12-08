using System.Collections.Generic;
using UnityEngine;

namespace UnityEngine.Audio
{
    /// <summary>
    /// Espejo del AudioMixer de Unity reducido a su almacén de parámetros expuestos.
    /// Es lo que el código de usuario ejerce: fijar volúmenes por nombre.
    /// </summary>
    public class AudioMixer : Object
    {
        private readonly Dictionary<string, float> _parametros = new Dictionary<string, float>();

        /// <summary>
        /// Fija el valor de un parámetro del mezclador.
        /// En Unity devuelve false si el parámetro no está expuesto en el mezclador; la fachada
        /// no tiene un conjunto de parámetros expuestos autorado, así que en v1 todo nombre
        /// es almacenable y siempre devuelve true.
        /// </summary>
        public bool SetFloat(string name, float value)
        {
            _parametros[name] = value;
            return true;
        }

        /// <summary>
        /// Obtiene el valor de un parámetro del mezclador.
        /// Devuelve true y el valor si el nombre existe; false y value = 0f si no.
        /// </summary>
        public bool GetFloat(string name, out float value)
        {
            if (_parametros.TryGetValue(name, out float almacenado))
            {
                value = almacenado;
                return true;
            }

            value = 0f;
            return false;
        }

        /// <summary>
        /// Elimina un parámetro del mezclador. Devuelve true si el nombre existía.
        /// </summary>
        public bool ClearFloat(string name)
        {
            return _parametros.Remove(name);
        }
    }

    /// <summary>
    /// Grupo de mezclador de audio; referencia al AudioMixer al que pertenece (solo lectura pública).
    /// </summary>
    public class AudioMixerGroup : Object
    {
        /// <summary>
        /// Mezclador de audio al que pertenece este grupo.
        /// </summary>
        public AudioMixer audioMixer { get; internal set; }
    }
}
