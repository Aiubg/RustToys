use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForSingleObject,
};
use windows::core::PCWSTR;

const MUTEX_NAME: &str = "Local\\RustToys_SingleInstance_Mutex";
const WAKE_EVENT_NAME: &str = "Local\\RustToys_WakeMainWindow_Event";

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub struct SingleInstanceGuard {
    mutex: HANDLE,
    wake_event: HANDLE,
}

unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    /// Acquire single-instance lock. Returns `None` if another instance is already running
    /// Only explicit or non-minimized launches should wake the existing window.
    pub fn acquire(wake_existing: bool) -> Option<Self> {
        unsafe {
            let mutex_w = to_wide(MUTEX_NAME);
            let mutex = CreateMutexW(None, true, PCWSTR(mutex_w.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mutex);
                if wake_existing {
                    Self::signal_existing();
                }
                return None;
            }
            let event_w = to_wide(WAKE_EVENT_NAME);
            let wake_event = CreateEventW(None, false, false, PCWSTR(event_w.as_ptr())).ok()?;
            Some(Self { mutex, wake_event })
        }
    }

    fn signal_existing() {
        unsafe {
            let event_w = to_wide(WAKE_EVENT_NAME);
            if let Ok(evt) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_w.as_ptr())) {
                let _ = SetEvent(evt);
                let _ = CloseHandle(evt);
            }
        }
    }

    /// Spawn a zero-CPU blocking listener thread that triggers `on_wake` when a second instance launches.
    pub fn spawn_wake_listener<F>(&self, on_wake: F)
    where
        F: Fn() + Send + 'static,
    {
        let raw = self.wake_event.0 as usize;
        std::thread::Builder::new()
            .name("rusttoys-wake-listener".into())
            .spawn(move || unsafe {
                let evt = HANDLE(raw as *mut core::ffi::c_void);
                loop {
                    let res = WaitForSingleObject(evt, INFINITE);
                    if res.0 != 0 {
                        break;
                    }
                    on_wake();
                }
            })
            .ok();
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.wake_event);
            let _ = CloseHandle(self.mutex);
        }
    }
}
