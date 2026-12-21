use crate::{SharedAppState, apply_theme, combo::show_popup, rgb_to_slint, slint_hwnd};
use rusttoys_core::{AppConfig, HighlightMode, PowerModule, RgbColor};
use rusttoys_ui::{BorderPicker, I18n, MainWindow, Theme};
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{KeyCode, PhysicalKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, Color, ComponentHandle};
use std::{cell::RefCell, sync::Arc, time::Duration};

fn hsv(h: f32, s: f32, v: f32) -> RgbColor {
    let lightness = v * (1.0 - s / 200.0);
    let range = lightness.min(100.0 - lightness);
    let saturation = if range > 0.0 {
        100.0 * (v - lightness) / range
    } else {
        0.0
    };
    RgbColor::from_hsl(h, saturation, lightness)
}

fn current(p: &BorderPicker) -> RgbColor {
    let c = p.get_preview();
    RgbColor::new(c.red(), c.green(), c.blue())
}

fn display(p: &BorderPicker, h: f32, s: f32, v: f32) -> RgbColor {
    let color = hsv(h, s, v);
    p.set_hue(h);
    p.set_saturation(s);
    p.set_brightness(v);
    p.set_brightest(rgb_to_slint(hsv(h, s, 100.0)));
    p.set_preview(rgb_to_slint(color));
    p.set_hex(color.to_hex().into());
    color
}

fn edit(p: &BorderPicker, channel: i32, text: &str, use_hsv: bool) {
    let color = if channel == -1 {
        let Some(c) = RgbColor::from_hex(text) else {
            return;
        };
        c
    } else {
        let Ok(value) = text.trim().parse::<u16>() else {
            return;
        };
        let i = channel as usize;
        if i >= 3 {
            return;
        }
        if use_hsv {
            if value > [360, 100, 100][i] {
                return;
            }
            let mut a = [p.get_hue(), p.get_saturation(), p.get_brightness()];
            a[i] = value as f32;
            p.invoke_pick(a[0], a[1], a[2]);
            return;
        }
        let Ok(value) = u8::try_from(value) else {
            return;
        };
        let c = current(p);
        let mut a = [c.r, c.g, c.b];
        a[i] = value;
        RgbColor::new(a[0], a[1], a[2])
    };
    let (h, s, v) = color.to_hsv();
    p.invoke_pick(if s == 0.0 { p.get_hue() } else { h }, s, v);
}

fn get_color(cfg: &AppConfig, target: i32) -> RgbColor {
    match target {
        0 => cfg.always_on_top.border_color,
        1 => cfg.screen_ruler.line_color,
        2 => cfg.mouse_utilities.fmm_bg_color,
        3 => cfg.mouse_utilities.fmm_spotlight_color,
        4 => cfg.mouse_utilities.highlighter_left_color,
        5 => cfg.mouse_utilities.highlighter_right_color,
        6 => cfg.mouse_utilities.crosshairs_color,
        7 => cfg.mouse_utilities.crosshairs_border_color,
        8 => cfg.mouse_utilities.highlighter_always_color,
        _ => unreachable!("unknown color target"),
    }
}

fn set_color(cfg: &mut AppConfig, target: i32, color: RgbColor) {
    match target {
        0 => cfg.always_on_top.border_color = color,
        1 => cfg.screen_ruler.line_color = color,
        2 => cfg.mouse_utilities.fmm_bg_color = color,
        3 => cfg.mouse_utilities.fmm_spotlight_color = color,
        4 => cfg.mouse_utilities.highlighter_left_color = color,
        5 => cfg.mouse_utilities.highlighter_right_color = color,
        6 => cfg.mouse_utilities.crosshairs_color = color,
        7 => cfg.mouse_utilities.crosshairs_border_color = color,
        8 => {
            let m = &mut cfg.mouse_utilities;
            m.highlighter_always_color = color;
            // The default idle circle is transparent. A newly selected color
            // should be visible without requiring another slider adjustment.
            if m.highlighter_mode == HighlightMode::Circle && m.highlighter_always_opacity == 0 {
                m.highlighter_always_opacity = 50;
            }
        }
        _ => unreachable!("unknown color target"),
    }
}

