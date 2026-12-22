use egui::Ui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    Project,
}

pub struct ConsolePanel {
    pub active_tab: BottomTab,
    pub logs: Vec<(String, &'static str)>,
    pub filter_info: bool,
    pub filter_warn: bool,
    pub filter_err: bool,
    /// Agrupar líneas idénticas consecutivas con contador ×N (Unity: Collapse).
    pub collapse: bool,
    /// Limpiar la consola al entrar en Play (Unity: Clear on Play).
    pub clear_on_play: bool,
    /// Pausar la simulación si llega un ERROR mientras se juega (Unity: Error Pause).
    pub error_pause: bool,    // Explorador real de assets (Iteración 4): el panel ya no inventa
    // entradas, sino que lee el sistema de archivos.
    pub assets_path: std::path::PathBuf,
    pub current_dir: std::path::PathBuf,
    pub asset_entries: Vec<(String, bool, u64)>, // (nombre, es_carpeta, bytes)
}

impl Default for ConsolePanel {
    fn default() -> Self {
        // Preferir `assets/` relativo al directorio de trabajo; si no existe,
        // caer a `.` para no romper el editor en otros entornos.
        let assets_path = if std::path::Path::new("assets").is_dir() {
            std::path::PathBuf::from("assets")
        } else {
            std::path::PathBuf::from(".")
        };
        let mut panel = Self {
            active_tab: BottomTab::Console,
            // Como Unity: la consola nace vacía. Solo entran errores,
            // advertencias y mensajes reales (Debug.Log de scripts);
            // nada de logs semilla inventados (orden 2026-12-16).
            logs: Vec::new(),
            filter_info: true,
            filter_warn: true,
            filter_err: true,
            collapse: false,
            clear_on_play: true,
            // Como Unity: Error Pause nace apagado; lo activa el usuario.
            error_pause: false,            assets_path: assets_path.clone(),
            current_dir: assets_path,
            asset_entries: Vec::new(),
        };
        panel.refresh_assets();
        panel
    }
}

/// Agrupa líneas CONSECUTIVAS con el mismo (mensaje, nivel) y devuelve
/// (mensaje, nivel, veces). Una línea distinta rompe el grupo; el mismo
/// mensaje con distinto nivel o en posiciones no consecutivas no se agrupa.
pub fn agrupar_logs<'a>(logs: &'a [(String, &'static str)]) -> Vec<(&'a str, &'static str, usize)> {
    let mut grupos: Vec<(&str, &'static str, usize)> = Vec::new();
    for (msg, nivel) in logs {
        if let Some(ultimo) = grupos.last_mut() {
            if ultimo.0 == msg.as_str() && ultimo.1 == *nivel {
                ultimo.2 += 1;
                continue;
            }
        }
        grupos.push((msg.as_str(), *nivel, 1));
    }
    grupos
}

/// True solo si el log es un ERROR de script (Debug.LogError o
/// excepción de un MonoBehaviour), Error Pause está activo y se está
/// jugando. Como en Unity, los ERROR internos del motor/renderer se
/// muestran en la Consola pero no pausan Play.
pub fn debe_pausar_por_error(
    nivel: &str,
    error_pause: bool,
    jugando: bool,
    es_error_de_script: bool,
) -> bool {
    nivel == "ERROR" && error_pause && jugando && es_error_de_script
}

impl ConsolePanel {    pub fn render_console_only(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("📋 Consola");
            ui.separator();
            ui.checkbox(&mut self.filter_info, "ℹ Info");
            ui.checkbox(&mut self.filter_warn, "⚠ Advertencias");
            ui.checkbox(&mut self.filter_err, "⛔ Errores");
            ui.checkbox(&mut self.collapse, "Collapse")
                .on_hover_text("Agrupar líneas idénticas consecutivas con contador ×N");
            ui.checkbox(&mut self.clear_on_play, "Clear on Play")
                .on_hover_text("Limpiar la consola al entrar en Play");
            ui.checkbox(&mut self.error_pause, "Error Pause")
                .on_hover_text("Pausar la simulación si llega un ERROR mientras se juega");

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("🗑 Limpiar").clicked() {
                    self.logs.clear();
                }
            });
        });

