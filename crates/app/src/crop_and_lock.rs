use crate::{SharedAppState, apply_theme, ruler::CREATING_OVERLAY, slint_hwnd};
use rusttoys_ui::{CropOverlayWindow, I18n, Theme};
use rusttoys_winapi::{
    crop_and_lock::find_target_window,
    screen::{self, Display},
};
use slint::winit_030::{
    EventResult, WinitWindowAccessor,
    winit::{
        event::{ElementState, WindowEvent},
        keyboard::{KeyCode, PhysicalKey},
    },
};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, PhysicalSize, Rgba8Pixel, SharedPixelBuffer,
    Timer,
};
use std::{cell::RefCell, sync::Arc, time::Duration};
use windows::Win32::Foundation::{HWND, RECT};

thread_local! {
    static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

struct Session {
    view: CropOverlayWindow,
    display: Display,
    target: RECT,
    target_hwnd: HWND,
    anchor: Option<(i32, i32)>,
    state: Arc<SharedAppState>,
}

pub fn cancel() {
    if let Some(session) = ACTIVE.take() {
        crate::hide_window(&session.view);
    }
}

fn finish(rect: RECT) {
    let Some(Session {
        view,
        target_hwnd,
        state,
        ..
    }) = ACTIVE.take()
    else {
        return;
    };
    crate::hide_window(&view);
    drop(view);
    if rect.right - rect.left >= 24 && rect.bottom - rect.top >= 24 {
        state
            .crop_and_lock
            .spawn(target_hwnd, rect, state.resolve_dark_theme());
    }
}

fn pointer(kind: i32, x: f32, y: f32) {
    if kind == 3 {
        Timer::single_shot(Duration::ZERO, cancel);
        return;
    }
    ACTIVE.with_borrow_mut(|slot| {
        let Some(s) = slot else { return };
        let d = s.display;
        let t = s.target;
        let x = (d.x + (x * d.scale).round() as i32).clamp(t.left, t.right);
        let y = (d.y + (y * d.scale).round() as i32).clamp(t.top, t.bottom);
        if kind == 1 {
            s.anchor = Some((x, y));
            s.view.set_dragging(true);
        }
        let Some((ax, ay)) = s.anchor else { return };
        let rect = RECT {
            left: ax.min(x),
            top: ay.min(y),
            right: ax.max(x),
            bottom: ay.max(y),
        };
        if kind == 2 {
            s.anchor = None;
            // Finish pointer dispatch before destroying the surface.
            Timer::single_shot(Duration::ZERO, move || finish(rect));
            return;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let unit = if s.view.global::<I18n>().get_en() {
            "px"
        } else {
            "像素"
        };
        s.view.set_sel_x((rect.left - d.x) as f32 / d.scale);
        s.view.set_sel_y((rect.top - d.y) as f32 / d.scale);
        s.view.set_sel_w(w as f32 / d.scale);
        s.view.set_sel_h(h as f32 / d.scale);
        s.view.set_sel_label(format!("{w} × {h} {unit}").into());
    });
}

pub fn start(state: &Arc<SharedAppState>) {
    if ACTIVE.with_borrow(Option::is_some) {
        cancel();
        return;
    }
    if !state.config.read().crop_and_lock.enabled {
        return;
    }
    let Some((target_hwnd, target)) = find_target_window() else {
        return;
    };
    let center = (
        target.left.midpoint(target.right),
        target.top.midpoint(target.bottom),
    );
    let Some(d) = screen::displays()
        .into_iter()
        .max_by_key(|d| d.contains(center))
    else {
        return;
    };

    screen::flush_compositor();
    let hook = screen::OverlayCreationHook::install();
    CREATING_OVERLAY.set(Some((d.x, d.y, d.width, d.height)));
    let view = CropOverlayWindow::new().inspect(|view| {
        let window = view.window();
        window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
            scale_factor: d.scale,
        });
        window.set_size(PhysicalSize::new(d.width, d.height));
    });
    CREATING_OVERLAY.set(None);
    let view = match view {
        Ok(view) => view,
        Err(error) => return rusttoys_winapi::show_error(error),
    };
    apply_theme(view.global::<Theme>(), state.resolve_dark_theme());
    view.global::<I18n>().set_en(state.resolve_english());
    let mut frame = SharedPixelBuffer::<Rgba8Pixel>::new(d.width, d.height);
    let pixels = match d.capture_rgba() {
        Ok(pixels) => pixels,
        Err(error) => return rusttoys_winapi::show_error(error),
    };
    frame.make_mut_bytes().copy_from_slice(&pixels);
    drop(pixels);
    view.set_desktop(Image::from_rgba8_premultiplied(frame));
    view.set_target_x((target.left - d.x) as f32 / d.scale);
    view.set_target_y((target.top - d.y) as f32 / d.scale);
    view.set_target_w((target.right - target.left) as f32 / d.scale);
    view.set_target_h((target.bottom - target.top) as f32 / d.scale);
    view.on_pointer(pointer);
    view.window().on_close_requested(|| {
        Timer::single_shot(Duration::ZERO, cancel);
        CloseRequestResponse::KeepWindowShown
    });
    view.window().on_winit_window_event(|_, ev| {
        if let WindowEvent::KeyboardInput { event, .. } = ev
            && event.state == ElementState::Pressed
            && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
        {
            Timer::single_shot(Duration::ZERO, cancel);
            return EventResult::PreventDefault;
        }
        EventResult::Propagate
    });

    ACTIVE.set(Some(Session {
        view: view.clone_strong(),
        display: d,
        target,
        target_hwnd,
        anchor: None,
        state: Arc::clone(state),
    }));
    if let Err(error) = slint::spawn_local(async move {
        let _hook = hook;
        let native = view.window().winit_window().await;
        let active = ACTIVE.with_borrow(|slot| {
            slot.as_ref()
                .is_some_and(|s| std::ptr::eq(s.view.window(), view.window()))
        });
        if !active {
            return;
        }
        let native = match native {
            Ok(native) => native,
            Err(error) => {
                cancel();
                return rusttoys_winapi::show_error(error);
            }
        };
        if let Some(hwnd) = slint_hwnd(view.window()) {
            screen::prepare_measurement_window(hwnd);
        }
        if let Err(error) = view.show() {
            cancel();
            return rusttoys_winapi::show_error(error);
        }
        native.focus_window();
    }) {
        cancel();
        rusttoys_winapi::show_error(error);
    }
}
