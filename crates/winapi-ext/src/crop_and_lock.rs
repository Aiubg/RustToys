use crate::gui_thread::{COMMAND, GuiThread, STOP, pump_messages};
use crate::theme::{set_window_dark_titlebar, set_window_rounded_corners};
use crate::window::{
    get_foreground_window, get_window_class_name, get_window_thread_and_pid,
    get_window_visible_rect, is_window_minimized, is_window_visible,
};
use crossbeam_channel::Receiver;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMWA_CLOAKED, DwmGetWindowAttribute,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDNEXT, GetClientRect,
    GetTopWindow, GetWindow, GetWindowRect, GetWindowTextW, HWND_MESSAGE, IDC_ARROW, IsWindow,
    LoadCursorW, PostQuitMessage, RegisterClassW, SetTimer, WM_DESTROY, WM_LBUTTONDBLCLK, WM_SIZE,
    WM_SIZING, WM_TIMER, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP,
    WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WNDCLASSW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};
use windows::core::{PCWSTR, Result, w};

/// Find the first croppable window at or below the foreground window in Z order.
pub fn find_target_window() -> Option<(HWND, RECT)> {
    let mut hwnd = get_foreground_window().or_else(|| unsafe { GetTopWindow(None).ok() })?;
    loop {
        let mut cloaked = 0u32;
        let mut client = RECT::default();
        if is_window_visible(hwnd)
            && !is_window_minimized(hwnd)
            && get_window_thread_and_pid(hwnd).1 != std::process::id()
            && !matches!(
                get_window_class_name(hwnd).as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "RustToysCropThumbnail"
                    | "RustToysOverlay"
            )
            && unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    (&raw mut cloaked).cast(),
                    size_of::<u32>() as u32,
                )
                .is_ok()
            }
            && cloaked == 0
            && let Some(rect) = get_window_visible_rect(hwnd)
            && rect.right - rect.left >= 40
            && rect.bottom - rect.top >= 40
            && unsafe { GetClientRect(hwnd, &mut client) }.is_ok()
            && client.right >= 24
            && client.bottom >= 24
        {
            return Some((hwnd, rect));
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok()?;
    }
}

pub struct CropThumbnailManager(GuiThread<Command>);

enum Command {
    Spawn(isize, RECT, bool),
    Theme(bool),
}

impl CropThumbnailManager {
    pub fn start() -> std::io::Result<Self> {
        GuiThread::start("rusttoys-crop-and-lock", create_manager, run).map(Self)
    }

    /// Show a live, resizable, topmost crop specified in physical screen pixels.
    pub fn spawn(&self, source_hwnd: HWND, crop_screen_rect: RECT, dark: bool) {
        self.0.send(Command::Spawn(
            source_hwnd.0 as isize,
            crop_screen_rect,
            dark,
        ));
    }

    pub fn sync_theme(&self, dark: bool) {
        self.0.send(Command::Theme(dark));
    }

    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}

#[derive(Clone, Copy)]
struct Thumbnail {
    source: HWND,
    crop: RECT,
    id: isize,
}

thread_local! {
    static COMMANDS: OnceCell<Receiver<Command>> = const { OnceCell::new() };
    static WINDOWS: RefCell<HashMap<isize, Thumbnail>> = RefCell::default();
}

fn create_manager() -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let manager = WNDCLASSW {
            lpfnWndProc: Some(manager_proc),
            hInstance: instance,
            lpszClassName: w!("RustToysCropManager"),
            ..Default::default()
        };
        RegisterClassW(&manager);
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(thumbnail_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("RustToysCropThumbnail"),
            ..Default::default()
        });
        CreateWindowExW(
            Default::default(),
            manager.lpszClassName,
            None,
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        )
    }
}

fn run(_: HWND, commands: Receiver<Command>) {
    COMMANDS.with(|slot| {
        slot.set(commands).expect("crop queue initialized twice");
    });
    pump_messages(|_| {});
    destroy_all();
}

// Never hold a borrow across calls that can synchronously reenter a window proc.
fn windows() -> Vec<HWND> {
    WINDOWS.with_borrow(|map| map.keys().map(|&key| HWND(key as _)).collect())
}

