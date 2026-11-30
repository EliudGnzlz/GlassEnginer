#version 450
// Generado por el grafo de shaders «fuego» de GlassEngine.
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
    vec4 n38 = vec4(0.550000, 0.050000, 0.0, 1.0);
    vec4 n39 = vec4(1.0, 0.420000, 0.050000, 1.0);
    vec2 n1 = v_uv;
    float n3 = (n1).x;
    float n4 = (n1).y;
    float n2 = u_globals.engine_time.x;
    float n5 = 0.550000;
    float n6 = (n2 * n5);
    float n7 = (n4 - n6);
    vec4 n8 = vec4(n3, n7, 0.0, 1.0);
    float n9 = graph_fbm_noise((n8).xy, 3.0, 4, 2.0, 0.500000);
    float n15 = 0.750000;
    float n16 = (n9 * n15);
    float n10 = 0.900000;
    float n11 = (n2 * n10);
    float n12 = (n4 - n11);
    vec4 n13 = vec4(n3, n12, 0.0, 1.0);
    float n14 = graph_fbm_noise((n13).xy, 6.500000, 3, 2.0, 0.500000);
    float n17 = 0.250000;
    float n18 = (n14 * n17);
    float n19 = (n16 + n18);
    float n20 = (1.0 - n4);
    float n21 = 0.750000;
    float n22 = (n20 * n21);
    float n23 = (n19 + n22);
    float n24 = 0.520000;
    float n25 = (n23 - n24);
    float n37 = clamp(n25, 0.0, 1.0);
    float n40 = smoothstep(0.150000, 0.550000, n37);
    vec4 n41 = mix(n38, n39, vec4(vec3(n40), 1.0));
    vec4 n42 = vec4(1.0, 0.850000, 0.350000, 1.0);
    float n43 = smoothstep(0.550000, 0.850000, n37);
    vec4 n44 = mix(n41, n42, vec4(vec3(n43), 1.0));
    vec4 n46 = vec4(1.0, 0.980000, 0.850000, 1.0);
    float n45 = smoothstep(0.800000, 1.050000, n25);
    vec4 n47 = mix(n44, n46, vec4(vec3(n45), 1.0));
    float n50 = 1.300000;
    float n48 = 1.400000;
    float n49 = (n45 * n48);
    float n51 = (n50 + n49);
    vec4 n52 = (n47 * vec4(vec3(n51), 1.0));
    float n53 = (n52).x;
    float n54 = (n52).y;
    float n55 = (n52).z;
    float n26 = smoothstep(0.0, 0.300000, n25);
    float n27 = 2.0;
    float n28 = (n3 * n27);
    float n29 = 1.0;
    float n30 = (n28 - n29);
    float n31 = abs(n30);
    float n32 = smoothstep(0.700000, 1.0, n31);
    float n33 = (1.0 - n32);
    float n34 = (n26 * n33);
    float n35 = 0.950000;
    float n36 = (n34 * n35);
    vec4 n56 = vec4(n53, n54, n55, n36);
    out_color = n56;
}