        ui.separator();

        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.collapse {
                    for (msg, level, veces) in agrupar_logs(&self.logs) {
                        let (badge, color) = match level {
                            "ERROR" => ("⛔ [ERROR]", egui::Color32::from_rgb(255, 100, 100)),
                            "WARN" => ("⚠ [WARN]", egui::Color32::from_rgb(255, 200, 80)),
                            _ => ("ℹ [INFO]", egui::Color32::from_rgb(150, 200, 255)),
                        };

                        let show = match level {
                            "ERROR" => self.filter_err,
                            "WARN" => self.filter_warn,
                            _ => self.filter_info,
                        };

                        if show {
                            ui.horizontal(|ui| {
                                ui.colored_label(color, badge);
                                if veces > 1 {
                                    ui.label(format!("{msg}  (×{veces})"));
                                } else {
                                    ui.label(msg);
                                }
                            });
                        }
                    }
                } else {
                    for (msg, level) in &self.logs {
                        let (badge, color) = match *level {
                            "ERROR" => ("⛔ [ERROR]", egui::Color32::from_rgb(255, 100, 100)),
                            "WARN" => ("⚠ [WARN]", egui::Color32::from_rgb(255, 200, 80)),
                            _ => ("ℹ [INFO]", egui::Color32::from_rgb(150, 200, 255)),
                        };

                        let show = match *level {
                            "ERROR" => self.filter_err,
                            "WARN" => self.filter_warn,
                            _ => self.filter_info,
                        };

                        if show {
                            ui.horizontal(|ui| {
                                ui.colored_label(color, badge);
                                ui.label(msg);
                            });
                        }
                    }
                }
            });
    }

    /// Explorador real de `assets/`.
    ///
    /// ITERACIÓN 4: antes esta pestaña mostraba cinco entradas **inventadas**
    /// (`triangle.vert`, `soundtrack.ogg`, ...) que no existían en disco, así
    /// que el panel mentía al usuario. Ahora se lee el sistema de archivos de    /// verdad y los menús contextuales operan sobre rutas reales.
    pub fn render_project_only(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("📁 Proyecto / Assets");
            ui.separator();
            ui.label(format!("Ruta: {}/", self.assets_path.display()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("🔄 Refrescar").clicked() {
                    self.refresh_assets();
                }
                if ui.button("⬆ Subir").clicked() {
                    if let Some(parent) = self.current_dir.parent() {
                        self.current_dir = parent.to_path_buf();
                        self.refresh_assets();
                    }
                }
            });
        });

        ui.separator();

        if self.asset_entries.is_empty() {
            ui.label(egui::RichText::new("(carpeta vacía)").italics().weak());
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Entradas del directorio actual: primero carpetas, luego archivos.
            let entries = self.asset_entries.clone();
            for (name, is_dir, size) in &entries {
                let label = if *is_dir {
                    format!("📁 {name}")
                } else {
                    format!("{} {name}", Self::icon_for(name))
                };
                let resp = ui.selectable_label(false, label);

                // Doble clic en carpeta entra; en archivo, registra en consola.
                if resp.double_clicked() {
                    let full = self.current_dir.join(name);
                    if *is_dir {
                        self.current_dir = full;
                        self.refresh_assets();
                    }
                    // Abrir un archivo es una acción normal del editor:
                    // no va a la consola (como Unity).
                }

                // Menú contextual estilo Unity sobre el elemento
                resp.context_menu(|ui| {
                    ui.label(egui::RichText::new(name).strong());
                    ui.separator();

                    if *is_dir
                        && ui.button("📂 Abrir carpeta").clicked() {
                            self.current_dir = self.current_dir.join(name);
                            self.refresh_assets();
                            ui.close();
                        }

                    if ui.button("📋 Copiar ruta al portapapeles").clicked() {
                        let full = self.current_dir.join(name);
                        ui.ctx().copy_text(full.display().to_string());
                        ui.close();
                    }

                    if ui.button("ℹ Mostrar en consola").clicked() {
                        let full = self.current_dir.join(name);
                        self.logs.push((
                            format!("[Proyecto] {} ({} bytes)", full.display(), size),
                            "INFO",
                        ));
                        ui.close();
                    }

                    ui.separator();
                    if ui.button("🗑 Eliminar del disco").clicked() {
                        let full = self.current_dir.join(name);
                        // Operación destructiva: sólo se ejecuta si el archivo
                        // está dentro de assets/ y existe.
                        let dentro_de_assets = full.starts_with(&self.assets_path);
                        if !dentro_de_assets {
                            self.logs.push((
                                format!("[Proyecto] RECHAZADO: {} está fuera de assets/", full.display()),
                                "WARN",
                            ));
                        } else if *is_dir {
                            match std::fs::remove_dir_all(&full) {
                                Ok(_) => self.logs.push((
                                    format!("[Proyecto] Carpeta eliminada: {}", full.display()),
                                    "WARN",
                                )),
                                Err(e) => self.logs.push((
                                    format!("[Proyecto] Error al eliminar {}: {e}", full.display()),
                                    "ERROR",
                                )),
                            }
                        } else {
                            match std::fs::remove_file(&full) {
                                Ok(_) => self.logs.push((
                                    format!("[Proyecto] Archivo eliminado: {}", full.display()),
                                    "WARN",
                                )),
                                Err(e) => self.logs.push((
                                    format!("[Proyecto] Error al eliminar {}: {e}", full.display()),
                                    "ERROR",
                                )),
                            }
                        }
                        self.refresh_assets();
                        ui.close();
                    }
                });
            }

            // Menú contextual del fondo vacío: crear carpeta / refrescar.
            let remaining = ui.available_size();
            if remaining.y > 10.0 {
                let (_r, bg) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), remaining.y),
                    egui::Sense::click(),
                );
                bg.context_menu(|ui| {
                    ui.label("📁 Proyecto");
                    ui.separator();
                    if ui.button("🔄 Refrescar").clicked() {
                        self.refresh_assets();
                        ui.close();
                    }
                    if ui.button("➕ Nueva carpeta").clicked() {
                        let nueva = self.current_dir.join("NuevaCarpeta");
                        match std::fs::create_dir_all(&nueva) {
                            Ok(_) => {}
                            Err(e) => self.logs.push((
                                format!("[Proyecto] Error al crear carpeta: {e}"),
                                "ERROR",
                            )),
                        }
                        self.refresh_assets();
                        ui.close();
                    }
                });
            }
        });
    }

    /// Icono por tipo de asset para el explorador, como el Project de
    /// Unity: cada familia (escena, prefab, material, shader, textura,
    /// modelo, audio, animación, script) tiene el suyo, y las
    /// extensiones compuestas del motor (.scene.json, .prefab.json…)
    /// mandan sobre la extensión final.
    fn icon_for(name: &str) -> &'static str {
        let bajo = name.to_ascii_lowercase();
        for (sufijo, icono) in [
            (".scene.json", "🎬"),
            (".prefab.json", "🧩"),
            (".mat.json", "🎨"),
            (".material.json", "🎨"),
            (".graph.json", "🕸"),
            (".physmat.json", "🧲"),
            (".controller.json", "🎛"),
            (".anim.json", "🎞"),
            (".asset.json", "💾"),
        ] {
            if bajo.ends_with(sufijo) {
                return icono;
            }
        }
        let ext = bajo.rsplit('.').next().unwrap_or("");
        match ext {
            "unity" | "scene" => "🎬",
            "prefab" => "🧩",
            "mat" => "🎨",
            "shader" | "shadergraph" | "glsl" | "vert" | "frag" | "spv" | "hlsl" | "cginc" => "✨",
            "png" | "jpg" | "jpeg" | "tga" | "bmp" | "gif" | "webp" | "exr" | "hdr" | "psd" => "🖼",
            "glb" | "gltf" | "blend" | "fbx" | "obj" | "dae" | "3ds" | "max" | "ma" | "mb" => "🧊",
            "cs" | "js" | "ts" => "📜",
            "ogg" | "wav" | "mp3" | "flac" | "aif" | "aiff" => "🔊",
            "mp4" | "mov" | "webm" | "avi" => "🎥",
            "anim" => "🎞",
            "controller" | "overridecontroller" => "🎛",
            "asset" | "meta" => "💾",
            "ttf" | "otf" | "fontsettings" => "🔤",
            "dll" | "so" | "dylib" => "⚙",
            "json" | "xml" | "yaml" | "yml" | "toml" | "ini" => "🧾",
            "md" | "txt" | "pdf" => "📘",
            "unitypackage" | "zip" | "tar" | "gz" => "📦",
            _ => "📄",
        }
    }

    /// Relee el directorio actual del explorador.
    fn refresh_assets(&mut self) {
        self.asset_entries.clear();
        let Ok(rd) = std::fs::read_dir(&self.current_dir) else {
            return;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            self.asset_entries.push((name, is_dir, size));
        }
        // Carpetas primero, luego alfabético.
        self.asset_entries
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    }

    pub fn render(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.active_tab, BottomTab::Console, "📋 Consola");
            ui.selectable_value(&mut self.active_tab, BottomTab::Project, "📁 Proyecto / Assets");
        });

        ui.separator();

        match self.active_tab {
            BottomTab::Console => self.render_console_only(ui),
            BottomTab::Project => self.render_project_only(ui),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrupar_logs_vacio() {
        let logs: Vec<(String, &'static str)> = Vec::new();
        assert!(agrupar_logs(&logs).is_empty());
    }

    #[test]
    fn agrupar_logs_sin_repetidos() {
        let logs = vec![
            ("A".to_string(), "INFO"),
            ("B".to_string(), "INFO"),
            ("C".to_string(), "WARN"),
        ];
        assert_eq!(
            agrupar_logs(&logs),
            vec![("A", "INFO", 1), ("B", "INFO", 1), ("C", "WARN", 1)]
        );
    }

    #[test]
    fn agrupar_logs_agrupa_consecutivos() {
        let logs = vec![
            ("A".to_string(), "INFO"),
            ("A".to_string(), "INFO"),
            ("A".to_string(), "INFO"),
            ("B".to_string(), "INFO"),
        ];
        assert_eq!(
            agrupar_logs(&logs),
            vec![("A", "INFO", 3), ("B", "INFO", 1)]
        );
    }

    #[test]
    fn agrupar_logs_no_agrupa_no_consecutivos() {
        let logs = vec![
            ("A".to_string(), "INFO"),
            ("B".to_string(), "INFO"),
            ("A".to_string(), "INFO"),
        ];
        assert_eq!(
            agrupar_logs(&logs),
            vec![("A", "INFO", 1), ("B", "INFO", 1), ("A", "INFO", 1)]
        );
    }

    #[test]
    fn agrupar_logs_distinto_nivel_no_agrupa() {
        let logs = vec![
            ("A".to_string(), "INFO"),
            ("A".to_string(), "ERROR"),
        ];
        assert_eq!(
            agrupar_logs(&logs),
            vec![("A", "INFO", 1), ("A", "ERROR", 1)]
        );
    }

    #[test]
    fn consola_nace_vacia_sin_logs_semilla() {
        assert!(ConsolePanel::default().logs.is_empty());
    }

    #[test]
    fn debe_pausar_por_error_casos() {
        // Error de script con Error Pause activo jugando: pausa.
        assert!(debe_pausar_por_error("ERROR", true, true, true));
        // Error del motor/renderer (p. ej. VUID de Vulkan): se ve en
        // la Consola pero nunca pausa, aunque Error Pause esté activo.
        assert!(!debe_pausar_por_error("ERROR", true, true, false));
        assert!(!debe_pausar_por_error("ERROR", false, true, true));
        assert!(!debe_pausar_por_error("ERROR", true, false, true));
        assert!(!debe_pausar_por_error("INFO", true, true, true));
        assert!(!debe_pausar_por_error("WARN", true, true, true));
        // Como Unity: Error Pause nace apagado.
        assert!(!ConsolePanel::default().error_pause);
    }
}
#[cfg(test)]
mod tests_iconos {
    use super::ConsolePanel;

    #[test]
    fn iconos_por_familia_como_unity() {
        assert_eq!(ConsolePanel::icon_for("Nivel.scene.json"), "🎬");
        assert_eq!(ConsolePanel::icon_for("Enemigo.prefab.json"), "🧩");
        assert_eq!(ConsolePanel::icon_for("Pared.mat.json"), "🎨");
        assert_eq!(ConsolePanel::icon_for("Agua.graph.json"), "🕸");
        assert_eq!(ConsolePanel::icon_for("Jugador.cs"), "📜");
        assert_eq!(ConsolePanel::icon_for("Modelo.FBX"), "🧊");
        assert_eq!(ConsolePanel::icon_for("Salto.anim"), "🎞");
        assert_eq!(ConsolePanel::icon_for("Datos.json"), "🧾");
        assert_eq!(ConsolePanel::icon_for("raro.xyz"), "📄");
    }
}