fn destroy_all() {
    for hwnd in windows() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

unsafe extern "system" fn manager_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        COMMAND => COMMANDS.with(|slot| {
            let Some(rx) = slot.get() else { return };
            for command in rx.try_iter() {
                match command {
                    Command::Spawn(source, rect, dark) => {
                        if let Err(error) = spawn_thumbnail(HWND(source as _), rect, dark) {
                            crate::show_error(error);
                        }
                    }
                    Command::Theme(dark) => {
                        for window in windows() {
                            set_window_dark_titlebar(window, dark);
                        }
                    }
                }
            }
        }),
        STOP => {
            destroy_all();
            unsafe { PostQuitMessage(0) };
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn client_crop(source: HWND, rect: RECT) -> Option<RECT> {
    let mut a = POINT {
        x: rect.left,
        y: rect.top,
    };
    let mut b = POINT {
        x: rect.right,
        y: rect.bottom,
    };
    let mut client = RECT::default();
    unsafe {
        GetClientRect(source, &mut client).ok()?;
        if client.right < 16
            || client.bottom < 16
            || !ScreenToClient(source, &mut a).as_bool()
            || !ScreenToClient(source, &mut b).as_bool()
        {
            return None;
        }
    }
    let left = a.x.min(b.x).clamp(0, client.right - 16);
    let top = a.y.min(b.y).clamp(0, client.bottom - 16);
    Some(RECT {
        left,
        top,
        right: a.x.max(b.x).clamp(left + 16, client.right),
        bottom: a.y.max(b.y).clamp(top + 16, client.bottom),
    })
}

fn spawn_thumbnail(source: HWND, rect: RECT, dark: bool) -> Result<()> {
    let Some(crop) = client_crop(source, rect) else {
        return Ok(());
    };
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_VISIBLE;
    let extended = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    let origin = POINT {
        x: rect.left,
        y: rect.top,
    };
    let dpi = (crate::window::popup_monitor(origin).1 * 96.0).round() as u32;
    let mut frame = RECT {
        right: crop.right - crop.left,
        bottom: crop.bottom - crop.top,
        ..Default::default()
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut frame, style, false, extended, dpi)?;
        let mut title = [0u16; 512];
        let caption = if GetWindowTextW(source, &mut title) > 0 {
            PCWSTR(title.as_ptr())
        } else {
            w!("Crop And Lock")
        };
        let hwnd = CreateWindowExW(
            extended,
            w!("RustToysCropThumbnail"),
            caption,
            style,
            origin.x,
            origin.y,
            frame.right - frame.left,
            frame.bottom - frame.top,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        set_window_dark_titlebar(hwnd, dark);
        set_window_rounded_corners(hwnd);
        let id = DwmRegisterThumbnail(hwnd, source).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        let thumbnail = Thumbnail { source, crop, id };
        WINDOWS.with_borrow_mut(|map| map.insert(hwnd.0 as isize, thumbnail));
        thumbnail.update(hwnd).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        if SetTimer(Some(hwnd), 1, 350, None) == 0 {
            let error = windows::core::Error::from_thread();
            let _ = DestroyWindow(hwnd);
            return Err(error);
        }
    }
    Ok(())
}

impl Thumbnail {
    fn update(self, hwnd: HWND) -> Result<()> {
        let mut dest = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut dest)?;
            DwmUpdateThumbnailProperties(
                self.id,
                &DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION
                        | DWM_TNP_RECTSOURCE
                        | DWM_TNP_VISIBLE
                        | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: dest,
                    rcSource: self.crop,
                    opacity: 255,
                    fVisible: true.into(),
                    fSourceClientAreaOnly: true.into(),
                },
            )
        }
    }

    fn constrain(self, hwnd: HWND, edge: u32, rect: &mut RECT) {
        let mut outer = RECT::default();
        let mut client = RECT::default();
        unsafe {
            if GetWindowRect(hwnd, &mut outer).is_err() || GetClientRect(hwnd, &mut client).is_err()
            {
                return;
            }
        }
        let dx = outer.right - outer.left - client.right;
        let dy = outer.bottom - outer.top - client.bottom;
        let ratio = f64::from(self.crop.right - self.crop.left)
            / f64::from(self.crop.bottom - self.crop.top);
        let w = (rect.right - rect.left - dx).max(16);
        let h = (rect.bottom - rect.top - dy).max(16);
        // Follow the more strongly dragged axis at corners and pin the opposite corner.
        let by_height = match edge {
            WMSZ_TOP | WMSZ_BOTTOM => true,
            WMSZ_LEFT | WMSZ_RIGHT => false,
            _ => f64::from((h - client.bottom).abs()) * ratio > f64::from((w - client.right).abs()),
        };
        let width = if by_height {
            f64::from(h) * ratio
        } else {
            f64::from(w)
        };
        let width = width.max(16.0).max(16.0 * ratio);
        let height = (width / ratio).round() as i32 + dy;
        let width = width.round() as i32 + dx;
        if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
            rect.left = rect.right - width;
        } else {
            rect.right = rect.left + width;
        }
        if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
            rect.top = rect.bottom - height;
        } else {
            rect.bottom = rect.top + height;
        }
    }
}

unsafe extern "system" fn thumbnail_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let key = hwnd.0 as isize;
    let Some(thumb) = WINDOWS.with_borrow(|map| map.get(&key).copied()) else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    match msg {
        WM_SIZE => {
            if let Err(error) = thumb.update(hwnd) {
                crate::trace_error("resize thumbnail", error);
            }
        }
        WM_SIZING if lp.0 != 0 => {
            // WM_SIZING supplies a writable proposed outer window rectangle.
            thumb.constrain(hwnd, wp.0 as u32, unsafe { &mut *(lp.0 as *mut RECT) });
            return LRESULT(1);
        }
        WM_LBUTTONDBLCLK => crate::window::bring_window_to_front(thumb.source),
        WM_TIMER if wp.0 == 1 && !unsafe { IsWindow(Some(thumb.source)) }.as_bool() => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        WM_DESTROY => {
            WINDOWS.with_borrow_mut(|map| map.remove(&key));
            unsafe {
                let _ = DwmUnregisterThumbnail(thumb.id);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}
