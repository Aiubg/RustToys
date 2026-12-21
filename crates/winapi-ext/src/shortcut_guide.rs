use crate::bitmap::Bitmap;
use crate::gui_thread::{COMMAND, GuiThread, STOP, pump_messages};
use crate::window::{get_foreground_window, get_window_process_name};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{
    COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, RPC_E_CHANGED_MODE, SIZE, WPARAM,
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
    CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, FW_NORMAL, GdiFlush, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ClassNamePropertyId,
    UIA_ControlTypePropertyId,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, FindWindowW, HWND_TOPMOST, PostQuitMessage, RegisterClassW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow,
    ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Error, Result, w};

pub fn is_foreground_app_excluded(excluded_apps: &[String]) -> bool {
    fn normalize(name: &str) -> String {
        let mut name = name.trim().to_lowercase();
        if name.ends_with(".exe") {
            name.truncate(name.len() - 4);
        }
        name
    }

    if excluded_apps.is_empty() {
        return false;
    }
    let Some(name) = get_foreground_window().and_then(get_window_process_name) else {
        return false;
    };
    let name = normalize(&name);
    !name.is_empty() && excluded_apps.iter().any(|app| normalize(app) == name)
}

mod keyboard;
pub use keyboard::KeyboardGestures;

#[derive(Debug, Clone, Copy)]
pub struct TaskbarIconRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl TaskbarIconRect {
    fn center_x(self) -> i32 {
        self.left.midpoint(self.right)
    }

    fn same_icon(self, other: Self) -> bool {
        let dx = self.center_x().abs_diff(other.center_x());
        let dy = self
            .top
            .midpoint(self.bottom)
            .abs_diff(other.top.midpoint(other.bottom));
        dx <= 8 && dy <= 8 && dx * dx + dy * dy <= 64
    }
}

fn taskbar() -> Result<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
}

/// Primary taskbar buttons in Win+1 through Win+0 order, in physical screen pixels.
pub fn query_taskbar_app_rects() -> Result<Vec<TaskbarIconRect>> {
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if init != RPC_E_CHANGED_MODE {
        init.ok()?;
    }
    // Drop all UIA interfaces before balancing S_OK or S_FALSE. An existing
    // apartment with a different model belongs to the caller.
    let rects = taskbar_buttons();
    if init.is_ok() {
        unsafe { CoUninitialize() };
    }

    let mut rects = rects?;
    rects.sort_unstable_by_key(|r| r.left);
    let mut icons: Vec<TaskbarIconRect> = Vec::with_capacity(10);
    for rect in rects {
        if !icons.iter().any(|icon| icon.same_icon(rect)) {
            icons.push(rect);
            if icons.len() == 10 {
                break;
            }
        }
    }
    Ok(icons)
}

fn taskbar_buttons() -> Result<Vec<TaskbarIconRect>> {
    unsafe {
        let hwnd = taskbar()?;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = uia.ElementFromHandle(hwnd)?;
        let buttons = uia.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_ButtonControlTypeId.0),
        )?;
        let apps = button_rects(&root, &buttons, true)?;
        if !apps.is_empty() {
            return Ok(apps);
        }

        // Windows 10 exposes the app buttons under a separate task list.
        let class = uia
            .CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("MSTaskListWClass"))?;
        let list = root.FindFirst(TreeScope_Descendants, &class)?;
        button_rects(&list, &buttons, false)
    }
}

fn button_rects(
    root: &IUIAutomationElement,
    buttons: &IUIAutomationCondition,
    require_app_id: bool,
) -> Result<Vec<TaskbarIconRect>> {
    unsafe {
        let elements = root.FindAll(TreeScope_Descendants, buttons)?;
        let mut rects = Vec::new();
        for i in 0..elements.Length()? {
            let Ok(element) = elements.GetElement(i) else {
                continue;
            };
            if require_app_id
                && !element
                    .CurrentAutomationId()
                    .is_ok_and(|id| String::from_utf16_lossy(&id).starts_with("Appid:"))
            {
                continue;
            }
            if let Ok(r) = element.CurrentBoundingRectangle()
                && r.right > r.left
                && r.bottom > r.top
            {
                rects.push(TaskbarIconRect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                });
            }
        }
        Ok(rects)
    }
}

enum BadgeCommand {
    Show(bool),
    Hide,
}

pub struct TaskbarBadgesOverlay {
    worker: GuiThread<BadgeCommand>,
    requested: Arc<AtomicBool>,
}

