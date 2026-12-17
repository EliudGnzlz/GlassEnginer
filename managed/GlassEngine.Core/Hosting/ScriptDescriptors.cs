// Descriptores de clase de script para el Inspector: describe, por
// reflexión, los campos serializables de un MonoBehaviour (los mismos
// que acepta SerializedFields) junto con los atributos de Unity que
// los decoran ([HideInInspector], [Header], [Tooltip], [Range],
// [Min], [Space], [Multiline], [TextArea], [ColorUsage]) y los
// atributos de clase ([RequireComponent], [AddComponentMenu],
// [ContextMenu], [HelpURL], [DisallowMultipleComponent],
// [ExecuteInEditMode], [ExecuteAlways], [SelectionBase]).
// El editor (Rust) pinta la tarjeta del script desde este JSON: es la
// ÚNICA fuente de metadatos; la elegibilidad de campos NO se duplica.
// Cada campo lleva además su valor por defecto, leído de una
// instancia plantilla creada al describir (como hace Unity con su
// objeto plantilla): si la construcción falla, el campo simplemente
// no lleva "defaultValue" y el editor usa el cero de su tipo.

using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;
using UnityEngine;

namespace GlassEngine.Core.Hosting;

internal static class ScriptDescriptors
{
    // Tope de anidamiento al describir tipos propios (clase/struct):
    // corta ciclos (un tipo que se contiene a sí mismo) y JSON eternos.
    private const int ProfundidadMax = 3;

    /// <summary>JSON con los metadatos de la clase y sus campos.</summary>
    public static string DescribirClase(Type tipo)
    {
        var raiz = new Dictionary<string, object?>
        {
            ["name"] = tipo.Name,
            ["fullName"] = tipo.FullName ?? tipo.Name,
        };

        AddComponentMenuAttribute? menu = tipo.GetCustomAttribute<AddComponentMenuAttribute>(inherit: true);
        raiz["addComponentMenu"] = menu?.componentMenu;
        raiz["addComponentOrder"] = menu?.componentOrder ?? 0;

        // Una clase puede heredar [HelpURL] y declarar el suyo: Unity
        // usa el más derivado; GetCustomAttribute lanzaría por duplicado.
        HelpURLAttribute? ayuda = null;
        foreach (HelpURLAttribute a in
                 tipo.GetCustomAttributes<HelpURLAttribute>(inherit: true))
        {
            ayuda = a;
            break;
        }
        raiz["helpUrl"] = ayuda?.URL;

        raiz["disallowMultiple"] = tipo.GetCustomAttribute<DisallowMultipleComponent>(inherit: true) is not null;
        raiz["executeInEditMode"] = tipo.GetCustomAttribute<ExecuteInEditMode>(inherit: true) is not null;
        raiz["executeAlways"] = tipo.GetCustomAttribute<ExecuteAlways>(inherit: true) is not null;
        raiz["selectionBase"] = tipo.GetCustomAttribute<SelectionBase>(inherit: true) is not null;

        var requeridos = new List<object?>();
        foreach (RequireComponent req in tipo.GetCustomAttributes<RequireComponent>(inherit: true))
        {
            requeridos.Add(new Dictionary<string, object?>
            {
                ["name"] = req.Type.Name,
                ["fullName"] = req.Type.FullName ?? req.Type.Name,
            });
        }
        raiz["requireComponent"] = requeridos;

        var contexto = new List<object?>();
        const BindingFlags metodos = BindingFlags.Instance | BindingFlags.Public
            | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        for (Type? nivel = tipo;
             nivel is not null && nivel != typeof(MonoBehaviour) && nivel != typeof(object);
             nivel = nivel.BaseType)
        {
            foreach (MethodInfo metodo in nivel.GetMethods(metodos))
            {
                ContextMenuAttribute? cm = metodo.GetCustomAttribute<ContextMenuAttribute>(inherit: false);
                if (cm is null || metodo.IsSpecialName || metodo.GetParameters().Length != 0)
                    continue;
                contexto.Add(new Dictionary<string, object?>
                {
                    ["item"] = cm.menuItem,
                    ["method"] = metodo.Name,
                });
            }
        }
        raiz["contextMenu"] = contexto;

        object? plantilla = CrearPlantilla(tipo);
        var campos = new List<object?>();
        var cadena = new HashSet<Type> { tipo };
        foreach (FieldInfo campo in SerializedFields.CamposSerializables(tipo))
        {
            campos.Add(DescribirCampo(campo, plantilla, cadena, 0));
        }
        raiz["fields"] = campos;

        return JsonSerializer.Serialize(raiz);
    }

