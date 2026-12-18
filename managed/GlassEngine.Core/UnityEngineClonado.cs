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
            => CopiarCampos(origen, destino, mapa, tipoParada: null);

        /// <summary>
        /// Variante con tipo de parada exclusivo (PS-7): no copia los
        /// campos declarados en <paramref name="tipoParada"/> ni en sus
        /// bases. Al clonar componentes se para en Behaviour/Component
        /// para no arrastrar gameObject, Host, _enabled ni el estado de
        /// ciclo de vida del original.
        /// </summary>
        private static void CopiarCampos(object origen, object destino, Dictionary<object, object> mapa, Type? tipoParada)
        {
            Type? tipo = origen.GetType();
            bool esUnityObject = typeof(UnityEngine.Object).IsAssignableFrom(tipo);

            while (tipo is not null && tipo != typeof(object))
            {
                if (tipoParada is not null && tipo == tipoParada)
                    break;

                CopiarCamposDeclarados(tipo, origen, destino, mapa);

                if (tipoParada is null && esUnityObject && tipo == typeof(UnityEngine.Object))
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

            // Referencia a un Object de la jerarquía clonada: apunta al
            // clon (mapa). Fuera de ella se comparte, como en Unity; con
            // el mapa vacío de ClonarDatosSerializados nada cambia.
            if (valor is UnityEngine.Object objetoUnity)
                return mapa.TryGetValue(objetoUnity, out object? clonMapeado) ? clonMapeado : valor;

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

        // ---------------------------------------------------------------
        // Clonado de jerarquías (PS-7)
        // ---------------------------------------------------------------

        private const int MaxProfundidadClonado = 64;

        /// <summary>
        /// Clon profundo de una jerarquía sin entidad nativa, semántica
        /// Unity: dos pasadas (cascarones con mapa original→clon y luego
        /// copia de campos) para que las referencias internas apunten a
        /// los clones y las externas se compartan. La raíz lleva el
        /// sufijo «(Clone)»; tag, activeSelf y transform local se copian
        /// por nodo. El despacho de ciclo de vida lo hace el llamante
        /// (Instantiate) tras parentar/colocar la raíz.
        /// </summary>
        internal static GameObject ClonarJerarquiaLocal(GameObject original)
            => ClonarJerarquiaLocal(original, out _);

        internal static GameObject ClonarJerarquiaLocal(
            GameObject original, out Dictionary<Component, Component> mapaComponentes)
        {
            var mapa = new Dictionary<object, object>(ReferenceEqualityComparer.Instance);
            mapaComponentes = new Dictionary<Component, Component>(ReferenceEqualityComparer.Instance);
            var pares = new List<KeyValuePair<Component, Component>>();
            var visitados = new HashSet<object>(ReferenceEqualityComparer.Instance);

            GameObject raiz = CrearCascaronLocal(
                original, esRaiz: true, padreClon: null, mapa, mapaComponentes, pares, visitados, 0)
                ?? throw new InvalidOperationException(
                    $"[Clonado] No se pudo clonar la jerarquía local de '{original.name}'.");

            CopiarCamposDePares(pares, mapa);
            return raiz;
        }

        private static GameObject? CrearCascaronLocal(
            GameObject original, bool esRaiz, Transform? padreClon,
            Dictionary<object, object> mapa,
            Dictionary<Component, Component> mapaComponentes,
            List<KeyValuePair<Component, Component>> pares,
            HashSet<object> visitados, int profundidad)
        {
            if (profundidad > MaxProfundidadClonado)
            {
                Debug.LogError($"[Clonado] Profundidad máxima ({MaxProfundidadClonado}) excedida al clonar '{original.name}'.");
                return null;
            }
            if (!visitados.Add(original))
            {
                Debug.LogError($"[Clonado] Nodo repetido o ciclo al clonar '{original.name}'.");
                return null;
            }

            // Con puente nativo el ctor crea una entidad vacía real: el
            // clon nace con entidad aunque el original no la tuviera
            // (límite declarado; sin puente queda solo local).
            var clon = new GameObject(esRaiz ? original.name + " (Clone)" : original.name);
            clon.tag = original.tag;
            // activeSelf antes de añadir componentes: ningún despacho a medias.
            if (clon.activeSelf != original.activeSelf)
                clon.SetActive(original.activeSelf);
            if (padreClon is not null)
                clon.transform.SetParent(padreClon, false);
            clon.transform.localPosition = original.transform.localPosition;
            clon.transform.localRotation = original.transform.localRotation;
            clon.transform.localScale = original.transform.localScale;

            mapa[original] = clon;
            mapa[original.transform] = clon.transform;
            mapaComponentes[original.transform] = clon.transform;

            foreach (Component componente in original.ComponentesInternos)
            {
                if (componente is Transform)
                    continue;
                CrearComponenteClon(componente, clon, mapa, mapaComponentes, pares);
            }

            int totalHijos = original.transform.childCount;
            for (int i = 0; i < totalHijos; i++)
            {
                Transform? hijo = original.transform.GetChild(i);
                if (hijo is null)
                {
                    Debug.LogError($"[Clonado] Hijo {i} nulo en '{original.name}'.");
                    continue;
                }
                CrearCascaronLocal(
                    hijo.gameObject, esRaiz: false, clon.transform,
                    mapa, mapaComponentes, pares, visitados, profundidad + 1);
            }
            return clon;
        }

        /// <summary>
        /// Clona los componentes añadidos por código (MonoBehaviour sin
        /// huésped y cualquier otro Behaviour de AddComponent, p. ej.
        /// AudioSource) del subárbol original sobre el clon nativo ya
        /// creado, nodo a nodo por índice de hijo. Los de escena ya
        /// vienen en el clon nativo. Devuelve el mapa componente→clon.
        /// </summary>
        internal static Dictionary<Component, Component> ClonarComponentesDeCodigo(
            GameObject original, GameObject clonRaiz)
        {
            var mapa = new Dictionary<object, object>(ReferenceEqualityComparer.Instance);
            var mapaComponentes = new Dictionary<Component, Component>(ReferenceEqualityComparer.Instance);
            var pares = new List<KeyValuePair<Component, Component>>();
            var visitados = new HashSet<object>(ReferenceEqualityComparer.Instance);

            ClonarComponentesDeCodigoNodo(
                original, clonRaiz, mapa, mapaComponentes, pares, visitados, 0);
            CopiarCamposDePares(pares, mapa);
            return mapaComponentes;
        }

        private static void ClonarComponentesDeCodigoNodo(
            GameObject original, GameObject clon,
            Dictionary<object, object> mapa,
            Dictionary<Component, Component> mapaComponentes,
            List<KeyValuePair<Component, Component>> pares,
            HashSet<object> visitados, int profundidad)
        {
            if (profundidad > MaxProfundidadClonado)
            {
                Debug.LogError($"[Clonado] Profundidad máxima ({MaxProfundidadClonado}) excedida al clonar componentes de '{original.name}'.");
                return;
            }
            if (!visitados.Add(original))
            {
                Debug.LogError($"[Clonado] Nodo repetido o ciclo al clonar componentes de '{original.name}'.");
                return;
            }

            mapa[original] = clon;
            mapa[original.transform] = clon.transform;

            foreach (Component componente in original.ComponentesInternos)
            {
                // MonoBehaviour de código sin huésped y cualquier otro
                // componente añadido por código (AudioSource, etc.): el
                // clon nativo solo trae lo de escena, así que sin esta
                // copia Instantiate(componente) devolvía null. Los de
                // escena/materializados nativos no se copian: el clon
                // nativo ya los trae y GetComponent los materializa.
                // MonoBehaviour: manda el huésped (si la reconciliación
                // le dio uno, ya es de escena aunque naciera por código).
                // Resto de componentes: manda la marca de AddComponent.
                bool deCodigo = componente is not Transform
                    && (componente is MonoBehaviour mono
                        ? mono.Host is null
                        : componente.AnadidoPorCodigo);
                if (deCodigo && !mapa.ContainsKey(componente))
                    CrearComponenteClon(componente, clon, mapa, mapaComponentes, pares);
            }

            // Emparejar por nombre, no por conteo/índice: el wrapper
            // del original (prefab) puede no tener materializados
            // todos los hijos que el clon nativo sí trae, y al revés
            // (cazado con Highway Racer: Wheel_FL 0 vs 8, Lights 8
            // vs 0; omitir el subárbol perdía componentes de código).
            int hijosOriginal = original.transform.childCount;
            int hijosClon = clon.transform.childCount;
            var clonPorNombre = new Dictionary<string, Queue<Transform>>();
            for (int i = 0; i < hijosClon; i++)
            {
                Transform? hc = clon.transform.GetChild(i);
                if (hc is null) continue;
                if (!clonPorNombre.TryGetValue(hc.gameObject.name, out var cola))
                    clonPorNombre[hc.gameObject.name] = cola = new Queue<Transform>();
                cola.Enqueue(hc);
            }
            for (int i = 0; i < hijosOriginal; i++)
            {
                Transform? hijoOriginal = original.transform.GetChild(i);
                if (hijoOriginal is null)
                    continue;
                if (!clonPorNombre.TryGetValue(hijoOriginal.gameObject.name, out var cola)
                    || cola.Count == 0)
                    continue;
                Transform hijoClon = cola.Dequeue();
                ClonarComponentesDeCodigoNodo(
                    hijoOriginal.gameObject, hijoClon.gameObject,
                    mapa, mapaComponentes, pares, visitados, profundidad + 1);
            }
        }

        private static void CrearComponenteClon(
            Component original, GameObject clonGo,
            Dictionary<object, object> mapa,
            Dictionary<Component, Component> mapaComponentes,
            List<KeyValuePair<Component, Component>> pares)
        {
            Component? clonComp;
            try
            {
                clonComp = Activator.CreateInstance(original.GetType(), nonPublic: true) as Component;
            }
            catch (Exception ex)
            {
                Debug.LogError($"[Clonado] No se pudo crear el componente '{original.GetType().Name}': {ex.Message}");
                return;
            }
            if (clonComp is null)
                return;

            clonGo.AddComponentInternal(clonComp);
            clonComp.AnadidoPorCodigo = original.AnadidoPorCodigo;
            clonComp.name = original.name;
            clonComp.ReiniciarIdParaClon();
            mapa[original] = clonComp;
            mapaComponentes[original] = clonComp;
            pares.Add(new KeyValuePair<Component, Component>(original, clonComp));
        }

        private static void CopiarCamposDePares(
            List<KeyValuePair<Component, Component>> pares, Dictionary<object, object> mapa)
        {
            foreach (KeyValuePair<Component, Component> par in pares)
            {
                // Parada en MonoBehaviour/Behaviour/Component: no se
                // arrastran gameObject, Host ni el estado de ciclo
                // (_cicloAwake del original haría nacer al clon «ya
                // despierto» sin despacho); enabled se copia después,
                // como propiedad.
                Type tipoParada = typeof(MonoBehaviour).IsAssignableFrom(par.Key.GetType())
                    ? typeof(MonoBehaviour)
                    : typeof(Behaviour).IsAssignableFrom(par.Key.GetType())
                        ? typeof(Behaviour)
                        : typeof(Component);
                CopiarCampos(par.Key, par.Value, mapa, tipoParada);
                if (par.Key is Behaviour origen && par.Value is Behaviour clon)
                    clon.enabled = origen.enabled;
            }
        }
    }

    // Supuestos del clonador (paquete PS3-C):
    // - Las referencias a cualquier UnityEngine.Object se comparten,
    //   incluida una referencia que apunte al original.
    // - En la copia miembro a miembro de structs se aplican las mismas
    //   exclusiones de campos que en CopiarCampos.
}
