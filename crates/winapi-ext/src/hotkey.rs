use crossbeam_channel::Sender;
use parking_lot::Mutex;
use rusttoys_core::{AppEvent, HotkeySpec, Modifiers, ModuleId};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const WM_RELOAD_HOTKEYS: u32 = WM_APP + 101;
const PROBE_HOTKEY_ID: i32 = 0x5A5A;

fn to_win_modifiers(spec: &HotkeySpec) -> HOT_KEY_MODIFIERS {
    let mut mods = MOD_NOREPEAT;
    if spec.modifiers.win {
        mods |= MOD_WIN;
    }
    if spec.modifiers.ctrl {
        mods |= MOD_CONTROL;
    }
    if spec.modifiers.alt {
        mods |= MOD_ALT;
    }
    if spec.modifiers.shift {
        mods |= MOD_SHIFT;
    }
    mods
}

/// Checks if a hotkey conflicts with well-known Windows 11 system shortcuts or is currently
/// registered globally in the OS by Windows or another application.
/// NOTE: Callers should pause this app's own hotkeys first so self-registration is not flagged.
pub fn probe_system_hotkey_conflict(spec: &HotkeySpec, is_en: bool) -> Option<&'static str> {
    if is_known_windows_system_hotkey(spec) {
        return Some(if is_en {
            "This shortcut is already used by a default Windows system shortcut."
        } else {
            "默认系统快捷方式已在使用此快捷方式。"
        });
    }

    unsafe {
        let mods = to_win_modifiers(spec);
        if RegisterHotKey(None, PROBE_HOTKEY_ID, mods, spec.vk).is_ok() {
            let _ = UnregisterHotKey(None, PROBE_HOTKEY_ID);
            None
        } else if spec.modifiers.win {
            Some(if is_en {
                "This shortcut is already used by a default Windows system shortcut."
            } else {
                "默认系统快捷方式已在使用此快捷方式。"
            })
        } else {
            Some(if is_en {
                "This shortcut is already in use by another application or the system."
            } else {
                "其他应用程序或系统已占用此快捷方式。"
            })
        }
    }
}

pub fn is_known_windows_system_hotkey(spec: &HotkeySpec) -> bool {
    let m = spec.modifiers;
    let vk = spec.vk;

    // Single Win + common shell letters/keys
    if m.win && !m.ctrl && !m.alt && !m.shift {
        return matches!(
            vk,
            0x41 // Win+A Quick Settings
            | 0x43 // Win+C Copilot / Teams
            | 0x44 // Win+D Desktop
            | 0x45 // Win+E Explorer
            | 0x46 // Win+F Feedback Hub
            | 0x47 // Win+G Game Bar
            | 0x48 // Win+H Voice Typing
            | 0x49 // Win+I Settings
            | 0x4B // Win+K Cast
            | 0x4C // Win+L Lock
            | 0x4D // Win+M Minimize All
            | 0x4E // Win+N Notifications
            | 0x50 // Win+P Project
            | 0x51 // Win+Q Search
            | 0x52 // Win+R Run
            | 0x53 // Win+S Search
            | 0x54 // Win+T Taskbar Cycle
            | 0x55 // Win+U Accessibility
            | 0x56 // Win+V Clipboard History
            | 0x57 // Win+W Widgets
            | 0x58 // Win+X Quick Link
            | 0x5A // Win+Z Snap Layouts
            | 0x09 // Win+Tab Task View
            | 0x20 // Win+Space Input Language
            | 0x30..=0x39 // Win+0..9 Taskbar pins
            | 0x25..=0x28 // Win+Arrows Snap
            | 0xBB | 0xBD // Win+=/- Magnifier
        );
    }

    // Win + Shift + ...
    if m.win && !m.ctrl && !m.alt && m.shift {
        return matches!(
            vk,
            0x53 // Win+Shift+S Snipping Tool
            | 0x4D // Win+Shift+M Restore minimized
            | 0x54 // Win+Shift+T Cycle taskbar reverse
            | 0x56 // Win+Shift+V Cycle notifications
            | 0x25..=0x28 // Win+Shift+Arrows move monitor
        );
    }

    // Win + Ctrl + ...
    if m.win && m.ctrl && !m.alt && !m.shift {
        return matches!(
            vk,
            0x44 // Win+Ctrl+D New Virtual Desktop
            | 0x73 // Win+Ctrl+F4 Close Virtual Desktop
            | 0x25 | 0x27 // Win+Ctrl+Left/Right Switch Virtual Desktop
            | 0x4F // Win+Ctrl+O On-screen keyboard
            | 0x0D // Win+Ctrl+Enter Narrator
        );
    }

    // Ctrl + Shift + Esc (Task Manager)
    if !m.win && m.ctrl && !m.alt && m.shift && vk == 0x1B {
        return true;
    }

    // Alt + Tab / Alt + F4 / Alt + Space
    if !m.win && !m.ctrl && m.alt && !m.shift && matches!(vk, 0x09 | 0x73 | 0x20) {
        return true;
    }

    // Ctrl + Alt + Delete / Tab
    if !m.win && m.ctrl && m.alt && !m.shift && matches!(vk, 0x2E | 0x09) {
        return true;
    }

    false
}