    /// <summary>
    /// JSON con la lista de clases dadas reducida a lo que necesita el
    /// menú «Añadir Componente»: nombre, ruta de menú y orden.
    /// </summary>
    public static string ListarClases(IEnumerable<Type> tipos)
    {
        var lista = new List<object?>();
        foreach (Type tipo in tipos)
        {
            AddComponentMenuAttribute? menu = tipo.GetCustomAttribute<AddComponentMenuAttribute>(inherit: true);
            lista.Add(new Dictionary<string, object?>
            {
                ["name"] = tipo.Name,
                ["fullName"] = tipo.FullName ?? tipo.Name,
                ["addComponentMenu"] = menu?.componentMenu,
                ["addComponentOrder"] = menu?.componentOrder ?? 0,
                ["disallowMultiple"] =
                    tipo.GetCustomAttribute<DisallowMultipleComponent>(inherit: true) is not null,
            });
        }
        return JsonSerializer.Serialize(lista);
    }

    // Instancia plantilla para leer valores por defecto: si el
    // constructor o los inicializadores lanzan (un script puede tocar
    // APIs que exigen un motor vivo), se describe sin defaults.
    private static object? CrearPlantilla(Type tipo)
    {
        try
        {
            return Activator.CreateInstance(tipo, nonPublic: true);
        }
        catch
        {
            return null;
        }
    }

    private static Dictionary<string, object?> DescribirCampo(
        FieldInfo campo, object? plantillaDuena, HashSet<Type> cadena, int profundidad)
    {
        var d = new Dictionary<string, object?>
        {
            ["name"] = campo.Name,
            ["hidden"] = campo.GetCustomAttribute<HideInInspector>(inherit: false) is not null,
        };

        var encabezados = new List<object?>();
        foreach (HeaderAttribute h in campo.GetCustomAttributes<HeaderAttribute>(inherit: false))
        {
            encabezados.Add(h.header);
        }
        if (encabezados.Count > 0)
            d["headers"] = encabezados;

        TooltipAttribute? tooltip = campo.GetCustomAttribute<TooltipAttribute>(inherit: false);
        if (tooltip is not null)
            d["tooltip"] = tooltip.tooltip;

        RangeAttribute? rango = campo.GetCustomAttribute<RangeAttribute>(inherit: false);
        if (rango is not null)
        {
            d["range"] = new Dictionary<string, object?>
            {
                ["min"] = rango.min,
                ["max"] = rango.max,
            };
        }

        MinAttribute? min = campo.GetCustomAttribute<MinAttribute>(inherit: false);
        if (min is not null)
            d["minValue"] = min.min;

        float espacio = 0f;
        foreach (SpaceAttribute s in campo.GetCustomAttributes<SpaceAttribute>(inherit: false))
        {
            espacio += s.height;
        }
        if (espacio > 0f)
            d["space"] = espacio;

        MultilineAttribute? multiline = campo.GetCustomAttribute<MultilineAttribute>(inherit: false);
        if (multiline is not null)
            d["multiline"] = multiline.lines;

        TextAreaAttribute? textArea = campo.GetCustomAttribute<TextAreaAttribute>(inherit: false);
        if (textArea is not null)
        {
            d["textArea"] = new Dictionary<string, object?>
            {
                ["min"] = textArea.minLines,
                ["max"] = textArea.maxLines,
            };
        }

        ColorUsageAttribute? colorUsage = campo.GetCustomAttribute<ColorUsageAttribute>(inherit: false);
        if (colorUsage is not null)
        {
            d["colorUsage"] = new Dictionary<string, object?>
            {
                ["alpha"] = colorUsage.showAlpha,
                ["hdr"] = colorUsage.hdr,
            };
        }

        object? valorPlantilla = null;
        if (plantillaDuena is not null)
        {
            try
            {
                valorPlantilla = campo.GetValue(plantillaDuena);
            }
            catch
            {
                valorPlantilla = null;
            }
        }

        DescribirTipo(campo.FieldType, d, cadena, profundidad, valorPlantilla);

        // El valor por defecto solo se emite si el tipo es editable
        // (DescribirTipo ya marcó "unsupported" en caso contrario).
        if (valorPlantilla is not null && !d.ContainsKey("reason"))
        {
            object? serializado = SerializarValor(valorPlantilla, campo.FieldType, cadena, profundidad);
            if (serializado is not null)
                d["defaultValue"] = serializado;
        }
        return d;
    }

    // Rellena "type" y, según el caso, "enumValues", "element" (listas y
    // arreglos) o "fields" (tipos propios). Lo no convertible por el
    // aplicador sale como "unsupported" con su misma razón.
    private static void DescribirTipo(
        Type tipo, Dictionary<string, object?> d, HashSet<Type> cadena, int profundidad,
        object? plantilla)
    {
        string? razon = SerializedFields.RazonNoConvertible(tipo);
        if (razon is not null)
        {
            d["type"] = "unsupported";
            d["reason"] = razon;
            return;
        }

        if (tipo == typeof(bool)) { d["type"] = "bool"; return; }
        if (tipo == typeof(string)) { d["type"] = "string"; return; }
        if (tipo == typeof(char)) { d["type"] = "char"; return; }

        if (tipo.IsEnum)
        {
            d["type"] = "enum";
            var valores = new List<object?>();
            foreach (string nombre in Enum.GetNames(tipo))
                valores.Add(nombre);
            d["enumValues"] = valores;
            return;
        }

