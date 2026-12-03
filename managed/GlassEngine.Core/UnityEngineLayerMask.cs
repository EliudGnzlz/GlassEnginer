// LayerMask (fachada F3): la máscara de capas de Unity, con su
// semántica de valor exacta — un entero de 32 bits donde el bit n
// es la capa n. Las conversiones implícitas con int, la igualdad y
// GetMask son las de Unity.
//
// Nombres de capa: el motor no tiene una tabla de capas de proyecto
// (las entidades guardan su capa como nombre libre y la física
// trabaja con el índice). La tabla de nombres aquí es la de Unity
// para las integradas (0 Default, 1 TransparentFX, 2 Ignore Raycast,
// 4 Water, 5 UI) y, para nombres de proyecto (p. ej. los de un juego
// importado), asigna índices estables empezando en la 8 — el primer
// hueco de usuario de Unity tras las reservadas 6 y 7 — en el orden
// en que cada nombre se pide por primera vez en la sesión. Así
// NameToLayer/LayerToName/GetMask son coherentes dentro de la
// sesión, que es donde los scripts los usan.

using System;
using System.Collections.Generic;

namespace UnityEngine
{
    /// <summary>Máscara de capas de 32 bits, como en Unity.</summary>
    [Serializable]
    public struct LayerMask
    {
        private int m_Bits;

        /// <summary>Los bits de la máscara (el bit n es la capa n).</summary>
        public int value
        {
            get => m_Bits;
            set => m_Bits = value;
        }

        public static implicit operator LayerMask(int value) => new() { m_Bits = value };

        public static implicit operator int(LayerMask mask) => mask.m_Bits;

        public static bool operator ==(LayerMask a, LayerMask b) => a.m_Bits == b.m_Bits;

        public static bool operator !=(LayerMask a, LayerMask b) => a.m_Bits != b.m_Bits;

        public override bool Equals(object obj) => obj is LayerMask otra && otra.m_Bits == m_Bits;

        public override int GetHashCode() => m_Bits;

        public override string ToString() => m_Bits.ToString();

        // --- Tabla de nombres de capa (ver la nota de cabecera) ---

        private static readonly Dictionary<int, string> s_nombres = new()
        {
            { 0, "Default" },
            { 1, "TransparentFX" },
            { 2, "Ignore Raycast" },
            { 4, "Water" },
            { 5, "UI" },
        };

        private static readonly Dictionary<string, int> s_indices = new()
        {
            { "Default", 0 },
            { "TransparentFX", 1 },
            { "Ignore Raycast", 2 },
            { "Water", 4 },
            { "UI", 5 },
        };

        private static int s_siguienteLibre = 8;

        /// <summary>
        /// Índice de una capa por nombre; -1 si el nombre está vacío,
        /// como en Unity. Un nombre nuevo recibe el siguiente índice
        /// de usuario libre de la sesión (ver la nota de cabecera).
        /// </summary>
        public static int NameToLayer(string layerName)
        {
            if (string.IsNullOrEmpty(layerName))
                return -1;
            lock (s_indices)
            {
                if (s_indices.TryGetValue(layerName, out int indice))
                    return indice;
                if (s_siguienteLibre > 31)
                    return -1;
                indice = s_siguienteLibre++;
                s_indices[layerName] = indice;
                s_nombres[indice] = layerName;
                return indice;
            }
        }

        /// <summary>Nombre de una capa por índice; cadena vacía si no tiene nombre.</summary>
        public static string LayerToName(int layer)
        {
            lock (s_indices)
            {
                return s_nombres.TryGetValue(layer, out string nombre) ? nombre : "";
            }
        }

        /// <summary>Máscara con las capas nombradas, como en Unity.</summary>
        public static LayerMask GetMask(params string[] layerNames)
        {
            int bits = 0;
            if (layerNames is not null)
            {
                foreach (string nombre in layerNames)
                {
                    int indice = NameToLayer(nombre);
                    if (indice >= 0)
                        bits |= 1 << indice;
                }
            }
            return new LayerMask { m_Bits = bits };
        }
    }
}
