using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;

namespace UnityEngine
{
    /// <summary>
    /// Clona los datos serializados de un UnityEngine.Object (pensado para ScriptableObject)
    /// con la semántica de Unity: valores por valor, clases anidadas en profundidad y
    /// referencias a otros UnityEngine.Object compartidas.
    /// </summary>
    internal static class ClonadorDatos
    {
        /// <summary>Clona los datos serializados del objeto indicado.</summary>
        internal static Object ClonarDatosSerializados(Object original)
        {
            if (original is null)
                return null!;

            var clon = (Object)Activator.CreateInstance(original.GetType(), nonPublic: true)!;
            var mapa = new Dictionary<object, object>(ReferenceEqualityComparer.Instance);
            CopiarCampos(original, clon, mapa);
            clon.ReiniciarIdParaClon();
            return clon;
        }

        private static void CopiarCampos(object origen, object destino, Dictionary<object, object> mapa)
        {
            Type? tipo = origen.GetType();
            bool esUnityObject = typeof(UnityEngine.Object).IsAssignableFrom(tipo);

            while (tipo is not null && tipo != typeof(object))
            {
                CopiarCamposDeclarados(tipo, origen, destino, mapa);

                if (esUnityObject && tipo == typeof(UnityEngine.Object))
                    break;

                tipo = tipo.BaseType;
            }
        }

        private static void CopiarCamposDeclarados(Type tipo, object origen, object destino, Dictionary<object, object> mapa)
        {
            foreach (FieldInfo campo in tipo.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly))
            {
                if (DebeIgnorarCampo(campo))
                    continue;

                object? valor = campo.GetValue(origen);
                object? nuevo = ClonarValor(valor, campo.FieldType, mapa);
                campo.SetValue(destino, nuevo);
            }
        }

        private static object? ClonarValor(object? valor, Type tipo, Dictionary<object, object> mapa)
        {
            if (valor is null)
                return null;

            Type tipoReal = valor.GetType();

            if (typeof(UnityEngine.Object).IsAssignableFrom(tipoReal))
                return valor;

            if (valor is string)
                return valor;

            if (tipoReal.IsValueType)
            {
                return TieneReferenciasClonables(tipoReal)
                    ? ClonarStruct(valor, tipoReal, mapa)
                    : valor;
            }

            if (tipoReal.IsArray && valor is Array array)
                return ClonarArray(array, mapa);

            if (valor is IDictionary diccionario)
                return ClonarDiccionario(diccionario, tipoReal, mapa);

            if (valor is IList lista)
                return ClonarLista(lista, tipoReal, mapa);

            return ClonarClase(valor, tipoReal, mapa);
        }

        private static object ClonarStruct(object valor, Type tipoReal, Dictionary<object, object> mapa)
        {
            object copia = valor;

            foreach (FieldInfo campo in tipoReal.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly))
            {
                if (DebeIgnorarCampo(campo))
                    continue;

                object? valorCampo = campo.GetValue(copia);
                object? nuevo = ClonarValor(valorCampo, campo.FieldType, mapa);
                campo.SetValue(copia, nuevo);
            }

            return copia;
        }

        private static bool TieneReferenciasClonables(Type tipo)
        {
            if (tipo.IsPrimitive || tipo.IsEnum || tipo == typeof(decimal) || tipo == typeof(DateTime))
                return false;

            foreach (FieldInfo campo in tipo.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly))
            {
                if (DebeIgnorarCampo(campo))
                    continue;

                Type tipoCampo = campo.FieldType;
                if (tipoCampo.IsValueType)
                {
                    if (TieneReferenciasClonables(tipoCampo))
                        return true;
                }
                else if (tipoCampo != typeof(string) &&
                         tipoCampo != typeof(object) &&
                         !typeof(UnityEngine.Object).IsAssignableFrom(tipoCampo))
                {
                    return true;
                }
            }

            return false;
        }

        private static Array ClonarArray(Array origen, Dictionary<object, object> mapa)
        {
            Type? elementoTipo = origen.GetType().GetElementType();
            if (elementoTipo is null)
                return (Array)origen.Clone()!;

            var longitudes = new int[origen.Rank];
            for (int i = 0; i < origen.Rank; i++)
                longitudes[i] = origen.GetLength(i);

            Array copia = Array.CreateInstance(elementoTipo, longitudes);
            if (origen.Length == 0)
                return copia;

            var indices = new int[origen.Rank];
            for (int i = 0; i < origen.Length; i++)
            {
                object? valor = origen.GetValue(indices);
                copia.SetValue(ClonarValor(valor, elementoTipo, mapa), indices);
                IncrementarIndices(indices, longitudes);
            }

            return copia;
        }

        private static void IncrementarIndices(int[] indices, int[] longitudes)
        {
            for (int i = indices.Length - 1; i >= 0; i--)
            {
                indices[i]++;
                if (indices[i] < longitudes[i])
                    return;
                indices[i] = 0;
            }
        }

        private static object ClonarDiccionario(IDictionary origen, Type tipoReal, Dictionary<object, object> mapa)
        {
            var copia = (IDictionary)CrearInstancia(tipoReal);

            foreach (object clave in origen.Keys)
            {
                object? valor = origen[clave];
                copia[clave] = ClonarValor(valor, typeof(object), mapa);
            }

            return copia;
        }

        private static object ClonarLista(IList origen, Type tipoReal, Dictionary<object, object> mapa)
        {
            var copia = (IList)CrearInstancia(tipoReal);

            foreach (object? elemento in origen)
            {
                copia.Add(ClonarValor(elemento, typeof(object), mapa));
            }

            return copia;
        }

        private static object ClonarClase(object original, Type tipoReal, Dictionary<object, object> mapa)
        {
            if (mapa.TryGetValue(original, out object? existente))
                return existente!;

            object clon = CrearInstancia(tipoReal);
            mapa[original] = clon;
            CopiarCampos(original, clon, mapa);
            return clon;
        }

        private static object CrearInstancia(Type tipo)
        {
            try
            {
                object? instancia = Activator.CreateInstance(tipo, nonPublic: true);
                if (instancia is not null)
                    return instancia;
            }
            catch (MissingMethodException)
            {
            }
            catch (MemberAccessException)
            {
            }

            return System.Runtime.CompilerServices.RuntimeHelpers.GetUninitializedObject(tipo);
        }

        private static bool DebeIgnorarCampo(FieldInfo campo)
        {
            // IsDefined en vez de FieldInfo.IsNotSerialized (obsoleto en
            // .NET 8), el mismo criterio que SerializedFields.
            return campo.IsInitOnly ||
                   campo.IsDefined(typeof(NonSerializedAttribute), inherit: false) ||
                   typeof(Delegate).IsAssignableFrom(campo.FieldType);
        }
    }

    // Supuestos del clonador (paquete PS3-C):
    // - Las referencias a cualquier UnityEngine.Object se comparten,
    //   incluida una referencia que apunte al original.
    // - En la copia miembro a miembro de structs se aplican las mismas
    //   exclusiones de campos que en CopiarCampos.
}
