use crate::hotkey_dialog::hotkey_parts;
use crate::{
    SharedAppState, apply_theme, apply_win11_chrome, module_hotkeys, module_name,
    show_guide_window, slint_hwnd, sync_window_dark_frame,
};
use rusttoys_core::{AppEvent, ModuleId, ShortcutGuidePosition};
use rusttoys_ui::{I18n, ShortcutGuideItem, ShortcutGuideWindow, Theme};
use rusttoys_winapi::screen::get_cursor_pos;
use rusttoys_winapi::shortcut_guide::is_foreground_app_excluded;
use rusttoys_winapi::show_error;
use rusttoys_winapi::theme::animations_enabled;
use rusttoys_winapi::window::{
    bring_window_to_front, disable_window_transitions, move_window, popup_monitor,
    set_window_alpha, wait_for_vsync,
};
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{KeyCode, PhysicalKey};
use slint::winit_030::winit::platform::windows::WindowExtWindows;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    ComponentHandle, ModelRc, PhysicalPosition, PhysicalSize, SharedString, Timer, VecModel,
};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{POINT, RECT};

static ANIM_GEN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static GUIDE: RefCell<Option<ShortcutGuideWindow>> = const { RefCell::new(None) };
    static CLOSING: Cell<bool> = const { Cell::new(false) };
    static LAST_POSITION: Cell<ShortcutGuidePosition> = const { Cell::new(ShortcutGuidePosition::Right) };
}

type Labels = (&'static str, &'static str);
// Stable pin ID, category, title, subtitle, keycaps. Each label is (English, Chinese).
type Shortcut = (
    &'static str,
    Labels,
    Labels,
    Labels,
    &'static [&'static str],
);

const NONE: Labels = ("", "");
const RECOMMENDED: Labels = ("Recommended", "常用推荐");
const DESKTOP: Labels = ("Desktop Shortcuts", "桌面快捷方式");
const WINDOWS: Labels = ("Window Management", "窗口管理");
const VIRTUAL: Labels = ("Virtual Desktops", "虚拟桌面");
const TASKBAR: Labels = ("Taskbar", "任务栏");
const SYSTEM: Labels = ("System & Accessibility", "系统与辅助功能");
const GENERAL: Labels = ("General", "常规");
const RULER: Labels = ("Screen Ruler", "屏幕标尺");

