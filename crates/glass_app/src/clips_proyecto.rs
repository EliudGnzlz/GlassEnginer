//! Clips de audio del proyecto abierto (resolución general Unity).
//!
//! En Unity un `AudioClip` es un activo del proyecto: el campo
//! serializado lo referencia y el motor lo resuelve contra los
//! activos importados, vivan donde vivan bajo `Assets/`. Aquí el
//! clip se referencia por nombre (stem del archivo) y el backend
//! lo busca en su registro; hasta ahora ese registro solo se
//! llenaba al arrancar con `assets/audio/` del directorio de
//! lanzamiento, así que todo clip importado en un proyecto
//! (p. ej. `Assets/<paquete>/Audio/.../X.wav`, copiado tal cual
//! por el importador) quedaba «no encontrado» al reproducirlo.
//!
//! Este módulo escanea `Assets/` (o `assets/`) del proyecto
//! abierto de forma recursiva y entrega los `.wav` nuevos o
//! cambiados para registrarlos por stem. La caché por
//! (ruta, tamaño, mtime) hace barato re-escanear al entrar en
//! Play, que es cuando los clips recién importados deben estar
//! resueltos. Formato: solo WAV, el único que el backend carga
//! en v1 (declarado en el informe de importación para el resto).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Huella de un clip ya registrado: si no cambia, no se recarga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HuellaClip {
    pub tamano: u64,
    pub modificado: Option<SystemTime>,
}

/// Resultado de un escaneo: clips a (re)cargar y colisiones de
/// stem (dos archivos con el mismo nombre: en Unity son activos
/// distintos por GUID; por nombre solo puede ganar uno, el
/// primero en orden de ruta, y la colisión se declara).
#[derive(Debug, Default)]
pub struct EscaneoClips {
    /// (nombre/stem, ruta) a cargar, en orden de ruta.
    pub cargar: Vec<(String, PathBuf)>,
    /// Stems con más de un archivo (ganador, perdedor).
    pub colisiones: Vec<(String, PathBuf, PathBuf)>,
    /// Total de `.wav` vistos bajo la raíz de assets.
    pub total: usize,
}

/// Raíz de assets del proyecto: `Assets` si existe, si no
/// `assets` (misma convención que el panel de proyecto).
pub fn raiz_assets(raiz_proyecto: &Path) -> PathBuf {
    let mayuscula = raiz_proyecto.join("Assets");
    if mayuscula.is_dir() {
        mayuscula
    } else {
        raiz_proyecto.join("assets")
    }
}

/// Escanea los `.wav` bajo la raíz de assets del proyecto y
/// decide cuáles hay que (re)cargar según `cache`. Actualiza la
/// caché con la huella de los que se entregan para cargar.
pub fn escanear_clips(
    raiz_proyecto: &Path,
    cache: &mut HashMap<PathBuf, HuellaClip>,
) -> EscaneoClips {
    let mut rutas: Vec<PathBuf> = Vec::new();
    let mut pendientes = vec![raiz_assets(raiz_proyecto)];
    while let Some(dir) = pendientes.pop() {
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            if ruta.is_dir() {
                // `.glass` es metadato del motor, no activos.
                if ruta.file_name().is_some_and(|n| n == ".glass") {
                    continue;
                }
                pendientes.push(ruta);
            } else if ruta
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
            {
                rutas.push(ruta);
            }
        }
    }
    rutas.sort();

    let mut escaneo = EscaneoClips {
        total: rutas.len(),
        ..Default::default()
    };
    let mut ganador_por_stem: HashMap<String, PathBuf> = HashMap::new();
    for ruta in rutas {
        let Some(stem) = ruta.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(ganador) = ganador_por_stem.get(stem) {
            escaneo
                .colisiones
                .push((stem.to_string(), ganador.clone(), ruta));
            continue;
        }
        ganador_por_stem.insert(stem.to_string(), ruta.clone());
        let huella = std::fs::metadata(&ruta).map(|m| HuellaClip {
            tamano: m.len(),
            modificado: m.modified().ok(),
        });
        let Ok(huella) = huella else {
            continue;
        };
        if cache.get(&ruta) == Some(&huella) {
            continue;
        }
        cache.insert(ruta.clone(), huella);
        escaneo.cargar.push((stem.to_string(), ruta));
    }
    escaneo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proyecto_temporal(nombre: &str) -> PathBuf {
        let raiz = std::env::temp_dir().join(format!(
            "glass_clips_{nombre}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).expect("crear proyecto temporal");
        raiz
    }

    fn escribir(ruta: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("crear carpeta");
        std::fs::write(ruta, bytes).expect("escribir clip");
    }

    /// Sonda (b/c): un clip importado en cualquier carpeta de
    /// `Assets/` se resuelve por stem (el mecanismo Unity de
    /// activo del proyecto), no solo los de `assets/audio/`.
    #[test]
    fn clip_importado_fuera_de_assets_audio_se_resuelve_por_stem() {
        let raiz = proyecto_temporal("resuelve");
        escribir(
            &raiz.join("Assets/Paquete/Audio/Armas/Sonido_Apuntar.wav"),
            b"RIFF-falso-1",
        );
        escribir(&raiz.join("Assets/Otro/Recarga.wav"), b"RIFF-falso-2");
        escribir(&raiz.join("Assets/Otro/nota.txt"), b"no audio");
        let mut cache = HashMap::new();
        let escaneo = escanear_clips(&raiz, &mut cache);
        assert_eq!(escaneo.total, 2);
        let nombres: Vec<&str> = escaneo.cargar.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(nombres, ["Recarga", "Sonido_Apuntar"]);
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Re-escanear sin cambios no recarga (entrar en Play es
    /// barato); un clip nuevo tras importar sí entra.
    #[test]
    fn reescaneo_solo_carga_nuevos_o_cambiados() {
        let raiz = proyecto_temporal("cache");
        escribir(&raiz.join("Assets/A.wav"), b"1234");
        let mut cache = HashMap::new();
        assert_eq!(escanear_clips(&raiz, &mut cache).cargar.len(), 1);
        assert_eq!(escanear_clips(&raiz, &mut cache).cargar.len(), 0);
        escribir(&raiz.join("Assets/B.wav"), b"1234");
        let escaneo = escanear_clips(&raiz, &mut cache);
        assert_eq!(escaneo.cargar.len(), 1);
        assert_eq!(escaneo.cargar[0].0, "B");
        // Cambiado en tamaño: se recarga.
        escribir(&raiz.join("Assets/A.wav"), b"12345678");
        let escaneo = escanear_clips(&raiz, &mut cache);
        assert_eq!(escaneo.cargar.len(), 1);
        assert_eq!(escaneo.cargar[0].0, "A");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// Dos stems iguales: gana el primero en orden de ruta y la
    /// colisión queda declarada, no silenciosa.
    #[test]
    fn colision_de_stem_se_declara_y_gana_el_primero() {
        let raiz = proyecto_temporal("colision");
        escribir(&raiz.join("Assets/Uno/Mismo.wav"), b"1");
        escribir(&raiz.join("Assets/Dos/Mismo.wav"), b"2");
        let mut cache = HashMap::new();
        let escaneo = escanear_clips(&raiz, &mut cache);
        assert_eq!(escaneo.total, 2);
        assert_eq!(escaneo.cargar.len(), 1);
        assert_eq!(escaneo.colisiones.len(), 1);
        assert_eq!(escaneo.colisiones[0].0, "Mismo");
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
