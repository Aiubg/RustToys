mod gpu_spotlight;
mod highlighter;
mod input;
mod overlay;

use crate::gui_thread::{COMMAND, GuiThread, STOP, message_window, pump_messages};
use crossbeam_channel::Receiver;
use gpu_spotlight::SpotlightSurface;
use highlighter::Highlighter;
use input::{Hooks, Shake, Taps};
use overlay::Layer;
use rusttoys_core::{FindMyMouseActivation, MouseUtilitiesSettings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, KillTimer, PostQuitMessage, PostThreadMessageW, SetTimer, WM_APP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_XBUTTONDOWN,
};

const VSYNC: u32 = WM_APP + 7;

pub struct MouseUtilitiesEngine(GuiThread<Command>);

enum Command {
    Configure(MouseUtilitiesSettings),
    Key(u32, bool, u32),
    Highlighter,
    Crosshairs,
}

impl MouseUtilitiesEngine {
    pub fn start() -> std::io::Result<Self> {
        GuiThread::start("rusttoys-mouse-utils", message_window, run).map(Self)
    }

    pub fn apply_config(&self, cfg: &MouseUtilitiesSettings) {
        self.0.send(Command::Configure(cfg.clone()));
    }

    pub(crate) fn key(&self, ctrl: u32, down: bool, time: u32) {
        self.0.send(Command::Key(ctrl, down, time));
    }

    pub fn toggle_highlighter(&self) {
        self.0.send(Command::Highlighter);
    }

    pub fn toggle_crosshairs(&self) {
        self.0.send(Command::Crosshairs);
    }

    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}

/// Off-thread DWM VSync ticker so animation frames lock to the monitor's exact refresh rate
/// (60/120/144/240Hz) without ever blocking the `WH_MOUSE_LL` message thread.
struct VsyncClock {
    shared: Arc<VsyncShared>,
    handle: Option<JoinHandle<()>>,
}

struct VsyncShared {
    state: Mutex<(bool, bool)>, // (active, stop)
    cv: Condvar,
    pending: AtomicBool,
}

impl VsyncClock {
    fn start(target_tid: u32) -> Self {
        let shared = Arc::new(VsyncShared {
            state: Mutex::new((false, false)),
            cv: Condvar::new(),
            pending: AtomicBool::new(false),
        });
        let s = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("rusttoys-mouse-vsync".into())
            .spawn(move || {
                loop {
                    {
                        let mut guard = s.state.lock().unwrap();
                        while !guard.0 && !guard.1 {
                            guard = s.cv.wait(guard).unwrap();
                        }
                        if guard.1 {
                            break;
                        }
                    }
                    let flushed = unsafe { DwmFlush().is_ok() };
                    if !flushed {
                        thread::sleep(Duration::from_millis(8));
                    }
                    if !s.pending.swap(true, Ordering::AcqRel)
                        && unsafe {
                            PostThreadMessageW(target_tid, VSYNC, WPARAM(0), LPARAM(0)).is_err()
                        }
                    {
                        s.pending.store(false, Ordering::Release);
                        break;
                    }
                }
            })
            .ok();
        Self { shared, handle }
    }

    fn set_active(&self, active: bool) {
        let mut guard = self.shared.state.lock().unwrap();
        if guard.0 != active {
            guard.0 = active;
            if active {
                self.shared.cv.notify_one();
            }
        }
    }

    fn clear_pending(&self) {
        self.shared.pending.store(false, Ordering::Release);
    }
}