        switch (Type.GetTypeCode(tipo))
        {
            case TypeCode.SByte:
            case TypeCode.Byte:
            case TypeCode.Int16:
            case TypeCode.UInt16:
            case TypeCode.Int32:
            case TypeCode.UInt32:
            case TypeCode.Int64:
            case TypeCode.UInt64:
                d["type"] = "int";
                return;
            case TypeCode.Single:
            case TypeCode.Double:
            case TypeCode.Decimal:
                d["type"] = "float";
                return;
        }

        if (tipo == typeof(Vector2)) { d["type"] = "vector2"; return; }
        if (tipo == typeof(Vector3)) { d["type"] = "vector3"; return; }
        if (tipo == typeof(Vector4)) { d["type"] = "vector4"; return; }
        if (tipo == typeof(Quaternion)) { d["type"] = "quaternion"; return; }
        if (tipo == typeof(Color)) { d["type"] = "color"; return; }

        Type? elemento = null;
        if (tipo.IsArray)
        {
            d["type"] = "array";
            elemento = tipo.GetElementType();
        }
        else if (tipo.IsGenericType && tipo.GetGenericTypeDefinition() == typeof(List<>))
        {
            d["type"] = "list";
            elemento = tipo.GetGenericArguments()[0];
        }
        if (elemento is not null)
        {
            object? plantillaElemento = null;
            if (plantilla is IList lista && lista.Count > 0)
                plantillaElemento = lista[0];
            var elemDesc = new Dictionary<string, object?>();
            DescribirTipo(elemento, elemDesc, cadena, profundidad, plantillaElemento);
            d["element"] = elemDesc;
            return;
        }

        // Tipo propio (clase o struct del usuario): objeto anidado con
        // sus propios campos, hasta el tope de profundidad/ciclo.
        d["type"] = "object";
        if (profundidad < ProfundidadMax && cadena.Add(tipo))
        {
            var sub = new List<object?>();
            foreach (FieldInfo campo in SerializedFields.CamposSerializables(tipo))
            {
                sub.Add(DescribirCampo(campo, plantilla, cadena, profundidad + 1));
            }
            d["fields"] = sub;
            cadena.Remove(tipo);
        }
    }

    // Valor de la plantilla a la forma JSON que acepta el aplicador:
    // escalares directos, enums por nombre, vectores/color como
    // objetos de componentes, listas como arreglos y tipos propios
    // como objetos de campos. null = sin representación (no se emite).
    private static object? SerializarValor(object valor, Type tipo, HashSet<Type> cadena, int profundidad)
    {
        if (tipo.IsEnum)
            return Enum.GetName(tipo, valor);

        switch (Type.GetTypeCode(tipo))
        {
            case TypeCode.Boolean:
            case TypeCode.String:
                return valor;
            case TypeCode.Char:
                return valor.ToString();
            case TypeCode.SByte:
            case TypeCode.Byte:
            case TypeCode.Int16:
            case TypeCode.UInt16:
            case TypeCode.Int32:
            case TypeCode.UInt32:
            case TypeCode.Int64:
            case TypeCode.UInt64:
            case TypeCode.Single:
            case TypeCode.Double:
            case TypeCode.Decimal:
                return valor;
        }

        if (valor is Vector2 v2)
            return new Dictionary<string, object?> { ["x"] = v2.x, ["y"] = v2.y };
        if (valor is Vector3 v3)
            return new Dictionary<string, object?> { ["x"] = v3.x, ["y"] = v3.y, ["z"] = v3.z };
        if (valor is Vector4 v4)
            return new Dictionary<string, object?> { ["x"] = v4.x, ["y"] = v4.y, ["z"] = v4.z, ["w"] = v4.w };
        if (valor is Quaternion q)
            return new Dictionary<string, object?> { ["x"] = q.x, ["y"] = q.y, ["z"] = q.z, ["w"] = q.w };
        if (valor is Color c)
            return new Dictionary<string, object?> { ["r"] = c.r, ["g"] = c.g, ["b"] = c.b, ["a"] = c.a };

        if (valor is IList listaGenerica)
        {
            Type elemTipo = tipo.IsArray
                ? tipo.GetElementType()!
                : tipo.GetGenericArguments()[0];
            var items = new List<object?>();
            foreach (object? item in listaGenerica)
            {
                items.Add(item is null
                    ? null
                    : SerializarValor(item, elemTipo, cadena, profundidad));
            }
            return items;
        }

        if (profundidad < ProfundidadMax && cadena.Add(tipo))
        {
            var obj = new Dictionary<string, object?>();
            foreach (FieldInfo campo in SerializedFields.CamposSerializables(tipo))
            {
                if (SerializedFields.RazonNoConvertible(campo.FieldType) is not null)
                    continue;
                object? subValor;
                try
                {
                    subValor = campo.GetValue(valor);
                }
                catch
                {
                    continue;
                }
                if (subValor is not null)
                {
                    object? s = SerializarValor(subValor, campo.FieldType, cadena, profundidad + 1);
                    if (s is not null)
                        obj[campo.Name] = s;
                }
            }
            cadena.Remove(tipo);
            return obj;
        }
        return null;
    }
}
