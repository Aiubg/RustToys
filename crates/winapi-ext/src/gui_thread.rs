use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use parking_lot::Mutex;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, PostMessageW,
    PostThreadMessageW, TranslateMessage, WM_APP, WM_QUIT,
};
use windows::core::{Result, w};

pub(crate) const COMMAND: u32 = WM_APP + 1;
pub(crate) const STOP: u32 = WM_APP + 2;

// Post to an HWND so commands can also reach the crop worker inside Win32's
// modal move/size loop. Only the owning thread touches the receiver and UI.
pub(crate) struct GuiThread<T>(Mutex<Option<Worker<T>>>);

struct Worker<T> {
    hwnd: isize,
    tid: u32,
    commands: Sender<T>,
    handle: JoinHandle<()>,
}

impl<T: Send + 'static> GuiThread<T> {
    pub(crate) fn start(
        name: &str,
        create: fn() -> Result<HWND>,
        run: impl FnOnce(HWND, Receiver<T>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (commands, rx) = unbounded();
        let (ready, address) = bounded(1);
        let handle = thread::Builder::new()
            .name(name.into())
            .spawn(move || unsafe {
                let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let hwnd = match create() {
                    Ok(hwnd) => hwnd,
                    Err(error) => {
                        ready
                            .send(Err(error))
                            .expect("worker startup receiver dropped");
                        return;
                    }
                };
                ready
                    .send(Ok((hwnd.0 as isize, GetCurrentThreadId())))
                    .expect("worker startup receiver dropped");
                run(hwnd, rx);
                let _ = DestroyWindow(hwnd);
            })?;
        let (hwnd, tid) = address
            .recv()
            .expect("worker exited during initialization")
            .map_err(|error| std::io::Error::other(format!("{name}: {error}")))?;
        Ok(Self(Mutex::new(Some(Worker {
            hwnd,
            tid,
            commands,
            handle,
        }))))
    }
}

impl<T> GuiThread<T> {
    pub(crate) fn send(&self, command: T) {
        let guard = self.0.lock();
        let Some(worker) = guard.as_ref() else { return };
        worker
            .commands
            .send(command)
            .expect("Win32 worker disconnected");
        worker
            .post(COMMAND)
            .expect("failed to dispatch Win32 command");
    }

    pub(crate) fn shutdown(&self) {
        let Some(worker) = self.0.lock().take() else {
            return;
        };
        if !worker.handle.is_finished() && worker.post(STOP).is_err() {
            unsafe { PostThreadMessageW(worker.tid, WM_QUIT, WPARAM(0), LPARAM(0)) }
                .expect("failed to stop Win32 worker");
        }
        worker.handle.join().expect("Win32 worker panicked");
    }
}

impl<T> Drop for GuiThread<T> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl<T> Worker<T> {
    fn post(&self, message: u32) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.hwnd as _)), message, WPARAM(0), LPARAM(0)) }
    }
}

pub(crate) fn message_window() -> Result<HWND> {
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            None,
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
}

pub(crate) fn pump_messages(mut handle: impl FnMut(&MSG)) {
    unsafe {
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => {
                    crate::show_error(windows::core::Error::from_thread());
                    return;
                }
                0 => return,
                _ => {}
            }
            handle(&msg);
            if !msg.hwnd.is_invalid() {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
    }
}

#[test]
fn failed_window_creation_reaches_caller() {
    let result = GuiThread::<()>::start(
        "test-worker",
        || {
            Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ))
        },
        |_, _| panic!("worker must not run without its window"),
    );
    let Err(error) = result else {
        panic!("expected window creation failure")
    };
    assert!(error.to_string().contains("test-worker"));
}
