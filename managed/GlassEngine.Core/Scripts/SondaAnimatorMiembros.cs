using System.Collections.Generic;
using UnityEngine;
using UnityEngine.UI;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda de miembros Animator y raíces del volcado 2026-12-12.
    /// Log: [SONDA-AM].
    /// </summary>
    public class SondaAnimatorMiembros : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-AM] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var anim = gameObject.AddComponent<Animator>();
            var rot = Quaternion.Euler(10f, 20f, 30f);
            anim.SetIKRotation(AvatarIKGoal.LeftHand, rot);
            anim.SetIKRotationWeight(AvatarIKGoal.LeftHand, 0.75f);
            anim.SetBoneLocalRotation(HumanBodyBones.Spine, rot);
            Resultado("AnimatorIKHuesos",
                anim.GetIKRotation(AvatarIKGoal.LeftHand) == rot &&
                anim.GetBoneLocalRotation(HumanBodyBones.Spine) == rot,
                $"ik={anim.GetIKRotation(AvatarIKGoal.LeftHand)}");

            var aoc = new AnimatorOverrideController();
            var clip = new AnimationClip { name = "Idle" };
            var clip2 = new AnimationClip { name = "Idle2" };
            aoc.ApplyOverrides(new List<KeyValuePair<AnimationClip, AnimationClip>>
            {
                new(clip, clip2),
            });
            var mesh = new Mesh { colors32 = new[] { new Color32(255, 0, 0, 255) } };
            Resultado("OverrideYMesh",
                aoc["Idle"] == clip2 && mesh.colors32.Length == 1,
                $"clip={aoc["Idle"]?.name} colores={mesh.colors32.Length}");

            var input = gameObject.AddComponent<InputField>();
            string editado = "";
            input.onEndEdit.AddListener(t => editado = t);
            input.text = "hola";
            input.ActivateInputField();
            input.DeactivateInputField();
            var scroll = gameObject.AddComponent<ScrollRect>();
            scroll.verticalNormalizedPosition = 0.25f;
            Resultado("InputYScroll",
                editado == "hola" && scroll.verticalNormalizedPosition == 0.25f &&
                scroll.normalizedPosition.y == 0.25f,
                $"editado={editado} scroll={scroll.verticalNormalizedPosition}");

            var trail = gameObject.AddComponent<TrailRenderer>();
            trail.SetPositions(new[] { Vector3.zero, Vector3.one });
            var leidas = new Vector3[2];
            int n = trail.GetPositions(leidas);
            var raw = gameObject.AddComponent<RawImage>();
            raw.texture = new Texture2D(4, 4) { name = "sonda" };
            Resultado("TrailYRawImage",
                trail.positionCount == 2 && n == 2 && leidas[1] == Vector3.one &&
                raw.texture != null && raw.texture.name == "sonda",
                $"posiciones={trail.positionCount} textura={raw.texture?.name}");

            Debug.Log($"[SONDA-AM] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
