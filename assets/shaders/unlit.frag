#version 450

// Fragmento sin iluminación para shaders ShaderLab unlit de Unity
// (retículas de mira, inner de scope, láser): textura × color del
// material × color de vértice. El estado (Blend/ZTest/Stencil/
// ColorMask/Queue) lo fija el pipeline de superficie del material,
// no este shader. Mismos push constants y set 0 que el PBR.

layout(location = 0) in vec3 v_world_pos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 4) in vec4 v_color;

layout(location = 0) out vec4 out_color;

layout(push_constant) uniform PushConstants {
    mat4 mvp;
    mat4 model;
    vec4 light_dir;
    vec4 light_color;
    vec4 material_params;
    vec4 object_color;
    vec4 camera_pos;
    vec4 lm_params;
    vec4 emissive;
    vec4 uv_transform;
} u_push;

layout(set = 0, binding = 0) uniform sampler2D base_color_tex;

void main() {
    vec2 uv_base = v_uv * u_push.uv_transform.xy + u_push.uv_transform.zw;
    vec4 base_tex = texture(base_color_tex, uv_base);
    vec4 color = base_tex * u_push.object_color * v_color;
    color.rgb += u_push.emissive.rgb * u_push.emissive.w;
    out_color = color;
}
