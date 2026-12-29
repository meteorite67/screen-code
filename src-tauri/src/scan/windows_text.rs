//! Windows' own text reader, which is part of Windows 10 and later.

use image::GrayImage;
use windows::core::{Result, HSTRING};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrLine};
use windows::Security::Cryptography::CryptographicBuffer;

use super::printed::{Line, Word};

pub fn read(gray: &GrayImage) -> Vec<Line> {
    try_read(gray).unwrap_or_default()
}

fn try_read(gray: &GrayImage) -> Result<Vec<Line>> {
    // Digits look the same in every language, so any reader will do.
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().or_else(|_| {
        let english = Language::CreateLanguage(&HSTRING::from("en-US"))?;
        OcrEngine::TryCreateFromLanguage(&english)
    })?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &CryptographicBuffer::CreateFromByteArray(gray.as_raw())?,
        BitmapPixelFormat::Gray8,
        gray.width() as i32,
        gray.height() as i32,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;

    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.extend(Line::from_words(&words(&line)?));
    }
    Ok(lines)
}

fn words(line: &OcrLine) -> Result<Vec<Word>> {
    line.Words()?
        .into_iter()
        .map(|word| {
            let place = word.BoundingRect()?;
            Ok(Word {
                text: word.Text()?.to_string(),
                left: place.X,
                right: place.X + place.Width,
                top: place.Y,
                bottom: place.Y + place.Height,
            })
        })
        .collect()
}
