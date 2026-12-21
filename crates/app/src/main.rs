#![windows_subsystem = "windows"]

mod border_picker;
mod combo;
mod crop_and_lock;
mod hotkey_dialog;
mod ruler;
mod shortcut_guide;
mod tray;
mod utilities;

use crossbeam_channel::{Sender, unbounded};
use hotkey_dialog::hotkey_to_key_model;
use parking_lot::RwLock;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rusttoys_always_on_top::AlwaysOnTopModule;
use rusttoys_color_picker::ColorPickerModule;
use rusttoys_core::{
    AppConfig, AppEvent, AwakeMode, ColorFormat, ColorPickerActivation, FindMyMouseActivation,
    HighlightMode, HotkeySpec, LanguagePreference, ModuleId, PowerModule, RgbColor,
    ShortcutGuideHoldAction, ShortcutGuidePosition, ThemePreference,
};
use rusttoys_ui::{
    ColorEditorWindow, ColorFormatRow, ConflictGroupItem, ConflictModuleEntry, ConflictsWindow,
    HistorySwatch, I18n, MainWindow, SearchHit, ShadeItem, Theme, TrayFlyoutWindow,
};
use rusttoys_winapi::autostart::{is_autostart_enabled, set_autostart};
use rusttoys_winapi::awake::AwakeController;
use rusttoys_winapi::clipboard::copy_text_to_clipboard;
use rusttoys_winapi::crop_and_lock::CropThumbnailManager;
use rusttoys_winapi::hotkey::{
    HotkeyManager, is_known_windows_system_hotkey, stop_hotkey_recording,
};
use rusttoys_winapi::instance::SingleInstanceGuard;
use rusttoys_winapi::mouse_utils::MouseUtilitiesEngine;
use rusttoys_winapi::shortcut_guide::{KeyboardGestures, TaskbarBadgesOverlay};
use rusttoys_winapi::show_error;
use rusttoys_winapi::theme::{
    animations_enabled, is_system_chinese, is_system_dark_mode, set_window_dark_titlebar,
    set_window_rounded_corners, system_accent_palette,
};
use rusttoys_winapi::window::{
    SystemMenuAction, bring_window_to_front, center_dialog, enable_per_monitor_dpi_awareness,
    is_window_maximized, open_external_url, position_flyout_bottom_right,
    position_window_near_point, show_window_system_menu,
};
use slint::winit_030::winit::event::WindowEvent;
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

const FLYOUT_W: i32 = 386;
const FLYOUT_H: i32 = 508;
const COLOR_EDITOR_W: i32 = 416;
const COLOR_EDITOR_H: i32 = 368;
const WIN_SHORTCUTS_DOCS_URL: &str = "https://support.microsoft.com/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec";

thread_local! {
    static FLYOUT_LAST_CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    static UI_MAIN_SLOT: Rc<RefCell<Option<MainWindow>>> = Rc::default();
    static UI_EDITOR_SLOT: Rc<RefCell<Option<ColorEditorWindow>>> = Rc::default();
    static UI_FLYOUT_SLOT: Rc<RefCell<Option<TrayFlyoutWindow>>> = Rc::default();
    static UI_CONFLICTS_SLOT: Rc<RefCell<Option<ConflictsWindow>>> = Rc::default();
    static UI_TRAY_HANDLE: RefCell<Option<tray::TrayHandle>> = const { RefCell::new(None) };
}

#[derive(Debug, Clone)]
struct DetectedConflictGroup {
    hotkey: HotkeySpec,
    ignored: bool,
    /// Indices into module_hotkeys, also used by the recorder and settings navigation.
    modules: Vec<i32>,
    has_system_conflict: bool,
}

fn module_hotkeys(cfg: &AppConfig) -> [(ModuleId, bool, &HotkeySpec); 7] {
    let aot = &cfg.always_on_top;
    let cp = &cfg.color_picker;
    let ruler = &cfg.screen_ruler;
    let sg = &cfg.shortcut_guide;
    let crop = &cfg.crop_and_lock;
    let m = &cfg.mouse_utilities;
    [
        (ModuleId::AlwaysOnTop, aot.enabled, &aot.hotkey),
        (ModuleId::ColorPicker, cp.enabled, &cp.hotkey),
        (ModuleId::ScreenRuler, ruler.enabled, &ruler.hotkey),
        (ModuleId::ShortcutGuide, sg.enabled, &sg.hotkey),
        (ModuleId::CropAndLock, crop.enabled, &crop.hotkey),
        (
            ModuleId::MouseHighlighter,
            m.highlighter_enabled,
            &m.highlighter_hotkey,
        ),
        (
            ModuleId::MouseCrosshairs,
            m.crosshairs_enabled,
            &m.crosshairs_hotkey,
        ),
    ]
}

fn module_name(index: i32) -> (&'static str, &'static str) {
    match index {
        0 => ("Window Pinner", "窗口置顶器"),
        1 => ("Color Picker", "颜色选取器"),
        2 => ("Screen Ruler", "屏幕标尺"),
        3 => ("Shortcut Guide", "快捷键指南"),
        4 => ("Crop And Lock", "窗口裁剪器"),
        5 => ("Mouse Highlighter", "鼠标荧光笔"),
        6 => ("Mouse Pointer Crosshairs", "鼠标指针十字准星"),
        _ => unreachable!("unknown module index"),
    }
}

fn module_page(index: i32) -> i32 {
    match index {
        0..=3 => 2 + index,
        4 => 7,
        5..=6 => 8,
        _ => unreachable!("unknown module index {index}"),
    }
}

fn hide_window(window: &impl ComponentHandle) {
    if let Err(error) = window.hide() {
        show_error(error);
    }
}

fn close_window(slot: &RefCell<Option<impl ComponentHandle>>) {
    if let Some(window) = slot.take() {
        hide_window(&window);
    }
}

pub(crate) struct SharedAppState {
    config: RwLock<AppConfig>,
    config_path: PathBuf,
    aot: Arc<AlwaysOnTopModule>,
    color_picker: Arc<ColorPickerModule>,
    awake: AwakeController,
    crop_and_lock: CropThumbnailManager,
    mouse_utils: Arc<MouseUtilitiesEngine>,
    hotkeys: HotkeyManager,
    gestures: KeyboardGestures,
    taskbar_badges: TaskbarBadgesOverlay,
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

