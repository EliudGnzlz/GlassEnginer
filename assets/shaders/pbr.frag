#version 450

layout(location = 0) in vec3 v_world_pos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_uv;
layout(location = 4) in vec4 v_color;
layout(location = 3) in vec2 v_uv2;

layout(location = 0) out vec4 out_color;

layout(push_constant) uniform PushConstants {
    mat4 mvp;                // 64 bytes (offset 0)
    mat4 model;              // 64 bytes (offset 64): matriz de modelo
    vec4 light_dir;          // 16 bytes (offset 128): xyz = light_dir, w = ambient
    vec4 light_color;        // 16 bytes (offset 144): xyz = color*intensidad, w = banderas del material
    vec4 material_params;    // 16 bytes (offset 160): x = metallic, y = roughness, z = ao, w = has_sun
    vec4 object_color;       // 16 bytes (offset 176): rgb = albedo, a = opacity
    vec4 camera_pos;         // 16 bytes (offset 192): xyz = posición de cámara en mundo, w = alpha cutoff
    vec4 lm_params;          // x = índice de la entidad en el UBO del lightmap (-1 = sin bake), y = tamaño del atlas en px, z = normal_scale, w = occlusion_strength
    vec4 emissive;           // 16 bytes (offset 224): rgb = color emisivo, w = intensidad
    vec4 uv_transform;       // 16 bytes (offset 240): xy = tiling, zw = offset
} u_push;

// Textura base (baseColor) del material glTF. Cuando la entidad no tiene
// textura, el motor enlaza una textura blanca 1x1 y el resultado es el
// color plano de siempre.
layout(set = 0, binding = 0) uniform sampler2D base_color_tex;

// Mapas de superficie del material PBR (set 7). El motor enlaza siempre
// todas las ranuras: normal plana (128,128,255) y blancas para el resto
// cuando el material no trae el mapa correspondiente. Por eso se muestrean
// sin ramas.
layout(set = 7, binding = 0) uniform sampler2D normal_tex;
layout(set = 7, binding = 1) uniform sampler2D mr_tex;
layout(set = 7, binding = 2) uniform sampler2D occlusion_tex;
layout(set = 7, binding = 3) uniform sampler2D emissive_tex;

// Mapa de sombras del sol (CSM, bloque de gráficos): UBO de frame con las
// VP ortográficas de las 4 cascadas y un sampler de COMPARACIÓN sobre el
// array (el hardware filtra la comparación: un tap devuelve ya el factor
// de luz en ese téxel). El detalle por cascada va en el propio bloque.
layout(set = 2, binding = 0) uniform ShadowUbo {
    // Layout espejo del UBO de Rust (repr(C), 432 B): no reordenar.
    //  0: mat4[4] (256 B)  -> matrices de luz por cascada
    // 256: vec4[4]  (64 B) -> por cascada: x = 1/tamaño de capa, y = bias
    //                         de normal en mundo, z = fin del tramo, w = radio
    // 320: vec4 (misc)     -> x = distancia D, y = inicio del fade (0,9*D),
    //                         z = activa (1/0), w = bias de profundidad
    // 336: vec4 (cam_dir)  -> xyz = dirección de la cámara activa
    // 352/368: niebla, 384/400/416: ambiente (sin cambios)
    mat4 light_vp[4];
    vec4 cascade_data[4];
    vec4 misc;
    vec4 cam_dir;
    // Niebla (Fase 2): rgb = color, w = inicio; en fog_far_mode:
    // x = distancia total, y = 1 si activa.
    vec4 fog_color_dist;
    vec4 fog_far_mode;
    // G1 Ambiente de escena: colores lineales del gradient (w sin uso).
    vec4 ambient_sky;
    vec4 ambient_equator;
    vec4 ambient_ground;
} u_shadow;
layout(set = 2, binding = 1) uniform sampler2DArrayShadow shadow_map;

// Luces puntuales del frame (bloque de iluminación): hasta 8 luces
// Point con el mismo BRDF que la direccional. Sin sombras en esta v1.
// count = 0 deja el resultado idéntico al anterior a este bloque.
layout(set = 3, binding = 0, std140) uniform PointLights {
    vec4 pos_range[8];        // xyz = posición mundo, w = rango
    vec4 color_intensity[8];  // xyz = color, w = intensidad
    vec4 shadow[8];           // Fase 2: x = cubo o -1, y = lejos, z = bias, w = cerca
    vec4 dir_cos[8];          // Spot: xyz = dirección, w = cos(exterior); Área: xyz = normal, w = ancho
    vec4 cone[8];             // Spot: x = cos(interior), y = 1 si Spot; Área: x = alto, z = 1 si Área
    uint count;               // nº de luces válidas [0..8]
    uint _pad0;
    uint _pad1;
    uint _pad2;
} u_point_lights;

