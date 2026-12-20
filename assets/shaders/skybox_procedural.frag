#version 450
// Skybox procedural estilo Unity (shader integrado Skybox/Procedural,
// fileID 106): dispersión Rayleigh/Mie de la atmósfera (aproximación
// tipo NVIDIA GPU Gems que usa Unity) evaluada por píxel sobre el rayo
// de vista, con disco solar None/Simple/High Quality según _SunDisk.
// Adaptado a GLSL y a las convenciones del motor: salida lineal HDR
// (el post mapea el tono); en la ruta legacy sin post se aplica el
// mismo ACES que pbr_legacy. Los colores del material llegan lineales
// como los guarda Unity (_SkyTint/_GroundColor).
layout(location = 0) in vec2 v_ndc;
layout(location = 0) out vec4 out_color;

layout(push_constant) uniform SkyboxPush {
    vec4 right_tan;        // xyz = derecha de cámara, w = tan(fovY/2)
    vec4 up_aspect;        // xyz = arriba de cámara, w = aspecto
    vec4 fwd_exposure;     // xyz = forward de cámara, w = _Exposure
    vec4 sun_atmosphere;   // xyz = dirección HACIA el sol, w = _AtmosphereThickness
    vec4 tint_sun_size;    // rgb = _SkyTint lineal, w = _SunSize
    vec4 ground_converg;   // rgb = _GroundColor lineal, w = _SunSizeConvergence
    vec4 sun_color_disk;   // rgb = color del sol * intensidad, w = _SunDisk (0/1/2)
    vec4 params;           // x = legacy (ACES dentro), resto reservado
} u;

const vec3 K_WAVELENGTH = vec3(0.65, 0.57, 0.475);
const vec3 K_WAVELENGTH_RANGE = vec3(0.15, 0.15, 0.15);
const float K_OUTER_RADIUS = 1.025;
const float K_OUTER_RADIUS2 = K_OUTER_RADIUS * K_OUTER_RADIUS;
const float K_INNER_RADIUS = 1.0;
const float K_CAMERA_HEIGHT = 0.0001;
const float K_MIE = 0.0010;
const float K_SUN_BRIGHTNESS = 20.0;
const float K_MAX_SCATTER = 50.0;
const float K_SCALE = 1.0 / (K_OUTER_RADIUS - 1.0);
const float K_SCALE_DEPTH = 0.25;
const float K_SCALE_OVER_SCALE_DEPTH = K_SCALE / K_SCALE_DEPTH;
const float MIE_G = -0.990;
const float MIE_G2 = 0.9801;
const float SKY_GROUND_THRESHOLD = 0.02;

// Función de escala de la densidad atmosférica (aproximación de
// Chapman que usa el shader de Unity).
float atmosphere_scale(float in_cos) {
    float x = 1.0 - in_cos;
    return 0.25 * exp(-0.00287 + x * (0.459 + x * (3.83 + x * (-6.80 + x * 5.25))));
}

float rayleigh_phase(vec3 light_dir, vec3 ray) {
    float eye_cos = dot(light_dir, ray);
    return 0.75 + 0.75 * eye_cos * eye_cos;
}

float mie_phase(float eye_cos, float eye_cos2, float sun_size) {
    float temp = 1.0 + MIE_G2 - 2.0 * MIE_G * eye_cos;
    temp = pow(temp, pow(sun_size, 0.65) * 10.0);
    temp = max(temp, 1.0e-4);
    return 1.5 * ((1.0 - MIE_G2) / (2.0 + MIE_G2)) * (1.0 + eye_cos2) / temp;
}

// Forma del disco solar: Simple = mancha suave por distancia angular;
// High Quality = fase Mie enfocada por _SunSizeConvergence.
float sun_attenuation(vec3 sun_dir, vec3 eye_ray, float disk, float sun_size, float convergence) {
    if (disk < 1.5) {
        float dist = length(sun_dir - eye_ray);
        float spot = 1.0 - smoothstep(0.0, sun_size, dist);
        return spot * spot;
    }
    float focused = pow(clamp(dot(sun_dir, eye_ray), 0.0, 1.0), convergence);
    return mie_phase(-focused, focused * focused, sun_size);
}

