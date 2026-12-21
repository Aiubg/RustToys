use crate::to_wide;
use rusttoys_core::RgbColor;
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmGetColorizationColor, DwmSetWindowAttribute,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
use windows::core::{BOOL, PCWSTR};

/// Windows 11 WinUI 3 system accent ramp resolved from the Explorer AccentPalette registry key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentPalette {
    /// Light mode `AccentFillColorDefault` (`SystemAccentColorDark1`).
    pub light_accent: RgbColor,
    /// Light mode hover (`SystemAccentColorDark2` / deeper tone).
    pub light_hover: RgbColor,
    /// Dark mode `AccentFillColorDefault` (`SystemAccentColorLight2`).
    pub dark_accent: RgbColor,
    /// Dark mode hover (`SystemAccentColorLight1` / brighter-or-softer tone).
    pub dark_hover: RgbColor,
}

impl Default for AccentPalette {
    fn default() -> Self {
        Self {
            light_accent: RgbColor::new(0x00, 0x5F, 0xB8),
            light_hover: RgbColor::new(0x00, 0x4E, 0x99),
            dark_accent: RgbColor::new(0x60, 0xCD, 0xFF),
            dark_hover: RgbColor::new(0x78, 0xD5, 0xFF),
        }
    }
}

fn parse_accent_palette(bytes: &[u8]) -> Option<AccentPalette> {
    if bytes.len() < 24 {
        return None;
    }
    let slot = |idx: usize| RgbColor::new(bytes[idx * 4], bytes[idx * 4 + 1], bytes[idx * 4 + 2]);
    // Windows 11 Explorer AccentPalette layout (8 RGBA entries):
    // 0: Light3, 1: Light2 (WinUI dark accent), 2: Light1, 3: Base,
    // 4: Dark1 (WinUI light accent), 5: Dark2, 6: Dark3
    let dark_accent = slot(1);
    let dark_hover = slot(0);
    let light_accent = slot(4);
    let light_hover = slot(5);
    Some(AccentPalette {
        light_accent,
        light_hover,
        dark_accent,
        dark_hover,
    })
}

/// Reads the Windows 11 WinUI 3 accent palette from `HKCU\...\Explorer\Accent\AccentPalette`.
pub fn system_accent_palette() -> AccentPalette {
    unsafe {
        let key_w = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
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
            return AccentPalette::default();
        }
        let val_w = to_wide("AccentPalette");
        let mut buf = [0u8; 32];
        let mut size = buf.len() as u32;
        let mut kind = REG_VALUE_TYPE(0);
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            parse_accent_palette(&buf[..size as usize]).unwrap_or_default()
        } else {
            AccentPalette::default()
        }
    }
}

pub fn animations_enabled() -> bool {
    let mut enabled = BOOL::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled.as_bool()
    }
}

/// Returns `true` if Windows display UI language is Chinese (primary LANGID == 0x04).
pub fn is_system_chinese() -> bool {
    unsafe {
        let lang_id = GetUserDefaultUILanguage();
        (lang_id & 0x03FF) == 0x04
    }
}

/// Returns `true` if Windows Apps theme is set to Dark Mode.
pub fn is_system_dark_mode() -> bool {
    unsafe {
        let key_w = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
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
            return true;
        }
        let val_w = to_wide("AppsUseLightTheme");
        let mut data: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_VALUE_TYPE(0);
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok { data == 0 } else { true }
    }
}

/// Reads Windows DWM Accent Color, falling back to Fluent Blue (#0078D4).
pub fn system_accent_color() -> RgbColor {
    unsafe {
        let mut color: u32 = 0;
        let mut opaque = windows::core::BOOL(0);
        if DwmGetColorizationColor(&mut color, &mut opaque).is_ok() {
            let r = ((color >> 16) & 0xFF) as u8;
            let g = ((color >> 8) & 0xFF) as u8;
            let b = (color & 0xFF) as u8;
            return RgbColor::new(r, g, b);
        }
    }
    RgbColor::new(0, 120, 212)
}

/// Applies Windows 11 dark titlebar / DWM frame attribute to an HWND.
pub fn set_window_dark_titlebar(hwnd: HWND, dark: bool) {
    unsafe {
        let value: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Applies native Windows 11 rounded corners and subtle DWM drop shadow to a frameless window.
pub fn set_window_rounded_corners(hwnd: HWND) {
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_explorer_accent_palette_slots() {
        let mut raw = [0u8; 32];
        // slot 0 (Light3)
        raw[0..3].copy_from_slice(&[0xD1, 0xE7, 0xE9]);
        // slot 1 (Light2 -> dark accent)
        raw[4..7].copy_from_slice(&[0xB0, 0xC6, 0xCB]);
        // slot 4 (Dark1 -> light accent)
        raw[16..19].copy_from_slice(&[0x4C, 0x5F, 0x6B]);
        // slot 5 (Dark2 -> light hover)
        raw[20..23].copy_from_slice(&[0x31, 0x3F, 0x4C]);

        let parsed = parse_accent_palette(&raw).unwrap();
        assert_eq!(parsed.light_accent, RgbColor::new(0x4C, 0x5F, 0x6B));
        assert_eq!(parsed.light_hover, RgbColor::new(0x31, 0x3F, 0x4C));
        assert_eq!(parsed.dark_accent, RgbColor::new(0xB0, 0xC6, 0xCB));
        assert_eq!(parsed.dark_hover, RgbColor::new(0xD1, 0xE7, 0xE9));
        assert!(parse_accent_palette(&raw[..12]).is_none());
    }
}
