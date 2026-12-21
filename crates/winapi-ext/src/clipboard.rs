use crate::to_wide;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::{Error, Result};

const CF_UNICODETEXT: u32 = 13;

pub fn copy_text_to_clipboard(text: &str) -> Result<()> {
    let wide = to_wide(text);
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(wide.as_slice()))?;
        let ptr = GlobalLock(memory).cast::<u16>();
        if ptr.is_null() {
            let error = Error::from_thread();
            let _ = GlobalFree(Some(memory));
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        // Zero also indicates success when the final lock was released.
        let _ = GlobalUnlock(memory);
        let mut opened = OpenClipboard(None);
        for _ in 0..4 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
            opened = OpenClipboard(None);
        }
        if let Err(error) = opened {
            let _ = GlobalFree(Some(memory));
            return Err(error);
        }
        let result =
            EmptyClipboard().and_then(|_| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))));
        let closed = CloseClipboard();
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        result.and(closed)
    }
}
