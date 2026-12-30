//! A grey picture being prepared for reading, and the clean-up steps for it.
//!
//! Every step also keeps track of where things were on the screen, so a code
//! found in a turned or stretched picture can be placed on the original.

use image::{imageops, GrayImage, RgbaImage};

use super::locate::Frame;
use super::Point;

#[derive(Clone)]
pub struct Sheet {
    pub gray: GrayImage,
    /// Where the user clicked, in this picture.
    focus: Point,
    /// Turns a position here into one on the screen:
    /// x = m[0]x + m[1]y + m[2], y = m[3]x + m[4]y + m[5].
    to_screen: [f32; 6],
}

/// Where a barcode's bars begin and end.
#[derive(Debug, Clone, Copy)]
pub struct Bars {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Sheet {
    /// The part of the screen within `reach` pixels of the click.
    pub fn around(screen: &RgbaImage, click: Point, reach: u32) -> Self {
        let (x, y) = (click.x as u32, click.y as u32);
        let (left, top) = (x.saturating_sub(reach), y.saturating_sub(reach));
        let right = x.saturating_add(reach).min(screen.width());
        let bottom = y.saturating_add(reach).min(screen.height());
        Self {
            gray: to_gray(screen, left, top, right - left, bottom - top),
            focus: Point { x: click.x - left as f32, y: click.y - top as f32 },
            to_screen: [1.0, 0.0, left as f32, 0.0, 1.0, top as f32],
        }
    }

    pub fn whole(screen: &RgbaImage) -> Self {
        Self::around(screen, Point { x: 0.0, y: 0.0 }, u32::MAX)
    }

    pub fn on_screen(&self, p: Point) -> Point {
        let m = &self.to_screen;
        Point { x: m[0] * p.x + m[1] * p.y + m[2], y: m[3] * p.x + m[4] * p.y + m[5] }
    }

    /// The opposite of `on_screen`.
    pub fn on_sheet(&self, p: Point) -> Point {
        let m = &self.to_screen;
        let (x, y) = (p.x - m[2], p.y - m[5]);
        let size = m[0] * m[4] - m[1] * m[3];
        Point { x: (m[4] * x - m[1] * y) / size, y: (m[0] * y - m[3] * x) / size }
    }

    /// Where the user clicked, in this picture.
    pub fn focus(&self) -> Point {
        self.focus
    }

    /// Keeps only the part within `reach` pixels of the click.
    pub fn closer(&self, reach: u32) -> Self {
        let (x, y) = (self.focus.x as u32, self.focus.y as u32);
        self.part(x.saturating_sub(reach), y.saturating_sub(reach), x + reach, y + reach)
    }

    /// Keeps only what lies between these edges.
    fn part(&self, left: u32, top: u32, right: u32, bottom: u32) -> Self {
        let (right, bottom) = (right.min(self.gray.width()), bottom.min(self.gray.height()));
        let corner = self.on_screen(Point { x: left as f32, y: top as f32 });
        let mut to_screen = self.to_screen;
        (to_screen[2], to_screen[5]) = (corner.x, corner.y);
        Self {
            gray: imageops::crop_imm(&self.gray, left, top, right - left, bottom - top).to_image(),
            focus: Point { x: self.focus.x - left as f32, y: self.focus.y - top as f32 },
            to_screen,
        }
    }

