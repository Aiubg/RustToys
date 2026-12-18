use crate::color::{ColorFormat, RgbColor};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Modifier bitflags compatible with Win32 `MOD_*` constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Modifiers {
    pub win: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Modifiers {
    pub const fn new(win: bool, ctrl: bool, alt: bool, shift: bool) -> Self {
        Self {
            win,
            ctrl,
            alt,
            shift,
        }
    }

    pub const fn is_empty(self) -> bool {
        !self.win && !self.ctrl && !self.alt && !self.shift
    }
}

/// Platform-independent hotkey specification storing Win32 Virtual-Key code.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HotkeySpec {
    pub modifiers: Modifiers,
    /// Win32 VK_* code (e.g., 0x54 = 'T', 0x43 = 'C').
    pub vk: u32,
}

impl HotkeySpec {
    pub const fn new(modifiers: Modifiers, vk: u32) -> Self {
        Self { modifiers, vk }
    }

    pub fn display_string(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.modifiers.win {
            parts.push("Win".into());
        }
        if self.modifiers.ctrl {
            parts.push("Ctrl".into());
        }
        if self.modifiers.alt {
            parts.push("Alt".into());
        }
        if self.modifiers.shift {
            parts.push("Shift".into());
        }
        parts.push(vk_to_name(self.vk));
        parts.join(" + ")
    }
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x1B => "Esc".into(),
        0x08 => "Backspace".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0xC0 => "`".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        0xDC => "\\".into(),
        0xBA => ";".into(),
        0xDE => "'".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        _ => format!("VK(0x{:02X})", vk),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePreference {
    #[default]
    System,
    ZhCn,
    EnUs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub run_at_startup: bool,
    pub start_minimized_to_tray: bool,
    pub language: LanguagePreference,
    pub theme: ThemePreference,
    pub show_tray_icon: bool,
    pub utilities_sort_by_status: bool,
    pub ignored_conflict_hotkeys: Vec<HotkeySpec>,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            run_at_startup: false,
            start_minimized_to_tray: false,
            language: LanguagePreference::System,
            theme: ThemePreference::System,
            show_tray_icon: true,
            utilities_sort_by_status: false,
            ignored_conflict_hotkeys: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AlwaysOnTopSettings {
    pub enabled: bool,
    pub hotkey: HotkeySpec,
    pub show_border: bool,
    pub use_system_accent_color: bool,
    pub border_color: RgbColor,
    pub border_opacity: u8,
    pub border_thickness: u32,
    pub round_corners: bool,
    pub play_sound: bool,
    pub do_not_activate_on_game_mode: bool,
    pub excluded_apps: Vec<String>,
}

impl Default for AlwaysOnTopSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            // Win + Ctrl + T
            hotkey: HotkeySpec::new(Modifiers::new(true, true, false, false), 0x54),
            show_border: true,
            use_system_accent_color: true,
            border_color: RgbColor::new(0, 120, 212), // Fluent Accent Blue
            border_opacity: 100,
            border_thickness: 4,
            round_corners: true,
            play_sound: true,
            do_not_activate_on_game_mode: true,
            excluded_apps: vec![
                "explorer.exe".into(),
                "SearchHost.exe".into(),
                "ShellExperienceHost.exe".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum ColorPickerActivation {
    #[default]
    PickAndOpenEditor,
    OpenEditorOnly,
    PickOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorPickerSettings {
    pub enabled: bool,
    pub hotkey: HotkeySpec,
    pub activation_behavior: ColorPickerActivation,
    pub default_format: ColorFormat,
    pub show_color_name: bool,
    pub enabled_formats: Vec<ColorFormat>,
    pub color_history: Vec<RgbColor>,
}

impl Default for ColorPickerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            // Win + Shift + C
            hotkey: HotkeySpec::new(Modifiers::new(true, false, false, true), 0x43),
            activation_behavior: ColorPickerActivation::PickAndOpenEditor,
            default_format: ColorFormat::Hex,
            show_color_name: true,
            enabled_formats: vec![ColorFormat::Hex, ColorFormat::Rgb, ColorFormat::Hsl],
            color_history: vec![
                RgbColor::new(251, 251, 251),
                RgbColor::new(235, 235, 235),
                RgbColor::new(98, 98, 98),
                RgbColor::new(0, 120, 212),
            ],
        }
    }
}

impl ColorPickerSettings {
    pub fn push_history(&mut self, color: RgbColor) {
        self.color_history.retain(|c| *c != color);
        self.color_history.insert(0, color);
        self.color_history.truncate(20);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenRulerSettings {
    pub enabled: bool,
    pub hotkey: HotkeySpec,
    /// 0 = toolbar, 1 = bounds, 2 = cross, 3 = horizontal, 4 = vertical.
    pub mode: u8,
    pub per_channel: bool,
    /// 0 = px only, 1 = inches, 2 = cm, 3 = mm, 4 = DIP.
    pub units: u8,
    pub feet: bool,
    pub line_color: RgbColor,
}

impl Default for ScreenRulerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: HotkeySpec::new(Modifiers::new(true, true, false, true), 0x4d),
            mode: 0,
            per_channel: false,
            units: 0,
            feet: true,
            line_color: RgbColor::new(255, 69, 0),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralSettings,
    pub always_on_top: AlwaysOnTopSettings,
    pub color_picker: ColorPickerSettings,
    pub screen_ruler: ScreenRulerSettings,
}

impl AppConfig {
    /// Resolves the active configuration path.
    ///
    /// Portable mode takes precedence: if `portable.flag` or `config.toml` already exists
    /// alongside the running executable, settings are stored next to the executable.
    /// Otherwise `%APPDATA%\RustToys\config.toml` is used.
    pub fn default_path() -> PathBuf {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let appdata = std::env::var("APPDATA").ok();
        Self::resolve_path_with(exe_dir.as_deref(), appdata.as_deref())
    }

