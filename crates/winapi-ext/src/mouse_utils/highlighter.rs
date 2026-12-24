use super::gpu_spotlight::SpotlightSurface;
use super::overlay::{Layer, Mask};
use crate::window::popup_monitor;
use rusttoys_core::{HighlightMode, MouseUtilitiesSettings as Settings};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;

const HOLD_DELAY: Duration = Duration::from_millis(100);
const PRESS_TIME: Duration = Duration::from_millis(120);
// Bound the number of simultaneous layered windows during rapid clicking.
const MAX_TRAILS: usize = 8;

struct Press {
    time: Instant,
    origin: POINT,
    layer: Layer,
}

struct Trail {
    time: Instant,
    pt: POINT,
    button: usize,
    layer: Layer,
}

#[derive(Default)]
pub(super) struct Highlighter {
    pointer: POINT,
    pressed: [Option<Press>; 2],
    trails: Vec<Trail>,
    background: Layer,
    spotlight: SpotlightSurface,
    // Current spotlight aperture, starting value and transition time.
    aperture: f32,
    transition: Option<(f32, Instant)>,
    dirty: bool,
}

fn phase(elapsed: Duration, delay: u32, duration: u32) -> f32 {
    let delay = Duration::from_millis(delay.into());
    if elapsed < delay {
        return 0.;
    }
    if duration == 0 {
        return 1.;
    }
    (elapsed - delay)
        .div_duration_f32(Duration::from_millis(duration.into()))
        .min(1.)
}

impl Highlighter {
    pub(super) fn new(pt: POINT) -> Self {
        Self {
            pointer: pt,
            aperture: 1.,
            dirty: true,
            ..Self::default()
        }
    }

    pub(super) fn refresh(&mut self, cfg: &Settings, pt: POINT) {
        self.pointer = pt;
        self.dirty = true;
        self.draw(cfg, Instant::now());
    }

    fn held(&self) -> bool {
        self.pressed.iter().any(Option::is_some)
    }

    pub(super) fn button(
        &mut self,
        cfg: &Settings,
        button: usize,
        released: bool,
        pt: POINT,
        now: Instant,
    ) {
        self.pointer = pt;
        let was_held = self.held();
        if released {
            let Some(press) = self.pressed[button].take() else {
                return;
            };
            if cfg.highlighter_mode != HighlightMode::Spotlight {
                if self.trails.len() == MAX_TRAILS {
                    self.trails.remove(0);
                }
                let circle = cfg.highlighter_mode == HighlightMode::Circle;
                self.trails.push(Trail {
                    time: now,
                    pt: if circle || cfg.ripple_drag {
                        pt
                    } else {
                        press.origin
                    },
                    button,
                    layer: if circle {
                        press.layer
                    } else {
                        Layer::default()
                    },
                });
            }
        } else {
            self.pressed[button] = Some(Press {
                time: now,
                origin: pt,
                layer: Layer::default(),
            });
        }
        if cfg.highlighter_mode == HighlightMode::Spotlight && self.held() != was_held {
            self.transition = Some((self.aperture, now));
        }
        self.dirty = true;
        self.draw(cfg, now);
    }

    pub(super) fn motion(&mut self, cfg: &Settings, pt: POINT) {
        self.pointer = pt;
        if cfg.highlighter_mode == HighlightMode::Spotlight
            || self.held()
            || (cfg.highlighter_mode == HighlightMode::Circle && cfg.highlighter_always_opacity > 0)
        {
            self.draw_pointer(cfg, Instant::now());
            self.dirty = false;
        }
    }

    pub(super) fn animating(&self, cfg: &Settings) -> bool {
        self.dirty
            || self.transition.is_some()
            || !self.trails.is_empty()
            || (cfg.highlighter_mode == HighlightMode::Ripple
                && self.pressed.iter().flatten().any(|p| !p.layer.visible()))
    }

