#version 450

// Fragmento del modo wireframe de una malla (MeshData.wireframe):
// color plano del objeto, sin iluminación. El vértice es el del PBR
// (pbr.vert): el pipeline gemelo solo cambia el rasterizador a
// POLYGON_MODE_LINE, así las aristas de los triángulos salen como
// líneas con el color de la malla. Las salidas del vértice no se
// consumen aquí a propósito.

layout(push_constant) uniform PushConstants {
    mat4 mvp;
    mat4 model;
    vec4 light_dir;
    vec4 light_color;
    vec4 material_params;
    vec4 object_color;
    vec4 camera_pos;
    vec4 lm_params;
} u_push;

layout(location = 0) out vec4 out_color;

void main() {
    out_color = vec4(u_push.object_color.rgb, 1.0);
}
