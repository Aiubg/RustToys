use crate::{apply_win11_chrome, show_themed_window, slint_hwnd};
use rusttoys_ui::{MainWindow, Theme};
use rusttoys_winapi::window::{place_owned_popup, popup_monitor};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::platform::windows::WindowExtWindows;
use slint::{ComponentHandle, PhysicalPosition};
use windows::Win32::Foundation::{HWND, POINT, RECT};

fn fit(
    work: RECT,
    desired: PhysicalPosition,
    width: i32,
    height: i32,
    margin: i32,
) -> PhysicalPosition {
    fn axis(lo: i32, hi: i32, pos: i32, size: i32, margin: i32) -> i32 {
        let room = (hi - lo - size).max(0);
        let gap = margin.min(room / 2);
        pos.clamp(lo + gap, lo + room - gap)
    }
    PhysicalPosition::new(
        axis(work.left, work.right, desired.x, width, margin),
        axis(work.top, work.bottom, desired.y, height, margin),
    )
}

pub(super) fn show_popup(
    main: &MainWindow,
    parent: HWND,
    popup: &(impl ComponentHandle + 'static),
    (x, y): (f32, f32),
    layout: impl FnOnce(f32, f32, f32) -> ((f32, f32), (f32, f32)),
) -> bool {
    let origin = main.window().position();
    let scale = main.window().scale_factor();
    let anchor = POINT {
        x: origin.x + (x * scale).round() as i32,
        y: origin.y + (y * scale).round() as i32,
    };
    // Use the control's monitor even if the popup would initially straddle displays.
    let (work, dpi) = popup_monitor(anchor);
    let px = |v: f32| (v * dpi).round() as i32;
    let margin = px(8.);
    let available = |n: i32| ((n - 2 * margin) as f32 / dpi).floor().max(1.);
    let ((width, height), (dx, dy)) = layout(
        available(work.right - work.left),
        available(work.bottom - work.top),
        (anchor.x - work.left - margin) as f32 / dpi,
    );
    let desired = PhysicalPosition::new(anchor.x - px(dx), anchor.y - px(dy));
    let window = popup.window();
    window.set_position(fit(work, desired, px(width), px(height), margin));
    let dark = main.global::<Theme>().get_dark();
    if let Err(error) = show_themed_window(popup, dark) {
        rusttoys_winapi::show_error(error);
        return false;
    }

    // Winit can defer HWND creation and final DPI sizing until the next event loop turn.
    let weak = popup.as_weak();
    let owner = main.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        let (Some(popup), Some(main)) = (weak.upgrade(), owner.upgrade()) else {
            return;
        };
        let window = popup.window();
        if !window.is_visible() {
            return;
        }
        let size = window.size();
        let pos = fit(work, desired, size.width as i32, size.height as i32, margin);
        window.set_position(pos);
        if let (Some(parent), Some(hwnd)) = (slint_hwnd(main.window()), slint_hwnd(window)) {
            place_owned_popup(parent, hwnd, pos.x, pos.y);
        }
        let _ = window.with_winit_window(|w| w.set_skip_taskbar(true));
        apply_win11_chrome(window, false);
    });
    if let Some(hwnd) = slint_hwnd(window) {
        let pos = fit(work, desired, px(width), px(height), margin);
        place_owned_popup(parent, hwnd, pos.x, pos.y);
    }
    apply_win11_chrome(window, true);
    true
}

#[test]
fn popup_stays_inside_work_area_and_preserves_unconstrained_anchors() {
    let work = RECT {
        left: -1920,
        top: 40,
        right: 0,
        bottom: 1040,
    };
    for (x, y, expected) in [
        (-2100, -120, (-1910, 50)),
        (-480, 700, (-480, 367)),
        (-90, 150, (-440, 150)),
        (-1280, 250, (-1280, 250)),
    ] {
        let pos = fit(work, PhysicalPosition::new(x, y), 430, 663, 10);
        assert_eq!((pos.x, pos.y), expected);
    }
    let pos = fit(work, PhysicalPosition::new(-480, 300), 430, 1000, 10);
    assert_eq!(pos.y, 40);
}
