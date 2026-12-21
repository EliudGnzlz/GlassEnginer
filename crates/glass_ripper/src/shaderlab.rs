//! Parser mínimo de ShaderLab (Unity BIRP/URP): solo el estado de
//! superficie del primer pase — `Tags { Queue }`, `Blend`,
//! `BlendOp`, `ColorMask`, `ZWrite`, `ZTest`, `Cull`, bloque
//! `Stencil { … }` y defaults de `Properties` — que es lo que el
//! renderer puede honrar como capacidad general. El código HLSL/CG
//! no se traduce: el sombreado se clasifica `pbr` (surface shader /
//! Standard) o `unlit` (fragmento propio sin iluminación) y el
//! material se convierte por propiedades convencionales.
//!
//! Referencia: docs de Unity «ShaderLab: Stencil» (Ref/ReadMask/
//! WriteMask 0–255, Comp/Pass/Fail/ZFail, defaults Always/Keep y
//! máscaras 255) y «ShaderLab: Blending / Culling & Depth Testing»
//! (Blend Off por defecto, Cull Back, ZWrite On, ZTest LEqual).
//! Los valores `[_Propiedad]` se conservan tal cual y los resuelve
//! el conversor de materiales contra `m_SavedProperties`.

use std::collections::HashMap;

/// Estado ShaderLab de un `.shader`, sin resolver `[_Prop]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShaderLab {
    pub nombre: String,
    pub queue: Option<i32>,
    pub render_type: String,
    /// "pbr" | "unlit"
    pub shading: String,
    pub vertex_color: bool,
    pub blend_src: String,
    pub blend_dst: String,
    pub blend_src_alpha: String,
    pub blend_dst_alpha: String,
    pub blend_op: String,
    pub blend_op_alpha: String,
    pub color_mask: String,
    pub depth_write: String,
    pub depth_test: String,
    pub cull: String,
    pub stencil: Option<StencilLab>,
    /// Defaults numéricos de Properties (Int/Float/Range).
    pub defaults_num: HashMap<String, f32>,
    /// Defaults de color de Properties.
    pub defaults_color: HashMap<String, [f32; 4]>,
    /// Propiedades de textura declaradas, en orden.
    pub texturas: Vec<String>,
    /// Propiedades de color declaradas, en orden.
    pub colores: Vec<String>,
    /// Pases `Pass {}` del primer SubShader (surface shaders: 0).
    pub pases: usize,
    pub es_surface: bool,
    /// Modo alpha del `#pragma surface`: "" | "fade" | "blend" |
    /// "premul" (alpha/auto ya resuelto según el modelo de luz).
    pub alpha_mode: String,
    /// Hubo comando `ZWrite` explícito (sin él, un surface
    /// transparente de Unity genera ZWrite Off).
    pub depth_write_explicito: bool,
    /// Propiedad de color que el `surf` asigna a `o.Albedo`
    /// (p. ej. `_GlassColor`): manda sobre el `_Color` convencional.
    pub surf_albedo: String,
    /// Propiedad cuyo `.a` el `surf` asigna a `o.Alpha`.
    pub surf_alpha: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StencilLab {
    pub ref_: String,
    pub read_mask: String,
    pub write_mask: String,
    pub comp: String,
    pub pass: String,
    pub fail: String,
    pub zfail: String,
    pub comp_front: String,
    pub pass_front: String,
    pub fail_front: String,
    pub zfail_front: String,
    pub comp_back: String,
    pub pass_back: String,
    pub fail_back: String,
    pub zfail_back: String,
}

/// Cola numérica de un tag Queue de Unity: nombres conocidos
/// (Background 1000, Geometry 2000, AlphaTest 2450, GeometryLast
/// 2500, Transparent 3000, Overlay 4000) con `+n`/`-n`, o número.
pub fn queue_numerica(tag: &str) -> Option<i32> {
    let tag = tag.trim();
    if let Ok(n) = tag.parse::<i32>() {
        return Some(n);
    }
    let (nombre, resto) = match tag.find(['+', '-']) {
        Some(i) if i > 0 => (&tag[..i], &tag[i..]),
        _ => (tag, ""),
    };
    let base = match nombre.trim() {
        "Background" => 1000,
        "Geometry" => 2000,
        "AlphaTest" => 2450,
        "GeometryLast" => 2500,
        "Transparent" => 3000,
        "Overlay" => 4000,
        _ => return None,
    };
    let delta: i32 = if resto.is_empty() {
        0
    } else {
        resto.parse().ok()?
    };
    Some(base + delta)
}

