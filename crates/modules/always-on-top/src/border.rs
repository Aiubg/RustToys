use parking_lot::Mutex;
use rusttoys_core::RgbColor;
use rusttoys_winapi::window::{
    get_window_visible_rect, is_window_minimized, is_window_valid, is_window_visible,
    set_window_topmost,
};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GetMessageW, HWND_TOPMOST, MSG, OBJID_WINDOW, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WINEVENT_OUTOFCONTEXT, WM_APP, WM_QUIT, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

const WM_BORDER_CMD: u32 = WM_APP + 201;
const BORDER_CLASS_NAME: &str = "RustToysBorderOverlay";

#[derive(Debug, Clone, Copy)]
pub struct BorderStyle {
    pub show_border: bool,
    pub color: RgbColor,
    pub opacity: u8,
    pub thickness: u32,
    pub round_corners: bool,
}

#[derive(Debug, Clone)]
enum BorderCmd {
    Pin(isize),
    Unpin(isize),
    UnpinAll,
    UpdateStyle(BorderStyle),
}

struct BorderState {
    /// target HWND (as isize) -> overlay HWND (as isize, 0 if border hidden)
    pinned: HashMap<isize, isize>,
    style: BorderStyle,
}

static GLOBAL_STATE: OnceLock<Arc<Mutex<BorderState>>> = OnceLock::new();
static GLOBAL_THREAD_ID: OnceLock<u32> = OnceLock::new();

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

unsafe extern "system" fn border_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn win_event_callback(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.0.is_null() {
        return;
    }
    let Some(state_arc) = GLOBAL_STATE.get() else {
        return;
    };
    let target_key = hwnd.0 as isize;

    let (overlay_raw, style) = {
        let guard = state_arc.lock();
        match guard.pinned.get(&target_key) {
            Some(&ov) => (ov, guard.style),
            None => return,
        }
    };

    match event {
        EVENT_OBJECT_LOCATIONCHANGE | EVENT_SYSTEM_MINIMIZEEND => {
            if overlay_raw != 0 {
                let overlay = HWND(overlay_raw as *mut core::ffi::c_void);
                if is_window_valid(hwnd) && is_window_visible(hwnd) && !is_window_minimized(hwnd) {
                    if let Some(rect) = get_window_visible_rect(hwnd) {
                        unsafe {
                            update_border_visual(overlay, hwnd, rect, style);
                        }
                    }
                } else {
                    unsafe {
                        let _ = ShowWindow(overlay, SW_HIDE);
                    }
                }
            }
        }
        EVENT_SYSTEM_MINIMIZESTART | EVENT_OBJECT_HIDE => {
            if overlay_raw != 0 {
                unsafe {
                    let _ = ShowWindow(HWND(overlay_raw as *mut core::ffi::c_void), SW_HIDE);
                }
            }
        }
        EVENT_OBJECT_DESTROY => {
            let mut guard = state_arc.lock();
            if let Some(ov) = guard.pinned.remove(&target_key)
                && ov != 0
            {
                unsafe {
                    let _ = DestroyWindow(HWND(ov as *mut core::ffi::c_void));
                }
            }
        }
        _ => {}
    }
}

unsafe fn create_border_window() -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class_w = to_wide(BORDER_CLASS_NAME);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;
        Some(hwnd)
    }
}