pub struct HotkeyManager {
    thread_id: u32,
    pending: Arc<Mutex<Vec<(ModuleId, HotkeySpec)>>>,
    failed: Arc<Mutex<Vec<ModuleId>>>,
    sync_tx: Arc<Mutex<Option<crossbeam_channel::Sender<()>>>>,
}

impl HotkeyManager {
    pub fn start(event_tx: Sender<AppEvent>) -> Self {
        let pending: Arc<Mutex<Vec<(ModuleId, HotkeySpec)>>> = Arc::new(Mutex::new(Vec::new()));
        let failed: Arc<Mutex<Vec<ModuleId>>> = Arc::new(Mutex::new(Vec::new()));
        let sync_tx: Arc<Mutex<Option<crossbeam_channel::Sender<()>>>> = Arc::new(Mutex::new(None));
        let pending_clone = Arc::clone(&pending);
        let failed_clone = Arc::clone(&failed);
        let sync_clone = Arc::clone(&sync_tx);
        let (tid_tx, tid_rx) = crossbeam_channel::bounded(1);

        std::thread::Builder::new()
            .name("rusttoys-hotkey-loop".into())
            .spawn(move || unsafe {
                // Force creation of this thread's message queue before signaling ready.
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                let _ = tid_tx.send(tid);

                let mut id_to_module: HashMap<i32, ModuleId> = HashMap::new();

                loop {
                    let ret = GetMessageW(&mut msg, None, 0, 0);
                    if ret.0 <= 0 {
                        break;
                    }
                    match msg.message {
                        WM_HOTKEY => {
                            let hk_id = msg.wParam.0 as i32;
                            if let Some(&module_id) = id_to_module.get(&hk_id) {
                                let _ = event_tx.send(AppEvent::HotkeyTriggered(module_id));
                            }
                        }
                        WM_RELOAD_HOTKEYS => {
                            for &hk_id in id_to_module.keys() {
                                let _ = UnregisterHotKey(None, hk_id);
                            }
                            id_to_module.clear();
                            let mut next_id: i32 = 1;

                            let list = pending_clone.lock().clone();
                            let mut failed_list = Vec::new();
                            for (module_id, spec) in list {
                                let mods = to_win_modifiers(&spec);
                                if RegisterHotKey(None, next_id, mods, spec.vk).is_ok() {
                                    id_to_module.insert(next_id, module_id);
                                    next_id += 1;
                                } else {
                                    failed_list.push(module_id);
                                }
                            }
                            *failed_clone.lock() = failed_list;
                            if let Some(done) = sync_clone.lock().take() {
                                let _ = done.send(());
                            }
                        }
                        _ => {}
                    }
                }

                for &hk_id in id_to_module.keys() {
                    let _ = UnregisterHotKey(None, hk_id);
                }
            })
            .expect("failed to spawn hotkey thread");

        let thread_id = tid_rx.recv().unwrap_or(0);
        Self {
            thread_id,
            pending,
            failed,
            sync_tx,
        }
    }