// Atlas de sombras puntuales (Fase 2): 4 cubos compartidos; el índice
// de cubo de cada luz va en u_point_lights.shadow[i].x (-1 = sin sombra).
layout(set = 2, binding = 2) uniform samplerCubeArray u_point_shadow_cubes;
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
    // La profundidad guardada en una cara del cubo es la de la proyección
    // en perspectiva de ESA cara: depende de la coordenada del fragmento
    // sobre el eje dominante de la dirección (la distancia «planar» al
    // plano de la cara), no de la distancia euclídea a la luz. Comparar
    // contra la euclídea hacía que todo fragmento fuera del centro de su
    // cara se creyera tapado por su propia superficie (la luz puntual con
    // sombra no iluminaba nada salvo el punto justo bajo la luz).
    vec3 adir = abs(dir);
    float eje = max(adir.x, max(adir.y, adir.z));
    float current = sh.y * (eje - sh.w) / ((sh.y - sh.w) * eje);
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

// Lightmap horneado (bake): atlas con la luz estática ya quemada y,
// por entidad, los sub-rects de sus 6 grupos (eje, signo). El índice
// de la entidad llega en lm_params.x; cada grupo ocupa una ranura
// entidad*6 + eje*2 + signo. rect: xy = uv mínimo, zw = tamaño uv.
// bounds: xy = mínimo 2D de mundo, zw = extensión 2D de mundo.
// Grupo ausente: todo ceros.
// Atlas como texture array: capa 0 = bake propio; importado =
// una capa por atlas de LightmapSettings (lightmapIndex).
layout(set = 4, binding = 0) uniform sampler2DArray lm_tex;
// SSBO std430 (8192 entidades x 6 ranuras; el UBO de 64 dejaba
// fuera los renderers horneados de una escena Unity real).
layout(set = 5, binding = 0, std430) readonly buffer LmData {
    vec4 rect[49152];
    vec4 bounds[49152];
} u_lm;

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

const float PI = 3.14159265359;

// Normal Distribution Function (GGX / Trowbridge-Reitz)
// Set 6 (IBL de skybox): cubemap de entorno precocinado en CPU
// (gradiente hemisférico + disco solar) con mips por rugosidad.
// u_ibl.params: x = intensidad, y = mip máximo, z = 1 si hay entorno,
// w = 1 si el difuso IBL sustituye al ambiente (0 con ambiente de escena).
layout(set = 6, binding = 0) uniform samplerCube ibl_cube;
layout(set = 6, binding = 1, std140) uniform IblParams {
    vec4 params;
} u_ibl;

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

// Perturbación de la normal por mapa (marco cotangente por derivadas).
// Construye T y B a partir de dFdx/dFdy de la posición de mundo y de la
// UV base, sin tangentes de vértice. Si la UV es degenerada (determinante
// de las derivadas ~0) o la normal geométrica degenerada, devuelve la
// normal intacta: nada de NaN ni de división por cero.
vec3 perturb_normal(vec3 N, vec2 uv, vec3 world_pos, vec3 n_texel) {
    vec3 dp1 = dFdx(world_pos);
    vec3 dp2 = dFdy(world_pos);
    vec2 duv1 = dFdx(uv);
    vec2 duv2 = dFdy(uv);

    // Resolver T y B en el sistema (dp1, dp2) = (duv1, duv2) * (T, B)
    float det = duv1.x * duv2.y - duv1.y * duv2.x;
    if (abs(det) < 1e-8) return N;

    vec3 T = (dp1 * duv2.y - dp2 * duv1.y) / det;
    vec3 B = (dp2 * duv1.x - dp1 * duv2.x) / det;

    // Si la normal es paralela a la superficie (proyección casi nula),
    // el marco no es fiable: normal intacta.
    float t_len = length(T);
    float b_len = length(B);
    if (t_len < 1e-8 || b_len < 1e-8) return N;
    T /= t_len;
    B /= b_len;

    // Reortogonalizar contra la normal geométrica y completar el marco
    // para que sea dextrógiro respecto a N.
    T = normalize(T - N * dot(N, T));
    vec3 B_fix = cross(N, T) * (dot(cross(B, N), T) < 0.0 ? -1.0 : 1.0);

    vec3 n = n_texel;                 // ya viene en [-1,1] y con la escala xy aplicada
    vec3 pert = T * n.x + B_fix * n.y + N * n.z;
    float p_len = length(pert);
    if (p_len < 1e-8) return N;
    return pert / p_len;
}