#[rustfmt::skip]
const WINDOWS_SHORTCUTS: &[Shortcut] = &[
    ("win.explorer", RECOMMENDED, ("Open File Explorer", "打开文件资源管理器"), NONE, &["Win", "E"]),
    ("win.settings", RECOMMENDED, ("Open Settings", "打开设置"), NONE, &["Win", "I"]),
    ("win.lock", RECOMMENDED, ("Lock PC", "锁定电脑"), NONE, &["Win", "L"]),
    ("win.desktop", RECOMMENDED, ("Show or hide desktop", "显示或隐藏桌面"), NONE, &["Win", "D"]),
    ("win.clipboard", RECOMMENDED, ("Open clipboard history", "打开剪贴板历史记录"), NONE, &["Win", "V"]),
    ("win.snip", RECOMMENDED, ("Capture screen snip", "截取屏幕截图"), NONE, &["Win", "Shift", "S"]),
    ("win.search", RECOMMENDED, ("Open Search", "打开搜索"), NONE, &["Win", "S"]),
    ("win.taskmgr", RECOMMENDED, ("Open Task Manager", "打开任务管理器"), NONE, &["Ctrl", "Shift", "Esc"]),

    ("win.close", DESKTOP, ("Close active window", "关闭活动窗口"), NONE, &["Alt", "F4"]),
    ("win.shutdown", DESKTOP, ("Open shutdown dialog", "打开关机对话框"),
        ("When no windows are open", "没有打开的窗口时"), &["Alt", "F4"]),
    ("win.cycle", DESKTOP, ("Cycle through open windows", "切换打开的窗口"), NONE, &["Alt", "Esc"]),
    ("win.sysmenu", DESKTOP, ("Window context menu", "窗口上下文菜单"), NONE, &["Alt", "Space"]),
    ("win.alttab", DESKTOP, ("Switch between open apps", "在打开的应用间切换"),
        ("Press Tab multiple times", "按多次 Tab 时"), &["Alt", "Tab"]),
    ("win.ctrlalttab", DESKTOP, ("View open apps", "查看打开的应用"), NONE, &["Ctrl", "Alt", "Tab"]),
    ("win.quicklink", DESKTOP, ("Open Quick Link menu", "打开快速链接菜单"), NONE, &["Win", "X"]),
    ("win.run", DESKTOP, ("Open Run dialog", "打开“运行”对话框"), NONE, &["Win", "R"]),
    ("win.quicksettings", DESKTOP, ("Open Quick Settings", "打开快速设置"), NONE, &["Win", "A"]),
    ("win.notifications", DESKTOP, ("Open Notification Center", "打开通知中心"), NONE, &["Win", "N"]),
    ("win.widgets", DESKTOP, ("Open Widgets", "打开小组件"), NONE, &["Win", "W"]),
    ("win.emoji", DESKTOP, ("Open emoji & symbols", "打开表情符号和符号"), NONE, &["Win", "."]),
    ("win.input", DESKTOP, ("Switch input language", "切换输入法和键盘布局"), NONE, &["Win", "Space"]),

    ("win.snap_layouts", WINDOWS, ("Open Snap Layouts", "打开贴靠布局"), NONE, &["Win", "Z"]),
    ("win.snap_left", WINDOWS, ("Snap window left", "将窗口贴靠到左侧"), NONE, &["Win", "←"]),
    ("win.snap_right", WINDOWS, ("Snap window right", "将窗口贴靠到右侧"), NONE, &["Win", "→"]),
    ("win.maximize", WINDOWS, ("Maximize window", "最大化窗口"), NONE, &["Win", "↑"]),
    ("win.minimize", WINDOWS, ("Minimize or restore window", "最小化或还原窗口"), NONE, &["Win", "↓"]),
    ("win.min_all", WINDOWS, ("Minimize all windows", "最小化所有窗口"), NONE, &["Win", "M"]),
    ("win.restore_all", WINDOWS, ("Restore minimized windows", "还原已最小化的窗口"), NONE, &["Win", "Shift", "M"]),
    ("win.move_left", WINDOWS, ("Move to left monitor", "移动到左侧显示器"), NONE, &["Win", "Shift", "←"]),
    ("win.move_right", WINDOWS, ("Move to right monitor", "移动到右侧显示器"), NONE, &["Win", "Shift", "→"]),

    ("win.taskview", VIRTUAL, ("Open Task View", "打开任务视图"), NONE, &["Win", "Tab"]),
    ("win.vd_new", VIRTUAL, ("Add a virtual desktop", "新建虚拟桌面"), NONE, &["Win", "Ctrl", "D"]),
    ("win.vd_left", VIRTUAL, ("Switch to left desktop", "切换到左侧虚拟桌面"), NONE, &["Win", "Ctrl", "←"]),
    ("win.vd_right", VIRTUAL, ("Switch to right desktop", "切换到右侧虚拟桌面"), NONE, &["Win", "Ctrl", "→"]),
    ("win.vd_close", VIRTUAL, ("Close current desktop", "关闭当前虚拟桌面"), NONE, &["Win", "Ctrl", "F4"]),

    ("win.tb_open", TASKBAR, ("Open taskbar app 1–9", "打开任务栏第 1–9 个应用"), NONE, &["Win", "1–9"]),
    ("win.tb_new", TASKBAR, ("Open new app instance", "打开应用的新实例"), NONE, &["Win", "Shift", "1–9"]),
    ("win.tb_admin", TASKBAR, ("Open app as administrator", "以管理员身份打开应用"), NONE, &["Win", "Ctrl", "Shift", "1–9"]),
    ("win.tb_cycle", TASKBAR, ("Cycle taskbar apps", "遍历任务栏应用"), NONE, &["Win", "T"]),
    ("win.tb_tray", TASKBAR, ("Focus notification area", "聚焦系统托盘通知区域"), NONE, &["Win", "B"]),

    ("win.mag_in", SYSTEM, ("Magnifier zoom in", "放大镜放大"), NONE, &["Win", "+"]),
    ("win.mag_out", SYSTEM, ("Magnifier zoom out", "放大镜缩小"), NONE, &["Win", "-"]),
    ("win.mag_exit", SYSTEM, ("Exit Magnifier", "退出放大镜"), NONE, &["Win", "Esc"]),
    ("win.voice", SYSTEM, ("Open Voice Typing", "打开语音输入"), NONE, &["Win", "H"]),
    ("win.cast", SYSTEM, ("Open Cast", "打开投放"), NONE, &["Win", "K"]),
    ("win.project", SYSTEM, ("Choose presentation mode", "选择投影模式"), NONE, &["Win", "P"]),
    ("win.a11y", SYSTEM, ("Open Accessibility settings", "打开辅助功能设置"), NONE, &["Win", "U"]),
    ("win.feedback", SYSTEM, ("Open Feedback Hub", "打开反馈中心"), NONE, &["Win", "F"]),
];

