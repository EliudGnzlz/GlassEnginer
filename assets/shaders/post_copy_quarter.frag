#version 450
// post_copy_quarter.frag — R7.1: identidad (presupuesto 0 h²).
// Un filtro discreto tras la bajada no reduce alias ni imaging: escala por igual
// banda base y componente plegada. Toda la varianza va al prefiltro y al B-spline.

layout(set = 0, binding = 0) uniform sampler2D uBright; // objetivo 1/4

layout(location = 0) out vec4 outColor;

void main() {
    outColor = texelFetch(uBright, ivec2(gl_FragCoord.xy), 0);
}