    pub(crate) fn resolve_english(&self) -> bool {
        match self.config.read().general.language {
            LanguagePreference::System => !is_system_chinese(),
            LanguagePreference::ZhCn => false,
            LanguagePreference::EnUs => true,
        }
    }

    fn collect_hotkey_conflicts(&self) -> Vec<DetectedConflictGroup> {
        let cfg = self.config.read();
        let failed = self.hotkeys.failed_modules();

        let mut grouped: Vec<(HotkeySpec, Vec<(i32, ModuleId)>)> = Vec::new();
        for (idx, (mid, enabled, spec)) in module_hotkeys(&cfg).into_iter().enumerate() {
            if !enabled || spec.modifiers.is_empty() {
                continue;
            }
            let entry = (idx as i32, mid);
            if let Some((_, list)) = grouped.iter_mut().find(|(k, _)| k == spec) {
                list.push(entry);
            } else {
                grouped.push((spec.clone(), vec![entry]));
            }
        }

        let mut conflicts = Vec::new();
        for (spec, mods) in grouped {
            let internal_conflict = mods.len() > 1;
            let first_failed_os = failed.contains(&mods[0].1);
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

    pub(crate) fn sync_hotkeys(&self) {
        let cfg = self.config.read();
        let active = module_hotkeys(&cfg)
            .into_iter()
            .filter(|(_, enabled, _)| *enabled)
            .map(|(id, _, spec)| (id, spec.clone()))
            .collect();
        drop(cfg);
        self.hotkeys.update_hotkeys_sync(active);
    }

    fn sync_gestures(&self, cfg: &AppConfig) {
        self.mouse_utils.apply_config(&cfg.mouse_utilities);
        self.gestures.update_config(
            &cfg.shortcut_guide,
            cfg.mouse_utilities.find_my_mouse_enabled,
        );
    }

    fn persist(&self, cfg: &AppConfig) -> std::io::Result<()> {
        cfg.save(&self.config_path)?;
        let previous = self.config.read();
        if cfg.general.run_at_startup != previous.general.run_at_startup
            && let Err(error) = set_autostart(cfg.general.run_at_startup)
        {
            previous.save(&self.config_path)?;
            return Err(std::io::Error::new(
                error.kind(),
                format!("Windows Run: {error}"),
            ));
        }
        Ok(())
    }

    pub(crate) fn save_and_apply(self: &Arc<Self>, new_cfg: AppConfig) {
        if let Err(error) = self.persist(&new_cfg) {
            // Discard live color previews and restore the controls to the committed values.
            let current = self.config.read();
            self.aot.apply_config(&current);
            self.mouse_utils.apply_config(&current.mouse_utilities);
            drop(current);
            self.sync_hotkeys();
            sync_all_windows_appearance_and_state(self);
            show_error(format!("{}\n{error}", self.config_path.display()));
            return;
        }
        let old = self.config.read();
        if old.always_on_top != new_cfg.always_on_top {
            self.aot.apply_config(&new_cfg);
        }
        if old.color_picker != new_cfg.color_picker {
            self.color_picker.apply_config(&new_cfg);
        }
        if old.awake != new_cfg.awake {
            self.awake.apply(&new_cfg.awake);
        }
        if old.mouse_utilities != new_cfg.mouse_utilities
            || old.shortcut_guide != new_cfg.shortcut_guide
        {
            self.sync_gestures(&new_cfg);
        }
        let update_keys = module_hotkeys(&old) != module_hotkeys(&new_cfg);
        drop(old);
        *self.config.write() = new_cfg;
        if update_keys {
            self.sync_hotkeys();
        }
    }
}

pub(crate) fn apply_theme(theme: Theme<'_>, dark: bool) {
    theme.invoke_apply_dark(dark);
    let accent = system_accent_palette();
    theme.invoke_apply_accent(
        rgb_to_slint(accent.light_accent),
        rgb_to_slint(accent.light_hover),
        rgb_to_slint(accent.dark_accent),
        rgb_to_slint(accent.dark_hover),
    );
    theme.set_motion(animations_enabled());
}

pub(crate) fn sync_window_dark_frame(window: &slint::Window, dark: bool) {
    if let Some(hwnd) = slint_hwnd(window) {
        set_window_dark_titlebar(hwnd, dark);
    }
}

fn drag_window(window: &slint::Window) {
    let _ = window.with_winit_window(|ww| {
        let _ = ww.drag_window();
    });
}

fn resize_window(window: &slint::Window, dir_code: i32) {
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
    let _ = window.with_winit_window(|ww| {
        let _ = ww.drag_resize_window(dir);
    });
}

fn set_utilities_sort(state: &Arc<SharedAppState>, by_status: bool) {
    let mut cfg = state.config.read().clone();
    cfg.general.utilities_sort_by_status = by_status;
    state.save_and_apply(cfg);
    sync_all_windows_appearance_and_state(state);
}

fn notify_module_changed(main: &MainWindow, state: &Arc<SharedAppState>) {
    shortcut_guide::sync_if_open(state);
    UI_FLYOUT_SLOT.with(|c| {
        if let Some(win) = c.borrow().as_ref() {
            populate_utilities(win, state);
        }
    });
    main.set_utilities(utilities::model(
        &state.config.read(),
        main.global::<I18n>().get_en(),
    ));
    main.set_conflict_count(state.count_hotkey_conflicts());
    UI_CONFLICTS_SLOT.with(|c| {
        if let Some(cw) = c.borrow().as_ref() {
            populate_conflicts_window(cw, state);
        }
    });
}

fn populate_utilities(win: &TrayFlyoutWindow, state: &SharedAppState) {
    let en = state.resolve_english();
    let cfg = state.config.read();
    win.set_sort_by_status(cfg.general.utilities_sort_by_status);
    win.set_utilities(utilities::model(&cfg, en));
    win.set_cp_enabled(cfg.color_picker.enabled);
    win.set_ruler_enabled(cfg.screen_ruler.enabled);
    win.set_sg_enabled(cfg.shortcut_guide.enabled);
    win.set_crop_enabled(cfg.crop_and_lock.enabled);
}

pub(crate) fn sync_all_windows_appearance_and_state(state: &Arc<SharedAppState>) {
    shortcut_guide::sync_if_open(state);
    let dark = state.resolve_dark_theme();
    state.crop_and_lock.sync_theme(dark);
    let en = state.resolve_english();

    UI_TRAY_HANDLE.with(|c| {
        if let Some(tray) = c.borrow().as_ref() {
            tray.set_english(en);
        }
    });

    UI_MAIN_SLOT.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            populate_main_window(w, state);
        }
    });

    UI_CONFLICTS_SLOT.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            populate_conflicts_window(w, state);
        }
    });

    UI_FLYOUT_SLOT.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            populate_utilities(w, state);
            apply_theme(w.global::<Theme>(), dark);
            sync_window_dark_frame(w.window(), dark);
            w.global::<I18n>().set_en(en);
        }
    });

    UI_EDITOR_SLOT.with(|c| {
        if let Some(w) = c.borrow().as_ref() {
            apply_theme(w.global::<Theme>(), dark);
            sync_window_dark_frame(w.window(), dark);
            w.global::<I18n>().set_en(en);
        }
    });
}