impl Drop for VsyncClock {
    fn drop(&mut self) {
        {
            let mut guard = self.shared.state.lock().unwrap();
            guard.0 = false;
            guard.1 = true;
            self.shared.cv.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run(hwnd: HWND, commands: Receiver<Command>) {
    let tid = unsafe { GetCurrentThreadId() };
    let vsync = VsyncClock::start(tid);
    let mut engine = Engine {
        hwnd,
        cfg: MouseUtilitiesSettings {
            find_my_mouse_enabled: false,
            ..Default::default()
        },
        ..Default::default()
    };
    pump_messages(|msg| {
        let value = msg.wParam.0 as u32;
        let param = msg.lParam.0 as u32;
        match msg.message {
            COMMAND if msg.hwnd == hwnd => {
                for command in commands.try_iter() {
                    engine.command(command, &vsync);
                }
            }
            STOP if msg.hwnd == hwnd => {
                vsync.set_active(false);
                engine.hooks = Hooks::default();
                engine.spotlight_surface.release();
                unsafe { PostQuitMessage(0) };
            }
            VSYNC => {
                vsync.clear_pending();
                engine.animate(&vsync);
            }
            WM_TIMER if msg.hwnd == hwnd && value == 1 => engine.animate(&vsync),
            id if (input::BUTTON + WM_LBUTTONDOWN..=input::BUTTON + WM_XBUTTONDOWN)
                .contains(&id)
                && msg.hwnd.is_invalid() =>
            {
                engine.button(
                    id - input::BUTTON,
                    POINT {
                        x: value as i32,
                        y: param as i32,
                    },
                    &vsync,
                );
            }
            input::MOTION => {
                if let Some(pt) = input::LATEST_POINT.take() {
                    engine.motion(pt, &vsync);
                }
            }
            input::SAMPLE if engine.shaking() && engine.shake.record(value as i32, param) => {
                engine.activate(&vsync);
            }
            _ => {}
        }
    });
    drop(vsync);
}

const ZOOM_IN: Duration = Duration::from_millis(320);
const ZOOM_OUT: Duration = Duration::from_millis(240);
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
struct DismissState {
    at: Instant,
    start_radius: f32,
    start_fade: f32,
}

fn max_screen_radius(bounds: RECT, pt: POINT) -> f32 {
    let dx = (pt.x - bounds.left).max(bounds.right - pt.x).max(0) as f32;
    let dy = (pt.y - bounds.top).max(bounds.bottom - pt.y).max(0) as f32;
    (dx * dx + dy * dy).sqrt() + 24.0
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Spotlight {
    started: Instant,
    dismissed: Option<DismissState>,
    last_radius: f32,
    last_fade: f32,
    last_pt: POINT,
    last_frame: Option<(POINT, RECT, u32, u32)>,
}

impl Spotlight {
    fn new(now: Instant, bounds: RECT, pt: POINT) -> Self {
        Self {
            started: now,
            dismissed: None,
            last_radius: max_screen_radius(bounds, pt),
            last_fade: 0.0,
            last_pt: pt,
            last_frame: None,
        }
    }

    fn dismiss(&mut self, now: Instant) {
        self.dismissed.get_or_insert(DismissState {
            at: now,
            start_radius: self.last_radius,
            start_fade: self.last_fade,
        });
    }

    /// Computes `(radius, fade, finished)` for the current timestamp:
    /// - Appear: sweeps inward from full-screen corner radius to `target_radius` (从外向内聚焦)
    /// - Dismiss: expands outward from current radius back to full-screen corner radius (从内向外散开)
    fn sample(&mut self, now: Instant, target_radius: f32, max_radius: f32) -> (f32, f32, bool) {
        if self.dismissed.is_none() && now >= self.started + TIMEOUT {
            self.dismissed = Some(DismissState {
                at: now,
                start_radius: target_radius,
                start_fade: 1.0,
            });
        }

        if let Some(d) = self.dismissed {
            let t = now
                .saturating_duration_since(d.at)
                .div_duration_f32(ZOOM_OUT)
                .clamp(0.0, 1.0);
            let expand = smoothstep(t);
            let end_radius = max_radius.max(d.start_radius);
            let radius = d.start_radius + (end_radius - d.start_radius) * expand;
            let fade = d.start_fade * (1.0 - t * t);
            self.last_radius = radius;
            self.last_fade = fade;
            (radius, fade, t >= 1.0)
        } else {
            let t = now
                .saturating_duration_since(self.started)
                .div_duration_f32(ZOOM_IN)
                .clamp(0.0, 1.0);
            let focus = 1.0 - (1.0 - t).powi(4);
            let radius = max_radius + (target_radius - max_radius) * focus;
            let fade = smoothstep((t * 1.35).min(1.0));
            self.last_radius = radius;
            self.last_fade = fade;
            (radius, fade, false)
        }
    }

    fn is_animating(&self, now: Instant) -> bool {
        self.dismissed.is_some() || now < self.started + ZOOM_IN || now >= self.started + TIMEOUT
    }

    fn draw(
        &mut self,
        cfg: &MouseUtilitiesSettings,
        pt: POINT,
        now: Instant,
        surface: &mut SpotlightSurface,
    ) -> bool {
        let bounds = input::desktop();
        let scale = crate::window::popup_monitor(pt).1;
        let target_radius = (cfg.fmm_spotlight_radius as f32 * scale).max(1.0);
        let max_radius = max_screen_radius(bounds, pt);
        let (radius, fade, finished) = self.sample(now, target_radius, max_radius);
        self.last_pt = pt;
        if finished {
            return true;
        }
        let frame = (
            pt,
            bounds,
            (radius * 4.0).round() as u32,
            (fade * 1000.0).round() as u32,
        );
        if self.last_frame != Some(frame) {
            surface.draw(
                overlay::Mask {
                    background: cfg.fmm_bg_color,
                    tint: cfg.fmm_spotlight_color,
                    radius,
                    opacity: cfg.fmm_overlay_opacity,
                },
                bounds,
                pt,
                fade,
            );
            self.last_frame = Some(frame);
        }
        false
    }
}

#[derive(Default)]
struct Engine {
    hwnd: HWND,
    hooks: Hooks,
    cfg: MouseUtilitiesSettings,
    timeout_timer: bool,
    taps: Taps,
    shake: Shake,
    spotlight: Option<Spotlight>,
    spotlight_surface: SpotlightSurface,
    highlighter: Option<Highlighter>,
    crosshairs: bool,
    strips: [Layer; 2],
}

fn cursor() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

impl Engine {
    fn command(&mut self, command: Command, vsync: &VsyncClock) {
        match command {
            Command::Key(ctrl, down, time) => return self.key(ctrl, down, time, vsync),
            Command::Configure(cfg) => {
                if !cfg.find_my_mouse_enabled || cfg.fmm_activation != self.cfg.fmm_activation {
                    self.taps = Taps::default();
                    self.shake = Shake::default();
                    self.spotlight = None;
                    if !cfg.find_my_mouse_enabled {
                        self.spotlight_surface.release();
                    } else {
                        self.spotlight_surface.hide();
                    }
                } else if let Some(spot) = &mut self.spotlight {
                    spot.last_frame = None;
                }
                if !cfg.highlighter_enabled {
                    self.highlighter = None;
                } else if self.highlighter.is_some()
                    && cfg.highlighter_mode != self.cfg.highlighter_mode
                {
                    self.highlighter = Some(Highlighter::new(cursor()));
                }
                self.crosshairs &= cfg.crosshairs_enabled;
                self.cfg = cfg;
            }
            Command::Highlighter => {
                self.highlighter = (self.cfg.highlighter_enabled && self.highlighter.is_none())
                    .then(|| Highlighter::new(cursor()));
            }
            Command::Crosshairs => {
                self.crosshairs = self.cfg.crosshairs_enabled && !self.crosshairs;
            }
        }
        let pt = cursor();
        if let Some(hl) = &mut self.highlighter {
            hl.refresh(&self.cfg, pt);
        }
        if !self.crosshairs {
            self.strips = Default::default();
        } else {
            self.draw_crosshairs(pt);
        }
        self.sync(vsync);
    }

    fn shaking(&self) -> bool {
        self.cfg.find_my_mouse_enabled
            && self.cfg.fmm_activation == FindMyMouseActivation::ShakeMouse
            && self.spotlight.is_none()
    }

    fn sync(&mut self, vsync: &VsyncClock) {
        let now = Instant::now();
        let visible = self.spotlight.is_some();
        let following = visible || self.crosshairs || self.highlighter.is_some();
        let shaking = self.shaking();
        if let Err(error) =
            self.hooks
                .sync(shaking, visible || self.highlighter.is_some(), following)
        {
            crate::show_error(error);
            return;
        }

        let spot_animating = self.spotlight.as_ref().is_some_and(|s| s.is_animating(now));
        let hl_animating = self
            .highlighter
            .as_ref()
            .is_some_and(|hl| hl.animating(&self.cfg));
        let animating = spot_animating || hl_animating;
        vsync.set_active(animating);

        // Low-frequency watchdog timer only when spotlight is resting to catch 8s auto-timeout.
        let need_timeout = visible && !spot_animating;
        if need_timeout && !self.timeout_timer {
            self.timeout_timer = unsafe { SetTimer(Some(self.hwnd), 1, 200, None) != 0 };
        } else if !need_timeout && self.timeout_timer {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), 1);
            }
            self.timeout_timer = false;
        }
    }

    fn key(&mut self, vk: u32, down: bool, time: u32, vsync: &VsyncClock) {
        if !self.cfg.find_my_mouse_enabled {
            return;
        }
        let target = match self.cfg.fmm_activation {
            FindMyMouseActivation::LeftCtrlTwice => vk == 0xA2,
            FindMyMouseActivation::RightCtrlTwice => vk == 0xA3,
            FindMyMouseActivation::ShakeMouse => false,
        };
        if self.spotlight.is_some() && down {
            // Ignore repeats while the second Ctrl is held. A new press dismisses it.
            if !target || !self.taps.held() {
                self.dismiss(vsync);
                self.taps = Taps::default();
            }
            return;
        }
        if self
            .taps
            .record(target, down, time, unsafe { GetDoubleClickTime() })
        {
            self.activate(vsync);
        }
    }

    fn activate(&mut self, vsync: &VsyncClock) {
        if self.spotlight.is_none()
            && !crate::shortcut_guide::is_foreground_app_excluded(&self.cfg.fmm_excluded_apps)
        {
            let now = Instant::now();
            let pt = cursor();
            let mut spot = Spotlight::new(now, input::desktop(), pt);
            spot.draw(&self.cfg, pt, now, &mut self.spotlight_surface);
            self.spotlight = Some(spot);
            self.sync(vsync);
        }
    }

    fn dismiss(&mut self, vsync: &VsyncClock) {
        if let Some(spot) = &mut self.spotlight {
            spot.dismiss(Instant::now());
            self.sync(vsync);
        }
    }

    fn button(&mut self, message: u32, pt: POINT, vsync: &VsyncClock) {
        let released = matches!(message, WM_LBUTTONUP | WM_RBUTTONUP);
        if !released {
            self.taps = Taps::default();
            self.dismiss(vsync);
        }
        let Some(hl) = &mut self.highlighter else {
            return;
        };
        let index = match message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 0,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 1,
            _ => return,
        };
        hl.button(&self.cfg, index, released, pt, Instant::now());
        self.sync(vsync);
    }

