#![windows_subsystem = "windows"]

mod border_picker;
mod combo;
mod ruler;
mod tray;

use crossbeam_channel::{Sender, unbounded};
use parking_lot::RwLock;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rusttoys_always_on_top::AlwaysOnTopModule;
use rusttoys_color_picker::ColorPickerModule;
use rusttoys_core::{
    AppConfig, AppEvent, ColorFormat, ColorPickerActivation, HotkeySpec, LanguagePreference,
    Modifiers, ModuleId, ModuleRegistry, PowerModule, RgbColor, ThemePreference,
};
use rusttoys_ui::{
    ColorEditorWindow, ColorFormatRow, ConflictGroupItem, ConflictModuleEntry, ConflictsWindow,
    HistorySwatch, I18n, MainWindow, SearchHit, ShadeItem, Theme, TrayFlyoutWindow,
};
use rusttoys_winapi::autostart::{is_autostart_enabled, set_autostart};
use rusttoys_winapi::clipboard::copy_text_to_clipboard;
use rusttoys_winapi::hotkey::{
    HotkeyManager, RecorderEvent, clear_recorder_held_mods, feed_recorder_vk,
    is_known_windows_system_hotkey, probe_system_hotkey_conflict, start_hotkey_recording,
    stop_hotkey_recording,
};
use rusttoys_winapi::instance::SingleInstanceGuard;
use rusttoys_winapi::theme::{is_system_chinese, is_system_dark_mode, set_window_rounded_corners};
use rusttoys_winapi::window::{
    SystemMenuAction, enable_per_monitor_dpi_awareness, open_external_url,
    position_flyout_bottom_right, position_window_near_point, show_window_system_menu,
};
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{KeyCode, PhysicalKey};
use slint::winit_030::winit::platform::windows::{
    CornerPreference, WindowAttributesExtWindows, WindowExtWindows,
};
use slint::winit_030::winit::window::ResizeDirection;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, Color, ComponentHandle, ModelRc, SharedString, Timer, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

const FLYOUT_W: i32 = 388;
const FLYOUT_H: i32 = 468;
const COLOR_EDITOR_W: i32 = 416;
const COLOR_EDITOR_H: i32 = 368;
const WIN_SHORTCUTS_DOCS_URL: &str = "https://support.microsoft.com/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec";

thread_local! {
    static FLYOUT_LAST_CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    static UI_MAIN_SLOT: RefCell<Option<Rc<RefCell<Option<MainWindow>>>>> = const { RefCell::new(None) };
    static UI_EDITOR_SLOT: RefCell<Option<Rc<RefCell<Option<ColorEditorWindow>>>>> = const { RefCell::new(None) };
    static UI_FLYOUT_SLOT: RefCell<Option<Rc<RefCell<Option<TrayFlyoutWindow>>>>> = const { RefCell::new(None) };
    static UI_CONFLICTS_SLOT: RefCell<Option<Rc<RefCell<Option<ConflictsWindow>>>>> = const { RefCell::new(None) };
    static UI_TRAY_HANDLE: RefCell<Option<Rc<tray::TrayHandle>>> = const { RefCell::new(None) };
}

#[derive(Debug, Clone)]
struct DetectedConflictGroup {
    hotkey: HotkeySpec,
    ignored: bool,
    /// Module indices: 0 = Window Pinner (Always on Top), 1 = Color Picker, 2 = Screen Ruler.
    modules: Vec<i32>,
    has_system_conflict: bool,
}

fn encode_hotkey_id(spec: &HotkeySpec) -> String {
    let m = spec.modifiers;
    format!(
        "{}:{}:{}:{}:{}",
        u8::from(m.win),
        u8::from(m.ctrl),
        u8::from(m.alt),
        u8::from(m.shift),
        spec.vk
    )
}

fn decode_hotkey_id(id: &str) -> Option<HotkeySpec> {
    let mut parts = id.split(':');
    let win = parts.next()?.parse::<u8>().ok()? != 0;
    let ctrl = parts.next()?.parse::<u8>().ok()? != 0;
    let alt = parts.next()?.parse::<u8>().ok()? != 0;
    let shift = parts.next()?.parse::<u8>().ok()? != 0;
    let vk = parts.next()?.parse::<u32>().ok()?;
    Some(HotkeySpec::new(Modifiers::new(win, ctrl, alt, shift), vk))
}

struct SharedAppState {
    config: RwLock<AppConfig>,
    config_path: PathBuf,
    aot: Arc<AlwaysOnTopModule>,
    color_picker: Arc<ColorPickerModule>,
    hotkeys: HotkeyManager,
    event_tx: Sender<AppEvent>,
}

impl SharedAppState {
    fn resolve_dark_theme(&self) -> bool {
        match self.config.read().general.theme {
            ThemePreference::System => is_system_dark_mode(),
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        }
    }

    fn resolve_english(&self) -> bool {
        match self.config.read().general.language {
            LanguagePreference::System => !is_system_chinese(),
            LanguagePreference::ZhCn => false,
            LanguagePreference::EnUs => true,
        }
    }

    fn collect_hotkey_conflicts(&self) -> Vec<DetectedConflictGroup> {
        let cfg = self.config.read();
        let failed = self.hotkeys.failed_modules();

        let mut entries: Vec<(i32, ModuleId, HotkeySpec)> = Vec::new();
        if cfg.always_on_top.enabled && !cfg.always_on_top.hotkey.modifiers.is_empty() {
            entries.push((0, ModuleId::AlwaysOnTop, cfg.always_on_top.hotkey.clone()));
        }
        if cfg.color_picker.enabled && !cfg.color_picker.hotkey.modifiers.is_empty() {
            entries.push((1, ModuleId::ColorPicker, cfg.color_picker.hotkey.clone()));
        }

        if cfg.screen_ruler.enabled && !cfg.screen_ruler.hotkey.modifiers.is_empty() {
            entries.push((2, ModuleId::ScreenRuler, cfg.screen_ruler.hotkey.clone()));
        }

        let mut grouped: Vec<(HotkeySpec, Vec<(i32, ModuleId)>)> = Vec::new();
        for (idx, mid, spec) in entries {
            if let Some((_, list)) = grouped.iter_mut().find(|(k, _)| *k == spec) {
                list.push((idx, mid));
            } else {
                grouped.push((spec, vec![(idx, mid)]));
            }
        }

        let mut conflicts = Vec::new();
        for (spec, mods) in grouped {
            let internal_conflict = mods.len() > 1;
            // If the first module in this group failed OS RegisterHotKey, the OS or another app owns it.
            let first_failed_os = mods.first().is_some_and(|(_, mid)| failed.contains(mid));
            let has_system_conflict = is_known_windows_system_hotkey(&spec) || first_failed_os;

            if internal_conflict || has_system_conflict {
                let ignored = cfg.general.ignored_conflict_hotkeys.contains(&spec);
                conflicts.push(DetectedConflictGroup {
                    hotkey: spec,
                    ignored,
                    modules: mods.into_iter().map(|(idx, _)| idx).collect(),
                    has_system_conflict,
                });
            }
        }
        conflicts
    }

    fn count_hotkey_conflicts(&self) -> i32 {
        self.collect_hotkey_conflicts()
            .into_iter()
            .filter(|g| !g.ignored)
            .count() as i32
    }

    fn sync_hotkeys(&self) {
        let cfg = self.config.read();
        let mut active = Vec::new();
        if cfg.always_on_top.enabled {
            active.push((ModuleId::AlwaysOnTop, cfg.always_on_top.hotkey.clone()));
        }
        if cfg.color_picker.enabled {
            active.push((ModuleId::ColorPicker, cfg.color_picker.hotkey.clone()));
        }
        if cfg.screen_ruler.enabled {
            active.push((ModuleId::ScreenRuler, cfg.screen_ruler.hotkey.clone()));
        }
        drop(cfg);
        self.hotkeys.update_hotkeys_sync(active);
    }

    fn save_and_apply(&self, new_cfg: AppConfig) {
        let _ = new_cfg.save(&self.config_path);
        let _ = set_autostart(new_cfg.general.run_at_startup);
        self.aot.apply_config(&new_cfg);
        self.color_picker.apply_config(&new_cfg);
        *self.config.write() = new_cfg;
        self.sync_hotkeys();
    }
}

fn apply_theme(theme: Theme<'_>, dark: bool) {
    theme.invoke_apply_dark(dark);
    theme.set_motion(rusttoys_winapi::theme::animations_enabled());
}

fn set_utilities_sort(state: &Arc<SharedAppState>, by_status: bool) {
    {
        let mut cfg = state.config.write();
        cfg.general.utilities_sort_by_status = by_status;
        let _ = cfg.save(&state.config_path);
    }
    sync_all_windows_appearance_and_state(state);
}

fn sync_tray_utilities(state: &SharedAppState) {
    UI_FLYOUT_SLOT.with(|c| {
        if let Some(slot) = c.borrow().as_ref()
            && let Some(win) = slot.borrow().as_ref()
        {
            populate_utilities(win, state);
        }
    });
}

