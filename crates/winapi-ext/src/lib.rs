pub mod autostart;
pub mod awake;
pub mod bitmap;
pub mod clipboard;
mod gui_thread;
pub mod hotkey;
pub mod instance;
pub mod mouse_utils;
pub mod screen;
pub mod shortcut_guide;
pub mod sound;
pub mod text_extractor;
pub mod theme;
pub mod window;

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Surface failures in the Windows GUI build, which has no console.
pub fn show_error(message: impl std::fmt::Display) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{PCWSTR, w};
    let text = to_wide(&message.to_string());
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("RustToys"),
            MB_ICONERROR | MB_OK,
        );
    }
}

/// A modal dialog inside a Win32 callback can reenter the same callback.
pub fn trace_error(context: &str, error: impl std::fmt::Display) {
    use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
    use windows::core::PCWSTR;
    let text = to_wide(&format!("RustToys {context}: {error}\n"));
    unsafe {
        OutputDebugStringW(PCWSTR(text.as_ptr()));
    }
}
