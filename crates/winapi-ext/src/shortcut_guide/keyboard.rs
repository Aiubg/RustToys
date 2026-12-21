use super::is_foreground_app_excluded;
use crate::gui_thread::{COMMAND, GuiThread, STOP, message_window, pump_messages};
use crate::mouse_utils::MouseUtilitiesEngine;
use crossbeam_channel::{Receiver, Sender};
use rusttoys_core::{AppEvent, ShortcutGuideHoldAction as Action, ShortcutGuideSettings};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRegisteredRawInputDevices, HRAWINPUT,
    KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
        VK_CONTROL, VK_LWIN, VK_MENU, VK_NONAME, VK_RWIN, VK_SHIFT,
    },
    RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RID_INPUT, RIDEV_INPUTSINK,
    RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, KillTimer, LLKHF_EXTENDED, PostQuitMessage,
    PostThreadMessageW, RI_KEY_BREAK, RI_KEY_E0, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_APP, WM_INPUT, WM_KEYDOWN, WM_SYSKEYDOWN, WM_TIMER,
};

const FALLBACK_KEY: u32 = WM_APP + 3;
const TIMER: usize = 1;
const KEYBOARD: RAWINPUTDEVICE = RAWINPUTDEVICE {
    usUsagePage: 1,
    usUsage: 6,
    dwFlags: RIDEV_REMOVE,
    hwndTarget: HWND(std::ptr::null_mut()),
};

#[derive(PartialEq, Eq)]
struct Config {
    finder: bool,
    action: Action,
    duration_ms: u32,
    excluded_apps: Vec<String>,
}

pub struct KeyboardGestures(GuiThread<Config>);

impl KeyboardGestures {
    pub fn start(
        events: Sender<AppEvent>,
        mouse: Arc<MouseUtilitiesEngine>,
    ) -> std::io::Result<Self> {
        GuiThread::start(
            "rusttoys-keyboard-gestures",
            message_window,
            move |hwnd, rx| {
                watch(hwnd, rx, events, mouse);
            },
        )
        .map(Self)
    }

    pub fn update_config(&self, guide: &ShortcutGuideSettings, finder: bool) {
        self.0.send(Config {
            finder,
            action: if guide.enabled {
                guide.hold_win_action
            } else {
                Action::Disabled
            },
            duration_ms: guide.hold_duration_ms,
            excluded_apps: guide.excluded_apps.clone(),
        });
    }

    pub fn stop(&self) {
        self.0.shutdown();
    }
}

// A process has one raw keyboard target. Share it across both gestures and
// restore winit's registration when neither feature needs background input.
fn registered_keyboard() -> windows::core::Result<Option<RAWINPUTDEVICE>> {
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    let mut count = 0;
    unsafe {
        if GetRegisteredRawInputDevices(None, &mut count, size) == u32::MAX {
            return Err(windows::core::Error::from_thread());
        }
        if count == 0 {
            return Ok(None);
        }
        let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
        let n = GetRegisteredRawInputDevices(Some(devices.as_mut_ptr()), &mut count, size);
        if n == u32::MAX {
            return Err(windows::core::Error::from_thread());
        }
        Ok(devices
            .into_iter()
            .take(n as usize)
            .find(|d| d.usUsagePage == 1 && d.usUsage == 6))
    }
}

#[derive(Default)]
enum Keyboard {
    #[default]
    Off,
    Raw(Option<RAWINPUTDEVICE>),
    Hook(HHOOK),
}

impl Keyboard {
    fn sync(&mut self, hwnd: HWND, enabled: bool) -> windows::core::Result<()> {
        let size = size_of::<RAWINPUTDEVICE>() as u32;
        unsafe {
            match *self {
                Self::Hook(_) if enabled => return Ok(()),
                Self::Hook(hook) => UnhookWindowsHookEx(hook)?,
                Self::Raw(previous)
                    if registered_keyboard()?.is_some_and(|d| d.hwndTarget == hwnd) =>
                {
                    if enabled {
                        return Ok(());
                    }
                    RegisterRawInputDevices(&[previous.unwrap_or(KEYBOARD)], size)?;
                }
                _ => {}
            }
            *self = Self::Off;
            if !enabled {
                return Ok(());
            }
            let previous = registered_keyboard()?;
            let device = RAWINPUTDEVICE {
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
                ..KEYBOARD
            };
            *self = match RegisterRawInputDevices(&[device], size) {
                Ok(()) => Self::Raw(previous),
                Err(_) => Self::Hook(SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(fallback),
                    Some(GetModuleHandleW(None)?.into()),
                    0,
                )?),
            };
            Ok(())
        }
    }
}

