//! Reading QR codes on bent surfaces, such as a bottle or crumpled paper.
//!
//! A reader expects the squares of a code to lie on straight lines. When it
//! finds a code but cannot make sense of it, the lines are often just bent. So
//! the code is redrawn as if the surface were bent the other way, by different
//! amounts, until its own error correction says that everything fits.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use image::GrayImage;
use zxingcpp::{BarcodeFormat, Binarizer, ImageFormat, ImageView, TextMode};

use super::sheet::Sheet;
use super::{contents, Code, Corners, Point, Source};

/// How the surface is bent. Positions on the code run from -1 to 1.
#[derive(Debug, Clone, Copy)]
struct Bend {
    /// How far the middle of the upright lines is pushed to the right.
    across: f32,
    /// How far the middle of the level lines is pushed down.
    down: f32,
    /// How much wider the middle looks than the left and right edges.
    bulge_across: f32,
    /// How much taller the middle looks than the top and bottom edges.
    bulge_down: f32,
    /// How far off the bottom right corner is. It has no marker, so a reader
    /// can only work out where it should be.
    corner: (f32, f32),
}

/// How many bends to try. On the test photos hardly any code needed more.
const BENDS: usize = 600;

/// Size of the redrawn picture, and how much of it is margin on each side.
const SIDE: u32 = 480;
const MARGIN: f32 = 0.22;

/// Reads the code between these corners (on the screen), if some bend fits.
pub fn read(sheet: &Sheet, corners: Corners, deadline: Instant) -> Option<Code> {
    static ALL: OnceLock<Vec<Bend>> = OnceLock::new();
    let bends = ALL.get_or_init(bends);
    let place = Homography::from_corners(corners.map(|p| sheet.on_sheet(p)));
    let next = AtomicUsize::new(0);
    let done = AtomicBool::new(false);
    let found = Mutex::new(None);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) && Instant::now() < deadline {
                    let Some(bend) = bends.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    if let Some((format, text)) = decode(&redraw(&sheet.gray, &place, *bend)) {
                        done.store(true, Ordering::Relaxed);
                        *found.lock().unwrap() = Some((format, text));
                    }
                }
            });
        }
    });
    let (format, text) = found.into_inner().unwrap()?;
    Some(Code { text, format, corners, source: Source::Code })
}

/// The bends worth trying, the slight ones first.
fn bends() -> Vec<Bend> {
    let steps = |step: f32, most: i32| (-most..=most).map(move |i| i as f32 * step);
    let mut all = Vec::new();
    for (across, down) in pairs(steps(0.05, 3)) {
        for (bulge_across, bulge_down) in pairs(steps(0.08, 1)) {
            for corner in pairs(steps(0.06, 2)) {
                all.push(Bend { across, down, bulge_across, bulge_down, corner });
            }
        }
    }
    let amount = |b: &Bend| {
        let bent = b.across.abs() + b.down.abs() + b.bulge_across.abs() + b.bulge_down.abs();
        bent + (b.corner.0.abs() + b.corner.1.abs()) / 2.0
    };
    all.sort_by(|a, b| amount(a).total_cmp(&amount(b)));
    all.truncate(BENDS);
    all
}

fn pairs(values: impl Iterator<Item = f32> + Clone) -> impl Iterator<Item = (f32, f32)> {
    values.clone().flat_map(move |a| values.clone().map(move |b| (a, b)))
}

fn redraw(gray: &GrayImage, place: &Homography, bend: Bend) -> GrayImage {
    let unit = |i: u32| ((i as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0) * (1.0 + MARGIN);
    let (width, height, pixels) = (gray.width() as usize, gray.height() as usize, gray.as_raw());
    GrayImage::from_fn(SIDE, SIDE, |x, y| {
        let (u, v) = (unit(x), unit(y));
        // How far from the edges; nothing is bent further outside the code.
        let (inner_u, inner_v) = (1.0 - (u * u).min(1.0), 1.0 - (v * v).min(1.0));
        // 1 at the bottom right corner, 0 at the other three.
        let far = ((u + 1.0) / 2.0).max(0.0) * ((v + 1.0) / 2.0).max(0.0);
        let p = place.at(
            u + bend.across * inner_v + bend.bulge_across * u * inner_u + bend.corner.0 * far,
            v + bend.down * inner_u + bend.bulge_down * v * inner_v + bend.corner.1 * far,
        );
        let (px, py) = (p.x - 0.5, p.y - 0.5);
        if px < 0.0 || py < 0.0 || px >= (width - 1) as f32 || py >= (height - 1) as f32 {
            return image::Luma([255]);
        }
        let (left, top) = (px as usize, py as usize);
        let (fx, fy) = (px - left as f32, py - top as f32);
        let at = |x: usize, y: usize| pixels[y * width + x] as f32;
        let upper = at(left, top) * (1.0 - fx) + at(left + 1, top) * fx;
        let lower = at(left, top + 1) * (1.0 - fx) + at(left + 1, top + 1) * fx;
        image::Luma([(upper * (1.0 - fy) + lower * fy) as u8])
    })
}

fn decode(gray: &GrayImage) -> Option<(String, String)> {
    let view = ImageView::from_slice(gray.as_raw(), SIDE, SIDE, ImageFormat::Lum).ok()?;
    let codes = zxingcpp::read()
        .formats([BarcodeFormat::QRCode])
        .try_harder(false)
        .try_rotate(false)
        .try_invert(false)
        .try_downscale(false)
        .binarizer(Binarizer::LocalAverage)
        .text_mode(TextMode::Plain)
        .from(view)
        .ok()?;
    codes.iter().filter(|code| code.is_valid()).map(contents).find(|(_, text)| !text.is_empty())
}

/// Maps the square from (-1, -1) to (1, 1) onto four corners seen at an angle.
struct Homography([f32; 8]);

impl Homography {
    /// Corners go clockwise from the top left.
    fn from_corners([a, b, c, d]: Corners) -> Self {
        let (dx1, dy1) = (b.x - c.x, b.y - c.y);
        let (dx2, dy2) = (d.x - c.x, d.y - c.y);
        let (sx, sy) = (a.x - b.x + c.x - d.x, a.y - b.y + c.y - d.y);
        let size = dx1 * dy2 - dx2 * dy1;
        let size = if size.abs() < 1e-6 { 1e-6 } else { size };
        let g = (sx * dy2 - dx2 * sy) / size;
        let h = (dx1 * sy - sx * dy1) / size;
        Self([
            b.x - a.x + g * b.x,
            d.x - a.x + h * d.x,
            a.x,
            b.y - a.y + g * b.y,
            d.y - a.y + h * d.y,
            a.y,
            g,
            h,
        ])
    }

    fn at(&self, u: f32, v: f32) -> Point {
        let (s, t) = ((u + 1.0) / 2.0, (v + 1.0) / 2.0);
        let m = &self.0;
        let depth = m[6] * s + m[7] * t + 1.0;
        Point { x: (m[0] * s + m[1] * t + m[2]) / depth, y: (m[3] * s + m[4] * t + m[5]) / depth }
    }
}
