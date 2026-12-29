//! Reading QR codes on bent surfaces, such as a bottle or crumpled paper.
//!
//! A reader expects the squares of a code to lie on straight lines. When it
//! finds a code but cannot make sense of it, the lines are often just bent. So
//! the code is redrawn as if the surface were bent the other way, by different
//! amounts, until its own error correction says that everything fits.

use std::ops::Range;
use std::sync::OnceLock;

use image::GrayImage;
use zxingcpp::{BarcodeFormat, Binarizer, ImageFormat, ImageView, TextMode};

use super::views::Area;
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

/// How many slight bends to try. On the test photos hardly any code needed more.
const SLIGHT_BENDS: usize = 600;

/// Size of the redrawn picture, and how much of it is margin on each side.
const SIDE: u32 = 480;
const MARGIN: f32 = 0.22;

fn all() -> &'static [Bend] {
    static ALL: OnceLock<Vec<Bend>> = OnceLock::new();
    ALL.get_or_init(bends)
}

/// How many ways there are to bend a code back.
pub fn count() -> usize {
    all().len()
}

/// Reads one of the codes at these corners (on the screen), if one of the bends
/// numbered by `which` fits it. Gives up as soon as `stop` says so.
pub fn read(area: &Area, places: &[Corners], which: Range<usize>, stop: impl Fn() -> bool) -> Option<Code> {
    let places: Vec<_> = places
        .iter()
        .map(|corners| {
            let sheet = area.showing(corners);
            (corners, sheet, Homography::from_corners(corners.map(|p| sheet.on_sheet(p))))
        })
        .collect();
    for bend in all().get(which).unwrap_or_default() {
        for (corners, sheet, place) in &places {
            if stop() {
                return None;
            }
            if let Some((format, text)) = decode(&redraw(&sheet.gray, place, *bend)) {
                return Some(Code { text, format, corners: **corners, source: Source::Code });
            }
        }
    }
    None
}

/// The bends worth trying, the slight ones first.
fn bends() -> Vec<Bend> {
    let steps = |step: f32, most: i32| (-most..=most).map(move |i| i as f32 * step);
    let mut all = Vec::new();
    // Crumpled paper is bent a little in several ways at once.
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
    all.truncate(SLIGHT_BENDS);

    // A bottle bends a code in one direction, but much more. These are few, so
    // they come right after the slightest ones.
    let mut strong = Vec::new();
    for bend in steps(0.05, 11).filter(|bend| bend.abs() > 0.16) {
        for shift in steps(0.1, 2) {
            let flat = Bend { across: 0.0, down: 0.0, bulge_across: 0.0, bulge_down: 0.0, corner: (0.0, 0.0) };
            strong.push(Bend { down: bend, corner: (0.0, shift), ..flat });
            strong.push(Bend { across: bend, corner: (shift, 0.0), ..flat });
        }
    }
    strong.sort_by(|a, b| amount(a).total_cmp(&amount(b)));
    all.splice(40..40, strong);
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
