use rusttoys_core::RgbColor;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub fn get_cursor_pos() -> (i32, i32) {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

/// Captures a `width x height` BGRA pixel region from the virtual screen centered at `(cx, cy)`.
/// Returns top-down BGRA bytes (`width * height * 4`).
pub fn capture_screen_region_bgra(cx: i32, cy: i32, width: i32, height: i32) -> Vec<u8> {
    let w = width.max(1);
    let h = height.max(1);
    let mut out = vec![0; w as usize * h as usize * 4];

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return out;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return out;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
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
            let src_x = cx - w / 2;
            let src_y = cy - h / 2;
            if !bits.is_null()
                && BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), src_x, src_y, SRCCOPY).is_ok()
                && windows::Win32::Graphics::Gdi::GdiFlush().as_bool()
            {
                std::ptr::copy_nonoverlapping(bits as *const u8, out.as_mut_ptr(), out.len());
            }
            SelectObject(mem_dc, old);
            let _ = DeleteObject(hbmp.into());
        }

        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    out
}

pub fn sample_center_color(bgra: &[u8], width: i32, height: i32) -> RgbColor {
    let cx = (width / 2).clamp(0, width - 1) as usize;
    let cy = (height / 2).clamp(0, height - 1) as usize;
    let idx = (cy * width as usize + cx) * 4;
    if idx + 2 < bgra.len() {
        RgbColor::new(bgra[idx + 2], bgra[idx + 1], bgra[idx])
    } else {
        RgbColor::new(0, 0, 0)
    }
}

/// Physical coordinates and DPI are kept separate from Slint's logical dimensions.
#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub raw_dpi: f32,
}

impl Display {
    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x
            && x < self.x + self.width as i32
            && y >= self.y
            && y < self.y + self.height as i32
    }

    pub fn capture_rgba(&self) -> Vec<u8> {
        let (w, h) = (self.width as i32, self.height as i32);
        let mut data = capture_screen_region_bgra(self.x + w / 2, self.y + h / 2, w, h);
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        data
    }
}

pub fn displays() -> Vec<Display> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI, MDT_RAW_DPI};
    use windows::core::BOOL;
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        let rect = unsafe { *r };
        let (mut dpi, mut dy) = (96, 96);
        let mut raw = 0;
        unsafe {
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
            let _ = GetDpiForMonitor(m, MDT_RAW_DPI, &mut raw, &mut dy);
        }
        // EnumDisplayMonitors calls synchronously with the vector below.
        let list = unsafe { &mut *(data.0 as *mut Vec<Display>) };
        if rect.right > rect.left && rect.bottom > rect.top {
            list.push(Display {
                x: rect.left,
                y: rect.top,
                width: (rect.right - rect.left) as u32,
                height: (rect.bottom - rect.top) as u32,
                scale: dpi.max(96) as f32 / 96.0,
                raw_dpi: if raw > 0 { raw } else { dpi.max(96) } as f32,
            });
        }
        BOOL(1)
    }
    let mut result = Vec::<Display>::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM((&raw mut result) as isize));
    }
    result
}

pub const OVERLAY_CLASS: &str = "RustToysRulerOverlay";

/// Winit may create and show the native window in one deferred operation.
/// Listen only on the UI thread until all measurement HWNDs are ready.
pub struct OverlayCreationHook(windows::Win32::UI::WindowsAndMessaging::HHOOK);

impl OverlayCreationHook {
    pub fn install() -> Option<Self> {
        use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::WindowsAndMessaging::{
            CWPSTRUCT, CallNextHookEx, GetClassNameW, SetWindowsHookExW, WH_CALLWNDPROC, WM_CREATE,
            WM_SHOWWINDOW,
        };
        unsafe extern "system" fn on_message(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                if code >= 0 {
                    let msg = &*(l.0 as *const CWPSTRUCT);
                    if matches!(msg.message, WM_CREATE | WM_SHOWWINDOW) {
                        let mut class = [0u16; 64];
                        let n = GetClassNameW(msg.hwnd, &mut class) as usize;
                        if class[..n].iter().copied().eq(OVERLAY_CLASS.encode_utf16()) {
                            disable_overlay_transitions(msg.hwnd);
                        }
                    }
                }
                CallNextHookEx(None, code, w, l)
            }
        }
        unsafe {
            SetWindowsHookExW(WH_CALLWNDPROC, Some(on_message), None, GetCurrentThreadId())
                .ok()
                .map(Self)
        }
    }
}

// A transparent monitor-sized window must not be classified as an opaque
// application covering the windows we are measuring.
fn mark_overlay_as_tool(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (style & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize,
        );
    }
}

impl Drop for OverlayCreationHook {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::UnhookWindowsHookEx(self.0);
        }
    }
}

fn disable_overlay_transitions(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    let disabled = 1i32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disabled).cast(),
            std::mem::size_of_val(&disabled) as u32,
        );
    }
}

pub fn exclude_toolbar_from_capture(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    };
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() && DwmFlush().is_ok() }
}

pub fn prepare_measurement_window(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    mark_overlay_as_tool(hwnd);
    unsafe {
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const pref).cast(),
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

pub fn ruler_modifiers() -> (bool, bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
    unsafe {
        (
            GetAsyncKeyState(VK_CONTROL.0 as i32) < 0,
            GetAsyncKeyState(VK_SHIFT.0 as i32) < 0,
        )
    }
}
