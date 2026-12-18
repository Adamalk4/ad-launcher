use crate::config::presets::OptimizationPreset;
use crate::utils::fs::{default_minecraft_dir, ensure_dir, launcher_config_dir};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettings {
    pub minecraft_dir: PathBuf,
    pub java_path: Option<PathBuf>,
    pub preset: OptimizationPreset,
    pub ram_mb: u32,
    pub custom_jvm_args: String,
    pub render_distance: u32,
    pub simulation_distance: u32,
    pub max_fps: u32,
    pub selected_instance: String,
    pub active_profile_name: String,
    pub active_profile_uuid: String,
    pub is_offline: bool,
    pub auto_close_on_launch: bool,
    pub enable_performance_gc: bool,
    pub window_width: u32,
    pub window_height: u32,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub first_launch: bool,
    #[serde(default)]
    pub demo_mode: bool,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        let preset = OptimizationPreset::Balanced;
        Self {
            minecraft_dir: default_minecraft_dir(),
            java_path: None,
            preset,
            ram_mb: preset.default_ram_mb(),
            custom_jvm_args: String::new(),
            render_distance: preset.render_distance(),
            simulation_distance: preset.simulation_distance(),
            max_fps: preset.max_fps(),
            selected_instance: "default".to_string(),
            active_profile_name: "Player".to_string(),
            active_profile_uuid: String::new(),
            is_offline: true,
            auto_close_on_launch: false,
            enable_performance_gc: true,
            window_width: 1024,
            window_height: 640,
            language: "en".to_string(),
            first_launch: false,
            demo_mode: false,
        }
    }
}

impl LauncherSettings {
    pub fn config_path() -> PathBuf {
        launcher_config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        if path.exists() {
            match fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|content| {
                    serde_json::from_str::<LauncherSettings>(&content)
                        .map_err(|e| e.to_string())
                }) {
                Ok(settings) => return settings,
                Err(e) => {
                    // Never silently destroy a settings file we cannot parse:
                    // keep it as a backup before writing defaults.
                    log::warn!("Failed to load settings from {}: {}", path.display(), e);
                    let backup = Self::backup_path(path);
                    if let Err(rename_err) = fs::rename(path, &backup) {
                        log::warn!(
                            "Could not back up unreadable settings to {}: {}",
                            backup.display(),
                            rename_err
                        );
                        return Self::default();
                    }
                }
            }
        }
        let default_settings = Self::default();
        let _ = default_settings.save_to_path(path);
        default_settings
    }

    fn backup_path(path: &Path) -> PathBuf {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "settings.json".to_string());
        path.with_file_name(format!("{}.bak", file_name))
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to_path(&Self::config_path())
    }

    fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                ensure_dir(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, json)
    }

    pub fn apply_preset(&mut self, preset: OptimizationPreset) {
        self.preset = preset;
        if preset != OptimizationPreset::Custom {
            self.ram_mb = preset.default_ram_mb();
            self.render_distance = preset.render_distance();
            self.simulation_distance = preset.simulation_distance();
            self.max_fps = preset.max_fps();
        }
    }
}
