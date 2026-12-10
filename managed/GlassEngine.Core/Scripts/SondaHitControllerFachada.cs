using GlassEngine.Core;
using GlassEngine.Core.Physics;
using UnityEngine;
using Vector3 = GlassEngine.Core.Interop.Vector3;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda paquete 3 (sitio 2): el personaje lo mueve el componente de
/// fachada (UnityEngine.CharacterController) y este GlassBehaviour escucha
/// el hit de motor. hit.controller debe ser el envoltorio del personaje
/// nativo (misma entidad, creado, radio real), no null.
/// </summary>
public class SondaHitControllerFachada : GlassBehaviour
{
    private UnityEngine.CharacterController _fachada = null!;
    private bool _montado;
    private bool _veredicto;
    private float _t;

    private static string F(float v) => v.ToString("F2", System.Globalization.CultureInfo.InvariantCulture);

    public override void Start()
    {
        var go = GameObject.GetOrCreateConNombreReal(EntityId);
        _fachada = go.AddComponent<UnityEngine.CharacterController>();
        _fachada.radius = 0.35f;
        _fachada.height = 1.8f;
        _montado = true;
        Debug.Log("[SONDA-CC] fachada montada");
    }

    public override void OnControllerColliderHit(GlassEngine.Core.Physics.ControllerColliderHit hit)
    {
        if (_veredicto) return;
        _veredicto = true;
        bool ok = hit.controller != null
            && hit.controller.EntityId == EntityId
            && hit.controller.IsCreated
            && System.Math.Abs(hit.controller.Radius - 0.35f) < 0.01f;
        string detalle = hit.controller == null
            ? "controller=null"
            : $"entidad={hit.controller.EntityId} (propia {EntityId}) creado={hit.controller.IsCreated} radio={F(hit.controller.Radius)}";
        Debug.Log($"[SONDA-CC] RESULTADO hit_controller_fachada {(ok ? "OK" : "FALLO")} {detalle}");
    }

    public override void Update(float deltaTime)
    {
        if (!_montado) return;
        _t += deltaTime;
        _fachada.Move(new Vector3(2.2f * deltaTime, -1.0f * deltaTime, 0f));
        if (_t > 3f && !_veredicto)
        {
            _veredicto = true;
            Debug.Log("[SONDA-CC] RESULTADO hit_controller_fachada FALLO sin hit en 3 s");
        }
    }
}