fn set_ui_color(main: &MainWindow, target: i32, color: Color) {
    match target {
        0 => main.set_aot_border_color(color),
        1 => main.set_ruler_color(color),
        2 => main.set_fmm_bg_color(color),
        3 => main.set_fmm_spot_color(color),
        4 => main.set_hl_left_color(color),
        5 => main.set_hl_right_color(color),
        6 => main.set_ch_color(color),
        7 => main.set_ch_border_color(color),
        8 => main.set_hl_always_color(color),
        _ => unreachable!("unknown color target"),
    }
}

fn preview(st: &SharedAppState, target: i32, config: &AppConfig) {
    match target {
        0 => st.aot.apply_config(config),
        2..=8 => st.mouse_utils.apply_config(&config.mouse_utilities),
        _ => {}
    }
}

pub fn install(main: &MainWindow, state: &Arc<SharedAppState>) {
    let owner = main.as_weak();
    let state = Arc::clone(state);
    let active = RefCell::new(None);
    main.on_open_color_picker_flyout(move |target, x, y| {
        let Some(main) = owner.upgrade() else { return };
        let (Some(hwnd), Ok(p)) = (slint_hwnd(main.window()), BorderPicker::new()) else {
            return;
        };
        apply_theme(p.global::<Theme>(), main.global::<Theme>().get_dark());
        p.global::<I18n>().set_en(main.global::<I18n>().get_en());
        let original = get_color(&state.config.read(), target);
        let (h, s, v) = original.to_hsv();
        display(&p, h, s, v);

        let weak = p.as_weak();
        let st = state.clone();
        let owner = main.as_weak();
        p.on_pick(move |h, s, v| {
            let Some(p) = weak.upgrade() else { return };
            let old = current(&p);
            let color = display(&p, h, s, v);
            if color == old {
                return;
            }
            if let Some(main) = owner.upgrade() {
                set_ui_color(&main, target, rgb_to_slint(color));
            }
            if target == 1 {
                return;
            }
            // Preview without disk writes or hotkey re-registration while dragging.
            let mut config = st.config.read().clone();
            set_color(&mut config, target, color);
            preview(&st, target, &config);
        });
        let weak = p.as_weak();
        p.on_edit(move |i, text, mode| {
            if let Some(p) = weak.upgrade() {
                edit(&p, i, &text, mode);
            }
        });
        let weak = p.as_weak();
        let owner = main.as_weak();
        let st = state.clone();
        p.on_finish(move |save| {
            let Some(p) = weak.upgrade() else { return };
            if !p.window().is_visible() {
                return;
            }
            crate::hide_window(&p);
            let color = current(&p);
            let mut config = st.config.read().clone();
            if save && color != get_color(&config, target) {
                set_color(&mut config, target, color);
                st.save_and_apply(config);
            } else {
                preview(&st, target, &config);
            }
            if let Some(main) = owner.upgrade() {
                let cfg = st.config.read();
                set_ui_color(&main, target, rgb_to_slint(get_color(&cfg, target)));
                if target == 8 {
                    main.set_hl_always_opacity(
                        cfg.mouse_utilities.highlighter_always_opacity as i32,
                    );
                }
            }
        });
        let weak = p.as_weak();
        p.window().on_close_requested(move || {
            if let Some(p) = weak.upgrade() {
                p.invoke_finish(true);
            }
            CloseRequestResponse::KeepWindowShown
        });
        let weak = p.as_weak();
        p.window().on_winit_window_event(move |_, event| {
            let save = match event {
                WindowEvent::Focused(false) => true,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed
                        && event.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
                {
                    false
                }
                _ => return EventResult::Propagate,
            };
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(p) = weak.upgrade() {
                    p.invoke_finish(save);
                }
            });
            if save {
                EventResult::Propagate
            } else {
                EventResult::PreventDefault
            }
        });
        if show_popup(&main, hwnd, &p, (x, y), |width, height, left| {
            p.set_available_width(width);
            p.set_available_height(height);
            let (w, h) = (p.get_popup_width(), p.get_popup_height());
            let dx = if left >= w + 8. { w + 8. } else { -90. };
            ((w, h), (dx, h / 2.))
        }) {
            active.replace(Some(p));
        }
    });
}

#[test]
fn hsv_roundtrip() {
    for c in [
        RgbColor::new(110, 10, 54),
        RgbColor::new(255, 255, 255),
        RgbColor::new(0, 0, 0),
        RgbColor::new(0, 120, 212),
    ] {
        let (h, s, v) = c.to_hsv();
        assert_eq!(hsv(h, s, v), c);
    }
    assert!(RgbColor::from_hex("红色").is_none());
}