/// Renders an anti-aliased rounded rectangular border directly into a 32-bit premultiplied BGRA DIB
/// and commits it via `UpdateLayeredWindow` (zero GPU context, < 1ms per update).
unsafe fn update_border_visual(overlay: HWND, target: HWND, target_rect: RECT, style: BorderStyle) {
    let thickness = style.thickness.clamp(1, 20) as i32;
    // Overlap the one-pixel DWM outline. Maximized windows have no room outside.
    let maximized = unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(target).as_bool() };
    let pad = if maximized { 0 } else { thickness - 1 };
    let left = target_rect.left - pad;
    let top = target_rect.top - pad;
    let width = (target_rect.right - target_rect.left) + pad * 2;
    let height = (target_rect.bottom - target_rect.top) + pad * 2;
    if width <= 2 || height <= 2 || width > 16000 || height > 16000 {
        return;
    }

    let frame_radius = if style.round_corners && !maximized {
        rusttoys_winapi::window::window_corner_radius(target)
    } else {
        0.0
    };
    let radius = if frame_radius > 0.0 {
        (frame_radius + pad as f32).min(width.min(height) as f32 / 2.0)
    } else {
        0.0
    };
    let t = thickness as f32;
    let w_f = width as f32;
    let h_f = height as f32;

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem_dc, hbmp.into());
            if !bits.is_null() {
                let buf = std::slice::from_raw_parts_mut(
                    bits as *mut u32,
                    (width as usize) * (height as usize),
                );
                render_rounded_border_pixels(
                    buf,
                    width,
                    height,
                    t,
                    radius,
                    style.color,
                    style.opacity.clamp(10, 100),
                );
            }

            let pt_dst = POINT { x: left, y: top };
            let sz = SIZE {
                cx: width,
                cy: height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = UpdateLayeredWindow(
                overlay,
                Some(screen_dc),
                Some(&pt_dst),
                Some(&sz),
                Some(mem_dc),
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                overlay,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );

            SelectObject(mem_dc, old);
            let _ = DeleteObject(hbmp.into());
        }

        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
    let _ = (w_f, h_f);
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

fn render_rounded_border_pixels(
    buf: &mut [u32],
    width: i32,
    height: i32,
    thickness: f32,
    radius: f32,
    color: RgbColor,
    opacity_pct: u8,
) {
    let w = width as usize;
    let h = height as usize;
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    let outer_bx = cx;
    let outer_by = cy;
    let inner_bx = (outer_bx - thickness).max(0.0);
    let inner_by = (outer_by - thickness).max(0.0);
    // Concentric arcs keep the stroke equally thick along the diagonal.
    let inner_r = (radius - thickness).max(0.0);
    let max_alpha = 255.0 * (opacity_pct as f32 / 100.0);

    // Fast path: only iterate pixels within the border band (skip interior empty space!)
    let band = (thickness + radius + 2.0).ceil() as usize;

    for y in 0..h {
        let in_y_band = y < band || y >= h.saturating_sub(band);
        let py = (y as f32 + 0.5) - cy;
        let row_offset = y * w;

        if in_y_band {
            for x in 0..w {
                let px = (x as f32 + 0.5) - cx;
                let d_out = sd_rounded_box(px, py, outer_bx, outer_by, radius);
                let d_in = sd_rounded_box(px, py, inner_bx, inner_by, inner_r);
                let cov_out = (0.5 - d_out).clamp(0.0, 1.0);
                let cov_in = (0.5 + d_in).clamp(0.0, 1.0);
                let alpha = (cov_out * cov_in * max_alpha).round() as u32;
                if alpha > 0 {
                    buf[row_offset + x] = premul_bgra(color, alpha);
                }
            }
        } else {
            let right_start = w.saturating_sub(band);
            for x in 0..band.min(w) {
                let px = (x as f32 + 0.5) - cx;
                let d_out = sd_rounded_box(px, py, outer_bx, outer_by, radius);
                let d_in = sd_rounded_box(px, py, inner_bx, inner_by, inner_r);
                let alpha =
                    ((0.5 - d_out).clamp(0.0, 1.0) * (0.5 + d_in).clamp(0.0, 1.0) * max_alpha)
                        .round() as u32;
                if alpha > 0 {
                    buf[row_offset + x] = premul_bgra(color, alpha);
                }
            }
            for x in right_start..w {
                let px = (x as f32 + 0.5) - cx;
                let d_out = sd_rounded_box(px, py, outer_bx, outer_by, radius);
                let d_in = sd_rounded_box(px, py, inner_bx, inner_by, inner_r);
                let alpha =
                    ((0.5 - d_out).clamp(0.0, 1.0) * (0.5 + d_in).clamp(0.0, 1.0) * max_alpha)
                        .round() as u32;
                if alpha > 0 {
                    buf[row_offset + x] = premul_bgra(color, alpha);
                }
            }
        }
    }
}

