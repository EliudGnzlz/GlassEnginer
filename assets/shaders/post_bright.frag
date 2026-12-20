#version 450
// post_bright.frag — R7.1: bright + bajada 1/1 -> 1/4 con prefiltro antialias.
// Cada tap bilineal cae en el centro de un bloque 2x2 (= texel de la malla 1/2 vieja);
// bright() se aplica por tap, igual que en la cadena vieja.
// Prefiltro por eje sobre la malla 1/2: offsets ±0,5/±1,5/±2,5 h (= ±1/±3/±5 px),
// gaussiana truncada s = 1,4632 h, varianza 1,708205 h².

layout(set = 0, binding = 0) uniform sampler2D uScene; // HDR 1/1, lineal, clamp-to-edge

layout(push_constant) uniform PostPush {
    vec4 params0; // threshold, knee, intensity, vignette
    vec4 params1; // grain_seed, 0, exposure, grain
    vec4 params2; // tonemapper, saturation, contrast, 0 (solo final)
    vec4 params3; // vignette_color.rgb, 0 (solo final)
} u_post;

layout(location = 0) out vec4 outColor;

const float W[3] = float[3](0.266935, 0.167322, 0.065743); // |offset| = 1, 3, 5 px
const float O[3] = float[3](1.0, 3.0, 5.0);

vec3 bright(vec3 hdr) {
    float threshold = u_post.params0.x;
    float knee = u_post.params0.y;
    float luma = dot(hdr, vec3(0.2126, 0.7152, 0.0722));
    float soft = clamp(luma - threshold + knee, 0.0, 2.0 * knee);
    soft = (soft * soft) / (4.0 * knee + 0.0001);
    float contribution = max(soft, luma - threshold);
    return hdr * (contribution / max(luma, 0.0001));
}


void main() {
    vec2 size   = vec2(textureSize(uScene, 0));
    vec2 hiMax  = 2.0 * floor(size * 0.5) - 1.0; // último centro válido de la malla 1/2
    vec2 center = gl_FragCoord.xy * 4.0;          // centro del texel 1/4 en px 1/1

    vec3 acc = vec3(0.0);
    for (int j = 0; j < 6; ++j) {
        int   ky = (j < 3) ? (2 - j) : (j - 3);
        float oy = (j < 3) ? -O[ky] : O[ky];
        float wy = W[ky];
        // Replica el borde de la malla 1/2 (equivale al clamp-to-edge del objetivo 1/2 viejo).
        float py = clamp(center.y + oy, 1.0, hiMax.y);
        for (int i = 0; i < 6; ++i) {
            int   kx = (i < 3) ? (2 - i) : (i - 3);
            float ox = (i < 3) ? -O[kx] : O[kx];
            float px = clamp(center.x + ox, 1.0, hiMax.x);
            vec3 c = texture(uScene, vec2(px, py) / size).rgb;
            acc += (W[kx] * wy) * bright(c);
        }
    }
    outColor = vec4(acc, 1.0);
}