fn sin_comentarios(texto: &str) -> String {
    // Fuera el bloque de datos de Amplify y los comentarios de línea
    // (los comandos que buscamos nunca viven ahí).
    let texto = match texto.find("/*ASEBEGIN") {
        Some(i) => &texto[..i],
        None => texto,
    };
    texto
        .lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Bloque `{ … }` que sigue a la primera aparición de `clave`.
fn bloque<'a>(texto: &'a str, clave: &str) -> Option<&'a str> {
    let i = texto.find(clave)? + clave.len();
    let resto = &texto[i..];
    let ini = resto.find('{')?;
    let mut prof = 0i32;
    for (j, c) in resto[ini..].char_indices() {
        match c {
            '{' => prof += 1,
            '}' => {
                prof -= 1;
                if prof == 0 {
                    return Some(&resto[ini + 1..ini + j]);
                }
            }
            _ => {}
        }
    }
    None
}

fn tokens(linea: &str) -> Vec<String> {
    linea
        .replace(['{', '}', ','], " ")
        .split_whitespace()
        .map(|t| t.trim_matches('"').to_string())
        .collect()
}

fn aplicar_comando(estado: &mut ShaderLab, linea: &str) {
    let t = tokens(linea);
    if t.is_empty() {
        return;
    }
    match t[0].as_str() {
        "Blend" if t.len() >= 2 => {
            if t[1].eq_ignore_ascii_case("off") {
                estado.blend_src.clear();
                estado.blend_dst.clear();
                estado.blend_src_alpha.clear();
                estado.blend_dst_alpha.clear();
            } else if t.len() >= 3 {
                estado.blend_src = t[1].clone();
                estado.blend_dst = t[2].clone();
                if t.len() >= 5 {
                    estado.blend_src_alpha = t[3].clone();
                    estado.blend_dst_alpha = t[4].clone();
                }
            }
        }
        "BlendOp" if t.len() >= 2 => {
            estado.blend_op = t[1].clone();
            if t.len() >= 3 {
                estado.blend_op_alpha = t[2].clone();
            }
        }
        "ColorMask" if t.len() >= 2 => estado.color_mask = t[1].clone(),
        "ZWrite" if t.len() >= 2 => { estado.depth_write = t[1].clone(); estado.depth_write_explicito = true; }
        "ZTest" if t.len() >= 2 => estado.depth_test = t[1].clone(),
        "Cull" if t.len() >= 2 => estado.cull = t[1].clone(),
        _ => {}
    }
}

/// Aplica comandos aunque compartan línea con llaves u otros
/// comandos: se trocea por palabra clave conocida.
fn aplicar_comandos(estado: &mut ShaderLab, texto: &str) {
    const CLAVES: [&str; 6] = ["BlendOp", "Blend", "ColorMask", "ZWrite", "ZTest", "Cull"];
    for linea in texto.lines() {
        let mut resto = linea;
        loop {
            let mut mejor: Option<(usize, &str)> = None;
            for clave in CLAVES {
                if let Some(i) = resto.find(clave) {
                    if mejor.is_none_or(|(j, _)| i < j) {
                        mejor = Some((i, clave));
                    }
                }
            }
            let Some((i, _)) = mejor else { break };
            let desde = &resto[i..];
            // Hasta la siguiente clave o el fin de línea.
            let mut fin = desde.len();
            for clave in CLAVES {
                if let Some(j) = desde[1..].find(clave) {
                    fin = fin.min(j + 1);
                }
            }
            aplicar_comando(estado, &desde[..fin]);
            if fin >= desde.len() {
                break;
            }
            resto = &desde[fin..];
        }
    }
}

