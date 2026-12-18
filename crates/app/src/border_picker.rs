use crate::{SharedAppState, combo::show_popup, rgb_to_slint, slint_hwnd};
use rusttoys_core::{PowerModule, RgbColor};
use rusttoys_ui::{BorderPicker, I18n, MainWindow, Theme};
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{KeyCode, PhysicalKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, ComponentHandle};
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

pub fn install(main: &MainWindow, state: &Arc<SharedAppState>) {
    let owner = main.as_weak();
    let state = Arc::clone(state);
    let active = RefCell::new(None);
    main.on_open_border_picker(move |x, y, ruler| {
        let Some(main) = owner.upgrade() else { return };
        let (Some(hwnd), Ok(p)) = (slint_hwnd(main.window()), BorderPicker::new()) else {
            return;
        };
        p.global::<Theme>()
            .invoke_apply_dark(main.global::<Theme>().get_dark());
        p.global::<I18n>().set_en(main.global::<I18n>().get_en());
        let original = if ruler {
            state.config.read().screen_ruler.line_color
        } else {
            state.config.read().always_on_top.border_color
        };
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
                if ruler {
                    main.set_ruler_color(rgb_to_slint(color));
                } else {
                    main.set_aot_border_color(rgb_to_slint(color));
                }
            }
            if ruler {
                return;
            }
            // Preview without disk writes or hotkey re-registration while dragging.
            let mut config = st.config.read().clone();
            config.always_on_top.border_color = color;
            st.aot.apply_config(&config);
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
            let _ = p.hide();
            let color = if save { current(&p) } else { original };
            let mut config = st.config.read().clone();
            if ruler {
                if color != config.screen_ruler.line_color {
                    config.screen_ruler.line_color = color;
                    st.save_and_apply(config);
                }
            } else if color != config.always_on_top.border_color {
                config.always_on_top.border_color = color;
                st.save_and_apply(config);
            } else {
                st.aot.apply_config(&config);
            }
            if let Some(main) = owner.upgrade() {
                if ruler {
                    main.set_ruler_color(rgb_to_slint(color));
                } else {
                    main.set_aot_border_color(rgb_to_slint(color));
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
