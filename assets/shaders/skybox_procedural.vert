#version 450
// Skybox procedural (capacidad general, estilo Unity Skybox/Procedural):
// triángulo de pantalla completa sin buffers; el fragmento reconstruye
// el rayo de vista por píxel desde la base de la cámara (push constants)
// y evalúa la dispersión atmosférica. Profundidad al fondo (z = 1): el
// pipeline prueba LESS_OR_EQUAL sin escribir, así las mallas dibujadas
// después tapan el cielo y el cielo solo queda donde no hay geometría.
layout(location = 0) out vec2 v_ndc;

void main() {
    v_ndc = vec2((gl_VertexIndex << 1) & 2, gl_VertexIndex & 2) * 2.0 - 1.0;
    gl_Position = vec4(v_ndc, 1.0, 1.0);
}
