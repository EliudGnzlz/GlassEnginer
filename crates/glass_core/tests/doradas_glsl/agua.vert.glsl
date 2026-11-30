#version 450
// Generado por el grafo de shaders «agua» de GlassEngine (etapa de vértices).
layout(location = 0) in vec3 in_position;
layout(location = 1) in vec3 in_normal;
layout(location = 2) in vec2 in_uv;
layout(location = 0) out vec3 v_world_pos;
layout(location = 1) out vec3 v_normal;
layout(location = 2) out vec2 v_uv;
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
    vec4 engine_time;
    vec4 user_globals[64];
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
    vec4 n71 = vec4(0.0, 1.0, 0.0, 1.0);
    float n51 = in_position.x;
    float n52 = 37.700001;
    float n53 = (n51 * n52);
    float n11 = u_globals.engine_time.x;
    float n55 = 1.200000;
    float n56 = (n11 * n55);
    float n57 = (n53 + n56);
    float n58 = sin(n57);
    float n59 = 0.070000;
    float n60 = (n58 * n59);
    float n61 = in_position.z;
    float n62 = 28.299999;
    float n63 = (n61 * n62);
    float n64 = 0.900000;
    float n65 = (n11 * n64);
    float n66 = (n63 + n65);
    float n67 = sin(n66);
    float n68 = 0.050000;
    float n69 = (n67 * n68);
    float n70 = (n60 + n69);
    float n74 = graph_interaction_distance_xz((u_push.model * vec4(in_position, 1.0)).xyz);
    float n75 = smoothstep(-0.550000, 0.300000, n74);
    float n76 = (1.0 - n75);
    float n77 = -0.100000;
    float n78 = (n76 * n77);
    float n79 = smoothstep(0.0, 0.350000, n74);
    float n80 = smoothstep(0.350000, 0.950000, n74);
    float n81 = (1.0 - n80);
    float n82 = (n79 * n81);
    float n83 = 0.050000;
    float n84 = (n82 * n83);
    float n85 = (n78 + n84);
    float n86 = (n70 + n85);
    vec4 n72 = (n71 * vec4(vec3(n86), 1.0));
    vec3 displaced = in_position + (n72).rgb;
    v_world_pos = (u_push.model * vec4(displaced, 1.0)).xyz;
    v_normal = transpose(inverse(mat3(u_push.model))) * in_normal;
    v_uv = in_uv;
    gl_Position = u_push.mvp * vec4(displaced, 1.0);
}