    pub fn failed_modules(&self) -> Vec<ModuleId> {
        self.failed.lock().clone()
    }

    pub fn update_hotkeys(&self, hotkeys: Vec<(ModuleId, HotkeySpec)>) {
        *self.pending.lock() = hotkeys;
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_RELOAD_HOTKEYS, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Synchronously updates (or pauses with empty vec) registered hotkeys, waiting until
    /// Win32 UnregisterHotKey / RegisterHotKey completes on the hotkey thread.
    pub fn update_hotkeys_sync(&self, hotkeys: Vec<(ModuleId, HotkeySpec)>) {
        let (done_tx, done_rx) = crossbeam_channel::bounded(1);
        *self.pending.lock() = hotkeys;
        *self.sync_tx.lock() = Some(done_tx);
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_RELOAD_HOTKEYS, WPARAM(0), LPARAM(0));
            }
            let _ = done_rx.recv_timeout(std::time::Duration::from_millis(200));
        }
    }

    pub fn stop(&self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.stop();
    }
}

// ==================== ON-DEMAND MAIN-THREAD HOTKEY RECORDER ====================

#[derive(Debug, Clone, Copy)]
pub enum RecorderEvent {
    /// Live chord preview (`vk == 0` when only modifiers are held; `vk != 0` when a key is pressed).
    Chord { modifiers: Modifiers, vk: u32 },
    /// Plain Escape pressed without modifiers to dismiss dialog.
    Cancel,
}

const MOD_BIT_WIN: u8 = 1 << 0;
const MOD_BIT_CTRL: u8 = 1 << 1;
const MOD_BIT_ALT: u8 = 1 << 2;
const MOD_BIT_SHIFT: u8 = 1 << 3;

type RecorderCallback = Box<dyn Fn(RecorderEvent) + Send + 'static>;

static RECORDER_ACTIVE: AtomicBool = AtomicBool::new(false);
static RECORDER_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static RECORDER_HELD_MODS: AtomicU8 = AtomicU8::new(0);
static RECORDER_CALLBACK: Mutex<Option<RecorderCallback>> = Mutex::new(None);

thread_local! {
    static RECORDER_HHOOK: Cell<isize> = const { Cell::new(0) };
}

fn vk_to_mod_bit(vk: u32) -> Option<u8> {
    match vk {
        0x5B | 0x5C => Some(MOD_BIT_WIN),
        0xA2 | 0xA3 | 0x11 => Some(MOD_BIT_CTRL),
        0xA4 | 0xA5 | 0x12 => Some(MOD_BIT_ALT),
        0xA0 | 0xA1 | 0x10 => Some(MOD_BIT_SHIFT),
        _ => None,
    }
}

fn bits_to_modifiers(bits: u8) -> Modifiers {
    Modifiers::new(
        (bits & MOD_BIT_WIN) != 0,
        (bits & MOD_BIT_CTRL) != 0,
        (bits & MOD_BIT_ALT) != 0,
        (bits & MOD_BIT_SHIFT) != 0,
    )
}

fn is_supported_primary_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x30..=0x39
            | 0x41..=0x5A
            | 0x60..=0x69
            | 0x70..=0x87
            | 0x20
            | 0x09
            | 0x08
            | 0x2E
            | 0x2D
            | 0x24
            | 0x23
            | 0x21
            | 0x22
            | 0x25..=0x28
            | 0xBA..=0xC0
            | 0xDB..=0xDE
    )
}

