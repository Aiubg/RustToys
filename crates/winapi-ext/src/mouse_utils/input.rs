use std::cell::Cell;
use std::collections::VecDeque;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetSystemMetrics, HHOOK, MSLLHOOKSTRUCT, PostThreadMessageW,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN,
};

// Thread messages carry the physical x and y in separate parameters. Use the
// original button message as an offset so neither coordinate is truncated.
pub(super) const BUTTON: u32 = WM_APP + 0x100;
pub(super) const MOTION: u32 = WM_APP + 5;
pub(super) const SAMPLE: u32 = WM_APP + 6;

// Low-level callbacks execute on the installing thread. Keep the state they
// need separate from the engine so reentrant input never borrows the renderer.
thread_local! {
    static SHAKE: Cell<bool> = const { Cell::new(false) };
    static FOLLOW: Cell<bool> = const { Cell::new(false) };
    pub(super) static LATEST_POINT: Cell<Option<POINT>> = const { Cell::new(None) };
}

#[derive(Default)]
pub(super) struct Hooks {
    mouse: Option<HHOOK>,
}

impl Hooks {
    pub(super) fn sync(
        &mut self,
        shake: bool,
        buttons: bool,
        follow: bool,
    ) -> windows::core::Result<()> {
        SHAKE.set(shake);
        FOLLOW.set(follow);
        if !follow {
            LATEST_POINT.set(None);
        }
        unsafe {
            match (shake || buttons || follow, self.mouse) {
                (true, None) => {
                    self.mouse = Some(SetWindowsHookExW(
                        WH_MOUSE_LL,
                        Some(mouse_hook),
                        Some(GetModuleHandleW(None)?.into()),
                        0,
                    )?);
                }
                (false, Some(hook)) => {
                    UnhookWindowsHookEx(hook)?;
                    self.mouse = None;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        if let Err(error) = self.sync(false, false, false) {
            crate::show_error(error);
        }
    }
}

fn post(message: u32, value: usize, param: u32) -> bool {
    unsafe {
        PostThreadMessageW(
            GetCurrentThreadId(),
            message,
            WPARAM(value),
            LPARAM(param as isize),
        )
        .is_ok()
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let mouse = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        match wp.0 as u32 {
            WM_MOUSEMOVE => {
                if SHAKE.get() {
                    post(SAMPLE, mouse.pt.x as usize, mouse.time);
                }
                // The system cursor may not have moved yet during a low-level callback.
                // Coalesce bursts to the newest hook coordinate, not a later GetCursorPos.
                if FOLLOW.get()
                    && LATEST_POINT.replace(Some(mouse.pt)).is_none()
                    && !post(MOTION, 0, 0)
                {
                    LATEST_POINT.set(None);
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN => {
                post(BUTTON + wp.0 as u32, mouse.pt.x as usize, mouse.pt.y as u32);
            }
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

pub(super) fn desktop() -> RECT {
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

#[derive(Default)]
pub(super) struct Taps {
    held: bool,
    first_down: Option<u32>,
}

impl Taps {
    pub(super) fn held(&self) -> bool {
        self.held
    }

    // Match Windows double-click timing: down, up, down. Never treat a
    // keyboard auto-repeat or the release of a chord as the second tap.
    pub(super) fn record(&mut self, target: bool, down: bool, time: u32, interval: u32) -> bool {
        if !target {
            self.first_down = None;
            return false;
        }
        if !down {
            self.held = false;
            return false;
        }
        if self.held {
            return false;
        }
        self.held = true;
        if let Some(first) = self.first_down.take()
            && time.wrapping_sub(first) <= interval
        {
            return true;
        }
        self.first_down = Some(time);
        false
    }
}

#[derive(Default)]
pub(super) struct Shake {
    samples: VecDeque<(u32, i32)>,
    travel: u64,
    reversals: usize,
}

impl Shake {
    // Maintain a sliding window so a gesture can start partway through a move.
    pub(super) fn record(&mut self, x: i32, time: u32) -> bool {
        while let Some(&(t, old)) = self.samples.front()
            && time.wrapping_sub(t) > 500
        {
            self.samples.pop_front();
            if let Some(&(_, next)) = self.samples.front() {
                self.travel -= u64::from(old.abs_diff(next));
                if let Some(&(_, third)) = self.samples.get(1) {
                    self.reversals -= usize::from((old < next) != (next < third));
                }
            }
        }
        if let Some(&(_, prev)) = self.samples.back() {
            if x == prev {
                return false;
            }
            self.travel += u64::from(prev.abs_diff(x));
            if let Some(&(_, before)) = self.samples.iter().nth_back(1) {
                self.reversals += usize::from((before < prev) != (prev < x));
            }
        }
        self.samples.push_back((time, x));
        if self.reversals >= 4 && self.travel >= 220 {
            *self = Self::default();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_on_second_down_using_system_interval_even_across_tick_wrap() {
        let mut taps = Taps::default();
        assert!(!taps.record(true, true, u32::MAX - 200, 600));
        assert!(!taps.record(true, false, u32::MAX - 170, 600));
        assert!(taps.record(true, true, 350, 600));
        assert!(!taps.record(true, false, 400, 600));
        assert!(!taps.record(true, true, 450, 600));
    }

    #[test]
    fn rejects_chords_autorepeat_and_slow_presses() {
        let mut taps = Taps::default();
        for (target, down, time) in [
            (true, true, 0),
            (true, true, 60),
            (false, true, 70),
            (true, false, 120),
            (true, true, 180),
            (true, false, 200),
            (true, true, 700),
            (true, false, 760),
        ] {
            assert!(!taps.record(target, down, time, 400));
        }
        assert!(taps.record(true, true, 800, 400));
    }
}