// Discard unrelated key identities immediately. Only a chord interruption matters.
fn gesture_key(vk: u32, extended: bool) -> u32 {
    match vk {
        0x11 if extended => 0xA3,
        0x11 => 0xA2,
        0xA2 | 0xA3 | 0x5B | 0x5C => vk,
        _ => 0,
    }
}

fn raw_key(lp: LPARAM) -> Option<(u32, bool)> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let header = size_of::<RAWINPUTHEADER>() as u32;
    let n = unsafe {
        GetRawInputData(
            HRAWINPUT(lp.0 as _),
            RID_INPUT,
            Some(std::ptr::from_mut(&mut input).cast()),
            &mut size,
            header,
        )
    };
    if n == u32::MAX
        || n < header + size_of::<RAWKEYBOARD>() as u32
        || input.header.dwType != RIM_TYPEKEYBOARD.0
    {
        return None;
    }
    let key = unsafe { input.data.keyboard };
    let flags = u32::from(key.Flags);
    Some((
        gesture_key(key.VKey.into(), flags & RI_KEY_E0 != 0),
        flags & RI_KEY_BREAK == 0,
    ))
}

// Fall back only if raw input registration failed. Even injected key presses
// can arrive via WM_INPUT, so running both paths would count them twice.
unsafe extern "system" fn fallback(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let key = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        if key.vkCode != VK_NONAME.0 as u32 {
            let vk = gesture_key(key.vkCode, key.flags.contains(LLKHF_EXTENDED));
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if vk != 0 || down {
                unsafe {
                    let _ = PostThreadMessageW(
                        GetCurrentThreadId(),
                        FALLBACK_KEY,
                        WPARAM(vk as usize | (usize::from(down) << 16)),
                        LPARAM(key.time as isize),
                    );
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

#[derive(Default, PartialEq, Debug)]
enum Hold {
    #[default]
    Idle,
    Armed(Instant),
    Cancelled,
    Fired,
}

impl Hold {
    fn key(&mut self, vk: u32, down: bool, now: Instant) {
        match (vk, down) {
            (0x5B | 0x5C, true) if *self == Self::Idle => *self = Self::Armed(now),
            (0x5B | 0x5C, false) => *self = Self::Idle,
            (0x5B | 0x5C, true) => (),
            (_, true) if matches!(self, Self::Armed(_)) => *self = Self::Cancelled,
            _ => (),
        }
    }

    fn fire(&mut self, now: Instant, duration_ms: u32) -> bool {
        if let Self::Armed(start) = *self
            && now.duration_since(start) >= Duration::from_millis(duration_ms.into())
        {
            *self = Self::Fired;
            return true;
        }
        false
    }
}

fn watch(
    hwnd: HWND,
    configs: Receiver<Config>,
    events: Sender<AppEvent>,
    mouse: Arc<MouseUtilitiesEngine>,
) {
    let mut keyboard = Keyboard::default();
    let mut cfg = Config {
        finder: false,
        action: Action::Disabled,
        duration_ms: 0,
        excluded_apps: vec![],
    };
    let mut hold = Hold::Idle;
    let mut indicators = false;
    let reset = |indicators: &mut bool| {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER);
        }
        if std::mem::take(indicators) {
            let _ = events.try_send(AppEvent::ShowTaskbarIndicators(false));
        }
    };
    pump_messages(|msg| {
        let (vk, down, time) = match msg.message {
            STOP if msg.hwnd == hwnd => {
                unsafe { PostQuitMessage(0) };
                return;
            }
            COMMAND if msg.hwnd == hwnd => {
                let Some(next) = configs.try_iter().last() else {
                    return;
                };
                if let Err(error) =
                    keyboard.sync(hwnd, next.finder || next.action != Action::Disabled)
                {
                    crate::show_error(error);
                    return;
                }
                if next != cfg {
                    reset(&mut indicators);
                    hold = Hold::Idle;
                    cfg = next;
                }
                return;
            }
            WM_INPUT if msg.hwnd == hwnd => {
                let Some((vk, down)) = raw_key(msg.lParam) else {
                    return;
                };
                (vk, down, msg.time)
            }
            FALLBACK_KEY => (
                msg.wParam.0 as u32 & 0xffff,
                msg.wParam.0 >> 16 != 0,
                msg.lParam.0 as u32,
            ),
            WM_TIMER if msg.hwnd == hwnd && msg.wParam.0 == TIMER => {
                // Recover after a missed break (e.g. switching input desktops).
                if !win_key_is_down() {
                    hold = Hold::Idle;
                    reset(&mut indicators);
                } else if hold.fire(Instant::now(), cfg.duration_ms)
                    && !is_foreground_app_excluded(&cfg.excluded_apps)
                {
                    suppress_start_menu();
                    if matches!(cfg.action, Action::ShowShortcutGuide | Action::ShowBoth) {
                        let _ = events.try_send(AppEvent::HoldWinShowGuide);
                    }
                    if matches!(cfg.action, Action::ShowTaskbarIndicators | Action::ShowBoth) {
                        indicators = events
                            .try_send(AppEvent::ShowTaskbarIndicators(true))
                            .is_ok();
                    }
                }
                return;
            }
            _ => return,
        };
        if cfg.finder && (down || matches!(vk, 0xA2 | 0xA3)) {
            mouse.key(vk, down, time);
        }
        if cfg.action != Action::Disabled {
            let idle = hold == Hold::Idle;
            hold.key(vk, down, Instant::now());
            if idle && hold != Hold::Idle {
                if [VK_CONTROL, VK_MENU, VK_SHIFT]
                    .iter()
                    .any(|key| unsafe { GetAsyncKeyState(key.0.into()) < 0 })
                {
                    hold = Hold::Cancelled;
                }
                if unsafe { SetTimer(Some(hwnd), TIMER, 20, None) } == 0 {
                    hold = Hold::Idle;
                    crate::show_error("Cannot start shortcut guide timer");
                }
            } else if !idle && hold == Hold::Idle {
                reset(&mut indicators);
            }
        }
    });
    if let Err(error) = keyboard.sync(hwnd, false) {
        crate::show_error(error);
    }
    reset(&mut indicators);
}

fn win_key_is_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LWIN.0.into()) < 0 || GetAsyncKeyState(VK_RWIN.0.into()) < 0 }
}

