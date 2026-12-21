use crate::gui_thread::{COMMAND, GuiThread, STOP, message_window, pump_messages};
use crossbeam_channel::Sender;
use parking_lot::Mutex;
use rusttoys_core::{AppEvent, HotkeySpec, Modifiers, ModuleId};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    MapVirtualKeyW, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, HHOOK, KBDLLHOOKSTRUCT, PostQuitMessage,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_SYSKEYDOWN,
};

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
            "Shortcut conflict: Windows uses this combination. You can save it, but it may not work."
        } else {
            "快捷键冲突：Windows 已使用此组合键。仍可保存，但可能无法触发。"
        });
    }

    unsafe {
        let mods = to_win_modifiers(spec);
        if RegisterHotKey(None, PROBE_HOTKEY_ID, mods, spec.vk).is_ok() {
            UnregisterHotKey(None, PROBE_HOTKEY_ID).expect("cannot release shortcut probe");
            None
        } else {
            Some(if is_en {
                "Shortcut conflict: Windows or another app has registered this combination."
            } else {
                "快捷键冲突：系统或其他应用已占用此组合键。仍可保存，但可能无法触发。"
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

struct Registration {
    hotkeys: Vec<(ModuleId, HotkeySpec)>,
    reply: Sender<Vec<ModuleId>>,
}

pub struct HotkeyManager {
    worker: GuiThread<Registration>,
    failed: Mutex<Vec<ModuleId>>,
}

impl HotkeyManager {
    pub fn start(events: Sender<AppEvent>) -> std::io::Result<Self> {
        let worker = GuiThread::start(
            "rusttoys-hotkey-loop",
            message_window,
            move |hwnd, requests: crossbeam_channel::Receiver<Registration>| {
                let mut registered = HashMap::new();
                pump_messages(|msg| unsafe {
                    match msg.message {
                        WM_HOTKEY => {
                            if let Some(&module) = registered.get(&(msg.wParam.0 as i32))
                                && events.send(AppEvent::HotkeyTriggered(module)).is_err()
                            {
                                PostQuitMessage(0);
                            }
                        }
                        COMMAND if msg.hwnd == hwnd => {
                            for request in requests.try_iter() {
                                for (id, _) in registered.drain() {
                                    UnregisterHotKey(None, id)
                                        .expect("failed to unregister hotkey");
                                }
                                let mut failed = Vec::new();
                                for (i, (module, spec)) in request.hotkeys.into_iter().enumerate() {
                                    let id = i as i32 + 1;
                                    if RegisterHotKey(None, id, to_win_modifiers(&spec), spec.vk)
                                        .is_ok()
                                    {
                                        registered.insert(id, module);
                                    } else {
                                        failed.push(module);
                                    }
                                }
                                request
                                    .reply
                                    .send(failed)
                                    .expect("hotkey requester disconnected");
                            }
                        }
                        STOP if msg.hwnd == hwnd => PostQuitMessage(0),
                        _ => {}
                    }
                });
                for id in registered.into_keys() {
                    unsafe { UnregisterHotKey(None, id) }.expect("failed to release hotkey");
                }
            },
        )?;
        Ok(Self {
            worker,
            failed: Mutex::default(),
        })
    }

    pub fn failed_modules(&self) -> Vec<ModuleId> {
        self.failed.lock().clone()
    }

    pub fn update_hotkeys_sync(&self, hotkeys: Vec<(ModuleId, HotkeySpec)>) {
        let mut failed = self.failed.lock();
        let (reply, result) = crossbeam_channel::bounded(1);
        self.worker.send(Registration { hotkeys, reply });
        *failed = result
            .recv()
            .expect("hotkey worker stopped before registration");
    }

    pub fn stop(&self) {
        self.worker.shutdown();
    }
}

#[derive(Debug, Clone, Copy)]
pub enum RecorderEvent {
    /// Live chord preview (`vk == 0` when only modifiers are held; `vk != 0` when a key is pressed).
    Chord { modifiers: Modifiers, vk: u32 },
    /// Plain Escape pressed without modifiers to dismiss dialog.
    Cancel,
}

// WH_KEYBOARD_LL is called on the installing UI thread.
thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

struct Recorder {
    target: Option<HWND>,
    hook: Option<HHOOK>,
    held: Vec<u32>,
    notify: Box<dyn Fn(RecorderEvent)>,
}

impl Recorder {
    fn key(&mut self, vk: u32, down: bool) -> bool {
        if !matches!(vk, 0x08..=0xFE) || matches!(vk, 0xE7 | 0xFC) {
            return false;
        }
        let modifier = matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
        if let Some(index) = self.held.iter().position(|&key| key == vk) {
            if !down {
                self.held.swap_remove(index);
            }
            return true;
        }
        if down {
            self.held.push(vk);
        } else if modifier {
            return false;
        }
        let modifiers = Modifiers::new(
            self.held.iter().any(|key| matches!(key, 0x5B | 0x5C)),
            self.held
                .iter()
                .any(|key| matches!(key, 0x11 | 0xA2 | 0xA3)),
            self.held
                .iter()
                .any(|key| matches!(key, 0x12 | 0xA4 | 0xA5)),
            self.held
                .iter()
                .any(|key| matches!(key, 0x10 | 0xA0 | 0xA1)),
        );
        // Shell shortcuts such as Win+Shift+V may deliver only V's key-up
        // to the focused window. Recover it only for a chord begun here.
        if !down && modifiers.is_empty() {
            return false;
        }
        let event = if vk == 0x1B && modifiers.is_empty() {
            RecorderEvent::Cancel
        } else {
            RecorderEvent::Chord {
                modifiers,
                vk: if modifier { 0 } else { vk },
            }
        };
        (self.notify)(event);
        true
    }
}

unsafe extern "system" fn recorder_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let foreground = unsafe { GetForegroundWindow() };
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let handled = RECORDER.with_borrow_mut(|slot| {
            let Some(recorder) = slot else {
                return false;
            };
            if recorder.target != Some(foreground) {
                recorder.held.clear();
                return false;
            }
            recorder.key(key.vkCode, down)
        });
        if handled {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub fn start_hotkey_recording(target: Option<HWND>, notify: impl Fn(RecorderEvent) + 'static) {
    stop_hotkey_recording();
    let hook = target.and_then(|_| {
        let result = unsafe {
            GetModuleHandleW(None).and_then(|module| {
                SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(recorder_hook_proc),
                    Some(module.into()),
                    0,
                )
            })
        };
        match result {
            Ok(hook) => Some(hook),
            Err(error) => {
                crate::trace_error("shortcut recorder using window input", error);
                None
            }
        }
    });
    RECORDER.set(Some(Recorder {
        target,
        hook,
        held: Vec::with_capacity(5),
        notify: Box::new(notify),
    }));
}

pub fn feed_recorder_scancode(scan: u32, pressed: bool) {
    RECORDER.with_borrow_mut(|slot| {
        if let Some(recorder) = slot {
            let vk = unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX) };
            recorder.key(vk, pressed);
        }
    });
}

pub fn clear_recorder_held_mods() {
    RECORDER.with_borrow_mut(|slot| {
        if let Some(recorder) = slot {
            recorder.held.clear();
        }
    });
}

pub fn stop_hotkey_recording() {
    if let Some(Recorder {
        hook: Some(hook), ..
    }) = RECORDER.take()
        && let Err(error) = unsafe { UnhookWindowsHookEx(hook) }
    {
        crate::trace_error("release shortcut recorder", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_shortcut_survives_release_and_auto_repeat() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut recorder = Recorder {
            target: None,
            hook: None,
            held: vec![],
            notify: Box::new(move |event| tx.send(event).unwrap()),
        };
        for (vk, down) in [
            (0x5B, true),
            (0xA0, true),
            (0x56, true),
            (0xA0, false),
            (0x56, true),
            (0x56, false),
            (0x5B, false),
        ] {
            assert!(recorder.key(vk, down));
        }
        let events: Vec<_> = rx.try_iter().collect();
        assert_eq!(events.len(), 3);
        let RecorderEvent::Chord { modifiers, vk } = events[2] else {
            panic!("missing chord")
        };
        let spec = HotkeySpec::new(modifiers, vk);
        assert_eq!(spec.display_string(), "Win + Shift + V");
        assert!(
            probe_system_hotkey_conflict(&spec, false)
                .unwrap()
                .contains("冲突")
        );
        assert!(recorder.held.is_empty());
    }

    #[test]
    fn captures_missing_primary_key_down_for_shell_shortcut() {
        let (tx, rx) = crossbeam_channel::unbounded();
        start_hotkey_recording(None, move |event| tx.send(event).unwrap());
        for (scan, down) in [
            (0xE05B, true),
            (0x2A, true),
            (0x2F, false),
            (0x2A, false),
            (0xE05B, false),
        ] {
            feed_recorder_scancode(scan, down);
        }
        stop_hotkey_recording();
        let events: Vec<_> = rx.try_iter().collect();
        assert_eq!(events.len(), 3);
        let RecorderEvent::Chord { modifiers, vk } = events[2] else {
            panic!("missing chord")
        };
        assert!(modifiers.win && modifiers.shift);
        assert_eq!(vk, unsafe { MapVirtualKeyW(0x2F, MAPVK_VSC_TO_VK_EX) });
    }

    #[test]
    fn ignores_unpaired_releases_after_losing_focus_and_records_extended_keys() {
        let (tx, rx) = crossbeam_channel::unbounded();
        start_hotkey_recording(None, move |event| tx.send(event).unwrap());
        feed_recorder_scancode(0x1D, true);
        clear_recorder_held_mods();
        feed_recorder_scancode(0x2F, false);
        feed_recorder_scancode(0x1D, true);
        feed_recorder_scancode(0x1C, true);
        feed_recorder_scancode(0x1C, false);
        feed_recorder_scancode(0x1D, false);
        feed_recorder_scancode(0x01, true);
        stop_hotkey_recording();
        let events: Vec<_> = rx.try_iter().collect();
        assert_eq!(events.len(), 4);
        assert!(matches!(events[2], RecorderEvent::Chord{modifiers, vk:0x0D} if modifiers.ctrl));
        assert!(matches!(events[3], RecorderEvent::Cancel));
    }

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
