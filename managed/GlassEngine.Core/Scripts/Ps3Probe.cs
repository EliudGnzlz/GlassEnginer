using System;
using System.Collections.Generic;
using GlassEngine.Core;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>Clase serializable anidada para la sonda de clonado en profundidad.</summary>
[Serializable]
public class Ps3Anidado
{
    public List<int> numeros = new();
    public string etiqueta = "";
}

/// <summary>ScriptableObject de sonda: lista, anidado, escalar y referencia a Object.</summary>
public class Ps3Datos : ScriptableObject
{
    public List<string> nombres = new();
    public Ps3Anidado anidado = new();
    public int entero;
    public string texto = "";
    public Texture2D texturaCompartida = null!;
}

/// <summary>Componente de sonda para Instantiate de un Component con huésped.</summary>
public class Ps3Marca : MonoBehaviour
{
    public int valor = 42;
}

/// <summary>Sonda PS-3 de GetInstanceID e Instantiate; deja el veredicto en el log con la marca [PS3].</summary>
public class Ps3Probe : GlassBehaviour
{
    private int _frame;
    private bool _fin;
    private bool _s5Hecho;
    private int _ok;
    private int _total;
    private GameObject? _conMarca;
    private GameObject? _padre;
    private GameObject? _clonMarca;

    private static string F(float v) => v.ToString("F3", System.Globalization.CultureInfo.InvariantCulture);

