#version 450
// Quad de un canvas en modo ScreenSpaceCamera / WorldSpace: la
// textura es la RT del canvas (colores sRGB premultiplicados) y el
// quad la compone DENTRO del pase 3D, con test de profundidad
// contra la escena (la RT no puede testear: su depth no tiene la
// escena). El push lleva la MVP del quad y el flag de linealización
// (1 = pase HDR: el color sRGB se convierte a lineal; 0 = pase
// legacy: el color se emite tal cual, el target ya es sRGB).
// El UV es el del quad: (0,0) es la esquina superior izquierda
// del canvas (el pintor escribe la RT con la Y hacia abajo).
layout(location = 0) in vec3 inPos;
layout(location = 2) in vec2 inUv;

layout(push_constant) uniform PC {
    mat4 mvp;
    uint linealizar;
} pc;

layout(location = 0) out vec2 v_uv;

void main() {
    gl_Position = pc.mvp * vec4(inPos, 1.0);
    v_uv = inUv;
}
