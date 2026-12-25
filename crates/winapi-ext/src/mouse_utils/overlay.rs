use super::gpu_spotlight::mark_not_fullscreen;
use crate::bitmap::Bitmap;
use rusttoys_core::{MouseUtilitiesSettings, RgbColor};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, ShowWindow, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindow,
    UpdateLayeredWindowIndirect, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

#[derive(Default)]
pub(super) struct Layer(Option<Surface>);

struct Surface {
    hwnd: HWND,
    size: SIZE,
    bitmap: Bitmap,
    shown: bool,
    last_alpha: Option<u8>,
    highlight: Option<(RgbColor, f32, u8)>,
    mask: Option<(u32, RECT)>,
    ring: Option<(RgbColor, f32, u8, u8)>,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Surface {
    fn new(size: SIZE) -> windows::core::Result<Self> {
        let bitmap = Bitmap::new(size)?;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            size,
            bitmap,
            shown: false,
            last_alpha: None,
            highlight: None,
            mask: None,
            ring: None,
        })
    }

    // A held click only moves. Let DWM reuse the existing layered bitmap.
    fn move_to(&self, pt: POINT) -> bool {
        self.shown
            && unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    pt.x,
                    pt.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .is_ok()
            }
    }

    fn present(&mut self, origin: POINT, alpha: u8) {
        self.present_dirty(origin, alpha, None);
    }

    fn present_dirty(&mut self, origin: POINT, alpha: u8, dirty: Option<RECT>) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let src_pt = POINT::default();
        unsafe {
            let result = if self.shown
                && self.last_alpha == Some(alpha)
                && let Some(rect) = dirty
                && rect.right > rect.left
                && rect.bottom > rect.top
            {
                let info = UPDATELAYEREDWINDOWINFO {
                    cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    hdcDst: HDC::default(),
                    pptDst: &origin,
                    psize: &self.size,
                    hdcSrc: self.bitmap.dc,
                    pptSrc: &src_pt,
                    crKey: COLORREF(0),
                    pblend: &blend,
                    dwFlags: ULW_ALPHA,
                    prcDirty: &rect,
                };
                UpdateLayeredWindowIndirect(self.hwnd, &info).ok()
            } else {
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&origin),
                    Some(&self.size),
                    Some(self.bitmap.dc),
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
            };
            if let Err(error) = result {
                crate::trace_error("mouse overlay", error);
                return;
            }
            self.last_alpha = Some(alpha);
            if !self.shown {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                if self.mask.is_some() {
                    mark_not_fullscreen(self.hwnd);
                }
                self.shown = true;
            }
        }
    }
}

fn opacity(percent: u8) -> f32 {
    f32::from(percent) / 100.0
}

fn alpha(value: f32) -> u8 {
    (value * 255.0).round() as u8
}

