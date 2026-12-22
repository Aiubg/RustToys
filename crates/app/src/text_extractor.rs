use crate::{
    SharedAppState, apply_theme, hide_window, hotkey_to_key_model, new_overlay,
    notify_module_changed, slint_hwnd,
};
use rusttoys_core::{AppEvent, CaptureMode, TextExtractorSettings};
use rusttoys_ui::{I18n, MainWindow, TextExtractorWindow, Theme};
use rusttoys_winapi::{
    clipboard::copy_text_to_clipboard, screen, show_error, text_extractor as ocr,
};
use slint::winit_030::{
    EventResult, WinitWindowAccessor,
    winit::{
        event::{ElementState, WindowEvent},
        keyboard::{KeyCode, PhysicalKey},
    },
};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer,
    SharedString, Timer,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

const PAGE: i32 = 7;
const MODES: [CaptureMode; 3] = [
    CaptureMode::Normal,
    CaptureMode::SingleLine,
    CaptureMode::Table,
];

thread_local! {
    static ACTIVE: RefCell<Vec<TextExtractorWindow>> = const { RefCell::new(Vec::new()) };
}

pub fn populate(win: &MainWindow, cfg: &TextExtractorSettings) {
    win.set_ocr_enabled(cfg.enabled);
    win.set_ocr_keys(hotkey_to_key_model(cfg.hotkey.modifiers, cfg.hotkey.vk));
    win.set_ocr_mode(cfg.mode as i32);
    if win.get_active_page() == PAGE {
        load_languages(win, &cfg.language);
    }
}

fn load_languages(win: &MainWindow, preferred: &str) {
    let (languages, index) = match language_options(preferred) {
        Ok(options) => options,
        Err(err) => return show_error(err),
    };
    let (names, tags): (Vec<SharedString>, Vec<SharedString>) = languages
        .into_iter()
        .map(|l| (l.name.into(), l.tag.into()))
        .unzip();
    win.set_ocr_languages(ModelRc::from(names.as_slice()));
    win.set_ocr_tags(ModelRc::from(tags.as_slice()));
    win.set_ocr_language(index as i32);
}

fn language_options(preferred: &str) -> windows::core::Result<(Vec<ocr::Recognizer>, usize)> {
    let languages = ocr::languages()?;
    let index = ocr::selected_language(&languages, preferred)?;
    Ok((languages, index))
}

pub fn install(win: &MainWindow, state: &Arc<SharedAppState>) {
    let st = Arc::clone(state);
    let weak = win.as_weak();
    win.on_ocr_load_languages(move || {
        load_languages(&weak.unwrap(), &st.config.read().text_extractor.language);
    });
    let st = Arc::clone(state);
    let weak = win.as_weak();
    win.on_ocr_changed(move || {
        let w = weak.unwrap();
        let mut cfg = st.config.read().clone();
        let ocr = &mut cfg.text_extractor;
        ocr.enabled = w.get_ocr_enabled();
        if let Some(tag) = w.get_ocr_tags().row_data(w.get_ocr_language() as usize) {
            ocr.language = tag.to_string();
        }
        ocr.mode = MODES[w.get_ocr_mode() as usize];
        st.save_and_apply(cfg);
        notify_module_changed(&w, &st);
    });
    let st = Arc::clone(state);
    win.on_ocr_launch(move || toggle(&st));
}

fn hide_overlays(views: Vec<TextExtractorWindow>) {
    for view in views {
        hide_window(&view);
    }
}

pub fn close() {
    hide_overlays(ACTIVE.take());
}

fn cancel() {
    // Invalidate pending recognition immediately, then hide after the input event returns.
    let views = ACTIVE.take();
    Timer::single_shot(Duration::ZERO, move || hide_overlays(views));
}

fn is_active(view: &TextExtractorWindow) -> bool {
    ACTIVE.with_borrow(|views| {
        views
            .iter()
            .any(|v| std::ptr::eq(v.window(), view.window()))
    })
}

pub fn toggle(state: &Arc<SharedAppState>) {
    if ACTIVE.with_borrow(|views| !views.is_empty()) {
        close();
        return;
    }
    let cfg = state.config.read().text_extractor.clone();
    if cfg.enabled
        && let Err(err) = open(state, cfg)
    {
        close();
        show_error(err);
    }
}