#[rustfmt::skip]
const RULER_SHORTCUTS: &[Shortcut] = &[
    ("app.ruler.bounds", RULER, ("Bounds mode", "边界测量"), NONE, &["Ctrl", "1"]),
    ("app.ruler.spacing", RULER, ("Spacing mode", "间距测量"), NONE, &["Ctrl", "2"]),
    ("app.ruler.horizontal", RULER, ("Horizontal mode", "水平测量"), NONE, &["Ctrl", "3"]),
    ("app.ruler.vertical", RULER, ("Vertical mode", "垂直测量"), NONE, &["Ctrl", "4"]),
];

fn activation(module: ModuleId) -> (&'static str, Labels) {
    match module {
        ModuleId::AlwaysOnTop => (
            "app.aot",
            ("Pin or unpin active window", "置顶或取消置顶活动窗口"),
        ),
        ModuleId::ColorPicker => ("app.cp", ("Pick screen color", "拾取屏幕颜色")),
        ModuleId::ScreenRuler => ("app.ruler", ("Start measuring", "开始度量")),
        ModuleId::ShortcutGuide => ("app.sg", ("Open Shortcut Guide", "打开快捷键指南")),
        ModuleId::TextExtractor => ("app.ocr", ("Extract text from screen", "提取屏幕文字")),
        ModuleId::MouseHighlighter => (
            "app.mouse.hl",
            ("Toggle Mouse Highlighter", "切换鼠标荧光笔"),
        ),
        ModuleId::MouseCrosshairs => (
            "app.mouse.ch",
            ("Toggle Mouse Pointer Crosshairs", "切换鼠标指针十字准星"),
        ),
    }
}

fn matches_query(query: &str, labels: [Labels; 3], keys: &[SharedString]) -> bool {
    if query.is_empty()
        || labels.into_iter().any(|(en, zh)| {
            en.to_ascii_lowercase().contains(query) || zh.to_ascii_lowercase().contains(query)
        })
    {
        return true;
    }

    // Accept individual keycaps and chords such as "Win E", "Win+E" and "Win + E".
    let caps: Vec<_> = keys.iter().map(|key| key.as_str()).collect();
    let chord = caps.join(" ").to_ascii_lowercase();
    chord.contains(query)
        || (query.len() > 1 && chord.replace(' ', "+").contains(&query.replace(' ', "")))
}

fn refresh_items(w: &ShortcutGuideWindow, state: &SharedAppState) {
    let en = w.global::<I18n>().get_en();
    let localize =
        |(english, chinese): Labels| SharedString::from(if en { english } else { chinese });
    let query = w.get_search_query().trim().to_ascii_lowercase();
    let cfg = state.config.read();
    let pins = &cfg.shortcut_guide.pinned_shortcuts;
    let mut items = Vec::new();
    let mut pinned = Vec::new();
    let mut section = None;

    let mut add = |id: &str, category: Labels, title: Labels, sub: Labels, keys: Vec<_>| {
        if !matches_query(&query, [category, title, sub], &keys) {
            return;
        }
        // Only emit a heading after the first matching shortcut in its section.
        if section != Some(category) {
            section = Some(category);
            items.push(ShortcutGuideItem {
                is_header: true,
                title: localize(category),
                ..Default::default()
            });
        }
        let row = ShortcutGuideItem {
            id: id.into(),
            title: localize(title),
            subtitle: localize(sub),
            keys: ModelRc::new(VecModel::from(keys)),
            pinned: pins.iter().any(|pin| pin == id),
            is_header: false,
        };
        if row.pinned {
            pinned.push(row.clone());
        }
        items.push(row);
    };

    let fixed = if w.get_active_tab() == 0 {
        WINDOWS_SHORTCUTS
    } else {
        for (idx, (module, enabled, hotkey)) in module_hotkeys(&cfg).into_iter().enumerate() {
            if enabled {
                let (id, subtitle) = activation(module);
                add(
                    id,
                    GENERAL,
                    module_name(idx as i32),
                    subtitle,
                    hotkey_parts(hotkey.modifiers, hotkey.vk),
                );
            }
        }
        if cfg.screen_ruler.enabled {
            RULER_SHORTCUTS
        } else {
            &[]
        }
    };
    for &(id, category, title, sub, keys) in fixed {
        let caps = keys.iter().copied().map(SharedString::from).collect();
        add(id, category, title, sub, caps);
    }
    drop(cfg);
    w.set_pinned_items(ModelRc::new(VecModel::from(pinned)));
    w.set_items(ModelRc::new(VecModel::from(items)));
}

