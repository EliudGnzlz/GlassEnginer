using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Publica la textura global «mapa» desde el modelo del damero
/// (cubo_checker_opaco, imagen 0) para el físico de R6-A2: el plano con
/// el grafo `global_tex_test` debe verse como un damero mientras el
/// global está publicado, y blanco si se limpia o nadie publica.
/// </summary>
public sealed class GlobalTextureTest : GlassBehaviour
{
    public override void Start()
    {
        Shader.SetGlobalTexture("mapa", "cubo_checker_opaco", 0);
        Log("GlobalTextureTest: publicada textura global 'mapa' desde cubo_checker_opaco.");
    }
}
