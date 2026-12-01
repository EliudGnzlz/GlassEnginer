using System;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Prueba fisica M5 (fachada C# de materiales). Corre en el binario puro
/// con la escena M5Fisico.scene.json. Fase 0: F1 (aislamiento de instancia)
/// + F4 (metallico 1 vs 0 para el render); fase 1: F2 (reasignacion solo B),
/// F2b (mutar el compartido afecta a todos), F3 (multimaterial por rango)
/// y F6 (errores: handle obsoleto, valor fuera de rango, arrays corto/largo).
/// Escribe una linea [M5Fisico] por verificacion y [M5Fisico] FIN al cerrar.
/// Script de prueba: vive en el repo como los demas *Test.cs.
/// </summary>
public sealed class M5FisicoTest : GlassBehaviour
{
    private int _frame;
    private int _frameFase0 = -1;
    private bool _fase0;
    private bool _fin;

    public override void Update(float deltaTime)
    {
        _frame++;
        if (_fin) return;

        var ra = GameObject.GetOrCreate(31, "Cubo A").GetComponent<MeshRenderer>() ?? GameObject.GetOrCreate(31, "Cubo A").AddComponent<MeshRenderer>();
        var rb = GameObject.GetOrCreate(32, "Cubo B").GetComponent<MeshRenderer>() ?? GameObject.GetOrCreate(32, "Cubo B").AddComponent<MeshRenderer>();
        var rc = GameObject.GetOrCreate(33, "Cubo C").GetComponent<MeshRenderer>() ?? GameObject.GetOrCreate(33, "Cubo C").AddComponent<MeshRenderer>();
        var redificio = GameObject.GetOrCreate(34, "Edificio").GetComponent<MeshRenderer>() ?? GameObject.GetOrCreate(34, "Edificio").AddComponent<MeshRenderer>();

        // Puerta: el edificio necesita su GLB cargado para tener rangos.
        int rangosEdificio = RuntimeBridge.MaterialRangeCount(34);
        if (!_fase0)
        {
            if (rangosEdificio == 0 && _frame < 3600) return;
            if (rangosEdificio == 0) Debug.Log("[M5Fisico] F3-TIMEOUT edificio sin rangos tras 3600 frames");
            // Puerta 2: el activo 'oro' debe estar cargado. Antes de cargar,
            // sharedMaterial devuelve la instancia ("oro (Instance)"); solo
            // con el activo en cache el compartido se llama "oro". Sin esta
            // puerta, F1 mediria el respaldo y la instancia naceria del
            // defecto en vez de oro.
            var compartidoA = ra.sharedMaterial;
            if (compartidoA is null || compartidoA.name != "oro")
            {
                if (_frame < 3600) return;
                Debug.Log("[M5Fisico] F1-TIMEOUT oro sin cargar tras 3600 frames");
            }
            // Si la puerta creo la instancia antes de cargar oro, se libera
            // y se vuelve a crear ya desde el activo.
            ra.material = null;
            rb.material = null;
            _fase0 = true;

            // F1: aislamiento de instancia (ambos parten de "oro").
            var instA = ra.material;
            var instB = rb.material;
            if (instA is null || instB is null) { Debug.Log("[M5Fisico] F1-ERROR material null"); _fin = true; return; }
            instA.roughness = 0.1f;
            instB.roughness = 0.9f;
            float raR = ra.material!.roughness;
            float rbR = rb.material!.roughness;
            float oroR = ra.sharedMaterial is null ? -1f : ra.sharedMaterial.roughness;
            Debug.Log($"[M5Fisico] F1 A.roughness={raR} B.roughness={rbR} compartido_oro.roughness={oroR} (esperado 0.1 / 0.9 / 0.28)");
            // DIAG: JSON crudo por handle (para cazar el cruce de valores F1/F6A).
            uint hInstA = RuntimeBridge.MaterialGetInstance(31, 0);
            uint hCompA = RuntimeBridge.MaterialGetShared(31, 0);
            Debug.Log($"[M5Fisico] DIAG-F1 hInstA={hInstA} hCompA={hCompA} nombreCompA={RuntimeBridge.MaterialGetSharedName(hCompA)}");
            Debug.Log($"[M5Fisico] DIAG-F1 jsonInstA={RuntimeBridge.MaterialGetJson(hInstA)}");
            Debug.Log($"[M5Fisico] DIAG-F1 jsonCompA={RuntimeBridge.MaterialGetJson(hCompA)}");

            // F4: metallico 1 vs 0 (el driver mide los pixeles tras F4-LISTO).
            instA.metallic = 1.0f;
            instB.metallic = 0.0f;
            Debug.Log($"[M5Fisico] F4 A.metallic={ra.material!.metallic} B.metallic={rb.material!.metallic} (esperado 1 / 0)");
            Debug.Log("[M5Fisico] F4-LISTO");
            _frameFase0 = _frame;
            return;
        }

        if (_frame - _frameFase0 < 90) return; // 90 frames para que el driver capture el render F4
        _fin = true;

        // F2: reasignar el compartido de B no toca a A.
        var mate = rc.sharedMaterial;
        if (mate is null) { Debug.Log("[M5Fisico] F2-ERROR sharedMaterial de C null"); return; }
        rb.sharedMaterial = mate;
        string nombreA = ra.sharedMaterial is null ? "null" : ra.sharedMaterial.name;
        string nombreB = rb.sharedMaterial is null ? "null" : rb.sharedMaterial.name;
        Debug.Log($"[M5Fisico] F2 A.shared={nombreA} B.shared={nombreB} (esperado oro / mate)");

        // F2b: mutar el compartido afecta a todos sus usuarios.
        rb.sharedMaterial!.roughness = 0.2f;
        float mateEnC = rc.sharedMaterial is null ? -1f : rc.sharedMaterial.roughness;
        Debug.Log($"[M5Fisico] F2b compartido_mate.roughness_en_C={mateEnC} (esperado 0.2)");

        // F3: multimaterial por rango.
        var mats = redificio.materials;
        Debug.Log($"[M5Fisico] F3 rangos_edificio={mats.Length} (MaterialRangeCount={rangosEdificio})");
        if (mats.Length >= 2)
        {
            mats[0].albedo = Color.red;
            mats[1].albedo = Color.blue;
            redificio.materials = mats;
            var releido = redificio.materials;
            Debug.Log($"[M5Fisico] F3 releido0=({releido[0].albedo.r},{releido[0].albedo.g},{releido[0].albedo.b}) releido1=({releido[1].albedo.r},{releido[1].albedo.g},{releido[1].albedo.b}) (esperado (1,0,0) / (0,0,1))");
            // Array corto: el rango 1 debe conservar su azul.
            redificio.materials = new Material[] { releido[0] };
            var trasCorto = redificio.materials;
            Debug.Log($"[M5Fisico] F3-CORTO rango1=({trasCorto[1].albedo.r},{trasCorto[1].albedo.g},{trasCorto[1].albedo.b}) (esperado (0,0,1))");
            // Array largo: los extras se ignoran, sin tumbar nada.
            var largo = new Material[mats.Length + 2];
            for (int i = 0; i < largo.Length; i++) largo[i] = releido[i % mats.Length];
            redificio.materials = largo;
            var trasLargo = redificio.materials;
            Debug.Log($"[M5Fisico] F3-LARGO rangos={trasLargo.Length} rango0=({trasLargo[0].albedo.r},{trasLargo[0].albedo.g},{trasLargo[0].albedo.b}) (esperado {mats.Length} / (1,0,0))");
        }
        else
        {
            Debug.Log("[M5Fisico] F3-SOLO-1-RANGO el edificio tiene un solo rango; per-rango no aplicable");
        }

        // F6a: handle obsoleto tras Release (A perdio su instancia al reasignar? no:
        // A conserva la suya; se libera aqui a proposito).
        var matA = ra.material;
        if (matA is not null)
        {
            float antes = matA.roughness;
            // DIAG: mismo par handle/JSON en el momento F6A.
            uint hInstA2 = RuntimeBridge.MaterialGetInstance(31, 0);
            uint hCompA2 = RuntimeBridge.MaterialGetShared(31, 0);
            Debug.Log($"[M5Fisico] DIAG-F6A hInstA={hInstA2} hCompA={hCompA2} nombreCompA={RuntimeBridge.MaterialGetSharedName(hCompA2)}");
            Debug.Log($"[M5Fisico] DIAG-F6A jsonInstA={RuntimeBridge.MaterialGetJson(hInstA2)}");
            Debug.Log($"[M5Fisico] DIAG-F6A jsonCompA={RuntimeBridge.MaterialGetJson(hCompA2)}");
            matA.Release();
            bool validoTras = matA.IsValid;
            matA.roughness = 0.9f; // debe ser no-op
            Debug.Log($"[M5Fisico] F6A IsValid_tras_Release={validoTras} roughness_tras_set={matA.roughness} (esperado False / {antes})");
        }

        // F6b: valor fuera de rango rechazado, espejo en sync (B tiene instancia
        // nueva del mate efectivo, cuya roughness es 0.2 tras F2b).
        var matB = rb.material;
        if (matB is not null)
        {
            float antes = matB.roughness;
            matB.roughness = 5.0f; // fuera de [0,1]: Rust lo rechaza
            Debug.Log($"[M5Fisico] F6B roughness_antes={antes} roughness_tras_5={matB.roughness} (esperado {antes} / {antes})");
        }

        Debug.Log("[M5Fisico] FIN");
    }
}
