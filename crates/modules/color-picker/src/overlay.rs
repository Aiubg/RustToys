use rusttoys_core::{ColorFormat, RgbColor};
use rusttoys_winapi::screen::{capture_screen_region_bgra, get_cursor_pos, sample_center_color};
use rusttoys_winapi::theme::is_system_dark_mode;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    DIB_RGB_COLORS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    FF_SWISS, FONT_CHARSET, FW_NORMAL, GetDC, OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, HHOOK, KBDLLHOOKSTRUCT, KillTimer, MSG, MSLLHOOKSTRUCT, PostThreadMessageW,
    RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_SHOWNOACTIVATE, SetTimer, SetWindowsHookExW, ShowWindow, TranslateMessage, ULW_ALPHA,
    UnhookWindowsHookEx, UpdateLayeredWindow, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

const OVERLAY_CLASS: &str = "RustToysColorPickerOverlay";
const TIMER_ID: usize = 1;

// Logical Screenshot-8 pill dimensions (scaled by window DPI at render time)
const SHADOW_PAD_LOGICAL: f32 = 14.0;
const PILL_W_LOGICAL: f32 = 148.0;
const PILL_H_LOGICAL: f32 = 56.0;
const MAG_EXTRA_H_LOGICAL: f32 = 104.0;

#[derive(Debug, Clone, Copy)]
pub enum PickOutcome {
    Picked {
        color: RgbColor,
        open_editor: bool,
        cursor_pos: (i32, i32),
    },
    Cancelled,
}

static PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static PICKER_THREAD_ID: AtomicU32 = AtomicU32::new(0);
// 0 = Screenshot 8 compact pill; 1..=3 = optional scroll-wheel zoomed pixel grid
static ZOOM_LEVEL: AtomicI32 = AtomicI32::new(0);
static OUTCOME_CODE: AtomicI32 = AtomicI32::new(0);
static PICK_X: AtomicI32 = AtomicI32::new(0);
static PICK_Y: AtomicI32 = AtomicI32::new(0);