// UpdateLayeredWindow expects premultiplied BGRA.
fn pixel(color: RgbColor, coverage: f32) -> u32 {
    let channel = |c: u8| (f32::from(c) * coverage).round() as u8;
    RgbColor::new(channel(color.r), channel(color.g), channel(color.b)).to_argb(alpha(coverage))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// PowerToys uses a narrow, fixed antialiasing transition, not a percentage
// of the circle radius. Keep the entire transition inside the selected radius.
fn spotlight_mask(distance: f32, radius: f32) -> f32 {
    let feather = if radius >= 300.0 { 2.0 } else { 1.0 };
    (1.0 + (distance - radius) / feather).clamp(0.0, 1.0)
}

pub(super) struct Mask {
    pub background: RgbColor,
    pub tint: RgbColor,
    pub radius: f32,
    pub opacity: u8,
}

impl Layer {
    pub(super) fn visible(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.shown)
    }

    pub(super) fn hide(&mut self) {
        self.0 = None;
    }

    fn surface(&mut self, cx: i32, cy: i32) -> Option<&mut Surface> {
        if self
            .0
            .as_ref()
            .is_none_or(|s| s.size.cx != cx || s.size.cy != cy)
        {
            self.0 = match Surface::new(SIZE { cx, cy }) {
                Ok(surface) => Some(surface),
                Err(error) => {
                    crate::trace_error("create mouse overlay", error);
                    None
                }
            };
        }
        self.0.as_mut()
    }

    pub(super) fn spotlight(&mut self, mask: Mask, bounds: RECT, pt: POINT, fade: f32) {
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let Some(surface) = self.surface(width, height) else {
            return;
        };
        let buf = surface.bitmap.pixels();
        let bg = mask.background;
        let tint = mask.tint;
        let strength = opacity(mask.opacity);
        let fill = pixel(bg, strength);
        // Restore only the previous aperture while the pointer is moving.
        let prev_rect = surface
            .mask
            .and_then(|(old, rect)| (old == fill).then_some(rect));
        if let Some(rect) = prev_rect {
            for y in rect.top..rect.bottom {
                let offset = y as usize * width as usize;
                buf[offset + rect.left as usize..offset + rect.right as usize].fill(fill);
            }
        } else {
            buf.fill(fill);
        }

        // Limit radial math to the area touched by the feathered circle,
        // skipping `sqrt` for interior/exterior pixels via squared distance.
        let radius = mask.radius.clamp(1.0, 8192.0);
        let feather = if radius >= 300.0 { 2.0 } else { 1.0 };
        let inner = (radius - feather).max(0.0);
        let inner_sq = inner * inner;
        let outer_sq = radius * radius;
        let reach = radius.ceil() as i32;
        let cx = pt.x - bounds.left;
        let cy = pt.y - bounds.top;
        let left = (cx - reach).clamp(0, width);
        let right = (cx + reach + 1).clamp(0, width);
        let top = (cy - reach).clamp(0, height);
        let bottom = (cy + reach + 1).clamp(0, height);
        let next_rect = RECT {
            left,
            top,
            right,
            bottom,
        };
        surface.mask = Some((fill, next_rect));
        for y in top..bottom {
            let offset = y as usize * width as usize;
            let row = &mut buf[offset + left as usize..offset + right as usize];
            let dy = (y - cy) as f32;
            let dy_sq = dy * dy;
            for (i, value) in row.iter_mut().enumerate() {
                let dx = (left + i as i32 - cx) as f32;
                let dist_sq = dx * dx + dy_sq;
                if dist_sq <= inner_sq {
                    *value = 0;
                } else if dist_sq < outer_sq {
                    let t = spotlight_mask(dist_sq.sqrt(), radius);
                    let weight = 0.8 * t * (1.0 - t);
                    let mix = |a: u8, b: u8| {
                        (f32::from(a) * (1.0 - weight) + f32::from(b) * weight).round() as u8
                    };
                    let color =
                        RgbColor::new(mix(bg.r, tint.r), mix(bg.g, tint.g), mix(bg.b, tint.b));
                    *value = pixel(color, t * strength);
                }
            }
        }
        let dirty = prev_rect.map(|old| RECT {
            left: old.left.min(next_rect.left),
            top: old.top.min(next_rect.top),
            right: old.right.max(next_rect.right),
            bottom: old.bottom.max(next_rect.bottom),
        });
        let origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        surface.present_dirty(origin, alpha(smooth(fade)), dirty);
    }

    pub(super) fn highlight(
        &mut self,
        color: RgbColor,
        pt: POINT,
        radius: f32,
        strength: u8,
        fade: f32,
    ) {
        let radius = radius.clamp(1.0, 1024.0);
        let half = radius.ceil() as i32;
        let side = 2 * half + 1;
        let Some(surface) = self.surface(side, side) else {
            return;
        };
        let origin = POINT {
            x: pt.x - half,
            y: pt.y - half,
        };
        let opacity = alpha(opacity(strength) * smooth(fade));
        if let Some((old_color, old_radius, old_opacity)) = surface.highlight
            && old_color == color
            && old_radius == radius
        {
            if old_opacity == opacity && surface.move_to(origin) {
                return;
            }
        } else {
            for (y, row) in surface
                .bitmap
                .pixels()
                .chunks_exact_mut(side as usize)
                .enumerate()
            {
                let dy = (y as i32 - half) as f32;
                for (x, value) in row.iter_mut().enumerate() {
                    let dx = (x as i32 - half) as f32;
                    let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    *value = pixel(color, coverage);
                }
            }
        }
        surface.present(origin, opacity);
        surface.highlight = Some((color, radius, opacity));
    }

    pub(super) fn ripple(
        &mut self,
        cfg: &MouseUtilitiesSettings,
        button: usize,
        pt: POINT,
        scale: f32,
        progress: Option<f32>,
    ) {
        let color = if button == 0 {
            cfg.highlighter_left_color
        } else {
            cfg.highlighter_right_color
        };
        let size = (cfg.ripple_size as f32 * scale).min(900.);
        let intensity = cfg.ripple_intensity;
        let power = f32::from(intensity) / 100.;
        let half = (size * if progress.is_some() { 1.4 } else { 0.36 }).ceil() as i32 + 2;
        let side = 2 * half + 1;
        let Some(surface) = self.surface(side, side) else {
            return;
        };
        let origin = POINT {
            x: pt.x - half,
            y: pt.y - half,
        };
        let cache = (color, size, intensity, cfg.highlighter_opacity);
        let t = progress.unwrap_or(0.);
        let gain = opacity(cfg.highlighter_opacity);
        if progress.is_none() && surface.ring == Some(cache) && surface.move_to(origin) {
            return;
        }
        let eased = 1. - (1. - t).powi(3);
        let radius = size * (0.2 + 0.85 * eased);
        let glow = size * (0.3 + 1.1 * eased);
        let thickness = (size * (0.035 + power * 0.045)).max(2.25) * 0.5;
        let pulse = progress.is_some() && button == 1 && cfg.ripple_release_pulse;
        let span = size * (0.55 + 0.50 * eased) * 0.85;
        let arm = (size * (0.025 + power * 0.03)).max(1.25) * 0.5;
        let reach = (glow.max(if pulse { span } else { 0. }).ceil() as i32 + 2).min(half);
        let buf = surface.bitmap.pixels();
        for y in -reach..=reach {
            let start = ((half + y) * side + half - reach) as usize;
            for (x, value) in
                (-reach..=reach).zip(&mut buf[start..start + (2 * reach + 1) as usize])
            {
                let dx = x.abs() as f32;
                let dy = y.abs() as f32;
                let distance = (dx * dx + dy * dy).sqrt();
                let mut ink = thickness + 0.5 - (distance - radius).abs();
                if pulse {
                    ink = ink.max((arm + 0.5 - dx.min(dy)).min(span + 0.5 - dx.max(dy)));
                }
                let halo = (glow + 0.5 - distance).clamp(0., 1.) * 0.30 * power;
                let ring = ink.clamp(0., 1.) * (0.18 + power * 0.78).min(1.);
                *value = pixel(color, ring + (1. - ring) * halo);
            }
        }
        surface.present(origin, alpha(gain * (1. - t).powi(2)));
        surface.ring = progress.is_none().then_some(cache);
    }

    pub(super) fn strip(
        &mut self,
        cfg: &MouseUtilitiesSettings,
        bounds: RECT,
        pt: POINT,
        scale: f32,
        vertical: bool,
    ) {
        let thickness = (cfg.crosshairs_thickness as f32 * scale)
            .round()
            .clamp(1.0, 256.0) as i32;
        let short = thickness + 4;
        let radius = (cfg.crosshairs_center_radius as f32 * scale).min(8192.0);
        let (length, center, origin) = if vertical {
            let origin = POINT {
                x: pt.x - short / 2,
                y: bounds.top,
            };
            (bounds.bottom - bounds.top, pt.y - bounds.top, origin)
        } else {
            let origin = POINT {
                x: bounds.left,
                y: pt.y - short / 2,
            };
            (bounds.right - bounds.left, pt.x - bounds.left, origin)
        };
        let (width, height) = if vertical {
            (short, length)
        } else {
            (length, short)
        };
        let Some(surface) = self.surface(width, height) else {
            return;
        };
        let buf = surface.bitmap.pixels();
        buf.fill(0);
        let line = cfg.crosshairs_color.to_argb(255);
        let border = cfg.crosshairs_border_color.to_argb(255);
        // Each scanline intersects the circular gap at a different chord.
        for across in 1..short - 1 {
            let d = across as f32 - (short - 1) as f32 * 0.5;
            let gap = (radius * radius - d * d).max(0.0).sqrt().ceil() as i32;
            let rim = across == 1 || across == short - 2;
            for along in 0..length {
                let distance = (along - center).abs();
                if distance < gap {
                    continue;
                }
                let index = if vertical {
                    along * width + across
                } else {
                    across * width + along
                };
                buf[index as usize] = if rim || (gap > 0 && distance == gap) {
                    border
                } else {
                    line
                };
            }
        }
        surface.present(origin, alpha(opacity(cfg.crosshairs_opacity)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_only_antialiases_the_outer_one_or_two_pixels() {
        for (radius, feather) in [(10., 1.), (125., 1.), (300., 2.), (625., 2.)] {
            assert_eq!(spotlight_mask(radius - feather, radius), 0.0);
            assert_eq!(spotlight_mask(radius - feather / 2., radius), 0.5);
            assert_eq!(spotlight_mask(radius, radius), 1.0);
        }
    }
}