    /// What is inside the frame, turned straight and resized.
    pub fn cut_out(&self, frame: &Frame, scale: f32) -> Self {
        // Pixels are averaged when making something smaller; picking some of
        // them would lose the others.
        if scale < 1.0 {
            let corners = frame.corners();
            let ends = |pick: fn(&Point) -> f32, length: u32| {
                let ends = corners.iter().map(pick).fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(v), high.max(v)));
                let low = (ends.0.max(0.0) as u32).min(length - 1);
                (low, (ends.1.max(0.0) as u32 + 2).clamp(low + 1, length))
            };
            let ((left, right), (top, bottom)) = (ends(|p| p.x, self.gray.width()), ends(|p| p.y, self.gray.height()));
            let part = self.part(left, top, right, bottom).resized(scale, scale);
            let middle = part.on_sheet(self.on_screen(frame.middle));
            let frame = Frame { middle, half: (frame.half.0 * scale, frame.half.1 * scale), ..*frame };
            return part.cut_out(&frame, 1.0);
        }
        let size = |half: f32| ((half * 2.0 * scale) as u32).max(1);
        let from = |x: f32, y: f32| frame.at(x / scale - frame.half.0, y / scale - frame.half.1);
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let gray = GrayImage::from_fn(size(frame.half.0), size(frame.half.1), |x, y| {
            let p = from(x as f32 + 0.5, y as f32 + 0.5);
            let (x, y) = (p.x - 0.5, p.y - 0.5);
            let inside = x >= 0.0 && y >= 0.0 && x < width as f32 - 1.0 && y < height as f32 - 1.0;
            image::Luma([if inside { between(self.gray.as_raw(), width, x, y) } else { 128 }])
        });
        let [corner, right, below] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|(x, y)| self.on_screen(from(x, y)));
        let to_screen =
            [right.x - corner.x, below.x - corner.x, corner.x, right.y - corner.y, below.y - corner.y, corner.y];
        let click = self.on_screen(self.focus);
        let cut = Self { gray, focus: click, to_screen };
        Self { focus: cut.on_sheet(click), ..cut }
    }

    /// Resizes; different amounts across and down undo a view from the side.
    pub fn resized(&self, across: f32, down: f32) -> Self {
        let width = ((self.gray.width() as f32 * across) as u32).max(1);
        let height = ((self.gray.height() as f32 * down) as u32).max(1);
        let m = &self.to_screen;
        Self {
            gray: imageops::resize(&self.gray, width, height, imageops::FilterType::Triangle),
            focus: Point { x: self.focus.x * across, y: self.focus.y * down },
            to_screen: [m[0] / across, m[1] / down, m[2], m[3] / across, m[4] / down, m[5]],
        }
    }

    /// Turns the picture around the click.
    pub fn turned(&self, degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (width, height) = self.gray.dimensions();
        let source = self.gray.as_raw();
        let Point { x: cx, y: cy } = self.focus;
        let mut pixels = Vec::with_capacity(source.len());
        for y in 0..height {
            for x in 0..width {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let (u, v) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
                let inside = u >= 0.0 && v >= 0.0 && u < width as f32 - 1.0 && v < height as f32 - 1.0;
                pixels.push(if inside { between(source, width as usize, u, v) } else { 128 });
            }
        }

        let m = &self.to_screen;
        // Where this turned picture's own corner came from.
        let corner = self.on_screen(Point {
            x: cx - cx * cos + cy * sin,
            y: cy - cx * sin - cy * cos,
        });
        Self {
            gray: GrayImage::from_raw(width, height, pixels).expect("one byte per pixel"),
            focus: self.focus,
            to_screen: [
                m[0] * cos + m[1] * sin,
                m[1] * cos - m[0] * sin,
                corner.x,
                m[3] * cos + m[4] * sin,
                m[4] * cos - m[3] * sin,
                corner.y,
            ],
        }
    }

    /// Turns the picture so that the bars nearest the click stand straight up.
    pub fn upright(&self) -> Self {
        let reach = self.gray.width().max(self.gray.height()) / 6;
        self.turned(self.direction(reach as usize).0)
    }

    /// Whether the click is on bars rather than on a 2D code or other things.
    /// Measured on test photos: 98 in 100 barcodes are above this strength, and
    /// 98 in 100 QR codes and Data Matrix codes are below it.
    pub fn shows_bars(&self) -> bool {
        self.direction(60).1 > 0.5
    }

    /// Whether upright bars run without a break from the click to a line of text
    /// lying between `left` and `right`. A barcode's own number touches its
    /// bars, or nearly; the next barcode's number is past a gap.
    pub fn bars_lead_to(&self, left: f32, right: f32, top: f32, bottom: f32) -> bool {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let from = (left.max(0.0) as usize).min(width - 1);
        let to = (right.max(0.0) as usize).clamp(from + 1, width);
        let click = (self.focus.y as usize).min(height - 1);
        // Half a line of space is allowed between the bars and the text.
        let space = (bottom - top) * 0.5;
        let (first, last) = if self.focus.y < top {
            (click, (top - space).max(self.focus.y) as usize)
        } else {
            ((bottom + space).min(self.focus.y) as usize, click)
        };

        let change = |y: usize| -> f32 { self.change_across(y, from, to).iter().sum() };
        let here = change(click);
        here > 0.0 && (first..=last.min(height - 1)).step_by(3).all(|y| change(y) > here * 0.35)
    }

    /// Where the upright bars at the click begin and end, if they can be made out.
    pub fn bars(&self) -> Option<Bars> {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let (x, y) = ((self.focus.x as usize).min(width - 1), (self.focus.y as usize).min(height - 1));
        let change = self.change_across(y, 0, width);

        // How far the changes go on, if blanks up to `gap` wide are part of the bars.
        let reach = |gap: usize| {
            let near = &change[x.saturating_sub(gap * 2)..(x + gap * 2).min(change.len())];
            let enough = near.iter().copied().fold(0.0, f32::max) * 0.2;
            let walk = |columns: &mut dyn Iterator<Item = usize>| {
                let mut edge = x;
                for column in columns {
                    if change[column] > enough {
                        edge = column;
                    } else if column.abs_diff(edge) > gap {
                        break;
                    }
                }
                edge
            };
            (walk(&mut (0..x.min(change.len())).rev()), walk(&mut (x..change.len())))
        };
        // No blank within a barcode is wider than a twentieth of it, while the
        // blank around it always is.
        let gaps = (0..22).map(|step| (4.0 * 1.15f32.powi(step)) as usize);
        let (left, right) = gaps.map(|gap| (gap, reach(gap))).rfind(|(gap, (l, r))| r - l >= gap * 20)?.1;

        let here: f32 = self.change_across(y, left, right).iter().sum();
        let goes_on = |y: &usize| self.change_across(*y, left, right).iter().sum::<f32>() > here * 0.5;
        let bottom = (y..height).step_by(2).take_while(goes_on).last().unwrap_or(y);
        Some(Bars { left: left as f32, right: right as f32, bottom: bottom as f32 })
    }

    /// How much the brightness changes from left to right, over a few rows.
    fn change_across(&self, y: usize, from: usize, to: usize) -> Vec<f32> {
        let width = self.gray.width() as usize;
        let mut sums = vec![0f32; to - from];
        for row in y.saturating_sub(2)..(y + 3).min(self.gray.height() as usize) {
            let row = &self.gray.as_raw()[row * width + from..row * width + to];
            sums.iter_mut().zip(row).for_each(|(sum, v)| *sum += *v as f32);
        }
        sums.windows(3).map(|w| (w[2] - w[0]).abs()).collect()
    }

    /// The part between these edges, enlarged, for a closer look at some text.
    pub fn close_up(&self, left: f32, right: f32, top: f32, bottom: f32, scale: f32) -> GrayImage {
        let (width, height) = (self.gray.width(), self.gray.height());
        let (x, y) = ((left as u32).min(width - 1), (top as u32).min(height - 1));
        let part = imageops::crop_imm(&self.gray, x, y, (right - left) as u32, (bottom - top) as u32).to_image();
        let size = |length: u32| ((length as f32 * scale) as u32).max(1);
        imageops::resize(&part, size(part.width()), size(part.height()), imageops::FilterType::Triangle)
    }

    /// The direction in which brightness changes most around the click, which
    /// for a barcode is straight across its bars, in degrees. Also how strongly
    /// that direction stands out, from 0 (not at all) to 1 (nothing but bars).
    fn direction(&self, reach: usize) -> (f32, f32) {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let smooth = blur(&to_floats(&self.gray), width, height, 2);
        let (fx, fy) = (self.focus.x as usize, self.focus.y as usize);
        let (mut xx, mut yy, mut xy) = (0f64, 0f64, 0f64);
        for y in fy.saturating_sub(reach).max(1)..(fy + reach).min(height - 1) {
            for x in fx.saturating_sub(reach).max(1)..(fx + reach).min(width - 1) {
                let i = y * width + x;
                let dx = (smooth[i + 1] - smooth[i - 1]) as f64;
                let dy = (smooth[i + width] - smooth[i - width]) as f64;
                xx += dx * dx;
                yy += dy * dy;
                xy += dx * dy;
            }
        }
        let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
        let strength = (xx - yy).hypot(2.0 * xy) / (xx + yy + 1.0);
        (angle.to_degrees() as f32, strength as f32)
    }

    /// Averages up and down only. On upright bars this removes noise and
    /// scratches without blurring one bar into the next.
    pub fn averaged_along_bars(mut self, radius: usize) -> Self {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let averaged = running_mean_down(&to_floats(&self.gray), width, height, radius);
        self.replace(averaged.into_iter());
        self
    }

    /// Makes edges crisper, to undo blur.
    pub fn sharpened(mut self, radius: usize, strength: f32) -> Self {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let original = to_floats(&self.gray);
        let blurred = blur(&blur(&original, width, height, radius), width, height, radius);
        self.replace(original.iter().zip(&blurred).map(|(v, b)| v + strength * (v - b)));
        self
    }

    /// Evens out light and dark areas, to undo shadows, glare and dim photos.
    pub fn evened(mut self, radius: usize) -> Self {
        let (width, height) = (self.gray.width() as usize, self.gray.height() as usize);
        let original = to_floats(&self.gray);
        let squares: Vec<f32> = original.iter().map(|v| v * v).collect();
        let mean = blur(&original, width, height, radius);
        let mean_square = blur(&squares, width, height, radius);
        self.replace(original.iter().zip(mean.iter().zip(&mean_square)).map(|(v, (m, s))| {
            let spread = (s - m * m).max(0.0).sqrt();
            128.0 + 70.0 * (v - m) / (spread + 4.0)
        }));
        self
    }

    fn replace(&mut self, values: impl Iterator<Item = f32>) {
        for (pixel, value) in self.gray.iter_mut().zip(values) {
            *pixel = value.clamp(0.0, 255.0) as u8;
        }
    }
}

