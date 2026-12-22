use crate::color::{ColorFormat, RgbColor};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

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
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps Lock".into(),
        0x2C => "PrtSc".into(),
        0x5D => "Menu".into(),
        0x90 => "Num Lock".into(),
        0x91 => "Scroll Lock".into(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutGuideHoldAction {
    Disabled,
    #[default]
    ShowTaskbarIndicators,
    ShowShortcutGuide,
    ShowBoth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutGuidePosition {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutGuideSettings {
    pub enabled: bool,
    pub hotkey: HotkeySpec,
    pub hold_win_action: ShortcutGuideHoldAction,
    pub hold_duration_ms: u32,
    pub window_position: ShortcutGuidePosition,
    pub excluded_apps: Vec<String>,
    pub pinned_shortcuts: Vec<String>,
}

impl Default for ShortcutGuideSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            // Win + Shift + /
            hotkey: HotkeySpec::new(Modifiers::new(true, false, false, true), 0xBF),
            hold_win_action: ShortcutGuideHoldAction::ShowTaskbarIndicators,
            hold_duration_ms: 900,
            window_position: ShortcutGuidePosition::Right,
            excluded_apps: Vec::new(),
            pinned_shortcuts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AwakeMode {
    Off,
    #[default]
    Indefinite,
    Timed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct AwakeSettings {
    pub enabled: bool,
    pub mode: AwakeMode,
    pub keep_screen_on: bool,
    pub interval_hours: u32,
    pub interval_minutes: u32,
}

impl Default for AwakeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: AwakeMode::Indefinite,
            keep_screen_on: true,
            interval_hours: 1,
            interval_minutes: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    Normal,
    SingleLine,
    Table,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextExtractorSettings {
    pub enabled: bool,
    pub hotkey: HotkeySpec,
    pub language: String,
    pub mode: CaptureMode,
}

impl Default for TextExtractorSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: HotkeySpec::new(Modifiers::new(true, true, false, true), 0x54),
            language: String::new(),
            mode: CaptureMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindMyMouseActivation {
    #[default]
    LeftCtrlTwice,
    RightCtrlTwice,
    ShakeMouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightMode {
    Spotlight,
    #[default]
    Circle,
    Ripple,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct MouseUtilitiesSettings {
    pub find_my_mouse_enabled: bool,
    pub fmm_activation: FindMyMouseActivation,
    pub fmm_spotlight_radius: u32,
    pub fmm_overlay_opacity: u8,
    pub fmm_bg_color: RgbColor,
    pub fmm_spotlight_color: RgbColor,
    pub fmm_excluded_apps: Vec<String>,
    pub highlighter_enabled: bool,
    pub highlighter_hotkey: HotkeySpec,
    pub highlighter_mode: HighlightMode,
    pub highlighter_always_color: RgbColor,
    pub highlighter_always_opacity: u8,
    pub highlighter_delay_ms: u32,
    pub ripple_size: u32,
    pub ripple_intensity: u8,
    pub ripple_duration_ms: u32,
    pub ripple_drag: bool,
    pub ripple_release_pulse: bool,
    pub highlighter_left_color: RgbColor,
    pub highlighter_right_color: RgbColor,
    pub highlighter_opacity: u8,
    pub highlighter_radius: u32,
    pub highlighter_fade_ms: u32,
    pub crosshairs_enabled: bool,
    pub crosshairs_hotkey: HotkeySpec,
    pub crosshairs_color: RgbColor,
    pub crosshairs_opacity: u8,
    pub crosshairs_thickness: u32,
    pub crosshairs_center_radius: u32,
    pub crosshairs_border_color: RgbColor,
}

impl Default for MouseUtilitiesSettings {
    fn default() -> Self {
        Self {
            find_my_mouse_enabled: true,
            fmm_activation: FindMyMouseActivation::LeftCtrlTwice,
            fmm_spotlight_radius: 100,
            fmm_overlay_opacity: 50,
            fmm_bg_color: RgbColor::new(0, 0, 0),
            fmm_spotlight_color: RgbColor::new(255, 255, 255),
            fmm_excluded_apps: Vec::new(),
            highlighter_enabled: false,
            highlighter_hotkey: HotkeySpec::new(Modifiers::new(true, false, false, true), 0x48),
            highlighter_mode: HighlightMode::Circle,
            highlighter_always_color: RgbColor::new(0, 0, 0),
            highlighter_always_opacity: 0,
            highlighter_delay_ms: 400,
            ripple_size: 48,
            ripple_intensity: 100,
            ripple_duration_ms: 450,
            ripple_drag: true,
            ripple_release_pulse: true,
            highlighter_left_color: RgbColor::new(217, 255, 84),
            highlighter_right_color: RgbColor::new(89, 214, 255),
            highlighter_opacity: 50,
            highlighter_radius: 30,
            highlighter_fade_ms: 400,
            crosshairs_enabled: false,
            crosshairs_hotkey: HotkeySpec::new(Modifiers::new(true, false, true, false), 0x50),
            crosshairs_color: RgbColor::new(255, 0, 0),
            crosshairs_opacity: 75,
            crosshairs_thickness: 5,
            crosshairs_center_radius: 20,
            crosshairs_border_color: RgbColor::new(255, 255, 255),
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
    pub shortcut_guide: ShortcutGuideSettings,
    pub awake: AwakeSettings,
    pub text_extractor: TextExtractorSettings,
    pub mouse_utilities: MouseUtilitiesSettings,
}

impl AppConfig {
    pub fn default_path() -> io::Result<PathBuf> {
        let exe = std::env::current_exe()?;
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        Self::resolve_path_with(
            exe.parent().expect("executable has a parent"),
            appdata.as_deref(),
        )
    }

    fn resolve_path_with(exe_dir: &Path, appdata: Option<&Path>) -> io::Result<PathBuf> {
        let sibling = exe_dir.join("config.toml");
        if exe_dir.join("portable.flag").try_exists()? || sibling.try_exists()? {
            return Ok(sibling);
        }
        // Portable installs and accounts without a roaming profile store settings locally.
        Ok(match appdata {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join("RustToys").join("config.toml"),
            _ => PathBuf::from("rusttoys-config.toml"),
        })
    }

    pub fn load_or_create(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let cfg = Self::default();
                cfg.save(path)?;
                return Ok(cfg);
            }
            Err(e) => return Err(e),
        };
        let mut cfg: Self =
            toml::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        cfg.validate_ranges()?;

        // Migrate formats from releases that supported more than the current editor.
        let picker = &mut cfg.color_picker;
        let had_formats = !picker.enabled_formats.is_empty();
        picker
            .enabled_formats
            .retain(|f| ColorFormat::ALL.contains(f));
        if had_formats && picker.enabled_formats.is_empty() {
            picker.enabled_formats = ColorPickerSettings::default().enabled_formats;
        }
        if !ColorFormat::ALL.contains(&picker.default_format) {
            picker.default_format = ColorFormat::Hex;
        }
        Ok(cfg)
    }

    fn validate_ranges(&self) -> io::Result<()> {
        let a = &self.always_on_top;
        let m = &self.mouse_utilities;
        for (field, value, range) in [
            (
                "always_on_top.border_opacity",
                a.border_opacity.into(),
                10..=100,
            ),
            ("always_on_top.border_thickness", a.border_thickness, 1..=16),
            ("screen_ruler.mode", self.screen_ruler.mode.into(), 0..=4),
            ("screen_ruler.units", self.screen_ruler.units.into(), 0..=4),
            (
                "shortcut_guide.hold_duration_ms",
                self.shortcut_guide.hold_duration_ms,
                100..=5000,
            ),
            ("awake.interval_hours", self.awake.interval_hours, 0..=24),
            (
                "awake.interval_minutes",
                self.awake.interval_minutes,
                0..=55,
            ),
            ("fmm_spotlight_radius", m.fmm_spotlight_radius, 10..=500),
            ("fmm_overlay_opacity", m.fmm_overlay_opacity.into(), 0..=100),
            (
                "highlighter_always_opacity",
                m.highlighter_always_opacity.into(),
                0..=100,
            ),
            ("highlighter_delay_ms", m.highlighter_delay_ms, 0..=5000),
            ("highlighter_fade_ms", m.highlighter_fade_ms, 0..=5000),
            ("highlighter_radius", m.highlighter_radius, 1..=100),
            ("highlighter_opacity", m.highlighter_opacity.into(), 0..=100),
            ("ripple_size", m.ripple_size, 10..=300),
            ("ripple_intensity", m.ripple_intensity.into(), 15..=135),
            ("ripple_duration_ms", m.ripple_duration_ms, 60..=2000),
            ("crosshairs_opacity", m.crosshairs_opacity.into(), 0..=100),
            ("crosshairs_thickness", m.crosshairs_thickness, 1..=20),
            (
                "crosshairs_center_radius",
                m.crosshairs_center_radius,
                0..=200,
            ),
        ] {
            if !range.contains(&value) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{field} = {value}, expected {range:?}"),
                ));
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp_path = path.with_extension("toml.tmp");
        fs::write(&tmp_path, content)?;
        fs::rename(tmp_path, path)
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
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn text_extractor_defaults_and_preferences_roundtrip() {
        let mut cfg: AppConfig = toml::from_str("[awake]\nenabled = true").unwrap();
        assert_eq!(cfg.text_extractor, TextExtractorSettings::default());
        cfg.text_extractor.language = "zh-Hans-CN".into();
        cfg.text_extractor.mode = CaptureMode::Table;
        cfg.text_extractor.enabled = false;
        let reloaded: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(reloaded.text_extractor, cfg.text_extractor);
    }

    #[test]
    fn only_missing_settings_get_defaults() {
        let dir = make_temp_dir("load");
        let path = dir.join("config.toml");
        let mut cfg = AppConfig::load_or_create(&path).unwrap();
        assert!(path.is_file());
        cfg.mouse_utilities.ripple_size = 73;
        cfg.save(&path).unwrap();
        assert_eq!(
            AppConfig::load_or_create(&path)
                .unwrap()
                .mouse_utilities
                .ripple_size,
            73
        );
        assert!(AppConfig::load_or_create(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_settings_are_reported_and_preserved() {
        let dir = make_temp_dir("bad_settings");
        let path = dir.join("config.toml");
        for text in [
            "[general",
            "[mouse_utilities]\nripple_size = 301",
            "[shortcut_guide]\nhold_duration_ms = 0",
            "[screen_ruler]\nmode = 5",
        ] {
            fs::write(&path, text).unwrap();
            let err = AppConfig::load_or_create(&path).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retired_formats_migrate_without_reenabling_disabled_formats() {
        let dir = make_temp_dir("legacy_formats");
        let path = dir.join("config.toml");
        fs::write(
            &path,
            "[color_picker]\nenabled_formats = ['decimal']\ndefault_format = 'decimal'",
        )
        .unwrap();
        let picker = AppConfig::load_or_create(&path).unwrap().color_picker;
        assert_eq!(
            picker.enabled_formats,
            ColorPickerSettings::default().enabled_formats
        );
        assert_eq!(picker.default_format, ColorFormat::Hex);
        fs::write(&path, "[color_picker]\nenabled_formats = []").unwrap();
        assert!(
            AppConfig::load_or_create(&path)
                .unwrap()
                .color_picker
                .enabled_formats
                .is_empty()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_write_preserves_previous_settings() {
        let dir = make_temp_dir("failed_write");
        let path = dir.join("config.toml");
        fs::write(&path, "[general]").unwrap();
        fs::create_dir(path.with_extension("toml.tmp")).unwrap();
        assert!(AppConfig::default().save(&path).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "[general]");
        fs::remove_dir_all(dir).unwrap();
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
    fn legacy_highlighter_stays_circular_and_new_modes_roundtrip() {
        let mut cfg: AppConfig = toml::from_str(
            "[mouse_utilities]\nhighlighter_enabled = true\nhighlighter_radius = 18\nhighlighter_fade_ms = 600",
        ).unwrap();
        assert_eq!(cfg.mouse_utilities.highlighter_mode, HighlightMode::Circle);
        assert_eq!(cfg.mouse_utilities.highlighter_radius, 18);
        assert_eq!(cfg.mouse_utilities.highlighter_fade_ms, 600);
        assert_eq!(cfg.mouse_utilities.highlighter_always_opacity, 0);
        for mode in [HighlightMode::Spotlight, HighlightMode::Ripple] {
            cfg.mouse_utilities.highlighter_mode = mode;
            cfg.mouse_utilities.ripple_size = 71;
            cfg.mouse_utilities.ripple_drag = false;
            let parsed: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(parsed.mouse_utilities.highlighter_mode, mode);
            assert_eq!(parsed.mouse_utilities.ripple_size, 71);
            assert!(!parsed.mouse_utilities.ripple_drag);
        }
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

        let resolved =
            AppConfig::resolve_path_with(&dir, Some(Path::new("C:\\Users\\Test\\AppData")))
                .unwrap();
        assert_eq!(resolved, dir.join("config.toml"));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn portable_mode_activates_with_sibling_config() {
        let dir = make_temp_dir("sibling_cfg");
        fs::write(dir.join("config.toml"), "[general]\n").unwrap();

        let resolved =
            AppConfig::resolve_path_with(&dir, Some(Path::new("C:\\Users\\Test\\AppData")))
                .unwrap();
        assert_eq!(resolved, dir.join("config.toml"));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn standard_mode_uses_appdata_without_portable_markers() {
        let dir = make_temp_dir("standard");

        let resolved =
            AppConfig::resolve_path_with(&dir, Some(Path::new("C:\\Users\\Test\\AppData")))
                .unwrap();
        assert_eq!(
            resolved,
            PathBuf::from("C:\\Users\\Test\\AppData")
                .join("RustToys")
                .join("config.toml")
        );

        let fallback = AppConfig::resolve_path_with(&dir, None).unwrap();
        assert_eq!(fallback, PathBuf::from("rusttoys-config.toml"));

        fs::remove_dir_all(dir).unwrap();
    }
}
