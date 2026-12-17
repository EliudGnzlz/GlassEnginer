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

        private readonly System.Collections.Generic.List<AudioMixerGroup> _grupos = new();

        /// <summary>Registra un grupo en el mezclador.</summary>
        public AudioMixerGroup AddGroup(string nombre)
        {
            var g = new AudioMixerGroup { name = nombre, audioMixer = this };
            _grupos.Add(g);
            return g;
        }

        /// <summary>Grupos cuyo nombre contiene el patrón (Unity).</summary>
        public AudioMixerGroup[] FindMatchingGroups(string subPath)
        {
            var res = new System.Collections.Generic.List<AudioMixerGroup>();
            foreach (var g in _grupos)
                if (g.name != null && g.name.Contains(subPath ?? ""))
                    res.Add(g);
            return res.ToArray();
        }
    }

    /// <summary>
    /// Grupo de mezclador de audio; referencia al AudioMixer al que pertenece (solo lectura pública).
    /// </summary>
    public class AudioMixerGroup : Object
    {
        /// <summary>Mezclador al que pertenece este grupo.</summary>
        public AudioMixer audioMixer { get; internal set; }

        /// <summary>Volumen del grupo en dB (0 = unidad, como Unity).
        /// Se aplica como ganancia lineal al reproducir por el grupo.</summary>
        public float volumeDb { get; set; }

        internal float GananciaLineal =>
            volumeDb <= -80f ? 0f : (float)System.Math.Pow(10.0, volumeDb / 20.0);
    }
}
