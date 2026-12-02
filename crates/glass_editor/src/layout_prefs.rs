//! Preferencias de layout del editor.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::docking::LayoutPreset;

#[derive(Debug, Serialize, Deserialize)]
struct LayoutPrefs {
    preset: String,
}

/// Ruta del archivo de layout: `<data_root>/editor_layout.json`.
pub fn preset_path() -> PathBuf {
    crate::updates::data_root().join("editor_layout.json")
}

/// Nombre corto del preset, el usado en el menú.
pub fn nombre_preset(preset: LayoutPreset) -> &'static str {
    match preset {
        LayoutPreset::Default => "Default",
        LayoutPreset::TwoByThree => "2 by 3",
        LayoutPreset::FourSplit => "4 Split",
        LayoutPreset::Wide => "Wide",
    }
}

/// Convierte un nombre corto en preset. Desconocido o vacío devuelve `Default`.
pub fn preset_por_nombre(nombre: &str) -> LayoutPreset {
    match nombre {
        "Default" => LayoutPreset::Default,
        "2 by 3" => LayoutPreset::TwoByThree,
        "4 Split" => LayoutPreset::FourSplit,
        "Wide" => LayoutPreset::Wide,
        _ => LayoutPreset::Default,
    }
}

/// Carga el preset desde la ruta por defecto.
pub fn cargar_preset() -> LayoutPreset {
    cargar_preset_desde(&preset_path())
}

/// Carga el preset desde `path`. Si no existe, no parsea o el nombre es desconocido, devuelve `Default`.
pub fn cargar_preset_desde(path: &Path) -> LayoutPreset {
    fs::read_to_string(path)
        .ok()
        .and_then(|texto| serde_json::from_str::<LayoutPrefs>(&texto).ok())
        .map(|prefs| preset_por_nombre(prefs.preset.as_str()))
        .unwrap_or(LayoutPreset::Default)
}

/// Guarda el preset en la ruta por defecto.
pub fn guardar_preset(preset: LayoutPreset) -> Result<(), String> {
    guardar_preset_en(preset, &preset_path())
}

/// Guarda el preset en `path`, creando el directorio padre si hace falta.
pub fn guardar_preset_en(preset: LayoutPreset, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let prefs = LayoutPrefs {
        preset: nombre_preset(preset).to_string(),
    };
    let texto = serde_json::to_string_pretty(&prefs).map_err(|e| e.to_string())?;
    fs::write(path, texto).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn dir_temporal(nombre: &str) -> PathBuf {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("glass_editor_layout_prefs_{pid}_{nombre}"));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn nombre_y_preset_ida_y_vuelta() {
        for preset in [
            LayoutPreset::Default,
            LayoutPreset::TwoByThree,
            LayoutPreset::FourSplit,
            LayoutPreset::Wide,
        ] {
            assert_eq!(preset_por_nombre(nombre_preset(preset)), preset);
        }
    }

    #[test]
    fn nombre_desconocido_es_default() {
        assert_eq!(preset_por_nombre("desconocido"), LayoutPreset::Default);
        assert_eq!(preset_por_nombre(""), LayoutPreset::Default);
    }

    #[test]
    fn cargar_archivo_ausente_es_default() {
        let dir = dir_temporal("ausente");
        let path = dir.join("editor_layout.json");
        assert_eq!(cargar_preset_desde(&path), LayoutPreset::Default);
    }

    #[test]
    fn cargar_json_invalido_es_default() {
        let dir = dir_temporal("invalido");
        let path = dir.join("editor_layout.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "esto no es json").unwrap();
        assert_eq!(cargar_preset_desde(&path), LayoutPreset::Default);
    }

    #[test]
    fn cargar_wide_funciona() {
        let dir = dir_temporal("wide");
        let path = dir.join("editor_layout.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, r#"{"preset": "Wide"}"#).unwrap();
        assert_eq!(cargar_preset_desde(&path), LayoutPreset::Wide);
    }

    #[test]
    fn guardar_y_cargar_preset() {
        let dir = dir_temporal("guardar_cargar");
        let path = dir.join("editor_layout.json");
        guardar_preset_en(LayoutPreset::FourSplit, &path).unwrap();
        assert_eq!(cargar_preset_desde(&path), LayoutPreset::FourSplit);
    }
}