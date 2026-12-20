//! Censo de un `LightingData.asset` real (binario Unity con type tree).
//! Se activa con `GLASS_LIGHTING_DATA_REAL=<ruta al asset>`; sin la
//! variable pasa sin hacer nada. El asset nunca entra al repo ni a CI.
//! Conteos medidos 2026-12-20 sobre el LightingData de la escena
//! principal de NeoFPS v1.1.33 (Unity 2018.4.34f1, SerializedFile v17):
//! 57 atlas, 661 renderers con su identidad, 254 luces, 14 cubemaps de
//! reflection probe y 13 sondas identificadas en escena.

#[test]
fn censar_lighting_data_real() {
    let Ok(ruta) = std::env::var("GLASS_LIGHTING_DATA_REAL") else {
        eprintln!("GLASS_LIGHTING_DATA_REAL no definida: se omite");
        return;
    };
    let bytes = std::fs::read(&ruta).expect("leer el LightingData real");
    let censo = glass_ripper::lighting_data::censar_lighting_data(&bytes)
        .expect("el LightingData real debe decodificar")
        .expect("debe contener un LightingDataAsset");
    eprintln!(
        "LIGHTING_DATA {}: {} atlas, {} renderers, {} ids, {} luces, {} rp cubemaps, {} rp escena, modo {}, escena {:?}",
        censo.nombre,
        censo.atlas.len(),
        censo.renderers.len(),
        censo.ids.len(),
        censo.luces,
        censo.reflection_probes_guid.len(),
        censo.reflection_probes_escena,
        censo.modo,
        censo.escena_guid,
    );
    assert_eq!(censo.atlas.len(), 57);
    assert!(censo.atlas.iter().all(|a| a.guid.is_some()));
    assert!(censo.atlas.iter().all(|a| a.guid_direccional.is_none()));
    assert!(censo.atlas.iter().all(|a| a.guid_shadowmask.is_none()));
    assert_eq!(censo.renderers.len(), 661);
    assert_eq!(censo.ids.len(), 661);
    assert!(censo.renderers.iter().all(|r| (r.indice_atlas as usize) < 57));
    assert!(censo.renderers.iter().all(|r| r.uv_mesh_guid.is_none()));
    assert!(censo.ids.iter().all(|i| i.target_prefab != 0));
    assert_eq!(censo.luces, 254);
    assert_eq!(censo.reflection_probes_guid.len(), 14);
    assert_eq!(censo.reflection_probes_escena, 13);
    assert!(censo.trae_light_probes);
}