    private void Check(string nombre, bool ok, string detalle = "")
    {
        _total++;
        if (ok) _ok++;
        Debug.Log($"[PS3] {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
    }

    public override void Start()
    {
        _frame = 0;
        _fin = false;
        _s5Hecho = false;
        _ok = 0;
        _total = 0;
        _conMarca = null;
        _padre = null;
        _clonMarca = null;

        var go1 = GameObject.Spawn("cube", Vector3.zero, Quaternion.identity, Vector3.one, SpawnPhysicsKind.None, "SondaPS3");
        var go2 = GameObject.Spawn("cube", Vector3.zero, Quaternion.identity, Vector3.one, SpawnPhysicsKind.None, "SondaPS3");
        var go3 = GameObject.Spawn("cube", Vector3.zero, Quaternion.identity, Vector3.one, SpawnPhysicsKind.None, "SondaPS3");

        if (go1 == null || go2 == null || go3 == null)
        {
            Check("S1 spawn", false, "GameObject.Spawn devolvió null");
            return;
        }

        var so1 = ScriptableObject.CreateInstance<Ps3Datos>();
        var plano = new UnityEngine.Object();
        var tr1 = go1.GetComponent<Transform>()!;
        var so2 = ScriptableObject.CreateInstance<Ps3Datos>();

        var ids = new List<int>
        {
            go1.GetInstanceID(),
            so1.GetInstanceID(),
            go2.GetInstanceID(),
            plano.GetInstanceID(),
            tr1.GetInstanceID(),
            go3.GetInstanceID(),
            so2.GetInstanceID()
        };

        string idsDetalle = "ids=" + string.Join(",", ids);
        Check("S1 todos positivos", ids.TrueForAll(id => id > 0), idsDetalle);

        var unicos = new HashSet<int>(ids);
        Check("S1 unicidad cruzada", unicos.Count == ids.Count, idsDetalle + " unicos=" + unicos.Count);

        bool estable = go1.GetInstanceID() == ids[0]
            && so1.GetInstanceID() == ids[1]
            && go2.GetInstanceID() == ids[2]
            && plano.GetInstanceID() == ids[3]
            && tr1.GetInstanceID() == ids[4]
            && go3.GetInstanceID() == ids[5]
            && so2.GetInstanceID() == ids[6];
        Check("S1 estabilidad", estable, idsDetalle);

        int idGo2 = ids[2];
        UnityEngine.Object.Destroy(go2);
        Check("S2 destruido conserva su ID", go2.GetInstanceID() == idGo2, $"id={idGo2} actual={go2.GetInstanceID()}");

        var go4 = GameObject.Spawn("cube", Vector3.zero, Quaternion.identity, Vector3.one, SpawnPhysicsKind.None, "Go4PS3");
        if (go4 == null)
        {
            Check("S2 sin reutilización", false, "go4 null");
        }
        else
        {
            int id4 = go4.GetInstanceID();
            bool sinReuso = id4 != idGo2 && !unicos.Contains(id4);
            Check("S2 sin reutilización", sinReuso, $"id4={id4} idGo2={idGo2}");
        }

        var padre = GameObject.Spawn("cube", new Vector3(10f, 0f, 0f), Quaternion.Euler(0f, 90f, 0f), new Vector3(2f, 2f, 2f), SpawnPhysicsKind.None, "PadrePS3");
        var orig = GameObject.Spawn("cube", new Vector3(1f, 2f, 3f), Quaternion.Euler(0f, 45f, 0f), Vector3.one, SpawnPhysicsKind.None, "OriginalPS3");
        _padre = padre;

        if (padre == null || orig == null)
        {
            Check("S3 spawn", false, "padre/orig null");
        }
        else
        {
            var clon = UnityEngine.Object.Instantiate(orig, padre.transform);
            if (clon == null)
            {
                Check("S3 clon con entidad", false, "clon null");
            }
            else
            {
                Check("S3 clon con entidad", clon.EntityId != 0 && clon.EntityId != orig.EntityId, $"clonEnt={clon.EntityId} origEnt={orig.EntityId}");

                ulong parentEnt = clon.transform.parent != null ? clon.transform.parent!.gameObject.EntityId : 0UL;
                bool padreOk = parentEnt == padre.EntityId && parentEnt != 0;
                Check("S3 padre fijado", padreOk, $"parentEnt={parentEnt} padreEnt={padre.EntityId}");

                float dPos = Vector3.Distance(clon.transform.localPosition, new Vector3(1f, 2f, 3f));
                float dRot = Quaternion.Angle(clon.transform.localRotation, Quaternion.Euler(0f, 45f, 0f));
                float dEsc = Vector3.Distance(clon.transform.localScale, Vector3.one);
                bool localOk = dPos < 0.001f && dRot < 0.1f && dEsc < 0.001f;
                Check("S3 local conservado", localOk, $"dPos={F(dPos)} dRot={F(dRot)} dEsc={F(dEsc)}");

                Vector3 esperadoPos = padre.transform.position + padre.transform.rotation * Vector3.Scale(new Vector3(2f, 2f, 2f), new Vector3(1f, 2f, 3f));
                Quaternion esperadoRot = padre.transform.rotation * Quaternion.Euler(0f, 45f, 0f);
                float dMundoPos = Vector3.Distance(clon.transform.position, esperadoPos);
                float dMundoRot = Quaternion.Angle(clon.transform.rotation, esperadoRot);
                bool mundoOk = dMundoPos < 0.01f && dMundoRot < 0.5f;
                Check("S3 mundo compuesto", mundoOk, $"pos={F(dMundoPos)} esperado=({F(esperadoPos.x)},{F(esperadoPos.y)},{F(esperadoPos.z)}) actual=({F(clon.transform.position.x)},{F(clon.transform.position.y)},{F(clon.transform.position.z)}) dRot={F(dMundoRot)}");

                int idClon = clon.GetInstanceID();
                int idClon2 = clon.GetInstanceID();
                bool idClonOk = idClon > 0 && idClon != orig.GetInstanceID() && idClon == idClon2;
                Check("S3 ID del clon", idClonOk, $"idClon={idClon} idOrig={orig.GetInstanceID()} idClon2={idClon2}");
            }
        }

        var datos = ScriptableObject.CreateInstance<Ps3Datos>();
        datos.nombres.Add("uno");
        datos.nombres.Add("dos");
        datos.entero = 7;
        datos.texto = "hola";
        datos.anidado.numeros.AddRange(new[] { 1, 2, 3 });
        datos.anidado.etiqueta = "dentro";
        datos.texturaCompartida = new Texture2D(2, 2);

        var copia = UnityEngine.Object.Instantiate(datos);
        if (copia == null)
        {
            Check("S4 clon distinto", false, "copia null");
        }
        else
        {
            Check("S4 clon distinto", !ReferenceEquals(copia, datos), $"ids={copia.GetInstanceID()},{datos.GetInstanceID()}");

            bool valoresOk = copia.entero == 7
                && copia.texto == "hola"
                && copia.nombres.Count == 2
                && copia.nombres[0] == "uno"
                && copia.anidado.numeros.Count == 3
                && copia.anidado.etiqueta == "dentro";
            Check("S4 valores copiados", valoresOk, $"entero={copia.entero} texto={copia.texto} nombres={copia.nombres.Count} anidados={copia.anidado.numeros.Count} etiqueta={copia.anidado.etiqueta}");

            bool listaRef = !ReferenceEquals(copia.nombres, datos.nombres);
            copia.nombres.Add("tres");
            bool listaProf = listaRef && datos.nombres.Count == 2;
            Check("S4 lista en profundidad", listaProf, $"mismaLista={!listaRef} origCount={datos.nombres.Count}");

            bool anidadoRef = !ReferenceEquals(copia.anidado, datos.anidado);
            bool numerosRef = !ReferenceEquals(copia.anidado.numeros, datos.anidado.numeros);
            copia.anidado.numeros.Add(4);
            bool anidadoProf = anidadoRef && numerosRef && datos.anidado.numeros.Count == 3;
            Check("S4 anidado en profundidad", anidadoProf, $"mismoAnidado={!anidadoRef} mismosNumeros={!numerosRef} origCount={datos.anidado.numeros.Count}");

            bool texturaOk = ReferenceEquals(copia.texturaCompartida, datos.texturaCompartida);
            Check("S4 referencia compartida", texturaOk, "");

            int idCopia = copia.GetInstanceID();
            int idDatos = datos.GetInstanceID();
            Check("S4 ID propio", idCopia != idDatos && idCopia > 0 && idDatos > 0, $"idCopia={idCopia} idDatos={idDatos}");
        }

        _conMarca = GameObject.Spawn("cube", new Vector3(-5f, 0f, 0f), Quaternion.identity, Vector3.one, SpawnPhysicsKind.None, "ConMarcaPS3", null, "GlassEngine.Core.Scripts.Ps3Marca");
    }

    public override void Update(float deltaTime)
    {
        if (_fin) return;
        _frame++;

        if (!_s5Hecho && _frame == 3)
        {
            var conMarca = _conMarca;
            var padre = _padre;
            if (conMarca == null || padre == null)
            {
                Check("S5 marca viva", false, "conMarca/padre null");
                _s5Hecho = true;
            }
            else
            {
                var marca = conMarca.GetComponent<Ps3Marca>();
                Check("S5 marca viva", marca != null, marca == null ? "marca null" : $"id={marca.GetInstanceID()}");

                if (marca != null)
                {
                    int hijosAntes = padre.transform.childCount;
                    var idsHijosAntes = new HashSet<ulong>();
                    for (int i = 0; i < hijosAntes; i++)
                    {
                        var h = padre.transform.GetChild(i);
                        if (h != null) idsHijosAntes.Add(h.gameObject.EntityId);
                    }

                    _ = UnityEngine.Object.Instantiate(marca, padre.transform);
                    int hijosDespues = padre.transform.childCount;
                    Check("S5 clon bajo el padre", hijosDespues == hijosAntes + 1, $"antes={hijosAntes} despues={hijosDespues}");

                    _clonMarca = null;
                    for (int i = 0; i < padre.transform.childCount; i++)
                    {
                        var hijo = padre.transform.GetChild(i);
                        if (hijo == null) continue;
                        var goHijo = hijo.gameObject;
                        if (goHijo.name.EndsWith("(Clone)", StringComparison.Ordinal)
                            && !idsHijosAntes.Contains(goHijo.EntityId))
                        {
                            _clonMarca = goHijo;
                            break;
                        }
                    }

                    var clonEncontrado = _clonMarca;
                    bool clonEntidadOk = clonEncontrado != null
                        && clonEncontrado.EntityId != 0
                        && clonEncontrado.EntityId != conMarca.EntityId;
                    Check("S5 clon con entidad", clonEntidadOk, clonEncontrado == null
                        ? "clon no encontrado"
                        : $"idEnt={clonEncontrado.EntityId} origEnt={conMarca.EntityId}");
                }

                _s5Hecho = true;
            }
        }

        if (!_fin && _frame == 6 && _clonMarca != null)
        {
            var clonMarca = _clonMarca!;
            var marcaClon = clonMarca.GetComponent<Ps3Marca>();
            var marcaOrig = _conMarca?.GetComponent<Ps3Marca>();
            bool ok = marcaClon != null && marcaOrig != null && !ReferenceEquals(marcaClon, marcaOrig);
            Check("S5 marca del clon", ok, marcaClon == null ? "marca clon null" : $"idClonMarca={marcaClon.GetInstanceID()}");

            Debug.Log($"[PS3] FIN {_ok}/{_total} OK");
            _fin = true;
        }
    }
}