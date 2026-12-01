#version 450
// Pasada final única (uber) del post-procesado: sube el bloom de 1/4 con
// un B-spline cúbico (4 taps bilineales), lo compone con la escena HDR
// (suma en lineal, ANTES de mapear), aplica el ACES de Narkowicz con la
// exposición (1,5 por defecto), una viñeta suave DESPUÉS del mapeo y, si
// está activo, grano monocromo. Escribe en el objetivo LDR
// (R8G8B8A8_UNORM) de siempre: la UI 2D, egui y el blit del standalone
// consumen ese objetivo sin saber que el post existe. La gamma sigue
// siendo única: la de presentación.
layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 out_color;

layout(set = 0, binding = 0) uniform sampler2D scene_tex;
layout(set = 0, binding = 1) uniform sampler2D bloom_tex;

layout(push_constant) uniform PostPush {
    vec4 params0; // x = umbral, y = rodilla, z = intensidad bloom, w = intensidad viñeta
    vec4 params1; // x = semilla de grano, y = reservado, z = exposición, w = grano
} u_post;

vec3 aces_narkowicz(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

// Subida B-spline cúbica: 16 téxeles ponderados con 4 muestras
// bilineales (dos por eje, cada una combina dos téxeles vecinos).
vec3 bloom_bspline(vec2 uv) {
    vec2 size = vec2(textureSize(bloom_tex, 0));
    vec2 p = uv * size - 0.5;
    vec2 i = floor(p);
    vec2 f = p - i;
    vec2 f2 = f * f;
    vec2 f3 = f2 * f;
    vec2 omf = 1.0 - f;
    vec2 w0 = omf * omf * omf / 6.0;
    vec2 w1 = (3.0 * f3 - 6.0 * f2 + 4.0) / 6.0;
    vec2 w3 = f3 / 6.0;
    vec2 w2 = 1.0 - w0 - w1 - w3;
    vec2 g0 = w0 + w1;
    vec2 g1 = w2 + w3;
    vec2 t0 = (i - 0.5 + w1 / g0) / size;
    vec2 t1 = (i + 1.5 + w3 / g1) / size;
    vec3 row0 = g0.x * texture(bloom_tex, vec2(t0.x, t0.y)).rgb
              + g1.x * texture(bloom_tex, vec2(t1.x, t0.y)).rgb;
    vec3 row1 = g0.x * texture(bloom_tex, vec2(t0.x, t1.y)).rgb
              + g1.x * texture(bloom_tex, vec2(t1.x, t1.y)).rgb;
    return g0.y * row0 + g1.y * row1;
}

// Ruido uniforme en [-0,5, 0,5) por píxel y semilla (hash de Wang).
float grain_noise(vec2 frag, float seed) {
    uvec2 p = uvec2(frag);
    uint h = p.x * 1973u + p.y * 9277u + uint(seed) * 26699u;
    h = (h ^ 61u) ^ (h >> 16u);
    h *= 9u;
    h ^= h >> 4u;
    h *= 0x27d4eb2du;
    h ^= h >> 15u;
    return float(h) * (1.0 / 4294967296.0) - 0.5;
}

void main() {
    vec3 scene = texture(scene_tex, v_uv).rgb;
    vec3 bloom = bloom_bspline(v_uv);
    vec3 combined = scene + bloom * u_post.params0.z;
    vec3 ldr = aces_narkowicz(combined * u_post.params1.z);
    // Viñeta: oscurece hacia las esquinas tras el mapeo (espacio LDR).
    float vignette = u_post.params0.w;
    if (vignette > 0.0) {
        vec2 centered = v_uv * 2.0 - 1.0;
        float dist = length(centered);
        ldr *= 1.0 - smoothstep(0.6, 1.45, dist) * vignette;
    }
    // Grano: monocromo, media cero, multiplicativo (no levanta negros).
    float grain = u_post.params1.w;
    if (grain > 0.0) {
        float n = grain_noise(gl_FragCoord.xy, u_post.params1.x);
        ldr = clamp(ldr * (1.0 + n * grain * 0.25), 0.0, 1.0);
    }
    out_color = vec4(ldr, 1.0);
}