fn aplicar_stencil(texto: &str, estado: &mut ShaderLab) {
    // Cada bloque Stencil pisa al anterior (SubShader y luego Pass).
    let mut resto = texto;
    while let Some(i) = resto.find("Stencil") {
        let despues = &resto[i + "Stencil".len()..];
        let texto_bloque = format!("Stencil{despues}");
        let Some(cuerpo) = bloque(&texto_bloque, "Stencil") else {
            break;
        };
        let mut st = estado.stencil.clone().unwrap_or_default();
        // Comandos de stencil aunque compartan línea.
        let cuerpo_troceado = cuerpo
            .replace("CompFront", "\nCompFront")
            .replace("PassFront", "\nPassFront")
            .replace("FailFront", "\nFailFront")
            .replace("ZFailFront", "\nZFailFront")
            .replace("CompBack", "\nCompBack")
            .replace("PassBack", "\nPassBack")
            .replace("FailBack", "\nFailBack")
            .replace("ZFailBack", "\nZFailBack")
            .replace("ReadMask", "\nReadMask")
            .replace("WriteMask", "\nWriteMask")
            .replace("ZFail", "\nZFail")
            .replace("Comp", "\nComp")
            .replace("Pass", "\nPass")
            .replace("Fail", "\nFail")
            .replace("Ref", "\nRef");
        for linea in cuerpo_troceado.lines() {
            let t = tokens(linea);
            if t.len() < 2 {
                continue;
            }
            match t[0].as_str() {
                "Ref" => st.ref_ = t[1].clone(),
                "ReadMask" => st.read_mask = t[1].clone(),
                "WriteMask" => st.write_mask = t[1].clone(),
                "Comp" => st.comp = t[1].clone(),
                "Pass" => st.pass = t[1].clone(),
                "Fail" => st.fail = t[1].clone(),
                "ZFail" => st.zfail = t[1].clone(),
                "CompFront" => st.comp_front = t[1].clone(),
                "PassFront" => st.pass_front = t[1].clone(),
                "FailFront" => st.fail_front = t[1].clone(),
                "ZFailFront" => st.zfail_front = t[1].clone(),
                "CompBack" => st.comp_back = t[1].clone(),
                "PassBack" => st.pass_back = t[1].clone(),
                "FailBack" => st.fail_back = t[1].clone(),
                "ZFailBack" => st.zfail_back = t[1].clone(),
                _ => {}
            }
        }
        estado.stencil = Some(st);
        resto = despues;
    }
}

fn parsear_properties(texto: &str, estado: &mut ShaderLab) {
    let Some(cuerpo) = bloque(texto, "Properties") else {
        return;
    };
    for linea in cuerpo.lines() {
        let linea = linea.trim();
        // _Nombre("Etiqueta", Tipo) = default
        let Some(abre) = linea.find('(') else { continue };
        let nombre = linea[..abre].trim().trim_start_matches('[');
        let nombre = nombre.rsplit(']').next().unwrap_or(nombre).trim();
        if !nombre.starts_with('_') {
            continue;
        }
        let Some(igual) = linea.rfind('=') else { continue };
        let tipo = &linea[abre..igual];
        let defecto = linea[igual + 1..].trim();
        if tipo.contains("2D") || tipo.contains("Cube") || tipo.contains("3D") {
            estado.texturas.push(nombre.to_string());
        } else if tipo.contains("Color") || tipo.contains("Vector") {
            estado.colores.push(nombre.to_string());
            let nums: Vec<f32> = defecto
                .trim_matches(['(', ')'])
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            if nums.len() >= 3 {
                estado.defaults_color.insert(
                    nombre.to_string(),
                    [nums[0], nums[1], nums[2], *nums.get(3).unwrap_or(&1.0)],
                );
            }
        } else if let Ok(n) = defecto.parse::<f32>() {
            estado.defaults_num.insert(nombre.to_string(), n);
        }
    }
}