// UV del lightmap para este fragmento: la cara se deduce de la
// normal geométrica (derivadas de la posición de mundo, como hace
// el horneado por caras) y la posición se proyecta en su plano.
// Devuelve false si la entidad no tiene grupo para esa cara.
bool lm_uv(out vec3 uv_out) {
    int idx = int(u_push.lm_params.x + 0.5);
    if (idx < 0) return false;
    // Lightmap importado (Unity): lm_params.y < 0 marca el modo y
    // rect[idx*6] guarda lightmapST; uv_atlas = uv2*xy + zw, como
    // Renderer.lightmapScaleOffset sobre Mesh.uv2.
    if (u_push.lm_params.y < 0.0) {
        vec4 st = u_lm.rect[idx * 6];
        float capa = u_lm.rect[idx * 6 + 1].x;
        uv_out = vec3(v_uv2 * st.xy + st.zw, capa);
        return true;
    }
    vec3 fn = normalize(cross(dFdx(v_world_pos), dFdy(v_world_pos)));
    vec3 afn = abs(fn);
    int axis = 0;
    if (afn.y > afn.x && afn.y > afn.z) axis = 1;
    else if (afn.z > afn.x && afn.z > afn.y) axis = 2;
    int slot = idx * 6 + axis * 2 + (fn[axis] < 0.0 ? 1 : 0);
    vec4 r = u_lm.rect[slot];
    vec4 b = u_lm.bounds[slot];
    if (r.z <= 0.0 || b.z <= 0.0 || b.w <= 0.0) return false;
    vec2 proj;
    if (axis == 0) proj = v_world_pos.zy;
    else if (axis == 1) proj = v_world_pos.xz;
    else proj = v_world_pos.xy;
    vec2 t = clamp((proj - b.xy) / b.zw, 0.0, 1.0);
    float atlas = max(u_push.lm_params.y, 1.0);
    vec2 size_px = r.zw * atlas;
    vec2 local_px = 0.5 + t * (size_px - 1.0);
    uv_out = vec3(r.xy + local_px / atlas, 0.0);
    return true;
}

