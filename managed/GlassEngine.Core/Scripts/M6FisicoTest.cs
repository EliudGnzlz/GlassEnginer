using System;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Prueba fisica M6 (A3: la validacion de rangos lee las defs). Corre en el
/// binario EDITOR con --standalone y la escena M6Fisico.scene.json (el binario
/// puro no inicializa el ScriptHost). Puerta: el activo 'oro' debe estar
/// cargado (sharedMaterial.name == "oro", mismo patron que M5). Verifica:
/// BASE (espejo oro metallic 1 / roughness 0.28), RECHAZO (SetJson directo
/// con metallic 1.5 fuera del [0,1] de la def: rc != 0 y LastError con
/// 'metallic' y '[0,1]'), ESPEJO (tras el rechazo el compartido sigue en
/// metallic 1) y SETTER (la propiedad metallic = 1.5 tambien falla sin tocar
/// el espejo). Escribe una linea [M6Fisico] por verificacion y [M6Fisico]
/// FIN al cerrar. Script de prueba: vive en el repo como los demas *Test.cs.
/// </summary>
public sealed class M6FisicoTest : GlassBehaviour
{
    private int _frame;
    private bool _fin;

    public override void Update(float deltaTime)
    {
        _frame++;
        if (_fin) return;

        var ra = GameObject.GetOrCreate(31, "Cubo A").GetComponent<MeshRenderer>() ?? GameObject.GetOrCreate(31, "Cubo A").AddComponent<MeshRenderer>();

        // Puerta: el activo 'oro' debe estar cargado. Antes de cargar,
        // sharedMaterial devuelve la instancia ("oro (Instance)"); solo con
        // el activo en cache el compartido se llama "oro".
        var comp = ra.sharedMaterial;
        if (comp is null || comp.name != "oro")
        {
            if (_frame < 3600) return;
            Debug.Log("[M6Fisico] TIMEOUT oro sin cargar tras 3600 frames");
            _fin = true;
            return;
        }

        // BASE: espejo del compartido oro.
        Debug.Log($"[M6Fisico] BASE metallic={comp.metallic} roughness={comp.roughness} (esperado 1 / 0.28)");

        // RECHAZO directo por el puente: metallic 1.5 fuera del [0,1] de la def.
        int rc = RuntimeBridge.MaterialSetJson(comp.Handle, "{\"metallic\": 1.5}");
        string? err = RuntimeBridge.MaterialLastError();
        Debug.Log($"[M6Fisico] RECHAZO rc={rc} error={err}");

        // ESPEJO: tras el rechazo, el compartido sigue en metallic 1.
        comp.Refresh();
        Debug.Log($"[M6Fisico] ESPEJO metallic={comp.metallic} (esperado 1)");

        // Via la propiedad: el setter envia el mismo JSON y tambien debe
        // fallar sin tocar el espejo.
        comp.metallic = 1.5f;
        Debug.Log($"[M6Fisico] SETTER metallic={comp.metallic} (esperado 1)");

        Debug.Log("[M6Fisico] FIN");
        _fin = true;
    }
}
