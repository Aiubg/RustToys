use crate::to_wide;
use std::io;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APP: PCWSTR = w!("RustToys");

fn present(status: WIN32_ERROR) -> io::Result<bool> {
    match status {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        err => Err(io::Error::from_raw_os_error(err.0 as i32)),
    }
}

pub fn is_autostart_enabled() -> io::Result<bool> {
    present(unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            APP,
            RRF_RT_ANY,
            None,
            None,
            None,
        )
    })
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    if !enabled {
        return present(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, APP) }).map(|_| ());
    }
    let exe = std::env::current_exe()?;
    let args = to_wide(&format!("\"{}\"", exe.display()));
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            APP,
            REG_SZ.0,
            Some(args.as_ptr().cast()),
            size_of_val(args.as_slice()) as u32,
        )
    };
    status
        .ok()
        .map_err(|_| io::Error::from_raw_os_error(status.0 as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

    #[test]
    fn missing_and_inaccessible_are_distinct() {
        assert!(!present(ERROR_FILE_NOT_FOUND).unwrap());
        assert!(present(ERROR_SUCCESS).unwrap());
        assert_eq!(
            present(ERROR_ACCESS_DENIED).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
