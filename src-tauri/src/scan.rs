//! Finding and reading codes in a picture of the screen.
//!
//! This module knows nothing about windows, shortcuts or the clipboard, so it
//! can be tested with plain images.

use image::{imageops, GrayImage, RgbaImage};
use serde::Serialize;
use zxingcpp::{BarcodeFormat, BarcodeReader, ContentType, ImageFormat, ImageView, TextMode};

/// Every format we look for. Left out on purpose: film-edge codes and the
/// 2- and 5-digit EAN add-ons, which mostly turn up as false hits in normal text.
const FORMATS: &[BarcodeFormat] = &[
    BarcodeFormat::EAN13,
    BarcodeFormat::EAN8,
    BarcodeFormat::UPCA,
    BarcodeFormat::UPCE,
    BarcodeFormat::Code128,
    BarcodeFormat::Code39,
    BarcodeFormat::Code93,
    BarcodeFormat::Codabar,
    BarcodeFormat::ITF,
    BarcodeFormat::DataBar,
    BarcodeFormat::QRCode,
    BarcodeFormat::MicroQRCode,
    BarcodeFormat::RMQRCode,
    BarcodeFormat::DataMatrix,
    BarcodeFormat::Aztec,
    BarcodeFormat::PDF417,
    BarcodeFormat::MaxiCode,
];

/// A square searched around the click: half its width in pixels, and how much to
/// enlarge it. Enlarging lets codes with one or two pixels per bar be read.
type Search = (u32, u32);

/// Tried first, all at once. Quick, and enough for nearly every code.
const NEAR: &[Search] = &[(160, 1), (160, 3), (360, 1), (360, 2)];
/// Tried only if nothing was found nearby: large codes, up to the whole screen.
const FAR: &[Search] = &[(800, 1), (u32::MAX, 1)];

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Code {
    pub text: String,
    pub format: String,
    /// Corners in image pixels, clockwise from the code's own top left.
    pub corners: [Point; 4],
}

impl Code {
    /// Distance in pixels from a point to the code; 0 when the point is on it.
    pub fn distance(&self, p: Point) -> f32 {
        if inside(&self.corners, p) {
            return 0.0;
        }
        (0..4)
            .map(|i| segment_distance(self.corners[i], self.corners[(i + 1) % 4], p))
            .fold(f32::INFINITY, f32::min)
    }

    /// The longest side, used to judge what counts as "clicking on" the code.
    fn size(&self) -> f32 {
        (0..4)
            .map(|i| length(self.corners[i], self.corners[(i + 1) % 4]))
            .fold(0.0, f32::max)
    }

    /// Readers report a linear barcode by the lines they sampled, which can be
    /// a thin strip, so a near miss still counts as a click on the code.
    fn is_hit(&self, p: Point) -> bool {
        self.distance(p) <= (self.size() * 0.35).max(24.0)
    }
}

/// Everything readable in the picture. Used to outline codes for the user.
pub fn find_all(image: &RgbaImage) -> Vec<Code> {
    read(&to_gray(image, 0, 0, image.width(), image.height()), 1, 0, 0)
}

/// The code the user clicked on, if there is one.
pub fn read_at(image: &RgbaImage, x: u32, y: u32) -> Option<Code> {
    if x >= image.width() || y >= image.height() {
        return None;
    }
    search(image, x, y, NEAR).or_else(|| search(image, x, y, FAR))
}

/// Runs the searches side by side and returns the first hit in list order.
fn search(image: &RgbaImage, x: u32, y: u32, searches: &[Search]) -> Option<Code> {
    let click = Point { x: x as f32, y: y as f32 };
    std::thread::scope(|threads| {
        let running: Vec<_> = searches
            .iter()
            .map(|&(reach, scale)| {
                threads.spawn(move || {
                    let left = x.saturating_sub(reach);
                    let top = y.saturating_sub(reach);
                    let right = x.saturating_add(reach).min(image.width());
                    let bottom = y.saturating_add(reach).min(image.height());
                    let mut gray = to_gray(image, left, top, right - left, bottom - top);
                    if scale > 1 {
                        let (w, h) = gray.dimensions();
                        let filter = imageops::FilterType::Triangle;
                        gray = imageops::resize(&gray, w * scale, h * scale, filter);
                    }
                    nearest(read(&gray, scale, left, top), click)
                })
            })
            .collect();
        running.into_iter().filter_map(|thread| thread.join().ok().flatten()).next()
    })
}