fn refresh(w: &ShortcutGuideWindow, state: &SharedAppState, dark: bool) {
    apply_theme(w.global::<Theme>(), dark);
    w.global::<I18n>().set_en(state.resolve_english());
    refresh_items(w, state);
}

fn install(w: &ShortcutGuideWindow, state: &Arc<SharedAppState>) {
    let weak = w.as_weak();
    let st = Arc::clone(state);
    w.on_tab_changed(move |_| {
        if let Some(w) = weak.upgrade() {
            refresh_items(&w, &st);
        }
    });
    let weak = w.as_weak();
    let st = Arc::clone(state);
    w.on_search_changed(move |_| {
        if let Some(w) = weak.upgrade() {
            refresh_items(&w, &st);
        }
    });
    let weak = w.as_weak();
    let st = Arc::clone(state);
    w.on_toggle_pin(move |id| {
        let Some(w) = weak.upgrade() else { return };
        {
            let mut cfg = st.config.read().clone();
            let pins = &mut cfg.shortcut_guide.pinned_shortcuts;
            if pins.iter().any(|pin| pin == id.as_str()) {
                pins.retain(|pin| pin != id.as_str());
            } else {
                pins.push(id.to_string());
            }
            st.save_and_apply(cfg);
        }
        refresh_items(&w, &st);
    });

    let weak = w.as_weak();
    let st = Arc::clone(state);
    w.on_open_settings(move || {
        if let Some(w) = weak.upgrade() {
            cancel_anim();
            crate::hide_window(&w);
            let _ = st.event_tx.send(AppEvent::ShowMainWindowPage(5));
        }
    });
    let weak = w.as_weak();
    w.on_close_requested(move || {
        if let Some(w) = weak.upgrade() {
            hide_animated(&w);
        }
    });

    let weak = w.as_weak();
    let st = Arc::clone(state);
    w.window().on_winit_window_event(move |_, event| {
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
        {
            if event.state == ElementState::Pressed
                && !event.repeat
                && let Some(w) = weak.upgrade()
            {
                if w.get_search_query().is_empty() {
                    hide_animated(&w);
                } else {
                    w.set_search_query(SharedString::default());
                    refresh_items(&w, &st);
                }
            }
            return EventResult::PreventDefault;
        }
        EventResult::Propagate
    });
}

fn cancel_anim() -> u64 {
    CLOSING.set(false);
    ANIM_GEN.fetch_add(1, Ordering::SeqCst) + 1
}

fn dock_geometry(
    work: RECT,
    scale: f32,
    position: ShortcutGuidePosition,
) -> (PhysicalPosition, PhysicalSize) {
    const MARGIN_LOGICAL: f32 = 8.0;
    let margin = (MARGIN_LOGICAL * scale).round() as i32;
    let height = (work.bottom - work.top - margin * 2).max(400) as u32;
    let width =
        ((540.0 * scale).round() as u32).min((work.right - work.left - margin * 2).max(360) as u32);
    let x = match position {
        ShortcutGuidePosition::Left => work.left + margin,
        ShortcutGuidePosition::Right => work.right - margin - width as i32,
    };
    (
        PhysicalPosition::new(x, work.top + margin),
        PhysicalSize::new(width, height),
    )
}

fn apply_dock(window: &slint::Window, work: RECT, scale: f32, position: ShortcutGuidePosition) {
    let (pos, size) = dock_geometry(work, scale, position);
    if window.position() != pos {
        window.set_position(pos);
    }
    if window.size() != size {
        window.set_size(size);
    }
}

fn visible_guide() -> Option<ShortcutGuideWindow> {
    GUIDE.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|w| w.window().is_visible())
            .map(ComponentHandle::clone_strong)
    })
}

