use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetSystemMenu, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE,
    SC_RESTORE, SC_SIZE, SPI_GETWORKAREA, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TPM_TOPALIGN, TrackPopupMenu, WM_NCLBUTTONDOWN, WM_SYSCOMMAND, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_SYSMENU,
};
use windows::core::{PCWSTR, PWSTR};

pub fn enable_per_monitor_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn get_foreground_window() -> Option<HWND> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() { None } else { Some(hwnd) }
    }
}

pub fn is_window_valid(hwnd: HWND) -> bool {
    unsafe { !hwnd.0.is_null() && IsWindow(Some(hwnd)).as_bool() }
}

pub fn is_window_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

pub fn is_window_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}

pub fn is_window_topmost(hwnd: HWND) -> bool {
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        (ex_style & WS_EX_TOPMOST.0) != 0
    }
}

pub fn set_window_topmost(hwnd: HWND, topmost: bool) -> bool {
    unsafe {
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

/// Physical corner radius for the visible DWM frame, excluding the resize margins.
pub fn window_corner_radius(hwnd: HWND) -> f32 {
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DWMWCP_ROUNDSMALL,
    };
    unsafe {
        let mut preference = DWM_WINDOW_CORNER_PREFERENCE::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw mut preference).cast(),
            std::mem::size_of_val(&preference) as u32,
        )
        .is_err()
            || preference == DWMWCP_DONOTROUND
        {
            return 0.0;
        }
        let radius = if preference == DWMWCP_ROUNDSMALL {
            4.0
        } else {
            8.0
        };
        radius * GetDpiForWindow(hwnd).max(96) as f32 / 96.0
    }
}

/// Returns the true visible window bounds using DWMWA_EXTENDED_FRAME_BOUNDS
/// (excluding invisible Win10/11 resize shadow margins), falling back to GetWindowRect.
pub fn get_window_visible_rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut rect = RECT::default();
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut core::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        );
        if hr.is_ok() && rect.right > rect.left && rect.bottom > rect.top {
            return Some(rect);
        }
        if GetWindowRect(hwnd, &mut rect).is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            return Some(rect);
        }
        None
    }
}

pub fn get_window_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

pub fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

pub fn get_window_thread_and_pid(hwnd: HWND) -> (u32, u32) {
    unsafe {
        let mut pid: u32 = 0;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (tid, pid)
    }
}

pub fn get_window_process_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let (_, pid) = get_window_thread_and_pid(hwnd);
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full_path = String::from_utf16_lossy(&buf[..size as usize]);
        Path::new(&full_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    }
}

/// Filter out Windows desktop/taskbar shell windows that should never be pinned.
pub fn is_system_shell_window(hwnd: HWND) -> bool {
    let class = get_window_class_name(hwnd);
    matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "NotifyIconOverflowWindow"
            | "RustToysBorderOverlay"
    )
}

/// Returns current process Working Set memory usage in Megabytes.
pub fn current_process_memory_mb() -> f32 {
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).is_ok() {
            counters.WorkingSetSize as f32 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

/// Initiates native OS window drag on a frameless custom titlebar.
pub fn begin_window_drag(hwnd: HWND) {
    unsafe {
        let _ = ReleaseCapture();
        SendMessageW(
            hwnd,
            WM_NCLBUTTONDOWN,
            Some(WPARAM(HTCAPTION as usize)),
            Some(LPARAM(0)),
        );
    }
}

pub fn minimize_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

pub fn toggle_maximize_window(hwnd: HWND) -> bool {
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            false
        } else {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            true
        }
    }
}

pub fn bring_window_to_front(hwnd: HWND) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Hides a popup/flyout window from the Windows taskbar and Alt+Tab switcher.
pub fn make_tool_window(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize)) | (WS_EX_TOOLWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Returns the primary monitor's work area (excluding taskbar) in physical pixels.
pub fn get_work_area_rect() -> RECT {
    unsafe {
        let mut rect = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        rect
    }
}

/// Positions a window at the bottom-right corner of the work area (above system tray).
pub fn position_flyout_bottom_right(hwnd: HWND, logical_w: i32, logical_h: i32) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (logical_w as f32 * scale).round() as i32;
        let phys_h = (logical_h as f32 * scale).round() as i32;
        let margin = (12.0 * scale).round() as i32;
        let work = get_work_area_rect();
        let x = (work.right - phys_w - margin).max(work.left);
        let y = (work.bottom - phys_h - margin).max(work.top);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, phys_w, phys_h, SWP_NOZORDER);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

fn centered_origin(parent: RECT, work: RECT, width: i32, height: i32) -> (i32, i32) {
    let x = parent.left + (parent.right - parent.left - width) / 2;
    let y = parent.top + (parent.bottom - parent.top - height) / 2;
    (
        x.clamp(work.left, (work.right - width).max(work.left)),
        y.clamp(work.top, (work.bottom - height).max(work.top)),
    )
}

