//! Tipos de datos compartidos entre el Hub y el motor: las
//! plantillas de proyecto nuevo y los ejemplos (`--sample`). Los
//! define el lanzador pero el motor también los consume (la
//! creación de proyectos y el receptor de `--sample` viven en el
//! binario del motor), por eso viven en la infraestructura común.

use egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTemplate {
    Platformer3D,
    PhysicsSandbox,
    EmptyScene,
}

impl ProjectTemplate {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Platformer3D => "3D Platformer (Rapier3D + CoreCLR)",
            Self::PhysicsSandbox => "3D Physics Playground (Rapier3D)",
            Self::EmptyScene => "Empty 3D Scene (Escena Vacía)",
        }
    }

    /// Nombre corto para la tarjeta de plantilla, como en el Hub viejo.
    pub fn short_name(&self) -> &'static str {
        match self {
            Self::Platformer3D => "Plataformas 3D",
            Self::PhysicsSandbox => "Físicas 3D",
            Self::EmptyScene => "Escena vacía",
        }
    }

    pub fn short_desc(&self) -> &'static str {
        match self {
            Self::Platformer3D => "Personaje 3D con físicas y script C#.",
            Self::PhysicsSandbox => "Cubos rígidos: fricción y rebote.",
            Self::EmptyScene => "Escena 3D limpia: cámara y luz solar.",
        }
    }

    pub fn glyph(&self) -> &'static str {
        match self {
            Self::Platformer3D => "🧊",
            Self::PhysicsSandbox => "🎲",
            Self::EmptyScene => "⬜",
        }
    }

    pub fn tile_color(&self) -> Color32 {
        match self {
            Self::Platformer3D => Color32::from_rgb(33, 150, 243),
            Self::PhysicsSandbox => Color32::from_rgb(255, 140, 0),
            Self::EmptyScene => Color32::from_rgb(130, 140, 150),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleScenePreset {
    PlatformerDemo,
    PhysicsPlayground,
    AudioLightingShowcase,
    FullSampleGame,
}

impl SampleScenePreset {
    /// Los cuatro ejemplos, para recorrer el contrato entero en tests.
    pub const TODOS: [Self; 4] = [
        Self::PlatformerDemo,
        Self::PhysicsPlayground,
        Self::AudioLightingShowcase,
        Self::FullSampleGame,
    ];

    /// Clave del contrato `--sample` entre el Hub y el motor. Única
    /// definición: el Hub la emite al lanzar el motor y el motor la
    /// acepta al arrancar; si una clave cambia, cambia aquí y los dos
    /// lados se mueven a la vez. (Antes el Hub enviaba el nombre
    /// `Debug` del preset y el motor esperaba estas claves: ningún
    /// ejemplo de la pestaña Ejemplos cargaba.)
    pub fn clave(&self) -> &'static str {
        match self {
            Self::PlatformerDemo => "plataformas",
            Self::PhysicsPlayground => "fisica",
            Self::AudioLightingShowcase => "luces",
            Self::FullSampleGame => "juego",
        }
    }

    /// Inversa de `clave`: el preset de una clave del contrato, o
    /// `None` si la clave no es del contrato.
    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.iter().find(|p| p.clave() == clave).copied()
    }
}

#[cfg(test)]
mod tests_contrato_sample {
    use super::SampleScenePreset;

    #[test]
    fn claves_del_contrato_sample_son_unicas_y_reversibles() {
        let mut claves: Vec<&str> = SampleScenePreset::TODOS.iter().map(|p| p.clave()).collect();
        for preset in SampleScenePreset::TODOS {
            assert_eq!(
                SampleScenePreset::desde_clave(preset.clave()),
                Some(preset),
                "la clave «{}» no vuelve a su preset",
                preset.clave()
            );
        }
        claves.sort_unstable();
        claves.dedup();
        assert_eq!(
            claves.len(),
            SampleScenePreset::TODOS.len(),
            "dos presets comparten clave del contrato --sample"
        );
        assert_eq!(SampleScenePreset::desde_clave("PlatformerDemo"), None);
        assert_eq!(SampleScenePreset::desde_clave(""), None);
    }
}