    fn motion(&mut self, pt: POINT, vsync: &VsyncClock) {
        if let Some(spot) = &mut self.spotlight
            && spot.draw(&self.cfg, pt, Instant::now(), &mut self.spotlight_surface)
        {
            self.spotlight = None;
            self.spotlight_surface.hide();
            self.sync(vsync);
        }
        if let Some(hl) = &mut self.highlighter {
            hl.motion(&self.cfg, pt);
            if hl.animating(&self.cfg) {
                self.sync(vsync);
            }
        }
        if self.crosshairs {
            self.draw_crosshairs(pt);
        }
    }

    fn draw_crosshairs(&mut self, pt: POINT) {
        let scale = crate::window::popup_monitor(pt).1;
        let bounds = input::desktop();
        self.strips[0].strip(&self.cfg, bounds, pt, scale, false);
        self.strips[1].strip(&self.cfg, bounds, pt, scale, true);
    }

    fn animate(&mut self, vsync: &VsyncClock) {
        let now = Instant::now();
        let mut resync = false;
        if let Some(spot) = &mut self.spotlight {
            let pt = if spot.dismissed.is_some() {
                spot.last_pt
            } else {
                cursor()
            };
            let finished = spot.draw(&self.cfg, pt, now, &mut self.spotlight_surface);
            if finished {
                self.spotlight = None;
                self.spotlight_surface.hide();
                resync = true;
            } else if self.timeout_timer == spot.is_animating(now) {
                // Transitioned between resting (timeout watchdog) and active VSync animation.
                resync = true;
            }
        }

        if let Some(hl) = &mut self.highlighter {
            hl.draw(&self.cfg, now);
            resync |= !hl.animating(&self.cfg);
        }
        if resync {
            self.sync(vsync);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_zooms_in_from_outside_and_reverses_smoothly_outward() {
        let start = Instant::now();
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let pt = POINT { x: 960, y: 540 };
        let max_r = max_screen_radius(bounds, pt);
        let target_r = 120.0;

        let mut spot = Spotlight::new(start, bounds, pt);
        let (r0, f0, done0) = spot.sample(start, target_r, max_r);
        assert!(!done0);
        assert!((r0 - max_r).abs() < 1e-3);
        assert_eq!(f0, 0.0);

        // Mid zoom-in: radius is strictly shrinking from outer screen toward target.
        let mid = start + ZOOM_IN / 2;
        let (r_mid, f_mid, done_mid) = spot.sample(mid, target_r, max_r);
        assert!(!done_mid);
        assert!(r_mid < max_r && r_mid > target_r);
        assert!(f_mid > 0.5);

        // Settled at target radius.
        let settled = start + ZOOM_IN;
        let (r_end, f_end, done_end) = spot.sample(settled, target_r, max_r);
        assert!(!done_end);
        assert!((r_end - target_r).abs() < 1e-3);
        assert!((f_end - 1.0).abs() < 1e-3);

        // Dismiss expands smoothly back outward to max_r and fades to 0.
        spot.dismiss(settled);
        let (r_d0, f_d0, done_d0) = spot.sample(settled, target_r, max_r);
        assert!(!done_d0);
        assert!((r_d0 - target_r).abs() < 1e-3);
        assert!((f_d0 - 1.0).abs() < 1e-3);

        let (r_dmid, f_dmid, done_dmid) = spot.sample(settled + ZOOM_OUT / 2, target_r, max_r);
        assert!(!done_dmid);
        assert!(r_dmid > target_r && r_dmid < max_r);
        assert!(f_dmid > 0.0 && f_dmid < 1.0);

        let (r_dfin, f_dfin, done_dfin) = spot.sample(settled + ZOOM_OUT, target_r, max_r);
        assert!(done_dfin);
        assert!((r_dfin - max_r).abs() < 1e-3);
        assert!(f_dfin.abs() < 1e-3);
    }
}
