use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_OK};

/// Plays a subtle non-blocking system cue when pinning or unpinning a window.
pub fn play_pin_sound(pinned: bool) {
    std::thread::spawn(move || unsafe {
        if pinned {
            let _ = MessageBeep(MB_OK);
        } else {
            let _ = MessageBeep(MB_ICONASTERISK);
        }
    });
}