fn suppress_start_menu() {
    let keys = [Default::default(), KEYEVENTF_KEYUP].map(|dw_flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_NONAME,
                dwFlags: dw_flags,
                ..Default::default()
            },
        },
    });
    unsafe {
        SendInput(&keys, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_sided_and_generic_ctrl() {
        assert_eq!(gesture_key(0x11, false), 0xA2);
        assert_eq!(gesture_key(0x11, true), 0xA3);
        assert_eq!(gesture_key(0xA2, false), 0xA2);
        assert_eq!(gesture_key(0xA3, false), 0xA3);
        assert_eq!(gesture_key(0x41, false), 0);
    }

    #[test]
    fn either_win_key_fires_once_without_restarting_on_repeat() {
        for key in [0x5B, 0x5C] {
            let t = Instant::now();
            let mut h = Hold::Idle;
            h.key(key, true, t);
            h.key(key, true, t + Duration::from_millis(500));
            assert!(!h.fire(t + Duration::from_millis(660), 661));
            assert!(h.fire(t + Duration::from_millis(661), 661));
            assert!(!h.fire(t + Duration::from_secs(2), 661));
            h.key(key, false, t + Duration::from_secs(3));
            assert_eq!(h, Hold::Idle);
        }
    }

    #[test]
    fn chord_and_short_press_do_not_fire() {
        let t = Instant::now();
        for (vk, down) in [(0x5B, false), (0, true), (0xA2, true)] {
            let mut h = Hold::Idle;
            h.key(0x5B, true, t);
            h.key(vk, down, t);
            assert!(!h.fire(t + Duration::from_secs(1), 100));
        }
    }
}
