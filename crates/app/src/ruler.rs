use crate::{apply_theme, apply_win11_chrome, rgb_to_slint, slint_hwnd, sync_window_dark_frame};
use rusttoys_core::ScreenRulerSettings;
use rusttoys_ui::{I18n, RulerMark, RulerToolbarWindow, RulerWindow, Theme};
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
    SharedPixelBuffer, Timer, VecModel, Window,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

thread_local! {
    // Slint invokes the global window attributes hook during adapter creation.
    pub(crate) static CREATING_OVERLAY: Cell<Option<(i32, i32, u32, u32)>> = const { Cell::new(None) };
    static NEXT_SESSION_ID: Cell<u64> = const { Cell::new(1) };
    static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

const INITIAL_TOLERANCE: u8 = 30;

struct Session {
    id: u64,
    overlay_gen: u64,
    tolerance: u8,
    cfg: ScreenRulerSettings,
    en: bool,
    dark: bool,
    toolbar: RulerToolbarWindow,
    toolbar_excluded: bool,
    surfaces: Vec<Surface>,
}

struct Surface {
    view: RulerWindow,
    display: Display,
    frame: SharedPixelBuffer<Rgba8Pixel>,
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
    fn measure(&self, cfg: &ScreenRulerSettings, tolerance: u8) -> Option<Bounds> {
        let (x, y) = self.cursor?;
        let b = if cfg.mode == 1 {
            Bounds::between(self.origin?, (x, y))
        } else {
            edges(&self.frame, (x, y), cfg, tolerance)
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
        if kind == 3 {
            select(0);
            return;
        }
        let Some(surface) = s.surfaces.get_mut(index) else {
            return;
        };
        if surface.origin.is_none() && (kind == 2 || kind == 0 && s.cfg.mode == 1) {
            return;
        }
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
            if let Err(error) = copy_text_to_clipboard(&bounds.label(
                s.cfg.mode,
                s.cfg.units,
                d,
                LabelStyle::Clipboard,
            )) {
                report_failure(error);
                return;
            }
            if screen::ruler_modifiers().1 {
                surface.pins.push(surface.view.get_current());
                surface.view.set_measuring(false);
                surface.cursor = None;
            } else {
                select(0);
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

fn wire(window: &Window, index: Option<usize>) {
    window.on_close_requested(|| {
        select(-1);
        CloseRequestResponse::KeepWindowShown
    });
    window.on_winit_window_event(move |_, ev| {
        if let Some(index) = index {
            match ev {
                WindowEvent::CursorLeft { .. } => ACTIVE.with(|state| {
                    if let Ok(mut slot) = state.try_borrow_mut()
                        && let Some(s) = slot.as_mut()
                        && let Some(surface) = s.surfaces.get_mut(index)
                        && surface.origin.is_none()
                    {
                        surface.cursor = None;
                        if s.cfg.mode >= 2 {
                            surface.view.set_measuring(false);
                        }
                    }
                }),
                WindowEvent::Focused(true)
                | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } => ACTIVE.with(|state| {
                    if let Ok(slot) = state.try_borrow()
                        && let Some(s) = slot.as_ref()
                        && s.surfaces.len() > 1
                        && let Some(hwnd) = slint_hwnd(s.toolbar.window())
                    {
                        screen::keep_toolbar_above(hwnd, None);
                    }
                }),
                _ => {}
            }
        }
        if let WindowEvent::KeyboardInput { event, .. } = ev
            && event.state == ElementState::Pressed
            && !event.repeat
            && let PhysicalKey::Code(key) = event.physical_key
        {
            if key == KeyCode::Escape {
                ACTIVE.with_borrow(|slot| {
                    if let Some(s) = slot
                        && (s.cfg.mode > 0 || !s.surfaces.is_empty())
                    {
                        select(0);
                    }
                });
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
    fn open(
        cfg: ScreenRulerSettings,
        en: bool,
        dark: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let cursor = screen::get_cursor_pos()?;
        let d = screen::displays()
            .into_iter()
            .max_by_key(|d| d.contains(cursor))
            .ok_or("No display available")?;
        let id = NEXT_SESSION_ID.get();
        NEXT_SESSION_ID.set(id.wrapping_add(1));

        let toolbar = RulerToolbarWindow::new()?;
        apply_theme(toolbar.global::<Theme>(), dark);
        toolbar.global::<I18n>().set_en(en);
        toolbar.set_mode(cfg.mode.into());
        toolbar.on_select_tool(select);
        wire(toolbar.window(), None);
        let weak = toolbar.as_weak();
        toolbar.on_drag_bar(move || {
            if let Some(toolbar) = weak.upgrade() {
                let _ = toolbar.window().with_winit_window(|w| w.drag_window());
            }
        });
        let w = (214.0 * d.scale).round() as u32;
        toolbar.window().set_position(PhysicalPosition::new(
            d.x + (d.width as i32 - w as i32) / 2,
            d.y + (16.0 * d.scale).round() as i32,
        ));

        let bar = toolbar.clone_strong();
        slint::spawn_local(async move {
            let window = bar.window();
            let native = window.winit_window().await;
            let alive = ACTIVE.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.id == id));
            if !alive {
                return;
            }
            let native = match native {
                Ok(w) => w,
                Err(error) => return report_failure(error),
            };
            native.set_skip_taskbar(true);
            apply_win11_chrome(window, false);
            sync_window_dark_frame(window, dark);
            let excluded = slint_hwnd(window).is_some_and(screen::exclude_toolbar_from_capture);
            if let Err(error) = bar.show() {
                report_failure(error);
                return;
            }
            ACTIVE.with_borrow_mut(|slot| {
                if let Some(s) = slot
                    && s.id == id
                {
                    s.toolbar_excluded = excluded;
                    if s.cfg.mode > 0 {
                        if let Err(error) = s.open_overlays() {
                            report_failure(error);
                        }
                    } else {
                        native.focus_window();
                    }
                }
            });
        })?;
        Ok(Self {
            id,
            overlay_gen: 0,
            tolerance: INITIAL_TOLERANCE,
            cfg,
            en,
            dark,
            toolbar,
            toolbar_excluded: false,
            surfaces: Vec::new(),
        })
    }

    fn open_overlays(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.overlay_gen = self.overlay_gen.wrapping_add(1);
        let generation = self.overlay_gen;
        let window = self.toolbar.window();
        let pos = window.position();
        let size = window.size();
        let center = (
            pos.x + size.width as i32 / 2,
            pos.y + size.height as i32 / 2,
        );
        let mut displays = screen::displays();
        if displays.is_empty() {
            return Err("No display available".into());
        }
        displays.sort_by_key(|d| d.contains(center));

        if !self.toolbar_excluded {
            self.toolbar.hide()?;
        }
        screen::flush_compositor();
        let hook = screen::OverlayCreationHook::install();
        let mut views = Vec::new();
        for d in displays {
            CREATING_OVERLAY.set(Some((d.x, d.y, d.width, d.height)));
            let view = RulerWindow::new().inspect(|view| {
                // Slint computes the initial logical geometry before Winit reports the DPI.
                let window = view.window();
                window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: d.scale,
                });
                window.set_size(PhysicalSize::new(d.width, d.height));
            });
            CREATING_OVERLAY.set(None);
            let view = view?;
            apply_theme(view.global::<Theme>(), self.dark);
            view.global::<I18n>().set_en(self.en);
            view.set_mode(self.cfg.mode.into());
            view.set_ink(rgb_to_slint(self.cfg.line_color));
            view.set_feet(self.cfg.feet);
            view.set_stroke(1. / d.scale);
            let pins = Rc::new(VecModel::default());
            view.set_pinned(pins.clone().into());
            let index = self.surfaces.len();
            wire(view.window(), Some(index));
            view.on_pointer(move |kind, x, y| pointer(index, kind, x, y));
            view.on_wheel(wheel);
            let mut frame = SharedPixelBuffer::new(d.width, d.height);
            frame.make_mut_bytes().copy_from_slice(&d.capture_rgba()?);
            view.set_desktop(Image::from_rgba8_premultiplied(frame.clone()));
            views.push(view.clone_strong());
            self.surfaces.push(Surface {
                display: d,
                view,
                frame,
                cursor: None,
                origin: None,
                pins,
            });
        }
        if !self.toolbar_excluded {
            self.toolbar.show()?;
        }

        // Winit creates the HWNDs on the next event-loop turn. Show the toolbar's
        // monitor last, with ownership already established before it becomes visible.
        let id = self.id;
        let toolbar = self.toolbar.as_weak();
        slint::spawn_local(async move {
            let _hook = hook;
            for (i, view) in views.iter().enumerate() {
                let native = view.window().winit_window().await;
                let alive = ACTIVE.with_borrow(|slot| {
                    slot.as_ref()
                        .is_some_and(|s| s.id == id && s.overlay_gen == generation)
                });
                if !alive {
                    return;
                }
                let native = match native {
                    Ok(w) => w,
                    Err(error) => return report_failure(error),
                };
                let Some(toolbar) = toolbar.upgrade() else {
                    return;
                };
                let owner = i + 1 == views.len();
                if let Some(hwnd) = slint_hwnd(view.window()) {
                    screen::prepare_measurement_window(hwnd);
                    if owner && let Some(bar) = slint_hwnd(toolbar.window()) {
                        screen::keep_toolbar_above(bar, Some(hwnd));
                    }
                }
                if let Err(error) = view.show() {
                    report_failure(error);
                    return;
                }
                if owner {
                    native.focus_window();
                }
            }
        })?;
        Ok(())
    }

    fn detach_toolbar(&self) {
        // Windows can hide or destroy an owned toolbar along with its overlay.
        if !self.surfaces.is_empty()
            && let Some(bar) = slint_hwnd(self.toolbar.window())
        {
            screen::detach_toolbar_owner(bar);
        }
    }

    fn stop_measuring(&mut self) {
        self.overlay_gen = self.overlay_gen.wrapping_add(1);
        self.cfg.mode = 0;
        self.tolerance = INITIAL_TOLERANCE;
        self.toolbar.set_mode(0);
        self.detach_toolbar();
        for surface in self.surfaces.drain(..) {
            crate::hide_window(&surface.view);
        }
    }

    fn hide(&self) {
        self.detach_toolbar();
        crate::hide_window(&self.toolbar);
        for surface in &self.surfaces {
            crate::hide_window(&surface.view);
        }
    }
}

fn report_failure(error: impl std::fmt::Display) {
    select(-1);
    let message = error.to_string();
    Timer::single_shot(Duration::ZERO, move || rusttoys_winapi::show_error(message));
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
            if mode == 0 || (s.cfg.mode == mode as u8 && !s.surfaces.is_empty()) {
                s.stop_measuring();
                return;
            }
            s.cfg.mode = mode as u8;
            s.toolbar.set_mode(mode);
            if s.surfaces.is_empty() {
                if let Err(error) = s.open_overlays() {
                    report_failure(error);
                }
                return;
            }
            for surface in &mut s.surfaces {
                surface.view.set_mode(mode);
                surface.origin = None;
                surface.view.set_measuring(false);
                surface.measure(&s.cfg, s.tolerance);
            }
        });
    });
}

pub fn toggle(cfg: ScreenRulerSettings, en: bool, dark: bool) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(existing) = slot.take() {
            existing.hide();
            return;
        }
        if !cfg.enabled {
            return;
        }
        match Session::open(cfg, en, dark) {
            Ok(session) => *slot = Some(session),
            Err(error) => rusttoys_winapi::show_error(error),
        }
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
