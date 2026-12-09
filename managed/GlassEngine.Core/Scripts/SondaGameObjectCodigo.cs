using GlassEngine.Core;
using UnityEngine;
using Vector3 = GlassEngine.Core.Interop.Vector3;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda paquete 4: un GameObject creado por código (`new GameObject`)
/// debe nacer con entidad nativa real (EntityId != 0), transform que
/// va y viene por el puente, encontrable con Find, emparentable,
/// activable/desactivable y destruible. La sonda misma es una entidad
/// de escena y hace de padre.
/// </summary>
public class SondaGameObjectCodigo : GlassBehaviour
{
    private GameObject? _hijo;
    private bool _veredicto;
    private float _t;

    private static string F(float v) => v.ToString("F2", System.Globalization.CultureInfo.InvariantCulture);

    public override void Start()
    {
        _hijo = new GameObject("HijoDeCodigo");
        bool entidadOk = _hijo.EntityId != 0;
        _hijo.transform.position = new Vector3(1f, 1f, 0f);
        // `position` es UnityEngine.Vector3 (x/y/z en minúscula); el
        // alias Vector3 de este archivo es el de Interop (X/Y/Z).
        var leida = _hijo.transform.position;
        bool posOk = System.Math.Abs(leida.x - 1f) < 0.01f
            && System.Math.Abs(leida.y - 1f) < 0.01f
            && System.Math.Abs(leida.z - 0f) < 0.01f;
        var hallado = GameObject.Find("HijoDeCodigo");
        bool findOk = object.ReferenceEquals(hallado, _hijo);
        // GlassBehaviour no tiene `transform`: el padre es el wrapper
        // de esta misma entidad (patrón de la sonda de fachada).
        var padre = GameObject.GetOrCreateConNombreReal(EntityId).transform;
        _hijo.transform.SetParent(padre, false);
        bool padreOk = _hijo.transform.parent == padre;
        _hijo.SetActive(false);
        bool apagadoOk = !_hijo.activeSelf;
        _hijo.SetActive(true);
        bool encendidoOk = _hijo.activeSelf;
        var efimero = new GameObject("Efimero");
        bool efimeroOk = efimero.EntityId != 0 && efimero.EntityId != _hijo.EntityId;
        UnityEngine.Object.Destroy(efimero);
        Debug.Log($"[SONDA-GE] hijo entidad={_hijo.EntityId} entidad_ok={entidadOk} pos_ok={posOk} leida=({F(leida.x)},{F(leida.y)},{F(leida.z)}) find_ok={findOk} padre_ok={padreOk} activo_ok={apagadoOk && encendidoOk} efimero_ok={efimeroOk}");
    }

    public override void Update(float deltaTime)
    {
        if (_veredicto) return;
        _t += deltaTime;
        if (_t < 1f) return;
        _veredicto = true;
        var buscado = GameObject.Find("Efimero");
        bool destruidoOk = buscado is null;
        bool hijoVivo = _hijo is not null && GameObject.Find("HijoDeCodigo") is not null;
        bool ok = _hijo is not null && _hijo.EntityId != 0 && destruidoOk && hijoVivo;
        Debug.Log($"[SONDA-GE] RESULTADO gameobject_codigo {(ok ? "OK" : "FALLO")} entidad={_hijo?.EntityId} destruido_ok={destruidoOk} hijo_vivo={hijoVivo}");
    }
}
