#version 450
// Generado por el grafo de shaders «laser» de GlassEngine.
layout(location = 0) in vec3 v_world_pos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 0) out vec4 out_color;
layout(set = 0, binding = 0) uniform sampler2D base_color_tex;
layout(push_constant) uniform PushConstants {
    mat4 mvp;
    mat4 model;
    vec4 light_dir;
    vec4 light_color;
    vec4 material_params;
    vec4 object_color;
    vec4 camera_pos;
} u_push;
layout(set = 1, binding = 0) uniform GraphGlobals {
    vec4 interaction_point;
    vec4 interaction_shape;
} u_globals;
// Distancia con signo a la huella de caja en planta (XZ): el offset de
// mundo se lleva al marco local de la caja deshaciendo su rotación Y y
// se aplica la SDF clásica de caja 2D (negativa dentro, cero en el
// borde). Los semiejes van en el marco local: shape.x a lo largo del
// eje X del objeto y shape.y a lo largo de su eje Z.
float graph_sdf_box_xz(vec2 d) {
    float c = cos(u_globals.interaction_shape.z);
    float s = sin(u_globals.interaction_shape.z);
    vec2 local = vec2(d.x * c - d.y * s, d.x * s + d.y * c);
    vec2 q = abs(local) - u_globals.interaction_shape.xy;
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0);
}
// Máscara cenital (solo XZ) contra la forma activa: el disco del radio
// si la forma es esférica; la huella de caja orientada si es caja.
float graph_interaction_distance_xz(vec3 world_pos) {
    vec2 d = world_pos.xz - u_globals.interaction_point.xz;
    if (u_globals.interaction_shape.w > 0.5) {
        return graph_sdf_box_xz(d);
    }
    return length(d) - u_globals.interaction_point.w;
}
// Máscara 3D contra la forma activa: la esfera de verdad si la forma
// es esférica; si es caja, la huella es un prisma (la caja del canal
// no tiene altura), así que la distancia es la cenital.
float graph_interaction_distance(vec3 world_pos) {
    if (u_globals.interaction_shape.w > 0.5) {
        return graph_interaction_distance_xz(world_pos);
    }
    return distance(world_pos, u_globals.interaction_point.xyz) - u_globals.interaction_point.w;
}
// Hash de Morgan McGuire: el seno es solo el mezclador entero/fract del
// hash, no una onda periódica del patrón.
float graph_hash21(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}
float graph_value_noise(vec2 uv, float scale) {
    vec2 p = uv * scale;
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = graph_hash21(i);
    float b = graph_hash21(i + vec2(1.0, 0.0));
    float c = graph_hash21(i + vec2(0.0, 1.0));
    float d = graph_hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
vec2 graph_noise_gradient(vec2 p) {
    float a = graph_hash21(p) * 6.28318530718;
    return vec2(cos(a), sin(a));
}
float graph_gradient_noise(vec2 uv, float scale) {
    vec2 p = uv * scale;
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float n00 = dot(graph_noise_gradient(i), f);
    float n10 = dot(graph_noise_gradient(i + vec2(1.0, 0.0)), f - vec2(1.0, 0.0));
    float n01 = dot(graph_noise_gradient(i + vec2(0.0, 1.0)), f - vec2(0.0, 1.0));
    float n11 = dot(graph_noise_gradient(i + vec2(1.0, 1.0)), f - vec2(1.0, 1.0));
    float n = mix(mix(n00, n10, u.x), mix(n01, n11, u.x), u.y);
    return clamp(n * 0.5 + 0.5, 0.0, 1.0);
}
float graph_fbm_noise(vec2 uv, float scale, int octaves, float lacunarity, float gain) {
    vec2 p = uv * scale;
    float sum = 0.0;
    float amp = 1.0;
    float total = 0.0;
    for (int i = 0; i < 6; ++i) {
        if (i >= octaves) break;
        sum += graph_value_noise(p, 1.0) * amp;
        total += amp;
        p *= lacunarity;
        amp *= gain;
    }
    return total > 0.0 ? sum / total : 0.0;
}
void main() {
    vec4 n9 = vec4(1.0, 0.080000, 0.050000, 1.0);
    vec4 n10 = vec4(1.0, 0.970000, 0.920000, 1.0);
    vec2 n1 = v_uv;
    float n3 = (n1).x;
    float n2 = -0.500000;
    float n4 = (n3 + n2);
    float n5 = abs(n4);
    float n6 = smoothstep(0.0, 0.500000, n5);
    float n7 = (1.0 - n6);
    float n8 = pow(n7, 3.0);
    vec4 n11 = mix(n9, n10, vec4(vec3(n8), 1.0));
    float n14 = 0.800000;
    float n12 = 3.200000;
    float n13 = (n8 * n12);
    float n15 = (n14 + n13);
    vec4 n16 = (n11 * vec4(vec3(n15), 1.0));
    out_color = n16;
}
