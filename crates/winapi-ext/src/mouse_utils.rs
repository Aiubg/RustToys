mod highlighter;
mod input;
mod overlay;

use crate::gui_thread::{COMMAND, GuiThread, STOP, message_window, pump_messages};
use crossbeam_channel::Receiver;
use highlighter::Highlighter;
use input::{Hooks, Shake, Taps};
use overlay::Layer;
use rusttoys_core::{FindMyMouseActivation, MouseUtilitiesSettings};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, KillTimer, PostQuitMessage, SetTimer, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_XBUTTONDOWN,
};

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

fn run(hwnd: HWND, commands: Receiver<Command>) {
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
                    engine.command(command);
                }
            }
            STOP if msg.hwnd == hwnd => {
                engine.hooks = Hooks::default();
                unsafe { PostQuitMessage(0) };
            }
            WM_TIMER if msg.hwnd == hwnd && value == 1 => engine.animate(),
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
                );
            }
            input::MOTION => {
                if let Some(pt) = input::LATEST_POINT.take() {
                    engine.motion(pt);
                }
            }
            input::SAMPLE if engine.shaking() && engine.shake.record(value as i32, param) => {
                engine.activate();
            }
            _ => {}
        }
    });
}

const FADE: Duration = Duration::from_millis(160);
const TIMEOUT: Duration = Duration::from_secs(8);

struct Spotlight {
    started: Instant,
    dismissed: Option<Instant>,
    layer: Layer,
    last_frame: Option<(POINT, RECT, f32, f32)>,
}

impl Spotlight {
    fn intensity(&self, now: Instant) -> f32 {
        let end = self.dismissed.unwrap_or(self.started + TIMEOUT);
        let peak = end
            .min(now)
            .duration_since(self.started)
            .div_duration_f32(FADE)
            .min(1.0);
        peak * (1.0 - now.saturating_duration_since(end).div_duration_f32(FADE)).max(0.0)
    }

    fn draw(&mut self, cfg: &MouseUtilitiesSettings, fade: f32) {
        let pt = cursor();
        let bounds = input::desktop();
        let scale = crate::window::popup_monitor(pt).1;
        let frame = (pt, bounds, scale, fade);
        if self.last_frame != Some(frame) {
            self.layer.spotlight(
                overlay::Mask {
                    background: cfg.fmm_bg_color,
                    tint: cfg.fmm_spotlight_color,
                    radius: cfg.fmm_spotlight_radius as f32 * scale,
                    opacity: cfg.fmm_overlay_opacity,
                },
                bounds,
                pt,
                fade,
            );
            self.last_frame = Some(frame);
        }
    }
}

#[derive(Default)]
struct Engine {
    hwnd: HWND,
    hooks: Hooks,
    cfg: MouseUtilitiesSettings,
    timer: bool,
    taps: Taps,
    shake: Shake,
    spotlight: Option<Spotlight>,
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
    fn command(&mut self, command: Command) {
        match command {
            Command::Key(ctrl, down, time) => return self.key(ctrl, down, time),
            Command::Configure(cfg) => {
                if !cfg.find_my_mouse_enabled || cfg.fmm_activation != self.cfg.fmm_activation {
                    self.taps = Taps::default();
                    self.shake = Shake::default();
                    self.spotlight = None;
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
        self.sync();
    }

    fn shaking(&self) -> bool {
        self.cfg.find_my_mouse_enabled
            && self.cfg.fmm_activation == FindMyMouseActivation::ShakeMouse
            && self.spotlight.is_none()
    }

    fn sync(&mut self) {
        let visible = self.spotlight.is_some();
        let following = self.crosshairs || self.highlighter.is_some();
        let shaking = self.shaking();
        if let Err(error) =
            self.hooks
                .sync(shaking, visible || self.highlighter.is_some(), following)
        {
            crate::show_error(error);
            return;
        }

        // Pointer tracking is event driven. Only fades and the spotlight need a clock.
        let animate = visible
            || self
                .highlighter
                .as_ref()
                .is_some_and(|hl| hl.animating(&self.cfg));
        if animate && !self.timer {
            self.timer = unsafe { SetTimer(Some(self.hwnd), 1, 16, None) != 0 };
            if !self.timer {
                crate::show_error("Cannot start mouse effects timer");
            }
        } else if !animate && self.timer {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), 1);
            }
            self.timer = false;
        }
    }

    fn key(&mut self, vk: u32, down: bool, time: u32) {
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
                self.dismiss();
                self.taps = Taps::default();
            }
            return;
        }
        if self
            .taps
            .record(target, down, time, unsafe { GetDoubleClickTime() })
        {
            self.activate();
        }
    }

    fn activate(&mut self) {
        if self.spotlight.is_none()
            && !crate::shortcut_guide::is_foreground_app_excluded(&self.cfg.fmm_excluded_apps)
        {
            self.spotlight = Some(Spotlight {
                started: Instant::now(),
                dismissed: None,
                layer: Layer::default(),
                last_frame: None,
            });
            self.sync();
        }
    }

    fn dismiss(&mut self) {
        if let Some(spot) = &mut self.spotlight {
            spot.dismissed.get_or_insert_with(Instant::now);
        }
    }

    fn button(&mut self, message: u32, pt: POINT) {
        let released = matches!(message, WM_LBUTTONUP | WM_RBUTTONUP);
        if !released {
            self.taps = Taps::default();
            self.dismiss();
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
        self.sync();
    }

    fn motion(&mut self, pt: POINT) {
        if let Some(hl) = &mut self.highlighter {
            hl.motion(&self.cfg, pt);
            if !self.timer && hl.animating(&self.cfg) {
                self.sync();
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

    fn animate(&mut self) {
        let now = Instant::now();
        let mut finished = false;
        if let Some(spot) = &mut self.spotlight {
            let fade = spot.intensity(now);
            if fade <= 0.0 && now > spot.started {
                self.spotlight = None;
                finished = true;
            } else {
                spot.draw(&self.cfg, fade);
            }
        }

        if let Some(hl) = &mut self.highlighter {
            hl.draw(&self.cfg, now);
            finished |= !hl.animating(&self.cfg) && self.spotlight.is_none();
        }
        if finished {
            self.sync();
        }
    }
}
