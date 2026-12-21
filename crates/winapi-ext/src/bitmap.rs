use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};

pub struct Bitmap {
    pub(crate) dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    len: usize,
}

impl Bitmap {
    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn new(size: SIZE) -> windows::core::Result<Self> {
        use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
        use windows::core::Error;
        if size.cx <= 0 || size.cy <= 0 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let len = (size.cx as usize)
            .checked_mul(size.cy as usize)
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        if len > isize::MAX as usize / size_of::<u32>() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DeleteObject(bitmap.into());
                return Err(Error::from_hresult(E_FAIL));
            }
            let previous = SelectObject(dc, bitmap.into());
            let dib = Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                len,
            };
            if previous.is_invalid() || bits.is_null() {
                return Err(Error::from_hresult(E_FAIL));
            }
            dib.bits.write_bytes(0, len);
            Ok(dib)
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // A top-down 32-bit DIB has no row padding. The buffer is initialized
        // at creation. Callers must flush GDI writes before CPU access.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_invalid() {
                let _ = SelectObject(self.dc, self.previous);
            }
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
