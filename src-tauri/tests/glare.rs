//! Photos of labels with a line of glare over the code, made up here. Larger
//! sets with every kind of damage come from examples/hard.

use image::{imageops, GrayImage, ImageBuffer, Luma, Rgba, RgbaImage};
use screen_code::scan::read_at;
use zxingcpp::BarcodeFormat as F;

/// Light as it reaches the lens. White paper gives `PAPER`; everything above
/// `CLIPS` is the same white to the camera, so there black print is lost.
const PAPER: f32 = 9000.0;
const INK: f32 = 500.0;
const CLIPS: f32 = 15000.0;

/// Which way the line runs. The bars of an upright barcode run at 90 degrees.
const ALONG: f32 = 88.0;
const ACROSS: f32 = 3.0;
const DIAGONAL: f32 = 35.0;

struct Glare {
    degrees: f32,
    /// In bars or squares of the code.
    width: f32,
    /// Brightest spot, where white paper is 1.
    strength: f32,
}

/// How far the middle of the line is from the middle of the code, in squares.
const OFF: f32 = 4.0;

/// A photo of a code with a line of glare, slightly out of focus and with noise.
fn photo(format: F, options: &str, text: &str, square: i32, glare: &Glare) -> RgbaImage {
    let writer = zxingcpp::write().scale(square).add_quiet_zones(true);
    let code = zxingcpp::create(format).options(options).from_str(text).and_then(|code| code.to_image_with(&writer)).expect("a code");
    let code = GrayImage::from_raw(code.width() as u32, code.height() as u32, code.data()).expect("its size");
    let (left, top) = (800 - code.width() / 2, 500 - code.height() / 2);
    let (sin, cos) = glare.degrees.to_radians().sin_cos();
    let light = ImageBuffer::from_fn(1600, 1000, |x: u32, y: u32| {
        let print = (x >= left && y >= top).then(|| code.get_pixel_checked(x - left, y - top)).flatten();
        let own = if print.is_some_and(|level| level.0[0] < 128) { INK } else { PAPER };
        let across = ((y as f32 - 500.0) * cos - (x as f32 - 800.0) * sin) / square as f32 - OFF;
        let inside = (glare.width / 2.0 - across.abs()) / 0.3;
        Luma([(own + PAPER * glare.strength / (1.0 + (-inside).exp())).min(65535.0) as u16])
    });
    // The lens comes before the sensor, so glare spreads before it is cut off.
    let light = imageops::blur(&light, square as f32 * 0.35);
    let mut seed = 12345u32;
    RgbaImage::from_fn(1600, 1000, |x, y| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 16) as f32 % 9.0 - 4.0;
        let level = (light.get_pixel(x, y).0[0] as f32 / CLIPS).min(1.0).powf(1.0 / 2.2) * 255.0;
        let level = (level + noise).clamp(0.0, 255.0) as u8;
        Rgba([level, level, level, 255])
    })
}

fn barcode(degrees: f32, width: f32, strength: f32) -> Option<String> {
    let photo = photo(F::EAN13, "", "4006381333931", 5, &Glare { degrees, width, strength });
    read_at(&photo, 800, 500).map(|code| code.text)
}

fn qr_code(correction: &str, degrees: f32, width: f32) -> Option<String> {
    let photo = photo(F::QRCode, correction, "https://example.com/glare", 9, &Glare { degrees, width, strength: 6.0 });
    read_at(&photo, 800, 500).map(|code| code.text)
}

const NUMBER: Option<&str> = Some("4006381333931");
const LINK: Option<&str> = Some("https://example.com/glare");

/// The bars under this line are pale, but they can still be told apart.
#[test]
fn reads_a_barcode_with_weak_glare_along_its_bars() {
    assert_eq!(barcode(ALONG, 6.0, 0.5).as_deref(), NUMBER);
}

#[test]
fn reads_a_barcode_with_strong_glare_across_its_bars() {
    assert_eq!(barcode(ACROSS, 14.0, 6.0).as_deref(), NUMBER);
}

/// Every bar is clean somewhere, but no line across them is clean all the way.
#[test]
#[ignore = "needs a reading put together from the clean part of every bar"]
fn reads_a_barcode_with_strong_glare_at_an_angle() {
    assert_eq!(barcode(DIAGONAL, 10.0, 6.0).as_deref(), NUMBER);
}

#[test]
fn reads_a_qr_code_with_a_thin_line_of_glare() {
    for degrees in [ALONG, ACROSS, DIAGONAL] {
        assert_eq!(qr_code("ecLevel=Q", degrees, 1.0).as_deref(), LINK, "{degrees} degrees");
    }
}

/// Error correction can put this right if it is told which squares are lost,
/// but not if they are taken for white ones.
#[test]
#[ignore = "needs error correction that knows which squares are lost to glare"]
fn reads_a_qr_code_with_a_wide_line_of_glare() {
    assert_eq!(qr_code("ecLevel=Q", ACROSS, 1.5).as_deref(), LINK, "across");
    assert_eq!(qr_code("ecLevel=H", DIAGONAL, 4.0).as_deref(), LINK, "diagonal");
}

/// Too little is left here to read, and what is left can look like another code.
#[test]
fn never_reads_something_else_because_of_glare() {
    for (degrees, width) in [(ALONG, 8.0), (ALONG, 25.0), (DIAGONAL, 40.0)] {
        let got = barcode(degrees, width, 6.0);
        assert!(got.is_none() || got.as_deref() == NUMBER, "{got:?} at {degrees} degrees, {width} wide");
    }
    let got = qr_code("ecLevel=L", DIAGONAL, 6.0);
    assert!(got.is_none() || got.as_deref() == LINK, "{got:?}");
}
