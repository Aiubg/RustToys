use crate::color::RgbColor;
use crate::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleId {
    AlwaysOnTop,
    ColorPicker,
    ScreenRuler,
}

impl ModuleId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AlwaysOnTop => "always_on_top",
            Self::ScreenRuler => "screen_ruler",
            Self::ColorPicker => "color_picker",
        }
    }
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Global hotkey triggered for a registered module.
    HotkeyTriggered(ModuleId),
    /// Show or focus main settings dashboard window.
    ShowMainWindow,
    /// Navigate main window to a specific page (0=Dashboard, 1=General, 2=AlwaysOnTop, 3=ColorPicker, 4=ScreenRuler).
    ShowMainWindowPage(i32),
    /// Toggle the tray quick-access flyout near the system tray.
    ToggleTrayFlyout,
    /// Activate Color Picker using configured activation behavior (same as hotkey; used by Quick Access).
    LaunchColorPicker,
    /// Explicitly start screen dropper from inside the already-open Color Picker Editor ("取色" button).
    PickColorFromEditor,
    /// Open Color Picker editor with a picked or selected color near the click position.
    OpenColorEditor {
        color: RgbColor,
        copied_text: Option<String>,
        cursor_pos: Option<(i32, i32)>,
    },
    /// Toggle Always on Top on foreground window or unpin all.
    UnpinAllWindows,
    /// Persist and apply updated application configuration.
    ConfigUpdated(Box<AppConfig>),
    /// Exit application cleanly.
    Quit,
}