fn populate_utilities(win: &TrayFlyoutWindow, state: &SharedAppState) {
    let cfg = state.config.read();
    win.set_sort_by_status(cfg.general.utilities_sort_by_status);
    win.set_aot_enabled(cfg.always_on_top.enabled);
    win.set_cp_enabled(cfg.color_picker.enabled);
    win.set_ruler_enabled(cfg.screen_ruler.enabled);
}

fn sync_all_windows_appearance_and_state(state: &Arc<SharedAppState>) {
    let dark = state.resolve_dark_theme();
    let en = state.resolve_english();

    UI_TRAY_HANDLE.with(|c| {
        if let Some(tray) = c.borrow().as_ref() {
            tray.set_english(en);
        }
    });

    UI_MAIN_SLOT.with(|c| {
        if let Some(slot) = c.borrow().as_ref()
            && let Some(w) = slot.borrow().as_ref()
        {
            populate_main_window(w, state);
        }
    });

    UI_CONFLICTS_SLOT.with(|c| {
        if let Some(slot) = c.borrow().as_ref()
            && let Some(w) = slot.borrow().as_ref()
        {
            populate_conflicts_window(w, state);
        }
    });

    UI_FLYOUT_SLOT.with(|c| {
        if let Some(slot) = c.borrow().as_ref()
            && let Some(w) = slot.borrow().as_ref()
        {
            populate_utilities(w, state);
            apply_theme(w.global::<Theme>(), dark);
            w.global::<I18n>().set_en(en);
        }
    });

    UI_EDITOR_SLOT.with(|c| {
        if let Some(slot) = c.borrow().as_ref()
            && let Some(w) = slot.borrow().as_ref()
        {
            apply_theme(w.global::<Theme>(), dark);
            w.global::<I18n>().set_en(en);
        }
    });
}

fn slint_hwnd(window: &slint::Window) -> Option<HWND> {
    let wh = window.window_handle();
    if let Ok(handle) = wh.window_handle()
        && let RawWindowHandle::Win32(h) = handle.as_raw()
    {
        return Some(HWND(h.hwnd.get() as *mut core::ffi::c_void));
    }
    None
}

fn apply_win11_chrome(window: &slint::Window, focus: bool) {
    let _ = window.with_winit_window(|ww| {
        ww.set_corner_preference(CornerPreference::Round);
        ww.set_undecorated_shadow(true);
        if focus {
            ww.focus_window();
        }
    });
    if let Some(hwnd) = slint_hwnd(window) {
        set_window_rounded_corners(hwnd);
    }
}

fn winit_keycode_to_vk(code: KeyCode) -> Option<u32> {
    Some(match code {
        KeyCode::SuperLeft => 0x5B,
        KeyCode::SuperRight => 0x5C,
        KeyCode::ControlLeft => 0xA2,
        KeyCode::ControlRight => 0xA3,
        KeyCode::AltLeft => 0xA4,
        KeyCode::AltRight => 0xA5,
        KeyCode::ShiftLeft => 0xA0,
        KeyCode::ShiftRight => 0xA1,
        KeyCode::KeyA => 0x41,
        KeyCode::KeyB => 0x42,
        KeyCode::KeyC => 0x43,
        KeyCode::KeyD => 0x44,
        KeyCode::KeyE => 0x45,
        KeyCode::KeyF => 0x46,
        KeyCode::KeyG => 0x47,
        KeyCode::KeyH => 0x48,
        KeyCode::KeyI => 0x49,
        KeyCode::KeyJ => 0x4A,
        KeyCode::KeyK => 0x4B,
        KeyCode::KeyL => 0x4C,
        KeyCode::KeyM => 0x4D,
        KeyCode::KeyN => 0x4E,
        KeyCode::KeyO => 0x4F,
        KeyCode::KeyP => 0x50,
        KeyCode::KeyQ => 0x51,
        KeyCode::KeyR => 0x52,
        KeyCode::KeyS => 0x53,
        KeyCode::KeyT => 0x54,
        KeyCode::KeyU => 0x55,
        KeyCode::KeyV => 0x56,
        KeyCode::KeyW => 0x57,
        KeyCode::KeyX => 0x58,
        KeyCode::KeyY => 0x59,
        KeyCode::KeyZ => 0x5A,
        KeyCode::Digit0 => 0x30,
        KeyCode::Digit1 => 0x31,
        KeyCode::Digit2 => 0x32,
        KeyCode::Digit3 => 0x33,
        KeyCode::Digit4 => 0x34,
        KeyCode::Digit5 => 0x35,
        KeyCode::Digit6 => 0x36,
        KeyCode::Digit7 => 0x37,
        KeyCode::Digit8 => 0x38,
        KeyCode::Digit9 => 0x39,
        KeyCode::Numpad0 => 0x60,
        KeyCode::Numpad1 => 0x61,
        KeyCode::Numpad2 => 0x62,
        KeyCode::Numpad3 => 0x63,
        KeyCode::Numpad4 => 0x64,
        KeyCode::Numpad5 => 0x65,
        KeyCode::Numpad6 => 0x66,
        KeyCode::Numpad7 => 0x67,
        KeyCode::Numpad8 => 0x68,
        KeyCode::Numpad9 => 0x69,
        KeyCode::F1 => 0x70,
        KeyCode::F2 => 0x71,
        KeyCode::F3 => 0x72,
        KeyCode::F4 => 0x73,
        KeyCode::F5 => 0x74,
        KeyCode::F6 => 0x75,
        KeyCode::F7 => 0x76,
        KeyCode::F8 => 0x77,
        KeyCode::F9 => 0x78,
        KeyCode::F10 => 0x79,
        KeyCode::F11 => 0x7A,
        KeyCode::F12 => 0x7B,
        KeyCode::Space => 0x20,
        KeyCode::Tab => 0x09,
        KeyCode::Escape => 0x1B,
        KeyCode::Backspace => 0x08,
        KeyCode::Delete => 0x2E,
        KeyCode::Insert => 0x2D,
        KeyCode::Home => 0x24,
        KeyCode::End => 0x23,
        KeyCode::PageUp => 0x21,
        KeyCode::PageDown => 0x22,
        KeyCode::ArrowLeft => 0x25,
        KeyCode::ArrowUp => 0x26,
        KeyCode::ArrowRight => 0x27,
        KeyCode::ArrowDown => 0x28,
        KeyCode::Backquote => 0xC0,
        KeyCode::Minus => 0xBD,
        KeyCode::Equal => 0xBB,
        KeyCode::BracketLeft => 0xDB,
        KeyCode::BracketRight => 0xDD,
        KeyCode::Backslash => 0xDC,
        KeyCode::Semicolon => 0xBA,
        KeyCode::Quote => 0xDE,
        KeyCode::Comma => 0xBC,
        KeyCode::Period => 0xBE,
        KeyCode::Slash => 0xBF,
        _ => return None,
    })
}

fn hotkey_to_key_model(mods: Modifiers, vk: u32) -> ModelRc<SharedString> {
    let mut parts: Vec<SharedString> = Vec::with_capacity(5);
    if mods.win {
        parts.push(SharedString::from("Win"));
    }
    if mods.ctrl {
        parts.push(SharedString::from("Ctrl"));
    }
    if mods.alt {
        parts.push(SharedString::from("Alt"));
    }
    if mods.shift {
        parts.push(SharedString::from("Shift"));
    }
    if vk != 0 {
        parts.push(SharedString::from(rusttoys_core::config::vk_to_name(vk)));
    }
    ModelRc::new(VecModel::from(parts))
}

fn default_hotkey_for_target(target: i32) -> HotkeySpec {
    if target == 2 {
        rusttoys_core::ScreenRulerSettings::default().hotkey
    } else if target == 0 {
        HotkeySpec::new(Modifiers::new(true, true, false, false), 0x54) // Win+Ctrl+T
    } else {
        HotkeySpec::new(Modifiers::new(true, false, false, true), 0x43) // Win+Shift+C
    }
}

fn evaluate_hotkey_candidate(
    state: &SharedAppState,
    target: i32,
    spec: &HotkeySpec,
) -> (bool, String) {
    let en = state.resolve_english();
    if spec.modifiers.is_empty() {
        return (
            false,
            if en {
                "Shortcuts must start with the Windows key, Ctrl, Alt, or Shift.".to_string()
            } else {
                "快捷方式应以 Windows 键、Ctrl、Alt 或 Shift 开头。".to_string()
            },
        );
    }

    let cfg = state.config.read();
    if target != 1 && cfg.color_picker.hotkey == *spec {
        return (
            true,
            if en {
                "This shortcut is already assigned to Color Picker.".to_string()
            } else {
                "此快捷方式已分配给“颜色选取器”。".to_string()
            },
        );
    }
    if target != 0 && cfg.always_on_top.hotkey == *spec {
        return (
            true,
            if en {
                "This shortcut is already assigned to Window Pinner.".to_string()
            } else {
                "此快捷方式已分配给“窗口置顶器”。".to_string()
            },
        );
    }
    if target != 2 && cfg.screen_ruler.hotkey == *spec {
        return (
            true,
            if en {
                "This shortcut is already assigned to Screen Ruler."
            } else {
                "此快捷方式已分配给“屏幕标尺”。"
            }
            .into(),
        );
    }
    drop(cfg);

    if let Some(conflict_msg) = probe_system_hotkey_conflict(spec, en) {
        return (true, conflict_msg.to_string());
    }

    (true, String::new())
}

