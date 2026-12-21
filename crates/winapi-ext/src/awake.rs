use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use parking_lot::Mutex;
use rusttoys_core::{AwakeMode, AwakeSettings};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

pub struct AwakeController {
    worker: Mutex<Option<Worker>>,
}

struct Worker {
    updates: Sender<AwakeSettings>,
    handle: JoinHandle<()>,
}

impl AwakeController {
    pub fn start() -> Self {
        Self {
            worker: Mutex::default(),
        }
    }

    pub fn apply(&self, cfg: &AwakeSettings) {
        if !cfg.enabled || cfg.mode == AwakeMode::Off {
            self.shutdown();
            return;
        }
        let mut worker = self.worker.lock();
        let worker = worker.get_or_insert_with(Worker::start);
        worker
            .updates
            .send(cfg.clone())
            .expect("Awake worker disconnected");
    }

    pub fn shutdown(&self) {
        if let Some(worker) = self.worker.lock().take() {
            drop(worker.updates);
            worker.handle.join().expect("Awake worker panicked");
        }
    }
}

impl Drop for AwakeController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Worker {
    fn start() -> Self {
        let (updates, rx) = unbounded();
        let handle = thread::Builder::new()
            .name("rusttoys-awake".into())
            .spawn(move || run(rx))
            .expect("failed to spawn Awake worker");
        Self { updates, handle }
    }
}

// Execution state belongs to the calling thread, including the reset on expiry.
fn run(updates: Receiver<AwakeSettings>) {
    let mut timeout = None;
    loop {
        let cfg = match timeout {
            Some(remaining) => match updates.recv_timeout(remaining) {
                Ok(cfg) => cfg,
                Err(RecvTimeoutError::Timeout) => {
                    set_state(ES_CONTINUOUS);
                    timeout = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match updates.recv() {
                Ok(cfg) => cfg,
                Err(_) => break,
            },
        };

        let mut flags = ES_CONTINUOUS | ES_SYSTEM_REQUIRED;
        if cfg.keep_screen_on {
            flags |= ES_DISPLAY_REQUIRED;
        }
        set_state(flags);
        timeout = (cfg.mode == AwakeMode::Timed).then(|| {
            let seconds =
                u64::from(cfg.interval_hours) * 3600 + u64::from(cfg.interval_minutes) * 60;
            Duration::from_secs(seconds.max(60))
        });
    }
    set_state(ES_CONTINUOUS);
}

fn set_state(flags: windows::Win32::System::Power::EXECUTION_STATE) {
    if unsafe { SetThreadExecutionState(flags) }.0 == 0 {
        crate::show_error("SetThreadExecutionState failed");
    }
}
