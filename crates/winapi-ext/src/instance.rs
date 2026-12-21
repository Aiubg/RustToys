use crate::to_wide;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, Result};

const MUTEX_NAME: &str = "Local\\RustToys_SingleInstance_Mutex";
const WAKE_EVENT_NAME: &str = "Local\\RustToys_WakeMainWindow_Event";

pub struct SingleInstanceGuard {
    mutex: HANDLE,
    wake_event: HANDLE,
    listener: Option<std::thread::JoinHandle<()>>,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl SingleInstanceGuard {
    /// Acquire single-instance lock. Returns `None` if another instance is already running
    /// Only explicit or non-minimized launches should wake the existing window.
    pub fn acquire(wake_existing: bool) -> Result<Option<Self>> {
        unsafe {
            let mutex_w = to_wide(MUTEX_NAME);
            let mutex = CreateMutexW(None, true, PCWSTR(mutex_w.as_ptr()))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(mutex)?;
                if wake_existing {
                    Self::signal_existing()?;
                }
                return Ok(None);
            }
            let event_w = to_wide(WAKE_EVENT_NAME);
            let wake_event = match CreateEventW(None, false, false, PCWSTR(event_w.as_ptr())) {
                Ok(event) => event,
                Err(error) => {
                    CloseHandle(mutex)?;
                    return Err(error);
                }
            };
            Ok(Some(Self {
                mutex,
                wake_event,
                listener: None,
                stopping: Default::default(),
            }))
        }
    }

    fn signal_existing() -> Result<()> {
        unsafe {
            let event_w = to_wide(WAKE_EVENT_NAME);
            let evt = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_w.as_ptr()))?;
            let result = SetEvent(evt);
            CloseHandle(evt)?;
            result
        }
    }

    /// Spawn a zero-CPU blocking listener thread that triggers `on_wake` when a second instance launches.
    pub fn spawn_wake_listener<F>(&mut self, on_wake: F) -> std::io::Result<()>
    where
        F: Fn() + Send + 'static,
    {
        let raw = self.wake_event.0 as usize;
        let stopping = self.stopping.clone();
        self.listener = Some(
            std::thread::Builder::new()
                .name("rusttoys-wake-listener".into())
                .spawn(move || unsafe {
                    let evt = HANDLE(raw as *mut core::ffi::c_void);
                    loop {
                        let res = WaitForSingleObject(evt, INFINITE);
                        if res.0 != 0 {
                            crate::show_error(std::io::Error::last_os_error());
                            break;
                        }
                        if stopping.load(std::sync::atomic::Ordering::Acquire) {
                            break;
                        }
                        on_wake();
                    }
                })?,
        );
        Ok(())
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if let Some(listener) = self.listener.take() {
                self.stopping
                    .store(true, std::sync::atomic::Ordering::Release);
                SetEvent(self.wake_event).expect("cannot stop wake listener");
                listener.join().expect("wake listener panicked");
            }
            let _ = CloseHandle(self.wake_event);
            let _ = CloseHandle(self.mutex);
        }
    }
}