pub fn center_dialog(dialog: HWND, owner: Option<HWND>) {
    unsafe {
        if IsZoomed(dialog).as_bool() {
            return;
        }
        let parent = owner.and_then(get_window_visible_rect);
        let mut point = POINT::default();
        if let Some(rect) = parent {
            point.x = (rect.left + rect.right) / 2;
            point.y = (rect.top + rect.bottom) / 2;
        } else {
            let _ = GetCursorPos(&mut point);
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let mut rect = RECT::default();
        if GetWindowRect(dialog, &mut rect).is_err() {
            return;
        }
        let (x, y) = centered_origin(
            parent.unwrap_or(info.rcWork),
            info.rcWork,
            rect.right - rect.left,
            rect.bottom - rect.top,
        );
        let _ = SetWindowPos(
            dialog,
            None,
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

#[test]
fn center_handles_negative_monitor_coordinates_and_clipping() {
    let work = RECT {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    assert_eq!(centered_origin(work, work, 780, 540), (-1350, 250));
    let parent = RECT {
        left: -500,
        top: 600,
        right: 80,
        bottom: 1100,
    };
    assert_eq!(centered_origin(parent, work, 780, 540), (-780, 500));
}

/// Physical work area and effective scale of the monitor containing the control.
pub fn popup_monitor(anchor: POINT) -> (RECT, f32) {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            get_work_area_rect()
        };
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        (work, dpi.max(96) as f32 / 96.0)
    }
}

pub fn place_owned_popup(owner: HWND, menu: HWND, x: i32, y: i32) {
    use windows::Win32::UI::WindowsAndMessaging::GWLP_HWNDPARENT;
    unsafe {
        SetWindowLongPtrW(menu, GWLP_HWNDPARENT, owner.0 as isize);
        let _ = SetWindowPos(
            menu,
            None,
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

/// Positions a popup/editor window smartly near the given screen click point (physical px),
/// flipping if near screen edges and clamping strictly inside the target monitor's work area.
pub fn position_window_near_point(
    hwnd: HWND,
    logical_w: i32,
    logical_h: i32,
    click_x: i32,
    click_y: i32,
) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (logical_w as f32 * scale).round() as i32;
        let phys_h = (logical_h as f32 * scale).round() as i32;
        let offset = (16.0 * scale).round() as i32;
        let margin = (12.0 * scale).round() as i32;

        let monitor = MonitorFromPoint(
            POINT {
                x: click_x,
                y: click_y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
            mi.rcWork
        } else {
            get_work_area_rect()
        };

        let mut x = click_x + offset;
        let mut y = click_y + offset;
        if x + phys_w > work.right - margin {
            x = click_x - phys_w - offset;
        }
        if y + phys_h > work.bottom - margin {
            y = click_y - phys_h - offset;
        }

        let max_x = (work.right - phys_w - margin).max(work.left + margin);
        let max_y = (work.bottom - phys_h - margin).max(work.top + margin);
        x = x.clamp(work.left + margin, max_x);
        y = y.clamp(work.top + margin, max_y);

        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            phys_w,
            phys_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemMenuAction {
    Restore,
    Minimize,
    Maximize,
    Close,
    HandledByOs,
}

/// Opens an external HTTP/HTTPS URL in the user's default browser via ShellExecuteW.
pub fn open_external_url(url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = OsStr::new(url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Shows the native Windows titlebar system menu (还原/移动/大小/最小化/最大化/关闭) at cursor.
/// Ensures WS_SYSMENU is present on frameless windows so GetSystemMenu always succeeds.
pub fn show_window_system_menu(hwnd: HWND, is_maximized: bool) -> Option<SystemMenuAction> {
    unsafe {
        let mut hmenu = GetSystemMenu(hwnd, false);
        if hmenu.is_invalid() {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | (WS_SYSMENU.0 as isize));
            hmenu = GetSystemMenu(hwnd, false);
        }
        if hmenu.is_invalid() {
            return None;
        }
        let zoomed = IsZoomed(hwnd).as_bool() || is_maximized;
        let flag = |en: bool| MF_BYCOMMAND | if en { MF_ENABLED } else { MF_GRAYED };
        let _ = EnableMenuItem(hmenu, SC_RESTORE, flag(zoomed));
        let _ = EnableMenuItem(hmenu, SC_MOVE, flag(!zoomed));
        let _ = EnableMenuItem(hmenu, SC_SIZE, flag(!zoomed));
        let _ = EnableMenuItem(hmenu, SC_MAXIMIZE, flag(!zoomed));
        let _ = EnableMenuItem(hmenu, SC_MINIMIZE, MF_BYCOMMAND | MF_ENABLED);
        let _ = EnableMenuItem(hmenu, SC_CLOSE, MF_BYCOMMAND | MF_ENABLED);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);

        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let cmd_u32 = cmd.0 as u32;
        if cmd_u32 == 0 {
            return None;
        }
        match cmd_u32 {
            x if x == SC_RESTORE => Some(SystemMenuAction::Restore),
            x if x == SC_MINIMIZE => Some(SystemMenuAction::Minimize),
            x if x == SC_MAXIMIZE => Some(SystemMenuAction::Maximize),
            x if x == SC_CLOSE => Some(SystemMenuAction::Close),
            _ => {
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_SYSCOMMAND,
                    WPARAM(cmd_u32 as usize),
                    LPARAM(0),
                );
                Some(SystemMenuAction::HandledByOs)
            }
        }
    }
}