void main() {
    // Banderas del material: entero 0..31 transportado como float exacto.
    // bit 1 = sombras, bit 2 = especular, bit 4 = entorno, bit 8 = preservar
    // especular por alfa, bit 16 = recorte alfa.
    int banderas = int(u_push.light_color.w + 0.5);
    bool recibe_sombras = (banderas & 1) != 0;
    bool tiene_especular = (banderas & 2) != 0;
    bool tiene_entorno = (banderas & 4) != 0;
    bool preservar_especular = (banderas & 8) != 0;
    bool recorte_alfa = (banderas & 16) != 0;
    bool color_vertice = (banderas & 32) != 0;

    vec2 uv_base = v_uv * u_push.uv_transform.xy + u_push.uv_transform.zw;

    // Muestreo único de la base: texel completo en vec4, del que salen
    // el albedo y el alfa final.
    vec4 base_tex = texture(base_color_tex, uv_base);
    vec4 tinte_vertice = color_vertice ? v_color : vec4(1.0);
    vec3 albedo = u_push.object_color.rgb * base_tex.rgb * tinte_vertice.rgb;
    float alfa_final = u_push.object_color.a * base_tex.a * tinte_vertice.a;

    // Mapas de superficie del set 7: siempre se muestrean (el motor enlaza
    // neutros cuando el material no trae el mapa).
    vec4 mapa_normal = texture(normal_tex, uv_base);
    vec4 mapa_mr = texture(mr_tex, uv_base);
    vec4 mapa_occ = texture(occlusion_tex, uv_base);
    vec4 mapa_emisivo = texture(emissive_tex, uv_base);

    // Recorte alfa: descarta antes de cualquier cálculo de iluminación.
    if (recorte_alfa && (base_tex.a * u_push.object_color.a < u_push.camera_pos.w)) {
        discard;
    }

    float metallic = clamp(u_push.material_params.x, 0.0, 1.0);
    float roughness = clamp(u_push.material_params.y, 0.05, 1.0);
    float ao = clamp(u_push.material_params.z, 0.0, 1.0);
    float has_sun = u_push.material_params.w;

    // MR: los escalares se modulan por el mapa antes del clamp final
    // (canales glTF: G = roughness, B = metallic).
    roughness = clamp(roughness * mapa_mr.g, 0.05, 1.0);
    metallic = clamp(metallic * mapa_mr.b, 0.0, 1.0);

    // Oclusión glTF: el escalar se mezcla con el canal del mapa según
    // occlusion_strength (lm_params.w).
    ao = clamp(ao * (1.0 + u_push.lm_params.w * (mapa_occ.r - 1.0)), 0.0, 1.0);

    vec3 N = normalize(v_normal);

    // Normal perturbada: el mapa siempre se muestrea; con el texel plano
    // (≈(0.004,0.004,1)) la normal queda prácticamente intacta.
    vec3 tn = mapa_normal.rgb * 2.0 - 1.0;
    tn.xy *= u_push.lm_params.z;      // normal_scale
    // Sin relieve real no se perturba: el texel plano de respaldo
    // (128,128,255) decodifica a (0.004,0.004,1) y su inclinación de
    // ~0.3° movería los brillos GGX de los materiales SIN mapa de
    // normales, rompiendo la paridad con el render previo a M2. Por
    // debajo de ~1° de inclinación el relieve es invisible: se salta.
    if (dot(tn.xy, tn.xy) > 0.0004) {
        N = perturb_normal(N, uv_base, v_world_pos, tn);
    }

    vec3 L = normalize(u_push.light_dir.xyz);
    // Vector de vista real: desde la superficie hacia la cámara. Antes era una
    // constante (0,0,1), así que el término especular no dependía del punto de
    // vista y los reflejos no se movían al orbitar.
    vec3 V = normalize(u_push.camera_pos.xyz - v_world_pos);
    vec3 H = normalize(V + L);

    // Reflectancia base al 0% de ángulo
    vec3 F0 = vec3(0.04);
    F0 = mix(F0, albedo, metallic);

    // Ecuación de reflectancia Cook-Torrance
    float NDF = DistributionGGX(N, H, roughness);
    float G = GeometrySmith(N, V, L, roughness);
    vec3 F = fresnelSchlick(max(dot(H, V), 0.0), F0);

    vec3 numerator = NDF * G * F;
    float denominator = 4.0 * max(dot(N, V), 0.0) * max(dot(N, L), 0.0) + 0.0001;
    vec3 specular = numerator / denominator;

    // Conservación de energía
    vec3 kS = F;
    vec3 kD = vec3(1.0) - kS;
    kD *= (1.0 - metallic);

    float NdotL = max(dot(N, L), 0.0);

    // Factor especular común: 0 si el material no tiene especular; con la
    // bandera de preservar se compensa por el alfa para no perder brillo.
    float espec_factor = (tiene_especular ? 1.0 : 0.0)
        * (preservar_especular ? 1.0 / max(alfa_final, 0.05) : 1.0);

    // Iluminación directa solar
    vec3 radiance = u_push.light_color.rgb * has_sun;
    vec3 Lo = (kD * albedo + specular * espec_factor) * radiance * NdotL;
    // La sombra del sol atenúa SOLO la luz directa: el ambiente
    // hemisférico sigue llegando (es luz rebotada/difusa del cielo).
    // Sin la bandera de sombras el factor vale 1.0 (ni se evalúa).
    float sun_shadow = recibe_sombras ? shadow_factor(v_world_pos, N) : 1.0;
    float shadow_f = sun_shadow * has_sun + (1.0 - has_sun);
    Lo *= shadow_f;

    // Iluminación ambiental hemisférica ponderada por AO: las caras
    // hacia el cielo reciben más ambiente (con un tinte frío) que las
    // que miran al suelo (tinte cálido y menor factor). Antes el
    // ambiente era plano — el mismo para todas las caras — y las caras
    // en sombra salían casi tan brillantes como las iluminadas: la
    // escena se veía lavada y sin volumen.
    // G1: ambiente de escena, gradient de 3 paradas tipo URP (cielo /
    // ecuador / suelo). Colores lineales desde el UBO de frame (set 2);
    // la intensidad sigue en light_dir.w.
    float ambient_intensity = u_push.light_dir.w;
    float amb_ny = clamp(N.y, -1.0, 1.0);
    vec3 amb_pole = (amb_ny >= 0.0) ? u_shadow.ambient_sky.rgb : u_shadow.ambient_ground.rgb;
    vec3 ambient_color = mix(u_shadow.ambient_equator.rgb, amb_pole, abs(amb_ny));
    vec3 ambient = ambient_color * ambient_intensity * albedo * ao;

    // IBL (set 6): con entorno válido, el difuso ambiental sale del
    // cubemap del cielo (su mip más borroso) en vez del hemisférico.
    // La bandera de entorno (bit 4) decide si el IBL difuso se aplica;
    // params.w=0 (ambiente explícito de escena) lo apaga y manda el
    // gradient de la escena (el especular IBL se mantiene).
    if (tiene_entorno && u_ibl.params.z > 0.5 && u_ibl.params.w > 0.5) {
        vec3 env_diff = textureLod(ibl_cube, N, u_ibl.params.y).rgb;
        vec3 F_env_d = fresnelSchlick(max(dot(N, V), 0.0), F0);
        ambient = (vec3(1.0) - F_env_d) * (1.0 - metallic) * albedo
            * env_diff * u_ibl.params.x * ao;
    }

        // --- Puntuales: mismo BRDF Cook-Torrance que la direccional ---------
    // Atenuación: corte suave a 0 en el rango y caída 1/d², coherente
    // con el tono físico del PBR y sin borde duro.
    // Con sombra: hasta 4 puntuales la proyectan (atlas de cubos).
    vec3 Lo_points = vec3(0.0);
    for (int i = 0; i < int(u_point_lights.count); ++i) {
        vec3 to_light = u_point_lights.pos_range[i].xyz - v_world_pos;
        float d = length(to_light);
        float range = max(u_point_lights.pos_range[i].w, 0.0001);
                // Luz de área (D2): rectángulo centrado en la posición de la
        // luz, normal = dir_cos.xyz (el -Z mundo de la entidad),
        // ancho = dir_cos.w, alto = cone.x (cone.z = 1 marca Área).
        // El emisor es el punto más cercano del rectángulo al fragmento
        // y el rectángulo solo emite por su cara frontal (forma_area).
        // El eje ancho se reconstruye horizontal (mundo XZ) a partir de
        // la normal: la inclinación de la luz sí se respeta (vía la
        // normal), pero su giro propio alrededor de la normal no se
        // traslada al rectángulo (limitación v1). La sombra, si la hay,
        // se muestrea desde el centro como en la puntual.
        float forma_area = 1.0;
        if (u_point_lights.cone[i].z > 0.5) {
            vec3 n_area = u_point_lights.dir_cos[i].xyz;
            vec3 eje_ancho = (abs(n_area.y) > 0.999)
                ? vec3(1.0, 0.0, 0.0)
                : normalize(cross(vec3(0.0, 1.0, 0.0), n_area));
            vec3 eje_alto = cross(n_area, eje_ancho);
            vec3 rel = v_world_pos - u_point_lights.pos_range[i].xyz;
            float ca = clamp(dot(rel, eje_ancho),
                -0.5 * u_point_lights.dir_cos[i].w,
                 0.5 * u_point_lights.dir_cos[i].w);
            float cb = clamp(dot(rel, eje_alto),
                -0.5 * u_point_lights.cone[i].x,
                 0.5 * u_point_lights.cone[i].x);
            vec3 q = u_point_lights.pos_range[i].xyz
                + eje_ancho * ca + eje_alto * cb;
            vec3 to_q = q - v_world_pos;
            float dq = length(to_q);
            forma_area = max(dot(n_area, -to_q / max(dq, 0.0001)), 0.0);
            if (forma_area <= 0.0) continue;
            to_light = to_q;
            d = dq;
        }
        if (d >= range) continue;

        vec3 Lp = to_light / max(d, 0.0001);
        float atten;
        if (u_point_lights.cone[i].z > 0.5) {
            // Luz de área: la irradiancia escala con el ángulo sólido
            // que subtiende el rectángulo (emisor difuso), no con 1/d²:
            // un rectángulo grande y cercano ilumina mucho más que un
            // punto de la misma intensidad, y el charco sale alargado
            // según ancho × alto. El corte suave a 0 en el rango es el
            // mismo de la puntual. `forma_area` (coseno de emisión) se
            // aplica abajo, una sola vez.
            float area_rect = u_point_lights.dir_cos[i].w * u_point_lights.cone[i].x;
            float corte = clamp(1.0 - pow(d / range, 4.0), 0.0, 1.0);
            atten = area_rect / (3.14159265 * (d * d + area_rect / 3.14159265));
            atten *= corte * corte;
        } else {
            // Semántica Unity clásico: la caída depende de d/range,
            // sin divisor físico 1/d² (Intensidad 1 alumbra a 8,7 m
            // con rango 20; con candelas harían falta decenas).
            atten = clamp(1.0 - pow(d / range, 4.0), 0.0, 1.0);
            atten *= atten;
        }

        vec3 Hp = normalize(V + Lp);
        vec3 Fp = fresnelSchlick(max(dot(Hp, V), 0.0), F0);

        float NDFp = DistributionGGX(N, Hp, roughness);
        float Gp = GeometrySmith(N, V, Lp, roughness);
        vec3 specular_p = (NDFp * Gp * Fp) /
            (4.0 * max(dot(N, V), 0.0) * max(dot(N, Lp), 0.0) + 0.0001);
        // El especular de cada puntual pasa por el mismo factor común.
        specular_p *= espec_factor;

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
        radiance_p *= forma_area;
        // Sin la bandera de sombras no se evalúa la sombra puntual (vale 1.0).
        if (recibe_sombras) {
            radiance_p *= point_shadow_factor(i);
        }

        Lo_points += (kDp * albedo + specular_p) * radiance_p * NdotLp;
    }

    // Bake: si esta entidad tiene lightmap, su difuso del sol y su
    // ambiente son los horneados (el atlas ya trae ambiente + sol con
    // oclusión); el especular del sol y las puntuales siguen vivos.
    vec3 lm_uv_v;
    if (lm_uv(lm_uv_v)) {
        vec3 baked = texture(lm_tex, lm_uv_v).rgb;
        // La rama horneada reutiliza specular: el factor común va incluido
        // dentro de la variable para que ambas ramas compongan igual.
        specular *= espec_factor;
        Lo = specular * radiance * NdotL * shadow_f;
        ambient = kD * albedo * baked;
    }

    // IBL especular: la reflexión se muestrea al mip según la
    // rugosidad (aproximación de Karis sin LUT de BRDF) con el
    // Fresnel atenuado por la rugosidad. Sobrevive al bake: una
    // escena horneada sigue reflejando el cielo vivo.
    vec3 Lo_env = vec3(0.0);
    if (tiene_entorno && u_ibl.params.z > 0.5) {
        vec3 R = reflect(-V, N);
        vec3 env_spec = textureLod(ibl_cube, R, roughness * u_ibl.params.y).rgb;
        float ndv = max(dot(N, V), 0.0);
        vec3 F_env = F0 + (max(vec3(1.0 - roughness), F0) - F0) * pow(1.0 - ndv, 5.0);
        // El IBL especular también pasa por el factor común.
        Lo_env = env_spec * F_env * u_ibl.params.x * espec_factor;
    }

    // Lo_points NO se gatea con has_sun: Spot/Point/Area alumbran
    // también sin direccional (has_sun solo gatea el término de sol).
    vec3 final_color = ambient + Lo + Lo_env + Lo_points
        + u_push.emissive.rgb * mapa_emisivo.rgb * u_push.emissive.w;

    // Niebla analítica lineal (Fase 2): mezcla hacia el color de niebla
    // entre la distancia de inicio y la total, con la distancia al ojo.
    if (u_shadow.fog_far_mode.y > 0.5) {
        float fog_dist = length(u_push.camera_pos.xyz - v_world_pos);
        float fog_f = clamp(
            (fog_dist - u_shadow.fog_color_dist.w)
                / max(u_shadow.fog_far_mode.x - u_shadow.fog_color_dist.w, 0.001),
            0.0, 1.0);
        final_color = mix(final_color, u_shadow.fog_color_dist.rgb, fog_f);
    }

    // SIN mapeo de tono en este shader (camino con post-procesado): la
    // escena se escribe LINEAL y sin comprimir en el objetivo HDR
    // (R16G16B16A16_SFLOAT) y el ACES — con la exposición 1,5 de siempre —
    // vive en la pasada final (post_final.frag), DESPUÉS de sumar el
    // bloom. La gamma sigue siendo única y la hace la presentación
    // (swapchain *_SRGB) aguas abajo de la pasada final, como siempre.
    // El gemelo con ACES dentro es pbr_legacy.frag (post desactivado).
    out_color = vec4(final_color, alfa_final);
}