#[derive(Default)]
struct HotkeyDialogState {
    target: i32,
    candidate: Option<HotkeySpec>,
}

fn default_format_to_idx(fmt: ColorFormat) -> i32 {
    match fmt {
        ColorFormat::Hex => 0,
        ColorFormat::Rgb => 1,
        ColorFormat::Hsl => 2,
        ColorFormat::Hsv => 3,
        ColorFormat::Cmyk => 4,
        _ => 0,
    }
}

fn idx_to_default_format(idx: i32) -> ColorFormat {
    match idx {
        1 => ColorFormat::Rgb,
        2 => ColorFormat::Hsl,
        3 => ColorFormat::Hsv,
        4 => ColorFormat::Cmyk,
        _ => ColorFormat::Hex,
    }
}

fn rgb_to_slint(c: RgbColor) -> Color {
    Color::from_rgb_u8(c.r, c.g, c.b)
}

fn search_settings(query: &str, is_en: bool) -> ModelRc<SearchHit> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return ModelRc::new(VecModel::<SearchHit>::default());
    }

    const INDEX: &[(&str, &str, &str, &str, &str, i32)] = &[
        (
            "开机自启动",
            "Run at startup",
            "常规",
            "General",
            "开机 自启 startup run boot autostart",
            1,
        ),
        (
            "语言",
            "Language",
            "常规",
            "General",
            "语言 中文 英文 language i18n locale english chinese",
            1,
        ),
        (
            "主题",
            "Theme",
            "常规",
            "General",
            "主题 颜色 外观 深色 浅色 theme dark light appearance",
            1,
        ),
        (
            "启动时最小化到系统托盘",
            "Start minimized to system tray",
            "常规",
            "General",
            "托盘 最小化 tray minimized background",
            1,
        ),
        (
            "窗口置顶器",
            "Window Pinner",
            "窗口置顶器",
            "Window Pinner",
            "always on top 置顶 固定 窗口置顶器 window pinner pin",
            2,
        ),
        (
            "激活快捷键",
            "Activation shortcut",
            "窗口置顶器",
            "Window Pinner",
            "快捷键 hotkey shortcut 置顶 win ctrl t",
            2,
        ),
        (
            "让已置顶的窗口周围显示边框",
            "Show a border around the pinned window",
            "窗口置顶器",
            "Window Pinner",
            "边框 颜色模式 不透明度 粗细 圆角 border opacity thickness rounded",
            2,
        ),
        (
            "固定窗口时播放声音",
            "Play a sound when pinning a window",
            "窗口置顶器",
            "Window Pinner",
            "声音 音效 提示音 sound audio beep",
            2,
        ),
        (
            "排除的应用",
            "Excluded apps",
            "窗口置顶器",
            "Window Pinner",
            "排除 忽略 进程 excluded apps outlook explorer",
            2,
        ),
        (
            "启用颜色选取器",
            "Enable Color Picker",
            "颜色选取器",
            "Color Picker",
            "color picker 颜色 选取器 取色 吸管 eyedropper",
            3,
        ),
        (
            "激活快捷键",
            "Activation shortcut",
            "颜色选取器",
            "Color Picker",
            "快捷键 hotkey shortcut 取色 win shift c",
            3,
        ),
        (
            "激活行为",
            "Activation behavior",
            "颜色选取器",
            "Color Picker",
            "激活 行为 编辑器 activation behavior editor",
            3,
        ),
        (
            "默认颜色格式",
            "Default color format",
            "颜色选取器",
            "Color Picker",
            "默认 格式 hex rgb hsl hsv cmyk format",
            3,
        ),
        (
            "屏幕标尺",
            "Screen Ruler",
            "屏幕标尺",
            "Screen Ruler",
            "测量 距离 边界 间距 水平 垂直 像素 边缘检测 标尺 快捷键 ruler measure pixels spacing bounds shortcut",
            4,
        ),
        (
            "主页",
            "Home",
            "RustToys",
            "RustToys",
            "主页 home 快速访问 实用程序 冲突 quick access utilities conflicts rusttoys",
            0,
        ),
    ];

    let hits: Vec<SearchHit> = INDEX
        .iter()
        .filter(|(zh_t, en_t, zh_s, en_s, kw, _)| {
            zh_t.to_ascii_lowercase().contains(&q)
                || en_t.to_ascii_lowercase().contains(&q)
                || zh_s.to_ascii_lowercase().contains(&q)
                || en_s.to_ascii_lowercase().contains(&q)
                || kw.contains(&q)
        })
        .take(6)
        .map(|(zh_t, en_t, zh_s, en_s, _, page)| SearchHit {
            title: SharedString::from(if is_en { *en_t } else { *zh_t }),
            subtitle: SharedString::from(if is_en { *en_s } else { *zh_s }),
            target_page: *page,
        })
        .collect();

    ModelRc::new(VecModel::from(hits))
}