const ZOOM_GRIDS: [i32; 4] = [1, 13, 9, 7];

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && PICKER_ACTIVE.load(Ordering::Relaxed) {
        let msg = wparam.0 as u32;
        match msg {
            WM_LBUTTONDOWN => {
                let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
                PICK_X.store(info.pt.x, Ordering::SeqCst);
                PICK_Y.store(info.pt.y, Ordering::SeqCst);
                OUTCOME_CODE.store(1, Ordering::SeqCst);
                stop_picker_loop();
                return LRESULT(1);
            }
            WM_MBUTTONDOWN => {
                let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
                PICK_X.store(info.pt.x, Ordering::SeqCst);
                PICK_Y.store(info.pt.y, Ordering::SeqCst);
                OUTCOME_CODE.store(2, Ordering::SeqCst);
                stop_picker_loop();
                return LRESULT(1);
            }
            WM_RBUTTONDOWN => {
                OUTCOME_CODE.store(0, Ordering::SeqCst);
                stop_picker_loop();
                return LRESULT(1);
            }
            WM_MOUSEWHEEL => {
                let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
                let delta = ((info.mouseData >> 16) as u16) as i16;
                let cur = ZOOM_LEVEL.load(Ordering::Relaxed);
                let next = if delta > 0 {
                    (cur + 1).min(3)
                } else {
                    (cur - 1).max(0)
                };
                ZOOM_LEVEL.store(next, Ordering::Relaxed);
                return LRESULT(1);
            }
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && PICKER_ACTIVE.load(Ordering::Relaxed) {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            if info.vkCode == 0x1B {
                OUTCOME_CODE.store(0, Ordering::SeqCst);
                stop_picker_loop();
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn stop_picker_loop() {
    PICKER_ACTIVE.store(false, Ordering::SeqCst);
    let tid = PICKER_THREAD_ID.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn start_pick_session<F>(preview_format: ColorFormat, default_open_editor: bool, on_finish: F)
where
    F: FnOnce(PickOutcome) + Send + 'static,
{
    if PICKER_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    OUTCOME_CODE.store(0, Ordering::SeqCst);
    ZOOM_LEVEL.store(0, Ordering::SeqCst);

    std::thread::Builder::new()
        .name("rusttoys-color-picker".into())
        .spawn(move || {
            let outcome = unsafe { run_picker_loop(preview_format, default_open_editor) };
            PICKER_ACTIVE.store(false, Ordering::SeqCst);
            PICKER_THREAD_ID.store(0, Ordering::SeqCst);
            on_finish(outcome);
        })
        .ok();
}

unsafe fn run_picker_loop(preview_format: ColorFormat, default_open_editor: bool) -> PickOutcome {
    unsafe {
        let tid = GetCurrentThreadId();
        PICKER_THREAD_ID.store(tid, Ordering::SeqCst);
        let dark = is_system_dark_mode();

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_w = to_wide(OVERLAY_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            220,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return PickOutcome::Cancelled;
        };

        let mouse_hook: HHOOK =
            SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0).unwrap_or_default();
        let kbd_hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0)
            .unwrap_or_default();

        SetTimer(Some(hwnd), TIMER_ID, 15, None);

        let mut last_color = render_frame(hwnd, preview_format, dark);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_TIMER {
                last_color = render_frame(hwnd, preview_format, dark);
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let _ = KillTimer(Some(hwnd), TIMER_ID);
        if !mouse_hook.is_invalid() {
            let _ = UnhookWindowsHookEx(mouse_hook);
        }
        if !kbd_hook.is_invalid() {
            let _ = UnhookWindowsHookEx(kbd_hook);
        }
        let _ = DestroyWindow(hwnd);

        let pos = (PICK_X.load(Ordering::SeqCst), PICK_Y.load(Ordering::SeqCst));
        match OUTCOME_CODE.load(Ordering::SeqCst) {
            1 => PickOutcome::Picked {
                color: last_color,
                open_editor: default_open_editor,
                cursor_pos: pos,
            },
            2 => PickOutcome::Picked {
                color: last_color,
                open_editor: false,
                cursor_pos: pos,
            },
            _ => PickOutcome::Cancelled,
        }
    }
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn premul(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let af = a as u32;
    let pr = (r as u32 * af + 127) / 255;
    let pg = (g as u32 * af + 127) / 255;
    let pb = (b as u32 * af + 127) / 255;
    (af << 24) | (pr << 16) | (pg << 8) | pb
}

#[inline]
fn premul_f32(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let ac = a.clamp(0.0, 1.0);
    let au = (ac * 255.0).round() as u32;
    let pr = (r.clamp(0.0, 255.0) * ac).round() as u32;
    let pg = (g.clamp(0.0, 255.0) * ac).round() as u32;
    let pb = (b.clamp(0.0, 255.0) * ac).round() as u32;
    (au << 24) | (pr << 16) | (pg << 8) | pb
}

unsafe fn render_frame(hwnd: HWND, preview_format: ColorFormat, dark: bool) -> RgbColor {
    let (cx, cy) = get_cursor_pos();
    let zoom = ZOOM_LEVEL.load(Ordering::Relaxed).clamp(0, 3) as usize;
    let grid = ZOOM_GRIDS[zoom];
    let samples = capture_screen_region_bgra(cx, cy, grid, grid);
    let center_color = sample_center_color(&samples, grid, grid);

    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
    let scale = dpi / 96.0;
    let shadow_pad = (SHADOW_PAD_LOGICAL * scale).round() as i32;
    let pill_h = (PILL_H_LOGICAL * scale).round() as i32;
    let mag_extra_h = (MAG_EXTRA_H_LOGICAL * scale).round() as i32;

    let label = preview_format.format(center_color);
    let extra_w_logical = if label.len() > 7 {
        ((label.len() - 7) as f32 * 8.5).min(96.0)
    } else {
        0.0
    };
    let card_w = ((PILL_W_LOGICAL + extra_w_logical) * scale).round() as i32;
    let card_h = if zoom > 0 {
        pill_h + mag_extra_h
    } else {
        pill_h
    };
    let total_w = card_w + shadow_pad * 2;
    let total_h = card_h + shadow_pad * 2;

    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };

    let offset = (16.0 * scale).round() as i32;
    let mut dst_x = cx + offset;
    let mut dst_y = cy + offset;
    if dst_x + total_w > vx + vw - 6 {
        dst_x = cx - total_w - (10.0 * scale).round() as i32;
    }
    if dst_y + total_h > vy + vh - 6 {
        dst_y = cy - total_h - (10.0 * scale).round() as i32;
    }

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return center_color;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return center_color;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: total_w,
                biHeight: -total_h,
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
                let pixels =
                    std::slice::from_raw_parts_mut(bits as *mut u32, (total_w * total_h) as usize);
                draw_pill_surface(
                    pixels,
                    total_w,
                    total_h,
                    card_w,
                    card_h,
                    pill_h,
                    mag_extra_h,
                    shadow_pad,
                    scale,
                    center_color,
                    dark,
                    if zoom > 0 {
                        Some((&samples, grid))
                    } else {
                        None
                    },
                );

                // Clean grayscale anti-aliased Segoe UI text (no ClearType RGB fringing on layered alpha DIB)
                let font_name = to_wide("Segoe UI");
                let font_px = -(18.5 * scale).round() as i32;
                let font = CreateFontW(
                    font_px,
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    FONT_CHARSET(0),
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    FF_SWISS.0 as u32,
                    PCWSTR(font_name.as_ptr()),
                );
                let old_font = SelectObject(mem_dc, font.into());
                SetBkMode(mem_dc, TRANSPARENT);
                SetTextColor(
                    mem_dc,
                    if dark {
                        COLORREF(0x00F3F3F3)
                    } else {
                        COLORREF(0x001E1E1E)
                    },
                );

                let text_top = shadow_pad + if zoom > 0 { mag_extra_h } else { 0 };
                let text_left = shadow_pad + (56.0 * scale).round() as i32;
                let text_right = shadow_pad + card_w - (10.0 * scale).round() as i32;
                let mut label_w = to_wide(&label);
                let mut text_rect = RECT {
                    left: text_left,
                    top: text_top,
                    right: text_right,
                    bottom: text_top + pill_h,
                };
                DrawTextW(
                    mem_dc,
                    &mut label_w[..label.encode_utf16().count()],
                    &mut text_rect,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                SelectObject(mem_dc, old_font);
                let _ = DeleteObject(font.into());

                // Restore full opaque alpha inside the inner pill area where GDI cleared alpha
                restore_pill_text_alpha(
                    pixels,
                    total_w,
                    text_left - 2,
                    text_right,
                    text_top,
                    pill_h,
                    scale,
                );
            }

            let pt_dst = POINT { x: dst_x, y: dst_y };
            let sz = SIZE {
                cx: total_w,
                cy: total_h,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen_dc),
                Some(&pt_dst),
                Some(&sz),
                Some(mem_dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            SelectObject(mem_dc, old);
            let _ = DeleteObject(hbmp.into());
        }

        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    center_color
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_surface(
    pixels: &mut [u32],
    total_w: i32,
    total_h: i32,
    card_w: i32,
    card_h: i32,
    pill_h: i32,
    mag_extra_h: i32,
    shadow_pad: i32,
    scale: f32,
    color: RgbColor,
    dark: bool,
    zoom_samples: Option<(&[u8], i32)>,
) {
    let (bg_r, bg_g, bg_b) = if dark {
        (44.0_f32, 44.0_f32, 44.0_f32)
    } else {
        (252.0_f32, 252.0_f32, 252.0_f32)
    };
    let (bd_r, bd_g, bd_b) = if dark {
        (76.0_f32, 76.0_f32, 76.0_f32)
    } else {
        (204.0_f32, 204.0_f32, 204.0_f32)
    };

    let card_cx = shadow_pad as f32 + card_w as f32 * 0.5;
    let card_cy = shadow_pad as f32 + card_h as f32 * 0.5;
    let bx = card_w as f32 * 0.5;
    let by = card_h as f32 * 0.5;
    let radius = 10.0 * scale;
    let border_w = (1.0 * scale).max(1.0);
    let shadow_spread = 10.5 * scale;
    let shadow_dy = 2.0 * scale;
    let shadow_peak = if dark { 0.24_f32 } else { 0.14_f32 };

    // 1. Single seamless Porter-Duff composited pill + 1px border OVER soft drop shadow (zero gap / zero double edge)
    for y in 0..total_h {
        let row = (y * total_w) as usize;
        for x in 0..total_w {
            let px = x as f32 + 0.5 - card_cx;
            let py = y as f32 + 0.5 - card_cy;
            let d = sd_rounded_box(px, py, bx, by, radius);

            // Fast path inside solid card body
            if d <= -(border_w + 0.6) {
                pixels[row + x as usize] = premul(bg_r as u8, bg_g as u8, bg_b as u8, 255);
                continue;
            }

            // Smooth downward shadow alpha (vanishes completely before reaching window edges)
            let ds = sd_rounded_box(px, py - shadow_dy, bx, by, radius);
            let sha_a = if ds <= 0.0 {
                shadow_peak
            } else if ds < shadow_spread {
                let t = 1.0 - ds / shadow_spread;
                t * t * t * shadow_peak
            } else {
                0.0
            };

            // Anti-aliased card outer coverage [0..1]
            let card_a = (0.5 - d).clamp(0.0, 1.0);
            if card_a <= 0.0 {
                pixels[row + x as usize] = premul_f32(0.0, 0.0, 0.0, sha_a);
            } else {
                // Smooth inner transition between card fill and 1px border
                let border_t = (d + border_w + 0.5).clamp(0.0, 1.0);
                let cr = bg_r * (1.0 - border_t) + bd_r * border_t;
                let cg = bg_g * (1.0 - border_t) + bd_g * border_t;
                let cb = bg_b * (1.0 - border_t) + bd_b * border_t;

                // Porter-Duff source-over: card (cr,cg,cb,card_a) over black shadow (0,0,0,sha_a)
                let out_a = card_a + sha_a * (1.0 - card_a);
                let out_r = (cr * card_a).round().clamp(0.0, 255.0) as u32;
                let out_g = (cg * card_a).round().clamp(0.0, 255.0) as u32;
                let out_b = (cb * card_a).round().clamp(0.0, 255.0) as u32;
                let out_au = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
                pixels[row + x as usize] = (out_au << 24) | (out_r << 16) | (out_g << 8) | out_b;
            }
        }
    }

    // 2. Optional scroll-wheel pixel magnifier strip at top
    let swatch_base_y = if let Some((samples, grid)) = zoom_samples {
        let inset = (10.0 * scale).round() as i32;
        let mag_x0 = shadow_pad + inset;
        let mag_y0 = shadow_pad + inset;
        let mag_w = card_w - inset * 2;
        let mag_h = mag_extra_h - (14.0 * scale).round() as i32;
        let cell_w = mag_w as f32 / grid as f32;
        let cell_h = mag_h as f32 / grid as f32;
        let center_cell = grid / 2;

        for my in 0..mag_h {
            let gy = ((my as f32 / cell_h).floor() as i32).clamp(0, grid - 1);
            let py = mag_y0 + my;
            let row = (py * total_w) as usize;
            for mx in 0..mag_w {
                let gx = ((mx as f32 / cell_w).floor() as i32).clamp(0, grid - 1);
                let idx = ((gy * grid + gx) * 4) as usize;
                let (r, g, b) = if idx + 2 < samples.len() {
                    (samples[idx + 2], samples[idx + 1], samples[idx])
                } else {
                    (40, 40, 40)
                };
                let is_center_border = gx == center_cell
                    && gy == center_cell
                    && ((mx as f32 % cell_w) < 1.5
                        || (my as f32 % cell_h) < 1.5
                        || ((mx + 1) as f32 % cell_w) < 1.5
                        || ((my + 1) as f32 % cell_h) < 1.5);
                let col = if is_center_border {
                    premul(255, 255, 255, 255)
                } else {
                    premul(r, g, b, 255)
                };
                pixels[row + (mag_x0 + mx) as usize] = col;
            }
        }
        shadow_pad + mag_extra_h
    } else {
        shadow_pad
    };

    // 3. Left rounded color swatch matching Screenshot 8 (34x34 logical, anti-aliased 6px radius, crisp 1px border)
    let sw_size = (34.0 * scale).round() as i32;
    let sw_x0 = shadow_pad + (11.0 * scale).round() as i32;
    let sw_y0 = swatch_base_y + (pill_h - sw_size) / 2;
    let sw_cx = sw_x0 as f32 + sw_size as f32 * 0.5;
    let sw_cy = sw_y0 as f32 + sw_size as f32 * 0.5;
    let sw_half = sw_size as f32 * 0.5;
    let sw_rad = 6.0 * scale;

    for y in (sw_y0 - 1)..=(sw_y0 + sw_size) {
        let row = (y * total_w) as usize;
        for x in (sw_x0 - 1)..=(sw_x0 + sw_size) {
            let px = x as f32 + 0.5 - sw_cx;
            let py = y as f32 + 0.5 - sw_cy;
            let d = sd_rounded_box(px, py, sw_half, sw_half, sw_rad);
            let outer_cov = (0.5 - d).clamp(0.0, 1.0);
            if outer_cov <= 0.0 {
                continue;
            }
            let bd_mix = (d + border_w + 0.5).clamp(0.0, 1.0);
            let sr = color.r as f32 * (1.0 - bd_mix) + bd_r * bd_mix;
            let sg = color.g as f32 * (1.0 - bd_mix) + bd_g * bd_mix;
            let sb = color.b as f32 * (1.0 - bd_mix) + bd_b * bd_mix;

            let fr = (bg_r * (1.0 - outer_cov) + sr * outer_cov).round() as u8;
            let fg = (bg_g * (1.0 - outer_cov) + sg * outer_cov).round() as u8;
            let fb = (bg_b * (1.0 - outer_cov) + sb * outer_cov).round() as u8;
            pixels[row + x as usize] = premul(fr, fg, fb, 255);
        }
    }
}

fn restore_pill_text_alpha(
    pixels: &mut [u32],
    total_w: i32,
    x0: i32,
    x1: i32,
    text_top: i32,
    pill_h: i32,
    scale: f32,
) {
    let pad_y = (5.0 * scale).round() as i32;
    let lx0 = x0.max(0);
    let lx1 = x1.min(total_w - 1);
    let ly0 = (text_top + pad_y).max(0);
    let ly1 = (text_top + pill_h - pad_y).max(ly0);
    for y in ly0..ly1 {
        let row = (y * total_w) as usize;
        for x in lx0..lx1 {
            pixels[row + x as usize] |= 0xFF000000;
        }
    }
}
