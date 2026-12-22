use crate::color::RgbColor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleId {
    AlwaysOnTop,
    ColorPicker,
    ScreenRuler,
    ShortcutGuide,
    MouseHighlighter,
    MouseCrosshairs,
    TextExtractor,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Global hotkey triggered for a registered module.
    HotkeyTriggered(ModuleId),
    /// Show or focus main settings dashboard window.
    ShowMainWindow,
    /// Navigate to a page (0=Home, 1=General, 2=Window Pinner, 3=Color Picker,
    /// 4=Screen Ruler, 5=Shortcut Guide, 6=Awake, 7=Text Extractor, 8=Mouse Utilities).
    ShowMainWindowPage(i32),
    /// Toggle the tray quick-access flyout near the system tray.
    ToggleTrayFlyout,
    /// Activate Color Picker using configured activation behavior (same as hotkey; used by Quick Access).
    LaunchColorPicker,
    /// Open or toggle the Shortcut Guide overlay from Quick Access.
    LaunchShortcutGuide,
    /// Open the Shortcut Guide overlay after holding the Windows key.
    HoldWinShowGuide,
    /// Show or hide taskbar numbers when the Windows key is held or released.
    ShowTaskbarIndicators(bool),
    /// Explicitly start screen dropper from inside the already-open Color Picker Editor.
    PickColorFromEditor,
    /// Open Color Picker editor with a picked or selected color near the click position.
    OpenColorEditor {
        color: RgbColor,
        cursor_pos: Option<(i32, i32)>,
    },
    /// Exit application cleanly.
    Quit,
}