fn build_cp_settings_format_model(enabled_formats: &[ColorFormat]) -> ModelRc<ColorFormatRow> {
    let sample = RgbColor::new(0, 120, 212);
    let rows: Vec<ColorFormatRow> = ColorFormat::ALL
        .iter()
        .map(|&f| ColorFormatRow {
            id: SharedString::from(f.id()),
            label: SharedString::from(f.label()),
            value: SharedString::from(f.format(sample)),
            enabled: enabled_formats.contains(&f),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn populate_main_window(win: &MainWindow, state: &Arc<SharedAppState>) {
    let cfg = state.config.read().clone();
    apply_theme(win.global::<Theme>(), state.resolve_dark_theme());
    win.global::<I18n>().set_en(state.resolve_english());

    win.set_conflict_count(state.count_hotkey_conflicts());

    // General
    win.set_sort_by_status(cfg.general.utilities_sort_by_status);
    win.set_run_at_startup(cfg.general.run_at_startup);
    win.set_app_version(concat!("v", env!("CARGO_PKG_VERSION")).into());
    win.set_start_minimized(cfg.general.start_minimized_to_tray);
    win.set_language_mode(match cfg.general.language {
        LanguagePreference::System => 0,
        LanguagePreference::ZhCn => 1,
        LanguagePreference::EnUs => 2,
    });
    win.set_theme_mode(match cfg.general.theme {
        ThemePreference::System => 0,
        ThemePreference::Light => 1,
        ThemePreference::Dark => 2,
    });

    // Always on Top
    win.set_aot_enabled(cfg.always_on_top.enabled);
    win.set_aot_keys(hotkey_to_key_model(
        cfg.always_on_top.hotkey.modifiers,
        cfg.always_on_top.hotkey.vk,
    ));
    win.set_aot_show_border(cfg.always_on_top.show_border);
    win.set_aot_use_system_accent(cfg.always_on_top.use_system_accent_color);
    win.set_aot_border_color(rgb_to_slint(cfg.always_on_top.border_color));
    win.set_aot_border_opacity(cfg.always_on_top.border_opacity.clamp(10, 100) as i32);
    win.set_aot_border_thickness(cfg.always_on_top.border_thickness as i32);
    win.set_aot_round_corners(cfg.always_on_top.round_corners);
    win.set_aot_play_sound(cfg.always_on_top.play_sound);
    win.set_aot_excluded_text(SharedString::from(
        cfg.always_on_top.excluded_apps.join("\n"),
    ));

    let r = &cfg.screen_ruler;
    win.set_ruler_enabled(r.enabled);
    win.set_ruler_keys(hotkey_to_key_model(r.hotkey.modifiers, r.hotkey.vk));
    win.set_ruler_mode(r.mode.min(4) as i32);
    win.set_ruler_channel(r.per_channel);
    win.set_ruler_units(r.units.min(4) as i32);
    win.set_ruler_feet(r.feet);
    win.set_ruler_color(rgb_to_slint(r.line_color));

    // Color Picker
    win.set_cp_enabled(cfg.color_picker.enabled);
    win.set_cp_keys(hotkey_to_key_model(
        cfg.color_picker.hotkey.modifiers,
        cfg.color_picker.hotkey.vk,
    ));
    win.set_cp_activation_behavior(match cfg.color_picker.activation_behavior {
        ColorPickerActivation::PickAndOpenEditor => 0,
        ColorPickerActivation::OpenEditorOnly => 1,
        ColorPickerActivation::PickOnly => 2,
    });
    win.set_cp_default_format_idx(default_format_to_idx(cfg.color_picker.default_format));
    win.set_cp_formats(build_cp_settings_format_model(
        &cfg.color_picker.enabled_formats,
    ));
}

fn open_or_focus_main_window(
    slot: &Rc<RefCell<Option<MainWindow>>>,
    state: &Arc<SharedAppState>,
    target_page: Option<i32>,
) {
    if let Some(existing) = slot.borrow().as_ref() {
        populate_main_window(existing, state);
        if let Some(p) = target_page {
            existing.set_active_page(p);
        }
        let _ = existing.show();
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let Ok(win) = MainWindow::new() else {
        return;
    };
    let st = Arc::clone(state);
    win.on_sort_changed(move |v| set_utilities_sort(&st, v));
    populate_main_window(&win, state);
    if let Some(p) = target_page {
        win.set_active_page(p);
    }

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    let _ = ww.drag_window();
                });
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_resize_window(move |dir_code| {
            let dir = match dir_code {
                0 => ResizeDirection::West,
                1 => ResizeDirection::East,
                2 => ResizeDirection::North,
                3 => ResizeDirection::South,
                4 => ResizeDirection::NorthWest,
                5 => ResizeDirection::NorthEast,
                6 => ResizeDirection::SouthWest,
                _ => ResizeDirection::SouthEast,
            };
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    let _ = ww.drag_resize_window(dir);
                });
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_minimize_window(move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    ww.set_minimized(true);
                });
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_toggle_maximize_window(move || {
            if let Some(w) = weak.upgrade() {
                let mut next_max = false;
                let _ = w.window().with_winit_window(|ww| {
                    next_max = !ww.is_maximized();
                    ww.set_maximized(next_max);
                });
                w.set_is_maximized(next_max);
            }
        });
    }
    {
        let slot_clone = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.on_close_window(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            if let Some(w) = slot_clone.borrow_mut().take() {
                let _ = w.hide();
            }
        });
    }
    {
        let weak = win.as_weak();
        let slot_clone = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.on_show_titlebar_menu(move || {
            if let Some(w) = weak.upgrade()
                && let Some(hwnd) = slint_hwnd(w.window())
            {
                match show_window_system_menu(hwnd, w.get_is_maximized()) {
                    Some(SystemMenuAction::Restore) => {
                        let _ = w.window().with_winit_window(|ww| ww.set_maximized(false));
                        w.set_is_maximized(false);
                    }
                    Some(SystemMenuAction::Minimize) => {
                        let _ = w.window().with_winit_window(|ww| ww.set_minimized(true));
                    }
                    Some(SystemMenuAction::Maximize) => {
                        let _ = w.window().with_winit_window(|ww| ww.set_maximized(true));
                        w.set_is_maximized(true);
                    }
                    Some(SystemMenuAction::Close) => {
                        stop_hotkey_recording();
                        st_close.sync_hotkeys();
                        if let Some(mw) = slot_clone.borrow_mut().take() {
                            let _ = mw.hide();
                        }
                    }
                    Some(SystemMenuAction::HandledByOs) | None => {}
                }
            }
        });
    }

    {
        let weak = win.as_weak();
        win.window().on_winit_window_event(move |ww, ev| {
            if let WindowEvent::KeyboardInput { event, .. } = ev
                && let Some(w) = weak.upgrade()
                && w.get_hotkey_dialog_open()
            {
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(vk) = winit_keycode_to_vk(code)
                {
                    let pressed = event.state == ElementState::Pressed;
                    if !event.repeat || !pressed {
                        let _ = feed_recorder_vk(vk, pressed);
                    }
                }
                return EventResult::PreventDefault;
            }
            if matches!(ev, WindowEvent::Focused(false)) {
                clear_recorder_held_mods();
            }
            if matches!(ev, WindowEvent::Resized(_))
                && let Some(w) = weak.upgrade()
            {
                w.set_is_maximized(ww.is_maximized());
            }
            EventResult::Propagate
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_search_changed(move |q| {
            if let Some(w) = weak.upgrade() {
                w.set_search_results(search_settings(&q, st.resolve_english()));
            }
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_general_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            cfg.general.run_at_startup = w.get_run_at_startup();
            cfg.general.start_minimized_to_tray = w.get_start_minimized();
            cfg.general.language = match w.get_language_mode() {
                1 => LanguagePreference::ZhCn,
                2 => LanguagePreference::EnUs,
                _ => LanguagePreference::System,
            };
            cfg.general.theme = match w.get_theme_mode() {
                1 => ThemePreference::Light,
                2 => ThemePreference::Dark,
                _ => ThemePreference::System,
            };
            st.save_and_apply(cfg);
            sync_all_windows_appearance_and_state(&st);
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_aot_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            cfg.always_on_top.enabled = w.get_aot_enabled();
            cfg.always_on_top.show_border = w.get_aot_show_border();
            cfg.always_on_top.use_system_accent_color = w.get_aot_use_system_accent();
            cfg.always_on_top.border_opacity = w.get_aot_border_opacity().clamp(10, 100) as u8;
            cfg.always_on_top.border_thickness = w.get_aot_border_thickness().clamp(1, 16) as u32;
            cfg.always_on_top.round_corners = w.get_aot_round_corners();
            cfg.always_on_top.play_sound = w.get_aot_play_sound();
            cfg.always_on_top.excluded_apps = w
                .get_aot_excluded_text()
                .split(['\n', '\r', ','])
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            st.save_and_apply(cfg);
            sync_tray_utilities(&st);
            w.set_conflict_count(st.count_hotkey_conflicts());
            UI_CONFLICTS_SLOT.with(|c| {
                if let Some(slot) = c.borrow().as_ref()
                    && let Some(cw) = slot.borrow().as_ref()
                {
                    populate_conflicts_window(cw, &st);
                }
            });
        });
    }

    // Hotkey Recording Modal Dialog state & callbacks
    let hk_dialog_state: Rc<RefCell<HotkeyDialogState>> =
        Rc::new(RefCell::new(HotkeyDialogState::default()));

    thread_local! {
        static HK_DIALOG_STATE: RefCell<Option<Rc<RefCell<HotkeyDialogState>>>> = const { RefCell::new(None) };
    }
    HK_DIALOG_STATE.with(|c| *c.borrow_mut() = Some(Rc::clone(&hk_dialog_state)));

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let dlg_st = Rc::clone(&hk_dialog_state);
        win.on_open_hotkey_dialog(move |target| {
            let Some(w) = weak.upgrade() else { return };
            // Pause this app's own hotkeys before probing so self-registration never false-positives
            st.hotkeys.update_hotkeys_sync(Vec::new());

            let current = {
                let cfg = st.config.read();
                if target == 2 {
                    cfg.screen_ruler.hotkey.clone()
                } else if target == 0 {
                    cfg.always_on_top.hotkey.clone()
                } else {
                    cfg.color_picker.hotkey.clone()
                }
            };
            let (can_save, warning) = evaluate_hotkey_candidate(&st, target, &current);
            {
                let mut ds = dlg_st.borrow_mut();
                ds.target = target;
                ds.candidate = Some(current.clone());
            }

            w.set_hk_dialog_keys(hotkey_to_key_model(current.modifiers, current.vk));
            w.set_hk_dialog_can_save(can_save);
            w.set_hk_dialog_warning(SharedString::from(warning));
            w.set_hotkey_dialog_open(true);

            if let Some(hwnd) = slint_hwnd(w.window()) {
                let st_cb = Arc::clone(&st);
                let weak_cb = w.as_weak();
                start_hotkey_recording(hwnd, move |ev| {
                    let st_ui = Arc::clone(&st_cb);
                    let weak_ui = weak_cb.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(w_ui) = weak_ui.upgrade() else {
                            stop_hotkey_recording();
                            return;
                        };
                        if !w_ui.get_hotkey_dialog_open() {
                            return;
                        }
                        match ev {
                            RecorderEvent::Cancel => {
                                stop_hotkey_recording();
                                w_ui.set_hotkey_dialog_open(false);
                                st_ui.sync_hotkeys();
                            }
                            RecorderEvent::Chord { modifiers, vk } => {
                                w_ui.set_hk_dialog_keys(hotkey_to_key_model(modifiers, vk));
                                if vk == 0 {
                                    // Live preview while only modifier keys are held
                                    HK_DIALOG_STATE.with(|c| {
                                        if let Some(ds) = c.borrow().as_ref() {
                                            ds.borrow_mut().candidate = None;
                                        }
                                    });
                                    w_ui.set_hk_dialog_can_save(false);
                                    w_ui.set_hk_dialog_warning(SharedString::default());
                                } else {
                                    let spec = HotkeySpec::new(modifiers, vk);
                                    let tgt = HK_DIALOG_STATE.with(|c| {
                                        c.borrow()
                                            .as_ref()
                                            .map(|ds| ds.borrow().target)
                                            .unwrap_or(0)
                                    });
                                    let (ok, warn) = evaluate_hotkey_candidate(&st_ui, tgt, &spec);
                                    HK_DIALOG_STATE.with(|c| {
                                        if let Some(ds) = c.borrow().as_ref() {
                                            ds.borrow_mut().candidate =
                                                if ok { Some(spec) } else { None };
                                        }
                                    });
                                    w_ui.set_hk_dialog_can_save(ok);
                                    w_ui.set_hk_dialog_warning(SharedString::from(warn));
                                }
                            }
                        }
                    });
                });
            }
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let dlg_st = Rc::clone(&hk_dialog_state);
        win.on_hotkey_dialog_reset(move || {
            let Some(w) = weak.upgrade() else { return };
            let target = dlg_st.borrow().target;
            let def = default_hotkey_for_target(target);
            let (ok, warn) = evaluate_hotkey_candidate(&st, target, &def);
            dlg_st.borrow_mut().candidate = Some(def.clone());
            w.set_hk_dialog_keys(hotkey_to_key_model(def.modifiers, def.vk));
            w.set_hk_dialog_can_save(ok);
            w.set_hk_dialog_warning(SharedString::from(warn));
        });
    }

    {
        let weak = win.as_weak();
        let dlg_st = Rc::clone(&hk_dialog_state);
        win.on_hotkey_dialog_clear(move || {
            let Some(w) = weak.upgrade() else { return };
            dlg_st.borrow_mut().candidate = None;
            w.set_hk_dialog_keys(ModelRc::new(VecModel::<SharedString>::default()));
            w.set_hk_dialog_can_save(false);
            w.set_hk_dialog_warning(SharedString::default());
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let dlg_st = Rc::clone(&hk_dialog_state);
        win.on_hotkey_dialog_save(move || {
            stop_hotkey_recording();
            let Some(w) = weak.upgrade() else {
                st.sync_hotkeys();
                return;
            };
            let (target, cand) = {
                let ds = dlg_st.borrow();
                (ds.target, ds.candidate.clone())
            };
            if let Some(hk) = cand {
                let mut cfg = st.config.read().clone();
                if target == 2 {
                    cfg.screen_ruler.hotkey = hk;
                } else if target == 0 {
                    cfg.always_on_top.hotkey = hk.clone();
                    w.set_aot_keys(hotkey_to_key_model(hk.modifiers, hk.vk));
                } else {
                    cfg.color_picker.hotkey = hk.clone();
                    w.set_cp_keys(hotkey_to_key_model(hk.modifiers, hk.vk));
                }
                st.save_and_apply(cfg);
                sync_all_windows_appearance_and_state(&st);
            } else {
                st.sync_hotkeys();
            }
            w.set_hotkey_dialog_open(false);
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_hotkey_dialog_cancel(move || {
            stop_hotkey_recording();
            if let Some(w) = weak.upgrade() {
                w.set_hotkey_dialog_open(false);
            }
            st.sync_hotkeys();
        });
    }

    border_picker::install(&win, state);
    {
        let st = state.clone();
        let weak = win.as_weak();
        win.on_ruler_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            let r = &mut cfg.screen_ruler;
            r.enabled = w.get_ruler_enabled();
            r.mode = w.get_ruler_mode().clamp(0, 4) as u8;
            r.per_channel = w.get_ruler_channel();
            r.units = w.get_ruler_units().clamp(0, 4) as u8;
            r.feet = w.get_ruler_feet();
            st.save_and_apply(cfg);
            sync_tray_utilities(&st);
            w.set_conflict_count(st.count_hotkey_conflicts());
        });
        let st = state.clone();
        win.on_ruler_launch(move || {
            let _ = st
                .event_tx
                .send(AppEvent::HotkeyTriggered(ModuleId::ScreenRuler));
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_cp_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            cfg.color_picker.enabled = w.get_cp_enabled();
            cfg.color_picker.activation_behavior = match w.get_cp_activation_behavior() {
                1 => ColorPickerActivation::OpenEditorOnly,
                2 => ColorPickerActivation::PickOnly,
                _ => ColorPickerActivation::PickAndOpenEditor,
            };
            st.save_and_apply(cfg);
            sync_tray_utilities(&st);
            w.set_conflict_count(st.count_hotkey_conflicts());
            UI_CONFLICTS_SLOT.with(|c| {
                if let Some(slot) = c.borrow().as_ref()
                    && let Some(cw) = slot.borrow().as_ref()
                {
                    populate_conflicts_window(cw, &st);
                }
            });
        });
    }

    {
        let st = Arc::clone(state);
        win.on_cp_set_default_format_idx(move |idx| {
            let fmt = idx_to_default_format(idx);
            let mut cfg = st.config.read().clone();
            cfg.color_picker.default_format = fmt;
            st.save_and_apply(cfg);
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_cp_toggle_format(move |id, enabled| {
            let Some(w) = weak.upgrade() else { return };
            if let Some(fmt) = ColorFormat::from_id(&id) {
                let mut cfg = st.config.read().clone();
                if enabled {
                    if !cfg.color_picker.enabled_formats.contains(&fmt) {
                        cfg.color_picker.enabled_formats.push(fmt);
                    }
                } else {
                    cfg.color_picker.enabled_formats.retain(|f| *f != fmt);
                }
                let updated_formats = cfg.color_picker.enabled_formats.clone();
                st.save_and_apply(cfg);
                w.set_cp_formats(build_cp_settings_format_model(&updated_formats));
            }
        });
    }

    {
        let st = Arc::clone(state);
        win.on_cp_launch_picker(move || {
            let _ = st.event_tx.send(AppEvent::LaunchColorPicker);
        });
    }

    {
        let st = Arc::clone(state);
        win.on_open_conflicts_window(move || {
            UI_CONFLICTS_SLOT.with(|c| {
                if let Some(slot) = c.borrow().as_ref() {
                    open_or_focus_conflicts_window(slot, &st);
                }
            });
        });
    }

    {
        let slot_clone = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.window().on_close_requested(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            let _ = slot_clone.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let _ = win.show();
    apply_win11_chrome(win.window(), true);

    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(w) = weak.upgrade() {
                apply_win11_chrome(w.window(), false);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn toggle_or_open_tray_flyout(
    slot: &Rc<RefCell<Option<TrayFlyoutWindow>>>,
    state: &Arc<SharedAppState>,
    initial_view: i32,
    auto_dismiss: bool,
) {
    if let Some(existing) = slot.borrow_mut().take() {
        let _ = existing.hide();
        return;
    }
    if auto_dismiss {
        let recently_closed = FLYOUT_LAST_CLOSED.with(|t| {
            t.get()
                .is_some_and(|at| at.elapsed() < Duration::from_millis(280))
        });
        if recently_closed {
            return;
        }
    }

    let Ok(win) = TrayFlyoutWindow::new() else {
        return;
    };
    apply_theme(win.global::<Theme>(), state.resolve_dark_theme());
    win.global::<I18n>().set_en(state.resolve_english());
    win.set_view_mode(initial_view);
    populate_utilities(&win, state);
    let st = Arc::clone(state);
    win.on_sort_changed(move |v| set_utilities_sort(&st, v));

    {
        let st = Arc::clone(state);
        let sl = Rc::clone(slot);
        win.on_launch_color_picker(move || {
            if let Some(w) = sl.borrow_mut().take() {
                let _ = w.hide();
            }
            let _ = st.event_tx.send(AppEvent::LaunchColorPicker);
        });
    }
    {
        let st = Arc::clone(state);
        let sl = Rc::clone(slot);
        // Bottom settings gear opens 常规设置 (page = 1) per requirement 1
        win.on_open_general_settings(move || {
            if let Some(w) = sl.borrow_mut().take() {
                let _ = w.hide();
            }
            let _ = st.event_tx.send(AppEvent::ShowMainWindowPage(1));
        });
    }
    {
        let st = Arc::clone(state);
        win.on_aot_toggled(move |v| {
            let mut cfg = st.config.read().clone();
            cfg.always_on_top.enabled = v;
            st.save_and_apply(cfg);
            sync_all_windows_appearance_and_state(&st);
        });
    }
    {
        let st = Arc::clone(state);
        win.on_cp_toggled(move |v| {
            let mut cfg = st.config.read().clone();
            cfg.color_picker.enabled = v;
            st.save_and_apply(cfg);
            sync_all_windows_appearance_and_state(&st);
        });
    }

    {
        let st = state.clone();
        let sl = slot.clone();
        win.on_launch_ruler(move || {
            if let Some(w) = sl.borrow_mut().take() {
                let _ = w.hide();
            }
            let _ = st
                .event_tx
                .send(AppEvent::HotkeyTriggered(ModuleId::ScreenRuler));
        });
        let st = state.clone();
        win.on_ruler_toggled(move |v| {
            let mut cfg = st.config.read().clone();
            cfg.screen_ruler.enabled = v;
            st.save_and_apply(cfg);
            sync_all_windows_appearance_and_state(&st);
        });
    }
    if auto_dismiss {
        let opened_at = Instant::now();
        let sl = Rc::clone(slot);
        win.window().on_winit_window_event(move |_ww, ev| {
            if matches!(ev, WindowEvent::Focused(false))
                && opened_at.elapsed() >= Duration::from_millis(250)
            {
                let sl_defer = Rc::clone(&sl);
                Timer::single_shot(Duration::from_millis(10), move || {
                    if let Some(w) = sl_defer.borrow_mut().take() {
                        let _ = w.hide();
                        FLYOUT_LAST_CLOSED.with(|t| t.set(Some(Instant::now())));
                    }
                });
            }
            EventResult::Propagate
        });
    }

    let _ = win.show();

    let style_and_place = |w: &TrayFlyoutWindow| {
        let _ = w.window().with_winit_window(|ww| {
            ww.set_skip_taskbar(true);
            ww.set_corner_preference(CornerPreference::Round);
            ww.set_undecorated_shadow(true);
        });
        if let Some(hwnd) = slint_hwnd(w.window()) {
            set_window_rounded_corners(hwnd);
            position_flyout_bottom_right(hwnd, FLYOUT_W, FLYOUT_H);
            rusttoys_winapi::window::bring_window_to_front(hwnd);
        }
        let _ = w.window().with_winit_window(|ww| {
            ww.focus_window();
        });
    };

    style_and_place(&win);

    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    ww.set_skip_taskbar(true);
                    ww.set_corner_preference(CornerPreference::Round);
                    ww.set_undecorated_shadow(true);
                });
                if let Some(hwnd) = slint_hwnd(w.window()) {
                    set_window_rounded_corners(hwnd);
                    position_flyout_bottom_right(hwnd, FLYOUT_W, FLYOUT_H);
                    rusttoys_winapi::window::bring_window_to_front(hwnd);
                }
                let _ = w.window().with_winit_window(|ww| {
                    ww.focus_window();
                });
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn populate_color_editor(win: &ColorEditorWindow, state: &Arc<SharedAppState>, color: RgbColor) {
    apply_theme(win.global::<Theme>(), state.resolve_dark_theme());
    win.global::<I18n>().set_en(state.resolve_english());

    let shades = color.generate_shades();
    let ordered = [shades[4], shades[3], shades[2], shades[1], shades[0]];
    let shade_items: Vec<ShadeItem> = ordered
        .iter()
        .enumerate()
        .map(|(i, &c)| ShadeItem {
            hex: SharedString::from(c.to_hex()),
            color: rgb_to_slint(c),
            is_center: i == 2,
            dark_text: c.prefers_dark_text(),
        })
        .collect();
    win.set_shades(ModelRc::new(VecModel::from(shade_items)));

    let cfg = state.config.read();
    let history_items: Vec<HistorySwatch> = cfg
        .color_picker
        .color_history
        .iter()
        .take(5)
        .map(|&c| HistorySwatch {
            hex: SharedString::from(c.to_hex()),
            color: rgb_to_slint(c),
            selected: c == color,
        })
        .collect();
    win.set_history(ModelRc::new(VecModel::from(history_items)));

    // Keep enabled formats clean (only supported standard formats)
    let active_formats: Vec<ColorFormat> = cfg
        .color_picker
        .enabled_formats
        .iter()
        .copied()
        .filter(|f| ColorFormat::ALL.contains(f))
        .collect();
    let list = if active_formats.is_empty() {
        vec![ColorFormat::Hex, ColorFormat::Rgb, ColorFormat::Hsl]
    } else {
        active_formats
    };

    let format_rows: Vec<ColorFormatRow> = list
        .iter()
        .map(|&f| ColorFormatRow {
            id: SharedString::from(f.id()),
            label: SharedString::from(f.label()),
            value: SharedString::from(f.format(color)),
            enabled: true,
        })
        .collect();
    win.set_format_rows(ModelRc::new(VecModel::from(format_rows)));
}

fn open_or_update_color_editor(
    slot: &Rc<RefCell<Option<ColorEditorWindow>>>,
    state: &Arc<SharedAppState>,
    color: RgbColor,
    cursor_pos: Option<(i32, i32)>,
) {
    {
        let mut cfg = state.config.read().clone();
        cfg.color_picker.push_history(color);
        let _ = cfg.save(&state.config_path);
        *state.config.write() = cfg;
    }

    if let Some(existing) = slot.borrow().as_ref() {
        populate_color_editor(existing, state, color);
        let _ = existing.show();
        if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(existing.window())) {
            position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
        }
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let Ok(win) = ColorEditorWindow::new() else {
        return;
    };
    populate_color_editor(&win, state, color);

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    let _ = ww.drag_window();
                });
            }
        });
    }
    {
        let sl = Rc::clone(slot);
        win.on_close_window(move || {
            if let Some(w) = sl.borrow_mut().take() {
                let _ = w.hide();
            }
        });
    }
    {
        let st = Arc::clone(state);
        win.on_pick_again(move || {
            let _ = st.event_tx.send(AppEvent::PickColorFromEditor);
        });
    }
    {
        let st = Arc::clone(state);
        win.on_open_settings(move || {
            let _ = st.event_tx.send(AppEvent::ShowMainWindowPage(3));
        });
    }
    {
        win.on_copy_format(move |val| {
            let _ = copy_text_to_clipboard(&val);
        });
    }
    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_select_hex(move |hex| {
            if let (Some(w), Some(c)) = (weak.upgrade(), RgbColor::from_hex(&hex)) {
                populate_color_editor(&w, &st, c);
            }
        });
    }
    {
        let slot_clone = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.window().on_close_requested(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            let _ = slot_clone.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let _ = win.show();
    if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(win.window())) {
        position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
    }
    apply_win11_chrome(win.window(), true);
    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(w.window())) {
                    position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
                }
                apply_win11_chrome(w.window(), false);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn populate_conflicts_window(win: &ConflictsWindow, state: &Arc<SharedAppState>) {
    apply_theme(win.global::<Theme>(), state.resolve_dark_theme());
    let en = state.resolve_english();
    win.global::<I18n>().set_en(en);

    let shortcut_lbl = if en {
        "Activation shortcut"
    } else {
        "激活快捷键"
    };
    let aot_lbl = if en {
        "Window Pinner"
    } else {
        "窗口置顶器"
    };
    let cp_lbl = if en {
        "Color Picker"
    } else {
        "颜色选取器"
    };

    let groups: Vec<ConflictGroupItem> = state
        .collect_hotkey_conflicts()
        .into_iter()
        .map(|g| {
            let entries: Vec<ConflictModuleEntry> = g
                .modules
                .iter()
                .map(|&idx| ConflictModuleEntry {
                    module_idx: idx,
                    shortcut_name: SharedString::from(shortcut_lbl),
                    module_name: SharedString::from(match idx {
                        0 => aot_lbl,
                        1 => cp_lbl,
                        _ if en => "Screen Ruler",
                        _ => "屏幕标尺",
                    }),
                })
                .collect();
            ConflictGroupItem {
                hotkey_id: SharedString::from(encode_hotkey_id(&g.hotkey)),
                keys: hotkey_to_key_model(g.hotkey.modifiers, g.hotkey.vk),
                ignored: g.ignored,
                modules: ModelRc::new(VecModel::from(entries)),
                has_system_conflict: g.has_system_conflict,
            }
        })
        .collect();

    win.set_groups(ModelRc::new(VecModel::from(groups)));
}

fn center_conflicts(dialog: &ConflictsWindow) {
    if let Some(hwnd) = slint_hwnd(dialog.window()) {
        let parent = UI_MAIN_SLOT.with(|slot| {
            let slot = slot.borrow();
            let main = slot.as_ref()?.borrow();
            slint_hwnd(main.as_ref()?.window())
        });
        rusttoys_winapi::window::center_dialog(hwnd, parent);
    }
}

fn open_or_focus_conflicts_window(
    slot: &Rc<RefCell<Option<ConflictsWindow>>>,
    state: &Arc<SharedAppState>,
) {
    if let Some(existing) = slot.borrow().as_ref() {
        populate_conflicts_window(existing, state);
        let _ = existing.show();
        center_conflicts(existing);
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let Ok(win) = ConflictsWindow::new() else {
        return;
    };
    populate_conflicts_window(&win, state);

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    let _ = ww.drag_window();
                });
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_resize_window(move |dir_code| {
            let dir = match dir_code {
                0 => ResizeDirection::West,
                1 => ResizeDirection::East,
                2 => ResizeDirection::North,
                3 => ResizeDirection::South,
                _ => ResizeDirection::SouthEast,
            };
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| {
                    let _ = ww.drag_resize_window(dir);
                });
            }
        });
    }
    {
        let sl = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.on_close_window(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            if let Some(w) = sl.borrow_mut().take() {
                let _ = w.hide();
            }
        });
    }
    {
        let st = Arc::clone(state);
        win.on_toggle_ignore(move |hotkey_id, ignored| {
            if let Some(spec) = decode_hotkey_id(&hotkey_id) {
                let mut cfg = st.config.read().clone();
                if ignored {
                    if !cfg.general.ignored_conflict_hotkeys.contains(&spec) {
                        cfg.general.ignored_conflict_hotkeys.push(spec);
                    }
                } else {
                    cfg.general.ignored_conflict_hotkeys.retain(|k| *k != spec);
                }
                st.save_and_apply(cfg);
                sync_all_windows_appearance_and_state(&st);
            }
        });
    }
    {
        let st = Arc::clone(state);
        win.on_open_module_page(move |module_idx| {
            let page = 2 + module_idx;
            let _ = st.event_tx.send(AppEvent::ShowMainWindowPage(page));
        });
    }
    {
        win.on_open_windows_shortcuts_docs(move || {
            open_external_url(WIN_SHORTCUTS_DOCS_URL);
        });
    }

    // Embedded Hotkey Recording Modal inside ConflictsWindow
    let dlg_state: Rc<RefCell<HotkeyDialogState>> =
        Rc::new(RefCell::new(HotkeyDialogState::default()));

    thread_local! {
        static CONFLICTS_HK_STATE: RefCell<Option<Rc<RefCell<HotkeyDialogState>>>> = const { RefCell::new(None) };
    }
    CONFLICTS_HK_STATE.with(|c| *c.borrow_mut() = Some(Rc::clone(&dlg_state)));

    {
        let weak = win.as_weak();
        win.window().on_winit_window_event(move |_ww, ev| {
            if let WindowEvent::KeyboardInput { event, .. } = ev
                && let Some(w) = weak.upgrade()
                && w.get_hotkey_dialog_open()
            {
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(vk) = winit_keycode_to_vk(code)
                {
                    let pressed = event.state == ElementState::Pressed;
                    if !event.repeat || !pressed {
                        let _ = feed_recorder_vk(vk, pressed);
                    }
                }
                return EventResult::PreventDefault;
            }
            if matches!(ev, WindowEvent::Focused(false)) {
                clear_recorder_held_mods();
            }
            EventResult::Propagate
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let ds_ref = Rc::clone(&dlg_state);
        win.on_edit_module_hotkey(move |target| {
            let Some(w) = weak.upgrade() else { return };
            st.hotkeys.update_hotkeys_sync(Vec::new());

            let current = {
                let cfg = st.config.read();
                if target == 2 {
                    cfg.screen_ruler.hotkey.clone()
                } else if target == 0 {
                    cfg.always_on_top.hotkey.clone()
                } else {
                    cfg.color_picker.hotkey.clone()
                }
            };
            let (can_save, warning) = evaluate_hotkey_candidate(&st, target, &current);
            {
                let mut ds = ds_ref.borrow_mut();
                ds.target = target;
                ds.candidate = Some(current.clone());
            }

            w.set_hk_dialog_keys(hotkey_to_key_model(current.modifiers, current.vk));
            w.set_hk_dialog_can_save(can_save);
            w.set_hk_dialog_warning(SharedString::from(warning));
            w.set_hotkey_dialog_open(true);

            if let Some(hwnd) = slint_hwnd(w.window()) {
                let st_cb = Arc::clone(&st);
                let weak_cb = w.as_weak();
                start_hotkey_recording(hwnd, move |ev| {
                    let st_ui = Arc::clone(&st_cb);
                    let weak_ui = weak_cb.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(w_ui) = weak_ui.upgrade() else {
                            stop_hotkey_recording();
                            return;
                        };
                        if !w_ui.get_hotkey_dialog_open() {
                            return;
                        }
                        match ev {
                            RecorderEvent::Cancel => {
                                stop_hotkey_recording();
                                w_ui.set_hotkey_dialog_open(false);
                                st_ui.sync_hotkeys();
                            }
                            RecorderEvent::Chord { modifiers, vk } => {
                                w_ui.set_hk_dialog_keys(hotkey_to_key_model(modifiers, vk));
                                if vk == 0 {
                                    CONFLICTS_HK_STATE.with(|c| {
                                        if let Some(ds) = c.borrow().as_ref() {
                                            ds.borrow_mut().candidate = None;
                                        }
                                    });
                                    w_ui.set_hk_dialog_can_save(false);
                                    w_ui.set_hk_dialog_warning(SharedString::default());
                                } else {
                                    let spec = HotkeySpec::new(modifiers, vk);
                                    let tgt = CONFLICTS_HK_STATE.with(|c| {
                                        c.borrow()
                                            .as_ref()
                                            .map(|ds| ds.borrow().target)
                                            .unwrap_or(0)
                                    });
                                    let (ok, warn) = evaluate_hotkey_candidate(&st_ui, tgt, &spec);
                                    CONFLICTS_HK_STATE.with(|c| {
                                        if let Some(ds) = c.borrow().as_ref() {
                                            ds.borrow_mut().candidate =
                                                if ok { Some(spec) } else { None };
                                        }
                                    });
                                    w_ui.set_hk_dialog_can_save(ok);
                                    w_ui.set_hk_dialog_warning(SharedString::from(warn));
                                }
                            }
                        }
                    });
                });
            }
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let ds_ref = Rc::clone(&dlg_state);
        win.on_hotkey_dialog_reset(move || {
            let Some(w) = weak.upgrade() else { return };
            let target = ds_ref.borrow().target;
            let def = default_hotkey_for_target(target);
            let (ok, warn) = evaluate_hotkey_candidate(&st, target, &def);
            ds_ref.borrow_mut().candidate = Some(def.clone());
            w.set_hk_dialog_keys(hotkey_to_key_model(def.modifiers, def.vk));
            w.set_hk_dialog_can_save(ok);
            w.set_hk_dialog_warning(SharedString::from(warn));
        });
    }
    {
        let weak = win.as_weak();
        let ds_ref = Rc::clone(&dlg_state);
        win.on_hotkey_dialog_clear(move || {
            let Some(w) = weak.upgrade() else { return };
            ds_ref.borrow_mut().candidate = None;
            w.set_hk_dialog_keys(ModelRc::new(VecModel::<SharedString>::default()));
            w.set_hk_dialog_can_save(false);
            w.set_hk_dialog_warning(SharedString::default());
        });
    }
    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        let ds_ref = Rc::clone(&dlg_state);
        win.on_hotkey_dialog_save(move || {
            stop_hotkey_recording();
            let Some(w) = weak.upgrade() else {
                st.sync_hotkeys();
                return;
            };
            let (target, cand) = {
                let ds = ds_ref.borrow();
                (ds.target, ds.candidate.clone())
            };
            if let Some(hk) = cand {
                let mut cfg = st.config.read().clone();
                if target == 2 {
                    cfg.screen_ruler.hotkey = hk;
                } else if target == 0 {
                    cfg.always_on_top.hotkey = hk;
                } else {
                    cfg.color_picker.hotkey = hk;
                }
                st.save_and_apply(cfg);
                sync_all_windows_appearance_and_state(&st);
            } else {
                st.sync_hotkeys();
            }
            w.set_hotkey_dialog_open(false);
        });
    }
    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_hotkey_dialog_cancel(move || {
            stop_hotkey_recording();
            if let Some(w) = weak.upgrade() {
                w.set_hotkey_dialog_open(false);
            }
            st.sync_hotkeys();
        });
    }
    {
        let sl = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.window().on_close_requested(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            let _ = sl.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let _ = win.show();
    center_conflicts(&win);
    apply_win11_chrome(win.window(), true);
    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                center_conflicts(&w);
                apply_win11_chrome(w.window(), false);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn should_open_settings(start_in_tray: bool, minimized: bool, explicit: bool) -> bool {
    !minimized && (explicit || !start_in_tray)
}

#[test]
fn startup_respects_tray_preference_and_explicit_requests() {
    assert!(!should_open_settings(true, false, false));
    assert!(should_open_settings(false, false, false));
    assert!(should_open_settings(true, false, true));
    assert!(!should_open_settings(false, true, false));
}

fn main() {
    enable_per_monitor_dpi_awareness();

    let args: Vec<String> = std::env::args().collect();
    let arg_minimized = args.iter().any(|a| a == "--minimized");
    let arg_editor = args.iter().any(|a| a == "--editor");
    let arg_flyout = args.iter().any(|a| a == "--flyout");
    let arg_flyout_apps = args.iter().any(|a| a == "--flyout-apps");
    let arg_conflicts = args.iter().any(|a| a == "--conflicts");
    let arg_pick = args.iter().any(|a| a == "--pick");
    let arg_maximized = args.iter().any(|a| a == "--maximized");
    let arg_page = args.iter().find_map(|a| {
        a.strip_prefix("--page=")
            .and_then(|v| v.parse::<i32>().ok())
    });

    let config_path = AppConfig::default_path();
    let mut config = AppConfig::load_or_default(&config_path);
    let explicit = arg_page.is_some() || arg_maximized || args.iter().any(|a| a == "--settings");
    let show_settings = should_open_settings(
        config.general.start_minimized_to_tray,
        arg_minimized,
        explicit,
    );
    let Some(instance_guard) = SingleInstanceGuard::acquire(show_settings) else {
        return;
    };

    let _ = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attrs| {
            if ruler::CREATING_OVERLAY.get() {
                // Leave the desktop visible until the first opaque frame is ready.
                return attrs
                    .with_class_name(rusttoys_winapi::screen::OVERLAY_CLASS)
                    .with_transparent(true)
                    .with_corner_preference(CornerPreference::DoNotRound)
                    .with_undecorated_shadow(false)
                    .with_skip_taskbar(true);
            }
            attrs
                .with_transparent(false)
                .with_corner_preference(CornerPreference::Round)
                .with_undecorated_shadow(true)
        })
        .select();

    config.general.run_at_startup = is_autostart_enabled();

    // Normalize legacy prototype configs that had non-standard formats enabled
    let had_legacy = config
        .color_picker
        .enabled_formats
        .iter()
        .any(|f| !ColorFormat::ALL.contains(f));
    if had_legacy || config.color_picker.enabled_formats.is_empty() {
        config.color_picker.enabled_formats =
            vec![ColorFormat::Hex, ColorFormat::Rgb, ColorFormat::Hsl];
    }

    let (event_tx, event_rx) = unbounded::<AppEvent>();

    let wake_tx = event_tx.clone();
    instance_guard.spawn_wake_listener(move || {
        let _ = wake_tx.send(AppEvent::ShowMainWindow);
    });

    let aot = Arc::new(AlwaysOnTopModule::new(config.always_on_top.clone()));
    let color_picker = Arc::new(ColorPickerModule::new(
        config.color_picker.clone(),
        event_tx.clone(),
    ));

    let _registry = ModuleRegistry::new();
    let hotkeys = HotkeyManager::start(event_tx.clone());

    let state = Arc::new(SharedAppState {
        config: RwLock::new(config.clone()),
        config_path,
        aot,
        color_picker,
        hotkeys,
        event_tx: event_tx.clone(),
    });
    state.sync_hotkeys();

    let tray_handle = tray::create_tray_icon(event_tx.clone(), state.resolve_english())
        .ok()
        .map(Rc::new);

    let main_window_slot: Rc<RefCell<Option<MainWindow>>> = Rc::new(RefCell::new(None));
    let color_editor_slot: Rc<RefCell<Option<ColorEditorWindow>>> = Rc::new(RefCell::new(None));
    let flyout_slot: Rc<RefCell<Option<TrayFlyoutWindow>>> = Rc::new(RefCell::new(None));
    let conflicts_slot: Rc<RefCell<Option<ConflictsWindow>>> = Rc::new(RefCell::new(None));

    UI_MAIN_SLOT.with(|c| *c.borrow_mut() = Some(Rc::clone(&main_window_slot)));
    UI_EDITOR_SLOT.with(|c| *c.borrow_mut() = Some(Rc::clone(&color_editor_slot)));
    UI_FLYOUT_SLOT.with(|c| *c.borrow_mut() = Some(Rc::clone(&flyout_slot)));
    UI_CONFLICTS_SLOT.with(|c| *c.borrow_mut() = Some(Rc::clone(&conflicts_slot)));
    UI_TRAY_HANDLE.with(|c| *c.borrow_mut() = tray_handle.clone());

    {
        let st_init = Arc::clone(&state);
        let init_color = config
            .color_picker
            .color_history
            .first()
            .copied()
            .unwrap_or(RgbColor::new(251, 251, 251));
        let no_tray = tray_handle.is_none();

        let _ = slint::invoke_from_event_loop(move || {
            if arg_pick {
                st_init.color_picker.trigger(false);
            } else if arg_conflicts {
                UI_CONFLICTS_SLOT.with(|c| {
                    if let Some(slot) = c.borrow().as_ref() {
                        open_or_focus_conflicts_window(slot, &st_init);
                    }
                });
            } else if arg_flyout || arg_flyout_apps {
                UI_FLYOUT_SLOT.with(|c| {
                    if let Some(slot) = c.borrow().as_ref() {
                        toggle_or_open_tray_flyout(
                            slot,
                            &st_init,
                            if arg_flyout_apps { 1 } else { 0 },
                            false,
                        );
                    }
                });
            } else if arg_editor {
                let pos = rusttoys_winapi::screen::get_cursor_pos();
                UI_EDITOR_SLOT.with(|c| {
                    if let Some(slot) = c.borrow().as_ref() {
                        open_or_update_color_editor(slot, &st_init, init_color, Some(pos));
                    }
                });
            } else if show_settings || no_tray {
                UI_MAIN_SLOT.with(|c| {
                    if let Some(slot) = c.borrow().as_ref() {
                        open_or_focus_main_window(slot, &st_init, arg_page);
                        if arg_maximized && let Some(w) = slot.borrow().as_ref() {
                            let weak = w.as_weak();
                            Timer::single_shot(Duration::from_millis(60), move || {
                                if let Some(w) = weak.upgrade() {
                                    let _ =
                                        w.window().with_winit_window(|ww| ww.set_maximized(true));
                                    w.set_is_maximized(true);
                                }
                            });
                        }
                    }
                });
            }
        });
    }

    let state_bg = Arc::clone(&state);
    std::thread::Builder::new()
        .name("rusttoys-event-dispatcher".into())
        .spawn(move || {
            while let Ok(ev) = event_rx.recv() {
                match ev {
                    AppEvent::HotkeyTriggered(ModuleId::AlwaysOnTop) => {
                        state_bg.aot.on_hotkey();
                    }
                    AppEvent::HotkeyTriggered(ModuleId::ScreenRuler) => {
                        let cfg = state_bg.config.read().screen_ruler.clone();
                        let en = state_bg.resolve_english();
                        let dark = state_bg.resolve_dark_theme();
                        let _ = slint::invoke_from_event_loop(move || ruler::toggle(cfg, en, dark));
                    }
                    AppEvent::HotkeyTriggered(ModuleId::ColorPicker) => {
                        state_bg.color_picker.on_hotkey();
                    }
                    AppEvent::ToggleTrayFlyout => {
                        let st = Arc::clone(&state_bg);
                        let _ = slint::invoke_from_event_loop(move || {
                            UI_FLYOUT_SLOT.with(|c| {
                                if let Some(slot) = c.borrow().as_ref() {
                                    toggle_or_open_tray_flyout(slot, &st, 0, true);
                                }
                            });
                        });
                    }
                    AppEvent::LaunchColorPicker => {
                        state_bg.color_picker.trigger(false);
                    }
                    AppEvent::PickColorFromEditor => {
                        state_bg.color_picker.trigger(true);
                    }
                    AppEvent::ShowMainWindow => {
                        let st = Arc::clone(&state_bg);
                        let _ = slint::invoke_from_event_loop(move || {
                            UI_MAIN_SLOT.with(|c| {
                                if let Some(slot) = c.borrow().as_ref() {
                                    open_or_focus_main_window(slot, &st, None);
                                }
                            });
                        });
                    }
                    AppEvent::ShowMainWindowPage(page) => {
                        let st = Arc::clone(&state_bg);
                        let _ = slint::invoke_from_event_loop(move || {
                            UI_MAIN_SLOT.with(|c| {
                                if let Some(slot) = c.borrow().as_ref() {
                                    open_or_focus_main_window(slot, &st, Some(page));
                                }
                            });
                        });
                    }
                    AppEvent::OpenColorEditor {
                        color, cursor_pos, ..
                    } => {
                        let st = Arc::clone(&state_bg);
                        let _ = slint::invoke_from_event_loop(move || {
                            UI_EDITOR_SLOT.with(|c| {
                                if let Some(slot) = c.borrow().as_ref() {
                                    open_or_update_color_editor(slot, &st, color, cursor_pos);
                                }
                            });
                        });
                    }
                    AppEvent::UnpinAllWindows => {
                        state_bg.aot.unpin_all();
                    }
                    AppEvent::ConfigUpdated(cfg) => {
                        state_bg.save_and_apply(*cfg);
                    }
                    AppEvent::Quit => {
                        state_bg.aot.shutdown();
                        state_bg.color_picker.shutdown();
                        state_bg.hotkeys.stop();
                        let _ = slint::quit_event_loop();
                        break;
                    }
                }
            }
        })
        .expect("failed to spawn event dispatcher");

    let _ = slint::run_event_loop_until_quit();
    drop(instance_guard);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_id_codec_roundtrip() {
        let spec = HotkeySpec::new(Modifiers::new(true, false, true, true), 0x53);
        let encoded = encode_hotkey_id(&spec);
        assert_eq!(decode_hotkey_id(&encoded), Some(spec));
    }
}
