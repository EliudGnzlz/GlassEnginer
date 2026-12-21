#version 450
// Retícula holográfica (capacidad general ShaderLab unlit):
// reproduce la fórmula habitual de estos shaders en Unity BIRP:
// alfa de textura (SingleChannel/alfa-desde-gris) × alfa de
// vértice, brillo pow y realce clamp. _MaxIntensity viaja en
// emissive.w. Salida con alfa 0: con Blend One One solo suma RGB.
layout(location = 0) in vec3 v_world_pos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 4) in vec4 v_color;
layout(location = 0) out vec4 out_color;
layout(push_constant) uniform PushConstants {
    mat4 mvp; mat4 model; vec4 light_dir; vec4 light_color;
    vec4 material_params; vec4 object_color; vec4 camera_pos;
    vec4 lm_params; vec4 emissive; vec4 uv_transform;
} u_push;
layout(set = 0, binding = 0) uniform sampler2D base_color_tex;
void main() {
    vec2 uv_base = v_uv * u_push.uv_transform.xy + u_push.uv_transform.zw;
    float tex_a = texture(base_color_tex, uv_base).a;
    float vertex_alpha = v_color.a;
    float max_intensity = u_push.emissive.w > 0.0 ? u_push.emissive.w : 1.0;
    float clamp_result = clamp(pow(tex_a * vertex_alpha * max_intensity, 2.0) - 1.0, 0.0, 1.0);
    float brightness = pow(tex_a, mix(4.0, 1.0, vertex_alpha));
    vec3 rgb = (v_color.rgb * u_push.object_color.rgb + clamp_result) * brightness;
    out_color = vec4(rgb, 0.0);
}
