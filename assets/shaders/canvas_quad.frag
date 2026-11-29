#version 450
// Muestra la RT del canvas (set 4, el mismo layout que la textura
// del lightmap, como los portales). La RT guarda el color sRGB
// PREMULTIPLICADO del pintor (blend ONE / ONE_MINUS_SRC_ALPHA,
// igual que el pase Overlay), así que el quad compone con la
// misma mezcla: el color que sale de aquí debe seguir siendo
// premultiplicado.
//
// En el pase HDR el target es lineal: hay que des-premultiplicar,
// convertir sRGB a lineal con la EOTF exacta y volver a
// premultiplicar. En el pase legacy el target ya es sRGB y el
// color se emite tal cual (pc.linealizar == 0). Un píxel con
// alfa 0 es transparente: sale (0,0,0,0) y no aporta nada.
layout(set = 4, binding = 0) uniform sampler2D canvasTex;

layout(push_constant) uniform PC {
    mat4 mvp;
    uint linealizar;
} pc;

layout(location = 0) in vec2 v_uv;

layout(location = 0) out vec4 outColor;

float srgb_a_lineal(float c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}

void main() {
    vec4 tex = texture(canvasTex, v_uv);
    if (tex.a <= 0.0) {
        outColor = vec4(0.0);
        return;
    }
    vec3 rgb = tex.rgb / tex.a;
    if (pc.linealizar == 1u) {
        rgb = vec3(srgb_a_lineal(rgb.r), srgb_a_lineal(rgb.g), srgb_a_lineal(rgb.b));
    }
    outColor = vec4(rgb * tex.a, tex.a);
}