    pub fn resolve_path_with(exe_dir: Option<&Path>, appdata: Option<&str>) -> PathBuf {
        if let Some(dir) = exe_dir {
            let sibling_config = dir.join("config.toml");
            if dir.join("portable.flag").is_file() || sibling_config.is_file() {
                return sibling_config;
            }
        }
        if let Some(appdata_dir) = appdata
            && !appdata_dir.trim().is_empty()
        {
            PathBuf::from(appdata_dir)
                .join("RustToys")
                .join("config.toml")
        } else {
            PathBuf::from("rusttoys-config.toml")
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).unwrap_or_default(),
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save(path);
                cfg
            }
        }
    }

    /// Atomic save: write temp file then replace target so crashes never corrupt settings.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp_path = path.with_extension("toml.tmp");
        fs::write(&tmp_path, content)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp_path, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn legacy_ruler_preferences_keep_supported_fields() {
        let cfg: AppConfig =
            toml::from_str("[screen_ruler]\ncontinuous = true\nunits = 3").unwrap();
        assert_eq!(cfg.screen_ruler.units, 3);
        assert!(!toml::to_string(&cfg).unwrap().contains("continuous"));
    }

    #[test]
    fn ruler_defaults_and_preferences_roundtrip() {
        let mut cfg: AppConfig =
            toml::from_str("[general]\nstart_minimized_to_tray = true").unwrap();
        assert!(cfg.general.start_minimized_to_tray);
        assert_eq!(
            cfg.screen_ruler.hotkey,
            HotkeySpec::new(Modifiers::new(true, true, false, true), 0x4d)
        );
        cfg.screen_ruler.line_color = RgbColor::new(13, 45, 90);
        cfg.screen_ruler.units = 4;
        cfg.screen_ruler.mode = 2;
        let cfg: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(cfg.screen_ruler.line_color, RgbColor::new(13, 45, 90));
        assert_eq!((cfg.screen_ruler.mode, cfg.screen_ruler.units), (2, 4));
    }

    fn make_temp_dir(label: &str) -> PathBuf {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rusttoys_cfg_test_{}_{}_{}",
            std::process::id(),
            seq,
            label
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hotkey_display() {
        let hk = AlwaysOnTopSettings::default().hotkey;
        assert_eq!(hk.display_string(), "Win + Ctrl + T");
        let cp = ColorPickerSettings::default().hotkey;
        assert_eq!(cp.display_string(), "Win + Shift + C");
    }

    #[test]
    fn utilities_sort_is_backward_compatible_and_persistent() {
        let mut cfg: AppConfig = toml::from_str("[general]").unwrap();
        assert!(!cfg.general.utilities_sort_by_status);
        cfg.general.utilities_sort_by_status = true;
        let saved = toml::to_string(&cfg).unwrap();
        assert!(
            toml::from_str::<AppConfig>(&saved)
                .unwrap()
                .general
                .utilities_sort_by_status
        );
    }

    #[test]
    fn config_serialize_roundtrip() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.general.language, LanguagePreference::System);
        cfg.general.language = LanguagePreference::EnUs;
        cfg.general.ignored_conflict_hotkeys.push(HotkeySpec::new(
            Modifiers::new(true, false, false, true),
            0x53,
        ));

        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed.always_on_top.border_thickness, 4);
        assert_eq!(parsed.color_picker.default_format, ColorFormat::Hex);
        assert_eq!(parsed.general.language, LanguagePreference::EnUs);
        assert_eq!(parsed.general.ignored_conflict_hotkeys.len(), 1);
    }

    #[test]
    fn legacy_config_defaults_language_to_system() {
        let legacy = r#"
[general]
run_at_startup = false
theme = "light"
"#;
        let parsed: AppConfig = toml::from_str(legacy).unwrap();
        assert_eq!(parsed.general.language, LanguagePreference::System);
        assert!(parsed.general.ignored_conflict_hotkeys.is_empty());
    }

    #[test]
    fn portable_mode_activates_with_portable_flag() {
        let dir = make_temp_dir("portable_flag");
        fs::write(dir.join("portable.flag"), "").unwrap();

        let resolved = AppConfig::resolve_path_with(Some(&dir), Some("C:\\Users\\Test\\AppData"));
        assert_eq!(resolved, dir.join("config.toml"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn portable_mode_activates_with_sibling_config() {
        let dir = make_temp_dir("sibling_cfg");
        fs::write(dir.join("config.toml"), "[general]\n").unwrap();

        let resolved = AppConfig::resolve_path_with(Some(&dir), Some("C:\\Users\\Test\\AppData"));
        assert_eq!(resolved, dir.join("config.toml"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn standard_mode_uses_appdata_without_portable_markers() {
        let dir = make_temp_dir("standard");

        let resolved = AppConfig::resolve_path_with(Some(&dir), Some("C:\\Users\\Test\\AppData"));
        assert_eq!(
            resolved,
            PathBuf::from("C:\\Users\\Test\\AppData")
                .join("RustToys")
                .join("config.toml")
        );

        let fallback = AppConfig::resolve_path_with(Some(&dir), None);
        assert_eq!(fallback, PathBuf::from("rusttoys-config.toml"));

        let _ = fs::remove_dir_all(&dir);
    }
}
