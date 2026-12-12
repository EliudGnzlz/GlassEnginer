using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de la cola de hubs: LineRenderer, Animator,
    /// AudioReverbFilter y Shader en Play. Log: [SONDA-COLA].
    /// </summary>
    public class SondaColaHubs : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-COLA] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var linea = gameObject.AddComponent<LineRenderer>();
            linea.positionCount = 2;
            linea.SetPosition(0, Vector3.zero);
            linea.SetPosition(1, Vector3.right);
            linea.widthMultiplier = 2f;
            linea.generateLightingData = true;
            var mesh = new Mesh();
            linea.BakeMesh(mesh);
            Resultado("LineRenderer",
                linea.widthMultiplier == 2f && linea.generateLightingData &&
                mesh.vertexCount == 2,
                $"ancho={linea.widthMultiplier} verts={mesh.vertexCount}");

            var anim = gameObject.AddComponent<Animator>();
            anim.runtimeAnimatorController = new RuntimeAnimatorController();
            anim.avatar = new Avatar();
            anim.applyRootMotion = true;
            anim.speed = 1.5f;
            anim.updateMode = AnimatorUpdateMode.UnscaledTime;
            Resultado("Animator",
                anim.runtimeAnimatorController != null && anim.avatar != null &&
                anim.applyRootMotion && anim.speed == 1.5f &&
                anim.GetLayerIndex("Base Layer") == 0 &&
                anim.parameters.Length == 0,
                $"speed={anim.speed} modo={anim.updateMode}");

            var reverb = gameObject.AddComponent<AudioReverbFilter>();
            reverb.reverbPreset = AudioReverbPreset.Cave;
            reverb.room = -500f;
            reverb.decayHFRatio = 0.5f;
            Resultado("AudioReverbFilter",
                reverb.reverbPreset == AudioReverbPreset.Cave &&
                reverb.room == -500f && reverb.decayHFRatio == 0.5f &&
                reverb.hfReference == 5000f,
                $"preset={reverb.reverbPreset} room={reverb.room}");

            var shader = Shader.Find("Standard");
            int id = Shader.PropertyToID("_Color");
            Shader.SetGlobalInt("_Contador", 3);
            Resultado("Shader",
                shader != null && shader.name == "Standard" &&
                shader.isSupported && id == Shader.PropertyToID("_Color"),
                $"shader={shader?.name} id={id}");

            Debug.Log($"[SONDA-COLA] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
