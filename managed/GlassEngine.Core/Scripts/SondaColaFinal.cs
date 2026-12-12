using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de la cola final: Animator, SetPropertyBlock,
    /// MeshRenderer, TrailRenderer y LineRenderer en Play.
    /// Log: [SONDA-CF].
    /// </summary>
    public class SondaColaFinal : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-CF] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var anim = gameObject.AddComponent<Animator>();
            anim.SetTarget(AvatarTarget.Root, 0.5f);
            Resultado("Animator",
                anim.GetBehaviours<StateMachineBehaviour>().Length == 0 &&
                anim.GetLayerName(0) == "Base Layer" &&
                anim.bodyPosition == transform.position,
                $"capa={anim.GetLayerName(0)}");

            var mr = gameObject.AddComponent<MeshRenderer>();
            var bloque = new MaterialPropertyBlock();
            bloque.SetFloat("_Brillo", 3f);
            mr.SetPropertyBlock(bloque, 0);
            var leido = new MaterialPropertyBlock();
            mr.GetPropertyBlock(leido, 0);
            mr.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.TwoSided;
            Resultado("MeshRendererPropertyBlock",
                leido.GetFloat("_Brillo") == 3f &&
                mr.shadowCastingMode == UnityEngine.Rendering.ShadowCastingMode.TwoSided &&
                mr.receiveShadows,
                $"brillo={leido.GetFloat("_Brillo")} sombras={mr.shadowCastingMode}");

            var trail = gameObject.AddComponent<TrailRenderer>();
            trail.widthMultiplier = 0.5f;
            trail.textureMode = LineTextureMode.Tile;
            var linea = gameObject.AddComponent<LineRenderer>();
            linea.textureScale = new Vector2(2f, 1f);
            Resultado("TrailYLinea",
                trail.widthMultiplier == 0.5f &&
                trail.textureMode == LineTextureMode.Tile &&
                linea.textureScale.x == 2f,
                $"trail={trail.widthMultiplier} escala={linea.textureScale}");

            Debug.Log($"[SONDA-CF] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