fn to_gray(screen: &RgbaImage, left: u32, top: u32, width: u32, height: u32) -> GrayImage {
    let stride = screen.width() as usize * 4;
    let (from, to) = (left as usize * 4, (left + width) as usize * 4);
    let pixels = screen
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

fn to_floats(gray: &GrayImage) -> Vec<f32> {
    gray.as_raw().iter().map(|&v| v as f32).collect()
}

/// The brightness at a position that falls between four pixels.
pub fn between(source: &[u8], width: usize, x: f32, y: f32) -> u8 {
    let (a, b) = (x.fract(), y.fract());
    let i = y as usize * width + x as usize;
    let top = source[i] as f32 * (1.0 - a) + source[i + 1] as f32 * a;
    let bottom = source[i + width] as f32 * (1.0 - a) + source[i + width + 1] as f32 * a;
    (top * (1.0 - b) + bottom * b) as u8
}

/// The average of the square around each pixel. Takes the same time whatever
/// the radius, by sliding a running sum along each row and then each column.
pub fn blur(source: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    let count = (2 * radius + 1) as f32;
    let mut across = Vec::with_capacity(source.len());
    for row in source.chunks_exact(width) {
        let at = |x: isize| row[x.clamp(0, width as isize - 1) as usize];
        let r = radius as isize;
        let mut sum: f32 = (-r..=r).map(at).sum();
        for x in 0..width as isize {
            across.push(sum / count);
            sum += at(x + r + 1) - at(x - r);
        }
    }
    running_mean_down(&across, width, height, radius)
}

fn running_mean_down(source: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    let count = (2 * radius + 1) as f32;
    let row = |y: isize| {
        let start = y.clamp(0, height as isize - 1) as usize * width;
        &source[start..start + width]
    };
    let r = radius as isize;
    let mut sums = vec![0f32; width];
    for y in -r..=r {
        sums.iter_mut().zip(row(y)).for_each(|(sum, v)| *sum += v);
    }
    let mut out = Vec::with_capacity(source.len());
    for y in 0..height as isize {
        out.extend(sums.iter().map(|sum| sum / count));
        for ((sum, new), old) in sums.iter_mut().zip(row(y + r + 1)).zip(row(y - r)) {
            *sum += new - old;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_survive_every_step() {
        let screen = RgbaImage::new(900, 700);
        let click = Point { x: 500.0, y: 300.0 };
        let start = Sheet::around(&screen, click, 250);
        for sheet in [
            start.closer(100),
            start.resized(0.5, 0.25),
            start.turned(33.0),
            start.closer(120).resized(3.0, 3.0),
            start.turned(-20.0).resized(1.5, 0.5),
            start.resized(0.5, 0.5).turned(70.0).closer(60),
        ] {
            let back = sheet.on_screen(sheet.focus);
            assert!((back.x - click.x).abs() < 0.5 && (back.y - click.y).abs() < 0.5, "{back:?}");
        }

        // Not only the click: a turned picture's other points must land right.
        let turned = start.turned(90.0);
        let p = turned.on_screen(Point { x: turned.focus.x + 10.0, y: turned.focus.y });
        assert!((p.x - 500.0).abs() < 0.01 && (p.y - 310.0).abs() < 0.01, "{p:?}");
    }
}
