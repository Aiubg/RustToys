//! Windows OCR and formatting adapted from PowerToys v0.102.3101 PowerOCR.Core (MIT).
mod bitmap;
mod format;

use rusttoys_core::CaptureMode;
use windows::{
    Globalization::{Language, LanguageLayoutDirection},
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::{OcrEngine, OcrResult},
    Storage::Streams::DataWriter,
    Win32::{
        Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::{Error, HSTRING, Result},
};

pub struct Recognizer {
    pub tag: String,
    pub name: String,
    abbreviation: String,
}

pub fn languages() -> Result<Vec<Recognizer>> {
    let available = OcrEngine::AvailableRecognizerLanguages()?;
    let mut langs = Vec::new();
    for i in 0..available.Size()? {
        let lang = available.GetAt(i)?;
        langs.push(Recognizer {
            tag: lang.LanguageTag()?.to_string_lossy(),
            name: lang.NativeName()?.to_string_lossy(),
            abbreviation: lang.AbbreviatedName()?.to_string_lossy(),
        });
    }
    langs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(langs)
}

fn match_language(langs: &[Recognizer], tag: &HSTRING) -> Result<Option<usize>> {
    let lang = Language::CreateLanguage(tag)?;
    let tag = lang.LanguageTag()?.to_string_lossy();
    let code = lang.AbbreviatedName()?.to_string_lossy();
    Ok(langs
        .iter()
        .position(|l| l.tag.eq_ignore_ascii_case(&tag))
        .or_else(|| {
            langs
                .iter()
                .position(|l| l.abbreviation.eq_ignore_ascii_case(&code))
        }))
}

pub fn selected_language(langs: &[Recognizer], preferred: &str) -> Result<usize> {
    if let Some(index) = langs.iter().position(|l| {
        l.tag.eq_ignore_ascii_case(preferred) || l.name.eq_ignore_ascii_case(preferred)
    }) {
        return Ok(index);
    }
    if preferred.is_empty() {
        let mut name = [0; 85];
        let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage().into(), Some(&mut name), 0) };
        if n == 0 {
            return Err(Error::from_thread());
        }
        if let Some(index) = match_language(langs, &HSTRING::from_wide(&name[..n as usize - 1]))? {
            return Ok(index);
        }
    }
    let input = Language::CurrentInputMethodLanguageTag()?;
    if !input.is_empty()
        && let Some(index) = match_language(langs, &input)?
    {
        return Ok(index);
    }
    Ok(0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Region(CaptureMode),
    Word(u32, u32),
}

pub fn recognize(
    bgra: &[u8],
    width: u32,
    height: u32,
    language: &str,
    target: Target,
) -> Result<String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = read_bitmap(bgra, width, height, language, target);
    unsafe { RoUninitialize() };
    result
}

fn read_bitmap(
    bgra: &[u8],
    width: u32,
    height: u32,
    language: &str,
    target: Target,
) -> Result<String> {
    let lang = Language::CreateLanguage(&HSTRING::from(language))?;
    let engine = OcrEngine::TryCreateFromLanguage(&lang)?;
    let layout = bitmap::Layout::new(
        width,
        height,
        OcrEngine::MaxImageDimension()?,
        matches!(target, Target::Word(..)),
    );
    let writer = DataWriter::new()?;
    if (width, height) == (layout.width, layout.height) {
        writer.WriteBytes(bgra)?;
    } else {
        writer.WriteBytes(&layout.draw(bgra, width, height)?)?;
    }
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        layout.width as i32,
        layout.height as i32,
        BitmapAlphaMode::Ignore,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    match target {
        Target::Word(x, y) => clicked_word(&result, layout.map_point(x, y, width, height)),
        Target::Region(mode) => format_document(&result, &lang, mode),
    }
}

fn clicked_word(result: &OcrResult, (x, y): (f32, f32)) -> Result<String> {
    let lines = result.Lines()?;
    for i in 0..lines.Size()? {
        let words = lines.GetAt(i)?.Words()?;
        for j in 0..words.Size()? {
            let word = words.GetAt(j)?;
            let r = word.BoundingRect()?;
            if x >= r.X && x <= r.X + r.Width && y >= r.Y && y <= r.Y + r.Height {
                return Ok(word.Text()?.to_string_lossy());
            }
        }
    }
    Ok(String::new())
}

fn format_document(result: &OcrResult, lang: &Language, mode: CaptureMode) -> Result<String> {
    let tag = lang.LanguageTag()?.to_string_lossy();
    let cjk = tag.starts_with("zh") || tag.starts_with("ja");
    let rtl = lang.LayoutDirection()? == LanguageLayoutDirection::Rtl;
    let lines = result.Lines()?;
    let mut text = Vec::new();
    let mut cells = Vec::new();
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        let mut words = Vec::new();
        let mut bounds = None;
        if cjk || mode == CaptureMode::Table {
            let tokens = line.Words()?;
            for j in 0..tokens.Size()? {
                let word = tokens.GetAt(j)?;
                if cjk {
                    words.push(word.Text()?.to_string_lossy());
                }
                if mode == CaptureMode::Table {
                    let rect = word.BoundingRect()?;
                    bounds = Some(bounds.map_or(rect, |b| format::union(b, rect)));
                }
            }
        }
        if cjk && mode == CaptureMode::SingleLine {
            text.extend(words);
            continue;
        }
        let value = if cjk {
            format::join_cjk(words.iter().map(String::as_str))
        } else {
            line.Text()?.to_string_lossy()
        };
        if mode == CaptureMode::Table {
            if let Some(rect) = bounds
                && rect.Width > 0.
                && rect.Height > 0.
            {
                cells.push((rect, value));
            }
        } else if rtl {
            text.push(
                value
                    .split(' ')
                    .rev()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        } else {
            text.push(value);
        }
    }
    Ok(match mode {
        CaptureMode::Table => format::table(cells, cjk),
        CaptureMode::Normal => text.join("\r\n").trim().to_owned(),
        CaptureMode::SingleLine if cjk => format::join_cjk(text.iter().map(String::as_str))
            .trim()
            .to_owned(),
        CaptureMode::SingleLine => format::single_line(&text.join(" ")).trim().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_saved_language_even_when_input_language_differs() {
        let langs = [
            Recognizer {
                tag: "en-US".into(),
                name: "English (United States)".into(),
                abbreviation: "ENU".into(),
            },
            Recognizer {
                tag: "zh-Hans-CN".into(),
                name: "中文(中华人民共和国)".into(),
                abbreviation: "CHS".into(),
            },
        ];
        assert_eq!(selected_language(&langs, "zh-Hans-CN").unwrap(), 1);
        assert_eq!(
            selected_language(&langs, "中文(中华人民共和国)").unwrap(),
            1
        );
        assert_eq!(selected_language(&langs, "en-US").unwrap(), 0);
    }
}
