using System;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Medición M8 (evaluación de buffers). Cuenta frames en el standalone:
/// calienta 120 frames, registra [M8Medicion] INICIO, cuenta 200 frames
/// más y registra [M8Medicion] FIN (200 bastan: el FPS es estable). El driver mide el tiempo de pared
/// entre ambas líneas y calcula el FPS. No toca materiales ni escenas.
/// </summary>
public sealed class M8MedicionTest : GlassBehaviour
{
    private int _frame;
    private bool _fin;

    public override void Update(float deltaTime)
    {
        _frame++;
        if (_fin) return;
        if (_frame == 120)
        {
            Debug.Log("[M8Medicion] INICIO");
        }
        if (_frame == 320)
        {
            Debug.Log("[M8Medicion] FIN");
            _fin = true;
        }
    }
}
