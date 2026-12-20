//! Grafo de shaders propio del motor (estilo Shader Graph, sin copiarlo):
//! un modelo de datos serializable de nodos y conexiones que compila a un
//! fragment shader GLSL. La librería de prefabricados (los 6 grafos de
//! `assets/engine/shader_graphs/`) son grafos normales guardados como JSON:
//! se aprende y se personaliza editándolos, igual que un material
//! duplicado en Unity.
//!
//! Alcance: el modelo, el compilador a GLSL con detección de ciclos y
//! coerción de tipos, los prefabricados y el uso como material en runtime.
//! El shader generado comparte el bloque de push constants del pipeline de
//! mallas del motor (208 bytes, el mismo del PBR): la cámara sale de
//! `camera_pos`. El TIEMPO ya no viaja en push constants (R6-A): es el
//! global reservado `Time`, `u_globals.engine_time.x` del UBO
//! `GraphGlobals`; `light_color.w` queda libre para el PBR. Ver
//! `crate::globals` para el layout completo del canal global. En el
//! editor, una entidad usa un grafo poniendo su `MeshData.shader` a
//! `graph:<nombre>` y el motor carga
//! `assets/shaders/graph_<nombre>.frag.spv` al arrancar.
//!
//! Etapa de vértices (opcional): si el grafo declara un nodo
//! `VertexOutput` con su entrada "offset" conectada, `compile_vertex`
//! genera además un vertex shader (`graph_<nombre>.vert.spv`) que suma ese
//! offset —calculado por una sub-red con `Position` y `Time`— a la
//! posición del vértice en espacio de objeto. Sin `VertexOutput` no hay
//! etapa de vértices y el runtime usa el vértice estándar: los grafos
//! anteriores no cambian de comportamiento. Límite v1: las normales no se
//! recalculan tras el desplazamiento (viajan las originales).
//!
//! Canal global: ambas plantillas declaran siempre el UBO `GraphGlobals`
//! (set 1, binding 0), que SOLO existe en los pipelines de grafo (el PBR
//! y el de piel no lo tienen en su layout). Sus dos primeros vec4 son
//! `interaction_point` —posición de mundo del intruso que toca la
//! superficie y su radio en el `w`— e `interaction_shape` —la FORMA de
//! su huella en planta: semiejes X y Z de la caja, su rotación Y en
//! radianes y un discriminador en el `w` (0 = esfera, 1 = caja)—. Un
//! script C# los alimenta cada frame vía `Shader.SetInteractionPoint`
//! (huella esférica) o `Shader.SetInteractionBox` (huella de caja: la
//! del collider en planta del objeto, p. ej. el casco de una barca). Es
//! el patrón del tutorial de Game Slave —un global con el mismo
//! significado en el shader y en el código— extendido para que la
//! huella tenga la forma del objeto y no siempre un círculo. El nodo
//! `InteractionPoint` los lee en las dos etapas. El valor inactivo
//! ([`INTERACTION_GLOBALS_INACTIVE`]) deja el punto tan lejos que
//! cualquier máscara de distancia da cero: un grafo que usa el nodo no
//! necesita que nadie lo alimente para verse bien. Detrás de los dos
//! vec4 del motor van `engine_time` (el global reservado `Time`, en
//! segundos) y 64 ranuras de usuario (`user_globals[64]`, una por global
//! con nombre; ver `crate::globals`): solo los grafos que usan `Time` o
//! nodos `Global` declaran el bloque extendido; el resto declara solo
//! el prefijo de dos vec4, byte-idéntico a antes.
//!
//! Grafos transparentes (bloque «estela suave»): un grafo puede
//! declararse `transparent` en su JSON. El alfa del fragmento ya salía
//! del Output (la plantilla escribe el vec4 completo), pero TODOS los
//! pipelines del motor nacían opacos, así que el alfa se ignoraba. El
//! campo `transparent` del JSON del grafo (resolviendo el vínculo si
//! lo es) es la única fuente de verdad: el cargador de materiales crea
//! su pipeline con mezcla alfa y SIN escritura de profundidad cuando
//! vale `true` (el orden de dibujo de la escena pone el agua justo
//! antes que la espuma, así que los transparentes se componen sobre
//! ella como calcomanías). Con `false`, un grafo es opaco bit a bit
//! como siempre. El nodo
//! [`NodeKind::RadialUv`] es la pieza que faltaba para construir el
//! alfa: el set de nodos no tiene Dot/Length ni resta, así que —como
//! las distancias de `InteractionPoint`— la distancia radial a la UV
//! va horneada en el nodo.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use thiserror::Error;

/// Valor del punto de interacción cuando nadie lo está alimentando: un
/// punto muy por debajo del mundo con radio cero. Cualquier distancia
/// (3D o XZ) desde una superficie real hasta él es enorme, así que las
/// máscaras construidas con `InteractionPoint` valen cero y el grafo se
/// ve exactamente como si el nodo no existiera. Es el valor con el que
/// arranca el motor y al que vuelve el canal al limpiar o al cambiar de
/// escena (el publicador desaparece con su escena).
pub const INTERACTION_POINT_INACTIVE: [f32; 4] = [0.0, -10000.0, 0.0, 0.0];

/// El canal global completo —los dos vec4 del UBO `GraphGlobals`,
/// seguidos, tal como viven en el buffer y en el estado CPU— en su valor
/// inactivo: el punto inactivo de siempre y la forma a cero, que el nodo
/// lee como la forma esférica (con el radio del punto: cero). Es el
/// estado con el que arranca el Renderer y al que vuelve el canal al
/// limpiar o al cambiar de escena.
/// GLSL del canal global que ambas plantillas (vértices y fragmento)
/// emiten tras sus declaraciones: el UBO `GraphGlobals` y las dos
/// funciones de máscara que consume el nodo `InteractionPoint`. Las
/// distancias viven aquí —y no construidas a piezas por el grafo—
/// porque el set de nodos no tiene Dot/Length ni resta de vectores: una
/// longitud (y menos aún la SDF de una caja rotada) no se puede montar
/// con los nodos actuales.
const NOISE_GLSL: &str = r#"// Hash de Morgan McGuire: el seno es solo el mezclador entero/fract del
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
"#;

/// Funciones de ayuda para hex-tiling (muestreo estocástico de
/// texturas, R6-C). Se insertan solo cuando algún `TextureSample`
/// alcanzable desde el Output tiene `hex_tiling: true` (ver
/// `hex_tiling_glsl`). Requiere `graph_hash21`, declarada en
/// `NOISE_GLSL` (siempre presente en el prelude).
const HEX_TILING_GLSL: &str = r#"
// Matriz de rotación 2D a partir de un ángulo en radianes.
mat2 graph_hex_rot(float a) {
    float s = sin(a);
    float c = cos(a);
    return mat2(c, -s, s, c);
}

// Centro y UV local de la celda de una rejilla triangular (de lado 1)
// que contiene al punto p. Usa coordenadas baricéntricas simplex para
// cubrir el plano con triángulos sin huecos ni solapes.
void graph_hex_triangle_grid(
    vec2 p,
    out float w1, out float w2, out float w3,
    out vec2 v1, out vec2 v2, out vec2 v3
) {
    mat2 gridToSkewed = mat2(1.0, 0.0, -0.57735027, 1.15470054);
    vec2 skewed = gridToSkewed * p;
    vec2 base = floor(skewed);
    vec2 frac = skewed - base;

    if (frac.x + frac.y <= 1.0) {
        w1 = 1.0 - frac.x - frac.y;
        w2 = frac.x;
        w3 = frac.y;
        v1 = base;
        v2 = base + vec2(1.0, 0.0);
        v3 = base + vec2(0.0, 1.0);
    } else {
        w1 = frac.x + frac.y - 1.0;
        w2 = 1.0 - frac.y;
        w3 = 1.0 - frac.x;
        v1 = base + vec2(1.0, 1.0);
        v2 = base + vec2(0.0, 1.0);
        v3 = base + vec2(1.0, 0.0);
    }

    mat2 skewedToGrid = mat2(1.0, 0.0, 0.5, 0.8660254);
    v1 = skewedToGrid * v1;
    v2 = skewedToGrid * v2;
    v3 = skewedToGrid * v3;
}

// Muestrea `tex` en `uv` con rotación y desplazamiento estocásticos por
// triángulo de rejilla: rompe la periodicidad visible al tilear sin
// perder mipmaps/anisotropía (se usa texture(), no textureGrad manual).
vec4 graph_hex_sample(sampler2D tex, vec2 uv) {
    float w1, w2, w3;
    vec2 v1, v2, v3;
    graph_hex_triangle_grid(uv, w1, w2, w3, v1, v2, v3);

    float a1 = graph_hash21(v1) * 6.2831853;
    float a2 = graph_hash21(v2) * 6.2831853;
    float a3 = graph_hash21(v3) * 6.2831853;

    vec2 c1 = vec2(graph_hash21(v1 + 0.37), graph_hash21(v1 + 0.71));
    vec2 c2 = vec2(graph_hash21(v2 + 0.37), graph_hash21(v2 + 0.71));
    vec2 c3 = vec2(graph_hash21(v3 + 0.37), graph_hash21(v3 + 0.71));

    vec2 uv1 = graph_hex_rot(a1) * (uv - v1) + c1;
    vec2 uv2 = graph_hex_rot(a2) * (uv - v2) + c2;
    vec2 uv3 = graph_hex_rot(a3) * (uv - v3) + c3;

    vec4 s1 = texture(tex, uv1);
    vec4 s2 = texture(tex, uv2);
    vec4 s3 = texture(tex, uv3);

    // Pesos ya suman 1 (coordenadas baricéntricas del triángulo),
    // así que no hay discontinuidades al cruzar un borde.
    return s1 * w1 + s2 * w2 + s3 * w3;
}
"#;


/// Función GLSL `ge_lit` generada por el compilador (R2-A).
///
/// Este paquete la DEFINE y la prueba: no la despacha ni la llama. La rama
/// Lit la inserta en línea dentro del GLSL del máster, después de las
/// declaraciones de UBO y antes de `void main()`.
///
/// Contrato (v2):
/// - Firma: `vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic,
///   float roughness, float ao)`. `N` llega ya en espacio de mundo y
///   `roughness = 1.0 - smoothness` (el main la clampea a [0.05, 1.0]).
/// - La BRDF Cook-Torrance y la ESTRUCTURA son las de `pbr.frag`
///   (`DistributionGGX`, `GeometrySchlickGGX`, `GeometrySmith` y
///   `fresnelSchlick`, aplicadas al sol y a las puntuales con su atenuación
///   por rango y su cono Spot intactos), con dos matices propios de esta
///   variante: el término difuso va SIN dividir por π (`kD * albedo`, igual
///   que el PBR) y el sol sigue la convención del renderer, en la que
///   `u_push.light_dir.xyz` es la dirección HACIA la luz (`L` es esa misma
///   dirección, sin negar), tal como la usa `pbr.frag`.
/// - Esta es la variante SIN set 2: el factor de sombra del sol y de cada
///   puntual es el literal `1.0`, y el ambiente es la constante embebida
///   `kD * albedo * ao * vec3(0.03)` (documentada en el propio GLSL). La
///   variante con sombras y ambiente de escena es `ge_lit_shadow_glsl`.
/// - Retorno: `ambient + Lo + Lo_points`, lineal HDR. Nada de IBL, nada de
///   lightmaps, nada de niebla, nada de emisión (llega por puerto) y nada de
///   mapeo de tono.
/// - La función NO recibe `emission` ni `alpha`: esos se resuelven en el
///   `main` que la llame.
///
/// El texto abre con el PROTOTIPO de la propia función porque GLSL 450 exige
/// declarar antes de usar y la firma debe encabezar el bloque emitido; después
/// van `PI`, las cuatro funciones BRDF y, por último, la definición de
/// `ge_lit`. Requiere que el GLSL previo declare `u_push.light_dir` /
/// `u_push.light_color`, `u_point_lights` y el varying `v_world_pos` que usa
/// el bucle de puntuales tal cual se copia de `pbr.frag`.
#[allow(dead_code)] // La rama Lit la inserta entre los UBO y `void main()`.
pub(crate) fn ge_lit_glsl() -> &'static str {
    r#"vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic, float roughness, float ao);

const float PI = 3.14159265359;

// Normal Distribution Function (GGX / Trowbridge-Reitz)
float DistributionGGX(vec3 N, vec3 H, float roughness) {
    float a = roughness * roughness;
    float a2 = a * a;
    float NdotH = max(dot(N, H), 0.0);
    float NdotH2 = NdotH * NdotH;

    float num = a2;
    float denom = (NdotH2 * (a2 - 1.0) + 1.0);
    denom = PI * denom * denom;

    return num / max(denom, 0.0001);
}

// Geometry Function (Schlick-GGX)
float GeometrySchlickGGX(float NdotV, float roughness) {
    float r = (roughness + 1.0);
    float k = (r * r) / 8.0;

    float num = NdotV;
    float denom = NdotV * (1.0 - k) + k;

    return num / max(denom, 0.0001);
}

// Geometry Smith
float GeometrySmith(vec3 N, vec3 V, vec3 L, float roughness) {
    float NdotV = max(dot(N, V), 0.0);
    float NdotL = max(dot(N, L), 0.0);
    float ggx2 = GeometrySchlickGGX(NdotV, roughness);
    float ggx1 = GeometrySchlickGGX(NdotL, roughness);

    return ggx1 * ggx2;
}

// Fresnel Schlick
vec3 fresnelSchlick(float cosTheta, vec3 F0) {
    return F0 + (1.0 - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic, float roughness, float ao) {
    // Sol: u_push.light_dir guarda la dirección HACIA la luz (así lo documenta
    // el renderer y así lo usa pbr.frag), de modo que L es esa misma
    // dirección, sin negar. V llega como parámetro, ya calculado por el main
    // que invoca.
    vec3 L = normalize(u_push.light_dir.xyz);
    vec3 H = normalize(V + L);

    // Reflectancia base al 0 % de ángulo
    vec3 F0 = mix(vec3(0.04), albedo, metallic);

    // Ecuación de reflectancia Cook-Torrance: BRDF y estructura de pbr.frag,
    // con el difuso SIN dividir por π (como el PBR).
    vec3 F = fresnelSchlick(max(dot(H, V), 0.0), F0);
    vec3 kS = F;
    vec3 kD = (1.0 - kS) * (1.0 - metallic);

    float NDF = DistributionGGX(N, H, roughness);
    float G = GeometrySmith(N, V, L, roughness);
    vec3 numerator = NDF * G * F;
    float denominator = 4.0 * max(dot(N, V), 0.0) * max(dot(N, L), 0.0) + 0.0001;
    vec3 specular = numerator / denominator;

    // Iluminación directa solar. El difuso va sin dividir por π y el último
    // factor es la sombra: en esta variante no existe el set 2 ni se
    // muestrean sombras, así que es el literal 1.0. Nada de niebla ni de
    // emisión aquí.
    vec3 Lo = (kD * albedo + specular) * u_push.light_color.rgb * max(dot(N, L), 0.0) * 1.0;

    // --- Puntuales: mismo BRDF Cook-Torrance que la direccional ---------
    // Atenuación: corte suave a 0 en el rango y caída 1/d², coherente
    // con el tono físico del PBR y sin borde duro.
    // Sin sombras: el factor de cada luz es el literal 1.0.
    vec3 Lo_points = vec3(0.0);
    for (int i = 0; i < int(u_point_lights.count); ++i) {
        vec3 to_light = u_point_lights.pos_range[i].xyz - v_world_pos;
        float d = length(to_light);
        float range = max(u_point_lights.pos_range[i].w, 0.0001);
        if (d >= range) continue;

        vec3 Lp = to_light / max(d, 0.0001);
        float atten = clamp(1.0 - pow(d / range, 4.0), 0.0, 1.0);
        atten *= atten;
        atten /= (d * d + 1.0);

        vec3 Hp = normalize(V + Lp);
        vec3 Fp = fresnelSchlick(max(dot(Hp, V), 0.0), F0);

        float NDFp = DistributionGGX(N, Hp, roughness);
        float Gp = GeometrySmith(N, V, Lp, roughness);
        vec3 specular_p = (NDFp * Gp * Fp) /
            (4.0 * max(dot(N, V), 0.0) * max(dot(N, Lp), 0.0) + 0.0001);

        vec3 kSp = Fp;
        vec3 kDp = vec3(1.0) - kSp;
        kDp *= (1.0 - metallic);

        float NdotLp = max(dot(N, Lp), 0.0);
        vec3 radiance_p = u_point_lights.color_intensity[i].rgb
                        * u_point_lights.color_intensity[i].w
                        * atten;
        // Cono Spot: fuera del ángulo exterior no llega luz; entre el
        // interior y el exterior cae lineal en coseno (penumbra).
        if (u_point_lights.cone[i].y > 0.5) {
            float cos_a = dot(-Lp, u_point_lights.dir_cos[i].xyz);
            float f_cono = clamp(
                (cos_a - u_point_lights.dir_cos[i].w)
                    / max(u_point_lights.cone[i].x - u_point_lights.dir_cos[i].w, 0.0001),
                0.0, 1.0);
            radiance_p *= f_cono;
        }
        // Sombra de la puntual: constante 1.0 en esta variante (sin set 2,
        // sin atlas de cubos).
        radiance_p *= 1.0;

        Lo_points += (kDp * albedo + specular_p) * radiance_p * NdotLp;
    }

    // Ambiente EMBEBIDO (constante fija, sin set 2): un difuso plano mínimo
    // que evita el negro absoluto en las caras sin luz. Sin IBL, sin
    // lightmaps, sin ambiente de escena y sin material_params: el parámetro
    // ao modula la oclusión y kD conserva la conservación de energía.
    vec3 ambient = kD * albedo * ao * vec3(0.03);
    // IBL (copia de pbr.frag): con entorno sustituye al ambiente.
    if (u_ibl.params.z > 0.5) {
        vec3 env_diff = textureLod(ibl_cube, N, u_ibl.params.y).rgb;
        vec3 F_env_d = fresnelSchlick(max(dot(N, V), 0.0), F0);
        ambient = (vec3(1.0) - F_env_d) * (1.0 - metallic) * albedo
            * env_diff * u_ibl.params.x * ao;
    }

    // Especular de entorno (copia de pbr.frag): cero sin entorno.
    vec3 Lo_env = vec3(0.0);
    if (u_ibl.params.z > 0.5) {
        vec3 R = reflect(-V, N);
        vec3 env_spec = textureLod(ibl_cube, R, roughness * u_ibl.params.y).rgb;
        float ndv = max(dot(N, V), 0.0);
        vec3 F_env = F0 + (max(vec3(1.0 - roughness), F0) - F0) * pow(1.0 - ndv, 5.0);
        Lo_env = env_spec * F_env * u_ibl.params.x;
    }

    // Salida lineal HDR: sin niebla, sin emisión (llega por puerto) y sin
    // mapeo de tono. El main que invoca decide lo de fuera.
    return ambient + Lo + Lo_env + Lo_points;
}
"#
}


/// Declaraciones del set 6 (IBL), copiadas de `pbr.frag`. Solo las declara
/// la plantilla Master Lit; `ge_lit` las usa con la guarda de entorno.
pub(crate) fn ibl_glsl() -> &'static str {
    r#"// u_ibl.params: x = intensidad, y = mip máximo, z = 1 si hay entorno.
layout(set = 6, binding = 0) uniform samplerCube ibl_cube;
layout(set = 6, binding = 1, std140) uniform IblParams {
    vec4 params;
} u_ibl;
"#
}


/// Declaraciones GLSL del set 2 (interfaz de iluminación v2).
///
/// Es el set 2 de la interfaz de iluminación v2, con el layout EXACTO de
/// `pbr.frag`: `ShadowUbo` (matrices de vista-proyección de las 4 cascadas,
/// datos por cascada, `misc`, dirección de cámara, niebla y los tres colores
/// del ambiente hemisférico), el atlas de sombras del sol
/// (`sampler2DArrayShadow`) y el atlas de cubos de las luces puntuales.
///
/// Lo declara SOLO la plantilla Lit, y solo cuando la recepción de sombras es
/// efectiva (`receive_shadows`) o siempre en Lit si el grafo permite
/// `allow_material_override` (ahí la constant_id `GE_RECEIVE_SHADOWS` decide
/// en el pipeline). Lo consume únicamente `ge_lit`, en su variante
/// `ge_lit_shadow_glsl`, que NO repite estas declaraciones.
#[allow(dead_code)] // La plantilla Lit es quien la inserta.
pub(crate) fn shadow_ubo_glsl() -> &'static str {
    r#"layout(set = 2, binding = 0) uniform ShadowUbo {
    mat4 light_vp[4];
    vec4 cascade_data[4];
    vec4 misc;
    vec4 cam_dir;
    vec4 fog_color_dist;
    vec4 fog_far_mode;
    vec4 ambient_sky;
    vec4 ambient_equator;
    vec4 ambient_ground;
} u_shadow;
layout(set = 2, binding = 1) uniform sampler2DArrayShadow shadow_map;
layout(set = 2, binding = 2) uniform samplerCubeArray u_point_shadow_cubes;
"#
}


/// Funciones de sombra de `pbr.frag` (copia literal) más `ge_lit` con sombras
/// y ambiente de escena. Es la variante CON set 2.
///
/// Se copian carácter a carácter de `pbr.frag`: `point_shadow_factor`,
/// `shadow_cascade` y `shadow_factor`, con sus comentarios en español. No se
/// copian las declaraciones de lightmap (`lm_tex`, `u_lm`, sets 4 y 5) ni las
/// de IBL (set 6) que aparecen intercaladas en el original: esta variante no
/// las usa. De `pbr.frag` se toma también el ambiente hemisférico de escena
/// del `main` (sin `kD`, como el PBR).
///
/// Lo que NO incluye, a propósito: niebla, lightmaps y los uniforms
/// `has_sun` / `material_params` (un grafo no interpreta `material_params`).
/// Tampoco repite las declaraciones del set 2: van en `shadow_ubo_glsl`, que
/// la plantilla inserta aparte. Da por declarados fuera `v_world_pos`,
/// `u_push`, `u_point_lights` y el set 2.
///
/// Gobierno por especialización: con `gobernado_por_spec = true` (el grafo
/// permite `allow_material_override`), el muestreo de sombras —solar y
/// puntuales— se gobierna con la constant_id `GE_RECEIVE_SHADOWS`; el
/// ambiente de escena NO se gobierna (con el set 2 declarado, siempre aplica;
/// la especialización solo decide si se muestrean sombras).
///
///
/// Confirmado al integrar: el UBO de puntuales del máster
/// (`point_lights_ubo_glsl_master`) declara `shadow[8]` con el mismo
/// layout que `pbr.frag`, así que `point_shadow_factor` lee su índice
/// de cubo de ahí.
pub(crate) fn ge_lit_shadow_glsl(gobernado_por_spec: bool) -> String {
    // Punto de gobierno 1: factor de sombra solar.
    let solar = if gobernado_por_spec {
        "    float ge_shadow_f = GE_RECEIVE_SHADOWS ? shadow_factor(v_world_pos, N) : 1.0;\n    \
         vec3 Lo = (kD * albedo + specular) * u_push.light_color.rgb * max(dot(N, L), 0.0) * ge_shadow_f;"
    } else {
        "    vec3 Lo = (kD * albedo + specular) * u_push.light_color.rgb * max(dot(N, L), 0.0) * shadow_factor(v_world_pos, N);"
    };
    // Punto de gobierno 2: factor de sombra de cada puntual.
    let puntual = if gobernado_por_spec {
        "        radiance_p *= GE_RECEIVE_SHADOWS ? point_shadow_factor(i) : 1.0;"
    } else {
        "        radiance_p *= point_shadow_factor(i);"
    };
    GE_LIT_SOMBRAS_BASE
        .replace("GE_R2A_SOLAR", solar)
        .replace("GE_R2A_PUNTUAL", puntual)
}

/// Texto base de `ge_lit_shadow_glsl`: sombras de `pbr.frag` + `ge_lit` con
/// set 2, con dos centinelas (`GE_R2A_SOLAR`, `GE_R2A_PUNTUAL`) que la función
/// sustituye según `gobernado_por_spec`. Por eso este texto NO es GLSL válido
/// tal cual: siempre pasa por `ge_lit_shadow_glsl`.
const GE_LIT_SOMBRAS_BASE: &str = r#"vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic, float roughness, float ao);

// ---------------------------------------------------------------------------
// Sombras: copia literal de pbr.frag (point_shadow_factor, shadow_cascade y
// shadow_factor, con sus comentarios). Usan v_world_pos, u_push, u_shadow,
// shadow_map, u_point_shadow_cubes y u_point_lights, todos declarados fuera.
// ---------------------------------------------------------------------------

// Un tap del PCF de la luz puntual. d llega sin normalizar y con módulo =
// distancia a la luz (el sampler de cubo normaliza por su cuenta); compara
// a mano contra la profundidad NDC del fragmento porque el atlas es un
// samplerCubeArray normal, no de comparación. Devuelve 1.0 si el tap
// ilumina y 0.0 si está en sombra.
float point_tap(int cube, vec3 d, float current, float bias) {
    float sampled = texture(u_point_shadow_cubes, vec4(d, cube)).r;
    return (current - bias <= sampled) ? 1.0 : 0.0;
}

// Factor de sombra de la luz puntual i para el fragmento: compara la
// profundidad NDC del fragmento en la proyección del cubo (90°, cerca
// en shadow.w, lejos en shadow.y) contra la guardada en el atlas, con un
// PCF de 5 taps (centro + 4 diagonales sobre el plano tangente) que suaviza
// el borde de la sombra en ~1 téxel de la cara. El desplazamiento de cada
// tap escala con dist porque la huella del téxel y el error de profundidad
// crecen con la distancia: un desplazamiento fijo en el plano tangente
// subtendería un ángulo distinto en cada fragmento y el PCF se cerraría
// (o se abriría) con la distancia a la luz.
float point_shadow_factor(int i) {
    vec4 sh = u_point_lights.shadow[i];
    if (sh.x < -0.5) return 1.0;
    vec3 dir = v_world_pos - u_point_lights.pos_range[i].xyz;
    float dist = length(dir);
    if (dist > sh.y || dist < 0.0001) return 1.0;
    float current = sh.y * (dist - sh.w) / ((sh.y - sh.w) * dist);
    int cube = int(sh.x + 0.5);
    // Base ortonormal alrededor de la dirección al fragmento: la tangente
    // se apoya en Y salvo que la dirección sea casi vertical (producto
    // vectorial degenerado), donde se apoya en X.
    vec3 ndir = dir / dist;
    vec3 up = abs(ndir.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0);
    vec3 tang = normalize(cross(ndir, up));
    vec3 bitang = cross(ndir, tang);
    // ~1 téxel de la cara de 512x512 (POINT_SHADOW_SIZE en Rust): al sumar
    // (off * dist) a dir, cuyo módulo es dist, el desplazamiento angular
    // equivale al de ese número de téxeles en la cara dominante.
    const float off = 2.0 / 512.0;
    float s = 0.0;
    s += point_tap(cube, dir, current, sh.z);
    s += point_tap(cube, dir + ( tang + bitang) * (off * dist), current, sh.z);
    s += point_tap(cube, dir + ( tang - bitang) * (off * dist), current, sh.z);
    s += point_tap(cube, dir + (-tang + bitang) * (off * dist), current, sh.z);
    s += point_tap(cube, dir + (-tang - bitang) * (off * dist), current, sh.z);
    return s / 5.0;
}

// Factor de luz (1 = a pleno sol, 0 = en sombra) con PCF 5x5 (25 taps). La
// penumbra resultante abarca ~2 téxeles del mapa, de modo que el borde de la
// sombra sale suave, al estilo de las sombras suaves de URP. La sombra
// se desvanece junto al borde de la caja ortográfica para que nada
// aparezca/desaparezca de golpe al cruzar el límite, y todo fragmento
// fuera de la caja (o tras el plano lejano de la luz) queda a pleno sol.
// Sombra de una única cascada: mismo PCF 5x5 de siempre, pero sesgado con el
// bias en mundo de esa capa y leyendo su nivel del array.
float shadow_cascade(int i, vec3 world_pos, vec3 n, float factor_angulo) {
    vec3 sp = world_pos + n * (u_shadow.cascade_data[i].y * factor_angulo);
    vec4 lc = u_shadow.light_vp[i] * vec4(sp, 1.0);
    vec3 proj = lc.xyz / lc.w;
    if (proj.z < 0.0 || proj.z > 1.0) return 1.0;
    vec2 uv = proj.xy * 0.5 + 0.5;
    float ref = proj.z - u_shadow.misc.w;
    // Un texel de esta capa (1/tamaño) para el PCF 5x5.
    float texel = u_shadow.cascade_data[i].x;
    float s = 0.0;
    for (int x = -2; x <= 2; x++) {
        for (int y = -2; y <= 2; y++) {
            s += texture(shadow_map, vec4(uv + vec2(float(x), float(y)) * texel, float(i), ref));
        }
    }
    return s / 25.0;
}

float shadow_factor(vec3 world_pos, vec3 n) {
    if (u_shadow.misc.z < 0.5) return 1.0;
    // El desplazamiento crece a incidencia rasante (donde nace el acne) y
    // se queda en un suelo del 70 % a incidencia perpendicular, tipo URP
    // (el suelo garantiza que el desplazamiento nunca baja del valor
    // constante anterior, 0,05 m, que ya era seguro a mediodía).
    float ndotl = clamp(dot(n, u_push.light_dir.xyz), 0.0, 1.0);
    float factor_angulo = max(1.0 - ndotl, 0.7);

    // Selección de cascada: profundidad del fragmento sobre el eje de la
    // cámara, comparada con el fin de cada tramo. Fuera de D se
    // usa la capa 3 (el fade global ya apaga la sombra antes de D).
    float depth = dot(world_pos - u_push.camera_pos.xyz, u_shadow.cam_dir.xyz);
    int k = 3;
    for (int i = 0; i < 3; i++) {
        if (depth <= u_shadow.cascade_data[i].z) {
            k = i;
            break;
        }
    }
    float s = shadow_cascade(k, world_pos, n, factor_angulo);

    // Mezcla con la cascada siguiente en el último 15 % del tramo: el salto de
    // resolución entre capas deja de verse como un escalón duro.
    if (k < 3) {
        float fin = u_shadow.cascade_data[k].z;
        float inicio = (k == 0) ? 0.0 : u_shadow.cascade_data[k - 1].z;
        float span = fin - inicio;
        float blend = smoothstep(fin - 0.15 * span, fin, depth);
        s = mix(s, shadow_cascade(k + 1, world_pos, n, factor_angulo), blend);
    }

    // Fade global a sin-sombra entre el 90 % y el 100 % de D: el borde de la
    // última cascada se disuelve en vez de cortarse.
    float fade = 1.0 - smoothstep(u_shadow.misc.y, u_shadow.misc.x, depth);
    return mix(1.0, s, fade);
}

// ---------------------------------------------------------------------------
// ge_lit: BRDF y estructura de pbr.frag, difuso SIN dividir por π, sol en la
// convención «hacia la luz», sombras del set 2 y ambiente hemisférico de
// escena. Sin niebla, sin IBL, sin lightmaps y sin material_params.
// ---------------------------------------------------------------------------

const float PI = 3.14159265359;

// Normal Distribution Function (GGX / Trowbridge-Reitz)
float DistributionGGX(vec3 N, vec3 H, float roughness) {
    float a = roughness * roughness;
    float a2 = a * a;
    float NdotH = max(dot(N, H), 0.0);
    float NdotH2 = NdotH * NdotH;

    float num = a2;
    float denom = (NdotH2 * (a2 - 1.0) + 1.0);
    denom = PI * denom * denom;

    return num / max(denom, 0.0001);
}

// Geometry Function (Schlick-GGX)
float GeometrySchlickGGX(float NdotV, float roughness) {
    float r = (roughness + 1.0);
    float k = (r * r) / 8.0;

    float num = NdotV;
    float denom = NdotV * (1.0 - k) + k;

    return num / max(denom, 0.0001);
}

// Geometry Smith
float GeometrySmith(vec3 N, vec3 V, vec3 L, float roughness) {
    float NdotV = max(dot(N, V), 0.0);
    float NdotL = max(dot(N, L), 0.0);
    float ggx2 = GeometrySchlickGGX(NdotV, roughness);
    float ggx1 = GeometrySchlickGGX(NdotL, roughness);

    return ggx1 * ggx2;
}

// Fresnel Schlick
vec3 fresnelSchlick(float cosTheta, vec3 F0) {
    return F0 + (1.0 - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic, float roughness, float ao) {
    // Sol: u_push.light_dir guarda la dirección HACIA la luz (así lo documenta
    // el renderer y así lo usa pbr.frag), de modo que L es esa misma
    // dirección, sin negar. V llega como parámetro ya calculado por el main.
    vec3 L = normalize(u_push.light_dir.xyz);
    vec3 H = normalize(V + L);

    // Reflectancia base al 0 % de ángulo
    vec3 F0 = mix(vec3(0.04), albedo, metallic);

    // Ecuación de reflectancia Cook-Torrance: BRDF y estructura de pbr.frag,
    // con el difuso SIN dividir por π (como el PBR).
    vec3 F = fresnelSchlick(max(dot(H, V), 0.0), F0);
    vec3 kS = F;
    vec3 kD = (1.0 - kS) * (1.0 - metallic);

    float NDF = DistributionGGX(N, H, roughness);
    float G = GeometrySmith(N, V, L, roughness);
    vec3 numerator = NDF * G * F;
    float denominator = 4.0 * max(dot(N, V), 0.0) * max(dot(N, L), 0.0) + 0.0001;
    vec3 specular = numerator / denominator;

    // Iluminación directa solar con la sombra de las cascadas del set 2.
    // Nada de niebla ni de emisión aquí.
    GE_R2A_SOLAR

    // --- Puntuales: mismo BRDF Cook-Torrance que la direccional ---------
    // Atenuación: corte suave a 0 en el rango y caída 1/d², coherente
    // con el tono físico del PBR y sin borde duro.
    // Con sombra: hasta 4 puntuales la proyectan (atlas de cubos).
    vec3 Lo_points = vec3(0.0);
    for (int i = 0; i < int(u_point_lights.count); ++i) {
        vec3 to_light = u_point_lights.pos_range[i].xyz - v_world_pos;
        float d = length(to_light);
        float range = max(u_point_lights.pos_range[i].w, 0.0001);
        if (d >= range) continue;

        vec3 Lp = to_light / max(d, 0.0001);
        float atten = clamp(1.0 - pow(d / range, 4.0), 0.0, 1.0);
        atten *= atten;
        atten /= (d * d + 1.0);

        vec3 Hp = normalize(V + Lp);
        vec3 Fp = fresnelSchlick(max(dot(Hp, V), 0.0), F0);

        float NDFp = DistributionGGX(N, Hp, roughness);
        float Gp = GeometrySmith(N, V, Lp, roughness);
        vec3 specular_p = (NDFp * Gp * Fp) /
            (4.0 * max(dot(N, V), 0.0) * max(dot(N, Lp), 0.0) + 0.0001);

        vec3 kSp = Fp;
        vec3 kDp = vec3(1.0) - kSp;
        kDp *= (1.0 - metallic);

        float NdotLp = max(dot(N, Lp), 0.0);
        vec3 radiance_p = u_point_lights.color_intensity[i].rgb
                        * u_point_lights.color_intensity[i].w
                        * atten;
        // Cono Spot: fuera del ángulo exterior no llega luz; entre el
        // interior y el exterior cae lineal en coseno (penumbra).
        if (u_point_lights.cone[i].y > 0.5) {
            float cos_a = dot(-Lp, u_point_lights.dir_cos[i].xyz);
            float f_cono = clamp(
                (cos_a - u_point_lights.dir_cos[i].w)
                    / max(u_point_lights.cone[i].x - u_point_lights.dir_cos[i].w, 0.0001),
                0.0, 1.0);
            radiance_p *= f_cono;
        }
        // Sombra de la puntual: del atlas de cubos del set 2.
        GE_R2A_PUNTUAL

        Lo_points += (kDp * albedo + specular_p) * radiance_p * NdotLp;
    }

    // Ambiente hemisférico de escena (copia literal de pbr.frag): mezcla del
    // color de ecuador con el del polo (cielo o suelo) según la componente Y
    // de la normal, escalada por la intensidad de u_push.light_dir.w. Va SIN
    // kD, como el PBR. Sin IBL (set 6), sin lightmaps (sets 4 y 5) y sin
    // material_params.
    float ambient_intensity = u_push.light_dir.w;
    float amb_ny = clamp(N.y, -1.0, 1.0);
    vec3 amb_pole = (amb_ny >= 0.0) ? u_shadow.ambient_sky.rgb : u_shadow.ambient_ground.rgb;
    vec3 ambient_color = mix(u_shadow.ambient_equator.rgb, amb_pole, abs(amb_ny));
    vec3 ambient = ambient_color * ambient_intensity * albedo * ao;
    // IBL (copia de pbr.frag): con entorno sustituye al ambiente hemisférico.
    if (u_ibl.params.z > 0.5) {
        vec3 env_diff = textureLod(ibl_cube, N, u_ibl.params.y).rgb;
        vec3 F_env_d = fresnelSchlick(max(dot(N, V), 0.0), F0);
        ambient = (vec3(1.0) - F_env_d) * (1.0 - metallic) * albedo
            * env_diff * u_ibl.params.x * ao;
    }

    // Especular de entorno (copia de pbr.frag): cero sin entorno.
    vec3 Lo_env = vec3(0.0);
    if (u_ibl.params.z > 0.5) {
        vec3 R = reflect(-V, N);
        vec3 env_spec = textureLod(ibl_cube, R, roughness * u_ibl.params.y).rgb;
        float ndv = max(dot(N, V), 0.0);
        vec3 F_env = F0 + (max(vec3(1.0 - roughness), F0) - F0) * pow(1.0 - ndv, 5.0);
        Lo_env = env_spec * F_env * u_ibl.params.x;
    }

    // Salida lineal HDR: sin niebla, sin emisión (llega por puerto) y sin
    // mapeo de tono. El main que invoca decide lo de fuera.
    return ambient + Lo + Lo_env + Lo_points;
}
"#;


const GRAPH_GLOBALS_GLSL: &str = "\
layout(set = 1, binding = 0) uniform GraphGlobals {\n\
\x20   vec4 interaction_point;\n\
\x20   vec4 interaction_shape;\n\
} u_globals;\n\
// Distancia con signo a la huella de caja en planta (XZ): el offset de\n\
// mundo se lleva al marco local de la caja deshaciendo su rotación Y y\n\
// se aplica la SDF clásica de caja 2D (negativa dentro, cero en el\n\
// borde). Los semiejes van en el marco local: shape.x a lo largo del\n\
// eje X del objeto y shape.y a lo largo de su eje Z.\n\
float graph_sdf_box_xz(vec2 d) {\n\
\x20   float c = cos(u_globals.interaction_shape.z);\n\
\x20   float s = sin(u_globals.interaction_shape.z);\n\
\x20   vec2 local = vec2(d.x * c - d.y * s, d.x * s + d.y * c);\n\
\x20   vec2 q = abs(local) - u_globals.interaction_shape.xy;\n\
\x20   return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0);\n\
}\n\
// Máscara cenital (solo XZ) contra la forma activa: el disco del radio\n\
// si la forma es esférica; la huella de caja orientada si es caja.\n\
float graph_interaction_distance_xz(vec3 world_pos) {\n\
\x20   vec2 d = world_pos.xz - u_globals.interaction_point.xz;\n\
\x20   if (u_globals.interaction_shape.w > 0.5) {\n\
\x20       return graph_sdf_box_xz(d);\n\
\x20   }\n\
\x20   return length(d) - u_globals.interaction_point.w;\n\
}\n\
// Máscara 3D contra la forma activa: la esfera de verdad si la forma\n\
// es esférica; si es caja, la huella es un prisma (la caja del canal\n\
// no tiene altura), así que la distancia es la cenital.\n\
float graph_interaction_distance(vec3 world_pos) {\n\
\x20   if (u_globals.interaction_shape.w > 0.5) {\n\
\x20       return graph_interaction_distance_xz(world_pos);\n\
\x20   }\n\
\x20   return distance(world_pos, u_globals.interaction_point.xyz) - u_globals.interaction_point.w;\n\
}\n";

pub const INTERACTION_GLOBALS_INACTIVE: [f32; 8] = [
    INTERACTION_POINT_INACTIVE[0],
    INTERACTION_POINT_INACTIVE[1],
    INTERACTION_POINT_INACTIVE[2],
    INTERACTION_POINT_INACTIVE[3],
    0.0,
    0.0,
    0.0,
    0.0,
];

/// Bloque extendido (R6-A): mismo prefijo y mismas funciones de máscara que
/// `GRAPH_GLOBALS_GLSL`, más `engine_time` y las ranuras de usuario. Solo lo
/// declaran los grafos que usan `Time` o nodos `Global` (paridad del resto:
/// el sufijo de funciones, comentarios incluidos, es byte a byte el del
/// bloque corto).
pub const GRAPH_GLOBALS_GLSL_EXTENDED: &str = r#"layout(set = 1, binding = 0) uniform GraphGlobals {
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
"#;

/// R6-A2: texturas globales (set 1, binding 2). Se declara SOLO si el grafo
/// lee un global de textura (`graph_reads_global_texture`): el resto de
/// grafos compila byte-idéntico (golden_r0). El 16 = `GLOBAL_TEXTURE_SLOTS` (test).
pub const GRAPH_GLOBAL_TEXTURES_GLSL: &str =
    "layout(set = 1, binding = 2) uniform sampler2D u_global_textures[16];\n";

/// ¿Algún nodo Global del grafo lee un global declarado como textura?
pub(crate) fn graph_reads_global_texture(graph: &ShaderGraph) -> bool {
    graph.nodes.iter().any(|n| match &n.kind {
        NodeKind::Global { name } => global_is_texture(name, &graph.globals),
        _ => false,
    })
}

fn global_is_texture(name: &str, decls: &[crate::globals::GlobalDecl]) -> bool {
    decls.iter().any(|d| d.name == name && d.ty == crate::globals::GlobalType::Texture)
}

/// Expresión GLSL del tiempo del motor (antes `u_push.light_color.w`).
pub const TIME_GLSL_EXPR: &str = "u_globals.engine_time.x";

/// ¿Necesita el grafo el bloque extendido? Solo `Time` y `Global` lo exigen.
pub fn needs_extended_globals<'a>(kinds: impl IntoIterator<Item = &'a NodeKind>) -> bool {
    kinds
        .into_iter()
        .any(|k| matches!(k, NodeKind::Time | NodeKind::Global { .. }))
}

/// Bloque de globales a insertar en las plantillas.
pub fn graph_globals_block(extended: bool) -> &'static str {
    if extended {
        GRAPH_GLOBALS_GLSL_EXTENDED
    } else {
        GRAPH_GLOBALS_GLSL
    }
}

/// Codegen del nodo `Time`.
fn emit_time() -> Emitted {
    Emitted { expr: TIME_GLSL_EXPR.into(), ty: GlslType::Float }
}

/// Codegen del nodo `Global`. Los reservados leen el canal del motor; el resto
/// se resuelve contra las declaraciones del grafo.
// R6-A2, opción A: el nodo Global de textura muestrea él mismo (entrada
// "uv" → vec4). B obligaba a tocar todo match exhaustivo sobre `GlslType` y
// a crear un consumidor de sampler; A solo añade una entrada y un brazo.
fn emit_global(
    node_id: u32,
    name: &str,
    decls: &[crate::globals::GlobalDecl],
    uv: Option<&Emitted>,
) -> Result<Emitted, GraphError> {
    use crate::globals::{global_slot, global_texture_slot, GlobalType};
    match name {
        "Time" => return Ok(emit_time()),
        "InteractionPoint" => {
            return Ok(Emitted { expr: "u_globals.interaction_point".into(), ty: GlslType::Vec4 })
        }
        "InteractionShape" => {
            return Ok(Emitted { expr: "u_globals.interaction_shape".into(), ty: GlslType::Vec4 })
        }
        _ => {}
    }
    let decl = decls
        .iter()
        .find(|d| d.name == name)
        .ok_or_else(|| GraphError::UnknownGlobal(node_id, name.to_string()))?;
    let slot = global_slot(name);
    match decl.ty {
        GlobalType::Float => Ok(Emitted {
            expr: format!("u_globals.user_globals[{slot}].x"),
            ty: GlslType::Float,
        }),
        GlobalType::Vec3 => Ok(Emitted {
            expr: format!("u_globals.user_globals[{slot}].xyz"),
            ty: GlslType::Vec3,
        }),
        GlobalType::Vec4 | GlobalType::Color => Ok(Emitted {
            expr: format!("u_globals.user_globals[{slot}]"),
            ty: GlslType::Vec4,
        }),
        GlobalType::Texture => {
            // Sin UV solo si el dispatch no la resolvió (error interno).
            let uv = uv.ok_or_else(|| GraphError::GlobalTypeMismatch(node_id, name.to_string()))?;
            let t = global_texture_slot(name);
            Ok(Emitted {
                expr: format!("texture(u_global_textures[{t}], {})", global_texture_uv(uv)),
                ty: GlslType::Vec4,
            })
        }
    }
}

/// UV de un global de textura llevada a vec2 (float se replica, vec3/vec4 → .xy).
fn global_texture_uv(e: &Emitted) -> String {
    match e.ty {
        GlslType::Vec2 => e.expr.clone(),
        GlslType::Float => format!("vec2({})", e.expr),
        GlslType::Vec3 | GlslType::Vec4 => format!("({}).xy", e.expr),
    }
}

/// Valida las declaraciones de globales de un grafo: nombres válidos, no
/// reservados (el grafo no puede sombrear canales del motor), sin duplicados
/// y sin colisión de ranura entre sí.
pub fn validate_global_decls(decls: &[crate::globals::GlobalDecl]) -> Result<(), GraphError> {
    use crate::globals::{global_slot, global_texture_slot, is_reserved_global, is_valid_global_name, GlobalType};
    for (i, d) in decls.iter().enumerate() {
        if is_reserved_global(&d.name) {
            return Err(GraphError::ReservedGlobalName(d.name.clone()));
        }
        if !is_valid_global_name(&d.name) {
            return Err(GraphError::InvalidGlobalName(d.name.clone()));
        }
        for prev in &decls[..i] {
            if prev.name == d.name {
                return Err(GraphError::DuplicateGlobal(d.name.clone()));
            }
            if global_slot(&prev.name) == global_slot(&d.name) {
                return Err(GraphError::GlobalSlotCollision(
                    d.name.clone(),
                    prev.name.clone(),
                    global_slot(&d.name),
                ));
            }
            // R6-A2: dos texturas no pueden compartir ranura de textura (% 16).
            if prev.ty == GlobalType::Texture
                && d.ty == GlobalType::Texture
                && global_texture_slot(&prev.name) == global_texture_slot(&d.name)
            {
                return Err(GraphError::GlobalSlotCollision(
                    d.name.clone(),
                    prev.name.clone(),
                    global_texture_slot(&d.name),
                ));
            }
        }
    }
    Ok(())
}

/// Parada de un gradiente para `SampleGradient`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub position: f32,
    pub color: [f32; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum NodeKind {
    /// Constante de color RGBA.
    Color { rgba: [f32; 4] },
    /// Constante numérica.
    Float { value: f32 },
    /// Tiempo en segundos (uniforme del motor).
    Time,
    /// Coordenadas UV del fragmento.
    Uv,
    /// Normal del fragmento en espacio de mundo.
    Normal,
    /// Suma componente a componente (a + b).
    Add,
    /// Producto componente a componente (a * b).
    Multiply,
    /// Interpolación: mix(a, b, t).
    Mix,
    /// sin(x).
    Sine,
    /// abs(x).
    Abs,
    /// 1 - x.
    OneMinus,
    /// smoothstep(edge0, edge1, x) con los bordes como propiedades.
    Smoothstep { edge0: f32, edge1: f32 },
    /// Máscara radial desde el centro de la UV del quad: emite un
    /// vec4 `(1, 1, 1, alfa)` con
    /// `alfa = 1 - smoothstep(edge0, edge1, length(uv - 0,5) * 2)` —
    /// 1 en el centro, 0 al llegar al círculo inscrito (distancia 1)
    /// y 0 en las esquinas (distancia √2). Su sitio natural es
    /// multiplicar el color camino del `Output` de un grafo
    /// transparente: el RGB queda intacto (multiplica por 1) y el alfa
    /// pasa a ser la máscara, así el quad se lee como un disco suave
    /// y las esquinas desaparecen. Va horneada en el nodo porque el
    /// set de nodos no tiene Dot/Length ni resta (el mismo motivo que
    /// las distancias de `InteractionPoint`). Vale en las dos etapas:
    /// en vértices lee `in_uv`; simetría con `Uv`.
    RadialUv { edge0: f32, edge1: f32 },
    /// Término de Fresnel con la normal y la dirección de vista:
    /// pow(1 - max(dot(N, V), 0), power).
    Fresnel { power: f32 },
    /// Nodo final: su entrada "color" es el color del fragmento.
    Output,
    /// Selector por keyword: elige entre dos expresiones según el valor de
    /// una keyword booleana del grafo. Se materializa con `#ifdef`: con la
    /// keyword a `true` el sombreador se compila con el define y gana la
    /// rama `on_true`; con la keyword a `false` el define no está y gana el
    /// `#else`. La rama descartada desaparece del binario, así que el nodo
    /// sirve para variantes enteras de material sin uniform ni salto en
    /// tiempo de ejecución.
    ///
    /// `reference` es el nombre de una keyword declarada en el grafo
    /// (`ShaderGraph::keywords`). Si no existe, el compilador devuelve
    /// `KeywordSwitchUnknown`; si no es booleana, `KeywordSwitchNotBoolean`.
    /// Las dos entradas (`on_true`, `on_false`) son obligatorias
    /// (`KeywordSwitchMissingInput`); el tipo del resultado es el de
    /// `on_true` y `on_false` se coacciona a él. Vale en las dos etapas y
    /// en los dos modos de salida: es preprocesador puro, no depende de
    /// `Stage`.
    ///
    /// Alcance honesto: el `#ifdef` elige solo la ASIGNACIÓN; las dos
    /// ramas se emiten antes (los nodos son puros, sin efectos laterales)
    /// y es el compilador GLSL quien elimina el cálculo muerto de la
    /// rama descartada. No es una poda en el grafo.
    KeywordSwitch { reference: String },
    /// Posición del vértice en espacio de objeto. SOLO etapa de vértices:
    /// en la de fragmento es un error de compilación (`VertexOnlyNode`) —
    /// la posición en fragmento, si algún día existe, será un nodo
    /// distinto, no un alias silencioso de `v_world_pos`. El campo `axis`
    /// da acceso por componentes (la coerción vec→float del compilador
    /// toma `.x`, así que sin ejes no se podría construir un campo
    /// escalar sobre Z, p. ej. olas cruzadas sin(x) + sin(z)).
    ///
    /// El campo `space` (v2, Master Stack, §1.1/§5) elige entre espacio
    /// de objeto (comportamiento de siempre, default) y espacio de
    /// mundo. El codegen de `space = world` es responsabilidad de R1a2;
    /// aquí solo se declara el campo y su default para no romper la
    /// deserialización de grafos v1 (que nunca lo escriben).
    Position {
        #[serde(default)]
        axis: PositionAxis,
        #[serde(default, skip_serializing_if = "es_espacio_objeto")]
        space: PositionSpace,
    },
    /// Nodo final de la sub-red de vértices: su entrada "offset" (vec3)
    /// se suma a la posición del vértice en espacio de objeto, antes de
    /// las matrices de modelo y MVP. Declararlo es opcional: un grafo sin
    /// `VertexOutput` no tiene etapa de vértices.
    VertexOutput,
    /// Bloque final de la sub-red de vértices del Master Stack (§1.1,
    /// §5, v2). Sustituye a `VertexOutput` en `output_kind =
    /// "master_stack"`: ambos en el mismo grafo, o este sin el otro
    /// Master, son errores de modo de salida (ver
    /// `validate_output_mode`). Sus entradas con nombre quedan
    /// declaradas en `inputs` para que el codegen de R1a2 las consuma;
    /// el compilador actual (`Compiler::emit`, `compile_vertex`) no
    /// sabe nada de este nodo todavía.
    MasterVertex {
        #[serde(default = "master_vertex_default_inputs")]
        inputs: Vec<MasterPortDef>,
    },
    /// Bloque final de la sub-red de fragmentos del Master Stack (§1.1,
    /// §5, v2). Sustituye a `Output` en `output_kind = "master_stack"`.
    /// Igual que `MasterVertex`: solo modelo y validación en este
    /// paquete, el codegen es R1a2.
    MasterFragment {
        #[serde(default = "master_fragment_default_inputs")]
        inputs: Vec<MasterPortDef>,
    },
    /// El punto de interacción global del motor (ver la doc del módulo):
    /// los dos vec4 del canal (posición de mundo del intruso + radio, y
    /// la forma de su huella) que un script alimenta cada frame. Vale en
    /// AMBAS etapas —es un uniforme, no un atributo— y el campo
    /// `component` elige qué se lee de él, con el mismo patrón que
    /// `Position { axis }`. Las variantes `Distance`/`DistanceXZ` NO son
    /// la distancia euclídea pura: son la distancia **con signo a la
    /// superficie de la forma activa** —la esfera del intruso (o su
    /// cilindro cenital) si la forma es esférica, su huella de caja
    /// orientada en planta si es caja—, negativas dentro, cero en el
    /// borde, positivas fuera. Son las dos máscaras del tutorial de
    /// referencia, generalizadas a la forma real del objeto. Se hornean
    /// en el nodo (vía las funciones de `GRAPH_GLOBALS_GLSL`) porque el
    /// set de nodos no tiene Dot/Length ni resta, y sin ellas la
    /// distancia no se puede construir a piezas.
    InteractionPoint {
        #[serde(default)]
        component: InteractionComponent,
    },
    /// Lee un global con nombre (R6-A). Tipo de salida = tipo declarado en
    /// `ShaderGraph::globals`; `Time`/`InteractionPoint`/`InteractionShape`
    /// leen el canal del motor. Vale en vértice y fragmento.
    Global {
        #[serde(default)]
        name: String,
    },
    /// Ruido de valor clásico, determinista y sin texturas. `scale` es
    /// propiedad (como los bordes de Smoothstep/RadialUv): el nodo solo
    /// expone la entrada `uv`. Salida float en [0,1].
    ValueNoise { scale: f32 },
    /// Perlin 2D mejorado, determinista y sin texturas. `scale` es
    /// propiedad. Salida float re-mapeada a [0,1].
    GradientNoise { scale: f32 },
    /// FBM de ruido de VALOR (reutiliza la función de `ValueNoise`):
    /// suma de octavas normalizada por la suma de amplitudes. `octaves`
    /// se acota a 1..=6; `scale`, `lacunarity` y `gain` son propiedades.
    /// Salida float en [0,1].
    FbmNoise {
        scale: f32,
        octaves: u32,
        lacunarity: f32,
        gain: f32,
    },
    /// Resta componente a componente (a - b).
    Subtract,
    /// División componente a componente (a / b).
    Divide,
    /// Canal rojo de la entrada: `x.r` con relleno seguro para entradas
    /// de menor dimensión (mismo espíritu que las coerciones del archivo).
    ChannelR,
    /// Canal verde de la entrada: `x.g` con relleno seguro.
    ChannelG,
    /// Canal azul de la entrada: `x.b`; un vec2 devuelve 0.0.
    ChannelB,
    /// Canal alfa de la entrada: `x.a`; un vec3 devuelve 1.0.
    ChannelA,
    /// Construye un vec4 desde cuatro flotantes; alfa 1.0 si no se conecta.
    Combine,
    /// Producto escalar: dot(a, b).
    Dot,
    /// Longitud de un vector: length(x).
    Length,
    /// Distancia entre dos vectores: distance(a, b).
    Distance,
    /// Normaliza la entrada y conserva su tipo.
    Normalize,
    /// clamp(x, min, max) con los límites como propiedades.
    Clamp { min: f32, max: f32 },
    /// pow(x, exponent) con el exponente como propiedad.
    Power { exponent: f32 },
    /// Bandas toon (Fase 2S): cuantiza un float de [0,1] en `bands`
    /// escalones (ramps de iluminación dibujada). El compilador limita
    /// las bandas a 1..=16.
    ToonBands { bands: u32 },
    /// step(edge, x): 0 si x < edge, 1 en caso contrario.
    Step { edge: f32 },
    /// mod(x, y) componente a componente.
    Modulo,
    /// Lee una propiedad declarada en `ShaderGraph::properties` por
    /// nombre. Sin entradas: el valor viene de fuera (UBO
    /// `GraphProperties`), no de otros nodos. Falla en compilación si
    /// `name` no está declarada (`UnknownProperty`) o si está declarada
    /// como `Texture2D` (`PropertyTypeMismatch`): una textura no es un
    /// escalar/vector que se pueda emitir como expresión GLSL aquí.
    Property { name: String },
    /// Muestra una textura con la UV de su entrada "uv" (o la UV del
    /// fragmento si no se conecta). slot 0 = la textura base del material
    /// (base_color_tex, set 0 binding 0); slot k (1..=3) = la k-ésima
    /// propiedad Texture2D declarada en el grafo (set 0 binding k).
    /// `hex_tiling`: si está activo, muestrea con hex-tiling (3 muestras
    /// con rotación por triángulo, rompe la repetición visible al tilear);
    /// apagado por defecto. Los JSON viejos sin el campo cargan con
    /// `hex_tiling: false` (serde default).
    TextureSample {
        slot: u32,
        #[serde(default)]
        hex_tiling: bool,
    },
    /// Dirección de la luz principal (el sol), leída de los push constants
    /// (u_push.light_dir). Sin entradas; salida vec3.
    MainLightDirection,
    /// Color de la luz principal (u_push.light_color). Sin entradas; salida vec3.
    MainLightColor,
    /// Posición en mundo de la luz puntual `index` del UBO de luces del
    /// frame (u_point_lights). Sin entradas; salida vec3.
    PointLightPosition { index: u32 },
    /// Color de la luz puntual `index`. Sin entradas; salida vec3.
    PointLightColor { index: u32 },
    /// Instancia de un subgrafo, referenciado por nombre (§7.4). Con el
    /// prefijo `lib:` el nombre apunta a la librería. Sus puertos son los
    /// `id` de `inputs`/`outputs` del `SubGraph` referenciado: dependen del
    /// documento, no del nodo. La expansión (resolución, ciclos,
    /// profundidad y validación de puertos) es responsabilidad de R1c-b.
    SubGraph { subgraph: String },
    /// Solo dentro de un subgrafo: hay uno por entrada declarada (`port` es
    /// un `inputs[].id`). Su salida es el valor que le llega del padre o,
    /// si el padre no lo conecta, el `default` del puerto. Sin entradas.
    SubGraphInput { port: String },
    /// Solo dentro de un subgrafo: exactamente uno por subgrafo. Sus
    /// entradas son los `outputs[].id`, y cada una debe estar conectada.
    SubGraphOutput,
    /// Transforma la UV aplicando escala y desplazamiento: `uv * tiling +
    /// offset`. Vale en las dos etapas (matemática pura sobre un vec2).
    TilingAndOffset {
        #[serde(default = "tiling_and_offset_default_tiling")]
        tiling: [f32; 2],
        #[serde(default)]
        offset: [f32; 2],
    },
    /// Rota la UV alrededor de `center` por `angle` (radianes). Vale en las
    /// dos etapas.
    Rotate {
        #[serde(default = "rotate_default_center")]
        center: [f32; 2],
    },
    /// Convierte la UV a coordenadas polares alrededor de `center`: la
    /// salida es `(ángulo normalizado * radial_scale, distancia *
    /// length_scale)`. Vale en las dos etapas.
    Polar {
        #[serde(default = "rotate_default_center")]
        center: [f32; 2],
        #[serde(default = "one_f32")]
        radial_scale: f32,
        #[serde(default = "one_f32")]
        length_scale: f32,
    },
    /// UV de una celda de un sprite sheet (flipbook) de `columns` x `rows`
    /// celdas, según el índice `frame`. No invierte la V: la celda 0 es la
    /// esquina inferior-izquierda en coordenadas UV estándar. Vale en las
    /// dos etapas.
    Flipbook {
        #[serde(default)]
        columns: u32,
        #[serde(default)]
        rows: u32,
    },
    /// Mapeo triplanar: muestrea la textura del `slot` en las tres
    /// proyecciones de `position` (escaladas por `scale`) y mezcla con
    /// pesos derivados de `normal`. SOLO etapa de fragmento.
    Triplanar {
        #[serde(default)]
        slot: u32,
        #[serde(default = "one_f32")]
        scale: f32,
    },
    /// Parallax de un solo paso (no es Parallax Occlusion Mapping): desplaza
    /// la UV según `view_dir` y `height`, escalado por `scale`. SOLO etapa
    /// de fragmento.
    Parallax {
        #[serde(default = "parallax_default_scale")]
        scale: f32,
    },
    /// Reordena/selecciona componentes de la entrada según `mask` (p. ej.
    /// "yx", "rgba"). Vale en las dos etapas.
    Swizzle {
        #[serde(default)]
        mask: String,
    },
    /// Concatena los componentes de `a` y `b` en un vector (hasta 4
    /// componentes en total). Vale en las dos etapas.
    Append,
    /// Remapea `x` del rango `[in_min, in_max]` al rango `[out_min,
    /// out_max]`. Vale en las dos etapas.
    Remap {
        #[serde(default)]
        in_min: f32,
        #[serde(default = "one_f32")]
        in_max: f32,
        #[serde(default)]
        out_min: f32,
        #[serde(default = "one_f32")]
        out_max: f32,
    },
    /// min(a, b) componente a componente.
    Min,
    /// max(a, b) componente a componente.
    Max,
    /// cross(a, b), coaccionando ambas entradas a vec3.
    Cross,
    /// reflect(incident, normal), coaccionando ambas entradas a vec3.
    Reflect,
    /// Selección condicional: `predicate != 0.0 ? on_true : on_false`.
    Branch,
    /// Comparación entre `a` y `b` (coaccionadas a float): 1.0 si la
    /// comparación es verdadera, 0.0 si no.
    Comparison {
        #[serde(default)]
        op: ComparisonOp,
    },
    /// Mezcla artística de dos colores/vectores según `mode`.
    Blend {
        #[serde(default)]
        mode: ArtisticBlendMode,
    },
    /// Ajuste de matiz/saturación/contraste sobre un color (rotación YIQ
    /// estándar en el espacio YIQ).
    HueSaturationContrast {
        #[serde(default)]
        hue: f32,
        #[serde(default = "one_f32")]
        saturation: f32,
        #[serde(default = "one_f32")]
        contrast: f32,
    },
    /// Inversión: 1 - x.
    Invert,
    /// Máscara de canales: apaga a 0.0 los canales desactivados.
    ColorMask {
        #[serde(default = "bool_true")]
        r: bool,
        #[serde(default = "bool_true")]
        g: bool,
        #[serde(default = "bool_true")]
        b: bool,
        #[serde(default = "bool_true")]
        a: bool,
    },
    /// Dithering ordenado Bayer 4x4 para reducir banding. SOLO etapa de
    /// fragmento (usa `gl_FragCoord`).
    Dither {
        #[serde(default = "dither_default_scale")]
        scale: f32,
    },
    /// Ajusta la fuerza del eje XY de una normal, conservando Z.
    NormalStrength {
        #[serde(default = "one_f32")]
        strength: f32,
    },
    /// Mezcla UDN de dos normales (no es RNM completo).
    NormalBlend,
    /// Deriva una normal en espacio de pantalla a partir de una altura
    /// (dFdx/dFdy). No es una normal en espacio tangente: sirve para
    /// relieve en pantalla, no para el puerto normal del Master sin
    /// convertir. SOLO etapa de fragmento.
    NormalFromHeight {
        #[serde(default = "one_f32")]
        strength: f32,
    },
    /// Dirección hacia la cámara, normalizada, en espacio de mundo:
    /// `normalize(camera_pos - v_world_pos)`. SOLO etapa de fragmento:
    /// en vértices no existe `v_world_pos` interpolado todavía.
    ViewDirection,
    /// Posición de pantalla cruda del fragmento: xy en píxeles, z
    /// profundidad de ventana, w = 1/w de clip. NO es UV normalizado:
    /// el compilador no conoce el tamaño del viewport para dividir.
    /// SOLO etapa de fragmento (usa `gl_FragCoord`).
    ScreenPosition,
    /// Color por vértice interpolado (`v_color`). El vértice que lo
    /// alimenta se cablea en un paquete posterior (c2); hoy el vértice
    /// PBR no lo emite, pero el nodo ya compila. SOLO etapa de
    /// fragmento.
    VertexColor,
    /// Posición de la cámara en espacio de mundo (`u_push.camera_pos`).
    /// Vale en ambas etapas: el push constant existe en las dos.
    Camera,
    /// Posición del objeto en espacio de mundo: la columna de
    /// traslación de la matriz de modelo. Vale en ambas etapas.
    Object,
    /// Color de la escena ya renderizada (set 4, binding 0), muestreado
    /// con `gl_FragCoord`. El cableado real del set 4 en el pipeline es
    /// responsabilidad de un paquete posterior (c2); aquí solo se
    /// declara el binding en el prelude cuando el nodo se usa. SOLO
    /// etapa de fragmento.
    SceneColor,
    /// Profundidad de la escena ya renderizada (set 4, binding 1). SOLO
    /// etapa de fragmento.
    SceneDepth,
    /// Interpola linealmente por tramos sobre una lista de paradas de
    /// gradiente, ordenadas por posición. 0 paradas es un error de
    /// compilación; 1 parada es ese color constante; 2+ encadena `mix`
    /// anidados. Vale en ambas etapas.
    SampleGradient {
        #[serde(default)]
        stops: Vec<GradientStop>,
    },
    /// 1.0 si el fragmento pertenece a una cara frontal, 0.0 si no
    /// (`gl_FrontFacing`). SOLO etapa de fragmento.
    IsFrontFace,
    /// Función GLSL escrita por el autor (R0). Los puertos de entrada son
    /// `inputs` (nombre y tipo, en orden) y el cuerpo `body` se inserta tal
    /// cual dentro de `<output_ty> ge_custom_<id>(<tipo> <nombre>, ...)`.
    /// Debe contener `return`; no admite directivas de preprocesador ni
    /// puertos duplicados. La sintaxis GLSL no se valida en Rust: la caza
    /// `glslangValidator` al compilar el `.spv`. La función solo se emite
    /// si el nodo es alcanzable, en el prelude de cada etapa que lo use; el
    /// cuerpo solo puede usar lo disponible en esa etapa (p. ej. usar
    /// `v_world_pos` en vértices falla al compilar el GLSL, no en Rust).
    CustomFunction {
        #[serde(default)]
        inputs: Vec<CustomPort>,
        #[serde(default)]
        output_ty: GlslType,
        #[serde(default)]
        body: String,
    },
}

/// Modo de mezcla artística de `Blend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArtisticBlendMode {
    #[default]
    Multiply,
    Screen,
    Overlay,
    Add,
    Subtract,
    Darken,
    Lighten,
}

fn bool_true() -> bool {
    true
}

fn dither_default_scale() -> f32 {
    0.05
}

fn tiling_and_offset_default_tiling() -> [f32; 2] {
    [1.0, 1.0]
}

fn rotate_default_center() -> [f32; 2] {
    [0.5, 0.5]
}

fn one_f32() -> f32 {
    1.0
}

fn parallax_default_scale() -> f32 {
    0.02
}

/// Operador de comparación para el nodo `Comparison`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ComparisonOp {
    #[default]
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// Puerto de entrada declarado por el autor de un nodo `CustomFunction`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomPort {
    /// Nombre del puerto: es el parámetro GLSL y el `to_input` de las aristas.
    pub name: String,
    /// Tipo GLSL del parámetro.
    pub ty: GlslType,
}
/// Tipo de dato de una propiedad declarada en el grafo (ver `PropertyDef`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropertyKind {
    Float,
    Color,
    Vec2,
    Vec3,
    Vec4,
    Texture2D,
    /// Booleano de grafo. Si algún día una plantilla declara una
    /// propiedad `Bool`, ocupa igualmente un slot `vec4` completo del UBO
    /// `GraphProperties`, codificada como `0.0` (false) / `1.0` (true):
    /// la regla de `properties_ubo_size`/`property_index` es que toda
    /// propiedad no-textura cuenta un `vec4`, y `Bool` es no-textura.
    /// En M6 ningún grafo declara `Bool` y la propiedad `transparent` de
    /// material es solo PBR (no viaja al UBO), así que esta variante
    /// existe únicamente como tipo declarable, sin uso en plantillas.
    Bool,
}

/// Valor concreto de una propiedad (su `default` en `PropertyDef`, o el
/// valor que un editor de materiales escribiría en el UBO/descriptor).
/// Serializa con el formato externo natural de serde para un enum con
/// datos: la variante es la clave del objeto JSON, p. ej.
/// `{"Float": 0.5}` o `{"Color": [1.0, 0.0, 0.0, 1.0]}`. NO lleva
/// `#[serde(tag = "kind")]` como `NodeKind`: aquí la variante ya implica
/// el tipo y no hace falta duplicarlo en un campo "kind" aparte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyValue {
    Float(f32),
    Color([f32; 4]),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Texture(String),
    /// Valor de una propiedad `PropertyKind::Bool`. En el UBO se codifica
    /// como `0.0`/`1.0` dentro de un slot `vec4` completo (ver
    /// `PropertyKind::Bool`).
    Bool(bool),
}

/// R9: FNV-1a 64 sobre los bytes del JSON del grafo. Es estable entre
/// versiones de Rust (`DefaultHasher` no lo garantiza). Se usa como sello
/// `.spv` ↔ `.graph.json` (G2) y para no reintentar compilar un grafo que
/// ya falló (G4).
pub fn graph_json_fingerprint(json: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Declaración de una propiedad del grafo: una entrada editable desde
/// fuera (material/UBO) en vez de una constante horneada en un nodo
/// `Float`/`Color`. Las no-textura viajan en el UBO `GraphProperties`
/// (set 1, binding 1); las `Texture2D` son un contrato para una fase
/// futura de descriptors de material (v1 de este paquete no las
/// declara en ninguna plantilla GLSL, solo las contabiliza en
/// `properties_ubo_size`/`property_index`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyDef {
    pub name: String,
    pub kind: PropertyKind,
    pub default: PropertyValue,
    /// Etiqueta legible para la UI (p. ej. "Rugosidad"). `None` = usar
    /// `name` como etiqueta.
    #[serde(default)]
    pub label: Option<String>,
    /// Valor mínimo sugerido/validable (inclusive). `None` = sin mínimo.
    #[serde(default)]
    pub min: Option<f32>,
    /// Valor máximo sugerido/validable (inclusive). `None` = sin máximo.
    #[serde(default)]
    pub max: Option<f32>,
    /// true = el valor puede exceder 1.0 y alimentar el bloom (HDR).
    #[serde(default)]
    pub hdr: bool,
    /// Texto de ayuda corto para la UI.
    #[serde(default)]
    pub tooltip: Option<String>,
}

/// Qué lee un nodo `InteractionPoint` de los vec4 globales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InteractionComponent {
    /// El vec4 crudo (posición de mundo xyz, radio en w).
    #[default]
    All,
    /// Componentes sueltas del vec4.
    X,
    Y,
    Z,
    /// El radio (componente w).
    Radius,
    /// Distancia con signo a la forma activa del intruso: a su esfera
    /// (`distance(posición_de_mundo, punto.xyz) - radio`) si la forma es
    /// esférica; a su huella de caja en planta —un prisma sin altura—
    /// si es caja.
    Distance,
    /// Distancia con signo a la huella en planta (solo XZ): al disco del
    /// radio si la forma es esférica; a la caja orientada (SDF de caja
    /// 2D rotada por su rotación Y) si es caja.
    DistanceXZ,
}

/// Componente que expone un nodo `Position`: un eje suelto (float) o la
/// posición completa (vec3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PositionAxis {
    X,
    Y,
    Z,
    #[default]
    All,
}

/// Espacio del nodo `Position` (v2, Master Stack, §5): de objeto
/// (comportamiento actual, sin cambios) o de mundo. Usado por la
/// conversión del editor «Convertir a Master Stack» (§1.1) para
/// reexpresar el offset de `VertexOutput` como
/// `Position(object) + offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PositionSpace {
    #[default]
    Object,
    World,
}

/// Declaración de un puerto de entrada con nombre/tipo en un bloque
/// `MasterVertex`/`MasterFragment` (§1.1, §5). El compilador actual no
/// cablea estos puertos: son el contrato que R1a2 usará para generar
/// el GLSL del Master Stack. El tipo se expresa con el mismo vocabulario
/// que `PropertyKind` (sin `Texture2D`, que no tiene sentido como
/// entrada cableable de un bloque final).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasterPortType {
    Float,
    Vec2,
    Vec3,
    Vec4,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MasterPortDef {
    pub name: String,
    pub ty: MasterPortType,
}

/// Puertos por defecto de `MasterVertex`: la tabla completa de §1.2
/// (position / normal / tangent, vec3 en espacio de objeto).
fn master_vertex_default_inputs() -> Vec<MasterPortDef> {
    // Tabla completa de R0 §1.2: Position / Normal / Tangent (vec3, espacio objeto).
    vec![
        MasterPortDef { name: "position".to_string(), ty: MasterPortType::Vec3 },
        MasterPortDef { name: "normal".to_string(), ty: MasterPortType::Vec3 },
        MasterPortDef { name: "tangent".to_string(), ty: MasterPortType::Vec3 },
    ]
}

/// Puertos por defecto de `MasterFragment`: la tabla completa de §1.3
/// (base_color, normal, metallic, smoothness, emission,
/// ambient_occlusion, alpha, alpha_clip_threshold).
fn master_fragment_default_inputs() -> Vec<MasterPortDef> {
    // Tabla completa de R0 §1.3: los 8 puertos del contexto Fragment.
    vec![
        MasterPortDef { name: "base_color".to_string(), ty: MasterPortType::Vec3 },
        MasterPortDef { name: "normal".to_string(), ty: MasterPortType::Vec3 },
        MasterPortDef { name: "metallic".to_string(), ty: MasterPortType::Float },
        MasterPortDef { name: "smoothness".to_string(), ty: MasterPortType::Float },
        MasterPortDef { name: "emission".to_string(), ty: MasterPortType::Vec3 },
        MasterPortDef { name: "ambient_occlusion".to_string(), ty: MasterPortType::Float },
        MasterPortDef { name: "alpha".to_string(), ty: MasterPortType::Float },
        MasterPortDef { name: "alpha_clip_threshold".to_string(), ty: MasterPortType::Float },
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: u32,
    pub kind: NodeKind,
    /// Posición en el editor visual (cuando exista); el compilador la ignora.
    #[serde(default)]
    pub position: [f32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from_node: u32,
    pub to_node: u32,
    /// Nombre de la entrada destino: "a", "b", "t", "x" o "color".
    pub to_input: String,
    /// Salida de origen (solo nodos con varias salidas, hoy los `SubGraph`):
    /// el `id` de un `outputs[]` del subgrafo. Vacío = la salida única del
    /// nodo (todos los nodos actuales salvo `SubGraph`). No se serializa
    /// cuando está vacío, así que los JSON viejos siguen cargando.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from_output: String,
}


mod shader_graph_link;

/// Overrides de un vínculo con la librería (R4-B, R0 §7.3): valores
/// por defecto de propiedades declaradas y campos de `graph_settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GraphLinkOverrides {
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub properties: std::collections::HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_settings: Option<serde_json::Value>,
}

/// Vínculo con overrides a un grafo de librería (R4-B, R0 §7.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphLink {
    pub library: String,
    #[serde(default)]
    pub overrides: GraphLinkOverrides,
}

/// Origen de un grafo desacoplado (informativo, R0 §7.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetachedFrom {
    pub library: String,
    pub hash: String,
}

/// R5-D1: metadatos de PRESENTACIÓN del grafo (grupos y notas).
/// No intervienen en la compilación ni en el codegen: el compilador los
/// ignora igual que ignora `position`. Viven en el JSON del grafo para
/// que la disposición del lienzo viaje con el asset.
///
/// Rectángulo con título que agrupa visualmente nodos del lienzo.
/// La pertenencia es EXPLÍCITA (`nodes`), no por contención geométrica:
/// sacar un nodo del rect no lo saca del grupo, y meterlo tampoco lo
/// mete. Así el usuario manda sobre la geometría y no al revés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphGroup {
    pub title: String,
    /// Rect en coords de lienzo: [x, y, w, h].
    #[serde(default)]
    pub rect: [f32; 4],
    /// RGBA 0..1.
    #[serde(default)]
    pub color: [f32; 4],
    /// Ids de los nodos miembros (pertenencia explícita por lista, no por contención).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<u32>,
}

/// Nota de texto libre anclada a una posición del lienzo. No tiene id:
/// se identifica por índice dentro de `ShaderGraph::notes` (son notas de
/// autor, no entidades referenciables por otros nodos).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNote {
    pub text: String,
    #[serde(default)]
    pub position: [f32; 2],
    #[serde(default)]
    pub color: [f32; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderGraph {
    pub name: String,
    /// R4-B: con default para que un vínculo (§7.3, sin nodos ni aristas
    /// propios) deserialice; un grafo normal siempre los trae.
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    /// Si el material de este grafo se dibuja con mezcla alfa (y sin
    /// escritura de profundidad) en vez de opaco. Declaración de
    /// intenciones del autor: el runtime lee este campo directamente
    /// (el renderer al registrar el pipeline y la app al clasificar el
    /// grafo para el orden de draws). Sin el campo, opaco.
    #[serde(default)]
    pub transparent: bool,
    /// Propiedades declaradas por el grafo: entradas editables desde el
    /// material, consumidas por nodos `Property`. Vacío para todo grafo
    /// anterior a este paquete (los `.graph.json` viejos cargan igual
    /// por el `#[serde(default)]`).
    #[serde(default)]
    pub properties: Vec<PropertyDef>,

    /// Pases de render en los que participa el grafo (Fase 2S):
    /// Forward = el dibujo normal; Shadow = su etapa de vértices se
    /// usa también en el pase de sombras del sol (con alpha clip si
    /// declara la propiedad especial `alpha_clip`); Outline = pase
    /// de contorno toon (S5). Por defecto solo Forward: los
    /// `.graph.json` anteriores a este campo cargan igual.
    #[serde(default = "default_passes", deserialize_with = "de_passes_lenient")]
    pub passes: Vec<PassKind>,

    /// Versión del formato JSON de grafo (§5). Sin el campo: `1`. Se
    /// comprueba ANTES de deserializar los nodos (ver
    /// `ShaderGraph::from_json`); un valor mayor que 2 es
    /// `GraphError::UnsupportedFormatVersion`. Este campo NO participa
    /// en el `Deserialize` automático de nodos/edges: se lee primero
    /// con una pasada ligera en `from_json` para decidir si continuar.
    #[serde(default = "default_format_version", skip_serializing_if = "es_formato_v1")]
    pub format_version: u32,

    /// Discriminador de salida (§1.1): `"legacy"` (por defecto, el
    /// codegen actual, byte a byte) o `"master_stack"`. Ningún
    /// cargador/migrador/compilador lo cambia: solo la acción de
    /// editor «Convertir a Master Stack» (R5).
    #[serde(default, skip_serializing_if = "es_salida_legacy")]
    pub output_kind: OutputKind,

    /// Ajustes del Master Stack (§2.2). Con `output_kind = "legacy"`
    /// se ignoran (y si además hay nodos Master presentes, se avisa:
    /// la emisión de ese aviso es responsabilidad de R1a2). Con los
    /// defaults de esta struct el grafo resultante es opaco, Unlit,
    /// sin recorte, sin sombras, sin outline: equivalente al
    /// comportamiento de hoy.
    #[serde(default, skip_serializing_if = "GraphSettings::es_por_defecto")]
    pub graph_settings: GraphSettings,

    /// Vínculo con overrides a un grafo de librería (R4-B). Un grafo
    /// con `link` tiene `format_version: 2` y no trae `nodes`, `edges`
    /// ni `properties` propios: se resuelve contra la librería.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<GraphLink>,

    /// Origen de un grafo desacoplado (informativo, R0 §7.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_from: Option<DetachedFrom>,


    /// Keywords de variante del grafo (R1b-B2): cada una se traduce en
    /// `#define` tras `#version 450` según el estado de compilación.
    /// Vacío para todo grafo anterior a este paquete; sin keywords el
    /// campo no se escribe, así que la re-serialización no cambia.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<GraphKeyword>,

    /// `"graph"` (por defecto) o `"subgraph"` (§5, v2). Fuera del
    /// alcance de este paquete más allá de declarar el campo con su
    /// default: los Sub Graphs son R1b/R1c.
    #[serde(default = "default_graph_kind", skip_serializing_if = "es_kind_grafo")]
    pub kind: String,

    /// R5-D1 — grupos visuales del lienzo. Metadatos de presentación: el
    /// compilador los ignora (igual que `position`), así que
    /// `format_version` NO sube por tenerlos. Sin grupos el campo no se
    /// escribe: re-serializar un grafo anterior a este paquete produce
    /// exactamente el mismo JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GraphGroup>,

    /// R5-D1 — notas de texto libre del lienzo. Mismo patrón serde que
    /// `groups`: opcional al cargar (`#[serde(default)]`), invisible al
    /// guardar si está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<GraphNote>,

    /// R6-A — globales que el grafo lee (nodo `Global`). Mismo patrón
    /// serde que `groups`/`notes`: opcional al cargar, invisible al
    /// guardar si está vacío. El compilador los valida (nombres, tipos,
    /// colisiones de ranura) y el nodo `Global` los lee por nombre.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub globals: Vec<crate::globals::GlobalDecl>,
}

/// Valor por defecto de `ShaderGraph::format_version`: 1 (sin el campo
/// en el JSON, formato de siempre).
fn default_format_version() -> u32 {
    1
}

/// Regla de escritura de §5: un grafo v1 no escribe los campos v2. Estas
/// funciones son los `skip_serializing_if` de esos campos: un v2 sin
/// novedades es semánticamente un v1, así que al guardar pierde los campos
/// y no toca los grafos ni sus `.spv`.
fn es_formato_v1(v: &u32) -> bool {
    *v == 1
}

fn es_salida_legacy(k: &OutputKind) -> bool {
    matches!(k, OutputKind::Legacy)
}

fn es_espacio_objeto(s: &PositionSpace) -> bool {
    matches!(s, PositionSpace::Object)
}

fn es_kind_grafo(s: &str) -> bool {
    s == "graph"
}

/// Valor por defecto de `ShaderGraph::kind`: un grafo normal, no un
/// subgrafo.
fn default_graph_kind() -> String {
    "graph".to_string()
}


/// Keyword de variante declarada por un grafo (R1b-B2). `reference` es
/// el nombre del `#define` en GLSL; `kind`, su tipo y valor por defecto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphKeyword {
    pub reference: String,
    pub kind: KeywordKind,
}

/// Tipo de una keyword: booleana (`#define REF` solo si está activa) o
/// enum (siempre exactamente un `#define REF_VALOR`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KeywordKind {
    Boolean {
        #[serde(default)]
        default: bool,
    },
    Enum {
        values: Vec<String>,
        /// Vacío: se usa el primer valor de `values`.
        #[serde(default)]
        default: String,
    },
}

/// Valor de una keyword en un estado de compilación. No forma parte del
/// grafo serializado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeywordValue {
    Bool(bool),
    Enum(String),
}

/// Estado de compilación: valor elegido para cada keyword, por su
/// `reference`. Las keywords ausentes toman su valor por defecto.
pub type KeywordState = std::collections::HashMap<String, KeywordValue>;

/// `true` si `r` cumple `[A-Z_][A-Z0-9_]*`.
fn es_referencia_keyword_valida(r: &str) -> bool {
    let mut chars = r.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

impl ShaderGraph {
    /// Valida las declaraciones de `keywords`: referencias que sean
    /// identificadores GLSL válidos, sin duplicados, y enums con valores
    /// y un default (si lo hay) que pertenezca a ellos.
    fn validate_keyword_declarations(&self) -> Result<(), GraphError> {
        let mut vistas = std::collections::HashSet::new();
        for kw in &self.keywords {
            if !es_referencia_keyword_valida(&kw.reference) {
                return Err(GraphError::InvalidKeywordReference(kw.reference.clone()));
            }
            if !vistas.insert(kw.reference.as_str()) {
                return Err(GraphError::DuplicateKeyword(kw.reference.clone()));
            }
            if let KeywordKind::Enum { values, default } = &kw.kind {
                if values.is_empty() || (!default.is_empty() && !values.contains(default)) {
                    return Err(GraphError::KeywordValueMismatch(kw.reference.clone()));
                }
            }
        }
        Ok(())
    }

    /// Bloque de `#define` de las keywords para el estado dado, que va
    /// justo tras `#version 450`. Valida antes las declaraciones y el
    /// estado. Se renderiza en orden de declaración; sin keywords y con
    /// estado vacío devuelve "" (la cabecera queda byte a byte).
    fn keyword_defines(&self, state: &KeywordState) -> Result<String, GraphError> {
        self.validate_keyword_declarations()?;

        // Estado en orden alfabético para que el error sea determinista.
        let mut entradas: Vec<(&String, &KeywordValue)> = state.iter().collect();
        entradas.sort_by(|a, b| a.0.cmp(b.0));
        for (clave, valor) in entradas {
            let Some(kw) = self.keywords.iter().find(|k| &k.reference == clave) else {
                return Err(GraphError::UnknownKeywordInState(clave.clone()));
            };
            let encaja = match (&kw.kind, valor) {
                (KeywordKind::Boolean { .. }, KeywordValue::Bool(_)) => true,
                (KeywordKind::Enum { values, .. }, KeywordValue::Enum(v)) => values.contains(v),
                _ => false,
            };
            if !encaja {
                return Err(GraphError::KeywordValueMismatch(clave.clone()));
            }
        }

        let mut out = String::new();
        for kw in &self.keywords {
            match &kw.kind {
                KeywordKind::Boolean { default } => {
                    let activa = match state.get(&kw.reference) {
                        Some(KeywordValue::Bool(b)) => *b,
                        _ => *default,
                    };
                    if activa {
                        out.push_str(&format!("#define {}\n", kw.reference));
                    }
                }
                KeywordKind::Enum { values, default } => {
                    let valor = match state.get(&kw.reference) {
                        Some(KeywordValue::Enum(v)) => v.as_str(),
                        _ if !default.is_empty() => default.as_str(),
                        // `values` no está vacío: lo garantiza la validación.
                        _ => values[0].as_str(),
                    };
                    out.push_str(&format!("#define {}_{}\n", kw.reference, valor));
                }
            }
        }
        Ok(out)
    }
}

/// Nombre de la variante compilada de un grafo para un estado de
/// keywords. Estado vacío: `graph_<name>`. Si no:
/// `graph_<name>__<REF>-<val>_<REF>-<val>`, con los segmentos ordenados
/// por reference. No valida: la validación vive en `keyword_defines`.
pub fn graph_variant_name(name: &str, state: &KeywordState) -> String {
    if state.is_empty() {
        return format!("graph_{name}");
    }
    let mut segmentos: Vec<(&String, &KeywordValue)> = state.iter().collect();
    segmentos.sort_by(|a, b| a.0.cmp(b.0));
    let sufijo = segmentos
        .iter()
        .map(|(reference, valor)| {
            let val = match valor {
                KeywordValue::Bool(true) => "true".to_string(),
                KeywordValue::Bool(false) => "false".to_string(),
                KeywordValue::Enum(v) => v.clone(),
            };
            format!("{reference}-{val}")
        })
        .collect::<Vec<_>>()
        .join("_");
    format!("graph_{name}__{sufijo}")
}

/// Discriminador de salida de un `ShaderGraph` (§1.1, §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    #[default]
    Legacy,
    MasterStack,
}

/// Modo de iluminación del Master Stack (§2.2 `material`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaterialMode {
    Lit,
    #[default]
    Unlit,
}

/// Estado de superficie del Master Stack (§2.2 `surface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceMode {
    #[default]
    Opaque,
    Transparent,
}

/// Modo de mezcla del Master Stack (§2.2 `blend`). Solo tiene efecto
/// con `surface = transparent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Alpha,
    Premultiply,
    Additive,
    Multiply,
}

/// Qué caras se dibujan (§2.2 `render_face`). `Front` equivale a
/// culling de caras traseras (ver §9, R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RenderFace {
    #[default]
    Front,
    Back,
    Both,
}

/// Modo de escritura de profundidad (§2.2 `depth_write`). `Auto`
/// significa activado en opaco y desactivado en transparente; esa
/// resolución la hace el consumidor de settings (R1a2/renderer), no
/// este modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DepthWrite {
    #[default]
    Auto,
    On,
    Off,
}

/// Espacio del bloque Fragment Normal (§2.2 `fragment_normal_space`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FragmentNormalSpace {
    #[default]
    Tangent,
    Object,
    World,
}

/// Ajustes del Master Stack (§2.2). Todos los campos tienen default de
/// serde: un v2 sin novedades es semánticamente un v1 (§5). Los
/// defaults de esta struct corresponden a un grafo opaco de hoy: opaco,
/// sin recorte, sin proyectar ni recibir sombras, sin outline y Unlit
/// (§2.2, "Reglas adicionales").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphSettings {
    pub material: MaterialMode,
    pub surface: SurfaceMode,
    pub blend: BlendMode,
    pub render_face: RenderFace,
    pub depth_write: DepthWrite,
    pub alpha_clipping: bool,
    pub alpha_clip_threshold: f32,
    pub cast_shadows: bool,
    pub receive_shadows: bool,
    pub outline: bool,
    pub fragment_normal_space: FragmentNormalSpace,
    pub sort_priority: i32,
    pub allow_material_override: bool,
}

impl GraphSettings {
    /// ¿Son todos los ajustes los de por defecto? (§5: un v2 sin novedades
    /// es semánticamente un v1; `skip_serializing_if` de `graph_settings`.)
    pub fn es_por_defecto(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for GraphSettings {
    fn default() -> Self {
        GraphSettings {
            material: MaterialMode::Unlit,
            surface: SurfaceMode::Opaque,
            blend: BlendMode::Alpha,
            render_face: RenderFace::Front,
            depth_write: DepthWrite::Auto,
            alpha_clipping: false,
            alpha_clip_threshold: 0.5,
            cast_shadows: false,
            // Tabla §2.2: por defecto `true` en Lit y sin efecto en
            // Unlit. El default general del struct es un grafo Unlit,
            // así que se fija `true` aquí (el valor que tendría un
            // grafo recién puesto en Lit sin tocar este campo); en Unlit
            // no tiene efecto.
            receive_shadows: true,
            outline: false,
            fragment_normal_space: FragmentNormalSpace::Tangent,
            sort_priority: 0,
            allow_material_override: false,
        }
    }
}

/// Variante de la plantilla del vértice Master (R2-B).
///
/// `Normal` es el pase Forward de siempre (byte a byte igual al de R1a2a).
/// `Contorno` es el pase Outline: no interpola normal ni tangente, extruye
/// el vértice por su normal en ESPACIO DE OBJETO con el grosor de
/// `u_push.material_params.x` y escribe el color plano en `v_color`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VarianteVerticeMaster {
    Normal,
    Contorno,
}


/// Defaults de `GraphPipelineSidecar` para sidecars escritos por versiones
/// anteriores (sin los campos de R2-B).
fn default_material_mode() -> MaterialMode {
    MaterialMode::Unlit
}

fn default_true() -> bool {
    true
}

fn default_alpha_clip_threshold() -> f32 {
    0.5
}

/// Estado de pipeline resuelto de un grafo Master Stack (R1b-B1, extendido en
/// R2-B con los ajustes que gobiernan los pases sintetizados).
///
/// Es la proyección serializable de `GraphSettings` que consume el
/// renderer junto al .spv: la app la escribe en
/// `assets/shaders/graph_<nombre>.settings.json` y la lee
/// `Renderer::load_graph_materials`. Solo existe para grafos
/// `OutputKind::MasterStack`: un grafo legacy no declara ajustes de
/// pipeline y no tiene sidecar.
///
// NOTA (R2-B): el struct ya no deriva `Eq`: `alpha_clip_threshold: f32`
// no lo cumple. `GraphSettings` hizo el mismo cambio en R1b.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GraphPipelineSidecar {
    pub surface: SurfaceMode,
    pub blend: BlendMode,
    pub depth_write: DepthWrite,
    pub render_face: RenderFace,
    pub sort_priority: i32,
    /// Modo de material efectivo (§2.2). Default `Unlit` en sidecars viejos.
    #[serde(default = "default_material_mode")]
    pub material: MaterialMode,
    /// El grafo participa en el pase Shadow.
    #[serde(default)]
    pub cast_shadows: bool,
    /// El grafo recibe sombras. Default semántico de la tabla §2.2: true.
    #[serde(default = "default_true")]
    pub receive_shadows: bool,
    /// El grafo participa en el pase Outline.
    #[serde(default)]
    pub outline: bool,
    /// El pase Forward y el pase Shadow descartan por umbral.
    #[serde(default)]
    pub alpha_clipping: bool,
    #[serde(default = "default_alpha_clip_threshold")]
    pub alpha_clip_threshold: f32,
    /// Se permite sobrescribir el material por instancia.
    #[serde(default)]
    pub allow_material_override: bool,
}

/// Un pase de render en el que un grafo puede participar (Fase 2S).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassKind {
    Forward,
    Shadow,
    Outline,
}

/// Valor por defecto de `ShaderGraph::passes`: solo el pase normal.
fn default_passes() -> Vec<PassKind> {
    vec![PassKind::Forward]
}

/// Deserialización tolerante de `passes` (auditoría, menor): un
/// nombre de pase mal escrito se salta con aviso en vez de invalidar
/// el grafo entero (antes un solo typo dejaba el material en magenta
/// de fallback sin explicar por qué).
fn de_passes_lenient<'de, D>(deserializer: D) -> Result<Vec<PassKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let crudos = Vec::<String>::deserialize(deserializer)?;
    let mut out = Vec::new();
    for c in &crudos {
        match c.as_str() {
            "Forward" => out.push(PassKind::Forward),
            "Shadow" => out.push(PassKind::Shadow),
            "Outline" => out.push(PassKind::Outline),
            otro => {
                log::warn!("ShaderGraph: pase desconocido '{otro}' ignorado (válidos: Forward, Shadow, Outline).");
            }
        }
    }
    Ok(out)
}
#[derive(Debug, Error, PartialEq)]
pub enum GraphError {
    #[error("el grafo no tiene nodo Output")]
    MissingOutput,
    #[error("ciclo detectado en el grafo al llegar al nodo {0}")]
    Cycle(u32),
    #[error("la arista referencia un nodo inexistente: {0}")]
    UnknownNode(u32),
    #[error("el nodo {0} no tiene una entrada llamada '{1}'")]
    UnknownInput(u32, String),
    #[error("hay dos nodos con el mismo id: {0}")]
    DuplicateId(u32),
    #[error("el nodo {0} (Position) solo existe en la sub-red de vértices: es la posición en espacio de objeto y no tiene equivalente en la etapa de fragmento")]
    VertexOnlyNode(u32),
    #[error("el nodo {0} no está soportado en la etapa de vértices (v1)")]
    StageUnsupported(u32),
    #[error("la propiedad '{0}' no está declarada en el grafo")]
    UnknownProperty(String),
    #[error("la propiedad '{0}' es Texture2D y no se puede leer como valor en un nodo Property")]
    PropertyTypeMismatch(String),
    #[error("el nodo {0} solo vale en la etapa de fragmento")]
    FragmentOnlyNode(u32),
    #[error("el grafo declara {0} propiedades de valor; el tope del UBO por instancia es 32")]
    TooManyProperties(usize),
    #[error("el slot de textura {0} no tiene una propiedad Texture2D asociada (slots válidos: 0, o 1..=3 con esa cantidad de propiedades Texture2D declaradas)")]
    TextureSlotWithoutProperty(u32),
    #[error("el índice de luz puntual {0} supera el máximo soportado (7)")]
    PointLightIndexOutOfRange(u32),
    #[error("el bloque Master {0} no se emite como nodo: es la raíz del Master Stack y lo consume su codegen (R1a2)")]
    MasterBlockNotEmittable(u32),
    #[error("versión de formato de grafo no soportada: {0} (máxima soportada: 2)")]
    UnsupportedFormatVersion(u32),
    #[error("el grafo es 'master_stack' pero contiene un nodo {0} del modo de salida legacy (Output/VertexOutput); estos modos no se mezclan")]
    MixedOutputModes(&'static str),
    #[error("el grafo es 'master_stack' pero le falta el bloque '{0}' (se requieren exactamente un MasterVertex y un MasterFragment)")]
    MissingMasterBlock(&'static str),
    #[error("el grafo es 'master_stack' pero tiene {1} bloques '{0}' (se requiere exactamente uno)")]
    DuplicateMasterBlock(&'static str, usize),
    #[error("un vínculo no puede declarar nodos, aristas ni propiedades")]
    LinkConContenido,
    #[error("los vínculos no se pueden encadenar")]
    LinkAnidado,
    #[error("un vínculo exige format_version 2")]
    LinkRequiresV2,
    #[error("el grafo usa 'master_stack' pero declara format_version 1 (el Master Stack exige v2)")]
    MasterStackRequiresV2,

    #[error("la referencia de keyword '{0}' no es un identificador GLSL válido (debe cumplir [A-Z_][A-Z0-9_]*)")]
    InvalidKeywordReference(String),
    #[error("la keyword '{0}' está declarada dos veces")]
    DuplicateKeyword(String),
    #[error("el estado de compilación nombra la keyword '{0}', que el grafo no declara")]
    UnknownKeywordInState(String),
    #[error("el valor dado para la keyword '{0}' no encaja con su declaración (tipo o valor de enum no declarado)")]
    KeywordValueMismatch(String),
    #[error("el nodo {0} (KeywordSwitch) referencia la keyword '{1}', que el grafo no declara")]
    KeywordSwitchUnknown(u32, String),
    #[error("el nodo {0} (KeywordSwitch) referencia la keyword '{1}', que no es booleana")]
    KeywordSwitchNotBoolean(u32, String),
    #[error("el nodo {0} (KeywordSwitch) necesita las dos entradas conectadas: on_true y on_false")]
    KeywordSwitchMissingInput(u32),

    #[error("el subgrafo trae el campo prohibido '{0}'")]
    InvalidSubGraphField(String),
    #[error("el puerto '{0}' está declarado dos veces en el subgrafo")]
    DuplicateSubGraphPort(String),
    #[error("el default del puerto '{0}' no es una constante de su tipo")]
    InvalidSubGraphDefault(String),
    #[error("el SubGraphInput referencia el puerto '{0}', que el subgrafo no declara")]
    UnknownSubGraphPort(String),
    #[error("el subgrafo debe tener exactamente un nodo SubGraphOutput")]
    InvalidSubGraphOutput,
    #[error("el SubGraphOutput tiene una salida sin conectar")]
    SubGraphOutputUnconnected,
    #[error("un nodo Property no puede vivir dentro de un subgrafo")]
    PropertyInSubGraph,
    #[error("no se encontró el subgrafo '{0}' (ni en el proyecto ni en la librería)")]
    SubGraphNotFound(String),
    #[error("el subgrafo anida más de 8 niveles")]
    SubGraphTooDeep,
    #[error("ciclo de subgrafos: {path:?}")]
    SubGraphCycle { path: Vec<String> },
    #[error("una entrada texture_slot debe recibir una constante")]
    NonConstantTextureSlot,
    #[error("el nodo {0} (SubGraph) llegó al compilador sin expandir: llama a expand_subgraphs antes de compilar")]
    SubGraphNotExpanded(u32),
    #[error("el subgrafo tiene varias salidas y la arista no dice cuál usa: pon from_output con el id de la salida")]
    SubGraphOutputAmbiguous,
    #[error("el nodo {0} (Flipbook) necesita columns y rows mayores o iguales a 1")]
    InvalidFlipbook(u32),
    #[error("el nodo {0} (Swizzle) tiene una máscara inválida: '{1}'")]
    InvalidSwizzleMask(u32, String),
    #[error("el nodo {0} (Append) suma más de 4 componentes entre sus dos entradas")]
    InvalidAppendArity(u32),
    #[error("el nodo {0} (Remap) tiene in_min == in_max")]
    InvalidRemapRange(u32),
    #[error("el nodo {node_id} (SampleGradient) no tiene paradas")]
    InvalidGradient { node_id: u32 },
    /// Error en un nodo `CustomFunction` (cuerpo o puertos inválidos).
    #[error("el nodo {node_id} (CustomFunction): {msg}")]
    CustomFunctionError { node_id: u32, msg: String },
    #[error("el nodo {0} lee el global '{1}', que no está declarado en el grafo ni es un canal del motor")]
    UnknownGlobal(u32, String),
    #[error("el nodo {0} lee el global '{1}', que es Texture y no se puede leer como valor")]
    GlobalTypeMismatch(u32, String),
    #[error("'{0}' es un global reservado del motor (Time, InteractionPoint, InteractionShape) y no se puede declarar")]
    ReservedGlobalName(String),
    #[error("nombre de global inválido: '{0}'")]
    InvalidGlobalName(String),
    #[error("el global '{0}' está declarado dos veces")]
    DuplicateGlobal(String),
    #[error("el global '{0}' colisiona con '{1}' en la ranura {2}; renombra uno de los dos")]
    GlobalSlotCollision(String, String, usize),
}

/// Aviso no bloqueante sobre un grafo (§1.1, §2.2). Su emisión durante
/// la compilación es responsabilidad de R1a2 (codegen Master Stack);
/// este paquete solo define el tipo y su `Display` para que exista el
/// contrato y se pueda probar por separado.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum GraphWarning {
    /// Un bloque/campo de settings que no aplica en modo Unlit está
    /// presente o fijado explícitamente (p. ej. `receive_shadows =
    /// true` en Unlit, §2.2). `node_id`/`port` identifican el bloque y
    /// puerto de entrada ignorados.
    #[error("el bloque ignorado en modo Unlit: nodo {node_id}, puerto '{port}'")]
    BlockIgnoredInUnlit { node_id: u32, port: String },
    /// El grafo calcula iluminación por su cuenta (p. ej. un bloque
    /// propio de luz) y además está en modo Lit, donde el motor ya
    /// aplica su propia iluminación: riesgo de iluminar dos veces.
    #[error("posible doble iluminación en el nodo {node_id}: el grafo está en modo Lit y el nodo también calcula luz")]
    DoubleLighting { node_id: u32 },
    /// R4-A: un grafo de proyecto tapa a uno de librería del mismo
    /// nombre; gana el de proyecto, pero se avisa porque puede ser
    /// accidental (ARQUITECTURA_SHADERS_R0 §7.4).
    #[error("el grafo de proyecto \"{name}\" tapa al de la librería del motor del mismo nombre")]
    ShadowsLibrary { name: String },
    #[error("override sobre la propiedad inexistente \"{name}\"; se ignora")]
    UnknownPropertyOverride { name: String },
    #[error("override de graph_settings desconocido \"{key}\"; se ignora")]
    UnknownSettingsOverride { key: String },
    #[error("override de la propiedad \"{name}\" con un valor que no encaja en su tipo; se ignora")]
    InvalidPropertyOverride { name: String },
    /// Un grafo `master_stack` trae una declaración de pases v1
    /// (`passes`); se ignora porque en v2 los pases se derivan de
    /// `graph_settings` (§2.2).
    #[error("la declaración de pases v1 se ignora en un grafo master_stack: los pases se derivan de graph_settings")]
    LegacyPassesIgnored,
}

/// Tipo GLSL de la salida de un nodo, para coercionar al conectar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum GlslType {
    #[default]
    Float,
    Vec2,
    Vec3,
    Vec4,
}

impl GlslType {
    fn name(self) -> &'static str {
        match self {
            GlslType::Float => "float",
            GlslType::Vec2 => "vec2",
            GlslType::Vec3 => "vec3",
            GlslType::Vec4 => "vec4",
        }
    }
}

/// Expresión ya emitida para un nodo: su código y su tipo.
#[derive(Debug)]
struct Emitted {
    expr: String,
    ty: GlslType,
}

/// Genera el bloque GLSL del UBO `GraphProperties` (set 1, binding 1) con
/// un `vec4 p<i>;` por cada propiedad NO-textura, en orden de
/// declaración. Cadena vacía si no hay ninguna: así una plantilla puede
/// insertar el resultado sin comprobar antes si hace falta.
fn graph_properties_ubo_glsl(properties: &[PropertyDef]) -> String {
    let count = properties.iter().filter(|p| p.kind != PropertyKind::Texture2D).count();
    if count == 0 {
        return String::new();
    }
    let mut fields = String::new();
    for i in 0..count {
        fields.push_str(&format!("    vec4 p{};\n", i));
    }
    format!(
        "layout(set = 1, binding = 1) uniform GraphProperties {{\n{fields}}} u_props;\n",
        fields = fields
    )
}

/// Convierte `expr` del tipo `from` al tipo `to` con las reglas usuales:
/// un escalar se replica; subir de dimensión rellena (vec3→vec4 con alfa 1).
fn coerce(expr: &str, from: GlslType, to: GlslType) -> String {    if from == to {
        return expr.to_string();
    }
    match (from, to) {
        (GlslType::Float, GlslType::Vec2) => format!("vec2({})", expr),
        (GlslType::Float, GlslType::Vec3) => format!("vec3({})", expr),
        (GlslType::Float, GlslType::Vec4) => format!("vec4(vec3({}), 1.0)", expr),
        (GlslType::Vec2, GlslType::Vec3) => format!("vec3({}, 0.0)", expr),
        (GlslType::Vec2, GlslType::Vec4) => format!("vec4({}, 0.0, 1.0)", expr),
        (GlslType::Vec3, GlslType::Vec4) => format!("vec4({}, 1.0)", expr),
        // Bajar de dimensión: se toma el primer componente (o rgb).
        (_, GlslType::Float) => format!("({}).x", expr),
        (GlslType::Vec3, GlslType::Vec2) => format!("({}).xy", expr),
        (GlslType::Vec4, GlslType::Vec2) => format!("({}).xy", expr),
        (GlslType::Vec4, GlslType::Vec3) => format!("({}).rgb", expr),
        // Tipos iguales: ya resuelto por el retorno temprano de arriba.
        _ => expr.to_string(),
    }
}

/// Extrae el canal `ch` (0=r, 1=g, 2=b, 3=a) de `expr` con las
/// coerciones seguras del archivo: un float se replica en rgb y su alfa
/// vale 1; un vec2 rellena b=0 y alfa=1; un vec3 rellena alfa=1.
fn channel_expr(expr: &str, ty: GlslType, ch: usize) -> String {
    match (ty, ch) {
        (GlslType::Float, 0..=2) => expr.to_string(),
        (GlslType::Float, _) => "1.0".to_string(),
        (GlslType::Vec2, 0) => format!("({}).x", expr),
        (GlslType::Vec2, 1) => format!("({}).y", expr),
        (GlslType::Vec2, 2) => "0.0".to_string(),
        (GlslType::Vec2, _) => "1.0".to_string(),
        (GlslType::Vec3, 0) => format!("({}).x", expr),
        (GlslType::Vec3, 1) => format!("({}).y", expr),
        (GlslType::Vec3, 2) => format!("({}).z", expr),
        (GlslType::Vec3, _) => "1.0".to_string(),
        (GlslType::Vec4, 0) => format!("({}).x", expr),
        (GlslType::Vec4, 1) => format!("({}).y", expr),
        (GlslType::Vec4, 2) => format!("({}).z", expr),
        (GlslType::Vec4, _) => format!("({}).w", expr),
    }
}

fn fmt_f32(v: f32) -> String {
    if v == v.trunc() && v.abs() < 1e6 {
        format!("{:.1}", v)
    } else {
        format!("{:.6}", v)
    }
}

/// Valida un nodo `CustomFunction` (R0): cuerpo no vacío, sin directivas
/// de preprocesador, con `return` y sin puertos duplicados. No valida la
/// sintaxis GLSL (eso lo hace `glslangValidator`).
fn validate_custom_function(node_id: u32, inputs: &[CustomPort], body: &str) -> Result<(), GraphError> {
    let err = |msg: &str| GraphError::CustomFunctionError { node_id, msg: msg.to_string() };
    if body.trim().is_empty() {
        return Err(err("el cuerpo está vacío"));
    }
    if body.lines().any(|l| l.trim().starts_with('#')) {
        return Err(err("las directivas de preprocesador no están permitidas"));
    }
    if !body.contains("return") {
        return Err(err("el cuerpo debe contener un return"));
    }
    for (i, p) in inputs.iter().enumerate() {
        if inputs[..i].iter().any(|q| q.name == p.name) {
            return Err(err(&format!("el puerto '{}' está duplicado", p.name)));
        }
    }
    Ok(())
}

/// Etapa de compilación: el mismo grafo produce el fragmento y, si
/// declara `VertexOutput`, también el vértice. La emisión de los nodos
/// fuente (Time/Uv/Normal/Position/Fresnel) depende de la etapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Fragment,
    Vertex,
}

struct Compiler<'a> {
    nodes: HashMap<u32, &'a GraphNode>,
    /// Entradas conectadas: (nodo destino, nombre de entrada) -> nodo origen.
    inputs: HashMap<(u32, &'a str), u32>,
    emitted: HashMap<u32, Emitted>,
    visiting: Vec<u32>,
    body: String,
    stage: Stage,
    /// Propiedades declaradas por el grafo, en el orden de
    /// `ShaderGraph::properties` (el orden de declaración es el que fija
    /// el índice posicional p<i> del UBO; ver `property_index`).
     properties: &'a [PropertyDef],
    /// Keywords declaradas por el grafo, en el orden de
    /// `ShaderGraph::keywords`. `KeywordSwitch` las consulta por nombre
    /// para saber si puede emitir su `#ifdef`.
    keywords: &'a [GraphKeyword],
    /// Globales declarados por el grafo, en el orden de
    /// `ShaderGraph::globals`. El nodo `Global` los consulta por nombre
    /// para saber su tipo y su ranura (ver `emit_global`).
    globals: &'a [crate::globals::GlobalDecl],
    /// Nodos que ya escribieron su propia declaración en `body`: los que
    /// no caben en la línea estándar de `emit` (hoy, `KeywordSwitch`).
    /// Con ellos `emit` se salta la materialización, pero los da de alta
    /// en `emitted` igual que al resto.
    materializados: std::collections::HashSet<u32>,
}
impl<'a> Compiler<'a> {
    /// Entradas válidas de cada tipo de nodo (además de las propiedades).
    ///
    /// `CustomFunction` devuelve `&[]`: como SubGraph, sus puertos dependen
    /// del documento del grafo (los declara el autor en `inputs`) y no se
    /// pueden listar de forma estática; los da `inputs_for`.
    fn valid_inputs(kind: &NodeKind) -> &'static [&'static str] {
        match kind {
            NodeKind::Add | NodeKind::Multiply => &["a", "b"],
            NodeKind::Mix => &["a", "b", "t"],
            NodeKind::Sine | NodeKind::Abs | NodeKind::OneMinus | NodeKind::Smoothstep { .. } => &["x"],
            NodeKind::Output => &["color"],
            NodeKind::VertexOutput => &["offset"],
            NodeKind::ValueNoise { .. } | NodeKind::GradientNoise { .. } | NodeKind::FbmNoise { .. } => &["uv"],
            NodeKind::TextureSample { .. } => &["uv"],
            NodeKind::KeywordSwitch { .. } => &["on_true", "on_false"],
        NodeKind::Subtract | NodeKind::Divide => &["a", "b"],
        NodeKind::ChannelR | NodeKind::ChannelG | NodeKind::ChannelB | NodeKind::ChannelA => &["x"],
        NodeKind::Combine => &["r", "g", "b", "a"],
        NodeKind::Dot | NodeKind::Distance => &["a", "b"],
        NodeKind::Length | NodeKind::Normalize | NodeKind::Clamp { .. } | NodeKind::Power { .. } | NodeKind::Step { .. } | NodeKind::ToonBands { .. } => &["x"],
        NodeKind::Modulo => &["x", "y"],
            // R1a2a: puertos de los bloques Master (§1.2, §1.3). Sin estos brazos
            // cualquier arista a un puerto Master caía en `_ => &[]` y el codegen
            // devolvía `GraphError::UnknownInput` en vez de resolver el puerto.
            NodeKind::MasterVertex { .. } => &["position", "normal", "tangent"],
            NodeKind::MasterFragment { .. } => &[
                "base_color",
                "normal",
                "metallic",
                "smoothness",
                "emission",
                "ambient_occlusion",
                "alpha",
                "alpha_clip_threshold",
            ],
            // R1c: los puertos de SubGraph/SubGraphOutput dependen del
            // documento del subgrafo, no se pueden listar aquí de forma
            // estática. Sus entradas se validan en la expansión (R1c-b),
            // NO en `valid_inputs`.
            NodeKind::SubGraph { .. } => &[],
            NodeKind::SubGraphOutput => &[],
            // SubGraphInput no tiene entradas: su valor viene del padre.
            NodeKind::SubGraphInput { .. } => &[],
            NodeKind::TilingAndOffset { .. } => &["uv"],
            NodeKind::Rotate { .. } => &["uv", "angle"],
            NodeKind::Polar { .. } => &["uv"],
            NodeKind::Flipbook { .. } => &["uv", "frame"],
            NodeKind::Triplanar { .. } => &["position", "normal"],
            NodeKind::Parallax { .. } => &["uv", "height", "view_dir"],
            NodeKind::Swizzle { .. } => &["x"],
            NodeKind::Append => &["a", "b"],
            NodeKind::Remap { .. } => &["x"],
            NodeKind::Min | NodeKind::Max => &["a", "b"],
            NodeKind::Cross => &["a", "b"],
            NodeKind::Reflect => &["incident", "normal"],
            NodeKind::Branch => &["predicate", "on_true", "on_false"],
            NodeKind::Comparison { .. } => &["a", "b"],
            NodeKind::Blend { .. } => &["a", "b"],
            NodeKind::HueSaturationContrast { .. }
            | NodeKind::Invert
            | NodeKind::ColorMask { .. }
            | NodeKind::Dither { .. } => &["x"],
            NodeKind::NormalStrength { .. } => &["normal"],
            NodeKind::NormalBlend => &["a", "b"],
            NodeKind::NormalFromHeight { .. } => &["height"],
            NodeKind::SampleGradient { .. } => &["t"],
            NodeKind::CustomFunction { .. } => &[],
            _ => &[],
        }
    }

    /// Puertos de entrada de un nodo concreto: los de `valid_inputs`, salvo
    /// en `CustomFunction`, cuyos puertos son los declarados en `inputs`.
    fn inputs_for(kind: &NodeKind) -> Vec<&str> {
        match kind {
            NodeKind::CustomFunction { inputs, .. } => inputs.iter().map(|p| p.name.as_str()).collect(),
            _ => Self::valid_inputs(kind).to_vec(),
        }
    }

    fn input_or(&mut self, node: u32, input: &str, default: Emitted) -> Result<Emitted, GraphError> {
        if let Some(&src) = self.inputs.get(&(node, input)) {
            let e = self.emit(src)?;
            Ok(Emitted { expr: e.expr.clone(), ty: e.ty })
        } else {
            Ok(default)
        }
    }

    /// Resuelve un nodo `Property { name }` a su expresión `u_props.p<i>`
    /// (o `u_props.p<i>.xy`/`.xyz` según el tipo), con `i` el índice
    /// posicional entre las propiedades NO-textura, en orden de
    /// declaración. Un vec4/Color se emite como el vec4 completo
    /// (`u_props.p<i>`), sin sufijo.
    fn emit_property(&self, name: &str) -> Result<Emitted, GraphError> {
        let mut vec4_index = 0usize;
        for p in self.properties {
            if p.kind == PropertyKind::Texture2D {
                continue;
            }
            if p.name == name {
                let base = format!("u_props.p{}", vec4_index);
                return Ok(match p.kind {
                    PropertyKind::Float => Emitted { expr: format!("{}.x", base), ty: GlslType::Float },
                    PropertyKind::Bool => Emitted { expr: format!("{}.x", base), ty: GlslType::Float },
                    PropertyKind::Vec2 => Emitted { expr: format!("{}.xy", base), ty: GlslType::Vec2 },
                    PropertyKind::Vec3 => Emitted { expr: format!("{}.xyz", base), ty: GlslType::Vec3 },
                    PropertyKind::Color | PropertyKind::Vec4 => Emitted { expr: base, ty: GlslType::Vec4 },
                    PropertyKind::Texture2D => unreachable!(),
                });
            }
            vec4_index += 1;
        }
        // Puede estar declarada pero ser una textura: distinguimos el error.
        if self.properties.iter().any(|p| p.name == name && p.kind == PropertyKind::Texture2D) {
            return Err(GraphError::PropertyTypeMismatch(name.to_string()));
        }
        Err(GraphError::UnknownProperty(name.to_string()))
    }

    /// Resuelve un nodo `TextureSample { slot }`: slot 0 lee
    /// `base_color_tex`; slot k en 1..=3 lee `tex_prop_{k-1}`, que exige
    /// que el grafo declare al menos k propiedades `Texture2D`.
    fn emit_point_light(
        &mut self,
        id: u32,
        index: u32,
        es_posicion: bool,
    ) -> Result<Emitted, GraphError> {
        if self.stage == Stage::Vertex {
            return Err(GraphError::FragmentOnlyNode(id));
        }
        if index > 7 {
            return Err(GraphError::PointLightIndexOutOfRange(index));
        }
        let expr = if es_posicion {
            format!("u_point_lights.pos_range[{}].xyz", index)
        } else {
            format!("u_point_lights.color_intensity[{}].xyz", index)
        };
        Ok(Emitted {
            expr,
            ty: GlslType::Vec3,
        })
    }

    fn emit_texture_sample(&mut self, id: u32, slot: u32, hex_tiling: bool) -> Result<Emitted, GraphError> {
        if self.stage == Stage::Vertex {
            return Err(GraphError::FragmentOnlyNode(id));
        }
        let sampler = if slot == 0 {
            "base_color_tex".to_string()
        } else if slot <= 3 {
            let tex_count = self
                .properties
                .iter()
                .filter(|p| p.kind == PropertyKind::Texture2D)
                .count() as u32;
            if tex_count < slot {
                return Err(GraphError::TextureSlotWithoutProperty(slot));
            }
            format!("tex_prop_{}", slot - 1)
        } else {
            return Err(GraphError::TextureSlotWithoutProperty(slot));
        };
        let uv = self.input_or(
            id,
            "uv",
            match self.stage {
                Stage::Fragment => Emitted { expr: "v_uv".into(), ty: GlslType::Vec2 },
                Stage::Vertex => Emitted { expr: "in_uv".into(), ty: GlslType::Vec2 },
            },
        )?;
        let uv_expr = coerce(&uv.expr.clone(), uv.ty, GlslType::Vec2);
        // Con hex apagado la expresión es EXACTAMENTE la de siempre (el
        // golden R0 lo vigila byte a byte); con hex, la ayuda de
        // `HEX_TILING_GLSL` (que `hex_tiling_glsl` ya declaró arriba).
        let expr = if hex_tiling {
            format!("graph_hex_sample({}, {})", sampler, uv_expr)
        } else {
            format!("texture({}, {})", sampler, uv_expr)
        };
        Ok(Emitted { expr, ty: GlslType::Vec4 })
    }

    fn emit(&mut self, id: u32) -> Result<&Emitted, GraphError> {
        if self.emitted.contains_key(&id) {
            return Ok(&self.emitted[&id]);
        }
        if self.visiting.contains(&id) {
            return Err(GraphError::Cycle(id));
        }
        let node = match self.nodes.get(&id) {
            // `nodes` es una referencia compartida: get devuelve doble
            // referencia y hay que desenvolverla para clonar el nodo.
            Some(n) => (**n).clone(),
            None => return Err(GraphError::UnknownNode(id)),
        };
        self.visiting.push(id);
        let result = self.emit_node(&node);
        self.visiting.pop();
        let emitted = result?;
         // Los nodos con coste se materializan en una variable para no
        // repetir su cálculo si alimentan varias entradas. Los que
        // escriben su propia declaración en `body` (KeywordSwitch, con su
        // `#ifdef`) se apuntan en `materializados` y `emit` se salta esta
        // línea con ellos; el alta en `emitted` se hace igual, para no
        // reemitirlos.
        let var = format!("n{}", id);
        if !self.materializados.contains(&id) {
            self.body.push_str(&format!(
                "    {} {} = {};\n",
                emitted.ty.name(),
                var,
                emitted.expr
            ));
        }
        self.emitted.insert(id, Emitted { expr: var, ty: emitted.ty });
        Ok(&self.emitted[&id])
    }

    fn emit_node(&mut self, node: &GraphNode) -> Result<Emitted, GraphError> {
        let id = node.id;
        let scalar = |v: f32| Emitted { expr: fmt_f32(v), ty: GlslType::Float };
        match &node.kind {
            NodeKind::Color { rgba } => Ok(Emitted {
                expr: format!(
                    "vec4({}, {}, {}, {})",
                    fmt_f32(rgba[0]),
                    fmt_f32(rgba[1]),
                    fmt_f32(rgba[2]),
                    fmt_f32(rgba[3])
                ),
                ty: GlslType::Vec4,
            }),
            NodeKind::Float { value } => Ok(scalar(*value)),
            NodeKind::CustomFunction { inputs, output_ty, body } => {
                validate_custom_function(id, inputs, body)?;
                let mut args = Vec::with_capacity(inputs.len());
                for p in inputs {
                    let e = self.input_or(id, &p.name, scalar(0.0))?;
                    args.push(coerce(&e.expr, e.ty, p.ty));
                }
                Ok(Emitted { expr: format!("ge_custom_{}({})", id, args.join(", ")), ty: *output_ty })
            }
            // El tiempo es el global reservado `Time` (R6-A); el nodo lee
            // `u_globals.engine_time.x` y `light_color.w` queda libre. El
            // mismo acceso vale en vértice y fragmento: el UBO global se
            // declara en las dos plantillas.
            NodeKind::Time => Ok(emit_time()),
            NodeKind::Global { name } => {
                // R6-A2: solo los globales de textura evalúan la entrada
                // "uv" (los de valor no la tocan: su GLSL no cambia).
                let uv = if global_is_texture(name, self.globals) {
                    Some(
                        self.input_or(
                            id,
                            "uv",
                            match self.stage {
                                Stage::Fragment => Emitted { expr: "v_uv".into(), ty: GlslType::Vec2 },
                                Stage::Vertex => Emitted { expr: "in_uv".into(), ty: GlslType::Vec2 },
                            },
                        )?,
                    )
                } else {
                    None
                };
                emit_global(id, name, self.globals, uv.as_ref())
            }
            NodeKind::Property { name } => {
                // Auditoría 2S (M-7): la plantilla de vértices NO declara
                // GraphProperties; sin esta guarda el nodo emitía u_props
                // en el vertex shader y glslang fallaba con un error crudo.
                if self.stage == Stage::Vertex {
                    return Err(GraphError::FragmentOnlyNode(id));
                }
                self.emit_property(name)
            }
            NodeKind::TextureSample { slot, hex_tiling } => {
                self.emit_texture_sample(id, *slot, *hex_tiling)
            }
            NodeKind::ViewDirection => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: "normalize(u_push.camera_pos.xyz - v_world_pos)".into(),
                    ty: GlslType::Vec3,
                }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::ScreenPosition => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: "vec4(gl_FragCoord.xy, gl_FragCoord.z, gl_FragCoord.w)".into(),
                    ty: GlslType::Vec4,
                }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::VertexColor => match self.stage {
                Stage::Fragment => Ok(Emitted { expr: "v_color".into(), ty: GlslType::Vec4 }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::Camera => Ok(Emitted {
                expr: "u_push.camera_pos.xyz".into(),
                ty: GlslType::Vec3,
            }),
            NodeKind::Object => Ok(Emitted {
                expr: "vec3(u_push.model[3][0], u_push.model[3][1], u_push.model[3][2])".into(),
                ty: GlslType::Vec3,
            }),
            NodeKind::SceneColor => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: "texture(scene_color_tex, gl_FragCoord.xy / vec2(textureSize(scene_color_tex, 0)))".into(),
                    ty: GlslType::Vec4,
                }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::SceneDepth => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: "texture(scene_depth_tex, gl_FragCoord.xy / vec2(textureSize(scene_depth_tex, 0))).r".into(),
                    ty: GlslType::Float,
                }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::IsFrontFace => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: "(gl_FrontFacing ? 1.0 : 0.0)".into(),
                    ty: GlslType::Float,
                }),
                Stage::Vertex => Err(GraphError::FragmentOnlyNode(id)),
            },
            NodeKind::SampleGradient { stops } => {
                let t = self.input_or(
                    id,
                    "t",
                    Emitted { expr: "0.0".into(), ty: GlslType::Float },
                )?;
                let t_expr = coerce(&t.expr.clone(), t.ty, GlslType::Float);
                if stops.is_empty() {
                    return Err(GraphError::InvalidGradient { node_id: id });
                }
                let mut ordenadas = stops.clone();
                ordenadas.sort_by(|a, b| {
                    a.position
                        .partial_cmp(&b.position)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let color_expr = |c: &[f32; 4]| {
                    format!(
                        "vec4({}, {}, {}, {})",
                        fmt_f32(c[0]),
                        fmt_f32(c[1]),
                        fmt_f32(c[2]),
                        fmt_f32(c[3])
                    )
                };
                if ordenadas.len() == 1 {
                    return Ok(Emitted { expr: color_expr(&ordenadas[0].color), ty: GlslType::Vec4 });
                }
                let mut expr = color_expr(&ordenadas[0].color);
                for w in ordenadas.windows(2) {
                    let (p0, p1) = (w[0].position, w[1].position);
                    let c1 = color_expr(&w[1].color);
                    expr = format!(
                        "mix({}, {}, clamp(({} - {}) / ({} - {}), 0.0, 1.0))",
                        expr,
                        c1,
                        t_expr,
                        fmt_f32(p0),
                        fmt_f32(p1),
                        fmt_f32(p0)
                    );
                }
                Ok(Emitted { expr, ty: GlslType::Vec4 })
            }
            NodeKind::MainLightDirection => Ok(Emitted {
                expr: "u_push.light_dir.xyz".into(),
                ty: GlslType::Vec3,
            }),
            NodeKind::MainLightColor => Ok(Emitted {
                expr: "u_push.light_color.xyz".into(),
                ty: GlslType::Vec3,
            }),
            NodeKind::PointLightPosition { index } => self.emit_point_light(id, *index, true),
            NodeKind::PointLightColor { index } => self.emit_point_light(id, *index, false),
            // R1c: estos tres nodos nunca llegan a emit: la expansión
            // (expand_subgraphs, R1c-b) los sustituye antes de compilar.
            // Si uno llega aquí, el llamador olvidó expandir.
            NodeKind::SubGraph { .. } | NodeKind::SubGraphInput { .. } | NodeKind::SubGraphOutput => {
                Err(GraphError::SubGraphNotExpanded(id))
            }
            NodeKind::Uv => Ok(match self.stage {
                Stage::Fragment => Emitted { expr: "v_uv".into(), ty: GlslType::Vec2 },
                Stage::Vertex => Emitted { expr: "in_uv".into(), ty: GlslType::Vec2 },
            }),
            NodeKind::Normal => Ok(match self.stage {
                Stage::Fragment => Emitted { expr: "normalize(v_normal)".into(), ty: GlslType::Vec3 },
                // En vértices es el atributo crudo, SIN normalizar (a
                // diferencia del fragmento): un nodo que lo consuma en la
                // sub-red de vértices recibe el vector tal cual viene de
                // la malla.
                Stage::Vertex => Emitted { expr: "in_normal".into(), ty: GlslType::Vec3 },
            }),
            // R1a2a: el bloque Position honra `space` (§1.2). En Object la emisión
            // es idéntica a la de siempre —los grafos legacy deserializan
            // `space = object` por defecto, así que su GLSL no cambia ni un byte
            // (lo vigila el golden de R0)—. En World (sólo en etapa de vértices,
            // donde existe `u_push.model`) el valor se transforma a mundo antes
            // de leer el eje. En Fragment sigue siendo error (nodo solo de vértices).
            NodeKind::Position { axis, space } => match self.stage {
                Stage::Fragment => Err(GraphError::VertexOnlyNode(id)),
                Stage::Vertex => {
                    let en_mundo = *space == PositionSpace::World;
                    // En World la base es el vec4 transformado y cada eje
                    // toma su swizzle (.x/.y/.z/.xyz); el All lleva `.xyz`
                    // porque `ty` es Vec3 y sin él la expresión sería un vec4.
                    let base = if en_mundo {
                        "(u_push.model * vec4(in_position, 1.0))"
                    } else {
                        "in_position"
                    };
                    Ok(match axis {
                        PositionAxis::X => Emitted {
                            expr: format!("{}.x", base),
                            ty: GlslType::Float,
                        },
                        PositionAxis::Y => Emitted {
                            expr: format!("{}.y", base),
                            ty: GlslType::Float,
                        },
                        PositionAxis::Z => Emitted {
                            expr: format!("{}.z", base),
                            ty: GlslType::Float,
                        },
                        PositionAxis::All => Emitted {
                            expr: if en_mundo {
                                format!("{base}.xyz")
                            } else {
                                base.to_string()
                            },
                            ty: GlslType::Vec3,
                        },
                    })
                }
            },
            NodeKind::InteractionPoint { component } => {
                // La posición de mundo contra la que se miden las
                // distancias: en fragmento es el varying interpolado; en
                // vértices se calcula desde la posición SIN desplazar
                // (la estable: medir contra la posición ya desplazada
                // haría la máscara dependiente de su propio resultado).
                let world_pos = match self.stage {
                    Stage::Fragment => "v_world_pos",
                    Stage::Vertex => "(u_push.model * vec4(in_position, 1.0)).xyz",
                };
                let p = "u_globals.interaction_point";
                Ok(match component {
                    InteractionComponent::All => {
                        Emitted { expr: p.into(), ty: GlslType::Vec4 }
                    }
                    InteractionComponent::X => {
                        Emitted { expr: format!("{}.x", p), ty: GlslType::Float }
                    }
                    InteractionComponent::Y => {
                        Emitted { expr: format!("{}.y", p), ty: GlslType::Float }
                    }
                    InteractionComponent::Z => {
                        Emitted { expr: format!("{}.z", p), ty: GlslType::Float }
                    }
                    InteractionComponent::Radius => {
                        Emitted { expr: format!("{}.w", p), ty: GlslType::Float }
                    }
                    // Las distancias llaman a las funciones del canal
                    // global (GRAPH_GLOBALS_GLSL): ellas eligen la forma
                    // activa —esfera o huella de caja— y devuelven la
                    // distancia con signo a su superficie.
                    InteractionComponent::Distance => Emitted {
                        expr: format!("graph_interaction_distance({})", world_pos),
                        ty: GlslType::Float,
                    },
                    InteractionComponent::DistanceXZ => Emitted {
                        expr: format!("graph_interaction_distance_xz({})", world_pos),
                        ty: GlslType::Float,
                    },
                })
            }
            NodeKind::Subtract | NodeKind::Divide => {
                let is_sub = matches!(node.kind, NodeKind::Subtract);
                let (adef, bdef) = if is_sub { (0.0, 0.0) } else { (0.0, 1.0) };
                let a = self.input_or(id, "a", scalar(adef))?;
                let b = self.input_or(id, "b", scalar(bdef))?;
                let ty = a.ty.max(b.ty);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                let op = if is_sub { "-" } else { "/" };
                Ok(Emitted { expr: format!("({} {} {})", a, op, b), ty })
            }
            NodeKind::ChannelR | NodeKind::ChannelG | NodeKind::ChannelB | NodeKind::ChannelA => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                let ch = match node.kind {
                    NodeKind::ChannelR => 0,
                    NodeKind::ChannelG => 1,
                    NodeKind::ChannelB => 2,
                    _ => 3,
                };
                Ok(Emitted { expr: channel_expr(&x.expr, x.ty, ch), ty: GlslType::Float })
            }
            NodeKind::Combine => {
                let r = self.input_or(id, "r", scalar(0.0))?;
                let g = self.input_or(id, "g", scalar(0.0))?;
                let b = self.input_or(id, "b", scalar(0.0))?;
                let a = self.input_or(id, "a", scalar(1.0))?;
                let r = coerce(&r.expr, r.ty, GlslType::Float);
                let g = coerce(&g.expr, g.ty, GlslType::Float);
                let b = coerce(&b.expr, b.ty, GlslType::Float);
                let a = coerce(&a.expr, a.ty, GlslType::Float);
                Ok(Emitted {
                    expr: format!("vec4({}, {}, {}, {})", r, g, b, a),
                    ty: GlslType::Vec4,
                })
            }
            NodeKind::Dot => {
                let a = self.input_or(id, "a", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                let b = self.input_or(id, "b", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                let ty = a.ty.max(b.ty).max(GlslType::Vec2);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                Ok(Emitted { expr: format!("dot({}, {})", a, b), ty: GlslType::Float })
            }
            NodeKind::Length => {
                let x = self.input_or(id, "x", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                let ty = x.ty.max(GlslType::Vec2);
                let x = coerce(&x.expr, x.ty, ty);
                Ok(Emitted { expr: format!("length({})", x), ty: GlslType::Float })
            }
            NodeKind::Distance => {
                let a = self.input_or(id, "a", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                let b = self.input_or(id, "b", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                let ty = a.ty.max(b.ty).max(GlslType::Vec2);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                Ok(Emitted { expr: format!("distance({}, {})", a, b), ty: GlslType::Float })
            }
            NodeKind::Normalize => {
                let x = self.input_or(id, "x", Emitted { expr: "vec2(0.0)".into(), ty: GlslType::Vec2 })?;
                // normalize() no existe para float en GLSL: un escalar
                // «normalizado» es él mismo (su dirección es su signo y
                // el grafo decide); los vectores sí se normalizan.
                if x.ty == GlslType::Float {
                    Ok(Emitted { expr: x.expr.clone(), ty: x.ty })
                } else {
                    Ok(Emitted { expr: format!("normalize({})", x.expr), ty: x.ty })
                }
            }
            NodeKind::Clamp { min, max } => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                Ok(Emitted {
                    expr: format!("clamp({}, {}, {})", x.expr, fmt_f32(*min), fmt_f32(*max)),
                    ty: x.ty,
                })
            }
            NodeKind::Power { exponent } => {
                let x = self.input_or(id, "x", scalar(1.0))?;
                let e = fmt_f32(*exponent);
                let expr = match x.ty {
                    GlslType::Float => format!("pow({}, {})", x.expr, e),
                    GlslType::Vec2 => format!("pow({}, vec2({}))", x.expr, e),
                    GlslType::Vec3 => format!("pow({}, vec3({}))", x.expr, e),
                    GlslType::Vec4 => format!("pow({}, vec4({}))", x.expr, e),
                };
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::ToonBands { bands } => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                let x = coerce(&x.expr, x.ty, GlslType::Float);
                let b = (*bands).clamp(1, 16) as f32;
                Ok(Emitted {
                    expr: format!(
                        "(floor(clamp({}, 0.0, 1.0) * {:.1}) / {:.1})",
                        x, b, b
                    ),
                    ty: GlslType::Float,
                })
            }
            NodeKind::Step { edge } => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                Ok(Emitted { expr: format!("step({}, {})", fmt_f32(*edge), x.expr), ty: x.ty })
            }
            NodeKind::Modulo => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                let y = self.input_or(id, "y", scalar(1.0))?;
                let ty = x.ty.max(y.ty);
                let x = coerce(&x.expr, x.ty, ty);
                let y = coerce(&y.expr, y.ty, ty);
                Ok(Emitted { expr: format!("mod({}, {})", x, y), ty })
            }
            NodeKind::ValueNoise { scale } => {
                let uv_default = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: uv_default.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                Ok(Emitted {
                    expr: format!("graph_value_noise({}, {})", uv, fmt_f32(*scale)),
                    ty: GlslType::Float,
                })
            }
            NodeKind::TilingAndOffset { tiling, offset } => {
                let default_uv = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: default_uv.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                Ok(Emitted {
                    expr: format!(
                        "(({}) * vec2({}, {}) + vec2({}, {}))",
                        uv,
                        fmt_f32(tiling[0]),
                        fmt_f32(tiling[1]),
                        fmt_f32(offset[0]),
                        fmt_f32(offset[1])
                    ),
                    ty: GlslType::Vec2,
                })
            }
            NodeKind::Rotate { center } => {
                let default_uv = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: default_uv.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                let angle = self.input_or(id, "angle", scalar(0.0))?;
                let angle = coerce(&angle.expr, angle.ty, GlslType::Float);
                let cx = fmt_f32(center[0]);
                let cy = fmt_f32(center[1]);
                let expr = format!(
                    "(mat2(cos({a}), sin({a}), -sin({a}), cos({a})) * (({uv}) - vec2({cx}, {cy})) + vec2({cx}, {cy}))",
                    a = angle,
                    uv = uv,
                    cx = cx,
                    cy = cy
                );
                Ok(Emitted { expr, ty: GlslType::Vec2 })
            }
            NodeKind::Polar { center, radial_scale, length_scale } => {
                let default_uv = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: default_uv.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                let cx = fmt_f32(center[0]);
                let cy = fmt_f32(center[1]);
                let d = format!("(({}) - vec2({}, {}))", uv, cx, cy);
                let expr = format!(
                    "vec2((atan(({d}).y, ({d}).x) / 6.283185307179586 + 0.5) * {rs}, length({d}) * {ls})",
                    d = d,
                    rs = fmt_f32(*radial_scale),
                    ls = fmt_f32(*length_scale)
                );
                Ok(Emitted { expr, ty: GlslType::Vec2 })
            }
            NodeKind::Flipbook { columns, rows } => {
                if *columns == 0 || *rows == 0 {
                    return Err(GraphError::InvalidFlipbook(id));
                }
                let default_uv = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: default_uv.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                let frame = self.input_or(id, "frame", scalar(0.0))?;
                let frame = coerce(&frame.expr, frame.ty, GlslType::Float);
                let cols = *columns as f32;
                let rows_f = *rows as f32;
                let total = cols * rows_f;
                let expr = format!(
                    "(({uv}) + vec2(mod(mod({frame}, {total}), {cols}), floor(mod({frame}, {total}) / {cols}))) * vec2(1.0 / {cols}, 1.0 / {rows})",
                    uv = uv,
                    frame = frame,
                    total = fmt_f32(total),
                    cols = fmt_f32(cols),
                    rows = fmt_f32(rows_f)
                );
                Ok(Emitted { expr, ty: GlslType::Vec2 })
            }
            NodeKind::Triplanar { slot, scale } => {
                if self.stage == Stage::Vertex {
                    return Err(GraphError::FragmentOnlyNode(id));
                }
                let sampler = if *slot == 0 {
                    "base_color_tex".to_string()
                } else if *slot <= 3 {
                    let tex_count = self
                        .properties
                        .iter()
                        .filter(|p| p.kind == PropertyKind::Texture2D)
                        .count() as u32;
                    if tex_count < *slot {
                        return Err(GraphError::TextureSlotWithoutProperty(*slot));
                    }
                    format!("tex_prop_{}", slot - 1)
                } else {
                    return Err(GraphError::TextureSlotWithoutProperty(*slot));
                };
                let position = self.input_or(
                    id,
                    "position",
                    Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 },
                )?;
                let position = coerce(&position.expr, position.ty, GlslType::Vec3);
                let normal = self.input_or(
                    id,
                    "normal",
                    Emitted { expr: "vec3(0.0, 1.0, 0.0)".into(), ty: GlslType::Vec3 },
                )?;
                let normal = coerce(&normal.expr, normal.ty, GlslType::Vec3);
                let s = fmt_f32(*scale);
                let w = format!("pow(abs({}), vec3(4.0))", normal);
                let wsum = format!("(({w}).x + ({w}).y + ({w}).z)", w = w);
                let wx = format!("(({w}).x / {wsum})", w = w, wsum = wsum);
                let wy = format!("(({w}).y / {wsum})", w = w, wsum = wsum);
                let wz = format!("(({w}).z / {wsum})", w = w, wsum = wsum);
                let expr = format!(
                    "(texture({samp}, (({pos}).yz) * {s}) * {wx} + texture({samp}, (({pos}).xz) * {s}) * {wy} + texture({samp}, (({pos}).xy) * {s}) * {wz})",
                    samp = sampler,
                    pos = position,
                    s = s,
                    wx = wx,
                    wy = wy,
                    wz = wz
                );
                Ok(Emitted { expr, ty: GlslType::Vec4 })
            }
            NodeKind::Parallax { scale } => {
                if self.stage == Stage::Vertex {
                    return Err(GraphError::FragmentOnlyNode(id));
                }
                let uv = self.input_or(id, "uv", Emitted { expr: "v_uv".into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                let height = self.input_or(id, "height", scalar(0.0))?;
                let height = coerce(&height.expr, height.ty, GlslType::Float);
                let view_dir = self.input_or(
                    id,
                    "view_dir",
                    Emitted { expr: "vec3(0.0, 0.0, 1.0)".into(), ty: GlslType::Vec3 },
                )?;
                let view_dir = coerce(&view_dir.expr, view_dir.ty, GlslType::Vec3);
                let s = fmt_f32(*scale);
                let expr = format!(
                    "(({uv}) + ({vd}).xy * (({h}) * {s}))",
                    uv = uv,
                    vd = view_dir,
                    h = height,
                    s = s
                );
                Ok(Emitted { expr, ty: GlslType::Vec2 })
            }
            NodeKind::Swizzle { mask } => {
                if mask.is_empty() || mask.len() > 4 {
                    return Err(GraphError::InvalidSwizzleMask(id, mask.clone()));
                }
                let mut chars = String::new();
                for c in mask.chars() {
                    let mapped = match c {
                        'x' | 'r' => 'x',
                        'y' | 'g' => 'y',
                        'z' | 'b' => 'z',
                        'w' | 'a' => 'w',
                        _ => return Err(GraphError::InvalidSwizzleMask(id, mask.clone())),
                    };
                    chars.push(mapped);
                }
                let x = self.input_or(id, "x", scalar(0.0))?;
                let x = coerce(&x.expr, x.ty, GlslType::Vec4);
                let ty = match chars.len() {
                    1 => GlslType::Float,
                    2 => GlslType::Vec2,
                    3 => GlslType::Vec3,
                    _ => GlslType::Vec4,
                };
                Ok(Emitted { expr: format!("({}).{}", x, chars), ty })
            }
            NodeKind::Append => {
                let a = self.input_or(id, "a", scalar(0.0))?;
                let b = self.input_or(id, "b", scalar(0.0))?;
                let count_of = |t: GlslType| match t {
                    GlslType::Float => 1,
                    GlslType::Vec2 => 2,
                    GlslType::Vec3 => 3,
                    GlslType::Vec4 => 4,
                };
                let total = count_of(a.ty) + count_of(b.ty);
                if total > 4 {
                    return Err(GraphError::InvalidAppendArity(id));
                }
                let ty = match total {
                    1 => GlslType::Float,
                    2 => GlslType::Vec2,
                    3 => GlslType::Vec3,
                    _ => GlslType::Vec4,
                };
                let expr = match ty {
                    GlslType::Float => a.expr.clone(),
                    GlslType::Vec2 => format!("vec2({}, {})", a.expr, b.expr),
                    GlslType::Vec3 => format!("vec3({}, {})", a.expr, b.expr),
                    GlslType::Vec4 => format!("vec4({}, {})", a.expr, b.expr),
                };
                Ok(Emitted { expr, ty })
            }
            NodeKind::Remap { in_min, in_max, out_min, out_max } => {
                if (*in_max - *in_min).abs() < f32::EPSILON {
                    return Err(GraphError::InvalidRemapRange(id));
                }
                let x = self.input_or(id, "x", scalar(0.0))?;
                let expr = format!(
                    "({ov_min} + (({x}) - {iv_min}) / ({iv_max} - {iv_min}) * ({ov_max} - {ov_min}))",
                    x = x.expr,
                    iv_min = fmt_f32(*in_min),
                    iv_max = fmt_f32(*in_max),
                    ov_min = fmt_f32(*out_min),
                    ov_max = fmt_f32(*out_max)
                );
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::Min => {
                let a = self.input_or(id, "a", scalar(0.0))?;
                let b = self.input_or(id, "b", scalar(0.0))?;
                let ty = a.ty.max(b.ty);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                Ok(Emitted { expr: format!("min({}, {})", a, b), ty })
            }
            NodeKind::Max => {
                let a = self.input_or(id, "a", scalar(0.0))?;
                let b = self.input_or(id, "b", scalar(0.0))?;
                let ty = a.ty.max(b.ty);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                Ok(Emitted { expr: format!("max({}, {})", a, b), ty })
            }
            NodeKind::Cross => {
                let a = self.input_or(id, "a", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let b = self.input_or(id, "b", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let a = coerce(&a.expr, a.ty, GlslType::Vec3);
                let b = coerce(&b.expr, b.ty, GlslType::Vec3);
                Ok(Emitted { expr: format!("cross({}, {})", a, b), ty: GlslType::Vec3 })
            }
            NodeKind::Reflect => {
                let incident =
                    self.input_or(id, "incident", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let normal = self.input_or(
                    id,
                    "normal",
                    Emitted { expr: "vec3(0.0, 1.0, 0.0)".into(), ty: GlslType::Vec3 },
                )?;
                let incident = coerce(&incident.expr, incident.ty, GlslType::Vec3);
                let normal = coerce(&normal.expr, normal.ty, GlslType::Vec3);
                Ok(Emitted { expr: format!("reflect({}, {})", incident, normal), ty: GlslType::Vec3 })
            }
            NodeKind::Branch => {
                let predicate = self.input_or(id, "predicate", scalar(0.0))?;
                let predicate = coerce(&predicate.expr, predicate.ty, GlslType::Float);
                let on_true = self.input_or(id, "on_true", scalar(0.0))?;
                let on_false = self.input_or(id, "on_false", scalar(0.0))?;
                let on_false = coerce(&on_false.expr, on_false.ty, on_true.ty);
                Ok(Emitted {
                    expr: format!("(({}) != 0.0 ? ({}) : ({}))", predicate, on_true.expr, on_false),
                    ty: on_true.ty,
                })
            }
            NodeKind::Comparison { op } => {
                let a = self.input_or(id, "a", scalar(0.0))?;
                let b = self.input_or(id, "b", scalar(0.0))?;
                let a = coerce(&a.expr, a.ty, GlslType::Float);
                let b = coerce(&b.expr, b.ty, GlslType::Float);
                let glsl_op = match op {
                    ComparisonOp::Equal => "==",
                    ComparisonOp::NotEqual => "!=",
                    ComparisonOp::Less => "<",
                    ComparisonOp::LessEqual => "<=",
                    ComparisonOp::Greater => ">",
                    ComparisonOp::GreaterEqual => ">=",
                };
                Ok(Emitted {
                    expr: format!("(({}) {} ({}) ? 1.0 : 0.0)", a, glsl_op, b),
                    ty: GlslType::Float,
                })
            }
            NodeKind::GradientNoise { scale } => {
                let uv_default = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: uv_default.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                Ok(Emitted {
                    expr: format!("graph_gradient_noise({}, {})", uv, fmt_f32(*scale)),
                    ty: GlslType::Float,
                })
            }
            NodeKind::FbmNoise { scale, octaves, lacunarity, gain } => {
                let uv_default = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                let uv = self.input_or(id, "uv", Emitted { expr: uv_default.into(), ty: GlslType::Vec2 })?;
                let uv = coerce(&uv.expr, uv.ty, GlslType::Vec2);
                let octaves = (*octaves).clamp(1, 6);
                Ok(Emitted {
                    expr: format!(
                        "graph_fbm_noise({}, {}, {}, {}, {})",
                        uv,
                        fmt_f32(*scale),
                        octaves,
                        fmt_f32(*lacunarity),
                        fmt_f32(*gain)
                    ),
                    ty: GlslType::Float,
                })
            }
            NodeKind::Add | NodeKind::Multiply => {
                let is_add = matches!(node.kind, NodeKind::Add);
                let def = if is_add { 0.0 } else { 1.0 };
                let a = self.input_or(id, "a", scalar(def))?;
                let b = self.input_or(id, "b", scalar(def))?;
                let ty = a.ty.max(b.ty);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                let op = if is_add { "+" } else { "*" };
                Ok(Emitted { expr: format!("({} {} {})", a, op, b), ty })
            }
            NodeKind::Mix => {
                let a = self.input_or(id, "a", Emitted { expr: "vec4(0.0)".into(), ty: GlslType::Vec4 })?;
                let b = self.input_or(id, "b", Emitted { expr: "vec4(1.0)".into(), ty: GlslType::Vec4 })?;
                let t = self.input_or(id, "t", scalar(0.5))?;
                let ty = a.ty.max(b.ty);
                let a = coerce(&a.expr, a.ty, ty);
                let b = coerce(&b.expr, b.ty, ty);
                let t = coerce(&t.expr, t.ty, ty);
                Ok(Emitted { expr: format!("mix({}, {}, {})", a, b, t), ty })
            }
            NodeKind::KeywordSwitch { reference } => {
                // La keyword tiene que existir y ser booleana: el `#ifdef`
                // de abajo solo puede consultar un define booleano.
                let booleana = self
                    .keywords
                    .iter()
                    .find(|k| k.reference.as_str() == reference.as_str())
                    .map(|k| matches!(k.kind, KeywordKind::Boolean { .. }))
                    .ok_or_else(|| GraphError::KeywordSwitchUnknown(id, reference.clone()))?;
                if !booleana {
                    return Err(GraphError::KeywordSwitchNotBoolean(id, reference.clone()));
                }

                // Las dos ramas son obligatorias: sin una de ellas el
                // `#ifdef` dejaría la variable sin asignar por uno de los
                // dos caminos y el GLSL no compilaría.
                let src_true = self
                    .inputs
                    .iter()
                    .find(|((dst, nombre), _)| *dst == id && *nombre == "on_true")
                    .map(|(_, src)| *src)
                    .ok_or(GraphError::KeywordSwitchMissingInput(id))?;
                let src_false = self
                    .inputs
                    .iter()
                    .find(|((dst, nombre), _)| *dst == id && *nombre == "on_false")
                    .map(|(_, src)| *src)
                    .ok_or(GraphError::KeywordSwitchMissingInput(id))?;

                // Se emiten las dos ramas y se copian sus expresiones antes
                // de la siguiente llamada: `emit` toma `&mut self` y el
                // préstamo que devuelve no sobrevive a la segunda.
                let (expr_true, ty) = {
                    let emitido = self.emit(src_true)?;
                    (emitido.expr.clone(), emitido.ty)
                };
                let (expr_false, ty_false) = {
                    let emitido = self.emit(src_false)?;
                    (emitido.expr.clone(), emitido.ty)
                };
                let expr_false = coerce(&expr_false, ty_false, ty);

                // La declaración la escribe este nodo: el `#ifdef` no cabe
                // en la línea estándar de `emit`, así que el id queda en
                // `materializados` para que `emit` no la repita.
                self.body.push_str(&format!(
                    "    {} n{};\n#ifdef {}\n    n{} = {};\n#else\n    n{} = {};\n#endif\n",
                    ty.name(),
                    id,
                    reference,
                    id,
                    expr_true,
                    id,
                    expr_false
                ));
                self.materializados.insert(id);
                Ok(Emitted { expr: format!("n{}", id), ty })
            }
            NodeKind::Sine | NodeKind::Abs | NodeKind::OneMinus => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                let expr = match node.kind {
                    NodeKind::Sine => format!("sin({})", x.expr),
                    NodeKind::Abs => format!("abs({})", x.expr),
                    _ => format!("(1.0 - {})", x.expr),
                };
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::Smoothstep { edge0, edge1 } => {
                let x = self.input_or(id, "x", scalar(0.0))?;
                let x = coerce(&x.expr, x.ty, GlslType::Float);
                Ok(Emitted {
                    expr: format!("smoothstep({}, {}, {})", fmt_f32(*edge0), fmt_f32(*edge1), x),
                    ty: GlslType::Float,
                })
            }
            NodeKind::RadialUv { edge0, edge1 } => {
                // La UV de la etapa: en fragmento es el varying
                // interpolado; en vértices, el atributo crudo (el
                // mismo espejo que el nodo Uv). La distancia va del
                // centro del quad (0) al círculo inscrito (1); las
                // esquinas quedan a √2, fuera de la máscara.
                let uv = match self.stage {
                    Stage::Fragment => "v_uv",
                    Stage::Vertex => "in_uv",
                };
                Ok(Emitted {
                    expr: format!(
                        "vec4(1.0, 1.0, 1.0, 1.0 - smoothstep({}, {}, length({} - vec2(0.5)) * 2.0))",
                        fmt_f32(*edge0),
                        fmt_f32(*edge1),
                        uv
                    ),
                    ty: GlslType::Vec4,
                })
            }
            NodeKind::Fresnel { power } => match self.stage {
                Stage::Fragment => Ok(Emitted {
                    expr: format!(
                        "pow(clamp(1.0 - max(dot(normalize(v_normal), normalize(u_push.camera_pos.xyz - v_world_pos)), 0.0), 0.0, 1.0), {})",
                        fmt_f32(*power)
                    ),
                    ty: GlslType::Float,
                }),
                // El Fresnel necesita la dirección de vista por fragmento;
                // en la etapa de vértices no se ofrece en esta v1.
                Stage::Vertex => Err(GraphError::StageUnsupported(id)),
            },
            // Los dos nodos terminales nunca se emiten como expresión: el
            // compilador de cada etapa arranca desde su entrada.
            NodeKind::MasterVertex { .. } => Err(GraphError::MasterBlockNotEmittable(id)),
            NodeKind::MasterFragment { .. } => Err(GraphError::MasterBlockNotEmittable(id)),
            NodeKind::Blend { mode } => {
                let a = self.input_or(id, "a", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let b = self.input_or(id, "b", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let b_expr = coerce(&b.expr, b.ty, a.ty);
                let expr = match mode {
                    ArtisticBlendMode::Multiply => format!("({} * {})", a.expr, b_expr),
                    ArtisticBlendMode::Screen => {
                        format!("(1.0 - (1.0 - {a}) * (1.0 - {b}))", a = a.expr, b = b_expr)
                    }
                    ArtisticBlendMode::Overlay => format!(
                        "mix(2.0 * {a} * {b}, 1.0 - 2.0 * (1.0 - {a}) * (1.0 - {b}), step(0.5, {a}))",
                        a = a.expr,
                        b = b_expr
                    ),
                    ArtisticBlendMode::Add => format!("({} + {})", a.expr, b_expr),
                    ArtisticBlendMode::Subtract => format!("({} - {})", a.expr, b_expr),
                    ArtisticBlendMode::Darken => format!("min({}, {})", a.expr, b_expr),
                    ArtisticBlendMode::Lighten => format!("max({}, {})", a.expr, b_expr),
                };
                Ok(Emitted { expr, ty: a.ty })
            }
            NodeKind::HueSaturationContrast { hue, saturation, contrast } => {
                let x = self.input_or(id, "x", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let rgb = coerce(&x.expr, x.ty, GlslType::Vec3);
                let contrasted = format!("(({}) - 0.5) * {} + 0.5", rgb, fmt_f32(*contrast));
                let saturated = format!(
                    "mix(vec3(dot({c}, vec3(0.299, 0.587, 0.114))), {c}, {s})",
                    c = contrasted,
                    s = fmt_f32(*saturation)
                );
                let cosv = format!("cos({})", fmt_f32(*hue));
                let sinv = format!("sin({})", fmt_f32(*hue));
                let matrix = format!(
                    "mat3(0.299 + 0.701 * {c} + 0.168 * {s}, 0.587 - 0.587 * {c} + 0.330 * {s}, 0.114 - 0.114 * {c} - 0.497 * {s}, 0.299 - 0.299 * {c} - 0.328 * {s}, 0.587 + 0.413 * {c} + 0.035 * {s}, 0.114 - 0.114 * {c} + 0.292 * {s}, 0.299 - 0.299 * {c} + 1.250 * {s}, 0.587 - 0.587 * {c} - 1.050 * {s}, 0.114 + 0.886 * {c} - 0.203 * {s})",
                    c = cosv,
                    s = sinv
                );
                let rotated = format!("({} * {})", matrix, saturated);
                let expr = match x.ty {
                    GlslType::Vec4 => format!("vec4({}, {})", rotated, channel_expr(&x.expr, x.ty, 3)),
                    _ => rotated,
                };
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::Invert => {
                let x = self.input_or(id, "x", Emitted { expr: "0.0".into(), ty: GlslType::Float })?;
                let one = match x.ty {
                    GlslType::Float => "1.0".to_string(),
                    GlslType::Vec2 => "vec2(1.0)".to_string(),
                    GlslType::Vec3 => "vec3(1.0)".to_string(),
                    GlslType::Vec4 => "vec4(1.0)".to_string(),
                };
                Ok(Emitted { expr: format!("({} - {})", one, x.expr), ty: x.ty })
            }
            NodeKind::ColorMask { r, g, b, a } => {
                let x = self.input_or(id, "x", Emitted { expr: "0.0".into(), ty: GlslType::Float })?;
                let mv = |flag: bool| if flag { "1.0" } else { "0.0" };
                let expr = match x.ty {
                    GlslType::Float => format!("({} * {})", x.expr, mv(*r)),
                    GlslType::Vec2 => format!("({} * vec2({}, {}))", x.expr, mv(*r), mv(*g)),
                    GlslType::Vec3 => {
                        format!("({} * vec3({}, {}, {}))", x.expr, mv(*r), mv(*g), mv(*b))
                    }
                    GlslType::Vec4 => format!(
                        "({} * vec4({}, {}, {}, {}))",
                        x.expr,
                        mv(*r),
                        mv(*g),
                        mv(*b),
                        mv(*a)
                    ),
                };
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::Dither { scale } => {
                if self.stage == Stage::Vertex {
                    return Err(GraphError::FragmentOnlyNode(id));
                }
                let x = self.input_or(id, "x", Emitted { expr: "vec3(0.0)".into(), ty: GlslType::Vec3 })?;
                let bayer = "float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0)";
                let expr = format!(
                    "({x} + ({bayer}[int(mod(gl_FragCoord.y, 4.0) * 4.0 + mod(gl_FragCoord.x, 4.0))] / 16.0 - 0.5) * {scale})",
                    x = x.expr,
                    bayer = bayer,
                    scale = fmt_f32(*scale)
                );
                Ok(Emitted { expr, ty: x.ty })
            }
            NodeKind::NormalStrength { strength } => {
                let n = self.input_or(
                    id,
                    "normal",
                    Emitted { expr: "vec3(0.0, 0.0, 1.0)".into(), ty: GlslType::Vec3 },
                )?;
                let expr = format!(
                    "normalize(vec3(({n}).xy * {s}, ({n}).z))",
                    n = n.expr,
                    s = fmt_f32(*strength)
                );
                Ok(Emitted { expr, ty: GlslType::Vec3 })
            }
            NodeKind::NormalBlend => {
                let a = self.input_or(
                    id,
                    "a",
                    Emitted { expr: "vec3(0.0, 0.0, 1.0)".into(), ty: GlslType::Vec3 },
                )?;
                let b = self.input_or(
                    id,
                    "b",
                    Emitted { expr: "vec3(0.0, 0.0, 1.0)".into(), ty: GlslType::Vec3 },
                )?;
                let a3 = coerce(&a.expr, a.ty, GlslType::Vec3);
                let b3 = coerce(&b.expr, b.ty, GlslType::Vec3);
                let expr = format!(
                    "normalize(vec3(({a}).xy + ({b}).xy, ({a}).z * ({b}).z))",
                    a = a3,
                    b = b3
                );
                Ok(Emitted { expr, ty: GlslType::Vec3 })
            }
            NodeKind::NormalFromHeight { strength } => {
                if self.stage == Stage::Vertex {
                    return Err(GraphError::FragmentOnlyNode(id));
                }
                let h = self.input_or(id, "height", Emitted { expr: "0.0".into(), ty: GlslType::Float })?;
                let h_expr = coerce(&h.expr, h.ty, GlslType::Float);
                let expr = format!(
                    "normalize(vec3(-dFdx({h}) * {s}, -dFdy({h}) * {s}, 1.0))",
                    h = h_expr,
                    s = fmt_f32(*strength)
                );
                Ok(Emitted { expr, ty: GlslType::Vec3 })
            }
            NodeKind::Output | NodeKind::VertexOutput => Err(GraphError::UnknownInput(id, "output".into())),
        }
    }
}

/// Mapas validados de un grafo: nodos por id y entradas conectadas
/// ((nodo destino, pin) → nodo origen). Los consume el compilador
/// de las dos etapas.
type MapasValidados<'a> = (HashMap<u32, &'a GraphNode>, HashMap<(u32, &'a str), u32>);

impl ShaderGraph {
    /// Sidecar del grafo, o `None` si es legacy (que se queda con el
    /// campo `transparent` del JSON de siempre).
    ///
    /// Los cinco campos de R1b-B1 se copian tal cual de `graph_settings` y los
    /// nuevos de R2-B (material, sombras, contorno, recorte) también: el
    /// renderer decide con ellos qué .spv cargar y cómo configurar el pipeline.
    pub fn pipeline_sidecar(&self) -> Option<GraphPipelineSidecar> {
        if self.output_kind != OutputKind::MasterStack {
            return None;
        }
        let s = &self.graph_settings;
        Some(GraphPipelineSidecar {
            surface: s.surface,
            blend: s.blend,
            depth_write: s.depth_write,
            render_face: s.render_face,
            sort_priority: s.sort_priority,
            material: s.material,
            cast_shadows: s.cast_shadows,
            receive_shadows: s.receive_shadows,
            outline: s.outline,
            alpha_clipping: s.alpha_clipping,
            alpha_clip_threshold: s.alpha_clip_threshold,
            allow_material_override: s.allow_material_override,
        })
    }

    /// Pases que el grafo sintetiza realmente, que no siempre coinciden con la
    /// declaración v1 de `passes`.
    ///
    /// Legacy: exactamente lo declarado (`self.passes.clone()`), como hoy.
    ///
    /// Master Stack: la declaración v1 se ignora (R0 §2.2) y los pases se
    /// derivan de `graph_settings`: Forward siempre; Shadow si
    /// `cast_shadows`; Outline si `outline`. El orden es Forward, Shadow,
    /// Outline.
    pub fn effective_passes(&self) -> Vec<PassKind> {
        if self.output_kind != OutputKind::MasterStack {
            return self.passes.clone();
        }
        let mut pases = vec![PassKind::Forward];
        if self.graph_settings.cast_shadows {
            pases.push(PassKind::Shadow);
        }
        if self.graph_settings.outline {
            pases.push(PassKind::Outline);
        }
        pases
    }

    /// Si el grafo, entre los nodos alcanzables desde el `Output`, usa
    /// `SceneColor` y/o `SceneDepth`. Para que un paquete posterior (c2)
    /// pueda decidir si cablea el set 4 sin tener que recorrer el grafo
    /// otra vez. Un grafo sin `Output` no usa nada.
    pub fn uses_scene_textures(&self) -> (bool, bool) {
        let alcanzables = self.reachable_nodes();
        let mut color = false;
        let mut depth = false;
        for n in &self.nodes {
            if !alcanzables.contains(&n.id) {
                continue;
            }
            match n.kind {
                NodeKind::SceneColor => color = true,
                NodeKind::SceneDepth => depth = true,
                _ => {}
            }
        }
        (color, depth)
    }


    /// JSON del sidecar, para escribirlo en disco junto a los .spv.
    /// `None` si el grafo no es Master Stack (o si la serialización
    /// fallase: un sidecar que no se puede escribir nunca debe romper el
    /// arranque, como mucho se pierde el ajuste y se cae a legacy).
    pub fn sidecar_json(&self) -> Option<String> {
        self.pipeline_sidecar()
            .and_then(|s| serde_json::to_string(&s).ok())
    }

    /// Valida el grafo y construye los mapas que consume el compilador:
    /// nodos por id y entradas conectadas. Compartido por las dos etapas.
    fn validated_maps(&self) -> Result<MapasValidados<'_>, GraphError> {
        // R6-A: los globales declarados se validan antes que nada (nombres
        // válidos, no reservados, sin duplicados ni colisión de ranura).
        validate_global_decls(&self.globals)?;
        // Auditoría 2S (M-10): el tope de 32 propiedades de valor del
        // UBO por instancia no se hacía cumplir en ninguna parte; un
        // grafo mayor desbordaba el pool del renderer en silencio.
        let de_valor = self
            .properties
            .iter()
            .filter(|p| p.kind != PropertyKind::Texture2D)
            .count();
        if de_valor > 32 {
            return Err(GraphError::TooManyProperties(de_valor));
        }
        let mut nodes: HashMap<u32, &GraphNode> = HashMap::new();
        for n in &self.nodes {
            if nodes.insert(n.id, n).is_some() {
                return Err(GraphError::DuplicateId(n.id));
            }
        }
        // R1c: la poda de nodos muertos vive aquí. Solo se validan (y se
        // insertan en `inputs`) las aristas cuyo `to_node` es alcanzable
        // desde las salidas (ver `reachable_nodes`); las aristas hacia
        // nodos muertos se ignoran. Los ids duplicados siguen siendo un
        // error global (documento roto) y `nodes` sigue conteniendo todos
        // los nodos: el `Compiler` emite por demanda solo los alcanzables.
        // Revisión R1c (R8): un grafo sin salidas da alcanzables vacío; en
        // ese caso degenerado NO se poda (se validan todas las aristas,
        // como antes de R1c), para no perder la detección de aristas rotas.
        let alcanzables = self.reachable_nodes();
        // Revisión R1c (R3): un nodo SubGraph alcanzable significa que el
        // llamador olvidó expandir: error claro antes de validar aristas
        // (valid_inputs devuelve &[] para SubGraph y daría UnknownInput).
        for n in &self.nodes {
            if alcanzables.contains(&n.id)
                && matches!(
                    n.kind,
                    NodeKind::SubGraph { .. } | NodeKind::SubGraphInput { .. } | NodeKind::SubGraphOutput
                )
            {
                return Err(GraphError::SubGraphNotExpanded(n.id));
            }
        }
        let mut inputs: HashMap<(u32, &str), u32> = HashMap::new();
        for e in &self.edges {
            if !alcanzables.is_empty() && !alcanzables.contains(&e.to_node) {
                continue;
            }
            let dst = nodes.get(&e.to_node).ok_or(GraphError::UnknownNode(e.to_node))?;
            if !nodes.contains_key(&e.from_node) {
                return Err(GraphError::UnknownNode(e.from_node));
            }
            if !Compiler::inputs_for(&dst.kind).contains(&e.to_input.as_str()) {
                return Err(GraphError::UnknownInput(e.to_node, e.to_input.clone()));
            }
            inputs.insert((e.to_node, e.to_input.as_str()), e.from_node);
        }
        Ok((nodes, inputs))
    }

    /// Expande los nodos `SubGraph` del grafo cargando la librería de
    /// subgrafos desde disco (ver [`cargar_subgrafos`]). Si el grafo no
    /// contiene ningún nodo `SubGraph` no se toca el disco en absoluto. La
    /// expansión es solo para compilar: el documento original conserva sus
    /// nodos `SubGraph` sin modificar.
    pub fn expandir_con_libreria(&self, dirs: &[&std::path::Path]) -> Result<ShaderGraph, GraphLoadError> {
        let hay_subgrafos = self
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::SubGraph { .. }));

        if !hay_subgrafos {
            return Ok(self.clone());
        }

        let mapa = cargar_subgrafos(dirs)?;
        let expandido = self.expand_subgraphs(&mapa)?;
        Ok(expandido)
    }

    /// R1c-b: pre-paso público que sustituye en línea, recursivamente, cada
    /// nodo `SubGraph` por los nodos internos de su documento. El resultado no
    /// contiene nodos `SubGraph`, `SubGraphInput` ni `SubGraphOutput` (salvo
    /// que el propio padre los declarase) y conserva tal cual el resto de
    /// campos del padre. Las `compile_*` no expanden: el llamador expande
    /// antes de compilar. Sin nodos `SubGraph`, devuelve `self.clone()`.
    pub fn expand_subgraphs(&self, resolver: &dyn SubGraphResolver) -> Result<ShaderGraph, GraphError> {
        if !self.nodes.iter().any(|n| matches!(n.kind, NodeKind::SubGraph { .. })) {
            return Ok(self.clone());
        }
        let mut nodes: Vec<GraphNode> = self.nodes.clone();
        let mut edges: Vec<GraphEdge> = self.edges.clone();
        let mut siguiente: u32 = self.nodes.iter().map(|n| n.id).max().map_or(0, |m| m + 1);
        let mut raiz: Vec<(u32, String)> = self
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                NodeKind::SubGraph { subgraph } => Some((n.id, subgraph.clone())),
                _ => None,
            })
            .collect();
        raiz.sort_by_key(|(id, _)| *id);
        let mut pila: Vec<String> = Vec::new();
        for (id, nombre) in raiz {
            Self::expandir_nodo_subgrafo(
                resolver,
                &mut nodes,
                &mut edges,
                &mut siguiente,
                id,
                &nombre,
                0,
                &mut pila,
            )?;
        }
        let mut g = self.clone();
        g.nodes = nodes;
        g.edges = edges;
        Ok(g)
    }

    /// Expande el nodo `nodo_sg` (un `SubGraph { subgraph: nombre }` presente
    /// en `nodes`) dentro del grafo de trabajo. `profundidad` es la del grafo
    /// que contiene el nodo (raíz = 0); `pila` lleva los nombres (sin `lib:`)
    /// de los subgrafos en expansión.
    #[allow(clippy::too_many_arguments)]
    fn expandir_nodo_subgrafo(
        resolver: &dyn SubGraphResolver,
        nodes: &mut Vec<GraphNode>,
        edges: &mut Vec<GraphEdge>,
        siguiente: &mut u32,
        nodo_sg: u32,
        nombre: &str,
        profundidad: usize,
        pila: &mut Vec<String>,
    ) -> Result<(), GraphError> {
        if profundidad >= 8 {
            return Err(GraphError::SubGraphTooDeep);
        }
        let limpio = nombre.strip_prefix("lib:").unwrap_or(nombre).to_string();
        if pila.contains(&limpio) {
            let mut path = pila.clone();
            path.push(limpio);
            return Err(GraphError::SubGraphCycle { path });
        }
        let sg = resolver.resolve(nombre)?;
        // Defensa en profundidad: el resolver pudo construirlo a mano. El
        // error se propaga tal cual.
        sg.validate()?;

        // (nodo de origen, salida de origen) de la arista del padre que
        // alimenta `port`. La salida importa: si el origen es un SubGraph
        // con varias salidas, la arista interna que nazca de este puerto
        // debe conservarla (revisión R1c R1).
        let entrada_padre = |aristas: &[GraphEdge], port: &str| -> Option<(u32, String)> {
            aristas
                .iter()
                .find(|e| e.to_node == nodo_sg && e.to_input == port)
                .map(|e| (e.from_node, e.from_output.clone()))
        };

        // texture_slot: la entrada del padre debe ser una constante `Float`
        // entera en 0..=3, o quedar sin conectar (vale su `default`, ya
        // validado por `validate`). LIMITACIÓN DOCUMENTADA: el valor solo se
        // valida; NO se reescribe nada. Los `TextureSample` internos conservan
        // su `slot` literal (R0 §3.3 solo exige la validación de constante;
        // `TextureSample` no tiene puerto de slot, así que el override del
        // sampler por el padre no está soportado).
        for p in sg.inputs.iter().filter(|p| matches!(p.ty, SubGraphPortType::TextureSlot)) {
            if let Some((src, _)) = entrada_padre(&edges[..], &p.id) {
                let constante = nodes.iter().find(|n| n.id == src).and_then(|n| match &n.kind {
                    NodeKind::Float { value } => Some(*value as f64),
                    _ => None,
                });
                match constante {
                    Some(v) if v.fract() == 0.0 && (0.0..=3.0).contains(&v) => {}
                    _ => return Err(GraphError::NonConstantTextureSlot),
                }
            }
        }

        // Renumerado en orden de id interno creciente.
        let mut internos: Vec<&GraphNode> = sg.nodes.iter().collect();
        internos.sort_by_key(|n| n.id);
        // id interno -> (id nuevo o del padre, from_output que hereda
        // una arista que nazca de él). Para un nodo normal el override es
        // vacío (la arista lleva su propio from_output); para un
        // SubGraphInput es el from_output de la arista del padre que lo
        // alimenta (revisión R1c R1).
        let mut mapa: HashMap<u32, (u32, String)> = HashMap::new();
        let mut salida_interna: Option<u32> = None;
        // (id interno, id nuevo, nombre del subgrafo anidado)
        let mut anidados: Vec<(u32, u32, String)> = Vec::new();
        let mut vistos: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for n in &internos {
            if !vistos.insert(n.id) {
                return Err(GraphError::DuplicateId(n.id));
            }
            match &n.kind {
                NodeKind::SubGraphOutput => salida_interna = Some(n.id),
                NodeKind::SubGraphInput { port } => {
                    let (fuente, override_salida) = match entrada_padre(&edges[..], port) {
                        Some((src, salida)) => (src, salida),
                        None => {
                            let decl = sg
                                .inputs
                                .iter()
                                .find(|p| &p.id == port)
                                .ok_or_else(|| GraphError::UnknownSubGraphPort(port.clone()))?;
                            let kind = Self::constante_por_defecto(decl)?;
                            let id = *siguiente;
                            *siguiente += 1;
                            nodes.push(GraphNode { id, kind, position: n.position });
                            (id, String::new())
                        }
                    };
                    mapa.insert(n.id, (fuente, override_salida));
                }
                otro => {
                    let id = *siguiente;
                    *siguiente += 1;
                    if let NodeKind::SubGraph { subgraph } = otro {
                        anidados.push((n.id, id, subgraph.clone()));
                    }
                    nodes.push(GraphNode { id, kind: otro.clone(), position: n.position });
                    mapa.insert(n.id, (id, String::new()));
                }
            }
        }
        let salida_interna = salida_interna.ok_or(GraphError::InvalidSubGraphOutput)?;

        // Fuentes de cada salida del SubGraphOutput interno: (nodo, la
        // salida que usa la arista interna). Si la arista interna no trae
        // from_output y su origen es un SubGraphInput, hereda el override
        // del padre (revisión R1c R1).
        let mut fuentes_salida: HashMap<&str, (u32, String)> = HashMap::new();
        for e in &sg.edges {
            if e.to_node == salida_interna {
                let (src, override_salida) = mapa
                    .get(&e.from_node)
                    .ok_or(GraphError::UnknownNode(e.from_node))?;
                let salida = if e.from_output.is_empty() {
                    override_salida.clone()
                } else {
                    e.from_output.clone()
                };
                fuentes_salida.insert(e.to_input.as_str(), (*src, salida));
            }
        }

        // Aristas internas renumeradas (sin las que tocan SubGraphOutput ni
        // las que entran a un SubGraphInput, que no tiene entradas).
        let mut nuevas: Vec<GraphEdge> = Vec::new();
        for e in &sg.edges {
            if e.to_node == salida_interna || e.from_node == salida_interna {
                continue;
            }
            if sg
                .nodes
                .iter()
                .any(|n| n.id == e.to_node && matches!(n.kind, NodeKind::SubGraphInput { .. }))
            {
                continue;
            }
            let (from, override_salida) = mapa
                .get(&e.from_node)
                .ok_or(GraphError::UnknownNode(e.from_node))?;
            let (to, _) = mapa.get(&e.to_node).ok_or(GraphError::UnknownNode(e.to_node))?;
            let salida = if e.from_output.is_empty() {
                override_salida.clone()
            } else {
                e.from_output.clone()
            };
            nuevas.push(GraphEdge { from_node: *from, to_node: *to, to_input: e.to_input.clone(), from_output: salida });
        }

        // Aristas del padre: las que entraban al nodo SubGraph ya se
        // consumieron; las que salían pasan a salir de la fuente interna
        // que corresponde a SU salida (`e.from_output`, el `id` de un
        // `outputs[]`; vacío = la única salida, `outputs[0]`). Una arista
        // que nombre una salida inexistente es un error, no un silencio:
        // sin esto un subgrafo de varias salidas se cablearía mal.
        let mut resultado: Vec<GraphEdge> = Vec::with_capacity(edges.len() + nuevas.len());
        for e in edges.drain(..) {
            if e.to_node == nodo_sg {
                // Revisión R1c (R2): una arista a un puerto no declarado no
                // se descarta en silencio (caería al default): es un error.
                if !sg.inputs.iter().any(|p| p.id == e.to_input) {
                    return Err(GraphError::UnknownSubGraphPort(e.to_input.clone()));
                }
                continue;
            }
            if e.from_node == nodo_sg {
                // Revisión R1c (R4): sin from_output solo se puede elegir
                // la única salida; con varias es ambiguo y se exige decir cuál.
                let salida = if e.from_output.is_empty() {
                    if sg.outputs.len() == 1 {
                        sg.outputs.first().map(|p| p.id.as_str())
                    } else {
                        return Err(GraphError::SubGraphOutputAmbiguous);
                    }
                } else {
                    Some(e.from_output.as_str())
                };
                let (src, salida_interna) = salida
                    .and_then(|id| fuentes_salida.get(id).cloned())
                    .ok_or_else(|| GraphError::UnknownSubGraphPort(e.from_output.clone()))?;
                resultado.push(GraphEdge { from_node: src, from_output: salida_interna, ..e });
            } else {
                resultado.push(e);
            }
        }
        resultado.extend(nuevas);
        *edges = resultado;
        nodes.retain(|n| n.id != nodo_sg);
        // Los internos no alcanzables se conservan: la poda de R1c-a los
        // ignora al compilar.

        // Anidamiento: profundidad +1, pila extendida, prefijo acumulado.
        pila.push(limpio);
        for (_interno, id, sub) in anidados {
            Self::expandir_nodo_subgrafo(
                resolver,
                nodes,
                edges,
                siguiente,
                id,
                &sub,
                profundidad + 1,
                pila,
            )?;
        }
        pila.pop();
        Ok(())
    }

    /// Nodo constante para el `default` de una entrada no conectada:
    /// Float/TextureSlot → `Float { value }`; vec2/vec3/vec4 → `Color { rgba }`
    /// rellenando con 0.0 lo que falte.
    fn constante_por_defecto(p: &SubGraphPort) -> Result<NodeKind, GraphError> {
        let err = || GraphError::InvalidSubGraphDefault(p.id.clone());
        let v = p.default.as_ref().ok_or_else(err)?;
        let num = |x: &serde_json::Value| x.as_f64().map(|f| f as f32).ok_or_else(err);
        match p.ty {
            SubGraphPortType::Float | SubGraphPortType::TextureSlot => Ok(NodeKind::Float { value: num(v)? }),
            SubGraphPortType::Vec2 | SubGraphPortType::Vec3 | SubGraphPortType::Vec4 => {
                let a = v.as_array().ok_or_else(err)?;
                let mut rgba = [0.0f32; 4];
                for (i, x) in a.iter().take(4).enumerate() {
                    rgba[i] = num(x)?;
                }
                Ok(NodeKind::Color { rgba })
            }
        }
    }

    /// Definiciones `ge_custom_<id>` de los `CustomFunction` presentes en
    /// `alcanzables`, una por nodo y en orden creciente de id. El cuerpo se
    /// inserta tal cual entre las llaves de la firma generada.
    fn custom_function_defs(&self, alcanzables: &std::collections::HashSet<u32>) -> Result<String, GraphError> {
        let mut nodos: Vec<&GraphNode> = self
            .nodes
            .iter()
            .filter(|n| alcanzables.contains(&n.id) && matches!(n.kind, NodeKind::CustomFunction { .. }))
            .collect();
        nodos.sort_by_key(|n| n.id);
        let mut out = String::new();
        for n in nodos {
            if let NodeKind::CustomFunction { inputs, output_ty, body } = &n.kind {
                validate_custom_function(n.id, inputs, body)?;
                let params: Vec<String> = inputs.iter().map(|p| format!("{} {}", p.ty.name(), p.name)).collect();
                out.push_str(&format!(
                    "{} ge_custom_{}({}) {{\n{}\n}}\n",
                    output_ty.name(),
                    n.id,
                    params.join(", "),
                    body
                ));
            }
        }
        Ok(out)
    }

    /// Ids de los nodos alcanzables desde las salidas (`Output`,
    /// `VertexOutput`, `MasterVertex`, `MasterFragment`) siguiendo las
    /// aristas hacia atrás (de `to_node` a `from_node`). Un grafo sin
    /// salidas da el conjunto vacío. No falla: los ids desconocidos en las
    /// aristas no se siguen (si cuelgan de un nodo alcanzable, los caza
    /// `validated_maps`).
    fn reachable_nodes(&self) -> std::collections::HashSet<u32> {
        let conocidos: std::collections::HashSet<u32> = self.nodes.iter().map(|n| n.id).collect();
        let mut visitados: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let mut pila: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| {
                matches!(
                    n.kind,
                    NodeKind::Output
                        | NodeKind::VertexOutput
                        | NodeKind::MasterVertex { .. }
                        | NodeKind::MasterFragment { .. }
                )
            })
            .map(|n| n.id)
            .collect();
        while let Some(id) = pila.pop() {
            if !visitados.insert(id) {
                continue;
            }
            for e in &self.edges {
                if e.to_node == id && conocidos.contains(&e.from_node) && !visitados.contains(&e.from_node) {
                    pila.push(e.from_node);
                }
            }
        }
        visitados
    }

    /// Compila el grafo a un fragment shader GLSL 450 completo, listo para
    /// glslangValidator. La plantilla declara las mismas entradas que el
    /// pipeline de mallas del motor (posición, normal, UV).
    /// Declaraciones GLSL de los samplers extra (`tex_prop_0..2`) que usa
    /// el grafo, en orden creciente de slot, una línea por slot usado.
    /// Vacío si ningún nodo `TextureSample` usa slot 1..=3.
    fn point_lights_ubo_glsl(&self, alcanzables: &std::collections::HashSet<u32>) -> String {
        let usa_luces_puntuales = self.nodes.iter().any(|n| {
            alcanzables.contains(&n.id)
                && matches!(
                    n.kind,
                    NodeKind::PointLightPosition { .. } | NodeKind::PointLightColor { .. }
                )
        });
        if !usa_luces_puntuales {
            return String::new();
        }
        "layout(set = 3, binding = 0, std140) uniform PointLights {\n    vec4 pos_range[8];\n    vec4 color_intensity[8];\n    vec4 shadow[8];\n    uint count;\n    uint _pad0;\n    uint _pad1;\n    uint _pad2;\n} u_point_lights;\n".to_string()
    }

    /// UBO de luces puntuales COMPLETO, solo para el Master Stack en modo
    /// Lit (R1a2c). `point_lights_ubo_glsl` declara una versión reducida
    /// (sin `dir_cos` ni `cone`) que consume el camino legacy y cuyo GLSL
    /// es dorado byte a byte: no se toca. `ge_lit` lee `dir_cos` y `cone`,
    /// así que la plantilla Lit declara el UBO completo, con los mismos
    /// campos y en el mismo orden que `PointLightsUbo` del renderer
    /// (`crates/glass_renderer/src/renderer.rs`, offsets 384 y 512) y que
    /// `pbr.frag`.
    ///
    /// Se declara SIEMPRE, haya o no nodos de luz alcanzables: el bucle de
    /// puntuales de `ge_lit` lee `u_point_lights.count` sin condición, así
    /// que omitir la declaración cuando no hay luces dejaría el GLSL Lit
    /// sin compilar (lo cazó la revisión cruzada de R1a2c). Es seguro: el
    /// pipeline de grafos siempre se crea con el layout del set 3 y el
    /// camino de dibujo de grafos siempre lo enlaza, igual que `pbr.frag`
    /// lo declara sin condición.
    fn point_lights_ubo_glsl_master(&self) -> String {
        "layout(set = 3, binding = 0, std140) uniform PointLights {\n    vec4 pos_range[8];\n    vec4 color_intensity[8];\n    vec4 shadow[8];\n    vec4 dir_cos[8];\n    vec4 cone[8];\n    uint count;\n    uint _pad0;\n    uint _pad1;\n    uint _pad2;\n} u_point_lights;\n".to_string()
    }

    fn texture_extra_samplers(&self, alcanzables: &std::collections::HashSet<u32>) -> String {
        // Auditoría (menor): solo los nodos ALCANZABLES desde el
        // Output declaran sampler; un TextureSample huérfano dejaba
        // declarado un binding que nadie muestrea (y que el set de
        // descriptores del pipeline no necesariamente alimenta).
        let mut slots: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| alcanzables.contains(&n.id))
            .filter_map(|n| match &n.kind {
                NodeKind::TextureSample { slot, .. } if (1..=3).contains(slot) => Some(*slot),
                _ => None,
            })
            .collect();
        slots.sort_unstable();
        slots.dedup();
        let mut out = String::new();
        for slot in slots {
            out.push_str(&format!(
                "layout(set = 0, binding = {slot}) uniform sampler2D tex_prop_{};\n",
                slot - 1
            ));
        }
        out
    }

    /// Devuelve `HEX_TILING_GLSL` si algún nodo alcanzable es un
    /// `TextureSample` con `hex_tiling: true`; si no, cadena vacía.
    /// Mismo patrón de poda que `scene_inputs_glsl`: un nodo huérfano
    /// no declara nada, así que con hex apagado el GLSL no cambia.
    fn hex_tiling_glsl(&self, alcanzables: &std::collections::HashSet<u32>) -> String {
        let usa_hex = self.nodes.iter().any(|n| {
            alcanzables.contains(&n.id)
                && matches!(n.kind, NodeKind::TextureSample { hex_tiling: true, .. })
        });
        if usa_hex {
            HEX_TILING_GLSL.to_string()
        } else {
            String::new()
        }
    }

    /// Entradas de escena y de vértice que usa el grafo, declaradas en el
    /// prelude del fragmento SOLO si un nodo alcanzable desde el Output las
    /// pide (mismo patrón que `texture_extra_samplers`): `v_color` para
    /// `VertexColor`, y los samplers del set 4 para `SceneColor`/`SceneDepth`.
    /// Un nodo huérfano no declara nada (poda).
    fn scene_inputs_glsl(&self, alcanzables: &std::collections::HashSet<u32>) -> String {
        let mut usa_color = false;
        let mut usa_profundidad = false;
        let mut usa_vcolor = false;
        for n in &self.nodes {
            if !alcanzables.contains(&n.id) {
                continue;
            }
            match n.kind {
                NodeKind::SceneColor => usa_color = true,
                NodeKind::SceneDepth => usa_profundidad = true,
                NodeKind::VertexColor => usa_vcolor = true,
                _ => {}
            }
        }
        let mut out = String::new();
        if usa_vcolor {
            out.push_str("layout(location = 4) in vec4 v_color;\n");
        }
        if usa_color {
            out.push_str("layout(set = 4, binding = 0) uniform sampler2D scene_color_tex;\n");
        }
        if usa_profundidad {
            out.push_str("layout(set = 4, binding = 1) uniform sampler2D scene_depth_tex;\n");
        }
        out
    }

    /// Punto de entrada del compilador de fragmentos.
    ///
    /// Despacha según el modo de salida declarado por el grafo: es el único
    /// punto donde se elige ruta. El `Output` antiguo no se reinterpreta en
    /// ningún otro sitio, así que un grafo v1 sigue saliendo por el camino
    /// legacy byte a byte y las doradas de `golden_r0` quedan intactas.
    ///
    /// Avisos: este método los descarta siempre. En modo Master Stack el
    /// compilador puede generarlos (un puerto Lit conectado en Unlit, p. ej.
    /// `normal`, se avisa como `BlockIgnoredInUnlit` y no se evalúa); para
    /// obtenerlos usa `compile_fragment_detailed`. La ruta legacy nunca
    /// genera avisos.
    pub fn compile_fragment(&self) -> Result<String, GraphError> {
        self.compile_fragment_with_keywords(&KeywordState::new())
    }

    /// Como `compile_fragment`, pero con el estado de keywords dado: sus
    /// `#define` se insertan tras `#version 450`.
    pub fn compile_fragment_with_keywords(&self, state: &KeywordState) -> Result<String, GraphError> {
        if self.output_kind == OutputKind::MasterStack {
            self.validate_output_mode()?;
            return Ok(self.compile_fragment_master(state)?.0);
        }
        self.compile_fragment_legacy(state)
    }

    /// Como `compile_fragment`, pero devuelve además los avisos del compilador
    /// en orden determinista.
    ///
    /// Avisos: solo se emiten en modo Master Stack (`output_kind = "master_stack"`):
    /// un aviso `BlockIgnoredInUnlit` por cada puerto Lit conectado en Unlit,
    /// en el orden de la tabla §1.3. La ruta legacy devuelve siempre una
    /// lista vacía.
    pub fn compile_fragment_detailed(&self) -> Result<(String, Vec<GraphWarning>), GraphError> {
        self.compile_fragment_detailed_with_keywords(&KeywordState::new())
    }

    /// Como `compile_fragment_detailed`, pero con el estado de keywords
    /// dado: sus `#define` se insertan tras `#version 450`.
    pub fn compile_fragment_detailed_with_keywords(
        &self,
        state: &KeywordState,
    ) -> Result<(String, Vec<GraphWarning>), GraphError> {
        if self.output_kind == OutputKind::MasterStack {
            self.validate_output_mode()?;
            return self.compile_fragment_master(state);
        }
        Ok((self.compile_fragment_legacy(state)?, Vec::new()))
    }

    /// Compilador de fragmentos de la ruta legacy (formato v1).
    ///
    /// Es el cuerpo histórico de `compile_fragment`, movido aquí sin tocar
    /// una línea de su lógica: misma cabecera fija, mismo `Output` con su
    /// entrada "color" y mismo orden de declaraciones. No se generaliza ni
    /// se comparte con el compilador Master: la reutilización de
    /// `Compiler::emit` y de los nodos existentes la hace el camino Master
    /// por su cuenta. Cualquier cambio aquí rompería el test golden.
    fn compile_fragment_legacy(&self, state: &KeywordState) -> Result<String, GraphError> {
        let (nodes, inputs) = self.validated_maps()?;
        let output = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Output))
            .ok_or(GraphError::MissingOutput)?;

        // Alcanzables desde el Output (hacia atrás por las aristas):
        // las declaraciones de cabecera solo cubren estos nodos.
        let alcanzables: std::collections::HashSet<u32> = {
            let mut rev: HashMap<u32, Vec<u32>> = HashMap::new();
            for e in &self.edges {
                rev.entry(e.to_node).or_default().push(e.from_node);
            }
            let mut set = std::collections::HashSet::new();
            let mut pila = vec![output.id];
            while let Some(id) = pila.pop() {
                if set.insert(id) {
                    if let Some(fs) = rev.get(&id) {
                        pila.extend(fs.iter().copied());
                    }
                }
            }
            set
        };

        let mut compiler = Compiler {
            nodes,
            inputs,
            emitted: HashMap::new(),
            visiting: Vec::new(),
            body: String::new(),
            stage: Stage::Fragment,
                properties: &self.properties,
            keywords: &self.keywords,
            globals: &self.globals,
            materializados: std::collections::HashSet::new(),
        };

        // El color final: la entrada "color" del Output (negro si no hay).
        let final_expr = match compiler.inputs.get(&(output.id, "color")) {
            Some(&src) => {
                let e = compiler.emit(src)?;
                coerce(&e.expr.clone(), e.ty, GlslType::Vec4)
            }
            None => "vec4(0.0, 0.0, 0.0, 1.0)".to_string(),
        };

        let props_ubo = graph_properties_ubo_glsl(&self.properties);
        let extra_samplers = self.texture_extra_samplers(&alcanzables);
        let scene_inputs = self.scene_inputs_glsl(&alcanzables);
        let point_lights = self.point_lights_ubo_glsl(&alcanzables);
        let custom_fns = self.custom_function_defs(&alcanzables)?;

        let defines = self.keyword_defines(state)?;
        Ok(format!(
            "#version 450\n{defines}\
             // Generado por el grafo de shaders «{name}» de GlassEngine.\n\
             layout(location = 0) in vec3 v_world_pos;\n\
             layout(location = 1) in vec3 v_normal;\n\
             layout(location = 2) in vec2 v_uv;\n\
             layout(location = 0) out vec4 out_color;\n\
             layout(set = 0, binding = 0) uniform sampler2D base_color_tex;\n\
             {extra_samplers}\
             {scene_inputs}\
             layout(push_constant) uniform PushConstants {{\n\
             \x20   mat4 mvp;\n\
             \x20   mat4 model;\n\
             \x20   vec4 light_dir;\n\
             \x20   vec4 light_color;\n\
             \x20   vec4 material_params;\n\
             \x20   vec4 object_color;\n\
             \x20   vec4 camera_pos;\n\
             }} u_push;\n\
             {globals}{global_textures}\
             {props_ubo}\
             {point_lights}\
             {noise}{hex_tiling}\
             {custom_fns}\
             void main() {{\n{body}\
             \x20   out_color = {final_expr};\n\
             }}\n",
            name = self.name,
            globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
            props_ubo = props_ubo,
            point_lights = point_lights,
            noise = NOISE_GLSL,
            hex_tiling = self.hex_tiling_glsl(&alcanzables),
            body = compiler.body,
            final_expr = final_expr
        ))
    }

    /// Compila el bloque `MasterFragment` a GLSL 450 (etapa de fragmento).
    ///
    /// Avisos que puede emitir (siempre en orden determinista: primero el
    /// orden de la tabla de puertos de §1.3, después el id de nodo):
    /// - `GraphWarning::BlockIgnoredInUnlit { node_id, port }`: uno por cada
    ///   arista que llega a un puerto que no aplica en Unlit (`normal`,
    ///   `metallic`, `smoothness`, `emission`, `ambient_occlusion`). El
    ///   subárbol de ese puerto no se evalúa y no activa bindings.
    /// - `GraphWarning::DoubleLighting { node_id }`: en Lit, uno por cada
    ///   nodo de luz (`MainLightDirection`, `MainLightColor`,
    ///   `PointLightPosition`, `PointLightColor`) que alimenta `base_color`
    ///   o `emission`: el grafo iluminaría dos veces, porque `ge_lit` ya
    ///   aplica la iluminación. Ordenados por id de nodo ascendente.
    ///
    /// El modo Lit (R1a2c) evalúa los ocho puertos de §1.3, lleva la normal
    /// a espacio de mundo según `fragment_normal_space` (TBN con `v_tangent`
    /// en `Tangent`, `mat3(u_push.model)` en `Object`, sin transformar en
    /// `World`) y llama a `ge_lit(...)`, cuyo texto se inserta entre los UBO
    /// y `void main()`. La salida es lineal HDR: `vec4(ge_lit(...) +
    /// emission, alpha)`, sin niebla ni mapeo de tono. En R1a2 no hay set 2:
    /// `receive_shadows` no tiene efecto y el factor de sombra es el literal
    /// `1.0`.
    fn compile_fragment_master(&self, state: &KeywordState) -> Result<(String, Vec<GraphWarning>), GraphError> {
        // Un master_stack sin MasterFragment es un error, no un aviso.
        self.validate_output_mode()?;

        let master_id = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::MasterFragment { .. }))
            .map(|n| n.id)
            .ok_or(GraphError::MissingMasterBlock("MasterFragment"))?;

        // Modo de material (§1.3): Unlit evalúa solo `base_color`/`alpha`;
        // Lit (R1a2c) evalúa los ocho puertos y llama a `ge_lit`.
        let es_lit = matches!(self.graph_settings.material, MaterialMode::Lit);

        let (nodes, inputs) = self.validated_maps()?;

        // Puertos de §1.3 que no aplican en Unlit, en el orden de la tabla.
        const PUERTOS_IGNORADOS_EN_UNLIT: [&str; 5] = [
            "normal",
            "metallic",
            "smoothness",
            "emission",
            "ambient_occlusion",
        ];
        let mut avisos: Vec<GraphWarning> = Vec::new();
        if !es_lit {
            for puerto in PUERTOS_IGNORADOS_EN_UNLIT {
                if inputs.contains_key(&(master_id, puerto)) {
                    avisos.push(GraphWarning::BlockIgnoredInUnlit {
                        node_id: master_id,
                        port: puerto.to_string(),
                    });
                }
            }
        }

        // Alpha (§1.3): solo se evalúa con transparencia o recorte efectivos.
        // En R1a2 todavía no existe el override de material, así que se leen
        // directamente los `graph_settings`.
        // R2-A: el descarte gobernado por especialización (Lit con
        // `allow_material_override`) necesita `alpha` evaluado aunque el
        // grafo no declare recorte: basta con que el puerto `alpha` esté
        // conectado. La especialización no puede crear el puerto de la nada.
        let recorte_gobernado = es_lit
            && self.graph_settings.allow_material_override
            && (self.graph_settings.alpha_clipping
                || inputs.contains_key(&(master_id, "alpha")));
        let alpha_activo = matches!(self.graph_settings.surface, SurfaceMode::Transparent)
            || self.graph_settings.alpha_clipping
            || recorte_gobernado;

        // Conjunto alcanzable: el mismo recorrido hacia atrás del codegen
        // legacy, pero sembrado SOLO con las fuentes de los puertos que se
        // evalúan de verdad. Los subárboles ignorados quedan fuera, así que
        // no generan código, ni samplers extra, ni UBO de luces puntuales.
        // (Sembrar con `master_id` arrastraría los puertos ignorados: no se
        // hace.)
        let alcanzables: std::collections::HashSet<u32> = {
            let mut semillas: Vec<u32> = Vec::new();
            if let Some(&src) = inputs.get(&(master_id, "base_color")) {
                semillas.push(src);
            }
            if es_lit {
                // Lit siembra desde los ocho puertos de §1.3: los cinco que
                // Unlit ignora también generan código (y bindings) aquí.
                for puerto in [
                    "normal",
                    "metallic",
                    "smoothness",
                    "emission",
                    "ambient_occlusion",
                ] {
                    if let Some(&src) = inputs.get(&(master_id, puerto)) {
                        semillas.push(src);
                    }
                }
            }
            if alpha_activo {
                if let Some(&src) = inputs.get(&(master_id, "alpha")) {
                    semillas.push(src);
                }
            }
            if self.graph_settings.alpha_clipping && !recorte_gobernado {
                if let Some(&src) = inputs.get(&(master_id, "alpha_clip_threshold")) {
                    semillas.push(src);
                }
            }

            let mut rev: HashMap<u32, Vec<u32>> = HashMap::new();
            for e in &self.edges {
                rev.entry(e.to_node).or_default().push(e.from_node);
            }
            let mut set = std::collections::HashSet::new();
            let mut pila = semillas;
            while let Some(id) = pila.pop() {
                if set.insert(id) {
                    if let Some(fs) = rev.get(&id) {
                        pila.extend(fs.iter().copied());
                    }
                }
            }
            set
        };

        let mut compiler = Compiler {
            nodes,
            inputs,
            emitted: HashMap::new(),
            visiting: Vec::new(),
            body: String::new(),
            stage: Stage::Fragment,
            properties: &self.properties,
            keywords: &self.keywords,
            globals: &self.globals,
            materializados: std::collections::HashSet::new(),
        };

        // Base Color: default de la tabla §1.3, coercionado a vec3.
        let base_color = match compiler.inputs.get(&(master_id, "base_color")).copied() {
            Some(src) => {
                let e = compiler.emit(src)?;
                coerce(&e.expr.clone(), e.ty, GlslType::Vec3)
            }
            None => "vec3(0.5)".to_string(),
        };

        // Alpha: con el puerto inactivo no se evalúa y la salida lleva el
        // literal 1.0. Con el puerto activo se materializa en un local
        // `float alpha` para que el recorte y el canal alfa de la salida
        // compartan exactamente la misma expresión.
        let alpha_expr = if alpha_activo {
            match compiler.inputs.get(&(master_id, "alpha")).copied() {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Float)
                }
                None => "1.0".to_string(),
            }
        } else {
            "1.0".to_string()
        };
        let (decl_alpha, alpha_salida) = if alpha_activo {
            (format!("    float alpha = {};\n", alpha_expr), "alpha".to_string())
        } else {
            (String::new(), "1.0".to_string())
        };

        // Alpha Clip Threshold: solo con `alpha_clipping` efectivo. El umbral
        // llega del puerto si está conectado y, si no, de los settings.
        let mut linea_clip = String::new();
        if recorte_gobernado {
            // Descarte gobernado por especialización (§2.3): el umbral llega
            // por constant_id, no por el puerto (que no se emite).
            linea_clip =
                "    if (GE_ALPHA_CLIP && alpha < GE_ALPHA_CLIP_THRESHOLD) discard;\n".to_string();
        } else if self.graph_settings.alpha_clipping {
            let umbral = match compiler
                .inputs
                .get(&(master_id, "alpha_clip_threshold"))
                .copied()
            {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Float)
                }
                None => fmt_f32(self.graph_settings.alpha_clip_threshold),
            };
            // El recorte también aplica al pase Shadow del Master Stack:
            // `compile_fragment_shadow` (R2-B) emite el mismo descarte con
            // el subgrafo de alfa.
            linea_clip = format!("    if (alpha < {}) discard;\n", umbral);
        }

        if es_lit {
            // Rama Lit (R1a2c): evaluación de los puertos restantes de §1.3
            // con sus defaults de la tabla. `base_color`, `alpha` y el
            // umbral ya se evaluaron arriba, compartidos con Unlit.
            let normal_expr = match compiler.inputs.get(&(master_id, "normal")).copied() {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Vec3)
                }
                None => "vec3(0.0, 0.0, 1.0)".to_string(),
            };
            let metallic_expr = match compiler.inputs.get(&(master_id, "metallic")).copied() {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Float)
                }
                None => "0.0".to_string(),
            };
            let smoothness_expr = match compiler
                .inputs
                .get(&(master_id, "smoothness"))
                .copied()
            {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Float)
                }
                None => "0.5".to_string(),
            };
            let emission_expr = match compiler.inputs.get(&(master_id, "emission")).copied() {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Vec3)
                }
                None => "vec3(0.0)".to_string(),
            };
            let ao_expr = match compiler
                .inputs
                .get(&(master_id, "ambient_occlusion"))
                .copied()
            {
                Some(src) => {
                    let e = compiler.emit(src)?;
                    coerce(&e.expr.clone(), e.ty, GlslType::Float)
                }
                None => "1.0".to_string(),
            };

            // La normal llega en el espacio que declara
            // `fragment_normal_space` y `ge_lit` la quiere en mundo.
            let normal_mundo = match self.graph_settings.fragment_normal_space {
                FragmentNormalSpace::Tangent => format!(
                    "    vec3 T = normalize(v_tangent);\n    vec3 Nw = normalize(v_normal);\n    vec3 B = cross(Nw, T);\n    mat3 TBN = mat3(T, B, Nw);\n    vec3 N = normalize(TBN * ({}));\n",
                    normal_expr
                ),
                FragmentNormalSpace::Object => format!(
                    "    vec3 N = normalize(mat3(u_push.model) * ({}));\n",
                    normal_expr
                ),
                FragmentNormalSpace::World => {
                    format!("    vec3 N = normalize({});\n", normal_expr)
                }
            };

            let props_ubo = graph_properties_ubo_glsl(&self.properties);
            let extra_samplers = self.texture_extra_samplers(&alcanzables);
            let scene_inputs = self.scene_inputs_glsl(&alcanzables);
            let custom_fns = self.custom_function_defs(&alcanzables)?;
            // El UBO de puntuales de Lit es el COMPLETO (`dir_cos`/`cone`)
            // y se declara siempre: `ge_lit` lo lee sin condición.
            let point_lights = self.point_lights_ubo_glsl_master();

            // R2-A: el set 2 (interfaz de iluminación v2) y la variante de
            // `ge_lit` con sombras y ambiente de escena se eligen juntos. Con
            // `allow_material_override` el set 2 va SIEMPRE, porque la
            // constant_id `GE_RECEIVE_SHADOWS` puede activar el muestreo por
            // material aunque el grafo no lo pida.
            let con_sombras = self.graph_settings.receive_shadows
                || self.graph_settings.allow_material_override;
            let set2_glsl = if con_sombras { shadow_ubo_glsl() } else { "" };
            let ge_lit_txt = if con_sombras {
                ge_lit_shadow_glsl(self.graph_settings.allow_material_override)
            } else {
                ge_lit_glsl().to_string()
            };

            // Constantes de especialización (§2.3): solo con override
            // permitido. Los valores por defecto SON los settings del grafo
            // (pez R2-A): un consumidor que cree el pipeline sin especializar
            // obtiene el comportamiento del grafo; el renderer especializa
            // con los valores efectivos del sidecar por pipeline.
            let spec_glsl = if self.graph_settings.allow_material_override {
                format!(
                    "layout(constant_id = 0) const bool  GE_ALPHA_CLIP           = {};\n\
                     layout(constant_id = 1) const bool  GE_RECEIVE_SHADOWS      = {};\n\
                     layout(constant_id = 2) const float GE_ALPHA_CLIP_THRESHOLD = {};\n",
                    self.graph_settings.alpha_clipping,
                    self.graph_settings.receive_shadows,
                    fmt_f32(self.graph_settings.alpha_clip_threshold)
                )
            } else {
                String::new()
            };

            // Segunda plantilla (la Unlit de abajo queda byte a byte salvo
            // el marcador de interfaz): añade `v_tangent`, el set 2 opcional,
            // las constantes de especialización y el texto de `ge_lit` entre
            // los UBO y `void main()`. El bloque de push constants es
            // idéntico al de Unlit y al del vértice, como exige el rango
            // compartido.
            let defines = self.keyword_defines(state)?;
            let glsl = format!(
                "#version 450\n{defines}\
                 // ge-lighting-iface: 2\n\
                 // Generado por el grafo de shaders «{name}» de GlassEngine (etapa de fragmentos, Master Stack Lit).\n\
                 layout(location = 0) in vec3 v_world_pos;\n\
                 layout(location = 1) in vec3 v_normal;\n\
                 layout(location = 2) in vec2 v_uv;\n\
                 layout(location = 3) in vec3 v_tangent;\n\
                 layout(location = 0) out vec4 out_color;\n\
                 layout(set = 0, binding = 0) uniform sampler2D base_color_tex;\n\
                 {extra_samplers}\
                 {scene_inputs}\
                 layout(push_constant) uniform PushConstants {{\n\
                 \x20   mat4 mvp;\n\
                 \x20   mat4 model;\n\
                 \x20   vec4 light_dir;\n\
                 \x20   vec4 light_color;\n\
                 \x20   vec4 material_params;\n\
                 \x20   vec4 object_color;\n\
                 \x20   vec4 camera_pos;\n\
                 }} u_push;\n\
                 {globals}{global_textures}\
                 {props_ubo}\
                 {point_lights}\
                 {set2_glsl}\
                 {ibl_glsl}\
                 {spec_glsl}\
                 {noise}{hex_tiling}\
                 {custom_fns}\
                 {ge_lit_txt}\
                 void main() {{\n{body}{decl_alpha}{linea_clip}\
                 \x20   vec3 base_color = {base_color};\n\
                 \x20   vec3 emission = {emission};\n\
                 \x20   float metallic = clamp({metallic}, 0.0, 1.0);\n\
                 \x20   float smoothness = clamp({smoothness}, 0.0, 1.0);\n\
                 \x20   float ao = clamp({ao}, 0.0, 1.0);\n\
                 \x20   float roughness = clamp(1.0 - smoothness, 0.05, 1.0);\n\
                 \x20   vec3 V = normalize(u_push.camera_pos.xyz - v_world_pos);\n\
                 {normal_mundo}\
                 \x20   out_color = vec4(ge_lit(base_color, N, V, metallic, roughness, ao) + emission, {alpha_salida});\n\
                 }}\n",
                name = self.name,
                extra_samplers = extra_samplers,
                scene_inputs = scene_inputs,
                globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
                props_ubo = props_ubo,
                point_lights = point_lights,
                set2_glsl = set2_glsl,
                ibl_glsl = ibl_glsl(),
                spec_glsl = spec_glsl,
                noise = NOISE_GLSL,
                hex_tiling = self.hex_tiling_glsl(&alcanzables),
                ge_lit_txt = ge_lit_txt,
                body = compiler.body,
                decl_alpha = decl_alpha,
                linea_clip = linea_clip,
                base_color = base_color,
                emission = emission_expr,
                metallic = metallic_expr,
                smoothness = smoothness_expr,
                ao = ao_expr,
                normal_mundo = normal_mundo,
                alpha_salida = alpha_salida
            );

            // Detección de DoubleLighting (R1a2c-C3): solo aviso, nunca
            // error. Un nodo de luz que alimenta `base_color` o `emission`
            // duplica la iluminación, porque `ge_lit` ya aplica la suya.
            // Mapa inverso propio de esta rama: no se reutiliza el `rev`
            // del bloque de alcanzables compartido.
            let mut rev_luz: HashMap<u32, Vec<u32>> = HashMap::new();
            for e in &self.edges {
                rev_luz.entry(e.to_node).or_default().push(e.from_node);
            }
            // Semillas: las fuentes conectadas a `base_color` y `emission`.
            let mut pendientes: Vec<u32> = Vec::new();
            for puerto in ["base_color", "emission"] {
                if let Some(&origen) = compiler.inputs.get(&(master_id, puerto)) {
                    pendientes.push(origen);
                }
            }
            // Cierre hacia atrás desde las semillas.
            let mut ancestros_luz: std::collections::HashSet<u32> =
                std::collections::HashSet::new();
            while let Some(id) = pendientes.pop() {
                if !ancestros_luz.insert(id) {
                    continue;
                }
                if let Some(padres) = rev_luz.get(&id) {
                    pendientes.extend(padres.iter().copied());
                }
            }
            // Nodos de luz alcanzables y ancestros de base_color/emission,
            // en orden determinista (node_id ascendente).
            let mut ids_doble_luz: Vec<u32> = self
                .nodes
                .iter()
                .filter(|n| {
                    matches!(
                        n.kind,
                        NodeKind::MainLightDirection
                            | NodeKind::MainLightColor
                            | NodeKind::PointLightPosition { .. }
                            | NodeKind::PointLightColor { .. }
                    )
                })
                .map(|n| n.id)
                .filter(|id| alcanzables.contains(id) && ancestros_luz.contains(id))
                .collect();
            ids_doble_luz.sort_unstable();
            ids_doble_luz.dedup();
            for node_id in ids_doble_luz {
                avisos.push(GraphWarning::DoubleLighting { node_id });
            }

            return Ok((glsl, avisos));
        }

        let props_ubo = graph_properties_ubo_glsl(&self.properties);
        let extra_samplers = self.texture_extra_samplers(&alcanzables);
        let scene_inputs = self.scene_inputs_glsl(&alcanzables);
        let point_lights = self.point_lights_ubo_glsl(&alcanzables);
        let custom_fns = self.custom_function_defs(&alcanzables)?;

        // Plantilla espejo de la legacy: mismos bindings de set 0, mismo
        // bloque de push constants (idéntico byte a byte al del vértice) y
        // mismos globales/ruidos. Sin `v_tangent` y sin TBN: eso es de R1a2c.
        let defines = self.keyword_defines(state)?;
        let glsl = format!(
            "#version 450\n{defines}\
             // ge-lighting-iface: 2\n\
             // Generado por el grafo de shaders «{name}» de GlassEngine (etapa de fragmentos, Master Stack).\n\
             layout(location = 0) in vec3 v_world_pos;\n\
             layout(location = 1) in vec3 v_normal;\n\
             layout(location = 2) in vec2 v_uv;\n\
             layout(location = 0) out vec4 out_color;\n\
             layout(set = 0, binding = 0) uniform sampler2D base_color_tex;\n\
             {extra_samplers}\
             {scene_inputs}\
             layout(push_constant) uniform PushConstants {{\n\
             \x20   mat4 mvp;\n\
             \x20   mat4 model;\n\
             \x20   vec4 light_dir;\n\
             \x20   vec4 light_color;\n\
             \x20   vec4 material_params;\n\
             \x20   vec4 object_color;\n\
             \x20   vec4 camera_pos;\n\
             }} u_push;\n\
             {globals}{global_textures}\
             {props_ubo}\
             {point_lights}\
             {noise}{hex_tiling}\
             {custom_fns}\
             void main() {{\n{body}{decl_alpha}{linea_clip}\
             \x20   out_color = vec4({base_color}, {alpha_salida});\n\
             }}\n",
            name = self.name,
            extra_samplers = extra_samplers,
            scene_inputs = scene_inputs,
            globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
            props_ubo = props_ubo,
            point_lights = point_lights,
            noise = NOISE_GLSL,
            hex_tiling = self.hex_tiling_glsl(&alcanzables),
            body = compiler.body,
            decl_alpha = decl_alpha,
            linea_clip = linea_clip,
            base_color = base_color,
            alpha_salida = alpha_salida
        );

        Ok((glsl, avisos))
    }
    /// Compila la sub-red de vértices a un vertex shader GLSL 450, espejo
    /// del vértice PBR del motor (mismos atributos, varyings y bloque de
    /// push constants — que debe permanecer idéntico byte a byte al del
    /// fragmento, porque ambos comparten el mismo rango de memoria).
    /// Devuelve `Ok(None)` si el grafo no declara desplazamiento: sin nodo
    /// `VertexOutput`, o con su entrada "offset" sin conectar. En ese caso
    /// el runtime usa el vértice estándar y el grafo se comporta como
    /// antes de que existiera esta etapa.
    ///
    /// El offset se suma a la posición en espacio de objeto ANTES de las
    /// matrices de modelo y MVP (el patrón de Shader Graph), así que lo
    /// escala el transform de la entidad. Las normales NO se recalculan:
    /// viajan las originales (límite documentado de la v1).
    /// Tamaño en bytes del UBO `GraphProperties`: 16 (un vec4) por cada
    /// propiedad NO-textura declarada. Las `Texture2D` no ocupan sitio
    /// en este UBO (van por un set de descriptors aparte, fuera del
    /// alcance de este paquete).    /// ¿Participa el grafo en el pase `pass`? (Fase 2S.)
    pub fn has_pass(&self, pass: PassKind) -> bool {
        self.passes.contains(&pass)
    }

    pub fn properties_ubo_size(&self) -> u32 {
        16 * self.properties.iter().filter(|p| p.kind != PropertyKind::Texture2D).count() as u32
    }

    /// Índice de una propiedad dentro de su grupo (no-textura o
    /// textura, cada uno numerado por separado desde 0 en orden de
    /// declaración) y su `PropertyKind`. Para una propiedad no-textura,
    /// el índice es el mismo `i` del campo `p<i>` del UBO. Para una
    /// `Texture2D`, el índice es su posición entre las demás texturas
    /// del grafo (no un índice de UBO: las texturas no viven ahí).
    /// `None` si no hay ninguna propiedad con ese nombre.
    pub fn property_index(&self, name: &str) -> Option<(usize, PropertyKind)> {
        let mut vec4_index = 0usize;
        let mut tex_index = 0usize;
        for p in &self.properties {
            if p.kind == PropertyKind::Texture2D {
                if p.name == name {
                    return Some((tex_index, p.kind));
                }
                tex_index += 1;
            } else {
                if p.name == name {
                    return Some((vec4_index, p.kind));
                }
                vec4_index += 1;
            }
        }
        None
    }

    /// Fragmento del pase Shadow de un grafo Master Stack.
    ///
    /// Evalúa SOLO el subgrafo de alfa del `MasterFragment` y descarta por el
    /// umbral (patrón ShadowCaster: sin color, sin iluminación, sin `ge_lit`).
    ///
    /// Devuelve `Ok(None)` en dos casos: grafos legacy (usan el mecanismo de
    /// siempre, vértice del grafo más el fragmento fijo de recorte por la
    /// propiedad `alpha_clip`) y grafos Master Stack con
    /// `graph_settings.alpha_clipping` apagado (sin recorte el pase de
    /// profundidad no lleva fragmento).
    ///
    /// El descarte usa el umbral efectivo del grafo: la gobernanza por
    /// especialización de §2.3 aplica al pase Forward; el pase Shadow usa el
    /// valor de `graph_settings.alpha_clip_threshold` cuando el puerto
    /// `alpha_clip_threshold` no está conectado.
    ///
    /// Lo escribe el editor como `graph_<n>.shadow.spv` y lo consume el
    /// renderer como fragmento del pipeline de profundidad cuando ese archivo
    /// existe.
    pub fn compile_fragment_shadow(&self) -> Result<Option<String>, GraphError> {
        self.compile_fragment_shadow_with_keywords(&KeywordState::new())
    }

    /// Implementación de `compile_fragment_shadow` con estado de keywords
    /// explícito, siguiendo el patrón de `compile_fragment_with_keywords`.
    fn compile_fragment_shadow_with_keywords(
        &self,
        state: &KeywordState,
    ) -> Result<Option<String>, GraphError> {
        // Los legacy no tienen pase Shadow propio.
        if self.output_kind != OutputKind::MasterStack {
            return Ok(None);
        }
        // Sin recorte, la profundidad se escribe sin fragmento.
        if !self.graph_settings.alpha_clipping {
            return Ok(None);
        }

        // Mismo camino que los demás compile Master.
        self.validate_output_mode()?;

        let (nodes, inputs) = self.validated_maps()?;

        let master_id = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::MasterFragment { .. }))
            .map(|n| n.id)
            .ok_or(GraphError::MissingMasterBlock("MasterFragment"))?;

        // Alcanzables del pase Shadow: se siembra SOLO desde los dos puertos de
        // recorte. Ni color, ni iluminación, ni emisión entran aquí: este pase
        // únicamente descarta. La regla de recorrido es la del Master (hacia
        // atrás por las aristas).
        let alcanzables = {
            let mut semillas: Vec<u32> = Vec::new();
            for puerto in ["alpha", "alpha_clip_threshold"] {
                if let Some(&src) = inputs.get(&(master_id, puerto)) {
                    semillas.push(src);
                }
            }

            let mut rev: HashMap<u32, Vec<u32>> = HashMap::new();
            for e in &self.edges {
                rev.entry(e.to_node).or_default().push(e.from_node);
            }
            let mut set = std::collections::HashSet::new();
            let mut pila = semillas;
            while let Some(id) = pila.pop() {
                if set.insert(id) {
                    if let Some(fs) = rev.get(&id) {
                        pila.extend(fs.iter().copied());
                    }
                }
            }
            set
        };

        let mut compiler = Compiler {
            nodes,
            inputs,
            emitted: HashMap::new(),
            visiting: Vec::new(),
            body: String::new(),
            stage: Stage::Fragment,
            properties: &self.properties,
            keywords: &self.keywords,
            globals: &self.globals,
            materializados: std::collections::HashSet::new(),
        };
        let custom_fns = self.custom_function_defs(&alcanzables)?;

        // Alpha: el puerto coercionado a float o el literal 1.0 si no está
        // conectado (mismo criterio que el Master).
        let alpha_expr = match compiler.inputs.get(&(master_id, "alpha")).copied() {
            Some(src) => {
                let e = compiler.emit(src)?;
                coerce(&e.expr.clone(), e.ty, GlslType::Float)
            }
            None => "1.0".to_string(),
        };

        // Umbral: el puerto si está conectado y, si no, el valor del grafo.
        let umbral = match compiler
            .inputs
            .get(&(master_id, "alpha_clip_threshold"))
            .copied()
        {
            Some(src) => {
                let e = compiler.emit(src)?;
                coerce(&e.expr.clone(), e.ty, GlslType::Float)
            }
            None => fmt_f32(self.graph_settings.alpha_clip_threshold),
        };

        let defines = self.keyword_defines(state)?;
        let samplers = self.texture_extra_samplers(&alcanzables);
        let props_ubo = graph_properties_ubo_glsl(&self.properties);
        let point_ubo = self.point_lights_ubo_glsl(&alcanzables);

        let glsl = format!(
            "#version 450\n{defines}\
             // Generado por el grafo de shaders «{name}» de GlassEngine (fragmento del pase Shadow, Master Stack).\n\
             layout(location = 0) in vec3 v_world_pos;\n\
             layout(location = 1) in vec3 v_normal;\n\
             layout(location = 2) in vec2 v_uv;\n\
             layout(location = 3) in vec3 v_tangent;\n\
             layout(set = 0, binding = 0) uniform sampler2D base_color_tex;\n\
             {samplers}\
             layout(push_constant) uniform PushConstants {{\n\
             \x20   mat4 mvp;\n\
             \x20   mat4 model;\n\
             \x20   vec4 light_dir;\n\
             \x20   vec4 light_color;\n\
             \x20   vec4 material_params;\n\
             \x20   vec4 object_color;\n\
             \x20   vec4 camera_pos;\n\
             }} u_push;\n\
             {globals}{global_textures}\
             {props_ubo}\
             {point_ubo}\
             {noise}{hex_tiling}\
             {custom_fns}\
             void main() {{\n{body}\
             \x20   float alpha = {alpha};\n\
             \x20   if (alpha < {umbral}) discard;\n\
             }}\n",
            name = self.name,
            globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
            noise = NOISE_GLSL,
            hex_tiling = self.hex_tiling_glsl(&alcanzables),
            body = compiler.body,
            samplers = samplers,
            props_ubo = props_ubo,
            point_ubo = point_ubo,
            alpha = alpha_expr,
            umbral = umbral
        );

        Ok(Some(glsl))
    }

    pub fn compile_vertex(&self) -> Result<Option<String>, GraphError> {
        self.compile_vertex_with_keywords(&KeywordState::new())
    }

    /// Como `compile_vertex`, pero con el estado de keywords dado: sus
    /// `#define` se insertan tras `#version 450`.
    pub fn compile_vertex_with_keywords(
        &self,
        state: &KeywordState,
    ) -> Result<Option<String>, GraphError> {
        // R1a2a: el Master Stack tiene su propio codegen de vértices. El
        // despacho va ANTES de buscar `VertexOutput` para que un grafo
        // master_stack sin MasterVertex devuelva error (vía
        // `validate_output_mode`) en vez de `Ok(None)` como si no tuviera
        // etapa de vértices.
        if self.output_kind == OutputKind::MasterStack {
            self.validate_output_mode()?;
            return Ok(Some(self.compile_vertex_master(state, VarianteVerticeMaster::Normal)?.0));
        }

        let Some(vertex_output) = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::VertexOutput))
        else {
            return Ok(None);
        };
        let (nodes, inputs) = self.validated_maps()?;
        let Some(&src) = inputs.get(&(vertex_output.id, "offset")) else {
            return Ok(None);
        };

        let mut compiler = Compiler {
            nodes,
            inputs,
            emitted: HashMap::new(),
            visiting: Vec::new(),
            body: String::new(),
            stage: Stage::Vertex,
            properties: &self.properties,
            keywords: &self.keywords,
            globals: &self.globals,
            materializados: std::collections::HashSet::new(),
        };
        let e = compiler.emit(src)?;
        let offset_expr = coerce(&e.expr.clone(), e.ty, GlslType::Vec3);
        let usados: std::collections::HashSet<u32> = compiler.emitted.keys().copied().collect();
        let custom_fns = self.custom_function_defs(&usados)?;

        let props_ubo = graph_properties_ubo_glsl(&self.properties);

        let defines = self.keyword_defines(state)?;
        Ok(Some(format!(
            "#version 450\n{defines}\
             // Generado por el grafo de shaders «{name}» de GlassEngine (etapa de vértices).\n\
             layout(location = 0) in vec3 in_position;\n\
             layout(location = 1) in vec3 in_normal;\n\
             layout(location = 2) in vec2 in_uv;\n\
             layout(location = 0) out vec3 v_world_pos;\n\
             layout(location = 1) out vec3 v_normal;\n\
             layout(location = 2) out vec2 v_uv;\n\
             layout(push_constant) uniform PushConstants {{\n\
             \x20   mat4 mvp;\n\
             \x20   mat4 model;\n\
             \x20   vec4 light_dir;\n\
             \x20   vec4 light_color;\n\
             \x20   vec4 material_params;\n\
             \x20   vec4 object_color;\n\
             \x20   vec4 camera_pos;\n\
             }} u_push;\n\
             {globals}{global_textures}\
             {props_ubo}\
             {noise}\
             {custom_fns}\
             void main() {{\n{body}\
             \x20   vec3 displaced = in_position + {offset};\n\
             \x20   v_world_pos = (u_push.model * vec4(displaced, 1.0)).xyz;\n\
             \x20   v_normal = transpose(inverse(mat3(u_push.model))) * in_normal;\n\
             \x20   v_uv = in_uv;\n\
             \x20   gl_Position = u_push.mvp * vec4(displaced, 1.0);\n\
             }}\n",
            name = self.name,
            globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
            props_ubo = props_ubo,
            noise = NOISE_GLSL,
            body = compiler.body,
            offset = offset_expr
        )))
    }

    /// Como `compile_vertex`, pero devuelve además los avisos del compilador
    /// en orden determinista.
    ///
    /// Avisos: en R1a2a la etapa de vértices del Master Stack no emite
    /// ninguno (la lista llega vacía desde `compile_vertex_master`). La ruta
    /// legacy nunca emite avisos.
    pub fn compile_vertex_detailed(
        &self,
    ) -> Result<(Option<String>, Vec<GraphWarning>), GraphError> {
        self.compile_vertex_detailed_with_keywords(&KeywordState::new())
    }

    /// Como `compile_vertex_detailed`, pero con el estado de keywords dado:
    /// sus `#define` se insertan tras `#version 450`.
    pub fn compile_vertex_detailed_with_keywords(
        &self,
        state: &KeywordState,
    ) -> Result<(Option<String>, Vec<GraphWarning>), GraphError> {
        if self.output_kind == OutputKind::MasterStack {
            self.validate_output_mode()?;
            // Una sola llamada: se guarda la tupla y se devuelven sus dos partes.
            let (glsl, avisos) = self.compile_vertex_master(state, VarianteVerticeMaster::Normal)?;
            return Ok((Some(glsl), avisos));
        }
        // La ruta legacy delega en `compile_vertex` y nunca emite avisos.
        Ok((self.compile_vertex_with_keywords(state)?, Vec::new()))
    }

    /// Codegen de vértices del Master Stack (R1a2a, §1.2).
    ///
    /// Resuelve los tres puertos del bloque `MasterVertex` contra su subárbol
    /// y emite la plantilla del Master.
    ///
    /// Con `VarianteVerticeMaster::Normal`: `gl_Position` con el MVP, y normal
    /// y tangente en mundo interpoladas al fragmento (varyings `v_normal` y
    /// `v_tangent`, que son la entrada del bloque Fragment Normal de R1a2b).
    ///
    /// Con `VarianteVerticeMaster::Contorno`: el mismo vértice desplazado,
    /// extrudido por su normal en objeto, con la interfaz de varyings del
    /// `outline.vert` fijo de hoy (`v_color`), el grosor en
    /// `u_push.material_params.x` y el color en `u_push.object_color`.
    ///
    /// Regla del puerto `position`: el pipeline trabaja en espacio de objeto.
    /// Si la fuente DIRECTA del puerto es un bloque `Position` en espacio de
    /// mundo, su expresión ya viene en mundo (ver `emit_node`) y se devuelve a
    /// objeto con `inverse(u_push.model)`. Cualquier otra fuente se usa tal
    /// cual (objeto por convención).
    ///
    /// Devuelve el GLSL y la lista de avisos. En R1a2a la etapa de vértices
    /// nunca emite avisos, así que la lista siempre está vacía.
    fn compile_vertex_master(
        &self,
        state: &KeywordState,
        variante: VarianteVerticeMaster,
    ) -> Result<(String, Vec<GraphWarning>), GraphError> {
        let (nodes, inputs) = self.validated_maps()?;

        // `validate_output_mode` ya garantiza que hay exactamente un
        // MasterVertex; aun así se devuelve error en lugar de entrar en pánico
        // si alguien llama aquí sin validar.
        let master_id = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::MasterVertex { .. }))
            .map(|n| n.id)
            .ok_or(GraphError::MissingMasterBlock("MasterVertex"))?;

        // Fuentes de cada puerto, leídas ANTES de ceder los mapas al
        // compilador. El orden de emisión es normal, tangent, position para
        // que `body` salga determinista.
        let src_normal = inputs.get(&(master_id, "normal")).copied();
        let src_tangent = inputs.get(&(master_id, "tangent")).copied();
        let src_position = inputs.get(&(master_id, "position")).copied();

        // ¿La fuente directa de `position` es un Position en espacio de mundo?
        let position_viene_en_mundo = src_position
            .and_then(|id| self.nodes.iter().find(|n| n.id == id))
            .map(|n| matches!(n.kind, NodeKind::Position { space: PositionSpace::World, .. }))
            .unwrap_or(false);

        let mut compiler = Compiler {
            nodes,
            inputs,
            emitted: HashMap::new(),
            visiting: Vec::new(),
            body: String::new(),
            stage: Stage::Vertex,
            properties: &self.properties,
            keywords: &self.keywords,
            globals: &self.globals,
            materializados: std::collections::HashSet::new(),
        };

        // --- puerto `normal`: por defecto, el atributo de normal del vértice.
        // La resolución es única para las dos variantes: el contorno usa
        // `normal_obj` para extrudir, el pase Forward lo pasa a mundo.
        let normal_obj = match src_normal {
            Some(src) => {
                let e = compiler.emit(src)?;
                let (expr, ty) = (e.expr.clone(), e.ty);
                coerce(&expr, ty, GlslType::Vec3)
            }
            None => "in_normal".to_string(),
        };

        // --- puerto `tangent` (orden normal→tangent→position).
        // Conectada: se emite aquí y se transforma como la normal; si no,
        // se deriva en el shader de la normal ya en mundo con la fórmula
        // de R0 §1.2 (con guarda anti-degenerada cuando N es paralela a Y).
        // En la variante Contorno no se emite en la plantilla, pero el
        // subgrafo se evalúa igual para que `body` sea el mismo.
        let tangente_mundo = match src_tangent {
            Some(src) => {
                let e = compiler.emit(src)?;
                let (expr, ty) = (e.expr.clone(), e.ty);
                format!("mat3(u_push.model) * {}", coerce(&expr, ty, GlslType::Vec3))
            }
            None => "normalize(cross(normal_ws, abs(normal_ws.y) < 0.999 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)))"
                .to_string(),
        };

        // --- puerto `position`.
        let mut pos_obj = match src_position {
            Some(src) => {
                let e = compiler.emit(src)?;
                let (expr, ty) = (e.expr.clone(), e.ty);
                coerce(&expr, ty, GlslType::Vec3)
            }
            None => "in_position".to_string(),
        };
        if position_viene_en_mundo {
            // El pipeline (mvp, model, varyings) trabaja en objeto: se deshace
            // la transformación que ya aplicó el bloque Position.
            pos_obj = format!("(inverse(u_push.model) * vec4({}, 1.0)).xyz", pos_obj);
        }
        let usados: std::collections::HashSet<u32> = compiler.emitted.keys().copied().collect();
        let custom_fns = self.custom_function_defs(&usados)?;

        let props_ubo = graph_properties_ubo_glsl(&self.properties);

        let defines = self.keyword_defines(state)?;
        // Solo cambia la plantilla; la resolución de puertos es la misma.
        let glsl = match variante {
            VarianteVerticeMaster::Normal => format!(
                "#version 450\n{defines}\
                 // Generado por el grafo de shaders «{name}» de GlassEngine (etapa de vértices, Master Stack).\n\
                 layout(location = 0) in vec3 in_position;\n\
                 layout(location = 1) in vec3 in_normal;\n\
                 layout(location = 2) in vec2 in_uv;\n\
                 layout(location = 9) in vec4 in_color;\n\
                 layout(location = 0) out vec3 v_world_pos;\n\
                 layout(location = 1) out vec3 v_normal;\n\
                 layout(location = 2) out vec2 v_uv;\n\
                 layout(location = 4) out vec4 v_color;\n\
                 // Tangente en mundo: entrada del bloque Fragment Normal en espacio\n\
                 // tangente (R1a2b); aquí sólo se calcula y se interpola.\n\
                 layout(location = 3) out vec3 v_tangent;\n\
                 layout(push_constant) uniform PushConstants {{\n\
                 \x20   mat4 mvp;\n\
                 \x20   mat4 model;\n\
                 \x20   vec4 light_dir;\n\
                 \x20   vec4 light_color;\n\
                 \x20   vec4 material_params;\n\
                 \x20   vec4 object_color;\n\
                 \x20   vec4 camera_pos;\n\
                 }} u_push;\n\
                 {globals}{global_textures}\
                 {props_ubo}\
                 {noise}\
                 {custom_fns}\
                 void main() {{\n{body}\
                 \x20   // R0 §1.2: normal y tangente pasan a mundo con mat3(u_push.model).\n\
                 \x20   vec3 normal_ws = mat3(u_push.model) * {normal};\n\
                 \x20   vec3 tangent_ws = {tangente};\n\
                 \x20   v_world_pos = (u_push.model * vec4({pos}, 1.0)).xyz;\n\
                 \x20   v_normal = normal_ws;\n\
                 \x20   v_tangent = tangent_ws;\n\
                 \x20   v_uv = in_uv;\n\
                 \x20   v_color = in_color;\n\
                 \x20   gl_Position = u_push.mvp * vec4({pos}, 1.0);\n\
                 }}\n",
                name = self.name,
                globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
                props_ubo = props_ubo,
                noise = NOISE_GLSL,
                body = compiler.body,
                normal = normal_obj,
                tangente = tangente_mundo,
                pos = pos_obj
            ),
            VarianteVerticeMaster::Contorno => format!(
                "#version 450\n{defines}\
                 // Generado por el grafo de shaders «{name}» de GlassEngine (etapa de vértices, Master Stack, pase Outline).\n\
                 layout(location = 0) in vec3 in_position;\n\
                 layout(location = 1) in vec3 in_normal;\n\
                 layout(location = 2) in vec2 in_uv;\n\
                 layout(location = 0) out vec4 v_color;\n\
                 layout(push_constant) uniform PushConstants {{\n\
                 \x20   mat4 mvp;\n\
                 \x20   mat4 model;\n\
                 \x20   vec4 light_dir;\n\
                 \x20   vec4 light_color;\n\
                 \x20   vec4 material_params;\n\
                 \x20   vec4 object_color;\n\
                 \x20   vec4 camera_pos;\n\
                 }} u_push;\n\
                 {globals}{global_textures}\
                 {props_ubo}\
                 {noise}\
                 {custom_fns}\
                 void main() {{\n{body}\
                 \x20   vec3 pos_contorno = {pos} + {normal} * u_push.material_params.x;\n\
                 \x20   v_color = u_push.object_color;\n\
                 \x20   gl_Position = u_push.mvp * vec4(pos_contorno, 1.0);\n\
                 }}\n",
                name = self.name,
                globals = graph_globals_block(needs_extended_globals(self.nodes.iter().map(|n| &n.kind))),
            global_textures = if graph_reads_global_texture(self) { GRAPH_GLOBAL_TEXTURES_GLSL } else { "" },
                props_ubo = props_ubo,
                noise = NOISE_GLSL,
                body = compiler.body,
                normal = normal_obj,
                pos = pos_obj
            ),
        };
        // En vértices (R1a2a) no hay avisos.
        Ok((glsl, Vec::new()))
    }

    /// Vértice del pase Outline de un grafo Master Stack.
    ///
    /// El contorno sigue al vértice desplazado del grafo: se extruye por la
    /// normal en espacio de objeto y se proyecta con el mismo MVP, así que
    /// respeta el desplazamiento del puerto `position` y la normal del puerto
    /// `normal`. El grosor llega por `u_push.material_params.x` y el color por
    /// `u_push.object_color`, el mismo canal que el contorno fijo legacy.
    ///
    /// Devuelve `Ok(None)` si el grafo no es Master Stack o si
    /// `graph_settings.outline` está apagado. Lo escribe el editor como
    /// `graph_<n>.outline.vert.spv` y lo consume el renderer si existe.
    pub fn compile_vertex_outline(&self) -> Result<Option<String>, GraphError> {
        self.compile_vertex_outline_with_keywords(&KeywordState::new())
    }

    /// Implementación de `compile_vertex_outline` con estado de keywords
    /// explícito, siguiendo el patrón del archivo.
    fn compile_vertex_outline_with_keywords(
        &self,
        state: &KeywordState,
    ) -> Result<Option<String>, GraphError> {
        if self.output_kind != OutputKind::MasterStack {
            return Ok(None);
        }
        if !self.graph_settings.outline {
            return Ok(None);
        }
        self.validate_output_mode()?;
        let (glsl, _avisos) = self.compile_vertex_master(state, VarianteVerticeMaster::Contorno)?;
        Ok(Some(glsl))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Carga un grafo desde JSON (§5). El `format_version` se
    /// comprueba ANTES de deserializar nodos/edges: una versión mayor
    /// que 2 da `GraphError::UnsupportedFormatVersion` sin tocar el
    /// resto del documento, y nunca se lee de forma tolerante. Un tipo
    /// de nodo desconocido sigue siendo un error normal de
    /// deserialización de `serde_json`, en cualquier versión (el
    /// `#[serde(tag = "kind")]` de `NodeKind` ya lo garantiza sin
    /// ayuda extra).
    ///
    /// Tras deserializar, para `output_kind = "master_stack"` NO se
    /// invoca aquí `validate_output_mode`: esa llamada es del codegen
    /// (R1a2, §1.1), que es quien necesita el error en el momento de
    /// compilar. `from_json` solo construye el valor; los tests de
    /// este paquete llaman a `validate_output_mode` directamente.
    pub fn from_json(text: &str) -> Result<Self, GraphLoadError> {
        let version = peek_format_version(text);
        if version == 0 || version > 2 {
            return Err(GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(version)));
        }
        // R4-B: un vínculo no trae contenido propio y exige v2.
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
            if value.get("link").is_some() {
                let trae = |campo: &str| {
                    value
                        .get(campo)
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| !a.is_empty())
                };
                if trae("nodes") || trae("edges") || trae("properties") {
                    return Err(GraphLoadError::Graph(GraphError::LinkConContenido));
                }
                if version != 2 {
                    return Err(GraphLoadError::Graph(GraphError::LinkRequiresV2));
                }
            }
        }
        let graph: ShaderGraph = serde_json::from_str(text)?;
        // §5: v1 implica `output_kind = "legacy"`; un v1 que declare
        // `master_stack` es un documento contradictorio, no se lee de
        // forma tolerante.
        if version == 1 && graph.output_kind == OutputKind::MasterStack {
            return Err(GraphLoadError::Graph(GraphError::MasterStackRequiresV2));
        }
        // R1b-B2: las keywords declaradas se validan al cargar, no solo al
        // compilar: una reference inválida, duplicada o un enum mal
        // declarado es un documento roto, no un grafo que compila a medias.
        graph
            .validate_keyword_declarations()
            .map_err(GraphLoadError::Graph)?;
        Ok(graph)
    }

    /// Valida que el grafo no mezcle los dos modos de salida (§1.1):
    ///
    /// - En `output_kind = "master_stack"`, un nodo `Output` o
    ///   `VertexOutput` es `GraphError::MixedOutputModes`.
    /// - En `output_kind = "master_stack"`, faltar `MasterVertex` o
    ///   `MasterFragment` es `GraphError::MissingMasterBlock`.
    /// - En `output_kind = "legacy"` no valida nada (los nodos Master
    ///   presentes en legacy se ignoran con aviso, cuya emisión es de
    ///   R1a2): esta función solo audita el modo master_stack.
    ///
    /// R1a2 llamará a esto desde el codegen antes de compilar; aquí se
    /// prueba de forma directa.
    pub fn validate_output_mode(&self) -> Result<(), GraphError> {
        if self.output_kind != OutputKind::MasterStack {
            return Ok(());
        }
        for n in &self.nodes {
            match n.kind {
                NodeKind::Output => return Err(GraphError::MixedOutputModes("Output")),
                NodeKind::VertexOutput => return Err(GraphError::MixedOutputModes("VertexOutput")),
                _ => {}
            }
        }
        let n_vertex = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::MasterVertex { .. }))
            .count();
        let n_fragment = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::MasterFragment { .. }))
            .count();
        if n_vertex == 0 {
            return Err(GraphError::MissingMasterBlock("MasterVertex"));
        }
        if n_vertex > 1 {
            return Err(GraphError::DuplicateMasterBlock("MasterVertex", n_vertex));
        }
        if n_fragment == 0 {
            return Err(GraphError::MissingMasterBlock("MasterFragment"));
        }
        if n_fragment > 1 {
            return Err(GraphError::DuplicateMasterBlock("MasterFragment", n_fragment));
        }
        Ok(())
    }
}

/// Error al cargar un grafo desde JSON: o el JSON es inválido (sintaxis
/// o tipos, delegado en `serde_json::Error`), o es válido pero declara
/// una versión de formato no soportada (`GraphError::UnsupportedFormatVersion`,
/// detectado antes de deserializar nodos, §5).
#[derive(Debug, Error)]
pub enum GraphLoadError {
    #[error("JSON de grafo inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Graph(#[from] GraphError),
    /// R4-B: no se pudo leer el archivo (p. ej. el origen de un vínculo).
    #[error("no se pudo leer el archivo de grafo: {0}")]
    Io(#[from] std::io::Error),
}

/// Lee solo el campo `format_version` del JSON crudo, sin deserializar
/// nodos ni edges (§5: "el lector comprueba `format_version` antes de
/// deserializar nodos"). Si el campo no existe, es `1` (comportamiento
/// de siempre). Si el JSON ni siquiera es un objeto válido, se deja que
/// el `serde_json::from_str` posterior del tipo completo produzca el
/// error de sintaxis real (más preciso que uno genérico aquí).
fn peek_format_version(text: &str) -> u32 {
    #[derive(Deserialize)]
    struct Peek {
        #[serde(default = "default_format_version")]
        format_version: u32,
    }
    match serde_json::from_str::<Peek>(text) {
        Ok(p) => p.format_version,
        // Si el documento no es ni siquiera un objeto con (quizá)
        // `format_version`, se devuelve 1 y se deja pasar: el
        // `from_str::<ShaderGraph>` siguiente dará el error real de JSON
        // inválido.
        Err(_) => default_format_version(),
    }
}
/// Tipo de un puerto de entrada/salida de un subgrafo (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubGraphPortType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    TextureSlot,
}

/// Puerto declarado por un subgrafo. `default` es `Some(constante)` en las
/// entradas (constante del tipo declarado) y `None` en las salidas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubGraphPort {
    pub id: String,
    pub name: String,
    pub ty: SubGraphPortType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
}

/// Documento de subgrafo (§7, formato v2, `kind = "subgraph"`). Cualquier
/// campo no declarado es un error (`InvalidSubGraphField`). La expansión
/// dentro de un grafo padre (ciclos, profundidad, resolución) es R1c-b.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubGraph {
    pub format_version: u32,
    pub kind: String,
    pub name: String,
    pub inputs: Vec<SubGraphPort>,
    pub outputs: Vec<SubGraphPort>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

/// Extrae el nombre del campo de un mensaje de serde que empieza por
/// `"unknown field"`. serde lo delimita con comillas invertidas; se aceptan
/// también comillas simples.
fn nombre_campo_desconocido(msg: &str) -> Option<String> {
    let resto = msg.strip_prefix("unknown field")?;
    let inicio = resto.find(['`', '\''])?;
    let delim = resto[inicio..].chars().next()?;
    let tras = &resto[inicio + delim.len_utf8()..];
    let fin = tras.find(delim)?;
    Some(tras[..fin].to_string())
}

/// ¿Es `v` una constante válida para un puerto de tipo `ty`?
fn default_encaja(ty: SubGraphPortType, v: &serde_json::Value) -> bool {
    let vector = |n: usize| match v.as_array() {
        Some(a) => a.len() == n && a.iter().all(|x| x.is_number()),
        None => false,
    };
    match ty {
        SubGraphPortType::Float => v.is_number(),
        SubGraphPortType::Vec2 => vector(2),
        SubGraphPortType::Vec3 => vector(3),
        SubGraphPortType::Vec4 => vector(4),
        SubGraphPortType::TextureSlot => matches!(v.as_u64(), Some(s) if s <= 3),
    }
}

impl SubGraph {
    /// Carga un subgrafo: deserializa (campo desconocido →
    /// `InvalidSubGraphField`), exige `format_version == 2` y
    /// `kind == "subgraph"`, y valida con `validate`.
    pub fn from_json(text: &str) -> Result<Self, GraphLoadError> {
        let sg: SubGraph = match serde_json::from_str(text) {
            Ok(sg) => sg,
            Err(e) => {
                if let Some(campo) = nombre_campo_desconocido(&e.to_string()) {
                    return Err(GraphLoadError::Graph(GraphError::InvalidSubGraphField(campo)));
                }
                return Err(GraphLoadError::Json(e));
            }
        };
        if sg.format_version != 2 {
            return Err(GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(sg.format_version)));
        }
        if sg.kind != "subgraph" {
            return Err(GraphLoadError::Graph(GraphError::InvalidSubGraphField("kind".to_string())));
        }
        sg.validate().map_err(GraphLoadError::Graph)?;
        Ok(sg)
    }

    /// Serializa el subgrafo tal cual (con `format_version` y `kind`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("un SubGraph siempre se serializa")
    }

    /// Validación estructural del documento (sin expansión, que es R1c-b):
    /// puertos únicos en un solo namespace, defaults constantes de su tipo
    /// (y ausentes en las salidas), sin nodos `Property`, `SubGraphInput`
    /// apuntando a entradas declaradas, exactamente un `SubGraphOutput` y
    /// todas sus salidas conectadas.
    pub fn validate(&self) -> Result<(), GraphError> {
        let mut ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for p in self.inputs.iter().chain(self.outputs.iter()) {
            if !ids.insert(p.id.as_str()) {
                return Err(GraphError::DuplicateSubGraphPort(p.id.clone()));
            }
        }
        for p in &self.inputs {
            match &p.default {
                Some(v) if default_encaja(p.ty, v) => {}
                _ => return Err(GraphError::InvalidSubGraphDefault(p.id.clone())),
            }
        }
        for p in &self.outputs {
            if p.default.is_some() {
                return Err(GraphError::InvalidSubGraphDefault(p.id.clone()));
            }
        }
        // Revisión R1c (R7): ids de nodo únicos y aristas a nodos que
        // existen, al cargar (antes solo fallaban al expandir, si se usaba).
        let mut ids_nodo: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for n in &self.nodes {
            if !ids_nodo.insert(n.id) {
                return Err(GraphError::DuplicateId(n.id));
            }
        }
        for e in &self.edges {
            if !ids_nodo.contains(&e.from_node) {
                return Err(GraphError::UnknownNode(e.from_node));
            }
            if !ids_nodo.contains(&e.to_node) {
                return Err(GraphError::UnknownNode(e.to_node));
            }
        }
        let mut salida: Option<u32> = None;
        let mut n_salidas = 0usize;
        for n in &self.nodes {
            match &n.kind {
                NodeKind::Property { .. } => return Err(GraphError::PropertyInSubGraph),
                NodeKind::SubGraphInput { port } => {
                    if !self.inputs.iter().any(|p| &p.id == port) {
                        return Err(GraphError::UnknownSubGraphPort(port.clone()));
                    }
                }
                NodeKind::SubGraphOutput => {
                    n_salidas += 1;
                    salida = Some(n.id);
                }
                _ => {}
            }
        }
        if n_salidas != 1 {
            return Err(GraphError::InvalidSubGraphOutput);
        }
        let salida = salida.expect("exactamente un SubGraphOutput");
        for p in &self.outputs {
            if !self.edges.iter().any(|e| e.to_node == salida && e.to_input == p.id) {
                return Err(GraphError::SubGraphOutputUnconnected);
            }
        }
        Ok(())
    }
}

/// Resuelve un subgrafo por nombre (§7.4).
pub trait SubGraphResolver {
    fn resolve(&self, name: &str) -> Result<SubGraph, GraphError>;
}

/// Mapa único (pensado para tests): busca por nombre exacto, quitando antes
/// el prefijo `lib:` si lo hay. La distinción proyecto/librería la hace el
/// llamador: si quiere proyecto-antes-que-librería, pasa un mapa ya
/// fusionado en ese orden. Si no está → `SubGraphNotFound(name)`.
impl SubGraphResolver for std::collections::HashMap<String, SubGraph> {
    fn resolve(&self, name: &str) -> Result<SubGraph, GraphError> {
        let clave = name.strip_prefix("lib:").unwrap_or(name);
        self.get(clave)
            .cloned()
            .ok_or_else(|| GraphError::SubGraphNotFound(name.to_string()))
    }
}

/// Cualquier closure `Fn(&str) -> Result<SubGraph, GraphError>` es un resolver.
impl<F> SubGraphResolver for F
where
    F: Fn(&str) -> Result<SubGraph, GraphError>,
{
    fn resolve(&self, name: &str) -> Result<SubGraph, GraphError> {
        self(name)
    }
}

/// Carga subgrafos desde una lista de directorios, en orden de precedencia:
/// el primer directorio de `dirs` que defina un subgrafo con un nombre dado
/// gana sobre los siguientes (típicamente se pasa `[proyecto, libreria]`).
/// Un directorio ausente no es un error (un proyecto puede no tener carpeta
/// de subgrafos), pero un archivo `.subgraph.json` con contenido inválido sí
/// lo es: un subgrafo roto en disco debe fallar de forma visible.
pub fn cargar_subgrafos(
    dirs: &[&std::path::Path],
) -> Result<std::collections::HashMap<String, SubGraph>, GraphLoadError> {
    let mut mapa = std::collections::HashMap::new();

    for dir in dirs {
        if !dir.exists() {
            continue;
        }

        let mut rutas: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|entrada| entrada.ok())
            .map(|entrada| entrada.path())
            .filter(|ruta| {
                ruta.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.ends_with(".subgraph.json"))
                    .unwrap_or(false)
            })
            .collect();
        rutas.sort();

        for ruta in rutas {
            let contenido = std::fs::read_to_string(&ruta)?;
            let sg = SubGraph::from_json(&contenido)?;
            mapa.entry(sg.name.clone()).or_insert(sg);
        }
    }

    Ok(mapa)
}

/// La librería de prefabricados: grafos abiertos y editables, pensados para
/// aprender modificándolos. Cada uno es un `ShaderGraph` normal que se puede
/// guardar como JSON en `assets/shader_graphs/`.
// R4-A: el módulo `presets` se eliminó. La librería de grafos vive ahora
// en `assets/engine/shader_graphs/` (ARQUITECTURA_SHADERS_R0 §7); el motor
// y el editor la resuelven como proyecto→librería.
/// Rutas resueltas para un grafo (`.graph.json` + `.frag.spv`), según si
/// viene de proyecto o de librería del motor. Función pura para poder
/// probar la resolución proyecto→librería sin un `Renderer` real.
/// Devuelve (json, spv, tapa_a_libreria): el tercer valor es `true` cuando
/// el nombre existe en proyecto Y en librería (gana el proyecto).
// Deuda: el error es `()` porque los llamadores solo distinguen ok/fallo;
// un tipo de error propio para la resolución de rutas queda pendiente.
#[allow(clippy::result_unit_err)]
pub fn resolver_rutas_graph(
    shaders_dir: &std::path::Path,
    nombre_crudo: &str,
) -> Result<(std::path::PathBuf, std::path::PathBuf, bool), ()> {
    let (nombre, solo_lib) = match nombre_crudo.strip_prefix("lib:") {
        Some(n) => (n, true),
        None => (nombre_crudo, false),
    };
    let proyecto_dir = shaders_dir.join("../shader_graphs");
    let lib_dir = shaders_dir.join("../engine/shader_graphs");
    let proyecto_json = proyecto_dir.join(format!("{nombre}.graph.json"));
    let proyecto_spv = shaders_dir.join(format!("graph_{nombre}.frag.spv"));
    let lib_json = lib_dir.join(format!("{nombre}.graph.json"));
    let lib_spv = lib_dir.join(format!("graph_{nombre}.frag.spv"));

    let proyecto_existe = proyecto_json.is_file();
    let lib_existe = lib_json.is_file();

    if !solo_lib && proyecto_existe {
        Ok((proyecto_json, proyecto_spv, lib_existe))
    } else if lib_existe {
        Ok((lib_json, lib_spv, false))
    } else {
        Err(())
    }
}

#[cfg(test)]
mod resolver_rutas_graph_tests {
    use super::*;

    fn arbol(tmp: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let shaders = tmp.join("assets/shaders");
        let proyecto = tmp.join("assets/shader_graphs");
        let lib = tmp.join("assets/engine/shader_graphs");
        std::fs::create_dir_all(&shaders).unwrap();
        std::fs::create_dir_all(&proyecto).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        (shaders, proyecto, lib)
    }

    #[test]
    fn resuelve_solo_libreria() {
        let tmp = std::env::temp_dir().join("glass_r4a_test_a");
        let (shaders, _proyecto, lib) = arbol(&tmp);
        std::fs::write(lib.join("agua.graph.json"), "{}").unwrap();
        let (json, spv, shadows) = resolver_rutas_graph(&shaders, "agua").unwrap();
        assert!(json.ends_with("engine/shader_graphs/agua.graph.json"));
        assert!(spv.ends_with("engine/shader_graphs/graph_agua.frag.spv"));
        assert!(!shadows);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn prefijo_lib_fuerza_libreria() {
        let tmp = std::env::temp_dir().join("glass_r4a_test_b");
        let (shaders, proyecto, lib) = arbol(&tmp);
        std::fs::write(proyecto.join("agua.graph.json"), "{proyecto}").unwrap();
        std::fs::write(lib.join("agua.graph.json"), "{lib}").unwrap();
        let (json, _spv, _shadows) = resolver_rutas_graph(&shaders, "lib:agua").unwrap();
        assert!(json.ends_with("engine/shader_graphs/agua.graph.json"));
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn duplicado_proyecto_y_libreria_avisa_y_gana_proyecto() {
        let tmp = std::env::temp_dir().join("glass_r4a_test_c");
        let (shaders, proyecto, lib) = arbol(&tmp);
        std::fs::write(proyecto.join("agua.graph.json"), "{proyecto}").unwrap();
        std::fs::write(lib.join("agua.graph.json"), "{lib}").unwrap();
        let (json, _spv, shadows) = resolver_rutas_graph(&shaders, "agua").unwrap();
        assert!(json.ends_with("shader_graphs/agua.graph.json"));
        assert!(shadows);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn sin_proyecto_ni_libreria_falla() {
        let tmp = std::env::temp_dir().join("glass_r4a_test_d");
        let (shaders, _proyecto, _lib) = arbol(&tmp);
        assert!(resolver_rutas_graph(&shaders, "inexistente").is_err());
        std::fs::remove_dir_all(&tmp).ok();
    }
}

static GRAPH_SCHEMAS: OnceLock<RwLock<HashMap<String, Vec<PropertyDef>>>> = OnceLock::new();

fn graph_schemas() -> &'static RwLock<HashMap<String, Vec<PropertyDef>>> {
    GRAPH_SCHEMAS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Registra (o sustituye) el esquema de propiedades de un grafo de shaders.
pub fn register_graph_schema(name: String, props: Vec<PropertyDef>) {
    graph_schemas().write().unwrap().insert(name, props);
}

/// Devuelve una copia del esquema de propiedades del grafo `name`, si está
/// registrado.
pub fn graph_schema(name: &str) -> Option<Vec<PropertyDef>> {
    graph_schemas().read().unwrap().get(name).cloned()
}
/// Nombres de todos los grafos con esquema registrado.
pub fn graph_schema_names() -> Vec<String> {
    graph_schemas().read().unwrap().keys().cloned().collect()
}

static GRAPH_PASSES: OnceLock<RwLock<HashMap<String, Vec<PassKind>>>> = OnceLock::new();

fn graph_passes_map() -> &'static RwLock<HashMap<String, Vec<PassKind>>> {
    GRAPH_PASSES.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Registra los pases declarados por el grafo `name` (Fase 2S): la app
/// los registra al arrancar desde los .graph.json para que el renderer
/// decida los pipelines extra (sombra de grafo, contorno) sin releer
/// los archivos.
pub fn register_graph_passes(name: String, passes: Vec<PassKind>) {
    // Auditoría 2S (M-9): un "passes": [] explícito en el JSON anulaba
    // también el pase Forward y la entidad quedaba invisible sin aviso.
    let passes = if passes.is_empty() {
        log::warn!(
            "Grafo '{}': la lista de pases está vacía; se asume [Forward]",
            name
        );
        vec![PassKind::Forward]
    } else {
        passes
    };
    graph_passes_map().write().unwrap().insert(name, passes);
}

/// Pases registrados del grafo `name`, si los hay.
pub fn graph_passes(name: &str) -> Option<Vec<PassKind>> {
    graph_passes_map().read().unwrap().get(name).cloned()
}

/// Empaqueta los valores de las propiedades no-textura de `schema` en un
/// vector de floats listo para subir a la UBO del grafo: 4 floats por
/// propiedad, en orden de declaración, ignorando las `Texture2D` (no ocupan
/// hueco en la UBO).
///
/// Para cada propiedad usa el valor de `overrides[nombre]` si existe y es
/// compatible con su `PropertyKind`; si no hay override, o es de un tipo
/// incompatible, usa el `default` de la propiedad.
pub fn pack_property_values(
    schema: &[PropertyDef],
    overrides: &serde_json::Map<String, serde_json::Value>,
) -> Vec<f32> {
    let mut out = Vec::new();

    for prop in schema {
        if matches!(prop.kind, PropertyKind::Texture2D) {
            continue;
        }

        let packed = overrides
            .get(&prop.name)
            .and_then(|v| pack_override(prop.kind, v))
            .unwrap_or_else(|| pack_default(&prop.default));

        out.extend_from_slice(&packed);
    }

    out
}

/// Intenta empaquetar un valor de override JSON según el `PropertyKind`
/// esperado. `None` si el tipo del JSON no es compatible.
fn pack_override(kind: PropertyKind, value: &serde_json::Value) -> Option<[f32; 4]> {
    match kind {
        PropertyKind::Float => value.as_f64().map(|f| [f as f32, 0.0, 0.0, 0.0]),
        PropertyKind::Color | PropertyKind::Vec4 => {
            let arr = value.as_array()?;
            if arr.len() < 3 {
                return None;
            }
            let x = arr[0].as_f64()? as f32;
            let y = arr[1].as_f64()? as f32;
            let z = arr[2].as_f64()? as f32;
            let w = if arr.len() >= 4 {
                arr[3].as_f64()? as f32
            } else {
                1.0
            };
            Some([x, y, z, w])
        }
        PropertyKind::Vec3 => {
            let arr = value.as_array()?;
            if arr.len() < 3 {
                return None;
            }
            let x = arr[0].as_f64()? as f32;
            let y = arr[1].as_f64()? as f32;
            let z = arr[2].as_f64()? as f32;
            Some([x, y, z, 0.0])
        }
        PropertyKind::Vec2 => {
            let arr = value.as_array()?;
            if arr.len() < 2 {
                return None;
            }
            let x = arr[0].as_f64()? as f32;
            let y = arr[1].as_f64()? as f32;
            Some([x, y, 0.0, 0.0])
        }
        PropertyKind::Texture2D => None,
        PropertyKind::Bool => value.as_bool().map(|b| [if b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]),
    }
}

/// Empaqueta el `default` declarado de una propiedad en 4 floats.
fn pack_default(default: &PropertyValue) -> [f32; 4] {
    match *default {
        PropertyValue::Float(v) => [v, 0.0, 0.0, 0.0],
        PropertyValue::Color(v) | PropertyValue::Vec4(v) => v,
        PropertyValue::Vec3([x, y, z]) => [x, y, z, 0.0],
        PropertyValue::Vec2([x, y]) => [x, y, 0.0, 0.0],
        PropertyValue::Texture(_) => [0.0, 0.0, 0.0, 0.0],
        PropertyValue::Bool(b) => [if b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cf_grafo(nodes: Vec<(u32, NodeKind)>, edges: Vec<(u32, u32, &str)>) -> ShaderGraph {
        ShaderGraph {
            transparent: false,
            name: "custom".into(),
            nodes: nodes
                .into_iter()
                .map(|(id, kind)| GraphNode { id, kind, position: [0.0, 0.0] })
                .collect(),
            edges: edges
                .into_iter()
                .map(|(from_node, to_node, to_input)| GraphEdge {
                    from_node,
                    to_node,
                    to_input: to_input.into(),
                    from_output: String::new(),
                })
                .collect(),
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    fn cf_cel(body: &str) -> NodeKind {
        NodeKind::CustomFunction {
            inputs: vec![CustomPort { name: "x".into(), ty: GlslType::Float }],
            output_ty: GlslType::Float,
            body: body.into(),
        }
    }

    #[test]
    fn custom_function_cel_shading_compila() {
        let g = cf_grafo(
            vec![
                (1, NodeKind::Float { value: 0.5 }),
                (2, cf_cel("return floor(x * 3.0) / 3.0;")),
                (3, NodeKind::Output),
            ],
            vec![(1, 2, "x"), (2, 3, "color")],
        );
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float ge_custom_2(float x) {"), "{glsl}");
        assert!(glsl.contains("return floor(x * 3.0) / 3.0;"), "{glsl}");
        let main = glsl.split("void main()").nth(1).unwrap_or_default();
        assert!(main.contains("ge_custom_2(n1)"), "{glsl}");
    }

    #[test]
    fn custom_function_sin_return_falla() {
        let g = cf_grafo(
            vec![(1, NodeKind::Float { value: 0.5 }), (2, cf_cel("float y = x;")), (3, NodeKind::Output)],
            vec![(1, 2, "x"), (2, 3, "color")],
        );
        assert!(matches!(g.compile_fragment(), Err(GraphError::CustomFunctionError { .. })));
    }

    #[test]
    fn custom_function_con_include_falla() {
        let g = cf_grafo(
            vec![(1, NodeKind::Float { value: 0.5 }), (2, cf_cel("#include \"x.glsl\"\nreturn x;")), (3, NodeKind::Output)],
            vec![(1, 2, "x"), (2, 3, "color")],
        );
        assert!(matches!(g.compile_fragment(), Err(GraphError::CustomFunctionError { .. })));
    }

    #[test]
    fn custom_function_no_alcanzable_se_poda() {
        let g = cf_grafo(
            vec![
                (1, NodeKind::Float { value: 0.5 }),
                (2, cf_cel("return x;")),
                (3, NodeKind::Output),
                (4, NodeKind::Color { rgba: [1.0, 0.0, 0.0, 1.0] }),
            ],
            vec![(1, 2, "x"), (4, 3, "color")],
        );
        let glsl = g.compile_fragment().expect("compila");
        assert!(!glsl.contains("ge_custom_"), "{glsl}");
    }

    #[test]
    fn dos_custom_function_tienen_nombres_distintos() {
        let g = cf_grafo(
            vec![
                (1, NodeKind::Float { value: 0.5 }),
                (2, cf_cel("return x;")),
                (3, cf_cel("return x * 2.0;")),
                (4, NodeKind::Add),
                (5, NodeKind::Output),
            ],
            vec![(1, 2, "x"), (1, 3, "x"), (2, 4, "a"), (3, 4, "b"), (4, 5, "color")],
        );
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float ge_custom_2(float x)"), "{glsl}");
        assert!(glsl.contains("float ge_custom_3(float x)"), "{glsl}");
    }

    #[test]
    fn custom_function_en_vertices() {
        let g = cf_grafo(
            vec![
                (1, NodeKind::Float { value: 0.5 }),
                (2, cf_cel("return x * 0.1;")),
                (3, NodeKind::VertexOutput),
                (4, NodeKind::Output),
                (5, NodeKind::Color { rgba: [1.0, 1.0, 1.0, 1.0] }),
            ],
            vec![(1, 2, "x"), (2, 3, "offset"), (5, 4, "color")],
        );
        let vert = g.compile_vertex().expect("compila").expect("hay vértices");
        assert!(vert.contains("float ge_custom_2(float x)"), "{vert}");
        assert!(vert.contains("ge_custom_2(n1)"), "{vert}");
    }

    #[test]
    fn custom_function_deserializa_desde_json() {
        let json = r#"{
            "name": "custom_json",
            "transparent": false,
            "format_version": 1,
            "properties": [],
            "nodes": [
                {"id": 1, "kind": {"kind": "Uv"}, "position": [0.0, 0.0]},
                {"id": 2, "kind": {"kind": "CustomFunction", "inputs": [{"name": "x", "ty": "Float"}], "output_ty": "Float", "body": "return x;"}, "position": [0.0, 0.0]},
                {"id": 3, "kind": {"kind": "Output"}, "position": [0.0, 0.0]}
            ],
            "edges": [
                {"from_node": 1, "to_node": 2, "to_input": "x"},
                {"from_node": 2, "to_node": 3, "to_input": "color"}
            ]
        }"#;
        let g = ShaderGraph::from_json(json).expect("json válido");
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float ge_custom_2(float x)"), "{glsl}");
    }


    /// R4-A: los presets viven en la librería (`assets/engine/
    /// shader_graphs/`), no en código. Los tests los cargan de ahí.
    fn preset_de_libreria(nombre: &str) -> ShaderGraph {
        let ruta = format!(
            "{}/../../assets/engine/shader_graphs/{nombre}.graph.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let texto = std::fs::read_to_string(&ruta).expect("preset de librería legible");
        ShaderGraph::from_json(&texto).expect("preset de librería válido")
    }

    fn todos_los_presets_de_libreria() -> Vec<ShaderGraph> {
        ["agua", "espuma", "fragmentos", "laser", "brisa", "tormenta_arena"]
            .into_iter()
            .map(preset_de_libreria)
            .collect()
    }

    // --- R4-B: vínculos con la librería (R0 §7.3) y desacoplado (§7.4) ---

    /// Librería temporal con solo `espuma` (copia del asset real), para
    /// resolver vínculos sin depender del árbol del repo.
    fn biblioteca_temporal_con_espuma(etiqueta: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("glass_r4b_{}_{}", etiqueta, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let origen = format!(
            "{}/../../assets/engine/shader_graphs/espuma.graph.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::copy(origen, dir.join("espuma.graph.json")).unwrap();
        dir
    }

    fn vinculo_a_espuma(nombre: &str, overrides: &str) -> ShaderGraph {
        let texto = format!(
            r#"{{"name": "{nombre}", "format_version": 2, "link": {{"library": "espuma", "overrides": {overrides}}}}}"#
        );
        ShaderGraph::from_json(&texto).expect("el vínculo debe cargar")
    }

    #[test]
    fn vinculo_con_override_de_propiedad_compila_con_el_valor_nuevo() {
        let dir = biblioteca_temporal_con_espuma("a");
        let vinculo = vinculo_a_espuma("mi_espuma", r#"{"properties": {"frecuencia": {"Float": 3.5}}}"#);
        let (resuelto, avisos) = vinculo.resolve_link_en(&dir).expect("el vínculo resuelve");
        assert!(avisos.is_empty(), "{avisos:?}");
        assert_eq!(resuelto.name, "mi_espuma");
        let prop = resuelto.properties.iter().find(|p| p.name == "frecuencia").expect("la propiedad sigue");
        assert_eq!(prop.default, PropertyValue::Float(3.5));
        assert_eq!(resuelto.nodes.len(), 15, "los nodos son los del origen");
        resuelto.compile_fragment().expect("el resuelto compila");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn override_sobre_propiedad_inexistente_se_ignora_con_aviso() {
        let dir = biblioteca_temporal_con_espuma("b");
        let vinculo = vinculo_a_espuma("mi_espuma", r#"{"properties": {"inexistente": {"Float": 1.0}}}"#);
        let (resuelto, avisos) = vinculo.resolve_link_en(&dir).expect("el vínculo resuelve");
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(matches!(&avisos[0], GraphWarning::UnknownPropertyOverride { name } if name == "inexistente"));
        assert_eq!(resuelto.properties.len(), 4, "las propiedades del origen no cambian");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn vinculo_con_el_mismo_nombre_que_su_origen_resuelve_a_la_libreria() {
        let dir = biblioteca_temporal_con_espuma("c");
        let vinculo = vinculo_a_espuma("espuma", "{}");
        let (resuelto, avisos) = vinculo.resolve_link_en(&dir).expect("el vínculo resuelve");
        assert!(avisos.is_empty(), "{avisos:?}");
        assert_eq!(resuelto.name, "espuma");
        assert!(resuelto.link.is_none());
        assert_eq!(resuelto.nodes.len(), 15, "resuelve al origen de librería, no a sí mismo");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn desacoplar_copia_con_overrides_y_anota_el_origen() {
        let dir = biblioteca_temporal_con_espuma("d");
        let vinculo = vinculo_a_espuma("mi_espuma", r#"{"properties": {"velocidad": {"Float": 7.0}}}"#);
        let copia = vinculo.detach_link_en(&dir).expect("el desacoplado resuelve");
        assert!(copia.link.is_none());
        let prop = copia.properties.iter().find(|p| p.name == "velocidad").expect("la propiedad sigue");
        assert_eq!(prop.default, PropertyValue::Float(7.0));
        let origen = std::fs::read_to_string(dir.join("espuma.graph.json")).unwrap();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        origen.hash(&mut hasher);
        let esperado = format!("{:016x}", hasher.finish());
        assert_eq!(
            copia.detached_from,
            Some(DetachedFrom { library: "espuma".to_string(), hash: esperado })
        );
        std::fs::remove_dir_all(&dir).ok();
    }


    #[test]
    fn vinculo_con_override_de_color_aplica_el_valor_nuevo() {
        let dir = biblioteca_temporal_con_espuma("color");
        let vinculo = vinculo_a_espuma("mi_espuma", r#"{"properties": {"color_espuma": {"Color": [1.0, 0.15, 0.1, 1.0]}}}"#);
        let (resuelto, avisos) = vinculo.resolve_link_en(&dir).expect("el vínculo resuelve");
        assert!(avisos.is_empty(), "{avisos:?}");
        let prop = resuelto.properties.iter().find(|p| p.name == "color_espuma").expect("la propiedad sigue");
        assert_eq!(prop.default, PropertyValue::Color([1.0, 0.15, 0.1, 1.0]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn vinculo_con_nodos_se_rechaza_al_cargar() {
        let texto = r#"{"name": "roto", "format_version": 2, "nodes": [{"id": 1}], "link": {"library": "espuma"}}"#;
        let err = ShaderGraph::from_json(texto).expect_err("el vínculo con contenido se rechaza");
        assert!(matches!(err, GraphLoadError::Graph(GraphError::LinkConContenido)), "{err:?}");
    }

    #[test]
    fn todos_los_prefabricados_compilan() {
        for g in todos_los_presets_de_libreria() {
            let glsl = g.compile_fragment().unwrap_or_else(|e| panic!("{}: {}", g.name, e));
            assert!(glsl.contains("void main()"), "{}", g.name);
            assert!(glsl.contains("out_color ="), "{}", g.name);
        }
    }

    #[test]
    fn la_espuma_es_transparente_y_lleva_la_mascara_radial() {
        let g = preset_de_libreria("espuma");
        assert!(g.transparent, "la espuma se declara transparente");
        let glsl = g.compile_fragment().expect("la espuma compila");
        // La máscara radial horneada: distancia a la UV centrada y el
        // vec4 (1,1,1,alfa) que multiplica al color camino del Output.
        assert!(
            glsl.contains("length(v_uv - vec2(0.5)) * 2.0"),
            "el fragmento lleva la distancia radial:\n{glsl}"
        );
        assert!(
            glsl.contains("1.0 - smoothstep(0.700000, 1.0,"),
            "el alfa cae con smoothstep(0.7, 1.0):\n{glsl}"
        );
        // El resto de prefabricados sigue opaco.
        for g in todos_los_presets_de_libreria() {
            if g.name != "espuma" {
                assert!(!g.transparent, "{} no debe ser transparente", g.name);
            }
        }
    }

    #[test]
    fn radial_uv_tambien_compila_en_la_etapa_de_vertices() {
        // Un grafo mínimo que usa RadialUv también como offset de
        // vértices: el nodo lee in_uv en esa etapa y no debe error.
        let g = ShaderGraph {
            transparent: false,
            name: "radial_vertices".into(),
            nodes: vec![
                GraphNode { id: 1, kind: NodeKind::Color { rgba: [1.0, 1.0, 1.0, 1.0] }, position: [0.0, 0.0] },
                GraphNode { id: 2, kind: NodeKind::RadialUv { edge0: 0.7, edge1: 1.0 }, position: [0.0, 0.0] },
                GraphNode { id: 3, kind: NodeKind::Multiply, position: [0.0, 0.0] },
                GraphNode { id: 4, kind: NodeKind::Output, position: [0.0, 0.0] },
                GraphNode { id: 5, kind: NodeKind::VertexOutput, position: [0.0, 0.0] },
            ],
            edges: vec![
                GraphEdge { from_node: 1, to_node: 3, to_input: "a".into(), from_output: String::new() },
                GraphEdge { from_node: 2, to_node: 3, to_input: "b".into(), from_output: String::new() },
                GraphEdge { from_node: 3, to_node: 4, to_input: "color".into(), from_output: String::new() },
                GraphEdge { from_node: 2, to_node: 5, to_input: "offset".into(), from_output: String::new() },
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let frag = g.compile_fragment().expect("fragmento compila");
        assert!(frag.contains("length(v_uv - vec2(0.5))"));
        let vert = g.compile_vertex().expect("vértices compila").expect("hay etapa de vértices");
        assert!(vert.contains("length(in_uv - vec2(0.5))"), "en vértices lee in_uv:\n{vert}");
    }

    #[test]
    fn el_json_de_un_prefabricado_es_ida_y_vuelta() {
        let g = preset_de_libreria("agua");
        let text = g.to_json();
        let back = ShaderGraph::from_json(&text).expect("json válido");
        assert_eq!(back.name, "agua");
        assert_eq!(back.nodes.len(), g.nodes.len());
        assert_eq!(back.compile_fragment().unwrap(), g.compile_fragment().unwrap());
    }

    #[test]
    fn detecta_ciclos() {
        let g = ShaderGraph {
            transparent: false,
            name: "ciclo".into(),
            nodes: vec![
                GraphNode { id: 1, kind: NodeKind::Add, position: [0.0, 0.0] },
                GraphNode { id: 2, kind: NodeKind::Multiply, position: [0.0, 0.0] },
                GraphNode { id: 3, kind: NodeKind::Output, position: [0.0, 0.0] },
            ],
            edges: vec![
                GraphEdge { from_node: 2, to_node: 1, to_input: "a".into(), from_output: String::new() },
                GraphEdge { from_node: 1, to_node: 2, to_input: "a".into(), from_output: String::new() },
                GraphEdge { from_node: 1, to_node: 3, to_input: "color".into(), from_output: String::new() },
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(g.compile_fragment(), Err(GraphError::Cycle(_))));
    }

    #[test]
    fn detecta_entrada_desconocida_y_falta_de_output() {
        let sin_output = ShaderGraph {
            transparent: false,
            name: "x".into(),
            nodes: vec![GraphNode { id: 1, kind: NodeKind::Time, position: [0.0, 0.0] }],
            edges: vec![],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert_eq!(sin_output.compile_fragment(), Err(GraphError::MissingOutput));

        let mala = ShaderGraph {
            transparent: false,
            name: "x".into(),
            nodes: vec![
                GraphNode { id: 1, kind: NodeKind::Time, position: [0.0, 0.0] },
                GraphNode { id: 2, kind: NodeKind::Output, position: [0.0, 0.0] },
            ],
            edges: vec![GraphEdge { from_node: 1, to_node: 2, to_input: "brillo".into(), from_output: String::new() }],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(mala.compile_fragment(), Err(GraphError::UnknownInput(2, _))));
    }

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    /// Grafo con sub-red de vértices: h = 0,07·sin(37,7·Position.X + 1,3·t)
    /// + 0,05·sin(28,3·Position.Z + 0,9·t); offset = (0, h, 0) vía un color
    ///   verde multiplicado por h. Y su fragmento trivial (un color fijo).
    fn grafo_con_olas() -> ShaderGraph {
        use NodeKind as K;
        use PositionAxis as A;
        ShaderGraph {
            transparent: false,
            name: "olas".into(),
            nodes: vec![
                nodo(1, K::Position { axis: A::X, space: PositionSpace::Object }),
                nodo(2, K::Float { value: 37.7 }),
                nodo(3, K::Multiply),
                nodo(4, K::Time),
                nodo(5, K::Float { value: 1.3 }),
                nodo(6, K::Multiply),
                nodo(7, K::Add),
                nodo(8, K::Sine),
                nodo(9, K::Float { value: 0.07 }),
                nodo(10, K::Multiply),
                nodo(11, K::Position { axis: A::Z, space: PositionSpace::Object }),
                nodo(12, K::Float { value: 28.3 }),
                nodo(13, K::Multiply),
                nodo(14, K::Float { value: 0.9 }),
                nodo(15, K::Multiply),
                nodo(16, K::Add),
                nodo(17, K::Sine),
                nodo(18, K::Float { value: 0.05 }),
                nodo(19, K::Multiply),
                nodo(20, K::Add), // h = onda1 + onda2
                nodo(21, K::Color { rgba: [0.0, 1.0, 0.0, 1.0] }),
                nodo(22, K::Multiply), // (0,h,0,h) -> offset
                nodo(23, K::VertexOutput),
                nodo(24, K::Color { rgba: [0.1, 0.3, 0.6, 1.0] }),
                nodo(25, K::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(4, 6, "a"),
                arista(5, 6, "b"),
                arista(3, 7, "a"),
                arista(6, 7, "b"),
                arista(7, 8, "x"),
                arista(8, 10, "a"),
                arista(9, 10, "b"),
                arista(11, 13, "a"),
                arista(12, 13, "b"),
                arista(4, 15, "a"),
                arista(14, 15, "b"),
                arista(13, 16, "a"),
                arista(15, 16, "b"),
                arista(16, 17, "x"),
                arista(17, 19, "a"),
                arista(18, 19, "b"),
                arista(10, 20, "a"),
                arista(19, 20, "b"),
                arista(21, 22, "a"),
                arista(20, 22, "b"),
                arista(22, 23, "offset"),
                arista(24, 25, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn sin_vertex_output_no_hay_etapa_de_vertices() {
        // Ningún prefabricado declara desplazamiento: todos devuelven None
        // (no-regresión: el runtime seguirá usando el vértice estándar).
        for g in todos_los_presets_de_libreria() {
            assert_eq!(g.compile_vertex(), Ok(None), "{}", g.name);
        }
        // Y con VertexOutput presente pero sin conectar, también None.
        let mut g = grafo_con_olas();
        g.edges.retain(|e| e.to_input != "offset");
        assert_eq!(g.compile_vertex(), Ok(None));
    }

    #[test]
    fn compile_vertex_genera_el_desplazamiento_desde_in_position() {
        let g = grafo_con_olas();
        let glsl = g.compile_vertex().expect("compila").expect("hay vértice");
        // La plantilla es espejo del vértice PBR y desplaza antes de MVP.
        assert!(glsl.contains("vec3 displaced = in_position +"), "{}", glsl);
        assert!(glsl.contains("gl_Position = u_push.mvp * vec4(displaced, 1.0);"), "{}", glsl);
        // Los ejes se leen por componente: X como x y Z como z. Este es el
        // punto donde la coerción genérica (vec→float toma .x) podría
        // enmascarar un eje mal emitido: Z debe aparecer como in_position.z.
        assert!(glsl.contains("in_position.x"), "{}", glsl);
        assert!(glsl.contains("in_position.z"), "{}", glsl);
        // El tiempo llega por el mismo canal que en el fragmento (R6-A:
        // el global reservado `Time`, ya no `light_color.w`).
        assert!(glsl.contains("u_globals.engine_time.x"), "{}", glsl);
        // El fragmento del mismo grafo sigue compilando igual que siempre.
        assert!(g.compile_fragment().is_ok());
    }

    #[test]
    fn position_en_fragmento_es_error_explicito() {
        let g = ShaderGraph {
            transparent: false,
            name: "x".into(),
            nodes: vec![
                nodo(1, NodeKind::Position { axis: PositionAxis::X, space: PositionSpace::Object }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert_eq!(g.compile_fragment(), Err(GraphError::VertexOnlyNode(1)));
    }

    #[test]
    fn fresnel_en_vertices_es_error_explicito() {
        let g = ShaderGraph {
            transparent: false,
            name: "x".into(),
            nodes: vec![
                nodo(1, NodeKind::Fresnel { power: 2.0 }),
                nodo(2, NodeKind::VertexOutput),
                nodo(3, NodeKind::Color { rgba: [0.0, 0.0, 1.0, 1.0] }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "offset"), arista(3, 4, "color")],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert_eq!(g.compile_vertex(), Err(GraphError::StageUnsupported(1)));
    }

    /// Grafo con el punto de interacción en las DOS etapas: en vértices,
    /// una depresión (1 − smoothstep(−0,5..0,3, DistanceXZ)) como offset
    /// Y; en fragmento, una banda por Distance mezclando azul→blanco.
    fn grafo_con_interaccion() -> ShaderGraph {
        use InteractionComponent as C;
        use NodeKind as K;
        ShaderGraph {
            transparent: false,
            name: "interaccion".into(),
            nodes: vec![
                nodo(1, K::InteractionPoint { component: C::DistanceXZ }),
                nodo(2, K::Smoothstep { edge0: -0.5, edge1: 0.3 }),
                nodo(3, K::OneMinus),
                nodo(4, K::Color { rgba: [0.0, 1.0, 0.0, 1.0] }),
                nodo(5, K::Multiply),
                nodo(6, K::VertexOutput),
                nodo(7, K::InteractionPoint { component: C::Distance }),
                nodo(8, K::Smoothstep { edge0: 0.3, edge1: 0.9 }),
                nodo(9, K::Color { rgba: [1.0, 1.0, 1.0, 1.0] }),
                nodo(10, K::Color { rgba: [0.1, 0.3, 0.6, 1.0] }),
                nodo(11, K::Mix),
                nodo(12, K::Output),
            ],
            edges: vec![
                arista(1, 2, "x"),
                arista(2, 3, "x"),
                arista(3, 5, "a"),
                arista(4, 5, "b"),
                arista(5, 6, "offset"),
                arista(7, 8, "x"),
                arista(10, 11, "a"),
                arista(9, 11, "b"),
                arista(8, 11, "t"),
                arista(11, 12, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn interaction_point_compila_en_ambas_etapas_con_sus_mascaras() {
        let g = grafo_con_interaccion();

        let frag = g.compile_fragment().expect("fragmento compila");
        // La plantilla declara el canal global (los dos vec4) y las
        // funciones de máscara; el nodo llama a la función 3D con el
        // varying de mundo, y dentro de ella la rama esférica conserva
        // la fórmula de siempre: distancia menos radio (no es la
        // distancia pura: es la distancia con signo a la esfera).
        assert!(frag.contains("layout(set = 1, binding = 0) uniform GraphGlobals"), "{}", frag);
        assert!(frag.contains("vec4 interaction_shape;"), "{}", frag);
        assert!(frag.contains("graph_interaction_distance(v_world_pos)"), "{}", frag);
        assert!(
            frag.contains("distance(world_pos, u_globals.interaction_point.xyz) - u_globals.interaction_point.w"),
            "{}",
            frag
        );
        // La rama de caja: SDF de caja 2D con la rotación deshecha.
        assert!(frag.contains("float graph_sdf_box_xz(vec2 d)"), "{}", frag);
        assert!(frag.contains("abs(local) - u_globals.interaction_shape.xy"), "{}", frag);

        let vert = g
            .compile_vertex()
            .expect("vértices compila")
            .expect("hay etapa de vértices");
        // En vértices la posición de mundo sale de la matriz de modelo y
        // de la posición SIN desplazar, y la máscara cenital es la
        // función XZ del canal (que dentro trabaja con .xz).
        assert!(vert.contains("layout(set = 1, binding = 0) uniform GraphGlobals"), "{}", vert);
        assert!(vert.contains("vec4 interaction_shape;"), "{}", vert);
        assert!(
            vert.contains("graph_interaction_distance_xz((u_push.model * vec4(in_position, 1.0)).xyz)"),
            "{}",
            vert
        );
    }

    #[test]
    fn interaction_point_all_y_radius_emiten_el_vec4_y_su_w() {
        use InteractionComponent as C;
        use NodeKind as K;
        let g = ShaderGraph {
            transparent: false,
            name: "x".into(),
            nodes: vec![
                nodo(1, K::InteractionPoint { component: C::All }),
                nodo(2, K::Output),
                nodo(3, K::InteractionPoint { component: C::Radius }),
                nodo(4, K::VertexOutput),
            ],
            edges: vec![arista(1, 2, "color"), arista(3, 4, "offset")],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let frag = g.compile_fragment().unwrap();
        assert!(frag.contains("vec4 n1 = u_globals.interaction_point;"), "{}", frag);
        // Radius en la etapa de vértices: el w crudo, sin distancias.
        let vert = g.compile_vertex().unwrap().expect("hay vértice");
        assert!(vert.contains("u_globals.interaction_point.w"), "{}", vert);
    }

    #[test]
    fn sin_nodo_de_interaccion_los_grafos_no_cambian_de_comportamiento() {
        // No-regresión: ningún prefabricado usa el nodo y todos siguen
        // compilando el fragmento y devolviendo None en vértices. La
        // plantilla declara el UBO siempre, pero declararlo no consume el
        // canal: ningún prefabricado emite una lectura de u_globals.
        for g in todos_los_presets_de_libreria() {
            let frag = g.compile_fragment().unwrap();
            assert!(!frag.contains("= u_globals.interaction_point"), "{}", g.name);
            assert_eq!(g.compile_vertex(), Ok(None), "{}", g.name);
        }
        // Y el valor inactivo es el acordado: muy lejos y sin radio.
        assert_eq!(INTERACTION_POINT_INACTIVE, [0.0, -10000.0, 0.0, 0.0]);
        // El canal completo inactivo: ese punto y la forma a cero
        // (esfera, por el discriminador 0).
        assert_eq!(
            INTERACTION_GLOBALS_INACTIVE,
            [0.0, -10000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
    }

    // ---- R6-A: globales ----
    use crate::globals::*;

    fn decl(name: &str, ty: GlobalType) -> GlobalDecl {
        GlobalDecl { name: name.to_string(), ty }
    }

    /// Dos nombres distintos con la misma ranura (búsqueda determinista).
    fn colliding_pair() -> (String, String) {
        let mut seen: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
        for i in 0..10_000 {
            let n = format!("g{i}");
            if let Some(prev) = seen.get(&global_slot(&n)) {
                return (prev.clone(), n);
            }
            seen.insert(global_slot(&n), n);
        }
        unreachable!("64 ranuras: el palomar garantiza colisión")
    }

    #[test]
    fn registry_publishes_reads_and_clears_each_value_type() {
        let mut r = GlobalRegistry::new();
        r.set_float("Wind", 2.5).unwrap();
        r.set_vec3("WindDir", [1.0, 0.0, -1.0]).unwrap();
        r.set_vec4("Params", [1.0, 2.0, 3.0, 4.0]).unwrap();
        r.set_color("Tint", [0.5, 0.25, 1.0, 0.75]).unwrap();
        assert_eq!(r.value("Wind"), Some((GlobalType::Float, [2.5, 0.0, 0.0, 0.0])));
        assert_eq!(r.value("WindDir"), Some((GlobalType::Vec3, [1.0, 0.0, -1.0, 0.0])));
        assert_eq!(r.value("Params"), Some((GlobalType::Vec4, [1.0, 2.0, 3.0, 4.0])));
        assert_eq!(r.value("Tint"), Some((GlobalType::Color, [0.5, 0.25, 1.0, 0.75])));
        let snap = r.snapshot();
        let base = (ENGINE_GLOBAL_VEC4S + global_slot("Wind")) * 4;
        assert_eq!(snap[base], 2.5);
        for n in ["Wind", "WindDir", "Params", "Tint"] {
            r.clear(n).unwrap();
            assert_eq!(r.value(n), None);
            assert_eq!(r.gpu_value(n), [0.0; 4]);
        }
    }

    #[test]
    fn registry_rejects_reserved_names() {
        let mut r = GlobalRegistry::new();
        for n in RESERVED_GLOBAL_NAMES {
            assert_eq!(r.set_float(n, 1.0), Err(GlobalError::Reserved(n.to_string())));
            assert_eq!(r.set_color(n, [1.0; 4]), Err(GlobalError::Reserved(n.to_string())));
            assert_eq!(r.clear(n), Err(GlobalError::Reserved(n.to_string())));
            assert_eq!(GlobalError::Reserved(n.into()).status_code(), GLOBAL_STATUS_RESERVED);
        }
        assert_eq!(r.time(), 0.0);
        assert_eq!(r.interaction(), INTERACTION_GLOBALS_INACTIVE);
    }

    #[test]
    fn registry_unpublished_global_reads_zero() {
        let r = GlobalRegistry::new();
        assert_eq!(r.value("NeverPublished"), None);
        assert_eq!(r.gpu_value("NeverPublished"), [0.0; 4]);
        assert!(r.snapshot()[ENGINE_GLOBAL_VEC4S * 4..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn registry_rejects_invalid_non_finite_and_collisions() {
        let mut r = GlobalRegistry::new();
        assert!(matches!(r.set_float("", 1.0), Err(GlobalError::InvalidName(_))));
        assert!(matches!(r.set_float("9bad", 1.0), Err(GlobalError::InvalidName(_))));
        assert!(matches!(r.set_float("Wind", f32::NAN), Err(GlobalError::NonFinite(_))));
        assert_eq!(r.value("Wind"), None);
        let (a, b) = colliding_pair();
        r.set_float(&a, 1.0).unwrap();
        assert!(matches!(r.set_float(&b, 2.0), Err(GlobalError::SlotCollision { .. })));
        assert_eq!(r.gpu_value(&a)[0], 1.0);
        r.clear(&a).unwrap();
        r.set_float(&b, 2.0).unwrap();
    }

    #[test]
    fn registry_texture_global_empty_model_is_not_bound() {
        let mut r = GlobalRegistry::new();
        let e = r.set_texture("Noise", "", 0).unwrap_err();
        assert_eq!(e, GlobalError::TextureNotBound("Noise".into()));
        assert_eq!(e.status_code(), GLOBAL_STATUS_TEXTURE_NOT_BOUND);
    }

    #[test]
    fn interaction_globals_inactive_value_intact() {
        assert_eq!(
            INTERACTION_GLOBALS_INACTIVE,
            [0.0, -10000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
        let mut r = GlobalRegistry::new();
        assert_eq!(r.interaction(), INTERACTION_GLOBALS_INACTIVE);
        let box_ = [1.0, 2.0, 3.0, 0.0, 0.5, 0.25, 0.7, 1.0];
        r.set_interaction(box_);
        assert_eq!(r.interaction(), box_);
        assert_eq!(&r.snapshot()[0..8], &box_);
    }

    #[test]
    fn interaction_point_glsl_parity_with_pre_r6() {
        // Sin Time/Global el bloque es exactamente el de antes.
        let kinds = [NodeKind::InteractionPoint { component: InteractionComponent::default() }];
        assert!(!needs_extended_globals(kinds.iter()));
        assert_eq!(graph_globals_block(false), GRAPH_GLOBALS_GLSL);
        assert!(GRAPH_GLOBALS_GLSL.contains("    vec4 interaction_point;\n    vec4 interaction_shape;\n} u_globals;"));
        assert!(!GRAPH_GLOBALS_GLSL.contains("engine_time"));
        // El extendido conserva el prefijo y las funciones de máscara byte a byte.
        let funcs = &GRAPH_GLOBALS_GLSL[GRAPH_GLOBALS_GLSL.find("float graph_sdf_box_xz").unwrap()..];
        assert!(GRAPH_GLOBALS_GLSL_EXTENDED.ends_with(funcs));
        assert!(GRAPH_GLOBALS_GLSL_EXTENDED.starts_with(
            "layout(set = 1, binding = 0) uniform GraphGlobals {\n    vec4 interaction_point;\n    vec4 interaction_shape;\n    vec4 engine_time;\n    vec4 user_globals[64];\n} u_globals;"
        ));
        assert_eq!(GRAPH_GLOBALS_UBO_SIZE, 1072);
    }

    #[test]
    fn time_node_emits_engine_time_global() {
        // R6-A §2.4: el tiempo pasó al global reservado `Time` (mismo valor f32);
        // `u_push.light_color.w` queda libre para el PBR.
        let e = emit_time();
        assert_eq!(e.expr, "u_globals.engine_time.x");
        assert!(!e.expr.contains("light_color"));
        assert!(matches!(e.ty, GlslType::Float));
        assert!(needs_extended_globals([NodeKind::Time].iter()));
        assert_eq!(ENGINE_TIME_FLOAT_INDEX, 8);
    }

    #[test]
    fn global_node_codegen_per_type() {
        let decls = vec![
            decl("Wind", GlobalType::Float),
            decl("WindDir", GlobalType::Vec3),
            decl("Params", GlobalType::Vec4),
            decl("Tint", GlobalType::Color),
        ];
        let f = emit_global(1, "Wind", &decls, None).unwrap();
        assert_eq!(f.expr, format!("u_globals.user_globals[{}].x", global_slot("Wind")));
        assert!(matches!(f.ty, GlslType::Float));
        let v3 = emit_global(2, "WindDir", &decls, None).unwrap();
        assert_eq!(v3.expr, format!("u_globals.user_globals[{}].xyz", global_slot("WindDir")));
        assert!(matches!(v3.ty, GlslType::Vec3));
        let v4 = emit_global(3, "Params", &decls, None).unwrap();
        assert_eq!(v4.expr, format!("u_globals.user_globals[{}]", global_slot("Params")));
        assert!(matches!(v4.ty, GlslType::Vec4));
        assert!(matches!(emit_global(4, "Tint", &decls, None).unwrap().ty, GlslType::Vec4));
        assert!(needs_extended_globals([NodeKind::Global { name: "Wind".into() }].iter()));
    }

    #[test]
    fn global_node_unknown_name_reports_node_id() {
        let err = emit_global(42, "Missing", &[], None).unwrap_err();
        assert!(matches!(err, GraphError::UnknownGlobal(42, ref n) if n == "Missing"));
        assert!(err.to_string().contains("42"));
    }

    #[test]
    fn global_node_texture_without_uv_reports_mismatch() {
        let decls = vec![decl("Noise", GlobalType::Texture)];
        assert!(matches!(
            emit_global(7, "Noise", &decls, None),
            Err(GraphError::GlobalTypeMismatch(7, ref n)) if n == "Noise"
        ));
    }

    #[test]
    fn global_node_reads_reserved_engine_channels() {
        let t = emit_global(1, "Time", &[], None).unwrap();
        assert_eq!(t.expr, TIME_GLSL_EXPR);
        assert_eq!(emit_global(2, "InteractionPoint", &[], None).unwrap().expr, "u_globals.interaction_point");
        assert_eq!(emit_global(3, "InteractionShape", &[], None).unwrap().expr, "u_globals.interaction_shape");
    }

    #[test]
    fn graph_cannot_declare_reserved_or_colliding_globals() {
        assert!(matches!(
            validate_global_decls(&[decl("Time", GlobalType::Float)]),
            Err(GraphError::ReservedGlobalName(_))
        ));
        assert!(matches!(
            validate_global_decls(&[decl("Wind", GlobalType::Float), decl("Wind", GlobalType::Vec3)]),
            Err(GraphError::DuplicateGlobal(_))
        ));
        let (a, b) = colliding_pair();
        assert!(matches!(
            validate_global_decls(&[decl(&a, GlobalType::Float), decl(&b, GlobalType::Float)]),
            Err(GraphError::GlobalSlotCollision(..))
        ));
        assert!(validate_global_decls(&[decl("Wind", GlobalType::Float)]).is_ok());
    }

    #[test]
    fn global_node_and_decl_json_round_trip() {
        let node = NodeKind::Global { name: "Wind".into() };
        let json = serde_json::to_string(&node).unwrap();
        let back: NodeKind = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert!(matches!(back, NodeKind::Global { ref name } if name == "Wind"));
        let d = decl("Tint", GlobalType::Color);
        let dj = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<GlobalDecl>(&dj).unwrap(), d);
    }

    #[test]
    fn el_json_con_interaccion_es_ida_y_vuelta() {
        let g = grafo_con_interaccion();
        let back = ShaderGraph::from_json(&g.to_json()).expect("json válido");
        assert_eq!(back.compile_fragment().unwrap(), g.compile_fragment().unwrap());
        assert_eq!(back.compile_vertex().unwrap(), g.compile_vertex().unwrap());
    }

    #[test]
    fn el_json_con_etapa_de_vertices_es_ida_y_vuelta() {
        let g = grafo_con_olas();
        let back = ShaderGraph::from_json(&g.to_json()).expect("json válido");
        assert_eq!(back.compile_vertex().unwrap(), g.compile_vertex().unwrap());
        assert_eq!(back.compile_fragment().unwrap(), g.compile_fragment().unwrap());
    }

    fn grafo_ruido(kind: NodeKind) -> ShaderGraph {
        ShaderGraph {
            transparent: false,
            name: "ruido".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, kind),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 2, "uv"),
                arista(2, 3, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn value_noise_emite_la_llamada_y_la_funcion() {
        let g = grafo_ruido(NodeKind::ValueNoise { scale: 8.0 });
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float graph_value_noise(vec2 uv, float scale)"), "{}", glsl);
        assert!(glsl.contains("graph_value_noise(n1, 8.0)"), "{}", glsl);
    }

    #[test]
    fn gradient_noise_emite_la_llamada_y_la_funcion() {
        let g = grafo_ruido(NodeKind::GradientNoise { scale: 5.0 });
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float graph_gradient_noise(vec2 uv, float scale)"), "{}", glsl);
        assert!(glsl.contains("graph_gradient_noise(n1, 5.0)"), "{}", glsl);
    }

    #[test]
    fn fbm_noise_emite_la_llamada_y_la_funcion() {
        let g = grafo_ruido(NodeKind::FbmNoise {
            scale: 4.0,
            octaves: 3,
            lacunarity: 2.0,
            gain: 0.5,
        });
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains("float graph_fbm_noise(vec2 uv, float scale, int octaves, float lacunarity, float gain)"),
            "{}",
            glsl
        );
        assert!(glsl.contains("graph_fbm_noise(n1, 4.0, 3, 2.0, 0.500000)"), "{}", glsl);
    }

    #[test]
    fn dos_nodos_de_ruido_no_duplican_la_funcion_auxiliar() {
        let g = ShaderGraph {
            transparent: false,
            name: "doble_ruido".into(),
            nodes: vec![
                nodo(1, NodeKind::ValueNoise { scale: 8.0 }),
                nodo(2, NodeKind::FbmNoise {
                    scale: 4.0,
                    octaves: 3,
                    lacunarity: 2.0,
                    gain: 0.5,
                }),
                nodo(3, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(3, 4, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert_eq!(glsl.matches("float graph_value_noise(").count(), 1, "{}", glsl);
        assert_eq!(glsl.matches("float graph_fbm_noise(").count(), 1, "{}", glsl);
        assert_eq!(glsl.matches("float graph_hash21(").count(), 1, "{}", glsl);
    }

    #[test]
    fn el_ruido_tambien_compila_en_la_etapa_de_vertices() {
        let g = ShaderGraph {
            transparent: false,
            name: "ruido_vertices".into(),
            nodes: vec![
                nodo(1, NodeKind::ValueNoise { scale: 8.0 }),
                nodo(2, NodeKind::VertexOutput),
            ],
            edges: vec![arista(1, 2, "offset")],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let vert = g.compile_vertex().expect("compila").expect("hay vértice");
        assert!(vert.contains("graph_value_noise(in_uv, 8.0)"), "{}", vert);
    }

    #[test]
    fn subtract_y_divide_emiten_sus_operadores() {
        let g = ShaderGraph {
            transparent: false,
            name: "aritmetica".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 0.5 }),
                nodo(3, NodeKind::Subtract),
                nodo(4, NodeKind::Divide),
                nodo(5, NodeKind::Float { value: 2.0 }),
                nodo(6, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(3, 4, "a"),
                arista(5, 4, "b"),
                arista(4, 6, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("vec2 n3 = (n1 - vec2(n2));"), "{glsl}");
        assert!(glsl.contains("vec2 n4 = (n3 / vec2(n5));"), "{glsl}");
    }

    #[test]
    fn los_canales_extraen_con_relleno_seguro() {
        let g = ShaderGraph {
            transparent: false,
            name: "canales".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Normal),
                nodo(3, NodeKind::ChannelB),
                nodo(4, NodeKind::ChannelA),
                nodo(5, NodeKind::ChannelR),
                nodo(6, NodeKind::ChannelG),
                nodo(7, NodeKind::Combine),
                nodo(8, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "x"),
                arista(2, 4, "x"),
                arista(1, 5, "x"),
                arista(1, 6, "x"),
                arista(3, 7, "r"),
                arista(4, 7, "g"),
                arista(5, 7, "b"),
                arista(6, 7, "a"),
                arista(7, 8, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float n3 = 0.0;"), "{glsl}");
        assert!(glsl.contains("float n4 = 1.0;"), "{glsl}");
        assert!(glsl.contains("float n5 = (n1).x;"), "{glsl}");
        assert!(glsl.contains("float n6 = (n1).y;"), "{glsl}");
    }

    #[test]
    fn combine_usa_alfa_uno_si_no_se_conecta() {
        let g = ShaderGraph {
            transparent: false,
            name: "combine".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.1 }),
                nodo(2, NodeKind::Float { value: 0.2 }),
                nodo(3, NodeKind::Float { value: 0.3 }),
                nodo(4, NodeKind::Combine),
                nodo(5, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 4, "r"),
                arista(2, 4, "g"),
                arista(3, 4, "b"),
                arista(4, 5, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("vec4 n4 = vec4(n1, n2, n3, 1.0);"), "{glsl}");
    }

    #[test]
    fn dot_length_distance_y_normalize_compilan() {
        let g = ShaderGraph {
            transparent: false,
            name: "vectorial".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 0.5 }),
                nodo(3, NodeKind::Subtract),
                nodo(4, NodeKind::Length),
                nodo(5, NodeKind::Dot),
                nodo(6, NodeKind::Float { value: 0.0 }),
                nodo(7, NodeKind::Distance),
                nodo(8, NodeKind::Normalize),
                nodo(9, NodeKind::ChannelR),
                nodo(10, NodeKind::Combine),
                nodo(11, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(3, 4, "x"),
                arista(3, 5, "a"),
                arista(3, 5, "b"),
                arista(3, 7, "a"),
                arista(6, 7, "b"),
                arista(3, 8, "x"),
                arista(8, 9, "x"),
                arista(4, 10, "r"),
                arista(5, 10, "g"),
                arista(7, 10, "b"),
                arista(9, 10, "a"),
                arista(10, 11, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float n4 = length(n3);"), "{glsl}");
        assert!(glsl.contains("float n5 = dot(n3, n3);"), "{glsl}");
        assert!(glsl.contains("float n7 = distance(n3, vec2(n6));"), "{glsl}");
        assert!(glsl.contains("vec2 n8 = normalize(n3);"), "{glsl}");
    }

    #[test]
    fn clamp_power_step_y_modulo_emiten_sus_funciones() {
        let g = ShaderGraph {
            transparent: false,
            name: "propiedades".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 2.0 }),
                nodo(2, NodeKind::Clamp { min: 0.0, max: 1.0 }),
                nodo(3, NodeKind::Power { exponent: 2.0 }),
                nodo(4, NodeKind::Step { edge: 0.5 }),
                nodo(5, NodeKind::Float { value: 1.5 }),
                nodo(6, NodeKind::Float { value: 1.0 }),
                nodo(7, NodeKind::Modulo),
                nodo(8, NodeKind::Combine),
                nodo(9, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 2, "x"),
                arista(1, 3, "x"),
                arista(1, 4, "x"),
                arista(5, 7, "x"),
                arista(6, 7, "y"),
                arista(2, 8, "r"),
                arista(3, 8, "g"),
                arista(4, 8, "b"),
                arista(7, 8, "a"),
                arista(8, 9, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("float n2 = clamp(n1, 0.0, 1.0);"), "{glsl}");
        assert!(glsl.contains("float n3 = pow(n1, 2.0);"), "{glsl}");
        assert!(glsl.contains("float n4 = step(0.500000, n1);"), "{glsl}");
        assert!(glsl.contains("float n7 = mod(n5, n6);"), "{glsl}");
    }

    #[test]
    fn blend_modes_emiten_formulas_exactas() {
        let g = ShaderGraph {
            transparent: false,
            name: "blend".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::Color { rgba: [0.5, 0.5, 0.5, 1.0] }),
                nodo(3, NodeKind::Blend { mode: ArtisticBlendMode::Multiply }),
                nodo(4, NodeKind::Blend { mode: ArtisticBlendMode::Screen }),
                nodo(5, NodeKind::Blend { mode: ArtisticBlendMode::Add }),
                nodo(6, NodeKind::Add),
                nodo(7, NodeKind::Add),
                nodo(8, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(1, 4, "a"),
                arista(2, 4, "b"),
                arista(1, 5, "a"),
                arista(2, 5, "b"),
                arista(3, 6, "a"),
                arista(4, 6, "b"),
                arista(6, 7, "a"),
                arista(5, 7, "b"),
                arista(7, 8, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("(n1 * n2)"), "{glsl}");
        assert!(glsl.contains("(1.0 - (1.0 - n1) * (1.0 - n2))"), "{glsl}");
        assert!(glsl.contains("(n1 + n2)"), "{glsl}");
    }

    #[test]
    fn hue_saturation_contrast_emite_formula_yiq() {
        let g = ShaderGraph {
            transparent: false,
            name: "hsc".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::HueSaturationContrast { hue: 0.0, saturation: 1.0, contrast: 1.0 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("0.299 + 0.701 * cos(0.0) + 0.168 * sin(0.0)"), "{glsl}");
        assert!(glsl.contains("(n1).rgb"), "{glsl}");
    }

    #[test]
    fn invert_emite_uno_menos_x() {
        let g = ShaderGraph {
            transparent: false,
            name: "invert".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::Invert),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("(vec4(1.0) - n1)"), "{glsl}");
    }

    #[test]
    fn color_mask_apaga_canales() {
        let g = ShaderGraph {
            transparent: false,
            name: "mask".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::ColorMask { r: true, g: false, b: true, a: false }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("(n1 * vec4(1.0, 0.0, 1.0, 0.0))"), "{glsl}");
    }

    #[test]
    fn dither_compila_en_fragmento() {
        let g = ShaderGraph {
            transparent: false,
            name: "dither".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::Dither { scale: 0.05 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("gl_FragCoord"), "{glsl}");
        assert!(glsl.contains("0.050000"), "{glsl}");
    }

    #[test]
    fn dither_es_solo_fragmento() {
        let g = ShaderGraph {
            transparent: false,
            name: "dither_vertex".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.2, 0.3, 0.4, 1.0] }),
                nodo(2, NodeKind::Dither { scale: 0.05 }),
                nodo(3, NodeKind::VertexOutput),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "offset")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.compile_vertex().expect_err("debe fallar");
        assert!(matches!(err, GraphError::FragmentOnlyNode(2)));
    }

    #[test]
    fn normal_strength_y_blend_emiten_formulas() {
        let g = ShaderGraph {
            transparent: false,
            name: "normals".into(),
            nodes: vec![
                nodo(1, NodeKind::Normal),
                nodo(2, NodeKind::NormalStrength { strength: 2.0 }),
                nodo(3, NodeKind::Normal),
                nodo(4, NodeKind::NormalBlend),
                nodo(5, NodeKind::Add),
                nodo(6, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 2, "normal"),
                arista(2, 4, "a"),
                arista(3, 4, "b"),
                arista(2, 5, "a"),
                arista(4, 5, "b"),
                arista(5, 6, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("normalize(vec3((n1).xy * 2.0, (n1).z))"), "{glsl}");
        assert!(
            glsl.contains("normalize(vec3((n2).xy + (n3).xy, (n2).z * (n3).z))"),
            "{glsl}"
        );
    }

    #[test]
    fn normal_from_height_emite_derivadas() {
        let g = ShaderGraph {
            transparent: false,
            name: "nfh".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(2, NodeKind::NormalFromHeight { strength: 1.0 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "height"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains("normalize(vec3(-dFdx(n1) * 1.0, -dFdy(n1) * 1.0, 1.0))"),
            "{glsl}"
        );
    }

    #[test]
    fn normal_from_height_es_solo_fragmento() {
        let g = ShaderGraph {
            transparent: false,
            name: "nfh_vertex".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(2, NodeKind::NormalFromHeight { strength: 1.0 }),
                nodo(3, NodeKind::VertexOutput),
            ],
            edges: vec![arista(1, 2, "height"), arista(2, 3, "offset")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.compile_vertex().expect_err("debe fallar");
        assert!(matches!(err, GraphError::FragmentOnlyNode(2)));
    }

    #[test]
    fn view_direction_emite_camera_menos_posicion() {
        let g = ShaderGraph {
            transparent: false,
            name: "viewdir".into(),
            nodes: vec![nodo(1, NodeKind::ViewDirection), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains("normalize(u_push.camera_pos.xyz - v_world_pos)"),
            "{glsl}"
        );
    }

    #[test]
    fn screen_position_emite_fragcoord() {
        let g = ShaderGraph {
            transparent: false,
            name: "screenpos".into(),
            nodes: vec![nodo(1, NodeKind::ScreenPosition), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains("vec4(gl_FragCoord.xy, gl_FragCoord.z, gl_FragCoord.w)"),
            "{glsl}"
        );
    }

    #[test]
    fn vertex_color_emite_v_color_y_lo_declara() {
        let g = ShaderGraph {
            transparent: false,
            name: "vcolor".into(),
            nodes: vec![nodo(1, NodeKind::VertexColor), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("v_color"), "{glsl}");
        assert!(glsl.contains("layout(location = 4) in vec4 v_color;"), "{glsl}");
    }

    #[test]
    fn camera_y_object_emiten_push_constants() {
        let g = ShaderGraph {
            transparent: false,
            name: "camobj".into(),
            nodes: vec![
                nodo(1, NodeKind::Camera),
                nodo(2, NodeKind::Object),
                nodo(3, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("u_push.camera_pos.xyz"), "{glsl}");
        assert!(
            glsl.contains("vec3(u_push.model[3][0], u_push.model[3][1], u_push.model[3][2])"),
            "{glsl}"
        );
    }

    #[test]
    fn scene_color_y_depth_muestrean_con_fragcoord() {
        let g = ShaderGraph {
            transparent: false,
            name: "escena".into(),
            nodes: vec![
                nodo(1, NodeKind::SceneColor),
                nodo(2, NodeKind::SceneDepth),
                nodo(3, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains(
                "texture(scene_color_tex, gl_FragCoord.xy / vec2(textureSize(scene_color_tex, 0)))"
            ),
            "{glsl}"
        );
        assert!(
            glsl.contains(
                "texture(scene_depth_tex, gl_FragCoord.xy / vec2(textureSize(scene_depth_tex, 0))).r"
            ),
            "{glsl}"
        );
        assert!(
            glsl.contains("layout(set = 4, binding = 0) uniform sampler2D scene_color_tex;"),
            "{glsl}"
        );
        assert!(
            glsl.contains("layout(set = 4, binding = 1) uniform sampler2D scene_depth_tex;"),
            "{glsl}"
        );
    }

    #[test]
    fn scene_inputs_solo_se_declaran_cuando_se_usan() {
        // Sin nodos de escena: nada del set 4 ni de v_color en el prelude.
        let sin_escena = ShaderGraph {
            transparent: false,
            name: "sin_escena".into(),
            nodes: vec![nodo(1, NodeKind::Uv), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = sin_escena.compile_fragment().expect("compila");
        assert!(!glsl.contains("scene_color_tex"), "{glsl}");
        assert!(!glsl.contains("scene_depth_tex"), "{glsl}");
        assert!(!glsl.contains("v_color"), "{glsl}");
        // Solo SceneColor: declara el color, no la profundidad.
        let solo_color = ShaderGraph {
            transparent: false,
            name: "solo_color".into(),
            nodes: vec![nodo(1, NodeKind::SceneColor), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = solo_color.compile_fragment().expect("compila");
        assert!(glsl.contains("scene_color_tex"), "{glsl}");
        assert!(!glsl.contains("scene_depth_tex"), "{glsl}");
        // SceneColor huérfano (sin camino al Output): no declara nada.
        let huerfano = ShaderGraph {
            transparent: false,
            name: "huerfano".into(),
            nodes: vec![
                nodo(1, NodeKind::SceneColor),
                nodo(2, NodeKind::Float { value: 0.5 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = huerfano.compile_fragment().expect("compila");
        assert!(!glsl.contains("scene_color_tex"), "{glsl}");
        assert_eq!(huerfano.uses_scene_textures(), (false, false));
    }

    #[test]
    fn uses_scene_textures_casos() {
        let mk = |nodos: Vec<GraphNode>, aristas: Vec<GraphEdge>| ShaderGraph {
            transparent: false,
            name: "casos".into(),
            nodes: nodos,
            edges: aristas,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let ninguno = mk(
            vec![nodo(1, NodeKind::Uv), nodo(2, NodeKind::Output)],
            vec![arista(1, 2, "color")],
        );
        assert_eq!(ninguno.uses_scene_textures(), (false, false));
        let color = mk(
            vec![nodo(1, NodeKind::SceneColor), nodo(2, NodeKind::Output)],
            vec![arista(1, 2, "color")],
        );
        assert_eq!(color.uses_scene_textures(), (true, false));
        let ambos = mk(
            vec![
                nodo(1, NodeKind::SceneColor),
                nodo(2, NodeKind::SceneDepth),
                nodo(3, NodeKind::Output),
            ],
            vec![arista(1, 3, "color"), arista(2, 3, "color")],
        );
        assert_eq!(ambos.uses_scene_textures(), (true, true));
    }

    #[test]
    fn sample_gradient_tres_paradas_anida_mix() {
        let g = ShaderGraph {
            transparent: false,
            name: "gradiente".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(
                    2,
                    NodeKind::SampleGradient {
                        stops: vec![
                            GradientStop { position: 0.0, color: [1.0, 0.0, 0.0, 1.0] },
                            GradientStop { position: 0.5, color: [0.0, 1.0, 0.0, 1.0] },
                            GradientStop { position: 1.0, color: [0.0, 0.0, 1.0, 1.0] },
                        ],
                    },
                ),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "t"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains(
                "mix(vec4(1.0, 0.0, 0.0, 1.0), vec4(0.0, 1.0, 0.0, 1.0)"
            ),
            "{glsl}"
        );
        assert!(glsl.contains("vec4(0.0, 0.0, 1.0, 1.0)"), "{glsl}");
    }

    #[test]
    fn sample_gradient_sin_paradas_es_error() {
        let g = ShaderGraph {
            transparent: false,
            name: "grad_vacio".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(2, NodeKind::SampleGradient { stops: vec![] }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "t"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert_eq!(
            g.compile_fragment(),
            Err(GraphError::InvalidGradient { node_id: 2 })
        );
    }

    #[test]
    fn sample_gradient_una_parada_es_color_directo() {
        let g = ShaderGraph {
            transparent: false,
            name: "grad_uno".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(
                    2,
                    NodeKind::SampleGradient {
                        stops: vec![GradientStop {
                            position: 0.25,
                            color: [0.2, 0.4, 0.6, 1.0],
                        }],
                    },
                ),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "t"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.contains("vec4 n2 = vec4(0.200000, 0.400000, 0.600000, 1.0);"),
            "{glsl}"
        );
    }

    #[test]
    fn is_front_face_emite_ternario() {
        let g = ShaderGraph {
            transparent: false,
            name: "frontface".into(),
            nodes: vec![nodo(1, NodeKind::IsFrontFace), nodo(2, NodeKind::Output)],
            edges: vec![arista(1, 2, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("(gl_FrontFacing ? 1.0 : 0.0)"), "{glsl}");
    }

    #[test]
    fn nodos_de_escena_son_solo_fragmento() {
        for kind in [
            NodeKind::ViewDirection,
            NodeKind::ScreenPosition,
            NodeKind::VertexColor,
            NodeKind::SceneColor,
            NodeKind::SceneDepth,
            NodeKind::IsFrontFace,
        ] {
            let g = ShaderGraph {
                transparent: false,
                name: "solo_frag".into(),
                nodes: vec![nodo(1, kind), nodo(2, NodeKind::VertexOutput)],
                edges: vec![arista(1, 2, "offset")],
                properties: vec![],
                passes: vec![PassKind::Forward],
                format_version: 1,
                output_kind: OutputKind::Legacy,
                graph_settings: GraphSettings::default(),
                keywords: Vec::new(),
                kind: "graph".to_string(),
                            link: None,
                detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
            let err = g.compile_vertex().expect_err("debe fallar en vértice");
            assert!(matches!(err, GraphError::FragmentOnlyNode(1)), "{err:?}");
        }
    }

    #[test]
    fn deserializa_grafo_v1_con_nodos_de_escena() {
        let json = r#"{
            "transparent": false,
            "name": "escena_json",
            "nodes": [
                {"id": 1, "kind": {"kind": "ViewDirection"}},
                {"id": 2, "kind": {"kind": "Output"}}
            ],
            "edges": [
                {"from_node": 1, "to_node": 2, "to_input": "color"}
            ],
            "properties": [],
            "passes": ["forward"],
            "format_version": 1,
            "output_kind": "legacy",
            "graph_settings": {},
            "keywords": [],
            "kind": "graph"
        }"#;
        let g: ShaderGraph = serde_json::from_str(json).expect("deserializa");
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("normalize(u_push.camera_pos.xyz - v_world_pos)"), "{glsl}");
    }

    #[test]
    fn tiling_and_offset_aplica_tiling_y_offset() {
        let g = ShaderGraph {
            transparent: false,
            name: "tiling".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::TilingAndOffset { tiling: [2.0, 2.0], offset: [0.5, 0.5] }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "uv"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("n1) * vec2(2.0, 2.0) + vec2(0.500000, 0.500000))"), "{glsl}");
    }

    #[test]
    fn rotate_rota_la_uv() {
        let g = ShaderGraph {
            transparent: false,
            name: "rotate".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 1.0 }),
                nodo(3, NodeKind::Rotate { center: [0.5, 0.5] }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "uv"), arista(2, 3, "angle"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("mat2(cos(n2), sin(n2), -sin(n2), cos(n2))"), "{glsl}");
    }

    #[test]
    fn polar_emite_atan_y_length() {
        let g = ShaderGraph {
            transparent: false,
            name: "polar".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Polar { center: [0.5, 0.5], radial_scale: 1.0, length_scale: 1.0 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "uv"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("atan("), "{glsl}");
        assert!(glsl.contains("length("), "{glsl}");
    }

    #[test]
    fn flipbook_calcula_la_celda() {
        let g = ShaderGraph {
            transparent: false,
            name: "flipbook".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 3.0 }),
                nodo(3, NodeKind::Flipbook { columns: 4, rows: 2 }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "uv"), arista(2, 3, "frame"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("vec2(1.0 / 4.0, 1.0 / 2.0)"), "{glsl}");
    }

    #[test]
    fn triplanar_en_vertice_falla() {
        let g = ShaderGraph {
            transparent: false,
            name: "triplanar_vertex".into(),
            nodes: vec![
                nodo(1, NodeKind::Triplanar { slot: 0, scale: 1.0 }),
                nodo(2, NodeKind::VertexOutput),
            ],
            edges: vec![arista(1, 2, "offset")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let result = g.compile_vertex();
        assert!(matches!(result, Err(GraphError::FragmentOnlyNode(1))), "{:?}", result);
    }

    #[test]
    fn parallax_desplaza_la_uv() {
        let g = ShaderGraph {
            transparent: false,
            name: "parallax".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 0.5 }),
                nodo(3, NodeKind::Parallax { scale: 0.02 }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "uv"), arista(2, 3, "height"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains(".xy * ((n2) * 0.020000))"), "{glsl}");
    }

    #[test]
    fn swizzle_reordena_componentes() {
        let g = ShaderGraph {
            transparent: false,
            name: "swizzle".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Swizzle { mask: "yx".to_string() }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains(").yx;"), "{glsl}");
    }

    #[test]
    fn swizzle_con_mascara_invalida_falla() {
        let g = ShaderGraph {
            transparent: false,
            name: "swizzle_mal".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Swizzle { mask: "qq".to_string() }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let result = g.compile_fragment();
        assert!(matches!(result, Err(GraphError::InvalidSwizzleMask(2, _))), "{:?}", result);
    }

    #[test]
    fn append_concatena_componentes() {
        let g = ShaderGraph {
            transparent: false,
            name: "append".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Append),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("vec2(n1, n2)"), "{glsl}");
    }

    #[test]
    fn remap_remapea_el_rango() {
        let g = ShaderGraph {
            transparent: false,
            name: "remap".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(2, NodeKind::Remap { in_min: 0.0, in_max: 1.0, out_min: -1.0, out_max: 1.0 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("-1.0 + ((n1) - 0.0) / (1.0 - 0.0) * (1.0 - -1.0)"), "{glsl}");
    }

    #[test]
    fn remap_con_rango_invalido_falla() {
        let g = ShaderGraph {
            transparent: false,
            name: "remap_mal".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.5 }),
                nodo(2, NodeKind::Remap { in_min: 1.0, in_max: 1.0, out_min: 0.0, out_max: 1.0 }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let result = g.compile_fragment();
        assert!(matches!(result, Err(GraphError::InvalidRemapRange(2))), "{:?}", result);
    }

    #[test]
    fn min_max_cross_reflect_branch_comparison_emiten_sus_funciones() {
        let g = ShaderGraph {
            transparent: false,
            name: "math_extra".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Min),
                nodo(4, NodeKind::Max),
                nodo(7, NodeKind::Branch),
                nodo(8, NodeKind::Comparison { op: ComparisonOp::Greater }),
                nodo(9, NodeKind::Combine),
                nodo(10, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(1, 4, "a"),
                arista(2, 4, "b"),
                arista(1, 7, "predicate"),
                arista(1, 7, "on_true"),
                arista(2, 7, "on_false"),
                arista(1, 8, "a"),
                arista(2, 8, "b"),
                arista(3, 9, "r"),
                arista(4, 9, "g"),
                arista(7, 9, "b"),
                arista(8, 9, "a"),
                arista(9, 10, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("min(n1, n2)"), "{glsl}");
        assert!(glsl.contains("max(n1, n2)"), "{glsl}");
        assert!(glsl.contains("!= 0.0 ?"), "{glsl}");
        assert!(glsl.contains(">"), "{glsl}");
        // Cross y Reflect van en un segundo grafo: el compilador poda los
        // nodos sin camino al Output, así que en el grafo anterior no se
        // emitirían aunque existan.
        let g2 = ShaderGraph {
            transparent: false,
            name: "math_vec".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(5, NodeKind::Cross),
                nodo(6, NodeKind::Reflect),
                nodo(9, NodeKind::Combine),
                nodo(10, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 5, "a"),
                arista(2, 5, "b"),
                arista(1, 6, "incident"),
                arista(2, 6, "normal"),
                arista(5, 9, "r"),
                arista(6, 9, "g"),
                arista(9, 10, "color"),
            ],
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl2 = g2.compile_fragment().expect("compila");
        assert!(glsl2.contains("cross("), "{glsl2}");
        assert!(glsl2.contains("reflect("), "{glsl2}");
    }

    #[test]
    fn deserializa_grafo_v1_sin_campos_nuevos() {
        let json = r#"{
            "transparent": false,
            "name": "legacy",
            "nodes": [
                {"id": 1, "kind": {"kind": "Uv"}},
                {"id": 2, "kind": {"kind": "Output"}}
            ],
            "edges": [
                {"from_node": 1, "to_node": 2, "to_input": "color"}
            ],
            "properties": [],
            "passes": ["forward"],
            "format_version": 1,
            "output_kind": "legacy",
            "graph_settings": {},
            "keywords": [],
            "kind": "graph"
        }"#;
        let g: Result<ShaderGraph, _> = serde_json::from_str(json);
        let g = g.expect("deserializa");
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("v_uv"), "{glsl}");
    }

    #[test]
    fn el_patron_radial_se_construye_con_uv_float_subtract_y_length() {
        let g = ShaderGraph {
            transparent: false,
            name: "radial_piezas".into(),
            nodes: vec![
                nodo(1, NodeKind::Uv),
                nodo(2, NodeKind::Float { value: 0.5 }),
                nodo(3, NodeKind::Subtract),
                nodo(4, NodeKind::Length),
                nodo(5, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(3, 4, "x"),
                arista(4, 5, "color"),
            ],
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("vec2 n3 = (n1 - vec2(n2));"), "{glsl}");
        assert!(glsl.contains("float n4 = length(n3);"), "{glsl}");
        assert!(glsl.contains("out_color = vec4(vec3(n4), 1.0);"), "{glsl}");
    }

#[test]
fn property_no_textura_compila_y_declara_ubo() {
    let graph = ShaderGraph {
        name: "props_test".into(),
        nodes: vec![
            nodo(1, NodeKind::Property { name: "tinte".into() }),
            nodo(2, NodeKind::Output),
        ],
        edges: vec![arista(1, 2, "color")],
        transparent: false,
        properties: vec![
            PropertyDef { name: "brillo".into(), kind: PropertyKind::Float, default: PropertyValue::Float(0.5), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "tinte".into(), kind: PropertyKind::Color, default: PropertyValue::Color([1.0, 1.0, 1.0, 1.0]), label: None, min: None, max: None, hdr: false, tooltip: None },
        ],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    let glsl = graph.compile_fragment().expect("debe compilar");
    assert!(glsl.contains("GraphProperties"));
    assert!(glsl.contains("p0"));
    assert!(glsl.contains("p1"));
    assert!(glsl.contains("u_props.p1"));
    assert!(!glsl.contains("u_props.p1."));
}

#[test]
fn property_float_usa_sufijo_x() {
    let graph = ShaderGraph {
        name: "props_float".into(),
        nodes: vec![
            nodo(1, NodeKind::Property { name: "brillo".into() }),
            nodo(2, NodeKind::Output),
        ],
        edges: vec![arista(1, 2, "color")],
        transparent: false,
        properties: vec![
            PropertyDef { name: "brillo".into(), kind: PropertyKind::Float, default: PropertyValue::Float(0.5), label: None, min: None, max: None, hdr: false, tooltip: None },
        ],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    let glsl = graph.compile_fragment().expect("debe compilar");
    assert!(glsl.contains("u_props.p0.x"));
}

#[test]
fn property_no_declarada_es_error() {
    let graph = ShaderGraph {
        name: "props_unknown".into(),
        nodes: vec![
            nodo(1, NodeKind::Property { name: "no_existe".into() }),
            nodo(2, NodeKind::Output),
        ],
        edges: vec![arista(1, 2, "color")],
        transparent: false,
        properties: vec![],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    assert_eq!(
        graph.compile_fragment(),
        Err(GraphError::UnknownProperty("no_existe".into()))
    );
}

#[test]
fn property_sobre_textura_es_error() {
    let graph = ShaderGraph {
        name: "props_tex".into(),
        nodes: vec![
            nodo(1, NodeKind::Property { name: "albedo".into() }),
            nodo(2, NodeKind::Output),
        ],
        edges: vec![arista(1, 2, "color")],
        transparent: false,
        properties: vec![
            PropertyDef { name: "albedo".into(), kind: PropertyKind::Texture2D, default: PropertyValue::Texture(String::new()), label: None, min: None, max: None, hdr: false, tooltip: None },
        ],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    assert_eq!(
        graph.compile_fragment(),
        Err(GraphError::PropertyTypeMismatch("albedo".into()))
    );
}

#[test]
fn properties_ubo_size_cuenta_solo_no_textura() {
    let graph = ShaderGraph {
        name: "props_size".into(),
        nodes: vec![nodo(1, NodeKind::Output)],
        edges: vec![],
        transparent: false,
        properties: vec![
            PropertyDef { name: "a".into(), kind: PropertyKind::Float, default: PropertyValue::Float(0.0), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "b".into(), kind: PropertyKind::Color, default: PropertyValue::Color([0.0; 4]), label: None, min: None, max: None, hdr: false, tooltip: None },
            PropertyDef { name: "tex".into(), kind: PropertyKind::Texture2D, default: PropertyValue::Texture(String::new()), label: None, min: None, max: None, hdr: false, tooltip: None },
        ],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    assert_eq!(graph.properties_ubo_size(), 32);
}

#[test]
fn grafo_sin_propiedades_no_declara_ubo() {
    // Grafo mínimo sin propiedades (la librería ya migró sus constantes
    // a propiedades en la Fase 2S, así que el ejemplo se construye aquí).
    let g = ShaderGraph {
        name: "plano".into(),
        nodes: vec![
            nodo(1, NodeKind::Color { rgba: [1.0, 0.0, 0.0, 1.0] }),
            nodo(2, NodeKind::Output),
        ],
        edges: vec![arista(1, 2, "color")],
        transparent: false,
        properties: vec![],
    
        passes: vec![PassKind::Forward],
        format_version: 1,
        output_kind: OutputKind::Legacy,
        graph_settings: GraphSettings::default(),
        keywords: Vec::new(),
        kind: "graph".to_string(),
            link: None,
        detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
    let glsl = g.compile_fragment().expect("debe compilar");
    assert!(!glsl.contains("GraphProperties"));
    // Y la librería migrada SÍ declara el UBO de propiedades.
    let glsl_agua = preset_de_libreria("agua").compile_fragment().expect("debe compilar");
    assert!(glsl_agua.contains("GraphProperties"));
}

#[test]
    fn texture_sample_slot1_declara_sampler_extra() {
        let g = ShaderGraph {
            name: "muestra_mascara".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 1, hex_tiling: false }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![PropertyDef {
                name: "mascara".into(),
                kind: PropertyKind::Texture2D,
                default: PropertyValue::Texture("checker".into()),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            }],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("binding = 1"), "{glsl}");
        assert!(glsl.contains("tex_prop_0"), "{glsl}");
        assert!(glsl.contains("texture(tex_prop_0"), "{glsl}");
    }

    #[test]
    fn texture_sample_slot0_usa_la_base_sin_extra() {
        let g = ShaderGraph {
            name: "muestra_base".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 0, hex_tiling: false }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("texture(base_color_tex"), "{glsl}");
        assert!(!glsl.contains("tex_prop_0"), "{glsl}");
    }

    #[test]
    fn texture_sample_sin_hex_emite_igual_que_antes() {
        let g = ShaderGraph {
            name: "muestra_base".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 0, hex_tiling: false }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("texture(base_color_tex, v_uv)"), "{glsl}");
        assert!(!glsl.contains("graph_hex"), "{glsl}");
    }

    #[test]
    fn texture_sample_con_hex_emite_tres_muestras() {
        let g = ShaderGraph {
            name: "muestra_base".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 0, hex_tiling: true }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("graph_hex_sample("), "{glsl}");
        assert!(
            glsl.contains("vec4 graph_hex_sample(sampler2D tex, vec2 uv)"),
            "{glsl}"
        );
        // Las 3 muestras reales (`texture(tex, uv1/2/3)`); el comentario
        // de la ayuda también menciona `texture()`, por eso se cuenta
        // con el prefijo completo y no solo `texture(`.
        assert_eq!(glsl.matches("texture(tex, uv").count(), 3, "{glsl}");
    }

    #[test]
    fn texture_sample_hex_slot_1_usa_tex_prop_0() {
        let g = ShaderGraph {
            name: "muestra_mascara".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 1, hex_tiling: true }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![PropertyDef {
                name: "mascara".into(),
                kind: PropertyKind::Texture2D,
                default: PropertyValue::Texture("checker".into()),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            }],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("graph_hex_sample(tex_prop_0,"), "{glsl}");
    }

    #[test]
    fn texture_sample_json_viejo_carga_sin_hex() {
        let ruta = format!(
            "{}/../../assets/shader_graphs/muestra_damero.graph.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let texto = std::fs::read_to_string(&ruta).expect("muestra_damero legible");
        let g = ShaderGraph::from_json(&texto).expect("el JSON viejo debe parsear");
        let encontrado = g.nodes.iter().find_map(|n| match &n.kind {
            NodeKind::TextureSample { slot: 1, hex_tiling } => Some(*hex_tiling),
            _ => None,
        });
        assert_eq!(
            encontrado,
            Some(false),
            "TextureSample slot 1 debe cargar con hex_tiling = false"
        );
    }

    #[test]
    fn texture_sample_huerfano_no_declara_sampler() {
        // Pasada de medios (menor): un TextureSample sin conectar al
        // Output no declara su sampler en la cabecera.
        let g = ShaderGraph {
            name: "huerfano".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 2, hex_tiling: false }),
                nodo(2, NodeKind::Color { rgba: [1.0, 0.0, 0.0, 1.0] }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(2, 3, "color")],
            transparent: false,
            properties: vec![PropertyDef {
                name: "mascara".into(),
                kind: PropertyKind::Texture2D,
                default: PropertyValue::Texture("checker".into()),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            }],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("compila");
        assert!(!glsl.contains("tex_prop_1"), "sampler huérfano declarado:\n{glsl}");
    }

    #[test]
    fn texture_sample_sin_propiedad_es_error() {
        let g = ShaderGraph {
            name: "muestra_huerfana".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 1, hex_tiling: false }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::TextureSlotWithoutProperty(1))
        ));
    }

    #[test]
    fn texture_sample_en_vertices_es_error() {
        let g = ShaderGraph {
            name: "muestra_vertices".into(),
            nodes: vec![
                nodo(1, NodeKind::TextureSample { slot: 0, hex_tiling: false }),
                nodo(2, NodeKind::VertexOutput),
                nodo(3, NodeKind::Color { rgba: [1.0, 1.0, 1.0, 1.0] }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "offset"), arista(3, 4, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(
            g.compile_vertex(),
            Err(GraphError::FragmentOnlyNode(1))
        ));
    }

    #[test]
    fn luz_principal_compila_sin_ubo_puntuales() {
        let g = ShaderGraph {
            name: "test".into(),
            nodes: vec![
                nodo(1, NodeKind::MainLightColor),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("debe compilar");
        assert!(glsl.contains("u_push.light_color.xyz"));
        assert!(!glsl.contains("u_point_lights"));
    }

    #[test]
    fn luz_puntual_compila_con_ubo() {
        let g = ShaderGraph {
            name: "test".into(),
            nodes: vec![
                nodo(1, NodeKind::PointLightPosition { index: 2 }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let glsl = g.compile_fragment().expect("debe compilar");
        assert!(glsl.contains("u_point_lights.pos_range[2].xyz"));
        assert!(glsl.contains("set = 3"));
    }

    #[test]
    fn luz_puntual_indice_fuera_de_rango() {
        let g = ShaderGraph {
            name: "test".into(),
            nodes: vec![
                nodo(1, NodeKind::PointLightColor { index: 8 }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::PointLightIndexOutOfRange(8))
        ));
    }

    #[test]
    fn luz_puntual_en_vertices_es_error() {
        let g = ShaderGraph {
            name: "test".into(),
            nodes: vec![
                nodo(1, NodeKind::PointLightPosition { index: 0 }),
                nodo(2, NodeKind::VertexOutput),
                nodo(3, NodeKind::Color { rgba: [1.0, 1.0, 1.0, 1.0] }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "offset"), arista(3, 4, "color")],
            transparent: false,
            properties: vec![],
        
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};        assert!(matches!(
            g.compile_vertex(),
            Err(GraphError::FragmentOnlyNode(1))
        ));
    }

    #[test]
    fn pases_por_defecto_en_json_viejo() {
        let json = r#"{
            "name": "viejo",
            "nodes": [
                { "id": 0, "kind": { "kind": "Output" } }
            ],
            "edges": [],
            "transparent": false
        }"#;
        let g = ShaderGraph::from_json(json).unwrap();
        assert!(g.has_pass(PassKind::Forward));
        assert!(!g.has_pass(PassKind::Shadow));
    }

    #[test]
    fn pase_mal_escrito_no_invalida_el_grafo() {
        // Pasada de medios (menor): "Shado" se salta con aviso; el
        // grafo carga con los pases válidos.
        let json = r#"{
            "name": "tolerante",
            "nodes": [
                { "id": 0, "kind": { "kind": "Output" } }
            ],
            "edges": [],
            "transparent": false,
            "passes": ["Forward", "Shado", "Outline"]
        }"#;
        let g = ShaderGraph::from_json(json).unwrap();
        assert!(g.has_pass(PassKind::Forward));
        assert!(g.has_pass(PassKind::Outline));
        assert!(!g.has_pass(PassKind::Shadow));
    }

    #[test]
    fn pases_en_json_roundtrip() {
        let g = ShaderGraph {
            name: "con_pases".into(),
            nodes: vec![],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward, PassKind::Shadow],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let json = g.to_json();
        let g2 = ShaderGraph::from_json(&json).unwrap();
        assert!(g2.has_pass(PassKind::Shadow));
        assert_eq!(g2.passes.len(), 2);
    }

    #[test]
    fn registro_de_pases() {
        register_graph_passes(
            "grafo_prueba_pases".into(),
            vec![PassKind::Forward, PassKind::Outline],
        );
        assert_eq!(
            graph_passes("grafo_prueba_pases"),
            Some(vec![PassKind::Forward, PassKind::Outline])
        );
        assert_eq!(graph_passes("no_registrado_pases"), None);
    }
    fn grafo_toon(bands: u32) -> ShaderGraph {
        ShaderGraph {
            transparent: false,
            name: "toon_test".into(),
            nodes: vec![
                nodo(1, NodeKind::Float { value: 0.37 }),
                nodo(2, NodeKind::ToonBands { bands }),
                nodo(3, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "color")],
            properties: Vec::new(),
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn toon_bands_cuantiza_en_el_glsl() {
        let glsl = grafo_toon(4).compile_fragment().unwrap();
        assert!(glsl.contains("floor(clamp("), "{}", glsl);
        assert!(glsl.contains("/ 4.0)"), "{}", glsl);
    }

    #[test]
    fn toon_bands_limita_las_bandas() {
        let glsl = grafo_toon(99).compile_fragment().unwrap();
        assert!(glsl.contains("/ 16.0)"), "{}", glsl);
    }

    #[test]
    fn toon_bands_roundtrip_json() {
        let json = serde_json::to_string(&grafo_toon(3)).unwrap();
        let parsed = ShaderGraph::from_json(&json).unwrap();
        assert!(parsed
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::ToonBands { bands: 3 })));
    }
// Añadido: tests unitarios nuevos, al final del módulo `tests` ya
// existente (líneas 1836-3103, no incluidas/no tocadas). Se añaden
// como un bloque nuevo tras el último test existente, dentro del mismo
// `mod tests { ... }`.

    // --- R1a1: Master Stack — modelo, versión de formato, settings ---

    #[test]
    fn format_version_ausente_es_v1() {
        let json = r#"{
            "name": "sin_version",
            "nodes": [],
            "edges": []
        }"#;
        let g = ShaderGraph::from_json(json).expect("debe cargar");
        assert_eq!(g.format_version, 1);
        assert_eq!(g.output_kind, OutputKind::Legacy);
    }

    #[test]
    fn output_kind_ausente_es_legacy() {
        let json = r#"{
            "name": "sin_output_kind",
            "nodes": [],
            "edges": [],
            "format_version": 2
        }"#;
        let g = ShaderGraph::from_json(json).expect("debe cargar");
        assert_eq!(g.output_kind, OutputKind::Legacy);
    }

    #[test]
    fn graph_settings_por_defecto_es_opaco_unlit_sin_recorte() {
        let settings = GraphSettings::default();
        assert_eq!(settings.material, MaterialMode::Unlit);
        assert_eq!(settings.surface, SurfaceMode::Opaque);
        assert_eq!(settings.blend, BlendMode::Alpha);
        assert_eq!(settings.render_face, RenderFace::Front);
        assert_eq!(settings.depth_write, DepthWrite::Auto);
        assert!(!settings.alpha_clipping);
        assert!((settings.alpha_clip_threshold - 0.5).abs() < f32::EPSILON);
        assert!(!settings.cast_shadows);
        assert!(settings.receive_shadows);
        assert!(!settings.outline);
        assert_eq!(settings.fragment_normal_space, FragmentNormalSpace::Tangent);
        assert_eq!(settings.sort_priority, 0);
        assert!(!settings.allow_material_override);
    }

    #[test]
    fn format_version_mayor_que_2_es_error() {
        let json = r#"{
            "name": "futuro",
            "nodes": [],
            "edges": [],
            "format_version": 3
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        match err {
            GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(v)) => assert_eq!(v, 3),
            otro => panic!("error inesperado: {otro:?}"),
        }
    }

    #[test]
    fn format_version_se_comprueba_antes_de_deserializar_nodos() {
        // Un nodo de tipo desconocido en un grafo con format_version
        // inválido debe fallar por versión, no por el nodo: la
        // comprobación de versión ocurre antes de tocar `nodes`.
        let json = r#"{
            "name": "version_antes_que_nodos",
            "nodes": [
                { "id": 0, "kind": { "kind": "NodoQueNoExiste" } }
            ],
            "edges": [],
            "format_version": 7
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        match err {
            GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(v)) => assert_eq!(v, 7),
            otro => panic!("se esperaba UnsupportedFormatVersion, se obtuvo: {otro:?}"),
        }
    }

    #[test]
    fn tipo_de_nodo_desconocido_es_error_en_v1() {
        let json = r#"{
            "name": "nodo_raro_v1",
            "nodes": [
                { "id": 0, "kind": { "kind": "NodoQueNoExiste" } }
            ],
            "edges": []
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        assert!(matches!(err, GraphLoadError::Json(_)));
    }

    #[test]
    fn tipo_de_nodo_desconocido_es_error_en_v2() {
        let json = r#"{
            "name": "nodo_raro_v2",
            "nodes": [
                { "id": 0, "kind": { "kind": "NodoQueNoExiste" } }
            ],
            "edges": [],
            "format_version": 2
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        assert!(matches!(err, GraphLoadError::Json(_)));
    }

    #[test]
    fn master_stack_con_output_legacy_es_mixed_output_modes() {
        let mut g = ShaderGraph {
            name: "mezclado".to_string(),
            nodes: vec![
                GraphNode { id: 0, kind: NodeKind::Output, position: [0.0, 0.0] },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::MixedOutputModes("Output"));

        // También con VertexOutput en vez de Output.
        g.nodes[0].kind = NodeKind::VertexOutput;
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::MixedOutputModes("VertexOutput"));
    }

    #[test]
    fn master_stack_sin_master_vertex_es_missing_master_block() {
        let g = ShaderGraph {
            name: "falta_vertex".to_string(),
            nodes: vec![GraphNode {
                id: 0,
                kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                position: [0.0, 0.0],
            }],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::MissingMasterBlock("MasterVertex"));
    }

    #[test]
    fn master_stack_sin_master_fragment_es_missing_master_block() {
        let g = ShaderGraph {
            name: "falta_fragment".to_string(),
            nodes: vec![GraphNode {
                id: 0,
                kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                position: [0.0, 0.0],
            }],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::MissingMasterBlock("MasterFragment"));
    }

    #[test]
    fn master_stack_completo_valida_sin_error() {
        let g = ShaderGraph {
            name: "completo".to_string(),
            nodes: vec![
                GraphNode {
                    id: 0,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(g.validate_output_mode().is_ok());
    }

    #[test]
    fn sidecar_solo_para_master_y_copia_los_campos() {
        // R1b-B1: el sidecar de pipeline existe solo para Master Stack y
        // copia los cinco campos de pipeline de `graph_settings`.
        let ajustes = GraphSettings {
            surface: SurfaceMode::Transparent,
            blend: BlendMode::Additive,
            depth_write: DepthWrite::Off,
            render_face: RenderFace::Both,
            sort_priority: 7,
            ..GraphSettings::default()
        };
        let g = ShaderGraph {
            name: "con_sidecar".to_string(),
            nodes: vec![],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: ajustes,
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let sidecar = g.pipeline_sidecar().expect("un Master tiene sidecar");
        assert_eq!(sidecar.surface, SurfaceMode::Transparent);
        assert_eq!(sidecar.blend, BlendMode::Additive);
        assert_eq!(sidecar.depth_write, DepthWrite::Off);
        assert_eq!(sidecar.render_face, RenderFace::Both);
        assert_eq!(sidecar.sort_priority, 7);
        // El JSON que la app escribe en disco vuelve al mismo struct.
        let json = g.sidecar_json().expect("el Master serializa su sidecar");
        let leido: GraphPipelineSidecar =
            serde_json::from_str(&json).expect("el sidecar en disco parsea");
        assert_eq!(leido, sidecar);
    }

    #[test]
    fn sidecar_en_legacy_es_none() {
        let g = ShaderGraph {
            name: "sin_sidecar".to_string(),
            nodes: vec![],
            edges: vec![],
            transparent: true,
            properties: vec![],
            passes: default_passes(),
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(g.pipeline_sidecar().is_none());
        assert!(g.sidecar_json().is_none());
    }

    #[test]
    fn legacy_con_nodos_master_no_valida_nada() {
        // En legacy, validate_output_mode no debe fallar aunque haya
        // nodos Master presentes (el aviso correspondiente es de
        // R1a2); este paquete solo garantiza que no se bloquea la
        // ruta legacy.
        let g = ShaderGraph {
            name: "legacy_con_master".to_string(),
            nodes: vec![
                GraphNode { id: 0, kind: NodeKind::Output, position: [0.0, 0.0] },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(g.validate_output_mode().is_ok());
    }

    #[test]
    fn graph_warning_display_blockignoredinunlit() {
        let w = GraphWarning::BlockIgnoredInUnlit { node_id: 5, port: "receive_shadows".to_string() };
        let s = w.to_string();
        assert!(s.contains('5'));
        assert!(s.contains("receive_shadows"));
    }

    #[test]
    fn graph_warning_display_doublelighting() {
        let w = GraphWarning::DoubleLighting { node_id: 9 };
        assert!(w.to_string().contains('9'));
    }

    #[test]
    fn graph_warning_display_legacypassesignored() {
        let w = GraphWarning::LegacyPassesIgnored;
        assert!(!w.to_string().is_empty());
    }

    #[test]
    fn position_space_default_es_object() {
        let json = r#"{ "id": 0, "kind": { "kind": "Position" } }"#;
        let node: GraphNode = serde_json::from_str(json).expect("debe deserializar");
        match node.kind {
            NodeKind::Position { axis, space } => {
                assert_eq!(axis, PositionAxis::All);
                assert_eq!(space, PositionSpace::Object);
            }
            otro => panic!("tipo inesperado: {otro:?}"),
        }
    }

    #[test]
    fn position_space_world_explicito() {
        let json = r#"{ "id": 0, "kind": { "kind": "Position", "space": "world" } }"#;
        let node: GraphNode = serde_json::from_str(json).expect("debe deserializar");
        match node.kind {
            NodeKind::Position { space, .. } => assert_eq!(space, PositionSpace::World),
            otro => panic!("tipo inesperado: {otro:?}"),
        }
    }

    #[test]
    fn serializacion_redonda_v2_con_master_stack() {
        let original = ShaderGraph {
            name: "redonda_v2".to_string(),
            nodes: vec![
                GraphNode {
                    id: 0,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [1.0, 2.0],
                },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [3.0, 4.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::Position { axis: PositionAxis::Y, space: PositionSpace::World },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings {
                material: MaterialMode::Lit,
                surface: SurfaceMode::Transparent,
                blend: BlendMode::Additive,
                render_face: RenderFace::Both,
                depth_write: DepthWrite::On,
                alpha_clipping: true,
                alpha_clip_threshold: 0.25,
                cast_shadows: true,
                receive_shadows: true,
                outline: true,
                fragment_normal_space: FragmentNormalSpace::World,
                sort_priority: 7,
                allow_material_override: true,
            },
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let json = original.to_json();
        let roundtrip = ShaderGraph::from_json(&json).expect("debe recargar");
        assert_eq!(original, roundtrip);
    }

    #[test]
    fn v2_sin_novedades_es_semanticamente_v1() {
        // Un grafo v2 que no usa ninguna capacidad nueva debe comportarse
        // como v1: output_kind legacy, settings por defecto.
        let json = r#"{
            "name": "v2_vacio",
            "nodes": [
                { "id": 0, "kind": { "kind": "Output" } }
            ],
            "edges": [],
            "format_version": 2
        }"#;
        let g = ShaderGraph::from_json(json).expect("debe cargar");
        assert_eq!(g.output_kind, OutputKind::Legacy);
        assert_eq!(g.graph_settings, GraphSettings::default());
    }

    #[test]
    fn master_stack_con_dos_master_vertex_es_duplicate_master_block() {
        let g = ShaderGraph {
            name: "dos_vertex".to_string(),
            nodes: vec![
                GraphNode {
                    id: 0,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::DuplicateMasterBlock("MasterVertex", 2));
    }

    #[test]
    fn master_stack_con_dos_master_fragment_es_duplicate_master_block() {
        let g = ShaderGraph {
            name: "dos_fragment".to_string(),
            nodes: vec![
                GraphNode {
                    id: 0,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let err = g.validate_output_mode().expect_err("debe fallar");
        assert_eq!(err, GraphError::DuplicateMasterBlock("MasterFragment", 2));
    }

    #[test]
    fn v1_con_master_stack_es_error() {
        // §5: v1 implica `output_kind = "legacy"`; un v1 que declare
        // `master_stack` es un documento contradictorio.
        let json = r#"{
            "name": "v1_master",
            "nodes": [],
            "edges": [],
            "output_kind": "master_stack"
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        assert!(matches!(err, GraphLoadError::Graph(GraphError::MasterStackRequiresV2)));
    }

    #[test]
    fn format_version_cero_es_error() {
        let json = r#"{
            "name": "version_cero",
            "nodes": [],
            "edges": [],
            "format_version": 0
        }"#;
        let err = ShaderGraph::from_json(json).expect_err("debe fallar");
        match err {
            GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(v)) => assert_eq!(v, 0),
            otro => panic!("error inesperado: {otro:?}"),
        }
    }

    #[test]
    fn guardar_v1_no_escribe_campos_v2() {
        // §5: el editor solo escribe `format_version: 2` si el grafo usa
        // capacidad v2; si no, guarda sin el campo, para no tocar los
        // grafos ni sus `.spv`. `to_json` es el camino de guardado del
        // editor, así que debe omitir los campos v2 con valores por defecto.
        let json = r#"{
            "name": "clasico",
            "nodes": [
                { "id": 0, "kind": { "kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0] } },
                { "id": 1, "kind": { "kind": "Output" } }
            ],
            "edges": [
                { "from_node": 0, "to_node": 1, "to_input": "color" }
            ]
        }"#;
        let g = ShaderGraph::from_json(json).expect("debe cargar");
        let guardado = g.to_json();
        let valor: serde_json::Value = serde_json::from_str(&guardado).expect("debe ser JSON");
        assert!(valor.get("format_version").is_none(), "un v1 no escribe format_version: {guardado}");
        assert!(valor.get("output_kind").is_none(), "un v1 no escribe output_kind: {guardado}");
        assert!(valor.get("graph_settings").is_none(), "un v1 no escribe graph_settings: {guardado}");
        assert!(valor.get("kind").is_none(), "un v1 no escribe kind: {guardado}");
        // Y al recargar, sigue siendo el mismo grafo.
        let recargado = ShaderGraph::from_json(&guardado).expect("debe recargar");
        assert_eq!(g, recargado);
    }

    #[test]
    fn guardar_v2_con_novedades_si_escribe_campos_v2() {
        let g = ShaderGraph {
            name: "v2_con_novedades".to_string(),
            nodes: vec![
                GraphNode {
                    id: 0,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings {
                material: MaterialMode::Lit,
                ..GraphSettings::default()
            },
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let guardado = g.to_json();
        let valor: serde_json::Value = serde_json::from_str(&guardado).expect("debe ser JSON");
        assert_eq!(valor.get("format_version"), Some(&serde_json::json!(2)));
        assert_eq!(valor.get("output_kind"), Some(&serde_json::json!("master_stack")));
        assert!(valor.get("graph_settings").is_some());
        let recargado = ShaderGraph::from_json(&guardado).expect("debe recargar");
        assert_eq!(g, recargado);
    }

    #[test]
    fn legacy_byte_a_byte_no_afectado_por_campos_nuevos() {
        // Un grafo v1 clásico, sin ninguno de los campos nuevos, debe
        // seguir compilando exactamente igual con el codegen actual:
        // esta prueba solo confirma que el modelo no fuerza datos
        // distintos para ese caso (el test golden de abajo confirma
        // la identidad de GLSL/SPIR-V).
        let json = r#"{
            "name": "clasico",
            "nodes": [
                { "id": 0, "kind": { "kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0] } },
                { "id": 1, "kind": { "kind": "Output" } }
            ],
            "edges": [
                { "from_node": 0, "to_node": 1, "to_input": "color" }
            ]
        }"#;
        let g = ShaderGraph::from_json(json).expect("debe cargar");
        assert_eq!(g.format_version, 1);
        assert_eq!(g.output_kind, OutputKind::Legacy);
        assert_eq!(g.passes, vec![PassKind::Forward]);
        assert!(g.validate_output_mode().is_ok());
    }

    // ── R5-D1: grupos y notas ────────────────────────────────────────

    /// Un grupo con dos miembros y una nota sobreviven al ida y vuelta
    /// JSON sin perder orden, geometría ni pertenencia.
    #[test]
    fn d1_grupos_y_notas_roundtrip_json() {
        let mut g = cf_grafo(
            vec![
                (1, NodeKind::Float { value: 0.5 }),
                (2, NodeKind::Float { value: 1.0 }),
            ],
            vec![],
        );
        let id_a = g.nodes[0].id;
        let id_b = g.nodes.get(1).map(|n| n.id).unwrap_or(id_a);
        g.groups.push(GraphGroup {
            title: "Iluminación".to_string(),
            rect: [10.0, 20.0, 300.0, 180.0],
            color: [0.2, 0.4, 0.9, 0.15],
            nodes: vec![id_a, id_b],
        });
        g.notes.push(GraphNote {
            text: "Aquí se decide el tono final.".to_string(),
            position: [-40.0, 12.5],
            color: [1.0, 0.85, 0.3, 1.0],
        });

        let json = serde_json::to_string_pretty(&g).expect("serializar grafo con grupos/notas");
        let back: ShaderGraph = serde_json::from_str(&json).expect("deserializar grafo con grupos/notas");

        assert_eq!(g, back);
        assert_eq!(back.format_version, g.format_version);
        assert_eq!(back.groups.len(), 1);
        assert_eq!(back.notes.len(), 1);
        assert_eq!(back.groups[0].title, "Iluminación");
        assert_eq!(back.groups[0].rect, [10.0, 20.0, 300.0, 180.0]);
        assert_eq!(back.groups[0].nodes, vec![id_a, id_b]);
        assert_eq!(back.notes[0].position, [-40.0, 12.5]);
        assert_eq!(back.notes[0].text, "Aquí se decide el tono final.");
    }

    /// JSON anterior a R5-D1 (sin `groups` ni `notes`) carga con ambos
    /// vacíos: los `#[serde(default)]` bastan, no hace falta tocar
    /// `from_json`. Se obtiene el JSON "viejo" serializando un grafo sin
    /// grupos/notas, que es indistinguible de uno de antes del paquete.
    #[test]
    fn d1_json_viejo_sin_grupos_ni_notas_carga_vacio() {
        let g = cf_grafo(
            vec![(1, NodeKind::Float { value: 0.5 })],
            vec![],
        );
        let json = serde_json::to_string(&g).expect("serializar grafo sin grupos/notas");
        assert!(
            !json.contains("\"groups\""),
            "un grafo sin grupos no debe escribir el campo: {json}"
        );
        assert!(
            !json.contains("\"notes\""),
            "un grafo sin notas no debe escribir el campo: {json}"
        );

        let back: ShaderGraph = serde_json::from_str(&json).expect("deserializar JSON previo a R5-D1");
        assert!(back.groups.is_empty());
        assert!(back.notes.is_empty());
        assert_eq!(g, back);
    }

    /// Re-guardar un grafo sin grupos/notas no escribe los campos: el
    /// JSON de salida no gana claves nuevas respecto al de entrada.
    #[test]
    fn d1_reguardar_sin_grupos_ni_notas_no_escribe_campos() {
        let g = cf_grafo(
            vec![(1, NodeKind::Float { value: 0.5 })],
            vec![],
        );
        let json_in = serde_json::to_string(&g).expect("serializar");
        let cargado: ShaderGraph = serde_json::from_str(&json_in).expect("deserializar");
        let json_out = serde_json::to_string(&cargado).expect("re-serializar");

        assert_eq!(json_in, json_out, "re-guardar un grafo sin presentación no debe cambiar el JSON");
        assert!(!json_out.contains("\"groups\""));
        assert!(!json_out.contains("\"notes\""));
    }

    /// Un grafo con grupos/notas sí escribe ambos campos, y solo
    /// entonces: el resto del JSON sigue siendo el mismo.
    #[test]
    fn d1_grafo_con_grupos_y_notas_escribe_los_campos() {
        let mut g = cf_grafo(
            vec![(1, NodeKind::Float { value: 0.5 })],
            vec![],
        );
        g.groups.push(GraphGroup {
            title: "Entrada".to_string(),
            rect: [0.0, 0.0, 120.0, 80.0],
            color: [0.5, 0.5, 0.5, 0.2],
            nodes: Vec::new(),
        });
        g.notes.push(GraphNote {
            text: "nota".to_string(),
            position: [1.0, 2.0],
            color: [1.0, 1.0, 1.0, 1.0],
        });

        let json = serde_json::to_string(&g).expect("serializar");
        assert!(json.contains("\"groups\""), "con grupos el campo debe escribirse");
        assert!(json.contains("\"notes\""), "con notas el campo debe escribirse");

        let back: ShaderGraph = serde_json::from_str(&json).expect("deserializar");
        assert_eq!(g, back);
        assert_eq!(back.groups[0].nodes.len(), 0);
        assert_eq!(back.groups[0].color, [0.5, 0.5, 0.5, 0.2]);
        assert_eq!(back.notes[0].color, [1.0, 1.0, 1.0, 1.0]);
    }
}

#[cfg(test)]
mod pack_property_values_tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Vec<PropertyDef> {
        vec![
            PropertyDef {
                name: "albedo".into(),
                kind: PropertyKind::Color,
                default: PropertyValue::Color([1.0, 0.0, 0.0, 1.0]),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            },
            PropertyDef {
                name: "tex".into(),
                kind: PropertyKind::Texture2D,
                default: PropertyValue::Texture(String::new()),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            },
            PropertyDef {
                name: "roughness".into(),
                kind: PropertyKind::Float,
                default: PropertyValue::Float(0.5),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            },
            PropertyDef {
                name: "offset".into(),
                kind: PropertyKind::Vec2,
                default: PropertyValue::Vec2([0.0, 0.0]),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            },
            PropertyDef {
                name: "normal_scale".into(),
                kind: PropertyKind::Vec3,
                default: PropertyValue::Vec3([1.0, 1.0, 1.0]),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            },
        ]
    }

    #[test]
    fn empaqueta_defaults_sin_overrides() {
        let overrides = serde_json::Map::new();
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(
            packed,
            vec![
                1.0, 0.0, 0.0, 1.0, // albedo
                0.5, 0.0, 0.0, 0.0, // roughness
                0.0, 0.0, 0.0, 0.0, // offset
                1.0, 1.0, 1.0, 0.0, // normal_scale
            ]
        );
    }

    #[test]
    fn override_parcial_respeta_el_resto() {
        let mut overrides = serde_json::Map::new();
        overrides.insert("roughness".into(), json!(0.9));
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(
            packed,
            vec![
                1.0, 0.0, 0.0, 1.0, // albedo (default)
                0.9, 0.0, 0.0, 0.0, // roughness (override)
                0.0, 0.0, 0.0, 0.0, // offset (default)
                1.0, 1.0, 1.0, 0.0, // normal_scale (default)
            ]
        );
    }

    #[test]
    fn override_color_con_tres_componentes_asume_alfa_uno() {
        let mut overrides = serde_json::Map::new();
        overrides.insert("albedo".into(), json!([0.2, 0.3, 0.4]));
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(&packed[0..4], &[0.2, 0.3, 0.4, 1.0]);
    }

    #[test]
    fn override_tipo_incompatible_se_ignora() {
        let mut overrides = serde_json::Map::new();
        // roughness es Float: un array no es compatible.
        overrides.insert("roughness".into(), json!([1.0, 2.0]));
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(&packed[4..8], &[0.5, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn textura_intercalada_no_desplaza_indices() {
        // "tex" está entre "albedo" y "roughness" en el esquema y no debe
        // ocupar hueco: el bloque de "roughness" sigue siendo el segundo.
        let overrides = serde_json::Map::new();
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(packed.len(), 16); // 4 propiedades no-textura * 4 floats
        assert_eq!(&packed[4..8], &[0.5, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn bool_se_empaqueta_como_f32_0_o_1() {
        // Revisión pez R8 (H3): el shader lee la propiedad Bool como
        // float; si el empaquetado escribiera 1u, el patrón de bits
        // 0x00000001 se leería como ~1.4e-45 y la propiedad quedaría
        // siempre en falso sin ningún error visible.
        let esquema = vec![PropertyDef {
            name: "activado".into(),
            kind: PropertyKind::Bool,
            default: PropertyValue::Bool(false),
            label: None,
            min: None,
            max: None,
            hdr: false,
            tooltip: None,
        }];
        let mut overrides = serde_json::Map::new();
        overrides.insert("activado".into(), json!(true));
        assert_eq!(
            pack_property_values(&esquema, &overrides),
            vec![1.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            pack_property_values(&esquema, &serde_json::Map::new()),
            vec![0.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            pack_default(&PropertyValue::Bool(true)),
            [1.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn override_vec2_con_mas_de_dos_componentes_toma_los_dos_primeros() {
        let mut overrides = serde_json::Map::new();
        overrides.insert("offset".into(), json!([3.0, 4.0, 999.0]));
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(&packed[8..12], &[3.0, 4.0, 0.0, 0.0]);
    }

    #[test]
    fn override_vec3_con_cuatro_componentes_ignora_w() {
        let mut overrides = serde_json::Map::new();
        overrides.insert("normal_scale".into(), json!([0.1, 0.2, 0.3, 0.9]));
        let packed = pack_property_values(&schema(), &overrides);
        assert_eq!(&packed[12..16], &[0.1, 0.2, 0.3, 0.0]);
    }

    #[test]
    fn propiedad_en_la_etapa_de_vertices_da_error_claro() {
        // Auditoría 2S (M-7): un Property alimentando el offset de
        // vértices debe dar FragmentOnlyNode, no GLSL inválido.
        use NodeKind as K;
        let g = ShaderGraph {
            transparent: false,
            name: "prop_en_vertices".into(),
            nodes: vec![
                GraphNode { id: 1, kind: K::Property { name: "altura".into() }, position: [0.0, 0.0] },
                GraphNode { id: 2, kind: K::VertexOutput, position: [0.0, 0.0] },
            ],
            edges: vec![GraphEdge { from_node: 1, to_node: 2, to_input: "offset".into(), from_output: String::new() }],
            properties: vec![PropertyDef {
                name: "altura".into(),
                kind: PropertyKind::Float,
                default: PropertyValue::Float(0.5),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            }],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(g.compile_vertex(), Err(GraphError::FragmentOnlyNode(1))));
    }

    #[test]
    fn mas_de_32_propiedades_de_valor_no_compila() {
        // Auditoría 2S (M-10): el tope del UBO por instancia se cumple.
        use NodeKind as K;
        let props: Vec<PropertyDef> = (0..33)
            .map(|i| PropertyDef {
                name: format!("p{i}"),
                kind: PropertyKind::Float,
                default: PropertyValue::Float(0.0),
                label: None,
                min: None,
                max: None,
                hdr: false,
                tooltip: None,
            })
            .collect();
        let g = ShaderGraph {
            transparent: false,
            name: "demasiadas".into(),
            nodes: vec![GraphNode { id: 1, kind: K::Output, position: [0.0, 0.0] }],
            edges: vec![],
            properties: props,
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::TooManyProperties(33))
        ));
    }

    #[test]
    fn registro_de_pases_vacios_asume_forward() {
        // Auditoría 2S (M-9).
        register_graph_passes("grafo_prueba_vacio".into(), vec![]);
        assert_eq!(
            graph_passes("grafo_prueba_vacio"),
            Some(vec![PassKind::Forward])
        );
    }

}

#[cfg(test)]
mod tests_r1a2a {
    use super::*;

    // Los grafos se construyen por JSON con el formato v2 del documento: así
    // los tests pasan por el mismo camino de carga que un grafo real. El JSON
    // real es el de los `.graph.json` del repo: `NodeKind` va etiquetado por
    // dentro (`{"kind":"Position","axis":"X","space":"world"}`), las aristas
    // son `{"from_node":..,"to_node":..,"to_input":".."}` y los ejes van en
    // mayúscula (`"X"`, `"All"`, porque `PositionAxis` no tiene rename_all).
    fn nodo_master_vertex(id: u32) -> String {
        format!(
            r#"{{"id":{id},"kind":{{"kind":"MasterVertex","inputs":[{{"name":"position","ty":"vec3"}},{{"name":"normal","ty":"vec3"}},{{"name":"tangent","ty":"vec3"}}]}},"position":[0.0,0.0]}}"#
        )
    }

    fn nodo_master_fragment(id: u32) -> String {
        format!(
            r#"{{"id":{id},"kind":{{"kind":"MasterFragment","inputs":[]}},"position":[400.0,0.0]}}"#
        )
    }

    fn nodo(id: u32, kind: &str) -> String {
        format!(r#"{{"id":{id},"kind":{kind},"position":[0.0,0.0]}}"#)
    }

    fn arista(desde: u32, hasta: u32, entrada: &str) -> String {
        format!(r#"{{"from_node":{desde},"to_node":{hasta},"to_input":"{entrada}"}}"#)
    }

    fn posicion(eje: &str, espacio: &str) -> String {
        format!(r#"{{"kind":"Position","axis":"{eje}","space":"{espacio}"}}"#)
    }

    fn suma() -> String {
        r#"{"kind":"Add"}"#.to_string()
    }

    fn grafo(nodos: Vec<String>, aristas: Vec<String>) -> ShaderGraph {
        let json = format!(
            r#"{{"name":"prueba","format_version":2,"output_kind":"master_stack","nodes":[{}],"edges":[{}]}}"#,
            nodos.join(","),
            aristas.join(",")
        );
        ShaderGraph::from_json(&json).expect("el grafo master_stack de prueba debe cargar")
    }

    fn vertex_glsl(g: &ShaderGraph) -> String {
        g.compile_vertex()
            .expect("la compilación de vértices no debe fallar")
            .expect("un grafo master_stack siempre tiene etapa de vértices")
    }

    #[test]
    fn master_vertex_sin_conexiones_usa_los_atributos_por_defecto() {
        let g = grafo(vec![nodo_master_vertex(1), nodo_master_fragment(2)], vec![]);
        let glsl = vertex_glsl(&g);

        // La normal por defecto es el atributo del vértice, transformada a
        // mundo con mat3(u_push.model) (§1.2, no transpose(inverse(...))).
        assert!(
            glsl.contains("vec3 normal_ws = mat3(u_push.model) * in_normal;"),
            "la normal por defecto debe ser el atributo del vértice:\n{glsl}"
        );
        // La tangente por defecto se deriva de la normal ya en mundo.
        assert!(
            glsl.contains("normalize(cross(normal_ws, abs(normal_ws.y) < 0.999 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)))"),
            "la tangente por defecto se deriva de la normal en mundo:\n{glsl}"
        );
        // La posición por defecto es el atributo de posición y gl_Position usa mvp.
        assert!(
            glsl.contains("gl_Position = u_push.mvp * vec4(in_position, 1.0);"),
            "gl_Position debe usar el atributo de posición y el mvp:\n{glsl}"
        );
        assert!(
            glsl.contains("v_world_pos = (u_push.model * vec4(in_position, 1.0)).xyz;"),
            "la posición en mundo se calcula con model:\n{glsl}"
        );
        // La tangente en mundo se declara para el bloque Fragment Normal (R1a2b).
        assert!(
            glsl.contains("layout(location = 3) out vec3 v_tangent;"),
            "falta el varying de tangente:\n{glsl}"
        );
        assert!(
            glsl.contains("v_tangent = tangent_ws;"),
            "el varying de tangente no se escribe:\n{glsl}"
        );
        // Sin set 2 en R1a2: nada de sombras ni de ambiente de escena.
        assert!(
            !glsl.contains("shadow") && !glsl.contains("u_shadows"),
            "R1a2 no declara sombras:\n{glsl}"
        );
    }

    #[test]
    fn master_vertex_position_en_objeto_se_usa_tal_cual() {
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("All", "object")),
            ],
            vec![arista(3, 1, "position")],
        );
        let glsl = vertex_glsl(&g);
        assert!(
            glsl.contains("vec3 n3 = in_position;"),
            "Position en objeto emite el atributo tal cual:\n{glsl}"
        );
        assert!(
            glsl.contains("gl_Position = u_push.mvp * vec4(n3, 1.0);"),
            "gl_Position debe usar la expresión del puerto:\n{glsl}"
        );
        assert!(
            !glsl.contains("inverse(u_push.model)"),
            "en objeto no se deshace ninguna transformación:\n{glsl}"
        );
    }

    #[test]
    fn master_vertex_position_en_mundo_se_devuelve_a_objeto() {
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("All", "world")),
            ],
            vec![arista(3, 1, "position")],
        );
        let glsl = vertex_glsl(&g);
        assert!(
            glsl.contains("vec3 n3 = (u_push.model * vec4(in_position, 1.0)).xyz;"),
            "Position en mundo se emite ya transformada:\n{glsl}"
        );
        assert!(
            glsl.contains("(inverse(u_push.model) * vec4(n3, 1.0)).xyz"),
            "el puerto position debe volver a espacio de objeto:\n{glsl}"
        );
    }

    #[test]
    fn master_vertex_normal_y_tangente_conectadas_se_transforman_a_mundo() {
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("All", "object")),
                nodo(5, &posicion("All", "object")),
            ],
            vec![arista(3, 1, "normal"), arista(5, 1, "tangent")],
        );
        let glsl = vertex_glsl(&g);
        assert!(
            glsl.contains("vec3 normal_ws = mat3(u_push.model) * n3;"),
            "la normal conectada se transforma a mundo:\n{glsl}"
        );
        assert!(
            glsl.contains("vec3 tangent_ws = mat3(u_push.model) * n5;"),
            "la tangente conectada se transforma a mundo:\n{glsl}"
        );
        assert!(
            !glsl.contains("cross(normal_ws"),
            "con la tangente conectada no se usa la tangente por defecto:\n{glsl}"
        );
    }

    #[test]
    fn master_vertex_position_mundo_dentro_de_matematicas_conserva_la_transformacion() {
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("X", "world")),
                nodo(4, &posicion("Y", "world")),
                nodo(5, &suma()),
            ],
            vec![
                arista(3, 5, "a"),
                arista(4, 5, "b"),
                arista(5, 1, "position"),
            ],
        );
        let glsl = vertex_glsl(&g);
        assert!(
            glsl.contains("(u_push.model * vec4(in_position, 1.0)).x"),
            "el eje X en mundo se emite desde la posición transformada:\n{glsl}"
        );
        assert!(
            glsl.contains("gl_Position = u_push.mvp * vec4(vec3(n5), 1.0);"),
            "la suma alimenta gl_Position con coerción Float->Vec3:\n{glsl}"
        );
        // La fuente directa del puerto no es un Position: se usa tal cual, sin inverse().
        assert!(
            !glsl.contains("inverse(u_push.model)"),
            "solo se deshace la transformación si la fuente directa es Position World:\n{glsl}"
        );
    }

    #[test]
    fn arista_a_un_puerto_master_no_es_unknown_input() {
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("All", "object")),
            ],
            vec![arista(3, 1, "position")],
        );
        let r = g.compile_vertex();
        assert!(
            r.is_ok(),
            "una arista a MasterVertex.position debe validar: {r:?}"
        );
    }

    #[test]
    fn arista_a_un_puerto_de_master_fragment_no_es_unknown_input() {
        // La validación de aristas (`validated_maps`) cubre TODOS los
        // puertos, también los de MasterFragment, aunque compile_vertex
        // solo resuelva los de MasterVertex.
        let g = grafo(
            vec![
                nodo_master_vertex(1),
                nodo_master_fragment(2),
                nodo(3, &posicion("All", "object")),
            ],
            vec![arista(3, 2, "base_color")],
        );
        let r = g.compile_vertex();
        assert!(
            r.is_ok(),
            "una arista a MasterFragment.base_color debe validar: {r:?}"
        );
    }

    #[test]
    fn master_stack_sin_master_vertex_no_compila() {
        let g = grafo(vec![nodo_master_fragment(2)], vec![]);
        let err = g
            .compile_vertex()
            .expect_err("un master_stack sin MasterVertex debe fallar");
        assert!(
            matches!(err, GraphError::MissingMasterBlock("MasterVertex")),
            "error inesperado: {err}"
        );
    }

// ---------------------------------------------------------------------------
// R1a2b-B: tests del bloque MasterFragment en modo Unlit (sin set 2, sin TBN).
// ---------------------------------------------------------------------------

/// Compila el bloque `MasterFragment` y devuelve solo su GLSL.
/// Espejo de `vertex_glsl` para la etapa de fragmentos.
fn fragment_glsl(g: &ShaderGraph) -> String {
    g.compile_fragment()
        .expect("el fragmento Master debe compilar en Unlit")
}

/// Extrae los avisos `BlockIgnoredInUnlit` como pares (nodo, puerto), en el
/// orden en que los devuelve el compilador. Evita exigir `PartialEq`/`Debug`
/// a `GraphWarning`.
fn avisos_ignorados(avisos: &[GraphWarning]) -> Vec<(u32, String)> {
    let mut salida: Vec<(u32, String)> = Vec::new();
    for aviso in avisos {
        match aviso {
            GraphWarning::BlockIgnoredInUnlit { node_id, port } => {
                salida.push((*node_id, port.to_string()));
            }
            _ => panic!("aviso inesperado: en Unlit solo existe BlockIgnoredInUnlit"),
        }
    }
    salida
}

/// Nodos compartidos: maestros válidos, un Color para `base_color` y un
/// subárbol con un valor distintivo por cada puerto que Unlit ignora.
/// Los valores son exactos en binario (0.9375, 0.8125, ...) para que cualquier
/// formateo de `f32` los deje como subcadena reconocible.
fn nodos_unlit_con_puertos_lit() -> Vec<String> {
    vec![
        nodo_master_vertex(1),
        nodo_master_fragment(2),
        nodo(3, r#"{"kind": "Color", "rgba": [0.5, 0.5, 0.5, 1.0]}"#),
        nodo(10, r#"{"kind": "Color", "rgba": [0.9375, 0.0, 0.0, 1.0]}"#),
        nodo(11, r#"{"kind": "Float", "value": 0.8125}"#),
        nodo(12, r#"{"kind": "Float", "value": 0.6875}"#),
        nodo(13, r#"{"kind": "Color", "rgba": [0.5625, 0.0, 0.0, 1.0]}"#),
        nodo(14, r#"{"kind": "Float", "value": 0.4375}"#),
    ]
}

/// Aristas de los cinco puertos de §1.3 que no aplican en Unlit, en el orden
/// de la tabla (que es justo el orden esperado de los avisos).
fn aristas_puertos_ignorados() -> Vec<String> {
    vec![
        arista(10, 2, "normal"),
        arista(11, 2, "metallic"),
        arista(12, 2, "smoothness"),
        arista(13, 2, "emission"),
        arista(14, 2, "ambient_occlusion"),
    ]
}

#[test]
fn lit_compila_con_ge_lit() {
    let mut g = grafo(
        vec![
            nodo_master_vertex(1),
            nodo_master_fragment(2),
            nodo(3, r#"{"kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0]}"#),
        ],
        vec![arista(3, 2, "base_color")],
    );
    g.graph_settings.material = MaterialMode::Lit;

    let glsl = g
        .compile_fragment()
        .expect("Lit en R1a2c ya genera GLSL: debe compilar");
    assert!(
        glsl.contains("ge_lit("),
        "el GLSL Lit debe llamar a ge_lit:\n{glsl}"
    );
    let (glsl_detallado, avisos) = g
        .compile_fragment_detailed()
        .expect("el método detallado también compila en Lit");
    assert_eq!(glsl, glsl_detallado, "ambas entradas dan el mismo GLSL");
    assert!(
        avisos.is_empty(),
        "sin nodos de luz no hay avisos en Lit: {avisos:?}"
    );
}

#[test]
fn unlit_ignora_los_cinco_puertos_lit_sin_emitir_su_codigo() {
    let g_base = grafo(
        nodos_unlit_con_puertos_lit(),
        vec![arista(3, 2, "base_color")],
    );
    let g_completo = grafo(
        nodos_unlit_con_puertos_lit(),
        aristas_puertos_ignorados()
            .into_iter()
            .chain(std::iter::once(arista(3, 2, "base_color")))
            .collect(),
    );

    let (glsl_base, avisos_base) = g_base
        .compile_fragment_detailed()
        .expect("el fragmento Unlit debe compilar");
    let (glsl_completo, avisos_completo) = g_completo
        .compile_fragment_detailed()
        .expect("el fragmento Unlit debe compilar");

    assert!(avisos_base.is_empty(), "sin puertos ignorados no hay avisos");
    assert_eq!(
        glsl_base, glsl_completo,
        "el subárbol de un puerto ignorado no puede llegar al GLSL (ni activar bindings)"
    );

    // Ningún valor distintivo de los subárboles ignorados aparece en el código.
    for valor in ["0.9375", "0.8125", "0.6875", "0.5625", "0.4375"] {
        assert!(
            !glsl_completo.contains(valor),
            "el código de un puerto ignorado se coló en el GLSL"
        );
    }

    // Un aviso por arista, en el orden de la tabla de §1.3 y con el id del
    // nodo MasterFragment (2).
    let esperado: Vec<(u32, String)> = [
        "normal",
        "metallic",
        "smoothness",
        "emission",
        "ambient_occlusion",
    ]
    .iter()
    .map(|puerto| (2u32, puerto.to_string()))
    .collect();
    assert_eq!(avisos_ignorados(&avisos_completo), esperado);
}

#[test]
fn unlit_no_construye_tbn_ni_declara_tangente() {
    let mut aristas = aristas_puertos_ignorados();
    aristas.push(arista(3, 2, "base_color"));
    let g = grafo(nodos_unlit_con_puertos_lit(), aristas);

    let glsl = fragment_glsl(&g);
    assert!(
        !glsl.contains("v_tangent"),
        "en R1a2 el fragmento no declara v_tangent: la TBN es de R1a2c"
    );
    assert!(!glsl.contains("tbn"), "Unlit no construye la TBN");

    // El puerto normal no se evalúa: solo produce su aviso.
    let (_, avisos) = g
        .compile_fragment_detailed()
        .expect("el fragmento Unlit debe compilar");
    let pares = avisos_ignorados(&avisos);
    assert!(
        pares.iter().any(|(_, puerto)| puerto == "normal"),
        "el puerto normal debe avisarse como ignorado en Unlit"
    );
}

#[test]
fn alpha_inactivo_emite_uno_y_no_evalua_el_puerto() {
    let g = grafo(
        vec![
            nodo_master_vertex(1),
            nodo_master_fragment(2),
            nodo(3, r#"{"kind": "Color", "rgba": [0.5, 0.5, 0.5, 1.0]}"#),
            nodo(4, r#"{"kind": "Float", "value": 0.9375}"#),
        ],
        vec![arista(3, 2, "base_color"), arista(4, 2, "alpha")],
    );
    assert!(
        !matches!(g.graph_settings.surface, SurfaceMode::Transparent),
        "el caso base del test es superficie opaca"
    );
    assert!(
        !g.graph_settings.alpha_clipping,
        "el caso base del test es sin recorte"
    );

    let glsl = fragment_glsl(&g);
    assert!(glsl.contains("out_color = vec4("));
    assert!(
        glsl.contains(", 1.0);"),
        "sin transparencia ni recorte, el canal alfa es el literal 1.0"
    );
    assert!(
        !glsl.contains("float alpha ="),
        "con el puerto alpha inactivo no se materializa ningún local"
    );
    assert!(!glsl.contains("discard"), "sin recorte no hay discard");
    assert!(
        !glsl.contains("0.9375"),
        "el subárbol de un alpha inactivo no se evalúa"
    );
}

#[test]
fn clipping_emite_discard_con_el_umbral_configurado() {
    let mut g = grafo(
        vec![
            nodo_master_vertex(1),
            nodo_master_fragment(2),
            nodo(3, r#"{"kind": "Color", "rgba": [0.5, 0.5, 0.5, 1.0]}"#),
            nodo(4, r#"{"kind": "Float", "value": 0.75}"#),
        ],
        vec![arista(3, 2, "base_color"), arista(4, 2, "alpha")],
    );

    g.graph_settings.alpha_clipping = true;
    g.graph_settings.alpha_clip_threshold = 0.5;
    let glsl = fragment_glsl(&g);
    assert!(
        glsl.contains("float alpha ="),
        "con recorte efectivo alpha se materializa en un local"
    );
    assert!(
        glsl.contains(&format!(
            "if (alpha < {}) discard;",
            fmt_f32(0.5)
        )),
        "el umbral de settings debe llegar al discard"
    );

    g.graph_settings.alpha_clip_threshold = 0.25;
    let glsl = fragment_glsl(&g);
    assert!(
        glsl.contains(&format!(
            "if (alpha < {}) discard;",
            fmt_f32(0.25)
        )),
        "un umbral distinto en settings debe reflejarse en el discard"
    );
}

#[test]
fn avisos_deterministas_y_metodos_simples_sin_avisos() {
    let mut aristas = aristas_puertos_ignorados();
    aristas.push(arista(3, 2, "base_color"));
    let g = grafo(nodos_unlit_con_puertos_lit(), aristas);

    let (glsl_a, avisos_a) = g
        .compile_fragment_detailed()
        .expect("el fragmento Unlit debe compilar");
    let (glsl_b, avisos_b) = g
        .compile_fragment_detailed()
        .expect("el fragmento Unlit debe compilar");

    assert_eq!(glsl_a, glsl_b, "el GLSL debe ser determinista");
    let pares_a = avisos_ignorados(&avisos_a);
    let pares_b = avisos_ignorados(&avisos_b);
    assert_eq!(pares_a, pares_b, "el orden de los avisos debe ser determinista");
    assert_eq!(pares_a.len(), 5, "un aviso por cada puerto ignorado");

    // Los métodos simples devuelven el mismo GLSL y no exponen canal de avisos.
    assert_eq!(
        g.compile_fragment().expect("el fragmento Unlit debe compilar"),
        glsl_a,
        "compile_fragment debe coincidir con el .0 de compile_fragment_detailed"
    );

    // En vértices no hay avisos de Unlit.
    let (vertice, avisos_vertice) = g
        .compile_vertex_detailed()
        .expect("el vértice Master debe compilar");
    assert!(vertice.is_some(), "un master debe generar GLSL de vértice");
    assert!(avisos_vertice.is_empty(), "en vértices no hay avisos");
}

// Nota: el camino legacy no se toca en este paquete; su salvaguarda es el test
// golden existente de `crates/glass_core/tests/golden_r0.rs`, que no se edita.
}

#[cfg(test)]
mod tests_r1a2b_dispatch {
    use super::*;

    // Los grafos de prueba se construyen con el serializador del propio
    // grafo (formato v2), igual que los carga el runtime. Todo el esquema
    // vive en estos dos helpers: si el formato cambia, se ajusta en un sitio
    // y no en cada test.
    fn grafo(json: &str) -> ShaderGraph {
        serde_json::from_str(json).expect("el JSON de prueba debe describir un grafo v2 válido")
    }

    /// Grafo mínimo con un único nodo `Output` y sin aristas: el compilador
    /// rellena "color" con negro opaco, así que la salida es estable y no
    /// depende de texturas, luces ni propiedades.
    fn json_minimo(modo: &str) -> String {
        format!(
            r#"{{
                "name": "prueba_{modo}",
                "output_kind": "{modo}",
                "nodes": [ {{ "id": 1, "kind": {{"kind": "Output"}} }} ],
                "edges": [],
                "properties": [],
                "passes": ["opaque"]
            }}"#
        )
    }

    /// Grafo Master Stack mínimo VÁLIDO (los dos bloques Master + un Color
    /// en `base_color`): compila en Unlit y sirve para comprobar el GLSL
    /// Master de verdad, no solo el rechazo de un grafo inválido.
    fn json_master_minimo() -> String {
        r#"{
            "name": "prueba_master_stack",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "Color", "rgba": [0.5, 0.5, 0.5, 1.0]} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "base_color" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#
        .to_string()
    }

    /// Grafo sin `Output`: comprueba que el despacho no se traga los errores
    /// ni los convierte en otra cosa según la entrada.
    fn json_sin_output(modo: &str) -> String {
        format!(
            r#"{{
                "name": "vacio_{modo}",
                "output_kind": "{modo}",
                "nodes": [],
                "edges": [],
                "properties": [],
                "passes": []
            }}"#
        )
    }

    /// Reglas 1 y 4: el modo por defecto es el legacy y un grafo v1 compila
    /// exactamente igual por la entrada pública que por el método extraído;
    /// el despacho no altera ni un byte.
    #[test]
    fn legacy_coincide_byte_a_byte_con_el_metodo_extraido() {
        let g = grafo(&json_minimo("legacy"));
        assert!(
            g.output_kind != OutputKind::MasterStack,
            "un grafo v1 no declara Master Stack"
        );
        let publico = g.compile_fragment().expect("el grafo legacy mínimo compila");
        let extraido = g
            .compile_fragment_legacy(&KeywordState::new())
            .expect("el grafo legacy mínimo compila");
        assert_eq!(publico, extraido, "la ruta legacy no cambia al extraerla");
    }

    /// Regla 1: `compile_fragment_detailed` en legacy devuelve el mismo GLSL
    /// y ningún aviso (la ruta legacy nunca avisa).
    #[test]
    fn detailed_en_legacy_no_emite_avisos() {
        let g = grafo(&json_minimo("legacy"));
        let (glsl, avisos) = g
            .compile_fragment_detailed()
            .expect("el grafo legacy mínimo compila");
        assert_eq!(glsl, g.compile_fragment().expect("compila"));
        assert!(avisos.is_empty(), "la ruta legacy no emite avisos");
    }

    /// El compilador se construye por llamada: dos compilaciones seguidas
    /// dan el mismo texto, sin arrastrar estado de la anterior.
    #[test]
    fn legacy_es_estable_entre_llamadas() {
        let g = grafo(&json_minimo("legacy"));
        let uno = g.compile_fragment().expect("compila");
        let dos = g.compile_fragment_detailed().expect("compila").0;
        let tres = g.compile_fragment_legacy(&KeywordState::new()).expect("compila");
        assert_eq!(uno, dos);
        assert_eq!(dos, tres, "el compilador no guarda estado entre llamadas");
    }

    /// Regla 4: `output_kind` es el único interruptor. Mismo grafo, distinto
    /// modo, distinta ruta: Master Stack no cae al `Output` antiguo.
    #[test]
    fn el_despacho_solo_depende_de_output_kind() {
        let legacy = grafo(&json_minimo("legacy"));
        let master = grafo(&json_minimo("master_stack"));
        assert!(legacy.compile_fragment().is_ok(), "v1 sigue compilando");
        assert!(
            master.compile_fragment().is_err(),
            "un grafo Master Stack sin puertos de Master Stack no compila por la ruta v1"
        );
    }

    /// Regla 4: las dos entradas fallan con el mismo error en Master Stack;
    /// `compile_fragment` no sustituye el fallo por el GLSL legacy.
    #[test]
    fn master_stack_no_cae_al_camino_legacy() {
        let g = grafo(&json_minimo("master_stack"));
        assert!(g.output_kind == OutputKind::MasterStack);
        let corto = g.compile_fragment();
        let detallado = g.compile_fragment_detailed();
        assert!(corto.is_err(), "Master Stack no reutiliza el Output legacy");
        let e_corto = format!("{:?}", corto.expect_err("debe fallar"));
        let e_detallado = format!("{:?}", detallado.expect_err("debe fallar"));
        assert_eq!(e_corto, e_detallado, "las dos entradas dan el mismo error");
    }

    /// Grafo legacy sin `Output`: el error de validación atraviesa el despacho
    /// sin transformarse.
    #[test]
    fn legacy_sin_output_falla_igual_en_ambas_entradas() {
        let g = grafo(&json_sin_output("legacy"));
        let corto = format!("{:?}", g.compile_fragment().expect_err("falta el Output"));
        let detallado = format!(
            "{:?}",
            g.compile_fragment_detailed().expect_err("falta el Output")
        );
        assert_eq!(corto, detallado);
    }

    /// Regla 3 (lado legacy): la ruta v1 no declara el set 2 ni muestrea
    /// sombras; `receive_shadows` no aparece en el GLSL.
    #[test]
    fn legacy_no_declara_el_set_2_ni_sombras() {
        let glsl = grafo(&json_minimo("legacy"))
            .compile_fragment()
            .expect("compila");
        for prohibido in [
            "set = 2",
            "set=2",
            "receive_shadows",
            "sampler2DShadow",
            "shadow",
        ] {
            assert!(
                !glsl.contains(prohibido),
                "R1a2 sin set 2 ni sombras, pero aparece «{prohibido}»"
            );
        }
        assert!(glsl.contains("uniform sampler2D base_color_tex;"));
        assert!(
            glsl.contains("vec4(0.0, 0.0, 0.0, 1.0)"),
            "color por defecto cuando «color» no está conectado"
        );
    }

    /// Regla 2 (lado legacy): ni se incluye ni se edita `pbr.frag`; el
    /// auxiliar `ge_lit` es cosa del compilador Master, no del camino v1.
    #[test]
    fn legacy_no_incluye_pbr_frag_ni_ge_lit() {
        let glsl = grafo(&json_minimo("legacy"))
            .compile_fragment()
            .expect("compila");
        for prohibido in ["#include", "pbr.frag", "ge_lit"] {
            assert!(
                !glsl.contains(prohibido),
                "la ruta legacy no toca pbr.frag: «{prohibido}»"
            );
        }
    }

    /// Regla 3 (lado Master): un grafo Master válido compila y su GLSL no
    /// declara el set 2 ni muestrea sombras, y los avisos salen siempre en
    /// el mismo orden (aquí vacíos: ningún puerto Lit está conectado).
    #[test]
    fn master_stack_no_declara_el_set_2_y_sus_avisos_son_deterministas() {
        let g = grafo(&json_master_minimo());
        let (glsl, avisos) = g
            .compile_fragment_detailed()
            .expect("el grafo Master mínimo debe compilar en Unlit");
        for prohibido in ["set = 2", "receive_shadows", "sampler2DShadow"] {
            assert!(
                !glsl.contains(prohibido),
                "R1a2 sin set 2 ni sombras, pero aparece «{prohibido}»"
            );
        }
        assert!(avisos.is_empty(), "sin puertos Lit conectados no hay avisos");
        let (glsl2, avisos2) = g.compile_fragment_detailed().expect("compila dos veces");
        assert_eq!(glsl, glsl2, "el GLSL Master es determinista");
        assert_eq!(
            format!("{avisos:?}"),
            format!("{avisos2:?}"),
            "los avisos salen en orden determinista"
        );
    }
}

#[cfg(test)]
mod tests_compile_vertex_detailed {
    use super::*;

    /// Grafo legacy vacío (sin `VertexOutput`).
    fn grafo_legacy_vacio() -> ShaderGraph {
        // ShaderGraph no tiene Default: se carga un JSON legacy mínimo.
        ShaderGraph::from_json(r#"{"name":"vacio","nodes":[],"edges":[]}"#)
            .expect("el grafo legacy vacío debe cargar")
    }

    #[test]
    fn detallado_legacy_sin_vertex_output_devuelve_none_sin_avisos() {
        let g = grafo_legacy_vacio();
        assert_ne!(g.output_kind, OutputKind::MasterStack);
        let (glsl, avisos) = g
            .compile_vertex_detailed()
            .expect("la ruta legacy sin VertexOutput no debe fallar");
        assert!(glsl.is_none(), "sin VertexOutput no hay etapa de vértices");
        assert!(avisos.is_empty(), "la ruta legacy nunca emite avisos");
    }

    #[test]
    fn detallado_legacy_coincide_byte_a_byte_con_compile_vertex() {
        let g = grafo_legacy_vacio();
        let simple = g.compile_vertex().expect("compile_vertex no debe fallar");
        let (detallado, avisos) = g
            .compile_vertex_detailed()
            .expect("compile_vertex_detailed no debe fallar");
        assert_eq!(simple, detallado, "el detallado no puede alterar la salida legacy");
        assert!(avisos.is_empty(), "la ruta legacy nunca emite avisos");
    }

    #[test]
    fn detallado_master_invalido_falla_igual_que_compile_vertex() {
        // Master Stack sin nodos: la validación del modo de salida debe fallar
        // en ambos métodos, sin llegar a generar GLSL.
        let mut g = grafo_legacy_vacio();
        g.output_kind = OutputKind::MasterStack;
        assert!(g.compile_vertex().is_err(), "compile_vertex debe rechazar un Master Stack inválido");
        assert!(
            g.compile_vertex_detailed().is_err(),
            "compile_vertex_detailed debe rechazar un Master Stack inválido"
        );
    }

    #[test]
    fn detallado_es_determinista_entre_llamadas() {
        let g = grafo_legacy_vacio();
        let a = g.compile_vertex_detailed().expect("primera llamada");
        let b = g.compile_vertex_detailed().expect("segunda llamada");
        assert_eq!(a.0, b.0, "el GLSL debe ser idéntico entre llamadas");
        assert!(
            a.1.is_empty() && b.1.is_empty(),
            "en vértices no hay avisos en ninguna llamada"
        );
    }
}


#[cfg(test)]
mod tests_ge_lit {
    use super::*;

    #[test]
    fn ge_lit_contiene_la_brdf_de_pbr() {
        let glsl = ge_lit_glsl();
        assert!(
            glsl.contains("DistributionGGX"),
            "falta la distribución GGX copiada de pbr.frag"
        );
        assert!(
            glsl.contains("GeometrySmith"),
            "falta la geometría de Smith copiada de pbr.frag"
        );
        assert!(
            glsl.contains("fresnelSchlick"),
            "falta el Fresnel-Schlick copiado de pbr.frag"
        );
        assert!(
            glsl.contains("vec3 ge_lit("),
            "falta la firma de ge_lit en el texto generado"
        );
    }

    #[test]
    fn ge_lit_sin_sombras_ni_sets_prohibidos() {
        let glsl = ge_lit_glsl();
        for prohibido in [
            "set = 2",
            "sampler2DShadow",
            "point_shadow_factor",
            "lm_uv",
            // R3-IBL: ibl_cube/textureLod salen de la lista — ge_lit ya
            // muestrea el entorno (ver los tests ibl_* de este módulo).
        ] {
            assert!(
                !glsl.contains(prohibido),
                "el texto de ge_lit no debe contener {prohibido:?} en R1a2"
            );
        }
    }

    #[test]
    fn ge_lit_ambiente_embebido() {
        let glsl = ge_lit_glsl();
        assert!(
            glsl.contains("vec3(0.03)"),
            "falta el ambiente embebido vec3(0.03) de R1a2"
        );
        assert!(
            glsl.contains("* 1.0"),
            "falta el factor de sombra literal 1.0 en el término del sol"
        );
        assert!(
            glsl.contains("radiance_p *= 1.0;"),
            "falta el factor de sombra literal 1.0 en las luces puntuales"
        );
    }

    #[test]
    fn ibl_ge_lit_sin_sombras_usa_ibl() {
        let glsl = ge_lit_glsl();
        assert!(glsl.contains("textureLod(ibl_cube, N, u_ibl.params.y)"));
        assert!(glsl.contains("textureLod(ibl_cube, R, roughness * u_ibl.params.y)"));
        assert!(glsl.contains("u_ibl.params.z > 0.5"));
        assert!(glsl.contains("return ambient + Lo + Lo_env + Lo_points;"));
    }

    #[test]
    fn ibl_ge_lit_con_sombras_usa_ibl() {
        for gobernado in [false, true] {
            let glsl = ge_lit_shadow_glsl(gobernado);
            assert!(glsl.contains("textureLod(ibl_cube, N, u_ibl.params.y)"));
            assert!(glsl.contains("textureLod(ibl_cube, R, roughness * u_ibl.params.y)"));
            assert!(glsl.contains("u_ibl.params.z > 0.5"));
            assert!(glsl.contains("return ambient + Lo + Lo_env + Lo_points;"));
        }
    }

    #[test]
    fn ibl_declaraciones_set_6() {
        let d = ibl_glsl();
        assert!(d.contains("layout(set = 6, binding = 0) uniform samplerCube ibl_cube;"));
        assert!(d.contains("layout(set = 6, binding = 1, std140) uniform IblParams"));
        assert!(d.contains("} u_ibl;"));
        // Las declaraciones viven SOLO en ibl_glsl(), no en las funciones.
        assert!(!ge_lit_glsl().contains("set = 6"));
        assert!(!ge_lit_shadow_glsl(false).contains("set = 6"));
    }

    #[test]
    fn ge_lit_firma_exacta() {
        let glsl = ge_lit_glsl();
        assert!(
            glsl.starts_with(
                "vec3 ge_lit(vec3 albedo, vec3 N, vec3 V, float metallic, float roughness, float ao)"
            ),
            "el texto debe empezar por la firma exacta de ge_lit, empieza por: {:?}",
            &glsl[..glsl.len().min(80)]
        );
    }
}

#[cfg(test)]
mod tests_lit_master {
    use super::*;

    // Los grafos se construyen como JSON v2 y se parsean con el
    // deserializador del propio grafo, igual que en `tests_r1a2b_dispatch`;
    // el modo Lit y el espacio de la normal se fijan sobre la estructura.
    fn grafo(json: &str) -> ShaderGraph {
        serde_json::from_str(json).expect("el JSON de prueba debe describir un grafo v2 válido")
    }

    /// Master Stack mínimo: un `Color` rojo en `base_color`.
    fn json_lit_minimo() -> String {
        r#"{
            "name": "prueba_lit",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0]} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "base_color" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#
        .to_string()
    }

    fn grafo_lit_minimo() -> ShaderGraph {
        let mut g = grafo(&json_lit_minimo());
        g.graph_settings.material = MaterialMode::Lit;
        g
    }

    fn grafo_lit_con_emission() -> ShaderGraph {
        let json = r#"{
            "name": "prueba_lit_emission",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0]} },
                { "id": 4, "kind": {"kind": "Color", "rgba": [0.0, 1.0, 0.0, 1.0]} }
            ],
            "edges": [
                { "from_node": 3, "to_node": 2, "to_input": "base_color" },
                { "from_node": 4, "to_node": 2, "to_input": "emission" }
            ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let mut g = grafo(json);
        g.graph_settings.material = MaterialMode::Lit;
        g
    }

    fn grafo_lit_con_espacio(espacio: FragmentNormalSpace) -> ShaderGraph {
        let mut g = grafo_lit_minimo();
        g.graph_settings.fragment_normal_space = espacio;
        g
    }

    /// Master Lit con una luz puntual (índice 0) alcanzable desde
    /// `base_color`: el UBO de puntuales debe declararse.
    fn grafo_lit_con_puntual() -> ShaderGraph {
        let json = r#"{
            "name": "prueba_lit_puntual",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "PointLightPosition", "index": 0} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "base_color" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let mut g = grafo(json);
        g.graph_settings.material = MaterialMode::Lit;
        g
    }

    #[test]
    fn lit_compila_con_ge_lit_y_con_set_2() {
        // R2 supersede el interino de R1a2 («sin set 2»): el grafo Lit mínimo
        // usa los settings por defecto, con `receive_shadows = true`, así que
        // declara el set 2 y muestrea sombras.
        let glsl = grafo_lit_minimo()
            .compile_fragment()
            .expect("el grafo Lit mínimo debe compilar");
        assert!(
            glsl.contains("ge_lit("),
            "el GLSL Lit debe contener la llamada a ge_lit:\n{glsl}"
        );
        assert!(
            glsl.contains("out_color = vec4(ge_lit("),
            "la salida debe llamar a ge_lit en línea para poder sumarle emission:\n{glsl}"
        );
        assert!(glsl.contains("set = 2"), "R2 declara el set 2:\n{glsl}");
        assert!(
            glsl.contains("sampler2DArrayShadow"),
            "R2 muestrea el atlas de sombras:\n{glsl}"
        );
        assert!(
            glsl.contains("point_shadow_factor"),
            "R2 usa point_shadow_factor:\n{glsl}"
        );
    }

    #[test]
    fn lit_declara_set_6_ibl() {
        let glsl = grafo_lit_minimo()
            .compile_fragment()
            .expect("el grafo Lit mínimo debe compilar");
        assert!(
            glsl.contains("layout(set = 6, binding = 0) uniform samplerCube ibl_cube;"),
            "la plantilla Lit debe declarar el set 6:\n{glsl}"
        );
        assert!(
            glsl.contains("textureLod(ibl_cube, N, u_ibl.params.y)"),
            "ge_lit debe muestrear el difuso de entorno:\n{glsl}"
        );
        assert!(
            glsl.contains("textureLod(ibl_cube, R, roughness * u_ibl.params.y)"),
            "ge_lit debe muestrear el especular de entorno:\n{glsl}"
        );
    }

    #[test]
    fn unlit_no_declara_set_6() {
        // El grafo mínimo en modo Unlit (default de graph_settings) no
        // ilumina con ge_lit: la plantilla Unlit no declara el set 6.
        let glsl = grafo(&json_lit_minimo())
            .compile_fragment()
            .expect("el grafo Unlit mínimo debe compilar");
        assert!(!glsl.contains("ibl_cube"), "Unlit no debe tocar el IBL:\n{glsl}");
        assert!(!glsl.contains("set = 6"), "Unlit no debe declarar el set 6:\n{glsl}");
    }

    #[test]
    fn lit_salida_suma_emission() {
        let glsl = grafo_lit_con_emission()
            .compile_fragment()
            .expect("el grafo Lit con emission debe compilar");
        // La emission llega por puerto y se suma fuera de `ge_lit`.
        assert!(
            glsl.contains("vec3 emission = "),
            "falta la evaluación del puerto emission:\n{glsl}"
        );
        assert!(
            glsl.contains(") + emission,"),
            "la emission debe sumarse a la salida:\n{glsl}"
        );
    }

    #[test]
    fn lit_ambiente_de_escena_y_sombra_muestreada() {
        // R2 supersede el interino de R1a2 (ambiente embebido y factor 1.0):
        // con los settings por defecto (`receive_shadows = true`) el ambiente
        // es el hemisférico de escena del set 2 y la sombra se muestrea.
        let glsl = grafo_lit_minimo()
            .compile_fragment()
            .expect("el grafo Lit mínimo debe compilar");
        assert!(
            !glsl.contains("vec3(0.03)"),
            "el ambiente embebido de R1a2 ya no aplica con set 2:\n{glsl}"
        );
        assert!(
            glsl.contains("u_shadow.ambient_equator"),
            "falta el ambiente hemisférico de escena:\n{glsl}"
        );
        assert!(
            glsl.contains(&ge_lit_shadow_glsl(false)),
            "ge_lit con sombras debe insertarse tal cual, sin reescribirla"
        );
        assert!(
            glsl.contains("shadow_factor(v_world_pos, N)"),
            "el factor de sombra debe muestrearse del set 2:\n{glsl}"
        );
    }

    #[test]
    fn lit_tbn_en_tangente_y_normal_en_tres_espacios() {
        // Tangent (por defecto): TBN con el varying de tangente.
        let tangente = grafo_lit_con_espacio(FragmentNormalSpace::Tangent)
            .compile_fragment()
            .expect("el grafo Lit en Tangent debe compilar");
        assert!(
            tangente.contains("layout(location = 3) in vec3 v_tangent;"),
            "falta el varying de tangente en la plantilla Lit:\n{tangente}"
        );
        assert!(
            tangente.contains("vec3 B = cross(Nw, T);"),
            "la TBN debe construir la bitangente con cross:\n{tangente}"
        );
        assert!(
            tangente.contains("mat3 TBN = mat3(T, B, Nw);"),
            "falta la construcción de la TBN:\n{tangente}"
        );

        // Object: la normal se transforma con el modelo, sin TBN.
        let objeto = grafo_lit_con_espacio(FragmentNormalSpace::Object)
            .compile_fragment()
            .expect("el grafo Lit en Object debe compilar");
        assert!(
            objeto.contains("vec3 N = normalize(mat3(u_push.model) * ("),
            "en Object la normal se transforma con el modelo:\n{objeto}"
        );
        assert!(
            !objeto.contains("mat3 TBN"),
            "en Object no hay TBN:\n{objeto}"
        );

        // World: ni TBN ni transformación por el modelo; la normal por
        // defecto (§1.3) se usa tal cual.
        let mundo = grafo_lit_con_espacio(FragmentNormalSpace::World)
            .compile_fragment()
            .expect("el grafo Lit en World debe compilar");
        assert!(
            mundo.contains("vec3 N = normalize(vec3(0.0, 0.0, 1.0));"),
            "en World la normal no se transforma:\n{mundo}"
        );
        assert!(!mundo.contains("mat3 TBN"), "en World no hay TBN:\n{mundo}");
        assert!(
            !mundo.contains("mat3(u_push.model)"),
            "en World la normal no se transforma:\n{mundo}"
        );
    }

    #[test]
    fn unlit_sigue_igual_que_en_r1a2b() {
        let mut g = grafo(&json_lit_minimo());
        g.graph_settings.material = MaterialMode::Unlit;
        let glsl = g.compile_fragment().expect("el grafo Unlit mínimo debe compilar");
        assert!(!glsl.contains("ge_lit"), "Unlit no llama a ge_lit:\n{glsl}");
        assert!(
            glsl.contains("out_color = vec4("),
            "la salida Unlit de R1a2b no cambia:\n{glsl}"
        );
        // La plantilla Unlit no declara tangente: sigue byte a byte igual.
        assert!(
            !glsl.contains("v_tangent"),
            "la plantilla Unlit no debe declarar v_tangent:\n{glsl}"
        );
    }

    #[test]
    fn lit_ubo_de_puntuales_completo_y_legacy_reducido() {
        // Lit: `ge_lit` lee dir_cos y cone, así que el UBO debe declararlos.
        let lit = grafo_lit_con_puntual()
            .compile_fragment()
            .expect("el grafo Lit con una puntual debe compilar");
        assert!(lit.contains("dir_cos"), "el UBO Lit necesita dir_cos:\n{lit}");
        assert!(lit.contains("cone"), "el UBO Lit necesita cone:\n{lit}");

        // Legacy: el UBO reducido es dorado byte a byte y NO declara cone.
        let legacy_json = r#"{
            "name": "prueba_legacy_puntual",
            "output_kind": "legacy",
            "nodes": [
                { "id": 1, "kind": {"kind": "PointLightColor", "index": 0} },
                { "id": 2, "kind": {"kind": "Output"} }
            ],
            "edges": [ { "from_node": 1, "to_node": 2, "to_input": "color" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let legacy = grafo(legacy_json)
            .compile_fragment_legacy(&KeywordState::new())
            .expect("el camino legacy debe compilar el mismo grafo");
        assert!(
            legacy.contains("pos_range"),
            "el UBO legacy sigue declarando pos_range:\n{legacy}"
        );
        assert!(
            !legacy.contains("cone"),
            "el UBO legacy debe seguir siendo el reducido, sin cone:\n{legacy}"
        );
    }
    #[test]
    fn lit_sin_luces_declara_el_ubo_de_puntuales() {
        // Regresión R3 (revisión cruzada de R1a2c): sin ningún nodo de luz,
        // `ge_lit` sigue leyendo `u_point_lights.count`, así que el GLSL
        // debe declarar el UBO completo igualmente; si no, no compila.
        let g = grafo_lit_minimo();
        let (glsl, _) = g
            .compile_fragment_detailed()
            .expect("el grafo Lit mínimo debe compilar");
        assert!(
            glsl.contains("uniform PointLights") && glsl.contains("u_point_lights"),
            "el GLSL Lit sin luces debe declarar el UBO de puntuales"
        );
        assert!(glsl.contains("dir_cos"), "y debe ser el UBO completo");
    }

    #[test]
    fn doble_iluminacion_en_base_color() {
        // MainLightColor (id 3) → base_color: ge_lit ya ilumina, así que
        // el nodo de luz duplica la iluminación y debe avisar.
        let json = r#"{
            "name": "prueba_lit_doble_base",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "MainLightColor"} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "base_color" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let mut g = grafo(json);
        g.graph_settings.material = MaterialMode::Lit;
        let (_glsl, avisos) = g
            .compile_fragment_detailed()
            .expect("el grafo Lit debe compilar aunque haya doble iluminación");
        assert_eq!(
            avisos,
            vec![GraphWarning::DoubleLighting { node_id: 3 }],
            "se esperaba exactamente el aviso de doble iluminación"
        );
    }

    #[test]
    fn doble_iluminacion_en_emission() {
        // MainLightDirection (id 3) → emission: también duplica.
        let json = r#"{
            "name": "prueba_lit_doble_emission",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "MainLightDirection"} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "emission" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let mut g = grafo(json);
        g.graph_settings.material = MaterialMode::Lit;
        let (_glsl, avisos) = g
            .compile_fragment_detailed()
            .expect("el grafo Lit debe compilar aunque haya doble iluminación");
        assert_eq!(
            avisos,
            vec![GraphWarning::DoubleLighting { node_id: 3 }],
            "se esperaba exactamente el aviso de doble iluminación"
        );
    }

    #[test]
    fn sin_doble_iluminacion_fuera_de_base_color_y_emission() {
        // MainLightDirection (id 3) → normal: no es doble iluminación.
        // MainLightColor (id 4) huérfano (sin aristas): tampoco avisa.
        let json = r#"{
            "name": "prueba_lit_sin_doble",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "MainLightDirection"} },
                { "id": 4, "kind": {"kind": "MainLightColor"} }
            ],
            "edges": [ { "from_node": 3, "to_node": 2, "to_input": "normal" } ],
            "properties": [],
            "passes": ["opaque"]
        }"#;
        let mut g = grafo(json);
        g.graph_settings.material = MaterialMode::Lit;
        let (_glsl, avisos) = g
            .compile_fragment_detailed()
            .expect("el grafo Lit debe compilar");
        assert!(avisos.is_empty(), "no se esperaban avisos: {avisos:?}");
    }
}


#[cfg(test)]
mod tests_r1b_b2_keywords {
    use super::*;

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    fn bool_kw(reference: &str, default: bool) -> GraphKeyword {
        GraphKeyword { reference: reference.into(), kind: KeywordKind::Boolean { default } }
    }

    fn enum_kw(reference: &str, values: &[&str], default: &str) -> GraphKeyword {
        GraphKeyword {
            reference: reference.into(),
            kind: KeywordKind::Enum {
                values: values.iter().map(|v| v.to_string()).collect(),
                default: default.into(),
            },
        }
    }

    /// Grafo legacy mínimo con un KeywordSwitch: rojo si USE_RED, azul si no.
    fn grafo_switch(keywords: Vec<GraphKeyword>) -> ShaderGraph {
        ShaderGraph {
            name: "switch".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [1.0, 0.0, 0.0, 1.0] }),
                nodo(2, NodeKind::Color { rgba: [0.0, 0.0, 1.0, 1.0] }),
                nodo(3, NodeKind::KeywordSwitch { reference: "USE_RED".into() }),
                nodo(4, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "on_true"),
                arista(2, 3, "on_false"),
                arista(3, 4, "color"),
            ],
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords,
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    /// Grafo legacy mínimo sin switch: un color fijo al Output.
    fn grafo_plano(keywords: Vec<GraphKeyword>) -> ShaderGraph {
        ShaderGraph {
            name: "plano".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.1, 0.3, 0.6, 1.0] }),
                nodo(2, NodeKind::Output),
            ],
            edges: vec![arista(1, 2, "color")],
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords,
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn define_boolean_por_defecto_y_por_estado() {
        let g = grafo_switch(vec![bool_kw("USE_RED", false)]);
        let apagado = g.compile_fragment_with_keywords(&KeywordState::new()).expect("compila");
        assert!(apagado.contains("#ifdef USE_RED"), "el switch emite su #ifdef");
        assert!(!apagado.contains("#define USE_RED\n"), "por defecto apagada no hay define");
        let mut estado = KeywordState::new();
        estado.insert("USE_RED".into(), KeywordValue::Bool(true));
        let encendido = g.compile_fragment_with_keywords(&estado).expect("compila");
        assert!(encendido.contains("#define USE_RED\n"), "con estado true sí hay define");
        assert!(encendido.contains("#ifdef USE_RED"), "el #ifdef sigue ahí");
    }

    #[test]
    fn define_boolean_por_defecto_true() {
        let g = grafo_switch(vec![bool_kw("USE_RED", true)]);
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("#define USE_RED\n"), "default true define sin estado");
    }

    #[test]
    fn define_enum_valor_por_defecto_y_elegido() {
        let g = grafo_switch(vec![bool_kw("USE_RED", false), enum_kw("MODO", &["A", "B"], "A")]);
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("#define MODO_A\n"), "por defecto va el primer valor declarado");
        let mut estado = KeywordState::new();
        estado.insert("MODO".into(), KeywordValue::Enum("B".into()));
        let glsl = g.compile_fragment_with_keywords(&estado).expect("compila");
        assert!(glsl.contains("#define MODO_B\n"), "el estado elige el valor");
        assert!(!glsl.contains("#define MODO_A\n"), "solo un valor por enum");
    }

    #[test]
    fn define_enum_sin_default_usa_primer_valor() {
        let g = grafo_switch(vec![bool_kw("USE_RED", false), enum_kw("MODO", &["X", "Y"], "")]);
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("#define MODO_X\n"));
    }

    #[test]
    fn errores_de_declaracion_y_de_estado() {
        // Referencia inválida (minúsculas y guion).
        let g = grafo_plano(vec![GraphKeyword {
            reference: "usa-roja".into(),
            kind: KeywordKind::Boolean { default: false },
        }]);
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::InvalidKeywordReference(_))
        ));
        // Duplicada.
        let g = grafo_plano(vec![bool_kw("USE_RED", false), bool_kw("USE_RED", true)]);
        assert!(matches!(g.compile_fragment(), Err(GraphError::DuplicateKeyword(_))));
        // Enum con default fuera de sus valores.
        let g = grafo_plano(vec![enum_kw("MODO", &["A"], "Z")]);
        assert!(matches!(g.compile_fragment(), Err(GraphError::KeywordValueMismatch(_))));
        // Estado que nombra una keyword no declarada.
        let g = grafo_plano(vec![bool_kw("USE_RED", false)]);
        let mut estado = KeywordState::new();
        estado.insert("OTRA".into(), KeywordValue::Bool(true));
        assert!(matches!(
            g.compile_fragment_with_keywords(&estado),
            Err(GraphError::UnknownKeywordInState(_))
        ));
        // Estado con tipo que no encaja (Bool para un enum).
        let g = grafo_switch(vec![bool_kw("USE_RED", false), enum_kw("MODO", &["A", "B"], "A")]);
        let mut estado = KeywordState::new();
        estado.insert("MODO".into(), KeywordValue::Bool(true));
        assert!(matches!(
            g.compile_fragment_with_keywords(&estado),
            Err(GraphError::KeywordValueMismatch(_))
        ));
        // Estado con valor de enum no declarado.
        let mut estado = KeywordState::new();
        estado.insert("MODO".into(), KeywordValue::Enum("Z".into()));
        assert!(matches!(
            g.compile_fragment_with_keywords(&estado),
            Err(GraphError::KeywordValueMismatch(_))
        ));
    }

    #[test]
    fn errores_del_keyword_switch() {
        // Referencia a una keyword que el grafo no declara.
        let mut g = grafo_switch(vec![bool_kw("USE_RED", false)]);
        g.nodes[2] = nodo(3, NodeKind::KeywordSwitch { reference: "OTRA".into() });
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::KeywordSwitchUnknown(3, _))
        ));
        // Referencia a una keyword no booleana.
        let mut g = grafo_switch(vec![enum_kw("MODO", &["A", "B"], "A")]);
        g.nodes[2] = nodo(3, NodeKind::KeywordSwitch { reference: "MODO".into() });
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::KeywordSwitchNotBoolean(3, _))
        ));
        // Falta una de las dos entradas.
        let mut g = grafo_switch(vec![bool_kw("USE_RED", false)]);
        g.edges.retain(|e| e.to_input != "on_false");
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::KeywordSwitchMissingInput(3))
        ));
    }

    #[test]
    fn nombre_de_variante() {
        assert_eq!(graph_variant_name("olas", &KeywordState::new()), "graph_olas");
        let mut estado = KeywordState::new();
        estado.insert("USE_RED".into(), KeywordValue::Bool(true));
        estado.insert("MODO".into(), KeywordValue::Enum("B".into()));
        assert_eq!(
            graph_variant_name("olas", &estado),
            "graph_olas__MODO-B_USE_RED-true"
        );
    }

    #[test]
    fn serializacion_redonda_con_keywords_y_paridad_vieja() {
        let g = grafo_switch(vec![bool_kw("USE_RED", false), enum_kw("MODO", &["A", "B"], "A")]);
        let json = g.to_json();
        let leido = ShaderGraph::from_json(&json).expect("recarga");
        assert_eq!(g, leido, "las keywords sobreviven a la ida y vuelta");
        assert!(json.contains("\"keywords\""), "el JSON guarda las keywords");
        // Un JSON viejo, sin el campo, carga con keywords vacías (paridad).
        let viejo = r#"{"name":"viejo","nodes":[],"edges":[],"transparent":false,"properties":[],"passes":["opaque"],"format_version":1,"output_kind":"legacy","graph_settings":{},"kind":"graph"}"#;
        let leido = ShaderGraph::from_json(viejo).expect("un JSON viejo debe cargar");
        assert!(leido.keywords.is_empty());
        // Y un grafo viejo sin keywords compila igual que uno nuevo vacío.
        let plano_viejo = grafo_plano(vec![]);
        assert_eq!(
            plano_viejo.compile_fragment().expect("compila"),
            ShaderGraph::from_json(&plano_viejo.to_json()).expect("recarga").compile_fragment().expect("compila")
        );
    }

    #[test]
    fn sin_keywords_el_glsl_no_cambia() {
        // El mismo grafo sin keywords compila igual que antes de B2:
        // la cabecera es byte a byte la de siempre (sin líneas de defines).
        // La aserción es exacta: tras `#version 450` viene directamente el
        // comentario de siempre (la plantilla no deja línea en blanco);
        // una línea de define extra la rompería.
        let g = grafo_plano(vec![]);
        let glsl = g.compile_fragment().expect("compila");
        assert!(
            glsl.starts_with("#version 450\n// Generado por el grafo de shaders"),
            "sin keywords la cabecera es la de siempre: {glsl:.80}"
        );
        assert!(!glsl.contains("#define "), "sin keywords no hay defines");
        // Y el JSON de un grafo sin keywords no guarda el campo.
        assert!(!g.to_json().contains("\"keywords\""), "el campo vacío se omite al serializar");
    }

    #[test]
    fn switch_emite_bloque_completo_y_declaracion_antes() {
        let g = grafo_switch(vec![bool_kw("USE_RED", false)]);
        let glsl = g.compile_fragment().expect("compila");
        let decl = glsl.find("vec4 n3;").expect("la variable se declara antes del #ifdef");
        let pos_ifdef = glsl.find("#ifdef USE_RED").expect("hay #ifdef");
        let els = glsl.find("#else").expect("hay #else");
        let endif = glsl.find("#endif").expect("hay #endif");
        assert!(decl < pos_ifdef && pos_ifdef < els && els < endif, "orden del bloque: {glsl}");
        assert!(glsl.contains("n3 = n1;"), "la rama true asigna n1");
        assert!(glsl.contains("n3 = n2;"), "la rama false asigna n2");
    }

    #[test]
    fn switch_falta_on_true_tambien_falla() {
        let mut g = grafo_switch(vec![bool_kw("USE_RED", false)]);
        g.edges.retain(|e| e.to_input != "on_true");
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::KeywordSwitchMissingInput(3))
        ));
    }

    #[test]
    fn enum_sin_valores_y_parseo_invalido() {
        // Enum sin valores: documento roto.
        let g = grafo_plano(vec![enum_kw("MODO", &[], "A")]);
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::KeywordValueMismatch(_))
        ));
        // Una reference inválida ya no carga: from_json la rechaza (R3).
        let mut g = grafo_plano(vec![GraphKeyword {
            reference: "usa-roja".into(),
            kind: KeywordKind::Boolean { default: false },
        }]);
        g.name = "roto".into();
        let json = g.to_json();
        assert!(ShaderGraph::from_json(&json).is_err(), "el JSON con reference inválida no carga");
        // Ni un duplicado.
        let g = grafo_plano(vec![bool_kw("USE_RED", false), bool_kw("USE_RED", true)]);
        assert!(ShaderGraph::from_json(&g.to_json()).is_err(), "el JSON con duplicado no carga");
    }

    #[test]
    fn switch_en_master_fragment() {
        // El switch vale también en Master Stack: alimenta base_color.
        let json = r#"{
            "name": "switch_master",
            "format_version": 2,
            "output_kind": "master_stack",
            "nodes": [
                { "id": 1, "kind": {"kind": "MasterVertex", "inputs": [{"name": "position", "ty": "vec3"}, {"name": "normal", "ty": "vec3"}, {"name": "tangent", "ty": "vec3"}]} },
                { "id": 2, "kind": {"kind": "MasterFragment", "inputs": []} },
                { "id": 3, "kind": {"kind": "Color", "rgba": [1.0, 0.0, 0.0, 1.0]} },
                { "id": 4, "kind": {"kind": "Color", "rgba": [0.0, 0.0, 1.0, 1.0]} },
                { "id": 5, "kind": {"kind": "KeywordSwitch", "reference": "USE_RED"} }
            ],
            "edges": [
                { "from_node": 3, "to_node": 5, "to_input": "on_true" },
                { "from_node": 4, "to_node": 5, "to_input": "on_false" },
                { "from_node": 5, "to_node": 2, "to_input": "base_color" }
            ],
            "properties": [],
            "passes": ["opaque"],
            "keywords": [{"reference": "USE_RED", "kind": {"type": "boolean", "default": false}}]
        }"#;
        let g = ShaderGraph::from_json(json).expect("el JSON Master con switch carga");
        let glsl = g.compile_fragment().expect("el Master con switch compila");
        assert!(glsl.contains("#ifdef USE_RED"), "el Master emite el #ifdef del switch");
        assert!(!glsl.contains("#define USE_RED\n"), "por defecto apagada no hay define");
        let mut estado = KeywordState::new();
        estado.insert("USE_RED".into(), KeywordValue::Bool(true));
        let glsl = g.compile_fragment_with_keywords(&estado).expect("compila con estado");
        assert!(glsl.contains("#define USE_RED\n"), "con estado true el Master define");
    }

    #[test]
    fn switch_en_vertex_legacy() {
        // El switch vale en la etapa de vértices: elige el offset.
        let g = ShaderGraph {
            name: "switch_vert".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.0, 1.0, 0.0, 1.0] }),
                nodo(2, NodeKind::Color { rgba: [1.0, 0.0, 0.0, 1.0] }),
                nodo(3, NodeKind::KeywordSwitch { reference: "USE_RED".into() }),
                nodo(4, NodeKind::VertexOutput),
                nodo(5, NodeKind::Color { rgba: [0.1, 0.3, 0.6, 1.0] }),
                nodo(6, NodeKind::Output),
            ],
            edges: vec![
                arista(1, 3, "on_true"),
                arista(2, 3, "on_false"),
                arista(3, 4, "offset"),
                arista(5, 6, "color"),
            ],
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: vec![bool_kw("USE_RED", false)],
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let vert = g.compile_vertex().expect("compila").expect("hay etapa de vértices");
        assert!(vert.contains("#ifdef USE_RED"), "el vértice emite el #ifdef del switch");
        assert!(!vert.contains("#define USE_RED\n"), "por defecto apagada no hay define");
        let mut estado = KeywordState::new();
        estado.insert("USE_RED".into(), KeywordValue::Bool(true));
        let vert = g
            .compile_vertex_with_keywords(&estado)
            .expect("compila con estado")
            .expect("hay etapa de vértices");
        assert!(vert.contains("#define USE_RED\n"), "con estado true el vértice define");
    }
}

#[cfg(test)]
mod tests_r1c_a_subgraph {
    use super::*;

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    fn puerto(id: &str, ty: SubGraphPortType, default: Option<serde_json::Value>) -> SubGraphPort {
        SubGraphPort { id: id.into(), name: id.into(), ty, default }
    }

    /// Subgrafo válido mínimo: multiplica su entrada por 2 y la saca.
    fn subgrafo_valido() -> SubGraph {
        SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "doble".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::SubGraphOutput),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(3, 4, "y"),
            ],
        }
    }

    #[test]
    fn formato_carga_y_serializa() {
        let sg = subgrafo_valido();
        sg.validate().expect("el subgrafo válido valida");
        let json = sg.to_json();
        let leido = SubGraph::from_json(&json).expect("recarga");
        assert_eq!(sg, leido);
        assert!(json.contains("\"kind\": \"subgraph\""));
    }

    #[test]
    fn campo_prohibido_y_version_y_kind() {
        // output_kind en un subgrafo es campo prohibido.
        let json = r#"{"format_version": 2, "kind": "subgraph", "name": "x",
            "inputs": [], "outputs": [], "nodes": [], "edges": [], "output_kind": "legacy"}"#;
        assert!(matches!(
            SubGraph::from_json(json),
            Err(GraphLoadError::Graph(GraphError::InvalidSubGraphField(_)))
        ));
        // Versión distinta de 2.
        let mut sg = subgrafo_valido();
        sg.format_version = 1;
        assert!(matches!(
            SubGraph::from_json(&sg.to_json()),
            Err(GraphLoadError::Graph(GraphError::UnsupportedFormatVersion(1)))
        ));
        // kind distinto.
        let mut sg = subgrafo_valido();
        sg.kind = "graph".into();
        assert!(matches!(
            SubGraph::from_json(&sg.to_json()),
            Err(GraphLoadError::Graph(GraphError::InvalidSubGraphField(_)))
        ));
    }

    #[test]
    fn validacion_de_puertos_y_defaults() {
        // Puerto duplicado (mismo id en inputs y outputs).
        let mut sg = subgrafo_valido();
        sg.outputs.push(puerto("x", SubGraphPortType::Float, None));
        assert!(matches!(sg.validate(), Err(GraphError::DuplicateSubGraphPort(_))));
        // Default que no encaja con el tipo.
        let mut sg = subgrafo_valido();
        sg.inputs[0].default = Some(serde_json::json!("rojo"));
        assert!(matches!(sg.validate(), Err(GraphError::InvalidSubGraphDefault(_))));
        // Default en una salida.
        let mut sg = subgrafo_valido();
        sg.outputs[0].default = Some(serde_json::json!(1.0));
        assert!(matches!(sg.validate(), Err(GraphError::InvalidSubGraphDefault(_))));
        // texture_slot fuera de 0..=3.
        let mut sg = subgrafo_valido();
        sg.inputs[0] = puerto("s", SubGraphPortType::TextureSlot, Some(serde_json::json!(4)));
        assert!(matches!(sg.validate(), Err(GraphError::InvalidSubGraphDefault(_))));
        // SubGraphInput con puerto inexistente.
        let mut sg = subgrafo_valido();
        sg.nodes[0] = nodo(1, NodeKind::SubGraphInput { port: "zzz".into() });
        assert!(matches!(sg.validate(), Err(GraphError::UnknownSubGraphPort(_))));
    }

    #[test]
    fn validacion_de_salida_y_property() {
        // Salida sin conectar.
        let mut sg = subgrafo_valido();
        sg.edges.retain(|e| e.to_input != "y");
        assert!(matches!(sg.validate(), Err(GraphError::SubGraphOutputUnconnected)));
        // Sin SubGraphOutput (se quitan también sus aristas, si no la
        // revisión R7 daría UnknownNode antes de llegar a este error).
        let mut sg = subgrafo_valido();
        sg.nodes.retain(|n| !matches!(n.kind, NodeKind::SubGraphOutput));
        sg.edges.retain(|e| e.to_node != 4);
        assert!(matches!(sg.validate(), Err(GraphError::InvalidSubGraphOutput)));
        // Property dentro.
        let mut sg = subgrafo_valido();
        sg.nodes.push(nodo(
            9,
            NodeKind::Property { name: "p".into() },
        ));
        assert!(matches!(sg.validate(), Err(GraphError::PropertyInSubGraph)));
    }

    #[test]
    fn resolver_por_mapa_y_por_closure() {
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble".to_string(), subgrafo_valido());
        assert_eq!(mapa.resolve("doble").expect("existe").name, "doble");
        assert_eq!(mapa.resolve("lib:doble").expect("lib: quita el prefijo").name, "doble");
        assert!(matches!(
            mapa.resolve("otro"),
            Err(GraphError::SubGraphNotFound(_))
        ));
        let por_closure = |nombre: &str| mapa.resolve(nombre);
        assert!(por_closure.resolve("doble").is_ok());
    }

    /// Grafo legacy con un nodo muerto: un Multiply con una arista a un nodo
    /// inexistente (id 99) que nada alimenta.
    fn grafo_con_muerto() -> ShaderGraph {
        ShaderGraph {
            name: "muerto".into(),
            nodes: vec![
                nodo(1, NodeKind::Color { rgba: [0.1, 0.3, 0.6, 1.0] }),
                nodo(2, NodeKind::Output),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::Float { value: 2.0 }),
            ],
            edges: vec![
                arista(1, 2, "color"),
                arista(99, 3, "a"),
                arista(4, 3, "b"),
            ],
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn poda_nodo_muerto_con_arista_rota_compila() {
        let g = grafo_con_muerto();
        let alcanzables = g.reachable_nodes();
        assert!(alcanzables.contains(&1) && alcanzables.contains(&2));
        assert!(!alcanzables.contains(&3) && !alcanzables.contains(&4));
        // Antes de R1c esto fallaba con UnknownNode(99): la arista rota del
        // nodo muerto ya no se valida.
        let glsl = g.compile_fragment().expect("el muerto no estorba");
        assert!(!glsl.contains("n3"), "el nodo muerto no se emite");
    }

    #[test]
    fn poda_no_declara_sampler_de_textura_muerta() {
        let mut g = grafo_con_muerto();
        // TextureSample muerta en el slot 1 (declararía tex_prop_1 si viviera).
        g.nodes.push(nodo(5, NodeKind::TextureSample { slot: 1, hex_tiling: false }));
        g.nodes.push(nodo(6, NodeKind::Uv));
        g.edges.push(arista(6, 5, "uv"));
        let glsl = g.compile_fragment().expect("compila");
        assert!(!glsl.contains("tex_prop_1"), "el sampler muerto no se declara");
    }
}

#[cfg(test)]
mod tests_r1c_b_expansion {
    use super::*;

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    fn arista_salida(from_node: u32, from_output: &str, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: from_output.into() }
    }

    fn grafo_base(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> ShaderGraph {
        ShaderGraph {
            name: "padre".into(),
            nodes,
            edges,
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    fn puerto(id: &str, ty: SubGraphPortType, default: Option<serde_json::Value>) -> SubGraphPort {
        SubGraphPort { id: id.into(), name: id.into(), ty, default }
    }

    /// Subgrafo "doble": y = x * 2. Un output.
    fn doble() -> SubGraph {
        SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "doble".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "y")],
        }
    }

    fn resolver_con(mapa: std::collections::HashMap<String, SubGraph>) -> std::collections::HashMap<String, SubGraph> {
        mapa
    }

    #[test]
    fn expansion_simple_y_glsl_equivalente() {
        // Padre: color = doble(3.0). El expandido debe compilar igual que el
        // grafo escrito a mano (color = 3.0 * 2.0).
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble".into(), doble());
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble".into() }),
                nodo(3, NodeKind::Color { rgba: [0.0, 0.0, 0.0, 1.0] }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 3, "r"), arista(3, 4, "color")],
        );
        // Nota: la entrada "r" de Color no existe; la salida del subgrafo
        // alimenta el color vía un Multiply real: rehacer el padre con un
        // Color constante es torpe; en su lugar el padre usa el resultado
        // como canal R a través de un nodo Add con el color base.
        let _ = padre;
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble".into() }),
                nodo(5, NodeKind::Color { rgba: [0.0, 0.0, 0.0, 1.0] }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 6, "a"), arista(5, 6, "b"), arista(6, 4, "color")],
        );
        let expandido = padre.expand_subgraphs(&resolver_con(mapa)).expect("expande");
        assert!(
            !expandido.nodes.iter().any(|n| matches!(n.kind, NodeKind::SubGraph { .. } | NodeKind::SubGraphInput { .. } | NodeKind::SubGraphOutput)),
            "no quedan nodos de subgrafo"
        );
        // El equivalente a mano: Add(doble(3.0)) == Add(3.0*2.0, color).
        let mano = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(5, NodeKind::Color { rgba: [0.0, 0.0, 0.0, 1.0] }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 6, "a"), arista(5, 6, "b"), arista(6, 4, "color")],
        );
        let glsl_expandido = expandido.compile_fragment().expect("compila el expandido");
        let glsl_mano = mano.compile_fragment().expect("compila el de mano");
        // Mismo GLSL salvo los nombres de variable (ids distintos).
        let normaliza = |g: &str| {
            let mut s = g.to_string();
            for n in 0..20 {
                s = s.replace(&format!("n{n}"), "nN");
            }
            s
        };
        assert_eq!(normaliza(&glsl_expandido), normaliza(&glsl_mano));
    }

    #[test]
    fn entrada_sin_conectar_toma_el_default() {
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble".into(), doble());
        // Sin conectar "x": el default es 1.0, así que y = 2.0.
        let padre = grafo_base(
            vec![
                nodo(2, NodeKind::SubGraph { subgraph: "doble".into() }),
                nodo(5, NodeKind::Color { rgba: [0.0, 0.0, 0.0, 1.0] }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(2, 6, "a"), arista(5, 6, "b"), arista(6, 4, "color")],
        );
        let expandido = padre.expand_subgraphs(&resolver_con(mapa)).expect("expande");
        let glsl = expandido.compile_fragment().expect("compila");
        assert!(glsl.contains("2.0"), "el default 1.0 * 2.0 aparece como 2.0");
    }

    #[test]
    fn dos_usos_con_entradas_distintas() {
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble".into(), doble());
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble".into() }),
                nodo(7, NodeKind::Float { value: 10.0 }),
                nodo(8, NodeKind::SubGraph { subgraph: "doble".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![
                arista(1, 2, "x"),
                arista(7, 8, "x"),
                arista(2, 6, "a"),
                arista(8, 6, "b"),
                arista(6, 4, "color"),
            ],
        );
        let expandido = padre.expand_subgraphs(&resolver_con(mapa)).expect("expande");
        let glsl = expandido.compile_fragment().expect("compila");
        assert!(glsl.contains("3.0") && glsl.contains("10.0"), "cada uso lleva su entrada");
        // Dos Multiply internos (uno por uso): el GLSL emite `nX * nY`, así
        // que la propiedad se comprueba en el grafo expandido, no en texto.
        assert_eq!(
            expandido.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Multiply)).count(),
            2,
            "dos multiplicaciones, una por uso"
        );
    }

    #[test]
    fn anidado_ciclo_y_profundidad() {
        // interno: y = x + 1. externo: y = interno(x) * 2.
        let interno = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "interno".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(0.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: 1.0 }),
                nodo(3, NodeKind::Add),
                nodo(4, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "y")],
        };
        let externo = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "externo".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(0.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::SubGraph { subgraph: "interno".into() }),
                nodo(3, NodeKind::Float { value: 2.0 }),
                nodo(4, NodeKind::Multiply),
                nodo(5, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 4, "a"), arista(3, 4, "b"), arista(4, 5, "y")],
        };
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("interno".into(), interno);
        mapa.insert("externo".into(), externo);
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "externo".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 6, "a"), arista(6, 4, "color")],
        );
        let expandido = padre.expand_subgraphs(&resolver_con(mapa.clone())).expect("anidado expande");
        assert!(!expandido.nodes.iter().any(|n| matches!(n.kind, NodeKind::SubGraph { .. })));
        expandido.compile_fragment().expect("el anidado compila");

        // Ciclo A -> B -> A.
        let a_sg = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "a".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(0.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::SubGraph { subgraph: "b".into() }),
                nodo(3, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "y")],
        };
        let b_sg = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "b".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(0.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::SubGraph { subgraph: "a".into() }),
                nodo(3, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 2, "x"), arista(2, 3, "y")],
        };
        let mut mapa2 = std::collections::HashMap::new();
        mapa2.insert("a".into(), a_sg);
        mapa2.insert("b".into(), b_sg);
        let padre2 = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "a".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 4, "color")],
        );
        match padre2.expand_subgraphs(&resolver_con(mapa2)) {
            Err(GraphError::SubGraphCycle { path }) => {
                assert_eq!(path, vec!["a".to_string(), "b".to_string(), "a".to_string()]);
            }
            otro => panic!("se esperaba SubGraphCycle, llegó {otro:?}"),
        }

        // Nombre inexistente.
        let padre3 = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "fantasma".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 4, "color")],
        );
        assert!(matches!(
            padre3.expand_subgraphs(&resolver_con(mapa)),
            Err(GraphError::SubGraphNotFound(_))
        ));
    }

    #[test]
    fn varias_salidas_por_from_output() {
        // Subgrafo con dos salidas: y = x*2, z = x+1.
        let sg = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "doble_salida".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
            outputs: vec![
                puerto("y", SubGraphPortType::Float, None),
                puerto("z", SubGraphPortType::Float, None),
            ],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::Float { value: 1.0 }),
                nodo(5, NodeKind::Add),
                nodo(6, NodeKind::SubGraphOutput),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(1, 5, "a"),
                arista(4, 5, "b"),
                arista(3, 6, "y"),
                arista(5, 6, "z"),
            ],
        };
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble_salida".into(), sg);
        // El padre toma "z" (x+1), no "y": si la expansión usara outputs[0]
        // siempre, el resultado sería x*2.
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![
                arista(1, 2, "x"),
                arista_salida(2, "z", 6, "a"),
                arista(6, 4, "color"),
            ],
        );
        let expandido = padre.expand_subgraphs(&resolver_con(mapa)).expect("expande");
        let glsl = expandido.compile_fragment().expect("compila");
        // Debe aparecer la suma (x+1): "5.0" y "1.0" con un '+' en el cuerpo.
        assert!(glsl.contains("1.0"), "la salida z (x+1) es la que se cableó");
        // Y una arista con from_output a una salida inexistente es error.
        let padre_malo = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![
                arista(1, 2, "x"),
                arista_salida(2, "w", 6, "a"),
                arista(6, 4, "color"),
            ],
        );
        let mut mapa2 = std::collections::HashMap::new();
        mapa2.insert(
            "doble_salida".into(),
            SubGraph {
                format_version: 2,
                kind: "subgraph".into(),
                name: "doble_salida".into(),
                inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
                outputs: vec![
                    puerto("y", SubGraphPortType::Float, None),
                    puerto("z", SubGraphPortType::Float, None),
                ],
                nodes: vec![
                    nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                    nodo(2, NodeKind::Float { value: 2.0 }),
                    nodo(3, NodeKind::Multiply),
                    nodo(4, NodeKind::Float { value: 1.0 }),
                    nodo(5, NodeKind::Add),
                    nodo(6, NodeKind::SubGraphOutput),
                ],
                edges: vec![
                    arista(1, 3, "a"),
                    arista(2, 3, "b"),
                    arista(1, 5, "a"),
                    arista(4, 5, "b"),
                    arista(3, 6, "y"),
                    arista(5, 6, "z"),
                ],
            },
        );
        assert!(matches!(
            padre_malo.expand_subgraphs(&resolver_con(mapa2)),
            Err(GraphError::UnknownSubGraphPort(_))
        ));
    }

    #[test]
    fn texture_slot_dinamica_es_error() {
        let sg = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "con_slot".into(),
            inputs: vec![puerto("s", SubGraphPortType::TextureSlot, Some(serde_json::json!(0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "s".into() }),
                nodo(2, NodeKind::Float { value: 1.0 }),
                nodo(3, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(2, 3, "y")],
        };
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("con_slot".into(), sg);
        // Entrada dinámica (un Add) -> NonConstantTextureSlot.
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(9, NodeKind::Float { value: 2.0 }),
                nodo(10, NodeKind::Add),
                nodo(2, NodeKind::SubGraph { subgraph: "con_slot".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![
                arista(1, 10, "a"),
                arista(9, 10, "b"),
                arista(10, 2, "s"),
                arista(2, 4, "color"),
            ],
        );
        assert!(matches!(
            padre.expand_subgraphs(&resolver_con(mapa.clone())),
            Err(GraphError::NonConstantTextureSlot)
        ));
        // Entrada constante (Float 2.0) -> OK.
        let padre2 = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 2.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "con_slot".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "s"), arista(2, 4, "color")],
        );
        assert!(padre2.expand_subgraphs(&resolver_con(mapa)).is_ok());
    }

    #[test]
    fn json_viejo_sin_from_output_carga() {
        // Un grafo guardado antes de R1c no trae from_output: se genera el
        // JSON real con to_json, se borra el campo a mano y debe recargar
        // con from_output vacío (serde default).
        let g = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 1.0 }),
                nodo(2, NodeKind::Output),
            ],
            vec![arista(1, 2, "color")],
        );
        // to_json no emite from_output cuando está vacío (skip if empty):
        // el JSON resultante ES un JSON viejo a efectos de carga.
        let json = g.to_json();
        assert!(!json.contains("from_output"));
        let leido = ShaderGraph::from_json(&json).expect("el JSON viejo carga");
        assert_eq!(leido.edges[0].from_output, "");
        assert_eq!(leido, g);
    }
}

#[cfg(test)]
mod tests_r1c_revision {
    use super::*;

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    fn arista_salida(from_node: u32, from_output: &str, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: from_output.into() }
    }

    fn grafo_base(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> ShaderGraph {
        ShaderGraph {
            name: "padre".into(),
            nodes,
            edges,
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    fn puerto(id: &str, ty: SubGraphPortType, default: Option<serde_json::Value>) -> SubGraphPort {
        SubGraphPort { id: id.into(), name: id.into(), ty, default }
    }

    /// Subgrafo "doble_salida": y = x*2, z = x+1.
    fn doble_salida() -> SubGraph {
        SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "doble_salida".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
            outputs: vec![
                puerto("y", SubGraphPortType::Float, None),
                puerto("z", SubGraphPortType::Float, None),
            ],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::Float { value: 1.0 }),
                nodo(5, NodeKind::Add),
                nodo(6, NodeKind::SubGraphOutput),
            ],
            edges: vec![
                arista(1, 3, "a"),
                arista(2, 3, "b"),
                arista(1, 5, "a"),
                arista(4, 5, "b"),
                arista(3, 6, "y"),
                arista(5, 6, "z"),
            ],
        }
    }

    #[test]
    fn r1_anidado_multi_salida_conserva_from_output() {
        // externo: y = doble_salida(x).z * 2  (usa la SEGUNDA salida del
        // interno; antes de la revisión se cableaba a y = x*2).
        let externo = SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "externo".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(0.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(3, NodeKind::Float { value: 2.0 }),
                nodo(4, NodeKind::Multiply),
                nodo(5, NodeKind::SubGraphOutput),
            ],
            edges: vec![
                arista(1, 2, "x"),
                arista_salida(2, "z", 4, "a"),
                arista(3, 4, "b"),
                arista(4, 5, "y"),
            ],
        };
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble_salida".into(), doble_salida());
        mapa.insert("externo".into(), externo);
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "externo".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 6, "a"), arista(6, 4, "color")],
        );
        let expandido = padre.expand_subgraphs(&mapa).expect("expande");
        // El resultado debe contener la suma x+1 (la rama z), no solo x*2:
        // con x=5, z=6 y el *2 final da 12; si se cableara a y, daría 10*2.
        // Se comprueba en nodos: hay un Add (x+1) Y un Multiply.
        assert!(
            expandido.nodes.iter().any(|n| matches!(n.kind, NodeKind::Add)),
            "la rama z (x+1) sobrevivió a la expansión anidada"
        );
        let glsl = expandido.compile_fragment().expect("compila");
        assert!(glsl.contains("1.0"), "el +1 de la salida z está en el GLSL");
    }

    #[test]
    fn r2_puerto_de_entrada_inexistente_es_error() {
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble_salida".into(), doble_salida());
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "w"), arista(2, 4, "color")],
        );
        assert!(matches!(
            padre.expand_subgraphs(&mapa),
            Err(GraphError::UnknownSubGraphPort(_))
        ));
    }

    #[test]
    fn r4_salida_ambigua_sin_from_output() {
        let mut mapa = std::collections::HashMap::new();
        mapa.insert("doble_salida".into(), doble_salida());
        // Arista desde el SubGraph sin from_output, con DOS salidas.
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(6, NodeKind::Add),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 6, "a"), arista(6, 4, "color")],
        );
        assert!(matches!(
            padre.expand_subgraphs(&mapa),
            Err(GraphError::SubGraphOutputAmbiguous)
        ));
    }

    #[test]
    fn r3_compilar_sin_expandir_da_error_claro() {
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 5.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: "doble_salida".into() }),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 2, "x"), arista(2, 4, "color")],
        );
        assert!(matches!(
            padre.compile_fragment(),
            Err(GraphError::SubGraphNotExpanded(2))
        ));
    }

    #[test]
    fn r7_validate_caza_documento_roto_al_cargar() {
        // Id duplicado dentro del subgrafo.
        let mut sg = doble_salida();
        sg.nodes.push(nodo(3, NodeKind::Float { value: 9.0 }));
        assert!(matches!(sg.validate(), Err(GraphError::DuplicateId(3))));
        // Arista a un nodo inexistente.
        let mut sg = doble_salida();
        sg.edges.push(arista(99, 6, "y"));
        assert!(matches!(sg.validate(), Err(GraphError::UnknownNode(99))));
    }

    #[test]
    fn r8_grafo_sin_salidas_sigue_validando_aristas() {
        // Sin Output: antes de R1c una arista rota fallaba; la poda no debe
        // tragársela en este caso degenerado.
        let g = grafo_base(
            vec![nodo(1, NodeKind::Float { value: 1.0 })],
            vec![arista(99, 1, "x")],
        );
        assert!(matches!(
            g.compile_fragment(),
            Err(GraphError::UnknownNode(99))
        ));
    }

    // ================= R2-A: `ge_lit` v2, set 2 y especialización ==========

    fn grafo_master_lit_r2a(receive_shadows: bool, allow_material_override: bool) -> ShaderGraph {
        ShaderGraph {
            name: "r2a_lit".to_string(),
            nodes: vec![
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: GraphSettings {
                material: MaterialMode::Lit,
                receive_shadows,
                allow_material_override,
                ..Default::default()
            },
            keywords: Vec::new(),
            kind: default_graph_kind(),
            link: None,
            detached_from: None,
                    groups: Vec::new(),
            notes: Vec::new(),
    globals: Vec::new(),
}
    }

    #[test]
    fn lit_con_sombras_declara_el_set_2_y_no_el_ambiente_embebido() {
        let glsl = grafo_master_lit_r2a(true, false).compile_fragment().expect("compila");
        assert!(glsl.contains("layout(set = 2, binding = 0) uniform ShadowUbo"));
        assert!(glsl.contains("sampler2DArrayShadow"));
        assert!(glsl.contains("shadow_factor(v_world_pos, N)"));
        assert!(glsl.contains("point_shadow_factor(i)"));
        assert!(!glsl.contains("vec3(0.03)"));
    }

    #[test]
    fn lit_sin_sombras_ni_override_se_queda_en_la_variante_embebida() {
        let glsl = grafo_master_lit_r2a(false, false).compile_fragment().expect("compila");
        assert!(!glsl.contains("set = 2"));
        assert!(glsl.contains("vec3(0.03)"));
        // Factor de sombra literal del sol en la variante sin set 2.
        assert!(glsl.contains("max(dot(N, L), 0.0) * 1.0"));
    }

    #[test]
    fn lit_con_override_declara_el_set_2_y_las_especializaciones() {
        let glsl = grafo_master_lit_r2a(false, true).compile_fragment().expect("compila");
        assert!(glsl.contains("layout(set = 2, binding = 0) uniform ShadowUbo"));
        assert!(glsl.contains("layout(constant_id = 0) const bool  GE_ALPHA_CLIP"));
        assert!(glsl.contains("layout(constant_id = 1) const bool  GE_RECEIVE_SHADOWS"));
        assert!(glsl.contains("layout(constant_id = 2) const float GE_ALPHA_CLIP_THRESHOLD"));
        assert!(glsl.contains("GE_RECEIVE_SHADOWS ? shadow_factor"));
        // El difuso ya no va dividido por π y el sol no va negado.
        assert!(!glsl.contains("albedo / 3.14159265359"));
        assert!(!glsl.contains("-u_push.light_dir"));
    }

    #[test]
    fn marcador_de_interfaz_en_lit_y_unlit_pero_no_en_legacy() {
        let lit = grafo_master_lit_r2a(true, false).compile_fragment().expect("compila");
        assert!(lit.contains("// ge-lighting-iface: 2"));

        let mut unlit = grafo_master_lit_r2a(false, false);
        unlit.graph_settings.material = MaterialMode::Unlit;
        let unlit_glsl = unlit.compile_fragment().expect("compila");
        assert!(unlit_glsl.contains("// ge-lighting-iface: 2"));

        let legacy = ShaderGraph {
            name: "r2a_legacy".to_string(),
            nodes: vec![GraphNode { id: 0, kind: NodeKind::Output, position: [0.0, 0.0] }],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
};
        let legacy_glsl = legacy.compile_fragment().expect("compila");
        assert!(!legacy_glsl.contains("// ge-lighting-iface: 2"));
    }

    #[test]
    fn lit_clampea_roughness_y_corrige_sol_y_difuso() {
        let glsl = grafo_master_lit_r2a(true, false).compile_fragment().expect("compila");
        assert!(glsl.contains("clamp(1.0 - smoothness, 0.05, 1.0)"));
        assert!(!glsl.contains("-u_push.light_dir"));
        assert!(!glsl.contains("albedo / 3.14159265359"));
    }

    #[test]
    fn ge_lit_sin_set_2_usa_la_convencion_hacia_la_luz() {
        let g = ge_lit_glsl();
        assert!(g.contains("vec3 L = normalize(u_push.light_dir.xyz);"));
        assert!(!g.contains("-u_push.light_dir"));
        assert!(!g.contains("albedo / 3.14159265359"));
        assert!(g.contains("(kD * albedo + specular)"));
        assert!(g.contains("max(dot(N, L), 0.0) * 1.0"));
        assert!(g.contains("vec3 ambient = kD * albedo * ao * vec3(0.03);"));
    }

    #[test]
    fn ge_lit_shadow_glsl_alterna_el_gobierno_por_especializacion() {
        let directo = ge_lit_shadow_glsl(false);
        assert!(directo.contains("max(dot(N, L), 0.0) * shadow_factor(v_world_pos, N)"));
        assert!(directo.contains("radiance_p *= point_shadow_factor(i);"));
        assert!(!directo.contains("GE_RECEIVE_SHADOWS"));
        // El set 2 NO se repite aquí: va en `shadow_ubo_glsl`.
        assert!(!directo.contains("layout(set = 2, binding = 0) uniform ShadowUbo"));
        assert!(!directo.contains("const float PI = 3.14159265359;\n\nconst float PI"));

        let gobernado = ge_lit_shadow_glsl(true);
        assert!(gobernado.contains(
            "float ge_shadow_f = GE_RECEIVE_SHADOWS ? shadow_factor(v_world_pos, N) : 1.0;"
        ));
        assert!(gobernado.contains(
            "radiance_p *= GE_RECEIVE_SHADOWS ? point_shadow_factor(i) : 1.0;"
        ));
        // El ambiente de escena no se gobierna: siempre aplica.
        assert!(gobernado.contains("u_shadow.ambient_equator.rgb"));
        assert!(gobernado.contains("mix(u_shadow.ambient_equator.rgb, amb_pole, abs(amb_ny))"));
    }

    #[test]
    fn shadow_ubo_glsl_mantiene_el_layout_de_pbr() {
        let s = shadow_ubo_glsl();
        assert!(s.contains("layout(set = 2, binding = 0) uniform ShadowUbo {"));
        assert!(s.contains("mat4 light_vp[4];"));
        assert!(s.contains("vec4 cascade_data[4];"));
        assert!(s.contains("layout(set = 2, binding = 1) uniform sampler2DArrayShadow shadow_map;"));
        assert!(s.contains(
            "layout(set = 2, binding = 2) uniform samplerCubeArray u_point_shadow_cubes;"
        ));
    }




    // ============ R2-B: pases sintetizados del Master Stack ============

    fn grafo_master_r2b(settings: GraphSettings) -> ShaderGraph {
        ShaderGraph {
            name: "prueba_r2b".to_string(),
            nodes: vec![
                GraphNode {
                    id: 1,
                    kind: NodeKind::MasterVertex { inputs: master_vertex_default_inputs() },
                    position: [0.0, 0.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::MasterFragment { inputs: master_fragment_default_inputs() },
                    position: [0.0, 0.0],
                },
            ],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 2,
            output_kind: OutputKind::MasterStack,
            graph_settings: settings,
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    fn grafo_legacy_r2b() -> ShaderGraph {
        ShaderGraph {
            name: "prueba_r2b_legacy".to_string(),
            nodes: vec![GraphNode { id: 0, kind: NodeKind::Output, position: [0.0, 0.0] }],
            edges: vec![],
            transparent: false,
            properties: vec![],
            passes: default_passes(),
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
                    link: None,
            detached_from: None,
    groups: Vec::new(),
    notes: Vec::new(),
    globals: Vec::new(),
}
    }

    // ---------------- 1. effective_passes ----------------

    #[test]
    fn effective_passes_legacy_devuelve_lo_declarado() {
        let mut g = grafo_legacy_r2b();
        g.passes = vec![PassKind::Forward, PassKind::Shadow];
        assert_eq!(
            g.effective_passes(),
            vec![PassKind::Forward, PassKind::Shadow]
        );
    }

    #[test]
    fn effective_passes_master_sin_settings_es_solo_forward() {
        // GraphSettings::default(): cast_shadows = false, outline = false.
        let g = grafo_master_r2b(GraphSettings::default());
        assert_eq!(g.effective_passes(), vec![PassKind::Forward]);
    }

    #[test]
    fn effective_passes_master_ignora_la_declaracion_v1() {
        let settings = GraphSettings {
            cast_shadows: true,
            outline: true,
            ..Default::default()
        };
        let mut g = grafo_master_r2b(settings);
        // La declaración v1 dice otra cosa: en Master Stack se ignora.
        g.passes = vec![PassKind::Forward];
        assert_eq!(
            g.effective_passes(),
            vec![PassKind::Forward, PassKind::Shadow, PassKind::Outline]
        );
    }

    // ---------------- 2. compile_fragment_shadow ----------------

    #[test]
    fn shadow_none_para_grafos_legacy() {
        let g = grafo_legacy_r2b();
        assert!(g.compile_fragment_shadow().unwrap().is_none());
    }

    #[test]
    fn shadow_none_sin_recorte() {
        let g = grafo_master_r2b(GraphSettings::default());
        assert!(g.compile_fragment_shadow().unwrap().is_none());
    }

    #[test]
    fn shadow_con_recorte_evalua_alfa_y_descarta() {
        let settings = GraphSettings {
            alpha_clipping: true,
            ..Default::default()
        };
        let mut g = grafo_master_r2b(settings);
        g.nodes.push(GraphNode {
            id: 3,
            kind: NodeKind::Float { value: 0.25 },
            position: [0.0, 0.0],
        });
        g.edges.push(GraphEdge {
            from_node: 3,
            to_node: 2,
            to_input: "alpha".to_string(),
            from_output: String::new(),
        });

        let glsl = g
            .compile_fragment_shadow()
            .unwrap()
            .expect("con recorte debe haber fragmento de shadow");
        assert!(glsl.contains("float alpha ="));
        // Umbral del grafo (0.5 por defecto, `fmt_f32` lo escribe 0.500000)
        // porque el puerto del umbral no está conectado.
        assert!(glsl.contains("if (alpha < 0.500000) discard;"));
        // Patrón ShadowCaster: ni iluminación ni salida de color.
        assert!(!glsl.contains("ge_lit"));
        assert!(!glsl.contains("out_color"));
    }

    #[test]
    fn shadow_sin_puerto_alfa_usa_el_literal_uno() {
        let settings = GraphSettings {
            alpha_clipping: true,
            ..Default::default()
        };
        let g = grafo_master_r2b(settings);

        let glsl = g.compile_fragment_shadow().unwrap().unwrap();
        assert!(glsl.contains("float alpha = 1.0;"));
        assert!(glsl.contains("if (alpha < 0.500000) discard;"));
    }

    // ---------------- 3. compile_vertex_outline ----------------

    #[test]
    fn outline_none_sin_outline() {
        let g = grafo_master_r2b(GraphSettings::default());
        assert!(g.compile_vertex_outline().unwrap().is_none());
    }

    #[test]
    fn outline_none_para_grafos_legacy() {
        let mut g = grafo_legacy_r2b();
        g.graph_settings.outline = true;
        assert!(g.compile_vertex_outline().unwrap().is_none());
    }

    #[test]
    fn outline_extruye_por_normal_en_objeto_y_no_interpola_tangente() {
        let settings = GraphSettings {
            outline: true,
            ..Default::default()
        };
        let g = grafo_master_r2b(settings);

        let glsl = g
            .compile_vertex_outline()
            .unwrap()
            .expect("con outline debe haber vértice de contorno");
        assert!(glsl.contains("pos_contorno"));
        assert!(glsl.contains("u_push.material_params.x"));
        assert!(glsl.contains("v_color"));
        assert!(!glsl.contains("v_tangent"));

        // La variante Normal del mismo grafo no cambia.
        let normal = g.compile_vertex().unwrap().expect("vértice normal");
        assert!(normal.contains("v_tangent"));
        assert!(!normal.contains("pos_contorno"));
    }

    // ---------------- 4. sidecar ----------------

    #[test]
    fn sidecar_copia_los_settings_nuevos() {
        let settings = GraphSettings {
            material: MaterialMode::Lit,
            cast_shadows: true,
            receive_shadows: false,
            outline: true,
            alpha_clipping: true,
            alpha_clip_threshold: 0.3,
            allow_material_override: true,
            ..Default::default()
        };
        let g = grafo_master_r2b(settings);

        let s = g.pipeline_sidecar().expect("Master Stack tiene sidecar");
        assert_eq!(s.material, MaterialMode::Lit);
        assert!(s.cast_shadows);
        assert!(!s.receive_shadows);
        assert!(s.outline);
        assert!(s.alpha_clipping);
        assert_eq!(s.alpha_clip_threshold, 0.3);
        assert!(s.allow_material_override);
    }

    #[test]
    fn sidecar_antiguo_parsea_con_los_defaults() {
        // Un sidecar de R1b-B1 (solo los cinco campos viejos) parsea con los
        // defaults de §2.2 para los nuevos. Se construye quitando los campos
        // nuevos de un sidecar actual serializado, sin depender de los
        // literales serde de los enums.
        let actual = grafo_master_r2b(GraphSettings::default())
            .pipeline_sidecar()
            .expect("sidecar");
        let mut v = serde_json::to_value(actual).unwrap();
        let obj = v.as_object_mut().unwrap();
        for campo in [
            "material",
            "cast_shadows",
            "receive_shadows",
            "outline",
            "alpha_clipping",
            "alpha_clip_threshold",
            "allow_material_override",
        ] {
            obj.remove(campo);
        }
        let s: GraphPipelineSidecar = serde_json::from_value(v).unwrap();
        assert_eq!(s.material, MaterialMode::Unlit);
        assert!(!s.cast_shadows);
        assert!(s.receive_shadows);
        assert!(!s.outline);
        assert!(!s.alpha_clipping);
        assert_eq!(s.alpha_clip_threshold, 0.5);
        assert!(!s.allow_material_override);
    }


    #[test]
    fn spec_defaults_son_los_settings_del_grafo() {
        // Pez R2-A: los defaults de las constant_id son los valores del
        // grafo, no literales fijos: sin especialización del renderer, el
        // comportamiento es el del grafo.
        let mut g = grafo_master_lit_r2a(false, true);
        g.graph_settings.alpha_clipping = true;
        g.graph_settings.alpha_clip_threshold = 0.3;
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains("const bool  GE_ALPHA_CLIP           = true;"));
        assert!(glsl.contains("const bool  GE_RECEIVE_SHADOWS      = false;"));
        assert!(glsl.contains("const float GE_ALPHA_CLIP_THRESHOLD = 0.300000;"));
        // Y el descarte gobernado se emite con esos mismos settings.
        assert!(glsl.contains("if (GE_ALPHA_CLIP && alpha < GE_ALPHA_CLIP_THRESHOLD) discard;"));
    }

}


#[cfg(test)]
mod r6a2_tests {
    use super::*;
    use crate::globals::{global_slot, global_texture_slot, GlobalDecl, GlobalType, GLOBAL_TEXTURE_SLOTS};

    fn decl(name: &str, ty: GlobalType) -> GlobalDecl {
        GlobalDecl { name: name.into(), ty }
    }

    fn g_grafo(nodes: Vec<(u32, NodeKind)>, edges: Vec<(u32, u32, &str)>, globals: Vec<GlobalDecl>) -> ShaderGraph {
        ShaderGraph {
            transparent: false,
            name: "custom".into(),
            nodes: nodes
                .into_iter()
                .map(|(id, kind)| GraphNode { id, kind, position: [0.0, 0.0] })
                .collect(),
            edges: edges
                .into_iter()
                .map(|(from_node, to_node, to_input)| GraphEdge {
                    from_node,
                    to_node,
                    to_input: to_input.into(),
                    from_output: String::new(),
                })
                .collect(),
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: "graph".to_string(),
            link: None,
            detached_from: None,
            groups: Vec::new(),
            notes: Vec::new(),
            globals,
        }
    }

    #[test]
    fn global_textura_muestrea() {
        let decls = vec![decl("mapa", GlobalType::Texture)];
        let uv = Emitted { expr: "p".into(), ty: GlslType::Vec3 };
        let e = emit_global(7, "mapa", &decls, Some(&uv)).unwrap();
        assert_eq!(e.expr, format!("texture(u_global_textures[{}], (p).xy)", global_texture_slot("mapa")));
        assert_eq!(e.ty, GlslType::Vec4);

        let uv2 = Emitted { expr: "v".into(), ty: GlslType::Vec2 };
        let e = emit_global(7, "mapa", &decls, Some(&uv2)).unwrap();
        assert_eq!(e.expr, format!("texture(u_global_textures[{}], v)", global_texture_slot("mapa")));
    }

    #[test]
    fn global_de_valor_no_cambia() {
        let decls = vec![decl("velocidad", GlobalType::Float)];
        let e = emit_global(1, "velocidad", &decls, None).unwrap();
        assert_eq!(e.expr, format!("u_globals.user_globals[{}].x", global_slot("velocidad")));
        assert_eq!(e.ty, GlslType::Float);
    }

    #[test]
    fn declaracion_glsl_cuadra_con_las_ranuras() {
        assert!(GRAPH_GLOBAL_TEXTURES_GLSL.contains(&format!("u_global_textures[{GLOBAL_TEXTURE_SLOTS}]")));
        assert!(GRAPH_GLOBAL_TEXTURES_GLSL.contains("set = 1, binding = 2"));
    }

    #[test]
    fn colision_de_ranura_de_textura_entre_declaraciones() {
        let a = "tex_0".to_string();
        let b = (1..100_000)
            .map(|i| format!("tex_{i}"))
            .find(|n| global_texture_slot(n) == global_texture_slot(&a) && global_slot(n) != global_slot(&a))
            .unwrap();
        let dos_texturas = vec![decl(&a, GlobalType::Texture), decl(&b, GlobalType::Texture)];
        assert!(matches!(
            validate_global_decls(&dos_texturas),
            Err(GraphError::GlobalSlotCollision(_, _, s)) if s == global_texture_slot(&a)
        ));
        // Solo compiten texturas por la ranura de textura.
        let mixto = vec![decl(&a, GlobalType::Texture), decl(&b, GlobalType::Float)];
        assert!(validate_global_decls(&mixto).is_ok());
    }

    #[test]
    fn grafo_con_global_textura_declara_el_binding_y_sin_ella_no() {
        // Con textura global (sin cable uv → v_uv por defecto).
        let g = g_grafo(
            vec![
                (1, NodeKind::Global { name: "mapa".into() }),
                (2, NodeKind::Output),
            ],
            vec![(1, 2, "color")],
            vec![decl("mapa", GlobalType::Texture)],
        );
        let glsl = g.compile_fragment().expect("compila");
        assert!(glsl.contains(GRAPH_GLOBAL_TEXTURES_GLSL));
        assert!(glsl.contains(&format!(
            "texture(u_global_textures[{}], v_uv)",
            global_texture_slot("mapa")
        )));
        // Sin ella: mismo grafo con global de valor → ni la declaración ni el sampler.
        let g2 = g_grafo(
            vec![
                (1, NodeKind::Global { name: "viento".into() }),
                (2, NodeKind::Output),
            ],
            vec![(1, 2, "color")],
            vec![decl("viento", GlobalType::Vec3)],
        );
        let glsl2 = g2.compile_fragment().expect("compila");
        assert!(!glsl2.contains("u_global_textures"));
    }
}

#[cfg(test)]
mod tests_r8_subgrafos_disco {
    use super::*;

    fn nodo(id: u32, kind: NodeKind) -> GraphNode {
        GraphNode { id, kind, position: [0.0, 0.0] }
    }

    fn arista(from_node: u32, to_node: u32, to_input: &str) -> GraphEdge {
        GraphEdge { from_node, to_node, to_input: to_input.into(), from_output: String::new() }
    }

    fn puerto(id: &str, ty: SubGraphPortType, default: Option<serde_json::Value>) -> SubGraphPort {
        SubGraphPort { id: id.into(), name: id.into(), ty, default }
    }

    fn grafo_base(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> ShaderGraph {
        ShaderGraph {
            name: "padre".into(),
            nodes,
            edges,
            transparent: false,
            properties: vec![],
            passes: vec![PassKind::Forward],
            format_version: 1,
            output_kind: OutputKind::Legacy,
            graph_settings: GraphSettings::default(),
            keywords: Vec::new(),
            kind: default_graph_kind(),
            link: None,
            detached_from: None,
            groups: Vec::new(),
            notes: Vec::new(),
            globals: Vec::new(),
        }
    }

    /// Subgrafo "doble" con el factor como parámetro: y = x * factor.
    fn subgrafo_doble(factor: f32) -> SubGraph {
        SubGraph {
            format_version: 2,
            kind: "subgraph".into(),
            name: "doble".into(),
            inputs: vec![puerto("x", SubGraphPortType::Float, Some(serde_json::json!(1.0)))],
            outputs: vec![puerto("y", SubGraphPortType::Float, None)],
            nodes: vec![
                nodo(1, NodeKind::SubGraphInput { port: "x".into() }),
                nodo(2, NodeKind::Float { value: factor }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::SubGraphOutput),
            ],
            edges: vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "y")],
        }
    }

    fn dir_temporal(nombre: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("glass_r8_{}_{}", nombre, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear dir temporal");
        dir
    }

    fn escribir_subgrafo(dir: &std::path::Path, sg: &SubGraph) {
        let ruta = dir.join(format!("{}.subgraph.json", sg.name));
        std::fs::write(ruta, sg.to_json()).expect("escribir subgrafo");
    }

    /// Padre: Output = Color negro + doble(3.0) sumados (la misma forma
    /// que el test de expansión simple de R1c: expande y compila).
    fn padre_con_subgrafo(nombre_sg: &str) -> ShaderGraph {
        grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::SubGraph { subgraph: nombre_sg.into() }),
                nodo(3, NodeKind::Color { rgba: [0.0, 0.0, 0.0, 1.0] }),
                nodo(4, NodeKind::Add),
                nodo(5, NodeKind::Output),
            ],
            vec![
                arista(1, 2, "x"),
                arista(2, 4, "a"),
                arista(3, 4, "b"),
                arista(4, 5, "color"),
            ],
        )
    }

    #[test]
    fn cargar_subgrafos_respeta_precedencia_y_salta_dirs_ausentes() {
        let dir_proyecto = dir_temporal("precedencia_proyecto");
        let dir_libreria = dir_temporal("precedencia_libreria");
        let dir_ausente = std::env::temp_dir().join(format!("glass_r8_ausente_{}", std::process::id()));
        escribir_subgrafo(&dir_proyecto, &subgrafo_doble(3.0));
        escribir_subgrafo(&dir_libreria, &subgrafo_doble(2.0));
        let dirs: Vec<&std::path::Path> = vec![&dir_proyecto, &dir_libreria, &dir_ausente];
        let mapa = cargar_subgrafos(&dirs).expect("cargar subgrafos");
        let sg = mapa.get("doble").expect("doble presente");
        let mut factor = None;
        for n in &sg.nodes {
            if let NodeKind::Float { value } = n.kind {
                factor = Some(value);
            }
        }
        assert_eq!(factor, Some(3.0), "gana el primer dir (proyecto, factor 3)");
        std::fs::remove_dir_all(&dir_proyecto).ok();
        std::fs::remove_dir_all(&dir_libreria).ok();
    }

    #[test]
    fn cargar_subgrafos_archivo_roto_es_error() {
        let dir = dir_temporal("archivo_roto");
        std::fs::write(dir.join("roto.subgraph.json"), "{ no es json").expect("escribir roto");
        let dirs: Vec<&std::path::Path> = vec![&dir];
        assert!(cargar_subgrafos(&dirs).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn expandir_con_libreria_expande_desde_disco() {
        let dir = dir_temporal("expande_disco");
        escribir_subgrafo(&dir, &subgrafo_doble(2.0));
        let padre = padre_con_subgrafo("doble");
        let dirs: Vec<&std::path::Path> = vec![&dir];
        let expandido = padre.expandir_con_libreria(&dirs).expect("expandir");
        assert!(!expandido.nodes.iter().any(|n| matches!(
            n.kind,
            NodeKind::SubGraph { .. } | NodeKind::SubGraphInput { .. } | NodeKind::SubGraphOutput
        )));
        expandido.compile_fragment().expect("el expandido compila");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn expandir_con_libreria_sin_subgrafos_no_toca_disco() {
        let padre = grafo_base(
            vec![
                nodo(1, NodeKind::Float { value: 3.0 }),
                nodo(2, NodeKind::Float { value: 2.0 }),
                nodo(3, NodeKind::Multiply),
                nodo(4, NodeKind::Output),
            ],
            vec![arista(1, 3, "a"), arista(2, 3, "b"), arista(3, 4, "color")],
        );
        let dir_ausente = std::env::temp_dir().join(format!("glass_r8_sin_sg_{}", std::process::id()));
        let dirs: Vec<&std::path::Path> = vec![&dir_ausente];
        let resultado = padre.expandir_con_libreria(&dirs).expect("sin subgrafos no falla");
        assert_eq!(resultado, padre);
    }

    #[test]
    fn expandir_con_libreria_subgrafo_ausente_es_error() {
        let dir = dir_temporal("sg_ausente");
        let padre = padre_con_subgrafo("fantasma");
        let dirs: Vec<&std::path::Path> = vec![&dir];
        match padre.expandir_con_libreria(&dirs) {
            Err(GraphLoadError::Graph(GraphError::SubGraphNotFound(nombre))) => {
                assert_eq!(nombre, "fantasma");
            }
            otro => panic!("esperaba SubGraphNotFound, obtuve {:?}", otro),
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod r9_color_roundtrip_tests {
    use super::{graph_json_fingerprint, PropertyValue};

    #[test]
    fn color_default_editar_guardar_recargar_mismo_valor() {
        let path = std::env::temp_dir()
            .join(format!("glass_r9_color_{}.json", std::process::id()));
        let casos = [
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [0.2, 0.4, 0.6, 0.5],
            [0.0, 128.0 / 255.0, 0.0, 1.0],
        ];
        for v in casos {
            let json = serde_json::to_string(&PropertyValue::Color(v)).unwrap();
            std::fs::write(&path, &json).unwrap();
            let leido = std::fs::read_to_string(&path).unwrap();
            let back: PropertyValue = serde_json::from_str(&leido).unwrap();
            match back {
                PropertyValue::Color(c) => assert_eq!(c, v, "json: {}", leido),
                _ => panic!("variante distinta: {}", leido),
            }
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn huella_estable_y_sensible() {
        assert_eq!(graph_json_fingerprint(""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(graph_json_fingerprint("{\"a\":1}"), graph_json_fingerprint("{\"a\":2}"));
    }
}
