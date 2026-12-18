use crate::{apply_win11_chrome, rgb_to_slint, slint_hwnd};
use rusttoys_core::ScreenRulerSettings;
use rusttoys_ui::{I18n, RulerMark, RulerWindow, Theme};
use rusttoys_winapi::{
    clipboard::copy_text_to_clipboard,
    screen::{self, Display},
};
use slint::winit_030::{
    EventResult, WinitWindowAccessor,
    winit::{
        event::{ElementState, WindowEvent},
        keyboard::{KeyCode, PhysicalKey},
        platform::windows::WindowExtWindows,
    },
};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, PhysicalPosition, PhysicalSize, Rgba8Pixel,
    SharedPixelBuffer, Timer, TimerMode, VecModel,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

thread_local! {
    // Slint invokes the global window attributes hook during adapter creation.
    pub(crate) static CREATING_OVERLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

const INITIAL_TOLERANCE: u8 = 30;

struct Session {
    tolerance: u8,
    cfg: ScreenRulerSettings,
    en: bool,
    dark: bool,
    surfaces: Vec<Surface>,
    prepare_timer: Timer,
    creation_hook: Option<screen::OverlayCreationHook>,
}
struct Surface {
    view: RulerWindow,
    display: Display,
    frame: Option<SharedPixelBuffer<Rgba8Pixel>>,
    origin: Option<(i32, i32)>,
    cursor: Option<(i32, i32)>,
    pins: Rc<VecModel<RulerMark>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[derive(Clone, Copy)]
enum LabelStyle {
    Clipboard,
    English,
    Chinese,
}

impl Bounds {
    fn between((x, y): (i32, i32), (u, v): (i32, i32)) -> Self {
        Self {
            left: x.min(u),
            right: x.max(u),
            top: y.min(v),
            bottom: y.max(v),
        }
    }

    fn label(self, mode: u8, unit: u8, d: Display, style: LabelStyle) -> String {
        let (w, h) = (self.right - self.left + 1, self.bottom - self.top + 1);
        let format_pair = |x: String, y: String| match mode {
            3 => x,
            4 => y,
            _ => format!("{x} × {y}"),
        };
        let units = match style {
            LabelStyle::Chinese => ["像素", "英寸", "厘米", "毫米", "DIP"],
            _ => ["px", "in", "cm", "mm", "DIP"],
        };
        let base = format!("{} {}", format_pair(w.to_string(), h.to_string()), units[0]);
        let factor = match unit {
            1 => 1.0 / d.raw_dpi,
            2 => 2.54 / d.raw_dpi,
            3 => 25.4 / d.raw_dpi,
            4 => 1.0 / d.scale,
            _ => return base,
        };
        let convert = |n: i32| {
            let value = format!("{:.2}", n as f32 * factor);
            match style {
                LabelStyle::Clipboard => value,
                _ => value.trim_end_matches('0').trim_end_matches('.').to_owned(),
            }
        };
        let separator = if matches!(style, LabelStyle::Clipboard) {
            "  "
        } else if matches!(mode, 3 | 4) {
            " "
        } else {
            "\n"
        };
        format!(
            "{base}{separator}({} {})",
            format_pair(convert(w), convert(h)),
            units[unit as usize]
        )
    }
}

// Scan just the row and/or column through the pointer. Channel order doesn't
// affect the distance, so both axes use the same scan.
fn scan_axis(
    len: i32,
    pos: i32,
    per_channel: bool,
    tolerance: u8,
    at: impl Fn(i32) -> [u8; 3],
) -> (i32, i32) {
    let seed = at(pos);
    let scan = |step: i32| {
        let mut i = pos;
        while (0..len).contains(&(i + step)) {
            let c = at(i + step);
            let a = c[0].abs_diff(seed[0]);
            let b = c[1].abs_diff(seed[1]);
            let d = c[2].abs_diff(seed[2]);
            let outside = if per_channel {
                a.max(b).max(d) > tolerance
            } else {
                a as u16 + b as u16 + d as u16 > tolerance as u16
            };
            if outside {
                break;
            }
            i += step;
        }
        i
    };
    (scan(-1), scan(1))
}

fn edges(
    image: &SharedPixelBuffer<Rgba8Pixel>,
    (x, y): (i32, i32),
    cfg: &ScreenRulerSettings,
    tolerance: u8,
) -> Bounds {
    let (w, h) = (image.width() as i32, image.height() as i32);
    let data = image.as_slice();
    let at = |u, v| {
        let c: Rgba8Pixel = data[(v * w + u) as usize];
        [c.r, c.g, c.b]
    };
    let mut r = Bounds::between((x, y), (x, y));
    if cfg.mode != 4 {
        (r.left, r.right) = scan_axis(w, x, cfg.per_channel, tolerance, |u| at(u, y));
    }
    if cfg.mode != 3 {
        (r.top, r.bottom) = scan_axis(h, y, cfg.per_channel, tolerance, |v| at(x, v));
    }
    r
}

impl Surface {
    fn capture(&mut self) {
        let d = self.display;
        let mut frame = SharedPixelBuffer::<Rgba8Pixel>::new(d.width, d.height);
        frame.make_mut_bytes().copy_from_slice(&d.capture_rgba());
        self.view
            .set_desktop(Image::from_rgba8_premultiplied(frame.clone()));
        self.frame = Some(frame);
    }

    fn measure(&self, cfg: &ScreenRulerSettings, tolerance: u8) -> Option<Bounds> {
        let (x, y) = self.cursor?;
        let b = if cfg.mode == 1 {
            Bounds::between(self.origin?, (x, y))
        } else {
            edges(self.frame.as_ref()?, (x, y), cfg, tolerance)
        };
        let scale = self.view.window().scale_factor();
        let logical = |v: i32| v as f32 / scale;
        self.view.set_current(RulerMark {
            left: logical(b.left),
            top: logical(b.top),
            w: logical(b.right - b.left + 1),
            h: logical(b.bottom - b.top + 1),
            cx: logical(x),
            cy: logical(y),
            mode: cfg.mode as i32,
            label: b
                .label(
                    cfg.mode,
                    cfg.units,
                    self.display,
                    if self.view.global::<I18n>().get_en() {
                        LabelStyle::English
                    } else {
                        LabelStyle::Chinese
                    },
                )
                .into(),
        });
        self.view.set_measuring(true);
        Some(b)
    }
}

fn pointer(index: usize, kind: i32, x: f32, y: f32) {
    ACTIVE.with_borrow_mut(|slot| {
        let Some(s) = slot else { return };
        if s.cfg.mode == 0 {
            return;
        }
        let Some(surface) = s.surfaces.get_mut(index) else {
            return;
        };
        let d = surface.display;
        let scale = surface.view.window().scale_factor();
        let point = (
            ((x * scale).round() as i32).clamp(0, d.width as i32 - 1),
            ((y * scale).round() as i32).clamp(0, d.height as i32 - 1),
        );
        surface.cursor = Some(point);
        if kind == 1 {
            surface.origin = Some(point);
        }
        let Some(bounds) = surface.measure(&s.cfg, s.tolerance) else {
            return;
        };
        if kind == 2 && surface.origin.take().is_some() {
            let _ = copy_text_to_clipboard(&bounds.label(
                s.cfg.mode,
                s.cfg.units,
                d,
                LabelStyle::Clipboard,
            ));
            if screen::ruler_modifiers().1 {
                surface.pins.push(surface.view.get_current());
                surface.view.set_measuring(false);
                surface.cursor = None;
            } else {
                select(-1);
            }
        }
    });
}

fn wheel(delta: i32) {
    ACTIVE.with_borrow_mut(|slot| {
        let Some(s) = slot else { return };
        if s.cfg.mode < 2 {
            return;
        }
        s.tolerance = (s.tolerance as i32 + delta).clamp(0, 255) as u8;
        for a in &mut s.surfaces {
            a.measure(&s.cfg, s.tolerance);
        }
    });
}

fn wire(view: &RulerWindow, index: usize) {
    view.on_select_tool(select);
    view.on_pointer(move |kind, x, y| pointer(index, kind, x, y));
    view.on_wheel(wheel);
    let weak = view.as_weak();
    view.on_drag_bar(move || {
        if let Some(v) = weak.upgrade() {
            let _ = v.window().with_winit_window(|w| w.drag_window());
        }
    });
    view.window().on_close_requested(|| {
        select(-1);
        CloseRequestResponse::KeepWindowShown
    });
    view.window().on_winit_window_event(move |_, ev| {
        if let WindowEvent::CursorLeft { .. } = ev {
            ACTIVE.with(|state| {
                if let Ok(mut slot) = state.try_borrow_mut()
                    && let Some(a) = slot.as_mut().and_then(|s| s.surfaces.get_mut(index))
                    && a.origin.is_none()
                {
                    a.cursor = None;
                    a.view.set_measuring(false);
                }
            });
        }
        if let WindowEvent::KeyboardInput { event, .. } = ev
            && event.state == ElementState::Pressed
            && !event.repeat
            && let PhysicalKey::Code(key) = event.physical_key
        {
            if key == KeyCode::Escape {
                select(-1);
                return EventResult::PreventDefault;
            }
            if screen::ruler_modifiers().0 {
                let mode = match key {
                    KeyCode::Digit1 => 1,
                    KeyCode::Digit2 => 2,
                    KeyCode::Digit3 => 3,
                    KeyCode::Digit4 => 4,
                    _ => return EventResult::Propagate,
                };
                select(mode);
                return EventResult::PreventDefault;
            }
        }
        EventResult::Propagate
    });
}

impl Session {
    fn open(&mut self) {
        let cursor = screen::get_cursor_pos();
        let mut displays = screen::displays();
        displays.sort_by_key(|d| !d.contains(cursor));
        let toolbar = self.cfg.mode == 0;
        if toolbar {
            displays.truncate(1);
        }
        if displays.is_empty() {
            select(-1);
            return;
        }
        if !toolbar {
            self.creation_hook = screen::OverlayCreationHook::install();
        }
        for d in displays {
            CREATING_OVERLAY.set(!toolbar);
            let view = RulerWindow::new();
            if let Ok(v) = &view {
                // Force lazy adapter initialization while the hook is scoped.
                let _ = v.window();
            }
            CREATING_OVERLAY.set(false);
            let Ok(v) = view else {
                select(-1);
                return;
            };
            v.global::<Theme>().invoke_apply_dark(self.dark);
            v.global::<I18n>().set_en(self.en);
            v.set_mode(self.cfg.mode as i32);
            v.set_ink(rgb_to_slint(self.cfg.line_color));
            v.set_feet(self.cfg.feet);
            v.set_stroke(1. / d.scale);
            let pins = Rc::new(VecModel::default());
            v.set_pinned(pins.clone().into());
            wire(&v, self.surfaces.len());
            let mut a = Surface {
                display: d,
                view: v,
                frame: None,
                cursor: None,
                origin: None,
                pins,
            };
            if !toolbar {
                a.capture();
            }
            self.surfaces.push(a);
        }
        // Capture every display before showing the first overlay.
        for a in self.surfaces.iter_mut().rev() {
            let d = a.display;
            let (width, height, x, y) = if toolbar {
                let w = (a.view.get_bar_width() * d.scale).round() as u32;
                (
                    w,
                    (a.view.get_bar_height() * d.scale).round() as u32,
                    d.x + (d.width as i32 - w as i32) / 2,
                    d.y + (16. * d.scale) as i32,
                )
            } else {
                (d.width, d.height, d.x, d.y)
            };
            let window = a.view.window();
            let pos = PhysicalPosition::new(x, y);
            let size = PhysicalSize::new(width, height);
            window.set_position(pos);
            window.set_size(size);
            if a.view.show().is_err() {
                select(-1);
                return;
            }
        }
        // Winit may defer native window creation until the next event loop turn.
        let mut attempts = 0;
        self.prepare_timer
            .start(TimerMode::Repeated, Duration::from_millis(25), move || {
                ACTIVE.with_borrow_mut(|slot| {
                    let Some(s) = slot else { return };
                    if s.surfaces
                        .iter()
                        .any(|a| slint_hwnd(a.view.window()).is_none())
                    {
                        attempts += 1;
                        if attempts >= 40 {
                            select(-1);
                        }
                        return;
                    }
                    s.prepare_timer.stop();
                    s.prepare();
                });
            });
    }

    fn prepare(&mut self) {
        self.creation_hook = None;
        let toolbar = self.cfg.mode == 0;
        for a in &mut self.surfaces {
            let window = a.view.window();
            let _ = window.with_winit_window(|w| {
                w.set_skip_taskbar(true);
                w.set_undecorated_shadow(toolbar);
            });
            if toolbar {
                apply_win11_chrome(window, true);
            } else if let Some(hwnd) = slint_hwnd(window) {
                screen::prepare_measurement_window(hwnd);
                let d = a.display;
                window.set_size(PhysicalSize::new(d.width, d.height));
                window.set_position(PhysicalPosition::new(d.x, d.y));
            }
            a.view.set_stroke(1. / window.scale_factor());
        }
        if let Some(a) = self.surfaces.first() {
            let _ = a.view.window().with_winit_window(|w| w.focus_window());
        }
    }
    fn hide(&mut self) {
        self.prepare_timer.stop();
        for a in self.surfaces.drain(..) {
            let _ = a.view.hide();
        }
    }
}

// Defer changes until the pointer/key event has finished dispatching.
fn select(mode: i32) {
    Timer::single_shot(Duration::ZERO, move || {
        ACTIVE.with_borrow_mut(|slot| {
            let Some(s) = slot else { return };
            if mode < 0 {
                s.hide();
                *slot = None;
                return;
            }
            if s.cfg.mode == 0 {
                s.cfg.mode = mode as u8;
                // Keep the toolbar visible through the transition without
                // baking it into the captured desktop.
                if s.surfaces
                    .first()
                    .and_then(|a| slint_hwnd(a.view.window()))
                    .is_some_and(screen::exclude_toolbar_from_capture)
                {
                    s.prepare_timer.stop();
                    let toolbar = std::mem::take(&mut s.surfaces);
                    s.open();
                    Timer::single_shot(Duration::from_millis(50), move || {
                        for a in toolbar {
                            let _ = a.view.hide();
                        }
                    });
                    return;
                }
                s.hide();
                // Allow the compositor to remove the toolbar from the snapshot.
                Timer::single_shot(Duration::from_millis(65), || {
                    ACTIVE.with_borrow_mut(|slot| {
                        if let Some(s) = slot
                            && s.surfaces.is_empty()
                        {
                            s.open();
                        }
                    });
                });
            } else {
                s.cfg.mode = mode as u8;
                for a in &mut s.surfaces {
                    a.view.set_mode(mode);
                    a.origin = None;
                    a.view.set_measuring(false);
                    a.measure(&s.cfg, s.tolerance);
                }
            }
        });
    });
}

pub fn toggle(mut cfg: ScreenRulerSettings, en: bool, dark: bool) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(mut existing) = slot.take() {
            existing.hide();
            return;
        }
        if !cfg.enabled {
            return;
        }
        cfg.mode = cfg.mode.min(4);
        let mut s = Session {
            tolerance: INITIAL_TOLERANCE,
            cfg,
            en,
            dark,
            surfaces: Vec::new(),
            prepare_timer: Timer::default(),
            creation_hook: None,
        };
        s.open();
        *slot = Some(s);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scans_from_seed_and_respects_channel_tolerance() {
        let mut frame = SharedPixelBuffer::<Rgba8Pixel>::new(5, 3);
        let px = frame.make_mut_slice();
        for (i, n) in [40, 20, 0, 10, 20].into_iter().enumerate() {
            px[5 + i] = Rgba8Pixel::new(n, n, n, 255);
        }
        let mut cfg = ScreenRulerSettings {
            mode: 2,
            ..Default::default()
        };
        assert_eq!(
            edges(&frame, (2, 1), &cfg, INITIAL_TOLERANCE),
            Bounds::between((2, 0), (3, 2))
        );
        cfg.per_channel = true;
        assert_eq!(
            edges(&frame, (2, 1), &cfg, INITIAL_TOLERANCE),
            Bounds::between((1, 0), (4, 2))
        );
        assert_eq!(
            edges(&frame, (0, 1), &cfg, 0),
            Bounds::between((0, 1), (0, 1))
        );
    }
    #[test]
    fn reverse_drag_is_inclusive_and_dip_scales() {
        let d = Display {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.25,
            raw_dpi: 100.0,
        };
        let b = Bounds::between((99, 49), (0, 0));
        assert_eq!(
            b.label(1, 3, d, LabelStyle::Chinese),
            "100 × 50 像素\n(25.4 × 12.7 毫米)"
        );
        assert_eq!(b.label(3, 0, d, LabelStyle::Chinese), "100 像素");
        assert_eq!(
            b.label(3, 3, d, LabelStyle::Chinese),
            "100 像素 (25.4 毫米)"
        );
        assert_eq!(b.label(4, 2, d, LabelStyle::English), "50 px (1.27 cm)");
        assert_eq!(
            b.label(1, 4, d, LabelStyle::Clipboard),
            "100 × 50 px  (80.00 × 40.00 DIP)"
        );
        assert_eq!(b.label(3, 1, d, LabelStyle::Clipboard), "100 px  (1.00 in)");
        assert_eq!(b.label(4, 0, d, LabelStyle::Clipboard), "50 px");
    }
}
