use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(input: &str) -> Option<Self> {
        let s = input.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_hex_lower(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Returns Windows COLORREF (0x00BBGGRR).
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// Returns 0xAARRGGBB packed integer.
    pub const fn to_argb(self, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Convert RGB to HSL: H in [0, 360), S in [0, 100], L in [0, 100].
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;

        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        let l = (max + min) * 0.5;
        let s = if delta == 0.0 {
            0.0
        } else {
            delta / (1.0 - (2.0 * l - 1.0).abs())
        };

        let mut h = if delta == 0.0 {
            0.0
        } else if (max - r).abs() < f32::EPSILON {
            60.0 * (((g - b) / delta) % 6.0)
        } else if (max - g).abs() < f32::EPSILON {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };

        if h < 0.0 {
            h += 360.0;
        }
        if h >= 360.0 {
            h -= 360.0;
        }

        (
            h,
            (s * 100.0).clamp(0.0, 100.0),
            (l * 100.0).clamp(0.0, 100.0),
        )
    }

    /// Convert HSL (H in [0, 360], S in [0, 100], L in [0, 100]) to RGB.
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Self {
        let h = ((h % 360.0) + 360.0) % 360.0;
        let s = (s / 100.0).clamp(0.0, 1.0);
        let l = (l / 100.0).clamp(0.0, 1.0);

        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c * 0.5;

        let (r1, g1, b1) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };

        Self {
            r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        }
    }

    /// Convert RGB to HSV: H in [0, 360), S in [0, 100], V in [0, 100].
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;

        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        let mut h = if delta == 0.0 {
            0.0
        } else if (max - r).abs() < f32::EPSILON {
            60.0 * (((g - b) / delta) % 6.0)
        } else if (max - g).abs() < f32::EPSILON {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        if h < 0.0 {
            h += 360.0;
        }

        let s = if max == 0.0 { 0.0 } else { delta / max };
        (h, s * 100.0, max * 100.0)
    }

    /// Convert RGB to CMYK: C, M, Y, K in [0, 100].
    pub fn to_cmyk(self) -> (u8, u8, u8, u8) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;

        let k = 1.0 - r.max(g).max(b);
        if (1.0 - k).abs() < f32::EPSILON {
            return (0, 0, 0, 100);
        }
        let c = (1.0 - r - k) / (1.0 - k);
        let m = (1.0 - g - k) / (1.0 - k);
        let y = (1.0 - b - k) / (1.0 - k);

        (
            (c * 100.0).round() as u8,
            (m * 100.0).round() as u8,
            (y * 100.0).round() as u8,
            (k * 100.0).round() as u8,
        )
    }

    /// Returns true if dark text has better contrast on top of this color.
    pub fn prefers_dark_text(self) -> bool {
        let luminance = 0.299 * self.r as f32 + 0.587 * self.g as f32 + 0.114 * self.b as f32;
        luminance > 150.0
    }

    /// Generate 5-step PowerToys-style shade strip: [darker2, darker1, base, lighter1, lighter2].
    pub fn generate_shades(self) -> [RgbColor; 5] {
        let (h, s, l) = self.to_hsl();
        [
            Self::from_hsl(h, s, (l - 22.0).max(4.0)),
            Self::from_hsl(h, s, (l - 11.0).max(8.0)),
            self,
            Self::from_hsl(h, s, (l + 11.0).min(94.0)),
            Self::from_hsl(h, s, (l + 22.0).min(98.0)),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorFormat {
    Hex,
    HexLower,
    Rgb,
    Hsl,
    Hsv,
    Cmyk,
    Decimal,
    Argb,
    CssRgb,
    RustRgb,
}

impl ColorFormat {
    pub const ALL: &'static [ColorFormat] = &[
        ColorFormat::Hex,
        ColorFormat::Rgb,
        ColorFormat::Hsl,
        ColorFormat::Hsv,
        ColorFormat::Cmyk,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::HexLower => "hex",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
            Self::Hsv => "HSV",
            Self::Cmyk => "CMYK",
            Self::Decimal => "DEC",
            Self::Argb => "ARGB",
            Self::CssRgb => "CSS",
            Self::RustRgb => "Rust",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::HexLower => "hex_lower",
            Self::Rgb => "rgb",
            Self::Hsl => "hsl",
            Self::Hsv => "hsv",
            Self::Cmyk => "cmyk",
            Self::Decimal => "decimal",
            Self::Argb => "argb",
            Self::CssRgb => "css_rgb",
            Self::RustRgb => "rust_rgb",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| f.id() == id)
    }

    pub fn format(self, c: RgbColor) -> String {
        match self {
            Self::Hex => format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b),
            Self::HexLower => format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b),
            Self::Rgb => format!("rgb({}, {}, {})", c.r, c.g, c.b),
            Self::Hsl => {
                let (h, s, l) = c.to_hsl();
                format!(
                    "hsl({}, {}%, {}%)",
                    h.round() as u16,
                    s.round() as u8,
                    l.round() as u8
                )
            }
            Self::Hsv => {
                let (h, s, v) = c.to_hsv();
                format!(
                    "hsv({}, {}%, {}%)",
                    h.round() as u16,
                    s.round() as u8,
                    v.round() as u8
                )
            }
            Self::Cmyk => {
                let (cy, m, y, k) = c.to_cmyk();
                format!("cmyk({}%, {}%, {}%, {}%)", cy, m, y, k)
            }
            Self::Decimal => format!(
                "{}",
                ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32)
            ),
            Self::Argb => format!("#FF{:02X}{:02X}{:02X}", c.r, c.g, c.b),
            Self::CssRgb => format!("rgb({} {} {})", c.r, c.g, c.b),
            Self::RustRgb => format!("RgbColor::new({}, {}, {})", c.r, c.g, c.b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = RgbColor::from_hex("#0078D4").unwrap();
        assert_eq!(c, RgbColor::new(0, 120, 212));
        assert_eq!(c.to_hex(), "#0078D4");
    }

    #[test]
    fn hsl_roundtrip() {
        let c = RgbColor::new(0, 120, 212);
        let (h, s, l) = c.to_hsl();
        let back = RgbColor::from_hsl(h, s, l);
        assert!((back.r as i16 - c.r as i16).abs() <= 1);
        assert!((back.g as i16 - c.g as i16).abs() <= 1);
        assert!((back.b as i16 - c.b as i16).abs() <= 1);
    }

    #[test]
    fn formats_work() {
        let c = RgbColor::new(255, 0, 128);
        assert_eq!(ColorFormat::Hex.format(c), "ff0080");
        assert_eq!(ColorFormat::Rgb.format(c), "rgb(255, 0, 128)");
        assert_eq!(ColorFormat::Cmyk.format(c), "cmyk(0%, 100%, 50%, 0%)");
    }
}
