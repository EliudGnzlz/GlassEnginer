#version 450
// Pasada final única (uber) del post-procesado: sube el bloom de 1/4 con
// un B-spline cúbico (4 taps bilineales), lo compone con la escena HDR
// (suma en lineal, ANTES de mapear), aplica el tonemapper de escena (ACES de Narkowicz por
// defecto, Neutral Hable o None) con la exposición (1,5 heredada),
// saturación/contraste antes del mapeo, una viñeta suave DESPUÉS y, si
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
    vec4 params2; // x = tonemapper (0 None, 1 Neutral, 2 ACES), y = saturación, z = contraste, w = reservado
    vec4 params3; // rgb = color de viñeta, w = reservado
} u_post;

vec3 aces_narkowicz(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

// Curva Hable (Uncharted2), la del tonemapper Neutral de Unity
// PPSv2: sesgo de exposición 2 y escala por el blanco 11,2, como
// en el Uber shader de PPSv2 (aproximación declarada: sin la
// conversión de salida de PPS, la gamma sigue siendo la de
// presentación, igual que en la ruta ACES).
vec3 hable(vec3 x) {
    const float A = 0.15;
    const float B = 0.50;
    const float C = 0.10;
    const float D = 0.20;
    const float E = 0.02;
    const float F = 0.30;
    return ((x * (A * x + C * B) + D * E) / (x * (A * x + B) + D * F)) - E / F;
}

vec3 tonemap_neutral(vec3 x) {
    vec3 curr = hable(2.0 * x);
    vec3 white = hable(vec3(11.2));
    return clamp(curr / white, 0.0, 1.0);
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
    vec3 graded = combined * u_post.params1.z;
    // Color grading (PPSv2) ANTES del tonemapper: contraste sobre el
    // gris medio lineal (0,18) y saturación sobre la luminancia
    // Rec.709; factor (100 + valor) / 100 como Unity. Con 0 no se
    // toca el color (identidad exacta, look heredado).
    float contrast = u_post.params2.z;
    if (contrast != 0.0) {
        float k = max((100.0 + contrast) / 100.0, 0.0);
        graded = max((graded - 0.18) * k + 0.18, 0.0);
    }
    float saturation = u_post.params2.y;
    if (saturation != 0.0) {
        float luma = dot(graded, vec3(0.2126, 0.7152, 0.0722));
        float k = max((100.0 + saturation) / 100.0, 0.0);
        graded = max(mix(vec3(luma), graded, k), 0.0);
    }
    // Tonemapper PPSv2: 0 None (clamp), 1 Neutral (Hable), 2 ACES.
    float tonemapper = u_post.params2.x;
    vec3 ldr;
    if (tonemapper < 0.5) {
        ldr = clamp(graded, 0.0, 1.0);
    } else if (tonemapper < 1.5) {
        ldr = tonemap_neutral(graded);
    } else {
        ldr = aces_narkowicz(graded);
    }
    // Viñeta: mezcla hacia el color de viñeta en las esquinas tras
    // el mapeo (espacio LDR); con negro es el oscurecido de siempre.
    float vignette = u_post.params0.w;
    if (vignette > 0.0) {
        vec2 centered = v_uv * 2.0 - 1.0;
        float dist = length(centered);
        ldr = mix(ldr, u_post.params3.rgb, smoothstep(0.6, 1.45, dist) * vignette);
    }
    // Grano: monocromo, media cero, multiplicativo (no levanta negros).
    float grain = u_post.params1.w;
    if (grain > 0.0) {
        float n = grain_noise(gl_FragCoord.xy, u_post.params1.x);
        ldr = clamp(ldr * (1.0 + n * grain * 0.25), 0.0, 1.0);
    }
    out_color = vec4(ldr, 1.0);
}