fn style_window(window: &slint::Window, dark: bool, focus: bool, initial_alpha: Option<u8>) {
    let _ = window.with_winit_window(|ww| {
        ww.set_skip_taskbar(true);
        ww.set_resizable(false);
    });
    apply_win11_chrome(window, focus);
    sync_window_dark_frame(window, dark);
    if let Some(hwnd) = slint_hwnd(window) {
        disable_window_transitions(hwnd);
        if let Some(alpha) = initial_alpha {
            set_window_alpha(hwnd, alpha);
        }
        if focus {
            bring_window_to_front(hwnd);
        }
    }
}

#[derive(Clone, Copy)]
struct GlideSpec {
    start_x: i32,
    end_x: i32,
    y: i32,
    start_alpha: u8,
    end_alpha: u8,
    duration: Duration,
    hide_on_finish: bool,
}

/// Runs a `DwmFlush`-paced glide + opacity transition on a lightweight background ticker,
/// applying `SetWindowPos` and `SetLayeredWindowAttributes` on the UI thread with zero
/// Slint software re-renders and zero `SetTimer` judder.
fn run_vsync_transition(w: &ShortcutGuideWindow, anim_id: u64, spec: GlideSpec) {
    let weak = w.as_weak();
    let _ = std::thread::Builder::new()
        .name("rusttoys-guide-anim".into())
        .spawn(move || {
            let started = Instant::now();
            loop {
                if ANIM_GEN.load(Ordering::Acquire) != anim_id {
                    break;
                }
                if !wait_for_vsync() {
                    std::thread::sleep(Duration::from_millis(8));
                }
                if ANIM_GEN.load(Ordering::Acquire) != anim_id {
                    break;
                }
                let t = started
                    .elapsed()
                    .div_duration_f32(spec.duration)
                    .clamp(0.0, 1.0);
                let pos_ease = if spec.hide_on_finish {
                    t * t * (3.0 - 2.0 * t)
                } else {
                    1.0 - (1.0 - t).powi(4)
                };
                let alpha_ease = if spec.hide_on_finish {
                    t
                } else {
                    1.0 - (1.0 - t).powi(3)
                };
                let x =
                    spec.start_x + ((spec.end_x - spec.start_x) as f32 * pos_ease).round() as i32;
                let alpha = (f32::from(spec.start_alpha)
                    + (f32::from(spec.end_alpha) - f32::from(spec.start_alpha)) * alpha_ease)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let done = t >= 1.0;

                let w_step = weak.clone();
                let posted = slint::invoke_from_event_loop(move || {
                    if ANIM_GEN.load(Ordering::Acquire) != anim_id {
                        return;
                    }
                    let Some(w) = w_step.upgrade() else { return };
                    if !w.window().is_visible() {
                        return;
                    }
                    if let Some(hwnd) = slint_hwnd(w.window()) {
                        move_window(hwnd, x, spec.y);
                        set_window_alpha(hwnd, alpha);
                    }
                    if done && spec.hide_on_finish {
                        CLOSING.set(false);
                        crate::hide_window(&w);
                    }
                });
                if done || posted.is_err() {
                    break;
                }
            }
        });
}

fn hide_animated(w: &ShortcutGuideWindow) {
    if !w.window().is_visible() || CLOSING.get() {
        return;
    }
    let anim_id = cancel_anim();
    if animations_enabled() {
        CLOSING.set(true);
        let cur = w.window().position();
        let (work, _) = popup_monitor(POINT { x: cur.x, y: cur.y });
        let width = w.window().size().width as i32;
        let end_x = match LAST_POSITION.get() {
            ShortcutGuidePosition::Left => work.left,
            ShortcutGuidePosition::Right => (work.right - width).max(work.left),
        };
        run_vsync_transition(
            w,
            anim_id,
            GlideSpec {
                start_x: cur.x,
                end_x,
                y: cur.y,
                start_alpha: 255,
                end_alpha: 0,
                duration: Duration::from_millis(130),
                hide_on_finish: true,
            },
        );
    } else {
        crate::hide_window(w);
    }
}

pub fn toggle(state: &Arc<SharedAppState>, check_excluded: bool) {
    if let Some(w) = visible_guide() {
        if CLOSING.get() {
            show(state, check_excluded);
        } else {
            hide_animated(&w);
        }
    } else {
        show(state, check_excluded);
    }
}