/// Processes a single virtual-key transition (called by either WH_KEYBOARD_LL or winit fallback).
/// Returns `true` if the key should be consumed/swallowed.
pub fn feed_recorder_vk(vk: u32, pressed: bool) -> bool {
    if !RECORDER_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }

    if pressed {
        if let Some(bit) = vk_to_mod_bit(vk) {
            let prev = RECORDER_HELD_MODS.fetch_or(bit, Ordering::SeqCst);
            let next = prev | bit;
            if next != prev
                && let Some(cb) = RECORDER_CALLBACK.lock().as_ref()
            {
                cb(RecorderEvent::Chord {
                    modifiers: bits_to_modifiers(next),
                    vk: 0,
                });
            }
            return true;
        }

        let held = RECORDER_HELD_MODS.load(Ordering::SeqCst);
        let mods = bits_to_modifiers(held);

        if vk == 0x1B && mods.is_empty() {
            if let Some(cb) = RECORDER_CALLBACK.lock().as_ref() {
                cb(RecorderEvent::Cancel);
            }
            return true;
        }

        if is_supported_primary_vk(vk) || vk == 0x1B {
            if let Some(cb) = RECORDER_CALLBACK.lock().as_ref() {
                cb(RecorderEvent::Chord {
                    modifiers: mods,
                    vk,
                });
            }
            return true;
        }
        false
    } else if let Some(bit) = vk_to_mod_bit(vk) {
        RECORDER_HELD_MODS.fetch_and(!bit, Ordering::SeqCst);
        bit == MOD_BIT_WIN || bit == MOD_BIT_ALT
    } else {
        false
    }
}

unsafe extern "system" fn recorder_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && RECORDER_ACTIVE.load(Ordering::Relaxed) {
        let target = RECORDER_TARGET_HWND.load(Ordering::Relaxed);
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        let msg = wparam.0 as u32;
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = info.vkCode;

        if target != 0 && fg == target {
            match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if feed_recorder_vk(vk, true) {
                        return LRESULT(1);
                    }
                }
                WM_KEYUP | WM_SYSKEYUP if feed_recorder_vk(vk, false) => {
                    return LRESULT(1);
                }
                _ => {}
            }
        } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP)
            && let Some(bit) = vk_to_mod_bit(vk)
        {
            RECORDER_HELD_MODS.fetch_and(!bit, Ordering::SeqCst);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Starts hotkey recording on the current UI thread (pumped directly by winit's Win32 message loop).
pub fn start_hotkey_recording<F>(target_hwnd: HWND, on_event: F)
where
    F: Fn(RecorderEvent) + Send + 'static,
{
    stop_hotkey_recording();

    RECORDER_TARGET_HWND.store(target_hwnd.0 as isize, Ordering::SeqCst);
    RECORDER_HELD_MODS.store(0, Ordering::SeqCst);
    *RECORDER_CALLBACK.lock() = Some(Box::new(on_event));
    RECORDER_ACTIVE.store(true, Ordering::SeqCst);

    unsafe {
        let hmod = GetModuleHandleW(None).ok().map(Into::into);
        if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(recorder_hook_proc), hmod, 0) {
            RECORDER_HHOOK.with(|h| h.set(hook.0 as isize));
        }
    }
}

pub fn clear_recorder_held_mods() {
    RECORDER_HELD_MODS.store(0, Ordering::SeqCst);
}

pub fn stop_hotkey_recording() {
    RECORDER_ACTIVE.store(false, Ordering::SeqCst);
    RECORDER_HELD_MODS.store(0, Ordering::SeqCst);
    *RECORDER_CALLBACK.lock() = None;
    RECORDER_HHOOK.with(|h| {
        let raw = h.replace(0);
        if raw != 0 {
            unsafe {
                let _ = UnhookWindowsHookEx(HHOOK(raw as *mut core::ffi::c_void));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_windows_shortcuts_classified_correctly() {
        // Windows reserved shortcuts
        assert!(is_known_windows_system_hotkey(&HotkeySpec::new(
            Modifiers::new(true, false, false, true),
            0x53 // Win+Shift+S
        )));
        assert!(is_known_windows_system_hotkey(&HotkeySpec::new(
            Modifiers::new(true, false, false, false),
            0x45 // Win+E
        )));
        // RustToys defaults must NOT conflict with Windows
        assert!(!is_known_windows_system_hotkey(&HotkeySpec::new(
            Modifiers::new(true, true, false, false),
            0x54 // Win+Ctrl+T
        )));
        assert!(!is_known_windows_system_hotkey(&HotkeySpec::new(
            Modifiers::new(true, false, false, true),
            0x43 // Win+Shift+C
        )));
    }
}
