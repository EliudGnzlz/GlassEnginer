use glass_core::material::{defs_propiedades_pbr, MaterialData};
use glass_core::shader_graph::{PropertyDef, PropertyKind, PropertyValue};

#[test]
fn las_nueve_defs_pbr_coinciden_campo_a_campo_con_material_default() {
    let defs = defs_propiedades_pbr();
    assert_eq!(defs.len(), 9, "deben ser exactamente 9 propiedades PBR");

    let esperado = MaterialData::default();

    let nombres: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        nombres,
        vec![
            "albedo",
            "texture",
            "metallic",
            "roughness",
            "emissive",
            "emissive_intensity",
            "tiling",
            "offset",
            "transparent",
        ],
        "nombres y orden deben coincidir con el JSON de MaterialData"
    );

    // (nombre, kind esperado, default esperado, hdr, min, max)
    type FilaDef<'a> = (&'a str, PropertyKind, PropertyValue, bool, Option<f32>, Option<f32>);
    let tabla: [FilaDef<'_>; 9] = [
        (
            "albedo",
            PropertyKind::Color,
            PropertyValue::Color(esperado.albedo),
            false,
            None,
            None,
        ),
        (
            "texture",
            PropertyKind::Texture2D,
            PropertyValue::Texture(esperado.texture.clone()),
            false,
            None,
            None,
        ),
        (
            "metallic",
            PropertyKind::Float,
            PropertyValue::Float(esperado.metallic),
            false,
            Some(0.0),
            Some(1.0),
        ),
        (
            "roughness",
            PropertyKind::Float,
            PropertyValue::Float(esperado.roughness),
            false,
            Some(0.0),
            Some(1.0),
        ),
        (
            "emissive",
            PropertyKind::Vec3,
            PropertyValue::Vec3(esperado.emissive),
            true,
            Some(0.0),
            None,
        ),
        (
            "emissive_intensity",
            PropertyKind::Float,
            PropertyValue::Float(esperado.emissive_intensity),
            false,
            Some(0.0),
            None,
        ),
        (
            "tiling",
            PropertyKind::Vec2,
            PropertyValue::Vec2(esperado.tiling),
            false,
            None,
            None,
        ),
        (
            "offset",
            PropertyKind::Vec2,
            PropertyValue::Vec2(esperado.offset),
            false,
            None,
            None,
        ),
        (
            "transparent",
            PropertyKind::Bool,
            PropertyValue::Bool(esperado.transparent),
            false,
            None,
            None,
        ),
    ];

    for (def, (nombre, kind, default, hdr, min, max)) in defs.iter().zip(tabla.iter()) {
        assert_eq!(def.name, *nombre);
        assert_eq!(def.kind, *kind, "kind de {nombre}");
        assert_eq!(def.default, *default, "default de {nombre}");
        assert_eq!(def.hdr, *hdr, "hdr de {nombre}");
        assert_eq!(def.min, *min, "min de {nombre}");
        assert_eq!(def.max, *max, "max de {nombre}");
        assert!(def.label.as_deref().is_some_and(|l| !l.is_empty()));
        assert!(def.tooltip.as_deref().is_some_and(|t| !t.is_empty()));
    }

    // Etiquetas en español, exactas.
    let etiquetas: Vec<&str> = defs
        .iter()
        .map(|d| d.label.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(
        etiquetas,
        vec![
            "Albedo",
            "Textura",
            "Metálico",
            "Rugosidad",
            "Emisivo",
            "Intensidad emisiva",
            "Repetición",
            "Desplazamiento",
            "Transparente",
        ]
    );
}

#[test]
fn round_trip_serde_de_property_def_con_metadatos() {
    let def = PropertyDef {
        name: "emissive".to_string(),
        kind: PropertyKind::Vec3,
        default: PropertyValue::Vec3([0.5, 0.25, 0.0]),
        label: Some("Emisivo".to_string()),
        min: Some(0.0),
        max: None,
        hdr: true,
        tooltip: Some("Color emisivo HDR.".to_string()),
    };

    let json = serde_json::to_string_pretty(&def).expect("serializa");
    let round: PropertyDef = serde_json::from_str(&json).expect("deserializa");
    assert_eq!(round, def);
    assert!(json.contains("\"label\""), "label presente en el JSON");
    assert!(json.contains("\"hdr\": true"), "hdr presente en el JSON");
}

#[test]
fn grafo_viejo_sin_campos_nuevos_carga_con_defaults() {
    // PropertyDef tal y como se serializaba antes de M6: solo
    // name/kind/default, sin label/min/max/hdr/tooltip.
    let json = r#"
    {
        "name": "roughness",
        "kind": "Float",
        "default": {"Float": 0.45}
    }
    "#;

    let def: PropertyDef = serde_json::from_str(json).expect("carga un PropertyDef viejo");
    assert_eq!(def.name, "roughness");
    assert_eq!(def.kind, PropertyKind::Float);
    assert_eq!(def.default, PropertyValue::Float(0.45));
    assert_eq!(def.label, None);
    assert_eq!(def.min, None);
    assert_eq!(def.max, None);
    assert!(!def.hdr);
    assert_eq!(def.tooltip, None);
}
