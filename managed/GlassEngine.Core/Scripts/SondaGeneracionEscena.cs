using System.Collections.Generic;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda real de generación de escena para el test E2E
/// Rust+CoreCLR+C# (crates/glass_scripting/tests/
/// generacion_escena_e2e.rs): cuenta los callbacks que de verdad
/// entrega el puente, por generación sellada. No es un script de
/// juego; vive en la fachada para que el test lo instancie por la
/// misma vía que cualquier GlassBehaviour.
/// </summary>
public sealed class SondaGeneracionEscena : GlassBehaviour
{
    public static int AwakeCount;
    public static int OnDisableCount;
    public static int OnDestroyCount;
    public static int UpdateCount;

    /// <summary>Generaciones que recibieron Update, en orden.</summary>
    public static readonly List<ulong> GeneracionesActualizadas = new();

    public override void Awake() => AwakeCount++;

    public override void OnDisable() => OnDisableCount++;

    public override void OnDestroy() => OnDestroyCount++;

    public override void Update(float deltaTime)
    {
        UpdateCount++;
        GeneracionesActualizadas.Add(Generation);
    }
}
