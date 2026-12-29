using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del paquete 3 de hubs: familias restantes ejercitadas
    /// en Play con valores medidos. Log: [SONDA-P3] y GLOBAL.
    /// </summary>
    [RequireComponent(typeof(BoxCollider), typeof(Rigidbody))]
    public class SondaTiposRestantes : MonoBehaviour, ISerializationCallbackReceiver
    {
        private bool _globalOk = true;
        public void OnBeforeSerialize() { }
        public void OnAfterDeserialize() { }

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-P3] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            // Animación.
            var clip = new AnimationClip { name = "Correr", length = 1.5f, wrapMode = WrapMode.Loop };
            var baseCtrl = new RuntimeAnimatorController();
            var over = new AnimatorOverrideController(baseCtrl);
            over["Correr"] = clip;
            var anim = gameObject.AddComponent<Animator>();
            anim.SetIKPositionWeight(AvatarIKGoal.RightHand, 0.8f);
            anim.SetIKPosition(AvatarIKGoal.RightHand, new Vector3(1f, 2f, 3f));
            Resultado("Animacion",
                clip.isLooping && !clip.empty && over["Correr"] == clip &&
                over.animationClips.Length == 1 &&
                anim.GetIKPositionWeight(AvatarIKGoal.RightHand) == 0.8f &&
                anim.GetIKPosition(AvatarIKGoal.RightHand).y == 2f &&
                (int)AvatarIKGoal.LeftHand == 2 && (int)AvatarIKHint.RightElbow == 3,
                $"clip={clip.length} ikPeso={anim.GetIKPositionWeight(AvatarIKGoal.RightHand)}");

            // MaterialPropertyBlock + Renderer.
            var bloque = new MaterialPropertyBlock();
            bloque.SetFloat("_Brillo", 2.5f);
            bloque.SetColor("_Tinte", Color.red);
            var mr = gameObject.AddComponent<MeshRenderer>();
            mr.SetPropertyBlock(bloque);
            var leido = new MaterialPropertyBlock();
            mr.GetPropertyBlock(leido);
            // .147: copia al fijar (mutar despues no cambia lo fijado),
            // indice separado y null limpia, como Unity.
            bloque.SetColor("_Color", Color.green);
            var leido2 = new MaterialPropertyBlock();
            mr.GetPropertyBlock(leido2);
            var bloqueIdx = new MaterialPropertyBlock();
            bloqueIdx.SetColor("_BaseColor", Color.blue);
            mr.SetPropertyBlock(bloqueIdx, 1);
            var leidoIdx = new MaterialPropertyBlock();
            mr.GetPropertyBlock(leidoIdx, 1);
            mr.SetPropertyBlock(null);
            var leidoNulo = new MaterialPropertyBlock();
            mr.GetPropertyBlock(leidoNulo);
            Resultado("MaterialPropertyBlock",
                !bloque.isEmpty && leido.GetFloat("_Brillo") == 2.5f &&
                leido.GetColor("_Tinte").r == 1f && leido.HasProperty("_Tinte") &&
                leido2.GetColor("_Color").g == 0f &&
                leidoIdx.GetColor("_BaseColor").b == 1f &&
                leidoNulo.isEmpty,
                $"brillo={leido.GetFloat("_Brillo")} copiaR={leido2.GetColor("_Color").r} idxB={leidoIdx.GetColor("_BaseColor").b} nuloVacio={leidoNulo.isEmpty}");

            // UI ambiguos: resuelven al tipo de UnityEngine.UI.
            var raw = gameObject.AddComponent<RawImage>();
            var input = gameObject.AddComponent<InputField>();
            var scroll = gameObject.AddComponent<ScrollRect>();
            Resultado("UIAmbiguos",
                raw != null && input != null && scroll != null &&
                raw.GetType().Namespace == "UnityEngine.UI",
                $"raw={raw.GetType().FullName}");

            // UI canvas.
            var vh = new VertexHelper();
            vh.AddVert(new Vector3(0f, 0f, 0f), Color.white, Vector2.zero);
            vh.AddVert(new Vector3(1f, 0f, 0f), Color.white, Vector2.right);
            vh.AddVert(new Vector3(0f, 1f, 0f), Color.white, Vector2.up);
            vh.AddTriangle(0, 1, 2);
            var cr = gameObject.AddComponent<CanvasRenderer>();
            Resultado("UICanvas",
                vh.currentVertCount == 3 && vh.currentIndexCount == 3 &&
                cr.materialCount == 0 &&
                (int)Selectable.SelectionState.Selected == 3,
                $"verts={vh.currentVertCount} indices={vh.currentIndexCount}");

            // Audio + TrailRenderer.
            var filtro = gameObject.AddComponent<AudioLowPassFilter>();
            filtro.cutoffFrequency = 1200f;
            var trail = gameObject.AddComponent<TrailRenderer>();
            trail.time = 2f;
            AudioListener.volume = 0.7f;
            Resultado("AudioTrail",
                filtro.cutoffFrequency == 1200f && trail.time == 2f &&
                trail.emitting && AudioListener.volume == 0.7f,
                $"cutoff={filtro.cutoffFrequency} trail={trail.time}");

            // Constraints/joints + varios.
            var pc = gameObject.AddComponent<UnityEngine.Animations.ParentConstraint>();
            int idx = pc.AddSource(new UnityEngine.Animations.ConstraintSource
            {
                sourceTransform = transform,
                weight = 0.5f,
            });
            var hinge = gameObject.AddComponent<HingeJoint>();
            hinge.motor = new JointMotor { targetVelocity = 90f, force = 10f };
            Resultado("ConstraintsJoints",
                idx == 0 && pc.sourceCount == 1 &&
                pc.GetSource(0).weight == 0.5f &&
                hinge.motor.targetVelocity == 90f,
                $"fuentes={pc.sourceCount} motor={hinge.motor.targetVelocity}");

            // Filtros de audio reales (.150): defectos y acotado de
            // Unity, eco nuevo y preset Off sin procesar. Los
            // valores se miden, no se escriben.
            var high = gameObject.AddComponent<AudioHighPassFilter>();
            var dist = gameObject.AddComponent<AudioDistortionFilter>();
            var echo = gameObject.AddComponent<AudioEchoFilter>();
            var reverb = gameObject.AddComponent<AudioReverbFilter>();
            filtro.cutoffFrequency = 1f;
            filtro.lowpassResonanceQ = 99f;
            dist.distortionLevel = 2f;
            echo.delay = 1f;
            echo.decayRatio = -1f;
            echo.dryMix = 2f;
            echo.wetMix = 0.25f;
            Resultado("FiltrosAudio150",
                filtro.cutoffFrequency == 10f && filtro.lowpassResonanceQ == 10f
                && high.cutoffFrequency == 5000f && high.highpassResonanceQ == 1f
                && dist.distortionLevel == 1f
                && echo.delay == 10f && echo.decayRatio == 0f
                && echo.dryMix == 1f && echo.wetMix == 0.25f
                && reverb.decayTime == 1.49f && reverb.room == -1000f
                && reverb.reverbPreset == AudioReverbPreset.Generic,
                $"low={filtro.cutoffFrequency}/{filtro.lowpassResonanceQ} high={high.cutoffFrequency} dist={dist.distortionLevel} echo={echo.delay}/{echo.decayRatio} reverb={reverb.decayTime}/{reverb.room}");

            Debug.Log($"[SONDA-P3] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
