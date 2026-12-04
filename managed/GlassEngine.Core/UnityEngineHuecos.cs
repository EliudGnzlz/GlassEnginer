// ============================================================
// Huecos finos: PlayerPrefs y AnimatorControllerParameterType.
//
// PlayerPrefs es el almacén clave/valor de Unity: los valores
// viven en memoria y Save() los persiste a un JSON junto al
// ejecutable (en Unity van al registro o a un plist según la
// plataforma; aquí un archivo, que es lo observable: lo guardado
// sobrevive entre sesiones). La carga es perezosa, al primer uso.
// ============================================================
using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;

namespace UnityEngine
{
    public static class PlayerPrefs
    {
        private static Dictionary<string, object> s_valores;
        private static string s_ruta;

        private static string Ruta
        {
            get
            {
                s_ruta ??= Path.Combine(AppContext.BaseDirectory, "PlayerPrefs.json");
                return s_ruta;
            }
        }

        private static Dictionary<string, object> Valores
        {
            get
            {
                if (s_valores != null)
                    return s_valores;
                s_valores = new Dictionary<string, object>();
                try
                {
                    if (File.Exists(Ruta))
                    {
                        using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(Ruta));
                        foreach (JsonProperty prop in doc.RootElement.EnumerateObject())
                        {
                            JsonElement v = prop.Value;
                            s_valores[prop.Name] = v.ValueKind switch
                            {
                                JsonValueKind.String => (object)v.GetString(),
                                JsonValueKind.Number when v.TryGetInt64(out long l) => (object)(int)l,
                                JsonValueKind.Number => (object)v.GetSingle(),
                                JsonValueKind.True => (object)1,
                                JsonValueKind.False => (object)0,
                                _ => null,
                            };
                        }
                    }
                }
                catch
                {
                    // Un archivo corrupto no tumba el juego: se arranca vacío.
                    s_valores = new Dictionary<string, object>();
                }
                return s_valores;
            }
        }

        public static void Save()
        {
            try
            {
                var plano = new Dictionary<string, object>();
                foreach (var (clave, valor) in Valores)
                {
                    if (valor != null)
                        plano[clave] = valor;
                }
                File.WriteAllText(Ruta, JsonSerializer.Serialize(plano));
            }
            catch
            {
                // Sin permiso de escritura no hay persistencia; los
                // valores siguen en memoria durante la sesión.
            }
        }

        public static bool HasKey(string clave) => Valores.ContainsKey(clave);

        public static void DeleteKey(string clave) => Valores.Remove(clave);

        public static void DeleteAll() => Valores.Clear();

        public static void SetInt(string clave, int valor) => Valores[clave] = valor;

        public static int GetInt(string clave, int porDefecto)
        {
            if (Valores.TryGetValue(clave, out object v))
            {
                if (v is int i) return i;
                if (v is float f) return (int)f;
                if (v is string s && int.TryParse(s, System.Globalization.NumberStyles.Integer, System.Globalization.CultureInfo.InvariantCulture, out int p)) return p;
            }
            return porDefecto;
        }

        public static int GetInt(string clave) => GetInt(clave, 0);

        public static void SetFloat(string clave, float valor) => Valores[clave] = valor;

        public static float GetFloat(string clave, float porDefecto)
        {
            if (Valores.TryGetValue(clave, out object v))
            {
                if (v is float f) return f;
                if (v is int i) return i;
                if (v is string s && float.TryParse(s, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out float p)) return p;
            }
            return porDefecto;
        }

        public static float GetFloat(string clave) => GetFloat(clave, 0f);

        public static void SetString(string clave, string valor) => Valores[clave] = valor;

        public static string GetString(string clave, string porDefecto)
        {
            if (Valores.TryGetValue(clave, out object v) && v != null)
                return v is string s ? s : v.ToString();
            return porDefecto;
        }

        public static string GetString(string clave) => GetString(clave, "");
    }

    /// <summary>Tipo de un parámetro de un AnimatorController (valores de Unity).</summary>
    public enum AnimatorControllerParameterType
    {
        Float = 1,
        Int = 3,
        Bool = 4,
        Trigger = 9,
    }
}
