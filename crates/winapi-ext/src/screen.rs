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
    let mut out = vec![0u8; (w * h * 4) as usize];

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
            let _ = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), src_x, src_y, SRCCOPY);
            if !bits.is_null() {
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
