use std::ptr::{null, null_mut};
use windows::{
    Win32::{Foundation::E_FAIL, Graphics::GdiPlus as gdip},
    core::{Error, Result},
};

const ARGB32: i32 = 0x26200A; // GDI+ PixelFormat32bppARGB, BGRA in memory.

pub(super) struct Layout {
    pub width: u32,
    pub height: u32,
    scaled_width: u32,
    scaled_height: u32,
    x: u32,
    y: u32,
}

impl Layout {
    pub fn new(width: u32, height: u32, limit: u32, word: bool) -> Self {
        let longest = width.max(height) as f64;
        let limit = limit as f64;
        let scale = if !word && longest * 1.5 <= limit {
            1.5
        } else {
            (limit / longest).min(1.)
        };
        let axis = |length: u32| {
            let scaled = ((length as f64 * scale).round_ties_even() as u32).max(1);
            if scaled < 64 {
                (scaled, 80, 8)
            } else {
                (scaled, scaled, 0)
            }
        };
        let (scaled_width, width, x) = axis(width);
        let (scaled_height, height, y) = axis(height);
        Self {
            width,
            height,
            scaled_width,
            scaled_height,
            x,
            y,
        }
    }

    pub fn map_point(&self, x: u32, y: u32, width: u32, height: u32) -> (f32, f32) {
        (
            x as f32 * self.scaled_width as f32 / width as f32 + self.x as f32,
            y as f32 * self.scaled_height as f32 / height as f32 + self.y as f32,
        )
    }

    pub fn draw(&self, pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
        assert_eq!(pixels.len(), width as usize * height as usize * 4);
        let mut output = vec![0; self.width as usize * self.height as usize * 4];
        let startup = gdip::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0;
        // Both scan buffers outlive the native bitmaps. Graphics must be released first.
        unsafe {
            check(gdip::GdiplusStartup(&mut token, &startup, null_mut()))?;
            let _session = Session(token);
            let source = Bitmap::new(pixels.as_ptr(), width, height)?;
            let target = Bitmap::new(output.as_mut_ptr(), self.width, self.height)?;
            let mut graphics = null_mut();
            check(gdip::GdipGetImageGraphicsContext(
                target.0.cast(),
                &mut graphics,
            ))?;
            let graphics = Graphics(graphics);
            check(gdip::GdipGraphicsClear(
                graphics.0,
                u32::from_le_bytes(pixels[..4].try_into().unwrap()),
            ))?;
            check(gdip::GdipSetInterpolationMode(
                graphics.0,
                gdip::InterpolationModeHighQualityBicubic,
            ))?;
            check(gdip::GdipSetPixelOffsetMode(
                graphics.0,
                gdip::PixelOffsetModeHighQuality,
            ))?;
            check(gdip::GdipDrawImageRectRectI(
                graphics.0,
                source.0.cast(),
                self.x as i32,
                self.y as i32,
                self.scaled_width as i32,
                self.scaled_height as i32,
                0,
                0,
                width as i32,
                height as i32,
                gdip::UnitPixel,
                null(),
                0,
                null_mut(),
            ))?;
        }
        Ok(output)
    }
}

fn check(status: gdip::Status) -> Result<()> {
    if status == gdip::Ok {
        Ok(())
    } else {
        Err(Error::new(
            E_FAIL,
            format!("GDI+ image preparation failed ({})", status.0),
        ))
    }
}

struct Session(usize);
struct Bitmap(*mut gdip::GpBitmap);
struct Graphics(*mut gdip::GpGraphics);

impl Bitmap {
    unsafe fn new(buffer: *const u8, width: u32, height: u32) -> Result<Self> {
        let mut bitmap = null_mut();
        unsafe {
            check(gdip::GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                (width * 4) as i32,
                ARGB32,
                Some(buffer),
                &mut bitmap,
            ))?;
        }
        Ok(Self(bitmap))
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            gdip::GdipDeleteGraphics(self.0);
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            gdip::GdipDisposeImage(self.0.cast());
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            gdip::GdiplusShutdown(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_size_fallback_and_word_mapping() {
        let small = Layout::new(101, 19, 4096, false);
        assert_eq!(
            (small.width, small.height, small.x, small.y),
            (152, 80, 0, 8)
        );
        assert_eq!(Layout::new(3000, 2000, 4096, false).width, 3000);
        let large = Layout::new(8192, 2160, 4096, true);
        assert_eq!(large.map_point(512, 440, 8192, 2160), (256., 220.));
        assert_eq!(Layout::new(100, 100, 4096, true).width, 100);
    }

    #[test]
    fn small_bitmap_gets_background_padding_and_keeps_bgra_channels() {
        let mut input = [17, 33, 99, 255].repeat(40 * 20);
        for r in 4..16 {
            input[(r * 40 + 6) * 4..(r * 40 + 30) * 4].fill(255);
        }
        let layout = Layout::new(40, 20, 4096, false);
        let result = layout.draw(&input, 40, 20).unwrap();
        assert_eq!(result.len(), 80 * 80 * 4);
        assert_eq!(&result[..4], &input[..4]);
        let middle = (22 * 80 + 32) * 4;
        assert_eq!(&result[middle..middle + 4], &[255; 4]);
    }
}