pub fn show(state: &Arc<SharedAppState>, check_excluded: bool) {
    let sg = state.config.read().shortcut_guide.clone();
    if !sg.enabled || (check_excluded && is_foreground_app_excluded(&sg.excluded_apps)) {
        return;
    }
    let dark = state.resolve_dark_theme();
    LAST_POSITION.set(sg.window_position);
    if let Some(w) = visible_guide() {
        let anim_id = cancel_anim();
        let pos = w.window().position();
        let (work, scale) = popup_monitor(POINT { x: pos.x, y: pos.y });
        let (target, _) = dock_geometry(work, scale, sg.window_position);
        style_window(w.window(), dark, true, None);
        if animations_enabled() && pos.x != target.x {
            run_vsync_transition(
                &w,
                anim_id,
                GlideSpec {
                    start_x: pos.x,
                    end_x: target.x,
                    y: target.y,
                    start_alpha: 255,
                    end_alpha: 255,
                    duration: Duration::from_millis(150),
                    hide_on_finish: false,
                },
            );
        } else if let Some(hwnd) = slint_hwnd(w.window()) {
            move_window(hwnd, target.x, target.y);
            set_window_alpha(hwnd, 255);
        }
        return;
    }

    let w = GUIDE.with(|slot| -> Result<_, slint::PlatformError> {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            let w = ShortcutGuideWindow::new()?;
            install(&w, state);
            *slot = Some(w);
        }
        Ok(slot.as_ref().expect("guide initialized").clone_strong())
    });
    let w = match w {
        Ok(w) => w,
        Err(err) => return show_error(err),
    };
    let anim_id = cancel_anim();
    w.set_search_query(SharedString::default());
    refresh(&w, state, dark);

    let (x, y) = match get_cursor_pos() {
        Ok(pos) => pos,
        Err(error) => return rusttoys_winapi::show_error(error),
    };
    let (work, scale) = popup_monitor(POINT { x, y });
    let (target, size) = dock_geometry(work, scale, sg.window_position);
    let animate = animations_enabled();
    // Keep 100% of the window inside the monitor work area from frame 0 so Win32 GDI VisRgn
    // never clips off-screen pixels (like the top-right close button) during the initial paint.
    let start_x = if animate {
        match sg.window_position {
            ShortcutGuidePosition::Left => work.left,
            ShortcutGuidePosition::Right => (work.right - size.width as i32).max(work.left),
        }
    } else {
        target.x
    };
    let start_pos = PhysicalPosition::new(start_x, target.y);

    if let Err(error) = show_guide_window(&w, start_pos, size, scale, dark) {
        return show_error(error);
    }
    // Keep alpha at 0 until Slint presents the first dark/light frame so dark mode never flashes white.
    style_window(w.window(), dark, true, Some(0));
    w.window().request_redraw();

    let weak = w.as_weak();
    Timer::single_shot(Duration::from_millis(24), move || {
        if ANIM_GEN.load(Ordering::Acquire) != anim_id {
            return;
        }
        let Some(w) = weak.upgrade() else { return };
        if !w.window().is_visible() {
            return;
        }
        w.window().request_redraw();
        if animate {
            run_vsync_transition(
                &w,
                anim_id,
                GlideSpec {
                    start_x,
                    end_x: target.x,
                    y: target.y,
                    start_alpha: 0,
                    end_alpha: 255,
                    duration: Duration::from_millis(180),
                    hide_on_finish: false,
                },
            );
        } else if let Some(hwnd) = slint_hwnd(w.window()) {
            move_window(hwnd, target.x, target.y);
            set_window_alpha(hwnd, 255);
        }
    });
}

pub fn sync_if_open(state: &Arc<SharedAppState>) {
    if let Some(w) = visible_guide() {
        let (enabled, position) = {
            let cfg = state.config.read();
            (
                cfg.shortcut_guide.enabled,
                cfg.shortcut_guide.window_position,
            )
        };
        if enabled {
            cancel_anim();
            LAST_POSITION.set(position);
            let dark = state.resolve_dark_theme();
            let pos = w.window().position();
            let (work, scale) = popup_monitor(POINT { x: pos.x, y: pos.y });
            apply_dock(w.window(), work, scale, position);
            refresh(&w, state, dark);
            style_window(w.window(), dark, false, Some(255));
        } else {
            cancel_anim();
            crate::hide_window(&w);
        }
    }
}

pub fn close() {
    cancel_anim();
    if let Some(w) = GUIDE.with(|slot| slot.borrow_mut().take()) {
        crate::hide_window(&w);
    }
}
