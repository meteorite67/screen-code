//! Reading the code in a box that the user drew.

use std::time::Duration;

use image::{imageops, RgbaImage};
use zxingcpp::Binarizer;

use super::sheet::Sheet;
use super::{length, locate, read, search, Code, Point, Stop, TIME_LIMIT};

/// A part of the picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rectangle {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// How many spots in the box are searched at most.
const MOST_SPOTS: usize = 3;

/// A larger box is made smaller, or a code that fills it would be too large to
/// be seen as a whole.
const LARGEST: f32 = 1800.0;

/// The code in the box, if there is one that can be read for certain. If there
/// are several, it is the largest, or the one nearest the middle.
pub fn read_in(image: &RgbaImage, area: Rectangle, stop: &Stop) -> Option<Code> {
    let (width, height) = (area.right.min(image.width()).checked_sub(area.left)?, area.bottom.min(image.height()).checked_sub(area.top)?);
    if width == 0 || height == 0 {
        return None;
    }
    // People draw boxes tightly, but the ends of a code are needed too.
    let extra = width.max(height) / 20 + 8;
    let (left, top) = (area.left.saturating_sub(extra), area.top.saturating_sub(extra));
    let (right, bottom) = ((area.left + width + extra).min(image.width()), (area.top + height + extra).min(image.height()));
    let part = imageops::crop_imm(image, left, top, right - left, bottom - top).to_image();
    let scale = (LARGEST / part.width().max(part.height()) as f32).min(1.0);
    let part = if scale < 1.0 {
        let size = |length: u32| ((length as f32 * scale) as u32).max(1);
        imageops::resize(&part, size(part.width()), size(part.height()), imageops::FilterType::Triangle)
    } else {
        part
    };

    let spots = spots(&part, stop);
    let time: Duration = TIME_LIMIT / spots.len() as u32;
    let mut code = spots.into_iter().find_map(|spot| search(&part, spot, time, stop))?;
    code.corners = code.corners.map(|p| Point { x: p.x / scale + left as f32, y: p.y / scale + top as f32 });
    Some(code)
}

/// Where in the box the code may be, the likeliest first.
fn spots(part: &RgbaImage, stop: &Stop) -> Vec<Point> {
    let sheet = Sheet::whole(part);
    let middle = Point { x: part.width() as f32 / 2.0, y: part.height() as f32 / 2.0 };
    let reach = length(middle, Point { x: 0.0, y: 0.0 });
    let rate = |p: Point, size: f32| size * (1.0 - 0.5 * length(p, middle) / reach);

    let mut spots: Vec<(Point, f32)> = Vec::new();
    for scale in [1.0, 0.5] {
        let codes = read(&sheet.resized(scale, scale), Binarizer::LocalAverage);
        spots.extend(codes.iter().map(|code| (code.middle(), rate(code.middle(), code.size()))));
    }
    let places = locate::everywhere(&sheet.gray, &|| !stop.is_set());
    spots.extend(places.iter().map(|place| {
        let (u, v) = place.frame.half;
        (place.frame.middle, rate(place.frame.middle, u.max(v) * 2.0))
    }));
    spots.sort_by(|a, b| b.1.total_cmp(&a.1));
    spots.push((middle, 0.0));

    let mut apart: Vec<Point> = Vec::new();
    for (spot, _) in spots {
        if apart.iter().all(|other| length(*other, spot) > reach * 0.15) {
            apart.push(spot);
        }
    }
    apart.truncate(MOST_SPOTS);
    apart
}