    fn draw_pointer(&mut self, cfg: &Settings, now: Instant) {
        let pt = self.pointer;
        let scale = popup_monitor(pt).1;
        let radius = cfg.highlighter_radius as f32 * scale;
        let held = self.held();
        match cfg.highlighter_mode {
            HighlightMode::Spotlight => {
                if let Some((start, time)) = self.transition {
                    let (progress, target) = if held {
                        (
                            now.duration_since(time)
                                .div_duration_f32(PRESS_TIME)
                                .min(1.),
                            0.85,
                        )
                    } else {
                        (
                            phase(
                                now.duration_since(time),
                                cfg.highlighter_delay_ms,
                                cfg.highlighter_fade_ms,
                            ),
                            1.,
                        )
                    };
                    if progress == 0. && !self.dirty {
                        return;
                    }
                    self.aperture = start + (target - start) * (1. - (1. - progress).powi(3));
                    if progress >= 1. {
                        self.transition = None;
                    }
                }
                let mask = Mask {
                    background: cfg.highlighter_always_color,
                    tint: cfg.highlighter_always_color,
                    radius: radius * self.aperture,
                    opacity: cfg.highlighter_opacity,
                };
                self.background.hide();
                self.spotlight.draw(mask, super::input::desktop(), pt, 1.);
                return;
            }
            HighlightMode::Circle if !held && cfg.highlighter_always_opacity > 0 => {
                self.spotlight.hide();
                self.background.highlight(
                    cfg.highlighter_always_color,
                    pt,
                    radius,
                    cfg.highlighter_always_opacity,
                    1.,
                );
            }
            _ => {
                self.spotlight.hide();
                self.background.hide();
            }
        }
        for (button, press) in self.pressed.iter_mut().enumerate() {
            let Some(press) = press else { continue };
            if cfg.highlighter_mode == HighlightMode::Circle {
                let color = [cfg.highlighter_left_color, cfg.highlighter_right_color][button];
                press
                    .layer
                    .highlight(color, pt, radius, cfg.highlighter_opacity, 1.);
            } else if now.duration_since(press.time) >= HOLD_DELAY {
                let center = if cfg.ripple_drag { pt } else { press.origin };
                press
                    .layer
                    .ripple(cfg, button, center, popup_monitor(center).1, None);
            }
        }
    }

    pub(super) fn draw(&mut self, cfg: &Settings, now: Instant) {
        if self.dirty
            || self.transition.is_some()
            || (cfg.highlighter_mode == HighlightMode::Ripple && self.held())
        {
            self.draw_pointer(cfg, now);
            self.dirty = false;
        }
        self.trails.retain_mut(|trail| {
            let elapsed = now.duration_since(trail.time);
            let circle = cfg.highlighter_mode == HighlightMode::Circle;
            let t = if circle {
                phase(elapsed, cfg.highlighter_delay_ms, cfg.highlighter_fade_ms)
            } else {
                phase(elapsed, 0, cfg.ripple_duration_ms)
            };
            if t >= 1. {
                return false;
            }
            if circle && t == 0. && elapsed > Duration::ZERO && trail.layer.visible() {
                return true;
            }
            let scale = popup_monitor(trail.pt).1;
            if circle {
                let color = [cfg.highlighter_left_color, cfg.highlighter_right_color][trail.button];
                trail.layer.highlight(
                    color,
                    trail.pt,
                    cfg.highlighter_radius as f32 * scale,
                    cfg.highlighter_opacity,
                    1. - t,
                );
            } else {
                trail
                    .layer
                    .ripple(cfg, trail.button, trail.pt, scale, Some(t));
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delay_then_fade_including_zero_duration() {
        assert_eq!(phase(Duration::from_millis(399), 400, 400), 0.);
        assert_eq!(phase(Duration::from_millis(600), 400, 400), 0.5);
        assert_eq!(phase(Duration::from_millis(800), 400, 400), 1.);
        assert_eq!(phase(Duration::from_millis(399), 400, 0), 0.);
        assert_eq!(phase(Duration::from_millis(400), 400, 0), 1.);
    }
}