fn to_gray(image: &RgbaImage, left: u32, top: u32, width: u32, height: u32) -> GrayImage {
    let stride = image.width() as usize * 4;
    let (from, to) = (left as usize * 4, (left + width) as usize * 4);
    let pixels = image
        .as_raw()
        .chunks_exact(stride)
        .skip(top as usize)
        .take(height as usize)
        .flat_map(|row| row[from..to].as_chunks::<4>().0)
        // Whole-number version of the usual brightness weights.
        .map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8)
        .collect();
    GrayImage::from_raw(width, height, pixels).expect("one byte per pixel")
}

fn nearest(codes: Vec<Code>, click: Point) -> Option<Code> {
    codes
        .into_iter()
        .filter(|code| code.is_hit(click))
        .min_by(|a, b| a.distance(click).total_cmp(&b.distance(click)))
}

fn read(gray: &GrayImage, scale: u32, left: u32, top: u32) -> Vec<Code> {
    let Ok(view) = ImageView::from_slice(gray.as_raw(), gray.width(), gray.height(), ImageFormat::Lum)
    else {
        return Vec::new();
    };
    let place = |x: i32, y: i32| Point {
        x: x as f32 / scale as f32 + left as f32,
        y: y as f32 / scale as f32 + top as f32,
    };

    reader()
        .from(view)
        .unwrap_or_default()
        .iter()
        .filter(|barcode| barcode.is_valid())
        .map(|barcode| {
            let p = barcode.position();
            let (format, text) = contents(barcode);
            Code {
                text,
                format,
                corners: [
                    place(p.top_left.x, p.top_left.y),
                    place(p.top_right.x, p.top_right.y),
                    place(p.bottom_right.x, p.bottom_right.y),
                    place(p.bottom_left.x, p.bottom_left.y),
                ],
            }
        })
        .filter(|code| !code.text.is_empty())
        .collect()
}

fn reader() -> BarcodeReader {
    zxingcpp::read()
        .formats(FORMATS)
        .try_harder(true)
        .try_rotate(true)
        .try_invert(true)
        .try_downscale(true)
        .text_mode(TextMode::Plain)
}

/// The code's format name and its text, matching what is printed on the label.
///
/// Codes that hold raw bytes rather than text are given as hexadecimal, since
/// the clipboard needs text.
fn contents(barcode: &zxingcpp::Barcode) -> (String, String) {
    let format = barcode.format();
    let bytes = barcode.bytes();
    if barcode.content_type() == ContentType::Binary || bytes.contains(&0) {
        return (format.to_string(), bytes.iter().map(|b| format!("{b:02X}")).collect());
    }

    let text = barcode.text();
    match format {
        // A UPC-A label is an EAN-13 starting with 0, and prints only 12 digits.
        BarcodeFormat::EAN13 | BarcodeFormat::UPCA if text.len() == 13 && text.starts_with('0') => {
            ("UPC-A".into(), text[1..].to_owned())
        }
        // Reported in its long form; the label shows the 8 short digits.
        BarcodeFormat::UPCE => {
            let printed = barcode.extra_with_key("UPCE");
            (format.to_string(), if printed.is_empty() { text } else { printed })
        }
        _ => (format.to_string(), text),
    }
}

fn length(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn inside(corners: &[Point; 4], p: Point) -> bool {
    let mut positive = false;
    let mut negative = false;
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        positive |= cross > 0.0;
        negative |= cross < 0.0;
    }
    !(positive && negative)
}

fn segment_distance(a: Point, b: Point, p: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let squared = dx * dx + dy * dy;
    if squared == 0.0 {
        return length(a, p);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / squared).clamp(0.0, 1.0);
    length(Point { x: a.x + t * dx, y: a.y + t * dy }, p)
}