void main() {
    float tan_half = u.right_tan.w;
    // NDC Vulkan: y crece hacia abajo en pantalla y la proyección del
    // motor invierte Y, así que el arriba de cámara entra con -ndc.y.
    vec3 eye_ray = normalize(
        u.fwd_exposure.xyz
        + u.right_tan.xyz * (v_ndc.x * tan_half * u.up_aspect.w)
        + u.up_aspect.xyz * (-v_ndc.y * tan_half));
    vec3 sun_dir = normalize(u.sun_atmosphere.xyz);
    float exposure = u.fwd_exposure.w;
    float atmosphere = u.sun_atmosphere.w;

    // El tinte modula las longitudes de onda de dispersión: Unity lo
    // pasa a gamma para interpolar de forma visualmente lineal.
    vec3 tint_gamma = pow(max(u.tint_sun_size.rgb, vec3(0.0)), vec3(1.0 / 2.2));
    vec3 wavelength = mix(
        K_WAVELENGTH - K_WAVELENGTH_RANGE,
        K_WAVELENGTH + K_WAVELENGTH_RANGE,
        vec3(1.0) - tint_gamma);
    vec3 inv_wavelength = 1.0 / pow(wavelength, vec3(4.0));

    float k_rayleigh = mix(0.0, 0.0025, pow(atmosphere, 2.5));
    float k_kr_e_sun = k_rayleigh * K_SUN_BRIGHTNESS;
    float k_kr_4pi = k_rayleigh * 4.0 * 3.14159265;
    float k_km_e_sun = K_MIE * K_SUN_BRIGHTNESS;
    float k_km_4pi = K_MIE * 4.0 * 3.14159265;

    vec3 camera_pos = vec3(0.0, K_INNER_RADIUS + K_CAMERA_HEIGHT, 0.0);
    vec3 c_in;
    vec3 c_out;

    if (eye_ray.y >= 0.0) {
        // Cielo: longitud del rayo dentro de la atmósfera y 2 muestras
        // de dispersión a lo largo de él (como el shader de Unity).
        float far = sqrt(K_OUTER_RADIUS2 + eye_ray.y * eye_ray.y - 1.0) - eye_ray.y;
        float depth = exp(K_SCALE_OVER_SCALE_DEPTH * (-K_CAMERA_HEIGHT));
        float start_angle = dot(eye_ray, camera_pos) / (K_INNER_RADIUS + K_CAMERA_HEIGHT);
        float start_offset = depth * atmosphere_scale(start_angle);
        float sample_length = far / 2.0;
        float scaled_length = sample_length * K_SCALE;
        vec3 sample_ray = eye_ray * sample_length;
        vec3 sample_point = camera_pos + sample_ray * 0.5;
        vec3 front_color = vec3(0.0);
        for (int i = 0; i < 2; i++) {
            float height = length(sample_point);
            float sample_depth = exp(K_SCALE_OVER_SCALE_DEPTH * (K_INNER_RADIUS - height));
            float light_angle = dot(sun_dir, sample_point) / height;
            float camera_angle = dot(eye_ray, sample_point) / height;
            float scatter = start_offset
                + sample_depth * (atmosphere_scale(light_angle) - atmosphere_scale(camera_angle));
            vec3 attenuate = exp(
                -clamp(scatter, 0.0, K_MAX_SCATTER) * (inv_wavelength * k_kr_4pi + k_km_4pi));
            front_color += attenuate * (sample_depth * scaled_length);
            sample_point += sample_ray;
        }
        c_in = front_color * (inv_wavelength * k_kr_e_sun);
        c_out = front_color * k_km_e_sun;
    } else {
        // Suelo: el rayo baja hasta el plano del horizonte; una sola
        // muestra, como en el shader de Unity.
        float far = (-K_CAMERA_HEIGHT) / min(-0.001, eye_ray.y);
        vec3 pos = camera_pos + far * eye_ray;
        float depth = exp((-K_CAMERA_HEIGHT) * (1.0 / K_SCALE_DEPTH));
        float camera_angle = dot(-eye_ray, pos);
        float light_angle = dot(sun_dir, pos);
        float camera_scale = atmosphere_scale(camera_angle);
        float light_scale = atmosphere_scale(light_angle);
        float camera_offset = depth * camera_scale;
        float temp = light_scale + camera_scale;
        float sample_length = far / 2.0;
        float scaled_length = sample_length * K_SCALE;
        vec3 sample_point = camera_pos + eye_ray * sample_length * 0.5;
        float height = length(sample_point);
        float sample_depth = exp(K_SCALE_OVER_SCALE_DEPTH * (K_INNER_RADIUS - height));
        float scatter = sample_depth * temp - camera_offset;
        vec3 attenuate = exp(
            -clamp(scatter, 0.0, K_MAX_SCATTER) * (inv_wavelength * k_kr_4pi + k_km_4pi));
        vec3 front_color = attenuate * (sample_depth * scaled_length);
        c_in = front_color * (inv_wavelength * k_kr_e_sun + k_km_e_sun);
        c_out = clamp(attenuate, 0.0, 1.0);
    }

    vec3 ground_color = exposure * (c_in + u.ground_converg.rgb * c_out);
    vec3 sky_color = exposure * (c_in * rayleigh_phase(sun_dir, -eye_ray));

    // Mezcla cielo/suelo en el horizonte (umbral de Unity).
    float y = -eye_ray.y / SKY_GROUND_THRESHOLD;
    vec3 col = mix(sky_color, ground_color, clamp(y, 0.0, 1.0));

    float disk = u.sun_color_disk.w;
    if (disk > 0.5 && eye_ray.y > 0.0) {
        // Intensidad estable del disco, normalizada por el color de la
        // luz como hace Unity (factores 15 HQ / 27 Simple).
        float light_intensity = clamp(length(u.sun_color_disk.rgb), 0.25, 1.0);
        vec3 sun_color = disk < 1.5
            ? 27.0 * clamp(c_out * (400.0 * K_SUN_BRIGHTNESS), 0.0, 1.0)
                * u.sun_color_disk.rgb / light_intensity
            : 15.0 * clamp(c_out, 0.0, 1.0) * u.sun_color_disk.rgb / light_intensity;
        col += sun_color * sun_attenuation(
            sun_dir, eye_ray, disk, u.tint_sun_size.w, u.ground_converg.w);
    }

    if (u.params.x > 0.5) {
        // Ruta legacy sin post: mismo ACES (×1.5) que pbr_legacy.
        col *= 1.5;
        col = clamp(
            (col * (2.51 * col + 0.03)) / (col * (2.43 * col + 0.59) + 0.14),
            0.0, 1.0);
    }
    out_color = vec4(col, 1.0);
}