fn open(
    state: &SharedAppState,
    cfg: TextExtractorSettings,
) -> Result<(), Box<dyn std::error::Error>> {
    let en = state.resolve_english();
    let dark = state.resolve_dark_theme();
    let (langs, language) = language_options(&cfg.language)?;
    if langs.is_empty() {
        return Err(if en {
            "Install an OCR language pack in Windows language settings."
        } else {
            "请在 Windows 语言设置中安装 OCR 语言包。"
        }
        .into());
    }
    let langs = Rc::new(langs);
    let names: Vec<SharedString> = langs.iter().map(|l| l.name.as_str().into()).collect();
    let names = ModelRc::from(names.as_slice());
    let cursor = screen::get_cursor_pos()?;
    let mut displays = screen::displays();
    if displays.is_empty() {
        return Err("No display available".into());
    }
    displays.sort_by_key(|d| d.contains(cursor));
    screen::flush_compositor();
    let hook = screen::OverlayCreationHook::install();
    let mut views = Vec::new();
    for d in displays {
        let frame = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &d.capture_rgba()?,
            d.width,
            d.height,
        );
        let view = new_overlay(d, TextExtractorWindow::new)?;
        apply_theme(view.global::<Theme>(), dark);
        view.global::<I18n>().set_en(en);
        view.set_desktop(Image::from_rgba8_premultiplied(frame.clone()));
        view.set_languages(names.clone());
        view.set_language(language as i32);
        view.set_mode(cfg.mode as i32);
        view.on_cancel(cancel);
        view.window().on_close_requested(|| {
            cancel();
            CloseRequestResponse::KeepWindowShown
        });
        view.window().on_winit_window_event(|_, ev| {
            if let WindowEvent::KeyboardInput { event, .. } = ev
                && event.state == ElementState::Pressed
                && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
            {
                cancel();
                return EventResult::PreventDefault;
            }
            EventResult::Propagate
        });
        let tx = state.event_tx.clone();
        view.on_settings(move || {
            cancel();
            tx.send(AppEvent::ShowMainWindowPage(PAGE))
                .expect("event dispatcher stopped");
        });
        let weak = view.as_weak();
        let langs = langs.clone();
        view.on_capture(move |left, top, right, bottom| {
            let view = weak.unwrap();
            let scale = view.window().scale_factor();
            let bounds = [left, top, right, bottom].map(|v| (v * scale).round_ties_even() as u32);
            let tag = langs[view.get_language() as usize].tag.clone();
            capture(&view, &frame, bounds, tag);
        });
        views.push(view);
    }
    let pending: Vec<_> = views.iter().map(ComponentHandle::as_weak).collect();
    ACTIVE.replace(views);
    slint::spawn_local(async move {
        let _hook = hook;
        for (i, weak) in pending.iter().enumerate() {
            let Some(view) = weak.upgrade() else { return };
            let native = view.window().winit_window().await;
            if !is_active(&view) {
                return;
            }
            let native = match native {
                Ok(window) => window,
                Err(err) => {
                    close();
                    return show_error(err);
                }
            };
            if let Some(hwnd) = slint_hwnd(view.window()) {
                screen::prepare_measurement_window(hwnd);
            }
            if let Err(err) = view.show() {
                close();
                return show_error(err);
            }
            if i + 1 == pending.len() {
                native.focus_window();
            }
        }
    })?;
    Ok(())
}

fn selected_pixels(
    frame: &SharedPixelBuffer<Rgba8Pixel>,
    [left, top, right, bottom]: [u32; 4],
    mode: CaptureMode,
) -> (Vec<u8>, u32, u32, ocr::Target) {
    let width = right.min(frame.width()).saturating_sub(left);
    let height = bottom.min(frame.height()).saturating_sub(top);
    let (left, top, width, height, target) = if width < 3 || height < 3 {
        (
            0,
            0,
            frame.width(),
            frame.height(),
            ocr::Target::Word(left, top),
        )
    } else {
        (left, top, width, height, ocr::Target::Region(mode))
    };
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for y in top..top + height {
        let start = (y * frame.width() + left) as usize * 4;
        bgra.extend_from_slice(&frame.as_bytes()[start..start + width as usize * 4]);
    }
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    (bgra, width, height, target)
}

fn set_busy(busy: bool) {
    ACTIVE.with_borrow(|views| {
        for view in views {
            view.set_busy(busy);
        }
    });
}

fn finish(view: TextExtractorWindow, result: windows::core::Result<String>) {
    if !is_active(&view) {
        return;
    }
    set_busy(false);
    match result {
        Ok(text) if text.trim().is_empty() => {
            view.set_message(view.global::<I18n>().get_ocr_empty())
        }
        Ok(text) => match copy_text_to_clipboard(&text) {
            Ok(()) => close(),
            Err(err) => view.set_message(err.to_string().into()),
        },
        Err(err) => view.set_message(err.to_string().into()),
    }
}

fn capture(
    view: &TextExtractorWindow,
    frame: &SharedPixelBuffer<Rgba8Pixel>,
    bounds: [u32; 4],
    tag: String,
) {
    let (pixels, w, h, target) = selected_pixels(frame, bounds, MODES[view.get_mode() as usize]);
    set_busy(true);
    let weak = view.as_weak();
    let worker = std::thread::Builder::new()
        .name("rusttoys-ocr".into())
        .spawn(move || {
            let result = ocr::recognize(&pixels, w, h, &tag, target);
            if let Err(err) = weak.upgrade_in_event_loop(move |view| finish(view, result)) {
                rusttoys_winapi::trace_error("deliver OCR result", err);
            }
        });
    if let Err(err) = worker {
        set_busy(false);
        view.set_message(err.to_string().into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_uses_physical_pixels_and_clips_at_monitor_edges() {
        let mut frame = SharedPixelBuffer::<Rgba8Pixel>::new(6, 4);
        frame.make_mut_bytes()[28..32].copy_from_slice(&[12, 34, 56, 255]);
        let (pixels, w, h, target) = selected_pixels(&frame, [1, 1, 7, 5], CaptureMode::Normal);
        assert_eq!(target, ocr::Target::Region(CaptureMode::Normal));
        assert_eq!((w, h), (5, 3));
        assert_eq!(&pixels[..4], &[56, 34, 12, 255]);
        assert_eq!(pixels.len(), 60);
        let (pixels, w, h, target) = selected_pixels(&frame, [1, 1, 1, 1], CaptureMode::Table);
        assert_eq!(target, ocr::Target::Word(1, 1));
        assert_eq!((w, h), (6, 4));
        assert_eq!(&pixels[28..32], &[56, 34, 12, 255]);
    }
}
