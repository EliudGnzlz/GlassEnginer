#version 450
// Generado por el grafo de shaders «agua» de GlassEngine.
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
    vec4 n1 = vec4(0.025000, 0.120000, 0.590000, 1.0);
    vec4 n2 = vec4(0.070000, 0.290000, 0.750000, 1.0);
    vec2 n3 = v_uv;
    float n4 = 0.320000;
    vec2 n5 = (n3 * vec2(n4));
    float n6 = 0.300000;
    vec2 n7 = (n5 + vec2(n6));
    vec4 n8 = mix(n1, n2, vec4(n7, 0.0, 1.0));
    vec4 n20 = vec4(0.160000, 0.420000, 0.800000, 1.0);
    float n9 = 30.0;
    vec2 n10 = (n3 * vec2(n9));
    float n11 = u_globals.engine_time.x;
    float n12 = 1.100000;
    float n13 = (n11 * n12);
    vec2 n14 = (n10 + vec2(n13));
    vec2 n15 = sin(n14);
    vec2 n16 = abs(n15);
    float n17 = smoothstep(0.600000, 1.0, (n16).x);
    float n18 = 0.300000;
    float n19 = (n17 * n18);
    vec4 n21 = mix(n8, n20, vec4(vec3(n19), 1.0));
    vec4 n32 = vec4(0.130000, 0.360000, 0.720000, 1.0);
    float n22 = 46.0;
    vec2 n23 = (n3 * vec2(n22));
    float n24 = -1.500000;
    float n25 = (n11 * n24);
    vec2 n26 = (n23 + vec2(n25));
    vec2 n27 = sin(n26);
    vec2 n28 = abs(n27);
    float n29 = smoothstep(0.500000, 1.0, (n28).x);
    float n30 = 0.200000;
    float n31 = (n29 * n30);
    vec4 n33 = mix(n21, n32, vec4(vec3(n31), 1.0));
    vec4 n43 = vec4(0.140000, 0.380000, 0.700000, 1.0);
    float n34 = 58.0;
    vec2 n35 = (n3 * vec2(n34));
    float n36 = 0.250000;
    float n37 = (n11 * n36);
    vec2 n38 = (n35 + vec2(n37));
    vec2 n39 = sin(n38);
    vec2 n40 = abs(n39);
    float n41 = 0.085000;
    vec2 n42 = (n40 * vec2(n41));
    vec4 n44 = mix(n33, n43, vec4(n42, 0.0, 1.0));
    vec4 n48 = vec4(0.480000, 0.660000, 0.860000, 1.0);
    float n45 = pow(clamp(1.0 - max(dot(normalize(v_normal), normalize(u_push.camera_pos.xyz - v_world_pos)), 0.0), 0.0, 1.0), 5.0);
    float n46 = 0.140000;
    float n47 = (n45 * n46);
    vec4 n49 = mix(n44, n48, vec4(vec3(n47), 1.0));
    vec4 n106 = vec4(0.920000, 0.970000, 1.0, 1.0);
    float n87 = graph_interaction_distance_xz(v_world_pos);
    float n88 = smoothstep(-0.700000, -0.050000, n87);
    float n89 = smoothstep(0.100000, 0.550000, n87);
    float n90 = (1.0 - n89);
    float n91 = (n88 * n90);
    float n92 = 22.0;
    float n93 = (n87 * n92);
    float n95 = -3.0;
    float n96 = (n11 * n95);
    float n97 = (n93 + n96);
    float n98 = sin(n97);
    float n99 = 0.250000;
    float n100 = (n98 * n99);
    float n101 = 0.750000;
    float n102 = (n100 + n101);
    float n103 = (n91 * n102);
    float n104 = 0.850000;
    float n105 = (n103 * n104);
    vec4 n107 = mix(n49, n106, vec4(vec3(n105), 1.0));
    out_color = n107;
}