impl TaskbarBadgesOverlay {
    pub fn start() -> std::io::Result<Self> {
        let requested = Arc::new(AtomicBool::new(false));
        let visible = Arc::clone(&requested);
        let worker = GuiThread::start(
            "rusttoys-taskbar-badges",
            badge_window,
            move |hwnd, commands| {
                pump_messages(|msg| match msg.message {
                    COMMAND if msg.hwnd == hwnd => match commands.try_iter().last() {
                        Some(BadgeCommand::Show(dark)) => {
                            if let Err(error) = show_badges(hwnd, dark, &visible) {
                                hide_badges(hwnd);
                                crate::show_error(error);
                            }
                        }
                        Some(BadgeCommand::Hide) => hide_badges(hwnd),
                        None => {}
                    },
                    STOP if msg.hwnd == hwnd => unsafe { PostQuitMessage(0) },
                    _ => {}
                });
            },
        )?;
        Ok(Self { worker, requested })
    }

    pub fn show(&self, dark: bool) {
        self.requested.store(true, Ordering::Release);
        self.worker.send(BadgeCommand::Show(dark));
    }

    pub fn hide(&self) {
        self.requested.store(false, Ordering::Release);
        self.worker.send(BadgeCommand::Hide);
    }

    pub fn shutdown(&self) {
        self.requested.store(false, Ordering::Release);
        self.worker.shutdown();
    }
}

unsafe extern "system" fn badge_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn badge_window() -> Result<HWND> {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(badge_wnd_proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("RustToysTaskbarBadges"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class.lpszClassName,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(class.hInstance),
            None,
        )
    }
}

fn hide_badges(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

const PILL_SIZE: f32 = 34.0;
const HALF_PILL: f32 = PILL_SIZE / 2.0;
const CARET_HALF_W: f32 = 4.5;
const MARGIN: f32 = 10.0;
const CARET_HEIGHT: f32 = 5.0;

fn show_badges(hwnd: HWND, dark: bool, visible: &AtomicBool) -> Result<()> {
    let icons = query_taskbar_app_rects()?;
    if icons.is_empty() || !visible.load(Ordering::Acquire) {
        hide_badges(hwnd);
        return Ok(());
    }
    let dpi = unsafe { GetDpiForWindow(taskbar()?) };
    render_badges(hwnd, dark, &icons, dpi)?;
    // Explorer may still be responding to UI Automation when Win is released.
    if visible.load(Ordering::Acquire) {
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    Ok(())
}

fn render_badges(hwnd: HWND, dark: bool, icons: &[TaskbarIconRect], dpi: u32) -> Result<()> {
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let pad = ((MARGIN + HALF_PILL) * scale).ceil() as i32;
    let height = 2 * pad + (CARET_HEIGHT * scale).ceil() as i32;
    let invalid_bounds = || Error::new(E_INVALIDARG, "Invalid taskbar bounds");
    let top = icons.iter().map(|r| r.top).min().expect("nonempty taskbar");
    let left = icons
        .iter()
        .map(|r| r.center_x())
        .min()
        .expect("nonempty taskbar")
        .checked_sub(pad)
        .ok_or_else(invalid_bounds)?;
    let right = icons
        .iter()
        .map(|r| r.center_x())
        .max()
        .expect("nonempty taskbar")
        .checked_add(pad)
        .ok_or_else(invalid_bounds)?;
    let size = SIZE {
        cx: right.checked_sub(left).ok_or_else(invalid_bounds)?,
        cy: height,
    };
    let origin = POINT {
        x: left,
        y: top
            .checked_sub(height - ((MARGIN - 3.0) * scale).round() as i32)
            .ok_or_else(invalid_bounds)?,
    };
    let centers: Vec<_> = icons.iter().map(|r| r.center_x() - left).collect();
    let mut dib = Bitmap::new(size)?;
    dib.draw_digits(&centers, size.cx as usize, pad, scale)?;
    paint_pills(dib.pixels(), size.cx as usize, &centers, pad, scale, dark);

    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&origin),
            Some(&size),
            Some(dib.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
}

impl Bitmap {
    // Store the sum of each 4x4 block in the output DIB until compositing.
    fn draw_digits(&mut self, centers: &[i32], width: usize, cy: i32, scale: f32) -> Result<()> {
        let pill_px = (PILL_SIZE * scale).round() as usize;
        let side = 4 * pill_px;
        let mut scratch = Self::new(SIZE {
            cx: side as i32,
            cy: side as i32,
        })?;
        let dc = scratch.dc;
        let pixels = self.pixels();
        unsafe {
            let font = CreateFontW(
                -(20.0 * scale * 4.0).round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                u32::from(DEFAULT_PITCH.0),
                w!("Segoe UI Variable Text"),
            );
            if font.is_invalid() {
                return Err(Error::new(E_FAIL, "Cannot select taskbar badge font"));
            }
            let previous = SelectObject(dc, font.into());
            if previous.is_invalid() {
                let _ = DeleteObject(font.into());
                return Err(Error::new(E_FAIL, "Cannot select taskbar badge font"));
            }
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xFFFFFF));
            let mut success = true;
            for (&cx, digit) in centers.iter().zip("1234567890".encode_utf16()) {
                scratch.pixels().fill(0);
                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: side as i32,
                    bottom: side as i32,
                };
                DrawTextW(
                    dc,
                    &mut [digit],
                    &mut rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                if !GdiFlush().as_bool() {
                    success = false;
                    break;
                }
                let left = cx as usize - pill_px / 2;
                let top = cy as usize - pill_px / 2;
                let samples = scratch.pixels();
                for y in 0..pill_px {
                    let start = (top + y) * width + left;
                    for (x, pixel) in pixels[start..start + pill_px].iter_mut().enumerate() {
                        let offset = 4 * (y * side + x);
                        let mut sum = 0;
                        for row in 0..4 {
                            let i = offset + row * side;
                            sum += samples[i..i + 4].iter().map(|p| p & 255).sum::<u32>();
                        }
                        *pixel = (*pixel).max(sum);
                    }
                }
            }
            let _ = SelectObject(dc, previous);
            let _ = DeleteObject(font.into());
            if success {
                Ok(())
            } else {
                Err(Error::new(E_FAIL, "Cannot draw badge digits"))
            }
        }
    }
}

fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (pax, pay) = (px - ax, py - ay);
    let (bax, bay) = (bx - ax, by - ay);
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h)
}

fn caret_distance(x: f32, y: f32) -> f32 {
    let ax = x.abs();
    let top = HALF_PILL - 1.0;
    let tip = HALF_PILL + CARET_HEIGHT;
    let dist = seg_dist(ax, y, CARET_HALF_W, top, 0.0, tip).min(seg_dist(
        ax,
        y,
        0.0,
        top,
        CARET_HALF_W,
        top,
    ));
    let inside = y >= top && (tip - top) * ax + CARET_HALF_W * (y - tip) <= 0.0;
    if inside { -dist } else { dist }
}

fn pill_distance(x: f32, y: f32) -> f32 {
    let radius = 7.0;
    let qx = x.abs() - HALF_PILL + radius;
    let qy = y.abs() - HALF_PILL + radius;
    let body = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
    body.min(caret_distance(x, y))
}

fn paint_pills(pixels: &mut [u32], width: usize, centers: &[i32], cy: i32, scale: f32, dark: bool) {
    let (fill, border, text, shadow) = if dark {
        (45.0, 76.0, 255.0, 0.38)
    } else {
        (244.0, 200.0, 20.0, 0.16)
    };
    // Narrow the keycaps only when needed to leave a gap between close buttons.
    let spacing = centers
        .windows(2)
        .map(|pair| pair[0].abs_diff(pair[1]))
        .min();
    let pill_width = spacing.map_or(PILL_SIZE, |px| {
        (px as f32 / scale - 2.0).clamp(1.0, PILL_SIZE)
    });
    let x_scale = PILL_SIZE / pill_width / scale;
    for (row, line) in pixels.chunks_exact_mut(width).enumerate() {
        let y = (row as f32 + 0.5 - cy as f32) / scale;
        for (col, pixel) in line.iter_mut().enumerate() {
            let x = centers
                .iter()
                .map(|&cx| (col as f32 + 0.5 - cx as f32).abs())
                .fold(f32::INFINITY, f32::min)
                * x_scale;
            let d = pill_distance(x, y);
            let outer = (0.5 - d * scale).clamp(0.0, 1.0);
            let inner = (0.5 - (d + 1.0) * scale).clamp(0.0, 1.0);
            let falloff = (1.0 - pill_distance(x, y - 2.0) / 8.0).clamp(0.0, 1.0);
            let alpha = outer + (1.0 - outer) * shadow * falloff.powi(3);
            let glyph = *pixel as f32 / (16.0 * 255.0);
            let surface = fill + (text - fill) * glyph;
            // All colors are neutral. Composite over black shadow in premultiplied BGRA.
            let gray = (surface * inner + border * (outer - inner)).round() as u32;
            *pixel = (((alpha * 255.0).round() as u32) << 24) | (gray * 0x010101);
        }
    }
}