#[inline]
fn premul_bgra(c: RgbColor, a: u32) -> u32 {
    let r = (c.r as u32 * a + 127) / 255;
    let g = (c.g as u32 * a + 127) / 255;
    let b = (c.b as u32 * a + 127) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

pub struct BorderManager {
    cmd_tx: crossbeam_channel::Sender<BorderCmd>,
    state: Arc<Mutex<BorderState>>,
}

impl BorderManager {
    pub fn start(initial_style: BorderStyle) -> Self {
        let state = Arc::new(Mutex::new(BorderState {
            pinned: HashMap::new(),
            style: initial_style,
        }));
        let _ = GLOBAL_STATE.set(Arc::clone(&state));

        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<BorderCmd>();
        let (tid_tx, tid_rx) = crossbeam_channel::bounded::<u32>(1);
        let state_thread = Arc::clone(&state);

        std::thread::Builder::new()
            .name("rusttoys-aot-border".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let class_w = to_wide(BORDER_CLASS_NAME);
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(border_wnd_proc),
                    hInstance: hinst.into(),
                    lpszClassName: PCWSTR(class_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);

                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                let _ = tid_tx.send(tid);

                // Hook location changes, minimize/restore, hide & destroy events
                let hook_loc = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(win_event_callback),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                let hook_min = SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZEEND,
                    None,
                    Some(win_event_callback),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                let hook_life = SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_HIDE,
                    None,
                    Some(win_event_callback),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );

                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_BORDER_CMD {
                        while let Ok(cmd) = cmd_rx.try_recv() {
                            handle_cmd(cmd, &state_thread);
                        }
                    } else {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Cleanup all overlays & unpin
                handle_cmd(BorderCmd::UnpinAll, &state_thread);
                if !hook_loc.is_invalid() {
                    let _ = UnhookWinEvent(hook_loc);
                }
                if !hook_min.is_invalid() {
                    let _ = UnhookWinEvent(hook_min);
                }
                if !hook_life.is_invalid() {
                    let _ = UnhookWinEvent(hook_life);
                }
            })
            .expect("failed to start border thread");

        let tid = tid_rx.recv().unwrap_or(0);
        let _ = GLOBAL_THREAD_ID.set(tid);

        Self { cmd_tx, state }
    }

    fn post_cmd(&self, cmd: BorderCmd) {
        let _ = self.cmd_tx.send(cmd);
        if let Some(&tid) = GLOBAL_THREAD_ID.get()
            && tid != 0
        {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_BORDER_CMD, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn is_pinned(&self, hwnd: HWND) -> bool {
        self.state.lock().pinned.contains_key(&(hwnd.0 as isize))
    }

    pub fn pin(&self, hwnd: HWND) {
        self.post_cmd(BorderCmd::Pin(hwnd.0 as isize));
    }

    pub fn unpin(&self, hwnd: HWND) {
        self.post_cmd(BorderCmd::Unpin(hwnd.0 as isize));
    }

    pub fn unpin_all(&self) {
        self.post_cmd(BorderCmd::UnpinAll);
    }

    pub fn update_style(&self, style: BorderStyle) {
        self.post_cmd(BorderCmd::UpdateStyle(style));
    }

    pub fn shutdown(&self) {
        if let Some(&tid) = GLOBAL_THREAD_ID.get()
            && tid != 0
        {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn handle_cmd(cmd: BorderCmd, state_arc: &Arc<Mutex<BorderState>>) {
    match cmd {
        BorderCmd::Pin(target_raw) => {
            let target = HWND(target_raw as *mut core::ffi::c_void);
            if !is_window_valid(target) {
                return;
            }
            set_window_topmost(target, true);
            let style = state_arc.lock().style;
            let overlay_raw = if style.show_border {
                if let Some(ov) = unsafe { create_border_window() } {
                    if let Some(rect) = get_window_visible_rect(target) {
                        unsafe {
                            update_border_visual(ov, target, rect, style);
                        }
                    }
                    ov.0 as isize
                } else {
                    0
                }
            } else {
                0
            };
            let prev = state_arc.lock().pinned.insert(target_raw, overlay_raw);
            if let Some(old_ov) = prev
                && old_ov != 0
            {
                unsafe {
                    let _ = DestroyWindow(HWND(old_ov as *mut core::ffi::c_void));
                }
            }
        }
        BorderCmd::Unpin(target_raw) => {
            let target = HWND(target_raw as *mut core::ffi::c_void);
            if is_window_valid(target) {
                set_window_topmost(target, false);
            }
            if let Some(ov) = state_arc.lock().pinned.remove(&target_raw)
                && ov != 0
            {
                unsafe {
                    let _ = DestroyWindow(HWND(ov as *mut core::ffi::c_void));
                }
            }
        }
        BorderCmd::UnpinAll => {
            let entries: Vec<(isize, isize)> = {
                let mut guard = state_arc.lock();
                guard.pinned.drain().collect()
            };
            for (target_raw, ov) in entries {
                let target = HWND(target_raw as *mut core::ffi::c_void);
                if is_window_valid(target) {
                    set_window_topmost(target, false);
                }
                if ov != 0 {
                    unsafe {
                        let _ = DestroyWindow(HWND(ov as *mut core::ffi::c_void));
                    }
                }
            }
        }
        BorderCmd::UpdateStyle(new_style) => {
            let mut guard = state_arc.lock();
            guard.style = new_style;
            let keys: Vec<isize> = guard.pinned.keys().copied().collect();
            for target_raw in keys {
                let target = HWND(target_raw as *mut core::ffi::c_void);
                if !is_window_valid(target) {
                    if let Some(ov) = guard.pinned.remove(&target_raw)
                        && ov != 0
                    {
                        unsafe {
                            let _ = DestroyWindow(HWND(ov as *mut core::ffi::c_void));
                        }
                    }
                    continue;
                }
                let current_ov = *guard.pinned.get(&target_raw).unwrap_or(&0);
                if new_style.show_border {
                    let ov = if current_ov != 0 {
                        HWND(current_ov as *mut core::ffi::c_void)
                    } else if let Some(created) = unsafe { create_border_window() } {
                        guard.pinned.insert(target_raw, created.0 as isize);
                        created
                    } else {
                        continue;
                    };
                    if is_window_visible(target)
                        && !is_window_minimized(target)
                        && let Some(rect) = get_window_visible_rect(target)
                    {
                        unsafe {
                            update_border_visual(ov, target, rect, new_style);
                        }
                    }
                } else if current_ov != 0 {
                    unsafe {
                        let _ = DestroyWindow(HWND(current_ov as *mut core::ffi::c_void));
                    }
                    guard.pinned.insert(target_raw, 0);
                }
            }
        }
    }
}

#[cfg(test)]
mod border_tests {
    use super::*;

    #[test]
    fn stroke_follows_the_same_corner_at_multiple_thicknesses() {
        for t in [1, 3, 8, 16] {
            let pad = t - 1;
            let size = 80 + 2 * pad;
            let mut pixels = vec![0; size * size];
            render_rounded_border_pixels(
                &mut pixels,
                size as i32,
                size as i32,
                t as f32,
                (10 + pad) as f32,
                RgbColor::new(50, 80, 120),
                100,
            );
            let alpha = |x: usize, y: usize| pixels[y * size + x] >> 24;
            assert_eq!(alpha(0, 0), 0);
            assert_eq!(alpha(size / 2, pad), 255);
            assert_eq!(alpha(size / 2, pad + 1), 0);
            assert!(alpha(pad + 3, pad + 3) > 100);
            assert_eq!(alpha(pad + 5, pad + 5), 0);
        }
    }
}
