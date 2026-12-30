//! A second opinion from tapirscan, a reader written independently of zxing-cpp.
//!
//! It compares the grey of a whole barcode with what each number would look
//! like, so it reads blurred and shiny ones whose edges cannot be told apart.
//! It is slower, so it is only asked when the quick looks have found nothing.

use tapirscan::{Barcode, Format, Formats, Image, Mode, Scanner, ScannerOptions};

use super::sheet::Sheet;
use super::{as_printed, Code, Point, Source};

/// What it read, and how far that can be relied on.
pub struct Opinion {
    pub code: Code,
    pub trust: Trust,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trust {
    /// Enough by itself, unless our own views disagree.
    Full,
    /// Needs one of our own views or the printed number to say the same.
    Half,
    /// Needs several of them.
    Little,
}

pub fn read(sheet: &Sheet, thorough: bool) -> Vec<Opinion> {
    let mut scanner = Scanner::new(ScannerOptions {
        mode: if thorough { Mode::High } else { Mode::Medium },
        formats: Formats::COMMON | Format::Pdf417 | Format::Aztec,
        // The search already uses a thread for each look.
        parallel: false,
        ..ScannerOptions::default()
    });
    let gray = &sheet.gray;
    let found = scanner.scan(Image::gray(gray.as_raw(), gray.width() as usize, gray.height() as usize));
    found.map_or_else(|_| Vec::new(), |found| found.barcodes.iter().filter_map(|barcode| opinion(barcode, sheet)).collect())
}

fn opinion(barcode: &Barcode, sheet: &Sheet) -> Option<Opinion> {
    let name = match barcode.format {
        Format::Ean13 => "EAN-13",
        Format::Upca => "UPC-A",
        Format::Ean8 => "EAN-8",
        Format::Upce => "UPC-E",
        Format::Code128 => "Code 128",
        Format::Code39 => "Code 39",
        Format::Itf => "ITF",
        Format::QrCode => "QR Code",
        Format::DataMatrix => "Data Matrix",
        Format::Pdf417 => "PDF417",
        Format::Aztec => "Aztec",
        _ => return None,
    };
    // Text with zero bytes cannot go on the clipboard; our own reader deals with it.
    if barcode.text.is_empty() || barcode.text.contains('\0') {
        return None;
    }
    // Tried on random numbers, blurred until nothing could be read: these were
    // the ones that came out wrong now and then. Their bars have few rules, so
    // that much of what is not there passes for them.
    let trust = match barcode.format {
        Format::Ean8 | Format::Upce => Trust::Half,
        Format::Itf if barcode.text.len() == 14 && has_check_digit(&barcode.text) => Trust::Half,
        Format::Itf | Format::Code39 => Trust::Little,
        _ => Trust::Full,
    };
    let (format, text) = as_printed(name.into(), barcode.text.clone());
    let corners = barcode.polygon.map(|[x, y]| sheet.on_screen(Point { x: x as f32, y: y as f32 }));
    Some(Opinion { code: Code { text, format, corners, source: Source::Code }, trust })
}

/// Whether the last digit is what the others say it should be, as on all
/// product and carton numbers.
fn has_check_digit(digits: &str) -> bool {
    let weighed = digits.bytes().rev().enumerate().map(|(i, digit)| {
        let digit = u32::from(digit.wrapping_sub(b'0'));
        if i % 2 == 0 { digit } else { digit * 3 }
    });
    digits.bytes().all(|b| b.is_ascii_digit()) && weighed.sum::<u32>() % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_digits_of_cartons() {
        assert!(has_check_digit("32594079310690"));
        assert!(!has_check_digit("32594079310691"));
        assert!(!has_check_digit("3259407931069x"));
    }
}
