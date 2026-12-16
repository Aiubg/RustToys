use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "RustToys";

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let key_w = to_wide(RUN_KEY);
        let mut hkey = Default::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let val_w = to_wide(APP_VALUE_NAME);
        let exists = RegQueryValueExW(hkey, PCWSTR(val_w.as_ptr()), None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        let key_w = to_wide(RUN_KEY);
        let mut hkey = Default::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            Some(0),
            KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let val_w = to_wide(APP_VALUE_NAME);
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let cmd_w = to_wide(&cmd);
            let bytes = std::slice::from_raw_parts(
                cmd_w.as_ptr() as *const u8,
                cmd_w.len() * std::mem::size_of::<u16>(),
            );
            RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        result
    }
}