/// Parsea el estado de superficie de un `.shader`. None si no parece
/// ShaderLab (sin `Shader "…"` ni SubShader).
pub fn parsear_shaderlab(texto: &str) -> Option<ShaderLab> {
    let limpio = sin_comentarios(texto);
    if !limpio.contains("SubShader") {
        return None;
    }
    let mut estado = ShaderLab {
        shading: "pbr".into(),
        blend_op: "Add".into(),
        blend_op_alpha: "Add".into(),
        color_mask: "RGBA".into(),
        depth_write: "On".into(),
        depth_test: "LEqual".into(),
        cull: "Back".into(),
        ..Default::default()
    };
    if let Some(i) = limpio.find("Shader \"") {
        let resto = &limpio[i + 8..];
        if let Some(j) = resto.find('"') {
            estado.nombre = resto[..j].to_string();
        }
    }
    parsear_properties(&limpio, &mut estado);

    let sub = bloque(&limpio, "SubShader").unwrap_or(&limpio);
    // Tags del SubShader (los del Pass son LightMode etc.).
    if let Some(tags) = bloque(sub, "Tags") {
        for par in tags.split('"').collect::<Vec<_>>().windows(1) {
            let _ = par;
        }
        // "Queue"="Transparent+2" / "RenderType"="Opaque"
        let plano: String = tags.chars().filter(|c| !c.is_whitespace()).collect();
        for clave in ["Queue", "RenderType"] {
            let patron = format!("\"{clave}\"=\"");
            if let Some(i) = plano.find(&patron) {
                let resto = &plano[i + patron.len()..];
                if let Some(j) = resto.find('"') {
                    let valor = &resto[..j];
                    if clave == "Queue" {
                        estado.queue = queue_numerica(valor);
                    } else {
                        estado.render_type = valor.to_string();
                    }
                }
            }
        }
    }

    estado.es_surface = sub.contains("#pragma surface");
    // `#pragma surface <func> <modelo> [alpha[:fade|blend|premul|auto]]`:
    // fade/blend = transparencia tradicional (el especular se apaga
    // con el alfa); premul = premultiplicada (conserva reflejos).
    // alpha/auto elige premul con modelos físicos (Standard) y fade
    // con los simples (docs Unity, Surface Shader directives).
    if let Some(i) = sub.find("#pragma surface") {
        let linea = sub[i..].lines().next().unwrap_or("");
        let t: Vec<&str> = linea.split_whitespace().collect();
        let fisico = t.iter().any(|x| x.starts_with("Standard"));
        for tok in &t {
            match *tok {
                "alpha:fade" => estado.alpha_mode = "fade".into(),
                "alpha:blend" => estado.alpha_mode = "blend".into(),
                "alpha:premul" => estado.alpha_mode = "premul".into(),
                "alpha" | "alpha:auto" => {
                    estado.alpha_mode = if fisico { "premul".into() } else { "fade".into() }
                }
                _ => {}
            }
        }
    }
    estado.pases = sub.matches("\n\t\tPass").count()
        + sub.matches("\n\tPass").count()
        + sub.matches("\nPass").count()
        + sub.matches("Pass\n").count().min(1);
    // Comandos: primero los del SubShader y luego los del primer
    // Pass (que pisan). Sin Pass (surface), solo SubShader.
    // Bloque Pass de verdad, no el `Pass Replace` del stencil.
    let pos_pass = ["Pass {", "Pass{", "Pass\n", "Pass\r"]
        .iter()
        .filter_map(|pat| sub.find(pat))
        .min();
    let primer_pass = pos_pass.and_then(|i| bloque(&sub[i..], "Pass"));
    let zona_sub = match pos_pass {
        Some(i) => &sub[..i],
        None => sub,
    };
    aplicar_comandos(&mut estado, zona_sub);
    aplicar_stencil(zona_sub, &mut estado);
    if let Some(pass) = primer_pass {
        // Solo hasta el CGPROGRAM: dentro hay HLSL con palabras
        // parecidas que no son comandos.
        let zona = match pass.find("CGPROGRAM").or_else(|| pass.find("HLSLPROGRAM")) {
            Some(i) => &pass[..i],
            None => pass,
        };
        aplicar_comandos(&mut estado, zona);
        aplicar_stencil(zona, &mut estado);
    }

    estado.vertex_color = limpio.contains(": COLOR") || limpio.contains("vertexColor");
    // Asignaciones del surf: `o.Albedo = _GlassColor.rgb;`
    // `o.Alpha = _GlassColor.a;` (también `output.`/`result.`).
    for (campo, destino) in [(".Albedo", 0), (".Alpha", 1)] {
        let mut resto = limpio.as_str();
        while let Some(i) = resto.find(campo) {
            let despues = &resto[i + campo.len()..];
            let despues = despues.trim_start();
            if let Some(rhs) = despues.strip_prefix('=') {
                let rhs = rhs.trim_start();
                if rhs.starts_with('_') {
                    let nombre: String = rhs.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if destino == 0 { estado.surf_albedo = nombre; } else { estado.surf_alpha = nombre; }
                }
            }
            resto = &resto[i + campo.len()..];
        }
    }
    // Unlit: fragmento propio sin surface shader ni iluminación.
    // Los surface shaders y los que declaran LightMode con
    // lambert/Standard quedan PBR.
    if !estado.es_surface
        && (limpio.contains("finalColor")
            || limpio.contains("Lighting Off")
            || limpio.contains("SV_Target"))
    {
        estado.shading = "unlit".into();
        // Fórmula de retícula holográfica (capacidad general):
        // fragmento unlit que lee el alfa de la textura, el color
        // de vértice y aplica pow/clamp de brillo. Se reproduce en
        // `unlit_reticule.frag`; _MaxIntensity viaja en
        // emissive_intensity.
        if estado.vertex_color && limpio.contains("pow(") && limpio.contains(".a") {
            estado.shading = "unlit_reticule".into();
        }
    }
    Some(estado)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RETICULA: &str = r#"Shader "NeoFPS/Standard/HoloSightReticule" {
        Properties {
            _ReticuleAlpha("ReticuleAlpha", 2D) = "black" {}
            _StencilBuffer("StencilBuffer", Int) = 5
            _MaxIntensity("MaxIntensity", Float) = 1
        }
        SubShader {
            Tags { "RenderType"="Overlay" "Queue"="Transparent+2" }
            Blend One One
            Cull Back
            ColorMask RGBA
            ZWrite Off
            ZTest Always
            Stencil {
                Ref [_StencilBuffer]
                ReadMask [_StencilBuffer]
                Comp Equal
            }
            Pass {
                Tags { "LightMode"="ForwardBase" }
                CGPROGRAM
                float4 color : COLOR;
                fixed4 frag() : SV_Target { fixed4 finalColor; return finalColor; }
                ENDCG
            }
        }
    }"#;

    #[test]
    fn reticula_holo() {
        let e = parsear_shaderlab(RETICULA).unwrap();
        assert_eq!(e.queue, Some(3002));
        assert_eq!(e.blend_src, "One");
        assert_eq!(e.blend_dst, "One");
        assert_eq!(e.depth_write, "Off");
        assert_eq!(e.depth_test, "Always");
        assert_eq!(e.cull, "Back");
        assert_eq!(e.shading, "unlit");
        assert!(e.vertex_color);
        let st = e.stencil.unwrap();
        assert_eq!(st.ref_, "[_StencilBuffer]");
        assert_eq!(st.read_mask, "[_StencilBuffer]");
        assert_eq!(st.comp, "Equal");
        assert_eq!(e.defaults_num["_StencilBuffer"], 5.0);
        assert_eq!(e.texturas, vec!["_ReticuleAlpha"]);
    }

    #[test]
    fn surface_alpha_fade_y_premul() {
        let cristal = parsear_shaderlab(
            "Shader \"G\" { SubShader { Tags { \"Queue\"=\"Transparent+0\" } Cull Back Stencil { Ref 5 Comp Always Pass Replace } CGPROGRAM #pragma surface surf Standard alpha:fade keepalpha noshadow ENDCG } }",
        )
        .unwrap();
        assert_eq!(cristal.alpha_mode, "fade");
        assert!(cristal.es_surface);
        assert!(!cristal.depth_write_explicito);
        let premul = parsear_shaderlab(
            "Shader \"G\" { SubShader { CGPROGRAM #pragma surface surf Standard alpha ENDCG } }",
        )
        .unwrap();
        assert_eq!(premul.alpha_mode, "premul");
    }

    #[test]
    fn surf_color_y_formula_reticula() {
        let cristal = parsear_shaderlab(
            "Shader \"G\" { Properties { _GlassColor(\"G\", Color) = (0,0,0,0) } SubShader { Tags { \"Queue\"=\"Transparent\" } CGPROGRAM #pragma surface surf Standard alpha:fade void surf(Input IN, inout SurfaceOutputStandard o) { o.Albedo = _GlassColor.rgb; o.Alpha = _GlassColor.a; } ENDCG } }",
        ).unwrap();
        assert_eq!(cristal.surf_albedo, "_GlassColor");
        assert_eq!(cristal.surf_alpha, "_GlassColor");
        let ret = parsear_shaderlab(
            "Shader \"R\" { SubShader { Tags { \"Queue\"=\"Transparent+2\" } Pass { CGPROGRAM float4 color : COLOR; fixed4 frag() : SV_Target { float a = tex2D(_T, uv).a; float b = pow(a, lerp(4,1,color.a)); return float4(color.rgb * b, 0); } ENDCG } } }",
        ).unwrap();
        assert_eq!(ret.shading, "unlit_reticule");
    }

    #[test]
    fn lente_scope_y_queues() {
        assert_eq!(queue_numerica("Geometry-5"), Some(1995));
        assert_eq!(queue_numerica("Transparent+1"), Some(3001));
        assert_eq!(queue_numerica("Overlay"), Some(4000));
        assert_eq!(queue_numerica("2450"), Some(2450));
        let e = parsear_shaderlab(
            "Shader \"X\" { SubShader { Tags { \"Queue\"=\"Geometry-5\" } ColorMask 0 ZWrite Off Stencil { Ref 6 Comp Always Pass Replace Fail Keep ZFail Keep } Pass { CGPROGRAM fixed4 frag():SV_Target{return 0;} ENDCG } } }",
        )
        .unwrap();
        assert_eq!(e.queue, Some(1995));
        assert_eq!(e.color_mask, "0");
        assert_eq!(e.stencil.unwrap().pass, "Replace");
    }
}