pub(crate) fn slint_hwnd(window: &slint::Window) -> Option<HWND> {
    let wh = window.window_handle();
    if let Ok(handle) = wh.window_handle()
        && let RawWindowHandle::Win32(h) = handle.as_raw()
    {
        return Some(HWND(h.hwnd.get() as *mut core::ffi::c_void));
    }
    None
}

pub(crate) fn apply_win11_chrome(window: &slint::Window, focus: bool) {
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

fn default_format_to_idx(fmt: ColorFormat) -> i32 {
    ColorFormat::ALL
        .iter()
        .position(|&f| f == fmt)
        .expect("unsupported editor format") as i32
}

pub(crate) fn rgb_to_slint(c: RgbColor) -> Color {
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
            "快捷键指南",
            "Shortcut Guide",
            "快捷键指南",
            "Shortcut Guide",
            "启用 快捷方式 搜索 固定 enable shortcuts search pin",
            5,
        ),
        (
            "激活快捷键",
            "Activation shortcut",
            "快捷键指南",
            "Shortcut Guide",
            "快捷方式 hotkey win shift /",
            5,
        ),
        (
            "按住 Windows 徽标键",
            "Press and hold Windows key",
            "快捷键指南",
            "Shortcut Guide",
            "长按 按住时长 任务栏 指示器 hold win duration taskbar indicators",
            5,
        ),
        (
            "窗口位置",
            "Window position",
            "快捷键指南",
            "Shortcut Guide",
            "左侧 右侧 left right",
            5,
        ),
        (
            "排除的应用",
            "Excluded apps",
            "快捷键指南",
            "Shortcut Guide",
            "排除 忽略 进程 exclude ignore process",
            5,
        ),
        (
            "唤醒",
            "Awake",
            "唤醒",
            "Awake",
            "保持唤醒 防止睡眠 屏幕常亮 定时 keep awake sleep screen on timed indefinite",
            6,
        ),
        (
            "窗口裁剪器",
            "Crop And Lock",
            "窗口裁剪器",
            "Crop And Lock",
            "裁剪 锁定 窗口 缩略图 快捷键 crop and lock window thumbnail shortcut hotkey",
            7,
        ),
        (
            "鼠标实用工具",
            "Mouse Utilities",
            "鼠标实用工具",
            "Mouse Utilities",
            "鼠标 指针 光标 mouse pointer cursor",
            8,
        ),
        (
            "查找我的鼠标",
            "Find My Mouse",
            "鼠标实用工具",
            "Mouse Utilities",
            "定位 聚光灯 摇动 排除 ctrl shake spotlight excluded apps",
            8,
        ),
        (
            "鼠标荧光笔",
            "Mouse Highlighter",
            "鼠标实用工具",
            "Mouse Utilities",
            "点击 高亮 颜色 淡出 快捷键 click highlight color fade shortcut hotkey",
            8,
        ),
        (
            "鼠标指针十字准星",
            "Mouse Pointer Crosshairs",
            "鼠标实用工具",
            "Mouse Utilities",
            "十字线 光标 颜色 边框 快捷键 crosshair cursor color border shortcut hotkey",
            8,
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

fn theme_index(theme: ThemePreference) -> i32 {
    match theme {
        ThemePreference::System => 0,
        ThemePreference::Light => 1,
        ThemePreference::Dark => 2,
    }
}

fn theme_from_index(index: i32) -> ThemePreference {
    match index {
        1 => ThemePreference::Light,
        2 => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

fn excluded_apps(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn populate_main_window(win: &MainWindow, state: &Arc<SharedAppState>) {
    let cfg = state.config.read().clone();
    let dark = state.resolve_dark_theme();
    apply_theme(win.global::<Theme>(), dark);
    sync_window_dark_frame(win.window(), dark);
    let en = state.resolve_english();
    win.global::<I18n>().set_en(en);

    win.set_conflict_count(state.count_hotkey_conflicts());

    // General
    win.set_utilities(utilities::model(&cfg, en));
    win.set_sort_by_status(cfg.general.utilities_sort_by_status);
    win.set_run_at_startup(cfg.general.run_at_startup);
    win.set_app_version(concat!("v", env!("CARGO_PKG_VERSION")).into());
    win.set_start_minimized(cfg.general.start_minimized_to_tray);
    win.set_language_mode(match cfg.general.language {
        LanguagePreference::System => 0,
        LanguagePreference::ZhCn => 1,
        LanguagePreference::EnUs => 2,
    });
    win.set_theme_mode(theme_index(cfg.general.theme));

    // Always on Top
    win.set_aot_enabled(cfg.always_on_top.enabled);
    win.set_aot_keys(hotkey_to_key_model(
        cfg.always_on_top.hotkey.modifiers,
        cfg.always_on_top.hotkey.vk,
    ));
    win.set_aot_show_border(cfg.always_on_top.show_border);
    win.set_aot_use_system_accent(cfg.always_on_top.use_system_accent_color);
    win.set_aot_border_color(rgb_to_slint(cfg.always_on_top.border_color));
    win.set_aot_border_opacity(cfg.always_on_top.border_opacity as i32);
    win.set_aot_border_thickness(cfg.always_on_top.border_thickness as i32);
    win.set_aot_round_corners(cfg.always_on_top.round_corners);
    win.set_aot_play_sound(cfg.always_on_top.play_sound);
    win.set_aot_excluded_text(SharedString::from(
        cfg.always_on_top.excluded_apps.join("\n"),
    ));

    // Screen Ruler
    let r = &cfg.screen_ruler;
    win.set_ruler_enabled(r.enabled);
    win.set_ruler_keys(hotkey_to_key_model(r.hotkey.modifiers, r.hotkey.vk));
    win.set_ruler_mode(r.mode as i32);
    win.set_ruler_channel(r.per_channel);
    win.set_ruler_units(r.units as i32);
    win.set_ruler_feet(r.feet);
    win.set_ruler_color(rgb_to_slint(r.line_color));

    // Shortcut Guide
    let sg = &cfg.shortcut_guide;
    win.set_sg_enabled(sg.enabled);
    win.set_sg_keys(hotkey_to_key_model(sg.hotkey.modifiers, sg.hotkey.vk));
    win.set_sg_hold_win_action(match sg.hold_win_action {
        ShortcutGuideHoldAction::Disabled => 0,
        ShortcutGuideHoldAction::ShowTaskbarIndicators => 1,
        ShortcutGuideHoldAction::ShowShortcutGuide => 2,
        ShortcutGuideHoldAction::ShowBoth => 3,
    });
    win.set_sg_hold_duration_ms(sg.hold_duration_ms as i32);
    win.set_sg_position_idx(match sg.window_position {
        ShortcutGuidePosition::Right => 0,
        ShortcutGuidePosition::Left => 1,
    });
    win.set_sg_excluded_text(sg.excluded_apps.join("\n").into());

    // Awake
    let awake = &cfg.awake;
    win.set_awake_enabled(awake.enabled);
    win.set_awake_mode(match awake.mode {
        AwakeMode::Off => 0,
        AwakeMode::Indefinite => 1,
        AwakeMode::Timed => 2,
    });
    win.set_awake_keep_screen_on(awake.keep_screen_on);
    win.set_awake_hours(awake.interval_hours as i32);
    win.set_awake_minutes(awake.interval_minutes as i32);

    // Crop And Lock
    let crop = &cfg.crop_and_lock;
    win.set_crop_enabled(crop.enabled);
    win.set_crop_keys(hotkey_to_key_model(crop.hotkey.modifiers, crop.hotkey.vk));

    // Mouse Utilities
    let m = &cfg.mouse_utilities;
    let keys = |hk: &HotkeySpec| hotkey_to_key_model(hk.modifiers, hk.vk);
    win.set_fmm_enabled(m.find_my_mouse_enabled);
    win.set_fmm_activation(match m.fmm_activation {
        FindMyMouseActivation::LeftCtrlTwice => 0,
        FindMyMouseActivation::RightCtrlTwice => 1,
        FindMyMouseActivation::ShakeMouse => 2,
    });
    win.set_fmm_radius(m.fmm_spotlight_radius as i32);
    win.set_fmm_opacity(m.fmm_overlay_opacity as i32);
    win.set_fmm_bg_color(rgb_to_slint(m.fmm_bg_color));
    win.set_fmm_spot_color(rgb_to_slint(m.fmm_spotlight_color));
    win.set_fmm_excluded_text(m.fmm_excluded_apps.join("\n").into());
    win.set_hl_enabled(m.highlighter_enabled);
    win.set_hl_mode(match m.highlighter_mode {
        HighlightMode::Spotlight => 0,
        HighlightMode::Circle => 1,
        HighlightMode::Ripple => 2,
    });
    win.set_hl_always_color(rgb_to_slint(m.highlighter_always_color));
    win.set_hl_always_opacity(m.highlighter_always_opacity as i32);
    win.set_hl_delay(m.highlighter_delay_ms as i32);
    win.set_ripple_size(m.ripple_size as i32);
    win.set_ripple_intensity(m.ripple_intensity as i32);
    win.set_ripple_duration(m.ripple_duration_ms as i32);
    win.set_ripple_drag(m.ripple_drag);
    win.set_ripple_pulse(m.ripple_release_pulse);
    win.set_hl_keys(keys(&m.highlighter_hotkey));
    win.set_hl_left_color(rgb_to_slint(m.highlighter_left_color));
    win.set_hl_right_color(rgb_to_slint(m.highlighter_right_color));
    win.set_hl_radius(m.highlighter_radius as i32);
    win.set_hl_opacity(m.highlighter_opacity as i32);
    win.set_hl_fade_ms(m.highlighter_fade_ms as i32);
    win.set_ch_enabled(m.crosshairs_enabled);
    win.set_ch_keys(keys(&m.crosshairs_hotkey));
    win.set_ch_color(rgb_to_slint(m.crosshairs_color));
    win.set_ch_border_color(rgb_to_slint(m.crosshairs_border_color));
    win.set_ch_opacity(m.crosshairs_opacity as i32);
    win.set_ch_thickness(m.crosshairs_thickness as i32);
    win.set_ch_center_radius(m.crosshairs_center_radius as i32);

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
        if let Err(error) = existing.show() {
            return show_error(error);
        }
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let win = match MainWindow::new() {
        Ok(win) => win,
        Err(err) => return show_error(err),
    };
    let st = Arc::clone(state);
    win.on_sort_changed(move |v| set_utilities_sort(&st, v));
    let st = Arc::clone(state);
    win.on_utility_toggled(move |tool, enabled| utilities::toggle(&st, tool, enabled));
    populate_main_window(&win, state);
    if let Some(p) = target_page {
        win.set_active_page(p);
    }

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                drag_window(w.window());
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_resize_window(move |dir_code| {
            if let Some(w) = weak.upgrade() {
                resize_window(w.window(), dir_code);
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_minimize_window(move || {
            if let Some(w) = weak.upgrade() {
                let _ = w.window().with_winit_window(|ww| ww.set_minimized(true));
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_toggle_maximize_window(move || {
            if let Some(w) = weak.upgrade() {
                let current_max = slint_hwnd(w.window()).map_or_else(
                    || {
                        let mut m = false;
                        let _ = w.window().with_winit_window(|ww| m = ww.is_maximized());
                        m
                    },
                    is_window_maximized,
                );
                let next_max = !current_max;
                let _ = w
                    .window()
                    .with_winit_window(|ww| ww.set_maximized(next_max));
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
            close_window(&slot_clone);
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
                let maximized = is_window_maximized(hwnd);
                w.set_is_maximized(maximized);
                match show_window_system_menu(hwnd, maximized) {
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
                        close_window(&slot_clone);
                    }
                    Some(SystemMenuAction::HandledByOs) | None => {}
                }
            }
        });
    }

    {
        let weak = win.as_weak();
        win.window().on_winit_window_event(move |ww, ev| {
            let open = weak.upgrade().is_some_and(|w| w.get_hotkey_dialog_open());
            if matches!(
                ev,
                WindowEvent::Resized(_) | WindowEvent::Moved(_) | WindowEvent::Focused(true)
            ) && let Some(w) = weak.upgrade()
            {
                let maximized =
                    slint_hwnd(w.window()).map_or_else(|| ww.is_maximized(), is_window_maximized);
                w.set_is_maximized(maximized);
            }
            hotkey_dialog::handle_window_event(open, ev)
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
            cfg.general.theme = theme_from_index(w.get_theme_mode());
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
            cfg.always_on_top.excluded_apps = excluded_apps(&w.get_aot_excluded_text());
            st.save_and_apply(cfg);
            notify_module_changed(&w, &st);
        });
    }

    let open_hk = hotkey_dialog::install(&win, state);
    win.on_open_hotkey_dialog(open_hk);

    {
        let weak = win.as_weak();
        win.on_sg_edit_hotkey(move || {
            if let Some(w) = weak.upgrade() {
                w.invoke_open_hotkey_dialog(3);
            }
        });
        let st = Arc::clone(state);
        win.on_sg_launch(move || shortcut_guide::toggle(&st, false));

        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_sg_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            let sg = &mut cfg.shortcut_guide;
            sg.enabled = w.get_sg_enabled();
            sg.hold_win_action = match w.get_sg_hold_win_action() {
                1 => ShortcutGuideHoldAction::ShowTaskbarIndicators,
                2 => ShortcutGuideHoldAction::ShowShortcutGuide,
                3 => ShortcutGuideHoldAction::ShowBoth,
                _ => ShortcutGuideHoldAction::Disabled,
            };
            sg.hold_duration_ms = w.get_sg_hold_duration_ms().clamp(100, 5000) as u32;
            sg.window_position = match w.get_sg_position_idx() {
                0 => ShortcutGuidePosition::Right,
                _ => ShortcutGuidePosition::Left,
            };
            sg.excluded_apps = excluded_apps(&w.get_sg_excluded_text());
            st.save_and_apply(cfg);
            notify_module_changed(&w, &st);
        });
    }

    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_awake_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            let awake = &mut cfg.awake;
            awake.enabled = w.get_awake_enabled();
            awake.mode = match w.get_awake_mode() {
                1 => AwakeMode::Indefinite,
                2 => AwakeMode::Timed,
                _ => AwakeMode::Off,
            };
            awake.keep_screen_on = w.get_awake_keep_screen_on();
            awake.interval_hours = w.get_awake_hours().clamp(0, 24) as u32;
            awake.interval_minutes = w.get_awake_minutes().clamp(0, 55) as u32;
            st.save_and_apply(cfg);
            notify_module_changed(&w, &st);
        });
    }
    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_crop_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            cfg.crop_and_lock.enabled = w.get_crop_enabled();
            st.save_and_apply(cfg);
            notify_module_changed(&w, &st);
        });
        let tx = state.event_tx.clone();
        win.on_crop_launch(move || {
            let _ = tx.send(AppEvent::LaunchCropAndLock);
        });
    }
    {
        let st = Arc::clone(state);
        let weak = win.as_weak();
        win.on_mouse_changed(move || {
            let Some(w) = weak.upgrade() else { return };
            let mut cfg = st.config.read().clone();
            let m = &mut cfg.mouse_utilities;
            m.find_my_mouse_enabled = w.get_fmm_enabled();
            m.fmm_activation = match w.get_fmm_activation() {
                1 => FindMyMouseActivation::RightCtrlTwice,
                2 => FindMyMouseActivation::ShakeMouse,
                _ => FindMyMouseActivation::LeftCtrlTwice,
            };
            m.fmm_spotlight_radius = w.get_fmm_radius().clamp(10, 500) as u32;
            m.fmm_overlay_opacity = w.get_fmm_opacity().clamp(0, 100) as u8;
            m.fmm_excluded_apps = excluded_apps(&w.get_fmm_excluded_text());
            m.highlighter_enabled = w.get_hl_enabled();
            m.highlighter_mode = match w.get_hl_mode() {
                0 => HighlightMode::Spotlight,
                2 => HighlightMode::Ripple,
                _ => HighlightMode::Circle,
            };
            m.highlighter_always_opacity = w.get_hl_always_opacity().clamp(0, 100) as u8;
            m.highlighter_delay_ms = w.get_hl_delay().clamp(0, 5000) as u32;
            m.ripple_size = w.get_ripple_size().clamp(10, 300) as u32;
            m.ripple_intensity = w.get_ripple_intensity().clamp(15, 135) as u8;
            m.ripple_duration_ms = w.get_ripple_duration().clamp(60, 2000) as u32;
            m.ripple_drag = w.get_ripple_drag();
            m.ripple_release_pulse = w.get_ripple_pulse();
            m.highlighter_radius = w.get_hl_radius().clamp(1, 100) as u32;
            m.highlighter_opacity = w.get_hl_opacity().clamp(0, 100) as u8;
            m.highlighter_fade_ms = w.get_hl_fade_ms().clamp(0, 5000) as u32;
            m.crosshairs_enabled = w.get_ch_enabled();
            m.crosshairs_opacity = w.get_ch_opacity().clamp(0, 100) as u8;
            m.crosshairs_thickness = w.get_ch_thickness().clamp(1, 20) as u32;
            m.crosshairs_center_radius = w.get_ch_center_radius().clamp(0, 200) as u32;
            st.save_and_apply(cfg);
            notify_module_changed(&w, &st);
        });
    }

    border_picker::install(&win, state);

    {
        let st = Arc::clone(state);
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
            notify_module_changed(&w, &st);
        });
        let st = Arc::clone(state);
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
            notify_module_changed(&w, &st);
        });
    }

    {
        let st = Arc::clone(state);
        win.on_cp_set_default_format_idx(move |idx| {
            let mut cfg = st.config.read().clone();
            cfg.color_picker.default_format = ColorFormat::ALL[idx as usize];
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
                st.save_and_apply(cfg);
                w.set_cp_formats(build_cp_settings_format_model(
                    &st.config.read().color_picker.enabled_formats,
                ));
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
            UI_CONFLICTS_SLOT.with(|slot| {
                open_or_focus_conflicts_window(slot, &st);
            });
        });
    }

    {
        let slot_clone = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.window().on_close_requested(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            slot_clone.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let dark = state.resolve_dark_theme();
    if let Err(error) = win.show() {
        return show_error(error);
    }
    apply_win11_chrome(win.window(), true);
    sync_window_dark_frame(win.window(), dark);

    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(w) = weak.upgrade() {
                apply_win11_chrome(w.window(), false);
                sync_window_dark_frame(w.window(), dark);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn place_tray_flyout(window: &slint::Window, dark: bool) {
    let _ = window.with_winit_window(|ww| {
        ww.set_skip_taskbar(true);
        ww.set_corner_preference(CornerPreference::Round);
        ww.set_undecorated_shadow(true);
    });
    if let Some(hwnd) = slint_hwnd(window) {
        set_window_rounded_corners(hwnd);
        set_window_dark_titlebar(hwnd, dark);
        position_flyout_bottom_right(hwnd, FLYOUT_W, FLYOUT_H);
        bring_window_to_front(hwnd);
    }
    let _ = window.with_winit_window(|ww| ww.focus_window());
}

fn toggle_or_open_tray_flyout(
    slot: &Rc<RefCell<Option<TrayFlyoutWindow>>>,
    state: &Arc<SharedAppState>,
    initial_view: i32,
    auto_dismiss: bool,
) {
    if let Some(existing) = slot.borrow_mut().take() {
        if let Err(error) = existing.hide() {
            show_error(error);
        }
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

    let win = match TrayFlyoutWindow::new() {
        Ok(win) => win,
        Err(err) => return show_error(err),
    };
    let dark = state.resolve_dark_theme();
    apply_theme(win.global::<Theme>(), dark);
    win.global::<I18n>().set_en(state.resolve_english());
    win.set_view_mode(initial_view);
    populate_utilities(&win, state);

    let st = Arc::clone(state);
    win.on_sort_changed(move |v| set_utilities_sort(&st, v));
    let st = Arc::clone(state);
    win.on_utility_toggled(move |tool, enabled| utilities::toggle(&st, tool, enabled));

    let launch = |event: AppEvent| {
        let tx = state.event_tx.clone();
        let slot = Rc::clone(slot);
        move || {
            close_window(&slot);
            tx.send(event.clone()).expect("event dispatcher stopped");
        }
    };
    win.on_launch_color_picker(launch(AppEvent::LaunchColorPicker));
    win.on_open_general_settings(launch(AppEvent::ShowMainWindowPage(1)));
    win.on_launch_ruler(launch(AppEvent::HotkeyTriggered(ModuleId::ScreenRuler)));
    win.on_launch_shortcut_guide(launch(AppEvent::LaunchShortcutGuide));
    win.on_launch_crop_and_lock(launch(AppEvent::LaunchCropAndLock));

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
                        if let Err(error) = w.hide() {
                            show_error(error);
                        }
                        FLYOUT_LAST_CLOSED.with(|t| t.set(Some(Instant::now())));
                    }
                });
            }
            EventResult::Propagate
        });
    }

    if let Err(error) = win.show() {
        return show_error(error);
    }
    place_tray_flyout(win.window(), dark);
    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                place_tray_flyout(w.window(), dark);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn populate_color_editor(win: &ColorEditorWindow, state: &Arc<SharedAppState>, color: RgbColor) {
    let dark = state.resolve_dark_theme();
    apply_theme(win.global::<Theme>(), dark);
    sync_window_dark_frame(win.window(), dark);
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

    let format_rows: Vec<ColorFormatRow> = cfg
        .color_picker
        .enabled_formats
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
        state.save_and_apply(cfg);
    }

    if let Some(existing) = slot.borrow().as_ref() {
        populate_color_editor(existing, state, color);
        if let Err(error) = existing.show() {
            return show_error(error);
        }
        if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(existing.window())) {
            position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
        }
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let win = match ColorEditorWindow::new() {
        Ok(win) => win,
        Err(err) => return show_error(err),
    };
    populate_color_editor(&win, state, color);

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                drag_window(w.window());
            }
        });
    }
    {
        let sl = Rc::clone(slot);
        win.on_close_window(move || {
            close_window(&sl);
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
    win.on_copy_format(move |val| {
        if let Err(error) = copy_text_to_clipboard(&val) {
            show_error(error);
        }
    });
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
        win.window().on_close_requested(move || {
            slot_clone.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let dark = state.resolve_dark_theme();
    if let Err(error) = win.show() {
        return show_error(error);
    }
    if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(win.window())) {
        position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
    }
    apply_win11_chrome(win.window(), true);
    sync_window_dark_frame(win.window(), dark);
    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                if let (Some((cx, cy)), Some(hwnd)) = (cursor_pos, slint_hwnd(w.window())) {
                    position_window_near_point(hwnd, COLOR_EDITOR_W, COLOR_EDITOR_H, cx, cy);
                }
                apply_win11_chrome(w.window(), false);
                sync_window_dark_frame(w.window(), dark);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn populate_conflicts_window(win: &ConflictsWindow, state: &Arc<SharedAppState>) {
    let dark = state.resolve_dark_theme();
    apply_theme(win.global::<Theme>(), dark);
    sync_window_dark_frame(win.window(), dark);
    let en = state.resolve_english();
    win.global::<I18n>().set_en(en);

    let shortcut_lbl = if en {
        "Activation shortcut"
    } else {
        "激活快捷键"
    };

    let groups: Vec<ConflictGroupItem> = state
        .collect_hotkey_conflicts()
        .into_iter()
        .map(|g| {
            let entries: Vec<ConflictModuleEntry> = g
                .modules
                .iter()
                .map(|&idx| {
                    let (en_name, zh_name) = module_name(idx);
                    ConflictModuleEntry {
                        module_idx: idx,
                        shortcut_name: SharedString::from(match (idx, en) {
                            (3, true) => "Activate Shortcut Guide",
                            (3, false) => "激活快捷键指南",
                            _ => shortcut_lbl,
                        }),
                        module_name: SharedString::from(if en { en_name } else { zh_name }),
                    }
                })
                .collect();
            ConflictGroupItem {
                module_idx: g.modules[0],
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
        let parent = UI_MAIN_SLOT.with(|slot| slint_hwnd(slot.borrow().as_ref()?.window()));
        center_dialog(hwnd, parent);
    }
}

fn open_or_focus_conflicts_window(
    slot: &Rc<RefCell<Option<ConflictsWindow>>>,
    state: &Arc<SharedAppState>,
) {
    if let Some(existing) = slot.borrow().as_ref() {
        populate_conflicts_window(existing, state);
        if let Err(error) = existing.show() {
            return show_error(error);
        }
        center_conflicts(existing);
        apply_win11_chrome(existing.window(), true);
        return;
    }

    let win = match ConflictsWindow::new() {
        Ok(win) => win,
        Err(err) => return show_error(err),
    };
    populate_conflicts_window(&win, state);

    {
        let weak = win.as_weak();
        win.on_drag_window(move || {
            if let Some(w) = weak.upgrade() {
                drag_window(w.window());
            }
        });
    }
    {
        let weak = win.as_weak();
        win.on_resize_window(move |dir_code| {
            if let Some(w) = weak.upgrade() {
                resize_window(w.window(), dir_code);
            }
        });
    }
    {
        let sl = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.on_close_window(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            close_window(&sl);
        });
    }
    {
        let st = Arc::clone(state);
        win.on_toggle_ignore(move |module_idx, ignored| {
            let mut cfg = st.config.read().clone();
            let spec = module_hotkeys(&cfg)[module_idx as usize].2.clone();
            let ignored_keys = &mut cfg.general.ignored_conflict_hotkeys;
            ignored_keys.retain(|key| *key != spec);
            if ignored {
                ignored_keys.push(spec);
            }
            st.save_and_apply(cfg);
            sync_all_windows_appearance_and_state(&st);
        });
    }
    {
        let st = Arc::clone(state);
        win.on_open_module_page(move |module_idx| {
            let _ = st
                .event_tx
                .send(AppEvent::ShowMainWindowPage(module_page(module_idx)));
        });
    }
    win.on_open_windows_shortcuts_docs(move || {
        open_external_url(WIN_SHORTCUTS_DOCS_URL);
    });

    {
        let weak = win.as_weak();
        win.window().on_winit_window_event(move |_ww, ev| {
            let open = weak.upgrade().is_some_and(|w| w.get_hotkey_dialog_open());
            hotkey_dialog::handle_window_event(open, ev)
        });
    }

    let open_hk = hotkey_dialog::install(&win, state);
    win.on_edit_module_hotkey(open_hk);

    {
        let sl = Rc::clone(slot);
        let st_close = Arc::clone(state);
        win.window().on_close_requested(move || {
            stop_hotkey_recording();
            st_close.sync_hotkeys();
            sl.borrow_mut().take();
            CloseRequestResponse::HideWindow
        });
    }

    let dark = state.resolve_dark_theme();
    if let Err(error) = win.show() {
        return show_error(error);
    }
    center_conflicts(&win);
    apply_win11_chrome(win.window(), true);
    sync_window_dark_frame(win.window(), dark);
    {
        let weak = win.as_weak();
        Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(w) = weak.upgrade() {
                center_conflicts(&w);
                apply_win11_chrome(w.window(), false);
                sync_window_dark_frame(w.window(), dark);
            }
        });
    }

    *slot.borrow_mut() = Some(win);
}

fn should_open_settings(start_in_tray: bool, minimized: bool, explicit: bool) -> bool {
    !minimized && (explicit || !start_in_tray)
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            show_error(error);
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    enable_per_monitor_dpi_awareness();

    let args: Vec<String> = std::env::args().collect();
    let arg_minimized = args.iter().any(|a| a == "--minimized");
    let arg_editor = args.iter().any(|a| a == "--editor");
    let arg_flyout = args.iter().any(|a| a == "--flyout");
    let arg_flyout_apps = args.iter().any(|a| a == "--flyout-apps");
    let arg_conflicts = args.iter().any(|a| a == "--conflicts");
    let arg_pick = args.iter().any(|a| a == "--pick");
    let arg_shortcut_guide = args.iter().any(|a| a == "--shortcut-guide");
    let arg_maximized = args.iter().any(|a| a == "--maximized");
    let arg_page = args
        .iter()
        .find_map(|a| a.strip_prefix("--page="))
        .map(str::parse::<i32>)
        .transpose()?;
    if let Some(page) = arg_page
        && !(0..=8).contains(&page)
    {
        return Err(format!("Invalid --page={page}, expected 0..=8").into());
    }
    let config_path = AppConfig::default_path()?;
    let mut config = AppConfig::load_or_create(&config_path)
        .map_err(|err| format!("{}\n{err}", config_path.display()))?;
    let explicit = arg_page.is_some() || arg_maximized || args.iter().any(|a| a == "--settings");
    let show_settings = should_open_settings(
        config.general.start_minimized_to_tray,
        arg_minimized,
        explicit,
    );
    let Some(mut instance_guard) = SingleInstanceGuard::acquire(show_settings)? else {
        return Ok(());
    };

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attrs| {
            if let Some((x, y, w, h)) = ruler::CREATING_OVERLAY.get() {
                // Leave the desktop visible until the first opaque frame is ready.
                return attrs
                    .with_class_name(rusttoys_winapi::screen::OVERLAY_CLASS)
                    .with_position(slint::winit_030::winit::dpi::PhysicalPosition::new(x, y))
                    .with_inner_size(slint::winit_030::winit::dpi::PhysicalSize::new(w, h))
                    .with_decorations(false)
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
        .select()?;

    config.general.run_at_startup = is_autostart_enabled()?;
    let (event_tx, event_rx) = unbounded::<AppEvent>();

    let wake_tx = event_tx.clone();
    instance_guard.spawn_wake_listener(move || {
        let _ = wake_tx.send(AppEvent::ShowMainWindow);
    })?;

    let aot = Arc::new(AlwaysOnTopModule::new(config.always_on_top.clone())?);
    let color_picker = Arc::new(ColorPickerModule::new(
        config.color_picker.clone(),
        event_tx.clone(),
    ));
    let hotkeys = HotkeyManager::start(event_tx.clone())?;

    let mouse_utils = Arc::new(MouseUtilitiesEngine::start()?);
    let state = Arc::new(SharedAppState {
        config: RwLock::new(config.clone()),
        config_path,
        aot,
        color_picker,
        awake: AwakeController::start(),
        crop_and_lock: CropThumbnailManager::start()?,
        gestures: KeyboardGestures::start(event_tx.clone(), mouse_utils.clone())?,
        mouse_utils,
        hotkeys,
        taskbar_badges: TaskbarBadgesOverlay::start()?,
        event_tx: event_tx.clone(),
    });
    state.sync_hotkeys();
    state.sync_gestures(&config);
    state.awake.apply(&config.awake);

    let tray_handle = tray::create_tray_icon(event_tx, state.resolve_english())?;

    UI_TRAY_HANDLE.with(|c| *c.borrow_mut() = Some(tray_handle));

    {
        let st_init = Arc::clone(&state);
        let init_color = config
            .color_picker
            .color_history
            .first()
            .copied()
            .unwrap_or(RgbColor::new(251, 251, 251));

        slint::invoke_from_event_loop(move || {
            if arg_shortcut_guide {
                shortcut_guide::show(&st_init, false);
            } else if arg_pick {
                st_init.color_picker.trigger(false);
            } else if arg_conflicts {
                UI_CONFLICTS_SLOT.with(|slot| {
                    open_or_focus_conflicts_window(slot, &st_init);
                });
            } else if arg_flyout || arg_flyout_apps {
                UI_FLYOUT_SLOT.with(|slot| {
                    toggle_or_open_tray_flyout(
                        slot,
                        &st_init,
                        if arg_flyout_apps { 1 } else { 0 },
                        false,
                    );
                });
            } else if arg_editor {
                let pos = match rusttoys_winapi::screen::get_cursor_pos() {
                    Ok(pos) => pos,
                    Err(error) => return rusttoys_winapi::show_error(error),
                };
                UI_EDITOR_SLOT.with(|slot| {
                    open_or_update_color_editor(slot, &st_init, init_color, Some(pos));
                });
            } else if show_settings {
                UI_MAIN_SLOT.with(|slot| {
                    open_or_focus_main_window(slot, &st_init, arg_page);
                    if arg_maximized && let Some(w) = slot.borrow().as_ref() {
                        let weak = w.as_weak();
                        Timer::single_shot(Duration::from_millis(60), move || {
                            if let Some(w) = weak.upgrade() {
                                let _ = w.window().with_winit_window(|ww| ww.set_maximized(true));
                                w.set_is_maximized(true);
                            }
                        });
                    }
                });
            }
        })?;
    }

    std::thread::Builder::new()
        .name("rusttoys-event-dispatcher".into())
        .spawn(move || {
            for event in event_rx {
                let quit = matches!(event, AppEvent::Quit);
                if let Err(error) = dispatch(&state, event) {
                    show_error(error);
                    break;
                }
                if quit {
                    break;
                }
            }
        })?;

    slint::run_event_loop_until_quit()?;
    drop(instance_guard);
    Ok(())
}

fn dispatch(state: &Arc<SharedAppState>, event: AppEvent) -> Result<(), slint::EventLoopError> {
    use AppEvent::*;
    use ModuleId::*;
    let ui = |action: fn(&Arc<SharedAppState>)| {
        let st = Arc::clone(state);
        slint::invoke_from_event_loop(move || action(&st))
    };
    match event {
        HotkeyTriggered(AlwaysOnTop) => state.aot.on_hotkey(),
        HotkeyTriggered(MouseHighlighter) => state.mouse_utils.toggle_highlighter(),
        HotkeyTriggered(MouseCrosshairs) => state.mouse_utils.toggle_crosshairs(),
        HotkeyTriggered(ColorPicker) | LaunchColorPicker => state.color_picker.trigger(false),
        PickColorFromEditor => state.color_picker.trigger(true),
        HotkeyTriggered(ScreenRuler) => ui(|st| {
            let cfg = st.config.read().screen_ruler.clone();
            ruler::toggle(cfg, st.resolve_english(), st.resolve_dark_theme());
        })?,
        HotkeyTriggered(ShortcutGuide) => ui(|st| shortcut_guide::toggle(st, true))?,
        LaunchShortcutGuide => ui(|st| shortcut_guide::toggle(st, false))?,
        HoldWinShowGuide => ui(|st| shortcut_guide::show(st, true))?,
        HotkeyTriggered(CropAndLock) => ui(crop_and_lock::start)?,
        LaunchCropAndLock => ui(|st| {
            // Let the flyout disappear before capturing the desktop.
            let st = Arc::clone(st);
            Timer::single_shot(Duration::from_millis(50), move || crop_and_lock::start(&st));
        })?,
        ShowTaskbarIndicators(true) => state.taskbar_badges.show(state.resolve_dark_theme()),
        ShowTaskbarIndicators(false) => state.taskbar_badges.hide(),
        ToggleTrayFlyout => {
            ui(|st| UI_FLYOUT_SLOT.with(|slot| toggle_or_open_tray_flyout(slot, st, 0, true)))?
        }
        ShowMainWindow => {
            ui(|st| UI_MAIN_SLOT.with(|slot| open_or_focus_main_window(slot, st, None)))?
        }
        ShowMainWindowPage(page) => {
            let st = Arc::clone(state);
            slint::invoke_from_event_loop(move || {
                UI_MAIN_SLOT.with(|slot| open_or_focus_main_window(slot, &st, Some(page)))
            })?;
        }
        OpenColorEditor { color, cursor_pos } => {
            let st = Arc::clone(state);
            slint::invoke_from_event_loop(move || {
                UI_EDITOR_SLOT
                    .with(|slot| open_or_update_color_editor(slot, &st, color, cursor_pos))
            })?;
        }
        Quit => {
            state.gestures.stop();
            state.taskbar_badges.shutdown();
            state.aot.shutdown();
            state.color_picker.shutdown();
            state.awake.shutdown();
            state.crop_and_lock.shutdown();
            state.mouse_utils.shutdown();
            state.hotkeys.stop();
            slint::invoke_from_event_loop(|| {
                shortcut_guide::close();
                crop_and_lock::cancel();
                if let Err(error) = slint::quit_event_loop() {
                    show_error(error);
                }
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_respects_tray_preference_and_explicit_requests() {
        assert!(!should_open_settings(true, false, false));
        assert!(should_open_settings(false, false, false));
        assert!(should_open_settings(true, false, true));
        assert!(!should_open_settings(false, true, false));
    }
}
